//! The `draw` tool: rectangles, circles, ellipses, paths and text drawn with Nrl onto a pixmap and returned as a PNG
//! (`call`), and its description and schema (`tools`). Moved here from the `cascade-nrl-mcp` program unchanged.
//! Text is drawn with Nrl's own Cascade Sans, so the picture is the same everywhere.
//!
//!

use crate::{Reply, ToolDef};
use nrl::canvas::{Canvas, Paint};
use nrl::geometry::{Color, point, rect};
use nrl::path::Path;
use nrl::pixmap::Pixmap;
use serde_json::{Value, json};

const OPS: usize = 10_000;

fn num(v: &Value, key: &str) -> f32 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

fn color(v: &Value, key: &str, default: Color) -> Result<Color, String> {
    match v.get(key).and_then(Value::as_str) {
        Some(text) => Color::parse(text)
            .ok_or_else(|| format!("{text} is not a color (use #rgb, #rrggbb, #rrggbbaa or a basic name)")),
        None => Ok(default),
    }
}

fn path(d: &Value) -> Result<Path, String> {
    let mut p = Path::new();
    for step in d.as_array().ok_or("d must be a list of steps")? {
        let step = step.as_array().ok_or("each step is a list such as [\"L\", x, y]")?;
        let n: Vec<f32> = step.iter().skip(1).map(|v| v.as_f64().unwrap_or(0.0) as f32).collect();
        let need = |k: usize| if n.len() == k { Ok(()) } else { Err(format!("a {} step needs {k} numbers", step[0])) };
        match step.first().and_then(Value::as_str) {
            Some("M") => need(2).map(|_| {
                p.move_to(n[0], n[1]);
            })?,
            Some("L") => need(2).map(|_| {
                p.line_to(n[0], n[1]);
            })?,
            Some("Q") => need(4).map(|_| {
                p.quad_to(n[0], n[1], n[2], n[3]);
            })?,
            Some("C") => need(6).map(|_| {
                p.cubic_to(n[0], n[1], n[2], n[3], n[4], n[5]);
            })?,
            Some("Z") => {
                p.close();
            }
            other => return Err(format!("unknown path step {other:?}")),
        }
    }
    Ok(p)
}

pub fn call(arguments: &Value) -> Result<Reply, String> {
    let size = |k: &str| arguments.get(k).and_then(Value::as_u64).unwrap_or(512).clamp(1, 4096) as u32;
    let mut pixmap = Pixmap::new(size("width"), size("height"));
    let ops = arguments.get("ops").and_then(Value::as_array).ok_or("ops must be a list")?;
    if ops.len() > OPS {
        return Err(format!("at most {OPS} operations"));
    }
    let font = if ops.iter().any(|o| o.get("op").and_then(Value::as_str) == Some("text")) {
        nrl::font::Font::parse(include_bytes!("../../../../Nrl/assets/fonts/cascade-sans-400.ttf").to_vec())
    } else {
        None
    };
    let mut canvas = Canvas::new(&mut pixmap);
    canvas.clear(color(arguments, "background", Color::WHITE)?);
    for o in ops {
        let fill = color(o, "fill", Color::BLACK)?;
        let shape = match o.get("op").and_then(Value::as_str) {
            Some("rect") => {
                Path::rounded_rect(rect(num(o, "x"), num(o, "y"), num(o, "w"), num(o, "h")), num(o, "radius"))
            }
            Some("circle") => Path::circle(point(num(o, "x"), num(o, "y")), num(o, "r")),
            Some("ellipse") => Path::ellipse(point(num(o, "x"), num(o, "y")), num(o, "rx"), num(o, "ry")),
            Some("path") => path(o.get("d").unwrap_or(&Value::Null))?,
            Some("text") => {
                let font = font.as_ref().ok_or("the built-in font could not be read")?;
                let size = o.get("size").and_then(Value::as_f64).unwrap_or(16.0) as f32;
                canvas.draw_text(
                    font,
                    size.clamp(1.0, 512.0),
                    point(num(o, "x"), num(o, "y")),
                    o.get("text").and_then(Value::as_str).unwrap_or(""),
                    fill,
                );
                continue;
            }
            other => return Err(format!("unknown op {other:?}; use rect, circle, ellipse, path or text")),
        };
        if o.get("fill").is_some() || o.get("stroke").is_none() {
            canvas.fill_path(&shape, &Paint::Solid(fill));
        }
        if o.get("stroke").is_some() {
            canvas.stroke_path(&shape, num(o, "width").max(0.1), &Paint::Solid(color(o, "stroke", Color::BLACK)?));
        }
    }
    drop(canvas);
    Ok(Reply::Png(pixmap.encode_png()))
}

pub fn tools() -> Vec<ToolDef> {
    vec![ToolDef {
        name: "draw",
        description: "Draw a picture and get it back as a PNG. ops, in order: \
{op: rect, x, y, w, h, radius}; {op: circle, x, y, r}; {op: ellipse, x, y, rx, ry}; \
{op: path, d: [[\"M\",x,y],[\"L\",x,y],[\"Q\",cx,cy,x,y],[\"C\",c1x,c1y,c2x,c2y,x,y],[\"Z\"]]}; {op: text, x, y (baseline), size, text, fill}. \
Shapes take fill and/or stroke (CSS colors such as #3366ff) and width for the stroke.",
        schema: json!({ "type": "object", "properties": {
            "width": { "type": "integer", "minimum": 1, "maximum": 4096 }, "height": { "type": "integer", "minimum": 1, "maximum": 4096 },
            "background": { "type": "string" }, "ops": { "type": "array", "items": { "type": "object" } },
        }, "required": ["ops"] }),
    }]
}
