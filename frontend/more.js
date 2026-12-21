// More of Cascade in Studio's sidebar, on backends that had no screen of their own: Cascade Studio's apps, Cascade Search's
// settings and blocker, a portfolio with price alerts, MCP servers, skills and connector activity, flows, and the
// restore points, audit trail and diagnostics log behind Safety.

(() => {
const B = window.CascadeBridge;
if (!B || !B.shell || !B.studio) return;
const { call, fail } = B;
const { pages: PAGES, pageEl, view: V, mem } = B.shell;
const { ico, head, GB, ago, opt, pick } = B.studio;
const when = t => t ? new Date(t).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : "";
const val = sel => ((pageEl.querySelector(sel) || {}).value || "").trim();
const card = (title, body, right = "") => `<section class="st-card" style="margin-bottom:16px"><div class="st-row" style="justify-content:space-between;gap:10px;margin-bottom:10px;flex-wrap:wrap"><h3 style="margin:0">${title}</h3>${right ? `<div class="st-row" style="gap:8px;flex-wrap:wrap">${right}</div>` : ""}</div>${body}</section>`;
const empty = text => `<p class="st-note" style="margin:0">${text}</p>`;
// One click handler per page, for buttons carrying data-<key>.
function clicks(page, key, handler) {
  pageEl.addEventListener("click", async e => {
    if (V.page !== page) return;
    const b = e.target.closest(`[data-${key}]`);
    if (!b || b.tagName === "INPUT" || b.tagName === "SELECT") return;
    e.preventDefault();
    try { await handler(b.dataset[key], b); } catch (err) { fail(err); }
  });
}
const css = document.createElement("style");
css.textContent = `
.mo-apps{display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:12px}
.mo-app{display:flex;gap:12px;align-items:flex-start;text-align:left;padding:14px;border-radius:14px;background:var(--active);border:1px solid transparent;transition:border-color .15s,transform .15s}
.mo-app:hover:not(:disabled){border-color:var(--accent);transform:translateY(-1px)}
.mo-app:disabled{opacity:.55;cursor:default}
.mo-app .ico{flex:0 0 36px;height:36px;border-radius:10px;display:grid;place-items:center;background:var(--accent-soft);color:var(--accent)}
.mo-app b{display:block;font-size:14px;font-weight:650}.mo-app small{display:block;color:var(--text-3);font-size:12px;margin-top:2px;line-height:1.4}
.mo-suite{font-size:12px;font-weight:650;letter-spacing:.04em;text-transform:uppercase;color:var(--text-3);margin:18px 0 8px}
.mo-grid2{display:grid;grid-template-columns:1fr 1fr;gap:16px}
.mo-text{width:100%;min-height:120px;font:12.5px/1.6 var(--mono);padding:10px;border-radius:10px;border:1px solid var(--line);background:var(--bg);color:var(--text);resize:vertical}
.mo-log{font:11.5px/1.6 var(--mono);white-space:pre-wrap;max-height:420px;overflow:auto;background:var(--active);border-radius:10px;padding:10px}
.mo-chips{display:flex;flex-wrap:wrap;gap:6px}.mo-chips span{display:inline-flex;align-items:center;gap:6px;height:26px;padding:0 6px 0 10px;border-radius:99px;background:var(--active);font-size:12.5px}
.mo-chips button{width:18px;height:18px;border-radius:99px;display:grid;place-items:center;color:var(--text-3)}.mo-chips button:hover{background:var(--hover);color:var(--text)}
@media(max-width:900px){.mo-grid2{grid-template-columns:1fr}}`;
document.head.appendChild(css);

// ---------------------------------------------------------------- Cascade Studio
const ED_APPS = [
  ["creative", "photo", "Photo", "photo", "Layers, retouching and painting"],
  ["creative", "vector", "Vector", "pen", "Paths, shapes and type"],
  ["creative", "develop", "Develop", "wand", "Tone and colour for photos"],
  ["creative", "video", "Video", "movie", "Cutting on the timeline"],
  ["creative", "motion", "Motion", "movie", "Keyframes, effects and titles"],
  ["creative", "audio", "Audio", "wave", "Waveform editing and cleanup"],
  ["creative", "model", "3D", "cube", "Modeling, sculpting and Blender's formats"],
  ["creative", "design", "Design", "shape", "Screens and prototypes, with AI"],
  ["creative", "layout", "Layout", "layout", "Print pages, posters and cards as PDF"],
  ["office", "docs", "Docs", "file", "Documents; opens and saves Word files"],
  ["office", "sheets", "Sheets", "grid", "Formulas and charts; Excel files"],
  ["office", "slides", "Slides", "layout", "Presentations; PowerPoint files"],
  ["office", "pdf", "PDF", "file", "Read, merge, split and reorder"],
  ["office", "notes", "Notes", "books", "Linked notes with backlinks and a graph"],
  ["office", "library", "Library", "folder", "Browse and preview your files"],
];
const ED = { status: null };
PAGES.editor = {
  async open() { this.paint(); try { ED.status = await call("editor_status"); } catch { ED.status = { installed: false }; } this.paint(); },
  paint() {
    const ready = ED.status && ED.status.installed;
    const app = ([, id, name, icon, sub]) => `<button class="mo-app" data-ed="${id}" ${ready ? "" : "disabled"}><span class="ico">${ico(icon, 19)}</span><span><b>${name}</b><small>${sub}</small></span></button>`;
    const note = ED.status === null ? "" : ready ? `Each app opens in Cascade Studio's own window and uses the models on this computer for its AI tools.` : `Cascade Studio is not installed next to Cascade. Install it from the same release, or set <code>CASCADE_EDITOR</code> to its program.`;
    pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("Cascade Studio", "Photo, video, audio, 3D, design and office apps, with local AI.", `<button class="st-go" data-ed="file" ${ready ? "" : "disabled"}>${ico("folder", 16)}Open a file</button>`)}
${note ? `<p class="st-note">${note}</p>` : ""}
<div class="mo-suite">Creative</div><div class="mo-apps">${ED_APPS.filter(a => a[0] === "creative").map(app).join("")}</div>
<div class="mo-suite">Office</div><div class="mo-apps">${ED_APPS.filter(a => a[0] === "office").map(app).join("")}</div></div>`;
  },
};
clicks("editor", "ed", async id => {
  if (id === "file") { const files = await pick("files", { title: "Open in Cascade Studio" }); if (files.length) await call("editor_open", { app: null, files }); return; }
  await call("editor_open", { app: id, files: [] });
  toast("Opening Cascade Studio");
});

// ---------------------------------------------------------------- Cascade Search: settings, blocker lists, history
const SR = { set: null, lists: [], history: [], shield: null, busy: false, rules: mem.get("seRules", "") };
async function loadSearch() { [SR.set, SR.lists, SR.history, SR.shield] = await Promise.all([call("se_settings"), call("se_lists"), call("se_history", { limit: 100 }).catch(() => []), call("shield_settings").catch(() => null)]); }
async function saveShield(patch) { SR.shield = await call("shield_save", { shield: Object.assign({}, SR.shield, patch) }); SR.lists = await call("se_lists"); }
async function saveSearch(patch) { SR.set = await call("se_save_settings", { settings: Object.assign({}, SR.set, patch) }); }
PAGES.search = {
  async open() { this.paint(); try { await loadSearch(); } catch (err) { fail(err); } this.paint(); },
  paint() {
    const s = SR.set;
    if (!s) { pageEl.innerHTML = `<div class="page-in">${head("Cascade Search", "Private search inside the app.")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    const sw = (k, label, hint) => `<div class="st-kv" style="align-items:center"><span>${label}${hint ? `<br><small style="color:var(--text-3)">${hint}</small>` : ""}</span><span class="p-switch ${s[k] ? "on" : ""}" data-sr="toggle" data-k="${k}"><i></i></span></div>`;
    const lists = SR.lists.map(l => `<div class="st-kv" style="align-items:center"><span><b style="font-family:inherit">${esc(l.name)}</b><br><small style="color:var(--text-3)">${esc(String(l.category))} · ${l.bundled ? "built in" : l.updated ? "updated " + ago(l.updated) + " · " + GB(l.stored_bytes) : "not downloaded yet"}</small></span><span class="p-switch ${l.enabled ? "on" : ""}" data-sr="list" data-id="${esc(l.id)}"><i></i></span></div>`).join("");
    const sites = s.blocked_sites.length ? `<div class="mo-chips">${s.blocked_sites.map(x => `<span>${esc(x)}<button data-sr="unblock" data-id="${esc(x)}" title="Allow again">${ico("x", 12)}</button></span>`).join("")}</div>` : empty("No sites hidden.");
    const history = SR.history.length ? `<div class="st-wrap" style="max-height:300px"><table class="st-table"><tbody>${SR.history.map(h => `<tr><td>${esc(h.query)}</td><td style="color:var(--text-3)">${esc(String(h.category))}</td><td style="color:var(--text-3);white-space:nowrap">${ago(h.at)}</td><td style="text-align:right"><button class="st-ghost" data-sr="forget" data-id="${esc(h.query)}">Forget</button></td></tr>`).join("")}</tbody></table></div>` : empty(s.history ? "No searches remembered yet." : "Search history is off.");
    pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("Cascade Search", "Private web search with its own blocker; it runs inside the app and keeps nothing online.", `<button class="st-go" data-sr="open">${ico("search", 16)}Open Cascade Search</button>`)}
<div class="mo-grid2"><div>${card("Results", `<div class="st-kv" style="align-items:center"><span>Safe search</span><select class="st-select" data-sr="safe">${opt([["off", "Off"], ["moderate", "Moderate"], ["strict", "Strict"]], s.safe_search)}</select></div>
<div class="st-kv" style="align-items:center"><span>Language</span><input class="st-in" data-sr="lang" value="${esc(s.language)}" style="width:180px"></div>
<div class="st-kv" style="align-items:center"><span>Theme</span><select class="st-select" data-sr="theme">${opt([["system", "System"], ["light", "Light"], ["dark", "Dark"]], s.theme)}</select></div>
${sw("ai_overview", "AI overview", "A short answer from your chosen model above the results")}${sw("history", "Remember searches", "Kept sealed on this computer to suggest them again")}${sw("new_tab", "Open results in a new tab")}`)}
${card("Hidden sites", `${sites}<div class="st-row" style="gap:8px;margin-top:10px"><input class="st-in" data-sr="site" placeholder="example.com" style="flex:1"><button class="st-ghost" data-sr="block">Hide</button></div>`)}</div>
<div>${SR.shield ? card("Page shield", shieldCard(SR.shield), "") : ""}
${card("Search results", `${sw("block_ads", "Block ads")}${sw("block_trackers", "Block trackers")}${sw("block_dangerous", "Block malware and phishing")}<div style="margin-top:8px">${lists}</div>`, `<button class="st-ghost" data-sr="update" ${SR.busy ? "disabled" : ""}>${ico("refresh", 15)}${SR.busy ? "Updating…" : "Update lists"}</button>`)}
${card("Your own rules", `<textarea class="mo-text" data-sr="rules" placeholder="||ads.example.com^&#10;example.org##.banner" spellcheck="false">${esc(SR.rules)}</textarea><p class="st-note" style="margin:6px 0 0">Adblock Plus syntax; they apply to the browser and to search results.</p>`, `<button class="st-ghost" data-sr="rules-save">Save rules</button>`)}</div></div>
${card("History", history, SR.history.length ? `<button class="st-ghost" data-sr="forget-all">Forget all</button>` : "")}</div>`;
  },
};
// The shield every page in the browser goes through: separate from what search results hide.
function shieldCard(sh) {
  const lv = [["off", "Off"], ["standard", "Standard"], ["strict", "Strict"]];
  const tg = (k, label, hint) => `<div class="st-kv" style="align-items:center"><span>${label}${hint ? `<br><small style="color:var(--text-3)">${hint}</small>` : ""}</span><span class="p-switch ${sh[k] ? "on" : ""}" data-sr="shield-toggle" data-k="${k}"><i></i></span></div>`;
  const sel = (k, label, hint) => `<div class="st-kv" style="align-items:center"><span>${label}<br><small style="color:var(--text-3)">${hint}</small></span><select class="st-select" data-sr="shield-level" data-k="${k}">${opt(lv, sh[k])}</select></div>`;
  return `${tg("malware", "Block malware sites")}${tg("phishing", "Block phishing sites")}
${sel("ads", "Ads", "Strict also hides cookie banners and pop-ups")}${sel("trackers", "Trackers", "Strict also blocks third-party pings and beacons")}
${tg("cosmetic", "Hide ad elements", "Removes empty ad boxes left on the page")}${tg("fingerprint", "Fingerprint noise", "Canvas, WebGL and audio vary per site; applies to new tabs")}`;
}
clicks("search", "sr", async (k, b) => {
  if (k === "shield-toggle") { await saveShield({ [b.dataset.k]: !SR.shield[b.dataset.k] }); PAGES.search.paint(); return; }
  if (k === "open") { await call("search_open"); return; }
  if (k === "toggle") await saveSearch({ [b.dataset.k]: !SR.set[b.dataset.k] });
  if (k === "list") { const l = SR.lists.find(x => x.id === b.dataset.id); SR.lists = await call("se_list_enabled", { id: b.dataset.id, on: !(l && l.enabled) }); if (l && !l.enabled && !l.bundled && !l.updated) { toast("Downloading the list"); await call("se_update_lists"); SR.lists = await call("se_lists"); } }
  if (k === "block") { const site = val('[data-sr="site"]'); if (!site) return; SR.set = await call("se_block_site", { site }); }
  if (k === "unblock") await saveSearch({ blocked_sites: SR.set.blocked_sites.filter(x => x !== b.dataset.id) });
  if (k === "update") { SR.busy = true; PAGES.search.paint(); try { const r = await call("se_update_lists"); const bad = r.filter(x => !x.ok); toast(bad.length ? `${bad.length} list(s) could not be updated: ${bad[0].error}` : "Blocker lists updated"); } finally { SR.busy = false; } SR.lists = await call("se_lists"); }
  if (k === "rules-save") { SR.rules = (pageEl.querySelector('[data-sr="rules"]') || {}).value || ""; await call("se_custom_rules", { rules: SR.rules }); mem.set("seRules", SR.rules); toast("Rules saved"); }
  if (k === "forget") { await call("se_forget", { query: b.dataset.id }); SR.history = SR.history.filter(h => h.query !== b.dataset.id); }
  if (k === "forget-all") { const n = await call("se_forget", { query: null }); SR.history = []; toast(`Forgot ${n} searches`); }
  PAGES.search.paint();
});
pageEl.addEventListener("change", async e => {
  if (V.page !== "search" || !SR.set) return;
  const k = e.target.dataset && e.target.dataset.sr;
  try {
    if (k === "safe") await saveSearch({ safe_search: e.target.value });
    if (k === "theme") await saveSearch({ theme: e.target.value });
    if (k === "lang" && e.target.value.trim()) await saveSearch({ language: e.target.value.trim() });
    if (k === "shield-level") { await saveShield({ [e.target.dataset.k]: e.target.value }); PAGES.search.paint(); }
  } catch (err) { fail(err); }
});

// ---------------------------------------------------------------- Portfolio: holdings at today's price, price alerts
const PF = { book: null, quotes: {}, timer: null };
async function quote(symbol) {
  try { const q = await call("finance_quote", { symbol, range: "1d" }); PF.quotes[symbol] = q ? q.price : null; } catch { PF.quotes[symbol] = null; }
}
async function loadBook() {
  PF.book = await call("finance_book");
  const symbols = [...new Set([...PF.book.holdings, ...PF.book.alerts].map(x => x.symbol))];
  await Promise.all(symbols.map(quote));
  for (const a of PF.book.alerts) {
    const p = PF.quotes[a.symbol];
    if (p == null || a.fired) continue;
    if ((a.above != null && p >= a.above) || (a.below != null && p <= a.below)) {
      PF.book = await call("finance_alert_fired", { id: a.id });
      toast(`${a.symbol} is at ${p}`);
    }
  }
}
const money = n => n == null || isNaN(n) ? "–" : n.toLocaleString(undefined, { maximumFractionDigits: 2 });
PAGES.portfolio = {
  async open() { this.paint(); try { await loadBook(); } catch (err) { fail(err); } this.paint(); clearInterval(PF.timer); PF.timer = setInterval(() => { if (V.page !== "portfolio") { clearInterval(PF.timer); return; } loadBook().then(() => { if (!pageEl.querySelector("input:focus")) this.paint(); }).catch(() => {}); }, 60000); },
  paint() {
    const b = PF.book;
    if (!b) { pageEl.innerHTML = `<div class="page-in">${head("Portfolio", "What you hold, at today's prices.")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    let worth = 0, paid = 0;
    const rows = b.holdings.map(h => { const p = PF.quotes[h.symbol]; const value = p == null ? null : p * h.quantity; if (value != null) { worth += value; paid += h.cost * h.quantity; } const gain = value == null ? null : value - h.cost * h.quantity; return `<tr><td><b>${esc(h.symbol)}</b>${h.note ? `<br><small style="color:var(--text-3)">${esc(h.note)}</small>` : ""}</td><td>${money(h.quantity)}</td><td>${money(h.cost)}</td><td>${money(p)}</td><td>${money(value)}</td><td><span class="st-fit ${gain == null ? "" : gain >= 0 ? "ok" : "no"}">${gain == null ? "–" : (gain >= 0 ? "+" : "") + money(gain)}</span></td><td style="text-align:right"><button class="st-ghost" data-pf="rm-holding" data-id="${esc(h.id)}">Remove</button></td></tr>`; }).join("");
    const alerts = b.alerts.map(a => `<div class="st-pack"><div><b>${esc(a.symbol)} ${a.above != null ? "above " + money(a.above) : ""}${a.above != null && a.below != null ? " or " : ""}${a.below != null ? "below " + money(a.below) : ""}</b><small>Now ${money(PF.quotes[a.symbol])}${a.fired ? " · reached " + ago(a.fired) : " · watching"}</small></div><button class="st-ghost" data-pf="rm-alert" data-id="${esc(a.id)}">Remove</button></div>`).join("");
    pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("Portfolio", "What you hold, at today's prices, with alerts when a price crosses a line. Kept sealed on this computer.")}
<div class="st-stats" style="margin-bottom:16px"><div class="st-stat"><b>${money(worth)}</b><span>Worth now</span></div><div class="st-stat"><b>${money(worth - paid)}</b><span>Gain or loss</span></div><div class="st-stat"><b>${b.holdings.length}</b><span>Holdings</span></div></div>
${card("Holdings", `${rows ? `<div class="st-wrap"><table class="st-table"><thead><tr><th>Symbol</th><th>Quantity</th><th>Paid each</th><th>Price</th><th>Value</th><th>Gain</th><th></th></tr></thead><tbody>${rows}</tbody></table></div>` : empty("Nothing yet. Add what you own below; prices come from the Finance page's sources.")}
<div class="st-row" style="gap:8px;margin-top:12px;flex-wrap:wrap"><input class="st-in" data-pf="sym" placeholder="Symbol (AAPL, BTC-USD)" style="width:170px"><input class="st-in" data-pf="qty" placeholder="Quantity" inputmode="decimal" style="width:110px"><input class="st-in" data-pf="cost" placeholder="Paid each" inputmode="decimal" style="width:110px"><input class="st-in" data-pf="note" placeholder="Note" style="flex:1;min-width:120px"><button class="st-go" data-pf="add-holding">${ico("plus", 15)}Add</button></div>`)}
${card("Price alerts", `${alerts || empty("No alerts.")}<div class="st-row" style="gap:8px;margin-top:12px;flex-wrap:wrap"><input class="st-in" data-pf="asym" placeholder="Symbol" style="width:170px"><input class="st-in" data-pf="above" placeholder="Above" inputmode="decimal" style="width:110px"><input class="st-in" data-pf="below" placeholder="Below" inputmode="decimal" style="width:110px"><button class="st-ghost" data-pf="add-alert">${ico("plus", 15)}Add alert</button></div>`)}</div>`;
  },
};
clicks("portfolio", "pf", async (k, b) => {
  const num = sel => { const v = val(sel); return v === "" ? null : +v.replace(",", "."); };
  if (k === "add-holding") { const symbol = val('[data-pf="sym"]').toUpperCase(); const quantity = num('[data-pf="qty"]'); if (!symbol || !(quantity > 0)) { toast("Enter a symbol and a quantity"); return; } PF.book = await call("finance_holding_save", { holding: { id: "", symbol, quantity, cost: num('[data-pf="cost"]') || 0, note: val('[data-pf="note"]') } }); await quote(symbol); }
  if (k === "rm-holding") PF.book = await call("finance_holding_remove", { id: b.dataset.id });
  if (k === "add-alert") { const symbol = val('[data-pf="asym"]').toUpperCase(); const above = num('[data-pf="above"]'), below = num('[data-pf="below"]'); if (!symbol || (above == null && below == null)) { toast("Enter a symbol and a price"); return; } PF.book = await call("finance_alert_save", { alert: { id: "", symbol, above, below } }); await quote(symbol); }
  if (k === "rm-alert") PF.book = await call("finance_alert_remove", { id: b.dataset.id });
  PAGES.portfolio.paint();
});

// ---------------------------------------------------------------- Extensions: MCP servers, skills, plugins, activity
const EX = { servers: [], history: [], skills: [], presets: [], cat: "all", q: "", draft: null, busy: "", add: mem.get("mcpAddKind", "http") };
async function loadExt() {
  const [c, history, catalog, presets] = await Promise.all([call("connectors_list"), call("connector_history", { id: null, limit: 50 }).catch(() => []), call("extensions_catalog").catch(() => ({ skills: [] })), call("mcp_presets").catch(() => [])]);
  EX.servers = c.servers || []; EX.history = history; EX.skills = (catalog.skills || []).filter(s => !s.builtin); EX.presets = presets || [];
}

// ---- The connector directory: every ready-made connector with its logo; clicking one explains it.
const CONNECTOR_ICONS = mem.get("connectorIcons", {});
const CATEGORY_NAMES = { communication: "Communication", crm: "CRM", data: "Data", design: "Design", development: "Development", files: "Files", finance: "Finance", health: "Health", legal: "Legal", lifestyle: "Lifestyle", productivity: "Productivity", projects: "Projects", research: "Research", sales: "Sales" };
const AUTH_TEXT = { oauth: "Signs in with your account on the service's own page (OAuth). Cascade keeps the sign-in encrypted on this computer.", token: "Uses an access token you paste.", none: "Needs no account: public data only." };
function connectorIcon(p, size = 36) {
  const url = CONNECTOR_ICONS[p.id];
  const letter = esc((p.name || "?")[0].toUpperCase());
  return `<span class="cx-logo" data-cx-icon="${esc(p.id)}" style="width:${size}px;height:${size}px;border-radius:${Math.round(size / 4)}px;display:inline-grid;place-items:center;flex:none;overflow:hidden;background:var(--active);font-weight:600;font-size:${Math.round(size / 2.2)}px">${url ? `<img loading="lazy" decoding="async" src="${esc(url)}" alt="" style="width:100%;height:100%;object-fit:contain">` : letter}</span>`;
}
// Icons come from each service's own site through the app (pages here load no images from the network), once.
const ICON_WANTED = new Set();
function loadIcons(list) {
  if (!B.boot || !B.boot.network || B.boot.network.mode === "Deny") return;
  for (const p of list) {
    if (p.id in CONNECTOR_ICONS || ICON_WANTED.has(p.id)) continue;
    ICON_WANTED.add(p.id);
    call("mcp_preset_icon", { id: p.id }).then((url) => {
      CONNECTOR_ICONS[p.id] = url || null;
      mem.set("connectorIcons", CONNECTOR_ICONS);
      document.querySelectorAll(`[data-cx-icon="${CSS.escape(p.id)}"]`).forEach((el) => { if (url) el.innerHTML = `<img loading="lazy" decoding="async" src="${esc(url)}" alt="" style="width:100%;height:100%;object-fit:contain">`; });
    }).catch(() => {});
  }
}
function directory() {
  const added = new Set(EX.servers.map((s) => s.id));
  const q = EX.q.trim().toLowerCase();
  const list = EX.presets.filter((p) => (EX.cat === "all" || p.category === EX.cat) && (!q || (p.name + " " + p.description).toLowerCase().includes(q)));
  setTimeout(() => loadIcons(list));
  const cats = ["all", ...Object.keys(CATEGORY_NAMES).filter((c) => EX.presets.some((p) => p.category === c))];
  const chips = cats.map((c) => `<button class="p-chip ${EX.cat === c ? "active" : ""}" data-ex="cat" data-id="${c}">${c === "all" ? "All" : CATEGORY_NAMES[c]}</button>`).join("");
  const tiles = list.map((p) => `<button class="st-pack" data-ex="about" data-id="${esc(p.id)}" style="text-align:left;align-items:center;gap:12px;justify-content:flex-start;width:100%">${connectorIcon(p)}<div style="min-width:0"><b>${esc(p.name)}</b>${added.has(p.id) ? ' <span class="st-fit ok">added</span>' : ""}<small style="display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(p.description)}</small></div></button>`).join("");
  return `<div class="st-row" style="gap:8px;flex-wrap:wrap;margin-bottom:10px"><input class="st-in" data-ex-in="cx-q" placeholder="Search connectors" value="${esc(EX.q)}" style="min-width:200px;flex:1"></div><div class="st-pills" style="margin-bottom:12px;flex-wrap:wrap">${chips}</div><div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:8px">${tiles || empty("No connector matches.")}</div>`;
}
// Typing in the connector search repaints the page and puts the caret back where it was.
document.addEventListener("input", (event) => {
  const input = event.target;
  if (!input.matches || !input.matches('[data-ex-in="cx-q"]')) return;
  EX.q = input.value;
  const at = input.selectionStart;
  PAGES.extensions.paint();
  const again = document.querySelector('[data-ex-in="cx-q"]');
  if (again) { again.focus(); again.setSelectionRange(at, at); }
});
function aboutConnector(id) {
  const p = EX.presets.find((x) => x.id === id);
  if (!p) return;
  const added = EX.servers.some((s) => s.id === p.id);
  const address = p.url ? `<code style="word-break:break-all">${esc(p.url)}</code>` : "An address that belongs to your account; paste it when adding.";
  openModal(`<section class="settings" role="dialog" aria-label="${esc(p.name)}" style="width:560px;height:auto"><div class="settings-main"><div class="settings-head"><div class="flex" style="gap:12px;align-items:center">${connectorIcon(p, 44)}<div><h2 style="margin:0">${esc(p.name)}</h2><small class="st-note">${esc(CATEGORY_NAMES[p.category] || p.category)} connector</small></div></div><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body">
<p style="margin-top:0">${esc(p.description)}.</p>
${[["What the assistant gets", "The tools this service offers over MCP; they are listed once it is added (Check tools)."], ["Sign-in", esc(AUTH_TEXT[p.auth] || p.auth)], ["Address", address], ["Your control", "Every call follows your permission mode and network rules, shows under Connector activity, and can be undone where the service allows it."]].map(([label, text]) => `<div style="display:grid;grid-template-columns:150px 1fr;gap:12px;padding:8px 0;border-top:1px solid var(--line-2)"><span class="st-note" style="margin:0">${label}</span><span>${text}</span></div>`).join("")}
${p.url ? "" : `<input class="input mt" id="cxAddress" placeholder="https://…/mcp" style="width:100%">`}
<div class="flex mt" style="justify-content:flex-end;gap:8px"><button class="btn sm" data-close>Close</button>${added ? `<span class="st-fit ok">Added</span>` : `<button class="btn sm primary" id="cxAdd">${ic("plus")}Add ${esc(p.name)}</button>`}</div></div></div></section>`);
  const button = document.getElementById("cxAdd");
  if (button) button.onclick = async () => {
    const address = (document.getElementById("cxAddress") || {}).value || null;
    try {
      button.disabled = true;
      await call("mcp_add_preset", { id: p.id, address });
      if (p.auth === "oauth") await call("mcp_sign_in", { id: p.id }).catch(fail);
      await call("mcp_refresh", { id: p.id }).catch(() => {});
      toast(p.name + " added");
      closeModal();
      await loadExt();
      if (PAGES.extensions) PAGES.extensions.paint();
    } catch (err) { button.disabled = false; fail(err); }
  };
}
PAGES.extensions = {
  async open() { this.paint(); try { await loadExt(); } catch (err) { fail(err); } this.paint(); },
  paint() {
    const servers = EX.servers.map(s => { const t = s.transport || {}; return `<div class="st-pack"><div><b>${esc(s.name)}</b><small>${t.type === "stdio" ? `<code>${esc(t.command)} ${esc((t.args || []).join(" "))}</code>` : `<code>${esc(t.url || "")}</code>`} · ${s.tools.length} tools${s.refreshed ? " · checked " + ago(s.refreshed) : ""}</small></div><div class="st-row" style="gap:8px">${t.type === "http" && t.auth === "oauth" ? `<button class="st-ghost" data-ex="signin" data-id="${esc(s.id)}">Sign in</button><button class="st-ghost" data-ex="signout" data-id="${esc(s.id)}">Sign out</button>` : ""}<button class="st-ghost" data-ex="refresh" data-id="${esc(s.id)}" ${EX.busy === s.id ? "disabled" : ""}>${EX.busy === s.id ? "Checking…" : "Check tools"}</button><button class="st-ghost" data-ex="remove" data-id="${esc(s.id)}">Remove</button></div></div>`; }).join("");
    const add = EX.add === "http" ? `<input class="st-in" data-ex-in="url" placeholder="https://example.com/mcp" style="flex:2;min-width:220px"><select class="st-select" data-ex-in="auth">${opt([["none", "No sign-in"], ["bearer", "Token"], ["oauth", "Sign in (OAuth)"]], "none")}</select>` : `<input class="st-in" data-ex-in="command" placeholder="Command (npx, uvx, a program)" style="flex:1;min-width:180px"><input class="st-in" data-ex-in="args" placeholder="Arguments" style="flex:2;min-width:200px">`;
    const history = EX.history.length ? `<div class="st-wrap" style="max-height:320px"><table class="st-table"><thead><tr><th>When</th><th>Connector</th><th>What</th><th></th></tr></thead><tbody>${EX.history.map(r => `<tr><td style="white-space:nowrap">${ago(r.at)}</td><td>${esc(r.connector)} · ${esc(r.ability)}</td><td>${r.ok ? "" : '<span class="st-fit no">failed</span> '}${esc(r.summary)}</td><td style="text-align:right">${r.undo ? `<button class="st-ghost" data-ex="undo" data-id="${esc(r.id)}">Undo</button>` : ""}</td></tr>`).join("")}</tbody></table></div>` : empty("Nothing yet. What the assistant does through connectors shows up here, with undo where the service allows it.");
    const skills = EX.skills.map(s => `<div class="st-pack"><div><b>${esc(s.name)}</b><small>${esc(s.description || "")}</small></div><button class="st-ghost" data-ex="edit-skill" data-id="${esc(s.name)}">Edit</button></div>`).join("");
    const draft = EX.draft ? `<div class="st-card" style="background:var(--active);margin-top:10px"><input class="st-in" data-ex-in="sk-name" value="${esc(EX.draft.name)}" style="width:100%;margin-bottom:8px"><input class="st-in" data-ex-in="sk-desc" value="${esc(EX.draft.description || "")}" placeholder="When to use it" style="width:100%;margin-bottom:8px"><textarea class="mo-text" data-ex-in="sk-text" style="min-height:200px">${esc(EX.draft.instructions)}</textarea><div class="st-row" style="gap:8px;justify-content:flex-end;margin-top:8px"><button class="st-ghost" data-ex="sk-cancel">Cancel</button><button class="st-go" data-ex="sk-save">${EX.draft.editing ? "Save" : "Create skill"}</button></div></div>` : "";
    pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("Extensions", "MCP servers, your own skills and plugins, and what connectors have done.")}
${card("MCP servers", `${servers || empty("No servers yet. Their tools reach the assistant once added; each call still follows your permission mode.")}
<div class="st-row" style="gap:8px;margin-top:12px;flex-wrap:wrap"><div class="st-seg" style="min-width:170px"><button class="${EX.add === "http" ? "on" : ""}" data-ex="kind" data-id="http">Remote</button><button class="${EX.add === "stdio" ? "on" : ""}" data-ex="kind" data-id="stdio">Local</button></div><input class="st-in" data-ex-in="name" placeholder="Name" style="width:150px">${add}<button class="st-go" data-ex="add">${ico("plus", 15)}Add</button></div>`)}
${card("Connector directory", directory())}
${card("Your skills", `${skills || empty("Describe what you want once, and Cascade writes a skill the assistant follows whenever it fits.")}<div class="st-row" style="gap:8px;margin-top:12px"><input class="st-in" data-ex-in="sk-ask" placeholder="e.g. Review pull requests the way our team does" style="flex:1"><button class="st-ghost" data-ex="sk-draft" ${EX.busy === "draft" ? "disabled" : ""}>${ico("wand", 15)}${EX.busy === "draft" ? "Writing…" : "Write with AI"}</button></div>${draft}`, `<button class="st-ghost" data-ex="import-skill">${ico("upload", 15)}Import skill</button><button class="st-ghost" data-ex="import-plugin">${ico("upload", 15)}Import plugin</button>`)}
${card("Connector activity", history)}</div>`;
  },
};
const inp = k => val(`[data-ex-in="${k}"]`);
clicks("extensions", "ex", async (k, b) => {
  const id = b.dataset.id;
  if (k === "about") { aboutConnector(id); return; }
  if (k === "cat") { EX.cat = id; PAGES.extensions.paint(); return; }
  if (k === "kind") { EX.add = id; mem.set("mcpAddKind", id); }
  if (k === "add") {
    const name = inp("name"); if (!name) { toast("Give the server a name"); return; }
    const sid = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "server";
    const transport = EX.add === "http" ? { type: "http", url: inp("url"), auth: inp("auth") || "none" } : { type: "stdio", command: inp("command"), args: inp("args").split(/\s+/).filter(Boolean), env: [] };
    if (EX.add === "http" ? !transport.url : !transport.command) { toast(EX.add === "http" ? "Enter the server's address" : "Enter the command"); return; }
    await call("mcp_add", { id: sid, name, description: "", transport });
    EX.busy = sid; PAGES.extensions.paint();
    try { await call("mcp_refresh", { id: sid }); } catch (err) { fail(err); } finally { EX.busy = ""; }
  }
  if (k === "refresh") { EX.busy = id; PAGES.extensions.paint(); try { await call("mcp_refresh", { id }); } finally { EX.busy = ""; } }
  if (k === "remove") await call("mcp_remove", { id });
  if (k === "signin") { await call("mcp_sign_in", { id }); toast("Signed in"); }
  if (k === "signout") await call("mcp_sign_out", { id });
  if (k === "undo") toast(await call("connector_undo", { record: id }));
  if (k === "sk-draft") { const request = inp("sk-ask"); if (!request) return; EX.busy = "draft"; PAGES.extensions.paint(); try { EX.draft = await call("skill_draft", { request, model: S.model || null }); } finally { EX.busy = ""; } }
  if (k === "edit-skill") { const s = EX.skills.find(x => x.name === id); if (s) EX.draft = Object.assign({ editing: true }, s); }
  if (k === "sk-cancel") EX.draft = null;
  if (k === "sk-save") {
    const d = Object.assign({}, EX.draft, { name: inp("sk-name"), description: inp("sk-desc"), instructions: (pageEl.querySelector('[data-ex-in="sk-text"]') || {}).value || "" });
    if (d.editing) await call("skill_edit", { name: d.name, instructions: d.instructions, description: d.description, model: S.model || null });
    else { delete d.editing; await call("skill_create", { skill: d, model: S.model || null }); }
    EX.draft = null; toast("Skill saved"); if (B.reloadCommands) B.reloadCommands();
  }
  if (k === "import-skill" || k === "import-plugin") { const [path] = await pick("folder", { title: k === "import-skill" ? "Choose a skill folder" : "Choose a plugin folder" }); if (!path) return; await call(k === "import-skill" ? "import_skill" : "import_plugin", { path }); toast("Imported"); if (B.reloadCommands) B.reloadCommands(); }
  await loadExt(); PAGES.extensions.paint();
});

// ---------------------------------------------------------------- Flows: saved multi-step automations
const FL = { list: [], runs: [], sel: null, text: "", checks: null, busy: false, out: null };
const FLOW_START = { name: "new-flow", description: "", trigger: { kind: "manual" }, nodes: [] };
async function loadFlows() { [FL.list, FL.runs] = await Promise.all([call("list_flows"), call("flow_runs", { limit: 20 }).catch(() => [])]); }
PAGES.flows = {
  async open() { this.paint(); try { await loadFlows(); } catch (err) { fail(err); } this.paint(); },
  paint() {
    const list = FL.list.map(f => `<button class="st-pack" style="width:100%;text-align:left;${FL.sel === f.name ? "outline:2px solid var(--accent)" : ""}" data-fl="pick" data-id="${esc(f.name)}"><div><b>${esc(f.name)}</b><small>${f.error ? `<span class="st-fit no">invalid</span> ${esc(f.error)}` : `${esc(f.description || "")} · ${f.nodes} steps · ${esc(f.trigger)}${f.capabilities.length ? " · " + f.capabilities.join(", ") : ""}`}</small></div></button>`).join("");
    const checks = FL.checks ? FL.checks.map(c => `<div class="st-kv"><span>${esc(c.id)} · ${esc(c.kind)}</span><b>${c.allowed ? '<span class="st-fit ok">allowed</span>' : `<span class="st-fit no">${esc(c.reason || "blocked")}</span>`}</b></div>`).join("") : "";
    const runs = FL.runs.map(r => `<tr><td>${esc(r.flow)}</td><td>${ago(r.started_at)}</td><td>${r.seconds.toFixed(1)} s</td><td><span class="st-fit ${r.ok ? "ok" : "no"}">${r.ok ? "done" : "failed"}</span></td></tr>`).join("");
    pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("Flows", "Multi-step automations: each step runs under your network rules and sandbox, by hand or on a schedule.", `<button class="st-go" data-fl="new">${ico("plus", 16)}New flow</button>`)}
<div class="mo-grid2"><div>${card("Saved flows", list || empty("No flows yet."))}${card("Recent runs", runs ? `<div class="st-wrap"><table class="st-table"><tbody>${runs}</tbody></table></div>` : empty("No runs yet."))}</div>
<div>${FL.sel !== null ? card(FL.sel ? esc(FL.sel) : "New flow", `<textarea class="mo-text" data-fl-in="json" style="min-height:340px" spellcheck="false">${esc(FL.text)}</textarea>${checks ? `<div style="margin-top:10px">${checks}</div>` : ""}${FL.out ? `<div class="mo-log" style="margin-top:10px">${esc(FL.out)}</div>` : ""}
<div class="st-row" style="gap:8px;margin-top:10px;flex-wrap:wrap"><input class="st-in" data-fl-in="input" placeholder="Input for the run (optional)" style="flex:1;min-width:160px"><button class="st-ghost" data-fl="check">Check</button><button class="st-ghost" data-fl="save">Save</button><button class="st-go" data-fl="run" ${FL.busy ? "disabled" : ""}>${FL.busy ? "Running…" : "Run"}</button>${FL.sel ? `<button class="st-ghost" data-fl="delete">Delete</button>` : ""}</div>`) : card("Editor", empty("Pick a flow or make a new one."))}</div></div></div>`;
  },
};
async function saveFlow() { const value = JSON.parse((pageEl.querySelector('[data-fl-in="json"]') || {}).value || "{}"); await call("save_flow", { value }); FL.sel = value.name; FL.text = JSON.stringify(value, null, 2); }
clicks("flows", "fl", async (k, b) => {
  if (k === "new") { FL.sel = ""; FL.text = JSON.stringify(FLOW_START, null, 2); FL.checks = null; FL.out = null; }
  if (k === "pick") { FL.sel = b.dataset.id; FL.checks = null; FL.out = null; try { FL.text = JSON.stringify(await call("load_flow", { name: FL.sel }), null, 2); } catch (err) { FL.text = ""; fail(err); } }
  if (k === "save") { await saveFlow(); toast("Flow saved"); }
  if (k === "check") { await saveFlow(); FL.checks = await call("check_flow", { name: FL.sel }); }
  if (k === "run") { await saveFlow(); FL.busy = true; PAGES.flows.paint(); try { const run = await call("run_flow", { name: FL.sel, input: val('[data-fl-in="input"]') || null }); FL.out = run.nodes.map(n => `${n.ok ? "✓" : n.skipped ? "–" : "✗"} ${n.id} (${n.kind})${n.output && Object.keys(n.output).length ? "\n" + Object.entries(n.output).map(([k, v]) => k + ": " + String(v).slice(0, 2000)).join("\n") : ""}${n.error ? "\n" + n.error : ""}`).join("\n\n"); } finally { FL.busy = false; } }
  if (k === "delete") { await call("delete_flow", { name: FL.sel }); FL.sel = null; }
  await loadFlows(); PAGES.flows.paint();
});

// ---------------------------------------------------------------- Safety: restore points, audit trail, diagnostics
const SF = { tab: mem.get("safetyTab", "restore"), points: [], audit: [], log: [] };
async function loadSafety() {
  if (SF.tab === "restore") SF.points = await call("restore_list");
  if (SF.tab === "audit") SF.audit = await call("audit_read", { limit: 300 });
  if (SF.tab === "log") SF.log = await call("debug_read", { lines: 800 });
}
PAGES.safety = {
  async open() { this.paint(); try { await loadSafety(); } catch (err) { fail(err); } this.paint(); },
  paint() {
    const tab = (id, label) => `<button class="${SF.tab === id ? "on" : ""}" data-sf="tab" data-id="${id}">${label}</button>`;
    let body = "";
    if (SF.tab === "restore") body = SF.points.length ? SF.points.slice().reverse().map(p => `<div class="st-pack"><div><b>${esc(p.label)}</b><small>${when(p.created)} · ${p.files.length} file${p.files.length === 1 ? "" : "s"}${p.restored ? " · restored" : ""}${p.files.length ? " · " + esc(p.files.slice(0, 3).map(f => f.path.split(/[\\/]/).pop()).join(", ")) + (p.files.length > 3 ? "…" : "") : ""}</small></div><div class="st-row" style="gap:8px"><button class="st-ghost" data-sf="restore" data-id="${esc(p.id)}">Restore</button><button class="st-ghost" data-sf="delete" data-id="${esc(p.id)}">Delete</button></div></div>`).join("") : empty("No restore points. Cascade saves one before the assistant changes or deletes files.");
    if (SF.tab === "audit") body = SF.audit.length ? `<div class="st-wrap" style="max-height:560px"><table class="st-table"><thead><tr><th>When</th><th>Who</th><th>Action</th><th>Risk</th><th>Decision</th></tr></thead><tbody>${SF.audit.slice().reverse().map(e => { const a = e.action || {}; return `<tr><td style="white-space:nowrap">${when(e.at)}</td><td>${esc(e.actor)}</td><td><b style="font-weight:550">${esc(String(a.kind || ""))}</b> ${esc(a.tool || "")}<br><small style="color:var(--text-3)">${esc(String(a.target || "").slice(0, 120))}${e.reasons && e.reasons.length ? " · " + esc(e.reasons.join("; ")) : ""}</small></td><td>${esc(String(e.risk))}</td><td>${esc(String(e.decision))}</td></tr>`; }).join("")}</tbody></table></div>` : empty("Nothing recorded yet.");
    if (SF.tab === "log") body = SF.log.length ? `<div class="mo-log">${esc(SF.log.join("\n"))}</div>` : empty("The diagnostics log is empty.");
    const right = SF.tab === "log" ? `<button class="st-ghost" data-sf="copy">Copy</button><button class="st-ghost" data-sf="clear-log">Clear</button>` : SF.tab === "restore" ? "" : `<button class="st-ghost" data-sf="reload">${ico("refresh", 15)}Refresh</button>`;
    pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("Safety", "Undo what the assistant changed, see every action it took and why it was allowed, and read the diagnostics log.")}
<div class="st-row" style="justify-content:space-between;margin-bottom:14px;gap:10px;flex-wrap:wrap"><div class="st-seg" style="min-width:360px">${tab("restore", "Restore points")}${tab("audit", "Audit trail")}${tab("log", "Diagnostics")}</div><div class="st-row" style="gap:8px">${right}</div></div>
<section class="st-card">${body}</section>
<p class="st-note" style="margin-top:14px">Usage statistics and feature switches can be reset here too: <a href="#" data-sf="stats">clear usage statistics</a> · <a href="#" data-sf="features">reset every feature switch</a></p></div>`;
  },
};
clicks("safety", "sf", async (k, b) => {
  const id = b.dataset.id;
  if (k === "tab") { SF.tab = id; mem.set("safetyTab", id); }
  if (k === "restore") { const r = await call("restore_apply", { id }); toast(`Restored ${r.rewritten.length + r.removed.length} file(s); undo point saved`); }
  if (k === "delete") await call("restore_delete", { id });
  if (k === "clear-log") await call("debug_clear");
  if (k === "copy") { navigator.clipboard && navigator.clipboard.writeText(SF.log.join("\n")); toast("Copied"); return; }
  if (k === "stats") { await call("stats_clear"); toast("Usage statistics cleared"); return; }
  if (k === "features") { await call("features_reset"); toast("Feature switches reset to their defaults"); return; }
  await loadSafety(); PAGES.safety.paint();
});

// ---------------------------------------------------------------- Settings ▸ Coding agents and Settings ▸ Sandbox
if (typeof TABS === "object" && typeof VIEWS === "object") {
  const after = (id, entry) => { if (TABS.some(t => t[0] === entry[0])) return; const i = TABS.findIndex(t => t[0] === id); TABS.splice(i < 0 ? TABS.length : i + 1, 0, entry); };
  after("models", ["agents", "Coding agents", "terminal"]);
  after("network", ["sandbox", "Sandbox", "shield"]);
  const repaint = () => { if (typeof renderSettings === "function" && $("#setBody")) renderSettings(); };
  VIEWS.agents = () => {
    if (!B.agents) return `<div class="empty-list">Coding agents are not available.</div>`;
    if (!B.agents.loaded()) B.agents.load().then(() => tab === "agents" && repaint());
    return B.agents.html() + `<div class="sec">Use Cascade in your editor</div>
<p class="hint">Editors that host Agent Client Protocol agents (Zed, and others with ACP support) can run Cascade's agent in their own panel: it uses your model, tools, memory and network rules from here. In Zed, add this to settings.json:</p>
<pre class="rs-pre" style="user-select:all;max-height:none">"agent_servers": {
  "Cascade": { "command": "cascade", "args": ["acp"] }
}</pre>
<p class="hint">Opened in a folder with its own Cascade setup, it uses that folder's models; anywhere else it uses the ones set up here.</p>`;
  };
  const SB = { status: null };
  VIEWS.sandbox = () => {
    if (!SB.status) { call("sandbox_status").then(s => { SB.status = s; tab === "sandbox" && repaint(); }).catch(fail); return `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`; }
    const high = SB.status.high || {}, ok = "Ok" in high;
    const pick = (id, title, text, extra, disabled) => `<button class="mo-level${SB.status.level === id ? " on" : ""}" data-sb="${id}"${disabled ? " disabled" : ""}><b>${title}${SB.status.level === id ? " · in use" : ""}</b><span>${text}</span>${extra ? `<small>${extra}</small>` : ""}</button>`;
    return `<p class="hint" style="margin-top:0">How strongly the assistant's commands are held. Both levels keep your permission mode, network rules and the commands Cascade never runs.</p>
<div class="mo-levels">${pick("high", "High", "The operating system isolates every command: it sees only the workspace and its own home, nothing else of yours, and no network unless you allow it.", ok ? `Here: ${esc(high.Ok)}` : esc(high.Err || ""), !ok)}
${pick("low", "Low", "Cascade checks each command before it runs: no deleting, privilege or network tools, and code given to Python or Node is read for shell escapes, network calls and secret files. Secrets are removed from its environment and files, memory and time are capped. It starts faster and works everywhere, but runs as you.", "")}</div>`;
  };
  document.addEventListener("click", async e => {
    const body = e.target.closest && e.target.closest("#setBody");
    if (!body) return;
    if (tab === "agents" && B.agents) return B.agents.click(e, repaint);
    const b = tab === "sandbox" && e.target.closest("[data-sb]");
    if (b && !b.disabled) { try { SB.status = await call("sandbox_set", { level: b.dataset.sb }); toast(`Sandbox: ${b.dataset.sb === "high" ? "High" : "Low"}`); repaint(); } catch (err) { fail(err); } }
  });
  document.addEventListener("change", e => { if (tab === "agents" && B.agents && e.target.closest && e.target.closest("#setBody")) B.agents.change(e); });
  css.textContent += `
.mo-levels{display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-top:12px}
.mo-level{display:flex;flex-direction:column;gap:6px;text-align:left;padding:14px;border-radius:14px;border:1.5px solid var(--line);background:var(--panel);cursor:pointer}
.mo-level.on{border-color:var(--accent);box-shadow:0 0 0 3px var(--accent-soft)}
.mo-level:disabled{opacity:.55;cursor:default}
.mo-level b{font-size:14px}.mo-level span{font-size:12.5px;color:var(--text-2);line-height:1.5}.mo-level small{font-size:12px;color:var(--text-3)}
@media(max-width:800px){.mo-levels{grid-template-columns:1fr}}`;
}
})();
