use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

use crate::core::error::{AppError, AppResult};

const KEYCHAIN_SERVICE: &str = "com.skillmanager.desktop";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenBundle {
    pub account_sub: String,
    pub email: String,
    pub display_name: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    pub scope: String,
    pub expires_at_epoch_secs: i64,
}

pub trait TokenStore: Send + Sync {
    fn save(&self, account_sub: &str, bundle: &TokenBundle) -> AppResult<()>;
    fn load(&self, account_sub: &str) -> AppResult<Option<TokenBundle>>;
    fn delete(&self, account_sub: &str) -> AppResult<()>;
}

/// Production macOS Keychain-backed store with in-memory session cache (§9, §17.1).
/// Never persists tokens to SQLite, JSON files, or logs.
pub struct MacOsKeychainStore {
    cache: Mutex<HashMap<String, TokenBundle>>,
}

impl MacOsKeychainStore {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    fn account_key(account_sub: &str) -> String {
        format!("google_oauth:{}", account_sub)
    }
}

impl Default for MacOsKeychainStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TokenStore for MacOsKeychainStore {
    fn save(&self, account_sub: &str, bundle: &TokenBundle) -> AppResult<()> {
        let json = serde_json::to_string(bundle)?;
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, &Self::account_key(account_sub))
            .map_err(|e| AppError::internal(format!("Không thể truy cập macOS Keychain: {}", e)))?;
        entry
            .set_password(&json)
            .map_err(|e| AppError::internal(format!("Không thể lưu token vào macOS Keychain: {}", e)))?;
        self.cache
            .lock()
            .unwrap()
            .insert(account_sub.to_string(), bundle.clone());
        Ok(())
    }

    fn load(&self, account_sub: &str) -> AppResult<Option<TokenBundle>> {
        if let Some(cached) = self.cache.lock().unwrap().get(account_sub).cloned() {
            return Ok(Some(cached));
        }
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, &Self::account_key(account_sub))
            .map_err(|e| AppError::internal(format!("Không thể truy cập macOS Keychain: {}", e)))?;
        match entry.get_password() {
            Ok(json) => {
                let bundle: TokenBundle = serde_json::from_str(&json)?;
                self.cache
                    .lock()
                    .unwrap()
                    .insert(account_sub.to_string(), bundle.clone());
                Ok(Some(bundle))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AppError::internal(format!(
                "Không thể đọc token từ macOS Keychain: {}",
                e
            ))),
        }
    }

    fn delete(&self, account_sub: &str) -> AppResult<()> {
        self.cache.lock().unwrap().remove(account_sub);
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, &Self::account_key(account_sub))
            .map_err(|e| AppError::internal(format!("Không thể truy cập macOS Keychain: {}", e)))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AppError::internal(format!(
                "Không thể xóa token khỏi macOS Keychain: {}",
                e
            ))),
        }
    }
}

/// Deterministic in-memory token store for headless tests.
pub struct InMemoryTokenStore {
    inner: Mutex<HashMap<String, TokenBundle>>,
}

impl InMemoryTokenStore {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for InMemoryTokenStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TokenStore for InMemoryTokenStore {
    fn save(&self, account_sub: &str, bundle: &TokenBundle) -> AppResult<()> {
        self.inner
            .lock()
            .unwrap()
            .insert(account_sub.to_string(), bundle.clone());
        Ok(())
    }

    fn load(&self, account_sub: &str) -> AppResult<Option<TokenBundle>> {
        Ok(self.inner.lock().unwrap().get(account_sub).cloned())
    }

    fn delete(&self, account_sub: &str) -> AppResult<()> {
        self.inner.lock().unwrap().remove(account_sub);
        Ok(())
    }
}
