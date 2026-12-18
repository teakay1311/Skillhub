//! Isolated regressions for the v0.1.5 audit. No real Agent or iCloud roots.
use super::{agents::*, library::*, scanner::*, transfer::*};
use crate::core::{db::Database, models::UNGROUPED_UUID, ops::OperationManager};
use std::{fs, path::Path};

fn fixture() -> (tempfile::TempDir, Database) {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(&t.path().join("library")).unwrap();
    (t, db)
}
fn package(path: &Path, name: &str) {
    fs::create_dir_all(path).unwrap();
    fs::write(path.join("SKILL.md"), format!("---\nname: {name}\ndescription: Audit QA\n---\n\nSafe QA content\n")).unwrap();
}
fn skill(db: &Database, root: &Path) -> crate::core::models::SkillDto {
    let source = root.join("qa-skill"); package(&source, "qa-skill");
    let inspected = import_inspect(db, &[source.to_string_lossy().into_owned()]).unwrap();
    import_commit(db, &inspected.staging_id, UNGROUPED_UUID, &inspected.candidates,
        &[ImportDecisionInput {candidate_id: inspected.candidates[0].candidate_id.clone(), action: "import".into()}]).unwrap();
    fetch_skills_by_state(db, "active").unwrap().remove(0)
}
fn assert_integrity(db: &Database) {
    let c = db.conn.lock().unwrap();
    assert_eq!(c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
    assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn ag_06_preview_rejects_leaf_and_parent_symlinks() {
    let (t, db) = fixture(); let s = skill(&db, t.path()); let cas = db.cas().unwrap();
    let outside = t.path().join("outside");fs::create_dir(&outside).unwrap();
    fs::write(outside.join("private.txt"), "OUTSIDE_QA_CONTENT").unwrap();
    let base = cas.package_dir(&s.package_hash);
    for (name, target, requested) in [("leaf", outside.join("private.txt"), "leaf"), ("parent", outside.clone(), "parent/private.txt")] {
        std::os::unix::fs::symlink(target, base.join(name)).unwrap();
        assert!(cas.read_file_preview(&s.package_hash, requested).is_err(), "must not read {requested}");
    }
}

#[test]
fn ag_10_failed_initialization_can_reopen_without_deleting_database() {
    let t = tempfile::tempdir().unwrap();let root = t.path().join("library");fs::create_dir(&root).unwrap();
    fs::write(root.join("backups"), "not a directory").unwrap();
    assert!(Database::open(&root).is_err());fs::remove_file(root.join("backups")).unwrap();
    let db = Database::open(&root).expect("retry after fixing directory must initialize safely");
    assert_eq!(db.get_meta("schema_version").unwrap().as_deref(), Some("2"));assert_integrity(&db);
}

#[test]
fn ag_12_restore_preserves_dates_and_monotonic_revision() {
    let (t, db) = fixture();let s = skill(&db, t.path());
    db.conn.lock().unwrap().execute("UPDATE skills SET revision=7,created_at='2020-01-01T00:00:00Z',updated_at='2021-01-01T00:00:00Z',state='trash',deleted_at='2021-01-01T00:00:00Z' WHERE skill_uuid=?1", [&s.skill_uuid]).unwrap();
    let (zip, _) = create_local_backup(&db, db.backups_dir().to_str().unwrap(), "manual").unwrap();
    restore_local_backup(&db, zip.to_str().unwrap(), "replace").unwrap();
    let c = db.conn.lock().unwrap();
    let row:(i64,String,Option<String>) = c.query_row("SELECT revision,created_at,deleted_at FROM skills WHERE skill_uuid=?1", [&s.skill_uuid], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(row, (8, "2020-01-01T00:00:00Z".into(), Some("2021-01-01T00:00:00Z".into())));
    drop(c);assert_integrity(&db);
}

#[test]
fn ag_13_duplicate_scan_candidate_never_creates_two_owners() {
    let (t, db) = fixture();db.conn.lock().unwrap().execute("DELETE FROM agents", []).unwrap();
    let root = t.path().canonicalize().unwrap().join("agent");package(&root.join("qa-scan"), "qa-scan");
    let agent = agent_save(&db, AgentSaveInput {agent_uuid:None,display_name:"QA Agent".into(),global_root:root.to_string_lossy().into_owned(),supports_project:false,project_subdir:None}).unwrap();
    let ops = OperationManager::new();
    let scan = scan_start(&db,&ops,ScanStartOptions {agent_uuids:Some(vec![agent.agent_uuid]),include_projects:false,codex_config_override:Some(t.path().join("absent"))},None).unwrap();
    let candidate = scan.observations[0].candidate_id.clone();
    let item = || ScanAdoptItemInput {candidate_id:candidate.clone(), action:"import".into(), allow_sensitive:false};
    let result = scan_adopt(&db,&ops,ScanAdoptRequest {run_uuid:scan.run_uuid,group_uuid:None,items:vec![item(),item()]});
    assert!(result.is_err());assert!(fetch_skills_by_state(&db,"active").unwrap().is_empty());assert_integrity(&db);
}

#[test]
fn ag_14_personal_names_are_not_protected_roots() {
    let t = tempfile::tempdir().unwrap();
    for slug in ["managed","enterprise","plugins","extensions","bundled","builtin"] {
        let path=t.path().canonicalize().unwrap().join(format!("{slug}/project/.claude/skills/{slug}"));fs::create_dir_all(&path).unwrap();
        assert!(!is_protected_path(&path,false).0, "personal path {path:?}");
        assert!(is_protected_path(&path,true).0);
    }
}

#[test]
fn ag_15_conflict_restore_limits_unicode_name() {
    let (t, db) = fixture();let s = skill(&db,t.path());let name="ế".repeat(250);
    {let c=db.conn.lock().unwrap();
    c.execute("INSERT INTO sync_stores(store_uuid,display_name,dataset_uuid,device_uuid,device_name) VALUES('qa','QA','dataset','device','QA')", []).unwrap();
    c.execute("INSERT INTO conflict_backups(backup_id,store_uuid,dataset_epoch,storage_scope,conflict_id,entity_type,entity_uuid,display_name,package_hash,metadata_snapshot_json,context,created_at) VALUES('qa-backup','qa',1,'local','qa-conflict','skill',?1,?2,?3,'{}','QA','2026-01-01T00:00:00Z')", rusqlite::params![s.skill_uuid,name,s.package_hash]).unwrap();}
    let id=super::cloud_sync::sync_restore_conflict_backup(&db,"qa-backup").unwrap();
    let restored=get_skill_by_uuid(&db,&id).unwrap();assert!(restored.display_name.chars().count()<=256);assert_integrity(&db);
}

#[test]
fn ag_19_metadata_failure_rolls_back_skill_and_search_together() {
    let (t, db)=fixture();let s=skill(&db,t.path());
    db.conn.lock().unwrap().execute_batch("DROP TABLE skills_fts;").unwrap();
    assert!(update_skill_metadata(&db,&s.skill_uuid,"Must roll back","",UNGROUPED_UUID,Some(s.revision)).is_err());
    let current=get_skill_by_uuid(&db,&s.skill_uuid).unwrap();assert_eq!(current.display_name,s.display_name);assert_eq!(current.revision,s.revision);
}

#[test]
fn ag_21_missing_empty_backup_directory_is_recreated_safely() {
    let (_t,db)=fixture();fs::remove_dir(db.backups_dir()).unwrap();
    ensure_pre_download_backup(&db,"qa","qa-scope",None).unwrap();
    assert!(db.backups_dir().is_dir());assert_integrity(&db);
}

#[test]
fn ag_04_invalid_project_root_is_denied_without_blocking_valid_roots() {
    let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();
    let base=t.path().canonicalize().unwrap();let project=base.join("project");fs::create_dir_all(&project).unwrap();
    let outside=base.join("outside");package(&outside.join("outside-skill"),"outside-skill");
    let root=base.join("valid-agent");package(&root.join("valid-skill"),"valid-skill");
    let agent=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA Root".into(),global_root:root.to_string_lossy().into(),supports_project:true,project_subdir:Some(".qa/skills".into())}).unwrap();
    fs::create_dir_all(project.join(".qa")).unwrap();std::os::unix::fs::symlink(&outside,project.join(".qa/skills")).unwrap();
    {let c=db.conn.lock().unwrap();c.execute("INSERT INTO projects(project_uuid,display_name,canonical_path,created_at) VALUES('qa-project','QA',?1,'2026-01-01')",[project.to_str().unwrap()]).unwrap();c.execute("INSERT INTO scan_roots(root_uuid,agent_uuid,scope,project_uuid,canonical_path,enabled,permission_state) VALUES('bad-root',?1,'Project','qa-project',?2,1,'granted')",rusqlite::params![agent.agent_uuid,project.join(".qa/skills").to_str().unwrap()]).unwrap();}
    assert!(agents_list(&db,false).is_ok());
    let roots=collect_authorized_scan_roots(&db,None,true).unwrap();assert!(roots.iter().any(|r|r.path==root));assert!(!roots.iter().any(|r|r.path==outside));
    assert_eq!(scan_roots_list(&db).unwrap().into_iter().find(|r|r.root_uuid=="bad-root").unwrap().permission_state,"denied");
    let out=scan_start(&db,&OperationManager::new(),ScanStartOptions{agent_uuids:Some(vec![agent.agent_uuid]),include_projects:true,codex_config_override:Some(base.join("none"))},None).unwrap();
    assert!(out.observations.iter().any(|o|o.slug=="valid-skill"));assert!(!out.observations.iter().any(|o|o.slug=="outside-skill"));assert_integrity(&db);
}

#[test]
fn ag_09_recreated_inode_keeps_adopted_ownership_and_consumers() {
    use super::installer::*;
    let (t,db)=fixture();let s=skill(&db,t.path());let root=t.path().canonicalize().unwrap().join("agent");
    let agent=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA Install".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();let ops=OperationManager::new();
    let target=InstallTargetSpec{agent_uuid:agent.agent_uuid,scope:"Global".into(),project_path:None};
    let apply=||install_apply(&db,&ops,InstallApplyRequest{skill_uuids:vec![s.skill_uuid.clone()],targets:vec![target.clone()],plan_id:None},None);
    apply().unwrap();let path=root.join(&s.slug);let old=crate::core::fs_atomic::physical_key_for(&path);
    db.conn.lock().unwrap().execute("UPDATE physical_installations SET ownership='adopted' WHERE physical_key=?1",[&old]).unwrap();
    fs::rename(&path,root.join("retained-old")).unwrap();crate::core::fs_atomic::copy_dir_safe(&db.cas().unwrap().package_dir(&s.package_hash),&path,crate::core::models::MAX_PACKAGE_BYTES,crate::core::models::MAX_PACKAGE_FILES,crate::core::models::MAX_PACKAGE_DEPTH).unwrap();
    let out=apply().unwrap();assert_eq!(out.linked_count,1);let new=crate::core::fs_atomic::physical_key_for(&path);assert_ne!(old,new);
    let c=db.conn.lock().unwrap();let (owner,role):(String,String)=c.query_row("SELECT owner_skill_uuid,ownership FROM physical_installations WHERE physical_key=?1",[new],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(owner,s.skill_uuid);assert_eq!(role,"adopted");assert!(!c.prepare("SELECT 1 FROM op_journal WHERE status='running'").unwrap().exists([]).unwrap());drop(c);assert_integrity(&db);
}

#[test]
fn ag_13_replay_and_deleted_group_do_not_create_extra_owners() {
    let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();let root=t.path().canonicalize().unwrap().join("agent");package(&root.join("candidate"),"candidate");
    let a=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA Adopt".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();let ops=OperationManager::new();let scan=scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![a.agent_uuid]),include_projects:false,codex_config_override:Some(t.path().join("absent"))},None).unwrap();
    let group=save_group(&db,None,"Removed QA",None,None).unwrap();db.conn.lock().unwrap().execute("UPDATE groups SET deleted_at='2026-01-01' WHERE group_uuid=?1",[&group.group_uuid]).unwrap();
    let request=|group_uuid|ScanAdoptRequest{run_uuid:scan.run_uuid.clone(),group_uuid,items:vec![ScanAdoptItemInput{candidate_id:scan.observations[0].candidate_id.clone(),action:"import".into(),allow_sensitive:false}]};
    assert_eq!(scan_adopt(&db,&ops,request(Some(group.group_uuid))).unwrap().error_count,1);assert!(fetch_skills_by_state(&db,"active").unwrap().is_empty());
    assert_eq!(scan_adopt(&db,&ops,request(None)).unwrap().ok_count,1);
    let replay=scan_adopt(&db,&ops,request(None)).unwrap();assert_eq!(replay.ok_count,0);assert_eq!(fetch_skills_by_state(&db,"active").unwrap().len(),1);assert_integrity(&db);
}

#[test]
fn ag_19_unchanged_save_preserves_a_newer_recovery_draft() {
    let (t,db)=fixture();let s=skill(&db,t.path());let draft=editor_open(&db,&s.skill_uuid).unwrap();
    editor_save_draft(&db,&s.skill_uuid,"newer unsaved text",true).unwrap();
    editor_commit(&db,&s.skill_uuid,&s.skill_md,&draft.base_hash,false).unwrap();
    let c=db.conn.lock().unwrap();let text:String=c.query_row("SELECT draft_text FROM editor_drafts WHERE skill_uuid=?1",[&s.skill_uuid],|r|r.get(0)).unwrap();assert_eq!(text,"newer unsaved text");
}

#[test]
fn ag_20_storage_rejects_configured_hermes_root_without_touching_it() {
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join(".hermes/skills");fs::create_dir_all(&root).unwrap();
    agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA Hermes".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();let target=root.join("library");assert!(migrate_storage_root(&db,target.to_str().unwrap()).is_err());assert!(!target.exists());assert_eq!(db.root_path().canonicalize().unwrap(),base.join("library"));assert_integrity(&db);
}

#[test]
fn ag_10_unknown_or_nonempty_unversioned_database_is_preserved() {
    for sql in ["CREATE TABLE unknown(value TEXT);", "CREATE TABLE app_meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);INSERT INTO app_meta VALUES('user-data','keep');"] {
        let t=tempfile::tempdir().unwrap();let root=t.path().join("library");fs::create_dir(&root).unwrap();let path=root.join("skill_manager.db");let conn=rusqlite::Connection::open(&path).unwrap();conn.execute_batch(sql).unwrap();drop(conn);let before=fs::read(&path).unwrap();assert!(Database::open(&root).is_err());assert_eq!(fs::read(&path).unwrap(),before);
    }
}

#[test]
fn ag_06_preview_rejects_symlinked_hash_prefix_package_and_cas_root() {
    for level in 0..3 {
        let (t,db)=fixture();let s=skill(&db,t.path());let cas=db.cas().unwrap();assert!(cas.read_file_preview(&s.package_hash,"SKILL.md").is_ok());let package=cas.package_dir(&s.package_hash);let prefix=package.parent().unwrap();let root=prefix.parent().unwrap();let target=match level{0=>package.clone(),1=>prefix.to_path_buf(),_=>root.to_path_buf()};let retained=t.path().join("retained");fs::rename(&target,&retained).unwrap();std::os::unix::fs::symlink(&retained,&target).unwrap();assert!(cas.read_file_preview(&s.package_hash,"SKILL.md").is_err());
    }
}

#[test]
fn two_fix_14_nested_agent_names_do_not_reset_source_namespace() {
    let t=tempfile::tempdir().unwrap();let root=t.path().canonicalize().unwrap();
    for (relative,protected) in [(".claude/plugins/opencode/skills/demo",true),(".claude/skills/opencode/plugins",false),("project/opencode/.claude/skills/plugins",false),(".config/opencode/plugins/opencode/skills/demo",true)] {
        let path=root.join(relative);fs::create_dir_all(&path).unwrap();
        assert_eq!(is_protected_path(&path,false).0,protected,"{relative}");
    }
}


#[test]
fn two_fix_14_old_permissions_require_rescan_preserving_links_and_grants() {
    use super::{scan_cache,source_policy};use rusqlite::params;use serde_json::Value;
    let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();
    let base=t.path().canonicalize().unwrap();let library_skill=skill(&db,t.path());let ops=OperationManager::new();
    let mut ids=Vec::new();
    for (i,relative) in [".claude/plugins/opencode/skills",".claude/skills/opencode","ordinary/skills"].iter().enumerate() {
        let root=base.join(relative);let slug=if i==1 {"plugins"}else if i==0 {"demo"}else{"untouched"};package(&root.join(slug),slug);
        ids.push(agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:format!("QA {i}"),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap().agent_uuid);
    }
    let options=||ScanStartOptions{agent_uuids:Some(ids.clone()),include_projects:false,codex_config_override:Some(base.join("absent"))};
    let scan=scan_start(&db,&ops,options(),None).unwrap();assert_eq!(scan.observations.len(),3);
    let plugin=scan.observations.iter().find(|o|o.slug=="demo").unwrap();let personal=scan.observations.iter().find(|o|o.slug=="plugins").unwrap();
    let pk=plugin.locations[0].physical_key.clone();let uk=personal.locations[0].physical_key.clone();
    let untouched=scan.observations.iter().find(|o|o.slug=="untouched").unwrap().locations[0].physical_key.clone();
    let original_bytes=fs::read(base.join(".claude/plugins/opencode/skills/demo/SKILL.md")).unwrap();
    // Model the reviewed version's false negative and false positive in all stored evidence.
    {
        let c=db.conn.lock().unwrap();let (raw,scope):(String,String)=c.query_row("SELECT counts_json,scope_json FROM scan_runs WHERE run_uuid=?1",[&scan.run_uuid],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        let mut dto:Value=serde_json::from_str(&raw).unwrap();for o in dto["observations"].as_array_mut().unwrap() {
            for loc in o["locations"].as_array_mut().unwrap() {
                if loc["physical_key"]==pk {loc["ownership"]="adopted".into();loc["location_type"]="personal".into();}
                if loc["physical_key"]==uk {loc["ownership"]="protected".into();loc["location_type"]="plugin".into();}
            }
        }
        let mut scope:Value=serde_json::from_str(&scope).unwrap();for b in scope["source_bindings"].as_array_mut().unwrap() {if b["physical_key"]==pk {b["read_only"]=false.into();}}
        c.execute("UPDATE scan_runs SET counts_json=?1,scope_json=?2 WHERE run_uuid=?3",params![dto.to_string(),scope.to_string(),scan.run_uuid]).unwrap();
        c.execute("UPDATE physical_installations SET owner_skill_uuid=?1,ownership='adopted' WHERE physical_key=?2",params![library_skill.skill_uuid,pk]).unwrap();
        c.execute("UPDATE physical_installations SET ownership='protected' WHERE physical_key=?1",[&uk]).unwrap();
        let rows=c.prepare("SELECT key,value FROM app_meta WHERE key GLOB 'installation_policy_v1:*' OR key GLOB 'source_entries_v1:*'").unwrap().query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).unwrap().collect::<Result<Vec<_>,_>>().unwrap();
        for (key,raw) in rows {let mut v:Value=serde_json::from_str(&raw).unwrap();if key==format!("{}{}",source_policy::PREFIX,pk){v["base_ownership"]="adopted".into();}
            for field in ["sources","entries"] {if let Some(list)=v[field].as_array_mut() {for b in list {if b["physical_key"]==pk {b["read_only"]=false.into();}}}}
            c.execute("UPDATE app_meta SET value=?1 WHERE key=?2",params![v.to_string(),key]).unwrap();
        }
    }
    let snapshot=|db:&Database| {let c=db.conn.lock().unwrap();c.query_row("SELECT owner_skill_uuid,observed_hash,(SELECT COUNT(*) FROM agent_consumers WHERE physical_key=?1) FROM physical_installations WHERE physical_key=?1",[&pk],|r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,i64>(2)?))).unwrap()};
    let before=snapshot(&db);let group=get_skill_by_uuid(&db,&library_skill.skill_uuid).unwrap().group_uuid;
    {let c=db.conn.lock().unwrap();c.execute_batch("SAVEPOINT qa_without_display_cache;DELETE FROM scan_runs;").unwrap();
     assert_eq!(scan_cache::current(&c).unwrap().pending.len(),2,"policy/registry evidence survives removal of display cache");
     c.execute_batch("ROLLBACK TO qa_without_display_cache;RELEASE qa_without_display_cache;").unwrap();}
    let conn=db.conn.lock().unwrap();let changes=conn.total_changes();let state=scan_cache::current(&conn).unwrap();assert_eq!(state.pending.len(),2);drop(conn);
    let projected=scan_last_result(&db).unwrap().unwrap();for o in projected.observations.iter().filter(|o|o.slug=="demo"||o.slug=="plugins") {assert!(!o.has_writable);assert!(!o.content_readable);assert!(o.locations.iter().all(|l|!l.tracked));}
    {let c=db.conn.lock().unwrap();assert_eq!(c.total_changes(),changes,"read-only projection must not write");
        assert!(source_policy::mutation_protected(&c,&pk,&base.join(".claude/plugins/opencode/skills/demo"),"adopted").unwrap());
        assert!(source_policy::mutation_protected(&c,&uk,&base.join(".claude/skills/opencode/plugins"),"protected").unwrap());
        scan_cache::remember_permission_changes(&c).unwrap();let n=c.total_changes();scan_cache::remember_permission_changes(&c).unwrap();assert_eq!(n,c.total_changes(),"invalidation idempotent");}
    assert_eq!(snapshot(&db),before);assert_eq!(get_skill_by_uuid(&db,&library_skill.skill_uuid).unwrap().group_uuid,group);
    // Cancelled root verification must not clear either pending requirement.
    let cancel=crate::core::ops::CancelHandle::new();cancel.cancel();assert!(scan_start(&db,&ops,options(),Some(&cancel)).unwrap().cancelled);
    assert_eq!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.len(),2);
    {let c=db.conn.lock().unwrap();let state=scan_cache::current(&c).unwrap();
     scan_cache::finish_scan(&c,&scan_cache::RootScanOutcome{run_uuid:"qa-failed".into(),requested:state.pending.iter().cloned().collect(),successful:vec![],failed:state.pending.iter().cloned().collect(),cancelled:false}).unwrap();
     assert_eq!(scan_cache::current(&c).unwrap().pending.len(),2);}
    let fresh=scan_start(&db,&ops,options(),None).unwrap();assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());
    let p=fresh.observations.iter().find(|o|o.slug=="demo").unwrap();assert_eq!(p.locations[0].ownership,"protected");
    let u=fresh.observations.iter().find(|o|o.slug=="plugins").unwrap();assert_eq!(u.locations[0].ownership,"unmanaged");
    assert_eq!(fresh.observations.iter().find(|o|o.slug=="untouched").unwrap().locations[0].physical_key,untouched);
    let adopt=scan_adopt(&db,&ops,ScanAdoptRequest{run_uuid:fresh.run_uuid.clone(),group_uuid:None,items:vec![ScanAdoptItemInput{candidate_id:p.candidate_id.clone(),action:"import".into(),allow_sensitive:false}]}).unwrap();assert_eq!(adopt.ok_count,0);
    assert_eq!(snapshot(&db),before);assert_eq!(fs::read(base.join(".claude/plugins/opencode/skills/demo/SKILL.md")).unwrap(),original_bytes);
    let second=scan_start(&db,&ops,options(),None).unwrap();assert_eq!(second.total_locations,fresh.total_locations);assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());
    assert_integrity(&db);
}

#[test]
fn r1r2_nested_worktree_skill_repo_keeps_actual_plugin_protected() {
 let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();
 let base=t.path().canonicalize().unwrap();let root=base.join(".codex/worktrees/review/skills/.claude/plugins/opencode/skills");
 package(&root.join("demo"),"demo");
 let agent=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA nested plugin".into(),global_root:root.to_string_lossy().into_owned(),supports_project:false,project_subdir:None}).unwrap();
 let ops=OperationManager::new();let options=ScanStartOptions{agent_uuids:Some(vec![agent.agent_uuid]),include_projects:false,codex_config_override:Some(base.join("none"))};
 let result=scan_start(&db,&ops,options,None).unwrap();let obs=&result.observations[0];
 eprintln!("nested root {:?}: path_protected={}; observed_ownership={}; state={}",root,is_protected_path(&root.join("demo"),false).0,obs.locations[0].ownership,obs.state_code);
 let adopted=scan_adopt(&db,&ops,ScanAdoptRequest{run_uuid:result.run_uuid.clone(),group_uuid:None,items:vec![ScanAdoptItemInput{candidate_id:obs.candidate_id.clone(),action:"import".into(),allow_sensitive:false}]}).unwrap();
 eprintln!("nested protected source: adopt ok={} errors={}",adopted.ok_count,adopted.error_count);
 let removed=super::installer::uninstall_apply(&db,&ops,vec![super::installer::UninstallTargetInput{physical_key:obs.locations[0].physical_key.clone(),confirm_unmanaged:false}]).unwrap();
 eprintln!("plugin uninstall after adoption: ok={} skipped={} source_still_exists={}",removed.ok_count,removed.skipped_count,root.join("demo/SKILL.md").exists());
 assert_eq!(adopted.ok_count,0,"actual plugin root in a repository named skills must retain namespace protection");
 assert_eq!(obs.locations[0].ownership,"protected");assert!(!obs.has_writable);
 assert_eq!((removed.ok_count,removed.skipped_count),(0,1));assert!(root.join("demo/SKILL.md").is_file());
}

#[test]
fn r1r2_route_and_context_matrix() {
    let t=tempfile::tempdir().unwrap();let base=t.path().canonicalize().unwrap();
    for (root,entry,protected) in [
        (".codex/worktrees/x/skills/.claude/plugins/opencode/skills","demo",true),
        (".claude/plugins/opencode/skills","demo",true),
        (".claude/skills","opencode/plugins",false),
        (".claude/skills","tool/.claude/plugins/payload",false),
        (".claude/skills/tool/.claude/plugins/skills","demo",true),
        (".agents/skills","plugins",false),(".codex/skills","extensions",false),
        (".config/opencode/skills","managed",false),("project/.opencode/skills","plugins",false),
        (".gemini/skills","bundled",false),(".hermes/skills/web/plugins","tool",false),
        ("project/plugins","tool",false),(".claude/extensions/cache/skills","tool",true),
        (".gemini/enterprise/skills","tool",true),(".hermes/builtin/skills","tool",true),
    ] {
        let path=base.join(root);let role=source_root_namespace(&path,false);
        assert_eq!(role.0,protected,"{root}");
        let spec=AgentRootSpec {agent_uuid:"qa".into(),adapter_key:"custom".into(),agent_name:"QA".into(),path:path.clone(),scope:"Global".into(),project_uuid:None,project_path:String::new(),location_type:role.1.into(),read_only:role.0,root_uuid:Some("qa-root".into())};
        assert_eq!(spec.namespace_for(&path.join(entry)).unwrap().0,protected,"{root}/{entry}");
        assert!(spec.namespace_for(&base.join("unrelated")).is_none());
        let invalid=AgentRootSpec{scope:"Project".into(),project_path:base.join("other-project").to_string_lossy().into(),..spec};
        assert!(invalid.namespace_for(&path.join(entry)).is_none());
        // Exercise the same route table through discovery, cached projection and both planners.
        let (_qa,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();
        let slug=entry.split('/').next().unwrap();let target=path.join(slug);package(&target,slug);
        if entry.contains('/') {fs::create_dir_all(path.join(entry)).unwrap();}
        let agent=r1r2_agent(&db,&path,"Matrix");let ops=OperationManager::new();
        let scan=r1r2_scan(&db,&ops,&[agent.agent_uuid.clone()],&base);
        let observed=scan.observations.iter().find(|o|o.slug==slug).unwrap();
        assert_eq!(observed.locations[0].ownership=="protected",protected,"discovery {root}");
        let projected=scan_last_result(&db).unwrap().unwrap();let cached=projected.observations.iter().find(|o|o.slug==slug).unwrap();
        assert_eq!(cached.locations[0].ownership=="protected",protected,"projection {root}");
        let preview=super::linked_sources::preview(&db,&ops,super::linked_sources::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:observed.locations[0].physical_key.clone(),action:"adopt".into(),source_entry_id:None,skill_uuid:None}).unwrap();
        assert_eq!(preview.can_adopt,!protected,"source preview {root}");
        let library=skill(&db,_qa.path());let plan=super::installer::install_plan(&db,&super::installer::InstallPlanRequest{skill_uuids:vec![library.skill_uuid],targets:vec![super::installer::InstallTargetSpec{agent_uuid:agent.agent_uuid,scope:"Global".into(),project_path:None}]}).unwrap();
        assert_eq!(plan.rows[0].action=="blocked_protected",protected,"install plan {root}");assert_integrity(&db);
        fs::remove_dir_all(&target).unwrap();
    }
    for path in ["/Library/Agent/skills","/etc/codex/skills","/private/etc/codex/skills"] {assert!(source_root_namespace(Path::new(path),false).0);}
    assert!(source_root_namespace(&base.join("custom"),true).0);
}

fn r1r2_scan(db:&Database,ops:&OperationManager,ids:&[String],base:&Path)->crate::core::models::ScanRunResultDto {
    scan_start(db,ops,ScanStartOptions{agent_uuids:Some(ids.to_vec()),include_projects:false,codex_config_override:Some(base.join("none"))},None).unwrap()
}
fn r1r2_agent(db:&Database,path:&Path,name:&str)->crate::core::models::AgentDto {
    agent_save(db,AgentSaveInput{agent_uuid:None,display_name:name.into(),global_root:path.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap()
}
fn r1r2_evidence(name:&str,value:serde_json::Value) {
    if let Some(dir)=std::env::var_os("SKILLHUB_R1R2_EVIDENCE") {let dir=std::path::PathBuf::from(dir);fs::create_dir_all(&dir).unwrap();fs::write(dir.join(name),serde_json::to_vec_pretty(&value).unwrap()).unwrap();}
}
fn r1r2_snapshot(db:&Database)->Vec<String> {
    let c=db.conn.lock().unwrap();[
        "SELECT json_group_array(json_array(skill_uuid,group_uuid,package_hash,revision,state)) FROM (SELECT * FROM skills ORDER BY skill_uuid)",
        "SELECT json_group_array(json_array(skill_uuid,display_name,description,skill_md)) FROM (SELECT * FROM skills_fts ORDER BY skill_uuid)",
        "SELECT json_group_array(json_array(physical_key,canonical_path,owner_skill_uuid,observed_hash,ownership,presence)) FROM (SELECT * FROM physical_installations ORDER BY physical_key)",
        "SELECT json_group_array(json_array(physical_key,agent_uuid,scope,project_uuid,availability)) FROM (SELECT * FROM agent_consumers ORDER BY physical_key,agent_uuid,scope,project_uuid)",
        "SELECT json_group_array(json_array(key,value)) FROM (SELECT * FROM app_meta ORDER BY key)",
        "SELECT json_group_array(json_array(scan_run_uuid,physical_key,source_json)) FROM (SELECT * FROM observations ORDER BY scan_run_uuid,physical_key)",
    ].into_iter().map(|sql|c.query_row(sql,[],|r|r.get::<_,String>(0)).unwrap()).collect()
}

#[test]
fn r1r2_legacy_rescan_faults_rollback_all_linked_metadata() {
    use super::{scan_cache,source_registry,source_policy};use rusqlite::params;use serde_json::Value;use std::os::unix::fs::MetadataExt;
    for fault in ["startup","policy","registry","late"] {
        let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();let base=t.path().canonicalize().unwrap();let owner=skill(&db,t.path());
        let root=base.join(".codex/worktrees/x/skills/.claude/plugins/opencode/skills");let target=root.join("demo");package(&target,"demo");let a=r1r2_agent(&db,&root,"Protected");
        let other=base.join("ordinary");package(&other.join("ordinary"),"ordinary");let b=r1r2_agent(&db,&other,"Unchanged");let ids=vec![a.agent_uuid,b.agent_uuid];let ops=OperationManager::new();let scan=r1r2_scan(&db,&ops,&ids,&base);
        let key=scan.observations.iter().find(|o|o.slug=="demo").unwrap().locations[0].physical_key.clone();
        {let c=db.conn.lock().unwrap();c.execute("UPDATE physical_installations SET owner_skill_uuid=?1,ownership='adopted' WHERE physical_key=?2",params![owner.skill_uuid,key]).unwrap();
            let rows=c.prepare("SELECT key,value FROM app_meta WHERE key GLOB 'installation_policy_v1:*' OR key GLOB 'source_entries_v1:*'").unwrap().query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).unwrap().collect::<Result<Vec<_>,_>>().unwrap();
            for (name,raw) in rows {let mut v:Value=serde_json::from_str(&raw).unwrap();if name==format!("{}{}",source_policy::PREFIX,key){v["base_ownership"]="adopted".into();}
                for field in ["sources","entries"] {if let Some(values)=v[field].as_array_mut(){for source in values {if source["physical_key"]==key {source["read_only"]=false.into();}}}}
                c.execute("UPDATE app_meta SET value=?1 WHERE key=?2",params![v.to_string(),name]).unwrap();
            }
            let raw:String=c.query_row("SELECT scope_json FROM scan_runs WHERE run_uuid=?1",[&scan.run_uuid],|r|r.get(0)).unwrap();let mut v:Value=serde_json::from_str(&raw).unwrap();for source in v["source_bindings"].as_array_mut().unwrap(){if source["physical_key"]==key{source["read_only"]=false.into();}}
            c.execute("UPDATE scan_runs SET scope_json=?1 WHERE run_uuid=?2",params![v.to_string(),scan.run_uuid]).unwrap();source_registry::ensure(&c).unwrap();
        }
        assert_eq!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.len(),1);
        if fault!="startup" {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();scan_cache::remember_permission_changes(&tx).unwrap();tx.commit().unwrap();}
        let before=r1r2_snapshot(&db);let bytes=fs::read(target.join("SKILL.md")).unwrap();let inode=fs::metadata(&target).unwrap().ino();
        let filter=match fault {"startup"=>"NEW.key='needs_rescan'","policy"=>"NEW.key GLOB 'installation_policy_v1:*'","registry"=>"NEW.key GLOB 'source_entries_v1:*'",_=>"NEW.key='scan_rescan_requirements_v1'"};
        db.conn.lock().unwrap().execute_batch(&format!("CREATE TEMP TRIGGER r1r2_fault BEFORE INSERT ON app_meta WHEN {filter} BEGIN SELECT RAISE(ABORT,'QA metadata failure'); END;")).unwrap();
        if fault=="startup" {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();assert!(scan_cache::remember_permission_changes(&tx).is_err());}
        else {assert!(scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(ids.clone()),include_projects:false,codex_config_override:Some(base.join("none"))},None).is_err(),"{fault}");}
        let failed=r1r2_snapshot(&db);
        r1r2_evidence(&format!("r1-{fault}.json"),serde_json::json!({"fault":fault,"before":before,"after_failed_transaction":failed,"agent_inode_before":inode,"agent_inode_after":fs::metadata(&target).unwrap().ino(),"agent_bytes_unchanged":fs::read(target.join("SKILL.md")).unwrap()==bytes}));
        assert_eq!(failed,before,"{fault}");assert_eq!(fs::read(target.join("SKILL.md")).unwrap(),bytes);assert_eq!(fs::metadata(&target).unwrap().ino(),inode);
        {let c=db.conn.lock().unwrap();assert!(source_policy::mutation_protected(&c,&key,&target,"adopted").unwrap());assert_eq!(scan_cache::current(&c).unwrap().pending.len(),1);c.execute_batch("DROP TRIGGER r1r2_fault").unwrap();}
        r1r2_scan(&db,&ops,&ids,&base);assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());
        let c=db.conn.lock().unwrap();let actual:(Option<String>,String)=c.query_row("SELECT owner_skill_uuid,ownership FROM physical_installations WHERE physical_key=?1",[&key],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(actual,(Some(owner.skill_uuid.clone()),"protected".into()));drop(c);
        let first=r1r2_snapshot(&db);r1r2_scan(&db,&ops,&ids,&base);let second=r1r2_snapshot(&db);
        r1r2_evidence(&format!("r1-{fault}-recovered.json"),serde_json::json!({"after_success":first,"after_repeat":second,"owner_uuid":owner.skill_uuid,"library_group":owner.group_uuid,"library_hash":owner.package_hash,"pending_empty":true}));
        assert_eq!(&first[..4],&second[..4]);assert_integrity(&db);
    }
}

#[test]
fn r1r2_mixed_batches_keep_protected_and_process_personal() {
    use super::installer::*;
    for action in ["adopt","install","update","uninstall"] {for reverse in [false,true] {
        let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();let base=t.path().canonicalize().unwrap();let ops=OperationManager::new();
        let locked=base.join(".codex/worktrees/x/skills/.claude/plugins/opencode/skills");let personal=base.join("personal");package(&locked.join("locked"),"locked");package(&personal.join("personal"),"personal");
        let a=r1r2_agent(&db,&locked,"Protected");let b=r1r2_agent(&db,&personal,"Personal");let ids=vec![a.agent_uuid.clone(),b.agent_uuid.clone()];let scan=r1r2_scan(&db,&ops,&ids,&base);
        let protected=scan.observations.iter().find(|o|o.slug=="locked").unwrap();let open=scan.observations.iter().find(|o|o.slug=="personal").unwrap();let protected_key=protected.locations[0].physical_key.clone();let open_key=open.locations[0].physical_key.clone();let bytes=fs::read(locked.join("locked/SKILL.md")).unwrap();
        let out=if action=="adopt" {
            let mut items=vec![protected,open].into_iter().map(|o|ScanAdoptItemInput{candidate_id:o.candidate_id.clone(),action:"import".into(),allow_sensitive:false}).collect::<Vec<_>>();if reverse{items.reverse();}
            scan_adopt(&db,&ops,ScanAdoptRequest{run_uuid:scan.run_uuid.clone(),group_uuid:None,items}).unwrap()
        } else if action=="install" {
            let s=skill(&db,t.path());let mut targets=ids.iter().map(|id|InstallTargetSpec{agent_uuid:id.clone(),scope:"Global".into(),project_path:None}).collect::<Vec<_>>();if reverse{targets.reverse();}
            let out=install_apply(&db,&ops,InstallApplyRequest{skill_uuids:vec![s.skill_uuid],targets,plan_id:None},None).unwrap();assert!(personal.join("qa-skill/SKILL.md").is_file());assert!(!locked.join("qa-skill").exists());out
        } else {
            scan_adopt(&db,&ops,ScanAdoptRequest{run_uuid:scan.run_uuid.clone(),group_uuid:None,items:vec![ScanAdoptItemInput{candidate_id:open.candidate_id.clone(),action:"import".into(),allow_sensitive:false}]}).unwrap();
            if action=="uninstall" {let mut targets=vec![protected_key.clone(),open_key.clone()].into_iter().map(|key|UninstallTargetInput{physical_key:key,confirm_unmanaged:false}).collect::<Vec<_>>();if reverse{targets.reverse();}let out=uninstall_apply(&db,&ops,targets).unwrap();assert!(!personal.join("personal").exists());out}
            else {let owner=fetch_skills_by_state(&db,"active").unwrap().remove(0);let draft=editor_open(&db,&owner.skill_uuid).unwrap();editor_commit(&db,&owner.skill_uuid,"---\nname: personal\ndescription: QA\n---\nupdated body\n",&draft.base_hash,false).unwrap();let mut targets=vec![protected_key.clone(),open_key.clone()].into_iter().map(|key|UpdateConflictTargetInput{physical_key:key,skill_uuid:owner.skill_uuid.clone(),confirm_unmanaged_overwrite:false}).collect::<Vec<_>>();if reverse{targets.reverse();}let out=update_conflict_apply(&db,&ops,UpdateConflictApplyRequest{targets}).unwrap();assert!(fs::read_to_string(personal.join("personal/SKILL.md")).unwrap().contains("updated body"));out}
        };
        assert_eq!(out.ok_count,1,"{action} reverse={reverse}");assert_eq!(out.skipped_count,1,"{action}");assert_eq!(fs::read(locked.join("locked/SKILL.md")).unwrap(),bytes);assert_integrity(&db);
    }}
}

#[test]
fn r1r2_hermes_categories_keep_parent_context() {
    let (t,db)=fixture();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();let base=t.path().canonicalize().unwrap();
    let root=base.join(".hermes/skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");
    let agent=r1r2_agent(&db,&root,"QA Hermes");db.conn.lock().unwrap().execute("UPDATE agents SET adapter_key='hermes' WHERE agent_uuid=?1",[&agent.agent_uuid]).unwrap();
    let ops=OperationManager::new();let scan=r1r2_scan(&db,&ops,&[agent.agent_uuid],&base);let observed=scan.observations.iter().find(|o|o.slug=="demo").unwrap();
    assert_eq!(observed.locations[0].ownership,"unmanaged");assert!(observed.has_writable);
    let key=observed.locations[0].physical_key.clone();
    let preview=super::linked_sources::preview(&db,&ops,super::linked_sources::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:key.clone(),action:"adopt".into(),source_entry_id:None,skill_uuid:None}).unwrap();assert!(preview.can_adopt);
    let adopted=scan_adopt(&db,&ops,ScanAdoptRequest{run_uuid:scan.run_uuid,group_uuid:None,items:vec![ScanAdoptItemInput{candidate_id:observed.candidate_id.clone(),action:"import".into(),allow_sensitive:false}]}).unwrap();assert_eq!(adopted.ok_count,1);
    let c=db.conn.lock().unwrap();assert!(!super::source_policy::mutation_protected(&c,&key,&target,"adopted").unwrap());drop(c);assert_integrity(&db);
}

#[test]
fn residual_custom_hermes_context_is_not_replaced_by_payload() {
 for location in [".hermes/skills","custom-personal-skills"] {
 let t=tempfile::tempdir().unwrap();let base=t.path().canonicalize().unwrap();let db=Database::open(&base.join("library")).unwrap();
 db.conn.lock().unwrap().execute("DELETE FROM agents WHERE adapter_key!='hermes'",[]).unwrap();
 let ops=OperationManager::new();let root=base.join(location);let target=root.join("web/.claude/plugins/demo");fs::create_dir_all(&target).unwrap();fs::write(target.join("SKILL.md"),"---\nname: demo\ndescription: QA\n---\nbody\n").unwrap();
 let agent=agent_save(&db,AgentSaveInput{agent_uuid:Some("00000000-0000-4000-8000-00000000a005".into()),display_name:"Hermes Agent".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
 let roots=collect_authorized_scan_roots(&db,Some(&[agent.agent_uuid.clone()]),false).unwrap();assert!(roots.iter().all(|r|!r.read_only));
 let scan=scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![agent.agent_uuid]),include_projects:false,codex_config_override:Some(base.join("none"))},None).unwrap();let obs=scan.observations.iter().find(|o|o.slug=="demo").unwrap();
 eprintln!("REVIEW_CUSTOM_ROOT location={location} roots_personal=true observed={} has_writable={}",obs.locations[0].ownership,obs.has_writable);
 assert!(obs.has_writable,"the authorized personal root must govern its category payload at {location}");
 }
}
#[test]
fn residual_agent_readiness_agrees_with_protected_declared_root() {
 let t=tempfile::tempdir().unwrap();let base=t.path().canonicalize().unwrap();let db=Database::open(&base.join("library")).unwrap();db.conn.lock().unwrap().execute("DELETE FROM agents",[]).unwrap();let root=base.join(".claude/skills/tool/.claude/plugins/skills");fs::create_dir_all(&root).unwrap();
 let agent=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA declared plugin".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();let roots=collect_authorized_scan_roots(&db,Some(&[agent.agent_uuid.clone()]),false).unwrap();assert!(roots.iter().all(|r|r.read_only));
 eprintln!("REVIEW_READY root_read_only=true agent_install_ready={}",agent.install_ready);assert!(!agent.install_ready,"a protected declared root must not be advertised as install-ready");
}

fn residual_hermes(db:&Database,root:&Path)->String {
    db.conn.lock().unwrap().execute("DELETE FROM agents WHERE adapter_key!='hermes'",[]).unwrap();
    agent_save(db,AgentSaveInput{agent_uuid:Some("00000000-0000-4000-8000-00000000a005".into()),display_name:"Hermes Agent".into(),global_root:root.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap().agent_uuid
}
#[test]
fn residual_custom_source_preview_adopt_edit_update_and_protected_context() {
    use super::{linked_sources as linked,installer::*};
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();
    let scan=r1r2_scan(&db,&ops,&[agent.clone()],&base);let key=scan.observations[0].locations[0].physical_key.clone();
    let request=linked::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:key,action:"adopt".into(),source_entry_id:None,skill_uuid:None};
    let p=linked::preview(&db,&ops,request).unwrap();assert!(p.can_adopt);linked::validate(&db,&ops,&p.request,&p.plan_id).unwrap();
    let id=linked::adopt(&db,&ops,p.request,&p.plan_id).unwrap();let group=save_group(&db,None,"Context QA",None,None).unwrap();let s=get_skill_by_uuid(&db,&id).unwrap();update_skill_metadata(&db,&id,"Custom QA","",&group.group_uuid,Some(s.revision)).unwrap();
    r1r2_scan(&db,&ops,&[agent.clone()],&base);let draft=editor_open(&db,&id).unwrap();editor_commit(&db,&id,"---\nname: demo\ndescription: QA\n---\nupdated context body\n",&draft.base_hash,false).unwrap();
    let key=db.conn.lock().unwrap().query_row("SELECT physical_key FROM physical_installations WHERE canonical_path=?1",[target.to_str().unwrap()],|r|r.get::<_,String>(0)).unwrap();
    let p=linked::preview(&db,&ops,linked::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:key.clone(),action:"update".into(),source_entry_id:None,skill_uuid:Some(id.clone())}).unwrap();assert!(p.can_update,"{:?}",p.blocked_reason);
    let out=update_conflict_apply_reviewed(&db,&ops,UpdateConflictApplyRequest{targets:vec![UpdateConflictTargetInput{physical_key:key,skill_uuid:id.clone(),confirm_unmanaged_overwrite:false}]},Some((p.request,p.plan_id))).unwrap();assert_eq!(out.ok_count,1);
    assert!(fs::read_to_string(target.join("SKILL.md")).unwrap().contains("updated context body"));let s=get_skill_by_uuid(&db,&id).unwrap();assert_eq!(s.group_uuid,group.group_uuid);assert_eq!(s.display_name,"Custom QA");
    // A separately declared plugin source now protects this same target, even before scanning it.
    let independent=r1r2_agent(&db,target.parent().unwrap(),"Independent protected source");assert!(!independent.install_ready);
    let key=db.conn.lock().unwrap().query_row("SELECT physical_key FROM physical_installations WHERE canonical_path=?1",[target.to_str().unwrap()],|r|r.get::<_,String>(0)).unwrap();
    let p=linked::preview(&db,&ops,linked::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:key.clone(),action:"update".into(),source_entry_id:None,skill_uuid:Some(id)}).unwrap();assert!(!p.can_update);
    let bytes=fs::read(target.join("SKILL.md")).unwrap();let out=uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:key,confirm_unmanaged:false}]).unwrap();assert_eq!(out.skipped_count,1);assert_eq!(fs::read(target.join("SKILL.md")).unwrap(),bytes);assert_integrity(&db);
}
#[test]
fn residual_history_requires_unique_categorized_parent_evidence() {
    use super::{source_policy::ContextIndex,source_registry};
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();r1r2_scan(&db,&ops,&[agent.clone()],&base);
    let sources=source_registry::bindings(&db.conn.lock().unwrap()).unwrap();let binding=sources.iter().find(|s|s.entry_path.as_deref()==Some(&target)).unwrap();let identity=binding.root();
    // Removing a configured scope must not turn category path tokens into a new independent root.
    agent_save(&db,AgentSaveInput{agent_uuid:Some(agent.clone()),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
    let c=db.conn.lock().unwrap();let roots=authorized_roots(&c,None,true).unwrap();assert!(ContextIndex::from_roots(&roots).root_protected(&identity));
    let index=ContextIndex::with_history(&c,&roots,&sources).unwrap();assert!(!index.root_protected(&identity));assert!(!index.namespace_protected(&target,&sources));
    c.execute("UPDATE agents SET capabilities_json='{}' WHERE agent_uuid=?1",[&agent]).unwrap();assert!(ContextIndex::with_history(&c,&roots,&sources).unwrap().root_protected(&identity));
    c.execute("UPDATE agents SET capabilities_json='{\"layout\":\"categorized\",\"supports_project\":false}' WHERE agent_uuid=?1",[&agent]).unwrap();
    c.execute("DELETE FROM scan_runs",[]).unwrap();assert!(ContextIndex::with_history(&c,&roots,&sources).unwrap().root_protected(&identity));drop(c);assert_integrity(&db);
}
#[test]
fn residual_legacy_context_pending_without_cache_and_transaction_faults() {
    use super::{scan_cache,source_policy,source_registry};use std::os::unix::fs::MetadataExt;
    for cache in [false,true] {for fault in ["startup","policy","registry","late"] {
        let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();let scan=r1r2_scan(&db,&ops,&[agent.clone()],&base);let obs=&scan.observations[0];let key=obs.locations[0].physical_key.clone();
        let adopted=scan_adopt(&db,&ops,ScanAdoptRequest{run_uuid:scan.run_uuid.clone(),group_uuid:None,items:vec![ScanAdoptItemInput{candidate_id:obs.candidate_id.clone(),action:"import".into(),allow_sensitive:false}]}).unwrap();assert_eq!(adopted.ok_count,1);r1r2_scan(&db,&ops,&[agent.clone()],&base);
        {let c=db.conn.lock().unwrap();c.execute("UPDATE physical_installations SET ownership='protected' WHERE physical_key=?1",[&key]).unwrap();if !cache{c.execute("DELETE FROM scan_runs",[]).unwrap();}source_registry::ensure(&c).unwrap();}
        assert_eq!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.len(),1);
        if fault!="startup" {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();scan_cache::remember_permission_changes(&tx).unwrap();tx.commit().unwrap();}
        let request=super::linked_sources::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:key.clone(),action:"adopt".into(),source_entry_id:None,skill_uuid:None};assert!(!super::linked_sources::preview(&db,&ops,request).unwrap().can_adopt);
        let before=r1r2_snapshot(&db);let bytes=fs::read(target.join("SKILL.md")).unwrap();let inode=fs::metadata(&target).unwrap().ino();
        let filter=match fault{"startup"=>"NEW.key='needs_rescan'","policy"=>"NEW.key GLOB 'installation_policy_v1:*'","registry"=>"NEW.key GLOB 'source_entries_v1:*'",_=>"NEW.key='scan_rescan_requirements_v1'"};db.conn.lock().unwrap().execute_batch(&format!("CREATE TEMP TRIGGER residual_fault BEFORE INSERT ON app_meta WHEN {filter} BEGIN SELECT RAISE(ABORT,'QA context write failure'); END;")).unwrap();
        if fault=="startup" {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();assert!(scan_cache::remember_permission_changes(&tx).is_err());}else{assert!(scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![agent.clone()]),include_projects:false,codex_config_override:Some(base.join("none"))},None).is_err());}
        let failed=r1r2_snapshot(&db);assert_eq!(before,failed);assert_eq!(inode,fs::metadata(&target).unwrap().ino());assert_eq!(bytes,fs::read(target.join("SKILL.md")).unwrap());assert!(source_policy::mutation_protected(&db.conn.lock().unwrap(),&key,&target,"protected").unwrap());
        r1r2_evidence(&format!("residual-{cache}-{fault}.json"),serde_json::json!({"before":before,"failed":failed,"bytes_unchanged":true,"inode":inode,"pending":true}));
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER residual_fault").unwrap();r1r2_scan(&db,&ops,&[agent.clone()],&base);assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());
        let state=r1r2_snapshot(&db);r1r2_scan(&db,&ops,&[agent],&base);let repeated=r1r2_snapshot(&db);assert_eq!(&state[..4],&repeated[..4]);
        r1r2_evidence(&format!("residual-{cache}-{fault}.json"),serde_json::json!({"before":before,"failed":failed,"after_success":state,"after_repeat":repeated,"bytes_unchanged":true,"inode":inode,"pending_after_success":false}));assert_eq!(db.conn.lock().unwrap().query_row("SELECT ownership FROM physical_installations WHERE physical_key=?1",[&key],|r|r.get::<_,String>(0)).unwrap(),"adopted");assert_integrity(&db);
    }}
}

#[test]
fn residual_scope_install_restore_keeps_global_blocked_and_project_exact() {
    use super::{installer::*,cloud_restore::*};use crate::core::models::DeviceProfileRecordDto;
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();db.conn.lock().unwrap().execute("DELETE FROM agents WHERE adapter_key!='claude-code'",[]).unwrap();
    let root=base.join(".claude/skills/tool/.claude/plugins/skills");fs::create_dir_all(&root).unwrap();let agent=agent_save(&db,AgentSaveInput{agent_uuid:Some("00000000-0000-4000-8000-00000000a001".into()),display_name:"Claude Code".into(),global_root:root.to_string_lossy().into(),supports_project:true,project_subdir:None}).unwrap();assert!(!agent.install_ready);
    let s=skill(&db,t.path());let project=base.join("project");fs::create_dir(&project).unwrap();let mut records=Vec::new();for scope in ["Global","Project"] {records.push(DeviceProfileRecordDto{skill_uuid:s.skill_uuid.clone(),skill_name:s.display_name.clone(),package_hash:s.package_hash.clone(),adapter_key:"claude-code".into(),agent_display_name:"Claude Code".into(),custom_agent_uuid:None,scope:scope.into(),project_uuid:(scope=="Project").then(||"remote-project".into()),project_name:(scope=="Project").then(||"QA".into())});}
    db.set_meta("active_sync_store_uuid","qa").unwrap();db.conn.lock().unwrap().execute("INSERT INTO sync_stores(store_uuid,display_name,dataset_uuid,device_uuid,device_name) VALUES('qa','QA','qa','qa-current','QA')",[]).unwrap();
    db.conn.lock().unwrap().execute("INSERT INTO sync_device_profiles(store_uuid,device_uuid,display_name,is_current,records_json,updated_at) VALUES('qa','qa-remote','Remote',0,?1,'2026-01-01T00:00:00Z')",[serde_json::to_string(&records).unwrap()]).unwrap();
    let req=CloudRestoreRequest{source_device_uuid:"qa-remote".into(),selected_skill_uuids:vec![s.skill_uuid.clone()],agent_mappings:Default::default(),project_mappings:std::collections::HashMap::from([("remote-project".into(),project.to_string_lossy().into())]),include_project_scope:true,selected_agents:Some(vec![agent.agent_uuid.clone()])};
    let plan=cloud_restore_plan(&db,&req).unwrap();assert_eq!(plan.rows.len(),2);assert_eq!(plan.rows.iter().find(|r|r.scope=="Global").unwrap().action,"blocked_protected");assert_eq!(plan.rows.iter().find(|r|r.scope=="Project").unwrap().action,"install");
    let out=cloud_restore_apply(&db,&OperationManager::new(),&req,None).unwrap();assert_eq!((out.ok_count,out.skipped_count),(1,1));assert!(project.join(".claude/skills/qa-skill/SKILL.md").is_file());assert!(!root.join("qa-skill").exists());assert_eq!(device_profiles_list(&db).unwrap().iter().find(|p|p.device_uuid=="qa-remote").unwrap().records.len(),2);
    // A normal Global root that does not exist yet can still be created from its writable parent.
    db.set_meta("active_sync_store_uuid","").unwrap();
    let fresh=base.join("fresh-global");let personal=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"Fresh personal".into(),global_root:fresh.to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();assert!(personal.install_ready);
    let out=install_apply(&db,&OperationManager::new(),InstallApplyRequest{skill_uuids:vec![s.skill_uuid],targets:vec![InstallTargetSpec{agent_uuid:personal.agent_uuid,scope:"Global".into(),project_path:None}],plan_id:None},None).unwrap();assert_eq!(out.ok_count,1);assert!(fresh.join("qa-skill/SKILL.md").is_file());assert_integrity(&db);
}

#[test]
fn r1_final_shared_context_fresh_scan_must_not_recreate_permission_pending() {
    use super::scan_cache;
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");
    let hermes=residual_hermes(&db,&root);
    let protected=r1r2_agent(&db,target.parent().unwrap(),"Independent protected source");
    let ops=OperationManager::new();
    let mut pending_counts=Vec::new();
    for round in 1..=2 {
        let scan=r1r2_scan(&db,&ops,&[hermes.clone(),protected.agent_uuid.clone()],&base);
        let obs=scan.observations.iter().find(|o|o.slug=="demo").unwrap();let req=scan_cache::current(&db.conn.lock().unwrap()).unwrap();
        eprintln!("R1_FINAL_SHARED round={round} ownership={} location_type={} pending={:?}",obs.locations[0].ownership,obs.locations[0].location_type,req.pending);
        pending_counts.push(req.pending.len());
    }
    assert_eq!(pending_counts,vec![0,0],"fresh successful context evidence must not require another rescan");
}
#[test]
fn r1_final_removed_hermes_category_projection_keeps_proven_namespace() {
    use super::{source_policy::ContextIndex,source_registry};
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();r1r2_scan(&db,&ops,&[agent.clone()],&base);
    agent_save(&db,AgentSaveInput{agent_uuid:Some(agent),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
    let history={let c=db.conn.lock().unwrap();let roots=authorized_roots(&c,None,true).unwrap();let sources=source_registry::bindings(&c).unwrap();ContextIndex::with_history(&c,&roots,&sources).unwrap().namespace_protected(&target,&sources)};
    let projected=scan_last_result(&db).unwrap().unwrap();let obs=projected.observations.iter().find(|o|o.slug=="demo").unwrap();
    eprintln!("R1_FINAL_HISTORY historical_protected={history} projection_ownership={} projection_tracked={}",obs.locations[0].ownership,obs.locations[0].tracked);
    assert_eq!(obs.locations[0].ownership=="protected",history,"historical category must have the same namespace in projection and registry");
}

#[test]
fn r1_final_control_personal_only_repeated_scan_clears_pending() {
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");package(&root.join("web/.claude/plugins/demo"),"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();
    for _ in 0..2 {r1r2_scan(&db,&ops,&[agent.clone()],&base);assert!(super::scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());}
    eprintln!("R1_FINAL_CONTROL personal_only two scans pending=[0,0]");
}

#[test]
fn r1_final_history_projection_preserves_registry_policy_and_unknown_guards() {
    for mode in ["valid","registry_missing","registry_malformed","registry_future","registry_unresolved","registry_read_only","policy_read_only","policy_future","policy_empty","no_capability","new_inode","protected_current"] {
        let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();let scanned=r1r2_scan(&db,&ops,&[agent.clone()],&base);let key=scanned.observations[0].locations[0].physical_key.clone();
        agent_save(&db,AgentSaveInput{agent_uuid:Some(agent.clone()),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
        {let c=db.conn.lock().unwrap();let entries=c.prepare("SELECT key,value FROM app_meta WHERE key GLOB 'source_entries_v1:*'").unwrap().query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).unwrap().collect::<Result<Vec<_>,_>>().unwrap();
        for (k,raw) in entries {let mut v:serde_json::Value=serde_json::from_str(&raw).unwrap();if v["root"]["root_path"].as_str()!=target.parent().unwrap().to_str(){continue;}
            match mode {"registry_future"=>v["version"]=2.into(),"registry_unresolved"=>{v["verified"]=false.into();v["unresolved_targets"]=serde_json::json!([target]);v["entries"]=serde_json::json!([]);},"registry_read_only"=>{for b in v["entries"].as_array_mut().unwrap(){b["read_only"]=true.into();}},_=>()}
            if mode=="registry_missing" {c.execute("DELETE FROM app_meta WHERE key=?1",[&k]).unwrap();}
            else {c.execute("UPDATE app_meta SET value=?1 WHERE key=?2",rusqlite::params![if mode=="registry_malformed"{"{".into()}else{v.to_string()},k]).unwrap();}
        }
        if mode.starts_with("policy_") {let name=format!("{}{}",super::source_policy::PREFIX,key);let raw:String=c.query_row("SELECT value FROM app_meta WHERE key=?1",[&name],|r|r.get(0)).unwrap();let mut v:serde_json::Value=serde_json::from_str(&raw).unwrap();if mode=="policy_future"{v["version"]=2.into();}else if mode=="policy_empty"{v["sources"]=serde_json::json!([]);}else{for b in v["sources"].as_array_mut().unwrap(){b["read_only"]=true.into();}}c.execute("UPDATE app_meta SET value=?1 WHERE key=?2",rusqlite::params![v.to_string(),name]).unwrap();}
        if mode=="no_capability" {c.execute("UPDATE agents SET capabilities_json='{}' WHERE agent_uuid=?1",[&agent]).unwrap();}}
        if mode=="new_inode" {fs::rename(&target,base.join("old-demo")).unwrap();package(&target,"demo");}
        if mode=="protected_current" {r1r2_agent(&db,target.parent().unwrap(),"Independent protected");}
        let before=r1r2_snapshot(&db);let changes=db.conn.lock().unwrap().total_changes();let projected=scan_last_result(&db).unwrap().unwrap();let o=projected.observations.iter().find(|o|o.slug=="demo").unwrap();let protected=o.locations[0].ownership=="protected";
        eprintln!("R1_EVIDENCE mode={mode} projected_protected={protected}");assert_eq!(protected,!matches!(mode,"valid"|"registry_missing"|"policy_empty"),"{mode}");assert!(!o.locations[0].tracked && !o.has_writable && !o.content_readable && o.skill_md.is_empty() && o.files.is_empty());assert_eq!(before,r1r2_snapshot(&db));assert_eq!(changes,db.conn.lock().unwrap().total_changes());assert_integrity(&db);
        r1r2_evidence(&format!("r1-final-evidence-{mode}.json"),serde_json::json!({"mode":mode,"before":before,"after":r1r2_snapshot(&db),"protected":protected,"untracked":true,"readable":false,"writable":false}));
    }
}

fn r1_final_history_fixture()->(tempfile::TempDir,Database,String,std::path::PathBuf,OperationManager) {
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");
    for (category,route) in ["web/.claude/plugins","data/.codex/extensions"].iter().enumerate() {for n in 0..6 {let name=format!("history-{category}-{n}");package(&root.join(route).join(&name),&name);}}
    let agent=residual_hermes(&db,&root);let ops=OperationManager::new();for _ in 0..8 {let s=r1r2_scan(&db,&ops,&[agent.clone()],&base);assert_eq!(s.total_skills,12);}
    (t,db,agent,base,ops)
}
#[test]
fn r1_final_history_reader_has_one_walk_per_phase_and_zero_writes() {
    use super::source_policy::history_metrics;
    let (_t,db,agent,base,_ops)=r1_final_history_fixture();
    let guard=history_metrics::start(&db.conn.lock().unwrap());let before=r1r2_snapshot(&db);scan_last_result(&db).unwrap().unwrap();let fast=guard.counts();assert_eq!((fast.calls,fast.missing,fast.walks,fast.rows),(1,0,0,0));assert_eq!(before,r1r2_snapshot(&db));
    agent_save(&db,AgentSaveInput{agent_uuid:Some(agent),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
    let before=r1r2_snapshot(&db);let changes=db.conn.lock().unwrap().total_changes();let mut counts=Vec::new();
    for _ in 0..2 {guard.reset();let p=scan_last_result(&db).unwrap().unwrap();assert_eq!(p.total_skills,12);for o in p.observations {assert!(!o.has_protected && !o.has_writable && !o.content_readable && o.skill_md.is_empty() && o.files.is_empty());assert!(o.locations.iter().all(|l|!l.tracked && l.ownership=="unmanaged"));}let c=guard.counts();assert_eq!((c.calls,c.missing,c.walks),(1,2,1));assert!((1..=8).contains(&c.rows));counts.push(c);}
    assert_eq!(before,r1r2_snapshot(&db));assert_eq!(changes,db.conn.lock().unwrap().total_changes());assert_integrity(&db);
    eprintln!("R1_HISTORY_COUNTS fast={fast:?} phases={counts:?}");r1r2_evidence("r1-final-history-counts.json",serde_json::json!({"fast":fast,"phases":counts,"skills":12,"categories":2,"completed_runs":8,"zero_writes":true}));
}
#[test]
#[ignore = "Controlled release-mode historical reader benchmark; run explicitly"]
fn r1_final_history_reader_12_skills_2_categories_8_scans() {
    let (_t,db,agent,base,_ops)=r1_final_history_fixture();agent_save(&db,AgentSaveInput{agent_uuid:Some(agent),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();
    let mut samples=Vec::new();let mut bytes=0;for _ in 0..6 {let at=std::time::Instant::now();let payload=crate::commands::read_app_payload(&db.read_view().unwrap(),false,true).unwrap();bytes=serde_json::to_vec(&payload).unwrap().len();assert!(bytes<=3*1024*1024);samples.push(at.elapsed().as_secs_f64()*1000.0);}
    samples.remove(0);samples.sort_by(f64::total_cmp);eprintln!("HISTORY_READER_12_2_8 samples_ms={samples:?} p95_ms={} bytes={bytes}",samples[4]);assert!(samples[4]<=250.0);assert_integrity(&db);
}

#[test]
fn r1_final_shared_partial_scan_and_binding_order_keep_protection() {
    use super::{scan_cache,source_policy::RootIdentity,linked_sources,installer::*};
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let hermes=residual_hermes(&db,&root);let ops=OperationManager::new();r1r2_scan(&db,&ops,&[hermes.clone()],&base);let protected=r1r2_agent(&db,target.parent().unwrap(),"Independent plugin");let original=fs::read(target.join("SKILL.md")).unwrap();
    for ids in [vec![hermes.clone()],vec![hermes.clone(),protected.agent_uuid.clone()],vec![protected.agent_uuid.clone(),hermes.clone()]] {
        let scan=r1r2_scan(&db,&ops,&ids,&base);let o=scan.observations.iter().find(|o|o.slug=="demo").unwrap();let key=&o.locations[0].physical_key;assert_eq!(o.locations[0].ownership,"protected");assert!(!o.has_writable);assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());
        let c=db.conn.lock().unwrap();let (counts,raw):(String,String)=c.query_row("SELECT counts_json,scope_json FROM scan_runs WHERE run_uuid=?1",[&scan.run_uuid],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();let roots=authorized_roots(&c,None,true).unwrap();drop(c);let mut scope:serde_json::Value=serde_json::from_str(&raw).unwrap();scope["source_bindings"].as_array_mut().unwrap().reverse();assert!(changed_permission_roots(&scan.run_uuid,&counts,&scope.to_string(),&roots).is_empty());
        let preview=linked_sources::preview(&db,&ops,linked_sources::SourceRequest{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),physical_key:key.clone(),action:"adopt".into(),source_entry_id:None,skill_uuid:None}).unwrap();assert!(!preview.can_adopt && !preview.can_update);
        let out=uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:key.clone(),confirm_unmanaged:false}]).unwrap();assert_eq!(out.skipped_count,1);assert_eq!(fs::read(target.join("SKILL.md")).unwrap(),original);eprintln!("R1_SHARED_ORDER ids={} location_type={} pending=0 protected=true",ids.len(),o.locations[0].location_type);
        assert!(roots.iter().any(|r|r.read_only && RootIdentity::from(r).root_path==target.parent().unwrap()));assert_integrity(&db);
    }
}
#[test]
fn r1_final_persisted_pending_reopen_partial_cancel_and_watcher_fence() {
    use super::{scan_cache,source_policy::RootIdentity};use std::os::unix::fs::MetadataExt;
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let hermes=residual_hermes(&db,&root);let protected=r1r2_agent(&db,target.parent().unwrap(),"Protected");let ordinary=base.join("ordinary");package(&ordinary.join("legacy"),"legacy");let other=r1r2_agent(&db,&ordinary,"Legacy");let ids=vec![hermes.clone(),protected.agent_uuid.clone(),other.agent_uuid.clone()];let ops=OperationManager::new();let scan=r1r2_scan(&db,&ops,&ids,&base);let legacy=scan.observations.iter().find(|o|o.slug=="legacy").unwrap();let bytes=fs::read(target.join("SKILL.md")).unwrap();let inode=fs::metadata(&target).unwrap().ino();
    let (fake,real)={let c=db.conn.lock().unwrap();c.execute("UPDATE physical_installations SET ownership='protected' WHERE physical_key=?1",[&legacy.locations[0].physical_key]).unwrap();let roots=authorized_roots(&c,None,true).unwrap();let fake=RootIdentity::from(roots.iter().find(|r|r.agent_uuid==hermes && r.path==target.parent().unwrap()).unwrap());let real=RootIdentity::from(roots.iter().find(|r|r.agent_uuid==other.agent_uuid && r.path==ordinary).unwrap());let mut state=scan_cache::current(&c).unwrap();assert!(state.pending.contains(&real));state.pending.insert(fake.clone());c.execute("INSERT OR REPLACE INTO app_meta(key,value) VALUES(?1,?2)",rusqlite::params![scan_cache::RESCAN_META,serde_json::to_string(&state).unwrap()]).unwrap();scan_cache::remember_unscoped_rescan(&c).unwrap();(fake,real)};
    let initial=r1r2_snapshot(&db);drop(db);let db=Database::open(&base.join("library")).unwrap();
    // Reopen seeds built-in defaults again; retain only this fixture's three Agents.
    db.conn.lock().unwrap().execute("DELETE FROM agents WHERE agent_uuid NOT IN (?1,?2,?3)",rusqlite::params![hermes,protected.agent_uuid,other.agent_uuid]).unwrap();
    let after_open=r1r2_snapshot(&db);assert_eq!(&initial[..4],&after_open[..4]);
    // The permission part of startup is the same transaction as AppBackendState::new.
    {let mut c=db.conn.lock().unwrap();let tx=c.transaction().unwrap();scan_cache::remember_permission_changes(&tx).unwrap();tx.commit().unwrap();let changes=c.total_changes();let tx=c.transaction().unwrap();scan_cache::remember_permission_changes(&tx).unwrap();tx.commit().unwrap();assert_eq!(changes,c.total_changes());}
    let before_reader=r1r2_snapshot(&db);let changes=db.conn.lock().unwrap().total_changes();scan_last_result(&db).unwrap();let pending=scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending;assert_eq!(pending,std::collections::BTreeSet::from([fake.clone(),real.clone()]));assert_eq!(before_reader,r1r2_snapshot(&db));assert_eq!(changes,db.conn.lock().unwrap().total_changes());
    r1r2_scan(&db,&ops,&[protected.agent_uuid.clone()],&base);assert_eq!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending,pending);let after_unrelated=r1r2_snapshot(&db);
    let cancel=crate::core::ops::CancelHandle::new();cancel.cancel();assert!(scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![hermes.clone()]),include_projects:false,codex_config_override:Some(base.join("none"))},Some(&cancel)).unwrap().cancelled);assert_eq!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending,pending);let after_cancel=r1r2_snapshot(&db);
    r1r2_scan(&db,&ops,&[hermes.clone()],&base);let after_fake=r1r2_snapshot(&db);assert_eq!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending,std::collections::BTreeSet::from([real.clone()]));assert_eq!(db.get_meta(scan_cache::WATCHER_META).unwrap().as_deref(),Some("1"));
    r1r2_scan(&db,&ops,&[other.agent_uuid.clone()],&base);assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());assert_eq!(db.get_meta(scan_cache::WATCHER_META).unwrap().as_deref(),Some("1"));assert_eq!(db.get_meta("needs_rescan").unwrap().as_deref(),Some("1"));let after_real=r1r2_snapshot(&db);
    BEFORE_SCAN_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(|db|scan_cache::remember_unscoped_rescan(&db.conn.lock().unwrap()).unwrap())));r1r2_scan(&db,&ops,&ids,&base);assert_eq!(db.get_meta(scan_cache::WATCHER_META).unwrap().as_deref(),Some("1"));assert_eq!(db.get_meta("needs_rescan").unwrap().as_deref(),Some("1"));let after_new_epoch=r1r2_snapshot(&db);
    r1r2_scan(&db,&ops,&ids,&base);assert!(scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());assert_eq!(db.get_meta("needs_rescan").unwrap().as_deref(),Some("0"));assert_ne!(db.get_meta(scan_cache::WATCHER_META).unwrap().as_deref(),Some("1"));assert_eq!(fs::read(target.join("SKILL.md")).unwrap(),bytes);assert_eq!(fs::metadata(&target).unwrap().ino(),inode);assert_integrity(&db);
    r1r2_evidence("r1-final-persisted-pending.json",serde_json::json!({"before":initial,"after_open":after_open,"after_startup_and_reader":before_reader,"after_unrelated":after_unrelated,"after_cancel":after_cancel,"after_fake_success":after_fake,"after_real_success":after_real,"after_new_epoch":after_new_epoch,"final":r1r2_snapshot(&db),"fake":fake,"real":real,"reader_zero_writes":true,"startup_idempotent":true,"cancel_keeps_pending":true,"watcher_fence_verified":true,"source_bytes_inode_unchanged":true}));
}

#[test]
fn r1_final_successful_scan_supersedes_old_protected_evidence_without_restoring_grants() {
    let (t,db)=fixture();let base=t.path().canonicalize().unwrap();let root=base.join("custom-skills");let target=root.join("web/.claude/plugins/demo");package(&target,"demo");let agent=residual_hermes(&db,&root);let ops=OperationManager::new();let old=r1r2_scan(&db,&ops,&[agent.clone()],&base);let key=old.observations[0].locations[0].physical_key.clone();
    {let c=db.conn.lock().unwrap();let (counts,scope):(String,String)=c.query_row("SELECT counts_json,scope_json FROM scan_runs WHERE run_uuid=?1",[&old.run_uuid],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();let mut counts:serde_json::Value=serde_json::from_str(&counts).unwrap();for o in counts["observations"].as_array_mut().unwrap(){for l in o["locations"].as_array_mut().unwrap(){l["ownership"]="protected".into();l["location_type"]="plugin".into();}}
    let mut scope:serde_json::Value=serde_json::from_str(&scope).unwrap();for b in scope["source_bindings"].as_array_mut().unwrap(){b["read_only"]=true.into();}c.execute("UPDATE scan_runs SET counts_json=?1,scope_json=?2 WHERE run_uuid=?3",rusqlite::params![counts.to_string(),scope.to_string(),old.run_uuid]).unwrap();
    let rows=c.prepare("SELECT key,value FROM app_meta WHERE key GLOB 'installation_policy_v1:*' OR key GLOB 'source_entries_v1:*'").unwrap().query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).unwrap().collect::<Result<Vec<_>,_>>().unwrap();for (k,raw) in rows {let mut v:serde_json::Value=serde_json::from_str(&raw).unwrap();for field in ["entries","sources"]{if let Some(sources)=v[field].as_array_mut(){for b in sources{b["read_only"]=true.into();}}}c.execute("UPDATE app_meta SET value=?1 WHERE key=?2",rusqlite::params![v.to_string(),k]).unwrap();}c.execute("UPDATE physical_installations SET ownership='protected' WHERE physical_key=?1",[&key]).unwrap();}
    assert!(!super::scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());let fresh=r1r2_scan(&db,&ops,&[agent.clone()],&base);assert_eq!(fresh.observations[0].locations[0].ownership,"unmanaged");assert!(super::scan_cache::current(&db.conn.lock().unwrap()).unwrap().pending.is_empty());
    agent_save(&db,AgentSaveInput{agent_uuid:Some(agent),display_name:"Hermes Agent".into(),global_root:base.join("new-root").to_string_lossy().into(),supports_project:false,project_subdir:None}).unwrap();let before=r1r2_snapshot(&db);let projected=scan_last_result(&db).unwrap().unwrap();assert_eq!(projected.observations[0].locations[0].ownership,"unmanaged");assert!(!projected.observations[0].has_protected && !projected.observations[0].has_writable);assert_eq!(before,r1r2_snapshot(&db));assert_eq!(db.conn.lock().unwrap().query_row("SELECT ownership FROM physical_installations WHERE physical_key=?1",[key],|r|r.get::<_,String>(0)).unwrap(),"unmanaged");assert_integrity(&db);
    r1r2_evidence("r1-final-retired-evidence.json",serde_json::json!({"old_run":old.run_uuid,"fresh_run":fresh.run_uuid,"cached_old_protection_not_reintroduced":true,"no_grant_inferred":true,"projection_zero_writes":true,"snapshot":before}));
}
