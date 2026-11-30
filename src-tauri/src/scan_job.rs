//! One complete scan: walk the disk on worker threads, write the index on a
//! dedicated thread, and swap the finished index in. Free of Tauri so it can be tested directly.

use std::path::Path;
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{AppError, AppResult};
use crate::index::{IndexWriter, ScanMeta};
use crate::scanner::{self, EntryRecord, ScanProgress};

/// Batches in flight between walker and writer. Bounds memory if the disk is faster than SQLite.
const CHANNEL_DEPTH: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanOutcome {
    Completed,
    Cancelled,
}

pub fn run_scan(
    root: &Path,
    root_display: &str,
    index_path: &Path,
    progress: &ScanProgress,
) -> AppResult<ScanOutcome> {
    let started_at = unix_now();
    let mut writer = IndexWriter::create(index_path)?;
    let (tx, rx) = mpsc::sync_channel::<Vec<EntryRecord>>(CHANNEL_DEPTH);

    let (walk_result, write_result) = std::thread::scope(|s| {
        let writer_thread = s.spawn(move || -> AppResult<IndexWriter> {
            for batch in rx {
                if let Err(err) = writer.write(&batch) {
                    // Stop the walker; dropping `rx` on return also unblocks it.
                    progress.cancel();
                    return Err(err);
                }
            }
            Ok(writer)
        });
        let walk = scanner::scan(root, progress, &tx);
        drop(tx);
        let written = writer_thread
            .join()
            .unwrap_or_else(|_| Err(AppError::Scan("index writer crashed".into())));
        (walk, written)
    });

    let writer = write_result?;
    if let Err(err) = walk_result {
        writer.abort();
        return Err(AppError::Scan(err.to_string()));
    }
    if progress.is_cancelled() {
        writer.abort();
        return Ok(ScanOutcome::Cancelled);
    }
    writer.finish(&ScanMeta {
        root_real: root,
        root_display,
        started_at,
        finished_at: unix_now(),
        error_count: progress.errors(),
    })?;
    Ok(ScanOutcome::Completed)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
