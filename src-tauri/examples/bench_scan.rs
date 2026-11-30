//! Measure scan speed on a real folder. READ-ONLY: only file metadata is read;
//! the index is written to a temporary folder that is removed afterwards.
//!
//! Usage (release build for realistic numbers):
//!   cargo run --release --manifest-path src-tauri/Cargo.toml --example bench_scan -- <folder>
//! Example: `-- /System/Volumes/Data` measures a full-disk scan (needs Full Disk Access for the terminal).

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use diskpilot_lib::testing::{DisplayPaths, IndexReader, ScanOutcome, ScanProgress, run_scan};

fn main() -> ExitCode {
    let Some(root) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: bench_scan <folder>");
        return ExitCode::from(2);
    };
    let temp = match tempfile::tempdir() {
        Ok(t) => t,
        Err(err) => {
            eprintln!("cannot create temp dir: {err}");
            return ExitCode::FAILURE;
        }
    };
    let index = temp.path().join("bench.sqlite");
    let progress = ScanProgress::default();

    let started = Instant::now();
    let outcome = run_scan(&root, "bench", &index, &progress);
    let elapsed = started.elapsed();

    match outcome {
        Ok(ScanOutcome::Completed) => {}
        Ok(ScanOutcome::Cancelled) => {
            eprintln!("scan cancelled");
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("scan failed: {err}");
            return ExitCode::FAILURE;
        }
    }
    let summary = match IndexReader::open(&index, DisplayPaths::identity()) {
        Ok(Some(reader)) => match reader.summary() {
            Ok(s) => s,
            Err(err) => {
                eprintln!("cannot read summary: {err}");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("index missing after scan");
            return ExitCode::FAILURE;
        }
    };
    let index_mb = std::fs::metadata(&index).map(|m| m.len()).unwrap_or(0) as f64 / 1e6;
    let secs = elapsed.as_secs_f64();
    println!("folder:        {}", root.display());
    println!("time:          {secs:.2} s");
    println!("files:         {}", summary.file_count);
    println!("total size:    {:.2} GB", summary.total_size as f64 / 1e9);
    println!("unreadable:    {} folders", summary.error_count);
    println!(
        "throughput:    {:.0} files/s",
        summary.file_count as f64 / secs.max(0.001)
    );
    println!("index size:    {index_mb:.1} MB");
    ExitCode::SUCCESS
}
