//! The terminal interface of `cascade`: a chat screen drawn with ratatui, with keys for sending, scrolling and
//! approving tool calls. Your messages in barred blocks, answers and tool calls indented
//! under them (see `transcript`), a box to type in whose bar shows the agent (build or plan), a sidebar on wide
//! terminals, and Ctrl-P for commands.
//! Answers stream in as they are written; Esc or Ctrl-C interrupts a turn, and sending while one runs interrupts it
//! and sends the new message instead. The box edits like a shell line (arrows, Home/End, Ctrl-A/E/U/K/W), takes
//! several lines (Shift+Enter, Alt+Enter or Ctrl-J), recalls earlier messages with Up/Down (kept across runs in
//! `.cascade/cli-history.jsonl`) and completes `@paths` and `/commands` with Tab. PageUp/PageDown scroll back.
//! The mouse picks rows and commands and the wheel scrolls; hold Shift to select text in most terminals.

mod jobs;
mod palette;
mod theme;
mod thought;
mod transcript;

use crate::session::Message;
use anyhow::Result;
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
        MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, Padding, Paragraph, Wrap},
};
use std::cell::RefCell;
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Home,
    Models,
    Chats,
    Chat,
    Modes,
    Settings,
    Providers,
    Tools,
    Help,
    Extensions,
    ModeInstructions,
}

/// What a click on a drawn area does.
#[derive(Clone, Copy)]
enum Hit {
    /// A row of the list or dialog on screen: pick it, as Enter would.
    Row(usize),
    Suggestion(usize),
    Agent,
    Thoughts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    None,
    Command,
    Settings,
}

const HOME_ITEMS: [&str; 8] =
    ["Continue", "New chat", "Choose model", "Choose mode", "Connect API", "Settings", "Skills & plugins", "Help"];
const MODES: [&str; 8] = ["chat", "code", "cowork", "design", "research", "debug", "review", "ultra"];
const TOOLS: [&str; 7] = [
    "filesystem.read",
    "filesystem.write",
    "terminal.test",
    "terminal.exec",
    "git.diff",
    "web.research",
    "vision.inspect",
];
/// The examples shown, one at a time, in the empty box.
const PLACEHOLDERS: [&str; 3] =
    ["Fix a TODO in the codebase", "What is the tech stack of this project?", "Fix broken tests"];
const SETTINGS_ITEMS: usize = 7;
const MODELS_PER_PAGE: usize = 5;
const AUTOCOMPACT_MESSAGES: usize = 40;
const COMPACT_KEEP: usize = 20;
/// Terminals at least this wide get the chat's side panel.
const SIDEBAR_MIN_WIDTH: u16 = 100;
const SIDEBAR_WIDTH: u16 = 34;
/// The rows of the chat settings dialog that can be changed (permissions, effort, thinking, network, sidebar).
const CHAT_SETTINGS: usize = 5;
/// Panels (dialogs, the top bar, the input box) sit a shade above the black background.
const PANEL: Color = Color::Rgb(28, 28, 28);
const HEAD: Style = Style::new().fg(Color::Gray).add_modifier(Modifier::BOLD);
/// The picked row of a dialog.
const PICK: Style = Style::new().fg(Color::Black).bg(Color::Rgb(230, 230, 230));
const BUILTIN_COMMANDS: &[&str] = &[
    // The CLI's commands, run in the background with their output in the chat (see `jobs`).
    "/brain",
    "/graph",
    "/herd",
    "/flow",
    "/remote",
    "/vault",
    "/index",
    "/profile",
    "/sandbox",
    "/skill",
    "/vision",
    "/image",
    "/audio",
    "/engine",
    "/train",
    "/agent",
    "/session",
    "/photos3d",
    "/run",
    "/serve",
    "/fleet",
    "/chat-api",
    "/devtools",
    "/jobs",
    "/stop",
    "/new",
    "/model",
    "/models",
    "/mode",
    "/plan",
    "/build",
    "/chat",
    "/code",
    "/cowork",
    "/design",
    "/research",
    "/debug",
    "/review",
    "/ultra",
    "/compact",
    "/status",
    "/doctor",
    "/settings",
    "/permissions",
    "/network",
    "/api",
    "/skills",
    "/plugins",
    "/tools",
    "/sessions",
    "/history",
    "/clear",
    "/rename",
    "/export",
    "/extensions",
    "/help",
    "/switch-agent",
    "/theme",
    "/sidebar",
    "/thoughts",
    "/effort",
    "/think-mode",
    "/home",
    "/exit",
];

/// The one color of the interface, for the mark before an answer and the things that are selected or waiting.
const ACCENT: Style = Style::new().fg(Color::White);
/// Borders, hints and your own messages: there, but out of the way of the answers.
const DIM: Style = Style::new().fg(Color::DarkGray);
/// Rows of the box besides the typed ones: the padding and agent line inside it, its lower edge and the hints.
const BOX_EXTRA: u16 = 5;

pub async fn run(workspace: PathBuf, resume: Option<String>) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    // Turns a crash or kill cut short get their wrap-up note now.
    let _ = crate::wrapup::recover(&workspace);
    let mut app = App::new(workspace);
    if let Some(id) = resume {
        app.resume(&id)?;
    }
    let result = app.run(&mut terminal).await;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), DisableMouseCapture, LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

struct PendingReply {
    session_id: String,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<(crate::tools::agent::Turn, Result<crate::tools::agent::Step>)>,
}

struct PendingApproval {
    session_id: String,
    turn: crate::tools::agent::Turn,
}

struct App {
    workspace: PathBuf,
    prompt_commands: Vec<String>,
    screen: Screen,
    overlay: Overlay,
    query: String,
    input: String,
    mode: String,
    /// The model the next answer comes from, shown under the box.
    model: String,
    /// Whether the chat shows its side panel (Ctrl-B or the settings dialog).
    sidebar: bool,
    /// The highlighted command in the list shown above the box.
    suggest: usize,
    /// Commands run from the box (`/brain …`) that are still running, and the number the next one gets.
    jobs: Vec<jobs::Job>,
    job_seq: usize,
    effort: String,
    thinking: String,
    permission: String,
    network: String,
    status: String,
    messages: Vec<Message>,
    context_start: usize,
    selected: usize,
    model_page: usize,
    model_search: bool,
    autocompact: bool,
    binds: crate::keybinds::Binds,
    session_id: Option<String>,
    mode_instruction_input: String,
    should_exit: bool,
    bypass_confirm_pending: bool,
    models_cache: Vec<crate::model::ModelInfo>,
    chats_cache: Vec<crate::session::SessionSummary>,
    providers_cache: Vec<(String, Option<String>)>,
    skills_cache: Vec<crate::skills::Skill>,
    plugins_cache: Vec<crate::extensions::PluginManifest>,
    hardware_cache: Option<crate::hardware::HardwareProfile>,
    pending: Option<PendingReply>,
    approval: Option<PendingApproval>,
    resumable: Option<PendingApproval>,
    dirty: bool,
    /// Where the cursor is in `input`, in characters.
    cursor: usize,
    history: Vec<String>,
    /// Which history entry Up/Down is showing, and what was typed before recalling it.
    history_at: Option<usize>,
    draft: String,
    /// The answer as it streams in.
    live: Arc<Mutex<String>>,
    /// How long the running turn has been going and reasoning, and what finished replies ran.
    clock: Arc<Mutex<thought::Clock>>,
    memory: transcript::Memory,
    /// The light theme instead of the dark one (`/theme`).
    light: bool,
    /// Where the last frame drew things that can be clicked; later entries lie on top.
    hits: RefCell<Vec<(Rect, Hit)>>,
    /// Lines scrolled back from the newest.
    scroll: usize,
    /// A message sent while a turn ran: it goes once that turn stops.
    queued: Option<String>,
}

const HISTORY_FILE: &str = "cli-history.jsonl";
const HISTORY_KEEP: usize = 500;

fn load_history(workspace: &std::path::Path) -> Vec<String> {
    let text = std::fs::read_to_string(workspace.join(".cascade").join(HISTORY_FILE)).unwrap_or_default();
    let all: Vec<String> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    all[all.len().saturating_sub(HISTORY_KEEP)..].to_vec()
}

fn network_label(mode: crate::network::Mode) -> &'static str {
    match mode {
        crate::network::Mode::Deny => "deny",
        crate::network::Mode::Allow => "allow",
        crate::network::Mode::Allowlist => "allowlist",
        crate::network::Mode::Blocklist => "blocklist",
    }
}

impl App {
    fn new(workspace: PathBuf) -> Self {
        let cfg = crate::config::load(&workspace).unwrap_or_default();
        let prompt_commands = crate::commands::catalog(&workspace)
            .into_iter()
            .map(|c| format!("/{}", c.name))
            .filter(|c| !BUILTIN_COMMANDS.contains(&c.as_str()))
            .collect();
        let effort = match cfg.effort {
            crate::config::Effort::Fast => "fast",
            crate::config::Effort::Low => "low",
            crate::config::Effort::High => "high",
            crate::config::Effort::Max => "max",
            crate::config::Effort::Medium => "medium",
        };
        let thinking = match cfg.thinking {
            crate::config::Thinking::On => "on",
            crate::config::Thinking::Off => "off",
            crate::config::Thinking::Auto => "auto",
        };
        let permission = match cfg.permissions {
            crate::config::PermissionMode::AutoAcceptEdits => "auto-accept-edits",
            crate::config::PermissionMode::Plan => "plan",
            crate::config::PermissionMode::Bypass => "bypass",
            crate::config::PermissionMode::Manual => "manual",
        };
        let network = crate::network::load(&workspace).map(|p| network_label(p.mode)).unwrap_or("deny");
        let skills_cache = crate::skills::list(&workspace).unwrap_or_default();
        let chats_cache = crate::session::list(&workspace).unwrap_or_default();
        let workspace_for_history = workspace.clone();
        let model = crate::model::adapter::default_reference(&workspace).unwrap_or_else(|_| "no model".into());
        Self {
            workspace,
            prompt_commands,
            screen: Screen::Home,
            overlay: Overlay::None,
            query: String::new(),
            input: String::new(),
            mode: cfg.mode,
            model,
            sidebar: false,
            suggest: 0,
            jobs: Vec::new(),
            job_seq: 0,
            effort: effort.into(),
            thinking: thinking.into(),
            permission: permission.into(),
            network: network.into(),
            status: "Ready".into(),
            messages: Vec::new(),
            context_start: 0,
            selected: 0,
            model_page: 0,
            model_search: false,
            autocompact: cfg.autocompact,
            binds: crate::keybinds::Binds::new(&cfg.keybinds),
            session_id: None,
            mode_instruction_input: String::new(),
            should_exit: false,
            bypass_confirm_pending: false,
            models_cache: Vec::new(),
            chats_cache,
            providers_cache: Vec::new(),
            skills_cache,
            plugins_cache: Vec::new(),
            hardware_cache: None,
            pending: None,
            approval: None,
            resumable: None,
            dirty: true,
            cursor: 0,
            history: load_history(&workspace_for_history),
            history_at: None,
            draft: String::new(),
            live: Arc::new(Mutex::new(String::new())),
            clock: Default::default(),
            memory: Default::default(),
            light: cfg.theme.preset == "light",
            hits: Default::default(),
            scroll: 0,
            queued: None,
        }
    }

    async fn run(&mut self, terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
        loop {
            if self.dirty {
                terminal.draw(|frame| self.view(frame))?;
                self.dirty = false;
            }
            if self.should_exit {
                break;
            }
            if self.pending.as_ref().is_some_and(|p| p.handle.is_finished()) {
                if let Err(error) = self.finish_reply().await {
                    self.status = format!("Error: {error:#}");
                }
                self.dirty = true;
            }
            if self.poll_jobs() {
                self.dirty = true;
            }
            let timeout = if self.pending.is_some() { Duration::from_millis(50) } else { Duration::from_millis(250) };
            if !event::poll(timeout)? {
                // The answer streams in, so the screen follows it.
                if self.pending.is_some() {
                    self.dirty = true;
                }
                continue;
            }
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    match self.handle_key(key).await {
                        Ok(true) => break,
                        Ok(false) => {}
                        Err(error) => self.status = format!("Error: {error:#}"),
                    }
                    self.dirty = true;
                }
                Event::Mouse(mouse) => {
                    if let Some(key) = self.mouse(mouse) {
                        match self.handle_key(key).await {
                            Ok(true) => break,
                            Ok(false) => {}
                            Err(error) => self.status = format!("Error: {error:#}"),
                        }
                        self.dirty = true;
                    }
                }
                Event::Resize(..) => self.dirty = true,
                _ => {}
            }
        }
        if let Some(pending) = self.pending.take() {
            pending.handle.abort();
            crate::wrapup::finish(&self.workspace, &pending.session_id);
        }
        Ok(())
    }

    /// Drops older messages from the context, saving a wrap-up of them to the project memory first.
    /// Puts the output of finished commands in the chat. True when something changed.
    fn poll_jobs(&mut self) -> bool {
        let mut changed = false;
        let mut at = 0;
        while at < self.jobs.len() {
            match self.jobs[at].take() {
                Some(output) => {
                    let job = self.jobs.remove(at);
                    let text = if job.server {
                        format!("$ cascade {} (stopped)\n{output}", job.label)
                    } else {
                        format!("$ cascade {}\n{output}", job.label)
                    };
                    // Assistant role, so the model sees what the command printed and every consumer of the chat file reads it.
                    self.push_message("assistant", &text);
                    let saved = self.persist_session();
                    self.scroll = 0;
                    self.status = match saved {
                        Ok(_) => format!("/{} finished", job.label.split_whitespace().next().unwrap_or("")),
                        Err(e) => format!("Could not save the chat: {e}"),
                    };
                    changed = true;
                }
                None => at += 1,
            }
        }
        changed
    }

    /// Runs a slash command as the CLI command of the same name, in the background.
    fn bridge(&mut self, command: &str, server: bool) -> Result<()> {
        let args = jobs::words(command.trim_start().trim_start_matches('/'));
        if args.is_empty() {
            return Ok(());
        }
        if self.session_id.is_none() {
            self.new_chat();
        }
        self.screen = Screen::Chat;
        self.job_seq += 1;
        let job = jobs::spawn(&self.workspace, self.job_seq, args, server)?;
        self.status = if server {
            format!("Started job {} · /jobs lists it, /stop {} ends it", job.id, job.id)
        } else {
            format!("Running cascade {} …", job.label)
        };
        self.jobs.push(job);
        Ok(())
    }

    /// The two primary agents: plan (reads and answers, changes nothing) and build (the normal permission mode).
    fn set_agent(&mut self, plan: bool) -> Result<()> {
        let mut cfg = crate::config::load(&self.workspace)?;
        cfg.permissions =
            if plan { crate::config::PermissionMode::Plan } else { crate::config::PermissionMode::Manual };
        crate::config::apply_update(&self.workspace, cfg, false)?;
        self.permission = if plan { "plan" } else { "manual" }.into();
        self.status =
            if plan { "Agent: plan · reads only".into() } else { "Agent: build · asks before changes".into() };
        Ok(())
    }
    fn compact_context(&mut self) {
        let start = self.context_start.min(self.messages.len());
        let next = self.messages.len().saturating_sub(COMPACT_KEEP).max(start);
        let _ = crate::wrapup::before_compaction(&self.workspace, &self.messages[start..next]);
        self.context_start = next;
    }

    async fn handle_key(&mut self, key: KeyEvent) -> Result<bool> {
        if self.binds.is("quit", &key) {
            // In a chat Ctrl-C first stops the running turn, then clears the box, and only then quits.
            if self.screen == Screen::Chat && self.pending.is_some() {
                self.interrupt();
                return Ok(false);
            }
            if self.screen == Screen::Chat && !self.input.is_empty() {
                self.set_input(String::new());
                return Ok(false);
            }
            return Ok(true);
        }
        match self.overlay {
            Overlay::Command => {
                self.handle_command_overlay(key).await?;
                return Ok(false);
            }
            Overlay::Settings => {
                self.handle_settings_key(key);
                return Ok(false);
            }
            Overlay::None => {}
        }
        match self.screen {
            Screen::ModeInstructions => self.handle_instructions_key(key)?,
            Screen::Chat => self.handle_chat_key(key).await?,
            Screen::Home => self.handle_home_key(key).await?,
            _ => self.handle_menu_key(key).await?,
        }
        Ok(false)
    }

    fn handle_instructions_key(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Esc => {
                self.mode_instruction_input.clear();
                self.screen = Screen::Settings;
            }
            KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => self.mode_instruction_input.push('\n'),
            KeyCode::Enter => {
                crate::skills::set_instructions(
                    &self.workspace,
                    &self.mode,
                    std::mem::take(&mut self.mode_instruction_input),
                )?;
                self.status = format!("{} instructions saved", self.mode);
                self.screen = Screen::Settings;
            }
            KeyCode::Backspace => {
                self.mode_instruction_input.pop();
            }
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                crate::skills::reset_instructions(&self.workspace, &self.mode)?;
                self.mode_instruction_input = crate::skills::effective_instructions(&self.workspace, &self.mode)?;
                self.status = format!("{} instructions reset", self.mode);
            }
            KeyCode::Char(c) => self.mode_instruction_input.push(c),
            _ => {}
        }
        Ok(())
    }

    /// The home screen is the box itself: what you type starts a new chat when you press Enter.
    async fn handle_home_key(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Char('/') if self.input.is_empty() => self.open_palette(),
            KeyCode::Enter if key.modifiers.is_empty() && self.suggestions().is_empty() => {
                if self.input.trim().is_empty() {
                    return Ok(());
                }
                self.new_chat();
                self.submit_chat().await?;
            }
            _ => self.handle_chat_key(key).await?,
        }
        Ok(())
    }

    async fn handle_chat_key(&mut self, key: KeyEvent) -> Result<()> {
        if self.approval.is_some() {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => self.answer_approval(true),
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => self.answer_approval(false),
                _ => {
                    self.status = format!(
                        "{} · press y to allow or n to decline",
                        self.status.split(" · press").next().unwrap_or("")
                    )
                }
            }
            return Ok(());
        }
        if self.binds.is("new_chat", &key) && self.pending.is_none() {
            self.new_chat();
            return Ok(());
        }
        if self.binds.is("switch_agent", &key) && self.pending.is_none() {
            let plan = self.permission != "plan";
            self.set_agent(plan)?;
            return Ok(());
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let newline = key.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
        match key.code {
            _ if self.pending.is_some() && self.binds.is("interrupt", &key) => self.interrupt(),
            KeyCode::Esc => {
                self.set_input(String::new());
                self.screen = Screen::Home;
                self.selected = 0;
            }
            KeyCode::Enter if newline => self.insert("\n"),
            KeyCode::Enter if !self.suggestions().is_empty() => self.accept_suggestion(),
            KeyCode::Char('j') if ctrl => self.insert("\n"),
            KeyCode::Char('p') if ctrl => self.open_palette(),
            KeyCode::Char('b') if ctrl => self.sidebar = !self.sidebar,
            KeyCode::Char('t') if ctrl => self.toggle_thoughts(),
            KeyCode::Enter => {
                self.scroll = 0;
                self.submit_chat().await?
            }
            // Tab on an empty box switches the agent, otherwise it completes what was typed.
            KeyCode::Tab if self.input.is_empty() && self.pending.is_none() => {
                let plan = self.permission != "plan";
                self.set_agent(plan)?;
            }
            KeyCode::Tab if !self.suggestions().is_empty() => self.accept_suggestion(),
            KeyCode::Tab => self.complete(),
            KeyCode::PageUp => self.scroll += 10,
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::Up if !self.suggestions().is_empty() => self.suggest = self.suggest.saturating_sub(1),
            KeyCode::Down if !self.suggestions().is_empty() => {
                self.suggest = (self.suggest + 1).min(self.suggestions().len() - 1)
            }
            KeyCode::Up if !self.input.contains('\n') => self.recall(true),
            KeyCode::Down if !self.input.contains('\n') => self.recall(false),
            KeyCode::Char('/') if self.input.is_empty() => self.open_palette(),
            _ => self.edit(key),
        }
        Ok(())
    }

    fn toggle_thoughts(&mut self) {
        self.memory.show = !self.memory.show;
        self.status = if self.memory.show { "Thoughts shown" } else { "Thoughts hidden" }.into();
    }

    /// Handles a click or the wheel; a returned key is what it amounts to.
    fn mouse(&mut self, event: MouseEvent) -> Option<KeyEvent> {
        let transcript = self.overlay == Overlay::None && matches!(self.screen, Screen::Chat | Screen::Home);
        match event.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = event.kind == MouseEventKind::ScrollUp;
                if !transcript {
                    return Some(KeyEvent::new(if up { KeyCode::Up } else { KeyCode::Down }, KeyModifiers::NONE));
                }
                self.scroll = if up { self.scroll + 3 } else { self.scroll.saturating_sub(3) };
                self.dirty = true;
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let (x, y) = (event.column, event.row);
                let hit = self
                    .hits
                    .borrow()
                    .iter()
                    .rev()
                    .find(|(r, _)| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
                    .map(|(_, hit)| *hit);
                self.dirty = true;
                match hit {
                    Some(Hit::Row(row)) => {
                        self.selected = row;
                        return Some(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                    }
                    Some(Hit::Suggestion(row)) => {
                        self.suggest = row;
                        self.accept_suggestion();
                    }
                    Some(Hit::Agent) if self.pending.is_none() => {
                        if let Err(error) = self.set_agent(self.permission != "plan") {
                            self.status = format!("Error: {error:#}");
                        }
                    }
                    Some(Hit::Thoughts) => self.toggle_thoughts(),
                    // A click beside a dialog closes it.
                    _ => self.overlay = Overlay::None,
                }
            }
            _ => {}
        }
        None
    }

    /// Makes the rows of a bordered list clickable.
    fn list_hits(&self, area: Rect, count: usize) {
        let rows = count.min(usize::from(area.height.saturating_sub(2)));
        self.hits
            .borrow_mut()
            .extend((0..rows).map(|i| (Rect::new(area.x, area.y + 1 + i as u16, area.width, 1), Hit::Row(i))));
    }

    /// The commands that start with what is typed after a `/`, while the box holds only that word.
    fn suggestions(&self) -> Vec<String> {
        if self.approval.is_some() || !self.input.starts_with('/') || self.input.contains(char::is_whitespace) {
            return Vec::new();
        }
        BUILTIN_COMMANDS
            .iter()
            .map(|c| c.to_string())
            .chain(self.prompt_commands.iter().cloned())
            .filter(|c| c.starts_with(self.input.as_str()) && c.as_str() != self.input)
            .take(6)
            .collect()
    }

    /// Puts the highlighted command in the box, with a space so its arguments can follow.
    fn accept_suggestion(&mut self) {
        let list = self.suggestions();
        if let Some(pick) = list.get(self.suggest.min(list.len().saturating_sub(1))) {
            let text = format!("{pick} ");
            self.set_input(text);
        }
    }

    fn byte_at(&self, chars: usize) -> usize {
        self.input.char_indices().nth(chars).map_or(self.input.len(), |(b, _)| b)
    }

    fn set_input(&mut self, text: String) {
        self.cursor = text.chars().count();
        self.input = text;
    }

    fn insert(&mut self, text: &str) {
        let at = self.byte_at(self.cursor);
        self.input.insert_str(at, text);
        self.cursor += text.chars().count();
    }

    /// Shell-style line editing.
    fn edit(&mut self, key: KeyEvent) {
        self.suggest = 0;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.input.chars().count();
        match key.code {
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = len,
            KeyCode::Char('u') if ctrl => {
                let at = self.byte_at(self.cursor);
                self.input.replace_range(..at, "");
                self.cursor = 0;
            }
            KeyCode::Char('k') if ctrl => {
                let at = self.byte_at(self.cursor);
                self.input.truncate(at);
            }
            KeyCode::Char('w') if ctrl => {
                let chars: Vec<char> = self.input.chars().collect();
                let mut start = self.cursor;
                while start > 0 && chars[start - 1].is_whitespace() {
                    start -= 1;
                }
                while start > 0 && !chars[start - 1].is_whitespace() {
                    start -= 1;
                }
                let (a, b) = (self.byte_at(start), self.byte_at(self.cursor));
                self.input.replace_range(a..b, "");
                self.cursor = start;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                let (a, b) = (self.byte_at(self.cursor - 1), self.byte_at(self.cursor));
                self.input.replace_range(a..b, "");
                self.cursor -= 1;
            }
            KeyCode::Delete if self.cursor < len => {
                let (a, b) = (self.byte_at(self.cursor), self.byte_at(self.cursor + 1));
                self.input.replace_range(a..b, "");
            }
            KeyCode::Char(c) if !ctrl => self.insert(&c.to_string()),
            _ => {}
        }
    }

    /// Up shows older messages you sent, Down newer ones and finally what you were typing.
    fn recall(&mut self, older: bool) {
        if self.history.is_empty() {
            return;
        }
        let next = match (self.history_at, older) {
            (None, true) => {
                self.draft = self.input.clone();
                Some(self.history.len() - 1)
            }
            (None, false) => return,
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) if i + 1 < self.history.len() => Some(i + 1),
            (Some(_), false) => None,
        };
        self.history_at = next;
        let text = match next {
            Some(i) => self.history[i].clone(),
            None => std::mem::take(&mut self.draft),
        };
        self.set_input(text);
    }

    fn remember(&mut self, text: &str) {
        self.history_at = None;
        if self.history.last().map(String::as_str) == Some(text) {
            return;
        }
        self.history.push(text.to_string());
        let dir = self.workspace.join(".cascade");
        if std::fs::create_dir_all(&dir).is_ok()
            && let Ok(line) = serde_json::to_string(text)
            && let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(HISTORY_FILE))
        {
            use std::io::Write;
            let _ = writeln!(file, "{line}");
        }
    }

    /// Tab: completes the `@path` or `/command` before the cursor; several matches complete their common start and
    /// are listed in the status line.
    fn complete(&mut self) {
        let before: String = self.input.chars().take(self.cursor).collect();
        let word_start = before.rfind(char::is_whitespace).map_or(0, |i| i + 1);
        let word = &before[word_start..];
        let candidates: Vec<String> = if let Some(path) = word.strip_prefix('@') {
            let (dir, stem) = match path.rfind('/') {
                Some(i) => (&path[..=i], &path[i + 1..]),
                None => ("", path),
            };
            let mut found: Vec<String> = std::fs::read_dir(self.workspace.join(dir))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let slash = if e.file_type().is_ok_and(|t| t.is_dir()) { "/" } else { "" };
                    (name.starts_with(stem) && !name.starts_with('.')).then(|| format!("{dir}{name}{slash}"))
                })
                .collect();
            found.sort();
            found
        } else if word_start == 0 && word.starts_with('/') {
            let all = BUILTIN_COMMANDS.iter().map(|c| c.to_string()).chain(self.prompt_commands.iter().cloned());
            all.filter(|c| c.starts_with(word)).collect()
        } else {
            return;
        };
        let typed = word.trim_start_matches('@');
        let Some(first) = candidates.first() else {
            self.status = "No match".into();
            return;
        };
        let common = candidates.iter().fold(first.clone(), |acc, c| {
            acc.chars().zip(c.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect()
        });
        let finished = candidates.len() == 1 && !common.ends_with('/');
        let addition: String =
            common.chars().skip(typed.chars().count()).collect::<String>() + if finished { " " } else { "" };
        self.insert(&addition);
        if candidates.len() > 1 {
            self.status = candidates.iter().take(8).cloned().collect::<Vec<_>>().join("  ");
        }
    }

    /// Stops the running turn; what it wrote so far is kept.
    fn interrupt(&mut self) {
        if let Some(pending) = &self.pending {
            pending.cancel.store(true, Ordering::SeqCst);
            self.status = "Interrupting…".into();
        }
    }

    /// Opens a saved chat (`cascade chat --resume`, `-c`).
    fn resume(&mut self, id: &str) -> Result<()> {
        let session = crate::session::load(&self.workspace, id)?;
        self.messages = session.messages;
        self.mode = session.mode;
        self.session_id = Some(session.id);
        self.screen = Screen::Chat;
        Ok(())
    }

    /// Starts `turn` in the background, streaming its text into `live`.
    fn spawn_turn(&mut self, session_id: String, mut turn: crate::tools::agent::Turn, resume: bool) {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let live = self.live.clone();
        *self.clock.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        let clock = self.clock.clone();
        turn.listen(Arc::new(move |event| match event {
            crate::tools::agent::Stream::Text(chunk) => {
                let mut text = live.lock().unwrap_or_else(|e| e.into_inner());
                text.push_str(&chunk);
                clock.lock().unwrap_or_else(|e| e.into_inner()).update(&text);
            }
            crate::tools::agent::Stream::Round => live.lock().unwrap_or_else(|e| e.into_inner()).push('\n'),
            crate::tools::agent::Stream::Results(text) => {
                live.lock().unwrap_or_else(|e| e.into_inner()).push_str(&transcript::result_blocks(&text))
            }
            _ => {}
        }));
        let cancel = turn.cancel_handle();
        cancel.store(false, Ordering::SeqCst);
        let handle = tokio::spawn(async move {
            let step = if resume { turn.resume().await } else { turn.advance().await };
            (turn, step)
        });
        let _ = crate::wrapup::begin(&self.workspace, &session_id);
        self.pending = Some(PendingReply { session_id, cancel, handle });
    }

    async fn handle_menu_key(&mut self, key: KeyEvent) -> Result<()> {
        let searching = self.screen == Screen::Models && self.model_search;
        match key.code {
            KeyCode::Esc if searching => {
                self.model_search = false;
                self.input.clear();
                self.selected = 0;
                self.model_page = 0;
            }
            KeyCode::Esc => {
                self.input.clear();
                self.query.clear();
                self.model_search = false;
                self.bypass_confirm_pending = false;
                self.screen = Screen::Home;
                self.selected = 0;
            }
            KeyCode::Enter => self.submit().await?,
            KeyCode::Backspace if searching => {
                self.input.pop();
                self.selected = 0;
                self.model_page = 0;
            }
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.bypass_confirm_pending = false;
            }
            KeyCode::Down => {
                self.selected = (self.selected + 1).min(self.list_len().saturating_sub(1));
                self.bypass_confirm_pending = false;
            }
            KeyCode::Left if self.screen == Screen::Models => {
                self.model_page = self.model_page.saturating_sub(1);
                self.selected = 0;
            }
            KeyCode::Right if self.screen == Screen::Models => {
                if (self.model_page + 1) * MODELS_PER_PAGE < self.filtered_models().len() {
                    self.model_page += 1;
                    self.selected = 0;
                }
            }
            KeyCode::Char(c) if searching => {
                self.input.push(c);
                self.selected = 0;
                self.model_page = 0;
            }
            KeyCode::Char('/') if self.screen == Screen::Models => {
                self.model_search = true;
                self.input.clear();
                self.selected = 0;
                self.model_page = 0;
            }
            KeyCode::Char('/') => self.open_palette(),
            KeyCode::Char('m') if self.screen == Screen::Home => self.open_models()?,
            KeyCode::Char('c') if self.screen == Screen::Home => self.open_chats()?,
            KeyCode::Char('s') => {
                self.screen = Screen::Settings;
                self.selected = 0;
            }
            KeyCode::Char('?') => self.screen = Screen::Help,
            _ => {}
        }
        Ok(())
    }

    /// The settings dialog of a chat: up and down pick a row, Enter or Right changes it, Esc closes it.
    fn handle_settings_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(CHAT_SETTINGS - 1),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ') => {
                if let Err(error) = self.change_setting(self.selected) {
                    self.status = format!("Error: {error:#}");
                }
            }
            _ => {}
        }
    }

    fn open_palette(&mut self) {
        self.overlay = Overlay::Command;
        self.query.clear();
        self.selected = 0;
    }

    async fn handle_command_overlay(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Esc => self.overlay = Overlay::None,
            KeyCode::Backspace => {
                self.query.pop();
                self.selected = 0;
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(self.filtered_commands().len().saturating_sub(1)),
            KeyCode::Enter => {
                let matches = self.filtered_commands();
                if let Some(command) = matches.get(self.selected.min(matches.len().saturating_sub(1))) {
                    let command = command.clone();
                    self.overlay = Overlay::None;
                    self.selected = 0;
                    // These need words after them, so they go to the box.
                    let group = command.trim_start_matches('/');
                    let needs_words = command == "/rename"
                        || (jobs::GROUPS.contains(&group) && !["status", "doctor"].contains(&group));
                    if needs_words || self.prompt_commands.contains(&command) {
                        self.set_input(format!("{command} "));
                        self.screen = Screen::Chat;
                    } else {
                        self.command(&command).await?;
                    }
                }
            }
            KeyCode::Char(c) => {
                self.query.push(c);
                self.selected = 0;
            }
            _ => {}
        }
        Ok(())
    }

    fn filtered_commands(&self) -> Vec<String> {
        palette::entries(&self.query, BUILTIN_COMMANDS, &self.prompt_commands).into_iter().map(|e| e.command).collect()
    }

    fn filtered_models(&self) -> Vec<&crate::model::ModelInfo> {
        let q = self.input.to_ascii_lowercase();
        self.models_cache.iter().filter(|m| !self.model_search || m.id.to_ascii_lowercase().contains(&q)).collect()
    }

    fn visible_models(&self) -> Vec<&crate::model::ModelInfo> {
        self.filtered_models().into_iter().skip(self.model_page * MODELS_PER_PAGE).take(MODELS_PER_PAGE).collect()
    }

    fn list_len(&self) -> usize {
        match self.screen {
            Screen::Home => HOME_ITEMS.len(),
            Screen::Models => self.visible_models().len(),
            Screen::Chats => self.chats_cache.len(),
            Screen::Modes => MODES.len(),
            Screen::Settings => SETTINGS_ITEMS,
            Screen::Providers => self.providers_cache.len(),
            Screen::Tools => TOOLS.len(),
            Screen::Extensions => self.plugins_cache.len(),
            Screen::Chat | Screen::Help | Screen::ModeInstructions => 0,
        }
    }

    fn open_models(&mut self) -> Result<()> {
        self.models_cache = crate::model::local(&self.workspace);
        self.hardware_cache = Some(crate::hardware::detect());
        self.screen = Screen::Models;
        self.selected = 0;
        self.model_page = 0;
        self.model_search = false;
        self.input.clear();
        Ok(())
    }

    fn open_chats(&mut self) -> Result<()> {
        self.chats_cache = crate::session::list(&self.workspace)?;
        self.screen = Screen::Chats;
        self.selected = 0;
        self.input.clear();
        Ok(())
    }

    fn open_modes(&mut self) {
        self.skills_cache = crate::skills::list(&self.workspace).unwrap_or_default();
        self.selected = MODES.iter().position(|m| *m == self.mode).unwrap_or(0);
        self.screen = Screen::Modes;
    }

    fn open_providers(&mut self) -> Result<()> {
        self.providers_cache = crate::api::list(&self.workspace)?;
        let active = crate::api::active(&self.workspace)?.map(|p| p.name);
        self.selected = active.and_then(|id| self.providers_cache.iter().position(|(x, _)| *x == id)).unwrap_or(0);
        self.screen = Screen::Providers;
        Ok(())
    }

    fn open_extensions(&mut self) {
        let catalog = crate::extensions::catalog(&self.workspace);
        if !catalog.errors.is_empty() {
            self.status = format!("{} extension(s) skipped: {}", catalog.errors.len(), catalog.errors[0]);
        }
        self.plugins_cache = catalog.plugins;
        self.skills_cache = crate::skills::list(&self.workspace).unwrap_or_default();
        self.screen = Screen::Extensions;
        self.selected = 0;
    }

    async fn submit(&mut self) -> Result<()> {
        match self.screen {
            Screen::Home => match self.selected.min(HOME_ITEMS.len().saturating_sub(1)) {
                0 => self.open_chats()?,
                1 => self.new_chat(),
                2 => self.open_models()?,
                3 => self.open_modes(),
                4 => self.open_providers()?,
                5 => {
                    self.screen = Screen::Settings;
                    self.selected = 0;
                }
                6 => self.open_extensions(),
                _ => self.screen = Screen::Help,
            },
            Screen::Models => self.select_model()?,
            Screen::Chats => self.resume_selected_chat()?,
            Screen::Modes => self.select_mode()?,
            Screen::Settings => self.apply_settings()?,
            Screen::Providers => self.select_provider()?,
            Screen::Tools => self.status = "Tool catalog is policy-controlled".into(),
            Screen::Help => self.screen = Screen::Home,
            Screen::Extensions => self.status = "Extensions are loaded and policy controlled".into(),
            Screen::ModeInstructions => self.open_mode_instructions()?,
            Screen::Chat => self.submit_chat().await?,
        }
        Ok(())
    }

    fn select_model(&mut self) -> Result<()> {
        let visible = self.visible_models();
        let Some(model) = visible.get(self.selected.min(visible.len().saturating_sub(1))) else {
            self.status = "No model matches the current filter".into();
            return Ok(());
        };
        let id = model.id.clone();
        let mut cfg = crate::config::load(&self.workspace)?;
        cfg.model = Some(id.clone());
        cfg.mode = self.mode.clone();
        crate::config::save(&self.workspace, &cfg)?;
        self.model = id.clone();
        self.status = format!("Selected {id}");
        self.screen = Screen::Chat;
        self.selected = 0;
        self.input.clear();
        self.model_search = false;
        Ok(())
    }

    fn resume_selected_chat(&mut self) -> Result<()> {
        let Some(summary) = self.chats_cache.get(self.selected.min(self.chats_cache.len().saturating_sub(1))) else {
            self.status = "No chats available".into();
            return Ok(());
        };
        let session = crate::session::load(&self.workspace, &summary.id)?;
        self.status = format!("Resumed {}", summary.title);
        self.mode = session.mode;
        self.session_id = Some(session.id);
        self.messages = session.messages;
        self.context_start = 0;
        self.screen = Screen::Chat;
        self.selected = 0;
        Ok(())
    }

    fn select_mode(&mut self) -> Result<()> {
        let mode = MODES[self.selected.min(MODES.len().saturating_sub(1))];
        crate::skills::validate_mode(mode)?;
        self.mode = mode.into();
        let mut cfg = crate::config::load(&self.workspace)?;
        cfg.mode = self.mode.clone();
        crate::config::save(&self.workspace, &cfg)?;
        self.status = format!("Mode: {}", self.mode);
        self.screen = Screen::Chat;
        self.selected = 0;
        Ok(())
    }

    fn apply_settings(&mut self) -> Result<()> {
        let idx = self.selected.min(SETTINGS_ITEMS - 1);
        let mut confirmed = false;
        match idx {
            0 => self.cycle_effort(),
            1 => self.cycle_thinking(),
            2 => {
                if self.permission == "plan" && !self.bypass_confirm_pending {
                    self.bypass_confirm_pending = true;
                    self.status = "Press Enter again to enable permission bypass".into();
                    return Ok(());
                } else if self.bypass_confirm_pending {
                    self.permission = "bypass".into();
                    self.bypass_confirm_pending = false;
                    confirmed = true;
                } else {
                    self.cycle_permissions();
                }
            }
            3 => self.autocompact = !self.autocompact,
            4 => {
                self.cycle_network();
                let domains = crate::network::load(&self.workspace)?.domains;
                crate::network::update(&self.workspace, crate::network::Mode::parse(&self.network)?, domains)?;
            }
            5 => return self.open_mode_instructions(),
            _ => {
                self.screen = Screen::Tools;
                self.selected = 0;
                return Ok(());
            }
        }
        self.save_settings(confirmed)
    }

    fn save_settings(&mut self, confirmed: bool) -> Result<()> {
        let mut cfg = crate::config::load(&self.workspace)?;
        cfg.autocompact = self.autocompact;
        cfg.mode = self.mode.clone();
        cfg.effort = match self.effort.as_str() {
            "fast" => crate::config::Effort::Fast,
            "low" => crate::config::Effort::Low,
            "high" => crate::config::Effort::High,
            "max" => crate::config::Effort::Max,
            _ => crate::config::Effort::Medium,
        };
        cfg.thinking = match self.thinking.as_str() {
            "on" => crate::config::Thinking::On,
            "off" => crate::config::Thinking::Off,
            _ => crate::config::Thinking::Auto,
        };
        cfg.permissions = match self.permission.as_str() {
            "auto-accept-edits" => crate::config::PermissionMode::AutoAcceptEdits,
            "plan" => crate::config::PermissionMode::Plan,
            "bypass" => crate::config::PermissionMode::Bypass,
            _ => crate::config::PermissionMode::Manual,
        };
        crate::config::apply_update(&self.workspace, cfg, confirmed)?;
        self.status =
            format!("Settings updated · {} · {} · {} · {}", self.effort, self.thinking, self.permission, self.network);
        Ok(())
    }

    fn select_provider(&mut self) -> Result<()> {
        let Some((id, model)) =
            self.providers_cache.get(self.selected.min(self.providers_cache.len().saturating_sub(1))).cloned()
        else {
            self.status = "No API providers configured".into();
            return Ok(());
        };
        crate::api::set_active(&self.workspace, &id)?;
        if model.is_some() {
            let mut cfg = crate::config::load(&self.workspace)?;
            cfg.model = model;
            crate::config::save(&self.workspace, &cfg)?;
        }
        self.status = format!("Connected provider: {id}");
        self.screen = Screen::Chat;
        self.selected = 0;
        Ok(())
    }

    /// Changes one setting of the chat dialog and saves it, so the next turn uses it.
    fn change_setting(&mut self, row: usize) -> Result<()> {
        match row {
            0 => self.cycle_permissions(),
            1 => self.cycle_effort(),
            2 => self.cycle_thinking(),
            3 => {
                self.cycle_network();
                let domains = crate::network::load(&self.workspace)?.domains;
                crate::network::update(&self.workspace, crate::network::Mode::parse(&self.network)?, domains)?;
            }
            _ => {
                self.sidebar = !self.sidebar;
                return Ok(());
            }
        }
        self.save_settings(false)
    }

    fn cycle_effort(&mut self) {
        self.effort = match self.effort.as_str() {
            "fast" => "low",
            "low" => "medium",
            "medium" => "high",
            "high" => "max",
            _ => "fast",
        }
        .into();
    }

    fn cycle_thinking(&mut self) {
        self.thinking = match self.thinking.as_str() {
            "auto" => "on",
            "on" => "off",
            _ => "auto",
        }
        .into();
    }

    fn cycle_permissions(&mut self) {
        self.permission = match self.permission.as_str() {
            "manual" => "auto-accept-edits",
            "auto-accept-edits" => "plan",
            _ => "manual",
        }
        .into();
    }

    fn cycle_network(&mut self) {
        self.network = match self.network.as_str() {
            "deny" => "allowlist",
            "allowlist" => "blocklist",
            "blocklist" => "allow",
            _ => "deny",
        }
        .into();
    }

    fn new_chat(&mut self) {
        self.messages.clear();
        self.context_start = 0;
        let session = crate::session::new("New chat", None, self.mode.clone());
        self.session_id = Some(session.id.clone());
        let saved = crate::session::save(&self.workspace, &session);
        self.screen = Screen::Chat;
        self.selected = 0;
        self.status = match saved {
            Ok(_) => format!("New {} session", self.mode),
            Err(e) => format!("Could not save the new session: {e}"),
        };
    }

    fn push_message(&mut self, role: &str, content: &str) {
        self.messages.push(Message::new(role, content));
    }

    async fn submit_chat(&mut self) -> Result<()> {
        let text = self.input.trim().to_string();
        self.set_input(String::new());
        if text.is_empty() {
            return Ok(());
        }
        self.remember(&text);
        let expanded = if BUILTIN_COMMANDS.contains(&text.split_whitespace().next().unwrap_or("")) {
            None
        } else {
            match crate::review::expand(&self.workspace, &text).await {
                Some(command) => Some(command),
                None => crate::commands::expand(&self.workspace, &text),
            }
        };
        if text.starts_with('/') && expanded.is_none() {
            return self.command(&text).await;
        }
        if self.pending.is_some() {
            // Interrupt and redirect: the running turn stops and this message goes next.
            self.queued = Some(text);
            self.interrupt();
            self.status = "Interrupting; your message goes next".into();
            return Ok(());
        }
        if self.approval.is_some() {
            self.set_input(text);
            self.status = "Answer the approval first: y to allow, n to decline".into();
            return Ok(());
        }
        if crate::tools::agent::wants_continue(&text)
            && let Some(PendingApproval { session_id, turn }) = self.resumable.take()
        {
            self.push_message("user", &text);
            self.persist_session()?;
            self.status = "Continuing the paused run".into();
            self.spawn_turn(session_id, turn, true);
            return Ok(());
        }
        self.resumable = None;
        if self.autocompact && self.messages.len().saturating_sub(self.context_start) > AUTOCOMPACT_MESSAGES {
            self.compact_context();
        }
        let context = self.messages[self.context_start.min(self.messages.len())..].to_vec();
        self.push_message("user", &text);
        self.persist_session()?;
        // The model the app would use: a connected provider or a model on this computer.
        let Ok(reference) = crate::model::adapter::default_reference(&self.workspace) else {
            self.status = "No model is set up; connect a provider (/api) or install a model (/models)".into();
            return Ok(());
        };
        let (backend, _) =
            crate::model::adapter::resolve(&self.workspace, &reference, false, crate::config::Effort::Medium)?;
        let instructions = crate::skills::system_instructions(&self.workspace, &self.mode)?;
        let workspace = self.workspace.clone();
        self.status = format!("{reference} is replying · {} · {}", self.mode, self.effort);
        let outgoing = crate::prompts::attach(&text, expanded.as_slice());
        let mut turn =
            crate::tools::agent::Turn::with_backend(&workspace, backend, true, &instructions, context, &outgoing)?;
        turn.enable_memory();
        if matches!(self.mode.as_str(), "code" | "cowork") {
            turn.enable_work();
        }
        let session_id = self.session_id.clone().unwrap_or_default();
        turn.set_session(&session_id);
        self.spawn_turn(session_id, turn, false);
        Ok(())
    }

    fn answer_approval(&mut self, allow: bool) {
        let Some(PendingApproval { session_id, mut turn }) = self.approval.take() else { return };
        self.status = if allow {
            "Running the approved web request".into()
        } else {
            "Declined; the model continues without it".into()
        };
        let cancel = turn.cancel_handle();
        let handle = tokio::spawn(async move {
            let step = turn.answer(allow).await;
            (turn, step)
        });
        let _ = crate::wrapup::begin(&self.workspace, &session_id);
        self.pending = Some(PendingReply { session_id, cancel, handle });
    }

    async fn finish_reply(&mut self) -> Result<()> {
        let Some(pending) = self.pending.take() else { return Ok(()) };
        crate::wrapup::finish(&self.workspace, &pending.session_id);
        let stopped = pending.cancel.load(Ordering::SeqCst);
        // Left in place: a turn waiting for approval keeps showing what it ran.
        let raw = self.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (ran, partial) = transcript::trace(&thought::split(&raw).1, None);
        let reply = match pending.handle.await {
            Ok(_) if stopped => {
                self.status = "Interrupted".into();
                if partial.is_empty() && ran.is_empty() { String::new() } else { format!("{partial}\n\n(interrupted)") }
            }
            Ok((_, Ok(crate::tools::agent::Step::Reply(reply)))) => reply,
            Ok((turn, Ok(crate::tools::agent::Step::Paused(pause)))) => {
                self.resumable = Some(PendingApproval { session_id: pending.session_id.clone(), turn });
                pause.message()
            }
            Ok((turn, Ok(crate::tools::agent::Step::Approval(requests)))) => {
                let asked = requests
                    .iter()
                    .map(|r| format!("{} {} ({})", r.tool, r.outgoing.join(" "), r.reason))
                    .collect::<Vec<_>>()
                    .join("; ");
                self.status = format!("Allow {asked}? · press y to allow or n to decline");
                self.approval = Some(PendingApproval { session_id: pending.session_id, turn });
                return Ok(());
            }
            Ok((_, Err(error))) => {
                self.status = format!("Provider error: {error:#}");
                return Ok(());
            }
            Err(error) => {
                self.status = format!("Provider task failed: {error}");
                return Ok(());
            }
        };
        let (took, thought_seconds) = {
            let clock = self.clock.lock().unwrap_or_else(|e| e.into_inner());
            (clock.elapsed().as_secs(), clock.seen.then(|| clock.secs() as f64))
        };
        if reply.is_empty() {
            // Interrupted before it wrote anything.
        } else {
            self.memory.keep(&reply, ran, took);
            let mut message = Message::new("assistant", reply);
            message.model = Some(self.model.clone());
            message.thought_seconds = thought_seconds;
            if self.session_id.as_deref() == Some(pending.session_id.as_str()) {
                self.messages.push(message);
                self.persist_session()?;
            } else {
                let mut session = crate::session::load(&self.workspace, &pending.session_id)?;
                crate::session::append(&mut session, "assistant", message.content);
                crate::session::save(&self.workspace, &session)?;
            }
        }
        if !stopped {
            self.status = "Ready".into();
        }
        if let Some(next) = self.queued.take() {
            self.set_input(next);
            Box::pin(self.submit_chat()).await?;
        }
        Ok(())
    }

    fn open_mode_instructions(&mut self) -> Result<()> {
        self.mode_instruction_input = crate::skills::effective_instructions(&self.workspace, &self.mode)?;
        self.screen = Screen::ModeInstructions;
        self.selected = 0;
        Ok(())
    }

    fn persist_session(&mut self) -> Result<()> {
        let mode = self.mode.clone();
        let id = self.session_id.get_or_insert_with(|| crate::session::new("New chat", None, mode.clone()).id).clone();
        let mut session = crate::session::load(&self.workspace, &id).unwrap_or_else(|_| {
            let mut fresh = crate::session::new("New chat", None, mode.clone());
            fresh.id = id.clone();
            fresh
        });
        session.mode = mode;
        session.messages = self.messages.clone();
        session.updated_at = chrono::Utc::now();
        crate::session::retitle_if_default(&mut session);
        crate::session::save(&self.workspace, &session)
    }

    async fn command(&mut self, command: &str) -> Result<()> {
        let mut parts = command.split_whitespace();
        let name = parts.next().unwrap_or("");
        let group = name.trim_start_matches('/');
        match name {
            "/new" => self.new_chat(),
            // With words after them, /model and /api are the CLI commands (search, install, add, test …).
            "/model" | "/api" if parts.clone().next().is_some() => self.bridge(command, false)?,
            "/status" | "/doctor" => self.bridge(command, false)?,
            "/jobs" => {
                self.status = if self.jobs.is_empty() {
                    "No commands running".into()
                } else {
                    self.jobs.iter().map(|j| format!("{}: {}", j.id, j.label)).collect::<Vec<_>>().join(" · ")
                };
            }
            "/stop" => {
                let wanted = parts.next().and_then(|n| n.parse::<usize>().ok());
                match self.jobs.iter().position(|j| Some(j.id) == wanted || (wanted.is_none() && j.server)) {
                    Some(at) => {
                        let job = self.jobs.remove(at);
                        job.stop();
                        self.status = format!("Stopped {}", job.label);
                    }
                    None => self.status = "No such command is running (/jobs)".into(),
                }
            }
            _ if jobs::GROUPS.contains(&group) => self.bridge(command, false)?,
            _ if jobs::SERVERS.contains(&group) => self.bridge(command, true)?,
            _ if jobs::TERMINAL_ONLY.contains(&group) => {
                self.status = format!("cascade {group} needs a terminal of its own: run it outside the TUI")
            }
            "/model" | "/models" => self.open_models()?,
            "/mode" => self.open_modes(),
            "/chat" | "/code" | "/cowork" | "/design" | "/research" | "/debug" | "/review" | "/ultra" => {
                self.mode = name.trim_start_matches('/').into();
                self.bypass_confirm_pending = false;
                let mut cfg = crate::config::load(&self.workspace)?;
                cfg.mode = self.mode.clone();
                crate::config::save(&self.workspace, &cfg)?;
                self.status = format!("Mode: {}", self.mode);
            }
            "/compact" => {
                self.compact_context();
                self.status = "Context compacted; the saved transcript is unchanged".into();
            }
            "/settings" | "/config" if self.screen == Screen::Chat => {
                self.overlay = Overlay::Settings;
                self.selected = 0;
            }
            "/settings" | "/config" => {
                self.screen = Screen::Settings;
                self.selected = 0;
            }
            "/tools" => {
                self.screen = Screen::Tools;
                self.selected = 0;
            }
            "/clear" => {
                self.messages.clear();
                self.context_start = 0;
                self.persist_session()?;
            }
            "/sessions" | "/history" => self.open_chats()?,
            "/rename" => {
                let title = command.trim_start().trim_start_matches("/rename").trim();
                match self.session_id.clone() {
                    Some(id) if !title.is_empty() => {
                        crate::session::rename(&self.workspace, &id, title)?;
                        self.status = format!("Renamed to {title}");
                    }
                    Some(_) => self.status = "Give the new title after /rename".into(),
                    None => self.status = "Send a message first; the chat has no title to change yet".into(),
                }
            }
            "/export" => match self.session_id.clone() {
                Some(id) => {
                    crate::session::export(&self.workspace, &id, None)?;
                    self.status = format!("Exported to .cascade/exports/{id}.md");
                }
                None => self.status = "Send a message first; there is no chat to export yet".into(),
            },
            "/switch-agent" if self.pending.is_none() => self.set_agent(self.permission != "plan")?,
            "/switch-agent" => self.status = "The agent changes after this turn".into(),
            "/sidebar" => {
                self.sidebar = !self.sidebar;
                self.screen = Screen::Chat;
            }
            "/thoughts" => self.toggle_thoughts(),
            "/theme" => {
                let wanted = parts.next().unwrap_or(if self.light { "dark" } else { "light" });
                crate::config::set_theme(&self.workspace, wanted)?;
                self.light = wanted == "light";
                self.status = format!("Theme: {wanted}");
            }
            "/effort" => self.change_setting(1)?,
            "/think-mode" => self.change_setting(2)?,
            "/plan" => self.set_agent(true)?,
            "/build" => self.set_agent(false)?,
            "/permissions" => {
                if let Some(value) = parts.next() {
                    if value == "bypass" {
                        self.screen = Screen::Settings;
                        self.selected = 2;
                        self.status = "Bypass must be confirmed in Settings".into();
                    } else if ["manual", "auto-accept-edits", "plan"].contains(&value) {
                        let mut cfg = crate::config::load(&self.workspace)?;
                        cfg.permissions = match value {
                            "auto-accept-edits" => crate::config::PermissionMode::AutoAcceptEdits,
                            "plan" => crate::config::PermissionMode::Plan,
                            _ => crate::config::PermissionMode::Manual,
                        };
                        crate::config::apply_update(&self.workspace, cfg, false)?;
                        self.permission = value.into();
                    }
                } else {
                    self.screen = Screen::Settings;
                    self.selected = 2;
                }
            }
            "/network" => {
                if let Some(value) = parts.next() {
                    if let Ok(mode) = crate::network::Mode::parse(value) {
                        let domains = crate::network::load(&self.workspace)?.domains;
                        crate::network::update(&self.workspace, mode, domains)?;
                        self.network = network_label(mode).into();
                    }
                } else {
                    self.screen = Screen::Settings;
                    self.selected = 4;
                }
            }
            "/skills" | "/plugins" | "/extensions" => self.open_extensions(),
            "/api" | "/providers" => self.open_providers()?,
            "/help" => self.screen = Screen::Help,
            "/home" => self.screen = Screen::Home,
            "/exit" | "/quit" => self.should_exit = true,
            _ => self.status = format!("Unknown command: {name}"),
        }
        Ok(())
    }

    fn view(&self, f: &mut ratatui::Frame) {
        self.hits.borrow_mut().clear();
        let full = f.area();
        let chat = self.screen == Screen::Chat;
        let body = Rect::new(full.x, full.y, full.width, full.height.saturating_sub(u16::from(!chat)));
        let foot = Rect::new(full.x, full.y + full.height.saturating_sub(1), full.width, 1);
        self.content(f, body);
        if self.screen == Screen::Home {
            let version = concat!(env!("CARGO_PKG_VERSION"), " ");
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(1), Constraint::Length(version.len() as u16)])
                .split(foot);
            f.render_widget(Paragraph::new(Span::styled(format!(" {}", self.workspace.display()), DIM)), cols[0]);
            f.render_widget(Paragraph::new(Span::styled(version, DIM)), cols[1]);
        } else if !chat {
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(format!(" {}  ", self.status), ACCENT),
                    Span::styled("↑↓ select · enter open · / commands · esc home", DIM),
                ])),
                foot,
            );
        }
        // A dialog covers everything under it.
        if self.overlay != Overlay::None {
            self.hits.borrow_mut().clear();
        }
        match self.overlay {
            Overlay::Command => self.command_palette(f),
            Overlay::Settings => self.settings_dialog(f),
            Overlay::None => {}
        }
        if self.light {
            theme::lighten(f.buffer_mut());
        }
    }

    fn content(&self, f: &mut ratatui::Frame, area: Rect) {
        match self.screen {
            Screen::Home => self.home(f, area),
            Screen::Models => self.models(f, area),
            Screen::Chats => self.chats(f, area),
            Screen::Chat => self.chat(f, area),
            Screen::Modes => self.modes(f, area),
            Screen::Settings => self.settings(f, area),
            Screen::Providers => self.providers(f, area),
            Screen::Tools => self.tools(f, area),
            Screen::Help => self.help(f, area),
            Screen::Extensions => self.extensions(f, area),
            Screen::ModeInstructions => self.mode_instructions(f, area),
        }
    }

    fn marker(&self, i: usize) -> &'static str {
        if i == self.selected { "›" } else { " " }
    }

    /// The home screen: a title, the box centred under it, and a tip line. The menu entries
    /// are in the commands dialog (Ctrl-P).
    fn home(&self, f: &mut ratatui::Frame, area: Rect) {
        let width = area.width.saturating_sub(4).clamp(1, 75);
        let x = area.x + area.width.saturating_sub(width) / 2;
        let box_rows = self.box_rows() + BOX_EXTRA;
        let logo = theme::logo();
        let title = if area.width >= theme::LOGO_WIDTH && area.height >= logo.len() as u16 + 1 + box_rows + 2 {
            logo
        } else {
            vec![Line::from(Span::styled("cascade", ACCENT.add_modifier(Modifier::BOLD)))]
        };
        let rows = title.len() as u16;
        let head = rows + 1;
        let y = area.y + area.height.saturating_sub(head + box_rows + 2) / 2;
        // The logo lines are equally wide, so centring each keeps the letters aligned.
        f.render_widget(
            Paragraph::new(title).alignment(Alignment::Center),
            Rect::new(area.x, y, area.width, rows).intersection(area),
        );
        self.prompt(f, Rect::new(x, y + head, width, box_rows).intersection(area));
        let tip =
            Line::from(vec![Span::styled("● Tip  ", ACCENT), Span::styled("Type / for commands and @ for files", DIM)]);
        f.render_widget(
            Paragraph::new(tip).alignment(Alignment::Center),
            Rect::new(area.x, y + head + box_rows + 1, area.width, 1).intersection(area),
        );
    }

    fn models(&self, f: &mut ratatui::Frame, area: Rect) {
        let fallback;
        let hw = match &self.hardware_cache {
            Some(hw) => hw,
            None => {
                fallback = crate::hardware::detect();
                &fallback
            }
        };
        let vram = hw.gpu.as_ref().map(|x| x.vram_free_bytes).unwrap_or(0);
        let ram = hw.ram_available_bytes;
        let items = self
            .visible_models()
            .iter()
            .enumerate()
            .map(|(i, model)| {
                let fit = if vram > 0 && model.bytes <= (vram as f64 * 0.90) as u64 {
                    "VRAM OK"
                } else if model.bytes <= (ram as f64 * 0.88) as u64 {
                    "RAM OK"
                } else {
                    "RAM/VRAM short"
                };
                ListItem::new(format!("{} {:<30} {:>10}  {}", self.marker(i), model.id, fmt_bytes(model.bytes), fit))
            })
            .collect::<Vec<_>>();
        let pages = self.filtered_models().len().div_ceil(MODELS_PER_PAGE).max(1);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(4), Constraint::Length(2)])
            .split(area);
        let search_label =
            if self.model_search { format!("Search / {}", self.input) } else { "Models · / to search".into() };
        f.render_widget(
            Paragraph::new(search_label)
                .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(DIM)),
            chunks[0],
        );
        self.list_hits(chunks[1], items.len());
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title(format!("Models · page {} of {pages}", self.model_page + 1))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            chunks[1],
        );
        f.render_widget(Paragraph::new("← → page  ·  Enter select  ·  / search  ·  Esc back"), chunks[2]);
    }

    fn chats(&self, f: &mut ratatui::Frame, area: Rect) {
        let items = self
            .chats_cache
            .iter()
            .enumerate()
            .map(|(i, x)| {
                ListItem::new(format!(
                    "{} {:<36} {:<10} {}",
                    self.marker(i),
                    x.title,
                    x.mode,
                    x.updated_at.format("%Y-%m-%d %H:%M")
                ))
            })
            .collect::<Vec<_>>();
        self.list_hits(area, items.len());
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title("Recent chats")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            area,
        );
    }

    fn chat(&self, f: &mut ratatui::Frame, area: Rect) {
        let box_rows = self.box_rows() + BOX_EXTRA;
        let area = if self.sidebar && area.width >= SIDEBAR_MIN_WIDTH {
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(40), Constraint::Length(SIDEBAR_WIDTH)])
                .split(area);
            self.sidebar(f, cols[1]);
            cols[0]
        } else {
            area
        };
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(box_rows)])
            .split(area);
        let inner = chunks[0].inner(Margin { horizontal: 2, vertical: 0 });
        let waiting = self.pending.is_some() || self.approval.is_some();
        let live = waiting.then(|| {
            let raw = self.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let clock = self.clock.lock().unwrap_or_else(|e| e.into_inner());
            transcript::Live {
                raw,
                running: self.pending.is_some(),
                thinking: clock.thinking(),
                thought_secs: clock.secs(),
                millis: clock.elapsed().as_millis(),
            }
        });
        let width = usize::from(inner.width);
        let mut text = Vec::new();
        if self.messages.is_empty() && !waiting {
            text.push(Line::from(""));
            text.push(Line::from(Span::styled("   Ask anything, or press / for commands.", DIM)));
        } else {
            let rows = transcript::tail(
                &self.messages,
                live.as_ref(),
                &self.memory,
                width,
                usize::from(inner.height),
                self.scroll,
            );
            for row in rows {
                if matches!(row.kind, transcript::Kind::Header | transcript::Kind::Output) {
                    let y = inner.y + text.len() as u16;
                    self.hits.borrow_mut().push((Rect::new(inner.x, y, inner.width, 1), Hit::Thoughts));
                }
                text.push(transcript_line(row, width, self.agent().1));
            }
        }
        f.render_widget(Paragraph::new(text), inner);
        self.prompt(f, chunks[1]);
    }

    /// The primary agent's name and the color of its bar: gray for plan (reads only), white for build.
    fn agent(&self) -> (&'static str, Style) {
        if self.permission == "plan" { ("Plan", Style::new().fg(Color::Gray)) } else { ("Build", ACCENT) }
    }

    /// Rows the box needs: one per line typed, at least one, at most eight.
    fn box_rows(&self) -> u16 {
        (self.input.lines().count().max(1) + usize::from(self.input.ends_with('\n'))).clamp(1, 8) as u16
    }

    /// The example shown in the empty box, changing with the number of chats.
    fn placeholder(&self) -> String {
        format!("Ask anything… \"{}\"", PLACEHOLDERS[self.chats_cache.len() % PLACEHOLDERS.len()])
    }

    /// The box to type in: a panel behind a bar in the agent's color holding the text and the
    /// agent and model, a half-block lower edge, a line of hints, and the commands for a `/` in progress above it.
    fn prompt(&self, f: &mut ratatui::Frame, area: Rect) {
        let part = |y: u16, height: u16| Rect::new(area.x, area.y + y, area.width, height).intersection(area);
        let box_area = part(0, area.height.saturating_sub(2));
        let edge_area = part(box_area.height, 1);
        let hint_area = part(box_area.height + 1, 1);
        // The text, wrapped by hand so the cursor lands where it should.
        let inner = box_area.width.saturating_sub(5).max(1) as usize;
        let (mut rows, mut row, mut col, mut at) = (vec![String::new()], 0usize, 0usize, 0usize);
        let mut cursor = (0u16, 0u16);
        for ch in self.input.chars().chain(std::iter::once('\0')) {
            if at == self.cursor {
                cursor = (col as u16, row as u16);
            }
            at += 1;
            if ch == '\0' {
                break;
            }
            if ch == '\n' || col >= inner {
                rows.push(String::new());
                row += 1;
                col = 0;
                if ch == '\n' {
                    continue;
                }
            }
            rows[row].push(ch);
            col += 1;
        }
        let lines: Vec<Line> = if self.input.is_empty() {
            vec![Line::from(Span::styled(self.placeholder(), DIM))]
        } else {
            rows.into_iter().map(Line::from).collect()
        };
        let (agent, agent_style) = self.agent();
        let text_rows = box_area.height.saturating_sub(3).max(1);
        let top = (row as u16 + 1).saturating_sub(text_rows);
        let bar = Block::default()
            .borders(Borders::LEFT)
            .border_type(BorderType::Thick)
            .border_style(agent_style)
            .style(Style::new().bg(PANEL));
        f.render_widget(bar, box_area);
        let text_area = Rect::new(box_area.x + 3, box_area.y + 1, box_area.width.saturating_sub(4), text_rows)
            .intersection(box_area);
        f.render_widget(Paragraph::new(lines).scroll((top, 0)), text_area);
        let meta = Rect::new(text_area.x, box_area.y + box_area.height.saturating_sub(1), text_area.width, 1)
            .intersection(box_area);
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(agent, agent_style.add_modifier(Modifier::BOLD)),
                Span::styled(" · ", DIM),
                Span::styled(self.model.clone(), Style::new().fg(Color::White)),
                Span::styled(format!(" · {}", self.effort), DIM),
            ])),
            meta,
        );
        self.hits.borrow_mut().push((Rect::new(meta.x, meta.y, (agent.len() as u16).min(meta.width), 1), Hit::Agent));
        if edge_area.width > 0 {
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("╹", agent_style),
                    Span::styled("▀".repeat(usize::from(edge_area.width - 1)), Style::new().fg(PANEL)),
                ])),
                edge_area,
            );
        }
        let key = |k: &'static str, what: &'static str| {
            [Span::styled(k, Style::new().fg(Color::White)), Span::styled(what, DIM)]
        };
        let right: Vec<Span> = [key("tab", " agents  "), key("ctrl+p", " commands ")].concat();
        let right = Line::from(right);
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(1), Constraint::Length(right.width() as u16)])
            .split(hint_area);
        let status = if self.status == "Ready" { "" } else { self.status.as_str() };
        let left = if self.pending.is_some() {
            let millis = self.clock.lock().unwrap_or_else(|e| e.into_inner()).elapsed().as_millis();
            Line::from(
                [
                    &[Span::styled(format!(" {} ", transcript::spinner(millis)), ACCENT)][..],
                    &key("esc", " interrupt  "),
                    &[Span::styled(status, DIM)],
                ]
                .concat(),
            )
        } else {
            Line::from(Span::styled(format!(" {status}"), DIM))
        };
        f.render_widget(Paragraph::new(left), cols[0]);
        f.render_widget(Paragraph::new(right), cols[1]);
        let list = self.suggestions();
        if !list.is_empty() {
            let height = list.len() as u16;
            let rect = Rect::new(box_area.x, box_area.y.saturating_sub(height), box_area.width, height);
            let pick = self.suggest.min(list.len() - 1);
            let items: Vec<Line> = list
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let style = if i == pick { PICK } else { Style::new().fg(Color::White) };
                    Line::from(Span::styled(format!(" {c}"), style))
                })
                .collect();
            self.hits.borrow_mut().extend(
                (0..height).map(|i| (Rect::new(rect.x, rect.y + i, rect.width, 1), Hit::Suggestion(usize::from(i)))),
            );
            f.render_widget(Clear, rect);
            f.render_widget(Paragraph::new(items).style(Style::new().bg(PANEL)), rect);
        }
        if self.approval.is_none() {
            f.set_cursor_position((text_area.x + cursor.0, text_area.y + cursor.1.saturating_sub(top)));
        }
    }

    /// The chat's title, or "New chat" until it has one in the list.
    fn session_title(&self) -> &str {
        self.session_id
            .as_ref()
            .and_then(|id| self.chats_cache.iter().find(|c| &c.id == id))
            .map_or("New chat", |c| c.title.as_str())
    }

    /// The side panel of a chat on wide terminals: its title, the agent and its settings, and where it runs.
    fn sidebar(&self, f: &mut ratatui::Frame, area: Rect) {
        let title = self.session_title();
        let head = |text: &str| Line::from(Span::styled(text.to_string(), ACCENT.add_modifier(Modifier::BOLD)));
        let agent = if self.permission == "plan" { "plan" } else { "build" };
        let lines = vec![
            Line::from(Span::styled(title.to_string(), Style::default().add_modifier(Modifier::BOLD))),
            Line::from(Span::styled(format!("{} messages", self.messages.len()), DIM)),
            Line::from(""),
            head("Agent"),
            Line::from(format!("{agent} · {}", self.mode)),
            Line::from(Span::styled(format!("effort {} · thinking {}", self.effort, self.thinking), DIM)),
            Line::from(""),
            head("Permissions"),
            Line::from(self.permission.clone()),
            Line::from(Span::styled(format!("network {}", self.network), DIM)),
            Line::from(""),
            head("Model"),
            Line::from(self.model.clone()),
            Line::from(""),
            head("Directory"),
            Line::from(Span::styled(self.workspace.display().to_string(), DIM)),
        ];
        f.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(Block::default().borders(Borders::LEFT).border_style(DIM).padding(Padding::horizontal(1))),
            area,
        );
    }

    fn modes(&self, f: &mut ratatui::Frame, area: Rect) {
        let items = MODES
            .iter()
            .enumerate()
            .map(|(i, mode)| {
                let description = self
                    .skills_cache
                    .iter()
                    .find(|s| s.builtin && s.mode == *mode)
                    .map_or("Built-in mode", |s| s.description.as_str());
                ListItem::new(format!("{} {:<14} {}", self.marker(i), mode, description))
            })
            .collect::<Vec<_>>();
        self.list_hits(area, items.len());
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title("Modes · chat / code / cowork / design / research / debug / review / ultra")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            area,
        );
    }

    fn settings(&self, f: &mut ratatui::Frame, area: Rect) {
        let values = [
            format!("Effort        {}", self.effort),
            format!("Thinking      {}", self.thinking),
            format!("Permissions   {}", self.permission),
            format!("Auto-compact  {}", if self.autocompact { "on" } else { "off" }),
            format!("Network       {}", self.network),
            format!("Mode instructions  {}", self.mode),
            "Tools         Open settings".into(),
        ];
        let items = values
            .iter()
            .enumerate()
            .map(|(i, x)| ListItem::new(format!("{} {}", self.marker(i), x)))
            .collect::<Vec<_>>();
        self.list_hits(area, items.len());
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title("Settings")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            area,
        );
    }

    fn providers(&self, f: &mut ratatui::Frame, area: Rect) {
        let items = self
            .providers_cache
            .iter()
            .enumerate()
            .map(|(i, (id, model))| {
                ListItem::new(format!("{} {:<24} {}", self.marker(i), id, model.as_deref().unwrap_or("no model")))
            })
            .collect::<Vec<_>>();
        let body = if items.is_empty() {
            List::new(vec![ListItem::new("No providers configured. Use `cascade api add` to connect an API.")])
        } else {
            List::new(items)
        };
        self.list_hits(area, self.providers_cache.len());
        f.render_widget(
            body.block(
                Block::default()
                    .title("Connected APIs")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            area,
        );
    }

    fn mode_instructions(&self, f: &mut ratatui::Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(5)])
            .split(area);
        let body = Paragraph::new(self.mode_instruction_input.as_str())
            .block(
                Block::default()
                    .title(format!("{} instructions", self.mode))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            )
            .wrap(Wrap { trim: false });
        f.render_widget(body, chunks[0]);
        let footer =
            Paragraph::new("Edit mode instructions · Shift+Enter newline · Enter save · Ctrl-R reset · Esc cancel")
                .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(DIM));
        f.render_widget(footer, chunks[1]);
    }

    fn extensions(&self, f: &mut ratatui::Frame, area: Rect) {
        let items = self
            .plugins_cache
            .iter()
            .enumerate()
            .map(|(i, plugin)| {
                let origin = if plugin.builtin { "builtin" } else { "custom" };
                ListItem::new(format!(
                    "{} {:<18} {:<8} {} · {} tools",
                    self.marker(i),
                    plugin.name,
                    origin,
                    plugin.description,
                    plugin.tools.len()
                ))
            })
            .collect::<Vec<_>>();
        self.list_hits(area, items.len());
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title("Skills & plugins")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            area,
        );
    }

    fn tools(&self, f: &mut ratatui::Frame, area: Rect) {
        let items = TOOLS
            .iter()
            .enumerate()
            .map(|(i, x)| ListItem::new(format!("{} {}", self.marker(i), x)))
            .collect::<Vec<_>>();
        self.list_hits(area, items.len());
        f.render_widget(
            List::new(items).block(
                Block::default()
                    .title("Built-in tools · policy controlled")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(DIM),
            ),
            area,
        );
    }

    fn help(&self, f: &mut ratatui::Frame, area: Rect) {
        let text = [
            "Cascade is interface-first. Use the menus for normal work.",
            "",
            "↑ ↓   navigate",
            "Enter open/select",
            "/     command palette (search on the models screen)",
            "m     models",
            "c     chats",
            "s     settings",
            "?     help",
            "Esc   back/home",
            "Ctrl-P commands · Ctrl-B sidebar · Ctrl-T thoughts",
            "Mouse: click rows and commands, wheel scrolls, Shift+drag selects text",
            "Ctrl-C exit",
            "",
            "Modes: chat, code, cowork, design, research, debug, review, ultra",
        ]
        .join("\n");
        f.render_widget(
            Paragraph::new(text)
                .block(
                    Block::default()
                        .title("Help")
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(DIM),
                )
                .wrap(Wrap { trim: false }),
            area,
        );
    }

    fn command_palette(&self, f: &mut ratatui::Frame) {
        let (mut rows, mut section, mut picked, mut item) = (Vec::new(), "", 0, 0);
        for entry in palette::entries(&self.query, BUILTIN_COMMANDS, &self.prompt_commands) {
            if entry.section != section {
                if !section.is_empty() {
                    rows.push(Row::Gap);
                }
                section = entry.section;
                rows.push(Row::Head(section));
            }
            if item == self.selected {
                picked = rows.len();
            }
            item += 1;
            rows.push(Row::Item(entry.label, entry.key.to_string()));
        }
        // The window of rows that fits, moving with the pick.
        let visible = usize::from(f.area().height.saturating_sub(8)).clamp(3, 24);
        let start = picked.saturating_sub(visible - 1);
        let above = rows[..start].iter().filter(|r| matches!(r, Row::Item(..))).count();
        let window: Vec<Row> = rows.into_iter().skip(start).take(visible).collect();
        let title = if self.query.is_empty() { "Commands".to_string() } else { format!("Search: {}", self.query) };
        let drawn =
            dialog(f, &title, "esc", &window, self.selected.saturating_sub(above), "↵ run · ↑↓ select · esc close");
        self.hits.borrow_mut().extend(drawn.into_iter().map(|(rect, i)| (rect, Hit::Row(above + i))));
    }

    fn settings_dialog(&self, f: &mut ratatui::Frame) {
        let rows = vec![
            Row::Head("Agent"),
            Row::Item("Permissions".into(), self.permission.clone()),
            Row::Item("Effort".into(), self.effort.clone()),
            Row::Item("Thinking".into(), self.thinking.clone()),
            Row::Item("Network".into(), self.network.clone()),
            Row::Gap,
            Row::Head("Session"),
            Row::Item("Sidebar".into(), if self.sidebar { "show" } else { "hide" }.into()),
        ];
        let drawn = dialog(f, "Settings", "esc", &rows, self.selected, "↵ change · ↑↓ select · esc close");
        self.hits.borrow_mut().extend(drawn.into_iter().map(|(rect, i)| (rect, Hit::Row(i))));
    }
}

/// One line of a dialog: a gap, a section heading, or a row with a label and a value on the right.
enum Row {
    Gap,
    Head(&'static str),
    Item(String, String),
}

/// A centred panel in the menu look: a bold title with a hint on the right, rows, the picked row in peach and a
/// footer line. `picked` counts the `Item` rows only.
fn dialog(
    f: &mut ratatui::Frame,
    title: &str,
    hint: &str,
    rows: &[Row],
    picked: usize,
    footer: &str,
) -> Vec<(Rect, usize)> {
    let mut drawn = Vec::new();
    let screen = f.area();
    let width = 60.min(screen.width.saturating_sub(4));
    let height = (rows.len() as u16 + 6).min(screen.height);
    let area = Rect::new(screen.x + (screen.width - width) / 2, screen.y + (screen.height - height) / 3, width, height);
    f.render_widget(Clear, area);
    f.render_widget(Block::default().style(Style::new().bg(PANEL)), area);
    let inner = area.inner(Margin { horizontal: 2, vertical: 1 });
    let mut constraints = vec![Constraint::Length(1), Constraint::Length(1)];
    constraints.extend(rows.iter().map(|_| Constraint::Length(1)));
    constraints.push(Constraint::Min(0));
    constraints.push(Constraint::Length(1));
    let parts = Layout::default().direction(Direction::Vertical).constraints(constraints).split(inner);
    let head = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(1), Constraint::Length(hint.len() as u16)])
        .split(parts[0]);
    f.render_widget(Paragraph::new(Span::styled(title, Style::default().add_modifier(Modifier::BOLD))), head[0]);
    f.render_widget(Paragraph::new(Span::styled(hint, DIM)).alignment(Alignment::Right), head[1]);
    let full = inner.width as usize;
    let mut item = 0;
    for (i, row) in rows.iter().enumerate() {
        let line = match row {
            Row::Gap => Line::from(""),
            Row::Head(name) => Line::from(Span::styled(*name, HEAD)),
            Row::Item(label, value) => {
                let on = item == picked;
                drawn.push((parts[2 + i], item));
                item += 1;
                let pad = full.saturating_sub(value.chars().count()).max(1);
                let text = format!("{:<w$}{}", label, value, w = pad);
                if on { Line::from(Span::styled(text, PICK)) } else { Line::from(text) }
            }
        };
        f.render_widget(Paragraph::new(line), parts[2 + i]);
    }
    f.render_widget(Paragraph::new(Span::styled(footer, DIM)), parts[parts.len() - 1]);
    drawn
}

/// A transcript row in its look: your block with a bar and a panel behind it, everything else indented under it.
fn transcript_line(row: transcript::Row, width: usize, agent: Style) -> Line<'static> {
    use transcript::Kind;
    let gray = Style::new().fg(Color::Gray);
    let plain = |style: Style| Line::from(vec![Span::raw("   "), Span::styled(row.text.clone(), style)]);
    match row.kind {
        Kind::Blank => Line::from(""),
        Kind::User => {
            let pad = width.saturating_sub(3);
            Line::from(vec![
                Span::styled("┃", agent),
                Span::styled(format!("  {:<pad$}", row.text), Style::new().fg(Color::White).bg(PANEL)),
            ])
        }
        Kind::Text => plain(Style::new()),
        Kind::Header | Kind::Tool => plain(gray),
        Kind::Reasoning | Kind::Output => Line::from(vec![Span::styled("   │ ", DIM), Span::styled(row.text, DIM)]),
        Kind::Failed => plain(Style::new().fg(Color::Red)),
        Kind::Working => plain(ACCENT),
        Kind::Footer => Line::from(vec![Span::styled("   ▣ ", agent), Span::styled(row.text, DIM)]),
    }
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / (1 << 20) as f64)
    } else {
        format!("{} B", bytes)
    }
}
