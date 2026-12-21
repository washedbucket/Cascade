//! The tray icon that keeps Cascade running when its window closes, and the window events that hide instead of
//! quitting.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};

static QUITTING: AtomicBool = AtomicBool::new(false);

fn config() -> Option<cascade_cli::config::CascadeConfig> {
    crate::turns::workspace().ok().and_then(|w| cascade_cli::config::load(&w).ok())
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn install(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Cascade", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Cascade", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("cascade").tooltip("Cascade").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon().cloned() {
        tray = tray.icon(icon);
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "open" => show(app),
        "quit" => {
            QUITTING.store(true, Ordering::Relaxed);
            app.exit(0);
        }
        _ => {}
    })
    .on_tray_icon_event(|tray, event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            show(tray.app_handle());
        }
    })
    .build(app)?;
    std::thread::spawn(|| {
        let mut awake = false;
        loop {
            let want = config().is_some_and(|c| c.keep_awake) && (crate::turns::busy() || crate::meshes::busy());
            if want || awake {
                cascade_cli::power::stay_awake(want);
                awake = want;
            }
            std::thread::sleep(std::time::Duration::from_secs(20));
        }
    });
    Ok(())
}

pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && window.label() == "main"
        && !QUITTING.load(Ordering::Relaxed)
        && config().is_none_or(|c| c.close_to_tray)
    {
        api.prevent_close();
        let _ = window.hide();
    }
}
