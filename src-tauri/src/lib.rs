pub mod commands;
pub mod core;
pub mod services;

use std::sync::Arc;
use tauri::{Emitter, Manager};

use crate::commands::AppBackendState;
use crate::core::db::Database;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let root = crate::core::db::startup_root().map_err(|e| std::io::Error::other(e.to_string()))?;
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
            let sync_store = Arc::clone(&state.token_store);
            let sync_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut last_auto_attempt = std::time::Instant::now()
                    .checked_sub(std::time::Duration::from_secs(120))
                    .unwrap_or_else(std::time::Instant::now);
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let _guard = sync_ops.dataset_lock.read().await;
                    let should_run = (|| -> bool {
                        let Ok(acc) = crate::services::cloud_sync::read_account(&sync_db,false) else {
                            return false;
                        };
                        if !acc.signed_in || !acc.auto_sync || acc.paused || acc.needs_first_setup {
                            return false;
                        }
                        if crate::services::oauth::OAuthConfig::from_env().is_err() {
                            return false;
                        }
                        let elapsed_since_attempt = last_auto_attempt.elapsed().as_secs();
                        let dirty: bool = {
                            let conn = sync_db.conn.lock().unwrap();
                            conn.query_row(
                                "SELECT COALESCE(dirty_pending, 0) FROM sync_accounts WHERE account_sub = ?1",
                                rusqlite::params![acc.account_sub.as_deref().unwrap_or("")],
                                |r| Ok(r.get::<_, i64>(0)? != 0),
                            )
                            .unwrap_or(false)
                        };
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
                            let result = crate::services::cloud_sync::sync_now(
                                &sync_db,
                                &sync_ops,
                                Arc::clone(&sync_store),
                                None,
                                None,
                            )
                            .await;
                            if result.as_ref().is_err_and(|e|e.code=="GOOGLE_REAUTH"){
                                if let Ok(account)=crate::services::cloud_sync::sync_account_status(&sync_db) {
                                    let _=sync_app.emit("sync-status-changed",&account);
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

            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Bootstrap & Settings
            commands::app_bootstrap,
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
            // Google OAuth, Cloud Sync, Conflict Backups & Cross-Device Restore
            commands::sync_account_status,
            commands::sync_set_settings,
            commands::oauth_start_signin,
            commands::oauth_await_signin,
            commands::oauth_cancel_signin,
            commands::oauth_sign_out,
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
