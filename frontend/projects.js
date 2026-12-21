// Projects, as in a desktop app: a place for related chats with its own instructions, knowledge files and
// memory. A "Projects" button sits under New chat; a project page edits it, lists its chats and starts new ones in
// it; a chip above the composer shows which project the open chat belongs to.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
let projects = [];
const TEXT_TYPES = /\.(txt|md|markdown|csv|tsv|json|ya?ml|toml|xml|html?|css|js|ts|tsx|jsx|py|rs|go|java|kt|swift|c|h|cpp|hpp|cs|rb|php|sh|sql|log|ini|cfg)$/i;

document.head.insertAdjacentHTML("beforeend", `<style>
.proj-list{display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:10px}
.proj-card{border:1px solid var(--line);border-radius:12px;padding:12px 14px;cursor:pointer;background:var(--panel);display:grid;gap:4px;text-align:left}
.proj-card:hover{border-color:var(--accent)}.proj-card b{color:var(--heading)}.proj-card span{font-size:12px;color:var(--text-3)}
.proj-row{display:flex;align-items:center;gap:8px;padding:6px 0;border-bottom:1px solid var(--line-2)}
.proj-row .grow{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
#projectChip{display:inline-flex;align-items:center;gap:6px;margin:0 0 6px;padding:3px 10px;border-radius:999px;border:1px solid var(--line);background:var(--panel);font-size:12px;color:var(--text-2);cursor:pointer}
#projectChip b{color:var(--heading);font-weight:600}
</style>`);

async function refresh() {
  try { projects = await call("projects_list"); } catch (e) { fail(e); projects = []; }
  return projects;
}
const byId = id => projects.find(p => p.id === id);
B.projects = { refresh, byId, list: () => projects };

// The project rides along with every message; a new chat started from a project page belongs to it.
const baseSend = window.send;
window.send = function () {
  const c = conv();
  if (!c && S.nextProject) {
    const text = input.value.trim();
    if (text || S.files.length) {
      // Create the pending chat here so it carries the project to send_message.
      const pending = { id: "pending-" + Date.now(), mode: S.mode, title: (text || S.files[0].name).slice(0, 42), group: "Today", time: "now", msgs: [], persisted: false, loaded: true, project: S.nextProject };
      S.nextProject = null;
      S.convs.unshift(pending); S.active = pending.id;
    }
  }
  return baseSend.apply(this, arguments);
};

function chip() {
  let el = $("#projectChip");
  const composer = $("#composer");
  if (!composer) return;
  if (!el) {
    composer.insertAdjacentHTML("beforebegin", `<button id="projectChip" hidden title="Open the project"></button>`);
    el = $("#projectChip");
    el.onclick = () => { const id = el.dataset.id; if (id) openProject(id); };
  }
  const c = conv(), id = (c && c.project) || (!c && S.nextProject) || null, p = id && byId(id);
  el.hidden = !p;
  if (p) { el.dataset.id = p.id; el.innerHTML = `${ic("folder")}<span>Project</span><b>${esc(p.name)}</b>`; }
}
B.paintProjectChip = chip;

function listPage() {
  const live = projects.filter(p => !p.archived), archived = projects.filter(p => p.archived);
  const card = p => `<button class="proj-card" data-open="${esc(p.id)}"><b>${p.pinned ? "★ " : ""}${esc(p.name)}</b><span>${esc(p.description || "No description")}</span><span>${p.files.length} files · ${S.convs.filter(c => c.project === p.id).length} chats</span></button>`;
  openModal(`<section class="settings" role="dialog" aria-label="Projects" style="width:760px"><div class="settings-main"><div class="settings-head"><h2>Projects</h2><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body">
<div class="hint" style="margin:0 0 10px">A project keeps related chats together with its own instructions, files every chat in it can read, and a memory of plans and decisions.</div>
<div class="flex" style="gap:8px;margin-bottom:14px"><input class="input" id="projName" placeholder="New project name" style="flex:1"><input class="input" id="projDesc" placeholder="What it is for (optional)" style="flex:1.4"><button class="btn primary" id="projCreate">Create</button></div>
${live.length ? `<div class="proj-list">${live.map(card).join("")}</div>` : `<div class="hint">No projects yet.</div>`}
${archived.length ? `<h3 style="margin:16px 0 6px">Archived</h3><div class="proj-list">${archived.map(card).join("")}</div>` : ""}
</div></div></section>`);
  $("#projCreate").onclick = async () => {
    const name = $("#projName").value.trim(); if (!name) { toast("Name the project"); return; }
    try { const p = await call("project_create", { name, description: $("#projDesc").value.trim() || null }); await refresh(); openProject(p.id); } catch (e) { fail(e); }
  };
  $("#projName").onkeydown = e => { if (e.key === "Enter") $("#projCreate").click(); };
  document.querySelectorAll("[data-open]").forEach(b => b.onclick = () => openProject(b.dataset.open));
}

function readFile(file) {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onerror = () => reject(new Error("could not read " + file.name));
    if (TEXT_TYPES.test(file.name) || (file.type || "").startsWith("text/")) { r.onload = () => resolve({ text: String(r.result) }); r.readAsText(file); }
    else { r.onload = () => resolve({ data: String(r.result).split(",")[1] || "" }); r.readAsDataURL(file); }
  });
}

async function openProject(id) {
  await refresh();
  const p = byId(id);
  if (!p) { toast("That project is gone"); return; }
  let notes = [];
  try { notes = await call("project_notes", { id }); } catch (_) {}
  const chats = S.convs.filter(c => c.project === id);
  const current = conv();
  openModal(`<section class="settings" role="dialog" aria-label="${esc(p.name)}" style="width:760px"><div class="settings-main"><div class="settings-head"><h2>${esc(p.name)}</h2><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body">
<div class="flex" style="gap:8px;margin-bottom:10px"><button class="btn primary" id="projNewChat">${ic("plus")} New chat in this project</button>${current && current.persisted !== false && current.project !== id ? `<button class="btn" id="projMoveHere">Move the open chat here</button>` : ""}<span style="flex:1"></span><button class="btn" id="projBack">All projects</button></div>
<div class="flex" style="gap:8px"><input class="input" id="projEditName" value="${esc(p.name)}" style="flex:1"><input class="input" id="projEditDesc" value="${esc(p.description)}" placeholder="Description" style="flex:1.4"></div>
<h3 style="margin:14px 0 4px">Instructions</h3>
<div class="hint" style="margin:0 0 6px">How the assistant should work in this project: tone, audience, format, what to always or never do.</div>
<textarea class="input" id="projInstr" rows="5" style="width:100%">${esc(p.instructions)}</textarea>
<div class="flex" style="gap:8px;margin-top:6px"><button class="btn" id="projSave">Save</button><label class="flex" style="gap:6px;align-items:center"><input type="checkbox" id="projPin" ${p.pinned ? "checked" : ""}>Pinned</label><label class="flex" style="gap:6px;align-items:center"><input type="checkbox" id="projArch" ${p.archived ? "checked" : ""}>Archived</label><span style="flex:1"></span><button class="btn danger" id="projDelete">Delete project</button></div>
<h3 style="margin:16px 0 4px">Files (${p.files.length})</h3>
<div class="hint" style="margin:0 0 6px">Every chat here can read them; long files are searched for the parts that fit the question. Text, Markdown, code, PDF, Word, slides and sheets.</div>
${p.files.map(f => `<div class="proj-row"><span class="grow">${esc(f.name)}</span><span class="hint" style="margin:0">${(f.chars / 1000).toFixed(1)}k chars</span><button class="icon-btn" data-file-del="${esc(f.name)}" title="Remove">${ic("trash")}</button></div>`).join("")}
<label class="btn" style="margin-top:8px;display:inline-flex">${ic("upload")} Add files<input type="file" id="projFiles" multiple hidden></label>
<h3 style="margin:16px 0 4px">Chats (${chats.length})</h3>
${chats.length ? chats.map(c => `<div class="proj-row" data-chat="${esc(c.id)}" style="cursor:pointer"><span class="grow">${esc(c.title)}</span><span class="hint" style="margin:0">${esc(c.time || "")}</span><button class="icon-btn" data-chat-out="${esc(c.id)}" title="Remove from the project">${ic("x")}</button></div>`).join("") : `<div class="hint">No chats yet.</div>`}
<h3 style="margin:16px 0 4px">Memory (${notes.length})</h3>
${notes.length ? notes.slice(-12).reverse().map(n => `<div class="proj-row"><span class="hint" style="margin:0;width:70px">${esc(n.kind)}</span><span class="grow">${esc(n.title)}</span></div>`).join("") : `<div class="hint">Plans, decisions and digests the assistant saves in this project's chats appear here.</div>`}
</div></div></section>`);
  const save = async change => { try { await call("project_update", { id, change }); await refresh(); chip(); } catch (e) { fail(e); } };
  $("#projBack").onclick = async () => { await refresh(); listPage(); };
  $("#projNewChat").onclick = () => { closeModal(); S.active = null; S.nextProject = id; newChat(); chip(); toast("New chat in " + p.name); };
  const move = $("#projMoveHere");
  if (move) move.onclick = async () => { try { const s = await call("session_set_project", { id: current.id, project: id }); current.project = s.project || id; toast("Moved to " + p.name); openProject(id); chip(); } catch (e) { fail(e); } };
  $("#projSave").onclick = async () => { await save({ name: $("#projEditName").value, description: $("#projEditDesc").value, instructions: $("#projInstr").value }); toast("Saved"); };
  $("#projPin").onchange = e => save({ pinned: e.target.checked });
  $("#projArch").onchange = e => save({ archived: e.target.checked });
  $("#projDelete").onclick = async () => {
    if (!confirm(`Delete the project "${p.name}"? Its chats stay, outside any project.`)) return;
    try { await call("project_remove", { id }); for (const c of chats) c.project = null; await refresh(); listPage(); chip(); } catch (e) { fail(e); }
  };
  $("#projFiles").onchange = async e => {
    const files = [...e.target.files];
    for (const f of files) {
      if (f.size > 25 * 1048576) { toast(f.name + " is larger than 25 MB"); continue; }
      try { const body = await readFile(f); await call("project_add_file", { id, name: f.name, text: body.text ?? null, data: body.data ?? null }); }
      catch (err) { fail(err); }
    }
    openProject(id);
  };
  document.querySelectorAll("[data-file-del]").forEach(b => b.onclick = async () => { try { await call("project_remove_file", { id, name: b.dataset.fileDel }); openProject(id); } catch (e) { fail(e); } });
  document.querySelectorAll("[data-chat]").forEach(row => row.onclick = ev => {
    if (ev.target.closest("[data-chat-out]")) return;
    const c = S.convs.find(x => x.id === row.dataset.chat); if (!c) return;
    closeModal(); if (c.mode !== S.mode) setMode(c.mode, () => { S.active = c.id; }); else { S.active = c.id; renderAll(); }
  });
  document.querySelectorAll("[data-chat-out]").forEach(b => b.onclick = async () => {
    try { await call("session_set_project", { id: b.dataset.chatOut, project: null }); const c = S.convs.find(x => x.id === b.dataset.chatOut); if (c) c.project = null; openProject(id); chip(); } catch (e) { fail(e); }
  });
}
B.openProject = openProject;
B.projectsPage = async () => { await refresh(); listPage(); };

const newChatBtn = $("#newChat");
if (newChatBtn) {
  newChatBtn.insertAdjacentHTML("afterend", `<button class="new-chat" id="projectsOpen" style="margin-top:6px">${ic("folder")}Projects</button>`);
  $("#projectsOpen").onclick = async () => { await refresh(); listPage(); };
  newChatBtn.onclick = () => { S.nextProject = null; newChat(); chip(); };
}

refresh().then(chip);
})();
