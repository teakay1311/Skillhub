use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::collections::HashMap;
use fs2::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::core::cas::CasStore;
use crate::core::error::AppResult;
use crate::core::models::{
    LogEntryDto, LOG_RETENTION_DAYS, MAX_LOG_BYTES, UNGROUPED_NAME, UNGROUPED_UUID,
};
use crate::core::validation::{normalize_key, redact_secrets};

pub const CURRENT_SCHEMA_VERSION: &str = "2";

/// Only an empty, structurally known prefix of v2 may finish an interrupted bootstrap.
pub(crate) fn empty_v2_initialization(conn: &Connection) -> AppResult<bool> {
    if conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_,String>(0))? != "ok" { return Ok(false); }
    let reference = Connection::open_in_memory()?;
    reference.execute_batch(SCHEMA_SQL)?;
    let objects = |c: &Connection| -> rusqlite::Result<Vec<(String,String,Option<String>)>> {
        let mut statement=c.prepare("SELECT type,name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY name")?;
        let rows=statement.query_map([], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect(); rows
    };
    let expected=objects(&reference)?;
    let canonical=|sql:&Option<String>| sql.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    for (kind,name,sql) in objects(conn)? {
        if !expected.iter().any(|(k,n,s)| k==&kind && n==&name && canonical(s)==canonical(&sql)) {return Ok(false);}
        if kind=="table" && !name.starts_with("skills_fts_") {
            let quoted=name.replace('"',"\"\"");
            if conn.prepare(&format!("SELECT 1 FROM \"{quoted}\" LIMIT 1"))?.exists([])? {return Ok(false);}
        }
    }
    Ok(true)
}


const CONNECTION_SQL: &str = "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;";
const SCHEMA_SQL: &str = r#"

CREATE TABLE IF NOT EXISTS app_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS packages (
  package_hash TEXT PRIMARY KEY,
  total_bytes INTEGER NOT NULL,
  file_count INTEGER NOT NULL,
  manifest_json TEXT NOT NULL,
  skill_md_text TEXT NOT NULL,
  slug TEXT NOT NULL,
  yaml_description TEXT NOT NULL,
  validation_status TEXT NOT NULL,
  safety_status TEXT NOT NULL,
  safety_reasons_json TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL,
  unreferenced_since TEXT
);

CREATE TABLE IF NOT EXISTS groups (
  group_uuid TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  normalized_name TEXT NOT NULL,
  sort_order INTEGER NOT NULL,
  is_system INTEGER NOT NULL DEFAULT 0,
  revision INTEGER NOT NULL DEFAULT 1,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_groups_active_norm
  ON groups(normalized_name) WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS skills (
  skill_uuid TEXT PRIMARY KEY,
  display_name TEXT NOT NULL,
  description_override TEXT,
  group_uuid TEXT NOT NULL REFERENCES groups(group_uuid),
  slug TEXT NOT NULL,
  package_hash TEXT REFERENCES packages(package_hash),
  source_json TEXT,
  revision INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL CHECK(state IN ('active','trash','purged')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  deleted_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_skills_state_group ON skills(state, group_uuid);

CREATE VIRTUAL TABLE IF NOT EXISTS skills_fts USING fts5(
  skill_uuid UNINDEXED,
  display_name,
  description,
  skill_md,
  tokenize = 'unicode61 remove_diacritics 0'
);

CREATE TABLE IF NOT EXISTS agents (
  agent_uuid TEXT PRIMARY KEY,
  adapter_key TEXT NOT NULL,
  display_name TEXT NOT NULL,
  global_root TEXT NOT NULL,
  is_custom INTEGER NOT NULL DEFAULT 0,
  detected INTEGER NOT NULL DEFAULT 0,
  detected_version TEXT,
  ready INTEGER NOT NULL DEFAULT 0,
  capabilities_json TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS projects (
  project_uuid TEXT PRIMARY KEY,
  display_name TEXT NOT NULL,
  canonical_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scan_roots (
  root_uuid TEXT PRIMARY KEY,
  agent_uuid TEXT NOT NULL REFERENCES agents(agent_uuid),
  scope TEXT NOT NULL CHECK(scope IN ('Global','Project')),
  project_uuid TEXT REFERENCES projects(project_uuid),
  canonical_path TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  permission_state TEXT NOT NULL DEFAULT 'ok',
  UNIQUE(agent_uuid, scope, canonical_path)
);

CREATE TABLE IF NOT EXISTS scan_runs (
  run_uuid TEXT PRIMARY KEY,
  scope_json TEXT NOT NULL,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  counts_json TEXT NOT NULL DEFAULT '{}',
  errors_json TEXT NOT NULL DEFAULT '[]',
  status TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS observations (
  observation_uuid TEXT PRIMARY KEY,
  scan_run_uuid TEXT NOT NULL REFERENCES scan_runs(run_uuid) ON DELETE CASCADE,
  physical_key TEXT NOT NULL,
  root_uuid TEXT,
  canonical_path TEXT NOT NULL,
  content_hash TEXT,
  candidate_slug TEXT NOT NULL,
  display_name TEXT NOT NULL,
  description TEXT NOT NULL,
  presence TEXT NOT NULL,
  safety TEXT NOT NULL,
  ownership TEXT NOT NULL,
  location_type TEXT NOT NULL,
  agents_json TEXT NOT NULL,
  scope TEXT NOT NULL,
  project_path TEXT NOT NULL DEFAULT '',
  source_json TEXT,
  observed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS physical_installations (
  physical_key TEXT PRIMARY KEY,
  canonical_path TEXT NOT NULL UNIQUE,
  dev_ino TEXT,
  observed_hash TEXT,
  owner_skill_uuid TEXT REFERENCES skills(skill_uuid) ON DELETE SET NULL,
  owner_snapshot_name TEXT NOT NULL DEFAULT '',
  ownership TEXT NOT NULL CHECK(ownership IN ('managed','adopted','unmanaged','protected')),
  presence TEXT NOT NULL,
  integrity TEXT NOT NULL,
  safety TEXT NOT NULL,
  verified_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS agent_consumers (
  physical_key TEXT NOT NULL REFERENCES physical_installations(physical_key) ON DELETE CASCADE,
  agent_uuid TEXT NOT NULL REFERENCES agents(agent_uuid),
  scope TEXT NOT NULL CHECK(scope IN ('Global','Project')),
  project_uuid TEXT REFERENCES projects(project_uuid),
  availability TEXT NOT NULL DEFAULT 'available',
  UNIQUE(physical_key, agent_uuid, scope, project_uuid)
);
DELETE FROM agent_consumers
WHERE rowid NOT IN (
  SELECT MIN(rowid) FROM agent_consumers
  GROUP BY physical_key, agent_uuid, scope, COALESCE(project_uuid, '')
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_agent_consumers_uniq
  ON agent_consumers(physical_key, agent_uuid, scope, COALESCE(project_uuid, ''));

CREATE TABLE IF NOT EXISTS catalog_repos (
  repo_id TEXT PRIMARY KEY,
  canonical_repo TEXT NOT NULL UNIQUE,
  enabled INTEGER NOT NULL DEFAULT 1,
  etag TEXT,
  indexed_commit TEXT,
  entry_count INTEGER NOT NULL DEFAULT 0,
  index_state TEXT NOT NULL DEFAULT 'Chưa lập chỉ mục',
  updated_at TEXT,
  revision INTEGER NOT NULL DEFAULT 1,
  deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS catalog_entries (
  entry_id TEXT PRIMARY KEY,
  repo_id TEXT NOT NULL REFERENCES catalog_repos(repo_id) ON DELETE CASCADE,
  canonical_repo TEXT NOT NULL,
  skill_dir TEXT NOT NULL,
  display_name TEXT NOT NULL,
  description TEXT NOT NULL,
  category TEXT NOT NULL,
  commit_sha TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  license TEXT NOT NULL,
  requirements TEXT NOT NULL DEFAULT '',
  risk TEXT NOT NULL DEFAULT 'none',
  files_json TEXT NOT NULL DEFAULT '[]',
  skill_md_cache TEXT,
  package_hash TEXT,
  UNIQUE(canonical_repo, skill_dir)
);

CREATE TABLE IF NOT EXISTS sync_stores (
  store_uuid TEXT PRIMARY KEY,
  folder_path TEXT NOT NULL DEFAULT '',
  folder_bookmark BLOB,
  epoch_uuid TEXT NOT NULL DEFAULT '',
  state TEXT NOT NULL DEFAULT 'disconnected',
  last_icloud_upload_at TEXT,
  display_name TEXT NOT NULL,
  dataset_uuid TEXT NOT NULL,
  dataset_epoch INTEGER NOT NULL DEFAULT 1,
  workspace_binding_uuid TEXT,
  consent_snapshot_hash TEXT,
  enabled INTEGER NOT NULL DEFAULT 0,
  paused INTEGER NOT NULL DEFAULT 1,
  auto_sync INTEGER NOT NULL DEFAULT 1,
  device_uuid TEXT NOT NULL,
  device_name TEXT NOT NULL,
  base_revision_id TEXT,
  base_manifest_json TEXT,
  last_local_commit_at TEXT,
  dirty_pending INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS sync_device_profiles (
  store_uuid TEXT NOT NULL,
  device_uuid TEXT NOT NULL,
  display_name TEXT NOT NULL,
  is_current INTEGER NOT NULL DEFAULT 0,
  records_json TEXT NOT NULL DEFAULT '[]',
  updated_at TEXT NOT NULL,
  deleted_at TEXT,
  PRIMARY KEY(store_uuid, device_uuid)
);

CREATE TABLE IF NOT EXISTS conflict_backups (
  backup_id TEXT PRIMARY KEY,
  store_uuid TEXT NOT NULL,
  dataset_epoch INTEGER NOT NULL,
  storage_scope TEXT NOT NULL CHECK(storage_scope IN ('local','cloud','both')),
  conflict_id TEXT NOT NULL,
  entity_type TEXT NOT NULL,
  entity_uuid TEXT NOT NULL,
  display_name TEXT NOT NULL,
  package_hash TEXT,
  metadata_snapshot_json TEXT NOT NULL,
  context TEXT NOT NULL,
  remote_object_id TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS local_backups (
  backup_id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  file_path TEXT NOT NULL,
  manifest_hash TEXT NOT NULL,
  related_entity TEXT,
  pinned_by_journal INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS editor_drafts (
  workspace_uuid TEXT NOT NULL,
  skill_uuid TEXT NOT NULL,
  base_hash TEXT NOT NULL,
  base_revision INTEGER NOT NULL,
  draft_text TEXT NOT NULL,
  dirty INTEGER NOT NULL DEFAULT 1,
  updated_at TEXT NOT NULL,
  PRIMARY KEY(workspace_uuid, skill_uuid)
);

CREATE TABLE IF NOT EXISTS op_journal (
  operation_uuid TEXT PRIMARY KEY,
  op_type TEXT NOT NULL,
  status TEXT NOT NULL,
  staging_path TEXT,
  payload_json TEXT NOT NULL,
  result_json TEXT,
  started_at TEXT NOT NULL,
  ended_at TEXT
);

CREATE TABLE IF NOT EXISTS logs (
  log_id INTEGER PRIMARY KEY AUTOINCREMENT,
  timestamp TEXT NOT NULL,
  op_type TEXT NOT NULL,
  title TEXT NOT NULL,
  message TEXT NOT NULL
);
"#;

// Directory descriptors avoid stale lock files. Each open gets its own flock owner.
fn directory(path: &Path) -> AppResult<fs::File> {
    Ok(fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)?)
}

#[cfg(test)]
pub(crate) fn retry_storage_busy<T>(mut action:impl FnMut()->AppResult<T>)->AppResult<T> {
    // Parallel macOS process probes can inherit flock FDs until exec. Retry only the
    // documented busy response; preserve every other failure and all assertions.
    for attempt in 0..50 {
        match action() {
            Err(e) if attempt<49 && e.code=="VALIDATION_ERROR" && e.message=="Thư viện đang bận. Vui lòng thử lại sau."=>std::thread::sleep(std::time::Duration::from_millis(20)),
            result=>return result,
        }
    }
    unreachable!()
}

pub(crate) fn storage_gate(path: &Path, exclusive: bool) -> AppResult<fs::File> {
    let file = directory(path)?;
    let result = if exclusive {
        FileExt::try_lock_exclusive(&file)
    } else {
        FileExt::try_lock_shared(&file)
    };
    result.map_err(|e| {
        if e.kind() == std::io::ErrorKind::WouldBlock {
            AppError::validation("Thư viện đang bận. Vui lòng thử lại sau.")
        } else {
            e.into()
        }
    })?;
    Ok(file)
}

pub struct Database {
    pub conn: Mutex<Connection>,
    imports: Mutex<HashMap<String, fs::File>>,
    lifetime: Mutex<fs::File>,
    pub library_root: Mutex<PathBuf>,
}

pub(crate) const PRIOR_ABSENCES: &str = "prior_managed_backup_absences";
pub(crate) const MISSING_BACKUPS: &str = "missing_managed_backups";

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(crate) struct ManagedBackup {
    pub kind: String,
    pub original: String,
    pub relative: PathBuf,
    pub expected: String,
}

pub(crate) fn backups_missing(root: &Path) -> AppResult<bool> {
    match fs::symlink_metadata(root.join("backups")) {
        Ok(meta) if meta.is_dir() => Ok(false),
        Ok(_) => Err(AppError::validation("Thư mục sao lưu không hợp lệ hoặc là liên kết.")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(err) => Err(err.into()),
    }
}

// Only direct ZIP children of the directory owned by this backup type qualify.
// Use the same classification before recreating backups and before migration.
pub(crate) fn managed_backups(
    conn: &Connection,
    raw: &Path,
    source: &Path,
) -> AppResult<HashMap<String, ManagedBackup>> {
    let mut entries = HashMap::new();
    let mut stmt = conn.prepare("SELECT backup_id,kind,file_path,manifest_hash FROM local_backups")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(1)?;
        let sub = match kind.as_str() {
            "pre_import_replace" => "backups/pre-import-replace",
            "pre_upstream_update" => "backups/pre-upstream-update",
            "pre_update" => "backups/pre-update",
            "pre-restore" | "pre-cloud-download" | "conflicts" | "conflict-metadata" => "backups",
            _ => continue,
        };
        let original: String = row.get(2)?;
        let path = Path::new(&original);
        let Ok(relative) = path.strip_prefix(raw).or_else(|_| path.strip_prefix(source)) else {
            continue;
        };
        if relative.parent() == Some(Path::new(sub))
            && relative.extension().and_then(|s| s.to_str()) == Some("zip")
        {
            entries.insert(row.get(0)?, ManagedBackup {
                kind, relative: relative.to_owned(), original, expected: row.get(3)?,
            });
        }
    }
    Ok(entries)
}

pub(crate) fn missing_backup_records(conn: &Connection) -> AppResult<HashMap<String, ManagedBackup>> {
    backup_records(conn, MISSING_BACKUPS)
}

pub(crate) fn backup_records(conn: &Connection, key: &str) -> AppResult<HashMap<String, ManagedBackup>> {
    let value: Option<String> = conn.query_row(
        "SELECT value FROM app_meta WHERE key=?1", [key], |r| r.get(0),
    ).optional()?;
    match value {
        Some(json) => Ok(serde_json::from_str(&json)?),
        None => Ok(HashMap::new()),
    }
}

impl Database {
    /// A separate read-only connection pins one WAL snapshot across existing readers.
    /// No initialization, journal recovery or metadata writes run on this view.
    pub(crate) fn read_view(&self) -> AppResult<Self> {
        let root = self.root_path();
        let conn = Connection::open_with_flags(root.join("skill_manager.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=5000; BEGIN DEFERRED;")?;
        Ok(Self {
            conn: Mutex::new(conn),
            imports: Mutex::new(HashMap::new()),
            lifetime: Mutex::new(self.lifetime.lock().unwrap().try_clone()?),
            library_root: Mutex::new(root),
        })
    }

    pub fn open(library_root: &Path) -> AppResult<Self> {
        fs::create_dir_all(library_root)?;
        super::sync_migration::migrate_if_needed(library_root)?;
        let _gate = storage_gate(library_root, false)?;
        fs::create_dir_all(library_root.join("staging"))?;
        let _ = CasStore::new(library_root)?;

        let lifetime = storage_gate(&library_root.join("staging"), false)?;
        let db_path = library_root.join("skill_manager.db");
        let mut conn = Connection::open(&db_path)?;
        Self::initialize_connection(&mut conn, library_root)?;

        let db = Self {
            lifetime: Mutex::new(lifetime),
            imports: Mutex::new(HashMap::new()),
            conn: Mutex::new(conn),
            library_root: Mutex::new(library_root.to_path_buf()),
        };
        // A linked backup root must never be used, but does not invalidate the library.
        if !db.backups_dir().is_symlink() {
            db.ensure_backups_dir()?;
        }
        db.recover_interrupted_journal()?;
        // Retention must not prevent opening a valid library. A failed prune
        // rolls back both log deletion and the evidence written for it.
        if let Err(err) = db.prune_old_logs() {
            eprintln!("Chưa thể dọn nhật ký thư viện: {}", err.message);
        }
        Ok(db)
    }

    pub fn cas(&self) -> AppResult<CasStore> {
        let root = self.library_root.lock().unwrap().clone();
        CasStore::new(&root)
    }

    pub fn root_path(&self) -> PathBuf {
        self.library_root.lock().unwrap().clone()
    }

    // Expand links one hop at a time. Canonicalizing only the final path can
    // hide a traversal through backups followed by a link out of the library.
    fn resolve_backup_path(&self, path: &Path) -> AppResult<(PathBuf, bool)> {
        use std::path::Component;
        let root = fs::metadata(self.root_path())?;
        let invalid = || AppError::validation("Đường dẫn sao lưu không hợp lệ hoặc là liên kết.");
        let mut pending = std::path::absolute(path)?;
        let mut resolved = PathBuf::new();
        let mut managed = false;
        let mut parent_is_root = false;
        let mut links = 0;
        loop {
            let mut parts = pending.components();
            let mut redirect = None;
            while let Some(part) = parts.next() {
                match part {
                    Component::CurDir => continue,
                    Component::ParentDir if managed => return Err(invalid()),
                    Component::ParentDir => {
                        resolved.pop();
                    }
                    Component::Normal(name) => {
                        managed |= parent_is_root && name.eq_ignore_ascii_case("backups");
                        resolved.push(name);
                    }
                    Component::RootDir => resolved.push("/"),
                    Component::Prefix(_) => return Err(invalid()),
                }
                let meta = match fs::symlink_metadata(&resolved) {
                    Ok(m) => m,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        if parts.clone().any(|p| p == Component::ParentDir) {
                            return Err(invalid());
                        }
                        if !parts.as_path().as_os_str().is_empty() {
                            resolved.push(parts.as_path());
                        }
                        return Ok((resolved, managed));
                    }
                    Err(e) => return Err(e.into()),
                };
                if meta.is_symlink() {
                    if managed || links >= 40 {
                        return Err(invalid());
                    }
                    links += 1;
                    let mut target = fs::read_link(&resolved)?;
                    resolved.pop();
                    if !parts.as_path().as_os_str().is_empty() {
                        target.push(parts.as_path());
                    }
                    redirect = Some(target);
                    break;
                }
                parent_is_root = (meta.dev(), meta.ino()) == (root.dev(), root.ino());
            }
            match redirect {
                Some(next) => pending = next,
                None => return Ok((resolved, managed)),
            }
        }
    }

    pub(crate) fn check_backup_path(&self, path: &Path) -> AppResult<bool> {
        Ok(self.resolve_backup_path(path)?.1)
    }

    // Open the resolved name without following a substituted link. Verify
    // the original route still names this descriptor before using it.
    pub(crate) fn archive_file(&self, path: &Path, create: bool) -> AppResult<fs::File> {
        // Never resolve the final component of a create-new operation. A
        // dangling link there must fail with AlreadyExists, even outside the library.
        let resolved = if create {
            let parent = path
                .parent()
                .ok_or_else(|| AppError::validation("Thiếu thư mục đích."))?;
            let name = path
                .file_name()
                .ok_or_else(|| AppError::validation("Thiếu tên tệp."))?;
            self.resolve_backup_path(parent)?.0.join(name)
        } else {
            self.resolve_backup_path(path)?.0
        };
        #[cfg(target_os = "macos")]
        let flags = libc::O_NOFOLLOW_ANY;
        #[cfg(not(target_os = "macos"))]
        let flags = libc::O_NOFOLLOW;
        let file = fs::OpenOptions::new()
            .read(!create)
            .write(create)
            .create_new(create)
            .custom_flags(flags)
            .open(&resolved)?;
        self.check_archive_file(path, &file.metadata()?)?;
        Ok(file)
    }

    pub(crate) fn check_archive_file(&self, path: &Path, expected: &fs::Metadata) -> AppResult<()> {
        let (resolved, _) = self.resolve_backup_path(path)?;
        let actual = fs::symlink_metadata(resolved)?;
        if !actual.is_file() || (actual.dev(), actual.ino()) != (expected.dev(), expected.ino()) {
            return Err(AppError::validation("Tệp sao lưu đã thay đổi."));
        }
        Ok(())
    }

    // Record only observed absences in a stable, real directory. Never infer
    // history from a directory recreated during an unresolved loss.
    pub(crate) fn observe_backup_absences(&self) -> AppResult<HashMap<String, ManagedBackup>> {
        let root = self.root_path();
        let dir = root.join("backups");
        let before = fs::symlink_metadata(&dir)?;
        if !before.is_dir() {
            return Err(AppError::validation("Thư mục sao lưu không hợp lệ."));
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let required = missing_backup_records(&tx)?;
        let previous = backup_records(&tx, PRIOR_ABSENCES)?;
        // A second absence during an unresolved loss is only a candidate for
        // this move. Never persist it as a historical exemption in the source.
        let mut provisional = HashMap::new();
        let mut absent = HashMap::new();
        for (id, item) in managed_backups(&tx, &root, &root.canonicalize()?)? {
            if required.contains_key(&id) {
                continue;
            }
            let path = root.join(&item.relative);
            if path.parent().is_some_and(Path::is_symlink) {
                continue;
            }
            if matches!(fs::symlink_metadata(&path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            {
                if !required.is_empty() && previous.get(&id) != Some(&item) {
                    provisional.insert(id, item);
                } else {
                    absent.insert(id, item);
                }
            }
        }
        let after = fs::symlink_metadata(&dir)?;
        if !after.is_dir() || (before.dev(), before.ino()) != (after.dev(), after.ino()) {
            return Err(AppError::validation("Thư mục sao lưu đã thay đổi."));
        }
        if absent != previous {
            if absent.is_empty() {
                tx.execute("DELETE FROM app_meta WHERE key=?1", [PRIOR_ABSENCES])?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO app_meta(key,value) VALUES (?1,?2)",
                    params![PRIOR_ABSENCES, serde_json::to_string(&absent)?],
                )?;
            }
        }
        tx.commit()?;
        Ok(provisional)
    }

    // Commit the evidence before recreating the folder, including on restart.
    // A pre-existing empty directory is not evidence of a loss.
    pub(crate) fn record_missing_backups(&self) -> AppResult<bool> {
        let root = self.root_path();
        if !backups_missing(&root)? {
            return Ok(false);
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut required = missing_backup_records(&tx)?;
        let previous = backup_records(&tx, PRIOR_ABSENCES)?;
        for (id, entry) in managed_backups(&tx, &root, &root.canonicalize()?)? {
            if previous.get(&id) != Some(&entry) {
                required.entry(id).or_insert(entry);
            }
        }
        if !required.is_empty() {
            tx.execute(
                "INSERT INTO app_meta(key,value) VALUES (?1,?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![MISSING_BACKUPS, serde_json::to_string(&required)?],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn ensure_backups_dir(&self) -> AppResult<()> {
        if self.record_missing_backups()? {
            fs::create_dir_all(self.backups_dir())?;
            if backups_missing(&self.root_path())? {
                return Err(AppError::validation("Không tạo được thư mục sao lưu."));
            }
        } else {
            self.observe_backup_absences()?;
        }
        Ok(())
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.root_path().join("backups")
    }

    pub(crate) fn initialize_connection(conn: &mut Connection, library_root: &Path) -> AppResult<()> {
        conn.execute_batch(CONNECTION_SQL)?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA_SQL)?;
        Self::seed_system_defaults(&tx, library_root)?;
        tx.commit()?;
        Ok(())
    }

    fn seed_system_defaults(conn: &Connection, library_root: &Path) -> AppResult<()> {
        let now = Utc::now().to_rfc3339();

        let set_if_missing = |key: &str, value: &str| -> AppResult<()> {
            conn.execute(
                "INSERT OR IGNORE INTO app_meta (key, value) VALUES (?1, ?2)",
                params![key, value],
            )?;
            Ok(())
        };

        set_if_missing("schema_version", CURRENT_SCHEMA_VERSION)?;
        set_if_missing("workspace_uuid", &uuid::Uuid::new_v4().to_string())?;
        set_if_missing("local_device_uuid", &uuid::Uuid::new_v4().to_string())?;
        set_if_missing("storage_root", &library_root.to_string_lossy())?;
        set_if_missing("lang", "Tiếng Việt")?;
        set_if_missing("watch_enabled", "1")?;

        // Ensure mandatory system group 'Chưa phân nhóm' exists
        conn.execute(
            "INSERT OR IGNORE INTO groups (group_uuid, name, normalized_name, sort_order, is_system, revision, updated_at)
             VALUES (?1, ?2, ?3, 9999, 1, 1, ?4)",
            params![UNGROUPED_UUID, UNGROUPED_NAME, normalize_key(UNGROUPED_NAME), now],
        )?;

        // Seed built-in Agent Registry entries (§16.2)
        let built_in_agents = [
            (
                "00000000-0000-4000-8000-00000000a001",
                "claude-code",
                "Claude Code",
                "~/.claude/skills/",
                r#"{"supports_project":true,"project_subdir":".claude/skills"}"#,
            ),
            (
                "00000000-0000-4000-8000-00000000a002",
                "codex",
                "Codex",
                "~/.agents/skills/",
                r#"{"supports_project":true,"project_subdir":".agents/skills"}"#,
            ),
            (
                "00000000-0000-4000-8000-00000000a003",
                "opencode",
                "OpenCode",
                "~/.config/opencode/skills/",
                r#"{"supports_project":true,"project_subdir":".opencode/skills"}"#,
            ),
            (
                "00000000-0000-4000-8000-00000000a004",
                "gemini-cli",
                "Gemini CLI",
                "~/.gemini/skills/",
                r#"{"supports_project":true,"project_subdir":".gemini/skills"}"#,
            ),
        ];
        for (id, key, name, root, caps) in built_in_agents {
            conn.execute(
                "INSERT OR IGNORE INTO agents (agent_uuid, adapter_key, display_name, global_root, is_custom, detected, ready, capabilities_json)
                 VALUES (?1, ?2, ?3, ?4, 0, 0, 0, ?5)",
                params![id, key, name, root, caps],
            )?;
        }

        conn.execute("INSERT OR IGNORE INTO agents (agent_uuid,adapter_key,display_name,global_root,is_custom,detected,ready,capabilities_json)
            VALUES ('00000000-0000-4000-8000-00000000a005','hermes','Hermes Agent','~/.hermes/skills',0,0,0,'{\"supports_project\":false,\"layout\":\"categorized\"}')", [])?;

        set_if_missing("system_consistency_v1", r#"{"adapter_version":1,"source_preview_version":1,"live_index_version":1}"#)?;

        // Seed 4 curated public GitHub repos (§8.1)
        let curated_repos = [
            ("00000000-0000-4000-8000-00000000r001", "anthropics/skills"),
            ("00000000-0000-4000-8000-00000000r002", "openai/plugins"),
            ("00000000-0000-4000-8000-00000000r003", "vercel-labs/agent-skills"),
            ("00000000-0000-4000-8000-00000000r004", "github/awesome-copilot"),
        ];
        for (rid, repo) in curated_repos {
            conn.execute(
                "INSERT OR IGNORE INTO catalog_repos (repo_id, canonical_repo, enabled, index_state)
                 VALUES (?1, ?2, 1, 'Chưa lập chỉ mục')",
                params![rid, repo],
            )?;
        }

        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let val = conn
            .query_row("SELECT value FROM app_meta WHERE key = ?1", params![key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        Ok(val)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Marks active sync account as dirty and records latest dirty timestamp for §17.4 trailing 5-second debounce.
    pub fn mark_sync_dirty(&self) -> AppResult<()> {
        let now_secs = Utc::now().timestamp().to_string();
        let conn = self.conn.lock().unwrap();
        let updated = conn.execute(
            "UPDATE sync_stores SET dirty_pending = 1 WHERE enabled = 1 AND store_uuid=(SELECT value FROM app_meta WHERE key='active_sync_store_uuid')",
            [],
        )?;
        if updated > 0 {
            conn.execute(
                "INSERT INTO app_meta (key, value) VALUES ('sync_dirty_since', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![now_secs],
            )?;
        }
        Ok(())
    }

    pub fn append_log(&self, op_type: &str, title: &str, message: &str) -> AppResult<()> {
        let (safe_title, _) = redact_secrets(title);
        let (safe_msg, _) = redact_secrets(message);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO logs (timestamp, op_type, title, message) VALUES (?1, ?2, ?3, ?4)",
            params![Utc::now().to_rfc3339(), op_type, safe_title, safe_msg],
        )?;
        Ok(())
    }

    pub fn list_logs(&self, limit: usize) -> AppResult<Vec<LogEntryDto>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT log_id, timestamp, op_type, title, message FROM logs ORDER BY log_id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(LogEntryDto {
                    log_id: r.get(0)?,
                    timestamp: r.get(1)?,
                    op_type: r.get(2)?,
                    title: r.get(3)?,
                    message: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub(crate) fn recover_mutation(
        id: &str,
        op: &str,
        status: &str,
        stage: &Path,
        payload: &str,
    ) -> AppResult<()> {
        let data: serde_json::Value = serde_json::from_str(payload)?;
        let target = Path::new(data["target"].as_str().unwrap_or_default());
        let prefix = if op == "swap" {
            ".sm-swap-"
        } else {
            ".skillhub-remove-"
        };
        let invalid =
            || AppError::validation("Vị trí phục hồi đã thay đổi. Giữ nguyên bản dự phòng.");
        if uuid::Uuid::parse_str(id).is_err()
            || !target.is_absolute()
            || target.file_name().is_none()
            || stage != target.with_file_name(format!("{prefix}{id}"))
            || stage.is_symlink()
            || target.is_symlink()
            || crate::core::fs_atomic::canonicalize_best_effort(target) != target
        {
            return Err(invalid());
        }
        if !stage.try_exists()? {
            return Ok(());
        }
        let hash = |path: &Path| {
            crate::core::cas::inspect_package_dir(path, false).map(|p| p.package_hash)
        };
        let old = data["old"].as_str().ok_or_else(invalid)?;
        let staged = hash(stage)?;
        if status == "cleanup" {
            if staged != old {
                return Err(invalid());
            }
        } else if op == "remove" {
            if staged != old || target.try_exists()? {
                return Err(invalid());
            }
            return crate::core::fs_atomic::atomic_publish_no_replace(stage, target);
        } else {
            let new = data["new"].as_str().ok_or_else(invalid)?;
            let live = hash(target)?;
            if live == new && staged == old {
                crate::core::fs_atomic::atomic_swap_directories(stage, target)?;
            } else if live != old || staged != new {
                return Err(invalid());
            }
        }
        fs::remove_dir_all(stage)?;
        Ok(())
    }

    pub(crate) fn begin_import(&self, id: &str, path: &Path) -> AppResult<()> {
        let root = self.root_path();
        let _gate = storage_gate(&root, false)?;
        if self.root_path() != root || path != root.join("staging").join(format!("import-{id}")) {
            return Err(AppError::validation("Thư viện đã thay đổi."));
        }
        fs::create_dir(path)?;
        let result = (|| -> AppResult<()> {
            let lock = storage_gate(path, true)?;
            let meta = lock.metadata()?;
            let workspace = self.get_meta("workspace_uuid")?;
            let payload = serde_json::json!({"workspace":workspace,"dev":meta.dev(),"ino":meta.ino()});
            self.conn.lock().unwrap().execute(
                "INSERT INTO op_journal(operation_uuid,op_type,status,staging_path,payload_json,started_at)
                 VALUES (?1,'import_inspect','running',?2,?3,?4)",
                params![id, path.to_string_lossy(), payload.to_string(), Utc::now().to_rfc3339()],
            )?;
            self.imports.lock().unwrap().insert(id.to_owned(), lock);
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir(path);
        }
        result
    }

    fn owns_import(&self, id: &str) -> bool {
        self.imports.lock().unwrap().contains_key(id)
    }

    // Snapshot the descriptor before taking the SQL lock. Only the conditional
    // journal transition may claim this preview, including on cancellation.
    pub(crate) fn claim_preview(&self, id: &str, path: &Path, cancel: bool) -> AppResult<Option<String>> {
        let invalid = || AppError::validation("Phiên nhập đã thay đổi hoặc đang được xử lý.");
        let owned = self
            .imports
            .lock()
            .unwrap()
            .get(id)
            .map(fs::File::metadata)
            .transpose()?;
        let mut conn = self.conn.lock().unwrap();
        if cancel && conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM op_journal WHERE operation_uuid=?1 AND staging_path=?2
             AND op_type IN ('import_commit','import_cancel') AND status IN ('completed','needs_review','recovered_interrupted','cleanup'))",
            params![id,path.to_string_lossy()],|r|r.get::<_,bool>(0))? {
            return Ok(None);
        }
        let owned = owned.ok_or_else(|| {
            if cancel {
                AppError::conflict(
                    "IMPORT_NOT_OWNED",
                    "Không thể hủy phiên nhập",
                    "Phiên nhập không còn thuộc kết nối này.",
                    None,
                )
            } else {
                invalid()
            }
        })?;
        let parent = path.parent().ok_or_else(invalid)?;
        let status = if parent.is_symlink() {
            "needs_review"
        } else {
            match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() && (meta.dev(), meta.ino()) == (owned.dev(), owned.ino()) => {
                    "running"
                }
                Ok(_) => "needs_review",
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if cancel {
                        "completed"
                    } else {
                        "recovered_interrupted"
                    }
                }
                Err(e) => return Err(e.into()),
            }
        };
        let tx = conn.transaction()?;
        let action = if cancel { "import_cancel" } else { "import_commit" };
        let digest = tx.query_row(
            "UPDATE op_journal SET op_type=?2,status=?4,ended_at=CASE WHEN ?4='running' THEN NULL ELSE ?7 END
             WHERE operation_uuid=?1 AND staging_path=?3 AND op_type='import_preview' AND status='running'
             AND json_extract(payload_json,'$.workspace')=(SELECT value FROM app_meta WHERE key='workspace_uuid')
             AND json_extract(payload_json,'$.dev')=?5 AND json_extract(payload_json,'$.ino')=?6
             RETURNING json_extract(payload_json,'$.digest')",
            params![id, action, path.to_string_lossy(), status, owned.dev(), owned.ino(), Utc::now().to_rfc3339()],
            |r| r.get::<_, String>(0),
        ).optional()?.ok_or_else(invalid)?;
        if status == "running" && !cancel {
            tx.commit()?;
            return Ok(Some(digest));
        }
        if status == "running" {
            // Only a preview can reach this branch. It has no backup temporary file.
            // A failed SQL commit leaves the preview retryable even if removal succeeded.
            let meta = fs::symlink_metadata(path)?;
            if parent.is_symlink() || !meta.is_dir() || (meta.dev(), meta.ino()) != (owned.dev(), owned.ino())
            {
                return Err(invalid());
            }
            fs::remove_dir_all(path)?;
            if tx.execute(
                "UPDATE op_journal SET status='completed',ended_at=?2,payload_json='{}'
                WHERE operation_uuid=?1 AND op_type='import_cancel' AND status='running'",
                params![id, Utc::now().to_rfc3339()],
            )? != 1
            {
                return Err(invalid());
            }
        }
        tx.commit()?;
        drop(conn);
        self.imports.lock().unwrap().remove(id);
        if !cancel {
            return Err(AppError::validation(
                "Dữ liệu xem trước không còn hợp lệ. Vui lòng nhập lại.",
            ));
        }
        Ok(None)
    }

    // The root gate prevents another open while upgrading the connection's shared lease.
    pub(crate) fn migration_gate(&self, root: &Path) -> AppResult<fs::File> {
        let gate = storage_gate(root, true)?;
        if self.root_path().canonicalize()? != root || !self.imports.lock().unwrap().is_empty() {
            return Err(AppError::validation(
                "Hãy hoàn tất hoặc hủy phiên nhập trước khi chuyển kho.",
            ));
        }
        let lease = self.lifetime.lock().unwrap();
        let exclusive = FileExt::try_lock_exclusive(&*lease);
        FileExt::try_lock_shared(&*lease)?;
        exclusive.map_err(|_| AppError::validation("Thư viện đang được mở ở nơi khác."))?;
        Ok(gate)
    }

    fn cleanup_import_files(&self, id: &str, root: &Path, payload: &str) -> AppResult<()> {
        let invalid = || AppError::validation("Không xác minh được quyền sở hữu dữ liệu tạm.");
        let uuid = uuid::Uuid::parse_str(id).map_err(|_| invalid())?;
        let staging = self.root_path().join("staging");
        let info: serde_json::Value = serde_json::from_str(payload)?;
        if root != staging.join(format!("import-{uuid}"))
            || staging.is_symlink()
            || root.is_symlink()
            || info["workspace"].as_str() != self.get_meta("workspace_uuid")?.as_deref()
        {
            return Err(invalid());
        }
        let meta = fs::symlink_metadata(root)?;
        if !meta.is_dir()
            || info["dev"].as_u64() != Some(meta.dev())
            || info["ino"].as_u64() != Some(meta.ino())
        {
            return Err(invalid());
        }
        if let Some(temp) = info.get("backup_temp") {
            let path = self
                .backups_dir()
                .join("pre-import-replace")
                .join(format!(".backup-{uuid}.tmp"));
            if temp.as_str() != path.to_str() {
                return Err(invalid());
            }
            self.remove_import_temp(
                &path,
                info["temp_dev"].as_u64().ok_or_else(invalid)?,
                info["temp_ino"].as_u64().ok_or_else(invalid)?,
            )?;
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    pub(crate) fn remove_import_temp(&self, path: &Path, dev: u64, ino: u64) -> AppResult<()> {
        let dir = self.backups_dir().join("pre-import-replace");
        let invalid = || AppError::validation("Tệp tạm đã thay đổi. Đã giữ lại để kiểm tra.");
        if path.parent() != Some(dir.as_path()) || self.backups_dir().is_symlink() || dir.is_symlink() {
            return Err(invalid());
        }
        self.check_backup_path(path)?;
        let matches = |m: &fs::Metadata| m.is_file() && (m.dev(), m.ino()) == (dev, ino);
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
            Ok(m) if !matches(&m) => return Err(invalid()),
            _ => {}
        }
        // Move into a private directory before unlinking. Never recursively delete its contents.
        let private = tempfile::tempdir_in(&dir)?.keep();
        let isolated = private.join("owned");
        let result = (|| {
            // The random directory is private and empty, even on volumes without RENAME_EXCL.
            self.check_backup_path(path)?;
            self.check_backup_path(&isolated)?;
            fs::rename(path, &isolated)?;
            if !matches(&fs::symlink_metadata(&isolated)?) {
                let _ = crate::core::fs_atomic::atomic_publish_no_replace(&isolated, path);
                return Err(invalid());
            }
            fs::remove_file(&isolated)?;
            Ok(())
        })();
        let _ = fs::remove_dir(private);
        result
    }

    pub(crate) fn finish_import_session(&self, id: &str, root: &Path) -> AppResult<()> {
        if !self.owns_import(id) {
            return Err(AppError::validation("Phiên nhập không thuộc kết nối này."));
        }
        let result = self.complete_import(id, root);
        self.imports.lock().unwrap().remove(id);
        result
    }

    fn complete_import(&self, id: &str, root: &Path) -> AppResult<()> {
        let payload = self.conn.lock().unwrap().query_row(
            "UPDATE op_journal SET status='cleanup' WHERE operation_uuid=?1 AND status='running'
             AND op_type IN ('import_inspect','import_commit','import_cancel') RETURNING payload_json",
            [id],
            |r| r.get::<_, String>(0),
        )?;
        self.cleanup_import_files(id, root, &payload)?;
        self.conn.lock().unwrap().execute(
            "UPDATE op_journal SET status='completed',ended_at=?2,payload_json='{}' WHERE operation_uuid=?1",
            params![id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Startup recovery includes interrupted installations. Migration must never replay those.
    pub fn recover_interrupted_journal(&self) -> AppResult<usize> {
        self.recover_journal(false)
    }

    // The caller holds migration_gate. Do not hold conn across recovery, which
    // takes its own locks and checks the workspace before touching any files.
    pub(crate) fn recover_imports_before_move(&self) -> AppResult<()> {
        self.recover_journal(true)?;
        Self::check_imports_before_move(&self.conn.lock().unwrap())
    }

    // A closed preview with ended_at may already be quarantined (K2). An
    // interrupted cleanup marked needs_review has no end time and must be rechecked.
    const UNFINISHED_IMPORTS: &'static str =
        "SELECT operation_uuid, op_type, staging_path FROM op_journal
         WHERE op_type IN ('import_inspect','import_preview','import_commit','import_cancel')
         AND (status IN ('running','cleanup') OR (status='needs_review' AND ended_at IS NULL))";

    pub(crate) fn check_imports_before_move(conn: &Connection) -> AppResult<()> {
        if conn.prepare(Self::UNFINISHED_IMPORTS)?.exists([])? {
            return Err(AppError::validation(
                "Chưa thể xác minh phiên nhập gián đoạn. Đã giữ nguyên kho nguồn.",
            ));
        }
        Ok(())
    }

    // Bind the retained timestamp to the exact journal row and destination.
    // Keep neither the old path nor the payload in a second copy of the log.
    fn move_proof(
        conn: &Connection,
        id: &str,
        root: &Path,
        time: &str,
    ) -> AppResult<Option<String>> {
        use sha2::{Digest, Sha256};
        let input = conn
            .query_row(
                "SELECT json_array(operation_uuid, staging_path, started_at, payload_json,
                               workspace.value, storage.value, ?3)
             FROM op_journal
             JOIN app_meta workspace ON workspace.key='workspace_uuid'
             JOIN app_meta storage ON storage.key='storage_root' AND storage.value=?2
             WHERE operation_uuid=?1 AND op_type='import_commit' AND status='running'
               AND ended_at IS NULL AND staging_path IS NOT NULL
               AND julianday(?3)>=julianday(started_at)
               AND CASE WHEN json_valid(payload_json) THEN
                   json_extract(payload_json,'$.workspace')=workspace.value
                   AND json_type(payload_json,'$.backup_temp') IS NULL ELSE 0 END",
                params![id, root.to_str(), time],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(input.map(|data| hex::encode(Sha256::digest(data.as_bytes()))))
    }

    // Called only with an exclusive migration lease. Never probe the old root.
    fn close_detached_import(
        &self,
        id: &str,
        kind: &str,
        path: &Path,
        now: &str,
    ) -> AppResult<bool> {
        let root = self.root_path();
        let base = root.join("staging");
        let local = base.join(format!("import-{id}"));
        let canonical = root.canonicalize()?;
        let foreign = path != local;
        if foreign {
            let Some(old) = path.parent().and_then(Path::parent) else {
                return Ok(false);
            };
            if kind != "import_commit"
                || !old.is_absolute()
                || old
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
                || old.starts_with(&root)
                || root.starts_with(old)
                || old.starts_with(&canonical)
                || canonical.starts_with(old)
                || path != old.join("staging").join(format!("import-{id}"))
            {
                return Ok(false);
            }
        } else if kind != "import_preview" {
            return Ok(false);
        }
        let absent = |p: &Path| {
            matches!(fs::symlink_metadata(p),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        };
        let temp = self
            .backups_dir()
            .join("pre-import-replace")
            .join(format!(".backup-{id}.tmp"));
        if !fs::symlink_metadata(&base)?.is_dir()
            || !absent(&local)
            || !self.check_backup_path(&temp)?
            || !absent(&temp)
        {
            return Ok(false);
        }
        let Some(workspace) = self.get_meta("workspace_uuid")? else {
            return Ok(false);
        };
        if uuid::Uuid::parse_str(&workspace).is_err() {
            return Ok(false);
        }
        // Preserve the original path and failure state. No successful commit is inferred.
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let key = format!("import_move_proof_{id}");
        let mut retained = false;
        if foreign {
            let saved: Option<String> = tx
                .query_row("SELECT value FROM app_meta WHERE key=?1", [&key], |r| {
                    r.get(0)
                })
                .optional()?;
            if let Some((time, digest)) =
                saved.and_then(|s| serde_json::from_str::<(String, String)>(&s).ok())
            {
                retained = Self::move_proof(&tx, id, &canonical, &time)? == Some(digest);
            }
        }
        let changed = tx.execute(
            "UPDATE op_journal SET status='needs_review', ended_at=?1
             WHERE operation_uuid=?2 AND op_type=?3 AND staging_path=?4 AND ended_at IS NULL
             AND (status='running' OR (NOT ?5 AND status='needs_review'))
             AND (NOT ?5 OR ((SELECT value FROM app_meta WHERE key='storage_root')=?6
                 AND (?9 OR EXISTS(SELECT 1 FROM logs WHERE op_type='storage' AND message=?7
                            AND julianday(timestamp)>=julianday(op_journal.started_at)))))
             AND CASE WHEN json_valid(payload_json) THEN
                 json_extract(payload_json,'$.workspace')=?8
                 AND json_type(payload_json,'$.dev')='integer' AND json_extract(payload_json,'$.dev')>=0
                 AND json_type(payload_json,'$.ino')='integer' AND json_extract(payload_json,'$.ino')>0
                 AND json_type(payload_json,'$.digest')='text' AND length(json_extract(payload_json,'$.digest'))=64
                 AND json_extract(payload_json,'$.digest') NOT GLOB '*[^a-f0-9]*'
                 AND json_type(payload_json,'$.backup_temp') IS NULL
                 AND json_type(payload_json,'$.temp_dev') IS NULL
                 AND json_type(payload_json,'$.temp_ino') IS NULL ELSE 0 END",
            params![now, id, kind, path.to_str(), foreign, canonical.to_str(),
                format!("Đã chuyển thư mục thư viện sang {}", canonical.display()), workspace, retained],
        )?;
        if changed == 1 && foreign {
            tx.execute("DELETE FROM app_meta WHERE key=?1", [&key])?;
        }
        tx.commit()?;
        Ok(changed == 1)
    }

    fn recover_journal(&self, imports_only: bool) -> AppResult<usize> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(if imports_only {
            Self::UNFINISHED_IMPORTS
        } else {
            "SELECT operation_uuid, op_type, staging_path FROM op_journal WHERE status IN ('running','cleanup')"
        })?;
        let stuck: Vec<(String, String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        drop(conn);
        let mut recovered = 0;
        let now = Utc::now().to_rfc3339();
        for (op_id, op_type, staging) in &stuck {
            let mut _owner = None;
            if matches!(
                op_type.as_str(),
                "import_inspect" | "import_preview" | "import_commit" | "import_cancel"
            ) {
                if self.owns_import(op_id) {
                    continue;
                }
                let Some(path) = staging.as_deref().map(Path::new) else {
                    continue;
                };
                let base = self.root_path().join("staging");
                if !uuid::Uuid::parse_str(op_id).is_ok_and(|v| v.to_string() == *op_id) {
                    continue;
                }
                if imports_only && self.close_detached_import(op_id, op_type, path, &now)? {
                    recovered += 1;
                    continue;
                }
                if path != base.join(format!("import-{op_id}"))
                    || base.is_symlink()
                {
                    continue;
                }
                // Cleanup can have finished on disk just before the process stopped.
                if matches!(fs::symlink_metadata(path), Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
                    // A missing staging directory alone does not prove that a
                    // separate temporary backup has also been cleaned up.
                    let temp = self.backups_dir().join("pre-import-replace")
                        .join(format!(".backup-{op_id}.tmp"));
                    let temp_absent = self.check_backup_path(&temp).is_ok_and(|v| v) && matches!(fs::symlink_metadata(&temp),
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound);
                    let conn = self.conn.lock().unwrap();
                    recovered += conn.execute(
                        "UPDATE op_journal SET status='recovered_interrupted',ended_at=?3 WHERE operation_uuid=?1 AND staging_path=?2 AND status='cleanup'
                         AND CASE WHEN json_valid(payload_json) THEN
                             json_extract(payload_json,'$.backup_temp') IS NULL OR
                             (?4 AND json_extract(payload_json,'$.backup_temp')=?5) ELSE 0 END",
                        params![op_id,staging,now,temp_absent,temp.to_str()])?;
                    conn.execute("UPDATE op_journal SET status='needs_review' WHERE operation_uuid=?1 AND staging_path=?2 AND status='running'", params![op_id,staging])?;
                    continue;
                }
                let Ok(lock) = storage_gate(path, true) else {
                    continue;
                };
                let locked = lock.metadata()?;
                _owner = Some(lock);
                let payload = self.conn.lock().unwrap().query_row(
                    "SELECT payload_json FROM op_journal WHERE operation_uuid=?1 AND op_type=?2 AND staging_path=?3
                     AND (status IN ('running','cleanup') OR (?4 AND status='needs_review' AND ended_at IS NULL))",
                    params![op_id,op_type,staging,imports_only],|r|r.get::<_,String>(0),
                ).optional()?;
                let Some(payload) = payload else {
                    continue;
                };
                if imports_only {
                    let current = fs::symlink_metadata(path)?;
                    if (current.dev(), current.ino()) != (locked.dev(), locked.ino()) {
                        continue;
                    }
                    // If the final SQL write fails after removal, a subsequent
                    // attempt can safely finish the interrupted cleanup.
                    if self.conn.lock().unwrap().execute(
                        "UPDATE op_journal SET status='cleanup' WHERE operation_uuid=?1
                         AND op_type=?2 AND staging_path=?3 AND payload_json=?4 AND ended_at IS NULL
                         AND status IN ('running','cleanup','needs_review')",
                        params![op_id, op_type, staging, payload],
                    )? != 1 {
                        continue;
                    }
                }
                if self.cleanup_import_files(op_id, path, &payload).is_err() {
                    self.conn.lock().unwrap().execute(
                        "UPDATE op_journal SET status='needs_review' WHERE operation_uuid=?1",
                        [op_id],
                    )?;
                    continue;
                }
            } else if let Some(sp) = staging {
                let conn = self.conn.lock().unwrap();
                let p = PathBuf::from(sp);
                if op_type=="unlink_alias_v1" {
                    let (status,payload):(String,String)=conn.query_row("SELECT status,payload_json FROM op_journal WHERE operation_uuid=?1",[op_id],|r|Ok((r.get(0)?,r.get(1)?)))?;
                    let data:serde_json::Value=serde_json::from_str(&payload).unwrap_or_default();
                    let workspace:Option<String>=conn.query_row("SELECT value FROM app_meta WHERE key='workspace_uuid'",[],|r|r.get(0)).optional()?;
                    if data["workspace_uuid"].as_str()!=workspace.as_deref() || crate::services::linked_sources::recover(op_id,&status,&p,&payload).is_err(){
                        conn.execute("UPDATE op_journal SET status='needs_review' WHERE operation_uuid=?1",[op_id])?;continue;
                    }
                } else if matches!(op_type.as_str(), "swap" | "remove") {
                    let (status, payload): (String, String) = conn.query_row(
                        "SELECT status,payload_json FROM op_journal WHERE operation_uuid=?1",
                        params![op_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    if Self::recover_mutation(op_id, op_type, &status, &p, &payload).is_err() {
                        conn.execute(
                            "UPDATE op_journal SET status='needs_review' WHERE operation_uuid=?1",
                            params![op_id],
                        )?;
                        conn.execute("INSERT INTO logs(timestamp,op_type,title,message) VALUES(?1,?2,'Cần kiểm tra bản cài','Vị trí đã thay đổi. Đã giữ nguyên bản dự phòng.')",params![now,op_type])?;
                        continue;
                    }
                } else if p.parent() == Some(self.root_path().join("staging").as_path())
                    && !p
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with("import-"))
                    && !p.is_symlink()
                    && p.exists()
                {
                    fs::remove_dir_all(&p)?;
                }
            }
            let conn = self.conn.lock().unwrap();
            recovered += 1;
            conn.execute(
                "UPDATE op_journal SET status = 'recovered_interrupted', ended_at = ?1 WHERE operation_uuid = ?2",
                params![now, op_id],
            )?;
            conn.execute(
                "INSERT INTO logs (timestamp, op_type, title, message) VALUES (?1, ?2, 'Phục hồi nhật ký thao tác', ?3)",
                params![
                    now,
                    op_type,
                    format!("Đã dọn staging từ thao tác gián đoạn ({}).", op_id)
                ],
            )?;
        }
        Ok(recovered)
    }

    /// Enforces log retention policy (§17.4): 30 days or 10 MiB total text.
    pub fn prune_old_logs(&self) -> AppResult<()> {
        let root = self.root_path().canonicalize()?;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let cutoff = (Utc::now() - Duration::days(LOG_RETENTION_DAYS)).to_rfc3339();
        // Compute the same batch as deleting expired entries first, then
        // dropping the oldest 500 remaining entries if still over the cap.
        let total: i64 = tx.query_row(
            "SELECT COALESCE(SUM(LENGTH(title)+LENGTH(message)),0) FROM logs WHERE timestamp>=?1",
            [&cutoff],
            |r| r.get(0),
        )?;
        let limit = if total as u64 > MAX_LOG_BYTES { 500 } else { 0 };
        let batch = "timestamp < ?1 OR log_id IN
            (SELECT log_id FROM logs WHERE timestamp>=?1 ORDER BY log_id LIMIT ?2)";
        let time: Option<String> = tx
            .query_row(
                &format!(
                    "SELECT timestamp FROM logs WHERE ({batch}) AND op_type='storage'
                      AND message=?3 AND julianday(timestamp) IS NOT NULL
                      ORDER BY julianday(timestamp) DESC LIMIT 1"
                ),
                params![
                    cutoff,
                    limit,
                    format!("Đã chuyển thư mục thư viện sang {}", root.display())
                ],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(time) = time {
            let mut stmt = tx.prepare(
                "SELECT operation_uuid, staging_path FROM op_journal WHERE op_type='import_commit'
                 AND status='running' AND ended_at IS NULL AND staging_path IS NOT NULL",
            )?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (id, path) = row?;
                if !uuid::Uuid::parse_str(&id).is_ok_and(|v| v.to_string() == id)
                    || !Path::new(&path).ends_with(format!("staging/import-{id}"))
                    || Path::new(&path).starts_with(&root)
                {
                    continue;
                }
                if let Some(digest) = Self::move_proof(&tx, &id, &root, &time)? {
                    let value = serde_json::to_string(&(&time, digest))?;
                    if tx.execute(
                        "INSERT INTO app_meta(key,value) VALUES (?1,?2)
                         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        params![format!("import_move_proof_{id}"), value],
                    )? != 1
                    {
                        return Err(AppError::validation(
                            "Không lưu được bằng chứng chuyển kho.",
                        ));
                    }
                }
            }
        }
        tx.execute(
            &format!("DELETE FROM logs WHERE {batch}"),
            params![cutoff, limit],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Updates FTS5 row for a single skill.
    pub fn upsert_agent_consumer(
        conn: &Connection,
        physical_key: &str,
        agent_uuid: &str,
        scope: &str,
        project_uuid: Option<&str>,
        availability: &str,
    ) -> AppResult<()> {
        let updated = conn.execute(
            "UPDATE agent_consumers
             SET availability = ?5
             WHERE physical_key = ?1
               AND agent_uuid = ?2
               AND scope = ?3
               AND COALESCE(project_uuid, '') = COALESCE(?4, '')",
            params![physical_key, agent_uuid, scope, project_uuid, availability],
        )?;
        if updated == 0 {
            conn.execute(
                "INSERT INTO agent_consumers (physical_key, agent_uuid, scope, project_uuid, availability)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![physical_key, agent_uuid, scope, project_uuid, availability],
            )?;
        }
        Ok(())
    }

    pub fn upsert_skill_fts(
        conn: &Connection,
        skill_uuid: &str,
        display_name: &str,
        description: &str,
        skill_md: &str,
        active: bool,
    ) -> AppResult<()> {
        conn.execute(
            "DELETE FROM skills_fts WHERE skill_uuid = ?1",
            params![skill_uuid],
        )?;
        if active {
            conn.execute(
                "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                params![skill_uuid, display_name, description, skill_md],
            )?;
        }
        Ok(())
    }

    /// Runs safe garbage collection on unreferenced packages past 30-day grace (§17.4, AC97).
    pub fn gc_unreferenced_packages(&self) -> AppResult<usize> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let cutoff = (now - Duration::days(30)).to_rfc3339();
        let cas = self.cas()?;
        let conn = self.conn.lock().unwrap();

        // Mark packages with zero live refs (skills active/trash, conflict_backups, editor_drafts)
        conn.execute(
            "UPDATE packages SET unreferenced_since = ?1
             WHERE unreferenced_since IS NULL
               AND package_hash NOT IN (SELECT package_hash FROM skills WHERE state IN ('active','trash') AND package_hash IS NOT NULL)
               AND package_hash NOT IN (SELECT package_hash FROM conflict_backups WHERE package_hash IS NOT NULL)
               AND package_hash NOT IN (SELECT base_hash FROM editor_drafts)",
            params![now_str],
        )?;

        // Clear unreferenced_since if re-referenced
        conn.execute(
            "UPDATE packages SET unreferenced_since = NULL
             WHERE unreferenced_since IS NOT NULL
               AND (package_hash IN (SELECT package_hash FROM skills WHERE state IN ('active','trash') AND package_hash IS NOT NULL)
                    OR package_hash IN (SELECT package_hash FROM conflict_backups WHERE package_hash IS NOT NULL)
                    OR package_hash IN (SELECT base_hash FROM editor_drafts))",
            [],
        )?;

        let mut stmt = conn.prepare(
            "SELECT package_hash FROM packages WHERE unreferenced_since IS NOT NULL AND unreferenced_since < ?1",
        )?;
        let expired: Vec<String> = stmt
            .query_map(params![cutoff], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut removed = 0;
        for hash in expired {
            if conn.execute(
                "DELETE FROM packages WHERE package_hash = ?1",
                params![hash],
            )? == 1
            {
                cas.remove_package_dir(&hash)?;
                removed += 1;
            }
        }
        // Only old, unregistered hash directories can be abandoned CAS publishes.
        let root = self.root_path().join("packages");
        for prefix in fs::read_dir(&root)? {
            let prefix = prefix?;
            if !prefix.file_type()?.is_dir() || prefix.file_name().len() != 2 {
                continue;
            }
            for entry in fs::read_dir(prefix.path())? {
                let entry = entry?;
                let hash = entry.file_name().to_string_lossy().to_string();
                if !entry.file_type()?.is_dir() || entry.path() != cas.package_dir(&hash) {
                    continue;
                }
                let age = entry.metadata()?.modified()?.elapsed().unwrap_or_default();
                if age.as_secs() < 30 * 86400 {
                    continue;
                }
                let known:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM packages WHERE package_hash=?1 UNION ALL SELECT 1 FROM editor_drafts WHERE base_hash=?1 UNION ALL SELECT 1 FROM conflict_backups WHERE package_hash=?1)",params![hash],|r|r.get(0))?;
                if !known {
                    cas.remove_package_dir(&hash)?;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    /// Switch DB connection to a migrated storage root (AC33).
    pub(crate) fn switch_storage(
        &self,
        new_root: &Path,
        activate: impl FnOnce() -> AppResult<()>,
    ) -> AppResult<()> {
        let db_path = new_root.join("skill_manager.db");
        let new_conn = Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        new_conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;")?;
        let lease = storage_gate(&new_root.join("staging"), false)?;
        // Keep the original connection and its lease until the watcher and pointer are ready.
        let swap = |conn, root, lease| {
            let mut connection = self.conn.lock().unwrap();
            let mut path = self.library_root.lock().unwrap();
            let mut lifetime = self.lifetime.lock().unwrap();
            (
                std::mem::replace(&mut *connection, conn),
                std::mem::replace(&mut *path, root),
                std::mem::replace(&mut *lifetime, lease),
            )
        };
        let old = swap(new_conn, new_root.to_owned(), lease);
        if let Err(err) = activate() {
            swap(old.0, old.1, old.2);
            return Err(err);
        }
        Ok(())
    }
}

use crate::core::error::AppError;
pub fn startup_root() -> AppResult<PathBuf> { read_root(default_library_root()) }
pub(crate) fn read_root(default:PathBuf) -> AppResult<PathBuf> {
    let pointer = default.join("storage-root.json");
    match std::fs::read(pointer) {
        Ok(data) => {
            let path: PathBuf = serde_json::from_slice(&data).map_err(|_| AppError::validation("Cấu hình kho không hợp lệ."))?;
            if !path.is_absolute() || !path.join("skill_manager.db").is_file() || !path.join("packages").is_dir() {
                return Err(AppError::validation("Không truy cập được thư viện đã chọn. Kiểm tra lại ổ đĩa."));
            }
            Ok(path)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(default),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn persist_root(root: PathBuf, path: &Path, previous: &Path) -> AppResult<()> {
    write_root(root.clone(), path)?;
    if read_root(root.clone()).ok().as_deref() == Some(path) {
        return Ok(());
    }
    if write_root(root.clone(), previous).is_err() || read_root(root).ok().as_deref() != Some(previous) {
        return Err(AppError::conflict(
            "ROOT_UNCERTAIN",
            "Chưa xác minh được kho",
            "Đã giữ cả hai kho vì không xác minh được cấu hình khởi động.",
            None,
        ));
    }
    Err(AppError::validation(
        "Không xác minh được kho mới. Đã giữ kho cũ.",
    ))
}

pub(crate) fn write_root(root: PathBuf, path: &std::path::Path) -> AppResult<()> {
    use std::io::Write;
    std::fs::create_dir_all(&root)?;
    let mut file = tempfile::NamedTempFile::new_in(&root)?;
    file.write_all(&serde_json::to_vec(path)?)?;
    file.as_file().sync_all()?;
    file.persist(root.join("storage-root.json"))
        .map_err(|e| e.error)?;
    Ok(())
}

pub fn default_library_root() -> PathBuf {
    if let Ok(override_dir) = std::env::var("SKILL_MANAGER_DATA_DIR") {
        if !override_dir.trim().is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Skill Manager")
        .join("library")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_db_init_fts5_and_journal_recovery_ac28() {
        let tmp = TempDir::new().unwrap();
        let db = Database::open(tmp.path()).unwrap();
        assert_eq!(
            db.get_meta("schema_version").unwrap().as_deref(),
            Some(CURRENT_SCHEMA_VERSION)
        );

        // Simulate interrupted operation journal + staging folder
        let stuck_stage = tmp.path().join("staging").join("stuck-op");
        fs::create_dir_all(&stuck_stage).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO op_journal (operation_uuid, op_type, status, staging_path, payload_json, started_at)
                 VALUES ('op-1', 'install', 'running', ?1, '{}', ?2)",
                params![stuck_stage.to_string_lossy(), Utc::now().to_rfc3339()],
            )
            .unwrap();
        }
        let recovered = db.recover_interrupted_journal().unwrap();
        assert_eq!(recovered, 1);
        assert!(!stuck_stage.exists());
    }
}
