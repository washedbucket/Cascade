//! Explore pages: finance, health, academic and patent sources reached only through allowed hosts, with market quotes,
//! tickers and coins.

use crate::network::{Destination, Mode, Policy, check_url, fetch::html_to_text};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::LazyLock;

const AGENT: &str = concat!("Cascade/", env!("CARGO_PKG_VERSION"), " (desktop app)");
const LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Vertical {
    Finance,
    Health,
    Academic,
    Patents,
}

impl Vertical {
    pub fn hosts(self) -> &'static [&'static str] {
        match self {
            Vertical::Finance => {
                &["query1.finance.yahoo.com", "query2.finance.yahoo.com", "api.coingecko.com", "api.frankfurter.dev"]
            }
            Vertical::Health => &["wsearch.nlm.nih.gov", "api.fda.gov", "www.ebi.ac.uk"],
            Vertical::Academic => &["api.openalex.org", "export.arxiv.org"],
            Vertical::Patents => &["patents.google.com"],
        }
    }

    fn feature(self) -> &'static str {
        match self {
            Vertical::Finance => "explore.finance",
            Vertical::Health => "explore.health",
            Vertical::Academic => "explore.academic",
            Vertical::Patents => "explore.patents",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Access {
    pub hosts: Vec<String>,
    pub blocked: Vec<String>,
    pub mode: Mode,
}

pub fn access(workspace: &Path, vertical: Vertical) -> Result<Access> {
    let policy = crate::network::load(workspace)?;
    let blocked = vertical
        .hosts()
        .iter()
        .filter(|h| {
            netwrd::compat::Url::parse(&format!("https://{h}/"))
                .map(|u| !crate::network::allowed(&policy, &u))
                .unwrap_or(true)
        })
        .map(|h| h.to_string())
        .collect();
    Ok(Access { hosts: vertical.hosts().iter().map(|h| h.to_string()).collect(), blocked, mode: policy.mode })
}

pub fn allow(workspace: &Path, vertical: Vertical) -> Result<Access> {
    let policy = crate::network::load(workspace)?;
    let hosts: Vec<String> = vertical.hosts().iter().map(|h| h.to_string()).collect();
    match policy.mode {
        Mode::Deny | Mode::Allowlist => {
            let mut domains = policy.domains.clone();
            domains.extend(hosts.iter().filter(|h| !policy.domains.contains(h)).cloned());
            crate::network::update(workspace, Mode::Allowlist, domains)?;
        }
        Mode::Blocklist => {
            let domains = policy
                .domains
                .iter()
                .filter(|d| !hosts.iter().any(|h| crate::network::matches_domain(h, d)))
                .cloned()
                .collect();
            crate::network::update(workspace, Mode::Blocklist, domains)?;
        }
        Mode::Allow => {}
    }
    access(workspace, vertical)
}

async fn get(workspace: &Path, vertical: Vertical, url: &str, accept: &str) -> Result<Vec<u8>> {
    crate::features::require(workspace, vertical.feature())?;
    let url = netwrd::compat::Url::parse(url)?;
    ensure!(
        url.host_str().is_some_and(|h| vertical.hosts().contains(&h)),
        "{} is not one of this page's sources",
        url.host_str().unwrap_or("")
    );
    let policy: Policy = crate::network::load(workspace)?;
    check_url(&policy, &url, Destination::Public)?;
    let client = crate::network::ephemeral_client(AGENT)?;
    let response = client
        .get(url.clone())
        .header(netwrd::compat::header::ACCEPT, accept)
        .send()
        .await
        .with_context(|| format!("{} did not answer", url.host_str().unwrap_or("")))?;
    let status = response.status();
    ensure!(status.is_success(), "{} answered {status}", url.host_str().unwrap_or(""));
    crate::network::read_limited(response, LIMIT).await
}

async fn json(workspace: &Path, vertical: Vertical, url: &str) -> Result<Value> {
    let body = get(workspace, vertical, url, "application/json").await?;
    serde_json::from_slice(&body).context("the source sent data Cascade could not read")
}

fn enc(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn field(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn clean(html: &str) -> String {
    let html = html
        .replace("&hellip;", "\u{2026}")
        .replace("&nbsp;", " ")
        .replace("&mdash;", "\u{2014}")
        .replace("&ndash;", "\u{2013}");
    html_to_text(&html).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    if let Some(space) = out.rfind(' ') {
        out.truncate(space);
    }
    out.push('\u{2026}');
    out
}

fn query(text: &str) -> Result<String> {
    let text = text.trim();
    ensure!(!text.is_empty() && text.chars().count() <= 300, "type a search of up to 300 characters");
    Ok(text.to_string())
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Quote {
    pub symbol: String,
    pub name: String,
    pub currency: String,
    pub exchange: String,
    pub kind: String,
    pub price: f64,
    pub previous: f64,
    pub change: f64,
    pub percent: f64,
    pub day_high: Option<f64>,
    pub day_low: Option<f64>,
    pub year_high: Option<f64>,
    pub year_low: Option<f64>,
    pub volume: Option<f64>,
    pub times: Vec<i64>,
    pub closes: Vec<f64>,
    pub opens: Vec<f64>,
    pub highs: Vec<f64>,
    pub lows: Vec<f64>,
    pub volumes: Vec<f64>,
}

fn interval(range: &str) -> Result<&'static str> {
    Ok(match range {
        "1d" => "5m",
        "5d" => "15m",
        "1mo" | "3mo" | "6mo" | "ytd" | "1y" => "1d",
        "5y" => "1wk",
        "max" => "1mo",
        _ => bail!("unknown chart range {range}"),
    })
}

fn symbol_ok(symbol: &str) -> Result<()> {
    ensure!(
        !symbol.is_empty()
            && symbol.len() <= 24
            && symbol.bytes().all(|b| b.is_ascii_alphanumeric() || b"^.=-_".contains(&b)),
        "{symbol} is not a ticker symbol"
    );
    Ok(())
}

pub async fn quote(workspace: &Path, symbol: &str, range: &str) -> Result<Quote> {
    symbol_ok(symbol)?;
    let every = interval(range)?;
    let data = json(
        workspace,
        Vertical::Finance,
        &format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{}?range={range}&interval={every}&includePrePost=false",
            enc(symbol)
        ),
    )
    .await?;
    let result = data.pointer("/chart/result/0").context("no market data for that symbol")?;
    let meta = &result["meta"];
    let number = |k: &str| meta.get(k).and_then(Value::as_f64);
    let price = number("regularMarketPrice").unwrap_or(0.0);
    let previous = if range == "1d" {
        number("previousClose").or(number("chartPreviousClose"))
    } else {
        number("chartPreviousClose")
    }
    .unwrap_or(price);
    let times: Vec<i64> =
        result["timestamp"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let series = |key: &str| -> Vec<Option<f64>> {
        result
            .pointer(&format!("/indicators/quote/0/{key}"))
            .and_then(Value::as_array)
            .map(|a| a.iter().map(Value::as_f64).collect())
            .unwrap_or_default()
    };
    let (raw, opens, highs, lows, volumes) =
        (series("close"), series("open"), series("high"), series("low"), series("volume"));
    let (mut t, mut c, mut o, mut hi, mut lo, mut vol) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, (time, close)) in times.iter().zip(raw).enumerate() {
        if let Some(close) = close {
            t.push(*time);
            c.push(close);
            let at = |s: &Vec<Option<f64>>| s.get(i).copied().flatten();
            let open = at(&opens).unwrap_or(close);
            o.push(open);
            hi.push(at(&highs).unwrap_or(close.max(open)).max(close.max(open)));
            lo.push(at(&lows).unwrap_or(close.min(open)).min(close.min(open)));
            vol.push(at(&volumes).unwrap_or(0.0));
        }
    }
    Ok(Quote {
        symbol: field(meta, "symbol"),
        name: [field(meta, "longName"), field(meta, "shortName"), field(meta, "symbol")]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default(),
        currency: field(meta, "currency"),
        exchange: field(meta, "fullExchangeName"),
        kind: field(meta, "instrumentType"),
        price,
        previous,
        change: price - previous,
        percent: if previous != 0.0 { (price - previous) / previous * 100.0 } else { 0.0 },
        day_high: number("regularMarketDayHigh"),
        day_low: number("regularMarketDayLow"),
        year_high: number("fiftyTwoWeekHigh"),
        year_low: number("fiftyTwoWeekLow"),
        volume: number("regularMarketVolume"),
        times: t,
        closes: c,
        opens: o,
        highs: hi,
        lows: lo,
        volumes: vol,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Ticker {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub kind: String,
}

pub async fn tickers(workspace: &Path, text: &str) -> Result<Vec<Ticker>> {
    let q = query(text)?;
    let data = json(
        workspace,
        Vertical::Finance,
        &format!(
            "https://query2.finance.yahoo.com/v1/finance/search?q={}&quotesCount=10&newsCount=0&listsCount=0",
            enc(&q)
        ),
    )
    .await?;
    Ok(data["quotes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|q| q.get("symbol").is_some())
        .map(|q| Ticker {
            symbol: field(q, "symbol"),
            name: [field(q, "longname"), field(q, "shortname")].into_iter().find(|s| !s.is_empty()).unwrap_or_default(),
            exchange: field(q, "exchDisp"),
            kind: field(q, "typeDisp"),
        })
        .collect())
}

pub const MARKETS: [(&str, &str); 8] = [
    ("^GSPC", "S&P 500"),
    ("^IXIC", "Nasdaq"),
    ("^DJI", "Dow Jones"),
    ("^FTSE", "FTSE 100"),
    ("^GDAXI", "DAX"),
    ("^N225", "Nikkei 225"),
    ("XU100.IS", "BIST 100"),
    ("GC=F", "Gold"),
];

#[derive(Debug, Clone, Serialize)]
pub struct Coin {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub price: f64,
    pub percent: f64,
    pub market_cap: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Markets {
    pub indices: Vec<Quote>,
    pub coins: Vec<Coin>,
    pub rates: Vec<(String, f64)>,
    pub rates_date: String,
    pub errors: Vec<String>,
}

pub async fn markets(workspace: &Path, base: &str) -> Result<Markets> {
    let base = if base.len() == 3 && base.bytes().all(|b| b.is_ascii_uppercase()) { base } else { "USD" };
    let mut out = Markets::default();
    let quotes = futures_util::future::join_all(MARKETS.iter().map(|(s, _)| quote(workspace, s, "1d"))).await;
    for ((_, label), result) in MARKETS.iter().zip(quotes) {
        match result {
            Ok(mut q) => {
                q.name = label.to_string();
                out.indices.push(q);
            }
            Err(e) => out.errors.push(format!("{label}: {e:#}")),
        }
    }
    let coins = json(
        workspace,
        Vertical::Finance,
        "https://api.coingecko.com/api/v3/coins/markets?vs_currency=usd&order=market_cap_desc&per_page=10&page=1",
    );
    let rates_url = format!("https://api.frankfurter.dev/v1/latest?base={base}");
    let rates = json(workspace, Vertical::Finance, &rates_url);
    let (coins, rates) = futures_util::future::join(coins, rates).await;
    match coins {
        Ok(list) => {
            out.coins = list
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| Coin {
                    id: field(c, "id"),
                    symbol: field(c, "symbol").to_uppercase(),
                    name: field(c, "name"),
                    price: c["current_price"].as_f64().unwrap_or(0.0),
                    percent: c["price_change_percentage_24h"].as_f64().unwrap_or(0.0),
                    market_cap: c["market_cap"].as_f64().unwrap_or(0.0),
                })
                .collect()
        }
        Err(e) => out.errors.push(format!("crypto: {e:#}")),
    }
    match rates {
        Ok(data) => {
            out.rates_date = field(&data, "date");
            out.rates = data["rates"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| v.as_f64().map(|v| (k.clone(), v)))
                .collect();
        }
        Err(e) => out.errors.push(format!("currencies: {e:#}")),
    }
    ensure!(
        !out.indices.is_empty() || !out.coins.is_empty() || !out.rates.is_empty(),
        "no market data came back: {}",
        out.errors.join("; ")
    );
    Ok(out)
}

pub fn watchlist(workspace: &Path, next: Option<Vec<String>>) -> Result<Vec<String>> {
    let path = workspace.join(".cascade").join("explore").join("watchlist.json");
    if let Some(list) = next {
        ensure!(list.len() <= 100, "a watchlist holds up to 100 symbols");
        for symbol in &list {
            symbol_ok(symbol)?;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::config::write_atomic(&path, &serde_json::to_vec(&list)?)?;
        return Ok(list);
    }
    Ok(std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| vec!["AAPL".into(), "MSFT".into(), "NVDA".into(), "BTC-USD".into()]))
}

#[derive(Debug, Clone, Serialize)]
pub struct Topic {
    pub title: String,
    pub url: String,
    pub also: String,
    pub summary: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Label {
    pub name: String,
    pub maker: String,
    pub sections: Vec<(String, String)>,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Study {
    pub title: String,
    pub authors: String,
    pub journal: String,
    pub year: String,
    pub url: String,
    pub open: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Health {
    pub topics: Vec<Topic>,
    pub labels: Vec<Label>,
    pub studies: Vec<Study>,
    pub errors: Vec<String>,
}

static DOCUMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<document rank="\d+" url="([^"]+)">(.*?)</document>"#).expect("valid"));
static CONTENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<content name="([A-Za-z]+)">(.*?)</content>"#).expect("valid"));

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

const LABEL_SECTIONS: [(&str, &str); 9] = [
    ("purpose", "Purpose"),
    ("indications_and_usage", "Uses"),
    ("dosage_and_administration", "How to take it"),
    ("warnings", "Warnings"),
    ("do_not_use", "Do not use"),
    ("ask_doctor", "Ask a doctor first"),
    ("stop_use", "Stop and ask a doctor"),
    ("adverse_reactions", "Side effects"),
    ("contraindications", "Contraindications"),
];

pub async fn health(workspace: &Path, text: &str) -> Result<Health> {
    let q = query(text)?;
    let words = q
        .split_whitespace()
        .filter(|w| w.len() > 2)
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>();
    let drug = words
        .iter()
        .map(|w| format!("openfda.generic_name:\"{w}\"+openfda.brand_name:\"{w}\""))
        .collect::<Vec<_>>()
        .join("+");
    let topics_url = format!("https://wsearch.nlm.nih.gov/ws/query?db=healthTopics&term={}&retmax=5", enc(&q));
    let studies_url = format!(
        "https://www.ebi.ac.uk/europepmc/webservices/rest/search?query={}&format=json&pageSize=8&resultType=lite",
        enc(&q)
    );
    let topics = get(workspace, Vertical::Health, &topics_url, "application/xml");
    let labels = async {
        if drug.is_empty() {
            return Ok(Value::Null);
        }
        json(
            workspace,
            Vertical::Health,
            &format!("https://api.fda.gov/drug/label.json?search={}&limit=2", enc(&drug).replace("%2B", "+")),
        )
        .await
    };
    let studies = json(workspace, Vertical::Health, &studies_url);
    let (topics, labels, studies) = tokio::join!(topics, labels, studies);
    let mut out = Health::default();
    match topics {
        Ok(body) => {
            let body = String::from_utf8_lossy(&body);
            for doc in DOCUMENT.captures_iter(&body) {
                let mut fields = std::collections::HashMap::new();
                for c in CONTENT.captures_iter(&doc[2]) {
                    fields.entry(c[1].to_string()).or_insert_with(|| clean(&unescape(&c[2])));
                }
                out.topics.push(Topic {
                    title: fields.get("title").cloned().unwrap_or_default(),
                    url: unescape(&doc[1]),
                    also: fields.get("altTitle").cloned().unwrap_or_default(),
                    summary: cut(
                        fields.get("FullSummary").or(fields.get("snippet")).map(String::as_str).unwrap_or_default(),
                        1400,
                    ),
                    source: fields.get("organizationName").cloned().unwrap_or_else(|| "MedlinePlus".into()),
                });
            }
        }
        Err(e) => out.errors.push(format!("MedlinePlus: {e:#}")),
    }
    match labels {
        Ok(Value::Null) => {}
        Ok(data) => {
            for label in data["results"].as_array().into_iter().flatten() {
                let sections = LABEL_SECTIONS
                    .iter()
                    .filter_map(|(key, title)| {
                        label[*key]
                            .as_array()
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .map(|s| (title.to_string(), cut(&clean(s), 900)))
                    })
                    .collect::<Vec<_>>();
                if sections.is_empty() {
                    continue;
                }
                let name = label
                    .pointer("/openfda/brand_name/0")
                    .and_then(Value::as_str)
                    .or(label.pointer("/openfda/generic_name/0").and_then(Value::as_str))
                    .unwrap_or("Medicine")
                    .to_string();
                let set = label.pointer("/openfda/spl_set_id/0").and_then(Value::as_str).unwrap_or_default();
                out.labels.push(Label {
                    name,
                    maker: label
                        .pointer("/openfda/manufacturer_name/0")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    sections,
                    url: if set.is_empty() {
                        String::new()
                    } else {
                        format!("https://dailymed.nlm.nih.gov/dailymed/search.cfm?query={set}")
                    },
                });
            }
        }
        Err(e) if format!("{e:#}").contains("404") => {}
        Err(e) => out.errors.push(format!("openFDA: {e:#}")),
    }
    match studies {
        Ok(data) => {
            for s in data.pointer("/resultList/result").and_then(Value::as_array).into_iter().flatten() {
                let id = field(s, "id");
                let source = field(s, "source");
                out.studies.push(Study {
                    title: clean(&field(s, "title")),
                    authors: cut(&field(s, "authorString"), 140),
                    journal: field(s, "journalTitle"),
                    year: field(s, "pubYear"),
                    url: if field(s, "pmid").is_empty() {
                        format!("https://europepmc.org/article/{source}/{id}")
                    } else {
                        format!("https://pubmed.ncbi.nlm.nih.gov/{}/", field(s, "pmid"))
                    },
                    open: field(s, "isOpenAccess") == "Y",
                    kind: field(s, "pubType"),
                });
            }
        }
        Err(e) => out.errors.push(format!("Europe PMC: {e:#}")),
    }
    ensure!(
        !out.topics.is_empty() || !out.labels.is_empty() || !out.studies.is_empty() || out.errors.is_empty(),
        "the health sources did not answer: {}",
        out.errors.join("; ")
    );
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Paper {
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub venue: String,
    pub citations: Option<i64>,
    pub summary: String,
    pub url: String,
    pub pdf: String,
    pub doi: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Relevance,
    Cited,
    Newest,
}

fn abstract_of(index: &Value) -> String {
    let Some(map) = index.as_object() else { return String::new() };
    let mut words: Vec<(i64, &str)> = Vec::new();
    for (word, positions) in map {
        for p in positions.as_array().into_iter().flatten().filter_map(Value::as_i64) {
            words.push((p, word));
        }
    }
    words.sort_by_key(|w| w.0);
    cut(&words.into_iter().map(|w| w.1).collect::<Vec<_>>().join(" "), 1500)
}

static ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<entry>(.*?)</entry>").expect("valid"));

fn tag(block: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    block
        .find(&open)
        .and_then(|a| {
            block[a + open.len()..].find(&close).map(|b| block[a + open.len()..a + open.len() + b].to_string())
        })
        .map(|s| unescape(s.trim()))
        .unwrap_or_default()
}

pub async fn papers(workspace: &Path, text: &str, source: &str, sort: Sort) -> Result<Vec<Paper>> {
    let q = query(text)?;
    if source == "arxiv" {
        let order = match sort {
            Sort::Newest => "&sortBy=submittedDate&sortOrder=descending",
            _ => "&sortBy=relevance",
        };
        let terms = q
            .split_whitespace()
            .map(|w| format!("all:{}", enc(w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-'))))
            .filter(|t| t.len() > 4)
            .collect::<Vec<_>>()
            .join("+AND+");
        ensure!(!terms.is_empty(), "type a few words to search arXiv");
        let body = get(
            workspace,
            Vertical::Academic,
            &format!("https://export.arxiv.org/api/query?search_query={terms}&start=0&max_results=20{order}"),
            "application/atom+xml",
        )
        .await?;
        let body = String::from_utf8_lossy(&body);
        return Ok(ENTRY
            .captures_iter(&body)
            .map(|e| {
                let block = &e[1];
                let id = tag(block, "id");
                let authors =
                    block.split("<author>").skip(1).map(|a| tag(a, "name")).filter(|a| !a.is_empty()).collect();
                let published = tag(block, "published");
                Paper {
                    title: tag(block, "title").split_whitespace().collect::<Vec<_>>().join(" "),
                    authors,
                    year: published.get(..4).and_then(|y| y.parse().ok()),
                    venue: "arXiv".into(),
                    citations: None,
                    summary: cut(&tag(block, "summary").split_whitespace().collect::<Vec<_>>().join(" "), 1500),
                    pdf: id.replace("/abs/", "/pdf/"),
                    url: id,
                    doi: String::new(),
                    source: "arXiv".into(),
                }
            })
            .collect());
    }
    let order = match sort {
        Sort::Relevance => "",
        Sort::Cited => "&sort=cited_by_count:desc",
        Sort::Newest => "&sort=publication_date:desc",
    };
    let words = q.replace([',', '|', ':'], " ");
    let data = json(workspace, Vertical::Academic, &format!("https://api.openalex.org/works?filter=title_and_abstract.search:{}&per-page=20{order}&select=id,title,publication_year,cited_by_count,authorships,primary_location,open_access,abstract_inverted_index,doi", enc(&words))).await?;
    Ok(data["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| {
            let doi = field(w, "doi");
            Paper {
                title: clean(&field(w, "title")),
                authors: w["authorships"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a.pointer("/author/display_name").and_then(Value::as_str))
                    .take(12)
                    .map(str::to_string)
                    .collect(),
                year: w["publication_year"].as_i64(),
                venue: w
                    .pointer("/primary_location/source/display_name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                citations: w["cited_by_count"].as_i64(),
                summary: abstract_of(&w["abstract_inverted_index"]),
                url: if doi.is_empty() { field(w, "id") } else { doi.clone() },
                pdf: w.pointer("/open_access/oa_url").and_then(Value::as_str).unwrap_or_default().to_string(),
                doi,
                source: "OpenAlex".into(),
            }
        })
        .collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct Patent {
    pub number: String,
    pub title: String,
    pub snippet: String,
    pub assignee: String,
    pub inventors: String,
    pub priority: String,
    pub filed: String,
    pub granted: String,
    pub published: String,
    pub url: String,
    pub pdf: String,
}

pub async fn patents(workspace: &Path, text: &str, sort: Sort) -> Result<(usize, Vec<Patent>)> {
    let q = query(text)?;
    let order = match sort {
        Sort::Newest => "&sort=new",
        _ => "",
    };
    let inner = format!("q={}&num=20{order}", enc(&q));
    let data =
        json(workspace, Vertical::Patents, &format!("https://patents.google.com/xhr/query?url={}&exp=", enc(&inner)))
            .await?;
    let total = data.pointer("/results/total_num_results").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut out = Vec::new();
    for cluster in data.pointer("/results/cluster").and_then(Value::as_array).into_iter().flatten() {
        for r in cluster["result"].as_array().into_iter().flatten() {
            let p = &r["patent"];
            let id = field(r, "id");
            let pdf = field(p, "pdf");
            out.push(Patent {
                number: field(p, "publication_number"),
                title: clean(&field(p, "title")),
                snippet: clean(&field(p, "snippet")),
                assignee: clean(&field(p, "assignee")),
                inventors: clean(&field(p, "inventor")),
                priority: field(p, "priority_date"),
                filed: field(p, "filing_date"),
                granted: field(p, "grant_date"),
                published: field(p, "publication_date"),
                url: if id.is_empty() { String::new() } else { format!("https://patents.google.com/{id}") },
                pdf: if pdf.is_empty() {
                    String::new()
                } else {
                    format!("https://patentimages.storage.googleapis.com/{pdf}")
                },
            });
        }
    }
    Ok((total, out))
}

#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

pub async fn overview(
    workspace: &Path,
    question: &str,
    sources: Vec<Source>,
    model: Option<&str>,
    space: Option<&str>,
) -> Result<String> {
    ensure!(!sources.is_empty(), "there is nothing to summarize yet");
    let items = sources
        .into_iter()
        .take(10)
        .map(|s| crate::se::engines::item(cut(&s.title, 300), s.url, cut(&s.snippet, 1600), "explore"))
        .collect();
    let results = crate::se::Results {
        query: cut(question, 300),
        category: crate::se::Category::All,
        items,
        blocked: Default::default(),
        engines: Vec::new(),
        similar: Vec::new(),
        cached: false,
        millis: 0,
    };
    let guidance = space
        .and_then(|id| crate::spaces::instructions(&crate::config::load(workspace).unwrap_or_default().spaces, id));
    crate::se::overview_with(workspace, &results, model, guidance.as_deref()).await
}
