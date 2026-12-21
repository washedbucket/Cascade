//! Mixture-of-experts layers for training: routing, the experts' forward pass and gradients.

use super::grad::{Unary, V, glu, glu_grad, unary, unary_grad};
use crate::engine::model::Tensor;
use crate::engine::quant;
use crate::engine::recipe::{Act, Gating};
use anyhow::{Context, Result};
use rayon::prelude::*;

#[derive(Clone)]
pub enum Mat<'a> {
    Frozen(Tensor<'a>),
    Node(V),
    Param(usize),
}

#[derive(Clone)]
pub struct Experts<'a> {
    pub router: Mat<'a>,
    pub router_bias: Option<Vec<f32>>,
    pub probs_bias: Option<Vec<f32>>,
    pub gate: Option<Mat<'a>>,
    pub up: Option<Mat<'a>>,
    pub gate_up: Option<Mat<'a>>,
    pub down: Mat<'a>,
    pub gate_bias: Option<Vec<f32>>,
    pub up_bias: Option<Vec<f32>>,
    pub down_bias: Option<Vec<f32>>,
    pub down_scale: Option<Vec<f32>>,
    pub count: usize,
    pub used: usize,
    pub gating: Gating,
    pub normalize: bool,
    pub scale: f32,
    pub act: Act,
    pub situ: (f32, f32),
    pub groups: usize,
    pub group_used: usize,
    pub before: bool,
    pub ff: usize,
    pub width: usize,
}

pub enum Rows<'s> {
    Quant(&'s Tensor<'s>),
    Dense(&'s [f32], usize),
}

impl Rows<'_> {
    fn dot(&self, r: usize, x: &[f32]) -> Result<f32> {
        match self {
            Rows::Quant(t) => quant::dot(t.kind, t.row(r)?, x),
            Rows::Dense(d, c) => Ok(d
                .get(r * c..(r + 1) * c)
                .context("expert row is out of range")?
                .iter()
                .zip(x)
                .map(|(a, b)| a * b)
                .sum()),
        }
    }

    fn dots(&self, first: usize, count: usize, x: &[f32]) -> Result<Vec<f32>> {
        (first..first + count).map(|r| self.dot(r, x)).collect()
    }

    fn axpy(&self, first: usize, g: &[f32], out: &mut [f32]) -> Result<()> {
        let mut row = vec![0.0f32; out.len()];
        for (r, s) in g.iter().enumerate() {
            if *s == 0.0 {
                continue;
            }
            match self {
                Rows::Quant(t) => {
                    quant::dequantize(t.kind, t.row(first + r)?, &mut row)?;
                    for (o, w) in out.iter_mut().zip(&row) {
                        *o += s * w;
                    }
                }
                Rows::Dense(d, c) => {
                    for (o, w) in out.iter_mut().zip(&d[(first + r) * c..(first + r + 1) * c]) {
                        *o += s * w;
                    }
                }
            }
        }
        Ok(())
    }
}

pub struct View<'s> {
    pub router: Rows<'s>,
    pub gate: Option<Rows<'s>>,
    pub up: Option<Rows<'s>>,
    pub gate_up: Option<Rows<'s>>,
    pub down: Rows<'s>,
}

pub struct Route {
    probs: Vec<f32>,
    chosen: Vec<usize>,
    softened: Vec<f32>,
    total: f32,
    weights: Vec<f32>,
    outputs: Vec<Vec<f32>>,
}

struct Part {
    expert: usize,
    input: Vec<f32>,
    dgate: Vec<f32>,
    dup: Vec<f32>,
    hidden: Vec<f32>,
    dy: Vec<f32>,
}

struct TokenGrads {
    dx: Vec<f32>,
    dr: Vec<f32>,
    dz: Vec<f32>,
    parts: Vec<Part>,
}

pub struct Grads {
    pub x: Vec<f32>,
    pub router_x: Vec<f32>,
    pub weights: Vec<(V, Vec<f32>)>,
}

fn softmax(values: &[f32]) -> Vec<f32> {
    let peak = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let e: Vec<f32> = values.iter().map(|v| (v - peak).exp()).collect();
    let total: f32 = e.iter().sum();
    e.iter().map(|v| v / total).collect()
}

type Pick = dyn Fn(&Part) -> (Vec<(usize, f32)>, &[f32]) + Sync;

const FLOOR: f32 = 6.103_515_6e-5;

impl Experts<'_> {
    fn gated(&self) -> bool {
        self.gate.is_some() || self.gate_up.is_some()
    }

    fn project(&self, view: &View<'_>, e: usize, x: &[f32]) -> Result<(Vec<f32>, Vec<f32>)> {
        let ff = self.ff;
        let (mut g, mut u) = match &view.gate_up {
            Some(gu) => (gu.dots(e * 2 * ff, ff, x)?, gu.dots(e * 2 * ff + ff, ff, x)?),
            None => {
                let u = view.up.as_ref().context("experts have no up projection")?.dots(e * ff, ff, x)?;
                let g = match &view.gate {
                    Some(gate) => gate.dots(e * ff, ff, x)?,
                    None => u.clone(),
                };
                (g, u)
            }
        };
        if let Some(b) = &self.gate_bias {
            for (v, b) in g.iter_mut().zip(&b[e * ff..(e + 1) * ff]) {
                *v += b;
            }
        }
        if let Some(b) = &self.up_bias {
            for (v, b) in u.iter_mut().zip(&b[e * ff..(e + 1) * ff]) {
                *v += b;
            }
        }
        Ok((g, u))
    }

    fn hidden(&self, g: &[f32], u: &[f32]) -> Vec<f32> {
        if self.gated() {
            g.iter().zip(u).map(|(g, u)| glu(self.act, self.situ, *g, *u)).collect()
        } else {
            let kind = Unary::from(self.act);
            u.iter().map(|u| unary(kind, *u)).collect()
        }
    }

    fn route(&self, view: &View<'_>, x: &[f32], rx: &[f32]) -> Result<Route> {
        let mut logits = view.router.dots(0, self.count, rx)?;
        if let Some(b) = &self.router_bias {
            for (l, b) in logits.iter_mut().zip(b) {
                *l += b;
            }
        }
        let probs: Vec<f32> = match self.gating {
            Gating::Softmax => softmax(&logits),
            Gating::Sigmoid => logits.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect(),
            Gating::SoftmaxWeight => logits.clone(),
            Gating::SqrtSoftplus => logits.iter().map(|v| v.exp().ln_1p().sqrt()).collect(),
        };
        let mut selection = probs.clone();
        if let Some(b) = &self.probs_bias {
            for (s, b) in selection.iter_mut().zip(b) {
                *s += b;
            }
        }
        if self.groups > 1 && self.group_used > 0 {
            let per = self.count / self.groups;
            let mut scores: Vec<(usize, f32)> = (0..self.groups)
                .map(|g| {
                    let mut group = selection[g * per..(g + 1) * per].to_vec();
                    group.sort_by(|a, b| b.total_cmp(a));
                    (g, group.iter().take(2).sum())
                })
                .collect();
            scores.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep: Vec<usize> = scores.iter().take(self.group_used).map(|x| x.0).collect();
            for g in 0..self.groups {
                if !keep.contains(&g) {
                    for s in &mut selection[g * per..(g + 1) * per] {
                        *s = f32::NEG_INFINITY;
                    }
                }
            }
        }
        let mut order: Vec<usize> = (0..self.count).collect();
        order.sort_by(|a, b| selection[*b].total_cmp(&selection[*a]));
        order.truncate(self.used.clamp(1, self.count));
        let raw: Vec<f32> = order.iter().map(|e| probs[*e]).collect();
        let softened = if self.gating == Gating::SoftmaxWeight { softmax(&raw) } else { raw };
        let total = softened.iter().sum::<f32>().max(FLOOR);
        let weights: Vec<f32> =
            softened.iter().map(|w| if self.normalize { w / total } else { *w } * self.scale).collect();
        let mut outputs = Vec::with_capacity(order.len());
        for (e, w) in order.iter().zip(&weights) {
            let scaled: Vec<f32>;
            let input = if self.before {
                scaled = x.iter().map(|v| v * w).collect();
                &scaled[..]
            } else {
                x
            };
            let (g, u) = self.project(view, *e, input)?;
            let h = self.hidden(&g, &u);
            let mut y = view.down.dots(e * self.width, self.width, &h)?;
            if let Some(b) = &self.down_bias {
                for (v, b) in y.iter_mut().zip(&b[e * self.width..(e + 1) * self.width]) {
                    *v += b;
                }
            }
            let ds = self.down_scale.as_ref().and_then(|s| s.get(*e)).copied().unwrap_or(1.0);
            for v in y.iter_mut() {
                *v *= ds;
            }
            outputs.push(y);
        }
        Ok(Route { probs, chosen: order, softened, total, weights, outputs })
    }

    pub fn forward(&self, view: &View<'_>, x: &[f32], rx: &[f32], rows: usize) -> Result<(Vec<f32>, Vec<Route>)> {
        let cols = x.len() / rows.max(1);
        let rcols = rx.len() / rows.max(1);
        let routes: Vec<Route> = (0..rows)
            .into_par_iter()
            .map(|t| self.route(view, &x[t * cols..(t + 1) * cols], &rx[t * rcols..(t + 1) * rcols]))
            .collect::<Result<_>>()?;
        let mut out = vec![0.0f32; rows * self.width];
        for (t, route) in routes.iter().enumerate() {
            for (w, y) in route.weights.iter().zip(&route.outputs) {
                let factor = if self.before { 1.0 } else { *w };
                for (o, v) in out[t * self.width..(t + 1) * self.width].iter_mut().zip(y) {
                    *o += factor * v;
                }
            }
        }
        Ok((out, routes))
    }

    fn logit_grads(&self, route: &Route, dw: &[f32]) -> Vec<f32> {
        let dn: Vec<f32> = dw.iter().map(|d| d * self.scale).collect();
        let ds: Vec<f32> =
            if self.normalize {
                let weighted: f32 = route.softened.iter().zip(&dn).map(|(w, d)| w * d).sum();
                let clamped = route.softened.iter().sum::<f32>() < FLOOR;
                dn.iter()
                    .map(|d| {
                        if clamped { d / route.total } else { d / route.total - weighted / (route.total * route.total) }
                    })
                    .collect()
            } else {
                dn
            };
        let draw: Vec<f32> = if self.gating == Gating::SoftmaxWeight {
            let mean: f32 = route.softened.iter().zip(&ds).map(|(a, b)| a * b).sum();
            route.softened.iter().zip(&ds).map(|(s, d)| s * (d - mean)).collect()
        } else {
            ds
        };
        let mut dp = vec![0.0f32; self.count];
        for (i, e) in route.chosen.iter().enumerate() {
            dp[*e] += draw[i];
        }
        match self.gating {
            Gating::Softmax => {
                let mean: f32 = route.probs.iter().zip(&dp).map(|(p, d)| p * d).sum();
                route.probs.iter().zip(&dp).map(|(p, d)| p * (d - mean)).collect()
            }
            Gating::Sigmoid => route.probs.iter().zip(&dp).map(|(p, d)| d * p * (1.0 - p)).collect(),
            Gating::SoftmaxWeight => dp,
            Gating::SqrtSoftplus => route
                .probs
                .iter()
                .zip(&dp)
                .map(|(p, d)| {
                    if *p <= 0.0 {
                        return 0.0;
                    }
                    let z = (p * p).exp_m1().max(1e-30).ln();
                    d * (1.0 / (1.0 + (-z).exp())) / (2.0 * p)
                })
                .collect(),
        }
    }

    fn token_backward(
        &self,
        view: &View<'_>,
        x: &[f32],
        rx: &[f32],
        route: &Route,
        go: &[f32],
        keep: bool,
    ) -> Result<TokenGrads> {
        let mut dx = vec![0.0f32; x.len()];
        let mut dr = vec![0.0f32; rx.len()];
        let mut dw = vec![0.0f32; route.chosen.len()];
        let mut parts = Vec::new();
        for (i, e) in route.chosen.iter().enumerate() {
            let w = route.weights[i];
            let ds = self.down_scale.as_ref().and_then(|s| s.get(*e)).copied().unwrap_or(1.0);
            if !self.before {
                dw[i] = go.iter().zip(&route.outputs[i]).map(|(a, b)| a * b).sum();
            }
            let dy: Vec<f32> = go.iter().map(|v| v * ds * if self.before { 1.0 } else { w }).collect();
            let mut dh = vec![0.0f32; self.ff];
            view.down.axpy(e * self.width, &dy, &mut dh)?;
            let input: Vec<f32> = if self.before { x.iter().map(|v| v * w).collect() } else { x.to_vec() };
            let (g, u) = self.project(view, *e, &input)?;
            let (dgate, dup): (Vec<f32>, Vec<f32>) = if self.gated() {
                (0..self.ff)
                    .map(|j| {
                        let (a, b) = glu_grad(self.act, self.situ, g[j], u[j]);
                        (dh[j] * a, dh[j] * b)
                    })
                    .unzip()
            } else {
                let kind = Unary::from(self.act);
                (vec![0.0; self.ff], (0..self.ff).map(|j| dh[j] * unary_grad(kind, u[j])).collect())
            };
            let mut dinput = vec![0.0f32; x.len()];
            match &view.gate_up {
                Some(gu) => {
                    gu.axpy(e * 2 * self.ff, &dgate, &mut dinput)?;
                    gu.axpy(e * 2 * self.ff + self.ff, &dup, &mut dinput)?;
                }
                None => {
                    if let Some(gate) = &view.gate {
                        gate.axpy(e * self.ff, &dgate, &mut dinput)?;
                    }
                    view.up.as_ref().context("experts have no up projection")?.axpy(e * self.ff, &dup, &mut dinput)?;
                }
            }
            if self.before {
                dw[i] = dinput.iter().zip(x).map(|(a, b)| a * b).sum();
                for (d, v) in dx.iter_mut().zip(&dinput) {
                    *d += w * v;
                }
            } else {
                for (d, v) in dx.iter_mut().zip(&dinput) {
                    *d += v;
                }
            }
            if keep {
                let hidden = self.hidden(&g, &u);
                parts.push(Part { expert: *e, input, dgate, dup, hidden, dy });
            }
        }
        let dz = self.logit_grads(route, &dw);
        view.router.axpy(0, &dz, &mut dr)?;
        Ok(TokenGrads { dx, dr, dz, parts })
    }

    pub fn backward(
        &self,
        view: &View<'_>,
        x: &[f32],
        rx: &[f32],
        routes: &[Route],
        g: &[f32],
        rows: usize,
    ) -> Result<Grads> {
        let cols = x.len() / rows.max(1);
        let rcols = rx.len() / rows.max(1);
        let keep = [Some(&self.router), self.gate.as_ref(), self.up.as_ref(), self.gate_up.as_ref(), Some(&self.down)]
            .iter()
            .any(|m| matches!(m, Some(Mat::Node(_))));
        let tokens: Vec<TokenGrads> = (0..rows)
            .into_par_iter()
            .map(|t| {
                self.token_backward(
                    view,
                    &x[t * cols..(t + 1) * cols],
                    &rx[t * rcols..(t + 1) * rcols],
                    &routes[t],
                    &g[t * self.width..(t + 1) * self.width],
                    keep,
                )
            })
            .collect::<Result<_>>()?;
        let mut out = Grads {
            x: Vec::with_capacity(rows * cols),
            router_x: Vec::with_capacity(rows * rcols),
            weights: Vec::new(),
        };
        for token in &tokens {
            out.x.extend_from_slice(&token.dx);
            out.router_x.extend_from_slice(&token.dr);
        }
        if !keep {
            return Ok(out);
        }
        let ff = self.ff;
        let outer = |rows_per: usize, width: usize, pick: &Pick| -> Vec<f32> {
            let mut grad = vec![0.0f32; self.count * rows_per * width];
            grad.par_chunks_mut(rows_per * width).enumerate().for_each(|(e, block)| {
                for token in &tokens {
                    for part in token.parts.iter().filter(|p| p.expert == e) {
                        let (coefficients, input) = pick(part);
                        for (r, c) in coefficients {
                            if c != 0.0 {
                                for (d, v) in block[r * width..(r + 1) * width].iter_mut().zip(input) {
                                    *d += c * v;
                                }
                            }
                        }
                    }
                }
            });
            grad
        };
        if let Some(Mat::Node(v)) = &self.gate {
            out.weights
                .push((*v, outer(ff, cols, &|p: &Part| (p.dgate.iter().copied().enumerate().collect(), &p.input[..]))));
        }
        if let Some(Mat::Node(v)) = &self.up {
            out.weights
                .push((*v, outer(ff, cols, &|p: &Part| (p.dup.iter().copied().enumerate().collect(), &p.input[..]))));
        }
        if let Some(Mat::Node(v)) = &self.gate_up {
            out.weights.push((
                *v,
                outer(2 * ff, cols, &move |p: &Part| {
                    (
                        p.dgate
                            .iter()
                            .copied()
                            .enumerate()
                            .chain(p.dup.iter().copied().enumerate().map(|(j, c)| (ff + j, c)))
                            .collect(),
                        &p.input[..],
                    )
                }),
            ));
        }
        if let Mat::Node(v) = &self.down {
            out.weights.push((
                *v,
                outer(self.width, ff, &|p: &Part| (p.dy.iter().copied().enumerate().collect(), &p.hidden[..])),
            ));
        }
        if let Mat::Node(v) = &self.router {
            let mut grad = vec![0.0f32; self.count * rcols];
            for (t, token) in tokens.iter().enumerate() {
                let input = &rx[t * rcols..(t + 1) * rcols];
                for (e, c) in token.dz.iter().enumerate() {
                    if *c != 0.0 {
                        for (d, v) in grad[e * rcols..(e + 1) * rcols].iter_mut().zip(input) {
                            *d += c * v;
                        }
                    }
                }
            }
            out.weights.push((*v, grad));
        }
        Ok(out)
    }
}
