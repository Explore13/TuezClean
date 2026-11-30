//! Read-only queries over the live index.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::Serialize;

use super::schema::{
    FLAG_DATALESS, FLAG_OTHER_VOLUME, FLAG_SUMMARIZED, FLAG_UNREADABLE, SCHEMA_VERSION,
};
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
    /// Cache folder: total size known, contents not stored in the index.
    pub summarized: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchQuery {
    pub text: String,
    pub include_folders: bool,
    pub min_size: Option<i64>,
    pub modified_before: Option<i64>,
    pub modified_after: Option<i64>,
    pub limit: u32,
}

/// User term → SQL LIKE pattern: `*`→`%`, `?`→`_`, literal `%`/`_`/`\` escaped;
/// without wildcards the term may appear anywhere in the name.
pub fn like_pattern(term: &str) -> String {
    let mut out = String::new();
    let mut wildcard = false;
    for c in term.chars() {
        match c {
            '*' => {
                out.push('%');
                wildcard = true;
            }
            '?' => {
                out.push('_');
                wildcard = true;
            }
            '%' | '_' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    if wildcard { out } else { format!("%{out}%") }
}

/// Size information for a child, keyed by its raw file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildStat {
    pub id: i64,
    pub size: i64,
    pub file_count: i64,
    pub flags: i64,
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

    /// Find the entry for a real (Data-volume) path. `None` if outside the scan or not indexed
    /// (e.g. inside a summarized cache folder, or created after the scan).
    pub fn find_by_path(&self, real: &Path) -> AppResult<Option<i64>> {
        let Ok(rest) = real.strip_prefix(&self.root_real) else {
            return Ok(None);
        };
        let mut current: i64 =
            self.conn
                .query_row("SELECT id FROM entries WHERE parent_id IS NULL", [], |r| {
                    r.get(0)
                })?;
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id FROM entries WHERE parent_id = ?1 AND name = ?2")?;
        for component in rest.components() {
            let name = component.as_os_str().as_bytes();
            match stmt
                .query_row(params![current, name], |r| r.get::<_, i64>(0))
                .optional()?
            {
                Some(id) => current = id,
                None => return Ok(None),
            }
        }
        Ok(Some(current))
    }

    /// Sizes of all indexed children of a folder, keyed by raw name.
    pub fn child_stats(&self, parent_id: i64) -> AppResult<HashMap<OsString, ChildStat>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT name, id, size, file_count, flags FROM entries WHERE parent_id = ?1",
        )?;
        let rows = stmt.query_map([parent_id], |r| {
            let name: Vec<u8> = r.get(0)?;
            Ok((
                OsStr::from_bytes(&name).to_os_string(),
                ChildStat {
                    id: r.get(1)?,
                    size: r.get(2)?,
                    file_count: r.get(3)?,
                    flags: r.get(4)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Folders whose name is one of `names` (exact, case-sensitive), largest first.
    pub fn dirs_named(&self, names: &[&str], limit: u32) -> AppResult<Vec<EntryView>> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; names.len()].join(",");
        let sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM entries WHERE is_dir = 1 AND name IN ({placeholders}) ORDER BY size DESC LIMIT {}",
            limit.min(MAX_LIST_LIMIT)
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let params: Vec<&[u8]> = names.iter().map(|n| n.as_bytes()).collect();
        let raws: Vec<RawEntry> = stmt
            .query_map(rusqlite::params_from_iter(params), raw_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        raws.into_iter()
            .map(|raw| {
                let path = self.display.display(&self.real_path(raw.id)?);
                Ok(view(raw, path))
            })
            .collect()
    }

    /// Files of at least `min_size` bytes, largest first.
    pub fn files_at_least(&self, min_size: i64, limit: u32) -> AppResult<Vec<EntryView>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {ENTRY_COLUMNS} FROM entries WHERE is_dir = 0 AND size >= ?1 ORDER BY size DESC LIMIT ?2"
        ))?;
        let raws: Vec<RawEntry> = stmt
            .query_map(params![min_size, limit.min(MAX_LIST_LIMIT)], raw_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        raws.into_iter()
            .map(|raw| {
                let path = self.display.display(&self.real_path(raw.id)?);
                Ok(view(raw, path))
            })
            .collect()
    }

    /// Files whose apparent size is one of `sizes` (any order). Paths included.
    pub fn files_with_sizes(&self, sizes: &[i64]) -> AppResult<Vec<EntryView>> {
        let mut out = Vec::new();
        for chunk in sizes.chunks(500) {
            let placeholders = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT {ENTRY_COLUMNS} FROM entries WHERE is_dir = 0 AND logical_size IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let raws: Vec<RawEntry> = stmt
                .query_map(rusqlite::params_from_iter(chunk.iter()), raw_from_row)?
                .collect::<rusqlite::Result<_>>()?;
            for raw in raws {
                let path = self.display.display(&self.real_path(raw.id)?);
                out.push(view(raw, path));
            }
        }
        Ok(out)
    }

    /// Apparent sizes (at least `min_size`) shared by two or more files, largest first.
    pub fn duplicate_sizes(&self, min_size: i64, limit: u32) -> AppResult<Vec<i64>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT logical_size FROM entries WHERE is_dir = 0 AND logical_size >= ?1 \
             GROUP BY logical_size HAVING COUNT(*) > 1 ORDER BY logical_size DESC LIMIT ?2",
        )?;
        let sizes = stmt
            .query_map(params![min_size, limit.min(MAX_LIST_LIMIT)], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sizes)
    }

    /// Search names. Each whitespace-separated term must appear in the name (case-insensitive);
    /// `*` and `?` work as wildcards (`*.psd`). Largest first.
    pub fn search(&self, query: &SearchQuery) -> AppResult<Vec<EntryView>> {
        let mut sql = format!("SELECT {ENTRY_COLUMNS} FROM entries WHERE parent_id IS NOT NULL");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        for term in query.text.split_whitespace().take(8) {
            sql.push_str(" AND CAST(name AS TEXT) LIKE ? ESCAPE '\\'");
            args.push(like_pattern(term).into());
        }
        if !query.include_folders {
            sql.push_str(" AND is_dir = 0");
        }
        if let Some(min) = query.min_size {
            sql.push_str(" AND size >= ?");
            args.push(min.into());
        }
        if let Some(before) = query.modified_before {
            sql.push_str(" AND modified < ?");
            args.push(before.into());
        }
        if let Some(after) = query.modified_after {
            sql.push_str(" AND modified >= ?");
            args.push(after.into());
        }
        sql.push_str(&format!(
            " ORDER BY size DESC LIMIT {}",
            query.limit.min(MAX_LIST_LIMIT)
        ));
        let mut stmt = self.conn.prepare(&sql)?;
        let raws: Vec<RawEntry> = stmt
            .query_map(rusqlite::params_from_iter(args), raw_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        raws.into_iter()
            .map(|raw| {
                let path = self.display.display(&self.real_path(raw.id)?);
                Ok(view(raw, path))
            })
            .collect()
    }

    /// Folders macOS did not let the scan read (paths only).
    pub fn unreadable_dirs(&self, limit: u32) -> AppResult<Vec<String>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT id FROM entries WHERE is_dir = 1 AND (flags & {FLAG_UNREADABLE}) != 0 LIMIT ?1"
        ))?;
        let ids: Vec<i64> = stmt
            .query_map([limit.min(MAX_LIST_LIMIT)], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut paths = ids
            .into_iter()
            .map(|id| Ok(self.display.display(&self.real_path(id)?)))
            .collect::<AppResult<Vec<String>>>()?;
        paths.sort();
        Ok(paths)
    }

    /// Empty folders (no files inside, recursively), excluding the scan root.
    pub fn empty_dirs(&self, limit: u32) -> AppResult<Vec<EntryView>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {ENTRY_COLUMNS} FROM entries WHERE is_dir = 1 AND file_count = 0 AND parent_id IS NOT NULL \
             AND flags = 0 LIMIT ?1"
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

    /// Map a path the user sees to its Data-volume path for `find_by_path`.
    pub fn data_path(&self, shown: &Path) -> Option<PathBuf> {
        self.display.to_data_path(shown)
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
        summarized: raw.flags & FLAG_SUMMARIZED != 0,
    }
}
