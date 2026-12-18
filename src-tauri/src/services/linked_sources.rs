//! Explicit, local, content-bound permission for a single linked-source operation.
//! Normal installation policy remains protected; a preview never creates a write grant.
use super::{agents, source_policy::SourceBinding};
use crate::core::{
    cas::inspect_package_dir,
    db::Database,
    error::{AppError, AppResult},
    fs_atomic::physical_key_for,
    models::UNGROUPED_UUID,
    ops::OperationManager,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceRequest {
    pub workspace_uuid: String,
    pub physical_key: String,
    pub action: String,
    pub source_entry_id: Option<String>,
    pub skill_uuid: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceEntry {
    pub source_entry_id: String,
    pub path: String,
    pub agent_uuid: String,
    pub agent: String,
    pub is_symlink: bool,
    pub read_only: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourcePreview {
    pub request: SourceRequest,
    pub plan_id: String,
    pub target: String,
    pub old_hash: String,
    pub new_hash: Option<String>,
    pub owner_skill_uuid: Option<String>,
    pub adopt_skill_uuid: Option<String>,
    pub entries: Vec<SourceEntry>,
    pub affected_agents: Vec<String>,
    pub can_adopt: bool,
    pub can_update: bool,
    pub can_unlink: bool,
    pub blocked_reason: Option<String>,
    pub selected_agent_still_available: bool,
}
pub(crate) fn entry_id(s: &SourceBinding) -> String {
    hex::encode(Sha256::digest(
        serde_json::to_vec(&(s.root(), &s.entry_path)).unwrap_or_default(),
    ))
}
fn stale() -> AppError {
    AppError::revision_mismatch(
        "Nguồn hoặc quyền truy cập đã thay đổi. Hãy xem lại kế hoạch thao tác.",
    )
}

pub fn preview(
    db: &Database,
    ops: &OperationManager,
    mut request: SourceRequest,
) -> AppResult<SourcePreview> {
    if !matches!(request.action.as_str(), "adopt" | "update" | "unlink_alias") {
        return Err(AppError::validation("Thao tác nguồn không hợp lệ."));
    }
    if db.get_meta("workspace_uuid")?.as_deref() != Some(request.workspace_uuid.as_str()) {
        return Err(stale());
    }
    let (path, owner, observed, roots, mut sources, unresolved, consumer_rows, skill) = {
        let conn = db.conn.lock().unwrap();
        let (path,owner,observed):(String,Option<String>,Option<String>)=conn.query_row("SELECT canonical_path,owner_skill_uuid,observed_hash FROM physical_installations WHERE physical_key=?1 AND presence='present'",[&request.physical_key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
        let roots = agents::authorized_roots(&conn, None, true)?;
        let (sources, unresolved) = super::source_policy::known_contexts(&conn)?;
        let sources = sources
            .into_iter()
            .filter(|s| s.physical_key == request.physical_key)
            .collect::<Vec<_>>();
        let mut stmt=conn.prepare("SELECT ac.agent_uuid,a.display_name,ac.scope,ac.project_uuid,ac.availability FROM agent_consumers ac JOIN agents a ON a.agent_uuid=ac.agent_uuid WHERE ac.physical_key=?1 ORDER BY ac.agent_uuid,ac.scope,ac.project_uuid")?;
        let consumers = stmt
            .query_map([&request.physical_key], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let skill = if let Some(id) = request.skill_uuid.as_ref().or(owner.as_ref()) {
            conn.query_row("SELECT skill_uuid,package_hash,revision FROM skills WHERE skill_uuid=?1 AND state='active'",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?))).optional()?
        } else {
            None
        };
        (
            PathBuf::from(path),
            owner,
            observed,
            roots,
            sources,
            unresolved,
            consumers,
            skill,
        )
    };
    let context=super::source_policy::ContextIndex::with_history(&db.conn.lock().unwrap(),&roots,&sources)?;
    let pending={let conn=db.conn.lock().unwrap();let requirements=super::scan_cache::current(&conn)?;
        roots.iter().any(|r|sources.iter().any(|s|s.root()==super::source_policy::RootIdentity::from(r)) && super::scan_cache::root_pending(&requirements,r))};
    sources.sort_by_key(entry_id);
    sources.dedup_by_key(|s| entry_id(s));
    let identities = sources
        .iter()
        .map(|s| {
            let p = s.entry_path.as_ref();
            let meta = p
                .and_then(|p| fs::symlink_metadata(p).ok())
                .map(|m| (m.dev(), m.ino(), m.mode()));
            let link = p.and_then(|p| fs::read_link(p).ok());
            (s, meta, link)
        })
        .collect::<Vec<_>>();
    let active: Vec<_> = sources
        .iter()
        .filter(|s| s.live() && roots.iter().any(|r| s.matches(r)))
        .collect();
    let direct = !pending && active.iter().any(|s| {
        !s.is_symlink
            && !s.read_only
            && s.entry_path.as_ref() == Some(&path)
            && !context.root_protected(&s.root()) && !agents::live_path_guard(&s.root_path).0
    });
    // Metadata-only aliases outside authorized direct roots must never cause a package read.
    let package = if direct {
        Some(inspect_package_dir(&path, false)?)
    } else {
        None
    };
    let hash = package
        .as_ref()
        .map(|p| p.package_hash.clone())
        .unwrap_or_else(|| observed.clone().unwrap_or_default());
    let mut reason = None;
    if physical_key_for(&path) != request.physical_key
        || path.canonicalize().ok().as_ref() != Some(&path)
        || path.is_symlink()
        || observed.as_deref() != Some(hash.as_str())
    {
        reason = Some("Nguồn đã thay đổi; cần quét lại.".into());
    }
    if package
        .as_ref()
        .is_some_and(|p| p.validation_error.is_some() || !p.safety_reasons.is_empty())
    {
        reason =
            Some("Nguồn không hợp lệ hoặc có dữ liệu nhạy cảm. Hãy sửa nguồn và quét lại.".into());
    }
    let safe_context = direct
        && !context.namespace_protected(&path,&sources) && !agents::live_path_guard(&path).0
        && !unresolved.iter().any(|(_, p)| p == &path)
        && sources.iter().all(|s| {
            !s.live()
                || (roots.iter().any(|r| s.matches(r))
                    && !s.read_only
                    && !context.root_protected(&s.root()) && !agents::live_path_guard(&s.root_path).0)
        });
    if !safe_context {
        reason=Some("Cần một nguồn cá nhân trực tiếp đã cấp quyền; nguồn hệ thống/chỉ đọc hoặc root chưa xác minh vẫn bị chặn.".into());
    }
    let matches = {
        let conn = db.conn.lock().unwrap();
        let mut stmt=conn.prepare("SELECT skill_uuid,revision FROM skills WHERE package_hash=?1 AND state='active' ORDER BY skill_uuid")?;
        let rows = stmt
            .query_map([&hash], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    if owner.is_none() && matches.len() > 1 {
        reason = Some(
            "Có nhiều Skill Thư viện cùng nội dung. Hãy xử lý trùng trước khi tiếp quản.".into(),
        );
    }
    let adopt_skill_uuid = matches
        .first()
        .map(|m| m.0.clone())
        .filter(|_| matches.len() == 1);
    let can_adopt = reason.is_none();
    let can_update = can_adopt && skill.is_some() && owner.as_ref() == skill.as_ref().map(|s| &s.0);
    let selected = request
        .source_entry_id
        .as_ref()
        .and_then(|id| active.iter().find(|s| entry_id(s) == *id).copied());
    let mut can_unlink = false;
    let mut still = false;
    if let Some(selected) = selected {
        if !pending && selected.is_symlink
            && !selected.read_only
            && !context.root_protected(&selected.root()) && !agents::live_path_guard(&selected.root_path).0
        {
            let remaining: Vec<_> = active
                .iter()
                .copied()
                .filter(|s| s.entry_path != selected.entry_path)
                .collect();
            let has_route = |aid: &str, scope: &str, project: &Option<String>| {
                remaining
                    .iter()
                    .any(|s| s.agent_uuid == aid && s.scope == scope && &s.project_uuid == project)
            };
            still = has_route(
                &selected.agent_uuid,
                &selected.scope,
                &selected.project_uuid,
            );
            can_unlink = !consumer_rows.iter().any(|(aid, _, scope, project, _)| {
                aid != &selected.agent_uuid && !has_route(aid, scope, project)
            });
        }
    }
    let entries = active
        .iter()
        .map(|s| SourceEntry {
            source_entry_id: entry_id(s),
            path: s
                .entry_path
                .as_ref()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            agent_uuid: s.agent_uuid.clone(),
            agent: consumer_rows
                .iter()
                .find(|(aid, ..)| aid == &s.agent_uuid)
                .map(|(_, name, ..)| name.clone())
                .unwrap_or_else(|| s.agent_uuid.clone()),
            is_symlink: s.is_symlink,
            read_only: s.read_only,
        })
        .collect();
    let mut affected_agents = consumer_rows
        .iter()
        .map(|(_, n, ..)| n.clone())
        .collect::<Vec<_>>();
    affected_agents.sort();
    affected_agents.dedup();
    let new_hash = skill.as_ref().map(|s| s.1.clone());
    let root_values = roots
        .iter()
        .map(|r| {
            serde_json::json!([
                r.agent_uuid,
                r.path,
                r.scope,
                r.project_uuid,
                r.read_only,
                r.root_uuid
            ])
        })
        .collect::<Vec<_>>();
    if request.skill_uuid.is_none() { request.skill_uuid=owner.clone(); }
    let data = serde_json::to_vec(&(
        &request,
        ops.generation(),
        db.root_path(),
        &owner,
        &observed,
        &hash,
        &identities,
        &consumer_rows,
        &skill,
        &matches,
        root_values,
    ))?;
    let plan_id = hex::encode(Sha256::digest(data));
    Ok(SourcePreview {
        request,
        plan_id,
        target: path.to_string_lossy().into_owned(),
        old_hash: hash,
        new_hash,
        owner_skill_uuid: owner,
        adopt_skill_uuid,
        entries,
        affected_agents,
        can_adopt,
        can_update,
        can_unlink,
        blocked_reason: reason,
        selected_agent_still_available: still,
    })
}

pub fn validate(
    db: &Database,
    ops: &OperationManager,
    request: &SourceRequest,
    plan_id: &str,
) -> AppResult<SourcePreview> {
    let p = preview(db, ops, request.clone())?;
    if p.plan_id != plan_id {
        return Err(stale());
    }
    Ok(p)
}

pub fn adopt(
    db: &Database,
    ops: &OperationManager,
    request: SourceRequest,
    plan_id: &str,
) -> AppResult<String> {
    let _dataset = ops.dataset_lock_sync.try_lock().map_err(|_| stale())?;
    let lock = ops.lock_for_physical_key_sync(&request.physical_key);
    let _target = lock.lock().unwrap();
    let p = validate(db, ops, &request, plan_id)?;
    if !p.can_adopt || request.action != "adopt" {
        return Err(AppError::validation(
            p.blocked_reason
                .unwrap_or_else(|| "Không thể nhập nguồn này.".into()),
        ));
    }
    if let Some(owner) = p.owner_skill_uuid {
        if db.conn.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM skills WHERE skill_uuid=?1 AND state='active')",
            [&owner],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(owner);
        }
        return Err(AppError::validation(
            "Skill chủ đã ở Thùng rác hoặc bị xóa. Hãy xử lý chủ hiện tại trước.",
        ));
    }
    let stored = db.cas()?.store_safe_package(Path::new(&p.target), false)?;
    if stored.package_hash != p.old_hash
        || stored.validation_error.is_some()
        || !stored.safety_reasons.is_empty()
    {
        return Err(stale());
    }
    validate(db, ops, &request, plan_id)?;
    let parsed = stored.parsed.as_ref().ok_or_else(stale)?;
    let now = chrono::Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;
    let current = {
        let mut stmt=tx.prepare("SELECT skill_uuid FROM skills WHERE package_hash=?1 AND state='active' ORDER BY skill_uuid")?;
        let rows = stmt
            .query_map([&stored.package_hash], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    if current.len() > 1 || current.first() != p.adopt_skill_uuid.as_ref() {
        return Err(stale());
    }
    let id = if let Some(id) = &p.adopt_skill_uuid {
        id.clone()
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        super::library::store_package_metadata_tx(&tx, &stored)?;
        tx.execute("INSERT INTO skills(skill_uuid,display_name,group_uuid,slug,package_hash,revision,state,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,1,'active',?6,?6)",params![id,parsed.name,UNGROUPED_UUID,parsed.name,stored.package_hash,now])?;
        Database::upsert_skill_fts(
            &tx,
            &id,
            &parsed.name,
            &parsed.description,
            &stored.skill_md_text,
            true,
        )?;
        id
    };
    let chosen_name:String=tx.query_row("SELECT display_name FROM skills WHERE skill_uuid=?1 AND state='active'",[&id],|r|r.get(0))?;
    let count=tx.execute("UPDATE physical_installations SET owner_skill_uuid=?1,owner_snapshot_name=?2,integrity='same',verified_at=?3 WHERE physical_key=?4 AND owner_skill_uuid IS NULL AND observed_hash=?5",params![id,chosen_name,now,request.physical_key,p.old_hash])?;
    if count != 1 {
        return Err(stale());
    }
    super::source_policy::grant(&tx, &request.physical_key, "adopted")?;
    tx.execute("INSERT INTO app_meta(key,value) VALUES('needs_rescan','1') ON CONFLICT(key) DO UPDATE SET value='1'",[])?;
    tx.commit()?;
    drop(conn);
    db.append_log(
        "linked_adopt",
        "Đã lưu nguồn liên kết vào Thư viện",
        &p.target,
    )?;
    Ok(id)
}

// A symlink is detached by renaming only its directory entry; the target is never removed.
pub fn unlink(
    db: &Database,
    ops: &OperationManager,
    request: SourceRequest,
    plan_id: &str,
) -> AppResult<SourcePreview> {
    let _dataset = ops.dataset_lock_sync.try_lock().map_err(|_| stale())?;
    let lock = ops.lock_for_physical_key_sync(&request.physical_key);
    let _target = lock.lock().unwrap();
    let p = validate(db, ops, &request, plan_id)?;
    if request.action != "unlink_alias" || !p.can_unlink {
        return Err(AppError::validation("Không thể gỡ liên kết: Agent khác còn phụ thuộc vào đường dẫn này hoặc nguồn chưa được cấp quyền."));
    }
    let selected = p
        .entries
        .iter()
        .find(|s| Some(&s.source_entry_id) == request.source_entry_id.as_ref())
        .ok_or_else(stale)?;
    let path = PathBuf::from(&selected.path);
    let id = uuid::Uuid::new_v4().to_string();
    let stage = path
        .parent()
        .ok_or_else(stale)?
        .join(format!(".skillhub-unlink-{id}"));
    let metadata = fs::symlink_metadata(&path)?;
    let payload = serde_json::json!({"workspace_uuid":request.workspace_uuid,"target":path,"link":fs::read_link(&path)?,"dev":metadata.dev(),"ino":metadata.ino()});
    validate(db, ops, &request, plan_id)?;
    db.conn.lock().unwrap().execute("INSERT INTO op_journal(operation_uuid,op_type,status,staging_path,payload_json,started_at) VALUES(?1,'unlink_alias_v1','running',?2,?3,?4)",params![id,stage.to_string_lossy(),payload.to_string(),chrono::Utc::now().to_rfc3339()])?;
    let _journal=super::installer::JournalScope(db,id.clone());
    ops.mark_app_write(&path.to_string_lossy());
    ops.mark_app_write(&stage.to_string_lossy());
    if let Err(error)=fs::rename(&path,&stage) {_journal.fail_settled()?;return Err(error.into());}
    fs::File::open(path.parent().ok_or_else(stale)?)?.sync_all()?;
    let result = (|| -> AppResult<()> {
        if !matches_alias(&stage, &payload) {
            return Err(stale());
        }
        let mut conn = db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let remaining = super::source_registry::bindings(&tx)?
            .into_iter()
            .filter(|s| {
                s.physical_key == request.physical_key
                    && s.entry_path.as_ref() != Some(&path)
                    && s.live()
            })
            .collect::<Vec<_>>();
        let mut stmt = tx.prepare(
            "SELECT agent_uuid,scope,project_uuid FROM agent_consumers WHERE physical_key=?1",
        )?;
        let consumers = stmt
            .query_map([&request.physical_key], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        for (aid, scope, project) in consumers {
            if !remaining
                .iter()
                .any(|s| s.agent_uuid == aid && s.scope == scope && s.project_uuid == project)
            {
                tx.execute("DELETE FROM agent_consumers WHERE physical_key=?1 AND agent_uuid=?2 AND scope=?3 AND project_uuid IS ?4",params![request.physical_key,aid,scope,project])?;
            }
        }
        super::source_registry::remove_entry(&tx, &path)?;
        super::source_policy::remove_entry(&tx, &request.physical_key, &path)?;
        tx.execute("INSERT INTO app_meta(key,value) VALUES('needs_rescan','1') ON CONFLICT(key) DO UPDATE SET value='1'",[])?;
        tx.execute(
            "UPDATE op_journal SET status='cleanup' WHERE operation_uuid=?1",
            [&id],
        )?;
        tx.commit()?;
        Ok(())
    })();
    if let Err(e) = result {
        if fs::symlink_metadata(&path).is_err() && matches_alias(&stage, &payload) {
            if fs::rename(&stage,&path).is_ok() {_journal.fail_settled()?;}
        }
        return Err(e);
    }
    if matches_alias(&stage, &payload) {
        fs::remove_file(&stage)?;
    }
    db.conn.lock().unwrap().execute(
        "UPDATE op_journal SET status='completed',ended_at=?2 WHERE operation_uuid=?1",
        params![id, chrono::Utc::now().to_rfc3339()],
    )?;
    db.append_log("unlink_alias", "Đã gỡ riêng liên kết Agent", &selected.path)?;
    Ok(p)
}
fn matches_alias(path: &Path, p: &serde_json::Value) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_type().is_symlink()
            && Some(m.dev()) == p["dev"].as_u64()
            && Some(m.ino()) == p["ino"].as_u64()
    }) && fs::read_link(path).ok().as_deref() == p["link"].as_str().map(Path::new)
}
pub(crate) fn recover(id: &str, status: &str, stage: &Path, payload: &str) -> AppResult<()> {
    let p: serde_json::Value = serde_json::from_str(payload)?;
    let target = Path::new(p["target"].as_str().ok_or_else(stale)?);
    if !target.is_absolute()
        || stage.parent() != target.parent()
        || stage.file_name().and_then(|n| n.to_str())
            != Some(format!(".skillhub-unlink-{id}").as_str())
    {
        return Err(stale());
    }
    if fs::symlink_metadata(stage).is_err() {
        return if status == "cleanup" || matches_alias(target, &p) {
            Ok(())
        } else {
            Err(stale())
        };
    }
    if !matches_alias(stage, &p) {
        return Err(stale());
    }
    if status == "cleanup" {
        fs::remove_file(stage)?;
    } else if fs::symlink_metadata(target).is_err() {
        fs::rename(stage, target)?;
    } else {
        return Err(stale());
    }
    Ok(())
}

pub(crate) fn require_settled_journal(db:&Database)->AppResult<()> {
    let pending=db.conn.lock().unwrap().prepare("SELECT 1 FROM op_journal WHERE op_type='unlink_alias_v1' AND status IN ('running','cleanup','needs_review')")?.exists([])?;
    if pending{Err(AppError::validation("Có liên kết đang chờ phục hồi hoặc kiểm tra. Hãy giữ bản dự phòng và xử lý nhật ký liên kết trước khi chuyển hoặc khôi phục thư viện."))}else{Ok(())}
}
