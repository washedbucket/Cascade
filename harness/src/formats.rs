//! Reading less common files as text: RTF, notebooks, email, and listings and entries of ZIP, TAR and gzip archives,
//! all bounded.

use anyhow::{Result, ensure};
use std::io::Read;

pub const MAX_INNER_BYTES: u64 = 8 << 20;
const MAX_UNPACKED: u64 = 256 << 20;
const MAX_LISTED: usize = 400;
const MAX_INNER_FILES: usize = 40;
const MAX_STRINGS: usize = 4000;

const CP1252: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2c6}', '\u{2030}',
    '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}',
    '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}',
    '\u{17e}', '\u{178}',
];

fn windows_1252(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if (0x80..0xa0).contains(&b) { CP1252[(b - 0x80) as usize] } else { b as char }).collect()
}

fn utf16(bytes: &[u8], big: bool) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
        .collect();
    String::from_utf16_lossy(&units)
}

pub fn decode_text(bytes: &[u8]) -> Option<(String, Option<&'static str>)> {
    if let Some(rest) = bytes.strip_prefix(b"\xef\xbb\xbf") {
        return Some((String::from_utf8_lossy(rest).into_owned(), None));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xff\xfe") {
        return Some((utf16(rest, false), Some("UTF-16")));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xfe\xff") {
        return Some((utf16(rest, true), Some("UTF-16")));
    }
    let head = &bytes[..bytes.len().min(8192)];
    let zeros = head.iter().filter(|b| **b == 0).count();
    if zeros > 0 {
        let odd = head.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
        let even = head.iter().step_by(2).filter(|b| **b == 0).count();
        if head.len() >= 16 && odd * 10 >= head.len() * 4 && even * 20 < head.len() {
            return Some((utf16(bytes, false), Some("UTF-16")));
        }
        if head.len() >= 16 && even * 10 >= head.len() * 4 && odd * 20 < head.len() {
            return Some((utf16(bytes, true), Some("UTF-16")));
        }
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some((text.to_string(), None)),
        Err(e) if e.valid_up_to() + 4 >= bytes.len() => Some((String::from_utf8_lossy(bytes).into_owned(), None)),
        Err(_) => {
            let control = head.iter().filter(|b| **b < 9 || (**b > 13 && **b < 32)).count();
            (control * 100 < head.len().max(1)).then(|| (windows_1252(bytes), Some("Windows-1252")))
        }
    }
}

pub fn rtf(text: &str) -> String {
    let mut out = String::new();
    let mut skip_depth: Option<usize> = None;
    let mut depth = 0usize;
    let mut uc_skip = 1usize;
    let mut pending_skip = 0usize;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => {
                depth += 1;
                if i + 2 < chars.len() && chars[i + 1] == '\\' && chars[i + 2] == '*' && skip_depth.is_none() {
                    skip_depth = Some(depth);
                }
                i += 1;
            }
            '}' => {
                if skip_depth == Some(depth) {
                    skip_depth = None;
                }
                depth = depth.saturating_sub(1);
                i += 1;
            }
            '\\' => {
                i += 1;
                let Some(&next) = chars.get(i) else { break };
                if next == '\'' {
                    let hex: String = chars.iter().skip(i + 1).take(2).collect();
                    if skip_depth.is_none()
                        && pending_skip == 0
                        && let Ok(b) = u8::from_str_radix(&hex, 16)
                    {
                        out.push_str(&windows_1252(&[b]));
                    }
                    pending_skip = pending_skip.saturating_sub(1);
                    i += 3;
                    continue;
                }
                if !next.is_ascii_alphabetic() {
                    if skip_depth.is_none() && matches!(next, '\\' | '{' | '}') {
                        out.push(next);
                    } else if skip_depth.is_none() && next == '~' {
                        out.push(' ');
                    }
                    i += 1;
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let num_start = i;
                if i < chars.len() && (chars[i] == '-' || chars[i].is_ascii_digit()) {
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let number: Option<i32> = chars[num_start..i].iter().collect::<String>().parse().ok();
                if i < chars.len() && chars[i] == ' ' {
                    i += 1;
                }
                if matches!(
                    word.as_str(),
                    "fonttbl"
                        | "colortbl"
                        | "stylesheet"
                        | "info"
                        | "pict"
                        | "header"
                        | "footer"
                        | "themedata"
                        | "datastore"
                        | "latentstyles"
                        | "listtable"
                        | "listoverridetable"
                        | "rsidtbl"
                        | "xmlnstbl"
                        | "generator"
                ) && skip_depth.is_none()
                {
                    skip_depth = Some(depth);
                }
                if skip_depth.is_some() {
                    continue;
                }
                match word.as_str() {
                    "par" | "line" | "row" | "sect" | "page" => out.push('\n'),
                    "tab" | "cell" => out.push('\t'),
                    "uc" => uc_skip = number.unwrap_or(1).max(0) as usize,
                    "u" => {
                        let code = number.unwrap_or(0);
                        let code = if code < 0 { code + 65536 } else { code } as u32;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                        pending_skip = uc_skip;
                    }
                    "emdash" => out.push('\u{2014}'),
                    "endash" => out.push('\u{2013}'),
                    "bullet" => out.push('\u{2022}'),
                    "lquote" => out.push('\u{2018}'),
                    "rquote" => out.push('\u{2019}'),
                    "ldblquote" => out.push('\u{201c}'),
                    "rdblquote" => out.push('\u{201d}'),
                    _ => {}
                }
            }
            '\r' | '\n' => i += 1,
            _ => {
                if skip_depth.is_none() {
                    if pending_skip > 0 {
                        pending_skip -= 1;
                    } else {
                        out.push(c);
                    }
                }
                i += 1;
            }
        }
    }
    out
}

pub fn notebook(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let cells = value["cells"].as_array()?;
    let join = |v: &serde_json::Value| match v {
        serde_json::Value::Array(parts) => parts.iter().filter_map(|p| p.as_str()).collect::<String>(),
        serde_json::Value::String(s) => s.clone(),
        _ => String::new(),
    };
    let language = value["metadata"]["kernelspec"]["language"]
        .as_str()
        .or(value["metadata"]["language_info"]["name"].as_str())
        .unwrap_or("python");
    let mut out = String::new();
    for (i, cell) in cells.iter().enumerate() {
        let source = join(&cell["source"]);
        match cell["cell_type"].as_str().unwrap_or("") {
            "code" => {
                out.push_str(&format!(
                    "In [{}]:\n```{language}\n{}\n```\n",
                    cell["execution_count"].as_u64().map(|n| n.to_string()).unwrap_or_else(|| (i + 1).to_string()),
                    source.trim_end()
                ));
                for output in cell["outputs"].as_array().into_iter().flatten() {
                    let text = if output["text"].is_null() {
                        join(&output["data"]["text/plain"])
                    } else {
                        join(&output["text"])
                    };
                    let text = if text.is_empty() {
                        output["evalue"]
                            .as_str()
                            .map(|e| format!("{}: {e}", output["ename"].as_str().unwrap_or("Error")))
                            .unwrap_or_default()
                    } else {
                        text
                    };
                    if !text.trim().is_empty() {
                        out.push_str(&format!("Out:\n{}\n", text.trim_end().chars().take(4000).collect::<String>()));
                    }
                    if !output["data"]["image/png"].is_null() {
                        out.push_str("Out: [a picture]\n");
                    }
                }
            }
            _ => out.push_str(&format!("{}\n", source.trim_end())),
        }
        out.push('\n');
    }
    Some(out)
}

fn quoted_printable(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            if bytes.get(i + 1) == Some(&b'\r') && bytes.get(i + 2) == Some(&b'\n') {
                i += 3;
                continue;
            }
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            if let Some(hex) = bytes
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(hex);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn header_value(head: &str, name: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for line in head.lines() {
        if let Some(value) = found.as_mut() {
            if line.starts_with([' ', '\t']) {
                value.push(' ');
                value.push_str(line.trim());
                continue;
            }
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case(name)
        {
            found = Some(value.trim().to_string());
        }
    }
    found.map(|v| decode_words(&v))
}

fn decode_words(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("=?") {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let parts: Vec<&str> = tail.splitn(3, '?').collect();
        if parts.len() == 3
            && let Some(end) = parts[2].find("?=")
        {
            let data = &parts[2][..end];
            let bytes = if parts[1].eq_ignore_ascii_case("b") {
                crate::api::base64_decode(data).unwrap_or_default()
            } else {
                quoted_printable(&data.replace('_', " "))
            };
            out.push_str(&decode_text(&bytes).map(|(t, _)| t).unwrap_or_default());
            rest = &parts[2][end + 2..];
            continue;
        }
        out.push_str("=?");
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn split_message(raw: &str) -> (&str, &str) {
    raw.split_once("\r\n\r\n").or_else(|| raw.split_once("\n\n")).unwrap_or((raw, ""))
}

fn part_text(head: &str, body: &str, out: &mut String, attachments: &mut Vec<String>, depth: usize) {
    let kind = header_value(head, "Content-Type").unwrap_or_else(|| "text/plain".into());
    let lower = kind.to_ascii_lowercase();
    let encoding = header_value(head, "Content-Transfer-Encoding").unwrap_or_default().to_ascii_lowercase();
    let disposition = header_value(head, "Content-Disposition").unwrap_or_default();
    if lower.starts_with("multipart/") && depth < 6 {
        let Some(boundary) = kind
            .split(';')
            .find_map(|p| p.trim().strip_prefix("boundary=").or_else(|| p.trim().strip_prefix("BOUNDARY=")))
            .map(|b| b.trim_matches('"').to_string())
        else {
            return;
        };
        let marker = format!("--{boundary}");
        let alternative = lower.starts_with("multipart/alternative");
        let mut chosen = false;
        for section in body.split(&marker).skip(1) {
            if section.starts_with("--") {
                break;
            }
            let section = section.trim_start_matches(['\r', '\n']);
            let (h, b) = split_message(section);
            let is_plain = header_value(h, "Content-Type")
                .unwrap_or_else(|| "text/plain".into())
                .to_ascii_lowercase()
                .starts_with("text/plain");
            if alternative && chosen {
                continue;
            }
            if alternative
                && !is_plain
                && body.split(&marker).any(|s| {
                    split_message(s.trim_start_matches(['\r', '\n'])).0.to_ascii_lowercase().contains("text/plain")
                })
            {
                continue;
            }
            part_text(h, b, out, attachments, depth + 1);
            chosen = alternative;
        }
        return;
    }
    let name = kind
        .split(';')
        .chain(disposition.split(';'))
        .find_map(|p| p.trim().strip_prefix("name=").or_else(|| p.trim().strip_prefix("filename=")))
        .map(|n| n.trim_matches('"').to_string());
    if disposition.to_ascii_lowercase().starts_with("attachment")
        || (!lower.starts_with("text/") && !lower.starts_with("message/"))
    {
        attachments.push(format!(
            "{} ({})",
            name.unwrap_or_else(|| "unnamed".into()),
            kind.split(';').next().unwrap_or("").trim()
        ));
        return;
    }
    let bytes = match encoding.as_str() {
        "base64" => crate::api::base64_decode(&body.split_whitespace().collect::<String>()).unwrap_or_default(),
        "quoted-printable" => quoted_printable(body),
        _ => body.as_bytes().to_vec(),
    };
    let text = decode_text(&bytes).map(|(t, _)| t).unwrap_or_default();
    if lower.starts_with("text/html") {
        let mut warnings = Vec::new();
        out.push_str(&crate::documents::html_to_text(&text, &mut warnings));
    } else {
        out.push_str(&text);
    }
    out.push('\n');
}

pub fn email(raw: &str) -> String {
    let (head, body) = split_message(raw);
    let mut out = String::new();
    for field in ["From", "To", "Cc", "Date", "Subject"] {
        if let Some(value) = header_value(head, field) {
            out.push_str(&format!("{field}: {value}\n"));
        }
    }
    out.push('\n');
    let mut attachments = Vec::new();
    part_text(head, body, &mut out, &mut attachments, 0);
    if !attachments.is_empty() {
        out.push_str(&format!("\nAttachments: {}\n", attachments.join(", ")));
    }
    out
}

pub fn looks_like_email(text: &str) -> bool {
    let head = split_message(text).0;
    ["From:", "Subject:", "Date:", "Message-ID:", "MIME-Version:"]
        .iter()
        .filter(|h| head.lines().any(|l| l.len() >= h.len() && l[..h.len()].eq_ignore_ascii_case(h)))
        .count()
        >= 2
}

pub struct Entry {
    pub name: String,
    pub size: u64,
    pub data: Option<Vec<u8>>,
}

fn wanted(name: &str, size: u64) -> bool {
    let lower = name.to_ascii_lowercase();
    let skip = ["/.git/", "node_modules/", "__macosx/", ".ds_store"].iter().any(|s| lower.contains(s));
    !skip && size > 0 && size <= MAX_INNER_BYTES
}

pub fn zip_entries(bytes: &[u8]) -> Result<Vec<Entry>> {
    let mut archive = extras::zip::Archive::from_bytes(bytes)?;
    ensure!(archive.entries.len() <= 50_000, "the archive has too many files");
    let mut out = Vec::new();
    let mut unpacked = 0u64;
    let mut read = 0usize;
    // Folders and encrypted entries are not listed by the reader.
    for entry in archive.entries.clone() {
        let (name, size) = (entry.name.clone(), entry.size);
        let mut data = None;
        if read < MAX_INNER_FILES && wanted(&name, size) && unpacked + size <= MAX_UNPACKED {
            // A damaged entry is listed without its contents rather than failing the whole archive.
            if let Ok(buffer) = archive.read(&entry, MAX_INNER_BYTES) {
                unpacked += buffer.len() as u64;
                read += 1;
                data = Some(buffer);
            }
        }
        out.push(Entry { name, size, data });
    }
    Ok(out)
}

pub fn tar_entries(bytes: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut at = 0usize;
    let mut read = 0usize;
    let mut long_name: Option<String> = None;
    while at + 512 <= bytes.len() {
        let header = &bytes[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let field = |range: std::ops::Range<usize>| {
            String::from_utf8_lossy(&header[range]).trim_end_matches('\0').trim().to_string()
        };
        let size = u64::from_str_radix(&field(124..136), 8).unwrap_or(0);
        let kind = header[156];
        let prefix = field(345..500);
        let base = field(0..100);
        let name =
            long_name.take().unwrap_or_else(|| if prefix.is_empty() { base } else { format!("{prefix}/{base}") });
        let start = at + 512;
        let end = start.saturating_add(size as usize).min(bytes.len());
        if kind == b'L' {
            long_name = Some(String::from_utf8_lossy(&bytes[start..end]).trim_end_matches('\0').to_string());
        } else if kind == b'0' || kind == 0 {
            let data = (read < MAX_INNER_FILES && wanted(&name, size)).then(|| {
                read += 1;
                bytes[start..end].to_vec()
            });
            out.push(Entry { name, size, data });
        }
        at = start + (size as usize).div_ceil(512) * 512;
    }
    out
}

pub fn gunzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    extras::flate::read::MultiGzDecoder::new(bytes).take(MAX_UNPACKED + 1).read_to_end(&mut out)?;
    ensure!(out.len() as u64 <= MAX_UNPACKED, "the file unpacks to more than {} MiB", MAX_UNPACKED >> 20);
    Ok(out)
}

pub fn is_tar(bytes: &[u8]) -> bool {
    bytes.len() >= 512 && &bytes[257..262] == b"ustar"
}

pub fn listing(entries: &[Entry]) -> String {
    let total: u64 = entries.iter().map(|e| e.size).sum();
    let mut out = format!("{} files, {:.1} MB unpacked\n", entries.len(), total as f64 / 1_048_576.0);
    for entry in entries.iter().take(MAX_LISTED) {
        out.push_str(&format!("{}  ({} bytes)\n", entry.name, entry.size));
    }
    if entries.len() > MAX_LISTED {
        out.push_str(&format!("... and {} more\n", entries.len() - MAX_LISTED));
    }
    out
}

fn u32_be(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_be(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn find_box<'a>(bytes: &'a [u8], name: &[u8; 4], depth: usize) -> Option<&'a [u8]> {
    let mut at = 0usize;
    while at + 8 <= bytes.len() {
        let size = u32_be(bytes, at)? as usize;
        let kind = &bytes[at + 4..at + 8];
        let (header, size) = match size {
            1 => (16, u64_be(bytes, at + 8)? as usize),
            0 => (8, bytes.len() - at),
            s => (8, s),
        };
        if size < header || at + size > bytes.len() {
            return None;
        }
        let content = &bytes[at + header..at + size];
        if kind == name {
            return Some(content);
        }
        if depth > 0
            && matches!(kind, b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"udta")
            && let Some(found) = find_box(content, name, depth - 1)
        {
            return Some(found);
        }
        at += size;
    }
    None
}

fn mp4_info(bytes: &[u8]) -> String {
    let mut out = String::new();
    if let Some(ftyp) = find_box(bytes, b"ftyp", 0) {
        out.push_str(&format!("brand {}\n", String::from_utf8_lossy(&ftyp[..4.min(ftyp.len())])));
    }
    if let Some(mvhd) = find_box(bytes, b"mvhd", 2) {
        let (scale, duration) = if mvhd.first() == Some(&1) {
            (u32_be(mvhd, 20).unwrap_or(0) as f64, u64_be(mvhd, 24).unwrap_or(0) as f64)
        } else {
            (u32_be(mvhd, 12).unwrap_or(0) as f64, u32_be(mvhd, 16).unwrap_or(0) as f64)
        };
        if scale > 0.0 {
            out.push_str(&format!("duration {:.1} s\n", duration / scale));
        }
    }
    if let Some(tkhd) = find_box(bytes, b"tkhd", 2)
        && tkhd.len() >= 84
    {
        let w = u32_be(tkhd, tkhd.len() - 8).unwrap_or(0) >> 16;
        let h = u32_be(tkhd, tkhd.len() - 4).unwrap_or(0) >> 16;
        if w > 0 && h > 0 {
            out.push_str(&format!("picture {w}×{h}\n"));
        }
    }
    out
}

fn id3_tags(bytes: &[u8]) -> String {
    if bytes.len() < 10 || &bytes[..3] != b"ID3" {
        return String::new();
    }
    let size = bytes[6..10].iter().fold(0usize, |acc, b| (acc << 7) | (*b as usize & 0x7f));
    let version = bytes[3];
    let tags = &bytes[10..(10 + size).min(bytes.len())];
    let mut out = String::new();
    let mut at = 0;
    while at + 10 <= tags.len() {
        let id = &tags[at..at + 4];
        if id[0] == 0 {
            break;
        }
        let len = if version >= 4 {
            tags[at + 4..at + 8].iter().fold(0usize, |acc, b| (acc << 7) | (*b as usize & 0x7f))
        } else {
            u32_be(tags, at + 4).unwrap_or(0) as usize
        };
        let body = &tags[(at + 10).min(tags.len())..(at + 10 + len).min(tags.len())];
        let label = match id {
            b"TIT2" => Some("title"),
            b"TPE1" => Some("artist"),
            b"TALB" => Some("album"),
            b"TYER" | b"TDRC" => Some("year"),
            b"TCON" => Some("genre"),
            _ => None,
        };
        if let (Some(label), Some((&encoding, text))) = (label, body.split_first()) {
            let value = match encoding {
                1 | 2 => decode_text(text).map(|(t, _)| t).unwrap_or_default(),
                _ => String::from_utf8_lossy(text).into_owned(),
            };
            out.push_str(&format!("{label}: {}\n", value.trim_matches('\0').trim()));
        }
        at += 10 + len;
    }
    out
}

pub fn media_info(bytes: &[u8], extension: &str) -> Option<(bool, String)> {
    let riff = bytes.len() > 12 && &bytes[..4] == b"RIFF";
    if riff && &bytes[8..12] == b"WAVE" {
        let audio = crate::media::read_wav(bytes).ok();
        let detail = audio.map(|a| format!("{:.1} s of sound", a.seconds())).unwrap_or_default();
        return Some((true, format!("WAV audio\n{detail}\n")));
    }
    if bytes.starts_with(b"ID3")
        || (bytes.len() > 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0 && extension == "mp3")
    {
        return Some((true, format!("MP3 audio\n{}", id3_tags(bytes))));
    }
    if bytes.starts_with(b"fLaC") && bytes.len() > 26 {
        let s = &bytes[18..26];
        let rate = ((s[0] as u32) << 12) | ((s[1] as u32) << 4) | ((s[2] as u32) >> 4);
        let total = (((s[3] & 0x0f) as u64) << 32) | u32::from_be_bytes([s[4], s[5], s[6], s[7]]) as u64;
        let seconds = if rate > 0 { total as f64 / rate as f64 } else { 0.0 };
        return Some((true, format!("FLAC audio\n{seconds:.1} s at {rate} Hz\n")));
    }
    if bytes.starts_with(b"OggS") {
        return Some((true, "Ogg audio\n".into()));
    }
    if bytes.len() > 12 && &bytes[4..8] == b"ftyp" {
        let audio = matches!(extension, "m4a" | "aac" | "m4b");
        return Some((audio, format!("{}\n{}", if audio { "MPEG-4 audio" } else { "MPEG-4 video" }, mp4_info(bytes))));
    }
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some((false, "WebM or Matroska video\n".into()));
    }
    if riff && &bytes[8..12] == b"AVI " {
        return Some((false, "AVI video\n".into()));
    }
    None
}

fn bounds_text(min: [f32; 3], max: [f32; 3]) -> String {
    format!(
        "size {:.3} × {:.3} × {:.3} (x × y × z), from ({:.3}, {:.3}, {:.3}) to ({:.3}, {:.3}, {:.3})\n",
        max[0] - min[0],
        max[1] - min[1],
        max[2] - min[2],
        min[0],
        min[1],
        min[2],
        max[0],
        max[1],
        max[2]
    )
}

fn grow(min: &mut [f32; 3], max: &mut [f32; 3], p: [f32; 3]) {
    for d in 0..3 {
        if p[d].is_finite() {
            min[d] = min[d].min(p[d]);
            max[d] = max[d].max(p[d]);
        }
    }
}

pub fn model_info(bytes: &[u8], extension: &str) -> Option<String> {
    if bytes.starts_with(b"glTF") {
        return Some(format!(
            "glTF binary 3D model\n{}",
            crate::rigging::inspect(bytes).unwrap_or_else(|e| format!("the model could not be measured: {e}"))
        ));
    }
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    match extension {
        "stl" => {
            let ascii = bytes.starts_with(b"solid") && bytes.windows(5).take(4096).any(|w| w == b"facet");
            if ascii {
                let text = String::from_utf8_lossy(bytes);
                let mut facets = 0;
                for line in text.lines() {
                    let line = line.trim();
                    if line.starts_with("facet") {
                        facets += 1;
                    } else if let Some(rest) = line.strip_prefix("vertex") {
                        let v: Vec<f32> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        if v.len() == 3 {
                            grow(&mut min, &mut max, [v[0], v[1], v[2]]);
                        }
                    }
                }
                return Some(format!("STL 3D model (text)\n{facets} triangles\n{}", bounds_text(min, max)));
            }
            ensure_len(bytes, 84)?;
            let count = u32::from_le_bytes(bytes[80..84].try_into().ok()?) as usize;
            for t in 0..count.min((bytes.len() - 84) / 50) {
                let at = 84 + t * 50 + 12;
                for v in 0..3 {
                    let p = [0, 1, 2].map(|d| {
                        f32::from_le_bytes(
                            bytes[at + v * 12 + d * 4..at + v * 12 + d * 4 + 4].try_into().unwrap_or([0; 4]),
                        )
                    });
                    grow(&mut min, &mut max, p);
                }
            }
            Some(format!("STL 3D model\n{count} triangles\n{}", bounds_text(min, max)))
        }
        "obj" => {
            let text = String::from_utf8_lossy(bytes);
            let (mut vertices, mut faces, mut normals, mut uvs) = (0, 0, 0, 0);
            let mut groups = Vec::new();
            let mut materials = Vec::new();
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                match parts.next() {
                    Some("v") => {
                        vertices += 1;
                        let v: Vec<f32> = parts.take(3).filter_map(|x| x.parse().ok()).collect();
                        if v.len() == 3 {
                            grow(&mut min, &mut max, [v[0], v[1], v[2]]);
                        }
                    }
                    Some("f") => faces += 1,
                    Some("vn") => normals += 1,
                    Some("vt") => uvs += 1,
                    Some("o") | Some("g") => groups.extend(parts.next().map(str::to_string)),
                    Some("usemtl") => materials.extend(parts.next().map(str::to_string)),
                    _ => {}
                }
            }
            groups.dedup();
            materials.sort();
            materials.dedup();
            Some(format!(
                "OBJ 3D model\n{vertices} vertices, {faces} faces, {normals} normals, {uvs} texture coordinates\n{}parts: {}\nmaterials: {}\n",
                bounds_text(min, max),
                groups.iter().take(40).cloned().collect::<Vec<_>>().join(", "),
                materials.iter().take(40).cloned().collect::<Vec<_>>().join(", ")
            ))
        }
        "ply" => {
            let end = bytes.windows(10).position(|w| w == b"end_header")?;
            Some(format!(
                "PLY 3D model\n{}\n",
                String::from_utf8_lossy(&bytes[..end])
                    .lines()
                    .filter(|l| l.starts_with("element") || l.starts_with("format") || l.starts_with("comment"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ))
        }
        "gltf" => Some("glTF 3D model (JSON); its text follows\n".into()),
        "fbx" | "blend" | "3ds" | "dae" | "usdz" | "usd" => Some(format!(
            "{} 3D file; Cascade reads GLB, glTF, OBJ, STL and PLY models, so export it to GLB to look inside\n",
            extension.to_ascii_uppercase()
        )),
        _ => None,
    }
}

fn ensure_len(bytes: &[u8], n: usize) -> Option<()> {
    (bytes.len() >= n).then_some(())
}

pub fn strings(bytes: &[u8], min: usize) -> String {
    let mut out = String::new();
    let mut run = String::new();
    for &b in bytes {
        if (32..127).contains(&b) || b == b'\t' {
            run.push(b as char);
            continue;
        }
        if run.len() >= min {
            out.push_str(&run);
            out.push('\n');
            if out.len() > MAX_STRINGS * 4 {
                break;
            }
        }
        run.clear();
    }
    if run.len() >= min {
        out.push_str(&run);
    }
    out
}

pub fn legacy_office(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut run: Vec<u16> = Vec::new();
    for pair in bytes.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([pair[0], pair[1]]);
        let ch = char::from_u32(unit as u32);
        if ch.is_some_and(|c| !c.is_control() || c == '\r' || c == '\t')
            && unit != 0
            && !(0xd800..0xe000).contains(&unit)
        {
            run.push(unit);
            continue;
        }
        if run.len() >= 8 {
            let text = String::from_utf16_lossy(&run);
            if text.chars().filter(|c| c.is_alphabetic()).count() * 2 >= text.chars().count() {
                out.push_str(&text.replace('\r', "\n"));
                out.push('\n');
            }
        }
        run.clear();
    }
    if out.trim().len() < 40 {
        out = strings(bytes, 8);
    }
    out
}

pub fn sqlite_schema(bytes: &[u8]) -> String {
    let page = match u16::from_be_bytes([bytes[16], bytes[17]]) {
        1 => 65536,
        n => n as usize,
    };
    let head = &bytes[..bytes.len().min(page.max(4096) * 4)];
    let text = String::from_utf8_lossy(head);
    let mut out = format!("SQLite database, {} pages of {page} bytes\n", bytes.len() / page.max(1));
    for keyword in ["CREATE TABLE", "CREATE VIEW", "CREATE INDEX"] {
        let mut rest: &str = &text;
        while let Some(at) = rest.find(keyword) {
            let statement: String = rest[at..]
                .chars()
                .take_while(|c| *c != '\0' && (!c.is_control() || *c == '\n' || *c == '\t'))
                .take(800)
                .collect();
            out.push_str(statement.trim());
            out.push('\n');
            rest = &rest[at + keyword.len()..];
        }
    }
    out
}

pub fn binary_summary(name: &str, bytes: &[u8]) -> String {
    let kind = crate::browser::sniff(bytes)
        .map(|s| s.kind)
        .or_else(|| image::guess_format(bytes).ok().map(|_| "picture"))
        .unwrap_or("binary file");
    let text = strings(&bytes[..bytes.len().min(4 << 20)], 6);
    let sample: String = text.chars().take(6000).collect();
    format!(
        "{name} is a {kind} of {} bytes that Cascade cannot turn into text. Readable strings found inside:\n{sample}",
        bytes.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rtf_text() {
        let text = rtf(r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0 Hello \b world\b0\par Caf\'e9 \u8364?}");
        assert!(text.contains("Hello world"));
        assert!(text.contains("Café"));
        assert!(text.contains('€'));
        assert!(!text.contains("Arial"));
    }

    #[test]
    fn reads_multipart_email() {
        let raw = "From: A <a@example.com>\r\nSubject: =?UTF-8?B?SGVsbG8=?=\r\nContent-Type: multipart/mixed; boundary=\"x\"\r\n\r\n--x\r\nContent-Type: text/plain\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nCaf=C3=A9 time\r\n--x\r\nContent-Type: application/pdf; name=\"a.pdf\"\r\n\r\nJVBER\r\n--x--\r\n";
        let text = email(raw);
        assert!(text.contains("Subject: Hello"));
        assert!(text.contains("Café time"));
        assert!(text.contains("a.pdf"));
    }

    #[test]
    fn decodes_utf16_and_windows_1252() {
        let utf16: Vec<u8> =
            [0xff, 0xfe].into_iter().chain("hi".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode_text(&utf16).unwrap().0, "hi");
        assert_eq!(
            decode_text(b"caf\xe9 au lait, na\xefve r\xe9sum\xe9 text here").unwrap().0,
            "café au lait, naïve résumé text here"
        );
    }
}
