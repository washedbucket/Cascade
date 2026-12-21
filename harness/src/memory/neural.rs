//! Memory's own neural network. It learns on this computer, from how memories and pages are used,
//! and decides what to recall:
//!
//! - **Embeddings.** Text becomes a 64-dimensional vector: the mean of learned rows for its hashed
//!   words and character trigrams (fastText style), so "runner" and "running" or a typo still land
//!   near each other. Rows start as a fixed random projection (lexical similarity on day one) and
//!   move with training, so words the user uses together come to mean the same thing.
//! - **Scorer.** A small network (6 inputs, 8 tanh hidden units, a linear skip path) turns
//!   the keyword score, the two embeddings' cosine, closeness to the user's current interests,
//!   recency, how often the memory helped before and associative links into the probability that a
//!   memory helps with this message.
//! - **Associative links.** Memories that help in the same answer strengthen a link (Hebbian), so
//!   recalling one brings up the other.
//! - **Interests.** A slowly moving average of what the user reads and asks about.
//!
//! It is trained online: after each answer, memories that were recalled and used in the reply are
//! positives and the ones that were not are negatives; in the browser, the suggestion the user picks
//! is a positive. The weights are sealed in the vault like the memories themselves.

use super::Memory;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const DIM: usize = 64;
const BUCKETS: usize = 8192;
const INPUTS: usize = 6;
const HIDDEN: usize = 8;
const MAX_IDS: usize = 256;
const MAX_LINKS: usize = 20_000;
const LEARNING_RATE: f32 = 0.05;
const EMBEDDING_RATE: f32 = 0.08;
const SAVE_EVERY: u64 = 8;
const PURPOSE: &str = "memory-net";

#[derive(Clone, Serialize, Deserialize)]
struct Head {
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    skip: Vec<f32>,
    bias: f32,
    steps: u64,
    interest: Vec<f32>,
    uses: HashMap<String, u32>,
    links: HashMap<String, f32>,
}

pub struct Net {
    head: Head,
    rows: Vec<f32>,
    dirty: u64,
}

fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn small(seed: u64, scale: f32) -> f32 {
    ((mix(seed) >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 2.0 * scale
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The hashed word and character-trigram features of a text.
pub fn features(text: &str) -> Vec<usize> {
    let mut ids = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 1) {
        let word = word.to_lowercase();
        ids.push(hash(&format!("w:{word}")) as usize % BUCKETS);
        let chars: Vec<char> = format!("<{word}>").chars().collect();
        if chars.len() >= 6 {
            for tri in chars.windows(3) {
                ids.push(hash(&format!("t:{}", tri.iter().collect::<String>())) as usize % BUCKETS);
            }
        }
        if ids.len() >= MAX_IDS {
            break;
        }
    }
    ids.truncate(MAX_IDS);
    ids
}

fn norm(v: &[f32]) -> f32 {
    v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>() / (norm(a) * norm(b))
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn link_key(a: &str, b: &str) -> String {
    if a < b { format!("{a}|{b}") } else { format!("{b}|{a}") }
}

/// What the scorer looks at for one memory or page.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signals {
    pub keyword: f32,
    pub age_days: f32,
    pub link: f32,
}

impl Net {
    pub fn fresh() -> Self {
        let rows = (0..BUCKETS * DIM).map(|i| small(i as u64 ^ 0x5eed, 0.5)).collect();
        let w1 = (0..HIDDEN * INPUTS).map(|i| small(i as u64 ^ 0xa11, 0.3)).collect();
        let w2 = (0..HIDDEN).map(|i| small(i as u64 ^ 0xb22, 0.3)).collect();
        // Before any training the score is a fixed blend: keywords and meaning first.
        let skip = vec![2.5, 3.0, 0.6, 0.4, 0.5, 1.2];
        Net {
            head: Head {
                w1,
                b1: vec![0.0; HIDDEN],
                w2,
                skip,
                bias: -2.0,
                steps: 0,
                interest: vec![0.0; DIM],
                uses: HashMap::new(),
                links: HashMap::new(),
            },
            rows,
            dirty: 0,
        }
    }

    pub fn steps(&self) -> u64 {
        self.head.steps
    }

    pub fn embed(&self, text: &str) -> Vec<f32> {
        let ids = features(text);
        let mut out = vec![0.0f32; DIM];
        if ids.is_empty() {
            return out;
        }
        for id in &ids {
            for (o, r) in out.iter_mut().zip(&self.rows[id * DIM..(id + 1) * DIM]) {
                *o += r;
            }
        }
        let n = ids.len() as f32;
        out.iter_mut().for_each(|x| *x /= n);
        out
    }

    pub fn similarity(&self, a: &str, b: &str) -> f32 {
        cosine(&self.embed(a), &self.embed(b))
    }

    fn inputs(&self, query: &[f32], item: &[f32], id: &str, signals: Signals) -> [f32; INPUTS] {
        let interest = if norm(&self.head.interest) > 1e-3 { cosine(&self.head.interest, item) } else { 0.0 };
        let uses = *self.head.uses.get(id).unwrap_or(&0) as f32;
        [
            signals.keyword / (1.0 + signals.keyword),
            cosine(query, item),
            interest,
            (-signals.age_days / 60.0).exp(),
            (1.0 + uses).ln() / 3.0,
            signals.link,
        ]
    }

    fn forward(&self, x: &[f32; INPUTS]) -> (f32, [f32; HIDDEN]) {
        let mut hidden = [0.0f32; HIDDEN];
        let mut z = self.head.bias;
        for (k, h) in hidden.iter_mut().enumerate() {
            let pre: f32 = self.head.b1[k] + (0..INPUTS).map(|i| self.head.w1[k * INPUTS + i] * x[i]).sum::<f32>();
            *h = pre.tanh();
            z += self.head.w2[k] * *h;
        }
        z += (0..INPUTS).map(|i| self.head.skip[i] * x[i]).sum::<f32>();
        (sigmoid(z), hidden)
    }

    /// The probability that an item (memory or page) helps with the query.
    pub fn score(&self, query: &str, item_text: &str, id: &str, signals: Signals) -> f32 {
        let x = self.inputs(&self.embed(query), &self.embed(item_text), id, signals);
        self.forward(&x).0
    }

    /// One step of online learning: `label` is 1 when the item helped, 0 when it did not.
    pub fn learn(&mut self, query: &str, item_text: &str, id: &str, signals: Signals, label: f32) {
        let q_ids = features(query);
        let m_ids = features(item_text);
        let (eq, em) = (self.embed(query), self.embed(item_text));
        let x = self.inputs(&eq, &em, id, signals);
        let (p, hidden) = self.forward(&x);
        let g = p - label;
        let mut gx = [0.0f32; INPUTS];
        for i in 0..INPUTS {
            gx[i] += g * self.head.skip[i];
            self.head.skip[i] -= LEARNING_RATE * g * x[i];
        }
        #[allow(clippy::needless_range_loop)]
        for k in 0..HIDDEN {
            let gh = g * self.head.w2[k] * (1.0 - hidden[k] * hidden[k]);
            self.head.w2[k] -= LEARNING_RATE * g * hidden[k];
            self.head.b1[k] -= LEARNING_RATE * gh;
            for i in 0..INPUTS {
                gx[i] += gh * self.head.w1[k * INPUTS + i];
                self.head.w1[k * INPUTS + i] -= LEARNING_RATE * gh * x[i];
            }
        }
        self.head.bias -= LEARNING_RATE * g;
        // Through the cosine into the embedding rows of both texts.
        let gc = gx[1];
        let (nq, nm) = (norm(&eq), norm(&em));
        let c = x[1];
        for (ids, own, other, n) in [(&q_ids, &eq, &em, nq), (&m_ids, &em, &eq, nm)] {
            if ids.is_empty() {
                continue;
            }
            let grad: Vec<f32> =
                (0..DIM).map(|d| gc * (other[d] / (nq * nm) - c * own[d] / (n * n)) / ids.len() as f32).collect();
            for id in ids.iter() {
                #[allow(clippy::needless_range_loop)]
                for d in 0..DIM {
                    let row = &mut self.rows[id * DIM + d];
                    *row = (*row - EMBEDDING_RATE * grad[d]).clamp(-4.0, 4.0);
                }
            }
        }
        if label > 0.5 {
            *self.head.uses.entry(id.to_string()).or_default() += 1;
        }
        self.head.steps += 1;
        self.dirty += 1;
    }

    /// Hebbian links: items that helped together strengthen their link; an item recalled next to a
    /// helpful one that did not help weakens it.
    pub fn associate(&mut self, helped: &[String], idle: &[String]) {
        for (i, a) in helped.iter().enumerate() {
            for b in &helped[i + 1..] {
                let w = self.head.links.entry(link_key(a, b)).or_insert(0.0);
                *w += 0.25 * (1.0 - *w);
            }
            for b in idle {
                if let Some(w) = self.head.links.get_mut(&link_key(a, b)) {
                    *w *= 0.85;
                }
            }
        }
        if self.head.links.len() > MAX_LINKS {
            let mut weights: Vec<f32> = self.head.links.values().copied().collect();
            weights.sort_by(|a, b| a.total_cmp(b));
            let cut = weights[weights.len() - MAX_LINKS];
            self.head.links.retain(|_, w| *w > cut);
        }
        self.dirty += 1;
    }

    pub fn link(&self, a: &str, b: &str) -> f32 {
        *self.head.links.get(&link_key(a, b)).unwrap_or(&0.0)
    }

    /// Moves the interest vector towards what the user reads or asks about.
    pub fn observe(&mut self, text: &str) {
        let e = self.embed(text);
        if norm(&e) < 1e-4 {
            return;
        }
        for (i, v) in self.head.interest.iter_mut().zip(e) {
            *i = 0.95 * *i + 0.05 * v;
        }
        self.dirty += 1;
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let head = serde_json::to_vec(&self.head)?;
        let mut raw = Vec::with_capacity(4 + head.len() + self.rows.len() * 4);
        raw.extend_from_slice(&(head.len() as u32).to_le_bytes());
        raw.extend_from_slice(&head);
        for value in &self.rows {
            raw.extend_from_slice(&value.to_le_bytes());
        }
        let mut encoder = extras::flate::write::DeflateEncoder::new(Vec::new(), extras::flate::Compression::fast());
        encoder.write_all(&raw)?;
        Ok(encoder.finish()?)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let mut raw = Vec::new();
        extras::flate::read::DeflateDecoder::new(bytes).take(64 << 20).read_to_end(&mut raw)?;
        anyhow::ensure!(raw.len() >= 4, "the memory network is truncated");
        let head_len = u32::from_le_bytes(raw[..4].try_into()?) as usize;
        anyhow::ensure!(raw.len() == 4 + head_len + BUCKETS * DIM * 4, "the memory network has an unexpected size");
        let head: Head = serde_json::from_slice(&raw[4..4 + head_len])?;
        anyhow::ensure!(
            head.w1.len() == HIDDEN * INPUTS
                && head.w2.len() == HIDDEN
                && head.skip.len() == INPUTS
                && head.interest.len() == DIM,
            "the memory network has an unexpected shape"
        );
        let rows = raw[4 + head_len..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        Ok(Net { head, rows, dirty: 0 })
    }
}

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("memory-net.vault")
}

static NET: Mutex<Option<(PathBuf, Net)>> = Mutex::new(None);

/// Runs `f` on the workspace's network, loading it (or starting a fresh one) when needed, and saves
/// it every few updates.
pub fn with<T>(workspace: &Path, f: impl FnOnce(&mut Net) -> T) -> T {
    let file = path(workspace);
    let mut guard = NET.lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_none_or(|(p, _)| *p != file) {
        let loaded = (|| -> Result<Net> {
            let sealed = crate::vault::read_bounded(&file, crate::vault::MAX_SEALED_BYTES)?;
            let key = crate::vault::master_key(workspace)?;
            Net::decode(&crate::vault::open(&key, PURPOSE, "net", &sealed)?)
        })()
        .unwrap_or_else(|_| Net::fresh());
        *guard = Some((file.clone(), loaded));
    }
    let (_, net) = guard.as_mut().expect("loaded above");
    let before = net.dirty / SAVE_EVERY;
    let value = f(net);
    if net.dirty / SAVE_EVERY != before {
        // Best effort: a failed save keeps the network in memory, and the next one or `flush` writes it.
        let _ = save(workspace, net);
    }
    value
}

fn save(workspace: &Path, net: &Net) -> Result<()> {
    let key = crate::vault::master_key(workspace)?;
    let sealed = crate::vault::seal(&key, PURPOSE, "net", &net.encode()?)?;
    std::fs::create_dir_all(workspace.join(".cascade"))?;
    crate::config::write_atomic(&path(workspace), &sealed)
}

/// Saves the network now (Cascade calls this on exit).
pub fn flush(workspace: &Path) {
    let guard = NET.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, net)) = guard.as_ref() {
        let _ = save(workspace, net);
    }
}

pub fn text_of(memory: &Memory) -> String {
    format!("{} {}", memory.title, memory.text)
}

/// Ranks memories for a message: keyword matches, meaning matches the keywords miss and memories
/// linked to the best matches are all candidates; the network orders them and drops the ones it
/// does not expect to help.
pub fn rank(workspace: &Path, query: &str, memories: &[&Memory], keyword: &[(f64, usize)], limit: usize) -> Vec<usize> {
    if memories.is_empty() || limit == 0 {
        return Vec::new();
    }
    with(workspace, |net| {
        let q = net.embed(query);
        let embedded: Vec<Vec<f32>> = memories.iter().map(|m| net.embed(&text_of(m))).collect();
        let keyword_of: HashMap<usize, f64> = keyword.iter().map(|(s, i)| (*i, *s)).collect();
        let mut candidates: Vec<usize> = keyword.iter().take(40).map(|(_, i)| *i).collect();
        let mut by_meaning: Vec<(f32, usize)> = embedded.iter().enumerate().map(|(i, e)| (cosine(&q, e), i)).collect();
        by_meaning.sort_by(|a, b| b.0.total_cmp(&a.0));
        candidates.extend(by_meaning.iter().take(40).filter(|(c, _)| *c > 0.25).map(|(_, i)| *i));
        let top: Vec<usize> = candidates.iter().take(5).copied().collect();
        for (i, m) in memories.iter().enumerate() {
            if top.iter().any(|t| net.link(&memories[*t].id, &m.id) > 0.3) {
                candidates.push(i);
            }
        }
        candidates.sort_unstable();
        candidates.dedup();
        let now = chrono::Utc::now();
        let mut scored: Vec<(f32, usize)> = candidates
            .into_iter()
            .map(|i| {
                let m = memories[i];
                let link =
                    top.iter().filter(|t| **t != i).map(|t| net.link(&memories[*t].id, &m.id)).fold(0.0, f32::max);
                let signals = Signals {
                    keyword: *keyword_of.get(&i).unwrap_or(&0.0) as f32,
                    age_days: (now - m.created_at).num_hours().max(0) as f32 / 24.0,
                    link,
                };
                let x = net.inputs(&q, &embedded[i], &m.id, signals);
                (net.forward(&x).0, i)
            })
            .filter(|(p, _)| *p >= 0.35)
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().take(limit).map(|(_, i)| i).collect()
    })
}

/// Whether a reply used a memory: enough of the memory's content words appear in it.
pub fn used_in(reply: &str, memory: &Memory) -> bool {
    let said: std::collections::HashSet<String> = super::words(reply).into_iter().collect();
    let have = super::words(&memory.text);
    !have.is_empty() && have.iter().filter(|w| said.contains(*w)).count() * 10 >= have.len() * 3
}

/// Learns from one answer: the recalled memories the reply used are positives, the rest negatives.
pub fn feedback(workspace: &Path, query: &str, recalled: &[Memory], reply: &str) {
    if recalled.is_empty() {
        return;
    }
    let (helped, idle): (Vec<&Memory>, Vec<&Memory>) = recalled.iter().partition(|m| used_in(reply, m));
    with(workspace, |net| {
        let now = chrono::Utc::now();
        for (memory, label) in helped.iter().map(|m| (*m, 1.0)).chain(idle.iter().map(|m| (*m, 0.0))) {
            let text = text_of(memory);
            let keyword = super::rank(&[super::words(&text)], query).first().map(|(s, _)| *s as f32).unwrap_or(0.0);
            let signals =
                Signals { keyword, age_days: (now - memory.created_at).num_hours().max(0) as f32 / 24.0, link: 0.0 };
            net.learn(query, &text, &memory.id, signals, label);
        }
        net.associate(
            &helped.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
            &idle.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
        );
        net.observe(query);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subwords_make_related_words_close_before_training() {
        let net = Net::fresh();
        let near = net.similarity("running shoes", "runner shoe");
        let far = net.similarity("running shoes", "quarterly tax report");
        assert!(near > far + 0.2, "near {near} far {far}");
    }

    #[test]
    fn training_learns_what_helps() {
        let mut net = Net::fresh();
        let signals = Signals { keyword: 0.0, age_days: 3.0, link: 0.0 };
        let helpful = "the user's cat is named Pamuk";
        let useless = "prefers dark roast coffee in the morning";
        let before = net.score("what should I buy for my pet", helpful, "m1", signals);
        for _ in 0..200 {
            net.learn("what should I buy for my pet", helpful, "m1", signals, 1.0);
            net.learn("what should I buy for my pet", useless, "m2", signals, 0.0);
        }
        let after = net.score("what should I buy for my pet", helpful, "m1", signals);
        let other = net.score("what should I buy for my pet", useless, "m2", signals);
        assert!(after > before && after > 0.7 && other < 0.3, "before {before} after {after} other {other}");
        // The pet query and the cat memory now share meaning without sharing a word.
        assert!(
            net.similarity("gift for my pet", "cat named Pamuk")
                > net.similarity("gift for my pet", "dark roast coffee")
        );
    }

    #[test]
    fn links_and_persistence() {
        let mut net = Net::fresh();
        net.associate(&["a".into(), "b".into()], &["c".into()]);
        net.associate(&["a".into(), "b".into()], &[]);
        assert!(net.link("b", "a") > 0.4);
        assert_eq!(net.link("a", "c"), 0.0);
        net.observe("rust async runtimes");
        let restored = Net::decode(&net.encode().unwrap()).unwrap();
        assert_eq!(restored.link("a", "b"), net.link("a", "b"));
        assert_eq!(restored.embed("tokio"), net.embed("tokio"));
    }

    #[test]
    fn replies_that_use_a_memory_are_detected() {
        let memory = Memory {
            id: "1".into(),
            title: "Cat".into(),
            text: "The user's cat is called Pamuk and is eight years old".into(),
            source: "Chat".into(),
            created_at: chrono::Utc::now(),
            scope: Default::default(),
            session_id: None,
            run: None,
        };
        assert!(used_in("Since Pamuk is eight years old, a softer food suits your cat.", &memory));
        assert!(!used_in("Here is a recipe for bread.", &memory));
    }
}
