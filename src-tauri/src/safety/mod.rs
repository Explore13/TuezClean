//! The single choke point for every delete or move. See SAFETY.md Part 2.
//!
//! `Guard::check` decides whether a path may be removed. It is called when a delete is
//! prepared AND again immediately before the delete runs. Protection covers the path
//! itself, everything inside a protected location, and every folder that *contains*
//! something protected (deleting `~/.config` would delete `~/.config/gcloud`).

mod probe;
mod rules;

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

pub use probe::{RuntimeProbe, RuntimeSnapshot, SystemProbe};
use rules::ProtectedRoots;

use crate::platform::firmlinks::DisplayPaths;
use crate::scanner::is_summarized_folder;

/// Entries examined inside a folder before giving up (then the folder is not deleted).
pub const MAX_CONTENT_CHECK: usize = 3_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    Missing,
    InvalidPath,
    System,
    UserRootFolder,
    Secrets,
    SourceCode,
    PersonalLibrary,
    CloudFolder,
    DiskPilot,
    UserProtected,
    RunningApp,
    InUse,
    Unverifiable,
}

/// Why a path cannot be deleted, in plain language for the alert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocked {
    pub protection: Protection,
    pub path: String,
    pub reason: String,
}

pub struct Guard {
    display: DisplayPaths,
    roots: ProtectedRoots,
    probe: Box<dyn RuntimeProbe>,
}

impl Guard {
    /// `own` are DiskPilot's own locations (app bundle, data folder); `user_protected` comes from settings.
    pub fn new(
        home: &Path,
        display: DisplayPaths,
        own: Vec<PathBuf>,
        user_protected: Vec<PathBuf>,
        probe: Box<dyn RuntimeProbe>,
    ) -> Self {
        Self {
            display,
            roots: ProtectedRoots::new(home, own, user_protected),
            probe,
        }
    }

    pub fn set_user_protected(&mut self, paths: Vec<PathBuf>) {
        self.roots.user_protected = paths;
    }

    /// The path as the user sees it (`/Users/...`), whatever form was passed in.
    fn shown(&self, path: &Path) -> PathBuf {
        PathBuf::from(self.display.display(path))
    }

    /// Runtime snapshot (running apps, open files) for checking many paths at once.
    pub fn snapshot(&self) -> std::io::Result<Box<dyn RuntimeSnapshot + '_>> {
        self.probe.snapshot()
    }

    /// Full check of one path (takes its own runtime snapshot).
    pub fn check(&self, path: &Path) -> Result<(), Blocked> {
        match self.snapshot() {
            Ok(snapshot) => self.check_with(path, snapshot.as_ref()),
            Err(_) => Err(block(
                Protection::Unverifiable,
                path,
                "DiskPilot could not check running apps and open files, so it is kept.",
            )),
        }
    }

    /// Full check: static rules, folder contents, then running apps and open files (from `runtime`).
    pub fn check_with(&self, path: &Path, runtime: &dyn RuntimeSnapshot) -> Result<(), Blocked> {
        let shown = self.check_static(path)?;
        let meta = fs::symlink_metadata(path)
            .map_err(|_| block(Protection::Missing, &shown, "It no longer exists."))?;
        let is_dir = meta.is_dir() && !meta.file_type().is_symlink();
        if is_dir {
            self.check_contents(path, &shown)?;
        }
        match runtime.running_under(path) {
            Ok(false) => {}
            Ok(true) => {
                return Err(block(
                    Protection::RunningApp,
                    &shown,
                    "An app is running from it. Quit the app first.",
                ));
            }
            Err(_) => {
                return Err(block(
                    Protection::Unverifiable,
                    &shown,
                    "DiskPilot could not check running apps, so it is kept.",
                ));
            }
        }
        match runtime.open_files_under(path, is_dir) {
            Ok(false) => Ok(()),
            Ok(true) => Err(block(
                Protection::InUse,
                &shown,
                "A file here is open in an app. Close it first.",
            )),
            Err(_) => Err(block(
                Protection::Unverifiable,
                &shown,
                "DiskPilot could not confirm that nothing is using it, so it is kept.",
            )),
        }
    }

    /// Path-only rules (no disk walk, no process checks). Returns the shown path.
    pub fn check_static(&self, path: &Path) -> Result<PathBuf, Blocked> {
        if !path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err(block(
                Protection::InvalidPath,
                path,
                "The path is not a clean full path.",
            ));
        }
        let shown = self.shown(path);
        if let Some((protection, reason)) = self.roots.classify(&shown) {
            return Err(block(protection, &shown, reason));
        }
        if !inside_cache_folder(&shown)
            && shown
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_env_file)
        {
            return Err(block(
                Protection::Secrets,
                &shown,
                "It holds keys, passwords, or tokens. Losing it can lock you out of accounts.",
            ));
        }
        // Everything inside a cache folder is rebuildable, even a package's own .git.
        if inside_cache_folder(&shown) {
            return Ok(shown);
        }
        if let Some(repo) = enclosing_git_repo(&shown, &self.roots.home)
            && !is_rebuildable_in_project(&shown, &repo)
        {
            return Err(block(
                Protection::SourceCode,
                &shown,
                "It is part of a code project (git). Only cache and build folders inside projects can be removed.",
            ));
        }
        Ok(shown)
    }

    /// Walk the folder (no symlinks followed) looking for anything that must not be lost.
    fn check_contents(&self, path: &Path, shown: &Path) -> Result<(), Blocked> {
        // Cache folders are rebuilt from scratch; packages inside them may ship .git/.env files.
        let is_cache = inside_cache_folder(path);
        let mut stack = vec![path.to_path_buf()];
        let mut seen = 0usize;
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                return Err(block(
                    Protection::Unverifiable,
                    shown,
                    "Some folders inside could not be read, so DiskPilot cannot confirm it is safe.",
                ));
            };
            for entry in entries.flatten() {
                seen += 1;
                if seen > MAX_CONTENT_CHECK {
                    return Err(block(
                        Protection::Unverifiable,
                        shown,
                        "It holds too many items to verify safely.",
                    ));
                }
                let name = entry.file_name();
                let child = entry.path();
                let child_shown = self.shown(&child);
                if let Some((protection, reason)) = self.roots.classify(&child_shown) {
                    return Err(block(
                        protection,
                        shown,
                        &format!("It contains {}: {reason}", child_shown.display()),
                    ));
                }
                let Some(n) = name.to_str() else { continue };
                if !is_cache {
                    if n == ".git" {
                        return Err(block(
                            Protection::SourceCode,
                            shown,
                            &format!("It contains a code project ({}).", child_shown.display()),
                        ));
                    }
                    if is_env_file(n) {
                        return Err(block(
                            Protection::Secrets,
                            shown,
                            &format!("It contains a secrets file ({}).", child_shown.display()),
                        ));
                    }
                }
                let Ok(ft) = entry.file_type() else { continue };
                if ft.is_dir() && !(is_summarized_folder(&name) && !is_cache) {
                    stack.push(child);
                }
            }
        }
        Ok(())
    }
}

fn block(protection: Protection, path: &Path, reason: &str) -> Blocked {
    Blocked {
        protection,
        path: path.to_string_lossy().into_owned(),
        reason: reason.to_owned(),
    }
}

/// True if the path is a cache folder (node_modules …) or anything inside one.
fn inside_cache_folder(path: &Path) -> bool {
    path.components()
        .any(|c| is_summarized_folder(c.as_os_str()))
}

/// `.env`, `.env.local`, `.env.production` … but not `.envrc`-style tool files.
pub fn is_env_file(name: &str) -> bool {
    name == ".env" || name.starts_with(".env.")
}

/// Nearest ancestor (below home) that is a git work tree.
fn enclosing_git_repo(path: &Path, home: &Path) -> Option<PathBuf> {
    let mut current = path.parent();
    while let Some(dir) = current {
        if !dir.starts_with(home) || dir == home {
            return None;
        }
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

/// Inside a project, only rebuildable folders (and things inside them) may be removed.
fn is_rebuildable_in_project(path: &Path, repo: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(repo) else {
        return false;
    };
    rel.components().any(|c| {
        let name = c.as_os_str();
        is_summarized_folder(name)
            || name.to_str().is_some_and(|n| {
                matches!(
                    n,
                    "target" | "build" | "dist" | "out" | ".cache" | "coverage"
                )
            })
    })
}

#[cfg(test)]
mod tests;
