//! Provider APIs: the built-in and custom providers (OpenAI, Anthropic, Gemini, OpenRouter, local servers and others),
//! their keys sealed in the vault, and one way to ask any of them for a chat answer with images, tools and streamed
//! reasoning.

use crate::network::{self, Destination};
use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use netwrd::compat::Url;
use netwrd::compat::header::HeaderValue;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;
use url::Host;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
const ANTHROPIC_MAX_TOKENS: u32 = 4096;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProviderKind {
    OpenAI,
    OpenAICompatible,
    Anthropic,
    Ollama,
    ElevenLabs,
}

impl ProviderKind {
    pub fn parse(value: &str) -> Result<Self> {
        match value.to_ascii_lowercase().as_str() {
            "openai" => Ok(Self::OpenAI),
            "openai-compatible" | "compatible" => Ok(Self::OpenAICompatible),
            "anthropic" => Ok(Self::Anthropic),
            "ollama" => Ok(Self::Ollama),
            "elevenlabs" => Ok(Self::ElevenLabs),
            _ => bail!("unsupported provider kind: {value}"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAI => "openai",
            Self::OpenAICompatible => "openai-compatible",
            Self::Anthropic => "anthropic",
            Self::Ollama => "ollama",
            Self::ElevenLabs => "elevenlabs",
        }
    }

    pub fn chats(self) -> bool {
        self != Self::ElevenLabs
    }

    fn allows_loopback(self) -> bool {
        matches!(self, Self::Ollama | Self::OpenAICompatible)
    }
}

fn enabled_default() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSpec {
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key_env: Option<String>,
    pub default_model: Option<String>,
    pub wire_api: Option<String>,
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    #[serde(default)]
    pub domains: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderStore {
    pub active: Option<String>,
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderSpec>,
}

#[derive(Debug, Clone)]
pub struct ProviderInput {
    pub id: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key_env: Option<String>,
    pub default_model: Option<String>,
}

#[derive(Subcommand, Debug)]
pub enum ApiCommand {
    List,
    Add {
        id: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        base_url: String,
        #[arg(long)]
        api_key_env: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
    Remove {
        id: String,
    },
    Use {
        id: String,
        #[arg(long)]
        model: Option<String>,
    },
    Test {
        id: Option<String>,
    },
    Models {
        id: Option<String>,
    },
    Ask {
        id: Option<String>,
        #[arg(long)]
        model: Option<String>,
        prompt: String,
    },
}

pub async fn handle(workspace: &Path, cmd: ApiCommand) -> Result<()> {
    match cmd {
        ApiCommand::List => {
            let store = load(workspace)?;
            for (id, p) in store.providers.iter() {
                let active = store.active.as_deref() == Some(id.as_str());
                let model = p.default_model.as_deref().unwrap_or("-");
                let state = if p.enabled { "" } else { "\tdisabled" };
                println!("{}\t{}\t{}\t{}{}", if active { "*" } else { " " }, id, p.kind.as_str(), model, state);
            }
        }
        ApiCommand::Add { id, kind, base_url, api_key_env, model } => {
            let spec = upsert(
                workspace,
                ProviderInput { id, kind: ProviderKind::parse(&kind)?, base_url, api_key_env, default_model: model },
                false,
            )?;
            println!("saved {}", spec.name);
        }
        ApiCommand::Remove { id } => {
            let mut store = load(workspace)?;
            if store.providers.remove(&id).is_none() {
                bail!("provider not found: {id}");
            }
            if store.active.as_deref() == Some(id.as_str()) {
                store.active = store.providers.keys().next().cloned();
            }
            save(workspace, &store)?;
        }
        ApiCommand::Use { id, model } => {
            let mut store = load(workspace)?;
            let p = store.providers.get_mut(&id).context("provider not found")?;
            if let Some(model) = model {
                p.default_model = Some(validate_model_name(&model)?);
            }
            parse_base_url(p.kind, &p.base_url)?;
            p.enabled = true;
            store.active = Some(id);
            save(workspace, &store)?;
        }
        ApiCommand::Test { id } => {
            let found = models(workspace, id.as_deref()).await?;
            println!("ok ({} models)", found.len());
        }
        ApiCommand::Models { id } => {
            for model in models(workspace, id.as_deref()).await? {
                println!("{model}");
            }
        }
        ApiCommand::Ask { id, model, prompt } => {
            println!("{}", ask(workspace, id.as_deref(), model.as_deref(), None, &[], &prompt).await?);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInput {
    pub media_type: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct AskOptions {
    pub reasoning: Option<crate::config::Effort>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub images: Vec<ImageInput>,
    pub tools: Vec<ToolSpec>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: serde_json::Value,
}

pub type Sink<'a> = &'a (dyn Fn(&str) + Send + Sync);

const STREAM_IDLE: Duration = Duration::from_secs(180);

pub const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
pub const MAX_IMAGE_BYTES: usize = 20 << 20;

pub fn reasoning_budget(effort: crate::config::Effort) -> u32 {
    use crate::config::Effort;
    match effort {
        Effort::Fast => 1024,
        Effort::Low => 2048,
        Effort::Medium => 8192,
        Effort::High => 16_384,
        Effort::Max => 32_000,
    }
}

fn openai_effort(effort: crate::config::Effort, model: &str) -> &'static str {
    use crate::config::Effort;
    match effort {
        // GPT-5 takes "minimal" for its quickest setting; older reasoning models start at "low".
        Effort::Fast if model.to_ascii_lowercase().contains("gpt-5") => "minimal",
        Effort::Fast | Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High | Effort::Max => "high",
    }
}

pub use extras::encoding::{base64, base64_decode};

pub async fn ask(
    workspace: &Path,
    provider_id: Option<&str>,
    model: Option<&str>,
    system: Option<&str>,
    history: &[crate::session::Message],
    prompt: &str,
) -> Result<String> {
    ask_with(workspace, provider_id, model, system, history, prompt, &AskOptions::default()).await
}

pub async fn ask_with(
    workspace: &Path,
    provider_id: Option<&str>,
    model: Option<&str>,
    system: Option<&str>,
    history: &[crate::session::Message],
    prompt: &str,
    options: &AskOptions,
) -> Result<String> {
    ask_streaming(workspace, provider_id, model, system, history, prompt, options, None).await
}

#[allow(clippy::too_many_arguments)]
pub async fn ask_streaming(
    workspace: &Path,
    provider_id: Option<&str>,
    model: Option<&str>,
    system: Option<&str>,
    history: &[crate::session::Message],
    prompt: &str,
    options: &AskOptions,
    sink: Option<Sink<'_>>,
) -> Result<String> {
    if provider_id == Some(FREE) {
        return ask_free(workspace, model, system, history, prompt, options, sink).await;
    }
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    let model = model
        .map(str::to_string)
        .or_else(|| provider.default_model.clone())
        .context("no model configured for provider")?;
    let budget = crate::config::load(workspace).map(|c| c.context_window).unwrap_or(32_768).saturating_mul(3);
    let turns = select_history(history, prompt, budget);
    for image in &options.images {
        ensure!(IMAGE_TYPES.contains(&image.media_type.as_str()), "unsupported image type {}", image.media_type);
        ensure!(image.data.len() <= MAX_IMAGE_BYTES, "an attached image exceeds {} MiB", MAX_IMAGE_BYTES >> 20);
    }
    generate(workspace, provider, &model, system.unwrap_or_default(), &turns, options, sink).await
}

pub async fn models(workspace: &Path, provider_id: Option<&str>) -> Result<Vec<String>> {
    if provider_id == Some(FREE) {
        return Ok(free_models(workspace).await);
    }
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    let path = if provider.kind == ProviderKind::Anthropic { "/v1/models" } else { "/models" };
    let value: ModelList = call(workspace, provider, path, None).await?;
    Ok(value.data.into_iter().map(|m| m.id).collect())
}

pub fn active(workspace: &Path) -> Result<Option<ProviderSpec>> {
    let store = load(workspace)?;
    Ok(store.active.as_deref().and_then(|id| store.providers.get(id)).cloned())
}

pub fn list(workspace: &Path) -> Result<Vec<(String, Option<String>)>> {
    let store = load(workspace)?;
    Ok(store.providers.into_iter().map(|(id, provider)| (id, provider.default_model)).collect())
}

pub fn set_active(workspace: &Path, id: &str) -> Result<()> {
    let mut store = load(workspace)?;
    let provider = store.providers.get(id).with_context(|| format!("provider not found: {id}"))?;
    if !provider.enabled {
        bail!("provider is disabled: {id}");
    }
    ensure!(provider.kind.chats(), "{id} makes sounds and has no chat models");
    store.active = Some(id.to_string());
    save(workspace, &store)
}

pub fn upsert(workspace: &Path, input: ProviderInput, activate: bool) -> Result<ProviderSpec> {
    validate_id(&input.id)?;
    let base = parse_base_url(input.kind, &input.base_url)?;
    let api_key_env = input.api_key_env.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    if let Some(name) = &api_key_env {
        validate_key_env(name)?;
    }
    let default_model = match input.default_model.map(|x| x.trim().to_string()).filter(|x| !x.is_empty()) {
        Some(model) => Some(validate_model_name(&model)?),
        None => None,
    };
    let host = base.host_str().context("provider URL has no host")?.to_string();
    let mut store = load(workspace)?;
    let wire_api = store
        .providers
        .get(&input.id)
        .and_then(|p| p.wire_api.clone())
        .or_else(|| default_wire(input.kind).map(str::to_string));
    let spec = ProviderSpec {
        name: input.id.clone(),
        kind: input.kind,
        base_url: base.as_str().trim_end_matches('/').to_string(),
        api_key_env,
        default_model,
        wire_api,
        enabled: true,
        domains: vec![host],
    };
    store.providers.insert(input.id.clone(), spec.clone());
    if input.kind.chats() && (activate || store.active.is_none()) {
        store.active = Some(input.id);
    }
    save(workspace, &store)?;
    Ok(spec)
}

pub fn provider_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("providers.toml")
}

pub fn load(workspace: &Path) -> Result<ProviderStore> {
    let path = provider_path(workspace);
    if !path.exists() {
        return Ok(builtin_store());
    }
    let mut store: ProviderStore = extras::toml::from_str(&std::fs::read_to_string(&path)?)
        .with_context(|| format!("invalid provider file {}", path.display()))?;
    for p in store.providers.values_mut() {
        let valid = parse_base_url(p.kind, &p.base_url).is_ok()
            && p.api_key_env.as_deref().is_none_or(|x| validate_key_env(x).is_ok());
        if !valid {
            p.enabled = false;
            continue;
        }
        p.base_url = p.base_url.trim_end_matches('/').to_string();
        if p.domains.is_empty()
            && let Some(host) = Url::parse(&p.base_url).ok().and_then(|u| u.host_str().map(str::to_string))
        {
            p.domains.push(host);
        }
    }
    if store.active.as_ref().is_some_and(|id| !store.providers.contains_key(id)) {
        store.active = None;
    }
    add_keyless(&mut store);
    Ok(store)
}

pub fn save(workspace: &Path, store: &ProviderStore) -> Result<()> {
    crate::config::write_atomic(&provider_path(workspace), extras::toml::to_string_pretty(store)?.as_bytes())
}

pub fn builtin_store() -> ProviderStore {
    let mut providers = BTreeMap::new();
    providers.insert(
        "openai".into(),
        ProviderSpec {
            name: "openai".into(),
            kind: ProviderKind::OpenAI,
            base_url: "https://api.openai.com/v1".into(),
            api_key_env: Some("OPENAI_API_KEY".into()),
            default_model: None,
            wire_api: Some("responses".into()),
            enabled: true,
            domains: vec!["api.openai.com".into()],
        },
    );
    providers.insert(
        "anthropic".into(),
        ProviderSpec {
            name: "anthropic".into(),
            kind: ProviderKind::Anthropic,
            base_url: "https://api.anthropic.com".into(),
            api_key_env: Some("ANTHROPIC_API_KEY".into()),
            default_model: None,
            wire_api: Some("messages".into()),
            enabled: true,
            domains: vec!["api.anthropic.com".into()],
        },
    );
    providers.insert(
        "ollama".into(),
        ProviderSpec {
            name: "ollama".into(),
            kind: ProviderKind::Ollama,
            base_url: "http://127.0.0.1:11434/v1".into(),
            api_key_env: None,
            default_model: None,
            wire_api: Some("chat".into()),
            enabled: false,
            domains: vec!["127.0.0.1".into()],
        },
    );
    let mut store = ProviderStore { active: Some("openai".into()), providers };
    add_keyless(&mut store);
    store
}

fn default_wire(kind: ProviderKind) -> Option<&'static str> {
    match kind {
        ProviderKind::OpenAI => Some("responses"),
        ProviderKind::OpenAICompatible | ProviderKind::Ollama => Some("chat"),
        ProviderKind::Anthropic => Some("messages"),
        ProviderKind::ElevenLabs => None,
    }
}

fn resolve_provider<'a>(store: &'a ProviderStore, id: Option<&str>) -> Result<&'a ProviderSpec> {
    let key = id.or(store.active.as_deref()).context("no active API provider")?;
    let provider = store.providers.get(key).with_context(|| format!("provider not found: {key}"))?;
    if !provider.enabled {
        bail!("provider is disabled: {key}");
    }
    Ok(provider)
}

fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain.trim_end_matches('.').eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn destination(kind: ProviderKind, url: &Url) -> Destination {
    if kind.allows_loopback() && is_loopback_host(url) { Destination::Loopback } else { Destination::Public }
}

pub fn parse_base_url(kind: ProviderKind, raw: &str) -> Result<Url> {
    let url = Url::parse(raw.trim()).with_context(|| format!("invalid provider URL: {raw}"))?;
    if url.query().is_some() || url.fragment().is_some() {
        bail!("provider base URL must not contain a query or fragment");
    }
    let open = network::Policy { mode: network::Mode::Allow, ..Default::default() };
    network::check_url(&open, &url, destination(kind, &url))?;
    Ok(url)
}

fn endpoint(provider: &ProviderSpec, path: &str) -> Result<Url> {
    let mut base = Url::parse(&provider.base_url)?;
    if !base.path().ends_with('/') {
        base.path_segments_mut().map_err(|_| anyhow::anyhow!("invalid provider URL"))?.push("");
    }
    Ok(base.join(path.trim_start_matches('/'))?)
}

/// The policy for one provider's requests: a provider you enabled may reach the exact host of its own address even
/// when the policy denies the rest of the internet or lists other sites only. A blocklist that names it still wins,
/// as do the pinned domains, the firewall and the HTTPS and address checks.
fn provider_policy(mut policy: network::Policy, provider: &ProviderSpec) -> network::Policy {
    let host = Url::parse(&provider.base_url).ok().and_then(|url| url.host_str().map(str::to_ascii_lowercase));
    if let Some(host) =
        host.filter(|_| provider.enabled && matches!(policy.mode, network::Mode::Deny | network::Mode::Allowlist))
    {
        if policy.mode == network::Mode::Deny {
            policy.domains.clear();
        }
        policy.mode = network::Mode::Allowlist;
        policy.domains.push(host);
    }
    policy
}

fn prepare(workspace: &Path, provider: &ProviderSpec, path: &str) -> Result<(Url, Destination)> {
    let url = endpoint(provider, path)?;
    let target = destination(provider.kind, &url);
    network::firewall::quiet(url.host_str().unwrap_or_default());
    network::check_url(&provider_policy(network::load(workspace)?, provider), &url, target)?;
    let host = url.host_str().context("provider URL has no host")?;
    if !provider.domains.is_empty()
        && !provider.domains.iter().any(|d| d.eq_ignore_ascii_case(host) || network::matches_domain(host, d))
    {
        bail!("provider host is outside its pinned domain set: {host}");
    }
    Ok((url, target))
}

const KEY_PURPOSE: &str = "provider-key";
pub const MAX_KEY_BYTES: usize = 4096;

fn key_dir(workspace: &Path) -> std::path::PathBuf {
    workspace.join(".cascade").join("keys")
}

pub fn set_key(workspace: &Path, id: &str, key: &str) -> Result<()> {
    validate_id(id)?;
    let key = key.trim();
    ensure!(!key.is_empty(), "the API key is empty");
    ensure!(key.len() <= MAX_KEY_BYTES, "the API key exceeds {MAX_KEY_BYTES} bytes");
    ensure!(
        key.bytes().all(|b| (0x21..0x7f).contains(&b)),
        "the API key contains spaces or characters that cannot be sent in a header"
    );
    std::fs::create_dir_all(key_dir(workspace))?;
    let master = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::seal(&master, KEY_PURPOSE, id, key.as_bytes())?;
    crate::config::write_atomic(&key_dir(workspace).join(id), &sealed)
}

pub fn key(workspace: &Path, id: &str) -> Result<Option<extras::zeroize::Zeroizing<String>>> {
    validate_id(id)?;
    let path = key_dir(workspace).join(id);
    if !path.exists() {
        return Ok(None);
    }
    let master = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&path, 1 << 16)?;
    let plain =
        crate::vault::open(&master, KEY_PURPOSE, id, &sealed).context("the stored API key could not be decrypted")?;
    let text = String::from_utf8(plain.to_vec()).context("the stored API key is not valid text")?;
    Ok(Some(extras::zeroize::Zeroizing::new(text)))
}

pub fn remove_key(workspace: &Path, id: &str) -> Result<bool> {
    validate_id(id)?;
    let path = key_dir(workspace).join(id);
    if !path.exists() {
        return Ok(false);
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

pub fn stored_keys(workspace: &Path) -> Vec<extras::zeroize::Zeroizing<String>> {
    let Ok(entries) = std::fs::read_dir(key_dir(workspace)) else { return Vec::new() };
    entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .filter_map(|id| key(workspace, &id).ok().flatten())
        .collect()
}

pub fn has_key(workspace: &Path, id: &str) -> bool {
    validate_id(id).is_ok() && key_dir(workspace).join(id).is_file()
}

pub fn preset(id: &str) -> Option<(ProviderKind, &'static str)> {
    use ProviderKind::OpenAICompatible as Compatible;
    Some(match id {
        "openai" => (ProviderKind::OpenAI, "https://api.openai.com/v1"),
        "anthropic" => (ProviderKind::Anthropic, "https://api.anthropic.com"),
        "google" => (Compatible, "https://generativelanguage.googleapis.com/v1beta/openai"),
        "mistral" => (Compatible, "https://api.mistral.ai/v1"),
        "deepseek" => (Compatible, "https://api.deepseek.com/v1"),
        "openrouter" => (Compatible, "https://openrouter.ai/api/v1"),
        "elevenlabs" => (ProviderKind::ElevenLabs, "https://api.elevenlabs.io/v1"),
        // Gateways and routers.
        "kilo" => (Compatible, "https://ai-gateway.kilo.ai/api/v1"),
        "pollinations" => (Compatible, "https://text.pollinations.ai/openai"),
        "orcarouter" => (Compatible, "https://api.orcarouter.ai/v1"),
        "tokenrouter" => (Compatible, "https://api.tokenrouter.com/v1"),
        "huggingface" => (Compatible, "https://router.huggingface.co/v1"),
        "github" => (Compatible, "https://models.github.ai/inference"),
        // Model makers and fast inference hosts with OpenAI-style endpoints.
        "groq" => (Compatible, "https://api.groq.com/openai/v1"),
        "together" => (Compatible, "https://api.together.xyz/v1"),
        "fireworks" => (Compatible, "https://api.fireworks.ai/inference/v1"),
        "xai" => (Compatible, "https://api.x.ai/v1"),
        "cerebras" => (Compatible, "https://api.cerebras.ai/v1"),
        "perplexity" => (Compatible, "https://api.perplexity.ai"),
        "deepinfra" => (Compatible, "https://api.deepinfra.com/v1/openai"),
        "nvidia" => (Compatible, "https://integrate.api.nvidia.com/v1"),
        "moonshot" => (Compatible, "https://api.moonshot.ai/v1"),
        "zai" => (Compatible, "https://api.z.ai/api/paas/v4"),
        "qwen" => (Compatible, "https://dashscope-intl.aliyuncs.com/compatible-mode/v1"),
        "minimax" => (Compatible, "https://api.minimax.io/v1"),
        "cohere" => (Compatible, "https://api.cohere.ai/compatibility/v1"),
        "sambanova" => (Compatible, "https://api.sambanova.ai/v1"),
        "nebius" => (Compatible, "https://api.studio.nebius.com/v1"),
        "novita" => (Compatible, "https://api.novita.ai/v3/openai"),
        "hyperbolic" => (Compatible, "https://api.hyperbolic.xyz/v1"),
        "siliconflow" => (Compatible, "https://api.siliconflow.com/v1"),
        "chutes" => (Compatible, "https://llm.chutes.ai/v1"),
        _ => return None,
    })
}

/// Providers that answer some models without an account or key, with the model to ask by default: Kilo's gateway
/// serves its `:free` models to anyone (rate limited per IP address) and Pollinations runs an anonymous tier.
pub const KEYLESS: [(&str, &str); 2] = [("kilo", "kilo-auto/free"), ("pollinations", "openai")];

/// The pseudo-provider that offers the keyless providers' free models together. Its model names are
/// `<provider>:<model>`, or `auto` to try them in turn.
pub const FREE: &str = "free";

pub fn keyless(id: &str) -> bool {
    KEYLESS.iter().any(|(provider, _)| *provider == id)
}

/// Adds the keyless providers to a store that lacks them, so free models work before anything is set up.
fn add_keyless(store: &mut ProviderStore) {
    for (id, model) in KEYLESS {
        if store.providers.contains_key(id) {
            continue;
        }
        let Some((kind, base)) = preset(id) else { continue };
        let host = Url::parse(base).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
        store.providers.insert(
            id.into(),
            ProviderSpec {
                name: id.into(),
                kind,
                base_url: base.into(),
                api_key_env: None,
                default_model: Some(model.into()),
                wire_api: default_wire(kind).map(str::to_string),
                enabled: true,
                domains: vec![host],
            },
        );
    }
}

/// The free models the keyless providers list now, as `<provider>:<model>` (free-tier models only for Kilo).
async fn free_models(workspace: &Path) -> Vec<String> {
    let mut out = vec!["auto".to_string()];
    for (id, _) in KEYLESS {
        if let Ok(names) = Box::pin(models(workspace, Some(id))).await {
            out.extend(
                names
                    .into_iter()
                    .filter(|name| id != "kilo" || name.ends_with(":free") || name.ends_with("/free"))
                    .map(|name| format!("{id}:{name}")),
            );
        }
    }
    out
}

/// Answers with the free models: the one named, or with `auto` each keyless provider's default in turn until one
/// answers (a free tier that is busy or out of quota for this address gives way to the next).
#[allow(clippy::too_many_arguments)]
async fn ask_free(
    workspace: &Path,
    model: Option<&str>,
    system: Option<&str>,
    history: &[crate::session::Message],
    prompt: &str,
    options: &AskOptions,
    sink: Option<Sink<'_>>,
) -> Result<String> {
    let chosen = model.filter(|m| !m.is_empty() && *m != "auto");
    let plan: Vec<(String, String)> = match chosen.and_then(|m| m.split_once(':')) {
        Some((provider, name)) if keyless(provider) => vec![(provider.to_string(), name.to_string())],
        _ => KEYLESS.iter().map(|(provider, name)| (provider.to_string(), name.to_string())).collect(),
    };
    let mut errors = Vec::new();
    for (provider, name) in &plan {
        match Box::pin(ask_streaming(workspace, Some(provider), Some(name), system, history, prompt, options, sink))
            .await
        {
            Ok(text) => return Ok(text),
            Err(error) => errors.push(format!("{provider} ({name}): {error:#}")),
        }
    }
    bail!("no free model answered: {}", errors.join("; "))
}

fn authorize(
    mut request: netwrd::compat::RequestBuilder,
    workspace: &Path,
    provider: &ProviderSpec,
) -> Result<netwrd::compat::RequestBuilder> {
    let stored = key(workspace, &provider.name)?;
    let from_env = match (&stored, &provider.api_key_env) {
        (None, Some(name)) => {
            validate_key_env(name)?;
            env::var(name).ok().map(extras::zeroize::Zeroizing::new)
        }
        _ => None,
    };
    if let Some(key) = stored.as_ref().or(from_env.as_ref()) {
        let key = key.trim();
        if !key.is_empty() {
            request = match provider.kind {
                ProviderKind::Anthropic | ProviderKind::ElevenLabs => {
                    let mut value = HeaderValue::from_str(key).context("API key contains invalid header characters")?;
                    value.set_sensitive(true);
                    request.header(
                        if provider.kind == ProviderKind::Anthropic { "x-api-key" } else { "xi-api-key" },
                        value,
                    )
                }
                _ => request.bearer_auth(key),
            };
        }
    }
    if provider.kind == ProviderKind::Anthropic {
        request = request.header("anthropic-version", "2023-06-01");
    }
    Ok(request)
}

async fn call<T: DeserializeOwned>(
    workspace: &Path,
    provider: &ProviderSpec,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<T> {
    let (url, target) = prepare(workspace, provider, path)?;
    let client = network::client(target);
    let request = match &body {
        Some(value) => client.post(url).json(value),
        None => client.get(url),
    };
    let response = authorize(request.timeout(REQUEST_TIMEOUT), workspace, provider)?.send().await?;
    let bytes = network::read_limited(network::ensure_success(response).await?, network::MAX_RESPONSE_BYTES).await?;
    serde_json::from_slice(&bytes).context("provider returned an unexpected response body")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone)]
struct Turn<'a> {
    role: Role,
    content: &'a str,
}

fn select_history<'a>(history: &'a [crate::session::Message], prompt: &'a str, budget_chars: usize) -> Vec<Turn<'a>> {
    let mut used = prompt.len();
    let mut picked = Vec::new();
    for message in history.iter().rev() {
        let role = match message.role.as_str() {
            "user" | "you" => Role::User,
            "assistant" | "cascade" => Role::Assistant,
            _ => continue,
        };
        if message.content.is_empty() {
            continue;
        }
        used = used.saturating_add(message.content.len());
        if used > budget_chars {
            break;
        }
        picked.push(Turn { role, content: message.content.as_str() });
    }
    picked.reverse();
    let first_user = picked.iter().position(|t| t.role == Role::User).unwrap_or(picked.len());
    picked.drain(..first_user);
    picked.push(Turn { role: Role::User, content: prompt });
    picked
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

fn data_url(image: &ImageInput) -> String {
    format!("data:{};base64,{}", image.media_type, base64(&image.data))
}

#[derive(Default)]
struct Collected {
    text: String,
    calls: Vec<(String, String)>,
    thinking: String,
    closed: bool,
    /// Inside a `<thought>` block of the answer text (Gemini's way of sending its reasoning).
    in_thought: bool,
    /// The end of the last piece when it could be the start of a split `<thought>` tag.
    carry: String,
}

impl Collected {
    fn render(self) -> String {
        let mut out = if self.thinking.trim().is_empty() {
            self.text
        } else {
            format!("<think>\n{}\n</think>\n{}", self.thinking.trim().replace("</think>", "</ think>"), self.text)
        };
        for (name, arguments) in self.calls {
            let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(64).collect();
            let body = match serde_json::from_str::<serde_json::Value>(if arguments.trim().is_empty() {
                "{}"
            } else {
                &arguments
            }) {
                Ok(value) => value.to_string().replace('<', "\\u003c"),
                Err(_) => arguments.replace('<', "\\u003c").replace(['\n', '\r'], " "),
            };
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&format!("<tool name=\"{name}\">{body}</tool>\n"));
        }
        out
    }
}

fn native_tools(provider: &ProviderSpec, options: &AskOptions) -> bool {
    !options.tools.is_empty() && provider.kind != ProviderKind::Ollama
}

async fn send_body(
    workspace: &Path,
    provider: &ProviderSpec,
    path: &str,
    mut body: serde_json::Value,
    streaming: bool,
) -> Result<netwrd::compat::Response> {
    let (url, target) = prepare(workspace, provider, path)?;
    if streaming {
        body["stream"] = true.into();
    }
    let request = network::client(target).post(url).json(&body);
    let request = if streaming { request } else { request.timeout(REQUEST_TIMEOUT) };
    network::ensure_success(authorize(request, workspace, provider)?.send().await?).await
}

async fn read_json(response: netwrd::compat::Response) -> Result<serde_json::Value> {
    let bytes = network::read_limited(response, network::MAX_RESPONSE_BYTES).await?;
    serde_json::from_slice(&bytes).context("provider returned an unexpected response body")
}

async fn events(
    response: netwrd::compat::Response,
    mut on: impl FnMut(&serde_json::Value) -> Result<()>,
) -> Result<()> {
    use futures_util::StreamExt;
    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();
    let mut total = 0usize;
    loop {
        let chunk = match tokio::time::timeout(STREAM_IDLE, stream.next()).await {
            Err(_) => bail!("the provider stream timed out"),
            Ok(None) => break,
            Ok(Some(chunk)) => chunk?,
        };
        total = total.saturating_add(chunk.len());
        ensure!(
            total <= network::MAX_RESPONSE_BYTES,
            "network response exceeds {} byte safety limit",
            network::MAX_RESPONSE_BYTES
        );
        buffer.extend(chunk.iter().filter(|b| **b != b'\r'));
        while let Some(end) = buffer.windows(2).position(|w| w == b"\n\n") {
            let event: Vec<u8> = buffer.drain(..end + 2).collect();
            let text = String::from_utf8_lossy(&event);
            let data: Vec<&str> =
                text.lines().filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect();
            if data.is_empty() {
                continue;
            }
            let data = data.join("\n");
            if data.trim() == "[DONE]" {
                return Ok(());
            }
            let value: serde_json::Value =
                serde_json::from_str(&data).context("provider sent an unreadable stream event")?;
            if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
                bail!(
                    "provider error: {}",
                    error
                        .get("message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| error.to_string())
                );
            }
            on(&value)?;
        }
    }
    Ok(())
}

fn reason(sink: Option<Sink<'_>>, collected: &mut Collected, text: &str) {
    if text.is_empty() || collected.closed {
        return;
    }
    let text = text.replace("</think>", "</ think>");
    if let Some(sink) = sink {
        if collected.thinking.is_empty() {
            sink("<think>");
        }
        sink(&text);
    }
    collected.thinking.push_str(&text);
}

/// Answer text that may carry reasoning: `<thought>` blocks go to the thinking, even when a tag is split across pieces.
fn emit_content(sink: Option<Sink<'_>>, collected: &mut Collected, text: &str) {
    let mut rest = std::mem::take(&mut collected.carry) + text;
    loop {
        let tag = if collected.in_thought { "</thought>" } else { "<thought>" };
        if let Some(at) = rest.find(tag) {
            let (before, after) = (rest[..at].to_string(), rest[at + tag.len()..].to_string());
            if collected.in_thought {
                reason(sink, collected, &before)
            } else {
                emit(sink, collected, &before)
            }
            collected.in_thought = !collected.in_thought;
            rest = after;
            continue;
        }
        let keep = (1..tag.len())
            .rev()
            .find(|n| {
                rest.len() >= *n && rest.is_char_boundary(rest.len() - n) && tag.starts_with(&rest[rest.len() - n..])
            })
            .unwrap_or(0);
        let (now, later) = rest.split_at(rest.len() - keep);
        if collected.in_thought {
            reason(sink, collected, now)
        } else {
            emit(sink, collected, now)
        }
        collected.carry = later.to_string();
        return;
    }
}

/// A message's `content` as plain text, or Mistral's list of parts, where reasoning comes as `thinking` parts.
fn content_parts(content: &serde_json::Value) -> (String, String) {
    let Some(parts) = content.as_array() else {
        return (String::new(), content.as_str().unwrap_or_default().to_string());
    };
    let (mut thinking, mut text) = (String::new(), String::new());
    for part in parts {
        match part["type"].as_str() {
            Some("thinking") => {
                for inner in part["thinking"].as_array().into_iter().flatten() {
                    thinking.push_str(inner["text"].as_str().unwrap_or_default());
                }
                thinking.push_str(part["thinking"].as_str().unwrap_or_default());
            }
            Some("text") => text.push_str(part["text"].as_str().unwrap_or_default()),
            _ => {}
        }
    }
    (thinking, text)
}

fn emit(sink: Option<Sink<'_>>, collected: &mut Collected, text: &str) {
    if text.is_empty() {
        return;
    }
    if !collected.thinking.is_empty() && !collected.closed {
        collected.closed = true;
        if let Some(sink) = sink {
            sink("\n</think>\n");
        }
    }
    if let Some(sink) = sink {
        sink(text);
    }
    collected.text.push_str(text);
}

async fn generate(
    workspace: &Path,
    provider: &ProviderSpec,
    model: &str,
    system: &str,
    turns: &[Turn<'_>],
    options: &AskOptions,
    sink: Option<Sink<'_>>,
) -> Result<String> {
    let last = turns.len().saturating_sub(1);
    let native = native_tools(provider, options);
    let streaming = sink.is_some();
    let mut collected = Collected::default();
    ensure!(provider.kind.chats(), "{} makes sounds and has no chat models", provider.name);
    match provider.kind {
        ProviderKind::OpenAI | ProviderKind::OpenAICompatible | ProviderKind::Ollama => {
            let wire = provider.wire_api.as_deref().unwrap_or("responses");
            if wire.eq_ignore_ascii_case("responses") {
                let input: Vec<_> =
                    turns
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            if i == last && !options.images.is_empty() {
                                let mut content = vec![serde_json::json!({"type": "input_text", "text": t.content})];
                                content.extend(options.images.iter().map(
                                    |image| serde_json::json!({"type": "input_image", "image_url": data_url(image)}),
                                ));
                                serde_json::json!({"role": role_name(t.role), "content": content})
                            } else {
                                serde_json::json!({"role": role_name(t.role), "content": t.content})
                            }
                        })
                        .collect();
                let mut body = serde_json::json!({"model": model, "input": input, "store": false});
                if !system.is_empty() {
                    body["instructions"] = serde_json::Value::from(system);
                }
                if let Some(limit) = options.max_tokens {
                    body["max_output_tokens"] = limit.into();
                }
                match options.reasoning {
                    Some(effort) => {
                        body["reasoning"] =
                            serde_json::json!({"effort": openai_effort(effort, model), "summary": "auto"})
                    }
                    None => {
                        if let Some(value) = options.temperature {
                            body["temperature"] = value.into();
                        }
                        if let Some(value) = options.top_p {
                            body["top_p"] = value.into();
                        }
                    }
                }
                if native {
                    body["tools"] = options.tools.iter().map(|t| serde_json::json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.schema})).collect();
                }
                let response = match send_body(workspace, provider, "/responses", body.clone(), streaming).await {
                    Err(error)
                        if body["reasoning"]["summary"].is_string() && {
                            let text = format!("{error:#}").to_ascii_lowercase();
                            text.contains("summar") || text.contains("verif")
                        } =>
                    {
                        body["reasoning"].as_object_mut().map(|r| r.remove("summary"));
                        send_body(workspace, provider, "/responses", body, streaming).await?
                    }
                    other => other?,
                };
                if streaming {
                    events(response, |value| {
                        match value.get("type").and_then(|t| t.as_str()).unwrap_or_default() {
                            "response.reasoning_summary_text.delta" => reason(
                                sink,
                                &mut collected,
                                value.get("delta").and_then(|d| d.as_str()).unwrap_or_default(),
                            ),
                            "response.reasoning_summary_part.added" if !collected.thinking.is_empty() => {
                                reason(sink, &mut collected, "\n\n")
                            }
                            "response.output_text.delta" => emit(
                                sink,
                                &mut collected,
                                value.get("delta").and_then(|d| d.as_str()).unwrap_or_default(),
                            ),
                            "response.output_item.done" => {
                                let item = &value["item"];
                                if item["type"] == "function_call" {
                                    collected.calls.push((
                                        item["name"].as_str().unwrap_or_default().to_string(),
                                        item["arguments"].as_str().unwrap_or_default().to_string(),
                                    ));
                                }
                            }
                            "response.failed" | "response.incomplete"
                                if collected.text.is_empty() && collected.calls.is_empty() =>
                            {
                                bail!(
                                    "provider could not finish the reply: {}",
                                    value["response"]["error"]["message"]
                                        .as_str()
                                        .or(value["response"]["incomplete_details"]["reason"].as_str())
                                        .unwrap_or("unknown reason")
                                )
                            }
                            _ => {}
                        }
                        Ok(())
                    })
                    .await?;
                } else {
                    let value = read_json(response).await?;
                    collected.text = value
                        .get("output_text")
                        .and_then(|x| x.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| extract_openai_output(&value));
                    for item in
                        value["output"].as_array().into_iter().flatten().filter(|item| item["type"] == "reasoning")
                    {
                        for part in item["summary"].as_array().into_iter().flatten() {
                            if !collected.thinking.is_empty() {
                                collected.thinking.push_str("\n\n");
                            }
                            collected.thinking.push_str(part["text"].as_str().unwrap_or_default());
                        }
                    }
                    for item in
                        value["output"].as_array().into_iter().flatten().filter(|item| item["type"] == "function_call")
                    {
                        collected.calls.push((
                            item["name"].as_str().unwrap_or_default().to_string(),
                            item["arguments"].as_str().unwrap_or_default().to_string(),
                        ));
                    }
                }
            } else {
                let mut messages = Vec::with_capacity(turns.len() + 1);
                if !system.is_empty() {
                    messages.push(serde_json::json!({"role": "system", "content": system}));
                }
                messages.extend(turns.iter().enumerate().map(|(i, t)| {
                    if i == last && !options.images.is_empty() {
                        let mut content = vec![serde_json::json!({"type": "text", "text": t.content})];
                        content.extend(options.images.iter().map(
                            |image| serde_json::json!({"type": "image_url", "image_url": {"url": data_url(image)}}),
                        ));
                        serde_json::json!({"role": role_name(t.role), "content": content})
                    } else {
                        serde_json::json!({"role": role_name(t.role), "content": t.content})
                    }
                }));
                let mut body = serde_json::json!({"model": model, "messages": messages});
                if let Some(limit) = options.max_tokens {
                    body["max_tokens"] = limit.into();
                }
                if let Some(value) = options.temperature {
                    body["temperature"] = value.into();
                }
                if let Some(value) = options.top_p {
                    body["top_p"] = value.into();
                }
                if let Some(effort) = options.reasoning {
                    body["reasoning_effort"] = openai_effort(effort, model).into();
                }
                // Ask for the reasoning text where a provider only sends it on request.
                if provider.base_url.contains("generativelanguage.googleapis.com") && options.reasoning.is_some() {
                    body["extra_body"] = serde_json::json!({"google": {"thinking_config": {"include_thoughts": true}}});
                }
                if provider.base_url.contains("openrouter.ai") {
                    body["include_reasoning"] = true.into();
                }
                if native {
                    body["tools"] = options.tools.iter().map(|t| serde_json::json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}})).collect();
                }
                let response = send_body(workspace, provider, "/chat/completions", body, streaming).await?;
                if streaming {
                    events(response, |value| {
                        let delta = &value["choices"][0]["delta"];
                        reason(
                            sink,
                            &mut collected,
                            delta["reasoning_content"].as_str().or(delta["reasoning"].as_str()).unwrap_or_default(),
                        );
                        let (thinking, text) = content_parts(&delta["content"]);
                        reason(sink, &mut collected, &thinking);
                        emit_content(sink, &mut collected, &text);
                        for call in delta["tool_calls"].as_array().into_iter().flatten() {
                            let index = call["index"].as_u64().unwrap_or(0) as usize;
                            if index >= 16 {
                                continue;
                            }
                            while collected.calls.len() <= index {
                                collected.calls.push((String::new(), String::new()));
                            }
                            let slot = &mut collected.calls[index];
                            slot.0.push_str(call["function"]["name"].as_str().unwrap_or_default());
                            slot.1.push_str(call["function"]["arguments"].as_str().unwrap_or_default());
                        }
                        Ok(())
                    })
                    .await?;
                    let left = std::mem::take(&mut collected.carry);
                    if collected.in_thought {
                        reason(sink, &mut collected, &left)
                    } else {
                        emit(sink, &mut collected, &left)
                    }
                    collected.calls.retain(|(name, _)| !name.is_empty());
                } else {
                    let value = read_json(response).await?;
                    let message = &value["choices"][0]["message"];
                    collected.thinking = message["reasoning_content"]
                        .as_str()
                        .or(message["reasoning"].as_str())
                        .unwrap_or_default()
                        .to_string();
                    let (thinking, text) = content_parts(&message["content"]);
                    collected.thinking.push_str(&thinking);
                    emit_content(None, &mut collected, &text);
                    let left = std::mem::take(&mut collected.carry);
                    if collected.in_thought {
                        collected.thinking.push_str(&left)
                    } else {
                        collected.text.push_str(&left)
                    }
                    for call in message["tool_calls"].as_array().into_iter().flatten() {
                        collected.calls.push((
                            call["function"]["name"].as_str().unwrap_or_default().to_string(),
                            call["function"]["arguments"].as_str().unwrap_or_default().to_string(),
                        ));
                    }
                    ensure!(message.is_object(), "provider returned no message content");
                }
            }
        }
        ProviderKind::Anthropic => {
            let mut messages: Vec<_> = turns
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let mut content: Vec<serde_json::Value> = Vec::new();
                    if i == last {
                        content.extend(options.images.iter().map(|image| serde_json::json!({"type": "image", "source": {"type": "base64", "media_type": image.media_type, "data": base64(&image.data)}})));
                    }
                    content.push(serde_json::json!({"type": "text", "text": t.content}));
                    serde_json::json!({"role": role_name(t.role), "content": content})
                })
                .collect();
            if let Some(block) =
                messages.last_mut().and_then(|m| m["content"].as_array_mut()).and_then(|c| c.last_mut())
            {
                block["cache_control"] = serde_json::json!({"type": "ephemeral"});
            }
            let answer_tokens = options.max_tokens.unwrap_or(ANTHROPIC_MAX_TOKENS);
            let mut body = serde_json::json!({"model": model, "max_tokens": answer_tokens, "messages": messages});
            if !system.is_empty() {
                body["system"] =
                    serde_json::json!([{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}]);
            }
            match options.reasoning {
                Some(effort) => {
                    let budget = reasoning_budget(effort);
                    body["thinking"] = serde_json::json!({"type": "enabled", "budget_tokens": budget});
                    body["max_tokens"] = (budget + answer_tokens).into();
                }
                None => {
                    if let Some(value) = options.temperature {
                        body["temperature"] = value.min(1.0).into();
                    }
                    if let Some(value) = options.top_p {
                        body["top_p"] = value.into();
                    }
                }
            }
            if native {
                body["tools"] = options
                    .tools
                    .iter()
                    .map(
                        |t| serde_json::json!({"name": t.name, "description": t.description, "input_schema": t.schema}),
                    )
                    .collect();
            }
            let response = send_body(workspace, provider, "/v1/messages", body, streaming).await?;
            if streaming {
                let mut blocks: BTreeMap<u64, usize> = BTreeMap::new();
                events(response, |value| {
                    let index = value["index"].as_u64().unwrap_or(0);
                    match value["type"].as_str().unwrap_or_default() {
                        "content_block_start" if value["content_block"]["type"] == "tool_use" => {
                            blocks.insert(index, collected.calls.len());
                            collected.calls.push((
                                value["content_block"]["name"].as_str().unwrap_or_default().to_string(),
                                String::new(),
                            ));
                        }
                        "content_block_delta" => match value["delta"]["type"].as_str().unwrap_or_default() {
                            "text_delta" => {
                                emit(sink, &mut collected, value["delta"]["text"].as_str().unwrap_or_default())
                            }
                            "thinking_delta" => {
                                reason(sink, &mut collected, value["delta"]["thinking"].as_str().unwrap_or_default())
                            }
                            "input_json_delta" => {
                                if let Some(slot) = blocks.get(&index).and_then(|at| collected.calls.get_mut(*at)) {
                                    slot.1.push_str(value["delta"]["partial_json"].as_str().unwrap_or_default());
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    Ok(())
                })
                .await?;
            } else {
                let value = read_json(response).await?;
                for block in value["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str().unwrap_or_default() {
                        "text" => collected.text.push_str(block["text"].as_str().unwrap_or_default()),
                        "thinking" => collected.thinking.push_str(block["thinking"].as_str().unwrap_or_default()),
                        "tool_use" => collected
                            .calls
                            .push((block["name"].as_str().unwrap_or_default().to_string(), block["input"].to_string())),
                        _ => {}
                    }
                }
            }
        }
        ProviderKind::ElevenLabs => bail!("{} makes sounds and has no chat models", provider.name),
    }
    Ok(collected.render())
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        bail!("invalid provider id");
    }
    Ok(())
}

pub fn validate_key_env(name: &str) -> Result<()> {
    let well_formed = !name.is_empty()
        && name.len() <= 64
        && name.as_bytes()[0].is_ascii_alphabetic()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let upper = name.to_ascii_uppercase();
    if !well_formed || !(upper.contains("KEY") || upper.contains("TOKEN")) {
        bail!("API key environment variable must be an identifier containing KEY or TOKEN");
    }
    Ok(())
}

fn validate_model_name(model: &str) -> Result<String> {
    let model = model.trim();
    if model.is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
        bail!("invalid model name");
    }
    Ok(model.to_string())
}

#[derive(Debug, Deserialize)]
struct ModelList {
    data: Vec<ModelEntry>,
}
#[derive(Debug, Deserialize)]
struct ModelEntry {
    id: String,
}

fn extract_openai_output(value: &serde_json::Value) -> String {
    let mut out = String::new();
    if let Some(items) = value.get("output").and_then(|x| x.as_array()) {
        for item in items {
            if let Some(contents) = item.get("content").and_then(|x| x.as_array()) {
                for content in contents {
                    if let Some(text) = content.get("text").and_then(|x| x.as_str()) {
                        out.push_str(text);
                    }
                }
            }
        }
    }
    out
}

pub const MAX_AUDIO_BYTES: usize = 25 << 20;
pub const AUDIO_TYPES: [&str; 8] =
    ["audio/wav", "audio/x-wav", "audio/webm", "audio/ogg", "audio/mpeg", "audio/mp4", "audio/flac", "audio/m4a"];

const IMAGE_MODEL: &str = "gpt-image-1";

pub fn draws_images(workspace: &Path, provider_id: Option<&str>) -> bool {
    load(workspace)
        .ok()
        .and_then(|store| resolve_provider(&store, provider_id).ok().map(|p| p.kind == ProviderKind::OpenAI))
        .unwrap_or(false)
}

pub fn image_provider(workspace: &Path) -> Option<String> {
    let store = load(workspace).ok()?;
    let usable = |id: &str| store.providers.get(id).is_some_and(|p| p.enabled && p.kind == ProviderKind::OpenAI);
    match store.active.as_deref() {
        Some(active) if usable(active) => Some(active.to_string()),
        _ => store.providers.iter().find(|(id, _)| usable(id)).map(|(id, _)| id.clone()),
    }
}

pub async fn draw_image(workspace: &Path, provider_id: Option<&str>, prompt: &str) -> Result<Vec<u8>> {
    draw_image_sized(workspace, provider_id, prompt, "1024x1024").await
}

pub const IMAGE_SIZES: [&str; 4] = ["1024x1024", "1536x1024", "1024x1536", "auto"];

pub async fn draw_image_sized(
    workspace: &Path,
    provider_id: Option<&str>,
    prompt: &str,
    size: &str,
) -> Result<Vec<u8>> {
    ensure!(IMAGE_SIZES.contains(&size), "image size is one of {}", IMAGE_SIZES.join(", "));
    ensure!(!prompt.trim().is_empty() && prompt.len() <= 32_000, "describe the image in at most 32000 bytes");
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    ensure!(provider.kind == ProviderKind::OpenAI, "{} has no image model Cascade can use", provider.name);
    let body = serde_json::json!({"model": IMAGE_MODEL, "prompt": prompt, "size": size, "n": 1});
    let response = send_body(workspace, provider, "/images/generations", body, false).await?;
    picture(read_json(response).await?)
}

pub async fn edit_image(
    workspace: &Path,
    provider_id: Option<&str>,
    image: Vec<u8>,
    mask: Option<Vec<u8>>,
    prompt: &str,
) -> Result<Vec<u8>> {
    ensure!(!prompt.trim().is_empty() && prompt.len() <= 32_000, "describe the change in at most 32000 bytes");
    ensure!(image.len() <= MAX_IMAGE_BYTES, "the image is larger than {} MiB", MAX_IMAGE_BYTES >> 20);
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    ensure!(provider.kind == ProviderKind::OpenAI, "{} has no image model Cascade can use", provider.name);
    let (url, target) = prepare(workspace, provider, "images/edits")?;
    let mut form = netwrd::compat::multipart::Form::new()
        .text("model", IMAGE_MODEL)
        .text("prompt", prompt.to_string())
        .part("image", netwrd::compat::multipart::Part::bytes(image).file_name("image.png").mime_str("image/png")?);
    if let Some(mask) = mask {
        form = form
            .part("mask", netwrd::compat::multipart::Part::bytes(mask).file_name("mask.png").mime_str("image/png")?);
    }
    let request = network::client(target).post(url).multipart(form).timeout(REQUEST_TIMEOUT);
    let response = authorize(request, workspace, provider)?.send().await?;
    let bytes = network::read_limited(network::ensure_success(response).await?, network::MAX_RESPONSE_BYTES).await?;
    picture(serde_json::from_slice(&bytes).context("the image model returned an unexpected answer")?)
}

fn picture(value: serde_json::Value) -> Result<Vec<u8>> {
    let encoded = value["data"][0]["b64_json"].as_str().context("the image model returned no picture")?;
    let bytes = base64_decode(encoded)?;
    ensure!(bytes.len() <= MAX_IMAGE_BYTES, "the picture is larger than {} MiB", MAX_IMAGE_BYTES >> 20);
    Ok(bytes)
}

const FILM_MODEL: &str = "sora-2";
pub const FILM_SIZES: [&str; 2] = ["1280x720", "720x1280"];
pub const MAX_CLIP_BYTES: usize = 256 << 20;

pub async fn film(
    workspace: &Path,
    provider_id: Option<&str>,
    prompt: &str,
    seconds: u32,
    size: &str,
) -> Result<Vec<u8>> {
    ensure!(FILM_SIZES.contains(&size), "video size is one of {}", FILM_SIZES.join(", "));
    ensure!(matches!(seconds, 4 | 8 | 12), "videos are 4, 8 or 12 seconds long");
    ensure!(!prompt.trim().is_empty() && prompt.len() <= 32_000, "describe the video in at most 32000 bytes");
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    ensure!(provider.kind == ProviderKind::OpenAI, "{} has no video model Cascade can use", provider.name);
    let body = serde_json::json!({"model": FILM_MODEL, "prompt": prompt, "seconds": seconds.to_string(), "size": size});
    let started: serde_json::Value = read_json(send_body(workspace, provider, "/videos", body, false).await?).await?;
    let id = started["id"].as_str().context("the video model returned no job")?.to_string();
    ensure!(
        !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "the video model returned an unexpected job id"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(1800);
    loop {
        tokio::time::sleep(Duration::from_secs(6)).await;
        ensure!(std::time::Instant::now() < deadline, "the video was not ready after 30 minutes");
        let (url, target) = prepare(workspace, provider, &format!("videos/{id}"))?;
        let response =
            authorize(network::client(target).get(url).timeout(REQUEST_TIMEOUT), workspace, provider)?.send().await?;
        let state: serde_json::Value = serde_json::from_slice(
            &network::read_limited(network::ensure_success(response).await?, network::MAX_RESPONSE_BYTES).await?,
        )?;
        match state["status"].as_str().unwrap_or_default() {
            "completed" => break,
            "failed" => bail!(
                "the video model could not make it: {}",
                state["error"]["message"].as_str().unwrap_or("no reason given").chars().take(300).collect::<String>()
            ),
            _ => {}
        }
    }
    let (url, target) = prepare(workspace, provider, &format!("videos/{id}/content"))?;
    let response = authorize(network::client(target).get(url).timeout(Duration::from_secs(900)), workspace, provider)?
        .send()
        .await?;
    network::read_limited(network::ensure_success(response).await?, MAX_CLIP_BYTES).await
}

pub fn sound_provider(workspace: &Path) -> Option<String> {
    let store = load(workspace).ok()?;
    store
        .providers
        .iter()
        .find(|(id, p)| {
            p.enabled
                && p.kind == ProviderKind::ElevenLabs
                && (has_key(workspace, id) || p.api_key_env.as_deref().is_some_and(|name| env::var_os(name).is_some()))
        })
        .map(|(id, _)| id.clone())
}

async fn sound_request(workspace: &Path, path: &str, body: serde_json::Value) -> Result<Vec<u8>> {
    let store = load(workspace)?;
    let id = sound_provider(workspace)
        .context("add an ElevenLabs key under Models & API to make music and sound effects")?;
    let provider = resolve_provider(&store, Some(&id))?;
    let (url, target) = prepare(workspace, provider, path)?;
    let request = network::client(target).post(url).json(&body).timeout(Duration::from_secs(600));
    let response = authorize(request, workspace, provider)?.send().await?;
    network::read_limited(network::ensure_success(response).await?, MAX_CLIP_BYTES).await
}

pub async fn compose(workspace: &Path, prompt: &str, seconds: f64, instrumental: bool) -> Result<Vec<u8>> {
    ensure!(!prompt.trim().is_empty() && prompt.len() <= 4000, "describe the music in at most 4000 bytes");
    ensure!(seconds.is_finite() && (10.0..=300.0).contains(&seconds), "music is 10 to 300 seconds long");
    sound_request(workspace, "music", serde_json::json!({"prompt": prompt, "music_length_ms": (seconds * 1000.0).round() as u64, "force_instrumental": instrumental})).await
}

pub async fn sound_effect(workspace: &Path, prompt: &str, seconds: Option<f64>) -> Result<Vec<u8>> {
    ensure!(!prompt.trim().is_empty() && prompt.len() <= 1000, "describe the sound in at most 1000 bytes");
    let mut body = serde_json::json!({"text": prompt});
    if let Some(seconds) = seconds {
        ensure!(seconds.is_finite() && (0.5..=22.0).contains(&seconds), "sound effects are 0.5 to 22 seconds long");
        body["duration_seconds"] = seconds.into();
    }
    sound_request(workspace, "sound-generation", body).await
}

pub fn provider_is_local(workspace: &Path, provider_id: &str) -> Result<bool> {
    is_local(workspace, Some(provider_id))
}

pub fn is_local(workspace: &Path, provider_id: Option<&str>) -> Result<bool> {
    if provider_id == Some(FREE) {
        return Ok(false);
    }
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    let url = Url::parse(&provider.base_url)?;
    Ok(destination(provider.kind, &url) == Destination::Loopback)
}

fn audio_provider<'a>(store: &'a ProviderStore, provider_id: &str) -> Result<&'a ProviderSpec> {
    let provider = resolve_provider(store, Some(provider_id))?;
    ensure!(
        matches!(provider.kind, ProviderKind::OpenAI | ProviderKind::OpenAICompatible),
        "{} does not offer an OpenAI style audio API",
        provider.name
    );
    Ok(provider)
}

pub async fn transcribe(
    workspace: &Path,
    provider_id: &str,
    model: &str,
    audio: Vec<u8>,
    media_type: &str,
    language: Option<&str>,
) -> Result<String> {
    ensure!(AUDIO_TYPES.contains(&media_type), "unsupported audio type {media_type}");
    ensure!(
        !audio.is_empty() && audio.len() <= MAX_AUDIO_BYTES,
        "audio must be 1 byte to {} MiB",
        MAX_AUDIO_BYTES >> 20
    );
    let store = load(workspace)?;
    let provider = audio_provider(&store, provider_id)?;
    let (url, target) = prepare(workspace, provider, "audio/transcriptions")?;
    let extension = media_type.rsplit('/').next().unwrap_or("wav").trim_start_matches("x-");
    let part =
        netwrd::compat::multipart::Part::bytes(audio).file_name(format!("speech.{extension}")).mime_str(media_type)?;
    let mut form = netwrd::compat::multipart::Form::new()
        .part("file", part)
        .text("model", model.to_string())
        .text("response_format", "json");
    if let Some(language) =
        language.filter(|l| l.len() <= 12 && l.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-'))
    {
        form = form.text("language", language.to_string());
    }
    let request = network::client(target).post(url).multipart(form).timeout(REQUEST_TIMEOUT);
    let response = authorize(request, workspace, provider)?.send().await?;
    let bytes = network::read_limited(network::ensure_success(response).await?, network::MAX_RESPONSE_BYTES).await?;
    #[derive(Deserialize)]
    struct Transcript {
        text: String,
    }
    Ok(serde_json::from_slice::<Transcript>(&bytes).context("the provider returned an unexpected transcript")?.text)
}

pub async fn speak(workspace: &Path, provider_id: &str, model: &str, voice: &str, text: &str) -> Result<Vec<u8>> {
    ensure!(!text.trim().is_empty() && text.len() <= 4096, "speech text must be 1 to 4096 bytes");
    let store = load(workspace)?;
    let provider = audio_provider(&store, provider_id)?;
    let (url, target) = prepare(workspace, provider, "audio/speech")?;
    let body = serde_json::json!({ "model": model, "voice": voice, "input": text, "response_format": "wav" });
    let request = network::client(target).post(url).json(&body).timeout(REQUEST_TIMEOUT);
    let response = authorize(request, workspace, provider)?.send().await?;
    network::read_limited(network::ensure_success(response).await?, MAX_AUDIO_BYTES).await
}

/// A spoken reply from a model that speaks for itself.
#[derive(Debug, Clone)]
pub struct VoiceReply {
    /// What the model said, as text (its own transcript).
    pub transcript: String,
    pub audio: Vec<u8>,
    pub media_type: String,
}

/// Voice to voice: sends the user's recording to a model that hears audio and asks it to answer
/// with audio, over the OpenAI chat completions API. The user's words are never turned into text by
/// Cascade; earlier turns of the conversation go along as text.
pub async fn converse_audio(
    workspace: &Path,
    provider_id: Option<&str>,
    model: &str,
    system: &str,
    history: &[crate::session::Message],
    wav: &[u8],
    voice: &str,
) -> Result<VoiceReply> {
    ensure!(
        wav.starts_with(b"RIFF") && wav.len() <= MAX_AUDIO_BYTES,
        "the recording must be a WAV file of at most {} MiB",
        MAX_AUDIO_BYTES >> 20
    );
    let voice: String =
        voice.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(32).collect();
    let store = load(workspace)?;
    let provider = resolve_provider(&store, provider_id)?;
    ensure!(
        matches!(provider.kind, ProviderKind::OpenAI | ProviderKind::OpenAICompatible),
        "{} has no OpenAI style audio chat; pick an OpenAI, OpenRouter or compatible provider",
        provider.name
    );
    let model = validate_model_name(model)?;
    let mut messages = Vec::new();
    if !system.trim().is_empty() {
        messages.push(serde_json::json!({"role": "system", "content": system}));
    }
    for turn in select_history(history, "", 120_000).into_iter().filter(|t| !t.content.is_empty()) {
        messages.push(serde_json::json!({"role": role_name(turn.role), "content": turn.content}));
    }
    messages.push(serde_json::json!({"role": "user", "content": [{"type": "input_audio", "input_audio": {"data": base64(wav), "format": "wav"}}]}));
    let body = serde_json::json!({
        "model": model,
        "modalities": ["text", "audio"],
        "audio": {"voice": if voice.is_empty() { "alloy" } else { voice.as_str() }, "format": "wav"},
        "messages": messages,
    });
    let value = read_json(send_body(workspace, provider, "chat/completions", body, false).await?).await?;
    let message = &value["choices"][0]["message"];
    let audio = &message["audio"];
    let data = audio["data"].as_str().context("the model answered without audio; it may not speak natively")?;
    let transcript =
        audio["transcript"].as_str().or(message["content"].as_str()).unwrap_or_default().trim().to_string();
    let audio = base64_decode(data)?;
    ensure!(!audio.is_empty() && audio.len() <= MAX_AUDIO_BYTES, "the spoken reply is empty or too long");
    Ok(VoiceReply { transcript, audio, media_type: "audio/wav".into() })
}

#[cfg(test)]
mod thinking_tests {
    use super::*;

    #[test]
    fn gemini_thoughts_split_across_pieces_become_thinking() {
        let mut collected = Collected::default();
        for piece in ["<tho", "ught>plan it", "</thou", "ght>The answer"] {
            emit_content(None, &mut collected, piece);
        }
        assert_eq!(collected.thinking, "plan it");
        assert_eq!(collected.text, "The answer");
    }

    #[test]
    fn mistral_thinking_parts_are_read() {
        let content = serde_json::json!([{"type": "thinking", "thinking": [{"type": "text", "text": "check"}]}, {"type": "text", "text": "done"}]);
        assert_eq!(content_parts(&content), ("check".to_string(), "done".to_string()));
        assert_eq!(content_parts(&serde_json::json!("plain")), (String::new(), "plain".to_string()));
    }
}

#[cfg(test)]
mod free_tests {
    use super::*;

    #[test]
    fn keyless_providers_are_ready_without_setup() {
        let dir = extras::tmp::tempdir().unwrap();
        let store = load(dir.path()).unwrap();
        for (id, model) in KEYLESS {
            let spec = store.providers.get(id).unwrap_or_else(|| panic!("{id} is missing"));
            assert!(spec.enabled && spec.api_key_env.is_none());
            assert_eq!(spec.default_model.as_deref(), Some(model));
            assert!(keyless(id));
        }
        assert!(!keyless("openai"));
        assert!(!is_local(dir.path(), Some(FREE)).unwrap());
    }

    #[test]
    fn every_listed_preset_has_a_valid_base_url() {
        for id in [
            "kilo",
            "pollinations",
            "orcarouter",
            "tokenrouter",
            "groq",
            "together",
            "fireworks",
            "xai",
            "cerebras",
            "perplexity",
            "deepinfra",
            "nvidia",
            "moonshot",
            "zai",
            "qwen",
            "minimax",
            "cohere",
            "sambanova",
            "nebius",
            "novita",
            "hyperbolic",
            "siliconflow",
            "chutes",
            "huggingface",
            "github",
        ] {
            let (kind, base) = preset(id).unwrap_or_else(|| panic!("no preset for {id}"));
            assert!(parse_base_url(kind, base).is_ok(), "{id}: {base}");
        }
    }
}
