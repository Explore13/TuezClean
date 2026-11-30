//! Removal back-ends. `Trasher` is a trait so tests (and dry runs) never touch the real Trash.

use std::path::{Path, PathBuf};

use objc2_foundation::{NSFileManager, NSString, NSURL};

use crate::error::{AppError, AppResult};

pub trait Trasher: Send + Sync {
    /// Move to the Trash. Returns where the item now is (needed for undo).
    fn trash(&self, path: &Path) -> AppResult<PathBuf>;
}

/// The real macOS Trash (same behaviour as Finder's "Move to Trash").
pub struct SystemTrash;

impl Trasher for SystemTrash {
    fn trash(&self, path: &Path) -> AppResult<PathBuf> {
        let path_str = path
            .to_str()
            .ok_or_else(|| AppError::Delete("path is not valid UTF-8".into()))?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path_str));
        let manager = NSFileManager::defaultManager();
        let mut resulting = None;
        manager
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting))
            .map_err(|err| AppError::Delete(err.localizedDescription().to_string()))?;
        resulting
            .and_then(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()))
            .ok_or_else(|| AppError::Delete("macOS did not report the Trash location".into()))
    }
}

/// Permanent removal. `remove_dir_all` does not follow symlinks; a symlink is removed as a link.
pub fn remove_permanently(path: &Path) -> AppResult<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn permanent_removal_of_a_symlink_keeps_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("keep");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("file"), b"x").unwrap();
        let link = dir.path().join("link");
        symlink(&target, &link).unwrap();
        remove_permanently(&link).unwrap();
        assert!(!link.exists());
        assert!(target.join("file").exists());
    }

    #[test]
    fn permanent_removal_of_folders_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache");
        std::fs::create_dir_all(folder.join("a/b")).unwrap();
        std::fs::write(folder.join("a/b/c"), b"x").unwrap();
        let file = dir.path().join("f.bin");
        std::fs::write(&file, b"x").unwrap();
        remove_permanently(&folder).unwrap();
        remove_permanently(&file).unwrap();
        assert!(!folder.exists() && !file.exists());
        assert!(remove_permanently(&file).is_err());
    }
}
