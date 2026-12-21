//! Starts the Cascade desktop app. Release builds on Windows run without a console window.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    cascade_desktop::run();
}
