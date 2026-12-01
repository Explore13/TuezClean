//! Typed application errors.
//!
//! Every error that can reach the UI is an `AppError`. It serializes to
//! `{ "kind": "...", "message": "..." }` so the UI can branch on `kind` and
//! show `message` (plain language) to the user.

use serde::{Serialize, Serializer, ser::SerializeStruct};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Could not open System Settings: {0}")]
    SystemSettings(String),

    #[error("File system error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Index database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("The index is damaged ({0}). Run a new scan.")]
    CorruptIndex(String),

    #[error("No scan yet. Run a scan first.")]
    NoIndex,

    #[error("Item {0} is no longer in the index. Run a new scan.")]
    EntryNotFound(i64),

    #[error("A scan is already running.")]
    ScanRunning,

    #[error("Scan failed: {0}")]
    Scan(String),

    #[error("Could not read disk capacity: {0}")]
    Volume(String),

    #[error("{0} no longer exists. Run a new scan.")]
    PathMissing(String),

    #[error("Could not show the item in Finder: {0}")]
    Reveal(String),

    #[error("Invalid path: {0}")]
    InvalidPath(String),

    #[error("Spotlight search failed: {0}")]
    Spotlight(String),

    #[error("Could not open the item: {0}")]
    Open(String),

    #[error("Could not watch for changes: {0}")]
    Watch(String),

    #[error("Invalid settings: {0}")]
    InvalidSettings(String),

    #[error("Delete failed: {0}")]
    Delete(String),

    #[error("Could not put it back: {0}")]
    Undo(String),

    #[error("Cleanup rules are invalid: {0}")]
    Rules(String),

    #[error("Could not change the login item: {0}")]
    LoginItem(String),

    #[error("Cleanup tool failed: {0}")]
    Cleaner(String),

    #[error("Ask AI: {0}")]
    Explainer(String),
    #[error("Keychain: {0}")]
    Keychain(String),
}

impl AppError {
    /// Stable machine-readable identifier for the UI.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::SystemSettings(_) => "system_settings",
            Self::Io(_) => "io",
            Self::Database(_) => "database",
            Self::CorruptIndex(_) => "corrupt_index",
            Self::NoIndex => "no_index",
            Self::EntryNotFound(_) => "entry_not_found",
            Self::ScanRunning => "scan_running",
            Self::Scan(_) => "scan",
            Self::Volume(_) => "volume",
            Self::PathMissing(_) => "path_missing",
            Self::Reveal(_) => "reveal",
            Self::InvalidPath(_) => "invalid_path",
            Self::Spotlight(_) => "spotlight",
            Self::Open(_) => "open",
            Self::Watch(_) => "watch",
            Self::InvalidSettings(_) => "invalid_settings",
            Self::Delete(_) => "delete",
            Self::Undo(_) => "undo",
            Self::Rules(_) => "rules",
            Self::LoginItem(_) => "login_item",
            Self::Cleaner(_) => "cleaner",
            Self::Explainer(_) => "explainer",
            Self::Keychain(_) => "keychain",
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("AppError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_kind_and_message() {
        let err = AppError::SystemSettings("exit status 1".into());
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["kind"], "system_settings");
        assert_eq!(
            json["message"],
            "Could not open System Settings: exit status 1"
        );
    }

    #[test]
    fn io_errors_convert() {
        let err: AppError = std::io::Error::new(std::io::ErrorKind::NotFound, "gone").into();
        assert_eq!(err.kind(), "io");
    }
}
