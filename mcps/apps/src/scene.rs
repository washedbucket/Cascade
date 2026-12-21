//! The 3D editor tools (`get_scene_info`, `get_object_info`, `create_object`, `modify_object`, `delete_object`,
//! `set_material`, `execute_code`, `get_viewport_screenshot`, and the file tools `import_model`, `export_model`,
//! `save_project`, `open_project`), moved here from `cascade-3d-mcp`. `tools(files)` leaves the file tools out when
//! `files` is false . `call` gets a `resolve` function that turns the `path` argument
//! into a path inside the server's folder; the WebAssembly side resolves into the in-memory folder. The viewport picture is a
//! small software renderer (depth buffer, 2x2 supersampling) that needs no GPU.
//!
//!

use crate::{Reply, ToolDef, capped, text};
use modeling::math::{V3, transform_point};
use nrl::pixmap::png;
use serde_json::{Value, json};
use session::Session;

const REPLY: usize = 64 << 10;
const SS: usize = if cfg!(target_arch = "wasm32") { 1 } else { 2 };
const BATCH: usize = 256;

fn fail(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

fn run(session: &mut Session, name: &str, args: Value) -> Result<Value, String> {
    let reply = session.call(name, args).map_err(fail)?;
    let length = reply
        .get(..4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or("the editor's reply is too short")?;
    let header: Value =
        serde_json::from_slice(reply.get(4..4 + length).ok_or("the editor's reply is cut off")?).map_err(fail)?;
    Ok(header["meta"].clone())
}

fn object_id(session: &Session, arguments: &Value) -> Result<u32, String> {
    if let Some(id) = arguments.get("id").and_then(Value::as_u64) {
        return Ok(id as u32);
    }
    let name = text(arguments, "name").map_err(|_| "name the object with id or name".to_string())?;
    session
        .editor
        .scene
        .objects
        .iter()
        .find(|o| o.name == name)
        .map(|o| o.id)
        .ok_or_else(|| format!("there is no object named {name}"))
}

fn summary(session: &Session) -> Value {
    let s = &session.editor.scene;
    json!({
        "objects": s.objects.iter().map(|o| json!({
            "id": o.id, "name": o.name, "visible": o.visible,
            "location": o.location, "rotation": o.rotation, "scale": o.scale,
            "verts": o.mesh.verts.len(), "faces": o.mesh.faces.len(),
            "materials": o.mesh.faces.iter().map(|f| f.material).collect::<std::collections::BTreeSet<_>>(),
        })).collect::<Vec<_>>(),
        "materials": s.materials.iter().enumerate().map(|(i, m)| json!({ "index": i, "name": m.name, "color": m.color, "metallic": m.metallic, "roughness": m.roughness, "emissive": m.emissive })).collect::<Vec<_>>(),
        "active": session.editor.active,
        "mode": if session.editor.editing { "edit" } else { "object" },
    })
}

fn object_info(session: &Session, id: u32) -> Result<Value, String> {
    let o =
        session.editor.scene.objects.iter().find(|o| o.id == id).ok_or_else(|| format!("there is no object {id}"))?;
    let m = o.matrix();
    let world: Vec<V3> = o.mesh.verts.iter().map(|&p| transform_point(&m, p)).collect();
    let (lo, hi) = bounds(&world);
    Ok(json!({
        "id": o.id, "name": o.name, "visible": o.visible,
        "location": o.location, "rotation": o.rotation, "scale": o.scale,
        "verts": o.mesh.verts.len(), "faces": o.mesh.faces.len(), "triangles": o.mesh.triangle_count(),
        "world_bounds": { "min": lo, "max": hi },
        "modifiers": o.modifiers.iter().map(|s| json!({ "id": s.id, "enabled": s.enabled, "modifier": s.modifier })).collect::<Vec<_>>(),
    }))
}

fn bounds(points: &[V3]) -> (V3, V3) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] { ([-1.0; 3], [1.0; 3]) } else { (lo, hi) }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn screenshot(session: &Session, view: &str, width: u32, height: u32) -> Vec<u8> {
    let forward: V3 = match view {
        "front" => [0.0, 0.0, -1.0],
        "back" => [0.0, 0.0, 1.0],
        "left" => [1.0, 0.0, 0.0],
        "right" => [-1.0, 0.0, 0.0],
        "top" => [0.0, -1.0, 0.0],
        "bottom" => [0.0, 1.0, 0.0],
        _ => unit([-1.0, -0.8, -1.0]),
    };
    let up_hint: V3 = if forward[1].abs() > 0.99 { [0.0, 0.0, -forward[1]] } else { [0.0, 1.0, 0.0] };
    let right = unit(cross(forward, up_hint));
    let up = cross(right, forward);
    let scene = &session.editor.scene;
    let mut tris: Vec<([V3; 3], [f32; 4])> = Vec::new();
    for o in scene.objects.iter().filter(|o| o.visible) {
        let m = o.matrix();
        let mesh = modeling::modifiers::evaluate(&o.mesh, &o.stack()).unwrap_or_else(|_| o.mesh.clone());
        let world: Vec<V3> = mesh.verts.iter().map(|&p| transform_point(&m, p)).collect();
        for (f, face) in mesh.faces.iter().enumerate() {
            let color = scene.materials.get(face.material as usize).map(|m| m.color).unwrap_or([0.8, 0.8, 0.8, 1.0]);
            for [a, b, c] in mesh.triangulate(f) {
                let (Some(&a), Some(&b), Some(&c)) = (face.v.get(a), face.v.get(b), face.v.get(c)) else { continue };
                let (Some(&a), Some(&b), Some(&c)) =
                    (world.get(a as usize), world.get(b as usize), world.get(c as usize))
                else {
                    continue;
                };
                tris.push(([a, b, c], color));
            }
        }
    }
    let flat: Vec<V3> = tris.iter().flat_map(|t| t.0).collect();
    let project = |p: V3| (dot(p, right), dot(p, up));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &p in &flat {
        let (x, y) = project(p);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if flat.is_empty() {
        (x0, y0, x1, y1) = (-1.0, -1.0, 1.0, 1.0);
    }
    let span = (x1 - x0).max(y1 - y0).max(1e-4);
    let scale = 0.85 * width.min(height) as f32 / span;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let to_screen = |p: V3| {
        let (x, y) = project(p);
        (width as f32 / 2.0 + (x - cx) * scale, height as f32 / 2.0 - (y - cy) * scale)
    };
    let (w, h) = (width as usize * SS, height as usize * SS);
    let mut color_buf = vec![[0.16f32, 0.16, 0.17]; w * h];
    let mut depth_buf = vec![f32::INFINITY; w * h];
    let light = unit([-forward[0] + 0.3 * up[0], -forward[1] + 0.3 * up[1], -forward[2] + 0.3 * up[2]]);
    for ([a, b, c], color) in &tris {
        let normal = unit(cross(sub(*b, *a), sub(*c, *a)));
        let shade = 0.25 + 0.75 * dot(normal, light).abs();
        let rgb = [color[0] * shade, color[1] * shade, color[2] * shade];
        let s = [*a, *b, *c].map(|p| {
            let (x, y) = to_screen(p);
            (x * SS as f32, y * SS as f32, dot(p, forward))
        });
        let area = (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
        if area.abs() < 1e-9 {
            continue;
        }
        let x0 = s.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let x1 = (s.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as usize).min(w);
        let y0 = s.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = (s.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let edge =
                    |i: usize, j: usize| ((s[j].0 - s[i].0) * (py - s[i].1) - (px - s[i].0) * (s[j].1 - s[i].1)) / area;
                let (l0, l1, l2) = (edge(1, 2), edge(2, 0), edge(0, 1));
                if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                    continue;
                }
                let z = l0 * s[0].2 + l1 * s[1].2 + l2 * s[2].2;
                let k = y * w + x;
                if z < depth_buf[k] {
                    depth_buf[k] = z;
                    color_buf[k] = rgb;
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height as usize {
        for x in 0..width as usize {
            let mut sum = [0.0f32; 3];
            for dy in 0..SS {
                for dx in 0..SS {
                    let c = color_buf[(y * SS + dy) * w + x * SS + dx];
                    (0..3).for_each(|i| sum[i] += c[i]);
                }
            }
            let n = (SS * SS) as f32;
            rgba.extend(sum.map(|v| (v / n).clamp(0.0, 1.0).powf(1.0 / 2.2).mul_add(255.0, 0.5) as u8));
            rgba.push(255);
        }
    }
    png::encode(width, height, &rgba)
}

pub fn tools(files: bool) -> Vec<ToolDef> {
    let id = json!({ "type": "integer", "description": "The object's id (from get_scene_info)." });
    let name = json!({ "type": "string", "description": "The object's name, when no id is given." });
    let vec3 = json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 });
    let color = json!({ "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 1 }, "minItems": 3, "maxItems": 4, "description": "RGB(A), 0 to 1." });
    let path = json!({ "type": "string", "description": "A file path relative to the folder the server runs in." });
    let mut tools = vec![
        ToolDef {
            name: "get_scene_info",
            description: "The scene: every object (id, name, transform, size) and every material. Y is up.",
            schema: json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "get_object_info",
            description: "One object in detail: transform, world bounds, counts and modifiers.",
            schema: json!({ "type": "object", "properties": { "id": id, "name": name } }),
        },
        ToolDef {
            name: "create_object",
            description: "Add a primitive and return its id. Kinds: cube, plane, circle, sphere, cylinder, cone, ico_sphere, grid, torus. Optional: size, radius, depth, segments, rings, location, rotation (degrees), scale, name, color.",
            schema: json!({ "type": "object", "properties": {
                "kind": { "type": "string" }, "size": { "type": "number" }, "radius": { "type": "number" }, "depth": { "type": "number" },
                "segments": { "type": "integer" }, "rings": { "type": "integer" },
                "location": vec3, "rotation": vec3, "scale": vec3, "name": { "type": "string" }, "color": color,
            }, "required": ["kind"] }),
        },
        ToolDef {
            name: "modify_object",
            description: "Change an object's location, rotation (degrees), scale, name or visibility.",
            schema: json!({ "type": "object", "properties": { "id": id, "name": name, "location": vec3, "rotation": vec3, "scale": vec3, "rename": { "type": "string" }, "visible": { "type": "boolean" } } }),
        },
        ToolDef {
            name: "delete_object",
            description: "Delete an object.",
            schema: json!({ "type": "object", "properties": { "id": id, "name": name } }),
        },
        ToolDef {
            name: "set_material",
            description: "Give an object a material (all its faces): a new one, or the existing material `material` (index). Optional color, metallic, roughness, emissive, material_name.",
            schema: json!({ "type": "object", "properties": { "id": id, "name": name, "material": { "type": "integer" }, "material_name": { "type": "string" }, "color": color, "metallic": { "type": "number" }, "roughness": { "type": "number" }, "emissive": vec3 } }),
        },
        ToolDef {
            name: "execute_code",
            description: "Run a list of raw editor commands in order, as one step: if any fails, the scene goes back to how it was before the list. Each item is {command, arguments}. Commands: \
add {kind, ...}; mode {mode: object|edit, select: vert|edge|face}; select {how, ids}; select_all {action}; \
transform {kind: move|rotate|scale, vector, axis, angle, pivot, commit: true}; edit {op: extrude|inset|bevel|loop_cut|subdivide|merge|dissolve|fill|bridge|flip|shade|duplicate|separate|triangulate|poke|spin|delete, ...}; \
object {action: delete|duplicate|rename|visible|set|apply_transform|join|shade|activate, id}; modifier {action: add|remove|move|toggle|set|apply, ...}; \
material {action: add|set|assign|remove, index, ...}; uv {...}; undo; redo; state.",
            schema: json!({ "type": "object", "properties": { "commands": { "type": "array", "items": { "type": "object", "properties": { "command": { "type": "string" }, "arguments": { "type": "object" } }, "required": ["command"] } } }, "required": ["commands"] }),
        },
        ToolDef {
            name: "get_viewport_screenshot",
            description: "A picture of the scene (PNG), fitted to its objects. view: front, back, left, right, top, bottom, or three_quarter (the default).",
            schema: json!({ "type": "object", "properties": { "view": { "type": "string" }, "width": { "type": "integer", "minimum": 64, "maximum": 2048 }, "height": { "type": "integer", "minimum": 64, "maximum": 2048 } } }),
        },
        ToolDef {
            name: "import_model",
            description: "Import a model file (glTF/GLB, OBJ, STL, PLY, FBX) into the scene. up: y or z; scale.",
            schema: json!({ "type": "object", "properties": { "path": path, "up": { "type": "string" }, "scale": { "type": "number" } }, "required": ["path"] }),
        },
        ToolDef {
            name: "export_model",
            description: "Export the scene (or only the selection) to a model file; the format follows the extension.",
            schema: json!({ "type": "object", "properties": { "path": path, "up": { "type": "string" }, "scale": { "type": "number" }, "selected_only": { "type": "boolean" } }, "required": ["path"] }),
        },
        ToolDef {
            name: "save_project",
            description: "Save the editor project (.sedit).",
            schema: json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        },
        ToolDef {
            name: "open_project",
            description: "Open an editor project (.sedit), replacing the scene.",
            schema: json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        },
    ];
    if !files {
        tools.retain(|t| !matches!(t.name, "import_model" | "export_model" | "save_project" | "open_project"));
    }
    tools
}

pub fn call(
    session: &mut Session,
    tool: &str,
    arguments: &Value,
    resolve: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Reply, String> {
    let file = |action: &str| -> Result<Value, String> {
        let mut call = arguments.clone();
        call["action"] = Value::from(action);
        call["path"] = Value::from(resolve(text(arguments, "path")?)?);
        Ok(call)
    };
    let reply = match tool {
        "get_scene_info" => summary(&*session),
        "get_object_info" => object_info(&*session, object_id(&*session, arguments)?)?,
        "create_object" => {
            let mut args = arguments.clone();
            for key in ["rotation", "scale", "name", "color"] {
                args.as_object_mut().map(|o| o.remove(key));
            }
            run(session, "add", args)?;
            let id = session.editor.active.ok_or("the editor made no object")?;
            let mut set = json!({ "action": "set", "id": id });
            for key in ["rotation", "scale"] {
                if let Some(v) = arguments.get(key) {
                    set[key] = v.clone();
                }
            }
            if set.as_object().is_some_and(|o| o.len() > 2) {
                run(session, "object", set)?;
            }
            if let Some(n) = arguments.get("name") {
                run(session, "object", json!({ "action": "rename", "id": id, "name": n }))?;
            }
            if let Some(c) = arguments.get("color") {
                set_material(session, id, &json!({ "color": c }))?;
            }
            object_info(&*session, id)?
        }
        "modify_object" => {
            let id = object_id(&*session, arguments)?;
            let mut set = json!({ "action": "set", "id": id });
            for key in ["location", "rotation", "scale"] {
                if let Some(v) = arguments.get(key) {
                    set[key] = v.clone();
                }
            }
            if set.as_object().is_some_and(|o| o.len() > 2) {
                run(session, "object", set)?;
            }
            if let Some(n) = arguments.get("rename") {
                run(session, "object", json!({ "action": "rename", "id": id, "name": n }))?;
            }
            if let Some(v) = arguments.get("visible").and_then(Value::as_bool) {
                run(session, "object", json!({ "action": "visible", "id": id, "visible": v }))?;
            }
            object_info(&*session, id)?
        }
        "delete_object" => {
            let id = object_id(&*session, arguments)?;
            run(session, "object", json!({ "action": "delete", "id": id }))?;
            summary(&*session)
        }
        "set_material" => {
            let id = object_id(&*session, arguments)?;
            set_material(session, id, arguments)?;
            summary(&*session)["materials"].clone()
        }
        "execute_code" => {
            let commands = arguments.get("commands").and_then(Value::as_array).ok_or("commands must be a list")?;
            if commands.len() > BATCH {
                return Err(format!("at most {BATCH} commands at once"));
            }
            let before = (
                session.editor.scene.clone(),
                session.editor.active,
                session.editor.selected.clone(),
                session.editor.editing,
            );
            let mut last = Value::Null;
            for (i, c) in commands.iter().enumerate() {
                let result = text(c, "command")
                    .and_then(|name| run(session, name, c.get("arguments").cloned().unwrap_or(Value::Null)));
                match result {
                    Ok(meta) => last = meta,
                    Err(e) => {
                        let e2 = &mut session.editor;
                        (e2.scene, e2.active, e2.selected, e2.editing) = before;
                        e2.sel.clear();
                        let _ = run(session, "mode", json!({ "mode": "object" }));
                        return Err(format!("command {} failed, nothing was changed: {e}", i + 1));
                    }
                }
            }
            last
        }
        "get_viewport_screenshot" => {
            let size =
                |k: &str, d: u64, max: u64| arguments.get(k).and_then(Value::as_u64).unwrap_or(d).clamp(64, max) as u32;
            let (width, height) = (size("width", 320, 1024), size("height", 240, 768));
            return Ok(Reply::Png(screenshot(
                &*session,
                arguments.get("view").and_then(Value::as_str).unwrap_or(""),
                width,
                height,
            )));
        }
        "import_model" => run(session, "file", file("import")?)?,
        "export_model" => run(session, "file", file("export")?)?,
        "save_project" => run(session, "file", file("save")?)?,
        _ => run(session, "file", file("open")?)?,
    };
    Ok(Reply::Text(capped(reply.to_string(), REPLY)))
}

fn set_material(session: &mut Session, id: u32, arguments: &Value) -> Result<(), String> {
    let index = match arguments.get("material").and_then(Value::as_u64) {
        Some(i) => i,
        None => {
            let name = arguments.get("material_name").and_then(Value::as_str).unwrap_or("Material");
            run(session, "material", json!({ "action": "add", "name": name }))?;
            session.editor.scene.materials.len() as u64 - 1
        }
    };
    let mut set = json!({ "action": "set", "index": index });
    for key in ["color", "metallic", "roughness", "emissive"] {
        if let Some(v) = arguments.get(key) {
            set[key] = v.clone();
        }
    }
    if let Some(c) = set.get("color").and_then(Value::as_array).filter(|c| c.len() == 3) {
        let mut c = c.clone();
        c.push(Value::from(1.0));
        set["color"] = Value::from(c);
    }
    if set.as_object().is_some_and(|o| o.len() > 2) {
        run(session, "material", set)?;
    }
    run(session, "object", json!({ "action": "activate", "id": id }))?;
    run(session, "material", json!({ "action": "assign", "index": index }))?;
    Ok(())
}
