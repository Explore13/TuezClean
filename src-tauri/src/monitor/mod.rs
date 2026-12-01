//! Background monitor: free-space alerts, weekly digest, big-new-file alerts, and the
//! menu bar status. One light check every 30 minutes (or on request); file alerts are
//! event driven (FSEvents). Decisions live in `rules` and are unit-tested.

pub mod rules;
pub mod trend;

use std::collections::HashSet;
use std::os::macos::fs::MetadataExt as MacMetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Runtime};
use tauri_plugin_notification::{NotificationExt, PermissionState};

use crate::classifier::Level;
use crate::files::recents::is_noise;
use crate::platform::volume::{self, VolumeUsage};
use crate::state::{AppState, unix_now};
use rules::{MonitorState, SpaceLevel};

pub const STATE_FILE: &str = "monitor.json";
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(20);

/// Handle used to ask for an immediate re-check (after a scan, delete, or settings change).
#[derive(Clone)]
pub struct MonitorHandle {
    wake: Sender<()>,
}

impl MonitorHandle {
    pub fn check_now(&self) {
        // The monitor thread may already be gone at shutdown; nothing to do then.
        let _ = self.wake.send(());
    }
}

fn load_state(path: &Path) -> MonitorState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_state(path: &Path, state: &MonitorState) {
    let Ok(json) = serde_json::to_string(state) else {
        return;
    };
    let temp = path.with_extension("json.tmp");
    if let Err(err) = std::fs::write(&temp, json).and_then(|()| std::fs::rename(&temp, path)) {
        log::warn!("could not save monitor state: {err}");
    }
}

fn gb(bytes: u64) -> String {
    let g = bytes as f64 / 1e9;
    if g >= 100.0 {
        format!("{g:.0} GB")
    } else {
        format!("{g:.1} GB")
    }
}

pub fn notify<R: Runtime>(app: &AppHandle<R>, title: &str, body: &str) {
    let notification = app.notification();
    if !matches!(
        notification.permission_state(),
        Ok(PermissionState::Granted)
    ) && !matches!(
        notification.request_permission(),
        Ok(PermissionState::Granted)
    ) {
        log::warn!("notifications not permitted; skipped: {title}");
        return;
    }
    if let Err(err) = notification.builder().title(title).body(body).show() {
        log::warn!("notification failed: {err}");
    }
}

/// Totals of safe / review suggestions from the last scan (None without a scan).
fn cleanup_totals(state: &AppState) -> Option<(i64, i64)> {
    let categories = state.suggestions().ok()??;
    let total = |level: Level| {
        categories
            .iter()
            .filter(|c| c.level == level)
            .map(|c| c.total)
            .sum()
    };
    Some((total(Level::Safe), total(Level::Review)))
}

fn status_lines(usage: &VolumeUsage, totals: Option<(i64, i64)>) -> Vec<String> {
    let used = usage.total_bytes.saturating_sub(usage.available_bytes);
    let used_pct = used
        .saturating_mul(100)
        .checked_div(usage.total_bytes)
        .unwrap_or(0);
    let mut lines = vec![format!(
        "{} free of {} · {used_pct}% used",
        gb(usage.available_bytes),
        gb(usage.total_bytes)
    )];
    match totals {
        Some((safe, review)) => {
            lines.push(format!(
                "Safe to clean: {}",
                gb(u64::try_from(safe).unwrap_or(0))
            ));
            lines.push(format!(
                "To review: {}",
                gb(u64::try_from(review).unwrap_or(0))
            ));
        }
        None => lines.push("Scan to see what can be cleaned".into()),
    }
    lines
}

fn check<R: Runtime>(app: &AppHandle<R>, state: &AppState, state_path: &Path) {
    let usage = match volume::volume_usage(state.scan_root()) {
        Ok(u) => u,
        Err(err) => {
            log::warn!("monitor could not read capacity: {err}");
            return;
        }
    };
    let prefs = state.settings.get().alerts;
    let now = unix_now();
    let mut ms = load_state(state_path);
    let totals = cleanup_totals(state);

    crate::tray::set_status(app, &status_lines(&usage, totals));
    if let Some(dir) = state_path.parent() {
        trend::record(&dir.join(trend::TREND_FILE), &usage, now);
    }

    if let Some(level) = rules::space_alert(&usage, &prefs, &mut ms, now) {
        let free = format!("{:.0}%", rules::free_percent(&usage));
        let (title, lead) = match level {
            SpaceLevel::Critical => ("Disk almost full", "Your Mac is very low on space"),
            _ => ("Disk space is low", "Your Mac is getting low on space"),
        };
        let tail = match totals {
            Some((safe, _)) if safe > 0 => format!(
                " {} is safe to clean. Open TuezClean from the menu bar.",
                gb(u64::try_from(safe).unwrap_or(0))
            ),
            _ => " Open TuezClean from the menu bar to see what uses space.".into(),
        };
        notify(
            app,
            title,
            &format!("{lead}: {} free ({free}).{tail}", gb(usage.available_bytes)),
        );
    }

    if rules::digest_due(&prefs, &mut ms, now) {
        let body = match totals {
            Some((safe, review)) => format!(
                "You can free {} safely, and {} more after a quick review. Open TuezClean from the menu bar.",
                gb(u64::try_from(safe).unwrap_or(0)),
                gb(u64::try_from(review).unwrap_or(0))
            ),
            None => "Scan your Mac in TuezClean to see old caches and unused data you can remove."
                .into(),
        };
        notify(app, "Weekly cleanup reminder", &body);
    }
    save_state(state_path, &ms);
}

/// Start the monitor thread and the big-file watcher. Returns a handle for immediate checks.
pub fn start<R: Runtime>(
    app: AppHandle<R>,
    state: Arc<AppState>,
    data_dir: &Path,
) -> MonitorHandle {
    let (tx, rx) = mpsc::channel::<()>();
    let state_path = data_dir.join(STATE_FILE);
    let thread_app = app.clone();
    let thread_state = Arc::clone(&state);
    let spawned = std::thread::Builder::new()
        .name("tuezclean-monitor".into())
        .spawn(move || {
            let mut wait = FIRST_CHECK_AFTER;
            loop {
                match rx.recv_timeout(wait) {
                    Ok(()) | Err(RecvTimeoutError::Timeout) => {
                        check(&thread_app, &thread_state, &state_path);
                        wait = CHECK_EVERY;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    if let Err(err) = spawned {
        log::error!("monitor could not start: {err}");
    }

    match watch_big_files(app, Arc::clone(&state)) {
        Ok(watcher) => {
            // Kept in app state for the app's lifetime.
            *state
                .big_file_watch
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(watcher);
        }
        Err(err) => log::warn!("big-file watcher unavailable: {err}"),
    }
    MonitorHandle { wake: tx }
}

/// Alert once per path when a big file appears in the home folder.
fn watch_big_files<R: Runtime>(
    app: AppHandle<R>,
    state: Arc<AppState>,
) -> notify::Result<RecommendedWatcher> {
    let home: PathBuf = state.home.clone();
    let watch_root = home.clone();
    let alerted: Mutex<HashSet<PathBuf>> = Mutex::new(HashSet::new());
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(event) = res else { return };
        if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
            return;
        }
        let prefs = state.settings.get().alerts;
        if !prefs.enabled || !prefs.big_file_alert {
            return;
        }
        for path in event.paths {
            let Ok(rel) = path.strip_prefix(&home) else {
                continue;
            };
            if is_noise(rel, false) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file()
                || !rules::is_big_new_file(meta.len(), meta.st_birthtime(), &prefs, unix_now())
            {
                continue;
            }
            if !alerted
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(path.clone())
            {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            notify(
                &app,
                "Big new file",
                &format!(
                    "{name} ({}) was added to {}.",
                    gb(meta.len()),
                    path.parent()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                ),
            );
        }
    })?;
    watcher.watch(&watch_root, RecursiveMode::Recursive)?;
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines_describe_space_and_cleanup() {
        let usage = VolumeUsage {
            total_bytes: 994_000_000_000,
            available_bytes: 286_000_000_000,
        };
        let lines = status_lines(&usage, Some((152_000_000_000, 9_500_000_000)));
        assert_eq!(lines[0], "286 GB free of 994 GB · 71% used");
        assert_eq!(lines[1], "Safe to clean: 152 GB");
        assert_eq!(lines[2], "To review: 9.5 GB");
        assert_eq!(
            status_lines(&usage, None)[1],
            "Scan to see what can be cleaned"
        );
    }

    #[test]
    fn state_round_trips_and_tolerates_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STATE_FILE);
        let s = MonitorState {
            last_level: SpaceLevel::Low,
            last_alert_at: 5,
            last_digest_at: 7,
        };
        save_state(&path, &s);
        assert_eq!(load_state(&path), s);
        std::fs::write(&path, "garbage").unwrap();
        assert_eq!(load_state(&path), MonitorState::default());
    }
}
