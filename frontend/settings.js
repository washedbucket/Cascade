// This file is the settings page of the Cascade front end. It handles the network policy (the DNS resolver, the allow and block lists, and locked settings that the user cannot change), the extra settings, the skills and model views, the configuration view, and the import of extensions. It keeps its state in step with the backend.
//
//
// - `LOCKED`: settings that cannot be changed from the page, with their labels.
// - `PROVIDER_IDS`: the DNS providers the user can choose from.
// - `netFromPolicy`, `adoptPolicy`, `syncNet`: read and write the network policy.
// - `resolverOf` and `applyResolver`: the DNS resolver choice.
// - `extraFromConfig` and `syncExtra`: the extra settings.
// - `refreshCatalog`: reloads the skill catalogue.
// - `fitOfLocal`: says how well a local model fits the machine.
// - `importExtension(manifest)`: installs an extension from its manifest.
// - The bindings for `bindDns`, `add-allow` and `add-block` extend the base actions.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const NOVER = "§";
const LOCKED = { "net.https": "HTTPS upgrade", "net.redirect": "Redirect checks", "net.rebind": "Rebinding protection" };
const PROVIDER_IDS = ["system", "cloudflare", "google", "quad9", "adguard", "custom"];
SD.extra = { perm: "Manual", auto: true, compact: 0.8, thoughts: true, computer: false, kv: "4", longctx: true, helper: true };
const baseCs = cs;
window.cs = function (path, opts) { return baseCs(path, path === "cfg.ctx" && !opts.includes("1M") ? opts.concat(["256k", "1M"]) : opts); };
SD.plugins = [];
SD.skills = [];
SD.allow = [];
SD.block = [];
let loaded = false, lastNet = "", lastExtra = "";

const netKey = () => JSON.stringify([SD.net.internet, SD.allow, SD.block]);
const extraKey = () => JSON.stringify(SD.extra);

function netFromPolicy(p) {
  if (!p) return;
  const blocked = (p.firewall || []).filter(r => r.action === "block" && r.note === "blocklist").map(r => r.target);
  SD.net.internet = p.mode !== "Deny";
  SD.allow = p.mode === "Allowlist" ? (p.domains || []).slice() : [];
  SD.block = [...new Set([...(p.mode === "Blocklist" ? p.domains || [] : []), ...blocked])];
  SD.net.https = SD.net.redirect = SD.net.rebind = true;
  const r = p.resolver || {};
  const provider = PROVIDER_IDS.includes(r.provider) ? r.provider : r.transport === "system" ? "system" : "custom";
  SD.net.doh = r.transport === "https";
  SD.dns.provider = SD.dns.bound = provider;
  SD.dns.iface = r.interface || "auto";
  SD.dns.primary = provider === "custom" ? String((r.servers || [])[0] || "") : "";
  SD.dns.secondary = provider === "custom" ? String((r.servers || [])[1] || "") : "";
  lastNet = netKey();
}

function adoptPolicy(p) {
  if (!p || !B.boot) return;
  B.boot.network = p;
}

async function syncNet() {
  const now = netKey();
  if (!loaded || now === lastNet) return;
  lastNet = now;
  const listed = SD.allow.length || (B.boot.network && B.boot.network.mode === "Allowlist");
  const mode = !SD.net.internet ? "deny" : listed ? "allowlist" : "allow";
  if (mode === "allowlist" && !SD.allow.length) toast("The allowlist is empty, so no site is reachable");
  try {
    adoptPolicy(await call("set_network", { mode, domains: SD.net.internet ? SD.allow : [] }));
    const current = B.boot.network || {};
    const kept = (current.firewall || []).filter(r => !(r.action === "block" && r.note === "blocklist"));
    const rules = kept.concat(SD.block.map(target => ({ action: "block", target, ports: [], note: "blocklist", enabled: true })));
    adoptPolicy(await call("firewall_set", { rules, block_trackers: current.block_trackers !== false }));
    B.refreshProviders && B.refreshProviders(false);
  } catch (e) {
    fail(e);
    try { const boot = await call("bootstrap"); adoptPolicy(boot.network); netFromPolicy(boot.network); if ($("#setBody")) renderSettings(); } catch {}
  }
}

function resolverOf(d) {
  if (d.provider === "system") return { transport: "system", provider: "system", servers: [], interface: d.iface };
  const servers = d.provider === "custom" ? [d.primary, d.secondary].filter(Boolean) : [];
  return { transport: SD.net.doh && d.provider !== "custom" ? "https" : "udp", provider: d.provider, servers, interface: d.iface };
}

async function applyResolver() {
  try { adoptPolicy(await call("network_resolver", { resolver: resolverOf(SD.dns) })); return true; }
  catch (e) { fail(e); netFromPolicy(B.boot && B.boot.network); if ($("#setBody")) renderSettings(); return false; }
}

function extraFromConfig(c) {
  if (!c) return;
  SD.extra.perm = c.permissions || "Manual";
  SD.extra.auto = c.autocompact !== false;
  SD.extra.compact = typeof c.compact_threshold === "number" ? Math.round(c.compact_threshold * 100) / 100 : 0.8;
  SD.extra.thoughts = c.show_thinking !== false;
  SD.extra.kv = String((c.engine && c.engine.kv_bits) || 16);
  SD.extra.longctx = !c.engine || c.engine.long_context !== false;
  SD.extra.helper = !c.engine || c.engine.helper !== false;
  B.showThinking = SD.extra.thoughts;
  lastExtra = extraKey();
}

function syncExtra() {
  const now = extraKey();
  if (!loaded || now === lastExtra) return;
  const was = JSON.parse(lastExtra || "{}");
  if (SD.extra.perm === "Bypass" && was.perm !== "Bypass" && !confirm("Run every tool without asking? Network and sandbox policy still apply.")) {
    SD.extra.perm = was.perm || "Manual";
    if ($("#setBody")) renderSettings();
    return;
  }
  lastExtra = now;
  B.showThinking = !!SD.extra.thoughts;
  if (!!was.thoughts !== B.showThinking) renderMessages();
  const engine = Object.assign({}, B.boot && B.boot.config && B.boot.config.engine, { kv_bits: +SD.extra.kv || 16, long_context: !!SD.extra.longctx, helper: !!SD.extra.helper });
  B.saveConfig({ permissions: SD.extra.perm, autocompact: !!SD.extra.auto, compact_threshold: +SD.extra.compact, show_thinking: B.showThinking, engine }, SD.extra.perm !== was.perm);
}

async function refreshCatalog() {
  try {
    const c = await call("extensions_catalog");
    SD.plugins = c.plugins.map((p, i) => ({ id: p.name, name: p.name, v: p.version || NOVER, on: !!p.on, builtin: !!p.builtin, author: p.builtin ? "Cascade" : "Local", desc: p.description || "", skills: [], t: i }));
    SD.skills = c.skills.map((s, i) => ({ id: s.name, name: s.name, v: NOVER, on: !!s.on, builtin: !!s.builtin, author: s.builtin ? "Cascade" : "Local", desc: s.description || "", content: s.instructions || "", t: i }));
    if (c.errors && c.errors.length) toast(c.errors[0]);
    if (B.reloadCommands) B.reloadCommands();
    if ($("#setBody")) renderSettings();
  } catch (e) { fail(e); }
}

const baseSkills = VIEWS.skills;
VIEWS.skills = function () {
  return baseSkills().split(`<small>v${NOVER} · `).join("<small>");
};

const baseConfig = VIEWS.config;
VIEWS.config = function () {
  const html = baseConfig(), at = html.indexOf('<div class="sec">cascade.config.yaml</div>');
  const block = `<div class="sec">Agent</div>
${row("Permission mode", "How much the assistant may do before asking. Network and sandbox policy apply in every mode.", cs("extra.perm", [["Manual", "Ask first"], ["AutoAcceptEdits", "Accept edits"], ["Plan", "Plan only"], ["Bypass", "No approvals"]]))}
${row("Auto-compact", "Summarizes older turns when the context window fills up. The full text stays stored and is looked up again when a new message needs it.", sw("extra.auto"))}
<div class="dep ${SD.extra.auto ? "" : "off"}" data-dep="extra.auto">${row("Compact at", "How full the context window gets before older turns are summarized.", slider("extra.compact", 0.5, 0.95, 0.01, v => Math.round(v * 100) + "%"))}</div>
<div class="sec">Long context</div>
${row("Stretch local context", "Lets local models run past the length they were trained on, up to 32 times and at most 1M tokens, by rescaling positions with YaRN. Quality falls slowly past the trained length.", sw("extra.longctx"))}
${row("Helper model", "When a smaller model of the same family is installed (Qwen3 0.6B next to Qwen3 32B, Llama 3.2 1B next to Llama 3.1 70B), it guesses the next few words and the large model checks them all at once: the same answer, often 1.5 to 2 times faster. Works with every model family.", sw("extra.helper"))}
${row("KV cache compression", "Keeps the attention cache of local models compressed so long chats fit in memory. The first and newest tokens stay exact; older ones are rotated before packing so outliers do not cost precision. 8-bit uses about 56% of the memory, 4-bit (default) about 31%.", cs("extra.kv", [["16", "Off"], ["8", "8-bit"], ["4", "4-bit"]]))}
${row("Computer use", "Lets the assistant see your main screen and use the mouse and keyboard in Chat and Cowork. A cloud model sees screenshots only after you allow it for that message, Manual mode asks before every click and keystroke, and moving the mouse to the top-left corner stops it.", sw("extra.computer"))}
${row("Show thinking", "Lets you open a model's thoughts under its answer and watch them while it thinks. Thoughts are still saved with the chat when this is off.", sw("extra.thoughts"))}
`;
  return at < 0 ? html + block : html.slice(0, at) + block + html.slice(at);
};

function fitOfLocal(m) {
  const bytes = m.info && m.info.bytes;
  if (!bytes) return { c: "", l: "Size unknown" };
  const gb = bytes / 1073741824 + 1;
  return gb <= SD.hw.vram ? { c: "ok", l: "Fits GPU", gb } : gb <= SD.hw.ram ? { c: "mid", l: "CPU offload", gb } : { c: "no", l: "Too large", gb };
}

const baseModels = VIEWS.models;
VIEWS.models = function () {
  const html = baseModels();
  if (SD.sub.models !== "local") return html;
  const install = `<div class="flex" style="margin-bottom:10px"><input class="input grow" id="modelUrl" data-enter="installUrl" placeholder="https://huggingface.co/…/model.gguf"><button class="btn sm primary" data-act="installUrl">${ic("download")}Install from URL</button></div>`;
  const locals = MODELS.filter(m => m.local);
  const marker = '<div class="provider" style="cursor:default">';
  const parts = html.split(marker);
  for (let i = 1; i < parts.length && i - 1 < locals.length; i++) {
    const f = fitOfLocal(locals[i - 1]), cut = parts[i].indexOf("</small></span>");
    if (cut < 0) continue;
    const tag = `<span class="fit" ${f.gb ? `title="≈ ${f.gb.toFixed(1)} GB needed"` : ""} style="margin-right:8px"><span class="dot ${f.c}"></span>${f.l}</span>`;
    parts[i] = parts[i].slice(0, cut + 15) + tag + parts[i].slice(cut + 15);
  }
  const joined = parts.join(marker), sub = joined.indexOf("</p>");
  return sub < 0 ? install + joined : joined.slice(0, sub + 4) + install + joined.slice(sub + 4);
};

let installing = false;
ACTS.installUrl = async () => {
  const input = $("#modelUrl"), url = input ? input.value.trim() : "";
  if (!url) return;
  if (!/^https:\/\//i.test(url)) { toast("Use an https:// link"); return; }
  if (installing) { toast("A model is already being installed"); return; }
  installing = true;
  toast("Downloading model…");
  try { await call("install_model", { url, filename: null, sha256: null }); toast("Model installed"); await B.refreshLocalModels(); }
  catch (e) { fail(e); }
  finally { installing = false; }
};

ACTS.installYaml = () => importExtension(true);
ACTS.importFolder = () => importExtension(false);
async function importExtension(manifest) {
  try {
    const name = await call("extension_import", { manifest });
    if (!name) return;
    toast(name + " installed");
    await refreshCatalog();
  } catch (e) { fail(e); }
}

const baseBind = ACTS.bindDns;
ACTS.bindDns = async () => {
  baseBind();
  if (SD.dns.bound === SD.dns.provider) await applyResolver();
};
const baseAllow = ACTS["add-allow"], baseBlock = ACTS["add-block"];
ACTS["add-allow"] = () => { baseAllow(); syncNet(); };
ACTS["add-block"] = () => { baseBlock(); syncNet(); };

const baseToggle = toggleSw;
window.toggleSw = function (x) {
  const k = String(x.dataset.sw);
  if (/^(plugin|skill):/.test(k)) {
    const [kind, id] = k.split(":"), it = SD[kind + "s"].find(i => i.id === id);
    if (!it) return;
    if (it.builtin) { toast(`Built-in ${kind}s are always on`); return; }
    baseToggle(x);
    call("feature_set", { id: `${kind}.${id}`, on: it.on }).then(() => B.reloadCommands && B.reloadCommands()).catch(e => { it.on = !it.on; setSw(x, it.on); fail(e); });
    return;
  }
  if (LOCKED[k]) { toast(`${LOCKED[k]} is always on in Cascade`); return; }
  baseToggle(x);
  if (k === "net.internet") syncNet();
  else if (k === "net.web") call("feature_set", { id: "tool.web_search", on: !!SD.net.web }).catch(e => { SD.net.web = !SD.net.web; setSw(x, SD.net.web); fail(e); });
  else if (k === "net.doh") {
    if (SD.net.doh && (SD.dns.bound === "system" || SD.dns.bound === "custom")) { toast("Pick Cloudflare, Google, Quad9 or AdGuard and bind DNS to use DNS-over-HTTPS"); SD.net.doh = false; setSw(x, false); return; }
    SD.dns.provider = SD.dns.bound;
    applyResolver();
  }
  else if (k === "extra.auto" || k === "extra.thoughts" || k === "extra.longctx" || k === "extra.helper") syncExtra();
  else if (k === "extra.computer") call("feature_set", { id: "tool.computer", on: !!SD.extra.computer }).catch(e => { SD.extra.computer = !SD.extra.computer; setSw(x, SD.extra.computer); fail(e); });
};

const baseSlider = onSlider;
window.onSlider = function (path, value) { baseSlider(path, value); if (String(path).startsWith("extra.")) syncExtra(); };

const baseRender = renderSettings;
window.renderSettings = function (anim) { baseRender(anim); syncExtra(); syncNet(); };

const baseClick = onSetClick;
window.onSetClick = function (e) {
  const t = e.target, del = t.closest && t.closest("[data-delext]");
  if (del) {
    e.stopPropagation();
    const [kind, id] = del.dataset.delext.split(":"), it = SD[kind + "s"].find(i => i.id === id);
    if (!it) return;
    if (it.builtin) { toast(`Built-in ${kind}s can't be removed; turn them off instead`); return; }
    if (!confirm(`Delete ${kind} "${it.name}"?`)) return;
    call(kind === "plugin" ? "plugin_remove" : "skill_remove", { name: it.name }).then(() => { toast(`${it.name} deleted`); return refreshCatalog(); }).catch(fail);
    return;
  }
  baseClick(e);
  if (t.closest && t.closest("[data-deldomain]")) syncNet();
};

B.ready && B.ready.then(async () => {
  if (!B.boot) return;
  netFromPolicy(B.boot.network);
  extraFromConfig(B.boot.config);
  loaded = true;
  try {
    const list = await call("features_list");
    const web = list.find(f => f.feature.id === "tool.web_search");
    if (web) SD.net.web = !!web.on;
    const computer = list.find(f => f.feature.id === "tool.computer");
    SD.extra.computer = !!(computer && computer.on);
    lastExtra = extraKey();
  } catch (e) { fail(e); }
  await refreshCatalog();
});
})();
