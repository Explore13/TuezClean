//! Parallel, metadata-only disk walker.
//!
//! Guarantees:
//! - Never follows symlinks (`lstat` only), so it cannot loop or escape the root.
//! - Never opens file contents, so cloud placeholders are never downloaded.
//! - Stays on the root's volume; mount points are recorded but not entered.
//! - Hard-linked files are counted once (same dev + inode).
//! - Unreadable folders are recorded and counted as errors; the scan continues.

mod progress;

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::os::macos::fs::MetadataExt as MacMetadataExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;

pub use progress::{ProgressSnapshot, ScanProgress};

use crate::index::{FLAG_DATALESS, FLAG_OTHER_VOLUME, FLAG_SUMMARIZED, FLAG_UNREADABLE};

/// `SF_DATALESS` from `<sys/stat.h>`: content lives in the cloud, not on disk.
const SF_DATALESS: u32 = 0x4000_0000;

/// One row for the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRecord {
    pub id: u64,
    pub parent_id: Option<u64>,
    pub name: OsString,
    pub is_dir: bool,
    pub size: u64,
    pub logical_size: u64,
    pub file_count: u64,
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub accessed: Option<i64>,
    pub flags: i64,
}

/// Receives batches of records. Returning `false` means the receiver is gone; the scan stops.
pub trait RecordSink: Sync {
    fn send(&self, batch: Vec<EntryRecord>) -> bool;
}

impl RecordSink for std::sync::mpsc::SyncSender<Vec<EntryRecord>> {
    fn send(&self, batch: Vec<EntryRecord>) -> bool {
        std::sync::mpsc::SyncSender::send(self, batch).is_ok()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub size: u64,
    pub logical_size: u64,
    pub file_count: u64,
}

impl Totals {
    fn add(self, other: Self) -> Self {
        Self {
            size: self.size.saturating_add(other.size),
            logical_size: self.logical_size.saturating_add(other.logical_size),
            file_count: self.file_count.saturating_add(other.file_count),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("Cannot read {path}: {source}")]
    Root {
        path: String,
        source: std::io::Error,
    },
    #[error("{0} is not a folder")]
    NotADirectory(String),
    #[error("Could not start scan workers: {0}")]
    Pool(String),
}

pub const ROOT_ID: u64 = 1;

/// Rebuildable cache/build folders: measured in full, but their contents are not stored
/// in the index (they hold millions of files nobody browses individually).
const SUMMARIZED_FOLDERS: &[&str] = &[
    "node_modules",
    ".turbo",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".parcel-cache",
    ".gradle",
    "DerivedData",
    "Pods",
    "__pycache__",
    ".venv",
    "venv",
    ".pnpm-store",
];

pub fn is_summarized_folder(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|n| SUMMARIZED_FOLDERS.contains(&n))
}

/// How a folder appears in the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// Folder and its contents are stored.
    Indexed,
    /// Folder is stored with its totals; contents are not.
    Summary,
    /// Inside a summarized folder: measured, not stored.
    Hidden,
}

impl Placement {
    fn for_child(self, name: &std::ffi::OsStr) -> Self {
        match self {
            Self::Indexed if is_summarized_folder(name) => Self::Summary,
            Self::Indexed => Self::Indexed,
            Self::Summary | Self::Hidden => Self::Hidden,
        }
    }

    fn stores_contents(self) -> bool {
        self == Self::Indexed
    }
}

struct Walker<'a, S: RecordSink> {
    root_dev: u64,
    next_id: AtomicU64,
    hardlinks: Mutex<HashSet<(u64, u64)>>,
    progress: &'a ScanProgress,
    sink: &'a S,
}

/// Walk `root`, streaming records to `sink`. Returns root totals. Check `progress.is_cancelled()` afterwards:
/// a cancelled scan returns partial totals and must not be saved.
pub fn scan<S: RecordSink>(
    root: &Path,
    progress: &ScanProgress,
    sink: &S,
) -> Result<Totals, ScanError> {
    let meta = fs::symlink_metadata(root).map_err(|source| ScanError::Root {
        path: root.display().to_string(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(ScanError::NotADirectory(root.display().to_string()));
    }
    // Deep trees (node_modules) recurse deeply; give workers generous stacks.
    let pool = rayon::ThreadPoolBuilder::new()
        .stack_size(16 * 1024 * 1024)
        .thread_name(|i| format!("diskpilot-scan-{i}"))
        .build()
        .map_err(|err| ScanError::Pool(err.to_string()))?;

    let walker = Walker {
        root_dev: meta.dev(),
        next_id: AtomicU64::new(ROOT_ID + 1),
        hardlinks: Mutex::new(HashSet::new()),
        progress,
        sink,
    };
    let totals = pool.install(|| {
        walker.walk_dir(
            root,
            ROOT_ID,
            None,
            root.as_os_str().to_os_string(),
            &meta,
            Placement::Indexed,
        )
    });
    Ok(totals)
}

impl<S: RecordSink> Walker<'_, S> {
    fn allocate_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    fn emit(&self, batch: Vec<EntryRecord>) {
        if !batch.is_empty() && !self.sink.send(batch) {
            self.progress.cancel();
        }
    }

    fn walk_dir(
        &self,
        path: &Path,
        id: u64,
        parent_id: Option<u64>,
        name: OsString,
        meta: &Metadata,
        placement: Placement,
    ) -> Totals {
        self.progress.set_current(path);
        let own_flags = if placement == Placement::Summary {
            FLAG_SUMMARIZED
        } else {
            0
        };
        let store_contents = placement.stores_contents();
        let own = Totals {
            size: allocated(meta),
            logical_size: 0,
            file_count: 0,
        };

        let reader = match fs::read_dir(path) {
            Ok(reader) => reader,
            Err(err) => {
                log::debug!("unreadable folder {}: {err}", path.display());
                self.progress.add_error();
                self.progress.add_dir();
                if placement != Placement::Hidden {
                    self.emit(vec![record(
                        id,
                        parent_id,
                        name,
                        true,
                        own,
                        meta,
                        own_flags | FLAG_UNREADABLE,
                    )]);
                }
                return own;
            }
        };

        let mut files = Vec::new();
        let mut subdirs = Vec::new();
        let mut local = own;

        for entry in reader {
            if self.progress.is_cancelled() {
                break;
            }
            let Ok(entry) = entry else {
                self.progress.add_error();
                continue;
            };
            // DirEntry::metadata does not follow symlinks.
            let Ok(child_meta) = entry.metadata() else {
                self.progress.add_error();
                continue;
            };
            if child_meta.is_dir() {
                if child_meta.dev() == self.root_dev {
                    subdirs.push((entry.path(), entry.file_name(), child_meta));
                } else if store_contents {
                    files.push(record(
                        self.allocate_id(),
                        Some(id),
                        entry.file_name(),
                        true,
                        Totals::default(),
                        &child_meta,
                        FLAG_OTHER_VOLUME,
                    ));
                }
                continue;
            }

            let mut size = allocated(&child_meta);
            if child_meta.nlink() > 1 {
                let first_sighting = self
                    .hardlinks
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert((child_meta.dev(), child_meta.ino()));
                if !first_sighting {
                    size = 0;
                }
            }
            let mut flags = 0;
            if child_meta.st_flags() & SF_DATALESS != 0 {
                flags |= FLAG_DATALESS;
            }
            let totals = Totals {
                size,
                logical_size: child_meta.len(),
                file_count: 1,
            };
            local = local.add(totals);
            self.progress.add_file(size);
            if !store_contents {
                continue;
            }
            files.push(record(
                self.allocate_id(),
                Some(id),
                entry.file_name(),
                false,
                totals,
                &child_meta,
                flags,
            ));
        }
        self.emit(files);

        let children = subdirs
            .into_par_iter()
            .map(|(child_path, child_name, child_meta)| {
                if self.progress.is_cancelled() {
                    return Totals::default();
                }
                let child_placement = placement.for_child(&child_name);
                // Hidden folders get no row, so they need no id.
                let child_id = if child_placement == Placement::Hidden {
                    0
                } else {
                    self.allocate_id()
                };
                self.walk_dir(
                    &child_path,
                    child_id,
                    Some(id),
                    child_name,
                    &child_meta,
                    child_placement,
                )
            })
            .reduce(Totals::default, Totals::add);

        let total = local.add(children);
        self.progress.add_dir();
        if placement != Placement::Hidden {
            self.emit(vec![record(
                id, parent_id, name, true, total, meta, own_flags,
            )]);
        }
        total
    }
}

/// Bytes actually used on disk (handles sparse files; APFS clones count per file).
fn allocated(meta: &Metadata) -> u64 {
    meta.blocks().saturating_mul(512)
}

fn record(
    id: u64,
    parent_id: Option<u64>,
    name: OsString,
    is_dir: bool,
    totals: Totals,
    meta: &Metadata,
    flags: i64,
) -> EntryRecord {
    EntryRecord {
        id,
        parent_id,
        name,
        is_dir,
        size: totals.size,
        logical_size: totals.logical_size,
        file_count: totals.file_count,
        modified: Some(meta.mtime()),
        created: Some(meta.st_birthtime()),
        accessed: Some(meta.atime()),
        flags,
    }
}

#[cfg(test)]
mod tests;
