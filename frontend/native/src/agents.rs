//! The native Scade page: the MCP sessions recorded in this device's activity folder and the calls of the one that is open. It reads them with `scade_app::sessions`, `calls` and `forget`, built without the desktop window (`default-features = false`).
//!
//! - `Panel::refresh` reloads the session list and the open session's calls.
//! - "Clear finished" removes the logs of sessions that are no longer running.

use super::*;
use extras_mcp::activity;
use serde_json::Value;

#[derive(Default)]
pub struct Panel {
    sessions: Vec<Value>,
    open: Option<(String, Vec<Value>)>,
}

impl Panel {
    pub fn refresh(&mut self) {
        let Some(folder) = activity::folder() else { return };
        self.sessions = scade_app::sessions(&folder).as_array().cloned().unwrap_or_default();
        if let Some((id, calls)) = &mut self.open {
            *calls = scade_app::calls(&folder, id).as_array().cloned().unwrap_or_default();
        }
    }
}

pub fn agent_sessions() -> Value {
    activity::folder().map_or_else(|| Value::Array(Vec::new()), |f| scade_app::sessions(&f))
}

pub fn agent_calls(id: &str) -> Value {
    activity::folder().map_or_else(|| Value::Array(Vec::new()), |f| scade_app::calls(&f, id))
}

pub fn agent_forget() {
    if let Some(folder) = activity::folder() {
        scade_app::forget(&folder);
    }
}

fn text(v: &Value) -> String {
    v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string)
}

fn entry(key: &str, title: String, detail: String) -> Div<State> {
    div()
        .key(key)
        .column()
        .gap(3.0)
        .padding(Edges::xy(12.0, 9.0))
        .radius(10.0)
        .background(Color::hex(SIDE))
        .child(t(title, 14.0, TEXT, W::Book))
        .child(t(detail, 12.0, TEXT3, W::Regular))
}

pub fn view(s: &State) -> Div<State> {
    let p = &s.agents;
    let mut body = div()
        .column()
        .gap(8.0)
        .width(Length::Fraction(1.0))
        .max_width(760.0)
        .child(page_head("Scade", "Agents connected to the MCP servers on this device and what they did."));
    body = body.child(
        div()
            .row()
            .gap(8.0)
            .child(button("sc:refresh", "Refresh", false).on_click(|s: &mut State| s.agents.refresh()))
            .child(button("sc:forget", "Clear finished", false).on_click(|s: &mut State| {
                if let Some(folder) = activity::folder() {
                    scade_app::forget(&folder);
                }
                s.agents.open = None;
                s.agents.refresh();
            })),
    );
    match &p.open {
        Some((_, calls)) => {
            body = body.child(
                div()
                    .row()
                    .child(button("sc:back", "All sessions", false).on_click(|s: &mut State| s.agents.open = None)),
            );
            for (i, c) in calls.iter().rev().take(200).enumerate() {
                let outcome = if c["ok"] == false { "failed" } else { "ok" };
                body = body.child(entry(
                    &format!("sc:call:{i}"),
                    text(&c["tool"]),
                    format!("{outcome} {}", text(&c["error"])),
                ));
            }
        }
        None => {
            if p.sessions.is_empty() {
                body = body.child(t("No agent has connected yet.", 13.0, TEXT3, W::Regular));
            }
            for session in p.sessions.iter().take(100) {
                let id = text(&session["id"]);
                let agent =
                    Some(text(&session["agent"])).filter(|a| !a.is_empty()).unwrap_or_else(|| "Unknown agent".into());
                let live = if session["running"] == true { "running · " } else { "" };
                let detail = format!(
                    "{live}{} · {} calls, {} failed",
                    text(&session["server"]),
                    session["calls"],
                    session["failed"]
                );
                body = body.child(
                    entry(&format!("sc:{id}"), agent, detail).pointer().hover_background(Color::hex(HOVER)).on_click(
                        move |s: &mut State| {
                            s.agents.open = Some((id.clone(), Vec::new()));
                            s.agents.refresh();
                        },
                    ),
                );
            }
        }
    }
    div()
        .column()
        .align_items(Align::Center)
        .grow()
        .padding(edges(20.0, 16.0, 40.0, 16.0))
        .key("sc:page")
        .scroll()
        .child(body.no_shrink())
}
