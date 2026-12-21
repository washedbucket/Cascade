//! Tests of model capabilities: names map to capabilities without substring accidents, GGUF metadata and projectors are
//! read, and fallback picks a capable model or refuses.

use cascade_cli::model::capability::{self, Candidate, FallbackPolicy, Need};

fn string(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u64).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

fn gguf(pairs: &[(&str, &str)], tokens: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0x4655_4747u32.to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&((pairs.len() + usize::from(!tokens.is_empty())) as u64).to_le_bytes());
    for (key, value) in pairs {
        string(&mut out, key);
        out.extend_from_slice(&8u32.to_le_bytes());
        string(&mut out, value);
    }
    if !tokens.is_empty() {
        string(&mut out, "tokenizer.ggml.tokens");
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(tokens.len() as u64).to_le_bytes());
        for token in tokens {
            string(&mut out, token);
        }
    }
    out.resize(out.len().div_ceil(32) * 32, 0);
    out.extend_from_slice(&[0u8; 32]);
    out
}

#[test]
fn model_names_map_to_capabilities_without_substring_accidents() {
    let gpt = capability::for_api("gpt-4o");
    assert!(gpt.vision && gpt.tool_calling && !gpt.reasoning);
    assert!(capability::for_api("o3-mini").reasoning);
    assert!(capability::for_api("o4-mini").vision);
    assert!(capability::for_api("claude-opus-5").reasoning);
    assert!(capability::for_api("gemini-2.5-pro").context >= 1_000_000);
    let qwen = capability::from_name("Qwen2.5-VL-7B-Instruct", 32768);
    assert!(qwen.vision && qwen.image_input && qwen.max_images > 0);
    assert!(capability::from_name("gemma-4-12b-it", 131072).vision);
    let llama = capability::from_name("llama-3.1-8b-instruct", 131072);
    assert!(!llama.vision && !llama.reasoning && llama.long_context);
    assert!(!capability::from_name("mistral-7b-v0.1", 8192).reasoning);
    assert!(!capability::from_name("photo3-base", 8192).reasoning);
    assert!(capability::from_name("deepseek-r1-distill-qwen-7b", 32768).reasoning);
    assert!(!capability::for_api("text-embedding-3-large").tool_calling);
    let image = capability::for_api("gpt-image-1");
    assert!(image.image_generation && !image.tool_calling);
}

#[test]
fn local_gguf_capabilities_come_from_metadata_and_a_projector_next_to_the_model() {
    let dir = extras::tmp::tempdir().unwrap();
    let plain = dir.path().join("plain").join("model.gguf");
    std::fs::create_dir_all(plain.parent().unwrap()).unwrap();
    std::fs::write(&plain, gguf(&[("general.architecture", "llama"), ("general.name", "tiny")], &[])).unwrap();
    let caps = capability::for_local(&plain).unwrap();
    assert!(caps.text && !caps.vision && !caps.reasoning && !caps.tool_calling);

    let thinker = dir.path().join("thinker").join("model.gguf");
    std::fs::create_dir_all(thinker.parent().unwrap()).unwrap();
    std::fs::write(
        &thinker,
        gguf(
            &[("general.architecture", "qwen2"), ("tokenizer.chat_template", "{% if tools %}<tool_call>{% endif %}")],
            &["<think>", "</think>", "a"],
        ),
    )
    .unwrap();
    let caps = capability::for_local(&thinker).unwrap();
    assert!(caps.reasoning && caps.tool_calling && !caps.vision);

    std::fs::write(thinker.parent().unwrap().join("mmproj-model-f16.gguf"), b"x").unwrap();
    let caps = capability::for_local(&thinker).unwrap();
    assert!(caps.vision && caps.image_input && caps.max_images > 0);
    assert!(capability::for_local(&dir.path().join("missing.gguf")).is_err());
}

fn candidate(reference: &str, local: bool, vision: bool) -> Candidate {
    let mut caps = capability::from_name("plain-model", 32768);
    caps.vision = vision;
    caps.image_input = vision;
    Candidate { reference: reference.into(), label: reference.into(), local, capabilities: caps }
}

#[test]
fn fallback_picks_a_capable_model_in_the_configured_order_or_refuses() {
    let candidates = vec![
        candidate("local:text", true, false),
        candidate("provider:a:see", false, true),
        candidate("local:see", true, true),
    ];
    let kept = capability::select(&candidates, "local:text", &[], &[], FallbackPolicy::Automatic, true).unwrap();
    assert!(!kept.fallback && kept.reference == "local:text");

    let local_first =
        capability::select(&candidates, "local:text", &[Need::Vision], &[], FallbackPolicy::Automatic, true).unwrap();
    assert!(local_first.fallback);
    assert_eq!(local_first.reference, "local:see");
    let ordered = capability::select(
        &candidates,
        "local:text",
        &[Need::Vision],
        &["provider:a:see".into()],
        FallbackPolicy::Automatic,
        true,
    )
    .unwrap();
    assert_eq!(ordered.reference, "provider:a:see");
    assert!(ordered.reason.contains("image understanding"));

    assert!(capability::select(&candidates, "local:text", &[Need::Vision], &[], FallbackPolicy::Never, true).is_err());
    let only_text = vec![candidate("local:text", true, false)];
    assert!(
        capability::select(&only_text, "local:text", &[Need::Vision], &[], FallbackPolicy::Automatic, true)
            .unwrap_err()
            .to_string()
            .contains("no configured model")
    );
    assert!(capability::select(&only_text, "local:gone", &[], &[], FallbackPolicy::Automatic, true).is_err());

    let mut plain = candidate("local:plain", true, false);
    plain.capabilities.reasoning = false;
    let soft =
        capability::select(&[plain], "local:plain", &[Need::Reasoning], &[], FallbackPolicy::Automatic, true).unwrap();
    assert!(!soft.fallback && soft.dropped == vec![Need::Reasoning]);
}
