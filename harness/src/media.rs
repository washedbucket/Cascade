//! Media tools for the assistant: charts drawn as SVG, picture edits re-encoded without metadata, WAV audio edits, and
//! checked video edits with Cascade's own media framework.

use anyhow::{Context, Result, bail, ensure};
use image::{DynamicImage, ImageFormat, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::Path;

const MAX_PIXELS: u64 = 40_000_000;
const MAX_POINTS: usize = 10_000;
const PALETTE: [&str; 8] = ["#4e79a7", "#f28e2b", "#e15759", "#76b7b2", "#59a14f", "#edc948", "#b07aa1", "#9c755f"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Scatter,
    Pie,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chart {
    pub kind: ChartKind,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    #[serde(default)]
    pub x_label: String,
    #[serde(default)]
    pub y_label: String,
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn nice(value: f64) -> String {
    if value.abs() >= 1e6 || (value != 0.0 && value.abs() < 1e-3) {
        format!("{value:.2e}")
    } else if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

pub fn chart_svg(chart: &Chart) -> Result<String> {
    ensure!(!chart.series.is_empty() && chart.series.len() <= 12, "a chart has 1 to 12 series");
    let longest = chart.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    ensure!(
        longest <= MAX_POINTS && chart.series.iter().all(|s| !s.values.is_empty()),
        "each series has 1 to {MAX_POINTS} values"
    );
    ensure!(chart.series.iter().flat_map(|s| &s.values).all(|v| v.is_finite()), "chart values must be finite numbers");
    let (width, height) = (800.0f64, 480.0f64);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" font-family=\"system-ui, sans-serif\" font-size=\"12\"><rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>"
    );
    if !chart.title.is_empty() {
        svg.push_str(&format!("<text x=\"{}\" y=\"26\" text-anchor=\"middle\" font-size=\"16\" font-weight=\"600\" fill=\"#222\">{}</text>", width / 2.0, escape(&chart.title)));
    }
    if chart.kind == ChartKind::Pie {
        let values = &chart.series[0].values;
        ensure!(values.iter().all(|v| *v >= 0.0), "pie slices must not be negative");
        let total: f64 = values.iter().sum();
        ensure!(total > 0.0, "a pie chart needs a positive total");
        let (cx, cy, r) = (300.0, 250.0, 180.0);
        let mut angle = -std::f64::consts::FRAC_PI_2;
        for (index, value) in values.iter().enumerate() {
            let sweep = value / total * std::f64::consts::TAU;
            let (x1, y1) = (cx + r * angle.cos(), cy + r * angle.sin());
            let (x2, y2) = (cx + r * (angle + sweep).cos(), cy + r * (angle + sweep).sin());
            let large = if sweep > std::f64::consts::PI { 1 } else { 0 };
            let color = PALETTE[index % PALETTE.len()];
            if (sweep - std::f64::consts::TAU).abs() < 1e-9 {
                svg.push_str(&format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"{color}\"/>"));
            } else {
                svg.push_str(&format!("<path d=\"M{cx},{cy} L{x1:.2},{y1:.2} A{r},{r} 0 {large} 1 {x2:.2},{y2:.2} Z\" fill=\"{color}\" stroke=\"#fff\"/>"));
            }
            let label = chart.labels.get(index).map(String::as_str).unwrap_or("");
            svg.push_str(&format!("<rect x=\"540\" y=\"{}\" width=\"12\" height=\"12\" fill=\"{color}\"/><text x=\"560\" y=\"{}\" fill=\"#333\">{} ({:.1}%)</text>", 90 + index * 22, 101 + index * 22, escape(label), value / total * 100.0));
            angle += sweep;
        }
        svg.push_str("</svg>");
        return Ok(svg);
    }
    let (left, right, top, bottom) = (70.0, width - 150.0, 50.0, height - 60.0);
    let all = chart.series.iter().flat_map(|s| s.values.iter().copied());
    let (mut low, mut high) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    if chart.kind != ChartKind::Scatter || low > 0.0 {
        low = low.min(0.0);
    }
    if high <= low {
        high = low + 1.0;
    }
    let y = |v: f64| bottom - (v - low) / (high - low) * (bottom - top);
    let x = |i: usize| {
        if longest == 1 { (left + right) / 2.0 } else { left + i as f64 * (right - left) / (longest - 1) as f64 }
    };
    for tick in 0..=5 {
        let value = low + (high - low) * tick as f64 / 5.0;
        let position = y(value);
        svg.push_str(&format!("<line x1=\"{left}\" x2=\"{right}\" y1=\"{position:.2}\" y2=\"{position:.2}\" stroke=\"#e5e5e5\"/><text x=\"{}\" y=\"{:.2}\" text-anchor=\"end\" fill=\"#555\">{}</text>", left - 8.0, position + 4.0, nice(value)));
    }
    svg.push_str(&format!("<line x1=\"{left}\" x2=\"{right}\" y1=\"{bottom}\" y2=\"{bottom}\" stroke=\"#888\"/><line x1=\"{left}\" x2=\"{left}\" y1=\"{top}\" y2=\"{bottom}\" stroke=\"#888\"/>"));
    let step = (longest / 12).max(1);
    for (index, label) in chart.labels.iter().enumerate().take(longest).step_by(step) {
        let position = if chart.kind == ChartKind::Bar {
            left + (index as f64 + 0.5) * (right - left) / longest as f64
        } else {
            x(index)
        };
        svg.push_str(&format!(
            "<text x=\"{position:.2}\" y=\"{}\" text-anchor=\"middle\" fill=\"#555\">{}</text>",
            bottom + 18.0,
            escape(label)
        ));
    }
    let count = chart.series.len();
    for (s, series) in chart.series.iter().enumerate() {
        let color = PALETTE[s % PALETTE.len()];
        match chart.kind {
            ChartKind::Bar => {
                let group = (right - left) / longest as f64;
                let bar = group * 0.8 / count as f64;
                for (i, value) in series.values.iter().enumerate() {
                    let bx = left + i as f64 * group + group * 0.1 + s as f64 * bar;
                    let (top_y, base) = (y(value.max(0.0)), y(value.min(0.0)));
                    svg.push_str(&format!(
                        "<rect x=\"{bx:.2}\" y=\"{top_y:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{color}\"/>",
                        bar.max(0.5),
                        (base - top_y).max(0.5)
                    ));
                }
            }
            ChartKind::Line | ChartKind::Area => {
                let points: Vec<String> =
                    series.values.iter().enumerate().map(|(i, v)| format!("{:.2},{:.2}", x(i), y(*v))).collect();
                if chart.kind == ChartKind::Area {
                    svg.push_str(&format!(
                        "<polygon points=\"{:.2},{:.2} {} {:.2},{:.2}\" fill=\"{color}\" fill-opacity=\"0.25\"/>",
                        x(0),
                        y(low.max(0.0).min(high)),
                        points.join(" "),
                        x(series.values.len() - 1),
                        y(low.max(0.0).min(high))
                    ));
                }
                svg.push_str(&format!(
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\"/>",
                    points.join(" ")
                ));
            }
            ChartKind::Scatter => {
                for (i, value) in series.values.iter().enumerate() {
                    svg.push_str(&format!(
                        "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"3.5\" fill=\"{color}\"/>",
                        x(i),
                        y(*value)
                    ));
                }
            }
            ChartKind::Pie => {}
        }
        svg.push_str(&format!("<rect x=\"{}\" y=\"{}\" width=\"12\" height=\"12\" fill=\"{color}\"/><text x=\"{}\" y=\"{}\" fill=\"#333\">{}</text>", right + 20.0, top + s as f64 * 22.0, right + 38.0, top + 11.0 + s as f64 * 22.0, escape(&series.name)));
    }
    if !chart.x_label.is_empty() {
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#333\">{}</text>",
            (left + right) / 2.0,
            height - 16.0,
            escape(&chart.x_label)
        ));
    }
    if !chart.y_label.is_empty() {
        svg.push_str(&format!(
            "<text transform=\"translate(18 {}) rotate(-90)\" text-anchor=\"middle\" fill=\"#333\">{}</text>",
            (top + bottom) / 2.0,
            escape(&chart.y_label)
        ));
    }
    svg.push_str("</svg>");
    Ok(svg)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ImageOp {
    Resize {
        width: u32,
        height: u32,
        #[serde(default = "yes")]
        keep_aspect: bool,
    },
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    Rotate {
        degrees: u16,
    },
    Flip {
        horizontal: bool,
    },
    Grayscale,
    Blur {
        sigma: f32,
    },
    Brighten {
        amount: i32,
    },
    Contrast {
        amount: f32,
    },
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageOut {
    Png,
    Jpeg,
    Webp,
}

pub fn edit_image(bytes: &[u8], ops: &[ImageOp], out: ImageOut) -> Result<(Vec<u8>, u32, u32)> {
    ensure!(ops.len() <= 32, "at most 32 edits at once");
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let (w, h) = reader.into_dimensions()?;
    ensure!(w as u64 * h as u64 <= MAX_PIXELS, "the image is larger than {MAX_PIXELS} pixels");
    let mut picture = image::load_from_memory(bytes).context("the image could not be read")?;
    for op in ops {
        picture = match op {
            ImageOp::Resize { width, height, keep_aspect } => {
                ensure!(
                    (1..=16384).contains(width)
                        && (1..=16384).contains(height)
                        && *width as u64 * *height as u64 <= MAX_PIXELS,
                    "choose a size up to 16384 pixels per side"
                );
                if *keep_aspect {
                    picture.resize(*width, *height, FilterType::Lanczos3)
                } else {
                    picture.resize_exact(*width, *height, FilterType::Lanczos3)
                }
            }
            ImageOp::Crop { x, y, width, height } => {
                ensure!(
                    *width > 0
                        && *height > 0
                        && x.saturating_add(*width) <= picture.width()
                        && y.saturating_add(*height) <= picture.height(),
                    "the crop is outside the image"
                );
                picture.crop_imm(*x, *y, *width, *height)
            }
            ImageOp::Rotate { degrees } => match degrees {
                90 => picture.rotate90(),
                180 => picture.rotate180(),
                270 => picture.rotate270(),
                _ => bail!("rotate by 90, 180 or 270 degrees"),
            },
            ImageOp::Flip { horizontal } => {
                if *horizontal {
                    picture.fliph()
                } else {
                    picture.flipv()
                }
            }
            ImageOp::Grayscale => picture.grayscale(),
            ImageOp::Blur { sigma } => {
                ensure!(sigma.is_finite() && *sigma > 0.0 && *sigma <= 50.0, "blur between 0 and 50");
                picture.blur(*sigma)
            }
            ImageOp::Brighten { amount } => picture.brighten((*amount).clamp(-255, 255)),
            ImageOp::Contrast { amount } => {
                ensure!(amount.is_finite(), "contrast must be a number");
                picture.adjust_contrast(amount.clamp(-100.0, 100.0))
            }
        };
    }
    let mut data = Vec::new();
    let (width, height) = (picture.width(), picture.height());
    match out {
        ImageOut::Png => picture.write_to(&mut Cursor::new(&mut data), ImageFormat::Png)?,
        ImageOut::Webp => {
            DynamicImage::ImageRgba8(picture.to_rgba8()).write_to(&mut Cursor::new(&mut data), ImageFormat::WebP)?
        }
        ImageOut::Jpeg => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 90)
            .encode_image(&DynamicImage::ImageRgb8(picture.to_rgb8()))?,
    }
    Ok((data, width, height))
}

#[derive(Debug, Clone)]
pub struct Audio {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl Audio {
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / self.channels.max(1) as f64 / self.rate.max(1) as f64
    }
}

pub fn read_wav(bytes: &[u8]) -> Result<Audio> {
    ensure!(bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE", "not a WAV file");
    let mut at = 12;
    let mut format: Option<(u16, u16, u32, u16)> = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into()?) as usize;
        let body = bytes.get(at + 8..(at + 8).saturating_add(size).min(bytes.len())).context("broken WAV chunk")?;
        if id == b"fmt " {
            ensure!(body.len() >= 16, "broken WAV format");
            format = Some((
                u16::from_le_bytes([body[0], body[1]]),
                u16::from_le_bytes([body[2], body[3]]),
                u32::from_le_bytes(body[4..8].try_into()?),
                u16::from_le_bytes([body[14], body[15]]),
            ));
        } else if id == b"data" {
            let (kind, channels, rate, bits) = format.context("the WAV data comes before its format")?;
            ensure!((1..=8).contains(&channels) && (8000..=192_000).contains(&rate), "unsupported WAV layout");
            let samples: Vec<f32> = match (kind, bits) {
                (1, 16) => body.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0).collect(),
                (1, 24) => body
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|b| ((i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32) / 8_388_608.0)
                    .collect(),
                (1, 8) => body.iter().map(|b| (*b as f32 - 128.0) / 128.0).collect(),
                (3, 32) => body.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
                _ => bail!("only 8, 16 or 24-bit PCM and 32-bit float WAV are supported"),
            };
            return Ok(Audio { rate, channels, samples });
        }
        at += 8 + size + (size & 1);
    }
    bail!("the WAV file has no audio data")
}

pub fn write_wav(audio: &Audio) -> Vec<u8> {
    let data_len = (audio.samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&audio.channels.to_le_bytes());
    out.extend_from_slice(&audio.rate.to_le_bytes());
    out.extend_from_slice(&(audio.rate * audio.channels as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(audio.channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in &audio.samples {
        out.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AudioOp {
    Trim { start: f64, end: f64 },
    Gain { decibels: f32 },
    Normalize { peak: f32 },
    FadeIn { seconds: f64 },
    FadeOut { seconds: f64 },
    Mono,
    Reverse,
}

pub fn edit_audio(mut audio: Audio, ops: &[AudioOp]) -> Result<Audio> {
    ensure!(ops.len() <= 32, "at most 32 edits at once");
    for op in ops {
        let channels = audio.channels.max(1) as usize;
        let frames = audio.samples.len() / channels;
        match op {
            AudioOp::Trim { start, end } => {
                ensure!(
                    start.is_finite() && end.is_finite() && *start >= 0.0 && end > start,
                    "trim needs 0 <= start < end"
                );
                let from = ((start * audio.rate as f64) as usize).min(frames);
                let to = ((end * audio.rate as f64) as usize).min(frames);
                audio.samples = audio.samples[from * channels..to * channels].to_vec();
            }
            AudioOp::Gain { decibels } => {
                ensure!(decibels.is_finite() && decibels.abs() <= 60.0, "gain between -60 and 60 dB");
                let factor = 10f32.powf(decibels / 20.0);
                audio.samples.iter_mut().for_each(|s| *s = (*s * factor).clamp(-1.0, 1.0));
            }
            AudioOp::Normalize { peak } => {
                ensure!(*peak > 0.0 && *peak <= 1.0, "normalize to a peak between 0 and 1");
                let loudest = audio.samples.iter().fold(0f32, |m, s| m.max(s.abs()));
                if loudest > 0.0 {
                    let factor = peak / loudest;
                    audio.samples.iter_mut().for_each(|s| *s *= factor);
                }
            }
            AudioOp::FadeIn { seconds } | AudioOp::FadeOut { seconds } => {
                ensure!(seconds.is_finite() && *seconds > 0.0, "fades need a positive length");
                let length = ((seconds * audio.rate as f64) as usize).min(frames).max(1);
                let fade_in = matches!(op, AudioOp::FadeIn { .. });
                for frame in 0..length {
                    let gain = frame as f32 / length as f32;
                    let target = if fade_in { frame } else { frames - 1 - frame };
                    for c in 0..channels {
                        audio.samples[target * channels + c] *= gain;
                    }
                }
            }
            AudioOp::Mono => {
                if channels > 1 {
                    audio.samples =
                        audio.samples.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
                    audio.channels = 1;
                }
            }
            AudioOp::Reverse => {
                let reversed: Vec<f32> = audio.samples.chunks_exact(channels).rev().flatten().copied().collect();
                audio.samples = reversed;
            }
        }
    }
    Ok(audio)
}

pub fn peaks(audio: &Audio, buckets: usize) -> Vec<f32> {
    let buckets = buckets.clamp(1, 4096);
    let channels = audio.channels.max(1) as usize;
    let frames = audio.samples.len() / channels;
    if frames == 0 {
        return vec![0.0; buckets];
    }
    (0..buckets)
        .map(|b| {
            let from = b * frames / buckets;
            let to = ((b + 1) * frames / buckets).max(from + 1).min(frames);
            audio.samples[from * channels..to * channels].iter().fold(0f32, |m, s| m.max(s.abs()))
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum VideoOp {
    Trim { start: f64, end: f64 },
    ExtractAudio,
    Thumbnail { at: f64 },
    ToMp4,
    ToWebm,
    Gif { start: f64, seconds: f64, width: u32 },
}

/// Checks a video edit before it runs: plain file names inside the folder and times in range.
pub fn check_video(op: &VideoOp, input: &str, output: &str) -> Result<()> {
    let plain = |name: &str| {
        !name.is_empty()
            && !name.starts_with('-')
            && !name.contains(':')
            && !name.contains("..")
            && !name.starts_with('/')
            && !name.starts_with('\\')
    };
    ensure!(plain(input) && plain(output), "file names must be plain names inside the folder");
    let time = |v: f64| -> Result<()> {
        ensure!(v.is_finite() && (0.0..=86_400.0).contains(&v), "times must be between 0 and 24 hours");
        Ok(())
    };
    match op {
        VideoOp::Trim { start, end } => {
            time(*start)?;
            time(*end)?;
            ensure!(end > start, "trim needs start < end");
        }
        VideoOp::Thumbnail { at } => time(*at)?,
        VideoOp::Gif { start, seconds, width } => {
            time(*start)?;
            ensure!((16..=1920).contains(width), "GIF width between 16 and 1920");
            ensure!(*seconds > 0.0 && *seconds <= 60.0, "GIFs are at most 60 seconds");
        }
        VideoOp::ExtractAudio | VideoOp::ToMp4 | VideoOp::ToWebm => {}
    }
    Ok(())
}

/// Edits a video in a folder with Cascade's own media framework (no outside program). The output's extension picks
/// its format where there is a choice: .mp4 or .webm for video, .wav, .m4a, .mp3, .flac or .opus for sound, .png or
/// .jpg for a still. An existing output is never overwritten.
pub async fn edit_video(folder: &Path, input: &str, output: &str, op: &VideoOp) -> Result<()> {
    check_video(op, input, output)?;
    let source = folder.join(input);
    let target = folder.join(output);
    ensure!(source.is_file(), "{input} does not exist");
    ensure!(!target.exists(), "{output} already exists");
    let op = op.clone();
    let extension = target.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        use crate::clipedit;
        let mut clip = clipedit::read(&source, !matches!(op, VideoOp::ExtractAudio))?;
        let moving = |clip: &clipedit::Clip, extension: &str| match extension {
            "webm" => clipedit::webm(clip),
            "mp4" | "m4v" | "mov" => clipedit::mp4(clip),
            other => bail!("write the video as .mp4 or .webm, not .{other}"),
        };
        match op {
            VideoOp::Trim { start, end } => {
                clipedit::cut(&mut clip, start, end, true)?;
                moving(&clip, &extension)
            }
            VideoOp::ExtractAudio => {
                let sound = clip.sound.as_ref().context("this video has no sound")?;
                match rust_media_framework::audioenc::Format::from_extension(&extension) {
                    Some(format) => Ok(rust_media_framework::audioenc::encode(
                        format,
                        &sound.samples,
                        sound.rate,
                        sound.channels,
                        192_000,
                    )?),
                    None => clipedit::wav(sound),
                }
            }
            VideoOp::Thumbnail { at } => {
                let png = clipedit::still(&clip, at)?;
                if matches!(extension.as_str(), "jpg" | "jpeg") {
                    let mut jpeg = Vec::new();
                    image::load_from_memory(&png)?
                        .to_rgb8()
                        .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)?;
                    Ok(jpeg)
                } else {
                    Ok(png)
                }
            }
            VideoOp::ToMp4 => clipedit::mp4(&clip),
            VideoOp::ToWebm => clipedit::webm(&clip),
            VideoOp::Gif { start, seconds, width } => clipedit::gif(&clip, start, seconds, width),
        }
    })
    .await
    .context("the video edit stopped")??;
    std::fs::write(&target, bytes).with_context(|| format!("{output} could not be written"))?;
    Ok(())
}
