//! The browser's local HTTP proxy. It answers CONNECT and plain HTTP requests on a loopback port, checks every address
//! with the browser's rules (or with the network policy alone for commands the assistant runs), upgrades HTTP to HTTPS
//! and connects with Happy Eyeballs. HTTPS stays end to end: the proxy sees which site is opened, never the contents.

use crate as browser;
use crate::{Decision, Initiator, Options};
use anyhow::{Context, Result, bail, ensure};
use netwrd::Destination;
use se::filters::Resource;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEAD: usize = 16 * 1024;
const MAX_OPEN: usize = 512;
const HEAD_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// Cascade's own browser windows: only connections from Cascade's processes are served.
    Browser,
    /// Commands the assistant runs: the network policy decides, with no ad or tracker blocking.
    Commands,
    /// The standalone proxy: any program on this computer may use it, with the browser's blocking.
    Local,
}

static COMMANDS: tokio::sync::Mutex<Option<(PathBuf, std::net::SocketAddr)>> = tokio::sync::Mutex::const_new(None);

pub async fn commands_proxy(workspace: &Path) -> Result<std::net::SocketAddr> {
    let mut slot = COMMANDS.lock().await;
    if let Some((path, address)) = slot.as_ref()
        && path == workspace
    {
        return Ok(*address);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    tokio::spawn(serve(workspace.to_path_buf(), listener, Gate::Commands));
    *slot = Some((workspace.to_path_buf(), address));
    Ok(address)
}

pub async fn serve(workspace: PathBuf, listener: TcpListener, gate: Gate) {
    let permits = Arc::new(tokio::sync::Semaphore::new(MAX_OPEN));
    loop {
        let Ok((mut stream, peer)) = listener.accept().await else { continue };
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            continue;
        };
        let workspace = workspace.clone();
        let part =
            if gate == Gate::Commands { netwrd::firewall::Part::Commands } else { netwrd::firewall::Part::Browser };
        tokio::spawn(netwrd::firewall::within(part, async move {
            let _permit = permit;
            let Ok(local) = stream.local_addr() else { return };
            // Who opened the connection is checked while the request arrives, and settled before anything leaves.
            let owner =
                tokio::task::spawn_blocking(move || gate == Gate::Local || netwrd::owner::from_this_app(peer, local));
            if let Err(error) = handle(&workspace, &mut stream, gate, owner).await {
                let body = format!("Blocked by Cascade: {error:#}");
                let _ = stream.write_all(format!("HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        }));
    }
}

async fn read_head(stream: &mut TcpStream) -> Result<(String, Vec<u8>)> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    loop {
        let read = tokio::time::timeout(HEAD_TIMEOUT, stream.read(&mut chunk))
            .await
            .context("the request head took too long")??;
        ensure!(read > 0, "the connection closed early");
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
            return Ok((head, buffer[end + 4..].to_vec()));
        }
        ensure!(buffer.len() <= MAX_HEAD, "the request head is too large");
    }
}

fn split_authority(authority: &str) -> Result<(String, u16)> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').context("bad IPv6 address")?;
        (host, tail.strip_prefix(':').map(|p| p.parse::<u16>()).transpose().context("bad port")?.unwrap_or(443))
    } else {
        match authority.split_once(':') {
            Some((host, port)) if !port.contains(':') => (host, port.parse::<u16>().context("bad port")?),
            _ => (authority, 443),
        }
    };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    ensure!(!host.is_empty(), "the request has no host");
    Ok((host, port))
}

async fn allowed(workspace: &Path, url: String, gate: Gate) -> Result<()> {
    if gate == Gate::Commands {
        let policy = netwrd::load(workspace)?;
        let parsed = url::Url::parse(&url)?;
        return netwrd::check_url(&policy, &parsed, Destination::Public).map(|_| ());
    }
    let workspace = workspace.to_path_buf();
    let decision = tokio::task::spawn_blocking(move || {
        browser::decide(&workspace, &url, None, Resource::Other, Initiator::User, Options::for_workspace(&workspace))
    })
    .await?;
    match decision {
        Decision::Allow | Decision::Upgrade { .. } => Ok(()),
        Decision::Block { reason } => bail!("{reason}"),
    }
}

async fn handle(
    workspace: &Path,
    stream: &mut TcpStream,
    gate: Gate,
    owner: tokio::task::JoinHandle<bool>,
) -> Result<()> {
    let Ok((head, early)) = read_head(stream).await else { return Ok(()) };
    if !owner.await.unwrap_or(false) {
        return Ok(());
    }
    let line = head.lines().next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if !method.eq_ignore_ascii_case("CONNECT") {
        let Ok(url) = url::Url::parse(target) else {
            let _ = stream.shutdown().await;
            return Ok(());
        };
        ensure!(url.scheme() == "http", "unsupported proxy request");
        let mut secure = url.clone();
        let _ = secure.set_scheme("https");
        allowed(workspace, secure.to_string(), gate).await?;
        let response = format!(
            "HTTP/1.1 301 Moved Permanently\r\nLocation: {secure}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(response.as_bytes()).await?;
        return Ok(());
    }
    let (host, port) = split_authority(target)?;
    let shown = if host.contains(':') { format!("[{host}]") } else { host.clone() };
    allowed(workspace, format!("https://{shown}:{port}/"), gate).await?;
    let addresses = netwrd::resolve_checked(&host, Destination::Public).await?;
    let mut upstream = connect(addresses, port).await.with_context(|| format!("{host} could not be reached"))?;
    let _ = upstream.set_nodelay(true);
    stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
    if !early.is_empty() {
        upstream.write_all(&early).await?;
    }
    let _ = tokio::io::copy_bidirectional(stream, &mut upstream).await;
    Ok(())
}

/// Happy Eyeballs (RFC 8305): addresses alternate between IPv6 and IPv4 and a new attempt starts every 250 ms
/// while earlier ones are still pending, so a dead address or a broken IPv6 route costs a quarter second, not
/// the whole connect timeout.
async fn connect(addresses: Vec<std::net::SocketAddr>, port: u16) -> Result<TcpStream> {
    use futures_util::stream::{FuturesUnordered, StreamExt};
    let (mut six, mut four): (Vec<_>, Vec<_>) = addresses.into_iter().take(8).partition(|a| a.is_ipv6());
    let first_six = !six.is_empty();
    six.reverse();
    four.reverse();
    let mut order = Vec::new();
    while !six.is_empty() || !four.is_empty() {
        let (a, b) = if first_six { (&mut six, &mut four) } else { (&mut four, &mut six) };
        order.extend(a.pop());
        order.extend(b.pop());
    }
    let mut order = order.into_iter().map(|mut a| {
        a.set_port(port);
        a
    });
    let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
    let mut attempts = FuturesUnordered::new();
    let mut last = String::from("no address");
    loop {
        if let Some(address) = order.next() {
            attempts.push(async move { (address, TcpStream::connect(address).await) });
        } else if attempts.is_empty() {
            bail!("{last}");
        }
        let wait = tokio::time::sleep(STAGGER);
        tokio::pin!(wait);
        tokio::select! {
            next = attempts.next(), if !attempts.is_empty() => match next {
                Some((_, Ok(stream))) => return Ok(stream),
                Some((address, Err(error))) => last = format!("{address}: {error}"),
                None => {}
            },
            _ = &mut wait => {}
            _ = tokio::time::sleep_until(deadline) => bail!("timed out ({last})"),
        }
    }
}

const STAGGER: Duration = Duration::from_millis(250);

#[cfg(test)]
mod tests {
    use super::split_authority;

    #[test]
    fn authorities_split_into_host_and_port() {
        assert_eq!(split_authority("example.org:443").unwrap(), ("example.org".into(), 443));
        assert_eq!(split_authority("[2001:db8::1]:8443").unwrap(), ("2001:db8::1".into(), 8443));
        assert_eq!(split_authority("Example.org").unwrap(), ("example.org".into(), 443));
        assert!(split_authority(":443").is_err());
    }
}
