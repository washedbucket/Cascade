// The token activity map under the composer on a new chat and a new code session: tokens read and written per day
// over the last months, as daily, weekly or cumulative squares, with the exact count on hover. Chats show every
// mode; code sessions show code only. The numbers come from the usage log on this computer (stats_summary).

(() => {
const B = window.CascadeBridge, hero = document.getElementById("hero");
if (!B || !hero) return;
const state = () => (typeof S === "undefined" ? null : S);
const KEY = "cascade.heatmap.tab";
let tab = "daily";
try { tab = localStorage.getItem(KEY) || "daily"; } catch {}
let data = null, fetched = 0;

document.head.insertAdjacentHTML("beforeend", `<style>
.hm{width:min(600px,100%);margin:28px auto 0;padding:16px 18px 12px;border:1px solid var(--line);border-radius:18px;background:var(--panel,transparent)}
.hm-head{display:flex;align-items:center;gap:4px;margin-bottom:12px}
.hm-tab{height:26px;padding:0 10px;border-radius:8px;border:0;background:none;color:var(--text-3);font:inherit;font-size:12.5px;cursor:default}
.hm-tab.on{background:var(--hover);color:var(--text)}
.hm-sum{margin-left:auto;font-size:12px;color:var(--text-3);white-space:nowrap}
.hm-grid{display:grid;grid-auto-flow:column;grid-template-rows:repeat(7,12px);gap:3px;justify-content:start}
.hm-grid i{width:12px;height:12px;border-radius:3.5px;background:var(--hover)}
.hm-grid i.w{grid-row:span 7;height:auto}
.hm-grid i[data-l="1"]{background:color-mix(in srgb,var(--accent) 28%,transparent)}
.hm-grid i[data-l="2"]{background:color-mix(in srgb,var(--accent) 50%,transparent)}
.hm-grid i[data-l="3"]{background:color-mix(in srgb,var(--accent) 75%,transparent)}
.hm-grid i[data-l="4"]{background:var(--accent)}
.hm-months{display:grid;grid-auto-flow:column;gap:3px;justify-content:start;margin-top:6px;font-size:11px;color:var(--text-3);height:14px}
.hm-months span{width:12px;overflow:visible;white-space:nowrap}
.hm-tip{position:fixed;z-index:9999;pointer-events:none;padding:6px 10px;border-radius:10px;background:#111;color:#fff;font-size:12px;line-height:1.35;box-shadow:0 6px 18px rgba(0,0,0,.25)}
.hm-tip b{display:block;font-weight:500;color:rgba(255,255,255,.75)}
</style>`);

const box = document.createElement("section");
box.className = "hm";
box.setAttribute("aria-label", "Tokens per day");
hero.appendChild(box);
const tip = document.createElement("div");
tip.className = "hm-tip"; tip.hidden = true;
document.body.appendChild(tip);

const DAY = 86400000;
const iso = d => d.toISOString().slice(0, 10);
const short = n => n >= 1e9 ? (n / 1e9).toFixed(1).replace(/\.0$/, "") + "B" : n >= 1e6 ? (n / 1e6).toFixed(1).replace(/\.0$/, "") + "M" : n >= 1e3 ? (n / 1e3).toFixed(1).replace(/\.0$/, "") + "K" : String(n);
// One formatter for every square: toLocaleDateString builds a new one on each call, which made a paint take ~40 ms.
const dateFormat = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
const label = d => dateFormat.format(d);
// Square size plus gap; the map shows as many whole weeks as fit the card.
const STEP = 15;

function series() {
  const st = state(), code = !!st && st.mode === "code";
  return (data && (code ? data.code_tokens : data.tokens)) || {};
}
function level(v, max) {
  if (!v || !max) return 0;
  // Square root keeps a few heavy days from washing out the rest.
  return Math.min(4, 1 + Math.floor(Math.sqrt(v / max) * 3.999));
}
function paint() {
  const per = series();
  const width = Math.max(200, (box.clientWidth || 560) - 36);
  const weeks = Math.max(8, Math.min(53, Math.floor((width + 3) / STEP)));
  // Columns are weeks ending with the current one; rows are the days of the week starting on Sunday, in UTC like the log.
  const today = new Date(Date.UTC(new Date().getUTCFullYear(), new Date().getUTCMonth(), new Date().getUTCDate()));
  const start = new Date(today.getTime() - (today.getUTCDay() + (weeks - 1) * 7) * DAY);
  const days = [];
  for (let i = 0; i < weeks * 7; i++) { const d = new Date(start.getTime() + i * DAY); days.push({ d, v: d > today ? null : per[iso(d)] || 0 }); }
  let cells = "", total = 0;
  if (tab === "weekly") {
    const sums = [];
    for (let w = 0; w < weeks; w++) { const part = days.slice(w * 7, w * 7 + 7); sums.push({ d: part[0].d, end: part[6].d, v: part.reduce((a, x) => a + (x.v || 0), 0) }); }
    const max = Math.max(0, ...sums.map(s => s.v));
    sums.forEach(s => { total += s.v; cells += `<i class="w" data-l="${level(s.v, max)}" data-tip="${label(s.d)} – ${label(s.end)}|${s.v}"></i>`; });
  } else {
    let run = 0;
    const vals = days.map(x => { if (x.v === null) return null; run += x.v; return tab === "cumulative" ? run : x.v; });
    total = run;
    const max = Math.max(0, ...vals.filter(v => v !== null));
    days.forEach((x, i) => {
      cells += x.v === null ? `<i style="visibility:hidden"></i>` : `<i data-l="${level(vals[i], max)}" data-tip="${label(x.d)}|${vals[i]}"></i>`;
    });
  }
  let months = "", last = -1;
  for (let w = 0; w < weeks; w++) {
    const m = days[w * 7].d.getUTCMonth();
    months += `<span>${m !== last && w > 0 ? days[w * 7].d.toLocaleDateString(undefined, { month: "short", timeZone: "UTC" }) : ""}</span>`;
    last = m;
  }
  const tabs = [["daily", "Daily"], ["weekly", "Weekly"], ["cumulative", "Cumulative"]];
  box.innerHTML = `<div class="hm-head">${tabs.map(([id, name]) => `<button class="hm-tab${id === tab ? " on" : ""}" data-hm="${id}">${name}</button>`).join("")}<span class="hm-sum">${total ? `${short(total)} tokens in ${weeks} weeks` : "No tokens used yet"}</span></div>
<div class="hm-grid">${cells}</div><div class="hm-months">${months}</div>`;
}
async function load(force) {
  if (!force && data && Date.now() - fetched < 60000) return paint();
  fetched = Date.now();
  try { data = await B.call("stats_summary", { days: 371 }); } catch { data = null; }
  paint();
}

box.addEventListener("click", e => {
  const b = e.target.closest("[data-hm]");
  if (!b) return;
  tab = b.dataset.hm;
  try { localStorage.setItem(KEY, tab); } catch {}
  paint();
});
box.addEventListener("mousemove", e => {
  const c = e.target.closest("[data-tip]");
  if (!c) { tip.hidden = true; return; }
  const [when, n] = c.dataset.tip.split("|");
  tip.innerHTML = `<b>${when}</b>${Number(n).toLocaleString()} tokens`;
  tip.hidden = false;
  const r = c.getBoundingClientRect();
  tip.style.left = Math.min(innerWidth - tip.offsetWidth - 8, r.left + r.width / 2 - tip.offsetWidth / 2) + "px";
  tip.style.top = (r.top - tip.offsetHeight - 8) + "px";
});
box.addEventListener("mouseleave", () => { tip.hidden = true; });

// Load when the new chat screen shows, and repaint when the mode switches between chat and code.
new MutationObserver(() => { if (!hero.hidden) load(false); }).observe(hero, { attributes: true, attributeFilter: ["hidden"] });
let mode = null;
if (typeof window.renderAll === "function") {
  const render = window.renderAll;
  window.renderAll = function () { const out = render.apply(this, arguments); const st = state(); if (st && st.mode !== mode) { mode = st.mode; if (!hero.hidden) paint(); } return out; };
}
addEventListener("resize", () => { if (!hero.hidden) paint(); });
load(true);
})();
