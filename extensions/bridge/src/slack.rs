//! The `/cascade` slash command over Slack's Socket Mode. Only the users listed in SLACK_ALLOWED_USERS are answered:
//! everyone else in the workspace must not be able to spend this computer's models.

use crate::{ANSWER_WAIT, ask};
use anyhow::{Context, Result, bail, ensure};
use netwrd::client::{Client, Options};
use netwrd::ws::{self, Message};
use netwrd::{Destination, Mode, Policy};
use serde_json::{Value, json};
use std::time::Duration;

const RETRY: Duration = Duration::from_secs(5);
/// Slack cuts longer messages.
const MESSAGE_LIMIT: usize = 30_000;

pub async fn serve() -> Result<()> {
    let token = std::env::var("SLACK_APP_TOKEN").context("set SLACK_APP_TOKEN to the app's xapp- token")?;
    let allowed: Vec<String> = std::env::var("SLACK_ALLOWED_USERS")
        .unwrap_or_default()
        .split(',')
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .collect();
    ensure!(!allowed.is_empty(), "set SLACK_ALLOWED_USERS to the member IDs that may use /cascade, comma separated");
    let options = Options { read_timeout: ANSWER_WAIT, redirects: 0, ..Options::default() };
    let client = Client::new(Policy { mode: Mode::Allow, ..Policy::default() }, Destination::Public, options);
    loop {
        if let Err(e) = session(&client, &token, &allowed).await {
            eprintln!("Slack: {e:#}; connecting again");
            tokio::time::sleep(RETRY).await;
        }
    }
}

/// One Socket Mode connection, until Slack asks for a new one or it breaks.
async fn session(client: &Client, token: &str, allowed: &[String]) -> Result<()> {
    let opened =
        client.post("https://slack.com/api/apps.connections.open").bearer(token).send().await?.json(64 << 10).await?;
    let url = opened["url"]
        .as_str()
        .with_context(|| format!("no connection: {}", opened["error"].as_str().unwrap_or("unknown error")))?;
    ensure!(url.starts_with("wss://"), "Slack sent an insecure address");
    let mut socket = ws::connect(client, url, &[]).await?;
    while let Some(message) = socket.recv().await? {
        let text = match message {
            Message::Text(text) => text,
            Message::Close(_) => break,
            _ => continue,
        };
        let event: Value = serde_json::from_str(&text)?;
        if event["type"] == "disconnect" {
            return Ok(());
        }
        // Every envelope is acknowledged within three seconds; the answer follows on its own.
        if let Some(id) = event["envelope_id"].as_str() {
            socket.send(Message::Text(json!({ "envelope_id": id }).to_string())).await?;
        }
        if event["type"] == "slash_commands" {
            let payload = event["payload"].clone();
            let permitted = payload["user_id"].as_str().is_some_and(|u| allowed.iter().any(|a| a == u));
            let client = client.clone();
            tokio::spawn(async move {
                if let Err(e) = answer(&client, &payload, permitted).await {
                    eprintln!("Slack: the answer was not delivered: {e:#}");
                }
            });
        }
    }
    bail!("the connection closed")
}

async fn answer(client: &Client, payload: &Value, permitted: bool) -> Result<()> {
    let address = payload["response_url"].as_str().context("no response address")?;
    ensure!(address.starts_with("https://hooks.slack.com/"), "unexpected response address");
    let question = payload["text"].as_str().unwrap_or("").trim();
    let text = if !permitted {
        "You are not on this Cascade's list of allowed users.".to_string()
    } else if question.is_empty() {
        "Ask something: /cascade <question>".to_string()
    } else {
        ask(question, None).await.unwrap_or_else(|e| format!("Cascade could not answer: {e:#}"))
    };
    let text: String = text.chars().take(MESSAGE_LIMIT).collect();
    client
        .post(address)
        .json(&json!({ "response_type": "ephemeral", "text": text }))
        .send()
        .await?
        .success()
        .await?
        .discard()
        .await;
    Ok(())
}
