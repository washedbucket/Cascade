//! The browser docked beside the chat: one for the user and one the assistant drives, placed, navigated and closed by
//! the interface.

use crate::browser;
use cascade_cli::browser::Initiator;
use cascade_cli::se::filters::Resource;
use serde::Deserialize;
use tauri::{AppHandle, Manager, Url};
#[cfg(desktop)]
use tauri::{LogicalPosition, LogicalSize};

pub const USER: &str = "dock";
pub const ASSISTANT: &str = "pilot";

fn workspace() -> Result<std::path::PathBuf, String> {
    crate::turns::workspace().map_err(|e| format!("{e:#}"))
}

fn known(label: &str) -> Result<(), String> {
    if crate::web::is_tab(label) || label == ASSISTANT { Ok(()) } else { Err("unknown browser".into()) }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn dock_open(
    app: AppHandle,
    url: String,
    label: Option<String>,
    private: Option<bool>,
) -> Result<String, String> {
    let workspace = workspace()?;
    let label = label.unwrap_or_else(|| USER.to_string());
    if !crate::web::is_tab(&label) {
        return Err("unknown browser tab".into());
    }
    let target = browser::resolve_as(&workspace, &url, None, Resource::Document, false, Initiator::User)?;
    let target = Url::parse(&target).map_err(|e| e.to_string())?;
    if let Some(webview) = app.get_webview(&label) {
        webview.navigate(target.clone()).map_err(|e| e.to_string())?;
    } else {
        browser::dock(&app, workspace, &label, target.clone(), private.unwrap_or(false), Initiator::User)?;
    }
    Ok(target.to_string())
}

#[derive(Debug, Deserialize)]
#[cfg_attr(mobile, allow(dead_code))]
pub struct Place {
    label: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    visible: bool,
}

#[tauri::command(rename_all = "snake_case")]
pub fn dock_place(app: AppHandle, place: Place) -> Result<(), String> {
    known(&place.label)?;
    let Some(webview) = app.get_webview(&place.label) else { return Ok(()) };
    #[cfg(mobile)]
    {
        let _ = webview;
        Err("the docked browser needs the desktop app".into())
    }
    #[cfg(desktop)]
    {
        if !place.visible || place.width < 8.0 || place.height < 8.0 {
            return webview.hide().map_err(|e| e.to_string());
        }
        webview.set_position(LogicalPosition::new(place.x, place.y)).map_err(|e| e.to_string())?;
        webview.set_size(LogicalSize::new(place.width, place.height)).map_err(|e| e.to_string())?;
        webview.show().map_err(|e| e.to_string())
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn dock_go(app: AppHandle, label: String, action: String) -> Result<(), String> {
    known(&label)?;
    let webview = app.get_webview(&label).ok_or("the browser is closed")?;
    match action.as_str() {
        "back" => webview.eval("history.back()"),
        "forward" => webview.eval("history.forward()"),
        "reload" => webview.reload(),
        "stop" => webview.eval("window.stop()"),
        _ => return Err("unknown browser action".into()),
    }
    .map_err(|e| e.to_string())
}

#[tauri::command(rename_all = "snake_case")]
pub fn dock_state(app: AppHandle) -> Vec<(String, String)> {
    app.webviews()
        .into_iter()
        .filter(|(label, _)| known(label).is_ok())
        .map(|(label, w)| (label, w.url().map(|u| u.to_string()).unwrap_or_default()))
        .collect()
}

#[tauri::command(rename_all = "snake_case")]
pub fn dock_close(app: AppHandle, label: String) -> Result<(), String> {
    known(&label)?;
    #[cfg(mobile)]
    let _ = app;
    #[cfg(desktop)]
    if let Some(webview) = app.get_webview(&label) {
        webview.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}
