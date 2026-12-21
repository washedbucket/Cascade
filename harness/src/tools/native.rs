//! Native tool calling: the tool catalog in the format models with built-in tool calling expect, limited to what is
//! switched on.

use crate::api::ToolSpec;
use serde_json::{Value, json};

pub struct Enabled {
    pub web: bool,
    pub delegate: bool,
    pub code: bool,
    pub pages: bool,
    pub work: bool,
    pub build: bool,
    pub paint: bool,
    pub computer: bool,
    pub media: bool,
    pub sounds: bool,
    pub voice: bool,
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn spec(name: &'static str, description: &'static str, schema: Value) -> ToolSpec {
    ToolSpec { name, description, schema }
}

/// Prints every tool, one per line, whether or not the current settings turn it on.
pub fn print_catalog() {
    let all = Enabled {
        web: true,
        delegate: true,
        code: true,
        pages: true,
        work: true,
        build: true,
        paint: true,
        computer: true,
        media: true,
        sounds: true,
        voice: true,
    };
    for tool in catalog(&all) {
        println!("{}\t{}", tool.name, tool.description);
    }
}

pub fn catalog(enabled: &Enabled) -> Vec<ToolSpec> {
    let text = json!({"type": "string"});
    let mut tools = Vec::new();
    if enabled.web {
        tools.push(spec(
            "web_search",
            "Search the web with public search words only.",
            object(json!({"query": text}), &["query"]),
        ));
        tools.push(spec(
            "web_fetch",
            "Read up to 4 HTTPS pages.",
            object(json!({"urls": {"type": "array", "items": text, "minItems": 1, "maxItems": 4}}), &["urls"]),
        ));
    }
    if enabled.delegate {
        let task = object(json!({"title": text, "task": text, "model": text, "agent": text}), &["task"]);
        tools.push(spec(
            "delegate",
            "Hand up to 4 independent tasks to subagents that see only the task text.",
            object(json!({"tasks": {"type": "array", "items": task, "minItems": 1, "maxItems": 4}}), &["tasks"]),
        ));
    }
    if enabled.code {
        tools.push(spec(
            "code_find",
            "Find the functions and types that answer a question about this workspace's code.",
            object(json!({"question": text}), &["question"]),
        ));
        tools.push(spec(
            "code_api",
            "List what a file defines, without bodies.",
            object(json!({"path": text}), &["path"]),
        ));
        tools.push(spec("code_trace", "Follow the callers or callees of a symbol.", object(json!({"symbol": text, "direction": {"type": "string", "enum": ["callers", "callees"]}, "depth": {"type": "integer", "minimum": 1, "maximum": 4}}), &["symbol"])));
        tools.push(spec(
            "code_grep",
            "Find every match of a regular expression, grouped by enclosing function.",
            object(json!({"pattern": text}), &["pattern"]),
        ));
        tools.push(spec("code_map", "Get a short tour of the repository.", object(json!({}), &[])));
    }
    if enabled.work {
        tools.push(spec("file_read", "Read a workspace file with line numbers.", object(json!({"path": text, "offset": {"type": "integer", "minimum": 1}, "limit": {"type": "integer", "minimum": 1}}), &["path"])));
        tools.push(spec("file_list", "List a workspace folder.", object(json!({"path": text}), &[])));
        tools.push(spec(
            "file_write",
            "Create or fully rewrite a workspace file.",
            object(json!({"path": text, "content": text}), &["path", "content"]),
        ));
        tools.push(spec("file_edit", "Replace exact text in a workspace file; the old text must match once unless all is true. Pass edits (a list of old, new and all) to change several places in one file; all apply or none does.", object(json!({"path": text, "old": text, "new": text, "all": {"type": "boolean"}, "edits": {"type": "array", "items": {"type": "object", "properties": {"old": text, "new": text, "all": {"type": "boolean"}}, "required": ["old", "new"]}, "maxItems": 20}}), &["path"])));
        tools.push(spec(
            "file_glob",
            "List workspace files whose path matches a glob pattern such as **/*.rs.",
            object(json!({"pattern": text, "path": text}), &["pattern"]),
        ));
        tools.push(spec("command_run", "Run a program with arguments in the sandbox, without a shell.", object(json!({"argv": {"type": "array", "items": text, "minItems": 1}, "seconds": {"type": "integer", "minimum": 1}, "network": {"type": "boolean"}}), &["argv"])));
        let item = object(
            json!({"text": text, "status": {"type": "string", "enum": ["pending", "active", "done"]}}),
            &["text", "status"],
        );
        tools.push(spec(
            "task_list",
            "Replace the task list for this run; keep one task active and mark finished ones done.",
            object(json!({"items": {"type": "array", "items": item, "maxItems": 50}}), &["items"]),
        ));
    }
    if enabled.build {
        let number = json!({"type": "number"});
        let vector = json!({"type": "array", "items": number, "minItems": 3, "maxItems": 3});
        let part = json!({"type": "object", "description": "a shape part, or a group with its own parts; see the mesh_build instructions for the fields", "properties": {"name": text, "shape": {"type": "string", "enum": ["box", "sphere", "cylinder", "cone", "capsule", "torus", "lathe", "extrude", "tube"]}, "parts": {"type": "array", "items": {"type": "object"}}, "position": vector, "rotation": vector, "material": text}});
        let material = json!({"type": "object", "properties": {"color": text, "metallic": number, "roughness": number, "emissive": text}});
        tools.push(spec("mesh_build", "Build a 3D model on this computer from shapes and add it to this chat's 3D models.", object(json!({"title": text, "materials": {"type": "object", "additionalProperties": material}, "parts": {"type": "array", "items": part, "minItems": 1}, "replace": text}), &["title", "parts"])));
        let model = json!({"type": "string", "description": "a 16 character model id from this chat"});
        tools.push(spec("mesh_inspect", "Describe a model in this chat: size, parts, bones, animations and an outline by height; with no model, list the chat's models.", object(json!({"model": model}), &[])));
        let bone = object(json!({"name": text, "parent": text, "head": vector, "tail": vector}), &["name", "head"]);
        tools.push(spec(
            "mesh_rig",
            "Add a skeleton to a model in this chat and bind its surface; the result is a new model.",
            object(
                json!({"model": model, "bones": {"type": "array", "items": bone, "minItems": 1, "maxItems": 128}}),
                &["model", "bones"],
            ),
        ));
        let pose = json!({"type": "object", "properties": {"rotate": vector, "move": vector}});
        let key =
            object(json!({"at": number, "bones": {"type": "object", "additionalProperties": pose}}), &["at", "bones"]);
        tools.push(spec("mesh_refine", "Fuse a model into one watertight surface, smooth it, rebuild it with a target triangle count, unwrap it and bake color and detail textures; the result is a new model.", object(json!({"model": model, "faces": {"type": "integer", "minimum": 500, "maximum": 200000}, "detail": {"type": "integer", "minimum": 48, "maximum": 320}, "symmetry": {"type": "boolean"}, "height": number, "ground": {"type": "boolean"}, "fuse": {"type": "boolean"}, "bake": {"type": "boolean"}}), &["model"])));
        tools.push(spec("mesh_autorig", "Find the joints of a standing humanoid or quadruped model and bind it to a skeleton ready for animation presets.", object(json!({"model": model, "kind": {"type": "string", "enum": ["humanoid", "quadruped"]}}), &["model"])));
        tools.push(spec("mesh_animate", "Add or replace an animation clip on a rigged model in this chat, either from keys or from a preset on a model rigged by mesh_autorig.", object(json!({"model": model, "preset": {"type": "string", "enum": ["idle", "walk", "run", "jump", "wave", "dance"]}, "name": text, "seconds": number, "loop": {"type": "boolean"}, "keys": {"type": "array", "items": key, "minItems": 1}}), &["model"])));
    }
    if enabled.paint {
        let model = json!({"type": "string", "description": "a 16 character model id from this chat"});
        tools.push(spec("mesh_texture", "Paint a refined model all around: Cascade renders four views, the image model paints them and Cascade projects the paint back onto a copy of the model.", object(json!({"model": model, "prompt": text}), &["model", "prompt"])));
        tools.push(spec("mesh_paint", "Draw a seamless texture with the image model and put it on a copy of a model in this chat.", object(json!({"model": model, "prompt": text, "materials": {"type": "array", "items": text}, "tile": {"type": "number"}}), &["model", "prompt"])));
    }
    if enabled.media {
        let id = json!({"type": "string", "description": "a 16 character media id from this chat"});
        let seconds = json!({"type": "number", "minimum": 0});
        let ops = json!({"type": "string", "enum": ["cut", "keep", "mute", "volume", "speed", "fade_in", "fade_out", "normalize", "denoise", "soundtrack", "frame", "strip_audio", "extract_audio"]});
        let fields = |target: &str| {
            let mut properties = json!({"op": ops, "start": seconds, "end": seconds, "decibels": {"type": "number", "minimum": -40, "maximum": 20}, "factor": {"type": "number", "minimum": 0.5, "maximum": 2}, "seconds": seconds, "at": seconds, "track": id, "replace": {"type": "boolean"}});
            properties[target] = id.clone();
            object(properties, &[target, "op"])
        };
        tools.push(spec("video_edit", "Edit a video in this chat on this computer: cut, keep, mute or change the loudness of a time range, change speed, fade, even out or clean the sound, lay music under it, remove or extract its sound, or save a frame.", fields("video")));
        tools.push(spec("audio_edit", "Edit a sound in this chat on this computer: cut, keep, mute or change the loudness of a time range, change speed, fade, even out loudness, remove noise or mix another sound in.", fields("audio")));
    }
    if enabled.paint {
        let id = json!({"type": "string", "description": "a 16 character media id from this chat"});
        let fraction = json!({"type": "number", "minimum": 0, "maximum": 1});
        tools.push(spec("image_create", "Draw a picture with the image model and add it to this chat's media.", object(json!({"prompt": text, "size": {"type": "string", "enum": ["1024x1024", "1536x1024", "1024x1536", "auto"]}, "title": text}), &["prompt"])));
        tools.push(spec("video_create", "Film a short video with the provider's video model and add it to this chat's media.", object(json!({"prompt": text, "seconds": {"type": "integer", "enum": [4, 8, 12]}, "size": {"type": "string", "enum": ["1280x720", "720x1280"]}, "title": text}), &["prompt"])));
        tools.push(spec("image_edit", "Change a picture in this chat, optionally only inside a region.", object(json!({"image": id, "prompt": text, "region": {"type": "object", "properties": {"x": fraction, "y": fraction, "w": fraction, "h": fraction}, "required": ["x", "y", "w", "h"]}}), &["image", "prompt"])));
    }
    if enabled.sounds {
        tools.push(spec("music_create", "Compose music with the sound provider and add it to this chat's media.", object(json!({"prompt": text, "seconds": {"type": "number", "minimum": 10, "maximum": 300}, "instrumental": {"type": "boolean"}, "title": text}), &["prompt"])));
        tools.push(spec(
            "sound_create",
            "Make a short sound effect with the sound provider and add it to this chat's media.",
            object(
                json!({"prompt": text, "seconds": {"type": "number", "minimum": 0.5, "maximum": 22}, "title": text}),
                &["prompt"],
            ),
        ));
    }
    if enabled.voice {
        tools.push(spec(
            "voice_memo",
            "Record a spoken message with the user's voice settings and add it to this chat's media.",
            object(json!({"text": text, "title": text}), &["text"]),
        ));
    }
    if enabled.computer {
        let int = json!({"type": "integer"});
        let point = json!({"type": "array", "items": int, "minItems": 2, "maxItems": 2});
        tools.push(spec("computer_screenshot", "Look at the main screen.", object(json!({}), &[])));
        tools.push(spec("computer_click", "Click at a point of the latest screenshot.", object(json!({"x": int, "y": int, "button": {"type": "string", "enum": ["left", "right"]}, "double": {"type": "boolean"}}), &["x", "y"])));
        tools.push(spec(
            "computer_type",
            "Type text into the focused field.",
            object(json!({"text": text}), &["text"]),
        ));
        tools.push(spec(
            "computer_key",
            "Press a key or shortcut such as enter or ctrl+s.",
            object(json!({"keys": text}), &["keys"]),
        ));
        tools.push(spec("computer_scroll", "Scroll at a point.", object(json!({"x": int, "y": int, "direction": {"type": "string", "enum": ["down", "up"]}, "amount": {"type": "integer", "minimum": 1, "maximum": 30}}), &["x", "y"])));
        tools.push(spec(
            "computer_drag",
            "Drag from one point to another.",
            object(json!({"from": point, "to": point}), &["from", "to"]),
        ));
        tools.push(spec(
            "computer_wait",
            "Wait, then look again.",
            object(json!({"seconds": {"type": "integer", "minimum": 1, "maximum": 30}}), &[]),
        ));
        tools.push(spec("computer_windows", "List the open windows with their ids.", object(json!({}), &[])));
        tools.push(spec("computer_target", "Work inside one window in the background without the user's cursor or focus; window 0 goes back to the whole screen.", object(json!({"window": {"type": "integer", "minimum": 0}}), &["window"])));
    }
    if enabled.pages {
        let target = json!({"type": "string", "description": "a ref such as e12 from the latest snapshot"});
        tools.push(spec(
            "browser_open",
            "Open an HTTPS page in the Cascade browser window.",
            object(json!({"url": text}), &["url"]),
        ));
        tools.push(spec("browser_snapshot", "List the page's controls as refs.", object(json!({}), &[])));
        tools.push(spec(
            "browser_click",
            "Click a control; set confirmed only after the user agreed to send, buy, delete or confirm.",
            object(json!({"ref": target, "confirmed": {"type": "boolean"}}), &["ref"]),
        ));
        tools.push(spec(
            "browser_type",
            "Type text into a field, optionally submitting it.",
            object(json!({"ref": target, "text": text, "submit": {"type": "boolean"}}), &["ref", "text"]),
        ));
        tools.push(spec(
            "browser_select",
            "Choose an option in a select control.",
            object(json!({"ref": target, "value": text}), &["ref", "value"]),
        ));
        tools.push(spec(
            "browser_press",
            "Press a key such as Enter, Tab or Escape.",
            object(json!({"key": text}), &["key"]),
        ));
        tools.push(spec(
            "browser_scroll",
            "Scroll the page.",
            object(json!({"direction": {"type": "string", "enum": ["down", "up"]}}), &[]),
        ));
        tools.push(spec(
            "browser_wait",
            "Wait for text to appear or for a number of seconds.",
            object(json!({"text": text, "seconds": {"type": "integer", "minimum": 1, "maximum": 60}}), &[]),
        ));
        tools.push(spec("browser_back", "Go back.", object(json!({}), &[])));
        tools.push(spec("browser_forward", "Go forward.", object(json!({}), &[])));
        tools.push(spec(
            "browser_read",
            "Read the text of the page or of one control.",
            object(json!({"ref": target}), &[]),
        ));
    }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_native_tool_parses_through_the_text_protocol() {
        let all = catalog(&Enabled {
            web: true,
            delegate: true,
            code: true,
            pages: true,
            work: true,
            build: true,
            paint: true,
            computer: true,
            media: true,
            sounds: true,
            voice: true,
        });
        for tool in &all {
            let parsed = crate::tools::web::parse(&format!("<tool name=\"{}\">{{}}</tool>", tool.name));
            assert!(
                !parsed.errors.iter().any(|e| e.contains("unknown tool")),
                "{} is not understood by the parser",
                tool.name
            );
        }
    }
}
