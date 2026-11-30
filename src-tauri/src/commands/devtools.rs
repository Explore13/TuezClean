use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::actions::log::{ActionEntry, Method};
use crate::cleaners::{self, DevPath, ToolRun, ToolStatus, ollama};
use crate::error::{AppError, AppResult};
use crate::state::{AppState, unix_now};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevCleanup {
    pub tools: Vec<ToolStatus>,
    pub paths: Vec<DevPath>,
    pub ollama: ollama::OllamaStatus,
}

/// Status of every developer cleaner (tools detected, sizes measured now).
#[tauri::command]
pub async fn get_dev_cleanup(state: State<'_, Arc<AppState>>) -> AppResult<DevCleanup> {
    let home = state.home.clone();
    Ok(DevCleanup {
        tools: cleaners::tool_cleaners(&home)
            .iter()
            .map(|c| cleaners::status(c, &home))
            .collect(),
        paths: cleaners::dev_paths(&home),
        ollama: ollama::status(&home),
    })
}

fn record(state: &AppState, run: &ToolRun) {
    if run.simulated || !run.success {
        return;
    }
    let entry = ActionEntry {
        id: 0,
        time: unix_now(),
        method: Method::Command,
        // History shows this line: the exact command is the clearest description.
        original_path: run.command.clone(),
        trash_path: None,
        size: run.freed.unwrap_or(0),
        undone: false,
        detail: None,
    };
    if let Err(err) = state.delete.log.record(entry) {
        log::warn!("could not record cleaner run: {err}");
    }
}

/// Run one tool cleaner by id (after the user confirmed the exact command).
#[tauri::command]
pub async fn run_tool_cleaner(state: State<'_, Arc<AppState>>, id: String) -> AppResult<ToolRun> {
    let cleaner = cleaners::tool_cleaners(&state.home)
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| AppError::Cleaner(format!("unknown cleaner {id}")))?;
    let run = cleaners::run(&cleaner, &state.home, state.dry_run())?;
    record(&state, &run);
    state.check_monitor();
    Ok(run)
}

#[tauri::command]
pub async fn remove_ollama_model(
    state: State<'_, Arc<AppState>>,
    name: String,
) -> AppResult<ToolRun> {
    let run = ollama::remove(&state.home, &name, state.dry_run())?;
    record(&state, &run);
    state.check_monitor();
    Ok(run)
}
