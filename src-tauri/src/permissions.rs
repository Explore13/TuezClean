//! Full Disk Access detection and the shortcut to grant it.
//!
//! macOS has no public API to query Full Disk Access. The reliable check is
//! to open a file that only processes with Full Disk Access may read. The TCC
//! database exists on every Mac and is protected exactly this way.

use std::fs::File;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use serde::Serialize;

use crate::error::{AppError, AppResult};

/// File readable only with Full Disk Access.
const PROTECTED_PROBE: &str = "/Library/Application Support/com.apple.TCC/TCC.db";

/// Deep link to System Settings → Privacy & Security → Full Disk Access.
const FULL_DISK_ACCESS_PANE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessStatus {
    Granted,
    Denied,
    /// The probe could not decide (e.g. probe file missing). Treated as not granted by the UI.
    Unknown,
}

/// Check Full Disk Access for the running app.
pub fn full_disk_access_status() -> AccessStatus {
    status_for_probe(Path::new(PROTECTED_PROBE))
}

/// Decide access from trying to open `probe`. Separate from the constant path so it is testable.
pub fn status_for_probe(probe: &Path) -> AccessStatus {
    match File::open(probe) {
        Ok(_) => AccessStatus::Granted,
        Err(err) if err.kind() == ErrorKind::PermissionDenied => AccessStatus::Denied,
        Err(err) => {
            log::warn!("Full Disk Access probe inconclusive: {err}");
            AccessStatus::Unknown
        }
    }
}

/// Open the Full Disk Access pane. The URL is a constant; no user input reaches the command.
pub fn open_full_disk_access_settings() -> AppResult<()> {
    let status = Command::new("/usr/bin/open")
        .arg(FULL_DISK_ACCESS_PANE)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(AppError::SystemSettings(status.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn readable_probe_means_granted() {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("probe.db");
        fs::write(&probe, b"x").unwrap();
        assert_eq!(status_for_probe(&probe), AccessStatus::Granted);
    }

    #[test]
    fn unreadable_probe_means_denied() {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("probe.db");
        fs::write(&probe, b"x").unwrap();
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(status_for_probe(&probe), AccessStatus::Denied);
        // Restore so tempdir cleanup can remove it.
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[test]
    fn missing_probe_means_unknown() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            status_for_probe(&dir.path().join("missing.db")),
            AccessStatus::Unknown
        );
    }

    #[test]
    fn status_serializes_snake_case() {
        assert_eq!(
            serde_json::to_value(AccessStatus::Granted).unwrap(),
            "granted"
        );
    }
}
