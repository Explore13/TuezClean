//! Shared app state: where the index lives, the open index reader, and the running scan.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};

use crate::actions::delete::DeleteService;
use crate::actions::log::ActionLog;
use crate::actions::trash::SystemTrash;
use crate::classifier::{self, Category, Rule};
use crate::error::{AppError, AppResult};
use crate::files::browse::FolderSizes;
use crate::files::watch::HomeWatch;
use crate::index::{ChildStat, INDEX_FILE, IndexReader};
use crate::monitor::MonitorHandle;
use crate::platform::firmlinks::{DATA_VOLUME, DisplayPaths};
use crate::safety::{Guard, SystemProbe};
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
    pub delete: DeleteService,
    pub rules: Vec<Rule>,
    /// Active Recents watcher while the Recents screen is open.
    pub recents_watch: Mutex<Option<HomeWatch>>,
    /// Big-new-file watcher, alive for the app's lifetime.
    pub big_file_watch: Mutex<Option<notify::RecommendedWatcher>>,
    /// Set once the monitor starts; used to request immediate checks.
    pub monitor: Mutex<Option<MonitorHandle>>,
    /// Last duplicate / Drive results, keyed by the scan they came from.
    pub duplicates_cache: Mutex<Option<(i64, crate::duplicates::DuplicatesReport)>>,
    pub drive_cache: Mutex<Option<(i64, crate::duplicates::drive::DriveReport)>>,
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
        let settings = SettingsStore::load(data_dir);
        let own = own_locations(data_dir);
        let user_protected = settings
            .get()
            .protected_paths
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let guard = Guard::new(
            &home,
            display.clone(),
            own,
            user_protected,
            Box::new(SystemProbe),
        );
        let delete = DeleteService::new(
            guard,
            Box::new(SystemTrash),
            ActionLog::load(data_dir, unix_now()),
        );
        Ok(Self {
            home,
            settings,
            delete,
            rules: classifier::load_rules()?,
            recents_watch: Mutex::new(None),
            big_file_watch: Mutex::new(None),
            monitor: Mutex::new(None),
            duplicates_cache: Mutex::new(None),
            drive_cache: Mutex::new(None),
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

    /// A separate connection for long jobs (duplicates, Drive), so other screens never wait
    /// behind them. `Ok(None)` when no scan exists yet.
    pub fn fresh_index(&self) -> AppResult<Option<IndexReader>> {
        IndexReader::open(&self.index_path, self.display.clone())
    }

    /// True if the guard's path rules protect `path` (lock held only for this call).
    pub fn is_protected(&self, path: &Path) -> bool {
        self.delete
            .guard
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .check_static(path)
            .is_err()
    }

    /// Like `with_index` but an error when no scan exists (for queries on specific entries).
    pub fn require_index<T>(&self, f: impl FnOnce(&IndexReader) -> AppResult<T>) -> AppResult<T> {
        self.with_index(f)?.ok_or(AppError::NoIndex)
    }

    /// Cleanup suggestions from the last scan, minus ignored items. `None` without a scan.
    pub fn suggestions(&self) -> AppResult<Option<Vec<Category>>> {
        let ignored = self.settings.get().ignored_paths.into_iter().collect();
        let guard = self
            .delete
            .guard
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        self.with_index(|index| {
            classifier::suggestions(&self.rules, index, &guard, &self.home, unix_now(), &ignored)
        })
    }

    /// Ask the monitor to refresh status and alerts now.
    pub fn check_monitor(&self) {
        if let Some(m) = lock(&self.monitor).as_ref() {
            m.check_now();
        }
    }

    /// Deletes are simulated in test builds unless explicitly allowed in settings.
    pub fn dry_run(&self) -> bool {
        cfg!(debug_assertions) && !self.settings.get().allow_real_delete_in_debug
    }

    /// Apply new user-protected paths to the guard.
    pub fn refresh_protections(&self) {
        let paths = self
            .settings
            .get()
            .protected_paths
            .into_iter()
            .map(PathBuf::from)
            .collect();
        self.delete
            .guard
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .set_user_protected(paths);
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
                state.check_monitor();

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

/// DiskPilot's own locations, which the guard protects: its data folder and its app bundle.
fn own_locations(data_dir: &Path) -> Vec<PathBuf> {
    let mut own = vec![data_dir.to_path_buf()];
    if let Ok(exe) = std::env::current_exe()
        && let Some(bundle) = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        own.push(bundle.to_path_buf());
    }
    own
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
