//! Photos to a 3D model (photogrammetry). Two routes:
//!
//! - **COLMAP**, when it is installed: its automatic reconstructor runs feature matching, structure from motion,
//!   dense stereo and fusion, and the fused point cloud is turned into a closed, coloured mesh here.
//! - **Built in**, everywhere else: a compact structure-from-motion pipeline for a sequence of photos taken while
//!   walking around an object. Oriented FAST corners with rotated BRIEF descriptors, Hamming matching with a ratio
//!   test and a cross check, essential matrices by the normalised eight-point method inside RANSAC, poses chained
//!   along the sequence with the scale carried by shared points, multi-view triangulation with reprojection and
//!   angle checks, outlier removal, then the coloured points are fused into a closed surface.
//!
//! The result is a GLB with vertex colours, plus a PLY of the points.

use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

type Pair = (usize, usize, Vec<(usize, usize)>);
type Points = (Vec<[f32; 3]>, Vec<[f32; 3]>);

const MAX_IMAGES: usize = 80;
const MAX_SIDE: u32 = 1024;
const MAX_FEATURES: usize = 2500;
const FAST_THRESHOLD: f32 = 18.0;
const PATCH: i32 = 15;
const RATIO: f32 = 0.8;
const MIN_INLIERS: usize = 30;
const RANSAC_ROUNDS: usize = 600;

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub route: String,
    pub images: usize,
    pub posed: usize,
    pub points: usize,
    pub triangles: usize,
    pub glb: PathBuf,
    pub ply: Option<PathBuf>,
    pub notes: Vec<String>,
}

/// ---------------------------------------------------------------------------------------------------------------
/// Small linear algebra
type M3 = [[f64; 3]; 3];
type V3d = [f64; 3];

fn mat_mul(a: &M3, b: &M3) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn transpose(a: &M3) -> M3 {
    let mut t = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            t[i][j] = a[j][i];
        }
    }
    t
}

fn mat_vec(a: &M3, v: V3d) -> V3d {
    [0, 1, 2].map(|i| a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2])
}

fn det(a: &M3) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

fn identity() -> M3 {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

fn add3(a: V3d, b: V3d) -> V3d {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale3(a: V3d, s: f64) -> V3d {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn norm3(a: V3d) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Eigen-decomposition of a symmetric n×n matrix (row-major) by cyclic Jacobi rotations: eigenvalues ascending, with
/// the matching eigenvectors as columns of the returned matrix.
pub fn symmetric_eigen(a: &[f64], n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut m = a.to_vec();
    let mut v = vec![0.0; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _ in 0..100 {
        let off: f64 = (0..n)
            .flat_map(|i| (0..n).filter(move |j| *j != i).map(move |j| (i, j)))
            .map(|(i, j)| m[i * n + j] * m[i * n + j])
            .sum();
        if off < 1e-22 {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = m[p * n + q];
                if apq.abs() < 1e-300 {
                    continue;
                }
                let theta = (m[q * n + q] - m[p * n + p]) / (2.0 * apq);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (mkp, mkq) = (m[k * n + p], m[k * n + q]);
                    m[k * n + p] = c * mkp - s * mkq;
                    m[k * n + q] = s * mkp + c * mkq;
                }
                for k in 0..n {
                    let (mpk, mqk) = (m[p * n + k], m[q * n + k]);
                    m[p * n + k] = c * mpk - s * mqk;
                    m[q * n + k] = s * mpk + c * mqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k * n + p], v[k * n + q]);
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| m[a * n + a].total_cmp(&m[b * n + b]));
    let values = order.iter().map(|i| m[i * n + i]).collect();
    let mut vectors = vec![0.0; n * n];
    for (col, src) in order.iter().enumerate() {
        for row in 0..n {
            vectors[row * n + col] = v[row * n + src];
        }
    }
    (values, vectors)
}

/// The unit vector x minimising |A x| for the rows of A (each of length n): the eigenvector of AᵀA with the smallest
/// eigenvalue.
fn null_vector(rows: &[Vec<f64>], n: usize) -> Vec<f64> {
    let mut ata = vec![0.0; n * n];
    for r in rows {
        for i in 0..n {
            for j in 0..n {
                ata[i * n + j] += r[i] * r[j];
            }
        }
    }
    let (_, vecs) = symmetric_eigen(&ata, n);
    (0..n).map(|row| vecs[row * n]).collect()
}

/// Singular value decomposition of a 3×3 matrix: A = U diag(s) Vᵀ with s descending.
fn svd3(a: &M3) -> (M3, V3d, M3) {
    let ata = mat_mul(&transpose(a), a);
    let flat: Vec<f64> = ata.iter().flatten().copied().collect();
    let (values, vecs) = symmetric_eigen(&flat, 3);
    // Descending order.
    let idx = [2usize, 1, 0];
    let mut v = [[0.0; 3]; 3];
    let mut s = [0.0; 3];
    for (col, &src) in idx.iter().enumerate() {
        s[col] = values[src].max(0.0).sqrt();
        for row in 0..3 {
            v[row][col] = vecs[row * 3 + src];
        }
    }
    let mut u = [[0.0; 3]; 3];
    for col in 0..2 {
        let vc = [v[0][col], v[1][col], v[2][col]];
        let av = mat_vec(a, vc);
        let n = norm3(av).max(1e-12);
        for row in 0..3 {
            u[row][col] = av[row] / n;
        }
    }
    // The third left vector completes a right-handed basis.
    let (u0, u1) = ([u[0][0], u[1][0], u[2][0]], [u[0][1], u[1][1], u[2][1]]);
    let u2 = [u0[1] * u1[2] - u0[2] * u1[1], u0[2] * u1[0] - u0[0] * u1[2], u0[0] * u1[1] - u0[1] * u1[0]];
    for row in 0..3 {
        u[row][2] = u2[row];
    }
    (u, s, v)
}

/// ---------------------------------------------------------------------------------------------------------------
/// Features
struct Gray {
    w: i32,
    h: i32,
    px: Vec<f32>,
}

impl Gray {
    fn at(&self, x: i32, y: i32) -> f32 {
        self.px[(y.clamp(0, self.h - 1) * self.w + x.clamp(0, self.w - 1)) as usize]
    }
}

fn box_blur(img: &Gray, r: i32) -> Gray {
    let (w, h) = (img.w, img.h);
    let mut tmp = vec![0.0f32; (w * h) as usize];
    let mut out = vec![0.0f32; (w * h) as usize];
    let k = (2 * r + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            tmp[(y * w + x) as usize] = (-r..=r).map(|d| img.at(x + d, y)).sum::<f32>() / k;
        }
    }
    let t = Gray { w, h, px: tmp };
    for y in 0..h {
        for x in 0..w {
            out[(y * w + x) as usize] = (-r..=r).map(|d| t.at(x, y + d)).sum::<f32>() / k;
        }
    }
    Gray { w, h, px: out }
}

#[derive(Clone)]
pub struct Feature {
    pub x: f32,
    pub y: f32,
    desc: [u64; 4],
}

const CIRCLE: [(i32, i32); 16] = [
    (0, -3),
    (1, -3),
    (2, -2),
    (3, -1),
    (3, 0),
    (3, 1),
    (2, 2),
    (1, 3),
    (0, 3),
    (-1, 3),
    (-2, 2),
    (-3, 1),
    (-3, 0),
    (-3, -1),
    (-2, -2),
    (-1, -3),
];

fn fast_corner(img: &Gray, x: i32, y: i32) -> bool {
    let c = img.at(x, y);
    let ring: Vec<i8> = CIRCLE
        .iter()
        .map(|(dx, dy)| {
            let v = img.at(x + dx, y + dy);
            if v > c + FAST_THRESHOLD {
                1
            } else if v < c - FAST_THRESHOLD {
                -1
            } else {
                0
            }
        })
        .collect();
    for sign in [1i8, -1] {
        let mut run = 0;
        for i in 0..32 {
            if ring[i % 16] == sign {
                run += 1;
                if run >= 9 {
                    return true;
                }
            } else {
                run = 0;
            }
        }
    }
    false
}

fn harris(img: &Gray, x: i32, y: i32) -> f32 {
    let (mut a, mut b, mut c) = (0.0f32, 0.0f32, 0.0f32);
    for dy in -3..=3 {
        for dx in -3..=3 {
            let ix = img.at(x + dx + 1, y + dy) - img.at(x + dx - 1, y + dy);
            let iy = img.at(x + dx, y + dy + 1) - img.at(x + dx, y + dy - 1);
            a += ix * ix;
            b += iy * iy;
            c += ix * iy;
        }
    }
    a * b - c * c - 0.04 * (a + b) * (a + b)
}

/// The fixed BRIEF test pairs: 256 point pairs in the patch, drawn once from a seeded generator.
fn brief_pairs() -> &'static [[(f32, f32); 2]; 256] {
    static PAIRS: std::sync::OnceLock<[[(f32, f32); 2]; 256]> = std::sync::OnceLock::new();
    PAIRS.get_or_init(|| {
        let mut seed: u64 = 0x5eed_1234_abcd;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            // Sum of uniforms: roughly Gaussian, clipped to the patch.
            let u: f32 = (0..4).map(|k| ((seed >> (16 * k)) & 0xffff) as f32 / 65535.0).sum::<f32>() / 4.0;
            ((u - 0.5) * 2.0 * 12.0 * 1.6).clamp(-12.0, 12.0)
        };
        let mut pairs = [[(0.0, 0.0); 2]; 256];
        for p in pairs.iter_mut() {
            *p = [(next(), next()), (next(), next())];
        }
        pairs
    })
}

pub fn detect(rgb: &image::RgbImage) -> Vec<Feature> {
    let (w, h) = (rgb.width() as i32, rgb.height() as i32);
    let gray = Gray {
        w,
        h,
        px: rgb.pixels().map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect(),
    };
    let smooth = box_blur(&gray, 2);
    let margin = PATCH + 2;
    let rows: Vec<Vec<(i32, i32, f32)>> = (margin..h - margin)
        .into_par_iter()
        .map(|y| {
            (margin..w - margin).filter(|&x| fast_corner(&gray, x, y)).map(|x| (x, y, harris(&gray, x, y))).collect()
        })
        .collect();
    let mut corners: Vec<(i32, i32, f32)> = rows.into_iter().flatten().collect();
    // Non-maximum suppression in 3×3 and an even spread over a grid.
    let score: HashMap<(i32, i32), f32> = corners.iter().map(|c| ((c.0, c.1), c.2)).collect();
    corners.retain(|c| {
        (-1..=1).all(|dy| {
            (-1..=1).all(|dx| (dx == 0 && dy == 0) || score.get(&(c.0 + dx, c.1 + dy)).is_none_or(|s| *s <= c.2))
        })
    });
    corners.sort_by(|a, b| b.2.total_cmp(&a.2));
    let cells = 16;
    let per_cell = MAX_FEATURES / (cells * cells) + 2;
    let mut used = vec![0usize; cells * cells];
    let mut kept = Vec::new();
    for c in corners {
        let cell = (c.1 * cells as i32 / h) as usize * cells + (c.0 * cells as i32 / w) as usize;
        if used[cell] < per_cell && kept.len() < MAX_FEATURES {
            used[cell] += 1;
            kept.push(c);
        }
    }
    let pairs = brief_pairs();
    kept.par_iter()
        .map(|&(x, y, _)| {
            // Orientation by the intensity centroid.
            let (mut m10, mut m01) = (0.0f32, 0.0f32);
            for dy in -PATCH..=PATCH {
                for dx in -PATCH..=PATCH {
                    if dx * dx + dy * dy <= PATCH * PATCH {
                        let v = gray.at(x + dx, y + dy);
                        m10 += dx as f32 * v;
                        m01 += dy as f32 * v;
                    }
                }
            }
            let angle = m01.atan2(m10);
            let (s, c) = angle.sin_cos();
            let rot = |(px, py): (f32, f32)| {
                ((x as f32 + c * px - s * py).round() as i32, (y as f32 + s * px + c * py).round() as i32)
            };
            let mut desc = [0u64; 4];
            for (i, pair) in pairs.iter().enumerate() {
                let (a, b) = (rot(pair[0]), rot(pair[1]));
                if smooth.at(a.0, a.1) < smooth.at(b.0, b.1) {
                    desc[i / 64] |= 1 << (i % 64);
                }
            }
            Feature { x: x as f32, y: y as f32, desc }
        })
        .collect()
}

fn hamming(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    (0..4).map(|i| (a[i] ^ b[i]).count_ones()).sum()
}

fn best_two(f: &Feature, others: &[Feature]) -> (usize, u32, u32) {
    let (mut best, mut first, mut second) = (0usize, u32::MAX, u32::MAX);
    for (j, g) in others.iter().enumerate() {
        let d = hamming(&f.desc, &g.desc);
        if d < first {
            second = first;
            first = d;
            best = j;
        } else if d < second {
            second = d;
        }
    }
    (best, first, second)
}

/// Mutual nearest neighbours that pass the ratio test.
pub fn match_features(a: &[Feature], b: &[Feature]) -> Vec<(usize, usize)> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let forward: Vec<(usize, u32, u32)> = a.par_iter().map(|f| best_two(f, b)).collect();
    let backward: Vec<usize> = b.par_iter().map(|f| best_two(f, a).0).collect();
    forward
        .iter()
        .enumerate()
        .filter(|(i, (j, d1, d2))| (*d1 as f32) < RATIO * (*d2 as f32) && *d1 < 80 && backward[*j] == *i)
        .map(|(i, (j, _, _))| (i, *j))
        .collect()
}

/// ---------------------------------------------------------------------------------------------------------------
/// Geometry
#[derive(Clone, Copy)]
struct Camera {
    f: f64,
    cx: f64,
    cy: f64,
}

impl Camera {
    fn normalise(&self, x: f32, y: f32) -> [f64; 2] {
        [(x as f64 - self.cx) / self.f, (y as f64 - self.cy) / self.f]
    }
}

#[derive(Clone, Copy)]
struct Pose {
    r: M3,
    t: V3d,
}

impl Pose {
    fn project(&self, p: V3d) -> Option<[f64; 2]> {
        let c = add3(mat_vec(&self.r, p), self.t);
        (c[2] > 1e-6).then(|| [c[0] / c[2], c[1] / c[2]])
    }

    fn depth(&self, p: V3d) -> f64 {
        add3(mat_vec(&self.r, p), self.t)[2]
    }

    fn centre(&self) -> V3d {
        scale3(mat_vec(&transpose(&self.r), self.t), -1.0)
    }
}

fn essential_from(points: &[([f64; 2], [f64; 2])]) -> Option<M3> {
    let rows: Vec<Vec<f64>> = points
        .iter()
        .map(|(a, b)| vec![b[0] * a[0], b[0] * a[1], b[0], b[1] * a[0], b[1] * a[1], b[1], a[0], a[1], 1.0])
        .collect();
    let e = null_vector(&rows, 9);
    let m = [[e[0], e[1], e[2]], [e[3], e[4], e[5]], [e[6], e[7], e[8]]];
    let (u, _, v) = svd3(&m);
    // Two equal singular values and a zero one.
    let d = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0]];
    let out = mat_mul(&mat_mul(&u, &d), &transpose(&v));
    out.iter().flatten().all(|x| x.is_finite()).then_some(out)
}

fn sampson(e: &M3, a: [f64; 2], b: [f64; 2]) -> f64 {
    let x1 = [a[0], a[1], 1.0];
    let x2 = [b[0], b[1], 1.0];
    let ex1 = mat_vec(e, x1);
    let etx2 = mat_vec(&transpose(e), x2);
    let num = x2[0] * ex1[0] + x2[1] * ex1[1] + x2[2] * ex1[2];
    num * num / (ex1[0] * ex1[0] + ex1[1] * ex1[1] + etx2[0] * etx2[0] + etx2[1] * etx2[1]).max(1e-18)
}

fn triangulate(views: &[(Pose, [f64; 2])]) -> V3d {
    let rows: Vec<Vec<f64>> = views
        .iter()
        .flat_map(|(p, x)| {
            let row = |k: usize| [p.r[k][0], p.r[k][1], p.r[k][2], p.t[k]];
            let (r0, r1, r2) = (row(0), row(1), row(2));
            [(0..4).map(|i| x[0] * r2[i] - r0[i]).collect::<Vec<f64>>(), (0..4).map(|i| x[1] * r2[i] - r1[i]).collect()]
        })
        .collect();
    let h = null_vector(&rows, 4);
    let w = if h[3].abs() < 1e-12 { 1e-12 } else { h[3] };
    [h[0] / w, h[1] / w, h[2] / w]
}

/// R and t of the second camera relative to the first from an essential matrix, chosen so that most points lie in
/// front of both cameras.
fn decompose(e: &M3, inliers: &[([f64; 2], [f64; 2])]) -> Option<(M3, V3d)> {
    let (mut u, _, mut v) = svd3(e);
    if det(&u) < 0.0 {
        for row in u.iter_mut() {
            row[2] = -row[2];
        }
    }
    if det(&v) < 0.0 {
        for row in v.iter_mut() {
            row[2] = -row[2];
        }
    }
    let w = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let r1 = mat_mul(&mat_mul(&u, &w), &transpose(&v));
    let r2 = mat_mul(&mat_mul(&u, &transpose(&w)), &transpose(&v));
    let t = [u[0][2], u[1][2], u[2][2]];
    let first = Pose { r: identity(), t: [0.0; 3] };
    let mut best: Option<(usize, M3, V3d)> = None;
    for (r, t) in [(r1, t), (r1, scale3(t, -1.0)), (r2, t), (r2, scale3(t, -1.0))] {
        let second = Pose { r, t };
        let front = inliers
            .iter()
            .take(200)
            .filter(|(a, b)| {
                let p = triangulate(&[(first, *a), (second, *b)]);
                first.depth(p) > 0.0 && second.depth(p) > 0.0
            })
            .count();
        if best.as_ref().is_none_or(|b| front > b.0) {
            best = Some((front, r, t));
        }
    }
    best.filter(|b| b.0 * 2 > inliers.len().min(200)).map(|b| (b.1, b.2))
}

fn relative_pose(points: &[([f64; 2], [f64; 2])], threshold: f64) -> Option<(M3, V3d, Vec<bool>)> {
    if points.len() < MIN_INLIERS {
        return None;
    }
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15 ^ points.len() as u64;
    let mut pick = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % points.len() as u64) as usize
    };
    let mut best: (usize, Option<M3>) = (0, None);
    for _ in 0..RANSAC_ROUNDS {
        let mut sample = Vec::with_capacity(8);
        while sample.len() < 8 {
            let i = pick();
            if !sample.contains(&i) {
                sample.push(i);
            }
        }
        let chosen: Vec<_> = sample.iter().map(|i| points[*i]).collect();
        let Some(e) = essential_from(&chosen) else { continue };
        let count = points.iter().filter(|(a, b)| sampson(&e, *a, *b) < threshold * threshold).count();
        if count > best.0 {
            best = (count, Some(e));
        }
    }
    let e = best.1?;
    let mask: Vec<bool> = points.iter().map(|(a, b)| sampson(&e, *a, *b) < threshold * threshold).collect();
    let inliers: Vec<_> = points.iter().zip(&mask).filter(|(_, m)| **m).map(|(p, _)| *p).collect();
    if inliers.len() < MIN_INLIERS {
        return None;
    }
    // Refit on every inlier.
    let e = essential_from(&inliers).unwrap_or(e);
    let (r, t) = decompose(&e, &inliers)?;
    Some((r, t, mask))
}

/// ---------------------------------------------------------------------------------------------------------------
/// The built-in route
struct View {
    rgb: image::RgbImage,
    features: Vec<Feature>,
    camera: Camera,
}

fn load(path: &Path) -> Result<image::RgbImage> {
    let img = image::open(path).with_context(|| format!("could not read {}", path.display()))?;
    let (w, h) = (img.width(), img.height());
    let scale = (MAX_SIDE as f32 / w.max(h) as f32).min(1.0);
    let img = if scale < 1.0 {
        img.resize((w as f32 * scale) as u32, (h as f32 * scale) as u32, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Ok(img.to_rgb8())
}

/// Union-find over (image, feature) observations joined by matches: each set is one 3D point seen in many photos.
fn tracks(pairs: &[Pair], offsets: &[usize], total: usize) -> Vec<Vec<(usize, usize)>> {
    let mut parent: Vec<usize> = (0..total).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for (a, b, matches) in pairs {
        for (i, j) in matches {
            let (x, y) = (find(&mut parent, offsets[*a] + i), find(&mut parent, offsets[*b] + j));
            if x != y {
                parent[x] = y;
            }
        }
    }
    let mut groups: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for image in 0..offsets.len() - 1 {
        for f in 0..offsets[image + 1] - offsets[image] {
            let root = find(&mut parent, offsets[image] + f);
            groups.entry(root).or_default().push((image, f));
        }
    }
    groups
        .into_values()
        // A track that sees the same photo twice joined two different points; drop it.
        .filter(|g| g.len() >= 2)
        .filter(|g| {
            let mut seen: Vec<usize> = g.iter().map(|(i, _)| *i).collect();
            seen.sort_unstable();
            seen.windows(2).all(|w| w[0] != w[1])
        })
        .collect()
}

pub struct Cloud {
    pub points: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub posed: usize,
    pub notes: Vec<String>,
}

pub fn reconstruct(paths: &[PathBuf], focal_factor: f64) -> Result<Cloud> {
    ensure!(paths.len() >= 3, "use at least 3 photos (20 to 60 taken while walking around the object work best)");
    ensure!(paths.len() <= MAX_IMAGES, "use at most {MAX_IMAGES} photos");
    let views: Vec<View> = paths
        .par_iter()
        .map(|p| -> Result<View> {
            let rgb = load(p)?;
            let (w, h) = (rgb.width() as f64, rgb.height() as f64);
            let features = detect(&rgb);
            Ok(View { camera: Camera { f: focal_factor * w.max(h), cx: w / 2.0, cy: h / 2.0 }, features, rgb })
        })
        .collect::<Result<_>>()?;
    let mut notes = Vec::new();
    // Neighbours along the sequence, and one step further for robustness.
    let wanted: Vec<(usize, usize)> =
        (0..views.len()).flat_map(|i| [(i, i + 1), (i, i + 2)]).filter(|(_, j)| *j < views.len()).collect();
    let matched: Vec<Pair> =
        wanted.par_iter().map(|&(a, b)| (a, b, match_features(&views[a].features, &views[b].features))).collect();

    // Chain poses: each photo against the last one that was placed.
    let mut poses: Vec<Option<Pose>> = vec![None; views.len()];
    poses[0] = Some(Pose { r: identity(), t: [0.0; 3] });
    let mut last = 0usize;
    let mut world: HashMap<(usize, usize), V3d> = HashMap::new();
    for k in 1..views.len() {
        let Some((from, _, m)) = matched
            .iter()
            .find(|(a, b, _)| *a == last && *b == k)
            .or_else(|| matched.iter().find(|(a, b, _)| *b == k && poses[*a].is_some()))
        else {
            notes.push(format!("photo {} shares too little with the one before it and was skipped", k + 1));
            continue;
        };
        let from = *from;
        let (ca, cb) = (views[from].camera, views[k].camera);
        let pts: Vec<([f64; 2], [f64; 2])> = m
            .iter()
            .map(|(i, j)| {
                (
                    ca.normalise(views[from].features[*i].x, views[from].features[*i].y),
                    cb.normalise(views[k].features[*j].x, views[k].features[*j].y),
                )
            })
            .collect();
        let Some((r_rel, t_rel, mask)) = relative_pose(&pts, 2.0 / cb.f) else {
            notes.push(format!("photo {} could not be placed (too few consistent matches)", k + 1));
            continue;
        };
        let prev = poses[from].expect("placed");
        // Scale: depths of points already in the world, seen from `from`, against the same points triangulated with a
        // unit baseline.
        let unit = Pose { r: r_rel, t: t_rel };
        let local_first = Pose { r: identity(), t: [0.0; 3] };
        let mut ratios: Vec<f64> = m
            .iter()
            .zip(&mask)
            .filter(|(_, ok)| **ok)
            .filter_map(|((i, j), _)| {
                let known = world.get(&(from, *i))?;
                let local = triangulate(&[
                    (local_first, ca.normalise(views[from].features[*i].x, views[from].features[*i].y)),
                    (unit, cb.normalise(views[k].features[*j].x, views[k].features[*j].y)),
                ]);
                let (dw, dl) = (prev.depth(*known), local_first.depth(local));
                (dw > 0.0 && dl > 1e-6).then_some(dw / dl)
            })
            .collect();
        let scale = if world.is_empty() {
            1.0
        } else if ratios.len() >= 8 {
            ratios.sort_by(f64::total_cmp);
            ratios[ratios.len() / 2]
        } else {
            notes.push(format!("photo {} shares too few points with the placed ones to fix its distance", k + 1));
            continue;
        };
        let r = mat_mul(&r_rel, &prev.r);
        let t = add3(mat_vec(&r_rel, prev.t), scale3(t_rel, scale));
        let pose = Pose { r, t };
        poses[k] = Some(pose);
        // Points of this pair, for the next scale.
        for ((i, j), ok) in m.iter().zip(&mask) {
            if !ok {
                continue;
            }
            let p = triangulate(&[
                (prev, ca.normalise(views[from].features[*i].x, views[from].features[*i].y)),
                (pose, cb.normalise(views[k].features[*j].x, views[k].features[*j].y)),
            ]);
            if prev.depth(p) > 0.0 && pose.depth(p) > 0.0 {
                world.insert((from, *i), p);
                world.insert((k, *j), p);
            }
        }
        last = k;
    }
    let posed = poses.iter().filter(|p| p.is_some()).count();
    ensure!(
        posed >= 2,
        "the photos could not be placed relative to each other; take them closer together (about 10 to 15 degrees apart) with the object filling the frame and plenty of texture"
    );

    // Every track seen by two or more placed photos.
    let mut offsets = vec![0usize];
    for v in &views {
        offsets.push(offsets.last().unwrap() + v.features.len());
    }
    let groups = tracks(&matched, &offsets, *offsets.last().unwrap());
    let built: Vec<(V3d, [f32; 3])> = groups
        .par_iter()
        .filter_map(|g| {
            let seen: Vec<(usize, Pose, [f64; 2])> = g
                .iter()
                .filter_map(|(img, f)| {
                    poses[*img].map(|p| {
                        (*img, p, views[*img].camera.normalise(views[*img].features[*f].x, views[*img].features[*f].y))
                    })
                })
                .collect();
            if seen.len() < 2 {
                return None;
            }
            let p = triangulate(&seen.iter().map(|(_, pose, x)| (*pose, *x)).collect::<Vec<_>>());
            // In front of every camera, small reprojection error, and a wide enough angle.
            for (img, pose, x) in &seen {
                let px = pose.project(p)?;
                let err = ((px[0] - x[0]).powi(2) + (px[1] - x[1]).powi(2)).sqrt() * views[*img].camera.f;
                if err > 4.0 {
                    return None;
                }
            }
            let (c0, c1) = (seen[0].1.centre(), seen[seen.len() - 1].1.centre());
            let (d0, d1) = (add3(p, scale3(c0, -1.0)), add3(p, scale3(c1, -1.0)));
            let cos = (d0[0] * d1[0] + d0[1] * d1[1] + d0[2] * d1[2]) / (norm3(d0) * norm3(d1)).max(1e-12);
            if cos > (1.5f64.to_radians()).cos() {
                return None;
            }
            let mut colour = [0.0f32; 3];
            for (img, f) in g.iter().filter(|(i, _)| poses[*i].is_some()) {
                let feat = &views[*img].features[*f];
                let px = views[*img].rgb.get_pixel(feat.x as u32, feat.y as u32);
                for k in 0..3 {
                    colour[k] += px[k] as f32 / 255.0;
                }
            }
            let n = g.iter().filter(|(i, _)| poses[*i].is_some()).count() as f32;
            Some((p, colour.map(|c| c / n)))
        })
        .collect();
    ensure!(
        built.len() >= 50,
        "only {} points could be reconstructed; use more photos with more overlap and texture",
        built.len()
    );
    // Drop far outliers: beyond three times the median distance from the median point.
    let median = |k: usize| {
        let mut v: Vec<f64> = built.iter().map(|(p, _)| p[k]).collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let centre = [median(0), median(1), median(2)];
    let mut dist: Vec<f64> = built.iter().map(|(p, _)| norm3(add3(*p, scale3(centre, -1.0)))).collect();
    dist.sort_by(f64::total_cmp);
    let limit = dist[dist.len() / 2] * 3.0;
    let kept: Vec<&(V3d, [f32; 3])> =
        built.iter().filter(|(p, _)| norm3(add3(*p, scale3(centre, -1.0))) <= limit).collect();
    // Camera coordinates (x right, y down, z forward) to glTF's (y up, z towards the viewer).
    let points = kept
        .iter()
        .map(|(p, _)| [(p[0] - centre[0]) as f32, -(p[1] - centre[1]) as f32, -(p[2] - centre[2]) as f32])
        .collect();
    let colors = kept.iter().map(|(_, c)| *c).collect();
    Ok(Cloud { points, colors, posed, notes })
}

/// ---------------------------------------------------------------------------------------------------------------
/// Output
pub fn write_ply(path: &Path, points: &[[f32; 3]], colors: &[[f32; 3]]) -> Result<()> {
    use std::io::Write;
    let mut out = Vec::new();
    write!(
        out,
        "ply\nformat ascii 1.0\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nend_header\n",
        points.len()
    )?;
    for (p, c) in points.iter().zip(colors) {
        writeln!(
            out,
            "{} {} {} {} {} {}",
            p[0],
            p[1],
            p[2],
            (c[0] * 255.0) as u8,
            (c[1] * 255.0) as u8,
            (c[2] * 255.0) as u8
        )?;
    }
    crate::config::write_atomic(path, &out)
}

/// Reads the vertices (and colours when present) of an ASCII or binary little-endian PLY, such as COLMAP's fused.ply.
pub fn read_ply(path: &Path) -> Result<Points> {
    let bytes = std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let end = bytes.windows(11).position(|w| w == b"end_header\n").context("not a PLY file")? + 11;
    let header = String::from_utf8_lossy(&bytes[..end]);
    let mut count = 0usize;
    let mut props: Vec<(String, String)> = Vec::new();
    let mut in_vertex = false;
    let mut binary = false;
    for line in header.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["format", f, ..] => binary = *f == "binary_little_endian",
            ["element", "vertex", n] => {
                count = n.parse()?;
                in_vertex = true;
            }
            ["element", ..] => in_vertex = false,
            ["property", ty, name] if in_vertex => props.push((ty.to_string(), name.to_string())),
            _ => {}
        }
    }
    ensure!(count > 0, "the PLY file has no points");
    let size = |t: &str| match t {
        "char" | "uchar" | "int8" | "uint8" => 1,
        "short" | "ushort" | "int16" | "uint16" => 2,
        "double" | "float64" => 8,
        _ => 4,
    };
    let index = |n: &str| props.iter().position(|(_, p)| p == n);
    let (ix, iy, iz) = (index("x").context("no x")?, index("y").context("no y")?, index("z").context("no z")?);
    let (ir, ig, ib) = (index("red").or(index("r")), index("green").or(index("g")), index("blue").or(index("b")));
    let mut points = Vec::with_capacity(count);
    let mut colors = Vec::with_capacity(count);
    if binary {
        let stride: usize = props.iter().map(|(t, _)| size(t)).sum();
        let offs: Vec<usize> = props
            .iter()
            .scan(0, |o, (t, _)| {
                let at = *o;
                *o += size(t);
                Some(at)
            })
            .collect();
        let read = |row: &[u8], k: usize| -> f32 {
            let o = offs[k];
            match props[k].0.as_str() {
                "uchar" | "uint8" => row[o] as f32,
                "double" | "float64" => f64::from_le_bytes(row[o..o + 8].try_into().unwrap()) as f32,
                _ => f32::from_le_bytes(row[o..o + 4].try_into().unwrap()),
            }
        };
        for row in bytes[end..].chunks_exact(stride).take(count) {
            points.push([read(row, ix), read(row, iy), read(row, iz)]);
            colors.push(match (ir, ig, ib) {
                (Some(r), Some(g), Some(b)) => [read(row, r) / 255.0, read(row, g) / 255.0, read(row, b) / 255.0],
                _ => [0.7; 3],
            });
        }
    } else {
        for line in String::from_utf8_lossy(&bytes[end..]).lines().take(count) {
            let v: Vec<f32> = line.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() < props.len() {
                continue;
            }
            points.push([v[ix], v[iy], v[iz]]);
            colors.push(match (ir, ig, ib) {
                (Some(r), Some(g), Some(b)) => [v[r] / 255.0, v[g] / 255.0, v[b] / 255.0],
                _ => [0.7; 3],
            });
        }
    }
    Ok((points, colors))
}

/// A closed, coloured mesh around the points: each point becomes a small tetrahedron sized to the point spacing, and
/// the fusion step wraps them in one watertight surface.
pub fn surface(points: &[[f32; 3]], colors: &[[f32; 3]], detail: u32) -> Result<crate::studio::Mesh> {
    ensure!(points.len() >= 20, "too few points for a surface");
    // Thin very large clouds evenly so the fusion input stays bounded.
    let step = (points.len() / 150_000).max(1);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
    let kept = points.len().div_ceil(step) as f32;
    let r = (diag / kept.cbrt() * 0.9).max(diag / 400.0);
    let mut soup = crate::studio::Soup { metallic: 0.0, roughness: 0.9, ..Default::default() };
    let offsets = [
        [0.0, r, 0.0],
        [r * 0.943, -r / 3.0, 0.0],
        [-r * 0.471, -r / 3.0, r * 0.816],
        [-r * 0.471, -r / 3.0, -r * 0.816],
    ];
    for (p, c) in points.iter().zip(colors).step_by(step) {
        let base = soup.positions.len() as u32;
        for o in offsets {
            soup.positions.push([p[0] + o[0], p[1] + o[1], p[2] + o[2]]);
            soup.colors.push(*c);
        }
        for t in [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]] {
            soup.triangles.push(t.map(|i| base + i));
        }
    }
    let mut mesh = crate::studio::fuse(&soup, detail, false)?;
    crate::studio::smooth(&mut mesh, 2);
    Ok(mesh)
}

fn glb_of(mesh: &crate::studio::Mesh) -> Result<Vec<u8>> {
    let normals = crate::studio::vertex_normals(&mesh.positions, &mesh.triangles);
    let linear: Vec<[f32; 3]> = mesh.colors.iter().map(|c| c.map(crate::studio::to_linear)).collect();
    crate::studio::write(&mesh.positions, &normals, None, Some(&linear), &mesh.triangles, None, 0.0, 0.9)
}

fn colmap() -> Option<PathBuf> {
    let name = if cfg!(windows) { "colmap.exe" } else { "colmap" };
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|p| p.join(name)).find(|p| p.is_file()))
}

/// Runs COLMAP's automatic reconstructor on a folder of photos and returns its fused dense cloud.
fn run_colmap(binary: &Path, images: &Path, work: &Path, quality: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(work)?;
    let status = std::process::Command::new(binary)
        .args(["automatic_reconstructor", "--workspace_path"])
        .arg(work)
        .arg("--image_path")
        .arg(images)
        .args(["--quality", quality, "--dense", "1"])
        .status()
        .context("COLMAP could not be started")?;
    ensure!(status.success(), "COLMAP stopped with {status}");
    let fused = work.join("dense").join("0").join("fused.ply");
    ensure!(
        fused.exists(),
        "COLMAP finished without a dense point cloud (it needs a CUDA GPU for dense stereo); the built-in route works without one"
    );
    Ok(fused)
}

pub struct Options {
    pub out: PathBuf,
    pub detail: u32,
    pub focal: f64,
    pub route: String,
    pub quality: String,
}

/// Photos (a folder or files) to `out` (.glb) with a `.ply` of the points next to it.
pub fn photos_to_model(inputs: &[PathBuf], options: &Options) -> Result<Report> {
    let mut photos: Vec<PathBuf> = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(input)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                        matches!(
                            e.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "bmp"
                        )
                    })
                })
                .collect();
            found.sort();
            photos.extend(found);
        } else {
            photos.push(input.clone());
        }
    }
    ensure!(!photos.is_empty(), "no photos were given");
    let ply = options.out.with_extension("ply");
    let want_colmap = options.route == "colmap" || (options.route == "auto" && colmap().is_some());
    let (route, points, colors, posed, mut notes) = if want_colmap {
        let binary = colmap().context("COLMAP is not installed; use --route builtin")?;
        // COLMAP wants one folder of images.
        let work = options.out.with_extension("colmap");
        let images = work.join("images");
        std::fs::create_dir_all(&images)?;
        for (i, p) in photos.iter().enumerate() {
            let name = format!("{i:04}.{}", p.extension().and_then(|e| e.to_str()).unwrap_or("jpg"));
            std::fs::copy(p, images.join(name)).with_context(|| format!("could not copy {}", p.display()))?;
        }
        match run_colmap(&binary, &images, &work, &options.quality) {
            Ok(fused) => {
                let (points, colors) = read_ply(&fused)?;
                ("colmap".to_string(), points, colors, photos.len(), Vec::new())
            }
            Err(error) if options.route == "auto" => {
                let cloud = reconstruct(&photos, options.focal)?;
                let mut notes = cloud.notes;
                notes.insert(0, format!("COLMAP did not finish ({error:#}); the built-in route was used"));
                ("builtin".to_string(), cloud.points, cloud.colors, cloud.posed, notes)
            }
            Err(error) => return Err(error),
        }
    } else {
        let cloud = reconstruct(&photos, options.focal)?;
        ("builtin".to_string(), cloud.points, cloud.colors, cloud.posed, cloud.notes)
    };
    write_ply(&ply, &points, &colors)?;
    let mesh = surface(&points, &colors, options.detail)?;
    let glb = glb_of(&mesh)?;
    if let Some(parent) = options.out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::config::write_atomic(&options.out, &glb)?;
    if posed < photos.len() {
        notes.push(format!("{posed} of {} photos were placed", photos.len()));
    }
    Ok(Report {
        route,
        images: photos.len(),
        posed,
        points: points.len(),
        triangles: mesh.triangles.len(),
        glb: options.out.clone(),
        ply: Some(ply),
        notes,
    })
}

#[derive(clap::Args, Debug)]
pub struct PhotosArgs {
    /// Photos, or folders of photos, taken around the object (20 to 60 with good overlap work best).
    #[doc = " Photos, or folders of photos, taken around the object (20 to 60 with good overlap work best)."]
    pub inputs: Vec<PathBuf>,
    #[arg(long, short)]
    pub out: PathBuf,
    /// Surface detail (48 to 320).
    #[doc = " Surface detail (48 to 320)."]
    #[arg(long, default_value_t = 160)]
    pub detail: u32,
    /// Focal length as a multiple of the longer image side (about 1.2 for phone main cameras).
    #[doc = " Focal length as a multiple of the longer image side (about 1.2 for phone main cameras)."]
    #[arg(long, default_value_t = 1.2)]
    pub focal: f64,
    /// auto (COLMAP when installed), colmap or builtin.
    #[doc = " auto (COLMAP when installed), colmap or builtin."]
    #[arg(long, default_value = "auto")]
    pub route: String,
    /// COLMAP quality: low, medium, high or extreme.
    #[doc = " COLMAP quality: low, medium, high or extreme."]
    #[arg(long, default_value = "medium")]
    pub quality: String,
}

pub fn handle(args: PhotosArgs) -> Result<()> {
    if !matches!(args.route.as_str(), "auto" | "colmap" | "builtin") {
        bail!("route is auto, colmap or builtin");
    }
    let report = photos_to_model(
        &args.inputs,
        &Options { out: args.out, detail: args.detail, focal: args.focal, route: args.route, quality: args.quality },
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rot_y(a: f64) -> M3 {
        let (s, c) = a.sin_cos();
        [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
    }

    #[test]
    fn eigen_and_svd_reconstruct_their_matrix() {
        let a = [[4.0, 1.0, 2.0], [0.5, 3.0, -1.0], [2.0, 0.0, 5.0]];
        let (u, s, v) = svd3(&a);
        let d = [[s[0], 0.0, 0.0], [0.0, s[1], 0.0], [0.0, 0.0, s[2]]];
        let back = mat_mul(&mat_mul(&u, &d), &transpose(&v));
        for i in 0..3 {
            for j in 0..3 {
                assert!((back[i][j] - a[i][j]).abs() < 1e-8, "{back:?}");
            }
        }
        assert!(s[0] >= s[1] && s[1] >= s[2]);
    }

    #[test]
    fn recovers_a_relative_pose_and_triangulates() {
        // Points in front of two cameras; the second turned 10 degrees and moved sideways.
        let r = rot_y(10f64.to_radians());
        let t = [-0.5, 0.05, 0.02];
        let first = Pose { r: identity(), t: [0.0; 3] };
        let second = Pose { r, t };
        let mut pts = Vec::new();
        let mut world = Vec::new();
        for i in 0..80 {
            let f = i as f64;
            let p = [(f * 0.37).sin() * 1.5, (f * 0.53).cos() * 1.0, 4.0 + (f * 0.29).sin()];
            pts.push((first.project(p).unwrap(), second.project(p).unwrap()));
            world.push(p);
        }
        let (r_est, t_est, mask) = relative_pose(&pts, 1e-3).expect("a pose");
        assert!(mask.iter().all(|m| *m));
        for i in 0..3 {
            for j in 0..3 {
                assert!((r_est[i][j] - r[i][j]).abs() < 1e-3, "{r_est:?}");
            }
        }
        let tn = norm3(t);
        for k in 0..3 {
            assert!((t_est[k] - t[k] / tn).abs() < 1e-3, "{t_est:?}");
        }
        let p = triangulate(&[(first, pts[0].0), (second, pts[0].1)]);
        let p_true = world[0];
        for k in 0..3 {
            assert!((p[k] - p_true[k]).abs() < 1e-6);
        }
    }

    #[test]
    fn matches_a_shifted_copy_of_an_image() {
        let mut img = image::RgbImage::new(240, 200);
        let mut seed: u32 = 7;
        for y in 0..200 {
            for x in 0..240 {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                let block = ((x / 12) * 31 + (y / 12) * 17) % 7;
                let v = (block * 36) as u8 ^ ((seed >> 24) as u8 & 0x0f);
                img.put_pixel(x, y, image::Rgb([v, v, v]));
            }
        }
        let shifted = image::imageops::crop_imm(&img, 8, 5, 220, 180).to_image();
        let a = detect(&img);
        let b = detect(&shifted);
        assert!(a.len() > 50 && b.len() > 50, "{} {}", a.len(), b.len());
        let m = match_features(&a, &b);
        let good = m
            .iter()
            .filter(|(i, j)| ((a[*i].x - 8.0 - b[*j].x).abs() < 1.5) && ((a[*i].y - 5.0 - b[*j].y).abs() < 1.5))
            .count();
        assert!(good * 10 >= m.len() * 8 && good > 20, "{good} of {}", m.len());
    }
}
