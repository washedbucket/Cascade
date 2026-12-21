# Cascade in the browser

The Cascade inference engine as WebAssembly; the web app runs it entirely on the device. It works in Chrome,
Edge, Firefox and Safari (16.4 and later, for WebAssembly SIMD).

```sh
web/build.sh                      # builds web/www/cascade_web.wasm (needs: rustup target add wasm32-wasip1)
(cd frontend && node scripts/prepare-dist.mjs) && python3 web/deploy.py OUT   # the whole site, app in OUT/app
```

Any static web server works; it must send `.wasm` files as `application/wasm` (most do).

## How it keeps your data

- **On the device.** Models and chats are kept in the browser's private file system (OPFS) once the browser grants
  persistent storage (`navigator.storage.persist()`). If it does not, nothing is written: models and chats stay in
  memory and are gone when the tab closes. The sidebar says which of the two is in use.
- **Nothing goes back to the server.** After the first visit a service worker serves the app from the device, so
  later visits do not even ask the server for it. The page's content security policy allows requests only to its own
  server (for the app files) and to a model address you give it; chats never leave the browser.
- **Models.** Add a GGUF file from disk, or give an address to download it once. A server can offer a default model:
  put `config.json` next to `index.html` with `{"model_url": "https://…/model.gguf", "model_name": "…"}`, or link to
  the page with `?model=<address>`. It is downloaded the first time and kept.

## The GPU (WebGPU)

When the browser has WebGPU (Chrome and Edge, Firefox 141+ on Windows, Safari 26), the whole token runs on the GPU:
the same token program and WGSL shaders as the native wgpu backend (`inference-engine/src/engine/gpu_program.rs`,
`gpu_shaders.rs`), with the weights uploaded once in their GGUF block format. A model too large for the GPU keeps
its first layers there and runs the rest on the processor. The sidebar names the GPU, or says "processor only".

How it fits a blocking engine into an asynchronous browser API: `worker.js` runs the engine and passes its GPU calls
in order to `gpu.js`, a second worker that owns the WebGPU device. Calls that need an answer (the check after the
upload, a token's logits) wait on shared memory with `Atomics.wait`. Shared memory needs a cross-origin isolated
page; `sw.js` adds the `Cross-Origin-Opener-Policy` and `Cross-Origin-Embedder-Policy` headers to the app's own
files, and the first visit reloads once when the service worker takes over. A server can also send those headers.

Checked in headless Chromium with SwiftShader's WebGPU (a software GPU): Llama 3.2 1B Q4_K_M loaded onto the
device and answered correctly. SwiftShader runs the GPU on the processor, so that run says nothing about speed; no
hardware GPU was available here.

## Limits

- Without WebGPU the engine runs on one processor thread; WebAssembly SIMD kernels cover Q4_K, Q5_K, Q6_K and Q8_0
  (other formats use the portable path). Llama 3.2 1B Q4_K_M answers at about 1.7 tokens/s in headless Chromium
  on one core of a 2.8 GHz Xeon.
- A 32-bit WebAssembly memory holds up to 4 GB, so models up to about 3.5 GB load.
- PyTorch checkpoints and image or video input are not available in the browser; GGUF models are.

## Files

| File | What it does |
| --- | --- |
| `src/lib.rs` | The exports the page calls: load a model from bytes, answer a conversation, stream text |
| `www/worker.js` | Runs the engine in a Web Worker, answers its WASI calls, passes GPU calls on, and owns storage |
| `www/gpu.js` | Owns the WebGPU device: buffers, pipelines, one compute pass per token, answers through shared memory |
| `www/sw.js` | Keeps the app on the device after the first visit and makes the page cross-origin isolated |
