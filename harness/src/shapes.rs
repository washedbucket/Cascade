//! 3D models from recipes: the assistant describes parts, materials, repeats and motion, and they are built into a
//! bounded mesh.

use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

const MAX_PARTS: usize = 600;
const MAX_TRIANGLES: usize = 600_000;
const MAX_POINTS: usize = 512;
const MAX_DEPTH: usize = 12;
const MAX_EXTENT: f32 = 10_000.0;
const MAX_MOVING: usize = 64;
const KEYS_PER_CYCLE: usize = 24;
const MAX_CYCLES: usize = 20;

pub const INSTRUCTIONS: &str = "You can build 3D models yourself with the mesh_build tool; Cascade turns your description into a GLB model on this computer and adds it to this chat's 3D models. Call it with one line:\n<tool name=\"mesh_build\">{\"title\": \"Desk lamp\", \"materials\": {\"steel\": {\"color\": \"#9aa3ad\", \"metallic\": 0.9, \"roughness\": 0.35}}, \"parts\": [{\"name\": \"base\", \"shape\": \"cylinder\", \"radius\": 0.09, \"height\": 0.02, \"position\": [0, 0.01, 0], \"material\": \"steel\"}]}</tool>\nUnits are meters, Y is up, the model stands on y = 0 and faces +Z. Shapes and their fields: box {size: [x, y, z]}; sphere {radius}; cylinder {radius, height, radius_top (0 makes a cone)}; torus {radius, tube}; capsule {radius, height}; lathe {profile: [[r, y], ...]} spun around Y, good for vases, bottles, lamp shades and wheels; extrude {outline: [[x, y], ...], depth} a flat outline pushed along Z, good for letters, brackets and panels; tube {path: [[x, y, z], ...], radius} a round pipe along points, good for handles, cables and frames. For organic forms (animals, characters, food, rocks, soft goods, sculpture) use sculpt {blobs: [...], resolution}: it melts blobs into one smooth, closed surface like clay. A blob is {shape: sphere {radius} | ellipsoid {size: [rx, ry, rz]} | capsule {from: [x, y, z], to: [x, y, z], radius, radius_to} for tapered limbs, necks, tails, fingers | box {size, round} | cylinder {radius, height, round} | torus {radius, tube}, position, rotation, blend (how far it melts into the blobs before it, 0.02-0.2 m), subtract true to carve eye sockets, mouths or holes, color \"#rrggbb\" painted where that blob is}. Build big masses first, then features, with blend for soft joins; resolution 48-128 sets detail. For exact low-poly or hard-surface shapes write mesh {vertices: [[x, y, z], ...], faces: [[0, 1, 2, 3], ...], subdivide: 0-4, smooth}: faces are triangles or quads wound counter-clockwise seen from outside; subdivide rounds a coarse cage into a smooth surface, the way box modeling works. Every part and group takes position, rotation in degrees [x, y, z], scale, material, and optionally mirror \"x\" (adds a copy mirrored across x = 0) and repeat {count, offset: [x, y, z], rotate: [x, y, z]} for rows and rings. A group is {\"name\", \"parts\": [...]} with the same transform fields. segments (3-128) sets smoothness. Materials take color \"#rrggbb\", metallic 0-1, roughness 0-1 and emissive \"#rrggbb\".\nTo make something move, give a part or group animate {mode, rotate, move, pivot, seconds, phase, alternate}: mode \"swing\" (default) rocks back and forth by rotate degrees and move meters; mode \"spin\" turns rotate degrees every cycle ([0, 360, 0] for a wheel or fan). pivot is the hinge point as an offset from the part's position (the hip of a leg, the hinge of a door, the axle of a wheel); seconds is one cycle; phase 0-1 shifts it; alternate true puts mirrored and every other repeated copy half a cycle apart, which makes legs walk. Animate groups to move several parts together, and nest groups for elbows and knees. All motions loop together.\nModel like a craftsperson: look up or reason out real proportions, block out the big forms first, then add the details that make it recognizable (bevels by thin extra parts, seams, handles, sifts, trim). Keep parts touching or slightly overlapping so nothing floats. The result tells you the size and part count; check it against the real object and call mesh_build again with \"replace\": the id it returned to refine the same model instead of adding a new one.";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Material {
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub metallic: Option<f32>,
    #[serde(default)]
    pub roughness: Option<f32>,
    #[serde(default)]
    pub emissive: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Repeat {
    pub count: u32,
    #[serde(default)]
    pub offset: Option<[f32; 3]>,
    #[serde(default)]
    pub rotate: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Motion {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub rotate: Option<[f32; 3]>,
    #[serde(default, rename = "move")]
    pub shift: Option<[f32; 3]>,
    #[serde(default)]
    pub pivot: Option<[f32; 3]>,
    #[serde(default)]
    pub seconds: Option<f32>,
    #[serde(default)]
    pub phase: Option<f32>,
    #[serde(default)]
    pub alternate: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Part {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub size: Option<[f32; 3]>,
    #[serde(default)]
    pub radius: Option<f32>,
    #[serde(default)]
    pub radius_top: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub tube: Option<f32>,
    #[serde(default)]
    pub depth: Option<f32>,
    #[serde(default)]
    pub profile: Vec<[f32; 2]>,
    #[serde(default)]
    pub outline: Vec<[f32; 2]>,
    #[serde(default)]
    pub path: Vec<[f32; 3]>,
    #[serde(default)]
    pub segments: Option<u32>,
    #[serde(default)]
    pub position: Option<[f32; 3]>,
    #[serde(default)]
    pub rotation: Option<[f32; 3]>,
    #[serde(default)]
    pub scale: Option<Value>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub mirror: Option<String>,
    #[serde(default)]
    pub repeat: Option<Repeat>,
    #[serde(default)]
    pub blobs: Vec<crate::sculpt::Blob>,
    #[serde(default)]
    pub resolution: Option<u32>,
    #[serde(default)]
    pub vertices: Vec<[f32; 3]>,
    #[serde(default)]
    pub faces: Vec<Vec<u32>>,
    #[serde(default)]
    pub subdivide: Option<u32>,
    #[serde(default)]
    pub smooth: Option<bool>,
    #[serde(default)]
    pub animate: Option<Motion>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Recipe {
    pub title: String,
    #[serde(default)]
    pub materials: BTreeMap<String, Material>,
    pub parts: Vec<Part>,
    #[serde(default)]
    pub replace: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub parts: usize,
    pub triangles: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub moving: usize,
    pub seconds: f32,
}

#[derive(Default)]
struct Geometry {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
    colors: Vec<[f32; 3]>,
}

impl Geometry {
    fn vertex(&mut self, p: [f32; 3], n: [f32; 3]) -> u32 {
        self.positions.push(p);
        self.normals.push(normalize(n));
        (self.positions.len() - 1) as u32
    }

    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend([a, b, c]);
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.indices.extend([a, b, c, a, c, d]);
    }

    fn flat(&mut self, points: &[[f32; 3]]) {
        let n = normalize(cross(sub(points[1], points[0]), sub(points[2], points[0])));
        let first = self.vertex(points[0], n);
        for pair in points[1..].windows(2) {
            let b = self.vertex(pair[0], n);
            let c = self.vertex(pair[1], n);
            self.triangle(first, b, c);
        }
    }
}

type Mat = [[f32; 4]; 4];

const IDENTITY: Mat = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length > 1e-12 { [v[0] / length, v[1] / length, v[2] / length] } else { [0.0, 1.0, 0.0] }
}

fn multiply(a: &Mat, b: &Mat) -> Mat {
    let mut out = [[0.0; 4]; 4];
    for (r, row) in out.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    out
}

fn transform(position: [f32; 3], rotation: [f32; 3], scale: [f32; 3]) -> Mat {
    let [rx, ry, rz] = rotation.map(|d| d.to_radians());
    let (sx, cx, sy, cy, sz, cz) = (rx.sin(), rx.cos(), ry.sin(), ry.cos(), rz.sin(), rz.cos());
    let x: Mat = [[1.0, 0.0, 0.0, 0.0], [0.0, cx, -sx, 0.0], [0.0, sx, cx, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let y: Mat = [[cy, 0.0, sy, 0.0], [0.0, 1.0, 0.0, 0.0], [-sy, 0.0, cy, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let z: Mat = [[cz, -sz, 0.0, 0.0], [sz, cz, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let s: Mat =
        [[scale[0], 0.0, 0.0, 0.0], [0.0, scale[1], 0.0, 0.0], [0.0, 0.0, scale[2], 0.0], [0.0, 0.0, 0.0, 1.0]];
    let mut m = multiply(&multiply(&z, &multiply(&y, &x)), &s);
    m[0][3] = position[0];
    m[1][3] = position[1];
    m[2][3] = position[2];
    m
}

fn apply(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

fn apply_normal(m: &Mat, n: [f32; 3]) -> [f32; 3] {
    let a = [m[0][0], m[1][0], m[2][0]];
    let b = [m[0][1], m[1][1], m[2][1]];
    let c = [m[0][2], m[1][2], m[2][2]];
    let inverse_t = [cross(b, c), cross(c, a), cross(a, b)];
    normalize([0, 1, 2].map(|r| inverse_t[0][r] * n[0] + inverse_t[1][r] * n[1] + inverse_t[2][r] * n[2]))
}

fn finite(values: &[f32], what: &str) -> Result<()> {
    ensure!(
        values.iter().all(|v| v.is_finite() && v.abs() <= MAX_EXTENT),
        "{what} needs finite numbers within {MAX_EXTENT} m"
    );
    Ok(())
}

fn positive(value: Option<f32>, what: &str) -> Result<f32> {
    let value = value.ok_or_else(|| anyhow::anyhow!("{what} is missing"))?;
    ensure!(value.is_finite() && value > 0.0 && value <= MAX_EXTENT, "{what} must be a positive size in meters");
    Ok(value)
}

fn circle(segments: u32) -> Vec<(f32, f32)> {
    (0..=segments)
        .map(|i| {
            let a = TAU * i as f32 / segments as f32;
            (a.cos(), a.sin())
        })
        .collect()
}

fn box_shape(g: &mut Geometry, size: [f32; 3]) {
    let [x, y, z] = size.map(|v| v / 2.0);
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([1.0, 0.0, 0.0], [[x, -y, z], [x, -y, -z], [x, y, -z], [x, y, z]]),
        ([-1.0, 0.0, 0.0], [[-x, -y, -z], [-x, -y, z], [-x, y, z], [-x, y, -z]]),
        ([0.0, 1.0, 0.0], [[-x, y, z], [x, y, z], [x, y, -z], [-x, y, -z]]),
        ([0.0, -1.0, 0.0], [[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]]),
        ([0.0, 0.0, 1.0], [[-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]]),
        ([0.0, 0.0, -1.0], [[x, -y, -z], [-x, -y, -z], [-x, y, -z], [x, y, -z]]),
    ];
    for (normal, corners) in faces {
        let ids: Vec<u32> = corners.iter().map(|c| g.vertex(*c, normal)).collect();
        g.quad(ids[0], ids[1], ids[2], ids[3]);
    }
}

fn revolve(g: &mut Geometry, profile: &[[f32; 2]], segments: u32, caps: bool) {
    let ring = circle(segments);
    let count = profile.len();
    for i in 0..count - 1 {
        let (a, b) = (profile[i], profile[i + 1]);
        let dr = b[0] - a[0];
        let dy = b[1] - a[1];
        let base = g.positions.len() as u32;
        for (c, s) in &ring {
            for point in [a, b] {
                g.vertex([point[0] * c, point[1], point[0] * s], [dy * c, -dr, dy * s]);
            }
        }
        for k in 0..segments {
            let p = base + k * 2;
            g.quad(p, p + 1, p + 3, p + 2);
        }
    }
    if caps {
        for (point, up) in [(profile[0], -1.0f32), (profile[count - 1], 1.0)] {
            if point[0] <= 1e-6 {
                continue;
            }
            let centre = g.vertex([0.0, point[1], 0.0], [0.0, up, 0.0]);
            let ids: Vec<u32> =
                ring.iter().map(|(c, s)| g.vertex([point[0] * c, point[1], point[0] * s], [0.0, up, 0.0])).collect();
            for k in 0..segments as usize {
                if up > 0.0 { g.triangle(centre, ids[k + 1], ids[k]) } else { g.triangle(centre, ids[k], ids[k + 1]) }
            }
        }
    }
}

fn fix_winding(g: &mut Geometry, from_index: usize) {
    let mut t = from_index;
    while t + 2 < g.indices.len() {
        let [a, b, c] = [g.indices[t], g.indices[t + 1], g.indices[t + 2]].map(|i| i as usize);
        let face = cross(sub(g.positions[b], g.positions[a]), sub(g.positions[c], g.positions[a]));
        let normal = [0, 1, 2].map(|k| g.normals[a][k] + g.normals[b][k] + g.normals[c][k]);
        if face[0] * normal[0] + face[1] * normal[1] + face[2] * normal[2] < 0.0 {
            g.indices.swap(t + 1, t + 2);
        }
        t += 3;
    }
}

fn sphere(g: &mut Geometry, radius: f32, segments: u32) {
    let rings = (segments / 2).max(3);
    let profile: Vec<[f32; 2]> = (0..=rings)
        .map(|i| {
            let a = -PI / 2.0 + PI * i as f32 / rings as f32;
            [radius * a.cos(), radius * a.sin()]
        })
        .collect();
    let ring = circle(segments);
    let base = g.positions.len() as u32;
    for point in &profile {
        for (c, s) in &ring {
            let p = [point[0] * c, point[1], point[0] * s];
            g.vertex(p, p);
        }
    }
    let width = segments + 1;
    for i in 0..rings {
        for k in 0..segments {
            let a = base + i * width + k;
            g.quad(a, a + 1, a + width + 1, a + width);
        }
    }
}

fn torus(g: &mut Geometry, radius: f32, tube: f32, segments: u32) {
    let ring = circle(segments);
    let around = circle((segments / 2).max(6));
    let base = g.positions.len() as u32;
    for (c, s) in &ring {
        for (tc, ts) in &around {
            let centre = [radius * c, 0.0, radius * s];
            let normal = [tc * c, *ts, tc * s];
            g.vertex([centre[0] + tube * normal[0], tube * normal[1], centre[2] + tube * normal[2]], normal);
        }
    }
    let width = around.len() as u32;
    for i in 0..segments {
        for k in 0..width - 1 {
            let a = base + i * width + k;
            g.quad(a, a + width, a + width + 1, a + 1);
        }
    }
}

fn triangulate(outline: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let area: f32 = outline.iter().zip(outline.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
    let mut left: Vec<usize> = (0..outline.len()).collect();
    if area < 0.0 {
        left.reverse();
    }
    let mut out = Vec::new();
    let mut guard = 0;
    while left.len() > 3 && guard < outline.len() * outline.len() {
        guard += 1;
        let n = left.len();
        let mut clipped = false;
        for i in 0..n {
            let (a, b, c) = (outline[left[(i + n - 1) % n]], outline[left[i]], outline[left[(i + 1) % n]]);
            if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) <= 0.0 {
                continue;
            }
            let inside = left.iter().any(|&j| {
                let p = outline[j];
                if p == a || p == b || p == c {
                    return false;
                }
                let d1 = (p[0] - b[0]) * (a[1] - b[1]) - (a[0] - b[0]) * (p[1] - b[1]);
                let d2 = (p[0] - c[0]) * (b[1] - c[1]) - (b[0] - c[0]) * (p[1] - c[1]);
                let d3 = (p[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (p[1] - a[1]);
                !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
            });
            if inside {
                continue;
            }
            out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
            left.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

fn extrude(g: &mut Geometry, outline: &[[f32; 2]], depth: f32) -> Result<()> {
    let triangles = triangulate(outline);
    ensure!(
        !triangles.is_empty(),
        "the outline could not be filled; list the points in order around the edge without crossing lines"
    );
    let half = depth / 2.0;
    for (z, n) in [(half, 1.0f32), (-half, -1.0)] {
        let ids: Vec<u32> = outline.iter().map(|p| g.vertex([p[0], p[1], z], [0.0, 0.0, n])).collect();
        for t in &triangles {
            if n > 0.0 {
                g.triangle(ids[t[0]], ids[t[1]], ids[t[2]])
            } else {
                g.triangle(ids[t[0]], ids[t[2]], ids[t[1]])
            }
        }
    }
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        g.flat(&[[a[0], a[1], half], [a[0], a[1], -half], [b[0], b[1], -half], [b[0], b[1], half]]);
    }
    Ok(())
}

fn tube(g: &mut Geometry, path: &[[f32; 3]], radius: f32, segments: u32) {
    let ring = circle(segments);
    let base = g.positions.len() as u32;
    let mut previous_side = [0.0f32, 0.0, 1.0];
    for i in 0..path.len() {
        let forward = normalize(if i == 0 {
            sub(path[1], path[0])
        } else if i + 1 == path.len() {
            sub(path[i], path[i - 1])
        } else {
            sub(path[i + 1], path[i - 1])
        });
        let mut side = normalize(cross(forward, previous_side));
        if side == [0.0, 1.0, 0.0] && (forward[1].abs() > 0.99) {
            side = normalize(cross(forward, [1.0, 0.0, 0.0]));
        }
        let up = normalize(cross(side, forward));
        previous_side = up;
        for (c, s) in &ring {
            let normal = [0, 1, 2].map(|k| side[k] * c + up[k] * s);
            g.vertex([0, 1, 2].map(|k| path[i][k] + normal[k] * radius), normal);
        }
    }
    let width = segments + 1;
    for i in 0..path.len() as u32 - 1 {
        for k in 0..segments {
            let a = base + i * width + k;
            g.quad(a, a + width, a + width + 1, a + 1);
        }
    }
    for (point, index) in [(path[0], 0usize), (path[path.len() - 1], path.len() - 1)] {
        let ids: Vec<[f32; 3]> =
            (0..segments as usize).map(|k| g.positions[base as usize + index * width as usize + k]).collect();
        let _ = point;
        g.flat(&ids);
    }
}

fn shape(part: &Part) -> Result<Geometry> {
    let mut g = Geometry::default();
    let segments = part.segments.unwrap_or(32).clamp(3, 128);
    let kind = part.shape.as_deref().unwrap_or("box").to_ascii_lowercase();
    match kind.as_str() {
        "box" | "cube" => {
            let size = part.size.unwrap_or([1.0, 1.0, 1.0]);
            finite(&size, "box size")?;
            ensure!(size.iter().all(|v| *v > 0.0), "box size must be positive");
            box_shape(&mut g, size);
        }
        "sphere" => sphere(&mut g, positive(part.radius, "sphere radius")?, segments),
        "cylinder" | "cone" => {
            let radius = positive(part.radius, "cylinder radius")?;
            let height = positive(part.height, "cylinder height")?;
            let top = if kind == "cone" { 0.0 } else { part.radius_top.unwrap_or(radius) };
            finite(&[top], "radius_top")?;
            revolve(&mut g, &[[radius, -height / 2.0], [top.max(0.0), height / 2.0]], segments, true);
        }
        "capsule" => {
            let radius = positive(part.radius, "capsule radius")?;
            let height = positive(part.height, "capsule height")?;
            let straight = (height - 2.0 * radius).max(0.0) / 2.0;
            let steps = (segments / 4).max(3);
            let mut profile = Vec::new();
            for i in 0..=steps {
                let a = -PI / 2.0 + PI / 2.0 * i as f32 / steps as f32;
                profile.push([radius * a.cos(), -straight + radius * a.sin()]);
            }
            for i in 0..=steps {
                let a = PI / 2.0 * i as f32 / steps as f32;
                profile.push([radius * a.cos(), straight + radius * a.sin()]);
            }
            revolve(&mut g, &profile, segments, false);
        }
        "torus" => torus(&mut g, positive(part.radius, "torus radius")?, positive(part.tube, "torus tube")?, segments),
        "lathe" => {
            ensure!(
                part.profile.len() >= 2 && part.profile.len() <= MAX_POINTS,
                "lathe needs 2 to {MAX_POINTS} profile points"
            );
            finite(&part.profile.concat(), "lathe profile")?;
            ensure!(part.profile.iter().all(|p| p[0] >= 0.0), "lathe profile radii must not be negative");
            revolve(&mut g, &part.profile, segments, true);
        }
        "extrude" => {
            ensure!(
                part.outline.len() >= 3 && part.outline.len() <= MAX_POINTS,
                "extrude needs 3 to {MAX_POINTS} outline points"
            );
            finite(&part.outline.concat(), "extrude outline")?;
            extrude(&mut g, &part.outline, positive(part.depth, "extrude depth")?)?;
        }
        "tube" => {
            ensure!(part.path.len() >= 2 && part.path.len() <= MAX_POINTS, "tube needs 2 to {MAX_POINTS} path points");
            finite(&part.path.concat(), "tube path")?;
            tube(&mut g, &part.path, positive(part.radius, "tube radius")?, segments.min(48));
        }
        "sculpt" => {
            let tint =
                |text: Option<&str>| -> Result<Option<[f32; 3]>> { text.map(|t| color(Some(t), [1.0; 3])).transpose() };
            let surface = crate::sculpt::sculpt(&part.blobs, part.resolution.unwrap_or(72), &tint)?;
            g = Geometry {
                positions: surface.positions,
                normals: surface.normals,
                indices: surface.indices,
                colors: surface.colors,
            };
        }
        "mesh" => {
            let levels = part.subdivide.unwrap_or(0);
            let surface = crate::sculpt::cage(&part.vertices, &part.faces, levels, part.smooth.unwrap_or(levels > 0))?;
            g = Geometry {
                positions: surface.positions,
                normals: surface.normals,
                indices: surface.indices,
                colors: Vec::new(),
            };
        }
        other => bail!(
            "unknown shape {other}; use box, sphere, cylinder, cone, capsule, torus, lathe, extrude, tube, sculpt or mesh"
        ),
    }
    fix_winding(&mut g, 0);
    Ok(g)
}

fn scale_of(value: &Option<Value>) -> Result<[f32; 3]> {
    Ok(match value {
        None => [1.0; 3],
        Some(Value::Number(n)) => [n.as_f64().unwrap_or(1.0) as f32; 3],
        Some(Value::Array(items)) if items.len() == 3 => {
            let v: Vec<f32> = items.iter().map(|x| x.as_f64().unwrap_or(1.0) as f32).collect();
            [v[0], v[1], v[2]]
        }
        _ => bail!("scale is a number or [x, y, z]"),
    })
}

struct Built {
    name: String,
    material: Option<String>,
    geometry: Geometry,
    node: Option<usize>,
}

struct Moving {
    name: String,
    parent: Option<usize>,
    pivot: [f32; 3],
    spin: bool,
    rotate: [f32; 3],
    shift: [f32; 3],
    linear: Mat,
    seconds: f32,
    phase: f32,
}

#[derive(Default)]
struct Collected {
    built: Vec<Built>,
    moving: Vec<Moving>,
}

const MIRROR: Mat = [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn inverse3(m: &Mat) -> Option<Mat> {
    let a = [m[0][0], m[1][0], m[2][0]];
    let b = [m[0][1], m[1][1], m[2][1]];
    let c = [m[0][2], m[1][2], m[2][2]];
    let rows = [cross(b, c), cross(c, a), cross(a, b)];
    let det = a[0] * rows[0][0] + a[1] * rows[0][1] + a[2] * rows[0][2];
    if det.abs() < 1e-12 {
        return None;
    }
    let mut out = IDENTITY;
    for (r, row) in rows.iter().enumerate() {
        for (k, v) in row.iter().enumerate() {
            out[r][k] = v / det;
        }
    }
    Some(out)
}

fn quaternion(m: &Mat) -> [f32; 4] {
    let x = normalize([m[0][0], m[1][0], m[2][0]]);
    let y0 = [m[0][1], m[1][1], m[2][1]];
    let d = x[0] * y0[0] + x[1] * y0[1] + x[2] * y0[2];
    let y = normalize([y0[0] - d * x[0], y0[1] - d * x[1], y0[2] - d * x[2]]);
    let z = cross(x, y);
    let (m00, m01, m02, m10, m11, m12, m20, m21, m22) = (x[0], y[0], z[0], x[1], y[1], z[1], x[2], y[2], z[2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    let length = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
    q.map(|v| v / length)
}

fn linear_part(m: &Mat) -> Mat {
    let mut out = *m;
    out[0][3] = 0.0;
    out[1][3] = 0.0;
    out[2][3] = 0.0;
    out
}

fn motion_of(
    part: &Part,
    parent: &Mat,
    pre: &Mat,
    position: [f32; 3],
    copy: (bool, u32),
    node: Option<usize>,
) -> Result<Option<Moving>> {
    let (flip, index) = copy;
    let Some(motion) = &part.animate else { return Ok(None) };
    let spin = match motion.mode.as_deref().unwrap_or("swing") {
        "swing" => false,
        "spin" => true,
        other => bail!("animate mode {other} is not supported; use \"swing\" or \"spin\""),
    };
    let offset = motion.pivot.unwrap_or([0.0; 3]);
    let mut rotate = motion.rotate.unwrap_or([0.0; 3]);
    let mut shift = motion.shift.unwrap_or([0.0; 3]);
    finite(&offset, "animate pivot")?;
    finite(&shift, "animate move")?;
    ensure!(rotate.iter().all(|v| v.is_finite() && v.abs() <= 3600.0), "animate rotate is in degrees, at most 3600");
    ensure!(rotate.iter().chain(shift.iter()).any(|v| *v != 0.0), "animate needs rotate or move");
    let seconds = motion.seconds.unwrap_or(2.0);
    ensure!(seconds.is_finite() && (0.1..=120.0).contains(&seconds), "animate seconds is 0.1 to 120");
    let phase = motion.phase.unwrap_or(0.0);
    ensure!(phase.is_finite(), "animate phase is a number from 0 to 1");
    if flip {
        rotate = [rotate[0], -rotate[1], -rotate[2]];
        shift = [-shift[0], shift[1], shift[2]];
    }
    let odd = motion.alternate && (flip ^ (index % 2 == 1));
    let linear = linear_part(parent);
    let pivot = apply(parent, apply(pre, [position[0] + offset[0], position[1] + offset[1], position[2] + offset[2]]));
    Ok(Some(Moving {
        name: String::new(),
        parent: node,
        pivot,
        spin,
        rotate,
        shift,
        linear,
        seconds,
        phase: phase + if odd { 0.5 } else { 0.0 },
    }))
}

fn collect(
    part: &Part,
    parent: &Mat,
    depth: usize,
    out: &mut Collected,
    inherited: Option<&String>,
    node: Option<usize>,
) -> Result<()> {
    ensure!(depth <= MAX_DEPTH, "groups are nested too deeply");
    let position = part.position.unwrap_or([0.0; 3]);
    let rotation = part.rotation.unwrap_or([0.0; 3]);
    let scale = scale_of(&part.scale)?;
    finite(&position, "position")?;
    finite(&rotation, "rotation")?;
    finite(&scale, "scale")?;
    ensure!(scale.iter().all(|s| s.abs() > 1e-6), "scale must not be zero");
    let repeat = part.repeat.clone().unwrap_or(Repeat { count: 1, offset: None, rotate: None });
    ensure!((1..=200).contains(&repeat.count), "repeat count is 1 to 200");
    let step_offset = repeat.offset.unwrap_or([0.0; 3]);
    let step_rotate = repeat.rotate.unwrap_or([0.0; 3]);
    finite(&step_offset, "repeat offset")?;
    finite(&step_rotate, "repeat rotate")?;
    let material = part.material.as_ref().or(inherited);
    let mirrors: Vec<f32> = match part.mirror.as_deref() {
        None | Some("") => vec![1.0],
        Some("x") | Some("X") => vec![1.0, -1.0],
        Some(other) => bail!("mirror {other} is not supported; use \"x\""),
    };
    for flip in mirrors {
        for i in 0..repeat.count {
            let step = transform(step_offset.map(|v| v * i as f32), step_rotate.map(|v| v * i as f32), [1.0; 3]);
            let pre = if flip < 0.0 { multiply(&MIRROR, &step) } else { step };
            let local = multiply(&pre, &transform(position, rotation, scale));
            let name = if part.name.trim().is_empty() {
                format!("part {}", out.built.len() + 1)
            } else {
                part.name.chars().take(64).collect()
            };
            let (frame, node) = match motion_of(part, parent, &pre, position, (flip < 0.0, i), node)? {
                Some(mut moving) => {
                    moving.name = format!("{name} motion");
                    ensure!(out.moving.len() < MAX_MOVING, "a model has at most {MAX_MOVING} moving parts");
                    let pivot = moving.pivot;
                    out.moving.push(moving);
                    (
                        multiply(&transform([-pivot[0], -pivot[1], -pivot[2]], [0.0; 3], [1.0; 3]), parent),
                        Some(out.moving.len() - 1),
                    )
                }
                None => (*parent, node),
            };
            let world = multiply(&frame, &local);
            if part.shape.is_none() && !part.parts.is_empty() {
                for child in &part.parts {
                    collect(child, &world, depth + 1, out, material, node)?;
                }
                continue;
            }
            ensure!(out.built.len() < MAX_PARTS, "a model holds at most {MAX_PARTS} parts");
            let mut geometry = shape(part)?;
            for p in geometry.positions.iter_mut() {
                *p = apply(&world, *p);
            }
            for n in geometry.normals.iter_mut() {
                *n = apply_normal(&world, *n);
            }
            if flip < 0.0 {
                for t in geometry.indices.chunks_mut(3) {
                    t.swap(1, 2);
                }
            }
            out.built.push(Built { name, material: material.cloned(), geometry, node });
        }
    }
    Ok(())
}

fn color(text: Option<&str>, fallback: [f32; 3]) -> Result<[f32; 3]> {
    let Some(text) = text else { return Ok(fallback) };
    let hex = text.trim().trim_start_matches('#');
    ensure!(hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "colors are written as \"#rrggbb\"");
    let value = u32::from_str_radix(hex, 16)?;
    let srgb = [(value >> 16) & 255, (value >> 8) & 255, value & 255].map(|c| c as f32 / 255.0);
    Ok(srgb.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }))
}

pub fn build(recipe: &Recipe) -> Result<(Vec<u8>, Summary)> {
    ensure!(!recipe.parts.is_empty(), "the model needs at least one part");
    let mut collected = Collected::default();
    for part in &recipe.parts {
        collect(part, &IDENTITY, 0, &mut collected, None, None)?;
    }
    let Collected { built, moving } = collected;
    let triangles: usize = built.iter().map(|b| b.geometry.indices.len() / 3).sum();
    ensure!(
        triangles <= MAX_TRIANGLES,
        "the model has {triangles} triangles; lower segments or repeats to stay under {MAX_TRIANGLES}"
    );
    let mut names: Vec<String> = recipe.materials.keys().cloned().collect();
    for b in &built {
        if let Some(m) = &b.material
            && !names.contains(m)
        {
            names.push(m.clone());
        }
    }
    let mut materials = Vec::new();
    for name in &names {
        let spec = recipe.materials.get(name).cloned().unwrap_or_default();
        let base = color(spec.color.as_deref(), [0.7, 0.7, 0.72])?;
        let mut m = json!({"name": name, "pbrMetallicRoughness": {"baseColorFactor": [base[0], base[1], base[2], 1.0], "metallicFactor": spec.metallic.unwrap_or(0.0).clamp(0.0, 1.0), "roughnessFactor": spec.roughness.unwrap_or(0.6).clamp(0.0, 1.0)}});
        if spec.emissive.is_some() {
            m["emissiveFactor"] = json!(color(spec.emissive.as_deref(), [0.0; 3])?);
        }
        materials.push(m);
    }
    let default_material = materials.len();
    materials.push(json!({"name": "default", "pbrMetallicRoughness": {"baseColorFactor": [0.7, 0.7, 0.72, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.6}}));
    let painted_material = materials.len();
    if built.iter().any(|b| !b.geometry.colors.is_empty() && b.material.is_none()) {
        materials.push(json!({"name": "painted", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.55}}));
    }
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for b in &built {
        let g = &b.geometry;
        let mut part_min = [f32::MAX; 3];
        let mut part_max = [f32::MIN; 3];
        for p in &g.positions {
            for k in 0..3 {
                part_min[k] = part_min[k].min(p[k]);
                part_max[k] = part_max[k].max(p[k]);
            }
        }
        let mut rest = [0.0f32; 3];
        let mut at = b.node;
        while let Some(k) = at {
            rest = [rest[0] + moving[k].pivot[0], rest[1] + moving[k].pivot[1], rest[2] + moving[k].pivot[2]];
            at = moving[k].parent;
        }
        for k in 0..3 {
            min[k] = min[k].min(part_min[k] + rest[k]);
            max[k] = max[k].max(part_max[k] + rest[k]);
        }
        let mut push = |bytes: Vec<u8>, target: u32| {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len(), "target": target}));
            bin.extend(bytes);
            views.len() - 1
        };
        let position_view =
            push(g.positions.iter().flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())).collect(), 34962);
        let normal_view = push(g.normals.iter().flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())).collect(), 34962);
        let index_view = push(g.indices.iter().flat_map(|i| i.to_le_bytes()).collect(), 34963);
        let color_view = (!g.colors.is_empty())
            .then(|| push(g.colors.iter().flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())).collect(), 34962));
        let count = g.positions.len();
        let base = accessors.len();
        accessors.push(json!({"bufferView": position_view, "componentType": 5126, "count": count, "type": "VEC3", "min": part_min, "max": part_max}));
        accessors.push(json!({"bufferView": normal_view, "componentType": 5126, "count": count, "type": "VEC3"}));
        accessors
            .push(json!({"bufferView": index_view, "componentType": 5125, "count": g.indices.len(), "type": "SCALAR"}));
        let mut attributes = json!({"POSITION": base, "NORMAL": base + 1});
        if let Some(view) = color_view {
            accessors.push(json!({"bufferView": view, "componentType": 5126, "count": count, "type": "VEC3"}));
            attributes["COLOR_0"] = (base + 3).into();
        }
        let fallback = if g.colors.is_empty() { default_material } else { painted_material };
        let material = b.material.as_ref().and_then(|m| names.iter().position(|n| n == m)).unwrap_or(fallback);
        meshes.push(json!({"name": b.name, "primitives": [{"attributes": attributes, "indices": base + 2, "material": material}]}));
        nodes.push(json!({"name": b.name, "mesh": meshes.len() - 1}));
    }
    let clip = moving.iter().map(|m| m.seconds).fold(0.0f32, f32::max);
    let first = nodes.len();
    let mut channels = Vec::new();
    let mut samplers = Vec::new();
    for (k, m) in moving.iter().enumerate() {
        let cycles = ((clip / m.seconds).round() as usize).clamp(1, MAX_CYCLES);
        let count = KEYS_PER_CYCLE * cycles;
        let inverse = inverse3(&m.linear).unwrap_or(IDENTITY);
        let mut times = Vec::with_capacity(count + 1);
        let mut rotations: Vec<[f32; 4]> = Vec::with_capacity(count + 1);
        let mut translations = Vec::with_capacity(count + 1);
        for key in 0..=count {
            let u = key as f32 / KEYS_PER_CYCLE as f32 + m.phase;
            let wave = (TAU * u).sin();
            let amount = if m.spin { u - m.phase } else { wave };
            let turn =
                multiply(&multiply(&m.linear, &transform([0.0; 3], m.rotate.map(|v| v * amount), [1.0; 3])), &inverse);
            let mut q = quaternion(&turn);
            if let Some(previous) = rotations.last()
                && previous.iter().zip(q.iter()).map(|(a, b)| a * b).sum::<f32>() < 0.0
            {
                q = q.map(|v| -v);
            }
            let moved = apply(&m.linear, m.shift.map(|v| v * wave));
            times.push(clip * key as f32 / count as f32);
            rotations.push(q);
            translations.push([m.pivot[0] + moved[0], m.pivot[1] + moved[1], m.pivot[2] + moved[2]]);
        }
        let mut push = |bytes: Vec<u8>| {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
            bin.extend(bytes);
            views.len() - 1
        };
        let time_view = push(times.iter().flat_map(|v| v.to_le_bytes()).collect());
        let rotation_view = push(rotations.iter().flat_map(|q| q.iter().flat_map(|v| v.to_le_bytes())).collect());
        let translation_view = push(translations.iter().flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes())).collect());
        accessors.push(json!({"bufferView": time_view, "componentType": 5126, "count": times.len(), "type": "SCALAR", "min": [0.0], "max": [clip]}));
        accessors.push(
            json!({"bufferView": rotation_view, "componentType": 5126, "count": rotations.len(), "type": "VEC4"}),
        );
        accessors.push(
            json!({"bufferView": translation_view, "componentType": 5126, "count": translations.len(), "type": "VEC3"}),
        );
        let base = accessors.len() - 3;
        samplers.push(json!({"input": base, "output": base + 1, "interpolation": "LINEAR"}));
        samplers.push(json!({"input": base, "output": base + 2, "interpolation": "LINEAR"}));
        channels.push(json!({"sampler": samplers.len() - 2, "target": {"node": first + k, "path": "rotation"}}));
        channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": first + k, "path": "translation"}}));
        let mut children: Vec<usize> =
            moving.iter().enumerate().filter(|(_, c)| c.parent == Some(k)).map(|(j, _)| first + j).collect();
        children.extend(built.iter().enumerate().filter(|(_, b)| b.node == Some(k)).map(|(j, _)| j));
        nodes.push(json!({"name": m.name, "translation": m.pivot, "children": children}));
    }
    let roots: Vec<usize> = built
        .iter()
        .enumerate()
        .filter(|(_, b)| b.node.is_none())
        .map(|(j, _)| j)
        .chain(moving.iter().enumerate().filter(|(_, m)| m.parent.is_none()).map(|(k, _)| first + k))
        .collect();
    let document = json!({
        "asset": {"version": "2.0", "generator": "Cascade mesh_build"},
        "scene": 0,
        "scenes": [{"name": recipe.title, "nodes": roots}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    let mut document = document;
    if !channels.is_empty() {
        document["animations"] = json!([{"name": "motion", "channels": channels, "samplers": samplers}]);
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut text = serde_json::to_vec(&document)?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + bin.len();
    ensure!(total <= crate::meshes::MAX_MODEL_BYTES, "the model is too large");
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
    Ok((out, Summary { parts: built.len(), triangles, min, max, moving: moving.len(), seconds: clip }))
}

pub fn parse(body: &str) -> std::result::Result<Recipe, String> {
    let recipe: Recipe = serde_json::from_str(body).map_err(|e| e.to_string())?;
    if recipe.title.trim().is_empty() {
        return Err("mesh_build needs a \"title\"".into());
    }
    Ok(recipe)
}

pub fn report(summary: &Summary, id: &str, replaced: bool) -> String {
    let size = [0, 1, 2].map(|k| summary.max[k] - summary.min[k]);
    format!(
        "{} model {id}: {}{} parts, {} triangles, {:.3} m wide (x) × {:.3} m tall (y) × {:.3} m deep (z); lowest point y = {:.3}. It is in this chat's 3D models. To refine it, call mesh_build again with \"replace\": \"{id}\".",
        if replaced { "updated" } else { "built" },
        if summary.moving > 0 {
            format!("{} moving groups looping every {:.1} s, ", summary.moving, summary.seconds)
        } else {
            String::new()
        },
        summary.parts,
        summary.triangles,
        size[0],
        size[1],
        size[2],
        summary.min[1]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_valid_glb_from_every_shape() {
        let recipe = parse(
            r##"{"title":"Test","materials":{"red":{"color":"#ff0000"}},"parts":[
            {"shape":"box","size":[1,1,1],"material":"red"},
            {"shape":"sphere","radius":0.5,"position":[2,0,0]},
            {"shape":"cylinder","radius":0.3,"height":1,"mirror":"x","position":[1,0,0]},
            {"shape":"cone","radius":0.3,"height":1},
            {"shape":"capsule","radius":0.2,"height":1},
            {"shape":"torus","radius":0.5,"tube":0.1,"repeat":{"count":3,"offset":[0,0.3,0]}},
            {"shape":"lathe","profile":[[0,0],[0.3,0.1],[0.2,0.6],[0,0.7]]},
            {"shape":"extrude","outline":[[0,0],[1,0],[1,1],[0.5,0.4],[0,1]],"depth":0.1},
            {"shape":"tube","path":[[0,0,0],[0,1,0],[1,1,0]],"radius":0.05},
            {"name":"group","parts":[{"shape":"box","size":[0.1,0.1,0.1]}],"rotation":[0,45,0]}
        ]}"##,
        )
        .unwrap();
        let (glb, summary) = build(&recipe).unwrap();
        assert!(crate::meshes::check_glb(&glb).is_ok());
        assert_eq!(summary.parts, 13);
        assert!(summary.triangles > 100);
    }

    #[test]
    fn animated_groups_become_nodes_with_a_looping_clip() {
        let recipe = parse(r#"{"title":"Walker","parts":[
            {"shape":"box","size":[0.4,0.3,0.2],"position":[0,0.8,0]},
            {"name":"leg","shape":"capsule","radius":0.05,"height":0.5,"position":[0.1,0.4,0],"mirror":"x","animate":{"rotate":[30,0,0],"pivot":[0,0.25,0],"seconds":1,"alternate":true}},
            {"name":"fan","parts":[{"shape":"box","size":[0.3,0.02,0.05]}],"position":[0,1.1,0],"animate":{"mode":"spin","rotate":[0,360,0],"seconds":2}}
        ]}"#).unwrap();
        let (glb, summary) = build(&recipe).unwrap();
        assert!(crate::meshes::check_glb(&glb).is_ok());
        assert_eq!(summary.moving, 3);
        assert!((summary.seconds - 2.0).abs() < 1e-6);
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let document: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        assert_eq!(document["animations"][0]["channels"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn rejects_bad_numbers_and_unknown_shapes() {
        assert!(build(&parse(r#"{"title":"x","parts":[{"shape":"blob"}]}"#).unwrap()).is_err());
        assert!(build(&parse(r#"{"title":"x","parts":[{"shape":"sphere","radius":-1}]}"#).unwrap()).is_err());
        assert!(
            build(
                &parse(r#"{"title":"x","parts":[{"shape":"box","size":[1,1,1],"repeat":{"count":100000}}]}"#).unwrap()
            )
            .is_err()
        );
    }
}
