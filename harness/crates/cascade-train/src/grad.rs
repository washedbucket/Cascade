//! Automatic differentiation for training: a graph of operations with their backward passes, parameters with per-
//! parameter learning rates and decay.

#![allow(clippy::too_many_arguments)]
use super::gemm::{self, Source};
use super::moe::{Experts, Mat, Route, Rows, View};
use super::scan::{DeltaIn, DeltaSpec, SsmIn, SsmSpec};
use crate::engine::model::Tensor;
use crate::engine::quant;
use crate::engine::recipe::Act;
use anyhow::{Result, ensure};
use rayon::prelude::*;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeStyle {
    Pairs,
    Halves,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Silu,
    Gelu,
    Relu,
    ReluSquared,
    Softplus,
    Sigmoid,
}

impl From<Act> for Unary {
    fn from(act: Act) -> Self {
        match act {
            Act::Gelu => Unary::Gelu,
            Act::Relu => Unary::Relu,
            Act::ReluSquared => Unary::ReluSquared,
            _ => Unary::Silu,
        }
    }
}

pub struct Param {
    pub name: String,
    pub rows: usize,
    pub cols: usize,
    pub data: Arc<Vec<f32>>,
    pub grad: Mutex<Vec<f32>>,
    pub m: Vec<f32>,
    pub v: Vec<f32>,
    /// This parameter's learning rate relative to the schedule's (the Cascade adapter's B matrix learns faster).
    pub lr_scale: f32,
    /// Whether weight decay pulls it toward zero.
    pub decay: bool,
}

impl Param {
    pub fn new(name: &str, rows: usize, cols: usize, data: Vec<f32>) -> Self {
        let n = rows * cols;
        Self {
            name: name.to_string(),
            rows,
            cols,
            data: Arc::new(data),
            grad: Mutex::new(vec![0.0; n]),
            m: vec![0.0; n],
            v: vec![0.0; n],
            lr_scale: 1.0,
            decay: true,
        }
    }

    pub fn tuned(mut self, lr_scale: f32, decay: bool) -> Self {
        self.lr_scale = lr_scale;
        self.decay = decay;
        self
    }

    pub fn values_mut(&mut self) -> &mut Vec<f32> {
        Arc::make_mut(&mut self.data)
    }

    pub fn grads(&mut self) -> &mut Vec<f32> {
        self.grad.get_mut().unwrap_or_else(|e| e.into_inner())
    }

    pub fn gradient(&self) -> Vec<f32> {
        self.grad.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn add_grad(&self, delta: &[f32]) {
        let mut grad = self.grad.lock().unwrap_or_else(|e| e.into_inner());
        gemm::axpy(&mut grad, 1.0, delta);
    }
}

enum Store {
    Owned(Vec<f32>),
    Shared(Arc<Vec<f32>>),
}

impl Deref for Store {
    type Target = [f32];

    fn deref(&self) -> &[f32] {
        match self {
            Store::Owned(v) => v,
            Store::Shared(v) => v,
        }
    }
}

enum Back<'a> {
    Constant,
    Param(usize),
    Add(V, V),
    AddRow(V, V),
    Mul(V, V),
    MulRow(V, V),
    MulCol(V, V),
    Scale(V, f32),
    MatMul(V, V),
    Frozen(V, Tensor<'a>),
    FrozenT(V, Tensor<'a>, usize),
    Adapter(Box<AdapterBack<'a>>),
    Gather(V, Vec<u32>),
    Norm {
        x: V,
        w: Option<V>,
        b: Option<V>,
        part: usize,
        layer: bool,
        eps: f32,
    },
    L2 {
        x: V,
        part: usize,
        eps: f32,
    },
    Rope {
        x: V,
        head: usize,
        offset: usize,
        dims: usize,
        style: RopeStyle,
        cos: Vec<f32>,
        sin: Vec<f32>,
    },
    Attention {
        q: V,
        k: V,
        v: V,
        spec: Heads,
        sinks: Option<Vec<f32>>,
    },
    Pick {
        x: V,
        groups: usize,
        per: usize,
        start: usize,
    },
    Join {
        a: V,
        b: V,
        heads: usize,
        broadcast: bool,
    },
    Moe {
        x: V,
        router: V,
        experts: Box<Experts<'a>>,
        routes: Vec<Route>,
    },
    Softcap(V, f32),
    MeanRows(V),
    Stack(Vec<V>),
    Mse(V, Vec<f32>),
    Unary(V, Unary),
    Glu {
        gate: V,
        up: V,
        act: Act,
        situ: (f32, f32),
    },
    Conv {
        x: V,
        w: V,
        b: Option<V>,
        kernel: usize,
        activate: bool,
        pre: Vec<f32>,
    },
    Delta {
        q: V,
        k: V,
        v: V,
        decay: V,
        beta: V,
        spec: DeltaSpec,
    },
    Ssm {
        x: V,
        dt: V,
        b: V,
        c: V,
        spec: Box<SsmSpec>,
    },
    Mix {
        inputs: Vec<V>,
        score: Vec<f32>,
        eps: f32,
    },
    CrossEntropy {
        logits: V,
        targets: Vec<Option<u32>>,
        probs: Vec<f32>,
        count: usize,
    },
    Distill {
        logits: V,
        targets: Vec<Option<u32>>,
        probs: Vec<f32>,
        soft_probs: Vec<f32>,
        teacher: Vec<Vec<(u32, f32)>>,
        temperature: f32,
        alpha: f32,
        count: usize,
        taught: usize,
    },
}

/// What the fused adapter projection keeps for its backward pass.
struct AdapterBack<'a> {
    x: V,
    weight: Tensor<'a>,
    a: V,
    b: V,
    magnitude: Option<V>,
    scale: f32,
    /// The frozen projection before the magnitude, `x Wᵀ`.
    base: Vec<f32>,
    /// The rank-wide middle of the low-rank path, `x Aᵀ`.
    low: Vec<f32>,
}

type GroupGrads = (usize, Vec<f32>, Vec<f32>, Vec<f32>);

struct Node<'a> {
    rows: usize,
    cols: usize,
    value: Store,
    back: Back<'a>,
}

pub struct Graph<'a> {
    nodes: Vec<Node<'a>>,
    grads: Vec<Vec<f32>>,
}

const GELU_C: f32 = 0.797_884_6;

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

pub fn unary(kind: Unary, x: f32) -> f32 {
    match kind {
        Unary::Silu => x * sigmoid(x),
        Unary::Gelu => 0.5 * x * (1.0 + (GELU_C * (x + 0.044_715 * x * x * x)).tanh()),
        Unary::Relu => x.max(0.0),
        Unary::ReluSquared => x.max(0.0).powi(2),
        Unary::Softplus => {
            if x > 20.0 {
                x
            } else {
                x.exp().ln_1p()
            }
        }
        Unary::Sigmoid => sigmoid(x),
    }
}

pub fn unary_grad(kind: Unary, x: f32) -> f32 {
    match kind {
        Unary::Silu => {
            let s = sigmoid(x);
            s * (1.0 + x * (1.0 - s))
        }
        Unary::Gelu => {
            let t = (GELU_C * (x + 0.044_715 * x * x * x)).tanh();
            0.5 * (1.0 + t) + 0.5 * x * (1.0 - t * t) * GELU_C * (1.0 + 3.0 * 0.044_715 * x * x)
        }
        Unary::Relu => {
            if x > 0.0 {
                1.0
            } else {
                0.0
            }
        }
        Unary::ReluSquared => 2.0 * x.max(0.0),
        Unary::Softplus => {
            if x > 20.0 {
                1.0
            } else {
                sigmoid(x)
            }
        }
        Unary::Sigmoid => {
            let s = sigmoid(x);
            s * (1.0 - s)
        }
    }
}

pub fn glu(act: Act, situ: (f32, f32), g: f32, u: f32) -> f32 {
    match act {
        Act::SwigluOai => {
            let x = g.min(7.0);
            x * sigmoid(1.702 * x) * (u.clamp(-7.0, 7.0) + 1.0)
        }
        Act::Situ => {
            let (beta, linear) = situ;
            let a = beta * (g / beta).tanh() * sigmoid(g);
            a * if linear > 0.0 { linear * (u / linear).tanh() } else { u }
        }
        _ => unary(Unary::from(act), g) * u,
    }
}

pub fn glu_grad(act: Act, situ: (f32, f32), g: f32, u: f32) -> (f32, f32) {
    match act {
        Act::SwigluOai => {
            let x = g.min(7.0);
            let s = sigmoid(1.702 * x);
            let dx = if g < 7.0 { s * (1.0 + 1.702 * x * (1.0 - s)) } else { 0.0 };
            let dy = if u > -7.0 && u < 7.0 { 1.0 } else { 0.0 };
            (dx * (u.clamp(-7.0, 7.0) + 1.0), x * s * dy)
        }
        Act::Situ => {
            let (beta, linear) = situ;
            let t = (g / beta).tanh();
            let s = sigmoid(g);
            let a = beta * t * s;
            let da = (1.0 - t * t) * s + beta * t * s * (1.0 - s);
            let (uu, du) = if linear > 0.0 {
                let tu = (u / linear).tanh();
                (linear * tu, 1.0 - tu * tu)
            } else {
                (u, 1.0)
            };
            (da * uu, a * du)
        }
        _ => {
            let kind = Unary::from(act);
            (unary_grad(kind, g) * u, unary(kind, g))
        }
    }
}

fn stats(x: &[f32], layer: bool, eps: f32) -> (f32, f32) {
    let n = x.len() as f32;
    if layer {
        let mean = x.iter().sum::<f32>() / n;
        let var = x.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
        (mean, 1.0 / (var + eps).sqrt())
    } else {
        (0.0, 1.0 / (x.iter().map(|v| v * v).sum::<f32>() / n + eps).sqrt())
    }
}

fn rotate(
    values: &mut [f32],
    head: usize,
    offset: usize,
    dims: usize,
    style: RopeStyle,
    cos: &[f32],
    sin: &[f32],
    rows: usize,
    inverse: bool,
) {
    let half = dims / 2;
    let heads_per_row = values.len() / rows / head;
    for t in 0..rows {
        for h in 0..heads_per_row {
            let base = (t * heads_per_row + h) * head + offset;
            for i in 0..half {
                let (a, b) = match style {
                    RopeStyle::Pairs => (base + 2 * i, base + 2 * i + 1),
                    RopeStyle::Halves => (base + i, base + i + half),
                };
                let c = cos[t * half + i];
                let s = if inverse { -sin[t * half + i] } else { sin[t * half + i] };
                let (x0, x1) = (values[a], values[b]);
                values[a] = x0 * c - x1 * s;
                values[b] = x0 * s + x1 * c;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heads {
    pub heads: usize,
    pub heads_kv: usize,
    pub dim: usize,
    pub value_dim: usize,
    pub scale: f32,
    pub softcap: f32,
    pub window: Option<usize>,
    pub chunked: bool,
    /// Each position sees only earlier ones (language models); `false` lets every position see all the others, as
    /// encoders and diffusion transformers need.
    pub causal: bool,
}

struct Scores {
    start: usize,
    probs: Vec<f32>,
    capped: Vec<f32>,
}

fn head_scores(q: &[f32], k: &[f32], t: usize, h: usize, g: usize, spec: &Heads, sinks: Option<&[f32]>) -> Scores {
    let dim = spec.dim;
    let (start, end) = if spec.causal {
        let start = match spec.window {
            Some(w) if spec.chunked && w > 0 => t / w * w,
            Some(w) => (t + 1).saturating_sub(w),
            None => 0,
        };
        (start, t)
    } else {
        (0, k.len() / (spec.heads_kv * dim).max(1) - 1)
    };
    let query = &q[(t * spec.heads + h) * dim..(t * spec.heads + h + 1) * dim];
    let mut capped = Vec::new();
    let mut scores: Vec<f32> = (start..=end)
        .map(|s| {
            let key = &k[(s * spec.heads_kv + g) * dim..(s * spec.heads_kv + g + 1) * dim];
            let mut dot = gemm::dot(query, key);
            if spec.softcap > 0.0 {
                dot = spec.softcap * (dot / spec.softcap).tanh();
                capped.push(dot);
            }
            dot * spec.scale
        })
        .collect();
    let sink = sinks.map(|s| s[h]);
    let peak = scores.iter().copied().fold(sink.unwrap_or(f32::NEG_INFINITY), f32::max);
    let mut total = sink.map(|s| (s - peak).exp()).unwrap_or(0.0);
    for s in scores.iter_mut() {
        *s = (*s - peak).exp();
        total += *s;
    }
    for s in scores.iter_mut() {
        *s /= total;
    }
    Scores { start, probs: scores, capped }
}

fn view<'s, 'a: 's>(nodes: &'s [Node<'a>], experts: &'s Experts<'a>) -> View<'s> {
    let rows = |m: &'s Mat<'a>| match m {
        Mat::Frozen(t) => Rows::Quant(t),
        Mat::Node(v) => Rows::Dense(&nodes[v.0].value[..], nodes[v.0].cols),
        Mat::Param(_) => Rows::Dense(&[], 0),
    };
    View {
        router: rows(&experts.router),
        gate: experts.gate.as_ref().map(rows),
        up: experts.up.as_ref().map(rows),
        gate_up: experts.gate_up.as_ref().map(rows),
        down: rows(&experts.down),
    }
}

impl<'a> Default for Graph<'a> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> Graph<'a> {
    pub fn new() -> Self {
        Self { nodes: Vec::new(), grads: Vec::new() }
    }

    fn push(&mut self, rows: usize, cols: usize, value: Vec<f32>, back: Back<'a>) -> V {
        debug_assert_eq!(value.len(), rows * cols);
        self.nodes.push(Node { rows, cols, value: Store::Owned(value), back });
        V(self.nodes.len() - 1)
    }

    pub fn bytes(&self) -> usize {
        let values: usize =
            self.nodes.iter().map(|n| if let Store::Owned(v) = &n.value { v.capacity() * 4 } else { 0 }).sum();
        values + self.grads.iter().map(|g| g.capacity() * 4).sum::<usize>()
    }

    pub fn value(&self, v: V) -> &[f32] {
        &self.nodes[v.0].value
    }

    pub fn shape(&self, v: V) -> (usize, usize) {
        (self.nodes[v.0].rows, self.nodes[v.0].cols)
    }

    pub fn constant(&mut self, rows: usize, cols: usize, value: Vec<f32>) -> V {
        self.push(rows, cols, value, Back::Constant)
    }

    pub fn param(&mut self, id: usize, param: &Param) -> V {
        self.nodes.push(Node {
            rows: param.rows,
            cols: param.cols,
            value: Store::Shared(param.data.clone()),
            back: Back::Param(id),
        });
        V(self.nodes.len() - 1)
    }

    pub fn add(&mut self, a: V, b: V) -> V {
        let (rows, cols) = self.shape(a);
        let value = self.value(a).iter().zip(self.value(b)).map(|(x, y)| x + y).collect();
        self.push(rows, cols, value, Back::Add(a, b))
    }

    pub fn add_row(&mut self, a: V, bias: V) -> V {
        let (rows, cols) = self.shape(a);
        let b = self.value(bias).to_vec();
        let value =
            self.value(a).chunks(cols).flat_map(|r| r.iter().zip(&b).map(|(x, y)| x + y).collect::<Vec<_>>()).collect();
        self.push(rows, cols, value, Back::AddRow(a, bias))
    }

    pub fn mul(&mut self, a: V, b: V) -> V {
        let (rows, cols) = self.shape(a);
        let value = self.value(a).iter().zip(self.value(b)).map(|(x, y)| x * y).collect();
        self.push(rows, cols, value, Back::Mul(a, b))
    }

    pub fn mul_row(&mut self, x: V, row: V) -> V {
        let (rows, cols) = self.shape(x);
        let r = self.value(row).to_vec();
        let value =
            self.value(x).chunks(cols).flat_map(|x| x.iter().zip(&r).map(|(a, b)| a * b).collect::<Vec<_>>()).collect();
        self.push(rows, cols, value, Back::MulRow(x, row))
    }

    pub fn mul_col(&mut self, x: V, column: V) -> V {
        let (rows, cols) = self.shape(x);
        let c = self.value(column).to_vec();
        let value =
            self.value(x).chunks(cols).zip(&c).flat_map(|(r, s)| r.iter().map(|v| v * s).collect::<Vec<_>>()).collect();
        self.push(rows, cols, value, Back::MulCol(x, column))
    }

    pub fn scale(&mut self, a: V, s: f32) -> V {
        let (rows, cols) = self.shape(a);
        let value = self.value(a).iter().map(|x| x * s).collect();
        self.push(rows, cols, value, Back::Scale(a, s))
    }

    pub fn matmul(&mut self, x: V, w: V) -> V {
        let (rows, cols) = self.shape(x);
        let (out, inner) = self.shape(w);
        assert_eq!(inner, cols, "matmul shapes do not line up");
        let source = if matches!(self.nodes[w.0].back, Back::Param(_)) {
            Source::Param(self.value(w))
        } else {
            Source::Dense(self.value(w))
        };
        let value = gemm::forward(self.value(x), rows, cols, source).expect("dense projection shapes were checked");
        self.push(rows, out, value, Back::MatMul(x, w))
    }

    pub fn frozen(&mut self, x: V, weight: Tensor<'a>) -> Result<V> {
        let (rows, cols) = self.shape(x);
        let out = weight.rows();
        let value = gemm::forward(self.value(x), rows, cols, Source::Quant(&weight))?;
        Ok(self.push(rows, out, value, Back::Frozen(x, weight)))
    }

    /// A frozen projection with its adapter in one node: `(1 + m) ⊙ x Wᵀ + scale · (x Aᵀ) Bᵀ`. Against the
    /// same graph built from separate nodes it keeps two fewer `tokens x out` buffers per projection and makes
    /// one pass over the output instead of four, which is most of what an adapted step costs beyond the frozen
    /// matrix product itself.
    pub fn adapter(&mut self, x: V, weight: Tensor<'a>, a: V, b: V, magnitude: Option<V>, scale: f32) -> Result<V> {
        let (rows, cols) = self.shape(x);
        let out = weight.rows();
        let (rank, inner) = self.shape(a);
        ensure!(inner == cols && self.shape(b) == (out, rank), "adapter shapes do not line up");
        let xv = self.value(x);
        let base = gemm::forward(xv, rows, cols, Source::Quant(&weight))?;
        let low = gemm::forward(xv, rows, cols, Source::Param(self.value(a)))?;
        let mut value = gemm::forward(&low, rows, rank, Source::Param(self.value(b)))?;
        let m = magnitude.map(|m| self.value(m).to_vec());
        value
            .par_chunks_mut(out)
            .zip(base.par_chunks(out))
            .for_each(|(y, base)| cascade_adapter::combine(y, base, m.as_deref(), scale));
        Ok(self.push(
            rows,
            out,
            value,
            Back::Adapter(Box::new(AdapterBack { x, weight, a, b, magnitude, scale, base, low })),
        ))
    }

    pub fn frozen_t(&mut self, x: V, weight: Tensor<'a>, blocks: usize) -> Result<V> {
        let (rows, inner) = self.shape(x);
        let width = weight.row_length();
        ensure!(
            weight.rows() == blocks * inner,
            "a transposed frozen weight has {} rows but {blocks} blocks of {inner} were expected",
            weight.rows()
        );
        let xv = self.value(x);
        let parts: Vec<Result<Vec<f32>>> = (0..blocks)
            .into_par_iter()
            .map(|b| {
                let mut part = vec![0.0f32; rows * width];
                let mut row = vec![0.0f32; width];
                for r in 0..inner {
                    quant::dequantize(weight.kind, weight.row(b * inner + r)?, &mut row)?;
                    for t in 0..rows {
                        let s = xv[t * inner + r];
                        if s != 0.0 {
                            gemm::axpy(&mut part[t * width..(t + 1) * width], s, &row);
                        }
                    }
                }
                Ok(part)
            })
            .collect();
        let mut value = vec![0.0f32; rows * blocks * width];
        for (b, part) in parts.into_iter().enumerate() {
            let part = part?;
            for t in 0..rows {
                value[(t * blocks + b) * width..(t * blocks + b + 1) * width]
                    .copy_from_slice(&part[t * width..(t + 1) * width]);
            }
        }
        Ok(self.push(rows, blocks * width, value, Back::FrozenT(x, weight, blocks)))
    }

    pub fn gather(&mut self, table: V, ids: &[u32]) -> V {
        let (_, cols) = self.shape(table);
        let tv = self.value(table);
        let value = ids.iter().flat_map(|id| tv[*id as usize * cols..(*id as usize + 1) * cols].to_vec()).collect();
        self.push(ids.len(), cols, value, Back::Gather(table, ids.to_vec()))
    }

    pub fn rms_norm(&mut self, x: V, w: V, eps: f32) -> V {
        let part = self.shape(w).1;
        self.norm(x, Some(w), None, part, false, eps)
    }

    pub fn norm(&mut self, x: V, w: Option<V>, b: Option<V>, part: usize, layer: bool, eps: f32) -> V {
        let (rows, cols) = self.shape(x);
        let part = if part == 0 { cols } else { part };
        let wv = w.map(|w| self.value(w).to_vec());
        let bv = b.map(|b| self.value(b).to_vec());
        let mut value = self.value(x).to_vec();
        value.par_chunks_mut(cols).for_each(|row| {
            for (pi, chunk) in row.chunks_mut(part).enumerate() {
                let (mean, inv) = stats(chunk, layer, eps);
                for (i, v) in chunk.iter_mut().enumerate() {
                    let c = pi * part + i;
                    let mut y = (*v - mean) * inv;
                    if let Some(w) = &wv {
                        y *= w[c % w.len()];
                    }
                    if let Some(b) = &bv {
                        y += b[c % b.len()];
                    }
                    *v = y;
                }
            }
        });
        self.push(rows, cols, value, Back::Norm { x, w, b, part, layer, eps })
    }

    pub fn l2_norm(&mut self, x: V, part: usize, eps: f32) -> V {
        let (rows, cols) = self.shape(x);
        let mut value = self.value(x).to_vec();
        for chunk in value.chunks_mut(part) {
            let inv = 1.0 / (chunk.iter().map(|v| v * v).sum::<f32>() + eps).sqrt();
            chunk.iter_mut().for_each(|v| *v *= inv);
        }
        self.push(rows, cols, value, Back::L2 { x, part, eps })
    }

    pub fn rope(
        &mut self,
        x: V,
        head: usize,
        offset: usize,
        dims: usize,
        style: RopeStyle,
        cos: Vec<f32>,
        sin: Vec<f32>,
    ) -> V {
        let (rows, cols) = self.shape(x);
        let mut value = self.value(x).to_vec();
        if dims > 0 {
            rotate(&mut value, head, offset, dims, style, &cos, &sin, rows, false);
        }
        self.push(rows, cols, value, Back::Rope { x, head, offset, dims, style, cos, sin })
    }

    pub fn attention(&mut self, q: V, k: V, v: V, spec: Heads, sinks: Option<Vec<f32>>) -> V {
        let (rows, _) = self.shape(q);
        let (qv, kv, vv) = (self.value(q), self.value(k), self.value(v));
        let (heads, heads_kv, vd) = (spec.heads, spec.heads_kv, spec.value_dim);
        let group = heads / heads_kv.max(1);
        let mut value = vec![0.0f32; rows * heads * vd];
        value.par_chunks_mut(heads * vd).enumerate().for_each(|(t, row)| {
            for h in 0..heads {
                let g = h / group;
                let scores = head_scores(qv, kv, t, h, g, &spec, sinks.as_deref());
                let out = &mut row[h * vd..(h + 1) * vd];
                for (offset, w) in scores.probs.iter().enumerate() {
                    let s = scores.start + offset;
                    gemm::axpy(out, *w, &vv[(s * heads_kv + g) * vd..(s * heads_kv + g + 1) * vd]);
                }
            }
        });
        self.push(rows, heads * vd, value, Back::Attention { q, k, v, spec, sinks })
    }

    pub fn moe(&mut self, x: V, router: V, experts: &Experts<'a>) -> Result<V> {
        let (rows, _) = self.shape(x);
        let (value, routes) = {
            let view = view(&self.nodes, experts);
            experts.forward(&view, self.value(x), self.value(router), rows)?
        };
        Ok(self.push(rows, experts.width, value, Back::Moe { x, router, experts: Box::new(experts.clone()), routes }))
    }

    pub fn slice(&mut self, x: V, start: usize, width: usize) -> V {
        let cols = self.shape(x).1;
        self.pick(x, 1, cols, start, width)
    }

    pub fn pick(&mut self, x: V, groups: usize, per: usize, start: usize, width: usize) -> V {
        let (rows, cols) = self.shape(x);
        let mut value = Vec::with_capacity(rows * groups * width);
        for row in self.value(x).chunks(cols) {
            for g in 0..groups {
                value.extend_from_slice(&row[g * per + start..g * per + start + width]);
            }
        }
        self.push(rows, groups * width, value, Back::Pick { x, groups, per, start })
    }

    pub fn join(&mut self, a: V, b: V, heads: usize, broadcast: bool) -> V {
        let (rows, acols) = self.shape(a);
        let bcols = self.shape(b).1;
        let (wa, wb) = (acols / heads, if broadcast { bcols } else { bcols / heads });
        let mut value = Vec::with_capacity(rows * heads * (wa + wb));
        for t in 0..rows {
            let ar = &self.value(a)[t * acols..(t + 1) * acols];
            let br = &self.value(b)[t * bcols..(t + 1) * bcols];
            for h in 0..heads {
                value.extend_from_slice(&ar[h * wa..(h + 1) * wa]);
                let hb = if broadcast { 0 } else { h };
                value.extend_from_slice(&br[hb * wb..(hb + 1) * wb]);
            }
        }
        self.push(rows, heads * (wa + wb), value, Back::Join { a, b, heads, broadcast })
    }

    pub fn concat(&mut self, a: V, b: V) -> V {
        self.join(a, b, 1, false)
    }

    /// The rows of `parts` one after another, all with the same width: a picture's tokens in front of a sentence's.
    pub fn stack(&mut self, parts: &[V]) -> V {
        let cols = self.shape(parts[0]).1;
        let mut value = Vec::new();
        for p in parts {
            assert_eq!(self.shape(*p).1, cols, "stacked rows must have the same width");
            value.extend_from_slice(self.value(*p));
        }
        let rows = value.len() / cols.max(1);
        self.push(rows, cols, value, Back::Stack(parts.to_vec()))
    }

    /// The mean of all rows, as one row: pooling for classifiers.
    pub fn mean_rows(&mut self, x: V) -> V {
        let (rows, cols) = self.shape(x);
        let mut value = vec![0.0f32; cols];
        for row in self.value(x).chunks(cols) {
            gemm::axpy(&mut value, 1.0 / rows.max(1) as f32, row);
        }
        self.push(1, cols, value, Back::MeanRows(x))
    }

    /// Mean squared error against `target`, the loss of flow-matching and regression models.
    pub fn mse(&mut self, pred: V, target: Vec<f32>) -> V {
        let p = self.value(pred);
        assert_eq!(p.len(), target.len(), "the target does not match the prediction");
        let loss = p.iter().zip(&target).map(|(a, b)| f64::from(a - b) * f64::from(a - b)).sum::<f64>()
            / p.len().max(1) as f64;
        self.push(1, 1, vec![loss as f32], Back::Mse(pred, target))
    }

    pub fn softcap(&mut self, x: V, cap: f32) -> V {
        let (rows, cols) = self.shape(x);
        let value = self.value(x).iter().map(|v| cap * (v / cap).tanh()).collect();
        self.push(rows, cols, value, Back::Softcap(x, cap))
    }

    pub fn unary(&mut self, x: V, kind: Unary) -> V {
        let (rows, cols) = self.shape(x);
        let value = self.value(x).iter().map(|v| unary(kind, *v)).collect();
        self.push(rows, cols, value, Back::Unary(x, kind))
    }

    pub fn sigmoid(&mut self, x: V) -> V {
        self.unary(x, Unary::Sigmoid)
    }

    pub fn glu(&mut self, gate: V, up: V, act: Act, situ: (f32, f32)) -> V {
        let (rows, cols) = self.shape(gate);
        let value = self.value(gate).iter().zip(self.value(up)).map(|(g, u)| glu(act, situ, *g, *u)).collect();
        self.push(rows, cols, value, Back::Glu { gate, up, act, situ })
    }

    pub fn silu_mul(&mut self, gate: V, up: V) -> V {
        self.glu(gate, up, Act::Silu, (1.0, 0.0))
    }

    pub fn gelu_mul(&mut self, gate: V, up: V) -> V {
        self.glu(gate, up, Act::Gelu, (1.0, 0.0))
    }

    pub fn conv(&mut self, x: V, w: V, b: Option<V>, kernel: usize, activate: bool) -> V {
        let (rows, cols) = self.shape(x);
        let (xv, wv) = (self.value(x), self.value(w));
        let bv = b.map(|b| self.value(b));
        let mut pre = vec![0.0f32; rows * cols];
        pre.par_chunks_mut(cols).enumerate().for_each(|(t, row)| {
            for (c, slot) in row.iter_mut().enumerate() {
                let mut sum = bv.map_or(0.0, |b| b[c]);
                for j in 0..kernel {
                    if let Some(src) = (t + j).checked_sub(kernel - 1) {
                        sum += wv[c * kernel + j] * xv[src * cols + c];
                    }
                }
                *slot = sum;
            }
        });
        let value = if activate { pre.iter().map(|v| unary(Unary::Silu, *v)).collect() } else { pre.clone() };
        self.push(rows, cols, value, Back::Conv { x, w, b, kernel, activate, pre })
    }

    pub fn delta(&mut self, q: V, k: V, v: V, decay: V, beta: V, spec: DeltaSpec) -> V {
        let rows = self.shape(q).0;
        let value = DeltaIn {
            q: self.value(q),
            k: self.value(k),
            v: self.value(v),
            decay: self.value(decay),
            beta: self.value(beta),
            rows,
            spec,
        }
        .forward();
        self.push(rows, spec.heads * spec.size, value, Back::Delta { q, k, v, decay, beta, spec })
    }

    pub fn ssm(&mut self, x: V, dt: V, b: V, c: V, spec: SsmSpec) -> V {
        let (rows, cols) = self.shape(x);
        let value =
            SsmIn { x: self.value(x), dt: self.value(dt), b: self.value(b), c: self.value(c), rows, spec: &spec }
                .forward();
        self.push(rows, cols, value, Back::Ssm { x, dt, b, c, spec: Box::new(spec) })
    }

    fn mix_weights(&self, inputs: &[V], score: &[f32], eps: f32, t: usize, cols: usize) -> Vec<f32> {
        let rates: Vec<f32> = inputs
            .iter()
            .map(|v| {
                let row = &self.value(*v)[t * cols..(t + 1) * cols];
                let (_, inv) = stats(row, false, eps);
                row.iter().zip(score).map(|(x, s)| x * inv * s).sum()
            })
            .collect();
        let peak = rates.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let e: Vec<f32> = rates.iter().map(|r| (r - peak).exp()).collect();
        let total: f32 = e.iter().sum();
        e.iter().map(|v| v / total).collect()
    }

    pub fn mix(&mut self, inputs: Vec<V>, score: Vec<f32>, eps: f32) -> V {
        let (rows, cols) = self.shape(inputs[0]);
        let mut value = vec![0.0f32; rows * cols];
        for t in 0..rows {
            let alphas = self.mix_weights(&inputs, &score, eps, t, cols);
            for (input, a) in inputs.iter().zip(&alphas) {
                for (o, v) in
                    value[t * cols..(t + 1) * cols].iter_mut().zip(&self.value(*input)[t * cols..(t + 1) * cols])
                {
                    *o += a * v;
                }
            }
        }
        self.push(rows, cols, value, Back::Mix { inputs, score, eps })
    }

    pub fn cross_entropy(&mut self, logits: V, targets: &[Option<u32>]) -> V {
        let (rows, cols) = self.shape(logits);
        let lv = self.value(logits);
        let mut probs = vec![0.0f32; rows * cols];
        let mut loss = 0.0f64;
        let mut count = 0usize;
        for t in 0..rows {
            let row = &lv[t * cols..(t + 1) * cols];
            let peak = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let total: f32 = row.iter().map(|v| (v - peak).exp()).sum();
            for (p, v) in probs[t * cols..(t + 1) * cols].iter_mut().zip(row) {
                *p = (v - peak).exp() / total;
            }
            if let Some(target) = targets.get(t).copied().flatten() {
                loss -= f64::from(probs[t * cols + target as usize].max(1e-12).ln());
                count += 1;
            }
        }
        let mean = if count > 0 { (loss / count as f64) as f32 } else { 0.0 };
        self.push(1, 1, vec![mean], Back::CrossEntropy { logits, targets: targets.to_vec(), probs, count })
    }

    /// Knowledge distillation loss: `alpha` times the KL divergence from the teacher's distribution to
    /// the student's at temperature `t` (scaled by t², as in Hinton et al.), plus `1 - alpha` times
    /// the cross entropy on the text. The teacher gives its top tokens per position; their
    /// probabilities are renormalized.
    pub fn distill(
        &mut self,
        logits: V,
        targets: &[Option<u32>],
        teacher: &[Vec<(u32, f32)>],
        t: f32,
        alpha: f32,
    ) -> V {
        let (rows, cols) = self.shape(logits);
        let lv = self.value(logits);
        let mut probs = vec![0.0f32; rows * cols];
        let mut soft_probs = vec![0.0f32; rows * cols];
        let (mut ce, mut kl) = (0.0f64, 0.0f64);
        let (mut count, mut taught) = (0usize, 0usize);
        let mut normalized: Vec<Vec<(u32, f32)>> = Vec::with_capacity(rows);
        for r in 0..rows {
            let row = &lv[r * cols..(r + 1) * cols];
            let peak = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let total: f32 = row.iter().map(|v| (v - peak).exp()).sum();
            let soft_total: f32 = row.iter().map(|v| ((v - peak) / t).exp()).sum();
            for c in 0..cols {
                probs[r * cols + c] = (row[c] - peak).exp() / total;
                soft_probs[r * cols + c] = ((row[c] - peak) / t).exp() / soft_total;
            }
            if let Some(target) = targets.get(r).copied().flatten() {
                ce -= f64::from(probs[r * cols + target as usize].max(1e-12).ln());
                count += 1;
            }
            let given: Vec<(u32, f32)> = teacher
                .get(r)
                .map(|v| v.iter().filter(|(id, p)| (*id as usize) < cols && *p > 0.0).copied().collect())
                .unwrap_or_default();
            let mass: f32 = given.iter().map(|(_, p)| p).sum();
            if mass > 0.0 {
                let given: Vec<(u32, f32)> = given.into_iter().map(|(id, p)| (id, p / mass)).collect();
                for (id, p) in &given {
                    kl += f64::from(p * (p.ln() - soft_probs[r * cols + *id as usize].max(1e-12).ln()));
                }
                taught += 1;
                normalized.push(given);
            } else {
                normalized.push(Vec::new());
            }
        }
        let ce = if count > 0 { ce / count as f64 } else { 0.0 };
        let kl = if taught > 0 { kl / taught as f64 } else { 0.0 };
        let value = (f64::from(alpha) * f64::from(t * t) * kl + f64::from(1.0 - alpha) * ce) as f32;
        self.push(
            1,
            1,
            vec![value],
            Back::Distill {
                logits,
                targets: targets.to_vec(),
                probs,
                soft_probs,
                teacher: normalized,
                temperature: t,
                alpha,
                count,
                taught,
            },
        )
    }

    fn accumulate(&mut self, v: V, delta: &[f32]) {
        let slot = &mut self.grads[v.0];
        if slot.is_empty() {
            *slot = delta.to_vec();
        } else {
            for (a, b) in slot.iter_mut().zip(delta) {
                *a += b;
            }
        }
    }

    pub fn backward(&mut self, root: V, params: &[Param]) -> Result<()> {
        self.grads = vec![Vec::new(); self.nodes.len()];
        self.grads[root.0] = vec![1.0];
        for index in (0..=root.0).rev() {
            let g = std::mem::take(&mut self.grads[index]);
            if g.is_empty() {
                continue;
            }
            let (rows, cols) = (self.nodes[index].rows, self.nodes[index].cols);
            let back = std::mem::replace(&mut self.nodes[index].back, Back::Constant);
            match &back {
                Back::Constant => {}
                Back::Param(id) => params[*id].add_grad(&g),
                Back::Add(a, b) => {
                    self.accumulate(*a, &g);
                    self.accumulate(*b, &g);
                }
                Back::AddRow(a, bias) => {
                    self.accumulate(*a, &g);
                    let mut db = vec![0.0f32; cols];
                    for row in g.chunks(cols) {
                        for (d, x) in db.iter_mut().zip(row) {
                            *d += x;
                        }
                    }
                    self.accumulate(*bias, &db);
                }
                Back::Mul(a, b) => {
                    let da: Vec<f32> = g.iter().zip(self.value(*b)).map(|(g, y)| g * y).collect();
                    let db: Vec<f32> = g.iter().zip(self.value(*a)).map(|(g, x)| g * x).collect();
                    self.accumulate(*a, &da);
                    self.accumulate(*b, &db);
                }
                Back::MulRow(x, row) => {
                    let r = self.value(*row).to_vec();
                    let xv = self.value(*x);
                    let dx: Vec<f32> = g
                        .chunks(cols)
                        .flat_map(|gr| gr.iter().zip(&r).map(|(a, b)| a * b).collect::<Vec<_>>())
                        .collect();
                    let mut dr = vec![0.0f32; cols];
                    for (gr, xr) in g.chunks(cols).zip(xv.chunks(cols)) {
                        for ((d, a), b) in dr.iter_mut().zip(gr).zip(xr) {
                            *d += a * b;
                        }
                    }
                    self.accumulate(*x, &dx);
                    self.accumulate(*row, &dr);
                }
                Back::MulCol(x, column) => {
                    let c = self.value(*column).to_vec();
                    let xv = self.value(*x);
                    let dx: Vec<f32> =
                        g.chunks(cols).zip(&c).flat_map(|(r, s)| r.iter().map(|v| v * s).collect::<Vec<_>>()).collect();
                    let dc: Vec<f32> = g
                        .chunks(cols)
                        .zip(xv.chunks(cols))
                        .map(|(gr, xr)| gr.iter().zip(xr).map(|(a, b)| a * b).sum())
                        .collect();
                    self.accumulate(*x, &dx);
                    self.accumulate(*column, &dc);
                }
                Back::Scale(a, s) => {
                    let da: Vec<f32> = g.iter().map(|x| x * s).collect();
                    self.accumulate(*a, &da);
                }
                Back::MatMul(x, w) => {
                    let (_, inner) = self.shape(*x);
                    let source = if matches!(self.nodes[w.0].back, Back::Param(_)) {
                        Source::Param(self.value(*w))
                    } else {
                        Source::Dense(self.value(*w))
                    };
                    let dx = gemm::input_grad(&g, rows, inner, source)?;
                    let dw = gemm::weight_grad(&g, self.value(*x), rows, cols, inner);
                    self.accumulate(*x, &dx);
                    self.accumulate(*w, &dw);
                }
                Back::Frozen(x, weight) => {
                    let (_, inner) = self.shape(*x);
                    let dx = gemm::input_grad(&g, rows, inner, Source::Quant(weight))?;
                    self.accumulate(*x, &dx);
                }
                Back::Adapter(ad) => {
                    let (_, inner) = self.shape(ad.x);
                    let (rank, _) = self.shape(ad.a);
                    let m = ad.magnitude.map(|m| self.value(m).to_vec());
                    if let Some(id) = ad.magnitude {
                        let mut dm = vec![0.0f32; cols];
                        for (gr, br) in g.chunks(cols).zip(ad.base.chunks(cols)) {
                            cascade_adapter::magnitude_grad(&mut dm, gr, br);
                        }
                        self.accumulate(id, &dm);
                    }
                    let scaled: Vec<f32> = g.iter().map(|v| v * ad.scale).collect();
                    let dlow = gemm::input_grad(&scaled, rows, rank, Source::Param(self.value(ad.b)))?;
                    let db = gemm::weight_grad(&scaled, &ad.low, rows, cols, rank);
                    let da = gemm::weight_grad(&dlow, self.value(ad.x), rows, rank, inner);
                    let through = match &m {
                        Some(m) => g
                            .par_chunks(cols)
                            .flat_map_iter(|gr| gr.iter().zip(m).map(|(g, m)| g * (1.0 + m)).collect::<Vec<_>>())
                            .collect(),
                        None => g.clone(),
                    };
                    let mut dx = gemm::input_grad(&through, rows, inner, Source::Quant(&ad.weight))?;
                    let from_low = gemm::input_grad(&dlow, rows, inner, Source::Param(self.value(ad.a)))?;
                    dx.par_iter_mut().zip(from_low.par_iter()).for_each(|(d, l)| *d += l);
                    self.accumulate(ad.x, &dx);
                    self.accumulate(ad.a, &da);
                    self.accumulate(ad.b, &db);
                }
                Back::FrozenT(x, weight, blocks) => {
                    let (_, inner) = self.shape(*x);
                    let width = weight.row_length();
                    let blocks = *blocks;
                    let columns: Vec<Result<Vec<f32>>> = (0..inner)
                        .into_par_iter()
                        .map(|r| {
                            let mut column = vec![0.0f32; rows];
                            let mut row = vec![0.0f32; width];
                            for b in 0..blocks {
                                quant::dequantize(weight.kind, weight.row(b * inner + r)?, &mut row)?;
                                for (t, slot) in column.iter_mut().enumerate() {
                                    *slot +=
                                        gemm::dot(&row, &g[(t * blocks + b) * width..(t * blocks + b + 1) * width]);
                                }
                            }
                            Ok(column)
                        })
                        .collect();
                    let mut dx = vec![0.0f32; rows * inner];
                    for (r, column) in columns.into_iter().enumerate() {
                        for (t, v) in column?.into_iter().enumerate() {
                            dx[t * inner + r] = v;
                        }
                    }
                    self.accumulate(*x, &dx);
                }
                Back::Gather(table, ids) if matches!(self.nodes[table.0].back, Back::Param(_)) => {
                    let Back::Param(id) = self.nodes[table.0].back else { unreachable!() };
                    let tcols = self.shape(*table).1;
                    let mut grad = params[id].grad.lock().unwrap_or_else(|e| e.into_inner());
                    for (t, row) in ids.iter().enumerate() {
                        gemm::axpy(
                            &mut grad[*row as usize * tcols..(*row as usize + 1) * tcols],
                            1.0,
                            &g[t * tcols..(t + 1) * tcols],
                        );
                    }
                }
                Back::Gather(table, ids) => {
                    let (trows, tcols) = self.shape(*table);
                    let mut dt = vec![0.0f32; trows * tcols];
                    for (t, id) in ids.iter().enumerate() {
                        for (d, x) in dt[*id as usize * tcols..(*id as usize + 1) * tcols]
                            .iter_mut()
                            .zip(&g[t * tcols..(t + 1) * tcols])
                        {
                            *d += x;
                        }
                    }
                    self.accumulate(*table, &dt);
                }
                Back::Norm { x, w, b, part, layer, eps } => {
                    let (part, layer, eps) = (*part, *layer, *eps);
                    let wv = w.map(|w| self.value(w).to_vec());
                    let xv = self.value(*x);
                    let mut dx = vec![0.0f32; xv.len()];
                    let mut dw = vec![0.0f32; wv.as_ref().map_or(0, Vec::len)];
                    let mut db = vec![0.0f32; b.map_or(0, |b| self.shape(b).1)];
                    for ((row, grow), drow) in xv.chunks(cols).zip(g.chunks(cols)).zip(dx.chunks_mut(cols)) {
                        for (pi, ((chunk, gchunk), dchunk)) in
                            row.chunks(part).zip(grow.chunks(part)).zip(drow.chunks_mut(part)).enumerate()
                        {
                            let (mean, inv) = stats(chunk, layer, eps);
                            let n = chunk.len() as f32;
                            let xhat: Vec<f32> = chunk.iter().map(|v| (v - mean) * inv).collect();
                            let dxhat: Vec<f32> = gchunk
                                .iter()
                                .enumerate()
                                .map(|(i, gv)| gv * wv.as_ref().map_or(1.0, |w| w[(pi * part + i) % w.len()]))
                                .collect();
                            let mean_d = if layer { dxhat.iter().sum::<f32>() / n } else { 0.0 };
                            let mean_dx = dxhat.iter().zip(&xhat).map(|(a, b)| a * b).sum::<f32>() / n;
                            for i in 0..chunk.len() {
                                dchunk[i] = inv * (dxhat[i] - mean_d - xhat[i] * mean_dx);
                                let c = pi * part + i;
                                if !dw.is_empty() {
                                    let len = dw.len();
                                    dw[c % len] += gchunk[i] * xhat[i];
                                }
                                if !db.is_empty() {
                                    let len = db.len();
                                    db[c % len] += gchunk[i];
                                }
                            }
                        }
                    }
                    self.accumulate(*x, &dx);
                    if let Some(w) = w {
                        self.accumulate(*w, &dw);
                    }
                    if let Some(b) = b {
                        self.accumulate(*b, &db);
                    }
                }
                Back::L2 { x, part, eps } => {
                    let xv = self.value(*x);
                    let mut dx = vec![0.0f32; xv.len()];
                    for ((chunk, gchunk), dchunk) in xv.chunks(*part).zip(g.chunks(*part)).zip(dx.chunks_mut(*part)) {
                        let inv = 1.0 / (chunk.iter().map(|v| v * v).sum::<f32>() + eps).sqrt();
                        let dot: f32 = chunk.iter().zip(gchunk).map(|(a, b)| a * inv * b).sum();
                        for i in 0..chunk.len() {
                            dchunk[i] = inv * (gchunk[i] - chunk[i] * inv * dot);
                        }
                    }
                    self.accumulate(*x, &dx);
                }
                Back::Rope { x, head, offset, dims, style, cos, sin } => {
                    let mut dx = g.clone();
                    if *dims > 0 {
                        rotate(&mut dx, *head, *offset, *dims, *style, cos, sin, rows, true);
                    }
                    self.accumulate(*x, &dx);
                }
                Back::Attention { q, k, v, spec, sinks } => {
                    let spec = *spec;
                    let (heads, heads_kv, dim, vd) = (spec.heads, spec.heads_kv, spec.dim, spec.value_dim);
                    let group = heads / heads_kv.max(1);
                    let (qv, kv, vv) = (self.value(*q).to_vec(), self.value(*k).to_vec(), self.value(*v).to_vec());
                    let sinks = sinks.as_deref();
                    let parts: Vec<GroupGrads> = (0..heads_kv)
                        .into_par_iter()
                        .map(|gi| {
                            let mut dq = vec![0.0f32; rows * group * dim];
                            let mut dk = vec![0.0f32; rows * dim];
                            let mut dv = vec![0.0f32; rows * vd];
                            for local in 0..group {
                                let h = gi * group + local;
                                for t in 0..rows {
                                    let scores = head_scores(&qv, &kv, t, h, gi, &spec, sinks);
                                    let go = &g[(t * heads + h) * vd..(t * heads + h + 1) * vd];
                                    let dp: Vec<f32> = (scores.start..scores.start + scores.probs.len())
                                        .map(|s| {
                                            gemm::dot(go, &vv[(s * heads_kv + gi) * vd..(s * heads_kv + gi + 1) * vd])
                                        })
                                        .collect();
                                    let mean: f32 = scores.probs.iter().zip(&dp).map(|(a, b)| a * b).sum();
                                    let qo = (t * heads + h) * dim;
                                    let lo = (t * group + local) * dim;
                                    for (offset, p) in scores.probs.iter().enumerate() {
                                        let s = scores.start + offset;
                                        let mut ds = p * (dp[offset] - mean) * spec.scale;
                                        if spec.softcap > 0.0 {
                                            let c = scores.capped[offset] / spec.softcap;
                                            ds *= 1.0 - c * c;
                                        }
                                        let ko = (s * heads_kv + gi) * dim;
                                        gemm::axpy(&mut dq[lo..lo + dim], ds, &kv[ko..ko + dim]);
                                        gemm::axpy(&mut dk[s * dim..(s + 1) * dim], ds, &qv[qo..qo + dim]);
                                        gemm::axpy(&mut dv[s * vd..(s + 1) * vd], *p, go);
                                    }
                                }
                            }
                            (gi, dq, dk, dv)
                        })
                        .collect();
                    let mut dq = vec![0.0f32; qv.len()];
                    let mut dk = vec![0.0f32; kv.len()];
                    let mut dv = vec![0.0f32; vv.len()];
                    for (gi, lq, lk, lv) in parts {
                        for t in 0..rows {
                            for local in 0..group {
                                let h = gi * group + local;
                                dq[(t * heads + h) * dim..(t * heads + h + 1) * dim]
                                    .copy_from_slice(&lq[(t * group + local) * dim..(t * group + local + 1) * dim]);
                            }
                            dk[(t * heads_kv + gi) * dim..(t * heads_kv + gi + 1) * dim]
                                .copy_from_slice(&lk[t * dim..(t + 1) * dim]);
                            dv[(t * heads_kv + gi) * vd..(t * heads_kv + gi + 1) * vd]
                                .copy_from_slice(&lv[t * vd..(t + 1) * vd]);
                        }
                    }
                    self.accumulate(*q, &dq);
                    self.accumulate(*k, &dk);
                    self.accumulate(*v, &dv);
                }
                Back::Pick { x, groups, per, start } => {
                    let (xrows, xcols) = self.shape(*x);
                    let width = cols / groups;
                    let mut dx = vec![0.0f32; xrows * xcols];
                    for (t, row) in g.chunks(cols).enumerate() {
                        for gi in 0..*groups {
                            let at = t * xcols + gi * per + start;
                            for (d, v) in dx[at..at + width].iter_mut().zip(&row[gi * width..(gi + 1) * width]) {
                                *d += v;
                            }
                        }
                    }
                    self.accumulate(*x, &dx);
                }
                Back::Join { a, b, heads, broadcast } => {
                    let (acols, bcols) = (self.shape(*a).1, self.shape(*b).1);
                    let (wa, wb) = (acols / heads, if *broadcast { bcols } else { bcols / heads });
                    let mut da = vec![0.0f32; rows * acols];
                    let mut db = vec![0.0f32; rows * bcols];
                    for (t, row) in g.chunks(cols).enumerate() {
                        for h in 0..*heads {
                            let base = h * (wa + wb);
                            da[t * acols + h * wa..t * acols + (h + 1) * wa].copy_from_slice(&row[base..base + wa]);
                            let hb = if *broadcast { 0 } else { h };
                            for (d, v) in db[t * bcols + hb * wb..t * bcols + (hb + 1) * wb]
                                .iter_mut()
                                .zip(&row[base + wa..base + wa + wb])
                            {
                                *d += v;
                            }
                        }
                    }
                    self.accumulate(*a, &da);
                    self.accumulate(*b, &db);
                }
                Back::Moe { x, router, experts, routes } => {
                    let grads = {
                        let view = view(&self.nodes, experts);
                        experts.backward(&view, self.value(*x), self.value(*router), routes, &g, rows)?
                    };
                    self.accumulate(*x, &grads.x);
                    self.accumulate(*router, &grads.router_x);
                    for (v, d) in &grads.weights {
                        self.accumulate(*v, d);
                    }
                }
                Back::Stack(parts) => {
                    let mut at = 0;
                    for p in parts.clone() {
                        let n = self.value(p).len();
                        self.accumulate(p, &g[at..at + n]);
                        at += n;
                    }
                }
                Back::MeanRows(x) => {
                    let n = self.shape(*x).0;
                    let dx: Vec<f32> = (0..n).flat_map(|_| g.iter().map(|v| v / n.max(1) as f32)).collect();
                    self.accumulate(*x, &dx);
                }
                Back::Mse(pred, target) => {
                    let p = self.value(*pred);
                    let k = 2.0 * g[0] / p.len().max(1) as f32;
                    let dp: Vec<f32> = p.iter().zip(target).map(|(a, b)| k * (a - b)).collect();
                    self.accumulate(*pred, &dp);
                }
                Back::Softcap(x, cap) => {
                    let dx: Vec<f32> = g
                        .iter()
                        .zip(self.nodes[index].value.iter())
                        .map(|(g, y)| {
                            let c = y / cap;
                            g * (1.0 - c * c)
                        })
                        .collect();
                    self.accumulate(*x, &dx);
                }
                Back::Unary(x, kind) => {
                    let dx: Vec<f32> = g.iter().zip(self.value(*x)).map(|(g, v)| g * unary_grad(*kind, *v)).collect();
                    self.accumulate(*x, &dx);
                }
                Back::Glu { gate, up, act, situ } => {
                    let (gv, uv) = (self.value(*gate), self.value(*up));
                    let (dg, du): (Vec<f32>, Vec<f32>) = (0..gv.len())
                        .map(|i| {
                            let (a, b) = glu_grad(*act, *situ, gv[i], uv[i]);
                            (g[i] * a, g[i] * b)
                        })
                        .unzip();
                    self.accumulate(*gate, &dg);
                    self.accumulate(*up, &du);
                }
                Back::Conv { x, w, b, kernel, activate, pre } => {
                    let kernel = *kernel;
                    let dpre: Vec<f32> = if *activate {
                        g.iter().zip(pre).map(|(g, p)| g * unary_grad(Unary::Silu, *p)).collect()
                    } else {
                        g.clone()
                    };
                    let (xv, wv) = (self.value(*x), self.value(*w));
                    let mut dx = vec![0.0f32; rows * cols];
                    let mut dw = vec![0.0f32; cols * kernel];
                    let mut db = vec![0.0f32; cols];
                    for t in 0..rows {
                        for c in 0..cols {
                            let d = dpre[t * cols + c];
                            if d == 0.0 {
                                continue;
                            }
                            db[c] += d;
                            for j in 0..kernel {
                                if let Some(src) = (t + j).checked_sub(kernel - 1) {
                                    dx[src * cols + c] += wv[c * kernel + j] * d;
                                    dw[c * kernel + j] += xv[src * cols + c] * d;
                                }
                            }
                        }
                    }
                    self.accumulate(*x, &dx);
                    self.accumulate(*w, &dw);
                    if let Some(b) = b {
                        self.accumulate(*b, &db);
                    }
                }
                Back::Delta { q, k, v, decay, beta, spec } => {
                    let grads = DeltaIn {
                        q: self.value(*q),
                        k: self.value(*k),
                        v: self.value(*v),
                        decay: self.value(*decay),
                        beta: self.value(*beta),
                        rows,
                        spec: *spec,
                    }
                    .backward(&g);
                    self.accumulate(*q, &grads.q);
                    self.accumulate(*k, &grads.k);
                    self.accumulate(*v, &grads.v);
                    self.accumulate(*decay, &grads.decay);
                    self.accumulate(*beta, &grads.beta);
                }
                Back::Ssm { x, dt, b, c, spec } => {
                    let grads = SsmIn {
                        x: self.value(*x),
                        dt: self.value(*dt),
                        b: self.value(*b),
                        c: self.value(*c),
                        rows,
                        spec,
                    }
                    .backward(&g);
                    self.accumulate(*x, &grads.x);
                    self.accumulate(*dt, &grads.dt);
                    self.accumulate(*b, &grads.b);
                    self.accumulate(*c, &grads.c);
                }
                Back::Mix { inputs, score, eps } => {
                    let mut deltas: Vec<Vec<f32>> = inputs.iter().map(|_| vec![0.0f32; rows * cols]).collect();
                    for t in 0..rows {
                        let alphas = self.mix_weights(inputs, score, *eps, t, cols);
                        let go = &g[t * cols..(t + 1) * cols];
                        let da: Vec<f32> = inputs
                            .iter()
                            .map(|v| go.iter().zip(&self.value(*v)[t * cols..(t + 1) * cols]).map(|(a, b)| a * b).sum())
                            .collect();
                        let mean: f32 = alphas.iter().zip(&da).map(|(a, b)| a * b).sum();
                        for (i, input) in inputs.iter().enumerate() {
                            let row = &self.value(*input)[t * cols..(t + 1) * cols];
                            let dr = alphas[i] * (da[i] - mean);
                            let (_, inv) = stats(row, false, *eps);
                            let mean_s = row.iter().zip(score).map(|(x, s)| x * inv * s).sum::<f32>() / cols as f32;
                            for c in 0..cols {
                                deltas[i][t * cols + c] =
                                    alphas[i] * go[c] + dr * inv * (score[c] - row[c] * inv * mean_s);
                            }
                        }
                    }
                    for (input, delta) in inputs.iter().zip(&deltas) {
                        self.accumulate(*input, delta);
                    }
                }
                Back::CrossEntropy { logits, targets, probs, count } => {
                    let (lrows, lcols) = self.shape(*logits);
                    let mut dl = vec![0.0f32; lrows * lcols];
                    if *count > 0 {
                        let s = g[0] / *count as f32;
                        for t in 0..lrows {
                            if let Some(target) = targets.get(t).copied().flatten() {
                                for c in 0..lcols {
                                    dl[t * lcols + c] = probs[t * lcols + c] * s;
                                }
                                dl[t * lcols + target as usize] -= s;
                            }
                        }
                    }
                    self.accumulate(*logits, &dl);
                }
                Back::Distill { logits, targets, probs, soft_probs, teacher, temperature, alpha, count, taught } => {
                    let (lrows, lcols) = self.shape(*logits);
                    let mut dl = vec![0.0f32; lrows * lcols];
                    if *count > 0 && *alpha < 1.0 {
                        let s = g[0] * (1.0 - alpha) / *count as f32;
                        for t in 0..lrows {
                            if let Some(target) = targets.get(t).copied().flatten() {
                                for c in 0..lcols {
                                    dl[t * lcols + c] += probs[t * lcols + c] * s;
                                }
                                dl[t * lcols + target as usize] -= s;
                            }
                        }
                    }
                    if *taught > 0 && *alpha > 0.0 {
                        // d(t² KL)/dz = t (q - p) with q the student's softened distribution.
                        let s = g[0] * alpha * temperature / *taught as f32;
                        for (t, given) in teacher.iter().enumerate().filter(|(_, g)| !g.is_empty()) {
                            for c in 0..lcols {
                                dl[t * lcols + c] += soft_probs[t * lcols + c] * s;
                            }
                            for (id, p) in given {
                                dl[t * lcols + *id as usize] -= p * s;
                            }
                        }
                    }
                    self.accumulate(*logits, &dl);
                }
            }
            self.nodes[index].back = back;
        }
        Ok(())
    }
}
