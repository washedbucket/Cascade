//! The desktop on LwLaF: helpers the generated command table (`lwlaf_commands.rs`) uses to read arguments, run
//! async commands and turn results into the JSON the frontend gets, plus the LwLaF entry point.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::OnceLock;

/// One argument by name; a missing one reads as `null`, so `Option` arguments may be left out as with Tauri.
pub fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T, String> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null)).map_err(|e| format!("argument `{key}`: {e}"))
}

pub fn json<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

pub fn reply<T: Serialize, E: std::fmt::Display>(result: Result<T, E>) -> Result<Value, String> {
    result.map_err(|e| e.to_string()).and_then(json)
}

/// Runs an async command to its end on the shared runtime; LwLaF already gives each call its own thread.
pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME
        .get_or_init(|| tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the async runtime"))
        .block_on(future)
}

/// The frontend folder for LwLaF (`CASCADE_UI`, else `ui/` beside the program), when it is there.
pub fn installed() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let ui = std::env::var_os("CASCADE_UI").map(std::path::PathBuf::from).unwrap_or_else(|| exe.with_file_name("ui"));
    ui.join("lwlaf.json").is_file().then_some(ui)
}

/// Starts the desktop on LwLaF: the web frontend in the system webview, inside Nrl's native window.
pub fn run(frontend: std::path::PathBuf) -> Result<i32, String> {
    crate::embedded::mount(crate::lwlaf_commands::register(lwlaf::Builder::new()))
        .source(frontend)
        .run_with(lwlaf::Options::default())
}
