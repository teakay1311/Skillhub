//! Shared GitHub transport. Permits live until the response body is consumed.
use crate::core::error::{AppError, AppResult};
use reqwest::{
    header::{HeaderMap, HeaderValue, USER_AGENT},
    StatusCode,
};
use serde::de::DeserializeOwned;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::Semaphore;
struct Runtime {
    client: reqwest::Client,
    http: Arc<Semaphore>,
    api: Arc<Semaphore>,
    background: Arc<Semaphore>,
    background_api: Arc<Semaphore>,
    deadlines: Mutex<HashMap<String, i64>>,
    quotas: Mutex<HashMap<String, Quota>>,
}
fn runtime() -> AppResult<&'static Runtime> {
    static R: OnceLock<Result<Runtime, String>> = OnceLock::new();
    R.get_or_init(|| {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static("SkillManager/1.0"));
        headers.insert(
            "Accept",
            HeaderValue::from_static("application/vnd.github+json"),
        );
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers)
            .timeout(Duration::from_secs(25))
            .build()
            .map(|client| Runtime {
                client,
                http: Arc::new(Semaphore::new(4)),
                api: Arc::new(Semaphore::new(2)),
                background: Arc::new(Semaphore::new(2)),
                background_api: Arc::new(Semaphore::new(1)),
                deadlines: Mutex::new(HashMap::new()),
                quotas: Mutex::new(HashMap::new()),
            })
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| AppError::internal(e.clone()))
}
#[derive(Clone)]
pub struct Client {
    background: bool,
    pub(crate) auth: super::github_auth::Lease,
}
pub fn client(background: bool) -> AppResult<Client> {
    runtime()?;
    Ok(Client { background, auth: super::github_auth::lease() })
}
pub struct Request {
    request: reqwest::RequestBuilder,
    url: Option<url::Url>,
    background: bool,
    auth: super::github_auth::Lease,
    explicit_token: Option<String>,
    quota_subject: Option<String>,
}
impl Client {
    pub fn get(&self, url: impl AsRef<str>) -> Request {
        let parsed = url::Url::parse(url.as_ref()).ok();
        Request {
            request: runtime().unwrap().client.get({
                #[cfg(test)] { review_destination(url.as_ref()) }
                #[cfg(not(test))] { url.as_ref().to_owned() }
            }),
            url: parsed,
            background: self.background,
            auth: self.auth.clone(),
            explicit_token: None,
            quota_subject: None,
        }
    }
}
impl Request {
    pub fn header(mut self, name: reqwest::header::HeaderName, value: &str) -> Self {
        self.request = self.request.header(name, value);
        self
    }
    pub async fn send(self) -> AppResult<Response> {
        let runtime = runtime()?;
        self.auth.check()?;
        let url = self
            .url
            .as_ref()
            .ok_or_else(|| AppError::validation("URL GitHub không hợp lệ."))?;
        if is_pinned_markdown(url) {
            if let Some(body) = cached_content(url.as_str()) {
                return Ok(Response {
                    context: url.to_string(),
                    status: StatusCode::OK,
                    headers: HeaderMap::new(),
                    body,
                });
            }
        }
        let is_api = url.path() == "/user" || url.path().starts_with("/repos/") || url.path().starts_with("/search/");
        let kind = if url.path().starts_with("/search/") {
            "search"
        } else {
            "core"
        };
        let subject=self.quota_subject.as_deref().unwrap_or(&self.auth.subject);
        let key = format!("{}:{subject}:{kind}", url.origin().ascii_serialization());
        let secondary = format!("{}:secondary", url.origin().ascii_serialization());
        let check_quota = || -> AppResult<()> {
            let now = chrono::Utc::now().timestamp();
            let deadlines = runtime.deadlines.lock().unwrap();
            if let Some(deadline) = [deadlines.get(&key), deadlines.get(&secondary)]
                .into_iter()
                .flatten()
                .copied()
                .max()
                .filter(|d| *d > now)
            {
                return Err(AppError::network(
                    "RATE_LIMITED",
                    "Đang chờ GitHub cho phép thử lại",
                    "Đã giữ dữ liệu hiện có.",
                    Some((deadline - now) as u64),
                ));
            }
            Ok(())
        };
        let limit = if url.path().contains("/git/trees/") {
            8 * 1024 * 1024
        } else if is_api {
            2 * 1024 * 1024
        } else if url.path().ends_with("/SKILL.md") {
            1024 * 1024
        } else {
            100 * 1024 * 1024
        };
        for attempt in 0..2 {
            check_quota()?;
            self.auth.check()?;
            let mut request = self.request.try_clone().ok_or_else(|| AppError::internal("Không thể lặp yêu cầu GitHub."))?;
            // No default Authorization header: raw/CDN/custom/mock hosts never receive credentials.
            if authorized_endpoint(url) {
                if let Some(token) = match &self.explicit_token { Some(token)=>Some(token.clone()), None=>super::github_auth::authorization(&self.auth).await? } {
                    request = request.bearer_auth(token);
                }
            }
            self.auth.check()?;
            let mut permits = Vec::new();
            // Background jobs cannot fill all interactive HTTP/API slots.
            if self.background {
                permits.push(
                    runtime
                        .background
                        .clone()
                        .acquire_owned()
                        .await
                        .map_err(|_| AppError::cancelled())?,
                );
                if is_api {
                    permits.push(
                        runtime
                            .background_api
                            .clone()
                            .acquire_owned()
                            .await
                            .map_err(|_| AppError::cancelled())?,
                    );
                }
            }
            if is_api {
                permits.push(
                    runtime
                        .api
                        .clone()
                        .acquire_owned()
                        .await
                        .map_err(|_| AppError::cancelled())?,
                );
            }
            permits.push(
                runtime
                    .http
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| AppError::cancelled())?,
            );
            check_quota()?;
            self.auth.check()?;
            if cfg!(test) && std::env::var_os("SKILLHUB_QA_HTTP_TRACE").is_some() {
                eprintln!("QA_HTTP request {}", url);
            }
            let response = request.send().await;
            match response {
                Ok(mut response) => {
                    if cfg!(test) && std::env::var_os("SKILLHUB_QA_HTTP_TRACE").is_some() {
                        eprintln!("QA_HTTP response {} {}", url, response.status());
                    }
                    if response.status().is_server_error() && attempt == 0 {
                        drop(response);
                        drop(permits);
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    let status = response.status();
                    let mut headers = response.headers().clone();
                    if is_api {
                        let number=|name|headers.get(name).and_then(|v|v.to_str().ok()).and_then(|s|s.parse::<i64>().ok());
                        if let (Some(remaining),Some(limit),Some(reset_at))=(number("x-ratelimit-remaining"),number("x-ratelimit-limit"),number("x-ratelimit-reset")) {
                            let resource=headers.get("x-ratelimit-resource").and_then(|v|v.to_str().ok()).unwrap_or(kind).to_string();
                            runtime.quotas.lock().unwrap().insert(format!("{subject}:{resource}"),Quota{resource,remaining,limit,reset_at});
                            if remaining==0 && reset_at>chrono::Utc::now().timestamp(){
                                let mut deadlines=runtime.deadlines.lock().unwrap();
                                let deadline=deadlines.entry(key.clone()).or_default(); *deadline=(*deadline).max(reset_at);
                            }
                        }
                    }
                    let mut body = Vec::new();
                    let mut failed = None;
                    { // Error bodies identify GitHub's secondary rate limit as well.
                        loop {
                            match response.chunk().await {
                                Ok(Some(chunk)) => {
                                    if body.len() + chunk.len() > limit {
                                        return Err(AppError::validation(
                                            "Phản hồi GitHub vượt giới hạn dung lượng.",
                                        ));
                                    }
                                    body.extend_from_slice(&chunk);
                                }
                                Ok(None) => break,
                                Err(error) => {
                                    failed = Some(error);
                                    break;
                                }
                            }
                        }
                    }
                    if matches!(status.as_u16(),403|429) {
                        let now=chrono::Utc::now().timestamp();
                        let primary=headers.get("x-ratelimit-remaining").and_then(|v|v.to_str().ok())==Some("0");
                        let retry=headers.get("retry-after").and_then(|v|v.to_str().ok()).and_then(|v|v.parse::<i64>().ok()).map(|n|now+n.max(1));
                        let message=String::from_utf8_lossy(&body).to_ascii_lowercase();
                        if primary || status.as_u16()==429 || retry.is_some() || message.contains("secondary rate limit") || message.contains("abuse detection") {
                            let reset=if primary {headers.get("x-ratelimit-reset").and_then(|v|v.to_str().ok()).and_then(|v|v.parse::<i64>().ok())}else{None};
                            let deadline=retry.into_iter().chain(reset).max().unwrap_or(now+60).max(now+1);
                            let mut deadlines=runtime.deadlines.lock().unwrap();
                            let old=deadlines.entry(key.clone()).or_default();*old=(*old).max(deadline);
                            if !primary {let old=deadlines.entry(secondary.clone()).or_default();*old=(*old).max(deadline);}
                            // Preserve secondary/body-only throttling for every caller's error mapper.
                            headers.insert("retry-after", HeaderValue::from_str(&(deadline-now).to_string()).unwrap());
                        }
                    }
                    drop(response);
                    drop(permits);
                    if let Some(error) = failed {
                        if attempt == 0 {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            continue;
                        }
                        return Err(AppError::network(
                            "GITHUB_OFFLINE",
                            "Không đọc đủ phản hồi GitHub",
                            format!("{}: {error:?}", url),
                            None,
                        ));
                    }
                    if status.as_u16()==401 && self.explicit_token.is_none() && authorized_endpoint(url) && self.auth.subject!="anonymous" {
                        return Err(super::github_auth::invalidate(&self.auth));
                    }
                    self.auth.check()?;
                    if is_pinned_markdown(url) && status.is_success() {
                        remember_content(url.as_str(), &body);
                    }
                    return Ok(Response {
                        context: url.to_string(),
                        status,
                        headers,
                        body,
                    });
                }
                Err(e) => {
                    drop(permits);
                    if attempt == 0 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    return Err(AppError::network(
                        "GITHUB_OFFLINE",
                        "Không thể kết nối GitHub",
                        e.to_string(),
                        None,
                    ));
                }
            }
        }
        unreachable!()
    }
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Quota { pub resource:String, pub remaining:i64, pub limit:i64, pub reset_at:i64 }
pub fn quotas(subject:&str) -> Vec<Quota> {
    runtime().map(|r|r.quotas.lock().unwrap().iter().filter(|(key,_)|key.starts_with(&format!("{subject}:"))).map(|(_,value)|value.clone()).collect()).unwrap_or_default()
}
fn token_bucket(token:&str) -> String {
    use sha2::{Digest,Sha256};
    format!("pending-{}",hex::encode(Sha256::digest(token.as_bytes())))
}
pub fn identify_quota(token:&str, id:u64) {
    if let Ok(runtime)=runtime(){
        let pending=token_bucket(token);
        for resource in ["core","search"] {
            { let mut quotas=runtime.quotas.lock().unwrap();
              if let Some(quota)=quotas.remove(&format!("{pending}:{resource}")) { quotas.insert(format!("{id}:{resource}"),quota); }
            }
            let mut deadlines=runtime.deadlines.lock().unwrap();
            if let Some(deadline)=deadlines.remove(&format!("https://api.github.com:{pending}:{resource}")) { let entry=deadlines.entry(format!("https://api.github.com:{id}:{resource}")).or_default(); *entry=(*entry).max(deadline); }
        }
    }
}
pub async fn identity(token:&str, epoch:&super::github_auth::Lease) -> AppResult<serde_json::Value> {
    let endpoint="https://api.github.com/user".to_string();
    #[cfg(test)] let endpoint=super::github_auth::qa_identity_url().unwrap_or(endpoint);
    let mut request=client(false)?.get(endpoint);
    request.auth=epoch.clone();
    request.explicit_token=Some(token.into());
    request.quota_subject=Some(token_bucket(token));
    let response=Box::pin(request.send()).await?;
    if !response.status().is_success(){return Err(super::marketplace::map_github_error(response.status(),response.headers()));}
    response.json().await
}

pub(crate) fn authorized_endpoint(url: &url::Url) -> bool {
    url.scheme()=="https" && url.host_str()==Some("api.github.com") && url.port().is_none()
        && url.username().is_empty() && url.password().is_none()
        && (url.path()=="/user" || url.path().starts_with("/repos/") || url.path()=="/search/repositories")
}

pub struct Response {
    context: String,
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}
impl Response {
    pub fn status(&self) -> StatusCode {
        self.status
    }
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }
    pub async fn chunk(&mut self) -> AppResult<Option<Vec<u8>>> {
        if self.body.is_empty() {
            Ok(None)
        } else {
            Ok(Some(std::mem::take(&mut self.body)))
        }
    }
    pub async fn bytes(self) -> AppResult<Vec<u8>> {
        Ok(self.body)
    }
    pub async fn text(self) -> AppResult<String> {
        String::from_utf8(self.body)
            .map_err(|_| AppError::validation("Nội dung GitHub không phải UTF-8."))
    }
    pub async fn json<T: DeserializeOwned>(self) -> AppResult<T> {
        if cfg!(test) && std::env::var_os("SKILLHUB_QA_HTTP_TRACE").is_some() {
            eprintln!("QA_HTTP body {} bytes={}", self.context, self.body.len());
        }
        serde_json::from_slice(&self.body).map_err(|e| {
            AppError::validation(format!("JSON GitHub không hợp lệ ({}): {e}", self.context))
        })
    }
}
// Immutable commit URLs only. Half of the 32 MiB session budget is reserved for
// pinned Markdown; discovery retains at most the other half, with conservative accounting.
type ContentCache = std::collections::VecDeque<(String, Vec<u8>, std::time::Instant)>;
fn content_cache() -> &'static Mutex<ContentCache> {
    static C: OnceLock<Mutex<ContentCache>> = OnceLock::new();
    C.get_or_init(Default::default)
}
fn is_pinned_markdown(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("raw.githubusercontent.com")
        && url.query().is_none()
        && url.path().ends_with("/SKILL.md")
        && url
            .path()
            .split('/')
            .nth(3)
            .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn cached_content(key: &str) -> Option<Vec<u8>> {
    let mut cache = content_cache().lock().unwrap();
    cache.retain(|(_, _, at)| at.elapsed() < Duration::from_secs(86400));
    let i = cache.iter().position(|(url, ..)| url == key)?;
    let row = cache.remove(i)?;
    let bytes = row.1.clone();
    cache.push_back(row);
    Some(bytes)
}
fn remember_content(key: &str, body: &[u8]) {
    let mut cache = content_cache().lock().unwrap();
    cache.retain(|(url, _, at)| url != key && at.elapsed() < Duration::from_secs(86400));
    cache.push_back((key.into(), body.to_vec(), std::time::Instant::now()));
    while cache
        .iter()
        .map(|(url, bytes, _)| url.len() + bytes.len() + 512)
        .sum::<usize>()
        > 16 * 1024 * 1024
    {
        cache.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    struct Server {
        url: String,
        calls: Arc<AtomicUsize>,
        maximum: Arc<AtomicUsize>,
        task: tokio::task::JoinHandle<()>,
    }
    impl Drop for Server {
        fn drop(&mut self) {
            self.task.abort();
        }
    }
    async fn server(status: u16, body: Vec<u8>, extra: &'static str) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let calls = Arc::new(AtomicUsize::new(0));
        let active = Arc::new(AtomicUsize::new(0));
        let maximum = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let m = maximum.clone();
        let body = Arc::new(body);
        let task = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let c = c.clone();
                let a = active.clone();
                let m = m.clone();
                let b = body.clone();
                tokio::spawn(async move {
                    let mut req = [0u8; 4096];
                    let _ = stream.read(&mut req).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    let n = a.fetch_add(1, Ordering::SeqCst) + 1;
                    m.fetch_max(n, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    let header=format!("HTTP/1.1 {status} response\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",b.len());
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&b).await;
                    a.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        Server {
            url,
            calls,
            maximum,
            task,
        }
    }
    #[test]
    fn credentials_are_only_allowed_on_the_official_api_and_approved_paths() {
        for value in ["https://api.github.com/user","https://api.github.com/repos/qa/catalog","https://api.github.com/search/repositories?q=skill"] {
            assert!(authorized_endpoint(&url::Url::parse(value).unwrap()));
        }
        for value in ["http://api.github.com/user","https://api.github.com.evil.test/user","https://evil.test/repos/qa/catalog","https://api.github.com:8443/user","https://token@api.github.com/user","https://raw.githubusercontent.com/qa/catalog/main/SKILL.md","https://codeload.github.com/qa/catalog/zip/main","https://api.github.com/unknown"] {
            assert!(!authorized_endpoint(&url::Url::parse(value).unwrap()));
        }
    }
    #[tokio::test]
    async fn secondary_limit_body_reaches_the_error_mapper_without_poisoning_ordinary_forbidden() {
        let server=server(403,b"{\"message\":\"secondary rate limit\"}".to_vec(),"").await;
        let response=client(false).unwrap().get(format!("{}/repos/qa/catalog",server.url)).send().await.unwrap();
        let error=super::super::marketplace::map_github_error(response.status(),response.headers());
        assert_eq!(error.code,"RATE_LIMITED");assert!(error.retry_after_secs.unwrap()>0);
    }
    #[tokio::test]
    async fn ag_03_permission_denial_does_not_set_quota_cooldown() {
        let denied=server(403,b"{\"message\":\"Forbidden\"}".to_vec(),"x-ratelimit-remaining: 57\r\nx-ratelimit-reset: 9999999999\r\n").await;
        for _ in 0..2 {let response=client(false).unwrap().get(format!("{}/repos/qa/private",denied.url)).send().await.unwrap();assert_eq!(response.status().as_u16(),403);}
        assert_eq!(denied.calls.load(Ordering::SeqCst),2);
    }
    #[tokio::test]
    async fn system_consistency_transport_limits_api_and_background_slots() {
        let server = server(200, b"{}".to_vec(), "").await;
        let mut jobs = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let url = format!("{}/repos/qa/test", server.url);
            jobs.spawn(async move {
                client(false)
                    .unwrap()
                    .get(url)
                    .send()
                    .await
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
            });
        }
        while let Some(r) = jobs.join_next().await {
            r.unwrap();
        }
        assert!(server.maximum.load(Ordering::SeqCst) <= 2);
        assert_eq!(server.calls.load(Ordering::SeqCst), 8);
        server.maximum.store(0, Ordering::SeqCst);
        for _ in 0..4 {
            let url = format!("{}/repos/qa/test", server.url);
            jobs.spawn(async move {
                client(true)
                    .unwrap()
                    .get(url)
                    .send()
                    .await
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
            });
        }
        while let Some(r) = jobs.join_next().await {
            r.unwrap();
        }
        assert_eq!(server.maximum.load(Ordering::SeqCst), 1);
    }
    #[tokio::test]
    async fn system_consistency_transport_cooldown_prevents_early_http_and_caps_metadata() {
        let rate = server(429, b"{}".to_vec(), "Retry-After: 60\r\n").await;
        let c = client(false).unwrap();
        drop(
            c.get(format!("{}/search/repositories", rate.url))
                .send()
                .await
                .unwrap(),
        );
        let e = c
            .get(format!("{}/repos/qa/test", rate.url))
            .send()
            .await
            .err()
            .unwrap();
        assert_eq!(e.code, "RATE_LIMITED");
        assert_eq!(rate.calls.load(Ordering::SeqCst), 1);
        let big = server(200, vec![b' '; 2 * 1024 * 1024 + 1], "").await;
        assert!(c
            .get(format!("{}/repos/qa/test", big.url))
            .send()
            .await
            .is_err());
    }
}

pub(crate) async fn repository_slot() -> AppResult<tokio::sync::OwnedSemaphorePermit> {
    static S: OnceLock<Arc<Semaphore>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(2)))
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| AppError::cancelled())
}

pub(crate) fn prime_markdown(url: &url::Url, body: &str) {
    if is_pinned_markdown(url) {
        remember_content(url.as_str(), body.as_bytes());
    }
}

#[cfg(test)]
mod body_retry_test {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    #[tokio::test]
    async fn truncated_body_retries_once_without_returning_partial_content() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://127.0.0.1:{}/repos/qa/body",
            listener.local_addr().unwrap().port()
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let server = tokio::spawn(async move {
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buffer = [0; 4096];
                stream.read(&mut buffer).await.unwrap();
                count.fetch_add(1, Ordering::SeqCst);
                stream
                    .write_all(if attempt == 0 {
                        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nx"
                    } else {
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                    })
                    .await
                    .unwrap();
            }
        });
        let response = client(false).unwrap().get(url).send().await.unwrap();
        assert_eq!(response.bytes().await.unwrap(), b"{}");
        server.await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}

#[cfg(test)]
static REVIEW_LOOPBACK: OnceLock<String> = OnceLock::new();
#[cfg(test)]
fn review_destination(url: &str) -> String {
    #[cfg(test)]
    if let Some(base)=REVIEW_LOOPBACK.get() {
        if let Some(path)=url.strip_prefix("https://api.github.com") { return format!("{base}{path}"); }
    }
    url.to_owned()
}
#[cfg(test)]
#[path = "review_runtime_probes.rs"]
mod review_probes;
