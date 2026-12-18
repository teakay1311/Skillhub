use super::{agents::*, library::*, linked_sources::*, scanner::*};
use crate::core::{db::Database, fs_atomic::physical_key_for, ops::OperationManager};
use std::{fs, path::Path};
fn setup() -> (tempfile::TempDir, Database, OperationManager) {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(&t.path().join("db")).unwrap();
    db.conn
        .lock()
        .unwrap()
        .execute("DELETE FROM agents", [])
        .unwrap();
    (t, db, OperationManager::new())
}
fn agent(db: &Database, name: &str, path: &Path) -> crate::core::models::AgentDto {
    fs::create_dir_all(path).unwrap();
    agent_save(
        db,
        AgentSaveInput {
            agent_uuid: None,
            display_name: name.into(),
            global_root: path.to_string_lossy().into_owned(),
            supports_project: false,
            project_subdir: None,
        },
    )
    .unwrap()
}
fn package(path: &Path, name: &str) {
    fs::create_dir_all(path).unwrap();
    fs::write(
        path.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: QA skill\n---\n\nOriginal content.\n"),
    )
    .unwrap();
}
fn scan(db: &Database, ops: &OperationManager) -> crate::core::models::ScanRunResultDto {
    scan_start(
        db,
        ops,
        ScanStartOptions {
            agent_uuids: None,
            include_projects: false,
            codex_config_override: Some(db.root_path().join("absent.toml")),
        },
        None,
    )
    .unwrap()
}
fn request(db: &Database, path: &Path, action: &str) -> SourceRequest {
    SourceRequest {
        workspace_uuid: db.get_meta("workspace_uuid").unwrap().unwrap(),
        physical_key: physical_key_for(path),
        action: action.into(),
        source_entry_id: None,
        skill_uuid: None,
    }
}
fn integrity(db: &Database) {
    let c = db.conn.lock().unwrap();
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(!c
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
}

#[test]
fn read_view_is_read_only_and_pins_a_consistent_wal_snapshot() {
    let (_t, db, _) = setup();
    db.set_meta("qa_snapshot", "before").unwrap();
    let view = db.read_view().unwrap();
    assert_eq!(
        view.get_meta("qa_snapshot").unwrap().as_deref(),
        Some("before")
    );
    db.set_meta("qa_snapshot", "after").unwrap();
    assert_eq!(
        view.get_meta("qa_snapshot").unwrap().as_deref(),
        Some("before")
    );
    assert!(view.set_meta("qa_snapshot", "illegal").is_err());
    let full = crate::commands::read_app_payload(&view, false, false).unwrap();
    let summary = crate::commands::read_app_payload(&view, false, true).unwrap();
    assert_eq!(full.workspace_uuid, summary.workspace_uuid);
    assert!(summary.capabilities["summary_payload"]);
    assert!(summary
        .catalog_entries
        .iter()
        .all(|e| e.skill_md.is_empty() && e.files.is_empty()));
    integrity(&db);
}
#[test]
fn categorized_roots_stop_at_packages_and_never_follow_directory_escapes() {
    let (t, db, ops) = setup();
    let root = t.path().canonicalize().unwrap().join("hermes");
    let a = agent(&db, "Hermes QA", &root);
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE agents SET adapter_key='hermes' WHERE agent_uuid=?1",
            [a.agent_uuid],
        )
        .unwrap();
    package(&root.join("tools/first"), "first");
    package(&root.join("writing/second"), "second");
    package(
        &root.join("tools/first/examples/not-another-skill"),
        "nested-example",
    );
    let outside = t.path().join("outside");
    package(&outside.join("external"), "external");
    std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
    let result = scan(&db, &ops);
    assert_eq!(
        result
            .observations
            .iter()
            .filter(|o| o.content_readable)
            .count(),
        2
    );
    assert!(!result
        .observations
        .iter()
        .any(|o| o.slug == "external" || o.slug == "nested-example"));
    package(&root.join("new-category/third"), "third");
    assert_eq!(
        scan(&db, &ops)
            .observations
            .iter()
            .filter(|o| o.content_readable)
            .count(),
        3
    );
    integrity(&db);
}
#[test]
fn linked_management_requires_review_and_updates_one_target_preserving_consumers() {
    let (t, db, ops) = setup();
    let base = t.path().canonicalize().unwrap();
    let a = base.join("a");
    let b = base.join("b");
    agent(&db, "A", &a);
    agent(&db, "B", &b);
    let target = a.join("shared-skill");
    package(&target, "shared-skill");
    std::os::unix::fs::symlink(&target, b.join("shared-skill")).unwrap();
    let run = scan(&db, &ops);
    assert_eq!(run.total_skills, 1);
    assert_eq!(run.observations[0].state_code, "readonly");
    let r = request(&db, &target, "adopt");
    let p = preview(&db, &ops, r.clone()).unwrap();
    assert!(p.can_adopt);
    assert_eq!(p.affected_agents.len(), 2);
    let uuid = adopt(&db, &ops, r.clone(), &p.plan_id).unwrap();
    let original = get_skill_by_uuid(&db, &uuid).unwrap();
    assert!(matches!(
        editor_commit(
            &db,
            &uuid,
            &original
                .skill_md
                .replace("Original content.", "Edited in Library."),
            &original.package_hash,
            false
        )
        .unwrap(),
        EditorCommitResult::Saved { .. }
    ));
    let r = request(&db, &target, "update");
    let p = preview(&db, &ops, r.clone()).unwrap();
    assert!(p.can_update);assert_eq!(p.request.skill_uuid.as_deref(),Some(uuid.as_str()));
    let mut explicit=r.clone();explicit.skill_uuid=Some(uuid.clone());assert_eq!(preview(&db,&ops,explicit).unwrap().plan_id,p.plan_id);
    let targets = vec![super::installer::UpdateConflictTargetInput {
        physical_key: r.physical_key.clone(),
        skill_uuid: uuid.clone(),
        confirm_unmanaged_overwrite: false,
    }];
    let legacy = super::installer::update_conflict_apply(
        &db,
        &ops,
        super::installer::UpdateConflictApplyRequest {
            targets: targets.clone(),
        },
    )
    .unwrap();
    assert_eq!(legacy.ok_count, 0);
    let result = super::installer::update_conflict_apply_reviewed(
        &db,
        &ops,
        super::installer::UpdateConflictApplyRequest { targets },
        Some((r.clone(), p.plan_id.clone())),
    )
    .unwrap();
    assert_eq!(result.ok_count, 1);
    assert!(fs::read_to_string(target.join("SKILL.md"))
        .unwrap()
        .contains("Edited in Library."));
    assert_eq!(fs::canonicalize(b.join("shared-skill")).unwrap(), target);
    let installs = installations_list(&db).unwrap();
    assert_eq!(installs.len(), 2);
    assert!(installs
        .iter()
        .all(|i| i.owner_skill_uuid.as_deref() == Some(uuid.as_str())
            && i.physical_key == physical_key_for(&target)));
    let projected = scan_last_result(&db).unwrap().unwrap();
    assert!(projected.observations.iter().any(|o| o
        .locations
        .iter()
        .any(|l| l.physical_key == physical_key_for(&target))
        && !o.content_readable));
    assert!(validate(&db, &ops, &r, &p.plan_id).is_err());
    assert_eq!(
        get_skill_by_uuid(&db, &uuid).unwrap().group_uuid,
        original.group_uuid
    );
    integrity(&db);
}
#[test]
fn stale_preview_and_sensitive_source_never_gain_write_permission() {
    let (t, db, ops) = setup();
    let root = t.path().canonicalize().unwrap().join("a");
    agent(&db, "A", &root);
    let target = root.join("safe-skill");
    package(&target, "safe-skill");
    scan(&db, &ops);
    let r = request(&db, &target, "adopt");
    let p = preview(&db, &ops, r.clone()).unwrap();
    fs::write(target.join("extra.txt"), "external change").unwrap();
    assert!(adopt(&db, &ops, r, &p.plan_id).is_err());
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    fs::write(target.join(".env"), "PASSWORD=private_value").unwrap();
    scan(&db, &ops);
    assert!(
        !preview(&db, &ops, request(&db, &target, "adopt"))
            .unwrap()
            .can_adopt
    );
}
#[test]
fn unlink_only_selected_alias_and_report_remaining_route() {
    let (t, db, ops) = setup();
    let base = t.path().canonicalize().unwrap();
    let a = base.join("a");
    let b = base.join("b");
    agent(&db, "A", &a);
    let ba = agent(&db, "B", &b);
    let target = a.join("shared-skill");
    package(&target, "shared-skill");
    std::os::unix::fs::symlink(&target, b.join("shared-skill")).unwrap();
    std::os::unix::fs::symlink(&target, b.join("another-route")).unwrap();
    scan(&db, &ops);
    let mut r = request(&db, &target, "unlink_alias");
    let p = preview(&db, &ops, r.clone()).unwrap();
    r.source_entry_id = Some(
        p.entries
            .iter()
            .find(|e| e.path == b.join("shared-skill").to_string_lossy())
            .unwrap()
            .source_entry_id
            .clone(),
    );
    let p = preview(&db, &ops, r.clone()).unwrap();
    assert!(p.can_unlink && p.selected_agent_still_available);
    assert!(unlink(&db,&ops,r.clone(),"stale-plan").is_err());
    assert!(!db.conn.lock().unwrap().prepare("SELECT 1 FROM op_journal WHERE status='running'").unwrap().exists([]).unwrap());
    db.conn.lock().unwrap().execute_batch("CREATE TRIGGER fail_unlink BEFORE INSERT ON app_meta WHEN NEW.key='needs_rescan' BEGIN SELECT RAISE(ABORT,'QA unlink rollback'); END;").unwrap();
    assert!(unlink(&db,&ops,r.clone(),&p.plan_id).is_err());
    assert!(b.join("shared-skill").is_symlink());assert!(target.join("SKILL.md").is_file());
    super::linked_sources::require_settled_journal(&db).unwrap();
    db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_unlink").unwrap();
    unlink(&db, &ops, r, &p.plan_id).unwrap();
    assert!(fs::symlink_metadata(b.join("shared-skill")).is_err());
    assert!(target.join("SKILL.md").is_file());
    assert!(b.join("another-route").is_symlink());
    assert!(installations_list(&db)
        .unwrap()
        .iter()
        .any(|i| i.agent_uuid == ba.agent_uuid));
    integrity(&db);
}
#[test]
fn alias_only_root_does_not_read_external_target() {
    let (t, db, ops) = setup();
    let base = t.path().canonicalize().unwrap();
    let root = base.join("agent");
    agent(&db, "A", &root);
    let target = base.join("outside/secret-skill");
    package(&target, "secret-skill");
    std::os::unix::fs::symlink(&target, root.join("secret-skill")).unwrap();
    scan(&db, &ops);
    crate::core::cas::take_inspection_paths();
    let p = preview(&db, &ops, request(&db, &target, "adopt")).unwrap();
    assert!(!p.can_adopt);
    assert!(crate::core::cas::take_inspection_paths().is_empty());
}
#[test]
fn unlink_recovery_restores_only_original_alias_and_refuses_replaced_entry() {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().canonicalize().unwrap();
    let target = base.join("alias");
    let stage = base.join(".skillhub-unlink-qa");
    std::os::unix::fs::symlink("destination", &stage).unwrap();
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(&stage).unwrap();
    let p = serde_json::json!({"target":target,"link":"destination","dev":m.dev(),"ino":m.ino()})
        .to_string();
    super::linked_sources::recover("qa", "running", &stage, &p).unwrap();
    assert!(target.is_symlink());
    fs::rename(&target, &stage).unwrap();
    fs::write(&target, "user file").unwrap();
    assert!(super::linked_sources::recover("qa", "running", &stage, &p).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "user file");
    assert!(stage.is_symlink());
    super::linked_sources::recover("qa", "cleanup", &stage, &p).unwrap();
    assert!(!stage.is_symlink());
    assert!(target.is_file());
}
#[test]
#[ignore = "Controlled release-mode reader benchmark; run explicitly"]
fn warm_reader_429_skills_448_targets_2109_bindings() {
    let (t, db, ops) = setup();
    let base = t.path().canonicalize().unwrap();
    let root = base.join("sources");
    let duplicates = base.join("duplicates");
    fs::create_dir_all(&duplicates).unwrap();
    for n in 0..4 {
        let a = agent(&db, &format!("Agent {n}"), &root);
        scan_root_add(
            &db,
            duplicates.to_str().unwrap(),
            "Global",
            Some(&a.agent_uuid),
        )
        .unwrap();
    }
    let aliases = base.join("aliases");
    agent(&db, "Alias Agent", &aliases);
    for i in 0..429 {
        let name = format!("skill-{i:03}");
        package(&root.join(&name), &name);
        if i < 19 {
            package(&duplicates.join(&name), &name);
        }
    }
    for i in 0..298 {
        std::os::unix::fs::symlink(
            root.join(format!("skill-{i:03}")),
            aliases.join(format!("skill-{i:03}")),
        )
        .unwrap();
    }
    for i in 0..19 {
        std::os::unix::fs::symlink(
            duplicates.join(format!("skill-{i:03}")),
            aliases.join(format!("duplicate-{i:03}")),
        )
        .unwrap();
    }
    let result = scan(&db, &ops);
    assert_eq!(result.total_skills, 429);
    assert_eq!(result.total_locations, 448);
    let scope: String = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT scope_json FROM scan_runs WHERE run_uuid=?1",
            [result.run_uuid],
            |r| r.get(0),
        )
        .unwrap();
    let scope: serde_json::Value = serde_json::from_str(&scope).unwrap();
    assert_eq!(scope["source_bindings"].as_array().unwrap().len(), 2109);
    let mut samples = Vec::new();
    for _ in 0..6 {
        let start = std::time::Instant::now();
        let payload =
            crate::commands::read_app_payload(&db.read_view().unwrap(), false, true).unwrap();
        let bytes = serde_json::to_vec(&payload).unwrap().len();
        assert!(bytes <= 3 * 1024 * 1024);
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
        println!("SUMMARY bytes={bytes}");
    }
    samples.remove(0);
    samples.sort_by(f64::total_cmp);
    println!(
        "READER_429_448_2109 samples_ms={samples:?} p95_ms={}",
        samples[4]
    );
    assert!(samples[4] <= 250.0);
    integrity(&db);
}

#[test]
fn unlink_blocks_loss_of_another_agents_only_shared_alias() {
    let (t, db, ops) = setup();
    let base = t.path().canonicalize().unwrap();
    let a = base.join("direct");
    let shared = base.join("shared");
    agent(&db, "Direct", &a);
    agent(&db, "Alias A", &shared);
    agent(&db, "Alias B", &shared);
    let target = a.join("safe-skill");
    package(&target, "safe-skill");
    std::os::unix::fs::symlink(&target, shared.join("safe-skill")).unwrap();
    scan(&db, &ops);
    let mut r = request(&db, &target, "unlink_alias");
    let p = preview(&db, &ops, r.clone()).unwrap();
    r.source_entry_id = Some(
        p.entries
            .iter()
            .find(|e| e.agent == "Alias A")
            .unwrap()
            .source_entry_id
            .clone(),
    );
    let p = preview(&db, &ops, r.clone()).unwrap();
    assert!(!p.can_unlink);
    assert!(unlink(&db, &ops, r, &p.plan_id).is_err());
    assert!(shared.join("safe-skill").is_symlink());
    integrity(&db);
}
#[test]
#[cfg(target_os = "macos")]
fn discovers_future_app_candidates_from_bundle_metadata_without_launching() {
    let t = tempfile::tempdir().unwrap();
    let app = t.path().join("Future Agent.app/Contents");
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join("Info.plist"),r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleName</key><string>Future Agent</string><key>CFBundleIdentifier</key><string>qa.future.agent</string></dict></plist>"#).unwrap();
    let result = inventory_at(&[t.path().to_path_buf()]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].name, "Future Agent");
    assert!(result[0].adapter_key.is_none());
}

#[tokio::test]
#[ignore = "Explicit anonymous live GitHub contract probe; isolated temporary database only"]
async fn live_marketplace_catalog_contract() {
    let t = tempfile::Builder::new()
        .prefix("Skillhub-QA-system-live-")
        .tempdir_in("/private/tmp")
        .unwrap();
    let root = t.path().canonicalize().unwrap();
    let db = Database::open(&root.join("library")).unwrap();
    db.set_meta("qa_system_consistency", "1").unwrap();
    let repo = std::env::var("SKILLHUB_QA_REPO").unwrap_or_else(|_| "anthropics/skills".into());
    super::catalog_cache::seed_bundled_catalog(&db).unwrap();
    let r = super::marketplace::marketplace_list_repos(&db)
        .unwrap()
        .into_iter()
        .find(|r| r.repo == repo);
    let all = std::env::var_os("SKILLHUB_QA_ALL_REPOS").is_some();
    let result = super::marketplace::marketplace_refresh_index(
        &db,
        if all {
            None
        } else {
            r.as_ref().map(|r| r.repo_id.as_str())
        },
        None,
    )
    .await;
    println!(
        "LIVE_CATALOG_RESULT={}",
        serde_json::to_string(&result).unwrap()
    );
    println!(
        "LIVE_CATALOG_CURRENT={}",
        serde_json::to_string(&super::marketplace::marketplace_list_repos(&db).unwrap()).unwrap()
    );
    let query =
        std::env::var("SKILLHUB_QA_QUERY").unwrap_or_else(|_| "skills user:anthropics".into());
    let discovered = super::marketplace::marketplace_discover(&db, &query, 1, None).await;
    println!(
        "LIVE_DISCOVERY_RESULT={}",
        serde_json::to_string(&discovered).unwrap()
    );
    if std::env::var_os("SKILLHUB_QA_KEEP").is_some() {
        println!("LIVE_QA_ROOT={}", t.keep().display());
    }
    assert!(result.is_ok(), "Live contract failed: {result:?}");
    assert!(
        discovered.as_ref().is_ok_and(|r| !r.entries.is_empty()),
        "Discovery did not verify a Skill"
    );
}

#[test]
fn adopting_a_second_source_reuses_uuid_and_preserves_library_name_and_group(){
    let(t,db,ops)=setup();let base=t.path().canonicalize().unwrap();let a=base.join("a");let b=base.join("b");agent(&db,"A",&a);agent(&db,"B",&b);let first=a.join("safe-skill");let second=b.join("safe-skill");package(&first,"safe-skill");package(&second,"safe-skill");scan(&db,&ops);
    let r=request(&db,&first,"adopt");let p=preview(&db,&ops,r.clone()).unwrap();let id=adopt(&db,&ops,r,&p.plan_id).unwrap();let old=get_skill_by_uuid(&db,&id).unwrap();
    update_skill_metadata(&db,&id,"Tên đã đổi","",&old.group_uuid,Some(old.revision)).unwrap();
    let r=request(&db,&second,"adopt");let p=preview(&db,&ops,r.clone()).unwrap();assert_eq!(p.adopt_skill_uuid.as_deref(),Some(id.as_str()));assert_eq!(adopt(&db,&ops,r,&p.plan_id).unwrap(),id);
    let skill=get_skill_by_uuid(&db,&id).unwrap();assert_eq!(skill.display_name,"Tên đã đổi");assert_eq!(skill.group_uuid,old.group_uuid);assert_eq!(fetch_skills_by_state(&db,"active").unwrap().len(),1);
    assert!(installations_list(&db).unwrap().iter().all(|i|i.owner_skill_uuid.as_deref()==Some(id.as_str())));integrity(&db);
}

#[test]
fn pending_alias_journal_blocks_restore_and_move_until_resolved(){
    let(t,db,_)=setup();db.conn.lock().unwrap().execute("INSERT INTO op_journal(operation_uuid,op_type,status,payload_json,started_at) VALUES('pending','unlink_alias_v1','needs_review','{}','qa')",[]).unwrap();
    assert!(super::transfer::restore_local_backup(&db,t.path().join("missing.zip").to_str().unwrap(),"replace").unwrap_err().message.contains("liên kết"));
    assert!(super::transfer::migrate_storage_root(&db,t.path().join("new-library").to_str().unwrap()).unwrap_err().message.contains("liên kết"));
    db.conn.lock().unwrap().execute("UPDATE op_journal SET status='completed' WHERE operation_uuid='pending'",[]).unwrap();
    assert!(super::linked_sources::require_settled_journal(&db).is_ok());
}
