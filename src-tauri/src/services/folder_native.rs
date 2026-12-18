//! Foundation access to user-selected folders; no CloudKit container or entitlement.
use crate::core::error::{AppError, AppResult};
use block2::StackBlock;
use objc2::{
    rc::Retained,
    runtime::{AnyObject, Bool},
    AnyThread,
};
use objc2_foundation::{
    NSData, NSError, NSFileCoordinator, NSFileCoordinatorReadingOptions,
    NSFileCoordinatorWritingOptions, NSNumber, NSString, NSURLBookmarkCreationOptions,
    NSURLBookmarkResolutionOptions, NSURLIsUbiquitousItemKey, NSURLUbiquitousItemIsUploadedKey,
    NSURL,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

pub fn waiting(message: impl Into<String>) -> AppError {
    AppError::network("ICLOUD_WAITING", "Đang chờ iCloud Drive", message, Some(60))
}

fn url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn native_error(error: Retained<NSError>) -> AppError {
    waiting(error.localizedDescription().to_string())
}

pub fn bookmark(path: &Path) -> AppResult<Vec<u8>> {
    url(path)
        .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
            NSURLBookmarkCreationOptions::empty(),
            None,
            None,
        )
        .map(|v| v.to_vec())
        .map_err(native_error)
}

pub fn resolve(data: &[u8]) -> AppResult<PathBuf> {
    let mut stale = Bool::NO;
    let resolved = unsafe {
        NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
            &NSData::with_bytes(data),
            NSURLBookmarkResolutionOptions::WithoutUI,
            None,
            &mut stale,
        )
    }
    .map_err(native_error)?;
    if stale.as_bool() {
        return Err(AppError::permission(
            "Liên kết thư mục đã cũ. Hãy chọn lại đúng kho iCloud.",
        ));
    }
    resolved
        .path()
        .map(|p| PathBuf::from(p.to_string()))
        .ok_or_else(|| AppError::permission("Không xác định được thư mục đã chọn."))
}

fn resource_bool(path: &Path, uploaded: bool) -> AppResult<Option<bool>> {
    let mut value: Option<Retained<AnyObject>> = None;
    unsafe {
        url(path).getResourceValue_forKey_error(
            &mut value,
            if uploaded {
                NSURLUbiquitousItemIsUploadedKey
            } else {
                NSURLIsUbiquitousItemKey
            },
        )
    }
    .map_err(native_error)?;
    Ok(value
        .as_ref()
        .and_then(|v| v.downcast_ref::<NSNumber>())
        .map(|n| n.boolValue()))
}

pub fn is_icloud(path: &Path) -> AppResult<bool> {
    Ok(resource_bool(path, false)? == Some(true))
}
pub fn uploaded(path: &Path) -> AppResult<Option<bool>> {
    #[cfg(test)] { let _=path; Ok(Some(true)) }
    #[cfg(not(test))] { resource_bool(path, true) }
}

/// One coordinator per operation. Its scoped watchdog only calls Apple's
/// cancellation API; the strong reference outlives the watchdog.
pub fn coordinated<T>(
    path: &Path,
    write: bool,
    action: impl FnOnce(&Path) -> AppResult<T>,
) -> AppResult<T> {
    coordinated_options(
        path,
        NSFileCoordinatorWritingOptions::empty(),
        write,
        action,
    )
}

pub fn coordinated_delete<T>(
    path: &Path,
    action: impl FnOnce(&Path) -> AppResult<T>,
) -> AppResult<T> {
    coordinated_options(
        path,
        NSFileCoordinatorWritingOptions::ForDeleting,
        true,
        action,
    )
}

fn coordinated_options<T>(
    path: &Path,
    options: NSFileCoordinatorWritingOptions,
    write: bool,
    action: impl FnOnce(&Path) -> AppResult<T>,
) -> AppResult<T> {
    let coordinator = NSFileCoordinator::initWithFilePresenter(NSFileCoordinator::alloc(), None);
    let result = RefCell::new(None);
    let action = RefCell::new(Some(action));
    let timed_out = AtomicBool::new(false);
    let mut error: Option<Retained<NSError>> = None;
    std::thread::scope(|scope| {
        let (done, receiver) = mpsc::channel();
        let pointer = Retained::as_ptr(&coordinator) as usize;
        let timed_out_ref = &timed_out;
        scope.spawn(move || {
            if receiver.recv_timeout(Duration::from_secs(30)).is_err() {
                timed_out_ref.store(true, Ordering::Release);
                // SAFETY: the owning reference remains alive until this scoped
                // thread joins; NSFileCoordinator supports cross-thread cancel.
                unsafe {
                    (&*(pointer as *const NSFileCoordinator)).cancel();
                }
            }
        });
        let accessor = StackBlock::new(|actual: std::ptr::NonNull<NSURL>| {
            if timed_out.load(Ordering::Acquire) {
                return;
            }
            let actual = unsafe { actual.as_ref() };
            let value = actual
                .path()
                .ok_or_else(|| AppError::permission("Đường dẫn phối hợp không hợp lệ."))
                .and_then(|p| {
                    action.borrow_mut().take().ok_or_else(AppError::cancelled)?(Path::new(
                        &p.to_string(),
                    ))
                });
            *result.borrow_mut() = Some(value);
        });
        if write {
            coordinator.coordinateWritingItemAtURL_options_error_byAccessor(
                &url(path),
                options,
                Some(&mut error),
                &accessor,
            );
        } else {
            coordinator.coordinateReadingItemAtURL_options_error_byAccessor(
                &url(path),
                NSFileCoordinatorReadingOptions::empty(),
                Some(&mut error),
                &accessor,
            );
        }
        let _ = done.send(());
    });
    if timed_out.load(Ordering::Acquire) {
        return Err(waiting(
            "Truy cập thư mục quá 30 giây; dữ liệu cục bộ được giữ nguyên.",
        ));
    }
    if let Some(e) = error {
        return Err(native_error(e));
    }
    result
        .into_inner()
        .unwrap_or_else(|| Err(waiting("iCloud chưa cung cấp tệp để truy cập.")))
}

pub fn hostname_fallback() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            std::process::Command::new("/bin/hostname")
                .output()
                .ok()
                .filter(|v| v.status.success())
                .map(|v| String::from_utf8_lossy(&v.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Mac".into())
        })
}

/// Query the actual volume rather than assuming every APFS volume ignores case.
pub fn case_sensitive(path:&Path)->AppResult<bool> {
    let mut ancestor=path;
    while !ancestor.exists() {ancestor=ancestor.parent().ok_or_else(||AppError::validation("Không xác định được volume."))?;}
    let mut value:Option<Retained<AnyObject>>=None;
    unsafe {url(ancestor).getResourceValue_forKey_error(&mut value,objc2_foundation::NSURLVolumeSupportsCaseSensitiveNamesKey)}.map_err(native_error)?;
    value.as_ref().and_then(|v|v.downcast_ref::<NSNumber>()).map(|n|n.boolValue()).ok_or_else(||AppError::validation("Không xác định được quy tắc tên trên volume."))
}

pub fn request_download(path:&Path)->AppResult<()> {
    #[cfg(not(test))]
    {objc2_foundation::NSFileManager::defaultManager().startDownloadingUbiquitousItemAtURL_error(&url(path)).map_err(native_error)?;}
    #[cfg(test)] let _=path;
    Ok(())
}
