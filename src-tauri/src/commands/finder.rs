use std::process::Command;
use std::sync::Arc;

use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Select the item in a Finder window. The path comes from the index (by id), never from the UI.
#[tauri::command]
pub async fn reveal_in_finder(state: State<'_, Arc<AppState>>, id: i64) -> AppResult<()> {
    let path = state.require_index(|index| index.real_path(id))?;
    if std::fs::symlink_metadata(&path).is_err() {
        return Err(AppError::PathMissing(path.display().to_string()));
    }
    // Arguments are passed directly (no shell), so special characters in names are safe.
    let status = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(AppError::Reveal(status.to_string()))
    }
}
