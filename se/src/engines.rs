//! The search engines SE asks: their requests and result parsing for web, images, videos, news and shopping.

use super::{Item, SafeSearch};
use anyhow::{Context, Result, bail, ensure};
use netwrd::compat::header::{ACCEPT, ACCEPT_LANGUAGE, REFERER};
use netwrd::compat::{Client, Url};
use netwrd::{Destination, Policy, check_url};
use serde_json::{Value, json};

const PAGE_LIMIT: usize = 2 * 1024 * 1024;

pub struct Ctx<'a> {
    pub policy: &'a Policy,
    pub client: &'a Client,
    pub language: &'a str,
    pub safe: SafeSearch,
}

async fn get(ctx: &Ctx<'_>, url: Url, accept: &str, referer: Option<&str>) -> Result<String> {
    check_url(ctx.policy, &url, Destination::Public)?;
    let mut request = ctx.client.get(url.clone()).header(ACCEPT, accept).header(ACCEPT_LANGUAGE, ctx.language);
    if let Some(referer) = referer {
        request = request.header(REFERER, referer);
    }
    let response = request.send().await.with_context(|| format!("{} did not answer", url.host_str().unwrap_or("")))?;
    let status = response.status();
    ensure!(status.is_success(), "{} answered {status}", url.host_str().unwrap_or(""));
    let body = netwrd::read_limited(response, PAGE_LIMIT).await?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

async fn get_json(ctx: &Ctx<'_>, url: Url, referer: Option<&str>) -> Result<Value> {
    let text = get(ctx, url, "application/json,text/javascript;q=0.9,*/*;q=0.1", referer).await?;
    serde_json::from_str(&text).context("the engine answered with invalid JSON")
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(|s| netwrd::fetch::html_to_text(s).split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

fn https(raw: &str) -> Option<String> {
    let absolute = if raw.starts_with("//") { format!("https:{raw}") } else { raw.to_string() };
    let url = Url::parse(&absolute).ok()?;
    (url.scheme() == "https" && url.host_str().is_some() && url.username().is_empty()).then(|| url.to_string())
}

pub fn item(title: String, url: String, snippet: String, engine: &str) -> Item {
    Item {
        title,
        url,
        snippet,
        engines: vec![engine.to_string()],
        thumbnail: None,
        published: None,
        source: None,
        extra: Value::Null,
        flags: Vec::new(),
        score: 0.0,
    }
}

pub async fn duckduckgo_token(ctx: &Ctx<'_>, query: &str) -> Result<String> {
    let mut url = Url::parse("https://duckduckgo.com/")?;
    url.query_pairs_mut().append_pair("q", query).append_pair("ia", "web");
    let page = get(ctx, url, "text/html,*/*;q=0.8", None).await?;
    for marker in ["vqd=\"", "vqd='", "\"vqd\":\"", "vqd="] {
        if let Some(at) = page.find(marker) {
            let token: String = page[at + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if token.len() >= 8 {
                return Ok(token);
            }
        }
    }
    bail!("DuckDuckGo did not return a search token")
}

fn duckduckgo_url(kind: &str, query: &str, token: &str, safe: SafeSearch) -> Result<Url> {
    let mut url = Url::parse(&format!("https://duckduckgo.com/{kind}.js"))?;
    let kp = match safe {
        SafeSearch::Strict => "1",
        SafeSearch::Moderate => "-1",
        SafeSearch::Off => "-2",
    };
    url.query_pairs_mut()
        .append_pair("l", "wt-wt")
        .append_pair("o", "json")
        .append_pair("q", query)
        .append_pair("vqd", token)
        .append_pair("p", kp)
        .append_pair("f", ",,,,,");
    Ok(url)
}

pub async fn duckduckgo_images(ctx: &Ctx<'_>, query: &str) -> Result<Vec<Item>> {
    let token = duckduckgo_token(ctx, query).await?;
    let data = get_json(ctx, duckduckgo_url("i", query, &token, ctx.safe)?, Some("https://duckduckgo.com/")).await?;
    Ok(data
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let page = https(r.get("url")?.as_str()?)?;
            let image = https(r.get("image")?.as_str()?)?;
            let mut out = item(text(r, "title"), page, String::new(), "duckduckgo");
            out.thumbnail = r.get("thumbnail").and_then(Value::as_str).and_then(https);
            out.source = Some(text(r, "source"));
            out.extra = json!({ "image": image, "width": r.get("width"), "height": r.get("height") });
            Some(out)
        })
        .take(60)
        .collect())
}

pub async fn commons_images(ctx: &Ctx<'_>, query: &str) -> Result<Vec<Item>> {
    let mut url = Url::parse("https://commons.wikimedia.org/w/api.php")?;
    url.query_pairs_mut()
        .append_pair("action", "query")
        .append_pair("format", "json")
        .append_pair("generator", "search")
        .append_pair("gsrnamespace", "6")
        .append_pair("gsrlimit", "30")
        .append_pair("gsrsearch", query)
        .append_pair("prop", "imageinfo")
        .append_pair("iiprop", "url|size|mime")
        .append_pair("iiurlwidth", "400");
    let data = get_json(ctx, url, None).await?;
    let mut out: Vec<(i64, Item)> = data
        .pointer("/query/pages")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|pages| pages.values())
        .filter_map(|page| {
            let info = page.get("imageinfo")?.as_array()?.first()?;
            let mime = info.get("mime").and_then(Value::as_str).unwrap_or("");
            if !mime.starts_with("image/") {
                return None;
            }
            let title = page.get("title").and_then(Value::as_str).unwrap_or("").trim_start_matches("File:").to_string();
            let mut entry = item(title, https(info.get("descriptionurl")?.as_str()?)?, String::new(), "wikimedia");
            entry.thumbnail = info.get("thumburl").and_then(Value::as_str).and_then(https);
            entry.source = Some("Wikimedia Commons".into());
            entry.extra = json!({ "image": info.get("url"), "width": info.get("width"), "height": info.get("height"), "license": "see source page" });
            Some((page.get("index").and_then(Value::as_i64).unwrap_or(999), entry))
        })
        .collect();
    out.sort_by_key(|(index, _)| *index);
    Ok(out.into_iter().map(|(_, entry)| entry).collect())
}

pub async fn duckduckgo_videos(ctx: &Ctx<'_>, query: &str) -> Result<Vec<Item>> {
    let token = duckduckgo_token(ctx, query).await?;
    let data = get_json(ctx, duckduckgo_url("v", query, &token, ctx.safe)?, Some("https://duckduckgo.com/")).await?;
    Ok(data
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let mut out =
                item(text(r, "title"), https(r.get("content")?.as_str()?)?, text(r, "description"), "duckduckgo");
            out.thumbnail =
                r.pointer("/images/medium").or(r.pointer("/images/small")).and_then(Value::as_str).and_then(https);
            out.published = r.get("published").and_then(Value::as_str).map(str::to_string);
            out.source = Some(text(r, "publisher"));
            out.extra = json!({ "duration": r.get("duration"), "views": r.pointer("/statistics/viewCount") });
            Some(out)
        })
        .take(40)
        .collect())
}

pub async fn sepia_videos(ctx: &Ctx<'_>, query: &str) -> Result<Vec<Item>> {
    let mut url = Url::parse("https://sepiasearch.org/api/v1/search/videos")?;
    url.query_pairs_mut()
        .append_pair("search", query)
        .append_pair("start", "0")
        .append_pair("count", "20")
        .append_pair("sort", "-match")
        .append_pair("nsfw", if ctx.safe == SafeSearch::Off { "both" } else { "false" });
    let data = get_json(ctx, url, None).await?;
    Ok(data
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let mut out = item(
                text(r, "name"),
                https(r.get("url")?.as_str()?)?,
                text(r, "description").chars().take(300).collect(),
                "peertube",
            );
            out.thumbnail = r.get("thumbnailUrl").and_then(Value::as_str).and_then(https);
            out.published = r.get("publishedAt").and_then(Value::as_str).map(str::to_string);
            out.source = r.pointer("/account/displayName").and_then(Value::as_str).map(str::to_string);
            out.extra = json!({ "duration": r.get("duration") });
            Some(out)
        })
        .collect())
}

fn tag<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}");
    let start = block.find(&open)?;
    let after = &block[start + open.len()..];
    let content_start = after.find('>')? + 1;
    let close = format!("</{name}>");
    let end = after[content_start..].find(&close)?;
    Some(after[content_start..content_start + end].trim())
}

fn cdata(value: &str) -> String {
    let inner = value.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(value);
    netwrd::fetch::html_to_text(&netwrd::fetch::html_to_text(inner)).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_rss(body: &str, engine: &str) -> Vec<Item> {
    let mut out = Vec::new();
    for block in body.split("<item>").skip(1).take(60) {
        let block = block.split("</item>").next().unwrap_or(block);
        let Some(link) = tag(block, "link").map(cdata).and_then(|l| https(&l)) else { continue };
        let mut entry = item(
            tag(block, "title").map(cdata).unwrap_or_default(),
            link,
            tag(block, "description").map(cdata).unwrap_or_default().chars().take(400).collect(),
            engine,
        );
        entry.published = tag(block, "pubDate").map(cdata);
        entry.source = tag(block, "source").map(cdata);
        out.push(entry);
    }
    out
}

pub async fn google_news(ctx: &Ctx<'_>, query: &str) -> Result<Vec<Item>> {
    let mut url = Url::parse("https://news.google.com/rss/search")?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("hl", "en-US")
        .append_pair("gl", "US")
        .append_pair("ceid", "US:en");
    Ok(parse_rss(&get(ctx, url, "application/rss+xml,application/xml;q=0.9,*/*;q=0.1", None).await?, "google-news"))
}

pub async fn bing_news(ctx: &Ctx<'_>, query: &str) -> Result<Vec<Item>> {
    let mut url = Url::parse("https://www.bing.com/news/search")?;
    url.query_pairs_mut().append_pair("q", query).append_pair("format", "rss");
    Ok(parse_rss(&get(ctx, url, "application/rss+xml,application/xml;q=0.9,*/*;q=0.1", None).await?, "bing-news"))
}

pub const SHOPS: &[&str] = &[
    "amazon.",
    "ebay.",
    "etsy.com",
    "aliexpress.",
    "walmart.com",
    "bestbuy.com",
    "target.com",
    "newegg.com",
    "ikea.com",
    "zalando.",
    "otto.de",
    "hepsiburada.com",
    "trendyol.com",
    "n11.com",
    "akakce.com",
    "cimri.com",
    "mediamarkt.",
    "idealo.",
    "rakuten.",
    "temu.com",
    "shein.com",
    "bol.com",
    "fnac.",
    "argos.co.uk",
    "currys.co.uk",
    "costco.com",
    "homedepot.com",
    "wayfair.com",
];

pub fn is_shop(url: &str) -> bool {
    let host = Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
    SHOPS.iter().any(|shop| {
        if shop.ends_with('.') {
            host.contains(&format!(".{shop}")) || host.starts_with(shop)
        } else {
            host == *shop || host.ends_with(&format!(".{shop}"))
        }
    })
}

pub fn price(text: &str) -> Option<String> {
    let symbols = ['$', '€', '£', '₺', '¥'];
    for (index, c) in text.char_indices() {
        if symbols.contains(&c) {
            let rest: String = text[index + c.len_utf8()..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' '))
                .collect();
            let digits = rest.trim();
            if digits.chars().any(|c| c.is_ascii_digit()) {
                return Some(format!("{c}{digits}"));
            }
            let before: String = text[..index]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' '))
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let before = before.trim();
            if before.chars().any(|c| c.is_ascii_digit()) {
                return Some(format!("{before} {c}"));
            }
        }
    }
    for code in ["TL", "USD", "EUR", "GBP"] {
        if let Some(at) = text.find(&format!(" {code}")) {
            let before: String = text[..at]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if !before.is_empty() {
                return Some(format!("{before} {code}"));
            }
        }
    }
    None
}

const NOMINATIM_AGENT: &str = concat!("Cascade/", env!("CARGO_PKG_VERSION"), " (local desktop search)");

pub async fn places(policy: &Policy, query: &str, language: &str) -> Result<Vec<Item>> {
    let client = netwrd::ephemeral_client(NOMINATIM_AGENT)?;
    let ctx = Ctx { policy, client: &client, language, safe: SafeSearch::Moderate };
    let mut nominatim = Url::parse("https://nominatim.openstreetmap.org/search")?;
    nominatim.query_pairs_mut().append_pair("q", query).append_pair("format", "jsonv2").append_pair("limit", "10");
    let mut photon = Url::parse("https://photon.komoot.io/api/")?;
    photon.query_pairs_mut().append_pair("q", query).append_pair("limit", "10");
    let (first, second) = tokio::join!(get_json(&ctx, nominatim, None), get_json(&ctx, photon, None));
    let mut out = Vec::new();
    if let Ok(Value::Array(rows)) = &first {
        for row in rows {
            let (Some(lat), Some(lon)) = (
                row.get("lat").and_then(Value::as_str).and_then(|v| v.parse::<f64>().ok()),
                row.get("lon").and_then(Value::as_str).and_then(|v| v.parse::<f64>().ok()),
            ) else {
                continue;
            };
            let mut entry = item(
                text(row, "display_name"),
                format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}"),
                format!("{} {}", text(row, "category"), text(row, "type")),
                "nominatim",
            );
            entry.extra = json!({ "lat": lat, "lon": lon, "bbox": row.get("boundingbox") });
            out.push(entry);
        }
    }
    if let Ok(data) = &second {
        for feature in data.get("features").and_then(Value::as_array).into_iter().flatten() {
            let Some(coordinates) = feature.pointer("/geometry/coordinates").and_then(Value::as_array) else {
                continue;
            };
            let (Some(lon), Some(lat)) =
                (coordinates.first().and_then(Value::as_f64), coordinates.get(1).and_then(Value::as_f64))
            else {
                continue;
            };
            let p = feature.get("properties").cloned().unwrap_or(Value::Null);
            let name = [text(&p, "name"), text(&p, "street"), text(&p, "city"), text(&p, "country")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if out.iter().any(|e: &Item| {
                (e.extra["lat"].as_f64().unwrap_or(0.0) - lat).abs() < 0.0005
                    && (e.extra["lon"].as_f64().unwrap_or(0.0) - lon).abs() < 0.0005
            }) {
                continue;
            }
            let mut entry = item(
                name,
                format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}"),
                format!("{} {}", text(&p, "osm_key"), text(&p, "osm_value")),
                "photon",
            );
            entry.extra = json!({ "lat": lat, "lon": lon });
            out.push(entry);
        }
    }
    if out.is_empty() {
        first?;
        second?;
    }
    Ok(out)
}
