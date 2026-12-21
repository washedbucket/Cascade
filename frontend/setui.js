// Settings laid out like Unsloth Studio's: a searchable list on the left (Settings first, then Cascade's own extras),
// a title and a one-line summary on top of each page, and flat rows that say what each setting does. The pages the
// shell already had keep their content; System, Chat, API, Remote & LAN, Connections, Accounts, Voice, Browser,
// Shortcuts, Data, Library, Logs and About are new and read their state from the backend.

(() => {
const B = window.CascadeBridge;
if (!B || typeof TABS !== "object" || typeof VIEWS !== "object") return;
const { call, fail } = B;
const mem = B.shell.mem;

// a new interface language takes effect on a reload, since i18n.js translates labels once as they appear
if (typeof applyGeneral === "function" && window.CASCADE_LANG) {
  const baseApply = applyGeneral;
  window.applyGeneral = function () { baseApply.apply(this, arguments); if ((S.set.uiLang || "auto") !== CASCADE_LANG.saved) location.reload(); };
}

Object.assign(P, {
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 20c1.5-3.5 4.4-5 8-5s6.5 1.5 8 5"/>',
  wifi: '<path d="M2 8.5a15 15 0 0 1 20 0M5 12a10 10 0 0 1 14 0M8.5 15.5a5 5 0 0 1 7 0"/><circle cx="12" cy="19" r="1"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>',
  keyboard: '<rect x="2.5" y="6" width="19" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
  library: '<path d="M4 4v16M8 4v16M12 5l4 15M17 4.5l3 15"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
  logs: '<rect x="4" y="3" width="16" height="18" rx="2"/><path d="M8 8h8M8 12h8M8 16h5"/>',
  chat: '<path d="M4 5h16v11H9l-5 4z"/>',
  palette: P.palette || '<circle cx="12" cy="12" r="9"/><circle cx="8" cy="10" r="1"/><circle cx="12" cy="7.5" r="1"/><circle cx="16" cy="10" r="1"/>',
});

// ---------------------------------------------------------------- pages, in Unsloth's order, then Cascade's extras
const MAIN = [
  ["general", "General", "settings", "Global preferences for Cascade."],
  ["account", "Profile", "user", "How your profile appears in Cascade."],
  ["appearance", "Appearance", "palette", "How Cascade looks on this device."],
  ["system", "System", "cpu", "Monitor this computer's hardware and tune Cascade's inference engine."],
  ["chat", "Chat", "chat", "Defaults for every conversation."],
  ["sandbox", "Sandbox", "shield", "Whether Python and terminal tool calls run inside an operating system sandbox on this computer."],
  ["api", "API", "server", "Use Cascade from other apps through its OpenAI- and Anthropic-compatible server."],
  ["remote", "Remote & LAN", "wifi", "Use Cascade and its API from your phone or another computer."],
  ["connections", "Connections", "link", "Hosted models: OpenAI, Anthropic, Gemini, OpenRouter or any compatible endpoint."],
  ["accounts", "Accounts", "users", "The accounts Cascade signs in to for you."],
  ["agents", "Agents", "terminal", "Connect coding agents like Claude Code and Codex to a local model."],
  ["voice", "Voice", "mic", "Dictation and reading answers aloud."],
  ["browser", "Browser", "globe", "SE, Cascade's private search and browser."],
  ["shortcuts", "Shortcuts", "keyboard", "Keyboard shortcuts."],
  ["data", "Data", "database", "Your chats, files and everything Cascade keeps on this computer."],
  ["library", "Library", "library", "What the Library shows."],
  ["logs", "Logs", "logs", "What Cascade wrote to its log, for when something goes wrong."],
  ["about", "About", "info", "Versions, hardware, help and license."],
];
const EXTRA = [
  ["capabilities", "Capabilities", "zap", "Turn Cascade's tools on and off."],
  ["models", "Local models", "hdd", "Models on this computer, and downloads from Hugging Face."],
  ["memory", "Memory", "brain", "What Cascade remembers between conversations."],
  ["instructions", "Instructions", "book", "Instructions for Chat, Cowork and Code."],
  ["skills", "Skills & Plugins", "blocks", "Skills and plugins the assistant can use."],
  ["extensions", "Extensions", "zap", "Connectors, MCP servers and mods."],
  ["automation", "Automation", "workflow", "Tasks and workflows that run on their own."],
  ["network", "Network", "globe", "Internet access, DNS and the sites Cascade may reach."],
  ["config", "Engine & config", "sliders", "Model defaults, sampling, the agent and long context."],
  ["developer", "Developer", "terminal", "CSS theme editing and diagnostics."],
];
// Words people search for that a page may not show until it has loaded.
const KEYS = {
  general: "version update hugging face token language spell startup tray awake notifications sound",
  account: "name avatar picture nickname stats streak tokens persona preferences",
  appearance: "theme dark light accent color palette font size scale transparent css slogan animations",
  system: "cpu ram disk vram gpu threads memory monitor hardware engine streaming kv cache priority",
  chat: "send enter shortcut paste context compact scroll thinking read aloud",
  sandbox: "high low landlock seatbelt bubblewrap isolation permissions",
  api: "server keys openai anthropic traffic port loaded model approval",
  remote: "lan tunnel public address pinggy localhost.run phone network wifi internet",
  connections: "provider api key openai anthropic gemini mistral deepseek openrouter endpoint",
  accounts: "sign in hugging face providers connectors mcp",
  agents: "claude code codex opencode aider coding agent",
  voice: "dictation microphone speech tts read aloud voice speed sounds volume",
  browser: "se search safe ads trackers blocked sites filter lists",
  shortcuts: "keyboard keys hotkeys",
  data: "export delete chats archive files restore memory import statistics reset",
  library: "tabs pinned chats code artifacts",
  logs: "debug log errors",
  about: "version license hardware help tour parts installed components studio train code browser",
  config: "temperature top p context window max tokens permission mode yarn helper model kv computer use",
  network: "dns allowlist blocklist https internet",
};
const META = {};
[...MAIN, ...EXTRA].forEach(([id, label, icon, sub]) => { META[id] = { label, icon, sub }; });
TABS.splice(0, TABS.length, ...[...MAIN, ...EXTRA].map(([id, label, icon]) => [id, label, icon]));
const isExtra = id => EXTRA.some(t => t[0] === id);

// ---------------------------------------------------------------- small building blocks
const US = { q: "", text: {}, mon: null, monTimer: 0, live: mem.get("sysLive", true), voice: null, voices: null, se: null, logs: null, logMode: mem.get("logMode", "3s"), logQ: "", logTimer: 0, hf: undefined, version: null, update: null, checking: false, providers: null };
const repaint = () => { if ($("#setBody")) renderSettings(); };
const btn = (label, act, extra = "") => `<button class="btn sm" data-us="${act}" ${extra}>${label}</button>`;
const ok = v => v === undefined || v === null;
const GiB = b => (b / 1073741824).toFixed(b >= 10 * 1073741824 ? 0 : 1) + " GiB";
const kv = (k, v) => `<div class="row"><span class="row-t"><b>${k}</b></span><span class="us-val">${v}</span></div>`;
function defaults() {
  const d = { spell: true, sendKey: "Enter", ctxUsage: true, pasteLimit: "4000", scroll: "Auto-scroll", scrollBtn: true, readBtn: true };
  let changed = false;
  Object.entries(d).forEach(([k, v]) => { if (ok(S.set[k])) { S.set[k] = v; changed = true; } });
  if (changed) saveSet();
}
defaults();

// ---------------------------------------------------------------- General
const baseGeneral = VIEWS.general;
async function loadVersion() {
  try { US.version = window.__TAURI__ && window.__TAURI__.app ? await window.__TAURI__.app.getVersion() : null; } catch { US.version = null; }
  if (!US.version) try { const v = await call("update_versions", { include_online: false }); US.version = (v.find(x => x.current) || {}).version || "dev"; } catch { US.version = "dev"; }
  if (tab === "general" || tab === "about") repaint();
}
function hfLoad() { if (US.hf !== undefined) return; US.hf = null; call("hub_account").then(a => { US.hf = a || ""; repaint(); }).catch(() => { US.hf = ""; repaint(); }); }
VIEWS.general = () => {
  if (!US.version) loadVersion();
  hfLoad();
  const next = B.pendingUpdate;
  const upd = next ? row(`Cascade ${esc(next.version)} is available`, next.notes || "Install it now or later from the tray.", `<button class="btn sm primary" data-us="install">Install</button>`)
    : row(US.update === false ? "Cascade is up to date" : "Updates", US.update === false ? "Cascade keeps checking automatically." : "Cascade checks for new versions automatically. You can also check here at any time.", btn(US.checking ? "Checking…" : US.update === false ? "Check again" : "Check now", "check", US.checking ? "disabled" : ""));
  let rest = baseGeneral();
  const cut = rest.indexOf('<div class="sec">Notifications</div>');
  rest = cut >= 0 ? rest.slice(cut) : rest;
  return `${kv("Cascade version", `<code>${esc(US.version || "…")}</code>`)}
${upd}
${row("Earlier versions", "Reinstall a version kept on this computer, or one from the release history.", btn("Versions", "versions"))}
<div class="sec">Account</div>
${row("Hugging Face token", US.hf ? `Signed in as ${US.hf}. Used to download gated and private models.` : "Used to download gated models (Llama, Gemma, FLUX dev) and your private ones. Stored encrypted on this computer.", `<span class="flex" style="gap:8px"><input class="input" id="usHf" type="password" placeholder="${US.hf ? "hf_… (saved)" : "hf_…"}" style="width:200px" autocomplete="off">${btn("Save", "hf-save")}${US.hf ? btn("Clear", "hf-clear") : ""}</span>`)}
<div class="sec">Language</div>
${row("Interface language", "The language of Cascade's menus and labels. Automatic follows the system.", cs("set.uiLang", [["auto", "Automatic"], ...Object.entries(window.CASCADE_LANG ? CASCADE_LANG.names : { en: "English" })]))}
${row("Response language", "The language Cascade answers in.", cs("cfg.lang", ["Auto", "English", "Türkçe", "Deutsch", "Español", "Français"]))}
${row("Spell check", "Underline misspelled words as you type.", sw("set.spell"))}
<div class="sec">Startup</div>
${row("Keep running in the tray", "Closing the window keeps Cascade running in the system tray so scheduled tasks and long jobs continue. Quit from the tray icon.", sw("extra.tray"))}
${row("Keep computer awake", "Stops the computer from sleeping while Cascade is answering or making a 3D model.", sw("extra.awake"))}
${rest.replace(/<div class="sec">Desktop app<\/div>[\s\S]*$/, "")}`;
};

// ---------------------------------------------------------------- Profile: name and picture, then stats
const baseAccount = VIEWS.account;
VIEWS.account = () => {
  const html = baseAccount();
  return html.replace('<div class="sec first">Profile</div>', "") + (B.profileStats ? `<div class="us-stats">${B.profileStats()}</div>` : "");
};

// ---------------------------------------------------------------- Appearance: the home screen next to the theme
const baseAppearance = VIEWS.appearance;
VIEWS.appearance = () => `${baseAppearance()}
<div class="sec">Preferences</div>
${row("Home slogan", "The headline above the chat box on the home screen.", `<input class="input" style="width:210px" data-bind="set.slogan" value="${esc(S.set.slogan || "")}">`)}
${row("Animations", "Hover, popout, fade and scroll smoothing across the app.", seg("set.anim", ["Full", "Reduced", "Off"]))}`;

// ---------------------------------------------------------------- System: live monitor and the engine
async function monitor() {
  const first = !US.mon;
  try { US.mon = await call("system_monitor"); } catch (e) { if (!US.mon) US.mon = { error: String(e) }; }
  if (first && (tab === "system" || tab === "about")) repaint();
  else if (tab === "system" && $("#usMon")) $("#usMon").innerHTML = monitorHtml();
}
function monitorTick() {
  clearInterval(US.monTimer);
  if (!US.live) return;
  US.monTimer = setInterval(() => { if (tab !== "system" || !$("#setBody")) { clearInterval(US.monTimer); return; } monitor(); }, 2000);
}
function gauge(title, pct, big, small) {
  const p = Math.max(0, Math.min(100, pct || 0));
  return `<div class="us-gauge"><div class="us-gh"><span>${title}</span><b>${Math.round(p)}%</b></div><div class="us-gb">${big}</div><small>${small}</small><div class="us-bar"><i style="width:${p}%"></i></div></div>`;
}
function monitorHtml() {
  const m = US.mon;
  if (!m) return `<div class="empty-list">Reading…</div>`;
  if (m.error) return `<div class="empty-list">${esc(m.error)}</div>`;
  const ram = m.ram_bytes - m.ram_available_bytes, disk = m.disk_bytes - m.disk_free_bytes, g = m.gpu;
  return `<div class="us-gauges">
${gauge("CPU", m.cpu_percent, m.cpu_mhz ? (m.cpu_mhz / 1000).toFixed(2) + " GHz" : esc(m.cpu_name || "Processor"), `${m.logical_cores} logical${m.physical_cores ? ` / ${m.physical_cores} physical` : ""} cores`)}
${gauge("RAM", ram / Math.max(1, m.ram_bytes) * 100, `${GiB(ram)} / ${GiB(m.ram_bytes)}`, `${GiB(m.ram_available_bytes)} free`)}
${gauge("Disk", disk / Math.max(1, m.disk_bytes) * 100, `${GiB(disk)} / ${GiB(m.disk_bytes)}`, `${GiB(m.disk_free_bytes)} free${m.disk_mount ? " on " + esc(m.disk_mount) : ""}`)}
${g ? gauge("VRAM", (g.vram_bytes - g.vram_free_bytes) / Math.max(1, g.vram_bytes) * 100, `${GiB(g.vram_bytes - g.vram_free_bytes)} / ${GiB(g.vram_bytes)}`, `${GiB(g.vram_free_bytes)} free${ok(g.utilization_percent) ? "" : ` · ${g.utilization_percent}% load`}`) : gauge("GPU", 0, "No GPU memory found", "Cascade runs on the processor, or a GPU without a memory reading")}
</div>${m.cpu_name ? `<p class="hint">${esc(m.cpu_name)}${g ? " · " + esc(g.name) : ""}</p>` : ""}`;
}
const engine = () => Object.assign({ threads: 0, memory_percent: 60, gpu: true, vram_mb: 0, boost_priority: true, kv_bits: 16, long_context: true, stream: null, helper: true, mtp: true }, (B.boot && B.boot.config && B.boot.config.engine) || {});
function saveEngine(patch) {
  const e = Object.assign(engine(), patch);
  if (B.boot && B.boot.config) B.boot.config.engine = e;
  B.saveConfig({ engine: e });
}
VIEWS.system = () => {
  if (!US.mon) monitor();
  monitorTick();
  const e = engine(), cores = (US.mon && US.mon.logical_cores) || navigator.hardwareConcurrency || 8;
  const pickSeg = (key, list, now) => `<div class="seg">${list.map(([v, l]) => `<button data-us="eng" data-k="${key}" data-v="${v}" class="${String(now) === String(v) ? "active" : ""}">${l}</button>`).join("")}</div>`;
  return `<div class="us-tools"><label class="us-live">Live updates <button class="switch ${US.live ? "on" : ""}" data-us="live" role="switch" aria-checked="${US.live}"><i></i></button></label></div>
<div class="sec first">Live monitor</div><div id="usMon">${monitorHtml()}</div>
<div class="sec">Inference engine</div>
${row("Use the GPU", "Runs layers on the graphics card when one is found (CUDA, Vulkan, Metal or DirectX through wgpu). Off keeps everything on the processor.", `<button class="switch ${e.gpu ? "on" : ""}" data-us="eng-sw" data-k="gpu" role="switch" aria-checked="${e.gpu}"><i></i></button>`)}
${row("GPU memory cap", "The most video memory Cascade may use, in MB. 0 lets it use what is free.", `<input class="input" type="number" min="0" step="256" value="${e.vram_mb}" data-us-num="vram_mb" style="width:120px">`)}
${row("CPU threads", `Threads for the processor part of a model. 0 picks for you (this computer has ${cores}).`, `<input class="input" type="number" min="0" max="${cores * 2}" value="${e.threads}" data-us-num="threads" style="width:120px">`)}
${row("Memory budget", "The share of RAM a model may use before its weights stream from disk.", `<input class="input" type="number" min="10" max="90" value="${e.memory_percent}" data-us-num="memory_percent" style="width:90px"> %`)}
${row("Weight streaming", "Models larger than memory read their weights from disk as they run. Automatic decides from free memory.", pickSeg("stream", [["auto", "Automatic"], ["true", "Always"], ["false", "Never"]], e.stream === null || e.stream === undefined ? "auto" : String(e.stream)))}
${row("Multi-token prediction (MTP)", "Models that ship their own prediction head (DeepSeek V3, GLM-4.5 and later, MiMo) guess the next few tokens with it and check them in one pass: the same answer, faster. A helper model, when one is installed, is used instead.", `<button class="switch ${e.mtp !== false ? "on" : ""}" data-us="eng-sw" data-k="mtp" role="switch" aria-checked="${e.mtp !== false}"><i></i></button>`)}
${row("Helper model", "A smaller installed model of the same family drafts tokens for the large one to check.", `<button class="switch ${e.helper ? "on" : ""}" data-us="eng-sw" data-k="helper" role="switch" aria-checked="${!!e.helper}"><i></i></button>`)}
${row("High priority", "Asks the operating system to schedule the engine ahead of background programs while it answers.", `<button class="switch ${e.boost_priority ? "on" : ""}" data-us="eng-sw" data-k="boost_priority" role="switch" aria-checked="${e.boost_priority}"><i></i></button>`)}
${row("KV cache", "Bits per value in the attention cache: fewer bits fit longer chats in memory.", pickSeg("kv_bits", [["16", "16-bit"], ["8", "8-bit"], ["4", "4-bit"]], e.kv_bits))}
<p class="hint">The engine is Cascade's own, written in Rust: nothing else is installed or started to run a model.</p>`;
};

// ---------------------------------------------------------------- Chat
VIEWS.chat = () => `${row("Manage chats", "Search, sort and organize chats, projects and sections.", `<button class="btn sm" data-us="library">${ic("book")}Open Library</button>`)}
<div class="sec">Chat defaults</div>
${row("Send shortcut", S.set.sendKey === "Enter" ? "Enter sends. Shift + Enter adds a new line." : "Ctrl + Enter sends. Enter adds a new line.", seg("set.sendKey", ["Enter", "Ctrl+Enter"]))}
${row("Context window usage", "Shows how full the model's context is next to the message box. Click it for the breakdown.", sw("set.ctxUsage"))}
${row("Condense long pastes", `Pastes of ${(+S.set.pasteLimit || 0).toLocaleString()} characters or more become .txt attachments.`, cs("set.pasteLimit", [["0", "Off"], ["2000", "2,000"], ["4000", "4,000"], ["8000", "8,000"], ["16000", "16,000"]]))}
${row("Auto-compact long chats", "Older turns are summarized when a chat fills its context.", sw("extra.auto"))}
${row("Show thinking", "Lets you open a model's thoughts under its answer and watch them while it thinks.", sw("extra.thoughts"))}
${row("Preserve thinking", "Keeps each earlier answer's reasoning in the conversation, so the model remembers how it got there. Local models also reuse more of their cache; uses more context.", `<button class="switch ${preserveOn() ? "on" : ""}" data-us="preserve" role="switch" aria-checked="${preserveOn()}"><i></i></button>`)}
${row("Scroll while generating", "Auto-scroll keeps new text in view. Manual stays put so you can read from the start.", seg("set.scroll", ["Auto-scroll", "Manual"]))}
${row("Scroll to bottom button", "Shows a button to jump back to the latest message after you scroll up.", sw("set.scrollBtn"))}
${row("Read aloud button", "Shows a speaker under assistant answers.", sw("set.readBtn"))}
${B.chatExtras ? B.chatExtras() : ""}`;

// ---------------------------------------------------------------- API and Remote & LAN share the API page's parts
const apiRefresh = () => B.api && B.api.load().then(() => { if (tab === "api" || tab === "remote") repaint(); }).catch(() => {});
VIEWS.api = () => {
  if (!B.api) return `<div class="empty-list">The API server is not available.</div>`;
  if (!US.apiLoaded) { US.apiLoaded = true; apiRefresh(); }
  return `<div class="us-api">${B.api.html(["server", "pending", "routers", "keys", "loaded", "traffic"])}</div>`;
};
VIEWS.remote = () => {
  if (!B.api) return `<div class="empty-list">The API server is not available.</div>`;
  if (!US.apiLoaded) { US.apiLoaded = true; apiRefresh(); }
  const st = B.api.state;
  return `<div class="us-api">${st.port ? "" : B.api.html(["server"])}${B.api.html(["exposure"])}</div>
<p class="hint">Every request from another device still needs an API key, and the first request from a new app waits for your approval under API.</p>`;
};

// ---------------------------------------------------------------- Connections (providers) and Local models
const baseModels = VIEWS.models;
VIEWS.connections = () => {
  const keep = SD.sub.models;
  SD.sub.models = "api";
  try { return baseModels().replace(/^<div class="tabs">[\s\S]*?<\/div>/, ""); } finally { SD.sub.models = keep === "api" ? "local" : keep; }
};
VIEWS.models = function () {
  if (SD.sub.models === "api") SD.sub.models = "local";
  return baseModels().replace(/<button data-sub="models:api"[^>]*>[\s\S]*?<\/button>/, "");
};

// ---------------------------------------------------------------- Accounts: who Cascade signs in as
VIEWS.accounts = () => {
  hfLoad();
  if (!US.providers) { US.providers = []; call("provider_states").then(p => { US.providers = p || []; repaint(); }).catch(() => {}); }
  const keys = SD.keys || {};
  const providers = (SD.providers || []).map(([id, label]) => row(esc(label), keys[id] ? "Signed in with an API key stored encrypted on this computer." : "Not connected.", keys[id] ? `<span class="us-ok">Connected</span>` : `<button class="btn sm" data-us="tab" data-to="connections">Connect</button>`)).join("");
  return `${row("Hugging Face", US.hf ? `Signed in as ${US.hf}.` : US.hf === null ? "Checking…" : "Not signed in. Add a token under General.", US.hf ? `<span class="us-ok">Signed in</span>` : `<button class="btn sm" data-us="tab" data-to="general">Add token</button>`)}
<div class="sec">Model providers</div>${providers || `<div class="empty-list">No providers</div>`}
<div class="sec">Connectors</div>
${row("Connectors and MCP servers", "GitHub, Google, Slack and other services sign in through their own pages.", `<button class="btn sm" data-us="tab" data-to="extensions">Open Extensions</button>`)}
${row("Local and network models", "Point a connection at an Ollama, llama.cpp or LM Studio server on this computer or your network with a custom endpoint.", `<button class="btn sm" data-us="tab" data-to="connections">Add endpoint</button>`)}`;
};

// ---------------------------------------------------------------- Voice
async function voiceLoad() {
  try { US.voice = await call("voice_settings"); } catch (e) { US.voice = { error: String(e) }; }
  if (tab === "voice") repaint();
  call("voice_voices").then(v => { US.voices = v || []; if (tab === "voice") repaint(); }).catch(() => { US.voices = []; });
  builtinVoice(false);
}
// The built-in voice's download state, checked again every few seconds while it downloads and the page is open.
function builtinVoice(start) {
  call("voice_builtin", { start }).then(s => {
    US.vb = s; if (tab === "voice") repaint();
    clearTimeout(US.vbTimer);
    if (s === "downloading") US.vbTimer = setTimeout(() => { if (tab === "voice") builtinVoice(false); }, 3000);
  }).catch(() => { US.vb = null; });
}
function voiceSave() { const v = Object.assign({}, US.voice); delete v.error; call("voice_save", { settings: v }).then(s => { US.voice = s; }).catch(fail); }
VIEWS.voice = () => {
  if (!US.voice) { voiceLoad(); return `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`; }
  if (US.voice.error) return `<div class="empty-list">${esc(US.voice.error)}</div>`;
  const v = US.voice, s = v.sounds || {};
  const kind = e => (e && e.kind) || "system";
  const vsw = (k, on) => `<button class="switch ${on ? "on" : ""}" data-us="voice-sw" data-k="${k}" role="switch" aria-checked="${!!on}"><i></i></button>`;
  const voices = (US.voices || []).map(n => `<option value="${esc(n)}"${n === v.voice ? " selected" : ""}>${esc(n)}</option>`).join("");
  return `<div class="sec first">Dictation</div>
${row("Speech to text", "System uses this computer's own recognizer, offline. Off hides the microphone button.", `<select class="us-select" data-us-voice="listening">${[["system", "System"], ["off", "Off"]].map(([x, l]) => `<option value="${x}"${kind(v.listening) === x ? " selected" : ""}>${l}</option>`).join("")}${kind(v.listening) === "provider" ? `<option value="provider" selected>${esc(v.listening.provider)}</option>` : ""}</select>`)}
${row("Dictation language", "The language to recognize. Automatic follows the system.", `<input class="input" style="width:160px" placeholder="Automatic" value="${esc(v.language || "")}" data-us-voice="language">`)}
${row("Allow cloud voices", "Lets a connected provider transcribe or speak when you pick one. Off keeps your voice on this computer.", vsw("allow_cloud", v.allow_cloud))}
<div class="sec">Read aloud</div>
${row("Read aloud button", "Show a speaker under assistant answers.", sw("set.readBtn"))}
${row("Read replies automatically", "Read each answer aloud as soon as it finishes.", vsw("read_answers", v.read_answers))}
${row("TTS engine", "Cascade voice is built in: natural speech made on this computer by Cascade's own engine. System voices are the ones Windows ships.", `<select class="us-select" data-us-voice="speech">${[["local", "Cascade voice (built in)"], ["system", "System voices"], ["off", "Off"]].map(([x, l]) => `<option value="${x}"${kind(v.speech) === x ? " selected" : ""}>${l}</option>`).join("")}${kind(v.speech) === "provider" ? `<option value="provider" selected>${esc(v.speech.provider)}</option>` : ""}</select>`)}
${kind(v.speech) === "local" ? row("Cascade voice", US.vb === "ready" ? "Ready on this computer." : US.vb === "downloading" ? "Downloading the voice (about 2 GB, once). The system voice reads until it is ready." : US.vb && US.vb !== "missing" ? esc(US.vb) : "Downloads once (about 2 GB) the first time Cascade reads aloud. The system voice reads until it is ready.", US.vb === "ready" ? `<span class="us-ok">Ready</span>` : `<button class="btn sm" data-us="voice-builtin" ${US.vb === "downloading" ? "disabled" : ""}>${US.vb === "downloading" ? "Downloading…" : "Download now"}</button>`) : ""}
${row("Voice", "The voice used to read answers.", kind(v.speech) === "local" ? `<select class="us-select" data-us-voice="voice">${["tara", "leah", "jess", "leo", "dan", "mia", "zac", "zoe"].map(n => `<option value="${n}"${n === (v.voice || "tara") ? " selected" : ""}>${n[0].toUpperCase() + n.slice(1)}</option>`).join("")}</select>` : `<select class="us-select" data-us-voice="voice"><option value="">System default</option>${voices}</select>`)}
${row("Speed", `${(1 + (v.rate || 0) / 10).toFixed(1)}×`, `<input type="range" min="-10" max="10" step="1" value="${v.rate || 0}" data-us-voice="rate" class="us-range">`)}
${row("Preview voice", "Play a short sample.", `<button class="btn sm" data-us="voice-preview">${ic("play")}Preview</button>`)}
<div class="sec">Sounds</div>
${row("Sounds", "Short chimes when an answer finishes, an approval is needed or something fails.", vsw("sounds.enabled", s.enabled))}
${row("Volume", `${Math.round((s.volume || 0) * 100)}%`, `<input type="range" min="0" max="1" step="0.05" value="${s.volume || 0}" data-us-voice="sounds.volume" class="us-range">`)}`;
};

// ---------------------------------------------------------------- Browser: SE
async function seLoad() { try { US.se = await call("se_settings"); } catch (e) { US.se = { error: String(e) }; } if (tab === "browser") repaint(); }
function seSave() { const v = Object.assign({}, US.se); delete v.error; call("se_save_settings", { settings: v }).then(s => { US.se = s; }).catch(fail); }
VIEWS.browser = () => {
  if (!US.se) { seLoad(); return `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`; }
  if (US.se.error) return `<div class="empty-list">${esc(US.se.error)}</div>`;
  const s = US.se, ssw = k => `<button class="switch ${s[k] ? "on" : ""}" data-us="se-sw" data-k="${k}" role="switch" aria-checked="${!!s[k]}"><i></i></button>`;
  const sseg = (k, list) => `<div class="seg">${list.map(([v, l]) => `<button data-us="se-seg" data-k="${k}" data-v="${v}" class="${s[k] === v ? "active" : ""}">${l}</button>`).join("")}</div>`;
  return `<div class="sec first">Search</div>
${row("Safe search", "Filters explicit results.", sseg("safe_search", [["off", "Off"], ["moderate", "Moderate"], ["strict", "Strict"]]))}
${row("AI overview", "A short answer above the results, written by your model from the pages it found.", ssw("ai_overview"))}
${row("Search history", "Keeps your searches on this computer so suggestions improve.", ssw("history"))}
${row("Open results in a new tab", "Results open next to the search instead of replacing it.", ssw("new_tab"))}
${row("Theme", "How SE's pages look.", sseg("theme", [["system", "System"], ["light", "Light"], ["dark", "Dark"]]))}
<div class="sec">Protection</div>
${row("Block ads", "Hides ads on every page with the filter lists below.", ssw("block_ads"))}
${row("Block trackers", "Stops scripts and pixels that follow you between sites.", ssw("block_trackers"))}
${row("Block dangerous sites", "Stops known malware and phishing addresses before they load.", ssw("block_dangerous"))}
${row("Blocked sites", s.blocked_sites.length ? s.blocked_sites.slice(0, 6).join(", ") + (s.blocked_sites.length > 6 ? "…" : "") : "Sites you never want in results.", `<button class="btn sm" data-us="page" data-to="search">Manage</button>`)}
${row("Filter lists and rules", "Cascade's lists, live threat feeds and your own rules.", `<button class="btn sm" data-us="page" data-to="search">Open SE</button>`)}`;
};

// ---------------------------------------------------------------- Shortcuts
VIEWS.shortcuts = () => {
  const list = B.shortcutList || [];
  const keys = k => k.split(" ").map(x => `<span class="kbd">${esc(x)}</span>`).join(" ");
  return list.map(([k, what]) => row(esc(what), "", `<span class="flex" style="gap:4px">${keys(k)}</span>`)).join("") + `${row("Command menu", "Type / in the message box for every command.", `<span class="kbd">/</span>`)}`;
};

// ---------------------------------------------------------------- Data
VIEWS.data = () => `<div class="sec first">Chats</div>
${row("Export conversations", "Copies every conversation to the clipboard as JSON.", `<button class="btn sm" data-act="exportChats">${ic("copy")}Copy JSON</button>`)}
${row("Archived chats", "Chats you archived stay here until you restore or delete them.", `<button class="btn sm" data-us="cmd" data-c="/archive">Open</button>`)}
${row("Clear all chats", "Permanently deletes every conversation on this computer.", `<button class="btn sm danger" data-act="clearChats">${ic("trash")}Delete all</button>`)}
<div class="sec">Files</div>
${row("Generated media", "Images, videos, audio and 3D models you made.", `<button class="btn sm" data-us="page" data-to="library">Manage</button>`)}
${row("Restore points", "Cascade saves files before the assistant changes them, so every edit can be undone.", `<button class="btn sm" data-us="page" data-to="safety">Open</button>`)}
<div class="sec">Memory</div>
${row("Memories", "What Cascade remembers about you between chats.", `<button class="btn sm" data-us="tab" data-to="memory">Manage</button>`)}
${row("Import from another assistant", "ChatGPT, Claude, Gemini, Notion or Obsidian exports.", `<button class="btn sm" data-us="mem-import">Import</button>`)}
<div class="sec">Statistics</div>
${row("Usage statistics", "Turns and tokens per model, kept on this computer for Profile and /usage.", `<button class="btn sm" data-us="stats-clear">Clear</button>`)}
${row("Reset local data", "Clears saved settings, workflows, logos and custom CSS in this window.", `<button class="btn sm danger" data-act="resetAll">${ic("trash")}Reset</button>`)}`;

// ---------------------------------------------------------------- Library
VIEWS.library = () => {
  const hidden = mem.get("libHidden", []) || [], tabs = (B.studio && B.studio.LIBTABS) || [];
  return `<div class="sec first">Tabs</div><p class="hint" style="margin-top:0">Choose which tabs the Library shows. A tab you open from a link still appears.</p>
${tabs.map(([id, l]) => row(esc(l), "", `<button class="switch ${hidden.includes(id) ? "" : "on"}" data-us="lib" data-k="${id}" role="switch" aria-checked="${!hidden.includes(id)}"><i></i></button>`)).join("")}
<div class="sec">Content</div>
${row("Open the Library", "Every chat, code session and artifact in one place.", `<button class="btn sm" data-us="library">${ic("book")}Open Library</button>`)}`;
};

// ---------------------------------------------------------------- Logs
async function logsLoad() {
  try { US.logs = await call("debug_read", { lines: 1500 }); } catch (e) { US.logs = ["Could not read the log: " + e]; }
  if (tab === "logs" && $("#usLog")) paintLog(); else if (tab === "logs") repaint();
}
function logTick() {
  clearInterval(US.logTimer);
  const ms = US.logMode === "live" ? 1000 : US.logMode === "3s" ? 3000 : 0;
  if (ms) US.logTimer = setInterval(() => { if (tab !== "logs" || !$("#setBody")) { clearInterval(US.logTimer); return; } logsLoad(); }, ms);
}
const mask = l => l.replace(/(sk-[A-Za-z0-9_-]{6})[A-Za-z0-9_-]+/g, "$1…").replace(/(hf_[A-Za-z0-9]{4})[A-Za-z0-9]+/g, "$1…").replace(/(Bearer\s+)\S+/gi, "$1…");
function paintLog() {
  const el = $("#usLog"); if (!el) return;
  const q = US.logQ.toLowerCase(), lines = (US.logs || []).filter(l => !q || l.toLowerCase().includes(q));
  const stick = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
  el.textContent = lines.map(mask).join("\n") || "The log is empty.";
  if (stick) el.scrollTop = el.scrollHeight;
  const n = $("#usLogN"); if (n) n.textContent = `${lines.length} lines`;
}
VIEWS.logs = () => {
  if (!US.logs) logsLoad();
  logTick();
  setTimeout(paintLog, 0);
  return `${row("Mode", "How often the view reads the log again.", `<span class="flex" style="gap:8px"><div class="seg">${[["live", "Live"], ["3s", "Every 3 seconds"], ["manual", "Manual"]].map(([v, l]) => `<button data-us="logmode" data-v="${v}" class="${US.logMode === v ? "active" : ""}">${l}</button>`).join("")}</div>${btn(`${ic("refresh")}Refresh now`, "log-refresh")}</span>`)}
<div class="flex" style="gap:8px;margin:12px 0 8px"><div class="field-ico grow">${ic("search")}<input class="input" id="usLogQ" placeholder="Filter lines" value="${esc(US.logQ)}"></div><span class="hint" id="usLogN" style="margin:0"></span></div>
<pre class="us-log" id="usLog"></pre>
<div class="flex" style="gap:8px;flex-wrap:wrap;margin-top:10px">${btn(`${ic("copy")}Copy visible log`, "log-copy")}${btn(`${ic("trash")}Clear log`, "log-clear")}</div>
<p class="hint">API keys and tokens are masked in this view.</p>`;
};

// ---------------------------------------------------------------- Parts of Cascade
// The installer asks which parts to set up and Cascade hides the rest; About turns them back on. A part that is off
// takes its sidebar entries out of the sidebar, its More menu and the sidebar editor.
const PARTS = [
  ["studio", "Studio apps", "Photo, video, audio, 3D, design and office apps in Cascade Studio."],
  ["create", "Image, video and audio generation", "Images, Audio and 3D in the sidebar."],
  ["train", "Training and export", "Train, Data Recipes, Export and Model Arena."],
  ["code", "Code and agents", "Code sessions and Routines."],
  ["browser", "SE browser", "The built-in browser."],
];
const PART_NAV = { studio: ["editor"], create: ["images", "audio", "meshes"], train: ["train", "data", "export", "arena"], code: ["code", "routines"], browser: ["browser"] };
const PART_EXTRA = { create: ["#stImgSub"], browser: ["#webBtn"] };
const partOn = k => !(B.boot && B.boot.components && B.boot.components[k] === false);
function applyParts() {
  let off = $("#czOff");
  if (!off) { off = document.createElement("div"); off.id = "czOff"; off.hidden = true; document.body.appendChild(off); }
  Object.entries(PART_NAV).forEach(([k, ids]) => {
    if (partOn(k)) return;
    ids.forEach(id => { const b = document.querySelector(`#sbNav [data-nav="${id}"]`); if (b) off.appendChild(b); });
    (PART_EXTRA[k] || []).forEach(sel => { const el = $(sel); if (el) off.appendChild(el); });
  });
  if (B.applyNav) B.applyNav();
}
B.ready && B.ready.then(applyParts);

// ---------------------------------------------------------------- About
VIEWS.about = () => {
  if (!US.version) loadVersion();
  if (!US.mon) monitor();
  const hw = (B.boot && B.boot.hardware) || {}, g = (US.mon && US.mon.gpu) || hw.gpu;
  return `${kv("Cascade version", `<code>${esc(US.version || "…")}</code>`)}
${kv("Engine", "<code>Cascade engine (Rust)</code>")}
${kv("Media", "<code>Cascade media framework (Rust)</code>")}
<div class="sec">Parts of Cascade</div>
${PARTS.map(([k, name, tip]) => row(name, tip, `<button class="switch ${partOn(k) ? "on" : ""}" data-us="part" data-k="${k}" role="switch" aria-checked="${partOn(k)}"><i></i></button>`)).join("")}
<div class="sec">Update</div>
${row("Updates", "Signed updates from Cascade's release channel.", `<span class="flex" style="gap:8px">${btn("Check now", "check")}${btn("Versions", "versions")}</span>`)}
<div class="sec">Hardware</div>
${kv("Processor", esc((US.mon && US.mon.cpu_name) || `${hw.cpu_threads || "?"} threads`))}
${kv("Memory", US.mon && US.mon.ram_bytes ? GiB(US.mon.ram_bytes) : hw.ram_bytes ? GiB(hw.ram_bytes) : "…")}
${kv("GPU", g ? `${esc(g.name)} · ${GiB(g.vram_bytes)}` : "None found")}
<div class="sec">Help</div>
${row("Commands", "Everything you can type after /.", btn("Show", "cmd", 'data-c="/help"'))}
${row("Take the tour", "A short walk through the main parts of Cascade.", btn("Start", "tour"))}
${row("Keyboard shortcuts", "", btn("Show", "tab", 'data-to="shortcuts"'))}
<div class="sec">License</div>
<p class="hint" style="margin-top:0">Cascade and its engine are open source.</p>`;
};

// ---------------------------------------------------------------- the dialog
function navHtml() {
  const q = US.q.trim().toLowerCase();
  const hit = id => { if (!q) return true; const m = META[id]; return (m.label + " " + m.sub + " " + (KEYS[id] || "")).toLowerCase().includes(q) || (US.text[id] || "").includes(q); };
  const item = ([id, , icon]) => hit(id) ? `<button class="nav-btn" data-tab="${id}">${ic(icon)}<span>${esc(META[id].label)}</span></button>` : "";
  const main = MAIN.map(item).join(""), extra = EXTRA.map(item).join("");
  return `<div class="us-grp">Settings</div>${main || `<div class="us-none">No settings match</div>`}${extra ? `<div class="us-grp">Cascade</div>${extra}` : ""}`;
}
// The text of every page, for search; pages that are still loading count by their title only.
function indexText() {
  [...MAIN, ...EXTRA].forEach(([id]) => {
    if (US.text[id] !== undefined || !VIEWS[id]) return;
    try { const d = document.createElement("div"); d.innerHTML = VIEWS[id](); US.text[id] = d.textContent.toLowerCase().replace(/\s+/g, " "); } catch { US.text[id] = ""; }
  });
}
window.openSettings = function (t) {
  if (t && META[t]) tab = t;
  if (!META[tab]) tab = "general";
  openModal(`<section class="settings us-set" role="dialog" aria-label="Settings"><nav class="settings-nav"><div class="us-search">${ic("search")}<input id="usQ" placeholder="Search settings…" value="${esc(US.q)}" autocomplete="off" spellcheck="false"></div><div id="usNav">${navHtml()}</div></nav><div class="settings-main"><button class="icon-btn us-close" data-close title="Close">${ic("x")}</button><div class="settings-body" id="setBody"></div></div></section>`);
  $("#usNav").onclick = e => { const b = e.target.closest("[data-tab]"); if (b && b.dataset.tab !== tab) { tab = b.dataset.tab; SD.memView = null; renderSettings(true); } };
  $("#usQ").oninput = e => {
    US.q = e.target.value;
    if (US.q.trim()) indexText();
    $("#usNav").innerHTML = navHtml();
    $$("#usNav .nav-btn").forEach(b => b.classList.toggle("active", b.dataset.tab === tab));
    const first = $("#usNav .nav-btn");
    if (US.q.trim() && first && !$(`#usNav [data-tab="${tab}"]`)) first.click();
  };
  const body = $("#setBody");
  body.addEventListener("click", onSetClick);
  body.addEventListener("input", onSetInput);
  body.addEventListener("dblclick", e => { const r = e.target.closest("[data-taskrow]"); if (r && !e.target.closest("button")) openFlow(+r.dataset.taskrow); });
  body.addEventListener("keydown", e => { if (e.key === "Enter" && e.target.dataset.enter) { e.preventDefault(); ACTS[e.target.dataset.enter](); } });
  renderSettings(true);
};
window.renderSettings = function (anim) {
  const body = $("#setBody"); if (!body) return;
  if (!META[tab]) tab = "general";
  $$("#usNav .nav-btn").forEach(b => b.classList.toggle("active", b.dataset.tab === tab));
  const m = META[tab], st = body.scrollTop;
  body.innerHTML = `<header class="us-head"><h2>${esc(m.label)}</h2><p>${esc(m.sub)}</p></header><div class="us-page">${VIEWS[tab]()}</div>`;
  US.text[tab] = body.textContent.toLowerCase().replace(/\s+/g, " ");
  body.scrollTop = anim ? 0 : st;
  if (anim) { body.classList.remove("swap"); void body.offsetWidth; body.classList.add("swap"); }
  if (tab === "models" && SD.sub.models === "browse" && !SD.hf.items && !SD.hf.loading) fetchHF();
};
const settingsBtn = $("#settingsOpen");
if (settingsBtn) settingsBtn.onclick = () => openSettings();

// ---------------------------------------------------------------- actions
document.addEventListener("click", async e => {
  const x = e.target.closest && e.target.closest("[data-us]");
  if (!x || !x.closest("#setBody")) return;
  e.stopPropagation();
  const k = x.dataset.us;
  try {
    if (k === "check") { US.checking = true; repaint(); try { const a = await call("update_check"); if (a) { B.pendingUpdate = a; US.update = true; } else US.update = false; } finally { US.checking = false; } repaint(); }
    else if (k === "install" && B.pendingUpdate) { toast("Installing the update"); await call("update_install", { version: B.pendingUpdate.version }); }
    else if (k === "versions") { closeModal(); B.showUpdates && B.showUpdates(); }
    else if (k === "hf-save" || k === "hf-clear") { const v = k === "hf-clear" ? null : ($("#usHf").value || "").trim(); if (k === "hf-save" && !v) { toast("Paste a token first"); return; } US.hf = (await call("set_hub_token", { token: v })) || ""; toast(US.hf ? "Signed in as " + US.hf : "Token cleared"); repaint(); }
    else if (k === "preserve") { setPreserve(!preserveOn()); repaint(); }
    else if (k === "live") { US.live = !US.live; mem.set("sysLive", US.live); repaint(); }
    else if (k === "eng-sw") { const key = x.dataset.k; saveEngine({ [key]: !engine()[key] }); repaint(); }
    else if (k === "eng") { const key = x.dataset.k, v = x.dataset.v; saveEngine({ [key]: key === "stream" ? (v === "auto" ? null : v === "true") : +v }); repaint(); }
    else if (k === "library") { closeModal(); B.openPage("library"); }
    else if (k === "page") { closeModal(); B.openPage(x.dataset.to); }
    else if (k === "tab") { tab = x.dataset.to; renderSettings(true); }
    else if (k === "cmd") { closeModal(); runCommand(x.dataset.c); }
    else if (k === "tour") { closeModal(); B.tour ? B.tour(0) : toast("The tour is in the profile menu"); }
    else if (k === "voice-sw") { const path = x.dataset.k.split("."); const o = path.length > 1 ? US.voice[path[0]] : US.voice; o[path.at(-1)] = !o[path.at(-1)]; voiceSave(); repaint(); }
    else if (k === "voice-builtin") builtinVoice(true);
    else if (k === "voice-preview") { const a = await call("voice_speak", { text: "This is how Cascade reads answers aloud." }); if (a && a[0]) new Audio(`data:${a[0].media_type};base64,${a[0].data}`).play().catch(() => {}); }
    else if (k === "part") { const parts = await call("set_components", { parts: { [x.dataset.k]: !partOn(x.dataset.k) } }); B.boot.components = parts; toast("Cascade restarts its window to apply this"); setTimeout(() => location.reload(), 700); }
    else if (k === "se-sw") { US.se[x.dataset.k] = !US.se[x.dataset.k]; seSave(); repaint(); }
    else if (k === "se-seg") { US.se[x.dataset.k] = x.dataset.v; seSave(); repaint(); }
    else if (k === "lib") { const h = new Set(mem.get("libHidden", []) || []); h.has(x.dataset.k) ? h.delete(x.dataset.k) : h.add(x.dataset.k); mem.set("libHidden", [...h]); repaint(); }
    else if (k === "logmode") { US.logMode = x.dataset.v; mem.set("logMode", US.logMode); repaint(); }
    else if (k === "log-refresh") logsLoad();
    else if (k === "log-copy") { navigator.clipboard && navigator.clipboard.writeText($("#usLog").textContent); toast("Copied"); }
    else if (k === "log-clear") { await call("debug_clear"); US.logs = []; paintLog(); toast("Log cleared"); }
    else if (k === "stats-clear") { if (confirm("Clear usage statistics?")) { await call("stats_clear"); toast("Usage statistics cleared"); } }
    else if (k === "mem-import") { SD.sub.memory = "import"; tab = "memory"; renderSettings(true); }
  } catch (err) { fail(err); }
}, true);
document.addEventListener("click", e => {
  const b = e.target.closest && e.target.closest("[data-api]");
  if (!b || !b.closest("#setBody") || b.tagName === "INPUT" || b.tagName === "SELECT" || !B.api) return;
  e.stopPropagation();
  B.api.act(b, $("#setBody"), repaint);
}, true);
document.addEventListener("change", e => {
  const t = e.target;
  if (!t.closest || !t.closest("#setBody")) return;
  if (t.dataset.usNum) { const v = Math.max(0, Math.round(+t.value || 0)); saveEngine({ [t.dataset.usNum]: v }); toast("Engine settings saved"); return; }
  if (t.dataset.usVoice) {
    const k = t.dataset.usVoice, v = US.voice;
    if (k === "listening" || k === "speech") { if (t.value !== "provider") v[k] = { kind: t.value }; }
    else if (k === "voice" || k === "language") v[k] = t.value.trim() || null;
    else if (k === "rate") v.rate = +t.value;
    else if (k === "sounds.volume") v.sounds.volume = +t.value;
    voiceSave(); repaint();
  }
}, true);
document.addEventListener("input", e => {
  if (e.target.id === "usLogQ") { US.logQ = e.target.value; paintLog(); }
}, true);
const baseToggle = window.toggleSw;
window.toggleSw = function (x) {
  baseToggle(x);
  const k = String(x.dataset.sw);
  if (k === "set.spell") applyChat();
  if (k === "set.ctxUsage") { applyChat(); meter(); }
};

// ---------------------------------------------------------------- what the Chat page changes in the chat itself
const input = $("#input"), msgs = $("#messages");
function applyChat() {
  if (input) input.spellcheck = S.set.spell !== false;
  document.body.classList.toggle("us-noread", S.set.readBtn === false);
  const m = $("#usCtx"); if (m) m.hidden = S.set.ctxUsage === false;
}
// Ctrl+Enter mode: a plain Enter adds a new line instead of sending.
if (input) input.addEventListener("keydown", e => {
  if (e.key === "Enter" && !e.shiftKey && S.set.sendKey === "Ctrl+Enter" && !(e.ctrlKey || e.metaKey) && $("#commandMenu").hidden) {
    e.stopImmediatePropagation();
  }
}, true);
if (input) input.addEventListener("paste", e => {
  const limit = +S.set.pasteLimit || 0, text = e.clipboardData && e.clipboardData.getData("text/plain");
  if (!limit || !text || text.length < limit) return;
  e.preventDefault();
  const n = (S.files || []).filter(f => /^Pasted text/.test(f.name)).length + 1;
  S.files.push({ name: `Pasted text ${n} (${text.length.toLocaleString()} chars).txt`, type: "file", text });
  renderComposer();
  toast("Long paste attached as a text file");
});
// Manual scrolling keeps the reader's place while an answer streams.
const baseRender = window.renderMessages;
// The page follows a streaming answer only while the reader sits at the bottom; once they scroll up it stays put, and
// the jump to the end happens once, after every layer has painted, so the view does not bounce between heights.
window.renderMessages = function () {
  const top = msgs ? msgs.scrollTop : 0;
  const atEnd = !msgs || msgs.scrollHeight - top - msgs.clientHeight < 80;
  const follow = atEnd && !(S.set.scroll === "Manual" && S.typing);
  baseRender.apply(this, arguments);
  if (msgs) msgs.scrollTop = follow ? msgs.scrollHeight : top;
  jump();
};
B.autoScroll = () => S.set.scroll !== "Manual";
let jumpBtn = null;
function jump() {
  if (!msgs) return;
  if (!jumpBtn) {
    jumpBtn = document.createElement("button");
    jumpBtn.className = "us-jump"; jumpBtn.title = "Scroll to the latest message"; jumpBtn.innerHTML = ic("arrowUp");
    jumpBtn.onclick = () => { msgs.scrollTo({ top: msgs.scrollHeight, behavior: "smooth" }); };
    msgs.parentElement.appendChild(jumpBtn);
  }
  jumpBtn.hidden = S.set.scrollBtn === false || msgs.scrollHeight - msgs.scrollTop - msgs.clientHeight < 160;
}
if (msgs) msgs.addEventListener("scroll", jump, { passive: true });
// A small context gauge next to the message box; it opens /context.
let meterAt = 0;
async function meter() {
  const box = $(".composer") || (input && input.closest("form,div"));
  if (!box || S.set.ctxUsage === false) { applyChat(); return; }
  let el = $("#usCtx");
  if (!el) { el = document.createElement("button"); el.id = "usCtx"; el.className = "us-ctx"; el.title = "Context window"; el.onclick = () => runCommand("/context"); box.appendChild(el); }
  const now = Date.now(); if (now - meterAt < 1500) return; meterAt = now;
  const c = conv();
  try {
    const u = await call("context_usage", { session_id: c && !String(c.id).startsWith("n") ? c.id : null, model: S.model, mode: S.mode === "code" ? "code" : S.sub === "Cowork" ? "cowork" : "chat" });
    const g = u.gauge, used = Math.max(0, g.window - g.reserved - u.free), pct = Math.min(100, used / Math.max(1, g.window) * 100);
    el.style.setProperty("--p", pct.toFixed(1));
    el.innerHTML = `<i></i><span>${pct < 1 && used ? "<1" : Math.round(pct)}%</span>`;
    el.title = `Context: ${used.toLocaleString()} of ${g.window.toLocaleString()} tokens`;
  } catch { el.hidden = true; return; }
  applyChat();
}
if (B.ready) B.ready.then(() => setTimeout(meter, 800));

// ---------------------------------------------------------------- the effort menu follows the model: only the levels
// that change something for it, the thinking switch only when its thinking can be turned off
const RZ = { model: null, info: null, asking: null };
const ALL_EFFORTS = ["Low", "Medium", "High", "Max"];
function reasoningFor(model) {
  if (RZ.model === model && (RZ.info || RZ.asking)) return RZ.asking || Promise.resolve(RZ.info);
  RZ.model = model; RZ.info = null;
  RZ.asking = call("model_reasoning", { model }).catch(() => ({ levels: ALL_EFFORTS, thinking: "toggle", note: "" })).then(info => { if (RZ.model === model) { RZ.info = info; RZ.asking = null; } return info; });
  return RZ.asking;
}
B.effortLevels = () => (RZ.model === S.model && RZ.info ? RZ.info.levels : ALL_EFFORTS);
function paintEffort() {
  const btn = $("#effortBtn"), think = $("#thinkBtn");
  if (!btn || !S.model) return;
  const info = RZ.model === S.model ? RZ.info : null;
  if (!info) { reasoningFor(S.model).then(() => paintEffort()); return; }
  const levels = Array.isArray(info.levels) ? info.levels : ALL_EFFORTS;
  if (levels.length && !levels.includes(S.effort)) { S.effort = levels.includes("Medium") ? "Medium" : levels[Math.floor(levels.length / 2)]; store.set("effort", S.effort); }
  btn.hidden = !levels.length;
  btn.innerHTML = `<svg class="i" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M4 18a8 8 0 1 1 16 0"/><path d="m12 18 4-5"/></svg>${esc(S.effort)}`;
  btn.setAttribute("aria-label", "Effort: " + S.effort);
  btn.title = info.note || "";
  if (think) {
    if (info.thinking === "always") S.think = true;
    if (info.thinking === "never") S.think = false;
    think.hidden = info.thinking !== "toggle";
    think.classList.toggle("is-active", !!S.think);
  }
}
const baseComposer = window.renderComposer;
window.renderComposer = function () { baseComposer.apply(this, arguments); paintEffort(); };
const preserveOn = () => !!(B.boot && B.boot.config && B.boot.config.preserve_thinking);
function setPreserve(on) { if (B.boot && B.boot.config) B.boot.config.preserve_thinking = on; B.saveConfig({ preserve_thinking: on }); }
document.addEventListener("click", e => {
  const btn = e.target.closest && e.target.closest("#effortBtn");
  if (!btn) return;
  e.stopImmediatePropagation(); e.preventDefault();
  const info = (RZ.model === S.model && RZ.info) || { levels: ALL_EFFORTS, note: "" };
  const hint = { Fast: "Quickest, least reasoning", Low: "Short thinking", Medium: "Balanced", High: "Thinks longer", Max: "Longest thinking" };
  popMenu(btn, [{ header: "Effort" }, ...info.levels.map(x => ({ label: x, hint: hint[x], selected: x === S.effort, onClick: () => { S.effort = x; store.set("effort", x); renderComposer(); } })), { sep: 1 },
    { label: "Preserve thinking", hint: "Keep earlier reasoning in the chat", selected: preserveOn(), onClick: () => { setPreserve(!preserveOn()); toast(preserveOn() ? "Earlier reasoning stays in the chat" : "Earlier reasoning is left out"); } }], { prefer: "top" });
}, true);
setInterval(() => { if (RZ.model !== S.model) paintEffort(); }, 700);
const baseRenderAll = window.renderAll;
if (typeof baseRenderAll === "function") window.renderAll = function () { baseRenderAll.apply(this, arguments); setTimeout(meter, 300); };
applyChat();

// ---------------------------------------------------------------- look
document.head.insertAdjacentHTML("beforeend", `<style id="usStyle">
.settings.us-set{width:min(1080px,100%);height:min(860px,100%);border-radius:24px;border:1px solid var(--line);background:var(--panel);box-shadow:0 30px 90px rgba(0,0,0,.28);backdrop-filter:none;-webkit-backdrop-filter:none}
.us-set .settings-nav{width:260px;flex:0 0 260px;padding:16px 12px;background:var(--glass-2,var(--muted));border-right:0;display:flex;flex-direction:column;gap:1px}
.us-search{display:flex;align-items:center;gap:8px;height:38px;padding:0 12px;border-radius:999px;background:var(--panel);border:1px solid var(--line-2);margin-bottom:14px;color:var(--text-3)}
.us-search svg{width:15px;height:15px;flex:none}.us-search input{flex:1;min-width:0;border:0;background:none;outline:0;font:inherit;font-size:13px;color:var(--text)}
.us-grp{font-size:12px;color:var(--text-3);padding:4px 12px 8px;margin-top:4px}.us-grp~.us-grp,#usNav .nav-btn+.us-grp{margin-top:16px}
.us-none{font-size:12.5px;color:var(--text-3);padding:6px 12px}
.us-set .nav-btn{height:34px;border-radius:10px;font-size:13.5px;font-weight:500;color:var(--text);gap:11px;padding:0 12px}
.us-set .nav-btn svg{width:16px;height:16px;opacity:.85}
.us-set .nav-btn:hover{background:var(--hover)}.us-set .nav-btn.active{background:var(--active,var(--hover));color:var(--text);box-shadow:none;font-weight:600}
.us-set .settings-main{position:relative}
.us-close{position:absolute;top:16px;right:18px;z-index:2}
.us-set .settings-body{padding:28px 40px 40px}
.us-head{margin:0 0 22px;padding-right:30px}.us-head h2{margin:0;font-family:var(--font-heading,inherit);font-size:21px;font-weight:600;letter-spacing:-.01em;color:var(--heading,var(--text))}.us-head p{margin:4px 0 0;font-size:12.5px;color:var(--text-3)}
.us-page .sec{font-size:15px;font-weight:500;text-transform:none;letter-spacing:0;color:var(--text-3);margin:34px 0 6px}.us-page .sec.first,.us-page>.sec:first-child{margin-top:0}
.us-page .row{min-height:52px;padding:10px 0;border:0;border-radius:0;background:none!important;margin:0;gap:24px}
.us-page .row:hover{background:none}
.us-page .row.hero-row,.us-page .row.hero-row.on{background:none;border:0}
.row-t{display:flex;flex-direction:column;gap:2px;min-width:0;flex:1}.row-t b{font-size:13.5px;font-weight:600;color:var(--text)}.row-t small{font-size:12px;color:var(--text-3);line-height:1.45}
.us-page .row>:last-child:not(.row-t){flex:none}
.us-page .hint{font-size:12px;color:var(--text-3)}
.us-page .input,.us-page .textarea,.us-select,.us-page .cselect{border-radius:999px;background:var(--glass-2,var(--muted));border-color:transparent}
.us-page .textarea{border-radius:14px}
.us-select{height:32px;padding:0 12px;border:1px solid transparent;font:inherit;font-size:13px;color:var(--text)}
.us-page .seg{border-radius:999px;background:var(--glass-2,var(--muted));border:0;padding:3px}.us-page .seg button{border-radius:999px;font-size:12.5px}
.us-page .btn.sm{border-radius:999px;height:32px;padding:0 14px;font-size:13px}
.us-val{font-size:12.5px;color:var(--text-2)}.us-val code{font-family:var(--mono);font-size:12px}
.us-ok{font-size:12px;font-weight:600;color:#17946f;background:rgba(23,148,111,.12);padding:3px 10px;border-radius:999px}
.us-range{width:180px;accent-color:var(--accent)}
.us-tools{position:absolute;top:22px;right:66px}.us-live{display:flex;align-items:center;gap:8px;font-size:12.5px;font-weight:600;padding:5px 6px 5px 14px;border-radius:999px;border:1px solid var(--line)}
.us-gauges{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.us-gauge{border-radius:16px;background:var(--glass-2,var(--muted));padding:14px 16px 16px}
.us-gh{display:flex;justify-content:space-between;font-size:11.5px;font-weight:700;letter-spacing:.04em;color:var(--text-2)}.us-gh b{color:var(--accent);font-family:var(--mono)}
.us-gb{font-family:var(--mono);font-size:13px;font-weight:600;margin-top:10px}.us-gauge small{display:block;font-size:12px;color:var(--text-3);margin-top:2px}
.us-bar{height:5px;border-radius:3px;background:var(--line);margin-top:12px;overflow:hidden}.us-bar i{display:block;height:100%;background:var(--accent);border-radius:3px;transition:width .5s ease}
.us-log{margin:0;height:380px;overflow:auto;padding:14px 16px;border-radius:16px;background:var(--glass-2,var(--muted));font:11.5px/1.55 var(--mono);white-space:pre-wrap;word-break:break-all;color:var(--text-2)}
.us-api .st-card{border-radius:18px}
.us-stats{margin-top:30px}
.us-page .mo-levels{margin-top:4px}
.us-jump{position:absolute;left:50%;bottom:140px;transform:translateX(-50%) rotate(180deg);width:34px;height:34px;border-radius:50%;border:1px solid var(--line);background:var(--panel);box-shadow:var(--shadow);display:grid;place-items:center;cursor:pointer;z-index:5;color:var(--text-2)}
.us-jump[hidden]{display:none}.us-jump svg{width:16px;height:16px}
.us-ctx{position:absolute;right:58px;bottom:19px;display:flex;align-items:center;gap:5px;height:24px;padding:0 8px 0 4px;border-radius:999px;border:0;background:none;color:var(--text-3);font-size:11px;font-family:var(--mono);cursor:pointer}
.us-ctx:hover{background:var(--hover)}.us-ctx[hidden]{display:none}
.us-ctx i{width:14px;height:14px;border-radius:50%;background:conic-gradient(var(--accent) calc(var(--p,0)*1%),var(--line) 0)}
body.us-noread [data-readmsg]{display:none!important}
@media(max-width:800px){.us-set .settings-nav{width:100%;flex-basis:auto}.us-gauges{grid-template-columns:1fr}.us-set .settings-body{padding:22px 18px 30px}.us-tools{position:static;margin-bottom:12px}}
</style>`);
})();
