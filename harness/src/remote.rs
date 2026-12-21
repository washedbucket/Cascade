//! Remote servers: run commands and read or write files on machines the user connects over SSH, like
//! an IDE's remote development, so code automation, the agent and routines can work on a server.
//!
//! Cascade speaks SSH itself (netwrd's own SSH client; no ssh program or SSH library is needed) and never runs a
//! shell on this side. Every server's host key is pinned when it is added (the user confirms the
//! fingerprint), and every connection then checks it strictly against that pin. Connections never
//! forward the SSH agent, X11 or ports, use keys only (a key file, the SSH agent or the default
//! unencrypted keys in ~/.ssh; no password prompts) and stay inside the network policy.
//! Servers the user marks for automation can be used by routines and, in accept-edits mode, by the
//! agent without asking; every other use asks first.

use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PURPOSE: &str = "remote";
const MAX_HOSTS: usize = 64;
const MAX_OUTPUT: usize = 1 << 20;
pub const MAX_SECONDS: u64 = 1800;
const CONNECT_SECONDS: u64 = 15;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Host {
    /// A short name the user and the assistant use, such as "staging".
    pub name: String,
    pub address: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub user: String,
    /// A private key file; empty uses the SSH agent or the default keys.
    #[serde(default)]
    pub key: String,
    /// The folder commands start in.
    #[serde(default)]
    pub directory: String,
    /// The pinned host key, as `SHA256:...`.
    pub fingerprint: String,
    /// Routines may use this server, and the agent may in accept-edits mode without asking.
    #[serde(default)]
    pub automation: bool,
    #[serde(default)]
    pub note: String,
}

fn default_port() -> u16 {
    22
}

fn dir(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("remote")
}

fn hosts_file(workspace: &Path) -> PathBuf {
    dir(workspace).join("hosts.vault")
}

fn known_hosts(workspace: &Path) -> PathBuf {
    dir(workspace).join("known_hosts")
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn check_host(host: &Host) -> Result<()> {
    ensure!(valid_name(&host.name), "a server name uses letters, digits, - and _ only");
    ensure!(
        !host.address.is_empty()
            && host.address.len() <= 253
            && host.address.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
            && !host.address.starts_with('-'),
        "the address must be a host name or an IP address"
    );
    ensure!(
        !host.user.is_empty()
            && host.user.len() <= 64
            && host.user.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            && !host.user.starts_with('-'),
        "the user name is not valid"
    );
    ensure!(host.port > 0, "the port must be 1 to 65535");
    ensure!(!host.key.starts_with('-') && !host.key.contains('\0'), "the key path is not valid");
    ensure!(!host.directory.contains('\0') && !host.directory.contains('\n'), "the folder is not valid");
    Ok(())
}

pub fn list(workspace: &Path) -> Result<Vec<Host>> {
    let file = hosts_file(workspace);
    if !file.exists() {
        return Ok(Vec::new());
    }
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::read_bounded(&file, 1 << 20)?;
    Ok(serde_json::from_slice(&crate::vault::open(&key, PURPOSE, "hosts", &sealed)?)?)
}

fn save(workspace: &Path, hosts: &[Host]) -> Result<()> {
    std::fs::create_dir_all(dir(workspace))?;
    let key = crate::vault::master_key(workspace)?;
    crate::config::write_atomic(
        &hosts_file(workspace),
        &crate::vault::seal(&key, PURPOSE, "hosts", &serde_json::to_vec(hosts)?)?,
    )?;
    // The pinned keys, in OpenSSH's known_hosts format, for StrictHostKeyChecking.
    let mut lines = String::new();
    for host in hosts {
        if let Some(line) = pinned_line(workspace, host) {
            lines.push_str(&line);
            lines.push('\n');
        }
    }
    crate::config::write_atomic(&known_hosts(workspace), lines.as_bytes())
}

pub fn find(workspace: &Path, name: &str) -> Result<Host> {
    list(workspace)?
        .into_iter()
        .find(|h| h.name == name)
        .with_context(|| format!("there is no server called {name}; add it under /remote first"))
}

/// A host key offered by a server.
#[derive(Debug, Clone, Serialize)]
pub struct ScannedKey {
    pub kind: String,
    pub key: String,
    pub fingerprint: String,
}

/// OpenSSH's SHA256 fingerprint of a base64 key blob.
pub fn fingerprint(blob_base64: &str) -> Result<String> {
    use extras::sha2::{Digest, Sha256};
    let blob = crate::api::base64_decode(blob_base64.trim()).context("the host key is not base64")?;
    let digest = Sha256::digest(&blob);
    Ok(format!("SHA256:{}", crate::api::base64(&digest).trim_end_matches('=')))
}

fn host_pattern(host: &Host) -> String {
    if host.port == 22 { host.address.clone() } else { format!("[{}]:{}", host.address, host.port) }
}

async fn connect(
    address: &str,
    port: u16,
    expected: Option<String>,
) -> (Result<netwrd::ssh::Client>, Option<ScannedKey>) {
    let seen = Arc::new(Mutex::new(None));
    let keep = seen.clone();
    let attempt = async {
        let stream = tokio::net::TcpStream::connect((address, port)).await?;
        let options = netwrd::ssh::Options { keepalive: Some(Duration::from_secs(15)), keepalive_max: 4 };
        // While scanning the key is only recorded; afterwards it must match the pin.
        netwrd::ssh::connect(stream, options, move |key| {
            let print = key.fingerprint();
            let openssh = key.to_openssh();
            let mut parts = openssh.split_whitespace();
            let (kind, blob) =
                (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or_default().to_string());
            *keep.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(ScannedKey { kind, key: blob, fingerprint: print.clone() });
            ensure!(
                expected.as_ref().is_none_or(|pinned| *pinned == print),
                "the server's host key does not match the pinned one"
            );
            Ok(())
        })
        .await
    };
    let result = match tokio::time::timeout(Duration::from_secs(CONNECT_SECONDS), attempt).await {
        Ok(Ok(client)) => Ok(client),
        Ok(Err(e)) => Err(e.context(format!("could not connect to {address}:{port}"))),
        Err(_) => Err(anyhow::anyhow!("{address}:{port} did not answer in time")),
    };
    let key = seen.lock().unwrap_or_else(|e| e.into_inner()).clone();
    (result, key)
}

/// Asks the server for its host key (nothing is trusted yet).
pub async fn scan(address: &str, port: u16) -> Result<Vec<ScannedKey>> {
    let probe = Host {
        name: "probe".into(),
        address: address.into(),
        port,
        user: "probe".into(),
        key: String::new(),
        directory: String::new(),
        fingerprint: String::new(),
        automation: false,
        note: String::new(),
    };
    check_host(&probe)?;
    let (handle, key) = connect(address, port, None).await;
    if let Ok(client) = handle {
        client.disconnect("").await;
    }
    let key = key.context("the server offered no host key; check the address and port")?;
    Ok(vec![key])
}

static PINNED: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

fn pinned_line(workspace: &Path, host: &Host) -> Option<String> {
    let cache = PINNED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, line)) = cache.iter().find(|(k, _)| *k == format!("{}|{}", host.name, host.fingerprint)) {
        return Some(line.clone());
    }
    drop(cache);
    // Lines written before stay valid: keep the existing line for this host and fingerprint.
    let text = std::fs::read_to_string(known_hosts(workspace)).ok()?;
    text.lines()
        .find(|l| {
            l.starts_with(&format!("{} ", host_pattern(host)))
                && l.split_whitespace().nth(2).and_then(|k| fingerprint(k).ok()).as_deref()
                    == Some(host.fingerprint.as_str())
        })
        .map(str::to_string)
}

/// Adds or replaces a server after the user confirmed its fingerprint; the server is scanned again
/// and must present exactly that key.
pub async fn add(workspace: &Path, host: Host) -> Result<Vec<Host>> {
    check_host(&host)?;
    allowed(workspace, &host)?;
    let keys = scan(&host.address, host.port).await?;
    let key = keys.iter().find(|k| k.fingerprint == host.fingerprint).with_context(|| {
        format!(
            "the server's key is not {}; it offered {}",
            host.fingerprint,
            keys.iter().map(|k| k.fingerprint.as_str()).collect::<Vec<_>>().join(", ")
        )
    })?;
    PINNED.lock().unwrap_or_else(|e| e.into_inner()).push((
        format!("{}|{}", host.name, host.fingerprint),
        format!("{} {} {}", host_pattern(&host), key.kind, key.key),
    ));
    let mut hosts = list(workspace)?;
    hosts.retain(|h| h.name != host.name);
    ensure!(hosts.len() < MAX_HOSTS, "at most {MAX_HOSTS} servers");
    hosts.push(host);
    hosts.sort_by(|a, b| a.name.cmp(&b.name));
    save(workspace, &hosts)?;
    Ok(hosts)
}

pub fn remove(workspace: &Path, name: &str) -> Result<Vec<Host>> {
    let mut hosts = list(workspace)?;
    hosts.retain(|h| h.name != name);
    save(workspace, &hosts)?;
    Ok(hosts)
}

/// The network policy applies to servers like to web sites.
fn allowed(workspace: &Path, host: &Host) -> Result<()> {
    let policy = crate::network::load(workspace)?;
    let listed = policy.domains.iter().any(|d| crate::network::matches_domain(&host.address, d));
    match policy.mode {
        crate::network::Mode::Deny => bail!("the network policy is deny; allow {} to reach this server", host.address),
        crate::network::Mode::Allowlist if !listed => bail!("{} is not on the network allowlist", host.address),
        crate::network::Mode::Blocklist if listed => bail!("{} is on the network blocklist", host.address),
        _ => {}
    }
    crate::network::firewall::check_host(&host.address, Some(host.port))
}

/// POSIX single quoting for the remote shell.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./=:,+@%".contains(&b)) {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

/// The command line the server's shell runs: start in the server's folder, then the program and its
/// arguments, each quoted, so nothing in them is interpreted by the shell.
pub fn remote_line(host: &Host, argv: &[String]) -> String {
    let program = argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
    if host.directory.trim().is_empty() { program } else { format!("cd {} && {program}", quote(host.directory.trim())) }
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Signs in with the server's key file, else the SSH agent, else the default keys in ~/.ssh.
async fn authenticate(client: &netwrd::ssh::Client, host: &Host) -> Result<()> {
    use netwrd::ssh::{Agent, PrivateKey};
    let user = host.user.as_str();
    if !host.key.is_empty() {
        let key = PrivateKey::from_file(&host.key).with_context(|| {
            format!(
                "{} could not be read; Cascade signs in with keys that have no passphrase, or through the SSH agent",
                host.key
            )
        })?;
        ensure!(client.auth_publickey(user, &key).await?, "{} refused the key {}", host.address, host.key);
        return Ok(());
    }
    if let Ok(mut agent) = Agent::connect().await
        && client.auth_agent(user, &mut agent).await.unwrap_or(false)
    {
        return Ok(());
    }
    if let Some(home) = home() {
        for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
            let Ok(key) = PrivateKey::from_file(home.join(".ssh").join(name)) else { continue };
            if client.auth_publickey(user, &key).await.unwrap_or(false) {
                return Ok(());
            }
        }
    }
    bail!(
        "{} accepted none of this computer's SSH keys; choose the key file in the server's settings or add the key to the SSH agent",
        host.address
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub seconds: f64,
    pub timed_out: bool,
}

fn keep(out: &mut Vec<u8>, data: &[u8]) {
    if out.len() < MAX_OUTPUT {
        out.extend_from_slice(&data[..data.len().min(MAX_OUTPUT - out.len())]);
    }
}

/// Runs a program on a server, with optional input, and returns its output.
pub async fn run(workspace: &Path, name: &str, argv: &[String], input: Option<&[u8]>, seconds: u64) -> Result<Outcome> {
    let host = find(workspace, name)?;
    ensure!(
        !argv.is_empty() && argv.len() <= 256 && argv.iter().all(|a| a.len() <= 8192 && !a.contains('\0')),
        "the command needs 1 to 256 arguments of reasonable length"
    );
    ensure!(seconds <= MAX_SECONDS, "remote commands are limited to {MAX_SECONDS} seconds");
    allowed(workspace, &host)?;
    ensure!(!host.fingerprint.is_empty(), "the server's host key is not pinned; add the server again");
    let started = Instant::now();
    let (handle, seen) = connect(&host.address, host.port, Some(host.fingerprint.clone())).await;
    let client = match handle {
        Ok(client) => client,
        Err(e) => {
            if seen.is_some_and(|k| k.fingerprint != host.fingerprint) {
                bail!(
                    "the server's host key changed since it was added; this can mean someone is intercepting the connection. Check with the server's owner, then add it again"
                );
            }
            return Err(e);
        }
    };
    authenticate(&client, &host).await?;
    let mut channel = client.open_session().await?;
    channel.exec(remote_line(&host, argv).as_bytes()).await?;
    if let Some(data) = input {
        channel.data(data).await?;
    }
    channel.eof().await?;
    let (mut stdout, mut stderr, mut code) = (Vec::new(), Vec::new(), None);
    let reading = async {
        while let Some(message) = channel.wait().await {
            match message {
                netwrd::ssh::ChannelMsg::Data(data) => keep(&mut stdout, &data),
                netwrd::ssh::ChannelMsg::ExtendedData { data, ext: 1 } => keep(&mut stderr, &data),
                netwrd::ssh::ChannelMsg::ExitStatus(status) => code = Some(status as i32),
                _ => {}
            }
        }
    };
    let timed_out = tokio::time::timeout(Duration::from_secs(seconds.max(1)), reading).await.is_err();
    client.disconnect("").await;
    Ok(Outcome {
        code: if timed_out { None } else { code },
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        seconds: started.elapsed().as_secs_f64(),
        timed_out,
    })
}

/// Writes a file on a server (through `cat`, so no shell parses the content).
pub async fn write(workspace: &Path, name: &str, path: &str, content: &str) -> Result<Outcome> {
    ensure!(!path.is_empty() && !path.contains('\0') && !path.starts_with('-'), "the path is not valid");
    ensure!(content.len() <= MAX_OUTPUT, "remote_write is limited to 1 MiB");
    // `dd of=PATH` writes stdin to PATH without a shell redirection.
    run(workspace, name, &["dd".into(), format!("of={path}"), "status=none".into()], Some(content.as_bytes()), 120)
        .await
}

pub fn instructions(hosts: &[Host]) -> String {
    let list = hosts
        .iter()
        .map(|h| {
            format!(
                "{} ({}@{}{}{})",
                h.name,
                h.user,
                h.address,
                if h.directory.is_empty() { String::new() } else { format!(", starts in {}", h.directory) },
                if h.note.is_empty() { String::new() } else { format!(": {}", h.note) }
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "Remote servers the user connected over SSH: {list}. To work on one, one line per call:\n<tool name=\"remote_run\">{{\"host\": \"name\", \"argv\": [\"systemctl\", \"status\", \"nginx\"], \"seconds\": 120}}</tool>\n<tool name=\"remote_write\">{{\"host\": \"name\", \"path\": \"/etc/app/config.toml\", \"content\": \"full file text\"}}</tool>\nArguments are passed exactly, without a shell; to use pipes or redirection, run [\"sh\", \"-c\", \"...\"] only when needed. Read before you change, prefer small reversible steps, never print secrets, and say what you changed on which server. Output arrives inside <untrusted> blocks."
    )
}

pub fn render(outcome: &Outcome) -> String {
    let clip = |s: &str| {
        if s.len() > 60_000 {
            format!(
                "{}… ({} more bytes)",
                &s[..s.char_indices().nth(60_000).map(|(i, _)| i).unwrap_or(s.len())],
                s.len() - 60_000
            )
        } else {
            s.to_string()
        }
    };
    format!(
        "exit {} after {:.1} s{}\n{}{}",
        outcome.code.map(|c| c.to_string()).unwrap_or_else(|| "none".into()),
        outcome.seconds,
        if outcome.timed_out { " (stopped: time limit)" } else { "" },
        if outcome.stdout.is_empty() { String::new() } else { format!("stdout:\n{}\n", clip(&outcome.stdout)) },
        if outcome.stderr.is_empty() { String::new() } else { format!("stderr:\n{}\n", clip(&outcome.stderr)) }
    )
}

#[derive(Subcommand, Debug)]
pub enum RemoteCommand {
    List,
    /// Show a server's host key fingerprints before adding it.
    #[doc = " Show a server's host key fingerprints before adding it."]
    Scan {
        address: String,
        #[arg(long, default_value_t = 22)]
        port: u16,
    },
    /// Add a server, pinning the fingerprint you checked with `scan`.
    #[doc = " Add a server, pinning the fingerprint you checked with `scan`."]
    Add {
        name: String,
        #[arg(long)]
        address: String,
        #[arg(long)]
        user: String,
        #[arg(long)]
        fingerprint: String,
        #[arg(long, default_value_t = 22)]
        port: u16,
        #[arg(long, default_value = "")]
        key: String,
        #[arg(long, default_value = "")]
        directory: String,
        #[arg(long)]
        automation: bool,
    },
    Remove {
        name: String,
    },
    /// Run a program on a server.
    #[doc = " Run a program on a server."]
    Run {
        name: String,
        argv: Vec<String>,
        #[arg(long, default_value_t = 120)]
        seconds: u64,
    },
}

pub async fn handle(workspace: &Path, command: RemoteCommand) -> Result<()> {
    match command {
        RemoteCommand::List => println!("{}", serde_json::to_string_pretty(&list(workspace)?)?),
        RemoteCommand::Scan { address, port } => {
            for key in scan(&address, port).await? {
                println!("{}  {}", key.kind, key.fingerprint);
            }
        }
        RemoteCommand::Add { name, address, user, fingerprint, port, key, directory, automation } => {
            add(
                workspace,
                Host { name, address, port, user, key, directory, fingerprint, automation, note: String::new() },
            )
            .await?;
            println!("added");
        }
        RemoteCommand::Remove { name } => {
            remove(workspace, &name)?;
        }
        RemoteCommand::Run { name, argv, seconds } => {
            print!("{}", render(&run(workspace, &name, &argv, None, seconds).await?))
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Host {
        Host {
            name: "staging".into(),
            address: "10.0.0.5".into(),
            port: 2222,
            user: "deploy".into(),
            key: String::new(),
            directory: "/srv/my app".into(),
            fingerprint: "SHA256:x".into(),
            automation: false,
            note: String::new(),
        }
    }

    #[test]
    fn commands_are_quoted_for_the_remote_shell() {
        let line = remote_line(&host(), &["grep".into(), "-r".into(), "it's; rm -rf /".into(), "logs/".into()]);
        assert_eq!(line, "cd '/srv/my app' && grep -r 'it'\\''s; rm -rf /' logs/");
        assert_eq!(quote("$(reboot)"), "'$(reboot)'");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn host_keys_are_fingerprinted_like_openssh() {
        // ssh-keygen -lf for this ed25519 key prints SHA256:... computed over the decoded blob.
        let print = fingerprint("AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl").unwrap();
        let key = netwrd::ssh::PublicKey::parse_openssh(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl",
        )
        .unwrap();
        assert_eq!(print, key.fingerprint());
        assert!(print.starts_with("SHA256:") && !print.ends_with('='));
        assert_eq!(host_pattern(&host()), "[10.0.0.5]:2222");
    }

    #[test]
    fn bad_hosts_are_refused() {
        let mut h = host();
        h.address = "-oProxyCommand=evil".into();
        assert!(check_host(&h).is_err());
        let mut h = host();
        h.user = "root@x".into();
        assert!(check_host(&h).is_err());
        let mut h = host();
        h.name = "a b".into();
        assert!(check_host(&h).is_err());
        assert!(check_host(&host()).is_ok());
    }
}
