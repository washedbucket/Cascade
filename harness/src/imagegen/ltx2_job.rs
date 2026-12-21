//! LTX-2 from the picture-making options; the model itself is `inference_diffusion::ltx2`.

use super::ltx2::*;
use anyhow::{Context, Result, ensure};

/// The whole job from the picture-making options: Gemma reads the prompt, then [`render`].
pub fn generate_ltx2(
    files: &super::Files,
    options: &super::Options,
    watch: &dyn super::Watch,
) -> Result<(super::Video, super::Report)> {
    let started = std::time::Instant::now();
    let gemma =
        files.text_encoder.as_deref().context("LTX-2 reads its prompt with Gemma 3 12B; add a Gemma 3 12B model")?;
    let name = files.model.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    let distilled = name.contains("distill");
    let guidance = if distilled || options.cfg <= 1.0 {
        Guidance::off()
    } else {
        Guidance { cfg: options.cfg, ..Guidance::dev() }
    };
    let text_length = 1024;
    watch.stage("Reading the prompt with Gemma");
    let mut texts = vec![options.prompt.as_str()];
    let negative = if guidance.cfg > 1.0 {
        if options.negative.trim().is_empty() {
            "worst quality, inconsistent motion, blurry, jittery, distorted"
        } else {
            options.negative.as_str()
        }
    } else {
        ""
    };
    if guidance.cfg > 1.0 {
        texts.push(negative);
    }
    let mut prompts = read_prompts(gemma, &texts, text_length)?;
    let uncond = (prompts.len() > 1).then(|| prompts.pop()).flatten();
    let prompt = prompts.pop().context("the prompt is empty")?;

    watch.stage("Loading the model");
    let mut paths: Vec<&std::path::Path> = vec![&files.model];
    for extra in [&files.vae, &files.audio_vae, &files.connectors].into_iter().flatten() {
        if extra != &files.model {
            paths.push(extra);
        }
    }
    let store = open(&paths)?;
    let (width, height) = (options.width / 32 * 32, options.height / 32 * 32);
    ensure!(width >= 32 && height >= 32, "LTX-2 videos are at least 32 pixels on a side");
    let frames = (options.frames.max(1) - 1) / 8 * 8 + 1;
    let fps = options.fps.max(1) as f32;
    let sigmas = if distilled {
        let mut s: Vec<f32> = DISTILLED_SIGMAS.iter().map(|v| *v as f32).collect();
        s.push(0.0);
        s
    } else {
        sigmas(options.steps.max(1), (frames - 1) / 8 * (height / 32) * (width / 32) + (height / 32) * (width / 32))
    };
    let plan = Plan {
        width,
        height,
        frames,
        fps,
        sigmas,
        guidance,
        text_length,
        seed: options.seed,
        noise: options.noise.clone(),
        perturbed_blocks: None,
    };
    let out = render(&store, &prompt, uncond.as_ref(), &plan, watch)?;
    let frames = out
        .frames
        .iter()
        .map(|p| {
            let n = out.width * out.height;
            (0..n * 3).map(|j| ((p[(j % 3) * n + j / 3].clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8).collect()
        })
        .collect();
    let steps = plan.sigmas.len() - 1;
    let report = super::Report {
        family: super::Family::Ltx2,
        width: out.width,
        height: out.height,
        steps,
        seconds: started.elapsed().as_secs_f32(),
        seed: options.seed,
    };
    let video = super::Video {
        frames,
        width: out.width,
        height: out.height,
        fps: options.fps.max(1),
        audio: Some(super::Soundtrack { channels: out.audio, rate: out.rate }),
    };
    Ok((video, report))
}
