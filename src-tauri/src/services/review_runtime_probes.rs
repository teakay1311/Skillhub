// Regression probes for 401 and queued logout; compiled only in the test binary.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{net::TcpListener, io::{AsyncReadExt,AsyncWriteExt}};

async fn server(status: u16) -> (String,Arc<AtomicUsize>,Arc<std::sync::atomic::AtomicBool>,tokio::task::JoinHandle<()>) {
    let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let hits=Arc::new(AtomicUsize::new(0));
    let old_auth=Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (count,auth)=(hits.clone(),old_auth.clone());
    let task=tokio::spawn(async move {
        while let Ok((mut stream,_))=listener.accept().await {
            let mut buf=[0u8;8192];let n=stream.read(&mut buf).await.unwrap();
            let text=String::from_utf8_lossy(&buf[..n]);
            auth.store(text.contains("Bearer REVIEW-FAKE-ACCESS"),Ordering::SeqCst);
            count.fetch_add(1,Ordering::SeqCst);
            let body="{}";
            let _=stream.write_all(format!("HTTP/1.1 {status} QA\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await;
        }
    });
    (base,hits,old_auth,task)
}

#[tokio::test]
async fn revoked_session_must_surface_reconnect_not_silent_cancel() {
    if crate::services::github_auth::review_probes::isolated("services::github_runtime::review_probes::revoked_session_must_surface_reconnect_not_silent_cancel") { return; }
    assert!(std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_some());
    let dir=tempfile::tempdir().unwrap();
    crate::services::github_auth::review_probes::seed_review_session(dir.path().join("auth.state"),false);
    let (base,hits,_,task)=server(401).await;
    REVIEW_LOOPBACK.set(base).unwrap();
    let db=crate::core::db::Database::open(&dir.path().join("library")).unwrap();
    let repo=crate::services::marketplace::marketplace_add_repo(&db,"review/catalog").unwrap();
    let error=crate::services::marketplace::marketplace_refresh_index_mode(&db,Some(&repo.repo_id),None,false).await.unwrap_err();
    println!("REVIEW_INVALIDATION: http_calls={}; native_error={}; backend_state={}; backend_generation={}",hits.load(Ordering::SeqCst),error.code,crate::services::github_auth::status().state,crate::services::github_auth::status().generation);
    task.abort();
    assert_eq!(error.code,"GITHUB_RECONNECT","401 must not be replaced by a silent cancellation that skips status readback");
}

#[tokio::test]
async fn queued_request_must_not_send_after_disconnect() {
    if crate::services::github_auth::review_probes::isolated("services::github_runtime::review_probes::queued_request_must_not_send_after_disconnect") { return; }
    assert!(std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_some());
    let dir=tempfile::tempdir().unwrap();
    crate::services::github_auth::review_probes::seed_review_session(dir.path().join("auth.state"),false);
    let (base,hits,old_auth,task)=server(200).await;
    REVIEW_LOOPBACK.set(base).unwrap();
    let permits=runtime().unwrap().api.clone().acquire_many_owned(2).await.unwrap();
    let pending=client(false).unwrap().get("https://api.github.com/repos/review/catalog").send();
    tokio::pin!(pending);
    tokio::select! { biased; _=&mut pending=>panic!("must wait for API permit"), _=tokio::task::yield_now()=>{} }
    assert_eq!(hits.load(Ordering::SeqCst),0);
    crate::services::github_auth::disconnect().unwrap();
    drop(permits);
    let result=pending.await;
    println!("REVIEW_QUEUED_LOGOUT: backend_state={}; requests_received_after_logout={}; prior_fake_authorization_received={}; final_error={}",crate::services::github_auth::status().state,hits.load(Ordering::SeqCst),old_auth.load(Ordering::SeqCst),result.err().map(|e|e.code).unwrap_or_default());
    task.abort();
    assert_eq!(hits.load(Ordering::SeqCst),0,"queued request must check auth generation again after acquiring permits");
}
