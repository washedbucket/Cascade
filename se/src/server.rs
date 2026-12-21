//! SE's web server: strict request parsing, an isolated container per visitor, settings in signed cookies, signed
//! image links and the access token.

use super::{Category, Query, Results, Settings};
use anyhow::{Result, bail, ensure};
use extras::sha2::{Digest, Sha256};
pub use netwrd::http::{Request, Response, constant_eq, parse_head, read_request};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_HEAD_BYTES: usize = 16 * 1024;
pub const MAX_BODY_BYTES: usize = 16 * 1024;
pub const CONTAINER_IDLE: Duration = Duration::from_secs(30 * 60);
pub const COOLDOWN: Duration = Duration::from_secs(5 * 60);
const MAX_HISTORY: usize = 20;
const MAX_COOKIE: usize = 3800;
const IMAGE_BYTES: usize = 5 * 1024 * 1024;

pub const ENGINE_HOSTS: &[&str] = &[
    "lite.duckduckgo.com",
    "duckduckgo.com",
    "search.brave.com",
    "en.wikipedia.org",
    "commons.wikimedia.org",
    "news.google.com",
    "www.bing.com",
    "sepiasearch.org",
    "nominatim.openstreetmap.org",
    "photon.komoot.io",
];

#[derive(Debug, Clone)]
pub struct Config {
    pub data: PathBuf,
    pub secure_cookies: bool,
    pub max_containers: usize,
    pub requests_per_minute: usize,
    pub access_token: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            data: PathBuf::from("se-data"),
            secure_cookies: false,
            max_containers: 10_000,
            requests_per_minute: 60,
            access_token: None,
        }
    }
}

struct Container {
    created: Instant,
    seen: Instant,
    recent: VecDeque<Instant>,
    strikes: u8,
    cache: HashMap<String, (Instant, Arc<Results>)>,
}

impl Container {
    fn new() -> Self {
        Self {
            created: Instant::now(),
            seen: Instant::now(),
            recent: VecDeque::new(),
            strikes: 0,
            cache: HashMap::new(),
        }
    }
}

pub struct Server {
    config: Config,
    secret: [u8; 32],
    containers: Mutex<HashMap<String, Container>>,
    cooldown: Mutex<HashMap<IpAddr, (Instant, u8)>>,
}

pub fn engine_policy() -> netwrd::Policy {
    netwrd::Policy {
        mode: netwrd::Mode::Allowlist,
        domains: ENGINE_HOSTS.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

pub fn hmac(secret: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let mut inner_key = [0x36u8; 64];
    let mut outer_key = [0x5cu8; 64];
    for (i, byte) in secret.iter().enumerate() {
        inner_key[i] ^= byte;
        outer_key[i] ^= byte;
    }
    let inner = Sha256::new().chain_update(inner_key).chain_update(message).finalize();
    Sha256::new().chain_update(outer_key).chain_update(inner).finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

impl Server {
    pub fn new(config: Config) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&config.data)?;
        if !config.data.join(".cascade").join("network.json").exists() {
            netwrd::save(&config.data, &engine_policy())?;
        }
        let mut secret = [0u8; 32];
        extras::random::fill(&mut secret).map_err(|e| anyhow::anyhow!("no secure randomness: {e}"))?;
        Ok(Arc::new(Self {
            config,
            secret,
            containers: Mutex::new(HashMap::new()),
            cooldown: Mutex::new(HashMap::new()),
        }))
    }

    fn cookie(&self, name: &str, value: &str, max_age: u64) -> String {
        format!(
            "{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Strict{}",
            if self.config.secure_cookies { "; Secure" } else { "" }
        )
    }

    pub fn cooling(&self, ip: IpAddr) -> bool {
        let mut cooldown = self.cooldown.lock().unwrap_or_else(|e| e.into_inner());
        cooldown.retain(|_, (at, _)| at.elapsed() < COOLDOWN);
        cooldown.get(&ip).is_some_and(|(_, strikes)| *strikes >= 5)
    }

    pub fn strike(&self, ip: IpAddr) {
        let mut cooldown = self.cooldown.lock().unwrap_or_else(|e| e.into_inner());
        if cooldown.len() > 100_000 {
            cooldown.clear();
        }
        let entry = cooldown.entry(ip).or_insert((Instant::now(), 0));
        entry.0 = Instant::now();
        entry.1 = entry.1.saturating_add(1);
    }

    fn container(&self, request: &Request) -> (String, bool, Result<()>) {
        let mut containers = self.containers.lock().unwrap_or_else(|e| e.into_inner());
        containers.retain(|_, c| c.seen.elapsed() < CONTAINER_IDLE && c.created.elapsed() < CONTAINER_IDLE * 48);
        let existing = request
            .cookies
            .get("sid")
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()) && containers.contains_key(*s))
            .cloned();
        let (id, fresh) = match existing {
            Some(id) => (id, false),
            None => {
                if containers.len() >= self.config.max_containers
                    && let Some(oldest) = containers.iter().min_by_key(|(_, c)| c.seen).map(|(k, _)| k.clone())
                {
                    containers.remove(&oldest);
                }
                let mut raw = [0u8; 16];
                extras::random::fill(&mut raw)
                    .expect("the operating system gave no random bytes; an all-zero identifier would be guessable");
                let id = hex(&raw);
                containers.insert(id.clone(), Container::new());
                (id, true)
            }
        };
        let container = containers.get_mut(&id).expect("container exists");
        container.seen = Instant::now();
        container.recent.retain(|t| t.elapsed() < Duration::from_secs(60));
        container.recent.push_back(Instant::now());
        if container.recent.len() > self.config.requests_per_minute {
            container.strikes += 1;
            if container.strikes >= 3 {
                containers.remove(&id);
                return (id, fresh, Err(anyhow::anyhow!("this session was closed after too many requests")));
            }
            return (id, fresh, Err(anyhow::anyhow!("slow down")));
        }
        (id, fresh, Ok(()))
    }

    pub fn close_container(&self, id: &str) -> bool {
        self.containers.lock().unwrap_or_else(|e| e.into_inner()).remove(id).is_some()
    }

    pub fn containers(&self) -> usize {
        self.containers.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    fn history_key(&self) -> [u8; 32] {
        hmac(&self.secret, b"history-cookie")
    }

    pub fn encode_history(&self, queries: &[String]) -> Option<String> {
        let mut encoder = extras::flate::write::DeflateEncoder::new(Vec::new(), extras::flate::Compression::best());
        encoder.write_all(&serde_json::to_vec(queries).ok()?).ok()?;
        let sealed =
            extras::vault::seal(&self.history_key(), "se-history-cookie", "v1", &encoder.finish().ok()?).ok()?;
        let text = extras::encoding::base64url(&sealed);
        (text.len() <= MAX_COOKIE).then_some(text)
    }

    pub fn decode_history(&self, text: &str) -> Vec<String> {
        let decode = || -> Option<Vec<String>> {
            if text.len() > MAX_COOKIE {
                return None;
            }
            let standard = text.replace('-', "+").replace('_', "/");
            let padded = format!("{standard}{}", "=".repeat((4 - standard.len() % 4) % 4));
            let sealed = extras::encoding::base64_decode(&padded).ok()?;
            let compressed = extras::vault::open(&self.history_key(), "se-history-cookie", "v1", &sealed).ok()?;
            let mut json = Vec::new();
            extras::flate::read::DeflateDecoder::new(&compressed[..]).take(32 * 1024).read_to_end(&mut json).ok()?;
            let list: Vec<String> = serde_json::from_slice(&json).ok()?;
            Some(list.into_iter().take(MAX_HISTORY).collect())
        };
        decode().unwrap_or_default()
    }

    pub fn sign_image(&self, url: &str) -> String {
        hex(&hmac(&self.secret, url.as_bytes())[..16])
    }

    fn proxied(&self, url: &str) -> String {
        let mut out = String::from("/img?u=");
        out.push_str(&url::form_urlencoded::byte_serialize(url.as_bytes()).collect::<String>());
        out.push_str("&s=");
        out.push_str(&self.sign_image(url));
        out
    }

    fn settings_of(&self, request: &Request) -> Settings {
        request.cookies.get("prefs").and_then(|p| super::decode_settings(p).ok()).unwrap_or_default()
    }

    fn authorized(&self, request: &Request, response_cookies: &mut Vec<String>) -> bool {
        let Some(token) = &self.config.access_token else { return true };
        let expected = hex(&hmac(&self.secret, token.as_bytes()));
        if request.cookies.get("access").is_some_and(|c| constant_eq(c.as_bytes(), expected.as_bytes())) {
            return true;
        }
        if request.query.get("key").is_some_and(|k| constant_eq(k.as_bytes(), token.as_bytes())) {
            response_cookies.push(self.cookie("access", &expected, 30 * 24 * 3600));
            return true;
        }
        false
    }

    pub async fn handle(&self, request: Request, peer: IpAddr) -> Response {
        let mut cookies = Vec::new();
        if !self.authorized(&request, &mut cookies) {
            return Response::text(403, "This SE instance is private.");
        }
        if request.path == "/healthz" {
            return Response::text(200, "ok");
        }
        if self.cooling(peer) {
            return Response::text(429, "too many requests from this address; try again later");
        }
        let (sid, fresh, admitted) = self.container(&request);
        if fresh {
            cookies.push(self.cookie("sid", &sid, CONTAINER_IDLE.as_secs()));
        }
        if let Err(error) = admitted {
            let closed = error.to_string().contains("closed");
            for _ in 0..if closed { 5 } else { 1 } {
                self.strike(peer);
            }
            let mut response = Response::text(429, &error.to_string());
            if closed {
                response.cookies.push(self.cookie("sid", "", 0));
            }
            return response;
        }
        let mut response = match (request.method.as_str(), request.path.as_str()) {
            ("GET" | "HEAD", "/") => Response::new(
                200,
                "text/html; charset=utf-8",
                page(&self.settings_of(&request), "", Category::All, None),
            ),
            ("GET" | "HEAD", "/search") | ("GET" | "HEAD", "/api/search") => {
                self.search(&request, &sid, &mut cookies).await
            }
            ("GET" | "HEAD", "/img") => self.image(&request).await,
            ("GET" | "HEAD", "/api/settings") => Response::new(
                200,
                "application/json",
                serde_json::to_vec(&self.settings_of(&request)).unwrap_or_default(),
            ),
            ("GET" | "HEAD", "/settings") => {
                Response::new(200, "text/html; charset=utf-8", settings_page(&self.settings_of(&request)))
            }
            ("POST", "/settings") => self.save_settings(&request, &mut cookies),
            ("POST", "/history/clear") => {
                cookies.push(self.cookie("hist", "", 0));
                redirect("/")
            }
            ("POST", "/session/close") => {
                self.close_container(&sid);
                cookies.push(self.cookie("sid", "", 0));
                cookies.push(self.cookie("hist", "", 0));
                redirect("/")
            }
            (_, "/search" | "/" | "/img" | "/settings") => Response::text(405, "method not allowed"),
            _ => Response::text(404, "not found"),
        };
        response.cookies.extend(cookies);
        response
    }

    async fn search(&self, request: &Request, sid: &str, cookies: &mut Vec<String>) -> Response {
        let settings = self.settings_of(request);
        let text = request.query.get("q").cloned().unwrap_or_default();
        let category = request.query.get("c").map(|c| Category::parse(c).unwrap_or_default()).unwrap_or_default();
        let json = request.path.starts_with("/api/");
        if text.trim().is_empty() {
            return if json { Response::text(400, "missing query") } else { redirect("/") };
        }
        if let Some(target) = super::answers::bang(&text, &[]) {
            return if json {
                Response::new(200, "application/json", serde_json::json!({ "redirect": target }).to_string())
            } else {
                redirect(&target)
            };
        }
        let answer = if category == Category::All { super::answers::instant(&text) } else { None };
        let answer_html = answer
            .map(|a| {
                format!(
                    "<section class=ans><div class=k>{}</div><div class=v>{}</div></section>",
                    escape(&a.title),
                    escape(&a.body)
                )
            })
            .unwrap_or_default();
        let cache_key = super::cache::key(&[
            &text,
            &format!("{category:?}"),
            &super::encode_settings(&settings).unwrap_or_default(),
        ]);
        let cached = {
            let containers = self.containers.lock().unwrap_or_else(|e| e.into_inner());
            containers
                .get(sid)
                .and_then(|c| c.cache.get(&cache_key))
                .filter(|(at, _)| at.elapsed() < super::cache::TTL)
                .map(|(_, r)| r.clone())
        };
        let result = match cached {
            Some(results) => Ok((*results).clone()),
            None => {
                super::search_with(
                    &self.config.data,
                    &settings,
                    &Query { text: text.clone(), category, from_agent: false, fresh: false },
                    false,
                )
                .await
            }
        };
        let mut history = request.cookies.get("hist").map(|h| self.decode_history(h)).unwrap_or_default();
        match result {
            Ok(mut results) => {
                {
                    let mut containers = self.containers.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(container) = containers.get_mut(sid) {
                        if container.cache.len() >= 32 {
                            container.cache.clear();
                        }
                        container.cache.insert(cache_key, (Instant::now(), Arc::new(results.clone())));
                    }
                }
                if settings.history {
                    let mut scored: Vec<(f32, &String)> = history
                        .iter()
                        .filter(|q| !q.eq_ignore_ascii_case(&results.query))
                        .map(|q| (super::history::similarity(&results.query, q), q))
                        .filter(|(s, _)| *s >= 0.35)
                        .collect();
                    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
                    results.similar = scored.into_iter().take(5).map(|(_, q)| q.clone()).collect();
                    history.retain(|q| !q.eq_ignore_ascii_case(&results.query));
                    history.insert(0, results.query.clone());
                    history.truncate(MAX_HISTORY);
                    if let Some(value) = self.encode_history(&history) {
                        cookies.push(self.cookie("hist", &value, 365 * 24 * 3600));
                    }
                }
                for item in &mut results.items {
                    if let Some(thumb) = item.thumbnail.take() {
                        item.thumbnail = Some(self.proxied(&thumb));
                    }
                }
                if json {
                    Response::new(200, "application/json", serde_json::to_vec(&results).unwrap_or_default())
                } else {
                    Response::new(
                        200,
                        "text/html; charset=utf-8",
                        page(&settings, &text, category, Some(&results)).replace("<!--answer-->", &answer_html),
                    )
                }
            }
            Err(error) => {
                let message = format!("{error:#}");
                if json {
                    Response::new(502, "application/json", serde_json::json!({ "error": message }).to_string())
                } else {
                    Response::new(
                        502,
                        "text/html; charset=utf-8",
                        page(&settings, &text, category, None)
                            .replace("<!--error-->", &format!("<p class=e>{}</p>", escape(&message)))
                            .replace("<!--answer-->", &answer_html),
                    )
                }
            }
        }
    }

    async fn image(&self, request: &Request) -> Response {
        let (Some(url), Some(signature)) = (request.query.get("u"), request.query.get("s")) else {
            return Response::text(400, "bad image request");
        };
        if !constant_eq(signature.as_bytes(), self.sign_image(url).as_bytes()) {
            return Response::text(403, "unsigned image");
        }
        let fetched: Result<(Vec<u8>, &'static str)> = async {
            let parsed = netwrd::compat::Url::parse(url)?;
            let policy = netwrd::Policy { mode: netwrd::Mode::Allow, ..Default::default() };
            netwrd::check_url(&policy, &parsed, netwrd::Destination::Public)?;
            let host = parsed.host_str().unwrap_or("").to_string();
            let engine = super::lists::engine(&self.config.data);
            ensure!(
                !engine
                    .check(&super::filters::Request {
                        url,
                        host: &host,
                        source_host: None,
                        kind: super::filters::Resource::Image
                    })
                    .blocked,
                "blocked image"
            );
            let client = netwrd::rotating_client(std::time::Duration::from_secs(60))?;
            let response = client
                .get(parsed)
                .header("accept", "image/avif,image/webp,image/png,image/jpeg,image/gif;q=0.8")
                .send()
                .await?;
            let body = netwrd::read_limited(netwrd::ensure_success(response).await?, IMAGE_BYTES).await?;
            let kind = match image::guess_format(&body) {
                Ok(image::ImageFormat::Png) => "image/png",
                Ok(image::ImageFormat::Jpeg) => "image/jpeg",
                Ok(image::ImageFormat::Gif) => "image/gif",
                Ok(image::ImageFormat::WebP) => "image/webp",
                _ => bail!("not an image"),
            };
            Ok((body, kind))
        }
        .await;
        match fetched {
            Ok((body, kind)) => Response::new(200, kind, body),
            Err(_) => Response::text(502, "image unavailable"),
        }
    }

    fn save_settings(&self, request: &Request, cookies: &mut Vec<String>) -> Response {
        let form: HashMap<String, String> = url::form_urlencoded::parse(&request.body).into_owned().collect();
        let mut settings = self.settings_of(request);
        let on = |name: &str| form.get(name).is_some_and(|v| v == "on" || v == "1" || v == "true");
        settings.ai_overview = on("ai_overview");
        settings.history = on("history");
        settings.block_ads = on("block_ads");
        settings.block_trackers = on("block_trackers");
        settings.block_dangerous = on("block_dangerous");
        if let Some(safe) = form.get("safe_search") {
            settings.safe_search = match safe.as_str() {
                "off" => super::SafeSearch::Off,
                "strict" => super::SafeSearch::Strict,
                _ => super::SafeSearch::Moderate,
            };
        }
        if let Some(skip) = form.get("skip_top").and_then(|s| s.parse::<u32>().ok()) {
            settings.skip_top = skip.min(super::popular::MAX_RANKS as u32);
        }
        if let Some(theme) = form.get("theme") {
            settings.theme = match theme.as_str() {
                "light" => super::Theme::Light,
                "dark" => super::Theme::Dark,
                _ => super::Theme::System,
            };
        }
        if let Some(sites) = form.get("blocked_sites") {
            let mut list = Vec::new();
            for site in
                sites.split(['\n', ',', ' ']).map(str::trim).filter(|s| !s.is_empty()).take(super::MAX_BLOCKED_SITES)
            {
                match super::normalize_site(site) {
                    Ok(host) if !list.contains(&host) => list.push(host),
                    Ok(_) => {}
                    Err(error) => return Response::text(400, &error.to_string()),
                }
            }
            settings.blocked_sites = list;
        }
        if !settings.history {
            cookies.push(self.cookie("hist", "", 0));
        }
        match super::encode_settings(&settings) {
            Ok(value) if value.len() <= MAX_COOKIE => {
                cookies.push(self.cookie("prefs", &value, 365 * 24 * 3600));
                redirect("/")
            }
            _ => Response::text(413, "too many settings for a cookie; block fewer sites"),
        }
    }
}

fn redirect(to: &str) -> Response {
    let mut response = Response::text(303, "");
    response.location = Some(to.to_string());
    response
}

const PAGE_STYLE: &str = r#":root{color-scheme:light dark;--bg:#fff;--fg:#0a0a0a;--muted:#6b6b6b;--line:#e6e6e6;--soft:#f4f4f4;--link:#0a0a0a;--seen:#555;--url:#6b6b6b;--accent:#0a0a0a;--shadow:none}
@media (prefers-color-scheme:dark){:root:not(.light){--bg:#000;--fg:#fff;--muted:#8f8f8f;--line:#2a2a2a;--soft:#121212;--link:#fff;--seen:#bdbdbd;--url:#8f8f8f;--accent:#fff;--shadow:none}}
:root.dark{--bg:#000;--fg:#fff;--muted:#8f8f8f;--line:#2a2a2a;--soft:#121212;--link:#fff;--seen:#bdbdbd;--url:#8f8f8f;--accent:#fff;--shadow:none}
*{box-sizing:border-box}html,body{margin:0;background:var(--bg);color:var(--fg)}body{font:14.5px/1.55 "Cascade Sans","Segoe UI Variable Text","Segoe UI",system-ui,-apple-system,sans-serif}
a{color:var(--link);text-decoration:none}a:hover{text-decoration:underline}
.mark{display:inline-flex;align-items:center;gap:10px;color:var(--fg);font-weight:600;letter-spacing:-.01em}.mark:hover{text-decoration:none}
.mark i{width:34px;height:34px;border-radius:28%;background:var(--fg);position:relative}.mark i::after{content:"";position:absolute;inset:26%;border:2.5px solid var(--bg);border-radius:30%}
.box{display:flex;align-items:center;background:var(--soft);border:1px solid var(--line);border-radius:16px;box-shadow:var(--shadow);overflow:hidden}
.box:focus-within{border-color:color-mix(in srgb,var(--fg) 40%,var(--line))}
.box input{flex:1;min-width:0;border:0;background:transparent;color:var(--fg);font:inherit;font-size:16px;padding:12px 16px;outline:0}
.box button{border:0;background:transparent;color:var(--muted);width:46px;height:44px;cursor:pointer;display:grid;place-items:center}
.box button:hover{color:var(--accent)}
.home{min-height:calc(100vh - 40px);display:flex;flex-direction:column;align-items:center;justify-content:center;padding:24px;gap:26px}
.home .mark{font-size:30px}.home .mark i{width:54px;height:54px}
.home form{width:min(620px,100%)}
.home p{color:var(--muted);font-size:13.5px;margin:0;text-align:center;max-width:520px}
.top{position:sticky;top:0;background:var(--bg);border-bottom:1px solid var(--line);z-index:5}
.top .bar{display:flex;align-items:center;gap:18px;padding:14px 24px 0}
.top .mark{font-size:0}.top form{flex:1;max-width:620px}
.tabs{display:flex;gap:22px;padding:0 24px 0 76px;margin-top:10px;overflow-x:auto}
.tabs a{color:var(--muted);font-size:13.5px;padding:8px 0 10px;border-bottom:2px solid transparent;white-space:nowrap}
.tabs a:hover{color:var(--fg);text-decoration:none}.tabs a.on{color:var(--fg);border-color:var(--accent)}
main{padding:10px 24px 60px 76px;max-width:760px}
.note{color:var(--muted);font-size:12.5px;margin:12px 0}.note a{color:var(--muted);text-decoration:underline}
.e{color:#d33;margin:14px 0}
.r{padding:14px 0}
.r .site{display:flex;align-items:center;gap:8px;color:var(--muted);font-size:13px;min-width:0}
.r .site b{width:18px;height:18px;border-radius:50%;background:var(--soft);display:grid;place-items:center;font-size:10px;color:var(--muted);flex:0 0 auto}
.r .site span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.r .site em{font-style:normal;color:var(--url)}
.r h2{font-size:18px;font-weight:500;line-height:1.3;margin:4px 0 4px}.r h2 a:visited{color:var(--seen)}
.r p{margin:0;color:var(--fg);opacity:.86;font-size:14px}
.r .when{color:var(--muted)}
.r.thumb{display:grid;grid-template-columns:1fr 120px;gap:14px}.r.thumb img{width:120px;height:80px;object-fit:cover;border-radius:8px}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:10px;padding-top:12px}
.grid a{display:block;border-radius:10px;overflow:hidden;background:var(--soft);color:var(--fg);font-size:12.5px}
.grid img{width:100%;height:140px;object-fit:cover;display:block}.grid span{display:block;padding:6px 8px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.none{padding:30px 0;color:var(--muted)}
.foot{color:var(--muted);font-size:12px;margin-top:28px}
.ans{border:1px solid var(--line);border-radius:14px;padding:14px 18px;margin:14px 0 6px;background:var(--soft)}
.ans .k{color:var(--muted);font-size:13.5px}.ans .v{font-size:26px;font-weight:500;word-break:break-all;margin-top:2px}
.gear{color:var(--muted);font-size:13px;white-space:nowrap}
.prefs{max-width:640px;margin:0 auto;padding:30px 24px 60px}.prefs h1{font-size:22px;font-weight:500}.prefs fieldset{border:1px solid var(--line);border-radius:12px;margin:0 0 14px;padding:12px 16px}.prefs legend{color:var(--muted);font-size:13px;padding:0 6px}
.prefs label{display:flex;gap:10px;align-items:center;padding:5px 0}.prefs textarea,.prefs input[type=number],.prefs select{background:var(--bg);color:var(--fg);border:1px solid var(--line);border-radius:8px;padding:8px;font:inherit;width:100%}
.prefs button{background:var(--fg);color:var(--bg);border:0;border-radius:10px;padding:10px 18px;font:inherit;cursor:pointer}
.bangs{columns:2;font-size:13px;color:var(--muted)}.bangs code{color:var(--fg)}
@media(max-width:700px){.tabs,main{padding-left:16px}.top .bar{padding:12px 16px 0}}"#;

const SEARCH_ICON: &str = r#"<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 10m-7 0a7 7 0 1 0 14 0a7 7 0 1 0 -14 0 M21 21l-6 -6"/></svg>"#;

fn host_label(url: &str) -> (String, String) {
    match netwrd::compat::Url::parse(url) {
        Ok(parsed) => {
            let host = parsed.host_str().unwrap_or_default().trim_start_matches("www.").to_string();
            let path: Vec<String> = parsed
                .path_segments()
                .map(|s| s.filter(|p| !p.is_empty()).take(3).map(|p| p.chars().take(28).collect()).collect())
                .unwrap_or_default();
            (host, if path.is_empty() { String::new() } else { format!(" \u{203a} {}", path.join(" \u{203a} ")) })
        }
        Err(_) => (url.chars().take(60).collect(), String::new()),
    }
}

pub fn page(settings: &Settings, query: &str, category: Category, results: Option<&Results>) -> String {
    let class = match settings.theme {
        super::Theme::Dark => " class=dark",
        super::Theme::Light => " class=light",
        super::Theme::System => "",
    };
    let title =
        if query.is_empty() { "Cascade Search".to_string() } else { format!("{} at Cascade Search", escape(query)) };
    let mut out = format!(
        "<!doctype html><html lang=en{class}><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><meta name=referrer content=no-referrer><title>{title}</title><style>{PAGE_STYLE}</style><body>"
    );
    let encoded = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
    let field = |autofocus: bool| {
        format!(
            "<form class=box action=/search method=get role=search><input type=search name=q value=\"{}\" placeholder=\"Search privately\" aria-label=Search autocomplete=off{}>{}<button aria-label=Search>{SEARCH_ICON}</button></form>",
            escape(query),
            if autofocus { " autofocus" } else { "" },
            if category == Category::All {
                String::new()
            } else {
                format!("<input type=hidden name=c value={}>", category_name(category))
            }
        )
    };
    if query.is_empty() && results.is_none() {
        out.push_str(&format!("<div class=home><a class=mark href=/><i></i>Cascade Search</a>{}<!--error--><p>Private search on this computer. Cascade asks several engines for you, strips ads and trackers, and keeps no history unless you turn it on. Type <b>!w</b>, <b>!gh</b> or another bang to jump to a site, or a sum or a conversion for an instant answer.</p><a class=gear href=/settings>Settings</a></div></body></html>", field(true)));
        return out;
    }
    out.push_str(&format!("<header class=top><div class=bar><a class=mark href=/ title=\"Cascade Search\"><i></i>Cascade Search</a>{}<a class=gear href=/settings>Settings</a></div><nav class=tabs>", field(false)));
    for (name, label, value) in [
        ("all", "All", Category::All),
        ("images", "Images", Category::Images),
        ("news", "News", Category::News),
        ("videos", "Videos", Category::Videos),
        ("shopping", "Shopping", Category::Shopping),
        ("maps", "Maps", Category::Maps),
    ] {
        out.push_str(&format!(
            "<a href=\"/search?q={encoded}&amp;c={name}\"{}>{label}</a>",
            if value == category { " class=on" } else { "" }
        ));
    }
    out.push_str("</nav></header><main><!--error--><!--answer-->");
    if let Some(results) = results {
        let b = &results.blocked;
        let hidden = b.ads + b.trackers + b.dangerous + b.your_sites + b.popular;
        if hidden > 0 {
            out.push_str(&format!("<p class=note>{hidden} results hidden: {} ads, {} trackers, {} dangerous, {} blocked by you, {} popular.</p>", b.ads, b.trackers, b.dangerous, b.your_sites, b.popular));
        }
        if !results.similar.is_empty() {
            out.push_str("<p class=note>You searched before: ");
            for similar in &results.similar {
                out.push_str(&format!(
                    "<a href=\"/search?q={}\">{}</a> ",
                    url::form_urlencoded::byte_serialize(similar.as_bytes()).collect::<String>(),
                    escape(similar)
                ));
            }
            out.push_str("</p>");
        }
        if category == Category::Images && !results.items.is_empty() {
            out.push_str("<div class=grid>");
            for item in &results.items {
                let thumb = item
                    .thumbnail
                    .as_deref()
                    .map(|t| format!("<img src=\"{}\" alt=\"\" loading=lazy>", escape(t)))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "<a href=\"{}\" rel=\"noreferrer noopener\">{thumb}<span>{}</span></a>",
                    escape(&item.url),
                    escape(&item.title)
                ));
            }
            out.push_str("</div>");
        } else {
            for item in &results.items {
                let (host, path) = host_label(&item.url);
                let letter = host.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                let thumb = item
                    .thumbnail
                    .as_deref()
                    .filter(|_| matches!(category, Category::News | Category::Videos | Category::Shopping));
                out.push_str(&format!("<article class=\"r{}\"><div>", if thumb.is_some() { " thumb" } else { "" }));
                let source = item.source.as_deref().map(|s| format!("{} \u{b7} ", escape(s))).unwrap_or_default();
                out.push_str(&format!(
                    "<div class=site><b>{}</b><span>{source}<em>{}</em>{}</span></div>",
                    escape(&letter),
                    escape(&host),
                    escape(&path)
                ));
                out.push_str(&format!(
                    "<h2><a href=\"{}\" rel=\"noreferrer noopener\">{}</a></h2>",
                    escape(&item.url),
                    escape(&item.title)
                ));
                let when = item
                    .published
                    .as_deref()
                    .map(|p| format!("<span class=when>{} \u{2014} </span>", escape(p)))
                    .unwrap_or_default();
                out.push_str(&format!("<p>{when}{}</p></div>", escape(&item.snippet)));
                if let Some(thumb) = thumb {
                    out.push_str(&format!("<img src=\"{}\" alt=\"\" loading=lazy>", escape(thumb)));
                }
                out.push_str("</article>");
            }
        }
        if results.items.is_empty() {
            out.push_str("<p class=none>No results. Try other words or another tab.</p>");
        } else {
            out.push_str(&format!(
                "<p class=foot>{} results in {} ms{}.</p>",
                results.items.len(),
                results.millis,
                if results.cached { " from cache" } else { "" }
            ));
        }
    }
    out.push_str("</main></body></html>");
    out
}

/// 1000000 as "1,000,000".
fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn settings_page(settings: &Settings) -> String {
    let class = match settings.theme {
        super::Theme::Dark => " class=dark",
        super::Theme::Light => " class=light",
        super::Theme::System => "",
    };
    let check = |on: bool| if on { " checked" } else { "" };
    let safe = |value: super::SafeSearch| if settings.safe_search == value { " checked" } else { "" };
    let theme = |value: super::Theme| if settings.theme == value { " selected" } else { "" };
    // The common cut-offs, plus the saved one when it is something else (an older setting or a hand-edited cookie).
    let mut cutoffs = vec![0, 1_000, 10_000, 100_000, 1_000_000];
    if !cutoffs.contains(&settings.skip_top) {
        cutoffs.push(settings.skip_top);
        cutoffs.sort_unstable();
    }
    let skip: String = cutoffs
        .iter()
        .map(|&top| {
            let label = if top == 0 { "Keep them".to_string() } else { format!("Top {}", thousands(top)) };
            format!("<option value={top}{}>{label}</option>", if top == settings.skip_top { " selected" } else { "" })
        })
        .collect();
    let bangs: String = super::answers::BANGS
        .iter()
        .map(|(k, name, _)| format!("<div><code>!{k}</code> {}</div>", escape(name)))
        .collect();
    format!(
        "<!doctype html><html lang=en{class}><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><meta name=referrer content=no-referrer><title>Cascade Search settings</title><style>{PAGE_STYLE}</style><body><div class=prefs><a class=mark href=/><i></i>Cascade Search</a><h1>Settings</h1><form method=post action=/settings>\
<fieldset><legend>Safe search</legend><label><input type=radio name=safe_search value=off{}> Off</label><label><input type=radio name=safe_search value=moderate{}> Moderate</label><label><input type=radio name=safe_search value=strict{}> Strict</label></fieldset>\
<fieldset><legend>Results</legend><label><input type=checkbox name=block_ads{}> Hide ads</label><label><input type=checkbox name=block_trackers{}> Hide trackers</label><label><input type=checkbox name=block_dangerous{}> Hide dangerous sites</label><label><input type=checkbox name=ai_overview{}> Offer a summary from your model</label><label>Skip the most popular sites <select name=skip_top>{skip}</select></label></fieldset>\
<fieldset><legend>Sites you never want to see</legend><textarea name=blocked_sites rows=5 placeholder=\"example.com\">{}</textarea></fieldset>\
<fieldset><legend>Privacy and look</legend><label><input type=checkbox name=history{}> Remember my searches on this computer to suggest them again</label><label>Theme <select name=theme><option value=system{}>System</option><option value=light{}>Light</option><option value=dark{}>Dark</option></select></label></fieldset>\
<button>Save</button></form><h1 style=\"margin-top:30px\">Bangs</h1><p class=note>Put one anywhere in a search to go straight to that site, for example <code>rust traits !so</code>.</p><div class=bangs>{bangs}</div></div></body></html>",
        safe(super::SafeSearch::Off),
        safe(super::SafeSearch::Moderate),
        safe(super::SafeSearch::Strict),
        check(settings.block_ads),
        check(settings.block_trackers),
        check(settings.block_dangerous),
        check(settings.ai_overview),
        escape(&settings.blocked_sites.join("\n")),
        check(settings.history),
        theme(super::Theme::System),
        theme(super::Theme::Light),
        theme(super::Theme::Dark)
    )
}

fn category_name(category: Category) -> &'static str {
    match category {
        Category::All => "all",
        Category::Images => "images",
        Category::News => "news",
        Category::Videos => "videos",
        Category::Shopping => "shopping",
        Category::Maps => "maps",
    }
}

pub const LIST_HOSTS: &[&str] = &["malware-filter.gitlab.io", "tranco-list.eu"];

pub async fn update_lists(data: &std::path::Path) -> Result<Vec<super::lists::Update>> {
    let mut policy = engine_policy();
    policy.domains.extend(LIST_HOSTS.iter().map(|h| h.to_string()));
    netwrd::save(data, &policy)?;
    let updates = super::lists::update(data).await;
    netwrd::save(data, &engine_policy())?;
    super::lists::warm(data);
    Ok(updates)
}
