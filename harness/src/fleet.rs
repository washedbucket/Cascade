//! `cascade fleet`: one engine per GPU behind one OpenAI-compatible address, the data-parallel half of what vLLM
//! does on a multi-GPU server. Each GPU runs its own `cascade serve` (pinned with `CUDA_VISIBLE_DEVICES` /
//! `HIP_VISIBLE_DEVICES`), with its own continuous batching and prefix cache. Requests that start the same way
//! (the same model, system prompt and first messages) go to the same GPU, so its prefix cache is reused; when that
//! GPU is busier than the others by more than a little, the least busy one takes the request instead. A worker
//! that dies is started again.
//! Current limit: data parallelism only; a model larger than one GPU needs tensor or pipeline parallelism in the engine.
//! Current limit: answers are passed on whole, so streamed answers arrive at once; pass chunks through once
//! netwrd's server can stream a response body.

use anyhow::{Context, Result, bail};
use extras::sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How much busier (in requests) the preferred GPU may be than the least busy one before affinity gives way.
const SLACK: usize = 2;

pub struct Worker {
    pub gpu: String,
    pub port: u16,
    load: AtomicUsize,
    child: Mutex<Option<Child>>,
    down_until: Mutex<Option<Instant>>,
}

/// The GPUs to use: `all` (every one the GPU driver lists), or indexes like `0,1,3`.
pub fn gpus(asked: &str) -> Result<Vec<String>> {
    if asked != "all" {
        return Ok(asked.split(',').map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).collect());
    }
    let found = crate::hardware::gpu_indexes();
    if !found.is_empty() {
        return Ok(found.iter().map(|i| i.to_string()).collect());
    }
    bail!("no GPUs found; name them with --gpus 0,1")
}
fn start(gpu: &str, port: u16, workspace: &Path) -> Result<Child> {
    Command::new(std::env::current_exe()?)
        .arg("serve")
        .arg("--port")
        .arg(port.to_string())
        .env("CUDA_VISIBLE_DEVICES", gpu)
        .env("HIP_VISIBLE_DEVICES", gpu)
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .with_context(|| format!("starting the worker for GPU {gpu}"))
}

pub struct Fleet {
    pub workers: Vec<Arc<Worker>>,
    workspace: PathBuf,
    client: netwrd::client::Client,
}

impl Fleet {
    pub fn start(workspace: &Path, gpus: &[String], first_port: u16) -> Result<Fleet> {
        let mut workers = Vec::new();
        for (i, gpu) in gpus.iter().enumerate() {
            let port = first_port + i as u16;
            crate::gateway::check_port(port)?;
            let child = start(gpu, port, workspace)?;
            workers.push(Arc::new(Worker {
                gpu: gpu.clone(),
                port,
                load: AtomicUsize::new(0),
                child: Mutex::new(Some(child)),
                down_until: Mutex::new(None),
            }));
        }
        let policy = netwrd::Policy { mode: netwrd::Mode::Allow, ..Default::default() };
        let options =
            netwrd::client::Options { read_timeout: Duration::from_secs(1800), redirects: 0, ..Default::default() };
        Ok(Fleet {
            workers,
            workspace: workspace.to_path_buf(),
            client: netwrd::client::Client::new(policy, netwrd::Destination::Loopback, options),
        })
    }

    /// Starts again any worker whose process ended.
    pub fn heal(&self) {
        for w in &self.workers {
            let mut child = w.child.lock().unwrap_or_else(|e| e.into_inner());
            let ended = match child.as_mut() {
                Some(c) => c.try_wait().ok().flatten().is_some(),
                None => true,
            };
            if ended {
                eprintln!("cascade fleet: the worker for GPU {} ended; starting it again", w.gpu);
                *child = start(&w.gpu, w.port, &self.workspace).ok();
            }
        }
    }

    /// The worker for a request: the one its beginning hashes to, unless that one is much busier than another.
    fn pick(&self, body: &[u8], skip: Option<usize>) -> usize {
        let now = Instant::now();
        let up: Vec<usize> = (0..self.workers.len())
            .filter(|i| {
                Some(*i) != skip
                    && self.workers[*i].down_until.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t < now)
            })
            .collect();
        let pool = if up.is_empty() { (0..self.workers.len()).collect() } else { up };
        let key = affinity(body);
        let preferred = pool[(key % pool.len() as u64) as usize];
        let least = *pool.iter().min_by_key(|i| self.workers[**i].load.load(Ordering::Relaxed)).unwrap_or(&preferred);
        if self.workers[preferred].load.load(Ordering::Relaxed)
            > self.workers[least].load.load(Ordering::Relaxed) + SLACK
        {
            least
        } else {
            preferred
        }
    }

    /// Passes a request to a worker (and once more to another if the first cannot be reached).
    pub async fn forward(&self, request: netwrd::http::Request) -> netwrd::http::Response {
        let mut skip = None;
        for _ in 0..2 {
            let index = self.pick(&request.body, skip);
            let worker = &self.workers[index];
            worker.load.fetch_add(1, Ordering::Relaxed);
            let result = self.send(worker.port, &request).await;
            worker.load.fetch_sub(1, Ordering::Relaxed);
            match result {
                Ok(response) => return response,
                Err(e) => {
                    eprintln!("cascade fleet: GPU {} did not answer: {e:#}", worker.gpu);
                    *worker.down_until.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(Instant::now() + Duration::from_secs(5));
                    skip = Some(index);
                }
            }
        }
        netwrd::http::Response::text(503, "no GPU worker could take the request")
    }

    async fn send(&self, port: u16, request: &netwrd::http::Request) -> Result<netwrd::http::Response> {
        let url = format!("http://127.0.0.1:{port}{}", request.path);
        let mut builder = self.client.request(&request.method, &url);
        for (name, value) in &request.headers {
            if matches!(
                name.to_ascii_lowercase().as_str(),
                "authorization" | "content-type" | "accept" | "x-api-key" | "anthropic-version" | "openai-beta"
            ) {
                builder = builder.header(name, value);
            }
        }
        if !request.body.is_empty() {
            builder = builder.body(request.body.clone());
        }
        let mut answer = builder.send().await?;
        let kind = answer.headers.get("content-type").unwrap_or("application/json").to_string();
        let mut body = Vec::new();
        while let Some(piece) = answer.body.chunk().await? {
            body.extend_from_slice(&piece);
        }
        let kind: &'static str = match kind.split(';').next().unwrap_or("") {
            "text/event-stream" => "text/event-stream",
            "text/plain" => "text/plain; charset=utf-8",
            _ => "application/json",
        };
        Ok(netwrd::http::Response::new(answer.status, kind, body))
    }
}

/// A number standing for how a request begins: its model and its first 2 KB of messages.
fn affinity(body: &[u8]) -> u64 {
    let value: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let mut key = value["model"].as_str().unwrap_or("").to_string();
    for part in [&value["system"], &value["messages"], &value["input"], &value["prompt"]] {
        key.push_str(&part.to_string());
    }
    let start: String = key.chars().take(2048).collect();
    u64::from_le_bytes(Sha256::digest(start.as_bytes())[..8].try_into().expect("8 bytes"))
}

/// Runs the fleet on `port` until Ctrl-C.
pub async fn run(workspace: &Path, gpus: &[String], port: u16) -> Result<()> {
    crate::gateway::check_port(port)?;
    let fleet = Arc::new(Fleet::start(workspace, gpus, port + 1)?);
    let healer = fleet.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            healer.heal();
        }
    });
    eprintln!(
        "Cascade fleet on http://127.0.0.1:{port}/v1 over {} GPUs ({}). Press Ctrl-C to stop.",
        gpus.len(),
        gpus.join(", ")
    );
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await?;
    let limits =
        netwrd::server::Limits { max_body: 64 << 20, read_timeout: Duration::from_secs(60), ..Default::default() };
    let serving = fleet.clone();
    let result = netwrd::server::serve(
        listener,
        None,
        limits,
        move |request, _peer| {
            let fleet = serving.clone();
            async move { netwrd::server::Reply::from(fleet.forward(request).await) }
        },
        async {
            let _ = tokio::signal::ctrl_c().await;
        },
    )
    .await;
    for w in &fleet.workers {
        if let Some(mut child) = w.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
        }
    }
    result
}
