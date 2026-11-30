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
}

impl AppError {
    /// Stable machine-readable identifier for the UI.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::SystemSettings(_) => "system_settings",
            Self::Io(_) => "io",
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
