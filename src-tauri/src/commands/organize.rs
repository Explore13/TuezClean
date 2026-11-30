use std::path::Path;
use std::sync::{Arc, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::actions::moves::{self, MoveRequest, MoveResult};
use crate::error::{AppError, AppResult};
use crate::files::kind::{FileKind, classify};
use crate::index::{EntryView, SearchQuery};
use crate::organizer::{self, OrganizePlan};
use crate::state::{AppState, unix_now};

const MAX_RESULTS: u32 = 1_000;
const MAX_MOVES: usize = 5_000;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    #[serde(flatten)]
    pub query: SearchQuery,
    pub kind: Option<FileKind>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    #[serde(flatten)]
    pub entry: EntryView,
    pub kind: FileKind,
}

/// Search the whole index (including hidden folders). `None` without a scan.
#[tauri::command]
pub async fn search_files(
    state: State<'_, Arc<AppState>>,
    request: SearchRequest,
) -> AppResult<Option<Vec<SearchHit>>> {
    let mut query = request.query;
    if query.text.trim().is_empty() {
        return Ok(Some(Vec::new()));
    }
    query.limit = if query.limit == 0 {
        MAX_RESULTS
    } else {
        query.limit.min(MAX_RESULTS)
    };
    // Over-fetch when filtering by kind so the filter still returns useful results.
    if request.kind.is_some() {
        query.limit = MAX_RESULTS * 4;
    }
    let found = state.with_index(|index| index.search(&query))?;
    Ok(found.map(|entries| {
        entries
            .into_iter()
            .filter(|e| std::fs::symlink_metadata(&e.path).is_ok())
            .map(|e| SearchHit {
                kind: classify(Path::new(&e.path), e.is_dir),
                entry: e,
            })
            .filter(|h| request.kind.is_none_or(|k| h.kind == k))
            .take(MAX_RESULTS as usize)
            .collect()
    }))
}

#[tauri::command]
pub async fn get_organize_plan(state: State<'_, Arc<AppState>>) -> AppResult<OrganizePlan> {
    let guard = state
        .delete
        .guard
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    let plan =
        state.with_index(|index| organizer::plan(Some(index), &guard, &state.home, unix_now()))?;
    match plan {
        Some(p) => Ok(p),
        None => organizer::plan(None, &guard, &state.home, unix_now()),
    }
}

/// Apply organizer moves the user confirmed. Re-validated here; only Downloads and Desktop.
#[tauri::command]
pub async fn apply_moves(
    state: State<'_, Arc<AppState>>,
    moves: Vec<MoveRequest>,
) -> AppResult<Vec<MoveResult>> {
    if moves.len() > MAX_MOVES {
        return Err(AppError::InvalidPath(format!(
            "too many moves at once (max {MAX_MOVES})"
        )));
    }
    let roots = [state.home.join("Downloads"), state.home.join("Desktop")];
    let guard = state
        .delete
        .guard
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    moves::apply(
        &moves,
        &roots,
        &guard,
        &state.delete.log,
        state.dry_run(),
        unix_now(),
    )
}
