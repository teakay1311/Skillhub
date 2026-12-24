pub mod commands;
pub mod core;
pub mod services;

use std::sync::Arc;
use tauri::{Emitter, Manager};
use notify::Watcher;

use crate::commands::AppBackendState;
use crate::core::db::Database;

fn validate_qa_storage(identifier:&str,configured:Option<&std::path::Path>,root:&std::path::Path)->Result<(),std::io::Error>{
    if identifier!="com.skillhub.system-consistency.qa" && !identifier.starts_with("com.skillhub.system-consistency.qa."){return Ok(());}
    let valid=configured.is_some_and(|p|p.is_absolute()&&p==root&&p.canonicalize().ok().as_deref()==Some(p)&&p.parent().and_then(|p|p.file_name()).is_some_and(|n|n.to_string_lossy().starts_with("Skillhub-QA-system-")));
    if valid{Ok(())}else{Err(std::io::Error::other("QA app requires an explicit isolated SKILL_MANAGER_DATA_DIR; default library is blocked"))}
}

#[cfg(test)]
mod qa_isolation_tests {
    #[test]
    fn qa_relaunch_without_environment_cannot_open_default_library(){
        use super::validate_qa_storage;use std::path::Path;
        assert!(validate_qa_storage("com.skillhub.system-consistency.qa",None,Path::new("/Users/example/Library/Application Support/Skill Manager/library")).is_err());
        let t=tempfile::Builder::new().prefix("Skillhub-QA-system-").tempdir().unwrap();let root=t.path().canonicalize().unwrap().join("library");std::fs::create_dir(&root).unwrap();
        assert!(validate_qa_storage("com.skillhub.system-consistency.qa",Some(&root),&root).is_ok());
        assert!(validate_qa_storage("com.skillhub.system-consistency.qa",Some(&root),Path::new("/Users/example/library")).is_err());
        assert!(validate_qa_storage("com.skillhub.skillmanager",None,Path::new("/Users/example/library")).is_ok());
    }
}

pub(crate) static STARTED:std::sync::OnceLock<std::time::Instant>=std::sync::OnceLock::new();

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    STARTED.get_or_init(std::time::Instant::now);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let root = crate::core::db::startup_root().map_err(|e| std::io::Error::other(e.to_string()))?;
            validate_qa_storage(&app.config().identifier,std::env::var("SKILL_MANAGER_DATA_DIR").ok().as_deref().map(std::path::Path::new),&root)?;
            let db = Database::open(&root).map_err(|e| std::io::Error::other(e.to_string()))?;
            let state = AppBackendState::new(db);

            // Start OS file watcher & emit scan-external-changes to frontend (§16.4, AC72)
            let app_handle = app.handle().clone();
            state.watcher.set_callback(Arc::new(move |ev| {
                let _ = app_handle.emit("scan-external-changes", ev);
            }));
            let _ = state
                .watcher
                .reconfigure(Arc::clone(&state.db), Arc::clone(&state.ops));

            // Non-blocking startup maintenance GC (§17.4, §8.1)
            let gc_ops = Arc::clone(&state.ops);
            let gc_db = Arc::clone(&state.db);
            tauri::async_runtime::spawn(async move {
                let _ = tokio::task::spawn_blocking(move || {
                    let _guard = gc_ops.dataset_lock.blocking_read();
                    let _ = gc_db.gc_unreferenced_packages();
                    let _ = crate::services::marketplace::marketplace_prune_cache(&gc_db);
                })
                .await;
            });

            // Background Auto-Sync Scheduler (§17.4: 5s debounce, 60s min interval, 15m poll)
            let sync_db = Arc::clone(&state.db);
            let sync_ops = Arc::clone(&state.ops);
            let sync_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut last_auto_attempt = std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_secs(120))
                    .unwrap_or_else(std::time::Instant::now);
                let folder_changed=Arc::new(std::sync::atomic::AtomicBool::new(false));
                let mut watched=String::new();
                let mut folder_watcher:Option<notify::RecommendedWatcher>=None;
                let mut folder_dirty_since:Option<std::time::Instant>=None;
                loop {
                    if folder_changed.swap(false,std::sync::atomic::Ordering::AcqRel){folder_dirty_since=Some(std::time::Instant::now());}
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let _guard = sync_ops.dataset_lock.read().await;
                    let should_run = (|| -> bool {
                        let Ok(acc) = crate::services::cloud_sync::read_account(&sync_db,false) else {
                            return false;
                        };
                        if watched!=acc.folder_path {
                            folder_watcher=None;watched=acc.folder_path.clone();folder_dirty_since=None;
                            if !watched.is_empty() {
                                let changed=Arc::clone(&folder_changed);
                                if let Ok(mut watcher)=notify::recommended_watcher(move|event:Result<notify::Event,notify::Error>| {
                                    if event.is_ok(){changed.store(true,std::sync::atomic::Ordering::Release);}
                                }) {
                                    if watcher.watch(std::path::Path::new(&watched),notify::RecursiveMode::Recursive).is_ok(){folder_watcher=Some(watcher);}
                                }
                            }
                        }
                        // Retain the watcher; fallback polling still works if OS watch setup fails.
                        let _=&folder_watcher;
                        if !acc.connected || !acc.auto_sync || acc.paused || acc.needs_first_setup {
                            return false;
                        }
                        let elapsed_since_attempt = last_auto_attempt.elapsed().as_secs();
                        let dirty: bool = {
                            let conn = sync_db.conn.lock().unwrap();
                            conn.query_row(
                                "SELECT COALESCE(dirty_pending, 0) FROM sync_stores WHERE store_uuid = ?1",
                                rusqlite::params![acc.store_uuid.as_deref().unwrap_or("")],
                                |r| Ok(r.get::<_, i64>(0)? != 0),
                            )
                            .unwrap_or(false)
                        };
                        if elapsed_since_attempt>=60 && (folder_dirty_since.is_some_and(|t|t.elapsed().as_secs()>=5) || acc.state=="waiting_icloud") {
                            folder_dirty_since=None;return true;
                        }
                        if dirty {
                            let dirty_since = sync_db
                                .get_meta("sync_dirty_since")
                                .ok()
                                .flatten()
                                .and_then(|s| s.parse::<i64>().ok())
                                .unwrap_or(0);
                            let now_secs = chrono::Utc::now().timestamp();
                            if now_secs.saturating_sub(dirty_since) >= 5 && elapsed_since_attempt >= 60 {
                                return true;
                            }
                        }
                        // Periodic 15-minute poll (900s)
                        if elapsed_since_attempt >= 900 {
                            return true;
                        }
                        false
                    })();

                    let generation = sync_ops.generation();
                    drop(_guard);
                    if should_run {
                        let _ = sync_ops.cloud_scope(async {
                            if generation != sync_ops.generation() || !crate::services::cloud_sync::read_account(&sync_db,false)?.auto_sync {
                                return Ok(());
                            }
                            last_auto_attempt = std::time::Instant::now();
                            let store=crate::services::cloud_sync::sync_status(&sync_db)?.store_uuid;
                            let result = crate::services::cloud_sync::sync_now(
                                &sync_db,
                                &sync_ops,
                            )
                            .await;
                            if result.as_ref().is_err_and(|e|e.code!="CANCELLED") && generation == sync_ops.generation(){
                                if let Ok(account)=crate::services::cloud_sync::sync_status(&sync_db) {
                                    if account.store_uuid==store {let _=sync_app.emit("sync-status-changed",&account);}
                                }
                            }
                            if let Ok(outcome)=result {
                                let mut account=outcome.account;
                                if outcome.status=="conflicts" {
                                    if let Ok(paused)=crate::services::cloud_sync::sync_set_settings(&sync_db,None,Some(true)){account=paused;}
                                    let _=sync_app.emit("library-changed",serde_json::json!({}));
                                }
                                let _ = sync_app.emit("sync-status-changed", &account);
                                if outcome.status == "synced" {
                                    let _ = sync_app.emit(
                                        "library-changed",
                                        serde_json::json!({ "ts": chrono::Utc::now().to_rfc3339() }),
                                    );
                                }
                            }
                            Ok(())
                        }).await;
                    }
                }
            });

            let auth_path = app.path().app_local_data_dir()?.join("github-connection.state");
            let auth_namespace = app.config().identifier.clone();
            // Keychain restore never blocks bootstrap and is forbidden from showing UI.
            let auth_events=app.handle().clone();
            crate::services::github_auth::set_status_callback(Arc::new(move |status| {
                let _=auth_events.emit("github-connection-changed",status);
            }));
            let auth_app=app.handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                crate::services::github_auth::initialize(auth_path, auth_namespace);
                let _=auth_app.emit("github-connection-changed",crate::services::github_auth::status());
            });
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Bootstrap & Settings
            commands::github_connection_status,
            commands::github_connect,
            commands::github_disconnect,
            commands::github_cancel_connect,
            commands::app_bootstrap,
            commands::app_read_state,
            commands::agents_discover,
            commands::source_preview,
            commands::source_apply,
            commands::marketplace_discover,
            commands::scan_observation_detail,
            commands::marketplace_entry_detail,
            commands::marketplace_search_local,
            commands::settings_update,
            commands::settings_migrate_storage,
            commands::settings_create_backup,
            commands::settings_restore_backup,
            commands::logs_list,
            commands::logs_export,
            // Library Groups, Skills, Files & Editor
            commands::groups_list,
            commands::group_save,
            commands::group_delete,
            commands::skills_list,
            commands::skill_get,
            commands::skill_update_metadata,
            commands::skills_move_group,
            commands::skills_trash,
            commands::skill_restore_trash,
            commands::skill_purge_trash,
            commands::skill_list_files,
            commands::skill_read_file_preview,
            commands::skill_package_folder,
            commands::editor_open,
            commands::editor_read_draft,
            commands::editor_save_draft,
            commands::editor_discard_draft,
            commands::editor_commit,
            // Import / Export
            commands::import_inspect,
            commands::import_cancel,
            commands::import_commit,
            commands::export_skills,
            // Agents, Scan Roots, Scanner & Atomic Installer
            commands::agents_list,
            commands::agent_save,
            commands::agent_delete,
            commands::installations_list,
            commands::scan_roots_list,
            commands::scan_root_add,
            commands::scan_root_remove,
            commands::scan_start,
            commands::scan_adopt,
            commands::install_plan,
            commands::install_apply,
            commands::update_conflict_apply,
            commands::uninstall_apply,
            // Marketplace
            commands::marketplace_list_repos,
            commands::marketplace_add_repo,
            commands::marketplace_toggle_repo,
            commands::marketplace_remove_repo,
            commands::marketplace_refresh_index,
            commands::marketplace_list_entries,
            commands::marketplace_inspect_url,
            commands::marketplace_download,
            commands::marketplace_update_skill,
            // Folder Sync, Conflict Backups & Cross-Device Restore
            commands::sync_status,
            commands::sync_set_settings,
            commands::sync_folder_create,
            commands::sync_folder_connect,
            commands::sync_folder_disconnect,
            commands::sync_probe,
            commands::sync_first_setup,
            commands::sync_now,
            commands::sync_resolve_conflict,
            commands::sync_delete_cloud_data,
            commands::sync_list_conflict_backups,
            commands::sync_restore_conflict_backup,
            commands::sync_delete_conflict_backup,
            commands::device_profiles_list,
            commands::device_profile_rename,
            commands::device_profile_remove,
            commands::cloud_restore_plan,
            commands::cloud_restore_apply,
            // Operation Cancellation
            commands::operation_cancel,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
