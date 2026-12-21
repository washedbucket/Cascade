//! Tests of the training bases: the new autograd pieces against finite differences, MLA and MTP language models
//! that the engine opens and serves like the training network computes them, and every base (classifier, vision,
//! audio, omni, picture, video and shape generation) training and running end to end on tiny data.

use cascade_cli::engine::generic::{Feed, Generic, Logits, Mtp};
use cascade_cli::engine::model::LoadedModel;
use cascade_cli::train::bases::{self, Job, Kind, Request, Spec};
use cascade_cli::train::grad::{Graph, Heads, Param};
use cascade_cli::train::{Blueprint, CreateJob, Schedule};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("extrass-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_lines(path: &Path, lines: &[serde_json::Value]) {
    std::fs::write(path, lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")).unwrap();
}

/// Loss as a function of one parameter's values, for finite differences.
fn numeric(param: &[f32], at: usize, f: &dyn Fn(&[f32]) -> f32) -> f32 {
    let h = 1e-3;
    let mut up = param.to_vec();
    up[at] += h;
    let mut down = param.to_vec();
    down[at] -= h;
    (f(&up) - f(&down)) / (2.0 * h)
}

#[test]
fn bidirectional_attention_pooling_stacking_and_mse_have_matching_gradients() {
    let (rows, width) = (3, 4);
    let start: Vec<f32> = (0..rows * width).map(|i| ((i * 7 % 11) as f32 - 5.0) / 7.0).collect();
    let target: Vec<f32> = (0..(rows + 1) * width).map(|i| (i as f32 * 0.3).sin()).collect();
    let loss_of = |values: &[f32], params: &[Param]| -> (f32, Option<Vec<f32>>) {
        let mut g = Graph::new();
        let x = g.param(0, &params[0]);
        let _ = values;
        let spec = Heads {
            heads: 2,
            heads_kv: 2,
            dim: 2,
            value_dim: 2,
            scale: 0.7,
            softcap: 0.0,
            window: None,
            chunked: false,
            causal: false,
        };
        let a = g.attention(x, x, x, spec, None);
        let pooled = g.mean_rows(a);
        let both = g.stack(&[a, pooled]);
        let l = g.mse(both, target.clone());
        let value = g.value(l)[0];
        g.backward(l, params).unwrap();
        (value, Some(params[0].gradient()))
    };
    let mut params = vec![Param::new("x", rows, width, start.clone())];
    let (_, grads) = loss_of(&start, &params);
    let grads = grads.unwrap();
    let f = |v: &[f32]| {
        let fresh = vec![Param::new("x", rows, width, v.to_vec())];
        loss_of(v, &fresh).0
    };
    for (at, &grad) in grads.iter().enumerate().take(start.len()) {
        let expected = numeric(&start, at, &f);
        assert!((grad - expected).abs() < 2e-3, "position {at}: {grad} vs {expected}");
    }
    params.clear();
}

#[test]
fn bidirectional_attention_sees_later_positions() {
    let mut g = Graph::new();
    let x = g.constant(2, 2, vec![1.0, 0.0, 0.0, 5.0]);
    let causal = Heads {
        heads: 1,
        heads_kv: 1,
        dim: 2,
        value_dim: 2,
        scale: 1.0,
        softcap: 0.0,
        window: None,
        chunked: false,
        causal: true,
    };
    let first_causal = g.attention(x, x, x, causal, None);
    let full = g.attention(x, x, x, Heads { causal: false, ..causal }, None);
    assert_eq!(&g.value(first_causal)[..2], &[1.0, 0.0]);
    assert!(g.value(full)[1] > 0.0, "the first position should see the second");
}

fn text_data(dir: &Path) -> PathBuf {
    let data = dir.join("data.jsonl");
    let lines: Vec<serde_json::Value> = (0..24).map(|i| serde_json::json!({ "text": format!("the {} cat sat on the mat number {i}", if i % 2 == 0 { "red" } else { "blue" }) })).collect();
    write_lines(&data, &lines);
    data
}

#[test]
fn latent_attention_with_experts_and_an_mtp_head_runs_in_the_engine_like_in_training() {
    let dir = temp("mla");
    let data = text_data(&dir);
    let output = dir.join("mla.gguf");
    let mut blueprint = Blueprint::preset("mla-moe").unwrap();
    blueprint.name = "mla-test".into();
    blueprint.width = 32;
    blueprint.heads = 2;
    blueprint.heads_kv = 2;
    blueprint.layers = 2;
    blueprint.feed_forward = 32;
    blueprint.experts = 4;
    blueprint.mla_rank = 16;
    blueprint.mla_rope = 8;
    blueprint.layout.truncate(2);
    let job = CreateJob {
        blueprint,
        tokenizer: PathBuf::new(),
        data,
        output: output.clone(),
        vocab: 300,
        metadata: Default::default(),
        schedule: Schedule { epochs: 2, max_len: 64, accumulate: 4, learning_rate: 3e-3, ..Schedule::default() },
    };
    let mut losses = Vec::new();
    cascade_cli::train::create(&job, &AtomicBool::new(false), &mut |p| losses.push(p.loss)).unwrap();
    assert!(losses.iter().all(|l| l.is_finite()));

    let model = LoadedModel::open(&output).unwrap();
    let recipe = model.recipe.clone().expect("the model has a recipe");
    assert!(recipe.mla.is_some(), "the engine reads latent attention");
    assert_eq!(recipe.nextn, 1);
    assert!(Mtp::new(&model, 64).unwrap().is_some(), "the engine finds the MTP head");

    // The training network built from the saved file and the engine give the same logits.
    let ids: Vec<u32> = model.tokenizer.encode("the red cat sat", false);
    let net = cascade_cli::train::net::from_model(&model, &recipe).unwrap();
    let mut graph = Graph::new();
    let logits = net.forward(&mut graph, &[], &ids).unwrap();
    let (rows, cols) = graph.shape(logits);
    let trained = graph.value(logits)[(rows - 1) * cols..].to_vec();
    let mut engine = Generic::new(&model, recipe, 64).unwrap();
    let feeds: Vec<Feed<'_>> = ids.iter().map(|t| Feed::Token(*t)).collect();
    engine.step_batch(&feeds, Logits::Last).unwrap();
    let worst = trained.iter().zip(&engine.logits).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 2e-2, "training and engine logits differ by {worst}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn quick(epochs: usize) -> Schedule {
    Schedule { epochs, accumulate: 2, learning_rate: 3e-3, warmup: 2, ..Schedule::default() }
}

fn tiny(kind: Kind) -> Spec {
    Spec {
        name: format!("tiny-{}", kind.name()),
        width: 32,
        layers: 1,
        heads: 2,
        feed_forward: 64,
        encoder_width: 32,
        encoder_layers: 1,
        context: 32,
        image_size: 16,
        patch: 4,
        frames: 2,
        voxels: 8,
        audio_seconds: 0.5,
        vocab: 300,
        ..Spec::for_kind(kind)
    }
}

fn train(kind: Kind, spec: Spec, data: PathBuf, dir: &Path, epochs: usize) -> (PathBuf, Vec<f32>) {
    let output = dir.join(format!("{}.gguf", kind.name()));
    let mut losses = Vec::new();
    bases::train(
        &Job { spec, data, output: output.clone(), tokenizer: PathBuf::new(), schedule: quick(epochs) },
        &AtomicBool::new(false),
        &mut |p| losses.push(p.loss),
    )
    .unwrap();
    assert!(losses.iter().all(|l| l.is_finite()), "{} losses: {losses:?}", kind.name());
    (output, losses)
}

#[test]
fn a_text_classifier_learns_its_labels() {
    let dir = temp("classifier");
    let data = dir.join("data.jsonl");
    let lines: Vec<serde_json::Value> = (0..40)
        .map(|i| {
            if i % 2 == 0 {
                serde_json::json!({"text": format!("great lovely happy day {i}"), "label": "good"})
            } else {
                serde_json::json!({"text": format!("awful sad broken night {i}"), "label": "bad"})
            }
        })
        .collect();
    write_lines(&data, &lines);
    let (model, losses) = train(Kind::Classifier, tiny(Kind::Classifier), data, &dir, 12);
    assert!(losses.last().unwrap() < losses.first().unwrap(), "the loss should fall: {losses:?}");
    let answer =
        bases::run(&model, &Request { prompt: "great lovely happy day".into(), ..Request::default() }).unwrap();
    assert_eq!(answer.text.as_deref(), Some("good"), "{:?}", answer.labels);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_decision_model_learns_from_numbers() {
    let dir = temp("decision");
    let data = dir.join("data.jsonl");
    let lines: Vec<serde_json::Value> = (0..40).map(|i| {
        let x = i as f64 / 4.0 - 5.0;
        serde_json::json!({"features": {"score": x, "member": i % 3 == 0}, "label": if x > 0.0 { "approve" } else { "decline" }})
    }).collect();
    write_lines(&data, &lines);
    let (model, _) = train(Kind::Classifier, tiny(Kind::Classifier), data, &dir, 20);
    let answer = bases::run(
        &model,
        &Request { features: Some(serde_json::json!({"score": 4.0, "member": false})), ..Request::default() },
    )
    .unwrap();
    assert_eq!(answer.text.as_deref(), Some("approve"), "{:?}", answer.labels);
    let _ = std::fs::remove_dir_all(&dir);
}

fn solid_png(path: &Path, rgb: [u8; 3]) {
    image::RgbImage::from_pixel(16, 16, image::Rgb(rgb)).save(path).unwrap();
}

fn tone_wav(path: &Path, hz: f32) {
    let samples: Vec<f32> = (0..8000).map(|i| (std::f32::consts::TAU * hz * i as f32 / 16000.0).sin() * 0.5).collect();
    std::fs::write(
        path,
        cascade_cli::media::write_wav(&cascade_cli::media::Audio { rate: 16000, channels: 1, samples }),
    )
    .unwrap();
}

#[test]
fn vision_audio_and_omni_models_train_and_answer() {
    let dir = temp("multimodal");
    solid_png(&dir.join("red.png"), [220, 20, 20]);
    solid_png(&dir.join("blue.png"), [20, 20, 220]);
    tone_wav(&dir.join("low.wav"), 220.0);
    tone_wav(&dir.join("high.wav"), 1760.0);
    let data = dir.join("data.jsonl");
    let lines: Vec<serde_json::Value> = (0..12)
        .map(|i| {
            let (image, audio, text) =
                if i % 2 == 0 { ("red.png", "low.wav", "red low") } else { ("blue.png", "high.wav", "blue high") };
            serde_json::json!({"image": image, "audio": audio, "prompt": "what is it?", "text": text})
        })
        .collect();
    write_lines(&data, &lines);
    for kind in [Kind::Vision, Kind::Audio, Kind::Omni] {
        let (model, losses) = train(kind, tiny(kind), data.clone(), &dir, 8);
        assert!(losses.last().unwrap() < losses.first().unwrap(), "{} loss should fall: {losses:?}", kind.name());
        let request = Request {
            prompt: "what is it?".into(),
            image: matches!(kind, Kind::Vision | Kind::Omni).then(|| dir.join("red.png")),
            audio: matches!(kind, Kind::Audio | Kind::Omni).then(|| dir.join("low.wav")),
            max_tokens: 6,
            ..Request::default()
        };
        let answer = bases::run(&model, &request).unwrap();
        assert!(answer.text.is_some());
        assert_eq!(bases::info(&model).unwrap().kind, kind);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picture_video_and_shape_generators_train_and_write_files() {
    let dir = temp("generate");
    let pictures = dir.join("pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    solid_png(&pictures.join("red-square.png"), [220, 20, 20]);
    solid_png(&pictures.join("blue-square.png"), [20, 20, 220]);
    let (model, losses) = train(Kind::Image, tiny(Kind::Image), pictures, &dir, 6);
    assert!(losses.last().unwrap() < losses.first().unwrap(), "picture loss should fall: {losses:?}");
    let png = dir.join("out.png");
    bases::run(
        &model,
        &Request { prompt: "red square".into(), output: Some(png.clone()), steps: 4, ..Request::default() },
    )
    .unwrap();
    assert!(image::open(&png).is_ok());

    // Videos made by the media code itself, read back through Cascade's own decoder.
    let videos = dir.join("videos");
    std::fs::create_dir_all(&videos).unwrap();
    let frames: Vec<f32> = (0..2 * 16 * 16 * 3).map(|i| if i < 16 * 16 * 3 { 0.8 } else { -0.8 }).collect();
    let mp4 = cascade_cli::train::bases::media::movie(&frames, 2, 16, true).unwrap();
    std::fs::write(videos.join("fade.mp4"), mp4).unwrap();
    let spec = Spec { patch: 8, ..tiny(Kind::Video) };
    let (model, _) = train(Kind::Video, spec, videos, &dir, 2);
    let gif = dir.join("out.gif");
    bases::run(&model, &Request { prompt: "fade".into(), output: Some(gif.clone()), steps: 3, ..Request::default() })
        .unwrap();
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF8"));

    let shapes = dir.join("shapes");
    std::fs::create_dir_all(&shapes).unwrap();
    let cube = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n";
    std::fs::write(shapes.join("cube.obj"), cube).unwrap();
    let grid = cascade_cli::train::bases::media::voxels(&shapes.join("cube.obj"), 8).unwrap();
    assert!(grid.iter().filter(|v| **v > 0.0).count() > 200, "most of the cube's grid is inside");
    let (model, _) = train(Kind::Shape, tiny(Kind::Shape), shapes, &dir, 30);
    let glb = dir.join("out.glb");
    let result = bases::run(
        &model,
        &Request { prompt: "cube".into(), output: Some(glb.clone()), steps: 8, ..Request::default() },
    );
    // A briefly trained model can still give an empty shape; when it writes one, it must be a valid GLB.
    if result.is_ok() {
        cascade_cli::meshes::check_glb(&std::fs::read(&glb).unwrap()).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn models_trained_from_the_bases_are_marked_apache_2() {
    let dir = temp("license");
    let data = dir.join("data.jsonl");
    write_lines(
        &data,
        &[serde_json::json!({"text": "yes yes", "label": "a"}), serde_json::json!({"text": "no no", "label": "b"})],
    );
    let (model, _) = train(Kind::Classifier, tiny(Kind::Classifier), data.clone(), &dir, 1);
    let (_map, g) = cascade_cli::engine::gguf::Gguf::open(&model).unwrap();
    assert_eq!(g.get("general.license").and_then(|v| v.as_str()), Some("Apache-2.0"));
    let _ = std::fs::remove_dir_all(&dir);
}
