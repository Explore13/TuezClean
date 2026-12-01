//! TuezClean core.

mod actions;
mod classifier;
mod cleaners;
mod commands;
mod duplicates;
mod error;
mod explainer;
mod files;
mod index;
mod migrate;
mod monitor;
mod organizer;
mod permissions;
mod platform;
mod safety;
mod scan_job;
mod scanner;
mod settings;
mod state;
mod tray;

use std::sync::Arc;

use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

/// Re-exports for integration tests in `tests/`. Not used by the app.
#[doc(hidden)]
pub mod testing {
    pub use crate::index::{IndexReader, SearchQuery, like_pattern};
    pub use crate::platform::firmlinks::DisplayPaths;
    pub use crate::scan_job::{ScanOutcome, run_scan};
    pub use crate::scanner::ScanProgress;
}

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
            commands::scan::start_scan,
            commands::scan::cancel_scan,
            commands::scan::get_scan_state,
            commands::scan::get_volume_usage,
            commands::index::get_scan_summary,
            commands::index::get_entry,
            commands::index::get_children,
            commands::index::get_ancestors,
            commands::index::get_largest_files,
            commands::index::get_unreadable_folders,
            commands::finder::reveal_in_finder,
            commands::files::get_locations,
            commands::files::resolve_path,
            commands::files::list_directory,
            commands::files::get_last_opened,
            commands::files::open_path,
            commands::files::reveal_path,
            commands::files::open_in_terminal,
            commands::files::quick_look,
            commands::files::get_recents,
            commands::files::start_recents_watch,
            commands::files::stop_recents_watch,
            commands::cleanup::get_build_info,
            commands::cleanup::get_suggestions,
            commands::cleanup::classify_paths,
            commands::cleanup::prepare_delete,
            commands::cleanup::execute_delete,
            commands::cleanup::get_history,
            commands::cleanup::undo_action,
            commands::alerts::get_volume_status,
            commands::alerts::snooze_alerts,
            commands::alerts::set_open_at_login,
            commands::alerts::send_test_alert,
            commands::devtools::get_dev_cleanup,
            commands::devtools::run_tool_cleaner,
            commands::devtools::remove_ollama_model,
            commands::duplicates::find_duplicates,
            commands::duplicates::find_drive_matches,
            commands::organize::search_files,
            commands::organize::get_organize_plan,
            commands::organize::apply_moves,
            commands::smart::get_trend,
            commands::smart::explain_item,
            commands::smart::get_ollama_models,
            commands::smart::get_ai_keys,
            commands::smart::set_ai_key,
            commands::smart::delete_ai_key,
            commands::smart::test_ai,
            commands::settings::get_settings,
            commands::settings::save_settings,
        ])
        .setup(|app| {
            // Menu bar app: no Dock icon.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let data_dir = app.path().app_data_dir()?;
            match migrate::copy_legacy_data(&data_dir) {
                Ok(0) => {}
                Ok(n) => log::info!("copied {n} files from the previous app name"),
                Err(err) => log::warn!("could not copy data from the previous app name: {err}"),
            }
            let home = app.path().home_dir()?;
            let app_state = Arc::new(state::AppState::new(&data_dir, home)?);
            app.manage(Arc::clone(&app_state));

            tray::create(app.handle())?;
            let handle = monitor::start(app.handle().clone(), Arc::clone(&app_state), &data_dir);
            *app_state
                .monitor
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(handle);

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
        log::error!("TuezClean failed to start: {err}");
        eprintln!("TuezClean failed to start: {err}");
        std::process::exit(1);
    }
}
