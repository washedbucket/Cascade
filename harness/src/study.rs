//! Study decks: flash cards with spaced repetition and graded answers, taken from the assistant's replies and sealed
//! per chat.

use anyhow::{Result, ensure};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "study";
const MAX_BYTES: u64 = 4 << 20;
const MAX_DECKS: usize = 100;
const MAX_CARDS: usize = 200;
const MAX_FIELD: usize = 2000;
const INTERVAL_DAYS: [i64; 6] = [0, 1, 3, 7, 16, 35];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Card {
    pub front: String,
    pub back: String,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub due: Option<DateTime<Utc>>,
    #[serde(default)]
    pub reviews: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Deck {
    pub id: String,
    pub title: String,
    pub created: DateTime<Utc>,
    pub cards: Vec<Card>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Study {
    pub decks: Vec<Deck>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(default)]
    title: String,
    #[serde(default)]
    cards: Vec<Raw>,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    front: String,
    #[serde(default)]
    back: String,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path(workspace: &Path, session: &str) -> PathBuf {
    workspace.join(".cascade").join("study").join(session)
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || *c == '\n').take(MAX_FIELD).collect::<String>().trim().to_string()
}

fn deck_id(title: &str, cards: &[Card]) -> String {
    use extras::sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(title.as_bytes());
    for card in cards {
        hasher.update([0]);
        hasher.update(card.front.as_bytes());
        hasher.update([1]);
        hasher.update(card.back.as_bytes());
    }
    hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub fn load(workspace: &Path, session: &str) -> Result<Study> {
    crate::session::validate_id(session)?;
    let file = path(workspace, session);
    if !file.exists() {
        return Ok(Study::default());
    }
    let key = crate::vault::master_key(workspace)?;
    let bytes = crate::vault::open(&key, PURPOSE, session, &crate::vault::read_bounded(&file, MAX_BYTES)?)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn save(workspace: &Path, session: &str, study: &Study) -> Result<()> {
    let file = path(workspace, session);
    if study.decks.is_empty() {
        if file.exists() {
            std::fs::remove_file(file)?;
        }
        return Ok(());
    }
    let key = crate::vault::master_key(workspace)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::config::write_atomic(&file, &crate::vault::seal(&key, PURPOSE, session, &serde_json::to_vec(study)?)?)
}

pub fn decks_in(reply: &str) -> Vec<Deck> {
    let mut out = Vec::new();
    for (index, part) in reply.split("```").enumerate() {
        if index % 2 == 0 {
            continue;
        }
        let Some((lang, body)) = part.split_once('\n') else { continue };
        if !lang.trim().eq_ignore_ascii_case("flashcards") {
            continue;
        }
        let Ok(block) = serde_json::from_str::<Block>(body) else { continue };
        let cards: Vec<Card> = block
            .cards
            .iter()
            .map(|c| Card { front: clean(&c.front), back: clean(&c.back), level: 0, due: None, reviews: 0 })
            .filter(|c| !c.front.is_empty() && !c.back.is_empty())
            .take(MAX_CARDS)
            .collect();
        if cards.is_empty() {
            continue;
        }
        let title = clean(&block.title).chars().take(120).collect::<String>();
        let title = if title.is_empty() { "Flashcards".to_string() } else { title };
        out.push(Deck { id: deck_id(&title, &cards), title, created: Utc::now(), cards });
    }
    out
}

pub fn absorb(workspace: &Path, session: &str, reply: &str) -> Result<usize> {
    let found = decks_in(reply);
    if found.is_empty() {
        return Ok(0);
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut study = load(workspace, session)?;
    let mut added = 0;
    for deck in found {
        if study.decks.iter().any(|d| d.id == deck.id) {
            continue;
        }
        study.decks.push(deck);
        added += 1;
    }
    if study.decks.len() > MAX_DECKS {
        let extra = study.decks.len() - MAX_DECKS;
        study.decks.drain(..extra);
    }
    if added > 0 {
        save(workspace, session, &study)?;
    }
    Ok(added)
}

pub fn grade(workspace: &Path, session: &str, deck: &str, card: usize, knew: bool) -> Result<Study> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut study = load(workspace, session)?;
    let target = study.decks.iter_mut().find(|d| d.id == deck).and_then(|d| d.cards.get_mut(card));
    ensure!(target.is_some(), "that card is no longer in this chat");
    if let Some(card) = target {
        card.level = if knew { (card.level + 1).min(INTERVAL_DAYS.len() as u8 - 1) } else { 0 };
        card.reviews = card.reviews.saturating_add(1);
        card.due = Some(
            Utc::now() + if knew { Duration::days(INTERVAL_DAYS[card.level as usize]) } else { Duration::minutes(10) },
        );
    }
    save(workspace, session, &study)?;
    Ok(study)
}

pub fn reset(workspace: &Path, session: &str, deck: &str) -> Result<Study> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut study = load(workspace, session)?;
    for card in study.decks.iter_mut().filter(|d| d.id == deck).flat_map(|d| d.cards.iter_mut()) {
        card.level = 0;
        card.due = None;
    }
    save(workspace, session, &study)?;
    Ok(study)
}

pub fn remove(workspace: &Path, session: &str, deck: &str) -> Result<Study> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut study = load(workspace, session)?;
    study.decks.retain(|d| d.id != deck);
    save(workspace, session, &study)?;
    Ok(study)
}

pub fn copy(workspace: &Path, from: &str, to: &str) -> Result<()> {
    let study = load(workspace, from)?;
    crate::session::validate_id(to)?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    save(workspace, to, &study)
}

pub fn delete(workspace: &Path, session: &str) -> Result<()> {
    crate::session::validate_id(session)?;
    let file = path(workspace, session);
    if file.exists() {
        std::fs::remove_file(file)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_flashcard_blocks_and_skips_broken_ones() {
        let reply = "Deck:\n```flashcards\n{\"title\":\"Verbs\",\"cards\":[{\"front\":\"to eat\",\"back\":\"comer\"},{\"front\":\"\",\"back\":\"x\"}]}\n```\n```flashcards\nnot json\n```\n```rust\nfn main(){}\n```";
        let decks = decks_in(reply);
        assert_eq!(decks.len(), 1);
        assert_eq!(decks[0].title, "Verbs");
        assert_eq!(decks[0].cards.len(), 1);
    }
}
