//! The stock tokenizer files of the CLIP, T5 and umT5 text encoders, for checkpoints that ship without them. They
//! are fetched once from the models' own Hugging Face repositories into `.cascade/models/tokenizers/`, and checked
//! against pinned SHA-256 digests on every load.

use anyhow::{Context, Result, bail};
use std::path::PathBuf;

/// (local name, repository, file, SHA-256)
const FILES: [(&str, &str, &str, &str); 4] = [
    (
        "clip-vocab.json",
        "openai/clip-vit-large-patch14",
        "vocab.json",
        "3f0c4f7d2086b61b38487075278ea9ed04edb53a03cbb045b86c27190fa8fb69",
    ),
    (
        "clip-merges.txt",
        "openai/clip-vit-large-patch14",
        "merges.txt",
        "9fd691f7c8039210e0fced15865466c65820d09b63988b0174bfe25de299051a",
    ),
    (
        "t5-spiece.model",
        "google/t5-v1_1-xxl",
        "spiece.model",
        "d60acb128cf7b7f2536e8f38a5b18a05535c9e14c7a355904270e15b0945ea86",
    ),
    (
        "umt5-spiece.model",
        "google/umt5-xxl",
        "spiece.model",
        "e3909a67b780650b35cf529ac782ad2b6b26e6d1f849d3fbb6a872905f452458",
    ),
];

fn digest(bytes: &[u8]) -> String {
    use extras::sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// The bytes of one stock file, fetched on first use.
pub fn load(name: &str) -> Result<Vec<u8>> {
    let &(_, repo, file, sha) =
        FILES.iter().find(|f| f.0 == name).with_context(|| format!("no stock tokenizer file {name}"))?;
    let workspace = std::env::current_dir()?;
    let path: PathBuf = workspace.join(".cascade").join("models").join("tokenizers").join(name);
    if let Ok(bytes) = std::fs::read(&path) {
        if digest(&bytes) == sha {
            return Ok(bytes);
        }
        let _ = std::fs::remove_file(&path);
    }
    let url = crate::model::hub::download_url(repo, file)?;
    let target = path.clone();
    // A thread of its own, so this works whether or not the caller is already inside an async runtime.
    std::thread::spawn(move || -> Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        runtime.block_on(crate::model::fetch(&workspace, &url, &target, &crate::model::Watch { progress: None, cancel: None }))?;
        Ok(())
    })
    .join()
    .map_err(|_| anyhow::anyhow!("the tokenizer download stopped"))?
    .with_context(|| format!("fetching the {name} tokenizer from {repo} (allow it with `cascade network allowlist huggingface.co hf.co`, or put the tokenizer files next to the model)"))?;
    let bytes = std::fs::read(&path)?;
    if digest(&bytes) != sha {
        let _ = std::fs::remove_file(&path);
        bail!("the downloaded {name} does not match its pinned digest");
    }
    Ok(bytes)
}
