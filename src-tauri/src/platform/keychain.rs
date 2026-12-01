//! TuezClean's own API keys in the macOS Keychain (SAFETY.md: only items under this service are
//! read or written; nothing else in the Keychain is touched). Keys never go to the UI or logs.

use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

use crate::error::{AppError, AppResult};

/// Keychain service for TuezClean's AI keys. Accounts are provider names (`openai`, `gemini`, …).
pub const SERVICE: &str = "dev.tuezclean.desktop.ai";
/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25_300;

fn keychain_error(err: &security_framework::base::Error) -> AppError {
    AppError::Keychain(format!("Keychain error {}", err.code()))
}

pub fn get(account: &str) -> AppResult<Option<String>> {
    match get_generic_password(SERVICE, account) {
        Ok(bytes) => Ok(String::from_utf8(bytes).ok()),
        Err(err) if err.code() == NOT_FOUND => Ok(None),
        Err(err) => Err(keychain_error(&err)),
    }
}

pub fn set(account: &str, key: &str) -> AppResult<()> {
    set_generic_password(SERVICE, account, key.as_bytes()).map_err(|e| keychain_error(&e))
}

pub fn delete(account: &str) -> AppResult<()> {
    match delete_generic_password(SERVICE, account) {
        Ok(()) => Ok(()),
        Err(err) if err.code() == NOT_FOUND => Ok(()),
        Err(err) => Err(keychain_error(&err)),
    }
}
