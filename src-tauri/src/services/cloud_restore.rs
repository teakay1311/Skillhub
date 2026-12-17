use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::fs_atomic::expand_user_path;
use crate::core::models::{
    DeviceProfileDto, DeviceProfileRecordDto, InstallPlanDto, OperationSummaryDto,
};
use crate::core::ops::{CancelHandle, OperationManager};
use crate::services::installer::{
    install_apply_pairs, install_plan_pairs, InstallTargetSpec,
};
use crate::services::oauth::hostname_fallback;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudRestoreRequest {
    pub source_device_uuid: String,
    pub selected_skill_uuids: Vec<String>,
    /// Map from remote `adapter_key` (including `custom:<uuid>`) -> local `agent_uuid`
    pub agent_mappings: HashMap<String, String>,
    /// Map from remote `project_uuid` -> local absolute project path (canonicalized, must be unique per project_uuid! AC53)
    pub project_mappings: HashMap<String, String>,
    #[serde(default)]
    pub include_project_scope: bool,
    /// Optional filter of enabled local built-in agent UUIDs or adapter_keys (None = all built-in agents enabled).
    #[serde(default)]
    pub selected_agents: Option<Vec<String>>,
}

/// Builds a strictly path-free device profile snapshot of the current machine's active installations (§9.5, AC51).
/// ZERO local filesystem paths are ever included!
pub fn build_current_device_profile(db: &Database) -> AppResult<DeviceProfileDto> {
    let device_uuid = match db.get_meta("local_device_uuid")? {
        Some(id) if !id.is_empty() => id,
        _ => {
            let id = uuid::Uuid::new_v4().to_string();
            db.set_meta("local_device_uuid", &id)?;
            id
        }
    };
    let device_name = db
        .get_meta("local_device_name")?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(hostname_fallback);

    let conn = db.conn.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT s.skill_uuid, s.display_name, COALESCE(s.package_hash, ''),
                a.adapter_key, a.display_name, a.is_custom, a.agent_uuid,
                ac.scope, ac.project_uuid, p.display_name
         FROM agent_consumers ac
         JOIN physical_installations pi ON pi.physical_key = ac.physical_key
         JOIN skills s ON s.skill_uuid = pi.owner_skill_uuid
         JOIN agents a ON a.agent_uuid = ac.agent_uuid
         LEFT JOIN projects p ON p.project_uuid = ac.project_uuid
         WHERE pi.presence = 'present' AND ac.availability!='unknown' AND s.state = 'active' AND pi.ownership IN ('managed','adopted')
         ORDER BY s.display_name ASC, a.display_name ASC",
    )?;

    let records: Vec<DeviceProfileRecordDto> = stmt
        .query_map([], |r| {
            let is_custom = r.get::<_, i64>(5)? != 0;
            let agent_uuid: String = r.get(6)?;
            Ok(DeviceProfileRecordDto {
                skill_uuid: r.get(0)?,
                skill_name: r.get(1)?,
                package_hash: r.get(2)?,
                adapter_key: r.get(3)?,
                agent_display_name: r.get(4)?,
                custom_agent_uuid: if is_custom { Some(agent_uuid) } else { None },
                scope: r.get(7)?,
                project_uuid: r.get(8)?,
                project_name: r.get(9)?, // Logical name ONLY, never canonical_path!
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(DeviceProfileDto {
        device_uuid,
        display_name: device_name,
        is_current: true,
        records,
        updated_at: Utc::now().to_rfc3339(),
        deleted_at: None,
    })
}

/// Lists all active synced device profiles for the active Google account (plus current machine).
pub fn device_profiles_list(db: &Database) -> AppResult<Vec<DeviceProfileDto>> {
    let sub = db.get_meta("active_sync_account_sub")?.unwrap_or_default();
    let mut out = Vec::new();
    let current = build_current_device_profile(db)?;
    let current_id = current.device_uuid.clone();

    if !sub.is_empty() {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT device_uuid, display_name, is_current, records_json, updated_at
             FROM sync_device_profiles
             WHERE account_sub = ?1 AND deleted_at IS NULL
             ORDER BY is_current DESC, updated_at DESC",
        )?;
        let rows = stmt.query_map(params![sub], |r| {
            let rec_json: String = r.get(3)?;
            let records: Vec<DeviceProfileRecordDto> =
                serde_json::from_str(&rec_json).unwrap_or_default();
            let duuid: String = r.get(0)?;
            Ok(DeviceProfileDto {
                is_current: duuid == current_id,
                device_uuid: duuid,
                display_name: r.get(1)?,
                records,
                updated_at: r.get(4)?,
                deleted_at: None,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }

    out.retain(|d| d.device_uuid != current_id);
    out.insert(0, current);
    Ok(out)
}

pub fn device_profile_rename(
    db: &Database,
    device_uuid: &str,
    new_name: &str,
) -> AppResult<()> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return Err(AppError::validation_field(
            "device_name",
            "Tên thiết bị phải từ 1 đến 64 ký tự.",
        ));
    }
    let current_id = db.get_meta("local_device_uuid")?.unwrap_or_default();
    if device_uuid == current_id {
        db.set_meta("local_device_name", trimmed)?;
    }
    let sub = db.get_meta("active_sync_account_sub")?.unwrap_or_default();
    if !sub.is_empty() {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "UPDATE sync_device_profiles SET display_name = ?1, updated_at = ?2 WHERE account_sub = ?3 AND device_uuid = ?4",
            params![trimmed, Utc::now().to_rfc3339(), sub, device_uuid],
        )?;
        if device_uuid == current_id {
            conn.execute(
                "UPDATE sync_accounts SET device_name = ?1, dirty_pending = 1 WHERE account_sub = ?2",
                params![trimmed, sub],
            )?;
        }
    }
    Ok(())
}

pub fn device_profile_remove(db: &Database, device_uuid: &str) -> AppResult<()> {
    let current_id = db.get_meta("local_device_uuid")?.unwrap_or_default();
    if device_uuid == current_id {
        return Err(AppError::validation(
            "Không thể xóa hồ sơ của thiết bị hiện tại.",
        ));
    }
    let sub = db.get_meta("active_sync_account_sub")?.unwrap_or_default();
    if sub.is_empty() {
        return Err(AppError::not_found("Chưa đăng nhập tài khoản đồng bộ."));
    }
    let conn = db.conn.lock().unwrap();
    let changed = conn.execute(
        "UPDATE sync_device_profiles SET deleted_at = ?1 WHERE account_sub = ?2 AND device_uuid = ?3",
        params![Utc::now().to_rfc3339(), sub, device_uuid],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("Không tìm thấy hồ sơ thiết bị để xóa."));
    }
    conn.execute(
        "UPDATE sync_accounts SET dirty_pending = 1 WHERE account_sub = ?1",
        params![sub],
    )?;
    Ok(())
}

/// Validates cross-device restore mappings (GAP-20 custom agent lock, AC53 canonical duplicate project path rejection)
/// and produces an `InstallPlanDto` via the SHARED live-preflight exact-pair `installer::install_plan_pairs`!
pub fn cloud_restore_plan(
    db: &Database,
    request: &CloudRestoreRequest,
) -> AppResult<InstallPlanDto> {
    let pairs = resolve_restore_targets(db, request)?;
    install_plan_pairs(db, &pairs)
}

/// Executes cross-device restore via the SHARED atomic exact-pair `installer::install_apply_pairs` (§9.5, AC52-AC55, AC106).
pub fn cloud_restore_apply(
    db: &Database,
    ops: &OperationManager,
    request: &CloudRestoreRequest,
    cancel: Option<&CancelHandle>,
) -> AppResult<OperationSummaryDto> {
    let pairs = resolve_restore_targets(db, request)?;
    install_apply_pairs(db, ops, &pairs, cancel)
}

pub(crate) fn apply_reviewed_restore(
    db: &Database,
    ops: &OperationManager,
    request: &CloudRestoreRequest,
    cancel: Option<&CancelHandle>,
    plan_id: &str,
) -> AppResult<OperationSummaryDto> {
    let pairs = resolve_restore_targets(db, request)?;
    super::installer::apply_reviewed_pairs(db, ops, &pairs, cancel, Some(plan_id))
}

fn resolve_restore_targets(
    db: &Database,
    request: &CloudRestoreRequest,
) -> AppResult<Vec<(String, InstallTargetSpec)>> {
    let profiles = device_profiles_list(db)?;
    let source = profiles
        .into_iter()
        .find(|p| p.device_uuid == request.source_device_uuid)
        .ok_or_else(|| AppError::not_found("Không tìm thấy hồ sơ thiết bị nguồn để khôi phục."))?;

    if request.selected_skill_uuids.is_empty() {
        return Err(AppError::validation("Hãy chọn Skill cần khôi phục."));
    }
    // AC53: Reject duplicate canonical local paths mapped to two DIFFERENT remote project_uuids!
    let mut seen_canon_projects: HashMap<String, String> = HashMap::new();
    for (proj_uuid, raw_local_path) in &request.project_mappings {
        if raw_local_path.trim().is_empty() {
            continue;
        }
        let expanded = expand_user_path(raw_local_path.trim())?;
        if !expanded.is_absolute() || !expanded.is_dir() {
            return Err(AppError::validation_field(
                "project_mappings",
                "Hãy chọn thư mục Project hiện có.",
            ));
        }
        let canon =
            crate::core::validation::normalize_key(&expanded.canonicalize()?.to_string_lossy());
        if let Some(prev_proj_uuid) = seen_canon_projects.get(&canon) {
            if prev_proj_uuid != proj_uuid {
                return Err(AppError::validation_field(
                    "project_mappings",
                    format!(
                        "Hai Project khác nhau từ thiết bị cũ không thể ánh xạ vào cùng một thư mục cục bộ '{}'.",
                        canon
                    ),
                ));
            }
        }
        seen_canon_projects.insert(canon, proj_uuid.clone());
    }

    // Load local agents by adapter_key for built-in auto-matching
    let local_by_adapter: HashMap<String, String> = {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT adapter_key, agent_uuid FROM agents")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(Result::ok)
            .collect();
        rows
    };

    let selected_set: HashSet<String> = request.selected_skill_uuids.iter().cloned().collect();
    let enabled_builtin_agents: Option<HashSet<String>> = request
        .selected_agents
        .as_ref()
        .map(|list| list.iter().cloned().collect());
    let mut pairs: Vec<(String, InstallTargetSpec)> = Vec::new();
    let mut seen_pair: HashSet<(String, String, String, Option<String>)> = HashSet::new();

    for rec in &source.records {
        if !selected_set.contains(&rec.skill_uuid) {
            continue;
        }
        if rec.scope == "Project" && !request.include_project_scope {
            continue;
        }

        // High #3b: Blank / unmapped Project is skipped cleanly ("bỏ trống để bỏ qua")
        let project_path = if rec.scope == "Project" {
            let p_uuid = rec.project_uuid.as_deref().unwrap_or("");
            let Some(mapped) = request
                .project_mappings
                .get(p_uuid)
                .map(String::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            Some(
                expand_user_path(mapped)?
                    .canonicalize()?
                    .to_string_lossy()
                    .into_owned(),
            )
        } else {
            None
        };

        // GAP-20: Custom agent from remote device is LOCKED unless explicitly mapped to a local agent!
        let local_agent_uuid = if rec.adapter_key.starts_with("custom:") {
            match request.agent_mappings.get(&rec.adapter_key) {
                Some(mapped) if !mapped.trim().is_empty() => mapped.clone(),
                _ => {
                    return Err(AppError::validation(format!(
                        "AI Agent tùy chỉnh '{}' từ thiết bị cũ cần được ánh xạ sang một AI Agent trên máy này trước khi tiếp tục.",
                        rec.agent_display_name
                    )));
                }
            }
        } else {
            let resolved = request
                .agent_mappings
                .get(&rec.adapter_key)
                .cloned()
                .or_else(|| local_by_adapter.get(&rec.adapter_key).cloned())
                .ok_or_else(|| {
                    AppError::validation(format!(
                        "Không tìm thấy AI Agent tương ứng với '{}' trên máy này.",
                        rec.agent_display_name
                    ))
                })?;
            // High #3c: Respect selected_agents toggle strictly for built-in (non-custom) agents
            if let Some(ref enabled) = enabled_builtin_agents {
                if !enabled.contains(&resolved) && !enabled.contains(&rec.adapter_key) {
                    continue;
                }
            }
            resolved
        };

        // Verify skill exists locally in Library
        let exists_local: bool = {
            let conn = db.conn.lock().unwrap();
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid = ?1 AND state = 'active')",
                params![rec.skill_uuid],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v != 0)
            .unwrap_or(false)
        };
        if !exists_local {
            continue;
        }

        let key = (
            rec.skill_uuid.clone(),
            local_agent_uuid.clone(),
            rec.scope.clone(),
            project_path.clone(),
        );
        if seen_pair.insert(key) {
            pairs.push((
                rec.skill_uuid.clone(),
                InstallTargetSpec {
                    agent_uuid: local_agent_uuid,
                    scope: rec.scope.clone(),
                    project_path,
                },
            ));
        }
    }

    if pairs.is_empty() {
        return Err(AppError::validation(
            "Không có mục nào sẵn sàng để khôi phục (hãy đảm bảo Skill đã được đồng bộ về Thư viện và đã chọn ít nhất một Agent/Project đích).",
        ));
    }

    Ok(pairs)
}
