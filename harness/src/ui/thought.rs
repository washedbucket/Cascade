//! The model's reasoning (`<think>…</think>`): taking it out of the text, and timing it while it streams.

use std::time::{Duration, Instant};

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";

/// The reasoning in `text`, and `text` without it. A closing tag with no opening one means the template opened it;
/// an opening tag with no closing one means it is still being written.
pub fn split(text: &str) -> (String, String) {
    let (mut thought, mut rest, mut left) = (String::new(), String::new(), text);
    if let Some(end) = left.find(CLOSE).filter(|end| !left[..*end].contains(OPEN)) {
        thought.push_str(&left[..end]);
        left = &left[end + CLOSE.len()..];
    }
    while let Some(start) = left.find(OPEN) {
        rest.push_str(&left[..start]);
        let inside = &left[start + OPEN.len()..];
        let end = inside.find(CLOSE);
        thought.push_str(&inside[..end.unwrap_or(inside.len())]);
        left = end.map_or("", |end| &inside[end + CLOSE.len()..]);
    }
    rest.push_str(left);
    (thought.trim().to_string(), rest)
}

/// How long the running turn has spent reasoning.
#[derive(Debug)]
pub struct Clock {
    started: Instant,
    since: Option<Instant>,
    total: Duration,
    pub seen: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self { started: Instant::now(), since: None, total: Duration::ZERO, seen: false }
    }
}

impl Clock {
    /// Follows the streamed text after each piece of it.
    pub fn update(&mut self, text: &str) {
        let (open, close) = (text.rfind(OPEN), text.rfind(CLOSE));
        if open > close {
            self.since.get_or_insert_with(Instant::now);
        } else if let Some(since) = self.since.take() {
            self.total += since.elapsed();
        } else if !self.seen && open.is_none() && close.is_some() {
            self.total = self.started.elapsed();
        }
        self.seen |= open.is_some() || close.is_some();
    }

    /// How long since the turn began.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn thinking(&self) -> bool {
        self.since.is_some()
    }

    pub fn secs(&self) -> u64 {
        (self.total + self.since.map_or(Duration::ZERO, |s| s.elapsed())).as_secs()
    }
}
