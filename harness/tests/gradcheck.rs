//! Gradient checks for training: every layer's backward pass matches finite differences.

use cascade_cli::engine::gguf::GgmlType;
use cascade_cli::engine::model::Tensor;
use cascade_cli::engine::recipe::{Act, Gating};
use cascade_cli::train::grad::{Graph, Heads, Param, RopeStyle, Unary, V};
use cascade_cli::train::moe::{Experts, Mat};
use cascade_cli::train::scan::{DeltaSpec, SsmSpec};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }

    fn fill(&mut self, n: usize, scale: f32) -> Vec<f32> {
        (0..n).map(|_| self.next() * scale).collect()
    }
}

fn check<'a>(mut params: Vec<Param>, build: impl Fn(&mut Graph<'a>, &[Param]) -> V) {
    let loss_of = |params: &[Param]| -> f32 {
        let mut graph = Graph::new();
        let loss = build(&mut graph, params);
        graph.value(loss)[0]
    };
    let mut graph = Graph::new();
    let loss = build(&mut graph, &params);
    graph.backward(loss, &params).unwrap();
    drop(graph);
    let analytic: Vec<Vec<f32>> = params.iter().map(|p| p.gradient()).collect();
    let step = 1e-2f32;
    for pi in 0..params.len() {
        for (i, exact) in analytic[pi].iter().copied().enumerate() {
            let original = params[pi].data[i];
            params[pi].values_mut()[i] = original + step;
            let up = loss_of(&params);
            params[pi].values_mut()[i] = original - step;
            let down = loss_of(&params);
            params[pi].values_mut()[i] = original;
            let numeric = (up - down) / (2.0 * step);
            let tolerance = 3e-2 * numeric.abs().max(exact.abs()).max(1e-2);
            assert!(
                (numeric - exact).abs() <= tolerance,
                "{}[{i}]: numeric {numeric} vs analytic {exact}",
                params[pi].name
            );
        }
    }
}

fn copy(params: &[Param]) -> Vec<Param> {
    params.iter().map(|p| Param::new(&p.name, p.rows, p.cols, p.data.to_vec())).collect()
}

fn targets(rows: usize, vocab: usize) -> Vec<Option<u32>> {
    (0..rows).map(|t| (t % 3 != 2).then_some((t * 7 % vocab) as u32)).collect()
}

fn frozen(values: Vec<f32>, cols: usize) -> Tensor<'static> {
    let rows = values.len() / cols;
    let bytes: &'static [u8] =
        Box::leak(values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>().into_boxed_slice());
    Tensor { kind: GgmlType::F32, dimensions: vec![cols as u64, rows as u64], bytes, scale: 1.0 }
}

fn head_out(g: &mut Graph<'_>, x: V, p: &Param, id: usize, wanted: &[Option<u32>]) -> V {
    let w = g.param(id, p);
    let out = g.matmul(x, w);
    g.cross_entropy(out, wanted)
}

fn tables(rows: usize, dims: usize) -> (Vec<f32>, Vec<f32>) {
    let half = dims / 2;
    let mut cos = Vec::new();
    let mut sin = Vec::new();
    for t in 0..rows {
        for i in 0..half {
            let angle = t as f32 * 10000f32.powf(-2.0 * i as f32 / dims as f32) * 1.3;
            cos.push(angle.cos() * 1.1);
            sin.push(angle.sin() * 1.1);
        }
    }
    (cos, sin)
}

#[test]
fn dense_block_gradients_match_finite_differences() {
    let mut rng = Rng(7);
    let (rows, width, ff, vocab) = (4, 6, 8, 5);
    let params = vec![
        Param::new("x", rows, width, rng.fill(rows * width, 1.0)),
        Param::new("norm", 1, width, rng.fill(width, 1.0)),
        Param::new("gate", ff, width, rng.fill(ff * width, 0.5)),
        Param::new("up", ff, width, rng.fill(ff * width, 0.5)),
        Param::new("down", vocab, ff, rng.fill(vocab * ff, 0.5)),
        Param::new("bias", 1, vocab, rng.fill(vocab, 0.5)),
    ];
    let wanted = targets(rows, vocab);
    check(params, |g, p| {
        let x = g.param(0, &p[0]);
        let w = g.param(1, &p[1]);
        let h = g.rms_norm(x, w, 1e-5);
        let gw = g.param(2, &p[2]);
        let uw = g.param(3, &p[3]);
        let gate = g.matmul(h, gw);
        let up = g.matmul(h, uw);
        let a = g.silu_mul(gate, up);
        let b = g.gelu_mul(gate, up);
        let mixed = g.add(a, b);
        let dw = g.param(4, &p[4]);
        let out = g.matmul(mixed, dw);
        let bias = g.param(5, &p[5]);
        let out = g.add_row(out, bias);
        let out = g.softcap(out, 3.0);
        let out = g.scale(out, 1.5);
        g.cross_entropy(out, &wanted)
    });
}

#[test]
fn attention_gradients_match_finite_differences() {
    let mut rng = Rng(11);
    let (rows, heads, heads_kv, dim, value_dim, vocab) = (5, 4, 2, 4, 6, 6);
    let width = heads * dim + heads_kv * dim + heads_kv * value_dim;
    let params = vec![
        Param::new("qkv", rows, width, rng.fill(rows * width, 1.0)),
        Param::new("head_norm", 1, dim, rng.fill(dim, 1.0)),
        Param::new("out", vocab, heads * value_dim, rng.fill(vocab * heads * value_dim, 0.5)),
    ];
    let wanted = targets(rows, vocab);
    let cases = [
        (RopeStyle::Pairs, None, 0.0, false, None),
        (RopeStyle::Halves, Some(3), 4.0, false, Some(vec![0.3, -0.2, 0.5, 0.1])),
        (RopeStyle::Halves, Some(2), 0.0, true, None),
    ];
    for (style, window, softcap, chunked, sinks) in cases {
        let wanted = wanted.clone();
        check(copy(&params), move |g, p| {
            let all = g.param(0, &p[0]);
            let q = g.slice(all, 0, heads * dim);
            let k = g.slice(all, heads * dim, heads_kv * dim);
            let v = g.slice(all, (heads + heads_kv) * dim, heads_kv * value_dim);
            let n = g.param(1, &p[1]);
            let q = g.rms_norm(q, n, 1e-5);
            let (cos, sin) = tables(rows, dim);
            let q = g.rope(q, dim, 0, dim, style, cos.clone(), sin.clone());
            let k = g.rope(k, dim, 0, dim, style, cos, sin);
            let mixed = g.attention(
                q,
                k,
                v,
                Heads { heads, heads_kv, dim, value_dim, scale: 0.5, softcap, window, chunked, causal: true },
                sinks.clone(),
            );
            head_out(g, mixed, &p[2], 2, &wanted)
        });
    }
}

#[test]
fn frozen_gather_and_gate_gradients_match_finite_differences() {
    let mut rng = Rng(23);
    let (rows, width, vocab) = (3, 4, 5);
    let table = frozen(rng.fill(vocab * width, 0.7), width);
    let gate = frozen(rng.fill(width, 0.7), width);
    let expand = frozen(rng.fill(2 * width * 3, 0.7), 3);
    let params = vec![Param::new("table", 7, width, rng.fill(7 * width, 1.0))];
    let wanted = targets(rows, vocab);
    check(params, move |g, p| {
        let t = g.param(0, &p[0]);
        let x = g.gather(t, &[2, 5, 2]);
        let switch = g.frozen(x, gate.clone()).unwrap();
        let s = g.sigmoid(switch);
        let x = g.mul_col(x, s);
        let wide = g.frozen_t(x, expand.clone(), 2).unwrap();
        let back = g.slice(wide, 1, width);
        let x = g.add(x, back);
        let out = g.frozen(x, table.clone()).unwrap();
        g.cross_entropy(out, &wanted)
    });
}

#[test]
fn norms_picks_and_activations_match_finite_differences() {
    let mut rng = Rng(31);
    let (rows, width, vocab) = (3, 8, 5);
    let params = vec![
        Param::new("x", rows, width, rng.fill(rows * width, 1.0)),
        Param::new("w", 1, width, rng.fill(width, 1.0)),
        Param::new("b", 1, width, rng.fill(width, 0.5)),
        Param::new("row", 1, width, rng.fill(width, 1.0)),
        Param::new("out", vocab, 2 * width + 2, rng.fill(vocab * (2 * width + 2), 0.5)),
    ];
    let wanted = targets(rows, vocab);
    check(params, |g, p| {
        let x = g.param(0, &p[0]);
        let w = g.param(1, &p[1]);
        let b = g.param(2, &p[2]);
        let layer = g.norm(x, Some(w), Some(b), 4, true, 1e-5);
        let rms = g.norm(x, Some(w), None, 4, false, 1e-5);
        let plain = g.l2_norm(x, 4, 1e-6);
        let r = g.param(3, &p[3]);
        let scaled = g.mul_row(plain, r);
        let a = g.unary(layer, Unary::ReluSquared);
        let s = g.unary(rms, Unary::Softplus);
        let oai = g.glu(a, s, Act::SwigluOai, (1.0, 0.0));
        let situ = g.glu(scaled, s, Act::Situ, (2.0, 3.0));
        let joined = g.join(oai, situ, 2, false);
        let tail = g.pick(joined, 2, width, 1, 1);
        let wide = g.concat(joined, tail);
        head_out(g, wide, &p[4], 4, &wanted)
    });
}

#[test]
fn convolution_and_mix_gradients_match_finite_differences() {
    let mut rng = Rng(41);
    let (rows, width, kernel, vocab) = (5, 3, 3, 4);
    let params = vec![
        Param::new("x", rows, width, rng.fill(rows * width, 1.0)),
        Param::new("kernel", width, kernel, rng.fill(width * kernel, 0.7)),
        Param::new("bias", 1, width, rng.fill(width, 0.3)),
        Param::new("out", vocab, width, rng.fill(vocab * width, 0.5)),
    ];
    let score = rng.fill(width, 1.0);
    let wanted = targets(rows, vocab);
    check(params, move |g, p| {
        let x = g.param(0, &p[0]);
        let w = g.param(1, &p[1]);
        let b = g.param(2, &p[2]);
        let a = g.conv(x, w, Some(b), kernel, true);
        let c = g.conv(x, w, None, kernel, false);
        let mixed = g.mix(vec![x, a, c], score.clone(), 1e-5);
        head_out(g, mixed, &p[3], 3, &wanted)
    });
}

#[test]
fn delta_scan_gradients_match_finite_differences() {
    let mut rng = Rng(53);
    let (rows, size, vocab) = (20, 3, 5);
    for (heads, heads_k, per_dim) in [(2, 1, false), (2, 2, true)] {
        let params = vec![
            Param::new("q", rows, heads_k * size, rng.fill(rows * heads_k * size, 1.0)),
            Param::new("k", rows, heads_k * size, rng.fill(rows * heads_k * size, 1.0)),
            Param::new("v", rows, heads * size, rng.fill(rows * heads * size, 1.0)),
            Param::new(
                "decay",
                rows,
                heads * if per_dim { size } else { 1 },
                rng.fill(rows * heads * if per_dim { size } else { 1 }, 0.5),
            ),
            Param::new("beta", rows, heads, rng.fill(rows * heads, 1.0)),
            Param::new("out", vocab, heads * size, rng.fill(vocab * heads * size, 0.5)),
        ];
        let wanted = targets(rows, vocab);
        check(params, move |g, p| {
            let q = g.param(0, &p[0]);
            let k = g.param(1, &p[1]);
            let q = g.l2_norm(q, size, 1e-6);
            let k = g.l2_norm(k, size, 1e-6);
            let v = g.param(2, &p[2]);
            let d = g.param(3, &p[3]);
            let d = g.unary(d, Unary::Softplus);
            let d = g.scale(d, -1.0);
            let b = g.param(4, &p[4]);
            let b = g.sigmoid(b);
            let o = g.delta(q, k, v, d, b, DeltaSpec { heads, heads_k, size, per_dim });
            head_out(g, o, &p[5], 5, &wanted)
        });
    }
}

#[test]
fn ssm_scan_gradients_match_finite_differences() {
    let mut rng = Rng(67);
    let (rows, heads, groups, size, head_dim, vocab) = (6, 2, 1, 3, 2, 4);
    let inner = heads * head_dim;
    let params = vec![
        Param::new("x", rows, inner, rng.fill(rows * inner, 1.0)),
        Param::new("dt", rows, heads, rng.fill(rows * heads, 1.0)),
        Param::new("b", rows, groups * size, rng.fill(rows * groups * size, 1.0)),
        Param::new("c", rows, groups * size, rng.fill(rows * groups * size, 1.0)),
        Param::new("out", vocab, inner, rng.fill(vocab * inner, 0.5)),
    ];
    let spec = SsmSpec { heads, groups, size, head_dim, a: vec![-0.5, -1.2], d: vec![0.7, -0.3] };
    let wanted = targets(rows, vocab);
    check(params, move |g, p| {
        let x = g.param(0, &p[0]);
        let dt = g.param(1, &p[1]);
        let dt = g.unary(dt, Unary::Softplus);
        let b = g.param(2, &p[2]);
        let c = g.param(3, &p[3]);
        let y = g.ssm(x, dt, b, c, spec.clone());
        head_out(g, y, &p[4], 4, &wanted)
    });
}

fn experts(
    count: usize,
    gating: Gating,
    before: bool,
    act: Act,
    width: usize,
    ff: usize,
    rng: &mut Rng,
) -> Experts<'static> {
    Experts {
        router: Mat::Frozen(frozen(rng.fill(count * width, 1.0), width)),
        router_bias: Some(rng.fill(count, 0.3)),
        probs_bias: None,
        gate: Some(Mat::Frozen(frozen(rng.fill(count * ff * width, 0.6), width))),
        up: Some(Mat::Frozen(frozen(rng.fill(count * ff * width, 0.6), width))),
        gate_up: None,
        down: Mat::Frozen(frozen(rng.fill(count * width * ff, 0.6), ff)),
        gate_bias: Some(rng.fill(count * ff, 0.2)),
        up_bias: None,
        down_bias: Some(rng.fill(count * width, 0.2)),
        down_scale: Some(rng.fill(count, 1.0)),
        count,
        used: count,
        gating,
        normalize: true,
        scale: 1.3,
        act,
        situ: (1.0, 0.0),
        groups: 0,
        group_used: 0,
        before,
        ff,
        width,
    }
}

#[test]
fn frozen_expert_gradients_match_finite_differences() {
    let mut rng = Rng(79);
    let (rows, width, ff, count, vocab) = (3, 4, 3, 3, 5);
    let wanted = targets(rows, vocab);
    let setups = [
        (Gating::Softmax, false, Act::Silu),
        (Gating::Sigmoid, true, Act::Gelu),
        (Gating::SoftmaxWeight, false, Act::SwigluOai),
        (Gating::SqrtSoftplus, false, Act::Silu),
    ];
    for (gating, before, act) in setups {
        let e = experts(count, gating, before, act, width, ff, &mut rng);
        let params = vec![
            Param::new("x", rows, width, rng.fill(rows * width, 1.0)),
            Param::new("r", rows, width, rng.fill(rows * width, 1.0)),
            Param::new("out", vocab, width, rng.fill(vocab * width, 0.5)),
        ];
        let wanted = wanted.clone();
        check(params, move |g, p| {
            let x = g.param(0, &p[0]);
            let r = g.param(1, &p[1]);
            let y = g.moe(x, r, &e).unwrap();
            head_out(g, y, &p[2], 2, &wanted)
        });
    }
}

#[test]
fn trainable_expert_gradients_match_finite_differences() {
    let mut rng = Rng(97);
    let (rows, width, ff, count, vocab) = (3, 4, 3, 2, 5);
    let params = vec![
        Param::new("x", rows, width, rng.fill(rows * width, 1.0)),
        Param::new("router", count, width, rng.fill(count * width, 1.0)),
        Param::new("gate", count * ff, width, rng.fill(count * ff * width, 0.6)),
        Param::new("up", count * ff, width, rng.fill(count * ff * width, 0.6)),
        Param::new("down", count * width, ff, rng.fill(count * width * ff, 0.6)),
        Param::new("out", vocab, width, rng.fill(vocab * width, 0.5)),
    ];
    let wanted = targets(rows, vocab);
    check(params, move |g, p| {
        let x = g.param(0, &p[0]);
        let node = |g: &mut Graph<'static>, i: usize| Mat::Node(g.param(i, &p[i]));
        let e = Experts {
            router: node(g, 1),
            router_bias: None,
            probs_bias: None,
            gate: Some(node(g, 2)),
            up: Some(node(g, 3)),
            gate_up: None,
            down: node(g, 4),
            gate_bias: None,
            up_bias: None,
            down_bias: None,
            down_scale: None,
            count,
            used: count,
            gating: Gating::Softmax,
            normalize: true,
            scale: 1.0,
            act: Act::Silu,
            situ: (1.0, 0.0),
            groups: 0,
            group_used: 0,
            before: false,
            ff,
            width,
        };
        let y = g.moe(x, x, &e).unwrap();
        head_out(g, y, &p[5], 5, &wanted)
    });
}
