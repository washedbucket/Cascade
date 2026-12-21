// Keeps the app's own files on the device after the first visit, so later visits load without asking the server and
// nothing is sent back to it. A new version is fetched only when the user presses "Update" (the page sends 'update').

const CACHE = 'cascade-web-3';
// The browser extension imports this file from its own root and names the folder the app is in.
const BASE = self.CASCADE_APP || './';
const FILES = ['./', 'index.html', 'app.js', 'worker.js', 'gpu.js', 'logo.svg', 'manifest.json', 'cascade_web.wasm'];

self.addEventListener('install', (event) => {
  // The extension's files are already on the device, and a folder address has nothing to cache there.
  if (self.CASCADE_APP) return event.waitUntil(self.skipWaiting());
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES.map((file) => BASE + file))).then(() => self.skipWaiting()));
});

self.addEventListener('activate', (event) => {
  event.waitUntil(caches.keys().then((keys) => Promise.all(keys.filter((key) => key !== CACHE).map((key) => caches.delete(key)))).then(() => self.clients.claim()));
});

// The engine waits on shared memory for the GPU worker's answers, which browsers only allow on a cross-origin
// isolated page. These two headers make the app's own responses isolate it, so no server setting is needed.
function isolated(response) {
  if (!response || response.status === 0 || response.type === 'opaque') return response;
  const headers = new Headers(response.headers);
  headers.set('Cross-Origin-Opener-Policy', 'same-origin');
  headers.set('Cross-Origin-Embedder-Policy', 'require-corp');
  headers.set('Cross-Origin-Resource-Policy', 'same-origin');
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

self.addEventListener('fetch', (event) => {
  const url = new URL(event.request.url);
  const api = url.origin === location.origin && /\/v1\/(models|chat\/completions)$/.exec(url.pathname);
  if (api) return event.respondWith(forward(event.request, api[1]));
  if (event.request.method !== 'GET' || url.origin !== location.origin) return;
  // The IDE and Studio stay unisolated, so their previews can frame other sites.
  const headers = /\/(ide|studio)\//.test(url.pathname) ? (response) => response : isolated;
  event.respondWith(caches.match(event.request, { ignoreSearch: true }).then((hit) => hit || fetch(event.request)).then(headers));
});

async function forward(request, path) {
  const json = (body, status) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
  const root = new URL(BASE, location.href).pathname;
  const app = (await self.clients.matchAll({ type: 'window' })).find((c) => [root, root + 'index.html'].includes(new URL(c.url).pathname));
  if (!app) return json({ error: { message: 'Keep a Cascade tab open to serve the API' } }, 503);
  let body = {};
  if (request.method === 'POST') {
    try { body = await request.json(); } catch { return json({ error: { message: 'The body is not JSON' } }, 400); }
  }
  const answer = await new Promise((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = (event) => resolve(event.data);
    app.postMessage({ type: 'api', method: request.method, path, body }, [channel.port2]);
  });
  if (!answer.stream) return json(answer.body, answer.status);
  const { id, created, model, choices } = answer.body;
  const chunk = { id, created, model, object: 'chat.completion.chunk', choices: [{ index: 0, delta: choices[0].message, finish_reason: 'stop' }] };
  return new Response(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`, { headers: { 'Content-Type': 'text/event-stream' } });
}

self.addEventListener('message', (event) => {
  if (event.data === 'update') {
    event.waitUntil(caches.delete(CACHE).then(() => caches.open(CACHE)).then((cache) => cache.addAll(FILES.map((file) => BASE + file))));
  }
});
