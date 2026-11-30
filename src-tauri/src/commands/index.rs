use std::sync::Arc;

use tauri::State;

use crate::error::AppResult;
use crate::index::{Crumb, EntryView, ScanSummary};
use crate::state::AppState;

#[tauri::command]
pub async fn get_scan_summary(state: State<'_, Arc<AppState>>) -> AppResult<Option<ScanSummary>> {
    state.with_index(|index| index.summary())
}

#[tauri::command]
pub async fn get_entry(state: State<'_, Arc<AppState>>, id: i64) -> AppResult<EntryView> {
    state.require_index(|index| index.entry(id))
}

#[tauri::command]
pub async fn get_children(
    state: State<'_, Arc<AppState>>,
    id: i64,
    limit: u32,
) -> AppResult<Vec<EntryView>> {
    state.require_index(|index| index.children(id, limit))
}

#[tauri::command]
pub async fn get_ancestors(state: State<'_, Arc<AppState>>, id: i64) -> AppResult<Vec<Crumb>> {
    state.require_index(|index| index.ancestors(id))
}

#[tauri::command]
pub async fn get_largest_files(
    state: State<'_, Arc<AppState>>,
    limit: u32,
) -> AppResult<Vec<EntryView>> {
    state.require_index(|index| index.largest_files(limit))
}

/// Folders macOS did not let the last scan read. `None` without a scan.
#[tauri::command]
pub async fn get_unreadable_folders(
    state: State<'_, Arc<AppState>>,
) -> AppResult<Option<Vec<String>>> {
    state.with_index(|index| index.unreadable_dirs(1_000))
}
