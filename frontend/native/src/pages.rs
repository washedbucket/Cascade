//! This file holds the static layout of the native screens. Each screen is a title and a list of cards, and the file knows the screens for search, the lookout view, the hub, the library, creation, training, code, routines, artifacts, maps and the more menu. Each card becomes one tile of the screen.
//!
//!
//! - `Card` and `Screen`: the data for one card and one screen.
//! - `card(title, text)`: a constructor for a card, usable in constant definitions.
//! - `SEARCH`, `LOOKOUT`, `HUB`, `LIBRARY`, `CREATE`, `TRAIN`, `CODE`, `ROUTINES`, `ARTIFACTS`, `MAPS`, `MORE`: the screens.
//! - `screen(name)`: returns the screen with a given name.
//! - `tile(card, i)`: draws one card.
//! - `view(name)`: builds the view of a named screen, or nothing when the name is unknown.

use super::*;

struct Card {
    title: &'static str,
    text: &'static str,
    action: Option<(&'static str, Page)>,
}

struct Screen {
    title: &'static str,
    lede: &'static str,
    cards: &'static [Card],
}

const fn card(title: &'static str, text: &'static str) -> Card {
    Card { title, text, action: None }
}

const SEARCH: Screen = Screen {
    title: "Cascade Search",
    lede: "Private web search with its own blocker; it runs inside the app and keeps nothing online.",
    cards: &[
        card("Search the web", "Only your search words are sent, and every request follows your network rules."),
        card("Discover", "News and stories found through private search. Nothing is fetched until you ask."),
    ],
};

const LOOKOUT: Screen = Screen {
    title: "Lookout",
    lede: "Reads the sources you choose every few hours and tells you what needs your attention. Nothing runs until you approve it.",
    cards: &[
        card("Sources", "Pick the folders, feeds and chats Lookout may read."),
        card("Needs your attention", "Nothing yet. Add a source to begin."),
    ],
};

const HUB: Screen = Screen {
    title: "Model hub",
    lede: "Discover and download models, or open the ones already on this computer.",
    cards: &[
        card("On this computer", "Models you have downloaded or imported."),
        card("Discover", "Browse models and download them with a resumable transfer."),
        card("Model Arena", "Ask two models the same thing side by side."),
    ],
};

const LIBRARY: Screen = Screen {
    title: "Library",
    lede: "Your downloaded models, adapters and datasets, with what each one uses on disk.",
    cards: &[
        card("Models", "Nothing downloaded yet."),
        card("Adapters", "Trained adapters appear here."),
        card("Datasets", "Training sets made from your files appear here."),
    ],
};

const CREATE: Screen = Screen {
    title: "Cascade Studio",
    lede: "Photo, video, audio, 3D, design and office apps, with local AI.",
    cards: &[
        card("Photo", "Edit and generate images."),
        card("Video", "Cut, caption and render video."),
        card("Audio", "Record, clean and mix sound."),
        card("3D", "Model and render scenes."),
        card("Design", "Layouts, posters and slides."),
        card("Office", "Documents, sheets and decks."),
    ],
};

const TRAIN: Screen = Screen {
    title: "Train",
    lede: "Configure and start training: pick a model, a dataset and the parameters.",
    cards: &[
        card("Model", "Language models and other bases."),
        card("Dataset", "Turn PDFs, Word, Excel, CSV, JSON, Markdown and text into a training set."),
        card("Parameters", "Learning rate, epochs, batch size and adapter rank."),
        card("Export", "Save a model for llama.cpp, LM Studio, Ollama, vLLM or Transformers."),
    ],
};

const CODE: Screen = Screen {
    title: "Code",
    lede: "Work on a folder with the assistant: files, a terminal, source control and a code graph.",
    cards: &[
        card("Open a folder", "Pick a workspace to index and edit."),
        card("Source control", "Changes, branches and history."),
        card(
            "Code graph",
            "Symbols, calls and files, indexed on this computer so the assistant reads the right code first.",
        ),
        card("Sandboxes", "Containers on MiniS, Cascade's own runtime."),
    ],
};

const ROUTINES: Screen = Screen {
    title: "Routines",
    lede: "Tasks Cascade runs on a schedule or when something happens. Risky steps still wait for your approval.",
    cards: &[card("No routines yet", "Create one to run a prompt every morning, or when a file changes.")],
};

const ARTIFACTS: Screen = Screen {
    title: "Artifacts",
    lede: "Pages, apps and files the assistant made for you, kept on this computer.",
    cards: &[card("Nothing here yet", "Ask for a page or a small app and it shows up here.")],
};

const MAPS: Screen = Screen {
    title: "Maps",
    lede: "OpenStreetMap on this computer. Searching, drawing and routing all happen here; nothing is sent anywhere.",
    cards: &[
        card("Regions", "Download a region to use maps offline."),
        card("Routing", "Directions on the roads you downloaded."),
    ],
};

const MORE: Screen = Screen {
    title: "More",
    lede: "Everything else Cascade can do.",
    cards: &[
        card("Notebooks", "Collections of your own sources. Answers come only from the sources you turn on."),
        card("Finance", "Markets, your watchlist, crypto and currencies. This is information, not investment advice."),
        card("Health", "Conditions, medicines and research from trusted public sources."),
        card("Academic", "Search scholarly papers from OpenAlex and arXiv."),
        card("Patents", "Search patents and applications worldwide."),
        card("Extensions", "MCP servers, your own skills and plugins."),
        card("Flows", "Multi-step automations under your network rules and sandbox."),
        card("Safety", "Undo what the assistant changed and read every action it took."),
        card("Firewall", "Choose what each part of Cascade may connect to."),
        card("Helpers", "Agents that work in the background and report back."),
        card("Scrapbox", "Linked pages with [[links]] and #tags, sealed on this computer."),
        card("Mods", "Declarative cascade-mod.toml files that add layouts, themes and prompt fragments."),
    ],
};

fn screen(name: &str) -> Option<&'static Screen> {
    Some(match name {
        "Search" => &SEARCH,
        "Lookout" => &LOOKOUT,
        "Model hub" | "Models" => &HUB,
        "Library" => &LIBRARY,
        "Create" => &CREATE,
        "Train" => &TRAIN,
        "Code" => &CODE,
        "Routines" => &ROUTINES,
        "Artifacts" => &ARTIFACTS,
        "Maps" => &MAPS,
        "More" => &MORE,
        _ => return None,
    })
}

fn tile(c: &Card, i: usize) -> Div<State> {
    let mut d = div()
        .key(&format!("card:{}:{i}", c.title))
        .column()
        .gap(6.0)
        .grow()
        .width(Length::Px(0.0))
        .padding(Edges::all(16.0))
        .radius(14.0)
        .border(1.0, Color::hex(LINE))
        .background(Color::hex(COMPOSER))
        .hover_background(Color::hex(HOVER))
        .child(t(c.title, 15.0, TEXT, W::Semi))
        .child(t(c.text, 13.0, TEXT3, W::Regular));
    if let Some((label, to)) = c.action {
        d = d.child(button(&format!("card-go:{i}"), label, false).on_click(move |s: &mut State| s.go(to)));
    }
    d
}

pub(crate) fn view(name: &str) -> Option<Div<State>> {
    let sc = screen(name)?;
    let per = if compact() { 1 } else { 3 };
    let mut grid = div().column().gap(12.0).width(Length::Fraction(1.0));
    for (r, chunk) in sc.cards.chunks(per).enumerate() {
        let mut row = div().row().gap(12.0).width(Length::Fraction(1.0));
        for (j, c) in chunk.iter().enumerate() {
            row = row.child(tile(c, r * per + j));
        }
        for _ in chunk.len()..per {
            row = row.child(div().grow().width(Length::Px(0.0)));
        }
        grid = grid.child(row);
    }
    let body =
        div().column().width(Length::Fraction(1.0)).max_width(980.0).child(page_head(sc.title, sc.lede)).child(grid);
    Some(div().column().align_items(Align::Center).grow().padding(edges(36.0, 24.0, 60.0, 24.0)).child(body))
}
