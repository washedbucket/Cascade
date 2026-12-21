//! Cascade in the browser. The inference engine is built for `wasm32-wasip1` without its operating-system layer, and
//! `www/worker.js` drives these exports from a Web Worker, supplying the few WASI calls the engine makes (clock,
//! random bytes, console output). The page hands over a GGUF file's bytes, then asks for answers to a conversation;
//! text streams back through the imported `cascade_emit`. Nothing here touches the network. On other targets the
//! crate is empty, so workspace builds (where the engine has its operating-system layer) are not affected.

#![cfg(target_arch = "wasm32")]

use inference_engine::engine::local::{GenerateOptions, Turn, chat_transcript, generate};
use inference_engine::engine::model::LoadedModel;
use inference_engine::engine::sampler::SamplingParams;
use serde::Deserialize;
use std::cell::RefCell;

#[link(wasm_import_module = "cascade")]
unsafe extern "C" {
    /// Receives each piece of generated text (UTF-8).
    fn cascade_emit(pointer: *const u8, length: usize);
}

thread_local! {
    static MODEL: RefCell<Option<LoadedModel>> = const { RefCell::new(None) };
    static MESSAGE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The conversation and settings the page sends for one answer.
#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    system: Option<String>,
    turns: Vec<RequestTurn>,
    #[serde(default = "default_tokens")]
    max_tokens: usize,
    #[serde(default = "default_context")]
    context: usize,
    #[serde(default)]
    temperature: Option<f32>,
    #[serde(default)]
    seed: Option<u64>,
}

#[derive(Deserialize)]
struct RequestTurn {
    role: String,
    content: String,
}

fn default_tokens() -> usize {
    512
}
fn default_context() -> usize {
    4096
}

fn remember(text: String) -> i32 {
    MESSAGE.with(|message| *message.borrow_mut() = text);
    -1
}

/// Memory for the page to write into (a model file, a request); it passes the pointer back to another export.
#[unsafe(no_mangle)]
pub extern "C" fn cascade_alloc(length: usize) -> *mut u8 {
    let mut buffer = Vec::<u8>::with_capacity(length.max(1));
    let pointer = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    pointer
}

/// Frees memory from `cascade_alloc` that was not handed to `cascade_load`.
///
/// Safety:
/// `pointer` and `capacity` must come from one `cascade_alloc` call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cascade_free(pointer: *mut u8, capacity: usize) {
    drop(unsafe { Vec::from_raw_parts(pointer, 0, capacity.max(1)) });
}

/// Tells the engine how much memory the device has, so it sizes its caches (from `navigator.deviceMemory`).
#[unsafe(no_mangle)]
pub extern "C" fn cascade_set_memory(total_megabytes: u32, available_megabytes: u32) {
    inference_engine::hardware::set_browser_memory(
        u64::from(total_megabytes) << 20,
        u64::from(available_megabytes) << 20,
    );
}

/// Takes ownership of a GGUF file written into `cascade_alloc(length)` memory and opens it. Returns 0, or -1 with the
/// reason readable through `cascade_message`.
///
/// Safety:
/// `pointer` must come from `cascade_alloc(length)` with all `length` bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cascade_load(pointer: *mut u8, length: usize) -> i32 {
    let bytes = unsafe { Vec::from_raw_parts(pointer, length, length.max(1)) };
    MODEL.with(|model| *model.borrow_mut() = None);
    match LoadedModel::from_gguf_bytes("model.gguf", bytes) {
        Ok(loaded) => {
            let description = loaded.describe();
            MODEL.with(|model| *model.borrow_mut() = Some(loaded));
            MESSAGE.with(|message| *message.borrow_mut() = description);
            0
        }
        Err(error) => remember(format!("{error:#}")),
    }
}

/// Answers the JSON request (see `Request`) written at `pointer`, streaming text through `cascade_emit`. Returns 0
/// with statistics as JSON in `cascade_message`, or -1 with the reason.
///
/// Safety:
/// `pointer` must point to `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cascade_generate(pointer: *const u8, length: usize) -> i32 {
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let request: Request = match serde_json::from_slice(bytes) {
        Ok(request) => request,
        Err(error) => return remember(format!("the request is not valid: {error}")),
    };
    MODEL.with(|model| {
        let model = model.borrow();
        let Some(model) = model.as_ref() else { return remember("no model is loaded".into()) };
        let turns: Vec<Turn<'_>> = request
            .turns
            .iter()
            .map(|turn| Turn { assistant: turn.role == "assistant", content: &turn.content })
            .collect();
        let prompt = chat_transcript(model, request.system.as_deref(), &turns);
        let mut sampling = SamplingParams::default();
        if let Some(temperature) = request.temperature {
            sampling.temperature = temperature;
        }
        if let Some(seed) = request.seed {
            sampling.seed = seed;
        }
        let options = GenerateOptions {
            max_tokens: request.max_tokens,
            context: request.context,
            sampling,
            system: None,
            apply_template: false,
            draft: 0,
            helper: None,
            mtp: false,
        };
        let result = generate(model, &prompt, &options, |text| unsafe { cascade_emit(text.as_ptr(), text.len()) });
        match result {
            Ok(stats) => remember(serde_json::to_string(&stats).unwrap_or_default()) + 1,
            Err(error) => remember(format!("{error:#}")),
        }
    })
}

/// The last message (an error, the model's description, or statistics) and its length, for the page to read.
#[unsafe(no_mangle)]
pub extern "C" fn cascade_message() -> *const u8 {
    MESSAGE.with(|message| message.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn cascade_message_length() -> usize {
    MESSAGE.with(|message| message.borrow().len())
}
