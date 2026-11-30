//! File index: one SQLite database per completed scan, replaced atomically.

mod reader;
mod schema;
mod writer;

pub use reader::{ChildStat, Crumb, EntryView, IndexReader, ScanSummary};
pub use schema::{FLAG_DATALESS, FLAG_OTHER_VOLUME, FLAG_SUMMARIZED, FLAG_UNREADABLE};
pub use writer::{IndexWriter, ScanMeta};

/// File name of the live index inside the app data folder.
pub const INDEX_FILE: &str = "index.sqlite";
