//! Google Drive (Mode A, no sign-in): find files on this Mac that are also in Drive.
//!
//! The local Drive for desktop folder lists every Drive file; most are online-only
//! placeholders. Only metadata (name, size, flags) is read there. Contents are compared
//! only when the Drive copy is already downloaded — placeholders are never opened.
//! Files inside the Drive folder are never offered for deletion (that deletes from Drive).

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::compare::{ReadBudget, is_dataless, same_content};
use crate::error::AppResult;
use crate::index::IndexReader;
use crate::safety::Guard;

/// Drive files smaller than this are ignored (little to gain, many false matches).
pub const MIN_MATCH_SIZE: u64 = 100_000;
/// Same size but different name only counts from this size up.
pub const MIN_POSSIBLE_SIZE: u64 = 10_000_000;
/// Downloaded Drive files from this size up are listed as "using local space".
pub const MIN_DOWNLOADED_SIZE: u64 = 50_000_000;
const MAX_DRIVE_ENTRIES: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveFile {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// Online-only placeholder (not stored on this Mac).
    pub dataless: bool,
}

/// Where Drive file information comes from. Mode A: the local folder. A Google API
/// source (Mode B) can implement this later without changing the matcher.
pub trait DriveSource {
    fn roots(&self) -> Vec<PathBuf>;
    fn files(&self) -> Vec<DriveFile>;
}

/// Drive for desktop folders: `~/Library/CloudStorage/GoogleDrive-<account>`.
pub struct LocalFolderSource {
    roots: Vec<PathBuf>,
}

impl LocalFolderSource {
    pub fn discover(home: &Path) -> Self {
        let roots = fs::read_dir(home.join("Library/CloudStorage"))
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("GoogleDrive-"))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default();
        Self { roots }
    }

    #[cfg(test)]
    pub fn with_roots(roots: Vec<PathBuf>) -> Self {
        Self { roots }
    }
}

impl DriveSource for LocalFolderSource {
    fn roots(&self) -> Vec<PathBuf> {
        self.roots.clone()
    }

    /// Metadata-only walk: `readdir` + `lstat`. File contents are never read.
    fn files(&self) -> Vec<DriveFile> {
        let mut out = Vec::new();
        let mut stack = self.roots.clone();
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if out.len() >= MAX_DRIVE_ENTRIES {
                    return out;
                }
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_dir() {
                    stack.push(entry.path());
                } else if meta.is_file() && meta.len() >= MIN_MATCH_SIZE {
                    out.push(DriveFile {
                        name: entry.file_name().to_string_lossy().into_owned(),
                        path: entry.path(),
                        size: meta.len(),
                        dataless: is_dataless(&meta),
                    });
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Same size, different name.
    Possible,
    /// Same name and size; Drive copy not downloaded, so contents not compared.
    Likely,
    /// Byte-for-byte identical.
    Exact,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DriveMatch {
    pub local_path: String,
    pub local_name: String,
    pub size: i64,
    pub drive_path: String,
    pub confidence: Confidence,
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedDriveFile {
    pub path: String,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DriveReport {
    /// Drive folders found on this Mac (empty when Drive for desktop is not set up).
    pub accounts: Vec<String>,
    pub drive_files: usize,
    pub matches: Vec<DriveMatch>,
    /// Large Drive files stored on this Mac ("make online-only" in Finder frees the space).
    pub downloaded: Vec<DownloadedDriveFile>,
}

pub fn match_drive(
    index: &IndexReader,
    source: &dyn DriveSource,
    guard: &Guard,
    read_limit: u64,
) -> AppResult<DriveReport> {
    let roots = source.roots();
    let drive = source.files();
    let mut by_size: HashMap<u64, Vec<&DriveFile>> = HashMap::new();
    for f in &drive {
        by_size.entry(f.size).or_default().push(f);
    }
    let sizes: Vec<i64> = by_size
        .keys()
        .filter_map(|s| i64::try_from(*s).ok())
        .collect();
    let mut budget = ReadBudget::new(read_limit);
    let mut matches = Vec::new();

    for local in index.files_with_sizes(&sizes)? {
        let local_path = Path::new(&local.path);
        // Never suggest files inside the Drive folder itself, or protected files.
        if roots.iter().any(|r| local_path.starts_with(r))
            || guard.check_static(local_path).is_err()
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(local_path) else {
            continue;
        };
        if !meta.is_file() || is_dataless(&meta) {
            continue;
        }
        let Some(candidates) = by_size.get(&meta.len()) else {
            continue;
        };
        let mut best: Option<(Confidence, &DriveFile)> = None;
        for d in candidates {
            let confidence = if d.name.eq_ignore_ascii_case(&local.name) {
                if d.dataless || budget.exhausted() {
                    Some(Confidence::Likely)
                } else {
                    // Both copies are on disk: confirm with the bytes.
                    match same_content(local_path, &d.path, &mut budget) {
                        Ok(true) => Some(Confidence::Exact),
                        Ok(false) => None,
                        Err(_) => Some(Confidence::Likely),
                    }
                }
            } else if d.size >= MIN_POSSIBLE_SIZE {
                Some(Confidence::Possible)
            } else {
                None
            };
            if let Some(c) = confidence
                && best.is_none_or(|(b, _)| c > b)
            {
                best = Some((c, d));
            }
        }
        if let Some((confidence, d)) = best {
            matches.push(DriveMatch {
                local_path: local.path.clone(),
                local_name: local.name.clone(),
                size: local.size,
                drive_path: d.path.to_string_lossy().into_owned(),
                confidence,
                modified: local.modified,
            });
        }
    }
    matches.sort_by(|a, b| b.confidence.cmp(&a.confidence).then(b.size.cmp(&a.size)));

    let mut downloaded: Vec<DownloadedDriveFile> = drive
        .iter()
        .filter(|f| !f.dataless && f.size >= MIN_DOWNLOADED_SIZE)
        .filter_map(|f| {
            let allocated = fs::symlink_metadata(&f.path)
                .ok()?
                .blocks()
                .saturating_mul(512);
            Some(DownloadedDriveFile {
                path: f.path.to_string_lossy().into_owned(),
                size: i64::try_from(allocated).unwrap_or(i64::MAX),
            })
        })
        .collect();
    downloaded.sort_by_key(|d| std::cmp::Reverse(d.size));

    Ok(DriveReport {
        accounts: roots
            .iter()
            .map(|r| r.to_string_lossy().into_owned())
            .collect(),
        drive_files: drive.len(),
        matches,
        downloaded,
    })
}
