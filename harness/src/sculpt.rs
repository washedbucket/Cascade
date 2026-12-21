//! Sculpted shapes: smooth surfaces from blobs and from subdivided cages, with colors, meshed for the 3D tools.

use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use std::collections::HashMap;

pub const MAX_BLOBS: usize = 96;
pub const MAX_CAGE_POINTS: usize = 4096;
pub const MAX_CAGE_FACES: usize = 4096;
const MAX_SAMPLES: usize = 2_400_000;
const MAX_EXTENT: f32 = 10_000.0;

#[derive(Debug, Clone, Deserialize)]
pub struct Blob {
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub position: Option<[f32; 3]>,
    #[serde(default)]
    pub rotation: Option<[f32; 3]>,
    #[serde(default)]
    pub radius: Option<f32>,
    #[serde(default)]
    pub radius_to: Option<f32>,
    #[serde(default)]
    pub size: Option<[f32; 3]>,
    #[serde(default)]
    pub from: Option<[f32; 3]>,
    #[serde(default)]
    pub to: Option<[f32; 3]>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub tube: Option<f32>,
    #[serde(default)]
    pub round: Option<f32>,
    #[serde(default)]
    pub blend: Option<f32>,
    #[serde(default)]
    pub subtract: bool,
    #[serde(default)]
    pub color: Option<String>,
}

pub type Tint<'a> = &'a dyn Fn(Option<&str>) -> Result<Option<[f32; 3]>>;

pub struct Surface {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Copy)]
enum Kind {
    Sphere(f32),
    Ellipsoid([f32; 3]),
    Box([f32; 3], f32),
    Capsule([f32; 3], [f32; 3], f32, f32),
    Cylinder(f32, f32, f32),
    Torus(f32, f32),
}

struct Prepared {
    kind: Kind,
    center: [f32; 3],
    inverse: [[f32; 3]; 3],
    blend: f32,
    subtract: bool,
    color: Option<[f32; 3]>,
    reach: [f32; 3],
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = length(v);
    if l > 1e-12 { v.map(|x| x / l) } else { [0.0, 1.0, 0.0] }
}

fn rotation(degrees: [f32; 3]) -> [[f32; 3]; 3] {
    let [rx, ry, rz] = degrees.map(|d| d.to_radians());
    let (sx, cx, sy, cy, sz, cz) = (rx.sin(), rx.cos(), ry.sin(), ry.cos(), rz.sin(), rz.cos());
    let x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    let mul = |a: [[f32; 3]; 3], b: [[f32; 3]; 3]| {
        let mut o = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                o[r][c] = (0..3).map(|k| a[r][k] * b[k][c]).sum();
            }
        }
        o
    };
    mul(z, mul(y, x))
}

fn transpose(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    [[m[0][0], m[1][0], m[2][0]], [m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]]
}

fn apply(m: &[[f32; 3]; 3], p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2])
}

fn positive(value: Option<f32>, what: &str) -> Result<f32> {
    let value = value.ok_or_else(|| anyhow::anyhow!("{what} is missing"))?;
    ensure!(value.is_finite() && value > 0.0 && value <= MAX_EXTENT, "{what} must be a positive size in meters");
    Ok(value)
}

fn finite(values: &[f32], what: &str) -> Result<()> {
    ensure!(
        values.iter().all(|v| v.is_finite() && v.abs() <= MAX_EXTENT),
        "{what} needs finite numbers within {MAX_EXTENT} m"
    );
    Ok(())
}

fn prepare(blob: &Blob, color: Tint<'_>) -> Result<Prepared> {
    let center = blob.position.unwrap_or([0.0; 3]);
    finite(&center, "blob position")?;
    let turn = blob.rotation.unwrap_or([0.0; 3]);
    finite(&turn, "blob rotation")?;
    let blend = blob.blend.unwrap_or(0.0);
    ensure!(blend.is_finite() && (0.0..=MAX_EXTENT).contains(&blend), "blend is a distance in meters");
    let shape = blob.shape.as_deref().unwrap_or("sphere").to_ascii_lowercase();
    let (kind, reach) = match shape.as_str() {
        "sphere" => {
            let r = positive(blob.radius, "sphere radius")?;
            (Kind::Sphere(r), [r; 3])
        }
        "ellipsoid" => {
            let s = blob.size.ok_or_else(|| anyhow::anyhow!("ellipsoid needs size [rx, ry, rz]"))?;
            ensure!(
                s.iter().all(|v| v.is_finite() && *v > 0.0 && *v <= MAX_EXTENT),
                "ellipsoid size must be positive radii"
            );
            let m = s[0].max(s[1]).max(s[2]);
            (Kind::Ellipsoid(s), [m; 3])
        }
        "box" => {
            let s = blob.size.ok_or_else(|| anyhow::anyhow!("box needs size [x, y, z]"))?;
            ensure!(s.iter().all(|v| v.is_finite() && *v > 0.0 && *v <= MAX_EXTENT), "box size must be positive");
            let half = s.map(|v| v / 2.0);
            let round = blob.round.unwrap_or(0.0).clamp(0.0, half[0].min(half[1]).min(half[2]));
            (Kind::Box(half, round), [length(half); 3])
        }
        "capsule" | "limb" => {
            let (a, b) = match (blob.from, blob.to) {
                (Some(a), Some(b)) => (a, b),
                _ => {
                    let h = positive(blob.height, "capsule height (or from and to)")? / 2.0;
                    ([0.0, -h, 0.0], [0.0, h, 0.0])
                }
            };
            finite(&a, "capsule from")?;
            finite(&b, "capsule to")?;
            let r1 = positive(blob.radius, "capsule radius")?;
            let r2 = match blob.radius_to {
                Some(r) => positive(Some(r), "radius_to")?,
                None => r1,
            };
            let reach = [0, 1, 2].map(|k| a[k].abs().max(b[k].abs()) + r1.max(r2));
            (Kind::Capsule(a, b, r1, r2), reach)
        }
        "cylinder" => {
            let r = positive(blob.radius, "cylinder radius")?;
            let h = positive(blob.height, "cylinder height")? / 2.0;
            let round = blob.round.unwrap_or(0.0).clamp(0.0, r.min(h));
            (Kind::Cylinder(r, h, round), [length([r, h, r]); 3])
        }
        "torus" => {
            let r = positive(blob.radius, "torus radius")?;
            let t = positive(blob.tube, "torus tube")?;
            (Kind::Torus(r, t), [r + t; 3])
        }
        other => bail!("unknown blob shape {other}; use sphere, ellipsoid, box, capsule, cylinder or torus"),
    };
    let turn_matrix = rotation(turn);
    let extent = reach[0].max(reach[1]).max(reach[2]);
    Ok(Prepared {
        kind,
        center,
        inverse: transpose(turn_matrix),
        blend,
        subtract: blob.subtract,
        color: color(blob.color.as_deref())?,
        reach: [extent; 3],
    })
}

fn distance(kind: Kind, p: [f32; 3]) -> f32 {
    match kind {
        Kind::Sphere(r) => length(p) - r,
        Kind::Ellipsoid(r) => {
            let k0 = length([p[0] / r[0], p[1] / r[1], p[2] / r[2]]);
            let k1 = length([p[0] / (r[0] * r[0]), p[1] / (r[1] * r[1]), p[2] / (r[2] * r[2])]);
            if k1 < 1e-12 { -r[0].min(r[1]).min(r[2]) } else { k0 * (k0 - 1.0) / k1 }
        }
        Kind::Box(half, round) => {
            let q = [0, 1, 2].map(|k| p[k].abs() - half[k] + round);
            length(q.map(|v| v.max(0.0))) + q[0].max(q[1]).max(q[2]).min(0.0) - round
        }
        Kind::Capsule(a, b, r1, r2) => {
            let ba = sub(b, a);
            let t = (dot(sub(p, a), ba) / dot(ba, ba).max(1e-12)).clamp(0.0, 1.0);
            length(sub(p, [a[0] + ba[0] * t, a[1] + ba[1] * t, a[2] + ba[2] * t])) - (r1 + (r2 - r1) * t)
        }
        Kind::Cylinder(r, h, round) => {
            let d = [(p[0] * p[0] + p[2] * p[2]).sqrt() - r + round, p[1].abs() - h + round];
            d[0].max(d[1]).min(0.0) + (d[0].max(0.0).powi(2) + d[1].max(0.0).powi(2)).sqrt() - round
        }
        Kind::Torus(r, t) => ((p[0] * p[0] + p[2] * p[2]).sqrt() - r).hypot(p[1]) - t,
    }
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    -smooth_min(-a, -b, k)
}

struct Field {
    blobs: Vec<Prepared>,
}

impl Field {
    fn local(&self, blob: &Prepared, p: [f32; 3]) -> f32 {
        distance(blob.kind, apply(&blob.inverse, sub(p, blob.center)))
    }

    fn value(&self, p: [f32; 3]) -> f32 {
        let mut d = f32::MAX;
        for blob in self.blobs.iter().filter(|b| !b.subtract) {
            let e = self.local(blob, p);
            d = if d == f32::MAX { e } else { smooth_min(d, e, blob.blend) };
        }
        for blob in self.blobs.iter().filter(|b| b.subtract) {
            d = smooth_max(d, -self.local(blob, p), blob.blend);
        }
        d
    }

    fn gradient(&self, p: [f32; 3], h: f32) -> [f32; 3] {
        normalize([0, 1, 2].map(|k| {
            let mut a = p;
            let mut b = p;
            a[k] += h;
            b[k] -= h;
            self.value(a) - self.value(b)
        }))
    }

    fn color(&self, p: [f32; 3], h: f32) -> [f32; 3] {
        let mut total = 0.0;
        let mut sum = [0.0; 3];
        let base: Vec<(f32, [f32; 3])> =
            self.blobs.iter().filter_map(|b| b.color.map(|c| (self.local(b, p), c))).collect();
        let nearest = base.iter().map(|(d, _)| *d).fold(f32::MAX, f32::min);
        for (d, c) in &base {
            let w = (-(d - nearest).max(0.0) / (h * 1.5)).exp();
            total += w;
            for k in 0..3 {
                sum[k] += c[k] * w;
            }
        }
        if total > 0.0 { sum.map(|v| v / total) } else { [1.0; 3] }
    }
}

pub fn sculpt(blobs: &[Blob], resolution: u32, color: Tint<'_>) -> Result<Surface> {
    ensure!(!blobs.is_empty() && blobs.len() <= MAX_BLOBS, "a sculpt has 1 to {MAX_BLOBS} blobs");
    let prepared: Vec<Prepared> = blobs.iter().map(|b| prepare(b, color)).collect::<Result<_>>()?;
    ensure!(prepared.iter().any(|b| !b.subtract), "a sculpt needs at least one blob that adds material");
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for b in prepared.iter().filter(|b| !b.subtract) {
        for k in 0..3 {
            min[k] = min[k].min(b.center[k] - b.reach[k] - b.blend);
            max[k] = max[k].max(b.center[k] + b.reach[k] + b.blend);
        }
    }
    let field = Field { blobs: prepared };
    let longest = (0..3).map(|k| max[k] - min[k]).fold(0.0f32, f32::max).max(1e-4);
    let resolution = resolution.clamp(16, 160) as f32;
    let mut h = longest / resolution;
    let dims = |h: f32| [0, 1, 2].map(|k| ((max[k] - min[k]) / h).ceil() as usize + 3);
    let mut n = dims(h);
    while n[0] * n[1] * n[2] > MAX_SAMPLES {
        h *= 1.15;
        n = dims(h);
    }
    let origin = [min[0] - h, min[1] - h, min[2] - h];
    let at =
        |i: usize, j: usize, k: usize| [origin[0] + i as f32 * h, origin[1] + j as f32 * h, origin[2] + k as f32 * h];
    let index = |i: usize, j: usize, k: usize| (k * n[1] + j) * n[0] + i;
    let mut values = vec![0.0f32; n[0] * n[1] * n[2]];
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                values[index(i, j, k)] = field.value(at(i, j, k));
            }
        }
    }
    const CORNERS: [[usize; 3]; 8] =
        [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
    const EDGES: [[usize; 2]; 12] =
        [[0, 1], [2, 3], [4, 5], [6, 7], [0, 2], [1, 3], [4, 6], [5, 7], [0, 4], [1, 5], [2, 6], [3, 7]];
    let mut cells: HashMap<usize, u32> = HashMap::new();
    let mut positions = Vec::new();
    for k in 0..n[2] - 1 {
        for j in 0..n[1] - 1 {
            for i in 0..n[0] - 1 {
                let corner = CORNERS.map(|c| values[index(i + c[0], j + c[1], k + c[2])]);
                let inside = corner.iter().filter(|v| **v < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let mut sum = [0.0; 3];
                let mut count = 0.0;
                for [a, b] in EDGES {
                    let (da, db) = (corner[a], corner[b]);
                    if (da < 0.0) == (db < 0.0) {
                        continue;
                    }
                    let t = da / (da - db);
                    let pa = at(i + CORNERS[a][0], j + CORNERS[a][1], k + CORNERS[a][2]);
                    let pb = at(i + CORNERS[b][0], j + CORNERS[b][1], k + CORNERS[b][2]);
                    for c in 0..3 {
                        sum[c] += pa[c] + (pb[c] - pa[c]) * t;
                    }
                    count += 1.0;
                }
                cells.insert(index(i, j, k), positions.len() as u32);
                positions.push(sum.map(|v| v / count));
            }
        }
    }
    let mut indices = Vec::new();
    for k in 1..n[2] - 1 {
        for j in 1..n[1] - 1 {
            for i in 1..n[0] - 1 {
                let here = values[index(i, j, k)];
                for axis in 0..3 {
                    let (ni, nj, nk) = match axis {
                        0 => (i + 1, j, k),
                        1 => (i, j + 1, k),
                        _ => (i, j, k + 1),
                    };
                    if ni >= n[0] || nj >= n[1] || nk >= n[2] {
                        continue;
                    }
                    let there = values[index(ni, nj, nk)];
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
                    indices.extend([v[0], v[1], v[2], v[0], v[2], v[3]]);
                }
            }
        }
    }
    ensure!(!indices.is_empty(), "the sculpt has no surface; check that the blobs overlap and are not all subtracted");
    let normals: Vec<[f32; 3]> = positions.iter().map(|p| field.gradient(*p, h * 0.5)).collect();
    let colors: Vec<[f32; 3]> = if field.blobs.iter().any(|b| b.color.is_some()) {
        positions.iter().map(|p| field.color(*p, h)).collect()
    } else {
        Vec::new()
    };
    Ok(Surface { positions, normals, colors, indices })
}

pub fn cage(points: &[[f32; 3]], faces: &[Vec<u32>], levels: u32, smooth: bool) -> Result<Surface> {
    ensure!(points.len() >= 3 && points.len() <= MAX_CAGE_POINTS, "a mesh has 3 to {MAX_CAGE_POINTS} vertices");
    ensure!(!faces.is_empty() && faces.len() <= MAX_CAGE_FACES, "a mesh has 1 to {MAX_CAGE_FACES} faces");
    finite(&points.concat(), "mesh vertices")?;
    for face in faces {
        ensure!((3..=16).contains(&face.len()), "each face lists 3 to 16 vertex indices");
        ensure!(face.iter().all(|i| (*i as usize) < points.len()), "a face points at a vertex that does not exist");
    }
    ensure!(levels <= 4, "subdivide is 0 to 4");
    let mut positions: Vec<[f32; 3]> = points.to_vec();
    let mut polygons: Vec<Vec<u32>> = faces.to_vec();
    for _ in 0..levels {
        let (p, f) = catmull_clark(&positions, &polygons);
        ensure!(f.len() <= 400_000, "subdividing this mesh that many times makes too many faces");
        positions = p;
        polygons = f;
    }
    let mut triangles = Vec::new();
    for face in &polygons {
        for t in 1..face.len() - 1 {
            triangles.extend([face[0], face[t], face[t + 1]]);
        }
    }
    let face_normal = |a: usize, b: usize, c: usize, p: &[[f32; 3]]| {
        let u = sub(p[b], p[a]);
        let v = sub(p[c], p[a]);
        [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
    };
    if smooth || levels > 0 {
        let mut normals = vec![[0.0f32; 3]; positions.len()];
        for t in triangles.chunks(3) {
            let n = face_normal(t[0] as usize, t[1] as usize, t[2] as usize, &positions);
            for v in t {
                for k in 0..3 {
                    normals[*v as usize][k] += n[k];
                }
            }
        }
        let normals = normals.into_iter().map(normalize).collect();
        return Ok(Surface { positions, normals, colors: Vec::new(), indices: triangles });
    }
    let mut out = Surface { positions: Vec::new(), normals: Vec::new(), colors: Vec::new(), indices: Vec::new() };
    for t in triangles.chunks(3) {
        let n = normalize(face_normal(t[0] as usize, t[1] as usize, t[2] as usize, &positions));
        for v in t {
            out.indices.push(out.positions.len() as u32);
            out.positions.push(positions[*v as usize]);
            out.normals.push(n);
        }
    }
    Ok(out)
}

fn catmull_clark(points: &[[f32; 3]], faces: &[Vec<u32>]) -> (Vec<[f32; 3]>, Vec<Vec<u32>>) {
    let face_points: Vec<[f32; 3]> = faces
        .iter()
        .map(|f| {
            let mut s = [0.0; 3];
            for v in f {
                for k in 0..3 {
                    s[k] += points[*v as usize][k];
                }
            }
            s.map(|x| x / f.len() as f32)
        })
        .collect();
    let mut edges: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (fi, f) in faces.iter().enumerate() {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            edges.entry((a.min(b), a.max(b))).or_default().push(fi);
        }
    }
    let mut out = points.to_vec();
    let mut edge_index: HashMap<(u32, u32), u32> = HashMap::new();
    let mut keys: Vec<&(u32, u32)> = edges.keys().collect();
    keys.sort();
    for key in keys {
        let adjacent = &edges[key];
        let (a, b) = (points[key.0 as usize], points[key.1 as usize]);
        let p = if adjacent.len() == 2 {
            let (f0, f1) = (face_points[adjacent[0]], face_points[adjacent[1]]);
            [0, 1, 2].map(|k| (a[k] + b[k] + f0[k] + f1[k]) / 4.0)
        } else {
            [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0)
        };
        edge_index.insert(*key, out.len() as u32);
        out.push(p);
    }
    let face_start = out.len() as u32;
    out.extend(face_points.iter().copied());
    let mut incident_faces: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    let mut incident_edges: Vec<Vec<(u32, u32)>> = vec![Vec::new(); points.len()];
    for (fi, f) in faces.iter().enumerate() {
        for v in f {
            incident_faces[*v as usize].push(fi);
        }
    }
    for key in edges.keys() {
        incident_edges[key.0 as usize].push(*key);
        incident_edges[key.1 as usize].push(*key);
    }
    for v in 0..points.len() {
        let p = points[v];
        let boundary: Vec<&(u32, u32)> = incident_edges[v].iter().filter(|e| edges[*e].len() == 1).collect();
        if !boundary.is_empty() {
            if boundary.len() == 2 {
                let other =
                    |e: &(u32, u32)| if e.0 as usize == v { points[e.1 as usize] } else { points[e.0 as usize] };
                let (a, b) = (other(boundary[0]), other(boundary[1]));
                out[v] = [0, 1, 2].map(|k| p[k] * 0.75 + (a[k] + b[k]) * 0.125);
            }
            continue;
        }
        let n = incident_edges[v].len() as f32;
        if n < 3.0 || incident_faces[v].is_empty() {
            continue;
        }
        let mut f = [0.0; 3];
        for fi in &incident_faces[v] {
            for k in 0..3 {
                f[k] += face_points[*fi][k];
            }
        }
        f = f.map(|x| x / incident_faces[v].len() as f32);
        let mut r = [0.0; 3];
        for e in &incident_edges[v] {
            for k in 0..3 {
                r[k] += (points[e.0 as usize][k] + points[e.1 as usize][k]) / 2.0;
            }
        }
        r = r.map(|x| x / n);
        out[v] = [0, 1, 2].map(|k| (f[k] + 2.0 * r[k] + (n - 3.0) * p[k]) / n);
    }
    let mut polygons = Vec::with_capacity(faces.len() * 4);
    for (fi, f) in faces.iter().enumerate() {
        let len = f.len();
        for i in 0..len {
            let v = f[i];
            let next = f[(i + 1) % len];
            let prev = f[(i + len - 1) % len];
            let e_next = edge_index[&(v.min(next), v.max(next))];
            let e_prev = edge_index[&(v.min(prev), v.max(prev))];
            polygons.push(vec![v, e_next, face_start + fi as u32, e_prev]);
        }
    }
    (out, polygons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sculpt_and_cage_make_closed_surfaces() {
        let blobs: Vec<Blob> = serde_json::from_str(r##"[{"shape":"sphere","radius":0.5,"color":"#ff0000"},{"shape":"capsule","from":[0,0,0],"to":[0.8,0.3,0],"radius":0.15,"radius_to":0.05,"blend":0.1,"color":"#0000ff"},{"shape":"sphere","radius":0.2,"position":[0,0.5,0],"subtract":true,"blend":0.05}]"##).unwrap();
        let color = |c: Option<&str>| -> Result<Option<[f32; 3]>> { Ok(c.map(|_| [1.0, 0.0, 0.0])) };
        let s = sculpt(&blobs, 40, &color).unwrap();
        assert!(s.indices.len() > 1000 && s.colors.len() == s.positions.len());
        let cube = [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ];
        let faces = vec![
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![2, 3, 7, 6],
            vec![1, 2, 6, 5],
            vec![0, 4, 7, 3],
        ];
        let smooth = cage(&cube, &faces, 2, true).unwrap();
        assert_eq!(smooth.indices.len(), 6 * 16 * 6);
        assert!(smooth.positions.iter().all(|p| length(*p) < 1.75));
        assert!(cage(&cube, &[vec![0, 1, 99]], 0, false).is_err());
    }
}
