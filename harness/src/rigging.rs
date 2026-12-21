//! Rigging and animating 3D models: reading and writing GLB, skeletons fitted to a model, poses and keyframed clips,
//! and painting materials, with the assistant's tool instructions.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub const INSTRUCTIONS: &str = "You can also work on any 3D model in this chat, whoever made it, with four tools. Every call names the model by its 16 character id from the chat's model list or an earlier result.\n<tool name=\"mesh_inspect\">{\"model\": \"0123456789abcdef\"}</tool> returns its size, parts, bones, animations and a slice-by-slice outline from the feet up; call it with {} to list the chat's models. Always inspect before rigging a model you did not build.\n<tool name=\"mesh_rig\">{\"model\": \"...\", \"bones\": [{\"name\": \"hips\", \"head\": [0, 0.95, 0]}, {\"name\": \"spine\", \"parent\": \"hips\", \"head\": [0, 1.15, 0]}, {\"name\": \"thigh.l\", \"parent\": \"hips\", \"head\": [0.1, 0.92, 0], \"tail\": [0.1, 0.5, 0]}]}</tool> adds a skeleton: head is where a bone starts in model coordinates (meters, Y up), tail where it ends (defaults to its first child's head). Put joints inside the body at real joints (hips, spine, neck, head, shoulders, elbows, wrists, hips, knees, ankles; wings, tails and jaws for creatures), parents before children, mirrored names with .l and .r. Cascade binds the surface to the nearest bones and adds the result as a new model.\n<tool name=\"mesh_animate\">{\"model\": \"...\", \"name\": \"walk\", \"seconds\": 1, \"loop\": true, \"keys\": [{\"at\": 0, \"bones\": {\"thigh.l\": {\"rotate\": [25, 0, 0]}, \"thigh.r\": {\"rotate\": [-25, 0, 0]}}}, {\"at\": 0.5, \"bones\": {\"thigh.l\": {\"rotate\": [-25, 0, 0]}, \"thigh.r\": {\"rotate\": [25, 0, 0]}}}]}</tool> adds or replaces an animation clip on a rigged model: rotate is in degrees around the bone's own rest axes, move is meters from its rest position, and bones not mentioned keep still. Give every animated bone a key at 0; a looping clip returns to its first key at the end. Think like an animator: key poses first, then passing poses, overlap and follow-through, weight shifts, and small secondary motion.";

pub const PAINT_INSTRUCTIONS: &str = "<tool name=\"mesh_paint\">{\"model\": \"...\", \"prompt\": \"worn red leather with fine stitching\", \"materials\": [\"body\"], \"tile\": 0.5}</tool> draws a seamless texture with this provider's image model and puts it on the model's materials (all of them when materials is empty) as a new model; tile is how many meters one repeat covers. Describe only the surface: material, color, wear and pattern, never objects or scenes.";

const MAX_BONES: usize = 128;
const MAX_KEYS: usize = 240;
const MAX_CLIPS: usize = 32;
const MAX_VERTICES: usize = 3_000_000;
const SLICES: usize = 14;
const BINS: usize = 40;

type M4 = [f32; 16];
type Track = (Vec<(f32, [f32; 4])>, Vec<(f32, [f32; 3])>);
const I4: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

fn trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> M4 {
    let [x, y, z, w] = q;
    [
        (1.0 - 2.0 * (y * y + z * z)) * s[0],
        2.0 * (x * y + z * w) * s[0],
        2.0 * (x * z - y * w) * s[0],
        0.0,
        2.0 * (x * y - z * w) * s[1],
        (1.0 - 2.0 * (x * x + z * z)) * s[1],
        2.0 * (y * z + x * w) * s[1],
        0.0,
        2.0 * (x * z + y * w) * s[2],
        2.0 * (y * z - x * w) * s[2],
        (1.0 - 2.0 * (x * x + y * y)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

fn point(m: &M4, p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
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

fn normal_of(m: &M4, n: [f32; 3]) -> [f32; 3] {
    let a = [m[0], m[1], m[2]];
    let b = [m[4], m[5], m[6]];
    let c = [m[8], m[9], m[10]];
    let rows = [cross(b, c), cross(c, a), cross(a, b)];
    let v = [0, 1, 2].map(|r| rows[0][r] * n[0] + rows[1][r] * n[1] + rows[2][r] * n[2]);
    let l = length(v);
    if l > 1e-12 { v.map(|x| x / l) } else { [0.0, 1.0, 0.0] }
}

fn numbers<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let items = value.as_array()?;
    if items.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item.as_f64()? as f32;
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn local(node: &Value) -> M4 {
    if let Some(m) = numbers::<16>(&node["matrix"]) {
        return m;
    }
    trs(
        numbers(&node["translation"]).unwrap_or([0.0; 3]),
        numbers(&node["rotation"]).unwrap_or([0.0, 0.0, 0.0, 1.0]),
        numbers(&node["scale"]).unwrap_or([1.0; 3]),
    )
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn euler(degrees: [f32; 3]) -> [f32; 4] {
    let axis = |k: usize, d: f32| {
        let h = d.to_radians() / 2.0;
        let mut q = [0.0, 0.0, 0.0, h.cos()];
        q[k] = h.sin();
        q
    };
    quat_mul(quat_mul(axis(2, degrees[2]), axis(1, degrees[1])), axis(0, degrees[0]))
}

pub struct Glb {
    doc: Value,
    bin: Vec<u8>,
}

impl Glb {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        crate::meshes::check_glb(bytes)?;
        let total = (u32::from_le_bytes(bytes[8..12].try_into()?) as usize).min(bytes.len());
        let mut offset = 12;
        let mut doc = None;
        let mut bin = Vec::new();
        while offset + 8 <= total {
            let length = u32::from_le_bytes(bytes[offset..offset + 4].try_into()?) as usize;
            let kind = &bytes[offset + 4..offset + 8];
            ensure!(offset + 8 + length <= total, "the model file is truncated");
            let chunk = &bytes[offset + 8..offset + 8 + length];
            if kind == b"JSON" {
                doc = Some(
                    serde_json::from_slice::<Value>(chunk)
                        .context("the model's scene description is not valid JSON")?,
                );
            } else if kind == b"BIN\0" {
                bin = chunk.to_vec();
            }
            offset += 8 + length.div_ceil(4) * 4;
        }
        let doc = doc.context("the model has no scene description")?;
        let required: Vec<&str> =
            doc["extensionsRequired"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect();
        ensure!(
            !required.iter().any(|x| x.contains("draco")
                || x.contains("meshopt")
                || x.contains("texture_basisu")
                || x.contains("ktx")),
            "this model is compressed ({}); Cascade cannot edit it",
            required.join(", ")
        );
        for buffer in doc["buffers"].as_array().into_iter().flatten().skip(1) {
            ensure!(buffer.is_null(), "this model keeps data in more than one buffer");
        }
        ensure!(
            doc["buffers"].as_array().is_none_or(|b| b.len() <= 1 && b.iter().all(|x| x["uri"].is_null())),
            "this model points at outside files; Cascade only edits self-contained GLB files"
        );
        Ok(Self { doc, bin })
    }

    pub fn write(mut self) -> Result<Vec<u8>> {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.doc["buffers"] = json!([{"byteLength": self.bin.len()}]);
        let mut text = serde_json::to_vec(&self.doc)?;
        while !text.len().is_multiple_of(4) {
            text.push(b' ');
        }
        let total = 12 + 8 + text.len() + 8 + self.bin.len();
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
        out.extend((self.bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(self.bin);
        Ok(out)
    }

    fn list(&mut self, key: &str) -> &mut Vec<Value> {
        if !self.doc[key].is_array() {
            self.doc[key] = json!([]);
        }
        self.doc[key].as_array_mut().expect("array")
    }

    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut view = json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()});
        if let Some(target) = target {
            view["target"] = target.into();
        }
        self.bin.extend_from_slice(bytes);
        let views = self.list("bufferViews");
        views.push(view);
        views.len() - 1
    }

    fn floats(&mut self, data: &[f32], kind: &str, bounds: bool) -> usize {
        let size = match kind {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => 16,
        };
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, (kind != "SCALAR" && kind != "MAT4").then_some(34962));
        let mut accessor = json!({"bufferView": view, "componentType": 5126, "count": data.len() / size, "type": kind});
        if bounds && !data.is_empty() {
            let mut min = vec![f32::MAX; size];
            let mut max = vec![f32::MIN; size];
            for chunk in data.chunks(size) {
                for k in 0..size {
                    min[k] = min[k].min(chunk[k]);
                    max[k] = max[k].max(chunk[k]);
                }
            }
            accessor["min"] = json!(min);
            accessor["max"] = json!(max);
        }
        let accessors = self.list("accessors");
        accessors.push(accessor);
        accessors.len() - 1
    }

    fn joints(&mut self, data: &[u16]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34962));
        let accessors = self.list("accessors");
        accessors.push(json!({"bufferView": view, "componentType": 5123, "count": data.len() / 4, "type": "VEC4"}));
        accessors.len() - 1
    }

    fn read(&self, index: usize) -> Result<(Vec<f32>, usize)> {
        let a = &self.doc["accessors"][index];
        ensure!(a.is_object(), "the model points at a missing accessor");
        ensure!(a["sparse"].is_null(), "the model uses sparse data Cascade cannot edit");
        let size = match a["type"].as_str().unwrap_or_default() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => bail!("the model uses an unsupported data layout {other}"),
        };
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        ensure!(count <= MAX_VERTICES * 3, "the model is too large to edit");
        let component = a["componentType"].as_u64().unwrap_or(0);
        let element = match component {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => bail!("the model uses an unsupported number type"),
        };
        let mut out = vec![0.0f32; count * size];
        let Some(view_index) = a["bufferView"].as_u64() else { return Ok((out, size)) };
        let view = &self.doc["bufferViews"][view_index as usize];
        ensure!(
            view.is_object() && view["buffer"].as_u64().unwrap_or(0) == 0,
            "the model points at data it does not contain"
        );
        let start = view["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"].as_u64().map(|s| s as usize).filter(|s| *s > 0).unwrap_or(element * size);
        let end = view["byteOffset"].as_u64().unwrap_or(0) as usize + view["byteLength"].as_u64().unwrap_or(0) as usize;
        ensure!(
            end <= self.bin.len() && (count == 0 || start + stride * (count - 1) + element * size <= end),
            "the model's data is shorter than it claims"
        );
        let normalized = a["normalized"].as_bool().unwrap_or(false);
        for i in 0..count {
            for k in 0..size {
                let at = start + i * stride + k * element;
                let b = &self.bin[at..at + element];
                let raw = match component {
                    5120 => b[0] as i8 as f32,
                    5121 => b[0] as f32,
                    5122 => i16::from_le_bytes([b[0], b[1]]) as f32,
                    5123 => u16::from_le_bytes([b[0], b[1]]) as f32,
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                    _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                };
                out[i * size + k] = if normalized {
                    match component {
                        5120 => (raw / 127.0).max(-1.0),
                        5121 => raw / 255.0,
                        5122 => (raw / 32767.0).max(-1.0),
                        5123 => raw / 65535.0,
                        _ => raw,
                    }
                } else {
                    raw
                };
            }
        }
        Ok((out, size))
    }

    fn indices(&self, primitive: &Value, count: usize) -> Result<Vec<u32>> {
        match primitive["indices"].as_u64() {
            Some(index) => {
                let (data, _) = self.read(index as usize)?;
                data.into_iter()
                    .map(|v| {
                        let v = v as u32;
                        ensure!((v as usize) < count, "the model has an index outside its vertices");
                        Ok(v)
                    })
                    .collect()
            }
            None => Ok((0..count as u32).collect()),
        }
    }

    fn mesh_nodes(&self) -> Vec<(usize, M4)> {
        let nodes = self.doc["nodes"].as_array().cloned().unwrap_or_default();
        let mut has_parent = vec![false; nodes.len()];
        for node in &nodes {
            for child in node["children"].as_array().into_iter().flatten().filter_map(|c| c.as_u64()) {
                if let Some(slot) = has_parent.get_mut(child as usize) {
                    *slot = true;
                }
            }
        }
        let scene = self.doc["scene"].as_u64().unwrap_or(0) as usize;
        let roots: Vec<usize> = match self.doc["scenes"][scene]["nodes"].as_array() {
            Some(list) => list.iter().filter_map(|v| v.as_u64().map(|v| v as usize)).collect(),
            None => (0..nodes.len()).filter(|i| !has_parent[*i]).collect(),
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut stack: Vec<(usize, M4, usize)> = roots.into_iter().rev().map(|r| (r, I4, 0)).collect();
        while let Some((index, parent, depth)) = stack.pop() {
            if index >= nodes.len() || depth > 64 || !seen.insert(index) {
                continue;
            }
            let world = mul(&parent, &local(&nodes[index]));
            if nodes[index]["mesh"].is_u64() {
                out.push((index, world));
            }
            for child in nodes[index]["children"].as_array().into_iter().flatten().rev().filter_map(|c| c.as_u64()) {
                stack.push((child as usize, world, depth + 1));
            }
        }
        out
    }

    fn surface(&self) -> Result<Vec<[f32; 3]>> {
        let mut points = Vec::new();
        for (node, world) in self.mesh_nodes() {
            let mesh = &self.doc["meshes"][self.doc["nodes"][node]["mesh"].as_u64().unwrap_or(0) as usize];
            for primitive in mesh["primitives"].as_array().into_iter().flatten() {
                let Some(position) = primitive["attributes"]["POSITION"].as_u64() else { continue };
                let (data, _) = self.read(position as usize)?;
                ensure!(
                    points.len() + data.len() / 3 <= MAX_VERTICES,
                    "the model has more than {MAX_VERTICES} vertices"
                );
                points.extend(data.chunks(3).map(|p| point(&world, [p[0], p[1], p[2]])));
            }
        }
        ensure!(!points.is_empty(), "the model has no surfaces");
        Ok(points)
    }

    fn samples(&self, step: f32) -> Result<Vec<[f32; 3]>> {
        let mut out = Vec::new();
        for (node, world) in self.mesh_nodes() {
            let mesh = &self.doc["meshes"][self.doc["nodes"][node]["mesh"].as_u64().unwrap_or(0) as usize];
            for primitive in mesh["primitives"].as_array().into_iter().flatten() {
                if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                    continue;
                }
                let Some(position) = primitive["attributes"]["POSITION"].as_u64() else { continue };
                let placed: Vec<[f32; 3]> =
                    self.read(position as usize)?.0.chunks(3).map(|p| point(&world, [p[0], p[1], p[2]])).collect();
                for t in self.indices(primitive, placed.len())?.chunks(3).filter(|t| t.len() == 3) {
                    let [a, b, c] = [placed[t[0] as usize], placed[t[1] as usize], placed[t[2] as usize]];
                    let longest = length(sub(a, b)).max(length(sub(b, c))).max(length(sub(c, a)));
                    let n = ((longest / step).ceil() as usize).clamp(1, 24);
                    for i in 0..=n {
                        for j in 0..=n - i {
                            let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                            let w = 1.0 - u - v;
                            out.push([0, 1, 2].map(|k| a[k] * w + b[k] * u + c[k] * v));
                        }
                    }
                    ensure!(out.len() <= MAX_VERTICES * 2, "the model is too detailed to outline");
                }
            }
        }
        Ok(out)
    }

    fn node_names(&self) -> BTreeMap<String, usize> {
        let mut names = BTreeMap::new();
        for (i, node) in self.doc["nodes"].as_array().into_iter().flatten().enumerate() {
            if let Some(name) = node["name"].as_str() {
                names.entry(name.to_string()).or_insert(i);
            }
        }
        names
    }
}

fn bounds(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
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

fn spans(values: &[f32], lo: f32, hi: f32) -> String {
    let width = (hi - lo).max(1e-6);
    let mut filled = [false; BINS];
    for v in values {
        filled[(((v - lo) / width) * BINS as f32).clamp(0.0, BINS as f32 - 1.0) as usize] = true;
    }
    let mut last: Option<usize> = None;
    for i in 0..BINS {
        if filled[i] {
            if let Some(previous) = last
                && i - previous <= 3
            {
                filled[previous..i].iter_mut().for_each(|f| *f = true);
            }
            last = Some(i);
        }
    }
    let mut parts = Vec::new();
    let mut i = 0;
    while i < BINS {
        if filled[i] {
            let start = i;
            while i < BINS && filled[i] {
                i += 1;
            }
            parts.push(format!(
                "{:.2}..{:.2}",
                lo + width * start as f32 / BINS as f32,
                lo + width * i as f32 / BINS as f32
            ));
        } else {
            i += 1;
        }
    }
    parts.join(", ")
}

pub fn inspect(bytes: &[u8]) -> Result<String> {
    let glb = Glb::parse(bytes)?;
    let points = glb.surface()?;
    let (min, max) = bounds(&points);
    let mut out = format!(
        "size {:.3} m wide (x) × {:.3} m tall (y) × {:.3} m deep (z); x {:.3}..{:.3}, y {:.3}..{:.3}, z {:.3}..{:.3}; {} vertices\n",
        max[0] - min[0],
        max[1] - min[1],
        max[2] - min[2],
        min[0],
        max[0],
        min[1],
        max[1],
        min[2],
        max[2],
        points.len()
    );
    let parts: Vec<String> = glb
        .mesh_nodes()
        .iter()
        .take(40)
        .map(|(node, _)| glb.doc["nodes"][*node]["name"].as_str().unwrap_or("unnamed").chars().take(40).collect())
        .collect();
    out.push_str(&format!("parts: {}\n", parts.join(", ")));
    let bones: Vec<String> = glb.doc["skins"][0]["joints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|j| j.as_u64())
        .filter_map(|j| glb.doc["nodes"][j as usize]["name"].as_str().map(str::to_string))
        .take(MAX_BONES)
        .collect();
    if bones.is_empty() {
        out.push_str("bones: none (rig it with mesh_rig before animating)\n");
    } else {
        out.push_str(&format!("bones: {}\n", bones.join(", ")));
    }
    let clips: Vec<String> = glb.doc["animations"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, a)| a["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("clip {}", i + 1)))
        .collect();
    if !clips.is_empty() {
        out.push_str(&format!("animations: {}\n", clips.join(", ")));
    }
    let materials: Vec<&str> =
        glb.doc["materials"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()).take(40).collect();
    if !materials.is_empty() {
        out.push_str(&format!("materials: {}\n", materials.join(", ")));
    }
    out.push_str("outline, each slice lists where the surface is along x and along z:\n");
    let height = (max[1] - min[1]).max(1e-6);
    let across = (max[0] - min[0]).min(max[2] - min[2]).max(height / 20.0) / BINS as f32;
    let sampled = glb.samples((height / SLICES as f32 / 2.0).min(across * 2.0))?;
    let mut rows: Vec<Vec<&[f32; 3]>> = vec![Vec::new(); SLICES];
    for p in &sampled {
        rows[(((p[1] - min[1]) / height) * SLICES as f32).clamp(0.0, SLICES as f32 - 1.0) as usize].push(p);
    }
    for (i, row) in rows.iter().enumerate().rev() {
        let y0 = min[1] + height * i as f32 / SLICES as f32;
        let y1 = min[1] + height * (i + 1) as f32 / SLICES as f32;
        if row.is_empty() {
            out.push_str(&format!("y {y0:.2}..{y1:.2}: empty\n"));
            continue;
        }
        let xs: Vec<f32> = row.iter().map(|p| p[0]).collect();
        let zs: Vec<f32> = row.iter().map(|p| p[2]).collect();
        out.push_str(&format!(
            "y {y0:.2}..{y1:.2}: x {} | z {}\n",
            spans(&xs, min[0], max[0]),
            spans(&zs, min[2], max[2])
        ));
    }
    Ok(out)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Bone {
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    pub head: [f32; 3],
    #[serde(default)]
    pub tail: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rig {
    pub model: String,
    pub bones: Vec<Bone>,
}

fn segment_distance(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = sub(b, a);
    let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    length(sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]))
}

fn check_name(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name.len() <= 64 && !name.chars().any(char::is_control),
        "bone names are 1 to 64 visible characters"
    );
    Ok(())
}

pub fn rig(bytes: &[u8], bones: &[Bone]) -> Result<(Vec<u8>, usize)> {
    ensure!(!bones.is_empty() && bones.len() <= MAX_BONES, "a skeleton has 1 to {MAX_BONES} bones");
    let mut glb = Glb::parse(bytes)?;
    let points = glb.surface()?;
    let (min, max) = bounds(&points);
    let size = length(sub(max, min)).max(1e-3);
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();
    let mut parents = Vec::with_capacity(bones.len());
    for (i, bone) in bones.iter().enumerate() {
        check_name(&bone.name)?;
        ensure!(
            bone.head.iter().chain(bone.tail.iter().flatten()).all(|v| v.is_finite() && v.abs() <= size * 10.0 + 10.0),
            "bone {} has a position far outside the model",
            bone.name
        );
        let parent =
            match &bone.parent {
                Some(name) => Some(*index.get(name.as_str()).with_context(|| {
                    format!("bone {} names parent {name}, which must be listed before it", bone.name)
                })?),
                None => None,
            };
        ensure!(index.insert(bone.name.as_str(), i).is_none(), "two bones are named {}", bone.name);
        parents.push(parent);
    }
    let tails: Vec<[f32; 3]> = bones
        .iter()
        .enumerate()
        .map(|(i, bone)| {
            if let Some(tail) = bone.tail {
                return tail;
            }
            let children: Vec<[f32; 3]> =
                parents.iter().enumerate().filter(|(_, p)| **p == Some(i)).map(|(j, _)| bones[j].head).collect();
            if let Some(first) = children.first() {
                return *first;
            }
            match parents[i] {
                Some(p) => {
                    let d = sub(bone.head, bones[p].head);
                    let l = length(d).max(size * 0.02);
                    let n = d.map(|v| v / length(d).max(1e-6));
                    [bone.head[0] + n[0] * l * 0.5, bone.head[1] + n[1] * l * 0.5, bone.head[2] + n[2] * l * 0.5]
                }
                None => [bone.head[0], bone.head[1] + size * 0.1, bone.head[2]],
            }
        })
        .collect();
    let soft = size * 0.015;
    let weigh = |p: [f32; 3]| -> ([u16; 4], [f32; 4]) {
        let mut best = [(f32::MAX, 0usize); 4];
        for (b, bone) in bones.iter().enumerate() {
            let d = segment_distance(p, bone.head, tails[b]);
            if d < best[3].0 {
                best[3] = (d, b);
                best.sort_by(|x, y| x.0.total_cmp(&y.0));
            }
        }
        let mut weights = best.map(|(d, _)| if d == f32::MAX { 0.0 } else { 1.0 / (d + soft).powi(4) });
        let total: f32 = weights.iter().sum();
        if total > 0.0 {
            weights = weights.map(|w| w / total);
        } else {
            weights = [1.0, 0.0, 0.0, 0.0];
        }
        let weights = weights.map(|w| if w < 0.01 { 0.0 } else { w });
        let total: f32 = weights.iter().sum();
        (best.map(|(_, b)| b as u16), weights.map(|w| w / total))
    };
    let mesh_nodes = glb.mesh_nodes();
    let mut new_meshes = Vec::new();
    for (node, world) in &mesh_nodes {
        let mesh_index = glb.doc["nodes"][*node]["mesh"].as_u64().unwrap_or(0) as usize;
        let mut mesh = glb.doc["meshes"][mesh_index].clone();
        let mut kept = Vec::new();
        for primitive in mesh["primitives"].as_array().cloned().unwrap_or_default() {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let Some(position) = primitive["attributes"]["POSITION"].as_u64() else { continue };
            let (data, _) = glb.read(position as usize)?;
            let placed: Vec<[f32; 3]> = data.chunks(3).map(|p| point(world, [p[0], p[1], p[2]])).collect();
            let normals = match primitive["attributes"]["NORMAL"].as_u64() {
                Some(n) => Some(
                    glb.read(n as usize)?
                        .0
                        .chunks(3)
                        .map(|n| normal_of(world, [n[0], n[1], n[2]]))
                        .flat_map(|n| n.into_iter())
                        .collect::<Vec<f32>>(),
                ),
                None => None,
            };
            let mut joints = Vec::with_capacity(placed.len() * 4);
            let mut weights = Vec::with_capacity(placed.len() * 4);
            for p in &placed {
                let (j, w) = weigh(*p);
                joints.extend(j);
                weights.extend(w);
            }
            let flat: Vec<f32> = placed.iter().flat_map(|p| p.iter().copied()).collect();
            let mut primitive = primitive;
            let attributes = primitive["attributes"].as_object_mut().context("a primitive has no attributes")?;
            attributes.remove("TANGENT");
            attributes.retain(|k, _| !k.starts_with("JOINTS_") && !k.starts_with("WEIGHTS_"));
            primitive["attributes"]["POSITION"] = glb.floats(&flat, "VEC3", true).into();
            if let Some(normals) = normals {
                primitive["attributes"]["NORMAL"] = glb.floats(&normals, "VEC3", false).into();
            }
            primitive["attributes"]["JOINTS_0"] = glb.joints(&joints).into();
            primitive["attributes"]["WEIGHTS_0"] = glb.floats(&weights, "VEC4", false).into();
            if let Some(object) = primitive.as_object_mut() {
                object.remove("targets");
            }
            kept.push(primitive);
        }
        if kept.is_empty() {
            continue;
        }
        mesh["primitives"] = Value::Array(kept);
        if let Some(object) = mesh.as_object_mut() {
            object.remove("weights");
        }
        new_meshes.push((*node, mesh));
    }
    ensure!(!new_meshes.is_empty(), "the model has no triangle surfaces to bind");
    let first_joint = glb.doc["nodes"].as_array().map(|n| n.len()).unwrap_or(0);
    let mut scene_nodes = Vec::new();
    for node in glb.list("nodes").iter_mut() {
        if let Some(object) = node.as_object_mut() {
            object.remove("mesh");
        }
    }
    glb.doc["meshes"] = json!([]);
    for (node, mesh) in new_meshes {
        let meshes = glb.list("meshes");
        meshes.push(mesh);
        let mesh_index = meshes.len() - 1;
        let name = glb.doc["nodes"][node]["name"].clone();
        let nodes = glb.list("nodes");
        nodes[node] = json!({"mesh": mesh_index, "skin": 0});
        if !name.is_null() {
            nodes[node]["name"] = name;
        }
        scene_nodes.push(node);
    }
    let moved: HashSet<usize> = scene_nodes.iter().copied().collect();
    for (i, node) in glb.list("nodes").iter_mut().enumerate() {
        let Some(object) = node.as_object_mut() else { continue };
        if !moved.contains(&i) {
            object.remove("skin");
        }
        if let Some(children) = object.get_mut("children").and_then(|c| c.as_array_mut()) {
            children.retain(|c| c.as_u64().is_none_or(|c| !moved.contains(&(c as usize))));
        }
    }
    let mut ibm = Vec::with_capacity(bones.len() * 16);
    for (i, bone) in bones.iter().enumerate() {
        let offset = match parents[i] {
            Some(p) => sub(bone.head, bones[p].head),
            None => bone.head,
        };
        let children: Vec<usize> =
            parents.iter().enumerate().filter(|(_, p)| **p == Some(i)).map(|(j, _)| first_joint + j).collect();
        let mut node = json!({"name": bone.name, "translation": offset});
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        glb.list("nodes").push(node);
        let mut m = I4;
        m[12] = -bone.head[0];
        m[13] = -bone.head[1];
        m[14] = -bone.head[2];
        ibm.extend(m);
        if parents[i].is_none() {
            scene_nodes.push(first_joint + i);
        }
    }
    let ibm = glb.floats(&ibm, "MAT4", false);
    glb.doc["skins"] =
        json!([{"joints": (first_joint..first_joint + bones.len()).collect::<Vec<_>>(), "inverseBindMatrices": ibm}]);
    if let Some(object) = glb.doc.as_object_mut() {
        object.remove("animations");
    }
    let scene = glb.doc["scene"].as_u64().unwrap_or(0) as usize;
    if glb.doc["scenes"][scene].is_null() {
        glb.doc["scenes"] = json!([{}]);
        glb.doc["scene"] = 0.into();
        glb.doc["scenes"][0]["nodes"] = json!(scene_nodes);
    } else {
        glb.doc["scenes"][scene]["nodes"] = json!(scene_nodes);
    }
    let count = bones.len();
    Ok((glb.write()?, count))
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pose {
    #[serde(default)]
    pub rotate: Option<[f32; 3]>,
    #[serde(default, rename = "move")]
    pub shift: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Key {
    pub at: f32,
    pub bones: BTreeMap<String, Pose>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Clip {
    pub model: String,
    pub name: String,
    pub seconds: f32,
    #[serde(default = "yes", rename = "loop")]
    pub looping: bool,
    pub keys: Vec<Key>,
}

fn yes() -> bool {
    true
}

pub fn animate(bytes: &[u8], clip: &Clip) -> Result<(Vec<u8>, Vec<String>)> {
    check_name(&clip.name)?;
    ensure!(clip.seconds.is_finite() && (0.1..=120.0).contains(&clip.seconds), "seconds is 0.1 to 120");
    ensure!(!clip.keys.is_empty() && clip.keys.len() <= MAX_KEYS, "a clip has 1 to {MAX_KEYS} keys");
    let mut glb = Glb::parse(bytes)?;
    let mut targets: BTreeMap<String, usize> = BTreeMap::new();
    for j in glb.doc["skins"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["joints"].as_array().cloned().unwrap_or_default())
        .filter_map(|j| j.as_u64())
    {
        if let Some(name) = glb.doc["nodes"][j as usize]["name"].as_str() {
            targets.entry(name.to_string()).or_insert(j as usize);
        }
    }
    for (name, node) in glb.node_names() {
        targets.entry(name).or_insert(node);
    }
    let mut tracks: BTreeMap<usize, Track> = BTreeMap::new();
    let mut last = -1.0f32;
    for key in &clip.keys {
        ensure!(
            key.at.is_finite() && key.at >= 0.0 && key.at <= clip.seconds + 1e-4,
            "key times are between 0 and seconds"
        );
        ensure!(key.at > last, "keys must be in time order without repeats");
        last = key.at;
        for (name, pose) in &key.bones {
            let node = *targets
                .get(name)
                .with_context(|| format!("the model has no bone named {name}; call mesh_inspect to see its bones"))?;
            ensure!(
                glb.doc["nodes"][node]["matrix"].is_null(),
                "bone {name} is stored as a matrix, which Cascade cannot animate"
            );
            let track = tracks.entry(node).or_default();
            if let Some(rotate) = pose.rotate {
                ensure!(rotate.iter().all(|v| v.is_finite() && v.abs() <= 720.0), "rotate is in degrees, at most 720");
                let rest = numbers(&glb.doc["nodes"][node]["rotation"]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                track.0.push((key.at, quat_mul(rest, euler(rotate))));
            }
            if let Some(shift) = pose.shift {
                ensure!(shift.iter().all(|v| v.is_finite() && v.abs() <= 100.0), "move is in meters, at most 100");
                let rest = numbers(&glb.doc["nodes"][node]["translation"]).unwrap_or([0.0; 3]);
                track.1.push((key.at, [rest[0] + shift[0], rest[1] + shift[1], rest[2] + shift[2]]));
            }
        }
    }
    ensure!(!tracks.is_empty(), "the clip moves no bones");
    let mut channels = Vec::new();
    let mut samplers = Vec::new();
    for (node, (mut rotations, mut translations)) in tracks {
        if clip.looping {
            if let Some(first) = rotations.first().copied()
                && rotations.last().is_some_and(|l| l.0 < clip.seconds - 1e-4)
            {
                rotations.push((clip.seconds, first.1));
            }
            if let Some(first) = translations.first().copied()
                && translations.last().is_some_and(|l| l.0 < clip.seconds - 1e-4)
            {
                translations.push((clip.seconds, first.1));
            }
        }
        for i in 1..rotations.len() {
            let (a, b) = (rotations[i - 1].1, rotations[i].1);
            if a.iter().zip(b.iter()).map(|(x, y)| x * y).sum::<f32>() < 0.0 {
                rotations[i].1 = b.map(|v| -v);
            }
        }
        if !rotations.is_empty() {
            let times: Vec<f32> = rotations.iter().map(|r| r.0).collect();
            let values: Vec<f32> = rotations.iter().flat_map(|r| r.1).collect();
            let input = glb.floats(&times, "SCALAR", true);
            let output = glb.floats(&values, "VEC4", false);
            samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
            channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": "rotation"}}));
        }
        if !translations.is_empty() {
            let times: Vec<f32> = translations.iter().map(|r| r.0).collect();
            let values: Vec<f32> = translations.iter().flat_map(|r| r.1).collect();
            let input = glb.floats(&times, "SCALAR", true);
            let output = glb.floats(&values, "VEC3", false);
            samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
            channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": "translation"}}));
        }
    }
    let name = clip.name.trim().to_string();
    let animations = glb.list("animations");
    animations.retain(|a| a["name"].as_str() != Some(name.as_str()));
    ensure!(animations.len() < MAX_CLIPS, "a model keeps at most {MAX_CLIPS} animations");
    animations.push(json!({"name": name, "channels": channels, "samplers": samplers}));
    let names = animations.iter().filter_map(|a| a["name"].as_str().map(str::to_string)).collect::<Vec<_>>();
    Ok((glb.write()?, names))
}

#[derive(Debug, Clone, Deserialize)]
pub struct Paint {
    pub model: String,
    pub prompt: String,
    #[serde(default)]
    pub materials: Vec<String>,
    #[serde(default)]
    pub tile: Option<f32>,
}

pub fn texture_prompt(prompt: &str) -> String {
    let prompt: String = prompt.chars().filter(|c| !c.is_control()).take(600).collect();
    format!(
        "Seamless tileable square texture of a surface, viewed straight on, evenly lit, no shadows, no perspective, no objects, no text, no border: {}",
        prompt.trim()
    )
}

pub fn paint(bytes: &[u8], image: &[u8], request: &Paint) -> Result<Vec<u8>> {
    let mime = if image.starts_with(b"\x89PNG") {
        "image/png"
    } else if image.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if image.len() > 12 && &image[0..4] == b"RIFF" && &image[8..12] == b"WEBP" {
        "image/webp"
    } else {
        bail!("the image model returned an unreadable picture");
    };
    let mut glb = Glb::parse(bytes)?;
    let points = glb.surface()?;
    let (min, max) = bounds(&points);
    let tile = match request.tile {
        Some(t) => {
            ensure!(t.is_finite() && t > 1e-3 && t <= 1000.0, "tile is the size of one repeat in meters");
            t
        }
        None => ((max[0] - min[0]).max(max[1] - min[1]).max(max[2] - min[2]) / 2.0).max(1e-3),
    };
    let view = glb.view(image, None);
    glb.list("images").push(json!({"bufferView": view, "mimeType": mime, "name": "cascade texture"}));
    let source = glb.doc["images"].as_array().map(|a| a.len() - 1).unwrap_or(0);
    glb.list("samplers").push(json!({"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}));
    let sampler = glb.doc["samplers"].as_array().map(|a| a.len() - 1).unwrap_or(0);
    glb.list("textures").push(json!({"sampler": sampler, "source": source}));
    let texture = glb.doc["textures"].as_array().map(|a| a.len() - 1).unwrap_or(0);
    let wanted: Vec<String> =
        request.materials.iter().map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()).collect();
    let mut chosen = HashSet::new();
    let count = glb.doc["materials"].as_array().map(|a| a.len()).unwrap_or(0);
    for i in 0..count {
        let name = glb.doc["materials"][i]["name"].as_str().unwrap_or_default().to_lowercase();
        if wanted.is_empty() || wanted.contains(&name) {
            chosen.insert(i);
        }
    }
    ensure!(
        wanted.is_empty() || !chosen.is_empty(),
        "the model has no material named {}; call mesh_inspect or leave materials empty",
        request.materials.join(", ")
    );
    let fresh = if wanted.is_empty() {
        glb.list("materials").push(json!({"name": "painted", "pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.7}}));
        let at = glb.doc["materials"].as_array().map(|a| a.len() - 1).unwrap_or(0);
        chosen.insert(at);
        Some(at)
    } else {
        None
    };
    for &i in &chosen {
        let material = &mut glb.doc["materials"][i];
        if !material["pbrMetallicRoughness"].is_object() {
            material["pbrMetallicRoughness"] = json!({});
        }
        material["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": texture, "texCoord": 0});
        material["pbrMetallicRoughness"]["baseColorFactor"] = json!([1.0, 1.0, 1.0, 1.0]);
    }
    let mesh_count = glb.doc["meshes"].as_array().map(|a| a.len()).unwrap_or(0);
    for m in 0..mesh_count {
        let primitive_count = glb.doc["meshes"][m]["primitives"].as_array().map(|a| a.len()).unwrap_or(0);
        for p in 0..primitive_count {
            let primitive = glb.doc["meshes"][m]["primitives"][p].clone();
            let material = match primitive["material"].as_u64() {
                Some(i) => i as usize,
                None => match fresh {
                    Some(at) => {
                        glb.doc["meshes"][m]["primitives"][p]["material"] = at.into();
                        at
                    }
                    None => continue,
                },
            };
            if !chosen.contains(&material) {
                continue;
            }
            let Some(position) = primitive["attributes"]["POSITION"].as_u64() else { continue };
            let (positions, _) = glb.read(position as usize)?;
            let vertex_count = positions.len() / 3;
            let mut normals = match primitive["attributes"]["NORMAL"].as_u64() {
                Some(n) => glb.read(n as usize)?.0,
                None => vec![0.0; positions.len()],
            };
            if primitive["attributes"]["NORMAL"].is_null() {
                let indices = glb.indices(&primitive, vertex_count)?;
                for t in indices.chunks(3).filter(|t| t.len() == 3) {
                    let [a, b, c] = [t[0] as usize * 3, t[1] as usize * 3, t[2] as usize * 3];
                    let n = cross(
                        sub(
                            [positions[b], positions[b + 1], positions[b + 2]],
                            [positions[a], positions[a + 1], positions[a + 2]],
                        ),
                        sub(
                            [positions[c], positions[c + 1], positions[c + 2]],
                            [positions[a], positions[a + 1], positions[a + 2]],
                        ),
                    );
                    for v in [a, b, c] {
                        normals[v] += n[0];
                        normals[v + 1] += n[1];
                        normals[v + 2] += n[2];
                    }
                }
            }
            let mut uv = Vec::with_capacity(vertex_count * 2);
            for v in 0..vertex_count {
                let p = [positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]];
                let n = [normals[v * 3].abs(), normals[v * 3 + 1].abs(), normals[v * 3 + 2].abs()];
                let (u, w) = if n[0] >= n[1] && n[0] >= n[2] {
                    (p[2], p[1])
                } else if n[1] >= n[2] {
                    (p[0], p[2])
                } else {
                    (p[0], p[1])
                };
                uv.push(u / tile);
                uv.push(1.0 - w / tile);
            }
            let accessor = glb.floats(&uv, "VEC2", false);
            glb.doc["meshes"][m]["primitives"][p]["attributes"]["TEXCOORD_0"] = accessor.into();
        }
    }
    glb.write()
}

impl Glb {
    fn picture(&self, texture: usize) -> Option<image::RgbaImage> {
        let source = self.doc["textures"][texture]["source"].as_u64()?;
        let view = self.doc["images"][source as usize]["bufferView"].as_u64()?;
        let v = &self.doc["bufferViews"][view as usize];
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = v["byteLength"].as_u64()? as usize;
        let bytes = self.bin.get(start..start.checked_add(length)?)?;
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let (w, h) = reader.into_dimensions().ok()?;
        if w as u64 * h as u64 > 64 << 20 {
            return None;
        }
        image::load_from_memory(bytes).ok().map(|i| i.to_rgba8())
    }
}

pub fn inspect_counts(bytes: &[u8]) -> Result<(usize, usize)> {
    let glb = Glb::parse(bytes)?;
    let mut vertices = 0;
    let mut triangles = 0;
    for (node, _) in glb.mesh_nodes() {
        let mesh = &glb.doc["meshes"][glb.doc["nodes"][node]["mesh"].as_u64().unwrap_or(0) as usize];
        for primitive in mesh["primitives"].as_array().into_iter().flatten() {
            let Some(position) = primitive["attributes"]["POSITION"].as_u64() else { continue };
            let count = glb.doc["accessors"][position as usize]["count"].as_u64().unwrap_or(0) as usize;
            vertices += count;
            triangles += match primitive["indices"].as_u64() {
                Some(i) => glb.doc["accessors"][i as usize]["count"].as_u64().unwrap_or(0) as usize / 3,
                None => count / 3,
            };
        }
    }
    Ok((vertices, triangles))
}

pub fn soup(bytes: &[u8]) -> Result<crate::studio::Soup> {
    use crate::studio::to_srgb;
    let glb = Glb::parse(bytes)?;
    let mut out = crate::studio::Soup { metallic: 0.0, roughness: 0.6, ..Default::default() };
    let mut loaded: BTreeMap<usize, Option<u32>> = BTreeMap::new();
    let mut first_material = true;
    for (node, world) in glb.mesh_nodes() {
        let mesh = &glb.doc["meshes"][glb.doc["nodes"][node]["mesh"].as_u64().unwrap_or(0) as usize];
        for primitive in mesh["primitives"].as_array().into_iter().flatten() {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let Some(position) = primitive["attributes"]["POSITION"].as_u64() else { continue };
            let (data, _) = glb.read(position as usize)?;
            let count = data.len() / 3;
            ensure!(out.positions.len() + count <= MAX_VERTICES, "the model has more than {MAX_VERTICES} vertices");
            let material = primitive["material"].as_u64().map(|m| &glb.doc["materials"][m as usize]);
            let pbr = material.map(|m| &m["pbrMetallicRoughness"]);
            let factor = pbr.and_then(|p| numbers::<4>(&p["baseColorFactor"])).unwrap_or([1.0; 4]);
            if first_material && let Some(p) = pbr {
                out.metallic = p["metallicFactor"].as_f64().unwrap_or(0.0) as f32;
                out.roughness = p["roughnessFactor"].as_f64().unwrap_or(0.6) as f32;
                first_material = false;
            }
            let tint = match primitive["attributes"]["COLOR_0"].as_u64() {
                Some(c) => {
                    let (colors, size) = glb.read(c as usize)?;
                    Some((colors, size))
                }
                None => None,
            };
            let texture = pbr.and_then(|p| p["baseColorTexture"]["index"].as_u64()).map(|t| t as usize);
            let set = pbr.and_then(|p| p["baseColorTexture"]["texCoord"].as_u64()).unwrap_or(0);
            let uvs = match texture {
                Some(_) => primitive["attributes"][format!("TEXCOORD_{set}")]
                    .as_u64()
                    .map(|u| glb.read(u as usize))
                    .transpose()?
                    .map(|(d, _)| d),
                None => None,
            };
            let texture_id = match (texture, &uvs) {
                (Some(t), Some(_)) => *loaded.entry(t).or_insert_with(|| {
                    glb.picture(t).map(|img| {
                        out.textures.push(img);
                        (out.textures.len() - 1) as u32
                    })
                }),
                _ => None,
            };
            let base = out.positions.len() as u32;
            for i in 0..count {
                out.positions.push(point(&world, [data[i * 3], data[i * 3 + 1], data[i * 3 + 2]]));
                let vertex = match &tint {
                    Some((c, size)) if c.len() >= (i + 1) * size => [c[i * size], c[i * size + 1], c[i * size + 2]],
                    _ => [1.0; 3],
                };
                out.colors.push([0, 1, 2].map(|k| to_srgb(vertex[k] * factor[k])));
                out.uvs.push(match &uvs {
                    Some(u) if u.len() >= (i + 1) * 2 => [u[i * 2], u[i * 2 + 1]],
                    _ => [0.0, 0.0],
                });
            }
            for t in glb.indices(primitive, count)?.chunks(3).filter(|t| t.len() == 3) {
                out.triangles.push([base + t[0], base + t[1], base + t[2]]);
                out.texture_of.push(texture_id.unwrap_or(u32::MAX));
            }
        }
    }
    ensure!(!out.triangles.is_empty(), "the model has no triangle surfaces");
    Ok(out)
}

pub fn replace_base_texture(bytes: &[u8], png: &[u8]) -> Result<Vec<u8>> {
    let mut glb = Glb::parse(bytes)?;
    let view = glb.view(png, None);
    glb.list("images").push(json!({"bufferView": view, "mimeType": "image/png", "name": "painted"}));
    let source = glb.doc["images"].as_array().map(|a| a.len() - 1).unwrap_or(0);
    let sampler = glb.doc["samplers"].as_array().map(|a| !a.is_empty()).unwrap_or(false);
    if !sampler {
        glb.list("samplers").push(json!({"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071}));
    }
    glb.list("textures").push(json!({"sampler": 0, "source": source}));
    let texture = glb.doc["textures"].as_array().map(|a| a.len() - 1).unwrap_or(0);
    let count = glb.doc["materials"].as_array().map(|a| a.len()).unwrap_or(0);
    ensure!(count > 0, "the model has no material to paint");
    for i in 0..count {
        let material = &mut glb.doc["materials"][i];
        if !material["pbrMetallicRoughness"].is_object() {
            material["pbrMetallicRoughness"] = json!({});
        }
        material["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": texture});
        material["pbrMetallicRoughness"]["baseColorFactor"] = json!([1.0, 1.0, 1.0, 1.0]);
    }
    let used: HashSet<u64> = glb.doc["materials"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| {
            [
                m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64(),
                m["normalTexture"]["index"].as_u64(),
                m["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].as_u64(),
            ]
        })
        .flatten()
        .collect();
    let sources: HashSet<u64> = glb.doc["textures"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(i, _)| used.contains(&(*i as u64)))
        .filter_map(|(_, t)| t["source"].as_u64())
        .collect();
    let images = glb.doc["images"].as_array().map(|a| a.len()).unwrap_or(0);
    for i in 0..images {
        if !sources.contains(&(i as u64))
            && let Some(view) = glb.doc["images"][i]["bufferView"].as_u64()
        {
            glb.doc["bufferViews"][view as usize]["byteLength"] = 0.into();
        }
    }
    glb.write()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RigInfo {
    pub kind: String,
    pub arms: String,
    pub height: f32,
    pub facing: f32,
    pub axis: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AutoRig {
    pub model: String,
    #[serde(default)]
    pub kind: Option<String>,
}

pub fn rig_info(bytes: &[u8]) -> Option<RigInfo> {
    let glb = Glb::parse(bytes).ok()?;
    serde_json::from_value(glb.doc["asset"]["extras"]["cascade_rig"].clone()).ok()
}

fn centroid<'a>(points: impl Iterator<Item = &'a [f32; 3]>) -> Option<[f32; 3]> {
    let mut sum = [0.0f64; 3];
    let mut n = 0.0f64;
    for p in points {
        for k in 0..3 {
            sum[k] += p[k] as f64;
        }
        n += 1.0;
    }
    (n > 0.0).then(|| sum.map(|v| (v / n) as f32))
}

fn quantile(mut values: Vec<f32>, q: f32) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    Some(values[((values.len() - 1) as f32 * q).round() as usize])
}

fn bone(name: &str, parent: Option<&str>, head: [f32; 3], tail: Option<[f32; 3]>) -> Bone {
    Bone { name: name.into(), parent: parent.map(str::to_string), head, tail }
}

fn humanoid(points: &[[f32; 3]]) -> Result<(Vec<Bone>, RigInfo)> {
    let (min, max) = bounds(points);
    let h = max[1] - min[1];
    ensure!(h > 1e-4, "the model is flat");
    let y = |f: f32| min[1] + f * h;
    let torso: Vec<&[f32; 3]> = points.iter().filter(|p| p[1] >= y(0.45) && p[1] <= y(0.75)).collect();
    let cx = quantile(torso.iter().map(|p| p[0]).collect(), 0.5).unwrap_or((min[0] + max[0]) / 2.0);
    let cz = quantile(torso.iter().map(|p| p[2]).collect(), 0.5).unwrap_or((min[2] + max[2]) / 2.0);
    let w =
        quantile(points.iter().filter(|p| p[1] >= y(0.5) && p[1] <= y(0.56)).map(|p| (p[0] - cx).abs()).collect(), 0.7)
            .unwrap_or(0.1 * h)
            .clamp(0.05 * h, 0.25 * h);
    let reach = |s: f32| points.iter().filter(|p| p[1] > y(0.45)).map(|p| (p[0] - cx) * s).fold(0.0f32, f32::max);
    let out = reach(1.0).min(reach(-1.0)) > 0.3 * h;
    let feet = |s: f32| centroid(points.iter().filter(|p| p[1] < y(0.06) && (p[0] - cx) * s > 0.01 * h));
    let toes = |s: f32, ankle: [f32; 3]| {
        points
            .iter()
            .filter(|p| p[1] < y(0.06) && (p[0] - cx) * s > 0.01 * h)
            .map(|p| p[2] - ankle[2])
            .fold(0.0f32, |m, d| if d.abs() > m.abs() { d } else { m })
    };
    let ankle_guess = |s: f32| feet(s).unwrap_or([cx + s * 0.1 * h, y(0.04), cz]);
    let lean = toes(1.0, ankle_guess(1.0)) + toes(-1.0, ankle_guess(-1.0));
    let facing = if lean < 0.0 { -1.0 } else { 1.0 };
    let slab = |f: f32| {
        let c = centroid(points.iter().filter(|p| (p[1] - y(f)).abs() < 0.025 * h && (p[0] - cx).abs() < w * 1.1))
            .unwrap_or([cx, y(f), cz]);
        [c[0], y(f), c[2]]
    };
    let snap = |around: [f32; 3], radius: f32, keep: &dyn Fn(&[f32; 3]) -> bool| -> [f32; 3] {
        centroid(points.iter().filter(|p| {
            keep(p)
                && ((p[0] - around[0]).powi(2) + (p[1] - around[1]).powi(2) + (p[2] - around[2]).powi(2)).sqrt()
                    < radius
        }))
        .unwrap_or(around)
    };
    let hips = slab(0.52);
    let spine = slab(0.62);
    let chest = slab(0.72);
    let neck = slab(0.84);
    let head = slab(0.89);
    let mut bones = vec![
        bone("hips", None, hips, None),
        bone("spine", Some("hips"), spine, None),
        bone("chest", Some("spine"), chest, None),
        bone("neck", Some("chest"), neck, None),
        bone("head", Some("neck"), head, Some([head[0], max[1], head[2]])),
    ];
    for (side, x) in [("l", facing), ("r", -facing)] {
        let shoulder = [cx + x * (w * 0.85).max(0.07 * h), y(0.81), chest[2]];
        let outside = move |p: &[f32; 3]| (p[0] - cx) * x > w * 0.9;
        let (elbow, wrist, tip) = if out {
            let tip = points
                .iter()
                .filter(|p| p[1] > y(0.45))
                .max_by(|a, b| ((a[0] - cx) * x).total_cmp(&((b[0] - cx) * x)))
                .copied()
                .unwrap_or(shoulder);
            let d = [tip[0] - shoulder[0], tip[1] - shoulder[1], tip[2] - shoulder[2]];
            let at = |t: f32| [shoulder[0] + d[0] * t, shoulder[1] + d[1] * t, shoulder[2] + d[2] * t];
            let elbow = snap(at(0.45), 0.06 * h, &outside);
            let wrist = snap(at(0.8), 0.05 * h, &outside);
            (elbow, wrist, tip)
        } else {
            let band = |f: f32| move |p: &[f32; 3]| (p[0] - cx) * x > w * 0.9 && (p[1] - y(f)).abs() < 0.04 * h;
            let elbow = snap([cx + x * (w + 0.04 * h), y(0.62), cz], 0.08 * h, &band(0.62));
            let wrist = snap([cx + x * (w + 0.04 * h), y(0.47), cz], 0.08 * h, &band(0.47));
            let tip = [wrist[0], y(0.39), wrist[2]];
            (elbow, wrist, tip)
        };
        let ankle0 = ankle_guess(x);
        let ankle = [ankle0[0], y(0.045), ankle0[2]];
        let knee_band = move |p: &[f32; 3]| (p[0] - cx) * x > 0.0 && (p[1] - y(0.28)).abs() < 0.04 * h;
        let knee = snap([ankle[0], y(0.28), ankle[2]], 0.09 * h, &knee_band);
        let knee = [knee[0], y(0.28), knee[2]];
        let hip = [cx + x * (0.04 * h).max((knee[0] - cx).abs() * 0.85), y(0.5), hips[2]];
        let reach_toe = toes(x, ankle);
        let toe = [
            ankle[0],
            y(0.02),
            ankle[2] + if reach_toe.abs() > 0.03 * h { reach_toe * 0.9 } else { facing * 0.08 * h },
        ];
        let name = |b: &str| format!("{b}.{side}");
        bones.push(bone(&name("shoulder"), Some("chest"), [cx + x * 0.03 * h, y(0.8), chest[2]], Some(shoulder)));
        bones.push(bone(&name("upper_arm"), Some(&name("shoulder")), shoulder, Some(elbow)));
        bones.push(bone(&name("forearm"), Some(&name("upper_arm")), elbow, Some(wrist)));
        bones.push(bone(&name("hand"), Some(&name("forearm")), wrist, Some(tip)));
        bones.push(bone(&name("thigh"), Some("hips"), hip, Some(knee)));
        bones.push(bone(&name("shin"), Some(&name("thigh")), knee, Some(ankle)));
        bones.push(bone(&name("foot"), Some(&name("shin")), ankle, Some(toe)));
    }
    Ok((
        bones,
        RigInfo { kind: "humanoid".into(), arms: if out { "out" } else { "down" }.into(), height: h, facing, axis: 2 },
    ))
}

fn quadruped(points: &[[f32; 3]]) -> Result<(Vec<Bone>, RigInfo)> {
    let (min, max) = bounds(points);
    let h = max[1] - min[1];
    ensure!(h > 1e-4, "the model is flat");
    let axis = if max[2] - min[2] >= max[0] - min[0] { 2 } else { 0 };
    let lat = 2 - axis;
    let (lo, hi) = (min[axis], max[axis]);
    let length = (hi - lo).max(1e-4);
    let top = |from: f32, to: f32| {
        points.iter().filter(|p| p[axis] >= from && p[axis] <= to).map(|p| p[1]).fold(f32::MIN, f32::max)
    };
    let facing = if top(hi - 0.2 * length, hi) >= top(lo, lo + 0.2 * length) { 1.0 } else { -1.0 };
    let t_of = |p: &[f32; 3]| if facing > 0.0 { (p[axis] - lo) / length } else { (hi - p[axis]) / length };
    let along = |t: f32| if facing > 0.0 { lo + t * length } else { hi - t * length };
    let upper: Vec<&[f32; 3]> = points.iter().filter(|p| p[1] > min[1] + 0.4 * h).collect();
    let cl = quantile(upper.iter().map(|p| p[lat]).collect(), 0.5).unwrap_or((min[lat] + max[lat]) / 2.0);
    let yb = quantile(
        points.iter().filter(|p| (0.3..=0.7).contains(&t_of(p)) && p[1] > min[1] + 0.35 * h).map(|p| p[1]).collect(),
        0.5,
    )
    .unwrap_or(min[1] + 0.6 * h);
    let place = |t: f32, y: f32| {
        let mut p = [0.0; 3];
        p[axis] = along(t);
        p[lat] = cl;
        p[1] = y;
        p
    };
    let head = centroid(points.iter().filter(|p| t_of(p) > 0.88 && p[1] > yb)).unwrap_or(place(0.95, yb + 0.15 * h));
    let nose = points.iter().filter(|p| p[1] > yb).max_by(|a, b| t_of(a).total_cmp(&t_of(b))).copied().unwrap_or(head);
    let mut bones = vec![
        bone("hips", None, place(0.22, yb), None),
        bone("spine", Some("hips"), place(0.45, yb), None),
        bone("chest", Some("spine"), place(0.7, yb), None),
        bone("neck", Some("chest"), place(0.84, yb + 0.08 * h), Some(head)),
        bone("head", Some("neck"), head, Some(nose)),
    ];
    if points.iter().any(|p| t_of(p) < 0.06 && p[1] > min[1] + 0.3 * h) {
        let tip = points
            .iter()
            .filter(|p| p[1] > min[1] + 0.25 * h)
            .min_by(|a, b| t_of(a).total_cmp(&t_of(b)))
            .copied()
            .unwrap_or(place(0.0, yb));
        bones.push(bone("tail", Some("hips"), place(0.08, yb), Some(tip)));
    }
    let left = if axis == 2 { facing } else { -facing };
    for (front, end) in [(true, "front"), (false, "back")] {
        for (side, s) in [("l", left), ("r", -left)] {
            let group: Vec<&[f32; 3]> = points
                .iter()
                .filter(|p| p[1] < min[1] + 0.08 * h && (t_of(p) > 0.5) == front && (p[lat] - cl) * s > 0.0)
                .collect();
            let Some(paw) = centroid(group.iter().copied()) else { continue };
            let top_y = yb - 0.1 * h;
            let mut hip = paw;
            hip[1] = top_y;
            let mid_y = (top_y + paw[1]) / 2.0;
            let knee = centroid(points.iter().filter(|p| {
                (p[1] - mid_y).abs() < 0.05 * h
                    && (t_of(p) > 0.5) == front
                    && (p[lat] - cl) * s > 0.0
                    && ((p[axis] - paw[axis]).abs() < 0.15 * length)
            }))
            .unwrap_or([paw[0], mid_y, paw[2]]);
            let knee = [knee[0], mid_y, knee[2]];
            let foot = [paw[0], min[1] + 0.04 * h, paw[2]];
            let mut toe = foot;
            toe[axis] += facing * 0.05 * h;
            let parent = if front { "chest" } else { "hips" };
            let name = |b: &str| format!("{b}.{end}.{side}");
            bones.push(bone(&name("leg"), Some(parent), hip, Some(knee)));
            bones.push(bone(&name("shin"), Some(&name("leg")), knee, Some(foot)));
            bones.push(bone(&name("paw"), Some(&name("shin")), foot, Some(toe)));
        }
    }
    ensure!(
        bones.iter().filter(|b| b.name.starts_with("leg.")).count() >= 2,
        "no legs were found; stand the model on the ground (y up) or rig it by hand with mesh_rig"
    );
    Ok((bones, RigInfo { kind: "quadruped".into(), arms: String::new(), height: h, facing, axis }))
}

pub fn autorig(bytes: &[u8], kind: &str) -> Result<(Vec<u8>, usize, RigInfo)> {
    let glb = Glb::parse(bytes)?;
    let surface = glb.surface()?;
    let (min, max) = bounds(&surface);
    let h = (max[1] - min[1]).max(1e-4);
    let mut points = glb.samples(h / 80.0)?;
    points.extend(surface);
    let (bones, info) = match kind {
        "quadruped" | "animal" | "creature" => quadruped(&points)?,
        "humanoid" | "human" | "biped" | "" => humanoid(&points)?,
        other => bail!("kind is humanoid or quadruped, not {other}"),
    };
    let (rigged, count) = rig(bytes, &bones)?;
    let mut glb = Glb::parse(&rigged)?;
    if !glb.doc["asset"]["extras"].is_object() {
        glb.doc["asset"]["extras"] = json!({});
    }
    glb.doc["asset"]["extras"]["cascade_rig"] = serde_json::to_value(&info)?;
    Ok((glb.write()?, count, info))
}

pub const HUMANOID_PRESETS: [&str; 6] = ["idle", "walk", "run", "jump", "wave", "dance"];
pub const QUADRUPED_PRESETS: [&str; 3] = ["idle", "walk", "run"];

struct Keys {
    keys: BTreeMap<u32, BTreeMap<String, Pose>>,
}

impl Keys {
    fn new() -> Self {
        Self { keys: BTreeMap::new() }
    }

    fn turn(&mut self, at: f32, bone: &str, rotate: [f32; 3]) {
        let slot = self
            .keys
            .entry((at * 1000.0).round() as u32)
            .or_default()
            .entry(bone.to_string())
            .or_insert(Pose { rotate: None, shift: None });
        let old = slot.rotate.unwrap_or([0.0; 3]);
        slot.rotate = Some([old[0] + rotate[0], old[1] + rotate[1], old[2] + rotate[2]]);
    }

    fn shift(&mut self, at: f32, bone: &str, by: [f32; 3]) {
        let slot = self
            .keys
            .entry((at * 1000.0).round() as u32)
            .or_default()
            .entry(bone.to_string())
            .or_insert(Pose { rotate: None, shift: None });
        slot.shift = Some(by);
    }

    fn clip(self, name: &str, seconds: f32, bones: &HashSet<String>) -> Clip {
        let keys = self
            .keys
            .into_iter()
            .map(|(at, poses)| Key {
                at: at as f32 / 1000.0,
                bones: poses.into_iter().filter(|(b, _)| bones.contains(b)).collect(),
            })
            .filter(|k| !k.bones.is_empty())
            .collect();
        Clip { model: String::new(), name: name.into(), seconds, looping: true, keys }
    }
}

fn skin_bones(bytes: &[u8]) -> Result<HashSet<String>> {
    let glb = Glb::parse(bytes)?;
    Ok(glb.doc["skins"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["joints"].as_array().cloned().unwrap_or_default())
        .filter_map(|j| j.as_u64())
        .filter_map(|j| glb.doc["nodes"][j as usize]["name"].as_str().map(str::to_string))
        .collect())
}

pub fn preset(bytes: &[u8], name: &str) -> Result<Clip> {
    let info =
        rig_info(bytes).context("presets need a model rigged by mesh_autorig; rig it first or animate with keys")?;
    let bones = skin_bones(bytes)?;
    let h = info.height.max(0.01);
    let f = info.facing;
    let mut k = Keys::new();
    if info.kind == "quadruped" {
        ensure!(QUADRUPED_PRESETS.contains(&name), "quadruped presets are {}", QUADRUPED_PRESETS.join(", "));
        let pitch = |deg: f32| if info.axis == 2 { [-f * deg, 0.0, 0.0] } else { [0.0, 0.0, f * deg] };
        let legs = [("front", "l", 0.0f32), ("back", "r", 0.0), ("front", "r", 0.5), ("back", "l", 0.5)];
        match name {
            "walk" | "run" => {
                let (seconds, swing, bend) = if name == "walk" { (1.0, 22.0, 30.0) } else { (0.56, 38.0, 55.0) };
                for step in 0..4 {
                    let at = seconds * step as f32 / 4.0;
                    for (end, side, phase) in legs {
                        let phase = if name == "run" {
                            (if end == "front" { 0.0 } else { 0.3 }) + (if side == "l" { 0.0 } else { 0.08 })
                        } else {
                            phase
                        };
                        let u = (step as f32 / 4.0 + phase) * std::f32::consts::TAU;
                        k.turn(at, &format!("leg.{end}.{side}"), pitch(swing * u.cos()));
                        k.turn(at, &format!("shin.{end}.{side}"), pitch(-bend * (0.5 + 0.5 * u.sin()).powi(2)));
                    }
                    let u = step as f32 / 4.0 * std::f32::consts::TAU;
                    k.turn(at, "tail", [0.0, 14.0 * u.sin(), 0.0]);
                    k.turn(at, "head", pitch(4.0 * (2.0 * u).cos()));
                    if name == "run" {
                        k.turn(at, "spine", pitch(6.0 * u.sin()));
                        k.shift(at, "hips", [0.0, 0.03 * h * (2.0 * u).cos().abs(), 0.0]);
                    }
                }
                return Ok(k.clip(name, seconds, &bones));
            }
            _ => {
                for (at, turn, tail) in [(0.0, 0.0, -8.0), (1.0, 10.0, 8.0), (2.0, -6.0, -6.0)] {
                    k.turn(at, "head", [0.0, turn, 0.0]);
                    k.turn(at, "tail", [0.0, tail, 0.0]);
                    k.turn(at, "chest", pitch(if at == 1.0 { 2.0 } else { 0.0 }));
                }
                return Ok(k.clip(name, 3.0, &bones));
            }
        }
    }
    ensure!(HUMANOID_PRESETS.contains(&name), "humanoid presets are {}", HUMANOID_PRESETS.join(", "));
    let out = info.arms == "out";
    let pitch = |deg: f32| [-f * deg, 0.0, 0.0];
    let lean = |deg: f32| [f * deg, 0.0, 0.0];
    let side = |s: &str| if s == "l" { f } else { -f };
    let arm = |s: &str, swing: f32, lower: f32| -> [f32; 3] {
        let x = side(s);
        if out { [0.0, -f * x * swing, -x * lower] } else { pitch(swing) }
    };
    let raise = |s: &str| -> [f32; 3] {
        let x = side(s);
        if out { [0.0, 0.0, x * 60.0] } else { [0.0, 0.0, x * 150.0] }
    };
    let rest_lower = if out { 65.0 } else { 0.0 };
    let (seconds, looped) = match name {
        "walk" => {
            for (at, l, r, knee_l, knee_r, lift) in [
                (0.0, 25.0, -20.0, 5.0, 30.0, 0.0),
                (0.25, 0.0, 0.0, 10.0, 48.0, 0.015),
                (0.5, -20.0, 25.0, 30.0, 5.0, 0.0),
                (0.75, 0.0, 0.0, 48.0, 10.0, 0.015),
            ] {
                k.turn(at, "thigh.l", pitch(l));
                k.turn(at, "thigh.r", pitch(r));
                k.turn(at, "shin.l", pitch(-knee_l));
                k.turn(at, "shin.r", pitch(-knee_r));
                k.turn(at, "upper_arm.l", arm("l", -l * 0.7, rest_lower));
                k.turn(at, "upper_arm.r", arm("r", -r * 0.7, rest_lower));
                k.turn(at, "spine", [0.0, (l - r) * 0.12, 0.0]);
                k.shift(at, "hips", [0.0, lift * h, 0.0]);
            }
            (1.0, true)
        }
        "run" => {
            for (at, l, r, knee_l, knee_r, lift) in [
                (0.0, 50.0, -30.0, 20.0, 60.0, -0.02),
                (0.16, 0.0, 0.0, 30.0, 95.0, 0.03),
                (0.32, -30.0, 50.0, 60.0, 20.0, -0.02),
                (0.48, 0.0, 0.0, 95.0, 30.0, 0.03),
            ] {
                k.turn(at, "thigh.l", pitch(l));
                k.turn(at, "thigh.r", pitch(r));
                k.turn(at, "shin.l", pitch(-knee_l));
                k.turn(at, "shin.r", pitch(-knee_r));
                k.turn(at, "upper_arm.l", arm("l", -l * 0.8, rest_lower));
                k.turn(at, "upper_arm.r", arm("r", -r * 0.8, rest_lower));
                if !out {
                    k.turn(at, "forearm.l", pitch(70.0));
                    k.turn(at, "forearm.r", pitch(70.0));
                }
                k.turn(at, "spine", lean(10.0));
                k.shift(at, "hips", [0.0, lift * h, 0.0]);
            }
            (0.64, true)
        }
        "jump" => {
            for (at, drop, thigh, knee, tilt, swing) in [
                (0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                (0.35, -0.12, 55.0, 100.0, 20.0, -40.0),
                (0.6, 0.12, -5.0, 5.0, 0.0, 150.0),
                (0.85, 0.2, 35.0, 60.0, 5.0, 120.0),
                (1.1, -0.08, 40.0, 70.0, 12.0, 20.0),
                (1.4, 0.0, 0.0, 0.0, 0.0, 0.0),
            ] {
                k.shift(at, "hips", [0.0, drop * h, 0.0]);
                for s in ["l", "r"] {
                    k.turn(at, &format!("thigh.{s}"), pitch(thigh));
                    k.turn(at, &format!("shin.{s}"), pitch(-knee));
                    k.turn(at, &format!("foot.{s}"), pitch(thigh * 0.3 - knee * 0.2));
                    k.turn(
                        at,
                        &format!("upper_arm.{s}"),
                        if out { arm(s, 0.0, rest_lower - swing * 0.4) } else { pitch(swing) },
                    );
                }
                k.turn(at, "spine", lean(tilt));
            }
            (1.4, true)
        }
        "wave" => {
            for (at, up, wave) in [
                (0.0, 0.0, 0.0),
                (0.35, 1.0, 20.0),
                (0.65, 1.0, -20.0),
                (0.95, 1.0, 20.0),
                (1.25, 1.0, -20.0),
                (1.55, 1.0, 0.0),
                (2.0, 0.0, 0.0),
            ] {
                let lift = raise("r");
                k.turn(at, "upper_arm.r", [lift[0] * up, lift[1] * up, lift[2] * up]);
                k.turn(at, "forearm.r", [0.0, 0.0, side("r") * wave]);
                k.turn(at, "upper_arm.l", arm("l", 0.0, rest_lower));
                k.turn(at, "head", [0.0, -side("r") * 8.0 * up, 0.0]);
            }
            (2.2, true)
        }
        "dance" => {
            for (at, sway, dip, which) in
                [(0.0, 1.0, 0.0, 0.0), (0.5, 0.0, 1.0, 0.5), (1.0, -1.0, 0.0, 1.0), (1.5, 0.0, 1.0, 0.5)]
            {
                k.turn(at, "hips", [0.0, 15.0 * sway, 6.0 * sway]);
                k.shift(at, "hips", [0.03 * h * sway, -0.03 * h * dip, 0.0]);
                for s in ["l", "r"] {
                    let bend = if (s == "l") == (sway > 0.0) { 1.0 } else { dip };
                    k.turn(at, &format!("thigh.{s}"), pitch(20.0 * bend));
                    k.turn(at, &format!("shin.{s}"), pitch(-35.0 * bend));
                }
                let lift_l = raise("l");
                let lift_r = raise("r");
                let (a, b) = (1.0 - which, which);
                k.turn(
                    at,
                    "upper_arm.l",
                    [
                        lift_l[0] * a * 0.8,
                        lift_l[1] * a * 0.8,
                        lift_l[2] * a * 0.8 - if out { side("l") * rest_lower * b } else { 0.0 },
                    ],
                );
                k.turn(
                    at,
                    "upper_arm.r",
                    [
                        lift_r[0] * b * 0.8,
                        lift_r[1] * b * 0.8,
                        lift_r[2] * b * 0.8 - if out { side("r") * rest_lower * a } else { 0.0 },
                    ],
                );
                k.turn(at, "head", [0.0, 10.0 * sway, 0.0]);
            }
            (2.0, true)
        }
        _ => {
            for (at, breath, look) in [(0.0, 0.0, 0.0), (1.5, 1.0, 1.0), (3.0, 0.0, 0.0)] {
                k.turn(at, "chest", lean(-2.0 * breath));
                k.turn(at, "head", [0.0, 6.0 * look, 0.0]);
                k.turn(at, "upper_arm.l", arm("l", 2.0 * breath, rest_lower));
                k.turn(at, "upper_arm.r", arm("r", 2.0 * breath, rest_lower));
                k.shift(at, "hips", [0.0, -0.004 * h * breath, 0.0]);
            }
            (3.0, true)
        }
    };
    let mut clip = k.clip(name, seconds, &bones);
    clip.looping = looped;
    Ok(clip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let recipe = crate::shapes::parse(r##"{"title":"Figure","materials":{"skin":{"color":"#c08060"}},"parts":[
            {"name":"torso","shape":"box","size":[0.3,0.5,0.2],"position":[0,1.1,0],"material":"skin"},
            {"name":"leg","shape":"capsule","radius":0.06,"height":0.8,"position":[0.1,0.45,0],"mirror":"x","material":"skin"}
        ]}"##).unwrap();
        crate::shapes::build(&recipe).unwrap().0
    }

    #[test]
    fn rigs_animates_and_paints_a_built_model() {
        let glb = sample();
        assert!(inspect(&glb).unwrap().contains("bones: none"));
        let bones: Vec<Bone> = serde_json::from_str(r#"[{"name":"hips","head":[0,0.85,0]},{"name":"spine","parent":"hips","head":[0,1.1,0]},{"name":"leg.l","parent":"hips","head":[0.1,0.85,0],"tail":[0.1,0.05,0]},{"name":"leg.r","parent":"hips","head":[-0.1,0.85,0],"tail":[-0.1,0.05,0]}]"#).unwrap();
        let (rigged, count) = rig(&glb, &bones).unwrap();
        assert_eq!(count, 4);
        assert!(inspect(&rigged).unwrap().contains("leg.l"));
        let clip: Clip = serde_json::from_str(r#"{"model":"x","name":"walk","seconds":1,"keys":[{"at":0,"bones":{"leg.l":{"rotate":[25,0,0]},"leg.r":{"rotate":[-25,0,0]}}},{"at":0.5,"bones":{"leg.l":{"rotate":[-25,0,0]},"leg.r":{"rotate":[25,0,0]}}}]}"#).unwrap();
        let (animated, clips) = animate(&rigged, &clip).unwrap();
        assert_eq!(clips, vec!["walk".to_string()]);
        let png = [0x89, b'P', b'N', b'G', 0, 0, 0, 0];
        let painted = paint(
            &animated,
            &png,
            &Paint { model: "x".into(), prompt: "wood".into(), materials: vec!["skin".into()], tile: None },
        )
        .unwrap();
        assert!(crate::meshes::check_glb(&painted).is_ok());
        assert!(animate(&glb, &Clip { name: "bad".into(), ..clip }).is_err());
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MaterialEdit {
    pub index: usize,
    #[serde(default)]
    pub color: Option<[f32; 4]>,
    #[serde(default)]
    pub metallic: Option<f32>,
    #[serde(default)]
    pub roughness: Option<f32>,
    #[serde(default)]
    pub emissive: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Edit {
    #[serde(default)]
    pub translate: [f32; 3],
    #[serde(default)]
    pub rotate: [f32; 3],
    #[serde(default = "unit")]
    pub scale: [f32; 3],
    #[serde(default)]
    pub materials: Vec<MaterialEdit>,
}

fn unit() -> [f32; 3] {
    [1.0; 3]
}

#[derive(Debug, Clone, Serialize)]
pub struct MaterialInfo {
    pub index: usize,
    pub name: String,
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub textured: bool,
}

pub fn materials(bytes: &[u8]) -> Result<Vec<MaterialInfo>> {
    let glb = Glb::parse(bytes)?;
    let floats = |v: &Value, n: usize, fallback: f32| -> Vec<f32> {
        (0..n).map(|i| v.get(i).and_then(Value::as_f64).map_or(fallback, |x| x as f32)).collect()
    };
    Ok(glb.doc["materials"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, m)| {
            let pbr = &m["pbrMetallicRoughness"];
            let color = floats(&pbr["baseColorFactor"], 4, 1.0);
            let emissive = floats(&m["emissiveFactor"], 3, 0.0);
            MaterialInfo {
                index,
                name: m["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("Material {}", index + 1)),
                color: [color[0], color[1], color[2], color[3]],
                metallic: pbr["metallicFactor"].as_f64().unwrap_or(1.0) as f32,
                roughness: pbr["roughnessFactor"].as_f64().unwrap_or(1.0) as f32,
                emissive: [emissive[0], emissive[1], emissive[2]],
                textured: !pbr["baseColorTexture"].is_null(),
            }
        })
        .collect())
}

pub fn edit(bytes: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let finite = |v: &[f32]| v.iter().all(|x| x.is_finite());
    ensure!(
        finite(&edit.translate) && finite(&edit.rotate) && finite(&edit.scale),
        "the transform has invalid numbers"
    );
    ensure!(edit.scale.iter().all(|s| s.abs() >= 1e-4 && s.abs() <= 1e4), "scale must be between 0.0001 and 10000");
    ensure!(edit.translate.iter().all(|t| t.abs() <= 1e5), "moves are limited to 100 km");
    ensure!(edit.materials.len() <= 256, "too many material changes");
    let mut glb = Glb::parse(bytes)?;
    let count = glb.doc["materials"].as_array().map_or(0, Vec::len);
    for change in &edit.materials {
        ensure!(change.index < count, "material {} does not exist", change.index + 1);
        let unit_range = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        let material = &mut glb.doc["materials"][change.index];
        if !material["pbrMetallicRoughness"].is_object() {
            material["pbrMetallicRoughness"] = json!({});
        }
        if let Some(c) = change.color {
            ensure!(c.iter().all(|v| unit_range(*v)), "colors are between 0 and 1");
            material["pbrMetallicRoughness"]["baseColorFactor"] = json!(c);
            if c[3] < 1.0 && material["alphaMode"].is_null() {
                material["alphaMode"] = json!("BLEND");
            }
        }
        if let Some(m) = change.metallic {
            ensure!(unit_range(m), "metallic is between 0 and 1");
            material["pbrMetallicRoughness"]["metallicFactor"] = json!(m);
        }
        if let Some(r) = change.roughness {
            ensure!(unit_range(r), "roughness is between 0 and 1");
            material["pbrMetallicRoughness"]["roughnessFactor"] = json!(r);
        }
        if let Some(e) = change.emissive {
            ensure!(e.iter().all(|v| unit_range(*v)), "glow colors are between 0 and 1");
            material["emissiveFactor"] = json!(e);
        }
    }
    let moved = edit.translate != [0.0; 3] || edit.rotate != [0.0; 3] || edit.scale != [1.0; 3];
    if moved {
        let scene = glb.doc["scene"].as_u64().unwrap_or(0) as usize;
        let roots: Vec<Value> = glb.doc["scenes"][scene]["nodes"].as_array().cloned().unwrap_or_default();
        ensure!(!roots.is_empty(), "the model has no scene to move");
        let nodes = glb.list("nodes");
        nodes.push(json!({"name": "Transform", "children": roots, "translation": edit.translate, "rotation": euler(edit.rotate), "scale": edit.scale}));
        let root = nodes.len() - 1;
        glb.doc["scenes"][scene]["nodes"] = json!([root]);
    }
    glb.write()
}
