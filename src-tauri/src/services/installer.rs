use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::core::cas::inspect_package_dir;
use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::fs_atomic::{
    atomic_publish_no_replace, atomic_swap_directories, canonicalize_best_effort,
    check_disk_headroom, copy_dir_safe, expand_user_path, physical_key_for,
};
use crate::core::models::{
    InstallPlanDto, OperationRowResult, OperationSummaryDto, PlanRowDto, MAX_BATCH_SKILLS,
    MAX_BATCH_TARGETS, MAX_PACKAGE_BYTES, MAX_PACKAGE_DEPTH, MAX_PACKAGE_FILES,
};
use crate::core::ops::{CancelHandle, OperationManager};
use crate::services::agents::{project_subdir_for_adapter};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallTargetSpec {
    pub agent_uuid: String,
    pub scope: String, // Global | Project
    #[serde(default)]
    pub project_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPlanRequest {
    pub skill_uuids: Vec<String>,
    pub targets: Vec<InstallTargetSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallApplyRequest {
    pub skill_uuids: Vec<String>,
    pub targets: Vec<InstallTargetSpec>,
    #[serde(default)]
    pub plan_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateConflictTargetInput {
    pub physical_key: String,
    pub skill_uuid: String,
    #[serde(default)]
    pub confirm_unmanaged_overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateConflictApplyRequest {
    pub targets: Vec<UpdateConflictTargetInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallTargetInput {
    pub physical_key: String,
    #[serde(default)]
    pub confirm_unmanaged: bool,
}

struct ResolvedSkill {
    skill_uuid: String,
    display_name: String,
    slug: String,
    package_hash: String,
    byte_size: u64,
}

struct ResolvedAgent {
    agent_uuid: String,
    adapter_key: String,
    display_name: String,
    global_root: String,
    caps_json: String,
}

fn load_skills_for_install(db: &Database, uuids: &[String]) -> AppResult<Vec<ResolvedSkill>> {
    if uuids.is_empty() {
        return Err(AppError::validation("Vui lòng chọn ít nhất một skill để cài đặt."));
    }
    if uuids.len() > MAX_BATCH_SKILLS {
        return Err(AppError::validation(format!(
            "Vượt quá giới hạn tối đa {} skill trong một lô cài đặt.",
            MAX_BATCH_SKILLS
        )));
    }

    let conn = db.conn.lock().unwrap();
    let mut out = Vec::with_capacity(uuids.len());
    let mut seen = HashSet::new();
    for uid in uuids {
        if !seen.insert(uid.clone()) {
            continue;
        }
        let row: Option<(String, String, String, String, u64)> = conn
            .query_row(
                "SELECT s.skill_uuid, s.display_name, s.slug, COALESCE(s.package_hash, ''), COALESCE(p.total_bytes, 0)
                 FROM skills s
                 LEFT JOIN packages p ON p.package_hash = s.package_hash
                 WHERE s.skill_uuid = ?1 AND s.state = 'active'",
                params![uid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)? as u64)),
            )
            .optional()?;
        let (suuid, dname, slug, phash, bsize) =
            row.ok_or_else(|| AppError::not_found(&format!("Skill {} không còn hoạt động trong Thư viện.", uid)))?;
        if phash.is_empty() {
            return Err(AppError::validation(format!(
                "Skill '{}' chưa có gói nội dung hợp lệ trong kho CAS.",
                dname
            )));
        }
        out.push(ResolvedSkill {
            skill_uuid: suuid,
            display_name: dname,
            slug,
            package_hash: phash,
            byte_size: bsize,
        });
    }
    Ok(out)
}

fn load_agent_by_id_or_key(db: &Database, id_or_key: &str) -> AppResult<ResolvedAgent> {
    let conn = db.conn.lock().unwrap();
    let row: Option<(String, String, String, String, String)> = conn
        .query_row(
            "SELECT agent_uuid, adapter_key, display_name, global_root, capabilities_json
             FROM agents WHERE agent_uuid = ?1 OR adapter_key = ?1 OR display_name = ?1",
            params![id_or_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let (agent_uuid, adapter_key, display_name, global_root, caps_json) =
        row.ok_or_else(|| AppError::not_found(&format!("Không tìm thấy AI Agent '{}'.", id_or_key)))?;
    Ok(ResolvedAgent {
        agent_uuid,
        adapter_key,
        display_name,
        global_root,
        caps_json,
    })
}

fn resolve_target_root(agent: &ResolvedAgent, target: &InstallTargetSpec) -> AppResult<(PathBuf, String)> {
    if target.scope == "Project" {
        let raw_proj = target
            .project_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::validation_field(
                    "project_path",
                    "Vui lòng chọn thư mục Project cho phạm vi Project.",
                )
            })?;
        let supports = serde_json::from_str::<serde_json::Value>(&agent.caps_json)
            .ok()
            .and_then(|v| v.get("supports_project").and_then(|b| b.as_bool()))
            .unwrap_or(false);
        let sub = project_subdir_for_adapter(&agent.adapter_key, &agent.caps_json).ok_or_else(|| {
            AppError::validation(format!(
                "AI Agent '{}' chưa hỗ trợ cài đặt phạm vi Project.",
                agent.display_name
            ))
        })?;
        if !supports {
            return Err(AppError::validation(format!(
                "AI Agent '{}' chỉ hỗ trợ phạm vi Global (chưa xác nhận thư mục Project).",
                agent.display_name
            )));
        }
        let proj_canon = canonicalize_best_effort(&expand_user_path(raw_proj)?);
        Ok((
            crate::services::agents::project_root(&proj_canon, &sub)?,
            proj_canon.to_string_lossy().to_string(),
        ))
    } else {
        let root = canonicalize_best_effort(&expand_user_path(&agent.global_root)?);
        Ok((root, String::new()))
    }
}

/// Shared live-preflight planner for Library Install, Batch Install, and Cloud Restore (§16.3, §22.2, GAP-03, AC105-AC106).
/// ALWAYS inspects live disk right before planning; NEVER trusts scan cache!
pub fn install_plan(db: &Database, request: &InstallPlanRequest) -> AppResult<InstallPlanDto> {
    if request.skill_uuids.is_empty() {
        return Err(AppError::validation("Vui lòng chọn ít nhất một skill để cài đặt."));
    }
    if request.targets.is_empty() {
        return Err(AppError::validation("Vui lòng chọn ít nhất một AI Agent đích."));
    }
    if request.skill_uuids.len().saturating_mul(request.targets.len()) > MAX_BATCH_TARGETS {
        return Err(AppError::validation(format!(
            "Vượt quá giới hạn tối đa {} mục đích trong một lô cài đặt.",
            MAX_BATCH_TARGETS
        )));
    }
    let mut pairs = Vec::with_capacity(request.skill_uuids.len() * request.targets.len());
    for suuid in &request.skill_uuids {
        for t in &request.targets {
            pairs.push((suuid.clone(), t.clone()));
        }
    }
    install_plan_pairs(db, &pairs)
}

/// Exact-pair live-preflight planner used by both `install_plan` and Cross-Device Cloud Restore
/// so each skill is planned ONLY for its exact target(s) with zero Cartesian product (High #3a).
pub(crate) fn install_plan_pairs(
    db: &Database,
    pairs: &[(String, InstallTargetSpec)],
) -> AppResult<InstallPlanDto> {
    if pairs.is_empty() {
        return Err(AppError::validation("Không có cặp Skill – AI Agent nào được chọn để cài đặt."));
    }

    // Collect distinct skill UUIDs preserving order
    let mut unique_skill_uuids: Vec<String> = Vec::new();
    let mut seen_skills: HashSet<String> = HashSet::new();
    for (suuid, _) in pairs {
        if seen_skills.insert(suuid.clone()) {
            unique_skill_uuids.push(suuid.clone());
        }
    }
    let skills = load_skills_for_install(db, &unique_skill_uuids)?;
    let skill_by_uuid: HashMap<String, ResolvedSkill> = skills
        .into_iter()
        .map(|s| (s.skill_uuid.clone(), s))
        .collect();

    // Resolve each target & deduplicate identical (skill_uuid, agent_uuid, scope, canonical_proj_path) pairs
    let mut resolved_pairs: Vec<(&ResolvedSkill, ResolvedAgent, InstallTargetSpec, PathBuf, String)> =
        Vec::new();
    let mut seen_pair_keys: HashSet<(String, String, String, String)> = HashSet::new();
    for (suuid, t) in pairs {
        let Some(sk) = skill_by_uuid.get(suuid) else {
            continue;
        };
        let ag = load_agent_by_id_or_key(db, &t.agent_uuid)?;
        let (root_dir, proj_path) = resolve_target_root(&ag, t)?;
        let dedup_key = (
            sk.skill_uuid.clone(),
            ag.agent_uuid.clone(),
            t.scope.clone(),
            proj_path.clone(),
        );
        if seen_pair_keys.insert(dedup_key) {
            resolved_pairs.push((sk, ag, t.clone(), root_dir, proj_path));
        }
    }

    if resolved_pairs.is_empty() {
        return Err(AppError::validation("Không có mục đích hợp lệ nào để cài đặt."));
    }
    if resolved_pairs.len() > MAX_BATCH_TARGETS {
        return Err(AppError::validation(format!(
            "Vượt quá giới hạn tối đa {} mục đích trong một lô cài đặt.",
            MAX_BATCH_TARGETS
        )));
    }

    // Track deterministic owner per physical target path when multiple selected skills share the same slug (§16.3)
    // Deterministic rule: lexicographically smallest skill_uuid wins the physical target.
    let mut spellings = HashMap::new();
    let mut target_skill_candidates: HashMap<String, Vec<&ResolvedSkill>> = HashMap::new();
    let mut target_consumer_count: HashMap<String, HashSet<String>> = HashMap::new();

    for (sk, ag, _t, root_dir, _proj) in &resolved_pairs {
        let target_dir = root_dir.join(&sk.slug);
        let pkey = physical_key_for(&target_dir);
        let folded = crate::core::validation::normalize_key(&target_dir.to_string_lossy());
        if spellings
            .insert(folded, target_dir.clone())
            .is_some_and(|prior| prior != target_dir && !target_dir.exists())
        {
            return Err(AppError::validation(
                "Hai đích cài đặt chỉ khác cách viết hoa hoặc chuẩn Unicode.",
            ));
        }
        target_skill_candidates.entry(pkey.clone()).or_default().push(sk);
        target_consumer_count
            .entry(pkey)
            .or_default()
            .insert(ag.agent_uuid.clone());
    }

    let mut chosen_owner_by_pkey: HashMap<String, (String, String)> = HashMap::new();
    for (pkey, mut list) in target_skill_candidates {
        list.sort_by(|a, b| a.skill_uuid.cmp(&b.skill_uuid));
        if let Some(winner) = list.first() {
            if list.iter().any(|s| s.package_hash != winner.package_hash) {
                chosen_owner_by_pkey.insert(pkey, (String::new(), String::new()));
                continue;
            }
            chosen_owner_by_pkey.insert(
                pkey,
                (winner.skill_uuid.clone(), winner.display_name.clone()),
            );
        }
    }

    let mut rows: Vec<PlanRowDto> = Vec::new();
    let mut ready_count = 0usize;
    let mut link_count = 0usize;
    let mut shared_count = 0usize;
    let mut blocked_count = 0usize;
    let mut counted_pkeys: HashSet<String> = HashSet::new();
    let mut total_bytes_needed = 0u64;
    let mut hasher = Sha256::new();

    for (sk, ag, t, root_dir, proj_path) in &resolved_pairs {
        let target_dir = root_dir.join(&sk.slug);
        let pkey = physical_key_for(&target_dir);
        let is_shared = target_consumer_count
            .get(&pkey)
            .map(|s| s.len() > 1)
            .unwrap_or(false);
        let (chosen_uuid, chosen_name) = chosen_owner_by_pkey
            .get(&pkey)
            .cloned()
            .unwrap_or_else(|| (sk.skill_uuid.clone(), sk.display_name.clone()));

        let (action, reason) = if chosen_uuid.is_empty() {
            ("blocked_conflict".to_string(), format!("Nhiều gói khác nội dung cùng dùng thư mục '{}'.", sk.slug))
        } else {
            // LIVE DISK PREFLIGHT (Invariant #5, AC105)
            let live = evaluate_live_target(&target_dir, &sk.package_hash, root_dir);
            if live.0 == "install" {
                match missing_install(db, &target_dir, &sk.skill_uuid) {
                    Ok(_) => live,
                    Err(err) => ("blocked_conflict".into(), err.message),
                }
            } else {
                live
            }
        };

        // Deduplicate physical action counts so shared roots count once for install/link
        let first_for_pkey = counted_pkeys.insert(pkey.clone());
        if first_for_pkey {
            match action.as_str() {
                "install" => {
                    ready_count += 1;
                    total_bytes_needed = total_bytes_needed.saturating_add(sk.byte_size);
                }
                "link" => {
                    link_count += 1;
                }
                "skip" => {}
                _ => {
                    blocked_count += 1;
                }
            }
            if is_shared {
                shared_count += 1;
            }
        }

        hasher.update(sk.skill_uuid.as_bytes());
        hasher.update(ag.agent_uuid.as_bytes());
        hasher.update(pkey.as_bytes());
        hasher.update(b":");
        hasher.update(action.as_bytes());
        hasher.update(b":");
        hasher.update(sk.package_hash.as_bytes());
        hasher.update(b"\n");

        rows.push(PlanRowDto {
            skill_uuid: sk.skill_uuid.clone(),
            skill_name: sk.display_name.clone(),
            package_hash: sk.package_hash.clone(),
            agent_uuid: ag.agent_uuid.clone(),
            agent_name: ag.display_name.clone(),
            scope: t.scope.clone(),
            project_path: proj_path.clone(),
            physical_key: pkey,
            target_path: target_dir.to_string_lossy().to_string(),
            action,
            reason,
            chosen_owner_uuid: Some(chosen_uuid),
            chosen_owner_name: Some(chosen_name),
            is_shared,
        });
    }

    // Verify disk headroom on first existing target parent if any new install is planned
    if total_bytes_needed > 0 {
        if let Some((_, _, _, root_dir, _)) = resolved_pairs.first() {
            let probe = if root_dir.exists() {
                root_dir.as_path()
            } else {
                root_dir.parent().unwrap_or_else(|| Path::new("/"))
            };
            if probe.exists() {
                check_disk_headroom(probe, total_bytes_needed)?;
            }
        }
    }

    let plan_id = hex::encode(&hasher.finalize()[..16]);
    // GAP-03: Commit button enabled whenever ready_count > 0 OR link_count > 0!
    let can_commit = ready_count > 0 || link_count > 0;

    Ok(InstallPlanDto {
        plan_id,
        rows,
        ready_count,
        link_count,
        shared_count,
        blocked_count,
        can_commit,
    })
}

fn evaluate_live_target(target_dir: &Path, expected_hash: &str, authorized_root:&Path) -> (String, String) {
    let (is_protected, _) = super::agents::live_path_guard(target_dir);
    if is_protected || super::agents::source_root_namespace(authorized_root,false).0 {
        return (
            "blocked_protected".into(),
            "Thư mục đích là hệ thống hoặc chỉ đọc (protected).".into(),
        );
    }

    let metadata = fs::symlink_metadata(target_dir);
    if let Err(error) = &metadata {
        if error.kind() != std::io::ErrorKind::NotFound {
            return ("blocked_conflict".into(), "Không xác minh được thư mục đích.".into());
        }
    }
    if let Ok(sym) = metadata {
        if sym.file_type().is_symlink() {
            return (
                "blocked_conflict".into(),
                "Đích là symlink hiện có; không tự động ghi đè.".into(),
            );
        }
        if !sym.is_dir() {
            return (
                "blocked_conflict".into(),
                "Đích đang là tệp tin, không phải thư mục skill.".into(),
            );
        }
        // Inspect live disk contents right now!
        match inspect_package_dir(target_dir, false) {
            Ok(insp) => {
                if insp.package_hash == expected_hash {
                    (
                        "link".into(),
                        "Nội dung trên đĩa giống hệt Thư viện — sẽ liên kết không ghi đè.".into(),
                    )
                } else {
                    (
                        "blocked_update".into(),
                        "Thư mục đã tồn tại với nội dung khác. Cần xác nhận trong hộp thoại Cập nhật có xung đột.".into(),
                    )
                }
            }
            Err(_) => (
                "blocked_update".into(),
                "Thư mục đã tồn tại với nội dung khác hoặc không hợp lệ. Cần xác nhận cập nhật rõ ràng.".into(),
            ),
        }
    } else {
        // Check parent writeability if it exists
        if let Some(parent) = target_dir.parent() {
            if parent.exists() {
                if let Ok(meta) = fs::metadata(parent) {
                    if meta.permissions().readonly() {
                        return (
                            "blocked_protected".into(),
                            "Không có quyền ghi vào thư mục cha.".into(),
                        );
                    }
                }
            }
        }
        ("install".into(), "Sẵn sàng cài đặt mới.".into())
    }
}

/// Applies an install plan atomically (INSTALL_APPLY — §16.3, §22.2, AC25, AC106, AC109).
/// ONLY installs new targets (via APFS RENAME_EXCL — never overwrites!) or links hash-equal targets (preserving unmanaged ownership!).
/// NEVER overwrites different-content files; those MUST go through `update_conflict_apply`.
pub fn install_apply(
    db: &Database,
    ops: &OperationManager,
    request: InstallApplyRequest,
    cancel: Option<&CancelHandle>,
) -> AppResult<OperationSummaryDto> {
    if request.skill_uuids.is_empty() {
        return Err(AppError::validation("Vui lòng chọn ít nhất một skill để cài đặt."));
    }
    if request.targets.is_empty() {
        return Err(AppError::validation("Vui lòng chọn ít nhất một AI Agent đích."));
    }
    if request.skill_uuids.len().saturating_mul(request.targets.len()) > MAX_BATCH_TARGETS {
        return Err(AppError::validation(format!(
            "Vượt quá giới hạn tối đa {} mục đích trong một lô cài đặt.",
            MAX_BATCH_TARGETS
        )));
    }
    let mut pairs = Vec::with_capacity(request.skill_uuids.len() * request.targets.len());
    for suuid in &request.skill_uuids {
        for t in &request.targets {
            pairs.push((suuid.clone(), t.clone()));
        }
    }
    apply_reviewed_pairs(db, ops, &pairs, cancel, request.plan_id.as_deref())
}

/// Applies exact `(skill_uuid, InstallTargetSpec)` pairs atomically with live TOCTOU re-check and `op_journal`.
pub(crate) fn install_apply_pairs(
    db: &Database,
    ops: &OperationManager,
    pairs: &[(String, InstallTargetSpec)],
    cancel: Option<&CancelHandle>,
) -> AppResult<OperationSummaryDto> {
    apply_reviewed_pairs(db, ops, pairs, cancel, None)
}

pub(crate) fn apply_reviewed_pairs(
    db: &Database,
    ops: &OperationManager,
    pairs: &[(String, InstallTargetSpec)],
    cancel: Option<&CancelHandle>,
    expected: Option<&str>,
) -> AppResult<OperationSummaryDto> {
    let _dataset = ops.dataset_lock_sync.try_lock()
        .map_err(|_| AppError::validation("Đang thay đổi dữ liệu bản cài. Vui lòng thử lại."))?;
    let plan = install_plan_pairs(db, pairs)?;
    if expected.is_some_and(|id| id != plan.plan_id) {
        return Err(AppError::validation("Nguồn hoặc đích đã thay đổi. Vui lòng xem lại kế hoạch cài đặt."));
    }

    let cas = db.cas()?;
    let op_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO op_journal (operation_uuid, op_type, status, payload_json, started_at)
             VALUES (?1, 'install_apply', 'running', ?2, ?3)",
            params![op_id, serde_json::to_string(pairs)?, now],
        )?;
    }

    let _journal=JournalScope(db,op_id.clone());

    // Group rows by physical_key so shared targets are written once and all consumers recorded
    let mut by_pkey: BTreeMap<String, Vec<PlanRowDto>> = BTreeMap::new();
    for r in plan.rows {
        by_pkey.entry(r.physical_key.clone()).or_default().push(r);
    }

    let mut result_rows: Vec<OperationRowResult> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut ok_count = 0usize;
    let mut linked_count = 0usize;
    let mut skipped_count = 0usize;
    let mut error_count = 0usize;
    let mut cancelled = false;

    for (pkey, group_rows) in by_pkey {
        if cancel.map(|c| c.is_cancelled()).unwrap_or(false) {
            cancelled = true;
            for r in group_rows {
                result_rows.push(OperationRowResult {
                    label: r.skill_name,
                    agent: r.agent_name,
                    scope: r.scope,
                    target_path: r.target_path,
                    status: "cancelled".into(),
                    reason: "Đã hủy giữa chừng.".into(),
                });
            }
            continue;
        }

        // Pick the winning skill row for this physical target
        let Some(primary) = group_rows
            .iter()
            .find(|r| r.chosen_owner_uuid.as_deref() == Some(r.skill_uuid.as_str()))
            .or_else(|| group_rows.first())
        else {
            continue;
        };

        // Acquire per-physical-key lock to prevent concurrent writes to the same target (§16.4)
        let key_lock = ops.lock_for_physical_key_sync(&pkey);
        let _guard = key_lock.lock().unwrap();

        let target_dir = PathBuf::from(&primary.target_path);
        // Re-check live disk right before mutation to defeat TOCTOU races (AC105-AC106)
        let (live_action, live_reason) =
            if primary.action == "blocked_conflict" {
                (primary.action.clone(), primary.reason.clone())
            } else {
                evaluate_live_target(&target_dir, &primary.package_hash, target_dir.parent().unwrap_or_else(||Path::new("/")))
            };

        match live_action.as_str() {
            "install" => {
                let parent = match target_dir.parent() {
                    Some(p) => p,
                    None => {
                        error_count += 1;
                        result_rows.push(OperationRowResult {
                            label: primary.skill_name.clone(),
                            agent: primary.agent_name.clone(),
                            scope: primary.scope.clone(),
                            target_path: primary.target_path.clone(),
                            status: "error".into(),
                            reason: "Đường dẫn đích không hợp lệ.".into(),
                        });
                        continue;
                    }
                };
                if canonicalize_best_effort(&target_dir) != target_dir {
                    return Err(AppError::validation("Đường dẫn cài đặt đã thay đổi."));
                }
                let missing_key = missing_install(db, &target_dir, &primary.skill_uuid)?;
                if let Some(ref key) = missing_key {
                    check_consumer_roots(db, &target_dir, key, true)?;
                }
                if let Err(e) = fs::create_dir_all(parent) {
                    error_count += 1;
                    result_rows.push(OperationRowResult {
                        label: primary.skill_name.clone(),
                        agent: primary.agent_name.clone(),
                        scope: primary.scope.clone(),
                        target_path: primary.target_path.clone(),
                        status: "error".into(),
                        reason: format!("Không thể tạo thư mục đích: {}", e),
                    });
                    continue;
                }

                // Stage into same-filesystem hidden temp dir next to target
                let stage_dir = parent.join(format!(
                    ".sm-stage-{}-{}",
                    primary.skill_uuid.chars().take(8).collect::<String>(),
                    uuid::Uuid::new_v4().simple()
                ));
                let cas_pkg = cas.package_dir(&primary.package_hash);
                let stage_res = copy_dir_safe(
                    &cas_pkg,
                    &stage_dir,
                    MAX_PACKAGE_BYTES,
                    MAX_PACKAGE_FILES,
                    MAX_PACKAGE_DEPTH,
                )
                    .and_then(|_| {
                        // Verify staged hash before publish (Invariant #9)
                        let verified = inspect_package_dir(&stage_dir, false)?;
                        if verified.package_hash != primary.package_hash || !verified.safety_reasons.is_empty() || verified.validation_error.is_some() {
                            return Err(AppError::internal(
                                "Xác minh mã băm gói cài đặt thất bại trước khi xuất bản.",
                            ));
                        }
                        Ok(())
                    })
                    .and_then(|_| {
                        ops.mark_app_write(&target_dir.to_string_lossy());
                        ops.mark_app_write(&stage_dir.to_string_lossy());
                        if !db.conn.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND package_hash=?2 AND state='active')", params![primary.skill_uuid, primary.package_hash], |r| r.get::<_,bool>(0))? {
                            return Err(AppError::validation("Gói cài đặt đã thay đổi."));
                        }
                        // APFS RENAME_EXCL: atomic publish, fails if target appeared concurrently (AC25, AC106)
                        atomic_publish_no_replace(&stage_dir, &target_dir)
                    });

                match stage_res {
                    Ok(()) => {
                        let actual_pkey = physical_key_for(&target_dir);
                        if let Err(error) = upsert_installed_records(
                            db,
                            &actual_pkey,
                            &target_dir,
                            &primary.skill_uuid,
                            &primary.skill_name,
                            &primary.package_hash,
                            "managed",
                            &group_rows,
                            missing_key.as_deref(),
                        ) {
                            if physical_key_for(&target_dir) == actual_pkey
                                && inspect_package_dir(&target_dir, false)?.package_hash == primary.package_hash
                            {
                                atomic_publish_no_replace(&target_dir, &stage_dir)?;
                                fs::remove_dir_all(&stage_dir)?;
                            }
                            if missing_key.is_some() {
                                error_count += 1;
                                lines.push(format!("{}: {}", primary.skill_name, error.message));
                                result_rows.push(OperationRowResult {
                                    label: primary.skill_name.clone(),
                                    agent: primary.agent_name.clone(),
                                    scope: primary.scope.clone(),
                                    target_path: primary.target_path.clone(),
                                    status: "error".into(),
                                    reason: error.message,
                                });
                                continue;
                            }
                            return Err(error);
                        }
                        ok_count += 1;
                        let agents_label: Vec<String> =
                            group_rows.iter().map(|r| r.agent_name.clone()).collect();
                        lines.push(format!(
                            "Đã cài {} -> {}",
                            primary.skill_name,
                            agents_label.join(", ")
                        ));
                        for r in &group_rows {
                            if r.chosen_owner_uuid.as_deref() == Some(r.skill_uuid.as_str()) {
                                result_rows.push(OperationRowResult {
                                    label: r.skill_name.clone(),
                                    agent: r.agent_name.clone(),
                                    scope: r.scope.clone(),
                                    target_path: r.target_path.clone(),
                                    status: "installed".into(),
                                    reason: "Đã cài đặt nguyên tử và xác minh mã băm.".into(),
                                });
                            }
                        }
                    }
                    Err(e) => {
                        let _ = fs::remove_dir_all(&stage_dir);
                        error_count += 1;
                        result_rows.push(OperationRowResult {
                            label: primary.skill_name.clone(),
                            agent: primary.agent_name.clone(),
                            scope: primary.scope.clone(),
                            target_path: primary.target_path.clone(),
                            status: "error".into(),
                            reason: e.message,
                        });
                    }
                }
            }
            "link" => {
                // Hash-equal link ONLY — preserve existing ownership (unmanaged stays unmanaged! AC109)
                let actual_pkey = physical_key_for(&target_dir);
                let preserved_ownership = {
                    let conn = db.conn.lock().unwrap();
                    conn.query_row(
                        "SELECT ownership FROM physical_installations WHERE physical_key = ?1 OR canonical_path=?2 ORDER BY physical_key=?1 DESC LIMIT 1",
                        params![actual_pkey,target_dir.to_string_lossy()],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?
                    .unwrap_or_else(|| "unmanaged".into())
                };
                upsert_installed_records(
                    db,
                    &actual_pkey,
                    &target_dir,
                    &primary.skill_uuid,
                    &primary.skill_name,
                    &primary.package_hash,
                    &preserved_ownership,
                    &group_rows,
                    None,
                )?;
                linked_count += 1;
                lines.push(format!("Đã liên kết (trùng nội dung): {}", primary.skill_name));
                for r in &group_rows {
                    if r.chosen_owner_uuid.as_deref() == Some(r.skill_uuid.as_str()) {
                        result_rows.push(OperationRowResult {
                            label: r.skill_name.clone(),
                            agent: r.agent_name.clone(),
                            scope: r.scope.clone(),
                            target_path: r.target_path.clone(),
                            status: "linked".into(),
                            reason: "Đã liên kết bản cài giống hệt mà không ghi đè.".into(),
                        });
                    }
                }
            }
            _ => {
                // blocked_update / blocked_conflict / blocked_protected — NEVER overwrite in install_apply (AC106)
                skipped_count += 1;
                for r in &group_rows {
                    result_rows.push(OperationRowResult {
                        label: r.skill_name.clone(),
                        agent: r.agent_name.clone(),
                        scope: r.scope.clone(),
                        target_path: r.target_path.clone(),
                        status: "skipped".into(),
                        reason: live_reason.clone(),
                    });
                }
            }
        }
    }

    let message = format!(
        "Đã cài {} mới, liên kết {} bản giống nội dung, bỏ qua {} mục, {} lỗi.",
        ok_count, linked_count, skipped_count, error_count
    );

    let summary = OperationSummaryDto {
        operation_id: op_id.clone(),
        title: if cancelled {
            "Cài đặt đã dừng theo yêu cầu".into()
        } else {
            "Hoàn tất cài đặt".into()
        },
        message: message.clone(),
        ok_count,
        linked_count,
        skipped_count,
        error_count,
        cancelled,
        rows: result_rows,
        lines,
    };

    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "UPDATE op_journal SET status = ?1, result_json = ?2, ended_at = ?3 WHERE operation_uuid = ?4",
            params![
                if cancelled { "cancelled" } else { "completed" },
                serde_json::to_string(&summary)?,
                Utc::now().to_rfc3339(),
                op_id
            ],
        )?;
    }

    db.append_log("install", "Cài đặt skill lên AI Agent", &message)?;
    Ok(summary)
}

fn missing_install(db: &Database, path: &Path, skill: &str) -> AppResult<Option<String>> {
    let previous = db.conn.lock().unwrap().query_row(
        "SELECT physical_key, presence, owner_skill_uuid, ownership FROM physical_installations
         WHERE canonical_path=?1 AND presence!='uninstalled'",
        params![path.to_string_lossy()],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?)),
    ).optional()?;
    match previous {
        None => Ok(None),
        Some((key, state, owner, kind)) if state == "missing"
            && owner.as_deref() == Some(skill) && matches!(kind.as_str(), "managed" | "adopted")
            => Ok(Some(key)),
        _ => Err(AppError::validation("Không xác nhận được bản cài cũ. Vui lòng quét lại vị trí này.")),
    }
}

#[allow(clippy::too_many_arguments)]
fn upsert_installed_records(
    db: &Database,
    physical_key: &str,
    target_dir: &Path,
    skill_uuid: &str,
    skill_name: &str,
    package_hash: &str,
    ownership: &str,
    rows: &[PlanRowDto],
    missing_key: Option<&str>,
) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let canonical_str = canonicalize_best_effort(target_dir).to_string_lossy().to_string();
    let dev_ino = {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(target_dir)
                .ok()
                .map(|m| format!("{}:{}", m.dev(), m.ino()))
                .unwrap_or_default()
        }
        #[cfg(not(unix))]
        {
            String::new()
        }
    };

    if let Some(old_key) = missing_key {
        check_consumer_roots(db, target_dir, old_key, true)?;
        if physical_key_for(target_dir) != physical_key || canonicalize_best_effort(target_dir) != target_dir
            || inspect_package_dir(target_dir, false)?.package_hash != package_hash
        {
            return Err(AppError::validation("Bản cài đã thay đổi trong lúc khôi phục."));
        }
    }
    let mut guard = db.conn.lock().unwrap();
    let conn = guard.transaction()?;
    super::source_registry::ensure(&conn)?;
    if let Some(old_key) = missing_key {
        let valid = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM physical_installations pi
             JOIN skills s ON s.skill_uuid=pi.owner_skill_uuid
             WHERE pi.physical_key=?1 AND pi.canonical_path=?2 AND pi.presence='missing'
               AND pi.ownership IN ('managed','adopted') AND s.skill_uuid=?3
               AND s.state='active' AND s.package_hash=?4)
             AND NOT EXISTS(SELECT 1 FROM physical_installations WHERE physical_key=?5 AND physical_key!=?1)",
            params![old_key, canonical_str, skill_uuid, package_hash, physical_key],
            |r| r.get::<_, bool>(0),
        )?;
        if !valid {
            return Err(AppError::validation("Liên kết bản cài đã thay đổi. Hãy quét lại."));
        }
        migrate_physical_key_tx(&conn, old_key, physical_key, &canonical_str, &dev_ino,
            Some(package_hash), Some(skill_uuid), skill_name, ownership, "present", "same", "valid", &now)?;
    } else {
        let previous:Option<(String,String,Option<String>,Option<String>)>=conn.query_row("SELECT physical_key,ownership,owner_skill_uuid,observed_hash FROM physical_installations WHERE canonical_path=?1 AND physical_key!=?2 AND presence='present'",params![canonical_str,physical_key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
        if let Some((old,role,owner,hash))=previous {
            if owner.as_deref().is_some_and(|id|id!=skill_uuid) || hash.as_deref()!=Some(package_hash) || role=="protected" {return Err(AppError::revision_mismatch("Chủ sở hữu hoặc nội dung đã thay đổi. Hãy quét lại."));}
            migrate_physical_key_tx(&conn,&old,physical_key,&canonical_str,&dev_ino,Some(package_hash),owner.as_deref().or(Some(skill_uuid)),skill_name,&role,"present","same","valid",&now)?;
        }
        if conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM physical_installations WHERE canonical_path=?1 AND presence='missing')",
            params![canonical_str], |r| r.get::<_, bool>(0),
        )? {
            return Err(AppError::validation("Vị trí đã thay đổi. Hãy quét lại trước khi liên kết."));
        }
        conn.execute("DELETE FROM physical_installations WHERE canonical_path=?1 AND presence='uninstalled' AND NOT EXISTS (SELECT 1 FROM agent_consumers ac WHERE ac.physical_key=physical_installations.physical_key)", params![canonical_str])?;
        conn.execute(
            "INSERT INTO physical_installations (
                physical_key, canonical_path, dev_ino, observed_hash, owner_skill_uuid,
                owner_snapshot_name, ownership, presence, integrity, safety, verified_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'present', 'same', 'valid', ?8)
             ON CONFLICT(physical_key) DO UPDATE SET
                canonical_path = excluded.canonical_path,
                dev_ino = excluded.dev_ino,
                observed_hash = excluded.observed_hash,
                owner_skill_uuid = COALESCE(physical_installations.owner_skill_uuid, excluded.owner_skill_uuid),
                owner_snapshot_name = CASE WHEN physical_installations.owner_skill_uuid IS NULL THEN excluded.owner_snapshot_name ELSE physical_installations.owner_snapshot_name END,
                ownership = excluded.ownership,
                presence = 'present',
                integrity = 'same',
                safety = 'valid',
                verified_at = excluded.verified_at",
            params![
                physical_key,
                canonical_str,
                dev_ino,
                package_hash,
                skill_uuid,
                skill_name,
                ownership,
                now
            ],
        )?;

    }

    for r in rows {
        if r.action == "blocked_conflict" { continue; }
        let proj_uuid: Option<String> = if r.scope == "Project" && !r.project_path.is_empty() {
            let existing: Option<String> = conn
                .query_row(
                    "SELECT project_uuid FROM projects WHERE canonical_path = ?1",
                    params![r.project_path],
                    |row| row.get(0),
                )
                .optional()?;
            match existing {
                Some(id) => Some(id),
                None => {
                    let id = uuid::Uuid::new_v4().to_string();
                    let pname = Path::new(&r.project_path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("project");
                    conn.execute(
                        "INSERT INTO projects (project_uuid, display_name, canonical_path, created_at) VALUES (?1, ?2, ?3, ?4)",
                        params![id, pname, r.project_path, now],
                    )?;
                    Some(id)
                }
            }
        } else {
            None
        };

        if missing_key.is_some() && conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_consumers WHERE physical_key=?1
             AND agent_uuid=?2 AND scope=?3 AND project_uuid IS ?4)",
            params![physical_key, r.agent_uuid, r.scope, proj_uuid], |r| r.get::<_, bool>(0),
        )? {
            continue;
        }
        Database::upsert_agent_consumer(
            &conn,
            physical_key,
            &r.agent_uuid,
            &r.scope,
            proj_uuid.as_deref(),
            "available",
        )?;
    }
    super::source_policy::grant(&conn, physical_key, ownership)?;
    conn.commit()?;
    Ok(())
}

fn check_consumer_roots(db: &Database, path: &Path, key: &str, require_all: bool) -> AppResult<()> {
    let consumers = {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT ac.agent_uuid,ac.scope,p.canonical_path FROM agent_consumers ac
             LEFT JOIN projects p ON p.project_uuid=ac.project_uuid WHERE ac.physical_key=?1",
        )?;
        let rows = stmt.query_map(params![key], |row| Ok(InstallTargetSpec {
            agent_uuid: row.get(0)?, scope: row.get(1)?, project_path: row.get(2)?,
        }))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let roots = crate::services::agents::collect_authorized_scan_roots(db, None, true)?;
    let matches_root = |c: &InstallTargetSpec| {
        roots.iter().any(|root| !root.read_only && path.parent() == Some(root.path.as_path())
            && c.agent_uuid == root.agent_uuid && c.scope == root.scope
            && (!require_all || c.scope != "Project" || c.project_path.as_deref() == Some(root.project_path.as_str())))
            || load_agent_by_id_or_key(db, &c.agent_uuid)
                .and_then(|agent| resolve_target_root(&agent, c))
                .is_ok_and(|(root, _)| path.parent() == Some(root.as_path()))
    };
    let authorized = if require_all {
        consumers.iter().all(matches_root)
    } else {
        consumers.iter().any(matches_root)
    };
    if !authorized {
        return Err(AppError::validation("Thư mục Agent đã thay đổi. Hãy quét lại trước khi tiếp tục."));
    }
    Ok(())
}

// Scope guard closes only the caller's record. Failed recovery retains needs_review.
pub(super) struct JournalScope<'a>(pub &'a Database,pub String);
impl JournalScope<'_> {
    // Only after a failed atomic rename, or a completed and verified rollback/cleanup.
    pub(super) fn fail_settled(&self)->AppResult<()> {
        self.0.conn.lock().unwrap().execute("UPDATE op_journal SET status='failed',ended_at=?2 WHERE operation_uuid=?1 AND status='running'",params![self.1,Utc::now().to_rfc3339()])?;Ok(())
    }
}
impl Drop for JournalScope<'_> {
    fn drop(&mut self) {
        let _=(||->AppResult<()> {
            let conn=self.0.conn.lock().unwrap();
            let row:Option<(String,String,Option<String>,String)>=conn.query_row("SELECT op_type,status,staging_path,payload_json FROM op_journal WHERE operation_uuid=?1 AND status IN ('running','cleanup')",[&self.1],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
            let Some((kind,status,stage,payload))=row else{return Ok(())};
            let recovered=match (kind.as_str(),stage.as_deref()) {
                ("swap"|"remove",Some(stage))=>Database::recover_mutation(&self.1,&kind,&status,Path::new(stage),&payload),
                ("unlink_alias_v1",Some(stage))=>super::linked_sources::recover(&self.1,&status,Path::new(stage),&payload),
                ("install_apply",_)=>Ok(()),
                _=>return Ok(())
            };
            conn.execute("UPDATE op_journal SET status=?1,ended_at=?2 WHERE operation_uuid=?3",params![if recovered.is_ok(){if status=="cleanup"{"completed"}else if kind=="install_apply"{"failed"}else{"rolled_back"}}else{"needs_review"},Utc::now().to_rfc3339(),self.1])?;
            Ok(())
        })();
    }
}

// A running record means that the SQLite mutation has not committed yet.
fn begin_mutation(
    db: &Database,
    kind: &str,
    id: &str,
    path: &Path,
    stage: &Path,
    new_hash: Option<&str>,
) -> AppResult<()> {
    let old = inspect_package_dir(path, false)?.package_hash;
    let payload = serde_json::json!({"target":path,"old":old,"new":new_hash});
    db.conn.lock().unwrap().execute(
        "INSERT INTO op_journal(operation_uuid,op_type,status,staging_path,payload_json,started_at) VALUES(?1,?2,'running',?3,?4,?5)",
        params![id,kind,stage.to_string_lossy(),payload.to_string(),Utc::now().to_rfc3339()])?;
    Ok(())
}

fn check_live_install(db: &Database, path: &Path, key: &str, owner: Option<&str>) -> AppResult<()> {
    let protected = {
        let conn = db.conn.lock().unwrap();
        let role: String = conn.query_row("SELECT ownership FROM physical_installations WHERE physical_key=?1", [key], |r| r.get(0))?;
        super::source_policy::mutation_protected(&conn, key, path, &role)?
    };
    if protected { return Err(AppError::validation("Bản cài có nguồn liên kết/chỉ đọc chưa được xác minh. Vui lòng quét lại.")); }
    check_consumer_roots(db, path, key, false)?;
    let hash = inspect_package_dir(path, false)?.package_hash;
    let valid = physical_key_for(path) == key && !fs::symlink_metadata(path)?.file_type().is_symlink()
        && canonicalize_best_effort(path) == path && db.conn.lock().unwrap().query_row(
        "SELECT EXISTS(SELECT 1 FROM physical_installations WHERE physical_key=?1 AND canonical_path=?2
           AND owner_skill_uuid IS ?3 AND observed_hash=?4 AND presence='present' AND ownership!='protected')",
        params![key,path.to_string_lossy(),owner,hash], |r| r.get::<_,bool>(0))?;
    if !valid {return Err(AppError::validation("Vị trí hoặc nội dung bản cài đã thay đổi. Vui lòng quét lại."));}
    Ok(())
}

/// Creates a durable pre-update ZIP backup of an existing installation directory BEFORE mutating it (AC107).
fn create_pre_update_backup(db: &Database, op_id: &str, slug: &str, target_dir: &Path) -> AppResult<PathBuf> {
    db.ensure_backups_dir()?;
    let backup_dir = db.backups_dir().join("pre-update");
    db.check_backup_path(&backup_dir)?;
    fs::create_dir_all(&backup_dir)?;
    let backup_path = backup_dir.join(format!(
        "{}-{}-{}.zip",
        Utc::now().format("%Y%m%dT%H%M%SZ"),
        op_id.chars().take(8).collect::<String>(),
        slug
    ));

    let file = db.archive_file(&backup_path, true)?;
    let backup_meta = file.metadata()?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut hasher = Sha256::new();

    for entry in WalkDir::new(target_dir).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(target_dir)
            .map_err(|e| AppError::internal(format!("Lỗi tạo bản sao lưu trước cập nhật: {}", e)))?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        zip.start_file(&rel_str, opts.unix_permissions(crate::services::transfer::archive_mode(entry.path())?))
            .map_err(|e| AppError::internal(format!("Lỗi nén bản sao lưu: {}", e)))?;
        let mut f = fs::File::open(entry.path())?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        zip.write_all(&buf)?;
        hasher.update(rel_str.as_bytes());
        hasher.update(&buf);
    }
    zip.finish()
        .map_err(|e| AppError::internal(format!("Lỗi đóng tệp sao lưu: {}", e)))?.sync_all()?;

    let verify = db.root_path().join("staging").join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&verify)?;
    let verified = db.check_archive_file(&backup_path, &backup_meta)
        .and_then(|_| db.archive_file(&backup_path, false))
        .and_then(|file| crate::services::transfer::extract_zip_file(file, &verify))
        .and_then(|_| inspect_package_dir(&verify, false));
    fs::remove_dir_all(&verify)?;
    if verified?.package_hash != inspect_package_dir(target_dir, false)?.package_hash {
        return Err(AppError::validation("Bản sao lưu không khớp bản cài. Đã dừng thao tác."));
    }
    db.check_archive_file(&backup_path, &backup_meta)?;
    let mhash = hex::encode(hasher.finalize());
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO local_backups (backup_id, kind, file_path, manifest_hash, related_entity, pinned_by_journal, created_at)
         VALUES (?1, 'pre_update', ?2, ?3, ?4, 1, ?5)",
        params![
            uuid::Uuid::new_v4().to_string(),
            backup_path.to_string_lossy().to_string(),
            mhash,
            slug,
            Utc::now().to_rfc3339()
        ],
    )?;

    Ok(backup_path)
}

/// Migrates an existing `physical_installations` row and all its `agent_consumers` from `old_pkey` to `new_pkey`
/// inside a single transaction, strictly respecting `PRAGMA foreign_keys = ON`, `ON DELETE CASCADE`, and `UNIQUE(canonical_path)` (High #1).
pub(crate) fn migrate_physical_key_tx(
    tx: &rusqlite::Transaction<'_>,
    old_pkey: &str,
    new_pkey: &str,
    canonical_path: &str,
    dev_ino: &str,
    observed_hash: Option<&str>,
    owner_skill_uuid: Option<&str>,
    owner_snapshot_name: &str,
    ownership: &str,
    presence: &str,
    integrity: &str,
    safety: &str,
    verified_at: &str,
) -> AppResult<()> {
    super::source_registry::ensure(tx)?;
    if old_pkey == new_pkey {
        tx.execute(
            "UPDATE physical_installations
             SET canonical_path = ?1, dev_ino = ?2, observed_hash = ?3, owner_skill_uuid = ?4,
                 owner_snapshot_name = ?5, ownership = ?6, presence = ?7, integrity = ?8,
                 safety = ?9, verified_at = ?10
             WHERE physical_key = ?11",
            params![
                canonical_path,
                dev_ino,
                observed_hash,
                owner_skill_uuid,
                owner_snapshot_name,
                ownership,
                presence,
                integrity,
                safety,
                verified_at,
                old_pkey
            ],
        )?;
        return Ok(());
    }
    // Step 1: Temporarily rename old row's canonical_path to avoid UNIQUE(canonical_path) collision
    let temp_path = format!("__migrating__{}", old_pkey);
    tx.execute(
        "UPDATE physical_installations SET canonical_path = ?1 WHERE physical_key = ?2",
        params![temp_path, old_pkey],
    )?;
    // Step 2: Insert new physical_key row with real canonical_path & dev_ino
    tx.execute(
        "INSERT INTO physical_installations (
            physical_key, canonical_path, dev_ino, observed_hash, owner_skill_uuid,
            owner_snapshot_name, ownership, presence, integrity, safety, verified_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(physical_key) DO UPDATE SET
            canonical_path = excluded.canonical_path,
            dev_ino = excluded.dev_ino,
            observed_hash = excluded.observed_hash,
            owner_skill_uuid = excluded.owner_skill_uuid,
            owner_snapshot_name = excluded.owner_snapshot_name,
            ownership = excluded.ownership,
            presence = excluded.presence,
            integrity = excluded.integrity,
            safety = excluded.safety,
            verified_at = excluded.verified_at",
        params![
            new_pkey,
            canonical_path,
            dev_ino,
            observed_hash,
            owner_skill_uuid,
            owner_snapshot_name,
            ownership,
            presence,
            integrity,
            safety,
            verified_at
        ],
    )?;
    // Step 3: Re-point agent_consumers BEFORE deleting old parent (prevents ON DELETE CASCADE loss!)
    super::source_policy::migrate(tx, old_pkey, new_pkey)?;
    tx.execute(
        "UPDATE OR IGNORE agent_consumers SET physical_key = ?1 WHERE physical_key = ?2",
        params![new_pkey, old_pkey],
    )?;
    tx.execute("UPDATE observations SET physical_key=?1 WHERE physical_key=?2",params![new_pkey,old_pkey])?;
    super::scanner::migrate_cached_target(tx,old_pkey,new_pkey)?;
    tx.execute("INSERT INTO app_meta(key,value) VALUES('needs_rescan','1') ON CONFLICT(key) DO UPDATE SET value='1'",[])?;
    // Step 4: Delete old physical_installations row (and any duplicate consumers left over)
    tx.execute(
        "DELETE FROM physical_installations WHERE physical_key = ?1",
        params![old_pkey],
    )?;
    Ok(())
}

/// Explicit conflicting-update flow (UPDATE_APPLY — §16.3, §22.2, AC25, AC107-AC108, AC110-AC111).
/// Requires explicit one-time confirmation for unmanaged targets, creates durable local pre-backup FIRST,
/// then atomically swaps directories via APFS `RENAME_SWAP`.
pub fn update_conflict_apply(
    db: &Database,
    ops: &OperationManager,
    request: UpdateConflictApplyRequest,
) -> AppResult<OperationSummaryDto> {
    update_conflict_apply_reviewed(db,ops,request,None)
}

pub(crate) fn update_conflict_apply_reviewed(
    db:&Database,ops:&OperationManager,request:UpdateConflictApplyRequest,
    reviewed:Option<(super::linked_sources::SourceRequest,String)>,
)->AppResult<OperationSummaryDto>{
    let _dataset = ops.dataset_lock_sync.try_lock()
        .map_err(|_| AppError::validation("Đang thay đổi dữ liệu bản cài. Vui lòng thử lại."))?;
    if request.targets.is_empty() {
        return Err(AppError::validation("Không có bản cài nào được chọn để cập nhật."));
    }

    if reviewed.is_some() && request.targets.len()!=1 {return Err(AppError::validation("Xác nhận nguồn chỉ áp dụng cho một đích vật lý."));}
    let verify_reviewed=||->AppResult<()> {
        if let Some((request,id))=&reviewed {
            let p=super::linked_sources::validate(db,ops,request,id)?;
            if request.action!="update" || !p.can_update{return Err(AppError::validation("Chưa lưu Skill vào Thư viện hoặc nguồn không được cấp quyền."));}
        } Ok(())
    };
    verify_reviewed()?;
    let reviewed=reviewed.map(|(r,id)|super::linked_sources::validate(db,ops,&r,&id).map(|p|(p.request,id))).transpose()?;
    let verify_reviewed=||->AppResult<()> {if let Some((r,id))=&reviewed {let p=super::linked_sources::validate(db,ops,r,id)?;if !p.can_update{return Err(AppError::revision_mismatch("Nguồn đã thay đổi."));}} Ok(())};
    let cas = db.cas()?;
    let op_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    let mut rows = Vec::new();
    let mut lines = Vec::new();
    let mut ok_count = 0usize;
    let mut skipped_count = 0usize;
    let mut error_count = 0usize;

    for t in request.targets {
        let key_lock = ops.lock_for_physical_key_sync(&t.physical_key);
        let _guard = key_lock.lock().unwrap();

        let (cpath, ownership, prior_owner, skill_name, slug, package_hash, skill_revision) = {
            let conn = db.conn.lock().unwrap();
            let pi_row: Option<(String, String, Option<String>)> = conn
                .query_row(
                    "SELECT canonical_path, ownership, owner_skill_uuid FROM physical_installations WHERE physical_key = ?1",
                    params![t.physical_key],
                    |r| Ok((r.get(0)?, r.get(1)?,r.get(2)?)),
                )
                .optional()?;
            let Some((cpath, ownership, prior_owner)) = pi_row else {
                error_count += 1;
                rows.push(OperationRowResult {
                    label: t.physical_key.clone(),
                    agent: String::new(),
                    scope: String::new(),
                    target_path: String::new(),
                    status: "error".into(),
                    reason: "Không tìm thấy bản cài đặt vật lý.".into(),
                });
                continue;
            };
            let sk_row: Option<(String, String, String, i64)> = conn
                .query_row(
                    "SELECT display_name, slug, COALESCE(package_hash, ''), revision FROM skills WHERE skill_uuid = ?1 AND state = 'active'",
                    params![t.skill_uuid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?,r.get(3)?)),
                )
                .optional()?;
            let Some((dname, slug, phash, revision)) = sk_row else {
                error_count += 1;
                rows.push(OperationRowResult {
                    label: cpath.clone(),
                    agent: String::new(),
                    scope: String::new(),
                    target_path: cpath,
                    status: "error".into(),
                    reason: "Skill nguồn trong Thư viện không còn tồn tại.".into(),
                });
                continue;
            };
            (cpath, ownership, prior_owner, dname, slug, phash, revision)
        };

        if let Some((r,_))=&reviewed {
            if r.physical_key!=t.physical_key || r.skill_uuid.as_deref()!=Some(t.skill_uuid.as_str()){return Err(AppError::validation("Xác nhận nguồn không khớp đích cập nhật."));}
        }
        let target_dir = PathBuf::from(&cpath);
        let is_prot=ownership=="protected" || super::agents::live_path_guard(&target_dir).0;
        let protection = super::source_policy::protection_reason(&db.conn.lock().unwrap(), &t.physical_key, &target_dir, &ownership)?;
        if reviewed.is_none() && (is_prot || protection.is_some()) {
            skipped_count += 1;
            rows.push(OperationRowResult {
                label: skill_name,
                agent: String::new(),
                scope: String::new(),
                target_path: cpath,
                status: "skipped".into(),
                reason: protection.unwrap_or_else(|| "Không thể ghi đè bản cài trong thư mục hệ thống/chỉ đọc (protected).".into()),
            });
            continue;
        }

        // AC108: Unmanaged target requires explicit one-time confirmation
        if (ownership == "unmanaged" || prior_owner.as_deref() != Some(t.skill_uuid.as_str()))
            && !t.confirm_unmanaged_overwrite
        {
            return Err(AppError::validation(format!(
                "Bản cài '{}' đang thuộc trạng thái chưa tiếp quản (unmanaged). Cần xác nhận ghi đè một lần rõ ràng trước khi cập nhật.",
                skill_name
            )));
        }

        if !target_dir.exists() {
            error_count += 1;
            rows.push(OperationRowResult {
                label: skill_name,
                agent: String::new(),
                scope: String::new(),
                target_path: cpath,
                status: "error".into(),
                reason: "Thư mục đích không còn tồn tại trên đĩa.".into(),
            });
            continue;
        }

        // AC107: Create durable pre-update backup BEFORE mutating target directory
        if reviewed.is_some(){verify_reviewed()?;}else{check_live_install(db, &target_dir, &t.physical_key, prior_owner.as_deref())?;}
        let backup_path = create_pre_update_backup(db, &uuid::Uuid::new_v4().to_string(), &slug, &target_dir)?;

        let parent = target_dir.parent().unwrap_or_else(|| Path::new("/"));
        let mutation = uuid::Uuid::new_v4().to_string();
        let stage_dir = parent.join(format!(".sm-swap-{mutation}"));
        begin_mutation(
            db,
            "swap",
            &mutation,
            &target_dir,
            &stage_dir,
            Some(&package_hash),
        )?;
        let _journal=JournalScope(db,mutation.clone());
        ops.mark_app_write(&stage_dir.to_string_lossy());
        let cas_pkg = cas.package_dir(&package_hash);

        let swap_res = copy_dir_safe(
            &cas_pkg,
            &stage_dir,
            MAX_PACKAGE_BYTES,
            MAX_PACKAGE_FILES,
            MAX_PACKAGE_DEPTH,
        )
            .and_then(|_| {
                let verified = inspect_package_dir(&stage_dir, false)?;
                if verified.package_hash != package_hash || !verified.safety_reasons.is_empty() || verified.validation_error.is_some() {
                    return Err(AppError::internal("Mã băm gói cập nhật không khớp sau khi chuẩn bị."));
                }
                Ok(())
            })
            .and_then(|_| {
                ops.mark_app_write(&target_dir.to_string_lossy());
                ops.mark_app_write(&stage_dir.to_string_lossy());
                if reviewed.is_some(){verify_reviewed()?;}else{check_live_install(db, &target_dir, &t.physical_key, prior_owner.as_deref())?;}
                if !db.conn.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE state='active' AND skill_uuid=?1 AND package_hash=?2)",params![t.skill_uuid,package_hash], |r| r.get::<_,bool>(0))? {return Err(AppError::validation("Nguồn cập nhật đã thay đổi."));}
                // APFS RENAME_SWAP: zero-window atomic replacement (AC25, AC107)
                atomic_swap_directories(&stage_dir, &target_dir)
            });

        match swap_res {
            Ok(()) => {
                // Verify target after swap; if somehow corrupt, swap back!
                let post_ok = inspect_package_dir(&target_dir, false)
                    .map(|i| i.package_hash == package_hash)
                    .unwrap_or(false);
                if !post_ok {
                    atomic_swap_directories(&stage_dir, &target_dir)?;
                    let _ = fs::remove_dir_all(&stage_dir);
                    error_count += 1;
                    rows.push(OperationRowResult {
                        label: skill_name,
                        agent: String::new(),
                        scope: String::new(),
                        target_path: cpath,
                        status: "error".into(),
                        reason: "Xác minh sau hoán đổi thất bại; đã khôi phục bản cũ nguyên vẹn.".into(),
                    });
                    continue;
                }
                let new_pkey = physical_key_for(&target_dir);
                let new_dev_ino = {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        fs::metadata(&target_dir)
                            .ok()
                            .map(|m| format!("{}:{}", m.dev(), m.ino()))
                            .unwrap_or_default()
                    }
                    #[cfg(not(unix))]
                    {
                        String::new()
                    }
                };
                let result = (|| -> AppResult<()> {
                    let mut conn = db.conn.lock().unwrap();
                    let tx = conn.transaction()?;
                    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state='active' AND package_hash=?2 AND revision=?3)",params![t.skill_uuid,package_hash,skill_revision],|r|r.get::<_,bool>(0))? {
                        return Err(AppError::revision_mismatch("Skill Thư viện đã đổi trong lúc cập nhật; đã khôi phục đích cũ."));
                    }
                    migrate_physical_key_tx(
                        &tx,
                        &t.physical_key,
                        &new_pkey,
                        &cpath,
                        &new_dev_ino,
                        Some(&package_hash),
                        Some(&t.skill_uuid),
                        &skill_name,
                        if reviewed.is_some(){"protected"}else{"managed"},
                        "present",
                        "same",
                        "valid",
                        &now,
                    )?;
                    super::source_policy::grant(&tx, &new_pkey, "managed")?;
                    tx.execute("UPDATE op_journal SET status='cleanup',ended_at=?1 WHERE operation_uuid=?2",params![now,mutation])?;
                    tx.commit()?;
                    Ok(())
                })();
                if let Err(e) = result {
                    atomic_swap_directories(&stage_dir, &target_dir)?;
                    fs::remove_dir_all(&stage_dir)?;
                    return Err(e);
                }
                if fs::remove_dir_all(&stage_dir).is_ok() {
                    db.conn.lock().unwrap().execute(
                        "UPDATE op_journal SET status='completed' WHERE operation_uuid=?1",
                        params![mutation],
                    )?;
                }
                ok_count += 1;
                lines.push(format!(
                    "Đã cập nhật {} (sao lưu tại {})",
                    skill_name,
                    backup_path.file_name().and_then(|f| f.to_str()).unwrap_or("backup.zip")
                ));
                rows.push(OperationRowResult {
                    label: skill_name,
                    agent: String::new(),
                    scope: String::new(),
                    target_path: cpath,
                    status: "updated".into(),
                    reason: format!("Đã cập nhật nguyên tử (đã lưu bản dự phòng: {}).", backup_path.display()),
                });
            }
            Err(e) => {
                if fs::remove_dir_all(&stage_dir).is_ok() || matches!(fs::symlink_metadata(&stage_dir),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {_journal.fail_settled()?;}
                error_count += 1;
                rows.push(OperationRowResult {
                    label: skill_name,
                    agent: String::new(),
                    scope: String::new(),
                    target_path: cpath,
                    status: "error".into(),
                    reason: e.message,
                });
            }
        }
    }

    let message = format!(
        "Đã cập nhật {} bản cài, bỏ qua {}, {} lỗi.",
        ok_count, skipped_count, error_count
    );
    db.append_log("update_conflict", "Cập nhật bản cài có xung đột", &message)?;

    Ok(OperationSummaryDto {
        operation_id: op_id,
        title: "Hoàn tất cập nhật bản cài".into(),
        message,
        ok_count,
        linked_count: 0,
        skipped_count,
        error_count,
        cancelled: false,
        rows,
        lines,
    })
}

/// Safely uninstalls verified installations (managed, adopted, one-time confirmed unmanaged, AND orphan installations after purge §22.3, AC108, AC111, AC114).
/// NEVER modifies or deletes the Library skill copy (Invariant #6).
pub fn uninstall_apply(
    db: &Database,
    ops: &OperationManager,
    targets: Vec<UninstallTargetInput>,
) -> AppResult<OperationSummaryDto> {
    let _dataset = ops.dataset_lock_sync.try_lock()
        .map_err(|_| AppError::validation("Đang thay đổi dữ liệu bản cài. Vui lòng thử lại."))?;
    if targets.is_empty() {
        return Err(AppError::validation("Vui lòng chọn ít nhất một bản cài để gỡ."));
    }

    let op_id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let mut rows = Vec::new();
    let mut lines = Vec::new();
    let mut ok_count = 0usize;
    let mut skipped_count = 0usize;
    let mut error_count = 0usize;

    for t in targets {
        let key_lock = ops.lock_for_physical_key_sync(&t.physical_key);
        let _guard = key_lock.lock().unwrap();

        let rec: Option<(String, String, String, Option<String>)> = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT canonical_path, ownership, owner_snapshot_name, owner_skill_uuid
                 FROM physical_installations WHERE physical_key = ?1",
                params![t.physical_key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
        };

        let Some((cpath, ownership, snap_name, owner_uuid)) = rec else {
            error_count += 1;
            rows.push(OperationRowResult {
                label: t.physical_key,
                agent: String::new(),
                scope: String::new(),
                target_path: String::new(),
                status: "error".into(),
                reason: "Không tìm thấy bản ghi bản cài đặt.".into(),
            });
            continue;
        };

        let target_dir = PathBuf::from(&cpath);
        let is_prot=ownership=="protected" || super::agents::live_path_guard(&target_dir).0;
        let protection = super::source_policy::protection_reason(&db.conn.lock().unwrap(), &t.physical_key, &target_dir, &ownership)?;
        if is_prot || protection.is_some() {
            skipped_count += 1;
            rows.push(OperationRowResult {
                label: snap_name,
                agent: String::new(),
                scope: String::new(),
                target_path: cpath,
                status: "skipped".into(),
                reason: protection.unwrap_or_else(|| "Không thể gỡ bản cài thuộc thư mục hệ thống/chỉ đọc (protected).".into()),
            });
            continue;
        }

        if ownership == "unmanaged" && !t.confirm_unmanaged {
            return Err(AppError::validation(format!(
                "Bản cài '{}' chưa được tiếp quản (unmanaged). Cần xác nhận gỡ bỏ một lần rõ ràng.",
                snap_name
            )));
        }

        let mutation = uuid::Uuid::new_v4().to_string();
        let pending = target_dir.with_file_name(format!(".skillhub-remove-{mutation}"));
        let mut moved = false;
        let _journal=JournalScope(db,mutation.clone());
        // Refuse removing symlinks blindly
        if target_dir.try_exists()? || target_dir.is_symlink() {
            let sym = fs::symlink_metadata(&target_dir)?;
            if sym.file_type().is_symlink() {
                skipped_count += 1;
                rows.push(OperationRowResult {
                    label: snap_name,
                    agent: String::new(),
                    scope: String::new(),
                    target_path: cpath,
                    status: "skipped".into(),
                    reason: "Không tự động xóa symlink bên ngoài.".into(),
                });
                continue;
            }
            ops.mark_app_write(&target_dir.to_string_lossy());
            check_live_install(db, &target_dir, &t.physical_key, owner_uuid.as_deref())?;
            create_pre_update_backup(db, &uuid::Uuid::new_v4().to_string(), "uninstall", &target_dir)?;
            check_live_install(db, &target_dir, &t.physical_key, owner_uuid.as_deref())?;
            begin_mutation(db, "remove", &mutation, &target_dir, &pending, None)?;
            ops.mark_app_write(&pending.to_string_lossy());
            if let Err(e) = atomic_publish_no_replace(&target_dir, &pending) {
                _journal.fail_settled()?;
                error_count += 1;
                rows.push(OperationRowResult {
                    label: snap_name,
                    agent: String::new(),
                    scope: String::new(),
                    target_path: cpath,
                    status: "error".into(),
                    reason: format!("Không thể xóa thư mục cài đặt: {}", e),
                });
                continue;
            }
            moved = true;
        }

        let result = (|| -> AppResult<()> {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            if target_dir.try_exists()? || target_dir.is_symlink() {
                return Err(AppError::validation("Đường dẫn đã được sử dụng lại. Hãy quét lại."));
            }
            super::source_registry::ensure(&tx)?;
            let changed = tx.execute(
                "UPDATE physical_installations SET presence='uninstalled', verified_at=?1
                 WHERE physical_key=?2 AND owner_skill_uuid IS ?3 AND canonical_path=?4 AND ownership=?5",
                params![now, t.physical_key, owner_uuid, cpath, ownership],
            )?;
            if changed != 1 {
                return Err(AppError::validation("Liên kết bản cài đã thay đổi."));
            }
            tx.execute(
                "DELETE FROM agent_consumers WHERE physical_key=?1",
                params![t.physical_key],
            )?;
            super::source_policy::forget(&tx, &t.physical_key)?;
            tx.execute(
                "UPDATE op_journal SET status='cleanup',ended_at=?1 WHERE operation_uuid=?2",
                params![now, mutation],
            )?;
            tx.commit()?;
            Ok(())
        })();
        if let Err(error) = result {
            if moved {
                atomic_publish_no_replace(&pending, &target_dir)?;
            }
            return Err(error);
        }
        if moved {
            if fs::remove_dir_all(&pending).is_ok() {
                db.conn.lock().unwrap().execute(
                    "UPDATE op_journal SET status='completed' WHERE operation_uuid=?1",
                    params![mutation],
                )?;
            }
        }

        ok_count += 1;
        let orphan_note = if owner_uuid.is_none() {
            " (bản cài mồ côi sau khi xóa vĩnh viễn)"
        } else {
            ""
        };
        lines.push(format!("Đã gỡ cài đặt {}{}", snap_name, orphan_note));
        rows.push(OperationRowResult {
            label: snap_name,
            agent: String::new(),
            scope: String::new(),
            target_path: cpath,
            status: "removed".into(),
            reason: format!("Đã gỡ khỏi AI Agent{}; bản trong Thư viện không bị ảnh hưởng.", orphan_note),
        });
    }

    let message = format!(
        "Đã gỡ {} bản cài đặt, bỏ qua {}, {} lỗi.",
        ok_count, skipped_count, error_count
    );
    db.append_log("uninstall", "Gỡ cài đặt khỏi AI Agent", &message)?;

    Ok(OperationSummaryDto {
        operation_id: op_id,
        title: "Hoàn tất gỡ cài đặt".into(),
        message,
        ok_count,
        linked_count: 0,
        skipped_count,
        error_count,
        cancelled: false,
        rows,
        lines,
    })
}

#[cfg(test)]
mod journal_regressions {
    use super::*;
    #[test]
    fn interrupted_swap_and_uninstall_restore_old_package() {
        for in_process in [false,true] {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(tmp.path()).unwrap();
        let parent = tmp.path().canonicalize().unwrap();
        let live = parent.join("sample");
        let id = uuid::Uuid::new_v4().to_string();
        let stage = parent.join(format!(".sm-swap-{id}"));
        for (dir, text) in [(&live, "old"), (&stage, "new")] {
            fs::create_dir(dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: sample\ndescription: test\n---\n{text}"),
            )
            .unwrap();
        }
        let new = inspect_package_dir(&stage, false).unwrap().package_hash;
        begin_mutation(&db, "swap", &id, &live, &stage, Some(&new)).unwrap();
        atomic_swap_directories(&stage, &live).unwrap();
        if in_process {drop(JournalScope(&db,id.clone()));}else{db.recover_interrupted_journal().unwrap();}
        super::super::linked_sources::require_settled_journal(&db).unwrap();
        assert!(!stage.exists());
        assert!(fs::read_to_string(live.join("SKILL.md"))
            .unwrap()
            .ends_with("old"));
        let id = uuid::Uuid::new_v4().to_string();
        let pending = parent.join(format!(".skillhub-remove-{id}"));
        begin_mutation(&db, "remove", &id, &live, &pending, None).unwrap();
        fs::rename(&live, &pending).unwrap();
        if in_process {drop(JournalScope(&db,id.clone()));}else{db.recover_interrupted_journal().unwrap();}
        super::super::linked_sources::require_settled_journal(&db).unwrap();
        assert!(live.is_dir() && !pending.exists());
        }
    }
}

#[cfg(test)]
mod replacement_regression {
    use super::*;
    use crate::services::{agents, library, scanner, transfer};

    #[test]
    fn unmanaged_replacement_checks_actual_owner_and_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Database::open(&tmp.path().join("db")).unwrap();
        let ops = OperationManager::new();
        let src = tmp.path().join("source/demo");
        let root = tmp.path().join("agent");
        let live = root.join("demo");
        for (dir, text) in [(&src, "library"), (&live, "outside")] {
            fs::create_dir_all(dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: demo\ndescription: QA\n---\n{text}"),
            )
            .unwrap();
        }
        let preview = transfer::import_inspect(&db, &[src.to_string_lossy().into_owned()]).unwrap();
        transfer::import_commit(
            &db,
            &preview.staging_id,
            crate::core::models::UNGROUPED_UUID,
            &preview.candidates,
            &[],
        )
        .unwrap();
        let sk = library::fetch_skills_by_state(&db, "active")
            .unwrap()
            .remove(0);
        let ag = agents::agent_save(
            &db,
            agents::AgentSaveInput {
                agent_uuid: None,
                display_name: "QA".into(),
                global_root: root.to_string_lossy().into_owned(),
                supports_project: false,
                project_subdir: None,
            },
        )
        .unwrap();
        let options = scanner::ScanStartOptions {
            agent_uuids: Some(vec![ag.agent_uuid]),
            include_projects: false,
            codex_config_override: None,
        };
        scanner::scan_start(&db, &ops, options, None).unwrap();
        let pi = agents::installations_list(&db).unwrap().remove(0);
        assert_eq!(pi.ownership, "unmanaged");
        assert!(pi.owner_skill_uuid.is_none());
        let apply = |yes| {
            update_conflict_apply(
                &db,
                &ops,
                UpdateConflictApplyRequest {
                    targets: vec![UpdateConflictTargetInput {
                        physical_key: pi.physical_key.clone(),
                        skill_uuid: sk.skill_uuid.clone(),
                        confirm_unmanaged_overwrite: yes,
                    }],
                },
            )
        };
        assert!(apply(false).is_err());
        assert!(fs::read_to_string(live.join("SKILL.md"))
            .unwrap()
            .ends_with("outside"));
        assert_eq!(apply(true).unwrap().ok_count, 1);
        assert_eq!(
            inspect_package_dir(&live, false).unwrap().package_hash,
            sk.package_hash
        );
        assert_eq!(
            agents::installations_list(&db).unwrap()[0]
                .owner_skill_uuid
                .as_ref(),
            Some(&sk.skill_uuid)
        );
    }
}
