use std::sync::Arc;

use tauri::State;

use crate::error::AppResult;
use crate::settings::Settings;
use crate::state::AppState;

#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> Settings {
    state.settings.get()
}

#[tauri::command]
pub fn save_settings(state: State<'_, Arc<AppState>>, settings: Settings) -> AppResult<Settings> {
    let saved = state.settings.save(settings)?;
    state.refresh_protections();
    state.check_monitor();
    Ok(saved)
}
