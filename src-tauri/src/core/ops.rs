use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex as AsyncMutex, RwLock as AsyncRwLock, Semaphore};

use crate::core::models::OperationProgressEvent;

#[derive(Debug, Clone)]
pub struct CancelHandle {
    flag: Arc<AtomicBool>,
}

impl CancelHandle {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

pub type ProgressSink = Arc<dyn Fn(OperationProgressEvent) + Send + Sync>;

/// Throttles progress emission to at most 5 updates/sec (§19).
pub struct ThrottledProgress {
    op_id: String,
    title: String,
    sink: Option<ProgressSink>,
    last_emit: Mutex<Option<Instant>>,
}

impl ThrottledProgress {
    pub fn new(op_id: impl Into<String>, title: impl Into<String>, sink: Option<ProgressSink>) -> Self {
        Self {
            op_id: op_id.into(),
            title: title.into(),
            sink,
            last_emit: Mutex::new(None),
        }
    }

    pub fn emit(&self, message: impl Into<String>, completed: usize, total: Option<usize>, force: bool) {
        let Some(sink) = &self.sink else { return };
        let now = Instant::now();
        {
            let mut last = self.last_emit.lock().unwrap();
            if !force {
                if let Some(prev) = *last {
                    if now.duration_since(prev) < Duration::from_millis(200) {
                        return;
                    }
                }
            }
            *last = Some(now);
        }
        let percent = total.map(|t| {
            if t == 0 {
                100
            } else {
                ((completed.min(t) * 100) / t).min(100) as u8
            }
        });
        sink(OperationProgressEvent {
            op_id: self.op_id.clone(),
            title: self.title.clone(),
            message: message.into(),
            percent,
            completed,
            total,
        });
    }
}

/// Manages §18 concurrency locks, per-physical-target serialization, migration exclusive lock, and cancellation.
pub struct OperationManager {
    active_cancels: Mutex<HashMap<String, CancelHandle>>,
    physical_locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    physical_locks_sync: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// Shared for normal operations; exclusive write lock for restore-replace / storage migration (§18)
    pub dataset_lock: AsyncRwLock<()>,
    pub dataset_lock_sync: Mutex<()>,
    /// Limits concurrent IO/scan/install workers to 2 (§18, §19)
    pub io_semaphore: Arc<Semaphore>,
    /// Single-flight guard for cloud sync per process (§18)
    pub sync_lock: AsyncMutex<()>,
    pub publishing: AsyncMutex<()>,
    generation: tokio::sync::watch::Sender<u64>,
    /// Suppresses FSEvents self-write false positives while app is committing files (§6.2)
    suppressed_paths: Mutex<HashMap<String, Instant>>,
}

impl OperationManager {
    pub fn new() -> Self {
        Self {
            active_cancels: Mutex::new(HashMap::new()),
            physical_locks: Mutex::new(HashMap::new()),
            physical_locks_sync: Mutex::new(HashMap::new()),
            dataset_lock: AsyncRwLock::new(()),
            dataset_lock_sync: Mutex::new(()),
            io_semaphore: Arc::new(Semaphore::new(2)),
            sync_lock: AsyncMutex::new(()),
            publishing: AsyncMutex::new(()),
            generation: tokio::sync::watch::channel(0).0,
            suppressed_paths: Mutex::new(HashMap::new()),
        }
    }

    // Call under the exclusive dataset lock, before swapping or restoring the store.
    pub fn invalidate_cloud(&self) {
        self.generation.send_modify(|v| *v = v.wrapping_add(1));
    }

    pub fn generation(&self) -> u64 {
        *self.generation.borrow()
    }

    // A future may access SQLite/CAS only during a poll. Never retain the dataset
    // guard while it is suspended on network I/O. A writer cancels the old future,
    // including one sleeping in a retry timer, before it can touch the new store.
    pub async fn cloud_scope<T>(
        &self,
        work: impl std::future::Future<Output = crate::core::error::AppResult<T>>,
    ) -> crate::core::error::AppResult<T> {
        use crate::core::error::AppError;
        let epoch = self.generation.subscribe();
        tokio::pin!(work);
        let guarded = std::future::poll_fn(|cx| {
            let Ok(_read) = self.dataset_lock.try_read() else {
                return std::task::Poll::Ready(Err(AppError::cancelled()));
            };
            if epoch.has_changed().unwrap_or(true) {
                return std::task::Poll::Ready(Err(AppError::cancelled()));
            }
            work.as_mut().poll(cx)
        });
        let mut cancel = epoch.clone();
        tokio::select! {
            biased;
            _ = cancel.changed() => Err(AppError::cancelled()),
            result = guarded => result,
        }
    }

    pub fn register_operation(&self, op_id: &str) -> CancelHandle {
        let handle = CancelHandle::new();
        self.active_cancels
            .lock()
            .unwrap()
            .insert(op_id.to_string(), handle.clone());
        handle
    }

    pub fn finish_operation(&self, op_id: &str) {
        self.active_cancels.lock().unwrap().remove(op_id);
    }

    pub fn cancel_operation(&self, op_id: &str) -> bool {
        if let Some(h) = self.active_cancels.lock().unwrap().get(op_id) {
            h.cancel();
            return true;
        }
        false
    }

    pub fn cancel_all(&self) {
        for h in self.active_cancels.lock().unwrap().values() {
            h.cancel();
        }
    }

    pub fn lock_for_physical_key(&self, key: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.physical_locks.lock().unwrap();
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    pub fn lock_for_physical_key_sync(&self, key: &str) -> Arc<Mutex<()>> {
        let path = key
            .strip_prefix("path:")
            .or_else(|| {
                key.strip_prefix("devino:")
                    .and_then(|s| s.split_once('|').map(|(_, p)| p))
            })
            .unwrap_or(key);
        let stable = crate::core::validation::normalize_key(path);
        let key = stable.as_str();
        let mut map = self.physical_locks_sync.lock().unwrap();
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    pub fn mark_app_write(&self, canonical_path: &str) {
        self.suppressed_paths
            .lock()
            .unwrap()
            .insert(canonical_path.to_string(), Instant::now());
    }

    pub fn is_recent_app_write(&self, canonical_path: &str) -> bool {
        let mut map = self.suppressed_paths.lock().unwrap();
        let now = Instant::now();
        map.retain(|_, t| now.duration_since(*t) < Duration::from_secs(3));
        map.keys().any(|k| {
            std::path::Path::new(canonical_path).starts_with(k)
                || std::path::Path::new(k).starts_with(canonical_path)
        })
    }
}

#[cfg(test)]
mod cloud_tests {
    use super::*;
    #[tokio::test]
    async fn suspended_network_releases_dataset_and_rejects_late_result() {
        let ops = OperationManager::new();
        let temp = tempfile::tempdir().unwrap();
        let db = crate::core::db::Database::open(&temp.path().join("source")).unwrap();
        db.set_meta("qa", "original").unwrap();
        let (send, recv) = tokio::sync::oneshot::channel::<()>();
        let work = ops.cloud_scope(async {
            let _ = recv.await;
            db.set_meta("qa", "stale callback")
        });
        tokio::pin!(work);
        tokio::select! {biased; _ = &mut work => panic!(), _ = tokio::task::yield_now() => ()}
        {
            assert_eq!(db.get_meta("qa").unwrap().as_deref(), Some("original"));
            let _writer = ops.dataset_lock.try_write().unwrap();
            ops.invalidate_cloud();
            let dest = temp.path().join("migrated");
            std::fs::create_dir_all(&dest).unwrap();
            crate::services::transfer::migrate_storage_root(&db, dest.to_str().unwrap()).unwrap();
            assert_eq!(
                db.root_path().canonicalize().unwrap(),
                dest.canonicalize().unwrap()
            );
        }
        let _ = send.send(());
        assert!(work.await.is_err());
        assert_eq!(db.get_meta("qa").unwrap().as_deref(), Some("original"));
        assert!(ops.dataset_lock.try_write().is_ok());
    }
    #[tokio::test]
    async fn publication_blocks_swap_but_not_library_reads() {
        let ops = OperationManager::new();
        let publication = ops.publishing.lock().await;
        assert!(ops.dataset_lock.try_read().is_ok());
        assert!(ops.publishing.try_lock().is_err());
        drop(publication);
        assert!(ops.publishing.try_lock().is_ok());
    }
}
