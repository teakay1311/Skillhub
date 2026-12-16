use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::models::{
    ConflictBackupDto, DeviceProfileDto, SkillSource, SyncAccountDto, SyncConflictItemDto,
    UNGROUPED_UUID,
};
use crate::core::ops::OperationManager;
use crate::core::validation::normalize_key;
use crate::services::cloud_restore::build_current_device_profile;
use crate::services::library::store_package_metadata_tx;
use crate::services::oauth::{ensure_valid_access_token, hostname_fallback, OAuthConfig};
use crate::services::token_store::TokenStore;
use crate::services::transfer::extract_zip_safe;

#[derive(Debug, Clone)]
pub struct DriveConfig {
    pub api_base: String,
    pub retry_delays_ms: Vec<u64>,
}

impl DriveConfig {
    pub fn from_env() -> Self {
        let api_base = std::env::var("SKILL_MANAGER_DRIVE_API_BASE")
            .ok().filter(|_|cfg!(test))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "https://www.googleapis.com".into())
            .trim_end_matches('/')
            .to_string();
        Self {
            api_base,
            retry_delays_ms: vec![2_000, 4_000, 8_000, 16_000, 32_000],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncGroupEntry {
    pub group_uuid: String,
    pub name: String,
    pub sort_order: i64,
    pub is_system: bool,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncSkillEntry {
    pub skill_uuid: String,
    pub display_name: String,
    pub description_override: Option<String>,
    pub group_uuid: String,
    pub slug: String,
    pub package_hash: Option<String>,
    pub source: Option<SkillSource>,
    pub state: String, // active | trash | purged
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncCatalogRepoEntry {
    pub repo_id: String,
    pub canonical_repo: String,
    pub enabled: bool,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudManifest {
    pub groups: BTreeMap<String, SyncGroupEntry>,
    pub skills: BTreeMap<String, SyncSkillEntry>,
    pub catalog_repos: BTreeMap<String, SyncCatalogRepoEntry>,
    pub device_profiles: BTreeMap<String, DeviceProfileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudRevisionDoc {
    pub schema_version: u32,
    pub dataset_uuid: String,
    pub dataset_epoch: i64,
    pub op_uuid: String,
    pub device_uuid: String,
    pub parents: Vec<String>,
    pub created_at: String,
    pub manifest_hash: String,
    pub manifest: CloudManifest,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloudResetMarker {
    pub schema_version: u32,
    pub dataset_uuid: String,
    pub new_epoch: i64,
    pub reset_at: String,
    pub device_uuid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncNowOutcome {
    pub status: String, // synced | conflicts | reset_detected | paused | first_setup_required
    pub message: String,
    pub revision_id: Option<String>,
    pub uploaded_packages: usize,
    pub downloaded_packages: usize,
    pub conflicts: Vec<SyncConflictItemDto>,
    pub account: SyncAccountDto,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct DriveFileItem {
    id: String,
    name: String,
    #[serde(default)]
    size: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DriveListResp {
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(default, rename = "incompleteSearch")]
    incomplete: bool,
    files: Vec<DriveFileItem>,
}

// Scope pending work separately from archived conflict copies.
pub(crate) fn conflict_state_key(sub: &str, workspace: &str) -> String {
    format!("pending_conflict_{}", serde_json::json!([sub, workspace]))
}

fn pending_conflict(conn: &rusqlite::Connection, sub: &str, workspace: &str) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_meta m JOIN sync_accounts a ON a.account_sub=?1
         WHERE m.key=?2 AND m.value=json_array(a.dataset_uuid,a.dataset_epoch))",
        params![sub, conflict_state_key(sub, workspace)],
        |r| r.get(0),
    )?)
}

fn set_pending_conflict(db: &Database, sub: &str, pending: bool) -> AppResult<()> {
    let workspace = db.get_meta("workspace_uuid")?.unwrap_or_default();
    let key = conflict_state_key(sub, &workspace);
    let conn = db.conn.lock().unwrap();
    if pending {
        conn.execute(
            "INSERT INTO app_meta(key,value) SELECT ?1,json_array(dataset_uuid,dataset_epoch)
             FROM sync_accounts WHERE account_sub=?2
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, sub],
        )?;
    } else {
        conn.execute("DELETE FROM app_meta WHERE key=?1", [key])?;
    }
    Ok(())
}

/// Returns the active account status and scoped pending conflict state.
pub fn sync_account_status(db: &Database) -> AppResult<SyncAccountDto> {
    read_account(db, true)
}

// The scheduling loop must not re-hash every archived package every two seconds.
pub(crate) fn read_account(db: &Database, include_backups: bool) -> AppResult<SyncAccountDto> {
    let active_sub = db.get_meta("active_sync_account_sub")?.unwrap_or_default();
    let workspace_uuid = db.get_meta("workspace_uuid")?.unwrap_or_default();
    let switched = db.get_meta("workspace_switched_account")?.as_deref() == Some("1");
    let local_device_uuid = db
        .get_meta("local_device_uuid")?
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let local_device_name = db
        .get_meta("local_device_name")?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(hostname_fallback);

    if active_sub.is_empty() {
        let local_bak_cnt = 0;
        return Ok(SyncAccountDto {
            signed_in: false,
            account_sub: None,
            name: String::new(),
            email: String::new(),
            status: "Chưa đăng nhập".into(),
            auto_sync: false,
            paused: true,
            last_sync_at: None,
            device_uuid: local_device_uuid,
            device_name: local_device_name,
            dataset_epoch: 1,
            remote_skill_count: 0,
            remote_bytes: None,
            conflict_backup_count: local_bak_cnt as usize,
            pending_conflict: false,
            needs_first_setup: false,
            workspace_switched_account: false,
        });
    }

    let conn = db.conn.lock().unwrap();
    let row: Option<(
        String,
        String,
        i64,
        Option<String>,
        i64,
        i64,
        i64,
        String,
        String,
        Option<String>,
        Option<String>,
    )> = conn
        .query_row(
            "SELECT email, display_name, dataset_epoch, workspace_binding_uuid, enabled, paused,
                    auto_sync, device_uuid, device_name, last_sync_at, base_manifest_json
             FROM sync_accounts WHERE account_sub = ?1",
            params![active_sub],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;

    let Some((
        email,
        display_name,
        dataset_epoch,
        binding,
        enabled,
        paused,
        auto_sync,
        device_uuid,
        device_name,
        last_sync_at,
        base_manifest_json,
    )) = row
    else {
        return Ok(SyncAccountDto {
            signed_in: false,
            account_sub: None,
            name: String::new(),
            email: String::new(),
            status: "Chưa đăng nhập".into(),
            auto_sync: false,
            paused: true,
            last_sync_at: None,
            device_uuid: local_device_uuid,
            device_name: local_device_name,
            dataset_epoch: 1,
            remote_skill_count: 0,
            remote_bytes: None,
            conflict_backup_count: 0,
            pending_conflict: false,
            needs_first_setup: false,
            workspace_switched_account: false,
        });
    };

    let backup_rows = if include_backups {
        backup_rows(&conn)?
    } else {
        vec![]
    };
    let remote_skill_count = base_manifest_json
        .as_deref()
        .and_then(|j| serde_json::from_str::<CloudManifest>(j).ok())
        .map(|m| m.skills.values().filter(|s| s.state == "active").count())
        .unwrap_or(0);

    let needs_first_setup =
        enabled == 0 || binding.as_deref() != Some(workspace_uuid.as_str()) || switched;
    let reauth = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_meta WHERE key=?1 AND value='1')",
        params![format!("reauth_{active_sub}")],
        |r| r.get::<_, bool>(0),
    )?;
    let pending_conflict = !needs_first_setup && pending_conflict(&conn, &active_sub, &workspace_uuid)?;
    let status = if reauth {
        "Cần kết nối lại".into()
    } else if needs_first_setup {
        "Cần chọn cách đồng bộ lần đầu".into()
    } else if pending_conflict {
        "Có xung đột cần xử lý".into()
    } else if paused != 0 {
        "Đang tạm dừng".into()
    } else if conn.query_row("SELECT dirty_pending FROM sync_accounts WHERE account_sub=?1",params![active_sub],|r|r.get::<_,bool>(0))? {
        "Có thay đổi".into()
    } else if last_sync_at.is_some() {
        "Đã đồng bộ".into()
    } else {
        "Sẵn sàng đồng bộ".into()
    };

    drop(conn);
    let bak_cnt = available_backups(db, backup_rows).len();
    Ok(SyncAccountDto {
        signed_in: !reauth,
        account_sub: Some(active_sub),
        name: display_name,
        email,
        status,
        auto_sync: auto_sync != 0,
        paused: paused != 0,
        last_sync_at,
        device_uuid,
        device_name,
        dataset_epoch,
        remote_skill_count,
        remote_bytes: None,
        conflict_backup_count: bak_cnt,
        pending_conflict,
        needs_first_setup,
        workspace_switched_account: switched,
    })
}

pub fn sync_set_settings(db: &Database, auto_sync: Option<bool>, paused: Option<bool>) -> AppResult<SyncAccountDto> {
    let sub = db
        .get_meta("active_sync_account_sub")?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("Chưa đăng nhập tài khoản Google."))?;
    let conn = db.conn.lock().unwrap();
    if let Some(a) = auto_sync {
        conn.execute(
            "UPDATE sync_accounts SET auto_sync = ?1 WHERE account_sub = ?2",
            params![if a { 1 } else { 0 }, sub],
        )?;
    }
    if let Some(p) = paused {
        // A later explicit choice takes precedence over the pause saved before reset.
        let key: String = conn.query_row(
            "SELECT 'reset_pending_' || account_sub || '_' || dataset_uuid || '_intent'
             FROM sync_accounts WHERE account_sub=?1", [&sub], |r| r.get(0))?;
        conn.execute("UPDATE app_meta SET value=json_set(value,'$.paused',json(?1)) WHERE key=?2",
            params![if p { "true" } else { "false" }, key])?;
        conn.execute(
            "UPDATE sync_accounts SET paused = ?1 WHERE account_sub = ?2",
            params![if p { 1 } else { 0 }, sub],
        )?;
    }
    drop(conn);
    sync_account_status(db)
}

/// Builds local manifest strictly excluding OS paths, secrets, tokens, and caches (§1.3 #7, §17.2).
pub fn build_local_manifest(db: &Database, account_sub: &str) -> AppResult<CloudManifest> {
    let mut groups = BTreeMap::new();
    let mut skills = BTreeMap::new();
    let mut catalog_repos = BTreeMap::new();
    let mut device_profiles = BTreeMap::new();

    {
        let conn = db.conn.lock().unwrap();
        let mut gstmt = conn.prepare(
            "SELECT group_uuid, name, sort_order, is_system, deleted_at FROM groups",
        )?;
        for r in gstmt.query_map([], |r| {
            Ok(SyncGroupEntry {
                group_uuid: r.get(0)?,
                name: r.get(1)?,
                sort_order: r.get(2)?,
                is_system: r.get::<_, i64>(3)? != 0,
                deleted_at: r.get(4)?,
            })
        })? {
            let g = r?;
            groups.insert(g.group_uuid.clone(), g);
        }

        let mut sstmt = conn.prepare(
            "SELECT skill_uuid, display_name, description_override, group_uuid, slug, package_hash, source_json, state, updated_at, deleted_at
             FROM skills",
        )?;
        for r in sstmt.query_map([], |r| {
            let sjson: Option<String> = r.get(6)?;
            let source = sjson
                .as_deref()
                .and_then(|j| serde_json::from_str::<SkillSource>(j).ok());
            Ok(SyncSkillEntry {
                skill_uuid: r.get(0)?,
                display_name: r.get(1)?,
                description_override: r.get(2)?,
                group_uuid: r.get(3)?,
                slug: r.get(4)?,
                package_hash: r.get(5)?,
                source,
                state: r.get(7)?,
                updated_at: r.get(8)?,
                deleted_at: r.get(9)?,
            })
        })? {
            let s = r?;
            skills.insert(s.skill_uuid.clone(), s);
        }

        let mut rstmt = conn.prepare(
            "SELECT repo_id, canonical_repo, enabled, deleted_at FROM catalog_repos",
        )?;
        for r in rstmt.query_map([], |r| {
            Ok(SyncCatalogRepoEntry {
                repo_id: r.get(0)?,
                canonical_repo: r.get(1)?,
                enabled: r.get::<_, i64>(2)? != 0,
                deleted_at: r.get(3)?,
            })
        })? {
            let cr = r?;
            catalog_repos.insert(cr.repo_id.clone(), cr);
        }

        let mut dstmt = conn.prepare(
            "SELECT device_uuid, display_name, is_current, records_json, updated_at, deleted_at
             FROM sync_device_profiles WHERE account_sub = ?1",
        )?;
        for r in dstmt.query_map(params![account_sub], |r| {
            let rj: String = r.get(3)?;
            Ok(DeviceProfileDto {
                device_uuid: r.get(0)?,
                display_name: r.get(1)?,
                is_current: r.get::<_, i64>(2)? != 0,
                records: serde_json::from_str(&rj).unwrap_or_default(),
                updated_at: r.get(4)?,
                deleted_at: r.get(5)?,
            })
        })? {
            let dp = r?;
            device_profiles.insert(dp.device_uuid.clone(), dp);
        }
    }

    // Local rows set aside on first download stay private until restored or explicitly enabled.
    if let Some(raw) = db.get_meta(&format!("download_exclusions_{account_sub}"))? {
        let (s, g, r): (HashSet<String>, HashSet<String>, HashSet<String>) =
            serde_json::from_str(&raw)?;
        skills.retain(|id, v| !s.contains(id) || v.state == "active");
        groups.retain(|id, v| !g.contains(id) || v.deleted_at.is_none());
        catalog_repos.retain(|id, v| !r.contains(id) || v.deleted_at.is_none());
    }
    // Always refresh current device profile (path-free!)
    let current_dp = build_current_device_profile(db)?;
    device_profiles.insert(current_dp.device_uuid.clone(), current_dp);

    Ok(CloudManifest {
        groups,
        skills,
        catalog_repos,
        device_profiles,
    })
}

fn normalize_groups(manifest: &mut CloudManifest) -> AppResult<()> {
    let mut used = HashSet::new();
    for (id, skill) in &manifest.skills {
        if id.is_empty()
            || id != &skill.skill_uuid
            || !matches!(skill.state.as_str(), "active" | "trash" | "purged")
        {
            return Err(AppError::validation("Dữ liệu Skill không hợp lệ."));
        }
        crate::core::validation::validate_slug(&skill.slug)?;
        crate::core::validation::validate_display_name(&skill.display_name)?;
        if let Some(desc) = &skill.description_override {
            crate::core::validation::validate_description_override(desc)?;
        }
        if let Some(src) = &skill.source {
            if src.provider == "GitHub" {
                super::marketplace::validate_repo(&src.repo)?;
            }
        }
    }
    for repo in manifest.catalog_repos.values() {
        super::marketplace::validate_repo(&repo.canonical_repo)?;
    }
    for system in [true, false] {
        for (id, g) in &mut manifest.groups {
            if g.deleted_at.is_some() || g.is_system != system {
                continue;
            }
            if id != &g.group_uuid || system != (id == UNGROUPED_UUID) {
                return Err(AppError::validation("Mã nhóm không hợp lệ."));
            }
            let base = crate::core::validation::validate_short_entity_name(&g.name, "Tên nhóm")?;
            let mut n = 1;
            while !used.insert(normalize_key(&g.name)) {
                n += 1;
                let suffix = format!(" ({n})");
                g.name = base.chars().take(80 - suffix.len()).collect::<String>() + &suffix;
            }
        }
    }
    for sk in manifest.skills.values_mut() {
        if !manifest
            .groups
            .get(&sk.group_uuid)
            .is_some_and(|g| g.deleted_at.is_none())
        {
            sk.group_uuid = UNGROUPED_UUID.into();
        }
    }
    Ok(())
}

fn validate_graph(revs: &[CloudRevisionDoc]) -> AppResult<()> {
    let mut pending: HashMap<_, _> = revs
        .iter()
        .map(|r| (r.op_uuid.as_str(), r.parents.len()))
        .collect();
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for r in revs {
        for parent in &r.parents {
            children.entry(parent).or_default().push(&r.op_uuid);
        }
    }
    let mut ready: Vec<_> = pending
        .iter()
        .filter_map(|(id, n)| (*n == 0).then_some(*id))
        .collect();
    while let Some(id) = ready.pop() {
        pending.remove(id);
        for child in children.remove(id).unwrap_or_default() {
            if let Some(n) = pending.get_mut(child) {
                *n -= 1;
                if *n == 0 {
                    ready.push(child);
                }
            }
        }
    }
    if !pending.is_empty() {
        return Err(AppError::validation(
            "Lịch sử Drive thiếu phiên bản hoặc có vòng lặp.",
        ));
    }
    Ok(())
}

fn stable_uuid(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_custom_bytes(bytes)
        .into_uuid()
        .to_string()
}

fn preview_line(text: &str) -> String {
    let (safe, _) = crate::core::validation::redact_secrets(text);
    let mut chars = safe.chars();
    let mut line: String = chars.by_ref().take(512).collect();
    if chars.next().is_some() {
        line.push_str(" … [đã rút gọn]");
    }
    line
}

fn preview_package(
    db: &Database,
    v: &SyncSkillEntry,
) -> AppResult<Option<crate::core::cas::InspectedPackage>> {
    let Some(h) = &v.package_hash else { return Ok(None) };
    let pkg = crate::core::cas::inspect_package_dir(&db.cas()?.package_dir(h), false)?;
    if !pkg.safety_reasons.is_empty() || pkg.package_hash != *h || pkg.validation_error.is_some() {
        return Err(AppError::validation("Gói đối chiếu không an toàn hoặc đã đổi."));
    }
    Ok(Some(pkg))
}

fn append_markdown(lines: &mut Vec<String>, text: &str) {
    lines.push("SKILL.md".into());
    let mut body = text.lines();
    lines.extend(body.by_ref().take(1000).map(preview_line));
    let omitted = body.count();
    if omitted > 0 {
        lines.push(format!("… [đã rút gọn {omitted} dòng]"));
    }
}

// Presentation only. Never use clipped strings to identify a version or sign a choice.
fn compare_pair(
    db: &Database,
    groups: &BTreeMap<String, SyncGroupEntry>,
    left: &SyncSkillEntry,
    right: &SyncSkillEntry,
) -> AppResult<(Vec<String>, Vec<String>)> {
    let header = |v: &SyncSkillEntry| {
        let group = groups
            .get(&v.group_uuid)
            .filter(|g| g.deleted_at.is_none())
            .map_or(crate::core::models::UNGROUPED_NAME, |g| g.name.as_str());
        let repo = v
            .source
            .as_ref()
            .filter(|s| super::marketplace::validate_repo(&s.repo).is_ok())
            .map_or("—", |s| s.repo.as_str());
        vec![
            preview_line(&v.display_name),
            if v.state == "active" {
                "Đang hoạt động"
            } else {
                "Đã xóa"
            }
            .into(),
            preview_line(v.description_override.as_deref().unwrap_or_default()),
            preview_line(group),
            preview_line(repo),
            v.package_hash.clone().unwrap_or_default(),
        ]
    };
    let (mut a, mut b) = (header(left), header(right));
    let (lp, rp) = (preview_package(db, left)?, preview_package(db, right)?);
    let mut files = BTreeMap::new();
    for (side, pkg) in [lp.as_ref(), rp.as_ref()].into_iter().enumerate() {
        if let Some(pkg) = pkg {
            for entry in &pkg.manifest.entries {
                files.entry(&entry.path).or_insert([None, None])[side] = Some(entry);
            }
        }
    }
    let mut changed = 0;
    for (path, [l, r]) in files {
        if l == r {
            continue;
        }
        changed += 1;
        if changed > 1000 {
            continue;
        }
        let path = preview_line(path);
        match (l, r) {
            (Some(old), Some(new)) => {
                for (lines, entry) in [(&mut a, old), (&mut b, new)] {
                    let mode = if entry.executable { " +x" } else { "" };
                    lines.push(format!("Đã sửa · {path}{mode} · {}", entry.sha256));
                }
            }
            (Some(_), None) => {
                a.push(path.clone());
                b.push(format!("Đã xóa · {path}"));
            }
            (None, Some(_)) => {
                a.push("—".into());
                b.push(format!("Đã thêm · {path}"));
            }
            _ => unreachable!(),
        }
    }
    if changed > 1000 {
        let note = format!("… [đã rút gọn {} tệp]", changed - 1000);
        a.push(note.clone());
        b.push(note);
    }
    if let Some(p) = lp {
        append_markdown(&mut a, &p.skill_md_text);
    }
    if let Some(p) = rp {
        append_markdown(&mut b, &p.skill_md_text);
    }
    Ok((a, b))
}

// Return the displaced version. No SQLite writes until all choices have been reviewed.
pub(super) fn choose_version(
    skills: &mut BTreeMap<String, SyncSkillEntry>,
    left: &SyncSkillEntry,
    right: &SyncSkillEntry,
    review: &ReviewedChoice,
) -> AppResult<Option<SyncSkillEntry>> {
    let choice = match review.choice.as_str() {
        "keep_both" if left.state != "active" => "keep_remote",
        "keep_both" if right.state != "active" => "keep_local",
        other => other,
    };
    match choice {
        "keep_local" => Ok(Some(right.clone())),
        "keep_remote" => {
            skills.insert(left.skill_uuid.clone(), right.clone());
            Ok(Some(left.clone()))
        }
        "keep_both" => {
            let mut copy = right.clone();
            copy.skill_uuid = stable_uuid(&serde_json::to_vec(&(
                &review.conflict_id,
                &left.skill_uuid,
                &right.package_hash,
            ))?);
            let suffix = " (bản đám mây)";
            copy.display_name = copy
                .display_name
                .chars()
                .take(256 - suffix.chars().count())
                .collect::<String>()
                + suffix;
            if skills.get(&copy.skill_uuid).is_some_and(|v| v != &copy) {
                return Err(AppError::revision_mismatch("Bản giữ lại đã thay đổi."));
            }
            skills.insert(copy.skill_uuid.clone(), copy);
            Ok(None)
        }
        _ => Err(AppError::validation("Lựa chọn không hợp lệ.")),
    }
}

fn archive_metadata(db: &Database, kind: &str, value: &serde_json::Value) -> AppResult<()> {
    let mut backup = super::transfer::local_snapshot(db)?;
    let (list, key) = if kind == "groups" {
        (&mut backup.groups, "group_uuid")
    } else {
        (backup.catalog_repos.get_or_insert_with(Vec::new), "repo_id")
    };
    list.retain(|v| v[key] != value[key]);
    list.push(value.clone());
    super::transfer::write_backup(db, &db.backups_dir(), "conflict-metadata", &backup)?;
    Ok(())
}

type MetaBackup = (&'static str, String, serde_json::Value);

// Merge independent field edits even when both devices touched the same entity.
fn merge_field<T: Clone + PartialEq>(left: &mut T, right: &T, base: Option<&T>) -> bool {
    if left == right || Some(right) == base {
        return false;
    }
    if Some(&*left) == base {
        *left = right.clone();
        return false;
    }
    true
}

// Source belongs to a specific package. A different base package contributes no source.
fn merge_package_source(left: &mut SyncSkillEntry, right: &SyncSkillEntry, base: Option<&SyncSkillEntry>) -> bool {
    debug_assert_eq!(left.package_hash, right.package_hash);
    // Only a known source on this package can make None an explicit removal.
    let original = base.filter(|b| b.package_hash == left.package_hash)
        .map_or(&None, |b| &b.source);
    merge_field(&mut left.source, &right.source, Some(original))
}

// Only user-editable metadata may travel between different content versions.
fn merge_skill_fields(
    left: &mut SyncSkillEntry,
    right: &SyncSkillEntry,
    base: Option<&SyncSkillEntry>,
) -> bool {
    merge_field(
        &mut left.display_name,
        &right.display_name,
        base.map(|v| &v.display_name),
    ) | merge_field(
        &mut left.group_uuid,
        &right.group_uuid,
        base.map(|v| &v.group_uuid),
    ) | merge_field(
        &mut left.description_override,
        &right.description_override,
        base.map(|v| &v.description_override),
    )
}

fn with_skill_fields(mut content: SyncSkillEntry, fields: &SyncSkillEntry) -> SyncSkillEntry {
    content.display_name.clone_from(&fields.display_name);
    content
        .description_override
        .clone_from(&fields.description_override);
    content.group_uuid.clone_from(&fields.group_uuid);
    content
}

fn merge_catalog(
    out: &mut CloudManifest,
    other: &CloudManifest,
    base: Option<&CloudManifest>,
    backups: &mut Vec<MetaBackup>,
) -> AppResult<()> {
    for (id, r) in &other.groups {
        let Some(l) = out.groups.get_mut(id) else {
            out.groups.insert(id.clone(), r.clone());
            continue;
        };
        let b = base.and_then(|v| v.groups.get(id));
        if l == r || Some(r) == b {
            continue;
        }
        if Some(&*l) == b {
            *l = r.clone();
            continue;
        }
        if l.deleted_at.is_some() != r.deleted_at.is_some() {
            let lost = if r.deleted_at.is_some() {
                std::mem::replace(l, r.clone())
            } else {
                r.clone()
            };
            backups.push(("groups", id.clone(), serde_json::to_value(lost)?));
        } else if merge_field(&mut l.name, &r.name, b.map(|v| &v.name))
            | merge_field(&mut l.sort_order, &r.sort_order, b.map(|v| &v.sort_order))
        {
            backups.push(("groups", id.clone(), serde_json::to_value(r)?));
        }
    }
    for (id, r) in &other.catalog_repos {
        let Some(l) = out.catalog_repos.get_mut(id) else {
            out.catalog_repos.insert(id.clone(), r.clone());
            continue;
        };
        let b = base.and_then(|v| v.catalog_repos.get(id));
        if l == r || Some(r) == b {
            continue;
        }
        if Some(&*l) == b {
            *l = r.clone();
            continue;
        }
        if l.deleted_at.is_some() != r.deleted_at.is_some() {
            let lost = if r.deleted_at.is_some() {
                std::mem::replace(l, r.clone())
            } else {
                r.clone()
            };
            backups.push(("catalog_repos", id.clone(), serde_json::to_value(lost)?));
        } else if merge_field(&mut l.enabled, &r.enabled, b.map(|v| &v.enabled))
            | merge_field(
                &mut l.canonical_repo,
                &r.canonical_repo,
                b.map(|v| &v.canonical_repo),
            )
        {
            backups.push(("catalog_repos", id.clone(), serde_json::to_value(r)?));
        }
    }
    Ok(())
}

fn common_revision<'a>(
    revs: &'a [CloudRevisionDoc],
    heads: &[CloudRevisionDoc],
) -> Option<&'a CloudRevisionDoc> {
    let index: HashMap<_, _> = revs.iter().map(|r| (r.op_uuid.as_str(), r)).collect();
    let mut distances = HashMap::new();
    for head in heads {
        let mut seen = HashSet::new();
        let mut queue = std::collections::VecDeque::from([(head, 0usize)]);
        while let Some((r, d)) = queue.pop_front() {
            if !seen.insert(&r.op_uuid) {
                continue;
            }
            let e = distances
                .entry(r.op_uuid.as_str())
                .or_insert((0usize, 0usize));
            e.0 += 1;
            e.1 = e.1.max(d);
            for parent in &r.parents {
                if let Some(p) = index.get(parent.as_str()) {
                    queue.push_back((*p, d + 1));
                }
            }
        }
    }
    // A shortcut parent can be closer by hops but still older than another common ancestor.
    let older: HashSet<_> = revs
        .iter()
        .filter(|r| {
            distances
                .get(r.op_uuid.as_str())
                .is_some_and(|v| v.0 == heads.len())
        })
        .flat_map(|r| r.parents.iter())
        .collect();
    revs.iter()
        .filter(|r| {
            !older.contains(&r.op_uuid)
                && distances
                    .get(r.op_uuid.as_str())
                    .is_some_and(|v| v.0 == heads.len())
        })
        .min_by_key(|r| (distances[r.op_uuid.as_str()].1, &r.op_uuid))
}

pub(super) fn manifest_hash(manifest: &CloudManifest) -> AppResult<String> {
    let bytes = serde_json::to_vec(manifest)?;
    Ok(hex::encode(Sha256::digest(&bytes)))
}

struct DriveClient {
    http: reqwest::Client,
    config: DriveConfig,
    oauth_cfg: OAuthConfig,
    store: Arc<dyn TokenStore>,
    account_sub: String,
}

impl DriveClient {
    fn new(
        config: DriveConfig,
        oauth_cfg: OAuthConfig,
        store: Arc<dyn TokenStore>,
        account_sub: String,
    ) -> AppResult<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| AppError::internal(format!("Không thể tạo Drive HTTP client: {}", e)))?;
        Ok(Self {
            http,
            config,
            oauth_cfg,
            store,
            account_sub,
        })
    }

    async fn send_with_auth_and_retry<F>(&self, make_req: F) -> AppResult<reqwest::Response>
    where
        F: FnMut(&reqwest::Client, &str) -> reqwest::RequestBuilder,
    {
        self.send_tracked(make_req, &mut false).await
    }

    async fn send_tracked<F>(&self, mut make_req: F, definitely_not_created: &mut bool) -> AppResult<reqwest::Response>
    where
        F: FnMut(&reqwest::Client, &str) -> reqwest::RequestBuilder,
    {
        let mut token =
            ensure_valid_access_token(&self.store, &self.account_sub, &self.oauth_cfg, false).await?;
        let mut refreshed_once = false;

        for attempt in 0..=self.config.retry_delays_ms.len() {
            let request = make_req(&self.http, &token)
                .build()
                .map_err(|e| AppError::internal(e.to_string()))?;
            // A timed-out multipart create may already be visible. Re-list before retrying it.
            let can_retry = request.method() != reqwest::Method::POST;
            // Once dispatched, transport failures and malformed success bodies are ambiguous.
            *definitely_not_created = false;
            let resp = self.http.execute(request).await;
            match resp {
                Ok(r) => {
                    let st = r.status().as_u16();
                    *definitely_not_created = matches!(st, 400 | 401 | 403 | 413 | 429);
                    if st == 401 && !refreshed_once {
                        refreshed_once = true;
                        token = ensure_valid_access_token(
                            &self.store,
                            &self.account_sub,
                            &self.oauth_cfg,
                            true,
                        )
                        .await?;
                        continue;
                    }
                    if can_retry
                        && matches!(st, 429 | 500 | 502 | 503 | 504)
                        && attempt < self.config.retry_delays_ms.len()
                    {
                        tokio::time::sleep(Duration::from_millis(self.config.retry_delays_ms[attempt])).await;
                        continue;
                    }
                    if st == 403 {
                        let body = r.text().await.unwrap_or_default();
                        if [
                            "rateLimitExceeded",
                            "userRateLimitExceeded",
                            "storageQuotaExceeded",
                            "dailyLimitExceeded",
                        ]
                        .iter()
                        .any(|k| body.contains(k))
                        {
                            return Err(AppError::network(
                                "DRIVE_QUOTA",
                                "Đã hết hạn mức Google Drive",
                                "Kiểm tra dung lượng hoặc thử lại sau.",
                                None,
                            ));
                        }
                        return Err(AppError::permission("Google Drive từ chối quyền truy cập."));
                    }
                    if st == 401 {
                        return Err(super::oauth::reauth_required());
                    }
                    if !r.status().is_success() {
                        return Err(AppError::network(
                            "DRIVE_HTTP_ERROR",
                            "Lỗi đồng bộ Google Drive",
                            format!("Google Drive trả về mã lỗi HTTP {}.", st),
                            None,
                        ));
                    }
                    return Ok(r);
                }
                Err(e) => {
                    if can_retry && attempt < self.config.retry_delays_ms.len() {
                        tokio::time::sleep(Duration::from_millis(self.config.retry_delays_ms[attempt])).await;
                        continue;
                    }
                    return Err(AppError::network(
                        "DRIVE_OFFLINE",
                        "Không thể kết nối Google Drive",
                        format!("Lỗi kết nối mạng: {}", e),
                        None,
                    ));
                }
            }
        }
        Err(AppError::network(
            "DRIVE_RETRY_EXHAUSTED",
            "Đồng bộ tạm gián đoạn",
            "Đã hết số lần thử lại Google Drive.",
            Some(30),
        ))
    }

    async fn list_appdata_files(&self) -> AppResult<Vec<DriveFileItem>> {
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        let mut token = String::new();
        loop {
            let mut url = reqwest::Url::parse(&format!("{}/drive/v3/files?spaces=appDataFolder&fields=nextPageToken,incompleteSearch,files(id,name,size)&pageSize=1000",self.config.api_base)).map_err(|e| AppError::internal(e.to_string()))?;
            if !token.is_empty() {
                url.query_pairs_mut().append_pair("pageToken", &token);
            }
            let resp = self
                .send_with_auth_and_retry(|c, tok| c.get(url.clone()).bearer_auth(tok))
                .await?;
            let body: DriveListResp = resp
                .json()
                .await
                .map_err(|e| AppError::internal(e.to_string()))?;
            if body.incomplete {
                return Err(AppError::validation("Danh sách Drive chưa đầy đủ."));
            }
            all.extend(body.files);
            match body.next_page_token {
                Some(next) if !next.is_empty() => {
                    if !seen.insert(next.clone()) {return Err(AppError::validation("Drive trả về trang lặp."));}
                    token = next;
                }
                _ => return Ok(all),
            }
        }
    }

    async fn download_bytes(&self, file_id: &str) -> AppResult<Vec<u8>> {
        let url = format!("{}/drive/v3/files/{}?alt=media", self.config.api_base, file_id);
        let resp = self
            .send_with_auth_and_retry(|c, tok| c.get(&url).bearer_auth(tok))
            .await?;
        let bytes = resp.bytes().await.map_err(|e| {
            AppError::internal(format!("Lỗi tải tệp từ Google Drive: {}", e))
        })?;
        Ok(bytes.to_vec())
    }

    async fn upload_immutable_file(
        &self,
        name: &str,
        mime_type: &str,
        content: Vec<u8>,
    ) -> AppResult<String> {
        self.upload_tracked(name, mime_type, content, &mut false).await
    }

    async fn upload_tracked(
        &self, name: &str, mime_type: &str, content: Vec<u8>, definitely_not_created: &mut bool,
    ) -> AppResult<String> {
        *definitely_not_created = true;
        let url = format!(
            "{}/upload/drive/v3/files?uploadType=multipart&fields=id",
            self.config.api_base
        );
        let boundary = format!("skillmgr_{}", uuid::Uuid::new_v4().simple());
        let meta = serde_json::json!({
            "name": name,
            "parents": ["appDataFolder"]
        })
        .to_string();

        let mut payload = Vec::new();
        payload.extend_from_slice(format!("--{}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n", boundary, meta).as_bytes());
        payload.extend_from_slice(format!("--{}\r\nContent-Type: {}\r\n\r\n", boundary, mime_type).as_bytes());
        payload.extend_from_slice(&content);
        payload.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());
        let ct_header = format!("multipart/related; boundary={}", boundary);

        let resp = self
            .send_tracked(|c, tok| {
                c.post(&url)
                    .bearer_auth(tok)
                    .header("Content-Type", &ct_header)
                    .body(payload.clone())
            }, definitely_not_created)
            .await?;
        let v: serde_json::Value = resp.json().await.map_err(|e| {
            AppError::internal(format!("Phản hồi tải lên Drive không hợp lệ: {}", e))
        })?;
        v.get("id")
            .and_then(|i| i.as_str())
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                AppError::validation("Drive chưa xác nhận mã tệp. Hãy thử lại để đối chiếu.")
            })
    }

    async fn delete_file(&self, file_id: &str) -> AppResult<()> {
        let url = format!("{}/drive/v3/files/{}", self.config.api_base, file_id);
        let _ = self
            .send_with_auth_and_retry(|c, tok| c.delete(&url).bearer_auth(tok))
            .await?;
        Ok(())
    }
}

pub(super) fn zip_cas_package(db: &Database, package_hash: &str) -> AppResult<Vec<u8>> {
    let pkg_dir = db.cas()?.package_dir(package_hash);
    if !pkg_dir.is_dir() {
        return Err(AppError::not_found(&format!(
            "Không tìm thấy gói CAS {} trên máy.",
            package_hash
        )));
    }
    let pkg = crate::core::cas::inspect_package_dir(&pkg_dir, false)?;
    if pkg.package_hash != package_hash
        || pkg.validation_error.is_some()
        || !pkg.safety_reasons.is_empty()
    {
        return Err(AppError::validation(
            "Gói cục bộ không an toàn hoặc sai mã băm.",
        ));
    }
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for entry in WalkDir::new(&pkg_dir).follow_links(false) {
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&pkg_dir)
                .map_err(|e| AppError::internal(format!("{}", e)))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            zip.start_file(&rel_str, opts.unix_permissions(crate::services::transfer::archive_mode(entry.path())?))
                .map_err(|e| AppError::internal(format!("Lỗi nén gói đồng bộ: {}", e)))?;
            let mut f = fs::File::open(entry.path())?;
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            zip.write_all(&buf)?;
        }
        zip.finish()
            .map_err(|e| AppError::internal(format!("Lỗi hoàn tất nén gói đồng bộ: {}", e)))?;
    }
    Ok(cursor.into_inner())
}

fn install_downloaded_package_zip(
    db: &Database,
    expected_hash: &str,
    zip_bytes: &[u8],
) -> AppResult<()> {
    let cas = db.cas()?;
    let guard = tempfile::tempdir_in(db.root_path().join("staging"))?;
    let stage = guard.path();
    fs::create_dir_all(&stage)?;
    let zip_path = stage.join("pkg.zip");
    let extract_dir = stage.join("unpacked");
    fs::write(&zip_path, zip_bytes)?;
    fs::create_dir_all(&extract_dir)?;
    extract_zip_safe(&zip_path, &extract_dir)?;

    let checked = crate::core::cas::inspect_package_dir(&extract_dir, false)?;
    if checked.package_hash != expected_hash
        || !checked.safety_reasons.is_empty()
        || checked.validation_error.is_some()
    {
        return Err(AppError::security_blocked(
            "Xác minh gói đồng bộ thất bại",
            "Gói không khớp hoặc không an toàn.",
        ));
    }
    let stored = cas.store_package(&extract_dir, false)?;
    let _ = fs::remove_dir_all(&stage);

    if stored.package_hash != expected_hash {
        return Err(AppError::security_blocked(
            "Xác minh gói đồng bộ thất bại",
            format!(
                "Mã băm SHA-256 gói tải từ Drive ({}) không khớp dự kiến ({}).",
                stored.package_hash, expected_hash
            ),
        ));
    }

    let conn = db.conn.lock().unwrap();
    store_package_metadata_tx(&conn, &stored)?;
    Ok(())
}

/// Deterministic backup_id deduplication per (account_sub, dataset_epoch, conflict_id, entity_uuid, side) (§22.4, AC116).
fn deterministic_conflict_backup_id(
    account_sub: &str,
    dataset_epoch: i64,
    conflict_id: &str,
    entity_uuid: &str,
    side: &str,
) -> String {
    let mut h = Sha256::new();
    h.update(format!("{}|{}|{}|{}|{}", account_sub, dataset_epoch, conflict_id, entity_uuid, side).as_bytes());
    hex::encode(&h.finalize()[..16])
}

#[allow(clippy::too_many_arguments)]
fn save_conflict_backup_dedup(
    db: &Database,
    account_sub: &str,
    dataset_epoch: i64,
    conflict_id: &str,
    entity_type: &str,
    entity_uuid: &str,
    display_name: &str,
    package_hash: Option<&str>,
    metadata_snapshot: &serde_json::Value,
    context: &str,
    side: &str,
    storage_scope: &str,
    remote_file_id: Option<&str>,
) -> AppResult<String> {
    let backup_id =
        deterministic_conflict_backup_id(account_sub, dataset_epoch, conflict_id, entity_uuid, side);
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO conflict_backups (
            backup_id, account_sub, dataset_epoch, storage_scope, conflict_id, entity_type,
            entity_uuid, display_name, package_hash, metadata_snapshot_json, context, remote_file_id, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(backup_id) DO UPDATE SET
            storage_scope = CASE WHEN conflict_backups.storage_scope != excluded.storage_scope THEN 'both' ELSE excluded.storage_scope END,
            remote_file_id = COALESCE(excluded.remote_file_id, conflict_backups.remote_file_id)",
        params![
            backup_id,
            account_sub,
            dataset_epoch,
            storage_scope,
            conflict_id,
            entity_type,
            entity_uuid,
            display_name,
            package_hash,
            metadata_snapshot.to_string(),
            context,
            remote_file_id,
            Utc::now().to_rfc3339()
        ],
    )?;
    Ok(backup_id)
}

fn workspace_signature(db:&Database,sub:&str) -> AppResult<String> {
    let mut state = build_local_manifest(db,sub)?;
    for profile in state.device_profiles.values_mut() { if profile.is_current {profile.updated_at.clear();} }
    manifest_hash(&state)
}

fn drive_snapshot(files: &[DriveFileItem]) -> String {
    let mut ids: Vec<_> = files.iter().filter(|f| f.name.starts_with("rev-") || f.name.starts_with("reset-")).map(|f|(&f.name,&f.id)).collect();
    ids.sort();
    hex::encode(Sha256::digest(serde_json::to_vec(&ids).unwrap_or_default()))
}

pub async fn probe_drive(db:&Database,store:Arc<dyn TokenStore>) -> AppResult<(bool,usize)> {
    let sub = sync_account_status(db)?.account_sub.ok_or_else(|| AppError::validation("Chưa đăng nhập."))?;
    let drive = DriveClient::new(DriveConfig::from_env(),OAuthConfig::from_env()?,store,sub.clone())?;
    let files = drive.list_appdata_files().await?;
    let mut revisions = Vec::new();
    let mut epoch = 1;
    for file in &files {
        if file.name.starts_with("reset-") {
            let reset:CloudResetMarker=serde_json::from_slice(&drive.download_bytes(&file.id).await?)?;
            epoch=epoch.max(reset.new_epoch);
        } else if file.name.starts_with("rev-") {
            let rev:CloudRevisionDoc=serde_json::from_slice(&drive.download_bytes(&file.id).await?)?;
            if manifest_hash(&rev.manifest)? != rev.manifest_hash {return Err(AppError::validation("Không xác minh được phiên bản Drive."));}
            revisions.push(rev);
        }
    }
    revisions.retain(|r|r.dataset_epoch>=epoch);
    let parents:HashSet<_>=revisions.iter().flat_map(|r|r.parents.iter()).collect();
    let ids:HashSet<_>=revisions.iter().filter(|r|!parents.contains(&r.op_uuid)).flat_map(|r|r.manifest.skills.values()).filter(|s|s.state=="active").map(|s|&s.skill_uuid).collect();
    if db.get_meta("active_sync_account_sub")?.as_deref()!=Some(&sub) {return Err(AppError::cancelled());}
    db.set_meta(&format!("drive_review_{}",sub),&drive_snapshot(&files))?;
    db.set_meta(&format!("local_review_{}",sub),&workspace_signature(db,&sub)?)?;
    Ok((!revisions.is_empty(),ids.len()))
}

/// Completes first-time sync consent (or account-switch re-consent §22.5, AC43, AC118) and triggers initial sync!
pub async fn sync_first_setup(
    db: &Database,
    ops: &OperationManager,
    store: Arc<dyn TokenStore>,
    mode: &str, // upload_local | download_remote | merge
    drive_cfg: Option<DriveConfig>,
    oauth_cfg: Option<OAuthConfig>,
) -> AppResult<SyncNowOutcome> {
    let sub = db
        .get_meta("active_sync_account_sub")?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("Vui lòng đăng nhập tài khoản Google trước."))?;
    if !matches!(mode,"merge"|"upload_local"|"download_remote") {return Err(AppError::validation("Lựa chọn đồng bộ không hợp lệ."));}
    let _ = sub;
    sync_now_with_mode(db, ops, store, Some(mode), drive_cfg, oauth_cfg, &[]).await
}

/// Runs a complete single-flight multi-head 3-way cloud sync against Google Drive `appDataFolder` (§9, §17.2-17.5).
/// NEVER auto-installs onto any AI Agent (Invariant #5).
pub async fn sync_now(
    db: &Database,
    ops: &OperationManager,
    store: Arc<dyn TokenStore>,
    drive_cfg: Option<DriveConfig>,
    oauth_cfg: Option<OAuthConfig>,
) -> AppResult<SyncNowOutcome> {
    sync_now_with_mode(db, ops, store, None, drive_cfg, oauth_cfg, &[]).await
}

#[derive(Deserialize, Clone)]
pub struct ReviewedChoice {
    pub conflict_id: String,
    pub signature: String,
    pub choice: String,
}

pub(crate) async fn sync_now_with_mode(
    db: &Database,
    ops: &OperationManager,
    store: Arc<dyn TokenStore>,
    initial_mode: Option<&str>,
    drive_cfg: Option<DriveConfig>,
    oauth_cfg: Option<OAuthConfig>,
    choices: &[ReviewedChoice],
) -> AppResult<SyncNowOutcome> {
    let _single_flight = ops
        .sync_lock
        .try_lock()
        .map_err(|_| AppError::validation("Đang đồng bộ. Vui lòng thử lại."))?;
    let result = sync_locked(db, ops, store, initial_mode, drive_cfg, oauth_cfg, choices).await;
    let mut outcome = record_auth_error(db, result)?;
    if matches!(outcome.status.as_str(), "conflicts" | "synced") {
        if let Some(sub) = &outcome.account.account_sub {
            set_pending_conflict(db, sub, outcome.status == "conflicts")?;
            outcome.account = sync_account_status(db)?;
        }
    }
    Ok(outcome)
}

pub(crate) fn record_auth_error<T>(db: &Database, result: AppResult<T>) -> AppResult<T> {
    if result.as_ref().is_err_and(|e| e.code == "GOOGLE_REAUTH") {
        if let Ok(Some(sub)) = db.get_meta("active_sync_account_sub") {
            let _ = db.set_meta(&format!("reauth_{sub}"), "1");
        }
    }
    result
}

type ResetRecord = (CloudResetMarker, BTreeMap<String, String>, String, usize);

// Keep the legacy marker tuple readable. Absence of a receipt means uncertain delivery.
#[derive(Serialize, Deserialize)]
struct ResetIntent {
    paused: bool,
    enabled: bool,
    auto_sync: bool,
    rejected: bool,
}

enum ResetState {
    Absent,
    Verified,
    Superseded(i64),
}

async fn check_reset(
    drive: &DriveClient,
    files: &[DriveFileItem],
    expected: &CloudResetMarker,
) -> AppResult<ResetState> {
    let mut found = false;
    let mut newer = None;
    for file in files
        .iter()
        .filter(|f| f.name.starts_with("reset-") && f.name.ends_with(".json"))
    {
        let remote: CloudResetMarker = serde_json::from_slice(&drive.download_bytes(&file.id).await?)?;
        if file.name != format!("reset-{}.json", remote.new_epoch) || remote.schema_version != 1 {
            return Err(AppError::validation("Không xác minh được dấu đặt lại."));
        }
        if remote == *expected {
            found = true;
        } else if remote.new_epoch >= expected.new_epoch {
            newer = Some(remote.new_epoch.max(newer.unwrap_or(0)));
        }
    }
    Ok(match newer {
        Some(epoch) => ResetState::Superseded(epoch),
        None if found => ResetState::Verified,
        None => ResetState::Absent,
    })
}

// Only restore after a complete Drive listing classified this exact marker as absent.
fn clear_reset(db: &Database, key: &str, sub: &str, restore: Option<&CloudResetMarker>) -> AppResult<()> {
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    if let Some(marker) = restore {
        let raw: String = tx.query_row("SELECT value FROM app_meta WHERE key=?1", [key], |r| r.get(0))?;
        let (pending, _, _, _): ResetRecord = serde_json::from_str(&raw)?;
        let intent: Option<String> = tx.query_row("SELECT value FROM app_meta WHERE key=?1",
            [format!("{key}_intent")], |r| r.get(0)).optional()?;
        let intent: Option<ResetIntent> = intent.map(|v| serde_json::from_str(&v)).transpose()?;
        let Some(intent) = intent.filter(|i| i.rejected) else {
            return Err(AppError::validation("Chưa xác minh được lần đặt lại Cloud. Dữ liệu được giữ nguyên để chờ xác minh."));
        };
        if pending != *marker || tx.execute(
            "UPDATE sync_accounts SET paused=CASE WHEN paused=1 AND enabled=?1 THEN ?2 ELSE paused END
             WHERE account_sub=?3 AND dataset_uuid=?4 AND device_uuid=?5 AND dataset_epoch+1=?6
             AND account_sub=(SELECT value FROM app_meta WHERE key='active_sync_account_sub')",
            params![intent.enabled, intent.paused, sub, marker.dataset_uuid, marker.device_uuid, marker.new_epoch],
        )? != 1 {
            return Err(AppError::revision_mismatch("Phiên đặt lại Cloud đã thay đổi."));
        }
    }
    tx.execute(
        "DELETE FROM app_meta WHERE key IN (?1,?2)",
        params![key, format!("{key}_intent")],
    )?;
    tx.commit()?;
    Ok(())
}

async fn sync_locked(
    db: &Database,
    ops: &OperationManager,
    store: Arc<dyn TokenStore>,
    initial_mode: Option<&str>,
    drive_cfg: Option<DriveConfig>,
    oauth_cfg: Option<OAuthConfig>,
    choices: &[ReviewedChoice],
) -> AppResult<SyncNowOutcome> {
    if initial_mode.is_some_and(|m| !matches!(m, "merge" | "download_remote" | "upload_local")) {
        return Err(AppError::validation("Lựa chọn đồng bộ không hợp lệ."));
    }
    let account = sync_account_status(db)?;
    let Some(sub) = account.account_sub.clone() else {
        return Err(AppError::validation("Chưa đăng nhập Google Drive."));
    };
    let dataset: String = db.conn.lock().unwrap().query_row(
        "SELECT dataset_uuid FROM sync_accounts WHERE account_sub=?1", [&sub], |r| r.get(0))?;
    let reset_key = format!("reset_pending_{sub}_{dataset}");
    let pending_reset = db.get_meta(&reset_key)?.filter(|v| !v.is_empty());
    if pending_reset.is_none() && account.needs_first_setup && initial_mode.is_none() {
        return Ok(SyncNowOutcome {
            status: "first_setup_required".into(),
            message: "Cần xác nhận lựa chọn đồng bộ lần đầu trước khi truyền dữ liệu.".into(),
            revision_id: None,
            uploaded_packages: 0,
            downloaded_packages: 0,
            conflicts: Vec::new(),
            account,
        });
    }
    if pending_reset.is_none() && account.paused && initial_mode.is_none() {
        return Ok(SyncNowOutcome {
            status: "paused".into(),
            message: "Đồng bộ đang tạm dừng.".into(),
            revision_id: None,
            uploaded_packages: 0,
            downloaded_packages: 0,
            conflicts: Vec::new(),
            account,
        });
    }

    let dcfg = drive_cfg.unwrap_or_else(DriveConfig::from_env);
    let ocfg = match oauth_cfg {
        Some(c) => c,
        None => OAuthConfig::from_env()?,
    };
    let drive = DriveClient::new(dcfg, ocfg, store, sub.clone())?;

    let (dataset_uuid, local_epoch, device_uuid, mut base_manifest_opt) = {
        let conn = db.conn.lock().unwrap();
        let row: (String, i64, String, Option<String>) = conn.query_row(
            "SELECT dataset_uuid, dataset_epoch, device_uuid, base_manifest_json FROM sync_accounts WHERE account_sub = ?1",
            params![sub],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let bm = row
            .3
            .as_deref()
            .and_then(|j| serde_json::from_str::<CloudManifest>(j).ok());
        (row.0, row.1, row.2, bm)
    };

    let mut account = account;
    if let Some(raw) = pending_reset {
        let (marker, _, _, _): ResetRecord = serde_json::from_str(&raw)?;
        if marker.schema_version != 1 || marker.dataset_uuid != dataset_uuid || marker.device_uuid != device_uuid
            || !(local_epoch..=local_epoch + 1).contains(&marker.new_epoch)
        {
            return Err(AppError::revision_mismatch("Phiên đặt lại Cloud không còn hợp lệ."));
        }
        let files = drive.list_appdata_files().await?;
        match check_reset(&drive, &files, &marker).await? {
            ResetState::Superseded(epoch) => {
                archive_verified(db, &drive, &sub, local_epoch, &files).await?;
                commit_reset(db, &sub, epoch)?;
                clear_reset(db, &reset_key, &sub, None)?;
                return Ok(SyncNowOutcome {
                    status: "reset_detected".into(),
                    message: "Thiết bị khác đã đặt lại Drive. Hãy kiểm tra lại đồng bộ.".into(),
                    revision_id: None, uploaded_packages: 0, downloaded_packages: 0,
                    conflicts: vec![], account: sync_account_status(db)?,
                });
            }
            ResetState::Verified => {
                commit_reset(db, &sub, marker.new_epoch)?;
                return Err(AppError::validation("Đã xác minh đặt lại Cloud. Cần hoàn tất dọn dữ liệu đã xác nhận."));
            }
            ResetState::Absent => {}
        }
        clear_reset(db, &reset_key, &sub, Some(&marker))?;
        account = sync_account_status(db)?;
        if account.paused || account.needs_first_setup {
            return Err(AppError::validation("Đã hủy đặt lại Cloud. Hãy kiểm tra cài đặt đồng bộ."));
        }
    }
    let journal_key = format!("publishing_{sub}");
    let workspace = db.get_meta("workspace_uuid")?.unwrap_or_default();
    let pending: Option<(String, String, Option<String>, String, CloudRevisionDoc)> = db
        .get_meta(&journal_key)?
        .filter(|raw| !raw.is_empty())
        .map(|raw| serde_json::from_str(&raw))
        .transpose()?;
    // 1. List Drive appDataFolder files
    let files = drive.list_appdata_files().await?;
    let snapshot = drive_snapshot(&files);
    let local_before = workspace_signature(db,&sub)?;
    let mut existing_pkg_names: HashSet<String> = HashSet::new();
    let mut pkg_file_ids: HashMap<String, String> = HashMap::new();
    let mut rev_files: Vec<DriveFileItem> = Vec::new();
    let mut reset_files: Vec<DriveFileItem> = Vec::new();

    for f in &files {
        if f.name.starts_with("pkg-") && f.name.ends_with(".zip") {
            let hash = f
                .name
                .trim_start_matches("pkg-")
                .trim_end_matches(".zip")
                .to_string();
            existing_pkg_names.insert(f.name.clone());
            pkg_file_ids.insert(hash, f.id.clone());
        } else if f.name.starts_with("rev-") && f.name.ends_with(".json") {
            rev_files.push(f.clone());
        } else if f.name.starts_with("reset-") && f.name.ends_with(".json") {
            reset_files.push(f.clone());
        }
    }

    // 2. Check reset-<epoch>.json markers FIRST (§17.3, AC49, AC119: prevent offline device from resurrecting deleted cloud data!)
    let mut highest_remote_epoch = local_epoch;
    for rf in &reset_files {
        let marker: CloudResetMarker = serde_json::from_slice(&drive.download_bytes(&rf.id).await?)?;
        highest_remote_epoch = highest_remote_epoch.max(marker.new_epoch);
    }
    if highest_remote_epoch > local_epoch {
        base_manifest_opt = None;
        db.conn.lock().unwrap().execute(
            "UPDATE sync_accounts SET paused=1,enabled=0 WHERE account_sub=?1",
            params![sub],
        )?;
        archive_verified(db, &drive, &sub, local_epoch, &files).await?;
    }
    if highest_remote_epoch > local_epoch && initial_mode.is_none() {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "UPDATE sync_accounts SET dataset_epoch = ?1, paused = 1, enabled = 0, base_revision_id = NULL, base_manifest_json = NULL WHERE account_sub = ?2",
            params![highest_remote_epoch, sub],
        )?;
        drop(conn);
        let updated_acc = sync_account_status(db)?;
        db.append_log(
            "sync_reset_detected",
            "Phát hiện dữ liệu đám mây đã bị xóa từ thiết bị khác",
            &format!("Đã tạm dừng đồng bộ ở epoch {} để tránh hồi sinh dữ liệu đã xóa.", highest_remote_epoch),
        )?;
        return Ok(SyncNowOutcome {
            status: "reset_detected".into(),
            message: "Dữ liệu đám mây đã được xóa từ một thiết bị khác. Đồng bộ đã tạm dừng để bạn xác nhận lại.".into(),
            revision_id: None,
            uploaded_packages: 0,
            downloaded_packages: 0,
            conflicts: Vec::new(),
            account: updated_acc,
        });
    }

    // 3. Load remote revisions for current epoch and find immutable head(s)
    let mut remote_revs: Vec<CloudRevisionDoc> = Vec::new();
    for rf in &rev_files {
        let doc: CloudRevisionDoc = serde_json::from_slice(&drive.download_bytes(&rf.id).await?)?;
        if doc.dataset_epoch == highest_remote_epoch {
            if manifest_hash(&doc.manifest)? != doc.manifest_hash {
                return Err(AppError::validation("Phiên bản Drive sai mã băm."));
            }
            if doc.op_uuid.is_empty()
                || doc.schema_version != 1
                || rf.name != format!("rev-{}.json", doc.op_uuid)
            {
                return Err(AppError::validation("Revision Drive không hợp lệ."));
            }
            if let Some(previous) = remote_revs.iter().find(|r| r.op_uuid == doc.op_uuid) {
                if serde_json::to_vec(previous)? != serde_json::to_vec(&doc)? {
                    return Err(AppError::validation("Trùng revision khác nội dung."));
                }
                continue;
            }
            remote_revs.push(doc);
        }
    }
    validate_graph(&remote_revs)?;
    // A previous request may have reached Drive even if the client never got its response.
    // Only complete that exact operation under the same consent and unchanged workspace.
    if let Some((ws, local, mode, _, doc)) = &pending {
        if ws == &workspace
            && local == &local_before
            && mode.as_deref() == initial_mode
            && doc.dataset_epoch == highest_remote_epoch
            && doc.dataset_uuid == dataset_uuid
            && remote_revs.iter().any(|r| {
                r.op_uuid == doc.op_uuid
                    && r.manifest_hash == doc.manifest_hash
                    && r.parents == doc.parents
            })
        {
            if manifest_hash(&doc.manifest)? != doc.manifest_hash {
                return Err(AppError::validation("Nhật ký đồng bộ không hợp lệ."));
            }
            for v in doc.manifest.skills.values() {
                if let Some(h) = &v.package_hash {
                    if !valid_package(db, h) {
                        let fid = pkg_file_ids.get(h).ok_or_else(|| {
                            AppError::validation("Thiếu gói để hoàn tất đồng bộ.")
                        })?;
                        install_downloaded_package_zip(db, h, &drive.download_bytes(fid).await?)?;
                    }
                }
            }
            if drive_snapshot(&drive.list_appdata_files().await?) != snapshot {
                return Err(AppError::revision_mismatch(
                    "Drive đã thay đổi. Hãy thử lại.",
                ));
            }
            finish_publication(
                db,
                &sub,
                doc.dataset_epoch,
                &doc.op_uuid,
                &doc.manifest,
                &local_before,
                initial_mode,
            )?;
            return Ok(SyncNowOutcome {
                status: "synced".into(),
                message: "Đã xác minh và hoàn tất lần đồng bộ bị gián đoạn.".into(),
                revision_id: Some(doc.op_uuid.clone()),
                uploaded_packages: 0,
                downloaded_packages: 0,
                conflicts: vec![],
                account: sync_account_status(db)?,
            });
        }
    }
    if initial_mode.is_some() {
        if let Some(expected) = db.get_meta(&format!("drive_review_{}", sub))? {
            if !expected.is_empty()
                && (expected != snapshot
                    || db.get_meta(&format!("local_review_{}", sub))?.as_deref()
                        != Some(&local_before))
            {
                return Err(AppError::validation(
                    "Dữ liệu Drive đã thay đổi. Vui lòng mở lại thiết lập.",
                ));
            }
        }
    }

    let parent_refs: HashSet<String> = remote_revs
        .iter()
        .flat_map(|r| r.parents.iter().cloned())
        .collect();
    let mut heads: Vec<CloudRevisionDoc> = remote_revs
        .iter()
        .filter(|r| !parent_refs.contains(&r.op_uuid))
        .cloned()
        .collect();
    heads.sort_by(|a, b| a.op_uuid.cmp(&b.op_uuid));

    if heads.is_empty() && (base_manifest_opt.is_some() || initial_mode == Some("download_remote") || !remote_revs.is_empty()) {
        return Err(AppError::validation("Không xác minh được thư viện Drive. Đã dừng đồng bộ."));
    }
    if initial_mode == Some("upload_local") && !heads.is_empty() {
        return Err(AppError::validation("Drive đã có thư viện. Vui lòng chọn hợp nhất."));
    }
    // Reconcile a one-sided change against a shared parent. Never pick a package by clock time.
    let local_manifest = build_local_manifest(db, &sub)?;
    let mut pending_backups = Vec::new();
    let mut branch_conflicts = BTreeMap::new();
    let mut meta_backups = Vec::new();
    let mut left_versions = BTreeMap::new();
    let mut branch_sources = BTreeMap::new();
    let mut independent = HashSet::new();
    // High #2: Fold ALL concurrent heads sequentially so no concurrent head's changes are silently dropped!
    let remote_head_manifest: Option<CloudManifest> = if heads.is_empty() {
        None
    } else {
        let mut combined = heads[0].manifest.clone();
        for (idx, extra_head) in heads.iter().enumerate().skip(1) {
            // The left side is a virtual merge of all previously folded tips.
            let mut virtual_left = heads[0].clone();
            if idx > 1 {
                virtual_left.op_uuid = String::new();
                virtual_left.parents = heads[..idx].iter().map(|r| r.op_uuid.clone()).collect();
            }
            let shared_parent = common_revision(&remote_revs, &[virtual_left, extra_head.clone()]);
            merge_catalog(
                &mut combined,
                &extra_head.manifest,
                shared_parent.map(|v| &v.manifest),
                &mut meta_backups,
            )?;
            for (duuid, dp) in &extra_head.manifest.device_profiles {
                let extra_ts = dp.deleted_at.as_deref().unwrap_or(&dp.updated_at);
                combined
                    .device_profiles
                    .entry(duuid.clone())
                    .and_modify(|cur| {
                        let cur_ts = cur.deleted_at.as_deref().unwrap_or(&cur.updated_at);
                        if extra_ts >= cur_ts {
                            *cur = dp.clone();
                        }
                    })
                    .or_insert_with(|| dp.clone());
            }
            for (sid, sk) in &extra_head.manifest.skills {
                if let Some(prev_sk) = combined.skills.get(sid) {
                    if sk == prev_sk {
                        continue;
                    }
                    let common = shared_parent.and_then(|r| r.manifest.skills.get(sid));
                    if common == Some(prev_sk) {
                        combined.skills.insert(sid.clone(), sk.clone());
                    } else if common != Some(sk) {
                        let mut left = prev_sk.clone();
                        let mut right = sk.clone();
                        left.updated_at.clear();
                        right.updated_at.clear();
                        if left == right {
                            continue;
                        }
                        let base_content = common.map(|b| (&b.package_hash, &b.state));
                        let l_content = (&prev_sk.package_hash, &prev_sk.state);
                        let r_content = (&sk.package_hash, &sk.state);
                        let mut next = prev_sk.clone();
                        let mut metadata_overlap = merge_skill_fields(&mut next, sk, common);
                        let mut source_overlap = false;
                        if l_content == r_content {
                            source_overlap = merge_package_source(&mut next, sk, common);
                        } else if Some(l_content) == base_content {
                            next = with_skill_fields(sk.clone(), &next);
                        } else if Some(r_content) != base_content {
                            let versions = branch_conflicts.entry(sid.clone())
                                .or_insert_with(|| vec![prev_sk.clone()]);
                            if let Some(existing) = versions.iter_mut().find(|v|
                                v.package_hash == sk.package_hash && v.state == sk.state)
                            {
                                source_overlap = merge_package_source(existing, sk, common);
                            } else {
                                versions.push(sk.clone());
                            }
                        }
                        // Unrelated initial imports have no common metadata to inherit.
                        if common.is_none() && l_content != r_content {
                            independent.insert(sid.clone());
                            next = prev_sk.clone();
                            metadata_overlap = false;
                        }
                        // An independent head can still conflict with another version of its own package.
                        if metadata_overlap || source_overlap {
                            // Ignore timestamp-only differences in source conflicts, but save the full entry.
                            let identity = if source_overlap { &right } else { sk };
                            let key = stable_uuid(&serde_json::to_vec(&(&snapshot, sid, identity))?);
                            pending_backups.push((key, "skill_metadata", sk.clone(),
                                "Siêu dữ liệu từ nhánh Drive đồng thời"));
                        }
                        combined.skills.insert(sid.clone(), next);
                    }
                } else {
                    combined.skills.insert(sid.clone(), sk.clone());
                }
            }
        }
        for (sid, versions) in &mut branch_conflicts {
            let local = local_manifest
                .skills
                .get(sid)
                .filter(|_| initial_mode != Some("download_remote"));
            let base = base_manifest_opt.as_ref().and_then(|m| m.skills.get(sid));
            let changed = local.filter(|v| !base.is_some_and(|b|
                v.package_hash == b.package_hash && v.state == b.state));
            let fields = &combined.skills[sid];
            // The working head may itself have gained source information during the fold.
            if let Some(first) = versions.iter_mut().find(|v|
                v.package_hash == fields.package_hash && v.state == fields.state)
            {
                first.source = fields.source.clone();
            }
            let mut left = changed.unwrap_or(fields).clone();
            if let Some(remote) = versions.iter().find(|v|
                v.package_hash == left.package_hash && v.state == left.state)
            {
                // The subsequent local/remote merge compares this with the actual local source.
                left.source = remote.source.clone();
            }
            if !independent.contains(sid) {
                left = with_skill_fields(left, fields);
            }
            combined.skills.insert(sid.clone(), left.clone());
            for version in versions.iter() {
                if left.package_hash == version.package_hash && left.state == version.state
                {
                    continue;
                }
                let key = hex::encode(Sha256::digest(serde_json::to_vec(&(
                    &sub, highest_remote_epoch, &snapshot, version,
                ))?));
                let id = format!("head-{key}");
                left_versions.insert(id.clone(), left.clone());
                branch_sources.insert(id.clone(), changed.is_none());
                pending_backups.push((
                    id,
                    "skill",
                    version.clone(),
                    "Bản khác từ nhánh Drive đồng thời",
                ));
            }
        }
        Some(combined)
    };
    let parent_op_uuids: Vec<String> = heads.iter().map(|h| h.op_uuid.clone()).collect();

    // 4. Perform 3-way merge (or initial_mode upload_local / download_remote)
    let mut merged = local_manifest.clone();

    let mut conflicts: Vec<SyncConflictItemDto> = Vec::new();
    let mut packages_to_download: HashSet<String> = HashSet::new();

    for (id, kind, remote, _) in &pending_backups {
        if *kind != "skill" {
            continue;
        }
        let Some(local) = left_versions.get(id) else {
            continue;
        };
        let local_deleted = local.state != "active";
        let remote_deleted = remote.state != "active";
        conflicts.push(SyncConflictItemDto {
            cloud_pair: false,
            conflict_id: id.clone(),
            skill_uuid: remote.skill_uuid.clone(),
            display_name: local.display_name.clone(),
            signature: compute_conflict_signature(
                &remote.skill_uuid,
                local.package_hash.as_deref(),
                remote.package_hash.as_deref(),
                &local.state,
                &remote.state,
            ),
            local_deleted,
            remote_deleted,
            is_delete_conflict: local_deleted != remote_deleted,
            local_lines: vec![format!(
                "{} · {} · {}",
                local.display_name,
                local.state,
                local.package_hash.as_deref().unwrap_or("")
            )],
            remote_lines: vec![format!(
                "{} · {} · {}",
                remote.display_name,
                remote.state,
                remote.package_hash.as_deref().unwrap_or("")
            )],
            total_conflicts: 0,
        });
    }
    if let Some(ref rmanifest) = remote_head_manifest {
        match initial_mode {
            Some("upload_local") => {
                // Keep local manifest as winner; preserve remote device profiles
                for (duuid, dp) in &rmanifest.device_profiles {
                    if duuid != &device_uuid {
                        merged.device_profiles.entry(duuid.clone()).or_insert_with(|| dp.clone());
                    }
                }
            }
            Some("download_remote") => {
                // Replace local manifest with remote manifest
                merged = rmanifest.clone();
                let current_dp = build_current_device_profile(db)?;
                merged.device_profiles.insert(current_dp.device_uuid.clone(), current_dp);
                for sk in merged.skills.values() {
                    if let Some(ref ph) = sk.package_hash {
                        if !ph.is_empty() && !db.cas()?.package_dir(ph).is_dir() {
                            packages_to_download.insert(ph.clone());
                        }
                    }
                }
            }
            _ => {
                // True 3-way merge against base_manifest_opt
                let base_skills = base_manifest_opt.as_ref().map(|b| &b.skills);
                merge_catalog(
                    &mut merged,
                    rmanifest,
                    base_manifest_opt.as_ref(),
                    &mut meta_backups,
                )?;
                // Merge device profiles WITH tombstone propagation (High #3: newest effective_ts wins, deleted_at never resurrected!)
                for (duuid, rdp) in &rmanifest.device_profiles {
                    if duuid == &device_uuid {
                        continue;
                    }
                    let r_ts = rdp.deleted_at.as_deref().unwrap_or(&rdp.updated_at);
                    merged
                        .device_profiles
                        .entry(duuid.clone())
                        .and_modify(|ldp| {
                            let l_ts = ldp.deleted_at.as_deref().unwrap_or(&ldp.updated_at);
                            if r_ts > l_ts {
                                *ldp = rdp.clone();
                            }
                        })
                        .or_insert_with(|| rdp.clone());
                }

                // Merge skills field-by-field (§17.2, §22.4)
                let all_skill_ids: HashSet<String> = merged
                    .skills
                    .keys()
                    .chain(rmanifest.skills.keys())
                    .cloned()
                    .collect();

                for sid in all_skill_ids {
                    let l_opt = merged.skills.get(&sid).cloned();
                    let r_opt = rmanifest.skills.get(&sid).cloned();
                    let b_opt = base_skills.and_then(|m| m.get(&sid)).cloned();

                    match (l_opt, r_opt) {
                        (None, Some(rs)) => {
                            if rs.state != "purged" {
                                if let Some(ref ph) = rs.package_hash {
                                    if !ph.is_empty() && !db.cas()?.package_dir(ph).is_dir() {
                                        packages_to_download.insert(ph.clone());
                                    }
                                }
                            }
                            merged.skills.insert(sid, rs);
                        }
                        (Some(_), None) => {
                            // Local only — keep local
                        }
                        (Some(mut ls), Some(rs)) => {
                            if ls == rs {
                                continue;
                            }
                            let base_hash = b_opt.as_ref().and_then(|b| b.package_hash.clone());
                            let base_state = b_opt.as_ref().map(|b| b.state.as_str());
                            let l_pkg_changed = ls.package_hash != base_hash;
                            let r_pkg_changed = rs.package_hash != base_hash;
                            let l_state_changed = base_state.map(|bs| ls.state != bs).unwrap_or(true);
                            let r_state_changed = base_state.map(|bs| rs.state != bs).unwrap_or(true);
                            let l_deleted = ls.state == "purged" || ls.state == "trash";
                            let r_deleted = rs.state == "purged" || rs.state == "trash";
                            let both_changed =
                                (l_pkg_changed || l_state_changed) && (r_pkg_changed || r_state_changed);

                            // Check content conflict or delete-vs-modify conflict (only when BOTH sides changed from base!)
                            if (l_pkg_changed && r_pkg_changed && ls.package_hash != rs.package_hash)
                                || (l_deleted != r_deleted && both_changed)
                            {
                                let sig = compute_conflict_signature(
                                    &sid,
                                    ls.package_hash.as_deref(),
                                    rs.package_hash.as_deref(),
                                    &ls.state,
                                    &rs.state,
                                );
                                let conflict_id = format!("cf-{}-{}", &sig[..12], &snapshot[..12]);

                                if b_opt.is_none() {
                                    independent.insert(sid.clone());
                                } else if merge_skill_fields(&mut ls, &rs, b_opt.as_ref()) {
                                    pending_backups.push((format!("meta-{conflict_id}"), "skill_metadata",
                                        rs.clone(), "Xung đột siêu dữ liệu"));
                                }
                                merged.skills.insert(sid.clone(), ls.clone());
                                // Store remote version in deduplicated conflict_backups so user never loses data (§22.4)
                                pending_backups.push((
                                    conflict_id.clone(),
                                    "skill",
                                    rs.clone(),
                                    "Xung đột nội dung khi đồng bộ đám mây",
                                ));

                                if let Some(ref rph) = rs.package_hash {
                                    if !rph.is_empty() && !db.cas()?.package_dir(rph).is_dir() {
                                        packages_to_download.insert(rph.clone());
                                    }
                                }

                                conflicts.push(SyncConflictItemDto {
                                    cloud_pair: false,
                                    conflict_id,
                                    skill_uuid: sid.clone(),
                                    display_name: ls.display_name.clone(),
                                    signature: sig,
                                    is_delete_conflict: l_deleted != r_deleted,
                                    local_deleted: l_deleted,
                                    remote_deleted: r_deleted,
                                    local_lines: vec![format!(
                                        "Bản cục bộ: {} (trạng thái: {}, hash: {})",
                                        ls.display_name,
                                        ls.state,
                                        ls.package_hash.as_deref().unwrap_or("none")
                                    )],
                                    remote_lines: vec![format!(
                                        "Bản đám mây: {} (trạng thái: {}, hash: {})",
                                        rs.display_name,
                                        rs.state,
                                        rs.package_hash.as_deref().unwrap_or("none")
                                    )],
                                    total_conflicts: 0,
                                });
                                continue;
                            }

                            // Non-conflicting package update from remote
                            if !l_pkg_changed && r_pkg_changed {
                                ls.package_hash = rs.package_hash.clone();
                                ls.slug = rs.slug.clone();
                                ls.source = rs.source.clone();
                                if let Some(ref ph) = ls.package_hash {
                                    if !ph.is_empty() && !db.cas()?.package_dir(ph).is_dir() {
                                        packages_to_download.insert(ph.clone());
                                    }
                                }
                            }

                            // Non-conflicting state transition from remote (trash / purge / restore from trash — Critical #1)
                            if !l_state_changed && r_state_changed {
                                ls.state = rs.state.clone();
                                ls.deleted_at = rs.deleted_at.clone();
                                if ls.state == "active" {
                                    if let Some(ref ph) = ls.package_hash {
                                        if !ph.is_empty() && !db.cas()?.package_dir(ph).is_dir() {
                                            packages_to_download.insert(ph.clone());
                                        }
                                    }
                                }
                            }

                            // Field-level metadata merge (§17.2): non-overlapping fields merge; same-field conflict prefers L and backs up R!
                            let mut overlap = merge_skill_fields(&mut ls, &rs, b_opt.as_ref());
                            if ls.package_hash == rs.package_hash {
                                overlap |= merge_package_source(&mut ls, &rs, b_opt.as_ref());
                            }
                            if overlap {
                                let cid = format!("meta-{}-{}", sid, &snapshot[..12]);
                                pending_backups.push((
                                    cid.clone(),
                                    "skill_metadata",
                                    rs.clone(),
                                    "Xung đột siêu dữ liệu",
                                ));
                            }

                            if ls != local_manifest.skills[&sid] {
                                ls.updated_at = rs.updated_at.clone();
                            }
                            merged.skills.insert(sid, ls);
                        }
                        (None, None) => {}
                    }
                }
            }
        }
    }

    let review_scope = Sha256::digest(serde_json::to_vec(&(
        &sub,
        &dataset_uuid,
        highest_remote_epoch,
        db.get_meta("workspace_uuid")?,
        &local_before,
        &snapshot,
        &parent_op_uuids,
        &merged.skills,
        &merged.groups,
        initial_mode,
    ))?).to_vec();
    let mut preserved = Vec::new();
    let mut resolved = HashSet::new();
    let mut waiting = HashSet::new();
    let mut remaining = Vec::new();
    conflicts.sort_by(|a, b| a.conflict_id.cmp(&b.conflict_id));
    for mut conflict in conflicts {
        let id = &conflict.conflict_id;
        let sid = &conflict.skill_uuid;
        let right = &pending_backups
            .iter()
            .find(|p| &p.0 == id)
            .ok_or_else(|| AppError::validation("Thiếu phiên bản đối chiếu."))?
            .2;
        let left = merged
            .skills
            .get(sid)
            .ok_or_else(|| AppError::validation("Thiếu phiên bản làm việc."))?
            .clone();
        if left.package_hash == right.package_hash && left.state == right.state {
            continue;
        }
        conflict.signature = hex::encode(Sha256::digest(serde_json::to_vec(&(
            &review_scope,
            id,
            &left,
            right,
        ))?));
        conflict.local_deleted = left.state != "active";
        conflict.remote_deleted = right.state != "active";
        conflict.is_delete_conflict = conflict.local_deleted != conflict.remote_deleted;
        conflict.display_name = left.display_name.clone();
        left_versions.insert(id.clone(), left.clone());
        conflict.cloud_pair = branch_sources.get(id).copied().unwrap_or(false)
            || !local_manifest.skills.get(sid).is_some_and(|v|
                v.package_hash == left.package_hash && v.state == left.state);
        if let Some(decision) = choices.iter().find(|v| v.conflict_id == *id) {
            if waiting.contains(sid)
                || decision.signature != conflict.signature
                || !resolved.insert(id.clone())
            {
                return Err(AppError::revision_mismatch(
                    "Dữ liệu đã thay đổi. Vui lòng xem lại xung đột.",
                ));
            }
            let effective = if independent.contains(sid) {
                right.clone()
            } else {
                with_skill_fields(right.clone(), &left)
            };
            if let Some(loser) = choose_version(&mut merged.skills, &left, &effective, decision)? {
                // Keep the unmodified source for restoration, even when its metadata was merged.
                let original = if loser == effective {
                    right
                } else {
                    local_manifest.skills.get(sid).into_iter()
                        .filter(|_| initial_mode != Some("download_remote"))
                        .chain(heads.iter().filter_map(|h| h.manifest.skills.get(sid)))
                        .find(|v| v.package_hash == loser.package_hash && v.state == loser.state
                            && v.source == loser.source && v.slug == loser.slug)
                        .unwrap_or(&loser)
                };
                preserved.push((id.clone(), original.clone()));
            }
        } else {
            waiting.insert(sid.clone());
            remaining.push(conflict);
        }
    }
    if resolved.len() != choices.len() {
        return Err(AppError::revision_mismatch(
            "Lựa chọn đã hết hiệu lực. Vui lòng đồng bộ lại.",
        ));
    }
    let mut conflicts = remaining;
    normalize_groups(&mut merged)?;
    for sk in merged.skills.values() {
        if sk.state == "purged" {
            continue;
        }
        let hash = sk
            .package_hash
            .as_ref()
            .filter(|h| h.len() == 64 && h.bytes().all(|v| v.is_ascii_hexdigit()))
            .ok_or_else(|| AppError::validation("Thiếu hash hợp lệ cho Skill."))?;
        if !valid_package(db, hash) {
            packages_to_download.insert(hash.clone());
        }
    }
    for sk in left_versions
        .values()
        .chain(preserved.iter().map(|(_, sk)| sk))
    {
        if let Some(h) = &sk.package_hash {
            if !valid_package(db, h) {
                packages_to_download.insert(h.clone());
            }
        }
    }
    for (_, _, sk, _) in &pending_backups {
        if let Some(h) = &sk.package_hash {
            if !matches!(crate::core::cas::inspect_package_dir(&db.cas()?.package_dir(h),false),Ok(ref pkg) if pkg.package_hash==*h && pkg.safety_reasons.is_empty() && pkg.validation_error.is_none())
            {
                packages_to_download.insert(h.clone());
            }
        }
    }
    // Fill total_conflicts count
    let total_cf = conflicts.len();
    for c in &mut conflicts {
        c.total_conflicts = total_cf;
    }

    // 5. Download missing CAS packages from Drive (verified by exact SHA-256!)
    let mut downloaded_packages = 0usize;
    for ph in packages_to_download {
        if let Some(fid) = pkg_file_ids.get(&ph) {
            let bytes = drive.download_bytes(fid).await?;
            install_downloaded_package_zip(db, &ph, &bytes)?;
            downloaded_packages += 1;
        } else {return Err(AppError::validation("Thiếu gói trên Drive. Đã dừng đồng bộ."));}
    }

    // If content conflicts exist, pause before writing a new remote revision so user resolves cleanly
    if !conflicts.is_empty() {
        if workspace_signature(db, &sub)? != local_before {
            return Err(AppError::revision_mismatch(
                "Thư viện đã thay đổi. Vui lòng đồng bộ lại.",
            ));
        }
        if drive_snapshot(&drive.list_appdata_files().await?) != snapshot
            || workspace_signature(db, &sub)? != local_before
        {
            return Err(AppError::revision_mismatch(
                "Dữ liệu thay đổi khi chuẩn bị đối chiếu.",
            ));
        }
        for cf in &mut conflicts {
            let version = left_versions
                .get(&cf.conflict_id)
                .or_else(|| local_manifest.skills.get(&cf.skill_uuid));
            let right = pending_backups
                .iter()
                .find(|v| v.0 == cf.conflict_id)
                .map(|v| &v.2);
            let (Some(left), Some(right)) = (version, right) else {
                return Err(AppError::validation("Thiếu phiên bản đối chiếu."));
            };
            (cf.local_lines, cf.remote_lines) = compare_pair(db, &merged.groups, left, right)?;
        }
        let updated_acc = sync_account_status(db)?;
        return Ok(SyncNowOutcome {
            status: "conflicts".into(),
            message: format!(
                "Phát hiện {} xung đột nội dung cần bạn chọn bản giữ lại.",
                conflicts.len()
            ),
            revision_id: None,
            uploaded_packages: 0,
            downloaded_packages,
            conflicts,
            account: updated_acc,
        });
    }

    if workspace_signature(db, &sub)? != local_before
        || db.get_meta("active_sync_account_sub")?.as_deref() != Some(&sub)
        || drive_snapshot(&drive.list_appdata_files().await?) != snapshot
    {
        return Err(AppError::validation(
            "Tài khoản hoặc phiên bản Drive đã thay đổi. Vui lòng đồng bộ lại.",
        ));
    }
    for (id, loser) in preserved {
        if let Some(h) = &loser.package_hash {
            if !valid_package(db, h) {
                return Err(AppError::validation("Chưa bảo toàn được bản bị thay."));
            }
        }
        let side = if pending_backups.iter().any(|v| v.0 == id && v.2 == loser) {
            "remote"
        } else {
            "local"
        };
        save_conflict_backup_dedup(
            db,
            &sub,
            highest_remote_epoch,
            &id,
            "skill",
            &loser.skill_uuid,
            &loser.display_name,
            loser.package_hash.as_deref(),
            &serde_json::to_value(&loser)?,
            "Phiên bản trước khi giải quyết xung đột",
            side,
            "local",
            None,
        )?;
    }
    pending_backups.retain(|(_, kind, _, _)| *kind != "skill");
    for (kind, id, value) in meta_backups {
        let digest = hex::encode(Sha256::digest(serde_json::to_vec(&value)?));
        let key = format!("metadata_archive_{sub}_{highest_remote_epoch}_{kind}_{id}_{digest}");
        if db.get_meta(&key)?.is_none() {
            archive_metadata(db, kind, &value)?;
            db.set_meta(&key, "1")?;
        }
        db.set_meta(
            &format!("branch_backup_{sub}_{highest_remote_epoch}_{kind}_{id}_{digest}"),
            &value.to_string(),
        )?;
    }
    for (id, kind, sk, msg) in pending_backups {
        save_conflict_backup_dedup(
            db,
            &sub,
            highest_remote_epoch,
            &id,
            kind,
            &sk.skill_uuid,
            &sk.display_name,
            sk.package_hash.as_deref(),
            &serde_json::to_value(&sk)?,
            msg,
            "remote",
            "local",
            None,
        )?;
    }
    // SQLite changes and the baseline are committed together after publication.


    // 7. Upload missing immutable `pkg-<sha256>.zip` blobs to Drive
    let mut uploaded_packages = 0usize;
    let mut hashes_needed: HashSet<String> = HashSet::new();
    for sk in merged.skills.values() {
        if sk.state != "purged" {
            if let Some(ref ph) = sk.package_hash {
                if !ph.is_empty() {
                    hashes_needed.insert(ph.clone());
                }
            }
        }
    }
    for ph in hashes_needed {
        let fname = format!("pkg-{}.zip", ph);
        if !existing_pkg_names.contains(&fname) {
            let zip_bytes = zip_cas_package(db, &ph)?;
            let digest = Sha256::digest(&zip_bytes);
            let uploaded = drive
                .upload_immutable_file(&fname, "application/zip", zip_bytes)
                .await?;
            if Sha256::digest(drive.download_bytes(&uploaded).await?) != digest {
                return Err(AppError::validation("Không xác minh được gói vừa tải lên."));
            }
            uploaded_packages += 1;
        }
    }

    // 8. Upload new immutable `rev-<op_uuid>.json` revision document if manifest changed or multi-head merge needed
    // Device-local flags and the polling time must not manufacture a revision.
    if let Some(previous) = heads.first() {
        for (id, dp) in &mut merged.device_profiles {
            if let Some(old) = previous.manifest.device_profiles.get(id) {
                if dp.display_name == old.display_name
                    && dp.deleted_at == old.deleted_at
                    && serde_json::to_vec(&dp.records)? == serde_json::to_vec(&old.records)?
                {
                    dp.updated_at = old.updated_at.clone();
                }
            }
        }
    }
    for dp in merged.device_profiles.values_mut() {
        dp.is_current = false;
    }
    let mhash = manifest_hash(&merged)?;
    let same_as_single_head = heads.len() == 1 && heads[0].manifest_hash == mhash;
    if workspace_signature(db,&sub)? != local_before || db.get_meta("active_sync_account_sub")?.as_deref()!=Some(&sub) || drive_snapshot(&drive.list_appdata_files().await?) != snapshot {
        return Err(AppError::validation("Dữ liệu đã đổi trong khi tải lên. Vui lòng đồng bộ lại."));
    }
    if initial_mode == Some("download_remote") && !local_manifest.skills.is_empty() {
        super::transfer::create_local_backup(
            db,
            &db.backups_dir().to_string_lossy(),
            "pre-cloud-download",
        )?;
    }
    let _publication = ops.publishing.lock().await;
    if workspace_signature(db, &sub)? != local_before
        || (initial_mode.is_none() && read_account(db, false)?.paused != account.paused)
    {
        return Err(AppError::revision_mismatch(
            "Trạng thái thư viện đã thay đổi.",
        ));
    }
    let op_uuid = if same_as_single_head {
        heads[0].op_uuid.clone()
    } else {
        let new_op = stable_uuid(&serde_json::to_vec(&(
            &sub,
            highest_remote_epoch,
            &device_uuid,
            &snapshot,
            &local_before,
            &resolved.iter().collect::<std::collections::BTreeSet<_>>(),
            &mhash,
        ))?);
        let mut rev_doc = CloudRevisionDoc {
            schema_version: 1,
            dataset_uuid,
            dataset_epoch: highest_remote_epoch,
            op_uuid: new_op.clone(),
            device_uuid,
            parents: parent_op_uuids,
            created_at: Utc::now().to_rfc3339(),
            manifest_hash: mhash,
            manifest: merged.clone(),
        };
        if let Some((ws, local, mode, review, previous)) = &pending {
            if ws == &workspace
                && local == &local_before
                && mode.as_deref() == initial_mode
                && review == &snapshot
                && previous.op_uuid == new_op
            {
                rev_doc.created_at = previous.created_at.clone();
            }
        }
        db.set_meta(
            &journal_key,
            &serde_json::to_string(&(
                &workspace,
                &local_before,
                initial_mode,
                &snapshot,
                &rev_doc,
            ))?,
        )?;
        let rev_bytes = serde_json::to_vec(&rev_doc)?;
        let uploaded = drive
            .upload_immutable_file(
                &format!("rev-{}.json", new_op),
                "application/json",
                rev_bytes.clone(),
            )
            .await?;
        if drive.download_bytes(&uploaded).await? != rev_bytes {
            return Err(AppError::validation(
                "Không xác minh được revision vừa công bố.",
            ));
        }
        new_op
    };

    let after = drive.list_appdata_files().await?;
    if !after
        .iter()
        .any(|f| f.name == format!("rev-{op_uuid}.json"))
        || after
            .iter()
            .any(|f| f.name.starts_with("reset-") && !reset_files.iter().any(|old| old.id == f.id))
    {
        return Err(AppError::revision_mismatch(
            "Phiên bản hoặc dấu đặt lại Drive đã thay đổi.",
        ));
    }
    finish_publication(
        db,
        &sub,
        highest_remote_epoch,
        &op_uuid,
        &merged,
        &local_before,
        initial_mode,
    )?;
    if after.iter().any(|f| {
        f.name.starts_with("rev-")
            && f.name != format!("rev-{op_uuid}.json")
            && !rev_files.iter().any(|old| old.id == f.id)
    }) {
        db.conn.lock().unwrap().execute(
            "UPDATE sync_accounts SET dirty_pending=1 WHERE account_sub=?1",
            params![sub],
        )?;
    }
    let updated_acc = sync_account_status(db)?;
    let msg = format!(
        "Đồng bộ thành công (tải lên {} gói, tải xuống {} gói).",
        uploaded_packages, downloaded_packages
    );
    db.append_log("sync_now", "Đồng bộ Google Drive", &msg)?;

    Ok(SyncNowOutcome {
        status: "synced".into(),
        message: msg,
        revision_id: Some(op_uuid),
        uploaded_packages,
        downloaded_packages,
        conflicts: Vec::new(),
        account: updated_acc,
    })
}

fn compute_conflict_signature(
    skill_uuid: &str,
    local_hash: Option<&str>,
    remote_hash: Option<&str>,
    local_state: &str,
    remote_state: &str,
) -> String {
    let mut h = Sha256::new();
    h.update(
        format!(
            "{}|{}|{}|{}|{}",
            skill_uuid,
            local_hash.unwrap_or(""),
            remote_hash.unwrap_or(""),
            local_state,
            remote_state
        )
        .as_bytes(),
    );
    hex::encode(h.finalize())
}

fn finish_publication(
    db: &Database,
    sub: &str,
    epoch: i64,
    op: &str,
    manifest: &CloudManifest,
    expected: &str,
    mode: Option<&str>,
) -> AppResult<()> {
    let changes = db.conn.lock().unwrap().total_changes();
    if workspace_signature(db, sub)? != expected
        || db.get_meta("active_sync_account_sub")?.as_deref() != Some(sub)
    {
        return Err(AppError::revision_mismatch(
            "Dữ liệu cục bộ đã thay đổi. Vui lòng đồng bộ lại.",
        ));
    }
    apply_manifest_to_local_db(
        db,
        sub,
        manifest,
        mode == Some("download_remote"),
        Some((epoch, op, changes, mode.is_some())),
    )?;
    Ok(())
}

pub(super) fn apply_manifest_to_local_db(
    db: &Database,
    account_sub: &str,
    manifest: &CloudManifest,
    replace_local: bool,
    checkpoint: Option<(i64, &str, u64, bool)>,
) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    if checkpoint.is_some_and(|(_, _, changes, _)| changes != conn.total_changes()) {
        return Err(AppError::revision_mismatch(
            "Có thay đổi mới trong lúc ghi thư viện.",
        ));
    }
    let tx = conn.transaction()?;

    let exclusion_key = format!("download_exclusions_{account_sub}");
    if replace_local {
        let ids = |sql: &str| -> AppResult<Vec<String>> {
            let mut stmt = tx.prepare(sql)?;
            let out = stmt
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(out)
        };
        let skills = ids("SELECT skill_uuid FROM skills")?
            .into_iter()
            .filter(|id| !manifest.skills.contains_key(id))
            .collect::<Vec<_>>();
        let groups = ids("SELECT group_uuid FROM groups WHERE is_system=0")?
            .into_iter()
            .filter(|id| !manifest.groups.contains_key(id))
            .collect::<Vec<_>>();
        let repos = ids("SELECT repo_id FROM catalog_repos")?
            .into_iter()
            .filter(|id| !manifest.catalog_repos.contains_key(id))
            .collect::<Vec<_>>();
        for id in &skills {
            tx.execute("UPDATE skills SET state='trash',deleted_at=?1,revision=revision+1
                        WHERE state='active' AND skill_uuid=?2", params![now,id])?;
        }
        for id in &groups {
            tx.execute(
                "UPDATE groups SET deleted_at=?1 WHERE group_uuid=?2",
                params![now, id],
            )?;
        }
        for id in &repos {
            tx.execute(
                "UPDATE catalog_repos SET deleted_at=?1,enabled=0 WHERE repo_id=?2",
                params![now, id],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO app_meta(key,value) VALUES(?1,?2)",
            params![
                exclusion_key,
                serde_json::to_string(&(skills, groups, repos))?
            ],
        )?;
    } else if let Some(raw) = tx
        .query_row(
            "SELECT value FROM app_meta WHERE key=?1",
            params![exclusion_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        let (mut s, mut g, mut r): (HashSet<String>, HashSet<String>, HashSet<String>) =
            serde_json::from_str(&raw)?;
        s.retain(|id| !manifest.skills.contains_key(id));
        g.retain(|id| !manifest.groups.contains_key(id));
        r.retain(|id| !manifest.catalog_repos.contains_key(id));
        tx.execute(
            "UPDATE app_meta SET value=?1 WHERE key=?2",
            params![serde_json::to_string(&(s, g, r))?, exclusion_key],
        )?;
    }
    for repo in manifest.catalog_repos.values() {
        crate::services::marketplace::restore_repo(&tx,&repo.repo_id,&repo.canonical_repo,repo.enabled,repo.deleted_at.as_deref(),false)?;
    }
    if replace_local {
        tx.execute("DELETE FROM skills_fts", [])?;
    }

    // Free names inside this transaction before swaps and tombstones.
    for id in manifest.groups.keys() {
        tx.execute(
            "UPDATE groups SET deleted_at=?1 WHERE group_uuid=?2 AND is_system=0",
            params![now, id],
        )?;
    }
    for g in manifest.groups.values() {
        if g.is_system {
            continue;
        }
        tx.execute(
            "INSERT INTO groups (group_uuid, name, normalized_name, sort_order, is_system, revision, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, 0, 1, ?5, ?6)
             ON CONFLICT(group_uuid) DO UPDATE SET
                name = excluded.name,
                normalized_name = excluded.normalized_name,
                sort_order = excluded.sort_order,
                updated_at = excluded.updated_at,
                deleted_at = excluded.deleted_at",
            params![
                g.group_uuid,
                g.name,
                normalize_key(&g.name),
                g.sort_order,
                now,
                g.deleted_at
            ],
        )?;
    }

    for sk in manifest.skills.values() {
        let (group_exists, old_source): (bool, Option<String>) = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM groups WHERE group_uuid=?1 AND deleted_at IS NULL),
                    (SELECT source_json FROM skills WHERE skill_uuid=?2)",
            params![sk.group_uuid, sk.skill_uuid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let safe_group = if group_exists { sk.group_uuid.as_str() } else { UNGROUPED_UUID };
        let src_json = sk.source.as_ref().map(serde_json::to_string).transpose()?;
        // Typed equality handles reordered JSON and fields with defaults.
        let source_changed = old_source.as_deref().map(serde_json::from_str::<SkillSource>)
            .transpose().map_or(true, |old| old != sk.source);
        tx.execute(
            "INSERT INTO skills (skill_uuid, display_name, description_override, group_uuid, slug, package_hash, source_json, revision, state, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?9, ?10)
             ON CONFLICT(skill_uuid) DO UPDATE SET
                revision = skills.revision + CASE WHEN
                    skills.display_name IS NOT excluded.display_name OR
                    skills.description_override IS NOT excluded.description_override OR
                    skills.group_uuid IS NOT excluded.group_uuid OR
                    skills.slug IS NOT excluded.slug OR
                    skills.package_hash IS NOT excluded.package_hash OR ?11 OR
                    skills.state IS NOT excluded.state OR
                    skills.deleted_at IS NOT excluded.deleted_at THEN 1 ELSE 0 END,
                display_name = excluded.display_name,
                description_override = excluded.description_override,
                group_uuid = excluded.group_uuid,
                slug = excluded.slug,
                package_hash = excluded.package_hash,
                source_json = excluded.source_json,
                state = excluded.state,
                updated_at = excluded.updated_at,
                deleted_at = excluded.deleted_at",
            params![
                sk.skill_uuid,
                sk.display_name,
                sk.description_override,
                safe_group,
                sk.slug,
                sk.package_hash,
                src_json,
                sk.state,
                sk.updated_at,
                sk.deleted_at,
                source_changed
            ],
        )?;

        tx.execute("DELETE FROM skills_fts WHERE skill_uuid = ?1", params![sk.skill_uuid])?;
        if sk.state == "active" {
            let (pkg_desc, pkg_md): (String, String) = tx
                .query_row(
                    "SELECT COALESCE(yaml_description, ''), COALESCE(skill_md_text, '') FROM packages WHERE package_hash = ?1",
                    params![sk.package_hash],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap_or_default();
            let eff_desc = sk.description_override.clone().unwrap_or(pkg_desc);
            tx.execute(
                "INSERT INTO skills_fts (skill_uuid, display_name, description, skill_md) VALUES (?1, ?2, ?3, ?4)",
                params![sk.skill_uuid, sk.display_name, eff_desc, pkg_md],
            )?;
            // Reconcile local installation integrity in DB without touching disk (Invariant #5)
            if let Some(ref ph) = sk.package_hash {
                if !ph.is_empty() {
                    tx.execute(
                        "UPDATE physical_installations
                         SET integrity = CASE
                               WHEN observed_hash = ?1 THEN 'same'
                               WHEN integrity = 'same' THEN 'old'
                               ELSE integrity
                             END
                         WHERE owner_skill_uuid = ?2 AND observed_hash IS NOT NULL",
                        params![ph, sk.skill_uuid],
                    )?;
                }
            }
        } else if sk.state == "purged" {
            // Detach purged owner into §22.3 orphan install while keeping files on disk untouched (Invariant #6)
            tx.execute(
                "UPDATE physical_installations
                 SET owner_snapshot_name = CASE WHEN owner_snapshot_name = '' THEN ?1 ELSE owner_snapshot_name END,
                     owner_skill_uuid = NULL
                 WHERE owner_skill_uuid = ?2",
                params![sk.display_name, sk.skill_uuid],
            )?;
        }
    }

    let local_device_uuid: String = tx
        .query_row(
            "SELECT value FROM app_meta WHERE key = 'local_device_uuid'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();

    for dp in manifest.device_profiles.values() {
        let is_cur = if !local_device_uuid.is_empty() && dp.device_uuid == local_device_uuid {
            1
        } else {
            0
        };
        tx.execute(
            "INSERT INTO sync_device_profiles (account_sub, device_uuid, display_name, is_current, records_json, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(account_sub, device_uuid) DO UPDATE SET
                display_name = excluded.display_name,
                is_current = excluded.is_current,
                records_json = excluded.records_json,
                updated_at = excluded.updated_at,
                deleted_at = excluded.deleted_at",
            params![
                account_sub,
                dp.device_uuid,
                dp.display_name,
                is_cur,
                serde_json::to_string(&dp.records)?,
                dp.updated_at,
                dp.deleted_at
            ],
        )?;
    }

    if let Some((epoch, op, _, first)) = checkpoint {
        if first {
            tx.execute("UPDATE sync_accounts SET workspace_binding_uuid=(SELECT value FROM app_meta WHERE key='workspace_uuid'),enabled=1,paused=0 WHERE account_sub=?1",params![account_sub])?;
            for (k, v) in [
                ("last_bound_sync_account_sub".to_string(), account_sub),
                ("workspace_switched_account".into(), "0"),
                (format!("drive_review_{account_sub}"), ""),
                (format!("local_review_{account_sub}"), ""),
            ] {
                tx.execute(
                    "INSERT OR REPLACE INTO app_meta(key,value) VALUES (?1,?2)",
                    params![k, v],
                )?;
            }
        }
        tx.execute("UPDATE sync_accounts SET dataset_epoch=?1,base_revision_id=?2,base_manifest_json=?3,last_sync_at=?4,dirty_pending=0 WHERE account_sub=?5",
            params![epoch,op,serde_json::to_string(manifest)?,now,account_sub])?;
        tx.execute(
            "DELETE FROM app_meta WHERE key IN ('sync_dirty_since',?1)",
            params![format!("publishing_{account_sub}")],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn valid_package(db: &Database, hash: &str) -> bool {
    matches!(db.cas().and_then(|cas|crate::core::cas::inspect_package_dir(&cas.package_dir(hash),false)),
        Ok(p) if p.package_hash==hash && p.parsed.is_some() && p.validation_error.is_none() && p.safety_reasons.is_empty())
}

async fn archive_verified(
    db: &Database,
    drive: &DriveClient,
    sub: &str,
    epoch: i64,
    files: &[DriveFileItem],
) -> AppResult<usize> {
    let hashes = {
        let conn = db.conn.lock().unwrap();
        let mut stmt=conn.prepare("SELECT DISTINCT package_hash FROM conflict_backups WHERE account_sub=?1 AND dataset_epoch=?2 AND entity_type IN ('skill','skill_metadata') AND package_hash IS NOT NULL")?;
        let rows = stmt
            .query_map(params![sub, epoch], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let mut missing = HashSet::new();
    for hash in hashes {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::validation("Hash bản sao không hợp lệ."));
        }
        if valid_package(db, &hash) {
            continue;
        }
        let path = db.cas()?.package_dir(&hash);
        use super::transfer::Repair;
        let local = super::transfer::repair_from_backup(db, &hash)?;
        if matches!(local, Repair::Restored) {
            continue;
        }
        let name = format!("pkg-{hash}.zip");
        if let Some(f) = files.iter().find(|f| f.name == name) {
            install_downloaded_package_zip(db, &hash, &drive.download_bytes(&f.id).await?)?;
        } else {
            if let Repair::Unverified(error) = local { return Err(error); }
            if path.try_exists()? {
                // An unreadable file is not evidence of loss.
                crate::core::cas::inspect_package_dir(&path, false)?;
            }
            let second = drive.list_appdata_files().await?;
            if second.iter().any(|f| f.name == name)
                || drive_snapshot(&second) != drive_snapshot(files)
            {
                return Err(AppError::revision_mismatch(
                    "Drive đã thay đổi. Hãy thử lại.",
                ));
            }
            missing.insert(hash);
        }
    }
    super::transfer::archive_conflicts(db, sub, epoch, &missing)?;
    if !missing.is_empty() {
        db.append_log(
            "sync_backup_missing",
            "Có bản sao cũ thiếu dữ liệu",
            &format!(
                "Đã giữ metadata của {} gói không tìm thấy trong kho, backup và Drive.",
                missing.len()
            ),
        )?;
    }
    Ok(missing.len())
}

fn commit_reset(db: &Database, sub: &str, new_epoch: i64) -> AppResult<()> {
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    if tx.execute("UPDATE sync_accounts SET dataset_epoch=?1,paused=1,enabled=0,
        base_revision_id=NULL,base_manifest_json=NULL WHERE account_sub=?2 AND dataset_epoch<=?1
        AND account_sub=(SELECT value FROM app_meta WHERE key='active_sync_account_sub')", params![new_epoch,sub])? != 1 {
        return Err(AppError::revision_mismatch("Phiên đặt lại Cloud đã thay đổi."));
    }
    tx.execute("UPDATE conflict_backups SET storage_scope='local',remote_file_id=NULL
                WHERE account_sub=?1 AND dataset_epoch<?2", params![sub,new_epoch])?;
    tx.commit()?;
    Ok(())
}

pub async fn sync_delete_cloud_data(
    db: &Database,
    ops: &OperationManager,
    store: Arc<dyn TokenStore>,
    drive_cfg: Option<DriveConfig>,
    oauth_cfg: Option<OAuthConfig>,
) -> AppResult<SyncAccountDto> {
    let _single_flight = ops
        .sync_lock
        .try_lock()
        .map_err(|_| AppError::validation("Đang đồng bộ. Vui lòng thử lại."))?;
    let result = delete_cloud_data_inner(db, ops, store, drive_cfg, oauth_cfg).await;
    let account = record_auth_error(db, result)?;
    if let Some(sub) = &account.account_sub {
        set_pending_conflict(db, sub, false)?;
    }
    sync_account_status(db).map(|mut updated| {
        updated.status = account.status;
        updated
    })
}

async fn delete_cloud_data_inner(
    db: &Database,
    ops: &OperationManager,
    store: Arc<dyn TokenStore>,
    drive_cfg: Option<DriveConfig>,
    oauth_cfg: Option<OAuthConfig>,
) -> AppResult<SyncAccountDto> {
    let sub = db
        .get_meta("active_sync_account_sub")?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("Chưa đăng nhập Google Drive."))?;

    let (dataset_uuid, old_epoch, device_uuid) = {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT dataset_uuid, dataset_epoch, device_uuid FROM sync_accounts WHERE account_sub = ?1",
            params![sub],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
        )?
    };
    let new_epoch = old_epoch + 1;

    let dcfg = drive_cfg.unwrap_or_else(DriveConfig::from_env);
    let ocfg = match oauth_cfg {
        Some(c) => c,
        None => OAuthConfig::from_env()?,
    };
    let drive = DriveClient::new(dcfg, ocfg, store, sub.clone())?;

    let key = format!("reset_pending_{sub}_{dataset_uuid}");
    let pending = db.get_meta(&key)?.filter(|v| !v.is_empty());
    let files = drive.list_appdata_files().await?;
    let retry = pending.is_some();
    let (marker, targets, review, missing): ResetRecord = if let Some(raw) = pending {
        serde_json::from_str(&raw)?
    } else {
        let mut targets = BTreeMap::new();
        for f in &files {
            if f.name.starts_with("reset-") && f.name.ends_with(".json") {
                let existing: CloudResetMarker =
                    serde_json::from_slice(&drive.download_bytes(&f.id).await?)?;
                if existing.new_epoch > old_epoch {
                    return Err(AppError::revision_mismatch(
                        "Đã có lần đặt lại mới hơn. Hãy đồng bộ lại.",
                    ));
                }
            } else if f.name.starts_with("rev-") && f.name.ends_with(".json") {
                let doc: CloudRevisionDoc =
                    serde_json::from_slice(&drive.download_bytes(&f.id).await?)?;
                if doc.dataset_epoch > old_epoch
                    || manifest_hash(&doc.manifest)? != doc.manifest_hash
                    || f.name != format!("rev-{}.json", doc.op_uuid)
                {
                    return Err(AppError::validation(
                        "Không xác minh được phiên bản cần xóa.",
                    ));
                }
            } else if !f
                .name
                .strip_prefix("pkg-")
                .and_then(|v| v.strip_suffix(".zip"))
                .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                continue;
            }
            targets.insert(f.id.clone(), f.name.clone());
        }
        let missing = archive_verified(db, &drive, &sub, old_epoch, &files).await?;
        let marker = CloudResetMarker {
            schema_version: 1,
            dataset_uuid: dataset_uuid.clone(),
            new_epoch,
            reset_at: Utc::now().to_rfc3339(),
            device_uuid: device_uuid.clone(),
        };
        (marker, targets, drive_snapshot(&files), missing)
    };
    if marker.dataset_uuid != dataset_uuid || marker.schema_version != 1 || marker.new_epoch < old_epoch
        || marker.new_epoch > new_epoch
        || marker.device_uuid != device_uuid
    {
        return Err(AppError::revision_mismatch(
            "Phiên đặt lại Cloud không còn hợp lệ.",
        ));
    }
    let new_epoch = marker.new_epoch;
    let reset_name = format!("reset-{new_epoch}.json");
    let current = drive.list_appdata_files().await?;
    let found = match check_reset(&drive, &current, &marker).await? {
        ResetState::Verified => true,
        ResetState::Absent => false,
        ResetState::Superseded(_) => {
            // Leave pending intact for sync to archive and adopt the newer epoch.
            return Err(AppError::revision_mismatch("Thiết bị khác đã đặt lại Drive. Hãy đồng bộ lại."));
        }
    };
    let _publication = ops.publishing.lock().await;
    if !found {
        if retry {
            clear_reset(db, &key, &sub, Some(&marker))?;
            return Err(AppError::validation("Lần đặt lại trước đã bị từ chối. Chưa xóa dữ liệu Cloud."));
        }
        if old_epoch >= new_epoch || drive_snapshot(&current) != review {
            return Err(AppError::revision_mismatch("Drive đã thay đổi. Hãy kiểm tra lại trước khi xóa."));
        }
        let bytes = serde_json::to_vec(&marker)?;
        let intent_key = format!("{key}_intent");
        let record = serde_json::to_string(&(&marker, &targets, &review, missing))?;
        {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            let intent = tx.query_row(
                "SELECT paused,enabled,auto_sync FROM sync_accounts WHERE account_sub=?1", [&sub],
                |r| Ok(ResetIntent { paused:r.get(0)?, enabled:r.get(1)?, auto_sync:r.get(2)?, rejected:false }))?;
            tx.execute("INSERT OR REPLACE INTO app_meta(key,value) VALUES(?1,?2),(?3,?4)",
                params![key,record,
                        intent_key,serde_json::to_string(&intent)?])?;
            tx.execute("UPDATE sync_accounts SET paused=1 WHERE account_sub=?1", [&sub])?;
            tx.commit()?;
        }
        let mut definitely_not_created = false;
        let id = match drive.upload_tracked(&reset_name, "application/json", bytes.clone(), &mut definitely_not_created).await {
            Ok(id) => id,
            Err(e) => {
                if definitely_not_created {
                    // Preserve any settings changed while the request was in flight.
                    db.conn.lock().unwrap().execute(
                        "UPDATE app_meta SET value=json_set(value,'$.rejected',json('true'))
                         WHERE key=?1 AND (SELECT value FROM app_meta WHERE key=?2)=?3",
                        params![intent_key, key, record],
                    )?;
                    if let Ok(after) = drive.list_appdata_files().await {
                        if matches!(check_reset(&drive, &after, &marker).await, Ok(ResetState::Absent)) {
                            clear_reset(db, &key, &sub, Some(&marker))?;
                        }
                    }
                }
                return Err(e);
            }
        };
        if drive.download_bytes(&id).await? != bytes {
            return Err(AppError::validation("Không xác minh được dấu đặt lại."));
        }
    }
    commit_reset(db, &sub, new_epoch)?;
    drop(_publication);
    // Never broaden the reviewed ID set on retry. A new branch may share old blobs.
    let live = drive.list_appdata_files().await?;
    if !matches!(check_reset(&drive, &live, &marker).await?, ResetState::Verified) {
        return Err(AppError::validation("Thiếu dấu đặt lại trên Drive."));
    }
    let mut protected = HashSet::new();
    for f in live.iter().filter(|f| !targets.contains_key(&f.id)) {
        if f.name.starts_with("rev-") {
            let rev: CloudRevisionDoc =
                serde_json::from_slice(&drive.download_bytes(&f.id).await?)?;
            for sk in rev.manifest.skills.values() {
                if let Some(h) = &sk.package_hash {
                    protected.insert(format!("pkg-{h}.zip"));
                }
            }
        } else if f.name.starts_with("reset-") && f.name != reset_name {
            return Err(AppError::revision_mismatch("Đã có lần đặt lại mới hơn."));
        }
    }
    let eligible =
        |f: &DriveFileItem| targets.get(&f.id) == Some(&f.name) && !protected.contains(&f.name);
    for f in live
        .iter()
        .filter(|f| eligible(f) && !f.name.starts_with("pkg-"))
    {
        drive.delete_file(&f.id).await?;
    }
    let remaining = drive.list_appdata_files().await?;
    if !matches!(check_reset(&drive, &remaining, &marker).await?, ResetState::Verified)
        || remaining.iter().any(|f| {
            (f.name.starts_with("rev-") || f.name.starts_with("reset-"))
                && !live
                    .iter()
                    .any(|prior| prior.id == f.id && prior.name == f.name)
        })
    {
        return Err(AppError::revision_mismatch(
            "Nhánh Drive đã đổi. Đã dừng trước khi dọn gói.",
        ));
    }
    for f in remaining
        .iter()
        .filter(|f| eligible(f) && f.name.starts_with("pkg-"))
    {
        drive.delete_file(&f.id).await?;
    }
    let after = drive.list_appdata_files().await?;
    if after.iter().any(eligible) || !matches!(check_reset(&drive, &after, &marker).await?, ResetState::Verified) {
        return Err(AppError::validation(
            "Đã tạm dừng. Chưa xác minh xong việc dọn dữ liệu Drive.",
        ));
    }
    clear_reset(db, &key, &sub, None)?;
    db.append_log(
        "sync_delete_cloud",
        "Đã xóa dữ liệu trên Google Drive",
        &format!("Đã ghi dấu reset epoch {} trước khi dọn gói đám mây; bản sao lưu xung đột cục bộ vẫn được giữ nguyên.", new_epoch),
    )?;

    let mut account = sync_account_status(db)?;
    if missing > 0 {
        account.status=format!("Đã đặt lại Cloud. Đã giữ thông tin của {missing} gói cũ bị thiếu, chưa thể phục hồi nội dung.");
    }
    Ok(account)
}

pub fn sync_list_conflict_backups(db: &Database) -> AppResult<Vec<ConflictBackupDto>> {
    let rows = backup_rows(&db.conn.lock().unwrap())?;
    Ok(available_backups(db, rows))
}

fn available_backups(
    db: &Database,
    rows: Vec<(ConflictBackupDto, String)>,
) -> Vec<ConflictBackupDto> {
    let mut known = HashMap::new();
    rows.into_iter()
        .filter_map(|(mut b, h)| {
            b.available_offline = *known
                .entry(h.clone())
                .or_insert_with(|| valid_package(db, &h));
            (b.available_offline || b.storage_scope != "local").then_some(b)
        })
        .collect()
}

fn backup_rows(conn: &rusqlite::Connection) -> AppResult<Vec<(ConflictBackupDto, String)>> {
    let mut stmt = conn.prepare(
        "SELECT backup_id, conflict_id, entity_uuid, display_name, storage_scope, context, created_at, package_hash
         FROM conflict_backups WHERE package_hash IS NOT NULL AND account_sub = (SELECT value FROM app_meta WHERE key='active_sync_account_sub') AND dataset_epoch=(SELECT dataset_epoch FROM sync_accounts WHERE account_sub=conflict_backups.account_sub) ORDER BY created_at DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                ConflictBackupDto {
                    backup_id: r.get(0)?,
                    conflict_id: r.get(1)?,
                    entity_uuid: r.get(2)?,
                    display_name: r.get(3)?,
                    storage_scope: r.get(4)?,
                    context: r.get(5)?,
                    created_at: r.get(6)?,
                    available_offline: false,
                },
                r.get(7)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn sync_restore_conflict_backup(db: &Database, backup_id: &str) -> AppResult<String> {
    let conn = db.conn.lock().unwrap();
    let row: Option<(String, Option<String>, String)> = conn
        .query_row(
            "SELECT display_name, package_hash, metadata_snapshot_json FROM conflict_backups WHERE backup_id = ?1 AND account_sub = (SELECT value FROM app_meta WHERE key='active_sync_account_sub') AND dataset_epoch=(SELECT dataset_epoch FROM sync_accounts WHERE account_sub=conflict_backups.account_sub)",
            params![backup_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((dname, phash, snap_json)) = row else {
        return Err(AppError::not_found("Không tìm thấy bản sao lưu xung đột."));
    };
    let snap: serde_json::Value = serde_json::from_str(&snap_json)?;
    let hash = phash.as_deref().filter(|h|h.len()==64 && h.bytes().all(|b|b.is_ascii_hexdigit())).ok_or_else(||AppError::validation("Bản sao không có gói hợp lệ."))?;
    let inspected = crate::core::cas::inspect_package_dir(&db.cas()?.package_dir(hash),false)?;
    if inspected.package_hash != hash { return Err(AppError::validation("Gói sao lưu sai mã băm.")); }
    let slug = inspected.parsed.ok_or_else(||AppError::validation("Không đọc được gói sao lưu."))?.name;
    let desc = snap["description_override"].as_str();
    let src = snap.get("source").filter(|v|!v.is_null()).map(|v|v.to_string());
    let group = snap["group_uuid"].as_str().unwrap_or(UNGROUPED_UUID);
    let new_uuid = uuid::Uuid::new_v4().to_string();
    let restored_name = format!("{} (khôi phục)", dname);
    let now = Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO skills (skill_uuid, display_name, group_uuid, slug, package_hash, revision, state, created_at, updated_at)
         VALUES (?1, ?2, COALESCE((SELECT group_uuid FROM groups WHERE group_uuid=?3 AND deleted_at IS NULL),?7), ?4, ?5, 1, 'active', ?6, ?6)",
        params![new_uuid, restored_name, group, slug, phash, now,UNGROUPED_UUID],
    )?;
    conn.execute("UPDATE skills SET description_override=?1,source_json=?2 WHERE skill_uuid=?3",params![desc,src,new_uuid])?;
    let (pkg_desc, pkg_md): (String, String) = conn
        .query_row(
            "SELECT COALESCE(yaml_description, ''), COALESCE(skill_md_text, '') FROM packages WHERE package_hash = ?1",
            params![phash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_default();
    Database::upsert_skill_fts(&conn, &new_uuid, &restored_name, desc.unwrap_or(&pkg_desc), &pkg_md, true)?;
    Ok(new_uuid)
}

pub fn sync_delete_conflict_backup(db: &Database, backup_id: &str) -> AppResult<()> {
    let conn = db.conn.lock().unwrap();
    let changed = conn.execute(
        "DELETE FROM conflict_backups WHERE backup_id = ?1 AND account_sub = (SELECT value FROM app_meta WHERE key='active_sync_account_sub') AND dataset_epoch=(SELECT dataset_epoch FROM sync_accounts WHERE account_sub=conflict_backups.account_sub)",
        params![backup_id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy bản sao lưu xung đột để xóa."));
    }
    Ok(())
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    fn empty() -> CloudManifest {
        CloudManifest {
            groups: BTreeMap::new(),
            skills: BTreeMap::new(),
            catalog_repos: BTreeMap::new(),
            device_profiles: BTreeMap::new(),
        }
    }

    #[test]
    fn group_collision_swap_and_download_exclusions() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(tmp.path()).unwrap();
        let mut m = empty();
        for id in ["b", "a"] {
            m.groups.insert(
                id.into(),
                SyncGroupEntry {
                    group_uuid: id.into(),
                    name: "Á".repeat(80),
                    sort_order: 1,
                    is_system: false,
                    deleted_at: None,
                },
            );
        }
        normalize_groups(&mut m).unwrap();
        assert_eq!(m.groups["a"].name, "Á".repeat(80));
        assert_eq!(m.groups["b"].name.chars().count(), 80);
        assert_ne!(m.groups["a"].name, m.groups["b"].name);
        let before = manifest_hash(&m).unwrap();
        normalize_groups(&mut m).unwrap();
        assert_eq!(before, manifest_hash(&m).unwrap());
        apply_manifest_to_local_db(&db, "qa", &m, false, None).unwrap();
        let first = m.groups["a"].name.clone();
        m.groups.get_mut("a").unwrap().name = m.groups["b"].name.clone();
        m.groups.get_mut("b").unwrap().name = first;
        apply_manifest_to_local_db(&db, "qa", &m, false, None).unwrap();
        apply_manifest_to_local_db(&db, "qa", &empty(), true, None).unwrap();
        let next = build_local_manifest(&db, "qa").unwrap();
        assert!(!next.groups.contains_key("a") && !next.groups.contains_key("b"));
    }

    #[test]
    fn common_revision_across_unequal_depths() {
        let make = |id: &str, parent: &str| CloudRevisionDoc {
            schema_version: 1,
            dataset_uuid: "qa".into(),
            dataset_epoch: 1,
            op_uuid: id.into(),
            device_uuid: String::new(),
            parents: if parent.is_empty() {
                vec![]
            } else {
                vec![parent.into()]
            },
            created_at: String::new(),
            manifest_hash: String::new(),
            manifest: empty(),
        };
        let revs = vec![
            make("a", ""),
            make("b", "a"),
            make("c", "b"),
            make("d", "c"),
            make("e", "b"),
        ];
        assert_eq!(common_revision(&revs, &revs[3..]).unwrap().op_uuid, "b");
        assert!(validate_graph(&revs).is_ok());
        assert!(validate_graph(&[make("bad", "absent")]).is_err());
        assert!(validate_graph(&[make("a", "b"), make("b", "a")]).is_err());
        let mut three = revs.clone();
        three.push(make("f", "a"));
        assert_eq!(common_revision(&three, &three[3..]).unwrap().op_uuid, "a");
    }

    #[test]
    fn rejected_cloud_archive_leaves_no_staging() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(tmp.path()).unwrap();
        assert!(install_downloaded_package_zip(&db, &"a".repeat(64), b"not a zip").is_err());
        assert_eq!(fs::read_dir(tmp.path().join("staging")).unwrap().count(), 0);
    }

    #[test]
    fn merge_distinct_fields_and_restore_losing_group() {
        let mut base = empty();
        base.groups.insert(
            "id".into(),
            SyncGroupEntry {
                group_uuid: "id".into(),
                name: "Base".into(),
                sort_order: 1,
                is_system: false,
                deleted_at: None,
            },
        );
        let mut left = base.clone();
        left.groups.get_mut("id").unwrap().sort_order = 5;
        let mut right = base.clone();
        right.groups.get_mut("id").unwrap().name = "Other".into();
        let mut lost = vec![];
        merge_catalog(&mut left, &right, Some(&base), &mut lost).unwrap();
        assert!(lost.is_empty());
        assert_eq!(left.groups["id"].sort_order, 5);
        assert_eq!(left.groups["id"].name, "Other");
        right.groups.get_mut("id").unwrap().name = "Archive".into();
        merge_catalog(&mut left, &right, Some(&base), &mut lost).unwrap();
        assert_eq!(lost.len(), 1);
        let temp = tempfile::tempdir().unwrap();
        let db = Database::open(&temp.path().join("src")).unwrap();
        archive_metadata(&db, lost[0].0, &lost[0].2).unwrap();
        let path: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT file_path FROM local_backups WHERE kind='conflict-metadata'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let restored = Database::open(&temp.path().join("dst")).unwrap();
        super::super::transfer::restore_local_backup(&restored, &path, "merge").unwrap();
        assert_eq!(
            build_local_manifest(&restored, "qa").unwrap().groups["id"].name,
            "Archive"
        );
    }

    #[test]
    fn compare_assets_and_unicode_limits() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(&tmp.path().join("db")).unwrap();
        let dir = tmp.path().join("alpha");
        fs::create_dir_all(&dir).unwrap();
        let body = format!(
            "---\nname: alpha\ndescription: example\n---\n{}TAIL",
            "line\n".repeat(1010)
        );
        fs::write(dir.join("SKILL.md"), body).unwrap();
        let version = |text: &str| {
            fs::write(dir.join("guide.txt"), text).unwrap();
            let hash = db.cas().unwrap().store_package(&dir, false).unwrap().package_hash;
            SyncSkillEntry {
                skill_uuid: "id".into(),
                display_name: "Alpha".into(),
                description_override: None,
                group_uuid: UNGROUPED_UUID.into(),
                slug: "alpha".into(),
                package_hash: Some(hash),
                source: None,
                state: "active".into(),
                updated_at: String::new(),
                deleted_at: None,
            }
        };
        let first = version("old");
        let second = version("new");
        let (a, b) = compare_pair(&db, &empty().groups, &first, &second).unwrap();
        assert!(a.iter().zip(&b).any(|(x, y)| x.contains("guide.txt") && x != y));
        fs::write(dir.join("tệp-old.txt"), "old").unwrap();
        let left = version("old");
        fs::remove_file(dir.join("tệp-old.txt")).unwrap();
        fs::write(dir.join("tệp-new.txt"), "new").unwrap();
        let right = version("new");
        let (a, b) = compare_pair(&db, &empty().groups, &left, &right).unwrap();
        assert!(a.iter().zip(&b).any(|(x, y)| x.contains("guide.txt") && x != y));
        assert!(b.iter().any(|x| x.contains("Đã thêm · tệp-new.txt")));
        assert!(b.iter().any(|x| x.contains("Đã xóa · tệp-old.txt")));
        assert!(a.last().unwrap().contains("15 dòng"));
        for n in [999, 1000] {
            let mut lines = vec![];
            append_markdown(&mut lines, &"x\n".repeat(n));
            assert_eq!(lines.len(), n + 1);
        }
        assert_eq!(preview_line(&"ế".repeat(512)), "ế".repeat(512));
        assert!(preview_line(&"ế".repeat(513)).contains("đã rút gọn"));
        let mut deleted = left.clone();
        deleted.package_hash = None;
        deleted.state = "purged".into();
        assert_eq!(
            compare_pair(&db, &empty().groups, &deleted, &right).unwrap().0[1],
            "Đã xóa"
        );
    }

    #[test]
    fn revision_tracks_effective_fields_once_and_exclusions_only_once() {
        let root = tempfile::tempdir().unwrap();
        let db = Database::open(root.path()).unwrap();
        let mut m = empty();
        let dir = root.path().join("example");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            "---\nname: example\ndescription: demo\n---\nbody",
        )
        .unwrap();
        let pkg = db.cas().unwrap().store_package(&dir, false).unwrap();
        store_package_metadata_tx(&db.conn.lock().unwrap(), &pkg).unwrap();
        m.skills.insert(
            "id".into(),
            SyncSkillEntry {
                skill_uuid: "id".into(),
                display_name: "Demo".into(),
                description_override: None,
                group_uuid: UNGROUPED_UUID.into(),
                slug: "example".into(),
                package_hash: Some(pkg.package_hash),
                source: None,
                state: "active".into(),
                updated_at: "start".into(),
                deleted_at: None,
            },
        );
        let apply = |m: &CloudManifest, replace: bool| {
            apply_manifest_to_local_db(&db, "qa", m, replace, None).unwrap();
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT revision FROM skills WHERE skill_uuid='id'", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap()
        };
        assert_eq!(apply(&m, false), 1);
        m.skills.get_mut("id").unwrap().updated_at = "later".into();
        assert_eq!(apply(&m, true), 1);
        let item = m.skills.get_mut("id").unwrap();
        item.display_name = "Next".into();
        item.description_override = Some("description".into());
        assert_eq!(apply(&m, false), 2);
        m.skills.get_mut("id").unwrap().description_override = None;
        assert_eq!(apply(&m, false), 3);
        assert_eq!(apply(&empty(), true), 4);
        assert_eq!(apply(&empty(), true), 4);
        assert_eq!(apply(&m, true), 5);
        m.groups.insert(
            "group".into(),
            SyncGroupEntry {
                group_uuid: "group".into(),
                name: "Group".into(),
                sort_order: 1,
                is_system: false,
                deleted_at: None,
            },
        );
        m.skills.get_mut("id").unwrap().group_uuid = "group".into();
        assert_eq!(apply(&m, false), 6);
        m.groups.get_mut("group").unwrap().deleted_at = Some("removed".into());
        assert_eq!(apply(&m, false), 7);
        assert_eq!(apply(&m, false), 7);
        assert_eq!(
            build_local_manifest(&db, "qa").unwrap().skills["id"].group_uuid,
            UNGROUPED_UUID
        );
    }

    fn qa_skill() -> SyncSkillEntry {
        SyncSkillEntry {
            skill_uuid: "id".into(),
            display_name: "QA".into(),
            description_override: None,
            group_uuid: UNGROUPED_UUID.into(),
            slug: "qa".into(),
            package_hash: Some("a".repeat(64)),
            source: None,
            state: "active".into(),
            updated_at: String::new(),
            deleted_at: None,
        }
    }

    #[test]
    fn source_merge_distinguishes_absence_from_removal() {
        let blank = qa_skill();
        let mut original = blank.clone();
        original.source = Some(serde_json::from_value(serde_json::json!({
            "provider":"GitHub", "repo":"qa/base", "path":"skills/demo", "rev":"main",
            "commit_sha":"c".repeat(40), "package_hash":"b".repeat(64),
            "upstream_base_hash":"b".repeat(64), "key":"qa/base/demo"
        })).unwrap());
        let mut local = blank.clone();
        assert!(!merge_package_source(&mut local, &original, None));
        assert_eq!(local.source, original.source);
        assert!(!merge_package_source(&mut local, &blank, None));
        assert_eq!(local.source, original.source);
        assert!(!merge_package_source(&mut local, &blank, Some(&original)));
        assert!(local.source.is_none());
        assert!(!merge_package_source(&mut local, &original, Some(&original)));
        assert!(local.source.is_none());
        let mut edited = original.clone();
        edited.source.as_mut().unwrap().rev = "other".into();
        assert!(merge_package_source(&mut local, &edited, Some(&original)));
        assert!(local.source.is_none());
        let mut old_package = original.clone();
        old_package.package_hash = Some("b".repeat(64));
        assert!(!merge_package_source(&mut local, &original, Some(&old_package)));
        assert_eq!(local.source, original.source);
    }

    #[test]
    fn stable_copy_and_delete_choice() {
        let mut l = qa_skill();
        let mut r = l.clone();
        r.package_hash = Some("b".repeat(64));
        let mut metadata = l.clone();
        metadata.display_name = "Changed".into();
        let mut local = l.clone();
        local.description_override = Some("Description".into());
        assert!(!merge_skill_fields(&mut local, &metadata, Some(&l)));
        assert_eq!(local.display_name, "Changed");
        assert_eq!(local.description_override.as_deref(), Some("Description"));
        metadata.display_name = "Other".into();
        assert!(merge_skill_fields(&mut local, &metadata, Some(&l)));
        assert_eq!(local.display_name, "Changed");
        let mut skills = BTreeMap::from([(l.skill_uuid.clone(), l.clone())]);
        let review = ReviewedChoice {
            conflict_id: "test".into(),
            signature: "sig".into(),
            choice: "keep_both".into(),
        };
        for _ in 0..2 {
            assert!(choose_version(&mut skills, &l, &r, &review)
                .unwrap()
                .is_none());
        }
        assert_eq!(skills.len(), 2);
        l.state = "trash".into();
        assert!(choose_version(&mut skills, &l, &r, &review)
            .unwrap()
            .is_some());
        assert_eq!(skills["id"], r);
        assert_eq!(skills.len(), 2);
    }

    #[test]
    fn verified_local_repair_and_missing_legacy_backup() {
        let temp = tempfile::tempdir().unwrap();
        let db = Database::open(&temp.path().join("src")).unwrap();
        let dir = temp.path().join("test");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            "---\nname: test\ndescription: Test content\n---\nBody",
        )
        .unwrap();
        let pkg = db.cas().unwrap().store_package(&dir, false).unwrap();
        let hash = pkg.package_hash;
        let lost = "f".repeat(64);
        for (id, h) in [("one", &hash), ("two", &hash), ("missing", &lost)] {
            save_conflict_backup_dedup(
                &db,
                "sub",
                1,
                id,
                "skill",
                id,
                id,
                Some(h),
                &serde_json::json!({}),
                "legacy",
                "remote",
                "local",
                None,
            )
            .unwrap();
        }
        super::super::transfer::archive_conflicts(&db, "sub", 1, &HashSet::from([lost.clone()]))
            .unwrap();
        fs::rename(
            db.cas().unwrap().package_dir(&hash),
            temp.path().join("missing"),
        )
        .unwrap();
        use super::super::transfer::{repair_from_backup, Repair};
        let bad = temp.path().join("newest.zip");
        fs::write(&bad, b"broken").unwrap();
        db.conn.lock().unwrap().execute(
            "INSERT INTO local_backups(backup_id,kind,file_path,manifest_hash,created_at)
             VALUES('bad','manual',?1,'bad','2099-01-01')", params![bad.to_string_lossy()],
        ).unwrap();
        assert!(matches!(repair_from_backup(&db, &hash).unwrap(), Repair::Restored));
        assert!(valid_package(&db, &hash));
        assert!(matches!(repair_from_backup(&db, &lost).unwrap(), Repair::Unverified(_)));
        fs::rename(bad, temp.path().join("aside")).unwrap();
        assert!(matches!(repair_from_backup(&db, &lost).unwrap(), Repair::Missing));
        assert_eq!(
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM conflict_backups", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
}

#[cfg(test)]
mod ag_pending_tests {
    use super::*;
    #[tokio::test]
    async fn conflict_scope_reopen_and_auth_failure() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("lib");
        let db = Database::open(&root).unwrap();
        let ws = db.get_meta("workspace_uuid").unwrap().unwrap();
        db.set_meta("active_sync_account_sub", "qa").unwrap();
        db.conn.lock().unwrap().execute(
            "INSERT INTO sync_accounts(account_sub,email,display_name,dataset_uuid,workspace_binding_uuid,enabled,device_uuid,device_name)
             VALUES ('qa','qa','qa','dataset',?1,1,'dev','QA')",[&ws]).unwrap();
        set_pending_conflict(&db, "qa", true).unwrap();
        assert!(sync_account_status(&db).unwrap().pending_conflict);
        drop(db);
        let db = Database::open(&root).unwrap();
        assert!(sync_account_status(&db).unwrap().pending_conflict);
        db.set_meta("workspace_uuid", "other").unwrap();
        assert!(!sync_account_status(&db).unwrap().pending_conflict);
        db.set_meta("workspace_uuid", &ws).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute("UPDATE sync_accounts SET dataset_epoch=2", [])
            .unwrap();
        assert!(!sync_account_status(&db).unwrap().pending_conflict);
        set_pending_conflict(&db, "qa", true).unwrap();
        let err = AppError::conflict("GOOGLE_REAUTH", "QA", "QA", None);
        let _: AppResult<()> = record_auth_error(
            &db,
            Err(AppError::conflict("GOOGLE_REAUTH", "QA", "QA", None)),
        );
        assert_eq!(sync_account_status(&db).unwrap().status, "Cần kết nối lại");
        db.conn.lock().unwrap().execute_batch("CREATE TEMP TRIGGER ag_auth_fail BEFORE INSERT ON app_meta BEGIN SELECT RAISE(ABORT,'qa'); END;").unwrap();
        let result: AppResult<()> = record_auth_error(&db, Err(err));
        assert_eq!(result.unwrap_err().code, "GOOGLE_REAUTH");
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER ag_auth_fail")
            .unwrap();
        set_pending_conflict(&db, "qa", false).unwrap();
        assert!(!sync_account_status(&db).unwrap().pending_conflict);
        db.set_meta("reauth_qa", "0").unwrap();
        for code in ["OAUTH_REFRESH_ERROR", "NETWORK_ERROR", "RATE_LIMITED"] {
            let result: AppResult<()> =
                record_auth_error(&db, Err(AppError::conflict(code, "QA", "QA", None)));
            assert_eq!(result.unwrap_err().code, code);
            assert_eq!(db.get_meta("reauth_qa").unwrap().as_deref(), Some("0"));
        }
        set_pending_conflict(&db, "qa", true).unwrap();
        let store: Arc<dyn TokenStore> =
            Arc::new(super::super::token_store::InMemoryTokenStore::new());
        super::super::oauth::oauth_sign_out(&db, &OperationManager::new(), &store, None, |_| {})
            .await
            .unwrap();
        assert!(db
            .get_meta(&conflict_state_key("qa", &ws))
            .unwrap()
            .is_none());
    }
}

