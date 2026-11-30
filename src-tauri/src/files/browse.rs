//! Live folder listing for the file manager. Read-only: only `lstat` and `readdir`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::os::macos::fs::MetadataExt as MacMetadataExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::kind::{FileKind, classify, is_package};
use crate::error::{AppError, AppResult};
use crate::index::{ChildStat, FLAG_SUMMARIZED};

/// Safety cap for pathological folders; the UI says when a listing was cut.
pub const MAX_ENTRIES: usize = 50_000;

const SF_DATALESS: u32 = 0x4000_0000;
/// `UF_HIDDEN`: hidden in Finder even without a leading dot.
const UF_HIDDEN: u32 = 0x8000;

/// Source of folder sizes (the scan index). Abstracted so listing works and tests without an index.
pub trait FolderSizes {
    /// Indexed children of `dir`, keyed by raw name. Empty when the folder is not indexed.
    fn child_stats(&self, dir: &Path) -> HashMap<OsString, ChildStat>;
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub is_package: bool,
    /// Allocated bytes. Files: from disk. Folders: from the last scan, or `None`.
    pub size: Option<i64>,
    pub file_count: Option<i64>,
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub accessed: Option<i64>,
    pub dataless: bool,
    pub summarized: bool,
    pub kind: FileKind,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DirListing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<FsEntry>,
    /// Hidden items not included because `show_hidden` was off.
    pub hidden_count: usize,
    pub truncated: bool,
}

/// Turn user input into an absolute, existing path. Expands `~`; rejects relative paths and `..`.
pub fn resolve_user_path(input: &str, home: &Path) -> AppResult<PathBuf> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidPath("empty path".into()));
    }
    let path = if trimmed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    if !path.is_absolute() {
        return Err(AppError::InvalidPath(format!(
            "{trimmed} is not a full path"
        )));
    }
    if path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::CurDir
        )
    }) {
        return Err(AppError::InvalidPath(format!("{trimmed} contains . or ..")));
    }
    if fs::symlink_metadata(&path).is_err() {
        return Err(AppError::PathMissing(path.display().to_string()));
    }
    Ok(path)
}

pub fn list_directory(
    dir: &Path,
    show_hidden: bool,
    sizes: &dyn FolderSizes,
) -> AppResult<DirListing> {
    let meta = fs::metadata(dir).map_err(|_| AppError::PathMissing(dir.display().to_string()))?;
    if !meta.is_dir() {
        return Err(AppError::InvalidPath(format!(
            "{} is not a folder",
            dir.display()
        )));
    }
    let stats = sizes.child_stats(dir);
    let mut entries = Vec::new();
    let mut hidden_count = 0;
    let mut truncated = false;

    for item in fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let Ok(m) = item.metadata() else { continue };
        let name_os = item.file_name();
        let name = name_os.to_string_lossy().into_owned();
        let is_hidden = name.starts_with('.') || m.st_flags() & UF_HIDDEN != 0;
        if is_hidden && !show_hidden {
            hidden_count += 1;
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        let path = item.path();
        let is_dir = m.is_dir();
        let stat = stats.get(&name_os);
        let (size, file_count) = if is_dir {
            (stat.map(|s| s.size), stat.map(|s| s.file_count))
        } else {
            (
                Some(i64::try_from(m.blocks().saturating_mul(512)).unwrap_or(i64::MAX)),
                None,
            )
        };
        entries.push(FsEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            is_dir,
            is_symlink: m.file_type().is_symlink(),
            is_hidden,
            is_package: is_package(&path, is_dir),
            size,
            file_count,
            modified: Some(m.mtime()),
            created: Some(m.st_birthtime()),
            accessed: Some(m.atime()),
            dataless: m.st_flags() & SF_DATALESS != 0,
            summarized: stat.is_some_and(|s| s.flags & FLAG_SUMMARIZED != 0),
            kind: classify(&path, is_dir),
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(DirListing {
        path: dir.to_string_lossy().into_owned(),
        parent: dir.parent().map(|p| p.to_string_lossy().into_owned()),
        entries,
        hidden_count,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// No index available: folders show no size.
    struct NoSizes;
    impl FolderSizes for NoSizes {
        fn child_stats(&self, _dir: &Path) -> HashMap<OsString, ChildStat> {
            HashMap::new()
        }
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("Folder")).unwrap();
        fs::create_dir(root.join("Tool.app")).unwrap();
        fs::write(root.join("b.txt"), vec![0u8; 5000]).unwrap();
        fs::write(root.join("A.pdf"), b"x").unwrap();
        fs::write(root.join(".secret"), b"x").unwrap();
        symlink(root.join("Folder"), root.join("link")).unwrap();
        dir
    }

    struct FakeSizes(PathBuf);
    impl FolderSizes for FakeSizes {
        fn child_stats(&self, dir: &Path) -> HashMap<OsString, ChildStat> {
            if dir != self.0 {
                return HashMap::new();
            }
            HashMap::from([(
                OsString::from("Folder"),
                ChildStat {
                    id: 7,
                    size: 123_456,
                    file_count: 9,
                    flags: 0,
                },
            )])
        }
    }

    #[test]
    fn lists_folders_first_then_names_case_insensitively() {
        let dir = tree();
        let listing = list_directory(dir.path(), false, &NoSizes).unwrap();
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Folder", "Tool.app", "A.pdf", "b.txt", "link"]);
    }

    #[test]
    fn hides_dot_files_unless_asked() {
        let dir = tree();
        let hidden = list_directory(dir.path(), false, &NoSizes).unwrap();
        assert_eq!(hidden.hidden_count, 1);
        assert!(hidden.entries.iter().all(|e| e.name != ".secret"));
        let shown = list_directory(dir.path(), true, &NoSizes).unwrap();
        assert_eq!(shown.hidden_count, 0);
        assert!(
            shown
                .entries
                .iter()
                .any(|e| e.name == ".secret" && e.is_hidden)
        );
    }

    #[test]
    fn file_sizes_come_from_disk_and_folder_sizes_from_index() {
        let dir = tree();
        let listing = list_directory(dir.path(), false, &FakeSizes(dir.path().into())).unwrap();
        let folder = listing.entries.iter().find(|e| e.name == "Folder").unwrap();
        assert_eq!(folder.size, Some(123_456));
        assert_eq!(folder.file_count, Some(9));
        let app = listing
            .entries
            .iter()
            .find(|e| e.name == "Tool.app")
            .unwrap();
        assert_eq!(app.size, None, "not indexed → unknown");
        assert!(app.is_package);
        assert_eq!(app.kind, FileKind::Application);
        let txt = listing.entries.iter().find(|e| e.name == "b.txt").unwrap();
        assert!(txt.size.unwrap() >= 4096);
    }

    #[test]
    fn symlinks_are_listed_not_followed() {
        let dir = tree();
        let listing = list_directory(dir.path(), false, &NoSizes).unwrap();
        let link = listing.entries.iter().find(|e| e.name == "link").unwrap();
        assert!(link.is_symlink);
        assert!(!link.is_dir);
    }

    #[test]
    fn reports_parent_and_rejects_files() {
        let dir = tree();
        let listing = list_directory(dir.path(), false, &NoSizes).unwrap();
        assert_eq!(
            listing.parent.as_deref(),
            dir.path().parent().and_then(Path::to_str)
        );
        assert!(list_directory(&dir.path().join("b.txt"), false, &NoSizes).is_err());
        assert!(list_directory(&dir.path().join("nope"), false, &NoSizes).is_err());
    }

    #[test]
    fn resolves_user_paths_safely() {
        let dir = tree();
        let home = dir.path();
        assert_eq!(resolve_user_path("~", home).unwrap(), home);
        assert_eq!(
            resolve_user_path("~/Folder", home).unwrap(),
            home.join("Folder")
        );
        assert_eq!(
            resolve_user_path(&format!("  {}  ", home.join("A.pdf").display()), home).unwrap(),
            home.join("A.pdf")
        );
        assert!(matches!(
            resolve_user_path("relative/path", home),
            Err(AppError::InvalidPath(_))
        ));
        assert!(matches!(
            resolve_user_path(&format!("{}/Folder/../b.txt", home.display()), home),
            Err(AppError::InvalidPath(_))
        ));
        assert!(matches!(
            resolve_user_path("~/missing", home),
            Err(AppError::PathMissing(_))
        ));
        assert!(resolve_user_path("   ", home).is_err());
    }
}
