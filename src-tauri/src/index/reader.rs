//! Read-only queries over the live index.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::Serialize;

use super::schema::{FLAG_DATALESS, FLAG_OTHER_VOLUME, FLAG_UNREADABLE, SCHEMA_VERSION};
use crate::error::{AppError, AppResult};
use crate::platform::firmlinks::DisplayPaths;

/// Hard cap on rows returned by list queries; the UI virtualizes, but IPC payloads stay bounded.
pub const MAX_LIST_LIMIT: u32 = 5_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub root_id: i64,
    pub root_display: String,
    pub started_at: i64,
    pub finished_at: i64,
    pub error_count: i64,
    pub total_size: i64,
    pub file_count: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: i64,
    pub logical_size: i64,
    pub file_count: i64,
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub accessed: Option<i64>,
    pub dataless: bool,
    pub unreadable: bool,
    pub other_volume: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Crumb {
    pub id: i64,
    pub name: String,
}

/// Raw row before the display path is attached.
struct RawEntry {
    id: i64,
    parent_id: Option<i64>,
    name: Vec<u8>,
    is_dir: bool,
    size: i64,
    logical_size: i64,
    file_count: i64,
    modified: Option<i64>,
    created: Option<i64>,
    accessed: Option<i64>,
    flags: i64,
}

const ENTRY_COLUMNS: &str = "id, parent_id, name, is_dir, size, logical_size, file_count, modified, created, accessed, flags";

fn raw_from_row(row: &Row<'_>) -> rusqlite::Result<RawEntry> {
    Ok(RawEntry {
        id: row.get(0)?,
        parent_id: row.get(1)?,
        name: row.get(2)?,
        is_dir: row.get(3)?,
        size: row.get(4)?,
        logical_size: row.get(5)?,
        file_count: row.get(6)?,
        modified: row.get(7)?,
        created: row.get(8)?,
        accessed: row.get(9)?,
        flags: row.get(10)?,
    })
}

pub struct IndexReader {
    conn: Connection,
    root_real: PathBuf,
    display: DisplayPaths,
}

impl IndexReader {
    /// Open the live index. Returns `Ok(None)` when no scan has finished yet.
    pub fn open(path: &Path, display: DisplayPaths) -> AppResult<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let version: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if version.as_deref() != Some(SCHEMA_VERSION.to_string().as_str()) {
            // An index from another app version; the UI asks for a fresh scan.
            return Ok(None);
        }
        let root_real: String =
            conn.query_row("SELECT value FROM meta WHERE key = 'root_real'", [], |r| {
                r.get(0)
            })?;
        Ok(Some(Self {
            conn,
            root_real: PathBuf::from(root_real),
            display,
        }))
    }

    fn meta(&self, key: &str) -> AppResult<String> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))?)
    }

    fn meta_i64(&self, key: &str) -> AppResult<i64> {
        self.meta(key)?
            .parse()
            .map_err(|_| AppError::CorruptIndex(format!("meta {key} is not a number")))
    }

    pub fn summary(&self) -> AppResult<ScanSummary> {
        let (root_id, total_size, file_count): (i64, i64, i64) = self.conn.query_row(
            "SELECT id, size, file_count FROM entries WHERE parent_id IS NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(ScanSummary {
            root_id,
            root_display: self.meta("root_display")?,
            started_at: self.meta_i64("started_at")?,
            finished_at: self.meta_i64("finished_at")?,
            error_count: self.meta_i64("error_count")?,
            total_size,
            file_count,
        })
    }

    fn raw(&self, id: i64) -> AppResult<RawEntry> {
        self.conn
            .query_row(
                &format!("SELECT {ENTRY_COLUMNS} FROM entries WHERE id = ?1"),
                [id],
                raw_from_row,
            )
            .optional()?
            .ok_or(AppError::EntryNotFound(id))
    }

    /// Exact path on disk, rebuilt from raw name bytes. Used for every action on a file.
    pub fn real_path(&self, id: i64) -> AppResult<PathBuf> {
        let mut names: Vec<Vec<u8>> = Vec::new();
        let mut current = Some(id);
        while let Some(cur) = current {
            let (parent, name): (Option<i64>, Vec<u8>) = self
                .conn
                .query_row(
                    "SELECT parent_id, name FROM entries WHERE id = ?1",
                    [cur],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or(AppError::EntryNotFound(cur))?;
            if parent.is_some() {
                names.push(name);
            }
            current = parent;
            if names.len() > 4_096 {
                return Err(AppError::CorruptIndex("parent chain loops".into()));
            }
        }
        let mut path = self.root_real.clone();
        for name in names.iter().rev() {
            path.push(OsStr::from_bytes(name));
        }
        Ok(path)
    }

    pub fn entry(&self, id: i64) -> AppResult<EntryView> {
        let raw = self.raw(id)?;
        let path = self.display.display(&self.real_path(id)?);
        Ok(view(raw, path))
    }

    /// Children of a folder, largest first.
    pub fn children(&self, parent_id: i64, limit: u32) -> AppResult<Vec<EntryView>> {
        let parent_real = self.real_path(parent_id)?;
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {ENTRY_COLUMNS} FROM entries WHERE parent_id = ?1 ORDER BY size DESC, id LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![parent_id, limit.min(MAX_LIST_LIMIT)], raw_from_row)?;
        let mut out = Vec::new();
        for raw in rows {
            let raw = raw?;
            let path = self
                .display
                .display(&parent_real.join(OsStr::from_bytes(&raw.name)));
            out.push(view(raw, path));
        }
        Ok(out)
    }

    /// Largest individual files anywhere in the index.
    pub fn largest_files(&self, limit: u32) -> AppResult<Vec<EntryView>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {ENTRY_COLUMNS} FROM entries WHERE is_dir = 0 ORDER BY size DESC, id LIMIT ?1"
        ))?;
        let raws: Vec<RawEntry> = stmt
            .query_map([limit.min(MAX_LIST_LIMIT)], raw_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        raws.into_iter()
            .map(|raw| {
                let path = self.display.display(&self.real_path(raw.id)?);
                Ok(view(raw, path))
            })
            .collect()
    }

    /// Root-to-entry chain for breadcrumbs.
    pub fn ancestors(&self, id: i64) -> AppResult<Vec<Crumb>> {
        let mut crumbs = Vec::new();
        let mut current = Some(id);
        while let Some(cur) = current {
            let raw = self.raw(cur)?;
            let name = if raw.parent_id.is_none() {
                self.meta("root_display")?
            } else {
                String::from_utf8_lossy(&raw.name).into_owned()
            };
            crumbs.push(Crumb { id: raw.id, name });
            current = raw.parent_id;
            if crumbs.len() > 4_096 {
                return Err(AppError::CorruptIndex("parent chain loops".into()));
            }
        }
        crumbs.reverse();
        Ok(crumbs)
    }
}

fn view(raw: RawEntry, path: String) -> EntryView {
    EntryView {
        id: raw.id,
        parent_id: raw.parent_id,
        name: String::from_utf8_lossy(&raw.name).into_owned(),
        path,
        is_dir: raw.is_dir,
        size: raw.size,
        logical_size: raw.logical_size,
        file_count: raw.file_count,
        modified: raw.modified,
        created: raw.created,
        accessed: raw.accessed,
        dataless: raw.flags & FLAG_DATALESS != 0,
        unreadable: raw.flags & FLAG_UNREADABLE != 0,
        other_volume: raw.flags & FLAG_OTHER_VOLUME != 0,
    }
}
