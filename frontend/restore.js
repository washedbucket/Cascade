// Pages for backends that had lost their screens: source control (git status, staging, commit with a drafted message,
// branches, history, fetch, pull and push), the code graph (index status, search, callers and callees, impact of
// changes, the repository map), the scrapbox (linked pages with search, editing, renaming and pinning) and mods
// (install, turn on or off, remove, start from the template). They open from the "Discover and more" menu.

(() => {
const B = window.CascadeBridge;
if (!B || !B.shell) return;
const { pages: PAGES, pageEl, view: V, ti } = B.shell;
const call = B.call, fail = B.fail;
const $ = (s, r = document) => r.querySelector(s);
const esc = s => String(s == null ? "" : s).replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const head = (title, lede, right = "") => `<div class="page-head"><div class="grow"><h1>${title}</h1>${lede ? `<p class="lede">${lede}</p>` : ""}</div>${right}</div>`;
const repaint = () => B.shell.repaint();
const model = () => (typeof S === "undefined" ? null : S.model || null);
const note = t => (typeof toast === "function" && toast(t));

document.head.insertAdjacentHTML("beforeend", `<style>
.rs-files{display:flex;flex-direction:column;gap:2px;margin-bottom:12px}
.rs-file{display:flex;align-items:center;gap:10px;padding:6px 10px;border-radius:9px;font-size:13px}
.rs-file:hover{background:var(--hover)}
.rs-file code{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-family:var(--mono,monospace);font-size:12.5px}
.rs-tag{font-family:var(--mono,monospace);font-size:11px;width:18px;text-align:center;border-radius:5px;padding:1px 0;background:var(--hover);color:var(--text-2)}
.rs-tag.A{color:#2f9e44}.rs-tag.D{color:#e03131}.rs-tag.M{color:#e8590c}.rs-tag.U{color:#c2255c}
.rs-pre{font-family:var(--mono,monospace);font-size:12px;line-height:1.5;white-space:pre;overflow:auto;max-height:420px;padding:12px 14px;border-radius:12px;border:1px solid var(--line-2);background:var(--hover)}
.rs-pre .add{color:#2f9e44}.rs-pre .del{color:#e03131}.rs-pre .hunk{color:var(--text-3)}
.rs-two{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:16px}
@media(max-width:900px){.rs-two{grid-template-columns:1fr}}
.rs-kv{display:flex;flex-wrap:wrap;gap:8px;margin:6px 0 14px}
.rs-kv span{padding:4px 10px;border-radius:999px;background:var(--hover);font-size:12px;color:var(--text-2)}
.gv{display:grid;grid-template-columns:200px minmax(0,1fr) minmax(300px,380px);gap:12px;height:calc(100vh - 210px);min-height:420px}
.gv-col{min-height:0;overflow:auto;border:1px solid var(--line);border-radius:14px;background:var(--panel,var(--bg));padding:10px}
.gv-graph{padding:0}.gv-scroll{position:relative}.gv-svg{position:absolute;left:0;top:0;pointer-events:none}
.gv-row{height:34px;display:flex;align-items:center;gap:8px;padding-right:12px;font-size:13px;cursor:pointer;border-bottom:1px solid transparent;transition:background .12s}
.gv-row:hover{background:var(--hover)}.gv-row.on{background:var(--hover);box-shadow:inset 2px 0 0 var(--text)}
.gv-sub{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--text)}
.gv-meta{color:var(--text-3);font-size:12px;white-space:nowrap}.gv-row code{color:var(--text-3);font-family:var(--mono,monospace);font-size:11.5px}
.gv-tip{flex:0 0 auto;font-size:11px;padding:1px 8px;border-radius:999px;border:1px solid var(--line);color:var(--text-2);white-space:nowrap}.gv-tip.on{background:var(--text);color:var(--bg-base,var(--bg));border-color:var(--text)}
.gv-br{display:flex;align-items:center;gap:8px;width:100%;padding:6px 8px;border:0;border-radius:9px;background:none;color:var(--text-2);font:inherit;font-size:13px;text-align:left;cursor:pointer}
.gv-br span{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.gv-br:hover{background:var(--hover)}.gv-br.on{background:var(--hover);color:var(--text);font-weight:600}
.gv-br em{font-style:normal;font-size:11px;font-family:var(--mono,monospace);color:var(--text-3)}
.gv-side .p-sec{display:flex;align-items:center;justify-content:space-between;margin-top:4px}
.gv-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:8px}.gv-head b{font-size:14px}
.gv-pre{max-height:none}.gv-right .rs-file code{cursor:pointer}
@media(max-width:1100px){.gv{grid-template-columns:minmax(0,1fr);height:auto}.gv-side{max-height:180px}.gv-graph{max-height:60vh}}
.sx-chips{display:flex;flex-wrap:wrap;gap:8px;margin:4px 0 14px}.sx-chip{display:flex;gap:6px;align-items:baseline;padding:6px 12px;border-radius:999px;border:1px solid var(--line);font-size:12px;color:var(--text-3)}.sx-chip b{color:var(--text);font-size:13px}.sx-chip.bad b{color:var(--text-3);text-decoration:line-through}
.sx-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:10px;margin-bottom:12px}
.sx-card,.sx-stack{border:1px solid var(--line);border-radius:14px;padding:12px 14px;background:var(--panel,var(--bg));display:flex;flex-direction:column;gap:6px;min-width:0}.sx-stack{margin-bottom:10px}
.sx-row{display:flex;align-items:center;gap:8px;min-width:0}.sx-row b{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:13.5px}.sx-st{font-size:12px;color:var(--text-3);white-space:nowrap}
.sx-led{width:9px;height:9px;border-radius:50%;flex:0 0 auto;background:var(--text-3)}.sx-led.running{background:var(--text);box-shadow:0 0 0 3px color-mix(in srgb,var(--text) 18%,transparent);animation:sxPulse 1.6s ease-in-out infinite}.sx-led.failed,.sx-led.lost{background:transparent;border:2px solid var(--text-3)}
@keyframes sxPulse{50%{box-shadow:0 0 0 6px color-mix(in srgb,var(--text) 6%,transparent)}}@media (prefers-reduced-motion:reduce){.sx-led.running{animation:none}}
.sx-meta{font-size:12px;color:var(--text-3)}.sx-meta code,.sx-cmd{font-family:var(--mono,monospace);font-size:11.5px}.sx-cmd{color:var(--text-2);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;background:var(--hover);border-radius:8px;padding:5px 8px}
.sx-tags{display:flex;flex-wrap:wrap;gap:5px}.sx-tags span{font-size:11px;padding:2px 8px;border-radius:999px;border:1px solid var(--line);color:var(--text-2)}.sx-err{font-size:12px;color:var(--text-2);border-left:2px solid var(--text-3);padding-left:8px}
.sx-graph{overflow:auto;padding:4px 0}.sx-node{fill:var(--hover);stroke:var(--line)}.sx-t{fill:var(--text);font-size:13px;font-weight:600}.sx-s{fill:var(--text-3);font-size:11px}.sx-edges path{fill:none;stroke:var(--text-3);stroke-width:1.5}
.sx-dot{fill:var(--line)}.sx-dot.running{fill:var(--text)}.sx-dot.exited{fill:var(--text-3)}.sx-dot.failed,.sx-dot.lost{fill:none;stroke:var(--text-3);stroke-width:1.5}
.sx-two{display:grid;grid-template-columns:minmax(0,1.3fr) minmax(0,1fr);gap:16px;margin-top:6px}@media(max-width:900px){.sx-two{grid-template-columns:1fr}}.sx-code{font-family:var(--mono,monospace);font-size:12px;width:100%}
.hd-two{display:grid;grid-template-columns:minmax(260px,.9fr) minmax(0,1.4fr);gap:18px}@media(max-width:900px){.hd-two{grid-template-columns:1fr}}
#hdTask{width:100%;box-sizing:border-box;resize:vertical}.hd-two .p-row .p-input{flex:1;min-width:0}
.hd-list{display:flex;flex-direction:column;gap:6px;margin-top:14px}.hd-row{display:flex;gap:10px;align-items:flex-start;text-align:left;padding:10px 12px;border:1px solid var(--line);border-radius:12px;background:transparent;color:var(--text);cursor:pointer;transition:background .15s}.hd-row:hover,.hd-row.on{background:var(--hover)}.hd-row .sx-led{margin-top:5px}
.hd-main{flex:1;min-width:0;display:flex;flex-direction:column;gap:2px}.hd-task,.hd-last{font-size:12px;color:var(--text-2);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.hd-last{color:var(--text-3)}.hd-st{font-size:12px;color:var(--text-2);text-align:right;white-space:nowrap}.hd-st small{color:var(--text-3)}
.hd-detail{display:flex;flex-direction:column;gap:10px;min-width:0}.hd-task-full{font-size:13px;color:var(--text-2);white-space:pre-wrap;padding:10px 12px;border-radius:10px;background:var(--hover)}
.hd-rep{border:1px solid var(--line);border-radius:12px;padding:10px 12px}.hd-rep.question{border-color:var(--text-2)}.hd-rep-h{display:flex;justify-content:space-between;font-size:12px;font-weight:600;color:var(--text-2);margin-bottom:4px}.hd-rep-h span{font-weight:400;color:var(--text-3)}.hd-rep-t{font-size:13px;white-space:pre-wrap;overflow-wrap:anywhere}
.hd-log{font-family:var(--mono,monospace);font-size:11.5px;max-height:320px;overflow:auto;padding:10px 12px;border-radius:10px;background:var(--hover);white-space:pre-wrap;overflow-wrap:anywhere;margin:0}
.sx-led.waiting{background:transparent;border:2px solid var(--text);animation:sxPulse 1.6s ease-in-out infinite}
.rs-link{color:var(--accent);cursor:pointer;text-decoration:underline;text-underline-offset:2px}
</style>`);

const TITLES = { git: "Source control", sandboxes: "Sandboxes", helpers: "Helpers", graph: "Code graph", scrapbox: "Scrapbox", mods: "Mods" };
const title = $("#convTitle");
new MutationObserver(() => { if (V.page && TITLES[V.page] && title && title.textContent !== TITLES[V.page]) title.textContent = TITLES[V.page]; }).observe(pageEl, { attributes: true, childList: true });

const diffHtml = text => esc(text).split("\n").map(l => l.startsWith("+") && !l.startsWith("+++") ? `<span class="add">${l}</span>` : l.startsWith("-") && !l.startsWith("---") ? `<span class="del">${l}</span>` : l.startsWith("@@") ? `<span class="hunk">${l}</span>` : l).join("\n");

// ---------------------------------------------------------------- source control
// Laid out as branches on the left, the commit graph of every branch in the middle (lanes, merges and
// branch tips), and on the right the working changes with staging and commit, or what a picked commit changed.
// Everything comes from Cascade's own git engine (gitx) through git_graph, git_show and the git_* commands.
const G = { status: null, graph: null, diff: null, diffOf: null, sel: null, show: null, message: "", busy: "", error: null };
async function gitLoad() {
  try {
    const [status, graph] = await Promise.all([call("git_status"), call("git_graph", { limit: 400 })]);
    Object.assign(G, { status, graph, error: null });
  } catch (e) { G.error = String(e && e.message || e); }
  if (V.page === "git") repaint();
}
async function gitBusy(label, work) {
  G.busy = label; repaint();
  try { await work(); } catch (e) { fail(e); } finally { G.busy = ""; await gitLoad(); }
}

// Lanes for the graph: each commit's column, and per row the lanes that continue down to the next row.
function gitLanes(commits) {
  const lanes = [], rows = [];
  const slot = () => { const i = lanes.indexOf(null); return i < 0 ? lanes.push(null) - 1 : i; };
  for (const c of commits) {
    const before = lanes.slice();
    let col = lanes.indexOf(c.id);
    if (col < 0) col = slot();
    lanes.forEach((v, k) => { if (v === c.id && k !== col) lanes[k] = null; });
    lanes[col] = c.parents[0] || null;
    const merges = [];
    for (const p of c.parents.slice(1)) {
      let k = lanes.indexOf(p);
      if (k < 0) { k = slot(); lanes[k] = p; }
      merges.push(k);
    }
    rows.push({ col, before, after: lanes.slice(), merges });
  }
  return rows;
}

const ROW = 34, LANE = 16;
function gitGraphSvg(commits, rows, current) {
  const width = Math.max(1, ...rows.map(r => r.after.length), ...rows.map(r => r.col + 1)) * LANE + 8;
  const x = k => 8 + k * LANE, y = i => i * ROW + ROW / 2;
  const shade = k => `color-mix(in srgb, var(--text) ${[90, 60, 75, 45, 82, 52][k % 6]}%, transparent)`;
  let paths = "", dots = "";
  rows.forEach((r, i) => {
    const next = commits[i + 1];
    r.after.forEach((v, k) => {
      if (!v) return;
      const fresh = r.before[k] !== v || r.before[k] === commits[i].id || k === r.col || r.merges.includes(k);
      const from = fresh && (k === r.col || r.merges.includes(k)) ? r.col : k;
      const to = next && v === next.id ? rows[i + 1].col : k;
      const y1 = y(i), y2 = next ? y(i + 1) : y(i) + ROW / 2;
      const d = from === to ? `M${x(from)} ${y1}V${y2}` : `M${x(from)} ${y1}C${x(from)} ${y1 + ROW * .6} ${x(to)} ${y2 - ROW * .6} ${x(to)} ${y2}`;
      paths += `<path d="${d}" stroke="${shade(to)}" />`;
    });
    const c = commits[i], head = c.id === current;
    dots += `<circle cx="${x(r.col)}" cy="${y(i)}" r="${head ? 5.5 : 4}" fill="${head ? "var(--text)" : "var(--panel,var(--bg))"}" stroke="${shade(r.col)}" stroke-width="2" />`;
  });
  return `<svg class="gv-svg" width="${width}" height="${commits.length * ROW}" viewBox="0 0 ${width} ${commits.length * ROW}"><g fill="none" stroke-width="2" stroke-linecap="round">${paths}</g>${dots}</svg>`;
}

const ago = iso => {
  const t = Date.parse(iso); if (!t) return esc(iso || "");
  const s = (Date.now() - t) / 1000, rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  for (const [n, u] of [[31536000, "year"], [2592000, "month"], [604800, "week"], [86400, "day"], [3600, "hour"], [60, "minute"]]) if (s >= n) return rtf.format(-Math.floor(s / n), u);
  return rtf.format(0, "second");
};

PAGES.git = {
  open() { G.diff = null; G.diffOf = null; G.sel = null; G.show = null; this.paint(); gitLoad(); },
  paint() {
    if (G.error) { pageEl.innerHTML = `<div class="page-in">${head("Source control", "")}<div class="p-empty">${esc(G.busy ? G.busy + "…" : G.error)}</div><div class="p-card"><h3>Start a repository</h3>${window.CascadeWeb ? `<div class="p-row"><button class="btn primary" data-git-open>Open folder</button></div>` : ""}<input class="p-input" id="gitUrl" placeholder="https://github.com/owner/repository"><input class="p-input" id="gitToken" type="password" placeholder="Access token, only for private repositories"><div class="p-row"><button class="btn primary" data-git-clone>Clone</button><button class="btn" data-git-init>Initialise the workspace</button></div></div></div>`; return; }
    const st = G.status, gr = G.graph;
    if (!st || !gr) { pageEl.innerHTML = `<div class="page-in">${head("Source control", "")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    const where = `${st.branch ? `On <b>${esc(st.branch)}</b>` : "Detached"}${st.upstream ? ` · tracking ${esc(st.upstream)}${st.ahead ? ` · ${st.ahead} ahead` : ""}${st.behind ? ` · ${st.behind} behind` : ""}` : ""}`;
    const dis = G.busy ? "disabled" : "";
    const tipsAt = {};
    gr.tips.forEach(t => (tipsAt[t.id] = tipsAt[t.id] || []).push(t));
    const branch = t => `<button class="gv-br${t.current ? " on" : ""}" ${t.remote ? "" : `data-git-switch="${esc(t.name)}"`} title="${t.remote ? "Remote branch" : t.current ? "Current branch" : "Switch to this branch"}">${ti(t.remote ? "tWorld" : "tGitBranch", 15)}<span>${esc(t.name)}</span>${t.ahead ? `<em title="${t.ahead} commits not on the current branch">↑${t.ahead}</em>` : ""}${t.behind ? `<em title="${t.behind} commits of the current branch it lacks">↓${t.behind}</em>` : ""}</button>`;
    const local = gr.tips.filter(t => !t.remote), remote = gr.tips.filter(t => t.remote);
    const rows = gitLanes(gr.commits);
    const pad = Math.max(1, ...rows.map(r => Math.max(r.after.length, r.col + 1))) * LANE + 18;
    const list = gr.commits.map(c => `<div class="gv-row${G.sel === c.id ? " on" : ""}" data-git-commit-id="${c.id}" style="padding-left:${pad}px">${(tipsAt[c.id] || []).map(t => `<span class="gv-tip${t.current ? " on" : ""}">${esc(t.name)}</span>`).join("")}<span class="gv-sub">${esc(c.subject)}</span><span class="gv-meta">${esc(c.author)} · ${ago(c.date)}</span><code>${c.id.slice(0, 7)}</code></div>`).join("");
    const staged = st.files.filter(f => f.staged !== "." && !f.untracked), changed = st.files.filter(f => f.changed !== "." || f.untracked);
    const file = (f, on) => `<div class="rs-file"><span class="rs-tag ${on ? f.staged : f.untracked ? "A" : f.changed}">${on ? f.staged : f.untracked ? "?" : f.changed}</span><code title="${esc(f.path)}" data-git-diff="${esc(f.path)}" data-staged="${on ? 1 : 0}" style="cursor:pointer">${esc(f.path)}</code><button class="icon-btn sm" data-git-${on ? "unstage" : "stage"}="${esc(f.path)}" title="${on ? "Unstage" : "Stage"}">${on ? `<svg class="ti" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"><path d="M5 12h14"/></svg>` : ti("tPlus", 14)}</button></div>`;
    let right;
    if (G.sel) {
      const c = gr.commits.find(x => x.id === G.sel) || { subject: "", author: "", date: "", id: G.sel, parents: [] };
      const sh = G.show;
      right = `<div class="gv-head"><b>${esc(c.subject)}</b><button class="icon-btn" data-git-unsel title="Back to the working changes">${ti("tX", 16)}</button></div>
<div class="rs-kv"><span>${esc(c.author)}</span><span>${ago(c.date)}</span><span><code>${c.id.slice(0, 10)}</code></span>${c.parents.length > 1 ? `<span>Merge of ${c.parents.length}</span>` : ""}</div>
${sh === null ? `<div class="skel"><i></i><i></i></div>` : `<div class="rs-kv"><span>${sh.files.length} file${sh.files.length === 1 ? "" : "s"}</span><span>+${sh.added}</span><span>−${sh.removed}</span></div><div class="rs-pre gv-pre">${diffHtml(sh.text) || "No difference."}</div>`}`;
    } else {
      right = `<div class="gv-head"><b>Working changes</b></div>
<div class="p-sec">Staged (${staged.length})${staged.length ? ` <button class="btn sm" data-git-unstage-all>Unstage all</button>` : ""}</div><div class="rs-files">${staged.map(f => file(f, true)).join("") || `<p class="hint">Nothing staged.</p>`}</div>
<div class="p-sec">Changes (${changed.length})${changed.length ? ` <button class="btn sm" data-git-stage-all>Stage all</button>` : ""}</div><div class="rs-files">${changed.map(f => file(f, false)).join("") || `<p class="hint">The working tree is clean.</p>`}</div>
<textarea class="p-input" id="gitMessage" rows="3" placeholder="What this commit changes">${esc(G.message)}</textarea>
<div class="p-row"><button class="btn" data-git-draft ${G.busy || !staged.length ? "disabled" : ""}>${ti("tSparkles", 15)}Draft message</button><button class="btn primary" data-git-commit ${G.busy || !staged.length ? "disabled" : ""}>Commit</button></div>
${G.diff !== null ? `<div class="p-sec">${esc(G.diffOf)}</div><div class="rs-pre gv-pre">${diffHtml(G.diff) || "No difference."}</div>` : ""}`;
    }
    pageEl.innerHTML = `<div class="page-in gv-page">${head("Source control", where, `<button class="btn" data-git-remote="fetch" ${dis}>Fetch</button><button class="btn" data-git-remote="pull" ${dis}>Pull</button><button class="btn" data-git-remote="push" ${dis}>Push</button>`)}
${G.busy ? `<p class="hint">${esc(G.busy)}…</p>` : ""}
<div class="gv">
<aside class="gv-col gv-side"><div class="p-sec">Branches <button class="icon-btn sm" data-git-new title="New branch">${ti("tPlus", 14)}</button></div>${local.map(branch).join("") || `<p class="hint">No branches yet.</p>`}${remote.length ? `<div class="p-sec">Remote</div>${remote.map(branch).join("")}` : ""}</aside>
<section class="gv-col gv-graph">${gr.commits.length ? `<div class="gv-scroll">${gitGraphSvg(gr.commits, rows, gr.head)}${list}</div>` : `<p class="hint" style="padding:12px">No commits yet.</p>`}</section>
<aside class="gv-col gv-right">${right}</aside>
</div></div>`;
  },
};
pageEl.addEventListener("input", e => { if (V.page === "git" && e.target.id === "gitMessage") G.message = e.target.value; });
pageEl.addEventListener("click", e => {
  if (V.page !== "git") return;
  if (e.target.closest("[data-git-open]")) gitBusy("Opening", () => call("pick_folder"));
  else if (e.target.closest("[data-git-init]")) gitBusy("Initialising", () => call("git_init"));
  else if (e.target.closest("[data-git-clone]")) {
    const url = $("#gitUrl").value, token = $("#gitToken").value;
    gitBusy("Cloning", () => call("git_clone", { url, token }));
  }
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "git") return;
  const t = e.target.closest("[data-git-diff],[data-git-stage],[data-git-unstage],[data-git-stage-all],[data-git-unstage-all],[data-git-draft],[data-git-commit],[data-git-remote],[data-git-switch],[data-git-new],[data-git-commit-id],[data-git-unsel]");
  if (!t) return;
  const d = t.dataset, files = (G.status && G.status.files) || [];
  if (d.gitCommitId) {
    G.sel = d.gitCommitId; G.show = null; repaint();
    try { G.show = await call("git_show", { id: d.gitCommitId }); } catch (err) { fail(err); G.sel = null; }
    if (V.page === "git") repaint();
  } else if ("gitUnsel" in d) { G.sel = null; G.show = null; repaint(); }
  else if (d.gitSwitch) { if (!t.classList.contains("on")) gitBusy("Switching branch", () => call("git_switch", { branch: d.gitSwitch, create: false })); }
  else if ("gitNew" in d) {
    const branch = (prompt("New branch name") || "").trim();
    if (branch) gitBusy("Creating the branch", () => call("git_switch", { branch, create: true }));
  } else if (d.gitDiff) {
    try { const r = await call("git_diff", { staged: d.staged === "1", path: d.gitDiff }); G.diff = r.text; G.diffOf = d.gitDiff; } catch (err) { fail(err); }
    repaint();
  } else if (d.gitStage) gitBusy("Staging", () => call("git_stage", { paths: [d.gitStage] }));
  else if (d.gitUnstage) gitBusy("Unstaging", () => call("git_unstage", { paths: [d.gitUnstage] }));
  else if ("gitStageAll" in d) gitBusy("Staging", () => call("git_stage", { paths: files.filter(f => f.changed !== "." || f.untracked).map(f => f.path) }));
  else if ("gitUnstageAll" in d) gitBusy("Unstaging", () => call("git_unstage", { paths: files.filter(f => f.staged !== ".").map(f => f.path) }));
  else if ("gitDraft" in d) gitBusy("Drafting a message", async () => { G.message = await call("git_message", { model: model() }); });
  else if ("gitCommit" in d) {
    if (!G.message.trim()) { note("Write a commit message first"); return; }
    gitBusy("Committing", async () => {
      try { await call("git_commit", { message: G.message, allow_secrets: false }); }
      catch (err) {
        // The commit stops when staged files look like they hold secrets; committing anyway is the user's call.
        //
        // Note:
        //
        // The branch button in the top bar of code sessions opens the visualizer.
        if (!/secret/i.test(String(err)) || !confirm(`${err}\n\nCommit anyway?`)) throw err;
        await call("git_commit", { message: G.message, allow_secrets: true });
      }
      G.message = ""; note("Committed");
    });
  } else if (d.gitRemote) {
    const branch = G.status && G.status.branch;
    gitBusy(d.gitRemote === "push" ? "Pushing" : d.gitRemote === "pull" ? "Pulling" : "Fetching", async () => note(await call("git_remote", { action: d.gitRemote, remote: "origin", branch }) || "Done"));
  }
});

{
  const actions = $(".top-actions"), term = $("#termBtn");
  if (actions && !$("#gitBtn")) {
    const btn = document.createElement("button");
    btn.className = "icon-btn"; btn.id = "gitBtn"; btn.title = "Source control"; btn.hidden = true;
    btn.innerHTML = ti("tGitBranch", 18);
    btn.onclick = () => (V.page === "git" ? B.closePage() : B.openPage("git"));
    term && term.parentNode === actions ? actions.insertBefore(btn, term) : actions.appendChild(btn);
    const sync = () => { btn.hidden = typeof S === "undefined" || S.mode !== "code"; btn.classList.toggle("active", V.page === "git"); };
    if (typeof renderAll === "function") { const base = renderAll; window.renderAll = function () { const r = base.apply(this, arguments); sync(); return r; }; }
    new MutationObserver(sync).observe(pageEl, { attributes: true, childList: true });
    sync();
  }
}

// ---------------------------------------------------------------- sandboxes
// MiniS at a glance: every container that ran (state, image, limits, runs), the stacks this app keeps running drawn
// as a graph of services in start order with a dot per copy, a box to preview or apply a Kubernetes manifest or a
// MiniS stack, and the image store with a pull box. Refreshes every few seconds while open.
const SX = { data: null, preview: null, manifest: "", busy: "", timer: 0, pull: "" };
async function sxLoad() {
  try { SX.data = await call("minis_overview"); } catch (e) { SX.data = { error: String(e && e.message || e) }; }
  if (V.page === "sandboxes") repaint();
  clearTimeout(SX.timer);
  SX.timer = setTimeout(() => { if (V.page === "sandboxes" && !SX.busy) sxLoad(); }, 3000);
}
const sxAgo = s => { if (!s) return ""; const d = Math.max(0, Date.now() / 1000 - s); return d < 60 ? `${d | 0}s` : d < 3600 ? `${(d / 60) | 0}m` : d < 86400 ? `${(d / 3600) | 0}h` : `${(d / 86400) | 0}d`; };
const sxBytes = n => !n ? "no limit" : n >= 1 << 30 ? `${(n / (1 << 30)).toFixed(1)} GB` : `${Math.round(n / (1 << 20))} MB`;

// The services of a stack as a left-to-right graph: a column per start step, edges for "after".
function sxGraph(services, containers) {
  if (!services || !services.length) return "";
  const depth = {}, byName = Object.fromEntries(services.map(s => [s.name, s]));
  const level = n => depth[n] != null ? depth[n] : (depth[n] = 0, depth[n] = Math.max(0, ...(byName[n] ? byName[n].after : []).filter(a => byName[a]).map(a => level(a) + 1)));
  services.forEach(s => level(s.name));
  const cols = [];
  services.forEach(s => (cols[depth[s.name]] = cols[depth[s.name]] || []).push(s));
  const W = 210, H = 78, GX = 70, GY = 18, pos = {};
  cols.forEach((col, x) => col.forEach((s, y) => (pos[s.name] = { x: 12 + x * (W + GX), y: 12 + y * (H + GY) })));
  const width = 24 + cols.length * (W + GX) - GX, height = 24 + Math.max(...cols.map(c => c.length)) * (H + GY) - GY;
  const state = name => (containers || []).filter(c => c.name === name || c.name.startsWith(name + "-"));
  let edges = "", nodes = "";
  services.forEach(s => s.after.filter(a => pos[a]).forEach(a => {
    const p = pos[a], q = pos[s.name], x1 = p.x + W, y1 = p.y + H / 2, x2 = q.x, y2 = q.y + H / 2;
    edges += `<path d="M${x1} ${y1}C${x1 + GX / 2} ${y1} ${x2 - GX / 2} ${y2} ${x2} ${y2}" />`;
  }));
  services.forEach(s => {
    const p = pos[s.name], copies = Math.max(1, s.replicas || 1), seen = state(s.name);
    const dots = Array.from({ length: Math.min(copies, 12) }, (_, i) => {
      const c = seen.find(x => x.name === `${s.name}-${i}`) || (copies === 1 ? seen[0] : null);
      return `<circle cx="${p.x + 14 + i * 13}" cy="${p.y + H - 14}" r="4.5" class="sx-dot ${c ? c.status : "idle"}"><title>${esc(`${s.name}-${i}: ${c ? c.status : "not started"}`)}</title></circle>`;
    }).join("");
    const lim = s.container.limits || {};
    nodes += `<g><rect x="${p.x}" y="${p.y}" width="${W}" height="${H}" rx="12" class="sx-node" />
<text x="${p.x + 12}" y="${p.y + 22}" class="sx-t">${esc(s.name.length > 24 ? s.name.slice(0, 23) + "…" : s.name)}</text>
<text x="${p.x + 12}" y="${p.y + 40}" class="sx-s">${esc((s.container.image || "").slice(0, 28))}</text>
<text x="${p.x + W - 12}" y="${p.y + 22}" text-anchor="end" class="sx-s">${copies}×</text>
<text x="${p.x + W - 12}" y="${p.y + H - 10}" text-anchor="end" class="sx-s">${esc(s.restart)}${s.health ? " · health" : ""}${lim.memory ? " · " + sxBytes(lim.memory) : ""}</text>${dots}</g>`;
  });
  return `<div class="sx-graph"><svg width="${width}" height="${height}" viewBox="0 0 ${width} ${height}"><g class="sx-edges">${edges}</g>${nodes}</svg></div>`;
}

PAGES.sandboxes = {
  open() { this.paint(); sxLoad(); },
  paint() {
    const d = SX.data;
    if (!d) { pageEl.innerHTML = `<div class="page-in">${head("Sandboxes", "")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    if (d.error) { pageEl.innerHTML = `<div class="page-in">${head("Sandboxes", "")}<div class="p-empty">${esc(d.error)}</div></div>`; return; }
    const m = d.minis || {}, containers = m.containers || [], images = m.images || [], stacks = d.stacks || [];
    const running = containers.filter(c => c.status === "running").length;
    const chip = (label, value, ok) => `<span class="sx-chip${ok === false ? " bad" : ""}"><b>${value}</b>${label}</span>`;
    const card = c => `<div class="sx-card"><div class="sx-row"><i class="sx-led ${esc(c.status)}"></i><b title="${esc(c.name)}">${esc(c.name)}</b><span class="sx-st">${esc(c.status)}${c.status !== "running" && c.exitCode != null ? ` · exit ${c.exitCode}` : ""}</span></div>
<div class="sx-meta"><code>${esc(c.image)}</code> · ${c.status === "running" ? `up ${sxAgo(c.started)}` : c.finished ? `${sxAgo(c.finished)} ago` : ""}${c.runs ? ` · ${c.runs} restart${c.runs === 1 ? "" : "s"}` : ""}</div>
<div class="sx-cmd" title="${esc((c.command || []).join(" "))}">${esc((c.command || []).join(" ") || "default command")}</div>
<div class="sx-tags"><span>${sxBytes(c.limits && c.limits.memory)}</span><span>${c.limits && c.limits.cpus ? c.limits.cpus + " CPU" : "any CPU"}</span><span>${c.limits && c.limits.pids ? c.limits.pids + " processes" : "any processes"}</span><span>${c.network === "host" ? "host network" : "no network"}</span>${c.readOnly ? "<span>read-only</span>" : ""}</div>${c.error ? `<div class="sx-err">${esc(c.error)}</div>` : ""}</div>`;
    const stackHtml = s => `<div class="sx-stack"><div class="sx-row"><i class="sx-led ${s.running ? "running" : "exited"}"></i><b>${esc(s.name)}</b><span class="sx-st">${s.running ? "kept running" : "stopped"} · ${s.services.length} service${s.services.length === 1 ? "" : "s"}</span>${s.running ? `<button class="btn sm" data-sx-stop="${esc(s.id)}">Stop</button>` : ""}</div>${s.skipped && s.skipped.length ? `<p class="hint">Skipped: ${esc(s.skipped.join(", "))}</p>` : ""}${sxGraph(s.services, containers)}</div>`;
    pageEl.innerHTML = `<div class="page-in">${head("Sandboxes", "Containers on MiniS, Cascade's own runtime: Docker images, Kubernetes manifests, limits and restarts, on this computer.", `<button class="btn" data-sx="refresh">Refresh</button>`)}
<div class="sx-chips">${chip("runtime", m.error ? "unavailable" : m.linux === false ? "not Linux" : "MiniS", !m.error && m.linux !== false)}${chip("running", running)}${chip("containers", containers.length)}${chip("images", images.length)}${chip("command sandbox", d.commandSandbox ? "on" : "off", !!d.commandSandbox)}</div>
${m.error ? `<p class="hint">${esc(m.error)}</p>` : ""}
${SX.busy ? `<p class="hint">${esc(SX.busy)}…</p>` : ""}
<div class="p-sec">Containers</div>${containers.length ? `<div class="sx-grid">${containers.map(card).join("")}</div>` : `<p class="hint">Nothing has run yet. Apply a manifest below, or ask the assistant to run something in a sandbox.</p>`}
${stacks.length ? `<div class="p-sec">Stacks</div>${stacks.map(stackHtml).join("")}` : ""}
<div class="sx-two"><div><div class="p-sec">Apply a manifest</div>
<textarea class="p-input sx-code" id="sxManifest" rows="10" spellcheck="false" placeholder="Kubernetes YAML (Pod, Deployment, Job...) or a MiniS stack in JSON">${esc(SX.manifest)}</textarea>
<div class="p-row"><button class="btn" data-sx="preview" ${SX.busy ? "disabled" : ""}>Preview</button><button class="btn primary" data-sx="apply" ${SX.busy ? "disabled" : ""}>Apply</button></div>
${SX.preview ? (SX.preview.error ? `<p class="sx-err">${esc(SX.preview.error)}</p>` : `${SX.preview.skipped && SX.preview.skipped.length ? `<p class="hint">Skipped: ${esc(SX.preview.skipped.join(", "))}</p>` : ""}${sxGraph(SX.preview.stack.services, [])}`) : ""}</div>
<div><div class="p-sec">Images</div><div class="p-row"><input class="p-input" id="sxPull" placeholder="alpine:3.20, nginx, ghcr.io/org/app:v1" value="${esc(SX.pull)}"><button class="btn" data-sx="pull" ${SX.busy ? "disabled" : ""}>Pull</button></div>
<div class="rs-files">${images.map(i => `<div class="rs-file"><span class="rs-tag">I</span><code>${esc(i.name)}</code><span class="hint">${esc((i.digest || "").slice(0, 12))}</span></div>`).join("") || `<p class="hint">No images yet.</p>`}</div></div></div></div>`;
  },
};
pageEl.addEventListener("input", e => {
  if (V.page !== "sandboxes") return;
  if (e.target.id === "sxManifest") SX.manifest = e.target.value;
  if (e.target.id === "sxPull") SX.pull = e.target.value;
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "sandboxes") return;
  const t = e.target.closest("[data-sx],[data-sx-stop]");
  if (!t) return;
  const work = async (label, fn) => { SX.busy = label; repaint(); try { await fn(); } catch (err) { fail(err); } finally { SX.busy = ""; sxLoad(); } };
  if (t.dataset.sxStop) return work("Stopping", () => call("minis_stop", { id: t.dataset.sxStop }));
  const k = t.dataset.sx;
  if (k === "refresh") sxLoad();
  else if (k === "preview") { try { SX.preview = await call("minis_convert", { manifest: SX.manifest }); } catch (err) { SX.preview = { error: String(err && err.message || err) }; } repaint(); }
  else if (k === "apply") work("Starting the stack", async () => { await call("minis_apply", { manifest: SX.manifest }); SX.preview = null; note("Stack started"); });
  else if (k === "pull") { const ref = SX.pull.trim(); if (ref) work(`Pulling ${ref}`, async () => { const p = await call("minis_pull", { reference: ref }); note(`${p.name}: ${p.layers} layers`); SX.pull = ""; }); }
});

// ---------------------------------------------------------------- helpers
// The herd: helper agents working in the background, each with its status (working, waiting for you, done, failed,
// stopped), its reports and what it printed. Start one on a task, steer it or answer its question, stop it.
// Refreshes every two seconds while open, without repainting under the cursor while you type.
const HD = { data: null, sel: "", detail: null, agent: "cascade", task: "", msg: "", timer: 0, busy: "" };
const hdLed = s => s === "working" ? "running" : s === "waiting" ? "waiting" : s === "done" ? "exited" : "failed";
const hdTyping = () => { const a = document.activeElement; return a && pageEl.contains(a) && /^(TEXTAREA|INPUT|SELECT)$/.test(a.tagName); };
async function hdLoad() {
  try { HD.data = await call("herd_list"); } catch (e) { HD.data = { error: String(e && e.message || e) }; }
  if (!HD.sel && HD.data.helpers && HD.data.helpers.length) HD.sel = HD.data.helpers[0].helper.id;
  if (HD.sel) { try { HD.detail = await call("herd_detail", { id: HD.sel }); } catch { HD.detail = null; HD.sel = ""; } } else HD.detail = null;
  if (V.page === "helpers" && !hdTyping()) repaint();
  clearTimeout(HD.timer);
  HD.timer = setTimeout(() => { if (V.page === "helpers") hdLoad(); }, 2000);
}
PAGES.helpers = {
  open() { this.paint(); hdLoad(); },
  paint() {
    const d = HD.data;
    if (!d) { pageEl.innerHTML = `<div class="page-in">${head("Helpers", "")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    if (d.error) { pageEl.innerHTML = `<div class="page-in">${head("Helpers", "")}<div class="p-empty">${esc(d.error)}</div></div>`; return; }
    const helpers = d.helpers || [], count = s => helpers.filter(x => x.helper.status === s).length;
    const chip = (label, value) => `<span class="sx-chip"><b>${value}</b>${label}</span>`;
    const row = ({ helper: h, last }) => `<button class="hd-row${h.id === HD.sel ? " on" : ""}" data-hd-sel="${esc(h.id)}"><i class="sx-led ${hdLed(h.status)}"></i><span class="hd-main"><b>${esc(h.id)}</b><span class="hd-task">${esc(h.task.split("\n")[0])}</span>${last ? `<span class="hd-last">${esc(last.text.split("\n").filter(Boolean).pop() || "")}</span>` : ""}</span><span class="hd-st">${esc(h.status === "waiting" ? "needs you" : h.status)}<br><small>${esc(h.agent)} · ${sxAgo(h.updated)}</small></span></button>`;
    const x = HD.detail, h = x && x.helper;
    const rep = p => `<div class="hd-rep ${esc(p.kind)}"><div class="hd-rep-h">${p.kind === "question" ? "Question" : p.kind === "failed" ? "Failed" : p.kind === "note" ? "Update" : "Report"}<span>${sxAgo(p.at)} ago</span></div><div class="hd-rep-t">${esc(p.text)}</div></div>`;
    const detail = !h ? `<p class="hint">Start a helper; its reports and output show here.</p>` : `<div class="sx-row"><i class="sx-led ${hdLed(h.status)}"></i><b>${esc(h.id)} · ${esc(h.agent)}</b><span class="sx-st">${esc(h.status)}${h.turns ? ` · ${h.turns} turn${h.turns === 1 ? "" : "s"}` : ""}</span>${h.alive ? `<button class="btn sm" data-hd="stop">Stop</button>` : `<button class="btn sm" data-hd="remove">Remove</button>`}</div>
<div class="hd-task-full">${esc(h.task)}</div>
${h.status === "waiting" ? `<div class="p-row"><button class="btn primary" data-hd-say="allow">Allow</button><button class="btn" data-hd-say="deny">Deny</button></div>` : ""}
<div class="p-row"><input class="p-input" id="hdMsg" placeholder="${h.alive ? "Steer it or answer its question" : "Send a follow-up; it picks up where it left off"}" value="${esc(HD.msg)}"><button class="btn" data-hd="send" ${HD.busy ? "disabled" : ""}>Send</button></div>
${(x.reports || []).slice().reverse().map(rep).join("") || `<p class="hint">No reports yet.</p>`}
${x.log ? `<div class="p-sec">Output</div><pre class="hd-log">${esc(x.log.slice(-20000))}</pre>` : ""}`;
    const agents = (d.agents || []).map(a => `<option value="${esc(a.id)}"${a.id === HD.agent ? " selected" : ""}${a.installed ? "" : " disabled"}>${a.id === "cascade" ? "Cascade" : a.id === "claude" ? "Claude Code" : "Codex"}${a.installed ? "" : " (not installed)"}</option>`).join("");
    pageEl.innerHTML = `<div class="page-in">${head("Helpers", "Agents that work in the background on a task of their own and report back. Your assistant can start them too, and so can a terminal: cascade herd run \"task\".")}
<div class="sx-chips">${chip("working", count("working"))}${chip("need you", count("waiting"))}${chip("done", count("done"))}${chip("helpers", helpers.length)}</div>
<div class="hd-two"><div><div class="p-sec">New helper</div>
<textarea class="p-input" id="hdTask" rows="3" placeholder="Write tests for src/parser.rs and make them pass">${esc(HD.task)}</textarea>
<div class="p-row"><select class="p-input" id="hdAgent">${agents}</select><button class="btn primary" data-hd="start" ${HD.busy ? "disabled" : ""}>Start</button></div>
${HD.busy ? `<p class="hint">${esc(HD.busy)}…</p>` : ""}
<div class="hd-list">${helpers.map(row).join("") || `<p class="hint">No helpers yet.</p>`}</div></div>
<div class="hd-detail">${detail}</div></div></div>`;
  },
};
pageEl.addEventListener("input", e => {
  if (V.page !== "helpers") return;
  if (e.target.id === "hdTask") HD.task = e.target.value;
  if (e.target.id === "hdMsg") HD.msg = e.target.value;
  if (e.target.id === "hdAgent") HD.agent = e.target.value;
});
pageEl.addEventListener("keydown", e => { if (V.page === "helpers" && e.key === "Enter" && e.target.id === "hdMsg") { e.preventDefault(); const b = pageEl.querySelector('[data-hd="send"]'); if (b) b.click(); } });
pageEl.addEventListener("click", async e => {
  if (V.page !== "helpers") return;
  const t = e.target.closest("[data-hd],[data-hd-sel],[data-hd-say]");
  if (!t) return;
  const work = async (label, fn) => { HD.busy = label; repaint(); try { await fn(); } catch (err) { fail(err); } finally { HD.busy = ""; hdLoad(); } };
  const say = text => work("Sending", async () => { await call("herd_send", { id: HD.sel, message: text }); HD.msg = ""; });
  if (t.dataset.hdSel) { HD.sel = t.dataset.hdSel; HD.msg = ""; return hdLoad(); }
  if (t.dataset.hdSay) return say(t.dataset.hdSay);
  const k = t.dataset.hd;
  if (k === "start") { const task = HD.task.trim(); if (task) work("Starting", async () => { const h = await call("herd_start", { agent: HD.agent, task }); HD.sel = h.id; HD.task = ""; }); }
  else if (k === "send") { const text = HD.msg.trim(); if (text && HD.sel) say(text); }
  else if (k === "stop") work("Stopping", () => call("herd_stop", { id: HD.sel }));
  else if (k === "remove") work("Removing", async () => { await call("herd_remove", { id: HD.sel }); HD.sel = ""; });
});

// ---------------------------------------------------------------- code graph
const CG = { fresh: null, hits: null, query: "", trace: null, impact: null, map: null, busy: "" };
PAGES.graph = {
  async open() { this.paint(); try { CG.fresh = await call("graph_status"); } catch (e) { CG.fresh = { error: String(e && e.message || e) }; } if (V.page === "graph") this.paint(); },
  paint() {
    const f = CG.fresh;
    const node = n => `<div class="rs-file"><span class="rs-tag">${esc((n.kind || "")[0] || "")}</span><code>${esc(n.qualified || n.name)}</code><span class="hint">${esc(n.path)}:${n.line}</span><button class="btn sm" data-cg-trace="${esc(n.qualified || n.name)}" data-dir="callers">Callers</button><button class="btn sm" data-cg-trace="${esc(n.qualified || n.name)}" data-dir="callees">Calls</button></div>`;
    pageEl.innerHTML = `<div class="page-in">${head("Code graph", "Symbols, calls and files in the workspace, indexed on this computer so the assistant reads the right code first.", `<button class="btn" data-cg="impact">Impact of my changes</button><button class="btn" data-cg="map">Repository map</button><button class="btn" data-cg="clear">Rebuild</button>`)}
${!f ? `<div class="p-empty">Indexing…</div>` : f.error ? `<div class="p-empty">${esc(f.error)}</div>${window.CascadeWeb ? `<div class="p-row"><button class="btn primary" data-cg="open">Open folder</button></div>` : ""}` : `<div class="rs-kv"><span>${f.files} files</span><span>${f.symbols} symbols</span><span>${f.added} added, ${f.changed} changed, ${f.removed} removed</span><span>${f.millis} ms</span>${f.truncated ? "<span>Truncated</span>" : ""}</div>`}
<div class="p-row"><input class="p-input" id="cgQuery" style="flex:1" placeholder="Find code: a question, a symbol or a pattern" value="${esc(CG.query)}"><button class="btn primary" data-cg="find">Find</button><button class="btn" data-cg="grep">Text search</button></div>
${CG.busy ? `<p class="hint">${esc(CG.busy)}…</p>` : ""}
${CG.hits ? `<div class="p-sec">Results</div><div class="rs-files">${CG.hits.map(h => h.node ? node(h.node) : `<div class="rs-file"><code>${esc(h.path || "")}:${esc(h.line || "")}</code><span class="hint">${esc(h.text || "")}</span></div>`).join("") || `<p class="hint">Nothing found.</p>`}</div>` : ""}
${CG.trace ? `<div class="p-sec">${esc(CG.trace.title)}</div><div class="rs-pre">${esc(JSON.stringify(CG.trace.data, null, 2))}</div>` : ""}
${CG.impact ? `<div class="p-sec">Impact: ${CG.impact.changed_symbols} changed symbols</div><div class="rs-files">${CG.impact.affected.map(a => node(a.node)).join("") || `<p class="hint">Nothing else depends on the changes.</p>`}</div>` : ""}
${CG.map ? `<div class="p-sec">Repository map</div><div class="rs-pre">${esc(CG.map)}</div>` : ""}</div>`;
  },
};
pageEl.addEventListener("input", e => { if (V.page === "graph" && e.target.id === "cgQuery") CG.query = e.target.value; });
pageEl.addEventListener("keydown", e => { if (V.page === "graph" && e.target.id === "cgQuery" && e.key === "Enter") $('[data-cg="find"]').click(); });
pageEl.addEventListener("click", async e => {
  if (V.page !== "graph") return;
  const t = e.target.closest("[data-cg],[data-cg-trace]");
  if (!t) return;
  const run = async (label, work) => { CG.busy = label; repaint(); try { await work(); } catch (err) { fail(err); } CG.busy = ""; repaint(); };
  const what = t.dataset.cg;
  if (t.dataset.cgTrace) return run("Tracing", async () => { const data = await call("graph_trace", { symbol: t.dataset.cgTrace, direction: t.dataset.dir === "callers" ? "callers" : "callees", depth: 2 }); CG.trace = { title: `${t.dataset.dir === "callers" ? "Callers of" : "Calls from"} ${t.dataset.cgTrace}`, data }; });
  if (what === "find" && CG.query.trim()) return run("Searching", async () => { CG.hits = await call("graph_find", { question: CG.query, limit: 30 }); });
  if (what === "grep" && CG.query.trim()) return run("Searching", async () => { const r = await call("graph_grep", { pattern: CG.query, limit: 50 }); CG.hits = (r.groups || []).flatMap(g => g.hits.map(h => ({ path: g.path, line: h.line, text: h.text }))); });
  if (what === "impact") return run("Working out the impact", async () => { CG.impact = await call("graph_impact", { paths: null }); });
  if (what === "map") return run("Drawing the map", async () => { CG.map = await call("graph_map", { tokens: 2000 }); });
  if (what === "open") return run("Indexing", async () => { await call("pick_folder"); CG.fresh = await call("graph_status"); });
  if (what === "clear") return run("Rebuilding", async () => { await call("graph_clear"); CG.fresh = await call("graph_status"); });
});

// ---------------------------------------------------------------- scrapbox
const SB = { list: null, query: "", page: null, editing: false };
async function sbLoad() {
  try { SB.list = SB.query.trim() ? await call("scrapbox_search", { query: SB.query, limit: 100 }) : await call("scrapbox_list"); } catch (e) { SB.list = []; fail(e); }
  if (V.page === "scrapbox") repaint();
}
async function sbOpen(name) { try { SB.page = await call("scrapbox_page", { title: name }); SB.editing = false; } catch (e) { fail(e); } repaint(); }
const linked = text => esc(text).replace(/\[\[?([^\]\n]+?)\]?\]/g, (_, t) => `<span class="rs-link" data-sb-open="${t}">${t}</span>`).replace(/(^|\s)#([\p{L}\d_-]+)/gu, '$1<span class="rs-link" data-sb-tag="$2">#$2</span>');
PAGES.scrapbox = {
  open() { SB.page = null; this.paint(); sbLoad(); },
  paint() {
    const p = SB.page && SB.page.page;
    const list = SB.list;
    pageEl.innerHTML = `<div class="page-in">${head("Scrapbox", "Linked pages with [[links]] and #tags, sealed on this computer.", `<button class="btn primary" data-sb="new">${ti("tPlus", 15)}New page</button>`)}
<div class="rs-two"><div>
<input class="p-input" id="sbQuery" placeholder="Search pages" value="${esc(SB.query)}" style="width:100%;margin-bottom:10px">
${list === null ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : `<div class="rs-files">${list.map(x => `<div class="rs-file" data-sb-open="${esc(x.title)}" style="cursor:default">${x.pinned ? "★ " : ""}<code style="font-family:inherit">${esc(x.title)}</code><span class="hint">${esc(new Date(x.updated).toLocaleDateString())}</span></div>`).join("") || `<p class="hint">No pages.</p>`}</div>`}
</div><div>
${SB.editing ? `<input class="p-input" id="sbTitle" style="width:100%;margin-bottom:8px" placeholder="Title" value="${esc(p ? p.title : "")}"><textarea class="p-input" id="sbText" rows="16" style="width:100%">${esc(p ? p.text : "")}</textarea><div class="p-row"><button class="btn primary" data-sb="save">Save</button><button class="btn" data-sb="cancel">Cancel</button></div>`
  : p ? `<div class="p-row"><h3 style="flex:1;margin:0">${esc(p.title)}</h3><button class="btn sm" data-sb="edit">Edit</button><button class="btn sm" data-sb="rename">Rename</button><button class="btn sm" data-sb="pin">${p.pinned ? "Unpin" : "Pin"}</button><button class="btn sm" data-sb="delete">Delete</button></div>
<div style="white-space:pre-wrap;line-height:1.6;margin:12px 0">${linked(p.text)}</div>
${SB.page.backlinks.length ? `<div class="p-sec">Linked from</div><div class="rs-kv">${SB.page.backlinks.map(b => `<span class="rs-link" data-sb-open="${esc(b.title)}">${esc(b.title)}</span>`).join("")}</div>` : ""}
${SB.page.empty_links.length ? `<div class="p-sec">Pages not written yet</div><div class="rs-kv">${SB.page.empty_links.map(t => `<span class="rs-link" data-sb-new="${esc(t)}">${esc(t)}</span>`).join("")}</div>` : ""}`
  : `<div class="p-empty">Pick a page, or start a new one.</div>`}
</div></div></div>`;
  },
};
let sbTimer = 0;
pageEl.addEventListener("input", e => { if (V.page === "scrapbox" && e.target.id === "sbQuery") { SB.query = e.target.value; clearTimeout(sbTimer); sbTimer = setTimeout(async () => { await sbLoad(); const box = $("#sbQuery"); if (box) { box.focus(); box.setSelectionRange(box.value.length, box.value.length); } }, 250); } });
pageEl.addEventListener("click", async e => {
  if (V.page !== "scrapbox") return;
  const t = e.target.closest("[data-sb],[data-sb-open],[data-sb-tag],[data-sb-new]");
  if (!t) return;
  const d = t.dataset, p = SB.page && SB.page.page;
  try {
    if (d.sbOpen) return sbOpen(d.sbOpen);
    if (d.sbTag) { SB.query = "#" + d.sbTag; return sbLoad(); }
    if (d.sbNew || d.sb === "new") { SB.page = d.sbNew ? { page: { title: d.sbNew, text: "" }, backlinks: [], empty_links: [] } : null; SB.editing = true; return repaint(); }
    if (d.sb === "edit") { SB.editing = true; return repaint(); }
    if (d.sb === "cancel") { SB.editing = false; return repaint(); }
    if (d.sb === "save") { const name = $("#sbTitle").value.trim(); if (!name) { note("Give the page a title"); return; } SB.page = await call("scrapbox_put", { title: name, text: $("#sbText").value }); SB.editing = false; await sbLoad(); return; }
    if (!p) return;
    if (d.sb === "rename") { const to = (prompt("New title", p.title) || "").trim(); if (!to || to === p.title) return; await call("scrapbox_rename", { from: p.title, to, update_links: true }); await sbOpen(to); await sbLoad(); }
    else if (d.sb === "pin") { await call("scrapbox_pin", { title: p.title, pinned: !p.pinned }); await sbOpen(p.title); await sbLoad(); }
    else if (d.sb === "delete") { if (!confirm(`Delete "${p.title}"?`)) return; await call("scrapbox_delete", { title: p.title }); SB.page = null; await sbLoad(); }
  } catch (err) { fail(err); }
});

// ---------------------------------------------------------------- mods
const MD = { catalog: null };
async function mdLoad() { try { MD.catalog = await call("mods_list"); } catch (e) { MD.catalog = { available: false, mods: [], errors: [String(e)] }; } if (V.page === "mods") repaint(); }
PAGES.mods = {
  open() { this.paint(); mdLoad(); },
  paint() {
    const c = MD.catalog;
    pageEl.innerHTML = `<div class="page-in">${head("Mods", "Declarative cascade-mod.toml files that add model layouts, themes and prompt fragments. Mods never run code and never get permissions.", `<button class="btn" data-md="template">Copy the template</button><button class="btn primary" data-md="install">${ti("tPlus", 15)}Install a mod</button>`)}
${c && !c.available ? `<div class="p-card" style="margin-bottom:14px"><p class="hint" style="margin:0">Engine mods are off. Mods that only add themes still install; turn on Settings ▸ Developer ▸ Developer mode and Engine mods for the rest.</p></div>` : ""}
${!c ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : c.mods.length ? `<div class="p-cards">${c.mods.map(m => `<article class="p-card"><div class="p-row"><h3 style="flex:1">${esc(m.manifest.mod.name || m.manifest.mod.id)}</h3><button class="p-switch${m.enabled ? " on" : ""}" data-md-on="${esc(m.manifest.mod.id)}" title="Use this mod"><i></i></button></div><p class="hint">${esc(m.manifest.mod.description || "")}</p><div class="p-meta"><span>${esc(m.manifest.mod.id)}</span><span>· v${esc(m.manifest.mod.version)}</span></div><div class="p-row" style="margin-top:auto"><button class="btn sm" data-md-remove="${esc(m.manifest.mod.id)}">Remove</button></div></article>`).join("")}</div>` : `<div class="p-empty">No mods installed.</div>`}
${c && c.errors.length ? `<div class="p-sec">Not loaded</div>${c.errors.map(x => `<p class="hint">${esc(x)}</p>`).join("")}` : ""}</div>`;
  },
};
pageEl.addEventListener("click", async e => {
  if (V.page !== "mods") return;
  const t = e.target.closest("[data-md],[data-md-on],[data-md-remove]");
  if (!t) return;
  const d = t.dataset;
  try {
    if (d.md === "install") {
      const made = await call("mods_import");
      if (made) note("Mod installed");
    } else if (d.md === "template") {
      const text = await call("mods_template");
      try { await navigator.clipboard.writeText(text); note("Template copied: save it as cascade-mod.toml"); } catch { prompt("Save this as cascade-mod.toml", text); }
    } else if (d.mdOn) {
      const m = MD.catalog.mods.find(x => x.manifest.mod.id === d.mdOn);
      MD.catalog = await call("mods_set", { id: d.mdOn, on: !m.enabled });
    } else if (d.mdRemove) {
      if (!confirm("Remove this mod?")) return;
      await call("mods_remove", { id: d.mdRemove });
    }
  } catch (err) { fail(err); }
  mdLoad();
});
})();
