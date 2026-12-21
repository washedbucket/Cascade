//! Video and sound edits in Cascade's own media framework, so no outside program runs. A clip is decoded in Rust
//! (H.264, HEVC, VP8/9 or AV1 video; AAC, MP3, Opus, Vorbis, FLAC or PCM sound), edited as frames and samples, and
//! written back as WebM (AV1 and Opus), MP4 (H.264 and Opus), M4A (AAC) or a PNG still.

use anyhow::{Context, Result, bail, ensure};
use rmf::core::{PixelFormat, VideoFrame};
use rust_media_framework as rmf;
use std::path::Path;

/// Half an hour at 30 frames a second: past this a clip is too long to hold decoded in memory.
const MOST_FRAMES: usize = 54_000;

#[derive(Debug, Clone)]
pub struct Sound {
    /// Interleaved samples in -1..1.
    pub samples: Vec<f32>,
    pub rate: u32,
    pub channels: u32,
}

impl Sound {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate.max(1) as f64
    }

    fn at(&self, seconds: f64) -> usize {
        ((seconds.max(0.0) * self.rate as f64).round() as usize).min(self.frames())
    }

    /// The same sound at another rate and channel count.
    pub fn conform(&self, rate: u32, channels: u32) -> Sound {
        let from = self.channels.max(1) as usize;
        let to = channels.max(1) as usize;
        let mixed: Vec<f32> = if from == to {
            self.samples.clone()
        } else {
            self.samples
                .chunks(from)
                .flat_map(|f| {
                    let mean = f.iter().sum::<f32>() / from as f32;
                    (0..to).map(move |c| if to == 1 { mean } else { f.get(c).copied().unwrap_or(mean) })
                })
                .collect()
        };
        let samples = if self.rate == rate { mixed } else { rmf::dsp::resample(&mixed, to, self.rate, rate) };
        Sound { samples, rate, channels: to as u32 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Clip {
    /// Frames in display order; empty for a sound.
    pub frames: Vec<VideoFrame>,
    pub fps: f64,
    pub sound: Option<Sound>,
}

impl Clip {
    pub fn is_video(&self) -> bool {
        !self.frames.is_empty()
    }

    pub fn seconds(&self) -> f64 {
        if self.is_video() {
            self.frames.len() as f64 / self.fps
        } else {
            self.sound.as_ref().map_or(0.0, Sound::seconds)
        }
    }

    fn frame_at(&self, seconds: f64) -> usize {
        ((seconds.max(0.0) * self.fps).round() as usize).min(self.frames.len())
    }
}

fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase())
}

/// Reads the sound of any file the framework decodes; `None` when it has none.
pub fn read_sound(data: &[u8], extension: Option<&str>) -> Option<Sound> {
    let decoded = rmf::audiodec::decode(data.to_vec(), extension).ok()?;
    (!decoded.samples.is_empty() && decoded.channels > 0).then_some(Sound {
        samples: decoded.samples,
        rate: decoded.sample_rate,
        channels: decoded.channels,
    })
}

/// Decodes a clip; `video` asks for its pictures too.
pub fn read(path: &Path, video: bool) -> Result<Clip> {
    let data = std::fs::read(path).with_context(|| format!("{} could not be read", path.display()))?;
    let ext = extension(path);
    let sound = read_sound(&data, ext.as_deref());
    if !video {
        ensure!(sound.is_some(), "this sound could not be decoded");
        return Ok(Clip { sound, ..Clip::default() });
    }
    let track = rmf::videodec::demux(&data, ext.as_deref()).context("this video could not be read")?;
    ensure!(
        track.packets.len() <= MOST_FRAMES,
        "this video is longer than half an hour; keep a shorter part of it first"
    );
    let frames = rmf::videodec::decode_track(&track).context("this video could not be decoded")?;
    ensure!(!frames.is_empty(), "this video has no pictures");
    let fps = if track.fps.is_finite() && track.fps > 0.0 { track.fps } else { 30.0 };
    Ok(Clip { frames, fps, sound })
}

fn span(start: f64, end: f64) -> Result<()> {
    ensure!(
        start.is_finite() && end.is_finite() && start >= 0.0 && end > start && end - start >= 0.05,
        "choose a time range with the end after the start"
    );
    Ok(())
}

/// Keeps or drops the time range in both the pictures and the sound.
pub fn cut(clip: &mut Clip, start: f64, end: f64, keep: bool) -> Result<()> {
    span(start, end)?;
    if clip.is_video() {
        let (a, b) = (clip.frame_at(start), clip.frame_at(end));
        ensure!(b > a, "that range holds no pictures");
        if keep {
            clip.frames = clip.frames.drain(a..b).collect();
        } else {
            clip.frames.drain(a..b);
            ensure!(!clip.frames.is_empty(), "cutting that range would leave nothing");
        }
    }
    if let Some(s) = clip.sound.as_mut() {
        let ch = s.channels as usize;
        let (a, b) = (s.at(start), s.at(end));
        if keep {
            s.samples = s.samples[a * ch..b * ch].to_vec();
        } else {
            s.samples.drain(a * ch..b * ch);
        }
    }
    ensure!(clip.is_video() || clip.sound.as_ref().is_some_and(|s| s.frames() > 0), "that leaves no sound");
    Ok(())
}

/// Multiplies the sound in a range by a gain (0 mutes it).
pub fn gain(sound: &mut Sound, start: f64, end: f64, gain: f32) -> Result<()> {
    span(start, end)?;
    let ch = sound.channels as usize;
    let (a, b) = (sound.at(start), sound.at(end));
    sound.samples[a * ch..b * ch].iter_mut().for_each(|v| *v *= gain);
    Ok(())
}

/// Plays faster or slower; the sound keeps its pitch.
pub fn speed(clip: &mut Clip, factor: f64) -> Result<()> {
    ensure!(factor.is_finite() && (0.5..=2.0).contains(&factor), "speed is 0.5 to 2 times");
    if clip.is_video() {
        let n = clip.frames.len();
        let count = ((n as f64 / factor).round() as usize).max(1);
        clip.frames = (0..count).map(|i| clip.frames[((i as f64 * factor) as usize).min(n - 1)].clone()).collect();
    }
    if let Some(s) = clip.sound.as_mut() {
        s.samples = rmf::dsp::time_stretch(&s.samples, s.channels as usize, s.rate as f64, factor);
    }
    Ok(())
}

/// Darkens the pictures toward black over the first (or last) seconds, and fades the sound with them.
pub fn fade(clip: &mut Clip, seconds: f64, out: bool) -> Result<()> {
    ensure!(seconds.is_finite() && (0.1..=60.0).contains(&seconds), "fades are 0.1 to 60 seconds");
    if clip.is_video() {
        let n = clip.frames.len();
        let count = ((seconds * clip.fps).round() as usize).clamp(1, n);
        for i in 0..count {
            let index = if out { n - count + i } else { i };
            let t = if out { 1.0 - (i as f32 + 1.0) / count as f32 } else { i as f32 / count as f32 };
            darken(&mut clip.frames[index], t);
        }
    }
    if let Some(s) = clip.sound.as_mut() {
        let frames = ((seconds * s.rate as f64) as usize).min(s.frames());
        rmf::dsp::fade(
            &mut s.samples,
            s.channels as usize,
            frames,
            out,
            if out { rmf::dsp::Curve::Exponential } else { rmf::dsp::Curve::Smooth },
        );
    }
    Ok(())
}

/// Scales a frame toward black: `amount` 1 leaves it, 0 is black.
fn darken(frame: &mut VideoFrame, amount: f32) {
    let amount = amount.clamp(0.0, 1.0);
    match frame.format {
        PixelFormat::Yuv420P | PixelFormat::Yuv422P | PixelFormat::Yuv444P => {
            let luma = (frame.stride.max(frame.width) as usize * frame.height as usize).min(frame.data.len());
            let (y, chroma) = frame.data.split_at_mut(luma);
            y.iter_mut().for_each(|v| *v = (16.0 + (*v as f32 - 16.0).max(0.0) * amount) as u8);
            chroma.iter_mut().for_each(|v| *v = (128.0 + (*v as f32 - 128.0) * amount) as u8);
        }
        _ => frame.data.iter_mut().for_each(|v| *v = (*v as f32 * amount) as u8),
    }
}

/// Evens out loudness to -16 LUFS with the true peak under -1.5 dB, as podcasts and streaming use.
pub fn normalize(sound: &mut Sound) {
    rmf::dsp::normalize_loudness(&mut sound.samples, sound.channels as usize, sound.rate as f64, -16.0, -1.5);
}

/// Removes steady background noise. The noise print comes from the quietest half second of the sound.
pub fn denoise(sound: &mut Sound) {
    let ch = sound.channels as usize;
    let window = (sound.rate as usize / 2).max(1);
    let frames = sound.frames();
    let print = if frames <= window {
        sound.samples.clone()
    } else {
        let step = (window / 2).max(1);
        let quietest = (0..=frames - window)
            .step_by(step)
            .min_by(|&a, &b| {
                let energy = |at: usize| sound.samples[at * ch..(at + window) * ch].iter().map(|v| v * v).sum::<f32>();
                energy(a).total_cmp(&energy(b))
            })
            .unwrap_or(0);
        sound.samples[quietest * ch..(quietest + window) * ch].to_vec()
    };
    let profile = rmf::dsp::noise_profile(&print, ch);
    rmf::dsp::reduce_noise(&mut sound.samples, ch, &profile, 18.0, 1.5);
}

/// Lays another sound over this one from `at` seconds, `decibels` louder or quieter; with `replace` it takes the
/// place of the clip's own sound. The clip keeps its length.
pub fn soundtrack(clip: &mut Clip, track: &Sound, at: f64, decibels: f32, replace: bool) -> Result<()> {
    ensure!(at.is_finite() && (0.0..=86_400.0).contains(&at), "start the sound between 0 and 24 hours");
    ensure!(decibels.is_finite() && (-40.0..=20.0).contains(&decibels), "the added sound's volume is -40 to 20 dB");
    let (rate, channels) = clip.sound.as_ref().map_or((48_000, track.channels.min(2)), |s| (s.rate, s.channels));
    let length = if clip.is_video() {
        (clip.seconds() * rate as f64).round() as usize
    } else {
        clip.sound.as_ref().map_or(0, Sound::frames)
    };
    let laid = track.conform(rate, channels);
    let mut base = match (&clip.sound, replace) {
        (Some(s), false) => s.clone(),
        _ => Sound { samples: vec![0.0; length * channels as usize], rate, channels },
    };
    base.samples.resize(length.max(base.frames()) * channels as usize, 0.0);
    let gain = 10f32.powf(decibels / 20.0);
    let from = base.at(at);
    rmf::dsp::mix_into(&mut base.samples, &laid.samples, channels as usize, from, gain, 0.0);
    clip.sound = Some(base);
    Ok(())
}

/// The picture at a time, as a PNG.
pub fn still(clip: &Clip, at: f64) -> Result<Vec<u8>> {
    ensure!(clip.is_video(), "that edit is only for videos");
    ensure!(at.is_finite() && at >= 0.0, "choose a time in the video");
    let frame = &clip.frames[clip.frame_at(at).min(clip.frames.len() - 1)];
    let rgb =
        rmf::scale::to_rgb(frame, rmf::scale::Matrix::for_size(frame.width, frame.height), rmf::scale::Range::Limited)?;
    let image = image::RgbImage::from_raw(frame.width, frame.height, rgb).context("the picture has the wrong size")?;
    let mut png = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(png)
}

fn fps_ratio(fps: f64) -> (u32, u32) {
    let rounded = fps.round();
    if (fps - rounded).abs() < 1e-3 { (rounded.max(1.0) as u32, 1) } else { ((fps * 1001.0).round() as u32, 1001) }
}

/// WebM with AV1 pictures and, when there is sound, an Opus track.
pub fn webm(clip: &Clip) -> Result<Vec<u8>> {
    ensure!(clip.is_video(), "there are no pictures to write");
    let (num, den) = fps_ratio(clip.fps);
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    let video = rmf::av1::encode(
        &clip.frames,
        num,
        den,
        rmf::av1::EncodeOptions { speed: 9, quantizer: 90, threads, ..Default::default() },
    )?;
    let audio = match &clip.sound {
        Some(s) if s.frames() > 0 => Some(
            rmf::opus::encode_packets(&s.samples, s.rate, s.channels.min(2), 128_000).map_err(anyhow::Error::from)?,
        ),
        _ => None,
    };
    Ok(video.to_webm(audio.as_ref())?)
}

fn yuv420(frame: &VideoFrame) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let tight = if frame.format == PixelFormat::Yuv420P && frame.stride as usize <= w {
        frame.clone()
    } else {
        let rgb_frame = VideoFrame {
            width: frame.width,
            height: frame.height,
            format: PixelFormat::Rgb24,
            data: rmf::scale::to_rgb(
                frame,
                rmf::scale::Matrix::for_size(frame.width, frame.height),
                rmf::scale::Range::Limited,
            )?,
            stride: frame.width * 3,
        };
        rmf::scale::convert(
            &rgb_frame,
            PixelFormat::Yuv420P,
            rmf::scale::Matrix::for_size(frame.width, frame.height),
            rmf::scale::Range::Limited,
        )?
    };
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let data = &tight.data;
    ensure!(data.len() >= w * h + 2 * cw * ch, "a picture is shorter than its size says");
    Ok((
        data[..w * h].to_vec(),
        data[w * h..w * h + cw * ch].to_vec(),
        data[w * h + cw * ch..w * h + 2 * cw * ch].to_vec(),
    ))
}

/// Copies a plane into a larger one, repeating the last row and column.
fn pad(plane: &[u8], w: usize, h: usize, to_w: usize, to_h: usize) -> Vec<u8> {
    let mut out = vec![0u8; to_w * to_h];
    for y in 0..to_h {
        let row = &plane[y.min(h - 1) * w..y.min(h - 1) * w + w];
        out[y * to_w..y * to_w + w].copy_from_slice(row);
        let last = row[w - 1];
        out[y * to_w + w..(y + 1) * to_w].fill(last);
    }
    out
}

fn nal(kind: u8, rbsp: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend(rmf::h264enc::escape_rbsp(rbsp));
    out
}

/// MP4 with H.264 pictures (every frame intra-coded) and, when there is sound, an Opus track.
pub fn mp4(clip: &Clip) -> Result<Vec<u8>> {
    ensure!(clip.is_video(), "there are no pictures to write");
    let first = &clip.frames[0];
    let (w, h) = ((first.width as usize) & !1, (first.height as usize) & !1);
    ensure!(w >= 16 && h >= 16, "the video is too small for H.264");
    // Macroblocks cover the whole picture (odd sizes too); the crop shows its even-sized part.
    let (mb_w, mb_h) = ((first.width as usize).div_ceil(16), (first.height as usize).div_ceil(16));
    let (cw, ch) = (mb_w * 16, mb_h * 16);
    let sps = nal(
        0x67,
        &rmf::h264enc::encode_sps_bt709(mb_w as u32, mb_h as u32, ((cw - w) / 2) as u32, ((ch - h) / 2) as u32),
    );
    let pps = nal(0x68, &rmf::h264enc::encode_pps());
    let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xFF, 0xE1];
    avcc.extend((sps.len() as u16).to_be_bytes());
    avcc.extend(&sps);
    avcc.push(1);
    avcc.extend((pps.len() as u16).to_be_bytes());
    avcc.extend(&pps);
    let mut writer = rmf::mp4::Writer::new(std::io::Cursor::new(Vec::new()))?;
    let timescale = 90_000u32;
    let video = writer.add_track(rmf::mp4::TrackSetup::H264 { width: w as u32, height: h as u32, avcc }, timescale);
    let audio = match &clip.sound {
        Some(s) if s.frames() > 0 => {
            let encoded = rmf::opus::encode_packets(&s.samples, s.rate, s.channels.min(2), 128_000)?;
            let track = writer.add_track(
                rmf::mp4::TrackSetup::Opus {
                    sample_rate: 48_000,
                    channels: s.channels.min(2),
                    head: encoded.head.bytes(),
                },
                48_000,
            );
            Some((track, encoded))
        }
        _ => None,
    };
    let duration = (timescale as f64 / clip.fps).round() as u32;
    let mut encoder = rmf::h264enc::IntraEncoder::new(mb_w as u32, mb_h as u32, 24);
    for frame in &clip.frames {
        let (y, u, v) = yuv420(frame)?;
        let (fw, fh) = (frame.width as usize, frame.height as usize);
        ensure!(fw <= cw && fh <= ch, "the video changes size partway through");
        let (y, u, v) = (
            pad(&y, fw, fh, cw, ch),
            pad(&u, fw.div_ceil(2), fh.div_ceil(2), cw / 2, ch / 2),
            pad(&v, fw.div_ceil(2), fh.div_ceil(2), cw / 2, ch / 2),
        );
        let annex_b = encoder.encode_idr(&y, &u, &v, cw as u32, ch as u32)?;
        let body = annex_b.get(4..).context("the encoder wrote an empty picture")?;
        let mut sample = Vec::with_capacity(body.len() + 4);
        sample.extend((body.len() as u32).to_be_bytes());
        sample.extend(body);
        writer.write_sample(video, &sample, duration, 0, true)?;
    }
    if let Some((track, encoded)) = audio {
        let mut previous = 0i64;
        for (packet, granule) in &encoded.packets {
            let length = (granule - previous).max(0) as u32;
            previous = *granule;
            writer.write_sample(track, packet, length.max(1), 0, true)?;
        }
    }
    Ok(writer.finish()?.into_inner())
}

/// AAC in an .m4a file.
pub fn m4a(sound: &Sound) -> Result<Vec<u8>> {
    ensure!(sound.frames() > 0, "there is no sound to write");
    Ok(rmf::audioenc::encode(rmf::audioenc::Format::M4a, &sound.samples, sound.rate, sound.channels, 192_000)?)
}

/// 16-bit WAV.
pub fn wav(sound: &Sound) -> Result<Vec<u8>> {
    ensure!(sound.frames() > 0, "there is no sound to write");
    Ok(rmf::audioenc::encode(rmf::audioenc::Format::Wav, &sound.samples, sound.rate, sound.channels, 0)?)
}

/// An animated GIF of a stretch of the video, `width` pixels wide at 12 pictures a second.
pub fn gif(clip: &Clip, start: f64, seconds: f64, width: u32) -> Result<Vec<u8>> {
    ensure!(clip.is_video(), "that edit is only for videos");
    ensure!((16..=1920).contains(&width), "GIF width between 16 and 1920");
    ensure!(seconds > 0.0 && seconds <= 60.0, "GIFs are at most 60 seconds");
    let first = &clip.frames[0];
    let height = ((first.height as f64 * width as f64 / first.width.max(1) as f64).round() as u32).max(2);
    let mut out = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut out, 10);
        encoder.set_repeat(image::codecs::gif::Repeat::Infinite)?;
        let steps = ((seconds * 12.0).round() as usize).max(1);
        for i in 0..steps {
            let at = clip.frame_at(start + i as f64 / 12.0);
            if at >= clip.frames.len() {
                break;
            }
            let scaled = rmf::scale::scale(&clip.frames[at], width, height, rmf::scale::Filter::Lanczos)?;
            let rgb = rmf::scale::to_rgb(
                &scaled,
                rmf::scale::Matrix::for_size(scaled.width, scaled.height),
                rmf::scale::Range::Limited,
            )?;
            let rgba: Vec<u8> = rgb.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            let picture = image::RgbaImage::from_raw(width, height, rgba).context("the picture has the wrong size")?;
            encoder.encode_frame(image::Frame::from_parts(
                picture,
                0,
                0,
                image::Delay::from_numer_denom_ms(1000, 12),
            ))?;
        }
    }
    if out.is_empty() {
        bail!("that stretch of the video holds no pictures");
    }
    Ok(out)
}
