use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State};

use serde::Serialize;

use crate::classifier::{self, Level};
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleInfo {
    pub title: String,
    pub level: Level,
    pub reason: String,
    pub restore: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemExplanation {
    /// Why DiskPilot protects it, if it does.
    pub protected: Option<String>,
    /// DiskPilot's own cleanup rule for it, if one matches.
    pub rule: Option<RuleInfo>,
    /// Local AI explanation, when Ask AI is on.
    pub ai: Option<Explanation>,
    /// Why there is no AI explanation (off, no model, Ollama not running…).
    pub ai_note: Option<String>,
}

/// Explain a file or folder: DiskPilot's own knowledge first (instant), then the local AI
/// if it is turned on. AI problems never fail the whole request.
#[tauri::command]
pub async fn explain_item(
    state: State<'_, Arc<AppState>>,
    path: String,
    size: Option<u64>,
) -> AppResult<ItemExplanation> {
    let target = resolve_user_path(&path, &state.home)?;
    let protected = state
        .delete
        .guard
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .check_static(&target)
        .err()
        .map(|b| b.reason);
    let rule = classifier::matching_rule(&state.rules, &state.home, &target).map(|r| RuleInfo {
        title: r.title.clone(),
        level: r.level,
        reason: r.reason.clone(),
        restore: r.restore.clone(),
    });
    let settings = state.settings.get();
    let (ai, ai_note) = if !settings.ai_enabled {
        (
            None,
            Some(
                "Turn on Ask AI in Settings for a detailed explanation from your local model."
                    .to_owned(),
            ),
        )
    } else {
        match explainer::explain(&target, size, &settings.ai_model) {
            Ok(e) => (Some(e), None),
            Err(err) => (None, Some(err.to_string())),
        }
    };
    Ok(ItemExplanation {
        protected,
        rule,
        ai,
        ai_note,
    })
}

/// Installed Ollama models (for the Ask AI model picker).
#[tauri::command]
pub async fn get_ollama_models(
    state: State<'_, Arc<AppState>>,
) -> AppResult<crate::cleaners::ollama::OllamaStatus> {
    Ok(crate::cleaners::ollama::status(&state.home))
}
