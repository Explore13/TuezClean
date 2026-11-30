use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};

use crate::error::{AppError, AppResult};
use crate::files::browse::{self, DirListing};
use crate::files::recents::{self, RecentsResult};
use crate::files::{actions, spotlight, watch};
use crate::state::AppState;

pub const EVENT_RECENTS_CHANGED: &str = "recents://changed";
/// Most paths accepted for one "last opened" lookup.
const MAX_LAST_OPENED_PATHS: usize = 5_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub label: String,
    pub path: String,
}

/// Sidebar locations that exist on this Mac.
#[tauri::command]
pub fn get_locations(state: State<'_, Arc<AppState>>) -> Vec<Location> {
    let home = &state.home;
    let mut candidates = vec![
        ("Home".to_owned(), home.clone()),
        ("Desktop".to_owned(), home.join("Desktop")),
        ("Documents".to_owned(), home.join("Documents")),
        ("Downloads".to_owned(), home.join("Downloads")),
        ("Workspace".to_owned(), home.join("Workspace")),
        (
            "Applications".to_owned(),
            Path::new("/Applications").to_path_buf(),
        ),
    ];
    // Google Drive for desktop: ~/Library/CloudStorage/GoogleDrive-<account>/My Drive
    if let Ok(entries) = std::fs::read_dir(home.join("Library/CloudStorage")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(account) = name.strip_prefix("GoogleDrive-") {
                let my_drive = entry.path().join("My Drive");
                let path = if my_drive.is_dir() {
                    my_drive
                } else {
                    entry.path()
                };
                candidates.push((format!("Google Drive ({account})"), path));
            }
        }
    }
    candidates
        .into_iter()
        .filter(|(_, p)| p.is_dir())
        .map(|(label, p)| Location {
            label,
            path: p.to_string_lossy().into_owned(),
        })
        .collect()
}

/// Validate a path typed or pasted by the user (expands `~`). Returns the absolute path.
#[tauri::command]
pub fn resolve_path(state: State<'_, Arc<AppState>>, input: String) -> AppResult<String> {
    browse::resolve_user_path(&input, &state.home).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn list_directory(
    state: State<'_, Arc<AppState>>,
    path: String,
    show_hidden: bool,
) -> AppResult<DirListing> {
    let dir = browse::resolve_user_path(&path, &state.home)?;
    browse::list_directory(&dir, show_hidden, &state.folder_sizes())
}

#[tauri::command]
pub async fn get_last_opened(paths: Vec<String>) -> AppResult<HashMap<String, i64>> {
    if paths.len() > MAX_LAST_OPENED_PATHS {
        return Err(AppError::InvalidPath(format!(
            "too many paths (max {MAX_LAST_OPENED_PATHS})"
        )));
    }
    if let Some(bad) = paths.iter().find(|p| !Path::new(p).is_absolute()) {
        return Err(AppError::InvalidPath(format!("{bad} is not a full path")));
    }
    spotlight::last_used_dates(&paths)
}

#[tauri::command]
pub async fn open_path(state: State<'_, Arc<AppState>>, path: String) -> AppResult<()> {
    actions::open(&browse::resolve_user_path(&path, &state.home)?)
}

#[tauri::command]
pub async fn reveal_path(state: State<'_, Arc<AppState>>, path: String) -> AppResult<()> {
    actions::reveal(&browse::resolve_user_path(&path, &state.home)?)
}

#[tauri::command]
pub async fn open_in_terminal(state: State<'_, Arc<AppState>>, path: String) -> AppResult<()> {
    actions::open_in_terminal(&browse::resolve_user_path(&path, &state.home)?)
}

#[tauri::command]
pub async fn quick_look(state: State<'_, Arc<AppState>>, path: String) -> AppResult<()> {
    actions::quick_look(&browse::resolve_user_path(&path, &state.home)?)
}

#[tauri::command]
pub async fn get_recents(
    state: State<'_, Arc<AppState>>,
    range_days: u32,
    include_hidden: bool,
) -> AppResult<RecentsResult> {
    if !(1..=366).contains(&range_days) {
        return Err(AppError::InvalidSettings(
            "Recents range must be 1–366 days".into(),
        ));
    }
    recents::recent_items(&state.home, u64::from(range_days) * 86_400, include_hidden)
}

/// Start emitting `recents://changed` when files in the home folder change. Idempotent.
#[tauri::command]
pub fn start_recents_watch<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, Arc<AppState>>,
) -> AppResult<()> {
    let mut guard = state
        .recents_watch
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_some() {
        return Ok(());
    }
    let handle = watch::watch_home(state.home.clone(), watch::DEBOUNCE, move || {
        if let Err(err) = app.emit(EVENT_RECENTS_CHANGED, ()) {
            log::warn!("recents event failed: {err}");
        }
    })?;
    *guard = Some(handle);
    Ok(())
}

#[tauri::command]
pub fn stop_recents_watch(state: State<'_, Arc<AppState>>) {
    *state
        .recents_watch
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}
