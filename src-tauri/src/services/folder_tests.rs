//! Separate folder replicas model delayed, reordered delivery; never touch user iCloud.
use super::{cloud_sync::*, folder_store::*, library::*, transfer::*};
use crate::core::{db::Database, ops::OperationManager};
use std::{fs, path::Path, sync::atomic::AtomicBool};
use uuid::Uuid;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in walkdir::WalkDir::new(from).min_depth(1) {
        let e = e.unwrap();
        let dest = to.join(e.path().strip_prefix(from).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(dest).unwrap();
        } else {
            fs::copy(e.path(), dest).unwrap();
        }
    }
}
fn skill(db: &Database, root: &Path, name: &str) -> crate::core::models::SkillDto {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Test Skill\n---\n\nBody\n"),
    )
    .unwrap();
    let insp = import_inspect(db, &[dir.to_string_lossy().into()]).unwrap();
    let group = save_group(db, None, "Nhóm QA", None, None).unwrap();
    import_commit(
        db,
        &insp.staging_id,
        &group.group_uuid,
        &insp.candidates,
        &[ImportDecisionInput {
            candidate_id: insp.candidates[0].candidate_id.clone(),
            action: "import".into(),
        }],
    )
    .unwrap();
    fetch_skills_by_state(db, "active")
        .unwrap()
        .into_iter()
        .find(|s| s.slug == name)
        .unwrap()
}
fn edit(db: &Database, id: &str, body: &str) {
    let draft = editor_open(db, id).unwrap();
    let text = format!("---\nname: conflict\ndescription: Test Skill\n---\n\n{body}\n");
    editor_commit(db, id, &text, &draft.base_hash, false).unwrap();
}
fn pair(
    tmp: &Path,
) -> (
    Database,
    Database,
    FolderClient,
    FolderClient,
    OperationManager,
    OperationManager,
) {
    let a = Database::open(&tmp.join("a-library")).unwrap();
    let b = Database::open(&tmp.join("b-library")).unwrap();
    let parent = tmp.join("a-cloud");
    fs::create_dir(&parent).unwrap();
    let id = create(&a, &parent.to_string_lossy()).unwrap();
    let ca = FolderClient::new(&a, &id).unwrap();
    let target = tmp.join("b-cloud");
    copy(&ca.root, &target);
    connect(&b, &target.to_string_lossy()).unwrap();
    let cb = FolderClient::new(&b, &id).unwrap();
    (
        a,
        b,
        ca,
        cb,
        OperationManager::new(),
        OperationManager::new(),
    )
}
#[tokio::test]
async fn replica_roundtrip_preserves_ids_hash_group_draft_and_no_agent_install() {
    let t = tempfile::tempdir().unwrap();
    let (a, b, ca, cb, oa, ob) = pair(t.path());
    let s = skill(&a, t.path(), "roundtrip");
    editor_open(&a, &s.skill_uuid).unwrap();
    editor_save_draft(&a, &s.skill_uuid, "Nháp QA chưa lưu", true).unwrap();
    let out = sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    assert_eq!(out.status, "synced");
    copy(&ca.root, &cb.root);
    let out = sync_first_setup(&b, &ob, "merge").await.unwrap();
    assert_eq!(out.status, "synced");
    let received = get_skill_by_uuid(&b, &s.skill_uuid).unwrap();
    assert_eq!(received.package_hash, s.package_hash);
    assert_eq!(received.group_uuid, s.group_uuid);
    assert!(super::agents::installations_list(&b).unwrap().is_empty());
    assert!(get_pending_recovery_draft(&a).unwrap().is_some());
    copy(&cb.root, &ca.root);
    assert_eq!(sync_now(&a, &oa).await.unwrap().status, "synced");
    assert_eq!(
        super::cloud_restore::device_profiles_list(&a)
            .unwrap()
            .len(),
        2
    );
}
#[tokio::test]
async fn replica_concurrent_edits_review_and_backup_restore_converge() {
    let t = tempfile::tempdir().unwrap();
    let (a, b, ca, cb, oa, ob) = pair(t.path());
    let s = skill(&a, t.path(), "conflict");
    sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    copy(&ca.root, &cb.root);
    sync_first_setup(&b, &ob, "merge").await.unwrap();
    copy(&cb.root, &ca.root);
    sync_now(&a, &oa).await.unwrap();
    copy(&ca.root, &cb.root);
    edit(&a, &s.skill_uuid, "Body A");
    edit(&b, &s.skill_uuid, "Body B");
    sync_now(&a, &oa).await.unwrap();
    sync_now(&b, &ob).await.unwrap();
    copy(&ca.root, &cb.root);
    copy(&cb.root, &ca.root);
    let review = sync_now(&a, &oa).await.unwrap();
    assert_eq!(review.status, "conflicts");
    let c = &review.conflicts[0];
    assert!(sync_now_with_mode(
        &a,
        &oa,
        None,
        &[ReviewedChoice {
            conflict_id: c.conflict_id.clone(),
            signature: "stale".into(),
            choice: "keep_remote".into()
        }]
    )
    .await
    .is_err());
    let resolved = sync_now_with_mode(
        &a,
        &oa,
        None,
        &[ReviewedChoice {
            conflict_id: c.conflict_id.clone(),
            signature: c.signature.clone(),
            choice: "keep_remote".into(),
        }],
    )
    .await
    .unwrap();
    assert_eq!(resolved.status, "synced");
    let backups = sync_list_conflict_backups(&a).unwrap();
    assert!(!backups.is_empty());
    let restored = sync_restore_conflict_backup(&a, &backups[0].backup_id).unwrap();
    assert_ne!(restored, s.skill_uuid);
    copy(&ca.root, &cb.root);
    let next = sync_now(&b, &ob).await.unwrap();
    assert_ne!(next.status, "conflicts");
}
#[tokio::test]
async fn missing_parent_package_and_corruption_never_apply_or_publish() {
    let t = tempfile::tempdir().unwrap();
    let (a, b, ca, cb, oa, ob) = pair(t.path());
    let s = skill(&a, t.path(), "late");
    sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    copy(&ca.root, &cb.root);
    let files = cb.list_files().await.unwrap();
    let pkg = files.iter().find(|f| f.name.starts_with("pkg-")).unwrap();
    let bytes = fs::read(cb.root.join(&pkg.id)).unwrap();
    fs::remove_file(cb.root.join(&pkg.id)).unwrap();
    assert_eq!(
        sync_first_setup(&b, &ob, "merge").await.unwrap_err().code,
        "ICLOUD_WAITING"
    );
    assert!(fetch_skills_by_state(&b, "active").unwrap().is_empty());
    fs::write(cb.root.join(&pkg.id), &bytes).unwrap();
    let epoch = cb.active_epoch().unwrap();
    let genesis = cb.root.join(format!(
        "epochs/{}/revisions/rev-{}.json",
        epoch.uuid, epoch.initial_revision_uuid
    ));
    let genesis_bytes = fs::read(&genesis).unwrap();
    fs::remove_file(&genesis).unwrap();
    assert_eq!(
        sync_first_setup(&b, &ob, "merge").await.unwrap_err().code,
        "ICLOUD_WAITING"
    );
    fs::write(genesis, genesis_bytes).unwrap();
    fs::write(cb.root.join(&pkg.id), b"invalid ZIP").unwrap();
    assert!(sync_first_setup(&b, &ob, "merge").await.is_err());
    assert!(fetch_skills_by_state(&b, "active").unwrap().is_empty());
    fs::write(cb.root.join(&pkg.id), bytes).unwrap();
    sync_first_setup(&b, &ob, "merge").await.unwrap();
    assert_eq!(
        get_skill_by_uuid(&b, &s.skill_uuid).unwrap().package_hash,
        s.package_hash
    );
}
#[tokio::test]
async fn reset_resume_offline_device_and_future_epoch_are_safe() {
    let t = tempfile::tempdir().unwrap();
    let (a, b, ca, cb, oa, ob) = pair(t.path());
    let s = skill(&a, t.path(), "reset");
    sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    copy(&ca.root, &cb.root);
    sync_first_setup(&b, &ob, "merge").await.unwrap();
    let future = Uuid::new_v4().to_string();
    let future_path = ca.root.join(format!("epochs/{future}/packages"));
    fs::create_dir_all(&future_path).unwrap();
    let future_pkg = future_path.join(format!("pkg-{}.zip", "a".repeat(64)));
    fs::write(&future_pkg, b"future").unwrap();
    let marker = CloudResetMarker {
        schema_version: 1,
        dataset_uuid: ca.descriptor.store_uuid.clone(),
        new_epoch: 2,
        epoch_uuid: Uuid::new_v4().to_string(),
        initial_revision_uuid: Uuid::new_v4().to_string(),
        reset_at: chrono::Utc::now().to_rfc3339(),
        device_uuid: "qa".into(),
    };
    a.set_meta(
        &format!("reset_pending_{}", ca.descriptor.store_uuid),
        &serde_json::to_string(&marker).unwrap(),
    )
    .unwrap();
    assert_eq!(sync_now(&a, &oa).await.unwrap().status, "reset_detected");
    assert!(future_pkg.is_file());
    assert!(get_skill_by_uuid(&a, &s.skill_uuid).is_ok());
    copy(&ca.root, &cb.root);
    let detected = sync_now(&b, &ob).await.unwrap();
    assert_eq!(detected.status, "reset_detected");
    assert!(detected.account.paused);
    assert_eq!(
        get_skill_by_uuid(&b, &s.skill_uuid).unwrap().package_hash,
        s.package_hash
    );
    // A delayed old epoch must never be republished after reset.
    assert_eq!(
        sync_now(&b, &ob).await.unwrap().status,
        "first_setup_required"
    );
    let older = FolderClient {
        root: cb.root.clone(),
        descriptor: cb.descriptor.clone(),
    };
    assert!(older
        .list_files()
        .await
        .unwrap()
        .iter()
        .all(|f| !f.name.starts_with("pkg-")));
}
#[tokio::test]
async fn simultaneous_reset_uses_uuid_tie_break_and_rejects_regression() {
    let t = tempfile::tempdir().unwrap();
    let (a, b, ca, cb, oa, ob) = pair(t.path());
    sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    copy(&ca.root, &cb.root);
    sync_first_setup(&b, &ob, "merge").await.unwrap();
    sync_delete_cloud_data(&a, &oa).await.unwrap();
    sync_delete_cloud_data(&b, &ob).await.unwrap();
    copy(&ca.root, &cb.root);
    copy(&cb.root, &ca.root);
    let dominant = ca.active_epoch().unwrap();
    assert_eq!(dominant.uuid, cb.active_epoch().unwrap().uuid);
    let (lagging, ops) = if a
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT epoch_uuid FROM sync_stores", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap()
        != dominant.uuid
    {
        (&a, &oa)
    } else {
        (&b, &ob)
    };
    sync_first_setup(lagging, ops, "merge").await.unwrap();
    let client = FolderClient::new(lagging, &ca.descriptor.store_uuid).unwrap();
    fs::remove_file(client.root.join(format!("resets/{}.json", dominant.uuid))).unwrap();
    assert_eq!(
        sync_now(lagging, ops).await.unwrap_err().code,
        "ICLOUD_WAITING"
    );
}
#[tokio::test]
async fn descriptor_pin_disconnect_and_selection_overlap() {
    let t = tempfile::tempdir().unwrap();
    let (a, _b, ca, _cb, oa, _ob) = pair(t.path());
    assert!(connect(&a, &a.root_path().to_string_lossy()).is_err());
    sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    disconnect(&a).unwrap();
    assert!(!sync_status(&a).unwrap().connected);
    assert!(ca.root.join("store.json").is_file());
    connect(&a, &ca.root.to_string_lossy()).unwrap();
    assert!(sync_status(&a).unwrap().needs_first_setup);
    let mut descriptor = ca.descriptor.clone();
    descriptor.initial_revision_uuid = Uuid::new_v4().to_string();
    fs::write(
        ca.root.join("store.json"),
        serde_json::to_vec(&descriptor).unwrap(),
    )
    .unwrap();
    assert!(connect(&a, &ca.root.to_string_lossy()).is_err());
    assert!(FolderClient::new(&a, &descriptor.store_uuid).is_err());
}
#[tokio::test]
async fn immutable_publication_retry_and_cancel_are_idempotent() {
    let t = tempfile::tempdir().unwrap();
    let (a, _, ca, _, oa, _) = pair(t.path());
    sync_first_setup(&a, &oa, "upload_local").await.unwrap();
    let epoch = ca.active_epoch().unwrap();
    let mut revision = epoch_genesis(
        &ca.descriptor.store_uuid,
        epoch.number,
        &epoch.uuid,
        &Uuid::new_v4().to_string(),
        "qa",
    )
    .unwrap();
    revision.parents = vec![epoch.initial_revision_uuid];
    let bytes = serde_json::to_vec(&revision).unwrap();
    let name = format!("rev-{}.json", revision.op_uuid);
    let id = ca
        .write_immutable(&name, "application/json", bytes.clone())
        .await
        .unwrap();
    ca.write_immutable(&name, "application/json", bytes.clone())
        .await
        .unwrap();
    assert_eq!(ca.download_bytes(&id).await.unwrap(), bytes);
    revision.created_at = "different".into();
    assert!(ca
        .write_immutable(
            &name,
            "application/json",
            serde_json::to_vec(&revision).unwrap()
        )
        .await
        .is_err());
    let cancel = AtomicBool::new(true);
    assert!(super::folder_store::test_cancel_write(&ca.root, &cancel).is_err());
    assert!(!ca.root.join("cancel-test").exists());
}
