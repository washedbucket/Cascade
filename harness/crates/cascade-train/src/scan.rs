//! Recurrent layers for training: delta-rule and state-space scans with their backward passes.

use super::gemm::{axpy, dot};
use rayon::prelude::*;

const CHUNK: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeltaSpec {
    pub heads: usize,
    pub heads_k: usize,
    pub size: usize,
    pub per_dim: bool,
}

pub struct DeltaIn<'s> {
    pub q: &'s [f32],
    pub k: &'s [f32],
    pub v: &'s [f32],
    pub decay: &'s [f32],
    pub beta: &'s [f32],
    pub rows: usize,
    pub spec: DeltaSpec,
}

pub struct DeltaGrads {
    pub q: Vec<f32>,
    pub k: Vec<f32>,
    pub v: Vec<f32>,
    pub decay: Vec<f32>,
    pub beta: Vec<f32>,
}

impl DeltaIn<'_> {
    fn key_head(&self, h: usize) -> usize {
        h % self.spec.heads_k.max(1)
    }

    fn qk(&self, t: usize, h: usize) -> (&[f32], &[f32]) {
        let s = self.spec.size;
        let offset = (t * self.spec.heads_k + self.key_head(h)) * s;
        (&self.q[offset..offset + s], &self.k[offset..offset + s])
    }

    fn value(&self, t: usize, h: usize) -> &[f32] {
        let s = self.spec.size;
        &self.v[(t * self.spec.heads + h) * s..(t * self.spec.heads + h + 1) * s]
    }

    fn decay_width(&self) -> usize {
        if self.spec.per_dim { self.spec.size } else { 1 }
    }

    fn decay(&self, t: usize, h: usize) -> &[f32] {
        let w = self.decay_width();
        &self.decay[(t * self.spec.heads + h) * w..(t * self.spec.heads + h + 1) * w]
    }

    fn factor(&self, t: usize, h: usize, i: usize) -> f32 {
        let d = self.decay(t, h);
        if d.len() == 1 { d[0].exp() } else { d[i].exp() }
    }

    fn advance(&self, state: &mut [f32], t: usize, h: usize) {
        let s = self.spec.size;
        let (_, k) = self.qk(t, h);
        let v = self.value(t, h);
        let beta = self.beta[t * self.spec.heads + h];
        for i in 0..s {
            let f = self.factor(t, h, i);
            for x in &mut state[i * s..(i + 1) * s] {
                *x *= f;
            }
        }
        let mut delta = vec![0.0f32; s];
        for i in 0..s {
            axpy(&mut delta, k[i], &state[i * s..(i + 1) * s]);
        }
        for (d, v) in delta.iter_mut().zip(v) {
            *d = (v - *d) * beta;
        }
        for i in 0..s {
            axpy(&mut state[i * s..(i + 1) * s], k[i], &delta);
        }
    }

    fn read(&self, state: &[f32], t: usize, h: usize, out: &mut [f32]) {
        let s = self.spec.size;
        let (q, _) = self.qk(t, h);
        let scale = 1.0 / (s as f32).sqrt();
        out.iter_mut().for_each(|o| *o = 0.0);
        for i in 0..s {
            axpy(out, q[i] * scale, &state[i * s..(i + 1) * s]);
        }
    }

    pub fn forward(&self) -> Vec<f32> {
        let (s, heads, rows) = (self.spec.size, self.spec.heads, self.rows);
        let parts: Vec<Vec<f32>> = (0..heads)
            .into_par_iter()
            .map(|h| {
                let mut state = vec![0.0f32; s * s];
                let mut out = vec![0.0f32; rows * s];
                for t in 0..rows {
                    self.advance(&mut state, t, h);
                    self.read(&state, t, h, &mut out[t * s..(t + 1) * s]);
                }
                out
            })
            .collect();
        let mut out = vec![0.0f32; rows * heads * s];
        for (h, part) in parts.iter().enumerate() {
            for t in 0..rows {
                out[(t * heads + h) * s..(t * heads + h + 1) * s].copy_from_slice(&part[t * s..(t + 1) * s]);
            }
        }
        out
    }

    pub fn backward(&self, g: &[f32]) -> DeltaGrads {
        let (s, heads, rows) = (self.spec.size, self.spec.heads, self.rows);
        let dw = self.decay_width();
        let scale = 1.0 / (s as f32).sqrt();
        type HeadGrads = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>);
        let parts: Vec<HeadGrads> = (0..heads)
            .into_par_iter()
            .map(|h| {
                let chunks = rows.div_ceil(CHUNK);
                let mut checkpoints = Vec::with_capacity(chunks);
                let mut state = vec![0.0f32; s * s];
                for t in 0..rows {
                    if t % CHUNK == 0 {
                        checkpoints.push(state.clone());
                    }
                    self.advance(&mut state, t, h);
                }
                let mut dq = vec![0.0f32; rows * s];
                let mut dk = vec![0.0f32; rows * s];
                let mut dv = vec![0.0f32; rows * s];
                let mut ddecay = vec![0.0f32; rows * dw];
                let mut dbeta = vec![0.0f32; rows];
                let mut ds = vec![0.0f32; s * s];
                let mut decayed = vec![0.0f32; s * s];
                let mut after = vec![0.0f32; s * s];
                for c in (0..chunks).rev() {
                    let first = c * CHUNK;
                    let last = ((c + 1) * CHUNK).min(rows);
                    let mut before: Vec<Vec<f32>> = Vec::with_capacity(last - first);
                    let mut current = checkpoints[c].clone();
                    for t in first..last {
                        before.push(current.clone());
                        self.advance(&mut current, t, h);
                    }
                    for t in (first..last).rev() {
                        let prev = &before[t - first];
                        let (q, k) = self.qk(t, h);
                        let v = self.value(t, h);
                        let beta = self.beta[t * heads + h];
                        for i in 0..s {
                            let f = self.factor(t, h, i);
                            for j in 0..s {
                                decayed[i * s + j] = prev[i * s + j] * f;
                            }
                        }
                        let mut u = vec![0.0f32; s];
                        for i in 0..s {
                            axpy(&mut u, k[i], &decayed[i * s..(i + 1) * s]);
                        }
                        let d: Vec<f32> = (0..s).map(|j| (v[j] - u[j]) * beta).collect();
                        after.copy_from_slice(&decayed);
                        for i in 0..s {
                            axpy(&mut after[i * s..(i + 1) * s], k[i], &d);
                        }
                        let go = &g[(t * heads + h) * s..(t * heads + h + 1) * s];
                        for i in 0..s {
                            dq[t * s + i] = scale * dot(&after[i * s..(i + 1) * s], go);
                            axpy(&mut ds[i * s..(i + 1) * s], scale * q[i], go);
                        }
                        let mut dd = vec![0.0f32; s];
                        for i in 0..s {
                            let row = &ds[i * s..(i + 1) * s];
                            dk[t * s + i] = dot(row, &d);
                            axpy(&mut dd, k[i], row);
                        }
                        let mut du = vec![0.0f32; s];
                        let mut db = 0.0f32;
                        for j in 0..s {
                            dv[t * s + j] = dd[j] * beta;
                            du[j] = -dd[j] * beta;
                            db += dd[j] * (v[j] - u[j]);
                        }
                        dbeta[t] = db;
                        for i in 0..s {
                            axpy(&mut ds[i * s..(i + 1) * s], k[i], &du);
                            dk[t * s + i] += dot(&decayed[i * s..(i + 1) * s], &du);
                        }
                        for i in 0..s {
                            let f = self.factor(t, h, i);
                            let row = &mut ds[i * s..(i + 1) * s];
                            ddecay[t * dw + if dw == 1 { 0 } else { i }] += dot(&decayed[i * s..(i + 1) * s], row);
                            row.iter_mut().for_each(|x| *x *= f);
                        }
                    }
                }
                (dq, dk, dv, ddecay, dbeta)
            })
            .collect();
        let hk = self.spec.heads_k.max(1);
        let mut out = DeltaGrads {
            q: vec![0.0f32; rows * hk * s],
            k: vec![0.0f32; rows * hk * s],
            v: vec![0.0f32; rows * heads * s],
            decay: vec![0.0f32; rows * heads * dw],
            beta: vec![0.0f32; rows * heads],
        };
        for (h, (dq, dk, dv, ddecay, dbeta)) in parts.into_iter().enumerate() {
            let kh = self.key_head(h);
            for t in 0..rows {
                for i in 0..s {
                    out.q[(t * hk + kh) * s + i] += dq[t * s + i];
                    out.k[(t * hk + kh) * s + i] += dk[t * s + i];
                }
                out.v[(t * heads + h) * s..(t * heads + h + 1) * s].copy_from_slice(&dv[t * s..(t + 1) * s]);
                out.decay[(t * heads + h) * dw..(t * heads + h + 1) * dw]
                    .copy_from_slice(&ddecay[t * dw..(t + 1) * dw]);
                out.beta[t * heads + h] = dbeta[t];
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SsmSpec {
    pub heads: usize,
    pub groups: usize,
    pub size: usize,
    pub head_dim: usize,
    pub a: Vec<f32>,
    pub d: Vec<f32>,
}

pub struct SsmIn<'s> {
    pub x: &'s [f32],
    pub dt: &'s [f32],
    pub b: &'s [f32],
    pub c: &'s [f32],
    pub rows: usize,
    pub spec: &'s SsmSpec,
}

pub struct SsmGrads {
    pub x: Vec<f32>,
    pub dt: Vec<f32>,
    pub b: Vec<f32>,
    pub c: Vec<f32>,
}

impl SsmIn<'_> {
    fn inner(&self) -> usize {
        self.spec.heads * self.spec.head_dim
    }

    fn group(&self, hd: usize) -> usize {
        hd / (self.spec.heads / self.spec.groups.max(1)).max(1)
    }

    fn states(&self, hd: usize, ii: usize) -> Vec<f32> {
        let (size, heads, inner) = (self.spec.size, self.spec.heads, self.inner());
        let gw = self.spec.groups * size;
        let g = self.group(hd);
        let mut states = vec![0.0f32; (self.rows + 1) * size];
        for t in 0..self.rows {
            let dt = self.dt[t * heads + hd];
            let decay = (dt * self.spec.a[hd]).exp();
            let xdt = self.x[t * inner + ii] * dt;
            let bg = &self.b[t * gw + g * size..t * gw + (g + 1) * size];
            for s in 0..size {
                states[(t + 1) * size + s] = states[t * size + s] * decay + bg[s] * xdt;
            }
        }
        states
    }

    pub fn forward(&self) -> Vec<f32> {
        let (size, heads, hdim, inner) = (self.spec.size, self.spec.heads, self.spec.head_dim, self.inner());
        let gw = self.spec.groups * size;
        let parts: Vec<Vec<f32>> = (0..heads)
            .into_par_iter()
            .map(|hd| {
                let g = self.group(hd);
                let mut out = vec![0.0f32; self.rows * hdim];
                for i in 0..hdim {
                    let ii = hd * hdim + i;
                    let states = self.states(hd, ii);
                    for t in 0..self.rows {
                        let cg = &self.c[t * gw + g * size..t * gw + (g + 1) * size];
                        let st = &states[(t + 1) * size..(t + 2) * size];
                        out[t * hdim + i] = st.iter().zip(cg).map(|(a, b)| a * b).sum::<f32>()
                            + self.x[t * inner + ii] * self.spec.d[hd];
                    }
                }
                out
            })
            .collect();
        let mut out = vec![0.0f32; self.rows * inner];
        for (hd, part) in parts.iter().enumerate() {
            for t in 0..self.rows {
                out[t * inner + hd * hdim..t * inner + (hd + 1) * hdim]
                    .copy_from_slice(&part[t * hdim..(t + 1) * hdim]);
            }
        }
        out
    }

    pub fn backward(&self, g: &[f32]) -> SsmGrads {
        let (size, heads, hdim, inner, rows) =
            (self.spec.size, self.spec.heads, self.spec.head_dim, self.inner(), self.rows);
        let gw = self.spec.groups * size;
        type HeadGrads = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>);
        let parts: Vec<HeadGrads> = (0..heads)
            .into_par_iter()
            .map(|hd| {
                let grp = self.group(hd);
                let (a, dcoef) = (self.spec.a[hd], self.spec.d[hd]);
                let mut dx = vec![0.0f32; rows * hdim];
                let mut ddt = vec![0.0f32; rows];
                let mut db = vec![0.0f32; rows * size];
                let mut dc = vec![0.0f32; rows * size];
                let mut ds = vec![0.0f32; size];
                for i in 0..hdim {
                    let ii = hd * hdim + i;
                    let states = self.states(hd, ii);
                    ds.iter_mut().for_each(|v| *v = 0.0);
                    for t in (0..rows).rev() {
                        let gy = g[t * inner + ii];
                        let dt = self.dt[t * heads + hd];
                        let decay = (dt * a).exp();
                        let x = self.x[t * inner + ii];
                        let bg = &self.b[t * gw + grp * size..t * gw + (grp + 1) * size];
                        let cg = &self.c[t * gw + grp * size..t * gw + (grp + 1) * size];
                        let now = &states[(t + 1) * size..(t + 2) * size];
                        let prev = &states[t * size..(t + 1) * size];
                        let mut dxdt = 0.0f32;
                        let mut dde = 0.0f32;
                        for s in 0..size {
                            dc[t * size + s] += gy * now[s];
                            ds[s] += gy * cg[s];
                            db[t * size + s] += ds[s] * x * dt;
                            dxdt += ds[s] * bg[s];
                            dde += ds[s] * prev[s];
                            ds[s] *= decay;
                        }
                        dx[t * hdim + i] += gy * dcoef + dxdt * dt;
                        ddt[t] += dxdt * x + dde * decay * a;
                    }
                }
                (dx, ddt, db, dc)
            })
            .collect();
        let mut out = SsmGrads {
            x: vec![0.0f32; rows * inner],
            dt: vec![0.0f32; rows * heads],
            b: vec![0.0f32; rows * gw],
            c: vec![0.0f32; rows * gw],
        };
        for (hd, (dx, ddt, db, dc)) in parts.into_iter().enumerate() {
            let grp = self.group(hd);
            for t in 0..rows {
                out.x[t * inner + hd * hdim..t * inner + (hd + 1) * hdim]
                    .copy_from_slice(&dx[t * hdim..(t + 1) * hdim]);
                out.dt[t * heads + hd] = ddt[t];
                for s in 0..size {
                    out.b[t * gw + grp * size + s] += db[t * size + s];
                    out.c[t * gw + grp * size + s] += dc[t * size + s];
                }
            }
        }
        out
    }
}
