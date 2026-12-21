//! Optional public GitHub identity. Secrets never enter a command DTO or Library.
use crate::core::{
    error::{AppError, AppResult},
    github_credentials,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, OnceLock, RwLock},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Mutex, Notify},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Status {
    pub configured: bool,
    pub state: String,
    pub login: Option<String>,
    pub subject: Option<u64>,
    pub expires_at: Option<i64>,
    pub message: Option<String>,
    pub generation: u64,
    pub quotas: Vec<super::github_runtime::Quota>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<i64>,
    refresh_expires_at: Option<i64>,
    subject: u64,
    login: String,
}
#[derive(Default)]
struct Session {
    generation: u64,
    tokens: Option<Tokens>,
    status: Status,
    cancel: Option<Arc<Notify>>,
    active_intent: Option<LoginIntent>,
    pending_cancels: HashSet<uuid::Uuid>,
}
impl Session {
    fn advance_generation(&mut self) {
        self.generation += 1;
        self.pending_cancels.clear();
    }
}

#[derive(Clone, PartialEq, Eq)]
struct LoginIntent {
    id: uuid::Uuid,
    generation: u64,
}
impl LoginIntent {
    fn parse(id: Option<String>, generation: Option<u64>) -> AppResult<Option<Self>> {
        match (id, generation) {
            (None, None) => Ok(None),
            (Some(id), Some(generation)) => Ok(Some(Self {
                id: uuid::Uuid::parse_str(&id).map_err(|_| AppError::validation("Mã lượt đăng nhập không hợp lệ."))?,
                generation,
            })),
            _ => Err(AppError::validation("Mã lượt đăng nhập và generation phải được gửi cùng nhau.")),
        }
    }
}

// Bounded RAM-only signals; generation fencing retires them without a TTL/replay window.
const MAX_PENDING_CANCELS: usize = 16;
fn check_intent(s: &mut Session, intent: Option<&LoginIntent>) -> AppResult<()> {
    if let Some(intent) = intent {
        if intent.generation > s.generation {
            return Err(AppError::validation("Generation đăng nhập không hợp lệ."));
        }
        if intent.generation < s.generation || s.pending_cancels.remove(&intent.id) {
            return Err(AppError::cancelled());
        }
    }
    Ok(())
}
static SESSION: OnceLock<RwLock<Session>> = OnceLock::new();
static STORE: OnceLock<(PathBuf, String)> = OnceLock::new();
static EXCLUSIVE: Mutex<()> = Mutex::const_new(());
fn session() -> &'static RwLock<Session> {
    SESSION.get_or_init(Default::default)
}
fn unavailable() -> AppError {
    AppError::conflict(
        "GITHUB_RECONNECT",
        "Cần kết nối lại GitHub",
        "Phiên GitHub đã thay đổi hoặc hết hiệu lực. Danh mục đã lưu vẫn dùng được.",
        None,
    )
}
fn transport_error() -> AppError {
    AppError::network(
        "GITHUB_AUTH_UNAVAILABLE",
        "Chưa thể kết nối GitHub",
        "Dịch vụ đăng nhập chưa trả lời. Không tự gửi lại mã hoặc token làm mới; hãy kết nối lại.",
        None,
    )
}
fn config() -> AppResult<(&'static str, &'static str)> {
    #[cfg(test)]
    if let Some(base) = QA_ENDPOINT.get() {
        return Ok((base.as_str(), "qa-client"));
    }
    #[derive(Deserialize)]
    struct PublicConfig {
        client_id: String,
        exchange_url: String,
    }
    static CONFIG: OnceLock<PublicConfig> = OnceLock::new();
    let public = CONFIG.get_or_init(|| {
        serde_json::from_str(include_str!("../../resources/github-oauth.json"))
            .expect("valid public GitHub connection configuration")
    });
    let endpoint = option_env!("SKILLHUB_GITHUB_EXCHANGE_URL").unwrap_or(&public.exchange_url);
    let client = option_env!("SKILLHUB_GITHUB_CLIENT_ID").unwrap_or(&public.client_id);
    let url = url::Url::parse(endpoint).map_err(|_| transport_error())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || client.is_empty()
    {
        return Err(transport_error());
    }
    Ok((endpoint.trim_end_matches('/'), client))
}
pub fn status() -> Status {
    let s = session().read().unwrap();
    Status {
        configured: config().is_ok(),
        generation: s.generation,
        quotas: super::github_runtime::quotas(
            s.tokens
                .as_ref()
                .map(|t| t.subject.to_string())
                .as_deref()
                .unwrap_or("anonymous"),
        ),
        ..s.status.clone()
    }
}
type StatusCallback = Arc<dyn Fn(Status) + Send + Sync>;
static STATUS_CALLBACK: OnceLock<StatusCallback> = OnceLock::new();
pub fn set_status_callback(callback: StatusCallback) { let _ = STATUS_CALLBACK.set(callback); }
fn publish_status() { if let Some(callback) = STATUS_CALLBACK.get() { callback(status()); } }

pub fn initialize(path: PathBuf, namespace: String) {
    if STORE
        .set((path, format!("{namespace}.github-public-marketplace")))
        .is_err()
    {
        return;
    }
    if let Some((path, _)) = STORE.get() {
        if let Ok(bytes) = std::fs::read(path.with_file_name("github-quota.json")) {
            if bytes.len() <= 256_000 {
                if let Ok(rates) = serde_json::from_slice::<Vec<SourceRate>>(&bytes) {
                    *source_rates().lock().unwrap() = rates
                        .into_iter()
                        .filter(|r| r.deadline > chrono::Utc::now().timestamp())
                        .take(1000)
                        .collect();
                }
            }
        }
    }
    let enabled = STORE
        .get()
        .and_then(|(p, _)| std::fs::read(p).ok())
        .is_some_and(|v| v == b"enabled");
    let mut s = session().write().unwrap();
    s.status.state = if enabled { "reconnect" } else { "anonymous" }.into();
    drop(s);
    if enabled && config().is_ok() {
        let _ = restore(false);
    }
}
fn preference(enabled: bool) -> AppResult<()> {
    use std::io::Write;
    let (path, _) = STORE.get().ok_or_else(unavailable)?;
    let dir = path.parent().ok_or_else(unavailable)?;
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(if enabled { b"enabled" } else { b"disabled" })?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|_| unavailable())?;
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}
fn restore(interactive: bool) -> AppResult<Status> {
    let (_, service) = STORE.get().ok_or_else(unavailable)?;
    let epoch = lease();
    let bytes = github_credentials::load(service, interactive)?;
    let tokens: Tokens = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    let mut s = session().write().unwrap();
    if s.generation != epoch.generation {
        return Err(AppError::cancelled());
    }
    preference(true)?;
    install(&mut s, tokens);
    Ok(Status {
        configured: config().is_ok(),
        generation: s.generation,
        ..s.status.clone()
    })
}
fn install(s: &mut Session, tokens: Tokens) {
    s.advance_generation();
    s.status = Status {
        state: "connected".into(),
        login: Some(tokens.login.clone()),
        subject: Some(tokens.subject),
        expires_at: tokens.expires_at,
        ..Default::default()
    };
    s.tokens = Some(tokens);
}
pub fn disconnect() -> AppResult<Status> {
    // Fence in-flight HTTP/publication first, even if persistence or Keychain deletion fails.
    let mut s = session().write().unwrap();
    s.advance_generation();
    s.active_intent = None;
    if let Some(cancel) = s.cancel.take() {
        cancel.notify_one();
    }
    s.tokens = None;
    s.status = Status {
        state: "disconnect_pending".into(),
        message: Some("Chưa xác nhận xóa token trong Keychain.".into()),
        ..Default::default()
    };
    preference(false)?;
    let (_, service) = STORE.get().ok_or_else(unavailable)?;
    github_credentials::delete(service)?;
    s.status = Status {
        state: "anonymous".into(),
        ..Default::default()
    };
    Ok(Status {
        configured: config().is_ok(),
        generation: s.generation,
        ..s.status.clone()
    })
}
pub fn invalidate(epoch: &Lease) -> AppError {
    let mut s = session().write().unwrap();
    if s.generation == epoch.generation {
        s.advance_generation();
        s.tokens = None;
        s.status.state = "reconnect".into();
        s.status.message = Some("GitHub đã từ chối token. Hãy kết nối lại.".into());
        let _ = preference(false);
    }
    drop(s);
    publish_status();
    unavailable()
}
pub fn cancel() {
    let mut s = session().write().unwrap();
    if !cancel_active(&mut s) { return; }
    drop(s);
    publish_status();
}
fn cancel_active(s: &mut Session) -> bool {
    let Some(cancel) = s.cancel.take() else { return false; };
    s.advance_generation();
    s.active_intent = None;
    cancel.notify_one();
    s.status.state = if s.tokens.is_some() {
        "connected"
    } else {
        "anonymous"
    }
    .into();
    true
}
pub fn cancel_with_intent(id: Option<String>, generation: Option<u64>) -> AppResult<()> {
    let Some(intent) = LoginIntent::parse(id, generation)? else { cancel(); return Ok(()); };
    let mut s = session().write().unwrap();
    if intent.generation > s.generation { return Err(AppError::validation("Generation đăng nhập không hợp lệ.")); }
    if intent.generation < s.generation { return Ok(()); }
    if s.active_intent.as_ref() == Some(&intent) && s.cancel.is_some() {
        cancel_active(&mut s);
        drop(s);
        publish_status();
    } else {
        if !s.pending_cancels.contains(&intent.id) && s.pending_cancels.len() >= MAX_PENDING_CANCELS {
            return Err(AppError::conflict("GITHUB_AUTH_IN_PROGRESS", "Chưa xác nhận được Hủy", "Chưa thể nhận thêm lượt Hủy. Hãy hoàn tất lượt hiện tại rồi thử lại.", None));
        }
        s.pending_cancels.insert(intent.id);
    }
    Ok(())
}
#[derive(Clone)]
pub struct Lease {
    pub generation: u64,
    pub subject: String,
}
pub fn lease() -> Lease {
    let s = session().read().unwrap();
    Lease {
        generation: s.generation,
        subject: s
            .tokens
            .as_ref()
            .map(|t| t.subject.to_string())
            .unwrap_or_else(|| "anonymous".into()),
    }
}
impl Lease {
    pub fn check(&self) -> AppResult<()> {
        drop(self.publication()?);
        Ok(())
    }
    pub fn publication(&self) -> AppResult<impl Drop + '_> {
        let s = session().read().unwrap();
        if s.generation != self.generation {
            return Err(AppError::cancelled());
        }
        Ok(s)
    }
}
fn random() -> AppResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|_| AppError::internal("Không tạo được trạng thái đăng nhập an toàn."))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn http() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|_| transport_error())
}
async fn post(path: &str, body: serde_json::Value) -> AppResult<serde_json::Value> {
    let (base, _) = config()?;
    let mut response = http()?
        .post(format!("{base}/{path}"))
        .header("x-skillhub-client", "desktop-v1")
        .json(&body)
        .send()
        .await
        .map_err(|_| transport_error())?;
    let success = response.status().is_success();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| transport_error())? {
        if bytes.len() + chunk.len() > 16384 {
            return Err(transport_error());
        }
        bytes.extend_from_slice(&chunk);
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| transport_error())?;
    if !success {
        return Err(exchange_error(&value));
    }
    Ok(value)
}
fn exchange_error(value: &serde_json::Value) -> AppError {
    let (code, message) = match value["error"].as_str() {
        Some("incorrect_client_credentials") => (
            "GITHUB_CLIENT_CONFIGURATION",
            "Cấu hình GitHub App và dịch vụ đăng nhập chưa khớp. Hãy kiểm tra Client ID và Secret.",
        ),
        Some("redirect_uri_mismatch") => (
            "GITHUB_CALLBACK_CONFIGURATION",
            "Địa chỉ nhận đăng nhập chưa khớp cấu hình GitHub App.",
        ),
        Some(
            "bad_verification_code"
            | "invalid_grant"
            | "invalid_refresh_token"
            | "expired_token"
            | "invalid_request",
        ) => (
            "GITHUB_AUTH_EXPIRED",
            "Phiên đăng nhập đã hết hạn hoặc không hợp lệ. Hãy bắt đầu kết nối lại từ ứng dụng.",
        ),
        Some("invalid_token_response") => (
            "GITHUB_TOKEN_RESPONSE",
            "GitHub trả về token chưa đáp ứng yêu cầu của ứng dụng. Chưa lưu phiên đăng nhập.",
        ),
        _ => return transport_error(),
    };
    let message = if value["error"] == "invalid_token_response" {
        match value["phase"].as_str() {
            Some("scope_type")=>"GitHub không trả thông tin phạm vi quyền theo định dạng ứng dụng đang yêu cầu. Chưa lưu token.",
            Some("scope_privileges")=>"Token GitHub có quyền rộng hơn phạm vi công khai đã cho phép. Chưa lưu token.",
            _=>message,
        }
    } else {
        message
    };
    let mut error = AppError::network(code, "Chưa thể kết nối GitHub", message, None);
    if let Some(
        phase @ ("access_token" | "token_type" | "scope_type" | "scope_privileges"
        | "expiry_or_refresh"),
    ) = value["phase"].as_str()
    {
        error.data = Some(serde_json::json!({"phase":phase}));
    }
    error
}
#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    refresh_token_expires_in: Option<i64>,
    token_type: String,
    #[serde(default)]
    scope: String,
}
async fn validate_token(
    value: serde_json::Value,
    expected: Option<u64>,
    epoch: &Lease,
) -> AppResult<Tokens> {
    let response: TokenResponse = serde_json::from_value(value).map_err(|_| unavailable())?;
    if !response.token_type.eq_ignore_ascii_case("bearer")
        || response.access_token.is_empty()
        || response.access_token.len() > 2048
        || response
            .scope
            .split([',', ' '])
            .any(|s| !s.is_empty() && s != "offline_access")
    {
        return Err(unavailable());
    }
    // Authentication probe is direct to the exact official endpoint, never to the exchange service.
    #[derive(Deserialize)]
    struct User {
        id: u64,
        login: String,
    }
    let user: User = serde_json::from_value(
        super::github_runtime::identity(&response.access_token, epoch).await?,
    )
    .map_err(|_| unavailable())?;
    if user.id == 0 || expected.is_some_and(|id| id != user.id) {
        return Err(unavailable());
    }
    super::github_runtime::identify_quota(&response.access_token, user.id);
    let now = chrono::Utc::now().timestamp();
    Ok(Tokens {
        access_token: response.access_token,
        refresh_token: response.refresh_token,
        expires_at: response.expires_in.map(|n| now + n.clamp(1, 31_536_000)),
        refresh_expires_at: response
            .refresh_token_expires_in
            .map(|n| now + n.clamp(1, 31_536_000)),
        subject: user.id,
        login: user.login,
    })
}
fn persist_tokens(tokens: &Tokens, interactive: bool) -> AppResult<()> {
    let (_, service) = STORE.get().ok_or_else(unavailable)?;
    github_credentials::save(service, &serde_json::to_vec(tokens)?, interactive)
}

// Callers own EXCLUSIVE through this commit and cleanup, even if their waiter is dropped.
// SESSION stays locked across OS persistence to preserve save/delete ordering.
async fn commit_tokens(tokens: Tokens, generation: u64, new_login: bool) -> AppResult<()> {
    tokio::task::spawn_blocking(move || {
        #[cfg(test)]
        if QA_FAIL_COMMIT_JOIN.swap(false, std::sync::atomic::Ordering::SeqCst) { panic!("QA commit join failure before session lock"); }
        let mut s = session().write().unwrap();
        if s.generation != generation { return Err(AppError::cancelled()); }
        preference(false)?;
        persist_tokens(&tokens, new_login)?;
        preference(true)?;
        if new_login { install(&mut s, tokens); }
        else { s.status.expires_at = tokens.expires_at; s.tokens = Some(tokens); }
        Ok(())
    }).await.map_err(|_| transport_error())?
}
#[cfg(test)]
static QA_FAIL_COMMIT_JOIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn authorization(epoch: &Lease) -> std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<Option<String>>> + Send + '_>> {
    Box::pin(async move {
    epoch.check()?;
    let old = session().read().unwrap().tokens.clone();
    let Some(old) = old else {
        return Ok(None);
    };
    if old
        .expires_at
        .is_none_or(|t| t > chrono::Utc::now().timestamp() + 60)
    {
        return Ok(Some(old.access_token));
    }
    // Rotation owns its lifetime; dataset cancellation only drops the JoinHandle.
    let epoch = epoch.clone();
    tokio::spawn(async move { refresh_authorization(epoch).await }).await
        .map_err(|_| transport_error())?
    })
}
async fn refresh_authorization(epoch: Lease) -> AppResult<Option<String>> {
    let _refresh = EXCLUSIVE.lock().await;
    epoch.check()?;
    let old = session()
        .read()
        .unwrap()
        .tokens
        .clone()
        .ok_or_else(unavailable)?;
    if old
        .expires_at
        .is_none_or(|t| t > chrono::Utc::now().timestamp() + 60)
    {
        return Ok(Some(old.access_token));
    }
    let result = async {
        if old
            .refresh_expires_at
            .is_some_and(|t| t <= chrono::Utc::now().timestamp())
        {
            return Err(unavailable());
        }
        let refresh = old.refresh_token.as_ref().ok_or_else(unavailable)?;
        tokio::task::spawn_blocking(|| preference(false)).await.map_err(|_| transport_error())??;
        let value = post("refresh", serde_json::json!({"refresh_token":refresh})).await?;
        let next = validate_token(value, Some(old.subject), &epoch).await?;
        let access = next.access_token.clone();
        commit_tokens(next, epoch.generation, false).await?;
        Ok(Some(access))
    }
    .await;
    if result.is_err() {
        let generation = epoch.generation;
        tokio::task::spawn_blocking(move || {
          let mut s = session().write().unwrap();
          if s.generation == generation {
            // A consumed/rotated refresh token must never be retried after an ambiguous result.
            s.tokens = None;
            s.advance_generation();
            s.status.state = "reconnect".into();
            s.status.message =
                Some("Cần kết nối lại GitHub; không gửi lại token làm mới cũ.".into());
            let _ = preference(false);
          }
        }).await.map_err(|_| transport_error())?;
    }
    if result.is_err() { publish_status(); }
    result
}

pub async fn connect(open: impl FnOnce(String) -> AppResult<()> + Send + 'static) -> AppResult<Status> {
    connect_with_intent(open, None, None).await
}
pub async fn connect_with_intent(open: impl FnOnce(String) -> AppResult<()> + Send + 'static, id: Option<String>, generation: Option<u64>) -> AppResult<Status> {
    let intent = LoginIntent::parse(id, generation)?;
    // Even a queued login cancelled before its first poll ends as CANCELLED, not busy.
    check_intent(&mut session().write().unwrap(), intent.as_ref())?;
    let _connect = EXCLUSIVE.try_lock().map_err(|_| {
        AppError::conflict(
            "GITHUB_AUTH_IN_PROGRESS",
            "Đang kết nối GitHub",
            "Hãy hoàn tất hoặc hủy lượt đăng nhập hiện tại.",
            None,
        )
    })?;
    let cancel = Arc::new(Notify::new());
    let epoch = {
        let mut s = session().write().unwrap();
        check_intent(&mut s, intent.as_ref())?;
        let epoch = Lease { generation: s.generation, subject: s.tokens.as_ref().map(|t|t.subject.to_string()).unwrap_or_else(||"anonymous".into()) };
        s.active_intent = intent;
        s.cancel = Some(cancel.clone());
        s.status.state = "connecting".into();
        epoch
    };
    publish_status();
    // Like rotation, login owns its lifetime. Dropping an IPC waiter must not drop
    // EXCLUSIVE while a blocking Keychain commit/its cleanup is still running.
    tokio::spawn(async move {
      let _connect = _connect;
      let generation = epoch.generation;
      let result = connect_inner(open, epoch, cancel.clone()).await;
      tokio::task::spawn_blocking(move || {
        let mut s = session().write().unwrap();
        if s.cancel.as_ref().is_some_and(|current| Arc::ptr_eq(current, &cancel)) {
            s.cancel = None;
            s.active_intent = None;
        }
        if result.is_err() && s.generation == generation {
        s.status.state = if s.tokens.is_some() {
            "connected"
        } else {
            "reconnect"
        }
        .into();
        s.status.message = result
            .as_ref()
            .err()
            .map(|e| format!("{} ({})", e.message, e.code));
        }
        result
      }).await.map_err(|_| transport_error())?
    }).await.map_err(|_| transport_error())?
}
async fn connect_inner(open: impl FnOnce(String) -> AppResult<()>, epoch: Lease, cancel: Arc<Notify>) -> AppResult<Status> {
    epoch.check()?;
    let (_, client_id) = config()?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(600);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| transport_error())?;
    let authority = listener
        .local_addr()
        .map_err(|_| transport_error())?
        .to_string();
    let callback = format!("http://{authority}/github/callback");
    let state = random()?;
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    epoch.check()?;
    let start = post(
        "session",
        serde_json::json!({"state":state,"challenge":challenge,"redirect_uri":callback}),
    )
    .await?;
    epoch.check()?;
    let session_id = start["session_id"]
        .as_str()
        .ok_or_else(transport_error)?
        .to_string();
    if start["client_id"].as_str() != Some(client_id) {
        return Err(unavailable());
    }
    let mut auth = url::Url::parse("https://github.com/login/oauth/authorize").unwrap();
    auth.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &callback)
        .append_pair("scope", "offline_access")
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    epoch.check()?;
    open(auth.into())?;
    let wait = async {
        loop {
            let (mut stream, _) = listener.accept().await.map_err(|_| transport_error())?;
            let mut bytes = Vec::new();
            let mut buf = [0u8; 1024];
            let read = tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while !bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).await?;
                    if n == 0 || bytes.len() + n > 8192 {
                        return Err(std::io::Error::other("invalid callback"));
                    }
                    bytes.extend_from_slice(&buf[..n]);
                }
                Ok::<(), std::io::Error>(())
            })
            .await;
            let code = if matches!(read, Ok(Ok(()))) {
                parse_callback(&bytes, &authority, &state)
            } else {
                Err(unavailable())
            };
            let (status, message) = if code.is_ok() {
                ("200 OK", "You can return to Skillhub.")
            } else {
                ("400 Bad Request", "Invalid or expired sign-in callback.")
            };
            let response=format!("HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{message}",message.len());
            let _ = stream.write_all(response.as_bytes()).await;
            match code {
                Ok(code) => return Ok(code),
                Err(e) if e.code == "GITHUB_AUTH_DENIED" => return Err(e),
                _ => continue,
            }
        }
    };
    let code = tokio::select! {
        _=cancel.notified()=>return Err(AppError::cancelled()),
        result=tokio::time::timeout_at(deadline,wait)=>result.map_err(|_|unavailable())??,
    };
    drop(listener);
    epoch.check()?;
    let value = post(
        "exchange",
        serde_json::json!({"session_id":session_id,"state":state,"code":code,"verifier":verifier}),
    )
    .await?;
    let tokens = validate_token(value, None, &epoch).await?;
    commit_tokens(tokens, epoch.generation, true).await?;
    Ok(status())
}
fn parse_callback(bytes: &[u8], authority: &str, expected: &str) -> AppResult<String> {
    let request = std::str::from_utf8(bytes).map_err(|_| unavailable())?;
    let mut first = request.lines().next().unwrap_or("").split_whitespace();
    if first.next() != Some("GET") {
        return Err(unavailable());
    }
    let path = first.next().ok_or_else(unavailable)?;
    let host = request.lines().skip(1).find_map(|l| {
        l.split_once(':')
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim())
    });
    if host != Some(authority) || !path.starts_with("/github/callback?") {
        return Err(unavailable());
    }
    let url = url::Url::parse(&format!("http://{authority}{path}")).map_err(|_| unavailable())?;
    let pairs = url.query_pairs().collect::<Vec<_>>();
    let one = |key: &str| -> AppResult<String> {
        let values = pairs
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.to_string())
            .collect::<Vec<_>>();
        if values.len() != 1 {
            return Err(unavailable());
        }
        Ok(values[0].clone())
    };
    if one("state")? != expected {
        return Err(unavailable());
    }
    if pairs.iter().any(|(k, _)| k == "error") {
        return Err(AppError::conflict(
            "GITHUB_AUTH_DENIED",
            "Đã hủy cấp quyền GitHub",
            "Không thay đổi dữ liệu Thư viện.",
            None,
        ));
    }
    let code = one("code")?;
    if code.is_empty() || code.len() > 2048 {
        return Err(unavailable());
    }
    Ok(code)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exchange_diagnostics_never_echo_untrusted_provider_values() {
        let e = exchange_error(
            &serde_json::json!({"error":"incorrect_client_credentials","error_description":"TEST-ONLY-secret","access_token":"TEST-ONLY-token"}),
        );
        assert_eq!(e.code, "GITHUB_CLIENT_CONFIGURATION");
        assert!(!serde_json::to_string(&e).unwrap().contains("TEST-ONLY"));
        let e = exchange_error(
            &serde_json::json!({"error":"invalid_token_response","phase":"scope_type"}),
        );
        assert_eq!(e.data.unwrap()["phase"], "scope_type");
        let e = exchange_error(
            &serde_json::json!({"error":"TEST-ONLY-secret","phase":"TEST-ONLY-token"}),
        );
        assert!(!serde_json::to_string(&e).unwrap().contains("TEST-ONLY"));
    }
    #[test]
    fn callback_validates_state_host_path_duplicates_and_denial() {
        let req = |query: &str| {
            format!("GET /github/callback?{query} HTTP/1.1\r\nHost: 127.0.0.1:49123\r\n\r\n")
        };
        assert_eq!(
            parse_callback(
                req("state=expected&code=ok").as_bytes(),
                "127.0.0.1:49123",
                "expected"
            )
            .unwrap(),
            "ok"
        );
        for query in [
            "state=wrong&code=ok",
            "state=expected&state=expected&code=ok",
            "state=expected&code=a&code=b",
            "code=ok",
        ] {
            assert!(parse_callback(req(query).as_bytes(), "127.0.0.1:49123", "expected").is_err());
        }
        assert!(parse_callback(
            req("state=expected&code=ok").as_bytes(),
            "localhost:49123",
            "expected"
        )
        .is_err());
        assert_eq!(
            parse_callback(
                req("state=expected&error=access_denied").as_bytes(),
                "127.0.0.1:49123",
                "expected"
            )
            .unwrap_err()
            .code,
            "GITHUB_AUTH_DENIED"
        );
        assert_eq!(random().unwrap().len(), 43);
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct SourceRate {
    subject: String,
    repo: String,
    deadline: i64,
}
fn source_rates() -> &'static std::sync::Mutex<Vec<SourceRate>> {
    static RATES: OnceLock<std::sync::Mutex<Vec<SourceRate>>> = OnceLock::new();
    RATES.get_or_init(Default::default)
}
pub fn source_rate(repo: &str) -> Option<i64> {
    let subject = lease().subject;
    source_rate_for(repo, &subject)
}
pub fn source_rate_for(repo: &str, subject: &str) -> Option<i64> {
    source_rates()
        .lock()
        .unwrap()
        .iter()
        .find(|r| {
            r.subject == subject && r.repo == repo && r.deadline > chrono::Utc::now().timestamp()
        })
        .map(|r| r.deadline)
}
pub fn remember_source_rate(epoch: &Lease, repo: &str, seconds: u64) -> AppResult<()> {
    let mut rates = source_rates().lock().unwrap();
    let now = chrono::Utc::now().timestamp();
    rates.retain(|r| r.deadline > now && !(r.subject == epoch.subject && r.repo == repo));
    rates.push(SourceRate {
        subject: epoch.subject.clone(),
        repo: repo.into(),
        deadline: now + seconds.min(86_400) as i64,
    });
    if rates.len() > 1000 {
        rates.remove(0);
    }
    if let Some((path, _)) = STORE.get() {
        let parent = path.parent().ok_or_else(unavailable)?;
        std::fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut temp, &*rates)?;
        temp.as_file().sync_all()?;
        temp.persist(path.with_file_name("github-quota.json"))
            .map_err(|_| unavailable())?;
    }
    Ok(())
}

#[cfg(test)]
static QA_ENDPOINT: OnceLock<String> = OnceLock::new();
#[cfg(test)]
pub(crate) fn qa_identity_url() -> Option<String> {
    QA_ENDPOINT.get().map(|base| format!("{base}/user"))
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[tokio::test]
    async fn auth_lifecycle_isolated_process() {
        // No process-global auth mutation may cancel another parallel Library/Marketplace test.
        if std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "services::github_auth::lifecycle_tests::auth_lifecycle_isolated_process",
                    "--nocapture",
                ])
                .env("SKILLHUB_AUTH_QA_CHILD", "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            print!("{}", String::from_utf8_lossy(&output.stdout));
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        QA_ENDPOINT
            .set(format!("http://{}", listener.local_addr().unwrap()))
            .unwrap();
        let refreshes = Arc::new(AtomicUsize::new(0));
        let requests = refreshes.clone();
        let server = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let refreshes = requests.clone();
                tokio::spawn(async move {
                    let mut data = vec![];
                    let mut chunk = [0u8; 8192];
                    let header_end = loop {
                        let n = stream.read(&mut chunk).await.unwrap();
                        assert!(n > 0);
                        data.extend_from_slice(&chunk[..n]);
                        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                            break i + 4;
                        }
                    };
                    let header = String::from_utf8_lossy(&data[..header_end]).to_string();
                    let length = header
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|n| n.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    while data.len() < header_end + length {
                        let n = stream.read(&mut chunk).await.unwrap();
                        assert!(n > 0);
                        data.extend_from_slice(&chunk[..n]);
                    }
                    let body = if header.starts_with("POST /session ") {
                        serde_json::json!({"session_id":"s".repeat(43),"client_id":"qa-client"})
                    } else if header.starts_with("GET /user ") {
                        serde_json::json!({"id":42,"login":"qa-public-user"})
                    } else if header.starts_with("POST /refresh ") {
                        refreshes.fetch_add(1, Ordering::SeqCst);
                        serde_json::json!({"access_token":"qa-rotated-access","refresh_token":"qa-rotated-refresh","expires_in":3600,"refresh_token_expires_in":86400,"token_type":"bearer","scope":""})
                    } else {
                        serde_json::json!({"access_token":"qa-initial-access","refresh_token":"qa-initial-refresh","expires_in":1,"refresh_token_expires_in":86400,"token_type":"bearer","scope":"offline_access"})
                    };
                    // Even in QA, custom hosts must never receive an Authorization header.
                    assert!(!header.to_lowercase().contains("authorization:"));
                    let text = body.to_string();
                    let response=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",text.len());
                    stream.write_all(response.as_bytes()).await.unwrap();
                });
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let pref = dir.path().join("auth/connection.state");
        initialize(pref.clone(), "com.skillhub.auth-qa".into());
        let old = lease();
        let open = |url: String| -> AppResult<()> {
            let url = url::Url::parse(&url).unwrap();
            let q = url
                .query_pairs()
                .collect::<std::collections::HashMap<_, _>>();
            let mut callback = url::Url::parse(&q["redirect_uri"]).unwrap();
            callback
                .query_pairs_mut()
                .append_pair("state", &q["state"])
                .append_pair("code", "one-time-qa-code");
            tokio::spawn(async move {
                reqwest::get(callback).await.unwrap();
            });
            Ok(())
        };
        let events=Arc::new(std::sync::Mutex::new(Vec::<String>::new()));let observed=events.clone();
        set_status_callback(Arc::new(move |value| {observed.lock().unwrap().push(value.state);}));
        let db = crate::core::db::Database::open(&dir.path().join("library")).unwrap();
        let group=crate::services::library::save_group(&db,None,"Auth QA Group",None,None).unwrap();
        let package_dir=dir.path().join("auth-data-package");std::fs::create_dir(&package_dir).unwrap();
        std::fs::write(package_dir.join("SKILL.md"),"---\nname: auth-data-fixture\ndescription: QA\n---\n\nPreserve these bytes.\n").unwrap();
        std::fs::write(package_dir.join("fixture.txt"),b"Preserve package and installed file bytes.").unwrap();
        let package=db.cas().unwrap().store_package(&package_dir,false).unwrap();
        {let conn=db.conn.lock().unwrap();
         crate::services::library::store_package_metadata_tx(&conn,&package).unwrap();
         conn.execute("INSERT INTO skills(skill_uuid,display_name,slug,package_hash,group_uuid,revision,state,created_at,updated_at) VALUES ('auth-data-fixture','Auth Data','auth-data-fixture',?1,?2,4,'active','qa','qa')",rusqlite::params![package.package_hash,group.group_uuid]).unwrap();
         crate::core::db::Database::upsert_skill_fts(&conn,"auth-data-fixture","Auth Data","QA",&package.skill_md_text,true).unwrap();
        }
        let agent_root=dir.path().join("qa-agent/skills");std::fs::create_dir_all(&agent_root).unwrap();
        let agent=crate::services::agents::agent_save(&db,crate::services::agents::AgentSaveInput{agent_uuid:None,display_name:"Auth QA Agent".into(),global_root:agent_root.to_string_lossy().into_owned(),supports_project:false,project_subdir:None}).unwrap();
        let installed=agent_root.join("auth-data-fixture");std::fs::create_dir(&installed).unwrap();
        for file in ["SKILL.md","fixture.txt"] {std::fs::copy(package_dir.join(file),installed.join(file)).unwrap();}
        {let conn=db.conn.lock().unwrap();
         conn.execute("INSERT INTO physical_installations(physical_key,canonical_path,observed_hash,owner_skill_uuid,owner_snapshot_name,ownership,presence,integrity,safety,verified_at) VALUES ('auth-qa-physical',?1,?2,'auth-data-fixture','Auth Data','managed','present','ok','safe','qa')",rusqlite::params![installed.to_string_lossy(),package.package_hash]).unwrap();
         conn.execute("INSERT INTO agent_consumers(physical_key,agent_uuid,scope) VALUES ('auth-qa-physical',?1,'Global')",[&agent.agent_uuid]).unwrap();
         let joined:i64=conn.query_row("SELECT COUNT(*) FROM skills s JOIN groups g ON g.group_uuid=s.group_uuid JOIN packages p ON p.package_hash=s.package_hash JOIN physical_installations i ON i.owner_skill_uuid=s.skill_uuid JOIN agent_consumers c ON c.physical_key=i.physical_key JOIN agents a ON a.agent_uuid=c.agent_uuid WHERE s.skill_uuid='auth-data-fixture' AND g.is_system=0",[],|r|r.get(0)).unwrap();assert_eq!(joined,1);
        }
        crate::services::library::editor_open(&db,"auth-data-fixture").unwrap();
        crate::services::library::editor_save_draft(&db,"auth-data-fixture","Auth QA unsaved journal",true).unwrap();
        let data_snapshot=|| {
            let conn=db.conn.lock().unwrap();let mut result=Vec::new();
            for table in ["skills","packages","groups","agents","physical_installations","agent_consumers","editor_drafts","sync_stores","skills_fts"] {
                let mut stmt=conn.prepare(&format!("SELECT * FROM {table} ORDER BY rowid")).unwrap();let columns=stmt.column_count();
                let rows=stmt.query_map([],|row|{(0..columns).map(|i|Ok(format!("{:?}",row.get_ref(i)?))).collect::<rusqlite::Result<Vec<String>>>()}).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
                result.push((table.to_string(),rows));
            }
            result
        };
        let before_data=data_snapshot();let package_bytes=std::fs::read(db.cas().unwrap().package_dir(&package.package_hash).join("SKILL.md")).unwrap();
        let before_files=["SKILL.md","fixture.txt"].map(|file| (file,std::fs::read(installed.join(file)).unwrap(),std::fs::read(db.cas().unwrap().package_dir(&package.package_hash).join(file)).unwrap()));
        for table in ["skills","packages","agents","physical_installations","agent_consumers","editor_drafts"] {
            assert!(db.conn.lock().unwrap().query_row(&format!("SELECT COUNT(*) FROM {table}"),[],|r|r.get::<_,i64>(0)).unwrap()>0);
        }
        let mut data_checkpoints=Vec::new();
        let mut check_data=|stage| {
            assert_eq!(data_snapshot(),before_data);
            for (file,installed_bytes,cas_bytes) in &before_files {assert_eq!(&std::fs::read(installed.join(file)).unwrap(),installed_bytes);assert_eq!(&std::fs::read(db.cas().unwrap().package_dir(&package.package_hash).join(file)).unwrap(),cas_bytes);}
            data_checkpoints.push(stage);
        };
        assert_eq!(connect(open).await.unwrap().subject, Some(42));
        check_data("login");
        assert_eq!(events.lock().unwrap().first().map(String::as_str),Some("connecting"));
        assert_eq!(*github_credentials::QA_SAVE_POLICIES.lock().unwrap(),vec![true]);
        assert_eq!(old.check().unwrap_err().code, "CANCELLED");
        let active_status = serde_json::to_string(&status()).unwrap();
        assert!(
            !active_status.contains("qa-initial-access")
                && !active_status.contains("qa-initial-refresh")
        );
        let sql =
            serde_json::to_string(&crate::commands::read_app_payload(&db, false, true).unwrap())
                .unwrap();
        assert!(!sql.contains("qa-initial-access") && !sql.contains("qa-initial-refresh"));
        let (backup, _) = crate::services::transfer::create_local_backup(
            &db,
            &dir.path().join("backups").to_string_lossy(),
            "qa_auth",
        )
        .unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(backup).unwrap()).unwrap();
        for i in 0..archive.len() {
            use std::io::Read;
            let mut bytes = Vec::new();
            archive
                .by_index(i)
                .unwrap()
                .read_to_end(&mut bytes)
                .unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(
                !text.contains("qa-initial-access")
                    && !text.contains("qa-initial-refresh")
                    && !text.contains("github-public-marketplace")
            );
        }
        let current = lease();
        let (a, b) = tokio::join!(authorization(&current), authorization(&current));
        assert_eq!(a.unwrap().as_deref(), Some("qa-rotated-access"));
        assert_eq!(b.unwrap().as_deref(), Some("qa-rotated-access"));
        assert_eq!(refreshes.load(Ordering::SeqCst), 1);
        assert_eq!(*github_credentials::QA_SAVE_POLICIES.lock().unwrap(),vec![true,false]);
        assert_eq!(lease().generation, current.generation);
        check_data("rotation");
        // A saved Keychain bundle survives a process-style memory clear; restore keeps subject identity.
        session().write().unwrap().tokens = None;
        restore(false).unwrap();
        assert_eq!(lease().subject, "42");
        check_data("restore");
        let current = lease();
        remember_source_rate(&current, "source-qa", 60).unwrap();
        assert!(source_rate("source-qa").is_some());
        // Rotation succeeded remotely but saving failed: never restore/retry the consumed old token.
        session()
            .write()
            .unwrap()
            .tokens
            .as_mut()
            .unwrap()
            .expires_at = Some(0);
        github_credentials::QA_FAIL_SAVE.store(true, Ordering::SeqCst);
        assert!(authorization(&current).await.is_err());
        github_credentials::QA_FAIL_SAVE.store(false, Ordering::SeqCst);
        assert_eq!(status().state, "reconnect");
        assert_eq!(std::fs::read(&pref).unwrap(), b"disabled");
        assert_eq!(refreshes.load(Ordering::SeqCst), 2);
        check_data("save_failure");
        assert!(authorization(&current).await.is_err());
        assert_eq!(refreshes.load(Ordering::SeqCst), 2);
        restore(false).unwrap();
        session().write().unwrap().tokens.as_mut().unwrap().expires_at=Some(0);
        let before_join_failure=lease();
        QA_FAIL_COMMIT_JOIN.store(true,Ordering::SeqCst);
        assert!(authorization(&before_join_failure).await.is_err());
        assert_eq!(status().state,"reconnect");
        assert_eq!(std::fs::read(&pref).unwrap(),b"disabled");
        assert_eq!(refreshes.load(Ordering::SeqCst),3);
        check_data("commit_join_failure");
        assert!(authorization(&before_join_failure).await.is_err());
        assert_eq!(refreshes.load(Ordering::SeqCst),3);
        restore(false).unwrap();
        let before_disconnect = lease();
        github_credentials::QA_FAIL_DELETE.store(true, Ordering::SeqCst);
        assert!(disconnect().is_err());
        assert_eq!(status().state, "disconnect_pending");
        check_data("delete_failure");
        assert_eq!(lease().subject, "anonymous");
        assert_eq!(before_disconnect.check().unwrap_err().code, "CANCELLED");
        assert_eq!(std::fs::read(&pref).unwrap(), b"disabled");
        github_credentials::QA_FAIL_DELETE.store(false, Ordering::SeqCst);
        assert_eq!(disconnect().unwrap().state, "anonymous");
        check_data("logout");
        assert!(github_credentials::load("ignored", false).is_err());
        let serialized = serde_json::to_string(&status()).unwrap();
        assert!(!serialized.contains("access_token"));
        assert!(!serialized.contains("refresh_token"));
        for file in [pref.clone(), pref.with_file_name("github-quota.json")] {
            let text = std::fs::read_to_string(file).unwrap();
            assert!(!text.contains("qa-initial"));
            assert!(!text.contains("qa-rotated"));
        }
        let cancelled = connect(|_| {
            cancel();
            Ok(())
        })
        .await;
        assert_eq!(cancelled.unwrap_err().code, "CANCELLED");
        check_data("cancel");
        assert_eq!(status().state, "anonymous");
        assert!(github_credentials::load("ignored", false).is_err());
        server.abort();
        assert_eq!(data_snapshot(),before_data);
        for (file,installed_bytes,cas_bytes) in before_files {assert_eq!(std::fs::read(installed.join(file)).unwrap(),installed_bytes);assert_eq!(std::fs::read(db.cas().unwrap().package_dir(&package.package_hash).join(file)).unwrap(),cas_bytes);}
        assert_eq!(std::fs::read(db.cas().unwrap().package_dir(&package.package_hash).join("SKILL.md")).unwrap(),package_bytes);
        let conn=db.conn.lock().unwrap();assert_eq!(conn.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
        let mut counts=std::collections::BTreeMap::new();
        for table in ["skills","packages","agents","physical_installations","agent_consumers","editor_drafts"] {counts.insert(table,conn.query_row(&format!("SELECT COUNT(*) FROM {table}"),[],|r|r.get::<_,i64>(0)).unwrap());}
        let proof=serde_json::json!({"row_counts":counts,"custom_group_rows":conn.query_row("SELECT COUNT(*) FROM groups WHERE is_system=0",[],|r|r.get::<_,i64>(0)).unwrap(),"checkpoints":data_checkpoints,"valid_linked_join_rows":1,"snapshot_precedes_login":true,"linked_tables_unchanged":true,"package_bytes_unchanged":true,"installed_bytes_unchanged":true,"revision_uuid_group_state_unchanged":true,"integrity_check":"ok","foreign_key_errors":0,"native_start_hint_observed":true,"real_agent_installations_tested":false});
        if let Ok(path)=std::env::var("SKILLHUB_AUTH_FOLLOWUP_EVIDENCE") {std::fs::write(std::path::Path::new(&path).join("data-before-after.json"),serde_json::to_vec_pretty(&proof).unwrap()).unwrap();}
        println!("AUTH_DATA: {proof}");
        println!("AUTH_QA: PKCE callback, exact-host header isolation, single-flight rotation, restore, Keychain-save failure, local disconnect/delete failure, stale-generation fence and secret-free status/storage passed");
    }
}

#[cfg(test)]
#[path = "review_auth_probes.rs"]
pub(crate) mod review_probes;

#[cfg(test)]
mod followup_review_probe {
    use super::*;
    #[tokio::test(flavor="current_thread")]
    async fn cancel_immediately_after_connect_must_prevent_opening_the_browser() {
        if std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_none() {
            let output=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","services::github_auth::followup_review_probe::cancel_immediately_after_connect_must_prevent_opening_the_browser","--nocapture"]).env("SKILLHUB_AUTH_QA_CHILD","1").output().unwrap();
            assert!(output.status.success(),"{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));print!("{}",String::from_utf8_lossy(&output.stdout));return;
        }
        let dir=tempfile::tempdir().unwrap();initialize(dir.path().join("auth.state"),"qa.review.cancel".into());
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();QA_ENDPOINT.set(format!("http://{}",listener.local_addr().unwrap())).unwrap();
        let server=tokio::spawn(async move {
            loop {
                let(mut stream,_)=listener.accept().await.unwrap();
                tokio::spawn(async move {let mut bytes=[0u8;8192];let _=stream.read(&mut bytes).await.unwrap();
                    let body=serde_json::json!({"session_id":"s".repeat(43),"client_id":"qa-client"}).to_string();
                    let response=format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());stream.write_all(response.as_bytes()).await.unwrap();
                });
            }
        });
        let opened=Arc::new(std::sync::atomic::AtomicBool::new(false));let observed=opened.clone();
        let pending=connect(move |_|{observed.store(true,std::sync::atomic::Ordering::SeqCst);Ok(())});tokio::pin!(pending);
        // Poll the public entry point once, then click Cancel before the spawned task runs.
        tokio::select!{biased; _=&mut pending=>panic!("login unexpectedly completed"), _=std::future::ready(())=>{}}
        let handle_before_cancel=session().read().unwrap().cancel.is_some();let before=lease().generation;
        cancel();let after=lease().generation;
        let browser_opened=tokio::time::timeout(std::time::Duration::from_secs(2),async{while !opened.load(std::sync::atomic::Ordering::SeqCst){tokio::task::yield_now().await;}}).await.is_ok();
        // Cleanly finish the invocation even when the first cancel was lost.
        if browser_opened{cancel();}
        let result=tokio::time::timeout(std::time::Duration::from_secs(3),&mut pending).await.unwrap();
        server.abort();let _=server.await;
        let error=result.unwrap_err();
        println!("REVIEW_EARLY_CANCEL handle_before_cancel={handle_before_cancel} generation_before={before} generation_after_first_cancel={after} browser_opened_after_cancel={browser_opened} final_error={}",error.code);
        assert!(!browser_opened,"Cancel must not be acknowledged before the native login can receive it");
        assert!(handle_before_cancel);assert_eq!(after,before+1);assert_eq!(error.code,"CANCELLED");
    }
}
