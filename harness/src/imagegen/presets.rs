//! Ready-made looks for pictures and videos, in the style of Higgsfield: camera moves (dolly, crane, orbit, FPV…),
//! effects (bullet time, explode, levitate…) and picture styles, each a few words added to the prompt plus settings
//! that suit it, and stories: several shots made one after another, each starting on the last frame of the one
//! before so the scene and the people in it stay the same, joined into one video.
//!
//! The words are what open video models (Wan, LTX-2) were trained to follow; nothing here needs a special model.

use super::{Files, Options, Report, Video, Watch, generate_video};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// One look. `prompt` goes after the user's words, `negative` after theirs.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// "camera", "effect" or "style".
    pub group: &'static str,
    pub prompt: &'static str,
    pub negative: &'static str,
    /// Frames that suit the move (0 keeps the user's choice).
    pub frames: usize,
    /// Guidance that suits it (0 keeps the user's choice): strong moves need the prompt followed closely.
    pub cfg: f32,
}

const STEADY: &str = "shaky camera, jitter, static shot, frozen frame";
const CLEAN: &str = "blurry, low quality, distorted face, extra limbs, watermark, text";

pub const PRESETS: &[Preset] = &[
    // Camera moves.
    Preset {
        id: "dolly-in",
        name: "Dolly in",
        group: "camera",
        prompt: "the camera slowly dollies in toward the subject, smooth forward tracking shot, cinematic",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "dolly-out",
        name: "Dolly out",
        group: "camera",
        prompt: "the camera slowly pulls back away from the subject revealing the surroundings, smooth backward tracking shot",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "crash-zoom",
        name: "Crash zoom",
        group: "camera",
        prompt: "sudden fast crash zoom in on the subject's face, dramatic snap zoom",
        negative: "slow, static shot",
        frames: 33,
        cfg: 7.0,
    },
    Preset {
        id: "dolly-zoom",
        name: "Dolly zoom",
        group: "camera",
        prompt: "vertigo dolly zoom effect, the background stretches away while the subject stays the same size",
        negative: STEADY,
        frames: 49,
        cfg: 7.0,
    },
    Preset {
        id: "crane-up",
        name: "Crane up",
        group: "camera",
        prompt: "the camera cranes up and rises high above the scene, sweeping overhead reveal",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "crane-down",
        name: "Crane down",
        group: "camera",
        prompt: "the camera descends from high above down to eye level with the subject, smooth crane shot",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "orbit",
        name: "360 orbit",
        group: "camera",
        prompt: "the camera orbits around the subject in a smooth 360 degree arc, subject stays centered",
        negative: STEADY,
        frames: 65,
        cfg: 6.5,
    },
    Preset {
        id: "arc",
        name: "Arc left",
        group: "camera",
        prompt: "the camera arcs smoothly to the left around the subject, parallax background",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "pan",
        name: "Pan right",
        group: "camera",
        prompt: "slow horizontal pan to the right across the scene, steady tripod pan",
        negative: STEADY,
        frames: 49,
        cfg: 5.5,
    },
    Preset {
        id: "tilt-up",
        name: "Tilt up",
        group: "camera",
        prompt: "the camera tilts up slowly from the ground to the sky, revealing the full height",
        negative: STEADY,
        frames: 49,
        cfg: 5.5,
    },
    Preset {
        id: "whip-pan",
        name: "Whip pan",
        group: "camera",
        prompt: "fast whip pan with motion blur, energetic transition",
        negative: "slow, static shot",
        frames: 33,
        cfg: 6.5,
    },
    Preset {
        id: "handheld",
        name: "Handheld",
        group: "camera",
        prompt: "handheld camera following the subject, natural documentary sway, close and intimate",
        negative: "tripod, static shot",
        frames: 49,
        cfg: 5.0,
    },
    Preset {
        id: "fpv",
        name: "FPV drone",
        group: "camera",
        prompt: "fast FPV drone shot diving and weaving through the scene, dynamic first person flight",
        negative: "static shot, slow",
        frames: 65,
        cfg: 6.5,
    },
    Preset {
        id: "aerial",
        name: "Aerial",
        group: "camera",
        prompt: "wide aerial drone shot slowly gliding over the landscape, establishing shot",
        negative: STEADY,
        frames: 65,
        cfg: 5.5,
    },
    Preset {
        id: "low-angle",
        name: "Low angle",
        group: "camera",
        prompt: "low angle hero shot looking up at the subject, the camera pushes in slowly, powerful",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "overhead",
        name: "Top down",
        group: "camera",
        prompt: "top down overhead shot looking straight down, the camera slowly rotates",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "follow",
        name: "Follow",
        group: "camera",
        prompt: "the camera follows behind the subject as they move forward, smooth steadicam tracking",
        negative: STEADY,
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "rack-focus",
        name: "Rack focus",
        group: "camera",
        prompt: "rack focus from the foreground to the subject in the background, shallow depth of field",
        negative: STEADY,
        frames: 33,
        cfg: 5.5,
    },
    // Effects.
    Preset {
        id: "bullet-time",
        name: "Bullet time",
        group: "effect",
        prompt: "bullet time effect, time frozen mid action while the camera sweeps around the subject, particles hanging in the air",
        negative: STEADY,
        frames: 65,
        cfg: 7.0,
    },
    Preset {
        id: "slow-motion",
        name: "Slow motion",
        group: "effect",
        prompt: "dramatic slow motion, every detail visible, high frame rate look",
        negative: "fast motion, time lapse",
        frames: 49,
        cfg: 6.0,
    },
    Preset {
        id: "timelapse",
        name: "Time-lapse",
        group: "effect",
        prompt: "time-lapse, clouds racing across the sky, light changing quickly from day to night",
        negative: "slow motion",
        frames: 65,
        cfg: 6.0,
    },
    Preset {
        id: "explode",
        name: "Explode",
        group: "effect",
        prompt: "the subject bursts apart in a spectacular explosion of fragments and sparks, debris flying toward the camera",
        negative: CLEAN,
        frames: 49,
        cfg: 7.5,
    },
    Preset {
        id: "disintegrate",
        name: "Disintegrate",
        group: "effect",
        prompt: "the subject disintegrates into drifting dust and ash particles carried away by the wind",
        negative: CLEAN,
        frames: 49,
        cfg: 7.5,
    },
    Preset {
        id: "levitate",
        name: "Levitate",
        group: "effect",
        prompt: "the subject slowly levitates off the ground, floating weightlessly, hair and clothes drifting upward",
        negative: CLEAN,
        frames: 49,
        cfg: 7.0,
    },
    Preset {
        id: "melt",
        name: "Melt",
        group: "effect",
        prompt: "the subject melts and drips like liquid wax, surreal",
        negative: CLEAN,
        frames: 49,
        cfg: 7.5,
    },
    Preset {
        id: "on-fire",
        name: "Set on fire",
        group: "effect",
        prompt: "flames ignite and engulf the scene, glowing embers rising, intense firelight",
        negative: CLEAN,
        frames: 49,
        cfg: 7.0,
    },
    Preset {
        id: "freeze",
        name: "Freeze",
        group: "effect",
        prompt: "frost spreads across everything and the scene freezes into ice crystals",
        negative: CLEAN,
        frames: 49,
        cfg: 7.0,
    },
    Preset {
        id: "morph",
        name: "Morph",
        group: "effect",
        prompt: "seamless morphing transformation, the shape flows smoothly into a new form",
        negative: CLEAN,
        frames: 49,
        cfg: 7.0,
    },
    Preset {
        id: "glitch",
        name: "Glitch",
        group: "effect",
        prompt: "digital glitch effect, RGB split, datamosh flicker, scanlines",
        negative: "clean, smooth",
        frames: 33,
        cfg: 6.5,
    },
    Preset {
        id: "portal",
        name: "Portal",
        group: "effect",
        prompt: "a glowing swirling portal opens in the air and light pours out",
        negative: CLEAN,
        frames: 49,
        cfg: 7.0,
    },
    Preset {
        id: "rain",
        name: "Rain",
        group: "effect",
        prompt: "heavy rain begins to fall, wet reflective surfaces, droplets splashing",
        negative: CLEAN,
        frames: 49,
        cfg: 6.0,
    },
    // Picture styles (also usable on videos).
    Preset {
        id: "cinematic",
        name: "Cinematic",
        group: "style",
        prompt: "cinematic film still, anamorphic lens, shallow depth of field, color graded, 35mm film grain",
        negative: CLEAN,
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "portrait",
        name: "Studio portrait",
        group: "style",
        prompt: "professional studio portrait, softbox lighting, 85mm lens, sharp eyes, detailed skin",
        negative: CLEAN,
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "fashion",
        name: "Fashion editorial",
        group: "style",
        prompt: "high fashion editorial photograph, bold styling, magazine cover lighting",
        negative: CLEAN,
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "vhs",
        name: "VHS",
        group: "style",
        prompt: "1990s VHS camcorder footage, washed colors, tape noise, date stamp look",
        negative: "sharp digital",
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "noir",
        name: "Film noir",
        group: "style",
        prompt: "black and white film noir, hard shadows, venetian blind light, moody",
        negative: "color",
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "anime",
        name: "Anime",
        group: "style",
        prompt: "anime style, clean line art, cel shading, vibrant colors",
        negative: "photo, realistic",
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "clay",
        name: "Claymation",
        group: "style",
        prompt: "stop motion claymation, handmade plasticine look, soft studio light",
        negative: "photo, realistic",
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "3d",
        name: "3D render",
        group: "style",
        prompt: "polished 3D render, soft global illumination, subsurface scattering, octane look",
        negative: "flat, sketch",
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "neon",
        name: "Neon night",
        group: "style",
        prompt: "neon-lit city night, cyan and magenta glow, wet streets, cyberpunk mood",
        negative: CLEAN,
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "golden-hour",
        name: "Golden hour",
        group: "style",
        prompt: "golden hour sunlight, warm backlight, long soft shadows, lens flare",
        negative: CLEAN,
        frames: 0,
        cfg: 0.0,
    },
    Preset {
        id: "polaroid",
        name: "Polaroid",
        group: "style",
        prompt: "instant film photograph, faded colors, soft vignette, nostalgic",
        negative: "sharp digital",
        frames: 0,
        cfg: 0.0,
    },
];

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

fn join(a: &str, b: &str) -> String {
    match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, _) => b.trim().to_string(),
        (_, true) => a.trim().to_string(),
        _ => format!("{}, {}", a.trim().trim_end_matches([',', '.']), b.trim()),
    }
}

/// `options` with the looks in `ids` added (unknown ids are an error, so a typo is not silently ignored).
/// When several looks suggest frames or guidance, the largest wins.
pub fn apply(options: &Options, ids: &[String]) -> Result<Options> {
    let mut out = options.clone();
    let (mut frames, mut cfg) = (0, 0.0f32);
    for id in ids {
        let p = find(id).ok_or_else(|| anyhow::anyhow!("there is no look called {id:?}"))?;
        out.prompt = join(&out.prompt, p.prompt);
        out.negative = join(&out.negative, p.negative);
        frames = frames.max(p.frames);
        cfg = cfg.max(p.cfg);
    }
    // A suggestion only replaces the defaults: if the user moved the slider themselves, theirs stays.
    let default = Options::default();
    if frames > 0 && options.frames == default.frames {
        out.frames = frames;
    }
    if cfg > 0.0 && options.cfg == default.cfg {
        out.cfg = cfg;
    }
    Ok(out)
}

/// One shot of a story.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Shot {
    pub prompt: String,
    #[serde(default)]
    pub looks: Vec<String>,
    /// Frames for this shot (0 uses the story's).
    #[serde(default)]
    pub frames: usize,
}

/// The last frame of `video` as a PNG, to start the next shot on.
fn last_frame(video: &Video) -> Result<Vec<u8>> {
    let frame = video.frames.last().ok_or_else(|| anyhow::anyhow!("the shot has no frames"))?;
    let img = image::RgbImage::from_raw(video.width as u32, video.height as u32, frame.clone())
        .ok_or_else(|| anyhow::anyhow!("the frame size does not match"))?;
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(png)
}

/// Makes `shots` in turn and joins them. The first shot starts on `options.init` when given (or from the prompt
/// alone on a text-to-video model); every later one starts on the last frame of the one before, which keeps the
/// scene continuous on picture-to-video models (Wan I2V, TI2V, LTX-2). The repeated first frame of each later
/// shot is dropped so the joins do not stutter. `style` is added to every shot so they share one look.
pub fn story(
    files: &Files,
    options: &Options,
    style: &[String],
    shots: &[Shot],
    watch: &dyn Watch,
) -> Result<(Video, Vec<Report>)> {
    ensure!(!shots.is_empty(), "a story needs at least one shot");
    ensure!(shots.len() <= 12, "a story can have at most 12 shots");
    let mut joined: Option<Video> = None;
    let mut reports = Vec::new();
    let mut start = options.init.clone();
    for (i, shot) in shots.iter().enumerate() {
        if watch.cancelled() {
            anyhow::bail!("stopped");
        }
        watch.stage(&format!("Shot {} of {}", i + 1, shots.len()));
        let mut base = options.clone();
        base.prompt = join(&options.prompt, &shot.prompt);
        if shot.frames > 0 {
            base.frames = shot.frames;
        }
        // Each shot gets its own seed so they do not all move alike, but the same story gives the same film.
        base.seed = options.seed.wrapping_add(i as u64 * 7919);
        base.init = start.clone();
        base.last = None;
        let looks: Vec<String> = style.iter().chain(&shot.looks).cloned().collect();
        let opts = apply(&base, &looks)?;
        let (video, report) = generate_video(files, &opts, watch)?;
        reports.push(report);
        start = Some(last_frame(&video)?);
        joined = Some(match joined {
            None => video,
            Some(mut all) => {
                ensure!(
                    all.width == video.width && all.height == video.height,
                    "shot {} came out a different size",
                    i + 1
                );
                let skip = usize::from(video.frames.len() > 1);
                all.frames.extend(video.frames.into_iter().skip(skip));
                if let (Some(a), Some(b)) = (all.audio.as_mut(), video.audio) {
                    for (x, y) in a.channels.iter_mut().zip(b.channels) {
                        x.extend(y);
                    }
                }
                all
            }
        });
    }
    Ok((joined.expect("at least one shot"), reports))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = PRESETS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), PRESETS.len());
    }

    #[test]
    fn looks_add_words_and_respect_user_settings() {
        let mut o = Options { prompt: "a fox in snow.".into(), ..Options::default() };
        let a = apply(&o, &["orbit".into(), "cinematic".into()]).unwrap();
        assert!(a.prompt.starts_with("a fox in snow, the camera orbits"));
        assert!(a.prompt.contains("anamorphic"));
        assert_eq!(a.frames, 65);
        o.frames = 17;
        assert_eq!(apply(&o, &["orbit".into()]).unwrap().frames, 17);
        assert!(apply(&o, &["nope".into()]).is_err());
    }
}
