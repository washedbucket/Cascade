// Charts and diagrams in normal chat: ```chart and ```diagram blocks a model writes are drawn as
// SVG right in the message (line, area, bar, pie, donut and scatter charts; small flow diagrams).
// Everything is built from the parsed JSON with escaped text, so a reply cannot inject markup.

(() => {
const PALETTE = ["#3b82f6", "#22a06b", "#e0752d", "#8b6cf0", "#e5534b", "#2fa9c4", "#c9a227", "#d0569a"];
const TYPES = new Set(["line", "bar", "area", "pie", "donut", "scatter"]);
const W = 640, H = 300, PAD = { l: 52, r: 16, t: 14, b: 38 };
const num = v => typeof v === "number" && Number.isFinite(v);
const str = v => typeof v === "string" ? v.trim().slice(0, 120) : typeof v === "number" ? String(v) : "";

document.head.insertAdjacentHTML("beforeend", `<style>
.sc{border:1px solid var(--line);border-radius:14px;background:var(--panel);padding:12px 14px 10px;margin:10px 0}
.sc-head{display:flex;align-items:center;gap:8px;margin-bottom:6px}.sc-head b{flex:1;font-weight:600;color:var(--heading)}
.sc>svg{width:100%;height:auto;display:block;overflow:visible}.sc text{font:11px var(--font);fill:var(--text-3)}
.sc .grid{stroke:var(--line-2)}.sc .axis{stroke:var(--line)}.sc .pt:hover{r:5}.sc .bar:hover,.sc .slice:hover{opacity:.82}
.sc-legend{display:flex;flex-wrap:wrap;gap:4px 14px;margin-top:6px;font-size:11.5px;color:var(--text-2)}.sc-legend i{display:inline-block;width:9px;height:9px;border-radius:3px;margin-right:5px;vertical-align:-1px}
.sc .node rect{fill:var(--code-bg);stroke:var(--line)}.sc .node text{fill:var(--text);font-size:12px}.sc .edge{fill:none;stroke:var(--text-3);stroke-width:1.4}.sc .elabel{font-size:10.5px}
</style>`);

function parseChart(src) {
  let v;
  try { v = JSON.parse(src); } catch { return null; }
  if (!v || typeof v !== "object") return null;
  const type = TYPES.has(v.type) ? v.type : "bar";
  const series = (Array.isArray(v.series) ? v.series : []).slice(0, 6).map((s, i) => ({
    name: str(s && s.name) || `Series ${i + 1}`,
    data: (Array.isArray(s && s.data) ? s.data : []).slice(0, 500).map(d => type === "scatter" ? (Array.isArray(d) && num(d[0]) && num(d[1]) ? [d[0], d[1]] : null) : num(d) ? d : null)
  })).filter(s => s.data.some(d => d != null));
  if (!series.length) return null;
  const x = (Array.isArray(v.x) ? v.x : Array.isArray(v.labels) ? v.labels : []).slice(0, 500).map(str);
  return { type, title: str(v.title) || "Chart", unit: str(v.unit), x, series };
}

const fmtNum = n => Math.abs(n) >= 1e9 ? (n / 1e9).toFixed(1) + "B" : Math.abs(n) >= 1e6 ? (n / 1e6).toFixed(1) + "M" : Math.abs(n) >= 1e4 ? (n / 1e3).toFixed(0) + "k" : Number.isInteger(n) ? String(n) : n.toFixed(Math.abs(n) < 1 ? 3 : 1);

function niceScale(min, max) {
  if (min === max) { min -= 1; max += 1; }
  const step0 = (max - min) / 5, mag = 10 ** Math.floor(Math.log10(step0)), step = [1, 2, 2.5, 5, 10].map(m => m * mag).find(s => s >= step0) || step0;
  const lo = Math.floor(min / step) * step, hi = Math.ceil(max / step) * step;
  const ticks = [];
  for (let t = lo; t <= hi + step / 2; t += step) ticks.push(+t.toFixed(10));
  return { lo, hi, ticks };
}

function legend(spec) {
  if (spec.series.length < 2 && spec.type !== "pie" && spec.type !== "donut") return "";
  const items = spec.type === "pie" || spec.type === "donut" ? spec.series[0].data.map((_, i) => spec.x[i] || `#${i + 1}`) : spec.series.map(s => s.name);
  return `<div class="sc-legend">${items.map((n, i) => `<span><i style="background:${PALETTE[i % PALETTE.length]}"></i>${esc(n)}</span>`).join("")}</div>`;
}

function pie(spec) {
  const data = spec.series[0].data.map(d => Math.max(0, d || 0)), total = data.reduce((a, b) => a + b, 0) || 1;
  const cx = W / 2, cy = H / 2, r = H / 2 - 16, inner = spec.type === "donut" ? r * 0.58 : 0;
  let angle = -Math.PI / 2, out = "";
  data.forEach((d, i) => {
    const a = d / total * Math.PI * 2, end = angle + a, large = a > Math.PI ? 1 : 0;
    const p = (rad, ang) => `${(cx + rad * Math.cos(ang)).toFixed(2)},${(cy + rad * Math.sin(ang)).toFixed(2)}`;
    const path = a >= Math.PI * 2 - 1e-6
      ? `M${p(r, 0)}A${r},${r} 0 1 1 ${p(r, Math.PI)}A${r},${r} 0 1 1 ${p(r, 0)}` + (inner ? `M${p(inner, 0)}A${inner},${inner} 0 1 0 ${p(inner, Math.PI)}A${inner},${inner} 0 1 0 ${p(inner, 0)}` : "")
      : inner ? `M${p(r, angle)}A${r},${r} 0 ${large} 1 ${p(r, end)}L${p(inner, end)}A${inner},${inner} 0 ${large} 0 ${p(inner, angle)}Z` : `M${cx},${cy}L${p(r, angle)}A${r},${r} 0 ${large} 1 ${p(r, end)}Z`;
    out += `<path class="slice" fill-rule="evenodd" d="${path}" fill="${PALETTE[i % PALETTE.length]}"><title>${esc(spec.x[i] || `#${i + 1}`)}: ${esc(fmtNum(d))}${esc(spec.unit ? " " + spec.unit : "")} (${(d / total * 100).toFixed(1)}%)</title></path>`;
    if (a > 0.35) out += `<text x="${(cx + (inner ? (r + inner) / 2 : r * 0.62) * Math.cos(angle + a / 2)).toFixed(1)}" y="${(cy + (inner ? (r + inner) / 2 : r * 0.62) * Math.sin(angle + a / 2) + 4).toFixed(1)}" text-anchor="middle" style="fill:#fff;font-weight:600">${(d / total * 100).toFixed(0)}%</text>`;
    angle = end;
  });
  if (inner) out += `<text x="${cx}" y="${cy + 5}" text-anchor="middle" style="font-size:15px;font-weight:600;fill:var(--text)">${esc(fmtNum(total))}${esc(spec.unit ? " " + spec.unit : "")}</text>`;
  return out;
}

function cartesian(spec) {
  const scatter = spec.type === "scatter";
  const ys = spec.series.flatMap(s => s.data.filter(d => d != null).map(d => scatter ? d[1] : d));
  const yMin = spec.type === "bar" || spec.type === "area" ? Math.min(0, ...ys) : Math.min(...ys);
  const ys2 = niceScale(yMin, Math.max(...ys));
  const iw = W - PAD.l - PAD.r, ih = H - PAD.t - PAD.b;
  const Y = v => PAD.t + ih - (v - ys2.lo) / (ys2.hi - ys2.lo) * ih;
  let out = ys2.ticks.map(t => `<line class="grid" x1="${PAD.l}" x2="${W - PAD.r}" y1="${Y(t).toFixed(1)}" y2="${Y(t).toFixed(1)}"/><text x="${PAD.l - 8}" y="${(Y(t) + 4).toFixed(1)}" text-anchor="end">${esc(fmtNum(t))}</text>`).join("");
  out += `<line class="axis" x1="${PAD.l}" x2="${W - PAD.r}" y1="${Y(Math.max(ys2.lo, Math.min(0, ys2.hi))).toFixed(1)}" y2="${Y(Math.max(ys2.lo, Math.min(0, ys2.hi))).toFixed(1)}"/>`;
  const unit = spec.unit ? " " + spec.unit : "";
  if (scatter) {
    const xs = spec.series.flatMap(s => s.data.filter(Boolean).map(d => d[0])), xs2 = niceScale(Math.min(...xs), Math.max(...xs));
    const X = v => PAD.l + (v - xs2.lo) / (xs2.hi - xs2.lo) * iw;
    out += xs2.ticks.map(t => `<text x="${X(t).toFixed(1)}" y="${H - PAD.b + 16}" text-anchor="middle">${esc(fmtNum(t))}</text>`).join("");
    spec.series.forEach((s, si) => s.data.forEach(d => { if (d) out += `<circle class="pt" cx="${X(d[0]).toFixed(1)}" cy="${Y(d[1]).toFixed(1)}" r="3.5" fill="${PALETTE[si % PALETTE.length]}" fill-opacity=".8"><title>${esc(s.name)}: ${esc(fmtNum(d[0]))}, ${esc(fmtNum(d[1]))}${esc(unit)}</title></circle>`; }));
    return out;
  }
  const n = Math.max(spec.x.length, ...spec.series.map(s => s.data.length));
  const band = iw / Math.max(1, n), X = i => PAD.l + band * (i + 0.5);
  const every = Math.ceil(n / Math.max(1, Math.floor(iw / 64)));
  for (let i = 0; i < n; i += every) out += `<text x="${X(i).toFixed(1)}" y="${H - PAD.b + 16}" text-anchor="middle">${esc((spec.x[i] || String(i + 1)).slice(0, 14))}</text>`;
  if (spec.type === "bar") {
    const k = spec.series.length, bw = Math.min(42, band * 0.78 / k);
    spec.series.forEach((s, si) => s.data.forEach((d, i) => {
      if (d == null) return;
      const x = X(i) - bw * k / 2 + si * bw, y0 = Y(Math.max(ys2.lo, 0)), y = Y(d);
      out += `<rect class="bar" x="${x.toFixed(1)}" y="${Math.min(y, y0).toFixed(1)}" width="${Math.max(1, bw - 2).toFixed(1)}" height="${Math.abs(y0 - y).toFixed(1)}" rx="3" fill="${PALETTE[si % PALETTE.length]}"><title>${esc(s.name)} · ${esc(spec.x[i] || String(i + 1))}: ${esc(fmtNum(d))}${esc(unit)}</title></rect>`;
    }));
    return out;
  }
  spec.series.forEach((s, si) => {
    const color = PALETTE[si % PALETTE.length], pts = s.data.map((d, i) => d == null ? null : [X(i), Y(d), d, i]).filter(Boolean);
    if (!pts.length) return;
    const line = pts.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)},${p[1].toFixed(1)}`).join("");
    if (spec.type === "area") out += `<path d="${line}L${pts[pts.length - 1][0].toFixed(1)},${Y(Math.max(ys2.lo, 0)).toFixed(1)}L${pts[0][0].toFixed(1)},${Y(Math.max(ys2.lo, 0)).toFixed(1)}Z" fill="${color}" fill-opacity=".16"/>`;
    out += `<path d="${line}" fill="none" stroke="${color}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>`;
    out += pts.map(p => `<circle class="pt" cx="${p[0].toFixed(1)}" cy="${p[1].toFixed(1)}" r="${pts.length > 60 ? 1.5 : 3}" fill="${color}"><title>${esc(s.name)} · ${esc(spec.x[p[3]] || String(p[3] + 1))}: ${esc(fmtNum(p[2]))}${esc(unit)}</title></circle>`).join("");
  });
  return out;
}

function chartSvg(spec) {
  const body = spec.type === "pie" || spec.type === "donut" ? pie(spec) : cartesian(spec);
  return `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(spec.title)}" xmlns="http://www.w3.org/2000/svg">${body}</svg>`;
}

function parseDiagram(src) {
  let v;
  try { v = JSON.parse(src); } catch { return null; }
  if (!v || typeof v !== "object") return null;
  const nodes = (Array.isArray(v.nodes) ? v.nodes : []).slice(0, 24).map(n => ({ id: str(n && n.id), label: str(n && (n.label || n.id)) })).filter(n => n.id);
  const ids = new Set(nodes.map(n => n.id));
  const edges = (Array.isArray(v.edges) ? v.edges : []).slice(0, 60).map(e => ({ from: str(e && e.from), to: str(e && e.to), label: str(e && e.label) })).filter(e => ids.has(e.from) && ids.has(e.to) && e.from !== e.to);
  return nodes.length ? { title: str(v.title) || "Diagram", nodes, edges } : null;
}

// Layered layout: each node sits one column right of its deepest predecessor (cycles are cut).
function diagramSvg(spec) {
  const depth = new Map(spec.nodes.map(n => [n.id, 0]));
  for (let pass = 0; pass < spec.nodes.length; pass++) {
    let moved = false;
    for (const e of spec.edges) if (depth.get(e.to) < depth.get(e.from) + 1 && depth.get(e.from) + 1 < spec.nodes.length) { depth.set(e.to, depth.get(e.from) + 1); moved = true; }
    if (!moved) break;
  }
  const cols = [];
  spec.nodes.forEach(n => { const d = depth.get(n.id); (cols[d] = cols[d] || []).push(n); });
  const nw = 132, nh = 38, gx = 64, gy = 22;
  const width = cols.length * nw + (cols.length - 1) * gx + 8, rows = Math.max(...cols.map(c => c.length)), height = rows * nh + (rows - 1) * gy + 8;
  const pos = new Map();
  cols.forEach((col, ci) => col.forEach((n, ri) => pos.set(n.id, { x: 4 + ci * (nw + gx), y: 4 + (height - 8 - (col.length * nh + (col.length - 1) * gy)) / 2 + ri * (nh + gy) })));
  let out = `<defs><marker id="scArrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0L10,5L0,10z" style="fill:var(--text-3)"/></marker></defs>`;
  for (const e of spec.edges) {
    const a = pos.get(e.from), b = pos.get(e.to), back = b.x <= a.x;
    const x1 = back ? a.x + nw / 2 : a.x + nw, y1 = back ? a.y + nh : a.y + nh / 2, x2 = back ? b.x + nw / 2 : b.x, y2 = back ? b.y + nh : b.y + nh / 2;
    const d = back ? `M${x1},${y1}C${x1},${y1 + 40} ${x2},${y2 + 40} ${x2},${y2 + 2}` : `M${x1},${y1}C${x1 + gx / 2},${y1} ${x2 - gx / 2},${y2} ${x2 - 2},${y2}`;
    out += `<path class="edge" d="${d}" marker-end="url(#scArrow)"/>`;
    if (e.label) out += `<text class="elabel" x="${((x1 + x2) / 2).toFixed(1)}" y="${((y1 + y2) / 2 - 5).toFixed(1)}" text-anchor="middle">${esc(e.label.slice(0, 24))}</text>`;
  }
  for (const n of spec.nodes) {
    const p = pos.get(n.id), label = n.label.length > 18 ? n.label.slice(0, 17) + "…" : n.label;
    out += `<g class="node"><rect x="${p.x}" y="${p.y}" width="${nw}" height="${nh}" rx="9"/><text x="${p.x + nw / 2}" y="${p.y + nh / 2 + 4}" text-anchor="middle">${esc(label)}<title>${esc(n.label)}</title></text></g>`;
  }
  const loops = spec.edges.some(e => pos.get(e.to).x <= pos.get(e.from).x) ? 44 : 0;
  return `<svg viewBox="0 0 ${width} ${height + loops}" role="img" aria-label="${esc(spec.title)}" xmlns="http://www.w3.org/2000/svg" style="max-width:${width}px;max-height:520px;margin:0 auto">${out}</svg>`;
}

const SPECS = new Map();
function block(kind, src, streaming) {
  const spec = kind === "chart" ? parseChart(src) : parseDiagram(src);
  if (!spec) return streaming || !src.trim() ? `<div class="sc"><div class="sc-head"><span class="hint" style="margin:0">Drawing ${kind}…</span></div></div>` : null;
  let h = 2166136261;
  for (let i = 0; i < src.length; i++) { h ^= src.charCodeAt(i); h = Math.imul(h, 16777619); }
  const key = kind + ":" + (h >>> 0).toString(36);
  SPECS.set(key, { kind, spec });
  const svg = kind === "chart" ? chartSvg(spec) : diagramSvg(spec);
  return `<div class="sc" data-sc="${esc(key)}"><div class="sc-head"><b>${esc(spec.title)}</b>${kind === "chart" ? `<button class="icon-btn" data-sc-act="csv" title="Copy the data">${ic("copy")}</button>` : ""}<button class="icon-btn" data-sc-act="svg" title="Save as SVG">${ic("download")}</button></div>${svg}${kind === "chart" ? legend(spec) : ""}</div>`;
}

const baseFmt = window.fmt;
window.fmt = function (t) {
  const value = String(t || "");
  if (!/```(chart|diagram)\b/.test(value)) return baseFmt(value);
  const parts = value.split(/```/);
  let out = "", plain = "";
  const flush = () => { if (plain) out += baseFmt(plain); plain = ""; };
  parts.forEach((part, i) => {
    if (i % 2 === 1) {
      const nl = part.indexOf("\n"), lang = (nl > 0 ? part.slice(0, nl) : part).trim().toLowerCase();
      if (lang === "chart" || lang === "diagram") {
        const html = block(lang, nl >= 0 ? part.slice(nl + 1) : "", i === parts.length - 1);
        if (html) { flush(); out += html; return; }
      }
      plain += "```" + part + "```";
    } else plain += part;
  });
  flush();
  return out;
};

document.addEventListener("click", e => {
  const button = e.target.closest("[data-sc-act]");
  if (!button) return;
  const box = button.closest("[data-sc]"), item = box && SPECS.get(box.dataset.sc);
  if (!item) return;
  if (button.dataset.scAct === "csv") {
    const s = item.spec, rows = [["", ...s.series.map(x => x.name)].join(",")];
    const n = Math.max(s.x.length, ...s.series.map(x => x.data.length));
    for (let i = 0; i < n; i++) rows.push([JSON.stringify(s.x[i] || String(i + 1)), ...s.series.map(x => Array.isArray(x.data[i]) ? x.data[i].join(" ") : x.data[i] ?? "")].join(","));
    navigator.clipboard.writeText(rows.join("\n")).then(() => toast("Data copied as CSV"), () => toast("Could not copy"));
  } else {
    const svg = box.querySelector("svg").outerHTML.replace("<svg ", `<svg style="font-family:sans-serif;background:#fff" `);
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
    a.download = (item.spec.title || item.kind).replace(/[^\w\- ]+/g, "").trim() + ".svg";
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  }
});

window.CascadeCharts = { parseChart, parseDiagram, chartSvg, diagramSvg };
})();
