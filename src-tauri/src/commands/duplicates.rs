use std::sync::{Arc, PoisonError};

use tauri::State;

use crate::duplicates::drive::{self, DriveReport, LocalFolderSource};
use crate::duplicates::{self, DuplicatesReport, READ_BUDGET};
use crate::error::AppResult;
use crate::state::AppState;

/// Duplicate files from the last scan (byte-identical). `None` without a scan.
#[tauri::command]
pub async fn find_duplicates(
    state: State<'_, Arc<AppState>>,
) -> AppResult<Option<DuplicatesReport>> {
    let guard = state
        .delete
        .guard
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    state.with_index(|index| duplicates::find(index, &guard, &state.home, READ_BUDGET))
}

/// Files on this Mac that are also in Google Drive (local Drive folder, no sign-in).
#[tauri::command]
pub async fn find_drive_matches(state: State<'_, Arc<AppState>>) -> AppResult<Option<DriveReport>> {
    let source = LocalFolderSource::discover(&state.home);
    let guard = state
        .delete
        .guard
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    state.with_index(|index| drive::match_drive(index, &source, &guard, READ_BUDGET))
}
