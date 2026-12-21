// This file is the 3D mesh panel. It lists the meshes generated for the current conversation, lets the user choose the provider (a local model or a remote service such as Meshy, Tripo or fal), sets size and detail, picks the animations for a character, and shows the model in a viewer. API keys for the services are entered from this panel.
//
//
// - `NAMES`, `LABELS`, `MAKERS`: display names of the providers.
// - `LOCAL_DETAIL` and `LOCAL_FACES`: detail and face count choices for local generation.
// - `FACES` and `DETAIL`: choices for remote generation.
// - `ACTIONS` and `PRESETS`: animation names, and the groups of animations for humanoid and quadruped rigs.
// - `cache`: meshes kept per conversation.
// - `view`: the panel state, including the selected mesh, the viewer and the current tool.
// - `show`, `stopViewer`, `current`: open and close the panel and its viewer.
// - `serviceRow`, `keyRow`, `makerRow`, `imageRow`: the rows that choose and configure each service.
// - `sizeText`: formats file sizes.
// - `reduced`: checks whether the user prefers reduced motion, and stops animation when they do.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const T = window.__TAURI__;
if (typeof P === "object" && !P.cube) P.cube = '<path d="M12 2.5 20.5 7v10L12 21.5 3.5 17V7z"/><path d="M3.5 7 12 11.5 20.5 7M12 11.5v10"/>';

const NAMES = { meshy: "Meshy", tripo: "Tripo" };
const LABELS = { meshy: "Meshy", tripo: "Tripo", cascade: "Cascade", local: "this computer", fal: "fal" };
const MAKERS = { local: "This computer", meshy: "Meshy", tripo: "Tripo", fal: "fal" };
const LOCAL_DETAIL = [[192, "Draft"], [256, "Standard"], [320, "Fine"], [384, "Finest"]];
const LOCAL_FACES = [[10000, "10k"], [40000, "40k"], [100000, "100k"], [300000, "300k"]];
const ACTIONS = { meshy: ["idle", "walk", "run", "jump", "dance", "wave"], tripo: ["idle", "walk", "run", "jump", "climb", "dive", "slash", "shoot", "hurt", "fall", "turn"] };
const cache = new Map();
const view = { selected: null, draft: null, keys: null, viewer: null, shown: null, tool: null, wire: false, stats: null, studio: null, busy: false, images: false, engines: null, fetching: {} };
const PRESETS = { humanoid: ["idle", "walk", "run", "jump", "wave", "dance"], quadruped: ["idle", "walk", "run"] };
const FACES = [[5000, "5k"], [10000, "10k"], [30000, "30k"], [60000, "60k"], [100000, "100k"], [200000, "200k"]];
const DETAIL = [[128, "Standard"], [176, "High"], [256, "Ultra"]];
const sessionOf = c => c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null;
const reduced = () => window.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches;

$("#filePanel").insertAdjacentHTML("afterend", `<aside class="file-panel" id="meshPanel" hidden><div class="panel-head"><strong>3D models</strong><button class="icon-btn" id="meshClose" title="Close">${ic("x")}</button></div><div class="files" id="meshBody" style="padding:12px;display:grid;gap:10px;align-content:start"></div><div class="file-foot" id="meshFoot"></div></aside>`);
$("#filesBtn").insertAdjacentHTML("beforebegin", `<button class="icon-btn" id="meshBtn" title="3D models in this chat">${ic("cube")}</button>`);
const panel = $("#meshPanel"), body = $("#meshBody"), foot = $("#meshFoot"), btn = $("#meshBtn");

function show(open) {
  panel.hidden = !open;
  btn.classList.toggle("active", open);
  if (open) {
    $("#filePanel").hidden = true; $("#filesBtn").classList.remove("active");
    const study = $("#studyPanel"); if (study) { study.hidden = true; $("#studyBtn") && $("#studyBtn").classList.remove("active"); }
    paint();
  } else stopViewer();
}
["#filesBtn", "#studyBtn"].forEach(s => { const b = $(s); if (b) b.addEventListener("click", () => { if (!panel.hidden) show(false); }); });

function stopViewer() {
  if (view.viewer) { view.viewer.dispose(); view.viewer = null; view.shown = null; view.stats = null; }
}

function current() { const id = sessionOf(conv()); return id ? cache.get(id) || [] : []; }

function serviceRow(d, scope) {
  return `<div class="sw-row"><span class="sw-sub">Service</span>${Object.entries(NAMES).map(([k, v]) => `<button class="btn sm${d.provider === k ? " primary" : ""}" data-m="provider" data-s="${scope}" data-p="${k}">${v}</button>`).join("")}</div>`;
}

function keyRow(provider) {
  if ((view.keys || {})[provider]) return "";
  const name = MAKERS[provider] || NAMES[provider];
  return `<div class="sw-why">Add your ${name} API key. It is sealed on this computer and only sent to ${name}.</div><div class="sw-row"><input class="sw-other" type="password" data-m-field="key" placeholder="${name} API key" autocomplete="off" aria-label="API key"><button class="btn sm" data-m="savekey" data-p="${provider}">Save key</button></div>`;
}

function makerRow(d) {
  return `<div class="sw-row" style="flex-wrap:wrap"><span class="sw-sub">Made by</span>${Object.entries(MAKERS).filter(([k]) => k !== "local" || !view.engines || view.engines.variants.length).map(([k, v]) => `<button class="btn sm${d.provider === k ? " primary" : ""}" data-m="provider" data-s="draft" data-p="${k}">${v}</button>`).join("")}</div>`;
}

function sizeText(bytes) { return bytes >= 1073741824 ? (bytes / 1073741824).toFixed(1) + " GB" : Math.round(bytes / 1048576) + " MB"; }

function imageRow(d) {
  return `<div class="sw-row"><button class="btn sm" data-m="image">${ic("upload")}${d.image ? "Change picture" : "Choose a picture"}</button>${d.image ? `<span class="sw-sub" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:140px">${esc(d.image.split(/[\\/]/).pop())}</span><button class="icon-btn" data-m="noimage" title="Remove picture">${ic("x")}</button>` : ""}</div>`;
}

function choice(list, value, field) {
  return `<div class="sw-row" style="flex-wrap:wrap">${list.map(([v, label]) => `<button class="btn sm${value === v ? " primary" : ""}" data-m="set" data-f="${field}" data-v="${v}">${label}</button>`).join("")}</div>`;
}

function localForm(d) {
  const e = view.engines;
  if (!e) return `<div class="sw-sub">Checking 3D models on this computer...</div>`;
  const ready = e.installed.filter(m => m.ready);
  const rows = e.variants.map(v => {
    const have = ready.find(m => m.id === v.id);
    const f = view.fetching[v.id];
    const busy = f || e.downloading.includes(v.id);
    const pct = f && f.total ? Math.floor(f.written * 100 / f.total) : 0;
    const act = have ? `<button class="btn sm${d.model === v.id ? " primary" : ""}" data-m="set" data-f="model" data-v="${v.id}">${d.model === v.id ? "Chosen" : "Use"}</button><button class="icon-btn" data-m="engine-remove" data-id="${v.id}" title="Delete ${esc(v.name)}">${ic("trash")}</button>`
      : busy ? `<span class="sw-sub">${pct}%</span><button class="btn sm" data-m="engine-cancel" data-id="${v.id}">Stop</button>`
      : `<button class="btn sm" data-m="engine-get" data-id="${v.id}">${ic("download")}Download ${sizeText(v.bytes)}</button>`;
    return `<div class="sw-row" style="justify-content:space-between;gap:8px"><span style="display:grid"><b style="font-weight:500">${esc(v.name)}</b><span class="sw-sub">${esc(v.note)}</span></span><span class="sw-row" style="gap:6px">${act}</span></div>`;
  }).join("");
  const s = d.settings;
  const opts = ready.length ? `<span class="sw-sub">Detail</span>${choice(LOCAL_DETAIL, s.resolution, "resolution")}<span class="sw-sub">Triangles</span>${choice(LOCAL_FACES, s.faces, "faces")}${d.model === "triposr" ? "" : `<div class="sw-row"><span class="sw-sub">Steps</span><input class="sw-other" type="number" min="5" max="100" value="${s.steps}" data-m-field="steps" style="width:80px" aria-label="Steps"><span class="sw-sub">Seed</span><input class="sw-other" type="number" min="0" value="${s.seed ?? ""}" placeholder="random" data-m-field="seed" style="width:110px" aria-label="Seed"></div>`}` : "";
  if (!e.variants.length) return `<div class="sw-why">No picture-to-3D model is offered for this computer yet. Build models with the chat's mesh tools, or use Meshy, Tripo or fal.</div>`;
  return `${rows}${imageRow(d)}${opts}<div class="sw-why">Runs fully on this computer with Cascade's own engine; nothing is sent anywhere. A clear picture of one object on a plain background works best. ${d.model === "triposr" ? "TripoSR takes about half a minute on a processor and paints the model's colors." : "Hunyuan3D takes several minutes on a processor and much less with a CUDA build of Cascade."}</div>`;
}

function draftForm() {
  const d = view.draft;
  if (d.provider === "local" || d.provider === "fal") {
    const local = d.provider === "local";
    const ready = local && view.engines && view.engines.installed.some(m => m.ready && m.id === d.model);
    const missing = local ? !ready || !d.image : !(view.keys || {}).fal || !d.image;
    const falModels = !local && view.engines ? `<div class="sw-row" style="flex-wrap:wrap">${view.engines.fal.map(([id, name]) => `<button class="btn sm${(d.falModel || view.engines.fal[0][0]) === id ? " primary" : ""}" data-m="set" data-f="falModel" data-v="${id}">${esc(name)}</button>`).join("")}</div>` : "";
    return `<div class="sw" style="margin:0">
      <div class="sw-head">${ic("sparkles")}<span class="grow">New model from a picture</span><button class="icon-btn" data-m="cancel" title="Cancel">${ic("x")}</button></div>
      <input class="sw-other" data-m-field="prompt" placeholder="Name, for example: red fox" aria-label="Name" value="${esc(d.prompt)}">
      ${makerRow(d)}
      ${local ? localForm(d) : `${falModels}${imageRow(d)}<label class="sw-check"><input type="checkbox" data-m-field="textured" ${d.textured ? "checked" : ""}><span>With textures (Hunyuan3D only, costs more)</span></label>${keyRow("fal")}<div class="sw-why">Generating sends the picture to fal and uses your credits there. The network policy must allow queue.fal.run and its file hosts.</div>`}
      <div class="sw-row"><button class="btn sm primary" data-m="generate" ${missing ? "disabled" : ""}>${ic("sparkles")}${local ? "Make on this computer" : "Generate with fal"}</button></div>
    </div>`;
  }
  const missing = !(view.keys || {})[d.provider];
  return `<div class="sw" style="margin:0">
    <div class="sw-head">${ic("sparkles")}<span class="grow">New model</span><button class="icon-btn" data-m="cancel" title="Cancel">${ic("x")}</button></div>
    <textarea class="sw-other" data-m-field="prompt" rows="3" placeholder="Describe the object, for example: a low-poly red fox sitting" aria-label="Description">${esc(d.prompt)}</textarea>
    ${makerRow(d)}
    <label class="sw-check"><input type="checkbox" data-m-field="textured" ${d.textured ? "checked" : ""}><span>With textures</span></label>
    <div class="sw-row"><button class="btn sm" data-m="image">${ic("upload")}${d.image ? "Change image" : "From an image"}</button>${d.image ? `<span class="sw-sub" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:140px">${esc(d.image.split(/[\\/]/).pop())}</span><button class="icon-btn" data-m="noimage" title="Remove image">${ic("x")}</button>` : ""}</div>
    ${keyRow(d.provider)}
    <div class="sw-why">Generating sends the description${d.image ? " and the image" : ""} to ${NAMES[d.provider]} and uses your credits there. The network policy must allow its site.</div>
    <div class="sw-row"><button class="btn sm primary" data-m="generate" ${missing ? "disabled" : ""}>${ic("sparkles")}Generate with ${NAMES[d.provider]}</button></div>
    <div class="sw-sub">Or ask the chat model to build it; Cascade makes those on this computer without a service.</div>
  </div>`;
}

function toolForm(sel) {
  const t = view.tool;
  if (!t) return "";
  const missing = !(view.keys || {})[t.provider];
  const sends = sel.provider === t.provider && sel.provider !== "cascade" ? `the ${NAMES[t.provider]} task of this model` : "this model file";
  let fields = "", action = "";
  if (t.kind === "texture") {
    fields = `<textarea class="sw-other" data-m-field="texprompt" rows="2" placeholder="Describe the surface, for example: weathered bronze with green patina" aria-label="Texture description">${esc(t.prompt || "")}</textarea>`;
    action = "Make texture";
  } else if (t.kind === "rig") {
    fields = `<label class="sw-row"><span class="sw-sub">Character height (m)</span><input class="sw-other" style="width:90px" type="number" min="0.1" max="10" step="0.05" data-m-field="height" value="${t.height}"></label><div class="sw-sub">Works best on a textured humanoid standing in a T or A pose.</div>`;
    action = "Add skeleton";
  } else {
    fields = `<div class="sw-row" style="flex-wrap:wrap">${ACTIONS[t.provider].map(a => `<button class="btn sm${t.action === a ? " primary" : ""}" data-m="action" data-a="${a}">${a}</button>`).join("")}</div>`;
    action = "Animate";
  }
  const providers = t.kind === "animate" ? "" : serviceRow(t, "tool");
  return `<div class="sw" style="margin:0">
    <div class="sw-head">${ic(t.kind === "texture" ? "sparkles" : "cube")}<span class="grow">${t.kind === "texture" ? "New texture" : t.kind === "rig" ? "Rig for animation" : "Animate"}</span><button class="icon-btn" data-m="toolclose" title="Close">${ic("x")}</button></div>
    ${fields}${providers}${keyRow(t.provider)}
    <div class="sw-why">This sends ${sends}${t.kind === "texture" ? " and the description" : ""} to ${NAMES[t.provider]} and uses your credits there. The result is added as a new model; this one stays.</div>
    <div class="sw-row"><button class="btn sm primary" data-m="operate" ${missing ? "disabled" : ""}>${action} with ${NAMES[t.provider]}</button></div>
  </div>`;
}

function studioForm(sel) {
  const st = view.studio;
  if (!st) return "";
  const seg = (field, list, now) => `<div class="seg">${list.map(([v, l]) => `<button data-m="sset" data-f="${field}" data-v="${v}" class="${String(now) === String(v) ? "active" : ""}">${l}</button>`).join("")}</div>`;
  let head = "", fields = "", go = "", note = "";
  if (st.kind === "refine") {
    head = "Refine";
    fields = `<div class="sw-row" style="flex-wrap:wrap;gap:6px"><span class="sw-sub">Triangles</span>${seg("faces", FACES, st.faces)}</div>
      <div class="sw-row" style="flex-wrap:wrap;gap:6px"><span class="sw-sub">Surface detail</span>${seg("detail", DETAIL, st.detail)}</div>
      <label class="sw-check"><input type="checkbox" data-m-field="ssym" ${st.symmetry ? "checked" : ""}><span>Mirror left and right</span></label>
      <label class="sw-check"><input type="checkbox" data-m-field="sfuse" ${st.fuse ? "checked" : ""}><span>Fuse parts into one watertight surface</span></label>
      <label class="sw-check"><input type="checkbox" data-m-field="sbake" ${st.bake ? "checked" : ""}><span>Unwrap and bake color and detail textures</span></label>
      <label class="sw-row"><span class="sw-sub">Height in meters (optional)</span><input class="sw-other" style="width:90px" type="number" min="0.01" max="1000" step="0.05" data-m-field="sheight" value="${st.height || ""}"></label>`;
    go = "Refine on this computer";
    note = "Rebuilds the surface, simplifies it to the chosen triangle count and bakes its colors and fine shape into textures, like a remesh and refine pass. Nothing leaves this computer; the original stays.";
  } else if (st.kind === "rig") {
    head = "Auto-rig";
    fields = `<div class="sw-row">${seg("rig", [["humanoid", "Humanoid"], ["quadruped", "Four legs"]], st.rig)}</div>`;
    go = "Rig on this computer";
    note = st.rig === "humanoid" ? "Works on a character standing upright, facing forward, with arms down or out to the sides." : "Works on an animal standing on four legs.";
  } else if (st.kind === "animate") {
    head = "Animate";
    fields = `<div class="sw-row" style="flex-wrap:wrap;gap:6px">${(PRESETS[st.rig] || PRESETS.humanoid).map(a => `<button class="btn sm${st.preset === a ? " primary" : ""}" data-m="sset" data-f="preset" data-v="${a}">${a}</button>`).join("")}</div>`;
    go = "Add animation";
    note = "Adds the clip to this model on this computer.";
  } else {
    head = "Paint";
    fields = `<textarea class="sw-other" data-m-field="sprompt" rows="2" placeholder="Describe the look, for example: weathered bronze knight armor with leather straps and a red cloth tabard">${esc(st.prompt || "")}</textarea>`;
    go = "Paint with the image model";
    note = "Cascade renders four views of this model, sends them and your words to your OpenAI provider's image model, and projects the painted views back onto a copy. Refine the model first so it has one texture atlas.";
  }
  return `<div class="sw" style="margin:0"><div class="sw-head">${ic("sparkles")}<span class="grow">${head}</span><button class="icon-btn" data-m="sclose" title="Close">${ic("x")}</button></div>${fields}<div class="sw-why">${note}</div><div class="sw-row"><button class="btn sm primary" data-m="sgo" ${view.busy ? "disabled" : ""}>${view.busy ? "Working…" : go}</button></div></div>`;
}

function statsGrid(s, m) {
  if (!s) return "";
  const n = v => v >= 1e6 ? (v / 1e6).toFixed(2) + "M" : v >= 1e4 ? (v / 1e3).toFixed(1) + "k" : String(v);
  const size = s.size.map(v => v >= 1 ? v.toFixed(2) : v.toFixed(3)).join(" × ");
  const cells = [["Triangles", n(s.triangles)], ["Vertices", n(s.vertices)], ["Meshes", s.meshes], ["Materials", s.materials], ["Textures", s.textures], ["Bones", s.bones], ["Animations", s.clips.length], ["File", `${(m.bytes / 1048576).toFixed(2)} MB`]];
  return `<div style="display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:6px">${cells.map(([k, v]) => `<div style="padding:6px 8px;border-radius:8px;background:var(--line-2);min-width:0"><div class="sw-sub">${k}</div><b style="font-variant-numeric:tabular-nums">${v}</b></div>`).join("")}</div><div class="sw-sub">Size ${size} (model units, usually meters)${s.gpu ? ` · drawn on ${esc(gpuName(s.gpu))}` : ""}</div>`;
}

function gpuName(raw) {
  const inner = raw.replace(/^ANGLE \((.*)\)$/, "$1").split(",");
  return (inner[1] || inner[0]).replace(/\s*\(0x[0-9a-f]+\).*$/i, "").replace(/\s+(Direct3D|OpenGL|Vulkan|Metal).*$/i, "").trim();
}

function controls(sel) {
  const s = view.stats;
  const clips = s ? s.clips : [];
  const v = view.viewer;
  const anim = clips.length ? `${clips.length > 1 ? `<select class="sw-other" data-m-field="clip" aria-label="Animation" style="width:auto">${clips.map((c, i) => `<option value="${i}"${v && v.clip === i ? " selected" : ""}>${esc(c.name)} · ${c.duration.toFixed(1)} s</option>`).join("")}</select>` : `<span class="sw-sub">${esc(clips[0].name)} · ${clips[0].duration.toFixed(1)} s</span>`}<button class="btn sm" data-m="play">${v && v.playing ? "Pause" : "Play"}</button>` : "";
  const ops = `<button class="btn sm" data-m="tool" data-k="texture">Texture</button><button class="btn sm" data-m="tool" data-k="rig">Rig</button>${sel.op && sel.op.kind === "rig" && NAMES[sel.provider] ? `<button class="btn sm" data-m="tool" data-k="animate">Animate</button>` : ""}`;
  const rigged = sel.provider === "cascade" && sel.op && sel.op.kind === "rig";
  const studio = `<span class="sw-sub" style="width:100%">On this computer</span><button class="btn sm" data-m="studio" data-k="refine">Refine</button><button class="btn sm" data-m="studio" data-k="rig">Auto-rig</button>${rigged ? `<button class="btn sm" data-m="studio" data-k="animate">Animate</button>` : ""}${view.images ? `<button class="btn sm" data-m="studio" data-k="paint">Paint</button>` : ""}<span class="sw-sub" style="width:100%">With a service</span>`;
  return `<div class="sw-row" style="flex-wrap:wrap">${anim}<button class="btn sm${view.wire ? " primary" : ""}" data-m="wire">Wireframe</button><button class="btn sm" data-m="light">Reset light</button></div><div class="sw-row" style="flex-wrap:wrap;gap:6px">${studio}${ops}</div>`;
}

function row(m) {
  const state = m.status === "ready" ? `${(m.bytes / 1048576).toFixed(1)} MB` : m.status === "failed" ? "failed" : `${m.stage || "working"} · ${m.progress}%`;
  const bar = m.status === "running" ? `<div style="height:4px;border-radius:4px;background:var(--line-2);overflow:hidden;margin-top:6px"><div style="height:100%;width:${Math.max(3, m.progress)}%;background:var(--accent)"></div></div>` : "";
  const kind = m.op ? ` · ${m.op.kind === "animate" ? m.op.action : m.op.kind === "rig" ? "rigged" : "retextured"}` : m.provider === "cascade" ? " · built here" : "";
  return `<button class="btn sw-choice" data-m="select" data-id="${esc(m.id)}" style="display:grid;gap:2px;height:auto;padding:10px 12px${view.selected === m.id ? ";border-color:var(--accent)" : ""}"><b>${esc(m.title)}</b><span class="sw-sub">${LABELS[m.provider] || m.provider}${m.from_image ? " · from image" : ""}${kind} · ${esc(state)}</span>${bar}</button>`;
}

function paint() {
  if (panel.hidden) return;
  const list = current();
  const sel = list.find(m => m.id === view.selected);
  let html = view.draft ? draftForm() : `<div class="sw-row"><button class="btn sm primary" data-m="new">${ic("plus")}New model</button><button class="btn sm" data-m="photos">From photos</button></div>`;
  if (sel) {
    html += `<div class="sw" style="margin:0;padding:10px;display:grid;gap:8px"><div class="sw-head">${ic("cube")}<span class="grow">${esc(sel.title)}</span>${sel.status === "ready" ? `<button class="icon-btn" data-m="workspace" title="Open in the 3D workspace">${ic("maximize")}</button><button class="icon-btn" data-m="export" title="Save as GLB">${ic("download")}</button>` : ""}<button class="icon-btn" data-m="remove" title="Remove">${ic("trash")}</button></div>`
      + (sel.status === "ready" ? `<div id="meshStage" style="position:relative;height:280px;border-radius:10px;overflow:hidden;background:var(--code-bg)"><canvas id="meshCanvas" style="width:100%;height:100%;display:block;touch-action:none;cursor:grab" aria-label="3D preview. Drag to turn, scroll to zoom, Shift or right drag to move the light"></canvas><div id="meshNote" class="sw-sub" style="position:absolute;left:10px;bottom:8px;pointer-events:none"></div></div><div id="meshInfo" style="display:grid;gap:8px">${view.shown === sel.id ? statsGrid(view.stats, sel) + controls(sel) : ""}</div>${studioForm(sel)}${toolForm(sel)}`
        : sel.status === "failed" ? `<div class="sw-why">${esc(sel.error || "The service could not make this model.")}</div>` : `<div class="sw-why">Being made by ${LABELS[sel.provider]}. You can keep chatting; it appears here when ready.</div>${sel.provider === "local" ? `<div class="sw-row"><button class="btn sm" data-m="stop">Stop</button></div>` : ""}`)
      + (sel.prompt ? `<div class="sw-sub">${esc(sel.prompt)}</div>` : "") + `</div>`;
  }
  html += list.slice().reverse().map(row).join("");
  const scroll = body.scrollTop;
  const keepViewer = view.viewer && sel && view.shown === sel.id && sel.status === "ready";
  const canvas = keepViewer ? $("#meshCanvas") : null;
  body.innerHTML = html;
  body.scrollTop = scroll;
  if (keepViewer && canvas) { $("#meshCanvas").replaceWith(canvas); }
  else if (sel && sel.status === "ready") openViewer(sel);
  else stopViewer();
  const running = list.filter(m => m.status === "running").length;
  foot.textContent = list.length ? `${list.length} model${list.length > 1 ? "s" : ""} in this chat${running ? ` · ${running} in progress` : ""}` : "No models in this chat yet";
}

function paintInfo() {
  const info = $("#meshInfo"), sel = current().find(m => m.id === view.selected);
  if (info && sel) info.innerHTML = statsGrid(view.stats, sel) + controls(sel);
}

async function openViewer(mesh) {
  stopViewer();
  view.shown = mesh.id;
  const note = $("#meshNote");
  if (note) note.textContent = "Loading…";
  try {
    const bytes = await call("mesh_model", { session_id: sessionOf(conv()), id: mesh.id });
    if (view.shown !== mesh.id) return;
    const canvas = $("#meshCanvas");
    if (!canvas) return;
    view.viewer = await Viewer(canvas, bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes).buffer, { play: !reduced(), wire: view.wire });
    view.stats = view.viewer.stats;
    const n = $("#meshNote");
    if (n) n.textContent = "Drag to turn · scroll to zoom · Shift-drag moves the light";
    paintInfo();
  } catch (e) {
    const n = $("#meshNote");
    if (n) n.textContent = String(e && e.message || e);
  }
}

async function refresh(id) {
  if (!id) return;
  try { cache.set(id, await call("mesh_list", { session_id: id })); } catch (_) { return; }
  paint();
}

async function loadKeys() {
  try { view.keys = await call("mesh_keys"); } catch (_) { view.keys = {}; }
  try { view.engines = await call("mesh_engines"); } catch (_) { view.engines = null; }
}

function freshDraft(prefill) {
  const e = view.engines, ready = e ? e.installed.filter(m => m.ready) : [];
  const provider = ready.length ? "local" : "meshy";
  return Object.assign({ prompt: "", provider, textured: true, image: null, model: ready.length ? ready[0].id : null, falModel: null, settings: { steps: 30, resolution: 256, faces: 40000, seed: null } }, prefill || {});
}

if (T && T.event) T.event.listen("cascade://mesh-engine", e => {
  const f = e.payload;
  if (f.kind === "progress") view.fetching[f.id] = f;
  else {
    delete view.fetching[f.id];
    if (f.kind === "error") toast(f.error || "The download stopped");
    else toast("3D model downloaded");
    loadKeys().then(() => { if (view.draft && view.draft.provider === "local" && !view.draft.model && f.kind === "done") view.draft.model = f.id; paint(); });
  }
  if (view.draft && view.draft.provider === "local") paint();
}).then(u => B.listeners && B.listeners.push(u));

function open(prefill) {
  const id = sessionOf(conv());
  if (!id) { toast("Send a message first; 3D models belong to a chat"); return; }
  show(true);
  loadKeys().then(() => { if (prefill) view.draft = freshDraft(prefill); paint(); });
  call("media_tools").then(t => { view.images = !!(t && t.images); paint(); }).catch(() => {});
  refresh(id);
}

panel.addEventListener("input", e => {
  const f = e.target.dataset.mField;
  if (!f) return;
  if (f === "clip" && view.viewer) { view.viewer.select(+e.target.value); paintInfo(); return; }
  if (view.tool && f === "texprompt") view.tool.prompt = e.target.value;
  if (view.tool && f === "height") view.tool.height = +e.target.value;
  if (view.studio) {
    if (f === "ssym") view.studio.symmetry = e.target.checked;
    if (f === "sfuse") view.studio.fuse = e.target.checked;
    if (f === "sbake") view.studio.bake = e.target.checked;
    if (f === "sheight") view.studio.height = e.target.value;
    if (f === "sprompt") view.studio.prompt = e.target.value;
  }
  if (!view.draft) return;
  if (f === "steps") view.draft.settings.steps = Math.max(5, Math.min(100, +e.target.value || 30));
  if (f === "seed") view.draft.settings.seed = e.target.value === "" ? null : Math.max(0, Math.floor(+e.target.value));
  if (f === "prompt") view.draft.prompt = e.target.value;
  if (f === "textured") view.draft.textured = e.target.checked;
});
panel.addEventListener("click", async e => {
  const t = e.target.closest("[data-m]");
  if (!t) return;
  const act = t.dataset.m, session = sessionOf(conv());
  const d = view.draft;
  const sel = current().find(m => m.id === view.selected);
  if (act === "workspace" && sel) { openWorkspace(sel.id); return; }
  if (act === "play" && view.viewer) { view.viewer.toggle(); paintInfo(); return; }
  if (act === "wire" && view.viewer) { view.wire = !view.wire; view.viewer.wire(view.wire); paintInfo(); return; }
  if (act === "light" && view.viewer) { view.viewer.light(); return; }
  if (act === "new") view.draft = freshDraft();
  else if (act === "set" && d) {
    const v = t.dataset.v;
    if (t.dataset.f === "model" || t.dataset.f === "falModel") d[t.dataset.f] = v;
    else d.settings[t.dataset.f] = +v;
  }
  else if (act === "engine-get") {
    const id = t.dataset.id, v = view.engines && view.engines.variants.find(x => x.id === id);
    if (v && !confirm(`Download ${v.name} (${sizeText(v.bytes)}) from Hugging Face?\n\n${view.engines.license}`)) return;
    try { await call("mesh_engine_download", { id }); view.fetching[id] = { id, written: 0, total: v ? v.bytes : 0 }; } catch (err) { fail(err); return; }
  }
  else if (act === "engine-cancel") { await call("mesh_engine_cancel", { id: t.dataset.id }).catch(fail); }
  else if (act === "engine-remove") {
    if (!confirm("Delete this 3D model from this computer?")) return;
    try { view.engines = await call("mesh_engine_remove", { id: t.dataset.id }); if (d && d.model === t.dataset.id) d.model = null; } catch (err) { fail(err); return; }
  }
  else if (act === "stop" && sel) { await call("mesh_stop", { id: sel.id }).catch(fail); toast("Stopping..."); return; }
  else if (act === "cancel") view.draft = null;
  else if (act === "provider") { const target = t.dataset.s === "tool" ? view.tool : d; if (target) target.provider = t.dataset.p; }
  else if (act === "noimage") d.image = null;
  else if (act === "photos") { toast("Building a model from the photos..."); try { const path = await call("mesh_from_photos"); if (path) toast(`Model saved: ${path}`); } catch (err) { fail(err); } }
  else if (act === "image") { try { const path = await call("mesh_pick_image"); if (path) d.image = path; } catch (err) { fail(err); } }
  else if (act === "savekey") {
    const provider = t.dataset.p;
    const field = t.parentElement.querySelector('[data-m-field="key"]');
    const key = field ? field.value.trim() : "";
    if (!key) { toast("Paste the key first"); return; }
    try { view.keys = await call("mesh_set_key", { provider, key }); toast(`${NAMES[provider]} key saved`); } catch (err) { fail(err); return; }
  }
  else if (act === "generate") {
    if (!d.prompt.trim() && !d.image) { toast("Describe the model or pick an image"); return; }
    const request = { prompt: d.prompt, provider: d.provider, textured: d.textured, image: d.image };
    if (d.provider === "local") { request.model = d.model; request.settings = { steps: d.settings.steps, guidance: 5, resolution: d.settings.resolution, faces: d.settings.faces, seed: d.settings.seed }; }
    if (d.provider === "fal") request.model = d.falModel || (view.engines && view.engines.fal[0][0]);
    try {
      const mesh = await call("mesh_generate", { session_id: session, request });
      cache.set(session, current().concat(mesh));
      view.selected = mesh.id;
      view.draft = null;
    } catch (err) { fail(err); return; }
  }
  else if (act === "tool" && sel) {
    const kind = t.dataset.k;
    const provider = kind === "animate" ? sel.provider : NAMES[sel.provider] ? sel.provider : (view.keys && !view.keys.meshy && view.keys.tripo ? "tripo" : "meshy");
    view.tool = view.tool && view.tool.kind === kind ? null : { kind, provider, prompt: "", height: 1.7, action: ACTIONS[provider] ? ACTIONS[provider][1] : "walk" };
    if (view.tool) loadKeys().then(paintInfo);
  }
  else if (act === "toolclose") view.tool = null;
  else if (act === "studio" && sel) {
    const kind = t.dataset.k;
    const rig = sel.prompt && /^quadruped/.test(sel.prompt) ? "quadruped" : "humanoid";
    view.studio = view.studio && view.studio.kind === kind ? null : { kind, faces: 30000, detail: 176, symmetry: false, fuse: true, bake: true, height: "", rig, preset: "walk", prompt: "" };
    view.tool = null;
  }
  else if (act === "sclose") view.studio = null;
  else if (act === "sset" && view.studio) { const f = t.dataset.f, v = t.dataset.v; view.studio[f] = f === "faces" || f === "detail" ? +v : v; }
  else if (act === "sgo" && sel && view.studio && !view.busy) {
    const st = view.studio;
    let work;
    if (st.kind === "refine") work = call("mesh_studio", { session_id: session, id: sel.id, studio: { action: "refine", faces: st.faces, detail: st.detail, symmetry: !!st.symmetry, fuse: !!st.fuse, bake: !!st.bake, height: st.height ? +st.height : null, ground: true } });
    else if (st.kind === "rig") work = call("mesh_studio", { session_id: session, id: sel.id, studio: { action: "auto_rig", kind: st.rig } });
    else if (st.kind === "animate") work = call("mesh_studio", { session_id: session, id: sel.id, studio: { action: "preset", name: st.preset } });
    else { if (!(st.prompt || "").trim()) { toast("Describe the look first"); return; } work = call("mesh_repaint", { session_id: session, id: sel.id, prompt: st.prompt }); }
    view.busy = true; paint();
    try {
      const mesh = await work;
      const list = current().filter(m => m.id !== mesh.id).concat(mesh);
      cache.set(session, list);
      view.selected = mesh.id;
      view.studio = null;
      stopViewer();
    } catch (err) { fail(err); }
    finally { view.busy = false; }
  }
  else if (act === "action") view.tool.action = t.dataset.a;
  else if (act === "operate" && sel && view.tool) {
    const k = view.tool;
    const op = k.kind === "texture" ? { kind: "texture", prompt: k.prompt || "" } : k.kind === "rig" ? { kind: "rig", height: +k.height || 1.7 } : { kind: "animate", action: k.action };
    if (k.kind === "texture" && !op.prompt.trim()) { toast("Describe the texture first"); return; }
    try {
      const mesh = await call("mesh_operate", { session_id: session, operation: { source: sel.id, provider: k.provider, op } });
      cache.set(session, current().concat(mesh));
      view.selected = mesh.id;
      view.tool = null;
    } catch (err) { fail(err); return; }
  }
  else if (act === "select") { if (view.selected !== t.dataset.id) { view.tool = null; view.studio = null; } view.selected = t.dataset.id; }
  else if (act === "export") { try { if (await call("mesh_export", { session_id: session, id: view.selected, name: sel ? sel.title : "model" })) toast("Model saved"); } catch (err) { fail(err); } return; }
  else if (act === "remove") { try { cache.set(session, await call("mesh_remove", { session_id: session, id: view.selected })); view.selected = null; view.tool = null; } catch (err) { fail(err); return; } }
  paint();
});
$("#meshClose").onclick = () => show(false);
btn.onclick = () => panel.hidden ? open() : show(false);

T.event.listen("cascade://mesh", ev => {
  const { session, mesh } = ev.payload || {};
  if (!session || !mesh) return;
  const list = (cache.get(session) || []).slice();
  const at = list.findIndex(m => m.id === mesh.id);
  if (at >= 0) list[at] = mesh; else list.push(mesh);
  cache.set(session, list);
  if (sessionOf(conv()) === session) paint();
  if (mesh.status === "ready") toast(`3D model ready: ${mesh.title}`);
  if (mesh.status === "failed") toast(`3D model failed: ${mesh.title}`);
}).then(u => B.listeners && B.listeners.push(u));

async function catchBuilt(id) {
  const before = new Map((cache.get(id) || []).map(m => [m.id, m.created]));
  try { cache.set(id, await call("mesh_list", { session_id: id })); } catch (_) { return; }
  const fresh = (cache.get(id) || []).filter(m => m.provider === "cascade" && before.get(m.id) !== m.created);
  if (fresh.length && sessionOf(conv()) === id) {
    const last = fresh[fresh.length - 1];
    if (view.selected === last.id) stopViewer();
    view.selected = last.id;
    view.draft = null;
    if (panel.hidden) show(true); else paint();
  } else paint();
}

let lastSession = null, lastCount = -1;
const baseRender = window.renderAll;
window.renderAll = function () {
  baseRender.apply(this, arguments);
  const c = conv();
  const id = sessionOf(c);
  btn.hidden = !id;
  const count = c && c.msgs ? c.msgs.length : 0;
  if (id !== lastSession) {
    lastSession = id; lastCount = count;
    view.selected = null; view.draft = null; view.tool = null;
    stopViewer();
    if (!id) { show(false); return; }
    refresh(id).then(() => { if (current().length && !panel.hidden) paint(); });
  } else if (id && count !== lastCount) {
    lastCount = count;
    catchBuilt(id);
  }
};

COMMANDS.splice(COMMANDS.length - 1, 0, ["/3d", "Make a 3D model with Meshy or Tripo · description"]);
const baseSend = window.send;
window.send = function () {
  const m = input.value.trim().match(/^\/3d(?:\s+([\s\S]*))?$/i);
  if (!m) { baseSend(); return; }
  input.value = ""; $("#commandMenu").hidden = true; autoGrow();
  open({ prompt: (m[1] || "").trim() });
};
const baseRun = window.runCommand;
window.runCommand = function (c) {
  if (c !== "/3d") { baseRun(c); return; }
  input.value = "/3d "; $("#commandMenu").hidden = true; autoGrow(); input.focus();
};

const baseFmt = window.fmt;
window.fmt = function (t) {
  const value = String(t || "");
  if (!value.includes("```model3d")) return baseFmt(value);
  return value.split(/```/).map((part, i, all) => {
    if (i % 2 === 0) return baseFmt(part);
    const nl = part.indexOf("\n");
    if ((nl > 0 ? part.slice(0, nl) : part).trim() !== "model3d") return baseFmt("```" + part + "```");
    let spec = null;
    try { spec = JSON.parse(part.slice(nl + 1)); } catch (_) {}
    if (!spec || typeof spec.prompt !== "string") return i === all.length - 1 ? `<div class="sw"><div class="sw-head">${ic("cube")}<span class="sw-sub">Preparing a 3D model idea…</span></div></div>` : baseFmt("```" + part + "```");
    const provider = MAKERS[spec.provider] ? spec.provider : "meshy";
    return `<div class="sw"><div class="sw-head">${ic("cube")}<span class="grow">${esc(String(spec.title || "3D model"))}</span></div><div class="sw-why">${esc(spec.prompt.slice(0, 800))}</div><div class="sw-row"><button class="btn sm primary" data-mesh-prompt="${esc(spec.prompt.slice(0, 800))}" data-mesh-provider="${provider}">${ic("cube")}Review and generate</button></div></div>`;
  }).join("");
};
$("#messages").addEventListener("click", e => {
  const b = e.target.closest("[data-mesh-prompt]");
  if (!b) return;
  e.stopPropagation();
  open({ prompt: b.dataset.meshPrompt, provider: b.dataset.meshProvider });
}, true);

const M4 = {
  I: () => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
  mul(a, b) { const o = new Array(16); for (let i = 0; i < 4; i++) for (let j = 0; j < 4; j++) { let s = 0; for (let k = 0; k < 4; k++) s += a[k * 4 + j] * b[i * 4 + k]; o[i * 4 + j] = s; } return o; },
  trs(t, r, s) {
    const [x, y, z, w] = r, [sx, sy, sz] = s;
    return [(1 - 2 * (y * y + z * z)) * sx, 2 * (x * y + z * w) * sx, 2 * (x * z - y * w) * sx, 0, 2 * (x * y - z * w) * sy, (1 - 2 * (x * x + z * z)) * sy, 2 * (y * z + x * w) * sy, 0, 2 * (x * z + y * w) * sz, 2 * (y * z - x * w) * sz, (1 - 2 * (x * x + y * y)) * sz, 0, t[0], t[1], t[2], 1];
  },
  point(m, x, y, z) { return [m[0] * x + m[4] * y + m[8] * z + m[12], m[1] * x + m[5] * y + m[9] * z + m[13], m[2] * x + m[6] * y + m[10] * z + m[14]]; },
  normal(m) {
    const a = [m[0], m[1], m[2]], b = [m[4], m[5], m[6]], c = [m[8], m[9], m[10]];
    const cr = (u, v) => [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    const x = cr(b, c), y = cr(c, a), z = cr(a, b), det = a[0] * x[0] + a[1] * x[1] + a[2] * x[2] || 1;
    return [x[0] / det, x[1] / det, x[2] / det, y[0] / det, y[1] / det, y[2] / det, z[0] / det, z[1] / det, z[2] / det];
  },
  look(eye, at, up) {
    const z = eye.map((v, k) => v - at[k]), zl = Math.hypot(...z) || 1; z.forEach((v, k) => z[k] = v / zl);
    let x = [up[1] * z[2] - up[2] * z[1], up[2] * z[0] - up[0] * z[2], up[0] * z[1] - up[1] * z[0]];
    const xl = Math.hypot(...x) || 1; x = x.map(v => v / xl);
    const y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
    const d = (u) => -(u[0] * eye[0] + u[1] * eye[1] + u[2] * eye[2]);
    return [x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, d(x), d(y), d(z), 1];
  },
  persp(fov, aspect, near, far) { const f = 1 / Math.tan(fov / 2); return [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0]; },
  ortho(r, near, far) { return [1 / r, 0, 0, 0, 0, 1 / r, 0, 0, 0, 0, -2 / (far - near), 0, 0, 0, -(far + near) / (far - near), 1]; }
};

function slerp(a, b, t) {
  let d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3], s = 1;
  if (d < 0) { d = -d; s = -1; }
  let k0 = 1 - t, k1 = t * s;
  if (d < 0.9995) { const th = Math.acos(d), sn = Math.sin(th); k0 = Math.sin((1 - t) * th) / sn; k1 = Math.sin(t * th) / sn * s; }
  const q = [a[0] * k0 + b[0] * k1, a[1] * k0 + b[1] * k1, a[2] * k0 + b[2] * k1, a[3] * k0 + b[3] * k1];
  const l = Math.hypot(...q) || 1;
  return q.map(v => v / l);
}

const VS = `#version 300 es
layout(location=0) in vec3 p;layout(location=1) in vec3 n;layout(location=2) in vec2 t;layout(location=3) in vec4 j;layout(location=4) in vec4 w;layout(location=5) in vec4 k;
uniform mat4 model;uniform mat4 viewProj;uniform mat4 lightProj;uniform mat3 nm;uniform bool skinned;uniform highp sampler2D joints;
out vec3 vw;out vec3 vn;out vec2 vt;out vec4 vl;out vec4 vk;
mat4 jm(float i){int x=int(i)*4;return mat4(texelFetch(joints,ivec2(x,0),0),texelFetch(joints,ivec2(x+1,0),0),texelFetch(joints,ivec2(x+2,0),0),texelFetch(joints,ivec2(x+3,0),0));}
void main(){mat4 M=model;mat3 N=nm;if(skinned){M=w.x*jm(j.x)+w.y*jm(j.y)+w.z*jm(j.z)+w.w*jm(j.w);N=mat3(M);}vec4 wp=M*vec4(p,1.);vw=wp.xyz;vn=N*n;vt=t;vk=k;vl=lightProj*wp;gl_Position=viewProj*wp;}`;

const FS = `#version 300 es
precision highp float;precision highp sampler2DShadow;
in vec3 vw;in vec3 vn;in vec2 vt;in vec4 vl;in vec4 vk;
uniform vec4 base;uniform float metal;uniform float rough;uniform vec3 emis;uniform bool hasTex;uniform sampler2D tex;uniform bool hasMR;uniform sampler2D mr;uniform bool hasNT;uniform sampler2D nmTex;uniform vec4 gc;uniform sampler2DShadow shadow;uniform vec3 L;uniform vec3 eye;uniform float cutoff;uniform int mode;uniform vec3 wireColor;
out vec4 o;
float lit(){vec3 c=vl.xyz/vl.w*.5+.5;if(c.z>=1.||any(lessThan(c.xy,vec2(0.)))||any(greaterThan(c.xy,vec2(1.))))return 1.;vec2 px=1./vec2(textureSize(shadow,0));float s=0.;for(int x=-1;x<=1;x++)for(int y=-1;y<=1;y++)s+=texture(shadow,vec3(c.xy+vec2(x,y)*px,c.z-.0015));return s/9.;}
vec3 tone(vec3 x){x*=1.1;return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){
if(mode==1){o=vec4(wireColor,1.);return;}
if(mode==2){float f=1.-smoothstep(.25,1.,length(vw.xz-gc.xz)/gc.w);o=vec4(0.,0.,0.,.42*(1.-lit())*f);return;}
vec4 b=base*vk;if(hasTex)b*=texture(tex,vt);if(b.a<cutoff)discard;
float mt=metal,rg=rough;if(hasMR){vec4 q=texture(mr,vt);rg*=q.g;mt*=q.b;}
vec3 N=normalize(vn);if(!gl_FrontFacing)N=-N;if(hasNT){vec3 d1=dFdx(vw),d2=dFdy(vw);vec2 t1=dFdx(vt),t2=dFdy(vt);vec3 p2=cross(d2,N),p1=cross(N,d1);vec3 T=p2*t1.x+p1*t2.x,B=p2*t1.y+p1*t2.y;float im=inversesqrt(max(max(dot(T,T),dot(B,B)),1e-20));vec3 q=texture(nmTex,vt).xyz*2.-1.;N=normalize(mat3(T*im,B*im,N)*vec3(q.x,-q.y,q.z));}vec3 V=normalize(eye-vw);vec3 H=normalize(L+V);
float NL=max(dot(N,L),0.),NV=max(dot(N,V),1e-4),NH=max(dot(N,H),0.),VH=max(dot(V,H),0.);
float r=clamp(rg,.04,1.),a=r*r,a2=a*a,dn=NH*NH*(a2-1.)+1.,D=a2/(3.14159*dn*dn),k=(r+1.)*(r+1.)/8.,G=NL/(NL*(1.-k)+k)*NV/(NV*(1.-k)+k);
vec3 F0=mix(vec3(.04),b.rgb,mt),F=F0+(1.-F0)*pow(1.-VH,5.);
vec3 direct=((1.-F)*(1.-mt)*b.rgb/3.14159+D*G*F/max(4.*NL*NV,1e-4))*NL*lit()*vec3(1.,.97,.92)*3.2;
vec3 sky=mix(vec3(.16,.15,.14),vec3(.42,.46,.52),.5+.5*N.y);
vec3 ambient=sky*b.rgb*(1.-mt)+sky*F0*(.4+.6*(1.-r));
vec3 rim=vec3(.18)*pow(1.-NV,3.)*(.5+.5*N.y);
o=vec4(pow(tone(direct+ambient+rim+emis),vec3(1./2.2)),1.);}`;

const SFS = `#version 300 es
precision mediump float;void main(){}`;

async function Viewer(canvas, buffer, options = {}) {
  const dv = new DataView(buffer);
  if (buffer.byteLength < 20 || dv.getUint32(0, true) !== 0x46546c67 || dv.getUint32(4, true) !== 2) throw new Error("This is not a glTF 2.0 binary file");
  const total = Math.min(dv.getUint32(8, true), buffer.byteLength);
  let offset = 12, json = null, bin = null;
  while (offset + 8 <= total) {
    const length = dv.getUint32(offset, true), type = dv.getUint32(offset + 4, true);
    if (offset + 8 + length > total) throw new Error("The model file is truncated");
    if (type === 0x4e4f534a) json = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, offset + 8, length)));
    else if (type === 0x004e4942) bin = new Uint8Array(buffer, offset + 8, length);
    offset += 8 + ((length + 3) & ~3);
  }
  if (!json) throw new Error("The model has no scene description");
  const required = json.extensionsRequired || [];
  if (required.some(x => /draco|meshopt|basisu|ktx/i.test(x))) throw new Error("This model uses compression the preview cannot read; save it and open it in a 3D app");
  const views = json.bufferViews || [], accessors = json.accessors || [], nodes = json.nodes || [];
  const SIZES = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4, MAT4: 16 };
  const TYPES = { 5120: Int8Array, 5121: Uint8Array, 5122: Int16Array, 5123: Uint16Array, 5125: Uint32Array, 5126: Float32Array };
  function viewBytes(index) {
    const v = views[index];
    if (!v || (v.buffer || 0) !== 0 || !bin) throw new Error("The model points at data it does not contain");
    const start = v.byteOffset || 0;
    if (start + v.byteLength > bin.byteLength) throw new Error("The model points past its data");
    return { bytes: bin.subarray(start, start + v.byteLength), stride: v.byteStride || 0 };
  }
  const readCache = new Map();
  function read(index) {
    if (readCache.has(index)) return readCache.get(index);
    const a = accessors[index];
    if (!a) throw new Error("The model points at a missing accessor");
    const Kind = TYPES[a.componentType], size = SIZES[a.type];
    if (!Kind || !size) throw new Error("The model uses an unsupported data layout");
    if (a.count > 2e7) throw new Error("The model is too large to preview");
    const out = new Float32Array(a.count * size);
    if (a.bufferView != null) {
      const { bytes, stride } = viewBytes(a.bufferView);
      const element = Kind.BYTES_PER_ELEMENT, step = stride || element * size, base = a.byteOffset || 0;
      if (a.count > 0 && base + step * (a.count - 1) + element * size > bytes.byteLength) throw new Error("The model's data is shorter than it claims");
      const dview = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const get = { 5120: (o) => dview.getInt8(o), 5121: (o) => dview.getUint8(o), 5122: (o) => dview.getInt16(o, true), 5123: (o) => dview.getUint16(o, true), 5125: (o) => dview.getUint32(o, true), 5126: (o) => dview.getFloat32(o, true) }[a.componentType];
      const scale = a.normalized ? { 5120: 127, 5121: 255, 5122: 32767, 5123: 65535 }[a.componentType] || 1 : 1;
      for (let i = 0; i < a.count; i++) for (let k = 0; k < size; k++) out[i * size + k] = get(base + i * step + k * element) / scale;
    }
    const r = { data: out, size, count: a.count };
    readCache.set(index, r);
    return r;
  }
  function indices(index, count) {
    if (index == null) { const out = new Uint32Array(count); for (let i = 0; i < count; i++) out[i] = i; return out; }
    const r = read(index);
    const out = new Uint32Array(r.data.length);
    for (let i = 0; i < out.length; i++) { const v = r.data[i]; if (v >= count) throw new Error("The model has an index outside its vertices"); out[i] = v; }
    return out;
  }

  const pose = nodes.map(n => ({ t: (n.translation || [0, 0, 0]).slice(), r: (n.rotation || [0, 0, 0, 1]).slice(), s: (n.scale || [1, 1, 1]).slice(), matrix: n.matrix && n.matrix.length === 16 ? n.matrix.slice() : null }));
  const rest = pose.map(p => ({ t: p.t.slice(), r: p.r.slice(), s: p.s.slice() }));
  const parentOf = new Array(nodes.length).fill(-1);
  nodes.forEach((n, i) => (n.children || []).forEach(c => { if (c >= 0 && c < nodes.length && parentOf[c] < 0 && c !== i) parentOf[c] = i; }));
  const scene = (json.scenes || [])[json.scene || 0];
  const roots = (scene ? scene.nodes || [] : nodes.map((_, i) => i).filter(i => parentOf[i] < 0)).filter(i => i >= 0 && i < nodes.length);
  const order = [];
  const seen = new Set();
  const walk = (i, depth) => { if (seen.has(i) || depth > 128) return; seen.add(i); order.push(i); for (const c of nodes[i].children || []) if (c >= 0 && c < nodes.length) walk(c, depth + 1); };
  roots.forEach(r => walk(r, 0));
  const world = nodes.map(() => M4.I());
  function updateWorld() {
    for (const i of order) {
      const p = pose[i];
      const local = p.matrix && !p.animated ? p.matrix : M4.trs(p.t, p.r, p.s);
      world[i] = parentOf[i] >= 0 ? M4.mul(world[parentOf[i]], local) : local;
    }
  }
  updateWorld();

  const skins = (json.skins || []).map(s => {
    const joints = (s.joints || []).filter(j => j >= 0 && j < nodes.length);
    const ibm = s.inverseBindMatrices != null ? read(s.inverseBindMatrices).data : null;
    return { joints, ibm, data: new Float32Array(Math.max(1, joints.length) * 16) };
  });

  const prims = [];
  let triangles = 0, vertices = 0;
  const materials = json.materials || [];
  let min = [Infinity, Infinity, Infinity], max = [-Infinity, -Infinity, -Infinity];
  for (const i of order) {
    const node = nodes[i];
    const mesh = node.mesh != null ? (json.meshes || [])[node.mesh] : null;
    if (!mesh) continue;
    for (const prim of mesh.primitives || []) {
      if ((prim.mode ?? 4) !== 4 || !prim.attributes || prim.attributes.POSITION == null) continue;
      const pos = read(prim.attributes.POSITION);
      const count = pos.count;
      vertices += count;
      if (vertices > 8e6) throw new Error("The model is too large to preview");
      const idx = indices(prim.indices, count);
      triangles += Math.floor(idx.length / 3);
      let n = prim.attributes.NORMAL != null ? read(prim.attributes.NORMAL).data : null;
      if (!n) {
        n = new Float32Array(count * 3);
        const p = pos.data;
        for (let t = 0; t + 2 < idx.length; t += 3) {
          const [a, b, c] = [idx[t] * 3, idx[t + 1] * 3, idx[t + 2] * 3];
          const ux = p[b] - p[a], uy = p[b + 1] - p[a + 1], uz = p[b + 2] - p[a + 2], vx = p[c] - p[a], vy = p[c + 1] - p[a + 1], vz = p[c + 2] - p[a + 2];
          const nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
          for (const v of [a, b, c]) { n[v] += nx; n[v + 1] += ny; n[v + 2] += nz; }
        }
      }
      const uv = prim.attributes.TEXCOORD_0 != null ? read(prim.attributes.TEXCOORD_0).data : null;
      const tint = prim.attributes.COLOR_0 != null ? read(prim.attributes.COLOR_0) : null;
      const skin = node.skin != null && skins[node.skin] && prim.attributes.JOINTS_0 != null && prim.attributes.WEIGHTS_0 != null ? node.skin : null;
      const joints = skin != null ? read(prim.attributes.JOINTS_0) : null;
      const weights = skin != null ? read(prim.attributes.WEIGHTS_0) : null;
      if (skin != null && (joints.size !== 4 || weights.size !== 4 || joints.count !== count || weights.count !== count)) throw new Error("The model's skin data does not match its vertices");
      if (skin != null) { const limit = skins[skin].joints.length; for (let k = 0; k < joints.data.length; k++) if (joints.data[k] >= limit) joints.data[k] = 0; }
      const m = world[i];
      for (let v = 0; v < count; v++) {
        const q = M4.point(m, pos.data[v * 3], pos.data[v * 3 + 1], pos.data[v * 3 + 2]);
        for (let k = 0; k < 3; k++) { if (q[k] < min[k]) min[k] = q[k]; if (q[k] > max[k]) max[k] = q[k]; }
      }
      const mat = prim.material != null ? materials[prim.material] || {} : {};
      const pbr = mat.pbrMetallicRoughness || {};
      prims.push({ node: i, skin, p: pos.data, n, uv, k: tint && tint.count === count ? tint : null, j: joints && joints.data, w: weights && weights.data, idx, color: pbr.baseColorFactor || [1, 1, 1, 1], metal: pbr.metallicFactor ?? 1, rough: pbr.roughnessFactor ?? 1, emis: mat.emissiveFactor || [0, 0, 0], texture: pbr.baseColorTexture ? pbr.baseColorTexture.index : null, mr: pbr.metallicRoughnessTexture ? pbr.metallicRoughnessTexture.index : null, nt: mat.normalTexture ? mat.normalTexture.index : null, cutoff: mat.alphaMode === "MASK" ? mat.alphaCutoff ?? 0.5 : 0 });
    }
  }
  if (!prims.length) throw new Error("The model has no visible surfaces");
  if (!materials.length) prims.forEach(p => { p.color = [0.8, 0.8, 0.82, 1]; p.metal = 0; p.rough = 0.6; });
  const center = min.map((v, k) => (v + max[k]) / 2), radius = Math.max(1e-6, Math.hypot(max[0] - min[0], max[1] - min[1], max[2] - min[2]) / 2);

  const clips = (json.animations || []).map((a, index) => {
    const channels = [];
    let duration = 0;
    for (const ch of a.channels || []) {
      const s = (a.samplers || [])[ch.sampler], target = ch.target || {};
      if (!s || target.node == null || target.node < 0 || target.node >= nodes.length || !["translation", "rotation", "scale"].includes(target.path)) continue;
      const input = read(s.input).data, output = read(s.output);
      if (!input.length) continue;
      const cubic = s.interpolation === "CUBICSPLINE", width = output.size;
      if (output.count < input.length * (cubic ? 3 : 1)) continue;
      duration = Math.max(duration, input[input.length - 1]);
      channels.push({ node: target.node, path: target.path, input, output: output.data, width, step: s.interpolation === "STEP", cubic });
      pose[target.node].animated = true;
    }
    return { name: a.name || `Animation ${index + 1}`, duration, channels };
  }).filter(c => c.channels.length && c.duration > 0);

  function sample(clip, time) {
    for (const ch of clip.channels) {
      const inp = ch.input, n = inp.length, w = ch.width, stride = ch.cubic ? 3 : 1, off = ch.cubic ? w : 0;
      let hi = 0;
      while (hi < n && inp[hi] < time) hi++;
      const lo = Math.max(0, hi - 1); hi = Math.min(n - 1, hi);
      const t = hi === lo || ch.step ? 0 : (time - inp[lo]) / (inp[hi] - inp[lo] || 1);
      const at = k => Array.from(ch.output.subarray((k * stride) * w + off, (k * stride) * w + off + w));
      const a = at(lo), b = at(hi);
      const value = ch.path === "rotation" ? slerp(a, b, Math.max(0, Math.min(1, t))) : a.map((v, k) => v + (b[k] - v) * t);
      pose[ch.node][ch.path === "translation" ? "t" : ch.path === "rotation" ? "r" : "s"] = value;
    }
  }

  const gl = canvas.getContext("webgl2", { antialias: true, alpha: false, powerPreference: "high-performance", preserveDrawingBuffer: false });
  if (!gl) throw new Error("This computer's graphics cannot show 3D previews");
  const compile = (vs, fs) => {
    const prog = gl.createProgram();
    for (const [type, src] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
      const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
      gl.attachShader(prog, s); gl.deleteShader(s);
    }
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
    const u = {};
    for (let k = 0, n = gl.getProgramParameter(prog, gl.ACTIVE_UNIFORMS); k < n; k++) { const info = gl.getActiveUniform(prog, k); u[info.name] = gl.getUniformLocation(prog, info.name); }
    return { prog, u };
  };
  const main = compile(VS, FS), depth = compile(VS, SFS);

  const SHADOW = 2048;
  const shadowTex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, shadowTex);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT24, SHADOW, SHADOW);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  const shadowFbo = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, shadowFbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, shadowTex, 0);
  gl.drawBuffers([gl.NONE]); gl.readBuffer(gl.NONE);
  const shadowOk = gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE;
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);

  const jointTex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, jointTex);
  const jointWidth = Math.max(4, ...skins.map(s => s.joints.length * 4));
  if (jointWidth > gl.getParameter(gl.MAX_TEXTURE_SIZE)) throw new Error("The model has more bones than this graphics card can animate");
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA32F, jointWidth, 1);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  const textures = new Map();
  async function texture(index, srgb) {
    const key = `${index}:${srgb ? 1 : 0}`;
    if (textures.has(key)) return textures.get(key);
    let result = null;
    try {
      const tex = (json.textures || [])[index], img = tex && (json.images || [])[tex.source];
      if (img && img.bufferView != null && /^image\/(png|jpeg|webp)$/.test(img.mimeType || "")) {
        const bitmap = await createImageBitmap(new Blob([viewBytes(img.bufferView).bytes], { type: img.mimeType }));
        result = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, result);
        gl.texImage2D(gl.TEXTURE_2D, 0, srgb ? gl.SRGB8_ALPHA8 : gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
        gl.generateMipmap(gl.TEXTURE_2D);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
        const aniso = gl.getExtension("EXT_texture_filter_anisotropic");
        if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, Math.min(8, gl.getParameter(aniso.MAX_TEXTURE_MAX_ANISOTROPY_EXT)));
        bitmap.close && bitmap.close();
      }
    } catch (_) { result = null; }
    textures.set(key, result);
    return result;
  }
  const buffers = [], vaos = [];
  const upload = (data, target = gl.ARRAY_BUFFER) => { const b = gl.createBuffer(); gl.bindBuffer(target, b); gl.bufferData(target, data, gl.STATIC_DRAW); buffers.push(b); return b; };
  const draws = [];
  for (const part of prims) {
    const vao = gl.createVertexArray(); vaos.push(vao);
    gl.bindVertexArray(vao);
    const attrs = [];
    const attr = (l, data, size) => { const b = upload(data); attrs.push([l, b, size]); gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, size, gl.FLOAT, false, 0, 0); };
    attr(0, part.p, 3); attr(1, part.n, 3);
    if (part.uv) attr(2, part.uv, 2);
    if (part.j) { attr(3, part.j, 4); attr(4, part.w, 4); }
    if (part.k) attr(5, part.k.data, part.k.size);
    upload(part.idx, gl.ELEMENT_ARRAY_BUFFER);
    gl.bindVertexArray(null);
    draws.push({ vao, attrs, part, count: part.idx.length, tex: part.texture != null && part.uv ? await texture(part.texture, true) : null, mr: part.mr != null && part.uv ? await texture(part.mr, false) : null, nt: part.nt != null && part.uv ? await texture(part.nt, false) : null, lines: null });
  }
  prims.forEach(p => { p.p = p.n = p.uv = p.j = p.w = p.k = null; });
  gl.bindBuffer(gl.ARRAY_BUFFER, null);
  const ground = gl.createVertexArray(); vaos.push(ground);
  gl.bindVertexArray(ground);
  const g = radius * 3, gy = min[1];
  upload(new Float32Array([center[0] - g, gy, center[2] - g, center[0] + g, gy, center[2] - g, center[0] + g, gy, center[2] + g, center[0] - g, gy, center[2] + g]));
  gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
  upload(new Uint32Array([0, 2, 1, 0, 3, 2]), gl.ELEMENT_ARRAY_BUFFER);
  gl.bindVertexArray(null);
  const lineSet = data => {
    const vao = gl.createVertexArray(); vaos.push(vao);
    gl.bindVertexArray(vao);
    upload(new Float32Array(data));
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    upload(new Uint32Array(data.length / 3).map((_, i) => i), gl.ELEMENT_ARRAY_BUFFER);
    gl.bindVertexArray(null);
    return { vao, count: data.length / 3 };
  };
  const gridStep = Math.pow(10, Math.floor(Math.log10(Math.max(radius, 1e-6) / 2))), gridHalf = Math.ceil(radius * 3 / gridStep) * gridStep, gy2 = min[1] + radius * 0.0005;
  const gridLines = [], axisX = [-gridHalf, gy2, 0, gridHalf, gy2, 0], axisZ = [0, gy2, -gridHalf, 0, gy2, gridHalf];
  for (let v = -gridHalf; v <= gridHalf + 1e-9; v += gridStep) { if (Math.abs(v) < gridStep / 2) continue; gridLines.push(-gridHalf, gy2, v, gridHalf, gy2, v, v, gy2, -gridHalf, v, gy2, gridHalf); }
  const grid = lineSet(gridLines), xLine = lineSet(axisX), zLine = lineSet(axisZ);

  function lineVao(d) {
    if (d.lines) return d.lines;
    const idx = d.part.idx, out = new Uint32Array(Math.floor(idx.length / 3) * 6);
    for (let t = 0, o = 0; t + 2 < idx.length; t += 3) { out[o++] = idx[t]; out[o++] = idx[t + 1]; out[o++] = idx[t + 1]; out[o++] = idx[t + 2]; out[o++] = idx[t + 2]; out[o++] = idx[t]; }
    const vao = gl.createVertexArray(); vaos.push(vao);
    gl.bindVertexArray(vao);
    for (const [l, b, size] of d.attrs) { gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.enableVertexAttribArray(l); gl.vertexAttribPointer(l, size, gl.FLOAT, false, 0, 0); }
    upload(out, gl.ELEMENT_ARRAY_BUFFER);
    gl.bindVertexArray(null);
    d.lines = { vao, count: out.length };
    return d.lines;
  }
  const defaults = () => { gl.vertexAttrib3f(1, 0, 1, 0); gl.vertexAttrib2f(2, 0, 0); gl.vertexAttrib4f(3, 0, 0, 0, 0); gl.vertexAttrib4f(4, 1, 0, 0, 0); gl.vertexAttrib4f(5, 1, 1, 1, 1); };

  const bones = new Set();
  skins.forEach(s => s.joints.forEach(j => bones.add(j)));
  const stats = { triangles, vertices, meshes: new Set(prims.map(p => nodes[p.node].mesh)).size, primitives: prims.length, materials: materials.length, textures: (json.textures || []).length, bones: bones.size, clips: clips.map(c => ({ name: c.name, duration: c.duration })), size: max.map((v, k) => v - min[k]), gpu: "" };
  const info = gl.getExtension("WEBGL_debug_renderer_info");
  if (info) stats.gpu = String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL) || "");

  let yaw = 0.6, pitch = 0.35, zoom = 2.6, frame = 0, drag = null, alive = true, wire = !!options.wire;
  let target = [0, 0, 0], shading = "material", gridOn = !!options.grid;
  let lightYaw = 0.9, lightPitch = 0.95, bg = null, bgAge = 0;
  let clipIndex = 0, playing = !!options.play && clips.length > 0, clock = 0, last = 0;
  const lightDir = () => [Math.cos(lightPitch) * Math.sin(lightYaw), Math.sin(lightPitch), Math.cos(lightPitch) * Math.cos(lightYaw)];

  function skinData(s) {
    for (let k = 0; k < s.joints.length; k++) {
      const m = s.ibm ? M4.mul(world[s.joints[k]], Array.from(s.ibm.subarray(k * 16, k * 16 + 16))) : world[s.joints[k]];
      s.data.set(m, k * 16);
    }
    gl.bindTexture(gl.TEXTURE_2D, jointTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, s.joints.length * 4, 1, gl.RGBA, gl.FLOAT, s.data);
  }
  function setModel(u, d) {
    if (d.part.skin != null) {
      skinData(skins[d.part.skin]);
      gl.uniform1i(u.skinned, 1);
    } else {
      gl.uniform1i(u.skinned, 0);
      const m = world[d.part.node];
      gl.uniformMatrix4fv(u.model, false, m);
      if (u.nm) gl.uniformMatrix3fv(u.nm, false, M4.normal(m));
    }
  }

  function draw(now) {
    frame = 0;
    if (!alive) return;
    if (playing && clips[clipIndex]) {
      const dt = last ? Math.min(0.1, (now - last) / 1000) : 0;
      last = now;
      clock = (clock + dt) % clips[clipIndex].duration;
    } else last = 0;
    if (clips[clipIndex]) { sample(clips[clipIndex], clock); updateWorld(); }
    const dpr = Math.min(window.devicePixelRatio || 1, 2), w = Math.max(1, Math.round(canvas.clientWidth * dpr)), h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    const L = lightDir();
    const lightView = M4.look(center.map((v, k) => v + L[k] * radius * 4), center, Math.abs(L[1]) > 0.99 ? [0, 0, 1] : [0, 1, 0]);
    const lightProj = M4.mul(M4.ortho(radius * 1.6, radius * 0.5, radius * 8), lightView);
    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    if (shadowOk) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, shadowFbo);
      gl.viewport(0, 0, SHADOW, SHADOW);
      gl.clear(gl.DEPTH_BUFFER_BIT);
      gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(2, 4);
      gl.useProgram(depth.prog);
      gl.uniformMatrix4fv(depth.u.viewProj, false, lightProj);
      gl.uniformMatrix4fv(depth.u.lightProj, false, lightProj);
      gl.activeTexture(gl.TEXTURE2); gl.bindTexture(gl.TEXTURE_2D, jointTex); gl.uniform1i(depth.u.joints, 2);
      for (const d of draws) { gl.activeTexture(gl.TEXTURE2); setModel(depth.u, d); gl.bindVertexArray(d.vao); gl.drawElements(gl.TRIANGLES, d.count, gl.UNSIGNED_INT, 0); }
      gl.disable(gl.POLYGON_OFFSET_FILL);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    }
    gl.viewport(0, 0, w, h);
    if (!bg || !playing || ++bgAge > 60) { bg = getComputedStyle(canvas.parentElement).backgroundColor.match(/[\d.]+/g) || [20, 20, 24]; bgAge = 0; }
    defaults();
    gl.clearColor(bg[0] / 255, bg[1] / 255, bg[2] / 255, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const look = center.map((v, k) => v + target[k]);
    const d0 = radius * zoom, eye = [look[0] + d0 * Math.cos(pitch) * Math.sin(yaw), look[1] + d0 * Math.sin(pitch), look[2] + d0 * Math.cos(pitch) * Math.cos(yaw)];
    const viewProj = M4.mul(M4.persp(0.8, w / h, radius * 0.02, radius * 40), M4.look(eye, look, Math.abs(pitch) > 1.55 ? [0, 0, -Math.sign(pitch)] : [0, 1, 0]));
    const u = main.u;
    gl.useProgram(main.prog);
    gl.uniformMatrix4fv(u.viewProj, false, viewProj);
    gl.uniformMatrix4fv(u.lightProj, false, lightProj);
    gl.uniform3fv(u.L, L);
    gl.uniform3fv(u.eye, eye);
    gl.uniform1i(u.tex, 0);
    gl.uniform1i(u.mr, 3);
    gl.uniform1i(u.nmTex, 4);
    gl.uniform4f(u.gc, center[0], min[1], center[2], radius * 3);
    gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, shadowOk ? shadowTex : null); gl.uniform1i(u.shadow, 1);
    gl.uniform1i(u.joints, 2);
    gl.uniform3f(u.wireColor, 0.3, 0.55, 1.0);
    if (wire) { gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(1, 1); }
    for (const d of draws) {
      const p = d.part;
      gl.activeTexture(gl.TEXTURE2);
      setModel(u, d);
      gl.uniform1i(u.mode, 0);
      const clay = shading === "solid";
      gl.uniform4fv(u.base, clay ? [0.78, 0.78, 0.8, p.color[3]] : p.color);
      gl.uniform1f(u.metal, clay ? 0 : p.metal);
      gl.uniform1f(u.rough, clay ? 0.65 : p.rough);
      gl.uniform3fv(u.emis, clay ? [0, 0, 0] : p.emis);
      gl.uniform1f(u.cutoff, p.cutoff);
      gl.uniform1i(u.hasTex, d.tex && !clay ? 1 : 0);
      gl.uniform1i(u.hasMR, d.mr && !clay ? 1 : 0);
      gl.uniform1i(u.hasNT, d.nt ? 1 : 0);
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, d.tex);
      gl.activeTexture(gl.TEXTURE3); gl.bindTexture(gl.TEXTURE_2D, d.mr);
      gl.activeTexture(gl.TEXTURE4); gl.bindTexture(gl.TEXTURE_2D, d.nt);
      gl.bindVertexArray(d.vao);
      const tinted = clay && d.attrs.some(x => x[0] === 5);
      if (tinted) { gl.disableVertexAttribArray(5); gl.vertexAttrib4f(5, 1, 1, 1, 1); }
      gl.drawElements(gl.TRIANGLES, d.count, gl.UNSIGNED_INT, 0);
      if (tinted) gl.enableVertexAttribArray(5);
      if (wire) {
        gl.uniform1i(u.mode, 1);
        const lines = lineVao(d);
        gl.bindVertexArray(lines.vao);
        gl.drawElements(gl.LINES, lines.count, gl.UNSIGNED_INT, 0);
      }
    }
    gl.disable(gl.POLYGON_OFFSET_FILL);
    if (gridOn) {
      defaults();
      gl.uniform1i(u.skinned, 0);
      gl.uniformMatrix4fv(u.model, false, M4.I());
      gl.uniformMatrix3fv(u.nm, false, [1, 0, 0, 0, 1, 0, 0, 0, 1]);
      gl.uniform1i(u.mode, 1);
      for (const [set, color] of [[grid, [0.45, 0.45, 0.48]], [xLine, [0.85, 0.3, 0.3]], [zLine, [0.3, 0.45, 0.9]]]) {
        gl.uniform3fv(u.wireColor, color);
        gl.bindVertexArray(set.vao);
        gl.drawElements(gl.LINES, set.count, gl.UNSIGNED_INT, 0);
      }
    }
    if (shadowOk) {
      gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.uniform1i(u.skinned, 0);
      gl.uniformMatrix4fv(u.model, false, M4.I());
      gl.uniformMatrix3fv(u.nm, false, [1, 0, 0, 0, 1, 0, 0, 0, 1]);
      gl.uniform1i(u.mode, 2);
      gl.uniform1f(u.cutoff, 1);
      gl.bindVertexArray(ground);
      gl.drawElements(gl.TRIANGLES, 6, gl.UNSIGNED_INT, 0);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
    }
    gl.bindVertexArray(null);
    if (playing) frame = requestAnimationFrame(draw);
  }
  const redraw = () => { if (!frame) frame = requestAnimationFrame(draw); };
  const down = e => { const pan = e.button === 1 || e.ctrlKey || e.altKey; if (e.button === 1) e.preventDefault(); drag = { x: e.clientX, y: e.clientY, pan, light: !pan && (e.shiftKey || e.button === 2) }; canvas.setPointerCapture(e.pointerId); canvas.style.cursor = "grabbing"; };
  const move = e => {
    if (!drag) return;
    const dx = (e.clientX - drag.x) * 0.01, dy = (e.clientY - drag.y) * 0.01;
    if (drag.pan) {
      const s = radius * zoom * 0.12, right = [Math.cos(yaw), 0, -Math.sin(yaw)], upv = [-Math.sin(pitch) * Math.sin(yaw), Math.cos(pitch), -Math.sin(pitch) * Math.cos(yaw)];
      target = target.map((v, k) => v - right[k] * dx * s + upv[k] * dy * s);
    } else if (drag.light) { lightYaw -= dx; lightPitch = Math.max(0.08, Math.min(1.55, lightPitch - dy)); }
    else { yaw -= dx; pitch = Math.max(-1.5, Math.min(1.5, pitch + dy)); }
    drag.x = e.clientX; drag.y = e.clientY; redraw();
  };
  const up = () => { drag = null; canvas.style.cursor = "grab"; };
  const wheel = e => { e.preventDefault(); zoom = Math.max(0.6, Math.min(12, zoom * Math.exp(e.deltaY * 0.001))); redraw(); };
  const menu = e => e.preventDefault();
  const lost = e => { e.preventDefault(); alive = false; };
  canvas.addEventListener("pointerdown", down); canvas.addEventListener("pointermove", move); canvas.addEventListener("pointerup", up); canvas.addEventListener("wheel", wheel, { passive: false }); canvas.addEventListener("contextmenu", menu); canvas.addEventListener("webglcontextlost", lost);
  const resize = new ResizeObserver(redraw); resize.observe(canvas);
  redraw();
  return {
    stats,
    get playing() { return playing; },
    get clip() { return clipIndex; },
    toggle() { if (!clips.length) return; playing = !playing; if (playing) { cancelAnimationFrame(frame); frame = 0; redraw(); } },
    select(i) { if (!clips[i]) return; clipIndex = i; clock = 0; pose.forEach((p, k) => { p.t = rest[k].t.slice(); p.r = rest[k].r.slice(); p.s = rest[k].s.slice(); }); redraw(); },
    wire(on) { wire = !!on; redraw(); },
    light() { lightYaw = 0.9; lightPitch = 0.95; redraw(); },
    view(name) { const v = { front: [0, 0], back: [Math.PI, 0], right: [Math.PI / 2, 0], left: [-Math.PI / 2, 0], top: [0, 1.57], bottom: [0, -1.57], perspective: [0.6, 0.35] }[name]; if (v) { [yaw, pitch] = v; redraw(); } },
    frame() { target = [0, 0, 0]; zoom = 2.6; redraw(); },
    shading(mode) { shading = mode; redraw(); },
    grid(on) { gridOn = !!on; redraw(); },
    get time() { return clock; },
    seek(t) { const c = clips[clipIndex]; if (!c) return; clock = Math.max(0, Math.min(c.duration, t)); redraw(); },
    dispose() {
      alive = false;
      if (frame) cancelAnimationFrame(frame);
      resize.disconnect();
      canvas.removeEventListener("pointerdown", down); canvas.removeEventListener("pointermove", move); canvas.removeEventListener("pointerup", up); canvas.removeEventListener("wheel", wheel); canvas.removeEventListener("contextmenu", menu); canvas.removeEventListener("webglcontextlost", lost);
      buffers.forEach(b => gl.deleteBuffer(b));
      textures.forEach(t => t && gl.deleteTexture(t));
      vaos.forEach(v => gl.deleteVertexArray(v));
      gl.deleteTexture(shadowTex); gl.deleteTexture(jointTex); gl.deleteFramebuffer(shadowFbo);
      gl.deleteProgram(main.prog); gl.deleteProgram(depth.prog);
    }
  };
}
if (typeof P === "object" && !P.maximize) P.maximize = '<path d="M4 8V4h4M20 8V4h-4M4 16v4h4M20 16v4h-4"/>';
document.head.insertAdjacentHTML("beforeend", `<style>
.m3-ws{align-items:stretch;justify-content:stretch;background:var(--bg);flex-direction:column;z-index:320}
.m3-top{display:flex;align-items:center;gap:6px;padding:8px 12px;border-bottom:1px solid var(--line);flex-wrap:wrap}
.m3-top .grow{flex:1}
.m3-top input{min-width:160px;max-width:320px}
.m3-body{flex:1;display:grid;grid-template-columns:220px minmax(0,1fr) 300px;min-height:0}
.m3-out,.m3-props{overflow:auto;padding:10px;display:grid;align-content:start;gap:8px;font-size:13px}
.m3-out{border-right:1px solid var(--line)}
.m3-props{border-left:1px solid var(--line)}
.m3-item{padding:7px 9px;border-radius:8px;cursor:pointer;display:flex;gap:6px;align-items:center}
.m3-item:hover{background:var(--hover)}
.m3-item.on{background:var(--hover);box-shadow:inset 3px 0 0 var(--accent)}
.m3-view{position:relative;background:var(--code-bg);min-width:0}
.m3-view canvas{width:100%;height:100%;display:block;touch-action:none;cursor:grab}
.m3-hint{position:absolute;left:10px;bottom:8px;font-size:11px;color:var(--text-2);pointer-events:none}
.m3-time{display:flex;align-items:center;gap:8px;padding:8px 12px;border-top:1px solid var(--line)}
.m3-time input[type=range]{flex:1}
.m3-grid3{display:grid;grid-template-columns:auto repeat(3,minmax(0,1fr));gap:4px;align-items:center}
.m3-grid3 input{width:100%;min-width:0}
.m3-sec{font-weight:600;color:var(--heading);margin-top:6px}
.m3-mat{display:grid;gap:4px;padding:8px;border-radius:8px;background:var(--line-2)}
@media (max-width:900px){.m3-body{grid-template-columns:minmax(0,1fr)}.m3-out,.m3-props{display:none}}
</style>`);

const WS = { id: null, viewer: null, materials: [], edits: {}, move: [0, 0, 0], turn: [0, 0, 0], size: [1, 1, 1], timer: 0, busy: false };

function wsModels() { return current().filter(m => m.status === "ready"); }

function wsClose() {
  const root = $("#m3ws");
  if (WS.viewer) { WS.viewer.dispose(); WS.viewer = null; }
  clearInterval(WS.timer);
  removeEventListener("keydown", wsKeys, true);
  if (root) root.remove();
  WS.id = null;
}

function wsProps(sel) {
  const s = WS.viewer ? WS.viewer.stats : null;
  const n3 = (label, key, values, step) => `<span class="sw-sub">${label}</span>${[0, 1, 2].map(k => `<input class="sw-other" type="number" step="${step}" data-ws-num="${key}" data-k="${k}" value="${values[k]}" aria-label="${label} ${"XYZ"[k]}">`).join("")}`;
  const mats = WS.materials.map(m => {
    const e = WS.edits[m.index] || {}, c = e.color || m.color;
    const hex = "#" + c.slice(0, 3).map(v => Math.round(Math.pow(Math.max(0, Math.min(1, v)), 1 / 2.2) * 255).toString(16).padStart(2, "0")).join("");
    return `<div class="m3-mat"><b>${esc(m.name)}${m.textured ? ` <span class="sw-sub">textured</span>` : ""}</b><label class="sw-row"><span class="sw-sub" style="width:70px">Color</span><input type="color" value="${hex}" data-ws-color="${m.index}"></label><label class="sw-row"><span class="sw-sub" style="width:70px">Metal</span><input type="range" min="0" max="1" step="0.01" value="${e.metallic ?? m.metallic}" data-ws-metal="${m.index}"></label><label class="sw-row"><span class="sw-sub" style="width:70px">Rough</span><input type="range" min="0" max="1" step="0.01" value="${e.roughness ?? m.roughness}" data-ws-rough="${m.index}"></label></div>`;
  }).join("");
  return `<div class="m3-sec">Object</div>${s ? statsGrid(s, sel) : ""}
<div class="m3-sec">Transform</div><div class="m3-grid3">${n3("Move", "move", WS.move, 0.05)}${n3("Turn °", "turn", WS.turn, 5)}${n3("Scale", "size", WS.size, 0.05)}</div>
<div class="m3-sec">Materials</div>${mats || `<p class="sw-sub">This model has no materials.</p>`}
<div class="sw-row"><button class="btn sm primary" data-ws="apply" ${WS.busy ? "disabled" : ""}>${WS.busy ? "Saving…" : "Apply changes"}</button><button class="btn sm" data-ws="reset">Reset</button></div>
<p class="sw-sub">Changes are saved as a new version of the model; models Cascade built are updated in place.</p>`;
}

function wsPaint() {
  const root = $("#m3ws");
  if (!root) return;
  const sel = wsModels().find(m => m.id === WS.id);
  if (!sel) { wsClose(); return; }
  $("#m3Out").innerHTML = `<div class="m3-sec">Models in this chat</div>` + wsModels().map(m => `<div class="m3-item${m.id === WS.id ? " on" : ""}" data-ws-open="${esc(m.id)}">${ic("cube")}<span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(m.title)}</span></div>`).join("")
    + (WS.materials.length ? `<div class="m3-sec">Materials</div>` + WS.materials.map(m => `<div class="m3-item"><span style="width:12px;height:12px;border-radius:3px;background:rgb(${m.color.slice(0, 3).map(v => Math.round(Math.pow(v, 1 / 2.2) * 255)).join(",")})"></span>${esc(m.name)}</div>`).join("") : "");
  $("#m3Props").innerHTML = wsProps(sel);
  $("#m3Title").value = sel.title;
  const clips = WS.viewer ? WS.viewer.stats.clips : [];
  $("#m3Time").innerHTML = clips.length ? `<button class="btn sm" data-ws="play">${WS.viewer.playing ? "Pause" : "Play"}</button>${clips.length > 1 ? `<select class="sw-other" data-ws-clip style="width:auto">${clips.map((c, i) => `<option value="${i}"${WS.viewer.clip === i ? " selected" : ""}>${esc(c.name)}</option>`).join("")}</select>` : `<span class="sw-sub">${esc(clips[0].name)}</span>`}<input type="range" min="0" max="${clips[WS.viewer.clip || 0].duration}" step="0.01" value="${WS.viewer.time}" data-ws-seek aria-label="Timeline"><span class="sw-sub" id="m3Clock">${WS.viewer.time.toFixed(2)} s</span>` : `<span class="sw-sub">No animation. Rig the model and add a preset from the 3D panel to animate it.</span>`;
}

async function wsLoad(id) {
  WS.id = id; WS.edits = {}; WS.move = [0, 0, 0]; WS.turn = [0, 0, 0]; WS.size = [1, 1, 1];
  if (WS.viewer) { WS.viewer.dispose(); WS.viewer = null; }
  const session = sessionOf(conv());
  try {
    const [bytes, mats] = await Promise.all([call("mesh_model", { session_id: session, id }), call("mesh_materials", { session_id: session, id }).catch(() => [])]);
    if (WS.id !== id || !$("#m3Canvas")) return;
    WS.materials = mats || [];
    WS.viewer = await Viewer($("#m3Canvas"), bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes).buffer, { play: false, grid: true, wire: false });
  } catch (e) { fail(e); }
  wsPaint();
}

function wsKeys(e) {
  if (!$("#m3ws") || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName)) return;
  const v = WS.viewer, k = e.key;
  const views = { "1": e.ctrlKey ? "back" : "front", "3": e.ctrlKey ? "left" : "right", "7": e.ctrlKey ? "bottom" : "top", "5": "perspective" };
  if (k === "Escape") { wsClose(); }
  else if (!v) return;
  else if (views[k]) v.view(views[k]);
  else if (k === "." || k === "Home" || k === "f") v.frame();
  else if (k === "z") { WS.wire = !WS.wire; v.wire(WS.wire); }
  else if (k === "g") { WS.grid = !WS.grid; v.grid(WS.grid); }
  else if (k === " ") { v.toggle(); wsPaint(); }
  else return;
  e.preventDefault(); e.stopPropagation();
}

function openWorkspace(id) {
  wsClose();
  WS.wire = false; WS.grid = true;
  document.body.insertAdjacentHTML("beforeend", `<div class="sp-veil m3-ws" id="m3ws" role="dialog" aria-label="3D workspace">
<div class="m3-top">${ic("cube")}<input class="sw-other" id="m3Title" aria-label="Model name"><span class="grow"></span>
<div class="seg">${[["front", "Front"], ["right", "Side"], ["top", "Top"], ["perspective", "Free"]].map(([v, l]) => `<button data-ws-view="${v}">${l}</button>`).join("")}</div>
<div class="seg"><button data-ws-shade="solid">Solid</button><button data-ws-shade="material" class="active">Material</button></div>
<button class="btn sm" data-ws="wire">Wireframe</button><button class="btn sm" data-ws="grid">Grid</button><button class="btn sm" data-ws="frame">Frame</button><button class="btn sm" data-ws="export">${ic("download")}Save GLB</button><button class="icon-btn" data-ws="close" title="Close (Esc)">${ic("x")}</button></div>
<div class="m3-body"><aside class="m3-out" id="m3Out"></aside><div class="m3-view"><canvas id="m3Canvas" aria-label="3D viewport"></canvas><div class="m3-hint">Drag to orbit · Ctrl or middle drag to pan · scroll to zoom · 1 3 7 views · F frame · Z wireframe · G grid · Space play</div></div><aside class="m3-props" id="m3Props"></aside></div>
<div class="m3-time" id="m3Time"></div></div>`);
  const root = $("#m3ws");
  const dark = document.documentElement.dataset.cascadeTone === "dark" || matchMedia("(prefers-color-scheme: dark)").matches && document.documentElement.dataset.cascadeTone !== "light";
  root.style.background = dark ? "#17181a" : "#f5f5f6";
  addEventListener("keydown", wsKeys, true);
  root.addEventListener("click", wsClick);
  root.addEventListener("input", wsInput);
  root.addEventListener("change", wsChange);
  WS.timer = setInterval(() => { const v = WS.viewer; if (!v || !v.playing) return; const r = $("[data-ws-seek]"), c = $("#m3Clock"); if (r) r.value = v.time; if (c) c.textContent = v.time.toFixed(2) + " s"; }, 100);
  wsLoad(id);
}

function wsInput(e) {
  const t = e.target, d = t.dataset;
  if (d.wsNum) { const v = parseFloat(t.value); if (isFinite(v)) WS[d.wsNum][+d.k] = v; }
  else if (d.wsColor) { const hex = t.value, c = [1, 3, 5].map(i => Math.pow(parseInt(hex.slice(i, i + 2), 16) / 255, 2.2)); const m = WS.materials.find(x => x.index === +d.wsColor); WS.edits[d.wsColor] = Object.assign(WS.edits[d.wsColor] || {}, { color: [...c, m ? m.color[3] : 1] }); }
  else if (d.wsMetal) WS.edits[d.wsMetal] = Object.assign(WS.edits[d.wsMetal] || {}, { metallic: +t.value });
  else if (d.wsRough) WS.edits[d.wsRough] = Object.assign(WS.edits[d.wsRough] || {}, { roughness: +t.value });
  else if (t.hasAttribute("data-ws-seek") && WS.viewer) { WS.viewer.seek(+t.value); const c = $("#m3Clock"); if (c) c.textContent = (+t.value).toFixed(2) + " s"; }
}

async function wsChange(e) {
  const t = e.target;
  if (t.id === "m3Title") {
    const title = t.value.trim();
    if (!title) return;
    try { await call("mesh_rename", { session_id: sessionOf(conv()), id: WS.id, title }); await refresh(sessionOf(conv())); wsPaint(); } catch (err) { fail(err); }
  } else if (t.hasAttribute("data-ws-clip") && WS.viewer) { WS.viewer.select(+t.value); wsPaint(); }
}

async function wsClick(e) {
  const t = e.target.closest("[data-ws],[data-ws-view],[data-ws-shade],[data-ws-open]");
  if (!t) return;
  const d = t.dataset, v = WS.viewer;
  if (d.wsOpen) { if (d.wsOpen !== WS.id) wsLoad(d.wsOpen); return; }
  if (d.wsView && v) { v.view(d.wsView); return; }
  if (d.wsShade && v) { v.shading(d.wsShade); t.parentElement.querySelectorAll("button").forEach(b => b.classList.toggle("active", b === t)); return; }
  const act = d.ws;
  if (act === "close") wsClose();
  else if (act === "wire" && v) { WS.wire = !WS.wire; v.wire(WS.wire); t.classList.toggle("primary", WS.wire); }
  else if (act === "grid" && v) { WS.grid = !WS.grid; v.grid(WS.grid); t.classList.toggle("primary", !WS.grid); }
  else if (act === "frame" && v) v.frame();
  else if (act === "play" && v) { v.toggle(); wsPaint(); }
  else if (act === "reset") { WS.edits = {}; WS.move = [0, 0, 0]; WS.turn = [0, 0, 0]; WS.size = [1, 1, 1]; wsPaint(); }
  else if (act === "export") { const sel = wsModels().find(m => m.id === WS.id); try { if (await call("mesh_export", { session_id: sessionOf(conv()), id: WS.id, name: sel ? sel.title : "model" })) toast("Model saved"); } catch (err) { fail(err); } }
  else if (act === "apply" && !WS.busy) {
    const materials = Object.entries(WS.edits).map(([index, e]) => Object.assign({ index: +index }, e));
    const moved = WS.move.some(x => x) || WS.turn.some(x => x) || WS.size.some(x => x !== 1);
    if (!moved && !materials.length) { toast("Nothing to apply"); return; }
    WS.busy = true; wsPaint();
    const session = sessionOf(conv());
    try {
      const mesh = await call("mesh_studio", { session_id: session, id: WS.id, studio: { action: "edit", translate: WS.move, rotate: WS.turn, scale: WS.size, materials } });
      await refresh(session);
      toast(mesh.id === WS.id ? "Model updated" : "Saved as a new version");
      WS.busy = false;
      wsLoad(mesh.id);
      return;
    } catch (err) { fail(err); }
    WS.busy = false; wsPaint();
  }
}

B.meshViewer = Viewer;
})();
