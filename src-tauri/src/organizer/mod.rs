//! Tidy-up suggestions. Nothing here changes the disk: it only proposes moves (applied by
//! `actions::moves` after the user confirms) and lists things worth a look.
//! Code projects are only listed, never moved (SAFETY.md: source code is never moved).

use std::collections::HashSet;
use std::fs;
use std::os::macos::fs::MetadataExt as MacMetadataExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::actions::moves::TYPE_FOLDERS;
use crate::error::AppResult;
use crate::files::kind::{FileKind, classify, is_package};
use crate::index::IndexReader;
use crate::safety::Guard;

/// Files newer than this stay where they are (probably still in use).
pub const MIN_AGE_DAYS: i64 = 7;
const MAX_EMPTY_FOLDERS: u32 = 5_000;
/// A chain of folders each holding only one folder, at least this long, is "deeply nested".
const NESTING_THRESHOLD: usize = 4;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProposedMove {
    pub from: String,
    pub to: String,
    pub name: String,
    pub folder: String,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TidyGroup {
    /// The folder being tidied (Downloads, Desktop).
    pub root: String,
    pub label: String,
    pub moves: Vec<ProposedMove>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Nested {
    pub path: String,
    pub depth: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OrganizePlan {
    pub tidy: Vec<TidyGroup>,
    pub empty_folders: Vec<String>,
    /// Code projects outside ~/Workspace (listed only).
    pub outside_projects: Vec<String>,
    pub nested: Vec<Nested>,
}

pub fn type_folder(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Installer => "Installers",
        FileKind::Image => "Images",
        FileKind::Document => "Documents",
        FileKind::Video => "Videos",
        FileKind::Audio => "Audio",
        FileKind::Archive => "Archives",
        FileKind::Code => "Code",
        FileKind::Folder | FileKind::Application | FileKind::Other => "Other",
    }
}

/// `dir/name`, or `dir/name (2).ext`, `(3)`… so nothing is ever overwritten.
pub fn free_name(dir: &Path, name: &str, taken: &HashSet<PathBuf>) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() && !taken.contains(&candidate) {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists() && !taken.contains(p))
        .unwrap_or(candidate)
}

/// Proposed moves for loose files directly inside `root`, older than `MIN_AGE_DAYS`.
pub fn tidy_moves(root: &Path, guard: &Guard, now: i64) -> Vec<ProposedMove> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut taken = HashSet::new();
    let mut moves = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        // Files only: folders (incl. the type folders) and app bundles stay put; hidden files too.
        if !meta.is_file() || name.starts_with('.') || is_package(&path, meta.is_dir()) {
            continue;
        }
        let newest = meta.mtime().max(meta.st_birthtime());
        if now - newest < MIN_AGE_DAYS * 86_400 || guard.check_static(&path).is_err() {
            continue;
        }
        let folder = type_folder(classify(&path, false));
        debug_assert!(TYPE_FOLDERS.contains(&folder));
        let to = free_name(&root.join(folder), &name, &taken);
        taken.insert(to.clone());
        moves.push(ProposedMove {
            from: path.to_string_lossy().into_owned(),
            to: to.to_string_lossy().into_owned(),
            name,
            folder: folder.to_owned(),
            size: i64::try_from(meta.blocks().saturating_mul(512)).unwrap_or(0),
        });
    }
    moves.sort_by(|a, b| {
        a.folder
            .cmp(&b.folder)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    moves
}

/// Truly empty (ignoring .DS_Store) on disk right now.
fn is_empty_now(dir: &Path) -> bool {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            return false;
        };
        for e in entries.flatten() {
            if e.file_name() == ".DS_Store" {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                _ => return false,
            }
        }
    }
    true
}

/// Top-most empty folders in the user's own areas (not hidden, not in ~/Library, not protected).
pub fn empty_folders(index: &IndexReader, guard: &Guard, home: &Path) -> AppResult<Vec<String>> {
    let library = home.join("Library");
    let mut found: Vec<PathBuf> = index
        .empty_dirs(MAX_EMPTY_FOLDERS)?
        .into_iter()
        .map(|e| PathBuf::from(e.path))
        .filter(|p| p.starts_with(home) && !p.starts_with(&library))
        .filter(|p| {
            p.strip_prefix(home).is_ok_and(|rel| {
                !rel.components()
                    .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
            })
        })
        .filter(|p| !is_package(p, true) && guard.check_static(p).is_ok() && is_empty_now(p))
        // A parent holding only empty folders and .DS_Store is empty too (the index counts
        // .DS_Store as a file); climb while that holds and the parent may be removed.
        .map(|p| {
            let mut top = p;
            while let Some(parent) = top.parent().map(Path::to_path_buf) {
                if parent == *home
                    || !parent.starts_with(home)
                    || guard.check_static(&parent).is_err()
                    || !is_empty_now(&parent)
                {
                    break;
                }
                top = parent;
            }
            top
        })
        .collect();
    found.sort();
    found.dedup();
    // Keep only top-most: drop folders inside another listed folder.
    let mut top: Vec<PathBuf> = Vec::new();
    for p in found {
        if !top.iter().any(|t| p.starts_with(t)) {
            top.push(p);
        }
    }
    Ok(top
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// Code projects (git) in Desktop, Documents, Downloads — only when ~/Workspace exists.
pub fn outside_projects(home: &Path) -> Vec<String> {
    if !home.join("Workspace").is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for area in ["Desktop", "Documents", "Downloads"] {
        let mut stack = vec![(home.join(area), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if dir.join(".git").exists() {
                out.push(dir.to_string_lossy().into_owned());
                continue; // nested repos belong to this project
            }
            if depth >= 3 {
                continue;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let name = e.file_name();
                if name.to_string_lossy().starts_with('.')
                    || crate::scanner::is_summarized_folder(&name)
                {
                    continue;
                }
                if e.file_type().is_ok_and(|t| t.is_dir()) && !is_package(&e.path(), true) {
                    stack.push((e.path(), depth + 1));
                }
            }
        }
    }
    out.sort();
    out
}

/// Chains of single-child folders (a/b/c/d with nothing else) in the main user folders.
pub fn deep_nesting(home: &Path) -> Vec<Nested> {
    fn only_child_dir(dir: &Path) -> Option<PathBuf> {
        let mut children = fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter(|e| e.file_name() != ".DS_Store");
        let first = children.next()?;
        if children.next().is_some() || !first.file_type().ok()?.is_dir() {
            return None;
        }
        Some(first.path())
    }
    let mut out = Vec::new();
    for area in ["Desktop", "Documents", "Downloads"] {
        let Ok(entries) = fs::read_dir(home.join(area)) else {
            continue;
        };
        for e in entries.flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir())
                || e.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            let mut depth = 0;
            let mut cur = e.path();
            while let Some(next) = only_child_dir(&cur) {
                depth += 1;
                cur = next;
                if depth > 64 {
                    break;
                }
            }
            if depth >= NESTING_THRESHOLD {
                out.push(Nested {
                    path: e.path().to_string_lossy().into_owned(),
                    depth,
                });
            }
        }
    }
    out
}

pub fn plan(
    index: Option<&IndexReader>,
    guard: &Guard,
    home: &Path,
    now: i64,
) -> AppResult<OrganizePlan> {
    let tidy = [("Downloads", "Downloads"), ("Desktop", "Desktop")]
        .into_iter()
        .map(|(dir, label)| {
            let root = home.join(dir);
            TidyGroup {
                moves: tidy_moves(&root, guard, now),
                root: root.to_string_lossy().into_owned(),
                label: label.to_owned(),
            }
        })
        .filter(|g| !g.moves.is_empty())
        .collect();
    Ok(OrganizePlan {
        tidy,
        empty_folders: match index {
            Some(i) => empty_folders(i, guard, home)?,
            None => Vec::new(),
        },
        outside_projects: outside_projects(home),
        nested: deep_nesting(home),
    })
}

#[cfg(test)]
mod tests;
