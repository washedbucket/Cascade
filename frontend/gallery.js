// This file is the media gallery panel. It lists the images, videos and audio clips that belong to the current conversation, opens one of them in a viewer, and offers simple editors: an image editor and a clip editor for trimming. It also starts the creation of new media through the makers table.
//
//
// - `origin`: the address the media files are served from, which differs on Windows and other systems.
// - `sessionOf` and `src`: find the conversation that owns a media item and build its address.
// - `view`: the panel state (items, open item, selected region, busy flag and enabled tools).
// - `show`, `grid`, `paint`, `refresh`: open and redraw the panel.
// - `MAKERS` and `makerOptions`: the choices for creating media of each kind.
// - `imageEditor` and `clipEditor`: the editors for an open item.
// - `open(item)`: opens a media item.
// - The last lines wrap the shared `fmt`, `runCommand`, `send` and `renderAll` functions so that the gallery refreshes with the conversation.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
if (Array.isArray(SD.providers) && !SD.providers.some(p => p[0] === "elevenlabs")) SD.providers.splice(Math.max(0, SD.providers.findIndex(p => p[0] === "custom")), 0, ["elevenlabs", "ElevenLabs", "", "Music and sound effects for media"]);
if (typeof P === "object" && !P.music) P.music = '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>';

const origin = /Windows/.test(navigator.userAgent) ? "http://media.localhost/" : "media://localhost/";
const sessionOf = c => c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null;
const view = { items: [], open: null, region: null, busy: false, tools: { edit: true, images: false, films: false, sounds: false, voice: false }, maker: "picture", mix: { track: "", db: -8, replace: false }, range: [0, 0], stamp: {} };
const src = item => `${origin}${encodeURIComponent(sessionOf(conv()))}/${item.id}?v=${view.stamp[item.id] || 0}`;
const time = s => { s = Math.max(0, +s || 0); const m = Math.floor(s / 60); return `${m}:${(s % 60).toFixed(1).padStart(4, "0")}`; };

$("#filePanel").insertAdjacentHTML("afterend", `<aside class="file-panel" id="mediaPanel" hidden style="width:min(620px,46vw)"><div class="panel-head"><strong id="mediaTitle">Media</strong><span class="grow"></span><span id="mediaTools" class="flex" style="gap:6px"></span><button class="icon-btn" id="mediaClose" title="Close">${ic("x")}</button></div><div class="files" id="mediaBody" style="padding:12px;display:grid;gap:10px;align-content:start;overflow:auto"></div><div class="file-foot" id="mediaFoot"></div></aside>`);
$("#filesBtn").insertAdjacentHTML("beforebegin", `<button class="icon-btn" id="mediaBtn" title="Pictures, videos and sounds in this chat">${ic("image")}</button>`);
const panel = $("#mediaPanel"), body = $("#mediaBody"), tools = $("#mediaTools"), foot = $("#mediaFoot"), btn = $("#mediaBtn");

function show(open) {
  panel.hidden = !open;
  btn.classList.toggle("active", open);
  if (open) {
    ["#filePanel", "#studyPanel", "#meshPanel", "#artPanel"].forEach(s => { const p = $(s); if (p) p.hidden = true; });
    ["#filesBtn", "#studyBtn", "#meshBtn", "#artBtn"].forEach(s => { const b = $(s); if (b) b.classList.remove("active"); });
  } else {
    const v = body.querySelector("video,audio"); if (v) v.pause();
  }
}
["#filesBtn", "#studyBtn", "#meshBtn", "#artBtn"].forEach(s => { const b = $(s); if (b) b.addEventListener("click", () => { if (!panel.hidden) show(false); }); });

const MAKERS = {
  picture: { label: "Picture", need: "images", hint: "Describe the picture, for example: a paper boat on a rainy street, soft evening light", button: "Draw", busy: "Drawing…", note: "Sends the description to your OpenAI provider's image model." },
  video: { label: "Video", need: "films", hint: "Describe the shot, for example: slow dolly past a lighthouse at dusk, waves below, warm light", button: "Film", busy: "Filming, this takes a few minutes…", note: "Sends the description to your OpenAI provider's video model (Sora)." },
  music: { label: "Music", need: "sounds", hint: "Describe the music, for example: calm lo-fi piano with soft rain, 80 bpm", button: "Compose", busy: "Composing…", note: "Sends the description to ElevenLabs." },
  effect: { label: "Sound effect", need: "sounds", hint: "Describe the sound, for example: a heavy wooden door creaks open", button: "Make", busy: "Making…", note: "Sends the description to ElevenLabs." },
  voice: { label: "Voice memo", need: "voice", hint: "What should be said, for example: Hi, the report is ready and the numbers look good.", button: "Record", busy: "Recording…", note: "Spoken with the voice in your voice settings; the system voice stays on this computer." },
};
const KIND_ICON = { image: "image", video: "play", audio: "music" };

function makerOptions(k) {
  if (k === "picture") return `<div class="seg">${["1024x1024", "1536x1024", "1024x1536"].map((s, i) => `<button data-md="size" data-s="${s}" class="${(view.size || "1024x1024") === s ? "active" : ""}">${["Square", "Wide", "Tall"][i]}</button>`).join("")}</div>`;
  if (k === "video") return `<div class="seg">${[4, 8, 12].map(n => `<button data-md="secs" data-n="${n}" class="${(view.secs || 8) === n ? "active" : ""}">${n} s</button>`).join("")}</div><div class="seg">${[["1280x720", "Wide"], ["720x1280", "Tall"]].map(([v, l]) => `<button data-md="fsize" data-s="${v}" class="${(view.fsize || "1280x720") === v ? "active" : ""}">${l}</button>`).join("")}</div>`;
  if (k === "music") return `<div class="seg">${[30, 60, 120, 180].map(n => `<button data-md="msecs" data-n="${n}" class="${(view.msecs || 60) === n ? "active" : ""}">${n < 60 ? n + " s" : n / 60 + " min"}</button>`).join("")}</div><label class="flex sw-sub" style="gap:6px"><input type="checkbox" data-md-field="instrumental" ${view.instrumental ? "checked" : ""}>No vocals</label>`;
  return "";
}

function grid() {
  $("#mediaTitle").textContent = "Media";
  tools.innerHTML = `<button class="btn sm" data-md="add">${ic("upload")}Add</button>`;
  const usable = Object.keys(MAKERS).filter(k => view.tools[MAKERS[k].need]);
  if (usable.length && !usable.includes(view.maker)) view.maker = usable[0];
  const k = view.maker, mk = MAKERS[k];
  const make = usable.length ? `<div class="sw" style="margin:0"><div class="sw-head">${ic("sparkles")}<span class="grow">Make something</span></div><div class="seg" style="margin-bottom:8px;flex-wrap:wrap">${usable.map(u => `<button data-md="maker" data-k="${u}" class="${u === k ? "active" : ""}">${MAKERS[u].label}</button>`).join("")}</div><textarea class="sw-other" rows="2" data-md-field="prompt" placeholder="${esc(mk.hint)}"></textarea><div class="sw-row" style="flex-wrap:wrap;gap:6px">${makerOptions(k)}<span class="grow"></span><button class="btn sm primary" data-md="create" ${view.busy ? "disabled" : ""}>${view.busy ? mk.busy : mk.button}</button></div><div class="sw-sub">${mk.note}</div></div>` : `<div class="sw-sub">Add an OpenAI provider under Models &amp; API to draw pictures and film videos, an ElevenLabs key for music and sound effects, and turn on reading aloud in voice settings for voice memos.</div>`;
  const tiles = view.items.slice().reverse().map(m => `<button class="btn" data-md="open" data-id="${m.id}" style="height:auto;padding:0;overflow:hidden;display:grid;border-radius:10px;text-align:left">${m.kind === "image" ? `<img loading="lazy" decoding="async" alt="${esc(m.title)}" src="${src(m)}" style="width:100%;aspect-ratio:1;object-fit:cover;display:block">` : `<div style="aspect-ratio:1;display:grid;place-items:center;background:var(--code-bg)">${ic(KIND_ICON[m.kind] || "play")}</div>`}<span class="sw-sub" style="padding:6px 8px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(m.title)}</span></button>`).join("");
  body.innerHTML = make + (tiles ? `<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(130px,1fr));gap:8px">${tiles}</div>` : `<div class="empty-list">Nothing here yet. Add a picture, video or sound, make one, or ask the assistant.</div>`);
  const count = kind => view.items.filter(m => m.kind === kind).length;
  const n = (c, w) => `${c} ${w}${c === 1 ? "" : "s"}`;
  foot.textContent = `${n(count("image"), "picture")} · ${n(count("video"), "video")} · ${n(count("audio"), "sound")}`;
}

function imageEditor(m) {
  $("#mediaTitle").textContent = m.title;
  tools.innerHTML = `<button class="icon-btn" data-md="export" title="Save">${ic("download")}</button><button class="icon-btn" data-md="remove" title="Remove">${ic("trash")}</button><button class="icon-btn" data-md="back" title="All media">${ic("arrowLeft")}</button>`;
  const r = view.region;
  body.innerHTML = `<div id="mdStage" style="position:relative;user-select:none;touch-action:none;cursor:crosshair;border-radius:10px;overflow:hidden;background:var(--code-bg)"><img loading="lazy" decoding="async" alt="${esc(m.title)}" src="${src(m)}" draggable="false" style="width:100%;display:block">${r ? `<div style="position:absolute;left:${r.x * 100}%;top:${r.y * 100}%;width:${r.w * 100}%;height:${r.h * 100}%;border:2px solid var(--accent);box-shadow:0 0 0 9999px rgba(0,0,0,.35);border-radius:4px;pointer-events:none"></div>` : ""}</div>
  <div class="sw-sub">${r ? "Only the selected area changes." : "Drag on the picture to select the area to change, or describe a change to the whole picture."} ${m.width}×${m.height}${m.prompt ? " · " + esc(m.prompt.slice(0, 200)) : ""}</div>
  ${view.tools.images ? `<div class="sw" style="margin:0"><textarea class="sw-other" rows="2" data-md-field="edit" placeholder="${r ? "What should this area become? For example: a red umbrella" : "Describe the change, for example: make it a snowy night"}"></textarea><div class="sw-row">${r ? `<button class="btn sm" data-md="clear">Clear selection</button>` : ""}<span class="grow"></span><button class="btn sm primary" data-md="edit" ${view.busy ? "disabled" : ""}>${view.busy ? "Editing…" : r ? "Edit selection" : "Edit picture"}</button></div><div class="sw-sub">Sends the picture${r ? ", the selection" : ""} and your words to your OpenAI provider's image model. The original is kept.</div></div>` : ""}`;
  foot.textContent = m.source ? "Edited from an earlier picture" : "";
  const stage = $("#mdStage");
  let start = null;
  const point = e => { const b = stage.getBoundingClientRect(); if (!b.width || !b.height) return [0, 0]; return [Math.min(1, Math.max(0, (e.clientX - b.left) / b.width)), Math.min(1, Math.max(0, (e.clientY - b.top) / b.height))]; };
  stage.onpointerdown = e => { if (!stage.getBoundingClientRect().height) return; start = point(e); stage.setPointerCapture(e.pointerId); };
  stage.onpointermove = e => {
    if (!start) return;
    const [x, y] = point(e);
    view.region = { x: Math.min(start[0], x), y: Math.min(start[1], y), w: Math.abs(x - start[0]), h: Math.abs(y - start[1]) };
    const box = stage.querySelector("div") || stage.appendChild(document.createElement("div"));
    Object.assign(box.style, { position: "absolute", left: view.region.x * 100 + "%", top: view.region.y * 100 + "%", width: view.region.w * 100 + "%", height: view.region.h * 100 + "%", border: "2px solid var(--accent)", boxShadow: "0 0 0 9999px rgba(0,0,0,.35)", borderRadius: "4px", pointerEvents: "none" });
  };
  stage.onpointerup = () => { start = null; if (view.region && (view.region.w < 0.01 || view.region.h < 0.01)) view.region = null; imageEditor(m); };
}

function clipEditor(m) {
  const video = m.kind === "video";
  $("#mediaTitle").textContent = m.title;
  tools.innerHTML = `<button class="icon-btn" data-md="export" title="Save">${ic("download")}</button><button class="icon-btn" data-md="remove" title="Remove">${ic("trash")}</button><button class="icon-btn" data-md="back" title="All media">${ic("arrowLeft")}</button>`;
  const [a, b] = view.range;
  const others = view.items.filter(x => x.kind !== "image" && x.id !== m.id);
  if (view.mix.track && !others.some(x => x.id === view.mix.track)) view.mix.track = "";
  const btn = (op, label) => `<button class="btn sm" data-md="op" data-op="${op}" ${view.busy ? "disabled" : ""}>${label}</button>`;
  const ops = view.tools.edit !== false ? `<div class="sw-sub" style="margin-top:4px">Selected range</div>
  <div class="sw-row" style="flex-wrap:wrap;gap:6px">${btn("cut", "Delete")}${btn("keep", "Keep only")}${btn("mute", "Mute")}${btn("louder", "Louder")}${btn("quieter", "Quieter")}</div>
  <div class="sw-sub" style="margin-top:4px">Whole ${video ? "video" : "sound"}</div>
  <div class="sw-row" style="flex-wrap:wrap;gap:6px">${btn("fade_in", "Fade in")}${btn("fade_out", "Fade out")}${btn("normalize", "Even loudness")}${btn("denoise", "Remove noise")}${btn("slow", "0.5×")}${btn("fast", "2×")}${video ? btn("frame", "Save frame") + btn("strip_audio", "Remove sound") + btn("extract_audio", "Sound only") : ""}</div>
  ${others.length ? `<div class="sw-sub" style="margin-top:4px">Add a sound on top</div><div class="sw-row" style="flex-wrap:wrap;gap:6px"><select class="input" data-md-field="track" style="max-width:220px"><option value="">Choose a sound…</option>${others.map(x => `<option value="${x.id}" ${view.mix.track === x.id ? "selected" : ""}>${esc(x.title)}</option>`).join("")}</select><select class="input" data-md-field="mixdb" title="Volume of the added sound">${[0, -4, -8, -12, -18].map(d => `<option value="${d}" ${view.mix.db === d ? "selected" : ""}>${d ? d + " dB" : "Same level"}</option>`).join("")}</select>${video ? `<label class="flex sw-sub" style="gap:6px"><input type="checkbox" data-md-field="replace" ${view.mix.replace ? "checked" : ""}>Replace the video's sound</label>` : ""}<span class="grow"></span>${btn("soundtrack", "Add")}</div><div class="sw-sub">It starts at the selected range's start, or at the playhead.</div>` : ""}` : "";
  body.innerHTML = `${video ? `<video src="${src(m)}" controls preload="metadata" style="width:100%;border-radius:10px;background:#000"></video>` : `<div style="display:grid;place-items:center;height:90px;border-radius:10px;background:var(--code-bg)">${ic("music")}</div><audio src="${src(m)}" controls preload="metadata" style="width:100%"></audio>`}
  <div id="mdTrack" style="position:relative;height:34px;border-radius:8px;background:var(--line-2);cursor:pointer" title="Drag to select a time range"><div id="mdSel" style="position:absolute;top:0;bottom:0;background:var(--accent-soft);border:2px solid var(--accent);border-radius:6px;display:none"></div><div id="mdHead" style="position:absolute;top:-3px;bottom:-3px;width:2px;background:var(--text)"></div></div>
  <div class="sw-row"><span class="sw-sub" id="mdRange">${b > a ? `Selected ${time(a)} to ${time(b)} (${(b - a).toFixed(1)} s)` : "Drag on the bar to select a time range."}</span><span class="grow"></span><button class="btn sm" data-md="mark-start">Start here</button><button class="btn sm" data-md="mark-end">End here</button></div>
  ${ops}
  <div class="sw-sub">Edits run on this computer in Cascade and make a new item; the original stays. You can also ask the assistant, for example: make 0:12 to 0:18 quieter and put the music under it.</div>`;
  foot.textContent = `${(m.bytes / 1048576).toFixed(1)} MB${m.prompt ? " · " + m.prompt.slice(0, 80) : ""}${view.busy ? " · working…" : ""}`;
  const player = body.querySelector("video,audio"), track = $("#mdTrack"), sel = $("#mdSel"), head = $("#mdHead");
  const paintSel = () => {
    const d = player.duration || 0;
    const [x, y] = view.range;
    if (d > 0 && y > x) Object.assign(sel.style, { display: "block", left: x / d * 100 + "%", width: (y - x) / d * 100 + "%" }); else sel.style.display = "none";
    head.style.left = d ? (player.currentTime / d * 100) + "%" : "0";
    $("#mdRange").textContent = y > x ? `Selected ${time(x)} to ${time(y)} (${(y - x).toFixed(1)} s)` : "Drag on the bar to select a time range.";
  };
  player.addEventListener("loadedmetadata", paintSel);
  player.addEventListener("timeupdate", paintSel);
  let from = null;
  const at = e => { const r = track.getBoundingClientRect(); return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * (player.duration || 0); };
  track.onpointerdown = e => { from = at(e); track.setPointerCapture(e.pointerId); player.currentTime = from; view.range = [from, from]; paintSel(); };
  track.onpointermove = e => { if (from === null) return; const t = at(e); view.range = [Math.min(from, t), Math.max(from, t)]; player.currentTime = t; paintSel(); };
  track.onpointerup = () => { from = null; };
  view.video = player;
}

function paint() {
  if (panel.hidden) return;
  const m = view.items.find(x => x.id === view.open);
  if (!m) grid(); else if (m.kind === "image") imageEditor(m); else clipEditor(m);
}

async function refresh() {
  const id = sessionOf(conv());
  if (!id) { view.items = []; return; }
  try { view.items = await call("media_list", { session_id: id }); } catch (_) { view.items = []; }
}

async function open(item) {
  if (!sessionOf(conv())) { toast("Media belongs to a chat; send a message first"); return; }
  try { view.tools = await call("media_tools"); } catch (_) {}
  await refresh();
  view.open = item || null; view.region = null; view.range = [0, 0];
  show(true); paint();
}
B.openMedia = open;

panel.addEventListener("click", async e => {
  const t = e.target.closest("[data-md]");
  if (!t) return;
  const session = sessionOf(conv()), act = t.dataset.md;
  const m = view.items.find(x => x.id === view.open);
  const run = async (work, done) => {
    view.busy = true; paint();
    try { const made = await work(); await refresh(); if (made && done) view.open = made.id; view.region = null; view.range = [0, 0]; }
    catch (err) { fail(err); }
    finally { view.busy = false; paint(); }
  };
  if (act === "add") { try { const made = await call("media_add", { session_id: session }); if (made) { await refresh(); view.open = made.id; paint(); } } catch (err) { fail(err); } }
  else if (act === "size") { view.size = t.dataset.s; paint(); }
  else if (act === "maker") { view.maker = t.dataset.k; paint(); }
  else if (act === "secs") { view.secs = +t.dataset.n; paint(); }
  else if (act === "fsize") { view.fsize = t.dataset.s; paint(); }
  else if (act === "msecs") { view.msecs = +t.dataset.n; paint(); }
  else if (act === "create") {
    const prompt = (panel.querySelector('[data-md-field="prompt"]') || {}).value || "";
    if (!prompt.trim()) { toast("Describe it first"); return; }
    const k = view.maker;
    if (k === "picture") run(() => call("media_create", { session_id: session, prompt, size: view.size || "1024x1024" }), true);
    else if (k === "video") run(() => call("media_film", { session_id: session, prompt, seconds: view.secs || 8, size: view.fsize || "1280x720" }), true);
    else if (k === "music") run(() => call("media_sound", { session_id: session, prompt, seconds: view.msecs || 60, music: true, instrumental: !!view.instrumental }), true);
    else if (k === "effect") run(() => call("media_sound", { session_id: session, prompt, seconds: null, music: false, instrumental: null }), true);
    else if (k === "voice") run(() => call("media_voice", { session_id: session, text: prompt }), true);
  }
  else if (act === "open") { view.open = t.dataset.id; view.region = null; view.range = [0, 0]; paint(); }
  else if (act === "back") { view.open = null; paint(); }
  else if (act === "clear") { view.region = null; paint(); }
  else if (act === "edit" && m) {
    const prompt = (panel.querySelector('[data-md-field="edit"]') || {}).value || "";
    if (!prompt.trim()) { toast("Describe the change first"); return; }
    run(() => call("media_edit", { session_id: session, id: m.id, prompt, region: view.region }), true);
  }
  else if (act === "mark-start" && view.video) { view.range = [view.video.currentTime, Math.max(view.video.currentTime, view.range[1])]; paint(); }
  else if (act === "mark-end" && view.video) { view.range = [Math.min(view.range[0], view.video.currentTime), view.video.currentTime]; paint(); }
  else if (act === "op" && m) {
    const [start, end] = view.range, kind = t.dataset.op, here = view.video ? view.video.currentTime : 0;
    const ranged = ["cut", "keep", "mute", "louder", "quieter"];
    if (ranged.includes(kind) && !(end - start >= 0.05)) { toast("Select a time range first"); return; }
    let op;
    if (kind === "frame") op = { op: "frame", at: here };
    else if (kind === "slow" || kind === "fast") op = { op: "speed", factor: kind === "slow" ? 0.5 : 2 };
    else if (kind === "louder" || kind === "quieter") op = { op: "volume", start, end, decibels: kind === "louder" ? 6 : -10 };
    else if (kind === "fade_in" || kind === "fade_out") op = { op: kind, seconds: 2 };
    else if (kind === "soundtrack") {
      if (!view.mix.track) { toast("Choose the sound to add"); return; }
      op = { op: "soundtrack", track: view.mix.track, at: end - start >= 0.05 ? start : here, decibels: view.mix.db, replace: m.kind === "video" && view.mix.replace };
    }
    else if (ranged.includes(kind)) op = { op: kind, start, end };
    else op = { op: kind };
    run(() => call("media_clip", { session_id: session, id: m.id, op }), true);
  }
  else if (act === "export" && m) { try { if (await call("media_export", { session_id: session, id: m.id })) toast("Saved"); } catch (err) { fail(err); } }
  else if (act === "remove" && m) { if (!confirm(`Remove "${m.title}" from this chat?`)) return; try { view.items = await call("media_remove", { session_id: session, id: m.id }); view.open = null; paint(); } catch (err) { fail(err); } }
});
panel.addEventListener("change", e => {
  const f = e.target.dataset && e.target.dataset.mdField;
  if (f === "track") view.mix.track = e.target.value;
  else if (f === "mixdb") view.mix.db = +e.target.value;
  else if (f === "replace") view.mix.replace = e.target.checked;
  else if (f === "instrumental") view.instrumental = e.target.checked;
});
$("#mediaClose").onclick = () => show(false);
btn.onclick = () => panel.hidden ? open() : show(false);

const voiceFmt = window.fmt;
window.fmt = function (t) {
  const text = String(t || "");
  if (!/```voice/.test(text)) return voiceFmt(text);
  const players = [];
  const rest = text.replace(/^```voice[ \t]*\n([0-9a-f]{16})\n```[ \t]*$/gm, (_, id) => {
    const session = sessionOf(conv());
    players.push(session ? `<div class="sw" style="margin:6px 0;max-width:420px"><div class="sw-head">${ic("music")}<span class="grow"><b>Voice message</b></span></div><audio controls preload="metadata" src="${origin}${encodeURIComponent(session)}/${id}" style="width:100%;height:36px"></audio></div>` : "");
    return `\n\nCASCADEVOICE${players.length - 1}END\n\n`;
  });
  let html = voiceFmt(rest);
  players.forEach((p, i) => { html = html.replace(new RegExp(`(<p>)?CASCADEVOICE${i}END(</p>)?`), p); });
  return html;
};

COMMANDS.splice(COMMANDS.length - 1, 0, ["/media", "Pictures, videos and sounds in this chat: make them, edit a selection or a time range"]);
const baseRun = window.runCommand;
window.runCommand = function (c) {
  if (c === "/media") { input.value = ""; $("#commandMenu").hidden = true; autoGrow(); open(); return; }
  baseRun(c);
};
const baseSend = window.send;
window.send = function () {
  if (/^\/media$/i.test(input.value.trim())) { input.value = ""; autoGrow(); open(); return; }
  baseSend();
};

let lastSession = null, lastCount = -1;
const baseRender = window.renderAll;
window.renderAll = function () {
  baseRender.apply(this, arguments);
  const c = conv(), id = sessionOf(c), count = c && c.msgs ? c.msgs.length : 0;
  btn.hidden = !id;
  if (id !== lastSession) { lastSession = id; lastCount = count; view.open = null; view.items = []; if (!id) show(false); else refresh().then(paint); }
  else if (id && count !== lastCount) {
    lastCount = count;
    const before = new Set(view.items.map(m => m.id));
    refresh().then(() => { const fresh = view.items.filter(m => !before.has(m.id) && m.kind !== "audio"); if (fresh.length && fresh.length < 4) { view.open = fresh[fresh.length - 1].id; if (panel.hidden) show(true); } paint(); });
  }
};
})();
