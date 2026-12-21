//! Tauri's build step for the desktop app: generates the context the app embeds (configuration, icons, permissions).

fn main() {
    tauri_build::build()
}
