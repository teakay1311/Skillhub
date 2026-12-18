//! One-time, offline migration. Never replay an old provider's publishing journal.
use super::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

#[cfg(test)]
thread_local! {static BEFORE_ROOT_GATE:std::cell::RefCell<Option<Box<dyn FnOnce(&Path)>>> = std::cell::RefCell::new(None);}

fn recovery_copy(root: &Path) -> AppResult<PathBuf> {
    let parent = root
        .parent()
        .ok_or_else(|| AppError::validation("Không xác định được nơi sao lưu kho."))?;
    let entries = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::internal(e.to_string()))?;
    let bytes = entries
        .iter()
        .filter(|e| e.file_type().is_file())
        .try_fold(0u64, |n, e| {
            Ok::<_, AppError>(
                n.saturating_add(
                    e.metadata()
                        .map_err(|e| AppError::internal(e.to_string()))?
                        .len(),
                ),
            )
        })?;
    super::fs_atomic::check_disk_headroom(parent, bytes.saturating_add(1024 * 1024))?;
    let dest = parent.join(format!("Skillhub-pre-icloud-{}", Uuid::new_v4()));
    fs::create_dir(&dest)?;
    let mut hashes = std::collections::BTreeMap::new();
    for entry in entries {
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|e| AppError::internal(e.to_string()))?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        let target = dest.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry.file_type().is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(entry.path())?, target)?;
        } else if entry.file_type().is_file() {
            fs::copy(entry.path(), &target)?;
            let before = hex::encode(Sha256::digest(fs::read(entry.path())?));
            let after = hex::encode(Sha256::digest(fs::read(&target)?));
            if before != after {
                return Err(AppError::validation(
                    "Bản phục hồi toàn kho không khớp. Chưa nâng cấp dữ liệu.",
                ));
            }
            hashes.insert(relative.to_string_lossy().to_string(), before);
        } else {
            return Err(AppError::validation(
                "Kho chứa tệp đặc biệt không thể sao lưu an toàn.",
            ));
        }
    }
    fs::write(
        dest.join("recovery-manifest.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "source":root,"schema":"1","files":hashes,"created_at":chrono::Utc::now().to_rfc3339()
        }))?,
    )?;
    fs::File::open(&dest)?.sync_all()?;
    Ok(dest)
}

pub fn migrate_if_needed(root: &Path) -> AppResult<()> {
    let db_path = root.join("skill_manager.db");
    if !db_path.is_file() {
        return Ok(());
    }
    let conn = Connection::open(&db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='app_meta')",
        [],
        |r| r.get(0),
    )?;
    let version:Option<String>=if exists {conn.query_row("SELECT value FROM app_meta WHERE key='schema_version'",[],|r|r.get(0)).optional()?}else{None};
    match version.as_deref() {
        Some("2") => return Ok(()),
        Some("1") | None => {}
        _ => {
            return Err(AppError::validation(
                "Phiên bản kho không được hỗ trợ; chưa thay đổi dữ liệu.",
            ))
        }
    }
    drop(conn);
    #[cfg(test)] BEFORE_ROOT_GATE.with(|slot|{let hook=slot.borrow_mut().take();if let Some(hook)=hook{hook(root);}});
    let _root_lock = super::db::storage_gate(root, true)?;
    let mut conn = Connection::open(&db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    let exists=conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='app_meta')",[],|r|r.get::<_,bool>(0))?;
    let version:Option<String>=if exists {conn.query_row("SELECT value FROM app_meta WHERE key='schema_version'",[],|r|r.get(0)).optional()?}else{None};
    match version.as_deref() {
        Some("2")=>return Ok(()),
        Some("1")=>{},
        None if super::db::empty_v2_initialization(&conn)?=>return super::db::Database::initialize_connection(&mut conn,root),
        _=>return Err(AppError::validation("Kho khởi tạo dở chưa thể xác minh. Giữ nguyên dữ liệu.")),
    }
    let _lifetime_lock = if root.join("staging").is_dir() {
        Some(super::db::storage_gate(&root.join("staging"), true)?)
    } else {
        None
    };
    let pending: i64 = conn.query_row(
        "SELECT count(*) FROM op_journal WHERE status IN ('running','cleanup')",
        [],
        |r| r.get(0),
    )?;
    if pending > 0 {
        return Err(AppError::validation("Kho còn thao tác chưa phục hồi. Mở bản cũ để hoàn tất/phục hồi trước khi nâng cấp; chưa thay đổi dữ liệu."));
    }
    // Do not discard a conflict copy which only exists on the retired provider.
    {
        let mut stmt=conn.prepare("SELECT package_hash FROM conflict_backups WHERE storage_scope IN ('cloud','both') AND package_hash IS NOT NULL")?;
        for hash in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let hash = hash?;
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(AppError::validation("Hash bản sao cũ không hợp lệ."));
            }
            let inspected = super::cas::inspect_package_dir(
                &root.join("packages").join(&hash[..2]).join(&hash),
                false,
            )?;
            if inspected.package_hash != hash {
                return Err(AppError::validation(
                    "Có bản sao chỉ còn trên kho cũ. Dừng nâng cấp để bảo toàn dữ liệu.",
                ));
            }
        }
    }
    let checkpoint: (i64, i64, i64) =
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    if checkpoint.0 != 0 {
        return Err(AppError::validation(
            "SQLite còn bận; chưa thể sao lưu toàn kho.",
        ));
    }
    let recovery = recovery_copy(root)?;
    let workspace: String = conn.query_row(
        "SELECT value FROM app_meta WHERE key='workspace_uuid'",
        [],
        |r| r.get(0),
    )?;
    let namespace = Uuid::parse_str(&workspace)
        .map_err(|_| AppError::validation("Workspace UUID không hợp lệ."))?;
    let old_accounts = {
        let mut stmt = conn
            .prepare("SELECT account_sub,dataset_epoch FROM sync_accounts ORDER BY account_sub")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "ALTER TABLE sync_accounts RENAME TO sync_stores;
        ALTER TABLE sync_stores RENAME COLUMN account_sub TO store_uuid;
        ALTER TABLE sync_stores RENAME COLUMN email TO folder_path;
        ALTER TABLE sync_stores RENAME COLUMN last_sync_at TO last_local_commit_at;
        ALTER TABLE sync_stores ADD COLUMN folder_bookmark BLOB;
        ALTER TABLE sync_stores ADD COLUMN epoch_uuid TEXT NOT NULL DEFAULT '';
        ALTER TABLE sync_stores ADD COLUMN state TEXT NOT NULL DEFAULT 'disconnected';
        ALTER TABLE sync_stores ADD COLUMN last_icloud_upload_at TEXT;
        ALTER TABLE sync_device_profiles RENAME COLUMN account_sub TO store_uuid;
        ALTER TABLE conflict_backups RENAME COLUMN account_sub TO store_uuid;
        ALTER TABLE conflict_backups RENAME COLUMN remote_file_id TO remote_object_id;",
    )?;
    for (old, epoch) in &old_accounts {
        let id = Uuid::new_v5(&namespace, old.as_bytes()).to_string();
        let epoch_id =
            Uuid::new_v5(&Uuid::parse_str(&id).unwrap(), epoch.to_string().as_bytes()).to_string();
        tx.execute("UPDATE sync_stores SET store_uuid=?1,epoch_uuid=?2,folder_path='',display_name='Bản lưu cục bộ',state='archived',enabled=0,paused=1,base_revision_id=NULL,base_manifest_json=NULL,workspace_binding_uuid=NULL WHERE store_uuid=?3",params![id,epoch_id,old])?;
        tx.execute(
            "UPDATE sync_device_profiles SET store_uuid=?1 WHERE store_uuid=?2",
            params![id, old],
        )?;
        tx.execute("UPDATE conflict_backups SET store_uuid=?1,storage_scope='local',remote_object_id=NULL WHERE store_uuid=?2",params![id,old])?;
    }
    tx.execute("DELETE FROM app_meta WHERE key IN ('active_sync_account_sub','last_bound_sync_account_sub','workspace_switched_account','pending_token_removal','sync_dirty_since')
        OR key GLOB 'reauth_*' OR key GLOB 'drive_review_*' OR key GLOB 'local_review_*'
        OR key GLOB 'publishing_*' OR key GLOB 'reset_pending_*'
        OR key GLOB 'pending_conflict_*' OR key GLOB 'download_exclusions_*'
        OR key GLOB 'branch_backup_*' OR key GLOB 'metadata_archive_*'",[])?;
    tx.execute("INSERT OR REPLACE INTO app_meta(key,value) VALUES ('schema_version','2'),('active_sync_store_uuid',''),('workspace_switched_store','0'),('icloud_migration_recovery',?1)",params![recovery.to_string_lossy()])?;
    let integrity: String = tx.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err(AppError::validation(
            "Kho sau nâng cấp chưa qua kiểm tra. Giữ bản phục hồi để đối chiếu.",
        ));
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v1(root: &Path) -> Connection {
        fs::create_dir_all(root.join("staging")).unwrap();
        let conn = Connection::open(root.join("skill_manager.db")).unwrap();
        conn.execute_batch(include_str!("../../tests/fixtures/schema-v1.sql"))
            .unwrap();
        conn.execute(
            "INSERT INTO app_meta(key,value) VALUES('schema_version','1'),('workspace_uuid',?1)",
            [Uuid::new_v4().to_string()],
        )
        .unwrap();
        conn
    }
    #[test]
    fn ag_21_second_migrator_rechecks_version_after_other_process_finishes() {
        let t=tempfile::tempdir().unwrap();let root=t.path().join("library");drop(v1(&root));
        BEFORE_ROOT_GATE.with(|slot|*slot.borrow_mut()=Some(Box::new(|root|migrate_if_needed(root).unwrap())));
        crate::core::db::retry_storage_busy(||migrate_if_needed(&root)).unwrap();
        let c=Connection::open(root.join("skill_manager.db")).unwrap();assert_eq!(c.query_row("SELECT value FROM app_meta WHERE key='schema_version'",[],|r|r.get::<_,String>(0)).unwrap(),"2");
        assert_eq!(fs::read_dir(t.path()).unwrap().filter_map(Result::ok).filter(|e|e.file_name().to_string_lossy().starts_with("Skillhub-pre-icloud-")).count(),1);
    }
    #[test]
    fn migration_preserves_linked_rows_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("library");
        let c = v1(&root);
        c.execute("INSERT INTO groups(group_uuid,name,normalized_name,sort_order,updated_at) VALUES('group','Nhóm','nhóm',0,'now')",[]).unwrap();
        c.execute("INSERT INTO skills(skill_uuid,display_name,group_uuid,slug,revision,state,created_at,updated_at) VALUES('skill','Skill','group','skill',8,'active','old','now')",[]).unwrap();
        c.execute("INSERT INTO editor_drafts(workspace_uuid,skill_uuid,base_hash,base_revision,draft_text,updated_at) VALUES('workspace','skill','hash',8,'draft','now')",[]).unwrap();
        c.execute("INSERT INTO sync_accounts(account_sub,email,display_name,dataset_uuid,device_uuid,device_name) VALUES('old-account','old@example.com','Old','dataset','device','Mac')",[]).unwrap();
        drop(c);
        migrate_if_needed(&root).unwrap();
        migrate_if_needed(&root).unwrap();
        let c = Connection::open(root.join("skill_manager.db")).unwrap();
        assert_eq!(c.query_row("SELECT s.group_uuid,s.revision,d.draft_text FROM skills s JOIN editor_drafts d ON d.skill_uuid=s.skill_uuid",[],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?))).unwrap(),("group".into(),8,"draft".into()));
        assert_eq!(
            c.query_row("SELECT state,folder_path FROM sync_stores", [], |r| Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?
            )))
            .unwrap(),
            ("archived".into(), "".into())
        );
        let backup: String = c
            .query_row(
                "SELECT value FROM app_meta WHERE key='icloud_migration_recovery'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(Path::new(&backup).join("recovery-manifest.json").is_file());
        let old = Connection::open(Path::new(&backup).join("skill_manager.db")).unwrap();
        assert_eq!(
            old.query_row("SELECT email FROM sync_accounts", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "old@example.com"
        );
    }
    #[test]
    fn migration_failure_rolls_back_schema_and_keeps_full_recovery() {
        let tmp=tempfile::tempdir().unwrap();let root=tmp.path().join("library");let c=v1(&root);
        c.execute("INSERT INTO sync_accounts(account_sub,email,display_name,dataset_uuid,device_uuid,device_name) VALUES('old','old@example.com','Old','dataset','device','Mac')",[]).unwrap();
        c.execute_batch("CREATE TRIGGER qa_fail BEFORE UPDATE ON sync_accounts BEGIN SELECT RAISE(ABORT,'QA injected failure'); END;").unwrap();
        fs::write(root.join("unrelated-note.txt"),b"keep").unwrap();drop(c);
        assert!(migrate_if_needed(&root).is_err());
        let c=Connection::open(root.join("skill_manager.db")).unwrap();
        assert_eq!(c.query_row("SELECT value FROM app_meta WHERE key='schema_version'",[],|r|r.get::<_,String>(0)).unwrap(),"1");
        assert_eq!(c.query_row("SELECT email FROM sync_accounts",[],|r|r.get::<_,String>(0)).unwrap(),"old@example.com");
        let recovery=fs::read_dir(tmp.path()).unwrap().filter_map(Result::ok).find(|e|e.file_name().to_string_lossy().starts_with("Skillhub-pre-icloud-")).unwrap().path();
        assert_eq!(fs::read(recovery.join("unrelated-note.txt")).unwrap(),b"keep");
        assert!(recovery.join("recovery-manifest.json").exists());
    }

    #[test]
    fn pending_operation_prevents_migration() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("library");
        let c = v1(&root);
        c.execute("INSERT INTO op_journal(operation_uuid,op_type,status,payload_json,started_at) VALUES('op','import_commit','running','{}','now')",[]).unwrap();
        drop(c);
        assert!(migrate_if_needed(&root).is_err());
        let c = Connection::open(root.join("skill_manager.db")).unwrap();
        assert_eq!(
            c.query_row(
                "SELECT value FROM app_meta WHERE key='schema_version'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "1"
        );
    }
}
