//! Secret leak checks: finds credential shapes and the user's own secret values in outgoing text and redacts them, and
//! fingerprints private text so repeats are recognized.

use std::collections::HashSet;

const PREFIXES: [(&str, usize, &str); 16] = [
    ("sk-ant-", 24, "Anthropic key"),
    ("sk-proj-", 24, "OpenAI key"),
    ("sk-", 32, "API key"),
    ("sk_live_", 16, "Stripe key"),
    ("rk_live_", 16, "Stripe key"),
    ("ghp_", 30, "GitHub token"),
    ("gho_", 30, "GitHub token"),
    ("ghu_", 30, "GitHub token"),
    ("ghs_", 30, "GitHub token"),
    ("ghr_", 30, "GitHub token"),
    ("github_pat_", 30, "GitHub token"),
    ("glpat-", 20, "GitLab token"),
    ("hf_", 30, "Hugging Face token"),
    ("AIza", 35, "Google key"),
    ("xoxb-", 20, "Slack token"),
    ("xoxp-", 20, "Slack token"),
];

pub const HIGH_ENTROPY: &str = "high-entropy token";
const SECRET_NAMES: [&str; 8] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL", "AUTH", "COOKIE"];
const MIN_ENVIRONMENT_SECRET: usize = 8;
const ENTROPY_RUN: usize = 32;
const ENTROPY_BITS: f64 = 4.2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
}

pub struct Scanner {
    environment: Vec<String>,
}

impl Scanner {
    pub fn from_environment() -> Self {
        let mut environment: Vec<String> = std::env::vars()
            .filter(|(name, value)| {
                let upper = name.to_ascii_uppercase();
                SECRET_NAMES.iter().any(|marker| upper.contains(marker)) && value.trim().len() >= MIN_ENVIRONMENT_SECRET
            })
            .map(|(_, value)| value.trim().to_string())
            .collect();
        environment.sort_unstable_by_key(|value| std::cmp::Reverse(value.len()));
        environment.dedup();
        Self { environment }
    }

    pub fn for_workspace(workspace: &std::path::Path) -> Self {
        let mut scanner = Self::from_environment();
        scanner.environment.extend(
            crate::api::stored_keys(workspace)
                .into_iter()
                .map(|value| value.trim().to_string())
                .filter(|value| value.len() >= MIN_ENVIRONMENT_SECRET),
        );
        scanner.environment.extend(
            crate::connectors::secrets(workspace)
                .into_iter()
                .map(|value| value.trim().to_string())
                .filter(|value| value.len() >= MIN_ENVIRONMENT_SECRET),
        );
        scanner.environment.sort_unstable_by_key(|value| std::cmp::Reverse(value.len()));
        scanner.environment.dedup();
        scanner
    }

    pub fn with_values(values: Vec<String>) -> Self {
        Self { environment: values.into_iter().filter(|value| value.len() >= MIN_ENVIRONMENT_SECRET).collect() }
    }

    pub fn scan(&self, text: &str) -> Vec<Finding> {
        let mut findings = Vec::new();
        for value in &self.environment {
            let mut from = 0;
            while let Some(position) = text[from..].find(value.as_str()) {
                let start = from + position;
                findings.push(Finding { start, end: start + value.len(), kind: "environment secret" });
                from = start + value.len();
            }
        }
        scan_patterns(text, &mut findings);
        findings.sort_by_key(|finding| (finding.start, std::cmp::Reverse(finding.end)));
        let mut merged: Vec<Finding> = Vec::with_capacity(findings.len());
        for finding in findings {
            match merged.last_mut() {
                Some(last) if finding.start < last.end => last.end = last.end.max(finding.end),
                _ => merged.push(finding),
            }
        }
        merged
    }

    pub fn redact(&self, text: &str) -> (String, usize) {
        let findings = self.scan(text);
        if findings.is_empty() {
            return (text.to_string(), 0);
        }
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0;
        for finding in &findings {
            out.push_str(&text[cursor..finding.start]);
            out.push_str("[redacted ");
            out.push_str(finding.kind);
            out.push(']');
            cursor = finding.end;
        }
        out.push_str(&text[cursor..]);
        (out, findings.len())
    }
}

fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'+' | b'/' | b'=' | b'.')
}

fn scan_patterns(text: &str, findings: &mut Vec<Finding>) {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'-'
            && let Some(end) = private_key_block(text, index)
        {
            findings.push(Finding { start: index, end, kind: "private key" });
            index = end;
            continue;
        }
        if !token_byte(bytes[index]) {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < bytes.len() && token_byte(bytes[end]) {
            end += 1;
        }
        let run = &text[index..end];
        let mut cursor = 0;
        while cursor < run.len() {
            match classify(&run[cursor..]) {
                Some((from, to, kind)) => {
                    findings.push(Finding { start: index + cursor + from, end: index + cursor + to, kind });
                    cursor += to.max(1);
                }
                None => break,
            }
        }
        index = end;
    }
}

fn classify(run: &str) -> Option<(usize, usize, &'static str)> {
    let mut offset = 0;
    for segment in run.split(['/', '=', '+']) {
        let found = classify_segment(segment);
        if let Some((start, end, kind)) = found {
            return Some((offset + start, offset + end, kind));
        }
        offset += segment.len() + 1;
    }
    None
}

fn classify_segment(segment: &str) -> Option<(usize, usize, &'static str)> {
    for (prefix, minimum, kind) in PREFIXES {
        if let Some(rest) = segment.strip_prefix(prefix)
            && rest.len() >= minimum
        {
            return Some((0, segment.len(), kind));
        }
    }
    if segment.len() >= 20
        && segment.starts_with("AKIA")
        && segment[4..].bytes().take(16).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Some((0, segment.len(), "AWS key"));
    }
    if segment.starts_with("eyJ") {
        let parts: Vec<&str> = segment.split('.').collect();
        if parts.len() == 3 && parts[0].len() >= 10 && parts[1].len() >= 10 && parts[1].starts_with("eyJ") {
            return Some((0, segment.len(), "JSON web token"));
        }
    }
    let mut offset = 0;
    for part in segment.split('.') {
        if part.len() >= ENTROPY_RUN && looks_random(part) {
            return Some((offset, offset + part.len(), HIGH_ENTROPY));
        }
        offset += part.len() + 1;
    }
    None
}

fn looks_random(run: &str) -> bool {
    let bytes = run.as_bytes();
    let upper = bytes.iter().any(u8::is_ascii_uppercase);
    let lower = bytes.iter().any(u8::is_ascii_lowercase);
    let digit = bytes.iter().any(u8::is_ascii_digit);
    if !(upper && lower && digit) {
        return false;
    }
    let separators = bytes.iter().filter(|b| matches!(**b, b'/' | b'-' | b'.')).count();
    if separators * 8 > bytes.len() {
        return false;
    }
    let mut counts = [0u32; 256];
    for byte in bytes {
        counts[*byte as usize] += 1;
    }
    let length = bytes.len() as f64;
    let entropy: f64 = counts
        .iter()
        .filter(|count| **count > 0)
        .map(|count| {
            let p = *count as f64 / length;
            -p * p.log2()
        })
        .sum();
    entropy >= ENTROPY_BITS
}

fn private_key_block(text: &str, index: usize) -> Option<usize> {
    let rest = &text[index..];
    if !rest.starts_with("-----BEGIN ") {
        return None;
    }
    let header_end = rest.find("-----\n").or_else(|| rest[11..].find("-----").map(|x| x + 11))?;
    if !rest[..header_end].contains("PRIVATE KEY") {
        return None;
    }
    let end = rest
        .find("-----END ")
        .map(|x| rest[x..].find("KEY-----").map(|y| x + y + 8).unwrap_or(rest.len()))
        .unwrap_or(rest.len());
    Some(index + end)
}

pub fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex =
                    std::str::from_utf8(&bytes[index + 1..index + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(value) => {
                        out.push(value);
                        index += 3;
                    }
                    None => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            other => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

const WINDOW: usize = 32;

pub struct Fingerprints {
    windows: HashSet<u64>,
}

impl Fingerprints {
    pub fn new<'a, I: IntoIterator<Item = &'a str>>(texts: I) -> Self {
        let mut windows = HashSet::new();
        for text in texts {
            let normalized = normalize(text);
            for window in normalized.windows(WINDOW).step_by(4) {
                windows.insert(hash(window));
            }
        }
        Self { windows }
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn overlaps(&self, text: &str) -> bool {
        if self.windows.is_empty() {
            return false;
        }
        let normalized = normalize(text);
        normalized.windows(WINDOW).any(|window| self.windows.contains(&hash(window)))
    }
}

fn normalize(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            let mut buffer = [0u8; 4];
            out.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
        }
    }
    out
}

fn hash(window: &[u8]) -> u64 {
    let mut value = 0xcbf2_9ce4_8422_2325u64;
    for byte in window {
        value ^= *byte as u64;
        value = value.wrapping_mul(0x0100_0000_01b3);
    }
    value
}
