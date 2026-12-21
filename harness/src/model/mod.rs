//! Models on this computer: Cascade's own downloads and models found in other apps' folders, inspection,
//! recommendations for the hardware, and the `cascade model` commands.

use crate::network::{self, Destination};
use anyhow::{Context, Result, anyhow, bail, ensure};
use clap::Subcommand;
use extras::sha2::{Digest, Sha256};
use netwrd::compat::header::{CONTENT_RANGE, ETAG, IF_RANGE, LAST_MODIFIED, LOCATION, RANGE};
use netwrd::compat::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use tokio::fs as async_fs;
use tokio::io::AsyncWriteExt;

const MAX_MODEL_BYTES: u64 = 1 << 40;
const WRITE_BUFFER_BYTES: usize = 8 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const TRUSTED_MODEL_HOSTS: [&str; 2] = ["huggingface.co", "hf.co"];
const MODEL_EXTENSIONS: [&str; 2] = ["gguf", "safetensors"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub path: PathBuf,
    pub format: String,
    pub bytes: u64,
    pub context: usize,
    pub parameters: Option<u64>,
    #[serde(default)]
    pub architecture: Option<String>,
    /// Whether the local engine runs this architecture.
    #[serde(default)]
    pub compatible: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MirrorConfig {
    pub urls: Vec<String>,
}

#[derive(Subcommand, Debug)]
pub enum ModelCommand {
    List,
    Search {
        query: String,
    },
    Recommend,
    Inspect {
        path: PathBuf,
    },
    Install {
        url: String,
        #[arg(long)]
        filename: Option<String>,
        #[arg(long)]
        sha256: Option<String>,
    },
    Mirror {
        #[arg(long)]
        add: Option<String>,
        #[arg(long)]
        remove: Option<String>,
    },
    /// Use models that are already on disk: add or remove a folder (or a single file), or turn off detection of
    /// other apps' model folders (LM Studio, Hugging Face cache, llama.cpp, Jan, GPT4All).
    #[doc = " Use models that are already on disk: add or remove a folder (or a single file), or turn off detection of"]
    #[doc = " other apps' model folders (LM Studio, Hugging Face cache, llama.cpp, Jan, GPT4All)."]
    Folder {
        #[arg(long)]
        add: Option<PathBuf>,
        #[arg(long)]
        remove: Option<PathBuf>,
        #[arg(long)]
        auto_detect: Option<bool>,
    },
    /// The small model of the same family that drafts tokens for this one (speculative decoding), from the
    /// built-in catalog; `--download` fetches it so chats with this model pick it up as their helper.
    #[doc = " The small model of the same family that drafts tokens for this one (speculative decoding), from the"]
    #[doc = " built-in catalog; `--download` fetches it so chats with this model pick it up as their helper."]
    Drafter {
        path: PathBuf,
        #[arg(long)]
        download: bool,
    },
}

pub async fn handle(workspace: &Path, cmd: ModelCommand) -> Result<()> {
    match cmd {
        ModelCommand::List => {
            for x in local(workspace) {
                println!("{}\t{}\t{}", x.id, x.format, fmt_bytes(x.bytes));
            }
        }
        ModelCommand::Search { query } => {
            let q = query.to_lowercase();
            for x in local(workspace).into_iter().filter(|x| x.id.to_lowercase().contains(&q)) {
                println!("{}\t{}", x.id, x.format);
            }
        }
        ModelCommand::Recommend => {
            for x in recommend(workspace)? {
                println!("{}\t{}\t{}", x.id, x.format, fmt_bytes(x.bytes));
            }
        }
        ModelCommand::Inspect { path } => println!("{}", serde_json::to_string_pretty(&inspect(&path)?)?),
        ModelCommand::Install { url, filename, sha256 } => {
            let target = install(workspace, &url, filename.as_deref(), sha256.as_deref()).await?;
            println!("{}", target.display());
        }
        ModelCommand::Drafter { path, download } => {
            let bytes = std::fs::metadata(&path)?.len();
            let installed: Vec<(PathBuf, u64)> =
                local(workspace).into_iter().filter(|m| m.format == "gguf").map(|m| (m.path, m.bytes)).collect();
            if let Some(found) = crate::engine::draft::find_helper(&path, &installed) {
                println!("already installed: {}", found.display());
                return Ok(());
            }
            let model = crate::engine::model::LoadedModel::open(&path)?;
            let Some(drafter) = crate::engine::draft::recommended_drafter(&model, bytes) else {
                println!(
                    "no catalog drafter for {} ({} tokens); the engine still drafts from repeated text and multi-token heads",
                    model.architecture_name,
                    model.tokenizer.vocab_size()
                );
                return Ok(());
            };
            if !download {
                println!("{}\t{}\n(run again with --download to fetch it)", drafter.file, drafter.url());
                return Ok(());
            }
            let target = install(workspace, &drafter.url(), Some(drafter.file), None).await?;
            let helper = crate::engine::model::LoadedModel::open(&target)?;
            crate::engine::draft::same_vocabulary(&model, &helper)?;
            println!("{}", target.display());
        }
        ModelCommand::Folder { add, remove, auto_detect } => {
            if let Some(p) = add {
                for x in folders::add(workspace, &p)? {
                    println!("+ {}\t{}\t{}", x.id, x.format, fmt_bytes(x.bytes));
                }
            }
            if let Some(p) = remove {
                folders::remove(workspace, &p)?;
            }
            if let Some(on) = auto_detect {
                folders::set_auto_detect(workspace, on)?;
            }
            for f in folders::states(workspace) {
                println!("{}\t{}\t{} models", f.path.display(), f.source, f.models);
            }
        }
        ModelCommand::Mirror { add, remove } => {
            let mut m = load_mirrors(workspace)?;
            if let Some(v) = add {
                let parsed = Url::parse(v.trim()).context("invalid mirror URL")?;
                let open = network::Policy { mode: network::Mode::Allow, ..Default::default() };
                network::check_url(&open, &parsed, Destination::Public)?;
                let value = parsed.to_string();
                if !m.urls.contains(&value) {
                    m.urls.push(value);
                }
            }
            if let Some(v) = remove {
                m.urls.retain(|x| x.trim_end_matches('/') != v.trim().trim_end_matches('/'));
            }
            save_mirrors(workspace, &m)?;
            for x in m.urls {
                println!("{x}");
            }
        }
    }
    Ok(())
}

fn models_dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("models")
}

/// Every model Cascade can open: its own downloads plus models already on disk elsewhere (see ``folders``).
pub fn local(workspace: &Path) -> Vec<ModelInfo> {
    folders::all(workspace, discover(&models_dir(workspace)).unwrap_or_default())
}

pub fn discover(root: &Path) -> Result<Vec<ModelInfo>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    scan_model_dir(root, &mut out)?;
    for entry in fs::read_dir(root)? {
        let entry = match entry {
            Ok(x) => x,
            Err(_) => continue,
        };
        let path = entry.path();
        if path.is_dir() {
            let _ = scan_model_dir(&path, &mut out);
        }
    }
    out.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn scan_model_dir(root: &Path, out: &mut Vec<ModelInfo>) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = match entry {
            Ok(x) => x,
            Err(_) => continue,
        };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|x| x.to_str()) else { continue };
        if (ext.eq_ignore_ascii_case("gguf") || ext.eq_ignore_ascii_case("safetensors"))
            && !crate::imagegen::catalog::is_picture_file(&path)
            && !crate::audiogen::is_audio_file(&path)
            && let Ok(info) = inspect(&path)
        {
            out.push(info);
        }
    }
    Ok(())
}

pub fn inspect(path: &Path) -> Result<ModelInfo> {
    let manifest = crate::engine::inspect_sync(path)?;
    Ok(ModelInfo {
        id: path.file_stem().and_then(|x| x.to_str()).unwrap_or("model").to_string(),
        path: path.to_path_buf(),
        format: manifest.format,
        bytes: manifest.bytes,
        context: manifest.context,
        parameters: manifest.parameters,
        compatible: manifest.architecture.as_deref().map(|a| {
            inference_engine::engine::recipe::runs_gguf(a) || inference_engine::engine::hf::runs_safetensors(a)
        }),
        architecture: manifest.architecture,
    })
}

pub fn recommend(workspace: &Path) -> Result<Vec<ModelInfo>> {
    let mut all = local(workspace);
    let hw = crate::hardware::detect();
    let vram = hw.gpu.as_ref().map(|x| x.vram_free_bytes).unwrap_or(0);
    let gpu_budget = (vram as f64 * 0.90) as u64;
    let ram_budget = (hw.ram_available_bytes as f64 * 0.88) as u64;
    all.sort_by_key(|m| {
        let fit_rank = if gpu_budget > 0 && m.bytes <= gpu_budget {
            0
        } else if m.bytes <= ram_budget {
            1
        } else {
            2
        };
        (fit_rank, m.bytes)
    });
    Ok(all)
}

pub mod adapter;
pub mod capability;
pub mod folders;
pub mod hub;
pub mod router;

pub fn sanitize_model_filename(raw: &str) -> Result<String> {
    let name = raw.trim();
    let invalid = name.is_empty()
        || name.len() > 200
        || name.starts_with('.')
        || name.ends_with('.')
        || name.ends_with(' ')
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    if invalid {
        bail!("invalid model filename: {name}");
    }
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        bail!("reserved model filename: {name}");
    }
    Ok(name.to_string())
}

fn normalize_sha256(value: &str) -> Result<String> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("sha256 must be 64 hexadecimal characters");
    }
    Ok(value.to_ascii_lowercase())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provenance {
    pub requested_url: String,
    pub served_by: String,
    pub sha256: String,
    pub integrity: String,
    pub format: String,
    pub architecture: Option<String>,
    pub tensors: usize,
    pub bytes: u64,
    pub installed_at: chrono::DateTime<chrono::Utc>,
}

pub fn trusted_model_host(url: &Url) -> bool {
    url.host_str().is_some_and(|host| TRUSTED_MODEL_HOSTS.iter().any(|trusted| network::matches_domain(host, trusted)))
}

pub fn model_extension(name: &str) -> Result<&'static str> {
    let extension = Path::new(name).extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
    MODEL_EXTENSIONS
        .iter()
        .copied()
        .find(|known| *known == extension)
        .with_context(|| format!("{name} is not a .gguf or .safetensors model; other file types are never installed"))
}

pub fn provenance_path(model: &Path) -> PathBuf {
    let mut name = model.file_name().map(|x| x.to_os_string()).unwrap_or_default();
    name.push(".provenance.json");
    model.with_file_name(name)
}

pub fn validate_model_file(path: &Path, extension: &str) -> Result<crate::engine::EngineManifest> {
    if extension == "gguf" {
        let (_mapped, parsed) =
            crate::engine::gguf::Gguf::open(path).context("downloaded file is not a valid GGUF model")?;
        ensure!(!parsed.tensors.is_empty(), "downloaded GGUF model declares no tensors");
        ensure!(
            parsed.architecture().is_some_and(|x| !x.trim().is_empty()),
            "downloaded GGUF model declares no architecture"
        );
    }
    ensure!(MODEL_EXTENSIONS.contains(&extension), "unsupported model format {extension}");
    let manifest = crate::engine::inspect_sync_as(path, extension).context("downloaded file is not a valid model")?;
    ensure!(manifest.tensors > 0, "downloaded model declares no tensors");
    Ok(manifest)
}

pub type Progress = std::sync::Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Watch {
    pub progress: Option<Progress>,
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Watch {
    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    }
}

pub async fn install(workspace: &Path, url: &str, filename: Option<&str>, expected: Option<&str>) -> Result<PathBuf> {
    install_watched(workspace, url, filename, expected, &Watch::default()).await
}

pub async fn install_watched(
    workspace: &Path,
    url: &str,
    filename: Option<&str>,
    expected: Option<&str>,
    watch: &Watch,
) -> Result<PathBuf> {
    network::firewall::within(
        network::firewall::Part::Models,
        install_tagged(workspace, url, filename, expected, watch),
    )
    .await
}

async fn install_tagged(
    workspace: &Path,
    url: &str,
    filename: Option<&str>,
    expected: Option<&str>,
    watch: &Watch,
) -> Result<PathBuf> {
    let policy = network::load(workspace)?;
    hub::token(workspace);
    let first = Url::parse(url.trim()).context("invalid model URL")?;
    network::check_url(&policy, &first, Destination::Public)?;
    let expected = expected.map(str::trim).filter(|x| !x.is_empty()).map(normalize_sha256).transpose()?;
    let url_name = first.path_segments().and_then(|mut x| x.next_back()).filter(|x| !x.is_empty());
    let target_name =
        sanitize_model_filename(filename.or(url_name).context("model filename could not be derived from the URL")?)?;
    let extension = model_extension(&target_name)?;
    if expected.is_none() && !trusted_model_host(&first) {
        bail!(
            "{} is not a trusted model source; pass --sha256 with the published digest to install from it",
            first.host_str().unwrap_or("this host")
        );
    }
    let target_dir = models_dir(workspace);
    async_fs::create_dir_all(&target_dir).await?;
    let target = target_dir.join(&target_name);
    if async_fs::try_exists(&target).await? {
        bail!("model already exists: {target_name}");
    }
    let partial = target_dir.join(format!("{target_name}.partial"));
    let meta_path = target_dir.join(format!("{target_name}.partial.json"));
    let mut candidates = vec![first.clone()];
    if let (Some(name), Some(_)) = (url_name, expected.as_ref()) {
        for base in load_mirrors(workspace)?.urls {
            let base = if base.ends_with('/') { base } else { format!("{base}/") };
            if let Ok(candidate) = Url::parse(&base).and_then(|b| b.join(name))
                && !candidates.contains(&candidate)
            {
                candidates.push(candidate);
            }
        }
    }
    let mut last = None;
    for candidate in candidates {
        if let Err(error) = network::check_url(&policy, &candidate, Destination::Public) {
            last = Some(error);
            continue;
        }
        let trusted = trusted_model_host(&candidate);
        match download(&candidate, &policy, &partial, &meta_path, expected.as_deref(), trusted, watch).await {
            Ok(outcome) => {
                let checked = partial.clone();
                let validation = tokio::task::spawn_blocking(move || validate_model_file(&checked, extension)).await?;
                let manifest = match validation {
                    Ok(manifest) => manifest,
                    Err(error) => {
                        discard(&partial, &meta_path).await;
                        return Err(error.context("the download was discarded"));
                    }
                };
                let provenance = Provenance {
                    requested_url: first.to_string(),
                    served_by: candidate.to_string(),
                    sha256: outcome.sha256,
                    integrity: outcome.integrity.to_string(),
                    format: extension.to_string(),
                    architecture: manifest.architecture,
                    tensors: manifest.tensors,
                    bytes: manifest.bytes,
                    installed_at: chrono::Utc::now(),
                };
                crate::config::write_atomic(&provenance_path(&target), &serde_json::to_vec_pretty(&provenance)?)?;
                async_fs::rename(&partial, &target).await?;
                let _ = async_fs::remove_file(&meta_path).await;
                return Ok(target);
            }
            Err(DownloadError::Retry(error)) => last = Some(error),
            Err(DownloadError::Fatal(error)) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| anyhow!("download failed")))
}

pub async fn fetch(workspace: &Path, url: &Url, target: &Path, watch: &Watch) -> Result<String> {
    network::firewall::within(network::firewall::Part::Models, fetch_tagged(workspace, url, target, watch)).await
}

async fn fetch_tagged(workspace: &Path, url: &Url, target: &Path, watch: &Watch) -> Result<String> {
    let policy = network::load(workspace)?;
    network::check_url(&policy, url, Destination::Public)?;
    ensure!(trusted_model_host(url), "{} is not a trusted model source", url.host_str().unwrap_or("this host"));
    let parent = target.parent().context("the target has no folder")?;
    async_fs::create_dir_all(parent).await?;
    let name = target.file_name().context("the target has no file name")?.to_string_lossy().into_owned();
    let partial = parent.join(format!("{name}.partial"));
    let meta_path = parent.join(format!("{name}.partial.json"));
    let mut last = None;
    for _ in 0..3 {
        match download(url, &policy, &partial, &meta_path, None, true, watch).await {
            Ok(outcome) => {
                async_fs::rename(&partial, target).await?;
                let _ = async_fs::remove_file(&meta_path).await;
                return Ok(outcome.integrity.to_string());
            }
            Err(DownloadError::Retry(error)) => last = Some(error),
            Err(DownloadError::Fatal(error)) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| anyhow!("download failed")))
}

fn linked_digest(response: &netwrd::compat::Response) -> Option<String> {
    let value =
        response.headers().get("x-linked-etag")?.to_str().ok()?.trim().trim_start_matches("W/").trim_matches('"');
    normalize_sha256(value).ok()
}

async fn fetch_following_redirects(
    url: &Url,
    policy: &network::Policy,
    offset: u64,
    validator: Option<&str>,
    trusted: bool,
) -> Result<(netwrd::compat::Response, Option<String>)> {
    let mut current = url.clone();
    let mut published = None;
    for hop in 0..MAX_REDIRECTS {
        let mut request = network::client(Destination::Public)
            .get(current.clone())
            .header(netwrd::compat::header::ACCEPT_ENCODING, "identity");
        if let Some(auth) = hub::bearer(&current) {
            request = request.header(netwrd::compat::header::AUTHORIZATION, auth);
        }
        if let Some(validator) = validator.filter(|_| offset > 0) {
            request = request.header(RANGE, format!("bytes={offset}-")).header(IF_RANGE, validator);
        }
        let response = request.send().await?;
        if hop == 0 && trusted {
            published = linked_digest(&response);
        }
        if !response.status().is_redirection() {
            return Ok((response, published));
        }
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .context("redirect response has no location")?;
        let next = current.join(location).with_context(|| format!("invalid redirect target: {location}"))?;
        network::check_url(policy, &next, Destination::Public)
            .with_context(|| format!("redirect to {next} is outside the network policy"))?;
        current = next;
    }
    bail!("model download exceeded {MAX_REDIRECTS} redirects")
}

enum DownloadError {
    Retry(anyhow::Error),
    Fatal(anyhow::Error),
}

#[derive(Debug, Serialize, Deserialize)]
struct PartialMeta {
    url: String,
    validator: String,
}

async fn read_partial_meta(path: &Path) -> Option<PartialMeta> {
    serde_json::from_slice(&async_fs::read(path).await.ok()?).ok()
}

async fn discard(partial: &Path, meta: &Path) {
    let _ = async_fs::remove_file(partial).await;
    let _ = async_fs::remove_file(meta).await;
}

fn resume_validator(response: &netwrd::compat::Response) -> Option<String> {
    let header =
        |name| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty());
    header(ETAG).filter(|v| !v.starts_with("W/")).or_else(|| header(LAST_MODIFIED)).map(str::to_string)
}

fn content_range_start(response: &netwrd::compat::Response) -> Option<u64> {
    response.headers().get(CONTENT_RANGE)?.to_str().ok()?.strip_prefix("bytes ")?.split_once('-')?.0.trim().parse().ok()
}

struct DownloadOutcome {
    sha256: String,
    integrity: &'static str,
}

async fn download(
    url: &Url,
    policy: &network::Policy,
    partial: &Path,
    meta_path: &Path,
    expected: Option<&str>,
    trusted: bool,
    watch: &Watch,
) -> std::result::Result<DownloadOutcome, DownloadError> {
    use DownloadError::{Fatal, Retry};
    let meta = read_partial_meta(meta_path).await;
    let mut offset = async_fs::metadata(partial).await.map(|m| m.len()).unwrap_or(0);
    let resume = offset > 0 && meta.as_ref().is_some_and(|m| m.url == url.as_str());
    if offset > 0 && !resume {
        discard(partial, meta_path).await;
        offset = 0;
    }
    let validator = meta.as_ref().filter(|_| resume).map(|m| m.validator.clone());
    let (response, published) =
        fetch_following_redirects(url, policy, if resume { offset } else { 0 }, validator.as_deref(), trusted)
            .await
            .map_err(Retry)?;
    let status = response.status();
    let append = match status {
        StatusCode::PARTIAL_CONTENT if resume && content_range_start(&response) == Some(offset) => true,
        StatusCode::PARTIAL_CONTENT => {
            discard(partial, meta_path).await;
            return Err(Retry(anyhow!("server returned an unusable partial response")));
        }
        StatusCode::OK => false,
        StatusCode::RANGE_NOT_SATISFIABLE => {
            discard(partial, meta_path).await;
            return Err(Retry(anyhow!("server rejected the resume range; retry to restart the download")));
        }
        _ => {
            return Err(Retry(
                network::ensure_success(response)
                    .await
                    .err()
                    .unwrap_or_else(|| anyhow!("download failed with status {status}")),
            ));
        }
    };
    let total = response.content_length().map(|len| if append { len.saturating_add(offset) } else { len });
    if total.is_some_and(|t| t > MAX_MODEL_BYTES) {
        return Err(Retry(anyhow!("model exceeds the 1 TiB safety limit")));
    }
    if !append {
        match resume_validator(&response) {
            Some(validator) => {
                let bytes = serde_json::to_vec(&PartialMeta { url: url.to_string(), validator })
                    .map_err(|e| Fatal(e.into()))?;
                async_fs::write(meta_path, bytes).await.map_err(|e| Fatal(e.into()))?;
            }
            None => {
                let _ = async_fs::remove_file(meta_path).await;
            }
        }
    }
    let file = if append {
        async_fs::OpenOptions::new().append(true).open(partial).await
    } else {
        async_fs::File::create(partial).await
    }
    .map_err(|e| Fatal(e.into()))?;
    let mut writer = tokio::io::BufWriter::with_capacity(WRITE_BUFFER_BYTES, file);
    let mut written = if append { offset } else { 0 };
    let mut stream = response.bytes_stream();
    let mut reported = std::time::Instant::now();
    if let Some(progress) = &watch.progress {
        progress(written, total);
    }
    while let Some(chunk) = futures_util::StreamExt::next(&mut stream).await {
        if watch.cancelled() {
            writer.flush().await.map_err(|e| Fatal(e.into()))?;
            return Err(Fatal(anyhow!("download cancelled after {written} bytes; start it again to resume")));
        }
        let chunk =
            chunk.map_err(|e| Fatal(anyhow!("download interrupted after {written} bytes; rerun to resume: {e}")))?;
        written = written.saturating_add(chunk.len() as u64);
        if written > MAX_MODEL_BYTES {
            return Err(Fatal(anyhow!("model exceeds the 1 TiB safety limit")));
        }
        writer.write_all(&chunk).await.map_err(|e| Fatal(e.into()))?;
        if let Some(progress) = &watch.progress
            && reported.elapsed() >= std::time::Duration::from_millis(250)
        {
            reported = std::time::Instant::now();
            progress(written, total);
        }
    }
    if let Some(progress) = &watch.progress {
        progress(written, total);
    }
    writer.flush().await.map_err(|e| Fatal(e.into()))?;
    let mut file = writer.into_inner();
    file.sync_all().await.map_err(|e| Fatal(e.into()))?;
    drop(file);
    if total.is_some_and(|t| t != written) {
        return Err(Fatal(anyhow!("download ended early at {written} bytes; rerun to resume")));
    }
    let path = partial.to_path_buf();
    let got = tokio::task::spawn_blocking(move || sha256(&path)).await.map_err(|e| Fatal(e.into()))?.map_err(Fatal)?;
    let (want, integrity) = match (expected, published.as_deref()) {
        (Some(want), _) => (Some(want), "matches the digest supplied with --sha256"),
        (None, Some(want)) => (Some(want), "matches the digest published by the trusted source"),
        (None, None) => (None, "unverified: the trusted source published no digest"),
    };
    if let Some(want) = want
        && got != want
    {
        discard(partial, meta_path).await;
        return Err(Retry(anyhow!("sha256 mismatch: expected {want}, received {got}")));
    }
    Ok(DownloadOutcome { sha256: got, integrity })
}

pub fn sha256(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn mirrors_path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("mirrors.json")
}

fn load_mirrors(workspace: &Path) -> Result<MirrorConfig> {
    let p = mirrors_path(workspace);
    if !p.exists() {
        return Ok(MirrorConfig::default());
    }
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}

fn save_mirrors(workspace: &Path, m: &MirrorConfig) -> Result<()> {
    crate::config::write_atomic(&mirrors_path(workspace), &serde_json::to_vec_pretty(m)?)
}

fn fmt_bytes(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{:.1} GB", n as f64 / (1 << 30) as f64)
    } else if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else {
        format!("{} B", n)
    }
}
