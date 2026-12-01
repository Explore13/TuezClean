use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State};

use serde::Serialize;

use crate::classifier::{self, Level};
use crate::error::{AppError, AppResult};
use crate::explainer::provider::{CLOUD, valid_api_key};
use crate::explainer::{self, AiChoice, AiProvider, Explanation};
use crate::files::browse::resolve_user_path;
use crate::monitor::trend::{self, TrendPoint};
use crate::platform::keychain;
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
    /// Why TuezClean protects it, if it does.
    pub protected: Option<String>,
    /// TuezClean's own cleanup rule for it, if one matches.
    pub rule: Option<RuleInfo>,
    /// Local AI explanation, when Ask AI is on.
    pub ai: Option<Explanation>,
    /// Why there is no AI explanation (off, no model, Ollama not running…).
    pub ai_note: Option<String>,
}

/// Explain a file or folder: TuezClean's own knowledge first (instant), then the local AI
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
    let (ai, ai_note) = if settings.ai_enabled {
        match ai_choice_key(settings.ai_provider).and_then(|key| {
            let choice = AiChoice {
                provider: settings.ai_provider,
                model: settings.active_model(),
                api_key: key.as_deref(),
            };
            explainer::explain(&target, size, &choice, &state.home)
        }) {
            Ok(e) => (Some(e), None),
            Err(err) => (None, Some(err.to_string())),
        }
    } else {
        (
            None,
            Some(
                "Turn on Ask AI in Settings for a detailed explanation from an AI model."
                    .to_owned(),
            ),
        )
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

/// The saved API key for a cloud provider (`None` for Ollama).
fn ai_choice_key(provider: AiProvider) -> crate::error::AppResult<Option<String>> {
    if provider.is_cloud() {
        keychain::get(provider.key_account())
    } else {
        Ok(None)
    }
}

/// Cloud providers that have an API key saved in the Keychain. Keys themselves never leave Rust.
#[tauri::command]
pub async fn get_ai_keys() -> AppResult<Vec<AiProvider>> {
    let mut saved = Vec::new();
    for provider in CLOUD {
        if keychain::get(provider.key_account())?.is_some() {
            saved.push(provider);
        }
    }
    Ok(saved)
}

/// Save (or replace) a cloud provider's API key in the Keychain.
#[tauri::command]
pub async fn set_ai_key(provider: AiProvider, key: String) -> AppResult<()> {
    let key = key.trim();
    if !provider.is_cloud() {
        return Err(AppError::Explainer("Ollama needs no API key".into()));
    }
    if !valid_api_key(key) {
        return Err(AppError::Explainer(
            "that does not look like an API key".into(),
        ));
    }
    keychain::set(provider.key_account(), key)
}

/// Remove a cloud provider's API key from the Keychain.
#[tauri::command]
pub async fn delete_ai_key(provider: AiProvider) -> AppResult<()> {
    if !provider.is_cloud() {
        return Ok(());
    }
    keychain::delete(provider.key_account())
}

/// Send a tiny test prompt to the chosen provider and model. Returns the model that answered.
#[tauri::command]
pub async fn test_ai(provider: AiProvider, model: String) -> AppResult<String> {
    let key = ai_choice_key(provider)?;
    let model = if model.trim().is_empty() {
        provider.default_model().to_owned()
    } else {
        model
    };
    let choice = AiChoice {
        provider,
        model: &model,
        api_key: key.as_deref(),
    };
    explainer::ask(&choice, "Reply with the single word OK.")?;
    Ok(model)
}
