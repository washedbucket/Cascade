//! Settings, as the web shell's modal draws it in the Studio look: the section menu on the left and the open
//! section on the right. General and Appearance → Rendering are drawn here; the other sections show their heading
//! and offer Browser mode, where they are complete.

use super::{ACCENT, HOVER, LINE, SIDE, State, TEXT, TEXT2, TEXT3, W, ics, restart, t};
use nrl::geometry::{Color, Edges};
use nrl::layout::{Align, Justify, Length};
use nrl::ui::{Div, Element, InputLook, div, input};

const NAV: u32 = 0x303030;
const CLOSE_GLYPH: &str = "M18 6 6 18M6 6l12 12";
const CHEVRON_GLYPH: &str = "m6 9 6 6 6-6";
/// Where the "Cascade" group starts in the menu.
const CASCADE_GROUP: &str = "capabilities";

/// The web Settings menu: section id, label, icon path (24-unit), and the line under its title.
const SECTIONS: &[(&str, &str, &str, &str)] = &[
    (
        "general",
        "General",
        "M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z",
        "Global preferences for Cascade.",
    ),
    (
        "account",
        "Profile",
        "M8 8a4 4 0 1 0 8 0a4 4 0 1 0 -8 0 M4 20c1.5-3.5 4.4-5 8-5s6.5 1.5 8 5",
        "How your profile appears in Cascade.",
    ),
    (
        "appearance",
        "Appearance",
        "M12 3a9 9 0 1 0 0 18c1.1 0 1.6-.8 1.6-1.6 0-.9-.7-1.2-.7-2.1 0-.9.8-1.6 1.7-1.6H17a4 4 0 0 0 4-4c0-4.9-4-8.7-9-8.7z M6.5 11a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M9.5 7a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M14 7.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0",
        "How Cascade looks on this device.",
    ),
    (
        "system",
        "System",
        "M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-12a2 2 0 0 1 2 -2z M9 9h6v6h-6z M9 2v2M15 2v2M9 20v2M15 20v2M2 9h2M2 15h2M20 9h2M20 15h2",
        "Monitor this computer's hardware and tune Cascade's inference engine.",
    ),
    ("chat", "Chat", "M4 5h16v11H9l-5 4z", "Defaults for every conversation."),
    (
        "sandbox",
        "Sandbox",
        "M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z",
        "Whether Python and terminal tool calls run inside an operating system sandbox on this computer.",
    ),
    (
        "api",
        "API",
        "M4 2h16a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2z M4 14h16a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2z M6 6h.01M6 18h.01",
        "Use Cascade from other apps through its OpenAI- and Anthropic-compatible server.",
    ),
    (
        "remote",
        "Remote & LAN",
        "M2 8.5a15 15 0 0 1 20 0M5 12a10 10 0 0 1 14 0M8.5 15.5a5 5 0 0 1 7 0 M11 19a1 1 0 1 0 2 0a1 1 0 1 0 -2 0",
        "Use Cascade and its API from your phone or another computer.",
    ),
    (
        "connections",
        "Connections",
        "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71 M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71",
        "Hosted models: OpenAI, Anthropic, Gemini, OpenRouter or any compatible endpoint.",
    ),
    (
        "accounts",
        "Accounts",
        "M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2 M5 7a4 4 0 1 0 8 0a4 4 0 1 0 -8 0 M23 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75",
        "The accounts Cascade signs in to for you.",
    ),
    ("agents", "Agents", "m4 17 6-6-6-6M12 19h8", "Connect coding agents like Claude Code and Codex to a local model."),
    (
        "voice",
        "Voice",
        "M12 3h0a3 3 0 0 1 3 3v5a3 3 0 0 1 -3 3h0a3 3 0 0 1 -3 -3v-5a3 3 0 0 1 3 -3z M5 11a7 7 0 0 0 14 0M12 18v3",
        "Dictation and reading answers aloud.",
    ),
    (
        "browser",
        "Browser",
        "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0 M2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z",
        "SE, Cascade's private search and browser.",
    ),
    (
        "shortcuts",
        "Shortcuts",
        "M4.5 6h15a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-15a2 2 0 0 1 -2 -2v-8a2 2 0 0 1 2 -2z M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10",
        "Keyboard shortcuts.",
    ),
    (
        "data",
        "Data",
        "M3 5a9 3 0 1 0 18 0a9 3 0 1 0 -18 0 M21 12c0 1.66-4 3-9 3s-9-1.34-9-3 M3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5",
        "Your chats, files and everything Cascade keeps on this computer.",
    ),
    ("library", "Library", "M4 4v16M8 4v16M12 5l4 15M17 4.5l3 15", "What the Library shows."),
    (
        "logs",
        "Logs",
        "M6 3h12a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2z M8 8h8M8 12h8M8 16h5",
        "What Cascade wrote to its log, for when something goes wrong.",
    ),
    (
        "about",
        "About",
        "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M12 11v5M12 8h.01",
        "Versions, hardware, help and license.",
    ),
    ("capabilities", "Capabilities", "M13 2 3 14h9l-1 8 10-12h-9z", "Turn Cascade's tools on and off."),
    (
        "models",
        "Local models",
        "M22 12H2M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11zM6 16h.01M10 16h.01",
        "Models on this computer, and downloads from Hugging Face.",
    ),
    (
        "memory",
        "Memory",
        "M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4",
        "What Cascade remembers between conversations.",
    ),
    (
        "instructions",
        "Instructions",
        "M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2zM22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z",
        "Instructions for Chat, Cowork and Code.",
    ),
    (
        "skills",
        "Skills & Plugins",
        "M15 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1 -1 1h-5a1 1 0 0 1 -1 -1v-5a1 1 0 0 1 1 -1z M10 21V8a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5a1 1 0 0 0-1-1H3",
        "Skills and plugins the assistant can use.",
    ),
    ("extensions", "Extensions", "M13 2 3 14h9l-1 8 10-12h-9z", "Connectors, MCP servers and mods."),
    (
        "automation",
        "Automation",
        "M5 3h4a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-4a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2z M7 11v4a2 2 0 0 0 2 2h4 M15 13h4a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-4a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2z",
        "Tasks and workflows that run on their own.",
    ),
    (
        "network",
        "Network",
        "M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0 M2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z",
        "Internet access, DNS and the sites Cascade may reach.",
    ),
    (
        "config",
        "Engine & config",
        "M21 8H3M21 16H3M8 4v8M16 12v8",
        "Model defaults, sampling, the agent and long context.",
    ),
    ("developer", "Developer", "m4 17 6-6-6-6M12 19h8", "CSS theme editing and diagnostics."),
];

/// The modal over the current screen; `open` is the section shown.
pub fn modal(s: &State, open: &'static str) -> Div<State> {
    let mut nav = div().column().gap(2.0).padding(edges(16.0, 12.0, 16.0, 12.0)).grow().key("set:nav").scroll();
    let search = div()
        .row()
        .align_items(Align::Center)
        .gap(8.0)
        .height(Length::Px(20.0))
        .padding(Edges::xy(10.0, 0.0))
        .radius(999.0)
        .background(Color::hex(SIDE))
        .border(1.0, Color::hex(NAV))
        .child(ics(super::icons::SEARCH, 14.0, TEXT3, 1.75))
        .child(t("Search settings…", 13.0, TEXT3, W::Book));
    nav = nav.child(search).child(group("Settings").margin(edges(18.0, 0.0, 0.0, 0.0)));
    for &(id, label, glyph, _) in SECTIONS {
        if id == CASCADE_GROUP {
            nav = nav.child(group("Cascade").margin(edges(14.0, 0.0, 0.0, 0.0)));
        }
        let on = id == open;
        let mut b = div()
            .key(&format!("set:{id}"))
            .row()
            .align_items(Align::Center)
            .gap(10.0)
            .height(Length::Px(34.0))
            .padding(Edges::xy(12.0, 0.0))
            .radius(10.0)
            .no_shrink()
            .hover_background(Color::hex(HOVER))
            .pointer()
            .child(ics(glyph, 16.0, TEXT, 1.75))
            .child(t(label, 13.5, TEXT, if on { W::Strong } else { W::Medium }))
            .on_click(move |s: &mut State| s.settings = Some(id));
        if on {
            b = b.background(Color::hex(NAV));
        }
        nav = nav.child(b);
    }
    // The menu's own background, square on the right where it meets the open section.
    let menu = div()
        .column()
        .width(Length::Px(260.0))
        .no_shrink()
        .radius(17.0)
        .background(Color::hex(NAV))
        .child(
            div()
                .absolute(edges(0.0, 0.0, 0.0, 240.0))
                .width(Length::Px(20.0))
                .height(Length::Fraction(1.0))
                .background(Color::hex(NAV)),
        )
        .child(nav);
    let (title, lede) = SECTIONS.iter().find(|x| x.0 == open).map(|x| (x.1, x.3)).unwrap_or(("Settings", ""));
    let head = div()
        .column()
        .no_shrink()
        .gap(4.0)
        .margin(edges(0.0, 0.0, 14.0, 0.0))
        .child(t(title, 21.0, TEXT, W::Title))
        .child(t(lede, 12.5, TEXT3, W::Book));
    let body = match open {
        "general" => general(s),
        "appearance" => appearance(s),
        _ => elsewhere(),
    };
    let (vw, vh) = nrl::ui::viewport();
    let win_w = if vw > 0.0 { (vw - 32.0).min(1080.0) } else { 1080.0 };
    let win_h = if vh > 0.0 { (vh - 32.0).min(852.0) } else { 852.0 };
    let narrow = win_w < 720.0;
    let main_w = if narrow { win_w - 2.0 } else { win_w - 262.0 };
    let close = div()
        .key("set:close")
        .absolute(edges(16.0, 0.0, 0.0, main_w - 18.0 - 30.0))
        .size(30.0, 30.0)
        .radius(6.0)
        .align_items(Align::Center)
        .justify(Justify::Center)
        .hover_background(Color::hex(HOVER))
        .pointer()
        .child(ics(CLOSE_GLYPH, 15.0, TEXT3, 1.65))
        .on_click(|s: &mut State| s.settings = None);
    let main = div()
        .column()
        .grow()
        .child(
            div()
                .column()
                .grow()
                .padding(edges(24.0, 45.0, 40.0, 40.0))
                .key(&format!("set:body:{open}"))
                .scroll()
                .child(head)
                .child(body),
        )
        .child(close);
    let window = div()
        .key("set:window")
        .row()
        .width(Length::Px(win_w))
        .height(Length::Px(win_h))
        .radius(18.0)
        .background(Color::hex(SIDE))
        .border(1.0, Color::hex(LINE))
        .padding(Edges::all(1.0))
        .on_click(|_: &mut State| {})
        .child(if narrow { div() } else { menu })
        .child(main);
    // The web overlay tints and blurs what is behind; Nrl has no backdrop blur yet, so the tint is darker instead.
    div()
        .key("set:overlay")
        .absolute(edges(0.0, 0.0, 0.0, 0.0))
        .width(Length::Fraction(1.0))
        .height(Length::Fraction(1.0))
        .background(Color::hex(0x0b0e14).with_alpha(0.42))
        .align_items(Align::Center)
        .justify(Justify::Center)
        .modal()
        .on_click(|s: &mut State| s.settings = None)
        .child(window)
}

fn edges(top: f32, right: f32, bottom: f32, left: f32) -> Edges {
    Edges { top, right, bottom, left }
}

fn group(name: &str) -> Div<State> {
    div().height(Length::Px(27.0)).justify(Justify::Center).no_shrink().child(t(name, 12.0, TEXT3, W::Book))
}

fn sec(name: &str) -> Div<State> {
    div().no_shrink().margin(edges(34.0, 0.0, 6.0, 0.0)).child(t(name, 15.0, TEXT3, W::Medium))
}

/// One settings row: title, optional line under it, and the control on the right.
fn row(title: &str, desc: &str, control: impl Into<Element<State>>) -> Div<State> {
    let mut text = div().column().gap(2.0).grow().child(t(title, 13.5, TEXT, W::Strong));
    if !desc.is_empty() {
        text = text.child(t(desc, 12.0, TEXT3, W::Book));
    }
    div()
        .row()
        .no_shrink()
        .align_items(Align::Center)
        .gap(24.0)
        .min_height(52.0)
        .padding(Edges::xy(0.0, 10.0))
        .child(text)
        .child(div().no_shrink().child(control.into()))
}

fn button(key: &str, text: &str) -> Div<State> {
    div()
        .key(key)
        .row()
        .align_items(Align::Center)
        .height(Length::Px(32.0))
        .padding(Edges::xy(16.0, 0.0))
        .radius(999.0)
        .background(Color::hex(HOVER))
        .border(1.0, Color::hex(HOVER))
        .pointer()
        .child(t(text, 13.0, TEXT2, W::Medium))
}

fn switch(key: &str, on: bool, flip: impl Fn(&mut State) + 'static) -> Div<State> {
    let knob = div().size(16.0, 16.0).radius(8.0).background(Color::hex(0x111111));
    let track = div()
        .key(key)
        .row()
        .align_items(Align::Center)
        .size(36.0, 20.0)
        .padding(Edges::xy(2.0, 0.0))
        .radius(10.0)
        .pointer()
        .on_click(flip);
    // The web's off track is #c9d1dd in Graphite too.
    if on {
        track.background(Color::hex(ACCENT)).justify(Justify::End).child(knob)
    } else {
        track
            .background(Color::hex(0x505050))
            .child(div().size(16.0, 16.0).radius(8.0).background(Color::hex(0xffffff)))
    }
}

fn select(key: &str, value: &str) -> Div<State> {
    div()
        .key(key)
        .row()
        .align_items(Align::Center)
        .gap(7.0)
        .height(Length::Px(30.0))
        .padding(edges(0.0, 9.0, 0.0, 12.0))
        .radius(999.0)
        .background(Color::hex(HOVER))
        .pointer()
        .child(t(value, 12.0, TEXT, W::Book))
        .child(ics(CHEVRON_GLYPH, 13.0, TEXT3, 1.65))
}

fn general(s: &State) -> Div<State> {
    let field = InputLook {
        background: Some(Color::hex(HOVER)),
        text: Color::hex(TEXT),
        placeholder: Color::hex(TEXT3),
        border: None,
        focus: None,
        radius: 16.0,
    };
    let token = div()
        .row()
        .gap(8.0)
        .child(
            input("set:hf", &s.hf_token, |s: &mut State, v| s.hf_token = v)
                .placeholder("hf_… (saved)")
                .look(field)
                .text_size(12.0)
                .width(Length::Px(200.0))
                .height(Length::Px(32.0)),
        )
        .child(button("set:hf-save", "Save"))
        .child(button("set:hf-clear", "Clear"));
    let n = s.notify;
    div()
        .column()
        .no_shrink()
        .child(row("Cascade version", "", div().child(t(env!("CARGO_PKG_VERSION"), 12.0, TEXT2, W::Book))))
        .child(row("Updates", "Cascade checks for new versions automatically. You can also check here at any time.", button("set:check", "Check now")))
        .child(row("Earlier versions", "Reinstall a version kept on this computer, or one from the release history.", button("set:versions", "Versions")))
        .child(sec("Account"))
        .child(row("Hugging Face token", "Used to download gated and private models.", token))
        .child(sec("Language"))
        .child(row("Response language", "The language Cascade answers in.", select("set:lang", if s.language.is_empty() { "Auto" } else { &s.language })))
        .child(row("Spell check", "Underline misspelled words as you type.", switch("set:spell", s.spell, |s: &mut State| s.spell = !s.spell)))
        .child(sec("Startup"))
        .child(row("Keep running in the tray", "Closing the window keeps Cascade running in the system tray so scheduled tasks and long jobs continue. Quit from the tray icon.", switch("set:tray", s.tray, |s: &mut State| s.save_startup(!s.tray, s.awake))))
        .child(row("Keep computer awake", "Stops the computer from sleeping while Cascade is answering or making a 3D model.", switch("set:awake", s.awake, |s: &mut State| s.save_startup(s.tray, !s.awake))))
        .child(sec("Notifications"))
        .child(row("Notifications", "Master switch. Turning it off also turns off every notification below.", switch("set:n0", n[0], |s: &mut State| s.notify[0] = !s.notify[0])))
        .child(row("Notification sound", "Plays a short tone when something finishes.", switch("set:n1", n[1], |s: &mut State| s.notify[1] = !s.notify[1])))
        .child(row("Response notifications", "Notifies you when a response finishes.", switch("set:n2", n[2], |s: &mut State| s.notify[2] = !s.notify[2])))
        .child(row("Code notifications", "Notifies you when Cascade changes workspace files.", switch("set:n3", n[3], |s: &mut State| s.notify[3] = !s.notify[3])))
        .child(row("Code permission requests", "Alerts you when an action needs your approval.", switch("set:n4", n[4], |s: &mut State| s.notify[4] = !s.notify[4])))
        .child(sec("Data"))
        .child(row("Export conversations", "Copies every conversation to the clipboard as JSON.", button("set:export", "Copy JSON")))
        .child(row("Delete all conversations", "Permanently removes every conversation. This can't be undone.", button("set:delete", "Delete all")))
}

fn appearance(s: &State) -> Div<State> {
    let seg = |value: &'static str, text: &str| {
        let on = s.render == value;
        let b = div()
            .key(&format!("render:{value}"))
            .row()
            .align_items(Align::Center)
            .height(Length::Px(28.0))
            .padding(Edges::xy(12.0, 0.0))
            .radius(999.0)
            .pointer()
            .child(t(text, 12.5, if on { TEXT } else { TEXT2 }, W::Semi))
            .on_click(move |s: &mut State| s.set_render(value));
        if on { b.background(Color::hex(SIDE)) } else { b }
    };
    let control = div()
        .row()
        .gap(2.0)
        .padding(Edges::all(2.0))
        .radius(999.0)
        .background(Color::hex(HOVER))
        .child(seg("browser", "Web"))
        .child(seg("native", "Nrl · Beta"));
    let mut col = div().column().no_shrink().child(row("Rendering", "Web draws the window with HTML and CSS. Nrl (Beta) draws it with Cascade's own renderer, with no web view: lighter and faster, but screens not moved to Nrl yet open in Web mode. Takes effect the next time Cascade starts.", control));
    if let Some(note) = &s.note {
        col = col.child(
            div()
                .row()
                .align_items(Align::Center)
                .gap(12.0)
                .margin(edges(8.0, 0.0, 0.0, 0.0))
                .child(t(note.clone(), 12.5, TEXT2, W::Book))
                .child(button("set:restart", "Restart now").on_click(|_: &mut State| restart())),
        );
    }
    col
}

fn elsewhere() -> Div<State> {
    div()
        .column()
        .gap(14.0)
        .child(t(
            "This section has not moved to native rendering yet. It is complete in Web mode.",
            12.5,
            TEXT3,
            W::Book,
        ))
        .child(div().row().child(button("set:to-browser", "Restart in Web mode").on_click(|s: &mut State| {
            s.set_render("browser");
            restart();
        })))
}
