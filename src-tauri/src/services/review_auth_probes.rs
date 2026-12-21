// Regression probes isolated in child processes with fake credentials and loopback HTTP.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test(flavor="current_thread")]
async fn r1_targeted_cancel_before_first_poll_needs_no_event_or_http() {
    if isolated("services::github_auth::review_probes::r1_targeted_cancel_before_first_poll_needs_no_event_or_http") { return; }
    let dir=tempfile::tempdir().unwrap();let pref=dir.path().join("auth.state");
    initialize(pref.clone(),"com.skillhub.targeted-qa".into());
    let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
    QA_ENDPOINT.set(format!("http://{}",listener.local_addr().unwrap())).unwrap();
    let id=uuid::Uuid::new_v4().to_string();let generation=lease().generation;
    let before=serde_json::to_value(status()).unwrap();let epoch=lease();
    let events=Arc::new(AtomicUsize::new(0));let seen=events.clone();
    set_status_callback(Arc::new(move |_|{seen.fetch_add(1,Ordering::SeqCst);}));
    let opened=Arc::new(AtomicUsize::new(0));let browser=opened.clone();
    let pending=connect_with_intent(move |_|{browser.fetch_add(1,Ordering::SeqCst);Ok(())},Some(id.clone()),Some(generation));
    // A different operation can own the serializer; this cancelled login never competes for it.
    let busy=EXCLUSIVE.lock().await;
    cancel_with_intent(Some(id),Some(generation)).unwrap();
    assert_eq!(serde_json::to_value(status()).unwrap(),before);assert!(epoch.check().is_ok());
    assert_eq!(pending.await.unwrap_err().code,"CANCELLED");
    assert!(tokio::time::timeout(std::time::Duration::from_millis(10),listener.accept()).await.is_err());
    assert_eq!(opened.load(Ordering::SeqCst),0);assert_eq!(events.load(Ordering::SeqCst),0);
    assert!(github_credentials::load("ignored",false).is_err());assert!(!pref.exists());
    assert!(session().read().unwrap().pending_cancels.is_empty());
    drop(busy);assert!(EXCLUSIVE.try_lock().is_ok());
    println!("R1_EARLY_TARGETED event_hints=0 browser_calls=0 http_calls=0 credential_saves=0 idle_lease_preserved=true");
}

#[tokio::test(flavor="current_thread")]
async fn r1_active_identity_duplicate_and_stale_cancel_cannot_cancel_the_next_login() {
    if isolated("services::github_auth::review_probes::r1_active_identity_duplicate_and_stale_cancel_cannot_cancel_the_next_login") { return; }
    let dir=tempfile::tempdir().unwrap();initialize(dir.path().join("auth.state"),"com.skillhub.targeted-qa".into());
    let id=uuid::Uuid::new_v4().to_string();let other=uuid::Uuid::new_v4().to_string();let generation=lease().generation;
    let pending=connect_with_intent(|_|panic!("cancelled before browser"),Some(id.clone()),Some(generation));tokio::pin!(pending);
    tokio::select!{biased; _=&mut pending=>panic!("must yield owned task"), _=std::future::ready(())=>{}}
    let epoch=lease();let before=serde_json::to_value(status()).unwrap();
    cancel_with_intent(Some(other.clone()),Some(generation)).unwrap();
    cancel_with_intent(Some(other),Some(generation)).unwrap();
    assert_eq!(session().read().unwrap().pending_cancels.len(),1);
    assert_eq!(serde_json::to_value(status()).unwrap(),before);assert!(epoch.check().is_ok());
    cancel_with_intent(Some(id.clone()),Some(generation)).unwrap();
    assert_eq!(pending.await.unwrap_err().code,"CANCELLED");assert_eq!(lease().generation,generation+1);
    assert!(session().read().unwrap().pending_cancels.is_empty());
    let next=uuid::Uuid::new_v4().to_string();let next_generation=lease().generation;
    let pending=connect_with_intent(|_|panic!("cancelled before browser"),Some(next.clone()),Some(next_generation));tokio::pin!(pending);
    tokio::select!{biased; _=&mut pending=>panic!("must yield owned task"), _=std::future::ready(())=>{}}
    let before=serde_json::to_value(status()).unwrap();let epoch=lease();
    cancel_with_intent(Some(id),Some(generation)).unwrap();
    assert_eq!(serde_json::to_value(status()).unwrap(),before);assert!(epoch.check().is_ok());
    assert_eq!(session().read().unwrap().active_intent.as_ref().unwrap().id.to_string(),next);
    cancel_with_intent(Some(next),Some(next_generation)).unwrap();
    assert_eq!(pending.await.unwrap_err().code,"CANCELLED");assert!(EXCLUSIVE.try_lock().is_ok());
    assert!(session().read().unwrap().active_intent.is_none());
    println!("R1_IDENTITY wrong_id_preserves_active=true stale_cancel_preserves_next=true cleanup_complete=true");
}

#[tokio::test]
async fn r1_pending_cancel_capacity_validation_and_generation_retirement() {
    if isolated("services::github_auth::review_probes::r1_pending_cancel_capacity_validation_and_generation_retirement") { return; }
    let dir=tempfile::tempdir().unwrap();initialize(dir.path().join("auth.state"),"com.skillhub.targeted-qa".into());
    let generation=lease().generation;let epoch=lease();let before=serde_json::to_value(status()).unwrap();
    let id=uuid::Uuid::new_v4().to_string();
    for (id,generation) in [(Some(id.clone()),None),(None,Some(generation)),(Some("invalid".into()),Some(generation)),(Some(id),Some(generation+1))] {
        assert!(cancel_with_intent(id,generation).is_err());
    }
    assert!(connect_with_intent(|_|panic!("invalid intent"),Some("invalid".into()),Some(generation)).await.is_err());
    for n in 0..MAX_PENDING_CANCELS {cancel_with_intent(Some(uuid::Uuid::from_u128(n as u128+1).to_string()),Some(generation)).unwrap();}
    cancel_with_intent(Some(uuid::Uuid::from_u128(1).to_string()),Some(generation)).unwrap();
    let extra=uuid::Uuid::new_v4().to_string();
    assert_eq!(cancel_with_intent(Some(extra),Some(generation)).unwrap_err().code,"GITHUB_AUTH_IN_PROGRESS");
    assert_eq!(session().read().unwrap().pending_cancels.len(),MAX_PENDING_CANCELS);
    cancel();assert_eq!(serde_json::to_value(status()).unwrap(),before);assert!(epoch.check().is_ok());
    disconnect().unwrap();assert!(session().read().unwrap().pending_cancels.is_empty());
    assert_eq!(connect_with_intent(|_|panic!("stale intent"),Some(uuid::Uuid::new_v4().to_string()),Some(generation)).await.unwrap_err().code,"CANCELLED");
    println!("R1_PENDING cap=16 duplicate_is_idempotent=true overflow_is_error=true generation_retires_pending=true");
}

#[tokio::test]
async fn r1_setup_failure_cleans_the_registered_intent_and_serializer() {
    if isolated("services::github_auth::review_probes::r1_setup_failure_cleans_the_registered_intent_and_serializer") { return; }
    let dir=tempfile::tempdir().unwrap();initialize(dir.path().join("auth.state"),"com.skillhub.targeted-qa".into());
    QA_ENDPOINT.set("invalid-test-url".into()).unwrap();
    assert!(connect_with_intent(|_|panic!("invalid endpoint must not open browser"),Some(uuid::Uuid::new_v4().to_string()),Some(lease().generation)).await.is_err());
    let s=session().read().unwrap();assert!(s.active_intent.is_none());assert!(s.cancel.is_none());assert_eq!(s.status.state,"reconnect");
    assert!(EXCLUSIVE.try_lock().is_ok());assert!(github_credentials::load("ignored",false).is_err());
}

#[tokio::test(flavor="current_thread")]
async fn r1_dropped_login_waiter_keeps_serializer_until_owned_cleanup() {
    if isolated("services::github_auth::review_probes::r1_dropped_login_waiter_keeps_serializer_until_owned_cleanup") { return; }
    let dir=tempfile::tempdir().unwrap();initialize(dir.path().join("auth.state"),"com.skillhub.targeted-qa".into());
    let id=uuid::Uuid::new_v4().to_string();let generation=lease().generation;
    let mut pending=Box::pin(connect_with_intent(|_|panic!("cancelled login"),Some(id.clone()),Some(generation)));
    tokio::select!{biased; _=&mut pending=>panic!("must yield owned task"), _=std::future::ready(())=>{}}
    drop(pending);assert!(EXCLUSIVE.try_lock().is_err());
    cancel_with_intent(Some(id),Some(generation)).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2),async{loop{if let Ok(guard)=EXCLUSIVE.try_lock(){drop(guard);break;}tokio::task::yield_now().await;}}).await.unwrap();
    let s=session().read().unwrap();assert!(s.cancel.is_none());assert!(s.active_intent.is_none());assert_eq!(s.status.state,"anonymous");
}

#[test]
fn cancel_without_login_preserves_the_active_marketplace_lease() {
    if isolated("services::github_auth::review_probes::cancel_without_login_preserves_the_active_marketplace_lease") { return; }
    let dir = tempfile::tempdir().unwrap();
    seed_review_session(dir.path().join("auth.state"), false);
    let before = serde_json::to_value(status()).unwrap();
    let active = lease();
    cancel();
    assert_eq!(serde_json::to_value(status()).unwrap(), before, "idle cancel must preserve status and generation");
    assert!(active.check().is_ok(), "idle cancel must not fence a Marketplace request");
}

#[tokio::test]
async fn active_cancel_publishes_once_and_late_commit_cannot_restore_the_session() {
    if isolated("services::github_auth::review_probes::active_cancel_publishes_once_and_late_commit_cannot_restore_the_session") { return; }
    let dir = tempfile::tempdir().unwrap();
    seed_review_session(dir.path().join("auth.state"), false);
    let before = lease();
    let notifications = Arc::new(AtomicUsize::new(0));
    let calls = notifications.clone();
    set_status_callback(Arc::new(move |_| { calls.fetch_add(1, Ordering::SeqCst); }));
    let cancel_handle = Arc::new(Notify::new());
    { let mut s=session().write().unwrap(); s.cancel=Some(cancel_handle.clone());s.status.state="connecting".into(); }
    let prior_bundle=github_credentials::load("ignored",false).unwrap();
    cancel();
    tokio::time::timeout(std::time::Duration::from_secs(1),cancel_handle.notified()).await.unwrap();
    let after=serde_json::to_value(status()).unwrap();
    cancel();
    assert_eq!(serde_json::to_value(status()).unwrap(),after);
    assert_eq!(notifications.load(Ordering::SeqCst),1);
    assert_eq!(lease().generation,before.generation+1);
    assert!(before.check().is_err());
    let late=session().read().unwrap().tokens.clone().unwrap();
    assert_eq!(commit_tokens(late,before.generation,true).await.unwrap_err().code,"CANCELLED");
    assert_eq!(github_credentials::load("ignored",false).unwrap(),prior_bundle);
}

#[tokio::test(flavor="current_thread")]
async fn logout_before_owned_login_starts_fences_the_original_intent() {
    if isolated("services::github_auth::review_probes::logout_before_owned_login_starts_fences_the_original_intent") { return; }
    let dir=tempfile::tempdir().unwrap();seed_review_session(dir.path().join("auth.state"),false);
    let opened=Arc::new(std::sync::atomic::AtomicBool::new(false));let seen=opened.clone();
    let pending=connect(move |_| {seen.store(true,Ordering::SeqCst);Ok(())});
    tokio::pin!(pending);
    tokio::select! {biased; _=&mut pending=>panic!("owned task should yield"), _=tokio::task::yield_now()=>{}}
    disconnect().unwrap();
    assert_eq!(pending.await.unwrap_err().code,"CANCELLED");
    assert!(!opened.load(Ordering::SeqCst));assert_eq!(status().state,"anonymous");
}

#[tokio::test(flavor="current_thread")]
async fn blocking_rotation_survives_waiter_drop_and_disconnect_cannot_be_undone() {
    if isolated("services::github_auth::review_probes::blocking_rotation_survives_waiter_drop_and_disconnect_cannot_be_undone") { return; }
    let dir=tempfile::tempdir().unwrap();let pref=dir.path().join("auth.state");
    seed_review_session(pref.clone(),true);
    let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
    QA_ENDPOINT.set(format!("http://{}",listener.local_addr().unwrap())).unwrap();
    let server=tokio::spawn(async move {
        loop {
            let (mut stream,_)=listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut bytes=Vec::new();let mut buffer=[0u8;4096];
                loop { let n=stream.read(&mut buffer).await.unwrap(); if n==0{return;} bytes.extend_from_slice(&buffer[..n]); if bytes.windows(4).any(|w|w==b"\r\n\r\n"){break;} }
                let body=if bytes.starts_with(b"POST /refresh ") {serde_json::json!({"access_token":"qa-new-access","refresh_token":"qa-new-refresh","token_type":"bearer","scope":"","expires_in":3600})}
                    else {serde_json::json!({"id":42,"login":"review-fake-user"})};
                let body=body.to_string();
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            });
        }
    });
    github_credentials::QA_SAVE_POLICIES.lock().unwrap().clear();
    let (entered,started)=tokio::sync::oneshot::channel();
    let (release,wait)=std::sync::mpsc::channel();
    *github_credentials::QA_BEFORE_SAVE.lock().unwrap()=Some(Box::new(move || {
        entered.send(()).unwrap();
        wait.recv_timeout(std::time::Duration::from_secs(5)).expect("bounded QA latch must be released");
    }));
    let epoch=lease();
    let waiter=tokio::spawn(async move {authorization(&epoch).await});
    tokio::time::timeout(std::time::Duration::from_secs(3),started).await.unwrap().unwrap();
    // Reaching this point on a one-worker runtime proves the synchronous save is off-worker.
    waiter.abort();assert!(waiter.await.unwrap_err().is_cancelled());
    assert!(EXCLUSIVE.try_lock().is_err(),"rotation must retain its serializer after waiter cancellation");
    let (reading,read_started)=tokio::sync::oneshot::channel();
    let read_done=Arc::new(std::sync::atomic::AtomicBool::new(false));let done=read_done.clone();
    let read=tokio::task::spawn_blocking(move || {reading.send(()).unwrap();let result=status();done.store(true,Ordering::SeqCst);result});
    read_started.await.unwrap();assert!(!read_done.load(Ordering::SeqCst),"SESSION wait is an explicit retained limit");
    let (deleting,delete_started)=tokio::sync::oneshot::channel();
    let deleted=Arc::new(std::sync::atomic::AtomicBool::new(false));let finished=deleted.clone();
    let logout=tokio::task::spawn_blocking(move || {deleting.send(()).unwrap();let result=disconnect();finished.store(true,Ordering::SeqCst);result});
    delete_started.await.unwrap();assert!(!deleted.load(Ordering::SeqCst));
    release.send(()).unwrap();read.await.unwrap();logout.await.unwrap().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2),async {loop {if let Ok(guard)=EXCLUSIVE.try_lock(){drop(guard);break;}tokio::task::yield_now().await;}}).await.unwrap();
    assert_eq!(*github_credentials::QA_SAVE_POLICIES.lock().unwrap(),vec![false]);
    assert_eq!(status().state,"anonymous");assert_eq!(std::fs::read(pref).unwrap(),b"disabled");
    assert!(github_credentials::load("ignored",false).is_err());
    server.abort();let _=server.await;
    println!("KC_QA: background_noninteractive=true single_worker_progress=true waiter_drop_kept_serializer=true SESSION_status_wait_retained=true logout_not_undone=true");
}

pub(crate) fn seed_review_session(path: std::path::PathBuf, expired: bool) {
    initialize(path, "com.skillhub.disposable-review".into());
    let tokens = Tokens {
        access_token: "REVIEW-FAKE-ACCESS".into(),
        refresh_token: Some("REVIEW-FAKE-OLD-REFRESH".into()),
        expires_at: if expired { Some(0) } else { None },
        refresh_expires_at: None,
        subject: 42,
        login: "review-fake-user".into(),
    };
    persist_tokens(&tokens, true).unwrap();
    preference(true).unwrap();
    install(&mut session().write().unwrap(), tokens);
}

pub(crate) fn isolated(name: &str) -> bool {
    if std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_some() { return false; }
    let output=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact",name,"--nocapture"]).env("SKILLHUB_AUTH_QA_CHILD","1").output().unwrap();
    assert!(output.status.success(),"{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
    print!("{}",String::from_utf8_lossy(&output.stdout));true
}

#[tokio::test]
async fn cancelled_rotation_must_not_retry_old_refresh() {
    if isolated("services::github_auth::review_probes::cancelled_rotation_must_not_retry_old_refresh") { return; }
    assert!(std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_some());
    let dir = tempfile::tempdir().unwrap();
    let pref = dir.path().join("auth.state");
    seed_review_session(pref.clone(), true);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    QA_ENDPOINT.set(format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let started = Arc::new(Notify::new());
    let count = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(Notify::new());
    let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let (ready, calls, bodies) = (started.clone(), count.clone(), seen.clone());
    let server_release = release.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let (ready, calls, bodies) = (ready.clone(), calls.clone(), bodies.clone());
            let release = server_release.clone();
            tokio::spawn(async move {
                let mut data = vec![];
                let mut buf = [0u8; 8192];
                let end = loop {
                    let n = stream.read(&mut buf).await.unwrap();
                    if n == 0 { return; }
                    data.extend_from_slice(&buf[..n]);
                    if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
                };
                let header = String::from_utf8_lossy(&data[..end]).to_string();
                let length = header.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v|v.trim().parse::<usize>().ok())).unwrap_or(0);
                while data.len() < end + length {
                    let n = stream.read(&mut buf).await.unwrap();
                    if n == 0 { return; }
                    data.extend_from_slice(&buf[..n]);
                }
                let body = if header.starts_with("POST /refresh ") {
                    bodies.lock().unwrap().push(String::from_utf8_lossy(&data[end..]).to_string());
                    if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        // Remote rotation has consumed the old token; its reply is still pending.
                        ready.notify_one();
                        release.notified().await;
                    }
                    serde_json::json!({"access_token":"REVIEW-FAKE-NEW-ACCESS","refresh_token":"REVIEW-FAKE-NEW-REFRESH","token_type":"bearer","scope":"","expires_in":3600})
                } else { serde_json::json!({"id":42,"login":"review-fake-user"}) };
                let text = body.to_string();
                let _=stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",text.len()).as_bytes()).await;
            });
        }
    });
    let ops = Arc::new(crate::core::ops::OperationManager::new());
    let (work_ops, epoch) = (ops.clone(), lease());
    let task = tokio::spawn(async move { work_ops.cloud_scope(authorization(&epoch)).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), started.notified()).await.unwrap();
    ops.invalidate_cloud();
    assert_eq!(task.await.unwrap().unwrap_err().code,"CANCELLED");
    assert_eq!(std::fs::read(&pref).unwrap(), b"disabled");
    let state_after_cancel = status().state;
    release.notify_one();
    let retried = authorization(&lease()).await;
    let bodies = seen.lock().unwrap();
    let reused = bodies.len() == 2 && bodies[0] == bodies[1];
    println!("REVIEW_ROTATION: state_after_cancel={state_after_cancel}; refresh_posts={}; old_refresh_reused={reused}; next_request_succeeded={}",count.load(Ordering::SeqCst),retried.is_ok());
    server.abort();
    assert_eq!(count.load(Ordering::SeqCst),1,"cancelled ambiguous rotation must not resubmit the old refresh token");
}
