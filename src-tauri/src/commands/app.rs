use tauri::{AppHandle, Runtime};

/// Quit and start DiskPilot again (needed after granting Full Disk Access on some macOS versions).
#[tauri::command]
pub fn relaunch_app<R: Runtime>(app: AppHandle<R>) {
    app.restart();
}
