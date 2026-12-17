use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Mutex as AsyncMutex;

use crate::core::db::Database;
use crate::core::error::{AppError, AppResult};
use crate::core::models::{
    AgentDto, AppBootstrapDto, CatalogEntryDto, CatalogRepoDto, ConflictBackupDto,
    DeviceProfileDto, EditorDraftDto, FilePreviewDto, FileTreeEntryDto, GroupDto,
    ImportCandidateDto, ImportInspectDto, InstallPlanDto, InstallRecordDto, LogEntryDto,
    OperationSummaryDto, ScanRootDto, ScanRunResultDto, SkillDto, SyncAccountDto,
};
use crate::core::ops::OperationManager;
use crate::services::agents::{
    agent_delete as svc_agent_delete, agent_save as svc_agent_save,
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
    sync_account_status as svc_sync_account_status,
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
    editor_commit as svc_editor_commit, editor_discard_draft as svc_editor_discard_draft,
    editor_open as svc_editor_open, editor_save_draft as svc_editor_save_draft,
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
    marketplace_refresh_index as svc_marketplace_refresh_index,
    marketplace_remove_repo as svc_marketplace_remove_repo,
    marketplace_toggle_repo as svc_marketplace_toggle_repo,
    marketplace_update_skill as svc_marketplace_update_skill, MarketplaceDownloadRequest,
};
use crate::services::oauth::{
    complete_oauth_session, oauth_sign_out as svc_oauth_sign_out, start_oauth_session,
    OAuthConfig, OAuthSignInOutcome, OAuthStartResult, PendingOAuthSession,
};
use crate::services::scanner::{
    scan_adopt as svc_scan_adopt, scan_last_result, scan_start as svc_scan_start, ScanAdoptRequest,
    ScanStartOptions,
};
use crate::services::token_store::{MacOsKeychainStore, TokenStore};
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
    pub token_store: Arc<dyn TokenStore>,
    pub oauth_cancel: AsyncMutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub pending_oauth: Arc<AsyncMutex<Option<(u64, PendingOAuthSession)>>>,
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

    pub fn new(db: Database) -> Self {
        Self {
            db: Arc::new(db),
            ops: Arc::new(OperationManager::new()),
            watcher: Arc::new(FileWatcherManager::new()),
            token_store: Arc::new(MacOsKeychainStore::new()),
            oauth_cancel: AsyncMutex::new(None),
            pending_oauth: Arc::new(AsyncMutex::new(None)),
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

fn emit_sync_changed(app: &AppHandle, acc: &SyncAccountDto) {
    let _ = app.emit("sync-status-changed", acc);
}

fn sync_error_status<T>(
    app: &AppHandle,
    db: &crate::core::db::Database,
    result: AppResult<T>,
) -> AppResult<T> {
    let result = crate::services::cloud_sync::record_auth_error(db, result);
    if result.as_ref().is_err_and(|e| e.code == "GOOGLE_REAUTH") {
        if let Ok(account) = svc_sync_account_status(db) {
            emit_sync_changed(app, &account);
        }
    }
    result
}

// ============================================================================
// 1. BOOTSTRAP & SETTINGS
// ============================================================================

#[tauri::command]
pub fn app_bootstrap(state: State<'_, AppBackendState>) -> AppResult<AppBootstrapDto> {
    let _dataset = state.dataset_read()?;
    let db = &state.db;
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
    let last_scan = scan_last_result(db)?;
    let catalog_repos = svc_marketplace_list_repos(db)?;
    let catalog_entries = svc_marketplace_list_entries(db, "", None, None)?;
    let sync_account = svc_sync_account_status(db)?;
    let device_profiles = svc_device_profiles_list(db)?;
    let conflict_backups = svc_sync_list_conflict_backups(db)?;
    let pending_draft = get_pending_recovery_draft(db)?;
    let logs = db.list_logs(100)?;

    let mut capabilities = BTreeMap::new();
    capabilities.insert("scan_cache_requires_rescan".into(),
        crate::services::scanner::scan_cache_requires_rescan(db)?);
    capabilities.insert(
        "google_oauth_configured".into(),
        OAuthConfig::from_env().is_ok(),
    );
    capabilities.insert("real_backend".into(), true);
    capabilities.insert("watcher_active".into(), state.watcher.watched_count() > 0);

    Ok(AppBootstrapDto {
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
        sync_account,
        device_profiles,
        conflict_backups,
        pending_draft,
        logs,
        capabilities,
    })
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
        AppError::validation("Đang xác minh thay đổi trên Drive. Vui lòng thử lại.")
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
        AppError::validation("Đang xác minh thay đổi trên Drive. Vui lòng thử lại.")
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
pub fn editor_open(state: State<'_, AppBackendState>, skill_uuid: String) -> AppResult<EditorDraftDto> {
    let _dataset = state.dataset_read()?;
    svc_editor_open(&state.db, &skill_uuid)
}

#[tauri::command]
pub fn editor_save_draft(
    state: State<'_, AppBackendState>,
    skill_uuid: String,
    draft_text: String,
    dirty: Option<bool>,
) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_editor_save_draft(&state.db, &skill_uuid, &draft_text, dirty.unwrap_or(true))
}

#[tauri::command]
pub fn editor_discard_draft(state: State<'_, AppBackendState>, skill_uuid: String) -> AppResult<()> {
    let _dataset = state.dataset_read()?;
    svc_editor_discard_draft(&state.db, &skill_uuid)
}

#[tauri::command]
pub fn editor_commit(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    skill_uuid: String,
    draft_text: String,
    base_hash: String,
    keep_separate: bool,
) -> AppResult<EditorCommitResult> {
    let _dataset = state.dataset_read()?;
    let res = svc_editor_commit(&state.db, &skill_uuid, &draft_text, &base_hash, keep_separate)?;
    if matches!(res, EditorCommitResult::Saved { .. }) { emit_library_changed(&app, &state.db); }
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
pub fn agents_list(
    state: State<'_, AppBackendState>,
    probe_cli: Option<bool>,
) -> AppResult<Vec<AgentDto>> {
    let _dataset = state.dataset_read()?;
    svc_agents_list(&state.db, probe_cli.unwrap_or(false))
}

#[tauri::command]
pub fn agent_save(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    input: AgentSaveInput,
) -> AppResult<AgentDto> {
    let _dataset = state.dataset_read()?;
    let ag = svc_agent_save(&state.db, input)?;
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
    let opts = options.unwrap_or_default();
    let res = tokio::task::spawn_blocking(move || svc_scan_start(&db, &ops, opts, Some(&cancel)))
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
    let res = tokio::task::spawn_blocking(move || svc_update_conflict_apply(&db, &ops, request))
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
    let res = tokio::task::spawn_blocking(move || svc_uninstall_apply(&db, &ops, targets))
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
    state: State<'_, AppBackendState>,
    repo_id: Option<String>,
) -> AppResult<Vec<CatalogRepoDto>> {
    let _dataset = state.dataset_read()?;
    svc_marketplace_refresh_index(&state.db, repo_id.as_deref(), None).await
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
// 6. GOOGLE OAUTH, CLOUD SYNC, CONFLICT BACKUPS & CROSS-DEVICE RESTORE
// ============================================================================

#[tauri::command]
pub fn sync_account_status(state: State<'_, AppBackendState>) -> AppResult<SyncAccountDto> {
    let _dataset = state.dataset_read()?;
    svc_sync_account_status(&state.db)
}

#[tauri::command]
pub fn sync_set_settings(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    auto_sync: Option<bool>,
    paused: Option<bool>,
) -> AppResult<SyncAccountDto> {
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

#[tauri::command]
pub async fn oauth_start_signin(state: State<'_, AppBackendState>) -> AppResult<OAuthStartResult> {
    let mut slot = state.pending_oauth.try_lock()
        .map_err(|_| AppError::validation("Đang xử lý phiên Google. Vui lòng thử lại."))?;
    let generation = state.ops.generation();
    let cfg = OAuthConfig::from_env()?;
    let (start, session) = start_oauth_session(cfg).await?;
    *slot = Some((generation, session));
    Ok(start)
}

#[tauri::command]
pub async fn oauth_await_signin(
    app: AppHandle,
    state: State<'_, AppBackendState>,
    timeout_secs: Option<u64>,
) -> AppResult<OAuthSignInOutcome> {
    let mut cancel_slot = state.oauth_cancel.lock().await;
    let (generation, session) = state
        .pending_oauth
        .lock()
        .await
        .take()
        .ok_or_else(|| AppError::validation("Không có phiên đăng nhập Google đang chờ."))?;
    let (send, recv) = tokio::sync::oneshot::channel();
    *cancel_slot = Some(send);
    drop(cancel_slot);
    let _account_guard = state
        .ops
        .sync_lock
        .try_lock()
        .map_err(|_| AppError::validation("Đang đồng bộ. Vui lòng thử lại."))?;
    state
        .ops
        .cloud_scope(async {
            if generation != state.ops.generation() {
                return Err(AppError::cancelled());
            }
            let outcome = tokio::select! {
                biased;
                _ = recv => return Err(AppError::cancelled()),
                result = complete_oauth_session(
                &state.db,
                Arc::clone(&state.token_store),
                session,
                timeout_secs.unwrap_or(180),
            ) => result?,
            };
            if let Ok(acc) = svc_sync_account_status(&state.db) {
                emit_sync_changed(&app, &acc);
            }
            Ok(outcome)
        })
        .await
}

#[tauri::command]
pub async fn oauth_cancel_signin(state: State<'_, AppBackendState>) -> AppResult<()> {
    state.oauth_cancel.lock().await.take();
    *state.pending_oauth.lock().await = None;
    Ok(())
}

#[tauri::command]
pub async fn oauth_sign_out(
    app: AppHandle,
    state: State<'_, AppBackendState>,
) -> AppResult<SyncAccountDto> {
    // Serialize only OAuth handshakes during revocation. Storage migration is free
    // to proceed once the service has completed the local transaction.
    let mut cancel = state.oauth_cancel.lock().await;
    let mut slot = state.pending_oauth.try_lock()
        .map_err(|_| AppError::validation("Đang xử lý phiên Google. Vui lòng thử lại."))?;
    cancel.take();
    slot.take();
    drop(cancel);
    let cfg = OAuthConfig::from_env().ok();
    svc_oauth_sign_out(&state.db, &state.ops, &state.token_store, cfg.as_ref(),
        |account| emit_sync_changed(&app, account)).await
}

#[tauri::command]
pub async fn sync_probe(app: AppHandle, state: State<'_, AppBackendState>) -> AppResult<(bool, usize)> {
    state
        .ops
        .cloud_scope(async {
            let _sync = state.ops.sync_lock.lock().await;
            sync_error_status(
                &app, &state.db,
                crate::services::cloud_sync::probe_drive(&state.db, Arc::clone(&state.token_store))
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
                Arc::clone(&state.token_store),
                &mode,
                None,
                None,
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
                Arc::clone(&state.token_store),
                None,
                None,
            ).await;
            if result.is_err() {
                if let Ok(current) = svc_sync_account_status(&state.db) {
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
                Arc::clone(&state.token_store),
                mode.as_deref(),
                None,
                None,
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
) -> AppResult<SyncAccountDto> {
    state
        .ops
        .cloud_scope(async {
            let acc = svc_sync_delete_cloud_data(
                &state.db,
                &state.ops,
                Arc::clone(&state.token_store),
                None,
                None,
            )
            .await;
            if acc.is_err() {
                if let Ok(current) = svc_sync_account_status(&state.db) {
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
