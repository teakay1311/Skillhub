use super::{catalog_cache::*, marketplace::*};
use crate::core::{db::Database, ops::OperationManager};
use rusqlite::params;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};

fn fixture() -> BundledCatalog {
    let md = "---\nname: catalog-qa\ndescription: Catalog QA\n---\n\nSafe body\n";
    BundledCatalog {
        schema_version: 1,
        built_at: "2000-01-01T00:00:00Z".into(),
        repos: CURATED_REPOS
            .iter()
            .map(|repo| BundledRepo {
                repo: (*repo).into(),
                commit_sha: "1".repeat(40),
                tree_sha: "2".repeat(40),
                entries: vec![entry_from_md(
                    "skills/catalog-qa",
                    md,
                    vec!["SKILL.md".into()],
                    "MIT",
                    Some("a".repeat(40)),
                )
                .unwrap()],
            })
            .collect(),
        notices: CURATED_REPOS
            .iter()
            .map(|repo| LicenseNotice {
                repo: (*repo).into(),
                commit_sha: "1".repeat(40),
                path: "LICENSE".into(),
                text: "MIT declaration for QA".into(),
            })
            .collect(),
    }
}

fn integrity(db: &Database) {
    let conn = db.conn.lock().unwrap();
    assert_eq!(
        conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(!conn
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
}

#[test]
fn bundled_catalog_is_verified_and_production_startup_is_offline_idempotent() {
    let snapshot = bundled().unwrap();
    snapshot.validate().unwrap();
    let t = tempfile::tempdir().unwrap();
    let started = std::time::Instant::now();
    let state =
        crate::commands::AppBackendState::new(Database::open(&t.path().join("library")).unwrap());
    let (repos, entries) = marketplace_catalog_snapshot(&state.db).unwrap();
    assert_eq!(repos.len(), 4);
    assert_eq!(
        entries.len(),
        snapshot
            .repos
            .iter()
            .map(|r| r.entries.len())
            .sum::<usize>()
    );
    assert!(!entries.is_empty());
    assert!(entries
        .iter()
        .all(|e| e.package_hash.is_none() && !e.skill_md.is_empty() && !e.files.is_empty()));
    let ids = entries
        .iter()
        .map(|e| e.entry_id.clone())
        .collect::<Vec<_>>();
    seed_bundled_catalog(&state.db).unwrap();
    assert_eq!(
        ids,
        marketplace_catalog_snapshot(&state.db)
            .unwrap()
            .1
            .iter()
            .map(|e| e.entry_id.clone())
            .collect::<Vec<_>>()
    );
    assert!(repos
        .iter()
        .all(|r| r.data_origin.as_deref() == Some("bundled") && r.last_checked_at.is_none()));
    println!(
        "OFFLINE_CATALOG entries={} startup_ms={}",
        entries.len(),
        started.elapsed().as_millis()
    );
    integrity(&state.db);
}

#[test]
fn seed_respects_custom_repo_ids_disabled_deleted_and_live_empty() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let snapshot = fixture();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "UPDATE catalog_repos SET repo_id='custom-preserved' WHERE canonical_repo=?1",
            [CURATED_REPOS[0]],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_repos SET enabled=0 WHERE canonical_repo=?1",
            [CURATED_REPOS[1]],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_repos SET enabled=0,deleted_at='qa' WHERE canonical_repo=?1",
            [CURATED_REPOS[2]],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_repos SET indexed_commit=?1,updated_at='qa' WHERE canonical_repo=?2",
            params!["3".repeat(40), CURATED_REPOS[3]],
        )
        .unwrap();
    }
    seed_catalog(&db, &snapshot).unwrap();
    seed_catalog(&db, &snapshot).unwrap();
    let entries = marketplace_list_entries(&db, "", None, None).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT repo_id FROM catalog_entries", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "custom-preserved"
    );
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM catalog_repos", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        4
    );
    marketplace_remove_repo(&db, "custom-preserved").unwrap();
    restore_repo(
        &db.conn.lock().unwrap(),
        "restored-id",
        CURATED_REPOS[0],
        true,
        None,
        false,
    )
    .unwrap();
    seed_catalog(&db, &snapshot).unwrap();
    assert_eq!(
        marketplace_list_entries(&db, "", None, None).unwrap().len(),
        bundled().unwrap().repos.iter().find(|r|r.repo==CURATED_REPOS[0]).unwrap().entries.len()
    );
    // Restore now fills the real bundled floor immediately; a later seed must not overwrite it.
    assert_eq!(marketplace_list_repos(&db).unwrap().into_iter().find(|r|r.repo==CURATED_REPOS[0]).unwrap().repo_id,"custom-preserved");
    integrity(&db);
}

#[test]
fn seed_failure_rolls_back_entries_and_provenance_together() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER reject_catalog BEFORE UPDATE ON catalog_repos BEGIN SELECT RAISE(ABORT,'qa'); END").unwrap();
    assert!(seed_catalog(&db, &fixture()).is_err());
    let conn = db.conn.lock().unwrap();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM catalog_entries", [], |r| r
            .get::<_, usize>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM app_meta WHERE key GLOB 'catalog_cache_v1:*'",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn prune_fallback_is_source_atomic_pinned_and_never_revives_disabled_or_empty_sources() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let snapshot = fixture();
    seed_catalog(&db, &snapshot).unwrap();
    {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT repo_id FROM catalog_repos ORDER BY canonical_repo")
            .unwrap();
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        drop(stmt);
        for id in ids {
            let mut meta = state(&conn, &id).unwrap();
            meta.origin = "live".into();
            meta.commit_etag = Some("old-head".into());
            meta.last_checked_at = Some("2000-01-01T00:00:00Z".into());
            save_state(&conn, &id, &meta).unwrap();
        }
        conn.execute(
            "UPDATE catalog_repos SET enabled=0 WHERE canonical_repo=?1",
            [CURATED_REPOS[0]],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_repos SET enabled=0,deleted_at='qa' WHERE canonical_repo=?1",
            [CURATED_REPOS[1]],
        )
        .unwrap();
        conn.execute(
            "DELETE FROM catalog_entries WHERE canonical_repo=?1",
            [CURATED_REPOS[2]],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_repos SET entry_count=0 WHERE canonical_repo=?1",
            [CURATED_REPOS[2]],
        )
        .unwrap();
    }
    assert!(prune_with(&db, &snapshot, 1).unwrap() > 0);
    assert_eq!(prune_with(&db, &snapshot, 1).unwrap(), 0);
    seed_catalog(&db, &snapshot).unwrap();
    let (repos, entries) = marketplace_catalog_snapshot(&db).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].repo, CURATED_REPOS[3]);
    let remaining = repos.iter().find(|r| r.repo == CURATED_REPOS[3]).unwrap();
    assert_eq!(remaining.count, 1);
    assert_eq!(remaining.data_origin.as_deref(), Some("bundled"));
    assert!(remaining.last_checked_at.is_none());
    assert!(state(&db.conn.lock().unwrap(), &remaining.repo_id)
        .unwrap()
        .commit_etag
        .is_none());
    assert!(db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT etag IS NULL FROM catalog_repos WHERE canonical_repo=?1",
            [CURATED_REPOS[3]],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    drop(db);
    let reopened = Database::open(t.path()).unwrap();
    seed_catalog(&reopened, &snapshot).unwrap();
    assert_eq!(
        marketplace_list_entries(&reopened, "", None, None)
            .unwrap()
            .len(),
        1
    );
    integrity(&reopened);
}

#[test]
fn snapshot_rejects_secrets_duplicate_paths_and_metadata_tampering() {
    let good = fixture();
    good.validate().unwrap();
    let mut changed = good.clone();
    changed.repos[0].entries[0].description = "Forged".into();
    assert!(changed.validate().is_err());
    let mut changed = good.clone();
    changed.repos[0].entries[0].files.push("../outside".into());
    assert!(changed.validate().is_err());
    let mut changed = good.clone();
    let e = changed.repos[0].entries[0].clone();
    changed.repos[0].entries.push(e);
    assert!(changed.validate().is_err());
    let mut changed = good;
    changed.repos[0].entries[0]
        .skill_md
        .push_str("\nAKIAIOSFODNN7EXAMPLE\n");
    assert!(changed.validate().is_err());
}

struct Server {
    config: GitHubConfig,
    phase: Arc<AtomicUsize>,
    paths: Arc<Mutex<Vec<String>>>,
    hold: Arc<AtomicBool>,
    hold_commit: Arc<AtomicBool>,
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

fn repair_seed_skill(db: &Database, slug: &str) -> (String, String) {
    let stage = tempfile::tempdir().unwrap();
    std::fs::write(stage.path().join("SKILL.md"), format!("---\nname: {slug}\ndescription: Original description\n---\n\nOriginal body\n")).unwrap();
    let stored = db.cas().unwrap().store_package(stage.path(), false).unwrap();
    let uuid = uuid::Uuid::new_v4().to_string();
    let conn = db.conn.lock().unwrap();
    crate::services::library::store_package_metadata_tx(&conn, &stored).unwrap();
    conn.execute("INSERT INTO skills(skill_uuid,display_name,description_override,group_uuid,slug,package_hash,revision,state,created_at,updated_at) VALUES (?1,'My label','My override',?2,?3,?4,1,'active','2026-12-19T00:00:00Z','2026-12-19T00:00:00Z')",params![uuid,crate::core::models::UNGROUPED_UUID,slug,stored.package_hash]).unwrap();
    (uuid, stored.package_hash)
}

fn repair_download_request() -> MarketplaceDownloadRequest {
    MarketplaceDownloadRequest { repo:"qa/catalog".into(),path:"skills/catalog-qa".into(),commit_sha:"1".repeat(40),files:vec!["SKILL.md".into()],license:"MIT".into(),requirements:String::new(),group_uuid:None,accept_review_risk:false,conflict_action:None,git_ref:Some("main".into()),target_skill_uuid:None }
}

#[tokio::test]
async fn repair_ag01_replace_renamed_package_preserves_identity_and_backup_restore() {
    let dir=tempfile::tempdir().unwrap(); let db=Database::open(&dir.path().join("library")).unwrap();
    let (id,old_hash)=repair_seed_skill(&db,"old-slug"); let server=server().await;
    let mut req=repair_download_request();req.target_skill_uuid=Some(id.clone());req.conflict_action=Some("replace".into());
    let skill=marketplace_download(&db,req,Some(server.config)).await.unwrap();
    assert_eq!(skill.skill_uuid,id);assert_ne!(skill.package_hash,old_hash);
    let conn=db.conn.lock().unwrap();
    let row:(String,String,String)=conn.query_row("SELECT slug,display_name,description_override FROM skills WHERE skill_uuid=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(row,("catalog-qa".into(),"My label".into(),"My override".into()));drop(conn);
    let (zip,_)=crate::services::transfer::create_local_backup(&db,&dir.path().join("exports").to_string_lossy(),"ag01").unwrap();
    let other=Database::open(&dir.path().join("restored")).unwrap();
    crate::services::transfer::restore_local_backup(&other,&zip.to_string_lossy(),"merge").unwrap();
    integrity(&db);integrity(&other);
}

#[tokio::test]
async fn repair_ag02_deleted_group_is_validation_and_does_not_publish() {
    let dir=tempfile::tempdir().unwrap();let db=Database::open(&dir.path().join("library")).unwrap();let server=server().await;
    db.conn.lock().unwrap().execute("INSERT INTO groups(group_uuid,name,normalized_name,sort_order,is_system,revision,updated_at,deleted_at) VALUES ('deleted-qa','Deleted','deleted',1,0,1,'2026-12-19T00:00:00Z','2026-12-19T00:00:00Z')",[]).unwrap();
    let mut req=repair_download_request();req.group_uuid=Some("deleted-qa".into());
    let result=marketplace_download(&db,req,Some(server.config)).await;
    assert!(result.is_err(),"must not publish into a deleted group");
    assert_eq!(db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM skills",[],|r|r.get::<_,i64>(0)).unwrap(),0);integrity(&db);
}

#[tokio::test]
async fn repair_ag03_slug_collision_replace_has_verified_backup() {
    let dir=tempfile::tempdir().unwrap();let db=Database::open(&dir.path().join("library")).unwrap();
    let (id,_)=repair_seed_skill(&db,"catalog-qa");let server=server().await;
    let mut req=repair_download_request();req.conflict_action=Some("replace".into());
    let result=marketplace_download(&db,req,Some(server.config)).await.unwrap();assert_eq!(result.skill_uuid,id);
    let count=db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM local_backups",[],|r|r.get::<_,i64>(0)).unwrap();
    assert_eq!(count,1,"collision replacement must preserve one old backup");integrity(&db);
}

async fn server() -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let phase = Arc::new(AtomicUsize::new(1));
    let paths = Arc::new(Mutex::new(vec![]));
    let hold = Arc::new(AtomicBool::new(false));
    let hold_commit = Arc::new(AtomicBool::new(false));
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let (p, history, blocked, signal, resume) = (
        phase.clone(),
        paths.clone(),
        hold.clone(),
        entered.clone(),
        release.clone(),
    );
    let commit_blocked = hold_commit.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let (p, history, blocked, signal, resume) = (
                p.clone(),
                history.clone(),
                blocked.clone(),
                signal.clone(),
                resume.clone(),
            );
            let commit_blocked = commit_blocked.clone();
            tokio::spawn(async move {
                let mut request = vec![];
                let mut buf = [0; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    request.extend_from_slice(&buf[..n]);
                    if request.len() > 32768 {
                        return;
                    }
                }
                let request = String::from_utf8_lossy(&request);
                let path = request
                    .lines()
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .to_string();
                history.lock().unwrap().push(path.clone());
                let phase = p.load(Ordering::SeqCst);
                let sha = phase.to_string().repeat(40);
                let etag = format!("\"head-{phase}\"");
                let (status, body) = if path.starts_with("/search/repositories?") {
                    (200,serde_json::json!({"total_count":1,"incomplete_results":false,"items":[{"full_name":"qa/catalog"}]}).to_string())
                } else if path == "/repos/qa/catalog" {
                    (
                        200,
                        serde_json::json!({"private":phase==99,"visibility":if phase==99{"private"}else{"public"},"default_branch":"main","license":{"spdx_id":"MIT"}})
                            .to_string(),
                    )
                } else if path == "/repos/qa/catalog/commits/main" {
                    if commit_blocked.load(Ordering::SeqCst) {
                        signal.notify_one();
                        resume.notified().await;
                    }
                    if request
                        .to_ascii_lowercase()
                        .contains(&format!("if-none-match: {etag}"))
                    {
                        (304, String::new())
                    } else {
                        (200, serde_json::json!({"sha":sha}).to_string())
                    }
                } else if path.starts_with("/repos/qa/catalog/git/trees/") {
                    let mut files = vec![
                        serde_json::json!({"path":"skills/catalog-qa/SKILL.md","type":"blob","sha":"a".repeat(40),"size":80}),
                    ];
                    if phase==5 {
                        files=(0..566).map(|i|serde_json::json!({"path":format!("skills/catalog-qa-{i:03}/SKILL.md"),"type":"blob","sha":"a".repeat(40),"size":80})).collect();
                    }
                    if phase > 1 && phase!=5 {
                        files.push(serde_json::json!({"path":"skills/catalog-qa/tool.py","type":"blob","sha":"b".repeat(40),"size":10}));
                    }
                    (
                        200,
                        serde_json::json!({"sha":"f".repeat(40),"truncated":phase==6 && path.contains("recursive=1"),"tree":files})
                            .to_string(),
                    )
                } else if path.starts_with("/raw/qa/catalog/") && path.ends_with("/SKILL.md") {
                    if blocked.load(Ordering::SeqCst) {
                        signal.notify_one();
                        resume.notified().await;
                    }
                    (
                        200,
                        "---\nname: catalog-qa\ndescription: Catalog QA\n---\n\nSafe body\n".into(),
                    )
                } else {
                    (404, "{}".into())
                };
                let header=format!("HTTP/1.1 {status} response\r\nContent-Type: application/json\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
                let _ = stream.write_all(header.as_bytes()).await;
                let _ = stream.write_all(body.as_bytes()).await;
            });
        }
    });
    Server {
        config: GitHubConfig {
            api_base: base.clone(),
            raw_base: format!("{base}/raw"),
        },
        phase,
        paths,
        hold,
        hold_commit,
        entered,
        release,
    }
}

#[tokio::test]
async fn live_commit_etag_and_blob_reuse_keep_identity_and_invalidate_only_unverified_package_hash()
{
    let server = server().await;
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    let original = marketplace_list_entries(&db, "", None, Some("qa/catalog"))
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(original.commit_sha, "1".repeat(40));
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE catalog_entries SET package_hash=?1 WHERE entry_id=?2",
            params!["c".repeat(64), original.entry_id],
        )
        .unwrap();
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    let same = marketplace_list_entries(&db, "", None, Some("qa/catalog"))
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(same.package_hash, Some("c".repeat(64)));
    assert_eq!(same.entry_id, original.entry_id);
    server.phase.store(2, Ordering::SeqCst);
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    let changed = marketplace_list_entries(&db, "", None, Some("qa/catalog"))
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(changed.commit_sha, "2".repeat(40));
    assert_eq!(changed.entry_id, original.entry_id);
    assert_eq!(changed.package_hash, None);
    assert_eq!(changed.risk, "review");
    assert!(changed.files.iter().any(|s| s == "tool.py"));
    let paths = server.paths.lock().unwrap();
    assert_eq!(paths.iter().filter(|p| p.starts_with("/raw/")).count(), 1);
    assert_eq!(
        paths.iter().filter(|p| p.contains("/git/trees/")).count(),
        2
    );
    drop(paths);
    // Pruning back to an older bundled commit must clear the live HEAD ETag.
    let mut fallback = fixture();
    fallback.repos[0].repo = "qa/catalog".into();
    // Expire both the content and its last successful verification.
    expire_catalog(&db, &repo.repo_id);
    assert!(prune_with(&db, &fallback, 1).unwrap() > 0);
    assert_eq!(
        marketplace_list_entries(&db, "", None, Some("qa/catalog")).unwrap()[0].commit_sha,
        "1".repeat(40)
    );
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    assert_eq!(
        marketplace_list_entries(&db, "", None, Some("qa/catalog")).unwrap()[0].commit_sha,
        "2".repeat(40)
    );
    integrity(&db);
}

#[tokio::test]
async fn source_revision_change_while_network_waits_rejects_late_publication() {
    let server = server().await;
    server.hold.store(true, Ordering::SeqCst);
    let t = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(t.path()).unwrap());
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    let (worker_db, config, id) = (db.clone(), server.config.clone(), repo.repo_id.clone());
    let worker = tokio::spawn(async move {
        marketplace_refresh_index(&worker_db, Some(&id), Some(config)).await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), server.entered.notified())
        .await
        .unwrap();
    marketplace_toggle_repo(&db, &repo.repo_id, false).unwrap();
    marketplace_toggle_repo(&db, &repo.repo_id, true).unwrap();
    server.release.notify_one();
    worker.await.unwrap().unwrap();
    assert!(marketplace_list_entries(&db, "", None, None)
        .unwrap()
        .is_empty());
    assert!(state(&db.conn.lock().unwrap(), &repo.repo_id)
        .unwrap()
        .last_checked_at
        .is_none());
    integrity(&db);
}

#[tokio::test]
async fn suspended_catalog_releases_dataset_and_move_cancels_old_result() {
    let server = server().await;
    server.hold.store(true, Ordering::SeqCst);
    let t = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(&t.path().join("old")).unwrap());
    let ops = Arc::new(OperationManager::new());
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    let (worker_db, worker_ops, config, id) = (
        db.clone(),
        ops.clone(),
        server.config.clone(),
        repo.repo_id.clone(),
    );
    let worker = tokio::spawn(async move {
        worker_ops
            .cloud_scope(marketplace_refresh_index(
                &worker_db,
                Some(&id),
                Some(config),
            ))
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), server.entered.notified())
        .await
        .unwrap();
    let writer = ops
        .dataset_lock
        .try_write()
        .expect("HTTP wait must not retain dataset lock");
    ops.invalidate_cloud();
    let moved = t.path().join("moved");
    super::transfer::migrate_storage_root(&db, &moved.to_string_lossy()).unwrap();
    drop(writer);
    server.release.notify_one();
    assert_eq!(worker.await.unwrap().unwrap_err().code, "CANCELLED");
    assert_eq!(db.root_path(), moved.canonicalize().unwrap());
    assert!(marketplace_list_entries(&db, "", None, None)
        .unwrap()
        .is_empty());
    integrity(&db);
}

#[test]
fn restore_source_configuration_advances_revision_only_on_change() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    let conn = db.conn.lock().unwrap();
    let revision = || {
        conn.query_row(
            "SELECT revision FROM catalog_repos WHERE repo_id=?1",
            [&repo.repo_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    let before = revision();
    restore_repo(&conn, "different-id", "qa/catalog", true, None, false).unwrap();
    assert_eq!(revision(), before);
    restore_repo(&conn, "different-id", "qa/catalog", false, None, false).unwrap();
    assert_eq!(revision(), before + 1);
    restore_repo(&conn, "different-id", "qa/catalog", true, None, false).unwrap();
    assert_eq!(revision(), before + 2);
}

#[test]
fn catalog_readback_counts_and_entries_share_a_sqlite_snapshot() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    let path = t.path().join("skill_manager.db");
    let id = repo.repo_id.clone();
    let worker = std::thread::spawn(move || {
        let mut conn = rusqlite::Connection::open(path).unwrap();
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        for n in 0..30 {
            let tx = conn.transaction().unwrap();
            let mut entries = fixture().repos.remove(0).entries;
            if n % 2 == 0 {
                let mut second = entries[0].clone();
                second.path = "skills/second".into();
                entries.push(second);
            }
            write_entries(&tx, &id, "qa/catalog", &"1".repeat(40), "qa", &entries).unwrap();
            tx.execute(
                "UPDATE catalog_repos SET entry_count=?1 WHERE repo_id=?2",
                params![entries.len(), id],
            )
            .unwrap();
            tx.commit().unwrap();
        }
    });
    for _ in 0..30 {
        let (repos, entries) = marketplace_catalog_snapshot(&db).unwrap();
        assert_eq!(
            repos
                .iter()
                .filter(|r| r.enabled)
                .map(|r| r.count)
                .sum::<usize>(),
            entries.len()
        );
    }
    worker.join().unwrap();
    integrity(&db);
}

fn expire_catalog(db: &Database, id: &str) {
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "UPDATE catalog_entries SET updated_at='2000-01-01T00:00:00Z' WHERE repo_id=?1",
        [id],
    )
    .unwrap();
    let mut meta = state(&conn, id).unwrap();
    meta.last_checked_at = Some("2000-01-01T00:00:00Z".into());
    save_state(&conn, id, &meta).unwrap();
}

#[tokio::test]
async fn cache_fix_r1_successful_304_keeps_old_content_fresh_for_prune() {
    let server = server().await;
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    expire_catalog(&db, &repo.repo_id);
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    assert_eq!(
        prune_with(&db, &fixture(), 1).unwrap(),
        0,
        "A just-verified cache is not expired content"
    );
    assert_eq!(
        marketplace_list_entries(&db, "", None, None).unwrap().len(),
        1
    );
    let conn = db.conn.lock().unwrap();
    let content_date: String = conn
        .query_row(
            "SELECT updated_at FROM catalog_entries WHERE repo_id=?1",
            [&repo.repo_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(content_date, "2000-01-01T00:00:00Z");
}

#[tokio::test]
async fn cache_fix_r1_eviction_resets_unusable_metadata_but_preserves_active_rate_limit() {
    let server = server().await;
    for rate in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let db = Database::open(t.path()).unwrap();
        let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
        marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
            .await
            .unwrap();
        expire_catalog(&db, &repo.repo_id);
        let deadline = (chrono::Utc::now() + chrono::Duration::hours(24)).to_rfc3339();
        {
            let conn = db.conn.lock().unwrap();
            let mut meta = state(&conn, &repo.repo_id).unwrap();
            meta.next_refresh_at = Some(deadline.clone());
            meta.last_error_code = rate.then(|| "RATE_LIMITED".into());
            save_state(&conn, &repo.repo_id, &meta).unwrap();
        }
        assert_eq!(prune_with(&db, &fixture(), 1).unwrap(), 1);
        let conn = db.conn.lock().unwrap();
        let meta = state(&conn, &repo.repo_id).unwrap();
        assert!(!meta.complete);
        assert_eq!(meta.origin, "pruned");
        assert!(
            meta.last_checked_at.is_none()
                && meta.commit_etag.is_none()
                && meta.reference.is_none()
                && meta.md_blobs.is_empty()
        );
        assert_eq!(meta.next_refresh_at, rate.then(|| deadline.clone()));
        assert_eq!(meta.last_error_code, rate.then(|| "RATE_LIMITED".into()));
        drop(conn);
        integrity(&db);
    }
}

#[tokio::test]
async fn cache_fix_r2_304_rechecks_representation_after_eviction_or_same_commit_fallback() {
    for fallback in [false, true] {
        let server = server().await;
        let t = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(t.path()).unwrap());
        seed_catalog(&db, &fixture()).unwrap();
        let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
        marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
            .await
            .unwrap();
        expire_catalog(&db, &repo.repo_id);
        server.hold_commit.store(true, Ordering::SeqCst);
        let (worker_db, config, id) = (db.clone(), server.config.clone(), repo.repo_id.clone());
        let ops = Arc::new(OperationManager::new());
        let worker_ops = ops.clone();
        let worker = tokio::spawn(async move {
            worker_ops
                .cloud_scope(marketplace_refresh_index(
                    &worker_db,
                    Some(&id),
                    Some(config),
                ))
                .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), server.entered.notified())
            .await
            .unwrap();
        let mut snapshot = fixture();
        if fallback {
            snapshot.repos[0].repo = "qa/catalog".into();
        }
        assert_eq!(prune_with(&db, &snapshot, 1).unwrap(), 1);
        server.hold_commit.store(false, Ordering::SeqCst);
        server.release.notify_one();
        worker.await.unwrap().unwrap();
        let (repos, entries) = marketplace_catalog_snapshot(&db).unwrap();
        let current = repos.iter().find(|r| r.repo_id == repo.repo_id).unwrap();
        assert_eq!(
            current.count, 1,
            "304 cannot verify a cache removed while HTTP waited"
        );
        assert_eq!(entries.iter().filter(|e| e.repo == "qa/catalog").count(), 1);
        assert_eq!(
            current.data_origin.as_deref(),
            Some("live")
        );
        assert!(current.last_checked_at.is_some());
        let requests = server.paths.lock().unwrap();
        assert_eq!(
            requests.iter().filter(|p| p.contains("/commits/")).count(),
            3,
            "Only this source is retried once"
        );
        drop(requests);
        integrity(&db);
    }
}

#[tokio::test]
async fn cache_fix_r2_second_cache_change_is_not_success_and_keeps_current_provenance() {
    let server = server().await;
    let t = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(t.path()).unwrap());
    seed_catalog(&db, &fixture()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    expire_catalog(&db, &repo.repo_id);
    server.hold_commit.store(true, Ordering::SeqCst);
    let (worker_db, config, id) = (db.clone(), server.config.clone(), repo.repo_id.clone());
    let worker = tokio::spawn(async move {
        marketplace_refresh_index(&worker_db, Some(&id), Some(config)).await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), server.entered.notified())
        .await
        .unwrap();
    assert_eq!(prune_with(&db, &fixture(), 1).unwrap(), 1);
    server.release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(5), server.entered.notified())
        .await
        .unwrap();
    let mut fallback = fixture();
    fallback.repos[0].repo = "qa/catalog".into();
    seed_catalog(&db, &fallback).unwrap();
    server.hold_commit.store(false, Ordering::SeqCst);
    server.release.notify_one();
    assert_eq!(
        worker.await.unwrap().unwrap_err().code,
        "CATALOG_CACHE_CHANGED"
    );
    let conn = db.conn.lock().unwrap();
    let meta = state(&conn, &repo.repo_id).unwrap();
    assert_eq!(meta.origin, "bundled");
    assert!(meta.last_checked_at.is_none());
    assert!(meta.next_refresh_at.is_none());
    assert!(meta.snapshot_version.is_some());
    assert!(meta.last_error_code.is_none());
    drop(conn);
    assert_eq!(
        server
            .paths
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.contains("/commits/"))
            .count(),
        3
    );
    integrity(&db);
}

#[test]
fn cache_fix_reconciliation_is_atomic_idempotent_and_preserves_entries_hash_and_source_config() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let snapshot = fixture();
    seed_catalog(&db, &snapshot).unwrap();
    let id = marketplace_list_repos(&db)
        .unwrap()
        .into_iter()
        .find(|r| r.repo == CURATED_REPOS[0])
        .unwrap()
        .repo_id;
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM app_meta WHERE key='catalog_cache_prune_fix_v1'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_entries SET package_hash=?1 WHERE repo_id=?2",
            params!["c".repeat(64), id],
        )
        .unwrap();
        let mut meta = state(&conn, &id).unwrap();
        meta.origin = "live".into();
        meta.last_checked_at = Some(chrono::Utc::now().to_rfc3339());
        meta.next_refresh_at =
            Some((chrono::Utc::now() + chrono::Duration::hours(24)).to_rfc3339());
        meta.commit_etag = Some("wrong-live-head".into());
        meta.reference = Some("main".into());
        save_state(&conn, &id, &meta).unwrap();
        conn.execute_batch("CREATE TEMP TRIGGER reject_repair BEFORE UPDATE ON app_meta WHEN NEW.key GLOB 'catalog_cache_v1:*' BEGIN SELECT RAISE(ABORT,'repair QA failure'); END;").unwrap();
    }
    assert!(
        seed_catalog(&db, &snapshot).is_err(),
        "Metadata repair failure must roll back its marker"
    );
    assert!(db.get_meta("catalog_cache_prune_fix_v1").unwrap().is_none());
    db.conn
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_repair")
        .unwrap();
    seed_catalog(&db, &snapshot).unwrap();
    let conn = db.conn.lock().unwrap();
    let mut meta = state(&conn, &id).unwrap();
    assert!(meta.complete);
    assert!(
        meta.last_checked_at.is_none()
            && meta.next_refresh_at.is_none()
            && meta.commit_etag.is_none()
            && meta.md_blobs.is_empty()
    );
    let entry:(String,String,i64)=conn.query_row("SELECT ce.skill_md_cache,ce.package_hash,cr.revision FROM catalog_entries ce JOIN catalog_repos cr ON cr.repo_id=ce.repo_id WHERE ce.repo_id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(entry.0, snapshot.repos[0].entries[0].skill_md);
    assert_eq!(entry.1, "c".repeat(64));
    meta.last_checked_at = Some(chrono::Utc::now().to_rfc3339());
    save_state(&conn, &id, &meta).unwrap();
    let date = meta.last_checked_at.clone();
    drop(conn);
    seed_catalog(&db, &snapshot).unwrap();
    assert_eq!(
        state(&db.conn.lock().unwrap(), &id)
            .unwrap()
            .last_checked_at,
        date
    );
    integrity(&db);
}

#[test]
fn cache_fix_freshness_dates_and_expired_rate_limits_are_conservative() {
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-17T12:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let mut meta = CatalogState::default();
    assert!(cache_freshness(&meta, "invalid", now).is_none());
    meta.last_checked_at = Some("2026-12-18T12:00:00Z".into());
    assert_eq!(
        cache_freshness(&meta, "2000-01-01T00:00:00Z", now)
            .unwrap()
            .to_rfc3339(),
        "2000-01-01T00:00:00+00:00"
    );
    meta.last_checked_at = Some("2026-12-17T11:59:00Z".into());
    assert_eq!(
        cache_freshness(&meta, "2000-01-01T00:00:00Z", now)
            .unwrap()
            .timestamp(),
        now.timestamp() - 60
    );
    meta.last_error_code = Some("RATE_LIMITED".into());
    for date in ["invalid", "2026-12-17T11:59:00Z", "2026-12-17T12:00:00Z"] {
        meta.next_refresh_at = Some(date.into());
        assert!(meta.rate_limit_deadline(now).is_none());
    }
    meta.next_refresh_at = Some("2026-12-17T12:01:00Z".into());
    assert!(meta.rate_limit_deadline(now).is_some());
}

#[tokio::test]
async fn cache_fix_legacy_blob_map_cannot_relabel_bundled_markdown_as_new_live_commit() {
    let server = server().await;
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    seed_catalog(&db, &fixture()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    let old = marketplace_list_entries(&db, "", None, Some("qa/catalog"))
        .unwrap()
        .remove(0);
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM app_meta WHERE key='catalog_cache_prune_fix_v1'",
            [],
        )
        .unwrap();
        conn.execute("UPDATE catalog_entries SET skill_md_cache=replace(skill_md_cache,'Safe body','Old bundled body'),package_hash=?1 WHERE repo_id=?2",params!["c".repeat(64),repo.repo_id]).unwrap();
        let mut meta = state(&conn, &repo.repo_id).unwrap();
        meta.commit_etag = Some("\"head-2\"".into());
        save_state(&conn, &repo.repo_id, &meta).unwrap();
    }
    seed_catalog(&db, &fixture()).unwrap();
    assert_eq!(
        marketplace_list_entries(&db, "", None, Some("qa/catalog")).unwrap()[0].package_hash,
        Some("c".repeat(64))
    );
    server.phase.store(2, Ordering::SeqCst);
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    let current = marketplace_list_entries(&db, "", None, Some("qa/catalog"))
        .unwrap()
        .remove(0);
    assert_eq!(current.entry_id, old.entry_id);
    assert_eq!(current.commit_sha, "2".repeat(40));
    assert!(
        current.skill_md.contains("Safe body") && !current.skill_md.contains("Old bundled body")
    );
    assert_eq!(
        server
            .paths
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.starts_with("/raw/"))
            .count(),
        2
    );
    let checked = state(&db.conn.lock().unwrap(), &repo.repo_id)
        .unwrap()
        .last_checked_at;
    seed_catalog(&db, &fixture()).unwrap();
    assert_eq!(
        state(&db.conn.lock().unwrap(), &repo.repo_id)
            .unwrap()
            .last_checked_at,
        checked
    );
    integrity(&db);
}

#[test]
fn cache_fix_repair_preserves_live_empty_disabled_sources_and_rate_deadlines() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let snapshot = fixture();
    seed_catalog(&db, &snapshot).unwrap();
    let repo = marketplace_add_repo(&db, "qa/evicted").unwrap();
    let empty = marketplace_add_repo(&db, "qa/empty").unwrap();
    let deadline = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM app_meta WHERE key='catalog_cache_prune_fix_v1'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE catalog_repos SET enabled=0 WHERE repo_id=?1",
            [&repo.repo_id],
        )
        .unwrap();
        let mut meta = CatalogState {
            origin: "live".into(),
            complete: true,
            commit_etag: Some("wrong".into()),
            last_checked_at: Some(chrono::Utc::now().to_rfc3339()),
            next_refresh_at: Some(deadline.clone()),
            last_error_code: Some("RATE_LIMITED".into()),
            ..Default::default()
        };
        save_state(&conn, &repo.repo_id, &meta).unwrap();
        conn.execute(
            "UPDATE catalog_repos SET indexed_commit=?1 WHERE repo_id=?2",
            params!["1".repeat(40), empty.repo_id],
        )
        .unwrap();
        meta.origin = "live_empty".into();
        meta.last_error_code = None;
        save_state(&conn, &empty.repo_id, &meta).unwrap();
    }
    seed_catalog(&db, &snapshot).unwrap();
    let conn = db.conn.lock().unwrap();
    let reset = state(&conn, &repo.repo_id).unwrap();
    assert!(!reset.complete && reset.last_checked_at.is_none());
    assert_eq!(reset.origin, "pruned");
    assert_eq!(reset.last_error_code.as_deref(), Some("RATE_LIMITED"));
    assert_eq!(reset.next_refresh_at, Some(deadline));
    assert!(!conn
        .query_row(
            "SELECT enabled FROM catalog_repos WHERE repo_id=?1",
            [&repo.repo_id],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    let kept = state(&conn, &empty.repo_id).unwrap();
    assert!(kept.complete);
    assert_eq!(kept.origin, "live_empty");
    drop(conn);
    integrity(&db);
}

#[tokio::test]
async fn cache_fix_publication_sql_failure_keeps_old_entries_hash_and_verification() {
    let server = server().await;
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    let repo = marketplace_add_repo(&db, "qa/catalog").unwrap();
    marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
        .await
        .unwrap();
    let old_checked = state(&db.conn.lock().unwrap(), &repo.repo_id)
        .unwrap()
        .last_checked_at;
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE catalog_entries SET package_hash=?1 WHERE repo_id=?2",
            params!["c".repeat(64), repo.repo_id],
        )
        .unwrap();
    db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER fail_publication BEFORE UPDATE ON catalog_repos WHEN NEW.index_state='Đã cập nhật' BEGIN SELECT RAISE(ABORT,'publication failure'); END;").unwrap();
    server.phase.store(2, Ordering::SeqCst);
    assert!(
        marketplace_refresh_index(&db, Some(&repo.repo_id), Some(server.config.clone()))
            .await
            .is_err()
    );
    let entry = marketplace_list_entries(&db, "", None, Some("qa/catalog"))
        .unwrap()
        .remove(0);
    assert_eq!(entry.commit_sha, "1".repeat(40));
    assert_eq!(entry.package_hash, Some("c".repeat(64)));
    assert!(!entry.files.iter().any(|p| p == "tool.py"));
    assert_eq!(
        state(&db.conn.lock().unwrap(), &repo.repo_id)
            .unwrap()
            .last_checked_at,
        old_checked
    );
    integrity(&db);
}

#[tokio::test]
async fn system_consistency_legacy_complete_same_commit_still_indexes_live_once(){
    let server=server().await;let t=tempfile::tempdir().unwrap();let db=Database::open(t.path()).unwrap();let repo=marketplace_add_repo(&db,"qa/catalog").unwrap();
    marketplace_refresh_index(&db,Some(&repo.repo_id),Some(server.config.clone())).await.unwrap();
    {let conn=db.conn.lock().unwrap();let mut meta=state(&conn,&repo.repo_id).unwrap();meta.live_index_complete=false;save_state(&conn,&repo.repo_id,&meta).unwrap();}
    server.paths.lock().unwrap().clear();
    marketplace_refresh_index(&db,Some(&repo.repo_id),Some(server.config.clone())).await.unwrap();
    assert!(server.paths.lock().unwrap().iter().any(|p|p.contains("/git/trees/")));
    assert!(!marketplace_list_repos(&db).unwrap().iter().find(|r|r.repo_id==repo.repo_id).unwrap().needs_live_index);
    server.paths.lock().unwrap().clear();marketplace_refresh_index(&db,Some(&repo.repo_id),Some(server.config.clone())).await.unwrap();
    assert!(!server.paths.lock().unwrap().iter().any(|p|p.contains("/git/trees/")));integrity(&db);
}
#[tokio::test]
async fn system_consistency_public_discovery_pins_content_without_subscribing(){
    let server=server().await;let t=tempfile::tempdir().unwrap();let db=Database::open(t.path()).unwrap();
    let before=marketplace_list_repos(&db).unwrap().len();let result=marketplace_discover(&db,"system-consistency-catalog-qa",1,Some(server.config.clone())).await.unwrap();
    assert_eq!(result.checked,1);assert!(!result.paused);assert_eq!(result.entries.len(),1);assert_eq!(result.entries[0].commit_sha,"1".repeat(40));assert!(result.entries[0].skill_md.is_empty());
    let detail=marketplace_discovery_detail(&db,&result.entries[0].key,&result.entries[0].commit_sha,Some(server.config.clone())).await.unwrap();assert!(detail.skill_md.contains("Safe body"));assert!(detail.files.iter().any(|p|p=="SKILL.md"));
    assert_eq!(marketplace_list_repos(&db).unwrap().len(),before);assert_eq!(db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM skills",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    let paths=server.paths.lock().unwrap().len();marketplace_discover(&db,"system-consistency-catalog-qa",1,Some(server.config.clone())).await.unwrap();assert_eq!(server.paths.lock().unwrap().len(),paths);integrity(&db);
}

#[tokio::test]
async fn system_consistency_all_candidates_replace_filtered_snapshot_at_same_commit(){
    let server=server().await;server.phase.store(5,Ordering::SeqCst);
    let t=tempfile::tempdir().unwrap();let db=Database::open(t.path()).unwrap();let repo=marketplace_add_repo(&db,"qa/catalog").unwrap();
    {let mut conn=db.conn.lock().unwrap();let tx=conn.transaction().unwrap();
        let md="---\nname: catalog-qa\ndescription: Catalog QA\n---\n\nSafe body\n";
        let entries=(0..131).map(|i|entry_from_md(&format!("skills/catalog-qa-{i:03}"),md,vec!["SKILL.md".into()],"MIT",Some("a".repeat(40))).unwrap()).collect::<Vec<_>>();
        write_entries(&tx,&repo.repo_id,"qa/catalog",&"5".repeat(40),"2000-01-01T00:00:00Z",&entries).unwrap();
        tx.execute("UPDATE catalog_repos SET indexed_commit=?1,entry_count=131 WHERE repo_id=?2",params!["5".repeat(40),repo.repo_id]).unwrap();
        let mut meta=CatalogState{origin:"bundled".into(),complete:true,..Default::default()};meta.md_blobs=entries.iter().map(|e|(e.path.clone(),"a".repeat(40))).collect();save_state(&tx,&repo.repo_id,&meta).unwrap();tx.commit().unwrap();
    }
    marketplace_refresh_index(&db,Some(&repo.repo_id),Some(server.config.clone())).await.unwrap();
    let entries=marketplace_list_entries(&db,"",None,Some("qa/catalog")).unwrap();assert_eq!(entries.len(),566);
    assert_eq!(server.paths.lock().unwrap().iter().filter(|p|p.starts_with("/raw/")).count(),435);
    assert!(!marketplace_list_repos(&db).unwrap().iter().find(|r|r.repo_id==repo.repo_id).unwrap().needs_live_index);integrity(&db);
}

#[tokio::test]
async fn ag_16_inspect_truncated_tree_uses_pinned_non_recursive_fallback() {
    let t=tempfile::tempdir().unwrap();let db=Database::open(&t.path().join("library")).unwrap();let server=server().await;server.phase.store(6,Ordering::SeqCst);
    let entry=marketplace_inspect_url(&db,"https://github.com/qa/catalog/tree/main/skills/catalog-qa",Some(server.config.clone())).await.unwrap();
    assert_eq!(entry.commit_sha,"6".repeat(40));assert!(entry.files.contains(&"SKILL.md".into()));
    let paths=server.paths.lock().unwrap();assert!(paths.iter().any(|p|p==&format!("/repos/qa/catalog/git/trees/{}","6".repeat(40))));
}


#[tokio::test]
async fn automatic_refresh_skips_fresh_sources_but_manual_still_checks_etag() {
    let t = tempfile::tempdir().unwrap();
    let db = Database::open(t.path()).unwrap();
    db.conn.lock().unwrap().execute("UPDATE catalog_repos SET enabled=0", []).unwrap();
    let server = server().await;
    let fresh = marketplace_add_repo(&db, "qa/catalog").unwrap();
    marketplace_refresh_index(&db, Some(&fresh.repo_id), Some(server.config.clone())).await.unwrap();
    let due = marketplace_add_repo(&db, "qa/due").unwrap();
    server.paths.lock().unwrap().clear();
    assert!(marketplace_refresh_index_mode(&db, None, Some(server.config.clone()), true).await.is_err());
    assert_eq!(*server.paths.lock().unwrap(), vec!["/repos/qa/due"]);
    server.paths.lock().unwrap().clear();
    marketplace_refresh_index_mode(&db, Some(&fresh.repo_id), Some(server.config.clone()), false).await.unwrap();
    assert_eq!(*server.paths.lock().unwrap(), vec!["/repos/qa/catalog", "/repos/qa/catalog/commits/main"]);
    assert_ne!(due.repo_id, fresh.repo_id);
    integrity(&db);
}


#[tokio::test]
async fn private_repository_is_rejected_before_tree_or_content_and_keeps_catalog() {
    let t=tempfile::tempdir().unwrap(); let db=Database::open(t.path()).unwrap();
    db.conn.lock().unwrap().execute("UPDATE catalog_repos SET enabled=0",[]).unwrap();
    let server=server().await;
    let repo=marketplace_add_repo(&db,"qa/catalog").unwrap();
    marketplace_refresh_index(&db,Some(&repo.repo_id),Some(server.config.clone())).await.unwrap();
    let before=marketplace_list_entries(&db,"",None,None).unwrap().into_iter().map(|e|(e.entry_id,e.commit_sha)).collect::<Vec<_>>();
    server.paths.lock().unwrap().clear(); server.phase.store(99,Ordering::SeqCst);
    assert!(marketplace_refresh_index(&db,Some(&repo.repo_id),Some(server.config.clone())).await.is_err());
    assert_eq!(*server.paths.lock().unwrap(),vec!["/repos/qa/catalog"]);
    let after=marketplace_list_entries(&db,"",None,None).unwrap().into_iter().map(|e|(e.entry_id,e.commit_sha)).collect::<Vec<_>>();
    assert_eq!(before,after); integrity(&db);
}
