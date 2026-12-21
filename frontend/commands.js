(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const PROMPTS = new Map();
const GB = 1073741824;
const mode = () => S.mode === "code" ? "code" : S.sub === "Cowork" ? "cowork" : "chat";
const saved = () => { const c = conv(); return c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c : null; };
const needConv = () => { const c = saved(); if (!c) toast("Start a conversation first"); return c; };
const num = n => Number(n || 0).toLocaleString();
const value = v => `<span class="hint" style="margin:0;text-align:right">${esc(String(v))}</span>`;
const settingsAt = (tab, sub) => { if (sub) SD.sub[tab] = sub; openSettings(tab); };

function panel(title, body) {
  openModal(`<section class="settings" role="dialog" aria-label="${esc(title)}" style="width:640px"><div class="settings-main"><div class="settings-head"><h2>${esc(title)}</h2><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body">${body}</div></div></section>`);
}

function meter(percent) {
  const p = Math.max(0, Math.min(100, percent));
  return `<div style="height:8px;border-radius:6px;background:var(--line-2);overflow:hidden;margin:4px 0 12px"><div style="height:100%;width:${p}%;background:var(--accent)"></div></div>`;
}

// grayscale shades of the text color, so the bar follows the black-and-white themes
const CONTEXT_COLORS = { base: "color-mix(in srgb, var(--text) 95%, transparent)", mode: "color-mix(in srgb, var(--text) 80%, transparent)", style: "color-mix(in srgb, var(--text) 65%, transparent)", notes: "color-mix(in srgb, var(--text) 50%, transparent)", tools: "color-mix(in srgb, var(--text) 88%, transparent)", guides: "color-mix(in srgb, var(--text) 72%, transparent)", safety: "color-mix(in srgb, var(--text) 58%, transparent)", memory: "color-mix(in srgb, var(--text) 42%, transparent)", summary: "color-mix(in srgb, var(--text) 85%, transparent)", user: "color-mix(in srgb, var(--text) 68%, transparent)", assistant: "color-mix(in srgb, var(--text) 52%, transparent)", other: "color-mix(in srgb, var(--text) 38%, transparent)", files: "color-mix(in srgb, var(--text) 78%, transparent)" };

// The /context panel: one stacked bar of the window, a legend with every part, and the biggest messages.
function contextBreakdown(u) {
  const g = u.gauge, usable = Math.max(1, g.window - g.reserved), pct = n => (n / g.window * 100);
  const parts = (u.parts || []).filter(p => p.tokens > 0);
  const bar = parts.map(p => `<i title="${esc(p.label)}: ${num(p.tokens)} tokens" style="width:${pct(p.tokens).toFixed(3)}%;background:${CONTEXT_COLORS[p.key] || "var(--accent)"}"></i>`).join("")
    + `<i title="Free: ${num(u.free)} tokens" style="flex:1;background:transparent"></i><i title="Reserved for the reply: ${num(g.reserved)} tokens" style="width:${pct(g.reserved).toFixed(3)}%;background:repeating-linear-gradient(45deg,var(--line) 0 3px,transparent 3px 6px)"></i>`;
  const mark = `<b style="position:absolute;left:${pct(g.compact_at).toFixed(2)}%;top:-3px;bottom:-3px;width:2px;border-radius:1px;background:var(--text-2)" title="Auto-compaction starts here"></b>`;
  const legend = parts.map(p => `<div class="ctx-row" title="${esc(p.hint)}"><span class="ctx-dot" style="background:${CONTEXT_COLORS[p.key] || "var(--accent)"}"></span><span class="ctx-name">${esc(p.label)}<small>${esc(p.hint)}</small></span><span class="ctx-num">${num(p.tokens)}</span><span class="ctx-pct">${(p.tokens / usable * 100).toFixed(1)}%</span></div>`).join("");
  const big = (u.largest || []).filter(m => m.tokens > 0).map(m => `<div class="ctx-row"><span class="ctx-dot" style="background:${CONTEXT_COLORS[m.role === "assistant" ? "assistant" : m.role === "user" || m.role === "you" ? "user" : "other"]}"></span><span class="ctx-name">${esc(m.preview || "(attachments only)")}<small>${m.role === "assistant" ? "Reply" : m.role === "cascade" ? "Cascade note" : "Your message"} · message ${m.index + 1}</small></span><span class="ctx-num">${num(m.tokens)}</span><span class="ctx-pct"></span></div>`).join("");
  return `<style>.ctx-bar{position:relative;display:flex;height:14px;border-radius:7px;overflow:visible;background:var(--line-2);margin:6px 0 4px}.ctx-bar i{display:block;height:100%}.ctx-bar i:first-child{border-radius:7px 0 0 7px}.ctx-bar i:last-of-type{border-radius:0 7px 7px 0}
.ctx-row{display:grid;grid-template-columns:12px 1fr auto 52px;gap:10px;align-items:center;padding:7px 2px;border-bottom:1px solid var(--line-2)}.ctx-dot{width:10px;height:10px;border-radius:3px}.ctx-name{min-width:0;display:flex;flex-direction:column;font-size:12.5px}.ctx-name small{color:var(--text-3);font-size:11px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.ctx-num{font-variant-numeric:tabular-nums;font-size:12.5px}.ctx-pct{text-align:right;color:var(--text-3);font-size:11.5px;font-variant-numeric:tabular-nums}
.ctx-head{display:flex;justify-content:space-between;align-items:baseline;gap:12px}.ctx-head strong{font-size:22px;font-weight:600}.ctx-sub{margin:16px 0 4px;font-size:11px;text-transform:uppercase;letter-spacing:.06em;color:var(--text-3)}</style>
<div class="ctx-head"><span><strong>${num(g.used)}</strong> <span class="hint" style="display:inline">of ${num(usable)} tokens (${g.percent.toFixed(0)}%)</span></span><span class="hint" style="margin:0">${num(u.free)} free · ${num(g.reserved)} kept for the reply</span></div>
<div class="ctx-bar">${bar}${mark}</div>
<div class="hint" style="margin:0 0 6px">The bar is the model's whole window of ${num(g.window)} tokens. The line marks where auto-compaction starts (${num(g.compact_at)}).${u.images ? ` ${u.images} attached image${u.images > 1 ? "s" : ""} also count, depending on the model.` : ""}</div>
<div class="ctx-sub">Breakdown</div>${legend || `<div class="empty-list">Nothing in the context yet</div>`}
${big ? `<div class="ctx-sub">Largest messages</div>${big}` : ""}
<div class="hint" style="margin-top:12px">/compact condenses the conversation now; /compact &lt;topic&gt; keeps more detail about one topic.${u.project_notes ? "" : " /init writes CASCADE.md project notes."}</div>`;
}

const EFFORTS = ["Low", "Medium", "High", "Max"];
const PERMS = { manual: "Manual", ask: "Manual", "accept-edits": "AutoAcceptEdits", "auto-accept-edits": "AutoAcceptEdits", plan: "Plan", bypass: "Bypass" };

const UI = {
  "/new": ["Start a new conversation", () => newChat()],
  "/clear": ["Start fresh; the current conversation stays in history", () => { newChat(); toast("New conversation"); }],
  "/model": ["Switch model: /model <name>, or pick from the list", args => {
    if (!args) { $("#modelBtn").click(); return; }
    const q = args.toLowerCase(), hit = MODELS.find(m => m.id.toLowerCase() === q) || MODELS.find(m => (m.label + " " + m.id).toLowerCase().includes(q));
    if (!hit || !hit.id) { toast("No model matches " + args); return; }
    S.model = hit.id; store.set("model", S.model); renderComposer(); toast("Model: " + hit.label);
  }],
  "/models": ["Manage local models", () => settingsAt("models", "local")],
  "/login": ["Connect an API provider", () => settingsAt("models", "api")],
  "/effort": ["Set effort: /effort low|medium|high|max", args => {
    const levels = B.effortLevels && B.effortLevels().length ? B.effortLevels() : EFFORTS;
    const pick = levels.find(e => e.toLowerCase() === args.toLowerCase());
    S.effort = pick || levels[(levels.indexOf(S.effort) + 1) % levels.length];
    store.set("effort", S.effort); toast("Effort: " + S.effort);
  }],
  "/compact": ["Condense the conversation now: /compact [what to keep]", async args => {
    const c = needConv(); if (!c) return;
    toast("Compacting…");
    try {
      const done = await call("compact_session", { session_id: c.id, model: S.model, mode: mode(), focus: args || null });
      if (!done) { toast("Nothing to compact yet"); return; }
      B.adoptSession(await call("load_session", { id: c.id })); renderAll(); toast("Conversation compacted");
    } catch (e) { fail(e); }
  }],
  "/context": ["Show where the context window goes, part by part", async () => {
    const c = saved();
    try {
      const u = await call("context_usage", { session_id: c ? c.id : null, model: S.model, mode: mode() });
      panel("Context", contextBreakdown(u));
    } catch (e) { fail(e); }
  }],
  "/usage": ["Tokens and turns per model, last 30 days", async () => {
    try {
      const s = await call("stats_summary", { days: 30 });
      const rows = Object.entries(s.models || {}).sort((a, b) => b[1].turns - a[1].turns).map(([name, t]) => row(esc(name), t.local ? "Runs on this computer." : "Runs on a provider.", value(`${num(t.turns)} turns · ${num(t.input_tokens)} in · ${num(t.output_tokens)} out${t.failed ? ` · ${t.failed} failed` : ""}`))).join("");
      panel("Usage", `${row("Turns", "All models, last 30 days.", value(num(s.turns)))}${rows || `<div class="empty-list">No usage recorded yet</div>`}`);
    } catch (e) { fail(e); }
  }],
  "/status": ["Model, mode, permissions, network and workspace", async () => {
    const boot = B.boot || {}, cfg = boot.config || {}, net = boot.network || {}, r = net.resolver || {};
    let health = null;
    try { health = (await call("health_status")).status; } catch {}
    const m = model(S.model);
    panel("Status", `${row("Model", "Used for the next message.", value(m.label || "None"))}
${row("Mode", "Chat, Cowork or Code.", value(mode()))}
${row("Permissions", "What the assistant may do before asking.", value(cfg.permissions || "Manual"))}
${row("Network", "Deny blocks everything; allowlist only listed sites.", value(`${net.mode || "Deny"}${net.domains && net.domains.length ? " · " + net.domains.length + " domains" : ""}`))}
${row("DNS", "Resolver used for public names.", value(r.transport === "system" || !r.transport ? "System" : `${r.provider} over ${r.transport === "https" ? "HTTPS" : "UDP"}`))}
${row("Workspace", "Folder the assistant works in.", value(boot.workspace || ""))}
${row("Hardware", "Detected memory.", value(`${SD.hw.ram} GB RAM · ${SD.hw.vram} GB VRAM`))}
${health ? row("Lockdown", "Stops tools and network until turned off.", value(health.lockdown ? "On" : "Off")) : ""}`);
  }],
  "/doctor": ["Check memory pressure, engine recoveries and lockdown", async () => {
    try {
      const h = await call("health_status"), s = h.status, m = s.memory;
      panel("Doctor", `${row("Memory", "Free system memory and pressure.", value(`${(m.available_bytes / GB).toFixed(1)} of ${(m.total_bytes / GB).toFixed(1)} GB free · ${m.pressure}`))}
${row("Cascade process", "Memory Cascade uses right now.", value((m.process_bytes / GB).toFixed(2) + " GB"))}
${row("Engine recoveries", "Times the local engine restarted after a fault.", value(s.engine_recoveries))}
${row("Lockdown", "Stops tools and network until turned off.", value(s.lockdown ? "On" : "Off"))}
${row("Last exit", "Whether Cascade closed cleanly last time.", value(h.unclean ? "Unclean" : "Clean"))}
${row("Network", "Current policy.", value((B.boot && B.boot.network && B.boot.network.mode) || "Deny"))}`);
    } catch (e) { fail(e); }
  }],
  "/permissions": ["Set permissions: /permissions manual|accept-edits|plan|bypass", args => {
    const next = PERMS[args.toLowerCase()];
    if (!args) { settingsAt("config"); return; }
    if (!next) { toast("Use manual, accept-edits, plan or bypass"); return; }
    if (next === "Bypass" && !confirm("Run every tool without asking? Network and sandbox policy still apply.")) return;
    if (SD.extra) SD.extra.perm = next;
    B.saveConfig({ permissions: next }, true); toast("Permissions: " + next);
  }],
  "/network": ["Network policy: /network deny|allow|allowlist, or open settings", async args => {
    const want = args.toLowerCase();
    if (!want) { settingsAt("network"); return; }
    if (!["deny", "allow", "allowlist"].includes(want)) { toast("Use deny, allow or allowlist"); return; }
    try {
      const domains = (B.boot && B.boot.network && B.boot.network.domains) || [];
      await call("set_network", { mode: want, domains });
      const boot = await call("bootstrap"); B.boot.network = boot.network;
      toast("Network: " + want);
    } catch (e) { fail(e); }
  }],
  "/privacy": ["Network, DNS and blocklist settings", () => settingsAt("network")],
  "/mcp": ["Connectors and MCP servers", async () => {
    try {
      const v = await call("connectors_list");
      const rows = v.status.map(s => row(esc(s.manifest.name), s.manifest.description || "", value(s.enabled ? "On" : "Off"))).join("") + v.servers.map(s => row(esc(s.name) + " · MCP", s.description || "", value(`${s.tools.length} tools`))).join("");
      panel("Connectors", rows || `<div class="empty-list">No connectors yet</div>`);
    } catch (e) { fail(e); }
  }],
  "/agents": ["Turn subagents on or off", async () => {
    try {
      const list = await call("features_list"), f = list.find(x => x.feature.id === "tool.subagents");
      const on = !(f && f.on);
      await call("feature_set", { id: "tool.subagents", on });
      toast(on ? "Subagents on: the assistant may hand parts of a task to other models" : "Subagents off");
    } catch (e) { fail(e); }
  }],
  "/export": ["Copy this conversation as Markdown", async () => {
    const c = needConv(); if (!c) return;
    try { copyText(await call("session_markdown", { id: c.id })); } catch (e) { fail(e); }
  }],
  "/copy": ["Copy the last answer", () => {
    const c = conv(), last = c && c.msgs.slice().reverse().find(m => m.r === "assistant");
    if (!last) { toast("No answer to copy"); return; }
    copyText(last.t);
  }],
  "/rename": ["Rename this conversation: /rename <title>", async args => {
    const c = needConv(); if (!c) return;
    if (!args) { toast("Add a title: /rename <title>"); return; }
    try { B.fromSummary(await call("rename_session", { id: c.id, title: args }), c); renderAll(); } catch (e) { fail(e); }
  }],
  "/fork": ["Continue in a copy of this conversation", async () => {
    const c = needConv(); if (!c) return;
    try { const n = B.adoptSession(await call("fork_session", { id: c.id, mode: null })); S.active = n.id; renderAll(); toast("Forked"); } catch (e) { fail(e); }
  }],
  "/rewind": ["Undo the last exchange and put your message back in the box", async () => {
    const c = needConv(); if (!c) return;
    try {
      const s = await call("load_session", { id: c.id });
      const at = s.messages.map(m => m.role).lastIndexOf("user");
      if (at < 0) { toast("Nothing to rewind"); return; }
      const r = await call("session_rewind", { id: c.id, index: at, restore_files: false });
      B.adoptSession(r.session); input.value = r.prompt; renderAll(); autoGrow(); updateSend(); input.focus();
    } catch (e) { fail(e); }
  }],
  "/diff": ["Show uncommitted changes", async () => {
    try {
      const d = await call("git_diff", { staged: false, path: null });
      panel("Changes", d.text ? `<p class="hint">${d.files.length} files · +${d.added} −${d.removed}</p><pre class="yaml" style="max-height:60vh;overflow:auto;white-space:pre">${esc(d.text)}</pre>` : `<div class="empty-list">No uncommitted changes</div>`);
    } catch (e) { fail(e); }
  }],
  "/git": ["Branch and changed files", async () => {
    try {
      const s = await call("git_status");
      const files = s.files.map(f => row(esc(f.path), "", value(f.conflicted ? "conflict" : f.untracked ? "new" : `${f.staged}${f.changed}`.trim()))).join("");
      panel("Git", `${row("Branch", "Current branch and upstream.", value(`${s.branch || "detached"}${s.upstream ? " → " + s.upstream : ""}${s.ahead ? " · ↑" + s.ahead : ""}${s.behind ? " · ↓" + s.behind : ""}`))}${files || `<div class="empty-list">Working tree clean</div>`}`);
    } catch (e) { fail(e); }
  }],
  "/continue": ["Continue a run that paused or stopped on an error", () => { input.value = "continue"; baseSend(); }],
  "/se": ["Open Cascade Search, the private search engine inside the app", () => call("search_open").catch(fail)],
  "/instructions": ["Edit mode instructions", () => settingsAt("instructions")],
  "/theme": ["Appearance and general settings", () => settingsAt("general")],
  "/plugins": ["Skills and plugins", () => settingsAt("skills")],
  "/tasks": ["Scheduled tasks and routines", () => settingsAt("automation")],
  "/lockdown": ["Emergency stop for tools and network: /lockdown on|off", async args => {
    const on = args.toLowerCase() !== "off";
    if (!on && !confirm("Turn lockdown off and allow tools and network again?")) return;
    try { const state = await call("security_lockdown", { on }); toast(state ? "Lockdown on: tools and network are stopped" : "Lockdown off"); } catch (e) { fail(e); }
  }],
  "/style": ["Response style: /style normal|concise|explanatory|learning|formal|<your style>", args => {
    const want = args.trim().toLowerCase();
    if (!want) { pickStyle($("#styleBtn")); return; }
    const found = styles().find(x => x.id.toLowerCase() === want || x.label.toLowerCase() === want);
    if (!found) { toast("Unknown style; /style lists them"); return; }
    setStyle(found.id);
  }],
  "/index": ["Local web index: /index <url> crawls a site into it, /index alone shows what it holds", async args => {
    const urls = args.split(/\s+/).filter(u => /^https?:\/\/|^[\w-]+\.[\w.-]+/.test(u));
    try {
      if (urls.length) {
        toast("Crawling " + urls[0] + "…");
        const r = await call("index_crawl", { urls, pages: 40, depth: 2 });
        toast(`Indexed ${r.indexed} pages${r.blocked_by_robots ? `, ${r.blocked_by_robots} kept out by robots.txt` : ""}${r.failed.length ? `, ${r.failed.length} failed` : ""}`);
        return;
      }
      const s = await call("index_stats");
      panel("Web index", `<div class="hint" style="margin:0 0 10px">Pages the assistant read, kept on this computer (encrypted, compressed, near-duplicates once) and searched first by later questions. Turn it off under Features, Local web index.</div>
${row("Pages", "Distinct pages, newest version of each.", value(num(s.pages)))}
${row("Passages", "Paragraph-sized pieces search ranks.", value(num(s.passages)))}
${row("Sites", "Different hosts.", value(num(s.hosts)))}
${row("On disk", "Compressed and encrypted segments.", value((s.bytes_on_disk / 1048576).toFixed(1) + " MB"))}
<div class="flex" style="gap:8px;margin-top:12px"><input class="input" id="idxHost" placeholder="example.com" style="flex:1"><button class="btn" id="idxForget">Forget site</button><button class="btn danger" id="idxClear">Clear all</button></div>`);
      const forget = async host => { try { const n = await call("index_forget", { host }); toast(`Removed ${n} pages`); closeModal(); } catch (e) { fail(e); } };
      $("#idxForget").onclick = () => { const h = $("#idxHost").value.trim(); if (h) forget(h); };
      $("#idxClear").onclick = () => { if (confirm("Remove every page from the local web index?")) forget(""); };
    } catch (e) { fail(e); }
  }],
  "/distill": ["Distill a teacher model (API key or local) into a small local model", () => distillPanel()],
  "/remote": ["Remote servers over SSH: add, run commands, use them in Code and routines", () => remotePanel()],
  "/router": ["Auto model: choose the router and the models it picks from", () => routerPanel()],
  "/shortcuts": ["Keyboard shortcuts", () => B.shortcuts && B.shortcuts()],
  "/projects": ["Projects: chats with shared instructions, files and memory", () => { const b = $("#projectsOpen"); if (b) b.click(); }],
  "/memory": ["Project memory outside the code: plans, decisions, to-dos and the project graph; kept after /clear and /compact", args => memoryPanel(args)],
  "/plan": ["Plan mode: the assistant reads and plans but changes nothing until you switch back", () => cyclePermission("Plan")]
};
const ALIASES = { "/cost": "/usage", "/stats": "/usage", "/branch": "/fork", "/connectors": "/mcp", "/providers": "/login", "/routines": "/tasks", "/undo": "/rewind" };
Object.entries(ALIASES).forEach(([a, b]) => { UI[a] = [UI[b][0], UI[b][1]]; });

const known = new Set(COMMANDS.map(c => c[0]));
const helpAt = COMMANDS.findIndex(c => c[0] === "/help");
const added = Object.entries(UI).filter(([name]) => !known.has(name) && !ALIASES[name]).map(([name, [desc]]) => [name, desc]);
COMMANDS.splice(helpAt < 0 ? COMMANDS.length : helpAt, 0, ...added);
COMMANDS.forEach(c => { if (UI[c[0]]) c[1] = UI[c[0]][0]; });

async function loadPrompts() {
  try {
    const list = await call("commands_list");
    for (const [name] of PROMPTS) { const i = COMMANDS.findIndex(c => c[0] === name); if (i >= 0) COMMANDS.splice(i, 1); }
    PROMPTS.clear();
    for (const c of list) {
      const name = "/" + c.name;
      if (UI[name] || COMMANDS.some(x => x[0] === name)) continue;
      PROMPTS.set(name, c);
      COMMANDS.push([name, (c.description || c.name) + (c.argument ? ` · ${c.argument}` : "") + ` · ${c.source}`]);
    }
  } catch (e) { fail(e); }
}
B.reloadCommands = loadPrompts;

window.renderCmd = function () {
  const l = /^\/[a-z0-9_-]*$/i.test(input.value) ? cmdList() : [], m = $("#commandMenu");
  m.hidden = !l.length;
  if (!l.length) return;
  S.cmdIdx = Math.min(S.cmdIdx, l.length - 1);
  m.innerHTML = l.map((c, i) => `<div class="cmd ${i === S.cmdIdx ? "sel" : ""}" data-cmd="${c[0]}"><b>${c[0]}</b><span>${esc(c[1])}</span></div>`).join("");
  const sel = m.querySelector(".cmd.sel");
  if (sel && sel.scrollIntoView) sel.scrollIntoView({ block: "nearest" });
};

const baseRun = window.runCommand;
window.runCommand = function (c) {
  if (PROMPTS.has(c)) {
    const typed = input.value.trim();
    if (typed === c) { sendPrompt(c); return; }
    input.value = c + " "; $("#commandMenu").hidden = true; autoGrow(); updateSend(); input.focus();
    return;
  }
  if (UI[c] && NEEDS_ARGS.has(c)) { input.value = c + " "; $("#commandMenu").hidden = true; autoGrow(); updateSend(); input.focus(); return; }
  if (UI[c]) { input.value = ""; $("#commandMenu").hidden = true; autoGrow(); if (busy(c)) return; UI[c][1](""); renderComposer(); input.focus(); return; }
  baseRun(c);
};

const NEEDS_ARGS = new Set(["/rename"]);
const IDLE_ONLY = new Set(["/compact", "/rewind", "/undo", "/fork", "/branch", "/clear", "/new"]);
function busy(name) {
  if (!S.typing || !IDLE_ONLY.has(name)) return false;
  toast("Wait for the current answer to finish");
  return true;
}
const baseSend = window.send;
function sendPrompt() {
  const held = COMMANDS.filter(c => PROMPTS.has(c[0]));
  held.forEach(c => COMMANDS.splice(COMMANDS.indexOf(c), 1));
  try { baseSend(); } finally { COMMANDS.push(...held); }
}
window.send = function () {
  const text = input.value.trim(), m = text.match(/^(\/[a-z][a-z0-9_-]*)(?:\s+([\s\S]*))?$/i);
  if (m) {
    const name = m[1].toLowerCase(), args = (m[2] || "").trim();
    if (UI[name]) { input.value = ""; $("#commandMenu").hidden = true; autoGrow(); updateSend(); if (busy(name)) return; UI[name][1](args); renderComposer(); return; }
    if (PROMPTS.has(name) && !S.typing) { sendPrompt(); return; }
  }
  if (text && !S.typing) B.lastPrompt = text;
  baseSend();
};

window.__TAURI__.event.listen("cascade://turn", ev => {
  const p = ev.payload || {};
  if (p.kind !== "error" || !B.lastPrompt || input.value.trim()) return;
  input.value = B.lastPrompt;
  autoGrow();
  updateSend();
}).then(u => B.listeners.push(u));

B.ready && B.ready.then(loadPrompts);
window.__TAURI__.event.listen("toolkit://browser", ev => {
  const n = ev.payload || {};
  if (n.window !== "pilot") return;
  if (n.kind === "verification") toast(n.check === "cloudflare" ? "Complete the Cloudflare check in the Cascade Browser window; the assistant waits for you" : "Complete the CAPTCHA in the Cascade Browser window; the assistant waits for you");
  else if (n.kind === "blocked") toast("Blocked in the assistant's browser: " + n.reason);
}).then(u => B.listeners.push(u));
// --- response styles ---------------------------------------------------------
const BUILTIN_STYLES = [
  { id: "normal", label: "Normal", hint: "Default answers" },
  { id: "concise", label: "Concise", hint: "Shorter answers" },
  { id: "explanatory", label: "Explanatory", hint: "Teaches the why" },
  { id: "learning", label: "Learning", hint: "Guides you to the answer" },
  { id: "formal", label: "Formal", hint: "Clear and professional" },
  { id: "focus", label: "Focus", hint: "Action first, short steps, one next step" },
  { id: "lean", label: "Lean code", hint: "Writes the least code that works" }
];
const cfg = () => (B.boot && B.boot.config) || {};
const styles = () => BUILTIN_STYLES.concat(Object.keys(cfg().styles || {}).map(name => ({ id: name, label: name, hint: "Yours", custom: true })));
const currentStyle = () => styles().find(x => x.id === (cfg().style || "normal")) || BUILTIN_STYLES[0];
function setStyle(id) {
  if (B.boot) B.boot.config.style = id;
  B.saveConfig({ style: id }, true);
  paintStyle();
  toast("Style: " + currentStyle().label);
}
function paintStyle() {
  const b = $("#styleBtn");
  if (!b) return;
  const st = currentStyle();
  b.innerHTML = st.id === "normal" ? ic("pencil") : `${ic("pencil")}<span>${esc(st.label)}</span>`;
  b.classList.toggle("sq", st.id === "normal");
  b.title = "Response style: " + st.label;
  b.setAttribute("aria-pressed", st.id !== "normal");
}
function pickStyle(anchor) {
  const items = [{ header: "Response style" }, ...styles().map(x => ({ label: x.label, hint: x.hint, selected: x.id === currentStyle().id, onClick: () => setStyle(x.id) })), { sep: 1 }, { label: "Create a style…", icon: "plus", onClick: createStyle }];
  if (anchor) popMenu(anchor, items, { prefer: "top" });
}
function createStyle() {
  panel("New style", `<div class="hint" style="margin:0 0 10px">Describe how answers should read: tone, length, structure, words to use or avoid. Paste a sample of writing you like and say "write like this".</div>
<input class="input" id="styleName" placeholder="Name, for example Bullet points" maxlength="64" style="width:100%;margin-bottom:8px">
<textarea class="textarea" id="styleText" rows="7" placeholder="Answer in short bullet points, plain words, no intro or sign-off." style="width:100%"></textarea>
<div class="flex" style="justify-content:flex-end;gap:8px;margin-top:10px"><button class="btn" data-close>Cancel</button><button class="btn primary" id="styleSave">Save style</button></div>`);
  $("#styleSave").onclick = () => {
    const name = $("#styleName").value.trim(), text = $("#styleText").value.trim();
    if (!name || !text) { toast("Give the style a name and instructions"); return; }
    const next = Object.assign({}, cfg().styles || {}, { [name]: text });
    if (B.boot) B.boot.config.styles = next;
    B.saveConfig({ styles: next, style: name }, true);
    if (B.boot) B.boot.config.style = name;
    closeModal(); paintStyle(); toast("Style saved: " + name);
  };
}
(function addStyleButton() {
  const controls = $(".composer .controls");
  if (!controls || $("#styleBtn")) return;
  controls.insertAdjacentHTML("beforeend", `<button class="pill sq" id="styleBtn" title="Response style" aria-pressed="false"></button>`);
  $("#styleBtn").addEventListener("click", e => { e.stopPropagation(); pickStyle(e.currentTarget); });
  paintStyle();
})();

// --- permission modes: Shift+Tab cycles them --------------------------------
const PERM_CYCLE = ["Manual", "AutoAcceptEdits", "Plan"];
const PERM_LABEL = { Manual: "Ask before changes", AutoAcceptEdits: "Accept edits automatically", Plan: "Plan mode: read and plan only", Bypass: "Bypass" };
function cyclePermission(target) {
  const now = cfg().permissions || "Manual";
  const next = target || PERM_CYCLE[(PERM_CYCLE.indexOf(now) + 1) % PERM_CYCLE.length];
  if (SD.extra) SD.extra.perm = next;
  if (B.boot) B.boot.config.permissions = next;
  B.saveConfig({ permissions: next }, true);
  toast(PERM_LABEL[next] || next);
}
input.addEventListener("keydown", e => {
  if (e.key === "Tab" && e.shiftKey && $("#commandMenu").hidden) { e.preventDefault(); cyclePermission(); }
});

B.onGauge = g => {
  const ring = $("#ctxRing"), arc = $("#ctxArc");
  if (!ring || !arc) return;
  const p = Math.max(0, Math.min(100, g.percent || 0)), c = 2 * Math.PI * 7.5;
  arc.setAttribute("stroke-dasharray", `${(p / 100 * c).toFixed(2)} ${c.toFixed(2)}`);
  arc.setAttribute("stroke", p >= 80 ? "var(--red)" : p >= 60 ? "var(--amber)" : "var(--accent)");
  ring.title = `Context ${p.toFixed(0)}% used (${num(g.used)} of ${num(g.window - g.reserved)} tokens) · open the breakdown`;
  ring.hidden = false;
};

// --- the Auto model's router ----------------------------------------------------------------
function routerPanel() {
  const r = Object.assign({ model: "", candidates: [], notes: {} }, cfg().router || {});
  const models = MODELS.filter(m => !m.auto && m.id && m.id !== "none");
  const picked = new Set(r.candidates.length ? r.candidates : models.map(m => m.id));
  panel("Auto model", `<div class="hint" style="margin:0 0 12px">Pick <b>Auto</b> in the model menu and a router chooses, for every message, which of your models answers: small or local models for simple messages, stronger ones for code, reasoning, long documents and pictures. The router can be a small local model or any model on your own API key, a custom endpoint included. Without one, Cascade's rules decide. A provider's own router, such as openrouter/auto, can also be picked directly as a model.</div>
<div class="ctx-sub" style="margin:0 0 6px;font-size:11px;text-transform:uppercase;letter-spacing:.06em;color:var(--text-3)">Router</div>
<select class="input" id="routerModel" style="width:100%"><option value="">Cascade's rules (no model)</option>${models.map(m => `<option value="${esc(m.id)}" ${m.id === r.model ? "selected" : ""}>${esc(m.label)} · ${esc(m.size || "")}</option>`).join("")}</select>
<div class="ctx-sub" style="margin:16px 0 6px;font-size:11px;text-transform:uppercase;letter-spacing:.06em;color:var(--text-3)">Models it may pick</div>
<div style="display:grid;gap:6px;max-height:300px;overflow:auto">${models.map(m => `<label style="display:grid;grid-template-columns:auto 1fr;gap:4px 10px;align-items:center"><input type="checkbox" data-router-model="${esc(m.id)}" ${picked.has(m.id) ? "checked" : ""}><span>${esc(m.label)} <span class="hint" style="display:inline">${esc(m.size || "")}</span></span><span></span><input class="input" data-router-note="${esc(m.id)}" placeholder="Good at… (optional, shown to the router)" value="${esc((r.notes || {})[m.id] || "")}" maxlength="500" style="height:28px;font-size:12px"></label>`).join("") || `<div class="empty-list">Download a model or connect a provider first</div>`}</div>
<div class="flex" style="justify-content:flex-end;gap:8px;margin-top:12px"><button class="btn" data-close>Cancel</button><button class="btn primary" id="routerSave">Save</button></div>`);
  $("#routerSave").onclick = () => {
    const chosen = [...document.querySelectorAll("[data-router-model]")].filter(x => x.checked).map(x => x.dataset.routerModel);
    const notes = {};
    document.querySelectorAll("[data-router-note]").forEach(x => { if (x.value.trim()) notes[x.dataset.routerNote] = x.value.trim(); });
    if (!chosen.length) { toast("Leave at least one model for Auto"); return; }
    const router = { model: $("#routerModel").value, candidates: chosen.length === models.length ? [] : chosen, notes };
    if (B.boot) B.boot.config.router = router;
    B.saveConfig({ router }, true);
    closeModal(); toast("Auto router saved");
  };
}

// --- distillation ---------------------------------------------------------------------------
const TRAINING = {};
if (window.__TAURI__ && window.__TAURI__.event) window.__TAURI__.event.listen("cascade://train", ev => {
  const u = ev.payload, job = TRAINING[u.id];
  if (!job) return;
  if (u.progress) {
    const p = u.progress, line = p.note && !Number.isFinite(p.loss) ? p.note : `step ${p.step} of ${p.total}${Number.isFinite(p.loss) ? ` · loss ${p.loss.toFixed(3)}` : ""}${p.note ? " · " + p.note : ""}`;
    job.line = line;
    const el = document.getElementById("distillStatus");
    if (el) el.textContent = line;
    if (Date.now() - (job.toasted || 0) > 15000) { job.toasted = Date.now(); toast("Distilling: " + line); }
  } else if (u.done) { delete TRAINING[u.id]; toast("Distillation finished: " + u.done); }
  else if (u.error) { delete TRAINING[u.id]; fail(u.error); }
});
B.distillPanel = () => distillPanel();
function distillPanel() {
  const locals = MODELS.filter(m => m.local && m.info);
  const teachers = MODELS.filter(m => !m.auto && m.id && m.id !== "none");
  const running = Object.entries(TRAINING);
  panel("Distill a model", `<div class="hint" style="margin:0 0 12px">A stronger teacher teaches a small local student. The teacher answers your prompts (or prompts it writes about your topics); the answers are saved as a dataset next to the result, and the student is trained on them. With a local teacher that shares the student's tokenizer, the student also learns the teacher's token probabilities, which carries much more than the text alone.</div>
${running.length ? `<div class="hint" style="margin:0 0 10px"><b>Running:</b> <span id="distillStatus">${esc(running[0][1].line || "starting…")}</span> <button class="btn sm" id="distillStop">Stop</button></div>` : ""}
<label class="hint" style="display:block;margin:0 0 4px">Teacher</label>
<select class="input" id="dTeacher" style="width:100%;margin-bottom:10px">${teachers.map(m => `<option value="${esc(m.id)}">${esc(m.label)} · ${esc(m.size || "")}</option>`).join("")}</select>
<label class="hint" style="display:block;margin:0 0 4px">Student (a local GGUF model)</label>
<select class="input" id="dStudent" style="width:100%;margin-bottom:10px">${locals.map(m => `<option value="${esc(m.info.path)}">${esc(m.label)} · ${esc(m.size || "")}</option>`).join("") || `<option value="">Download a small model first</option>`}</select>
<label class="hint" style="display:block;margin:0 0 4px">Topics the teacher writes prompts about</label>
<input class="input" id="dTopics" placeholder="Rust programming, SQL, explaining code to beginners" style="width:100%;margin-bottom:10px">
<label class="hint" style="display:block;margin:0 0 4px">Prompts file (optional: one per line, or JSONL)</label>
<input class="input" id="dPrompts" placeholder="/path/to/prompts.txt" style="width:100%;margin-bottom:10px">
<div class="flex" style="gap:10px;flex-wrap:wrap;margin-bottom:10px">
<label class="hint" style="margin:0">Examples <input class="input" id="dCount" type="number" min="10" max="20000" value="200" style="width:90px"></label>
<label class="hint" style="margin:0">Method <select class="input" id="dMethod"><option value="lora">LoRA adapter (fast, small)</option><option value="full">Full fine-tune</option></select></label>
<label class="hint" style="margin:0">Epochs <input class="input" id="dEpochs" type="number" min="1" max="20" value="2" style="width:70px"></label>
<label class="hint" style="margin:0;display:flex;gap:6px;align-items:center"><input type="checkbox" id="dLogits" checked> Learn the teacher's probabilities when possible</label>
</div>
<div class="flex" style="justify-content:flex-end;gap:8px"><button class="btn" data-close>Close</button><button class="btn primary" id="dStart" ${locals.length ? "" : "disabled"}>Start</button></div>`);
  const stop = $("#distillStop");
  if (stop) stop.onclick = () => call("train_cancel", { id: running[0][0] }).then(() => toast("Stopping…")).catch(fail);
  $("#dStart").onclick = async () => {
    const job = { teacher: $("#dTeacher").value, student: $("#dStudent").value, topics: $("#dTopics").value.trim(), prompts: $("#dPrompts").value.trim() || null, count: +$("#dCount").value || 200, method: $("#dMethod").value, rank: 16, logits: $("#dLogits").checked, system: "", output: "", schedule: { epochs: +$("#dEpochs").value || 2 } };
    if (!job.topics && !job.prompts) { toast("Give topics or a prompts file"); return; }
    try { const id = await call("train_distill", { job }); TRAINING[id] = { line: "starting…" }; closeModal(); toast("Distillation started; progress shows here and under /distill"); }
    catch (e) { fail(e); }
  };
}

// --- remote servers -------------------------------------------------------------------------
const NOTE_KINDS = ["plan", "decision", "todo", "gotcha", "design", "fact", "session"];

// /memory: this project's notes kept outside its code, the graph report, and a question box over the graph.
async function memoryPanel(args) {
  const ask = (args || "").trim();
  let notes = [];
  try { notes = await call("brain_notes"); } catch (e) { fail(e); return; }
  const kindOf = n => n.kind;
  const groups = NOTE_KINDS.map(k => [k, notes.filter(n => kindOf(n) === k)]).filter(([, l]) => l.length);
  const item = n => `<div class="row" style="align-items:flex-start;gap:10px;padding:8px 0;border-bottom:1px solid var(--line-2)">
  <input type="checkbox" data-done="${esc(n.id)}" ${n.done ? "checked" : ""} title="Done" style="margin-top:3px">
  <div style="flex:1;min-width:0"><b style="${n.done ? "text-decoration:line-through;opacity:.6" : ""}">${esc(n.title)}</b>${n.pinned ? ` <span class="hint" style="margin:0">pinned</span>` : ""}
  <div class="hint" style="margin:2px 0 0;white-space:pre-wrap;max-height:84px;overflow:hidden">${esc(n.body.slice(0, 400))}</div></div>
  <button class="icon-btn" data-pin="${esc(n.id)}" title="${n.pinned ? "Unpin" : "Pin: always in the brief"}">${ic("pin")}</button>
  <button class="icon-btn" data-edit="${esc(n.id)}" title="Edit">${ic("pencil")}</button>
  <button class="icon-btn" data-del="${esc(n.id)}" title="Remove">${ic("trash")}</button></div>`;
  const list = groups.length ? groups.map(([k, l]) => `<h3 style="margin:14px 0 4px;text-transform:capitalize">${esc(k)}s</h3>${l.map(item).join("")}`).join("") : `<div class="hint">No notes yet. The assistant saves plans and decisions here as it works, and you can add your own.</div>`;
  panel("Project memory", `<div class="hint" style="margin:0 0 10px">Kept for this project outside its code (encrypted with your content) and summarized into every chat here, so it survives /clear, /compact and new chats.</div>
<div class="flex" style="gap:8px"><input class="input" id="memAsk" placeholder="Ask the project graph: what handles login?" value="${esc(ask)}" style="flex:1"><button class="btn" id="memAskGo">Ask</button><button class="btn" id="memReport">Graph report</button></div>
<pre id="memOut" class="hint" style="display:none;white-space:pre-wrap;max-height:260px;overflow:auto;margin:10px 0;padding:10px;border-radius:8px;background:var(--line-2)"></pre>
<div class="flex" style="gap:8px;margin-top:12px"><select class="input" id="memKind" style="width:120px">${NOTE_KINDS.slice(0, 6).map(k => `<option>${k}</option>`).join("")}</select><input class="input" id="memTitle" placeholder="Title" style="flex:1"></div>
<textarea class="input" id="memBody" rows="3" placeholder="Text (Markdown). Mention files or functions to link them in the graph." style="width:100%;margin-top:6px"></textarea>
<div class="flex" style="gap:8px;margin-top:6px"><button class="btn primary" id="memSave">Save note</button></div>
${list}`);
  const out = text => { const o = $("#memOut"); o.style.display = "block"; o.textContent = text; };
  const reopen = () => memoryPanel($("#memAsk") ? $("#memAsk").value : "");
  $("#memAskGo").onclick = async () => { const q = $("#memAsk").value.trim(); if (!q) return; out("Looking…"); try { out(await call("brain_ask", { question: q })); } catch (e) { out(String(e)); } };
  $("#memReport").onclick = async () => { out("Building the graph…"); try { out(await call("brain_report", { rebuild: true })); } catch (e) { out(String(e)); } };
  $("#memSave").onclick = async () => {
    const title = $("#memTitle").value.trim(); if (!title) { toast("Give the note a title"); return; }
    try { await call("brain_save", { kind: $("#memKind").value, title, body: $("#memBody").value, links: null, pinned: null }); toast("Saved"); reopen(); } catch (e) { fail(e); }
  };
  const byId = id => notes.find(n => n.id === id);
  document.querySelectorAll("[data-done]").forEach(el => el.onchange = async () => { try { await call("brain_update", { id: el.dataset.done, change: { done: el.checked } }); reopen(); } catch (e) { fail(e); } });
  document.querySelectorAll("[data-pin]").forEach(el => el.onclick = async () => { const n = byId(el.dataset.pin); try { await call("brain_update", { id: n.id, change: { pinned: !n.pinned } }); reopen(); } catch (e) { fail(e); } });
  document.querySelectorAll("[data-del]").forEach(el => el.onclick = async () => { if (!confirm("Remove this note?")) return; try { await call("brain_remove", { id: el.dataset.del }); reopen(); } catch (e) { fail(e); } });
  document.querySelectorAll("[data-edit]").forEach(el => el.onclick = () => {
    const n = byId(el.dataset.edit);
    $("#memKind").value = NOTE_KINDS.includes(n.kind) && n.kind !== "session" ? n.kind : "fact";
    $("#memTitle").value = n.title; $("#memBody").value = n.body;
    $("#memSave").onclick = async () => { try { await call("brain_update", { id: n.id, change: { title: $("#memTitle").value, body: $("#memBody").value, kind: $("#memKind").value } }); toast("Saved"); reopen(); } catch (e) { fail(e); } };
    $("#memTitle").focus();
  });
  if (ask) $("#memAskGo").click();
}

async function remotePanel() {
  let hosts = [];
  try { hosts = await call("remote_list"); } catch (e) { fail(e); }
  const rows = hosts.map(h => `<div class="ctx-row" style="grid-template-columns:1fr auto"><span class="ctx-name">${esc(h.name)} <small>${esc(h.user)}@${esc(h.address)}:${h.port}${h.directory ? " · " + esc(h.directory) : ""} · ${esc(h.fingerprint)}${h.automation ? " · routines allowed" : ""}</small></span><span class="flex" style="gap:6px"><button class="btn sm" data-rm-term="${esc(h.name)}">Terminal</button><button class="btn sm" data-rm-auto="${esc(h.name)}">${h.automation ? "No routines" : "Allow routines"}</button><button class="btn sm danger" data-rm-del="${esc(h.name)}">Remove</button></span></div>`).join("");
  panel("Remote servers", `<style>.ctx-row{display:grid;gap:10px;align-items:center;padding:8px 2px;border-bottom:1px solid var(--line-2)}.ctx-name{display:flex;flex-direction:column;font-size:12.5px}.ctx-name small{color:var(--text-3);font-size:11px}</style>
<div class="hint" style="margin:0 0 10px">Cascade connects with your system's OpenSSH client using keys (no passwords), pins each server's host key when you add it, and never forwards your SSH agent. In Code and Cowork the assistant can run commands on these servers (it asks first unless a server allows routines and edits are auto-accepted), and routines can use servers that allow it with a "remote.run" step.</div>
${rows || `<div class="empty-list">No servers yet</div>`}
<div class="ctx-sub" style="margin:14px 0 6px;font-size:11px;text-transform:uppercase;letter-spacing:.06em;color:var(--text-3)">Add a server</div>
<div style="display:grid;grid-template-columns:1fr 1fr;gap:8px">
<input class="input" id="rmName" placeholder="Name, e.g. staging"><input class="input" id="rmAddr" placeholder="Address, e.g. 203.0.113.10">
<input class="input" id="rmUser" placeholder="User, e.g. deploy"><input class="input" id="rmPort" type="number" value="22" placeholder="Port">
<input class="input" id="rmKey" placeholder="Private key file (optional)"><input class="input" id="rmDir" placeholder="Start folder (optional)">
</div>
<div id="rmKeys" class="hint" style="margin:10px 0 0"></div>
<div class="flex" style="justify-content:flex-end;gap:8px;margin-top:10px"><button class="btn" data-close>Close</button><button class="btn primary" id="rmScan">Check host key</button></div>`);
  const value = id => $("#" + id).value.trim();
  $("#rmScan").onclick = async () => {
    try {
      const keys = await call("remote_scan", { address: value("rmAddr"), port: +value("rmPort") || 22 });
      $("#rmKeys").innerHTML = `Compare with the server's fingerprint (on the server: <code>ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub</code>) and pin the one that matches:<br>` + keys.map(k => `<button class="btn sm" style="margin:4px 4px 0 0" data-rm-pin="${esc(k.fingerprint)}">${esc(k.kind)} ${esc(k.fingerprint)}</button>`).join("");
      document.querySelectorAll("[data-rm-pin]").forEach(b => b.onclick = async () => {
        const host = { name: value("rmName"), address: value("rmAddr"), port: +value("rmPort") || 22, user: value("rmUser"), key: value("rmKey"), directory: value("rmDir"), fingerprint: b.dataset.rmPin, automation: false, note: "" };
        try { await call("remote_add", { host }); toast("Server added: " + host.name); remotePanel(); } catch (e) { fail(e); }
      });
    } catch (e) { fail(e); }
  };
  document.querySelectorAll("[data-rm-del]").forEach(b => b.onclick = async () => { if (!confirm("Remove " + b.dataset.rmDel + "?")) return; try { await call("remote_remove", { name: b.dataset.rmDel }); remotePanel(); } catch (e) { fail(e); } });
  document.querySelectorAll("[data-rm-auto]").forEach(b => b.onclick = async () => {
    const h = hosts.find(x => x.name === b.dataset.rmAuto);
    try { await call("remote_add", { host: Object.assign({}, h, { automation: !h.automation }) }); remotePanel(); } catch (e) { fail(e); }
  });
  document.querySelectorAll("[data-rm-term]").forEach(b => b.onclick = () => remoteTerminal(b.dataset.rmTerm));
}
function remoteTerminal(name) {
  panel("Server " + name, `<pre id="rmOut" style="height:320px;overflow:auto;background:var(--code-bg);color:var(--code-text);border-radius:10px;padding:10px;font:12px var(--mono);white-space:pre-wrap;margin:0 0 8px"></pre>
<div class="flex" style="gap:8px"><input class="input" id="rmCmd" placeholder="uptime, df -h, systemctl status nginx…" style="flex:1;font-family:var(--mono)"><button class="btn primary" id="rmGo">Run</button></div>
<div class="hint" style="margin-top:6px">Each line runs as one program with its arguments; for pipes, start it with sh -c "…".</div>`);
  const out = $("#rmOut"), cmd = $("#rmCmd");
  const split = line => (line.match(/"[^"]*"|'[^']*'|\S+/g) || []).map(a => /^(["']).*\1$/.test(a) ? a.slice(1, -1) : a);
  const go = async () => {
    const line = cmd.value.trim();
    if (!line) return;
    cmd.value = "";
    out.textContent += "$ " + line + "\n";
    try {
      const r = await call("remote_run", { name, argv: split(line), seconds: 120 });
      out.textContent += (r.stdout || "") + (r.stderr || "") + (r.code === 0 ? "" : `[exit ${r.code == null ? "none" : r.code}${r.timed_out ? ", time limit" : ""}]\n`);
    } catch (e) { out.textContent += String(e && e.message || e) + "\n"; }
    out.scrollTop = out.scrollHeight;
  };
  $("#rmGo").onclick = go;
  cmd.addEventListener("keydown", e => { if (e.key === "Enter") go(); });
  cmd.focus();
}
})();