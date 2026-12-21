//! AdamW and the learning-rate schedule.

use super::grad::Param;
use rayon::prelude::*;
use std::sync::Arc;

pub struct AdamW {
    pub lr: f32,
    pub beta1: f32,
    pub beta2: f32,
    pub eps: f32,
    pub weight_decay: f32,
    pub clip: f32,
    pub step: u64,
}

impl AdamW {
    pub fn new(lr: f32, weight_decay: f32) -> Self {
        Self { lr, beta1: 0.9, beta2: 0.999, eps: 1e-8, weight_decay, clip: 1.0, step: 0 }
    }

    pub fn update(&mut self, params: &mut [Param], divisor: f32, lr_scale: f32) -> f32 {
        self.step += 1;
        let divisor = divisor.max(1.0);
        let norm = params
            .iter_mut()
            .map(|p| p.grads().iter().map(|g| (g / divisor) * (g / divisor)).sum::<f32>())
            .sum::<f32>()
            .sqrt();
        let clip = if self.clip > 0.0 && norm > self.clip { self.clip / norm } else { 1.0 };
        let lr = self.lr * lr_scale;
        let c1 = 1.0 - self.beta1.powi(self.step as i32);
        let c2 = 1.0 - self.beta2.powi(self.step as i32);
        let (beta1, beta2, eps, decay) = (self.beta1, self.beta2, self.eps, self.weight_decay);
        for p in params.iter_mut() {
            let (lr, decay) = (lr * p.lr_scale, if p.decay { decay } else { 0.0 });
            let mut grad = std::mem::take(p.grads());
            let (m, v) = (&mut p.m, &mut p.v);
            let data = Arc::make_mut(&mut p.data);
            data.par_iter_mut()
                .zip(m.par_iter_mut())
                .zip(v.par_iter_mut())
                .zip(grad.par_iter_mut())
                .with_min_len(4096)
                .for_each(|(((w, m), v), g)| {
                    let step = *g / divisor * clip;
                    *m = beta1 * *m + (1.0 - beta1) * step;
                    *v = beta2 * *v + (1.0 - beta2) * step * step;
                    let update = (*m / c1) / ((*v / c2).sqrt() + eps);
                    *w -= lr * (update + decay * *w);
                    *g = 0.0;
                });
            *p.grads() = grad;
        }
        super::device::advance();
        norm
    }
}

pub fn schedule(step: usize, total: usize, warmup: usize) -> f32 {
    if step < warmup {
        return (step + 1) as f32 / warmup.max(1) as f32;
    }
    let progress = (step - warmup) as f32 / (total.saturating_sub(warmup)).max(1) as f32;
    0.1 + 0.9 * 0.5 * (1.0 + (std::f32::consts::PI * progress.min(1.0)).cos())
}
