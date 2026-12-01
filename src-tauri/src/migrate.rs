//! One-time copy of data saved under the app's previous name (DiskPilot, `dev.diskpilot.desktop`).
//! The old folder is only read, never changed or removed. Runs before anything else opens the data folder.

use std::fs;
use std::io;
use std::path::Path;

use crate::actions::log::LOG_FILE;
use crate::index::INDEX_FILE;
use crate::monitor::STATE_FILE;
use crate::monitor::trend::TREND_FILE;
use crate::settings::SETTINGS_FILE;

pub const LEGACY_IDENTIFIER: &str = "dev.diskpilot.desktop";

const FILES: [&str; 5] = [SETTINGS_FILE, LOG_FILE, STATE_FILE, TREND_FILE, INDEX_FILE];

/// Copy the old app's files into `data_dir` (a sibling folder named after the new identifier).
/// Skipped when the new folder already holds any of them. Returns how many files were copied.
pub fn copy_legacy_data(data_dir: &Path) -> io::Result<usize> {
    let Some(parent) = data_dir.parent() else {
        return Ok(0);
    };
    let legacy = parent.join(LEGACY_IDENTIFIER);
    if legacy == data_dir || !legacy.is_dir() {
        return Ok(0);
    }
    if FILES.iter().any(|f| data_dir.join(f).exists()) {
        return Ok(0);
    }
    fs::create_dir_all(data_dir)?;
    let mut copied = 0;
    for name in FILES {
        let from = legacy.join(name);
        if !fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) {
            continue;
        }
        // Copy to a temp name, then rename: a crash never leaves a half-copied file.
        let temp = data_dir.join(format!("{name}.migrating"));
        fs::copy(&from, &temp)?;
        fs::rename(&temp, data_dir.join(name))?;
        copied += 1;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_old_files_once_and_leaves_the_old_folder_alone() {
        let root = tempfile::tempdir().unwrap();
        let legacy = root.path().join(LEGACY_IDENTIFIER);
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join(SETTINGS_FILE), b"{\"showHidden\":true}").unwrap();
        fs::write(legacy.join(LOG_FILE), b"[]").unwrap();
        let new_dir = root.path().join("dev.tuezclean.desktop");

        assert_eq!(copy_legacy_data(&new_dir).unwrap(), 2);
        assert_eq!(
            fs::read(new_dir.join(SETTINGS_FILE)).unwrap(),
            b"{\"showHidden\":true}"
        );
        assert!(legacy.join(SETTINGS_FILE).exists(), "old file kept");
        assert!(!new_dir.join(format!("{SETTINGS_FILE}.migrating")).exists());

        // Second launch: new data exists, nothing is copied over it.
        fs::write(new_dir.join(SETTINGS_FILE), b"{}").unwrap();
        fs::write(legacy.join(TREND_FILE), b"[]").unwrap();
        assert_eq!(copy_legacy_data(&new_dir).unwrap(), 0);
        assert_eq!(fs::read(new_dir.join(SETTINGS_FILE)).unwrap(), b"{}");
        assert!(!new_dir.join(TREND_FILE).exists());
    }

    #[test]
    fn nothing_to_do_without_an_old_folder() {
        let root = tempfile::tempdir().unwrap();
        let new_dir = root.path().join("dev.tuezclean.desktop");
        assert_eq!(copy_legacy_data(&new_dir).unwrap(), 0);
        assert!(!new_dir.exists());
    }
}
