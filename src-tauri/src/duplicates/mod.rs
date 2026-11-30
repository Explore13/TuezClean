//! Duplicate files: same size from the index, then byte-identical by comparison.
//! Hard links (same file) and online-only files are never reported. Protected copies are
//! shown but cannot be selected; the UI always keeps at least one copy.

pub mod compare;
pub mod drive;

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde::Serialize;

use crate::error::AppResult;
use crate::index::IndexReader;
use compare::{ReadBudget, is_dataless, same_content};

/// Smallest file considered (smaller duplicates free little space).
pub const MIN_DUPLICATE_SIZE: i64 = 1_000_000;
/// Size groups examined, largest first.
pub const MAX_SIZE_GROUPS: u32 = 2_000;
/// Bytes read for comparisons before stopping (the report says it is partial).
pub const READ_BUDGET: u64 = 30_000_000_000;

/// Where a copy lives (shown as a badge).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Location {
    /// On this Mac only.
    Local,
    /// Inside the Google Drive for desktop folder.
    GoogleDrive,
    /// Inside iCloud Drive.
    Icloud,
    /// Another cloud provider folder (Dropbox, OneDrive…).
    OtherCloud,
}

pub fn location_of(path: &Path, home: &Path) -> Location {
    let storage = home.join("Library/CloudStorage");
    if path.starts_with(home.join("Library/Mobile Documents")) {
        return Location::Icloud;
    }
    match path
        .strip_prefix(&storage)
        .ok()
        .and_then(|r| r.components().next())
    {
        Some(first)
            if first
                .as_os_str()
                .to_string_lossy()
                .starts_with("GoogleDrive-") =>
        {
            Location::GoogleDrive
        }
        Some(first) if first.as_os_str().to_string_lossy().starts_with("iCloud") => {
            Location::Icloud
        }
        Some(_) => Location::OtherCloud,
        None => Location::Local,
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFile {
    pub path: String,
    pub name: String,
    pub modified: Option<i64>,
    pub location: Location,
    /// Protected copies are shown for context but cannot be removed.
    pub protected: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub size: i64,
    pub files: Vec<DuplicateFile>,
    /// Space freed by keeping one copy.
    pub reclaimable: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatesReport {
    pub groups: Vec<DuplicateGroup>,
    /// True when the read budget ran out before all candidates were checked.
    pub partial: bool,
    pub bytes_read: u64,
}

/// `is_protected` is asked per file (keeps the safety guard free for other work during long runs).
pub fn find(
    index: &IndexReader,
    is_protected: &dyn Fn(&Path) -> bool,
    home: &Path,
    read_limit: u64,
) -> AppResult<DuplicatesReport> {
    let mut budget = ReadBudget::new(read_limit);
    let mut groups = Vec::new();
    let mut partial = false;

    for size in index.duplicate_sizes(MIN_DUPLICATE_SIZE, MAX_SIZE_GROUPS)? {
        if budget.exhausted() {
            partial = true;
            break;
        }
        // Candidates that exist locally; one entry per real file (hard links share an inode).
        let mut seen_inodes = HashSet::new();
        let candidates: Vec<_> = index
            .files_with_sizes(&[size])?
            .into_iter()
            .filter(|e| {
                std::fs::symlink_metadata(&e.path).is_ok_and(|m| {
                    m.is_file() && !is_dataless(&m) && seen_inodes.insert((m.dev(), m.ino()))
                })
            })
            .collect();
        if candidates.len() < 2 {
            continue;
        }
        // Partition into classes of identical content.
        let mut classes: Vec<Vec<usize>> = Vec::new();
        for (i, entry) in candidates.iter().enumerate() {
            let mut placed = false;
            for class in &mut classes {
                let Some(&rep) = class.first() else { continue };
                let Some(rep_entry) = candidates.get(rep) else {
                    continue;
                };
                if same_content(
                    Path::new(&rep_entry.path),
                    Path::new(&entry.path),
                    &mut budget,
                )
                .unwrap_or(false)
                {
                    class.push(i);
                    placed = true;
                    break;
                }
            }
            if !placed {
                classes.push(vec![i]);
            }
            if budget.exhausted() {
                partial = true;
                break;
            }
        }
        for class in classes.into_iter().filter(|c| c.len() > 1) {
            let files: Vec<DuplicateFile> = class
                .iter()
                .filter_map(|&i| candidates.get(i))
                .map(|e| DuplicateFile {
                    // Cloud copies are protected by the guard (deleting there deletes in the cloud).
                    protected: is_protected(Path::new(&e.path)),
                    location: location_of(Path::new(&e.path), home),
                    path: e.path.clone(),
                    name: e.name.clone(),
                    modified: e.modified,
                })
                .collect();
            let removable = files.iter().filter(|f| !f.protected).count();
            // Nothing to free if every copy is protected; keep one copy otherwise.
            let freeable = if files.iter().any(|f| f.protected) {
                removable
            } else {
                removable.saturating_sub(1)
            };
            if freeable == 0 {
                continue;
            }
            groups.push(DuplicateGroup {
                size,
                reclaimable: size * i64::try_from(freeable).unwrap_or(0),
                files,
            });
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.reclaimable));
    Ok(DuplicatesReport {
        groups,
        partial,
        bytes_read: budget.used,
    })
}

#[cfg(test)]
mod tests;
