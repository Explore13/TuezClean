use std::sync::Arc;

use tauri::{AppHandle, Runtime, State};

use crate::error::AppResult;
use crate::platform::volume::{self, VolumeUsage};
use crate::state::{AppState, ScanState};

#[tauri::command]
pub fn start_scan<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<AppState>>) -> AppResult<()> {
    state.inner().start_scan(app)
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, Arc<AppState>>) {
    state.cancel_scan();
}

#[tauri::command]
pub fn get_scan_state(state: State<'_, Arc<AppState>>) -> ScanState {
    state.scan_state()
}

/// Capacity of the volume TuezClean scans (the Data volume on modern macOS).
#[tauri::command]
pub async fn get_volume_usage(state: State<'_, Arc<AppState>>) -> AppResult<VolumeUsage> {
    volume::volume_usage(state.scan_root())
}
