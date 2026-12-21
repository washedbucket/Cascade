//! `cascade-native`: the Cascade desktop interface drawn with Nrl instead of the web view, chosen with
//! Settings → Appearance → Rendering. It matches the web shell's Studio look in the Dark theme: the sidebar, the
//! home screen with the composer, chats and Settings. Screens not moved yet say so and offer to restart in Browser
//! mode. Replies come from the same harness the desktop app uses, in-process, on a worker thread; the window never
//! waits on them.

#[cfg(feature = "harness")]
mod agents;
#[cfg(feature = "harness")]
mod code;
#[cfg(feature = "harness")]
mod explore;
#[cfg(feature = "harness")]
mod extra;
#[cfg(feature = "harness")]
mod gitpage;
#[cfg(feature = "harness")]
mod hub;
pub mod icons;
#[cfg(feature = "harness")]
mod maps;
#[cfg(feature = "harness")]
mod more;
#[cfg(feature = "harness")]
mod notes;
mod pages;
mod settings;
#[cfg(feature = "harness")]
mod tools;
#[cfg(target_arch = "wasm32")]
mod web;
#[allow(dead_code)]
mod web_host;
#[cfg(feature = "harness")]
pub use agents::{agent_calls, agent_forget, agent_sessions};
#[cfg(feature = "harness")]
pub use gitpage::{clone_repo, init_repo, repo_dir};

#[cfg(feature = "harness")]
use cascade_cli::session::{self, Message, Session};
use nrl::font::Font;
use nrl::geometry::{Color, Edges};
use nrl::layout::{Align, Justify, Length};
use nrl::path::Path as Shape;
use nrl::ui::{Div, Element, InputLook, div, icon, image, input, label};
use nrl::widgets::deferred;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
#[cfg(feature = "harness")]
use std::sync::mpsc::{Receiver, channel};
#[cfg(not(feature = "harness"))]
use web_host::{Message, Session, session};

const SYSTEM: &str = "You are Cascade, a helpful assistant.";

/// The Dark theme in the Studio look, as the web shell computes it (`--bg-base`, `--composer`, `--text`…).
/// The dark theme, the values of `nrl::theme::DARK`.
const BG: u32 = 0x141414;
const SIDE: u32 = 0x1d1d1d;
const HOVER: u32 = 0x272727;
const ACTIVE: u32 = 0x1f1f1f;
const LINE: u32 = 0x414141;
const COMPOSER: u32 = 0x1d1d1d;
const TEXT: u32 = 0xf0f0f0;
const TEXT2: u32 = 0xbcbcbc;
const TEXT3: u32 = 0x7a7a7a;
const ACCENT: u32 = 0xf4f4f4;
const ON_ACCENT: u32 = 0x111111;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Chat,
    Settings,
    /// A screen still drawn only by the web view: its sidebar label.
    Elsewhere(&'static str),
}

struct Job {
    model: String,
    history: Vec<Message>,
    prompt: String,
    install: bool,
}

#[cfg(feature = "harness")]
enum Reply {
    Text(String),
    Model(String),
}

#[cfg(feature = "harness")]
static PERCENT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(IDLE);
#[cfg(feature = "harness")]
const IDLE: u64 = u64::MAX;

pub struct State {
    page: Page,
    messages: Vec<Message>,
    draft: String,
    busy: bool,
    temporary: bool,
    model: String,
    error: Option<String>,
    jobs: Sender<Job>,
    workspace: PathBuf,
    sessions: Vec<(String, String)>,
    current: Option<Session>,
    render: String,
    note: Option<String>,
    /// Tokens per day (`YYYY-MM-DD`, UTC) for the activity map, and its tab: daily, weekly or cumulative.
    tokens: std::collections::BTreeMap<String, u64>,
    map_tab: &'static str,
    search_on: bool,
    effort: usize,
    /// The Settings section open over the screen, if any.
    settings: Option<&'static str>,
    tray: bool,
    awake: bool,
    language: String,
    hf_token: String,
    /// Kept by the web view in its own storage; here for this run only.
    spell: bool,
    notify: [bool; 5],
    sidebar: Option<bool>,
    past: Vec<Page>,
    future: Vec<Page>,
    rustclad: Option<rustclad_ui::State>,
    #[cfg(feature = "harness")]
    git: gitpage::Panel,
    #[cfg(feature = "harness")]
    agents: agents::Panel,
    #[cfg(feature = "harness")]
    code: code::Panel,
    #[cfg(feature = "harness")]
    hub: hub::Panel,
    #[cfg(feature = "harness")]
    notes: notes::Panel,
    #[cfg(feature = "harness")]
    more: more::Panel,
    #[cfg(feature = "harness")]
    tools: tools::Panel,
    #[cfg(feature = "harness")]
    explore: explore::Panel,
    #[cfg(feature = "harness")]
    extra: extra::Panel,
    create_open: bool,
    more_open: bool,
    #[cfg(feature = "harness")]
    maps: maps::Panel,
}

impl State {
    fn go(&mut self, page: Page) {
        if page == Page::Elsewhere("Rustclad") && self.rustclad.is_none() {
            match rustclad_ui::State::open(None) {
                Ok(open) => self.rustclad = Some(open),
                Err(e) => self.error = Some(e),
            }
        }
        #[cfg(feature = "harness")]
        match page {
            Page::Elsewhere("Git") => self.git.refresh(&self.workspace),
            Page::Elsewhere("Scade") => self.agents.refresh(),
            Page::Elsewhere("Code") => self.code.refresh(&self.workspace),
            Page::Elsewhere("Library" | "Models" | "Model hub") => self.hub.refresh(&self.workspace),
            Page::Elsewhere("Notes") => self.notes.refresh(&self.workspace),
            Page::Elsewhere("Search" | "Routines" | "More" | "Train" | "Lookout") => {
                self.more.note.clear();
                self.more.refresh(&self.workspace);
            }
            Page::Elsewhere("Ideas" | "Safety" | "Firewall") => self.tools.refresh(&self.workspace),
            Page::Elsewhere("Academic" | "Patents") => explore::clear(self),
            Page::Elsewhere(
                "Discover" | "Notebooks" | "Mods" | "Helpers" | "Code graph" | "Finance" | "Health" | "Flows"
                | "Model Arena" | "Export" | "Extensions" | "Portfolio" | "API" | "Images" | "Audio" | "Data Recipes"
                | "Cascade Studio" | "3D" | "Cascade Search" | "Browser" | "Web" | "Terminal",
            ) => extra::refresh(self),
            Page::Elsewhere("Sandboxes" | "MiniS") => extra::load_sandboxes(self),
            Page::Elsewhere("Maps") => self.maps.refresh(&self.workspace),
            Page::Elsewhere("Artifacts") => self.notes.refresh_artifacts(&self.workspace),
            _ => {}
        }
        if compact() {
            self.sidebar = Some(false);
        }
        if self.page != page {
            let from = std::mem::replace(&mut self.page, page);
            self.past.push(from);
            self.future.clear();
        }
    }

    fn back(&mut self) {
        if let Some(page) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.page, page));
        }
    }

    fn forward(&mut self) {
        if let Some(page) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.page, page));
        }
    }

    fn shows_sidebar(&self) -> bool {
        self.sidebar.unwrap_or(!compact())
    }

    fn send(&mut self) {
        let prompt = self.draft.trim().to_string();
        if prompt.is_empty() || self.busy {
            return;
        }
        self.draft.clear();
        self.error = None;
        let history = self.messages.clone();
        self.messages.push(Message::new("user", prompt.clone()));
        self.page = Page::Chat;
        #[cfg(feature = "harness")]
        {
            self.busy = self.jobs.send(Job { model: self.model.clone(), history, prompt, install: false }).is_ok();
        }
        #[cfg(not(feature = "harness"))]
        {
            let _ = (history, &self.jobs, prompt);
            self.messages.push(Message::new("assistant", "This preview has no model behind it."));
        }
    }

    #[cfg(feature = "harness")]
    fn install(&mut self) {
        if self.busy {
            return;
        }
        self.error = None;
        if let Err(e) = allow(&self.workspace, &["huggingface.co", "hf.co"]) {
            self.error = Some(e);
            return;
        }
        PERCENT.store(0, std::sync::atomic::Ordering::Relaxed);
        self.busy = self
            .jobs
            .send(Job { model: String::new(), history: Vec::new(), prompt: String::new(), install: true })
            .is_ok();
    }

    #[cfg(feature = "harness")]
    fn allow_cloud(&mut self) {
        self.error = allow(&self.workspace, &["kilo.ai", "pollinations.ai"]).err();
    }

    fn toggle_temporary(&mut self) {
        let was = self.temporary;
        self.new_chat();
        self.temporary = !was;
        self.error = None;
    }

    /// A temporary chat is deleted when it is left.
    fn leave_temporary(&mut self) {
        if let Some(session) = self.current.as_ref().filter(|s| s.temporary) {
            let _ = session::delete(&self.workspace, &session.id);
            self.sessions = recents(&self.workspace);
        }
    }

    fn new_chat(&mut self) {
        self.leave_temporary();
        self.temporary = false;
        self.messages.clear();
        self.current = None;
        self.error = None;
        self.page = Page::Home;
    }

    fn open(&mut self, id: &str) {
        self.leave_temporary();
        self.temporary = false;
        match session::load(&self.workspace, id) {
            Ok(s) => {
                self.messages =
                    s.messages.iter().filter(|m| m.role == "user" || m.role == "assistant").cloned().collect();
                self.current = Some(s);
                self.page = Page::Chat;
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    /// Keeps the chat with the other sessions, so it shows in both renderers.
    fn keep(&mut self) {
        let session = self.current.get_or_insert_with(|| {
            let title: String = self
                .messages
                .first()
                .map(|m| m.content.chars().take(60).collect())
                .unwrap_or_else(|| "New chat".into());
            let mut made = session::new(title, Some(self.model.clone()).filter(|m| !m.is_empty()), "chat");
            made.temporary = self.temporary;
            made
        });
        session.messages = self.messages.clone();
        session.updated_at = web_host::now();
        match session::save(&self.workspace, session) {
            Ok(()) => self.sessions = recents(&self.workspace),
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    #[cfg(not(feature = "harness"))]
    fn save_startup(&mut self, tray: bool, awake: bool) {
        (self.tray, self.awake) = (tray, awake);
    }

    #[cfg(not(feature = "harness"))]
    fn set_render(&mut self, render: &str) {
        self.render = render.into();
        web_host::render_changed(render == "browser");
        self.note = Some(if render == "native" {
            "Nrl rendering is on.".into()
        } else {
            "Web rendering starts when Cascade reloads.".into()
        });
    }

    #[cfg(feature = "harness")]
    fn save_startup(&mut self, tray: bool, awake: bool) {
        let saved = cascade_cli::config::load(&self.workspace).and_then(|mut c| {
            c.close_to_tray = tray;
            c.keep_awake = awake;
            cascade_cli::config::apply_update(&self.workspace, c, false)
        });
        match saved {
            Ok(c) => (self.tray, self.awake) = (c.close_to_tray, c.keep_awake),
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    #[cfg(feature = "harness")]
    fn set_render(&mut self, render: &str) {
        let saved = cascade_cli::config::load(&self.workspace).and_then(|mut c| {
            c.theme.render = render.into();
            cascade_cli::config::apply_update(&self.workspace, c, false)
        });
        match saved {
            Ok(c) => {
                self.render = c.theme.render;
                self.note = Some(if self.render == "native" {
                    "Nrl rendering is on.".into()
                } else {
                    "Web rendering starts when Cascade restarts.".into()
                });
            }
            Err(e) => self.note = Some(format!("{e:#}")),
        }
    }
}

/// Starts Cascade again (in whichever renderer the settings now name) and ends this copy.
fn restart() {
    if let Ok(exe) = std::env::current_exe()
        && std::process::Command::new(exe).spawn().is_ok()
    {
        std::process::exit(0);
    }
}

fn recents(workspace: &std::path::Path) -> Vec<(String, String)> {
    session::list(workspace).map(|l| l.into_iter().take(40).map(|s| (s.id, s.title)).collect()).unwrap_or_default()
}

thread_local! {
    /// The Cascade mark the web shell shows by the greeting (`icons/cascade.png`).
    static LOGO: Rc<nrl::pixmap::Pixmap> = Rc::new(nrl::pixmap::Pixmap::decode_png(include_bytes!("../../icons/cascade.png")).unwrap_or_else(|| nrl::pixmap::Pixmap::new(1, 1)));
    static SHAPES: RefCell<HashMap<&'static str, Rc<Shape>>> = RefCell::new(HashMap::new());
}

/// An icon from [`icons`], parsed once, at the web's usual 1.75 stroke.
fn ic(d: &'static str, size: f32, color: u32) -> Element<State> {
    ics(d, size, color, 1.75)
}

fn ics(d: &'static str, size: f32, color: u32, stroke: f32) -> Element<State> {
    let shape = SHAPES.with(|s| s.borrow_mut().entry(d).or_insert_with(|| Rc::new(nrl::svg::parse(d))).clone());
    let mut e = icon(shape, size, Color::hex(color));
    if let Element::Icon(i) = &mut e {
        i.stroke = stroke;
    }
    e
}

/// Toolbar glyphs the web shell draws inline rather than from its icon set.
const SIDEBAR_GLYPH: &str = "M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3v-10a3 3 0 0 1 3 -3z M9 4v16";
const BACK_GLYPH: &str = "M15 6l-6 6 6 6";
const FORWARD_GLYPH: &str = "M9 6l6 6-6 6";
const CHAT_GLYPH: &str = "M4 18.5V7a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H8z";
const CODE_GLYPH: &str = "M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14";
const GHOST_GLYPH: &str = "M12 3a7 7 0 0 0-7 7v10l2.3-1.6L9.7 20 12 18.4 14.3 20l2.4-1.6L19 20V10a7 7 0 0 0-7-7z M9.5 10.5h.01 M14.5 10.5h.01";
const RUN_GLYPH: &str = "M4 6a2 2 0 0 1 2 -2h12a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2z M15 4v16";
const GLOBE_GLYPH: &str =
    "M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0 M3.6 9h16.8 M3.6 15h16.8 M11.5 3a17 17 0 0 0 0 18 M12.5 3a17 17 0 0 1 0 18";
const TERMINAL_GLYPH: &str = "M5 7l5 5-5 5M12 18h7";
const SEND_GLYPH: &str = "M12 16.5V7.5M8.5 11 12 7.5 15.5 11";

/// The web shell's faces in the Studio look: Cascade Sans at the weights it uses, tracked tighter for headings. Static
/// instances of the variable web fonts, with their pair kerning kept.
#[derive(Clone, Copy)]
enum W {
    Regular,
    Book,
    Medium,
    Semi,
    Strong,
    Bold,
    /// Cascade Sans 600 at -.02em, for page greetings and titles.
    Heading,
    /// Cascade Sans 600 at -.01em, for section titles.
    Title,
}

fn face(w: W) -> &'static Font {
    static FACES: OnceLock<Vec<Font>> = OnceLock::new();
    let faces = FACES.get_or_init(|| {
        let files: [&[u8]; 7] = [
            include_bytes!("../fonts/cascade-sans-400.ttf"),
            include_bytes!("../fonts/cascade-sans-450.ttf"),
            include_bytes!("../fonts/cascade-sans-500.ttf"),
            include_bytes!("../fonts/cascade-sans-550.ttf"),
            include_bytes!("../fonts/cascade-sans-600.ttf"),
            include_bytes!("../fonts/cascade-sans-650.ttf"),
            include_bytes!("../fonts/cascade-sans-600.ttf"),
        ];
        let mut faces: Vec<Font> = files.iter().map(|f| Font::parse(f.to_vec()).expect("a bundled font")).collect();
        let heading = faces[6].clone();
        faces[6] = heading.tracked(-0.02);
        faces.push(heading.tracked(-0.01));
        faces
    });
    &faces[w as usize]
}

/// Text in one of the web faces (Cascade Sans 400/450/500/550/650, or a heading face).
fn tn(content: impl Into<String>, size: f32, color: u32, w: W) -> Element<State> {
    let mut e = t(content, size, color, w);
    if let Element::Text(text) = &mut e {
        text.nowrap = true;
    }
    e
}

fn t(content: impl Into<String>, size: f32, color: u32, w: W) -> Element<State> {
    let mut e = label(content, size, Color::hex(color));
    if let Element::Text(text) = &mut e {
        text.font = Some(face(w).clone());
    }
    e
}

fn edges(top: f32, right: f32, bottom: f32, left: f32) -> Edges {
    Edges { top, right, bottom, left }
}

fn item(key: &str, glyph: &'static str, text: &str, active: bool) -> Div<State> {
    let mut row = div()
        .key(key)
        .row()
        .align_items(Align::Center)
        .gap(10.0)
        .padding(Edges::xy(10.0, 0.0))
        .height(Length::Px(34.0))
        .radius(10.0)
        .hover_background(Color::hex(HOVER))
        .pointer()
        .child(ic(glyph, 17.0, TEXT))
        .child(tn(text, 14.5, TEXT, W::Medium));
    if active {
        row = row.background(Color::hex(ACTIVE));
    }
    row
}

/// The web interface's sidebar: the same entries, names and order (`studio.js`, `apps.js`). Each is its label, the
/// page it opens and its icon.
type Entry = (&'static str, &'static str, &'static str);

const NAV: &[Entry] = &[
    ("Search", "Search", icons::SEARCH),
    ("Model hub", "Model hub", icons::APPS),
    ("Library", "Library", icons::BOOKS),
];

const CREATE: &[Entry] = &[
    ("Images", "Images", icons::PHOTO),
    ("Audio", "Audio", icons::PLAYER_PLAY),
    ("Cascade Studio", "Cascade Studio", icons::PENCIL),
    ("3D", "3D", icons::CUBE),
];

const APPS: &[Entry] = &[
    ("Cascade IDE", "Code", icons::CODE),
    #[cfg(feature = "harness")]
    ("Git", "Git", icons::ROUTE),
    ("MiniS", "MiniS", icons::STACK2),
    #[cfg(feature = "harness")]
    ("Scade", "Scade", icons::HEARTBEAT),
];

const MORE: &[Entry] = &[
    ("Train", "Train", icons::FLASK),
    ("Data Recipes", "Data Recipes", icons::DATA),
    ("Export", "Export", icons::EXPORT),
    ("Model Arena", "Model Arena", icons::ARENA),
    ("API", "API", icons::LINK),
    ("Notebooks", "Notebooks", icons::BOOKS),
    ("Discover", "Discover", icons::COMPASS),
    ("Finance", "Finance", icons::CHART_LINE),
    ("Portfolio", "Portfolio", icons::LAYOUT_GRID),
    ("Health", "Health", icons::HEART),
    ("Academic", "Academic", icons::SCHOOL),
    ("Patents", "Patents", icons::CERTIFICATE),
    ("Cascade Search", "Cascade Search", icons::SEARCH),
    ("Browser", "Browser", icons::BROWSER),
    ("Extensions", "Extensions", icons::SHAPE),
    ("Flows", "Flows", icons::ROUTE),
    ("Firewall", "Firewall", icons::SHIELD),
    ("Safety", "Safety", icons::CLOCK),
    ("Sandboxes", "Sandboxes", icons::CPU),
    ("Helpers", "Helpers", icons::USER_CIRCLE),
    ("Ideas", "Ideas", icons::SPARKLES),
    ("Code graph", "Code graph", icons::GRID),
    ("Scrapbox", "Notes", icons::NOTEBOOK),
    ("Mods", "Mods", icons::STACK2),
    ("Artifacts", "Artifacts", icons::LAYOUT_COLLAGE),
    ("Maps", "Maps", icons::MAP),
    ("Routines", "Routines", icons::REPEAT),
    ("Lookout", "Lookout", icons::BELL),
    ("Memory", "More", icons::LIST),
    ("Rustclad", "Rustclad", icons::DATA),
];

fn compact() -> bool {
    let width = nrl::ui::viewport().0;
    width > 0.0 && width < 760.0
}

fn sidebar(s: &State) -> Div<State> {
    let tool = |key: &str, glyph: &'static str| {
        div()
            .key(key)
            .size(30.0, 30.0)
            .radius(8.0)
            .align_items(Align::Center)
            .justify(Justify::Center)
            .hover_background(Color::hex(HOVER))
            .pointer()
            .child(ics(glyph, 16.0, TEXT2, 1.6))
    };
    let mode = |key: &str, glyph: &'static str, on: bool| {
        let b = div()
            .key(key)
            .size(32.0, 26.0)
            .radius(8.0)
            .align_items(Align::Center)
            .justify(Justify::Center)
            .pointer()
            .child(ics(glyph, 15.0, if on { TEXT } else { TEXT2 }, 1.6));
        if on { b.background(Color::hex(SIDE)) } else { b }
    };
    let switch = div()
        .row()
        .gap(2.0)
        .padding(Edges::all(2.0))
        .radius(10.0)
        .background(Color::hex(HOVER))
        .child(
            mode("sb:chat", CHAT_GLYPH, s.page != Page::Elsewhere("Code")).on_click(|s: &mut State| s.go(Page::Home)),
        )
        .child(
            mode("sb:code", CODE_GLYPH, s.page == Page::Elsewhere("Code"))
                .on_click(|s: &mut State| s.go(Page::Elsewhere("Code"))),
        );
    let brand = div()
        .row()
        .align_items(Align::Center)
        .gap(2.0)
        .height(Length::Px(60.0))
        .padding(edges(0.0, 9.0, 0.0, 8.0 + nrl::widgets::TRAFFIC_LIGHTS))
        .child(tool("sb:side", SIDEBAR_GLYPH).on_click(|s: &mut State| s.sidebar = Some(!s.shows_sidebar())))
        .child(tool("sb:back", BACK_GLYPH).on_click(State::back))
        .child(tool("sb:fwd", FORWARD_GLYPH).on_click(State::forward))
        .child(div().grow())
        .child(switch);
    let mut nav = div()
        .column()
        .gap(1.0)
        .padding(edges(2.0, 9.0, 0.0, 8.0))
        .child(item("nav:new", icons::EDIT, "New chat", false).height(Length::Px(40.0)).on_click(State::new_chat));
    let entry = |&(label, page, glyph): &Entry| -> Element<State> {
        item(&format!("nav:{label}"), glyph, label, s.page == Page::Elsewhere(page))
            .on_click(move |s: &mut State| s.go(Page::Elsewhere(page)))
            .into()
    };
    let group = |label: &'static str, glyph: &'static str, open: bool, toggle: fn(&mut State)| {
        item(&format!("nav:{label}"), glyph, label, false).on_click(toggle).child(div().grow()).child(ic(
            if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT },
            16.0,
            TEXT3,
        ))
    };
    nav = nav.children(NAV.iter().map(entry));
    nav = nav.child(group("Create", icons::WAND, s.create_open, |s| s.create_open = !s.create_open));
    if s.create_open {
        nav = nav.children(CREATE.iter().map(entry));
    }
    nav = nav.children(APPS.iter().map(entry));
    nav = nav.child(group("More", icons::DOTS, s.more_open, |s| s.more_open = !s.more_open));
    if s.more_open {
        nav = nav.children(MORE.iter().map(entry));
    }
    let mut recent = div().column().gap(1.0).padding(edges(24.0, 9.0, 8.0, 8.0)).grow().key("sb:recents").scroll();
    if s.sessions.is_empty() {
        recent = recent.child(
            div().height(Length::Px(24.0)).justify(Justify::Center).padding(Edges::xy(4.0, 0.0)).child(t(
                "No conversations yet",
                13.0,
                TEXT3,
                W::Book,
            )),
        );
    } else {
        recent = recent.child(
            div().height(Length::Px(28.0)).justify(Justify::Center).padding(edges(0.0, 6.0, 0.0, 4.0)).child(t(
                "Recents",
                13.0,
                TEXT3,
                W::Medium,
            )),
        );
        for (id, title) in &s.sessions {
            let active = s.current.as_ref().is_some_and(|c| &c.id == id) && s.page == Page::Chat;
            let id = id.clone();
            let mut row = div()
                .key(&format!("chat:{id}"))
                .row()
                .align_items(Align::Center)
                .height(Length::Px(32.0))
                .padding(edges(0.0, 8.0, 0.0, 4.0))
                .radius(10.0)
                .clip()
                .hover_background(Color::hex(HOVER))
                .pointer()
                .child(t(title.clone(), 14.0, TEXT, W::Medium))
                .on_click(move |s: &mut State| s.open(&id));
            if active {
                row = row.background(Color::hex(ACTIVE));
            }
            recent = recent.child(row);
        }
    }
    let me = div()
        .row()
        .align_items(Align::Center)
        .gap(4.0)
        .padding(edges(0.0, 11.0, 12.0, 10.0))
        .child(
            div()
                .key("sb:me")
                .row()
                .align_items(Align::Center)
                .gap(10.0)
                .grow()
                .height(Length::Px(38.0))
                .padding(Edges::xy(4.0, 0.0))
                .radius(12.0)
                .hover_background(Color::hex(HOVER))
                .pointer()
                .child(
                    div()
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .background(Color::hex(HOVER))
                        .align_items(Align::Center)
                        .justify(Justify::Center)
                        .child(ic(icons::USER_CIRCLE, 20.0, TEXT)),
                )
                .child(div().column().grow().child(t("You", 14.0, TEXT, W::Bold)).child(t(
                    if s.model.is_empty() { "Offline" } else { "Online" },
                    12.0,
                    TEXT3,
                    W::Book,
                ))),
        )
        .child(
            div()
                .key("sb:settings")
                .size(32.0, 32.0)
                .radius(10.0)
                .align_items(Align::Center)
                .justify(Justify::Center)
                .hover_background(Color::hex(HOVER))
                .pointer()
                .child(ic(icons::SETTINGS2, 17.0, TEXT3))
                .on_click(|s: &mut State| s.settings = Some("general")),
        );
    div()
        .column()
        .width(Length::Px(272.0))
        .no_shrink()
        .background(Color::hex(SIDE))
        .child(brand)
        .child(nav)
        .child(recent)
        .child(me)
}

fn topbar(s: &State) -> Div<State> {
    let name = if s.model.is_empty() {
        "Select model".to_string()
    } else {
        s.model.rsplit(':').next().unwrap_or(&s.model).to_string()
    };
    let name = if compact() && name.chars().count() > 20 {
        format!("{}…", name.chars().take(19).collect::<String>())
    } else {
        name
    };
    let button = |key: &str, glyph: &'static str, stroke: f32| {
        div()
            .key(key)
            .size(32.0, 32.0)
            .radius(8.0)
            .align_items(Align::Center)
            .justify(Justify::Center)
            .hover_background(Color::hex(HOVER))
            .pointer()
            .child(ics(glyph, 15.0, TEXT2, stroke))
    };
    let bar = div()
        .row()
        .align_items(Align::Center)
        .gap(2.0)
        .height(Length::Px(56.0))
        .padding(edges(0.0, 8.0, 0.0, if s.shows_sidebar() { 18.0 } else { 18.0 + nrl::widgets::TRAFFIC_LIGHTS }))
        .child(if s.shows_sidebar() {
            div()
        } else {
            button("top:side", SIDEBAR_GLYPH, 1.6).on_click(|s: &mut State| s.sidebar = Some(true))
        })
        .child(
            div()
                .key("top:model")
                .on_click(|s: &mut State| s.go(Page::Elsewhere("Models")))
                .row()
                .align_items(Align::Center)
                .gap(6.0)
                .height(Length::Px(34.0))
                .padding(Edges::xy(10.0, 0.0))
                .radius(10.0)
                .hover_background(Color::hex(HOVER))
                .pointer()
                .child(tn(name, 15.0, TEXT, W::Semi))
                .child(ic(icons::CHEVRON_DOWN, 16.0, TEXT3)),
        )
        .child(nrl::widgets::window_drag("top:drag", 56.0));
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return bar;
    }
    bar.child(button("top:tmp", GHOST_GLYPH, 1.65).on_click(|s: &mut State| s.toggle_temporary()))
        .child(button("top:apps", icons::APPS, 1.75).on_click(|s: &mut State| s.go(Page::Elsewhere("Artifacts"))))
        .child(button("top:run", RUN_GLYPH, 1.75).on_click(|s: &mut State| s.go(Page::Elsewhere("Code"))))
        .child(button("top:web", GLOBE_GLYPH, 1.75).on_click(|s: &mut State| s.go(Page::Elsewhere("Web"))))
        .child(button("top:term", TERMINAL_GLYPH, 1.6).on_click(|s: &mut State| s.go(Page::Elsewhere("Terminal"))))
        .child(nrl::widgets::window_controls(Color::hex(TEXT2), Color::hex(HOVER)))
}

fn composer(s: &State) -> Div<State> {
    let pill = |key: &str, glyph: &'static str, text: &str| {
        div()
            .key(key)
            .row()
            .align_items(Align::Center)
            .gap(6.0)
            .height(Length::Px(30.0))
            .padding(Edges::xy(8.0, 0.0))
            .radius(8.0)
            .hover_background(Color::hex(HOVER))
            .pointer()
            .child(ic(glyph, 15.0, TEXT2))
            .child(tn(text, 13.0, TEXT2, W::Medium))
    };
    let square = |key: &str, glyph: &'static str| {
        div()
            .key(key)
            .size(30.0, 30.0)
            .radius(8.0)
            .align_items(Align::Center)
            .justify(Justify::Center)
            .hover_background(Color::hex(HOVER))
            .pointer()
            .child(ic(glyph, 15.0, TEXT2))
    };
    let bare = InputLook {
        background: None,
        text: Color::hex(TEXT),
        placeholder: Color::hex(TEXT3),
        border: None,
        focus: None,
        radius: 0.0,
    };
    let field = input("draft", &s.draft, |s: &mut State, v| s.draft = v)
        .placeholder("Ask anything")
        .look(bare)
        .text_size(15.0)
        .grow()
        .on_submit(|s: &mut State, v| {
            s.draft = v;
            s.send();
        });
    // The web button sits at 55% opacity until there is something to send.
    let ready = !s.draft.trim().is_empty() && !s.busy;
    let send = div()
        .key("send")
        .size(32.0, 32.0)
        .radius(16.0)
        .background(Color::hex(ACCENT).with_alpha(if ready { 1.0 } else { 0.55 }))
        .align_items(Align::Center)
        .justify(Justify::Center)
        .pointer()
        .child(ics(SEND_GLYPH, 18.0, ON_ACCENT, 1.65))
        .on_click(State::send);
    let tools = div()
        .row()
        .align_items(Align::Center)
        .gap(1.0)
        .child(square("attach", icons::PAPERCLIP))
        .child(div().size(1.0, 16.0).margin(Edges::xy(6.0, 0.0)).background(Color::hex(LINE)))
        .child(
            pill("c:search", icons::WORLD, "Search")
                .on_click(|s: &mut State| s.search_on = !s.search_on)
                .background(Color::hex(if s.search_on { 0x2e2e2e } else { COMPOSER })),
        )
        .child(pill("c:mode", icons::MESSAGE, "Chat").child(ic(icons::CHEVRON_DOWN, 14.0, TEXT3)))
        .child(square("c:style", icons::PENCIL))
        .child(div().grow())
        .child(
            pill("c:effort", icons::GAUGE, ["Low", "Medium", "High"][s.effort % 3])
                .on_click(|s: &mut State| s.effort = (s.effort + 1) % 3),
        )
        .child(div().width(Length::Px(10.0)))
        .child(send);
    let box_ = div()
        .column()
        .width(Length::Fraction(1.0))
        .max_width(600.0)
        .height(Length::Px(100.0))
        .padding(edges(12.0, 11.0, 11.0, 17.0))
        .radius(20.0)
        .background(Color::hex(COMPOSER))
        .border(1.0, Color::hex(LINE));
    box_.child(div().height(Length::Px(40.0)).child(field)).child(div().grow()).child(tools)
}

/// The web shell's greeting for the hour.
fn greeting() -> &'static str {
    match web_host::local_hour() {
        0..=4 | 22.. => "Late night ideas?",
        5..=11 => "Good morning. What's first?",
        12..=17 => "What are we making today?",
        _ => "Evening thoughts?",
    }
}

fn home(s: &State) -> Div<State> {
    let (logo, title) = if compact() { (34.0, 22.0) } else { (46.0, 30.0) };
    let mark = image(LOGO.with(Rc::clone), logo, logo);
    let mut col = div()
        .column()
        .align_items(Align::Center)
        .grow()
        .justify(Justify::Center)
        .padding(edges(0.0, 20.0, 106.0, 20.0))
        .child(
            div().row().align_items(Align::Center).gap(14.0).margin(edges(0.0, 0.0, 30.0, 0.0)).child(mark).child(t(
                greeting(),
                title,
                ACCENT,
                W::Heading,
            )),
        );
    col = col.child(composer(s)).child(activity(s));
    #[cfg(feature = "harness")]
    if cfg!(any(target_os = "android", target_os = "ios")) && !s.model.starts_with("local:") {
        let label = match PERCENT.load(std::sync::atomic::Ordering::Relaxed) {
            IDLE => "Download a model from huggingface.co (0.8 GB)".into(),
            percent => format!("Downloading model {percent}%"),
        };
        col = col.child(
            div()
                .key("model:get")
                .row()
                .align_items(Align::Center)
                .height(Length::Px(40.0))
                .margin(edges(16.0, 0.0, 0.0, 0.0))
                .padding(Edges::xy(18.0, 0.0))
                .radius(10.0)
                .border(1.0, Color::hex(LINE))
                .background(Color::hex(COMPOSER))
                .pointer()
                .child(t(label, 14.0, TEXT, W::Book))
                .on_click(|s: &mut State| s.install()),
        );
    }
    #[cfg(feature = "harness")]
    if cfg!(any(target_os = "android", target_os = "ios"))
        && s.model.starts_with("provider:")
        && cascade_cli::network::load(&s.workspace).is_ok_and(|p| p.mode == cascade_cli::network::Mode::Deny)
    {
        col = col.child(
            div()
                .key("cloud:allow")
                .row()
                .align_items(Align::Center)
                .height(Length::Px(40.0))
                .margin(edges(10.0, 0.0, 0.0, 0.0))
                .padding(Edges::xy(18.0, 0.0))
                .radius(10.0)
                .border(1.0, Color::hex(LINE))
                .background(Color::hex(COMPOSER))
                .pointer()
                .child(t("Allow free cloud models (kilo.ai)", 14.0, TEXT, W::Book))
                .on_click(|s: &mut State| s.allow_cloud()),
        );
    }
    if let Some(e) = &s.error {
        col = col.child(div().margin(edges(14.0, 0.0, 0.0, 0.0)).child(t(e.clone(), 13.0, 0xf35d43, W::Regular)));
    }
    col
}

fn short(n: u64) -> String {
    let f = |v: f64, unit: &str| format!("{}{unit}", format!("{v:.1}").trim_end_matches(".0"));
    match n {
        1_000_000_000.. => f(n as f64 / 1e9, "B"),
        1_000_000.. => f(n as f64 / 1e6, "M"),
        1_000.. => f(n as f64 / 1e3, "K"),
        _ => n.to_string(),
    }
}

/// Level 0 to 4; the square root keeps a few heavy days from washing out the rest, as on the web map.
fn level(v: u64, max: u64) -> usize {
    if v == 0 || max == 0 {
        return 0;
    }
    (1 + ((v as f64 / max as f64).sqrt() * 3.999) as usize).min(4)
}

const SQUARE: [u32; 5] = [0x3a3a3a, 0x666666, 0x949494, 0xc4c4c4, ACCENT];

/// The token activity map under the composer: weeks ending with this one, Sunday first, in UTC like the log.
fn activity(s: &State) -> Div<State> {
    use chrono::{Datelike, Duration};
    let docked = if s.shows_sidebar() && !compact() { 260.0 } else { 0.0 };
    let width = nrl::ui::viewport().0;
    let weeks: i64 = if width > 0.0 { (((width - docked - 76.0) / 15.0) as i64).clamp(8, 37) } else { 37 };
    let today = web_host::now().date_naive();
    let start = today - Duration::days(today.weekday().num_days_from_sunday() as i64 + (weeks - 1) * 7);
    let days: Vec<(chrono::NaiveDate, Option<u64>)> = (0..weeks * 7)
        .map(|i| {
            let d = start + Duration::days(i);
            (d, (d <= today).then(|| s.tokens.get(&d.format("%Y-%m-%d").to_string()).copied().unwrap_or(0)))
        })
        .collect();
    let mut grid = div().row().gap(3.0);
    let total: u64 = days.iter().filter_map(|d| d.1).sum();
    if s.map_tab == "weekly" {
        let sums: Vec<u64> = days.chunks(7).map(|w| w.iter().filter_map(|d| d.1).sum()).collect();
        let max = sums.iter().copied().max().unwrap_or(0);
        for v in sums {
            grid = grid.child(
                div().size(12.0, 7.0 * 12.0 + 6.0 * 3.0).radius(3.5).background(Color::hex(SQUARE[level(v, max)])),
            );
        }
    } else {
        let mut run = 0;
        let values: Vec<Option<u64>> = days
            .iter()
            .map(|d| {
                d.1.map(|v| {
                    run += v;
                    if s.map_tab == "cumulative" { run } else { v }
                })
            })
            .collect();
        let max = values.iter().flatten().copied().max().unwrap_or(0);
        for week in values.chunks(7) {
            let mut col = div().column().gap(3.0);
            for v in week {
                let sq = div().size(12.0, 12.0).radius(3.5);
                col = col.child(match v {
                    Some(v) => sq.background(Color::hex(SQUARE[level(*v, max)])),
                    None => sq,
                });
            }
            grid = grid.child(col);
        }
    }
    let mut months = div().height(Length::Px(14.0)).margin(edges(6.0, 0.0, 0.0, 0.0));
    let mut last = None;
    for w in 0..weeks as usize {
        let m = days[w * 7].0.month();
        if w > 0 && last != Some(m) {
            months = months.child(div().absolute(edges(0.0, 0.0, 0.0, w as f32 * 15.0)).child(t(
                days[w * 7].0.format("%b").to_string(),
                11.0,
                TEXT3,
                W::Book,
            )));
        }
        last = Some(m);
    }
    let tab = |id: &'static str, name: &str| {
        let on = s.map_tab == id;
        let mut b = div()
            .key(&format!("hm:{id}"))
            .row()
            .align_items(Align::Center)
            .height(Length::Px(26.0))
            .padding(Edges::xy(12.0, 0.0))
            .radius(8.0)
            .hover_background(Color::hex(HOVER))
            .pointer()
            .child(tn(name, 12.5, if on { TEXT } else { TEXT3 }, W::Book))
            .on_click(move |s: &mut State| s.map_tab = id);
        if on {
            b = b.background(Color::hex(HOVER));
        }
        b
    };
    let sum = if total > 0 { format!("{} tokens in {weeks} weeks", short(total)) } else { "No tokens used yet".into() };
    let head = div()
        .row()
        .align_items(Align::Center)
        .gap(4.0)
        .margin(edges(0.0, 0.0, 12.0, 0.0))
        .child(tab("daily", "Daily"))
        .child(tab("weekly", "Weekly"))
        .child(tab("cumulative", "Cumulative"))
        .child(div().grow())
        .child(tn(sum, 12.0, TEXT3, W::Book));
    div()
        .column()
        .width(Length::Fraction(1.0))
        .max_width(600.0)
        .margin(edges(27.0, 0.0, 0.0, 0.0))
        .padding(edges(17.0, 19.0, 13.0, 19.0))
        .radius(20.0)
        .border(1.0, Color::hex(LINE))
        .background(Color::hex(COMPOSER))
        .child(head)
        .child(grid)
        .child(months)
}

fn chat(s: &State) -> Div<State> {
    let mut list = div()
        .column()
        .gap(22.0)
        .align_items(Align::Center)
        .padding(edges(20.0, 24.0, 20.0, 24.0))
        .grow()
        .key("chat:list")
        .scroll();
    for (i, m) in s.messages.iter().enumerate() {
        let (mine, content) = (m.role == "user", m.content.clone());
        list = list.child(deferred(&format!("chat:msg:{i}"), 64.0, move || {
            let row = div().row().width(Length::Fraction(1.0)).max_width(760.0);
            if mine {
                row.justify(Justify::End)
                    .child(
                        div()
                            .max_width(560.0)
                            .padding(Edges::xy(16.0, 10.0))
                            .radius(18.0)
                            .background(Color::hex(ACTIVE))
                            .child(t(content, 15.0, TEXT, W::Regular)),
                    )
                    .into()
            } else {
                row.child(t(content, 16.0, TEXT, W::Regular)).into()
            }
        }));
    }
    if s.busy {
        list = list.child(div().row().width(Length::Fraction(1.0)).max_width(760.0).child(t(
            "Thinking…",
            14.0,
            TEXT3,
            W::Regular,
        )));
    }
    if let Some(e) = &s.error {
        list = list.child(div().row().width(Length::Fraction(1.0)).max_width(760.0).child(t(
            e.clone(),
            13.0,
            0xf35d43,
            W::Regular,
        )));
    }
    div()
        .column()
        .grow()
        .child(list)
        .child(div().column().align_items(Align::Center).padding(edges(0.0, 24.0, 20.0, 24.0)).child(composer(s)))
}

fn page_head(title: &str, lede: &str) -> Div<State> {
    div().column().gap(6.0).margin(edges(0.0, 0.0, 18.0, 0.0)).child(t(title, 34.0, ACCENT, W::Heading)).child(t(
        lede,
        14.0,
        TEXT3,
        W::Regular,
    ))
}

fn button(key: &str, text: &str, primary: bool) -> Div<State> {
    let d = div()
        .key(key)
        .row()
        .align_items(Align::Center)
        .height(Length::Px(32.0))
        .padding(Edges::xy(14.0, 0.0))
        .radius(10.0)
        .pointer();
    if primary {
        d.background(Color::hex(ACCENT)).hover_background(Color::hex(0xe2e2e2)).child(tn(
            text,
            13.5,
            ON_ACCENT,
            W::Semi,
        ))
    } else {
        d.background(Color::hex(ACTIVE)).hover_background(Color::hex(0x272727)).child(tn(text, 13.5, TEXT, W::Semi))
    }
}

fn elsewhere(name: &str) -> Div<State> {
    let body = div()
        .column()
        .gap(14.0)
        .width(Length::Fraction(1.0))
        .max_width(980.0)
        .child(page_head(name, "This screen has not moved to Nrl rendering yet. It is there in Web mode."))
        .child(div().row().child(button("to-browser", "Restart in Web mode", true).on_click(|s: &mut State| {
            s.set_render("browser");
            restart();
        })));
    div().column().align_items(Align::Center).grow().padding(edges(36.0, 40.0, 60.0, 40.0)).child(body)
}

pub fn view(s: &State) -> Element<State> {
    let main = match s.page {
        Page::Home => home(s),
        Page::Chat => chat(s),
        Page::Settings => home(s),
        Page::Elsewhere("Rustclad") if s.rustclad.is_some() => div()
            .column()
            .grow()
            .child(rustclad_ui::embed(s.rustclad.as_ref().expect("checked above"), |s: &mut State| {
                s.rustclad.as_mut().expect("the page is only drawn while open")
            })),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Git") => gitpage::view(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Scade") => agents::view(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Code") => code::view(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Model hub") => hub::discover(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Library" | "Models") => hub::library(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Notes") => notes::view(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Search") => more::search_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Lookout") => more::lookout_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Discover") => extra::discover_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Browser" | "Web") => extra::browser_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Terminal") => extra::terminal_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Cascade Search") => extra::search_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("3D") => extra::meshes_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Cascade Studio") => extra::studio_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Data Recipes") => extra::recipes_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Audio") => extra::audio_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Images") => extra::images_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Portfolio") => extra::portfolio_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("API") => extra::api_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Extensions") => extra::extensions_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Flows") => extra::flows_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Model Arena") => extra::arena_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Export") => extra::export_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Finance") => extra::finance_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Health") => extra::health_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Sandboxes" | "MiniS") => extra::sandboxes_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Notebooks") => extra::notebooks_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Mods") => extra::mods_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Helpers") => extra::helpers_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Code graph") => extra::graph_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Academic") => explore::academic_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Patents") => explore::patents_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Ideas") => tools::ideas_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Safety") => tools::safety_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Firewall") => tools::firewall_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Routines") => more::routines_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("More") => more::memory_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Train") => more::train_page(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Maps") => maps::view(s),
        #[cfg(feature = "harness")]
        Page::Elsewhere("Artifacts") => notes::shelf(s),
        Page::Elsewhere(name) => pages::view(name).unwrap_or_else(|| elsewhere(name)),
    };
    let mut root = div().fill().row().background(Color::hex(BG));
    if s.shows_sidebar() && !compact() {
        root = root.child(sidebar(s));
    }
    root = root.child(div().column().grow().child(topbar(s).no_shrink()).child(main));
    if s.shows_sidebar() && compact() {
        root = root.child(
            div()
                .key("sb:scrim")
                .absolute(edges(0.0, 0.0, 0.0, 0.0))
                .width(Length::Fraction(1.0))
                .height(Length::Fraction(1.0))
                .row()
                .background(Color::hex(0x000000).with_alpha(0.5))
                .modal()
                .on_click(|s: &mut State| s.sidebar = Some(false))
                .child(sidebar(s).key("sb:panel").on_click(|_: &mut State| {})),
        );
    }
    if let Some(open) = s.settings {
        root = root.child(settings::modal(s, open));
    }
    root.into()
}

#[cfg(feature = "harness")]
fn allow(workspace: &std::path::Path, hosts: &[&str]) -> Result<(), String> {
    use cascade_cli::network::{self, Mode};
    let policy = network::load(workspace).map_err(|e| format!("{e:#}"))?;
    if !matches!(policy.mode, Mode::Deny | Mode::Allowlist) {
        return Ok(());
    }
    let mut domains = if policy.mode == Mode::Allowlist { policy.domains } else { Vec::new() };
    for host in hosts {
        if !domains.iter().any(|d| d == host) {
            domains.push(host.to_string());
        }
    }
    network::update(workspace, Mode::Allowlist, domains).map(|_| ()).map_err(|e| format!("{e:#}"))
}

#[cfg(feature = "harness")]
const MODEL: (&str, &str) = ("bartowski/Llama-3.2-1B-Instruct-GGUF", "Llama-3.2-1B-Instruct-Q4_K_M.gguf");

#[cfg(feature = "harness")]
async fn fetch(workspace: &std::path::Path) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    let url = cascade_cli::model::hub::download_url(MODEL.0, MODEL.1).map_err(|e| format!("{e:#}"))?;
    let progress: cascade_cli::model::Progress = std::sync::Arc::new(|done: u64, total: Option<u64>| {
        if let Some(total) = total.filter(|t| *t > 0) {
            PERCENT.store(done.saturating_mul(100) / total, Ordering::Relaxed);
        }
    });
    let watch = cascade_cli::model::Watch { progress: Some(progress), cancel: None };
    cascade_cli::model::install_watched(workspace, url.as_str(), Some(MODEL.1), None, &watch)
        .await
        .map_err(|e| format!("{e:#}"))?;
    cascade_cli::model::adapter::default_reference(workspace).map_err(|e| format!("{e:#}"))
}

/// Runs jobs one at a time on a runtime of its own and sends back each reply (or error).
#[cfg(feature = "harness")]
fn worker(workspace: PathBuf, jobs: Receiver<Job>, replies: Sender<Result<Reply, String>>) {
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => return drop(replies.send(Err(e.to_string()))),
    };
    for job in jobs {
        let answer = if job.install {
            runtime.block_on(fetch(&workspace)).map(Reply::Model)
        } else {
            runtime
                .block_on(cascade_cli::model::adapter::complete_chat(
                    &workspace,
                    &job.model,
                    SYSTEM,
                    job.history,
                    &job.prompt,
                ))
                .map(Reply::Text)
                .map_err(|e| format!("{e:#}"))
        };
        if replies.send(answer).is_err() {
            return;
        }
    }
}

/// The workspace the desktop app uses.
#[cfg(feature = "harness")]
pub fn workspace() -> PathBuf {
    let path = std::env::var_os("CASCADE_WORKSPACE").map(PathBuf::from).unwrap_or_else(cascade_cli::config::root);
    cascade_cli::config::canonical_workspace(&path).unwrap_or(path)
}

/// True when the settings (or `CASCADE_RENDER=native|browser`) ask for native rendering.
#[cfg(feature = "harness")]
pub fn requested() -> bool {
    match std::env::var("CASCADE_RENDER").as_deref() {
        Ok("native") => true,
        Ok("browser") => false,
        _ => cascade_cli::config::load(&workspace()).is_ok_and(|c| c.theme.render == "native"),
    }
}

#[cfg(not(feature = "harness"))]
pub fn preview_state() -> State {
    let (jobs, _rx) = std::sync::mpsc::channel();
    let today = web_host::now().date_naive();
    let mut tokens = std::collections::BTreeMap::new();
    for i in 0..260i64 {
        let day = today - chrono::Duration::days(i);
        let v = ((i * 7919) % 23) as u64;
        if v > 6 {
            tokens.insert(day.format("%Y-%m-%d").to_string(), v * 1800 + (i as u64 % 5) * 400);
        }
    }
    let sessions = vec![
        ("a".to_string(), "Draft the release notes".to_string()),
        ("b".to_string(), "Why does the build fail?".to_string()),
        ("c".to_string(), "Plan the week".to_string()),
    ];
    State {
        page: Page::Home,
        messages: Vec::new(),
        draft: String::new(),
        busy: false,
        temporary: false,
        model: "preview".into(),
        error: None,
        jobs,
        workspace: PathBuf::new(),
        sessions,
        current: None,
        render: "native".into(),
        note: None,
        tokens,
        map_tab: "daily",
        search_on: false,
        effort: 1,
        settings: None,
        tray: true,
        awake: false,
        language: String::new(),
        hf_token: String::new(),
        spell: true,
        notify: [true; 5],
        sidebar: None,
        past: Vec::new(),
        future: Vec::new(),
        rustclad: None,
        create_open: false,
        more_open: false,
    }
}

#[cfg(feature = "harness")]
fn state(workspace: PathBuf, jobs: Sender<Job>) -> State {
    let (model, error) = match cascade_cli::model::adapter::default_reference(&workspace) {
        Ok(m) => (m, None),
        Err(_) => (String::new(), None),
    };
    let config = cascade_cli::config::load(&workspace).ok();
    let render = config.as_ref().map(|c| c.theme.render.clone()).unwrap_or_else(|| "native".into());
    let (tray, awake, language) =
        config.map(|c| (c.close_to_tray, c.keep_awake, c.language)).unwrap_or((true, false, String::new()));
    let tokens = cascade_cli::stats::summary(&workspace, Some(371)).map(|s| s.tokens).unwrap_or_default();
    let _ = session::purge_temporary(&workspace);
    State {
        page: Page::Home,
        messages: Vec::new(),
        draft: String::new(),
        busy: false,
        temporary: false,
        model,
        error,
        jobs,
        sessions: recents(&workspace),
        current: None,
        workspace,
        render,
        note: None,
        tokens,
        map_tab: "daily",
        search_on: false,
        effort: 1,
        settings: None,
        tray,
        awake,
        language,
        hf_token: String::new(),
        spell: true,
        notify: [true; 5],
        sidebar: None,
        past: Vec::new(),
        future: Vec::new(),
        rustclad: None,
        git: Default::default(),
        agents: Default::default(),
        code: Default::default(),
        hub: Default::default(),
        notes: Default::default(),
        create_open: false,
        more_open: false,
        #[cfg(feature = "harness")]
        tools: Default::default(),
        #[cfg(feature = "harness")]
        explore: Default::default(),
        #[cfg(feature = "harness")]
        extra: Default::default(),
        more: Default::default(),
        maps: Default::default(),
    }
}

#[cfg(all(target_os = "android", feature = "harness"))]
nrl::android_main!(android_start);

#[cfg(all(target_os = "android", feature = "harness"))]
fn android_start() {
    let data = nrl::platform::android::data_path();
    for key in ["HOME", "CASCADE_HOME", "CASCADE_WORKSPACE"] {
        unsafe { std::env::set_var(key, &data) };
    }
    if let Err(e) = run() {
        eprintln!("cascade-native: {e}");
    }
}

/// Draws one frame of `page` to PNG bytes, for previews and checks without a window.
#[cfg(feature = "harness")]
pub fn snapshot(page: Page, width: u32, height: u32, scale: f32) -> Result<Vec<u8>, String> {
    let font = face(W::Regular).clone();
    let (jobs, _rx) = channel();
    let mut s = state(workspace(), jobs);
    s.page = page;
    if page == Page::Settings {
        s.settings = Some("general");
    }
    if page == Page::Chat && s.messages.is_empty() {
        s.messages = vec![
            Message::new("user", "What can you do?"),
            Message::new(
                "assistant",
                "I can chat, write and run code, search the web, and work with your files and models.",
            ),
        ];
    }
    Ok(nrl::platform::snapshot(width, height, scale, font, &s, view, Color::hex(BG)))
}

/// Opens the native window and runs until it is closed.
///
/// Window frame:
///
/// On Windows the native window is frameless: `run` asks Nrl for `WindowOp::Frameless`, `window_controls` draws minimize, maximize/restore and close at the right of the top bar, and dragging the empty part of the bar moves the window. It mirrors `frame.js` of the web frontend; change them together. Other systems keep their own frame.
///
/// The window buttons and drag area come from `nrl::widgets`, shared with Rustclad. On macOS the system draws the traffic lights and the bar leaves `TRAFFIC_LIGHTS` free.
///
/// On Android the library is the whole app: `android_main!` points `HOME`, `CASCADE_HOME` and `CASCADE_WORKSPACE` at the app's private folder and calls `run`. On phones with no local model the home page offers to download one (Llama 3.2 1B, about 0.8 GB), shows the percentage, and then chats on the device. `scripts/android-native.sh` packages it.
///
/// Phones have no network settings page yet, so the home page asks: the model button allows `huggingface.co` and `hf.co`, the cloud button allows `kilo.ai` and `pollinations.ai`. Both only widen a `Deny` or `Allowlist` policy.
///
/// The Git and Scade pages (`gitpage.rs`, `agents.rs`) need the harness feature. `State::go` refreshes their data when they are opened.
///
/// Phone layout:
///
/// On Android and iOS the sidebar lists only the pages that work on the device (Model hub, Library, Code, Artifacts,
/// Rustclad, Git, Scade, Notes) and the top bar has only the sidebar button and the model name. The chat worker uses
/// the model chosen at the moment a message is sent, so picking one in Library takes effect on the next message.
///
/// The activity heatmap shows as many weeks as the content width holds (8 to 37), so it follows window resizing.
#[cfg(feature = "harness")]
pub fn run() -> Result<(), String> {
    let font = face(W::Regular).clone();
    let workspace = workspace();
    let (jobs, job_rx) = channel();
    let (reply_tx, replies) = channel();
    let s = state(workspace.clone(), jobs);
    std::thread::spawn(move || worker(workspace, job_rx, reply_tx));
    let mut seen = 0;
    let update = move |s: &mut State| match replies.try_recv() {
        Ok(Ok(Reply::Model(found))) => {
            PERCENT.store(IDLE, std::sync::atomic::Ordering::Relaxed);
            s.model = found;
            s.busy = false;
            true
        }
        Ok(Ok(Reply::Text(reply))) => {
            s.messages.push(Message::new("assistant", reply));
            s.busy = false;
            s.keep();
            true
        }
        Ok(Err(e)) => {
            PERCENT.store(IDLE, std::sync::atomic::Ordering::Relaxed);
            s.error = Some(e);
            s.busy = false;
            true
        }
        Err(_) => {
            if gitpage::poll(s) | hub::poll(s) | more::poll(s) | maps::poll(s) | explore::poll(s) | extra::poll(s) {
                return true;
            }
            #[cfg(target_os = "android")]
            if nrl::platform::android::imported() {
                s.code.note = "Imported into Files".into();
                s.code.refresh(&s.workspace);
                s.go(Page::Elsewhere("Code"));
                return true;
            }
            let now = PERCENT.load(std::sync::atomic::Ordering::Relaxed);
            std::mem::replace(&mut seen, now) != now
        }
    };
    let options = nrl::platform::WindowOptions {
        title: "Cascade".into(),
        width: 1400,
        height: 880,
        background: Color::hex(BG),
        transparent: false,
    };
    nrl::platform::request(nrl::platform::WindowOp::Frameless);
    nrl::platform::run_with(options, font, s, view, Some(update))
}
