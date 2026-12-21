#[cfg(test)]
mod followup_review_probe {
    use super::*;
    #[tokio::test(flavor="current_thread")]
    async fn cancel_immediately_after_connect_must_prevent_opening_the_browser() {
        if std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_none() {
            let output=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","services::github_auth::followup_review_probe::cancel_immediately_after_connect_must_prevent_opening_the_browser","--nocapture"]).env("SKILLHUB_AUTH_QA_CHILD","1").output().unwrap();
            assert!(output.status.success(),"{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));return;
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
        println!("REVIEW_EARLY_CANCEL handle_before_cancel={handle_before_cancel} generation_before={before} generation_after_first_cancel={after} browser_opened_after_cancel={browser_opened} final_error={}",result.err().map(|e|e.code).unwrap_or_default());
        assert!(!browser_opened,"Cancel must not be acknowledged before the native login can receive it");
    }
}
