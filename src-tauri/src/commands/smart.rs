use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State};

use crate::error::{AppError, AppResult};
use crate::explainer::{self, Explanation};
use crate::files::browse::resolve_user_path;
use crate::monitor::trend::{self, TrendPoint};
use crate::state::AppState;

/// Daily free-space samples (oldest first).
#[tauri::command]
pub fn get_trend<R: Runtime>(app: AppHandle<R>) -> AppResult<Vec<TrendPoint>> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::Io(std::io::Error::other(e.to_string())))?;
    Ok(trend::load(&dir.join(trend::TREND_FILE)))
}

/// Ask the local Ollama model what a folder is. Only names and sizes are sent.
#[tauri::command]
pub async fn explain_folder(
    state: State<'_, Arc<AppState>>,
    path: String,
    size: Option<u64>,
) -> AppResult<Explanation> {
    let settings = state.settings.get();
    if !settings.ai_enabled {
        return Err(AppError::Explainer(
            "turn on Ask AI in Settings first".into(),
        ));
    }
    let dir = resolve_user_path(&path, &state.home)?;
    if !dir.is_dir() {
        return Err(AppError::InvalidPath(format!(
            "{} is not a folder",
            dir.display()
        )));
    }
    explainer::explain(&dir, size, &settings.ai_model)
}

/// Installed Ollama models (for the Ask AI model picker).
#[tauri::command]
pub async fn get_ollama_models(
    state: State<'_, Arc<AppState>>,
) -> AppResult<crate::cleaners::ollama::OllamaStatus> {
    Ok(crate::cleaners::ollama::status(&state.home))
}
