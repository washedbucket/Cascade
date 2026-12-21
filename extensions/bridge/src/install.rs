//! Registers `com.cascade.bridge` as a native messaging host for the current user.

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const NAME: &str = "com.cascade.bridge";
const FIREFOX_ID: &str = "cascade@washedbucket";

pub fn run(args: &[String]) -> Result<()> {
    let chrome = match args {
        [] => None,
        [flag, id] if flag == "--chrome" => {
            ensure!(
                id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)),
                "{id} is not a Chrome extension id"
            );
            Some(id)
        }
        _ => anyhow::bail!("usage: cascade-bridge install [--chrome <extension id>]"),
    };
    let program = std::env::current_exe()?;
    let mut manifest = json!({ "name": NAME, "description": "Cascade bridge", "path": program, "type": "stdio" });
    manifest["allowed_extensions"] = json!([FIREFOX_ID]);
    register(Browser::Firefox, &program, &manifest)?;
    if let Some(id) = chrome {
        manifest.as_object_mut().context("not an object")?.remove("allowed_extensions");
        manifest["allowed_origins"] = json!([format!("chrome-extension://{id}/")]);
        register(Browser::Chrome, &program, &manifest)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Browser {
    Firefox,
    Chrome,
}

/// Windows finds the manifest through the registry; it is written next to the program.
#[cfg(windows)]
fn register(browser: Browser, program: &Path, manifest: &Value) -> Result<()> {
    let (file, key) = match browser {
        Browser::Firefox => ("cascade-bridge.firefox.json", r"HKCU\Software\Mozilla\NativeMessagingHosts"),
        Browser::Chrome => ("cascade-bridge.chrome.json", r"HKCU\Software\Google\Chrome\NativeMessagingHosts"),
    };
    let path: PathBuf = program.with_file_name(file);
    write(&path, manifest)?;
    let status = std::process::Command::new("reg")
        .args(["add", &format!(r"{key}\{NAME}"), "/ve", "/t", "REG_SZ", "/f", "/d"])
        .arg(&path)
        .status()?;
    ensure!(status.success(), "the registry entry was not written");
    Ok(())
}

#[cfg(not(windows))]
fn register(browser: Browser, _program: &Path, manifest: &Value) -> Result<()> {
    let mac = cfg!(target_os = "macos");
    let folder = match (browser, mac) {
        (Browser::Firefox, true) => "Library/Application Support/Mozilla/NativeMessagingHosts",
        (Browser::Firefox, false) => ".mozilla/native-messaging-hosts",
        (Browser::Chrome, true) => "Library/Application Support/Google/Chrome/NativeMessagingHosts",
        (Browser::Chrome, false) => ".config/google-chrome/NativeMessagingHosts",
    };
    let home: PathBuf = extras::fs::home_dir().context("no home folder")?;
    write(&home.join(folder).join(format!("{NAME}.json")), manifest)
}

fn write(path: &Path, manifest: &Value) -> Result<()> {
    extras::fs::write_atomic(path, &serde_json::to_vec_pretty(manifest)?)?;
    println!("wrote {}", path.display());
    Ok(())
}
