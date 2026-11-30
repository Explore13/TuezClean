//! Organizer moves. Deliberately narrow: a file directly inside an allowed folder
//! (Downloads, Desktop) may only move into a known type subfolder of that same folder.
//! Every move is checked by the guard, never overwrites, and is logged for undo.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::log::{ActionEntry, ActionLog, Method};
use crate::error::AppResult;
use crate::safety::Guard;

/// Subfolders the organizer may create and move into.
pub const TYPE_FOLDERS: &[&str] = &[
    "Installers",
    "Images",
    "Documents",
    "Videos",
    "Audio",
    "Archives",
    "Code",
    "Other",
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveRequest {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveOutcome {
    Moved,
    Simulated,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveResult {
    pub from: String,
    pub to: String,
    pub outcome: MoveOutcome,
    pub message: Option<String>,
}

fn clean_absolute(p: &Path) -> bool {
    p.is_absolute()
        && !p
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
}

/// Why a move is not allowed, or `None` if it is.
fn reject_reason(req: &MoveRequest, allowed_roots: &[PathBuf], guard: &Guard) -> Option<String> {
    let from = Path::new(&req.from);
    let to = Path::new(&req.to);
    if !clean_absolute(from) || !clean_absolute(to) {
        return Some("Not a clean full path.".into());
    }
    let Some(root) = from.parent() else {
        return Some("Not a clean full path.".into());
    };
    if !allowed_roots.iter().any(|r| r == root) {
        return Some("Only files directly in Downloads or Desktop are organized.".into());
    }
    let type_folder = to.parent();
    let type_ok = type_folder.is_some_and(|tf| {
        tf.parent() == Some(root)
            && tf
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| TYPE_FOLDERS.contains(&n))
    });
    if !type_ok || to.file_name().is_none() {
        return Some("Files can only move into a type folder next to them.".into());
    }
    match std::fs::symlink_metadata(from) {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Some("Only files are moved.".into()),
        Err(_) => return Some("It no longer exists.".into()),
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Some("Something with that name is already there; nothing was overwritten.".into());
    }
    if let Err(blocked) = guard.check(from) {
        return Some(blocked.reason);
    }
    None
}

pub fn apply(
    requests: &[MoveRequest],
    allowed_roots: &[PathBuf],
    guard: &Guard,
    log: &ActionLog,
    dry_run: bool,
    now: i64,
) -> AppResult<Vec<MoveResult>> {
    let mut results = Vec::with_capacity(requests.len());
    for req in requests {
        let result = |outcome, message: Option<String>| MoveResult {
            from: req.from.clone(),
            to: req.to.clone(),
            outcome,
            message,
        };
        if let Some(reason) = reject_reason(req, allowed_roots, guard) {
            results.push(result(MoveOutcome::Skipped, Some(reason)));
            continue;
        }
        if dry_run {
            results.push(result(MoveOutcome::Simulated, None));
            continue;
        }
        let to = Path::new(&req.to);
        let moved = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&req.from, to));
        match moved {
            Ok(()) => {
                let size = std::fs::symlink_metadata(to)
                    .map(|m| i64::try_from(m.len()).unwrap_or(0))
                    .unwrap_or(0);
                if let Err(err) = log.record(ActionEntry {
                    id: 0,
                    time: now,
                    method: Method::Move,
                    original_path: req.from.clone(),
                    trash_path: Some(req.to.clone()),
                    size,
                    undone: false,
                    detail: None,
                }) {
                    results.push(result(
                        MoveOutcome::Moved,
                        Some(format!("Moved, but history not saved: {err}")),
                    ));
                } else {
                    results.push(result(MoveOutcome::Moved, None));
                }
            }
            Err(err) => results.push(result(MoveOutcome::Failed, Some(err.to_string()))),
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::firmlinks::DisplayPaths;
    use crate::safety::RuntimeProbe;

    struct NoProbe;
    impl RuntimeProbe for NoProbe {
        fn running_under(&self, _: &Path) -> std::io::Result<bool> {
            Ok(false)
        }
        fn open_files_under(&self, _: &Path, _: bool) -> std::io::Result<bool> {
            Ok(false)
        }
    }

    struct Env {
        _tmp: tempfile::TempDir,
        downloads: PathBuf,
        guard: Guard,
        log: ActionLog,
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("me");
        let downloads = home.join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::write(downloads.join("photo.jpg"), b"jpg").unwrap();
        std::fs::write(downloads.join(".env"), b"SECRET=1").unwrap();
        std::fs::create_dir_all(downloads.join("Images")).unwrap();
        std::fs::write(downloads.join("Images/taken.jpg"), b"x").unwrap();
        std::fs::write(downloads.join("taken.jpg"), b"y").unwrap();
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let guard = Guard::new(
            &home,
            DisplayPaths::identity(),
            vec![data.clone()],
            vec![],
            Box::new(NoProbe),
        );
        Env {
            _tmp: tmp,
            downloads,
            guard,
            log: ActionLog::load(&data, 1_000),
        }
    }

    fn req(e: &Env, from: &str, to: &str) -> MoveRequest {
        MoveRequest {
            from: e.downloads.join(from).to_string_lossy().into_owned(),
            to: e.downloads.join(to).to_string_lossy().into_owned(),
        }
    }

    fn run(e: &Env, r: MoveRequest) -> MoveResult {
        apply(
            &[r],
            std::slice::from_ref(&e.downloads),
            &e.guard,
            &e.log,
            false,
            2_000,
        )
        .unwrap()
        .remove(0)
    }

    #[test]
    fn moves_into_type_folder_logs_and_undoes() {
        let e = env();
        let r = run(&e, req(&e, "photo.jpg", "Images/photo.jpg"));
        assert_eq!(r.outcome, MoveOutcome::Moved);
        assert!(e.downloads.join("Images/photo.jpg").exists());
        let entry = &e.log.list()[0];
        assert!(entry.can_undo());
        e.log.undo(entry.id).unwrap();
        assert!(e.downloads.join("photo.jpg").exists());
    }

    #[test]
    fn creates_the_type_folder_when_missing() {
        let e = env();
        assert_eq!(
            run(&e, req(&e, "photo.jpg", "Other/photo.jpg")).outcome,
            MoveOutcome::Moved
        );
    }

    #[test]
    fn refuses_anything_outside_the_narrow_rules() {
        let e = env();
        let cases = [
            req(&e, "photo.jpg", "../photo.jpg"),     // escapes the folder
            req(&e, "photo.jpg", "Random/photo.jpg"), // not a type folder
            req(&e, "photo.jpg", "Images/deeper/photo.jpg"), // too deep
            req(&e, "taken.jpg", "Images/taken.jpg"), // would overwrite
            req(&e, "Images/taken.jpg", "Other/taken.jpg"), // source not directly in Downloads
            req(&e, ".env", "Other/.env"),            // protected (secrets)
            req(&e, "missing.jpg", "Images/missing.jpg"), // gone
            req(&e, "Images", "Other/Images"),        // folders are not moved
        ];
        for r in cases {
            let label = format!("{} -> {}", r.from, r.to);
            let result = run(&e, r);
            assert_eq!(result.outcome, MoveOutcome::Skipped, "{label}");
            assert!(result.message.is_some());
        }
        assert_eq!(
            std::fs::read(e.downloads.join("Images/taken.jpg")).unwrap(),
            b"x",
            "nothing overwritten"
        );
        assert!(e.log.list().is_empty());
    }

    #[test]
    fn dry_run_moves_nothing() {
        let e = env();
        let r = apply(
            &[req(&e, "photo.jpg", "Images/photo.jpg")],
            std::slice::from_ref(&e.downloads),
            &e.guard,
            &e.log,
            true,
            2_000,
        )
        .unwrap()
        .remove(0);
        assert_eq!(r.outcome, MoveOutcome::Simulated);
        assert!(e.downloads.join("photo.jpg").exists());
    }
}
