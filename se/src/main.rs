//! The standalone SE server: a private metasearch engine on one port, without Cascade around it. It is what the
//! Docker image runs. Settings come from flags or `SE_*` environment variables.

use anyhow::{Context, Result};
use clap::Parser;
use netwrd::http::read_request;
use se::server::{Config, MAX_BODY_BYTES, MAX_HEAD_BYTES, Server, update_lists};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

/// How many connections are served at once; the rest wait for a free slot.
const MAX_OPEN: usize = 256;

#[derive(Parser, Debug)]
#[command(name = "se", version, about = "SE: a private metasearch engine")]
struct Args {
    /// The address and port to listen on.
    #[doc = " The address and port to listen on."]
    #[arg(long, env = "SE_LISTEN", default_value = "127.0.0.1:8080")]
    listen: SocketAddr,
    /// The folder for blocklists, the popular-sites ranking and the network policy.
    #[doc = " The folder for blocklists, the popular-sites ranking and the network policy."]
    #[arg(long, env = "SE_DATA", default_value = "se-data")]
    data: PathBuf,
    /// Require this token (as `?key=` once, then a cookie for 30 days) before serving anyone.
    #[doc = " Require this token (as `?key=` once, then a cookie for 30 days) before serving anyone."]
    #[arg(long, env = "SE_TOKEN")]
    token: Option<String>,
    /// Mark cookies Secure; turn on when SE is reached over HTTPS through a proxy.
    #[doc = " Mark cookies Secure; turn on when SE is reached over HTTPS through a proxy."]
    #[arg(long, env = "SE_SECURE_COOKIES")]
    secure_cookies: bool,
    /// Searches one visitor may run per minute.
    #[doc = " Searches one visitor may run per minute."]
    #[arg(long, env = "SE_REQUESTS_PER_MINUTE", default_value_t = 60)]
    requests_per_minute: usize,
    /// Hours between updates of the filter lists and the popularity ranking; 0 keeps them as they are.
    #[doc = " Hours between updates of the filter lists and the popularity ranking; 0 keeps them as they are."]
    #[arg(long, env = "SE_UPDATE_HOURS", default_value_t = 24)]
    update_hours: u64,
    /// Serve search to an agent as a Model Context Protocol server on standard input and output, instead of the site.
    #[doc = " Serve search to an agent as a Model Context Protocol server on standard input and output, instead of the site."]
    #[arg(long)]
    mcp: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if args.mcp {
        return mcp(args.data);
    }
    let config = Config {
        data: args.data.clone(),
        secure_cookies: args.secure_cookies,
        requests_per_minute: args.requests_per_minute.max(1),
        access_token: args.token.filter(|t| !t.is_empty()),
        ..Config::default()
    };
    let server = Server::new(config).context("cannot prepare the data folder")?;
    if args.update_hours > 0 {
        let data = args.data.clone();
        let every = Duration::from_secs(args.update_hours * 3600);
        tokio::spawn(async move {
            loop {
                match update_lists(&data).await {
                    Ok(updates) => {
                        eprintln!("se: {} of {} lists updated", updates.iter().filter(|u| u.ok).count(), updates.len())
                    }
                    Err(error) => eprintln!("se: blocklist update failed: {error:#}"),
                }
                tokio::time::sleep(every).await;
            }
        });
    } else {
        se::lists::warm(&args.data);
    }
    let listener = TcpListener::bind(args.listen).await.with_context(|| format!("cannot listen on {}", args.listen))?;
    eprintln!("se: listening on http://{}", args.listen);
    serve(listener, server).await
}

/// The `search` tool: the same filtered, merged results as the site, as text for a model.
fn mcp(data: PathBuf) -> Result<()> {
    use extras::mcp::{Tool, serve_stdio, text};
    std::fs::create_dir_all(&data).with_context(|| format!("cannot create {}", data.display()))?;
    se::lists::warm(&data);
    let tools = [Tool {
        name: "search",
        description: "Search the web privately through SE. Returns titles, addresses and snippets with ads, trackers and blocked sites removed.",
        schema: serde_json::json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "What to search for." },
                "category": { "type": "string", "enum": ["all", "images", "news", "videos", "shopping", "maps"], "description": "The kind of result; all when left out." }
            },
            "required": ["query"]
        }),
    }];
    let runtime = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| {
        serve_stdio("se", env!("CARGO_PKG_VERSION"), &tools, |_, arguments| {
            let category = se::Category::parse(arguments.get("category").and_then(|c| c.as_str()).unwrap_or(""))
                .map_err(|e| e.to_string())?;
            let query =
                se::Query { text: text(arguments, "query")?.to_string(), category, from_agent: true, fresh: false };
            let results = runtime.block_on(se::search(&data, &query)).map_err(|e| format!("{e:#}"))?;
            let mut out = String::with_capacity(results.items.len() * 256);
            for (index, item) in results.items.iter().enumerate() {
                out.push_str(&format!("{}. {}\n{}\n{}\n\n", index + 1, item.title, item.url, item.snippet));
            }
            Ok(if out.is_empty() { "No results.".to_string() } else { out })
        })
    })?;
    Ok(())
}

async fn serve(listener: TcpListener, server: Arc<Server>) -> Result<()> {
    let permits = Arc::new(Semaphore::new(MAX_OPEN));
    loop {
        let (mut stream, peer) = listener.accept().await?;
        let permit = permits.clone().acquire_owned().await?;
        let server = server.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let request = match tokio::time::timeout(
                Duration::from_secs(20),
                read_request(&mut stream, MAX_HEAD_BYTES, MAX_BODY_BYTES),
            )
            .await
            {
                Ok(Ok(request)) => request,
                _ => {
                    let _ = stream.write_all(&netwrd::http::Response::text(400, "bad request").encode(false)).await;
                    return;
                }
            };
            let head_only = request.method == "HEAD";
            let response = match tokio::time::timeout(Duration::from_secs(45), server.handle(request, peer.ip())).await
            {
                Ok(response) => response,
                Err(_) => netwrd::http::Response::text(504, "the search took too long"),
            };
            let _ = tokio::time::timeout(Duration::from_secs(30), stream.write_all(&response.encode(head_only))).await;
            let _ = stream.shutdown().await;
        });
    }
}
