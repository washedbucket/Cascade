//! Reading documents for the assistant: PDF, Office files, HTML and text become page text and clean images, without
//! running macros, scripts or hidden content.

use crate::formats;
use crate::security::guard::{self, Trust};
use anyhow::{Context, Result, bail, ensure};
use image::{DynamicImage, GrayImage, RgbImage, imageops::FilterType};
use serde::Serialize;
use std::io::{Cursor, Read};
use std::path::Path;

pub const MAX_FILE_BYTES: u64 = 64 << 20;
pub const MAX_TEXT_CHARS: usize = 2_000_000;
pub const MAX_PAGES: usize = 2000;
pub const MAX_IMAGES: usize = 24;
pub const MAX_IMAGE_SIDE: u32 = 1568;
const MAX_ENTRY_BYTES: u64 = 32 << 20;
const MAX_UNPACKED_BYTES: u64 = 256 << 20;
const MAX_PAGE_STREAM: usize = 16 << 20;
const MAX_IMAGE_PIXELS: u64 = 40_000_000;
const MIN_IMAGE_SIDE: u32 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Pdf,
    Word,
    Slides,
    Sheet,
    OpenDocument,
    Epub,
    Html,
    Text,
    Image,
    Rtf,
    Notebook,
    Email,
    Archive,
    Audio,
    Video,
    Model,
    Data,
    Binary,
    Xps,
    Comic,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub number: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Image {
    pub page: Option<usize>,
    pub media_type: &'static str,
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub name: String,
    pub kind: Kind,
    pub pages: Vec<Page>,
    pub images: Vec<Image>,
    pub warnings: Vec<String>,
    pub truncated: bool,
}

impl Document {
    pub fn text(&self) -> String {
        let multi = self.pages.len() > 1;
        let mut out = String::new();
        for page in &self.pages {
            if page.text.trim().is_empty() {
                continue;
            }
            if multi {
                let label = if self.kind == Kind::Slides {
                    "Slide"
                } else if self.kind == Kind::Sheet {
                    "Sheet"
                } else {
                    "Page"
                };
                out.push_str(&format!("\n--- {label} {} ---\n", page.number));
            }
            out.push_str(page.text.trim());
            out.push('\n');
        }
        out.trim().to_string()
    }
}

pub fn read(path: &Path) -> Result<Document> {
    let meta = std::fs::symlink_metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(meta.is_file(), "{} is not a regular file", path.display());
    ensure!(meta.len() <= MAX_FILE_BYTES, "{} is larger than {} MiB", path.display(), MAX_FILE_BYTES >> 20);
    let bytes = std::fs::read(path)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    parse(&name, &bytes)
}

pub fn parse(name: &str, bytes: &[u8]) -> Result<Document> {
    parse_at(name, bytes, 0)
}

pub fn html_to_text(html: &str, warnings: &mut Vec<String>) -> String {
    html_text(html, warnings)
}

const LEGACY_OFFICE: &[&str] = &["doc", "dot", "xls", "xlt", "ppt", "pps", "pot", "msg", "pub", "vsd", "wps"];
const PICTURE_FORMATS: &[image::ImageFormat] = &[
    image::ImageFormat::Png,
    image::ImageFormat::Jpeg,
    image::ImageFormat::Gif,
    image::ImageFormat::WebP,
    image::ImageFormat::Bmp,
    image::ImageFormat::Tiff,
    image::ImageFormat::Ico,
];

fn unpacked(name: &str, entries: Vec<formats::Entry>, depth: usize) -> Document {
    let mut out = Document {
        name: name.into(),
        kind: Kind::Archive,
        pages: Vec::new(),
        images: Vec::new(),
        warnings: Vec::new(),
        truncated: false,
    };
    let mut text = formats::listing(&entries);
    let mut skipped = 0usize;
    for entry in &entries {
        let Some(data) = &entry.data else { continue };
        if depth >= 2 {
            skipped += 1;
            continue;
        }
        match parse_at(&entry.name, data, depth + 1) {
            Ok(inner) => {
                let body = inner.text();
                if !body.trim().is_empty() {
                    text.push_str(&format!(
                        "\n=== {} ===\n{}\n",
                        entry.name,
                        body.chars().take(100_000).collect::<String>()
                    ));
                }
                for image in inner.images {
                    if out.images.len() < MAX_IMAGES {
                        out.images.push(image);
                    }
                }
            }
            Err(_) => skipped += 1,
        }
    }
    if skipped > 0 {
        out.warnings.push(format!("{skipped} files inside were not read"));
    }
    out.pages.push(Page { number: 1, text });
    out
}

fn parse_at(name: &str, bytes: &[u8], depth: usize) -> Result<Document> {
    ensure!(bytes.len() as u64 <= MAX_FILE_BYTES, "{name} is larger than {} MiB", MAX_FILE_BYTES >> 20);
    let lower = name.to_ascii_lowercase();
    let extension = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let outcome = std::panic::catch_unwind(|| {
        let sniffed = crate::browser::sniff(bytes);
        if bytes.starts_with(b"%PDF-") {
            pdf(name, bytes)
        } else if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
            package(name, bytes, extension, depth)
        } else if bytes.starts_with(b"\x1f\x8b") {
            let inner = formats::gunzip(bytes)?;
            if formats::is_tar(&inner) {
                Ok(unpacked(name, formats::tar_entries(&inner), depth))
            } else {
                let stem = name.strip_suffix(".gz").or_else(|| name.strip_suffix(".GZ")).unwrap_or(name);
                ensure!(depth < 3, "{name} is packed too many times");
                parse_at(stem, &inner, depth + 1)
            }
        } else if formats::is_tar(bytes) {
            Ok(unpacked(name, formats::tar_entries(bytes), depth))
        } else if image::guess_format(bytes).is_ok_and(|f| PICTURE_FORMATS.contains(&f)) {
            let image = clean_image(bytes)?.context("the image is too small or too large to read")?;
            Ok(Document {
                name: name.into(),
                kind: Kind::Image,
                pages: Vec::new(),
                images: vec![image],
                warnings: Vec::new(),
                truncated: false,
            })
        } else if bytes.len() > 100 && bytes.starts_with(b"SQLite format 3\0") {
            Ok(single(name, Kind::Data, formats::sqlite_schema(bytes), Vec::new()))
        } else if bytes.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") && LEGACY_OFFICE.contains(&extension) {
            Ok(single(name, Kind::Word, formats::legacy_office(bytes), vec!["this is an older Office file; its text was recovered without formatting and may include stray words".into()]))
        } else if let Some((audio, info)) = formats::media_info(bytes, extension) {
            let note = if audio {
                "the sound itself is not transcribed here; the voice tools can transcribe it"
            } else {
                "the video's pictures and sound are not read here; the video tools can cut frames from it"
            };
            Ok(single(name, if audio { Kind::Audio } else { Kind::Video }, info, vec![note.into()]))
        } else if let Some(info) = formats::model_info(bytes, extension) {
            let text = if matches!(extension, "gltf" | "obj" | "ply") && !bytes.starts_with(b"glTF") {
                format!("{info}\n{}", String::from_utf8_lossy(&bytes[..bytes.len().min(200_000)]))
            } else {
                info
            };
            Ok(single(name, Kind::Model, text, Vec::new()))
        } else if sniffed.as_ref().is_some_and(|s| s.executable && s.extension != "sh") {
            bail!("{name} is a program, not a document")
        } else if let Some((text, encoding)) = formats::decode_text(bytes) {
            let mut warnings: Vec<String> =
                encoding.map(|e| format!("the text was stored as {e}")).into_iter().collect();
            let start = text.trim_start();
            if matches!(extension, "html" | "htm" | "xhtml") || start.to_ascii_lowercase().starts_with("<!doctype html")
            {
                let body = html_text(&text, &mut warnings);
                Ok(single(name, Kind::Html, body, warnings))
            } else if extension == "rtf" || start.starts_with("{\\rtf") {
                Ok(single(name, Kind::Rtf, formats::rtf(&text), warnings))
            } else if extension == "fb2" || start.contains("<FictionBook") {
                // FictionBook: the book's paragraphs, titles and poems; the binary pictures it embeds are skipped.
                let body = text.split("<binary").next().unwrap_or(&text);
                Ok(single(
                    name,
                    Kind::Epub,
                    xml_text(
                        body,
                        &["p", "v", "subtitle", "text-author", "book-title", "author"],
                        &["p", "v", "title", "subtitle", "section", "stanza", "book-title", "author"],
                        &[],
                    ),
                    warnings,
                ))
            } else if extension == "ipynb"
                && let Some(cells) = formats::notebook(&text)
            {
                Ok(single(name, Kind::Notebook, cells, warnings))
            } else if matches!(extension, "eml" | "mht" | "mhtml")
                || (!matches!(extension, "md" | "txt" | "csv" | "json") && formats::looks_like_email(&text))
            {
                Ok(single(name, Kind::Email, formats::email(&text), warnings))
            } else {
                if extension == "svg" {
                    warnings.push("this is the source of an SVG picture".into());
                }
                Ok(single(name, Kind::Text, text, warnings))
            }
        } else {
            Ok(single(
                name,
                Kind::Binary,
                formats::binary_summary(name, bytes),
                vec!["this file type has no text reader; only readable strings were kept".into()],
            ))
        }
    });
    let mut document = match outcome {
        Ok(result) => result?,
        Err(_) => bail!("{name} could not be read safely"),
    };
    finish(&mut document);
    Ok(document)
}

fn single(name: &str, kind: Kind, text: String, warnings: Vec<String>) -> Document {
    Document {
        name: name.into(),
        kind,
        pages: vec![Page { number: 1, text }],
        images: Vec::new(),
        warnings,
        truncated: false,
    }
}

fn finish(document: &mut Document) {
    let mut total = 0usize;
    for page in &mut document.pages {
        page.text = page.text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        let remaining = MAX_TEXT_CHARS.saturating_sub(total);
        if page.text.chars().count() > remaining {
            page.text = page.text.chars().take(remaining).collect();
            document.truncated = true;
        }
        total += page.text.chars().count();
    }
    let inspection = guard::inspect(&document.text(), Trust::Document);
    for finding in &inspection.findings {
        document.warnings.push(format!("possible {} inside the document", finding.threat.label()));
    }
    document.warnings.dedup();
}

fn pdf(name: &str, bytes: &[u8]) -> Result<Document> {
    let doc = lopdf::Document::load_mem(bytes).map_err(|e| anyhow::anyhow!("{name} is not a readable PDF: {e}"))?;
    ensure!(!doc.is_encrypted() || doc.encryption_state.is_some(), "{name} is password protected");
    let pages = doc.get_pages();
    let mut out = Document {
        name: name.into(),
        kind: Kind::Pdf,
        pages: Vec::new(),
        images: Vec::new(),
        warnings: Vec::new(),
        truncated: pages.len() > MAX_PAGES,
    };
    let mut failed = 0usize;
    for (number, id) in pages.iter().take(MAX_PAGES) {
        let text = doc
            .extract_text_chunks_with_limit(&[*number], MAX_PAGE_STREAM)
            .into_iter()
            .filter_map(|c| c.ok())
            .collect::<String>();
        if text.trim().is_empty() {
            failed += 1;
        }
        out.pages.push(Page { number: *number as usize, text });
        if out.images.len() < MAX_IMAGES
            && let Ok(images) = doc.get_page_images(*id)
        {
            for image in images {
                if out.images.len() >= MAX_IMAGES {
                    break;
                }
                if let Some(clean) = pdf_image(&image) {
                    out.images.push(Image { page: Some(*number as usize), ..clean });
                }
            }
        }
    }
    if !out.pages.is_empty() && failed == out.pages.len() {
        out.warnings.push("no text was found; the PDF may be scanned, so a vision model reads its images".into());
    }
    Ok(out)
}

fn pdf_image(image: &lopdf::xobject::PdfImage<'_>) -> Option<Image> {
    let filters = image.filters.clone().unwrap_or_default();
    let (width, height) = (u32::try_from(image.width).ok()?, u32::try_from(image.height).ok()?);
    if width < MIN_IMAGE_SIDE || height < MIN_IMAGE_SIDE || width as u64 * height as u64 > MAX_IMAGE_PIXELS {
        return None;
    }
    match filters.as_slice() {
        [only] if only == "DCTDecode" => clean_image(image.content).ok().flatten(),
        [only] if only == "FlateDecode" => {
            if image.bits_per_component != Some(8) {
                return None;
            }
            let channels = match image.color_space.as_deref() {
                Some("DeviceRGB") => 3,
                Some("DeviceGray") => 1,
                _ => return None,
            };
            let expected = width as usize * height as usize * channels;
            let mut raw = Vec::with_capacity(expected.min(64 << 20));
            extras::flate::read::ZlibDecoder::new(image.content)
                .take(expected as u64 + 1)
                .read_to_end(&mut raw)
                .ok()?;
            if raw.len() != expected {
                return None;
            }
            let picture = if channels == 3 {
                DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, raw)?)
            } else {
                DynamicImage::ImageLuma8(GrayImage::from_raw(width, height, raw)?)
            };
            encode(picture)
        }
        _ => None,
    }
}

fn clean_image(bytes: &[u8]) -> Result<Option<Image>> {
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let (width, height) = reader.into_dimensions()?;
    if width < MIN_IMAGE_SIDE || height < MIN_IMAGE_SIDE {
        return Ok(None);
    }
    ensure!(width as u64 * height as u64 <= MAX_IMAGE_PIXELS, "the image is larger than {MAX_IMAGE_PIXELS} pixels");
    let picture = image::load_from_memory(bytes)?;
    Ok(encode(picture))
}

fn encode(picture: DynamicImage) -> Option<Image> {
    let picture = if picture.width() > MAX_IMAGE_SIDE || picture.height() > MAX_IMAGE_SIDE {
        picture.resize(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE, FilterType::Triangle)
    } else {
        picture
    };
    let picture = DynamicImage::ImageRgb8(picture.to_rgb8());
    let mut data = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 85).encode_image(&picture).ok()?;
    Some(Image { page: None, media_type: "image/jpeg", width: picture.width(), height: picture.height(), data })
}

struct Package<'a> {
    archive: extras::zip::Archive<Cursor<&'a [u8]>>,
    unpacked: u64,
}

impl Package<'_> {
    fn names(&self) -> Vec<String> {
        self.archive.entries.iter().map(|e| e.name.clone()).collect()
    }

    fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let data = self
            .archive
            .read_named(name, MAX_ENTRY_BYTES)
            .with_context(|| format!("{name} inside the file is missing, too large or damaged"))?;
        self.unpacked += data.len() as u64;
        ensure!(self.unpacked <= MAX_UNPACKED_BYTES, "the file unpacks to more than {} MiB", MAX_UNPACKED_BYTES >> 20);
        Ok(data)
    }

    fn text(&mut self, name: &str) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.read(name)?).into_owned())
    }
}

fn numbered(names: &[String], prefix: &str, suffix: &str) -> Vec<(usize, String)> {
    let mut found: Vec<(usize, String)> = names
        .iter()
        .filter_map(|n| {
            n.strip_prefix(prefix)
                .and_then(|r| r.strip_suffix(suffix))
                .and_then(|d| d.parse().ok())
                .map(|i| (i, n.clone()))
        })
        .collect();
    found.sort();
    found
}

fn package(name: &str, bytes: &[u8], extension: &str, depth: usize) -> Result<Document> {
    let archive =
        extras::zip::Archive::from_bytes(bytes).with_context(|| format!("{name} is not a readable archive"))?;
    ensure!(archive.entries.len() <= 20_000, "{name} has too many parts");
    let mut pack = Package { archive, unpacked: 0 };
    let names = pack.names();
    let has = |n: &str| names.iter().any(|x| x == n);
    let mut out = Document {
        name: name.into(),
        kind: Kind::Text,
        pages: Vec::new(),
        images: Vec::new(),
        warnings: Vec::new(),
        truncated: false,
    };
    let media_prefix = if has("word/document.xml") {
        out.kind = Kind::Word;
        let xml = pack.text("word/document.xml")?;
        out.pages
            .push(Page { number: 1, text: xml_text(&xml, &["w:t"], &["w:p", "w:br", "w:tr"], &["w:tab", "w:tc"]) });
        "word/media/"
    } else if has("ppt/presentation.xml") {
        out.kind = Kind::Slides;
        for (number, part) in numbered(&names, "ppt/slides/slide", ".xml").into_iter().take(MAX_PAGES) {
            let xml = pack.text(&part)?;
            out.pages.push(Page { number, text: xml_text(&xml, &["a:t"], &["a:p"], &[]) });
        }
        "ppt/media/"
    } else if has("xl/workbook.xml") {
        out.kind = Kind::Sheet;
        let shared =
            if has("xl/sharedStrings.xml") { shared_strings(&pack.text("xl/sharedStrings.xml")?) } else { Vec::new() };
        for (number, part) in numbered(&names, "xl/worksheets/sheet", ".xml").into_iter().take(MAX_PAGES) {
            let xml = pack.text(&part)?;
            out.pages.push(Page { number, text: sheet_text(&xml, &shared) });
        }
        "xl/media/"
    } else if has("content.xml") && has("mimetype") {
        out.kind = Kind::OpenDocument;
        let xml = pack.text("content.xml")?;
        out.pages.push(Page {
            number: 1,
            text: xml_text(
                &xml,
                &["text:p", "text:h", "text:span"],
                &["text:p", "text:h", "text:line-break"],
                &["text:tab", "table:table-cell"],
            ),
        });
        "Pictures/"
    } else if has("META-INF/container.xml") || extension == "epub" {
        out.kind = Kind::Epub;
        let mut chapters: Vec<String> = names
            .iter()
            .filter(|n| n.ends_with(".xhtml") || n.ends_with(".html") || n.ends_with(".htm"))
            .cloned()
            .collect();
        chapters.sort();
        for (index, part) in chapters.into_iter().take(MAX_PAGES).enumerate() {
            let html = pack.text(&part)?;
            let mut warnings = Vec::new();
            out.pages.push(Page { number: index + 1, text: html_text(&html, &mut warnings) });
            out.warnings.extend(warnings);
        }
        ""
    } else if names.iter().any(|n| n.starts_with("Index/") && n.ends_with(".iwa"))
        || matches!(extension, "pages" | "numbers" | "key")
    {
        // Apple iWork keeps its content in Snappy-compressed protobuf; the preview it stores beside it is readable.
        if let Some(preview) = ["QuickLook/Preview.pdf", "preview.pdf"].into_iter().find(|p| has(p)) {
            let inner = pack.read(preview)?;
            let mut document = pdf(name, &inner)?;
            document
                .warnings
                .push("read from the preview Apple stores inside the file, which can lag behind its last edits".into());
            return Ok(document);
        }
        out.kind = Kind::Image;
        out.warnings.push("Apple iWork stores this document in a format Cascade cannot open; only its preview picture is shown. Export it as PDF or Office to read its text".into());
        for preview in ["preview.jpg", "QuickLook/Thumbnail.jpg", "preview-web.jpg", "preview-micro.jpg"] {
            if has(preview)
                && let Ok(Some(image)) = clean_image(&pack.read(preview)?)
            {
                out.images.push(image);
                break;
            }
        }
        return Ok(out);
    } else if has("FixedDocumentSequence.fdseq") || names.iter().any(|n| n.ends_with(".fpage")) {
        // XPS and OpenXPS: fixed pages whose text sits in the UnicodeString of each Glyphs element.
        out.kind = Kind::Xps;
        let mut pages: Vec<String> = names.iter().filter(|n| n.ends_with(".fpage")).cloned().collect();
        pages.sort_by_key(|p| (p.len(), p.clone()));
        for (index, part) in pages.into_iter().take(MAX_PAGES).enumerate() {
            let xml = pack.text(&part)?;
            out.pages.push(Page { number: index + 1, text: collapse(&glyph_text(&xml)) });
        }
        ""
    } else if has("doc.kml") || extension == "kmz" {
        // KMZ: a zipped KML map; places, their descriptions and coordinates.
        out.kind = Kind::Data;
        let kml = names.iter().find(|n| n.ends_with(".kml")).cloned().context("the map has no KML inside")?;
        let xml = pack.text(&kml)?;
        out.pages.push(Page {
            number: 1,
            text: xml_text(
                &xml,
                &["name", "description", "coordinates", "when"],
                &["Placemark", "name", "description", "Folder"],
                &["coordinates"],
            ),
        });
        "files/"
    } else if matches!(extension, "cbz" | "cb7") {
        // A comic: its pages are the pictures, in name order.
        out.kind = Kind::Comic;
        let count = names
            .iter()
            .filter(|n| [".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().any(|e| n.to_ascii_lowercase().ends_with(e)))
            .count();
        out.pages.push(Page {
            number: 1,
            text: format!("A comic book archive with {count} page pictures; the first ones follow."),
        });
        ""
    } else {
        return Ok(unpacked(name, formats::zip_entries(bytes)?, depth));
    };
    if names.iter().any(|n| n.ends_with("vbaProject.bin") || n.starts_with("Basic/") || n.contains("/activeX/")) {
        out.warnings.push("the file contains macros or ActiveX controls; they are never run".into());
    }
    let mut pictures: Vec<&String> = names
        .iter()
        .filter(|n| {
            (media_prefix.is_empty() || n.starts_with(media_prefix))
                && [".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().any(|e| n.to_ascii_lowercase().ends_with(e))
        })
        .collect();
    pictures.sort();
    for picture in pictures.into_iter().take(MAX_IMAGES * 2) {
        if out.images.len() >= MAX_IMAGES {
            break;
        }
        if let Ok(bytes) = pack.read(picture)
            && let Ok(Some(image)) = clean_image(&bytes)
        {
            out.images.push(image);
        }
    }
    Ok(out)
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn tag_name(tag: &str) -> &str {
    tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("")
}

fn xml_text(xml: &str, text_tags: &[&str], line_tags: &[&str], tab_tags: &[&str]) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        if depth > 0 {
            out.push_str(&unescape(&rest[..open]));
        }
        let Some(close) = rest[open..].find('>') else { break };
        let tag = &rest[open + 1..open + close];
        let name = tag_name(tag);
        let closing = tag.starts_with('/');
        let empty = tag.ends_with('/');
        if text_tags.contains(&name) && !empty {
            if closing {
                depth = depth.saturating_sub(1);
            } else {
                depth += 1;
            }
        }
        if (closing || empty) && line_tags.contains(&name) {
            out.push('\n');
        } else if !closing && tab_tags.contains(&name) {
            out.push('\t');
        }
        rest = &rest[open + close + 1..];
    }
    collapse(&out)
}

/// The text of an XPS page: one line per Glyphs element's UnicodeString.
fn glyph_text(xml: &str) -> String {
    let mut out = String::new();
    for glyphs in xml.split("<Glyphs").skip(1) {
        let head = glyphs.split('>').next().unwrap_or("");
        if let Some(at) = head.find("UnicodeString=\"") {
            let value = &head[at + 15..];
            let value = value.split('"').next().unwrap_or("");
            // A leading "{}" escapes text that starts with a brace.
            out.push_str(&unescape(value.strip_prefix("{}").unwrap_or(value)));
            out.push('\n');
        }
    }
    out
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_string()
}

fn shared_strings(xml: &str) -> Vec<String> {
    xml.split("<si>").skip(1).map(|item| xml_text(item.split("</si>").next().unwrap_or(""), &["t"], &[], &[])).collect()
}

fn sheet_text(xml: &str, shared: &[String]) -> String {
    let mut out = String::new();
    for row in xml.split("<row").skip(1) {
        let row = row.split("</row>").next().unwrap_or("");
        let mut cells = Vec::new();
        for cell in row.split("<c").skip(1) {
            let head = cell.split('>').next().unwrap_or("");
            if head.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let body = cell.split("</c>").next().unwrap_or("");
            let value = body.split("<v>").nth(1).and_then(|v| v.split("</v>").next()).map(unescape);
            let text = if head.contains("t=\"s\"") {
                value.and_then(|v| v.trim().parse::<usize>().ok()).and_then(|i| shared.get(i).cloned())
            } else if head.contains("t=\"inlineStr\"") {
                Some(xml_text(body, &["t"], &[], &[]))
            } else {
                value
            };
            cells.push(text.unwrap_or_default());
        }
        while cells.last().is_some_and(|c| c.is_empty()) {
            cells.pop();
        }
        if !cells.is_empty() {
            out.push_str(&cells.join("\t"));
            out.push('\n');
        }
    }
    out.trim_end().to_string()
}

fn html_text(html: &str, warnings: &mut Vec<String>) -> String {
    let lower = html.to_ascii_lowercase();
    if guard::inspect(html, Trust::Document).has(guard::Threat::HiddenText) {
        warnings.push("the page hides some text; hidden text was removed".into());
    }
    let mut out = String::new();
    let mut at = 0usize;
    let bytes = lower.as_bytes();
    while at < html.len() {
        let Some(open) = lower[at..].find('<').map(|o| at + o) else {
            out.push_str(&unescape(&html[at..]));
            break;
        };
        out.push_str(&unescape(&html[at..open]));
        if lower[open..].starts_with("<!--") {
            at = lower[open..].find("-->").map(|e| open + e + 3).unwrap_or(html.len());
            continue;
        }
        let Some(close) = lower[open..].find('>').map(|c| open + c) else { break };
        let tag = &lower[open + 1..close];
        let name = tag_name(tag);
        let hidden = tag.contains("hidden")
            || tag.contains("display:none")
            || tag.contains("display: none")
            || tag.contains("aria-hidden=\"true\"")
            || tag.contains("font-size:0")
            || tag.contains("opacity:0");
        if !tag.starts_with('/')
            && (matches!(name, "script" | "style" | "noscript" | "template" | "svg" | "head")
                || (hidden && !tag.ends_with('/') && !matches!(name, "input" | "br" | "img" | "meta" | "link")))
        {
            let end = format!("</{name}");
            let mut level = 1usize;
            let mut cursor = close + 1;
            while level > 0 {
                let next_close = lower[cursor..].find(&end).map(|p| cursor + p);
                let next_open = lower[cursor..]
                    .find(&format!("<{name}"))
                    .map(|p| cursor + p)
                    .filter(|p| bytes.get(p + name.len() + 1).is_some_and(|b| !b.is_ascii_alphanumeric()));
                match (next_open, next_close) {
                    (Some(o), Some(c)) if o < c && !matches!(name, "script" | "style") => {
                        level += 1;
                        cursor = o + 1;
                    }
                    (_, Some(c)) => {
                        level -= 1;
                        cursor = c + 1;
                    }
                    _ => {
                        cursor = html.len();
                        break;
                    }
                }
            }
            at = lower[cursor.min(html.len())..].find('>').map(|e| cursor + e + 1).unwrap_or(html.len());
            continue;
        }
        if matches!(
            name,
            "p" | "div"
                | "br"
                | "li"
                | "tr"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "section"
                | "article"
                | "blockquote"
                | "pre"
                | "table"
                | "ul"
                | "ol"
                | "hr"
        ) {
            out.push('\n');
        } else if matches!(name, "td" | "th") {
            out.push('\t');
        }
        at = close + 1;
    }
    collapse(&out.replace('\u{a0}', " "))
}

#[derive(Debug, Clone, Serialize)]
pub struct Prepared {
    pub text: String,
    #[serde(skip)]
    pub images: Vec<(String, Vec<u8>)>,
    pub images_left_out: usize,
    pub warnings: Vec<String>,
}

pub fn prepare(document: &Document, vision: bool, max_images: usize, max_chars: usize) -> Prepared {
    let mut text: String = document.text();
    let mut warnings = document.warnings.clone();
    if text.chars().count() > max_chars {
        text = text.chars().take(max_chars).collect();
        warnings.push(format!("only the first {max_chars} characters were included"));
    }
    let take = if vision { max_images.min(document.images.len()) } else { 0 };
    let images: Vec<(String, Vec<u8>)> =
        document.images.iter().take(take).map(|i| (i.media_type.to_string(), i.data.clone())).collect();
    let left_out = document.images.len() - images.len();
    if left_out > 0 {
        warnings.push(if vision {
            format!("{left_out} images were left out")
        } else {
            format!("{left_out} images need a vision model and were left out")
        });
    }
    let label = format!("document {}", document.name.chars().filter(|c| !c.is_control()).take(120).collect::<String>());
    Prepared { text: guard::wrap(&text, Trust::Document, &label), images, images_left_out: left_out, warnings }
}
