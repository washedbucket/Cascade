//! Turning files into the numbers the bases train on and back: square pictures in [-1, 1], evenly picked video
//! frames, log-mel features of sound, occupancy grids of 3D models, and PNG, GIF, MP4 and GLB files from generated
//! values. Every decoder is Cascade's own or the bounded `image` reader; nothing outside runs.

use anyhow::{Context, Result, bail, ensure};
use image::imageops::FilterType;
use rust_media_framework::core::{PixelFormat, VideoFrame};
use std::path::Path;

/// Sound the audio bases hear: 16 kHz, 25 ms windows every 10 ms, 40 mel bands.
pub const RATE: u32 = 16_000;
const WINDOW: usize = 400;
const HOP: usize = 160;
pub const MELS: usize = 40;
/// Mel frames joined into one token, so a second of sound is 25 tokens.
pub const FRAMES_PER_TOKEN: usize = 4;

fn square(picture: image::RgbImage, size: usize) -> Vec<f32> {
    let resized = image::DynamicImage::ImageRgb8(picture)
        .resize_to_fill(size as u32, size as u32, FilterType::Triangle)
        .to_rgb8();
    resized.as_raw().iter().map(|v| *v as f32 / 127.5 - 1.0).collect()
}

/// A picture cropped square and scaled to `size`, as RGB values in [-1, 1] row by row.
pub fn picture(path: &Path, size: usize) -> Result<Vec<f32>> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(square(crate::vision::media::decode_image(&bytes)?, size))
}

/// `frames` evenly spaced frames of a video, each like [`picture`], one after another.
pub fn video(path: &Path, frames: usize, size: usize) -> Result<Vec<f32>> {
    let clip = crate::clipedit::read(path, true)?;
    let picked = crate::vision::media::pick(clip.frames.len(), frames);
    ensure!(picked.len() == frames, "{} has fewer than {frames} frames", path.display());
    let mut out = Vec::with_capacity(frames * size * size * 3);
    for i in picked {
        let f = &clip.frames[i];
        let rgb = rust_media_framework::scale::to_rgb(
            f,
            rust_media_framework::scale::Matrix::for_size(f.width, f.height),
            rust_media_framework::scale::Range::Limited,
        )?;
        let img = image::RgbImage::from_raw(f.width, f.height, rgb).context("a frame has the wrong size")?;
        out.extend(square(img, size));
    }
    Ok(out)
}

fn hz_to_mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz / 700.0).log10()
}

fn mel_to_hz(mel: f32) -> f32 {
    700.0 * (10f32.powf(mel / 2595.0) - 1.0)
}

/// Log-mel features of the first `seconds` of a sound file (WAV, MP3, FLAC, Ogg, Opus or the sound of a video),
/// padded with silence: `frames x MELS` values scaled to roughly [-1, 1] as Whisper does.
pub fn sound(path: &Path, seconds: f32) -> Result<Vec<f32>> {
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let decoded = crate::clipedit::read_sound(&data, ext.as_deref())
        .with_context(|| format!("{} is not a sound this app can read", path.display()))?;
    let mono = decoded.conform(RATE, 1);
    Ok(log_mel(&mono.samples, seconds))
}

/// Log-mel features of 16 kHz mono samples; see [`sound`].
pub fn log_mel(samples: &[f32], seconds: f32) -> Vec<f32> {
    let frames = (seconds * RATE as f32 / HOP as f32).round() as usize;
    let frames = frames.div_ceil(FRAMES_PER_TOKEN) * FRAMES_PER_TOKEN;
    let bins = WINDOW / 2 + 1;
    let hann: Vec<f32> =
        (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect();
    let (cos, sin): (Vec<f32>, Vec<f32>) = (0..bins * WINDOW)
        .map(|i| {
            let (k, n) = (i / WINDOW, i % WINDOW);
            let a = std::f32::consts::TAU * (k * n) as f32 / WINDOW as f32;
            (a.cos(), a.sin())
        })
        .unzip();
    let (low, high) = (hz_to_mel(0.0), hz_to_mel(RATE as f32 / 2.0));
    let edges: Vec<f32> = (0..MELS + 2)
        .map(|i| mel_to_hz(low + (high - low) * i as f32 / (MELS + 1) as f32) * WINDOW as f32 / RATE as f32)
        .collect();
    let mut out = vec![0.0f32; frames * MELS];
    for t in 0..frames {
        let start = t * HOP;
        let window: Vec<f32> = (0..WINDOW).map(|n| samples.get(start + n).copied().unwrap_or(0.0) * hann[n]).collect();
        let power: Vec<f32> = (0..bins)
            .map(|k| {
                let (mut re, mut im) = (0.0f32, 0.0f32);
                for (n, x) in window.iter().enumerate() {
                    re += x * cos[k * WINDOW + n];
                    im -= x * sin[k * WINDOW + n];
                }
                re * re + im * im
            })
            .collect();
        for m in 0..MELS {
            let (a, c, b) = (edges[m], edges[m + 1], edges[m + 2]);
            let mut energy = 0.0f32;
            for (k, pw) in power.iter().enumerate() {
                let f = k as f32;
                let w = if f > a && f <= c {
                    (f - a) / (c - a).max(1e-6)
                } else if f > c && f < b {
                    (b - f) / (b - c).max(1e-6)
                } else {
                    0.0
                };
                energy += w * pw;
            }
            out[t * MELS + m] = energy.max(1e-10).log10();
        }
    }
    let peak = out.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    out.iter_mut().for_each(|v| *v = ((*v).max(peak - 8.0) + 4.0) / 4.0);
    out
}

type V3 = [f32; 3];

/// Triangles of a GLB, OBJ or STL file.
fn triangles(path: &Path) -> Result<Vec<[V3; 3]>> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(bytes.len() <= 256 << 20, "{} is larger than 256 MB", path.display());
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    Ok(match ext.as_str() {
        "glb" => {
            let soup = crate::rigging::soup(&bytes)?;
            soup.triangles.iter().map(|t| t.map(|i| soup.positions[i as usize])).collect()
        }
        "obj" => {
            let text = String::from_utf8_lossy(&bytes);
            let mut vertices: Vec<V3> = Vec::new();
            let mut out = Vec::new();
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                match parts.next() {
                    Some("v") => {
                        let v: Vec<f32> = parts.take(3).filter_map(|x| x.parse().ok()).collect();
                        ensure!(v.len() == 3, "a vertex in {} has fewer than three numbers", path.display());
                        vertices.push([v[0], v[1], v[2]]);
                    }
                    Some("f") => {
                        let ids: Vec<usize> = parts
                            .filter_map(|p| p.split('/').next()?.parse::<i64>().ok())
                            .map(|i| if i < 0 { (vertices.len() as i64 + i) as usize } else { (i - 1) as usize })
                            .collect();
                        for k in 1..ids.len().saturating_sub(1) {
                            let get = |i: usize| vertices.get(i).copied().context("a face points past the vertices");
                            out.push([get(ids[0])?, get(ids[k])?, get(ids[k + 1])?]);
                        }
                    }
                    _ => {}
                }
            }
            out
        }
        "stl" => {
            if bytes.starts_with(b"solid") && bytes.windows(8).any(|w| w == b"endsolid") {
                let text = String::from_utf8_lossy(&bytes);
                let points: Vec<V3> = text
                    .lines()
                    .filter_map(|l| l.trim().strip_prefix("vertex"))
                    .map(|l| {
                        let v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        [
                            v.first().copied().unwrap_or(0.0),
                            v.get(1).copied().unwrap_or(0.0),
                            v.get(2).copied().unwrap_or(0.0),
                        ]
                    })
                    .collect();
                points.as_chunks::<3>().0.to_vec()
            } else {
                ensure!(bytes.len() >= 84, "{} is too short for an STL file", path.display());
                let count = u32::from_le_bytes(bytes[80..84].try_into()?) as usize;
                ensure!(bytes.len() >= 84 + count * 50, "{} is shorter than its triangle count", path.display());
                let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or([0; 4]));
                (0..count)
                    .map(|t| {
                        let at = 84 + t * 50 + 12;
                        [0, 1, 2].map(|v| [f(at + v * 12), f(at + v * 12 + 4), f(at + v * 12 + 8)])
                    })
                    .collect()
            }
        }
        other => bail!("3D files must be .glb, .obj or .stl, not .{other}"),
    })
}

/// A 3D model as an `n`³ occupancy grid in [-1, 1] (1 inside), centred and scaled to fit. Inside is decided by
/// counting surface crossings along each row, so closed models work best.
pub fn voxels(path: &Path, n: usize) -> Result<Vec<f32>> {
    let tris = triangles(path)?;
    ensure!(!tris.is_empty(), "{} has no triangles", path.display());
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in tris.iter().flatten() {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let centre = [0, 1, 2].map(|d| (lo[d] + hi[d]) / 2.0);
    let extent = (0..3).map(|d| hi[d] - lo[d]).fold(0.0f32, f32::max).max(1e-6) / 2.0;
    let tris: Vec<[V3; 3]> =
        tris.iter().map(|t| t.map(|p| [0, 1, 2].map(|d| (p[d] - centre[d]) / extent * 0.95))).collect();
    let cell = |i: usize| -1.0 + (i as f32 + 0.5) * 2.0 / n as f32;
    let mut grid = vec![-1.0f32; n * n * n];
    for j in 0..n {
        for k in 0..n {
            let (y, z) = (cell(j), cell(k));
            // Where the ray along x through (y, z) crosses each triangle.
            let mut hits: Vec<f32> = tris
                .iter()
                .filter_map(|[a, b, c]| {
                    let d = (b[1] - c[1]) * (a[2] - c[2]) + (c[2] - b[2]) * (a[1] - c[1]);
                    if d.abs() < 1e-12 {
                        return None;
                    }
                    let u = ((b[1] - c[1]) * (z - c[2]) + (c[2] - b[2]) * (y - c[1])) / d;
                    let v = ((c[1] - a[1]) * (z - c[2]) + (a[2] - c[2]) * (y - c[1])) / d;
                    let w = 1.0 - u - v;
                    (u >= 0.0 && v >= 0.0 && w >= 0.0).then(|| u * a[0] + v * b[0] + w * c[0])
                })
                .collect();
            hits.sort_by(f32::total_cmp);
            for i in 0..n {
                let x = cell(i);
                if hits.iter().filter(|h| **h < x).count() % 2 == 1 {
                    grid[(i * n + j) * n + k] = 1.0;
                }
            }
        }
    }
    Ok(grid)
}

fn rgb8(values: &[f32]) -> Vec<u8> {
    values.iter().map(|v| ((v.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8).collect()
}

/// A PNG of an RGB picture in [-1, 1], enlarged to at least 256 pixels so it is easy to look at.
pub fn png(values: &[f32], size: usize) -> Result<Vec<u8>> {
    let img =
        image::RgbImage::from_raw(size as u32, size as u32, rgb8(values)).context("the picture has the wrong size")?;
    let shown = (256 / size).max(1) as u32 * size as u32;
    let big = image::imageops::resize(&img, shown, shown, FilterType::Nearest);
    let mut out = Vec::new();
    big.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

/// A looping GIF (or, for a `.mp4` path, an H.264 MP4) of `frames` RGB pictures in [-1, 1] at 8 frames a second.
pub fn movie(values: &[f32], frames: usize, size: usize, mp4: bool) -> Result<Vec<u8>> {
    let per = size * size * 3;
    let shown = ((256 / size).max(1) * size) as u32;
    let pictures: Vec<image::RgbImage> = (0..frames)
        .map(|f| {
            let img = image::RgbImage::from_raw(size as u32, size as u32, rgb8(&values[f * per..(f + 1) * per]))
                .context("a frame has the wrong size")?;
            Ok(image::imageops::resize(&img, shown, shown, FilterType::Triangle))
        })
        .collect::<Result<_>>()?;
    if mp4 {
        let frames = pictures
            .into_iter()
            .map(|p| VideoFrame {
                width: shown,
                height: shown,
                format: PixelFormat::Rgb24,
                stride: shown * 3,
                data: p.into_raw(),
            })
            .collect();
        return crate::clipedit::mp4(&crate::clipedit::Clip { frames, fps: 8.0, sound: None });
    }
    let mut out = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut out, 10);
        encoder.set_repeat(image::codecs::gif::Repeat::Infinite)?;
        for p in pictures {
            let rgba = image::RgbaImage::from_raw(
                shown,
                shown,
                p.pixels().flat_map(|px| [px[0], px[1], px[2], 255]).collect(),
            )
            .context("a frame has the wrong size")?;
            encoder.encode_frame(image::Frame::from_parts(rgba, 0, 0, image::Delay::from_numer_denom_ms(125, 1)))?;
        }
    }
    Ok(out)
}

/// A GLB of the surface of an occupancy grid (positive inside), closed by an empty border.
pub fn glb(grid: &[f32], n: usize) -> Result<Vec<u8>> {
    let m = n + 2;
    let mut padded = vec![-1.0f32; m * m * m];
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                padded[((i + 1) * m + j + 1) * m + k + 1] = grid[(i * n + j) * n + k];
            }
        }
    }
    let mesh = crate::shapegen::surface(&padded, m)?;
    ensure!(!mesh.triangles.is_empty(), "the generated shape is empty; train longer or try another prompt");
    let normals = crate::studio::vertex_normals(&mesh.positions, &mesh.triangles);
    crate::studio::write(&mesh.positions, &normals, None, None, &mesh.triangles, None, 0.0, 0.6)
}
