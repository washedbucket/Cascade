// Cascade in the browser: the worker that runs the engine (cascade_web.wasm) and owns on-device storage.
//
// The engine is built for wasm32-wasip1; the few WASI calls it makes (clock, random bytes, console output) are
// answered here. Models and chats live in the browser's private file system (OPFS) when the page has persistent
// storage, and only in memory when it does not. Nothing is sent anywhere: the only network request this worker makes
// is a model download the user asks for.

let engine = null;
let memory = null;
let persistent = false;
const decoder = new TextDecoder();
const encoder = new TextEncoder();
const memoryStore = { models: new Map(), chats: null };

const bytes = () => new Uint8Array(memory.buffer);
const view = () => new DataView(memory.buffer);
const text = (pointer, length) => decoder.decode(bytes().slice(pointer, pointer + length));
const message = () => text(engine.cascade_message(), engine.cascade_message_length());

const ENOSYS = 52;
const EBADF = 8;
const wasi = {
  random_get(pointer, length) {
    for (let offset = 0; offset < length; offset += 65536) {
      crypto.getRandomValues(bytes().subarray(pointer + offset, pointer + Math.min(length, offset + 65536)));
    }
    return 0;
  },
  clock_time_get(id, _precision, out) {
    const nanoseconds = id === 0 ? BigInt(Date.now()) * 1000000n : BigInt(Math.round((performance.timeOrigin + performance.now()) * 1e6));
    view().setBigUint64(out, nanoseconds, true);
    return 0;
  },
  environ_sizes_get(count, size) { view().setUint32(count, 0, true); view().setUint32(size, 0, true); return 0; },
  environ_get() { return 0; },
  fd_write(fd, iovs, count, written) {
    let total = 0, out = '';
    for (let i = 0; i < count; i++) {
      const base = view().getUint32(iovs + i * 8, true), length = view().getUint32(iovs + i * 8 + 4, true);
      out += text(base, length);
      total += length;
    }
    view().setUint32(written, total, true);
    if (out.trim()) (fd === 2 ? console.warn : console.log)('[engine]', out.trimEnd());
    return 0;
  },
  fd_prestat_get() { return EBADF; },
  fd_prestat_dir_name() { return EBADF; },
  fd_close() { return 0; },
  fd_fdstat_get() { return EBADF; },
  fd_filestat_get() { return EBADF; },
  fd_read() { return EBADF; },
  fd_sync() { return 0; },
  path_open() { return ENOSYS; },
  path_create_directory() { return ENOSYS; },
  path_filestat_get() { return ENOSYS; },
  path_rename() { return ENOSYS; },
  path_unlink_file() { return ENOSYS; },
  sched_yield() { return 0; },
  proc_exit(code) { throw new Error('the engine stopped (' + code + ')'); },
};

// ---------------------------------------------------------------- GPU
// The engine's GPU calls go to gpu.js, a second worker that owns the WebGPU device, in the order they are made.
// Calls that need an answer wait on shared memory, which needs a cross-origin isolated page (sw.js sends the
// headers); without it, or without WebGPU, the engine is told there is no GPU and runs on the processor.
const GPU_ANSWER = 64 << 20;
const gpu = { worker: null, name: '', maxBinding: 0, ctrl: null, shared: null, next: 0, pending: 0 };

async function startGpu() {
  if (!self.crossOriginIsolated || typeof SharedArrayBuffer === 'undefined' || !(self.navigator && navigator.gpu)) return;
  try {
    gpu.ctrl = new Int32Array(new SharedArrayBuffer(16));
    gpu.shared = new Uint8Array(new SharedArrayBuffer(GPU_ANSWER));
    gpu.worker = new Worker('gpu.js');
    const ready = await new Promise((resolve) => {
      gpu.worker.onmessage = ({ data }) => resolve(data);
      gpu.worker.onerror = () => resolve({ ok: false, reason: 'the GPU worker did not start' });
      gpu.worker.postMessage({ op: 'init', ctrl: gpu.ctrl.buffer, shared: gpu.shared.buffer });
    });
    if (!ready.ok) {
      console.warn('[gpu]', ready.reason);
      gpu.worker.terminate();
      gpu.worker = null;
      return;
    }
    gpu.name = ready.name;
    gpu.maxBinding = ready.maxBinding;
  } catch (error) {
    console.warn('[gpu]', error);
    gpu.worker = null;
  }
}

// Sends one call and blocks this worker until gpu.js answers; returns [status, bytes].
function gpuWait(message) {
  Atomics.store(gpu.ctrl, 0, 0);
  gpu.worker.postMessage(message);
  Atomics.wait(gpu.ctrl, 0, 0);
  const length = Atomics.load(gpu.ctrl, 2);
  return [Atomics.load(gpu.ctrl, 1), gpu.shared.subarray(0, length)];
}

const copy = (pointer, length) => bytes().slice(pointer, pointer + length).buffer;

const gpuImports = {
  gpu_max_binding: () => (gpu.worker ? gpu.maxBinding >>> 0 : 0),
  gpu_name(pointer, capacity) {
    const name = encoder.encode(gpu.name).subarray(0, capacity);
    bytes().set(name, pointer);
    return name.length;
  },
  gpu_reset() { gpu.next = 0; gpu.pending = 0; gpu.worker.postMessage({ op: 'reset' }); },
  gpu_floats(size) { const id = gpu.next++; gpu.worker.postMessage({ op: 'floats', id, bytes: size }); return id; },
  gpu_data(pointer, length) {
    const id = gpu.next++;
    const data = copy(pointer, length);
    gpu.worker.postMessage({ op: 'data', id, data }, [data]);
    // Uploads are copies; waiting every 128 MB keeps the queue (and the memory it holds) bounded.
    gpu.pending += length;
    if (gpu.pending > 128 << 20) { gpu.pending = 0; gpuWait({ op: 'flush' }); }
    return id;
  },
  gpu_uniform(pointer, length, writable) {
    const id = gpu.next++;
    const data = copy(pointer, length);
    gpu.worker.postMessage({ op: 'uniform', id, data, writable: writable !== 0 }, [data]);
    return id;
  },
  gpu_pipeline(pointer, length) { const id = gpu.next++; gpu.worker.postMessage({ op: 'pipeline', id, source: text(pointer, length) }); return id; },
  gpu_step(pipeline, list, count, x, y) {
    const ids = Array.from(new Uint32Array(memory.buffer, list, count));
    gpu.worker.postMessage({ op: 'step', pipeline, buffers: ids, x, y });
  },
  gpu_check(pointer, capacity, lengthOut) {
    const [status, message] = gpuWait({ op: 'check' });
    const shown = message.subarray(0, capacity);
    bytes().set(shown, pointer);
    view().setUint32(lengthOut, shown.length, true);
    return status;
  },
  gpu_write(id, pointer, length) {
    const data = copy(pointer, length);
    gpu.worker.postMessage({ op: 'write', id, data }, [data]);
  },
  gpu_run(readback, size, out) {
    if (readback === -1 || readback === 0xffffffff) {
      gpu.worker.postMessage({ op: 'run', readback: -1, bytes: 0 });
      return 0;
    }
    if (size > GPU_ANSWER) return 2;
    const [status, data] = gpuWait({ op: 'run', readback, bytes: size });
    if (status === 0) bytes().set(data, out);
    return status;
  },
};

async function start() {
  await startGpu();
  const imports = {
    wasi_snapshot_preview1: wasi,
    cascade: { cascade_emit: (pointer, length) => postMessage({ type: 'token', text: text(pointer, length) }) },
    cascade_gpu: gpuImports,
  };
  const response = await fetch('cascade_web.wasm');
  const { instance } = WebAssembly.instantiateStreaming && response.headers.get('content-type') === 'application/wasm'
    ? await WebAssembly.instantiateStreaming(response, imports)
    : await WebAssembly.instantiate(await response.arrayBuffer(), imports);
  engine = instance.exports;
  memory = engine.memory;
  const device = (self.navigator && navigator.deviceMemory) || 4;
  engine.cascade_set_memory(device * 1024, Math.round(device * 1024 * 0.6));
}

// ---------------------------------------------------------------- storage
async function root() {
  if (!persistent) return null;
  try { return await navigator.storage.getDirectory(); } catch { return null; }
}

async function folder(name) {
  const base = await root();
  return base ? base.getDirectoryHandle(name, { create: true }) : null;
}

// Writes with a synchronous access handle, which Chrome, Firefox and Safari all offer inside workers.
async function writeFile(dir, name, data) {
  const file = await dir.getFileHandle(name, { create: true });
  const handle = await file.createSyncAccessHandle();
  try {
    handle.truncate(0);
    handle.write(data, { at: 0 });
    handle.flush();
  } finally {
    handle.close();
  }
}

async function listModels() {
  const dir = await folder('models');
  if (!dir) return [...memoryStore.models.keys()].map((name) => ({ name, bytes: memoryStore.models.get(name).size, stored: false }));
  const out = [];
  for await (const [name, handle] of dir.entries()) if (handle.kind === 'file') out.push({ name, bytes: (await handle.getFile()).size, stored: true });
  return out;
}

async function modelFile(name) {
  const dir = await folder('models');
  if (dir) return (await dir.getFileHandle(name)).getFile();
  const blob = memoryStore.models.get(name);
  if (!blob) throw new Error('model ' + name + ' is not here');
  return blob;
}

async function keepModel(name, blob) {
  const dir = await folder('models');
  if (!dir) { memoryStore.models.set(name, blob); return; }
  const file = await dir.getFileHandle(name, { create: true });
  const handle = await file.createSyncAccessHandle();
  try {
    handle.truncate(0);
    let at = 0;
    for (let offset = 0; offset < blob.size; offset += 16 << 20) {
      const chunk = new Uint8Array(await blob.slice(offset, offset + (16 << 20)).arrayBuffer());
      handle.write(chunk, { at });
      at += chunk.length;
    }
    handle.flush();
  } finally {
    handle.close();
  }
}

async function removeModel(name) {
  const dir = await folder('models');
  if (dir) await dir.removeEntry(name);
  else memoryStore.models.delete(name);
}

async function loadChats() {
  const dir = await root();
  if (!dir) return memoryStore.chats || [];
  try {
    const file = await (await dir.getFileHandle('chats.json')).getFile();
    return JSON.parse(await file.text());
  } catch {
    return [];
  }
}

async function saveChats(chats) {
  const dir = await root();
  if (!dir) { memoryStore.chats = chats; return; }
  await writeFile(dir, 'chats.json', encoder.encode(JSON.stringify(chats)));
}

// ---------------------------------------------------------------- engine calls
// Copies the file into engine memory in pieces, so the whole model is never held twice.
async function openModel(name) {
  const file = await modelFile(name);
  const pointer = engine.cascade_alloc(file.size);
  for (let offset = 0; offset < file.size; offset += 16 << 20) {
    const chunk = new Uint8Array(await file.slice(offset, offset + (16 << 20)).arrayBuffer());
    bytes().set(chunk, pointer + offset);
    postMessage({ type: 'progress', loaded: offset + chunk.length, total: file.size });
  }
  if (engine.cascade_load(pointer, file.size) !== 0) throw new Error(message());
  return message();
}

function answer(request) {
  const data = encoder.encode(JSON.stringify(request));
  const pointer = engine.cascade_alloc(data.length);
  bytes().set(data, pointer);
  const status = engine.cascade_generate(pointer, data.length);
  engine.cascade_free(pointer, data.length);
  if (status !== 0) throw new Error(message());
  return JSON.parse(message());
}

async function download(url, name) {
  const response = await fetch(url);
  if (!response.ok) throw new Error('the download failed: ' + response.status);
  const total = Number(response.headers.get('content-length')) || 0;
  const reader = response.body.getReader();
  const parts = [];
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    loaded += value.length;
    postMessage({ type: 'progress', loaded, total });
  }
  await keepModel(name, new Blob(parts));
}

onmessage = async ({ data }) => {
  const reply = (body) => postMessage({ id: data.id, ...body });
  try {
    switch (data.type) {
      case 'start':
        persistent = Boolean(data.persistent);
        await start();
        return reply({ ok: true, persistent, gpu: gpu.worker ? gpu.name : null, models: await listModels(), chats: await loadChats() });
      case 'models': return reply({ ok: true, models: await listModels() });
      case 'add': await keepModel(data.name, data.file); return reply({ ok: true, models: await listModels() });
      case 'download': await download(data.url, data.name); return reply({ ok: true, models: await listModels() });
      case 'remove': await removeModel(data.name); return reply({ ok: true, models: await listModels() });
      case 'open': return reply({ ok: true, description: await openModel(data.name) });
      case 'answer': return reply({ ok: true, stats: answer(data.request) });
      case 'chats': await saveChats(data.chats); return reply({ ok: true });
      default: return reply({ ok: false, error: 'unknown request ' + data.type });
    }
  } catch (error) {
    reply({ ok: false, error: String(error && error.message || error) });
  }
};
