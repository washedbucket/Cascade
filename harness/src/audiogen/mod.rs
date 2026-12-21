//! Sound made on this computer, written natively for Cascade's engine.
//!
//! Speech and voice cloning with Orpheus (a Llama-3 model the engine runs) and the SNAC codec.
//! Music from text with MusicGen (T5, the codebook decoder and EnCodec 32 kHz).
//! Stems (vocals, drums, bass, other…) with Hybrid Transformer Demucs.
//! Speech to text with Whisper (and fine-tunes in its layout).

use anyhow::{Context, Result};
use clap::Subcommand;
pub use inference_audio::{demucs, musicgen, nn, orpheus, snac, whisper};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// A sound model on this computer.
#[derive(Debug, Clone, Serialize)]
pub struct AudioModel {
    pub id: String,
    pub label: String,
    /// "speech" (named voices), "clone" (continues a reference voice), "music" or "stems".
    pub kind: &'static str,
    pub model: PathBuf,
    /// The SNAC codec Orpheus speaks through.
    pub codec: Option<PathBuf>,
    pub missing: Vec<String>,
}

fn file_name(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Whether a weights file belongs to sound making (so chat model lists can leave it out).
pub fn is_audio_file(p: &Path) -> bool {
    let n = file_name(p);
    n.contains("orpheus") || n.contains("snac") || n.contains("musicgen") || n.contains("demucs")
}

/// Sound models among `files` (model files found on disk), with Orpheus matched to the nearest SNAC codec.
pub fn models(files: &[PathBuf]) -> Vec<AudioModel> {
    let codecs: Vec<&PathBuf> = files.iter().filter(|p| file_name(p).contains("snac")).collect();
    let nearest = |model: &Path| -> Option<PathBuf> {
        let mut dir = model.parent();
        while let Some(d) = dir {
            if let Some(c) = codecs.iter().find(|c| c.starts_with(d)) {
                return Some((*c).clone());
            }
            dir = d.parent();
        }
        codecs.first().map(|c| (*c).clone())
    };
    let mut out = Vec::new();
    for path in files {
        let n = file_name(path);
        let label = path.file_stem().and_then(|s| s.to_str()).unwrap_or("model").replace(['_', '-'], " ");
        let (kind, codec) = if n.contains("orpheus") {
            (if n.contains("pretrained") { "clone" } else { "speech" }, nearest(path))
        } else if n.contains("musicgen") {
            ("music", None)
        } else if n.contains("demucs") && n.ends_with(".safetensors") {
            ("stems", None)
        } else {
            continue;
        };
        let missing = if matches!(kind, "speech" | "clone") && codec.is_none() {
            vec!["SNAC codec".to_string()]
        } else {
            Vec::new()
        };
        out.push(AudioModel {
            id: path.to_string_lossy().into_owned(),
            label,
            kind,
            model: path.clone(),
            codec,
            missing,
        });
    }
    out.sort_by_key(|a| a.label.to_lowercase());
    out
}

#[derive(Subcommand, Debug)]
pub enum AudioCommand {
    /// Write down what a recording (WAV) says, with a Whisper folder (model.safetensors and tokenizer.json).
    #[doc = " Write down what a recording (WAV) says, with a Whisper folder (model.safetensors and tokenizer.json)."]
    Transcribe {
        #[arg(long)]
        model: PathBuf,
        input: PathBuf,
        /// A language code such as en or tr; detected when left out.
        #[doc = " A language code such as en or tr; detected when left out."]
        #[arg(long)]
        language: Option<String>,
    },
    /// Read text aloud with an Orpheus model, in a named voice or a cloned one.
    #[doc = " Read text aloud with an Orpheus model, in a named voice or a cloned one."]
    Speak {
        #[arg(long)]
        model: PathBuf,
        /// The SNAC 24 kHz codec (pytorch_model.bin or safetensors).
        #[doc = " The SNAC 24 kHz codec (pytorch_model.bin or safetensors)."]
        #[arg(long)]
        snac: PathBuf,
        #[arg(long, short)]
        text: String,
        #[arg(long, default_value = "tara")]
        voice: String,
        /// A WAV clip of the voice to clone (pretrained model).
        #[doc = " A WAV clip of the voice to clone (pretrained model)."]
        #[arg(long)]
        reference: Option<PathBuf>,
        /// What the clip says.
        #[doc = " What the clip says."]
        #[arg(long, default_value = "")]
        transcript: String,
        #[arg(long, default_value_t = 0.6)]
        temperature: f32,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, short, default_value = "speech.wav")]
        out: PathBuf,
    },
    /// Music from a description with a MusicGen checkpoint (model.safetensors).
    #[doc = " Music from a description with a MusicGen checkpoint (model.safetensors)."]
    Compose {
        #[arg(long)]
        model: PathBuf,
        #[arg(long, short)]
        prompt: String,
        #[arg(long, default_value_t = 10.0)]
        seconds: f32,
        #[arg(long, default_value_t = 3.0)]
        cfg: f32,
        #[arg(long, default_value_t = 1.0)]
        temperature: f32,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, short, default_value = "music.wav")]
        out: PathBuf,
        /// Decoder heads and T5 head width, for small test models.
        #[doc = " Decoder heads and T5 head width, for small test models."]
        #[arg(long, hide = true, num_args = 2)]
        heads: Option<Vec<usize>>,
    },
    /// Split a song (WAV) into stems with a Hybrid Transformer Demucs model.
    #[doc = " Split a song (WAV) into stems with a Hybrid Transformer Demucs model."]
    Stems {
        #[arg(long)]
        model: PathBuf,
        input: PathBuf,
        /// Folder for one WAV per stem.
        #[doc = " Folder for one WAV per stem."]
        #[arg(long, short, default_value = "stems")]
        out: PathBuf,
    },
    /// SNAC codes (JSON, coarse level first) to a WAV, or a WAV to codes, for checking the codec.
    #[doc = " SNAC codes (JSON, coarse level first) to a WAV, or a WAV to codes, for checking the codec."]
    #[command(hide = true)]
    Codec {
        #[arg(long)]
        snac: PathBuf,
        #[arg(long)]
        codes: Option<PathBuf>,
        #[arg(long)]
        encode: Option<PathBuf>,
        #[arg(long, short)]
        out: PathBuf,
    },
}

struct Printer;
impl crate::imagegen::Watch for Printer {
    fn stage(&self, what: &str) {
        eprintln!("{what}…");
    }
}

/// A WAV file as mono samples at `rate`.
pub fn read_audio(path: &Path, rate: u32) -> Result<Vec<f32>> {
    let (samples, from) =
        nn::read_wav(&std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?)?;
    Ok(nn::resample(&samples, from, rate))
}

/// A WAV file as left and right channels at `rate` (mono files give the same signal twice).
pub fn read_stereo(path: &Path, rate: u32) -> Result<(Vec<f32>, Vec<f32>)> {
    let (channels, from) =
        nn::read_wav_channels(&std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?)?;
    let left = nn::resample(&channels[0], from, rate);
    let right = if channels.len() > 1 { nn::resample(&channels[1], from, rate) } else { left.clone() };
    Ok((left, right))
}

pub fn handle(_workspace: &Path, command: AudioCommand) -> Result<()> {
    match command {
        AudioCommand::Transcribe { model, input, language } => {
            let (audio, rate) = nn::read_wav(&std::fs::read(&input)?)?;
            println!("{}", whisper::transcribe(&model, &audio, rate, language.as_deref())?);
            Ok(())
        }
        AudioCommand::Speak { model, snac, text, voice, reference, transcript, temperature, seed, out } => {
            let codec = snac::Snac::load(&snac)?;
            let clip = reference.map(|p| read_audio(&p, codec.rate)).transpose()?;
            let request = orpheus::Request {
                text: &text,
                voice: if clip.is_some() { "" } else { &voice },
                reference: clip.as_deref().map(|c| (c, transcript.as_str())),
                temperature,
                seed,
            };
            let samples = orpheus::speak(&model, &codec, &request, &Printer)?;
            std::fs::write(&out, nn::wav(&samples, codec.rate))?;
            println!("{} s of speech in {}", samples.len() / codec.rate as usize, out.display());
            Ok(())
        }
        AudioCommand::Compose { model, prompt, seconds, cfg, temperature, seed, out, heads } => {
            let heads = heads.map(|h| (h[0], h[1]));
            let (samples, rate) = musicgen::compose(
                &model,
                &prompt,
                seconds,
                cfg,
                temperature,
                seed,
                heads,
                crate::imagegen::vocab::load,
                &Printer,
            )?;
            std::fs::write(&out, nn::wav(&samples, rate))?;
            println!("{:.1} s of music in {}", samples.len() as f32 / rate as f32, out.display());
            Ok(())
        }
        AudioCommand::Stems { model, input, out } => {
            let net = demucs::HtDemucs::load(&model)?;
            let (left, right) = read_stereo(&input, demucs::RATE)?;
            let stems = net.separate(&left, &right, &Printer)?;
            std::fs::create_dir_all(&out)?;
            for (name, [l, r]) in net.sources.iter().zip(stems) {
                std::fs::write(out.join(format!("{name}.wav")), nn::wav_stereo(&l, &r, demucs::RATE))?;
            }
            println!("{} stems in {}", net.sources.len(), out.display());
            Ok(())
        }
        AudioCommand::Codec { snac, codes, encode, out } => {
            let codec = snac::Snac::load(&snac)?;
            if let Some(input) = encode {
                let codes = codec.encode(&read_audio(&input, codec.rate)?)?;
                std::fs::write(&out, serde_json::to_string(&codes)?)?;
            } else {
                let codes: Vec<Vec<u32>> =
                    serde_json::from_slice(&std::fs::read(codes.context("give --codes or --encode")?)?)?;
                std::fs::write(&out, nn::wav(&codec.decode(&codes, None)?, codec.rate))?;
            }
            Ok(())
        }
    }
}
