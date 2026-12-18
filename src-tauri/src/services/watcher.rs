use notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, DebouncedEvent, Debouncer};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::core::db::Database;
use crate::core::error::AppResult;
use crate::core::ops::OperationManager;
use crate::services::agents::collect_authorized_scan_roots;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalChangeEvent {
    pub changed_paths: Vec<String>,
    pub overflow: bool,
    pub detected_at: String,
}

type EventCallback = Arc<dyn Fn(ExternalChangeEvent) + Send + Sync>;

pub struct FileWatcherManager {
    configure: Mutex<()>,
    debouncer: Mutex<Option<Debouncer<notify::RecommendedWatcher>>>,
    watched_roots: Mutex<Vec<PathBuf>>,
    on_change: Mutex<Option<EventCallback>>,
}

impl FileWatcherManager {
    pub fn new() -> Self {
        Self {
            configure: Mutex::new(()),
            debouncer: Mutex::new(None),
            watched_roots: Mutex::new(Vec::new()),
            on_change: Mutex::new(None),
        }
    }

    pub fn set_callback(&self, cb: EventCallback) {
        *self.on_change.lock().unwrap() = Some(cb);
    }

    pub fn stop(&self) {
        let _lock = self.configure.lock().unwrap();
        self.clear();
    }

    fn clear(&self) {
        *self.debouncer.lock().unwrap() = None;
        self.watched_roots.lock().unwrap().clear();
    }

    /// Reconfigures OS file watching on all existing authorized scan roots with 500ms debounce (§16.4, AC72).
    pub fn reconfigure(&self, db: Arc<Database>, ops: Arc<OperationManager>) -> AppResult<usize> {
        let _lock = self.configure.lock().unwrap();
        let enabled = db.get_meta("watch_enabled")?.as_deref() != Some("0");
        if !enabled {
            self.clear();
            return Ok(0);
        }

        let roots = collect_authorized_scan_roots(&db, None, true)?;
        let mut unique_paths: Vec<PathBuf> = Vec::new();
        for spec in roots {
            if spec.path.exists() && spec.path.is_dir() && !unique_paths.contains(&spec.path) {
                unique_paths.push(spec.path);
            }
        }

        unique_paths.sort_by_key(|p|p.components().count());
        let mut roots=Vec::<PathBuf>::new();
        for path in unique_paths {if !roots.iter().any(|parent|path.starts_with(parent)){roots.push(path);}}
        let unique_paths=roots;

        let cb_opt = self.on_change.lock().unwrap().clone();
        let db_clone = Arc::clone(&db);
        let ops_clone = Arc::clone(&ops);

        let debouncer_res = new_debouncer(
            Duration::from_millis(500),
            move |res: Result<Vec<DebouncedEvent>, notify::Error>| {
                match res {
                    Ok(events) => {
                        let mut external_paths = std::collections::BTreeSet::new();
                        let mut overflow = false;
                        for ev in events {
                            let p_str = ev.path.to_string_lossy().to_string();
                            if !ops_clone.is_recent_app_write(&p_str) {
                                if external_paths.len() >= 256 {
                                    overflow = true;
                                    break;
                                }
                                external_paths.insert(p_str);
                            }
                        }
                        if !external_paths.is_empty() {
                            let _ = super::scan_cache::remember_unscoped_rescan(&db_clone.conn.lock().unwrap());
                            if let Some(ref cb) = cb_opt {
                                cb(ExternalChangeEvent {
                                    changed_paths: external_paths.into_iter().collect(),
                                    overflow,
                                    detected_at: chrono::Utc::now().to_rfc3339(),
                                });
                            }
                        }
                    }
                    Err(_err) => {
                        // Queue overflow or backend error -> mark needs_rescan without crashing (§16.4)
                        let _ = super::scan_cache::remember_unscoped_rescan(&db_clone.conn.lock().unwrap());
                        if let Some(ref cb) = cb_opt {
                            cb(ExternalChangeEvent {
                                changed_paths: Vec::new(),
                                overflow: true,
                                detected_at: chrono::Utc::now().to_rfc3339(),
                            });
                        }
                    }
                }
            },
        );

        let mut debouncer = match debouncer_res {
            Ok(d) => d,
            Err(_) => {
                // Non-fatal fallback if OS watcher limit hit
                let _ = super::scan_cache::remember_unscoped_rescan(&db.conn.lock().unwrap());
                return Ok(0);
            }
        };

        let mut active_count = 0usize;
        let mut watched = Vec::new();
        for path in unique_paths {
            if debouncer.watcher().watch(&path, RecursiveMode::Recursive).is_ok() {
                active_count += 1;
                watched.push(path);
            }
        }

        *self.debouncer.lock().unwrap() = Some(debouncer);
        *self.watched_roots.lock().unwrap() = watched;
        Ok(active_count)
    }

    pub fn watched_count(&self) -> usize {
        self.watched_roots.lock().unwrap().len()
    }
}

impl Default for FileWatcherManager {
    fn default() -> Self {
        Self::new()
    }
}
