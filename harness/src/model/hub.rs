//! The Hugging Face hub: the access token sealed in the vault, search, model files and README, and download addresses,
//! with names checked before any request.

use crate::network::{self, Destination};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use url::Url;

const HUB: &str = "https://huggingface.co";
const LISTING_BYTES: usize = 8 << 20;
const AVATAR_BYTES: usize = 512 << 10;
const TASKS: [&str; 5] =
    ["text-generation", "image-text-to-text", "feature-extraction", "automatic-speech-recognition", "any"];
const FORMATS: [&str; 3] = ["gguf", "safetensors", "any"];
const SORTS: [&str; 4] = ["trendingScore", "downloads", "likes", "lastModified"];

/// The Hugging Face access token, sealed in the vault like provider keys; cached after the first read.
const TOKEN_ID: &str = "hub-token";
static TOKEN: Mutex<Option<Option<extras::zeroize::Zeroizing<String>>>> = Mutex::new(None);

pub fn token(workspace: &Path) -> Option<extras::zeroize::Zeroizing<String>> {
    let mut cached = TOKEN.lock().unwrap_or_else(|e| e.into_inner());
    cached.get_or_insert_with(|| crate::api::key(workspace, TOKEN_ID).ok().flatten()).clone()
}

/// Stores (or with `None`, forgets) the token used for gated and private models.
pub fn set_token(workspace: &Path, token: Option<&str>) -> Result<()> {
    match token.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => {
            ensure!(t.starts_with("hf_"), "a Hugging Face token starts with hf_");
            crate::api::set_key(workspace, TOKEN_ID, t)?;
        }
        None => {
            crate::api::remove_key(workspace, TOKEN_ID)?;
        }
    }
    *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// The account the stored token belongs to, asked from the hub.
pub async fn whoami(workspace: &Path) -> Result<Option<String>> {
    let Some(t) = token(workspace) else { return Ok(None) };
    let url = Url::parse(&format!("{HUB}/api/whoami-v2"))?;
    let response = network::client(Destination::Public)
        .get(url)
        .bearer_auth(t.as_str())
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .context("could not reach the hub")?;
    let body = network::read_limited(
        network::ensure_success(response).await.context("the hub did not accept the token")?,
        1 << 20,
    )
    .await?;
    let value: serde_json::Value = serde_json::from_slice(&body)?;
    Ok(value.get("name").and_then(|n| n.as_str()).map(str::to_string))
}

/// The Authorization header for a request to the hub itself (never to the storage it redirects to).
pub fn bearer(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    if !(host == "huggingface.co" || host == "hf.co") {
        return None;
    }
    let cached = TOKEN.lock().unwrap_or_else(|e| e.into_inner());
    cached.as_ref()?.as_ref().map(|t| format!("Bearer {}", t.as_str()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HubModel {
    pub id: String,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub likes: u64,
    #[serde(default)]
    pub pipeline_tag: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, alias = "createdAt")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing)]
    gguf: Option<GgufMeta>,
    #[serde(default, skip_serializing)]
    config: Option<ConfigMeta>,
    /// The model's architecture: the GGUF `general.architecture`, else the config's `model_type`.
    #[serde(default)]
    pub architecture: Option<String>,
    /// Whether the local engine runs this architecture; `None` when the hub does not say which it is.
    #[serde(default)]
    pub compatible: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct GgufMeta {
    #[serde(default)]
    architecture: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ConfigMeta {
    #[serde(default)]
    model_type: Option<String>,
}

impl HubModel {
    /// Fills `architecture` and `compatible` from the hub's GGUF and config summaries.
    fn classify(mut self) -> Self {
        let gguf = self.gguf.take().and_then(|g| g.architecture);
        let model_type = self.config.take().and_then(|c| c.model_type);
        self.compatible = match (&gguf, &model_type) {
            (Some(arch), _) => Some(inference_engine::engine::recipe::runs_gguf(arch)),
            (None, Some(kind)) => Some(inference_engine::engine::hf::runs_safetensors(kind)),
            _ => None,
        };
        self.architecture = gguf.or(model_type);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HubFile {
    pub name: String,
    pub bytes: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct RepoInfo {
    #[serde(default)]
    siblings: Vec<Sibling>,
}

#[derive(Debug, Deserialize)]
struct Sibling {
    rfilename: String,
    #[serde(default)]
    size: Option<u64>,
}

pub fn valid_repo(id: &str) -> bool {
    let mut parts = id.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    [owner, name].iter().all(|part| {
        !part.is_empty()
            && part.len() <= 96
            && !part.starts_with('.')
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    })
}

pub fn valid_owner(owner: &str) -> bool {
    !owner.is_empty()
        && owner.len() <= 96
        && !owner.starts_with('.')
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

async fn get(workspace: &Path, url: &Url, limit: usize) -> Result<Vec<u8>> {
    let policy = network::load(workspace)?;
    network::check_url(&policy, url, Destination::Public)?;
    let mut request = network::client(Destination::Public).get(url.clone());
    token(workspace);
    if let Some(auth) = bearer(url) {
        request = request.header(netwrd::compat::header::AUTHORIZATION, auth);
    }
    let response = request
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .with_context(|| format!("could not reach {}", url.host_str().unwrap_or("the hub")))?;
    network::read_limited(network::ensure_success(response).await?, limit).await
}

pub async fn search(workspace: &Path, query: &str, task: &str, format: &str, sort: &str) -> Result<Vec<HubModel>> {
    ensure!(
        query.len() <= 200 && !query.chars().any(char::is_control),
        "the search text is too long or contains control characters"
    );
    ensure!(TASKS.contains(&task) && FORMATS.contains(&format) && SORTS.contains(&sort), "unsupported search filter");
    let mut url = Url::parse(&format!("{HUB}/api/models"))?;
    {
        let mut pairs = url.query_pairs_mut();
        if !query.trim().is_empty() {
            pairs.append_pair("search", query.trim());
        }
        if task != "any" {
            pairs.append_pair("pipeline_tag", task);
        }
        if format != "any" {
            pairs.append_pair("filter", format);
        }
        pairs.append_pair("sort", sort).append_pair("direction", "-1").append_pair("limit", "50");
        // Expanding replaces the default fields, so the listed ones are asked for again.
        for field in ["downloads", "likes", "pipeline_tag", "tags", "createdAt", "gguf", "config"] {
            pairs.append_pair("expand[]", field);
        }
    }
    let body = get(workspace, &url, LISTING_BYTES).await?;
    let models: Vec<HubModel> = serde_json::from_slice(&body).context("the hub returned an unexpected model list")?;
    Ok(models.into_iter().filter(|m| valid_repo(&m.id)).map(HubModel::classify).collect())
}

pub async fn files(workspace: &Path, repo: &str) -> Result<Vec<HubFile>> {
    ensure!(valid_repo(repo), "invalid repository id: {repo}");
    let url = Url::parse(&format!("{HUB}/api/models/{repo}?blobs=true"))?;
    let body = get(workspace, &url, LISTING_BYTES).await?;
    let info: RepoInfo = serde_json::from_slice(&body).context("the hub returned an unexpected repository listing")?;
    let mut out: Vec<HubFile> = info
        .siblings
        .into_iter()
        .filter(|s| {
            let lower = s.rfilename.to_ascii_lowercase();
            (lower.ends_with(".gguf") || lower.ends_with(".safetensors"))
                && !s.rfilename.contains("..")
                && !s.rfilename.starts_with('/')
        })
        .map(|s| HubFile { name: s.rfilename, bytes: s.size })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// The model card (README.md) of a repository, at most 256 KB.
pub async fn readme(workspace: &Path, repo: &str) -> Result<String> {
    ensure!(valid_repo(repo), "invalid repository id: {repo}");
    let url = Url::parse(&format!("{HUB}/{repo}/raw/main/README.md"))?;
    let body = get(workspace, &url, 256 << 10).await?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Reads a repository's `config.json` (256 KB at most). Training uses it to take a model's architecture.
pub async fn config(workspace: &Path, repo: &str) -> Result<serde_json::Value> {
    ensure!(valid_repo(repo), "invalid repository id: {repo}");
    let url = Url::parse(&format!("{HUB}/{repo}/raw/main/config.json"))?;
    let body = get(workspace, &url, 256 << 10).await?;
    serde_json::from_slice(&body).context("this repository has no readable config.json; pick a safetensors model")
}

pub fn download_url(repo: &str, file: &str) -> Result<Url> {
    ensure!(valid_repo(repo), "invalid repository id: {repo}");
    if file.is_empty()
        || file.contains("..")
        || file.starts_with('/')
        || file.contains('\\')
        || file.chars().any(char::is_control)
    {
        bail!("invalid file name: {file}");
    }
    let mut url = Url::parse(&format!("{HUB}/{repo}/resolve/main/"))?;
    url.path_segments_mut().map_err(|_| anyhow::anyhow!("invalid hub URL"))?.pop_if_empty().extend(file.split('/'));
    Ok(url)
}

#[derive(Debug, Deserialize)]
struct Avatar {
    #[serde(rename = "avatarUrl")]
    avatar_url: String,
}

pub async fn avatar(workspace: &Path, owner: &str) -> Result<Option<String>> {
    ensure!(valid_owner(owner), "invalid owner name");
    for kind in ["organizations", "users"] {
        let url = Url::parse(&format!("{HUB}/api/{kind}/{owner}/avatar"))?;
        let Ok(body) = get(workspace, &url, 64 << 10).await else { continue };
        let Ok(found) = serde_json::from_slice::<Avatar>(&body) else { continue };
        let image_url = Url::parse(HUB)?.join(&found.avatar_url)?;
        let host = image_url.host_str().unwrap_or("");
        ensure!(
            image_url.scheme() == "https" && (host == "huggingface.co" || host.ends_with(".huggingface.co")),
            "the avatar is hosted outside huggingface.co"
        );
        let bytes = get(workspace, &image_url, AVATAR_BYTES).await?;
        let media = sniff_image(&bytes).context("the avatar is not a PNG, JPEG, GIF, WebP or SVG image")?;
        if media == "image/svg+xml" {
            return Ok(None);
        }
        return Ok(Some(format!("data:{media};base64,{}", crate::api::base64(&bytes))));
    }
    Ok(None)
}

fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.iter().take(256).copied().collect::<Vec<u8>>().windows(4).any(|w| w == b"<svg") {
        Some("image/svg+xml")
    } else {
        None
    }
}
