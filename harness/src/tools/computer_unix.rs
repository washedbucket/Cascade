//! Computer use on Linux and macOS, through the tools these systems already ship or package: on X11 `xdotool` with
//! a screenshot tool (`maim`, `scrot`, ImageMagick's `import` or `gnome-screenshot`), on Wayland `grim` with
//! `ydotool` or `wtype`, and on macOS `screencapture` with JavaScript for Automation (CoreGraphics events, no extra
//! install). Background mode (acting on one window behind the user) stays Windows-only.

use super::{Action, Shot, scale};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Desktop {
    X11,
    Wayland,
    Mac,
}

fn has(tool: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(tool).is_file()))
}

pub(super) fn desktop() -> Option<Desktop> {
    if cfg!(target_os = "macos") {
        return Some(Desktop::Mac);
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && has("grim") && (has("ydotool") || has("wtype")) {
        return Some(Desktop::Wayland);
    }
    if std::env::var_os("DISPLAY").is_some()
        && has("xdotool")
        && ["maim", "scrot", "import", "gnome-screenshot"].iter().any(|t| has(t))
    {
        return Some(Desktop::X11);
    }
    None
}

/// Which tools are missing, for a clear message when computer use cannot start.
pub(super) fn missing() -> String {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        "on Wayland, computer use needs grim and ydotool (or wtype); install them from your distribution".into()
    } else if std::env::var_os("DISPLAY").is_some() {
        "on X11, computer use needs xdotool and a screenshot tool (maim, scrot or ImageMagick); install them from your distribution".into()
    } else {
        "computer use needs a graphical session (X11, Wayland or macOS)".into()
    }
}

fn run(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("could not start {program}"))?;
    // Input tools return at once; a hung one must not hang the agent.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait()? {
            let output = child.wait_with_output()?;
            ensure!(status.success(), "{program} failed: {}", String::from_utf8_lossy(&output.stderr).trim());
            return Ok(output.stdout);
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            bail!("{program} did not finish");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Runs JavaScript for Automation on macOS and returns what it prints.
fn jxa(script: &str) -> Result<String> {
    Ok(String::from_utf8_lossy(&run("osascript", &["-l", "JavaScript", "-e", script])?).trim().to_string())
}

const MAC_PRELUDE: &str = "ObjC.import('CoreGraphics'); ObjC.import('AppKit');\nfunction post(type, x, y, button) { const e = $.CGEventCreateMouseEvent(null, type, $.CGPointMake(x, y), button); $.CGEventPost($.kCGHIDEventTap, e); }\n";

fn capture(desktop: Desktop) -> Result<Vec<u8>> {
    let file = std::env::temp_dir().join(format!("cascade-shot-{}.png", std::process::id()));
    let path = file.to_string_lossy().to_string();
    match desktop {
        Desktop::Mac => {
            run("screencapture", &["-x", "-C", "-t", "png", &path])?;
        }
        Desktop::Wayland => {
            run("grim", &[&path])?;
        }
        Desktop::X11 => {
            if has("maim") {
                run("maim", &["--hidecursor", &path])?;
            } else if has("scrot") {
                run("scrot", &["--overwrite", &path])?;
            } else if has("import") {
                run("import", &["-window", "root", &path])?;
            } else {
                run("gnome-screenshot", &["-f", &path])?;
            }
        }
    }
    let bytes = std::fs::read(&file).context("the screenshot tool wrote nothing")?;
    let _ = std::fs::remove_file(&file);
    Ok(bytes)
}

/// The screen in the units input events use: pixels on X11 and Wayland, points on macOS (half the pixels on Retina).
fn screen(desktop: Desktop, image: (u32, u32)) -> (u32, u32) {
    if desktop == Desktop::Mac
        && let Ok(text) =
            jxa("ObjC.import('AppKit'); const f = $.NSScreen.mainScreen.frame; f.size.width + 'x' + f.size.height")
        && let Some((w, h)) = text.split_once('x')
        && let (Ok(w), Ok(h)) = (w.trim().parse::<f64>(), h.trim().parse::<f64>())
    {
        return (w as u32, h as u32);
    }
    image
}

fn cursor(desktop: Desktop) -> Option<(i32, i32)> {
    match desktop {
        Desktop::X11 => {
            let text = String::from_utf8(run("xdotool", &["getmouselocation", "--shell"]).ok()?).ok()?;
            let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().parse().ok());
            Some((get("X=")?, get("Y=")?))
        }
        // NSEvent counts from the bottom-left corner; the stop corner is the top-left, so flip y.
        Desktop::Mac => jxa("ObjC.import('AppKit'); const p = $.NSEvent.mouseLocation; const h = $.NSScreen.mainScreen.frame.size.height; Math.round(p.x) + ',' + Math.round(h - p.y)").ok()?.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))),
        Desktop::Wayland => None,
    }
}

/// The process owning the window under a point (X11 only), to keep the agent off Cascade's own window.
fn owner_at(x: i32, y: i32) -> Option<u32> {
    let text = String::from_utf8(
        run("xdotool", &["mousemove", &x.to_string(), &y.to_string(), "getmouselocation", "--shell"]).ok()?,
    )
    .ok()?;
    let window = text.lines().find_map(|l| l.strip_prefix("WINDOW="))?.trim().to_string();
    String::from_utf8(run("xdotool", &["getwindowpid", &window]).ok()?).ok()?.trim().parse().ok()
}

/// A key name from a combo (`ctrl+shift+t`) as X11/xkb names it, for xdotool and wtype.
pub(super) fn xkb_name(key: &str) -> Result<String> {
    let lower = key.trim().to_ascii_lowercase();
    Ok(match lower.as_str() {
        "ctrl" | "control" => "ctrl".into(),
        "alt" | "option" => "alt".into(),
        "shift" => "shift".into(),
        "win" | "super" | "cmd" | "command" | "meta" => "super".into(),
        "enter" | "return" => "Return".into(),
        "tab" => "Tab".into(),
        "esc" | "escape" => "Escape".into(),
        "space" => "space".into(),
        "backspace" => "BackSpace".into(),
        "delete" | "del" => "Delete".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" | "pgup" => "Prior".into(),
        "pagedown" | "pgdn" => "Next".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "insert" => "Insert".into(),
        f if f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => f.to_ascii_uppercase(),
        c if c.chars().count() == 1 => c.into(),
        other => bail!("unknown key {other}"),
    })
}

/// macOS: (key code or character, modifiers) for System Events.
fn mac_key(combo: &str) -> Result<String> {
    let parts: Vec<&str> = combo.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let (key, modifiers) = parts.split_last().ok_or_else(|| anyhow!("no key given"))?;
    let mut using = Vec::new();
    for m in modifiers {
        using.push(match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "control down",
            "alt" | "option" => "option down",
            "shift" => "shift down",
            "cmd" | "command" | "win" | "super" | "meta" => "command down",
            other => bail!("unknown modifier {other}"),
        });
    }
    let code = match key.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(36),
        "tab" => Some(48),
        "space" => Some(49),
        "backspace" | "delete" => Some(51),
        "esc" | "escape" => Some(53),
        "left" => Some(123),
        "right" => Some(124),
        "down" => Some(125),
        "up" => Some(126),
        "home" => Some(115),
        "end" => Some(119),
        "pageup" => Some(116),
        "pagedown" => Some(121),
        f if f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) => {
            Some([122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111][f[1..].parse::<usize>().unwrap_or(1) - 1])
        }
        _ => None,
    };
    let using = if using.is_empty() { String::new() } else { format!(" using {{{}}}", using.join(", ")) };
    Ok(match code {
        Some(code) => format!("tell application \"System Events\" to key code {code}{using}"),
        None if key.chars().count() == 1 => {
            format!("tell application \"System Events\" to keystroke {}{using}", applescript_string(key))
        }
        None => bail!("unknown key {key}"),
    })
}

fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn click(desktop: Desktop, x: i32, y: i32, right: bool, double: bool) -> Result<()> {
    match desktop {
        Desktop::X11 => {
            let (button, x, y) = (if right { "3" } else { "1" }, x.to_string(), y.to_string());
            let mut args = vec!["mousemove", "--sync", x.as_str(), y.as_str(), "click"];
            if double {
                args.extend(["--repeat", "2", "--delay", "80"]);
            }
            args.push(button);
            run("xdotool", &args)?;
        }
        Desktop::Wayland => {
            ensure!(has("ydotool"), "clicking on Wayland needs ydotool (wtype only types)");
            run("ydotool", &["mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()])?;
            let code = if right { "0xC1" } else { "0xC0" };
            run("ydotool", &["click", code])?;
            if double {
                run("ydotool", &["click", code])?;
            }
        }
        Desktop::Mac => {
            let (down, up, button) = if right { (3, 4, 1) } else { (1, 2, 0) };
            let times = if double { 2 } else { 1 };
            jxa(&format!(
                "{MAC_PRELUDE}for (let i = 0; i < {times}; i++) {{ post({down}, {x}, {y}, {button}); post({up}, {x}, {y}, {button}); }} ''"
            ))?;
        }
    }
    Ok(())
}

fn type_text(desktop: Desktop, text: &str) -> Result<()> {
    match desktop {
        Desktop::X11 => {
            run("xdotool", &["type", "--delay", "8", "--", text])?;
        }
        Desktop::Wayland => {
            if has("wtype") {
                run("wtype", &["--", text])?;
            } else {
                run("ydotool", &["type", "--", text])?;
            }
        }
        Desktop::Mac => {
            run(
                "osascript",
                &["-e", &format!("tell application \"System Events\" to keystroke {}", applescript_string(text))],
            )?;
        }
    }
    Ok(())
}

fn key(desktop: Desktop, combo: &str) -> Result<()> {
    match desktop {
        Desktop::X11 => {
            let keys: Vec<String> = combo.split('+').map(xkb_name).collect::<Result<_>>()?;
            run("xdotool", &["key", "--clearmodifiers", &keys.join("+")])?;
        }
        Desktop::Wayland => {
            ensure!(has("wtype"), "shortcuts on Wayland need wtype");
            let keys: Vec<String> = combo.split('+').map(xkb_name).collect::<Result<_>>()?;
            let (last, modifiers) = keys.split_last().ok_or_else(|| anyhow!("no key given"))?;
            let mut args: Vec<String> = Vec::new();
            for m in modifiers {
                args.extend(["-M".into(), m.clone()]);
            }
            args.extend(["-k".into(), last.clone()]);
            for m in modifiers.iter().rev() {
                args.extend(["-m".into(), m.clone()]);
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            run("wtype", &args)?;
        }
        Desktop::Mac => {
            run("osascript", &["-e", &mac_key(combo)?])?;
        }
    }
    Ok(())
}

fn scroll(desktop: Desktop, x: i32, y: i32, down: bool, amount: u32) -> Result<()> {
    match desktop {
        Desktop::X11 => {
            let (x, y, n) = (x.to_string(), y.to_string(), amount.max(1).to_string());
            run(
                "xdotool",
                &[
                    "mousemove",
                    "--sync",
                    &x,
                    &y,
                    "click",
                    "--repeat",
                    &n,
                    "--delay",
                    "30",
                    if down { "5" } else { "4" },
                ],
            )?;
        }
        Desktop::Wayland => {
            ensure!(has("ydotool"), "scrolling on Wayland needs ydotool");
            run("ydotool", &["mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()])?;
            let delta = amount.max(1) as i32 * if down { -1 } else { 1 };
            run("ydotool", &["mousemove", "--wheel", "-x", "0", "-y", &delta.to_string()])?;
        }
        Desktop::Mac => {
            let lines = amount.max(1) as i32 * if down { -3 } else { 3 };
            jxa(&format!(
                "{MAC_PRELUDE}post(5, {x}, {y}, 0); const e = $.CGEventCreateScrollWheelEvent(null, 1, 1, {lines}); $.CGEventPost($.kCGHIDEventTap, e); ''"
            ))?;
        }
    }
    Ok(())
}

fn drag(desktop: Desktop, from: (i32, i32), to: (i32, i32)) -> Result<()> {
    match desktop {
        Desktop::X11 => {
            let (ax, ay, bx, by) = (from.0.to_string(), from.1.to_string(), to.0.to_string(), to.1.to_string());
            run(
                "xdotool",
                &["mousemove", "--sync", &ax, &ay, "mousedown", "1", "mousemove", "--sync", &bx, &by, "mouseup", "1"],
            )?;
        }
        Desktop::Wayland => {
            ensure!(has("ydotool"), "dragging on Wayland needs ydotool");
            run("ydotool", &["mousemove", "--absolute", "-x", &from.0.to_string(), "-y", &from.1.to_string()])?;
            run("ydotool", &["click", "0x40"])?;
            run("ydotool", &["mousemove", "--absolute", "-x", &to.0.to_string(), "-y", &to.1.to_string()])?;
            run("ydotool", &["click", "0x80"])?;
        }
        Desktop::Mac => {
            let (ax, ay, bx, by) = (from.0, from.1, to.0, to.1);
            jxa(&format!(
                "{MAC_PRELUDE}post(1, {ax}, {ay}, 0); for (let i = 1; i <= 12; i++) {{ post(6, {ax} + ({bx} - {ax}) * i / 12, {ay} + ({by} - {ay}) * i / 12, 0); delay(0.015); }} post(2, {bx}, {by}, 0); ''"
            ))?;
        }
    }
    Ok(())
}

fn encode(png: &[u8]) -> Result<Shot> {
    let image = image::load_from_memory(png).context("could not read the screenshot")?.to_rgb8();
    let (w, h) = image.dimensions();
    let (tw, th) = scale(w, h);
    let image = if (tw, th) == (w, h) {
        image
    } else {
        image::imageops::resize(&image, tw, th, image::imageops::FilterType::Triangle)
    };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82).encode_image(&image)?;
    Ok(Shot { jpeg, width: tw, height: th, screen: (w, h) })
}

pub(super) fn perform(action: &Action, last: Option<(u32, u32)>, window: u64) -> Result<(String, Shot, u64)> {
    action.validate()?;
    let desktop = desktop().ok_or_else(|| anyhow!("{}", missing()))?;
    if matches!(action, Action::Windows) || matches!(action, Action::Target { window } if *window != 0) || window != 0 {
        bail!("background mode (one window behind your work) is only available on Windows; use the whole screen");
    }
    if let Some((cx, cy)) = cursor(desktop) {
        ensure!(
            !(cx <= 0 && cy <= 0),
            "stopped: the mouse is in the top-left corner, which is how the user halts computer use"
        );
    }
    let first = capture(desktop)?;
    let image = image::load_from_memory(&first).map(|i| (i.width(), i.height())).unwrap_or((1, 1));
    let (sw, sh) = screen(desktop, image);
    let (iw, ih) = last.unwrap_or_else(|| scale(image.0, image.1));
    let map = |x: i32, y: i32| -> Result<(i32, i32)> {
        ensure!(x >= 0 && y >= 0 && (x as u32) < iw && (y as u32) < ih, "{x}, {y} is outside the {iw}×{ih} screenshot");
        Ok(((x as i64 * sw as i64 / iw as i64) as i32, (y as i64 * sh as i64 / ih as i64) as i32))
    };
    let guard = |x: i32, y: i32| -> Result<()> {
        if desktop == Desktop::X11 && owner_at(x, y) == Some(std::process::id()) {
            bail!("that point is on Cascade's own window, which computer use cannot touch");
        }
        Ok(())
    };
    let done = match action {
        Action::Screenshot | Action::Target { .. } => return Ok(("looked at the screen".into(), encode(&first)?, 0)),
        Action::Windows => unreachable!("refused above"),
        Action::Click { x, y, right, double } => {
            let (px, py) = map(*x, *y)?;
            guard(px, py)?;
            click(desktop, px, py, *right, *double)?;
            action.describe()
        }
        Action::Type { text } => {
            type_text(desktop, text)?;
            format!("typed {} characters", text.chars().count())
        }
        Action::Key { keys } => {
            key(desktop, keys)?;
            action.describe()
        }
        Action::Scroll { x, y, down, amount } => {
            let (px, py) = map(*x, *y)?;
            guard(px, py)?;
            scroll(desktop, px, py, *down, *amount)?;
            action.describe()
        }
        Action::Drag { from, to } => {
            let a = map(from[0], from[1])?;
            let b = map(to[0], to[1])?;
            guard(a.0, a.1)?;
            guard(b.0, b.1)?;
            drag(desktop, a, b)?;
            action.describe()
        }
        Action::Wait { seconds } => {
            std::thread::sleep(Duration::from_secs(*seconds as u64));
            action.describe()
        }
    };
    if !action.read_only() {
        std::thread::sleep(Duration::from_millis(450));
    }
    Ok((done, encode(&capture(desktop)?)?, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_for_x11_and_mac() {
        assert_eq!(
            ["ctrl", "shift", "t"].iter().map(|k| xkb_name(k).unwrap()).collect::<Vec<_>>(),
            ["ctrl", "shift", "t"]
        );
        assert_eq!(xkb_name("enter").unwrap(), "Return");
        assert_eq!(xkb_name("pagedown").unwrap(), "Next");
        assert_eq!(xkb_name("f5").unwrap(), "F5");
        assert!(xkb_name("hyper").is_err());
        assert_eq!(
            mac_key("cmd+s").unwrap(),
            "tell application \"System Events\" to keystroke \"s\" using {command down}"
        );
        assert_eq!(mac_key("enter").unwrap(), "tell application \"System Events\" to key code 36");
        assert_eq!(
            mac_key("ctrl+shift+left").unwrap(),
            "tell application \"System Events\" to key code 123 using {control down, shift down}"
        );
        assert_eq!(applescript_string("say \"hi\""), "\"say \\\"hi\\\"\"");
    }

    #[test]
    fn screenshots_are_scaled_and_encoded() {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::new(2732, 1536))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let shot = encode(&png).unwrap();
        assert_eq!((shot.width, shot.height, shot.screen), (1366, 768, (2732, 1536)));
        assert!(shot.jpeg.starts_with(&[0xff, 0xd8]));
    }
}

/// Runs against a real X display: `DISPLAY=:99 cargo test -p cascade-cli --lib computer_unix -- --ignored`.
#[cfg(test)]
mod display {
    use super::*;

    #[test]
    #[ignore = "needs an X display with xdotool and a screenshot tool"]
    fn drives_an_x_display() {
        assert_eq!(desktop(), Some(Desktop::X11));
        let (_, shot, _) = perform(&Action::Screenshot, None, 0).unwrap();
        assert!(shot.width > 0 && shot.jpeg.len() > 100);
        let last = Some((shot.width, shot.height));
        let x = (shot.width / 3) as i32;
        let y = (shot.height / 4) as i32;
        perform(&Action::Click { x, y, right: false, double: false }, last, 0).unwrap();
        let (cx, cy) = cursor(Desktop::X11).unwrap();
        let expected = |v: i32, image: u32, screen: u32| (v as i64 * screen as i64 / image as i64) as i32;
        assert_eq!((cx, cy), (expected(x, shot.width, shot.screen.0), expected(y, shot.height, shot.screen.1)));
        perform(&Action::Key { keys: "ctrl+a".into() }, last, 0).unwrap();
        perform(&Action::Scroll { x, y, down: true, amount: 2 }, last, 0).unwrap();
        perform(&Action::Drag { from: [10, 10], to: [40, 40] }, last, 0).unwrap();
        // The stop corner halts everything.
        run("xdotool", &["mousemove", "--sync", "0", "0"]).unwrap();
        let stopped = perform(&Action::Screenshot, None, 0).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(stopped.contains("top-left"), "{stopped}");
    }
}
