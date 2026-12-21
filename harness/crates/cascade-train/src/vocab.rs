//! A byte-level BPE vocabulary learned from the training text itself, so a model can be trained from nothing but data.
//! It is stored with the same GGUF tokenizer keys as GPT-2 style models, so the engine reads it like any other.

use crate::engine::gguf::Value;
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const SPECIALS: [&str; 3] = ["<|endoftext|>", "<|im_start|>", "<|im_end|>"];
pub const CHATML: &str = "{% for message in messages %}{{'<|im_start|>' + message['role'] + '\n' + message['content'] + '<|im_end|>' + '\n'}}{% endfor %}{% if add_generation_prompt %}{{ '<|im_start|>assistant\n' }}{% endif %}";

fn byte_chars() -> Vec<char> {
    let mut out = vec!['\0'; 256];
    let mut extra = 0u32;
    for b in 0..256u32 {
        let printable = (0x21..=0x7e).contains(&b) || (0xa1..=0xac).contains(&b) || (0xae..=0xff).contains(&b);
        out[b as usize] = if printable {
            char::from_u32(b).unwrap_or('?')
        } else {
            extra += 1;
            char::from_u32(255 + extra).unwrap_or('?')
        };
    }
    out
}

type Pair = (u32, u32);

/// Learns merges until the vocabulary reaches `size` tokens (bytes, merges and the chat specials together).
pub fn learn(texts: &[String], size: usize) -> Result<Vec<(String, Value)>> {
    ensure!(
        (256 + SPECIALS.len()..=65536).contains(&size),
        "the vocabulary must have {} to 65536 tokens",
        256 + SPECIALS.len()
    );
    let pre = crate::engine::pretokenize::Pretokenizer::named(Some("gpt-2"))?;
    let chars = byte_chars();
    let mut tokens: Vec<String> = chars.iter().map(char::to_string).collect();
    let mut counts: HashMap<Vec<u32>, u64> = HashMap::new();
    for text in texts {
        for piece in pre.split(text) {
            *counts.entry(piece.bytes().map(u32::from).collect()).or_default() += 1;
        }
    }
    let mut words: Vec<(Vec<u32>, u64)> = counts.into_iter().filter(|(w, _)| w.len() > 1).collect();
    words.sort_unstable();
    let mut pairs: HashMap<Pair, i64> = HashMap::new();
    let mut holders: HashMap<Pair, HashSet<usize>> = HashMap::new();
    for (index, (word, count)) in words.iter().enumerate() {
        for w in word.windows(2) {
            *pairs.entry((w[0], w[1])).or_default() += *count as i64;
            holders.entry((w[0], w[1])).or_default().insert(index);
        }
    }
    let mut merges: Vec<String> = Vec::new();
    let room = size - SPECIALS.len();
    while tokens.len() < room {
        let Some((&best, _)) =
            pairs.iter().filter(|(_, c)| **c > 1).max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        else {
            break;
        };
        let id = tokens.len() as u32;
        tokens.push(format!("{}{}", tokens[best.0 as usize], tokens[best.1 as usize]));
        merges.push(format!("{} {}", tokens[best.0 as usize], tokens[best.1 as usize]));
        let mut affected: Vec<usize> = holders.remove(&best).map(|s| s.into_iter().collect()).unwrap_or_default();
        affected.sort_unstable();
        pairs.remove(&best);
        for index in affected {
            let (word, count) = &mut words[index];
            let weight = *count as i64;
            for w in word.windows(2) {
                let p = (w[0], w[1]);
                if p != best
                    && let Some(c) = pairs.get_mut(&p)
                {
                    *c -= weight;
                }
            }
            let mut merged = Vec::with_capacity(word.len());
            let mut i = 0;
            while i < word.len() {
                if i + 1 < word.len() && (word[i], word[i + 1]) == best {
                    merged.push(id);
                    i += 2;
                } else {
                    merged.push(word[i]);
                    i += 1;
                }
            }
            *word = merged;
            for w in word.windows(2) {
                let p = (w[0], w[1]);
                *pairs.entry(p).or_default() += weight;
                holders.entry(p).or_default().insert(index);
            }
        }
    }
    let mut kinds: Vec<Value> = vec![Value::I32(1); tokens.len()];
    for special in SPECIALS {
        tokens.push(special.to_string());
        kinds.push(Value::I32(3));
    }
    let id = |t: &str| tokens.iter().position(|x| x == t).unwrap_or(0) as u32;
    let mut keys = BTreeMap::new();
    keys.insert("tokenizer.ggml.model".to_string(), Value::String("gpt2".into()));
    keys.insert("tokenizer.ggml.pre".to_string(), Value::String("gpt-2".into()));
    keys.insert("tokenizer.ggml.eos_token_id".to_string(), Value::U32(id("<|im_end|>")));
    keys.insert("tokenizer.ggml.padding_token_id".to_string(), Value::U32(id("<|endoftext|>")));
    keys.insert("tokenizer.ggml.add_bos_token".to_string(), Value::Bool(false));
    keys.insert("tokenizer.chat_template".to_string(), Value::String(CHATML.into()));
    keys.insert("tokenizer.ggml.merges".to_string(), Value::Array(merges.into_iter().map(Value::String).collect()));
    keys.insert("tokenizer.ggml.token_type".to_string(), Value::Array(kinds));
    keys.insert("tokenizer.ggml.tokens".to_string(), Value::Array(tokens.into_iter().map(Value::String).collect()));
    Ok(keys.into_iter().collect())
}

/// Every string inside a JSON or JSONL dataset (or the whole file for plain text), for learning the vocabulary.
pub fn texts_of(data: &str, jsonl: bool) -> Vec<String> {
    fn walk(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            serde_json::Value::Object(map) => map.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    if !jsonl {
        return vec![data.to_string()];
    }
    let mut out = Vec::new();
    for line in data.lines() {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
            walk(&value, &mut out);
        }
    }
    out.extend(["system", "user", "assistant"].map(String::from));
    out
}
