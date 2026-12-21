//! Tests of Cascade's own adapter: it trains, and merging it into the weights gives exactly the same outputs.

use cascade_cli::engine::gguf::{Gguf, Value};
use cascade_cli::engine::model::open_source;
use cascade_cli::train::{self, AdapterMethod, LoraJob, Schedule};
use std::sync::atomic::AtomicBool;

mod common;
use common::{WIDTH, tiny_mtp_model};

fn floats(g: &Gguf, weights: &cascade_cli::engine::model::Weights, name: &str) -> Vec<f32> {
    assert!(g.tensor(name).is_some(), "{name} is missing");
    weights.get(name).unwrap().to_vec().unwrap()
}

#[test]
fn cascade_adapter_trains_and_merges_exactly() {
    let dir = extras::tmp::tempdir().unwrap();
    let model = dir.path().join("tiny.gguf");
    tiny_mtp_model(&model);
    let data = dir.path().join("data.txt");
    let words: Vec<String> = (0..400).map(|i| format!("w{}", 3 + (i * 7) % 40)).collect();
    std::fs::write(&data, words.join(" ")).unwrap();
    let output = dir.path().join("tiny.adapter.gguf");
    let job = LoraJob {
        model: model.clone(),
        data,
        output: output.clone(),
        rank: 4,
        alpha: 8.0,
        targets: vec!["attn_q".into(), "attn_v".into()],
        schedule: Schedule {
            epochs: 2,
            max_len: 32,
            accumulate: 1,
            warmup: 1,
            learning_rate: 5e-3,
            ..Schedule::default()
        },
        method: AdapterMethod::Cascade,
    };
    let mut losses = Vec::new();
    train::lora(&job, &AtomicBool::new(false), &mut |p| losses.push(p.loss)).unwrap();
    assert!(losses.len() >= 4 && losses.iter().all(|l| l.is_finite()), "{losses:?}");

    let (adapter, adapter_weights) = open_source(&output).unwrap();
    assert_eq!(adapter.get("adapter.type").and_then(Value::as_str), Some("cascade"));
    let scale = adapter.get("adapter.cascade.scale").and_then(Value::as_f32).unwrap();
    assert!((scale - 8.0 / 2.0).abs() < 1e-6, "rank-stabilized scale is alpha / sqrt(rank), got {scale}");
    let name = "blk.0.attn_q.weight";
    let a = floats(&adapter, &adapter_weights, &format!("{name}.cascade_a"));
    let b = floats(&adapter, &adapter_weights, &format!("{name}.cascade_b"));
    let m = floats(&adapter, &adapter_weights, &format!("{name}.cascade_m"));
    assert!(m.iter().any(|v| *v != 0.0) && b.iter().any(|v| *v != 0.0), "training left the adapter at its start");

    // Merging gives (1 + strength * m) W + strength * scale * B A, row by row.
    let (base, base_weights) = open_source(&model).unwrap();
    let w = floats(&base, &base_weights, name);
    let width = WIDTH as usize;
    for strength in [0.0f32, 1.0, 0.5] {
        let merged_path = dir.path().join(format!("merged-{strength}.gguf"));
        train::merge(&model, &output, &merged_path, strength).unwrap();
        let (merged, merged_weights) = open_source(&merged_path).unwrap();
        let got = floats(&merged, &merged_weights, name);
        let other = floats(&merged, &merged_weights, "blk.0.attn_k.weight");
        assert_eq!(other, floats(&base, &base_weights, "blk.0.attn_k.weight"), "an untargeted weight changed");
        for o in 0..width {
            for i in 0..width {
                let low: f32 = (0..4).map(|r| b[o * 4 + r] * a[r * width + i]).sum();
                let want = (1.0 + strength * m[o]) * w[o * width + i] + strength * scale * low;
                let have = got[o * width + i];
                assert!(
                    (have - want).abs() <= 2e-3 * want.abs().max(1.0),
                    "{name}[{o},{i}] at strength {strength}: {have} against {want}"
                );
            }
        }
    }
}
