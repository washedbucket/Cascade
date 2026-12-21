//! `cascade-native`: the Cascade desktop interface drawn with Nrl. With `--png <file> [home|chat|settings]` it draws
//! one frame to a file instead of opening a window.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let result = match args.iter().position(|a| a == "--png") {
        Some(i) => {
            let page = match args.get(i + 2).map(String::as_str) {
                Some("chat") => cascade_native::Page::Chat,
                Some("settings") => cascade_native::Page::Settings,
                _ => cascade_native::Page::Home,
            };
            cascade_native::snapshot(page, 1400, 880, 1.0).and_then(|png| {
                std::fs::write(args.get(i + 1).map(String::as_str).unwrap_or("cascade-native.png"), png)
                    .map_err(|e| e.to_string())
            })
        }
        None => cascade_native::run(),
    };
    if let Err(e) = result {
        eprintln!("cascade-native: {e}");
        std::process::exit(1);
    }
}
