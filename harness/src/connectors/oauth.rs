//! OAuth 2 for connectors: discovery, PKCE, the browser sign-in with a loopback callback, tokens sealed in the vault
//! and refreshed, and disconnecting.

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use extras::sha2::{Digest, Sha256};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SECRET: &str = "oauth";
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
const REFRESH_MARGIN: i64 = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tokens {
    client_id: String,
    #[serde(default)]
    client_secret: Option<String>,
    token_endpoint: String,
    resource: String,
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_at: Option<i64>,
}

pub use extras::encoding::base64url;

pub fn challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

fn random_token() -> Result<String> {
    Ok(base64url(&crate::vault::random_bytes::<32>()?))
}

fn well_known(base: &netwrd::compat::Url, name: &str) -> Vec<String> {
    let origin = format!("{}://{}", base.scheme(), base.host_str().unwrap_or(""));
    let origin = match base.port() {
        Some(port) => format!("{origin}:{port}"),
        None => origin,
    };
    let path = base.path().trim_end_matches('/');
    let mut out = Vec::new();
    if !path.is_empty() {
        out.push(format!("{origin}/.well-known/{name}{path}"));
    }
    out.push(format!("{origin}/.well-known/{name}"));
    out
}

async fn get_json(policy: &crate::network::Policy, url: &str) -> Result<Value> {
    let parsed = netwrd::compat::Url::parse(url)?;
    let destination = super::mcp::destination_for(&parsed)?;
    crate::network::request_json(policy, destination, netwrd::compat::Method::GET, url, None, None).await
}

async fn post_form(policy: &crate::network::Policy, url: &str, form: &[(&str, &str)]) -> Result<Value> {
    let parsed = netwrd::compat::Url::parse(url)?;
    let destination = super::mcp::destination_for(&parsed)?;
    crate::network::check_url(policy, &parsed, destination)?;
    let response = crate::network::client(destination)
        .post(parsed)
        .timeout(Duration::from_secs(30))
        .header("accept", "application/json")
        .form(form)
        .send()
        .await?;
    let status = response.status();
    let body = crate::network::read_limited(response, 1024 * 1024).await?;
    let value: Value = serde_json::from_slice(&body)
        .map_err(|_| anyhow!("the authorization server sent an invalid answer (status {status})"))?;
    if !status.is_success() || value.get("error").is_some() {
        bail!(
            "the authorization server refused: {}",
            value
                .get("error_description")
                .or(value.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("unknown error")
                .chars()
                .take(300)
                .collect::<String>()
        );
    }
    Ok(value)
}

pub struct Discovery {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub scopes: Vec<String>,
}

pub async fn discover(policy: &crate::network::Policy, server_url: &str) -> Result<Discovery> {
    let base = netwrd::compat::Url::parse(server_url)?;
    let mut issuer = None;
    let mut scopes = Vec::new();
    for url in well_known(&base, "oauth-protected-resource") {
        if let Ok(meta) = get_json(policy, &url).await
            && let Some(server) = meta
                .get("authorization_servers")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
        {
            issuer = Some(server.to_string());
            scopes = meta
                .get("scopes_supported")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            break;
        }
    }
    let issuer = netwrd::compat::Url::parse(
        &issuer.unwrap_or_else(|| format!("{}://{}", base.scheme(), base.host_str().unwrap_or(""))),
    )?;
    let mut candidates = well_known(&issuer, "oauth-authorization-server");
    candidates.extend(well_known(&issuer, "openid-configuration"));
    for url in candidates {
        let Ok(meta) = get_json(policy, &url).await else { continue };
        let (Some(authorize), Some(token)) = (
            meta.get("authorization_endpoint").and_then(Value::as_str),
            meta.get("token_endpoint").and_then(Value::as_str),
        ) else {
            continue;
        };
        let methods = meta.get("code_challenge_methods_supported").and_then(Value::as_array);
        ensure!(
            methods.is_none_or(|m| m.iter().any(|x| x == "S256")),
            "the authorization server does not support PKCE with S256"
        );
        for endpoint in [authorize, token] {
            let parsed = netwrd::compat::Url::parse(endpoint)?;
            super::mcp::destination_for(&parsed)?;
        }
        return Ok(Discovery {
            authorization_endpoint: authorize.into(),
            token_endpoint: token.into(),
            registration_endpoint: meta.get("registration_endpoint").and_then(Value::as_str).map(str::to_string),
            scopes,
        });
    }
    bail!("the server does not publish OAuth metadata; use an access token instead")
}

async fn register(policy: &crate::network::Policy, endpoint: &str, redirect: &str) -> Result<String> {
    let parsed = netwrd::compat::Url::parse(endpoint)?;
    let destination = super::mcp::destination_for(&parsed)?;
    let body = serde_json::json!({
        "client_name": "Cascade",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "native"
    });
    let reply =
        crate::network::request_json(policy, destination, netwrd::compat::Method::POST, endpoint, Some(&body), None)
            .await?;
    reply
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .context("the authorization server did not return a client id")
}

fn page(message: &str) -> Vec<u8> {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Cascade</title><body style=\"font-family:system-ui;padding:40px\"><p>{message}</p></body>"
    );
    format!("HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

async fn wait_for_code(listener: tokio::net::TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut socket, peer) = listener.accept().await?;
        if !peer.ip().is_loopback() {
            continue;
        }
        let mut buffer = vec![0u8; 8192];
        let read =
            tokio::time::timeout(Duration::from_secs(10), socket.read(&mut buffer)).await.unwrap_or(Ok(0)).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        let target = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("").to_string();
        let Ok(url) = netwrd::compat::Url::parse(&format!("http://127.0.0.1{target}")) else { continue };
        if url.path() != "/callback" {
            let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
            continue;
        }
        let pairs: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
        if pairs.get("state").map(String::as_str) != Some(state) {
            let _ = socket
                .write_all(&page("This sign-in link does not belong to Cascade. You can close this window."))
                .await;
            continue;
        }
        if let Some(error) = pairs.get("error") {
            let _ = socket.write_all(&page("Sign-in was cancelled. You can close this window.")).await;
            bail!("sign-in failed: {}", error.chars().take(200).collect::<String>());
        }
        let code = pairs.get("code").cloned().context("the sign-in answer has no code")?;
        let _ = socket.write_all(&page("Cascade is connected. You can close this window.")).await;
        return Ok(code);
    }
}

pub struct Endpoints {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub scopes: Vec<String>,
    pub resource: Option<String>,
}

pub fn native(id: &str) -> Option<Endpoints> {
    match id {
        "microsoft365" => Some(Endpoints {
            authorization_endpoint: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
            token_endpoint: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
            scopes: [
                "offline_access",
                "User.Read",
                "Mail.Read",
                "Mail.Send",
                "Calendars.ReadWrite",
                "Files.Read.All",
                "Sites.Read.All",
                "Chat.Read",
                "Notes.Read",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            resource: None,
        }),
        _ => None,
    }
}

fn own_client(workspace: &Path, id: &str) -> Result<(Option<String>, Option<extras::zeroize::Zeroizing<String>>)> {
    let configured = super::grants(workspace)?
        .connectors
        .get(id)
        .and_then(|g| g.settings.get("oauth_client_id").cloned())
        .filter(|v| !v.trim().is_empty());
    Ok((configured, super::load_secret(workspace, id, "oauth_client_secret")?))
}

pub async fn authorize(workspace: &Path, id: &str, open: impl FnOnce(&str)) -> Result<()> {
    let policy = crate::network::load(workspace)?;
    let (configured, secret) = own_client(workspace, id)?;
    let secret = secret.as_deref().map(|s| s.as_str());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!("http://127.0.0.1:{}/callback", listener.local_addr()?.port());
    let (endpoints, client_id) = match native(id) {
        Some(endpoints) => (
            endpoints,
            configured.with_context(|| format!("{id} needs your own app registration; set oauth_client_id first"))?,
        ),
        None => {
            let server = super::mcp::server(workspace, id)?;
            let super::mcp::Transport::Http { url: resource, auth: super::mcp::Auth::Oauth } = &server.transport else {
                bail!("{id} does not use OAuth")
            };
            let found = discover(&policy, resource).await?;
            let client_id = match (configured, &found.registration_endpoint) {
                (Some(client_id), _) => client_id,
                (None, Some(endpoint)) => register(&policy, endpoint, &redirect).await?,
                (None, None) => bail!(
                    "this service does not let apps register themselves; create an OAuth app with the service, then set oauth_client_id (and oauth_client_secret if it gives one)"
                ),
            };
            (
                Endpoints {
                    authorization_endpoint: found.authorization_endpoint,
                    token_endpoint: found.token_endpoint,
                    scopes: found.scopes,
                    resource: Some(resource.clone()),
                },
                client_id,
            )
        }
    };
    for endpoint in [&endpoints.authorization_endpoint, &endpoints.token_endpoint] {
        super::mcp::destination_for(&netwrd::compat::Url::parse(endpoint)?)?;
    }
    let verifier = random_token()?;
    let state = random_token()?;
    let mut url = netwrd::compat::Url::parse(&endpoints.authorization_endpoint)?;
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("code_challenge", &challenge(&verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        if let Some(resource) = &endpoints.resource {
            query.append_pair("resource", resource);
        }
        if !endpoints.scopes.is_empty() {
            query.append_pair("scope", &endpoints.scopes.join(" "));
        }
    }
    open(url.as_str());
    let code = tokio::time::timeout(CALLBACK_TIMEOUT, wait_for_code(listener, &state))
        .await
        .map_err(|_| anyhow!("sign-in was not finished within five minutes"))??;
    let resource = endpoints.resource.clone().unwrap_or_default();
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("client_id", client_id.as_str()),
        ("code_verifier", verifier.as_str()),
    ];
    if !resource.is_empty() {
        form.push(("resource", resource.as_str()));
    }
    if let Some(secret) = secret {
        form.push(("client_secret", secret));
    }
    let reply = post_form(&policy, &endpoints.token_endpoint, &form).await?;
    store(workspace, id, &client_id, secret, &endpoints.token_endpoint, &resource, &reply, None)
}

#[allow(clippy::too_many_arguments)]
fn store(
    workspace: &Path,
    id: &str,
    client_id: &str,
    client_secret: Option<&str>,
    token_endpoint: &str,
    resource: &str,
    reply: &Value,
    previous_refresh: Option<String>,
) -> Result<()> {
    let access = reply
        .get("access_token")
        .and_then(Value::as_str)
        .context("the authorization server returned no access token")?;
    ensure!(
        reply.get("token_type").and_then(Value::as_str).is_none_or(|t| t.eq_ignore_ascii_case("bearer")),
        "only bearer tokens are supported"
    );
    let tokens = Tokens {
        client_id: client_id.into(),
        client_secret: client_secret.map(str::to_string),
        token_endpoint: token_endpoint.into(),
        resource: resource.into(),
        access_token: access.into(),
        refresh_token: reply.get("refresh_token").and_then(Value::as_str).map(str::to_string).or(previous_refresh),
        expires_at: reply
            .get("expires_in")
            .and_then(Value::as_i64)
            .map(|s| chrono::Utc::now().timestamp() + s.clamp(0, 365 * 24 * 3600)),
    };
    let text = extras::zeroize::Zeroizing::new(serde_json::to_string(&tokens)?);
    super::store_secret(workspace, id, SECRET, Some(&text))
}

pub async fn access_token(
    workspace: &Path,
    id: &str,
    policy: &crate::network::Policy,
) -> Result<extras::zeroize::Zeroizing<String>> {
    let text = super::load_secret(workspace, id, SECRET)?
        .with_context(|| format!("{id} is not signed in; connect the account first"))?;
    let tokens: Tokens = serde_json::from_str(&text)?;
    let fresh = tokens.expires_at.is_none_or(|at| at - REFRESH_MARGIN > chrono::Utc::now().timestamp());
    if fresh {
        return Ok(extras::zeroize::Zeroizing::new(tokens.access_token));
    }
    let refresh = tokens.refresh_token.clone().context("the sign-in expired; connect the account again")?;
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh.as_str()),
        ("client_id", tokens.client_id.as_str()),
    ];
    if !tokens.resource.is_empty() {
        form.push(("resource", tokens.resource.as_str()));
    }
    if let Some(secret) = &tokens.client_secret {
        form.push(("client_secret", secret.as_str()));
    }
    let reply = post_form(policy, &tokens.token_endpoint, &form).await?;
    store(
        workspace,
        id,
        &tokens.client_id,
        tokens.client_secret.as_deref(),
        &tokens.token_endpoint,
        &tokens.resource,
        &reply,
        Some(refresh),
    )?;
    let access =
        reply.get("access_token").and_then(Value::as_str).context("the refreshed sign-in has no access token")?;
    Ok(extras::zeroize::Zeroizing::new(access.to_string()))
}

pub fn connected(workspace: &Path, id: &str) -> bool {
    super::load_secret(workspace, id, SECRET).ok().flatten().is_some()
}

pub fn disconnect(workspace: &Path, id: &str) -> Result<()> {
    super::store_secret(workspace, id, SECRET, None)
}
