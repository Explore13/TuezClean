//! DiskPilot core.

mod commands;
mod error;
mod permissions;
mod tray;

use tauri::WindowEvent;
use tauri_plugin_autostart::MacosLauncher;

/// Passed by the login item so a login launch stays in the menu bar without opening the window.
const BACKGROUND_ARG: &str = "--background";

pub fn run() {
    let result = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![BACKGROUND_ARG]),
        ))
        .invoke_handler(tauri::generate_handler![
            commands::app::relaunch_app,
            commands::permissions::get_full_disk_access_status,
            commands::permissions::open_full_disk_access_settings,
        ])
        .setup(|app| {
            // Menu bar app: no Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            tray::create(app.handle())?;

            let started_in_background = std::env::args().any(|arg| arg == BACKGROUND_ARG);
            if !started_in_background {
                tray::show_main_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window hides it; the app keeps running in the menu bar.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                api.prevent_close();
                if let Err(err) = window.hide() {
                    log::warn!("could not hide main window: {err}");
                }
            }
        })
        .run(tauri::generate_context!());

    if let Err(err) = result {
        log::error!("DiskPilot failed to start: {err}");
        eprintln!("DiskPilot failed to start: {err}");
        std::process::exit(1);
    }
}
