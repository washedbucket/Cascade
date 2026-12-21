//! Connectors to outside services: Microsoft 365, ICD-10 codes, Binance (read only), paper trading with play money, and
//! imported health data.

use super::{Ability, Connector, Context, FieldKind, Manifest, Outcome, Pending, field, setting};
use crate::network::Destination;
use crate::security::guard::ActionKind;
use anyhow::{Context as _, Result, ensure};
use netwrd::compat::Method;
use serde_json::{Value, json};

const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const MAX_DOWNLOAD: usize = 16 * 1024 * 1024;
const MAX_TEXT: usize = 60_000;

fn text<'a>(input: &'a Value, name: &str) -> Result<&'a str> {
    input
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .with_context(|| format!("the field {name} is missing"))
}

fn top(input: &Value) -> u64 {
    input.get("top").and_then(Value::as_u64).unwrap_or(10).clamp(1, 50)
}

fn clip(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_string();
    }
    let mut cut = limit;
    while !value.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}...", &value[..cut])
}

fn graph_id(value: &str) -> Result<&str> {
    ensure!(
        !value.is_empty()
            && value.len() <= 512
            && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'!' | b'.')),
        "{value} is not a Microsoft 365 item id"
    );
    Ok(value)
}

fn quoted(value: &str) -> String {
    value.replace('\'', "''").replace(['"', '\\'], " ")
}

fn addresses(value: &Value) -> Result<Vec<Value>> {
    let list: Vec<String> = match value {
        Value::String(s) => s.split([',', ';']).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(|x| x.trim().to_string()).collect(),
        _ => Vec::new(),
    };
    ensure!(!list.is_empty() && list.len() <= 50, "one to 50 addresses are needed");
    for address in &list {
        ensure!(
            address.len() <= 254
                && address.contains('@')
                && !address.chars().any(|c| c.is_whitespace() || c.is_control()),
            "{address} is not an email address"
        );
    }
    Ok(list.into_iter().map(|a| json!({ "emailAddress": { "address": a } })).collect())
}

pub struct Microsoft365;

impl Microsoft365 {
    async fn call_graph(context: &Context<'_>, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        let token = super::oauth::access_token(context.workspace, &context.connector, &context.policy).await?;
        let url = format!("{GRAPH}{path}");
        crate::network::request_json(&context.policy, Destination::Public, method, &url, body, Some(token.as_str()))
            .await
            .map_err(|e| anyhow::anyhow!("{}", format!("{e:#}").replace(token.as_str(), "[token]")))
    }

    fn url(path: &str, query: &[(&str, String)]) -> Result<String> {
        let mut url = netwrd::compat::Url::parse(&format!("{GRAPH}{path}"))?;
        url.query_pairs_mut().extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
        Ok(url.as_str().trim_start_matches(GRAPH).to_string())
    }

    async fn search(context: &Context<'_>, kinds: &[&str], query: &str, size: u64) -> Result<Value> {
        let body = json!({ "requests": [{ "entityTypes": kinds, "query": { "queryString": query }, "from": 0, "size": size }] });
        let reply = Self::call_graph(context, Method::POST, "/search/query", Some(&body)).await?;
        let hits: Vec<Value> = reply
            .pointer("/value/0/hitsContainers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|c| c.get("hits").and_then(Value::as_array).cloned().unwrap_or_default())
            .map(|hit| {
                let resource = hit.get("resource").cloned().unwrap_or(Value::Null);
                json!({
                    "id": hit.get("hitId"),
                    "summary": hit.get("summary").and_then(Value::as_str).map(crate::network::fetch::html_to_text),
                    "name": resource.get("name").or(resource.get("subject")),
                    "url": resource.get("webUrl").or(resource.get("webLink")),
                    "modified": resource.get("lastModifiedDateTime").or(resource.get("createdDateTime")),
                    "drive_id": resource.pointer("/parentReference/driveId"),
                })
            })
            .collect();
        Ok(json!({ "results": hits }))
    }

    async fn read_file(context: &Context<'_>, input: &Value) -> Result<Value> {
        let item = graph_id(text(input, "item_id")?)?;
        let path = match input.get("drive_id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(drive) => format!("/drives/{}/items/{item}", graph_id(drive)?),
            None => format!("/me/drive/items/{item}"),
        };
        let meta = Self::call_graph(context, Method::GET, &path, None).await?;
        let name = meta.get("name").and_then(Value::as_str).unwrap_or("file").to_string();
        let size = meta.get("size").and_then(Value::as_u64).unwrap_or(0);
        ensure!(size as usize <= MAX_DOWNLOAD, "{name} is larger than 16 MB");
        let link = meta
            .get("@microsoft.graph.downloadUrl")
            .and_then(Value::as_str)
            .context("this item is not a file that can be read")?;
        let url = netwrd::compat::Url::parse(link)?;
        ensure!(url.scheme() == "https", "the download link is not HTTPS");
        crate::network::check_url(&context.policy, &url, Destination::Public)?;
        let response = crate::network::client(Destination::Public)
            .get(url)
            .timeout(std::time::Duration::from_secs(60))
            .send()
            .await?;
        let bytes = crate::network::read_limited(crate::network::ensure_success(response).await?, MAX_DOWNLOAD).await?;
        let document = crate::documents::parse(&name, &bytes)?;
        let content = document.text();
        Ok(
            json!({ "name": name, "size": size, "url": meta.get("webUrl"), "text": clip(&content, MAX_TEXT), "truncated": content.len() > MAX_TEXT }),
        )
    }
}

impl Connector for Microsoft365 {
    fn manifest(&self) -> Manifest {
        let query = || field("query", FieldKind::Text, true, "words to search for");
        let count = || field("top", FieldKind::Number, false, "how many results, up to 50");
        let mut send = Ability::new(
            "mail_send",
            "Send an email",
            ActionKind::Send,
            false,
            vec![
                field("to", FieldKind::Text, true, "addresses, comma separated"),
                field("subject", FieldKind::Text, true, "subject"),
                field("body", FieldKind::Text, true, "plain text message"),
                field("cc", FieldKind::Text, false, "copy addresses, comma separated"),
            ],
        );
        send.warning = Some("Sends email as you. Cascade asks before every message.".into());
        Manifest {
            id: "microsoft365".into(),
            name: "Microsoft 365".into(),
            category: "communication".into(),
            description: "Outlook mail and calendar, OneDrive, SharePoint, Teams messages and OneNote through Microsoft Graph, with your own app registration.".into(),
            abilities: vec![
                Ability::new("profile", "Who is signed in", ActionKind::Read, true, Vec::new()),
                Ability::new("mail_search", "Search Outlook mail", ActionKind::Read, true, vec![query(), count()]),
                Ability::new("mail_read", "Read an email", ActionKind::Read, true, vec![field("id", FieldKind::Text, true, "message id from a search")]),
                send,
                Ability::new("calendar_list", "List calendar events", ActionKind::Read, true, vec![field("start", FieldKind::Text, true, "start time, ISO 8601"), field("end", FieldKind::Text, true, "end time, ISO 8601")]),
                Ability::new("calendar_create", "Create a calendar event", ActionKind::Write, true, vec![field("subject", FieldKind::Text, true, "title"), field("start", FieldKind::Text, true, "start time, ISO 8601"), field("end", FieldKind::Text, true, "end time, ISO 8601"), field("time_zone", FieldKind::Text, false, "time zone name, UTC when empty"), field("attendees", FieldKind::Text, false, "addresses to invite, comma separated"), field("body", FieldKind::Text, false, "description")]),
                Ability::new("files_search", "Search OneDrive and SharePoint files", ActionKind::Read, true, vec![query(), count()]),
                Ability::new("file_read", "Read a OneDrive or SharePoint file", ActionKind::Read, true, vec![field("item_id", FieldKind::Text, true, "file id from a search"), field("drive_id", FieldKind::Text, false, "drive id from a search")]),
                Ability::new("sites_search", "Search SharePoint sites and lists", ActionKind::Read, true, vec![query(), count()]),
                Ability::new("teams_search", "Search Teams messages", ActionKind::Read, true, vec![query(), count()]),
                Ability::new("onenote_pages", "List recent OneNote pages", ActionKind::Read, true, vec![count()]),
            ],
            settings: vec![setting("oauth_client_id", false, "application id of your Microsoft Entra app registration (public client, redirect http://127.0.0.1)"), setting("oauth_client_secret", true, "client secret, only if your app registration is not a public client")],
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let output = match ability {
                "profile" => {
                    let me =
                        Self::call_graph(context, Method::GET, "/me?$select=displayName,mail,userPrincipalName", None)
                            .await?;
                    json!({ "name": me.get("displayName"), "mail": me.get("mail").or(me.get("userPrincipalName")) })
                }
                "mail_search" => {
                    let path = Self::url(
                        "/me/messages",
                        &[
                            ("$search", format!("\"{}\"", quoted(text(input, "query")?))),
                            ("$top", top(input).to_string()),
                            ("$select", "id,subject,from,receivedDateTime,bodyPreview,webLink".into()),
                        ],
                    )?;
                    let reply = Self::call_graph(context, Method::GET, &path, None).await?;
                    json!({ "messages": reply.get("value").cloned().unwrap_or(Value::Array(Vec::new())) })
                }
                "mail_read" => {
                    let id = graph_id(text(input, "id")?)?;
                    let message = Self::call_graph(context, Method::GET, &format!("/me/messages/{id}?$select=subject,from,toRecipients,ccRecipients,receivedDateTime,body,webLink,hasAttachments"), None).await?;
                    let body = message.pointer("/body/content").and_then(Value::as_str).unwrap_or("");
                    let plain = if message.pointer("/body/contentType").and_then(Value::as_str) == Some("html") {
                        crate::network::fetch::html_to_text(body)
                    } else {
                        body.to_string()
                    };
                    json!({ "subject": message.get("subject"), "from": message.pointer("/from/emailAddress"), "to": message.get("toRecipients"), "cc": message.get("ccRecipients"), "received": message.get("receivedDateTime"), "attachments": message.get("hasAttachments"), "url": message.get("webLink"), "text": clip(&plain, MAX_TEXT) })
                }
                "mail_send" => {
                    let mut message = json!({ "subject": text(input, "subject")?, "body": { "contentType": "Text", "content": text(input, "body")? }, "toRecipients": addresses(input.get("to").unwrap_or(&Value::Null))? });
                    if let Some(cc) =
                        input.get("cc").filter(|v| v.as_str().is_none_or(|s| !s.trim().is_empty()) && !v.is_null())
                    {
                        message["ccRecipients"] = Value::Array(addresses(cc)?);
                    }
                    Self::call_graph(
                        context,
                        Method::POST,
                        "/me/sendMail",
                        Some(&json!({ "message": message, "saveToSentItems": true })),
                    )
                    .await?;
                    json!({ "sent": true })
                }
                "calendar_list" => {
                    let path = Self::url(
                        "/me/calendarView",
                        &[
                            ("startDateTime", text(input, "start")?.to_string()),
                            ("endDateTime", text(input, "end")?.to_string()),
                            ("$top", "50".into()),
                            ("$select", "id,subject,start,end,location,organizer,webLink,isOnlineMeeting".into()),
                            ("$orderby", "start/dateTime".into()),
                        ],
                    )?;
                    let reply = Self::call_graph(context, Method::GET, &path, None).await?;
                    json!({ "events": reply.get("value").cloned().unwrap_or(Value::Array(Vec::new())) })
                }
                "calendar_create" => {
                    let zone = input
                        .get("time_zone")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("UTC");
                    let mut event = json!({ "subject": text(input, "subject")?, "start": { "dateTime": text(input, "start")?, "timeZone": zone }, "end": { "dateTime": text(input, "end")?, "timeZone": zone } });
                    if let Some(body) = input.get("body").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                        event["body"] = json!({ "contentType": "Text", "content": body });
                    }
                    if let Some(attendees) = input
                        .get("attendees")
                        .filter(|v| v.as_str().is_none_or(|s| !s.trim().is_empty()) && !v.is_null())
                    {
                        event["attendees"] = Value::Array(
                            addresses(attendees)?
                                .into_iter()
                                .map(|mut a| {
                                    a["type"] = json!("required");
                                    a
                                })
                                .collect(),
                        );
                    }
                    let created = Self::call_graph(context, Method::POST, "/me/events", Some(&event)).await?;
                    let id = created
                        .get("id")
                        .and_then(Value::as_str)
                        .context("Microsoft 365 did not return the event id")?
                        .to_string();
                    return Ok(Outcome {
                        output: json!({ "id": id, "url": created.get("webLink") }),
                        undo: Some(json!({ "event": id })),
                    });
                }
                "files_search" => Self::search(context, &["driveItem"], text(input, "query")?, top(input)).await?,
                "sites_search" => {
                    Self::search(context, &["site", "listItem"], text(input, "query")?, top(input)).await?
                }
                "teams_search" => Self::search(context, &["chatMessage"], text(input, "query")?, top(input)).await?,
                "file_read" => Self::read_file(context, input).await?,
                "onenote_pages" => {
                    let path = Self::url(
                        "/me/onenote/pages",
                        &[
                            ("$top", top(input).to_string()),
                            ("$select", "id,title,createdDateTime,lastModifiedDateTime,links".into()),
                            ("$orderby", "lastModifiedDateTime desc".into()),
                        ],
                    )?;
                    let reply = Self::call_graph(context, Method::GET, &path, None).await?;
                    json!({ "pages": reply.get("value").cloned().unwrap_or(Value::Array(Vec::new())) })
                }
                other => anyhow::bail!("Microsoft 365 has no ability named {other}"),
            };
            Ok(Outcome { output, undo: None })
        })
    }

    fn undo<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, undo: &'a Value) -> Pending<'a, ()> {
        Box::pin(async move {
            ensure!(ability == "calendar_create", "only created events can be undone");
            let id = graph_id(undo.get("event").and_then(Value::as_str).context("the undo record has no event id")?)?;
            Self::call_graph(context, Method::DELETE, &format!("/me/events/{id}"), None).await?;
            Ok(())
        })
    }
}

pub struct Icd10;

impl Connector for Icd10 {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "icd10".into(),
            name: "ICD-10 codes".into(),
            category: "health".into(),
            description: "Looks up ICD-10-CM diagnosis codes in the public U.S. National Library of Medicine code tables. No account is needed.".into(),
            abilities: vec![Ability::new("search", "Search diagnosis codes", ActionKind::Read, true, vec![field("query", FieldKind::Text, true, "a code such as E11 or words such as type 2 diabetes"), field("top", FieldKind::Number, false, "how many results, up to 50")])],
            settings: Vec::new(),
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            ensure!(ability == "search", "ICD-10 codes has no ability named {ability}");
            let query = text(input, "query")?;
            ensure!(query.len() <= 200, "the search is too long");
            let mut url = netwrd::compat::Url::parse("https://clinicaltables.nlm.nih.gov/api/icd10cm/v3/search")?;
            url.query_pairs_mut()
                .append_pair("sf", "code,name")
                .append_pair("terms", query)
                .append_pair("maxList", &top(input).to_string());
            let reply = crate::network::request_json(
                &context.policy,
                Destination::Public,
                Method::GET,
                url.as_str(),
                None,
                None,
            )
            .await?;
            let codes: Vec<Value> = reply
                .get(3)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|row| Some(json!({ "code": row.get(0)?, "name": row.get(1)? })))
                .collect();
            Ok(Outcome {
                output: json!({ "total": reply.get(0), "codes": codes, "source": "U.S. National Library of Medicine Clinical Tables" }),
                undo: None,
            })
        })
    }
}

fn read_text<'a>(input: &'a Value, name: &str) -> Result<&'a str> {
    input.get(name).and_then(Value::as_str).with_context(|| format!("the field {name} is missing"))
}

fn read_number(input: &Value, name: &str) -> Option<f64> {
    input.get(name).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

/// A Binance account, read only: balances and their value. Cascade never places orders on it.
pub struct Binance;

impl Connector for Binance {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "binance".into(),
            name: "Binance".into(),
            category: "finance".into(),
            description: "Reads your Binance spot balances and their value in US dollars with a read-only API key, and can copy them into your portfolio. Cascade never trades or withdraws; create the key with only Enable Reading.".into(),
            abilities: vec![
                Ability::new("balances", "Read balances", ActionKind::Read, true, Vec::new()),
                Ability::new("import", "Copy balances into the portfolio", ActionKind::Write, true, Vec::new()),
            ],
            settings: vec![setting("api_key", true, "read-only API key"), setting("api_secret", true, "its secret"), setting("base_url", false, "https://api.binance.com (or api.binance.us, www.trbinance.com)")],
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, _input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let base = context.settings.get("base_url").cloned().unwrap_or_default();
            let balances = crate::portfolio::binance_balances(
                &context.policy,
                &base,
                context.setting("api_key")?,
                context.setting("api_secret")?,
            )
            .await?;
            let total: f64 = balances.iter().filter_map(|b| b.usd).sum();
            match ability {
                "balances" => Ok(Outcome {
                    output: json!({ "balances": balances, "total_usd": (total * 100.0).round() / 100.0 }),
                    undo: None,
                }),
                "import" => {
                    let book = crate::portfolio::import_balances(context.workspace, "Binance", &balances)?;
                    Ok(Outcome {
                        output: json!({ "imported": balances.len(), "holdings": book.holdings.len(), "total_usd": (total * 100.0).round() / 100.0 }),
                        undo: None,
                    })
                }
                other => anyhow::bail!("Binance has no ability named {other}"),
            }
        })
    }
}

/// Practice accounts with play money: orders fill at live prices, nothing real is traded.
pub struct PaperTrading;

impl Connector for PaperTrading {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "paper".into(),
            name: "Practice portfolio".into(),
            category: "finance".into(),
            description: "Virtual portfolios with play money for trying ideas: buy and sell stocks, funds and crypto at live market prices with a 0.1% fee, and follow the result. No real order is ever placed.".into(),
            abilities: vec![
                Ability::new("accounts", "List practice accounts and their value", ActionKind::Read, true, Vec::new()),
                Ability::new("create", "Create a practice account", ActionKind::Write, true, vec![field("name", FieldKind::Text, true, "a name"), field("cash", FieldKind::Number, true, "starting cash in US dollars")]),
                Ability::new("order", "Buy or sell in a practice account", ActionKind::Write, true, vec![field("account", FieldKind::Text, true, "account name or id"), field("symbol", FieldKind::Text, true, "ticker such as AAPL or BTC-USD"), field("side", FieldKind::Text, true, "buy or sell"), field("quantity", FieldKind::Number, true, "how many shares or coins")]),
            ],
            settings: Vec::new(),
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let output = match ability {
                "accounts" => {
                    let book = crate::portfolio::book(context.workspace)?;
                    let mut accounts = Vec::new();
                    for a in &book.paper {
                        accounts.push(crate::portfolio::paper_value(context.workspace, &a.id).await?);
                    }
                    json!({ "accounts": accounts })
                }
                "create" => {
                    let book = crate::portfolio::paper_create(
                        context.workspace,
                        read_text(input, "name")?,
                        read_number(input, "cash").unwrap_or(10_000.0),
                    )?;
                    json!({ "accounts": book.paper.len() })
                }
                "order" => {
                    let account = read_text(input, "account")?;
                    let side = read_text(input, "side")?.to_ascii_lowercase();
                    let quantity = read_number(input, "quantity").context("the quantity is missing")?;
                    crate::portfolio::paper_order(
                        context.workspace,
                        account,
                        read_text(input, "symbol")?,
                        &side,
                        quantity,
                    )
                    .await?;
                    json!(crate::portfolio::paper_value(context.workspace, account).await?)
                }
                other => anyhow::bail!("the practice portfolio has no ability named {other}"),
            };
            Ok(Outcome { output, undo: None })
        })
    }
}

/// The user's imported Apple Health and Samsung Health data, as summaries.
pub struct HealthData;

impl Connector for HealthData {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "health_data".into(),
            name: "Apple Health and Samsung Health".into(),
            category: "health".into(),
            description: "Your steps, heart rate, sleep, weight and workouts from Apple Health or Samsung Health exports, imported under Health and kept encrypted on this computer. The assistant reads daily summaries only when you allow it.".into(),
            abilities: vec![
                Ability::new("summary", "Summarize recent health data", ActionKind::Read, true, vec![field("days", FieldKind::Number, false, "how many recent days, 7 by default")]),
                Ability::new("days", "Daily values of one measure", ActionKind::Read, true, vec![field("metric", FieldKind::Text, true, "steps, active_kcal, distance_km, resting_hr, avg_hr, hrv_ms, sleep_hours, weight_kg, workouts or workout_minutes"), field("days", FieldKind::Number, false, "how many recent days, up to 366")]),
            ],
            settings: Vec::new(),
            events: Vec::new(),
            source: "builtin".into(),
        }
    }

    fn call<'a>(&'a self, context: &'a Context<'a>, ability: &'a str, input: &'a Value) -> Pending<'a, Outcome> {
        Box::pin(async move {
            let days = read_number(input, "days").unwrap_or(7.0).clamp(1.0, 366.0) as usize;
            let output = match ability {
                "summary" => json!({ "summary": crate::wellness::summary(context.workspace, days)? }),
                "days" => {
                    let metric = read_text(input, "metric")?;
                    ensure!(
                        crate::wellness::METRICS.iter().any(|(m, _, _)| *m == metric),
                        "{metric} is not a measure Cascade keeps"
                    );
                    let store = crate::wellness::load(context.workspace)?;
                    let rows: Vec<Value> = store
                        .days
                        .iter()
                        .rev()
                        .take(days)
                        .filter_map(|(day, d)| d.get(metric).map(|v| json!({ "date": day, "value": v })))
                        .collect();
                    json!({ "metric": metric, "days": rows })
                }
                other => anyhow::bail!("health data has no ability named {other}"),
            };
            Ok(Outcome { output, undo: None })
        })
    }
}
