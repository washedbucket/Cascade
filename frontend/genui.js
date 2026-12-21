// Generative UI, after Open Intelligent UI: a model can answer with a ```ui block, a JSON tree of components from a
// fixed library (cards, headings, prose, images, galleries, stats, tables, itineraries with stops, suggestions to
// add, a map of places, forms, buttons, tabs, progress and charts), and the chat draws it as an interactive answer.
// What the user changes there (stops removed or added, form choices) is kept with the message and told to the model
// with the next message, so it can continue from the current state. Every string is escaped and only https images
// load, so a reply cannot inject markup or script.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const MAX_NODES = 300, MAX_DEPTH = 6;
const SPECS = new Map();
let dirty = new Set();

document.head.insertAdjacentHTML("beforeend", `<style>
.gu{border:1px solid var(--line);border-radius:16px;background:var(--panel);padding:16px 18px;margin:10px 0;display:grid;gap:12px}
.gu h3,.gu h4{margin:0;color:var(--heading)}.gu h3{font-size:17px}.gu h4{font-size:14px}
.gu p{margin:0;line-height:1.55}
.gu-img{width:100%;border-radius:12px;display:block;aspect-ratio:16/9;object-fit:cover;background:var(--line-2)}
.gu-cap{font-size:11.5px;color:var(--text-3);margin-top:4px}
.gu-gallery{display:grid;grid-template-columns:repeat(auto-fill,minmax(140px,1fr));gap:8px}.gu-gallery img{width:100%;aspect-ratio:4/3;object-fit:cover;border-radius:10px;background:var(--line-2)}
.gu-cols{display:grid;grid-template-columns:repeat(auto-fit,minmax(200px,1fr));gap:12px}
.gu-stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(120px,1fr));gap:10px}
.gu-stat{border:1px solid var(--line-2);border-radius:12px;padding:10px 12px}.gu-stat b{display:block;font-size:20px;color:var(--heading)}.gu-stat span{font-size:11.5px;color:var(--text-3)}
.gu-stat .up{color:var(--green)}.gu-stat .down{color:var(--red)}
.gu table{border-collapse:collapse;width:100%;font-size:13px}.gu th,.gu td{border-bottom:1px solid var(--line-2);padding:6px 8px;text-align:left}.gu th{color:var(--text-3);font-weight:500}
.gu-stop{display:grid;grid-template-columns:28px 1fr auto;gap:10px;align-items:start;padding:10px;border:1px solid var(--line-2);border-radius:12px;cursor:pointer}
.gu-stop.sel{border-color:var(--accent);background:color-mix(in srgb,var(--accent) 8%,transparent)}
.gu-num{width:24px;height:24px;border-radius:50%;background:var(--accent);color:#fff;display:grid;place-items:center;font-size:12px;font-weight:600}
.gu-stop small{display:block;color:var(--text-3)}.gu-stop img{width:100%;max-height:120px;object-fit:cover;border-radius:8px;margin-top:6px}
.gu-sugg{display:flex;gap:10px;align-items:center;justify-content:space-between;border:1px dashed var(--line);border-radius:12px;padding:8px 10px}
.gu-map{width:100%;height:auto;border-radius:12px;background:var(--code-bg);border:1px solid var(--line-2)}.gu-map text{font:11px var(--font);fill:var(--text-2)}
.gu-map .route{fill:none;stroke:var(--accent);stroke-width:2;stroke-dasharray:5 4}.gu-map .pin{fill:var(--accent);stroke:#fff;stroke-width:2}.gu-map .pin.sel{fill:var(--orange,#e0752d)}
.gu-form{display:grid;gap:10px}.gu-field{display:grid;gap:4px}.gu-field>span{font-size:12px;color:var(--text-2)}
.gu-opts{display:flex;flex-wrap:wrap;gap:6px 14px}.gu-opts label{display:flex;gap:6px;align-items:center;cursor:pointer}
.gu-tabs{display:flex;gap:4px;border-bottom:1px solid var(--line-2)}.gu-tabs button{border:0;background:none;padding:6px 10px;color:var(--text-2);cursor:pointer;border-bottom:2px solid transparent}.gu-tabs button.on{color:var(--heading);border-bottom-color:var(--accent)}
.gu-bar{height:8px;border-radius:6px;background:var(--line-2);overflow:hidden}.gu-bar i{display:block;height:100%;background:var(--accent)}
.gu-row{display:flex;flex-wrap:wrap;gap:8px}
@media (prefers-reduced-motion:no-preference){.gu-fade{animation:guIn .35s ease both}@keyframes guIn{from{opacity:0;transform:translateY(4px)}to{opacity:1;transform:none}}}
</style>`);

const s = (v, n = 400) => typeof v === "string" ? v.trim().slice(0, n) : typeof v === "number" && Number.isFinite(v) ? String(v) : "";
const arr = (v, n = 50) => Array.isArray(v) ? v.slice(0, n) : [];
const https = v => { const u = s(v, 2000); return /^https:\/\/[^\s"'<>]+$/i.test(u) ? u : ""; };
const num = v => typeof v === "number" && Number.isFinite(v) ? v : typeof v === "string" && v.trim() !== "" && Number.isFinite(+v) ? +v : null;

function hash(text) {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) { h ^= text.charCodeAt(i); h = Math.imul(h, 16777619); }
  return "g" + (h >>> 0).toString(36);
}

function load(key) {
  try { return JSON.parse(localStorage.getItem("cascade.genui." + key) || "null") || { removed: [], added: [], selected: null, values: {}, tab: {} }; } catch (_) { return { removed: [], added: [], selected: null, values: {}, tab: {} }; }
}
function save(key, st) {
  try { localStorage.setItem("cascade.genui." + key, JSON.stringify(st)); } catch (_) {}
}

document.addEventListener("error", e => {
  const how = e.target?.dataset?.broken;
  if (how) (how === "figure" ? e.target.closest("figure") : e.target)?.remove();
}, true);

// Draws one node; `ctx` carries the block key, its state and a node budget.
function node(n, ctx, depth) {
  if (!n || typeof n !== "object" || depth > MAX_DEPTH || ctx.left-- <= 0) return "";
  const kids = list => arr(list, 40).map(c => node(c, ctx, depth + 1)).join("");
  switch (n.type) {
    case "card": return `<div class="gu-fade" style="display:grid;gap:10px">${n.title ? `<h4>${esc(s(n.title, 160))}</h4>` : ""}${kids(n.children)}</div>`;
    case "heading": return (n.level === 1 || !n.level) ? `<h3>${esc(s(n.text, 200))}</h3>` : `<h4>${esc(s(n.text, 200))}</h4>`;
    case "text": return `<p>${esc(s(n.text, 4000))}</p>`;
    case "image": { const src = https(n.src); return src ? `<figure style="margin:0"><img class="gu-img" src="${esc(src)}" alt="${esc(s(n.alt, 200))}" loading="lazy" referrerpolicy="no-referrer" data-broken="figure">${n.caption ? `<div class="gu-cap">${esc(s(n.caption, 200))}</div>` : ""}</figure>` : ""; }
    case "gallery": return `<div class="gu-gallery">${arr(n.images, 12).map(i => https(i && i.src)).filter(Boolean).map((src, i) => `<img src="${esc(src)}" alt="${esc(s(n.images[i] && n.images[i].alt, 120))}" loading="lazy" referrerpolicy="no-referrer" data-broken="self">`).join("")}</div>`;
    case "columns": return `<div class="gu-cols">${kids(n.children)}</div>`;
    case "list": { const tag = n.ordered ? "ol" : "ul"; return `<${tag} style="margin:0;padding-left:20px">${arr(n.items, 40).map(i => `<li>${esc(s(i, 300))}</li>`).join("")}</${tag}>`; }
    case "stats": return `<div class="gu-stats">${arr(n.items, 8).map(i => { const d = s(i && i.delta, 20); const cls = /^[-−]/.test(d) ? "down" : d ? "up" : ""; return `<div class="gu-stat"><span>${esc(s(i && i.label, 60))}</span><b>${esc(s(i && i.value, 30))}</b>${d ? `<span class="${cls}">${esc(d)}</span>` : ""}</div>`; }).join("")}</div>`;
    case "table": { const cols = arr(n.columns, 12).map(c => s(c, 60)); return `<div style="overflow:auto"><table><thead><tr>${cols.map(c => `<th>${esc(c)}</th>`).join("")}</tr></thead><tbody>${arr(n.rows, 100).map(r => `<tr>${arr(r, 12).map(v => `<td>${esc(s(v, 200))}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`; }
    case "progress": { const v = Math.max(0, Math.min(1, num(n.value) ?? 0)); return `<div style="display:grid;gap:4px"><span style="font-size:12px;color:var(--text-2)">${esc(s(n.label, 80))} · ${Math.round(v * 100)}%</span><div class="gu-bar"><i style="width:${(v * 100).toFixed(1)}%"></i></div></div>`; }
    case "itinerary": return itinerary(n, ctx);
    case "suggestions": return suggestions(n, ctx);
    case "map": return map(arr(n.places, 40).map(p => ({ id: s(p && (p.id || p.name), 80), name: s(p && p.name, 80), lat: num(p && p.lat), lon: num(p && p.lon) })), ctx, !!n.route);
    case "form": return form(n, ctx);
    case "buttons": return `<div class="gu-row">${arr(n.items, 6).map(b => `<button class="btn" data-gu-say="${esc(s(b && b.message, 600) || s(b && b.label, 80))}">${esc(s(b && b.label, 60))}</button>`).join("")}</div>`;
    case "tabs": { const tabs = arr(n.tabs, 6), id = s(n.id, 40) || "tabs" + depth, on = Math.min(ctx.state.tab[id] || 0, Math.max(0, tabs.length - 1)); return `<div><div class="gu-tabs">${tabs.map((t, i) => `<button class="${i === on ? "on" : ""}" data-gu-tab="${esc(id)}" data-i="${i}">${esc(s(t && t.label, 40))}</button>`).join("")}</div><div style="padding-top:10px;display:grid;gap:10px">${tabs[on] ? kids(tabs[on].children) : ""}</div></div>`; }
    case "chart": { const C = window.CascadeCharts; const spec = C && C.parseChart(JSON.stringify(n)); return spec ? `<div class="sc" style="margin:0"><div class="sc-head"><b>${esc(spec.title)}</b></div>${C.chartSvg(spec)}</div>` : ""; }
    case "divider": return `<hr style="border:0;border-top:1px solid var(--line-2);margin:0">`;
    default: return "";
  }
}

function stopsOf(n, ctx) {
  const base = arr(n.items || n.stops, 30).map((i, k) => ({ id: s(i && (i.id || i.title), 80) || "s" + k, title: s(i && i.title, 120), time: s(i && i.time, 40), detail: s(i && i.detail, 500), place: s(i && i.place, 120), image: https(i && i.image), lat: num(i && i.lat), lon: num(i && i.lon) }));
  const added = ctx.state.added.map(a => ({ ...a, added: true }));
  return base.concat(added).filter(x => x.title && !ctx.state.removed.includes(x.id));
}

function itinerary(n, ctx) {
  const stops = stopsOf(n, ctx);
  ctx.stops = stops;
  const sel = ctx.state.selected;
  const items = stops.map((x, i) => `<div class="gu-stop gu-fade ${sel === x.id ? "sel" : ""}" data-gu-sel="${esc(x.id)}" tabindex="0">
<span class="gu-num">${i + 1}</span><div><b>${esc(x.title)}</b>${x.time || x.place ? `<small>${esc([x.time, x.place].filter(Boolean).join(" · "))}</small>` : ""}${x.detail ? `<div style="font-size:13px;margin-top:4px">${esc(x.detail)}</div>` : ""}${x.image ? `<img src="${esc(x.image)}" alt="" loading="lazy" referrerpolicy="no-referrer" data-broken="self">` : ""}</div>
<button class="icon-btn" data-gu-remove="${esc(x.id)}" title="Remove from the plan">${ic("x")}</button></div>`).join("");
  const removed = ctx.state.removed.length ? `<button class="btn" data-gu-restore style="justify-self:start">Restore ${ctx.state.removed.length} removed</button>` : "";
  const pins = stops.filter(x => x.lat != null && x.lon != null);
  return `${n.title ? `<h4>${esc(s(n.title, 120))}</h4>` : ""}${pins.length >= 2 ? map(pins.map(p => ({ id: p.id, name: p.title, lat: p.lat, lon: p.lon })), ctx, true) : ""}<div style="display:grid;gap:8px">${items || `<div class="hint">No stops left.</div>`}${removed}</div>`;
}

function suggestions(n, ctx) {
  const taken = new Set(ctx.state.added.map(a => a.id));
  const items = arr(n.items, 12).map((i, k) => ({ id: s(i && (i.id || i.title), 80) || "x" + k, title: s(i && i.title, 120), detail: s(i && i.detail, 300), time: s(i && i.time, 40), place: s(i && i.place, 120), image: https(i && i.image), lat: num(i && i.lat), lon: num(i && i.lon) })).filter(i => i.title);
  ctx.suggestions = items;
  return `${n.title ? `<h4>${esc(s(n.title, 120))}</h4>` : ""}${items.map(i => `<div class="gu-sugg"><div><b>${esc(i.title)}</b>${i.detail ? `<div style="font-size:12.5px;color:var(--text-2)">${esc(i.detail)}</div>` : ""}</div>${taken.has(i.id) ? `<span class="hint" style="margin:0">Added</span>` : `<button class="btn" data-gu-add="${esc(i.id)}">+ Add</button>`}</div>`).join("")}`;
}

// Places drawn on a flat projection fitted to their bounds, with an OpenStreetMap link; nothing is fetched.
function map(places, ctx, route) {
  const pts = places.filter(p => p.lat != null && p.lon != null && Math.abs(p.lat) <= 90 && Math.abs(p.lon) <= 180);
  if (!pts.length) return "";
  const W = 640, H = 300, pad = 34;
  const lats = pts.map(p => p.lat), lons = pts.map(p => p.lon);
  let [la0, la1, lo0, lo1] = [Math.min(...lats), Math.max(...lats), Math.min(...lons), Math.max(...lons)];
  if (la1 - la0 < 0.01) { la0 -= 0.01; la1 += 0.01; }
  if (lo1 - lo0 < 0.01) { lo0 -= 0.01; lo1 += 0.01; }
  const k = Math.cos((la0 + la1) / 2 * Math.PI / 180), sx = (W - pad * 2) / ((lo1 - lo0) * k), sy = (H - pad * 2) / (la1 - la0), sc = Math.min(sx, sy);
  const ox = (W - (lo1 - lo0) * k * sc) / 2, oy = (H - (la1 - la0) * sc) / 2;
  const xy = p => [ox + (p.lon - lo0) * k * sc, H - oy - (p.lat - la0) * sc];
  const line = route && pts.length > 1 ? `<polyline class="route" points="${pts.map(p => xy(p).map(v => v.toFixed(1)).join(",")).join(" ")}"/>` : "";
  const sel = ctx.state.selected;
  const dots = pts.map((p, i) => { const [x, y] = xy(p); return `<g data-gu-sel="${esc(p.id)}" style="cursor:pointer"><circle class="pin ${sel === p.id ? "sel" : ""}" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="7"/><text x="${(x + 10).toFixed(1)}" y="${(y + 4).toFixed(1)}">${route ? i + 1 + ". " : ""}${esc(p.name.slice(0, 28))}</text></g>`; }).join("");
  const c = pts.find(p => p.id === sel) || pts[0];
  return `<div><svg class="gu-map" viewBox="0 0 ${W} ${H}" role="img" aria-label="Map of ${pts.length} places">${line}${dots}</svg><a class="gu-cap" href="https://www.openstreetmap.org/?mlat=${c.lat}&mlon=${c.lon}#map=14/${c.lat}/${c.lon}" target="_blank" rel="noopener noreferrer">Open in OpenStreetMap</a></div>`;
}

function form(n, ctx) {
  const id = s(n.id, 40) || "form";
  const values = ctx.state.values[id] || {};
  const fields = arr(n.fields, 12).map(f => {
    const name = s(f && f.name, 40), label = s(f && f.label, 80) || name, kind = s(f && f.kind, 12) || "text", opts = arr(f && f.options, 12).map(o => s(o, 60));
    if (!name) return "";
    const v = values[name];
    const field = name => `data-gu-field="${esc(name)}"`;
    let input;
    if (kind === "radio" || kind === "checkbox") input = `<div class="gu-opts">${opts.map(o => `<label><input type="${kind}" name="${esc(id + "." + name)}" value="${esc(o)}" ${field(name)} ${(Array.isArray(v) ? v.includes(o) : v === o) ? "checked" : ""}>${esc(o)}</label>`).join("")}</div>`;
    else if (kind === "select") input = `<select class="input" ${field(name)}>${opts.map(o => `<option ${v === o ? "selected" : ""}>${esc(o)}</option>`).join("")}</select>`;
    else if (kind === "range") { const lo = num(f.min) ?? 0, hi = num(f.max) ?? 10; input = `<input type="range" min="${lo}" max="${hi}" value="${esc(String(v ?? num(f.value) ?? lo))}" ${field(name)}>`; }
    else input = `<input class="input" ${field(name)} value="${esc(String(v ?? ""))}" placeholder="${esc(s(f.placeholder, 80))}">`;
    return `<label class="gu-field"><span>${esc(label)}</span>${input}</label>`;
  }).join("");
  return `<div class="gu-form" data-gu-form="${esc(id)}">${n.title ? `<h4>${esc(s(n.title, 120))}</h4>` : ""}${fields}<button class="btn primary" data-gu-submit="${esc(id)}" style="justify-self:start">${esc(s(n.submit, 40) || "Send")}</button></div>`;
}

function render(key) {
  const spec = SPECS.get(key);
  const ctx = { key, state: load(key), left: MAX_NODES };
  return `<div class="gu" data-gu="${key}">${node(spec, ctx, 0)}</div>`;
}

const baseFmt = window.fmt;
window.fmt = function (t) {
  const value = String(t || "");
  if (!/```ui\b/.test(value)) return baseFmt(value);
  const parts = value.split(/```/);
  let out = "", plain = "";
  const flush = () => { if (plain) out += baseFmt(plain); plain = ""; };
  parts.forEach((part, i) => {
    if (i % 2 === 1) {
      const nl = part.indexOf("\n"), lang = (nl > 0 ? part.slice(0, nl) : part).trim().toLowerCase();
      if (lang === "ui") {
        const src = nl >= 0 ? part.slice(nl + 1) : "";
        let spec = null;
        try { spec = JSON.parse(src); } catch (_) {}
        if (spec && typeof spec === "object") {
          const key = hash(src);
          SPECS.set(key, spec);
          flush(); out += render(key); return;
        }
        // Still streaming: show a quiet placeholder rather than half a JSON tree.
        if (i === parts.length - 1) { flush(); out += `<div class="gu"><div class="hint" style="margin:0">Building the answer…</div></div>`; return; }
      }
      plain += "```" + part + "```";
    } else plain += part;
  });
  flush();
  return out;
};

function repaint(box) {
  const key = box.dataset.gu;
  box.outerHTML = render(key);
}

function say(message) {
  if (S.typing) { toast("Wait for the current reply to finish"); return; }
  input.value = message; autoGrow(); send();
}

// The state the user changed since the last message, as one line the model reads before the new message.
//
// A picture that fails to load is removed by one document-level `error` listener reading `data-broken`; inline `onerror` attributes do not run under the content policy.
function stateNote() {
  const lines = [];
  dirty.forEach(key => {
    const spec = SPECS.get(key);
    if (!spec) return;
    const st = load(key), ctx = { key, state: st, left: MAX_NODES };
    node(spec, ctx, 0);
    const bits = [];
    if (ctx.stops) bits.push("plan now: " + ctx.stops.map((x, i) => `${i + 1}. ${x.title}`).join("; "));
    if (st.removed.length) bits.push("removed: " + st.removed.join(", "));
    if (st.selected) bits.push("selected: " + st.selected);
    if (bits.length) lines.push(bits.join(" | "));
  });
  dirty = new Set();
  return lines.length ? `[What I changed in your last interactive answer: ${lines.join(" || ")}]\n` : "";
}

const baseSend = window.send;
window.send = function () {
  if (dirty.size && !S.typing && input.value.trim() && !input.value.trim().startsWith("/")) input.value = stateNote() + input.value;
  return baseSend.apply(this, arguments);
};

function readForm(box, id) {
  const out = {};
  box.querySelectorAll(`[data-gu-form="${CSS.escape(id)}"] [data-gu-field]`).forEach(el => {
    const name = el.dataset.guField;
    if (el.type === "checkbox") { out[name] = out[name] || []; if (el.checked) out[name].push(el.value); }
    else if (el.type === "radio") { if (el.checked) out[name] = el.value; }
    else out[name] = el.value;
  });
  return out;
}

$("#messages").addEventListener("click", e => {
  const box = e.target.closest("[data-gu]");
  if (!box) return;
  const key = box.dataset.gu, st = load(key);
  const t = e.target.closest("[data-gu-say],[data-gu-remove],[data-gu-restore],[data-gu-add],[data-gu-sel],[data-gu-tab],[data-gu-submit]");
  if (!t) return;
  if (t.dataset.guSay) { say(t.dataset.guSay); return; }
  if (t.dataset.guSubmit) {
    const values = readForm(box, t.dataset.guSubmit);
    st.values[t.dataset.guSubmit] = values; save(key, st);
    const text = Object.entries(values).map(([k, v]) => `${k}: ${Array.isArray(v) ? v.join(", ") || "none" : v}`).join("; ");
    say(`My choices — ${text}`);
    return;
  }
  e.stopPropagation();
  if (t.dataset.guRemove) { st.removed.push(t.dataset.guRemove); if (st.selected === t.dataset.guRemove) st.selected = null; }
  else if ("guRestore" in t.dataset) st.removed = [];
  else if (t.dataset.guAdd) {
    const ctx = { key, state: st, left: MAX_NODES };
    node(SPECS.get(key), ctx, 0);
    const pick = (ctx.suggestions || []).find(x => x.id === t.dataset.guAdd);
    if (pick && !st.added.some(a => a.id === pick.id)) st.added.push(pick);
    st.removed = st.removed.filter(r => r !== t.dataset.guAdd);
  } else if (t.dataset.guTab) st.tab[t.dataset.guTab] = +t.dataset.i;
  else if (t.dataset.guSel) st.selected = st.selected === t.dataset.guSel ? null : t.dataset.guSel;
  save(key, st);
  if (t.dataset.guRemove || t.dataset.guAdd || "guRestore" in t.dataset) dirty.add(key);
  repaint(box);
});

$("#messages").addEventListener("change", e => {
  const field = e.target.closest("[data-gu-field]"), box = e.target.closest("[data-gu]");
  if (!field || !box) return;
  const form = field.closest("[data-gu-form]");
  const key = box.dataset.gu, st = load(key);
  st.values[form.dataset.guForm] = readForm(box, form.dataset.guForm);
  save(key, st);
});
})();
