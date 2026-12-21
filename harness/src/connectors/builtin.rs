//! Connectors that ship with Cascade: files, webhooks, events, calendars (ICS), Telegram and Slack.

use super::{Ability, Connector, Context, FieldKind, Manifest, Outcome, Pending, field, setting};
use crate::network::Destination;
use crate::security::guard::ActionKind;
use anyhow::{Context as _, Result, bail, ensure};
use chrono::{DateTime, Utc};
use netwrd::compat::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

pub fn all() -> Vec<Box<dyn Connector>> {
    vec![
        Box::new(Files),
        Box::new(Webhook),
        Box::new(Calendar),
        Box::new(Telegram),
        Box::new(Slack),
        Box::new(super::devices::HomeAssistant),
        Box::new(super::devices::Twilio),
        Box::new(super::services::Microsoft365),
        Box::new(super::services::Icd10),
        Box::new(super::services::Binance),
        Box::new(super::services::PaperTrading),
        Box::new(super::services::HealthData),
    ]
}

fn text<'a>(input: &'a Value, name: &str) -> Result<&'a str> {
    input.get(name).and_then(Value::as_str).with_context(|| format!("the field {name} is missing"))
}

fn optional<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    input.get(name).and_then(Value::as_str)
}

pub struct Files;

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

impl Files {
    fn resolve(context: &Context<'_>, path: &str) -> Result<PathBuf> {
        ensure!(!path.trim().is_empty(), "a path is required");
        let resolved = crate::tools::workspace_path(context.workspace, path)?;
        let base = std::fs::canonicalize(context.workspace)?;
        let rel = resolved.strip_prefix(&base).unwrap_or(&resolved);
        ensure!(!rel.starts_with(".cascade"), "Cascade's own data cannot be reached through the files connector");
        if let Some(reason) = crate::security::guard::sensitive_path(rel) {
            bail!("{path} is protected: {reason}");
        }
        Ok(resolved)
    }
}

impl Connector for Files {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "files".into(),
            name: "Workspace files".into(),
            category: "system".into(),
            description: "Read, list, write and delete files inside the current workspace only.".into(),
            abilities: vec![
                Ability::new(
                    "read",
                    "Read a file",
                    ActionKind::Read,
                    true,
                    vec![field("path", FieldKind::Text, true, "path inside the workspace")],
                ),
                Ability::new(
                    "list",
                    "List a folder",
                    ActionKind::Read,
                    true,
                    vec![field("path", FieldKind::Text, false, "folder inside the workspace")],
                ),
                Ability::new(
                    "write",
                    "Write a file",
                    ActionKind::Write,
                    true,
                    vec![
                        field("path", FieldKind::Text, true, "path inside the workspace"),
                        field("content", FieldKind::Text, true, "new file content"),
                    ],
                ),
                Ability::new(
                    "delete",
                    "Delete a file",
                    ActionKind::Delete,
                    true,
                    vec![field("path", FieldKind::Text, true, "path inside the workspace")],
                ),
            ],
            settings: Vec::new(),
            events: vec!["file.changed".into()],
            source: "builtin".into(),
        }
    }

    fn prepare(&self, context: &Context<'_>, ability: &str, input: &Value) -> Result<Vec<PathBuf>> {
        match ability {
            "write" | "delete" => {
                let path = text(input, "path")?;
                Self::resolve(context, path)?;
                let resolved = crate::tools::writable_path(context.workspace, path)?;
                let base = std::fs::canonicalize(context.workspace)?;
                Ok(vec![resolved.strip_prefix(&base).unwrap_or(&resolved).to_path_buf()])
            }
            _ => Ok(Vec::new()),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let output = match ability {
                "read" => {
                    let path = Self::resolve(context, text(input, "path")?)?;
                    let meta = std::fs::metadata(&path)?;
                    ensure!(
                        meta.is_file() && meta.len() <= MAX_FILE_BYTES,
                        "only files up to {MAX_FILE_BYTES} bytes can be read"
                    );
                    let bytes = std::fs::read(&path)?;
                    json!({ "text": String::from_utf8_lossy(&bytes), "bytes": bytes.len() })
                }
                "list" => {
                    let path =
                        Self::resolve(context, optional(input, "path").filter(|p| !p.is_empty()).unwrap_or("."))?;
                    let mut entries = Vec::new();
                    for entry in std::fs::read_dir(&path)?.filter_map(|e| e.ok()).take(2000) {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if name == ".cascade" {
                            continue;
                        }
                        let meta = entry.metadata().ok();
                        entries.push(json!({ "name": name, "dir": meta.as_ref().is_some_and(|m| m.is_dir()), "bytes": meta.map(|m| m.len()).unwrap_or(0) }));
                    }
                    json!({ "entries": entries })
                }
                "write" => {
                    let raw = text(input, "path")?;
                    Self::resolve(context, raw)?;
                    let path = crate::tools::writable_path(context.workspace, raw)?;
                    let content = text(input, "content")?;
                    ensure!(
                        content.len() as u64 <= MAX_FILE_BYTES,
                        "the content is larger than {MAX_FILE_BYTES} bytes"
                    );
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    crate::config::write_atomic(&path, content.as_bytes())?;
                    json!({ "written": content.len() })
                }
                "delete" => {
                    let raw = text(input, "path")?;
                    Self::resolve(context, raw)?;
                    let path = crate::tools::writable_path(context.workspace, raw)?;
                    ensure!(path.is_file(), "only single files can be deleted");
                    std::fs::remove_file(&path)?;
                    json!({ "deleted": true })
                }
                other => bail!("unknown ability {other}"),
            };
            Ok(Outcome { output, ..Default::default() })
        })
    }
}

pub struct Webhook;

impl Connector for Webhook {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "webhook".into(),
            name: "Webhook".into(),
            category: "developer".into(),
            description:
                "Send JSON to one HTTPS address you configure, such as a Slack, Discord or automation webhook.".into(),
            abilities: vec![Ability::new(
                "send",
                "Send to the webhook",
                ActionKind::Send,
                false,
                vec![field("payload", FieldKind::Json, true, "JSON body to send")],
            )],
            settings: vec![
                setting("url", true, "HTTPS webhook address"),
                setting("token", true, "optional bearer token"),
            ],
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, _ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let url = context.setting("url")?;
            let payload = input.get("payload").cloned().unwrap_or(Value::Null);
            let reply = crate::network::request_json(
                &context.policy,
                Destination::Public,
                Method::POST,
                url,
                Some(&payload),
                context.settings.get("token").map(String::as_str),
            )
            .await?;
            Ok(Outcome { output: json!({ "reply": reply }), ..Default::default() })
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    #[serde(default)]
    pub notes: String,
}

pub struct Calendar;

impl Calendar {
    fn path(context: &Context<'_>) -> PathBuf {
        context.workspace.join(".cascade").join("calendar.sealed")
    }

    fn load(context: &Context<'_>) -> Result<Vec<Event>> {
        let path = Self::path(context);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let key = crate::vault::master_key(context.workspace)?;
        let plain =
            crate::vault::open(&key, "calendar", "events", &crate::vault::read_bounded(&path, 16 * 1024 * 1024)?)?;
        Ok(serde_json::from_slice(&plain)?)
    }

    fn save(context: &Context<'_>, events: &[Event]) -> Result<()> {
        let key = crate::vault::master_key(context.workspace)?;
        crate::config::write_atomic(
            &Self::path(context),
            &crate::vault::seal(&key, "calendar", "events", &serde_json::to_vec(events)?)?,
        )
    }

    fn time(input: &Value, name: &str) -> Result<DateTime<Utc>> {
        Ok(DateTime::parse_from_rfc3339(text(input, name)?)
            .with_context(|| format!("{name} must be an RFC 3339 time"))?
            .with_timezone(&Utc))
    }

    pub fn ics(events: &[Event]) -> String {
        let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Cascade//Calendar//EN\r\n");
        let clean =
            |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(['\r', '\n'], " ");
        for event in events {
            out.push_str(&format!(
                "BEGIN:VEVENT\r\nUID:{}@toolkit\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{}\r\nDESCRIPTION:{}\r\nEND:VEVENT\r\n",
                event.id,
                event.start.format("%Y%m%dT%H%M%SZ"),
                event.end.format("%Y%m%dT%H%M%SZ"),
                clean(&event.title),
                clean(&event.notes)
            ));
        }
        out.push_str("END:VCALENDAR\r\n");
        out
    }
}

impl Connector for Calendar {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "calendar".into(),
            name: "Calendar".into(),
            category: "calendar".into(),
            description: "A private calendar stored in the workspace, exportable as iCalendar.".into(),
            abilities: vec![
                Ability::new(
                    "list",
                    "List events",
                    ActionKind::Read,
                    true,
                    vec![
                        field("from", FieldKind::Text, false, "RFC 3339 start"),
                        field("to", FieldKind::Text, false, "RFC 3339 end"),
                    ],
                ),
                Ability::new(
                    "create",
                    "Create an event",
                    ActionKind::Write,
                    true,
                    vec![
                        field("title", FieldKind::Text, true, "event title"),
                        field("start", FieldKind::Text, true, "RFC 3339 start"),
                        field("end", FieldKind::Text, true, "RFC 3339 end"),
                        field("notes", FieldKind::Text, false, "details"),
                    ],
                ),
                Ability::new(
                    "delete",
                    "Delete an event",
                    ActionKind::Delete,
                    true,
                    vec![field("id", FieldKind::Text, true, "event id")],
                ),
                Ability::new("export", "Export as iCalendar", ActionKind::Read, true, Vec::new()),
            ],
            settings: Vec::new(),
            events: vec!["event.starting".into()],
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let mut events = Self::load(context)?;
            match ability {
                "list" => {
                    let from = optional(input, "from").map(|_| Self::time(input, "from")).transpose()?;
                    let to = optional(input, "to").map(|_| Self::time(input, "to")).transpose()?;
                    let list: Vec<&Event> = events
                        .iter()
                        .filter(|e| from.is_none_or(|f| e.end >= f) && to.is_none_or(|t| e.start <= t))
                        .collect();
                    Ok(Outcome { output: json!({ "events": list }), ..Default::default() })
                }
                "create" => {
                    let start = Self::time(input, "start")?;
                    let end = Self::time(input, "end")?;
                    ensure!(end >= start, "an event cannot end before it starts");
                    ensure!(events.len() < 10_000, "the calendar is full");
                    let id: String = crate::vault::random_bytes::<8>()?.iter().map(|b| format!("{b:02x}")).collect();
                    let title: String = text(input, "title")?.chars().take(300).collect();
                    let event = Event {
                        id: id.clone(),
                        title,
                        start,
                        end,
                        notes: optional(input, "notes").unwrap_or("").chars().take(4000).collect(),
                    };
                    events.push(event.clone());
                    events.sort_by_key(|e| e.start);
                    Self::save(context, &events)?;
                    Ok(Outcome { output: json!({ "event": event }), undo: Some(json!({ "delete": id })) })
                }
                "delete" => {
                    let id = text(input, "id")?;
                    let position = events.iter().position(|e| e.id == id).context("no event with this id")?;
                    let removed = events.remove(position);
                    Self::save(context, &events)?;
                    Ok(Outcome { output: json!({ "deleted": removed.id }), undo: Some(json!({ "restore": removed })) })
                }
                "export" => Ok(Outcome { output: json!({ "ics": Self::ics(&events) }), ..Default::default() }),
                other => bail!("unknown ability {other}"),
            }
        })
    }

    fn undo<'a>(&'a self, context: &'a Context<'a>, _ability: &'a str, undo: &'a Value) -> Pending<'a, ()> {
        Box::pin(async move {
            let mut events = Self::load(context)?;
            if let Some(id) = undo.get("delete").and_then(Value::as_str) {
                events.retain(|e| e.id != id);
            } else if let Some(restore) = undo.get("restore") {
                let event: Event = serde_json::from_value(restore.clone())?;
                if !events.iter().any(|e| e.id == event.id) {
                    events.push(event);
                    events.sort_by_key(|e| e.start);
                }
            } else {
                bail!("unknown calendar undo record");
            }
            Self::save(context, &events)
        })
    }
}

pub struct Telegram;

fn telegram_token<'a>(context: &'a Context<'a>) -> Result<&'a str> {
    let token = context.setting("bot_token")?;
    ensure!(
        token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-'),
        "the bot token has an invalid format"
    );
    Ok(token)
}

async fn telegram(context: &Context<'_>, method: &str, body: &Value) -> Result<Value> {
    let token = telegram_token(context)?;
    let url = format!("https://api.telegram.org/bot{token}/{method}");
    crate::network::request_json(&context.policy, Destination::Public, Method::POST, &url, Some(body), None)
        .await
        .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace(token, "[bot token]")))
}

impl Connector for Telegram {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "telegram".into(),
            name: "Telegram".into(),
            category: "messaging".into(),
            description:
                "Send messages through your own Telegram bot to chats you choose, and read where people tag it.".into(),
            abilities: vec![
                Ability::new(
                    "send",
                    "Send a message",
                    ActionKind::Send,
                    true,
                    vec![
                        field("chat_id", FieldKind::Text, true, "chat id"),
                        field("text", FieldKind::Text, true, "message text"),
                        field("reply_to", FieldKind::Number, false, "message id to answer"),
                    ],
                ),
                Ability::new(
                    "mentions",
                    "Read messages that tag the bot",
                    ActionKind::Read,
                    true,
                    vec![field("offset", FieldKind::Number, false, "first update id to read")],
                ),
            ],
            settings: vec![
                setting("bot_token", true, "bot token from @BotFather"),
                setting("allowed_chats", false, "comma separated chat ids the bot may read and write"),
            ],
            events: vec!["message.received".into()],
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let allowed = context.setting("allowed_chats")?;
            let allowed = |chat: &str| allowed.split(',').any(|c| c.trim() == chat);
            if ability == "mentions" {
                let me = telegram(context, "getMe", &json!({})).await?;
                let name = me.pointer("/result/username").and_then(Value::as_str).unwrap_or_default().to_lowercase();
                let id = me.pointer("/result/id").and_then(Value::as_i64);
                let offset = input.get("offset").and_then(Value::as_i64).unwrap_or(0);
                let updates = telegram(
                    context,
                    "getUpdates",
                    &json!({ "offset": offset, "timeout": 0, "allowed_updates": ["message"] }),
                )
                .await?;
                let mut next = offset;
                let mut mentions = Vec::new();
                for update in updates.get("result").and_then(Value::as_array).into_iter().flatten() {
                    next = next.max(update.get("update_id").and_then(Value::as_i64).unwrap_or(0) + 1);
                    let Some(message) = update.get("message") else { continue };
                    let chat = message.pointer("/chat/id").map(|v| v.to_string()).unwrap_or_default();
                    let text = message.get("text").and_then(Value::as_str).unwrap_or_default();
                    let private = message.pointer("/chat/type").and_then(Value::as_str) == Some("private");
                    let tagged = !name.is_empty() && text.to_lowercase().contains(&format!("@{name}"));
                    let answered =
                        id.is_some() && message.pointer("/reply_to_message/from/id").and_then(Value::as_i64) == id;
                    if allowed(&chat) && !text.is_empty() && (private || tagged || answered) {
                        let from = message
                            .pointer("/from/username")
                            .or_else(|| message.pointer("/from/first_name"))
                            .and_then(Value::as_str)
                            .unwrap_or("someone");
                        let context =
                            message.pointer("/reply_to_message/text").and_then(Value::as_str).unwrap_or_default();
                        mentions.push(json!({ "channel": chat, "message": message.get("message_id"), "from": from, "text": text, "context": context }));
                    }
                }
                return Ok(Outcome { output: json!({ "mentions": mentions, "next": next }), undo: None });
            }
            let chat = text(input, "chat_id")?.trim();
            ensure!(allowed(chat), "chat {chat} is not in the allowed chats list");
            let body = text(input, "text")?;
            ensure!(!body.is_empty() && body.chars().count() <= 4096, "a Telegram message holds 1 to 4096 characters");
            let mut request = json!({ "chat_id": chat, "text": body });
            if let Some(reply_to) = input.get("reply_to").and_then(Value::as_i64) {
                request["reply_parameters"] = json!({ "message_id": reply_to, "allow_sending_without_reply": true });
            }
            let reply = telegram(context, "sendMessage", &request).await?;
            let message = reply.pointer("/result/message_id").and_then(Value::as_i64);
            Ok(Outcome {
                output: json!({ "sent": true, "message_id": message }),
                undo: message.map(|id| json!({ "chat_id": chat, "message_id": id })),
            })
        })
    }

    fn undo<'a>(&'a self, context: &'a Context<'a>, _ability: &'a str, undo: &'a Value) -> Pending<'a, ()> {
        Box::pin(async move {
            telegram(context, "deleteMessage", undo).await?;
            Ok(())
        })
    }
}

/// Slack through a bot you add to your workspace: reads the channels you list for messages that tag the bot and
/// answers in their threads.
pub struct Slack;

async fn slack(context: &Context<'_>, method: Method, call: &str, body: Option<&Value>) -> Result<Value> {
    let token = context.setting("bot_token")?;
    ensure!(
        token.starts_with("xoxb-") && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "the Slack bot token should start with xoxb-"
    );
    let url = format!("https://slack.com/api/{call}");
    let reply = crate::network::request_json(&context.policy, Destination::Public, method, &url, body, Some(token))
        .await
        .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace(token, "[bot token]")))?;
    ensure!(
        reply.get("ok").and_then(Value::as_bool) == Some(true),
        "Slack refused {call}: {}",
        reply.get("error").and_then(Value::as_str).unwrap_or("unknown error")
    );
    Ok(reply)
}

/// A Slack channel id: letters and digits only, so it is safe inside a query string.
fn slack_channel(value: &str) -> Result<&str> {
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.len() <= 24 && value.bytes().all(|b| b.is_ascii_alphanumeric()),
        "{value} is not a Slack channel id"
    );
    Ok(value)
}

impl Connector for Slack {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "slack".into(),
            name: "Slack".into(),
            category: "messaging".into(),
            description: "Read where people tag your Slack bot in the channels you choose and answer in the thread."
                .into(),
            abilities: vec![
                Ability::new(
                    "mentions",
                    "Read messages that tag the bot",
                    ActionKind::Read,
                    true,
                    vec![field("oldest", FieldKind::Text, false, "only messages after this Slack timestamp")],
                ),
                Ability::new(
                    "reply",
                    "Answer in a thread",
                    ActionKind::Send,
                    true,
                    vec![
                        field("channel", FieldKind::Text, true, "channel id"),
                        field("thread", FieldKind::Text, true, "timestamp of the message to answer"),
                        field("text", FieldKind::Text, true, "message text"),
                    ],
                ),
            ],
            settings: vec![
                setting("bot_token", true, "bot token (xoxb-...) with channels:history and chat:write"),
                setting("channels", false, "comma separated channel ids the bot may read and answer in"),
            ],
            events: vec![],
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let channels = context.setting("channels")?;
            if ability == "mentions" {
                let me = slack(context, Method::POST, "auth.test", Some(&json!({}))).await?;
                let bot =
                    me.get("user_id").and_then(Value::as_str).context("Slack did not say who the bot is")?.to_string();
                let tag = format!("<@{bot}>");
                let oldest = optional(input, "oldest")
                    .filter(|o| !o.is_empty() && o.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
                    .unwrap_or("0");
                let mut newest = oldest.to_string();
                let mut mentions = Vec::new();
                for channel in channels.split(',').filter(|c| !c.trim().is_empty()) {
                    let channel = slack_channel(channel)?;
                    let history = slack(
                        context,
                        Method::GET,
                        &format!("conversations.history?channel={channel}&oldest={oldest}&limit=50"),
                        None,
                    )
                    .await?;
                    for message in history.get("messages").and_then(Value::as_array).into_iter().flatten() {
                        let ts = message.get("ts").and_then(Value::as_str).unwrap_or_default();
                        if ts.parse::<f64>().unwrap_or(0.0) > newest.parse::<f64>().unwrap_or(0.0) {
                            newest = ts.to_string();
                        }
                        let text = message.get("text").and_then(Value::as_str).unwrap_or_default();
                        if message.get("user").and_then(Value::as_str) == Some(bot.as_str()) || !text.contains(&tag) {
                            continue;
                        }
                        let thread = message.get("thread_ts").and_then(Value::as_str).unwrap_or(ts);
                        mentions.push(json!({ "channel": channel, "message": thread, "from": message.get("user"), "text": text.replace(&tag, "").trim(), "context": "" }));
                    }
                }
                return Ok(Outcome { output: json!({ "mentions": mentions, "next": newest }), undo: None });
            }
            let channel = slack_channel(text(input, "channel")?)?;
            ensure!(channels.split(',').any(|c| c.trim() == channel), "channel {channel} is not in the channels list");
            let body = text(input, "text")?;
            ensure!(!body.is_empty() && body.chars().count() <= 4000, "a Slack answer holds 1 to 4000 characters");
            let reply = slack(
                context,
                Method::POST,
                "chat.postMessage",
                Some(&json!({ "channel": channel, "thread_ts": text(input, "thread")?, "text": body })),
            )
            .await?;
            let ts = reply.get("ts").and_then(Value::as_str).map(str::to_string);
            Ok(Outcome {
                output: json!({ "sent": true, "ts": ts }),
                undo: ts.map(|ts| json!({ "channel": channel, "ts": ts })),
            })
        })
    }

    fn undo<'a>(&'a self, context: &'a Context<'a>, _ability: &'a str, undo: &'a Value) -> Pending<'a, ()> {
        Box::pin(async move {
            slack(context, Method::POST, "chat.delete", Some(undo)).await?;
            Ok(())
        })
    }
}
