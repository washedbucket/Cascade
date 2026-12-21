//! Choosing and calling a model: local models and providers listed with their capabilities, a request routed to one
//! that can do what it needs, and the effort levels each model understands.

use super::capability::{self, Candidate, Capabilities, Need, Selection};
use crate::config::{self, Effort};
use crate::engine::sampler::SamplingParams;
use crate::engine::service::Settings;
use crate::tools::agent::Backend;
use anyhow::{Result, bail, ensure};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

pub fn models_dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("models")
}

pub fn local_models(workspace: &Path) -> Vec<super::ModelInfo> {
    super::local(workspace)
}

type Key = (PathBuf, u64, Option<SystemTime>);

fn cached_local(path: &Path) -> Capabilities {
    static CACHE: Mutex<Option<HashMap<Key, Capabilities>>> = Mutex::new(None);
    let meta = std::fs::metadata(path).ok();
    let key = (path.to_path_buf(), meta.as_ref().map(|m| m.len()).unwrap_or(0), meta.and_then(|m| m.modified().ok()));
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some(found) = cache.get(&key) {
        return *found;
    }
    let caps = capability::for_local(path)
        .unwrap_or_else(|_| capability::from_name(&path.to_string_lossy(), crate::engine::DEFAULT_CONTEXT));
    if cache.len() > 256 {
        cache.clear();
    }
    cache.insert(key, caps);
    caps
}

pub fn catalog(workspace: &Path) -> Vec<Candidate> {
    let mut out = Vec::new();
    for model in local_models(workspace) {
        if model.format != "gguf" {
            continue;
        }
        out.push(Candidate {
            reference: format!("local:{}", model.id),
            label: model.id.clone(),
            local: true,
            capabilities: cached_local(&model.path),
        });
    }
    if let Ok(store) = crate::api::load(workspace) {
        for (id, spec) in store.providers {
            if !spec.enabled || !spec.kind.chats() {
                continue;
            }
            let Some(model) = spec.default_model.clone() else { continue };
            let usable = crate::api::has_key(workspace, &id)
                || spec.api_key_env.as_deref().is_some_and(|name| std::env::var_os(name).is_some())
                || matches!(spec.kind, crate::api::ProviderKind::Ollama)
                || crate::api::keyless(&id);
            if !usable {
                continue;
            }
            out.push(Candidate {
                reference: format!("provider:{id}:{model}"),
                label: format!("{model} ({})", spec.name),
                local: crate::api::provider_is_local(workspace, &id).unwrap_or(false),
                capabilities: capability::for_api(&model),
            });
        }
    }
    out
}

pub fn capabilities_of(workspace: &Path, reference: &str) -> Result<Capabilities> {
    if let Some(id) = reference.strip_prefix("local:") {
        let found = local_models(workspace)
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow::anyhow!("local model {id} is not installed"))?;
        return Ok(cached_local(&found.path));
    }
    if let Some(rest) = reference.strip_prefix("provider:") {
        let model = match rest.split_once(':') {
            Some((_, name)) if !name.is_empty() => name.to_string(),
            _ => {
                let store = crate::api::load(workspace)?;
                store.providers.get(rest).and_then(|p| p.default_model.clone()).unwrap_or_default()
            }
        };
        return Ok(capability::for_api(&model));
    }
    bail!("unknown model reference: {reference}")
}

/// The effort levels and thinking switch that mean something for `reference`, for the effort menu.
pub fn reasoning(workspace: &Path, reference: &str) -> Result<capability::Reasoning> {
    let caps = capabilities_of(workspace, reference)?;
    if let Some(id) = reference.strip_prefix("local:") {
        return Ok(capability::reasoning_of(id, &caps, true));
    }
    let rest = reference.strip_prefix("provider:").unwrap_or(reference);
    let name = match rest.split_once(':') {
        Some((_, name)) if !name.is_empty() => name.to_string(),
        _ => crate::api::load(workspace)
            .ok()
            .and_then(|s| s.providers.get(rest).and_then(|p| p.default_model.clone()))
            .unwrap_or_default(),
    };
    Ok(capability::reasoning_of(&name, &caps, false))
}

pub fn uncensored(workspace: &Path, reference: &str) -> bool {
    let listed = config::load(workspace).map(|c| c.uncensored_models.iter().any(|m| m == reference)).unwrap_or(false);
    listed
        || capabilities_of(workspace, reference).map(|c| c.uncensored).unwrap_or(false)
        || capability::is_uncensored(reference)
}

pub fn resolve(workspace: &Path, reference: &str, think: bool, effort: Effort) -> Result<(Backend, Capabilities)> {
    let config = config::load(workspace)?;
    let caps = capabilities_of(workspace, reference)?;
    let think = think && caps.reasoning;
    let budget = crate::api::reasoning_budget(effort) as usize;
    if let Some(id) = reference.strip_prefix("local:") {
        let found = local_models(workspace)
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow::anyhow!("local model {id} is not installed"))?;
        ensure!(
            found.format == "gguf",
            "local model {id} is {} and only GGUF models run in the local engine",
            found.format
        );
        let settings = Settings {
            context: config.context_window.min(caps.context.max(1024)),
            max_tokens: if think { config.max_tokens.max(budget) } else { config.max_tokens },
            sampling: SamplingParams {
                temperature: config.temperature,
                top_k: config.top_k,
                top_p: config.top_p,
                repeat_penalty: config.repeat_penalty,
                repeat_window: 64,
                seed: 0,
                min_p: config.min_p,
                presence_penalty: config.presence_penalty,
                ..Default::default()
            },
            draft: crate::engine::local::DEFAULT_DRAFT,
            think: if caps.reasoning { Some(think) } else { None },
            mtp: config.engine.mtp,
            think_budget: think.then_some(budget),
            preserve_thinking: config.preserve_thinking,
            helper: if config.engine.helper {
                let installed: Vec<(std::path::PathBuf, u64)> = local_models(workspace)
                    .into_iter()
                    .filter(|m| m.format == "gguf")
                    .map(|m| (m.path, m.bytes))
                    .collect();
                crate::engine::draft::find_helper(&found.path, &installed)
            } else {
                None
            },
        };
        return Ok((Backend::Local { path: found.path, settings }, caps));
    }
    if let Some(rest) = reference.strip_prefix("provider:") {
        let (id, model_name) = match rest.split_once(':') {
            Some((id, name)) => (id.to_string(), Some(name.to_string()).filter(|n| !n.is_empty())),
            None => (rest.to_string(), None),
        };
        let options = crate::api::AskOptions {
            reasoning: think.then_some(effort),
            max_tokens: Some(config.max_tokens as u32),
            temperature: Some(config.temperature),
            top_p: Some(config.top_p),
            images: Vec::new(),
            tools: Vec::new(),
        };
        return Ok((Backend::Provider { id: Some(id), model: model_name, options }, caps));
    }
    bail!("unknown model reference: {reference}")
}

pub fn needs_for(images: usize, tools: bool, reasoning: bool, prompt_tokens: usize) -> Vec<Need> {
    let mut needs = Vec::new();
    if images > 0 {
        needs.push(Need::Vision);
    }
    if tools {
        needs.push(Need::ToolCalling);
    }
    if reasoning {
        needs.push(Need::Reasoning);
    }
    if prompt_tokens > 0 {
        needs.push(Need::Context(prompt_tokens));
    }
    needs
}

pub fn route(workspace: &Path, preferred: &str, needs: &[Need]) -> Result<Selection> {
    let config = config::load(workspace)?;
    let mut candidates = catalog(workspace);
    if !candidates.iter().any(|c| c.reference == preferred) {
        let caps = capabilities_of(workspace, preferred)?;
        candidates.push(Candidate {
            reference: preferred.to_string(),
            label: preferred.to_string(),
            local: preferred.starts_with("local:"),
            capabilities: caps,
        });
    }
    capability::select(&candidates, preferred, needs, &config.fallback, config.fallback_policy, config.prefer_local)
}

pub async fn complete(workspace: &Path, reference: &str, system: &str, prompt: &str) -> Result<String> {
    complete_chat(workspace, reference, system, Vec::new(), prompt).await
}

pub async fn complete_chat(
    workspace: &Path,
    reference: &str,
    system: &str,
    history: Vec<crate::session::Message>,
    prompt: &str,
) -> Result<String> {
    let (backend, _) = resolve(workspace, reference, false, Effort::Medium)?;
    let mut turn = crate::tools::agent::Turn::with_backend(workspace, backend, false, system, history, prompt)?;
    match turn.advance().await? {
        crate::tools::agent::Step::Reply(text) => Ok(crate::tools::agent::take_thinking(&text).1),
        crate::tools::agent::Step::Approval(_) => bail!("the model asked for a tool during a plain completion"),
        crate::tools::agent::Step::Paused(pause) => bail!("{}", pause.reason),
    }
}

pub fn default_reference(workspace: &Path) -> Result<String> {
    let config = config::load(workspace)?;
    if let Some(model) = config.model.filter(|m| m.starts_with("local:") || m.starts_with("provider:")) {
        return Ok(model);
    }
    catalog(workspace)
        .into_iter()
        .next()
        .map(|c| c.reference)
        .ok_or_else(|| anyhow::anyhow!("no model is available; install a local model or add an API key"))
}

pub async fn complete_with_images(
    workspace: &Path,
    reference: &str,
    system: &str,
    prompt: &str,
    images: Vec<(String, Vec<u8>)>,
) -> Result<(String, String)> {
    let chosen = if images.is_empty() || capabilities_of(workspace, reference)?.vision {
        reference.to_string()
    } else {
        let catalog = catalog(workspace);
        let mut candidates = catalog;
        if !candidates.iter().any(|c| c.reference == reference) {
            candidates.push(Candidate {
                reference: reference.to_string(),
                label: reference.to_string(),
                local: reference.starts_with("local:"),
                capabilities: capabilities_of(workspace, reference)?,
            });
        }
        let config = config::load(workspace)?;
        capability::select(
            &candidates,
            reference,
            &[Need::Vision],
            &config.fallback,
            capability::FallbackPolicy::Automatic,
            config.prefer_local,
        )?
        .reference
    };
    let (mut backend, _) = resolve(workspace, &chosen, false, Effort::Medium)?;
    let mut local = Vec::new();
    match &mut backend {
        Backend::Provider { options, .. } => {
            for (media_type, data) in images {
                options.images.push(crate::api::ImageInput { media_type, data });
            }
        }
        Backend::Local { .. } => local = images.into_iter().map(|(_, data)| data).collect(),
    }
    let mut turn = crate::tools::agent::Turn::with_backend(workspace, backend, false, system, Vec::new(), prompt)?;
    turn.attach_images(local);
    match turn.advance().await? {
        crate::tools::agent::Step::Reply(text) => Ok((crate::tools::agent::take_thinking(&text).1, chosen)),
        crate::tools::agent::Step::Approval(_) => bail!("the model asked for a tool during a plain completion"),
        crate::tools::agent::Step::Paused(pause) => bail!("{}", pause.reason),
    }
}
