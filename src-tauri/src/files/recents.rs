//! Recently used items across the home folder: opened, added (downloaded), created, or modified.
//! Spotlight finds candidates; noise (caches, build output, hidden folders) is filtered out.

use std::fs;
use std::os::macos::fs::MetadataExt as MacMetadataExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

use serde::Serialize;

use super::kind::{FileKind, classify, is_package};
use super::spotlight::{self, ATTR_DATE_ADDED, ATTR_LAST_USED, SpotlightHit};
use crate::error::AppResult;
use crate::scanner::is_summarized_folder;

/// Most items returned; the newest are kept.
pub const MAX_RECENTS: usize = 2_000;
/// Longest look-back accepted (one year).
pub const MAX_RANGE_SECS: u64 = 366 * 86_400;

/// Folder names whose contents are never "recent items" for a person.
const NOISE_FOLDERS: &[&str] = &[".git", ".Trash", ".cache", "target", "build", "dist"];
/// Only the top-level `~/Library` (app data, caches) is noise; a user folder named Library is not.
const HOME_LIBRARY: &str = "Library";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentItem {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_package: bool,
    /// Allocated bytes for files; `None` for folders.
    pub size: Option<i64>,
    pub last_opened: Option<i64>,
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub added: Option<i64>,
    pub kind: FileKind,
}

impl RecentItem {
    /// Most recent of all known dates; used for ordering and the cap.
    pub fn latest(&self) -> i64 {
        [self.last_opened, self.modified, self.created, self.added]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentsResult {
    pub items: Vec<RecentItem>,
    /// Matches after filtering, before the cap.
    pub total: usize,
    pub truncated: bool,
}

/// Spotlight query for items touched in the last `range_secs` seconds.
pub fn build_query(range_secs: u64) -> String {
    let n = range_secs.clamp(60, MAX_RANGE_SECS);
    format!(
        "kMDItemLastUsedDate >= $time.now(-{n}) || kMDItemDateAdded >= $time.now(-{n}) || \
         kMDItemFSCreationDate >= $time.now(-{n}) || kMDItemFSContentChangeDate >= $time.now(-{n})"
    )
}

/// True when a path (relative to home) should be hidden from Recents.
pub fn is_noise(relative: &Path, include_hidden: bool) -> bool {
    let mut components = relative.components().peekable();
    if components
        .peek()
        .is_some_and(|c| c.as_os_str() == HOME_LIBRARY)
    {
        return true;
    }
    components.any(|c| match c {
        Component::Normal(name) => {
            (!include_hidden && name.to_str().is_some_and(|n| n.starts_with('.')))
                || is_summarized_folder(name)
                || name.to_str().is_some_and(|n| NOISE_FOLDERS.contains(&n))
        }
        _ => false,
    })
}

pub fn recent_items(
    home: &Path,
    range_secs: u64,
    include_hidden: bool,
) -> AppResult<RecentsResult> {
    let scope = home.to_string_lossy();
    let hits = spotlight::find(
        &scope,
        &build_query(range_secs),
        &[ATTR_LAST_USED, ATTR_DATE_ADDED],
    )?;
    Ok(assemble(home, hits, include_hidden, MAX_RECENTS))
}

/// Filter, stat, sort, and cap Spotlight hits. Separate from `recent_items` for testing.
pub fn assemble(
    home: &Path,
    hits: Vec<SpotlightHit>,
    include_hidden: bool,
    cap: usize,
) -> RecentsResult {
    let mut items: Vec<RecentItem> = hits
        .into_iter()
        .filter_map(|hit| {
            let path = Path::new(&hit.path);
            let relative = path.strip_prefix(home).ok()?;
            if relative.as_os_str().is_empty() || is_noise(relative, include_hidden) {
                return None;
            }
            // Item may have been deleted since Spotlight indexed it.
            let meta = fs::symlink_metadata(path).ok()?;
            let is_dir = meta.is_dir();
            Some(RecentItem {
                name: path.file_name()?.to_string_lossy().into_owned(),
                path: hit.path.clone(),
                is_dir,
                is_package: is_package(path, is_dir),
                size: (!is_dir)
                    .then(|| i64::try_from(meta.blocks().saturating_mul(512)).unwrap_or(i64::MAX)),
                last_opened: hit
                    .attrs
                    .get(ATTR_LAST_USED)
                    .and_then(|v| spotlight::parse_spotlight_date(v)),
                modified: Some(meta.mtime()),
                created: Some(meta.st_birthtime()),
                added: hit
                    .attrs
                    .get(ATTR_DATE_ADDED)
                    .and_then(|v| spotlight::parse_spotlight_date(v)),
                kind: classify(path, is_dir),
            })
        })
        .collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.latest()));
    let total = items.len();
    items.truncate(cap);
    RecentsResult {
        truncated: total > items.len(),
        items,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn hit(path: &Path, last_used: Option<&str>) -> SpotlightHit {
        let mut attrs = HashMap::new();
        if let Some(v) = last_used {
            attrs.insert(ATTR_LAST_USED.to_owned(), v.to_owned());
        }
        SpotlightHit {
            path: path.to_string_lossy().into_owned(),
            attrs,
        }
    }

    #[test]
    fn query_clamps_range() {
        assert!(build_query(10).contains("$time.now(-60)"));
        assert!(build_query(u64::MAX).contains(&format!("$time.now(-{MAX_RANGE_SECS})")));
        assert!(build_query(86_400).contains("kMDItemDateAdded >= $time.now(-86400)"));
    }

    #[test]
    fn noise_rules() {
        assert!(is_noise(
            Path::new("Workspace/app/node_modules/x.js"),
            false
        ));
        assert!(is_noise(Path::new("Workspace/app/.git/HEAD"), true));
        assert!(is_noise(Path::new("Library/Caches/x"), false));
        assert!(is_noise(Path::new(".config/x"), false));
        assert!(!is_noise(Path::new(".config/x"), true));
        assert!(!is_noise(Path::new("Documents/report.pdf"), false));
        assert!(!is_noise(Path::new("Downloads/Setup.dmg"), false));
        // A user folder called Library is not the system ~/Library.
        assert!(!is_noise(Path::new("Documents/Library/notes.pdf"), false));
    }

    #[test]
    fn assembles_sorted_filtered_and_capped() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        fs::create_dir_all(h.join("Documents")).unwrap();
        fs::create_dir_all(h.join("proj/node_modules")).unwrap();
        fs::write(h.join("Documents/old.pdf"), b"1").unwrap();
        fs::write(h.join("Documents/new.pdf"), b"22").unwrap();
        fs::write(h.join("proj/node_modules/dep.js"), b"x").unwrap();

        let hits = vec![
            hit(
                &h.join("Documents/old.pdf"),
                Some("2000-01-01 00:00:00 +0000"),
            ),
            hit(
                &h.join("Documents/new.pdf"),
                Some("2999-01-01 00:00:00 +0000"),
            ),
            hit(&h.join("proj/node_modules/dep.js"), None),
            hit(&h.join("Documents/deleted.pdf"), None),
            hit(Path::new("/elsewhere/file.txt"), None),
            hit(h, None),
        ];
        let result = assemble(h, hits, false, 10);
        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["new.pdf", "old.pdf"]);
        assert_eq!(result.total, 2);
        assert!(!result.truncated);
        let new = &result.items[0];
        assert_eq!(new.kind, FileKind::Document);
        assert!(new.size.is_some());
        assert!(new.last_opened.is_some());
        assert!(new.modified.is_some() && new.created.is_some());

        let capped = assemble(
            h,
            vec![
                hit(&h.join("Documents/old.pdf"), None),
                hit(&h.join("Documents/new.pdf"), None),
            ],
            false,
            1,
        );
        assert_eq!(capped.items.len(), 1);
        assert_eq!(capped.total, 2);
        assert!(capped.truncated);
    }
}
