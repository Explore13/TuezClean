use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_autostart::ManagerExt;

use crate::error::{AppError, AppResult};
use crate::monitor::{self, rules};
use crate::platform::volume::{self, VolumeUsage};
use crate::settings::Settings;
use crate::state::{AppState, unix_now};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeStatus {
    pub usage: VolumeUsage,
    pub free_percent: f64,
    pub level: rules::SpaceLevel,
}

#[tauri::command]
pub async fn get_volume_status(state: State<'_, Arc<AppState>>) -> AppResult<VolumeStatus> {
    let usage = volume::volume_usage(state.scan_root())?;
    let prefs = state.settings.get().alerts;
    Ok(VolumeStatus {
        free_percent: rules::free_percent(&usage),
        level: rules::level_for(&usage, &prefs),
        usage,
    })
}

/// Pause alerts for `days` (0 resumes them).
#[tauri::command]
pub fn snooze_alerts(state: State<'_, Arc<AppState>>, days: u32) -> AppResult<Settings> {
    if days > 30 {
        return Err(AppError::InvalidSettings("snooze at most 30 days".into()));
    }
    let mut settings = state.settings.get();
    settings.alerts.snoozed_until = if days == 0 {
        0
    } else {
        unix_now() + i64::from(days) * rules::DAY
    };
    let saved = state.settings.save(settings)?;
    state.check_monitor();
    Ok(saved)
}

/// Turn "open at login" on or off (macOS login item) and remember the choice.
#[tauri::command]
pub fn set_open_at_login<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> AppResult<Settings> {
    let launcher = app.autolaunch();
    let result = if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    };
    result.map_err(|e| AppError::LoginItem(e.to_string()))?;
    let mut settings = state.settings.get();
    settings.open_at_login = launcher
        .is_enabled()
        .map_err(|e| AppError::LoginItem(e.to_string()))?;
    state.settings.save(settings)
}

/// Send a sample notification so the user can confirm alerts are allowed.
#[tauri::command]
pub fn send_test_alert<R: Runtime>(app: AppHandle<R>) {
    monitor::notify(
        &app,
        "DiskPilot alerts are on",
        "You will be told here when space runs low.",
    );
}
