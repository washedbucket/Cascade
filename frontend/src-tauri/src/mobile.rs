//! Stand-ins on Android and iOS for the parts that only make sense on a desktop: the tray icon, and updates (the
//! app stores update the app there). The commands keep their names so the interface works unchanged; they answer
//! that the feature is not on this device.

pub mod tray {
    pub fn install(_app: &tauri::App) -> tauri::Result<()> {
        Ok(())
    }
    pub fn on_window_event(_window: &tauri::Window, _event: &tauri::WindowEvent) {}
}

pub mod updates {
    use serde_json::{Value, json};

    const STORE: &str = "updates come from the app store on this device";

    pub fn manage(_app: &tauri::App) {}
    pub fn check_on_launch(_app: &tauri::AppHandle) {}

    #[tauri::command(rename_all = "snake_case")]
    pub fn update_settings() -> Value {
        json!({ "endpoint": "", "pubkey": "", "history": null, "mobile": true })
    }
    #[tauri::command(rename_all = "snake_case")]
    pub fn update_save(endpoint: String, pubkey: String, history: Option<String>) -> Result<Value, String> {
        let _ = (endpoint, pubkey, history);
        Err(STORE.into())
    }
    #[tauri::command(rename_all = "snake_case")]
    pub fn update_check() -> Result<Option<Value>, String> {
        Ok(None)
    }
    #[tauri::command(rename_all = "snake_case")]
    pub fn update_install(version: String) -> Result<(), String> {
        let _ = version;
        Err(STORE.into())
    }
    #[tauri::command(rename_all = "snake_case")]
    pub fn update_versions(include_online: bool) -> Result<Vec<Value>, String> {
        let _ = include_online;
        Ok(Vec::new())
    }
    #[tauri::command(rename_all = "snake_case")]
    pub fn update_rollback(version: String) -> Result<(), String> {
        let _ = version;
        Err(STORE.into())
    }
}

/// lwlaf:begin
/// This module's commands on LwLaF, called the same way the frontend calls them through Tauri.
///
/// Note:
///
/// lwlaf:end
pub(crate) fn lwlaf_commands(builder: lwlaf::Builder) -> lwlaf::Builder {
    use crate::host;
    builder
        .command("update_settings", |_args, _app| host::json(update_settings()))
        .command("update_save", |args, _app| {
            host::reply(update_save(
                host::arg::<String>(&args, "endpoint")?,
                host::arg::<String>(&args, "pubkey")?,
                host::arg::<Option<String>>(&args, "history")?,
            ))
        })
        .command("update_check", |_args, _app| host::reply(update_check()))
        .command("update_install", |args, _app| host::reply(update_install(host::arg::<String>(&args, "version")?)))
        .command("update_versions", |args, _app| {
            host::reply(update_versions(host::arg::<bool>(&args, "include_online")?))
        })
        .command("update_rollback", |args, _app| host::reply(update_rollback(host::arg::<String>(&args, "version")?)))
}
