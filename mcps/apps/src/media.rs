//! The tools of `cascade-media-mcp`: media info, audio conversion and video frames through the media framework.
//! `call` gets a `resolve` function that keeps paths inside the server's folder.

use crate::{Reply, ToolDef, text};
use rust_media_framework::{PixelFormat, VideoProcessor, audiodec, audioenc, videodec};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Largest file one call reads; a whole file is held in memory while it is decoded.
/// Current limit: files are decoded in memory in one piece, so long videos are out of reach; stream them when the
/// framework's decoders take a reader.
const MAX_FILE: u64 = 2 << 30;

fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > MAX_FILE {
        return Err(format!("{} is larger than 2 GB", path.display()));
    }
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn info(path: &Path) -> Result<String, String> {
    let data = read(path)?;
    let ext = extension(path);
    let mut out = String::new();
    if let Ok(track) = videodec::demux(&data, ext.as_deref()) {
        let _ = writeln!(
            out,
            "video: {}, {} coded frames, {:.3} frames per second",
            track.codec.name(),
            track.packets.len(),
            track.fps
        );
    }
    if let Ok(probe) = audiodec::probe(data, ext.as_deref()) {
        let _ = writeln!(out, "container: {}", probe.format);
        for track in &probe.tracks {
            let seconds = track
                .frames
                .map(|f| format!(", {:.2} s", f as f64 / track.sample_rate.max(1) as f64))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "audio track {}: {}, {} Hz, {} channels{seconds}",
                track.id, track.codec, track.sample_rate, track.channels
            );
        }
    }
    if out.is_empty() { Err("no audio or video the framework can read was found".into()) } else { Ok(out) }
}

fn audio_convert(input: &Path, output: &Path, bitrate: u32) -> Result<String, String> {
    let format = audioenc::Format::from_extension(&extension(output).unwrap_or_default())
        .ok_or("the output extension names no audio format (mp3, aac, m4a, opus, flac, wav)")?;
    let decoded = audiodec::decode(read(input)?, extension(input).as_deref()).map_err(|e| e.to_string())?;
    let bytes = audioenc::encode(format, &decoded.samples, decoded.sample_rate, decoded.channels, bitrate)
        .map_err(|e| e.to_string())?;
    std::fs::write(output, &bytes).map_err(|e| format!("{}: {e}", output.display()))?;
    Ok(format!(
        "{} ({} Hz, {} channels, {:.2} s) written as {format:?}, {} bytes",
        decoded.codec,
        decoded.sample_rate,
        decoded.channels,
        decoded.duration(),
        bytes.len()
    ))
}

/// Writes up to `count` frames spread evenly over the video as PPM pictures.
fn video_frames(input: &Path, folder: &Path, count: usize) -> Result<String, String> {
    let decoded = videodec::decode(&read(input)?, extension(input).as_deref()).map_err(|e| e.to_string())?;
    if decoded.frames.is_empty() {
        return Err("no frames were decoded".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let count = count.clamp(1, decoded.frames.len());
    let converter = VideoProcessor::new(0, 0, PixelFormat::Rgb24);
    let mut out =
        format!("{}: {} frames, {:.3} frames per second\n", decoded.codec.name(), decoded.frames.len(), decoded.fps);
    for step in 0..count {
        let index = step * decoded.frames.len() / count;
        let frame = &decoded.frames[index];
        let converted;
        let rgb = if frame.format == PixelFormat::Rgb24 {
            frame
        } else {
            converted = converter.convert_pixel_format(frame, PixelFormat::Rgb24).map_err(|e| e.to_string())?;
            &converted
        };
        let path = folder.join(format!("frame{index:06}.ppm"));
        let mut picture = format!("P6\n{} {}\n255\n", rgb.width, rgb.height).into_bytes();
        picture.extend_from_slice(&rgb.data);
        std::fs::write(&path, picture).map_err(|e| format!("{}: {e}", path.display()))?;
        let _ = writeln!(out, "wrote {}", path.display());
    }
    Ok(out)
}

pub fn tools() -> Vec<ToolDef> {
    let path = json!({ "type": "string", "description": "A file path relative to the folder the server runs in." });
    let schema = vec![
        ToolDef {
            name: "media_info",
            description: "Describe an audio or video file: container, codecs, sample rate, channels, length, frame count and frame rate.",
            schema: json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        },
        ToolDef {
            name: "audio_convert",
            description: "Decode an audio file (MP3, AAC, ALAC, Vorbis, Opus, FLAC, WAV, or the sound of an MP4 or MKV) and write it in the format the output extension names: mp3, aac, m4a, opus, flac or wav.",
            schema: json!({ "type": "object", "properties": { "input": path, "output": path, "bitrate": { "type": "integer", "description": "Bits per second for the lossy formats; 128000 when left out." } }, "required": ["input", "output"] }),
        },
        ToolDef {
            name: "video_frames",
            description: "Decode a video (H.264, HEVC, AV1, VP8, VP9) and write frames spread evenly over it as PPM pictures, for looking at what it shows.",
            schema: json!({ "type": "object", "properties": { "input": path, "folder": path, "count": { "type": "integer", "minimum": 1, "maximum": 64, "description": "How many frames; 8 when left out." } }, "required": ["input", "folder"] }),
        },
    ];
    schema
}

pub fn call(tool: &str, arguments: &Value, resolve: &dyn Fn(&str) -> Result<PathBuf, String>) -> Result<Reply, String> {
    let file = |name: &str| resolve(text(arguments, name)?);
    let number = |name: &str, default: u64| arguments.get(name).and_then(Value::as_u64).unwrap_or(default);
    let reply = match tool {
        "media_info" => info(&file("path")?),
        "audio_convert" => {
            audio_convert(&file("input")?, &file("output")?, number("bitrate", 128_000).clamp(8_000, 512_000) as u32)
        }
        _ => video_frames(&file("input")?, &file("folder")?, number("count", 8).min(64) as usize),
    };
    reply.map(Reply::Text)
}
