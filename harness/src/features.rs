//! Feature switches: every optional part of Cascade grouped by area, with dependencies between them, turned on and off
//! per workspace and checked before a feature runs.

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Tools,
    Search,
    Browser,
    Automation,
    Connectors,
    Media,
    Privacy,
    Developer,
}

#[derive(Debug, Clone, Serialize)]
pub struct Feature {
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub description: &'static str,
    pub default: bool,
    pub requires: &'static [&'static str],
    pub sends_data: bool,
}

pub const FEATURES: &[Feature] = &[
    Feature {
        id: "memory.neural",
        name: "Memory network",
        group: Group::Tools,
        description: "A small neural network on this computer learns which memories help: it finds memories by meaning, links memories used together, learns from every answer and ranks browser suggestions from what you read before.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.web_index",
        name: "Local web index",
        group: Group::Tools,
        description: "Keeps the pages the assistant reads in a small encrypted index on this computer and answers later questions from it first; crawl sites into it with cascade index crawl.",
        default: true,
        requires: &["tool.web_search"],
        sends_data: false,
    },
    Feature {
        id: "tool.web_search",
        name: "Web search for the assistant",
        group: Group::Tools,
        description: "Lets the assistant search and read web pages, always through the network policy.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "tool.browser",
        name: "Browser control",
        group: Group::Tools,
        description: "Lets the assistant open pages in a visible, private Cascade browser window, read them, click and type. Every page follows the network policy, you can watch and take over, and passwords and verifications stay with you.",
        default: true,
        requires: &["browser.ai"],
        sends_data: true,
    },
    Feature {
        id: "tool.files",
        name: "Workspace files",
        group: Group::Tools,
        description: "Lets the assistant read and edit files in the open workspace.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.memory",
        name: "Memory",
        group: Group::Tools,
        description: "Remembers useful facts across chats.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.documents",
        name: "Documents",
        group: Group::Tools,
        description: "Reads PDFs and other documents you attach.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.artifacts",
        name: "Artifacts",
        group: Group::Tools,
        description: "Lets chats create pages, code and diagrams you can open later.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.computer",
        name: "Computer use",
        group: Group::Tools,
        description: "Lets the assistant see this computer's main screen and use the mouse and keyboard in chat and cowork. Off by default. A chat model that runs off this computer sees screenshots only after you allow it, manual mode asks before every click and keystroke, Cascade's own window is off limits, and moving the mouse to the top-left corner stops it.",
        default: false,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "tool.mesh_build",
        name: "3D building",
        group: Group::Tools,
        description: "Lets the chat model build 3D models from shapes, rig and animate any model in the chat on this computer, and keep them with the chat. Nothing is sent to a 3D service; drawing textures uses your provider's image model and asks first in manual mode.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.code_graph",
        name: "Code map",
        group: Group::Tools,
        description: "Builds a local map of the functions and types in the workspace so the assistant finds code without searching blind. Nothing leaves this computer.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "assistant.base_prompt",
        name: "Cascade house prompt",
        group: Group::Tools,
        description: "Gives every model the same short guide on tone, honesty, formatting and untrusted content.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "assistant.project_notes",
        name: "Project notes",
        group: Group::Tools,
        description: "Reads CASCADE.md from the workspace root into every chat there, so the assistant knows how the project builds and what to avoid. /init writes it.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "assistant.project_memory",
        name: "Project memory",
        group: Group::Tools,
        description: "Keeps notes (plans, decisions, to-dos, gotchas) and a knowledge graph of each project outside its code, and gives every chat there a short brief of them, so nothing is lost after /clear or /compact.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "assistant.widgets",
        name: "Interactive answers",
        group: Group::Tools,
        description: "Lets the assistant answer with flashcards, quizzes, multiple-choice questions, checklists and schedulable tasks that you use right in the chat.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "assistant.methods",
        name: "Working methods",
        group: Group::Tools,
        description: "Adds a short working method when a message calls for one: shaping an idea, planning, test-first work, root-cause debugging, verifying before saying done and careful review. The method commands are in the method plugin.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "assistant.taste",
        name: "Taste",
        group: Group::Tools,
        description: "Adds craft guidance when you ask for interfaces, pages, games or writing, so results feel designed instead of generic.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.lazy_guides",
        name: "Load tool guides when needed",
        group: Group::Tools,
        description: "Keeps only a short list of the assistant's tools in every message and loads a tool's full guide the first time it is used. Shorter prompts start faster and leave more room on small models; one extra step the first time a tool is used. Off: every guide is in every message.",
        default: false,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "tool.subagents",
        name: "Subagents",
        group: Group::Tools,
        description: "Lets the assistant hand parts of a task to other local or API models.",
        default: false,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "search.se",
        name: "SE search",
        group: Group::Search,
        description: "The built-in private metasearch engine.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "search.ai_overview",
        name: "AI overview",
        group: Group::Search,
        description: "A short AI answer above search results. Turned off automatically while the assistant searches.",
        default: true,
        requires: &["search.se"],
        sends_data: true,
    },
    Feature {
        id: "search.lens",
        name: "Image lens",
        group: Group::Search,
        description: "Removes photo metadata, then searches the clean copy after you confirm.",
        default: true,
        requires: &["search.se"],
        sends_data: true,
    },
    Feature {
        id: "search.maps",
        name: "Maps and routes",
        group: Group::Search,
        description: "OpenStreetMap places, routes and routes you draw.",
        default: true,
        requires: &["search.se"],
        sends_data: true,
    },
    Feature {
        id: "explore.finance",
        name: "Finance",
        group: Group::Search,
        description: "Market prices and charts from Yahoo Finance, crypto from CoinGecko and exchange rates from the European Central Bank through Frankfurter. Only when you open or search the Finance page.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "explore.health",
        name: "Health",
        group: Group::Search,
        description: "Health topics from MedlinePlus, medicine labels from openFDA and research from Europe PMC. Only your search words are sent.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "explore.academic",
        name: "Academic",
        group: Group::Search,
        description: "Papers from OpenAlex and arXiv. Only your search words are sent.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "explore.patents",
        name: "Patents",
        group: Group::Search,
        description: "Patent search through Google Patents. Only your search words are sent.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "browser.ai",
        name: "AI in the browser",
        group: Group::Browser,
        description: "Research and page help from the assistant. Off means a plain private browser.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "browser.blocker",
        name: "Ad, tracker and phishing blocker",
        group: Group::Browser,
        description: "Blocks requests with the enabled filter lists.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "browser.devtools",
        name: "Developer tools",
        group: Group::Browser,
        description: "Inspect elements, styles, network, console and storage.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "automation.routines",
        name: "Routines",
        group: Group::Automation,
        description: "Runs saved routines on schedules and events while Cascade is open.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "automation.lookout",
        name: "Lookout",
        group: Group::Automation,
        description: "Reads the sources you choose every few hours and tells you what needs your attention; suggested actions run only when you approve them.",
        default: false,
        requires: &["connectors"],
        sends_data: true,
    },
    Feature {
        id: "automation.tags",
        name: "Tags",
        group: Group::Automation,
        description: "Answers when people tag your bot in the Slack channels or Telegram chats you choose.",
        default: false,
        requires: &["connectors"],
        sends_data: true,
    },
    Feature {
        id: "automation.flows",
        name: "Automations",
        group: Group::Automation,
        description: "Runs node based automations.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "gateway",
        name: "Local API gateway",
        group: Group::Connectors,
        description: "Lets other apps on this computer use your models with a Cascade key after you approve each app.",
        default: false,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "connectors",
        name: "Connectors",
        group: Group::Connectors,
        description: "Lets the assistant use services you connect, one granted tool at a time.",
        default: true,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "media.voice",
        name: "Voice",
        group: Group::Media,
        description: "Read answers aloud and talk to the assistant.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "media.generation",
        name: "Image, audio and chart tools",
        group: Group::Media,
        description: "Creates charts, images and sounds.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "app.updates",
        name: "Update checks",
        group: Group::Privacy,
        description: "Checks your chosen update address for signed new versions once when Cascade opens, and when you ask. Off means Cascade never looks for updates.",
        default: false,
        requires: &[],
        sends_data: true,
    },
    Feature {
        id: "privacy.scrapbox_ideas",
        name: "Keep ideas from deleted chats and projects",
        group: Group::Privacy,
        description: "When you delete a chat or a project, your own prompts (or the project's description, instructions and file names) are kept as a page in the encrypted local scrapbox and shown on the Ideas page. Answers and file contents are not kept.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "privacy.history",
        name: "Search history",
        group: Group::Privacy,
        description: "Keeps an encrypted local history to suggest similar searches.",
        default: true,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "developer.mode",
        name: "Developer mode",
        group: Group::Developer,
        description: "Edit instructions, plugins and skills directly.",
        default: false,
        requires: &[],
        sends_data: false,
    },
    Feature {
        id: "developer.mods",
        name: "Engine mods",
        group: Group::Developer,
        description: "Loads declarative cascade-mod.toml files that teach the engine new model layouts and add themes and prompt fragments. Mods never run code and never get permissions.",
        default: false,
        requires: &["developer.mode"],
        sends_data: false,
    },
    Feature {
        id: "developer.debug_log",
        name: "Debug log",
        group: Group::Developer,
        description: "Writes a redacted local log for troubleshooting. Off unless you turn it on.",
        default: false,
        requires: &["developer.mode"],
        sends_data: false,
    },
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    overrides: BTreeMap<String, bool>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("features.json")
}

static MEMO: crate::config::FileMemo<State> = crate::config::FileMemo::new();

fn load(workspace: &Path) -> State {
    let file = path(workspace);
    MEMO.get(&file, || std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
}

fn valid_dynamic(id: &str) -> bool {
    let Some((kind, name)) = id.split_once('.') else { return false };
    matches!(kind, "skill" | "plugin" | "connector" | "mod") && crate::skills::valid_name(name)
}

pub fn feature(id: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|f| f.id == id)
}

fn raw(state: &State, id: &str) -> bool {
    match state.overrides.get(id) {
        Some(value) => *value,
        None => crate::profile::feature_default(id).unwrap_or_else(|| feature(id).map(|f| f.default).unwrap_or(true)),
    }
}

/// Every built-in feature id with its name, for profiles.
pub fn list_all() -> Vec<(&'static str, &'static str)> {
    FEATURES.iter().map(|f| (f.id, f.name)).collect()
}

pub fn enabled(workspace: &Path, id: &str) -> bool {
    let state = load(workspace);
    let mut stack = vec![id];
    let mut seen = 0;
    while let Some(current) = stack.pop() {
        seen += 1;
        if seen > 16 || !raw(&state, current) {
            return false;
        }
        if let Some(f) = feature(current) {
            stack.extend(f.requires.iter().copied());
        }
    }
    true
}

pub fn require(workspace: &Path, id: &str) -> Result<()> {
    if !enabled(workspace, id) {
        let name = feature(id).map(|f| f.name).unwrap_or(id);
        bail!("{name} is turned off in the Tools panel");
    }
    Ok(())
}

pub fn set(workspace: &Path, id: &str, on: bool) -> Result<()> {
    ensure!(feature(id).is_some() || valid_dynamic(id), "unknown feature {id}");
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load(workspace);
    match feature(id) {
        Some(f) if f.default == on => {
            state.overrides.remove(id);
        }
        _ => {
            state.overrides.insert(id.to_string(), on);
        }
    }
    std::fs::create_dir_all(workspace.join(".cascade"))?;
    MEMO.forget(&path(workspace));
    crate::config::write_atomic(&path(workspace), &serde_json::to_vec_pretty(&state)?)
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub feature: Feature,
    pub on: bool,
    pub effective: bool,
}

pub fn list(workspace: &Path) -> Vec<Entry> {
    let state = load(workspace);
    // Release builds have no debug log, so its switch is not offered there.
    FEATURES
        .iter()
        .filter(|f| cfg!(debug_assertions) || f.id != "developer.debug_log")
        .map(|f| Entry { feature: f.clone(), on: raw(&state, f.id), effective: enabled(workspace, f.id) })
        .collect()
}

pub fn reset(workspace: &Path) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = path(workspace);
    if file.exists() {
        std::fs::remove_file(file)?;
    }
    Ok(())
}
