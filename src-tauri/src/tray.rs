//! Menu bar (tray) icon: left click opens the window, right click shows the menu.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

const MENU_OPEN: &str = "open";
const MENU_QUIT: &str = "quit";
const TRAY_ID: &str = "main";

fn build_menu<R: Runtime>(app: &AppHandle<R>, status: &[String]) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    for line in status {
        // Disabled items act as read-only status lines.
        menu.append(&MenuItem::new(app, line, false, None::<&str>)?)?;
    }
    if !status.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&MenuItem::with_id(
        app,
        MENU_OPEN,
        "Open DiskPilot",
        true,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        MENU_QUIT,
        "Quit DiskPilot",
        true,
        Some("Cmd+Q"),
    )?)?;
    Ok(menu)
}

pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let menu = build_menu(app, &[])?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray-icon.png"))?)
        .tooltip("DiskPilot")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_OPEN => show_main_window(app),
            MENU_QUIT => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Replace the status lines at the top of the menu bar menu (and the tooltip).
pub fn set_status<R: Runtime>(app: &AppHandle<R>, status: &[String]) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    match build_menu(app, status) {
        Ok(menu) => {
            if let Err(err) = tray.set_menu(Some(menu)) {
                log::warn!("could not update menu bar status: {err}");
            }
        }
        Err(err) => log::warn!("could not build menu bar status: {err}"),
    }
    let tooltip = status
        .first()
        .map_or("DiskPilot".to_owned(), |s| format!("DiskPilot — {s}"));
    if let Err(err) = tray.set_tooltip(Some(tooltip)) {
        log::warn!("could not update tooltip: {err}");
    }
}

/// Show, unminimize, and focus the main window. Logs instead of failing: a tray click must never crash the app.
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window("main") else {
        log::error!("main window missing");
        return;
    };
    for result in [window.show(), window.unminimize(), window.set_focus()] {
        if let Err(err) = result {
            log::warn!("could not bring main window forward: {err}");
        }
    }
}
