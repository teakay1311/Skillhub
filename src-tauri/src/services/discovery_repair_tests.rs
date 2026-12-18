use super::marketplace::*;
use crate::core::db::Database;
use std::sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering}};
use tokio::{net::TcpListener,io::{AsyncReadExt,AsyncWriteExt}};
pub(super) async fn fixture(count:usize,md_size:usize,fail:Arc<AtomicBool>,calls:Arc<AtomicUsize>)->(GitHubConfig,tokio::task::JoinHandle<()>){
 let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();let base=format!("http://127.0.0.1:{}",listener.local_addr().unwrap().port());
 let task=tokio::spawn(async move {while let Ok((mut stream,_))=listener.accept().await {let fail=fail.clone();let calls=calls.clone();tokio::spawn(async move{
 let mut buf=[0;8192];let n=stream.read(&mut buf).await.unwrap();let req=String::from_utf8_lossy(&buf[..n]);let path=req.split_whitespace().nth(1).unwrap();let mut status=200;
 let body=if path.starts_with("/search/"){serde_json::json!({"items":(0..count).map(|i|serde_json::json!({"full_name":format!("review/r{i}")})).collect::<Vec<_>>(),"total_count":count,"incomplete_results":false}).to_string()}
 else if path.contains("/git/trees/"){serde_json::json!({"sha":"1".repeat(40),"truncated":false,"tree":[{"path":"test/SKILL.md","type":"blob","sha":"a".repeat(40),"size":md_size}]}).to_string()}
 else if path.contains("/commits/"){"1".repeat(40)}
 else if path.ends_with("/SKILL.md"){format!("---\nname: test\ndescription: review fixture\n---\n{}","x".repeat(md_size))}
 else {calls.fetch_add(1,Ordering::SeqCst);if fail.load(Ordering::SeqCst){status=503;}serde_json::json!({"default_branch":"main","license":{"spdx_id":"MIT"}}).to_string()};
 let head=format!("HTTP/1.1 {status} response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());let _=stream.write_all(head.as_bytes()).await;let _=stream.write_all(body.as_bytes()).await;
 });}});(GitHubConfig{api_base:base.clone(),raw_base:base},task)
}
#[tokio::test]
async fn review_repro_eviction_loses_verified_results(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let (cfg,server)=fixture(6,950_000,Arc::new(AtomicBool::new(false)),Arc::new(AtomicUsize::new(0))).await;
 let first=marketplace_discover(&db,"review eviction unique",1,Some(cfg.clone())).await.unwrap();eprintln!("FIRST checked={} entries={} paused={}",first.checked,first.entries.len(),first.paused);
 let final_page=marketplace_discover(&db,"review eviction unique",1,Some(cfg.clone())).await.unwrap();eprintln!("FINAL checked={} entries={} paused={}",final_page.checked,final_page.entries.len(),final_page.paused);
 assert!(final_page.entries.iter().all(|e|e.skill_md.is_empty()&&e.files.is_empty()));
 let e=&final_page.entries[0];let full=marketplace_discovery_detail(&db,&e.key,&e.commit_sha,Some(cfg)).await.unwrap();assert!(full.skill_md.len()>950_000);assert_eq!(full.files,vec!["SKILL.md"]);server.abort();
 assert_eq!(final_page.checked,6);assert!(!final_page.paused);assert_eq!(final_page.entries.len(),6,"Completed results must retain all six verified skills");
}
#[tokio::test]
async fn review_repro_transient_503_cannot_resume(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let fail=Arc::new(AtomicBool::new(true));let calls=Arc::new(AtomicUsize::new(0));let (cfg,server)=fixture(1,100,fail.clone(),calls.clone()).await;
 let first=marketplace_discover(&db,"review retry unique",1,Some(cfg.clone())).await.unwrap();assert_eq!(first.checked,0);assert!(first.paused);assert_eq!(first.errors.len(),1);eprintln!("FAILED checked={} entries={} paused={} errors={:?} requests={}",first.checked,first.entries.len(),first.paused,first.errors,calls.load(Ordering::SeqCst));
 fail.store(false,Ordering::SeqCst);let second=marketplace_discover(&db,"review retry unique",1,Some(cfg)).await.unwrap();eprintln!("RETRY checked={} entries={} paused={} errors={:?} requests={}",second.checked,second.entries.len(),second.paused,second.errors,calls.load(Ordering::SeqCst));server.abort();
 assert_eq!(second.entries.len(),1,"Recovered repository must be verified on retry instead of permanently skipped");
}
#[test]
fn review_repro_slow_cli_hides_healthy_hermes(){
 use std::os::unix::fs::PermissionsExt;
 let t=tempfile::tempdir().unwrap();let bins=t.path().join("bin");std::fs::create_dir(&bins).unwrap();
 for name in ["claude","gemini","codex","opencode","hermes"]{
 let path=bins.join(name);let script=if name=="claude"||name=="gemini"{"#!/bin/sh\nexec /bin/sleep 3\n".to_string()}else{format!("#!/bin/sh\necho '{name} 1.0.0'\n")};std::fs::write(&path,script).unwrap();std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o755)).unwrap();
 }
 for binary in ["hermes","codex"] {let output=std::process::Command::new(bins.join(binary)).arg("--version").output().unwrap();assert!(output.status.success());eprintln!("CONTROL {binary}: {}",String::from_utf8_lossy(&output.stdout).trim());}
 let keys=["claude","codex","opencode","gemini","hermes"].iter().map(|k|k.to_string()).collect();
 let rows=super::agents::probe_cli_queue(keys,&std::collections::HashMap::new(),|key,deadline|super::agents::probe_cli_binary(bins.join(key).as_os_str(),deadline));
 eprintln!("HEALTHY CLI PROBES hermes={} codex={}",rows["hermes"].state,rows["codex"].state);
 assert_eq!(rows["hermes"].state,"detected");assert_eq!(rows["codex"].state,"detected");
}

#[test]
fn review_repro_readding_default_loses_offline_catalog(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let state=crate::commands::AppBackendState::new(db);let db=&state.db;
 let before=marketplace_list_entries(db,"",None,Some("anthropics/skills")).unwrap().len();assert!(before>0);
 let repo=marketplace_list_repos(db).unwrap().into_iter().find(|r|r.repo=="anthropics/skills").unwrap();marketplace_remove_repo(db,&repo.repo_id).unwrap();marketplace_add_repo(db,"anthropics/skills").unwrap();
 let dto=crate::commands::read_app_payload(&db.read_view().unwrap(),false,true).unwrap();let after=dto.catalog_entries.iter().filter(|e|e.repo=="anthropics/skills").count();
 super::catalog_cache::seed_bundled_catalog(db).unwrap();let legacy=marketplace_list_entries(db,"",None,Some("anthropics/skills")).unwrap().len();eprintln!("OFFLINE READD before={before} new_reader={after} legacy_seed={legacy}");
 assert_eq!(after,before,"Re-adding an enabled default should retain its offline bundled catalog as the old bootstrap did");
}

#[tokio::test]
async fn temporary_failures_keep_errors_and_three_repository_attempt_budget(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let fail=Arc::new(AtomicBool::new(true));let calls=Arc::new(AtomicUsize::new(0));let(cfg,server)=fixture(5,100,fail.clone(),calls.clone()).await;
 let first=marketplace_discover(&db,"repair three attempts",1,Some(cfg.clone())).await.unwrap();assert_eq!(calls.load(Ordering::SeqCst),6);assert_eq!(first.checked,0);assert_eq!(first.errors.len(),3);assert!(first.paused);
 fail.store(false,Ordering::SeqCst);let next=marketplace_discover_session(&db,"repair three attempts",1,Some(&first.session_id),Some(cfg.clone())).await.unwrap();assert_eq!(next.checked,3);assert_eq!(next.entries.len(),3);assert_eq!(next.errors.len(),2);assert!(next.paused);
 let last=marketplace_discover_session(&db,"repair three attempts",1,Some(&next.session_id),Some(cfg.clone())).await.unwrap();assert_eq!(last.checked,5);assert!(last.errors.is_empty());assert!(!last.paused);server.abort();
}
#[test]
fn seed_failure_rolls_back_only_cache_and_reports_configuration_saved(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let repo=marketplace_list_repos(&db).unwrap().into_iter().find(|r|r.repo=="anthropics/skills").unwrap();marketplace_remove_repo(&db,&repo.repo_id).unwrap();
 db.conn.lock().unwrap().execute_batch("CREATE TRIGGER fail_seed BEFORE INSERT ON catalog_entries BEGIN SELECT RAISE(ABORT,'QA seed failure'); END;").unwrap();
 let repo=marketplace_add_repo(&db,"anthropics/skills").unwrap();assert!(repo.enabled);assert_eq!(repo.state,super::catalog_cache::SEED_WARNING);assert_eq!(repo.count,0);
 let conn=db.conn.lock().unwrap();assert_eq!(conn.query_row("SELECT COUNT(*) FROM logs WHERE op_type='catalog_seed'",[],|r|r.get::<_,i64>(0)).unwrap(),1);assert_eq!(conn.query_row("SELECT COUNT(*) FROM catalog_entries WHERE repo_id=?1",[&repo.repo_id],|r|r.get::<_,i64>(0)).unwrap(),0);assert!(!super::catalog_cache::state(&conn,&repo.repo_id).unwrap().complete);drop(conn);
 db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_seed").unwrap();marketplace_toggle_repo(&db,&repo.repo_id,false).unwrap();marketplace_toggle_repo(&db,&repo.repo_id,true).unwrap();let ready=marketplace_list_repos(&db).unwrap().into_iter().find(|r|r.repo_id==repo.repo_id).unwrap();assert_eq!(ready.count,17);assert!(ready.needs_live_index);
}
#[test]
fn source_restore_seeds_without_reviving_disabled_deleted_custom_or_live_empty(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();
 let conn=db.conn.lock().unwrap();let id="00000000-0000-4000-8000-00000000r001";
 conn.execute("UPDATE catalog_repos SET enabled=0 WHERE repo_id=?1",[id]).unwrap();super::marketplace::restore_repo(&conn,id,"anthropics/skills",true,None,false).unwrap();let count:i64=conn.query_row("SELECT entry_count FROM catalog_repos WHERE repo_id=?1",[id],|r|r.get(0)).unwrap();assert_eq!(count,17);
 for repo in ["openai/plugins","vercel-labs/agent-skills"] {let(id,enabled):(String,bool)=conn.query_row("SELECT repo_id,enabled FROM catalog_repos WHERE canonical_repo=?1",[repo],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert!(enabled);super::marketplace::restore_repo(&conn,&id,repo,false,Some("2026-01-01"),false).unwrap();assert_eq!(conn.query_row("SELECT entry_count FROM catalog_repos WHERE repo_id=?1",[&id],|r|r.get::<_,i64>(0)).unwrap(),0);}
 conn.execute("UPDATE catalog_repos SET indexed_commit=?2 WHERE canonical_repo=?1",rusqlite::params!["github/awesome-copilot","1".repeat(40)]).unwrap();let id:String=conn.query_row("SELECT repo_id FROM catalog_repos WHERE canonical_repo='github/awesome-copilot'",[],|r|r.get(0)).unwrap();super::catalog_cache::ensure_default_repo(&conn,&id);assert_eq!(conn.query_row("SELECT entry_count FROM catalog_repos WHERE repo_id=?1",[&id],|r|r.get::<_,i64>(0)).unwrap(),0);
 super::marketplace::restore_repo(&conn,"qa-custom","review/custom",true,None,false).unwrap();assert_eq!(conn.query_row("SELECT entry_count FROM catalog_repos WHERE repo_id='qa-custom'",[],|r|r.get::<_,i64>(0)).unwrap(),0);assert_eq!(conn.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
}

#[test]
fn backup_restore_source_seed_preserves_linked_library_and_draft(){
 use super::{agents::*,linked_sources::*,scanner::*,library::*,transfer::*};
 use crate::core::{ops::OperationManager,fs_atomic::physical_key_for};
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();
 let root=t.path().join("source");let aliases=t.path().join("aliases");std::fs::create_dir_all(root.join("repair-linked")).unwrap();std::fs::create_dir_all(&aliases).unwrap();
 std::fs::write(root.join("repair-linked/SKILL.md"),"---\nname: repair-linked\ndescription: linked QA\n---\nSafe body\n").unwrap();std::os::unix::fs::symlink(root.join("repair-linked"),aliases.join("alias")).unwrap();
 for(name,path)in[("QA source",&root),("QA alias",&aliases)]{agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:name.into(),global_root:path.to_string_lossy().into_owned(),supports_project:false,project_subdir:None}).unwrap();}
 let ops=OperationManager::new();scan_start(&db,&ops,ScanStartOptions{agent_uuids:None,include_projects:false,codex_config_override:Some(t.path().join("absent"))},None).unwrap();
 let request=SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:physical_key_for(&root.join("repair-linked")),action:"adopt".into(),source_entry_id:None,skill_uuid:None};let plan=preview(&db,&ops,request.clone()).unwrap();let id=adopt(&db,&ops,request,&plan.plan_id).unwrap();editor_open(&db,&id).unwrap();editor_save_draft(&db,&id,"QA unsaved text",true).unwrap();
 fn stable(db:&Database)->Vec<String>{let c=db.conn.lock().unwrap();let mut values=Vec::new();for sql in ["SELECT json_array(skill_uuid,display_name,group_uuid,slug,package_hash,state,revision) FROM skills ORDER BY skill_uuid","SELECT json_array(physical_key,owner_skill_uuid,canonical_path,observed_hash,ownership) FROM physical_installations ORDER BY physical_key","SELECT json_array(physical_key,agent_uuid,scope,project_uuid,availability) FROM agent_consumers ORDER BY physical_key,agent_uuid","SELECT json_array(skill_uuid,draft_text,dirty,base_hash,base_revision) FROM editor_drafts ORDER BY skill_uuid"]{let mut stmt=c.prepare(sql).unwrap();values.extend(stmt.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap());}values}
 let before=stable(&db);let backups=t.path().join("backups");std::fs::create_dir(&backups).unwrap();let(zip,_)=create_local_backup(&db,backups.to_str().unwrap(),"manual").unwrap();
 let repo=marketplace_list_repos(&db).unwrap().into_iter().find(|r|r.repo=="anthropics/skills").unwrap();// Merge deliberately preserves local deletions. An absent source can be restored without overriding that rule.
 db.conn.lock().unwrap().execute("DELETE FROM catalog_repos WHERE repo_id=?1",[&repo.repo_id]).unwrap();let summary=restore_local_backup(&db,zip.to_str().unwrap(),"merge").unwrap();assert_eq!(summary.error_count,0);assert_eq!(stable(&db),before);assert!(aliases.join("alias").is_symlink());assert_eq!(marketplace_list_entries(&db,"",None,Some("anthropics/skills")).unwrap().len(),17);
 let c=db.conn.lock().unwrap();assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
}

#[test]
fn sync_source_seed_is_local_only_and_does_not_change_configuration_revision(){
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();
 let mut manifest=super::cloud_sync::build_local_manifest(&db,"qa-sync").unwrap();manifest.device_profiles.clear();let source=manifest.catalog_repos.values().find(|r|r.canonical_repo=="anthropics/skills").unwrap();
 db.conn.lock().unwrap().execute("DELETE FROM catalog_repos WHERE repo_id=?1",[&source.repo_id]).unwrap();
 super::cloud_sync::apply_manifest_to_local_db(&db,"qa-sync",&manifest,false,None).unwrap();
 let current=super::cloud_sync::build_local_manifest(&db,"qa-sync").unwrap();assert_eq!(current.catalog_repos,manifest.catalog_repos);assert_eq!(marketplace_list_entries(&db,"",None,Some("anthropics/skills")).unwrap().len(),17);
 let c=db.conn.lock().unwrap();assert_eq!(c.query_row("SELECT revision FROM catalog_repos WHERE repo_id=?1",[&source.repo_id],|r|r.get::<_,i64>(0)).unwrap(),1);assert!(!c.prepare("SELECT 1 FROM app_meta WHERE key='sync_dirty_since'").unwrap().exists([]).unwrap());
}
