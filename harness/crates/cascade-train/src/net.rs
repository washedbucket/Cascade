//! The networks training builds: linear layers with LoRA or Cascade's own adapter, norms, rotary attention, MLA and the
//! blocks of each architecture.

use super::grad::{Graph, Heads, Param, RopeStyle, Unary, V};
use super::moe::{Experts, Mat};
use super::scan::{DeltaSpec, SsmSpec};
use crate::engine::generic::{angles, frequencies};
use crate::engine::model::{LoadedModel, Tensor};
use crate::engine::recipe::{Act, Declared, Norm as NormKind, Recipe, Residual, RopeKind};
use anyhow::{Context, Result, bail, ensure};

pub enum W<'a> {
    Frozen(Tensor<'a>),
    Param(usize),
}

pub enum Scale {
    Frozen(Vec<f32>),
    Param(usize),
}

pub struct Norm {
    pub weight: Option<Scale>,
    pub bias: Option<Vec<f32>>,
}

impl Norm {
    pub fn param(id: usize) -> Self {
        Self { weight: Some(Scale::Param(id)), bias: None }
    }
}

/// A trainable adapter on a frozen projection: the low-rank path `scale * B(A x)` of LoRA, and for the Cascade
/// adapter also a per-output magnitude `m` that rescales what the frozen weight already computes, `(W x) * (1 + m)`.
pub struct Lora {
    pub a: usize,
    pub b: usize,
    pub scale: f32,
    pub magnitude: Option<usize>,
}

pub struct Linear<'a> {
    pub name: String,
    pub w: W<'a>,
    pub bias: Option<Vec<f32>>,
    pub lora: Option<Lora>,
}

impl Linear<'_> {
    pub fn param(name: String, id: usize) -> Self {
        Self { name, w: W::Param(id), bias: None, lora: None }
    }

    pub fn kind(&self) -> &str {
        let name = self.name.strip_suffix(".weight").unwrap_or(&self.name);
        match name.strip_prefix("blk.") {
            Some(rest) => rest.split_once('.').map_or(rest, |(_, kind)| kind),
            None => name,
        }
    }

    fn rows(&self) -> usize {
        match &self.w {
            W::Frozen(t) => t.rows(),
            W::Param(_) => 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Rope {
    pub dims: usize,
    pub base: f32,
    pub freq_scale: f32,
    pub factors: bool,
}

#[allow(clippy::large_enum_variant)]
pub enum Qkv<'a> {
    Split { q: Linear<'a>, k: Option<Linear<'a>>, v: Option<Linear<'a>> },
    Fused(Linear<'a>),
}

pub struct Attention<'a> {
    pub heads: usize,
    pub heads_kv: usize,
    pub head_k: usize,
    pub head_v: usize,
    pub rope: Rope,
    pub scale: f32,
    pub softcap: f32,
    pub window: Option<usize>,
    pub chunked: bool,
    pub qkv: Qkv<'a>,
    pub gated_query: bool,
    pub q_norm: Option<Norm>,
    pub k_norm: Option<Norm>,
    pub sinks: Option<Vec<f32>>,
    pub o: Linear<'a>,
    pub kv_source: usize,
}

#[allow(clippy::large_enum_variant)]
pub enum MlaQuery<'a> {
    Low { a: Linear<'a>, norm: Option<Vec<f32>>, b: Linear<'a> },
    Full(Linear<'a>),
}

#[allow(clippy::large_enum_variant)]
pub enum MlaKv<'a> {
    Split { k_b: Tensor<'a>, v_b: Tensor<'a> },
    Joint(Linear<'a>),
}

pub struct Mla<'a> {
    pub heads: usize,
    pub head_k: usize,
    pub head_v: usize,
    pub kv_rank: usize,
    pub rope: Rope,
    pub scale: f32,
    pub window: Option<usize>,
    pub chunked: bool,
    pub q: MlaQuery<'a>,
    pub kv_a: Linear<'a>,
    pub kv_norm: Vec<f32>,
    pub kv: MlaKv<'a>,
    pub gate: Option<Linear<'a>>,
    pub o: Linear<'a>,
}

#[allow(clippy::large_enum_variant)]
pub enum DeltaInput<'a> {
    Split { qkv: Linear<'a>, z: Linear<'a>, beta: Linear<'a>, alpha: Option<Linear<'a>> },
    Grouped { all: Linear<'a>, ba: Linear<'a> },
}

pub struct Delta<'a> {
    pub spec: DeltaSpec,
    pub kernel: usize,
    pub input: DeltaInput<'a>,
    pub conv: Vec<f32>,
    pub dt_bias: Vec<f32>,
    pub a: Vec<f32>,
    pub norm: Vec<f32>,
    pub out: Linear<'a>,
}

pub struct Kda<'a> {
    pub size: usize,
    pub heads: usize,
    pub kernel: usize,
    pub lower_bound: Option<f32>,
    pub q: Linear<'a>,
    pub k: Linear<'a>,
    pub v: Linear<'a>,
    pub convs: [Vec<f32>; 3],
    pub f_a: Linear<'a>,
    pub f_b: Linear<'a>,
    pub dt_bias: Vec<f32>,
    pub a: Vec<f32>,
    pub beta: Linear<'a>,
    pub gate: Vec<Linear<'a>>,
    pub norm: Vec<f32>,
    pub out: Linear<'a>,
}

pub struct Ssm<'a> {
    pub spec: SsmSpec,
    pub kernel: usize,
    pub input: Linear<'a>,
    pub conv: Vec<f32>,
    pub conv_bias: Option<Vec<f32>>,
    pub dt_bias: Vec<f32>,
    pub norm: Option<Vec<f32>>,
    pub out: Linear<'a>,
}

pub struct Conv<'a> {
    pub kernel: usize,
    pub input: Linear<'a>,
    pub weight: Scale,
    pub out: Linear<'a>,
}

#[allow(clippy::large_enum_variant)]
pub enum Mixer<'a> {
    Attention(Attention<'a>),
    Mla(Mla<'a>),
    Delta(Delta<'a>),
    Kda(Kda<'a>),
    Ssm(Ssm<'a>, Option<Attention<'a>>),
    Conv(Conv<'a>),
    None,
}

pub struct Moe<'a> {
    pub experts: Experts<'a>,
    pub shared: Option<Box<Ffn<'a>>>,
    pub switch: Option<Tensor<'a>>,
    pub routed_down: Option<Tensor<'a>>,
    pub routed_norm: Option<Vec<f32>>,
    pub routed_up: Option<Tensor<'a>>,
}

#[allow(clippy::large_enum_variant)]
pub enum Ffn<'a> {
    Dense {
        gate: Option<Linear<'a>>,
        up: Linear<'a>,
        down: Linear<'a>,
        fused: bool,
    },
    Moe(Moe<'a>),
    Split {
        dense: Box<Ffn<'a>>,
        moe: Moe<'a>,
        post_dense: Option<Norm>,
        pre_moe: Option<Norm>,
        post_moe: Option<Norm>,
        router_scale: Option<Vec<f32>>,
    },
    None,
}

pub struct Ple<'a> {
    pub gate: Linear<'a>,
    pub proj: Linear<'a>,
    pub post: Norm,
}

pub struct Block<'a> {
    pub attn_norm: Option<Norm>,
    pub mixer: Mixer<'a>,
    pub attn_post: Option<Norm>,
    pub ffn_norm: Option<Norm>,
    pub ffn: Ffn<'a>,
    pub ffn_post: Option<Norm>,
    pub ple: Option<Ple<'a>>,
    pub out_scale: f32,
    pub res: Option<(Vec<f32>, Vec<f32>)>,
}

/// A multi-token prediction head (DeepSeek V3 style): it reads the main model's final normed hidden state at one
/// position together with the next token's embedding and predicts the token after that. It shares the main model's
/// output norm and projection, and the engine drafts with it when it serves the model.
pub struct MtpHead<'a> {
    pub block: Block<'a>,
    pub enorm: usize,
    pub hnorm: usize,
    pub eh_proj: Linear<'a>,
    /// Share of the head's loss in the total.
    pub weight: f32,
}

pub struct PerLayer<'a> {
    pub table: Tensor<'a>,
    pub proj: Tensor<'a>,
    pub norm: Option<Vec<f32>>,
    pub width: usize,
}

pub struct Net<'a> {
    pub embedding: W<'a>,
    pub blocks: Vec<Block<'a>>,
    pub output_norm: Norm,
    pub output: W<'a>,
    pub output_bias: Option<Vec<f32>>,
    pub rope: Option<RopeStyle>,
    pub factors: Option<Vec<f32>>,
    pub declared: Option<Declared>,
    pub attn_factor: f32,
    pub act: Act,
    pub situ: (f32, f32),
    pub layer_norm: bool,
    pub head_layer_norm: bool,
    pub full_qk_norm: bool,
    pub eps: f32,
    pub embed_scale: f32,
    pub residual_scale: f32,
    pub logit_scale: f32,
    pub final_softcap: f32,
    pub parallel: bool,
    pub single_op: bool,
    pub res_block: usize,
    pub output_res: Option<Vec<f32>>,
    pub temp: Option<(f32, f32, f32)>,
    pub temp_nope_only: bool,
    pub qk_rms: bool,
    pub v_norm: bool,
    pub per_layer: Option<PerLayer<'a>>,
    pub mtp: Option<MtpHead<'a>>,
}

fn row(graph: &mut Graph<'_>, values: &[f32]) -> V {
    graph.constant(1, values.len(), values.to_vec())
}

pub fn linear<'a>(graph: &mut Graph<'a>, params: &[Param], x: V, layer: &Linear<'a>) -> Result<V> {
    if let (W::Frozen(t), Some(lora)) = (&layer.w, &layer.lora) {
        let a = graph.param(lora.a, &params[lora.a]);
        let b = graph.param(lora.b, &params[lora.b]);
        let m = lora.magnitude.map(|m| graph.param(m, &params[m]));
        let y = graph.adapter(x, t.clone(), a, b, m, lora.scale)?;
        return Ok(match &layer.bias {
            Some(bias) => {
                let b = row(graph, bias);
                graph.add_row(y, b)
            }
            None => y,
        });
    }
    let mut y = match &layer.w {
        W::Frozen(t) => graph.frozen(x, t.clone())?,
        W::Param(id) => {
            let w = graph.param(*id, &params[*id]);
            graph.matmul(x, w)
        }
    };
    if let Some(m) = layer.lora.as_ref().and_then(|l| l.magnitude) {
        let m = graph.param(m, &params[m]);
        let scaled = graph.mul_row(y, m);
        y = graph.add(y, scaled);
    }
    if let Some(bias) = &layer.bias {
        let b = row(graph, bias);
        y = graph.add_row(y, b);
    }
    if let Some(lora) = &layer.lora {
        let a = graph.param(lora.a, &params[lora.a]);
        let b = graph.param(lora.b, &params[lora.b]);
        let low = graph.matmul(x, a);
        let high = graph.matmul(low, b);
        let scaled = graph.scale(high, lora.scale);
        y = graph.add(y, scaled);
    }
    Ok(y)
}

fn attention_linears<'s, 'a>(a: &'s mut Attention<'a>, out: &mut Vec<&'s mut Linear<'a>>) {
    match &mut a.qkv {
        Qkv::Split { q, k, v } => {
            out.push(q);
            out.extend(k.iter_mut());
            out.extend(v.iter_mut());
        }
        Qkv::Fused(l) => out.push(l),
    }
    out.push(&mut a.o);
}

fn ffn_linears<'s, 'a>(f: &'s mut Ffn<'a>, out: &mut Vec<&'s mut Linear<'a>>) {
    match f {
        Ffn::Dense { gate, up, down, .. } => {
            out.extend(gate.iter_mut());
            out.push(up);
            out.push(down);
        }
        Ffn::Moe(m) => {
            if let Some(s) = &mut m.shared {
                ffn_linears(s, out);
            }
        }
        Ffn::Split { dense, moe, .. } => {
            ffn_linears(dense, out);
            if let Some(s) = &mut moe.shared {
                ffn_linears(s, out);
            }
        }
        Ffn::None => {}
    }
}

impl<'a> Net<'a> {
    pub fn new(embedding: W<'a>, blocks: Vec<Block<'a>>, output_norm: Norm, output: W<'a>, act: Act, eps: f32) -> Self {
        Self {
            embedding,
            blocks,
            output_norm,
            output,
            output_bias: None,
            rope: Some(RopeStyle::Halves),
            factors: None,
            declared: None,
            attn_factor: 1.0,
            act,
            situ: (1.0, 0.0),
            layer_norm: false,
            head_layer_norm: false,
            full_qk_norm: false,
            eps,
            embed_scale: 1.0,
            residual_scale: 1.0,
            logit_scale: 1.0,
            final_softcap: 0.0,
            parallel: false,
            single_op: false,
            res_block: 0,
            output_res: None,
            temp: None,
            temp_nope_only: false,
            qk_rms: false,
            v_norm: false,
            per_layer: None,
            mtp: None,
        }
    }

    fn vector(&self, graph: &mut Graph<'a>, params: &[Param], s: &Scale) -> V {
        match s {
            Scale::Param(id) => graph.param(*id, &params[*id]),
            Scale::Frozen(v) => row(graph, v),
        }
    }

    fn norm_with(
        &self,
        graph: &mut Graph<'a>,
        params: &[Param],
        x: V,
        n: Option<&Norm>,
        part: usize,
        layer: bool,
    ) -> V {
        let w = n.and_then(|n| n.weight.as_ref()).map(|s| self.vector(graph, params, s));
        let b = n.and_then(|n| n.bias.as_ref()).map(|b| row(graph, b));
        graph.norm(x, w, b, part, layer, self.eps)
    }

    fn block_norm(&self, graph: &mut Graph<'a>, params: &[Param], x: V, n: &Norm) -> V {
        self.norm_with(graph, params, x, Some(n), 0, self.layer_norm)
    }

    fn maybe(&self, graph: &mut Graph<'a>, params: &[Param], x: V, n: Option<&Norm>) -> V {
        match n {
            Some(n) => self.block_norm(graph, params, x, n),
            None => x,
        }
    }

    fn rms(&self, graph: &mut Graph<'a>, x: V, weight: Option<&[f32]>, part: usize) -> V {
        let w = weight.map(|w| row(graph, w));
        graph.norm(x, w, None, part, false, self.eps)
    }

    fn head_norm(&self, graph: &mut Graph<'a>, params: &[Param], x: V, n: Option<&Norm>, head: usize) -> V {
        match n {
            Some(n) => self.norm_with(
                graph,
                params,
                x,
                Some(n),
                if self.full_qk_norm { 0 } else { head },
                self.head_layer_norm,
            ),
            None => x,
        }
    }

    fn rope(&self, graph: &mut Graph<'a>, x: V, head: usize, offset: usize, r: &Rope) -> V {
        let Some(style) = self.rope else { return x };
        if r.dims == 0 {
            return x;
        }
        let rows = graph.shape(x).0;
        let freqs = frequencies(r.dims, r.base, if r.factors { self.factors.as_deref() } else { None });
        let mut cos = Vec::with_capacity(rows * r.dims / 2);
        let mut sin = Vec::with_capacity(rows * r.dims / 2);
        for t in 0..rows {
            let (c, s) = angles(&freqs, r.dims, t, r.freq_scale, r.base, self.attn_factor, self.declared);
            cos.extend(c);
            sin.extend(s);
        }
        graph.rope(x, head, offset, r.dims, style, cos, sin)
    }

    fn temperature(&self, graph: &mut Graph<'a>, x: V) -> V {
        let Some((scale, floor, offset)) = self.temp else { return x };
        let rows = graph.shape(x).0;
        let column = (0..rows).map(|t| (((t as f32 + offset) / floor).floor() + 1.0).ln() * scale + 1.0).collect();
        let c = graph.constant(rows, 1, column);
        graph.mul_col(x, c)
    }

    fn attention(
        &self,
        graph: &mut Graph<'a>,
        params: &[Param],
        a: &Attention<'a>,
        h: V,
        il: usize,
        kv: &mut [Option<(V, V)>],
    ) -> Result<V> {
        let (qw, kw, vw) = (a.heads * a.head_k, a.heads_kv * a.head_k, a.heads_kv * a.head_v);
        let own = a.kv_source == il;
        let (q, k, v, gate) = match &a.qkv {
            Qkv::Fused(l) => {
                let all = linear(graph, params, h, l)?;
                (graph.slice(all, 0, qw), Some(graph.slice(all, qw, kw)), Some(graph.slice(all, qw + kw, vw)), None)
            }
            Qkv::Split { q, k, v } => {
                let full = linear(graph, params, h, q)?;
                let (q, gate) = if a.gated_query {
                    (
                        graph.pick(full, a.heads, 2 * a.head_k, 0, a.head_k),
                        Some(graph.pick(full, a.heads, 2 * a.head_k, a.head_k, a.head_k)),
                    )
                } else {
                    (full, None)
                };
                if own {
                    let key = linear(graph, params, h, k.as_ref().context("missing key projection")?)?;
                    let value = match v {
                        Some(v) => linear(graph, params, h, v)?,
                        None => key,
                    };
                    (q, Some(key), Some(value), gate)
                } else {
                    (q, None, None, gate)
                }
            }
        };
        let rms_heads = self.qk_rms && a.rope.dims > 0;
        let q = self.head_norm(graph, params, q, a.q_norm.as_ref(), a.head_k);
        let mut q = self.rope(graph, q, a.head_k, 0, &a.rope);
        if rms_heads {
            q = graph.norm(q, None, None, a.head_k, false, self.eps);
        }
        if !self.temp_nope_only || a.rope.dims == 0 {
            q = self.temperature(graph, q);
        }
        if own {
            let k = self.head_norm(graph, params, k.context("layer has no keys")?, a.k_norm.as_ref(), a.head_k);
            let mut v = v.context("layer has no values")?;
            if self.v_norm {
                v = graph.norm(v, None, None, a.head_v, false, self.eps);
            }
            let mut k = self.rope(graph, k, a.head_k, 0, &a.rope);
            if rms_heads {
                k = graph.norm(k, None, None, a.head_k, false, self.eps);
            }
            ensure!(
                graph.shape(k).1 == kw && graph.shape(v).1 == vw,
                "layer {il} key/value projections have unexpected sizes"
            );
            kv[il] = Some((k, v));
        }
        let (k, v) = kv
            .get(a.kv_source)
            .copied()
            .flatten()
            .with_context(|| format!("layer {il} shares keys with layer {} which has none", a.kv_source))?;
        let spec = Heads {
            heads: a.heads,
            heads_kv: a.heads_kv,
            dim: a.head_k,
            value_dim: a.head_v,
            scale: a.scale,
            softcap: a.softcap,
            window: a.window,
            chunked: a.chunked,
            causal: true,
        };
        let mut mixed = graph.attention(q, k, v, spec, a.sinks.clone());
        if let Some(gate) = gate {
            let s = graph.sigmoid(gate);
            mixed = graph.mul(mixed, s);
        }
        linear(graph, params, mixed, &a.o)
    }

    fn mla(&self, graph: &mut Graph<'a>, params: &[Param], m: &Mla<'a>, h: V) -> Result<V> {
        let nope = m.head_k - m.rope.dims;
        let q = match &m.q {
            MlaQuery::Low { a, norm, b } => {
                let c = linear(graph, params, h, a)?;
                let c = self.rms(graph, c, norm.as_deref(), 0);
                linear(graph, params, c, b)?
            }
            MlaQuery::Full(l) => linear(graph, params, h, l)?,
        };
        let kvpe = linear(graph, params, h, &m.kv_a)?;
        let latent = graph.slice(kvpe, 0, m.kv_rank);
        let latent = self.rms(graph, latent, Some(&m.kv_norm), 0);
        let k_pe = graph.slice(kvpe, m.kv_rank, m.rope.dims);
        let k_pe = self.rope(graph, k_pe, m.rope.dims, 0, &m.rope);
        let q = self.rope(graph, q, m.head_k, nope, &m.rope);
        let q = self.temperature(graph, q);
        let (k_nope, v) = match &m.kv {
            MlaKv::Split { k_b, v_b } => {
                (graph.frozen_t(latent, k_b.clone(), m.heads)?, graph.frozen(latent, v_b.clone())?)
            }
            MlaKv::Joint(l) => {
                let kv = linear(graph, params, latent, l)?;
                let per = nope + m.head_v;
                (graph.pick(kv, m.heads, per, 0, nope), graph.pick(kv, m.heads, per, nope, m.head_v))
            }
        };
        let k = graph.join(k_nope, k_pe, m.heads, true);
        let spec = Heads {
            heads: m.heads,
            heads_kv: m.heads,
            dim: m.head_k,
            value_dim: m.head_v,
            scale: m.scale,
            softcap: 0.0,
            window: m.window,
            chunked: m.chunked,
            causal: true,
        };
        let mut mixed = graph.attention(q, k, v, spec, None);
        if let Some(gate) = &m.gate {
            let s = linear(graph, params, h, gate)?;
            let s = graph.sigmoid(s);
            mixed = graph.mul(mixed, s);
        }
        linear(graph, params, mixed, &m.o)
    }

    fn delta(&self, graph: &mut Graph<'a>, params: &[Param], d: &Delta<'a>, h: V) -> Result<V> {
        let spec = d.spec;
        let size = spec.size;
        let ratio = spec.heads / spec.heads_k.max(1);
        let key_dim = size * spec.heads_k;
        let value_dim = size * spec.heads;
        let split = |graph: &mut Graph<'a>, both: V| {
            (
                graph.pick(both, spec.heads_k, 2 * ratio, 0, ratio),
                graph.pick(both, spec.heads_k, 2 * ratio, ratio, ratio),
            )
        };
        let (mixed, z, beta, alpha) = match &d.input {
            DeltaInput::Split { qkv, z, beta, alpha } => {
                let mixed = linear(graph, params, h, qkv)?;
                let z = linear(graph, params, h, z)?;
                let b = linear(graph, params, h, beta)?;
                let (beta, alpha) = match alpha {
                    Some(a) => (b, linear(graph, params, h, a)?),
                    None => split(graph, b),
                };
                (mixed, z, beta, alpha)
            }
            DeltaInput::Grouped { all, ba } => {
                let all = linear(graph, params, h, all)?;
                let per = 2 * size + 2 * size * ratio;
                let q = graph.pick(all, spec.heads_k, per, 0, size);
                let k = graph.pick(all, spec.heads_k, per, size, size);
                let v = graph.pick(all, spec.heads_k, per, 2 * size, size * ratio);
                let z = graph.pick(all, spec.heads_k, per, 2 * size + size * ratio, size * ratio);
                let qk = graph.concat(q, k);
                let mixed = graph.concat(qk, v);
                let both = linear(graph, params, h, ba)?;
                let (beta, alpha) = split(graph, both);
                (mixed, z, beta, alpha)
            }
        };
        ensure!(graph.shape(mixed).1 == 2 * key_dim + value_dim, "delta projection has an unexpected size");
        let w = row(graph, &d.conv);
        let conv = graph.conv(mixed, w, None, d.kernel, true);
        let q = graph.slice(conv, 0, key_dim);
        let k = graph.slice(conv, key_dim, key_dim);
        let v = graph.slice(conv, 2 * key_dim, value_dim);
        let q = graph.l2_norm(q, size, self.eps);
        let k = graph.l2_norm(k, size, self.eps);
        let bias = row(graph, &d.dt_bias);
        let alpha = graph.add_row(alpha, bias);
        let alpha = graph.unary(alpha, Unary::Softplus);
        let a = row(graph, &d.a);
        let decay = graph.mul_row(alpha, a);
        let beta = graph.sigmoid(beta);
        let o = graph.delta(q, k, v, decay, beta, spec);
        let o = self.rms(graph, o, Some(&d.norm), size);
        let out = graph.glu(z, o, Act::Silu, self.situ);
        linear(graph, params, out, &d.out)
    }

    fn kda(&self, graph: &mut Graph<'a>, params: &[Param], k: &Kda<'a>, h: V) -> Result<V> {
        let size = k.size;
        let mut qkv = Vec::with_capacity(3);
        for (proj, conv) in [&k.q, &k.k, &k.v].into_iter().zip(&k.convs) {
            let x = linear(graph, params, h, proj)?;
            let w = row(graph, conv);
            qkv.push(graph.conv(x, w, None, k.kernel, true));
        }
        let q = graph.l2_norm(qkv[0], size, self.eps);
        let key = graph.l2_norm(qkv[1], size, self.eps);
        let f = linear(graph, params, h, &k.f_a)?;
        let f = linear(graph, params, f, &k.f_b)?;
        let bias = row(graph, &k.dt_bias);
        let f = graph.add_row(f, bias);
        let a: Vec<f32> = (0..size * k.heads).map(|i| k.a[i / size]).collect();
        let a = row(graph, &a);
        let decay = match k.lower_bound {
            Some(bound) => {
                let x = graph.mul_row(f, a);
                let x = graph.scale(x, -1.0);
                let x = graph.sigmoid(x);
                graph.scale(x, bound)
            }
            None => {
                let x = graph.unary(f, Unary::Softplus);
                graph.mul_row(x, a)
            }
        };
        let beta = linear(graph, params, h, &k.beta)?;
        let beta = graph.sigmoid(beta);
        let mut gate = h;
        for l in &k.gate {
            gate = linear(graph, params, gate, l)?;
        }
        let o = graph.delta(
            q,
            key,
            qkv[2],
            decay,
            beta,
            DeltaSpec { heads: k.heads, heads_k: k.heads, size, per_dim: true },
        );
        let o = self.rms(graph, o, Some(&k.norm), size);
        let gate = graph.sigmoid(gate);
        let out = graph.mul(o, gate);
        linear(graph, params, out, &k.out)
    }

    fn ssm(&self, graph: &mut Graph<'a>, params: &[Param], s: &Ssm<'a>, h: V) -> Result<V> {
        let spec = &s.spec;
        let inner = spec.heads * spec.head_dim;
        let span = spec.groups * spec.size;
        let conv_dim = inner + 2 * span;
        let all = linear(graph, params, h, &s.input)?;
        ensure!(graph.shape(all).1 >= inner + conv_dim + spec.heads, "mamba projection has an unexpected size");
        let z = graph.slice(all, 0, inner);
        let xbc = graph.slice(all, inner, conv_dim);
        let dt = graph.slice(all, inner + conv_dim, spec.heads);
        let w = row(graph, &s.conv);
        let bias = s.conv_bias.as_ref().map(|b| row(graph, b));
        let conv = graph.conv(xbc, w, bias, s.kernel, true);
        let x = graph.slice(conv, 0, inner);
        let b = graph.slice(conv, inner, span);
        let c = graph.slice(conv, inner + span, span);
        let bias = row(graph, &s.dt_bias);
        let dt = graph.add_row(dt, bias);
        let dt = graph.unary(dt, Unary::Softplus);
        let y = graph.ssm(x, dt, b, c, spec.clone());
        let mut y = graph.glu(z, y, Act::Silu, self.situ);
        if let Some(norm) = &s.norm {
            y = self.rms(graph, y, Some(norm), inner / spec.groups.max(1));
        }
        linear(graph, params, y, &s.out)
    }

    fn short(&self, graph: &mut Graph<'a>, params: &[Param], c: &Conv<'a>, h: V) -> Result<V> {
        let bcx = linear(graph, params, h, &c.input)?;
        let n = graph.shape(bcx).1 / 3;
        let b = graph.slice(bcx, 0, n);
        let gate = graph.slice(bcx, n, n);
        let x = graph.slice(bcx, 2 * n, n);
        let bx = graph.mul(b, x);
        let w = self.vector(graph, params, &c.weight);
        let conv = graph.conv(bx, w, None, c.kernel, false);
        let y = graph.mul(gate, conv);
        linear(graph, params, y, &c.out)
    }

    fn mixer(
        &self,
        graph: &mut Graph<'a>,
        params: &[Param],
        b: &Block<'a>,
        x: V,
        il: usize,
        kv: &mut [Option<(V, V)>],
    ) -> Result<V> {
        let h = self.maybe(graph, params, x, b.attn_norm.as_ref());
        match &b.mixer {
            Mixer::Attention(a) => self.attention(graph, params, a, h, il, kv),
            Mixer::Mla(m) => self.mla(graph, params, m, h),
            Mixer::Delta(d) => self.delta(graph, params, d, h),
            Mixer::Kda(k) => self.kda(graph, params, k, h),
            Mixer::Conv(c) => self.short(graph, params, c, h),
            Mixer::Ssm(s, attention) => {
                let m = self.ssm(graph, params, s, h)?;
                match attention {
                    Some(a) => {
                        let o = self.attention(graph, params, a, h, il, kv)?;
                        Ok(graph.add(o, m))
                    }
                    None => Ok(m),
                }
            }
            Mixer::None => bail!("layer {il} has no attention or recurrent mixer"),
        }
    }

    fn ffn(&self, graph: &mut Graph<'a>, params: &[Param], f: &Ffn<'a>, x: V, rx: V) -> Result<V> {
        match f {
            Ffn::Dense { gate, up, down, fused } => {
                let hidden = if *fused {
                    let u = linear(graph, params, x, up)?;
                    let half = graph.shape(u).1 / 2;
                    let a = graph.slice(u, 0, half);
                    let b = graph.slice(u, half, half);
                    graph.glu(a, b, Act::Silu, self.situ)
                } else if let Some(gate) = gate {
                    let a = linear(graph, params, x, gate)?;
                    let b = linear(graph, params, x, up)?;
                    graph.glu(a, b, self.act, self.situ)
                } else {
                    let u = linear(graph, params, x, up)?;
                    graph.unary(u, Unary::from(self.act))
                };
                linear(graph, params, hidden, down)
            }
            Ffn::Moe(m) => self.moe(graph, params, m, x, rx),
            Ffn::Split { .. } => bail!("a split mixture runs through its block"),
            Ffn::None => bail!("this layer has no feed-forward weights"),
        }
    }

    fn moe(&self, graph: &mut Graph<'a>, params: &[Param], m: &Moe<'a>, x: V, rx: V) -> Result<V> {
        let input = match &m.routed_down {
            Some(t) => graph.frozen(x, t.clone())?,
            None => x,
        };
        let e = &m.experts;
        let trainable = [Some(&e.router), e.gate.as_ref(), e.up.as_ref(), e.gate_up.as_ref(), Some(&e.down)]
            .into_iter()
            .flatten()
            .any(|m| matches!(m, Mat::Param(_)));
        let mut out = if trainable {
            let mut resolve = |m: &Mat<'a>| match m {
                Mat::Param(id) => Mat::Node(graph.param(*id, &params[*id])),
                other => other.clone(),
            };
            let mut experts = e.clone();
            experts.router = resolve(&e.router);
            experts.gate = e.gate.as_ref().map(&mut resolve);
            experts.up = e.up.as_ref().map(&mut resolve);
            experts.gate_up = e.gate_up.as_ref().map(&mut resolve);
            experts.down = resolve(&e.down);
            graph.moe(input, rx, &experts)?
        } else {
            graph.moe(input, rx, e)?
        };
        if let Some(w) = &m.routed_norm {
            out = self.rms(graph, out, Some(w), 0);
        }
        if let Some(t) = &m.routed_up {
            out = graph.frozen(out, t.clone())?;
        }
        if let Some(shared) = &m.shared {
            let mut s = self.ffn(graph, params, shared, rx, rx)?;
            if let Some(switch) = &m.switch {
                let logit = graph.frozen(rx, switch.clone())?;
                let logit = graph.slice(logit, 0, 1);
                let gate = graph.sigmoid(logit);
                s = graph.mul_col(s, gate);
            }
            out = graph.add(out, s);
        }
        Ok(out)
    }

    fn split(&self, graph: &mut Graph<'a>, params: &[Param], b: &Block<'a>, x: V) -> Result<V> {
        let Ffn::Split { dense, moe, post_dense, pre_moe, post_moe, router_scale } = &b.ffn else {
            bail!("not a split mixture")
        };
        let mlp_in = self.norm_with(graph, params, x, b.ffn_norm.as_ref(), 0, false);
        let mlp = self.ffn(graph, params, dense, mlp_in, mlp_in)?;
        let mlp = self.norm_with(graph, params, mlp, post_dense.as_ref(), 0, false);
        let moe_in = self.norm_with(graph, params, x, pre_moe.as_ref(), 0, false);
        let router_in = graph.norm(x, None, None, 0, false, self.eps);
        let width = graph.shape(x).1;
        let inv = 1.0 / (width as f32).sqrt();
        let scale: Vec<f32> =
            (0..width).map(|i| inv * router_scale.as_ref().and_then(|s| s.get(i)).copied().unwrap_or(1.0)).collect();
        let scale = row(graph, &scale);
        let router_in = graph.mul_row(router_in, scale);
        let routed = self.moe(graph, params, moe, moe_in, router_in)?;
        let routed = self.norm_with(graph, params, routed, post_moe.as_ref(), 0, false);
        Ok(graph.add(mlp, routed))
    }

    fn mix(&self, graph: &mut Graph<'a>, bank: &[V], x: V, score: &[f32]) -> V {
        if bank.is_empty() {
            return x;
        }
        let mut inputs = bank.to_vec();
        inputs.push(x);
        graph.mix(inputs, score.to_vec(), self.eps)
    }

    fn per_layer_inputs(&self, graph: &mut Graph<'a>, x: V, ids: &[u32]) -> Result<Option<V>> {
        let Some(pl) = &self.per_layer else { return Ok(None) };
        let width = pl.table.row_length();
        let mut tokens = vec![0.0f32; ids.len() * width];
        for (t, id) in ids.iter().enumerate() {
            crate::engine::quant::dequantize(
                pl.table.kind,
                pl.table.row(*id as usize)?,
                &mut tokens[t * width..(t + 1) * width],
            )?;
        }
        let scale = (pl.width as f32).sqrt();
        tokens.iter_mut().for_each(|v| *v *= scale);
        let projected = graph.frozen(x, pl.proj.clone())?;
        ensure!(graph.shape(projected).1 == width, "per-layer projection and token table widths differ");
        let inv = 1.0 / (graph.shape(x).1 as f32).sqrt();
        let projected = graph.scale(projected, inv);
        let projected = self.rms(graph, projected, pl.norm.as_deref(), pl.width);
        let tokens = graph.constant(ids.len(), width, tokens);
        let sum = graph.add(projected, tokens);
        Ok(Some(graph.scale(sum, std::f32::consts::FRAC_1_SQRT_2)))
    }

    pub fn forward(&self, graph: &mut Graph<'a>, params: &[Param], ids: &[u32]) -> Result<V> {
        self.forward_at(graph, params, ids, None)
    }

    /// Logits only at the given positions. The output projection is the widest matrix in the model, so
    /// skipping positions that carry no target (a masked prompt, padding) saves most of its cost both ways.
    pub fn forward_at(
        &self,
        graph: &mut Graph<'a>,
        params: &[Param],
        ids: &[u32],
        positions: Option<&[u32]>,
    ) -> Result<V> {
        let x = self.trunk(graph, params, ids)?;
        let mut h = self.block_norm(graph, params, x, &self.output_norm);
        if let Some(positions) = positions.filter(|p| p.len() < ids.len()) {
            h = graph.gather(h, positions);
        }
        self.head(graph, params, h)
    }

    /// The main logits and, when the model has a multi-token prediction head, its logits: row `t` of the head guesses
    /// the token at `t + 2`, so it has one row fewer than the input.
    pub fn forward_mtp(&self, graph: &mut Graph<'a>, params: &[Param], ids: &[u32]) -> Result<(V, Option<V>)> {
        let x = self.trunk(graph, params, ids)?;
        let h = self.block_norm(graph, params, x, &self.output_norm);
        let logits = self.head(graph, params, h)?;
        let Some(mtp) = self.mtp.as_ref().filter(|_| ids.len() > 1) else { return Ok((logits, None)) };
        let n = ids.len() - 1;
        let earlier: Vec<u32> = (0..n as u32).collect();
        let hidden = graph.gather(h, &earlier);
        let embedded = self.embed(graph, params, &ids[1..])?;
        let enorm = graph.param(mtp.enorm, &params[mtp.enorm]);
        let hnorm = graph.param(mtp.hnorm, &params[mtp.hnorm]);
        let embedded = graph.rms_norm(embedded, enorm, self.eps);
        let hidden = graph.rms_norm(hidden, hnorm, self.eps);
        let both = graph.concat(embedded, hidden);
        let x = linear(graph, params, both, &mtp.eh_proj)?;
        let mut kv: Vec<Option<(V, V)>> = vec![None; self.blocks.len() + 1];
        let x = self.block_forward(graph, params, &mtp.block, x, self.blocks.len(), &mut kv, None)?;
        let h = self.block_norm(graph, params, x, &self.output_norm);
        Ok((logits, Some(self.head(graph, params, h)?)))
    }

    fn embed(&self, graph: &mut Graph<'a>, params: &[Param], ids: &[u32]) -> Result<V> {
        let mut x = match &self.embedding {
            W::Frozen(table) => {
                let width = table.row_length();
                let mut rows = vec![0.0f32; ids.len() * width];
                for (t, id) in ids.iter().enumerate() {
                    ensure!((*id as usize) < table.rows(), "token id {id} is outside the vocabulary");
                    crate::engine::quant::dequantize(
                        table.kind,
                        table.row(*id as usize)?,
                        &mut rows[t * width..(t + 1) * width],
                    )?;
                }
                graph.constant(ids.len(), width, rows)
            }
            W::Param(id) => {
                let table = graph.param(*id, &params[*id]);
                graph.gather(table, ids)
            }
        };
        if self.embed_scale != 1.0 {
            x = graph.scale(x, self.embed_scale);
        }
        Ok(x)
    }

    /// The residual stream after the last block, before the output norm.
    fn trunk(&self, graph: &mut Graph<'a>, params: &[Param], ids: &[u32]) -> Result<V> {
        let mut x = self.embed(graph, params, ids)?;
        let ple = self.per_layer_inputs(graph, x, ids)?;
        let mut kv: Vec<Option<(V, V)>> = vec![None; self.blocks.len()];
        if self.single_op {
            for (il, b) in self.blocks.iter().enumerate() {
                let a = if matches!(b.mixer, Mixer::None) {
                    let h = self.maybe(graph, params, x, b.attn_norm.as_ref());
                    self.ffn(graph, params, &b.ffn, h, h)?
                } else {
                    self.mixer(graph, params, b, x, il, &mut kv)?
                };
                x = graph.add(x, a);
            }
        } else if self.res_block > 0 {
            let mut bank: Vec<V> = Vec::new();
            for (il, b) in self.blocks.iter().enumerate() {
                let input = match &b.res {
                    Some((score, _)) => self.mix(graph, &bank, x, score),
                    None => x,
                };
                let banked = il % self.res_block == 0;
                if banked {
                    bank.push(x);
                }
                let a = self.mixer(graph, params, b, input, il, &mut kv)?;
                x = if banked { a } else { graph.add(x, a) };
                let input = match &b.res {
                    Some((_, score)) => self.mix(graph, &bank, x, score),
                    None => x,
                };
                let h = self.maybe(graph, params, input, b.ffn_norm.as_ref());
                let f = self.ffn(graph, params, &b.ffn, h, h)?;
                x = graph.add(x, f);
            }
            if let Some(score) = &self.output_res {
                x = self.mix(graph, &bank, x, score);
            }
        } else {
            for (il, b) in self.blocks.iter().enumerate() {
                x = self.block_forward(graph, params, b, x, il, &mut kv, ple)?;
            }
        }
        Ok(x)
    }

    /// One block of the plain (not single-op, not banked) layout: mixer, feed-forward and their residuals.
    #[allow(clippy::too_many_arguments)]
    fn block_forward(
        &self,
        graph: &mut Graph<'a>,
        params: &[Param],
        b: &Block<'a>,
        mut x: V,
        il: usize,
        kv: &mut [Option<(V, V)>],
        ple: Option<V>,
    ) -> Result<V> {
        let mut a = self.mixer(graph, params, b, x, il, kv)?;
        if let Some(n) = &b.attn_post {
            a = self.block_norm(graph, params, a, n);
        }
        if self.residual_scale != 1.0 {
            a = graph.scale(a, self.residual_scale);
        }
        if self.parallel {
            let h = self.maybe(graph, params, x, b.attn_norm.as_ref());
            let f = self.ffn(graph, params, &b.ffn, h, h)?;
            let both = graph.add(a, f);
            x = graph.add(x, both);
        } else {
            x = graph.add(x, a);
            let mut f = if matches!(b.ffn, Ffn::Split { .. }) {
                self.split(graph, params, b, x)?
            } else {
                let h = self.maybe(graph, params, x, b.ffn_norm.as_ref());
                self.ffn(graph, params, &b.ffn, h, h)?
            };
            if let Some(n) = &b.ffn_post {
                f = self.block_norm(graph, params, f, n);
            }
            if self.residual_scale != 1.0 {
                f = graph.scale(f, self.residual_scale);
            }
            x = graph.add(x, f);
        }
        if let (Some(pl), Some(inputs), Some(per)) = (&b.ple, ple, &self.per_layer) {
            let gate = linear(graph, params, x, &pl.gate)?;
            let gate = graph.unary(gate, Unary::Gelu);
            let slot = graph.slice(inputs, il * per.width, per.width);
            let gate = graph.mul(gate, slot);
            let projected = linear(graph, params, gate, &pl.proj)?;
            let projected = self.norm_with(graph, params, projected, Some(&pl.post), 0, false);
            x = graph.add(x, projected);
        }
        if b.out_scale != 1.0 {
            x = graph.scale(x, b.out_scale);
        }
        Ok(x)
    }

    fn head(&self, graph: &mut Graph<'a>, params: &[Param], h: V) -> Result<V> {
        let mut logits = match &self.output {
            W::Frozen(t) => graph.frozen(h, t.clone())?,
            W::Param(id) => {
                let w = graph.param(*id, &params[*id]);
                graph.matmul(h, w)
            }
        };
        if let Some(bias) = &self.output_bias {
            let b = row(graph, bias);
            logits = graph.add_row(logits, b);
        }
        if self.logit_scale != 1.0 {
            logits = graph.scale(logits, self.logit_scale);
        }
        if self.final_softcap > 0.0 {
            logits = graph.softcap(logits, self.final_softcap);
        }
        Ok(logits)
    }

    pub fn linears_mut(&mut self) -> Vec<&mut Linear<'a>> {
        let mut out = Vec::new();
        for b in &mut self.blocks {
            match &mut b.mixer {
                Mixer::Attention(a) => attention_linears(a, &mut out),
                Mixer::Mla(m) => {
                    match &mut m.q {
                        MlaQuery::Low { a, b, .. } => {
                            out.push(a);
                            out.push(b);
                        }
                        MlaQuery::Full(l) => out.push(l),
                    }
                    out.push(&mut m.kv_a);
                    if let MlaKv::Joint(l) = &mut m.kv {
                        out.push(l);
                    }
                    out.extend(m.gate.iter_mut());
                    out.push(&mut m.o);
                }
                Mixer::Delta(d) => {
                    match &mut d.input {
                        DeltaInput::Split { qkv, z, beta, alpha } => {
                            out.push(qkv);
                            out.push(z);
                            out.push(beta);
                            out.extend(alpha.iter_mut());
                        }
                        DeltaInput::Grouped { all, ba } => {
                            out.push(all);
                            out.push(ba);
                        }
                    }
                    out.push(&mut d.out);
                }
                Mixer::Kda(k) => {
                    out.extend([&mut k.q, &mut k.k, &mut k.v, &mut k.f_a, &mut k.f_b, &mut k.beta]);
                    out.extend(k.gate.iter_mut());
                    out.push(&mut k.out);
                }
                Mixer::Ssm(s, a) => {
                    out.push(&mut s.input);
                    out.push(&mut s.out);
                    if let Some(a) = a {
                        attention_linears(a, &mut out);
                    }
                }
                Mixer::Conv(c) => {
                    out.push(&mut c.input);
                    out.push(&mut c.out);
                }
                Mixer::None => {}
            }
            ffn_linears(&mut b.ffn, &mut out);
            if let Some(p) = &mut b.ple {
                out.push(&mut p.gate);
                out.push(&mut p.proj);
            }
        }
        out
    }
}

struct Loader<'m> {
    model: &'m LoadedModel,
}

impl<'m> Loader<'m> {
    fn tensor(&self, name: &str) -> Option<Tensor<'m>> {
        self.model.weights.optional(name)
    }

    fn vector(&self, name: &str) -> Result<Option<Vec<f32>>> {
        match self.tensor(name) {
            Some(t) => Ok(Some(t.to_vec().with_context(|| format!("tensor {name}"))?)),
            None => Ok(None),
        }
    }

    fn need_vector(&self, name: &str) -> Result<Vec<f32>> {
        self.vector(name)?.with_context(|| format!("missing tensor {name}"))
    }

    fn linear(&self, base: &str) -> Result<Option<Linear<'m>>> {
        let Some(w) = self.tensor(&format!("{base}.weight")) else { return Ok(None) };
        Ok(Some(Linear {
            name: format!("{base}.weight"),
            w: W::Frozen(w),
            bias: self.vector(&format!("{base}.bias"))?,
            lora: None,
        }))
    }

    fn need(&self, base: &str) -> Result<Linear<'m>> {
        self.linear(base)?.with_context(|| format!("missing tensor {base}.weight"))
    }

    fn norm(&self, base: &str) -> Result<Option<Norm>> {
        let Some(w) = self.vector(&format!("{base}.weight"))? else { return Ok(None) };
        Ok(Some(Norm { weight: Some(Scale::Frozen(w)), bias: self.vector(&format!("{base}.bias"))? }))
    }

    fn head_norm(&self, base: &str) -> Result<Option<Norm>> {
        Ok(self.vector(&format!("{base}.weight"))?.map(|w| Norm { weight: Some(Scale::Frozen(w)), bias: None }))
    }

    fn dense(&self, p: &str, suffix: &str) -> Result<Option<Ffn<'m>>> {
        let Some(up) = self.linear(&format!("{p}.ffn_up{suffix}"))? else { return Ok(None) };
        let down = self.need(&format!("{p}.ffn_down{suffix}"))?;
        let gate = self.linear(&format!("{p}.ffn_gate{suffix}"))?;
        let fused = gate.is_none() && matches!(&down.w, W::Frozen(d) if d.row_length() * 2 == up.rows());
        Ok(Some(Ffn::Dense { gate, up, down, fused }))
    }
}

pub fn from_model<'m>(model: &'m LoadedModel, recipe: &Recipe) -> Result<Net<'m>> {
    let l = Loader { model };
    let weights = &model.weights;
    let arch = &recipe.arch;
    let factors = if recipe.long_factors {
        l.vector("rope_factors_long.weight")?
    } else {
        l.vector("rope_factors_short.weight")?
    };
    let factors = match factors {
        Some(f) => Some(f),
        None => l.vector("rope_freqs.weight")?,
    };
    let mut blocks = Vec::with_capacity(recipe.layers.len());
    for (il, plan) in recipe.layers.iter().enumerate() {
        let p = format!("blk.{il}");
        let at = |name: &str| format!("{p}.{name}");
        let rope = Rope {
            dims: plan.rope_dims,
            base: plan.rope_base,
            freq_scale: plan.freq_scale,
            factors: plan.rope_factors,
        };
        let delta = recipe.delta.as_ref().filter(|_| plan.recurrent);
        let kda = recipe.kda.as_ref().filter(|_| plan.recurrent);
        let short = recipe.shortconv > 0 && plan.recurrent;
        let ssm = recipe
            .mamba
            .as_ref()
            .filter(|_| delta.is_none() && kda.is_none() && weights.contains(&at("ssm_in.weight")));
        let has_attention = delta.is_none() && kda.is_none() && !short && weights.contains(&at("attn_output.weight"));
        let mla = recipe.mla.as_ref().filter(|_| has_attention && weights.contains(&at("attn_kv_a_mqa.weight")));
        let attention = if has_attention && mla.is_none() {
            ensure!(
                plan.heads_kv > 0 && plan.heads % plan.heads_kv == 0,
                "layer {il} of {arch} cannot group its query heads"
            );
            let qkv = match l.linear(&at("attn_qkv"))? {
                Some(fused) => Qkv::Fused(fused),
                None => {
                    Qkv::Split { q: l.need(&at("attn_q"))?, k: l.linear(&at("attn_k"))?, v: l.linear(&at("attn_v"))? }
                }
            };
            let gated_query =
                recipe.gated_query && matches!(&qkv, Qkv::Split { q, .. } if q.rows() == 2 * plan.heads * plan.head_k);
            Some(Attention {
                heads: plan.heads,
                heads_kv: plan.heads_kv,
                head_k: plan.head_k,
                head_v: plan.head_v,
                rope,
                scale: plan.scale,
                softcap: recipe.attn_softcap,
                window: plan.sliding,
                chunked: plan.chunked,
                qkv,
                gated_query,
                q_norm: l.head_norm(&at("attn_q_norm"))?,
                k_norm: l.head_norm(&at("attn_k_norm"))?,
                sinks: l.vector(&at("attn_sinks.weight"))?,
                o: l.need(&at("attn_output"))?,
                kv_source: plan.kv_source,
            })
        } else {
            None
        };
        let mixer = if let Some(d) = delta {
            let head_v = d.inner / d.heads_v.max(1);
            ensure!(d.head_k == head_v && d.heads_k > 0, "delta layers of {arch} need equal key and value head sizes");
            let input = match (l.linear(&at("attn_qkv"))?, l.linear(&at("ssm_in"))?) {
                (Some(qkv), _) => {
                    let z = l.need(&at("attn_gate"))?;
                    match (l.linear(&at("ssm_beta"))?, l.linear(&at("ssm_alpha"))?, l.linear(&at("ssm_ba"))?) {
                        (Some(beta), Some(alpha), _) => DeltaInput::Split { qkv, z, beta, alpha: Some(alpha) },
                        (_, _, Some(ba)) => DeltaInput::Split { qkv, z, beta: ba, alpha: None },
                        _ => bail!("delta layer {il} has no beta/alpha projections"),
                    }
                }
                (None, Some(all)) => DeltaInput::Grouped { all, ba: l.need(&at("ssm_ba"))? },
                _ => bail!("delta layer {il} has no input projection"),
            };
            Mixer::Delta(Delta {
                spec: DeltaSpec { heads: d.heads_v, heads_k: d.heads_k, size: head_v, per_dim: false },
                kernel: d.conv,
                input,
                conv: l.need_vector(&at("ssm_conv1d.weight"))?,
                dt_bias: l.need_vector(&at("ssm_dt.bias"))?,
                a: l.need_vector(&at("ssm_a"))?,
                norm: l.need_vector(&at("ssm_norm.weight"))?,
                out: l.need(&at("ssm_out"))?,
            })
        } else if let Some(k) = kda {
            let gate = match (l.linear(&at("ssm_g"))?, l.linear(&at("ssm_g_a"))?, l.linear(&at("ssm_g_b"))?) {
                (Some(g), _, _) => vec![g],
                (None, Some(a), Some(b)) => vec![a, b],
                _ => bail!("KDA layer {il} has no output gate"),
            };
            Mixer::Kda(Kda {
                size: k.head_dim,
                heads: k.heads,
                kernel: k.conv,
                lower_bound: k.lower_bound,
                q: l.need(&at("attn_q"))?,
                k: l.need(&at("attn_k"))?,
                v: l.need(&at("attn_v"))?,
                convs: [
                    l.need_vector(&at("ssm_conv1d_q.weight"))?,
                    l.need_vector(&at("ssm_conv1d_k.weight"))?,
                    l.need_vector(&at("ssm_conv1d_v.weight"))?,
                ],
                f_a: l.need(&at("ssm_f_a"))?,
                f_b: l.need(&at("ssm_f_b"))?,
                dt_bias: l.need_vector(&at("ssm_dt.bias"))?,
                a: l.need_vector(&at("ssm_a"))?,
                beta: l.need(&at("ssm_beta"))?,
                gate,
                norm: l.need_vector(&at("ssm_norm.weight"))?,
                out: l.need(&at("attn_output"))?,
            })
        } else if short {
            Mixer::Conv(Conv {
                kernel: recipe.shortconv,
                input: l.need(&at("shortconv.in_proj"))?,
                weight: Scale::Frozen(l.need_vector(&at("shortconv.conv.weight"))?),
                out: l.need(&at("shortconv.out_proj"))?,
            })
        } else if let Some(m) = ssm {
            let heads = m.heads.max(1);
            Mixer::Ssm(
                Ssm {
                    spec: SsmSpec {
                        heads,
                        groups: m.groups.max(1),
                        size: m.state,
                        head_dim: m.inner / heads,
                        a: l.need_vector(&at("ssm_a"))?,
                        d: l.need_vector(&at("ssm_d"))?,
                    },
                    kernel: m.conv,
                    input: l.need(&at("ssm_in"))?,
                    conv: l.need_vector(&at("ssm_conv1d.weight"))?,
                    conv_bias: l.vector(&at("ssm_conv1d.bias"))?,
                    dt_bias: l.need_vector(&at("ssm_dt.bias"))?,
                    norm: l.vector(&at("ssm_norm.weight"))?,
                    out: l.need(&at("ssm_out"))?,
                },
                attention,
            )
        } else if let Some(spec) = mla {
            let nope = spec.head_k.checked_sub(spec.rope_dims).context("MLA key size is smaller than its rope size")?;
            let q = match (l.linear(&at("attn_q_a"))?, l.linear(&at("attn_q_b"))?, l.linear(&at("attn_q"))?) {
                (Some(a), Some(b), _) => MlaQuery::Low { a, norm: l.vector(&at("attn_q_a_norm.weight"))?, b },
                (_, _, Some(q)) => MlaQuery::Full(q),
                _ => bail!("MLA layer {il} has no query projection"),
            };
            let kv = match (l.tensor(&at("attn_k_b.weight")), l.tensor(&at("attn_v_b.weight"))) {
                (Some(k_b), Some(v_b)) => {
                    ensure!(
                        k_b.row_length() == nope && k_b.rows() == plan.heads * spec.kv_rank,
                        "layer {il} has a key expansion of an unexpected shape"
                    );
                    ensure!(
                        v_b.row_length() == spec.kv_rank && v_b.rows() == plan.heads * spec.head_v,
                        "layer {il} has a value expansion of an unexpected shape"
                    );
                    MlaKv::Split { k_b, v_b }
                }
                _ => MlaKv::Joint(l.need(&at("attn_kv_b"))?),
            };
            Mixer::Mla(Mla {
                heads: plan.heads,
                head_k: spec.head_k,
                head_v: spec.head_v,
                kv_rank: spec.kv_rank,
                rope: Rope { dims: spec.rope_dims, ..rope },
                scale: plan.scale,
                window: plan.sliding,
                chunked: plan.chunked,
                q,
                kv_a: l.need(&at("attn_kv_a_mqa"))?,
                kv_norm: l.need_vector(&at("attn_kv_a_norm.weight"))?,
                kv,
                gate: if recipe.gated_query { None } else { l.linear(&at("attn_gate"))? },
                o: l.need(&at("attn_output"))?,
            })
        } else if let Some(a) = attention {
            Mixer::Attention(a)
        } else if recipe.single_op {
            Mixer::None
        } else {
            bail!("layer {il} of {arch} has no attention or recurrent weights");
        };
        let dense = l.dense(&p, "")?;
        let ffn = match l.tensor(&at("ffn_gate_inp.weight")).filter(|_| !plan.leading_dense) {
            Some(router) => {
                let down = l
                    .tensor(&at("ffn_down_exps.weight"))
                    .with_context(|| format!("layer {il} has a router but no expert weights"))?;
                let count = recipe.experts.max(1);
                let experts = Experts {
                    router: Mat::Frozen(router),
                    router_bias: if recipe.gemma4 { None } else { l.vector(&at("ffn_gate_inp.bias"))? },
                    probs_bias: l.vector(&at("exp_probs_b.bias"))?,
                    gate: l.tensor(&at("ffn_gate_exps.weight")).map(Mat::Frozen),
                    up: l.tensor(&at("ffn_up_exps.weight")).map(Mat::Frozen),
                    gate_up: l.tensor(&at("ffn_gate_up_exps.weight")).map(Mat::Frozen),
                    gate_bias: l.vector(&at("ffn_gate_exps.bias"))?,
                    up_bias: l.vector(&at("ffn_up_exps.bias"))?,
                    down_bias: l.vector(&at("ffn_down_exps.bias"))?,
                    down_scale: l.vector(&at("ffn_down_exps.scale"))?,
                    count,
                    used: recipe.experts_used.max(1),
                    gating: recipe.gating,
                    normalize: recipe.norm_weights,
                    scale: if recipe.expert_scale == 0.0 { 1.0 } else { recipe.expert_scale },
                    act: recipe.act,
                    situ: recipe.situ,
                    groups: recipe.groups,
                    group_used: recipe.group_used,
                    before: recipe.weight_before_ffn,
                    ff: down.row_length(),
                    width: down.rows() / count,
                    down: Mat::Frozen(down),
                };
                ensure!(experts.gate_up.is_some() || experts.up.is_some(), "layer {il} experts have no up projection");
                let moe = Moe {
                    experts,
                    shared: l.dense(&p, "_shexp")?.map(Box::new),
                    switch: l.tensor(&at("ffn_gate_inp_shexp.weight")),
                    routed_down: l.tensor(&at("ffn_routed_down.weight")),
                    routed_norm: l.vector(&at("ffn_routed_norm.weight"))?,
                    routed_up: l.tensor(&at("ffn_routed_up.weight")),
                };
                if recipe.gemma4 {
                    Ffn::Split {
                        dense: Box::new(dense.context("gemma 4 mixture layer has no shared MLP")?),
                        moe,
                        post_dense: l.norm(&at("post_ffw_norm_1"))?,
                        pre_moe: l.norm(&at("pre_ffw_norm_2"))?,
                        post_moe: l.norm(&at("post_ffw_norm_2"))?,
                        router_scale: l.vector(&at("ffn_gate_inp.scale"))?,
                    }
                } else {
                    Ffn::Moe(moe)
                }
            }
            None => match dense {
                Some(d) => d,
                None if recipe.single_op => Ffn::None,
                None => bail!("layer {il} of {arch} has no feed-forward weights"),
            },
        };
        let ple = match (l.linear(&at("inp_gate"))?, l.linear(&at("proj"))?, l.norm(&at("post_norm"))?) {
            (Some(gate), Some(proj), Some(post)) if recipe.per_layer_width > 0 => Some(Ple { gate, proj, post }),
            _ => None,
        };
        let res = match (l.vector(&at("attn_res_score.weight"))?, l.vector(&at("ffn_res_score.weight"))?) {
            (Some(a), Some(f)) if recipe.attn_res_block > 0 => Some((a, f)),
            _ => None,
        };
        let (ffn_norm, attn_post) = if recipe.ffn_norm_is_post_attention {
            (l.norm(&at("post_attention_norm"))?, None)
        } else {
            (l.norm(&at("ffn_norm"))?, l.norm(&at("post_attention_norm"))?)
        };
        blocks.push(Block {
            attn_norm: l.norm(&at("attn_norm"))?,
            mixer,
            attn_post,
            ffn_norm,
            ffn,
            ffn_post: l.norm(&at("post_ffw_norm"))?,
            ple,
            out_scale: l.vector(&at("layer_output_scale.weight"))?.and_then(|v| v.first().copied()).unwrap_or(1.0),
            res,
        });
    }
    if blocks.is_empty() {
        bail!("{arch} has no layers");
    }
    let output_norm = match l.norm("output_norm")? {
        Some(n) => n,
        None => l.norm("token_embd_norm")?.context("model has no output norm")?,
    };
    let output = match l.tensor("output.weight") {
        Some(t) => t,
        None => weights.get("token_embd.weight")?,
    };
    let per_layer = match (l.tensor("per_layer_token_embd.weight"), l.tensor("per_layer_model_proj.weight")) {
        (Some(table), Some(proj)) if recipe.per_layer_width > 0 => {
            Some(PerLayer { table, proj, norm: l.vector("per_layer_proj_norm.weight")?, width: recipe.per_layer_width })
        }
        _ => None,
    };
    let mut net = Net::new(
        W::Frozen(weights.get("token_embd.weight")?),
        blocks,
        output_norm,
        W::Frozen(output),
        recipe.act,
        recipe.eps,
    );
    net.output_bias = l.vector("output.bias")?;
    net.rope = match recipe.rope_kind {
        RopeKind::Pairs => Some(RopeStyle::Pairs),
        RopeKind::Halves => Some(RopeStyle::Halves),
        RopeKind::None => None,
    };
    net.factors = factors;
    net.declared = recipe.declared;
    net.attn_factor = recipe.attn_factor;
    net.situ = recipe.situ;
    net.layer_norm = recipe.norm == NormKind::Layer;
    net.head_layer_norm = recipe.head_norm == NormKind::Layer;
    net.full_qk_norm = recipe.full_qk_norm;
    net.embed_scale = recipe.embed_scale;
    net.residual_scale = recipe.residual_scale;
    net.logit_scale = recipe.logit_scale;
    net.final_softcap = recipe.final_softcap;
    net.parallel = recipe.residual == Residual::Parallel;
    net.single_op = recipe.single_op;
    net.res_block = recipe.attn_res_block;
    net.output_res = if recipe.attn_res_block > 0 { l.vector("output_res_score.weight")? } else { None };
    net.temp = recipe.attn_temp;
    net.temp_nope_only = recipe.temp_nope_only;
    net.qk_rms = recipe.qk_rms;
    net.v_norm = recipe.gemma4;
    net.per_layer = per_layer;
    Ok(net)
}
