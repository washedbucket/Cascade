//! This file is the host side of the native front end. It defines the message, session and summary types the interface uses, a session module for loading, creating, saving and listing sessions, and the time functions the interface needs. It also calls the page to redraw when something changes. Some functions have two versions, and the build configuration chooses which one is compiled.
//!
//!
//! - `Message`: one chat message with its role and content.
//! - `Session` and `Summary`: a stored conversation and its short description.
//! - `session::load`, `session::new`, `session::save`, `session::list`: the session functions.
//! - `cascade_now_ms`, `cascade_tz_offset_min`, `cascade_render`: functions provided by the page.
//! - `render_changed(web)`: asks the page to redraw. The second version does nothing.
//! - `now` and `local_hour`: the current time in UTC and the local hour. Each has two versions.

use chrono::{DateTime, Utc};
use std::path::Path;

#[derive(Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn new(role: &str, content: impl Into<String>) -> Self {
        Message { role: role.into(), content: content.into() }
    }
}

pub struct Session {
    pub id: String,
    pub messages: Vec<Message>,
    pub updated_at: DateTime<Utc>,
    pub temporary: bool,
}

pub struct Summary {
    pub id: String,
    pub title: String,
}

pub mod session {
    use super::*;

    pub fn load(_: &Path, _: &str) -> Result<Session, String> {
        Err("Chats are not kept in the browser preview.".into())
    }

    pub fn new(_: String, _: Option<String>, _: &str) -> Session {
        Session { id: String::new(), messages: Vec::new(), updated_at: super::now(), temporary: false }
    }

    pub fn save(_: &Path, _: &Session) -> Result<(), String> {
        Ok(())
    }

    pub fn delete(_: &Path, _: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn purge_temporary(_: &Path) -> Result<usize, String> {
        Ok(0)
    }

    pub fn list(_: &Path) -> Result<Vec<Summary>, String> {
        Ok(Vec::new())
    }
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn cascade_now_ms() -> f64;
    fn cascade_tz_offset_min() -> i32;
    fn cascade_render(web: i32);
}

#[cfg(target_arch = "wasm32")]
pub fn render_changed(web: bool) {
    unsafe { cascade_render(web as i32) }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn render_changed(_: bool) {}

#[cfg(target_arch = "wasm32")]
pub fn now() -> DateTime<Utc> {
    DateTime::from_timestamp_millis(unsafe { cascade_now_ms() } as i64).unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn now() -> DateTime<Utc> {
    Utc::now()
}

#[cfg(target_arch = "wasm32")]
pub fn local_hour() -> u32 {
    use chrono::Timelike;
    let local = now().timestamp() + unsafe { cascade_tz_offset_min() } as i64 * 60;
    DateTime::from_timestamp(local, 0).map_or(12, |t| t.hour())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn local_hour() -> u32 {
    use chrono::Timelike;
    chrono::Local::now().hour()
}
