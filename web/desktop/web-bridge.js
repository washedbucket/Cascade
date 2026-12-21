// The desktop interface in a browser: stands in for Tauri (`window.__TAURI__`) and answers the commands the chat
// needs from the WebAssembly engine in worker.js. Models stay in the browser's private files, chats in localStorage.
// Current limit: chat, chats, memory, instructions, local models and the model hub are answered; every other command says
// it needs the desktop app.

(() => {
const STORE = "cascade.web.sessions";
const listeners = {};
const emit = (event, payload) => (listeners[event] || []).forEach(fn => fn({ event, payload }));
const CONFIG = "cascade.web.config";
const stored = (key, empty) => { try { return JSON.parse(localStorage.getItem(key)) || empty; } catch (_) { return empty; } };
const read = () => stored(STORE, []);
const write = list => localStorage.setItem(STORE, JSON.stringify(list));
const now = () => new Date().toISOString();

let worker, ready, running = null, openName = null, models = [], seq = 0;
const waiting = new Map();

function startWorker() {
  openName = null;
  worker = new Worker("worker.js");
  worker.onmessage = ({ data }) => {
    if (data.type === "token") { if (running) { running.text += data.text; emit("cascade://turn", { turn_id: running.turn, session_id: running.session, kind: "token", text: data.text }); } return; }
    if (data.type === "progress") { emit("cascade://web-progress", data); return; }
    const w = waiting.get(data.id);
    if (!w) return;
    waiting.delete(data.id);
    data.ok ? w.resolve(data) : w.reject(new Error(data.error));
  };
  ready = Promise.resolve(navigator.storage && navigator.storage.persist ? navigator.storage.persist() : false)
    .catch(() => false)
    .then(persistent => post("start", { persistent }))
    .then(reply => { models = reply.models; });
  ready.catch(e => console.error(e));
}
function post(type, body = {}) {
  return new Promise((resolve, reject) => {
    const id = ++seq;
    waiting.set(id, { resolve, reject });
    worker.postMessage({ id, type, ...body });
  });
}
const call = async (type, body) => { await ready; return post(type, body); };

const summary = s => ({ id: s.id, mode: s.mode, title: s.title, pinned: !!s.pinned, updated_at: s.updated_at, model: s.model, project: null, temporary: !!s.temporary });
const full = s => ({ ...summary(s), messages: s.messages });
const find = id => { const s = read().find(x => x.id === id); if (!s) throw new Error("This chat is not saved here"); return s; };
function save(session) {
  const list = read().filter(x => x.id !== session.id);
  list.unshift(session);
  write(list);
}
function change(id, edit) { const s = find(id); edit(s); save(s); return summary(s); }

const KEYLESS = {};
let abort = null;

async function remote(turn, session, provider, model) {
  const config = stored(CONFIG, {});
  const messages = [{ role: "system", content: instructions(session.mode, config) }, ...session.messages.map(m => ({ role: m.role === "user" ? "user" : "assistant", content: m.content }))];
  abort = new AbortController();
  const response = await fetch(KEYLESS[provider].url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ model, messages, stream: true }), signal: abort.signal });
  if (!response.ok) throw new Error(`${provider} answered ${response.status}`);
  const reader = response.body.getReader(), decoder = new TextDecoder();
  let pending = "";
  for (;;) {
    const { done, value } = await reader.read();
    pending += decoder.decode(value, { stream: !done });
    const lines = pending.split("\n");
    pending = done ? "" : lines.pop();
    for (const line of lines) {
      const data = line.startsWith("data:") ? line.slice(5).trim() : "";
      if (!data || data === "[DONE]") continue;
      let text = "";
      try { text = JSON.parse(data).choices?.[0]?.delta?.content || ""; } catch (_) {}
      if (!text || !running || running.turn !== turn) continue;
      running.text += text;
      emit("cascade://turn", { turn_id: turn, session_id: session.id, kind: "token", text });
    }
    if (done) break;
  }
}

async function answerRemotely(turn, session, choice) {
  const tries = choice.startsWith("provider:") ? [choice.slice(9).split(/:(.*)/s)] : Object.entries(KEYLESS).map(([id, p]) => [id, p.model]);
  let failure;
  for (const [provider, model] of tries) {
    if (!KEYLESS[provider]) throw new Error("Available in the desktop app: " + provider);
    try {
      await remote(turn, session, provider, model || KEYLESS[provider].model);
      if (running && running.turn === turn && !running.text) throw new Error(provider + " sent an empty answer");
      return `provider:${provider}:${model || KEYLESS[provider].model}`;
    } catch (e) {
      failure = e;
      if (!running || running.turn !== turn || running.text) throw e;
    }
  }
  throw failure;
}

async function generate(turn, session, name) {
  const done = (kind, extra = {}) => {
    if (!running || running.turn !== turn) return;
    running = null;
    emit("cascade://turn", { turn_id: turn, session_id: session.id, kind, ...extra });
  };
  if (!name.startsWith("local:")) {
    try {
      const used = await answerRemotely(turn, session, name);
      if (!running || running.turn !== turn) return;
      session.messages.push({ role: "assistant", content: running.text, model: used });
      session.updated_at = now();
      if (!session.temporary) save(session);
      done("done", { session: summary(session) });
    } catch (e) { done("error", { error: String(e.message || e) }); }
    return;
  }
  name = name.slice(6);
  try {
    if (openName !== name) { await call("open", { name }); openName = name; }
    const turns = session.messages.map(m => ({ role: m.role === "user" ? "user" : "assistant", content: m.content }));
    const config = stored(CONFIG, {});
    await call("answer", { request: { turns, system: instructions(session.mode, config), max_tokens: config.max_tokens || 1024, context: config.context_window || 4096, temperature: config.temperature ?? 0.7 } });
    if (!running || running.turn !== turn) return;
    session.messages.push({ role: "assistant", content: running.text, model: "local:" + name });
    session.updated_at = now();
    if (!session.temporary) save(session);
    done("done", { session: summary(session) });
  } catch (e) { done("error", { error: String(e.message || e) }); }
}

const MEMORY = "cascade.web.memory", MODES = "cascade.web.instructions";
const memory = () => stored(MEMORY, { settings: { enabled: false, create_from_chats: false, use_previous: false, scope: "global", per_response: 5 }, items: [] });
const keepMemory = m => localStorage.setItem(MEMORY, JSON.stringify(m));
const id = prefix => prefix + "-" + Date.now() + "-" + ++seq;
function instructions(mode, config) {
  const profile = config.profile || {}, m = memory();
  const parts = [config.persona, profile.preferences, stored(MODES, {})[mode]];
  if (m.settings.enabled && m.items.length) parts.push("Remembered about the user:\n" + m.items.slice(-20).map(i => "- " + i.text).join("\n"));
  return parts.filter(Boolean).join("\n\n") || undefined;
}
const markdown = s => "# " + s.title + "\n" + s.messages.map(m => "\n## " + (m.role === "user" ? "You" : m.model || "Assistant") + "\n\n" + m.content.trimEnd() + "\n").join("");
function fork(session, mode, count = session.messages.length) {
  const copy = { ...structuredClone(session), id: id("web"), mode: mode || session.mode, title: session.title + " (fork)", pinned: false, archived: false, updated_at: now() };
  copy.messages.length = count;
  save(copy);
  return full(copy);
}

// ---- Hugging Face, asked straight from the browser
const HUB = "https://huggingface.co";
const part = /^(?!\.)[A-Za-z0-9_.-]{1,96}$/;
function validRepo(repo) {
  const p = String(repo).split("/");
  if (p.length !== 2 || !p.every(x => part.test(x))) throw new Error("invalid repository id: " + repo);
  return p.join("/");
}
async function hub(path) {
  const reply = await fetch(HUB + path, { credentials: "omit" });
  if (!reply.ok) throw new Error("the hub answered " + reply.status);
  return reply;
}
const downloads = new Map();
function download({ repo, file }) {
  validRepo(repo);
  if (!/\.gguf$/i.test(file) || file.includes("..") || file.startsWith("/") || file.includes("\\")) throw new Error("invalid file name: " + file);
  const key = repo + "/" + file, name = file.split("/").pop();
  if (downloads.has(key)) throw new Error(file + " is already downloading");
  // A worker of its own: answering blocks the chat's worker, and ending this one cancels the download.
  const w = new Worker("worker.js");
  downloads.set(key, w);
  const end = payload => { w.terminate(); downloads.delete(key); emit("cascade://download", { id: key, ...payload }); };
  w.onerror = e => end({ kind: "error", error: e.message || "the download failed" });
  w.onmessage = async ({ data }) => {
    if (data.type === "progress") return emit("cascade://download", { id: key, kind: "progress", written: data.loaded, total: data.total });
    if (data.type || data.id === undefined) return;
    if (!data.ok) return end({ kind: "error", error: data.error });
    if (data.id === 1) {
      // Without private files a model lasts only inside the worker that holds it.
      if (!navigator.storage || !navigator.storage.getDirectory) return end({ kind: "error", error: "This browser cannot keep downloaded models" });
      return w.postMessage({ id: 2, type: "download", name, url: HUB + "/" + repo + "/resolve/main/" + file.split("/").map(encodeURIComponent).join("/") });
    }
    models = (await call("models")).models;
    end({ kind: "done" });
  };
  w.postMessage({ id: 1, type: "start", persistent: true });
  return key;
}

const kept = (key, fallback) => JSON.parse(localStorage.getItem("cascade.web." + key)) ?? fallback;
const keep = (key, value) => (localStorage.setItem("cascade.web." + key, JSON.stringify(value)), value);
const book = () => kept("book", { holdings: [], alerts: [] });
const edit = change => { const b = book(); change(b); return keep("book", b); };
document.head.insertAdjacentHTML("beforeend", "<style>" + ["firewall", "sandboxes"].map(id => `[data-nav="${id}"]`).join(",") + "{display:none!important}</style>");

const commands = {
  async hub_search({ query = "", task = "any", format = "any", sort = "downloads" }) {
    const q = new URLSearchParams({ sort, direction: "-1", limit: "50" });
    if (query.trim()) q.set("search", query.trim().slice(0, 200));
    if (task !== "any") q.set("pipeline_tag", task);
    if (format !== "any") q.set("filter", format);
    for (const f of ["downloads", "likes", "pipeline_tag", "tags", "createdAt", "gguf"]) q.append("expand[]", f);
    return (await (await hub("/api/models?" + q)).json()).map(m => ({ ...m, created_at: m.createdAt, architecture: m.gguf ? m.gguf.architecture : null, compatible: null, gguf: undefined }));
  },
  async hub_files({ repo }) {
    const info = await (await hub("/api/models/" + validRepo(repo) + "?blobs=true")).json();
    return (info.siblings || []).filter(s => /\.(gguf|safetensors)$/i.test(s.rfilename)).map(s => ({ name: s.rfilename, bytes: s.size ?? null }));
  },
  hub_readme: async ({ repo }) => (await (await hub("/" + validRepo(repo) + "/raw/main/README.md")).text()).slice(0, 262144),
  hub_account: () => null,
  download_model: download,
  cancel_download: ({ id: key }) => {
    const w = downloads.get(key);
    if (!w) return;
    w.terminate(); downloads.delete(key);
    emit("cascade://download", { id: key, kind: "error", error: "Download cancelled" });
  },
  session_events: () => [],
  session_markdown: ({ id }) => markdown(find(id)),
  export_sessions: () => JSON.stringify(read(), null, 2),
  fork_session: ({ id, mode }) => fork(find(id), mode),
  fork_session_from: ({ id, shown }) => fork(find(id), null, shown + 1),
  archive_session: ({ id, archived }) => change(id, s => { s.archived = archived; }),
  list_archived_sessions: () => read().filter(s => s.archived).map(summary),
  memory_add: ({ text_value }) => {
    const m = memory(), item = { id: id("memory"), title: text_value.slice(0, 40), text: text_value, created_at: now(), source: "Manual" };
    m.items.push(item); keepMemory(m); return item;
  },
  memory_edit: ({ id, text_value }) => {
    const m = memory(), item = m.items.find(i => i.id === id);
    if (!item) throw new Error("That memory is not saved here");
    item.text = text_value; item.title = text_value.slice(0, 40); keepMemory(m); return item;
  },
  memory_delete: ({ id }) => { const m = memory(); m.items = m.items.filter(i => i.id !== id); keepMemory(m); },
  set_mode_instructions: ({ mode, instructions }) => { localStorage.setItem(MODES, JSON.stringify({ ...stored(MODES, {}), [mode]: instructions })); },
  async bootstrap() {
    await ready;
    return {
      hardware: { ram_bytes: (navigator.deviceMemory || 4) * 1073741824, gpu: null },
      models: models.map(m => ({ id: m.name, format: "gguf", bytes: m.bytes })),
      config: { context_window: 4096, temperature: 0.7, top_p: 0.95, max_tokens: 1024, streaming: true, safety: "standard", auto_title: true, language: "en", model: null, ...stored(CONFIG, {}) },
      workspace: null, network: { mode: "Deny", domains: [] }, components: [],
    };
  },
  provider_states: () => Object.entries(KEYLESS).map(([id, p]) => ({ id, connected: true, configured: true, base_url: null, default_model: p.model, key_from_environment: false, has_key: false })),
  provider_models: ({ id }) => KEYLESS[id] ? [KEYLESS[id].model] : [],
  local_models: async () => { await ready; return models.map(m => ({ id: m.name, format: "gguf", bytes: m.bytes })); },
  list_sessions: () => read().filter(s => !s.archived).map(summary),
  load_session: ({ id }) => full(find(id)),
  send_message: async ({ request }) => {
    if (running) throw new Error("The browser engine answers one chat at a time");
    await ready;
    let name = String(request.model || "");
    if (name.startsWith("local:") && !models.some(m => m.name === name.slice(6))) throw new Error("Add that GGUF model again (Open GGUF)");
    if (!name.startsWith("local:") && !name.startsWith("provider:")) { if (!models.length) throw new Error("Add a model first: open a GGUF file or pick one in the Model hub"); name = "local:" + models[0].name; }
    const session = request.session_id ? find(request.session_id) : { id: "web-" + Date.now(), mode: request.mode, title: request.prompt.slice(0, 60), messages: [], temporary: !!request.temporary };
    if (request.regenerate) { while (session.messages.length && session.messages.at(-1).role !== "user") session.messages.pop(); }
    else session.messages.push({ role: "user", content: request.prompt });
    session.model = request.model; session.updated_at = now();
    if (!session.temporary) save(session);
    const turn = "turn-" + ++seq;
    running = { turn, session: session.id, text: "" };
    const started = { turn_id: turn, session: full(structuredClone(session)) };
    setTimeout(() => generate(turn, session, name));
    return started;
  },
  cancel_turn: () => {
    if (!running) return;
    const { turn, session } = running;
    running = null;
    if (abort) abort.abort();
    // Generation blocks the worker, so stopping it means starting a new one.
    if (openName) { worker.terminate(); waiting.clear(); startWorker(); }
    emit("cascade://turn", { turn_id: turn, session_id: session, kind: "cancelled" });
  },
  rename_session: ({ id, title }) => change(id, s => { s.title = title; }),
  pin_session: ({ id, pinned }) => change(id, s => { s.pinned = pinned; }),
  delete_session: ({ id }) => write(read().filter(s => s.id !== id)),
  delete_all_sessions: () => write([]),
  search_history: ({ query }) => {
    const needle = String(query || "").trim().toLowerCase();
    if (!needle) return [];
    return read().flatMap(s => s.messages.filter(m => m.content.toLowerCase().includes(needle)).slice(0, 3).map(m => {
      const from = Math.max(0, m.content.toLowerCase().indexOf(needle) - 40);
      return { session_id: s.id, title: s.title, kind: m.role, snippet: m.content.slice(from, from + 120), at: s.updated_at };
    })).slice(0, 50);
  },
  ide_open: () => { location.href = "ide/index.html"; },
  editor_open: () => { location.href = "studio/index.html"; },
  save_config: ({ config_value }) => { localStorage.setItem(CONFIG, JSON.stringify(config_value)); return config_value; },
  get_mode_instructions: ({ mode }) => stored(MODES, {})[mode] || "",
  // Empty answers for what the interface asks for while starting.
  memory_state: memory,
  memory_settings: ({ settings }) => { keepMemory({ ...memory(), settings }); },
  // One entry, not none: the capabilities page reloads for as long as the list is empty.
  features_list: () => [{ feature: { id: "tool.web_search", group: "web", name: "Web search", description: "Available in the desktop app.", sends_data: false }, on: false }],
  extensions_catalog: () => ({ plugins: [], skills: [], errors: [] }),
  commands_list: () => [],
  model_folders: () => ({ folders: [], auto_detect: false }),
  projects_list: () => [],
  connectors_list: () => ({ status: [], servers: [] }),
  mods_list: () => ({ mods: [], errors: [] }),
  mods_themes: () => [],
  deep_links: () => [],
  launch_intent: () => [],
  notebooks_list: () => [],
  artifact_list: () => [],
  web_bookmarks: () => [],
  mcp_presets: () => [],
  connector_history: () => [],
  gateway_keys: () => [],
  gateway_pending: () => [],
  gateway_traffic: () => [],
  gateway_routers: () => [],
  loaded_models: async () => { await ready; return models.map(m => m.name); },
  list_flows: () => [],
  flow_runs: () => [],
  herd_list: () => [],
  ideas_list: () => [],
  restore_list: () => [],
  scrapbox_list: () => [],
  lookout_inbox: () => [],
  maps_local_regions: () => [],
  explore_access: () => ({ hosts: [], blocked: [] }),
  voice_settings: () => ({ read_answers: false }),
  media_tools: () => ({ images: false }),
  image_models: () => [],
  generation_presets: () => [],
  audio_models: () => [],
  routines_list: () => [],
  context_usage: () => null,
  health_data: () => null,
  finance_markets: () => null,
  finance_watchlist: ({ list }) => (list ? keep("watchlist", list) : kept("watchlist", [])),
  finance_book: () => book(),
  finance_holding_save: ({ holding }) => edit(b => b.holdings.push({ ...holding, id: crypto.randomUUID() })),
  finance_holding_remove: ({ id }) => edit(b => (b.holdings = b.holdings.filter(h => h.id !== id))),
  finance_alert_save: ({ alert }) => edit(b => b.alerts.push({ ...alert, id: crypto.randomUUID() })),
  finance_alert_remove: ({ id }) => edit(b => (b.alerts = b.alerts.filter(h => h.id !== id))),
  lookout_settings: () => kept("lookout", { every_minutes: 180, watches: [], guidance: "", model: null }),
  lookout_set_settings: ({ settings }) => keep("lookout", settings),
  tags_settings: () => kept("tags", { chats: false, persona: "", model: null }),
  tags_set_settings: ({ settings }) => keep("tags", settings),
  search_open: () => { throw new Error("Search needs the SE server: add its URL in Settings, or use the desktop app"); },
};

window.addEventListener("unhandledrejection", e => { if (e.reason && e.reason.message === "This needs the Cascade desktop app") e.preventDefault(); });
let banner;
let lastNav = 0, lastPage = "";
const missing = {};
window.addEventListener("click", e => { if (e.target.closest && e.target.closest("[data-nav]")) { lastNav = Date.now(); lastPage = e.target.closest("[data-nav]").dataset.nav; } }, true);
function needsDesktop() {
  if (Date.now() - lastNav > 4000) return;
  const main = document.querySelector("main.main");
  if (!main) return;
  if (!banner) {
    banner = document.createElement("div");
    banner.setAttribute("role", "status");
    banner.style.cssText = "position:absolute;left:50%;top:12px;transform:translateX(-50%);z-index:40;padding:8px 14px;border-radius:10px;background:var(--panel,#111);color:var(--text,#fff);border:1px solid var(--line,#333);font-size:12.5px;pointer-events:none";
    banner.textContent = "Part of this page needs the Cascade desktop app and is unavailable in the browser.";
    window.addEventListener("click", e => { if (e.target.closest && e.target.closest("[data-nav]")) banner.hidden = true; }, true);
  }
  if (getComputedStyle(main).position === "static") main.style.position = "relative";
  main.append(banner);
  banner.hidden = false;
}
const scadeLogs = new Map();
window.CascadeScade = {
  async load(files) {
    for (const file of files) {
      if (!file.name.endsWith(".jsonl")) continue;
      const lines = (await file.text()).split("\n").flatMap(l => { try { return [JSON.parse(l)]; } catch { return []; } });
      if (lines.length) scadeLogs.set(file.name.slice(0, -6), lines);
    }
  },
};
const APP_COMMANDS = {
  scade: {
    scade_sessions: () => [...scadeLogs].map(([id, lines]) => {
      const start = lines.find(l => l.event === "start") || {}, agent = lines.findLast(l => l.event === "agent");
      const calls = lines.filter(l => l.event === "call");
      return { id, server: start.server, cwd: start.cwd, started: start.at, agent: agent && agent.name, agentVersion: agent && agent.version,
        calls: calls.length, failed: calls.filter(c => c.ok === false).length, last: lines.at(-1).at, running: false };
    }).sort((a, b) => b.last - a.last),
    scade_calls: ({ id }) => (scadeLogs.get(id) || []).filter(l => l.event === "call"),
    scade_forget: () => scadeLogs.clear(),
  },
};
const API = { on: () => sessionStorage.getItem("cascade.web.api") === "on", traffic: [] };
Object.assign(commands, window.CascadeWebGit.commands, window.CascadeWebGraph.commands, {
  gateway_status: () => (API.on() ? Number(sessionStorage.getItem("cascade.web.port")) || 8686 : null),
  gateway_start: ({ port }) => {
    if (!navigator.serviceWorker?.controller) throw new Error("Reload the page once so the service worker can answer");
    sessionStorage.setItem("cascade.web.api", "on");
    sessionStorage.setItem("cascade.web.port", port);
  },
  gateway_stop: () => sessionStorage.removeItem("cascade.web.api"),
  gateway_keys: () => [],
  gateway_pending: () => [],
  gateway_routers: () => [],
  gateway_exposure: () => ({ lan: false, relays: [] }),
  gateway_traffic: ({ clear }) => (clear ? (API.traffic = []) : API.traffic),
  loaded_models: () => [],
});

async function apiRequest(path, body) {
  if (!API.on()) return { status: 503, body: { error: { message: "The API server is off" } } };
  await ready;
  if (path === "models") return { status: 200, body: { object: "list", data: models.map((m) => ({ id: m.name, object: "model", owned_by: "local" })) } };
  if (!models.length) return { status: 400, body: { error: { message: "Add a model in Cascade first" } } };
  if (running) return { status: 429, body: { error: { message: "The browser engine answers one request at a time" } } };
  const name = models.some((m) => m.name === body.model) ? body.model : models[0].name;
  const turns = (body.messages || []).filter((m) => m.role !== "system").map((m) => ({ role: m.role === "assistant" ? "assistant" : "user", content: String(m.content) }));
  const system = (body.messages || []).find((m) => m.role === "system")?.content;
  if (!turns.length) return { status: 400, body: { error: { message: "messages is empty" } } };
  running = { turn: "api-" + ++seq, session: null, text: "" };
  try {
    if (openName !== name) { await call("open", { name }); openName = name; }
    await call("answer", { request: { turns, system, max_tokens: body.max_tokens || 1024, context: stored(CONFIG, {}).context_window || 4096, temperature: body.temperature ?? 0.7 } });
    return { status: 200, stream: !!body.stream, body: { id: running.turn, object: "chat.completion", created: Math.floor(Date.now() / 1000), model: name, choices: [{ index: 0, message: { role: "assistant", content: running.text }, finish_reason: "stop" }] } };
  } catch (e) {
    return { status: 500, body: { error: { message: String(e.message || e) } } };
  } finally {
    running = null;
  }
}

navigator.serviceWorker?.addEventListener("message", async ({ data, ports }) => {
  if (data?.type !== "api") return;
  const started = Date.now();
  const answer = await apiRequest(data.path, data.body);
  API.traffic.push({ at: started, method: data.method, path: "/v1/" + data.path, key: null, model: answer.body.model || null, status: answer.status, millis: Date.now() - started, input_tokens: 0, output_tokens: 0 });
  API.traffic.splice(0, API.traffic.length - 200);
  ports[0].postMessage(answer);
});
navigator.serviceWorker?.startMessages();

async function invoke(command, args = {}) {
  const slash = command.indexOf("/");
  if (slash > 0 && !command.startsWith("plugin:")) {
    const app = command.slice(0, slash), name = command.slice(slash + 1);
    const table = app === "git" ? window.CascadeWebGit && window.CascadeWebGit.commands : APP_COMMANDS[app];
    if (table && Object.hasOwn(table, name)) return table[name](args);
    (missing[command] ||= new Set()).add(lastPage);
    throw new Error("This needs the Cascade desktop app");
  }
  if (!Object.hasOwn(commands, command)) { (missing[command] ||= new Set()).add(lastPage); needsDesktop(); throw new Error("This needs the Cascade desktop app"); }
  return commands[command](args);
}
function listen(event, fn) {
  (listeners[event] ||= []).push(fn);
  return Promise.resolve(() => { listeners[event] = listeners[event].filter(x => x !== fn); });
}

window.__TAURI__ = {
  core: { invoke, convertFileSrc: p => p },
  event: { listen, emit: async (e, p) => emit(e, p) },
  app: { getVersion: async () => "web" },
  opener: { openUrl: async url => { if (/^https?:/i.test(url)) window.open(url, "_blank", "noopener"); } },
  dialog: { open: async () => null, save: async () => null },
};
window.CascadeWeb = {
  missing: () => Object.fromEntries(Object.entries(missing).map(([k, v]) => [k, [...v]])),
  invoke, listen,
  async addModel(file) {
    if (!/\.gguf$/i.test(file.name)) throw new Error("Choose a .gguf file");
    models = (await call("add", { name: file.name, file })).models;
    return file.name;
  },
};
// The service worker isolates this page, which the GPU worker needs; the first visit reloads once to get that.
if ("serviceWorker" in navigator && window.isSecureContext) {
  // In the browser extension its own background worker is this service worker.
  const registered = location.protocol.endsWith("-extension:") ? Promise.resolve() : navigator.serviceWorker.register("sw.js");
  registered.then(() => navigator.serviceWorker.ready).then(() => {
    if (window.crossOriginIsolated || sessionStorage.getItem("cascade.web.isolated")) return;
    sessionStorage.setItem("cascade.web.isolated", "1");
    location.reload();
  }).catch(e => console.warn("no service worker: the engine runs on the processor", e));
}
startWorker();
})();
