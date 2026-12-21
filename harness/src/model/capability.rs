//! What a model can do (vision, audio, tools, reasoning, long context) from its name or its GGUF metadata, how its
//! thinking is controlled, and which models speak natively.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const LONG_CONTEXT_TOKENS: usize = 128 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub text: bool,
    pub vision: bool,
    pub image_input: bool,
    pub image_generation: bool,
    pub tool_calling: bool,
    pub reasoning: bool,
    pub streaming: bool,
    pub structured_output: bool,
    pub long_context: bool,
    pub context: usize,
    pub max_images: usize,
    #[serde(default)]
    pub uncensored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Vision,
    ImageGeneration,
    ToolCalling,
    Reasoning,
    StructuredOutput,
    Streaming,
    Context(usize),
}

impl Need {
    pub fn label(self) -> String {
        match self {
            Self::Vision => "image understanding".into(),
            Self::ImageGeneration => "image generation".into(),
            Self::ToolCalling => "tool calling".into(),
            Self::Reasoning => "reasoning".into(),
            Self::StructuredOutput => "structured output".into(),
            Self::Streaming => "streaming".into(),
            Self::Context(tokens) => format!("a context of {tokens} tokens"),
        }
    }
}

impl Capabilities {
    pub fn satisfies(&self, need: Need) -> bool {
        match need {
            Need::Vision => self.vision && self.image_input,
            Need::ImageGeneration => self.image_generation,
            Need::ToolCalling => self.tool_calling,
            Need::Reasoning => self.reasoning,
            Need::StructuredOutput => self.structured_output,
            Need::Streaming => self.streaming,
            Need::Context(tokens) => self.context >= tokens,
        }
    }

    pub fn missing(&self, needs: &[Need]) -> Vec<Need> {
        needs.iter().copied().filter(|need| !self.satisfies(*need)).collect()
    }
}

fn family(name: &str) -> String {
    name.to_ascii_lowercase().replace(['_', ' '], "-")
}

fn has_any(name: &str, parts: &[&str]) -> bool {
    parts.iter().any(|part| name.contains(part))
}

fn has_segment(name: &str, prefixes: &[&str]) -> bool {
    name.split(['-', '/', ':', '.']).any(|segment| {
        prefixes.iter().any(|p| {
            segment == *p || (segment.starts_with(p) && segment[p.len()..].chars().all(|c| c.is_ascii_alphabetic()))
        })
    })
}

pub fn from_name(name: &str, context: usize) -> Capabilities {
    let n = family(name);
    let vision = has_any(
        &n,
        &[
            "-vl",
            "vl-",
            "vision",
            "llava",
            "gemma-3",
            "gemma3",
            "gemma-4",
            "gemma4",
            "pixtral",
            "smolvlm",
            "idefics",
            "internvl",
            "minicpm-v",
            "moondream",
            "qwen2.5-omni",
            "gpt-4o",
            "gpt-4.1",
            "gpt-5",
            "claude-3",
            "claude-sonnet",
            "claude-opus",
            "claude-haiku",
            "claude-4",
            "claude-fable",
            "gemini",
            "grok-4",
            "llama-4",
            "mistral-medium",
            "mistral-small-3",
        ],
    ) || has_segment(&n, &["o3", "o4"]);
    let vision = vision && !has_any(&n, &["embedding", "whisper", "tts", "rerank"]);
    let reasoning = has_segment(&n, &["o1", "o3", "o4", "r1"])
        || has_any(
            &n,
            &[
                "gpt-5",
                "reason",
                "think",
                "qwq",
                "qwen3",
                "qwen-3",
                "deepseek-v3.1",
                "deepseek-v4",
                "claude-3-7",
                "claude-3.7",
                "claude-sonnet-4",
                "claude-opus-4",
                "claude-4",
                "claude-sonnet-5",
                "claude-opus-5",
                "claude-fable",
                "gemini-2.5",
                "gemini-3",
                "glm-4.5",
                "glm-5",
                "magistral",
                "phi-4-reasoning",
                "grok-3-mini",
                "grok-4",
                "kimi-k2-thinking",
            ],
        );
    let tools = !has_any(
        &n,
        &["embedding", "whisper", "tts", "rerank", "dall-e", "gpt-image", "imagen", "flux", "stable-diffusion", "sdxl"],
    );
    let image_generation = has_any(
        &n,
        &[
            "dall-e",
            "gpt-image",
            "imagen",
            "flux",
            "stable-diffusion",
            "sdxl",
            "gemini-2.0-flash-exp-image",
            "gemini-2.5-flash-image",
        ],
    );
    let context = if context > 0 { context } else { crate::engine::DEFAULT_CONTEXT };
    Capabilities {
        text: !image_generation || has_any(&n, &["gemini"]),
        vision,
        image_input: vision,
        image_generation,
        tool_calling: tools,
        reasoning,
        streaming: true,
        structured_output: tools,
        long_context: context >= LONG_CONTEXT_TOKENS,
        context,
        max_images: if vision { 8 } else { 0 },
        uncensored: is_uncensored(name),
    }
}

/// Models that hear and speak themselves over the chat completions API (audio in, audio out), so a
/// voice conversation needs no speech-to-text or text-to-speech step: OpenAI's audio models and
/// Qwen's Omni models (including through OpenRouter or a custom endpoint).
pub fn speaks_natively(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let model = lower.rsplit(['/', ':']).next().unwrap_or(&lower);
    model.contains("gpt-4o-audio")
        || model.contains("gpt-4o-mini-audio")
        || model.starts_with("gpt-audio")
        || model.contains("-omni")
        || model.starts_with("omni-")
}

pub fn is_uncensored(name: &str) -> bool {
    let n = family(name);
    has_any(
        &n,
        &[
            "abliterat",
            "uncensor",
            "unfilter",
            "unaligned",
            "unlocked",
            "dolphin",
            "hermes-3-lexi",
            "lexi-uncensored",
            "josiefied",
            "obliterat",
            "heretic",
        ],
    )
}

pub fn api_context(name: &str) -> usize {
    let n = family(name);
    if has_any(&n, &["gemini-1.5", "gemini-2", "gemini-3", "gpt-4.1", "llama-4"]) {
        1_000_000
    } else if has_any(&n, &["claude", "gpt-5"]) || has_segment(&n, &["o1", "o3", "o4"]) {
        200_000
    } else if has_any(&n, &["gpt-4o", "gpt-4-turbo", "deepseek", "qwen", "mistral", "grok", "glm", "kimi"]) {
        128_000
    } else {
        32_768
    }
}

/// Whether a model's thinking can be turned off, always runs, or does not exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingControl {
    Toggle,
    Always,
    Never,
}

/// How a model's reasoning can be steered, for the effort menu: the effort levels that change something for this
/// model, in order, and whether its thinking can be switched off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reasoning {
    pub levels: Vec<crate::config::Effort>,
    pub thinking: ThinkingControl,
    /// What the levels change, in a few words.
    pub note: &'static str,
}

/// The effort levels that mean something for `name`. Local models get a real thinking budget from Cascade's engine
/// for every level; a provider only offers what its API takes: OpenAI's reasoning effort (with "minimal" for GPT-5),
/// Anthropic's and Gemini's thinking budgets, and nothing for models that think on their own terms.
pub fn reasoning_of(name: &str, capabilities: &Capabilities, local: bool) -> Reasoning {
    use crate::config::Effort::{Fast, High, Low, Max, Medium};
    let n = family(name);
    let never = Reasoning {
        levels: Vec::new(),
        thinking: ThinkingControl::Never,
        note: "This model does not think before answering.",
    };
    if !capabilities.reasoning {
        return never;
    }
    let always = has_segment(&n, &["o1", "o3", "o4", "r1"])
        || has_any(
            &n,
            &[
                "gpt-5",
                "gpt-oss",
                "qwq",
                "reasoner",
                "-thinking",
                "magistral",
                "phi-4-reasoning",
                "gemini-2.5-pro",
                "gemini-3-pro",
                "grok-4",
            ],
        );
    let thinking = if always { ThinkingControl::Always } else { ThinkingControl::Toggle };
    if local {
        let levels = if has_any(&n, &["gpt-oss"]) { vec![Low, Medium, High] } else { vec![Low, Medium, High, Max] };
        return Reasoning { levels, thinking, note: "Sets how many tokens the model may think for before it answers." };
    }
    if has_any(&n, &["gpt-5"]) {
        return Reasoning {
            levels: vec![Fast, Low, Medium, High],
            thinking,
            note: "OpenAI's reasoning effort; Fast is minimal reasoning.",
        };
    }
    if has_segment(&n, &["o1", "o3", "o4"]) || has_any(&n, &["gpt-oss", "grok-3-mini"]) {
        return Reasoning { levels: vec![Low, Medium, High], thinking, note: "The provider's reasoning effort." };
    }
    if has_any(&n, &["claude", "gemini"]) {
        return Reasoning {
            levels: vec![Low, Medium, High, Max],
            thinking,
            note: "The provider's thinking budget, from 2k to 32k tokens.",
        };
    }
    if has_segment(&n, &["r1"])
        || has_any(
            &n,
            &[
                "reasoner",
                "qwq",
                "kimi-k2-thinking",
                "deepseek-v3.1",
                "deepseek-v4",
                "glm-4.5",
                "glm-5",
                "qwen3",
                "qwen-3",
            ],
        )
    {
        return Reasoning { levels: Vec::new(), thinking, note: "The provider decides how long this model thinks." };
    }
    Reasoning { levels: vec![Low, Medium, High], thinking, note: "The provider's reasoning effort." }
}

pub fn for_api(model: &str) -> Capabilities {
    from_name(model, api_context(model))
}

pub fn has_projector(model_path: &Path) -> bool {
    let Some(directory) = model_path.parent() else { return false };
    let Ok(entries) = std::fs::read_dir(directory) else { return false };
    entries.filter_map(|entry| entry.ok()).any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name.contains("mmproj") && name.ends_with(".gguf")
    })
}

pub fn for_local(model_path: &Path) -> Result<Capabilities> {
    let extension = model_path.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
    if extension != "gguf" {
        let name = model_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let mut caps = from_name(name, crate::engine::DEFAULT_CONTEXT);
        caps.vision = false;
        caps.image_input = false;
        caps.max_images = 0;
        return Ok(caps);
    }
    let (_mapped, gguf) = crate::engine::gguf::Gguf::open(model_path)?;
    let name = [
        gguf.name().unwrap_or(""),
        gguf.architecture().unwrap_or(""),
        model_path.file_stem().and_then(|s| s.to_str()).unwrap_or(""),
    ]
    .join(" ");
    let trained =
        gguf.context_length().unwrap_or(crate::engine::DEFAULT_CONTEXT as u64).min(usize::MAX as u64) as usize;
    let context = if crate::engine::resources::long_context() {
        trained
            .max((trained * crate::engine::model::LONG_CONTEXT_STRETCH).min(crate::engine::model::LONG_CONTEXT_LIMIT))
    } else {
        trained
    };
    let mut caps = from_name(&name, context);
    let template = gguf.get("tokenizer.chat_template").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
    let think_token = gguf
        .get("tokenizer.ggml.tokens")
        .and_then(|v| v.as_array())
        .map(|tokens| {
            tokens
                .iter()
                .any(|t| matches!(t.as_str(), Some("<think>" | "[THINK]" | "<seed:think>" | "\u{25c1}think\u{25b7}")))
        })
        .unwrap_or(false);
    caps.reasoning =
        caps.reasoning || think_token || template.contains("<think>") || template.contains("enable_thinking");
    caps.tool_calling = template.contains("tools")
        || template.contains("tool_call")
        || template.contains("<tool")
        || (caps.tool_calling && !template.is_empty());
    caps.structured_output = true;
    let projector = has_projector(model_path);
    caps.vision = projector;
    caps.image_input = projector;
    caps.max_images = if projector { crate::engine::service::MAX_IMAGES } else { 0 };
    caps.image_generation = false;
    caps.text = true;
    Ok(caps)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub reference: String,
    pub label: String,
    pub local: bool,
    pub capabilities: Capabilities,
}

#[derive(Debug, Clone, Serialize)]
pub struct Selection {
    pub reference: String,
    pub capabilities: Capabilities,
    pub fallback: bool,
    pub reason: String,
    pub dropped: Vec<Need>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FallbackPolicy {
    #[default]
    Ask,
    Automatic,
    Never,
}

pub fn select(
    candidates: &[Candidate],
    preferred: &str,
    needs: &[Need],
    order: &[String],
    policy: FallbackPolicy,
    prefer_local: bool,
) -> Result<Selection> {
    let Some(first) = candidates.iter().find(|c| c.reference == preferred) else {
        bail!("the selected model {preferred} is not available")
    };
    let missing = first.capabilities.missing(needs);
    if missing.is_empty() {
        return Ok(Selection {
            reference: first.reference.clone(),
            capabilities: first.capabilities,
            fallback: false,
            reason: "the selected model supports everything this request needs".into(),
            dropped: Vec::new(),
        });
    }
    let hard: Vec<Need> = missing
        .iter()
        .copied()
        .filter(|n| matches!(n, Need::Vision | Need::ImageGeneration | Need::Context(_)))
        .collect();
    let soft: Vec<Need> = missing.iter().copied().filter(|n| !hard.contains(n)).collect();
    if hard.is_empty() {
        return Ok(Selection {
            reference: first.reference.clone(),
            capabilities: first.capabilities,
            fallback: false,
            reason: format!("continuing without {}", soft.iter().map(|n| n.label()).collect::<Vec<_>>().join(", ")),
            dropped: soft,
        });
    }
    if policy == FallbackPolicy::Never {
        bail!(
            "{} does not support {}, and fallback is turned off",
            first.label,
            hard.iter().map(|n| n.label()).collect::<Vec<_>>().join(", ")
        );
    }
    let mut ranked: Vec<&Candidate> = Vec::new();
    for reference in order {
        if let Some(candidate) = candidates.iter().find(|c| &c.reference == reference) {
            ranked.push(candidate);
        }
    }
    let mut rest: Vec<&Candidate> =
        candidates.iter().filter(|c| !order.contains(&c.reference) && c.reference != preferred).collect();
    rest.sort_by_key(|c| (c.local != prefer_local, c.capabilities.missing(needs).len()));
    ranked.extend(rest);
    let found = ranked
        .into_iter()
        .find(|c| c.reference != preferred && hard.iter().all(|need| c.capabilities.satisfies(*need)));
    match found {
        Some(candidate) => {
            let dropped = candidate.capabilities.missing(needs);
            Ok(Selection {
                reference: candidate.reference.clone(),
                capabilities: candidate.capabilities,
                fallback: true,
                reason: format!(
                    "{} does not support {}, so {} was chosen",
                    first.label,
                    hard.iter().map(|n| n.label()).collect::<Vec<_>>().join(", "),
                    candidate.label
                ),
                dropped,
            })
        }
        None => bail!("no configured model supports {}", hard.iter().map(|n| n.label()).collect::<Vec<_>>().join(", ")),
    }
}

pub fn text_only_note(images: usize) -> String {
    format!(
        "[{images} image(s) were attached, but the selected model cannot see images, so they were left out of this request]"
    )
}
