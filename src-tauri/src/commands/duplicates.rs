use std::path::Path;
use std::sync::{Arc, PoisonError};

use tauri::State;

use crate::duplicates::drive::{self, DriveReport, LocalFolderSource};
use crate::duplicates::{self, DuplicatesReport, READ_BUDGET};
use crate::error::AppResult;
use crate::state::AppState;

fn exists(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Drop files removed since the report was made; groups need two copies left.
fn prune_duplicates(mut report: DuplicatesReport) -> DuplicatesReport {
    for g in &mut report.groups {
        g.files.retain(|f| exists(&f.path));
    }
    report.groups.retain(|g| g.files.len() > 1);
    report
}

/// Duplicate files from the last scan (byte-identical). Cached per scan; `refresh` re-checks.
/// `None` without a scan.
#[tauri::command]
pub async fn find_duplicates(
    state: State<'_, Arc<AppState>>,
    refresh: bool,
) -> AppResult<Option<DuplicatesReport>> {
    let Some(index) = state.fresh_index()? else {
        return Ok(None);
    };
    let scan = index.summary()?.finished_at;
    if !refresh
        && let Some((key, report)) = state
            .duplicates_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        && key == scan
    {
        return Ok(Some(prune_duplicates(report)));
    }
    let protected = |p: &Path| state.is_protected(p);
    let report = duplicates::find(&index, &protected, &state.home, READ_BUDGET)?;
    *state
        .duplicates_cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((scan, report.clone()));
    Ok(Some(report))
}

/// Files on this Mac that are also in Google Drive (local Drive folder, no sign-in).
/// Cached per scan; `refresh` re-checks.
#[tauri::command]
pub async fn find_drive_matches(
    state: State<'_, Arc<AppState>>,
    refresh: bool,
) -> AppResult<Option<DriveReport>> {
    let Some(index) = state.fresh_index()? else {
        return Ok(None);
    };
    let scan = index.summary()?.finished_at;
    if !refresh
        && let Some((key, mut report)) = state
            .drive_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        && key == scan
    {
        report.matches.retain(|m| exists(&m.local_path));
        report.downloaded.retain(|d| exists(&d.path));
        return Ok(Some(report));
    }
    let source = LocalFolderSource::discover(&state.home);
    let protected = |p: &Path| state.is_protected(p);
    let report = drive::match_drive(&index, &source, &protected, READ_BUDGET)?;
    *state
        .drive_cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((scan, report.clone()));
    Ok(Some(report))
}
