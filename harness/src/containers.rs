//! Sandboxes on MiniS for Cascade: images pulled from Docker and OCI registries (through the network policy and the
//! firewall, every layer checked against its digest), Kubernetes manifests applied as stacks kept running, one-off
//! containers for the assistant, and the state the sandbox view draws. MiniS runs on Linux; on Windows it runs
//! inside WSL (`wsl.exe -e minis`), and pulled layers are handed to it through `/mnt/<drive>`.

use crate::network::{self, Destination};
use anyhow::{Context, Result, bail, ensure};
use extras::sha2::{Digest, Sha256};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const MAX_MANIFEST: usize = 4 << 20;
const MAX_LAYER: u64 = 8 << 30;
const ACCEPT: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";

/// An image reference split into its registry, repository and tag or digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub registry: String,
    pub repository: String,
    pub tag: String,
}

/// `alpine`, `nginx:1.27`, `ghcr.io/org/app:v1`, `repo@sha256:..`; Docker Hub and `library/` are the defaults.
pub fn parse_reference(text: &str) -> Result<Reference> {
    let text = text.trim();
    ensure!(
        !text.is_empty() && text.len() <= 512 && !text.contains(char::is_whitespace),
        "{text:?} is not an image reference"
    );
    let (name, tag) = if let Some((n, d)) = text.split_once('@') {
        (n, d.to_string())
    } else {
        match text.rsplit_once(':') {
            Some((n, t)) if !t.contains('/') => (n, t.to_string()),
            _ => (text, "latest".to_string()),
        }
    };
    let (registry, repository) = match name.split_once('/') {
        Some((first, rest)) if first.contains(['.', ':']) || first == "localhost" => {
            (first.to_string(), rest.to_string())
        }
        _ => (
            "registry-1.docker.io".to_string(),
            if name.contains('/') { name.to_string() } else { format!("library/{name}") },
        ),
    };
    let registry = if registry == "docker.io" { "registry-1.docker.io".to_string() } else { registry };
    ensure!(
        repository
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-' | b'/')),
        "{repository} is not a repository name"
    );
    ensure!(
        tag.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':')),
        "{tag} is not a tag or digest"
    );
    Ok(Reference { registry, repository, tag })
}

fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "arm" => "arm",
        _ => "amd64",
    }
}

struct Registry<'a> {
    workspace: &'a Path,
    reference: &'a Reference,
    token: Option<String>,
}

impl Registry<'_> {
    fn url(&self, path: &str) -> String {
        format!("https://{}/v2/{}/{path}", self.reference.registry, self.reference.repository)
    }

    async fn get(&mut self, url: &str, accept: &str) -> Result<netwrd::compat::Response> {
        let policy = network::load(self.workspace)?;
        let mut target = url.to_string();
        // Up to a few redirects: blob downloads move to a storage host, which must not get the registry's token.
        for hop in 0..4 {
            let parsed = netwrd::compat::Url::parse(&target)?;
            network::check_url(&policy, &parsed, Destination::Public)?;
            let mut request = network::client(Destination::Public)
                .get(target.as_str())
                .header("accept", accept)
                .timeout(Duration::from_secs(600));
            if hop == 0
                && let Some(token) = &self.token
            {
                request = request.bearer_auth(token);
            }
            let response = request.send().await?;
            let status = response.status().as_u16();
            if status == 401 && hop == 0 && self.token.is_none() {
                let challenge =
                    response.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                self.token = Some(self.authenticate(&challenge).await?);
                return Box::pin(self.get(url, accept)).await;
            }
            if (300..400).contains(&status) {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .context("a redirect without a location")?;
                target = parsed.join(location)?.to_string();
                continue;
            }
            return network::ensure_success(response).await;
        }
        bail!("too many redirects for {url}")
    }

    /// The anonymous token a `Bearer realm=..,service=..,scope=..` challenge asks for.
    async fn authenticate(&self, challenge: &str) -> Result<String> {
        let field = |key: &str| {
            challenge.split(',').find_map(|p| {
                p.trim()
                    .trim_start_matches("Bearer ")
                    .trim()
                    .strip_prefix(&format!("{key}="))
                    .map(|v| v.trim_matches('"').to_string())
            })
        };
        let realm = field("realm").context("the registry asks for a login Cascade cannot give (no Bearer realm)")?;
        let mut url = netwrd::compat::Url::parse(&realm)?;
        {
            let mut q = url.query_pairs_mut();
            if let Some(service) = field("service") {
                q.append_pair("service", &service);
            }
            q.append_pair(
                "scope",
                &field("scope").unwrap_or_else(|| format!("repository:{}:pull", self.reference.repository)),
            );
        }
        network::check_url(&network::load(self.workspace)?, &url, Destination::Public)?;
        let response =
            network::ensure_success(network::client(Destination::Public).get(url.as_str()).send().await?).await?;
        let body: Value = serde_json::from_slice(&response.bytes().await?).context("the token answer is not JSON")?;
        body.get("token")
            .or_else(|| body.get("access_token"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .context("the registry gave no token")
    }

    async fn manifest(&mut self, tag: &str) -> Result<Value> {
        let response = self.get(&self.url(&format!("manifests/{tag}")), ACCEPT).await?;
        let bytes = response.bytes().await?;
        ensure!(bytes.len() <= MAX_MANIFEST, "the manifest is too large");
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Downloads one blob to `target`, checking its sha256 digest on the way.
    async fn blob(&mut self, digest: &str, target: &Path) -> Result<u64> {
        let expected = digest.strip_prefix("sha256:").context("only sha256 layer digests are supported")?;
        let mut response = self.get(&self.url(&format!("blobs/{digest}")), "*/*").await?;
        let mut file = tokio::fs::File::create(target).await?;
        let (mut hash, mut written) = (Sha256::new(), 0u64);
        while let Some(chunk) = response.chunk().await? {
            written += chunk.len() as u64;
            ensure!(written <= MAX_LAYER, "a layer is larger than {} GB", MAX_LAYER >> 30);
            hash.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        ensure!(got == expected, "layer {digest} did not match its digest");
        Ok(written)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Pulled {
    pub name: String,
    pub reference: String,
    pub layers: usize,
    pub bytes: u64,
}

/// Pulls `reference` into the MiniS store under [`minis::image::store_name`].
pub async fn pull(workspace: &Path, reference: &str) -> Result<Pulled> {
    let parsed = parse_reference(reference)?;
    let mut registry = Registry { workspace, reference: &parsed, token: None };
    let mut manifest = registry.manifest(&parsed.tag).await?;
    if let Some(list) = manifest.get("manifests").and_then(Value::as_array) {
        let pick = list
            .iter()
            .find(|m| {
                m.pointer("/platform/os").and_then(Value::as_str) == Some("linux")
                    && m.pointer("/platform/architecture").and_then(Value::as_str) == Some(arch())
            })
            .with_context(|| format!("{reference} has no linux/{} image", arch()))?;
        let digest = pick.get("digest").and_then(Value::as_str).context("the image index has no digest")?.to_string();
        manifest = registry.manifest(&digest).await?;
    }
    let layers: Vec<String> = manifest
        .get("layers")
        .and_then(Value::as_array)
        .context("the manifest lists no layers")?
        .iter()
        .filter_map(|l| l.get("digest").and_then(Value::as_str).map(str::to_string))
        .collect();
    ensure!(!layers.is_empty() && layers.len() <= 256, "the image has no layers or too many");
    let dir = workspace.join(".cascade").join("minis").join("layers");
    tokio::fs::create_dir_all(&dir).await?;
    let mut files = Vec::new();
    let mut bytes = 0;
    for digest in &layers {
        let file = dir.join(digest.replace(':', "-"));
        if !file.is_file() {
            let partial = file.with_extension("partial");
            bytes += registry.blob(digest, &partial).await?;
            tokio::fs::rename(&partial, &file).await?;
        }
        files.push(file);
    }
    let name = minis::image::store_name(reference);
    let mut args = vec!["import".to_string(), name.clone()];
    args.extend(files.iter().map(|f| host_path(f)));
    let output = minis(&args, Duration::from_secs(1800)).await?;
    ensure!(output.code == Some(0), "minis import failed: {}", output.stderr.trim());
    Ok(Pulled { name, reference: reference.to_string(), layers: layers.len(), bytes })
}

/// A path as MiniS sees it: as it is on Linux, under `/mnt/<drive>` inside WSL.
fn host_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) && text.len() > 2 && text.as_bytes()[1] == b':' {
        format!("/mnt/{}{}", text[..1].to_ascii_lowercase(), &text[2..])
    } else {
        text
    }
}

/// The `minis` program and the arguments before its own: `minis` itself on Linux, `wsl.exe -e minis` on Windows.
fn program() -> Result<(PathBuf, Vec<String>)> {
    if cfg!(target_os = "linux") {
        let beside =
            std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("minis"))).filter(|p| p.is_file());
        return beside
            .or_else(|| crate::agents::locate("minis"))
            .map(|p| (p, Vec::new()))
            .context("minis is not installed; build it with `cargo install --path minis`");
    }
    if cfg!(windows) {
        let wsl = crate::agents::locate("wsl")
            .context("MiniS needs Linux; on Windows install WSL (`wsl --install`) and minis inside it")?;
        return Ok((wsl, vec!["-e".into(), "minis".into()]));
    }
    bail!("MiniS runs on Linux, and on Windows through WSL")
}

#[derive(Debug, Clone, Serialize)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

async fn minis(args: &[String], limit: Duration) -> Result<Output> {
    let (program, before) = program()?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(&before)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = command.spawn().context("minis could not start")?;
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(out) => {
            let out = out?;
            Ok(Output {
                code: out.status.code(),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                timed_out: false,
            })
        }
        Err(_) => Ok(Output { code: None, stdout: String::new(), stderr: String::new(), timed_out: true }),
    }
}

/// Images, containers that ran, and the stacks this app keeps running, for the sandbox view.
pub async fn overview() -> Value {
    let status = match minis(&["status".into()], Duration::from_secs(20)).await {
        Ok(out) if out.code == Some(0) => serde_json::from_str::<Value>(out.stdout.trim()).unwrap_or(Value::Null),
        Ok(out) => {
            serde_json::json!({ "error": if out.timed_out { "minis did not answer".to_string() } else { out.stderr.trim().to_string() } })
        }
        Err(e) => serde_json::json!({ "error": format!("{e:#}") }),
    };
    let stacks: Vec<Value> = STACKS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).iter_mut().map(|(id, s)| {
        let running = s.child.try_wait().ok().flatten().is_none();
        serde_json::json!({ "id": id, "name": s.name, "running": running, "services": s.stack.services, "skipped": s.skipped, "log": s.log.display().to_string() })
    }).collect();
    serde_json::json!({ "minis": status, "stacks": stacks, "commandSandbox": crate::security::commands_available() })
}

struct Running {
    name: String,
    stack: minis::spec::Stack,
    skipped: Vec<String>,
    child: std::process::Child,
    log: PathBuf,
}

static STACKS: Mutex<Option<HashMap<String, Running>>> = Mutex::new(None);

/// What a manifest becomes, without running it: the stack and the kinds that were skipped.
pub fn convert(manifest: &str) -> Result<Value> {
    if let Ok(stack) = serde_json::from_str::<minis::spec::Stack>(manifest)
        .map_err(|_| ())
        .and_then(|s| if s.services.is_empty() { Err(()) } else { Ok(s) })
    {
        stack.order().map_err(anyhow::Error::msg)?;
        return Ok(serde_json::json!({ "stack": stack, "skipped": [] }));
    }
    let applied = minis::kube::read(manifest).map_err(anyhow::Error::msg)?;
    Ok(serde_json::json!({ "stack": applied.stack, "skipped": applied.skipped }))
}

/// Applies a Kubernetes manifest (or a MiniS stack in JSON) and keeps it running until [`stop`]; returns its id.
pub async fn apply(workspace: &Path, manifest: &str) -> Result<String> {
    ensure!(manifest.len() <= 1 << 20, "the manifest is larger than 1 MiB");
    let (stack, skipped) = if serde_json::from_str::<minis::spec::Stack>(manifest).is_ok_and(|s| !s.services.is_empty())
    {
        (serde_json::from_str::<minis::spec::Stack>(manifest)?, Vec::new())
    } else {
        let applied = minis::kube::read(manifest).map_err(anyhow::Error::msg)?;
        (applied.stack, applied.skipped)
    };
    ensure!(!stack.services.is_empty(), "the manifest describes no workload");
    let id = format!("stack-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S%3f"));
    let dir = workspace.join(".cascade").join("minis").join("stacks");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{id}.json"));
    std::fs::write(&file, serde_json::to_vec_pretty(&stack)?)?;
    let log = dir.join(format!("{id}.log"));
    let (program, before) = program()?;
    let child = std::process::Command::new(program)
        .args(&before)
        .arg("up")
        .arg(host_path(&file))
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&log)?)
        .stderr(std::fs::File::create(&log)?.try_clone()?)
        .spawn()
        .context("minis could not start")?;
    let name = stack.services.first().map(|s| s.name.clone()).unwrap_or_else(|| id.clone());
    STACKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(id.clone(), Running { name, stack, skipped, child, log });
    Ok(id)
}

/// Stops a stack started by [`apply`]: its supervisor ends, and the containers end with it.
pub fn stop(id: &str) -> Result<()> {
    let mut map = STACKS.lock().unwrap_or_else(|e| e.into_inner());
    let running = map.get_or_insert_with(HashMap::new).remove(id).context("no such stack")?;
    let mut child = running.child;
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

/// Runs one container to its end for the assistant: pulls the image when it is missing, mounts the workspace at
/// `/work` (read-only unless `writable`), and returns its exit code and output.
pub async fn run_once(
    workspace: &Path,
    image: &str,
    argv: &[String],
    seconds: u64,
    network: bool,
    memory_mb: u64,
    writable: bool,
) -> Result<Output> {
    let name = minis::image::store_name(image);
    let have = match minis(&["status".into()], Duration::from_secs(20)).await {
        Ok(out) => serde_json::from_str::<Value>(out.stdout.trim())
            .ok()
            .and_then(|v| v.get("images").cloned())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .any(|i| i.get("name").and_then(Value::as_str) == Some(name.as_str())),
        Err(e) => return Err(e),
    };
    if !have {
        pull(workspace, image).await?;
    }
    let spec = minis::spec::Container {
        name: format!("assistant-{}", chrono::Utc::now().format("%H%M%S%3f")),
        image: name,
        command: argv.to_vec(),
        workdir: "/work".into(),
        mounts: vec![minis::spec::Mount {
            source: host_path(&std::fs::canonicalize(workspace)?),
            target: "/work".into(),
            read_only: !writable,
        }],
        limits: minis::spec::Limits { memory: memory_mb.clamp(16, 65536) << 20, cpus: 2.0, pids: 512 },
        network: if network { minis::spec::Network::Host } else { minis::spec::Network::None },
        ..Default::default()
    };
    let dir = workspace.join(".cascade").join("minis");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{}.json", spec.name));
    std::fs::write(&file, serde_json::to_vec(&spec)?)?;
    let out = minis(&["run".into(), host_path(&file)], Duration::from_secs(seconds.clamp(1, 1800))).await;
    let _ = std::fs::remove_file(&file);
    out
}
