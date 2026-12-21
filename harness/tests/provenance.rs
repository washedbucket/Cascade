//! Tests of model downloads: only model formats install, sources match by label, untrusted ones need a digest, files
//! must parse as what they claim, and provenance is recorded.

use cascade_cli::{model, network};
use std::fs;

fn tiny_gguf(architecture: Option<&str>, tensors: bool) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0x4655_4747u32.to_le_bytes());
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(tensors as u64).to_le_bytes());
    out.extend_from_slice(&(architecture.is_some() as u64).to_le_bytes());
    if let Some(name) = architecture {
        let key = "general.architecture";
        out.extend_from_slice(&(key.len() as u64).to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(name.len() as u64).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    if tensors {
        let name = "output_norm.weight";
        out.extend_from_slice(&(name.len() as u64).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&8u64.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
    }
    out.resize(out.len().div_ceil(32) * 32, 0);
    out.extend_from_slice(&[0u8; 32]);
    out
}

#[test]
fn only_model_formats_are_installable() {
    assert_eq!(model::model_extension("llama.Q4_K_M.gguf").unwrap(), "gguf");
    assert_eq!(model::model_extension("weights.SAFETENSORS").unwrap(), "safetensors");
    for name in ["setup.exe", "model.bin", "model.gguf.exe", "model", "archive.zip", "run.ps1"] {
        assert!(model::model_extension(name).is_err(), "{name} must be refused");
    }
}

#[test]
fn trusted_sources_are_matched_by_label_not_by_substring() {
    let trusted = |raw: &str| model::trusted_model_host(&netwrd::compat::Url::parse(raw).unwrap());
    assert!(trusted("https://huggingface.co/org/repo/resolve/main/model.gguf"));
    assert!(trusted("https://hf.co/org/repo/resolve/main/model.gguf"));
    assert!(!trusted("https://evilhuggingface.co/model.gguf"));
    assert!(!trusted("https://huggingface.co.attacker.example/model.gguf"));
    assert!(!trusted("https://cdn.example.com/huggingface.co/model.gguf"));
}

#[tokio::test]
async fn untrusted_sources_need_a_digest_before_any_request_is_made() {
    let dir = extras::tmp::tempdir().unwrap();
    network::update(dir.path(), network::Mode::Allow, Vec::new()).unwrap();
    let error = model::install(dir.path(), "https://models.example.com/poisoned.gguf", None, None).await.unwrap_err();
    assert!(format!("{error:#}").contains("trusted"), "{error:#}");
    let error = model::install(dir.path(), "https://huggingface.co/org/repo/resolve/main/payload.exe", None, None)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("never installed"), "{error:#}");
    assert!(!dir.path().join(".cascade").join("models").exists());
}

#[test]
fn downloads_must_parse_as_the_format_they_claim() {
    let dir = extras::tmp::tempdir().unwrap();
    let staged = dir.path().join("model.gguf.partial");

    fs::write(&staged, tiny_gguf(Some("llama"), true)).unwrap();
    let manifest = model::validate_model_file(&staged, "gguf").unwrap();
    assert_eq!(manifest.architecture.as_deref(), Some("llama"));
    assert_eq!(manifest.tensors, 1);

    fs::write(&staged, b"MZ\x90\x00 this is an executable, not a model").unwrap();
    assert!(model::validate_model_file(&staged, "gguf").is_err());

    fs::write(&staged, tiny_gguf(None, true)).unwrap();
    assert!(model::validate_model_file(&staged, "gguf").is_err());

    fs::write(&staged, tiny_gguf(Some("llama"), false)).unwrap();
    assert!(model::validate_model_file(&staged, "gguf").is_err());
}

#[test]
fn safetensors_offsets_must_stay_inside_the_file() {
    let dir = extras::tmp::tempdir().unwrap();
    let path = dir.path().join("weights.safetensors.partial");
    let write = |header: &str, data: usize| {
        let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
        bytes.extend_from_slice(header.as_bytes());
        bytes.resize(bytes.len() + data, 0);
        fs::write(&path, bytes).unwrap();
    };
    write(r#"{"w":{"dtype":"F32","shape":[2],"data_offsets":[0,8]}}"#, 8);
    assert_eq!(model::validate_model_file(&path, "safetensors").unwrap().tensors, 1);
    write(r#"{"w":{"dtype":"F32","shape":[2],"data_offsets":[0,4096]}}"#, 8);
    assert!(model::validate_model_file(&path, "safetensors").is_err());
    write(r#"{"w":{"dtype":"F32","shape":[2],"data_offsets":[8,0]}}"#, 8);
    assert!(model::validate_model_file(&path, "safetensors").is_err());
    write(r#"{"w":{"dtype":"F32","shape":[2]}}"#, 8);
    assert!(model::validate_model_file(&path, "safetensors").is_err());
}

#[test]
fn provenance_sits_next_to_the_model() {
    let path = std::path::Path::new("models").join("llama.gguf");
    assert_eq!(model::provenance_path(&path), std::path::Path::new("models").join("llama.gguf.provenance.json"));
}
