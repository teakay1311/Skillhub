use super::{library::*, transfer::*};
use crate::core::{db::Database, models::UNGROUPED_UUID};
use std::fs;

fn fixture() -> (tempfile::TempDir, Database, crate::core::models::SkillDto) {
    let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();
    let src=t.path().join("editor-qa");fs::create_dir(&src).unwrap();
    fs::write(src.join("SKILL.md"),"---\nname: editor-qa\ndescription: QA\n---\n\nBASE\n").unwrap();
    fs::write(src.join("resource.txt"),"unchanged resource").unwrap();
    let p=import_inspect(&db,&[src.to_string_lossy().into()]).unwrap();
    import_commit(&db,&p.staging_id,UNGROUPED_UUID,&p.candidates,&[ImportDecisionInput{candidate_id:p.candidates[0].candidate_id.clone(),action:"import".into()}]).unwrap();
    let s=fetch_skills_by_state(&db,"active").unwrap().pop().unwrap();(t,db,s)
}
fn draft(db:&Database,id:&str)->crate::core::models::EditorDraftDto {
    let workspace=db.get_meta("workspace_uuid").unwrap().unwrap();
    read_editor_draft(&db.conn.lock().unwrap(),&workspace,id).unwrap().unwrap()
}
fn integrity(db:&Database) {
    let c=db.conn.lock().unwrap();assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
    assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}
#[test]
fn f01_save_keeps_journal_for_followup_and_reopen_without_false_conflict() {
    let (t,db,skill)=fixture();let open=editor_open(&db,&skill.skill_uuid).unwrap();
    let a=open.draft_text.replace("BASE","A");let b=open.draft_text.replace("BASE","B");
    let sent=editor_save_draft_checked(&db,&skill.skill_uuid,&a,true,Some(&open)).unwrap();
    editor_commit_checked(&db,&skill.skill_uuid,&a,&open.base_hash,false,Some(&sent)).unwrap();
    let clean=draft(&db,&skill.skill_uuid);let saved=get_skill_by_uuid(&db,&skill.skill_uuid).unwrap();
    assert!(!clean.dirty);assert_eq!(clean.base_hash,saved.package_hash);assert_eq!(clean.base_revision,saved.revision);
    let newer=editor_save_draft_checked(&db,&skill.skill_uuid,&b,true,Some(&clean)).unwrap();
    assert_eq!(get_pending_recovery_draft(&db).unwrap().unwrap(),newer);
    drop(db);let db=Database::open(&t.path().join("library")).unwrap();
    assert_eq!(editor_open(&db,&skill.skill_uuid).unwrap(),newer);
    editor_commit_checked(&db,&skill.skill_uuid,&b,&newer.base_hash,false,Some(&newer)).unwrap();
    let final_skill=get_skill_by_uuid(&db,&skill.skill_uuid).unwrap();
    assert_eq!(final_skill.skill_uuid,skill.skill_uuid);assert_eq!(final_skill.group_uuid,skill.group_uuid);assert_eq!(final_skill.display_name,skill.display_name);
    assert_eq!(final_skill.skill_md,b);assert_eq!(fs::read_to_string(db.cas().unwrap().package_dir(&final_skill.package_hash).join("resource.txt")).unwrap(),"unchanged resource");
    assert!(get_pending_recovery_draft(&db).unwrap().is_none());integrity(&db);
}
#[test]
fn f01_stale_snapshot_cannot_write_commit_or_discard_a_newer_journal() {
    let (_t,db,s)=fixture();let a=editor_open(&db,&s.skill_uuid).unwrap();
    let b=editor_save_draft_checked(&db,&s.skill_uuid,"B",true,Some(&a)).unwrap();
    assert!(editor_save_draft_checked(&db,&s.skill_uuid,"STALE",true,Some(&a)).is_err());
    assert!(editor_commit_checked(&db,&s.skill_uuid,&s.skill_md,&s.package_hash,false,Some(&a)).is_err());
    assert!(editor_discard_draft_checked(&db,&s.skill_uuid,Some(&a)).is_err());
    assert_eq!(draft(&db,&s.skill_uuid),b);assert_eq!(get_skill_by_uuid(&db,&s.skill_uuid).unwrap().package_hash,s.package_hash);integrity(&db);
}
#[test]
fn f01_unchanged_save_keeps_clean_row_but_missing_row_is_not_a_successful_write() {
    let (_t,db,s)=fixture();let d=editor_open(&db,&s.skill_uuid).unwrap();
    editor_commit_checked(&db,&s.skill_uuid,&s.skill_md,&s.package_hash,false,Some(&d)).unwrap();
    let clean=draft(&db,&s.skill_uuid);assert!(!clean.dirty);assert_eq!(clean.base_revision,s.revision);
    editor_discard_draft_checked(&db,&s.skill_uuid,Some(&clean)).unwrap();
    assert!(editor_save_draft(&db,&s.skill_uuid,"must not resurrect",true).is_err());
    assert!(get_pending_recovery_draft(&db).unwrap().is_none());integrity(&db);
}
#[test]
fn f01_dto_failure_rolls_back_package_revision_and_journal_before_commit() {
    let (_t,db,s)=fixture();let d=editor_open(&db,&s.skill_uuid).unwrap();let a=s.skill_md.replace("BASE","A");
    let sent=editor_save_draft_checked(&db,&s.skill_uuid,&a,true,Some(&d)).unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TRIGGER remove_saved_skill AFTER UPDATE ON skills BEGIN DELETE FROM skills WHERE skill_uuid=NEW.skill_uuid; END;").unwrap();
    assert!(editor_commit_checked(&db,&s.skill_uuid,&a,&s.package_hash,false,Some(&sent)).is_err());
    assert_eq!(get_skill_by_uuid(&db,&s.skill_uuid).unwrap().package_hash,s.package_hash);
    assert_eq!(draft(&db,&s.skill_uuid),sent);integrity(&db);
}

#[test]
fn f01_keep_separate_creates_one_independent_skill_and_does_not_reuse_removed_journal() {
    let (_t,db,s)=fixture();let d=editor_open(&db,&s.skill_uuid).unwrap();let b=s.skill_md.replace("BASE","B");
    let sent=editor_save_draft_checked(&db,&s.skill_uuid,&b,true,Some(&d)).unwrap();
    let result=editor_commit_checked(&db,&s.skill_uuid,&b,&d.base_hash,true,Some(&sent)).unwrap();
    let EditorCommitResult::Saved{skill:new}=result else {panic!("expected saved")};
    assert_ne!(new.skill_uuid,s.skill_uuid);assert_eq!(new.group_uuid,s.group_uuid);assert_eq!(new.skill_md,b);
    assert_eq!(get_skill_by_uuid(&db,&s.skill_uuid).unwrap().package_hash,s.package_hash);
    assert_eq!(fs::read_to_string(db.cas().unwrap().package_dir(&new.package_hash).join("resource.txt")).unwrap(),"unchanged resource");
    assert!(editor_commit_checked(&db,&s.skill_uuid,&b,&d.base_hash,true,Some(&sent)).is_err());
    assert!(editor_save_draft(&db,&s.skill_uuid,"stale timer",true).is_err());
    assert_eq!(fetch_skills_by_state(&db,"active").unwrap().len(),2);
    assert!(get_pending_recovery_draft(&db).unwrap().is_none());integrity(&db);
}

fn linked_fixture() -> (tempfile::TempDir, Database, crate::core::models::SkillDto) {
    use super::{agents::*, installer::*};
    let (t, db, skill) = fixture();
    let root = t.path().canonicalize().unwrap().join("agent");
    let agent = agent_save(&db, AgentSaveInput {
        agent_uuid: None, display_name: "R01 QA".into(), global_root: root.to_string_lossy().into(),
        supports_project: false, project_subdir: None,
    }).unwrap();
    let result = install_apply(&db, &crate::core::ops::OperationManager::new(), InstallApplyRequest {
        skill_uuids: vec![skill.skill_uuid.clone()],
        targets: vec![InstallTargetSpec { agent_uuid: agent.agent_uuid, scope: "Global".into(), project_path: None }],
        plan_id: None,
    }, None).unwrap();
    assert_eq!(result.ok_count, 1);
    (t, db, skill)
}

// Compare published data and installed bytes; unreferenced CAS staging is not publication.
fn published(db: &Database, id: &str) -> serde_json::Value {
    let workspace = db.get_meta("workspace_uuid").unwrap().unwrap();
    let journal = read_editor_draft(&db.conn.lock().unwrap(), &workspace, id).unwrap();
    let installs = super::agents::installations_list(db).unwrap();
    let bytes: Vec<_> = installs.iter().map(|i| {
        let path = std::path::Path::new(&i.canonical_path);
        (fs::read(path.join("SKILL.md")).unwrap(), fs::read(path.join("resource.txt")).unwrap())
    }).collect();
    serde_json::json!({"skills":fetch_skills_by_state(db,"active").unwrap(),"journal":journal,"installs":installs,"bytes":bytes})
}

#[test]
fn r01_legacy_clean_journal_restores_conflict_and_keep_separate_without_touching_links() {
    let (t, db, skill) = linked_fixture();
    let original = editor_open(&db, &skill.skill_uuid).unwrap();
    let a = skill.skill_md.replace("BASE", "A");
    let b = skill.skill_md.replace("BASE", "B");
    let EditorCommitResult::Saved { skill: saved } = editor_commit(&db, &skill.skill_uuid, &a, &original.base_hash, false).unwrap() else { panic!("expected saved"); };
    let clean = draft(&db, &skill.skill_uuid);
    assert!(!clean.dirty);
    assert_eq!(clean.base_hash, saved.package_hash);
    let before = published(&db, &skill.skill_uuid);
    assert!(matches!(editor_commit(&db, &skill.skill_uuid, &b, &original.base_hash, false).unwrap(), EditorCommitResult::Conflict { .. }));
    assert_eq!(published(&db, &skill.skill_uuid), before);
    let EditorCommitResult::Saved { skill: separate } = editor_commit(&db, &skill.skill_uuid, &b, &original.base_hash, true).unwrap() else { panic!("expected separate"); };
    assert_ne!(separate.skill_uuid, skill.skill_uuid);
    assert_eq!(separate.group_uuid, skill.group_uuid);
    assert_eq!(separate.skill_md, b);
    assert_eq!(fs::read(db.cas().unwrap().package_dir(&separate.package_hash).join("resource.txt")).unwrap(), b"unchanged resource");
    let after = published(&db, &skill.skill_uuid);
    assert_eq!(after["journal"], before["journal"]); // A different clean journal must survive.
    assert_eq!(after["installs"], before["installs"]);
    assert_eq!(after["bytes"], before["bytes"]);
    assert_eq!(get_skill_by_uuid(&db, &skill.skill_uuid).unwrap().package_hash, saved.package_hash);
    integrity(&db);
    drop(db);
    let db = Database::open(&t.path().join("library")).unwrap();
    assert_eq!(published(&db, &skill.skill_uuid), after);
    integrity(&db);
    println!("R01 legacy: Conflict then KeepSeparate; UUID/group/resources/installations/journal preserved after reopen");
}

#[test]
fn r01_checked_clean_and_all_dirty_journals_keep_pinned_base_and_snapshot_guards() {
    let (_t, db, skill) = linked_fixture();
    let clean = editor_open(&db, &skill.skill_uuid).unwrap();
    let wrong_base = "f".repeat(64);
    let before = published(&db, &skill.skill_uuid);
    for separate in [false, true] {
        let err = editor_commit_checked(&db, &skill.skill_uuid, &skill.skill_md, &wrong_base, separate, Some(&clean)).unwrap_err();
        assert_eq!(err.code, "REVISION_MISMATCH");
        assert_eq!(published(&db, &skill.skill_uuid), before);
    }
    let dirty = editor_save_draft_checked(&db, &skill.skill_uuid, "NEWER B", true, Some(&clean)).unwrap();
    let before = published(&db, &skill.skill_uuid);
    for expected in [None, Some(&dirty)] {
        for separate in [false, true] {
            let err = editor_commit_checked(&db, &skill.skill_uuid, &skill.skill_md, &wrong_base, separate, expected).unwrap_err();
            assert_eq!(err.code, "REVISION_MISMATCH");
            assert_eq!(published(&db, &skill.skill_uuid), before);
        }
    }
    let stale = editor_commit_checked(&db, &skill.skill_uuid, &skill.skill_md, &skill.package_hash, false, Some(&clean)).unwrap_err();
    assert_eq!(stale.code, "REVISION_MISMATCH");
    assert_eq!(published(&db, &skill.skill_uuid), before);
    editor_discard_draft_checked(&db, &skill.skill_uuid, Some(&dirty)).unwrap();
    let before = published(&db, &skill.skill_uuid);
    let missing = editor_commit_checked(&db, &skill.skill_uuid, &skill.skill_md, &skill.package_hash, false, Some(&dirty)).unwrap_err();
    assert_eq!(missing.code, "REVISION_MISMATCH");
    assert_eq!(published(&db, &skill.skill_uuid), before);
    // Legacy without a journal retains the old contract; it does not imply a checked lease.
    assert!(matches!(editor_commit(&db, &skill.skill_uuid, &skill.skill_md, &skill.package_hash, false).unwrap(), EditorCommitResult::Unchanged { .. }));
    integrity(&db);
}

#[test]
fn r01_snapshot_races_reject_all_publication_branches_and_preserve_writer_b() {
    use std::{sync::{Arc, mpsc}, thread, time::Duration};
    const WAIT: Duration = Duration::from_secs(10);
    struct Resume(Option<mpsc::Sender<()>>);
    impl Drop for Resume {
        fn drop(&mut self) { if let Some(tx) = self.0.take() { let _ = tx.send(()); } }
    }
    for checked in [false, true] {
        for branch in ["saved", "unchanged", "separate"] {
            for delete in [false, true] {
                let (t, db, skill) = linked_fixture();
                let clean = editor_open(&db, &skill.skill_uuid).unwrap();
                let db = Arc::new(db);
                let (ready_tx, ready_rx) = mpsc::channel();
                let (resume_tx, resume_rx) = mpsc::channel();
                let resume = Resume(Some(resume_tx));
                let (done_tx, done_rx) = mpsc::channel();
                let worker_db = Arc::clone(&db);
                let id = skill.skill_uuid.clone();
                let expected = checked.then_some(clean.clone());
                let text = if branch == "unchanged" { skill.skill_md.clone() } else { skill.skill_md.replace("BASE", "A") };
                let base = skill.package_hash.clone();
                let worker = thread::spawn(move || {
                    let _hook = editor_commit_probe::install(worker_db.root_path(), id.clone(), move || {
                        ready_tx.send(()).unwrap();
                        resume_rx.recv_timeout(WAIT).expect("writer B never released A");
                    });
                    let result = editor_commit_checked(&worker_db, &id, &text, &base, branch == "separate", expected.as_ref());
                    let _ = done_tx.send(result);
                });
                ready_rx.recv_timeout(WAIT).expect("A did not reach snapshot hook");
                if delete { editor_discard_draft_checked(&db, &skill.skill_uuid, Some(&clean)).unwrap(); }
                else { editor_save_draft_checked(&db, &skill.skill_uuid, "WRITER B", true, Some(&clean)).unwrap(); }
                let after_b = published(&db, &skill.skill_uuid);
                drop(resume); // B has committed; only now may A enter the publication transaction.
                let result = done_rx.recv_timeout(WAIT).expect("A did not finish after B");
                worker.join().unwrap();
                assert_eq!(result.unwrap_err().code, "REVISION_MISMATCH");
                assert_eq!(published(&db, &skill.skill_uuid), after_b);
                integrity(&db);
                let db = Arc::try_unwrap(db).ok().unwrap();
                drop(db);
                let db = Database::open(&t.path().join("library")).unwrap();
                assert_eq!(published(&db, &skill.skill_uuid), after_b);
                integrity(&db);
                println!("R01 race checked={checked} branch={branch} delete={delete}: A snapshot -> B committed -> A rejected; data and bytes preserved after reopen");
            }
        }
    }
}

#[test]
fn r01_no_intervening_writer_all_publication_branches_succeed() {
    for branch in ["saved", "unchanged", "separate"] {
        let (_t, db, skill) = linked_fixture();
        let clean = editor_open(&db, &skill.skill_uuid).unwrap();
        let text = if branch == "unchanged" { skill.skill_md.clone() } else { skill.skill_md.replace("BASE", "A") };
        let result = editor_commit_checked(&db, &skill.skill_uuid, &text, &skill.package_hash, branch == "separate", Some(&clean)).unwrap();
        if branch == "unchanged" { assert!(matches!(result, EditorCommitResult::Unchanged { .. })); }
        else { assert!(matches!(result, EditorCommitResult::Saved { .. })); }
        integrity(&db);
    }
}
