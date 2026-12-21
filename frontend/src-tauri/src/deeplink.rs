//! `cascade://` links: open a page, a model on the hub or a chat, or start a chat or a picture from a prompt. The
//! window reads them with `deep_links` when it starts and gets later ones as `cascade://deeplink` events.

use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

pub const SCHEME: &str = "cascade";
const EVENT: &str = "cascade://deeplink";
const MAX_LINK: usize = 4096;

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Takes the links among `args` (command-line arguments or the URLs the system hands over) and passes them on.
pub fn handle(app: &AppHandle, args: impl IntoIterator<Item = String>) {
    let links: Vec<String> = args
        .into_iter()
        .filter(|a| a.len() <= MAX_LINK && a.to_ascii_lowercase().starts_with(&format!("{SCHEME}://")))
        .collect();
    if links.is_empty() {
        return;
    }
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).extend(links.iter().cloned());
    for link in links {
        let _ = app.emit(EVENT, link);
    }
    if let Some(window) = app.get_webview_window("main") {
        #[cfg(desktop)]
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Links that arrived and were not read yet.
#[tauri::command]
pub fn deep_links() -> Vec<String> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn install(app: &tauri::App) {
    use tauri_plugin_deep_link::DeepLinkExt;
    #[cfg(any(windows, target_os = "linux"))]
    let _ = app.deep_link().register_all();
    let app_handle = app.handle().clone();
    app.deep_link().on_open_url(move |event| handle_urls(&app_handle, event.urls().into_iter().map(|u| u.to_string())));
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        handle_urls(app.handle(), urls.into_iter().map(|u| u.to_string()));
    }
    handle(app.handle(), std::env::args().skip(1));
}

fn handle_urls(app: &AppHandle, urls: impl Iterator<Item = String>) {
    handle(app, urls.collect::<Vec<_>>());
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder.command("deep_links", |_args, _app| host::json(deep_links()))
}
