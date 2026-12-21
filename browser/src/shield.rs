//! Cascade's page shield, run in every frame before the page's own script: element hiding from the filter lists
//! (uBlock's cosmetic filters) and fingerprint noise. __SEED__ is a secret made once per app run; mixed with the site's
//! origin it gives each site its own stable noise for the session, so sites cannot link visits by fingerprint.
//!
//! wrap(Function.prototype, "toString", original => function () { return original.call(natives.get(this) || this); });:
//! Wrapped functions still read as native code.
//!
//! const same = (obj, key, value) => { try { Object.defineProperty(obj, key, { get: () => value, configurable: true }); } catch (_) {} };:
//! Common values instead of exact hardware, and no battery or device details.

use se::filters::{Category, Request, Resource};
use std::path::Path;

/// The reserved address the page script fetches its element-hiding rules from; never sent to the network.
pub const COSMETIC_HOST: &str = "shield.cascade.invalid";

/// What the request is, in the words browsers use (Fetch destinations, WebView2 resource contexts).
pub fn resource(kind: &str) -> Resource {
    match kind.to_ascii_lowercase().as_str() {
        "document" => Resource::Document,
        "iframe" | "frame" | "subdocument" => Resource::Subdocument,
        "script" | "worker" | "sharedworker" | "serviceworker" => Resource::Script,
        "image" | "img" => Resource::Image,
        "style" | "stylesheet" => Resource::Stylesheet,
        "font" => Resource::Font,
        "media" | "audio" | "video" | "track" => Resource::Media,
        "xhr" | "fetch" | "xmlhttprequest" | "empty" => Resource::Xhr,
        "websocket" => Resource::Websocket,
        "ping" | "beacon" => Resource::Ping,
        _ => Resource::Other,
    }
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(|h| h.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase())
}

/// The category that blocks `url`, asked for by the page at `page` (empty for a top-level navigation), or `None`.
pub fn blocks(workspace: &Path, url: &str, page: &str, kind: &str) -> Option<Category> {
    let host = host_of(url)?;
    let source = host_of(page);
    let choices = se::lists::shield(workspace);
    let kind = resource(kind);
    let engine = se::lists::engine(workspace);
    let verdict = engine.check(&Request { url, host: &host, source_host: source.as_deref(), kind });
    // Current limit: the engine reports one category per match, so a request an "off" category matched is not asked
    // again for another; fine while lists rarely overlap across categories, else check per category.
    let category = verdict.blocked.then(|| verdict.category.unwrap_or(Category::Custom)).filter(|c| choices.blocks(*c));
    if category.is_some() {
        return category;
    }
    let third_party = source.as_deref().is_some_and(|s| se::filters::registrable(s) != se::filters::registrable(&host));
    (choices.trackers == se::lists::Level::Strict && kind == Resource::Ping && third_party)
        .then_some(Category::Trackers)
}

/// The element-hiding stylesheet for a site: one rule per selector, so one selector this engine cannot parse does
/// not void the others.
pub fn cosmetic_css(workspace: &Path, host: &str) -> String {
    if !se::lists::shield(workspace).cosmetic {
        return String::new();
    }
    let engine = se::lists::engine(workspace);
    let mut css = String::new();
    for selector in engine.cosmetic_for(host) {
        css.push_str(&selector);
        css.push_str("{display:none!important}\n");
    }
    css
}

/// Answers the page script's request for its element-hiding rules: `https://shield.cascade.invalid/css?host=...`.
pub fn cosmetic_answer(workspace: &Path, url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.host_str() != Some(COSMETIC_HOST) || parsed.path() != "/css" {
        return None;
    }
    let host = parsed.query_pairs().find(|(k, _)| k == "host").map(|(_, v)| v.to_ascii_lowercase()).unwrap_or_default();
    Some(cosmetic_css(workspace, &host))
}

fn web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// The per-request decision for a webview that reports Fetch destinations: maps the destination to a filter resource type and asks `blocks`. Only http and https requests are judged.
pub fn request_blocker(workspace: std::path::PathBuf) -> impl Fn(&str, &str, &str) -> bool + Send + Sync + 'static {
    move |url, page, destination| {
        if !web(url) {
            return false;
        }
        let kind = match destination {
            "document" | "iframe" | "frame" | "fencedframe" => "subdocument",
            "style" => "stylesheet",
            "image" => "image",
            "audio" | "video" | "track" => "media",
            "font" => "font",
            "script" | "worker" | "sharedworker" | "serviceworker" | "audioworklet" | "paintworklet" => "script",
            "websocket" => "websocket",
            "report" => "ping",
            "" | "empty" => "xhr",
            _ => "other",
        };
        let (page, kind) = if page == url || page.is_empty() {
            (String::new(), if kind == "subdocument" { "document" } else { kind })
        } else {
            (page.to_string(), kind)
        };
        blocks(&workspace, url, &page, kind).is_some()
    }
}

/// The answer to the page script's element-hiding request, for http and https pages only.
pub fn cosmetic_responder(workspace: std::path::PathBuf) -> impl Fn(&str) -> Option<String> + Send + Sync + 'static {
    move |url| if web(url) { cosmetic_answer(&workspace, url) } else { None }
}

/// The script every frame runs first, with fingerprint noise when the shield's choices ask for it.
pub fn script_for(workspace: &Path) -> String {
    script(se::lists::shield(workspace).fingerprint)
}

/// The script every frame runs first. `fingerprint` turns the fingerprint noise on.
pub fn script(fingerprint: bool) -> String {
    static SEED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let seed = SEED.get_or_init(|| {
        let mut bytes = [0u8; 16];
        extras::random::fill(&mut bytes).expect("the system random source failed");
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    });
    include_str!("shield.js")
        .replace("__SEED__", seed)
        .replace("__FINGERPRINT__", if fingerprint { "true" } else { "false" })
}
