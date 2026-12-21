//! Voice: speaking answers with the system voice, a provider or Orpheus on this computer, speech-friendly text, and
//! answers spoken in order as they stream.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SYSTEM_TIMEOUT: Duration = Duration::from_secs(120);
pub const MAX_SPOKEN_CHARS: usize = 20_000;
const CHUNK_CHARS: usize = 3500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Engine {
    System,
    /// Orpheus on this computer through Cascade's own engine (the voice pack from the Audio page).
    Local,
    Provider {
        provider: String,
        model: String,
    },
    Off,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Sounds {
    pub enabled: bool,
    pub done: bool,
    pub approval: bool,
    pub error: bool,
    pub volume: f32,
}

impl Default for Sounds {
    fn default() -> Self {
        Self { enabled: true, done: true, approval: true, error: true, volume: 0.6 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub speech: Engine,
    pub listening: Engine,
    pub voice: Option<String>,
    pub rate: i8,
    pub language: Option<String>,
    pub allow_cloud: bool,
    pub read_answers: bool,
    pub sounds: Sounds,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            speech: Engine::Local,
            listening: Engine::System,
            voice: None,
            rate: 0,
            language: None,
            allow_cloud: false,
            read_answers: false,
            sounds: Sounds::default(),
        }
    }
}

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("voice.json")
}

pub fn settings(workspace: &Path) -> Settings {
    std::fs::read(path(workspace)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(workspace: &Path, settings: &Settings) -> Result<()> {
    let mut clean = settings.clone();
    clean.rate = clean.rate.clamp(-10, 10);
    clean.sounds.volume = clean.sounds.volume.clamp(0.0, 1.0);
    if let Some(voice) = &clean.voice {
        ensure!(voice.len() <= 120 && !voice.chars().any(|c| c.is_control()), "invalid voice name");
    }
    std::fs::create_dir_all(workspace.join(".cascade"))?;
    crate::config::write_atomic(&path(workspace), &serde_json::to_vec_pretty(&clean)?)
}

fn allowed(workspace: &Path, settings: &Settings, engine: &Engine) -> Result<()> {
    crate::features::require(workspace, "media.voice")?;
    if let Engine::Provider { provider, .. } = engine {
        let local = crate::api::provider_is_local(workspace, provider)?;
        ensure!(
            local || settings.allow_cloud,
            "{provider} is a cloud service; allow cloud voice in the voice settings to send speech or text to it"
        );
    }
    Ok(())
}

pub fn speakable(markdown: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if !in_code {
                out.push_str("Code block.\n");
            }
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let mut text = trimmed.trim_start_matches('#').trim_start_matches(['>', '-', '*', '+']).trim().to_string();
        if trimmed.starts_with('|') {
            text = trimmed
                .split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty() && !c.chars().all(|x| matches!(x, '-' | ':')))
                .collect::<Vec<_>>()
                .join(", ");
        }
        let mut clean = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(open) = rest.find('[') {
            clean.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match (after.find("]("), after.find(']')) {
                (Some(close), Some(first)) if close == first => {
                    clean.push_str(&after[..close]);
                    let tail = &after[close + 2..];
                    rest = tail.find(')').map(|e| &tail[e + 1..]).unwrap_or("");
                }
                _ => {
                    clean.push('[');
                    rest = after;
                }
            }
        }
        clean.push_str(rest);
        let clean: String = clean.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '~')).collect();
        if !clean.trim().is_empty() {
            out.push_str(clean.trim());
            out.push('\n');
        }
    }
    out.chars().take(MAX_SPOKEN_CHARS).collect::<String>().trim().to_string()
}

fn chunks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for sentence in text.split_inclusive(['.', '!', '?', '\n']) {
        if current.len() + sentence.len() > CHUNK_CHARS && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        if sentence.len() > CHUNK_CHARS {
            let mut part = String::new();
            for c in sentence.chars() {
                part.push(c);
                if part.len() >= CHUNK_CHARS {
                    out.push(std::mem::take(&mut part));
                }
            }
            current.push_str(&part);
        } else {
            current.push_str(sentence);
        }
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct Audio {
    pub media_type: &'static str,
    #[serde(skip)]
    pub data: Vec<u8>,
}

pub async fn speak(workspace: &Path, markdown: &str) -> Result<Vec<Audio>> {
    let settings = settings(workspace);
    allowed(workspace, &settings, &settings.speech)?;
    let text = speakable(markdown);
    ensure!(!text.is_empty(), "there is nothing to read aloud");
    let mut out = Vec::new();
    for chunk in chunks(&text) {
        out.push(synthesize(workspace, &settings, &chunk).await?);
    }
    Ok(out)
}

pub fn check_speech(workspace: &Path) -> Result<Settings> {
    let settings = settings(workspace);
    allowed(workspace, &settings, &settings.speech)?;
    ensure!(settings.speech != Engine::Off, "reading aloud is turned off");
    Ok(settings)
}

pub async fn synthesize(workspace: &Path, settings: &Settings, text: &str) -> Result<Audio> {
    allowed(workspace, settings, &settings.speech)?;
    let text = text.trim();
    ensure!(
        !text.is_empty() && text.len() <= CHUNK_CHARS * 2,
        "a spoken piece must hold between 1 and {} bytes",
        CHUNK_CHARS * 2
    );
    let data = match &settings.speech {
        Engine::Off => bail!("reading aloud is turned off"),
        // A Cascade voice name (tara, leo...) left over from the built-in engine is not a system voice.
        Engine::System => {
            system_speak(
                text,
                settings
                    .voice
                    .as_deref()
                    .filter(|v| !crate::audiogen::orpheus::VOICES.contains(&v.to_ascii_lowercase().as_str())),
                settings.rate,
            )
            .await?
        }
        Engine::Local if local_ready(workspace) => local_speak(workspace, text, settings.voice.as_deref()).await?,
        // Until the built-in voice has arrived, the system voice reads instead of failing.
        Engine::Local => {
            fetch_builtin(workspace);
            system_speak(text, None, settings.rate).await?
        }
        Engine::Provider { provider, model } => {
            crate::api::speak(workspace, provider, model, settings.voice.as_deref().unwrap_or("alloy"), text).await?
        }
    };
    ensure!(
        data.starts_with(b"RIFF")
            || data.starts_with(b"ID3")
            || data.starts_with(&[0xff, 0xfb])
            || data.starts_with(b"OggS"),
        "the speech engine returned audio in an unknown format"
    );
    Ok(Audio {
        media_type: if data.starts_with(b"RIFF") {
            "audio/wav"
        } else if data.starts_with(b"OggS") {
            "audio/ogg"
        } else {
            "audio/mpeg"
        },
        data,
    })
}

const FIRST_PIECE: usize = 1;
const LATER_PIECE: usize = 80;
const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub raw_end: usize,
}

#[derive(Debug, Default)]
pub struct Segmenter {
    raw: String,
    at: usize,
    answer_start: usize,
    started: bool,
    thinking: bool,
    in_code: bool,
    ready: String,
    ready_end: usize,
    emitted: usize,
}

impl Segmenter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn push(&mut self, delta: &str) -> Vec<Piece> {
        self.raw.push_str(delta);
        self.scan(false)
    }

    pub fn finish(&mut self) -> Vec<Piece> {
        self.scan(true)
    }

    fn scan(&mut self, done: bool) -> Vec<Piece> {
        if !self.started {
            let head = self.raw.trim_start();
            if head.starts_with(THINK_OPEN) {
                self.thinking = true;
                self.started = true;
            } else if !done && THINK_OPEN.starts_with(head) {
                return Vec::new();
            } else {
                self.started = true;
            }
        }
        if self.thinking {
            match self.raw.find(THINK_CLOSE) {
                Some(end) => {
                    self.thinking = false;
                    self.at = end + THINK_CLOSE.len();
                    self.answer_start = self.at;
                }
                None => return Vec::new(),
            }
        }
        while let Some(offset) = self.raw[self.at..].find('\n') {
            let end = self.at + offset + 1;
            let line = self.raw[self.at..end].to_string();
            self.at = end;
            self.take_line(&line);
        }
        if !self.in_code {
            let tail = &self.raw[self.at..];
            let fence = tail.trim_start();
            let maybe_fence = fence.starts_with("```")
                || fence.starts_with("~~~")
                || (!done && ("```".starts_with(fence) || "~~~".starts_with(fence)));
            if done && !maybe_fence && !tail.trim().is_empty() {
                let line = tail.to_string();
                self.at = self.raw.len();
                self.take_line(&line);
            } else if !maybe_fence && let Some(cut) = sentence_end(tail) {
                let piece = tail[..cut].to_string();
                self.at += cut;
                self.ready.push_str(&piece);
                self.ready.push(' ');
                self.ready_end = self.at;
            }
        } else if done {
            self.at = self.raw.len();
        }
        self.drain(done)
    }

    fn take_line(&mut self, line: &str) {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if !self.in_code {
                self.ready.push_str("Code block.\n");
            }
            self.in_code = !self.in_code;
            self.ready_end = self.at;
            return;
        }
        if !self.in_code {
            self.ready.push_str(line);
            if !line.ends_with('\n') {
                self.ready.push('\n');
            }
        }
        self.ready_end = self.at;
    }

    fn drain(&mut self, done: bool) -> Vec<Piece> {
        let text = speakable(&self.ready);
        let need = if self.emitted == 0 { FIRST_PIECE } else { LATER_PIECE };
        if text.is_empty() || (!done && text.chars().count() < need) {
            if text.is_empty() {
                self.ready.clear();
            }
            return Vec::new();
        }
        self.ready.clear();
        self.emitted += 1;
        vec![Piece { text: text.replace('\n', " "), raw_end: self.ready_end - self.answer_start }]
    }
}

fn sentence_end(tail: &str) -> Option<usize> {
    let bytes = tail.as_bytes();
    let mut depth = 0i32;
    let mut ticks = 0usize;
    let mut last = None;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'[' | b'(' => depth += 1,
            b']' | b')' => depth -= 1,
            b'`' => ticks += 1,
            b'.' | b'!' | b'?' | b';' | b':'
                if depth <= 0 && ticks.is_multiple_of(2) && bytes.get(i + 1).is_some_and(|n| *n == b' ') && i >= 12 =>
            {
                last = Some(i + 2)
            }
            _ => {}
        }
    }
    last
}

pub fn cut_answer(reply: &str, raw_end: usize) -> String {
    let answer = match reply.find(THINK_CLOSE) {
        Some(end) if reply.trim_start().starts_with(THINK_OPEN) => &reply[end + THINK_CLOSE.len()..],
        _ => reply,
    };
    let mut end = raw_end.min(answer.len());
    while !answer.is_char_boundary(end) {
        end -= 1;
    }
    answer[..end].trim().to_string()
}

pub async fn transcribe(workspace: &Path, audio: Vec<u8>, media_type: &str) -> Result<String> {
    let settings = settings(workspace);
    allowed(workspace, &settings, &settings.listening)?;
    let text = match &settings.listening {
        Engine::Off => bail!("voice input is turned off"),
        Engine::Local => {
            bail!("Cascade's own voice is for speaking; choose system dictation or a provider for voice input")
        }
        Engine::System => {
            ensure!(is_pcm_wav(&audio), "the offline recognizer needs 16-bit PCM WAV audio");
            system_listen(&audio, settings.language.as_deref()).await?
        }
        Engine::Provider { provider, model } => {
            crate::api::transcribe(workspace, provider, model, audio, media_type, settings.language.as_deref()).await?
        }
    };
    Ok(text.chars().filter(|c| !c.is_control() || *c == '\n').collect::<String>().trim().to_string())
}

pub fn is_pcm_wav(data: &[u8]) -> bool {
    data.len() > 44
        && &data[0..4] == b"RIFF"
        && &data[8..12] == b"WAVE"
        && &data[12..16] == b"fmt "
        && u16::from_le_bytes([data[20], data[21]]) == 1
        && u16::from_le_bytes([data[34], data[35]]) == 16
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chime {
    Done,
    Approval,
    Error,
}

pub fn chime(kind: Chime, volume: f32) -> Vec<u8> {
    let rate = 22_050u32;
    let notes: &[(f32, f32)] = match kind {
        Chime::Done => &[(784.0, 0.09), (1047.0, 0.16)],
        Chime::Approval => &[(659.0, 0.1), (659.0, 0.1), (880.0, 0.14)],
        Chime::Error => &[(330.0, 0.14), (262.0, 0.22)],
    };
    let volume = volume.clamp(0.0, 1.0) * 0.5;
    let mut samples: Vec<i16> = Vec::new();
    for (frequency, seconds) in notes {
        let count = (rate as f32 * seconds) as usize;
        for i in 0..count {
            let t = i as f32 / rate as f32;
            let envelope = (1.0 - i as f32 / count as f32).powf(1.6) * (i as f32 / 60.0).min(1.0);
            let value = (2.0 * std::f32::consts::PI * frequency * t).sin() * 0.8
                + (4.0 * std::f32::consts::PI * frequency * t).sin() * 0.2;
            samples.push((value * envelope * volume * i16::MAX as f32) as i16);
        }
        samples.extend(std::iter::repeat_n(0, (rate / 50) as usize));
    }
    wav(&samples, rate)
}

fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(extension: &str) -> Self {
        Self(std::env::temp_dir().join(format!("cascade-voice-{}.{extension}", crate::session::new_id())))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(windows)]
fn powershell(script: &str) -> tokio::process::Command {
    let wide: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut command = tokio::process::Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &crate::api::base64(&wide)]);
    command.creation_flags(0x0800_0000);
    command
}

async fn run_with_input(mut command: tokio::process::Command, input: &[u8]) -> Result<Vec<u8>> {
    use tokio::io::AsyncWriteExt;
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().context("the system speech engine could not start")?;
    let mut stdin = child.stdin.take().context("no input pipe")?;
    stdin.write_all(input).await?;
    drop(stdin);
    let output = tokio::time::timeout(SYSTEM_TIMEOUT, child.wait_with_output())
        .await
        .context("the system speech engine took too long")??;
    if !output.status.success() {
        bail!(
            "the system speech engine failed: {}",
            String::from_utf8_lossy(&output.stderr).lines().find(|l| !l.trim().is_empty()).unwrap_or("unknown error")
        );
    }
    Ok(output.stdout)
}

fn voice_arg(voice: Option<&str>) -> String {
    voice
        .map(|v| {
            v.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '(' | ')' | '.')).take(120).collect()
        })
        .unwrap_or_default()
}

/// Cascade's built-in voice: Orpheus 3B (Q4) and its SNAC codec, run by Cascade's own engine. About 2 GB, so it is
/// fetched once in the background the first time speech needs it rather than shipped in the installer.
pub const BUILTIN: [(&str, &str); 2] = [
    ("unsloth/orpheus-3b-0.1-ft-GGUF", "orpheus-3b-0.1-ft-Q4_K_M.gguf"),
    ("playerfh/Snac-24Khz_safetensors", "Snac-24Khz.safetensors"),
];
static FETCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FETCH_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn local_ready(workspace: &Path) -> bool {
    crate::audiogen::models(&crate::model::folders::files(workspace))
        .iter()
        .any(|m| m.kind == "speech" && m.codec.is_some() && m.missing.is_empty())
}

/// "ready", "downloading", "missing", or the error of the last download.
pub fn builtin_state(workspace: &Path) -> String {
    if local_ready(workspace) {
        "ready".into()
    } else if FETCHING.load(std::sync::atomic::Ordering::Relaxed) {
        "downloading".into()
    } else {
        FETCH_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| "missing".into())
    }
}

/// Starts fetching the built-in voice in the background, once; the files already here are skipped.
pub fn fetch_builtin(workspace: &Path) {
    if local_ready(workspace) || FETCHING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let workspace = workspace.to_path_buf();
    tokio::spawn(async move {
        let have: Vec<String> = crate::model::folders::files(&workspace)
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        let mut error = None;
        for (repo, file) in BUILTIN {
            if have.iter().any(|h| h == file) {
                continue;
            }
            let result = match crate::model::hub::download_url(repo, file) {
                Ok(url) => crate::model::install(&workspace, url.as_str(), Some(file), None).await.map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(e) = result {
                error = Some(format!("the built-in voice could not download: {e:#}"));
                break;
            }
        }
        *FETCH_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = error;
        FETCHING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// Speech from Orpheus on this computer: the first complete speech model in Cascade's model folders, with its SNAC
/// codec, in one of the model's named voices.
pub async fn local_speak(workspace: &Path, text: &str, voice: Option<&str>) -> Result<Vec<u8>> {
    use crate::audiogen::{models, nn, orpheus, snac};
    let model = models(&crate::model::folders::files(workspace))
        .into_iter()
        .find(|m| m.kind == "speech" && m.codec.is_some() && m.missing.is_empty())
        .context("no Orpheus voice model is on this computer; get the voice pack on the Audio page")?;
    let voice = voice
        .map(str::to_ascii_lowercase)
        .filter(|v| orpheus::VOICES.contains(&v.as_str()))
        .unwrap_or_else(|| orpheus::VOICES[0].to_string());
    let text = text.to_string();
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let codec = snac::Snac::load(model.codec.as_deref().context("the SNAC codec is missing")?)?;
        let request = orpheus::Request { text: &text, voice: &voice, reference: None, temperature: 0.6, seed: 1 };
        let samples = orpheus::speak(&model.model, &codec, &request, &crate::imagegen::Silent)?;
        Ok(nn::wav(&samples, codec.rate))
    })
    .await
    .context("the voice model stopped")?
}

pub async fn system_speak(text: &str, voice: Option<&str>, rate: i8) -> Result<Vec<u8>> {
    let out = Scratch::new("wav");
    let voice = voice_arg(voice);
    #[cfg(windows)]
    {
        let script = format!(
            "$ErrorActionPreference='Stop';[Console]::InputEncoding=[Text.Encoding]::UTF8;Add-Type -AssemblyName System.Speech;$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;if('{voice}' -ne ''){{$s.SelectVoice('{voice}')}};$s.Rate={rate};$s.SetOutputToWaveFile('{}');$s.Speak([Console]::In.ReadToEnd());$s.Dispose()",
            out.0.display().to_string().replace('\'', "''"),
            rate = rate.clamp(-10, 10)
        );
        run_with_input(powershell(&script), text.as_bytes()).await?;
    }
    #[cfg(not(windows))]
    {
        let _ = (&out, &voice, rate, text);
        bail!("the system voice is available on Windows; use the local voice model on this system")
    }
    let data = std::fs::read(&out.0).context("the system speech engine produced no audio")?;
    ensure!(data.starts_with(b"RIFF"), "the system speech engine produced no audio");
    Ok(data)
}

pub async fn system_voices() -> Result<Vec<String>> {
    #[cfg(windows)]
    {
        let script = "$ErrorActionPreference='Stop';[Console]::OutputEncoding=[Text.Encoding]::UTF8;Add-Type -AssemblyName System.Speech;$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;$s.GetInstalledVoices()|Where-Object Enabled|ForEach-Object{$_.VoiceInfo.Name};$s.Dispose()";
        let out = run_with_input(powershell(script), b"").await?;
        Ok(String::from_utf8_lossy(&out).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}
pub async fn system_listen(wav: &[u8], language: Option<&str>) -> Result<String> {
    #[cfg(windows)]
    {
        let input = Scratch::new("wav");
        std::fs::write(&input.0, wav)?;
        let culture: String =
            language.unwrap_or("").chars().filter(|c| c.is_ascii_alphabetic() || *c == '-').take(12).collect();
        let script = format!(
            "$ErrorActionPreference='Stop';[Console]::OutputEncoding=[Text.Encoding]::UTF8;Add-Type -AssemblyName System.Speech;$c='{culture}';$r=if($c -ne ''){{New-Object System.Speech.Recognition.SpeechRecognitionEngine([Globalization.CultureInfo]::new($c))}}else{{New-Object System.Speech.Recognition.SpeechRecognitionEngine}};$r.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar));$r.SetInputToWaveFile('{}');$t=@();while($true){{$x=$r.Recognize();if($x -eq $null){{break}};$t+=$x.Text}};$r.Dispose();$t -join ' '",
            input.0.display().to_string().replace('\'', "''")
        );
        let out = run_with_input(powershell(&script), b"").await.context("offline speech recognition is not available; install a Windows speech language or choose a speech-to-text provider")?;
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (wav, language);
        bail!(
            "offline speech recognition needs a local speech-to-text server; add one as an OpenAI compatible provider on localhost"
        )
    }
}
