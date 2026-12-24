use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::models::{
    AgentDto, AppBootstrapDto, CatalogEntryDto, CatalogRepoDto, ConflictBackupDto,
    DeviceProfileDto, EditorDraftDto, FilePreviewDto, FileTreeEntryDto, GroupDto,
    ImportCandidateDto, ImportInspectDto, InstallPlanDto, InstallRecordDto, LogEntryDto,
    OperationSummaryDto, ScanRootDto, ScanRunResultDto, SkillDto, SyncStatusDto,
};
use crate::core::ops::OperationManager;
use crate::services::agents::{
    agent_delete as svc_agent_delete,
    agents_list as svc_agents_list, installations_list as svc_installations_list,
    scan_root_add as svc_scan_root_add, scan_root_remove as svc_scan_root_remove,
    scan_roots_list as svc_scan_roots_list, AgentSaveInput,
};
use crate::services::cloud_restore::{
    cloud_restore_plan as svc_cloud_restore_plan,
    device_profile_remove as svc_device_profile_remove,
    device_profile_rename as svc_device_profile_rename,
    device_profiles_list as svc_device_profiles_list, CloudRestoreRequest,
};
use crate::services::cloud_sync::{
    sync_status as svc_sync_status,
    sync_delete_cloud_data as svc_sync_delete_cloud_data,
    sync_delete_conflict_backup as svc_sync_delete_conflict_backup,
    sync_first_setup as svc_sync_first_setup,
    sync_list_conflict_backups as svc_sync_list_conflict_backups, sync_now as svc_sync_now,
    sync_now_with_mode, sync_restore_conflict_backup as svc_sync_restore_conflict_backup,
    sync_set_settings as svc_sync_set_settings, ReviewedChoice, SyncNowOutcome,
};
use crate::services::installer::{
    install_apply as svc_install_apply, install_plan as svc_install_plan,
    uninstall_apply as svc_uninstall_apply, update_conflict_apply as svc_update_conflict_apply,
    InstallApplyRequest, InstallPlanRequest, UninstallTargetInput, UpdateConflictApplyRequest,
};
use crate::services::library::{
    delete_group as svc_delete_group, delete_skills_to_trash as svc_delete_skills_to_trash,
    editor_open as svc_editor_open,
    fetch_skills_by_state, get_pending_recovery_draft, get_skill_by_uuid,
    list_groups as svc_list_groups, list_skill_files as svc_list_skill_files,
    list_skills_filtered as svc_list_skills_filtered, move_skills_group as svc_move_skills_group,
    purge_from_trash as svc_purge_from_trash,
    read_skill_file_preview as svc_read_skill_file_preview,
    restore_from_trash as svc_restore_from_trash, save_group as svc_save_group,
    skill_package_folder as svc_skill_package_folder,
    update_skill_metadata as svc_update_skill_metadata, EditorCommitResult,
};
use crate::services::marketplace::{
    marketplace_add_repo as svc_marketplace_add_repo,
    marketplace_download as svc_marketplace_download,
    marketplace_inspect_url as svc_marketplace_inspect_url,
    marketplace_list_entries as svc_marketplace_list_entries,
    marketplace_list_repos as svc_marketplace_list_repos,
    marketplace_remove_repo as svc_marketplace_remove_repo,
    marketplace_toggle_repo as svc_marketplace_toggle_repo,
    marketplace_update_skill as svc_marketplace_update_skill, MarketplaceDownloadRequest,
};
use crate::services::scanner::{
    scan_adopt as svc_scan_adopt, scan_last_result, scan_start as svc_scan_start, ScanAdoptRequest,
    ScanStartOptions,
};
use crate::services::transfer::{
    create_local_backup as svc_create_local_backup, export_skills as svc_export_skills,
    import_commit as svc_import_commit, import_inspect as svc_import_inspect,
    migrate_storage_with as svc_migrate_storage_root,
    restore_local_backup as svc_restore_local_backup, ImportDecisionInput,
};
use crate::services::watcher::FileWatcherManager;

pub struct AppBackendState {
    pub db: Arc<Database>,
    pub ops: Arc<OperationManager>,
    pub watcher: Arc<FileWatcherManager>,
    catalog_refresh_lock: tokio::sync::Mutex<()>,
    editor_sessions: std::sync::Mutex<std::collections::HashMap<String,EditorLease>>,
}

#[derive(Clone, serde::Deserialize)]
pub struct EditorContext {
    pub workspace_uuid: String,
    pub storage_root: String,
    pub session_id: String,
    pub expected_draft: Option<crate::core::models::EditorDraftDto>,
    pub operation_id: Option<String>,
}
struct EditorLease {
    session_id: String,
    receipt: Option<(String,EditorCommitResult)>,
}

impl AppBackendState {
    fn dataset_read(&self) -> AppResult<tokio::sync::RwLockReadGuard<'_, ()>> {
        self.ops.dataset_lock.try_read().map_err(|_| AppError::validation("Đang chuyển hoặc khôi phục thư viện. Vui lòng thử lại."))
    }

    // Call under dataset_read so a workspace switch cannot race the service call.
    fn check_workspace(&self, expected: &str) -> AppResult<()> {
        if expected.is_empty() || self.db.get_meta("workspace_uuid")?.as_deref() != Some(expected) {
            return Err(AppError::revision_mismatch("Thư viện đã thay đổi. Vui lòng mở lại thao tác."));
        }
        Ok(())
    }

    // Hold this after dataset_read and through the journal transaction.
    fn editor_session(&self, skill: &str, context: Option<&EditorContext>, opening: bool) -> AppResult<std::sync::MutexGuard<'_,std::collections::HashMap<String,EditorLease>>> {
        let mut sessions=self.editor_sessions.lock().unwrap();
        if let Some(c)=context {
            self.check_workspace(&c.workspace_uuid)?;
            if self.db.root_path().to_string_lossy()!=c.storage_root || uuid::Uuid::parse_str(&c.session_id).is_err() {return Err(AppError::cancelled());}
            if opening {
                if !sessions.get(skill).is_some_and(|s|s.session_id==c.session_id) {
                    sessions.clear();
                    sessions.insert(skill.into(),EditorLease{session_id:c.session_id.clone(),receipt:None});
                }
            }
            else if !sessions.get(skill).is_some_and(|s|s.session_id==c.session_id) {return Err(AppError::revision_mismatch("Phiên editor đã thay đổi. Bản nháp được giữ lại."));}
        }
        Ok(sessions)
    }

    pub fn new(db: Database) -> Self {
        let permissions=(||->AppResult<()> {let mut conn=db.conn.lock().unwrap();let tx=conn.transaction()?;
            crate::services::scan_cache::remember_permission_changes(&tx)?;tx.commit()?;Ok(())})();
        if let Err(error)=permissions {let _=db.append_log("source_permissions","Cần quét lại quyền nguồn",&error.title);}
        if let Err(error)=crate::services::catalog_cache::seed_bundled_catalog(&db) {
            let _=db.append_log("catalog_seed","Chưa đọc được danh mục đi kèm ứng dụng",&error.title);
        }
        Self {
            db: Arc::new(db),
            ops: Arc::new(OperationManager::new()),
            watcher: Arc::new(FileWatcherManager::new()),
            catalog_refresh_lock: tokio::sync::Mutex::new(()),
            editor_sessions: Default::default(),
        }
    }
}

fn emit_library_changed(app: &AppHandle, db: &Database) {
    let _ = db.mark_sync_dirty();
    let _ = app.emit("library-changed", serde_json::json!({ "ts": chrono::Utc::now().to_rfc3339() }));
}

fn emit_library_refreshed(app: &AppHandle) {
    let _ = app.emit("library-changed", serde_json::json!({ "ts": chrono::Utc::now().to_rfc3339() }));
}

fn emit_sync_changed(app: &AppHandle, acc: &SyncStatusDto) {
    let _ = app.emit("sync-status-changed", acc);
}

fn sync_error_status<T>(
    app: &AppHandle,
    db: &crate::core::db::Database,
    result: AppResult<T>,
) -> AppResult<T> {
    let result = crate::services::cloud_sync::record_sync_error(db, result);
    if result.as_ref().is_err_and(|e|e.code!="CANCELLED") {
        if let Ok(status) = svc_sync_status(db) { emit_sync_changed(app, &status); }
    }
    result
}

// ============================================================================
// 1. BOOTSTRAP & SETTINGS
// ============================================================================

pub(crate) fn read_app_payload(db: &Database, watcher_active: bool, summaries: bool) -> AppResult<AppBootstrapDto> {
    let workspace_uuid = db.get_meta("workspace_uuid")?.unwrap_or_default();
    let storage_root = db.root_path().to_string_lossy().to_string();
    let lang = "Tiếng Việt".to_string();
    let watch_enabled = db.get_meta("watch_enabled")?.as_deref() != Some("0");

    let groups = svc_list_groups(db)?;
    let skills = fetch_skills_by_state(db, "active")?;
    let trash = fetch_skills_by_state(db, "trash")?;
    let agents = svc_agents_list(db, false)?;
    let installations = svc_installations_list(db)?;
    let scan_roots = svc_scan_roots_list(db)?;
    let mut last_scan = scan_last_result(db)?;
    let requires_rescan = crate::services::scanner::scan_cache_requires_rescan_with(db, last_scan.as_ref())?;
    let (catalog_repos,mut catalog_entries)=crate::services::marketplace::marketplace_catalog_snapshot(db)?;
    let sync_connection = svc_sync_status(db)?;
    let device_profiles = svc_device_profiles_list(db)?;
    let conflict_backups = svc_sync_list_conflict_backups(db)?;
    let pending_draft = get_pending_recovery_draft(db)?;
    let logs = db.list_logs(100)?;

    let mut capabilities = BTreeMap::new();
    capabilities.insert("scan_cache_requires_rescan".into(),
        requires_rescan);
    capabilities.insert(
        "folder_sync_available".into(),
        true,
    );
    capabilities.insert("real_backend".into(), true);
    capabilities.insert("watcher_active".into(), watcher_active);

    if summaries {
        if let Some(scan) = &mut last_scan { for item in &mut scan.observations { item.skill_md.clear(); item.files.clear(); } }
        for entry in &mut catalog_entries { entry.skill_md.clear(); entry.files.clear(); }
        capabilities.insert("summary_payload".into(), true);
    }
    Ok(AppBootstrapDto {
        github_connection: crate::services::github_auth::status(),
        workspace_uuid,
        storage_root,
        lang,
        watch_enabled,
        groups,
        skills,
        trash,
        agents,
        installations,
        scan_roots,
        last_scan,
        catalog_repos,
        catalog_entries,
        sync_connection,
        device_profiles,
        conflict_backups,
        pending_draft,
        logs,
        capabilities,
    })
}

fn read_selected_sections(db:&Database,watcher:bool,sections:&[String])->AppResult<serde_json::Value>{
    let mut data=serde_json::json!({"workspace_uuid":db.get_meta("workspace_uuid")?.unwrap_or_default(),"storage_root":db.root_path().to_string_lossy(),"capabilities":{"summary_payload":true,"real_backend":true,"folder_sync_available":true,"watcher_active":watcher}});
    for section in sections {
        match section.as_str(){
            "library"=>{data["groups"]=serde_json::to_value(svc_list_groups(db)?)?;data["skills"]=serde_json::to_value(fetch_skills_by_state(db,"active")?)?;data["trash"]=serde_json::to_value(fetch_skills_by_state(db,"trash")?)?;data["pending_draft"]=serde_json::to_value(get_pending_recovery_draft(db)?)?;},
            "agents"=>{data["agents"]=serde_json::to_value(svc_agents_list(db,false)?)?;data["scan_roots"]=serde_json::to_value(svc_scan_roots_list(db)?)?;},
            "installations"=>data["installations"]=serde_json::to_value(svc_installations_list(db)?)?,
            "scan"=>{let mut scan=scan_last_result(db)?;let needs=crate::services::scanner::scan_cache_requires_rescan_with(db,scan.as_ref())?;if let Some(s)=&mut scan{for o in &mut s.observations{o.skill_md.clear();o.files.clear();}}data["last_scan"]=serde_json::to_value(scan)?;data["capabilities"]["scan_cache_requires_rescan"]=serde_json::json!(needs);},
            "catalog"=>{let(repos,mut entries)=crate::services::marketplace::marketplace_catalog_snapshot(db)?;for e in &mut entries{e.skill_md.clear();e.files.clear();}data["github_connection"]=serde_json::to_value(crate::services::github_auth::status())?;data["catalog_repos"]=serde_json::to_value(repos)?;data["catalog_entries"]=serde_json::to_value(entries)?;},
            "settings_sync"=>{data["lang"]=serde_json::json!("Tiếng Việt");data["watch_enabled"]=serde_json::json!(db.get_meta("watch_enabled")?.as_deref()!=Some("0"));data["sync_connection"]=serde_json::to_value(svc_sync_status(db)?)?;data["device_profiles"]=serde_json::to_value(svc_device_profiles_list(db)?)?;data["conflict_backups"]=serde_json::to_value(svc_sync_list_conflict_backups(db)?)?;data["logs"]=serde_json::to_value(db.list_logs(100)?)?;},
            _=>return Err(AppError::validation("Phần dữ liệu không hợp lệ."))
        }
    }Ok(data)
}

#[derive(serde::Deserialize, Default)]
pub struct AppReadRequest {
    #[serde(default)] pub sections: Vec<String>,
    #[serde(default)] pub request_id: u64,
}

#[tauri::command]
pub async fn app_read_state(state: State<'_, AppBackendState>, request: AppReadRequest) -> AppResult<serde_json::Value> {
    let db = Arc::clone(&state.db); let ops = Arc::clone(&state.ops);
    let watcher = Arc::clone(&state.watcher);
    let generation = ops.generation();
    tokio::task::spawn_blocking(move || {
        let _dataset = ops.dataset_lock.try_read().map_err(|_| AppError::cancelled())?;
        if ops.generation() != generation { return Err(AppError::cancelled()); }
        let allowed = ["library", "agents", "installations", "scan", "catalog", "settings_sync"];
        if request.sections.iter().any(|s| !allowed.contains(&s.as_str())) { return Err(AppError::validation("Phần dữ liệu không hợp lệ.")); }
        let view = db.read_view()?;
        let data = if request.sections.is_empty() {
            serde_json::to_value(read_app_payload(&view,watcher.watched_count()>0,true)?)?
        } else { read_selected_sections(&view,watcher.watched_count()>0,&request.sections)? };
        let workspace=data["workspace_uuid"].clone();let root=data["storage_root"].clone();
        Ok(serde_json::json!({"workspace_uuid":workspace,"storage_root":root,"dataset_generation":generation,"request_id":request.request_id,"startup_elapsed_ms":crate::STARTED.get().map(|at|at.elapsed().as_millis() as u64),"data":data}))
    }).await.map_err(|e| AppError::internal(e.to_string()))?
}

#[tauri::command]
pub async fn app_bootstrap(state: State<'_, AppBackendState>) -> AppResult<AppBootstrapDto> {
    let db = Arc::clone(&state.db); let ops = Arc::clone(&state.ops); let watcher = Arc::clone(&state.watcher);
    let generation = ops.generation();
    tokio::task::spawn_blocking(move || {
        let _dataset = ops.dataset_lock.try_read().map_err(|_| AppError::cancelled())?;
        if ops.generation() != generation { return Err(AppError::cancelled()); }
        let _=crate::services::catalog_cache::seed_bundled_catalog(&db);
        read_app_payload(&db.read_view()?, watcher.watched_count() > 0, false)
    }).await.map_err(|e| AppError::internal(e.to_string()))?
}

#[tauri::command]
pub async fn scan_observation_detail(state: State<'_, AppBackendState>, run_uuid: String, candidate_id: String) -> AppResult<crate::core::models::ObservedSkillDto> {
    let db = Arc::clone(&state.db); let ops = Arc::clone(&state.ops); let generation=ops.generation();
    tokio::task::spawn_blocking(move || {
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation { return Err(AppError::cancelled()); }
        let scan=scan_last_result(&db.read_view()?)?.filter(|s|s.run_uuid==run_uuid).ok_or_else(||AppError::revision_mismatch("Kết quả quét đã thay đổi."))?;
        scan.observations.into_iter().find(|o|o.candidate_id==candidate_id).ok_or_else(||AppError::not_found("Nguồn không còn được theo dõi."))
    }).await.map_err(|e|AppError::internal(e.to_string()))?
}

#[tauri::command]
pub async fn marketplace_entry_detail(state: State<'_, AppBackendState>, key: String, commit: String,discovery_session_id:Option<String>) -> AppResult<crate::core::models::CatalogEntryDto> {
    let db=Arc::clone(&state.db);let ops=Arc::clone(&state.ops);
    ops.cloud_scope(async {
        if let Some(session)=discovery_session_id.as_deref(){return crate::services::marketplace::marketplace_discovery_detail_session(&db,&key,&commit,Some(session),None).await;}
        let reader=Arc::clone(&db);let guard=Arc::clone(&ops);let generation=ops.generation();let k=key.clone();let c=commit.clone();
        let entry=tokio::task::spawn_blocking(move||->AppResult<Option<CatalogEntryDto>>{
            let _dataset=guard.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
            if guard.generation()!=generation{return Err(AppError::cancelled());}
            Ok(svc_marketplace_list_entries(&reader.read_view()?,"",None,None)?.into_iter().find(|e|e.key==k&&e.commit_sha==c))
        }).await.map_err(|e|AppError::internal(e.to_string()))??;
        if let Some(entry)=entry{return Ok(entry);}
        Err(AppError::revision_mismatch("Phiên bản danh mục đã thay đổi."))
    }).await
}

#[tauri::command]
pub async fn marketplace_search_local(state: State<'_, AppBackendState>, query: String) -> AppResult<Vec<String>> {
    let db=Arc::clone(&state.db);let ops=Arc::clone(&state.ops);let generation=ops.generation();
    tokio::task::spawn_blocking(move || {
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        let q=crate::core::validation::normalize_key(&query);
        Ok(svc_marketplace_list_entries(&db.read_view()?,"",None,None)?.into_iter().filter(|e| crate::core::validation::normalize_key(&format!("{} {} {} {}",e.name,e.description,e.repo,e.skill_md)).contains(&q)).map(|e|e.key).collect())
    }).await.map_err(|e|AppError::internal(e.to_string()))?
}

#[tauri::command]
pub fn settings_update(
    state: State<'_, AppBackendState>,
    lang: Option<String>,
    watch_enabled: Option<bool>,
) -> AppResult<serde_json::Value> {
    let _dataset = state.dataset_read()?;
    if let Some(l) = lang {
        if l.trim() != "Tiếng Việt" {
            return Err(AppError::validation(
                "Phiên bản hiện tại chỉ hỗ trợ Tiếng Việt.",
            ));
        }
        state.db.set_meta("lang", "Tiếng Việt")?;
    }
    if let Some(w) = watch_enabled {
        state.db.set_meta("watch_enabled", if w { "1" } else { "0" })?;
        let _ = state
            .watcher
            .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));
    }
    Ok(serde_json::json!({
        "lang": "Tiếng Việt",
        "watch_enabled": state.db.get_meta("watch_enabled")?.as_deref() != Some("0")
    }))
}

#[tauri::command]
pub async fn settings_migrate_storage(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    new_root: String,
) -> AppResult<String> {
    let _publication = state.ops.publishing.try_lock().map_err(|_| {
        AppError::validation("Đang xác minh thay đổi trong kho đồng bộ. Vui lòng thử lại.")
    })?;
    let _ds = state
        .ops
        .dataset_lock
        .try_write()
        .map_err(|_| AppError::validation("Thư viện đang bận. Vui lòng thử lại sau."))?;
    state.ops.invalidate_cloud();
    let previous = state.db.root_path();
    let configure = || {
        state
            .watcher
            .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops))
    };
    let mut attempted = false;
    let result = svc_migrate_storage_root(&state.db, &new_root, || {
        attempted = true;
        configure().map(|_| ())
    }, || {
        crate::core::db::persist_root(
            crate::core::db::default_library_root(),
            &state.db.root_path(),
            &previous,
        )
    });
    let migrated = result.map_err(|original| {
        if attempted {
            if let Err(err) = configure() {
                return AppError::internal(format!("{original} Không khôi phục được theo dõi kho cũ: {err}"));
            }
        }
        original
    })?;
    emit_library_changed(&app, &state.db);
    Ok(migrated)
}

#[tauri::command]
pub fn settings_create_backup(
    state: State<'_, AppBackendState>,
    dest_dir: String,
) -> AppResult<serde_json::Value> {
    let _dataset = state.dataset_read()?;
    let (path, hash) = svc_create_local_backup(&state.db, &dest_dir, "manual")?;
    Ok(serde_json::json!({
        "path": path.to_string_lossy().to_string(),
        "manifest_hash": hash
    }))
}

#[tauri::command]
pub async fn settings_restore_backup(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    backup_zip_path: String,
    mode: String,
) -> AppResult<OperationSummaryDto> {
    let _publication = state.ops.publishing.try_lock().map_err(|_| {
        AppError::validation("Đang xác minh thay đổi trong kho đồng bộ. Vui lòng thử lại.")
    })?;
    let _ds = state
        .ops
        .dataset_lock
        .try_write()
        .map_err(|_| AppError::validation("Thư viện đang bận. Vui lòng thử lại sau."))?;
    state.ops.invalidate_cloud();
    let summary = svc_restore_local_backup(&state.db, &backup_zip_path, &mode)?;
    emit_library_changed(&app, &state.db);
    Ok(summary)
}

#[tauri::command]
pub fn logs_list(state: State<'_, AppBackendState>, limit: Option<usize>) -> AppResult<Vec<LogEntryDto>> {
    let _dataset = state.dataset_read()?;
    state.db.list_logs(limit.unwrap_or(200))
}

#[tauri::command]
pub fn logs_export(state: State<'_, AppBackendState>, dest_path: String) -> AppResult<String> {
    let _dataset = state.dataset_read()?;
    let logs = state.db.list_logs(5000)?;
    let mut text = String::from("timestamp\top_type\ttitle\tmessage\n");
    for l in logs {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            l.timestamp,
            l.op_type,
            l.title.replace(['\t', '\r', '\n'], " "),
            l.message.replace(['\t', '\r', '\n'], " ")
        ));
    }
    let p = crate::core::fs_atomic::expand_user_path(&dest_path)?;
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut stage =
        tempfile::NamedTempFile::new_in(p.parent().unwrap_or(std::path::Path::new(".")))?;
    std::io::Write::write_all(&mut stage, text.as_bytes())?;
    stage.as_file().sync_all()?;
    stage.persist(&p).map_err(|e| e.error)?;
    Ok(p.to_string_lossy().to_string())
}

// ============================================================================
// 2. LIBRARY GROUPS, SKILLS, FILES & EDITOR
// ============================================================================

#[tauri::command]
pub fn groups_list(state: State<'_, AppBackendState>) -> AppResult<Vec<GroupDto>> {
    let _dataset = state.dataset_read()?;
    svc_list_groups(&state.db)
}

#[tauri::command]
pub fn group_save(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    group_uuid: Option<String>,
    name: String,
    expected_revision: Option<i64>,
    workspace_uuid: String,
    expected_name: Option<String>,
) -> AppResult<GroupDto> {
    let _dataset = state.dataset_read()?;
    state.check_workspace(&workspace_uuid)?;
    let g = svc_save_group(&state.db, group_uuid.as_deref(), &name, expected_revision, expected_name.as_deref())?;
    emit_library_changed(&app, &state.db);
    Ok(g)
}

#[tauri::command]
pub fn group_delete(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    group_uuid: String,
    workspace_uuid: String,
    expected_name: String,
    expected_revision: i64,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    state.check_workspace(&workspace_uuid)?;
    svc_delete_group(&state.db, &group_uuid, &expected_name, expected_revision)?;
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub fn skills_list(
    state: State<'_, AppBackendState>,
    group_uuid: Option<String>,
    query: Option<String>,
    filter: Option<String>,
    sort: Option<String>,
) -> AppResult<Vec<SkillDto>> {
    let _dataset = state.dataset_read()?;
    svc_list_skills_filtered(
        &state.db,
        group_uuid.as_deref(),
        query.as_deref().unwrap_or(""),
        filter.as_deref().unwrap_or("all"),
        sort.as_deref().unwrap_or("asc"),
    )
}

#[tauri::command]
pub fn skill_get(state: State<'_, AppBackendState>, skill_uuid: String) -> AppResult<SkillDto> {
    let _dataset = state.dataset_read()?;
    get_skill_by_uuid(&state.db, &skill_uuid)
}

#[tauri::command]
pub fn skill_update_metadata(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuid: String,
    display_name: String,
    description_override: Option<String>,
    group_uuid: String,
    expected_revision: Option<i64>,
) -> AppResult<SkillDto> {
    let _dataset = state.dataset_read()?;
    let sk = svc_update_skill_metadata(
        &state.db,
        &skill_uuid,
        &display_name,
        description_override.as_deref().unwrap_or(""),
        &group_uuid,
        expected_revision,
    )?;
    emit_library_changed(&app, &state.db);
    Ok(sk)
}

#[tauri::command]
pub fn skills_move_group(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuids: Vec<String>,
    group_uuid: String,
    workspace_uuid: String,
) -> AppResult<usize> {
    let _dataset = state.dataset_read()?;
    state.check_workspace(&workspace_uuid)?;
    let n = svc_move_skills_group(&state.db, &skill_uuids, &group_uuid)?;
    emit_library_changed(&app, &state.db);
    Ok(n)
}

#[tauri::command]
pub fn skills_trash(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuids: Vec<String>,
) -> AppResult<usize> {
    let _dataset = state.dataset_read()?;
    let n = svc_delete_skills_to_trash(&state.db, &skill_uuids)?;
    emit_library_changed(&app, &state.db);
    Ok(n)
}

#[tauri::command]
pub fn skill_restore_trash(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuid: String,
) -> AppResult<SkillDto> {
    let _dataset = state.dataset_read()?;
    let sk = svc_restore_from_trash(&state.db, &skill_uuid)?;
    emit_library_changed(&app, &state.db);
    Ok(sk)
}

#[tauri::command]
pub fn skill_purge_trash(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuid: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_purge_from_trash(&state.db, &skill_uuid)?;
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub fn skill_list_files(
    state: State<'_, AppBackendState>,
    skill_uuid: String,
    subdir: Option<String>,
) -> AppResult<Vec<FileTreeEntryDto>> {
    let _dataset = state.dataset_read()?;
    svc_list_skill_files(&state.db, &skill_uuid, subdir.as_deref())
}

#[tauri::command]
pub fn skill_read_file_preview(
    state: State<'_, AppBackendState>,
    skill_uuid: String,
    rel_path: String,
) -> AppResult<FilePreviewDto> {
    let _dataset = state.dataset_read()?;
    svc_read_skill_file_preview(&state.db, &skill_uuid, &rel_path)
}

#[tauri::command]
pub fn skill_package_folder(
    state: State<'_, AppBackendState>,
    skill_uuid: String,
) -> AppResult<String> {
    let _dataset = state.dataset_read()?;
    let p = svc_skill_package_folder(&state.db, &skill_uuid)?;
    Ok(p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn editor_open(state: State<'_, AppBackendState>, skill_uuid: String, context: Option<EditorContext>) -> AppResult<EditorDraftDto> {
    let _dataset=state.dataset_read()?;let _session=state.editor_session(&skill_uuid,context.as_ref(),true)?;
    svc_editor_open(&state.db,&skill_uuid)
}
#[tauri::command]
pub fn editor_save_draft(state: State<'_,AppBackendState>, skill_uuid:String,draft_text:String,dirty:Option<bool>,context:Option<EditorContext>) -> AppResult<EditorDraftDto> {
    let _dataset=state.dataset_read()?;let _session=state.editor_session(&skill_uuid,context.as_ref(),false)?;
    let expected=context.as_ref().map(|c|c.expected_draft.as_ref().ok_or_else(||AppError::revision_mismatch("Thiếu phiên bản nháp."))).transpose()?;
    crate::services::library::editor_save_draft_checked(&state.db,&skill_uuid,&draft_text,dirty.unwrap_or(true),expected)
}
#[tauri::command]
pub fn editor_discard_draft(state: State<'_,AppBackendState>,skill_uuid:String,workspace_uuid:Option<String>,context:Option<EditorContext>) -> AppResult<()> {
    let _dataset=state.dataset_read()?;let mut sessions=state.editor_session(&skill_uuid,context.as_ref(),false)?;
    if workspace_uuid.is_some() && state.db.get_meta("workspace_uuid")?!=workspace_uuid {return Err(AppError::cancelled());}
    let expected=context.as_ref().map(|c|c.expected_draft.as_ref().ok_or_else(||AppError::revision_mismatch("Thiếu phiên bản nháp."))).transpose()?;
    crate::services::library::editor_discard_draft_checked(&state.db,&skill_uuid,expected)?;
    sessions.remove(&skill_uuid);Ok(())
}
#[tauri::command]
pub fn editor_read_draft(state: State<'_,AppBackendState>,skill_uuid:String,context:EditorContext) -> AppResult<serde_json::Value> {
    let _dataset=state.dataset_read()?;let session=state.editor_session(&skill_uuid,Some(&context),false)?;
    let view=state.db.read_view()?;
    let draft=crate::services::library::read_editor_draft(&view.conn.lock().unwrap(),&context.workspace_uuid,&skill_uuid)?;
    let skill=match get_skill_by_uuid(&view,&skill_uuid) {Ok(s)=>Some(s),Err(e) if e.kind==crate::core::error::ErrorKind::NotFound=>None,Err(e)=>return Err(e)};
    let receipt=session.get(&skill_uuid).and_then(|s|s.receipt.as_ref()).filter(|(id,_)|context.operation_id.as_ref()==Some(id)).map(|(_,r)|r);
    Ok(serde_json::json!({"draft":draft,"skill":skill,"receipt":receipt}))
}
#[tauri::command]
pub fn editor_commit(app:AppHandle,state:State<'_,AppBackendState>,skill_uuid:String,draft_text:String,base_hash:String,keep_separate:bool,context:Option<EditorContext>) -> AppResult<EditorCommitResult> {
    let _dataset=state.dataset_read()?;let mut session=state.editor_session(&skill_uuid,context.as_ref(),false)?;
    let expected=context.as_ref().map(|c|c.expected_draft.as_ref().ok_or_else(||AppError::revision_mismatch("Thiếu phiên bản nháp."))).transpose()?;
    if let Some(lease)=session.get_mut(&skill_uuid) {lease.receipt=None;}
    let res=crate::services::library::editor_commit_checked(&state.db,&skill_uuid,&draft_text,&base_hash,keep_separate,expected)?;
    if let Some((lease,id))=session.get_mut(&skill_uuid).zip(context.as_ref().and_then(|c|c.operation_id.as_ref())) {lease.receipt=Some((id.clone(),res.clone()));}
    if matches!(res,EditorCommitResult::Saved{..}) {emit_library_changed(&app,&state.db);}
    Ok(res)
}

// ============================================================================
// 3. IMPORT & EXPORT
// ============================================================================

#[tauri::command]
pub fn import_inspect(
    state: State<'_, AppBackendState>,
    paths: Vec<String>,
    workspace_uuid: String,
) -> AppResult<ImportInspectDto> {
    let _dataset = state.dataset_read()?;
    state.check_workspace(&workspace_uuid)?;
    svc_import_inspect(&state.db, &paths)
}

#[tauri::command]
pub fn import_cancel(
    state: State<'_, AppBackendState>,
    staging_id: String,
    workspace_uuid: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read().map_err(|mut err| {
        err.code = "IMPORT_CANCEL_BUSY".into();
        err
    })?;
    state.check_workspace(&workspace_uuid)?;
    crate::services::transfer::import_cancel(&state.db, &staging_id)
}

#[tauri::command]
pub async fn import_commit(
    app: AppHandle,
    staging_id: String,
    group_uuid: String,
    candidates: Vec<ImportCandidateDto>,
    decisions: Vec<ImportDecisionInput>,
    workspace_uuid: String,
) -> AppResult<OperationSummaryDto> {
    tokio::task::spawn_blocking(move || {
        use tauri::Manager;
        let state = app.state::<AppBackendState>();
        let _dataset = state.dataset_read()?;
        state.check_workspace(&workspace_uuid)?;
        let db = &state.db;
        let res = svc_import_commit(db, &staging_id, &group_uuid, &candidates, &decisions)?;
        if res.ok_count > 0 {
            emit_library_changed(&app, db);
        }
        Ok(res)
    })
    .await
    .map_err(|e| AppError::internal(format!("Lỗi tác vụ nhập: {e}")))?
}

#[tauri::command]
pub fn export_skills(
    state: State<'_, AppBackendState>,
    skill_uuids: Vec<String>,
    format: String,
    dest_path: String,
) -> AppResult<OperationSummaryDto> {
    let _dataset = state.dataset_read()?;
    svc_export_skills(&state.db, &skill_uuids, &format, &dest_path)
}

// ============================================================================
// 4. AGENTS, SCAN ROOTS, SCANNER & ATOMIC INSTALLER
// ============================================================================

#[tauri::command]
pub async fn agents_list(state:State<'_,AppBackendState>,probe_cli:Option<bool>)->AppResult<Vec<AgentDto>> {
    let db=Arc::clone(&state.db);let ops=Arc::clone(&state.ops);let generation=ops.generation();
    tokio::task::spawn_blocking(move||{
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        svc_agents_list(&db,probe_cli.unwrap_or(false))
    }).await.map_err(|e|AppError::internal(e.to_string()))?
}

#[tauri::command]
pub fn agent_save(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    input: AgentSaveInput,
    application_path:Option<String>,
) -> AppResult<AgentDto> {
    let _dataset = state.dataset_read()?;
    let _configuration=state.ops.dataset_lock_sync.try_lock().map_err(|_|AppError::validation("Đang thay đổi nguồn Skill. Vui lòng thử lại."))?;
    let ag = crate::services::agents::agent_save_with_application(&state.db,input,application_path.as_deref())?;
    let _ = state
        .watcher
        .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));
    emit_library_changed(&app, &state.db);
    Ok(ag)
}

#[tauri::command]
pub fn agent_delete(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    agent_uuid: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_agent_delete(&state.db, &state.ops, &agent_uuid)?;
    if let Err(err) = state.watcher.reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops)) {
        let _ = state.db.append_log("watcher", "Đã xóa Agent, chưa làm mới theo dõi", &err.message);
    }
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub fn installations_list(state: State<'_, AppBackendState>) -> AppResult<Vec<InstallRecordDto>> {
    let _dataset = state.dataset_read()?;
    svc_installations_list(&state.db)
}

#[tauri::command]
pub fn scan_roots_list(state: State<'_, AppBackendState>) -> AppResult<Vec<ScanRootDto>> {
    let _dataset = state.dataset_read()?;
    svc_scan_roots_list(&state.db)
}

#[tauri::command]
pub fn scan_root_add(
    state: State<'_, AppBackendState>,
    path: String,
    scope: String,
    agent_uuid: Option<String>,
) -> AppResult<Vec<ScanRootDto>> {
    let _dataset = state.dataset_read()?;
    let _configuration=state.ops.dataset_lock_sync.try_lock().map_err(|_|AppError::validation("Đang thay đổi nguồn Skill. Vui lòng thử lại."))?;
    let added = svc_scan_root_add(&state.db, &path, &scope, agent_uuid.as_deref())?;
    let _ = state
        .watcher
        .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));
    Ok(added)
}

#[tauri::command]
pub fn scan_root_remove(
    state: State<'_, AppBackendState>,
    root_uuid: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    let _configuration=state.ops.dataset_lock_sync.try_lock().map_err(|_|AppError::validation("Đang thay đổi nguồn Skill. Vui lòng thử lại."))?;
    svc_scan_root_remove(&state.db, &root_uuid)?;
    let _ = state
        .watcher
        .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));
    Ok(())
}

#[tauri::command]
pub async fn scan_start(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    options: Option<ScanStartOptions>,
    op_id: Option<String>,
) -> AppResult<ScanRunResultDto> {
    let _dataset = state.dataset_read()?;
    let op_id = op_id.unwrap_or_else(|| format!("scan-{}", uuid::Uuid::new_v4().simple()));
    let cancel = state.ops.register_operation(&op_id);
    let db = Arc::clone(&state.db);
    let ops = Arc::clone(&state.ops);
    let generation=ops.generation();
    let opts = options.unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || {
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        svc_scan_start(&db, &ops, opts, Some(&cancel))
    })
        .await
        .map_err(|e| AppError::internal(format!("Lỗi tác vụ quét: {}", e)))?;
    state.ops.finish_operation(&op_id);
    if res.is_ok() {
        emit_library_refreshed(&app);
    }
    res
}

#[tauri::command]
pub fn scan_adopt(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    request: ScanAdoptRequest,
) -> AppResult<OperationSummaryDto> {
    let _dataset = state.dataset_read()?;
    let res = svc_scan_adopt(&state.db, &state.ops, request)?;
    emit_library_changed(&app, &state.db);
    Ok(res)
}

#[tauri::command]
pub fn install_plan(
    state: State<'_, AppBackendState>,
    request: InstallPlanRequest,
) -> AppResult<InstallPlanDto> {
    let _dataset = state.dataset_read()?;
    svc_install_plan(&state.db, &request)
}

#[tauri::command]
pub async fn install_apply(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    request: InstallApplyRequest,
    op_id: Option<String>,
) -> AppResult<OperationSummaryDto> {
    let _dataset = state.dataset_read()?;
    let op_id = op_id.unwrap_or_else(|| format!("install-{}", uuid::Uuid::new_v4().simple()));
    let cancel = state.ops.register_operation(&op_id);
    let db = Arc::clone(&state.db);
    let ops = Arc::clone(&state.ops);
    let res =
        tokio::task::spawn_blocking(move || svc_install_apply(&db, &ops, request, Some(&cancel)))
            .await
            .map_err(|e| AppError::internal(format!("Lỗi tác vụ cài đặt: {}", e)))?;
    state.ops.finish_operation(&op_id);
    if res.is_ok() {
        let _ = state
            .watcher
            .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));
        emit_library_changed(&app, &state.db);
    }
    res
}

#[tauri::command]
pub async fn update_conflict_apply(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    request: UpdateConflictApplyRequest,
) -> AppResult<OperationSummaryDto> {
    let _dataset = state.dataset_read()?;
    let db = Arc::clone(&state.db);
    let ops = Arc::clone(&state.ops);
    let generation=ops.generation();
    let res = tokio::task::spawn_blocking(move || {
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        svc_update_conflict_apply(&db, &ops, request)
    })
        .await
        .map_err(|e| AppError::internal(format!("Lỗi tác vụ cập nhật bản cài: {}", e)))?;
    if res.is_ok() {
        emit_library_changed(&app, &state.db);
    }
    res
}

#[tauri::command]
pub async fn uninstall_apply(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    targets: Vec<UninstallTargetInput>,
) -> AppResult<OperationSummaryDto> {
    let _dataset = state.dataset_read()?;
    let db = Arc::clone(&state.db);
    let ops = Arc::clone(&state.ops);
    let generation=ops.generation();
    let res = tokio::task::spawn_blocking(move || {
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        svc_uninstall_apply(&db, &ops, targets)
    })
        .await
        .map_err(|e| AppError::internal(format!("Lỗi tác vụ gỡ cài đặt: {}", e)))?;
    if res.is_ok() {
        emit_library_changed(&app, &state.db);
    }
    res
}

// ============================================================================
// 5. MARKETPLACE (GITHUB PUBLIC)
// ============================================================================

#[tauri::command]
pub fn marketplace_list_repos(state: State<'_, AppBackendState>) -> AppResult<Vec<CatalogRepoDto>> {
    let _dataset = state.dataset_read()?;
    svc_marketplace_list_repos(&state.db)
}

#[tauri::command]
pub fn marketplace_add_repo(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    repo_or_url: String,
) -> AppResult<CatalogRepoDto> {
    let _dataset = state.dataset_read()?;
    let repo = svc_marketplace_add_repo(&state.db, &repo_or_url)?;
    emit_library_changed(&app, &state.db);
    Ok(repo)
}

#[tauri::command]
pub fn marketplace_toggle_repo(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    repo_id: String,
    enabled: bool,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_marketplace_toggle_repo(&state.db, &repo_id, enabled)?;
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub fn marketplace_remove_repo(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    repo_id: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_marketplace_remove_repo(&state.db, &repo_id)?;
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub async fn marketplace_refresh_index(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    repo_id: Option<String>,
    mode: Option<String>,
) -> AppResult<Vec<CatalogRepoDto>> {
    let automatic = match mode.as_deref() {
        None | Some("manual") => false,
        Some("auto") => true,
        _ => return Err(AppError::validation("Chế độ cập nhật không hợp lệ.")),
    };
    let _refresh=state.catalog_refresh_lock.try_lock().map_err(|_|AppError::conflict("CATALOG_REFRESH_IN_PROGRESS","Đang làm mới danh mục","Đã có một lượt làm mới Marketplace đang chạy.",None))?;
    let result=state.ops.cloud_scope(crate::services::marketplace::marketplace_refresh_index_mode(&state.db, repo_id.as_deref(), None, automatic)).await;
    if result.as_ref().err().is_none_or(|e|e.code!="CANCELLED") {emit_library_refreshed(&app);}
    result
}

#[tauri::command]
pub fn marketplace_list_entries(
    state: State<'_, AppBackendState>,
    query: Option<String>,
    category: Option<String>,
    repo_filter: Option<String>,
) -> AppResult<Vec<CatalogEntryDto>> {
    let _dataset = state.dataset_read()?;
    svc_marketplace_list_entries(
        &state.db,
        query.as_deref().unwrap_or(""),
        category.as_deref(),
        repo_filter.as_deref(),
    )
}

#[tauri::command]
pub async fn marketplace_inspect_url(
    state: State<'_, AppBackendState>,
    url: String,
) -> AppResult<CatalogEntryDto> {
    let _dataset = state.dataset_read()?;
    svc_marketplace_inspect_url(&state.db, &url, None).await
}

#[tauri::command]
pub async fn marketplace_download(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    request: MarketplaceDownloadRequest,
) -> AppResult<SkillDto> {
    let _dataset = state.dataset_read()?;
    let db = Arc::clone(&state.db);
    let sk = tokio::task::spawn_blocking(move || {
        tokio::runtime::Handle::current().block_on(svc_marketplace_download(&db, request, None))
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;
    emit_library_changed(&app, &state.db);
    Ok(sk)
}

#[tauri::command]
pub async fn marketplace_update_skill(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuid: String,
    accept_review_risk: bool,
    expected_commit: String,
    expected_hash: String,
) -> AppResult<SkillDto> {
    let _dataset = state.dataset_read()?;
    let db = Arc::clone(&state.db);
    let sk = tokio::task::spawn_blocking(move || {
        tokio::runtime::Handle::current().block_on(svc_marketplace_update_skill(
            &db,
            &skill_uuid,
            accept_review_risk,
            &expected_commit,
            &expected_hash,
            None,
        ))
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??;
    emit_library_changed(&app, &state.db);
    Ok(sk)
}

// ============================================================================
// 6. FOLDER SYNC, CONFLICT BACKUPS & CROSS-DEVICE RESTORE
// ============================================================================

#[tauri::command]
pub fn sync_status(state: State<'_, AppBackendState>) -> AppResult<SyncStatusDto> {
    let _dataset = state.dataset_read()?;
    svc_sync_status(&state.db)
}

#[tauri::command]
pub fn sync_set_settings(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    auto_sync: Option<bool>,
    paused: Option<bool>,
) -> AppResult<SyncStatusDto> {
    let _dataset = state.dataset_read()?;
    let _commit = state
        .ops
        .publishing
        .try_lock()
        .map_err(|_| AppError::validation("Đang hoàn tất đồng bộ. Vui lòng thử lại."))?;
    let acc = svc_sync_set_settings(&state.db, auto_sync, paused)?;
    if paused == Some(true) || auto_sync == Some(false) {
        state.ops.invalidate_cloud();
    }
    emit_sync_changed(&app, &acc);
    Ok(acc)
}

async fn connect_sync_folder(app:AppHandle,state:State<'_,AppBackendState>,path:String,create:bool)->AppResult<SyncStatusDto> {
    let _dataset=state.dataset_read()?;
    let _sync=state.ops.sync_lock.try_lock().map_err(|_|AppError::validation("Đang đồng bộ. Vui lòng thử lại."))?;
    let _publishing=state.ops.publishing.try_lock().map_err(|_|AppError::validation("Đang công bố phiên bản."))?;
    state.ops.invalidate_cloud();
    let db=Arc::clone(&state.db);
    tokio::task::spawn_blocking(move||if create{crate::services::folder_store::create(&db,&path)}else{crate::services::folder_store::connect(&db,&path)}).await.map_err(|e|AppError::internal(e.to_string()))??;
    let status=svc_sync_status(&state.db)?;emit_sync_changed(&app,&status);emit_library_refreshed(&app);Ok(status)
}
#[tauri::command]
pub async fn sync_folder_create(app:AppHandle,state:State<'_,AppBackendState>,parent_path:String)->AppResult<SyncStatusDto>{connect_sync_folder(app,state,parent_path,true).await}
#[tauri::command]
pub async fn sync_folder_connect(app:AppHandle,state:State<'_,AppBackendState>,folder_path:String)->AppResult<SyncStatusDto>{connect_sync_folder(app,state,folder_path,false).await}
#[tauri::command]
pub async fn sync_folder_disconnect(app:AppHandle,state:State<'_,AppBackendState>)->AppResult<SyncStatusDto>{
    let _dataset=state.dataset_read()?;
    let _publishing=state.ops.publishing.try_lock().map_err(|_|AppError::validation("Đang công bố phiên bản."))?;
    state.ops.invalidate_cloud();
    let _sync=tokio::time::timeout(std::time::Duration::from_secs(30),state.ops.sync_lock.lock()).await.map_err(|_|AppError::validation("Đang dừng thao tác đồng bộ. Vui lòng thử lại."))?;
    crate::services::folder_store::disconnect(&state.db)?;
    let status=svc_sync_status(&state.db)?;emit_sync_changed(&app,&status);Ok(status)
}

#[tauri::command]
pub async fn sync_probe(app: AppHandle, state: State<'_, AppBackendState>) -> AppResult<(bool, usize)> {
    state
        .ops
        .cloud_scope(async {
            let _sync = state.ops.sync_lock.lock().await;
            sync_error_status(
                &app, &state.db,
                crate::services::cloud_sync::probe_folder(&state.db)
                    .await,
            )
        })
        .await
}

#[tauri::command]
pub async fn sync_first_setup(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    mode: String,
) -> AppResult<SyncNowOutcome> {
    state
        .ops
        .cloud_scope(async {
            let res = svc_sync_first_setup(
                &state.db,
                &state.ops,
                &mode,
            )
            .await;
            let res = sync_error_status(&app, &state.db, res)?;
            emit_sync_changed(&app, &res.account);
            emit_library_refreshed(&app);
            Ok(res)
        })
        .await
}

#[tauri::command]
pub async fn sync_now(
    app: AppHandle,
    state: State<'_, AppBackendState>,
) -> AppResult<SyncNowOutcome> {
    state
        .ops
        .cloud_scope(async {
            let result = svc_sync_now(
                &state.db,
                &state.ops,
            ).await;
            if result.as_ref().is_err_and(|e|e.code!="CANCELLED") {
                if let Ok(current) = svc_sync_status(&state.db) {
                    emit_sync_changed(&app, &current);
                }
            }
            let res = result?;
            emit_sync_changed(&app, &res.account);
            emit_library_refreshed(&app);
            Ok(res)
        })
        .await
}

#[tauri::command]
pub async fn sync_resolve_conflict(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    choices: Vec<ReviewedChoice>,
    mode: Option<String>,
) -> AppResult<SyncNowOutcome> {
    if choices.is_empty() {
        return Err(AppError::validation("Chưa chọn phiên bản."));
    }
    state
        .ops
        .cloud_scope(async {
            let result = sync_now_with_mode(
                &state.db,
                &state.ops,
                mode.as_deref(),
                &choices,
            )
            .await;
            let result = sync_error_status(&app, &state.db, result)?;
            emit_sync_changed(&app, &result.account);
            if result.status == "synced" {
                emit_library_refreshed(&app);
            }
            Ok(result)
        })
        .await
}

#[tauri::command]
pub async fn sync_delete_cloud_data(
    app: AppHandle,
    state: State<'_, AppBackendState>,
) -> AppResult<SyncStatusDto> {
    state
        .ops
        .cloud_scope(async {
            let acc = svc_sync_delete_cloud_data(
                &state.db,
                &state.ops,
            )
            .await;
            if acc.is_err() {
                if let Ok(current) = svc_sync_status(&state.db) {
                    emit_sync_changed(&app, &current);
                }
            }
            let acc = acc?;
            emit_sync_changed(&app, &acc);
            Ok(acc)
        })
        .await
}

#[tauri::command]
pub fn sync_list_conflict_backups(
    state: State<'_, AppBackendState>,
) -> AppResult<Vec<ConflictBackupDto>> {
    let _dataset = state.dataset_read()?;
    svc_sync_list_conflict_backups(&state.db)
}

#[tauri::command]
pub fn sync_restore_conflict_backup(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    backup_id: String,
) -> AppResult<String> {
    let _dataset = state.dataset_read()?;
    let id = svc_sync_restore_conflict_backup(&state.db, &backup_id)?;
    emit_library_changed(&app, &state.db);
    Ok(id)
}

#[tauri::command]
pub fn sync_delete_conflict_backup(
    state: State<'_, AppBackendState>,
    backup_id: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_sync_delete_conflict_backup(&state.db, &backup_id)
}

#[tauri::command]
pub fn device_profiles_list(
    state: State<'_, AppBackendState>,
) -> AppResult<Vec<DeviceProfileDto>> {
    let _dataset = state.dataset_read()?;
    svc_device_profiles_list(&state.db)
}

#[tauri::command]
pub fn device_profile_rename(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    device_uuid: String,
    new_name: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_device_profile_rename(&state.db, &device_uuid, &new_name)?;
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub fn device_profile_remove(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    device_uuid: String,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_device_profile_remove(&state.db, &device_uuid)?;
    emit_library_changed(&app, &state.db);
    Ok(())
}

#[tauri::command]
pub fn cloud_restore_plan(
    state: State<'_, AppBackendState>,
    request: CloudRestoreRequest,
) -> AppResult<InstallPlanDto> {
    let _dataset = state.dataset_read()?;
    svc_cloud_restore_plan(&state.db, &request)
}

#[tauri::command]
pub async fn cloud_restore_apply(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    request: CloudRestoreRequest,
    plan_id: String,
    op_id: Option<String>,
) -> AppResult<OperationSummaryDto> {
    let _dataset = state.dataset_read()?;
    let op_id = op_id.unwrap_or_else(|| format!("restore-{}", uuid::Uuid::new_v4().simple()));
    let cancel = state.ops.register_operation(&op_id);
    let db = Arc::clone(&state.db);
    let ops = Arc::clone(&state.ops);
    let res = tokio::task::spawn_blocking(move || {
        crate::services::cloud_restore::apply_reviewed_restore(
            &db,
            &ops,
            &request,
            Some(&cancel),
            &plan_id,
        )
    })
    .await
    .map_err(|e| AppError::internal(format!("Lỗi khôi phục thiết bị: {}", e)))?;
    state.ops.finish_operation(&op_id);
    if res.is_ok() {
        let _ = state
            .watcher
            .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));
        emit_library_changed(&app, &state.db);
    }
    res
}

// ============================================================================
// 7. OPERATION CANCELLATION
// ============================================================================

#[tauri::command]
pub fn operation_cancel(state: State<'_, AppBackendState>, op_id: Option<String>) -> AppResult<bool> {
    Ok(op_id.is_some_and(|id| state.ops.cancel_operation(&id)))
}

#[tauri::command]
pub async fn agents_discover(state:State<'_,AppBackendState>)->AppResult<Vec<crate::services::agents::InstalledApplication>> {
    let db=Arc::clone(&state.db);let ops=Arc::clone(&state.ops);let generation=ops.generation();
    tokio::task::spawn_blocking(move||{
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        crate::services::agents::discover(&db)
    }).await.map_err(|e|AppError::internal(e.to_string()))?
}
#[tauri::command]
pub async fn source_preview(state:State<'_,AppBackendState>,request:crate::services::linked_sources::SourceRequest)->AppResult<crate::services::linked_sources::SourcePreview>{
    let db=Arc::clone(&state.db);let ops=Arc::clone(&state.ops);let generation=ops.generation();
    tokio::task::spawn_blocking(move||{
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        crate::services::linked_sources::preview(&db,&ops,request)
    }).await.map_err(|e|AppError::internal(e.to_string()))?
}
#[tauri::command]
pub async fn source_apply(app:AppHandle,state:State<'_,AppBackendState>,request:crate::services::linked_sources::SourceRequest,plan_id:String)->AppResult<serde_json::Value>{
    let db=Arc::clone(&state.db);let ops=Arc::clone(&state.ops);let generation=ops.generation();
    let result=tokio::task::spawn_blocking(move||{
        let _dataset=ops.dataset_lock.try_read().map_err(|_|AppError::cancelled())?;
        if ops.generation()!=generation{return Err(AppError::cancelled());}
        match request.action.as_str(){
            "adopt"=>Ok(serde_json::json!({"skill_uuid":crate::services::linked_sources::adopt(&db,&ops,request,&plan_id)?})),
            "unlink_alias"=>Ok(serde_json::to_value(crate::services::linked_sources::unlink(&db,&ops,request,&plan_id)?)?),
            "update"=>{
                let skill=request.skill_uuid.clone().ok_or_else(||AppError::validation("Chưa chọn Skill nguồn."))?;
                let targets=vec![crate::services::installer::UpdateConflictTargetInput{physical_key:request.physical_key.clone(),skill_uuid:skill,confirm_unmanaged_overwrite:false}];
                Ok(serde_json::to_value(crate::services::installer::update_conflict_apply_reviewed(&db,&ops,UpdateConflictApplyRequest{targets},Some((request,plan_id)))?)?)
            },_=>Err(AppError::validation("Thao tác không hợp lệ."))
        }
    }).await.map_err(|e|AppError::internal(e.to_string()))?;
    if result.is_ok(){emit_library_changed(&app,&state.db);}result
}

#[tauri::command]
pub async fn marketplace_discover(state:State<'_,AppBackendState>,query:String,page:usize,session_id:Option<String>)->AppResult<crate::services::marketplace::DiscoveryResult>{
    state.ops.cloud_scope(crate::services::marketplace::marketplace_discover_session(&state.db,&query,page,session_id.as_deref(),None)).await
}


#[tauri::command]
pub fn github_connection_status() -> crate::services::github_auth::Status {
    crate::services::github_auth::status()
}
#[tauri::command]
pub async fn github_connect(app: AppHandle, intent_id: Option<String>, expected_generation: Option<u64>) -> AppResult<crate::services::github_auth::Status> {
    use tauri_plugin_opener::OpenerExt;
    let browser = app.clone();
    let open = move |url| browser.opener().open_url(url, None::<&str>).map_err(|_|AppError::internal("Không mở được trình duyệt đăng nhập."));
    let result = if intent_id.is_none() && expected_generation.is_none() {
        crate::services::github_auth::connect(open).await
    } else {
        crate::services::github_auth::connect_with_intent(open, intent_id, expected_generation).await
    };
    let _=app.emit("github-connection-changed",crate::services::github_auth::status());
    result
}
#[tauri::command]
pub async fn github_disconnect(app: AppHandle) -> AppResult<crate::services::github_auth::Status> {
    let result=tokio::task::spawn_blocking(crate::services::github_auth::disconnect).await.map_err(|_|AppError::internal("Không ngắt được kết nối GitHub."))?;
    let _=app.emit("github-connection-changed",crate::services::github_auth::status());
    result
}
#[tauri::command]
pub fn github_cancel_connect(intent_id: Option<String>, expected_generation: Option<u64>) -> AppResult<()> {
    crate::services::github_auth::cancel_with_intent(intent_id, expected_generation)
}

#[cfg(test)]
mod editor_owner_tests {
    use super::*;
    #[test]
    fn f01_native_editor_owner_rejects_old_session_wrong_root_and_workspace() {
        let dir=tempfile::tempdir().unwrap();let db=Database::open(&dir.path().join("library")).unwrap();
        let context=EditorContext{workspace_uuid:db.get_meta("workspace_uuid").unwrap().unwrap(),storage_root:db.root_path().to_string_lossy().into(),session_id:uuid::Uuid::new_v4().to_string(),expected_draft:None,operation_id:None};
        let state=AppBackendState::new(db);
        assert!(state.editor_session("skill",Some(&context),false).is_err());
        drop(state.editor_session("skill",Some(&context),true).unwrap());
        drop(state.editor_session("skill",Some(&context),false).unwrap());
        let next=EditorContext{session_id:uuid::Uuid::new_v4().to_string(),..context.clone()};
        drop(state.editor_session("skill",Some(&next),true).unwrap());
        assert!(state.editor_session("skill",Some(&context),false).is_err());
        for bad in [EditorContext{storage_root:"/different-root".into(),..next.clone()},EditorContext{workspace_uuid:"different-workspace".into(),..next.clone()}] {
            assert!(state.editor_session("skill",Some(&bad),false).is_err());
        }
        let _moving=state.ops.dataset_lock.try_write().unwrap();assert!(state.dataset_read().is_err());
    }
}
