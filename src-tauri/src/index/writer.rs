//! Bulk writer used by a scan. Writes to a temporary database, then atomically
//! replaces the live index so readers never see a half-written scan.

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use super::schema::{CREATE_INDEXES, CREATE_TABLES, SCHEMA_VERSION};
use crate::error::AppResult;
use crate::scanner::EntryRecord;

/// Rows per transaction. Large batches keep insert throughput high.
const ROWS_PER_TRANSACTION: usize = 50_000;

pub struct IndexWriter {
    conn: Connection,
    temp_path: PathBuf,
    final_path: PathBuf,
    pending: usize,
}

/// Summary stored with the index and shown in the UI.
pub struct ScanMeta<'a> {
    pub root_real: &'a Path,
    pub root_display: &'a str,
    pub started_at: i64,
    pub finished_at: i64,
    pub error_count: u64,
}

impl IndexWriter {
    /// Start a new index next to `final_path` (same directory, so the final rename is atomic).
    pub fn create(final_path: &Path) -> AppResult<Self> {
        let temp_path = final_path.with_extension("sqlite.tmp");
        if temp_path.exists() {
            // Leftover from an interrupted scan; it belongs to DiskPilot's own data folder.
            std::fs::remove_file(&temp_path)?;
        }
        let conn = Connection::open(&temp_path)?;
        // The temp file is rebuilt from scratch if anything fails, so durability is not needed here.
        conn.execute_batch(
            "PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA temp_store = MEMORY;",
        )?;
        conn.execute_batch(CREATE_TABLES)?;
        conn.execute_batch("BEGIN")?;
        Ok(Self {
            conn,
            temp_path,
            final_path: final_path.to_path_buf(),
            pending: 0,
        })
    }

    pub fn write(&mut self, records: &[EntryRecord]) -> AppResult<()> {
        {
            let mut stmt = self.conn.prepare_cached(
                "INSERT INTO entries (id, parent_id, name, is_dir, size, logical_size, file_count, modified, created, accessed, flags)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            for r in records {
                stmt.execute(params![
                    to_i64(r.id),
                    r.parent_id.map(to_i64),
                    r.name.as_bytes(),
                    r.is_dir,
                    to_i64(r.size),
                    to_i64(r.logical_size),
                    to_i64(r.file_count),
                    r.modified,
                    r.created,
                    r.accessed,
                    r.flags,
                ])?;
            }
        }
        self.pending += records.len();
        if self.pending >= ROWS_PER_TRANSACTION {
            self.conn.execute_batch("COMMIT; BEGIN")?;
            self.pending = 0;
        }
        Ok(())
    }

    /// Finish the scan: build indexes, store metadata, and atomically replace the live index.
    pub fn finish(self, meta: &ScanMeta<'_>) -> AppResult<()> {
        self.conn.execute_batch("COMMIT")?;
        self.conn.execute_batch(CREATE_INDEXES)?;
        let root_real = meta.root_real.to_string_lossy();
        let pairs: [(&str, String); 6] = [
            ("schema_version", SCHEMA_VERSION.to_string()),
            ("root_real", root_real.into_owned()),
            ("root_display", meta.root_display.to_owned()),
            ("started_at", meta.started_at.to_string()),
            ("finished_at", meta.finished_at.to_string()),
            ("error_count", meta.error_count.to_string()),
        ];
        for (key, value) in pairs {
            self.conn.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)",
                params![key, value],
            )?;
        }
        self.conn.execute_batch("ANALYZE")?;
        let Self {
            conn,
            temp_path,
            final_path,
            ..
        } = self;
        conn.close().map_err(|(_, err)| err)?;
        std::fs::rename(&temp_path, &final_path)?;
        Ok(())
    }

    /// Abandon the scan and remove the temporary file (DiskPilot's own data only).
    pub fn abort(self) {
        let Self {
            conn, temp_path, ..
        } = self;
        drop(conn);
        if let Err(err) = std::fs::remove_file(&temp_path) {
            log::warn!(
                "could not remove temporary index {}: {err}",
                temp_path.display()
            );
        }
    }
}

/// SQLite integers are signed 64-bit. Sizes and ids never approach i64::MAX on a real disk; saturate to be safe.
fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
