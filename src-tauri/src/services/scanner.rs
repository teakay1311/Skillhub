use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::core::cas::inspect_package_dir;
use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::fs_atomic::{canonicalize_best_effort, physical_key_for};
use crate::core::models::{
    ObservedLocationDto, ObservedSkillDto, OperationRowResult, OperationSummaryDto, ScanErrorDto,
    ScanRunResultDto, UNGROUPED_UUID,
};
use crate::core::ops::{CancelHandle, OperationManager};
use crate::services::agents::{
    collect_authorized_scan_roots, read_codex_disabled_skills, AgentRootSpec,
};
use crate::services::installer::migrate_physical_key_tx;
use crate::services::library::store_package_metadata_tx;
use super::{scan_cache, source_registry, source_policy::{self, RootIdentity, SourceBinding}};

pub const SCAN_RESCAN_META: &str = scan_cache::RESCAN_META;
pub const INSTALLATION_POLICY_META_PREFIX: &str = source_policy::PREFIX;
pub const SOURCE_ENTRIES_META_PREFIX: &str = source_registry::PREFIX;
pub const SCAN_UNSCOPED_META_KEYS: [&str; 2] = [scan_cache::WATCHER_META, scan_cache::RESCAN_EPOCH_META];

/// Shared with explicit-root offline maintenance; no IPC command is exposed.
pub fn remember_unscoped_rescan(conn: &rusqlite::Connection) -> AppResult<()> {
    scan_cache::remember_unscoped_rescan(conn)
}

#[cfg(test)]
thread_local! { pub(crate) static BEFORE_SCAN_READ: std::cell::RefCell<Option<Box<dyn FnOnce(&Database)>>> = const { std::cell::RefCell::new(None) }; }

/// Called inside the offline maintenance transaction, after invalidating its runs.
pub fn remember_cache_invalidations(conn: &rusqlite::Connection) -> AppResult<()> {
    scan_cache::remember_invalidations(conn)
}

/// Maintenance must not discard a surviving grant or unresolved protective source.
pub fn installation_metadata_can_be_pruned(conn: &rusqlite::Connection, key: &str) -> AppResult<bool> {
    source_policy::can_prune(conn, key)
}

pub fn remove_orphan_installation_metadata(conn: &rusqlite::Connection, key: &str) -> AppResult<()> {
    if !source_policy::can_prune(conn, key)? || conn.prepare("SELECT 1 FROM agent_consumers WHERE physical_key=?1
        UNION SELECT 1 FROM observations WHERE physical_key=?1")?.exists([key])? {
        return Err(AppError::validation("Bản cài còn liên kết hoặc bằng chứng bảo vệ; không dọn metadata."));
    }
    source_registry::ensure(conn)?;
    conn.execute("DELETE FROM physical_installations WHERE physical_key=?1", [key])?;
    source_policy::forget(conn, key)
}

pub fn scan_cache_requires_rescan(db: &Database) -> AppResult<bool> {
    let projected = scan_last_result(db)?;
    scan_cache_requires_rescan_with(db, projected.as_ref())
}

pub(crate) fn scan_cache_requires_rescan_with(db: &Database, projected: Option<&ScanRunResultDto>) -> AppResult<bool> {
    let conn = db.conn.lock().unwrap();
    let requirements = scan_cache::current(&conn)?;
    let pending = !requirements.pending.is_empty() || !requirements.dirty_roots.is_empty();
    let flag = conn.prepare("SELECT 1 FROM app_meta WHERE key='needs_rescan' AND value='1'")?.exists([])?;
    let had_scan = conn.prepare("SELECT 1 FROM scan_runs WHERE status IN ('completed','invalidated') LIMIT 1")?.exists([])?;
    Ok(pending || flag || (had_scan && projected.is_none_or(|s|
        s.observations.iter().any(|o| o.state_code == "unknown" && o.content_block_reason.is_some()))))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScanStartOptions {
    pub agent_uuids: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub include_projects: bool,
    #[serde(skip)]
    pub codex_config_override: Option<PathBuf>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanAdoptItemInput {
    pub candidate_id: String,
    pub action: String, // import | replace | keep_separate | skip
    #[serde(default)]
    /// Compatibility only: true is rejected and never bypasses the sensitive-content policy.
    pub allow_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanAdoptRequest {
    pub run_uuid: String,
    pub group_uuid: Option<String>,
    pub items: Vec<ScanAdoptItemInput>,
}

struct DiscoveredPhysical {
    dev_ino: String,
    canonical_path: PathBuf,
    slug: String,
    location_type: String,
    is_protected: bool,
    is_symlink: bool,
    is_broken_symlink: bool,
    sources: Vec<SourceBinding>,
    consumers: Vec<(String, String, String, Option<String>, String)>, // (agent_uuid, agent_name, scope, project_uuid, project_path)
}

fn dev_ino_string(path: &Path) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = fs::metadata(path) {
            return Some(format!("{}:{}", m.dev(), m.ino()));
        }
    }
    None
}

/// Runs a full read-only scan across authorized agent roots and projects (§7, §16.2-§16.3, AC14-AC16, AC69-AC71, AC109, AC112).
/// Never mutates agent files, never executes scripts, never uploads anything.
pub fn scan_start(
    db: &Database,
    ops: &OperationManager,
    options: ScanStartOptions,
    cancel: Option<&CancelHandle>,
) -> AppResult<ScanRunResultDto> {
    super::agents::invalidate_effective_roots();
    let run_uuid = uuid::Uuid::new_v4().to_string();
    let started_at = Utc::now().to_rfc3339();
    let roots = collect_authorized_scan_roots(
        db,
        options.agent_uuids.as_deref(),
        options.include_projects,
    )?;

    let codex_disabled = read_codex_disabled_skills(options.codex_config_override.as_deref());

    let scanned_agents: Vec<String> = {
        let mut names: Vec<String> = roots.iter().map(|r| r.agent_name.clone()).collect();
        names.sort();
        names.dedup();
        names
    };

    let rescan_checkpoint = {
        let mut guard = db.conn.lock().unwrap();
        let conn = guard.transaction()?;
        let checkpoint = scan_cache::prepare_scan(&conn)?;
        conn.execute(
            "INSERT INTO scan_runs (run_uuid, scope_json, started_at, status) VALUES (?1, ?2, ?3, 'running')",
            params![
                run_uuid,
                serde_json::json!({
                    "agents": scanned_agents,
                    "include_projects": options.include_projects,
                    "source_roots": roots.iter().map(RootIdentity::from).collect::<Vec<_>>(),
                    "agent_ids": roots.iter().map(|r|r.agent_uuid.clone()).collect::<std::collections::BTreeSet<_>>(),
                    "rescan_checkpoint": checkpoint,
                })
                .to_string(),
                started_at
            ],
        )?;
        conn.commit()?;
        checkpoint
    };

    #[cfg(test)]
    BEFORE_SCAN_READ.with(|slot| { let hook = slot.borrow_mut().take(); if let Some(hook) = hook { hook(db); } });

    let mut errors: Vec<ScanErrorDto> = super::agents::scan_roots_list(db)?.into_iter().filter(|r|r.enabled && r.permission_state=="denied" && (r.scope!="Project" || options.include_projects)
        && options.agent_uuids.as_ref().is_none_or(|ids|ids.is_empty() || ids.contains(&r.agent_uuid) || ids.contains(&r.agent_name))).map(|r|ScanErrorDto{path:r.canonical_path,reason:"Root không còn nằm trong Project đã cấp quyền; các root hợp lệ khác vẫn được quét.".into()}).collect();
    let mut succeeded_roots: Vec<PathBuf> = Vec::new();
    let mut failed_roots: Vec<PathBuf> = Vec::new();
    let mut discovered_by_key: BTreeMap<String, DiscoveredPhysical> = BTreeMap::new();
    let mut cancelled = false;
    let mut completed_roots = Vec::new();

    for root in &roots {
        if cancel.map(|c| c.is_cancelled()).unwrap_or(false) {
            cancelled = true;
            break;
        }
        let before = (errors.len(), failed_roots.len());
        scan_single_root(
            db,
            root,
            &mut discovered_by_key,
            &mut errors,
            &mut succeeded_roots,
            &mut failed_roots,
            cancel,
        );
        if before == (errors.len(), failed_roots.len()) && !cancel.is_some_and(|c| c.is_cancelled()) {
            completed_roots.push(RootIdentity::from(root));
        }
    }

    // Load active and trashed library skills for matching (never deduplicate by display name alone — match by package_hash!)
    let mut ambiguous = HashSet::new();
    let mut active_by_hash: HashMap<String, (String, String, String)> = HashMap::new(); // hash -> (uuid, display_name, slug)
    let mut active_by_slug: HashMap<String, (String, String, String)> = HashMap::new(); // slug -> (uuid, display_name, hash)
    {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT skill_uuid, display_name, slug, COALESCE(package_hash, '') FROM skills WHERE state = 'active'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (suuid, dname, slug, phash) = row?;
            if !phash.is_empty() {
                if active_by_hash.contains_key(&phash) {ambiguous.insert(phash.clone());}
                active_by_hash
                    .entry(phash.clone())
                    .or_insert_with(|| (suuid.clone(), dname.clone(), slug.clone()));
            }
            active_by_slug
                .entry(slug.to_lowercase())
                .or_insert_with(|| (suuid, dname, phash));
        }
    }

    let now = Utc::now().to_rfc3339();
    active_by_hash.retain(|hash,_| !ambiguous.contains(hash));
    let mut seen_physical_keys: HashSet<String> = HashSet::new();

    // Group observations cleanly by (content_hash or broken path, slug) so identical packages across multiple roots group together
    // while distinct content with the same display name NEVER collapses (Invariant #4).
    struct ObsGroup {
        candidate_id: String,
        slug: String,
        display_name: String,
        description: String,
        content_hash: Option<String>,
        skill_md: String,
        files: Vec<String>,
        state_code: String,
        status_label: String,
        safety_reasons: Vec<String>,
        has_protected: bool,
        has_writable: bool,
        matched_skill_uuid: Option<String>,
        matched_base_hash: Option<String>,
        locations: Vec<ObservedLocationDto>,
        content_readable: bool,
        content_block_reason: Option<String>,
    }

    let mut groups: BTreeMap<String, ObsGroup> = BTreeMap::new();

    let _data = ops.dataset_lock_sync.try_lock()
        .map_err(|_|AppError::validation("Đang thay đổi dữ liệu quét. Vui lòng thử lại."))?;
    let fresh = collect_authorized_scan_roots(db, options.agent_uuids.as_deref(), options.include_projects)?;
    if roots.iter().any(|r| !fresh.contains(r)) {
        return Err(AppError::validation("Cấu hình Agent đã thay đổi. Vui lòng quét lại."));
    }
    let mut source_bindings = Vec::new();
    // Acquire in path order, as in adoption. Roll back all observations when cancelled.
    let mut paths = discovered_by_key
        .values()
        .map(|d| crate::core::validation::normalize_key(&d.canonical_path.to_string_lossy()))
        .collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    let locks = paths
        .iter()
        .map(|p| ops.lock_for_physical_key_sync(p))
        .collect::<Vec<_>>();
    let guards = locks.iter().map(|l| l.lock().unwrap()).collect::<Vec<_>>();
    // Keep file hashing outside the SQLite lock so cancellation and UI reads remain responsive.
    let mut inspected = HashMap::new();
    for (key, disc) in &discovered_by_key {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            cancelled = true;
            break;
        }
        // Only inspect a verified direct source. A symlink never expands read authority.
        if !disc.is_broken_symlink && disc.sources.iter().any(|b| !b.is_symlink && b.live()) {
            let mut check = inspect_package_dir(&disc.canonical_path, false);
            if !disc.sources.iter().any(|b| !b.is_symlink && b.live()) {
                check = Err(AppError::validation("Nguồn đã thay đổi. Vui lòng quét lại."));
            }
            if let Ok(pkg) = &mut check {
                if !pkg.safety_reasons.is_empty() {
                    pkg.skill_md_text.clear();
                    if let Some(parsed) = &mut pkg.parsed {
                        parsed.description.clear();
                    }
                }
            }
            if let Err(e) = &check {
                for b in disc.sources.iter().filter(|b| !b.is_symlink) {
                    completed_roots.retain(|r| *r != b.root());
                    failed_roots.push(b.root_path.clone());
                }
                errors.push(ScanErrorDto { path: disc.canonical_path.to_string_lossy().into(), reason: e.message.clone() });
            }
            inspected.insert(key.clone(), check);
        } else if disc.sources.iter().any(|b| !b.is_symlink) {
            for b in disc.sources.iter().filter(|b| !b.is_symlink) {
                completed_roots.retain(|r| *r != b.root());
                failed_roots.push(b.root_path.clone());
            }
            errors.push(ScanErrorDto { path: disc.canonical_path.to_string_lossy().into(), reason: "Không có quyền đọc nguồn hoặc định danh đã thay đổi.".into() });
        }
    }
    let mut db_guard = db.conn.lock().unwrap();
    let conn = db_guard.transaction()?;
    source_registry::ensure(&conn)?;
    let previous_sources = source_registry::bindings(&conn)?;
    let requested_roots = roots.iter().map(RootIdentity::from).collect::<Vec<_>>();
    let mut applied_roots = Vec::new();
    for root in &requested_roots {
        if source_registry::accepts(&conn, root, &run_uuid)? { applied_roots.push(root.clone()); }
    }
    completed_roots.retain(|r| applied_roots.contains(r));
    failed_roots.retain(|p| applied_roots.iter().any(|r| p.starts_with(&r.root_path)));
    let fresh = super::agents::authorized_roots(&conn, options.agent_uuids.as_deref(), options.include_projects)?;
    if roots.iter().any(|r| !fresh.contains(r)) {
        return Err(AppError::validation("Cấu hình Agent đã thay đổi. Vui lòng quét lại."));
    }
    let context=source_policy::ContextIndex::with_history(&conn,&super::agents::authorized_roots(&conn,None,true)?,&previous_sources)?;
    for (phys_key, mut disc) in discovered_by_key {
        disc.sources.retain(|s| applied_roots.contains(&s.root()));
        disc.consumers.retain(|c| disc.sources.iter().any(|s| s.agent_uuid==c.0 && s.scope==c.2 && s.project_uuid==c.3));
        if disc.sources.is_empty() { continue; }
        if cancel.map(|c| c.is_cancelled()).unwrap_or(false) {
            cancelled = true;
            break;
        }
        if !disc.is_broken_symlink && physical_key_for(&disc.canonical_path) != phys_key {
            cancelled = true;
            break;
        }
        seen_physical_keys.insert(phys_key.clone());

        let has_direct = inspected.contains_key(&phys_key) && disc.sources.iter().any(|s|!s.is_symlink && s.live());
        // An alias-only scan verifies metadata, not package contents in another root.
        let previous_verified: Option<(Option<String>,String,String,String)> = if !has_direct && !disc.is_broken_symlink {
            conn.query_row("SELECT observed_hash,integrity,safety,verified_at FROM physical_installations WHERE physical_key=?1",[&phys_key],
                |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?
        } else {None};
        let (content_hash, display_name, description, skill_md, files, safety, mut safety_reasons, valid_skill) =
            if disc.is_broken_symlink {
                (
                    None,
                    disc.slug.clone(),
                    String::new(),
                    String::new(),
                    Vec::new(),
                    "invalid".to_string(),
                    vec!["Liên kết tượng trưng (symlink) bị hỏng hoặc tạo vòng lặp.".to_string()],
                    false,
                )
            } else if !has_direct {
                (None, disc.slug.clone(), String::new(), String::new(), Vec::new(),
                 "unknown".into(), vec!["Đích liên kết chưa có nguồn đọc được cấp quyền. Vui lòng đăng ký thư mục đích và quét lại.".into()], true)
            } else {
                match inspected.remove(&phys_key).ok_or_else(AppError::cancelled)? {
                    Ok(insp) => {
                        let reasons = insp.safety_reasons.clone();
                        let file_list = insp.manifest.entries.iter().map(|e| e.path.clone()).collect();
                        if let Some(err_msg) = insp.validation_error {
                            let mut r = reasons;
                            r.push(err_msg);
                            (
                                Some(insp.package_hash),
                                disc.slug.clone(),
                                String::new(),
                                insp.skill_md_text,
                                file_list,
                                "invalid".to_string(),
                                r,
                                false,
                            )
                        } else {
                            let safety = if !reasons.is_empty() {
                                "sensitive".to_string()
                            } else {
                                "valid".to_string()
                            };
                            let (name, desc) = insp
                                .parsed
                                .map(|p| (p.name, p.description))
                                .unwrap_or_else(|| (disc.slug.clone(), String::new()));
                            (
                                Some(insp.package_hash),
                                name,
                                desc,
                                insp.skill_md_text,
                                file_list,
                                safety,
                                reasons,
                                true,
                            )
                        }
                    }
                    Err(e) => (
                        None,
                        disc.slug.clone(),
                        String::new(),
                        String::new(),
                        Vec::new(),
                        "invalid".to_string(),
                        vec![e.message],
                        false,
                    ),
                }
            };

        if disc.is_symlink && !disc.is_broken_symlink {
            safety_reasons.push("Đường dẫn là symlink (chỉ đọc/cảnh báo khi kiểm tra).".into());
        }

        let canonical_str = disc.canonical_path.to_string_lossy().to_string();
        // Reconcile against existing physical_installations row (by physical_key OR canonical_path if inode changed externally)

        let existing_pi: Option<(String, Option<String>, String, String)> = conn
            .query_row(
                "SELECT physical_key, owner_skill_uuid, ownership, owner_snapshot_name
                 FROM physical_installations
                 WHERE physical_key = ?1 OR canonical_path = ?2
                 LIMIT 1",
                params![phys_key, canonical_str],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        let mut old_pkey_to_migrate: Option<String> = None;
        let mut owner_skill_uuid: Option<String> = None;
        let mut owner_snapshot_name = display_name.clone();
        let mut integrity = "unknown".to_string();
        let mut previous_ownership = "unmanaged".to_string();

        if let Some((prev_pkey, prev_owner, prev_ownership, prev_snap)) = existing_pi {
            if prev_pkey != phys_key {
                old_pkey_to_migrate = Some(prev_pkey);
            }
            owner_skill_uuid = prev_owner;
            previous_ownership = prev_ownership.clone();
            if !prev_snap.is_empty() {
                owner_snapshot_name = prev_snap;
            }
        }
        let ownership = source_policy::reconcile(&conn,
            old_pkey_to_migrate.as_deref().unwrap_or(&phys_key), &disc.canonical_path,
            &previous_ownership, &disc.sources, &completed_roots,&context)?;
        disc.is_protected = ownership == "protected";

        // Check if existing owner still exists and is active
        if let Some(ref ouuid) = owner_skill_uuid.clone() {
            let owner_hash: Option<(String, String, String)> = conn
                .query_row(
                    "SELECT state, COALESCE(package_hash, ''), display_name FROM skills WHERE skill_uuid = ?1",
                    params![ouuid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            match owner_hash {
                Some((st, lib_hash, lib_name)) if st == "active" || st == "trash" => {
                    owner_snapshot_name = lib_name;
                    if let Some(ref obs_h) = content_hash {
                        if obs_h == &lib_hash {
                            integrity = "same".into();
                        } else {
                            integrity = if conn.query_row("SELECT EXISTS(SELECT 1 FROM physical_installations WHERE physical_key=?1 AND observed_hash=?2 AND integrity='old')", params![phys_key, obs_h], |r| r.get::<_,bool>(0))? { "old" } else { "modified" }.into();
                        }
                    } else {
                        integrity = "unknown".into();
                    }
                }
                _ => {
                    // Owner was purged or trashed -> keep orphan snapshot for §22.3 if managed/adopted
                    owner_skill_uuid = None;
                    integrity = "unknown".into();
                }
            }
        }

        // Auto-link unmanaged by exact package_hash WITHOUT granting mutation permission (AC15, AC109)
        if owner_skill_uuid.is_none() && ownership == "unmanaged" {
            if let Some(ref obs_h) = content_hash {
                if let Some((matched_uuid, matched_name, _)) = active_by_hash.get(obs_h) {
                    owner_skill_uuid = Some(matched_uuid.clone());
                    owner_snapshot_name = matched_name.clone();
                    integrity = "same".into();
                    // Keep ownership = unmanaged (or protected)! NEVER upgrade to managed/adopted automatically.
                }
            }
        }

        if let Some(ref old_pk) = old_pkey_to_migrate {
            migrate_physical_key_tx(
                &conn,
                old_pk,
                &phys_key,
                &canonical_str,
                &disc.dev_ino,
                content_hash.as_deref(),
                owner_skill_uuid.as_deref(),
                &owner_snapshot_name,
                &ownership,
                "present",
                &integrity,
                &safety,
                &now,
            )?;
        } else {
            conn.execute(
                "INSERT INTO physical_installations (
                    physical_key, canonical_path, dev_ino, observed_hash, owner_skill_uuid,
                    owner_snapshot_name, ownership, presence, integrity, safety, verified_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'present', ?8, ?9, ?10)
                 ON CONFLICT(physical_key) DO UPDATE SET
                    canonical_path = excluded.canonical_path,
                    dev_ino = excluded.dev_ino,
                    observed_hash = excluded.observed_hash,
                    owner_skill_uuid = excluded.owner_skill_uuid,
                    owner_snapshot_name = excluded.owner_snapshot_name,
                    ownership = excluded.ownership,
                    presence = 'present',
                    integrity = excluded.integrity,
                    safety = excluded.safety,
                    verified_at = excluded.verified_at",
                params![
                    phys_key,
                    canonical_str,
                    disc.dev_ino,
                    content_hash,
                    owner_skill_uuid,
                    owner_snapshot_name,
                    ownership,
                    integrity,
                    safety,
                    now
                ],
            )?;
        }

        if let Some((hash,integrity,safety,verified))=previous_verified {
            conn.execute("UPDATE physical_installations SET observed_hash=?1,integrity=?2,safety=?3,verified_at=?4 WHERE physical_key=?5",
                params![hash,integrity,safety,verified,phys_key])?;
        }

        // Upsert agent_consumers with Codex disabled availability check (AC69)
        let mut consumer_names: Vec<String> = Vec::new();
        let mut primary_scope = "Global".to_string();
        let mut primary_project = String::new();
        for (aid, aname, scope, proj_uuid, proj_path) in &disc.consumers {
            if !consumer_names.contains(aname) {
                consumer_names.push(aname.clone());
            }
            if scope == "Project" {
                primary_scope = "Project".into();
                primary_project = proj_path.clone();
            }
            let is_disabled = conn.query_row(
                "SELECT lower(adapter_key)='codex' FROM agents WHERE agent_uuid=?1",
                params![aid],
                |r| r.get::<_, bool>(0),
            )? && (codex_disabled.contains(&canonical_str)
                || codex_disabled.contains(&disc.slug.to_lowercase()));
            let availability = if is_disabled { "disabled" } else { "available" };
            Database::upsert_agent_consumer(
                &conn,
                &phys_key,
                aid,
                scope,
                proj_uuid.as_deref(),
                availability,
            )?;
        }

        // Persist observation row for this scan_run
        let obs_uuid = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO observations (
                observation_uuid, scan_run_uuid, physical_key, root_uuid, canonical_path,
                content_hash, candidate_slug, display_name, description, presence, safety,
                ownership, location_type, agents_json, scope, project_path, source_json, observed_at
             ) VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7, ?8, 'present', ?9, ?10, ?11, ?12, ?13, ?14, NULL, ?15)",
            params![
                obs_uuid,
                run_uuid,
                phys_key,
                canonical_str,
                content_hash,
                disc.slug,
                display_name,
                description,
                safety,
                ownership,
                disc.location_type,
                serde_json::to_string(&consumer_names)?,
                primary_scope,
                primary_project,
                now
            ],
        )?;


        // Compute observation state_code & Vietnamese status label
        let slug_conflict = if owner_skill_uuid.is_none() {
            active_by_slug.get(&disc.slug.to_lowercase()).cloned()
        } else {
            None
        };

        let (state_code, status_label, matched_skill_uuid) = if !valid_skill {
            ("invalid".to_string(), "Lỗi định dạng".to_string(), None)
        } else if !has_direct && !disc.is_protected {
            ("unknown".to_string(), "Cần quét lại".to_string(), None)
        } else if safety == "sensitive" {
            ("sensitive".to_string(), "Cảnh báo bảo mật".to_string(), owner_skill_uuid.clone())
        } else if disc.is_protected {
            ("readonly".to_string(), "Chỉ đọc / Hệ thống".to_string(), None)
        } else if let Some(ref ouuid) = owner_skill_uuid {
            if integrity == "same" {
                ("matched".to_string(), "Khớp Thư viện".to_string(), Some(ouuid.clone()))
            } else {
                ("conflict".to_string(), "Khác nội dung".to_string(), Some(ouuid.clone()))
            }
        } else if let Some((cuuid, _, _)) = slug_conflict {
            ("conflict".to_string(), "Trùng tên, khác nội dung".to_string(), Some(cuuid))
        } else {
            ("new".to_string(), "Chưa có trong Thư viện".to_string(), None)
        };

        let group_key = match &content_hash {
            Some(h) => format!(
                "hash:{}:{}:{}:{:?}:{}",
                h,
                disc.slug.to_lowercase(),
                state_code,
                matched_skill_uuid,
                disc.is_protected
            ),
            None => format!("path:{}", canonical_str),
        };
        let matched_base_hash = if let Some(id) = &matched_skill_uuid {
            conn.query_row("SELECT package_hash FROM skills WHERE skill_uuid=?1 AND state='active'", [id], |r| r.get::<_,Option<String>>(0)).optional()?.flatten()
        } else { None };

        let loc_dto = ObservedLocationDto {
            physical_key: phys_key.clone(),
            path: canonical_str,
            agents: consumer_names,
            scope: primary_scope,
            project: primary_project,
            location_type: disc.location_type.clone(),
            presence: "present".into(),
            ownership: ownership.clone(),
            tracked: true,
            source_paths: disc.sources.iter().filter_map(|b| b.entry_path.as_ref())
                .map(|p| p.to_string_lossy().into_owned()).collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        };

        let entry = groups.entry(group_key.clone()).or_insert_with(|| ObsGroup {
            candidate_id: uuid::Uuid::new_v4().to_string(),
            slug: disc.slug.clone(),
            display_name: display_name.clone(),
            description: description.clone(),
            content_hash: content_hash.clone(),
            skill_md: if safety == "sensitive" {
                String::new()
            } else {
                skill_md.clone()
            },
            files: files.clone(),
            state_code: state_code.clone(),
            status_label: status_label.clone(),
            safety_reasons: safety_reasons.clone(),
            has_protected: false,
            has_writable: false,
            matched_skill_uuid,
            matched_base_hash,
            locations: Vec::new(),
            content_readable: valid_skill && safety == "valid" && has_direct,
            content_block_reason: if valid_skill && safety == "valid" && has_direct { None }
                else { Some(safety_reasons.join("; ")) },
        });

        if disc.is_protected {
            entry.has_protected = true;
        } else {
            entry.has_writable = true;
        }
        let mut bindings = disc.sources;
        for binding in &mut bindings {
            binding.candidate_id = entry.candidate_id.clone();
        }
        conn.execute("UPDATE observations SET source_json=?1 WHERE observation_uuid=?2",
            params![serde_json::to_string(&bindings)?, obs_uuid])?;
        source_bindings.extend(bindings);
        entry.locations.push(loc_dto);
    }

    // Reconcile missing installations ONLY under successfully scanned roots (NEVER mark missing under failed/permission_denied roots — AC16, AC112!)
    cancelled |= cancel.is_some_and(|c| c.is_cancelled());
    if !cancelled {
        let mut stmt = conn.prepare(
            "SELECT physical_key, canonical_path FROM physical_installations WHERE presence IN ('present','unknown') AND verified_at<=?1",
        )?;
        let existing_present: Vec<(String, String)> = stmt
            .query_map(params![started_at], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        for (pkey, cpath) in existing_present {
            if seen_physical_keys.contains(&pkey) {
                continue;
            }
            let p = PathBuf::from(&cpath);
            // A failed/missing alias says nothing about the physical target in another root.
            let under_failed = failed_roots.iter().any(|fr| p.starts_with(fr));
            if under_failed {
                conn.execute(
                    "UPDATE physical_installations SET presence = 'unknown', verified_at = ?1 WHERE physical_key = ?2",
                    params![now, pkey],
                )?;
                continue;
            }
            let under_succeeded = completed_roots.iter().any(|sr| p.starts_with(&sr.root_path));
            if under_succeeded {
                // A missing alias does not prove that its external physical target is missing.
                let presence = if succeeded_roots.iter().any(|sr| p.starts_with(sr)) || matches!(p.try_exists(), Ok(false)) { "missing" } else { "unknown" };
                conn.execute(
                    "UPDATE physical_installations SET presence = ?3, verified_at = ?1 WHERE physical_key = ?2",
                    params![now, pkey, presence],
                )?;
            }
        }
    }

    cancelled |= cancel.is_some_and(|c| c.is_cancelled());
    if cancelled {
        groups.clear();
        source_bindings.clear();
    }
    let observations: Vec<ObservedSkillDto> = groups
        .into_values()
        .map(|g| ObservedSkillDto {
            candidate_id: g.candidate_id,
            slug: g.slug,
            display_name: g.display_name,
            description: g.description,
            content_hash: g.content_hash,
            skill_md: g.skill_md,
            files: g.files,
            state_code: g.state_code,
            status_label: g.status_label,
            safety_reasons: g.safety_reasons,
            has_protected: g.has_protected,
            has_writable: g.has_writable,
            matched_skill_uuid: g.matched_skill_uuid,
            matched_base_hash: g.matched_base_hash,
            source: None,
            locations: g.locations,
            content_readable: g.content_readable,
            content_block_reason: g.content_block_reason,
        })
        .collect();

    let total_skills = observations.len();
    let total_locations: usize = observations.iter().map(|o| o.locations.len()).sum();

    let result = ScanRunResultDto {
        run_uuid: run_uuid.clone(),
        scanned_agents,
        include_projects: options.include_projects,
        total_skills,
        total_locations,
        observations,
        errors: errors.clone(),
        last_scan_at: now.clone(),
        cancelled,
    };

    if cancelled {
        conn.rollback()?;
        drop(db_guard);
        let mut guard = db.conn.lock().unwrap();
        let tx = guard.transaction()?;
        source_registry::ensure(&tx)?;
        let mut applicable = Vec::new();
        for root in &requested_roots { if source_registry::accepts(&tx,root,&run_uuid)? {applicable.push(root.clone());} }
        let outcome = scan_cache::RootScanOutcome { run_uuid:run_uuid.clone(), requested: applicable.clone(), successful: vec![], failed: applicable.clone(), cancelled: true };
        source_registry::apply_scan(&tx,&run_uuid,&applicable,&[],&[])?;
        tx.execute("UPDATE scan_runs SET status='cancelled',ended_at=?1,scope_json=json_set(scope_json,'$.root_outcome',json(?3)) WHERE run_uuid=?2",
            params![now,run_uuid,serde_json::to_string(&outcome)?])?;
        scan_cache::finish_scan(&tx,&outcome)?;
        tx.commit()?;
    } else {
        source_registry::apply_scan(&conn,&run_uuid,&applied_roots,&completed_roots,&source_bindings)?;
        source_registry::reconcile_consumers(&conn,&completed_roots,&previous_sources)?;
        source_policy::refresh_removed_sources(&conn, &completed_roots, &source_bindings,&context)?;
        let outcome = scan_cache::RootScanOutcome { run_uuid:run_uuid.clone(), requested: applied_roots.clone(), successful: completed_roots.clone(),
            failed: applied_roots.iter().filter(|r|!completed_roots.contains(r)).cloned().collect(), cancelled: false };
        let scope=serde_json::json!({
            "agents": result.scanned_agents, "include_projects":options.include_projects,
            "source_bindings_version":2, "source_bindings":source_bindings,
            "agent_ids":roots.iter().map(|r|r.agent_uuid.clone()).collect::<std::collections::BTreeSet<_>>(),
            "source_roots": roots.iter().map(RootIdentity::from).collect::<Vec<_>>(),
            "successful_roots": completed_roots,
            "root_outcome": outcome,
            "rescan_checkpoint": rescan_checkpoint,
        });
        conn.execute("UPDATE scan_runs SET ended_at=?1,counts_json=?2,errors_json=?3,scope_json=?4,status='completed' WHERE run_uuid=?5",
            params![now,serde_json::to_string(&result)?,serde_json::to_string(&errors)?,scope.to_string(),run_uuid])?;
        scan_cache::finish_scan(&conn, &outcome)?;
        if !applied_roots.is_empty() {
            conn.execute("INSERT INTO app_meta(key,value) VALUES ('last_scan_at',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE excluded.value>app_meta.value", [&now])?;
        }
        conn.commit()?;
        drop(db_guard);
    }
    drop(guards);

    let _ = ops;
    db.append_log(
        "scan",
        "Quét skill trên máy",
        &format!(
            "Tìm thấy {} skill tại {} vị trí ({} lỗi quyền/đọc)",
            total_skills,
            total_locations,
            errors.len()
        ),
    )?;

    Ok(result)
}

fn scan_single_root(
    db: &Database,
    root: &AgentRootSpec,
    discovered: &mut BTreeMap<String, DiscoveredPhysical>,
    errors: &mut Vec<ScanErrorDto>,
    succeeded_roots: &mut Vec<PathBuf>,
    failed_roots: &mut Vec<PathBuf>,
    cancel: Option<&CancelHandle>,
) {
    if matches!(root.path.try_exists(), Ok(false)) {
        // Non-existent root is simply empty (not an error); treat as succeeded so previously present installs under it become missing
        succeeded_roots.push(root.path.clone());
        return;
    }

    let entries = match fs::read_dir(&root.path) {
        Ok(rd) => rd,
        Err(e) => {
            let reason = if e.kind() == std::io::ErrorKind::PermissionDenied {
                "Không có quyền đọc thư mục (Permission denied)".to_string()
            } else {
                format!("Không thể đọc thư mục: {}", e)
            };
            errors.push(ScanErrorDto {
                path: root.path.to_string_lossy().to_string(),
                reason: reason.clone(),
            });
            failed_roots.push(root.path.clone());
            if let Some(ref ruuid) = root.root_uuid {
                let conn = db.conn.lock().unwrap();
                let _ = conn.execute(
                    "UPDATE scan_roots SET permission_state = 'denied' WHERE root_uuid = ?1",
                    params![ruuid],
                );
            }
            return;
        }
    };

    succeeded_roots.push(root.path.clone());
    if let Some(ref ruuid) = root.root_uuid {
        let conn = db.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE scan_roots SET permission_state = 'ok' WHERE root_uuid = ?1",
            params![ruuid],
        );
    }

    for entry_res in entries {
        if cancel.map(|c| c.is_cancelled()).unwrap_or(false) {
            break;
        }
        let Ok(entry) = entry_res else {
            failed_roots.push(root.path.clone());
            errors.push(ScanErrorDto { path: root.path.to_string_lossy().into(), reason: "Không thể đọc đầy đủ các mục trong root.".into() });
            continue;
        };
        let child_path = entry.path();
        let Some(slug) = child_path.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()) else {
            continue;
        };
        if slug.starts_with('.') {
            continue;
        }

        let Ok(sym_meta) = fs::symlink_metadata(&child_path) else {
            failed_roots.push(child_path);
            errors.push(ScanErrorDto { path: root.path.to_string_lossy().into(), reason: "Không xác minh được metadata của mục trong root.".into() });
            continue;
        };
        let is_symlink = sym_meta.file_type().is_symlink();
        let mut is_broken_symlink = false;

        let resolved = if is_symlink { fs::canonicalize(&child_path).ok() } else { None };
        let canonical_target = if is_symlink {
            match &resolved {
                Some(target) if target.is_dir() && !root.path.starts_with(target) && !child_path.starts_with(target) => target.clone(),
                _ => { is_broken_symlink = true; child_path.clone() }
            }
        } else {
            if !sym_meta.is_dir() { continue; }
            canonicalize_best_effort(&child_path)
        };
        // Metadata-only symlinks remain visible even when the target cannot be read.
        if !is_symlink && !canonical_target.join("SKILL.md").try_exists().unwrap_or_else(|_| {
            failed_roots.push(child_path.clone()); false
        }) { continue; }
        let phys_key = if is_broken_symlink { format!("entry:{}", child_path.to_string_lossy()) }
            else { physical_key_for(&canonical_target) };
        let dev_ino = if is_broken_symlink { String::new() } else { dev_ino_string(&canonical_target).unwrap_or_default() };
        let binding = SourceBinding {
            candidate_id: String::new(), physical_key: phys_key.clone(), agent_uuid: root.agent_uuid.clone(),
            root_uuid: root.root_uuid.clone(), root_path: root.path.clone(), scope: root.scope.clone(),
            project_uuid: root.project_uuid.clone(), read_only: root.read_only,
            entry_path: Some(child_path.clone()), target_path: resolved.clone(), is_symlink,
        };
        let namespace=root.namespace_for(&child_path).unwrap_or((true,"system"));
        let live=super::agents::live_path_guard(&canonical_target);
        let (is_protected,loc_type_detected)=if namespace.0 {namespace}else{live};
        let is_protected = is_protected || is_symlink;
        let location_type = if is_symlink {
            "symlink".to_string()
        } else if root.location_type != "personal" {
            root.location_type.clone()
        } else {
            loc_type_detected.to_string()
        };

        let consumer_tuple = (
            root.agent_uuid.clone(),
            root.agent_name.clone(),
            root.scope.clone(),
            root.project_uuid.clone(),
            root.project_path.clone(),
        );

        discovered
            .entry(phys_key.clone())
            .and_modify(|existing| {
                if !existing.consumers.iter().any(|c| {
                    c.0 == consumer_tuple.0 && c.2 == consumer_tuple.2 && c.3 == consumer_tuple.3
                }) {
                    existing.consumers.push(consumer_tuple.clone());
                }
                if is_protected {
                    existing.is_protected = true;
                }
                if is_symlink { existing.is_symlink = true; existing.location_type = "symlink".into(); }
                // An alias may be enumerated before its authorized direct source.
                // Its entry name must not replace the real package slug or split identical packages.
                if !is_symlink {existing.slug=slug.clone();}
                existing.sources.push(binding.clone());
            })
            .or_insert_with(|| DiscoveredPhysical {
                dev_ino,
                canonical_path: canonical_target,
                slug,
                location_type,
                is_protected,
                is_symlink,
                is_broken_symlink,
                sources: vec![binding],
                consumers: vec![consumer_tuple],
            });
    }
}

struct ValidatedScanCache {
    dto: ScanRunResultDto,
    meta: serde_json::Value,
    bindings: Option<Vec<SourceBinding>>,
    agent_ids: Vec<String>,
    invalid: Vec<(String, String)>,
    invalid_names: Vec<String>,
    invalid_physical: Vec<String>,
}

// Cache decoding is deliberately separate from SQL: only unusable payloads become
// None. Query/transaction errors must still propagate to the caller.
fn decode_scan_cache(run_uuid: &str, raw: &str, scope: &str) -> Option<ValidatedScanCache> {
    let dto: ScanRunResultDto = serde_json::from_str(raw).ok()?;
    if dto.run_uuid != run_uuid {
        return None;
    }
    let meta: serde_json::Value = serde_json::from_str(scope).ok()?;
    let obj = meta.as_object()?;
    let _: Vec<String> = serde_json::from_value(obj.get("agents")?.clone()).ok()?;
    let modern = match obj.get("source_bindings_version") {
        Some(v) if matches!(v.as_u64(), Some(1 | 2)) => true,
        None if !obj.contains_key("source_bindings") && !obj.contains_key("agent_ids") => false,
        _ => return None,
    };
    let include_projects = obj.get("include_projects")?;
    // Legacy metadata can also come from SQLite json_object, which encodes
    // booleans as 0/1. Modern metadata always uses JSON booleans.
    if !include_projects.is_boolean()
        && (modern || !matches!(include_projects.as_u64(), Some(0 | 1)))
    {
        return None;
    }
    let (bindings, agent_ids): (Option<Vec<SourceBinding>>, Vec<String>) = if modern {
        (
            Some(serde_json::from_value(obj.get("source_bindings")?.clone()).ok()?),
            serde_json::from_value(obj.get("agent_ids")?.clone()).ok()?,
        )
    } else {
        (None, Vec::new())
    };
    if obj.get("source_bindings_version").and_then(|v| v.as_u64()) == Some(2)
        && bindings.as_ref()?.iter().any(|b| b.entry_path.as_ref().is_none_or(|p| !p.is_absolute())
            || !b.root_path.is_absolute() || b.candidate_id.is_empty() || b.physical_key.is_empty() || b.agent_uuid.is_empty()) {
        return None;
    }
    let invalid = match obj.get("invalidated_sources") {
        Some(v) => serde_json::from_value(v.clone()).ok()?,
        None => Vec::new(),
    };
    let invalid_names = match obj.get("invalidated_agent_names") {
        Some(v) => serde_json::from_value(v.clone()).ok()?,
        None => Vec::new(),
    };
    let invalid_physical = match obj.get("legacy_invalidated_physical_keys") {
        Some(v) => serde_json::from_value(v.clone()).ok()?,
        None => Vec::new(),
    };
    Some(ValidatedScanCache {
        dto,
        meta,
        bindings,
        agent_ids,
        invalid,
        invalid_names,
        invalid_physical,
    })
}

/// Pure validation shared with the offline maintenance example; never opens or modifies a DB.
pub fn validated_scan_cache_version(run_uuid: &str, raw: &str, scope: &str) -> Option<u64> {
    use sha2::{Digest, Sha256};
    use std::sync::{Mutex, OnceLock};
    static VALIDATED: OnceLock<Mutex<HashMap<[u8; 32], Option<u64>>>> = OnceLock::new();
    let mut hash = Sha256::new();
    for input in [run_uuid, raw, scope] {
        hash.update(input.len().to_le_bytes());
        hash.update(input.as_bytes());
    }
    let key: [u8; 32] = hash.finalize().into();
    let memo = VALIDATED.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(version) = memo.lock().unwrap().get(&key).copied() { return version; }
    let version = decode_scan_cache(run_uuid, raw, scope)
        .map(|cache| cache.meta["source_bindings_version"].as_u64().unwrap_or(0));
    let mut entries = memo.lock().unwrap();
    // Pure content-addressed validation, never a cache of filesystem authority.
    if entries.len() >= 64 { entries.clear(); }
    entries.insert(key, version);
    version
}

// Only the affected run metadata changes. counts_json remains the historical snapshot.
pub(crate) fn invalidate_agent_sources(
    conn: &rusqlite::Connection,
    agent: &str,
    name: &str,
    physical_keys: &[String],
    roots: &[(PathBuf, String, String)],
) -> AppResult<Vec<String>> {
    let runs = {
        let mut stmt = conn.prepare("SELECT run_uuid,scope_json,counts_json FROM scan_runs")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut affected = Vec::new();
    for (id, scope, snapshot) in runs {
        let Some(mut cache) = decode_scan_cache(&id, &snapshot, &scope) else {
            // Never rewrite an unusable cache into apparently valid evidence.
            continue;
        };
        let mut touched = false;
        if let Some(bindings) = &mut cache.bindings {
            bindings.retain(|b| {
                if b.agent_uuid == agent {
                    affected.push(b.physical_key.clone());
                    touched = true;
                    false
                } else {
                    true
                }
            });
            cache.agent_ids.retain(|a| {
                if a == agent {
                    touched = true;
                    false
                } else {
                    true
                }
            });
            cache.meta["source_bindings"] = serde_json::to_value(bindings)?;
            cache.meta["agent_ids"] = serde_json::to_value(&cache.agent_ids)?;
        } else {
            for loc in cache.dto.observations.iter().flat_map(|o| &o.locations) {
                // UUID-owned consumer/observation keys survive renames. A name-only
                // legacy match also needs the exact scope/project and a real root.
                let named_root = loc.agents.iter().any(|a| a == name)
                    && roots.iter().any(|(path, scope, project)| {
                        *scope == loc.scope
                            && *project == loc.project
                            && Path::new(&loc.path) != path
                            && Path::new(&loc.path).starts_with(path)
                    });
                if physical_keys.contains(&loc.physical_key) || named_root {
                    affected.push(loc.physical_key.clone());
                    if !cache.invalid_physical.contains(&loc.physical_key) {
                        cache.invalid_physical.push(loc.physical_key.clone());
                        touched = true;
                    }
                }
            }
            cache.invalid_physical.sort();
            cache.invalid_physical.dedup();
            if cache.dto.scanned_agents.iter().any(|n| n == name)
                && !cache.invalid_names.iter().any(|n| n == name)
            {
                cache.invalid_names.push(name.to_owned());
                touched = true;
            }
            cache.meta["legacy_invalidated_physical_keys"] =
                serde_json::to_value(&cache.invalid_physical)?;
            cache.meta["invalidated_agent_names"] = serde_json::to_value(&cache.invalid_names)?;
        }
        if touched {
            conn.execute(
                "UPDATE scan_runs SET scope_json=?1 WHERE run_uuid=?2",
                params![serde_json::to_string(&cache.meta)?, id],
            )?;
        }
    }
    Ok(affected)
}

// Compare recorded permission evidence with current authorized root context.
// Historical mismatches are retired only by a newer successful scan of that root.
pub(crate) fn changed_permission_roots(id:&str,counts:&str,scope:&str,roots:&[AgentRootSpec])->Vec<RootIdentity> {
    let Some(cache)=decode_scan_cache(id,counts,scope) else{return vec![]};
    let Some(bindings)=cache.bindings else{return vec![]};
    let configured:std::collections::BTreeMap<_,_>=roots.iter().map(|r|(RootIdentity::from(r),r)).collect();
    let context=source_policy::ContextIndex::from_roots(roots);
    let mut by_location:HashMap<_,Vec<_>>=HashMap::new();
    for binding in &bindings {by_location.entry((binding.candidate_id.as_str(),binding.physical_key.as_str())).or_default().push(binding);}
    let locations:HashMap<_,_>=cache.dto.observations.iter().flat_map(|o|o.locations.iter().map(move|l|((o.candidate_id.as_str(),l.physical_key.as_str()),l))).collect();
    let mut changed=std::collections::BTreeSet::new();
    for binding in &bindings {
        let identity=binding.root();let Some(root)=configured.get(&identity) else{continue};
        let mismatch=binding.read_only!=root.read_only || locations.get(&(binding.candidate_id.as_str(),binding.physical_key.as_str())).is_some_and(|loc| {
            if loc.location_type=="symlink" || root.read_only {return false;}
            let old=matches!(loc.location_type.as_str(),"plugin"|"enterprise"|"bundled");
            // A physical location keeps the first source's label, not a label per binding.
            // A valid protected peer explains it; a personal label never disproves protection.
            old && !context.namespace_protected(Path::new(&loc.path),by_location.get(&(binding.candidate_id.as_str(),binding.physical_key.as_str())).into_iter().flat_map(|v|v.iter().copied()))
        });
        if mismatch {changed.insert(identity);}
    }
    changed.into_iter().collect()
}

// The same projection is used by bootstrap and by adoption. It performs no writes.
fn current_scan_result(
    conn: &rusqlite::Connection,
    cache: ValidatedScanCache,
    roots: &[AgentRootSpec],
) -> AppResult<ScanRunResultDto> {
    let ValidatedScanCache {
        mut dto,
        bindings,
        agent_ids,
        invalid,
        invalid_names,
        invalid_physical,
        meta,
    } = cache;
    let evidence=source_registry::projection_context(conn,roots)?;
    let context=&evidence.namespace;
    let version = meta["source_bindings_version"].as_u64().unwrap_or(0);
    let modern = bindings.is_some();
    let bindings = bindings.unwrap_or_default();
    // Evaluate each binding once. RootIdentity construction and lstat/canonicalize
    // used to repeat inside the observation x root x binding loops.
    let live: Vec<bool> = bindings.iter().map(|b| version < 2 || b.live()).collect();
    let mut by_location: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (index, binding) in bindings.iter().enumerate() {
        by_location.entry((&binding.candidate_id, &binding.physical_key)).or_default().push(index);
    }
    let requirements = scan_cache::current(conn)?;
    for obs in &mut dto.observations {
        let mut locations = Vec::new();
        let mut readable = false;
        for loc in &obs.locations {
            let selected = by_location.get(&(obs.candidate_id.as_str(), loc.physical_key.as_str())).map(Vec::as_slice).unwrap_or(&[]);
            let live_protected_source=selected.iter().any(|&i|live[i] && roots.iter().any(|r|r.read_only && RootIdentity::from(r)==bindings[i].root()));
            if version < 2 && loc.location_type == "symlink" {
                dto.errors.push(ScanErrorDto { path: loc.path.clone(), reason: "Nguồn liên kết trong kết quả cũ chưa được xác minh. Vui lòng quét lại.".into() });
                continue;
            }
            // Block both tracked and untracked paths for an ambiguous legacy source.
            if !modern && invalid_physical.contains(&loc.physical_key) {
                continue;
            }
            let exists = conn
                .prepare("SELECT 1 FROM observations WHERE scan_run_uuid=?1 AND physical_key=?2")?
                .exists(params![dto.run_uuid, loc.physical_key])?;
            if !exists {
                continue;
            }
            let mut valid = Vec::new();
            for root in roots {
                if scan_cache::root_pending(&requirements, root) { continue; }
                let path = Path::new(&loc.path);
                if version < 2 && !crate::core::fs_atomic::readable_skill_source(&root.path, path, &loc.physical_key) { continue; }
                let identity = if modern {
                    selected.iter().any(|&index| {
                        let b = &bindings[index];
                        b.candidate_id == obs.candidate_id
                            && b.physical_key == loc.physical_key
                            && b.matches(root)
                            && live[index]
                    })
                } else {
                    loc.agents.contains(&root.agent_name)
                        && loc.scope == root.scope
                        && loc.project == root.project_path
                        && !invalid.contains(&(loc.physical_key.clone(), root.agent_name.clone()))
                };
                if !identity {
                    continue;
                }
                let consumer = conn
                    .prepare(
                        "SELECT 1 FROM agent_consumers WHERE physical_key=?1 AND agent_uuid=?2
                     AND scope=?3 AND project_uuid IS ?4 AND availability!='unknown'",
                    )?
                    .exists(params![
                        loc.physical_key,
                        root.agent_uuid,
                        root.scope,
                        root.project_uuid
                    ])?;
                if consumer {
                    valid.push(root);
                    readable |= if version >= 2 {
                        selected.iter().any(|&index| {
                            let b = &bindings[index];
                            b.matches(root) && !b.is_symlink && live[index]
                        })
                    } else { version == 1 && loc.location_type != "symlink" };
                }
            }
            if valid.is_empty() {
                // Root removal has an existing read-only "untracked" view.
                // Keep it only while the original Agent/consumer still exists.
                let mut names = Vec::new();
                let candidates: Vec<(String, String, Option<String>)> = if modern {
                    selected.iter().map(|&index| &bindings[index])
                        .map(|b| {
                            (
                                b.agent_uuid.clone(),
                                b.scope.clone(),
                                b.project_uuid.clone(),
                            )
                        })
                        .collect()
                } else {
                    let mut stmt=conn.prepare("SELECT a.agent_uuid,ac.scope,ac.project_uuid,a.display_name FROM agent_consumers ac
                        JOIN agents a ON a.agent_uuid=ac.agent_uuid WHERE ac.physical_key=?1")?;
                    let rows = stmt.query_map([&loc.physical_key], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, String>(3)?,
                        ))
                    })?;
                    rows.collect::<Result<Vec<_>, _>>()?
                        .into_iter()
                        .filter(|(_, _, _, name)| {
                            loc.agents.contains(name)
                                && !invalid.contains(&(loc.physical_key.clone(), name.clone()))
                        })
                        .map(|(id, scope, project, _)| (id, scope, project))
                        .collect()
                };
                for (agent, scope, project) in candidates {
                    let name:Option<String>=conn.query_row("SELECT a.display_name FROM agents a JOIN agent_consumers ac
                        ON ac.agent_uuid=a.agent_uuid WHERE a.agent_uuid=?1 AND ac.physical_key=?2 AND ac.scope=?3 AND ac.project_uuid IS ?4",
                        params![agent,loc.physical_key,scope,project],|r|r.get(0)).optional()?;
                    if let Some(name) = name {
                        names.push(name);
                    }
                }
                names.sort();
                names.dedup();
                if !names.is_empty() {
                    let mut untracked = loc.clone();
                    untracked.agents = names;
                    untracked.tracked = false;
                    if evidence.protects(Path::new(&untracked.path)) || live_protected_source || super::agents::live_path_guard(Path::new(&untracked.path)).0 || context.namespace_protected(Path::new(&untracked.path),selected.iter().map(|&i|&bindings[i])) {untracked.ownership="protected".into();}
                    locations.push(untracked);
                }
                continue;
            }
            valid.sort_by(|a, b| {
                (&a.agent_uuid, &a.scope, &a.project_path).cmp(&(
                    &b.agent_uuid,
                    &b.scope,
                    &b.project_path,
                ))
            });
            let mut next = loc.clone();
            next.agents = valid.iter().map(|r| r.agent_name.clone()).collect();
            next.agents.sort();
            next.agents.dedup();
            // Preserve physical grouping and the original primary scope whenever
            // it survives. Otherwise choose a verified remaining scope.
            let primary = valid
                .iter()
                .find(|r| r.scope == loc.scope && r.project_path == loc.project)
                .unwrap_or(&valid[0]);
            next.scope = primary.scope.clone();
            next.project = primary.project_path.clone();
            next.tracked = version != 0;
            if version >= 2 {
                next.source_paths = selected.iter().copied().filter(|&index| live[index]).map(|index| &bindings[index]).filter(|b| valid.iter().any(|r| b.matches(r)))
                    .filter_map(|b| b.entry_path.as_ref()).map(|p| p.to_string_lossy().into_owned())
                    .collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            }
            if evidence.protects(Path::new(&next.path)) || live_protected_source || valid.iter().any(|r| r.read_only) || super::agents::live_path_guard(Path::new(&next.path)).0 || context.namespace_protected(Path::new(&next.path),selected.iter().map(|&i|&bindings[i])) {
                next.ownership = "protected".into();
            }
            locations.push(next);
        }
        obs.locations = locations;
        let package_invalidated=meta["invalidated_package_candidates"].as_array().is_some_and(|ids|ids.iter().any(|id|id.as_str()==Some(obs.candidate_id.as_str())));
        obs.content_readable = readable && !package_invalidated && obs.state_code != "sensitive" && obs.state_code != "invalid";
        if !obs.content_readable {
            obs.skill_md.clear(); obs.files.clear(); obs.content_hash = None; obs.description.clear();
            obs.content_block_reason = Some("Nguồn đọc không còn hợp lệ hoặc bị chặn. Vui lòng quét lại.".into());
            if !matches!(obs.state_code.as_str(), "readonly" | "invalid" | "sensitive") {
                obs.state_code = "unknown".into(); obs.status_label = "Cần quét lại".into();
            }
        } else { obs.content_block_reason = None; }
        obs.has_protected = obs.locations.iter().any(|l| l.ownership == "protected");
        obs.has_writable = obs
            .locations
            .iter()
            .any(|l| l.tracked && l.ownership != "protected");
    }
    dto.observations.retain(|o| !o.locations.is_empty());
    dto.scanned_agents = roots
        .iter()
        .filter(|r| {
            if modern {
                agent_ids.contains(&r.agent_uuid)
            } else {
                dto.scanned_agents.contains(&r.agent_name) && !invalid_names.contains(&r.agent_name)
            }
        })
        .map(|r| r.agent_name.clone())
        .collect();
    dto.scanned_agents.sort();
    dto.scanned_agents.dedup();
    dto.total_skills = dto.observations.len();
    dto.total_locations = dto.observations.iter().map(|o| o.locations.len()).sum();
    Ok(dto)
}

/// Latest completed run, projected through current identities and authorization.
pub fn scan_last_result(db: &Database) -> AppResult<Option<ScanRunResultDto>> {
    let conn = db.conn.lock().unwrap();
    scan_last_result_conn(&conn)
}

fn scan_last_result_conn(conn: &rusqlite::Connection) -> AppResult<Option<ScanRunResultDto>> {
    let row: Option<(String, String, String, String)> = conn
        .query_row(
            "SELECT run_uuid,counts_json,scope_json,status FROM scan_runs WHERE status IN ('completed','invalidated')
         ORDER BY started_at DESC,rowid DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let cache = row.and_then(|(id, raw, scope, status)| if status == "completed" {
        decode_scan_cache(&id, &raw, &scope)
    } else { None });
    let Some(cache) = cache else {
        return Ok(None);
    };
    let roots = super::agents::authorized_roots(conn, None, true)?;
    Ok(Some(current_scan_result(conn, cache, &roots)?))
}

/// Adopts/imports discovered skills from a scan run into the Library (§7.2, §16.3, AC17, AC111).
/// Strictly skips protected/read-only roots for ownership transfer; adopts only writable locations into `ownership = 'adopted'`.
pub fn scan_adopt(
    db: &Database,
    ops: &OperationManager,
    request: ScanAdoptRequest,
) -> AppResult<OperationSummaryDto> {
    let _ds_guard = ops.dataset_lock_sync.try_lock()
        .map_err(|_|AppError::validation("Đang thay đổi dữ liệu quét. Vui lòng thử lại."))?;
    let last = scan_last_result(db)?
        .ok_or_else(|| AppError::validation("Kết quả quét không còn sử dụng được. Vui lòng quét lại."))?;

    if request.run_uuid != last.run_uuid { return Err(AppError::validation("Kết quả quét đã thay đổi. Vui lòng chọn lại.")); }
    let obs_map: HashMap<String, ObservedSkillDto> = last
        .observations
        .into_iter()
        .map(|o| (o.candidate_id.clone(), o))
        .collect();

    let mut candidates=std::collections::HashSet::new();
    if request.items.iter().any(|item|!candidates.insert(&item.candidate_id)) {
        return Err(AppError::validation("Mục quét bị chọn lặp lại. Vui lòng chọn lại."));
    }
    let target_group = request
        .group_uuid
        .clone()
        .unwrap_or_else(|| UNGROUPED_UUID.to_string());
    let cas = db.cas()?;
    let now = Utc::now().to_rfc3339();
    let op_id = uuid::Uuid::new_v4().to_string();

    let mut rows = Vec::new();
    let mut lines = Vec::new();
    let mut ok_count = 0usize;
    let mut linked_count = 0usize;
    let mut skipped_count = 0usize;
    let mut error_count = 0usize;

    for item in request.items {
        if item.action == "skip" {
            skipped_count += 1;
            continue;
        }
        let Some(obs) = obs_map.get(&item.candidate_id) else {
            error_count += 1;
            rows.push(OperationRowResult {
                label: item.candidate_id.clone(),
                agent: String::new(),
                scope: String::new(),
                target_path: String::new(),
                status: "error".into(),
                reason: "Không tìm thấy mục quét.".into(),
            });
            continue;
        };

        if !obs.locations.iter().any(|l|l.tracked) {
            error_count+=1;
            rows.push(OperationRowResult{label:obs.display_name.clone(),agent:String::new(),scope:String::new(),
                target_path:String::new(),status:"error".into(),reason:"Nguồn quét không còn được theo dõi. Vui lòng quét lại.".into()});
            continue;
        }
        if item.allow_sensitive || matches!(obs.state_code.as_str(), "invalid" | "sensitive") {
            let reason = if item.allow_sensitive {
                "Không hỗ trợ bỏ qua cảnh báo nhạy cảm. Hãy xử lý nguồn và quét lại.".to_string()
            } else { format!("{} Hãy xử lý nguồn và quét lại.", obs.safety_reasons.join("; ")) };
            lines.push(format!(
                "{} · {}",
                obs.display_name,
                obs.safety_reasons.join(", ")
            ));
            error_count += 1;
            rows.push(OperationRowResult {
                label: obs.display_name.clone(),
                agent: String::new(),
                scope: String::new(),
                target_path: obs.locations.first().map(|l| l.path.clone()).unwrap_or_default(),
                status: "error".into(),
                reason,
            });
            continue;
        }

        // AC111: Identify writable vs protected locations. Never mutate ownership of protected locations!
        let writable_locs: Vec<&ObservedLocationDto> = obs
            .locations
            .iter()
            .filter(|l| l.tracked && l.ownership != "protected")
            .collect();
        let protected_locs: Vec<&ObservedLocationDto> = obs
            .locations
            .iter()
            .filter(|l| l.tracked && l.ownership == "protected")
            .collect();

        let Some(source_loc) = writable_locs.first().copied() else {
            skipped_count += 1;
            rows.push(OperationRowResult { label: obs.display_name.clone(), agent: String::new(), scope: String::new(),
                target_path: String::new(), status: "skipped".into(), reason: "Nguồn chỉ đọc/protected không được nhập hoặc tiếp quản.".into() });
            continue;
        };

        let mut locks=writable_locs.iter().map(|l|crate::core::validation::normalize_key(&l.path)).collect::<Vec<_>>();
        locks.sort(); locks.dedup();
        let locks=locks.iter().map(|p|ops.lock_for_physical_key_sync(p)).collect::<Vec<_>>();
        let _guards=locks.iter().map(|l|l.lock().unwrap()).collect::<Vec<_>>();
        let checkpoint=(rows.len(),linked_count,skipped_count);
        let outcome=(||->AppResult<()> {
        if !obs.content_readable { return Err(AppError::validation("Nguồn đọc không còn hợp lệ. Vui lòng quét lại.")); }
        // Reject a stale target before publishing into CAS, then recheck inside the transaction.
        if let Some(id) = &obs.matched_skill_uuid {
            let conn = db.conn.lock().unwrap();
            validate_adopt_target(&conn, id, obs, &item.action)?;
        }
        for loc in &writable_locs {
            let path=PathBuf::from(&loc.path);
            if source_policy::mutation_protected(&db.conn.lock().unwrap(), &loc.physical_key, &path, &loc.ownership)? {
                return Err(AppError::validation("Nguồn có liên kết/chỉ đọc chưa được xác minh. Vui lòng quét lại."));
            }
            if path.is_symlink() || path.canonicalize()?!=path || { let pkg=inspect_package_dir(&path,false)?; !pkg.safety_reasons.is_empty() || Some(pkg.package_hash)!=obs.content_hash } {
                return Err(AppError::validation("Vị trí đã thay đổi sau lần quét."));
            }
        }
        let source_path = PathBuf::from(&source_loc.path);
        let stored=cas.store_safe_package(&source_path,false)?;
        if obs.content_hash.as_deref() != Some(stored.package_hash.as_str()) || !stored.safety_reasons.is_empty() {
            return Err(AppError::validation("Nội dung đã thay đổi hoặc không an toàn. Vui lòng quét lại."));
        }
        let (parsed_name, parsed_desc) = stored
            .parsed
            .as_ref()
            .map(|p| (p.name.clone(), p.description.clone()))
            .unwrap_or_else(|| (obs.slug.clone(), obs.description.clone()));

        // Determine target skill_uuid in Library
        let mut conn = db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid=?1 AND deleted_at IS NULL)",[&target_group],|r|r.get::<_,bool>(0))? {return Err(AppError::validation("Nhóm đã bị xóa. Hãy chọn nhóm khác."));}
        let current=scan_last_result_conn(&tx)?
            .ok_or_else(||AppError::validation("Kết quả quét không còn hiệu lực."))?;
        if current.run_uuid!=request.run_uuid || !current.observations.iter().any(|o|
            o.candidate_id==item.candidate_id && o.content_hash==obs.content_hash &&
            o.locations.iter().all(|l|obs.locations.iter().any(|old| old.physical_key==l.physical_key && old.agents==l.agents && old.tracked==l.tracked && old.path==l.path && old.scope==l.scope && old.project==l.project && old.ownership==l.ownership)) &&
            o.locations.len()==obs.locations.len()) {
            return Err(AppError::validation("Nguồn quét đã thay đổi. Vui lòng quét lại."));
        }
        if let Some(id) = &obs.matched_skill_uuid { validate_adopt_target(&tx, id, obs, &item.action)?; }
        store_package_metadata_tx(&tx, &stored)?;

        let chosen_skill_uuid: String = if item.action == "replace" {
            if let Some(ref existing_uuid) = obs.matched_skill_uuid {
                let changed = tx.execute(
                    "UPDATE skills SET package_hash = ?1, revision = revision + 1, updated_at = ?2, slug = ?4 WHERE skill_uuid = ?3 AND state='active'",
                    params![stored.package_hash, now, existing_uuid, parsed_name],
                )?;
                if changed != 1 { return Err(AppError::validation("Skill không còn active. Vui lòng quét lại.")); }
                tx.execute("UPDATE physical_installations SET integrity=CASE WHEN observed_hash=?1 THEN 'same' ELSE 'old' END WHERE owner_skill_uuid=?2 AND presence='present' AND integrity IN ('same','old')",params![stored.package_hash, existing_uuid])?;
                let (name, desc): (String, String) = tx.query_row(
                    "SELECT display_name,COALESCE(description_override,?2) FROM skills WHERE skill_uuid=?1 AND state='active'",
                    params![existing_uuid, parsed_desc], |r| Ok((r.get(0)?,r.get(1)?)))?;
                Database::upsert_skill_fts(&tx, existing_uuid, &name, &desc, &stored.skill_md_text, true)?;
                existing_uuid.clone()
            } else {
                let new_uuid = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO skills (skill_uuid, display_name, group_uuid, slug, package_hash, revision, state, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, 'active', ?6, ?6)",
                    params![
                        new_uuid,
                        parsed_name,
                        target_group,
                        parsed_name,
                        stored.package_hash,
                        now
                    ],
                )?;
                tx.execute(
                    "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                    params![new_uuid, parsed_name, parsed_desc, stored.skill_md_text],
                )?;
                new_uuid
            }
        } else if obs.state_code == "matched" && item.action != "keep_separate" {
            if let Some(ref existing_uuid) = obs.matched_skill_uuid {
                existing_uuid.clone()
            } else {
                let new_uuid = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO skills (skill_uuid, display_name, group_uuid, slug, package_hash, revision, state, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1, 'active', ?6, ?6)",
                    params![
                        new_uuid,
                        parsed_name,
                        target_group,
                        parsed_name,
                        stored.package_hash,
                        now
                    ],
                )?;
                tx.execute(
                    "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                    params![new_uuid, parsed_name, parsed_desc, stored.skill_md_text],
                )?;
                new_uuid
            }
        } else {
            // import new or keep_separate
            let mut display_name = parsed_name.clone();
            if item.action == "keep_separate" {
                display_name = format!("{} (bản nhập)", parsed_name);
            }
            let new_uuid = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO skills (skill_uuid, display_name, group_uuid, slug, package_hash, revision, state, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, 'active', ?6, ?6)",
                params![
                    new_uuid,
                    display_name,
                    target_group,
                    parsed_name,
                    stored.package_hash,
                    now
                ],
            )?;
            tx.execute(
                "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                params![new_uuid, display_name, parsed_desc, stored.skill_md_text],
            )?;
            new_uuid
        };

        // Transfer ownership cleanly for WRITABLE locations only (AC17, AC111: max 1 owner, skip protected!)
        let chosen_name: String = tx.query_row("SELECT display_name FROM skills WHERE skill_uuid=?1 AND state='active'", [&chosen_skill_uuid], |r| r.get(0))?;
        for wloc in &writable_locs {
            let changed=tx.execute(
                "UPDATE physical_installations
                 SET owner_skill_uuid = ?1, owner_snapshot_name = ?2, ownership = 'adopted', integrity = 'same', verified_at = ?3
                 WHERE physical_key = ?4 AND ownership != 'protected'",
                params![chosen_skill_uuid, chosen_name, now, wloc.physical_key],
            )?;
            if changed!=1 {return Err(AppError::validation("Vị trí quét không còn hợp lệ."));}
            source_policy::grant(&tx, &wloc.physical_key, "adopted")?;
            linked_count += 1;
            rows.push(OperationRowResult {
                label: obs.display_name.clone(),
                agent: wloc.agents.join(", "),
                scope: wloc.scope.clone(),
                target_path: wloc.path.clone(),
                status: "linked".into(),
                reason: "Đã tiếp quản vào Thư viện (adopted).".into(),
            });
        }

        // Report protected locations explicitly as skipped for ownership change (AC111)
        for ploc in &protected_locs {
            skipped_count += 1;
            rows.push(OperationRowResult {
                label: obs.display_name.clone(),
                agent: ploc.agents.join(", "),
                scope: ploc.scope.clone(),
                target_path: ploc.path.clone(),
                status: "skipped".into(),
                reason: "Thư mục hệ thống/chỉ đọc được giữ nguyên trạng thái protected (không tiếp quản quyền ghi).".into(),
            });
        }

        tx.execute("UPDATE scan_runs SET scope_json=json_set(scope_json,'$.invalidated_package_candidates',json_insert(COALESCE(json_extract(scope_json,'$.invalidated_package_candidates'),'[]'),'$[#]',?1)) WHERE run_uuid=?2",params![item.candidate_id,request.run_uuid])?;
        tx.commit()?;
        drop(conn);

            Ok(())
        })();
        if let Err(e) = outcome {
            rows.truncate(checkpoint.0);
            lines.push(format!("{} · {}", obs.display_name, e.message));
            linked_count = checkpoint.1;
            skipped_count = checkpoint.2;
            error_count += 1;
            rows.push(OperationRowResult {
                label: obs.display_name.clone(),
                agent: source_loc.agents.join(", "),
                scope: source_loc.scope.clone(),
                target_path: source_loc.path.clone(),
                status: "error".into(),
                reason: e.message,
            });
            continue;
        }
        ok_count += 1;
        lines.push(format!("Đã nhập/tiếp quản: {}", obs.display_name));
    }

    let message = format!(
        "Đã nhập {} skill, tiếp quản {} vị trí có thể ghi, bỏ qua {} vị trí, {} lỗi.",
        ok_count, linked_count, skipped_count, error_count
    );
    db.append_log("scan_adopt", "Nhập & tiếp quản từ kết quả quét", &message)?;

    Ok(OperationSummaryDto {
        operation_id: op_id,
        title: "Hoàn tất nhập từ kết quả quét".into(),
        message,
        ok_count,
        linked_count,
        skipped_count,
        error_count,
        cancelled: false,
        rows,
        lines,
    })
}

fn validate_adopt_target(conn: &rusqlite::Connection, id: &str, obs: &ObservedSkillDto, action: &str) -> AppResult<()> {
    if action == "keep_separate" { return Ok(()); }
    let current: Option<(String, Option<String>)> = conn.query_row(
        "SELECT state,package_hash FROM skills WHERE skill_uuid=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    match current {
        Some((state, hash)) if state == "active" &&
            (if action == "replace" { obs.matched_base_hash.is_some() && hash == obs.matched_base_hash } else { hash == obs.content_hash }) => Ok(()),
        _ => Err(AppError::validation("Skill đích đã thay đổi hoặc không còn active. Vui lòng quét lại.")),
    }
}

/// Move cached identities in the same transaction as consumers/policies. The old package
/// body is explicitly invalidated until a scan verifies the new package and groups it again.
pub(crate) fn migrate_cached_target(conn:&rusqlite::Connection,old:&str,new:&str)->AppResult<()> {
    let rows={let mut stmt=conn.prepare("SELECT run_uuid,counts_json,scope_json FROM scan_runs WHERE status='completed'")?;
        let rows=stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<Result<Vec<_>,_>>()?;rows};
    for (id,raw,scope) in rows {
        let Some(mut cache)=decode_scan_cache(&id,&raw,&scope) else{continue};let mut changed=false;
        let mut invalid:Vec<String>=serde_json::from_value(cache.meta["invalidated_package_candidates"].clone()).unwrap_or_default();
        for observation in &mut cache.dto.observations {
            if observation.locations.iter().any(|l|l.physical_key==old){
                for l in &mut observation.locations{if l.physical_key==old{l.physical_key=new.into();}}
                invalid.push(observation.candidate_id.clone());observation.skill_md.clear();observation.files.clear();observation.content_hash=None;observation.content_readable=false;changed=true;
            }
        }
        if changed {
            if let Some(bindings)=&mut cache.bindings{for binding in bindings.iter_mut(){if binding.physical_key==old{binding.physical_key=new.into();}}cache.meta["source_bindings"]=serde_json::to_value(bindings)?;}
            invalid.sort();invalid.dedup();cache.meta["invalidated_package_candidates"]=serde_json::to_value(invalid)?;
            conn.execute("UPDATE scan_runs SET counts_json=?1,scope_json=?2 WHERE run_uuid=?3",params![serde_json::to_string(&cache.dto)?,serde_json::to_string(&cache.meta)?,id])?;
        }
    }Ok(())
}
