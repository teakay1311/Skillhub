use crate::core::{db::Database,ops::OperationManager,models::UNGROUPED_UUID};
use super::{folder_store::{self,FolderClient},cloud_sync,library,transfer};
use std::{fs,path::Path};
fn import(db:&Database,parent:&Path)->crate::core::models::SkillDto {
 let dir=parent.join("probe-skill");fs::create_dir_all(&dir).unwrap();
 fs::write(dir.join("SKILL.md"),"---\nname: probe-skill\ndescription: QA\n---\n\nVERSION ONE\n").unwrap();
 let p=transfer::import_inspect(db,&[dir.to_string_lossy().into()]).unwrap();
 transfer::import_commit(db,&p.staging_id,UNGROUPED_UUID,&p.candidates,&[transfer::ImportDecisionInput{candidate_id:p.candidates[0].candidate_id.clone(),action:"import".into()}]).unwrap();
 library::fetch_skills_by_state(db,"active").unwrap().pop().unwrap()
}
fn setup(tmp:&Path)->(Database,OperationManager,FolderClient) {
 let db=Database::open(&tmp.join("library")).unwrap();let parent=tmp.join("cloud");fs::create_dir(&parent).unwrap();
 let id=folder_store::create(&db,&parent.to_string_lossy()).unwrap();let c=FolderClient::new(&db,&id).unwrap();(db,OperationManager::new(),c)
}
#[tokio::test]
async fn ic1_missing_acknowledged_revision_waits_without_rollback() {
 let t=tempfile::tempdir().unwrap();let(db,ops,c)=setup(t.path());let s=import(&db,t.path());
 cloud_sync::sync_first_setup(&db,&ops,"upload_local").await.unwrap();
 let draft=library::editor_open(&db,&s.skill_uuid).unwrap();
 library::editor_commit(&db,&s.skill_uuid,"---\nname: probe-skill\ndescription: QA\n---\n\nVERSION TWO\n",&draft.base_hash,false).unwrap();
 let second=cloud_sync::sync_now(&db,&ops).await.unwrap();let acknowledged=second.revision_id.unwrap();
 let expected=library::get_skill_by_uuid(&db,&s.skill_uuid).unwrap();assert!(expected.skill_md.contains("VERSION TWO"));
 let e=c.active_epoch().unwrap();let file=c.root.join(format!("epochs/{}/revisions/rev-{}.json",e.uuid,acknowledged));let held=fs::read(&file).unwrap();fs::remove_file(&file).unwrap();
 let outcome=cloud_sync::sync_now(&db,&ops).await;
 let actual=library::get_skill_by_uuid(&db,&s.skill_uuid).unwrap();
 println!("R1 outcome={:?}; before_hash={}; after_hash={}; reverted_to_v1={}; backup_count={}",outcome.as_ref().map(|r|&r.status),expected.package_hash,actual.package_hash,actual.skill_md.contains("VERSION ONE"),cloud_sync::sync_list_conflict_backups(&db).unwrap().len());
 assert_eq!(outcome.unwrap_err().code,"ICLOUD_WAITING");assert_eq!(expected.package_hash,actual.package_hash);assert!(actual.skill_md.contains("VERSION TWO"));
 fs::write(file,held).unwrap();cloud_sync::sync_now(&db,&ops).await.unwrap();assert_eq!(library::get_skill_by_uuid(&db,&s.skill_uuid).unwrap().package_hash,expected.package_hash);
}
#[tokio::test]
async fn ic2_reset_never_regresses_acknowledged_epoch() {
 let t=tempfile::tempdir().unwrap();let(db,ops,c)=setup(t.path());
 cloud_sync::sync_first_setup(&db,&ops,"upload_local").await.unwrap();
 let initial=c.active_epoch().unwrap();let old=t.path().join("initial-replica");copy(&c.root,&old);
 cloud_sync::sync_delete_cloud_data(&db,&ops).await.unwrap();
 cloud_sync::sync_delete_cloud_data(&db,&ops).await.unwrap();
 let known=c.active_epoch().unwrap();assert_eq!(known.number,3);
 // Model a temporarily stale but internally complete folder view.
 for e in fs::read_dir(c.root.join("resets")).unwrap(){fs::remove_file(e.unwrap().path()).unwrap();}
 copy(&old.join("epochs").join(&initial.uuid),&c.root.join("epochs").join(&initial.uuid));
 let regular=cloud_sync::sync_first_setup(&db,&ops,"merge").await;assert_eq!(regular.unwrap_err().code,"ICLOUD_WAITING");
 let reset=cloud_sync::sync_delete_cloud_data(&db,&ops).await.unwrap_err();assert_eq!(reset.code,"ICLOUD_WAITING");assert_eq!(cloud_sync::sync_status(&db).unwrap().dataset_epoch,known.number);
 let key=format!("reset_pending_{}",c.descriptor.store_uuid);
 let marker=cloud_sync::CloudResetMarker{schema_version:1,dataset_uuid:c.descriptor.store_uuid.clone(),new_epoch:2,epoch_uuid:uuid::Uuid::new_v4().to_string(),initial_revision_uuid:uuid::Uuid::new_v4().to_string(),reset_at:chrono::Utc::now().to_rfc3339(),device_uuid:db.get_meta("local_device_uuid").unwrap().unwrap()};
 let pending=serde_json::to_string(&marker).unwrap();db.set_meta(&key,&pending).unwrap();
 assert_eq!(cloud_sync::sync_delete_cloud_data(&db,&ops).await.unwrap_err().code,"ICLOUD_WAITING");assert_eq!(db.get_meta(&key).unwrap(),Some(pending));
}
fn copy(from:&Path,to:&Path){fs::create_dir_all(to).unwrap();for e in walkdir::WalkDir::new(from).min_depth(1){let e=e.unwrap();let target=to.join(e.path().strip_prefix(from).unwrap());if e.file_type().is_dir(){fs::create_dir_all(target).unwrap();}else{fs::copy(e.path(),target).unwrap();}}}

fn qa_agent(db:&Database,root:&Path,name:&str)->crate::core::models::AgentDto {
 fs::create_dir_all(root).unwrap();
 super::agents::agent_save(db,super::agents::AgentSaveInput{agent_uuid:None,display_name:name.into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap()
}
fn scan(db:&Database,ids:Vec<String>)->crate::core::models::ScanRunResultDto {
 super::scanner::scan_start(db,&OperationManager::new(),super::scanner::ScanStartOptions{agent_uuids:Some(ids),include_projects:false,codex_config_override:None},None).unwrap()
}
fn adopt(db:&Database,run:&crate::core::models::ScanRunResultDto,action:&str)->crate::core::models::OperationSummaryDto {
 super::scanner::scan_adopt(db,&OperationManager::new(),super::scanner::ScanAdoptRequest{run_uuid:run.run_uuid.clone(),group_uuid:None,items:vec![super::scanner::ScanAdoptItemInput{candidate_id:run.observations[0].candidate_id.clone(),action:action.into(), allow_sensitive: false }]}).unwrap()
}
fn integrity(db:&Database) {
 let conn=db.conn.lock().unwrap();
 assert_eq!(conn.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
 assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn bug46_deleting_auto_linked_agent_cleans_only_unshared_rows() {
 for shared in [false,true] {
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let s=import(&db,t.path());
 let root=t.path().join("agent");copy(&t.path().join("probe-skill"),&root.join("probe-skill"));
 let a=qa_agent(&db,&root,"A");let b=shared.then(||qa_agent(&db,&root,"B"));let mut ids=vec![a.agent_uuid.clone()];if let Some(b)=&b{ids.push(b.agent_uuid.clone());}
 scan(&db,ids);let disk=fs::read(root.join("probe-skill/SKILL.md")).unwrap();
 assert!(super::agents::installations_list(&db).unwrap().iter().any(|p|p.owner_skill_uuid.as_ref()==Some(&s.skill_uuid) && p.ownership=="unmanaged"));
 super::agents::agent_delete(&db,&OperationManager::new(),&a.agent_uuid).unwrap();
 assert_eq!(super::agents::installations_list(&db).unwrap().len(),usize::from(shared));
 assert_eq!(library::get_skill_by_uuid(&db,&s.skill_uuid).unwrap().installed_agents.len(),usize::from(shared));
 assert_eq!(db.conn.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM physical_installations WHERE presence='present' AND observed_hash=?1)",[&s.package_hash],|r|r.get::<_,bool>(0)).unwrap(),shared);
 if let Some(b)=b {super::agents::agent_delete(&db,&OperationManager::new(),&b.agent_uuid).unwrap();assert!(super::agents::installations_list(&db).unwrap().is_empty());}
 assert_eq!(fs::read(root.join("probe-skill/SKILL.md")).unwrap(),disk);integrity(&db);
 }
}

#[test]
fn bug_r2_02_stale_adoption_never_mutates_trash_purged_or_changed_target() {
 for action in ["replace","import"] {for state in ["trash","purged","changed"] {
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let s=import(&db,t.path());
 let root=t.path().join("agent");copy(&t.path().join("probe-skill"),&root.join("probe-skill"));let a=qa_agent(&db,&root,"A");let run=scan(&db,vec![a.agent_uuid]);
 if state=="changed" {let d=library::editor_open(&db,&s.skill_uuid).unwrap();library::editor_commit(&db,&s.skill_uuid,&d.draft_text.replace("VERSION ONE","VERSION TWO"),&d.base_hash,false).unwrap();}
 else {library::delete_skills_to_trash(&db,&[s.skill_uuid.clone()]).unwrap();if state=="purged" {library::purge_from_trash(&db,&s.skill_uuid).unwrap();}}
 let before:(String,Option<String>,i64)=db.conn.lock().unwrap().query_row("SELECT state,package_hash,revision FROM skills WHERE skill_uuid=?1",[&s.skill_uuid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
 let result=adopt(&db,&run,action);assert_eq!(result.ok_count,0);assert_eq!(result.error_count,1);
 let conn=db.conn.lock().unwrap();let after:(String,Option<String>,i64)=conn.query_row("SELECT state,package_hash,revision FROM skills WHERE skill_uuid=?1",[&s.skill_uuid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();assert_eq!(before,after);
 assert!(!conn.prepare("SELECT 1 FROM physical_installations WHERE ownership='adopted'").unwrap().exists([]).unwrap());
 if state!="changed" {assert!(!conn.prepare("SELECT 1 FROM skills_fts WHERE skill_uuid=?1").unwrap().exists([&s.skill_uuid]).unwrap());}
 drop(conn);integrity(&db);
 }}
}

#[test]
fn bug_r2_02_replace_fts_preserves_live_name_and_description_override() {
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let s=import(&db,t.path());
 let root=t.path().join("agent");copy(&t.path().join("probe-skill"),&root.join("probe-skill"));let a=qa_agent(&db,&root,"A");let run=scan(&db,vec![a.agent_uuid]);
 library::update_skill_metadata(&db,&s.skill_uuid,"Tên riêng mới","Mô tả riêng",UNGROUPED_UUID,None).unwrap();
 assert_eq!(adopt(&db,&run,"replace").ok_count,1);
 let (name,description):(String,String)=db.conn.lock().unwrap().query_row("SELECT display_name,description FROM skills_fts WHERE skill_uuid=?1",[&s.skill_uuid],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
 assert_eq!(name,"Tên riêng mới");assert_eq!(description,"Mô tả riêng");integrity(&db);
}

#[test]
fn bug59_project_for_global_only_agent_rolls_back_without_false_success() {
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let a=qa_agent(&db,&t.path().join("agent"),"Global QA");
 let before:i64=db.conn.lock().unwrap().query_row("SELECT count(*) FROM projects",[],|r|r.get(0)).unwrap();
 assert!(super::agents::scan_root_add(&db,&t.path().join("project").to_string_lossy(),"Project",Some(&a.agent_uuid)).is_err());
 assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM projects",[],|r|r.get::<_,i64>(0)).unwrap(),before);
 assert_eq!(super::agents::scan_root_add(&db,&t.path().join("extra").to_string_lossy(),"Global",Some(&a.agent_uuid)).unwrap().len(),1);
 assert!(super::agents::scan_root_add(&db,&t.path().join("extra").to_string_lossy(),"Global",Some(&a.agent_uuid)).unwrap().is_empty());integrity(&db);
}

#[test]
fn bug_r2_01_unicode_draft_copy_survives_backup_restore_and_storage_move() {
 let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let s=import(&db,t.path());
 library::update_skill_metadata(&db,&s.skill_uuid,&"Á".repeat(250),"",UNGROUPED_UUID,None).unwrap();let draft=library::editor_open(&db,&s.skill_uuid).unwrap();
 library::editor_commit(&db,&s.skill_uuid,&draft.draft_text.replace("VERSION ONE","SEPARATE"),&draft.base_hash,true).unwrap();
 let rows=library::fetch_skills_by_state(&db,"active").unwrap();assert_eq!(rows.len(),2);let separate=rows.iter().find(|x|x.skill_uuid!=s.skill_uuid).unwrap();assert_eq!(separate.display_name.chars().count(),256);
 assert!(library::get_skill_by_uuid(&db,&s.skill_uuid).unwrap().skill_md.contains("VERSION ONE"));
 let (zip,_)=transfer::create_local_backup(&db,&t.path().to_string_lossy(),"qa").unwrap();let restored=Database::open(&t.path().join("restored")).unwrap();transfer::restore_local_backup(&restored,&zip.to_string_lossy(),"replace").unwrap();
 assert_eq!(library::get_skill_by_uuid(&restored,&separate.skill_uuid).unwrap().package_hash,separate.package_hash);
 transfer::migrate_storage_root(&restored,&t.path().join("moved").to_string_lossy()).unwrap();integrity(&restored);
}
#[tokio::test]
async fn ic3_metadata_only_replacement_has_restorable_full_backup() {
 let t=tempfile::tempdir().unwrap();let(a,oa,ca)=setup(t.path());cloud_sync::sync_first_setup(&a,&oa,"upload_local").await.unwrap();
 let b=Database::open(&t.path().join("library-b")).unwrap();let ob=OperationManager::new();
 let group=library::save_group(&b,None,"Nhóm cấu hình cần sao lưu",None,None).unwrap();
 let remote=t.path().join("cloud-b");copy(&ca.root,&remote);folder_store::connect(&b,&remote.to_string_lossy()).unwrap();
 assert!(library::fetch_skills_by_state(&b,"active").unwrap().is_empty());
 cloud_sync::probe_folder(&b).await.unwrap();
 let result=cloud_sync::sync_first_setup(&b,&ob,"download_remote").await.unwrap();
 let (backups,deleted):(i64,bool)=b.conn.lock().unwrap().query_row("SELECT (SELECT COUNT(*) FROM local_backups),deleted_at IS NOT NULL FROM groups WHERE group_uuid=?1",[&group.group_uuid],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
 println!("R4 mode=download_remote outcome={} group_deleted={} backup_zip_count={}",result.status,deleted,backups);
 assert_eq!(result.status,"synced");assert!(deleted);assert_eq!(backups,1);
 let zip:String=b.conn.lock().unwrap().query_row("SELECT file_path FROM local_backups",[],|r|r.get(0)).unwrap();
 transfer::restore_local_backup(&b,&zip,"replace").unwrap();
 assert!(library::list_groups(&b).unwrap().iter().any(|g|g.group_uuid==group.group_uuid));
}

#[tokio::test]
async fn ic3_failed_backup_never_replaces_local_groups() {
 let t=tempfile::tempdir().unwrap();let(a,oa,c)=setup(t.path());cloud_sync::sync_first_setup(&a,&oa,"upload_local").await.unwrap();
 let b=Database::open(&t.path().join("library-b")).unwrap();let group=library::save_group(&b,None,"Không được mất",None,None).unwrap();
 folder_store::connect(&b,&c.root.to_string_lossy()).unwrap();cloud_sync::probe_folder(&b).await.unwrap();
 fs::remove_dir(b.backups_dir()).unwrap();fs::write(b.backups_dir(),b"blocked backup directory").unwrap();
 assert!(cloud_sync::sync_first_setup(&b,&OperationManager::new(),"download_remote").await.is_err());
 assert!(library::list_groups(&b).unwrap().iter().any(|g|g.group_uuid==group.group_uuid));
 assert!(b.conn.lock().unwrap().query_row("SELECT base_revision_id IS NULL FROM sync_stores",[],|r|r.get::<_,bool>(0)).unwrap());
}

#[tokio::test]
async fn ic3_interrupted_publication_reuses_one_backup_after_restart() {
 let t=tempfile::tempdir().unwrap();let(a,oa,c)=setup(t.path());cloud_sync::sync_first_setup(&a,&oa,"upload_local").await.unwrap();
 let root=t.path().join("library-b");let b=Database::open(&root).unwrap();let group=library::save_group(&b,None,"Giữ đến khi có backup",None,None).unwrap();
 folder_store::connect(&b,&c.root.to_string_lossy()).unwrap();cloud_sync::probe_folder(&b).await.unwrap();
 b.conn.lock().unwrap().execute_batch("CREATE TRIGGER qa_interrupt BEFORE UPDATE ON groups BEGIN SELECT RAISE(ABORT,'qa interrupted local apply'); END;").unwrap();
 assert!(cloud_sync::sync_first_setup(&b,&OperationManager::new(),"download_remote").await.is_err());
 assert!(b.get_meta(&format!("publishing_{}",c.descriptor.store_uuid)).unwrap().is_some());
 assert!(library::list_groups(&b).unwrap().iter().any(|g|g.group_uuid==group.group_uuid));
 let before:(String,String)=b.conn.lock().unwrap().query_row("SELECT backup_id,file_path FROM local_backups",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
 b.conn.lock().unwrap().execute_batch("DROP TRIGGER qa_interrupt;").unwrap();drop(b);
 let b=Database::open(&root).unwrap();assert_eq!(cloud_sync::sync_first_setup(&b,&OperationManager::new(),"download_remote").await.unwrap().status,"synced");
 assert_eq!(b.conn.lock().unwrap().query_row("SELECT count(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap(),1);
 let after:(String,String)=b.conn.lock().unwrap().query_row("SELECT backup_id,file_path FROM local_backups",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(before,after);integrity(&b);
}

#[tokio::test]
async fn ic3_full_snapshot_change_requires_new_review_even_if_sync_signature_is_unchanged() {
 let t=tempfile::tempdir().unwrap();let(a,oa,c)=setup(t.path());cloud_sync::sync_first_setup(&a,&oa,"upload_local").await.unwrap();
 let b=Database::open(&t.path().join("library-b")).unwrap();let group=library::save_group(&b,None,"Nhóm QA",None,None).unwrap();folder_store::connect(&b,&c.root.to_string_lossy()).unwrap();cloud_sync::probe_folder(&b).await.unwrap();
 b.conn.lock().unwrap().execute("UPDATE groups SET revision=revision+1 WHERE group_uuid=?1",[&group.group_uuid]).unwrap();
 assert!(cloud_sync::sync_first_setup(&b,&OperationManager::new(),"download_remote").await.is_err());
 assert_eq!(b.conn.lock().unwrap().query_row("SELECT count(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap(),0);
 cloud_sync::probe_folder(&b).await.unwrap();assert_eq!(cloud_sync::sync_first_setup(&b,&OperationManager::new(),"download_remote").await.unwrap().status,"synced");
}
#[tokio::test]
async fn related_agent_update_trash_purge_preserves_disk_and_exact_identity() {
 use super::{agents,installer,cloud_restore};
 let t=tempfile::tempdir().unwrap();let(a,oa,ca)=setup(t.path());let s=import(&a,t.path());cloud_sync::sync_first_setup(&a,&oa,"upload_local").await.unwrap();
 let b=Database::open(&t.path().join("library-b")).unwrap();let ob=OperationManager::new();let remote=t.path().join("cloud-b");copy(&ca.root,&remote);folder_store::connect(&b,&remote.to_string_lossy()).unwrap();cloud_sync::sync_first_setup(&b,&ob,"merge").await.unwrap();
 let root=t.path().join("sandbox-agent");fs::create_dir(&root).unwrap();let agent=agents::agent_save(&b,agents::AgentSaveInput{agent_uuid:None,display_name:"QA Agent".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
 let plan=installer::InstallPlanRequest{skill_uuids:vec![s.skill_uuid.clone()],targets:vec![installer::InstallTargetSpec{agent_uuid:agent.agent_uuid.clone(),scope:"Global".into(),project_path:None}]};let p=installer::install_plan(&b,&plan).unwrap();
 installer::install_apply(&b,&ob,installer::InstallApplyRequest{skill_uuids:plan.skill_uuids,targets:plan.targets,plan_id:Some(p.plan_id)},None).unwrap();let installed=root.join("probe-skill/SKILL.md");let disk=fs::read(&installed).unwrap();
 let d=library::editor_open(&a,&s.skill_uuid).unwrap();library::editor_commit(&a,&s.skill_uuid,"---\nname: probe-skill\ndescription: QA\n---\n\nVERSION TWO\n",&d.base_hash,false).unwrap();cloud_sync::sync_now(&a,&oa).await.unwrap();copy(&ca.root,&remote);cloud_sync::sync_now(&b,&ob).await.unwrap();
 assert!(library::get_skill_by_uuid(&b,&s.skill_uuid).unwrap().skill_md.contains("VERSION TWO"));assert_eq!(agents::installations_list(&b).unwrap()[0].integrity,"old");assert_eq!(fs::read(&installed).unwrap(),disk);
 library::delete_skills_to_trash(&a,&[s.skill_uuid.clone()]).unwrap();cloud_sync::sync_now(&a,&oa).await.unwrap();copy(&ca.root,&remote);cloud_sync::sync_now(&b,&ob).await.unwrap();assert!(library::fetch_skills_by_state(&b,"active").unwrap().is_empty());assert_eq!(library::fetch_skills_by_state(&b,"trash").unwrap().len(),1);
 library::purge_from_trash(&a,&s.skill_uuid).unwrap();cloud_sync::sync_now(&a,&oa).await.unwrap();copy(&ca.root,&remote);cloud_sync::sync_now(&b,&ob).await.unwrap();assert!(library::fetch_skills_by_state(&b,"trash").unwrap().is_empty());assert!(agents::installations_list(&b).unwrap()[0].owner_skill_uuid.is_none());assert_eq!(fs::read(installed).unwrap(),disk);
 assert_eq!(cloud_restore::device_profiles_list(&b).unwrap().iter().filter(|p|p.is_current).count(),1);
 println!("POSITIVE Agent: UUID preserved, remote update marked old, trash/purge propagated, disk unchanged, owner detached, exactly one current device");
}
#[test]
fn ic4_tilde_and_inverse_overlap_are_rejected() {
 let base=std::env::current_dir().unwrap().join("target");fs::create_dir_all(&base).unwrap();
 let t=tempfile::Builder::new().prefix("fix-tilde-").tempdir_in(&base).unwrap();
 let db=Database::open(&t.path().join("library")).unwrap();let parent=t.path().join("cloud");fs::create_dir(&parent).unwrap();
 let raw=format!("~/{}",parent.strip_prefix(dirs::home_dir().unwrap()).unwrap().to_string_lossy());
 super::agents::agent_save(&db,super::agents::AgentSaveInput{agent_uuid:Some("00000000-0000-4000-8000-00000000a001".into()),display_name:"Claude Code".into(),global_root:raw,supports_project:true,project_subdir:Some(".claude/skills".into())}).unwrap();
 assert!(folder_store::create(&db,&parent.to_string_lossy()).is_err());assert_eq!(fs::read_dir(&parent).unwrap().count(),0);
 let other=t.path().join("other");fs::create_dir(&other).unwrap();let id=folder_store::create(&db,&other.to_string_lossy()).unwrap();let c=FolderClient::new(&db,&id).unwrap();
 assert!(super::agents::agent_save(&db,super::agents::AgentSaveInput{agent_uuid:None,display_name:"Blocked QA".into(),global_root:c.root.join("nested").to_string_lossy().into(),supports_project:false,project_subdir:None}).is_err());
 assert!(super::agents::scan_root_add(&db,&c.root.to_string_lossy(),"Project",None).is_err());
 assert!(transfer::migrate_storage_root(&db,&c.root.join("library").to_string_lossy()).is_err());
}
#[tokio::test]
async fn ic5_maximum_raw_package_roundtrips_with_zip_overhead() {
 use std::io::{Read,Write};
 let t=tempfile::tempdir().unwrap();let(db,ops,_c)=setup(t.path());let dir=t.path().join("large-skill");fs::create_dir(&dir).unwrap();let md=b"---\nname: large-skill\ndescription: QA\n---\n\nBody\n";fs::write(dir.join("SKILL.md"),md).unwrap();
 let limit=crate::core::models::MAX_PACKAGE_BYTES;let mut random=fs::File::open("/dev/urandom").unwrap().take(limit-md.len() as u64);let mut file=fs::File::create(dir.join("data.bin")).unwrap();std::io::copy(&mut random,&mut file).unwrap();file.flush().unwrap();drop(file);
 let p=transfer::import_inspect(&db,&[dir.to_string_lossy().into()]).unwrap();assert_eq!(p.valid_count,1);
 transfer::import_commit(&db,&p.staging_id,UNGROUPED_UUID,&p.candidates,&[transfer::ImportDecisionInput{candidate_id:p.candidates[0].candidate_id.clone(),action:"import".into()}]).unwrap();let skill=library::fetch_skills_by_state(&db,"active").unwrap().pop().unwrap();
 let zip=cloud_sync::zip_cas_package(&db,&skill.package_hash).unwrap();println!("R6 accepted_package_bytes={} zip_bytes={} archive_read_limit={}",limit,zip.as_file().metadata().unwrap().len(),super::folder_store::MAX_PACKAGE_ARCHIVE_BYTES);assert!(zip.as_file().metadata().unwrap().len() as u64>limit);
 let result=cloud_sync::sync_first_setup(&db,&ops,"upload_local").await;println!("R6 sync_error={:?}",result.as_ref().err().map(|e|(&e.code,&e.message)));assert_eq!(result.unwrap().status,"synced");
 let b=Database::open(&t.path().join("library-b")).unwrap();let ob=OperationManager::new();
 folder_store::connect(&b,&_c.root.to_string_lossy()).unwrap();cloud_sync::sync_first_setup(&b,&ob,"merge").await.unwrap();
 assert_eq!(library::get_skill_by_uuid(&b,&skill.skill_uuid).unwrap().package_hash,skill.package_hash);
}

#[tokio::test]
async fn archived_backup_is_available_and_restorable_without_connection() {
 let t=tempfile::tempdir().unwrap();let(db,_ops,c)=setup(t.path());let s=import(&db,t.path());
 let manifest=cloud_sync::build_local_manifest(&db,&c.descriptor.store_uuid).unwrap();let snapshot=serde_json::to_string(&manifest.skills[&s.skill_uuid]).unwrap();
 db.conn.lock().unwrap().execute("INSERT INTO conflict_backups(backup_id,store_uuid,dataset_epoch,storage_scope,conflict_id,entity_type,entity_uuid,display_name,package_hash,metadata_snapshot_json,context,created_at) VALUES ('archived-qa',?1,1,'local','qa','skill',?2,'Archived QA',?3,?4,'archive','qa')",rusqlite::params![c.descriptor.store_uuid,s.skill_uuid,s.package_hash,snapshot]).unwrap();
 folder_store::disconnect(&db).unwrap();db.conn.lock().unwrap().execute("UPDATE sync_stores SET state='archived',folder_path='',folder_bookmark=NULL",[]).unwrap();
 let status=cloud_sync::sync_status(&db).unwrap();assert!(!status.connected);assert_eq!(status.conflict_backup_count,1);assert_eq!(cloud_sync::sync_list_conflict_backups(&db).unwrap().len(),1);
 let id=cloud_sync::sync_restore_conflict_backup(&db,"archived-qa").unwrap();assert_ne!(id,s.skill_uuid);assert_eq!(library::get_skill_by_uuid(&db,&id).unwrap().package_hash,s.package_hash);
 println!("R7 backend connected=false available_offline_backups=1 restore_works=true; UI route covered by fixes-regressions.test.tsx");
}

#[tokio::test]
async fn ic5_oversized_transport_rejected_before_staging_allocation() {
 let t=tempfile::tempdir().unwrap();let(db,_,c)=setup(t.path());let epoch=c.active_epoch().unwrap();
 let id=format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,"a".repeat(64));
 fs::File::create(c.root.join(&id)).unwrap().set_len(super::folder_store::MAX_PACKAGE_ARCHIVE_BYTES+1).unwrap();
 let staging=db.root_path().join("staging");let count=fs::read_dir(&staging).unwrap().count();
 assert!(c.download_package(&id,&staging).await.is_err());assert_eq!(fs::read_dir(staging).unwrap().count(),count);
}
