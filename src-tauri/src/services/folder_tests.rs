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
    let older = cb.clone();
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

#[tokio::test]
async fn ag_01_trash_and_permanent_delete_converge_in_both_directions() {
    for purge_on_a in [false,true] {
        let t=tempfile::tempdir().unwrap();let (a,b,ca,cb,oa,ob)=pair(t.path());let s=skill(&a,t.path(),"delete-race");
        sync_first_setup(&a,&oa,"upload_local").await.unwrap();copy(&ca.root,&cb.root);sync_first_setup(&b,&ob,"merge").await.unwrap();copy(&cb.root,&ca.root);sync_now(&a,&oa).await.unwrap();copy(&ca.root,&cb.root);sync_now(&b,&ob).await.unwrap();
        edit(if purge_on_a {&b}else{&a},&s.skill_uuid,"edited before trash");
        delete_skills_to_trash(&a,&[s.skill_uuid.clone()]).unwrap();delete_skills_to_trash(&b,&[s.skill_uuid.clone()]).unwrap();
        let (first,ofirst,from,second,osecond,to)=if purge_on_a {(&a,&oa,&ca,&b,&ob,&cb)}else{(&b,&ob,&cb,&a,&oa,&ca)};
        purge_from_trash(first,&s.skill_uuid).unwrap();sync_now(first,ofirst).await.unwrap();copy(&from.root,&to.root);
        let merged=sync_now(second,osecond).await.unwrap();assert_eq!(merged.status,"synced");
        let c=second.conn.lock().unwrap();let (state,hash,date):(String,Option<String>,Option<String>)=c.query_row("SELECT state,package_hash,deleted_at FROM skills WHERE skill_uuid=?1",[&s.skill_uuid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();assert_eq!(state,"purged");assert!(hash.is_none());assert!(date.is_some());drop(c);
        copy(&to.root,&from.root);assert_eq!(sync_now(first,ofirst).await.unwrap().status,"synced");
        assert!(second.conn.lock().unwrap().prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap()==false);
    }
}

#[tokio::test]
async fn ag_02_placeholders_wait_then_resume_without_treating_history_as_empty() {
    let t=tempfile::tempdir().unwrap();let (a,_b,ca,_cb,oa,_ob)=pair(t.path());
    let s=skill(&a,t.path(),"placeholder");sync_first_setup(&a,&oa,"upload_local").await.unwrap();
    let epoch=ca.active_epoch().unwrap();let package=ca.root.join(format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,s.package_hash));let placeholder=package.with_file_name(format!(".{}.icloud",package.file_name().unwrap().to_str().unwrap()));
    fs::rename(&package,&placeholder).unwrap();assert_eq!(sync_now(&a,&oa).await.unwrap_err().code,"ICLOUD_WAITING");fs::rename(&placeholder,&package).unwrap();assert_eq!(sync_now(&a,&oa).await.unwrap().status,"synced");
    let revision=ca.root.join(format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid));let placeholder=revision.with_file_name(format!(".{}.icloud",revision.file_name().unwrap().to_str().unwrap()));fs::rename(&revision,&placeholder).unwrap();assert_eq!(sync_now(&a,&oa).await.unwrap_err().code,"ICLOUD_WAITING");fs::rename(&placeholder,&revision).unwrap();assert_eq!(sync_now(&a,&oa).await.unwrap().status,"synced");
    let id=Uuid::new_v4().to_string();let reset=ca.root.join(format!("resets/.{id}.json.icloud"));fs::write(&reset,b"placeholder").unwrap();assert_eq!(ca.active_epoch().unwrap_err().code,"ICLOUD_WAITING");fs::remove_file(reset).unwrap();assert_eq!(sync_now(&a,&oa).await.unwrap().status,"synced");
}

#[tokio::test]
async fn ag_08_noop_sync_uses_verified_local_cas_without_reading_remote_zip() {
    let t=tempfile::tempdir().unwrap();let (a,_b,ca,_cb,oa,_ob)=pair(t.path());let s=skill(&a,t.path(),"noop-cas");sync_first_setup(&a,&oa,"upload_local").await.unwrap();
    let epoch=ca.active_epoch().unwrap();let path=ca.root.join(format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,s.package_hash));let original=fs::read(&path).unwrap();fs::write(&path,b"not a ZIP; existing verified CAS is authoritative for this poll").unwrap();
    let before=ca.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count();let out=sync_now(&a,&oa).await.unwrap();assert_eq!(out.uploaded_packages,0);assert_eq!(out.downloaded_packages,0);assert_eq!(ca.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count(),before);
    // Once CAS is unavailable the remote archive must be verified, and corruption blocks commit.
    fs::remove_dir_all(a.cas().unwrap().package_dir(&s.package_hash)).unwrap();assert!(sync_now(&a,&oa).await.is_err());fs::write(&path,original).unwrap();assert_eq!(sync_now(&a,&oa).await.unwrap().status,"synced");
}


#[tokio::test]
async fn two_fix_11_full_sync_counts_all_remote_revision_io() {
    use super::folder_store::payload_metrics as metrics;
    let t=tempfile::tempdir().unwrap();let (db,_,client,_,ops,_)=pair(t.path());
    let first=skill(&db,t.path(),"io-0");
    for n in 1..20 {
        let draft=editor_open(&db,&first.skill_uuid).unwrap();
        editor_commit(&db,&first.skill_uuid,&format!("---\nname: io-{n}\ndescription: QA\n---\nBody {n}\n"),&draft.base_hash,true).unwrap();
    }
    sync_first_setup(&db,&ops,"upload_local").await.unwrap();
    let epoch=client.active_epoch().unwrap();let files=client.list_files().await.unwrap();
    assert_eq!(files.iter().filter(|f|f.name.ends_with(".zip")).count(),20);
    let mut doc=files.iter().filter(|f|f.name.starts_with("rev-")).map(|f|serde_json::from_slice::<CloudRevisionDoc>(&fs::read(client.root.join(&f.id)).unwrap()).unwrap()).find(|d|!d.parents.is_empty()).unwrap();
    for _ in 2..200 {
        let parent=doc.op_uuid.clone();doc.op_uuid=Uuid::new_v4().to_string();doc.parents=vec![parent];
        fs::write(client.root.join(format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,doc.op_uuid)),serde_json::to_vec(&doc).unwrap()).unwrap();
    }
    metrics::reset(&client.root);
    let out=sync_now(&db,&ops).await.unwrap();assert_eq!(out.status,"synced");assert_eq!((out.uploaded_packages,out.downloaded_packages),(0,0));
    let noop=metrics::take(&client.root);assert_eq!(noop,(400,200,0));
    assert_eq!(client.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count(),200);
    edit(&db,&first.skill_uuid,"changed IO fixture");metrics::reset(&client.root);
    let out=sync_now(&db,&ops).await.unwrap();assert_eq!(out.status,"synced");assert_eq!((out.uploaded_packages,out.downloaded_packages),(1,0));
    let publish=metrics::take(&client.root);assert_eq!(publish,(602,201,1));
    assert_eq!(client.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count(),201);
    eprintln!("full sync N=200 packages=20: noop={noop:?}; publish={publish:?}");
}

#[tokio::test]
async fn two_fix_11_stale_upload_completion_cannot_change_context_or_undo_commit() {
    for kind in ["active_store","epoch","revision","generation","workspace","root","folder","descriptor"] {
        let t=tempfile::tempdir().unwrap();let (db,_,_,_,ops,_)=pair(t.path());skill(&db,t.path(),"stale");
        sync_first_setup(&db,&ops,"upload_local").await.unwrap();
        db.conn.lock().unwrap().execute("INSERT INTO sync_stores(store_uuid,display_name,dataset_uuid,device_uuid,device_name,state,last_icloud_upload_at) VALUES('other','Other','other','device','Other','paused','sentinel')",[]).unwrap();
        set_upload_hook(move|db,ops| {
            let c=db.conn.lock().unwrap();match kind {
                "active_store"=>{c.execute("UPDATE app_meta SET value='other' WHERE key='active_sync_store_uuid'",[]).unwrap();},
                "epoch"=>{c.execute("UPDATE sync_stores SET dataset_epoch=dataset_epoch+1,epoch_uuid='new-epoch' WHERE store_uuid!='other'",[]).unwrap();},
                "revision"=>{c.execute("UPDATE sync_stores SET base_revision_id='newer',state='newer-state',last_icloud_upload_at='newer-time' WHERE store_uuid!='other'",[]).unwrap();},
                "generation"=>ops.invalidate_cloud(),
                "workspace"=>{c.execute("UPDATE app_meta SET value='new-workspace' WHERE key='workspace_uuid'",[]).unwrap();},
                "root"=>{},
                "folder"=>{c.execute("UPDATE sync_stores SET folder_path='reconnected' WHERE store_uuid!='other'",[]).unwrap();},
                "descriptor"=>{c.execute("UPDATE app_meta SET value='reconnected' WHERE key GLOB 'folder_descriptor_*'",[]).unwrap();},
                _=>unreachable!()
            }
        });
        // Root mutation needs no filesystem migration: this fixture exercises only the fence.
        if kind=="root" {let path=t.path().join("replaced-library");set_upload_hook(move|db,_|*db.library_root.lock().unwrap()=path);}
        let err=sync_now(&db,&ops).await.err().expect(kind);assert_eq!(err.code,"CANCELLED","{kind}");
        let c=db.conn.lock().unwrap();let row:(String,Option<String>,Option<String>)=c.query_row("SELECT state,last_icloud_upload_at,last_local_commit_at FROM sync_stores WHERE store_uuid!='other'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert!(row.2.is_some(),"valid local commit retained: {kind}");
        assert_eq!((row.0,row.1),if kind=="revision"{("newer-state".into(),Some("newer-time".into()))}else{("waiting_icloud".into(),None)},"{kind}");
        assert_eq!(c.query_row("SELECT state||':'||last_icloud_upload_at FROM sync_stores WHERE store_uuid='other'",[],|r|r.get::<_,String>(0)).unwrap(),"paused:sentinel");
        assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    }
}

#[tokio::test]
async fn r1r2_full_sync_waits_for_missing_checkpoint_files_and_resumes() {
    use super::folder_store::{payload_metrics as metrics,upload_test_hooks};use std::sync::{Arc,atomic::Ordering};
    for kind in ["genesis","parent","head","ancestor_package"] {for phase in ["before_list","after_flag"] {
        let t=tempfile::tempdir().unwrap();let (db,_,client,_,ops,_)=pair(t.path());let s=skill(&db,t.path(),"readiness");sync_first_setup(&db,&ops,"upload_local").await.unwrap();edit(&db,&s.skill_uuid,"second generation");sync_now(&db,&ops).await.unwrap();
        let epoch=client.active_epoch().unwrap();let (base_revision,local_commit):(String,String)=db.conn.lock().unwrap().query_row("SELECT base_revision_id,last_local_commit_at FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        let files=client.list_metadata().await.unwrap();let relative=match kind {
            "genesis"=>format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid),
            "head"=>format!("epochs/{}/revisions/rev-{base_revision}.json",epoch.uuid),
            "parent"=>files.iter().find(|f|f.name.starts_with("rev-") && f.name!=format!("rev-{}.json",epoch.initial_revision_uuid) && f.name!=format!("rev-{base_revision}.json")).unwrap().id.clone(),
            _=>format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,s.package_hash),
        };
        let missing=client.root.join(relative);let bytes=fs::read(&missing).unwrap();let fired=Arc::new(AtomicBool::new(false));let called=fired.clone();let removed=missing.clone();
        let hook=upload_test_hooks::install(&client.root,move|at,path| {if at==phase && (phase=="before_list" || path==removed) && !called.swap(true,Ordering::SeqCst) {fs::remove_file(&removed).unwrap();}});
        metrics::reset(&client.root);let out=sync_now(&db,&ops).await.unwrap();assert_eq!(out.status,"synced");assert!(fired.load(Ordering::SeqCst));
        assert_eq!(metrics::take(&client.root),(6,3,0),"{kind}/{phase}: upload check must not reread payload");
        let (state,stamp,ack,commit):(String,Option<String>,String,String)=db.conn.lock().unwrap().query_row("SELECT state,last_icloud_upload_at,base_revision_id,last_local_commit_at FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!(state,"waiting_icloud","{kind}/{phase}");assert!(stamp.is_none());assert_eq!(ack,base_revision);assert!(!commit.is_empty());assert!(!local_commit.is_empty());
        let waiting_evidence=serde_json::json!({"state":state,"uploaded_at":stamp,"revision":ack,"local_commit":commit,"original_revision":base_revision});
        drop(hook);fs::write(&missing,&bytes).unwrap();metrics::reset(&client.root);sync_now(&db,&ops).await.unwrap();assert_eq!(metrics::take(&client.root),(6,3,0));
        let (state,stamp,ack):(String,Option<String>,String)=db.conn.lock().unwrap().query_row("SELECT state,last_icloud_upload_at,base_revision_id FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();assert_eq!(state,"up_to_date");assert!(stamp.is_some());assert_eq!(ack,base_revision);
        assert_eq!(client.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count(),3);
        if let Some(dir)=std::env::var_os("SKILLHUB_R1R2_EVIDENCE") {let dir=std::path::PathBuf::from(dir);fs::create_dir_all(&dir).unwrap();fs::write(dir.join(format!("r2-{kind}-{phase}.json")),serde_json::to_vec_pretty(&serde_json::json!({"missing":kind,"phase":phase,"waiting":waiting_evidence,"resumed":{"state":state,"uploaded_at":stamp,"revision":ack},"revision_reads":6,"revision_parses":3,"zip_downloads":0,"revision_count":3})).unwrap()).unwrap();}
        let c=db.conn.lock().unwrap();assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    }}
}

#[tokio::test]
async fn residual_full_sync_upload_flags_keep_checkpoint_receipt_and_public_contract() {
    use super::folder_store::{payload_metrics,upload_test_hooks};use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    for mode in ["orphan_false","orphan_none","orphan_error","required_false","required_error","store_none"] {
        let t=tempfile::tempdir().unwrap();let (db,_,client,_,ops,_)=pair(t.path());skill(&db,t.path(),"confirmation");sync_first_setup(&db,&ops,"upload_local").await.unwrap();
        let epoch=client.active_epoch().unwrap();let genesis=client.root.join(format!("epochs/{}/revisions/rev-{}.json",epoch.uuid,epoch.initial_revision_uuid));let orphan=client.root.join(format!("epochs/{}/packages/pkg-{}.zip",epoch.uuid,"f".repeat(64)));fs::write(&orphan,b"unreferenced metadata fixture").unwrap();
        let before:(String,i64)=db.conn.lock().unwrap().query_row("SELECT base_revision_id,(SELECT count(*) FROM local_backups) FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();let count=client.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count();
        let calls=Arc::new(AtomicUsize::new(0));let seen=calls.clone();let extra=orphan.clone();let store=client.root.join("store.json");
        let hook=upload_test_hooks::flags(&client.root,move|path| {
            let extra_file=path==extra;if extra_file{seen.fetch_add(1,Ordering::SeqCst);}
            let chosen=if mode.starts_with("orphan_"){extra_file}else if mode=="store_none"{path==store}else{path==genesis};
            if !chosen {return Ok(Some(true));}
            if mode.ends_with("error"){Err(super::folder_native::waiting("QA native flag error"))}else if mode.ends_with("none"){Ok(None)}else{Ok(Some(false))}
        });
        payload_metrics::reset(&client.root);let out=sync_now(&db,&ops).await.unwrap();assert_eq!(out.status,"synced");let waiting=!mode.starts_with("orphan_");assert_eq!(out.account.state,if waiting{"waiting_icloud"}else{"up_to_date"});assert_eq!(payload_metrics::take(&client.root),(4,2,0));assert_eq!(calls.load(Ordering::SeqCst),0);
        let state:(String,Option<String>,String,Option<String>,i64)=db.conn.lock().unwrap().query_row("SELECT state,last_icloud_upload_at,base_revision_id,last_local_commit_at,(SELECT count(*) FROM local_backups) FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();assert_eq!(state.1.is_none(),waiting);assert_eq!(state.2,before.0);assert_eq!(state.4,before.1);assert!(state.3.is_some());
        let public=client.all_uploaded().await;
        if mode.ends_with("error"){assert!(public.is_err());}else{assert!(!public.unwrap());}
        let persisted:(String,Option<String>)=db.conn.lock().unwrap().query_row("SELECT state,last_icloud_upload_at FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(persisted,(state.0.clone(),state.1.clone()));drop(hook);
        sync_now(&db,&ops).await.unwrap();let resumed:(String,Option<String>,String,i64)=db.conn.lock().unwrap().query_row("SELECT state,last_icloud_upload_at,base_revision_id,(SELECT count(*) FROM local_backups) FROM sync_stores",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();assert_eq!(resumed.0,"up_to_date");assert!(resumed.1.is_some());assert_eq!(resumed.2,before.0);assert_eq!(resumed.3,before.1);assert_eq!(client.list_metadata().await.unwrap().iter().filter(|f|f.name.starts_with("rev-")).count(),count);
        if let Some(dir)=std::env::var_os("SKILLHUB_R1R2_EVIDENCE"){fs::create_dir_all(&dir).unwrap();fs::write(std::path::PathBuf::from(dir).join(format!("residual-sync-{mode}.json")),serde_json::to_vec_pretty(&serde_json::json!({"mode":mode,"state":state,"resumed":resumed,"before":before,"revision_count":count,"orphan_reader_calls_during_internal":0,"reads_parses_zip":[4,2,0]})).unwrap()).unwrap();}
        let c=db.conn.lock().unwrap();assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");assert!(!c.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
    }
}
