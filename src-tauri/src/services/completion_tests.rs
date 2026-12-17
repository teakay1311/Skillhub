//! Isolated regressions for the final Antigravity findings. No user roots or network.
use super::{agents::*, library::*, scanner::*};
use crate::core::{db::Database, models::*, ops::OperationManager};
use std::{fs, path::Path};
use tempfile::tempdir;

fn skill(root: &Path, body: &str) {
    fs::create_dir_all(root.join("demo")).unwrap();
    fs::write(
        root.join("demo/SKILL.md"),
        format!("---\nname: demo\ndescription: Original description\n---\n{body}\n"),
    )
    .unwrap();
}
fn agent(db: &Database, root: &Path, name: &str) -> AgentDto {
    agent_save(
        db,
        AgentSaveInput {
            agent_uuid: None,
            display_name: name.into(),
            global_root: root.to_string_lossy().into(),
            supports_project: false,
            project_subdir: None,
        },
    )
    .unwrap()
}
fn scan(db: &Database, ops: &OperationManager, ids: Vec<String>) -> ScanRunResultDto {
    scan_start(
        db,
        ops,
        ScanStartOptions {
            agent_uuids: Some(ids),
            include_projects: false,
            codex_config_override: Some(db.root_path().join("no-codex-config")),
        },
        None,
    )
    .unwrap()
}
fn adopt(
    db: &Database,
    ops: &OperationManager,
    s: &ScanRunResultDto,
    action: &str,
) -> OperationSummaryDto {
    scan_adopt(
        db,
        ops,
        ScanAdoptRequest {
            run_uuid: s.run_uuid.clone(),
            group_uuid: None,
            items: vec![ScanAdoptItemInput {
                candidate_id: s.observations[0].candidate_id.clone(),
                action: action.into(),
                allow_sensitive: false,
            }],
        },
    )
    .unwrap()
}

#[test]
fn postreview_historical_direct_and_ambiguous_consumers_keep_unknown_intent() {
    for ambiguous in [false,true] {
        let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
        let br=t.path().join("b");let extra=t.path().join("extra");fs::create_dir(&br).unwrap();skill(&extra,"B");
        let b=agent(&db,&br,"B");let root=scan_root_add(&db,extra.to_str().unwrap(),"Global",Some(&b.agent_uuid)).unwrap().remove(0);
        let first=scan(&db,&ops,vec![b.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
        let before=installations_list(&db).unwrap().remove(0);scan_root_remove(&db,&root.root_uuid).unwrap();
        {
            let conn=db.conn.lock().unwrap();
            conn.execute("UPDATE agent_consumers SET availability='available' WHERE physical_key=?1",[&before.physical_key]).unwrap();
            if ambiguous {
                // Older data can retain a consumer while its source provenance is absent.
                conn.execute("DELETE FROM app_meta WHERE key GLOB 'source_entries_v1:*'",[]).unwrap();
                conn.execute("DELETE FROM app_meta WHERE key=?1",[format!("{INSTALLATION_POLICY_META_PREFIX}{}",before.physical_key)]).unwrap();
                conn.execute("UPDATE observations SET source_json=NULL WHERE physical_key=?1",[&before.physical_key]).unwrap();
            }
        }
        scan(&db,&ops,vec![b.agent_uuid]);
        let after=installations_list(&db).unwrap();assert_eq!(after.len(),1);
        assert_eq!(after[0].availability,"unknown");assert_eq!(after[0].status,"conflict");
        assert_eq!(after[0].owner_skill_uuid,before.owner_skill_uuid);assert_eq!(after[0].observed_hash,before.observed_hash);
        assert!(extra.join("demo/SKILL.md").exists());
        assert!(fetch_skills_by_state(&db,"active").unwrap()[0].installed_agents.is_empty());
        assert!(super::cloud_restore::build_current_device_profile(&db).unwrap().records.is_empty());
    }
}

#[test]
fn postreview_empty_or_legacy_checkpoint_cannot_clear_global_warning() {
    for empty in [false,true] {
        let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
        let ar=t.path().join("a");skill(&ar,"A");let a=agent(&db,&ar,"A");
        let run=scan(&db,&ops,vec![a.agent_uuid]);
        let conn=db.conn.lock().unwrap();
        // Simulate a legacy sticky cause without refreshing epoch, so this checks the checkpoint itself.
        conn.execute("INSERT INTO app_meta(key,value) VALUES (?1,'1'),('needs_rescan','1') ON CONFLICT(key) DO UPDATE SET value='1'",[super::scan_cache::WATCHER_META]).unwrap();
        let roots=authorized_roots(&conn,None,true).unwrap().iter().map(super::source_policy::RootIdentity::from).collect::<Vec<_>>();
        let outcome=super::scan_cache::RootScanOutcome{run_uuid:run.run_uuid.clone(),requested:if empty{vec![]}else{roots.clone()},
            successful:if empty{vec![]}else{roots},failed:vec![],cancelled:false};
        if !empty {conn.execute("UPDATE scan_runs SET scope_json=json_remove(scope_json,'$.rescan_checkpoint') WHERE run_uuid=?1",[&run.run_uuid]).unwrap();}
        super::scan_cache::finish_scan(&conn,&outcome).unwrap();
        assert_eq!(conn.query_row("SELECT value FROM app_meta WHERE key='needs_rescan'",[],|r|r.get::<_,String>(0)).unwrap(),"1");
    }
}

#[test]
fn postreview_rescan_checkpoint_preserves_new_causes_and_configuration_changes() {
    use std::sync::Arc;
    for scenario in ["legacy", "legacy-sticky", "new-event", "root-added", "root-removed", "cancelled", "late"] {
        let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=Arc::new(OperationManager::new());
        // Full scans must remain entirely inside this fixture, including seeded Agents.
        {
            let conn=db.conn.lock().unwrap();
            let ids=conn.prepare("SELECT agent_uuid FROM agents WHERE is_custom=0").unwrap()
                .query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();
            for id in ids {conn.execute("UPDATE agents SET adapter_key=?1,global_root=?2,is_custom=1,capabilities_json='{}' WHERE agent_uuid=?3",
                rusqlite::params![format!("qa-{id}"),t.path().join("absent").join(&id).to_str().unwrap(),id]).unwrap();}
        }
        let ar=t.path().join("a");skill(&ar,"A");let a=agent(&db,&ar,"A");
        let extra=t.path().join("extra");fs::create_dir(&extra).unwrap();
        let removed=if scenario=="root-removed" {Some(scan_root_add(&db,extra.to_str().unwrap(),"Global",Some(&a.agent_uuid)).unwrap().remove(0).root_uuid)}else{None};
        let full_options=|| ScanStartOptions{agent_uuids:None,include_projects:true,codex_config_override:Some(t.path().join("absent-config"))};
        scan_start(&db,&ops,full_options(),None).unwrap();
        if scenario.starts_with("legacy") {
            db.set_meta("needs_rescan","1").unwrap();
            if scenario=="legacy-sticky" {db.set_meta(super::scan_cache::WATCHER_META,"1").unwrap();}
        }else{remember_unscoped_rescan(&db.conn.lock().unwrap()).unwrap();}
        let cancel=crate::core::ops::CancelHandle::new();
        match scenario {
            "new-event"=>BEFORE_SCAN_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(|db|remember_unscoped_rescan(&db.conn.lock().unwrap()).unwrap()))),
            "root-added"=>{
                let aid=a.agent_uuid.clone();let extra=extra.clone();
                BEFORE_SCAN_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(move |db|{scan_root_add(db,extra.to_str().unwrap(),"Global",Some(&aid)).unwrap();})));
            },
            "root-removed"=>BEFORE_SCAN_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(move |db|scan_root_remove(db,removed.as_ref().unwrap()).unwrap()))),
            "cancelled"=>{let cancel=cancel.clone();BEFORE_SCAN_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(move |_|cancel.cancel())));},
            "late"=>{
                let ops=Arc::clone(&ops);let absent=t.path().join("absent-config");
                BEFORE_SCAN_READ.with(|slot|*slot.borrow_mut()=Some(Box::new(move |db|{
                    scan_start(db,&ops,ScanStartOptions{agent_uuids:None,include_projects:true,codex_config_override:Some(absent)},None).unwrap();
                    remember_unscoped_rescan(&db.conn.lock().unwrap()).unwrap();
                })));
            },
            _=>(),
        }
        let outcome=scan_start(&db,&ops,full_options(),Some(&cancel));
        if scenario=="root-removed" {assert!(outcome.is_err());}else{assert!(outcome.is_ok(),"{scenario}");}
        assert_eq!(scan_cache_requires_rescan(&db).unwrap(),!scenario.starts_with("legacy"),"{scenario}");
        if !scenario.starts_with("legacy") {
            assert_eq!(db.get_meta(super::scan_cache::WATCHER_META).unwrap().as_deref(),Some("1"),"{scenario}");
            scan_start(&db,&ops,full_options(),None).unwrap();assert!(!scan_cache_requires_rescan(&db).unwrap(),"fresh full verification: {scenario}");
        }
    }
}

#[test]
fn postreview_consumer_reconciliation_preserves_other_projects_and_failed_roots() {
    use std::os::unix::fs::PermissionsExt;
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");let br=t.path().join("b");skill(&ar,"A");fs::create_dir(&br).unwrap();
    let a=agent(&db,&ar,"A");
    let b=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"B".into(),global_root:br.to_str().unwrap().into(),
        supports_project:true,project_subdir:Some(".qa/skills".into())}).unwrap();
    let first=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
    let mut projects=Vec::new();
    for name in ["p1","p2"] {
        let p=t.path().join(name);fs::create_dir(&p).unwrap();
        let root=scan_root_add(&db,p.to_str().unwrap(),"Project",Some(&b.agent_uuid)).unwrap().remove(0);
        fs::create_dir_all(&root.canonical_path).unwrap();
        std::os::unix::fs::symlink(ar.join("demo"),Path::new(&root.canonical_path).join("alias")).unwrap();projects.push(root);
    }
    std::os::unix::fs::symlink(ar.join("demo"),br.join("alias")).unwrap();
    let all=||ScanStartOptions{agent_uuids:Some(vec![a.agent_uuid.clone(),b.agent_uuid.clone()]),include_projects:true,codex_config_override:Some(t.path().join("absent"))};
    scan_start(&db,&ops,all(),None).unwrap();
    for (i,availability) in ["disabled","shadowed"].into_iter().enumerate() {
        db.conn.lock().unwrap().execute("UPDATE agent_consumers SET availability=?1 WHERE agent_uuid=?2 AND project_uuid IS ?3",
            rusqlite::params![availability,b.agent_uuid,projects[i].project_uuid]).unwrap();
    }
    fs::remove_file(br.join("alias")).unwrap();fs::remove_file(Path::new(&projects[0].canonical_path).join("alias")).unwrap();
    scan(&db,&ops,vec![b.agent_uuid.clone()]);
    let rows=installations_list(&db).unwrap();assert_eq!(rows.len(),3);assert!(!rows.iter().any(|r|r.agent_uuid==b.agent_uuid&&r.scope=="Global"));
    for availability in ["disabled","shadowed"] {assert!(rows.iter().any(|r|r.availability==availability));}
    scan_start(&db,&ops,all(),None).unwrap();
    let rows=installations_list(&db).unwrap();assert_eq!(rows.len(),2);
    assert!(rows.iter().any(|r|r.agent_uuid==b.agent_uuid&&r.project_uuid==projects[1].project_uuid));
    let extra=t.path().join("extra");fs::create_dir(&extra).unwrap();scan_root_add(&db,extra.to_str().unwrap(),"Global",Some(&b.agent_uuid)).unwrap();
    std::os::unix::fs::symlink(ar.join("demo"),br.join("alias")).unwrap();scan(&db,&ops,vec![b.agent_uuid.clone()]);
    fs::remove_file(br.join("alias")).unwrap();fs::set_permissions(&extra,fs::Permissions::from_mode(0)).unwrap();
    let failed=scan(&db,&ops,vec![b.agent_uuid.clone()]);fs::set_permissions(&extra,fs::Permissions::from_mode(0o700)).unwrap();assert!(!failed.errors.is_empty());
    assert!(installations_list(&db).unwrap().iter().any(|r|r.agent_uuid==b.agent_uuid&&r.scope=="Global"));
    scan(&db,&ops,vec![b.agent_uuid.clone()]);assert!(!installations_list(&db).unwrap().iter().any(|r|r.agent_uuid==b.agent_uuid&&r.scope=="Global"));
}

#[test]
fn postreview_unscoped_warning_write_is_atomic() {
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let conn=db.conn.lock().unwrap();
    let before:Vec<(String,String)>=conn.prepare("SELECT key,value FROM app_meta ORDER BY key").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<Result<_,_>>().unwrap();
    conn.execute_batch("CREATE TEMP TRIGGER reject_epoch BEFORE INSERT ON app_meta WHEN NEW.key='scan_rescan_epoch_v1' BEGIN SELECT RAISE(ABORT,'injected epoch failure'); END;").unwrap();
    assert!(remember_unscoped_rescan(&conn).is_err());
    let after:Vec<(String,String)>=conn.prepare("SELECT key,value FROM app_meta ORDER BY key").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<Result<_,_>>().unwrap();
    assert_eq!(before,after);
}

#[test]
fn postreview_removed_root_does_not_keep_phantom_consumer() {
    for keep_historical_alias in [false,true] {
        let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
        let ar=t.path().join("a");let br=t.path().join("b");let extra=t.path().join("extra");
        skill(&ar,"A");fs::create_dir(&br).unwrap();fs::create_dir(&extra).unwrap();
        let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");
        let first=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
        let root=scan_root_add(&db,extra.to_str().unwrap(),"Global",Some(&b.agent_uuid)).unwrap().remove(0);
        std::os::unix::fs::symlink(ar.join("demo"),br.join("alias")).unwrap();
        std::os::unix::fs::symlink(ar.join("demo"),extra.join("alias")).unwrap();
        scan(&db,&ops,vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);
        let hash=installations_list(&db).unwrap()[0].observed_hash.clone();
        scan_root_remove(&db,&root.root_uuid).unwrap();
        assert_eq!(installations_list(&db).unwrap().iter().find(|i|i.agent_uuid==b.agent_uuid).unwrap().availability,"available");
        fs::remove_file(br.join("alias")).unwrap();
        if !keep_historical_alias {fs::remove_file(extra.join("alias")).unwrap();}
        assert!(scan(&db,&ops,vec![b.agent_uuid.clone()]).observations.is_empty());
        let rows=installations_list(&db).unwrap();assert_eq!(rows.len(),1,"removed root must not keep B active");
        assert_eq!(rows[0].agent_uuid,a.agent_uuid);assert_eq!(rows[0].observed_hash,hash);assert_eq!(rows[0].presence,"present");
        assert_eq!(rows[0].ownership,if keep_historical_alias{"protected"}else{"adopted"});
        assert_eq!(agents_list(&db,false).unwrap().iter().find(|i|i.agent_uuid==b.agent_uuid).unwrap().installed_count,0);
        for query in ["","demo"] {
            assert_eq!(list_skills_filtered(&db,None,query,"all","name").unwrap()[0].installed_agents,vec!["A"]);
        }
        let profile=super::cloud_restore::build_current_device_profile(&db).unwrap();
        assert!(profile.records.iter().all(|r|r.agent_display_name!="B"));
        if !keep_historical_alias {assert_eq!(profile.records.len(),1);}
        if keep_historical_alias {
            let result=super::installer::uninstall_apply(&db,&ops,vec![super::installer::UninstallTargetInput{
                physical_key:rows[0].physical_key.clone(),confirm_unmanaged:false}]).unwrap();
            assert_eq!(result.skipped_count,1);assert!(extra.join("alias").exists());
        }
        let conn=db.conn.lock().unwrap();assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    }
}

#[test]
fn postreview_unknown_warning_survives_failure_and_partial_recovery() {
    use std::os::unix::fs::PermissionsExt;
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");let br=t.path().join("b");skill(&ar,"A");skill(&br,"B");
    let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");
    scan(&db,&ops,vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);
    db.set_meta("needs_rescan","1").unwrap();
    fs::set_permissions(&ar,fs::Permissions::from_mode(0)).unwrap();
    let bad=scan(&db,&ops,vec![a.agent_uuid.clone()]);
    fs::set_permissions(&ar,fs::Permissions::from_mode(0o700)).unwrap();assert!(!bad.errors.is_empty());
    scan(&db,&ops,vec![a.agent_uuid]);
    assert!(scan_cache_requires_rescan(&db).unwrap(),"partial recovery must not acknowledge the pre-existing unknown cause");
    let sb=scan(&db,&ops,vec![b.agent_uuid]);assert_eq!(adopt(&db,&ops,&sb,"import").ok_count,1);
    assert!(scan_cache_requires_rescan(&db).unwrap());
}

#[test]
fn followup_unreadable_child_keeps_failure_local_to_its_physical_target() {
    use std::os::unix::fs::PermissionsExt;
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");skill(&ar,"A");let a=agent(&db,&ar,"A");
    let first=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
    fs::set_permissions(ar.join("demo"),fs::Permissions::from_mode(0)).unwrap();
    scan(&db,&ops,vec![a.agent_uuid.clone()]);
    fs::set_permissions(ar.join("demo"),fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(installations_list(&db).unwrap()[0].presence,"unknown");
    assert!(scan_cache_requires_rescan(&db).unwrap());
    scan(&db,&ops,vec![a.agent_uuid]);assert_eq!(installations_list(&db).unwrap()[0].presence,"present");
    assert!(!scan_cache_requires_rescan(&db).unwrap());
}

#[test]
fn followup_cancelled_root_and_legacy_error_replay_remain_local() {
    use std::os::unix::fs::PermissionsExt;
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");let br=t.path().join("b");skill(&ar,"A");skill(&br,"B");
    let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");
    scan(&db,&ops,vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);
    let before=installations_list(&db).unwrap();
    let cancel=crate::core::ops::CancelHandle::new();cancel.cancel();
    let stopped=scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![a.agent_uuid.clone()]),include_projects:false,
        codex_config_override:Some(t.path().join("absent"))},Some(&cancel)).unwrap();
    assert!(stopped.cancelled);assert_eq!(serde_json::to_value(installations_list(&db).unwrap()).unwrap(),serde_json::to_value(before).unwrap());
    let sb=scan(&db,&ops,vec![b.agent_uuid.clone()]);assert!(scan_cache_requires_rescan(&db).unwrap());
    assert_eq!(adopt(&db,&ops,&sb,"import").ok_count,1);
    scan(&db,&ops,vec![a.agent_uuid.clone()]);assert!(!scan_cache_requires_rescan(&db).unwrap());
    fs::set_permissions(&ar,fs::Permissions::from_mode(0)).unwrap();
    let bad=scan(&db,&ops,vec![a.agent_uuid.clone()]);
    fs::set_permissions(&ar,fs::Permissions::from_mode(0o700)).unwrap();assert!(!bad.errors.is_empty());
    {
        let conn=db.conn.lock().unwrap();
        conn.execute("UPDATE scan_runs SET scope_json=json_remove(scope_json,'$.root_outcome') WHERE run_uuid=?1",[bad.run_uuid]).unwrap();
        conn.execute("DELETE FROM app_meta WHERE key=?1",[super::scan_cache::RESCAN_META]).unwrap();
        conn.execute("UPDATE app_meta SET value='0' WHERE key='needs_rescan'",[]).unwrap();
    }
    scan(&db,&ops,vec![b.agent_uuid]);assert!(scan_cache_requires_rescan(&db).unwrap(),"recover warning already lost by old versions");
    let state=super::scan_cache::current(&db.conn.lock().unwrap()).unwrap();
    assert_eq!(state.dirty_roots.len(),1);assert_eq!(state.dirty_roots.iter().next().unwrap().agent_uuid,a.agent_uuid);
    assert!(state.pending.is_empty());
    scan(&db,&ops,vec![a.agent_uuid]);assert!(!scan_cache_requires_rescan(&db).unwrap());
}

#[test]
fn followup_late_scan_cannot_replace_newer_registry_or_clear_error() {
    use super::{source_registry,source_policy::RootIdentity,scan_cache::{self,RootScanOutcome}};
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");skill(&ar,"A");let a=agent(&db,&ar,"A");
    let old=scan(&db,&ops,vec![a.agent_uuid.clone()]);let new=scan(&db,&ops,vec![a.agent_uuid.clone()]);
    let conn=db.conn.lock().unwrap();
    // Equal timestamps exercise the existing rowid tie-breaker, referenced by durable UUID.
    conn.execute("UPDATE scan_runs SET started_at='2026-01-01T00:00:00Z'",[]).unwrap();
    let root=RootIdentity::from(authorized_roots(&conn,Some(&[a.agent_uuid]),false).unwrap().first().unwrap());
    let bad=RootScanOutcome{run_uuid:new.run_uuid.clone(),requested:vec![root.clone()],successful:vec![],failed:vec![root.clone()],cancelled:false};
    conn.execute("UPDATE scan_runs SET scope_json=json_set(scope_json,'$.root_outcome',json(?1)) WHERE run_uuid=?2",
        rusqlite::params![serde_json::to_string(&bad).unwrap(),new.run_uuid]).unwrap();
    scan_cache::finish_scan(&conn,&bad).unwrap();
    let before:Vec<String>=conn.prepare("SELECT value FROM app_meta WHERE key GLOB 'source_entries_v1:*'").unwrap()
        .query_map([],|r|r.get(0)).unwrap().collect::<Result<_,_>>().unwrap();
    assert!(!source_registry::accepts(&conn,&root,&old.run_uuid).unwrap());
    source_registry::apply_scan(&conn,&old.run_uuid,&[root],&[],&[]).unwrap();
    let ignored=RootScanOutcome{run_uuid:old.run_uuid,requested:vec![],successful:vec![],failed:vec![],cancelled:false};
    conn.execute("UPDATE scan_runs SET scope_json=json_set(scope_json,'$.root_outcome',json(?1)) WHERE run_uuid=?2",
        rusqlite::params![serde_json::to_string(&ignored).unwrap(),ignored.run_uuid]).unwrap();
    scan_cache::finish_scan(&conn,&ignored).unwrap();
    let after:Vec<String>=conn.prepare("SELECT value FROM app_meta WHERE key GLOB 'source_entries_v1:*'").unwrap()
        .query_map([],|r|r.get(0)).unwrap().collect::<Result<_,_>>().unwrap();
    assert_eq!(before,after);assert_eq!(scan_cache::current(&conn).unwrap().dirty_roots.len(),1);
}

#[test]
fn followup_scan_reconciliation_failure_rolls_back_linked_data() {
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");let br=t.path().join("b");skill(&ar,"A");fs::create_dir(&br).unwrap();
    let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");
    let first=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
    std::os::unix::fs::symlink(ar.join("demo"),br.join("alias")).unwrap();
    let extra=t.path().join("extra");fs::create_dir(&extra).unwrap();
    let historical=scan_root_add(&db,extra.to_str().unwrap(),"Global",Some(&b.agent_uuid)).unwrap().remove(0);
    std::os::unix::fs::symlink(ar.join("demo"),extra.join("alias")).unwrap();
    scan(&db,&ops,vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);
    scan_root_remove(&db,&historical.root_uuid).unwrap();fs::remove_file(extra.join("alias")).unwrap();
    let snapshot=|| {
        let conn=db.conn.lock().unwrap();
        ["SELECT json_group_array(json_array(physical_key,ownership,presence,observed_hash,verified_at)) FROM (SELECT * FROM physical_installations ORDER BY physical_key)",
         "SELECT json_group_array(json_array(physical_key,agent_uuid,scope,project_uuid,availability)) FROM (SELECT * FROM agent_consumers ORDER BY physical_key,agent_uuid)",
         "SELECT json_group_array(json_array(key,value)) FROM (SELECT * FROM app_meta ORDER BY key)",
         "SELECT CAST(COUNT(*) AS TEXT) FROM observations"]
        .into_iter().map(|sql|conn.query_row(sql,[],|r|r.get::<_,String>(0)).unwrap()).collect::<Vec<_>>()
    };
    let before=snapshot();fs::remove_file(br.join("alias")).unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER reject_consumer_delete BEFORE DELETE ON agent_consumers BEGIN SELECT RAISE(ABORT,'injected reconcile failure'); END;").unwrap();
    assert!(scan_start(&db,&ops,ScanStartOptions{agent_uuids:Some(vec![a.agent_uuid,b.agent_uuid.clone()]),include_projects:false,
        codex_config_override:Some(t.path().join("absent"))},None).is_err());
    assert_eq!(snapshot(),before);
    db.conn.lock().unwrap().execute_batch("DROP TRIGGER reject_consumer_delete;").unwrap();
    scan(&db,&ops,vec![b.agent_uuid]);assert_eq!(installations_list(&db).unwrap().len(),1);
}

#[test]
fn followup_retargeted_alias_blocks_update_and_uninstall_of_new_target() {
    use super::installer::*;
    for action in ["update", "uninstall"] {
        let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let ar = t.path().join("a"); let br = t.path().join("b"); let cr = t.path().join("c");
        skill(&ar, "A"); skill(&cr, "C"); fs::create_dir(&br).unwrap();
        let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B"); let c = agent(&db, &cr, "C");
        let sa = scan(&db, &ops, vec![a.agent_uuid.clone()]); assert_eq!(adopt(&db, &ops, &sa, "import").ok_count, 1);
        let sc = scan(&db, &ops, vec![c.agent_uuid.clone()]); assert_eq!(adopt(&db, &ops, &sc, "keep_separate").ok_count, 1);
        let link = br.join("alias"); std::os::unix::fs::symlink(ar.join("demo"), &link).unwrap();
        scan(&db, &ops, vec![a.agent_uuid, b.agent_uuid, c.agent_uuid.clone()]);
        let original = installations_list(&db).unwrap().into_iter().find(|i| i.agent_uuid == c.agent_uuid).unwrap();
        fs::remove_file(&link).unwrap(); std::os::unix::fs::symlink(cr.join("demo"), &link).unwrap();
        let bytes = fs::read(cr.join("demo/SKILL.md")).unwrap();
        let summary = if action == "update" {
            update_conflict_apply(&db, &ops, UpdateConflictApplyRequest { targets: vec![UpdateConflictTargetInput {
                physical_key: original.physical_key.clone(), skill_uuid: original.owner_skill_uuid.clone().unwrap(), confirm_unmanaged_overwrite: false,
            }] }).unwrap()
        } else { uninstall_apply(&db, &ops, vec![UninstallTargetInput { physical_key: original.physical_key.clone(), confirm_unmanaged: false }]).unwrap() };
        assert_eq!(summary.ok_count, 0, "{action} must respect the current alias target");
        assert_eq!(summary.skipped_count, 1);
        assert!(summary.rows[0].reason.contains(link.to_str().unwrap()));
        assert_eq!(fs::read(cr.join("demo/SKILL.md")).unwrap(), bytes);
        assert_eq!(link.canonicalize().unwrap(), cr.join("demo").canonicalize().unwrap());
        assert_eq!(installations_list(&db).unwrap().into_iter().find(|i| i.agent_uuid == c.agent_uuid).unwrap().physical_key, original.physical_key);
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM local_backups", [], |r| r.get::<_,usize>(0)).unwrap(), 0);
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM op_journal", [], |r| r.get::<_,usize>(0)).unwrap(), 0);
    }
}

#[test]
fn followup_removed_alias_reconciles_consumers_without_poisoning_direct_target() {
    for full in [false, true] {
        let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap(); let ops = OperationManager::new();
        let ar = t.path().join("a"); let br = t.path().join("b"); skill(&ar, "A"); fs::create_dir(&br).unwrap();
        let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
        let sa = scan(&db, &ops, vec![a.agent_uuid.clone()]); adopt(&db, &ops, &sa, "import");
        let link = br.join("alias"); std::os::unix::fs::symlink(ar.join("demo"), &link).unwrap();
        scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
        fs::remove_file(&link).unwrap();
        scan(&db, &ops, if full { vec![a.agent_uuid.clone(), b.agent_uuid.clone()] } else { vec![b.agent_uuid.clone()] });
        let rows = installations_list(&db).unwrap();
        assert_eq!(rows.len(), 1, "alias consumer must retire, full={full}");
        assert_eq!(rows[0].agent_uuid, a.agent_uuid); assert_eq!(rows[0].presence, "present");
        assert_eq!(rows[0].ownership, "adopted"); assert_eq!(rows[0].status, "ok");
        let profile = super::cloud_restore::build_current_device_profile(&db).unwrap();
        assert_eq!(profile.records.len(), 1); assert_eq!(profile.records[0].agent_display_name, "A");
        let library = fetch_skills_by_state(&db, "active").unwrap();
        assert_eq!(library[0].installed_agents, vec!["A"]);
    }
}

#[test]
fn followup_failed_root_warning_survives_other_agent_scan() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap(); let ops = OperationManager::new();
    let ar = t.path().join("a"); let br = t.path().join("b"); skill(&ar, "A"); skill(&br, "B");
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    fs::set_permissions(&ar, fs::Permissions::from_mode(0)).unwrap();
    let failed = scan(&db, &ops, vec![a.agent_uuid.clone()]); assert_eq!(failed.errors.len(), 1);
    assert!(scan_cache_requires_rescan(&db).unwrap());
    let sb = scan(&db, &ops, vec![b.agent_uuid]); let still_unreadable = fs::read_dir(&ar).is_err();
    let warning = scan_cache_requires_rescan(&db).unwrap();
    fs::set_permissions(&ar, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(still_unreadable); assert!(warning, "B must not acknowledge A's read failure");
    assert_eq!(adopt(&db, &ops, &sb, "import").ok_count, 1);
    scan(&db, &ops, vec![a.agent_uuid]); assert!(!scan_cache_requires_rescan(&db).unwrap());
}

#[test]
fn followup_registry_survives_uninstalling_old_target_and_deleting_alias_agent() {
    use super::installer::*;
    let t=tempdir().unwrap(); let db=Database::open(&t.path().join("lib")).unwrap(); let ops=OperationManager::new();
    let ar=t.path().join("a"); let br=t.path().join("b"); let cr=t.path().join("c");
    skill(&ar,"A");skill(&cr,"C");fs::create_dir(&br).unwrap();
    let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");let c=agent(&db,&cr,"C");
    let sa=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&sa,"import");
    let sc=scan(&db,&ops,vec![c.agent_uuid.clone()]);adopt(&db,&ops,&sc,"keep_separate");
    let link=br.join("alias"); std::os::unix::fs::symlink(ar.join("demo"),&link).unwrap();
    scan(&db,&ops,vec![a.agent_uuid.clone(),b.agent_uuid.clone(),c.agent_uuid.clone()]);
    fs::remove_file(&link).unwrap();std::os::unix::fs::symlink(cr.join("demo"),&link).unwrap();
    scan(&db,&ops,vec![a.agent_uuid.clone()]);
    let rows=installations_list(&db).unwrap();let ka=rows.iter().find(|i|i.agent_uuid==a.agent_uuid).unwrap().physical_key.clone();
    let kc=rows.iter().find(|i|i.agent_uuid==c.agent_uuid).unwrap().physical_key.clone();
    assert_eq!(uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:ka,confirm_unmanaged:false}]).unwrap().ok_count,1);
    agent_delete(&db,&ops,&b.agent_uuid).unwrap();
    assert_eq!(uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:kc.clone(),confirm_unmanaged:false}]).unwrap().skipped_count,1);
    assert!(link.exists());fs::remove_file(&link).unwrap();
    assert_eq!(uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:kc,confirm_unmanaged:false}]).unwrap().ok_count,1);
    assert_eq!(fetch_skills_by_state(&db,"active").unwrap().len(),2);
    assert!(!db.conn.lock().unwrap().prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn followup_multiple_bindings_and_removed_root_keep_correct_consumer_state() {
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");let br=t.path().join("b");let extra=t.path().join("extra");skill(&ar,"A");fs::create_dir(&br).unwrap();fs::create_dir(&extra).unwrap();
    let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");let first=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
    let root=scan_root_add(&db,extra.to_str().unwrap(),"Global",Some(&b.agent_uuid)).unwrap().remove(0);
    std::os::unix::fs::symlink(ar.join("demo"),br.join("alias")).unwrap();std::os::unix::fs::symlink(ar.join("demo"),extra.join("alias")).unwrap();
    scan(&db,&ops,vec![a.agent_uuid.clone(),b.agent_uuid.clone()]);
    fs::remove_file(br.join("alias")).unwrap();scan(&db,&ops,vec![b.agent_uuid.clone()]);
    let rows=installations_list(&db).unwrap();assert_eq!(rows.len(),2);assert!(rows.iter().all(|i|i.ownership=="protected"));
    let before_hash=rows[0].observed_hash.clone();assert!(before_hash.is_some());
    scan_root_remove(&db,&root.root_uuid).unwrap();
    let rows=installations_list(&db).unwrap();let ib=rows.iter().find(|i|i.agent_uuid==b.agent_uuid).unwrap();
    assert_eq!(ib.availability,"unknown");assert_eq!(ib.status,"conflict");
    assert_eq!(fetch_skills_by_state(&db,"active").unwrap()[0].installed_agents,vec!["A"]);
    fs::remove_file(extra.join("alias")).unwrap();scan(&db,&ops,vec![a.agent_uuid.clone()]);
    let ia=installations_list(&db).unwrap().into_iter().find(|i|i.agent_uuid==a.agent_uuid).unwrap();
    assert_eq!(ia.ownership,"adopted");assert_eq!(ia.observed_hash,before_hash);assert_eq!(ia.status,"ok");
    let profile=super::cloud_restore::build_current_device_profile(&db).unwrap();
    assert_eq!(profile.records.len(),1);assert_eq!(profile.records[0].agent_display_name,"A");
    assert_eq!(agents_list(&db,false).unwrap().iter().find(|row|row.agent_uuid==b.agent_uuid).unwrap().installed_count,0);
    let search=list_skills_filtered(&db,None,"demo","all","name").unwrap();
    assert_eq!(search.len(),1);assert_eq!(search[0].installed_agents,vec!["A"]);assert_eq!(search[0].status,"conflict");
    // Other existing availability states remain installed and eligible for the profile.
    for availability in ["disabled","shadowed"] {
        db.conn.lock().unwrap().execute("UPDATE agent_consumers SET availability=?1 WHERE agent_uuid=?2",rusqlite::params![availability,a.agent_uuid]).unwrap();
        assert_eq!(fetch_skills_by_state(&db,"active").unwrap()[0].installed_agents,vec!["A"]);
        assert_eq!(super::cloud_restore::build_current_device_profile(&db).unwrap().records.len(),1);
    }
}

#[test]
fn followup_missing_direct_install_retains_reinstall_relationships() {
    use super::installer::*;
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let root=t.path().join("a");skill(&root,"A");let a=agent(&db,&root,"A");
    let first=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&first,"import");
    let owner=fetch_skills_by_state(&db,"active").unwrap().remove(0);
    fs::remove_dir_all(root.join("demo")).unwrap();scan(&db,&ops,vec![a.agent_uuid.clone()]);
    let missing=installations_list(&db).unwrap();assert_eq!(missing.len(),1);assert_eq!(missing[0].presence,"missing");
    let result=install_apply(&db,&ops,InstallApplyRequest{skill_uuids:vec![owner.skill_uuid.clone()],targets:vec![InstallTargetSpec{
        agent_uuid:a.agent_uuid.clone(),scope:"Global".into(),project_path:None}],plan_id:None},None).unwrap();
    assert_eq!(result.ok_count,1);assert!(root.join("demo/SKILL.md").exists());
    let restored=installations_list(&db).unwrap();assert_eq!(restored.len(),1);assert_eq!(restored[0].owner_skill_uuid,Some(owner.skill_uuid));
}

#[test]
fn followup_corrupt_registry_is_local_and_explicit_rescan_recovers() {
    use super::installer::*;
    let t=tempdir().unwrap();let db=Database::open(&t.path().join("lib")).unwrap();let ops=OperationManager::new();
    let ar=t.path().join("a");let br=t.path().join("b");skill(&ar,"A");skill(&br,"B");
    let a=agent(&db,&ar,"A");let b=agent(&db,&br,"B");
    let sa=scan(&db,&ops,vec![a.agent_uuid.clone()]);adopt(&db,&ops,&sa,"import");
    let sb=scan(&db,&ops,vec![b.agent_uuid.clone()]);adopt(&db,&ops,&sb,"keep_separate");
    let rows=installations_list(&db).unwrap();let ka=rows.iter().find(|i|i.agent_uuid==a.agent_uuid).unwrap().physical_key.clone();
    let kb=rows.iter().find(|i|i.agent_uuid==b.agent_uuid).unwrap().physical_key.clone();
    {
        let conn=db.conn.lock().unwrap();let mut stmt=conn.prepare("SELECT key,value FROM app_meta WHERE key GLOB 'source_entries_v1:*'").unwrap();
        let key=stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).unwrap().map(Result::unwrap)
            .find(|(_,v)|serde_json::from_str::<serde_json::Value>(v).unwrap()["root"]["agent_uuid"]==a.agent_uuid).unwrap().0;
        conn.execute("UPDATE app_meta SET value='{bad}' WHERE key=?1",[key]).unwrap();
    }
    let result=uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:ka.clone(),confirm_unmanaged:false},UninstallTargetInput{physical_key:kb,confirm_unmanaged:false}]).unwrap();
    assert_eq!(result.skipped_count,1);assert_eq!(result.ok_count,1);assert!(ar.join("demo").exists());assert!(!br.join("demo").exists());
    scan(&db,&ops,vec![a.agent_uuid]);
    assert_eq!(uninstall_apply(&db,&ops,vec![UninstallTargetInput{physical_key:ka,confirm_unmanaged:false}]).unwrap().ok_count,1);
}

#[test]
fn review_fix_partial_scan_retains_alias_protection_and_grant() {
    use super::installer::{uninstall_apply, UninstallTargetInput};
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let a_root = t.path().join("a");
    skill(&a_root, "original");
    let a = agent(&db, &a_root, "A");
    let first = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(adopt(&db, &ops, &first, "import").ok_count, 1);
    let b_root = t.path().join("b");
    fs::create_dir(&b_root).unwrap();
    std::os::unix::fs::symlink(a_root.join("demo"), b_root.join("alias")).unwrap();
    let b = agent(&db, &b_root, "B");
    scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    let installations = installations_list(&db).unwrap();
    assert!(installations.iter().all(|i| i.ownership == "protected"));
    let key = installations[0].physical_key.clone();
    let result = uninstall_apply(&db, &ops, vec![UninstallTargetInput {
        physical_key: key.clone(), confirm_unmanaged: true,
    }]).unwrap();
    assert_eq!(result.ok_count, 0);
    assert!(a_root.join("demo/SKILL.md").exists());
    assert!(b_root.join("alias").is_symlink());
    fs::remove_file(b_root.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid, b.agent_uuid]);
    assert!(installations_list(&db).unwrap().iter().all(|i| i.ownership == "adopted"));
    let result = uninstall_apply(&db, &ops, vec![UninstallTargetInput {
        physical_key: key, confirm_unmanaged: false,
    }]).unwrap();
    assert_eq!(result.ok_count, 1);
    assert!(!a_root.join("demo").exists());
}

#[test]
fn review_fix_effective_read_permission_for_v1_and_v2_cache() {
    use std::os::unix::fs::PermissionsExt;
    for version in [1, 2] {
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("agent");
        skill(&root, "CACHED_SECRET");
        let a = agent(&db, &root, "A");
        scan(&db, &ops, vec![a.agent_uuid.clone()]);
        db.conn.lock().unwrap().execute(
            "UPDATE scan_runs SET scope_json=json_set(scope_json,'$.source_bindings_version',?1)",
            [version],
        ).unwrap();
        let path = root.join("demo/SKILL.md");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o044)).unwrap();
        assert_eq!(fs::File::open(&path).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        let cached = scan_last_result(&db).unwrap().unwrap();
        assert!(cached.observations.iter().all(|o| !o.content_readable && o.skill_md.is_empty()
            && o.description.is_empty() && o.files.is_empty() && o.content_hash.is_none()));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(root.join("demo"), fs::Permissions::from_mode(0o400)).unwrap();
        assert!(fs::File::open(&path).is_err());
        assert!(scan_last_result(&db).unwrap().unwrap().observations.iter().all(|o| !o.content_readable && o.skill_md.is_empty()));
        fs::set_permissions(root.join("demo"), fs::Permissions::from_mode(0o700)).unwrap();
        let fresh = scan(&db, &ops, vec![a.agent_uuid]);
        assert!(fresh.observations[0].content_readable);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn review_fix_acl_denial_and_swapped_skill_md_hide_cached_content() {
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let root = t.path().join("agent");
    skill(&root, "CACHED_SECRET"); let a = agent(&db, &root, "A");
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    let path = root.join("demo/SKILL.md");
    assert!(std::process::Command::new("chmod").arg("+a").arg("everyone deny read").arg(&path).status().unwrap().success());
    assert_eq!(fs::File::open(&path).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
    assert!(scan_last_result(&db).unwrap().unwrap().observations.iter().all(|o| !o.content_readable && o.skill_md.is_empty()));
    assert!(std::process::Command::new("chmod").arg("-N").arg(&path).status().unwrap().success());
    assert!(scan_last_result(&db).unwrap().unwrap().observations[0].content_readable);
    let external = t.path().join("external.md"); fs::write(&external, "DO_NOT_FOLLOW").unwrap();
    fs::remove_file(&path).unwrap(); std::os::unix::fs::symlink(&external, &path).unwrap();
    let cached = scan_last_result(&db).unwrap().unwrap();
    assert!(cached.observations.iter().all(|o| !o.content_readable && o.skill_md.is_empty() && o.content_hash.is_none()));
    assert_eq!(fs::read_to_string(&external).unwrap(), "DO_NOT_FOLLOW");
    let fresh = scan(&db, &ops, vec![a.agent_uuid]);
    assert!(fresh.observations.iter().all(|o| !o.content_readable && o.skill_md.is_empty()));
}

#[test]
fn review_fix_invalidated_latest_never_falls_back() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    skill(&root, "body");
    let a = agent(&db, &root, "A");
    let old = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    let latest = scan(&db, &ops, vec![a.agent_uuid]);
    db.conn.lock().unwrap().execute(
        "UPDATE scan_runs SET status='invalidated',counts_json='{}' WHERE run_uuid=?1",
        [&latest.run_uuid],
    ).unwrap();
    db.set_meta("needs_rescan", "1").unwrap();
    assert!(scan_last_result(&db).unwrap().is_none(), "must not return {}", old.run_uuid);
    assert!(scan_adopt(&db, &ops, ScanAdoptRequest {
        run_uuid: old.run_uuid, group_uuid: None,
        items: vec![ScanAdoptItemInput { candidate_id: old.observations[0].candidate_id.clone(),
            action: "import".into(), allow_sensitive: false }],
    }).is_err());
}

#[test]
fn review_fix_scoped_rescan_preserves_independent_import_and_watcher_warning() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let ar = t.path().join("a"); let br = t.path().join("b");
    skill(&ar, "body A"); skill(&br, "body B");
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    let bad = scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    {
        let mut conn = db.conn.lock().unwrap(); let tx = conn.transaction().unwrap();
        tx.execute("UPDATE scan_runs SET status='invalidated',counts_json='{}' WHERE run_uuid=?1", [&bad.run_uuid]).unwrap();
        remember_cache_invalidations(&tx).unwrap(); tx.commit().unwrap();
    }
    assert!(scan_cache_requires_rescan(&db).unwrap());
    assert!(scan_last_result(&db).unwrap().is_none());
    let cancel = crate::core::ops::CancelHandle::new(); cancel.cancel();
    let cancelled = scan_start(&db, &ops, ScanStartOptions {
        agent_uuids: Some(vec![a.agent_uuid.clone(), b.agent_uuid.clone()]), include_projects: false,
        codex_config_override: Some(db.root_path().join("no-codex-config")),
    }, Some(&cancel)).unwrap();
    assert!(cancelled.cancelled);
    assert!(scan_cache_requires_rescan(&db).unwrap());
    fs::set_permissions(&ar, fs::Permissions::from_mode(0)).unwrap();
    let partial = scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    fs::set_permissions(&ar, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(partial.errors.len(), 1);
    assert!(scan_cache_requires_rescan(&db).unwrap());
    let cached_b = scan_last_result(&db).unwrap().unwrap();
    assert_eq!(cached_b.observations.len(), 1);
    assert!(cached_b.observations[0].skill_md.contains("body B"));
    assert_eq!(adopt(&db, &ops, &cached_b, "import").ok_count, 1);
    let fresh_a = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert!(!scan_cache_requires_rescan(&db).unwrap(), "all affected roots were verified separately");
    assert_eq!(adopt(&db, &ops, &fresh_a, "keep_separate").ok_count, 1);
    db.set_meta(super::scan_cache::WATCHER_META, "1").unwrap();
    db.set_meta("needs_rescan", "1").unwrap();
    let fresh_b = scan(&db, &ops, vec![b.agent_uuid]);
    assert!(scan_cache_requires_rescan(&db).unwrap());
    assert_eq!(adopt(&db, &ops, &fresh_b, "import").ok_count, 1);
    let conn = db.conn.lock().unwrap();
    assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    assert_eq!(conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_,String>(0)).unwrap(), "ok");
}

#[test]
fn review_fix_alias_agent_deletion_update_and_policy_migration() {
    use super::installer::{update_conflict_apply, UpdateConflictApplyRequest, UpdateConflictTargetInput};
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let ar = t.path().join("a"); let br = t.path().join("b");
    skill(&ar, "body A"); fs::create_dir(&br).unwrap();
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    let first = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(adopt(&db, &ops, &first, "import").ok_count, 1);
    let owner = fetch_skills_by_state(&db, "active").unwrap().remove(0);
    std::os::unix::fs::symlink(ar.join("demo"), br.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    let key = installations_list(&db).unwrap()[0].physical_key.clone();
    assert!(agent_delete(&db, &ops, &a.agent_uuid).is_err());
    let blocked = update_conflict_apply(&db, &ops, UpdateConflictApplyRequest { targets: vec![UpdateConflictTargetInput {
        physical_key: key.clone(), skill_uuid: owner.skill_uuid.clone(), confirm_unmanaged_overwrite: true,
    }] }).unwrap();
    assert_eq!(blocked.skipped_count, 1);
    assert_eq!(db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM local_backups", [], |r| r.get::<_,usize>(0)).unwrap(), 0);
    agent_delete(&db, &ops, &b.agent_uuid).unwrap();
    assert!(br.join("alias").is_symlink());
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "protected");
    fs::remove_file(br.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "adopted");
    let updated = update_conflict_apply(&db, &ops, UpdateConflictApplyRequest { targets: vec![UpdateConflictTargetInput {
        physical_key: key.clone(), skill_uuid: owner.skill_uuid.clone(), confirm_unmanaged_overwrite: false,
    }] }).unwrap();
    assert_eq!(updated.ok_count, 1);
    let current = installations_list(&db).unwrap().remove(0);
    assert_ne!(current.physical_key, key);
    assert_eq!(current.owner_skill_uuid.as_deref(), Some(owner.skill_uuid.as_str()));
    scan(&db, &ops, vec![a.agent_uuid]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "managed");
    let conn = db.conn.lock().unwrap();
    assert!(!conn.prepare("SELECT 1 FROM app_meta WHERE key=?1").unwrap()
        .exists([format!("{INSTALLATION_POLICY_META_PREFIX}{key}")]).unwrap());
    assert!(conn.prepare("SELECT 1 FROM app_meta WHERE key=?1").unwrap()
        .exists([format!("{INSTALLATION_POLICY_META_PREFIX}{}", current.physical_key)]).unwrap());
    assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn review_fix_corrupt_policy_blocks_only_its_installation() {
    use super::installer::{uninstall_apply, UninstallTargetInput};
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let ar = t.path().join("a"); let br = t.path().join("b");
    skill(&ar, "A"); skill(&br, "B");
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    let sa = scan(&db, &ops, vec![a.agent_uuid]); assert_eq!(adopt(&db, &ops, &sa, "import").ok_count, 1);
    let sb = scan(&db, &ops, vec![b.agent_uuid]); assert_eq!(adopt(&db, &ops, &sb, "keep_separate").ok_count, 1);
    let installations = installations_list(&db).unwrap();
    let ia = installations.iter().find(|i| i.agent_name == "A").unwrap();
    let ib = installations.iter().find(|i| i.agent_name == "B").unwrap();
    db.conn.lock().unwrap().execute("UPDATE app_meta SET value='{bad}' WHERE key=?1", [format!("{INSTALLATION_POLICY_META_PREFIX}{}",ia.physical_key)]).unwrap();
    let result = uninstall_apply(&db, &ops, vec![
        UninstallTargetInput { physical_key: ia.physical_key.clone(), confirm_unmanaged: true },
        UninstallTargetInput { physical_key: ib.physical_key.clone(), confirm_unmanaged: false },
    ]).unwrap();
    assert_eq!(result.ok_count, 1); assert_eq!(result.skipped_count, 1);
    assert!(ar.join("demo/SKILL.md").exists()); assert!(!br.join("demo").exists());
    let conn = db.conn.lock().unwrap();
    assert!(!installation_metadata_can_be_pruned(&conn, &ia.physical_key).unwrap());
    assert!(!conn.prepare("SELECT 1 FROM app_meta WHERE key=?1").unwrap()
        .exists([format!("{INSTALLATION_POLICY_META_PREFIX}{}",ib.physical_key)]).unwrap());
}

#[test]
fn review_fix_legacy_lost_grant_is_not_inferred_from_owner() {
    use super::installer::{uninstall_apply, UninstallTargetInput};
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let ar = t.path().join("a"); let br = t.path().join("b");
    skill(&ar, "A"); fs::create_dir(&br).unwrap();
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    let first = scan(&db, &ops, vec![a.agent_uuid.clone()]); adopt(&db, &ops, &first, "import");
    std::os::unix::fs::symlink(ar.join("demo"), br.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    let key = installations_list(&db).unwrap()[0].physical_key.clone();
    db.conn.lock().unwrap().execute("DELETE FROM app_meta WHERE key=?1", [format!("{INSTALLATION_POLICY_META_PREFIX}{key}")]).unwrap();
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "protected");
    fs::remove_file(br.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid, b.agent_uuid]);
    let installation = installations_list(&db).unwrap().remove(0);
    assert_eq!(installation.ownership, "unmanaged");
    assert!(installation.owner_skill_uuid.is_some());
    assert!(uninstall_apply(&db, &ops, vec![UninstallTargetInput { physical_key: key.clone(), confirm_unmanaged: false }]).is_err());
    assert!(ar.join("demo").exists());
    assert_eq!(uninstall_apply(&db, &ops, vec![UninstallTargetInput { physical_key: key, confirm_unmanaged: true }]).unwrap().ok_count, 1);
}

#[test]
fn review_fix_legacy_missing_bindings_keep_consumer_source_context() {
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let ar = t.path().join("a"); let br = t.path().join("b");
    skill(&ar, "A"); fs::create_dir(&br).unwrap();
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    let first = scan(&db, &ops, vec![a.agent_uuid.clone()]); adopt(&db, &ops, &first, "import");
    std::os::unix::fs::symlink(ar.join("demo"), br.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    let key = installations_list(&db).unwrap()[0].physical_key.clone();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute("DELETE FROM app_meta WHERE key=?1", [format!("{INSTALLATION_POLICY_META_PREFIX}{key}")]).unwrap();
        conn.execute("UPDATE observations SET source_json=NULL WHERE physical_key=?1", [&key]).unwrap();
    }
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "protected");
    agent_delete(&db, &ops, &b.agent_uuid).unwrap();
    scan(&db, &ops, vec![a.agent_uuid.clone()]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "protected");
    fs::remove_file(br.join("alias")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid]);
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "unmanaged");
}

#[test]
fn review_fix_v1_source_history_can_be_rescanned_and_preserves_grant() {
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let root = t.path().join("agent"); skill(&root, "A");
    let a = agent(&db, &root, "A"); let first = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    adopt(&db, &ops, &first, "import");
    let original = installations_list(&db).unwrap().remove(0);
    {
        let conn = db.conn.lock().unwrap();
        conn.execute("DELETE FROM app_meta WHERE key=?1", [format!("{INSTALLATION_POLICY_META_PREFIX}{}",original.physical_key)]).unwrap();
        let raw: String = conn.query_row("SELECT source_json FROM observations WHERE scan_run_uuid=?1", [&first.run_uuid], |r|r.get(0)).unwrap();
        let mut sources: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
        for source in &mut sources {
            for field in ["entry_path","target_path","is_symlink"] { source.as_object_mut().unwrap().remove(field); }
        }
        conn.execute("UPDATE observations SET source_json=?1 WHERE scan_run_uuid=?2",rusqlite::params![serde_json::to_string(&sources).unwrap(),first.run_uuid]).unwrap();
    }
    for _ in 0..2 { scan(&db, &ops, vec![a.agent_uuid.clone()]); }
    assert_eq!(installations_list(&db).unwrap()[0].ownership, "adopted");
    assert_eq!(installations_list(&db).unwrap()[0].owner_skill_uuid, original.owner_skill_uuid);
    assert!(!scan_cache_requires_rescan(&db).unwrap());
}

#[test]
fn review_fix_historical_invalidation_and_empty_roots_have_precise_scope() {
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let ar = t.path().join("a"); let br = t.path().join("empty");
    skill(&ar, "A"); fs::create_dir(&br).unwrap();
    let a = agent(&db, &ar, "A"); let b = agent(&db, &br, "B");
    let old = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    let fresh = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    {
        let conn = db.conn.lock().unwrap();
        conn.execute("UPDATE scan_runs SET status='invalidated' WHERE run_uuid=?1", [&old.run_uuid]).unwrap();
        remember_cache_invalidations(&conn).unwrap();
    }
    assert_eq!(scan_last_result(&db).unwrap().unwrap().run_uuid, fresh.run_uuid);
    assert!(!scan_cache_requires_rescan(&db).unwrap());
    let bad = scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    {
        let conn = db.conn.lock().unwrap();
        conn.execute("UPDATE scan_runs SET status='invalidated',counts_json='{}' WHERE run_uuid=?1", [&bad.run_uuid]).unwrap();
        remember_cache_invalidations(&conn).unwrap();
    }
    scan(&db, &ops, vec![a.agent_uuid]);
    assert!(scan_cache_requires_rescan(&db).unwrap(), "an empty but unverified root still matters");
    let empty = scan(&db, &ops, vec![b.agent_uuid]); assert!(empty.observations.is_empty());
    assert!(!scan_cache_requires_rescan(&db).unwrap());
}

#[test]
fn review_fix_policy_write_failure_rolls_back_swap_and_relationships() {
    use super::installer::{update_conflict_apply, UpdateConflictApplyRequest, UpdateConflictTargetInput};
    let t = tempdir().unwrap(); let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new(); let root = t.path().join("agent"); skill(&root, "A");
    let a = agent(&db, &root, "A"); let first = scan(&db, &ops, vec![a.agent_uuid]);
    adopt(&db, &ops, &first, "import");
    let owner = fetch_skills_by_state(&db, "active").unwrap().remove(0);
    let original = installations_list(&db).unwrap().remove(0);
    let bytes = fs::read(root.join("demo/SKILL.md")).unwrap();
    let before = db.get_meta(&format!("{INSTALLATION_POLICY_META_PREFIX}{}",original.physical_key)).unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER qa_policy_failure BEFORE INSERT ON app_meta
        WHEN NEW.key GLOB 'installation_policy_v1:*' BEGIN SELECT RAISE(ABORT,'qa policy failure'); END;").unwrap();
    assert!(update_conflict_apply(&db, &ops, UpdateConflictApplyRequest { targets: vec![UpdateConflictTargetInput {
        physical_key: original.physical_key.clone(), skill_uuid: owner.skill_uuid.clone(), confirm_unmanaged_overwrite: false,
    }] }).is_err());
    assert_eq!(fs::read(root.join("demo/SKILL.md")).unwrap(), bytes);
    let after = installations_list(&db).unwrap().remove(0);
    assert_eq!(after.physical_key, original.physical_key);
    assert_eq!(after.owner_skill_uuid, original.owner_skill_uuid);
    assert_eq!(after.ownership, original.ownership);
    assert_eq!(db.get_meta(&format!("{INSTALLATION_POLICY_META_PREFIX}{}",original.physical_key)).unwrap(), before);
    assert!(!db.conn.lock().unwrap().prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn completion_stale_trash_and_purge_cannot_be_adopted() {
    for action in ["import", "replace"] {
        for purge in [false, true] {
            let t = tempdir().unwrap();
            let db = Database::open(&t.path().join("lib")).unwrap();
            let ops = OperationManager::new();
            let root = t.path().join("agent");
            skill(&root, "body");
            let a = agent(&db, &root, "QA");
            let first = scan(&db, &ops, vec![a.agent_uuid.clone()]);
            assert_eq!(adopt(&db, &ops, &first, "import").ok_count, 1);
            let sk = fetch_skills_by_state(&db, "active").unwrap().remove(0);
            let matched = scan(&db, &ops, vec![a.agent_uuid]);
            delete_skills_to_trash(&db, &[sk.skill_uuid.clone()]).unwrap();
            if purge {
                purge_from_trash(&db, &sk.skill_uuid).unwrap();
            }
            let result = adopt(&db, &ops, &matched, action);
            assert_eq!(result.ok_count, 0, "{action} purge={purge}");
            assert_eq!(result.error_count, 1);
            let conn = db.conn.lock().unwrap();
            assert_eq!(
                conn.query_row("SELECT COUNT(*) FROM skills_fts", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
            assert!(!conn
                .prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap());
        }
    }
}

#[test]
fn completion_long_draft_roundtrip() {
    use super::transfer::{create_local_backup, migrate_storage_with, restore_local_backup};
    for name in ["x".repeat(250), "e\u{301}".repeat(256), "🙂".repeat(256)] {
        let t = tempdir().unwrap();
        let db = Database::open(&t.path().join("lib")).unwrap();
        let ops = OperationManager::new();
        let root = t.path().join("agent");
        skill(&root, "body");
        let a = agent(&db, &root, "QA");
        let s = scan(&db, &ops, vec![a.agent_uuid]);
        adopt(&db, &ops, &s, "import");
        let original = fetch_skills_by_state(&db, "active").unwrap().remove(0);
        let original =
            update_skill_metadata(&db, &original.skill_uuid, &name, "", UNGROUPED_UUID, None)
                .unwrap();
        let saved = editor_commit(
            &db,
            &original.skill_uuid,
            &original.skill_md,
            &original.package_hash,
            true,
        )
        .unwrap();
        let EditorCommitResult::Saved { skill: saved } = saved else {
            panic!("not saved")
        };
        assert!(saved.display_name.chars().count() <= 256);
        assert!(saved.display_name.ends_with(" (bản nháp)"));
        assert_eq!(
            get_skill_by_uuid(&db, &original.skill_uuid)
                .unwrap()
                .display_name,
            original.display_name
        );
        let (zip, _) =
            create_local_backup(&db, t.path().join("exports").to_str().unwrap(), "manual").unwrap();
        let restored = Database::open(&t.path().join("restored")).unwrap();
        restore_local_backup(&restored, zip.to_str().unwrap(), "merge").unwrap();
        assert_eq!(
            get_skill_by_uuid(&restored, &saved.skill_uuid)
                .unwrap()
                .package_hash,
            saved.package_hash
        );
        migrate_storage_with(
            &restored,
            t.path().join("moved").to_str().unwrap(),
            || Ok(()),
            || Ok(()),
        )
        .unwrap();
        assert_eq!(
            get_skill_by_uuid(&restored, &saved.skill_uuid)
                .unwrap()
                .display_name,
            saved.display_name
        );
    }
}

#[test]
fn completion_delete_autolinked_orphan_and_reject_unsupported_project() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("one");
    skill(&root, "body");
    let one = agent(&db, &root, "One");
    let s = scan(&db, &ops, vec![one.agent_uuid.clone()]);
    adopt(&db, &ops, &s, "import");
    let other_root = t.path().join("other");
    skill(&other_root, "body");
    let two = agent(&db, &other_root, "Two");
    scan(&db, &ops, vec![two.agent_uuid.clone()]);
    assert!(scan_root_add(
        &db,
        t.path().join("project").to_str().unwrap(),
        "Project",
        Some(&two.agent_uuid)
    )
    .is_err());
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM projects", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    agent_delete(&db, &ops, &two.agent_uuid).unwrap();
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM physical_installations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(other_root.join("demo/SKILL.md").is_file());
}

#[test]
fn completion_external_symlink_is_visible_without_content() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    fs::create_dir(&root).unwrap();
    skill(&t.path().join("outside"), "NEVER_READ_EXTERNAL");
    std::os::unix::fs::symlink(t.path().join("outside/demo"), root.join("linked")).unwrap();
    let a = agent(&db, &root, "QA");
    let s = scan(&db, &ops, vec![a.agent_uuid]);
    assert_eq!(s.observations.len(), 1);
    assert!(s.observations[0].skill_md.is_empty());
    assert_eq!(s.observations[0].state_code, "readonly");
    assert_eq!(adopt(&db, &ops, &s, "import").ok_count, 0);
    let cached = scan_last_result(&db).unwrap().unwrap();
    assert_eq!(cached.observations.len(), 1);
    assert!(cached.observations[0].content_hash.is_none());
}

#[test]
fn completion_symlink_aliases_cache_revoke_and_inspection_boundary() {
    use crate::core::cas::take_inspection_paths;
    let t = tempdir().unwrap();
    let lib = t.path().join("lib");
    let db = Database::open(&lib).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    skill(&root, "Allowed content");
    let other = t.path().join("other");
    skill(&other, "NEVER_READ_EXTERNAL");
    let a = agent(&db, &root, "One");
    let b = agent(&db, &other, "Two");
    std::os::unix::fs::symlink(root.join("demo"), root.join("alias")).unwrap();
    std::os::unix::fs::symlink(other.join("demo"), root.join("external")).unwrap();
    std::os::unix::fs::symlink(root.join("demo"), root.join("alias-two")).unwrap();
    take_inspection_paths();
    let s = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    let paths = take_inspection_paths();
    assert_eq!(paths, vec![root.join("demo").canonicalize().unwrap()]);
    let allowed = s.observations.iter().find(|o| o.content_readable).unwrap();
    assert_eq!(allowed.locations.len(), 1);
    assert_eq!(allowed.locations[0].source_paths.len(), 3);
    assert!(!allowed.has_writable);
    assert_eq!(allowed.state_code, "readonly");
    assert_eq!(s.total_locations, 2);
    let s = scan(&db, &ops, vec![a.agent_uuid.clone(), b.agent_uuid.clone()]);
    assert_eq!(s.total_locations, 2);
    assert!(s.observations.iter().all(|o| o.content_readable));
    let cached = scan_last_result(&db).unwrap().unwrap();
    assert!(cached.observations.iter().all(|o| o.content_readable));
    agent_delete(&db, &ops, &b.agent_uuid).unwrap();
    let revoked = scan_last_result(&db).unwrap().unwrap();
    let external = revoked
        .observations
        .iter()
        .find(|o| {
            o.locations
                .iter()
                .any(|l| l.source_paths.iter().any(|p| p.ends_with("external")))
        })
        .unwrap();
    assert!(
        !external.content_readable
            && external.skill_md.is_empty()
            && external.content_hash.is_none()
    );
    fs::remove_file(root.join("alias")).unwrap();
    std::os::unix::fs::symlink(other.join("demo"), root.join("alias")).unwrap();
    let cached = scan_last_result(&db).unwrap().unwrap();
    let allowed = cached
        .observations
        .iter()
        .find(|o| o.content_readable)
        .unwrap();
    assert!(!allowed.locations[0]
        .source_paths
        .iter()
        .any(|p| p.ends_with("/alias")));
    drop(db);
    let db = Database::open(&lib).unwrap();
    assert!(!scan_last_result(&db)
        .unwrap()
        .unwrap()
        .observations
        .iter()
        .any(|o| o.skill_md.contains("NEVER_READ_EXTERNAL")));
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(root.join("demo/SKILL.md"), fs::Permissions::from_mode(0)).unwrap();
    assert!(scan_last_result(&db)
        .unwrap()
        .unwrap()
        .observations
        .iter()
        .all(|o| !o.content_readable));
    fs::set_permissions(
        root.join("demo/SKILL.md"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    fs::remove_file(root.join("alias")).unwrap();
    fs::remove_file(root.join("external")).unwrap();
    scan(&db, &ops, vec![a.agent_uuid]);
    let conn = db.conn.lock().unwrap();
    // Removing an alias does not invalidate the last verified physical target outside this root.
    assert_eq!(
        conn.query_row(
            "SELECT presence FROM physical_installations WHERE canonical_path=?1",
            [other.join("demo").canonicalize().unwrap().to_str().unwrap()],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "present"
    );
    assert!(other.join("demo/SKILL.md").is_file());
}

#[test]
fn completion_sensitive_batch_and_late_secret_never_publish() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    skill(&root, "safe");
    fs::create_dir_all(root.join("private")).unwrap();
    fs::write(
        root.join("private/SKILL.md"),
        "---\nname: private\ndescription: safe\n---\n",
    )
    .unwrap();
    fs::write(
        root.join("private/.env"),
        "PASSWORD=NEVER_EXPORT_THIS_VALUE",
    )
    .unwrap();
    let a = agent(&db, &root, "One");
    let s = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    let private = s.observations.iter().find(|o| o.slug == "private").unwrap();
    let private_hash = crate::core::cas::inspect_package_dir(&root.join("private"), false)
        .unwrap()
        .package_hash;
    let cas = db.cas().unwrap();
    assert!(cas
        .store_safe_package(&root.join("private"), false)
        .is_err());
    assert!(!cas.package_dir(&private_hash).exists());
    for allow in [false, true] {
        let result = scan_adopt(
            &db,
            &ops,
            ScanAdoptRequest {
                run_uuid: s.run_uuid.clone(),
                group_uuid: None,
                items: vec![ScanAdoptItemInput {
                    candidate_id: private.candidate_id.clone(),
                    action: "import".into(),
                    allow_sensitive: allow,
                }],
            },
        )
        .unwrap();
        assert_eq!(result.error_count, 1);
        assert!(result.rows[0].reason.contains("quét lại"));
        assert!(!serde_json::to_string(&result)
            .unwrap()
            .contains("NEVER_EXPORT_THIS_VALUE"));
    }
    let safe = s.observations.iter().find(|o| o.slug == "demo").unwrap();
    let result = scan_adopt(
        &db,
        &ops,
        ScanAdoptRequest {
            run_uuid: s.run_uuid.clone(),
            group_uuid: None,
            items: vec![
                ScanAdoptItemInput {
                    candidate_id: private.candidate_id.clone(),
                    action: "import".into(),
                    allow_sensitive: false,
                },
                ScanAdoptItemInput {
                    candidate_id: safe.candidate_id.clone(),
                    action: "import".into(),
                    allow_sensitive: false,
                },
            ],
        },
    )
    .unwrap();
    assert_eq!((result.ok_count, result.error_count), (1, 1));
    let s = scan(&db, &ops, vec![a.agent_uuid]);
    fs::write(root.join("demo/.env"), "PASSWORD=LATE_PRIVATE_VALUE").unwrap();
    let safe = s.observations.iter().find(|o| o.slug == "demo").unwrap();
    let res = scan_adopt(
        &db,
        &ops,
        ScanAdoptRequest {
            run_uuid: s.run_uuid,
            group_uuid: None,
            items: vec![ScanAdoptItemInput {
                candidate_id: safe.candidate_id.clone(),
                action: "replace".into(),
                allow_sensitive: false,
            }],
        },
    )
    .unwrap();
    assert_eq!(res.error_count, 1);
    let conn = db.conn.lock().unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM packages", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(!conn
        .prepare("SELECT 1 FROM packages WHERE skill_md_text LIKE '%PRIVATE_VALUE%'")
        .unwrap()
        .exists([])
        .unwrap());
}

#[test]
fn completion_replace_preserves_metadata_and_rolls_back_fts_failure() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    skill(&root, "v1");
    let a = agent(&db, &root, "One");
    let s = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    adopt(&db, &ops, &s, "import");
    let sk = fetch_skills_by_state(&db, "active").unwrap().remove(0);
    update_skill_metadata(
        &db,
        &sk.skill_uuid,
        "Tên tùy chỉnh",
        "Mô tả riêng",
        UNGROUPED_UUID,
        None,
    )
    .unwrap();
    skill(&root, "v2");
    let s = scan(&db, &ops, vec![a.agent_uuid]);
    // FTS virtual tables cannot have triggers; fail the ownership write, after package/FTS updates.
    db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_owner BEFORE UPDATE OF ownership ON physical_installations BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
    assert_eq!(adopt(&db, &ops, &s, "replace").error_count, 1);
    assert_eq!(
        get_skill_by_uuid(&db, &sk.skill_uuid).unwrap().package_hash,
        sk.package_hash
    );
    let conn = db.conn.lock().unwrap();
    assert_eq!(
        conn.query_row(
            "SELECT skill_md FROM skills_fts WHERE skill_uuid=?1",
            [&sk.skill_uuid],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        sk.skill_md
    );
    conn.execute_batch("DROP TRIGGER fail_owner").unwrap();
    drop(conn);
    assert_eq!(adopt(&db, &ops, &s, "replace").ok_count, 1);
    let conn = db.conn.lock().unwrap();
    let (name, desc, md): (String, String, String) = conn
        .query_row(
            "SELECT display_name,description,skill_md FROM skills_fts WHERE skill_uuid=?1",
            [&sk.skill_uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (name.as_str(), desc.as_str()),
        ("Tên tùy chỉnh", "Mô tả riêng")
    );
    assert!(md.contains("v2"));
    assert!(!conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
}

#[test]
fn completion_cache_v1_legacy_and_bad_payload() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    skill(&root, "body");
    let a = agent(&db, &root, "One");
    let s = scan(&db, &ops, vec![a.agent_uuid]);
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE scan_runs SET scope_json=json_set(scope_json,'$.source_bindings_version',1)",
            [],
        )
        .unwrap();
    assert!(scan_last_result(&db).unwrap().unwrap().observations[0].content_readable);
    db.conn.lock().unwrap().execute("UPDATE scan_runs SET scope_json=json_object('agents',json_array('One'),'include_projects',0)",[]).unwrap();
    let old = scan_last_result(&db).unwrap().unwrap();
    assert!(!old.observations[0].content_readable);
    assert!(old.observations[0].skill_md.is_empty());
    assert_eq!(adopt(&db, &ops, &s, "import").error_count, 1);
    db.conn
        .lock()
        .unwrap()
        .execute("UPDATE scan_runs SET counts_json='{}'", [])
        .unwrap();
    assert!(scan_last_result(&db).unwrap().is_none());
}

#[test]
fn completion_late_library_edit_and_failed_draft_keep_existing_data() {
    let t = tempdir().unwrap();
    let db = Database::open(&t.path().join("lib")).unwrap();
    let ops = OperationManager::new();
    let root = t.path().join("agent");
    skill(&root, "v1");
    let a = agent(&db, &root, "One");
    let s = scan(&db, &ops, vec![a.agent_uuid.clone()]);
    adopt(&db, &ops, &s, "import");
    let sk = fetch_skills_by_state(&db, "active").unwrap().remove(0);
    let old = scan(&db, &ops, vec![a.agent_uuid]);
    let draft = editor_open(&db, &sk.skill_uuid).unwrap();
    let text = sk.skill_md.replace("v1", "v2");
    editor_save_draft(&db, &sk.skill_uuid, &text, true).unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_draft BEFORE INSERT ON skills BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
    assert!(editor_commit(&db, &sk.skill_uuid, &text, &draft.base_hash, true).is_err());
    assert_eq!(
        get_pending_recovery_draft(&db).unwrap().unwrap().draft_text,
        text
    );
    assert_eq!(
        get_skill_by_uuid(&db, &sk.skill_uuid).unwrap().package_hash,
        sk.package_hash
    );
    db.conn
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_draft")
        .unwrap();
    let changed = editor_commit(&db, &sk.skill_uuid, &text, &draft.base_hash, false).unwrap();
    let EditorCommitResult::Saved { skill: changed } = changed else {
        panic!("expected saved")
    };
    for action in ["import", "replace"] {
        assert_eq!(adopt(&db, &ops, &old, action).error_count, 1);
    }
    assert_eq!(
        get_skill_by_uuid(&db, &sk.skill_uuid).unwrap().package_hash,
        changed.package_hash
    );
}
