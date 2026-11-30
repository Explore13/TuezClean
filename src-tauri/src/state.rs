//! Shared app state: where the index lives, the open index reader, and the running scan.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};

use crate::error::{AppError, AppResult};
use crate::files::browse::FolderSizes;
use crate::files::watch::HomeWatch;
use crate::index::{ChildStat, INDEX_FILE, IndexReader};
use crate::platform::firmlinks::{DATA_VOLUME, DisplayPaths};
use crate::scan_job::{self, ScanOutcome};
use crate::scanner::{ProgressSnapshot, ScanProgress};
use crate::settings::SettingsStore;

pub const EVENT_SCAN_PROGRESS: &str = "scan://progress";
pub const EVENT_SCAN_FINISHED: &str = "scan://finished";

const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum ScanFinished {
    Completed,
    Cancelled,
    Failed { message: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanState {
    pub running: bool,
    pub progress: Option<ProgressSnapshot>,
}

pub struct AppState {
    pub home: PathBuf,
    pub settings: SettingsStore,
    /// Active Recents watcher while the Recents screen is open.
    pub recents_watch: Mutex<Option<HomeWatch>>,
    index_path: PathBuf,
    scan_root: PathBuf,
    display: DisplayPaths,
    reader: Mutex<Option<IndexReader>>,
    running: Mutex<Option<Arc<ScanProgress>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    pub fn new(data_dir: &Path, home: PathBuf) -> AppResult<Self> {
        std::fs::create_dir_all(data_dir)?;
        let data_volume = Path::new(DATA_VOLUME);
        let (scan_root, display) = if data_volume.is_dir() {
            (data_volume.to_path_buf(), DisplayPaths::system())
        } else {
            (PathBuf::from("/"), DisplayPaths::identity())
        };
        Ok(Self {
            home,
            settings: SettingsStore::load(data_dir),
            recents_watch: Mutex::new(None),
            index_path: data_dir.join(INDEX_FILE),
            scan_root,
            display,
            reader: Mutex::new(None),
            running: Mutex::new(None),
        })
    }

    pub fn scan_root(&self) -> &Path {
        &self.scan_root
    }

    /// Run `f` with the live index, opening it on first use. `Ok(None)` when no scan exists yet.
    pub fn with_index<T>(
        &self,
        f: impl FnOnce(&IndexReader) -> AppResult<T>,
    ) -> AppResult<Option<T>> {
        let mut guard = lock(&self.reader);
        if guard.is_none() {
            *guard = IndexReader::open(&self.index_path, self.display.clone())?;
        }
        match guard.as_ref() {
            Some(reader) => f(reader).map(Some),
            None => Ok(None),
        }
    }

    /// Like `with_index` but an error when no scan exists (for queries on specific entries).
    pub fn require_index<T>(&self, f: impl FnOnce(&IndexReader) -> AppResult<T>) -> AppResult<T> {
        self.with_index(f)?.ok_or(AppError::NoIndex)
    }

    /// Folder sizes from the index for a folder the user is browsing (shown path).
    pub fn folder_sizes(&self) -> IndexFolderSizes<'_> {
        IndexFolderSizes { state: self }
    }

    pub fn scan_state(&self) -> ScanState {
        let running = lock(&self.running);
        ScanState {
            running: running.is_some(),
            progress: running.as_ref().map(|p| p.snapshot()),
        }
    }

    pub fn cancel_scan(&self) {
        if let Some(progress) = lock(&self.running).as_ref() {
            progress.cancel();
        }
    }

    /// Start a scan on a background thread. Emits progress and a final event.
    pub fn start_scan<R: Runtime>(self: &Arc<Self>, app: AppHandle<R>) -> AppResult<()> {
        let progress = {
            let mut running = lock(&self.running);
            if running.is_some() {
                return Err(AppError::ScanRunning);
            }
            let progress = Arc::new(ScanProgress::default());
            *running = Some(Arc::clone(&progress));
            progress
        };

        let state = Arc::clone(self);
        std::thread::Builder::new()
            .name("diskpilot-scan".into())
            .spawn(move || {
                let ticker_progress = Arc::clone(&progress);
                let ticker_app = app.clone();
                let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let ticker_done = Arc::clone(&done);
                let ticker = std::thread::spawn(move || {
                    while !ticker_done.load(std::sync::atomic::Ordering::Relaxed) {
                        if let Err(err) =
                            ticker_app.emit(EVENT_SCAN_PROGRESS, ticker_progress.snapshot())
                        {
                            log::warn!("progress event failed: {err}");
                        }
                        std::thread::sleep(PROGRESS_INTERVAL);
                    }
                });

                // Close the reader so the finished index can replace the file underneath.
                *lock(&state.reader) = None;
                let result =
                    scan_job::run_scan(&state.scan_root, "This Mac", &state.index_path, &progress);
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                if ticker.join().is_err() {
                    log::warn!("progress ticker crashed");
                }

                *lock(&state.reader) = None;
                *lock(&state.running) = None;

                let finished = match result {
                    Ok(ScanOutcome::Completed) => ScanFinished::Completed,
                    Ok(ScanOutcome::Cancelled) => ScanFinished::Cancelled,
                    Err(err) => {
                        log::error!("scan failed: {err}");
                        ScanFinished::Failed {
                            message: err.to_string(),
                        }
                    }
                };
                if let Err(err) = app.emit(EVENT_SCAN_FINISHED, finished) {
                    log::warn!("finish event failed: {err}");
                }
            })
            .map_err(|err| {
                *lock(&self.running) = None;
                AppError::Scan(format!("could not start scan thread: {err}"))
            })?;
        Ok(())
    }
}

/// `FolderSizes` backed by the scan index. Lookup failures mean "no sizes", never an error.
pub struct IndexFolderSizes<'a> {
    state: &'a AppState,
}

impl FolderSizes for IndexFolderSizes<'_> {
    fn child_stats(&self, dir: &Path) -> HashMap<OsString, ChildStat> {
        let Some(data_path) = self.state.display.to_data_path(dir) else {
            return HashMap::new();
        };
        let result = self
            .state
            .with_index(|index| match index.find_by_path(&data_path)? {
                Some(id) => index.child_stats(id),
                None => Ok(HashMap::new()),
            });
        match result {
            Ok(Some(stats)) => stats,
            Ok(None) => HashMap::new(),
            Err(err) => {
                log::warn!("folder sizes unavailable for {}: {err}", dir.display());
                HashMap::new()
            }
        }
    }
}
