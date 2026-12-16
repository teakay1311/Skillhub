use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use rand::RngCore;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::services::token_store::{TokenBundle, TokenStore};

pub const GOOGLE_DRIVE_APPDATA_SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
// Desktop client IDs are public app identifiers, not user credentials.
const BUNDLED_GOOGLE_CLIENT_ID: &str = include_str!("../../google-oauth-client-id.txt");

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: String,
    pub userinfo_url: String,
}

fn configured_secret(runtime: Option<&str>, compiled: Option<&str>) -> Option<String> {
    runtime
        .filter(|s| !s.trim().is_empty())
        .or(compiled)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn configured_client_id(
    runtime: Option<&str>,
    compiled: Option<&str>,
    bundled: &str,
) -> Option<String> {
    [runtime, compiled, Some(bundled)]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|id| !id.is_empty())
        .map(str::to_owned)
}

async fn accept_callback<F, Fut>(
    mut accept: F,
) -> std::io::Result<(tokio::net::TcpStream, std::net::SocketAddr)>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<
        Output = std::io::Result<(tokio::net::TcpStream, std::net::SocketAddr)>,
    >,
{
    loop {
        match accept().await {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::Interrupted
                        | std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::ConnectionAborted
                ) =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            result => return result,
        }
    }
}

impl OAuthConfig {
    pub fn from_env() -> AppResult<Self> {
        let client_id = configured_client_id(
            std::env::var("SKILL_MANAGER_GOOGLE_CLIENT_ID").ok().as_deref(),
            option_env!("SKILL_MANAGER_GOOGLE_CLIENT_ID"),
            BUNDLED_GOOGLE_CLIENT_ID,
        )
        .ok_or_else(|| {
            AppError::validation(
                "Chưa cấu hình SKILL_MANAGER_GOOGLE_CLIENT_ID cho Google OAuth Desktop.",
            )
        })?;
        let client_secret = configured_secret(
            std::env::var("SKILL_MANAGER_GOOGLE_CLIENT_SECRET").ok().as_deref(),
            option_env!("SKILL_MANAGER_GOOGLE_CLIENT_SECRET"),
        );
        let oauth_base = std::env::var("SKILL_MANAGER_OAUTH_BASE").ok().filter(|_| cfg!(test));
        let (auth_url, token_url, revoke_url, userinfo_url) = match oauth_base {
            Some(base) => {
                let b = base.trim_end_matches('/');
                (
                    format!("{}/auth", b),
                    format!("{}/token", b),
                    format!("{}/revoke", b),
                    format!("{}/userinfo", b),
                )
            }
            None => (
                "https://accounts.google.com/o/oauth2/v2/auth".into(),
                "https://oauth2.googleapis.com/token".into(),
                "https://oauth2.googleapis.com/revoke".into(),
                "https://openidconnect.googleapis.com/v1/userinfo".into(),
            ),
        };
        Ok(Self {
            client_id,
            client_secret,
            auth_url,
            token_url,
            revoke_url,
            userinfo_url,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthStartResult {
    pub authorize_url: String,
    pub redirect_uri: String,
    pub state: String,
}

pub struct PendingOAuthSession {
    pub listener: TcpListener,
    pub redirect_uri: String,
    pub code_verifier: String,
    pub state: String,
    pub nonce: String,
    pub config: OAuthConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthSignInOutcome {
    pub account_sub: String,
    pub email: String,
    pub display_name: String,
    pub needs_first_setup: bool,
    pub workspace_switched_account: bool,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdTokenClaims {
    iss: String,
    aud: String,
    sub: String,
    exp: i64,
    nonce: Option<String>,
    email: Option<String>,
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UserInfoResponse {
    sub: String,
    email: Option<String>,
    name: Option<String>,
}

fn random_urlsafe(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Starts a real Desktop OAuth 2.0 PKCE S256 flow on an ephemeral localhost loopback port (§9, §17.1, AC42).
pub async fn start_oauth_session(config: OAuthConfig) -> AppResult<(OAuthStartResult, PendingOAuthSession)> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| AppError::internal(format!("Không thể mở cổng loopback OAuth cục bộ: {}", e)))?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{}/oauth/callback", port);

    let code_verifier = random_urlsafe(48);
    let code_challenge = pkce_challenge_s256(&code_verifier);
    let state = random_urlsafe(24);
    let nonce = random_urlsafe(24);

    let mut url = Url::parse(&config.auth_url)
        .map_err(|e| AppError::internal(format!("URL OAuth không hợp lệ: {}", e)))?;
    url.query_pairs_mut()
        .append_pair("client_id", &config.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair(
            "scope",
            "openid email profile https://www.googleapis.com/auth/drive.appdata",
        )
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("nonce", &nonce)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");

    let start = OAuthStartResult {
        authorize_url: url.to_string(),
        redirect_uri: redirect_uri.clone(),
        state: state.clone(),
    };

    let session = PendingOAuthSession {
        listener,
        redirect_uri,
        code_verifier,
        state,
        nonce,
        config,
    };

    Ok((start, session))
}

/// Waits for the browser loopback callback, exchanges PKCE code, verifies OIDC claims + drive.appdata scope,
/// saves tokens to macOS Keychain (`TokenStore`), and registers the account with §22.5 re-consent tracking.
pub async fn complete_oauth_session(
    db: &Database,
    store: Arc<dyn TokenStore>,
    session: PendingOAuthSession,
    timeout_secs: u64,
) -> AppResult<OAuthSignInOutcome> {
    let (stream, parsed_cb) = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), async {
        loop {
            let (mut stream, _) = accept_callback(|| session.listener.accept()).await?;
            let mut buf = [0u8; 8192];
            let Ok(Ok(n))=tokio::time::timeout(std::time::Duration::from_secs(2),async {
                let mut n=0;
                while n<buf.len() {
                    let count=stream.read(&mut buf[n..]).await?;
                    if count==0 {break;}
                    n+=count;
                    if buf[..n].contains(&b'\n') {return Ok::<usize,std::io::Error>(n);}
                }
                Ok(0)
            }).await else{continue;};
            if n==0 {continue;}
            let req = String::from_utf8_lossy(&buf[..n]);
            let target = req.split_whitespace().nth(1).unwrap_or("/");
            if let Ok(url) = Url::parse(&format!("http://127.0.0.1{}", target)) {
                if url.path() == "/oauth/callback" && url.query_pairs().any(|(k,v)|k=="state" && v==session.state) && url.query_pairs().any(|(k,_)| k=="code" || k=="error") {
                    return Ok::<_,AppError>((stream,url));
                }
            }
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
        }
    }).await.map_err(|_| AppError::cancelled())??;
    let params_map: HashMap<String, String> = parsed_cb
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    async fn send_html(mut s: tokio::net::TcpStream, status: &str, body: &str) {
        let resp = format!(
            "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<!doctype html><html><body style='font-family:-apple-system,sans-serif;padding:40px;text-align:center'>{}</body></html>",
            status, body
        );
        let _ = s.write_all(resp.as_bytes()).await;
        let _ = s.shutdown().await;
    }

    if let Some(_err_code) = params_map.get("error") {
        send_html(
            stream,
            "200 OK",
            "<h2>Đăng nhập đã bị hủy</h2><p>Bạn có thể đóng tab này và quay lại Skill Manager.</p>",
        )
        .await;
        return Err(AppError::cancelled());
    }

    let returned_state = params_map.get("state").map(String::as_str).unwrap_or("");
    if returned_state != session.state {
        send_html(
            stream,
            "400 Bad Request",
            "<h2>Lỗi xác thực state</h2><p>Vui lòng thử đăng nhập lại từ ứng dụng.</p>",
        )
        .await;
        return Err(AppError::security_blocked(
            "Lỗi xác thực OAuth",
            "Tham số state OAuth không khớp.",
        ));
    }

    let code = params_map
        .get("code")
        .cloned()
        .ok_or_else(|| AppError::validation("Thiếu mã ủy quyền (code) từ Google."))?;

    // Exchange authorization code with PKCE verifier
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| AppError::internal(format!("Không thể tạo HTTP client OAuth: {}", e)))?;

    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code),
        ("client_id", session.config.client_id.clone()),
        ("redirect_uri", session.redirect_uri.clone()),
        ("code_verifier", session.code_verifier.clone()),
    ];
    if let Some(ref secret) = session.config.client_secret {
        form.push(("client_secret", secret.clone()));
    }

    let token_resp = client
        .post(&session.config.token_url)
        .form(&form)
        .send()
        .await
        .map_err(|e| {
            AppError::network(
                "OAUTH_NETWORK",
                "Không thể kết nối máy chủ Google OAuth",
                format!("Lỗi kết nối: {}", e),
                None,
            )
        })?;

    if !token_resp.status().is_success() {
        let st = token_resp.status().as_u16();
        return Err(AppError::network(
            "OAUTH_TOKEN_ERROR",
            "Đổi mã OAuth thất bại",
            format!("Máy chủ Google OAuth trả về mã lỗi HTTP {}.", st),
            None,
        ));
    }

    let tok: TokenEndpointResponse = token_resp.json().await.map_err(|e| {
        AppError::internal(format!("Phản hồi token OAuth không đúng định dạng JSON: {}", e))
    })?;

    // Verify required drive.appdata scope was granted (§17.1, AC42)
    let granted_scope = tok.scope.clone().unwrap_or_default();
    if !granted_scope
        .split_whitespace()
        .any(|s| s == GOOGLE_DRIVE_APPDATA_SCOPE)
    {
        return Err(AppError::permission(
            "Tài khoản chưa cấp quyền truy cập thư mục dữ liệu ứng dụng Google Drive (drive.appdata).",
        ));
    }

    // Verify OIDC id_token claims (iss, aud, nonce, exp, sub) when present, else verify via userinfo
    let (account_sub, email, display_name) = if let Some(ref id_jwt) = tok.id_token {
        let claims = verify_id_token_claims(id_jwt, &session.config.client_id, &session.nonce)?;
        (
            claims.sub,
            claims.email.unwrap_or_else(|| "unknown@google".into()),
            claims.name.unwrap_or_else(|| "Người dùng Google".into()),
        )
    } else {
        let uresp = client
            .get(&session.config.userinfo_url)
            .bearer_auth(&tok.access_token)
            .send()
            .await
            .map_err(|e| {
                AppError::network(
                    "OAUTH_USERINFO",
                    "Không thể đọc thông tin tài khoản Google",
                    format!("{}", e),
                    None,
                )
            })?;
        if !uresp.status().is_success() {
            return Err(AppError::permission("Không thể xác minh danh tính tài khoản Google."));
        }
        let ui: UserInfoResponse = uresp.json().await.map_err(|e| {
            AppError::internal(format!("Dữ liệu userinfo không hợp lệ: {}", e))
        })?;
        (
            ui.sub,
            ui.email.unwrap_or_else(|| "unknown@google".into()),
            ui.name.unwrap_or_else(|| "Người dùng Google".into()),
        )
    };

    let expires_at = Utc::now().timestamp() + tok.expires_in.unwrap_or(3600).max(60);
    let bundle = TokenBundle {
        account_sub: account_sub.clone(),
        email: email.clone(),
        display_name: display_name.clone(),
        access_token: tok.access_token,
        refresh_token: tok.refresh_token,
        id_token: tok.id_token,
        scope: granted_scope,
        expires_at_epoch_secs: expires_at,
    };
    // Never overwrite a credential which is still pending deletion.
    finish_token_removal(db, &store)?;
    store.save(&account_sub, &bundle)?;
    db.set_meta(&format!("reauth_{account_sub}"), "0")?;

    // Register or update sync_accounts with strict §22.5 multi-account isolation & re-consent check!
    let workspace_uuid = db
        .get_meta("workspace_uuid")?
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let prev_active_sub = db.get_meta("active_sync_account_sub")?;
    let last_bound_sub = db.get_meta("last_bound_sync_account_sub")?;
    let workspace_switched_account = last_bound_sub
        .as_deref()
        .map(|s| !s.is_empty() && s != account_sub)
        .unwrap_or(false)
        || prev_active_sub
            .as_deref()
            .map(|s| !s.is_empty() && s != account_sub)
            .unwrap_or(false);

    let device_name = hostname_fallback();
    let local_device_uuid = match db.get_meta("local_device_uuid")? {
        Some(id) if !id.is_empty() => id,
        _ => {
            let id = uuid::Uuid::new_v4().to_string();
            db.set_meta("local_device_uuid", &id)?;
            id
        }
    };
    let needs_first_setup = {
        let conn = db.conn.lock().unwrap();
        let existing: Option<(Option<String>, i64)> = conn
            .query_row(
                "SELECT workspace_binding_uuid, enabled FROM sync_accounts WHERE account_sub = ?1",
                params![account_sub],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        match existing {
            Some((binding, enabled)) => {
                // §22.5 (AC118): If user switched away to another account or binding doesn't match workspace, require re-consent!
                let needs = workspace_switched_account
                    || binding.as_deref() != Some(workspace_uuid.as_str())
                    || enabled == 0;
                if needs {
                    conn.execute(
                        "UPDATE sync_accounts SET email = ?1, display_name = ?2, enabled = 0, paused = 1, workspace_binding_uuid = NULL WHERE account_sub = ?3",
                        params![email, display_name, account_sub],
                    )?;
                } else {
                    conn.execute(
                        "UPDATE sync_accounts SET email = ?1, display_name = ?2 WHERE account_sub = ?3",
                        params![email, display_name, account_sub],
                    )?;
                }
                needs
            }
            None => {
                let dataset_uuid = uuid::Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT INTO sync_accounts (
                        account_sub, email, display_name, dataset_uuid, dataset_epoch,
                        workspace_binding_uuid, enabled, paused, auto_sync, device_uuid, device_name
                     ) VALUES (?1, ?2, ?3, ?4, 1, NULL, 0, 1, 1, ?5, ?6)",
                    params![
                        account_sub,
                        email,
                        display_name,
                        dataset_uuid,
                        local_device_uuid,
                        device_name
                    ],
                )?;
                true
            }
        }
    };

    db.set_meta("active_sync_account_sub", &account_sub)?;
    if workspace_switched_account {
        db.set_meta("workspace_switched_account", "1")?;
    } else {
        db.set_meta("workspace_switched_account", "0")?;
    }

    db.append_log(
        "oauth_signin",
        "Đăng nhập Google Drive",
        &format!("Đã xác thực tài khoản {} (sub={}...)", email, &account_sub.chars().take(6).collect::<String>()),
    )?;

    send_html(
        stream,
        "200 OK",
        "<h2>Đã xác thực Google thành công</h2><p>Bạn có thể đóng tab này và quay lại Skill Manager.</p>",
    )
    .await;

    Ok(OAuthSignInOutcome {
        account_sub,
        email,
        display_name,
        needs_first_setup,
        workspace_switched_account,
    })
}

/// Validates OIDC ID Token payload claims (iss, aud, nonce, exp, sub — §17.1, AC42).
fn verify_id_token_claims(jwt: &str, expected_client_id: &str, expected_nonce: &str) -> AppResult<IdTokenClaims> {
    let parts: Vec<&str> = jwt.split('.').collect();
    if parts.len() != 3 {
        return Err(AppError::security_blocked(
            "ID Token không hợp lệ",
            "Định dạng JWT từ máy chủ xác thực không hợp lệ.",
        ));
    }
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| AppError::security_blocked("ID Token không hợp lệ", "Không thể giải mã payload JWT."))?;
    let claims: IdTokenClaims = serde_json::from_slice(&payload_bytes)
        .map_err(|_| AppError::security_blocked("ID Token không hợp lệ", "Payload JWT thiếu trường bắt buộc."))?;

    let valid_iss = claims.iss == "https://accounts.google.com"
        || claims.iss == "accounts.google.com"
        || (cfg!(test) && claims.iss.starts_with("http://127.0.0.1:"));
    if !valid_iss {
        return Err(AppError::security_blocked(
            "ID Token không hợp lệ",
            "Nhà phát hành (iss) của ID Token không khớp Google.",
        ));
    }
    if claims.aud != expected_client_id {
        return Err(AppError::security_blocked(
            "ID Token không hợp lệ",
            "Đối tượng (aud) của ID Token không khớp ứng dụng này.",
        ));
    }
    if claims.nonce.as_deref() != Some(expected_nonce) {
        return Err(AppError::security_blocked(
            "ID Token không hợp lệ",
            "Nonce OIDC không khớp phiên đăng nhập.",
        ));
    }
    if claims.exp <= Utc::now().timestamp() - 60 {
        return Err(AppError::security_blocked(
            "ID Token đã hết hạn",
            "Phiên xác thực đã hết hạn.",
        ));
    }
    if claims.sub.trim().is_empty() {
        return Err(AppError::security_blocked(
            "ID Token không hợp lệ",
            "Thiếu mã định danh tài khoản (sub).",
        ));
    }
    Ok(claims)
}

/// Returns a valid access token for `account_sub`, refreshing via `refresh_token` if expiring soon or `force_refresh == true`.
pub(crate) fn reauth_required() -> AppError {
    let mut err = AppError::permission("Phiên Google đã hết hạn. Vui lòng đăng nhập lại.");
    err.code = "GOOGLE_REAUTH".into();
    err
}

pub async fn ensure_valid_access_token(
    store: &Arc<dyn TokenStore>,
    account_sub: &str,
    config: &OAuthConfig,
    force_refresh: bool,
) -> AppResult<String> {
    static REFRESH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = REFRESH.lock().await;
    let bundle = store.load(account_sub)?.ok_or_else(|| reauth_required())?;

    let now = Utc::now().timestamp();
    if !force_refresh && bundle.expires_at_epoch_secs > now + 90 {
        return Ok(bundle.access_token);
    }

    let refresh_token = bundle
        .refresh_token
        .clone()
        .ok_or_else(|| reauth_required())?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| AppError::internal(format!("{}", e)))?;

    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token.clone()),
        ("client_id", config.client_id.clone()),
    ];
    if let Some(ref secret) = config.client_secret {
        form.push(("client_secret", secret.clone()));
    }

    let resp = client.post(&config.token_url).form(&form).send().await.map_err(|e| {
        AppError::network(
            "OAUTH_REFRESH_NET",
            "Không thể gia hạn phiên Google",
            format!("Lỗi mạng: {}", e),
            None,
        )
    })?;

    if !resp.status().is_success() {
        if resp.status().is_server_error() || resp.status().as_u16() == 429 {
            return Err(AppError::network(
                "GOOGLE_BUSY",
                "Google đang bận",
                "Vui lòng thử lại sau.",
                Some(60),
            ));
        }
        let status = resp.status().as_u16();
        let body = resp.json::<serde_json::Value>().await.unwrap_or_default();
        if body["error"] == "invalid_grant" || status == 401 {
            return Err(reauth_required());
        }
        return Err(AppError::network(
            "OAUTH_REFRESH_ERROR",
            "Không thể gia hạn phiên Google",
            format!("Google trả về HTTP {status}."),
            None,
        ));
    }

    let tok: TokenEndpointResponse = resp.json().await.map_err(|e| {
        AppError::internal(format!("Phản hồi gia hạn token không hợp lệ: {}", e))
    })?;

    let updated = TokenBundle {
        access_token: tok.access_token.clone(),
        refresh_token: tok.refresh_token.or(Some(refresh_token)),
        expires_at_epoch_secs: Utc::now().timestamp() + tok.expires_in.unwrap_or(3600).max(60),
        ..bundle
    };
    store.save(account_sub, &updated)?;
    Ok(tok.access_token)
}

fn finish_token_removal(db: &Database, store: &Arc<dyn TokenStore>) -> AppResult<()> {
    if let Some(sub) = db.get_meta("pending_token_removal")?.filter(|s| !s.is_empty()) {
        store.delete(&sub)?;
        db.set_meta("pending_token_removal", "")?;
    }
    Ok(())
}

// Local logout is durable before network I/O. A failed Keychain delete can be
// retried after restart without ever enabling the old session or storing a token.
pub async fn oauth_sign_out(
    db: &Database,
    ops: &crate::core::ops::OperationManager,
    store: &Arc<dyn TokenStore>,
    config_opt: Option<&OAuthConfig>,
    notify: impl FnOnce(&crate::core::models::SyncAccountDto),
) -> AppResult<crate::core::models::SyncAccountDto> {
    let (account, token) = {
        let busy = || AppError::validation("Đang hoàn tất đồng bộ hoặc chuyển kho. Vui lòng thử lại.");
        let _commit = ops.publishing.try_lock().map_err(|_| busy())?;
        let _dataset = ops.dataset_lock.try_write().map_err(|_| busy())?;
        ops.invalidate_cloud();
        // All previous cloud scopes are now cancelled. No new poll can access this dataset.
        let _single = tokio::time::timeout(std::time::Duration::from_secs(2), ops.sync_lock.lock())
            .await
            .map_err(|_| busy())?;
        let sub = db.get_meta("active_sync_account_sub")?.unwrap_or_default();
        let mut token = None;
        if !sub.is_empty() {
            token = store
                .load(&sub)
                .ok()
                .flatten()
                .filter(|b| b.account_sub == sub)
                .map(|b| b.refresh_token.unwrap_or(b.access_token));
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            tx.execute(
                "UPDATE sync_accounts SET enabled=0, paused=1 WHERE account_sub=?1",
                [&sub],
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO app_meta(key,value) VALUES
                        ('active_sync_account_sub',''),('pending_token_removal',?1)",
                [&sub],
            )?;
            let workspace: String = tx.query_row("SELECT value FROM app_meta WHERE key='workspace_uuid'", [], |r|r.get(0))?;
            tx.execute("DELETE FROM app_meta WHERE key=?1",
                [super::cloud_sync::conflict_state_key(&sub,&workspace)])?;
            tx.commit()?;
        }
        let removed = finish_token_removal(db, store);
        let account = super::cloud_sync::sync_account_status(db)?;
        notify(&account);
        removed?;
        db.append_log(
            "oauth_signout",
            "Đã đăng xuất Google",
            "Dữ liệu cục bộ được giữ nguyên.",
        )?;
        (account, token)
    };
    if let (Some(tok), Some(cfg)) = (token, config_opt) {
        if let Ok(client) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
        {
            let _ = client.post(&cfg.revoke_url).form(&[("token", tok)]).send().await;
        }
    }
    Ok(account)
}

#[cfg(test)]
#[tokio::test]
async fn logout_keeps_failed_deletion_disabled_across_restart() {
    use super::cloud_sync::sync_account_status;
    use crate::core::ops::OperationManager;
    struct Locked;
    impl TokenStore for Locked {
        fn load(&self, _: &str) -> AppResult<Option<TokenBundle>> {
            Ok(None)
        }
        fn save(&self, _: &str, _: &TokenBundle) -> AppResult<()> {
            unreachable!()
        }
        fn delete(&self, _: &str) -> AppResult<()> {
            Err(AppError::permission("Keychain"))
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let ops = OperationManager::new();
    let db = Database::open(tmp.path()).unwrap();
    db.set_meta("active_sync_account_sub", "one").unwrap();
    db.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO sync_accounts
        (account_sub,email,display_name,dataset_uuid,device_uuid,device_name,enabled,paused)
        VALUES ('one','user','user','data','device','device',1,0)",
            [],
        )
        .unwrap();
    let store: Arc<dyn TokenStore> = Arc::new(Locked);
    // A failed transaction must not clear the credential or claim successful logout.
    db.conn
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TEMP TRIGGER fail_logout BEFORE UPDATE ON sync_accounts
        BEGIN SELECT RAISE(ABORT,'write failed'); END;",
        )
        .unwrap();
    assert!(
        oauth_sign_out(&db, &ops, &store, None, |_| panic!("premature notification"))
            .await
            .is_err()
    );
    assert_eq!(
        db.get_meta("active_sync_account_sub").unwrap().as_deref(),
        Some("one")
    );
    db.conn
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_logout")
        .unwrap();
    let result = oauth_sign_out(&db, &ops, &store, None, |acc| assert!(!acc.signed_in)).await;
    assert_eq!(result.unwrap_err().code, "PERMISSION_DENIED");
    drop(db);
    let db = Database::open(tmp.path()).unwrap();
    assert!(!sync_account_status(&db).unwrap().signed_in);
    assert_eq!(
        db.get_meta("pending_token_removal").unwrap().as_deref(),
        Some("one")
    );
    let store: Arc<dyn TokenStore> = Arc::new(super::token_store::InMemoryTokenStore::new());
    oauth_sign_out(&db, &ops, &store, None, |_| {}).await.unwrap();
    assert_eq!(db.get_meta("pending_token_removal").unwrap().as_deref(), Some(""));
}

pub fn hostname_fallback() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("USER").map(|u| format!("Mac của {}", u)))
        .unwrap_or_else(|_| "MacBook cục bộ".into())
}

#[cfg(test)]
mod ag_callback_tests {
    use super::*;
    #[test]
    fn bundled_client_id_and_existing_overrides() {
        assert_eq!(
            configured_client_id(None, None, " desktop-client \n"),
            Some("desktop-client".into())
        );
        assert_eq!(
            configured_client_id(Some(" runtime "), Some("compiled"), "bundled"),
            Some("runtime".into())
        );
        assert_eq!(
            configured_client_id(Some(" "), Some(" compiled "), "bundled"),
            Some("compiled".into())
        );
        assert_eq!(
            configured_client_id(Some(" "), Some("\n"), " bundled "),
            Some("bundled".into())
        );
        assert_eq!(configured_client_id(None, None, "\n"), None);
    }
    #[test]
    fn secret_precedence() {
        assert_eq!(
            configured_secret(Some(" runtime "), Some("compiled")),
            Some("runtime".into())
        );
        assert_eq!(
            configured_secret(Some(" "), Some(" compiled ")),
            Some("compiled".into())
        );
        assert_eq!(configured_secret(None, None), None);
        assert_eq!(configured_secret(None, Some(" ")), None);
    }
    #[tokio::test]
    async fn callback_retries_and_obeys_outer_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client =
            tokio::spawn(async move { tokio::net::TcpStream::connect(addr).await.unwrap() });
        let errors = std::sync::atomic::AtomicUsize::new(0);
        let accepted = accept_callback(|| {
            let n = errors.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let listener = &listener;
            async move {
                match n {
                    0 => Err(std::io::ErrorKind::Interrupted.into()),
                    1 => Err(std::io::ErrorKind::ConnectionAborted.into()),
                    _ => listener.accept().await,
                }
            }
        })
        .await;
        assert!(accepted.is_ok());
        client.await.unwrap();
        let permanent =
            accept_callback(|| async { Err(std::io::ErrorKind::PermissionDenied.into()) }).await;
        assert_eq!(
            permanent.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert!(tokio::time::timeout(
            std::time::Duration::from_millis(120),
            accept_callback(|| async { Err(std::io::ErrorKind::WouldBlock.into()) })
        )
        .await
        .is_err());
        let task = tokio::spawn(accept_callback(|| async {
            Err(std::io::ErrorKind::WouldBlock.into())
        }));
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }
}

