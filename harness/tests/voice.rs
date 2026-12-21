//! Tests of voice: speech-friendly text, chimes, cloud voice permissions, the offline Windows voice, and streamed
//! answers spoken in order.

use cascade_cli::voice::{self, Chime, Engine, Settings};

#[test]
fn markdown_is_turned_into_speech_friendly_text() {
    let text = voice::speakable(
        "# Title\n\nSee [the docs](https://x.example/a) and **bold** `code`.\n\n```rust\nfn main() {}\n```\n| a | b |\n|---|---|\n| 1 | 2 |\n- item one",
    );
    assert_eq!(text, "Title\nSee the docs and bold code.\nCode block.\na, b\n1, 2\nitem one");
    assert!(!voice::speakable("```\nonly code\n```").contains("only code"));
}

#[test]
fn chimes_are_valid_wav_files() {
    for kind in [Chime::Done, Chime::Approval, Chime::Error] {
        let wav = voice::chime(kind, 0.6);
        assert!(voice::is_pcm_wav(&wav));
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize, wav.len() - 8);
    }
    let silent = voice::chime(Chime::Done, 0.0);
    assert!(silent[44..].iter().all(|b| *b == 0));
    assert!(!voice::is_pcm_wav(b"RIFF....WAVEfmt "));
}

#[tokio::test]
async fn cloud_voice_needs_explicit_permission_and_the_feature_switch() {
    let dir = extras::tmp::tempdir().unwrap();
    let ws = dir.path();
    cascade_cli::api::upsert(
        ws,
        cascade_cli::api::ProviderInput {
            id: "openai".into(),
            kind: cascade_cli::api::ProviderKind::OpenAI,
            base_url: "https://voice.invalid/v1".into(),
            api_key_env: None,
            default_model: None,
        },
        false,
    )
    .unwrap();
    let cloud = Settings {
        speech: Engine::Provider { provider: "openai".into(), model: "tts-1".into() },
        listening: Engine::Provider { provider: "openai".into(), model: "whisper-1".into() },
        ..Settings::default()
    };
    voice::save(ws, &cloud).unwrap();
    let refused = voice::speak(ws, "hello").await.unwrap_err().to_string();
    assert!(refused.contains("allow cloud voice"), "{refused}");
    assert!(
        voice::transcribe(ws, vec![1, 2, 3], "audio/webm").await.unwrap_err().to_string().contains("allow cloud voice")
    );
    voice::save(ws, &Settings { allow_cloud: true, ..cloud.clone() }).unwrap();
    let blocked = voice::speak(ws, "hello").await.unwrap_err().to_string();
    assert!(!blocked.contains("allow cloud voice"), "{blocked}");

    cascade_cli::features::set(ws, "media.voice", false).unwrap();
    assert!(voice::speak(ws, "hello").await.unwrap_err().to_string().contains("Tools panel"));
    cascade_cli::features::set(ws, "media.voice", true).unwrap();
    voice::save(ws, &Settings { listening: Engine::System, ..Settings::default() }).unwrap();
    assert!(
        voice::transcribe(ws, b"not audio".to_vec(), "audio/wav").await.unwrap_err().to_string().contains("PCM WAV")
    );
}

#[cfg(windows)]
#[tokio::test]
async fn the_offline_windows_voice_speaks() {
    let wav = voice::system_speak("Cascade test.", None, 0).await.unwrap();
    assert!(voice::is_pcm_wav(&wav) && wav.len() > 1000);
    assert!(!voice::system_voices().await.unwrap().is_empty());
}

fn feed(text: &str, step: usize) -> Vec<voice::Piece> {
    let mut segmenter = voice::Segmenter::new();
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    for chunk in chars.chunks(step) {
        out.extend(segmenter.push(&chunk.iter().collect::<String>()));
    }
    out.extend(segmenter.finish());
    out
}

#[test]
fn streamed_answers_are_spoken_in_order_whatever_the_token_rate() {
    let answer = "<think>plan the reply carefully</think>Sure, here it is. The first step is to open the settings page and choose a voice you like.\n\n```rust\nfn main() {}\n```\nAfter that, press **Save** and read [the guide](https://example.com/guide). Done!";
    let slow = feed(answer, 1);
    let fast = feed(answer, 4096);
    let joined = |p: &[voice::Piece]| p.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ");
    for pieces in [&slow, &fast] {
        let text = joined(pieces);
        assert!(!text.contains("plan the reply"));
        assert!(!text.contains("fn main"));
        assert!(text.contains("Code block."));
        assert!(text.contains("press Save and read the guide"));
        assert!(!text.contains("https://"));
        assert!(pieces.windows(2).all(|w| w[0].raw_end <= w[1].raw_end));
    }
    assert!(slow.len() > 1);
    assert!(slow[0].text.starts_with("Sure, here it is."));
    assert_eq!(
        joined(&slow).split_whitespace().collect::<Vec<_>>(),
        joined(&fast).split_whitespace().collect::<Vec<_>>()
    );
}

#[test]
fn an_interrupted_answer_keeps_only_what_was_heard() {
    let reply = "<think>x</think>First sentence is here. Second sentence follows it now. Third one never gets read.";
    let pieces = feed(reply, 3);
    let heard = &pieces[0];
    let kept = voice::cut_answer(reply, heard.raw_end);
    assert!(kept.starts_with("First sentence is here."));
    assert!(!kept.contains("Third"));
    assert_eq!(voice::cut_answer("plain answer", 5), "plain");
    assert_eq!(voice::cut_answer("çok güzel", 2), "ç");
}
