//! A public HTTPS address for the API gateway, so phones and computers elsewhere can use your models: an SSH
//! reverse tunnel to a free relay (pinggy.io on port 443, or localhost.run), opened with netwrd's own SSH
//! client, no helper program. The relay terminates TLS and forwards each request over the SSH connection to the gateway
//! on this computer, which still asks for a key and an approval for every new app.
//!
//! The relay's host key is remembered the first time and must match afterwards.

use anyhow::{Context as _, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Relay {
    pub id: &'static str,
    pub name: &'static str,
    host: &'static str,
    port: u16,
    user: &'static str,
    /// The port asked of the relay (0 lets it pick; localhost.run serves HTTP on 80 and adds HTTPS).
    remote_port: u32,
    pub note: &'static str,
}

pub const RELAYS: &[Relay] = &[
    Relay {
        id: "pinggy",
        name: "Pinggy",
        host: "a.pinggy.io",
        port: 443,
        user: "cascade",
        remote_port: 0,
        note: "Free tunnels last 60 minutes; works through most firewalls (port 443).",
    },
    Relay {
        id: "localhost.run",
        name: "localhost.run",
        host: "localhost.run",
        port: 22,
        user: "nokey",
        remote_port: 80,
        note: "Free; the address changes now and then.",
    },
];

pub fn relay(id: &str) -> Result<&'static Relay> {
    RELAYS.iter().find(|r| r.id == id).with_context(|| format!("unknown tunnel relay {id}"))
}

fn known_hosts(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("tunnel-hosts.json")
}

/// Remembers the relay's host key the first time; afterwards it must match.
fn check_host_key(workspace: &Path, relay: &Relay, key: &netwrd::ssh::PublicKey) -> Result<()> {
    let print = key.fingerprint();
    let file = known_hosts(workspace);
    let mut known: std::collections::BTreeMap<String, String> =
        std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    match known.get(relay.host) {
        Some(saved) if *saved == print => Ok(()),
        Some(saved) => bail!(
            "{}'s host key changed (was {saved}, now {print}); the tunnel was not opened. Remove it from {} if the relay rotated its key",
            relay.host,
            file.display()
        ),
        None => {
            known.insert(relay.host.to_string(), print);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            crate::config::write_atomic(&file, &serde_json::to_vec_pretty(&known)?)?;
            Ok(())
        }
    }
}

/// An open tunnel: its public address, until `close` or the relay ends it.
pub struct Tunnel {
    pub url: String,
    pub relay: &'static Relay,
    client: Arc<netwrd::ssh::Client>,
    reader: tokio::task::JoinHandle<()>,
    acceptor: tokio::task::JoinHandle<()>,
}

impl Tunnel {
    pub fn is_open(&self) -> bool {
        !self.client.is_closed()
    }

    pub async fn close(self) {
        self.reader.abort();
        self.acceptor.abort();
        self.client.disconnect("closed by Cascade").await;
    }
}

/// The first public https address in the relay's greeting.
pub fn find_url(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || c == '"' || c == ',' || c == '\u{1b}')
        .filter_map(|word| word.find("https://").map(|at| &word[at..]))
        .map(|url| url.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '/' || c == '-' || c == '.')))
        .find(|url| {
            // The relay's own pages (dashboards, docs) are not the tunnel.
            let host = url["https://".len()..].split('/').next().unwrap_or("");
            host.contains('.') && !host.ends_with("pinggy.io") && !host.ends_with("localhost.run")
        })
        .map(str::to_string)
}

/// Opens a tunnel from `relay` to the gateway on `local_port`.
pub async fn open(workspace: &Path, relay: &'static Relay, local_port: u16) -> Result<Tunnel> {
    let destination = format!("https://{}:{}/", relay.host, relay.port);
    crate::network::check_url(
        &crate::network::load(workspace).unwrap_or_default(),
        &url::Url::parse(&destination)?,
        crate::network::Destination::Public,
    )
    .with_context(|| format!("your network rules do not allow {}", relay.host))?;
    let addresses = crate::network::resolve_checked(relay.host, crate::network::Destination::Public).await?;
    let address =
        addresses.first().map(|a| std::net::SocketAddr::new(a.ip(), relay.port)).context("the relay has no address")?;
    let stream = tokio::time::timeout(Duration::from_secs(20), tokio::net::TcpStream::connect(address))
        .await
        .context("the relay did not answer")??;
    let options = netwrd::ssh::Options { keepalive: Some(Duration::from_secs(25)), keepalive_max: 4 };
    let check_workspace = workspace.to_path_buf();
    let client = tokio::time::timeout(
        Duration::from_secs(20),
        netwrd::ssh::connect(stream, options, move |key| check_host_key(&check_workspace, relay, key)),
    )
    .await
    .context("the relay did not answer")??;
    let mut ok = client.auth_none(relay.user).await?;
    if !ok {
        ok = client.auth_password(relay.user, "").await.unwrap_or(false);
    }
    if !ok {
        ok = client
            .auth_keyboard_interactive(relay.user, |prompts| vec![String::new(); prompts.len()])
            .await
            .unwrap_or(false);
    }
    if !ok {
        bail!("{} did not accept an anonymous tunnel", relay.name);
    }
    let client = Arc::new(client);
    let mut channel = client.open_session().await?;
    if client.tcpip_forward("localhost", relay.remote_port).await.is_err() {
        client
            .tcpip_forward("", relay.remote_port)
            .await
            .with_context(|| format!("{} refused the forward", relay.name))?;
    }
    // Some relays never answer the shell request; their greeting comes either way.
    let _ = tokio::time::timeout(Duration::from_secs(10), channel.shell()).await;
    let mut greeting = String::new();
    let url = tokio::time::timeout(Duration::from_secs(25), async {
        while let Some(message) = channel.wait().await {
            if let netwrd::ssh::ChannelMsg::Data(data) | netwrd::ssh::ChannelMsg::ExtendedData { data, .. } = message {
                greeting.push_str(&String::from_utf8_lossy(&data));
                if let Some(url) = find_url(&greeting) {
                    return Some(url);
                }
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .with_context(|| format!("{} did not say which address it gave", relay.name))?;
    // Keep reading the session so the relay's messages never fill the window.
    let reader = tokio::spawn(async move { while channel.wait().await.is_some() {} });
    // Each request the relay forwards becomes a channel, joined to the gateway on this computer.
    let accepting = client.clone();
    let acceptor = tokio::spawn(async move {
        while let Some(channel) = accepting.accept_forwarded().await {
            tokio::spawn(async move {
                let Ok(mut local) = tokio::net::TcpStream::connect(("127.0.0.1", local_port)).await else { return };
                let mut remote = channel.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut remote, &mut local).await;
            });
        }
    });
    Ok(Tunnel { url, relay, client, reader, acceptor })
}

#[cfg(test)]
mod tests {
    use super::find_url;

    #[test]
    fn finds_the_public_address_in_relay_greetings() {
        let pinggy = "You are not authenticated.\r\nYour tunnel will expire in 60 minutes. Upgrade to Pinggy Pro to get unrestricted tunnels. https://dashboard.pinggy.io\r\n\r\nhttp://rnxyz-1-2-3-4.a.free.pinggy.link\r\nhttps://rnxyz-1-2-3-4.a.free.pinggy.link\r\n";
        assert_eq!(find_url(pinggy).as_deref(), Some("https://rnxyz-1-2-3-4.a.free.pinggy.link"));
        let lhr =
            "\r\n===============\r\nfa1b2c3d4.lhr.life tunneled with tls termination, https://fa1b2c3d4.lhr.life\r\n";
        assert_eq!(find_url(lhr).as_deref(), Some("https://fa1b2c3d4.lhr.life"));
        assert_eq!(find_url("Welcome! https://admin.localhost.run/ to get a stable name"), None);
    }
}
