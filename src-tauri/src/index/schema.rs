//! SQLite schema for the file index.
//!
//! Names are stored as raw bytes (BLOB): macOS file names are not guaranteed
//! to be valid UTF-8, and the exact bytes are needed to rebuild real paths.

pub const SCHEMA_VERSION: i64 = 2;

pub const CREATE_TABLES: &str = "
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE entries (
    id           INTEGER PRIMARY KEY,
    parent_id    INTEGER,
    name         BLOB    NOT NULL,
    is_dir       INTEGER NOT NULL,
    size         INTEGER NOT NULL,  -- allocated bytes; for folders the recursive total
    logical_size INTEGER NOT NULL,  -- apparent bytes; for folders the recursive total
    file_count   INTEGER NOT NULL,  -- files inside (recursive); 1 for files
    modified     INTEGER,           -- unix seconds
    created      INTEGER,
    accessed     INTEGER,
    flags        INTEGER NOT NULL   -- bit 0: dataless (cloud placeholder), bit 1: unreadable, bit 2: other volume, bit 3: summarized (contents not stored)
);
";

/// Created after the bulk insert; building indexes once is much faster than maintaining them per row.
pub const CREATE_INDEXES: &str = "
CREATE INDEX entries_parent ON entries(parent_id, size DESC);
CREATE INDEX entries_largest_files ON entries(size DESC) WHERE is_dir = 0;
";

pub const FLAG_DATALESS: i64 = 1;
pub const FLAG_UNREADABLE: i64 = 1 << 1;
pub const FLAG_OTHER_VOLUME: i64 = 1 << 2;
pub const FLAG_SUMMARIZED: i64 = 1 << 3;
