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

#[derive(Default)]
struct PendingChanges { event: Option<(u64, ExternalChangeEvent)>, running: bool }

// One bounded pending event per manager; never wait on dataset while on the notify thread.
fn enqueue_change(pending: Arc<Mutex<PendingChanges>>, db: Arc<Database>, ops: Arc<OperationManager>, generation: u64, event: ExternalChangeEvent, callback: Option<EventCallback>) {
    let mut state = pending.lock().unwrap();
    if let Some((epoch, current)) = &mut state.event {
        if *epoch != generation { *epoch = u64::MAX; current.changed_paths.clear(); current.overflow = true; }
        if *epoch == generation {
            for path in event.changed_paths { if current.changed_paths.len() < 256 && !current.changed_paths.contains(&path) { current.changed_paths.push(path); } else { current.overflow = true; } }
        }
        current.overflow |= event.overflow;
    } else { state.event = Some((generation, event)); }
    if state.running { return; }
    state.running = true;
    drop(state);
    std::thread::spawn(move || loop {
        let Some((generation, mut event)) = ({
            let mut state = pending.lock().unwrap();
            let event = state.event.take();
            if event.is_none() { state.running = false; }
            event
        }) else { return; };
        loop {
            if let Ok(guard) = ops.dataset_lock.try_read() {
                // A swap may have replaced roots: request an unscoped rescan, never publish old paths.
                if generation != ops.generation() { event.changed_paths.clear(); event.overflow = true; }
                let saved = super::scan_cache::remember_unscoped_rescan(&db.conn.lock().unwrap()).is_ok();
                drop(guard);
                if saved { break; }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(callback) = &callback { callback(event); }
    });
}

pub struct FileWatcherManager {
    configure: Mutex<()>,
    debouncer: Mutex<Option<Debouncer<notify::RecommendedWatcher>>>,
    watched_roots: Mutex<Vec<PathBuf>>,
    on_change: Mutex<Option<EventCallback>>,
    pending: Arc<Mutex<PendingChanges>>,
}

impl FileWatcherManager {
    pub fn new() -> Self {
        Self {
            configure: Mutex::new(()),
            debouncer: Mutex::new(None),
            watched_roots: Mutex::new(Vec::new()),
            on_change: Mutex::new(None),
            pending: Arc::new(Mutex::new(PendingChanges::default())),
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
        let pending = self.pending.clone();
        let generation = ops.generation();

        let debouncer_res = new_debouncer(
            Duration::from_millis(500),
            move |res: Result<Vec<DebouncedEvent>, notify::Error>| {
                match res {
                    Ok(events) => {
                        let mut external_paths = std::collections::BTreeSet::new();
                        let mut overflow = false;
                        for ev in events {
                            let p_str = crate::core::fs_atomic::canonicalize_best_effort(&ev.path).to_string_lossy().to_string();
                            if !ops_clone.is_recent_app_write(&p_str) {
                                if external_paths.len() >= 256 {
                                    overflow = true;
                                    break;
                                }
                                external_paths.insert(p_str);
                            }
                        }
                        if !external_paths.is_empty() {
                            enqueue_change(pending.clone(), db_clone.clone(), ops_clone.clone(), generation, ExternalChangeEvent {
                                changed_paths: external_paths.into_iter().collect(), overflow,
                                detected_at: chrono::Utc::now().to_rfc3339(),
                            }, cb_opt.clone());
                        }
                    }
                    Err(_err) => {
                        enqueue_change(pending.clone(), db_clone.clone(), ops_clone.clone(), generation, ExternalChangeEvent {
                            changed_paths: Vec::new(), overflow: true,
                            detected_at: chrono::Utc::now().to_rfc3339(),
                        }, cb_opt.clone());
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

#[cfg(test)]
mod repair_tests {
    use super::*;
    #[test]
    fn repair_ag04_event_waits_for_dataset_and_never_publishes_old_paths_after_swap() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("library")).unwrap());
        let ops = Arc::new(OperationManager::new());
        let before = db.get_meta(super::super::scan_cache::RESCAN_EPOCH_META).unwrap();
        let writer = ops.dataset_lock.try_write().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        enqueue_change(Arc::new(Mutex::new(PendingChanges::default())),db.clone(),ops.clone(),ops.generation(), ExternalChangeEvent {changed_paths:vec!["/old-root/skill".into()],overflow:false,detected_at:"qa".into()},Some(Arc::new(move |event| { let _=send.send(event); })));
        assert!(receive.recv_timeout(Duration::from_millis(30)).is_err());
        assert_eq!(db.get_meta(super::super::scan_cache::RESCAN_EPOCH_META).unwrap(),before);
        ops.invalidate_cloud();
        drop(writer);
        let event=receive.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(event.changed_paths.is_empty());assert!(event.overflow);
        assert_ne!(db.get_meta(super::super::scan_cache::RESCAN_EPOCH_META).unwrap(),before);
    }
}
