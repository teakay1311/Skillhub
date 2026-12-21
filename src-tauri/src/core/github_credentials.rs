//! Only the native backend handles the token bundle. No Library/SQLite/sync storage.
use super::error::{AppError, AppResult};

fn failure() -> AppError {
    AppError::conflict(
        "GITHUB_KEYCHAIN",
        "Cần mở lại kết nối GitHub",
        "Không thể đọc hoặc lưu token trong Keychain. Dữ liệu Thư viện được giữ nguyên.",
        None,
    )
}

#[cfg(target_os = "macos")]
fn options(service: &str, interactive: bool) -> security_framework::passwords::PasswordOptions {
    use core_foundation::{
        base::TCFType,
        string::{CFString, CFStringRef},
    };
    use security_framework_sys::item::kSecUseAuthenticationUI;
    #[link(name = "Security", kind = "framework")]
    extern "C" {
        static kSecUseAuthenticationUIFail: CFStringRef;
    }
    let mut options = security_framework::passwords::PasswordOptions::new_generic_password(
        service,
        "github-public-marketplace",
    );
    options.set_access_synchronized(Some(false));
    if !interactive {
        // This native attribute prevents startup/automatic refresh from opening Keychain UI.
        #[allow(deprecated)]
        unsafe {
            options.query.push((
                CFString::wrap_under_get_rule(kSecUseAuthenticationUI),
                CFString::wrap_under_get_rule(kSecUseAuthenticationUIFail).into_CFType(),
            ));
        }
    }
    options
}

pub fn load(service: &str, interactive: bool) -> AppResult<Vec<u8>> {
    #[cfg(test)]
    if qa_enabled() {
        return qa_store().lock().unwrap().clone().ok_or_else(failure);
    }
    #[cfg(target_os = "macos")]
    {
        security_framework::passwords::generic_password(options(service, interactive))
            .map_err(|_| failure())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, interactive);
        Err(failure())
    }
}
pub fn save(service: &str, bytes: &[u8], interactive: bool) -> AppResult<()> {
    #[cfg(test)]
    if qa_enabled() {
        QA_SAVE_POLICIES.lock().unwrap().push(interactive);
        let hook = QA_BEFORE_SAVE.lock().unwrap().take();
        if let Some(hook) = hook { hook(); }
        if QA_FAIL_SAVE.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(failure());
        }
        *qa_store().lock().unwrap() = Some(bytes.to_vec());
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        security_framework::passwords::set_generic_password_options(bytes, options(service, interactive))
            .map_err(|_| failure())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, bytes, interactive);
        Err(failure())
    }
}
pub fn delete(service: &str) -> AppResult<()> {
    #[cfg(test)]
    if qa_enabled() {
        if QA_FAIL_DELETE.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(failure());
        }
        *qa_store().lock().unwrap() = None;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        match security_framework::passwords::delete_generic_password_options(options(service, true))
        {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 => Ok(()),
            Err(_) => Err(failure()),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        Err(failure())
    }
}

#[cfg(test)]
fn qa_enabled() -> bool {
    std::env::var_os("SKILLHUB_AUTH_QA_CHILD").is_some()
}
#[cfg(test)]
pub(crate) static QA_FAIL_SAVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
pub(crate) static QA_FAIL_DELETE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
pub(crate) static QA_SAVE_POLICIES: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());
#[cfg(test)]
pub(crate) static QA_BEFORE_SAVE: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> = std::sync::Mutex::new(None);
#[cfg(test)]
fn qa_store() -> &'static std::sync::Mutex<Option<Vec<u8>>> {
    static STORE: std::sync::OnceLock<std::sync::Mutex<Option<Vec<u8>>>> =
        std::sync::OnceLock::new();
    STORE.get_or_init(Default::default)
}
