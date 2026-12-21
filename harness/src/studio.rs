//! Finishing 3D models like a production pipeline, on this computer: parts fused into one watertight surface, smoothed,
//! remeshed to a triangle budget, unwrapped and baked.

use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub const INSTRUCTIONS: &str = "Cascade finishes 3D models the way a production pipeline does, all on this computer except texturing:\n<tool name=\"mesh_refine\">{\"model\": \"0123456789abcdef\", \"faces\": 30000, \"detail\": 160, \"symmetry\": true, \"height\": 1.8}</tool> fuses every part into one watertight surface, smooths it, rebuilds it with the given number of triangles (1000 to 200000), unwraps it and bakes its colors and fine surface detail into textures; symmetry mirrors left and right, height resizes it in meters and it stands on the ground at the origin. Use it after mesh_build and before texturing, rigging or animating; it keeps the original.\n<tool name=\"mesh_texture\">{\"model\": \"...\", \"prompt\": \"weathered bronze knight armor with leather straps and a red cloth tabard\"}</tool> paints a refined model all around with the image model: Cascade renders four views, the image model paints them together and Cascade projects the paint back onto the surface. Describe materials, colors, wear and small details.\n<tool name=\"mesh_autorig\">{\"model\": \"...\", \"kind\": \"humanoid\"}</tool> finds the joints of a humanoid (standing, facing +Z, arms down or out) or a quadruped (four legs, standing) and binds the surface, ready for presets.\nmesh_animate also takes {\"model\": \"...\", \"preset\": \"walk\"} on a model rigged by mesh_autorig; presets are idle, walk, run, jump, wave and dance for humanoids and idle, walk and run for quadruples.\nA good order is: mesh_build a clear blockout with the right proportions (sculpt blobs for bodies and creatures, parts for hard objects), mesh_refine, mesh_texture, then mesh_autorig and mesh_animate.";

pub const MAX_FACES: usize = 200_000;
const MAX_GRID: usize = 14_000_000;
const MAX_INPUT_TRIANGLES: usize = 2_000_000;
const MAX_SURFACE_TRIANGLES: usize = 4_000_000;

type V3 = [f32; 3];
type Rect = (usize, [f32; 2], [f32; 2], usize);

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}

fn normalize(a: V3) -> V3 {
    let l = length(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

fn mix3(a: V3, b: V3, c: V3, w: V3) -> V3 {
    [0, 1, 2].map(|k| a[k] * w[0] + b[k] * w[1] + c[k] * w[2])
}

pub fn to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

pub fn to_linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

#[derive(Default)]
pub struct Soup {
    pub positions: Vec<V3>,
    pub colors: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub texture_of: Vec<u32>,
    pub textures: Vec<image::RgbaImage>,
    pub metallic: f32,
    pub roughness: f32,
}

fn sample(image: &image::RgbaImage, u: f32, v: f32) -> V3 {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return [1.0; 3];
    }
    let x = (u - u.floor()) * w as f32 - 0.5;
    let y = (v - v.floor()) * h as f32 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |dx: i64, dy: i64| {
        let px = (x0 as i64 + dx).rem_euclid(w as i64) as u32;
        let py = (y0 as i64 + dy).rem_euclid(h as i64) as u32;
        let p = image.get_pixel(px, py).0;
        [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
    };
    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    [0, 1, 2].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
}

impl Soup {
    pub fn color_at(&self, t: usize, w: V3) -> V3 {
        let [i, j, k] = self.triangles[t].map(|v| v as usize);
        let mut c = mix3(self.colors[i], self.colors[j], self.colors[k], w);
        if let Some(image) = self.texture_of.get(t).and_then(|x| self.textures.get(*x as usize)) {
            let u = self.uvs[i][0] * w[0] + self.uvs[j][0] * w[1] + self.uvs[k][0] * w[2];
            let v = self.uvs[i][1] * w[0] + self.uvs[j][1] * w[1] + self.uvs[k][1] * w[2];
            let s = sample(image, u, v);
            c = [c[0] * s[0], c[1] * s[1], c[2] * s[2]];
        }
        c
    }

    fn bounds(&self) -> (V3, V3) {
        bounds(&self.positions)
    }
}

fn bounds(points: &[V3]) -> (V3, V3) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in points {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    (min, max)
}

fn closest(p: V3, a: V3, b: V3, c: V3) -> (V3, V3) {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, mul(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, mul(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, mul(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc).max(1e-30);
    let v = vb * denom;
    let w = vc * denom;
    (add(a, add(mul(ab, v), mul(ac, w))), [1.0 - v - w, v, w])
}

#[derive(Clone, Copy)]
struct Node {
    min: V3,
    max: V3,
    first: u32,
    count: u32,
    right: u32,
}

pub struct Bvh {
    nodes: Vec<Node>,
    order: Vec<u32>,
}

pub struct Hit {
    pub triangle: usize,
    pub point: V3,
    pub weights: V3,
    pub distance: f32,
}

fn box_distance(p: V3, min: V3, max: V3) -> f32 {
    let d = [0, 1, 2].map(|k| (min[k] - p[k]).max(0.0).max(p[k] - max[k]));
    dot(d, d)
}

impl Bvh {
    pub fn build(positions: &[V3], triangles: &[[u32; 3]]) -> Self {
        let boxes: Vec<(V3, V3, V3)> = triangles
            .iter()
            .map(|t| {
                let (a, b, c) = (positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]);
                let min = [0, 1, 2].map(|k| a[k].min(b[k]).min(c[k]));
                let max = [0, 1, 2].map(|k| a[k].max(b[k]).max(c[k]));
                (min, max, mul(add(min, max), 0.5))
            })
            .collect();
        let mut order: Vec<u32> = (0..triangles.len() as u32).collect();
        let mut nodes = Vec::with_capacity(triangles.len() / 3 + 1);
        if !order.is_empty() {
            let end = order.len();
            Self::node(&mut nodes, &mut order, &boxes, 0, end);
        }
        Self { nodes, order }
    }

    fn node(nodes: &mut Vec<Node>, order: &mut [u32], boxes: &[(V3, V3, V3)], start: usize, end: usize) -> usize {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut cmin = [f32::MAX; 3];
        let mut cmax = [f32::MIN; 3];
        for &t in &order[start..end] {
            let (a, b, c) = boxes[t as usize];
            for k in 0..3 {
                min[k] = min[k].min(a[k]);
                max[k] = max[k].max(b[k]);
                cmin[k] = cmin[k].min(c[k]);
                cmax[k] = cmax[k].max(c[k]);
            }
        }
        let index = nodes.len();
        if end - start <= 6 {
            nodes.push(Node { min, max, first: start as u32, count: (end - start) as u32, right: 0 });
            return index;
        }
        nodes.push(Node { min, max, first: 0, count: 0, right: 0 });
        let axis = (0..3).max_by(|a, b| (cmax[*a] - cmin[*a]).total_cmp(&(cmax[*b] - cmin[*b]))).unwrap_or(0);
        let mid = (start + end) / 2;
        order[start..end].select_nth_unstable_by(mid - start, |a, b| {
            boxes[*a as usize].2[axis].total_cmp(&boxes[*b as usize].2[axis])
        });
        Self::node(nodes, order, boxes, start, mid);
        let right = Self::node(nodes, order, boxes, mid, end);
        nodes[index].right = right as u32;
        index
    }

    pub fn closest(&self, p: V3, positions: &[V3], triangles: &[[u32; 3]], limit: f32) -> Option<Hit> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<Hit> = None;
        let mut best_d = limit * limit;
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = self.nodes[i];
            if box_distance(p, n.min, n.max) >= best_d {
                continue;
            }
            if n.count > 0 {
                for &t in &self.order[n.first as usize..(n.first + n.count) as usize] {
                    let tri = triangles[t as usize];
                    let (q, w) =
                        closest(p, positions[tri[0] as usize], positions[tri[1] as usize], positions[tri[2] as usize]);
                    let d = dot(sub(p, q), sub(p, q));
                    if d < best_d {
                        best_d = d;
                        best = Some(Hit { triangle: t as usize, point: q, weights: w, distance: d.sqrt() });
                    }
                }
                continue;
            }
            let (l, r) = (i + 1, n.right as usize);
            let dl = box_distance(p, self.nodes[l].min, self.nodes[l].max);
            let dr = box_distance(p, self.nodes[r].min, self.nodes[r].max);
            if dl < dr {
                stack.push(r);
                stack.push(l);
            } else {
                stack.push(l);
                stack.push(r);
            }
        }
        best
    }
}

#[derive(Clone, Default)]
pub struct Mesh {
    pub positions: Vec<V3>,
    pub colors: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

fn weld(positions: &[V3], triangles: &[[u32; 3]]) -> (Vec<V3>, Vec<[u32; 3]>, Vec<u32>) {
    let (min, max) = bounds(positions);
    let eps = (length(sub(max, min)) * 1e-6).max(1e-9);
    let mut map: HashMap<[i64; 3], u32> = HashMap::new();
    let mut remap = Vec::with_capacity(positions.len());
    let mut out = Vec::new();
    for p in positions {
        let key = p.map(|v| (v / eps).round() as i64);
        let id = *map.entry(key).or_insert_with(|| {
            out.push(*p);
            (out.len() - 1) as u32
        });
        remap.push(id);
    }
    let tris = triangles
        .iter()
        .map(|t| t.map(|v| remap[v as usize]))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    (out, tris, remap)
}

fn components(count: usize, triangles: &[[u32; 3]]) -> (Vec<u32>, Vec<bool>) {
    let mut parent: Vec<u32> = (0..count as u32).collect();
    fn find(parent: &mut [u32], mut x: u32) -> u32 {
        while parent[x as usize] != x {
            parent[x as usize] = parent[parent[x as usize] as usize];
            x = parent[x as usize];
        }
        x
    }
    for t in triangles {
        let a = find(&mut parent, t[0]);
        for &v in &t[1..] {
            let b = find(&mut parent, v);
            if a != b {
                parent[b as usize] = a;
            }
        }
    }
    let mut ids: HashMap<u32, u32> = HashMap::new();
    let comp: Vec<u32> = triangles
        .iter()
        .map(|t| {
            let root = find(&mut parent, t[0]);
            let next = ids.len() as u32;
            *ids.entry(root).or_insert(next)
        })
        .collect();
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let mut closed = vec![true; ids.len()];
    for (i, t) in triangles.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if edges.get(&(a.min(b), a.max(b))).copied() != Some(2) {
                closed[comp[i] as usize] = false;
            }
        }
    }
    (comp, closed)
}

pub fn fuse(soup: &Soup, detail: u32, symmetry: bool) -> Result<Mesh> {
    ensure!(!soup.triangles.is_empty(), "the model has no surfaces");
    ensure!(soup.triangles.len() <= MAX_INPUT_TRIANGLES, "the model has more than {MAX_INPUT_TRIANGLES} triangles");
    let (points, tris, _) = weld(&soup.positions, &soup.triangles);
    let (comp, closed) = components(points.len(), &tris);
    let (min, max) = bounds(&points);
    let longest = (0..3).map(|k| max[k] - min[k]).fold(0.0f32, f32::max).max(1e-4);
    let detail = detail.clamp(48, 320) as f32;
    let pad = 3.0;
    // A cell a little off a round fraction of the size: a flat side lying exactly on grid samples folds into
    // edges shared by four triangles, which decimation cannot touch. y and z also get an offset below; x cannot,
    // since the mirror needs samples placed evenly around the centre.
    let mut h = longest / detail * 1.0137;
    let center_x = if min[0] < 0.0 && max[0] > 0.0 { 0.0 } else { (min[0] + max[0]) / 2.0 };
    let layout = |h: f32| -> ([usize; 3], V3) {
        let (nx, ox) = if symmetry {
            let half = (center_x - min[0]).max(max[0] - center_x) + pad * h;
            let steps = (half / h).ceil() as usize;
            (2 * steps + 1, center_x - steps as f32 * h)
        } else {
            (((max[0] - min[0]) / h).ceil() as usize + 2 * pad as usize + 1, min[0] - pad * h)
        };
        let ny = ((max[1] - min[1]) / h).ceil() as usize + 2 * pad as usize + 1;
        let nz = ((max[2] - min[2]) / h).ceil() as usize + 2 * pad as usize + 1;
        ([nx, ny, nz], [ox, min[1] - pad * h + 0.0173 * h, min[2] - pad * h + 0.0291 * h])
    };
    let (mut n, mut origin) = layout(h);
    while n[0] * n[1] * n[2] > MAX_GRID {
        h *= 1.08;
        (n, origin) = layout(h);
    }
    let [nx, ny, nz] = n;
    let at =
        |i: usize, j: usize, k: usize| [origin[0] + i as f32 * h, origin[1] + j as f32 * h, origin[2] + k as f32 * h];
    let band = 1.6 * h;
    let range = |lo: f32, hi: f32, o: f32, count: usize| -> (usize, usize) {
        let a = (((lo - o) / h).floor().max(0.0)) as usize;
        let b = (((hi - o) / h).ceil().max(0.0) as usize).min(count - 1);
        (a.min(count - 1), b)
    };
    let mut per_slice: Vec<Vec<u32>> = vec![Vec::new(); nz];
    for (t, tri) in tris.iter().enumerate() {
        let zs = tri.map(|v| points[v as usize][2]);
        let (a, b) = range(zs[0].min(zs[1]).min(zs[2]) - band, zs[0].max(zs[1]).max(zs[2]) + band, origin[2], nz);
        for slice in per_slice.iter_mut().take(b + 1).skip(a) {
            slice.push(t as u32);
        }
    }
    let plane = nx * ny;
    let mut dist = vec![f32::MAX; nx * ny * nz];
    let mut thin = vec![false; nx * ny * nz];
    dist.par_chunks_mut(plane).zip(thin.par_chunks_mut(plane)).enumerate().for_each(|(k, (d, th))| {
        let z = origin[2] + k as f32 * h;
        for &t in &per_slice[k] {
            let tri = tris[t as usize];
            let (a, b, c) = (points[tri[0] as usize], points[tri[1] as usize], points[tri[2] as usize]);
            let (xa, xb) = range(a[0].min(b[0]).min(c[0]) - band, a[0].max(b[0]).max(c[0]) + band, origin[0], nx);
            let (ya, yb) = range(a[1].min(b[1]).min(c[1]) - band, a[1].max(b[1]).max(c[1]) + band, origin[1], ny);
            let open = !closed[comp[t as usize] as usize];
            for j in ya..=yb {
                for i in xa..=xb {
                    let p = [origin[0] + i as f32 * h, origin[1] + j as f32 * h, z];
                    let (q, _) = closest(p, a, b, c);
                    let e = sub(p, q);
                    let dd = dot(e, e);
                    let slot = j * nx + i;
                    if dd < d[slot] {
                        d[slot] = dd;
                    }
                    if open && dd < (0.7 * h) * (0.7 * h) {
                        th[slot] = true;
                    }
                }
            }
        }
    });
    let mut rows: Vec<Vec<(f32, u32)>> = vec![Vec::new(); ny * nz];
    for (t, tri) in tris.iter().enumerate() {
        if !closed[comp[t] as usize] {
            continue;
        }
        let (a, b, c) = (points[tri[0] as usize], points[tri[1] as usize], points[tri[2] as usize]);
        let (ya, yb) = range(a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1]), origin[1], ny);
        let (za, zb) = range(a[2].min(b[2]).min(c[2]), a[2].max(b[2]).max(c[2]), origin[2], nz);
        let area = (b[1] - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (b[2] - a[2]);
        if area.abs() < 1e-20 {
            continue;
        }
        for k in za..=zb {
            for j in ya..=yb {
                let (y, z) = (origin[1] + j as f32 * h, origin[2] + k as f32 * h);
                let w0 = ((b[1] - y) * (c[2] - z) - (c[1] - y) * (b[2] - z)) / area;
                let w1 = ((c[1] - y) * (a[2] - z) - (a[1] - y) * (c[2] - z)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                rows[k * ny + j].push((a[0] * w0 + b[0] * w1 + c[0] * w2, comp[t]));
            }
        }
    }
    let mut inside = vec![false; nx * ny * nz];
    inside.par_chunks_mut(nx).zip(rows.par_iter_mut()).for_each(|(line, hits)| {
        hits.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0)));
        let mut s = 0;
        while s < hits.len() {
            let mut e = s;
            while e < hits.len() && hits[e].1 == hits[s].1 {
                e += 1;
            }
            if (e - s) % 2 == 0 {
                for pair in hits[s..e].chunks(2) {
                    let (x0, x1) = (pair[0].0, pair[1].0);
                    let from = ((x0 - origin[0]) / h).ceil().max(0.0) as usize;
                    let to = ((x1 - origin[0]) / h).floor();
                    if to < 0.0 {
                        continue;
                    }
                    for cell in line.iter_mut().take((to as usize).min(nx - 1) + 1).skip(from) {
                        *cell = true;
                    }
                }
            }
            s = e;
        }
    });
    let far = 3.0 * h;
    let mut values: Vec<f32> = (0..dist.len())
        .into_par_iter()
        .map(|i| {
            let d = if dist[i] == f32::MAX { far } else { dist[i].sqrt().min(far) };
            if inside[i] || thin[i] { -d } else { d }
        })
        .collect();
    drop(dist);
    drop(inside);
    drop(thin);
    if symmetry {
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx / 2 {
                    let a = (k * ny + j) * nx + i;
                    let b = (k * ny + j) * nx + (nx - 1 - i);
                    let v = (values[a] + values[b]) * 0.5;
                    values[a] = v;
                    values[b] = v;
                }
            }
        }
    }
    let index = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    const CORNERS: [[usize; 3]; 8] =
        [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
    const EDGES: [[usize; 2]; 12] =
        [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
    let mut cells: HashMap<usize, u32> = HashMap::new();
    let mut positions = Vec::new();
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let corner = CORNERS.map(|c| values[index(i + c[0], j + c[1], k + c[2])]);
                let below = corner.iter().filter(|v| **v < 0.0).count();
                if below == 0 || below == 8 {
                    continue;
                }
                let mut sum = [0.0; 3];
                let mut count = 0.0;
                for [a, b] in EDGES {
                    let (da, db) = (corner[a], corner[b]);
                    if (da < 0.0) == (db < 0.0) {
                        continue;
                    }
                    let t = (da / (da - db)).clamp(0.0, 1.0);
                    let pa = at(i + CORNERS[a][0], j + CORNERS[a][1], k + CORNERS[a][2]);
                    let pb = at(i + CORNERS[b][0], j + CORNERS[b][1], k + CORNERS[b][2]);
                    sum = add(sum, add(pa, mul(sub(pb, pa), t)));
                    count += 1.0;
                }
                cells.insert(index(i, j, k), positions.len() as u32);
                positions.push(mul(sum, 1.0 / count));
            }
        }
    }
    let mut triangles = Vec::new();
    for k in 1..nz - 1 {
        for j in 1..ny - 1 {
            for i in 1..nx - 1 {
                let here = values[index(i, j, k)];
                for axis in 0..3 {
                    let next = match axis {
                        0 => index(i + 1, j, k),
                        1 => index(i, j + 1, k),
                        _ => index(i, j, k + 1),
                    };
                    let there = values[next];
                    if (here < 0.0) == (there < 0.0) {
                        continue;
                    }
                    let quad = match axis {
                        0 => [index(i, j - 1, k - 1), index(i, j, k - 1), index(i, j, k), index(i, j - 1, k)],
                        1 => [index(i - 1, j, k - 1), index(i, j, k - 1), index(i, j, k), index(i - 1, j, k)],
                        _ => [index(i - 1, j - 1, k), index(i, j - 1, k), index(i, j, k), index(i - 1, j, k)],
                    };
                    let Some(v) = quad.iter().map(|c| cells.get(c).copied()).collect::<Option<Vec<u32>>>() else {
                        continue;
                    };
                    let positive = axis != 1;
                    if positive == (here < 0.0) {
                        triangles.push([v[0], v[1], v[2]]);
                        triangles.push([v[0], v[2], v[3]]);
                    } else {
                        triangles.push([v[0], v[2], v[1]]);
                        triangles.push([v[0], v[3], v[2]]);
                    }
                }
            }
        }
        ensure!(triangles.len() <= MAX_SURFACE_TRIANGLES, "the surface is too detailed; lower detail");
    }
    ensure!(
        !triangles.is_empty(),
        "the model has no closed volume to rebuild; turn fusing off to keep its surfaces as they are"
    );
    let mut mesh = Mesh { colors: vec![[1.0; 3]; positions.len()], positions, triangles };
    drop_specks(&mut mesh, 24);
    Ok(mesh)
}

fn drop_specks(mesh: &mut Mesh, smallest: usize) {
    let (comp, _) = components(mesh.positions.len(), &mesh.triangles);
    let mut sizes: HashMap<u32, usize> = HashMap::new();
    for c in &comp {
        *sizes.entry(*c).or_insert(0) += 1;
    }
    if sizes.len() <= 1 {
        return;
    }
    let biggest = sizes.values().copied().max().unwrap_or(0);
    let keep: Vec<bool> = comp.iter().map(|c| sizes[c] >= smallest.min(biggest)).collect();
    let triangles: Vec<[u32; 3]> = mesh.triangles.iter().zip(keep).filter(|(_, k)| *k).map(|(t, _)| *t).collect();
    mesh.triangles = triangles;
    compact(mesh);
}

fn compact(mesh: &mut Mesh) {
    let mut used = vec![u32::MAX; mesh.positions.len()];
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for t in mesh.triangles.iter_mut() {
        for v in t.iter_mut() {
            if used[*v as usize] == u32::MAX {
                used[*v as usize] = positions.len() as u32;
                positions.push(mesh.positions[*v as usize]);
                colors.push(mesh.colors.get(*v as usize).copied().unwrap_or([1.0; 3]));
            }
            *v = used[*v as usize];
        }
    }
    mesh.positions = positions;
    mesh.colors = colors;
}

fn neighbors(count: usize, triangles: &[[u32; 3]]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); count];
    for t in triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            out[a as usize].push(b);
            out[b as usize].push(a);
        }
    }
    for list in out.iter_mut() {
        list.sort_unstable();
        list.dedup();
    }
    out
}

pub fn smooth(mesh: &mut Mesh, rounds: usize) {
    let around = neighbors(mesh.positions.len(), &mesh.triangles);
    for _ in 0..rounds {
        for factor in [0.5f32, -0.53] {
            let next: Vec<V3> = (0..mesh.positions.len())
                .into_par_iter()
                .map(|i| {
                    let list = &around[i];
                    if list.is_empty() {
                        return mesh.positions[i];
                    }
                    let mut sum = [0.0; 3];
                    for &n in list {
                        sum = add(sum, mesh.positions[n as usize]);
                    }
                    let average = mul(sum, 1.0 / list.len() as f32);
                    add(mesh.positions[i], mul(sub(average, mesh.positions[i]), factor))
                })
                .collect();
            mesh.positions = next;
        }
    }
}

#[derive(Clone, Copy)]
struct Quadric([f64; 10]);

impl Quadric {
    fn plane(n: [f64; 3], d: f64, w: f64) -> Self {
        let [a, b, c] = n;
        Self([
            a * a * w,
            a * b * w,
            a * c * w,
            a * d * w,
            b * b * w,
            b * c * w,
            b * d * w,
            c * c * w,
            c * d * w,
            d * d * w,
        ])
    }

    fn add(&mut self, o: &Quadric) {
        for k in 0..10 {
            self.0[k] += o.0[k];
        }
    }

    fn cost(&self, p: [f64; 3]) -> f64 {
        let q = &self.0;
        let [x, y, z] = p;
        q[0] * x * x
            + 2.0 * q[1] * x * y
            + 2.0 * q[2] * x * z
            + 2.0 * q[3] * x
            + q[4] * y * y
            + 2.0 * q[5] * y * z
            + 2.0 * q[6] * y
            + q[7] * z * z
            + 2.0 * q[8] * z
            + q[9]
    }

    fn optimum(&self) -> Option<[f64; 3]> {
        let q = &self.0;
        let m = [[q[0], q[1], q[2]], [q[1], q[4], q[5]], [q[2], q[5], q[7]]];
        let r = [-q[3], -q[6], -q[8]];
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        if det.abs() < 1e-14 {
            return None;
        }
        let solve = |col: usize| {
            let mut a = m;
            for row in 0..3 {
                a[row][col] = r[row];
            }
            (a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
                + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]))
                / det
        };
        Some([solve(0), solve(1), solve(2)])
    }
}

struct Candidate {
    cost: f64,
    a: u32,
    b: u32,
    va: u32,
    vb: u32,
    at: [f64; 3],
}

impl PartialEq for Candidate {
    fn eq(&self, o: &Self) -> bool {
        self.cost == o.cost
    }
}

impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Candidate {
    fn cmp(&self, o: &Self) -> Ordering {
        o.cost.total_cmp(&self.cost)
    }
}

pub fn decimate(mesh: &mut Mesh, target: usize) {
    if mesh.triangles.len() <= target {
        return;
    }
    let count = mesh.positions.len();
    let mut pos: Vec<[f64; 3]> = mesh.positions.iter().map(|p| p.map(|v| v as f64)).collect();
    let mut quadrics = vec![Quadric([0.0; 10]); count];
    let mut faces = mesh.triangles.clone();
    let mut alive = vec![true; faces.len()];
    let mut incident: Vec<Vec<u32>> = vec![Vec::new(); count];
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for (f, t) in faces.iter().enumerate() {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l > 0.0 {
            let n = [n[0] / l, n[1] / l, n[2] / l];
            let d = -(n[0] * a[0] + n[1] * a[1] + n[2] * a[2]);
            let q = Quadric::plane(n, d, l * 0.5);
            for &v in t {
                quadrics[v as usize].add(&q);
            }
        }
        for &v in t {
            incident[v as usize].push(f as u32);
        }
        for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((x.min(y), x.max(y))).or_insert(0) += 1;
        }
    }
    let mut locked = vec![false; count];
    for ((a, b), n) in &edges {
        if *n != 2 {
            locked[*a as usize] = true;
            locked[*b as usize] = true;
        }
    }
    let mut version = vec![0u32; count];
    let mut gone = vec![false; count];
    let plan = |a: u32, b: u32, pos: &[[f64; 3]], quadrics: &[Quadric], locked: &[bool]| -> Option<(f64, [f64; 3])> {
        if locked[a as usize] && locked[b as usize] {
            return None;
        }
        let mut q = quadrics[a as usize];
        q.add(&quadrics[b as usize]);
        let (pa, pb) = (pos[a as usize], pos[b as usize]);
        if locked[a as usize] {
            return Some((q.cost(pa), pa));
        }
        if locked[b as usize] {
            return Some((q.cost(pb), pb));
        }
        let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0, (pa[2] + pb[2]) / 2.0];
        let span = ((pa[0] - pb[0]).powi(2) + (pa[1] - pb[1]).powi(2) + (pa[2] - pb[2]).powi(2)).sqrt();
        let mut options = vec![pa, pb, mid];
        if let Some(o) = q.optimum() {
            let off = ((o[0] - mid[0]).powi(2) + (o[1] - mid[1]).powi(2) + (o[2] - mid[2]).powi(2)).sqrt();
            if off <= span * 1.5 {
                options.push(o);
            }
        }
        options.into_iter().map(|p| (q.cost(p).max(0.0), p)).min_by(|x, y| x.0.total_cmp(&y.0))
    };
    let mut heap = BinaryHeap::with_capacity(edges.len());
    for (a, b) in edges.keys() {
        if let Some((cost, at)) = plan(*a, *b, &pos, &quadrics, &locked) {
            heap.push(Candidate { cost, a: *a, b: *b, va: 0, vb: 0, at });
        }
    }
    let mut live = faces.len();
    let normal = |t: [u32; 3], pos: &[[f64; 3]], replace: u32, with: [f64; 3]| -> [f64; 3] {
        let p = t.map(|v| if v == replace { with } else { pos[v as usize] });
        let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
    };
    let ring = |v: u32, faces: &[[u32; 3]], alive: &[bool], incident: &[Vec<u32>]| -> HashSet<u32> {
        let mut set = HashSet::new();
        for &f in &incident[v as usize] {
            if alive[f as usize] {
                for &x in &faces[f as usize] {
                    if x != v {
                        set.insert(x);
                    }
                }
            }
        }
        set
    };
    while live > target {
        let Some(c) = heap.pop() else { break };
        let (a, b) = (c.a, c.b);
        if gone[a as usize] || gone[b as usize] || version[a as usize] != c.va || version[b as usize] != c.vb {
            continue;
        }
        let shared: Vec<u32> = incident[b as usize]
            .iter()
            .copied()
            .filter(|f| alive[*f as usize] && faces[*f as usize].contains(&a))
            .collect();
        if shared.len() != 2 {
            continue;
        }
        let ra = ring(a, &faces, &alive, &incident);
        let rb = ring(b, &faces, &alive, &incident);
        if ra.intersection(&rb).count() != 2 {
            continue;
        }
        let mut flips = false;
        for (v, other) in [(a, b), (b, a)] {
            for &f in &incident[v as usize] {
                if !alive[f as usize] || shared.contains(&f) {
                    continue;
                }
                let t = faces[f as usize];
                let before = normal(t, &pos, u32::MAX, [0.0; 3]);
                let after = normal(t, &pos, v, c.at);
                let lb = (before[0] * before[0] + before[1] * before[1] + before[2] * before[2]).sqrt();
                let la = (after[0] * after[0] + after[1] * after[1] + after[2] * after[2]).sqrt();
                if la < 1e-18 || (before[0] * after[0] + before[1] * after[1] + before[2] * after[2]) < 0.25 * la * lb {
                    flips = true;
                    break;
                }
                let _ = other;
            }
            if flips {
                break;
            }
        }
        if flips {
            continue;
        }
        let (pa, pb) = (pos[a as usize], pos[b as usize]);
        let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let l2 = (ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2]).max(1e-30);
        let t = (((c.at[0] - pa[0]) * ab[0] + (c.at[1] - pa[1]) * ab[1] + (c.at[2] - pa[2]) * ab[2]) / l2)
            .clamp(0.0, 1.0) as f32;
        let (ca, cb) = (mesh.colors[a as usize], mesh.colors[b as usize]);
        mesh.colors[a as usize] = [0, 1, 2].map(|k| ca[k] * (1.0 - t) + cb[k] * t);
        pos[a as usize] = c.at;
        let qb = quadrics[b as usize];
        quadrics[a as usize].add(&qb);
        locked[a as usize] |= locked[b as usize];
        for f in &shared {
            alive[*f as usize] = false;
            live -= 1;
        }
        let moved: Vec<u32> = incident[b as usize].iter().copied().filter(|f| alive[*f as usize]).collect();
        for f in moved {
            for v in faces[f as usize].iter_mut() {
                if *v == b {
                    *v = a;
                }
            }
            incident[a as usize].push(f);
        }
        incident[a as usize].retain(|f| alive[*f as usize]);
        incident[b as usize].clear();
        gone[b as usize] = true;
        version[a as usize] += 1;
        for n in ring(a, &faces, &alive, &incident) {
            version[n as usize] += 1;
        }
        for n in ring(a, &faces, &alive, &incident) {
            if let Some((cost, at)) = plan(a, n, &pos, &quadrics, &locked) {
                heap.push(Candidate { cost, a, b: n, va: version[a as usize], vb: version[n as usize], at });
            }
            for m in ring(n, &faces, &alive, &incident) {
                if m != a
                    && let Some((cost, at)) = plan(n, m, &pos, &quadrics, &locked)
                {
                    heap.push(Candidate { cost, a: n, b: m, va: version[n as usize], vb: version[m as usize], at });
                }
            }
        }
    }
    mesh.positions = pos.iter().map(|p| p.map(|v| v as f32)).collect();
    mesh.triangles = faces.into_iter().zip(alive).filter(|(_, a)| *a).map(|(t, _)| t).collect();
    compact(mesh);
}

pub fn vertex_normals(positions: &[V3], triangles: &[[u32; 3]]) -> Vec<V3> {
    let mut out = vec![[0.0; 3]; positions.len()];
    for t in triangles {
        let p = t.map(|v| positions[v as usize]);
        let n = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        for k in 0..3 {
            let e1 = normalize(sub(p[(k + 1) % 3], p[k]));
            let e2 = normalize(sub(p[(k + 2) % 3], p[k]));
            let angle = dot(e1, e2).clamp(-1.0, 1.0).acos();
            out[t[k] as usize] = add(out[t[k] as usize], mul(n, angle));
        }
    }
    out.into_iter().map(normalize).collect()
}

pub struct Unwrapped {
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub source: Vec<u32>,
    pub charts: usize,
}

pub fn unwrap(mesh: &Mesh, size: u32) -> Unwrapped {
    let normals = vertex_normals(&mesh.positions, &mesh.triangles);
    let face_normal: Vec<V3> = mesh
        .triangles
        .iter()
        .map(|t| {
            normalize(cross(
                sub(mesh.positions[t[1] as usize], mesh.positions[t[0] as usize]),
                sub(mesh.positions[t[2] as usize], mesh.positions[t[0] as usize]),
            ))
        })
        .collect();
    let area: Vec<f32> = mesh
        .triangles
        .iter()
        .map(|t| {
            length(cross(
                sub(mesh.positions[t[1] as usize], mesh.positions[t[0] as usize]),
                sub(mesh.positions[t[2] as usize], mesh.positions[t[0] as usize]),
            )) * 0.5
        })
        .collect();
    let mut edge_faces: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (f, t) in mesh.triangles.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edge_faces.entry((a.min(b), a.max(b))).or_default().push(f as u32);
        }
    }
    let mut chart_of = vec![u32::MAX; mesh.triangles.len()];
    let mut charts: Vec<(Vec<u32>, V3)> = Vec::new();
    let mut order: Vec<usize> = (0..mesh.triangles.len()).collect();
    order.sort_by(|a, b| area[*b].total_cmp(&area[*a]));
    let limit = 0.62f32;
    for seed in order {
        if chart_of[seed] != u32::MAX {
            continue;
        }
        let id = charts.len() as u32;
        let mut members = vec![seed as u32];
        chart_of[seed] = id;
        let mut sum = mul(face_normal[seed], area[seed]);
        let mut queue = std::collections::VecDeque::from([seed as u32]);
        while let Some(f) = queue.pop_front() {
            if members.len() >= 6000 {
                break;
            }
            let axis = normalize(sum);
            let t = mesh.triangles[f as usize];
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                for &g in &edge_faces[&(a.min(b), a.max(b))] {
                    if chart_of[g as usize] != u32::MAX {
                        continue;
                    }
                    if dot(face_normal[g as usize], axis) < limit
                        || dot(face_normal[g as usize], face_normal[seed]) < 0.3
                    {
                        continue;
                    }
                    chart_of[g as usize] = id;
                    members.push(g);
                    sum = add(sum, mul(face_normal[g as usize], area[g as usize]));
                    queue.push_back(g);
                }
            }
        }
        charts.push((members, normalize(sum)));
    }
    let mut positions = Vec::new();
    let mut vertex_normal = Vec::new();
    let mut local_uv: Vec<[f32; 2]> = Vec::new();
    let mut source = Vec::new();
    let mut triangles = vec![[0u32; 3]; mesh.triangles.len()];
    let mut rects: Vec<Rect> = Vec::new();
    for (members, axis) in &charts {
        let helper = if axis[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let tangent = normalize(cross(helper, *axis));
        let bitangent = cross(*axis, tangent);
        let mut local: HashMap<u32, u32> = HashMap::new();
        let first = positions.len();
        let mut min = [f32::MAX; 2];
        let mut max = [f32::MIN; 2];
        for &f in members {
            let mut tri = [0u32; 3];
            for (k, &v) in mesh.triangles[f as usize].iter().enumerate() {
                let id = *local.entry(v).or_insert_with(|| {
                    let p = mesh.positions[v as usize];
                    let uv = [dot(p, tangent), -dot(p, bitangent)];
                    for c in 0..2 {
                        min[c] = min[c].min(uv[c]);
                        max[c] = max[c].max(uv[c]);
                    }
                    positions.push(p);
                    vertex_normal.push(normals[v as usize]);
                    local_uv.push(uv);
                    source.push(v);
                    (positions.len() - 1) as u32
                });
                tri[k] = id;
            }
            triangles[f as usize] = tri;
        }
        rects.push((first, min, max, positions.len()));
    }
    let texel = 1.0 / size.max(64) as f32;
    let gap = 3.0 * texel;
    let total: f32 = rects.iter().map(|(_, min, max, _)| (max[0] - min[0]) * (max[1] - min[1])).sum::<f32>().max(1e-12);
    let mut scale = (0.62 / total).sqrt();
    let mut order: Vec<usize> = (0..rects.len()).collect();
    order.sort_by(|a, b| (rects[*b].2[1] - rects[*b].1[1]).total_cmp(&(rects[*a].2[1] - rects[*a].1[1])));
    let mut placed = vec![[0.0f32; 2]; rects.len()];
    for _ in 0..60 {
        let (mut x, mut y, mut shelf) = (gap, gap, 0.0f32);
        let mut fits = true;
        for &r in &order {
            let (_, min, max, _) = rects[r];
            let (w, h) = ((max[0] - min[0]) * scale, (max[1] - min[1]) * scale);
            if w + 2.0 * gap > 1.0 || h + 2.0 * gap > 1.0 {
                fits = false;
                break;
            }
            if x + w + gap > 1.0 {
                x = gap;
                y += shelf + gap;
                shelf = 0.0;
            }
            if y + h + gap > 1.0 {
                fits = false;
                break;
            }
            placed[r] = [x, y];
            x += w + gap;
            shelf = shelf.max(h);
        }
        if fits {
            break;
        }
        scale *= 0.94;
    }
    let mut uvs = vec![[0.0f32; 2]; positions.len()];
    for (r, (first, min, _, end)) in rects.iter().enumerate() {
        for v in *first..*end {
            uvs[v] =
                [placed[r][0] + (local_uv[v][0] - min[0]) * scale, placed[r][1] + (local_uv[v][1] - min[1]) * scale];
        }
    }
    Unwrapped { positions, normals: vertex_normal, uvs, triangles, source, charts: charts.len() }
}

pub struct Texel {
    pub pixel: usize,
    pub triangle: usize,
    pub weights: V3,
}

pub fn texels(uvs: &[[f32; 2]], triangles: &[[u32; 3]], size: u32) -> Vec<Texel> {
    let s = size as f32;
    triangles
        .par_iter()
        .enumerate()
        .flat_map_iter(|(f, t)| {
            let q = t.map(|v| [uvs[v as usize][0] * s, uvs[v as usize][1] * s]);
            let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
            let mut out = Vec::new();
            if area.abs() < 1e-12 {
                return out.into_iter();
            }
            let x0 = q.iter().map(|p| p[0]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
            let x1 = (q.iter().map(|p| p[0]).fold(f32::MIN, f32::max).ceil() as u32).min(size - 1);
            let y0 = q.iter().map(|p| p[1]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
            let y1 = (q.iter().map(|p| p[1]).fold(f32::MIN, f32::max).ceil() as u32).min(size - 1);
            let slack = -1.2 / area.abs().sqrt().max(1.0);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((q[1][0] - px) * (q[2][1] - py) - (q[2][0] - px) * (q[1][1] - py)) / area;
                    let w1 = ((q[2][0] - px) * (q[0][1] - py) - (q[0][0] - px) * (q[2][1] - py)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < slack || w1 < slack || w2 < slack {
                        continue;
                    }
                    let w = [w0.max(0.0), w1.max(0.0), w2.max(0.0)];
                    let total = w[0] + w[1] + w[2];
                    out.push(Texel { pixel: (y * size + x) as usize, triangle: f, weights: mul(w, 1.0 / total) });
                }
            }
            out.into_iter()
        })
        .collect()
}

pub fn dilate(pixels: &mut [[f32; 3]], filled: &mut [bool], size: u32, rounds: usize) {
    let n = size as usize;
    for _ in 0..rounds {
        let before = filled.to_vec();
        let copy = pixels.to_vec();
        let mut changed = false;
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                if before[i] {
                    continue;
                }
                let mut sum = [0.0; 3];
                let mut count = 0.0;
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (xx, yy) = (x as i64 + dx, y as i64 + dy);
                    if xx < 0 || yy < 0 || xx >= n as i64 || yy >= n as i64 {
                        continue;
                    }
                    let j = yy as usize * n + xx as usize;
                    if before[j] {
                        sum = add(sum, copy[j]);
                        count += 1.0;
                    }
                }
                if count > 0.0 {
                    pixels[i] = mul(sum, 1.0 / count);
                    filled[i] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn png(pixels: &[[f32; 3]], size: u32) -> Result<Vec<u8>> {
    let raw: Vec<u8> = pixels.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    let image = image::RgbImage::from_raw(size, size, raw).context("texture size mismatch")?;
    let mut out = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

fn frame(p: [V3; 3], uv: [[f32; 2]; 3], n: V3) -> (V3, V3) {
    let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let (du1, dv1, du2, dv2) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1], uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
    let det = du1 * dv2 - du2 * dv1;
    let r = if det.abs() < 1e-20 { 1.0 } else { 1.0 / det };
    let t = mul(sub(mul(e1, dv2), mul(e2, dv1)), r);
    let bv = mul(sub(mul(e2, du1), mul(e1, du2)), r);
    let tangent = normalize(sub(t, mul(n, dot(n, t))));
    let mut up = cross(n, tangent);
    if dot(up, bv) > 0.0 {
        up = mul(up, -1.0);
    }
    (tangent, up)
}

pub struct Baked {
    pub color: Vec<u8>,
    pub normal: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
pub fn bake(
    low: &Unwrapped,
    size: u32,
    reference: &Soup,
    reference_bvh: &Bvh,
    high: &Mesh,
    high_normals: &[V3],
    high_bvh: &Bvh,
    reach: f32,
) -> Result<Baked> {
    let n = (size * size) as usize;
    let work = texels(&low.uvs, &low.triangles, size);
    let results: Vec<(usize, V3, V3)> = work
        .par_iter()
        .map(|t| {
            let tri = low.triangles[t.triangle];
            let p = mix3(
                low.positions[tri[0] as usize],
                low.positions[tri[1] as usize],
                low.positions[tri[2] as usize],
                t.weights,
            );
            let nrm = normalize(mix3(
                low.normals[tri[0] as usize],
                low.normals[tri[1] as usize],
                low.normals[tri[2] as usize],
                t.weights,
            ));
            let color = reference_bvh
                .closest(p, &reference.positions, &reference.triangles, reach * 4.0)
                .map(|h| reference.color_at(h.triangle, h.weights))
                .unwrap_or([0.7; 3]);
            let detail = high_bvh.closest(p, &high.positions, &high.triangles, reach).map(|h| {
                let ht = high.triangles[h.triangle];
                normalize(mix3(
                    high_normals[ht[0] as usize],
                    high_normals[ht[1] as usize],
                    high_normals[ht[2] as usize],
                    h.weights,
                ))
            });
            let encoded = match detail {
                Some(d) => {
                    let (tangent, up) =
                        frame(tri.map(|v| low.positions[v as usize]), tri.map(|v| low.uvs[v as usize]), nrm);
                    let mut local = [dot(d, tangent), dot(d, up), dot(d, nrm)];
                    if local[2] < 0.1 {
                        local[2] = 0.1;
                    }
                    let local = normalize(local);
                    [local[0] * 0.5 + 0.5, local[1] * 0.5 + 0.5, local[2] * 0.5 + 0.5]
                }
                None => [0.5, 0.5, 1.0],
            };
            (t.pixel, color, encoded)
        })
        .collect();
    let mut color = vec![[0.0f32; 3]; n];
    let mut normal = vec![[0.5f32, 0.5, 1.0]; n];
    let mut filled = vec![false; n];
    for (pixel, c, d) in results {
        color[pixel] = c;
        normal[pixel] = d;
        filled[pixel] = true;
    }
    let mut filled_normal = filled.clone();
    dilate(&mut color, &mut filled, size, 12);
    dilate(&mut normal, &mut filled_normal, size, 12);
    for (i, f) in filled.iter().enumerate() {
        if !f {
            color[i] = [0.5; 3];
        }
    }
    Ok(Baked { color: png(&color, size)?, normal: png(&normal, size)? })
}

#[derive(Debug, Clone, Deserialize)]
pub struct Refine {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub faces: Option<usize>,
    #[serde(default)]
    pub detail: Option<u32>,
    #[serde(default)]
    pub symmetry: bool,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default = "yes")]
    pub ground: bool,
    #[serde(default = "yes")]
    pub fuse: bool,
    #[serde(default = "yes")]
    pub bake: bool,
    #[serde(default)]
    pub texture: Option<u32>,
}

fn yes() -> bool {
    true
}

impl Default for Refine {
    fn default() -> Self {
        Self {
            model: String::new(),
            faces: None,
            detail: None,
            symmetry: false,
            height: None,
            ground: true,
            fuse: true,
            bake: true,
            texture: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub triangles_before: usize,
    pub surface_triangles: usize,
    pub triangles: usize,
    pub vertices: usize,
    pub charts: usize,
    pub texture: u32,
    pub size: V3,
}

impl Report {
    pub fn describe(&self) -> String {
        format!(
            "{} triangles and {} vertices (from {} input triangles, {} on the rebuilt surface); {} {}; size {:.2} × {:.2} × {:.2} m",
            self.triangles,
            self.vertices,
            self.triangles_before,
            self.surface_triangles,
            if self.texture > 0 {
                format!("{}×{} color and detail textures", self.texture, self.texture)
            } else {
                "vertex colors".into()
            },
            if self.charts > 0 { format!("in {} UV islands", self.charts) } else { String::new() },
            self.size[0],
            self.size[1],
            self.size[2]
        )
    }
}

pub fn refine(bytes: &[u8], request: &Refine) -> Result<(Vec<u8>, Report)> {
    let soup = crate::rigging::soup(bytes)?;
    ensure!(!soup.triangles.is_empty(), "the model has no triangle surfaces");
    let target = request.faces.unwrap_or(30_000).clamp(500, MAX_FACES);
    if let Some(height) = request.height {
        ensure!(height.is_finite() && (0.01..=1000.0).contains(&height), "height is 0.01 to 1000 meters");
    }
    let texture = request
        .texture
        .unwrap_or(if target > 60_000 { 2048 } else { 1024 })
        .clamp(256, 4096)
        .next_power_of_two()
        .min(4096);
    let reference_bvh = Bvh::build(&soup.positions, &soup.triangles);
    let (min, max) = soup.bounds();
    let longest = (0..3).map(|k| max[k] - min[k]).fold(0.0f32, f32::max).max(1e-4);
    let mut high = if request.fuse {
        let mut m = fuse(&soup, request.detail.unwrap_or(176), request.symmetry)?;
        smooth(&mut m, 3);
        m
    } else {
        let (positions, triangles, _) = weld(&soup.positions, &soup.triangles);
        Mesh { colors: vec![[1.0; 3]; positions.len()], positions, triangles }
    };
    let center_x = if min[0] < 0.0 && max[0] > 0.0 { 0.0 } else { (min[0] + max[0]) / 2.0 };
    let reach = longest * 0.05;
    let colors: Vec<V3> = high
        .positions
        .par_iter()
        .map(|p| {
            let one = |q: V3| {
                reference_bvh
                    .closest(q, &soup.positions, &soup.triangles, reach * 4.0)
                    .map(|h| soup.color_at(h.triangle, h.weights))
            };
            let here = one(*p).unwrap_or([0.7; 3]);
            if request.symmetry {
                let mirrored = one([2.0 * center_x - p[0], p[1], p[2]]).unwrap_or(here);
                mul(add(here, mirrored), 0.5)
            } else {
                here
            }
        })
        .collect();
    high.colors = colors;
    let surface_triangles = high.triangles.len();
    let high_normals = vertex_normals(&high.positions, &high.triangles);
    let mut low = high.clone();
    decimate(&mut low, target);
    ensure!(!low.triangles.is_empty(), "the simplified model lost all its triangles");
    let transform = |p: V3, lo: V3, hi: V3| -> V3 {
        let factor = match request.height {
            Some(h) if hi[1] - lo[1] > 1e-6 => h / (hi[1] - lo[1]),
            _ => 1.0,
        };
        let shift = if request.ground { [-(lo[0] + hi[0]) / 2.0, -lo[1], -(lo[2] + hi[2]) / 2.0] } else { [0.0; 3] };
        mul(add(p, shift), factor)
    };
    let (lo, hi) = bounds(&low.positions);
    let (glb, charts, used_texture) = if request.bake {
        let unwrapped = unwrap(&low, texture);
        let high_bvh = Bvh::build(&high.positions, &high.triangles);
        let baked = bake(&unwrapped, texture, &soup, &reference_bvh, &high, &high_normals, &high_bvh, reach)?;
        let placed: Vec<V3> = unwrapped.positions.iter().map(|p| transform(*p, lo, hi)).collect();
        let glb = write(
            &placed,
            &unwrapped.normals,
            Some(&unwrapped.uvs),
            None,
            &unwrapped.triangles,
            Some(&baked),
            soup.metallic,
            soup.roughness,
        )?;
        (glb, unwrapped.charts, texture)
    } else {
        let normals = vertex_normals(&low.positions, &low.triangles);
        let placed: Vec<V3> = low.positions.iter().map(|p| transform(*p, lo, hi)).collect();
        let linear: Vec<V3> = low.colors.iter().map(|c| c.map(to_linear)).collect();
        (write(&placed, &normals, None, Some(&linear), &low.triangles, None, soup.metallic, soup.roughness)?, 0, 0)
    };
    let placed_bounds = {
        let factor = match request.height {
            Some(h) if hi[1] - lo[1] > 1e-6 => h / (hi[1] - lo[1]),
            _ => 1.0,
        };
        mul(sub(hi, lo), factor)
    };
    let vertices = crate::rigging::inspect_counts(&glb).map(|c| c.0).unwrap_or(0);
    Ok((
        glb,
        Report {
            triangles_before: soup.triangles.len(),
            surface_triangles,
            triangles: low.triangles.len(),
            vertices,
            charts,
            texture: used_texture,
            size: placed_bounds,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn write(
    positions: &[V3],
    normals: &[V3],
    uvs: Option<&[[f32; 2]]>,
    colors: Option<&[V3]>,
    triangles: &[[u32; 3]],
    textures: Option<&Baked>,
    metallic: f32,
    roughness: f32,
) -> Result<Vec<u8>> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut push = |bin: &mut Vec<u8>, bytes: &[u8], target: Option<u32>| {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let mut view = json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()});
        if let Some(t) = target {
            view["target"] = t.into();
        }
        bin.extend_from_slice(bytes);
        views.push(view);
        views.len() - 1
    };
    let (min, max) = bounds(positions);
    let flat = |v: &[V3]| -> Vec<u8> { v.iter().flat_map(|p| p.iter().flat_map(|x| x.to_le_bytes())).collect() };
    let pv = push(&mut bin, &flat(positions), Some(34962));
    accessors.push(json!({"bufferView": pv, "componentType": 5126, "count": positions.len(), "type": "VEC3", "min": min, "max": max}));
    let nv = push(&mut bin, &flat(normals), Some(34962));
    accessors.push(json!({"bufferView": nv, "componentType": 5126, "count": normals.len(), "type": "VEC3"}));
    let mut attributes = json!({"POSITION": 0, "NORMAL": 1});
    if let Some(uvs) = uvs {
        let bytes: Vec<u8> = uvs.iter().flat_map(|p| p.iter().flat_map(|x| x.to_le_bytes())).collect();
        let v = push(&mut bin, &bytes, Some(34962));
        accessors.push(json!({"bufferView": v, "componentType": 5126, "count": uvs.len(), "type": "VEC2"}));
        attributes["TEXCOORD_0"] = (accessors.len() - 1).into();
    }
    if let Some(colors) = colors {
        let v = push(&mut bin, &flat(colors), Some(34962));
        accessors.push(json!({"bufferView": v, "componentType": 5126, "count": colors.len(), "type": "VEC3"}));
        attributes["COLOR_0"] = (accessors.len() - 1).into();
    }
    let indices: Vec<u8> = triangles.iter().flat_map(|t| t.iter().flat_map(|v| v.to_le_bytes())).collect();
    let iv = push(&mut bin, &indices, Some(34963));
    accessors.push(json!({"bufferView": iv, "componentType": 5125, "count": triangles.len() * 3, "type": "SCALAR"}));
    let index_accessor = accessors.len() - 1;
    let mut material = json!({"name": "surface", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": metallic.clamp(0.0, 1.0), "roughnessFactor": roughness.clamp(0.04, 1.0)}});
    let mut document = json!({
        "asset": {"version": "2.0", "generator": "Cascade studio"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "model", "mesh": 0}],
        "meshes": [{"name": "model", "primitives": [{"attributes": attributes, "indices": index_accessor, "material": 0}]}],
    });
    if let Some(t) = textures {
        let cv = push(&mut bin, &t.color, None);
        let nv = push(&mut bin, &t.normal, None);
        document["images"] = json!([{"bufferView": cv, "mimeType": "image/png", "name": "color"}, {"bufferView": nv, "mimeType": "image/png", "name": "detail"}]);
        document["samplers"] = json!([{"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071}]);
        document["textures"] = json!([{"sampler": 0, "source": 0}, {"sampler": 0, "source": 1}]);
        material["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
        material["normalTexture"] = json!({"index": 1});
    }
    document["materials"] = json!([material]);
    document["accessors"] = json!(accessors);
    document["bufferViews"] = json!(views);
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    document["buffers"] = json!([{"byteLength": bin.len()}]);
    let mut text = serde_json::to_vec(&document)?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + bin.len();
    ensure!(
        total <= crate::meshes::MAX_MODEL_BYTES,
        "the model would be larger than {} MB",
        crate::meshes::MAX_MODEL_BYTES >> 20
    );
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    Ok(out)
}

const VIEW: u32 = 512;
const VIEWS: [(V3, [usize; 2], [f32; 2]); 4] = [
    ([0.0, 0.0, 1.0], [0, 0], [1.0, 1.0]),
    ([1.0, 0.0, 0.0], [1, 0], [-1.0, 1.0]),
    ([0.0, 0.0, -1.0], [0, 1], [-1.0, 1.0]),
    ([-1.0, 0.0, 0.0], [1, 1], [1.0, 1.0]),
];

struct Camera {
    center: V3,
    scale: f32,
}

impl Camera {
    fn project(&self, view: usize, p: V3) -> (f32, f32, f32) {
        let (dir, _, flip) = VIEWS[view];
        let q = sub(p, self.center);
        let (x, depth) =
            if dir[2].abs() > 0.5 { (q[0] * flip[0], q[2] * dir[2]) } else { (q[2] * flip[0], q[0] * dir[0]) };
        (VIEW as f32 / 2.0 + x * self.scale, VIEW as f32 / 2.0 - q[1] * self.scale, depth)
    }
}

struct Depth {
    depth: Vec<f32>,
    triangle: Vec<u32>,
    weights: Vec<V3>,
}

fn camera_for(soup: &Soup) -> Camera {
    let (min, max) = soup.bounds();
    let half = (0..3).map(|k| max[k] - min[k]).fold(0.0f32, f32::max).max(1e-4) / 2.0;
    Camera { center: mul(add(min, max), 0.5), scale: VIEW as f32 * 0.46 / half }
}

fn rasterize(soup: &Soup, camera: &Camera, view: usize) -> Depth {
    let n = (VIEW * VIEW) as usize;
    let mut out = Depth { depth: vec![f32::MIN; n], triangle: vec![u32::MAX; n], weights: vec![[0.0; 3]; n] };
    for (f, t) in soup.triangles.iter().enumerate() {
        let q = t.map(|v| camera.project(view, soup.positions[v as usize]));
        let area = (q[1].0 - q[0].0) * (q[2].1 - q[0].1) - (q[2].0 - q[0].0) * (q[1].1 - q[0].1);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = q.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
        let x1 = (q.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil().max(0.0) as u32).min(VIEW - 1);
        let y0 = q.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
        let y1 = (q.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil().max(0.0) as u32).min(VIEW - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((q[1].0 - px) * (q[2].1 - py) - (q[2].0 - px) * (q[1].1 - py)) / area;
                let w1 = ((q[2].0 - px) * (q[0].1 - py) - (q[0].0 - px) * (q[2].1 - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let d = q[0].2 * w0 + q[1].2 * w1 + q[2].2 * w2;
                let i = (y * VIEW + x) as usize;
                if d > out.depth[i] {
                    out.depth[i] = d;
                    out.triangle[i] = f as u32;
                    out.weights[i] = [w0, w1, w2];
                }
            }
        }
    }
    out
}

fn single_atlas(soup: &Soup) -> Result<()> {
    ensure!(
        soup.textures.len() == 1
            && soup.texture_of.iter().all(|t| *t == 0)
            && soup.uvs.iter().all(|uv| (-0.001..=1.001).contains(&uv[0]) && (-0.001..=1.001).contains(&uv[1])),
        "texture a refined model: run mesh_refine first so the model has one texture atlas"
    );
    Ok(())
}

pub fn texture_views(bytes: &[u8]) -> Result<Vec<u8>> {
    let soup = crate::rigging::soup(bytes)?;
    single_atlas(&soup)?;
    let camera = camera_for(&soup);
    let mut grid = image::RgbImage::from_pixel(VIEW * 2, VIEW * 2, image::Rgb([255, 255, 255]));
    for (view, (dir, cell, _)) in VIEWS.iter().enumerate() {
        let depth = rasterize(&soup, &camera, view);
        let (dir, cell) = (*dir, *cell);
        for y in 0..VIEW {
            for x in 0..VIEW {
                let i = (y * VIEW + x) as usize;
                let t = depth.triangle[i];
                if t == u32::MAX {
                    continue;
                }
                let tri = soup.triangles[t as usize];
                let p = tri.map(|v| soup.positions[v as usize]);
                let n = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])));
                let light = 0.55 + 0.45 * dot(n, normalize(add(dir, [0.0, 0.6, 0.0]))).abs();
                let c = soup.color_at(t as usize, depth.weights[i]);
                grid.put_pixel(
                    cell[0] as u32 * VIEW + x,
                    cell[1] as u32 * VIEW + y,
                    image::Rgb(c.map(|v| (v * light * 255.0).clamp(0.0, 255.0) as u8)),
                );
            }
        }
    }
    let mut out = Vec::new();
    grid.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

pub fn texture_prompt(prompt: &str) -> String {
    let prompt: String = prompt.chars().filter(|c| !c.is_control()).take(900).collect();
    format!(
        "This image is a 2x2 grid of four orthographic views of the same 3D object on a white background: front (top left), right side (top right), back (bottom left) and left side (bottom right). Repaint the object's surface in all four views as: {}. Keep every outline, position, pose and proportion exactly the same, keep the white background, keep the four views consistent with each other as one object, use flat even lighting with no cast shadows and no highlights, and add no text or new objects.",
        prompt.trim()
    )
}

pub fn texture_project(bytes: &[u8], painted: &[u8]) -> Result<Vec<u8>> {
    let soup = crate::rigging::soup(bytes)?;
    single_atlas(&soup)?;
    let camera = camera_for(&soup);
    let painted = image::load_from_memory(painted).context("the image model returned an unreadable picture")?.to_rgb8();
    let painted = if painted.dimensions() != (VIEW * 2, VIEW * 2) {
        image::imageops::resize(&painted, VIEW * 2, VIEW * 2, image::imageops::FilterType::Triangle)
    } else {
        painted
    };
    let depths: Vec<Depth> = (0..4).into_par_iter().map(|v| rasterize(&soup, &camera, v)).collect();
    let old = &soup.textures[0];
    let size = old.width().max(old.height()).clamp(256, 4096);
    let old = if old.dimensions() != (size, size) {
        image::imageops::resize(old, size, size, image::imageops::FilterType::Triangle)
    } else {
        old.clone()
    };
    let (min, max) = soup.bounds();
    let tolerance = (0..3).map(|k| max[k] - min[k]).fold(0.0f32, f32::max) * 0.012 + 2.5 / camera.scale;
    let work = texels(&soup.uvs, &soup.triangles, size);
    let edge = |d: &Depth, x: i64, y: i64| -> bool {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (xx, yy) = (x + dx, y + dy);
                if xx < 0
                    || yy < 0
                    || xx >= VIEW as i64
                    || yy >= VIEW as i64
                    || d.triangle[(yy as u32 * VIEW + xx as u32) as usize] == u32::MAX
                {
                    return true;
                }
            }
        }
        false
    };
    let results: Vec<(usize, V3, f32, V3)> = work
        .par_iter()
        .map(|t| {
            let tri = soup.triangles[t.triangle];
            let p = mix3(
                soup.positions[tri[0] as usize],
                soup.positions[tri[1] as usize],
                soup.positions[tri[2] as usize],
                t.weights,
            );
            let pts = tri.map(|v| soup.positions[v as usize]);
            let n = normalize(cross(sub(pts[1], pts[0]), sub(pts[2], pts[0])));
            let mut sum = [0.0; 3];
            let mut total = 0.0;
            for (view, depth) in depths.iter().enumerate() {
                let (dir, cell, _) = VIEWS[view];
                let facing = dot(n, dir);
                if facing <= 0.08 {
                    continue;
                }
                let (x, y, d) = camera.project(view, p);
                let (xi, yi) = (x.floor() as i64, y.floor() as i64);
                if xi < 0 || yi < 0 || xi >= VIEW as i64 || yi >= VIEW as i64 {
                    continue;
                }
                let i = (yi as u32 * VIEW + xi as u32) as usize;
                if depth.triangle[i] == u32::MAX || depth.depth[i] - d > tolerance || edge(depth, xi, yi) {
                    continue;
                }
                let w = facing * facing * facing;
                let px = painted.get_pixel(cell[0] as u32 * VIEW + xi as u32, cell[1] as u32 * VIEW + yi as u32).0;
                sum = add(sum, mul([px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0], w));
                total += w;
            }
            let before = old.get_pixel((t.pixel % size as usize) as u32, (t.pixel / size as usize) as u32).0;
            let before = [before[0] as f32 / 255.0, before[1] as f32 / 255.0, before[2] as f32 / 255.0];
            (t.pixel, if total > 0.0 { mul(sum, 1.0 / total) } else { [0.0; 3] }, total, before)
        })
        .collect();
    let mut seen_new = [0.0f64; 3];
    let mut seen_old = [0.0f64; 3];
    let mut seen = 0.0f64;
    for (_, c, w, b) in &results {
        if *w > 0.15 {
            for k in 0..3 {
                seen_new[k] += c[k] as f64;
                seen_old[k] += b[k] as f64;
            }
            seen += 1.0;
        }
    }
    ensure!(seen > 0.0, "none of the painted views could be matched to the model; try again");
    let shift = [0, 1, 2].map(|k| ((seen_new[k] - seen_old[k]) / seen) as f32);
    let n = (size * size) as usize;
    let mut pixels: Vec<V3> =
        old.pixels().map(|p| [p.0[0] as f32 / 255.0, p.0[1] as f32 / 255.0, p.0[2] as f32 / 255.0]).collect();
    let mut filled = vec![false; n];
    for (pixel, c, w, b) in results {
        let fallback = [0, 1, 2].map(|k| (b[k] + shift[k]).clamp(0.0, 1.0));
        let blend = (w / 0.35).clamp(0.0, 1.0);
        pixels[pixel] = [0, 1, 2].map(|k| c[k] * blend + fallback[k] * (1.0 - blend));
        filled[pixel] = true;
    }
    dilate(&mut pixels, &mut filled, size, 12);
    crate::rigging::replace_base_texture(bytes, &png(&pixels, size)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Soup {
        let p = [
            [-0.5, 0.0, -0.5],
            [0.5, 0.0, -0.5],
            [0.5, 1.0, -0.5],
            [-0.5, 1.0, -0.5],
            [-0.5, 0.0, 0.5],
            [0.5, 0.0, 0.5],
            [0.5, 1.0, 0.5],
            [-0.5, 1.0, 0.5],
        ];
        let t = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        Soup {
            positions: p.to_vec(),
            colors: vec![[0.8, 0.2, 0.2]; 8],
            uvs: vec![[0.0; 2]; 8],
            triangles: t.to_vec(),
            texture_of: vec![u32::MAX; 12],
            textures: Vec::new(),
            metallic: 0.0,
            roughness: 0.6,
        }
    }

    #[test]
    fn fuses_decimates_and_unwraps_a_closed_shape() {
        let soup = cube();
        let mut mesh = fuse(&soup, 48, true).unwrap();
        let (min, max) = bounds(&mesh.positions);
        assert!((max[1] - min[1] - 1.0).abs() < 0.08 && (max[0] + min[0]).abs() < 0.02);
        smooth(&mut mesh, 2);
        let before = mesh.triangles.len();
        decimate(&mut mesh, 600);
        eprintln!("decimate: {before} -> {}", mesh.triangles.len());
        assert!(mesh.triangles.len() <= 620 && mesh.triangles.len() < before);
        let u = unwrap(&mesh, 256);
        assert!(u.uvs.iter().all(|uv| (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1])));
        let bvh = Bvh::build(&soup.positions, &soup.triangles);
        let hit = bvh.closest([0.0, 0.5, 0.9], &soup.positions, &soup.triangles, 10.0).unwrap();
        assert!((hit.distance - 0.4).abs() < 1e-4);
    }
}
