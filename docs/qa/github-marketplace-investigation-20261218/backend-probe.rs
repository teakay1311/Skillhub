#[tokio::test]
async fn investigation_mixed_due_refresh_requeries_fresh_source() {
 let server=server().await;let t=tempfile::tempdir().unwrap();let db=Database::open(t.path()).unwrap();
 db.conn.lock().unwrap().execute("UPDATE catalog_repos SET enabled=0",[]).unwrap();
 let fresh=marketplace_add_repo(&db,"qa/catalog").unwrap();marketplace_refresh_index(&db,Some(&fresh.repo_id),Some(server.config.clone())).await.unwrap();
 let fresh_meta=state(&db.conn.lock().unwrap(),&fresh.repo_id).unwrap();assert!(fresh_meta.next_refresh_at.as_deref().unwrap()>chrono::Utc::now().to_rfc3339().as_str());
 marketplace_add_repo(&db,"qa/due").unwrap();server.paths.lock().unwrap().clear();
 assert!(marketplace_refresh_index(&db,None,Some(server.config.clone())).await.is_err());
 let paths=server.paths.lock().unwrap().clone();let fresh_requests=paths.iter().filter(|x|x.starts_with("/repos/qa/catalog")).count();assert_eq!(fresh_requests,2);assert!(paths.iter().any(|x|x=="/repos/qa/due"));
 eprintln!("MIXED_DUE_REFRESH fresh_next={:?} fresh_requests={} paths={:?}",fresh_meta.next_refresh_at,fresh_requests,paths);integrity(&db);
}
