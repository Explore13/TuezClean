use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use serde::Serialize;
use tauri::State;

use crate::actions::delete::{DeletePlan, DeleteResult};
use crate::actions::log::ActionEntry;
use crate::classifier::{self, Category, Level};
use crate::error::{AppError, AppResult};
use crate::state::{AppState, unix_now};

const MAX_CLASSIFY_PATHS: usize = 5_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildInfo {
    pub debug: bool,
    pub dry_run: bool,
    pub version: &'static str,
}

#[tauri::command]
pub fn get_build_info(state: State<'_, Arc<AppState>>) -> BuildInfo {
    BuildInfo {
        debug: cfg!(debug_assertions),
        dry_run: state.dry_run(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// Cleanup suggestions from the last scan. `None` when there is no scan yet.
#[tauri::command]
pub async fn get_suggestions(state: State<'_, Arc<AppState>>) -> AppResult<Option<Vec<Category>>> {
    let guard = state
        .delete
        .guard
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    state.with_index(|index| {
        classifier::suggestions(&state.rules, index, &guard, &state.home, unix_now())
    })
}

/// Safety level per path for the Files view dot. Paths with no rule are omitted.
#[tauri::command]
pub async fn classify_paths(
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
) -> AppResult<HashMap<String, Level>> {
    if paths.len() > MAX_CLASSIFY_PATHS {
        return Err(AppError::InvalidPath(format!(
            "too many paths (max {MAX_CLASSIFY_PATHS})"
        )));
    }
    let guard = state
        .delete
        .guard
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    Ok(paths
        .into_iter()
        .filter_map(|p| {
            classifier::classify_path(&state.rules, &guard, &state.home, Path::new(&p))
                .map(|level| (p, level))
        })
        .collect())
}

/// Step 1 of a delete: check and measure. Changes nothing.
#[tauri::command]
pub async fn prepare_delete(
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
    permanent: bool,
) -> AppResult<DeletePlan> {
    if let Some(bad) = paths.iter().find(|p| !PathBuf::from(p).is_absolute()) {
        return Err(AppError::InvalidPath(format!("{bad} is not a full path")));
    }
    state.delete.prepare(&paths, permanent, state.dry_run())
}

/// Step 2: run a reviewed and confirmed plan.
#[tauri::command]
pub async fn execute_delete(
    state: State<'_, Arc<AppState>>,
    plan_id: u64,
    confirmation: Option<String>,
) -> AppResult<DeleteResult> {
    state
        .delete
        .execute(plan_id, confirmation.as_deref(), unix_now())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    #[serde(flatten)]
    pub entry: ActionEntry,
    pub can_undo: bool,
}

#[tauri::command]
pub fn get_history(state: State<'_, Arc<AppState>>) -> Vec<HistoryEntry> {
    state
        .delete
        .log
        .list()
        .into_iter()
        .map(|entry| HistoryEntry {
            can_undo: entry.can_undo(),
            entry,
        })
        .collect()
}

#[tauri::command]
pub async fn undo_action(state: State<'_, Arc<AppState>>, id: u64) -> AppResult<ActionEntry> {
    state.delete.log.undo(id)
}
