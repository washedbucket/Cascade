//! The window backdrop on Windows 11 (Mica, Acrylic or Tabbed) and macOS vibrancy, set from the appearance settings.
//!
//!
//! Note:
//!
//! Phones draw their own backgrounds; window materials are a desktop feature.

use tauri::window::Effect;
#[cfg(desktop)]
use tauri::window::{Color, EffectsBuilder};
use tauri::{AppHandle, Manager, WebviewWindow};

fn apply(window: &WebviewWindow, backdrop: &str) -> tauri::Result<()> {
    let effect = match backdrop {
        "mica" => Some(Effect::Mica),
        "acrylic" => Some(Effect::Acrylic),
        "tabbed" => Some(Effect::Tabbed),
        _ => None,
    };
    #[cfg(mobile)]
    {
        let _ = (window, effect);
        return Ok(());
    }
    #[cfg(desktop)]
    match effect {
        Some(effect) => {
            window.set_background_color(Some(Color(0, 0, 0, 0)))?;
            window.set_effects(EffectsBuilder::new().effect(effect).build())
        }
        None => {
            window.set_effects(None)?;
            window.set_background_color(None)
        }
    }
}

pub fn restore(app: &tauri::App) {
    let backdrop = crate::turns::workspace()
        .ok()
        .and_then(|w| cascade_cli::config::load(&w).ok())
        .map(|c| c.theme.backdrop)
        .unwrap_or_default();
    if backdrop != "none"
        && let Some(window) = app.get_webview_window("main")
    {
        let _ = apply(&window, &backdrop);
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_backdrop(app: AppHandle, backdrop: String) -> Result<bool, String> {
    if !cascade_cli::config::BACKDROPS.contains(&backdrop.as_str()) {
        return Err(format!("unknown window backdrop {backdrop}"));
    }
    let window = app.get_webview_window("main").ok_or("the main window is not open")?;
    apply(&window, &backdrop).map_err(|e| e.to_string())?;
    Ok(cfg!(windows))
}
