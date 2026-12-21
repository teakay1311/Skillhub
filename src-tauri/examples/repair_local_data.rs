//! Offline, explicit-root maintenance. Never opens Database (startup has side effects).
//! Run with --help. Audit/plan are read-only; apply/rollback require exclusive leases.
use fs2::FileExt;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use skill_manager_lib::core::{db::Database, validation::validate_display_name};
use std::{
    collections::BTreeMap,
    error::Error,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Change {
    RepairSlug { uuid: String, before: String, after: String, hash: String, revision: i64 },
    Rename {
        uuid: String,
        before: String,
        after: String,
    },
    Reindex {
        uuid: String,
    },
    RemoveOrphan {
        key: String,
    },
    InvalidateCache {
        run_uuid: String,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Plan {
    version: u8,
    root: PathBuf,
    root_identity: String,
    workspace: String,
    fingerprint: String,
    approved_names: BTreeMap<String, String>,
    changes: Vec<Change>,
    review: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Receipt {
    plan: Plan,
    backup: PathBuf,
    backup_sha256: String,
    after_fingerprint: String,
    status: String,
}

fn private_file(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}
fn external_output(path: &Path, root: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize()?;
    if parent.starts_with(root) {
        return Err("Artifacts must be outside the library".into());
    }
    Ok(parent.join(path.file_name().ok_or("Missing output filename")?))
}
fn write_new(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = private_file(path)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    if let Some(parent) = path.parent() {
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > 16 * 1024 * 1024 {
        return Err("Invalid artifact".into());
    }
    Ok(serde_json::from_reader(&mut file)?)
}
fn root_info(root: &Path) -> Result<(PathBuf, String)> {
    let root = root.canonicalize()?;
    let m = fs::symlink_metadata(&root)?;
    if !m.is_dir() {
        return Err("Invalid library root".into());
    }
    Ok((root, format!("{}:{}", m.dev(), m.ino())))
}
fn lease(root: &Path) -> Result<(File, File)> {
    let open = |p: &Path| -> Result<File> {
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(p)?;
        f.try_lock_exclusive()
            .map_err(|_| "Library busy; close Skill Hub first")?;
        Ok(f)
    };
    Ok((open(root)?, open(&root.join("staging"))?))
}
fn connection(root: &Path, write: bool) -> Result<Connection> {
    let root = root.canonicalize()?;
    let db = root.join("skill_manager.db");
    if !fs::symlink_metadata(&db)?.is_file() || db.canonicalize()? != db {
        return Err("Database must be a regular file".into());
    }
    let conn = Connection::open_with_flags(
        &db,
        if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        },
    )?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA busy_timeout=1000;")?;
    check(&conn)?;
    Ok(conn)
}
fn check(conn: &Connection) -> Result<()> {
    let ok: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if ok != "ok" || conn.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err("Database integrity check failed".into());
    }
    let version: String = conn.query_row(
        "SELECT value FROM app_meta WHERE key='schema_version'",
        [],
        |r| r.get(0),
    )?;
    if version != "2" {
        return Err("Unsupported schema".into());
    }
    Ok(())
}
fn file_digest(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}
// Hash logical rows, never export package bodies, tokens or FTS text into artifacts.
fn fingerprint(conn: &Connection) -> Result<String> {
    let mut h = Sha256::new();
    let mut schema = conn.prepare("SELECT name,COALESCE(sql,'') FROM sqlite_master WHERE name NOT GLOB 'sqlite_*' AND name NOT GLOB 'skills_fts_*' ORDER BY type,name")?;
    for row in schema.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (name, sql) = row?;
        h.update((name.len() as u64).to_be_bytes());
        h.update(name);
        h.update((sql.len() as u64).to_be_bytes());
        h.update(sql);
    }
    let mut tables = conn.prepare("SELECT name,sql FROM sqlite_master WHERE type='table' AND name NOT GLOB 'sqlite_*' AND name NOT GLOB 'skills_fts_*' ORDER BY name")?;
    for row in tables.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (name, schema) = row?;
        h.update(schema.as_bytes());
        let quoted = name.replace('"', "\"\"");
        let columns = conn
            .prepare(&format!("SELECT * FROM \"{quoted}\" LIMIT 0"))?
            .column_count();
        let order = (1..=columns)
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{quoted}\" ORDER BY {order}"))?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            h.update([255]);
            for i in 0..columns {
                use rusqlite::types::ValueRef::*;
                let value = match r.get_ref(i)? {
                    Null => vec![0],
                    Integer(v) => [vec![1], v.to_be_bytes().to_vec()].concat(),
                    Real(v) => [vec![2], v.to_bits().to_be_bytes().to_vec()].concat(),
                    Text(v) => [vec![3], v.to_vec()].concat(),
                    Blob(v) => [vec![4], v.to_vec()].concat(),
                };
                h.update((value.len() as u64).to_be_bytes());
                h.update(value);
            }
        }
    }
    Ok(hex::encode(h.finalize()))
}
fn fts_rows(conn: &Connection, id: &str) -> Result<Vec<(String, String, String)>> {
    let mut stmt = conn.prepare("SELECT display_name,description,skill_md FROM skills_fts WHERE skill_uuid=?1 ORDER BY 1,2,3")?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
fn expected_fts(conn: &Connection, id: &str) -> Result<Option<(String, String, String)>> {
    Ok(conn.query_row("SELECT s.display_name,COALESCE(s.description_override,p.yaml_description),p.skill_md_text
        FROM skills s JOIN packages p ON p.package_hash=s.package_hash WHERE s.skill_uuid=?1 AND s.state='active'
        AND p.validation_status='valid' AND p.safety_status='clean'", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?)
}
fn verified_package(root: &Path, conn: &Connection, id: &str) -> Result<bool> {
    let hash: Option<String> = conn
        .query_row(
            "SELECT package_hash FROM skills WHERE skill_uuid=?1 AND state='active'",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Some(hash) = hash else {
        return Ok(true);
    };
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(false);
    }
    let dir = root
        .canonicalize()?
        .join("packages")
        .join(&hash[..2])
        .join(&hash);
    if dir.canonicalize().ok().as_ref() != Some(&dir) {
        return Ok(false);
    }
    let Ok(pkg) = skill_manager_lib::core::cas::inspect_package_dir(&dir, false) else {
        return Ok(false);
    };
    let md: Option<String> = conn
        .query_row(
            "SELECT skill_md_text FROM packages WHERE package_hash=?1",
            [&hash],
            |r| r.get(0),
        )
        .optional()?;
    Ok(pkg.package_hash == hash
        && pkg.validation_error.is_none()
        && pkg.safety_reasons.is_empty()
        && md.as_deref() == Some(&pkg.skill_md_text))
}
// A slug repair trusts immutable package bytes, never a guessed display name.
fn verified_slug(root: &Path, hash: &str) -> Result<Option<String>> {
    if hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_hexdigit()) { return Ok(None); }
    let dir=root.canonicalize()?.join("packages").join(&hash[..2]).join(hash);
    if dir.canonicalize().ok().as_ref()!=Some(&dir) { return Ok(None); }
    let Ok(pkg)=skill_manager_lib::core::cas::inspect_package_dir(&dir,false) else { return Ok(None); };
    if pkg.package_hash!=hash || pkg.validation_error.is_some() || !pkg.safety_reasons.is_empty() { return Ok(None); }
    Ok(pkg.parsed.map(|p|p.name))
}
fn make_plan(root: &Path, conn: &Connection, names: BTreeMap<String, String>) -> Result<Plan> {
    let (root, root_identity) = root_info(root)?;
    let workspace = conn.query_row(
        "SELECT value FROM app_meta WHERE key='workspace_uuid'",
        [],
        |r| r.get(0),
    )?;
    let mut changes = Vec::new();
    let mut renames = Vec::new();
    let mut review = Vec::new();
    for (uuid, after) in &names {
        let clean = validate_display_name(after)?;
        if &clean != after {
            return Err("Explicit names must already be normalized and trimmed".into());
        }
        let before: String = conn.query_row(
            "SELECT display_name FROM skills WHERE skill_uuid=?1 AND state IN ('active','trash')",
            [uuid],
            |r| r.get(0),
        )?;
        if before != *after {
            renames.push(Change::Rename {
                uuid: uuid.clone(),
                before,
                after: after.clone(),
            });
        }
    }
    let mut stmt = conn.prepare("SELECT skill_uuid,display_name FROM skills WHERE state IN ('active','trash') ORDER BY skill_uuid")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, name) = row?;
        if validate_display_name(&name).is_err() && !names.contains_key(&id) {
            review.push(format!("Invalid display name: {id}; explicit --name UUID=VALUE required, no suffix inference"));
        }
    }
    let mut slugs=conn.prepare("SELECT s.skill_uuid,s.slug,p.slug,s.package_hash,s.revision FROM skills s JOIN packages p ON p.package_hash=s.package_hash WHERE s.state IN ('active','trash') AND s.slug<>p.slug ORDER BY s.skill_uuid")?;
    for row in slugs.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?)))? {
        let (uuid,before,after,hash,revision)=row?;
        if verified_slug(&root,&hash)?.as_deref()==Some(after.as_str()) {
            changes.push(Change::RepairSlug{uuid,before,after,hash,revision});
        } else { review.push(format!("Cannot verify slug/package: {uuid}; retain data and inspect trusted backup")); }
    }
    // Slug guards pin the original revision; Rename must not invalidate them inside this plan.
    changes.extend(renames);
    let mut stmt = conn.prepare(
        "SELECT skill_uuid FROM skills UNION SELECT skill_uuid FROM skills_fts ORDER BY 1",
    )?;
    for id in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let id = id?;
        let before = fts_rows(conn, &id)?;
        let mut expected = expected_fts(conn, &id)?;
        if let Some(row) = &mut expected {
            if let Some(name) = names.get(&id) {
                row.0 = name.clone();
            }
        }
        let active_unsafe: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state='active')",
            [&id],
            |r| r.get(0),
        )? && expected.is_none();
        if active_unsafe || !verified_package(&root, conn, &id)? {
            review.push(format!(
                "Cannot safely reconstruct active FTS: {id}; verify package backup"
            ));
            continue;
        }
        if before != expected.into_iter().collect::<Vec<_>>() {
            changes.push(Change::Reindex { uuid: id.clone() });
        }
        if !before.is_empty()
            && conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state='trash')",
                [&id],
                |r| r.get::<_, bool>(0),
            )?
        {
            review.push(format!("Trash item was indexed: {id}; verify historical package from trusted backup, do not infer original hash"));
        }
    }
    let pending: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM op_journal WHERE ended_at IS NULL OR status='needs_review')",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare("SELECT physical_key FROM physical_installations p WHERE ownership IN ('unmanaged','protected')
        AND NOT EXISTS(SELECT 1 FROM agent_consumers a WHERE a.physical_key=p.physical_key)
        AND NOT EXISTS(SELECT 1 FROM observations o WHERE o.physical_key=p.physical_key) ORDER BY physical_key")?;
    for key in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let key = key?;
        if pending || !skill_manager_lib::services::scanner::installation_metadata_can_be_pruned(conn, &key)? {
            review.push(format!("Orphan retained while journal unresolved: {key}"));
        } else {
            changes.push(Change::RemoveOrphan { key });
        }
    }
    let mut stmt=conn.prepare("SELECT run_uuid,scope_json,counts_json FROM scan_runs WHERE status='completed' ORDER BY run_uuid")?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (id, scope, counts) = row?;
        let valid = skill_manager_lib::services::scanner::validated_scan_cache_version(
            &id, &counts, &scope,
        ) == Some(2);
        if !valid {
            changes.push(Change::InvalidateCache { run_uuid: id });
        }
    }
    Ok(Plan {
        version: 1,
        root,
        root_identity,
        workspace,
        fingerprint: fingerprint(conn)?,
        approved_names: names,
        changes,
        review,
    })
}
fn execute(root: &Path, conn: &Connection, changes: &[Change]) -> Result<()> {
    for c in changes {
        match c {
            Change::RepairSlug {uuid,before,after,hash,revision} => {
                if verified_slug(root,hash)?.as_deref()!=Some(after.as_str()) { return Err("Package changed; refusing slug repair".into()); }
                let changed=conn.execute("UPDATE skills SET slug=?2,revision=revision+1,updated_at=?3 WHERE skill_uuid=?1 AND slug=?4 AND package_hash=?5 AND revision=?6 AND state IN ('active','trash')",params![uuid,after,chrono::Utc::now().to_rfc3339(),before,hash,revision])?;
                if changed!=1 { return Err("Skill changed; refusing slug repair".into()); }
            }
            Change::Rename { uuid, after, .. } => {
                conn.execute("UPDATE skills SET display_name=?2,revision=revision+1,updated_at=?3 WHERE skill_uuid=?1", params![uuid,after,chrono::Utc::now().to_rfc3339()])?;
            }
            Change::Reindex { uuid } => {
                if !verified_package(root, conn, uuid)? {
                    return Err("Package changed; refusing index repair".into());
                }
                if let Some((n, d, md)) = expected_fts(conn, uuid)? {
                    Database::upsert_skill_fts(conn, uuid, &n, &d, &md, true)?;
                } else {
                    Database::upsert_skill_fts(conn, uuid, "", "", "", false)?;
                }
            }
            Change::RemoveOrphan { key } => {
                skill_manager_lib::services::scanner::remove_orphan_installation_metadata(conn, key)?;
            }
            Change::InvalidateCache { run_uuid } => {
                conn.execute(
                    "UPDATE scan_runs SET status='invalidated' WHERE run_uuid=?1",
                    [run_uuid],
                )?;
            }
        }
    }
    if changes.iter().any(|c| matches!(c, Change::Rename { .. } | Change::RepairSlug { .. })) {
        conn.execute("UPDATE sync_stores SET paused=1,dirty_pending=1", [])?;
        conn.execute("INSERT INTO app_meta(key,value) VALUES ('sync_dirty_since',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [chrono::Utc::now().timestamp().to_string()])?;
    }
    if changes.iter().any(|c| matches!(c, Change::InvalidateCache { .. })) {
        skill_manager_lib::services::scanner::remember_cache_invalidations(conn)?;
    }
    if changes.iter().any(|c| !matches!(c, Change::InvalidateCache { .. })) {
        skill_manager_lib::services::scanner::remember_unscoped_rescan(conn)?;
    }
    check(conn)
}
fn apply(root: &Path, plan: &Plan, out: &Path) -> Result<()> {
    let (root, _) = root_info(root)?;
    let _leases = lease(&root)?;
    let mut conn = connection(&root, true)?;
    if make_plan(&root, &conn, plan.approved_names.clone())? != *plan {
        return Err("Stale or edited plan; audit again".into());
    }
    let out = external_output(out, &root)?;
    if out.exists() {
        return Err("Receipt already exists".into());
    }
    let backup = out.with_extension("before.sqlite");
    private_file(&backup)?.sync_all()?;
    conn.execute(
        "VACUUM main INTO ?1",
        [backup.to_str().ok_or("Invalid backup path")?],
    )?;
    File::open(&backup)?.sync_all()?;
    let backup_conn = Connection::open_with_flags(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    check(&backup_conn)?;
    if fingerprint(&backup_conn)? != plan.fingerprint {
        return Err("Snapshot verification failed".into());
    }
    drop(backup_conn);
    let backup_sha256 = file_digest(&backup)?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if fingerprint(&tx)? != plan.fingerprint {
        return Err("Data changed while snapshotting".into());
    }
    execute(&root, &tx, &plan.changes)?;
    let receipt = Receipt {
        plan: plan.clone(),
        backup,
        backup_sha256,
        after_fingerprint: fingerprint(&tx)?,
        status: "prepared".into(),
    };
    // Receipt is durable before commit: after a crash either before/after fingerprint can be recognized.
    write_new(&out, &receipt)?;
    tx.commit()?;
    Ok(())
}
fn rollback(root: &Path, receipt: &Receipt) -> Result<()> {
    let (root, identity) = root_info(root)?;
    if root != receipt.plan.root || identity != receipt.plan.root_identity {
        return Err("Wrong library".into());
    }
    let _leases = lease(&root)?;
    let mut conn = connection(&root, true)?;
    if fingerprint(&conn)? == receipt.plan.fingerprint {
        return Ok(());
    }
    if file_digest(&receipt.backup)? != receipt.backup_sha256 {
        return Err("Backup checksum mismatch".into());
    }
    let backup = receipt.backup.canonicalize()?;
    if backup.starts_with(&root) {
        return Err("Backup must be external".into());
    }
    conn.execute(
        "ATTACH DATABASE ?1 AS prior",
        [backup.to_str().ok_or("Invalid path")?],
    )?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if fingerprint(&tx)? != receipt.after_fingerprint {
        return Err("Newer data detected; refusing rollback".into());
    }
    for c in receipt.plan.changes.iter().rev() {
        match c {
            Change::RepairSlug {uuid,..} => {
                tx.execute("UPDATE skills SET (slug,revision,updated_at)=(SELECT slug,revision,updated_at FROM prior.skills WHERE skill_uuid=?1) WHERE skill_uuid=?1",[uuid])?;
            }
            Change::Rename { uuid, .. } => {
                tx.execute("UPDATE skills SET (display_name,revision,updated_at)=(SELECT display_name,revision,updated_at FROM prior.skills WHERE skill_uuid=?1) WHERE skill_uuid=?1",[uuid])?;
            }
            Change::Reindex { uuid } => {
                tx.execute("DELETE FROM skills_fts WHERE skill_uuid=?1", [uuid])?;
                tx.execute("INSERT INTO skills_fts(skill_uuid,display_name,description,skill_md) SELECT skill_uuid,display_name,description,skill_md FROM prior.skills_fts WHERE skill_uuid=?1",[uuid])?;
            }
            Change::RemoveOrphan { key } => {
                tx.execute("INSERT INTO physical_installations SELECT * FROM prior.physical_installations WHERE physical_key=?1",[key])?;
                let meta = format!("{}{key}", skill_manager_lib::services::scanner::INSTALLATION_POLICY_META_PREFIX);
                tx.execute("INSERT INTO app_meta SELECT * FROM prior.app_meta WHERE key=?1", [meta])?;
            }
            Change::InvalidateCache { run_uuid } => {
                tx.execute("UPDATE scan_runs SET status=(SELECT status FROM prior.scan_runs WHERE run_uuid=?1) WHERE run_uuid=?1",[run_uuid])?;
            }
        }
    }
    if receipt.plan.changes.iter().any(|c|matches!(c,Change::RemoveOrphan{..})) {
        let pattern=format!("{}*",skill_manager_lib::services::scanner::SOURCE_ENTRIES_META_PREFIX);
        tx.execute("DELETE FROM app_meta WHERE key GLOB ?1",[&pattern])?;
        tx.execute("INSERT INTO app_meta SELECT * FROM prior.app_meta WHERE key GLOB ?1",[&pattern])?;
    }
    if receipt
        .plan
        .changes
        .iter()
        .any(|c| matches!(c, Change::Rename { .. } | Change::RepairSlug { .. }))
    {
        tx.execute("DELETE FROM sync_stores", [])?;
        tx.execute(
            "INSERT INTO sync_stores SELECT * FROM prior.sync_stores",
            [],
        )?;
        tx.execute("DELETE FROM app_meta WHERE key='sync_dirty_since'", [])?;
        tx.execute(
            "INSERT INTO app_meta SELECT * FROM prior.app_meta WHERE key='sync_dirty_since'",
            [],
        )?;
    }
    if !receipt.plan.changes.is_empty() {
        tx.execute("DELETE FROM app_meta WHERE key='needs_rescan'", [])?;
        tx.execute(
            "INSERT INTO app_meta SELECT * FROM prior.app_meta WHERE key='needs_rescan'",
            [],
        )?;
        let key = skill_manager_lib::services::scanner::SCAN_RESCAN_META;
        tx.execute("DELETE FROM app_meta WHERE key=?1", [key])?;
        tx.execute("INSERT INTO app_meta SELECT * FROM prior.app_meta WHERE key=?1", [key])?;
        for key in skill_manager_lib::services::scanner::SCAN_UNSCOPED_META_KEYS {
            tx.execute("DELETE FROM app_meta WHERE key=?1", [key])?;
            tx.execute("INSERT INTO app_meta SELECT * FROM prior.app_meta WHERE key=?1", [key])?;
        }
    }
    check(&tx)?;
    if fingerprint(&tx)? != receipt.plan.fingerprint {
        return Err("Rollback verification failed".into());
    }
    tx.commit()?;
    Ok(())
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args[0] == "--help" {
        println!("repair_local_data audit|plan --root ROOT --out JSON [--name UUID=VALUE]\nrepair_local_data apply --root ROOT --plan JSON --out RECEIPT\nrepair_local_data rollback --root ROOT --receipt JSON\nExplicit root only. No startup, network, Keychain or automatic source-data repair.");
        return Ok(());
    }
    let action = &args[0];
    let mut values = BTreeMap::new();
    let mut names = BTreeMap::new();
    if (args.len() - 1) % 2 != 0 {
        return Err("Expected --key VALUE pairs".into());
    }
    for pair in args[1..].chunks(2) {
        if pair[0] == "--name" {
            let (id, name) = pair[1].split_once('=').ok_or("Expected UUID=VALUE")?;
            names.insert(id.into(), name.into());
        } else if matches!(
            pair[0].as_str(),
            "--root" | "--out" | "--plan" | "--receipt"
        ) {
            if values.insert(pair[0].as_str(), pair[1].as_str()).is_some() {
                return Err("Duplicate option".into());
            }
        } else {
            return Err("Unknown option".into());
        }
    }
    let get =
        |key: &str| -> Result<&Path> { Ok(Path::new(*values.get(key).ok_or("Missing option")?)) };
    let (root, _) = root_info(get("--root")?)?;
    match action.as_str() {
        "audit" | "plan" => {
            let _leases = lease(&root)?;
            let conn = connection(&root, false)?;
            conn.execute_batch("BEGIN")?;
            let plan = make_plan(&root, &conn, names)?;
            write_new(&external_output(get("--out")?, &root)?, &plan)?;
            conn.execute_batch("ROLLBACK")?;
            println!(
                "{} proposed changes, {} review items. Source data unchanged.",
                plan.changes.len(),
                plan.review.len()
            );
        }
        "apply" => {
            apply(&root, &read_json(get("--plan")?)?, get("--out")?)?;
            println!("Applied; durable receipt and SQLite snapshot created.");
        }
        "rollback" => {
            rollback(&root, &read_json(get("--receipt")?)?)?;
            println!("Rollback verified.");
        }
        _ => return Err("Unknown operation".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn combined_fixture(state: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t=tempfile::tempdir().unwrap();let root=t.path().join("library");let db=Database::open(&root).unwrap();
        let source=t.path().join("pkg");fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"),"---\nname: correct-slug\ndescription: QA\n---\n\nOriginal bytes\n").unwrap();
        let pkg=db.cas().unwrap().store_package(&source,false).unwrap();
        {let conn=db.conn.lock().unwrap();skill_manager_lib::services::library::store_package_metadata_tx(&conn,&pkg).unwrap();
        conn.execute("INSERT INTO skills(skill_uuid,display_name,description_override,group_uuid,slug,package_hash,revision,state,created_at,updated_at) VALUES ('combined','Old label','Keep override',?1,'old-slug',?2,3,?3,'qa','qa')",params![skill_manager_lib::core::models::UNGROUPED_UUID,pkg.package_hash,state]).unwrap();}
        let file=db.cas().unwrap().package_dir(&pkg.package_hash).join("SKILL.md");drop(db);(t,root,file)
    }
    #[test]
    fn r2_combined_metadata_is_atomic_and_reversible_for_active_and_trash() {
        for state in ["active","trash"] {
            let (t,root,file)=combined_fixture(state);let bytes=fs::read(&file).unwrap();
            let conn=connection(&root,true).unwrap();
            conn.execute("INSERT INTO skills(skill_uuid,display_name,description_override,group_uuid,slug,package_hash,revision,state,created_at,updated_at) SELECT 'combined-other','Other label',description_override,group_uuid,slug,package_hash,revision,state,created_at,updated_at FROM skills WHERE skill_uuid='combined'",[]).unwrap();
            let before=fingerprint(&conn).unwrap();
            let identity:(String,String,String,String)=conn.query_row("SELECT skill_uuid,group_uuid,package_hash,state FROM skills WHERE skill_uuid='combined'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
            let plan=make_plan(&root,&conn,BTreeMap::from([("combined".into(),"Approved label".into()),("combined-other".into(),"Approved other".into())])).unwrap();drop(conn);
            let out=t.path().join("receipt.json");let result=apply(&root,&plan,&out);println!("R2_COMBINED state={state} result={:?}",result.as_ref().map(|_|()).map_err(|e|e.to_string()));
            result.unwrap();let conn=connection(&root,false).unwrap();
            let changed:(String,String,i64,String)=conn.query_row("SELECT display_name,slug,revision,description_override FROM skills WHERE skill_uuid='combined'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
            assert_eq!(changed,("Approved label".into(),"correct-slug".into(),5,"Keep override".into()));
            assert_eq!(conn.query_row("SELECT display_name,slug,revision FROM skills WHERE skill_uuid='combined-other'",[],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?))).unwrap(),("Approved other".into(),"correct-slug".into(),5));
            assert_eq!(identity,conn.query_row("SELECT skill_uuid,group_uuid,package_hash,state FROM skills WHERE skill_uuid='combined'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap());
            let fts=fts_rows(&conn,"combined").unwrap();if state=="active" {assert_eq!(fts[0].0,"Approved label");} else {assert!(fts.is_empty());}
            check(&conn).unwrap();drop(conn);assert_eq!(fs::read(file).unwrap(),bytes);
            rollback(&root,&read_json::<Receipt>(&out).unwrap()).unwrap();assert_eq!(fingerprint(&connection(&root,false).unwrap()).unwrap(),before);
        }
    }
    #[test]
    fn r2_combined_sql_abort_and_stale_revision_or_cas_never_publish_partial_data() {
        for fault in ["sql","revision","cas"] {
            let (t,root,file)=combined_fixture("active");let conn=connection(&root,true).unwrap();
            if fault=="sql" {conn.execute_batch("CREATE TRIGGER reject_rename BEFORE UPDATE OF display_name ON skills BEGIN SELECT RAISE(ABORT,'r2-injected'); END;").unwrap();}
            let plan=make_plan(&root,&conn,BTreeMap::from([("combined".into(),"Approved label".into())])).unwrap();
            if fault=="revision" {conn.execute("UPDATE skills SET revision=revision+1 WHERE skill_uuid='combined'",[]).unwrap();}
            if fault=="cas" {fs::write(file,"changed package").unwrap();}
            let before=fingerprint(&conn).unwrap();drop(conn);let out=t.path().join("failed.json");
            assert!(apply(&root,&plan,&out).is_err());assert!(!out.exists());assert_eq!(fingerprint(&connection(&root,false).unwrap()).unwrap(),before);
        }
    }
    #[test]
    fn repair_ag01_slug_plan_is_verified_atomic_and_reversible_without_touching_package() {
        let (t,root)=fixture();
        let db=Database::open(&root).unwrap();
        let source=t.path().join("package");fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"),"---\nname: correct-slug\ndescription: Original description\n---\n\nOriginal bytes\n").unwrap();
        let pkg=db.cas().unwrap().store_package(&source,false).unwrap();
        {let conn=db.conn.lock().unwrap();
        skill_manager_lib::services::library::store_package_metadata_tx(&conn,&pkg).unwrap();
        conn.execute("INSERT INTO skills(skill_uuid,display_name,description_override,group_uuid,slug,package_hash,revision,state,created_at,updated_at) VALUES ('slug-qa','Keep label','Keep override',?1,'old-slug',?2,3,'active',?3,?3)",params![skill_manager_lib::core::models::UNGROUPED_UUID,pkg.package_hash,chrono::Utc::now().to_rfc3339()]).unwrap();}
        let package_file=db.cas().unwrap().package_dir(&pkg.package_hash).join("SKILL.md");let bytes=fs::read(&package_file).unwrap();drop(db);
        let conn=connection(&root,false).unwrap();let plan=make_plan(&root,&conn,BTreeMap::new()).unwrap();drop(conn);
        assert!(plan.changes.iter().any(|c|matches!(c,Change::RepairSlug{uuid,after,..} if uuid=="slug-qa" && after=="correct-slug")));
        assert_eq!(connection(&root,false).unwrap().query_row("SELECT slug FROM skills WHERE skill_uuid='slug-qa'",[],|r|r.get::<_,String>(0)).unwrap(),"old-slug");
        let out=t.path().join("slug-receipt.json");apply(&root,&plan,&out).unwrap();let receipt:Receipt=read_json(&out).unwrap();
        let conn=connection(&root,false).unwrap();
        let row:(String,String,String,i64)=conn.query_row("SELECT slug,display_name,description_override,revision FROM skills WHERE skill_uuid='slug-qa'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!(row,("correct-slug".into(),"Keep label".into(),"Keep override".into(),4));
        assert!(!make_plan(&root,&conn,BTreeMap::new()).unwrap().changes.iter().any(|c|matches!(c,Change::RepairSlug{..})));drop(conn);
        assert!(apply(&root,&plan,&t.path().join("repeat.json")).is_err());
        assert_eq!(fs::read(&package_file).unwrap(),bytes);
        rollback(&root,&receipt).unwrap();assert_eq!(connection(&root,false).unwrap().query_row("SELECT slug FROM skills WHERE skill_uuid='slug-qa'",[],|r|r.get::<_,String>(0)).unwrap(),"old-slug");
        let conn=connection(&root,true).unwrap();conn.execute("UPDATE skills SET revision=revision+1 WHERE skill_uuid='slug-qa'",[]).unwrap();drop(conn);
        assert!(apply(&root,&plan,&t.path().join("stale.json")).is_err());
    }
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let mut t = if let Ok(dir) = std::env::var("SKILLHUB_REPAIR_EVIDENCE") {
            fs::create_dir_all(&dir).unwrap();
            tempfile::Builder::new()
                .prefix("repair-qa-")
                .tempdir_in(dir)
                .unwrap()
        } else {
            tempfile::tempdir().unwrap()
        };
        if std::env::var_os("SKILLHUB_REPAIR_EVIDENCE").is_some() {
            t.disable_cleanup(true);
        }
        let root = t.path().join("library");
        let db = Database::open(&root).unwrap();
        db.conn.lock().unwrap().execute("INSERT INTO physical_installations(physical_key,canonical_path,ownership,presence,integrity,safety,verified_at) VALUES ('ghost','/qa/ghost','unmanaged','present','same','valid','qa')",[]).unwrap();
        db.conn.lock().unwrap().execute("INSERT INTO app_meta(key,value) VALUES (?1,?2)",
            params![format!("{}ghost", skill_manager_lib::services::scanner::INSTALLATION_POLICY_META_PREFIX),
            r#"{"version":1,"base_ownership":"unmanaged","sources":[]}"#]).unwrap();
        db.conn.lock().unwrap().execute("INSERT INTO skills_fts(skill_uuid,display_name,description,skill_md) VALUES ('gone','gone','','DO_NOT_EXPORT_SECRET')",[]).unwrap();
        drop(db);
        (t, root)
    }
    #[test]
    fn repair_unscoped_warning_epoch_roundtrip_with_existing_root_requirements() {
        use skill_manager_lib::{core::ops::OperationManager,services::{agents::{agent_save,AgentSaveInput},scanner::*}};
        use std::os::unix::fs::PermissionsExt;
        for prior_cause in ["none","legacy","epoch"] {
            let (t,root)=fixture();let db=Database::open(&root).unwrap();let ops=OperationManager::new();
            let source=t.path().join("agent");fs::create_dir_all(source.join("demo")).unwrap();
            fs::write(source.join("demo/SKILL.md"),"---\nname: demo\ndescription: QA\n---\nBody").unwrap();
            let a=agent_save(&db,AgentSaveInput{agent_uuid:None,display_name:"QA".into(),global_root:source.to_str().unwrap().into(),supports_project:false,project_subdir:None}).unwrap();
            let options=||ScanStartOptions{agent_uuids:Some(vec![a.agent_uuid.clone()]),include_projects:false,codex_config_override:Some(t.path().join("absent"))};
            let first=scan_start(&db,&ops,options(),None).unwrap();
            db.conn.lock().unwrap().execute("UPDATE scan_runs SET status='invalidated' WHERE run_uuid=?1",[first.run_uuid]).unwrap();
            fs::set_permissions(&source,fs::Permissions::from_mode(0)).unwrap();
            let failed=scan_start(&db,&ops,options(),None).unwrap();
            fs::set_permissions(&source,fs::Permissions::from_mode(0o700)).unwrap();assert!(!failed.errors.is_empty());
            let requirements:serde_json::Value=serde_json::from_str(&db.get_meta(SCAN_RESCAN_META).unwrap().unwrap()).unwrap();
            assert!(!requirements["pending"].as_array().unwrap().is_empty());assert!(!requirements["dirty_roots"].as_array().unwrap().is_empty());
            if prior_cause=="legacy" {db.set_meta(SCAN_UNSCOPED_META_KEYS[0],"1").unwrap();}
            if prior_cause=="epoch" {remember_unscoped_rescan(&db.conn.lock().unwrap()).unwrap();}
            let prior_sticky=db.get_meta(SCAN_UNSCOPED_META_KEYS[0]).unwrap();
            let prior_epoch=db.get_meta(SCAN_UNSCOPED_META_KEYS[1]).unwrap();drop(db);
            let conn=connection(&root,false).unwrap();let plan=make_plan(&root,&conn,BTreeMap::new()).unwrap();drop(conn);
            let out=t.path().join("epoch-receipt.json");apply(&root,&plan,&out).unwrap();let receipt:Receipt=read_json(&out).unwrap();
            let conn=connection(&root,false).unwrap();
            assert_eq!(conn.query_row("SELECT value FROM app_meta WHERE key=?1",[SCAN_UNSCOPED_META_KEYS[0]],|r|r.get::<_,String>(0)).unwrap(),"1");
            let epoch:String=conn.query_row("SELECT value FROM app_meta WHERE key=?1",[SCAN_UNSCOPED_META_KEYS[1]],|r|r.get(0)).unwrap();
            assert_ne!(Some(epoch.clone()),prior_epoch);drop(conn);
            rollback(&root,&receipt).unwrap();
            let conn=connection(&root,false).unwrap();assert_eq!(fingerprint(&conn).unwrap(),plan.fingerprint);
            for (key,expected) in [(SCAN_UNSCOPED_META_KEYS[0],prior_sticky),(SCAN_UNSCOPED_META_KEYS[1],prior_epoch)] {
                assert_eq!(conn.query_row("SELECT value FROM app_meta WHERE key=?1",[key],|r|r.get::<_,String>(0)).optional().unwrap(),expected);
            }
            drop(conn);
            let out=t.path().join("second-receipt.json");apply(&root,&plan,&out).unwrap();let second:Receipt=read_json(&out).unwrap();
            let db=Database::open(&root).unwrap();scan_start(&db,&ops,options(),None).unwrap();
            assert!(scan_cache_requires_rescan(&db).unwrap(),"partial recovery must retain the maintenance cause");drop(db);
            assert!(rollback(&root,&second).is_err(),"new scan must invalidate rollback receipt");
        }
    }

    #[test]
    fn repair_invalid_cache_barrier_apply_and_exact_rollback() {
        use skill_manager_lib::{core::ops::OperationManager, services::{agents::{agent_save, AgentSaveInput}, scanner::{scan_start, scan_last_result, scan_cache_requires_rescan, ScanStartOptions}}};
        let (t, root) = fixture();
        let db = Database::open(&root).unwrap(); let ops = OperationManager::new();
        let source = t.path().join("agent"); fs::create_dir_all(source.join("demo")).unwrap();
        fs::write(source.join("demo/SKILL.md"), "---\nname: demo\ndescription: QA\n---\nBody").unwrap();
        let a = agent_save(&db, AgentSaveInput { agent_uuid: None, display_name: "QA".into(),
            global_root: source.to_string_lossy().into(), supports_project: false, project_subdir: None }).unwrap();
        let options = || ScanStartOptions { agent_uuids: Some(vec![a.agent_uuid.clone()]),
            include_projects: false, codex_config_override: Some(root.join("absent-config")) };
        scan_start(&db, &ops, options(), None).unwrap();
        let latest = scan_start(&db, &ops, options(), None).unwrap();
        db.conn.lock().unwrap().execute("UPDATE scan_runs SET counts_json='{}' WHERE run_uuid=?1", [&latest.run_uuid]).unwrap();
        // Legacy data has policy/history but no canonical root registry yet.
        db.conn.lock().unwrap().execute("DELETE FROM app_meta WHERE key GLOB 'source_entries_v1:*'", []).unwrap();
        drop(db);
        let conn = connection(&root, false).unwrap(); let plan = make_plan(&root, &conn, BTreeMap::new()).unwrap();
        assert!(plan.changes.iter().any(|c| matches!(c, Change::InvalidateCache {run_uuid} if run_uuid == &latest.run_uuid)));
        drop(conn);
        let receipt_file = t.path().join("cache-receipt.json"); apply(&root, &plan, &receipt_file).unwrap();
        let receipt: Receipt = read_json(&receipt_file).unwrap();
        assert!(connection(&root,false).unwrap().prepare("SELECT 1 FROM app_meta WHERE key GLOB 'source_entries_v1:*'").unwrap().exists([]).unwrap());
        rollback(&root, &receipt).unwrap();
        let conn = connection(&root, false).unwrap();
        assert_eq!(fingerprint(&conn).unwrap(), plan.fingerprint); drop(conn);
        let second_file = t.path().join("cache-receipt-second.json");
        apply(&root, &plan, &second_file).unwrap();
        let receipt: Receipt = read_json(&second_file).unwrap();
        let db = Database::open(&root).unwrap();
        assert!(scan_last_result(&db).unwrap().is_none()); assert!(scan_cache_requires_rescan(&db).unwrap());
        assert!(db.get_meta(skill_manager_lib::services::scanner::SCAN_RESCAN_META).unwrap().unwrap().contains(&latest.run_uuid));
        db.set_meta("new-work", "keep").unwrap(); drop(db);
        assert!(rollback(&root, &receipt).is_err());
        assert_eq!(connection(&root, false).unwrap().query_row("SELECT value FROM app_meta WHERE key='new-work'", [], |r| r.get::<_,String>(0)).unwrap(), "keep");
    }

    #[test]
    fn repair_audit_apply_repeat_rollback_and_newer_data() {
        let (t, root) = fixture();
        let source = fs::read(root.join("skill_manager.db")).unwrap();
        let conn = connection(&root, false).unwrap();
        let plan = make_plan(&root, &conn, BTreeMap::new()).unwrap();
        drop(conn);
        write_new(&t.path().join("audit.json"), &plan).unwrap();
        assert_eq!(fs::read(root.join("skill_manager.db")).unwrap(), source);
        assert_eq!(plan.changes.len(), 2);
        assert!(!serde_json::to_string(&plan)
            .unwrap()
            .contains("DO_NOT_EXPORT_SECRET"));
        let out = t.path().join("receipt.json");
        apply(&root, &plan, &out).unwrap();
        let receipt: Receipt = read_json(&out).unwrap();
        let conn = connection(&root, false).unwrap();
        assert!(make_plan(&root, &conn, BTreeMap::new())
            .unwrap()
            .changes
            .is_empty());
        drop(conn);
        assert!(apply(&root, &plan, &t.path().join("again.json")).is_err());
        rollback(&root, &receipt).unwrap();
        rollback(&root, &receipt).unwrap();
        let conn = connection(&root, false).unwrap();
        assert_eq!(fingerprint(&conn).unwrap(), plan.fingerprint);
        drop(conn);
        apply(&root, &plan, &t.path().join("second.json")).unwrap();
        let receipt: Receipt = read_json(&t.path().join("second.json")).unwrap();
        let conn = connection(&root, true).unwrap();
        conn.execute(
            "INSERT INTO app_meta(key,value) VALUES ('new-work','keep')",
            [],
        )
        .unwrap();
        drop(conn);
        assert!(rollback(&root, &receipt).is_err());
        assert_eq!(
            connection(&root, false)
                .unwrap()
                .query_row("SELECT value FROM app_meta WHERE key='new-work'", [], |r| r
                    .get::<_, String>(0))
                .unwrap(),
            "keep"
        );
    }
    #[test]
    fn repair_busy_stale_edited_and_sql_failure_are_safe() {
        let (t, root) = fixture();
        let db = Database::open(&root).unwrap();
        assert!(lease(&root).is_err());
        drop(db);
        let conn = connection(&root, true).unwrap();
        let plan = make_plan(&root, &conn, BTreeMap::new()).unwrap();
        conn.execute_batch("CREATE TRIGGER fail_repair BEFORE DELETE ON physical_installations BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
        drop(conn);
        assert!(apply(&root, &plan, &t.path().join("stale.json")).is_err());
        let conn = connection(&root, false).unwrap();
        let plan = make_plan(&root, &conn, BTreeMap::new()).unwrap();
        drop(conn);
        let mut edited = plan.clone();
        edited.changes.clear();
        assert!(apply(&root, &edited, &t.path().join("edited.json")).is_err());
        assert!(apply(&root, &plan, &t.path().join("failure.json")).is_err());
        assert_eq!(
            fingerprint(&connection(&root, false).unwrap()).unwrap(),
            plan.fingerprint
        );
        assert!(!t.path().join("failure.json").exists());
    }

    #[test]
    fn repair_explicit_name_pause_sync_and_checksum_rollback() {
        let (t, root) = fixture();
        let conn = connection(&root, true).unwrap();
        conn.execute("INSERT INTO skills(skill_uuid,display_name,group_uuid,slug,revision,state,created_at,updated_at) VALUES ('draft',?1,?2,'demo',1,'active','qa','qa')",params!["x".repeat(250)+" (bản nháp)",skill_manager_lib::core::models::UNGROUPED_UUID]).unwrap();
        conn.execute("INSERT INTO sync_stores(store_uuid,folder_path,display_name,dataset_uuid,enabled,paused,auto_sync,device_uuid,device_name) VALUES ('qa','qa@example.invalid','QA','qa-dataset',1,0,1,'qa-device','QA')",[]).unwrap();
        let audit = make_plan(&root, &conn, BTreeMap::new()).unwrap();
        assert!(!audit
            .changes
            .iter()
            .any(|c| matches!(c, Change::Rename { .. } | Change::RepairSlug { .. })));
        assert!(audit.review.iter().any(|s| s.contains("explicit --name")));
        let names = BTreeMap::from([("draft".into(), "Tên đã duyệt (bản nháp)".into())]);
        let plan = make_plan(&root, &conn, names).unwrap();
        drop(conn);
        let out = t.path().join("rename-receipt.json");
        apply(&root, &plan, &out).unwrap();
        let receipt: Receipt = read_json(&out).unwrap();
        let conn = connection(&root, false).unwrap();
        assert_eq!(
            conn.query_row(
                "SELECT paused,dirty_pending FROM sync_stores",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            )
            .unwrap(),
            (1, 1)
        );
        drop(conn);
        let bytes = fs::read(&receipt.backup).unwrap();
        fs::write(&receipt.backup, b"tampered").unwrap();
        assert!(rollback(&root, &receipt).is_err());
        fs::write(&receipt.backup, &bytes).unwrap();
        rollback(&root, &receipt).unwrap();
        assert_eq!(
            fingerprint(&connection(&root, false).unwrap()).unwrap(),
            plan.fingerprint
        );
        assert!(external_output(
            &root.join("must-not-write.json"),
            &root.canonicalize().unwrap()
        )
        .is_err());
    }
}
