// Cascade in the browser: the worker that owns the WebGPU device. The engine worker (worker.js) forwards the engine's
// GPU calls here in order; this worker builds the same buffers, pipelines and dispatches the native wgpu backend
// builds, runs a token's dispatches in one compute pass, and hands answers back through shared memory, where the
// engine worker waits for them (WebGPU itself only answers asynchronously, and the engine is a blocking program).

let device = null;
// Int32Array over shared memory: [0] done flag, [1] status, [2] answer length
let ctrl = null;
// Uint8Array over shared memory: answers (messages, logits)
let shared = null;
const buffers = [];
const pipelines = [];
let steps = [];
let staging = null;
const queue = [];
let busy = false;

function answer(status, bytes) {
  if (bytes) shared.set(bytes.subarray(0, shared.length));
  Atomics.store(ctrl, 1, status);
  Atomics.store(ctrl, 2, bytes ? Math.min(bytes.length, shared.length) : 0);
  Atomics.store(ctrl, 0, 1);
  Atomics.notify(ctrl, 0);
}

function scopes() {
  device.pushErrorScope('out-of-memory');
  device.pushErrorScope('validation');
  device.pushErrorScope('internal');
}

async function init(message) {
  ctrl = new Int32Array(message.ctrl);
  shared = new Uint8Array(message.shared);
  if (!self.navigator || !navigator.gpu) return { ok: false, reason: 'this browser has no WebGPU' };
  const adapter = await navigator.gpu.requestAdapter({ powerPreference: 'high-performance' });
  if (!adapter) return { ok: false, reason: 'no GPU adapter' };
  const limits = adapter.limits;
  if (limits.maxStorageBuffersPerShaderStage < 6) return { ok: false, reason: 'the GPU binds too few storage buffers' };
  device = await adapter.requestDevice({
    requiredLimits: {
      maxStorageBufferBindingSize: limits.maxStorageBufferBindingSize,
      maxBufferSize: limits.maxBufferSize,
      maxStorageBuffersPerShaderStage: Math.min(limits.maxStorageBuffersPerShaderStage, 8),
    },
  });
  device.lost.then((info) => console.warn('[gpu] device lost:', info.message));
  scopes();
  const info = adapter.info || {};
  const name = [info.vendor, info.architecture, info.device, info.description].filter(Boolean).join(' ') || 'GPU';
  return { ok: true, name, maxBinding: Math.min(limits.maxStorageBufferBindingSize, limits.maxBufferSize, 0xffffffff) };
}

function reset() {
  for (const buffer of buffers) if (buffer) buffer.destroy();
  buffers.length = 0;
  pipelines.length = 0;
  steps = [];
  if (staging) staging.destroy();
  staging = null;
  // Errors from an earlier attempt are dropped with it.
  for (let i = 0; i < 3; i++) device.popErrorScope().catch(() => {});
  scopes();
}

function storage(size) {
  return device.createBuffer({ size: Math.max(4, size), usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST });
}

function filled(bytes, usage) {
  const size = Math.max(4, Math.ceil(bytes.length / 4) * 4);
  const buffer = device.createBuffer({ size, usage, mappedAtCreation: true });
  new Uint8Array(buffer.getMappedRange()).set(bytes);
  buffer.unmap();
  return buffer;
}

async function check() {
  const errors = [];
  for (let i = 0; i < 3; i++) errors.push(await device.popErrorScope());
  scopes();
  const found = errors.find(Boolean);
  if (!found) return answer(0);
  const oom = errors[2] !== null && errors[2] !== undefined;
  answer(oom ? 1 : 2, new TextEncoder().encode(found.message || String(found)));
}

async function run(message) {
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginComputePass();
  for (const step of steps) {
    pass.setPipeline(pipelines[step.pipeline]);
    pass.setBindGroup(0, step.bind);
    pass.dispatchWorkgroups(step.x, step.y);
  }
  pass.end();
  if (message.readback < 0) {
    device.queue.submit([encoder.finish()]);
    return;
  }
  if (!staging || staging.size < message.bytes) {
    if (staging) staging.destroy();
    staging = device.createBuffer({ size: message.bytes, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
  }
  encoder.copyBufferToBuffer(buffers[message.readback], 0, staging, 0, message.bytes);
  device.queue.submit([encoder.finish()]);
  try {
    await staging.mapAsync(GPUMapMode.READ, 0, message.bytes);
    answer(0, new Uint8Array(staging.getMappedRange(0, message.bytes)));
    staging.unmap();
  } catch (error) {
    answer(2, new TextEncoder().encode(String(error && error.message || error)));
  }
}

async function handle(message) {
  switch (message.op) {
    case 'init': return postMessage(await init(message));
    case 'reset': return reset();
    case 'floats': buffers[message.id] = storage(message.bytes); return;
    case 'data': buffers[message.id] = filled(new Uint8Array(message.data), GPUBufferUsage.STORAGE); return;
    case 'uniform': buffers[message.id] = filled(new Uint8Array(message.data), GPUBufferUsage.UNIFORM | (message.writable ? GPUBufferUsage.COPY_DST : 0)); return;
    case 'pipeline': {
      const module = device.createShaderModule({ code: message.source });
      pipelines[message.id] = device.createComputePipeline({ layout: 'auto', compute: { module, entryPoint: 'main' } });
      return;
    }
    case 'step': {
      const pipeline = pipelines[message.pipeline];
      const bind = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: message.buffers.map((id, binding) => ({ binding, resource: { buffer: buffers[id] } })) });
      steps.push({ pipeline: message.pipeline, bind, x: message.x, y: message.y });
      return;
    }
    case 'write': device.queue.writeBuffer(buffers[message.id], 0, new Uint8Array(message.data)); return;
    case 'flush': return answer(0);
    case 'check': return check();
    case 'run': return run(message);
  }
}

// Calls are handled strictly in arrival order, even the ones that wait on the GPU.
onmessage = async ({ data }) => {
  queue.push(data);
  if (busy) return;
  busy = true;
  while (queue.length) {
    const message = queue.shift();
    try {
      await handle(message);
    } catch (error) {
      console.warn('[gpu]', message.op, error);
      if (message.op === 'check' || message.op === 'run' || message.op === 'flush') answer(2, new TextEncoder().encode(String(error && error.message || error)));
    }
  }
  busy = false;
};
