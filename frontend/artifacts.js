(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
if (typeof P === "object" && !P.window) P.window = '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18"/>';

const origin = scheme => /Windows/.test(navigator.userAgent) ? `http://${scheme}.localhost/` : `${scheme}://localhost/`;
const sessionOf = c => c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null;
const LABEL = { html: "App", markdown: "Document", code: "Code", svg: "Image", mermaid: "Diagram", json: "Data", csv: "Table", text: "Text" };
const view = { list: [], current: null, content: "", mode: "preview", doc: null };

$("#filePanel").insertAdjacentHTML("afterend", `<aside class="file-panel" id="artPanel" hidden style="width:min(640px,48vw)"><div class="panel-head"><strong id="artTitle">Artifacts</strong><span class="grow"></span><span id="artTools" class="flex" style="gap:6px"></span><button class="icon-btn" id="artClose" title="Close">${ic("x")}</button></div><div class="files" id="artBody" style="padding:0;display:flex;flex-direction:column;min-height:0;flex:1"></div><div class="file-foot" id="artFoot"></div></aside>`);
$("#filesBtn").insertAdjacentHTML("beforebegin", `<button class="icon-btn" id="artBtn" title="Artifacts in this chat">${ic("window")}</button>`);
const panel = $("#artPanel"), body = $("#artBody"), tools = $("#artTools"), foot = $("#artFoot"), btn = $("#artBtn");

function others(open) {
  ["#filePanel", "#studyPanel", "#meshPanel"].forEach(s => { const p = $(s); if (p && open) p.hidden = true; });
  ["#filesBtn", "#studyBtn", "#meshBtn"].forEach(s => { const b = $(s); if (b && open) b.classList.remove("active"); });
}
function show(open) {
  panel.hidden = !open;
  btn.classList.toggle("active", open);
  if (open) others(true);
}
["#filesBtn", "#studyBtn", "#meshBtn"].forEach(s => { const b = $(s); if (b) b.addEventListener("click", () => { if (!panel.hidden) show(false); }); });

function csvTable(text) {
  const rows = text.trim().split(/\r?\n/).slice(0, 500).map(line => {
    const out = []; let cur = "", quoted = false;
    for (let i = 0; i < line.length; i++) {
      const ch = line[i];
      if (quoted) { if (ch === '"' && line[i + 1] === '"') { cur += '"'; i++; } else if (ch === '"') quoted = false; else cur += ch; }
      else if (ch === '"') quoted = true; else if (ch === ",") { out.push(cur); cur = ""; } else cur += ch;
    }
    out.push(cur);
    return out;
  });
  const [head, ...rest] = rows;
  return `<div style="overflow:auto;padding:12px"><table style="border-collapse:collapse;font-size:12.5px;width:100%"><thead><tr>${(head || []).map(h => `<th style="text-align:left;padding:6px 8px;border-bottom:1px solid var(--line);position:sticky;top:0;background:var(--panel)">${esc(h)}</th>`).join("")}</tr></thead><tbody>${rest.map(r => `<tr>${r.map(c => `<td style="padding:5px 8px;border-bottom:1px solid var(--line-2)">${esc(c)}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`;
}

function paintList() {
  $("#artTitle").textContent = "Artifacts";
  tools.innerHTML = "";
  body.innerHTML = view.list.length ? `<div style="padding:12px;display:grid;gap:8px">${view.list.map(a => `<button class="btn sw-choice" data-art-open="${esc(a.id)}" style="display:grid;gap:2px;height:auto;padding:10px 12px;text-align:left"><b>${esc(a.title)}</b><span class="sw-sub">${LABEL[a.kind] || a.kind}${a.language ? " · " + esc(a.language) : ""} · version ${a.current} of ${a.versions.length}</span></button>`).join("")}</div>` : `<div class="empty-list" style="padding:24px">No artifacts in this chat yet. Ask for a page, app, document or diagram and it appears here.</div>`;
  foot.textContent = `${view.list.length} artifact${view.list.length === 1 ? "" : "s"}`;
}

function paintArtifact() {
  const a = view.current;
  if (!a) { paintList(); return; }
  $("#artTitle").textContent = a.title;
  const visual = a.kind === "html" || a.kind === "svg";
  const versions = a.versions.length > 1 ? `<select class="sw-other" data-art-version style="width:auto;height:28px">${a.versions.slice().reverse().map(v => `<option value="${v.number}"${v.number === view.version ? " selected" : ""}>v${v.number}</option>`).join("")}</select>` : "";
  tools.innerHTML = `${visual ? `<div class="seg"><button data-art-mode="preview" class="${view.mode === "preview" ? "active" : ""}">Preview</button><button data-art-mode="code" class="${view.mode === "code" ? "active" : ""}">Code</button></div>` : ""}${versions}<button class="icon-btn" data-art-copy title="Copy">${ic("copy")}</button><button class="icon-btn" data-art-save title="Save as a file">${ic("download")}</button><button class="icon-btn" data-art-back title="All artifacts">${ic("arrowLeft")}</button>`;
  if (visual && view.mode === "preview") {
    body.innerHTML = `<iframe title="${esc(a.title)}" sandbox="allow-scripts allow-modals allow-pointer-lock" referrerpolicy="no-referrer" style="flex:1;width:100%;min-height:0;border:0;background:#fff" src="${origin("artifact")}${encodeURIComponent(a.id)}/${view.version}"></iframe>`;
  } else if (a.kind === "markdown") {
    body.innerHTML = `<div class="bubble" style="padding:16px 18px;overflow:auto">${fmt(view.content)}</div>`;
  } else if (a.kind === "csv") {
    body.innerHTML = csvTable(view.content);
  } else {
    body.innerHTML = `<pre class="code" style="margin:0;padding:14px;overflow:auto;flex:1;white-space:pre">${esc(view.content)}</pre>`;
  }
  const v = a.versions.find(x => x.number === view.version);
  foot.textContent = `${LABEL[a.kind] || a.kind} · version ${view.version}${v ? " · " + new Date(v.at).toLocaleString() : ""}${a.kind === "mermaid" ? " · shown as source" : ""}`;
}

async function refresh() {
  const chat = sessionOf(conv());
  if (!chat) { view.list = []; return; }
  try { view.list = await call("artifact_list", { chat }); } catch (e) { view.list = []; }
}

async function openArtifact(id, version) {
  try {
    const got = await call("artifact_get", { id, version: version || null });
    view.current = got.artifact;
    view.content = got.content;
    view.version = version || got.artifact.current;
    view.doc = null;
    show(true);
    paintArtifact();
  } catch (e) { fail(e); }
}

async function openByTitle(title, kind) {
  await refresh();
  const hit = view.list.find(a => a.title.toLowerCase() === title.toLowerCase() && (!kind || a.kind === kind)) || view.list.find(a => a.title.toLowerCase() === title.toLowerCase());
  if (hit) { openArtifact(hit.id); return; }
  toast("This artifact is saved when the answer finishes");
}

async function openDocument(path, page) {
  try {
    const doc = await call("document_open", { path: path || null });
    if (!doc) return;
    view.doc = doc; view.current = null;
    show(true);
    $("#artTitle").textContent = doc.name;
    tools.innerHTML = "";
    body.innerHTML = `<iframe title="${esc(doc.name)}" style="flex:1;width:100%;min-height:0;border:0" src="${origin("document")}${doc.token}#page=${Math.max(1, +page || 1)}&view=FitH"></iframe>`;
    foot.textContent = `${(doc.bytes / 1048576).toFixed(1)} MB${page ? ` · page ${page}` : ""}`;
  } catch (e) { fail(e); }
}
B.openDocument = openDocument;

panel.addEventListener("click", e => {
  const t = e.target.closest("[data-art-open],[data-art-mode],[data-art-copy],[data-art-save],[data-art-back]");
  if (!t) return;
  if (t.dataset.artOpen) openArtifact(t.dataset.artOpen);
  else if (t.dataset.artMode) { view.mode = t.dataset.artMode; paintArtifact(); }
  else if (t.hasAttribute("data-art-copy")) { copyText(view.content); }
  else if (t.hasAttribute("data-art-save") && view.current) { const a = view.current; B.saveText(a.title, a.kind === "code" ? a.language : a.kind, view.content); }
  else if (t.hasAttribute("data-art-back")) { view.current = null; refresh().then(paintList); }
});
panel.addEventListener("change", e => { if (e.target.matches("[data-art-version]") && view.current) openArtifact(view.current.id, +e.target.value); });
$("#artClose").onclick = () => show(false);
btn.onclick = async () => {
  if (!panel.hidden) { show(false); return; }
  if (!sessionOf(conv())) { toast("Artifacts belong to a chat; send a message first"); return; }
  view.current = null; view.doc = null;
  await refresh(); show(true); paintList();
};

const card = (kind, title, lines, done) => `<div class="sw" style="cursor:${done ? "pointer" : "default"}" ${done ? `data-art-title="${esc(title)}" data-art-kind="${esc(kind)}" role="button" tabindex="0"` : ""}><div class="sw-head">${ic(kind === "html" ? "window" : kind === "svg" ? "image" : kind === "csv" || kind === "json" ? "database" : kind === "code" ? "code" : "file")}<span class="grow"><b>${esc(title)}</b><span class="sw-sub" style="display:block">${LABEL[kind] || kind} · ${lines} lines</span></span>${done ? `<span class="btn sm">Open</span>` : `<span class="sw-sub">Writing…</span>`}</div></div>`;

const baseFmt = window.fmt;
window.fmt = function (t) {
  const text = String(t || "");
  if (!/`{3,}(artifact|pdf)/.test(text)) return baseFmt(text);
  const cards = [];
  const hold = html => { cards.push(html); return `\n\nCASCADECARD${cards.length - 1}END\n\n`; };
  let rest = text.replace(/^(`{3,})artifact[ \t]+([a-z]+)(?::[\w+#-]+)?[ \t]*([^\n]*)\n([\s\S]*?)\n\1[ \t]*$/gm, (_, f, kind, title, content) => hold(card(kind.toLowerCase().replace(/^(md|doc|document)$/, "markdown").replace(/^(app|page|game)$/, "html"), (title || "Untitled").replace(/^"|"$/g, "").trim() || "Untitled", content.split("\n").length, true)));
  // unclosed fence: finished once streaming ends
  rest = rest.replace(/^(`{3,})artifact[ \t]+([a-z]+)(?::[\w+#-]+)?[ \t]*([^\n]*)\n([\s\S]*)$/m, (_, f, kind, title, content) => hold(card(kind.toLowerCase(), (title || "Untitled").replace(/^"|"$/g, "").trim() || "Untitled", content.split("\n").length, !S.typing)));
  rest = rest.replace(/^```pdf[ \t]*\n([\s\S]*?)\n```[ \t]*$/gm, (_, json) => {
    let spec = null; try { spec = JSON.parse(json); } catch (_) {}
    if (!spec || typeof spec.path !== "string") return _;
    const page = Math.max(1, parseInt(spec.page, 10) || 1);
    return hold(`<div class="sw" role="button" tabindex="0" data-pdf-path="${esc(spec.path)}" data-pdf-page="${page}" style="cursor:pointer"><div class="sw-head">${ic("file")}<span class="grow"><b>${esc(spec.path.split(/[\\/]/).pop())}</b><span class="sw-sub" style="display:block">Page ${page}${spec.note ? " · " + esc(String(spec.note).slice(0, 160)) : ""}</span></span><span class="btn sm">Open</span></div></div>`);
  });
  let html = baseFmt(rest);
  cards.forEach((c, i) => { html = html.replace(new RegExp(`(<p>)?CASCADECARD${i}END(</p>)?`), c); });
  return html;
};

$("#messages").addEventListener("click", e => {
  const a = e.target.closest("[data-art-title]");
  const p = e.target.closest("[data-pdf-path]");
  if (!a && !p) return;
  e.stopPropagation();
  if (a) openByTitle(a.dataset.artTitle, a.dataset.artKind);
  else openDocument(p.dataset.pdfPath, p.dataset.pdfPage);
}, true);

COMMANDS.splice(COMMANDS.length - 1, 0, ["/pdf", "Open a PDF in the side viewer"], ["/artifacts", "Show this chat's artifacts"]);
const baseRun = window.runCommand;
window.runCommand = function (c) {
  if (c === "/pdf") { input.value = ""; $("#commandMenu").hidden = true; autoGrow(); openDocument(null, 1); return; }
  if (c === "/artifacts") { input.value = ""; $("#commandMenu").hidden = true; autoGrow(); btn.click(); return; }
  baseRun(c);
};
const baseSend = window.send;
window.send = function () {
  const v = input.value.trim();
  if (/^\/pdf$/i.test(v)) { input.value = ""; autoGrow(); openDocument(null, 1); return; }
  if (/^\/artifacts$/i.test(v)) { input.value = ""; autoGrow(); btn.click(); return; }
  baseSend();
};

let lastSession = null;
const baseRender = window.renderAll;
window.renderAll = function () {
  baseRender.apply(this, arguments);
  const id = sessionOf(conv());
  btn.hidden = !id;
  if (id !== lastSession) { lastSession = id; view.current = null; view.doc = null; if (!id) show(false); else if (!panel.hidden) refresh().then(paintList); }
};
})();
