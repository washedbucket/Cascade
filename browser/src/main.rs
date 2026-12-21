//! The standalone Cascade browser proxy: the blocking and safety checks of Cascade's browser, for any browser on this
//! computer. Point the browser's HTTP and HTTPS proxy at the address it prints. It upgrades plain HTTP to HTTPS,
//! refuses private and reserved addresses, and blocks ads, trackers and dangerous sites with the same filter lists
//! SE uses. Only programs on this computer can connect.

use anyhow::{Context, Result, ensure};
use cascade_browser::proxy::{Gate, serve};
use clap::Parser;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
use tokio::net::TcpListener;

#[derive(Parser, Debug)]
#[command(
    name = "cascade-browser-proxy",
    version,
    about = "A local filtering proxy with Cascade's ad, tracker and malware blocking"
)]
struct Args {
    /// The loopback address and port to listen on.
    #[doc = " The loopback address and port to listen on."]
    #[arg(long, env = "CASCADE_PROXY_LISTEN", default_value = "127.0.0.1:8118")]
    listen: SocketAddr,
    /// The folder for the filter lists and settings.
    #[doc = " The folder for the filter lists and settings."]
    #[arg(long, env = "CASCADE_PROXY_DATA", default_value = "cascade-proxy-data")]
    data: PathBuf,
    /// Hours between filter-list updates; 0 keeps the lists as they are.
    #[doc = " Hours between filter-list updates; 0 keeps the lists as they are."]
    #[arg(long, env = "CASCADE_PROXY_UPDATE_HOURS", default_value_t = 24)]
    update_hours: u64,
    /// Serve the checks to an agent as a Model Context Protocol server on standard input and output, instead of the proxy.
    #[doc = " Serve the checks to an agent as a Model Context Protocol server on standard input and output, instead of the proxy."]
    #[arg(long)]
    mcp: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    ensure!(args.listen.ip().is_loopback(), "the proxy only listens on a loopback address such as 127.0.0.1");
    std::fs::create_dir_all(&args.data).with_context(|| format!("cannot create {}", args.data.display()))?;
    let data = args.data.canonicalize()?;
    if args.mcp {
        return mcp(&data);
    }
    if args.update_hours > 0 {
        let lists = data.clone();
        let every = Duration::from_secs(args.update_hours * 3600);
        tokio::spawn(async move {
            loop {
                match se::server::update_lists(&lists).await {
                    Ok(updates) => eprintln!("cascade-browser-proxy: {} filter lists updated", updates.len()),
                    Err(error) => eprintln!("cascade-browser-proxy: filter list update failed: {error:#}"),
                }
                tokio::time::sleep(every).await;
            }
        });
    } else {
        se::lists::warm(&data);
    }
    let listener = TcpListener::bind(args.listen).await.with_context(|| format!("cannot listen on {}", args.listen))?;
    eprintln!("cascade-browser-proxy: set your browser's HTTP and HTTPS proxy to {}", args.listen);
    serve(data, listener, Gate::Local).await;
    Ok(())
}

/// The `check_url` tool: what the browser would do with an address, without opening it.
fn mcp(data: &std::path::Path) -> Result<()> {
    use cascade_browser::{Initiator, Options, decide};
    use extras::mcp::{Tool, serve_stdio, text};
    se::lists::warm(data);
    let tools = [Tool {
        name: "check_url",
        description: "Check a web address against Cascade's browser rules before opening it: allowed, upgraded to HTTPS, or blocked (ads, trackers, dangerous sites, private addresses) with the reason.",
        schema: serde_json::json!({
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "The address to check." },
                "page": { "type": "string", "description": "The page that asks for it, when it is a resource of a page." }
            },
            "required": ["url"]
        }),
    }];
    serve_stdio("cascade-browser", env!("CARGO_PKG_VERSION"), &tools, |_, arguments| {
        let page = arguments.get("page").and_then(|p| p.as_str());
        let kind = if page.is_some() { se::filters::Resource::Other } else { se::filters::Resource::Document };
        let decision =
            decide(data, text(arguments, "url")?, page, kind, Initiator::Assistant, Options::for_workspace(data));
        serde_json::to_string(&decision).map_err(|e| e.to_string())
    })?;
    Ok(())
}
