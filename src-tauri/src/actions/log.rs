//! Action log: every delete is recorded; Trash moves can be undone for 30 days.
//! Stored as JSON in the app data folder, rewritten atomically.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

pub const LOG_FILE: &str = "actions.json";
pub const RETENTION_SECS: i64 = 30 * 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Trash,
    Permanent,
    Command,
    /// Organizer move; `trash_path` holds the new location.
    Move,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionEntry {
    pub id: u64,
    pub time: i64,
    pub method: Method,
    pub original_path: String,
    /// Where the item went in the Trash (Trash moves only).
    pub trash_path: Option<String>,
    pub size: i64,
    pub undone: bool,
    /// For tool cleaners: the exact command that ran.
    pub detail: Option<String>,
}

impl ActionEntry {
    pub fn can_undo(&self) -> bool {
        matches!(self.method, Method::Trash | Method::Move)
            && !self.undone
            && self
                .trash_path
                .as_deref()
                .is_some_and(|p| Path::new(p).exists())
            && !Path::new(&self.original_path).exists()
    }
}

pub struct ActionLog {
    path: PathBuf,
    entries: Mutex<Vec<ActionEntry>>,
}

impl ActionLog {
    pub fn load(dir: &Path, now: i64) -> Self {
        let path = dir.join(LOG_FILE);
        let mut entries: Vec<ActionEntry> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        entries.retain(|e| now - e.time <= RETENTION_SECS);
        Self {
            path,
            entries: Mutex::new(entries),
        }
    }

    fn persist(&self, entries: &[ActionEntry]) -> AppResult<()> {
        let json = serde_json::to_string_pretty(entries)
            .map_err(|e| AppError::Delete(format!("could not save action log: {e}")))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, json)?;
        std::fs::rename(&temp, &self.path)?;
        Ok(())
    }

    pub fn record(&self, mut entry: ActionEntry) -> AppResult<ActionEntry> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entry.id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        entries.push(entry.clone());
        self.persist(&entries)?;
        Ok(entry)
    }

    /// Newest first.
    pub fn list(&self) -> Vec<ActionEntry> {
        let mut list = self
            .entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        list.reverse();
        list
    }

    /// Put a trashed item back where it was.
    pub fn undo(&self, id: u64) -> AppResult<ActionEntry> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| AppError::Undo("that action is no longer in the history".into()))?;
        if !matches!(entry.method, Method::Trash | Method::Move) {
            return Err(AppError::Undo(
                "only items moved to the Trash or moved by Organize can be put back".into(),
            ));
        }
        if entry.undone {
            return Err(AppError::Undo("it was already put back".into()));
        }
        let trash = entry
            .trash_path
            .clone()
            .ok_or_else(|| AppError::Undo("the Trash location is unknown".into()))?;
        let original = PathBuf::from(&entry.original_path);
        if !Path::new(&trash).exists() {
            return Err(AppError::Undo(if entry.method == Method::Move {
                "it is no longer where DiskPilot moved it".into()
            } else {
                "it is no longer in the Trash (the Trash may have been emptied)".into()
            }));
        }
        if std::fs::symlink_metadata(&original).is_ok() {
            return Err(AppError::Undo(
                "something else now exists at the original location".into(),
            ));
        }
        if original.parent().is_none_or(|p| !p.is_dir()) {
            return Err(AppError::Undo(
                "the original folder no longer exists".into(),
            ));
        }
        std::fs::rename(&trash, &original)?;
        entry.undone = true;
        let done = entry.clone();
        self.persist(&entries)?;
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trashed(original: &Path, trash: &Path) -> ActionEntry {
        ActionEntry {
            id: 0,
            time: 1_000,
            method: Method::Trash,
            original_path: original.to_string_lossy().into_owned(),
            trash_path: Some(trash.to_string_lossy().into_owned()),
            size: 10,
            undone: false,
            detail: None,
        }
    }

    #[test]
    fn records_lists_newest_first_and_persists() {
        let dir = tempfile::tempdir().unwrap();
        let log = ActionLog::load(dir.path(), 1_000);
        let a = log
            .record(trashed(Path::new("/a"), Path::new("/t/a")))
            .unwrap();
        let b = log
            .record(trashed(Path::new("/b"), Path::new("/t/b")))
            .unwrap();
        assert_eq!((a.id, b.id), (1, 2));
        assert_eq!(log.list()[0].original_path, "/b");
        let reloaded = ActionLog::load(dir.path(), 1_000);
        assert_eq!(reloaded.list().len(), 2);
    }

    #[test]
    fn drops_entries_older_than_30_days() {
        let dir = tempfile::tempdir().unwrap();
        let log = ActionLog::load(dir.path(), 1_000);
        log.record(trashed(Path::new("/a"), Path::new("/t/a")))
            .unwrap();
        let later = ActionLog::load(dir.path(), 1_000 + RETENTION_SECS + 1);
        assert!(later.list().is_empty());
    }

    #[test]
    fn undo_puts_the_item_back_once() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("orig/report.pdf");
        let fake_trash = dir.path().join("trash/report.pdf");
        std::fs::create_dir_all(original.parent().unwrap()).unwrap();
        std::fs::create_dir_all(fake_trash.parent().unwrap()).unwrap();
        std::fs::write(&fake_trash, b"pdf").unwrap();

        let log = ActionLog::load(dir.path(), 1_000);
        let entry = log.record(trashed(&original, &fake_trash)).unwrap();
        assert!(entry.can_undo());
        let done = log.undo(entry.id).unwrap();
        assert!(done.undone);
        assert_eq!(std::fs::read(&original).unwrap(), b"pdf");
        assert!(log.undo(entry.id).is_err(), "second undo must fail");
    }

    #[test]
    fn undo_refuses_to_overwrite_or_when_trash_was_emptied() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("a.txt");
        let fake_trash = dir.path().join("trash-a.txt");
        std::fs::write(&original, b"new file in the way").unwrap();
        std::fs::write(&fake_trash, b"old").unwrap();
        let log = ActionLog::load(dir.path(), 1_000);
        let e = log.record(trashed(&original, &fake_trash)).unwrap();
        assert!(log.undo(e.id).is_err());
        assert_eq!(std::fs::read(&original).unwrap(), b"new file in the way");

        let gone = log
            .record(trashed(
                &dir.path().join("b.txt"),
                &dir.path().join("emptied"),
            ))
            .unwrap();
        assert!(!gone.can_undo());
        assert!(log.undo(gone.id).is_err());
    }

    #[test]
    fn organizer_moves_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("Downloads/a.pdf");
        let moved = dir.path().join("Downloads/Documents/a.pdf");
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::write(&moved, b"pdf").unwrap();
        let log = ActionLog::load(dir.path(), 1_000);
        let mut e = trashed(&original, &moved);
        e.method = Method::Move;
        let e = log.record(e).unwrap();
        assert!(e.can_undo());
        log.undo(e.id).unwrap();
        assert!(original.exists() && !moved.exists());
    }

    #[test]
    fn permanent_deletes_cannot_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        let log = ActionLog::load(dir.path(), 1_000);
        let mut e = trashed(Path::new("/a"), Path::new("/t/a"));
        e.method = Method::Permanent;
        e.trash_path = None;
        let e = log.record(e).unwrap();
        assert!(!e.can_undo());
        assert!(log.undo(e.id).is_err());
    }
}
