//! `cascade-bridge`: what a browser extension or Slack cannot do themselves. The Cascade API refuses requests made
//! by browsers, so the browser extension reaches it through this native messaging host; the Slack command arrives over
//! Slack's Socket Mode, so nothing on this computer has to be reachable from outside.

mod acp;
mod install;
mod slack;

use anyhow::{Context, Result, ensure};
use netwrd::client::{Client, Options};
use netwrd::{Destination, Mode, Policy};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::time::Duration;

const USAGE: &str = "usage:
  cascade-bridge ask <question>              answer one question
  cascade-bridge slack                       serve the /cascade Slack command (SLACK_APP_TOKEN, SLACK_ALLOWED_USERS)
  cascade-bridge acp                         run as an Agent Client Protocol agent over stdin and stdout (JetBrains IDEs, Zed)
  cascade-bridge install [--chrome <id>]     register the browser extension's host for this user

The Cascade API must be running (the app, or `cascade serve`). Its key comes from CASCADE_API_KEY, the port from
CASCADE_PORT (8686) and the model from CASCADE_MODEL (the default model).";

const DEFAULT_PORT: u16 = 8686;
/// A model on this computer can take minutes to answer.
const ANSWER_WAIT: Duration = Duration::from_secs(600);
/// What a browser accepts from a native host is 1 MB; this leaves room for escaping.
const ANSWER_LIMIT: usize = 150_000;
const REQUEST_LIMIT: u32 = 1 << 20;

/// Asks the Cascade API on this computer and returns the text of its answer, cut to what a browser accepts.
async fn ask(prompt: &str, key: Option<&str>) -> Result<String> {
    let answer = chat(json!([{ "role": "user", "content": prompt }]), key).await?;
    Ok(answer.chars().take(ANSWER_LIMIT).collect())
}

/// Sends a whole conversation (`messages`, in the API's own format) and returns the text of the answer.
async fn chat(messages: Value, key: Option<&str>) -> Result<String> {
    let key = match key {
        Some(key) if !key.is_empty() => key.to_string(),
        _ => std::env::var("CASCADE_API_KEY").context("no Cascade API key: set CASCADE_API_KEY")?,
    };
    let port = match std::env::var("CASCADE_PORT") {
        Ok(port) => port.parse().context("CASCADE_PORT is not a port number")?,
        Err(_) => DEFAULT_PORT,
    };
    let model = std::env::var("CASCADE_MODEL").unwrap_or_else(|_| "default".into());
    let options = Options { read_timeout: ANSWER_WAIT, redirects: 0, ..Options::default() };
    let client = Client::new(Policy { mode: Mode::Allow, ..Policy::default() }, Destination::Loopback, options);
    let response = client
        .post(&format!("http://127.0.0.1:{port}/v1/chat/completions"))
        .bearer(&key)
        .json(&json!({ "model": model, "messages": messages }))
        .timeout(ANSWER_WAIT)
        .send()
        .await
        .context("the Cascade API did not answer; is it running?")?;
    let ok = response.is_success();
    let body = response.json(8 << 20).await?;
    ensure!(ok, "Cascade: {}", body["error"]["message"].as_str().unwrap_or("the request failed"));
    let answer = body["choices"][0]["message"]["content"].as_str().context("Cascade sent no text")?;
    Ok(answer.to_string())
}

/// One native messaging exchange: a length in native byte order, then JSON, each way.
async fn native() -> Result<()> {
    let mut input = std::io::stdin().lock();
    let mut length = [0u8; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_ne_bytes(length);
    ensure!(length <= REQUEST_LIMIT, "the message is too long");
    let mut message = vec![0u8; length as usize];
    input.read_exact(&mut message)?;
    let message: Value = serde_json::from_slice(&message)?;
    let reply = match ask(message["prompt"].as_str().unwrap_or(""), message["key"].as_str()).await {
        Ok(answer) => json!({ "answer": answer }),
        Err(e) => json!({ "error": format!("{e:#}") }),
    };
    let bytes = serde_json::to_vec(&reply)?;
    let mut output = std::io::stdout().lock();
    output.write_all(&u32::try_from(bytes.len())?.to_ne_bytes())?;
    output.write_all(&bytes)?;
    output.flush()?;
    Ok(())
}

async fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("ask") if args.len() > 1 => println!("{}", ask(&args[1..].join(" "), None).await?),
        Some("slack") => slack::serve().await?,
        Some("acp") => acp::serve().await?,
        Some("install") => install::run(&args[1..])?,
        // Browsers start the host with the caller's origin (Chrome) or the host manifest's path (Firefox).
        Some(first) if first.starts_with("chrome-extension://") || first.ends_with(".json") => native().await?,
        _ => println!("{USAGE}"),
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args).await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
