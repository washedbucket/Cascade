//! The filter engine: uBlock-style lists of ad, tracker and malware rules, matched quickly per request.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Ads,
    Trackers,
    Malware,
    Phishing,
    Annoyances,
    Custom,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ads => "ads",
            Self::Trackers => "trackers",
            Self::Malware => "malware",
            Self::Phishing => "phishing",
            Self::Annoyances => "annoyances",
            Self::Custom => "your rules",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resource {
    Document,
    Subdocument,
    Script,
    Image,
    Stylesheet,
    Font,
    Media,
    Xhr,
    Websocket,
    Ping,
    Other,
}

impl Resource {
    fn from_option(name: &str) -> Option<Self> {
        Some(match name {
            "document" | "doc" => Self::Document,
            "subdocument" | "frame" => Self::Subdocument,
            "script" => Self::Script,
            "image" => Self::Image,
            "stylesheet" | "css" => Self::Stylesheet,
            "font" => Self::Font,
            "media" => Self::Media,
            "xmlhttprequest" | "xhr" => Self::Xhr,
            "websocket" => Self::Websocket,
            "ping" | "beacon" => Self::Ping,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Default)]
struct Options {
    types: Vec<Resource>,
    not_types: Vec<Resource>,
    third_party: Option<bool>,
    domains: Vec<String>,
    not_domains: Vec<String>,
    important: bool,
    match_case: bool,
}

#[derive(Debug, Clone)]
enum Pattern {
    Host(String),
    Text { parts: Vec<String>, start: bool, end: bool, host_anchor: bool },
}

#[derive(Debug, Clone)]
struct Rule {
    pattern: Pattern,
    options: Options,
    category: Category,
}

pub struct Request<'a> {
    pub url: &'a str,
    pub host: &'a str,
    pub source_host: Option<&'a str>,
    pub kind: Resource,
}

#[derive(Debug, Clone, Serialize)]
pub struct Verdict {
    pub blocked: bool,
    pub category: Option<Category>,
}

#[derive(Default)]
pub struct Engine {
    blocked_hosts: HashMap<String, Category>,
    allowed_hosts: HashSet<String>,
    rules: Vec<Rule>,
    exceptions: Vec<Rule>,
    index: HashMap<u64, Vec<u32>>,
    exception_index: HashMap<u64, Vec<u32>>,
    unindexed: Vec<u32>,
    exception_unindexed: Vec<u32>,
    cosmetic: HashMap<String, Vec<String>>,
    generic_cosmetic: Vec<String>,
    pub stats: Stats,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Stats {
    pub host_rules: usize,
    pub pattern_rules: usize,
    pub exceptions: usize,
    pub cosmetic: usize,
    pub skipped: usize,
}

fn token_hash(token: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in token.bytes() {
        hash ^= byte.to_ascii_lowercase() as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '%').filter(|t| t.len() >= 3)
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || b == b'_')
        && !host.starts_with('.')
        && !host.ends_with('.')
}

pub fn host_suffixes(host: &str) -> impl Iterator<Item = &str> {
    let host = host.trim_end_matches('.');
    std::iter::once(host).chain(host.match_indices('.').map(move |(i, _)| &host[i + 1..])).filter(|s| s.contains('.'))
}

/// The registrable part of a host (`news.example.co.uk` gives `example.co.uk`), by a short built-in rule.
pub fn registrable(host: &str) -> &str {
    let labels: Vec<&str> = host.rsplit('.').collect();
    let short_second = labels.len() >= 3
        && labels[0].len() == 2
        && matches!(labels[1], "co" | "com" | "net" | "org" | "gov" | "edu" | "ac" | "gen" | "bel" | "k12");
    let keep = if short_second { 3 } else { 2 };
    if labels.len() <= keep {
        return host;
    }
    let cut: usize = labels[..keep].iter().map(|l| l.len() + 1).sum::<usize>() - 1;
    &host[host.len() - cut..]
}

pub fn third_party(host: &str, source: &str) -> bool {
    registrable(&host.to_ascii_lowercase()) != registrable(&source.to_ascii_lowercase())
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(&mut self, text: &str, category: Category) {
        for line in text.lines() {
            self.add_line(line.trim(), category);
        }
    }

    pub fn add_line(&mut self, line: &str, category: Category) {
        if line.is_empty()
            || line.starts_with('!')
            || line.starts_with('[')
            || line.starts_with('#') && !line.starts_with("##")
        {
            return;
        }
        if line.len() > 2048 {
            self.stats.skipped += 1;
            return;
        }
        if let Some((domains, selector)) = line.split_once("##") {
            if selector.starts_with('+')
                || selector.contains(":has-text(")
                || selector.contains(":style(")
                || selector.contains(":remove(")
                || selector.contains(":xpath(")
            {
                self.stats.skipped += 1;
                return;
            }
            self.stats.cosmetic += 1;
            if domains.is_empty() {
                self.generic_cosmetic.push(selector.to_string());
            } else {
                for domain in domains.split(',').filter(|d| !d.starts_with('~')) {
                    self.cosmetic.entry(domain.to_ascii_lowercase()).or_default().push(selector.to_string());
                }
            }
            return;
        }
        if line.contains("#@#") || line.contains("#?#") || line.contains("#$#") || line.contains("#%#") {
            self.stats.skipped += 1;
            return;
        }
        let mut words = line.split_whitespace();
        if let (Some(first), Some(second), None) = (words.next(), words.next(), words.next())
            && matches!(first, "0.0.0.0" | "127.0.0.1" | "::" | "::1")
        {
            if valid_host(second) && second != "localhost" {
                self.blocked_hosts.entry(second.to_ascii_lowercase()).or_insert(category);
                self.stats.host_rules += 1;
            }
            return;
        }
        let (exception, body) = match line.strip_prefix("@@") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let (pattern_text, option_text) = match body.rfind('$') {
            Some(at) if !body[at + 1..].contains('/') && at > 0 => (&body[..at], Some(&body[at + 1..])),
            _ => (body, None),
        };
        let mut options = Options::default();
        if let Some(text) = option_text {
            for option in text.split(',') {
                let (negated, name) = match option.strip_prefix('~') {
                    Some(rest) => (true, rest),
                    None => (false, option),
                };
                match name {
                    "third-party" | "3p" => options.third_party = Some(!negated),
                    "first-party" | "1p" => options.third_party = Some(negated),
                    "important" => options.important = true,
                    "match-case" => options.match_case = true,
                    _ if name.starts_with("domain=") => {
                        for domain in name["domain=".len()..].split('|') {
                            match domain.strip_prefix('~') {
                                Some(d) => options.not_domains.push(d.to_ascii_lowercase()),
                                None => options.domains.push(domain.to_ascii_lowercase()),
                            }
                        }
                    }
                    _ => match Resource::from_option(name) {
                        Some(kind) if negated => options.not_types.push(kind),
                        Some(kind) => options.types.push(kind),
                        None => {
                            self.stats.skipped += 1;
                            return;
                        }
                    },
                }
            }
        }
        if pattern_text.starts_with('/') && pattern_text.ends_with('/') && pattern_text.len() > 1 {
            self.stats.skipped += 1;
            return;
        }
        let simple_host =
            pattern_text.strip_prefix("||").and_then(|rest| rest.strip_suffix('^')).filter(|h| valid_host(h));
        if let Some(host) = simple_host
            && option_text.is_none()
        {
            let host = host.to_ascii_lowercase();
            if exception {
                self.allowed_hosts.insert(host);
                self.stats.exceptions += 1;
            } else {
                self.blocked_hosts.entry(host).or_insert(category);
                self.stats.host_rules += 1;
            }
            return;
        }
        let host_anchor = pattern_text.starts_with("||");
        let mut rest = pattern_text.trim_start_matches("||");
        let start = !host_anchor && rest.starts_with('|');
        rest = rest.trim_start_matches('|');
        let end = rest.ends_with('|');
        rest = rest.trim_end_matches('|');
        if rest.is_empty() || rest == "*" {
            self.stats.skipped += 1;
            return;
        }
        let normalized = if options.match_case { rest.to_string() } else { rest.to_ascii_lowercase() };
        let parts: Vec<String> = normalized.split('*').map(str::to_string).collect();
        let pattern =
            if host_anchor && parts.len() == 1 && parts[0].ends_with('^') && valid_host(parts[0].trim_end_matches('^'))
            {
                Pattern::Host(parts[0].trim_end_matches('^').to_string())
            } else {
                Pattern::Text { parts, start, end, host_anchor }
            };
        let rule = Rule { pattern, options, category };
        let key = best_token(&rule);
        let list = if exception { &mut self.exceptions } else { &mut self.rules };
        let id = list.len() as u32;
        list.push(rule);
        match (key, exception) {
            (Some(key), false) => self.index.entry(key).or_default().push(id),
            (Some(key), true) => self.exception_index.entry(key).or_default().push(id),
            (None, false) => self.unindexed.push(id),
            (None, true) => self.exception_unindexed.push(id),
        }
        if exception { self.stats.exceptions += 1 } else { self.stats.pattern_rules += 1 }
    }

    pub fn is_blocked_host(&self, host: &str) -> Option<Category> {
        let host = host.to_ascii_lowercase();
        let found = host_suffixes(&host).find_map(|s| self.blocked_hosts.get(s).copied())?;
        if matches!(found, Category::Malware | Category::Phishing) {
            return Some(found);
        }
        (!host_suffixes(&host).any(|s| self.allowed_hosts.contains(s))).then_some(found)
    }

    pub fn check(&self, request: &Request<'_>) -> Verdict {
        let host = request.host.to_ascii_lowercase();
        let url = request.url.to_ascii_lowercase();
        let hashes: Vec<u64> = tokens(&url).map(token_hash).collect();
        let party = request.source_host.map(|source| third_party(&host, source));
        let matches = |rule: &Rule| rule_matches(rule, request, &url, &host, party);
        let find = |rules: &Vec<Rule>,
                    index: &HashMap<u64, Vec<u32>>,
                    unindexed: &Vec<u32>,
                    important: bool|
         -> Option<Category> {
            let wanted = |rule: &Rule| (!important || rule.options.important) && matches(rule);
            for hash in &hashes {
                if let Some(ids) = index.get(hash)
                    && let Some(rule) = ids.iter().map(|id| &rules[*id as usize]).find(|r| wanted(r))
                {
                    return Some(rule.category);
                }
            }
            unindexed.iter().map(|id| &rules[*id as usize]).find(|r| wanted(r)).map(|r| r.category)
        };
        let blocked = self.is_blocked_host(&host).or_else(|| find(&self.rules, &self.index, &self.unindexed, false));
        let Some(category) = blocked else { return Verdict { blocked: false, category: None } };
        if matches!(category, Category::Malware | Category::Phishing) {
            return Verdict { blocked: true, category: Some(category) };
        }
        if find(&self.exceptions, &self.exception_index, &self.exception_unindexed, false).is_some()
            && find(&self.rules, &self.index, &self.unindexed, true).is_none()
        {
            return Verdict { blocked: false, category: None };
        }
        Verdict { blocked: true, category: Some(category) }
    }

    pub fn cosmetic_for(&self, host: &str) -> Vec<String> {
        let host = host.to_ascii_lowercase();
        let mut out: Vec<String> =
            host_suffixes(&host).filter_map(|s| self.cosmetic.get(s)).flatten().cloned().collect();
        out.extend(self.generic_cosmetic.iter().take(4000).cloned());
        out.retain(|s| !s.contains('{') && !s.contains('}') && !s.contains('<'));
        out
    }

    pub fn len(&self) -> usize {
        self.blocked_hosts.len() + self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn best_token(rule: &Rule) -> Option<u64> {
    match &rule.pattern {
        Pattern::Host(host) => tokens(host).max_by_key(|t| t.len()).map(token_hash),
        Pattern::Text { parts, .. } => {
            let mut best: Option<&str> = None;
            for (index, part) in parts.iter().enumerate() {
                let words: Vec<&str> = part.split(|c: char| !c.is_ascii_alphanumeric() && c != '%').collect();
                for (position, word) in words.iter().enumerate() {
                    let open_start = index > 0 && position == 0;
                    let open_end = index + 1 < parts.len() && position + 1 == words.len();
                    if word.len() >= 3 && !open_start && !open_end && best.is_none_or(|b| word.len() > b.len()) {
                        best = Some(word);
                    }
                }
            }
            best.map(token_hash)
        }
    }
}

fn separator(c: Option<char>) -> bool {
    match c {
        None => true,
        Some(c) => !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '%')),
    }
}

fn find_part(haystack: &str, from: usize, part: &str) -> Option<(usize, usize)> {
    if !part.contains('^') {
        return haystack[from..].find(part).map(|at| (from + at, from + at + part.len()));
    }
    let pieces: Vec<&str> = part.split('^').collect();
    let mut cursor = from;
    while cursor <= haystack.len() {
        let first = pieces[0];
        let at = if first.is_empty() { cursor } else { cursor + haystack[cursor..].find(first)? };
        let mut position = at + first.len();
        let mut ok = true;
        for piece in &pieces[1..] {
            let next = haystack[position..].chars().next();
            if !separator(next) {
                ok = false;
                break;
            }
            if let Some(c) = next {
                position += c.len_utf8();
            }
            if !haystack[position..].starts_with(piece) {
                ok = false;
                break;
            }
            position += piece.len();
        }
        if ok {
            return Some((at, position));
        }
        cursor = at + 1;
        while cursor < haystack.len() && !haystack.is_char_boundary(cursor) {
            cursor += 1;
        }
        if first.is_empty() {
            return None;
        }
    }
    None
}

fn rule_matches(rule: &Rule, request: &Request<'_>, url: &str, host: &str, party: Option<bool>) -> bool {
    let o = &rule.options;
    if !o.types.is_empty() && !o.types.contains(&request.kind) {
        return false;
    }
    if o.not_types.contains(&request.kind) {
        return false;
    }
    if let Some(want) = o.third_party
        && party != Some(want)
    {
        return false;
    }
    if !o.domains.is_empty() || !o.not_domains.is_empty() {
        let source = request.source_host.unwrap_or(host).to_ascii_lowercase();
        if o.not_domains.iter().any(|d| host_suffixes(&source).any(|s| s == d)) {
            return false;
        }
        if !o.domains.is_empty() && !o.domains.iter().any(|d| host_suffixes(&source).any(|s| s == d)) {
            return false;
        }
    }
    let original;
    let url = if o.match_case {
        original = request.url.to_string();
        original.as_str()
    } else {
        url
    };
    match &rule.pattern {
        Pattern::Host(target) => host_suffixes(host).any(|s| s == target),
        Pattern::Text { parts, start, end, host_anchor } => {
            let mut begin_candidates: Vec<usize> = Vec::new();
            if *host_anchor {
                let scheme_end = url.find("://").map(|i| i + 3).unwrap_or(0);
                let host_end =
                    url[scheme_end..].find(['/', '?', '#', ':']).map(|i| scheme_end + i).unwrap_or(url.len());
                begin_candidates.push(scheme_end);
                for (i, c) in url[scheme_end..host_end].char_indices() {
                    if c == '.' {
                        begin_candidates.push(scheme_end + i + 1);
                    }
                }
            } else if *start {
                begin_candidates.push(0);
            }
            let attempt = |from: usize, anchored: bool| -> bool {
                let mut cursor = from;
                for (index, part) in parts.iter().enumerate() {
                    if part.is_empty() {
                        continue;
                    }
                    match find_part(url, cursor, part) {
                        Some((at, next)) => {
                            if index == 0 && anchored && at != from {
                                return false;
                            }
                            cursor = next;
                        }
                        None => return false,
                    }
                }
                !*end || cursor == url.len() || (parts.last().is_some_and(|p| p.ends_with('^')) && cursor >= url.len())
            };
            if begin_candidates.is_empty() {
                attempt(0, false)
            } else {
                begin_candidates.into_iter().any(|from| attempt(from, true))
            }
        }
    }
}

pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub category: Category,
    pub default: bool,
}

/// Our own lists ship inside SE and have no address. Malware and phishing come from live threat feeds, which no
/// hand-written list can stand in for, so those two are downloaded.
pub const SOURCES: &[Source] = &[
    Source { id: "cascade-ads", name: "Cascade ads", url: "", category: Category::Ads, default: true },
    Source { id: "cascade-trackers", name: "Cascade trackers", url: "", category: Category::Trackers, default: true },
    Source { id: "cascade-malware", name: "Cascade malware", url: "", category: Category::Malware, default: true },
    Source { id: "cascade-phishing", name: "Cascade phishing", url: "", category: Category::Phishing, default: true },
    Source {
        id: "urlhaus",
        name: "Online Malicious URL Blocklist",
        url: "https://malware-filter.gitlab.io/malware-filter/urlhaus-filter-ag.txt",
        category: Category::Malware,
        default: true,
    },
    Source {
        id: "phishing",
        name: "Phishing URL Blocklist",
        url: "https://malware-filter.gitlab.io/malware-filter/phishing-filter-ag.txt",
        category: Category::Phishing,
        default: true,
    },
    Source {
        id: "cascade-annoyances",
        name: "Cascade annoyances",
        url: "",
        category: Category::Annoyances,
        default: false,
    },
    // Other people's lists, off until turned on. They are fetched from their authors and keep their own licences.
    Source {
        id: "easylist",
        name: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
        category: Category::Ads,
        default: false,
    },
    Source {
        id: "easyprivacy",
        name: "EasyPrivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        category: Category::Trackers,
        default: false,
    },
    Source {
        id: "ublock-ads",
        name: "uBlock filters",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.txt",
        category: Category::Ads,
        default: false,
    },
    Source {
        id: "ublock-privacy",
        name: "uBlock privacy",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.txt",
        category: Category::Trackers,
        default: false,
    },
    Source {
        id: "ublock-badware",
        name: "uBlock badware risks",
        url: "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        category: Category::Malware,
        default: false,
    },
    Source {
        id: "ublock-unbreak",
        name: "uBlock unbreak",
        url: "https://ublockorigin.github.io/uAssets/filters/unbreak.txt",
        category: Category::Ads,
        default: false,
    },
    Source {
        id: "fanboy-annoyance",
        name: "Fanboy's Annoyance",
        url: "https://secure.fanboy.co.nz/fanboy-annoyance.txt",
        category: Category::Annoyances,
        default: false,
    },
    Source {
        id: "adguard-turkish",
        name: "AdGuard Turkish",
        url: "https://filters.adtidy.org/extension/ublock/filters/13.txt",
        category: Category::Ads,
        default: false,
    },
];
