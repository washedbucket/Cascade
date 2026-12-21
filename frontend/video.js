// Video understanding, after Gemini's video view: a video dropped or picked into the composer becomes something any
// picture-only model can read. Cascade's native watcher (src/vision/watch.rs) handles it first; when it cannot read
// the file, the webview's own sandboxed decoder does it here. Frames are chosen where the
// picture changes (scene cuts) and spread over the whole clip, drawn into contact sheets with each tile's time burned
// in, and the sound is transcribed in 30-second pieces with times. Times in the answer ([01:23]) become buttons that
// jump the video viewer there. The viewer can zoom: it sends denser frames around a moment or a span, and when the
// model writes "ZOOM 01:20-01:40" on its own line it gets those frames by itself, a few times per chat at most.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call } = B;

const TILE_W = 320, TILE_H = 180, COLS = 4, ROWS = 4, PER_SHEET = COLS * ROWS;
const MAX_SHEETS = 4, MAX_IMAGES = 8, SCAN_MAX = 240, AUDIO_PIECE = 30, AUDIO_MAX_SECONDS = 40 * 60;
const AUDIO_DECODE_LIMIT = 400 * 1024 * 1024, AUTO_ZOOMS = 3;
const VIDEO_TYPES = /^video\//, VIDEO_NAMES = /\.(mp4|m4v|mov|webm|mkv|ogv|avi)$/i;
// name -> { url, duration, width, height, file }
const videos = new Map();
// conversation id -> automatic zooms done
const zooms = new Map();
// assistant messages whose ZOOM lines were acted on
const handled = new Set();
let viewer = null;

document.head.insertAdjacentHTML("beforeend", `<style>
.vts{display:inline-flex;align-items:center;gap:3px;border:1px solid var(--line);border-radius:999px;padding:0 7px;margin:0 1px;font:600 11.5px var(--mono,monospace);background:var(--panel);color:var(--accent);cursor:pointer;vertical-align:baseline}
.vts:hover{border-color:var(--accent)}
#videoViewer{position:fixed;right:18px;bottom:18px;width:420px;max-width:calc(100vw - 32px);z-index:60;border:1px solid var(--line);border-radius:16px;background:var(--panel);box-shadow:0 12px 40px rgba(0,0,0,.28);display:grid;gap:8px;padding:10px}
#videoViewer video{width:100%;border-radius:10px;background:#000;max-height:260px}
#videoViewer .vv-head{display:flex;align-items:center;gap:8px}#videoViewer .vv-head b{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--heading);font-size:13px}
#videoViewer .vv-row{display:flex;flex-wrap:wrap;gap:6px}
#videoViewer .vv-marks{position:relative;height:16px;border-radius:6px;background:var(--line-2)}
#videoViewer .vv-marks i{position:absolute;top:2px;width:4px;height:12px;border-radius:2px;background:var(--accent);cursor:pointer}
.vv-progress{font-size:12px;color:var(--text-3)}
</style>`);

const pad = n => String(n).padStart(2, "0");
function clock(t) {
  t = Math.max(0, Math.round(t));
  const h = Math.floor(t / 3600), m = Math.floor(t / 60) % 60, s = t % 60;
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}
function seconds(text) {
  const p = String(text).split(":").map(Number);
  if (p.some(x => !Number.isFinite(x))) return NaN;
  return p.length === 3 ? p[0] * 3600 + p[1] * 60 + p[2] : p[0] * 60 + p[1];
}
const isVideo = f => VIDEO_TYPES.test(f.type || "") || VIDEO_NAMES.test(f.name || "");

function openVideo(url) {
  return new Promise((resolve, reject) => {
    const v = document.createElement("video");
    v.muted = true; v.preload = "auto"; v.playsInline = true; v.src = url;
    v.onloadedmetadata = () => (Number.isFinite(v.duration) && v.duration > 0 ? resolve(v) : reject(new Error("the video has no length")));
    v.onerror = () => reject(new Error("this video format cannot be played here; MP4 (H.264) and WebM work"));
  });
}
function seek(v, t) {
  return new Promise(resolve => {
    const done = () => { v.removeEventListener("seeked", done); resolve(); };
    v.addEventListener("seeked", done);
    v.currentTime = Math.min(Math.max(0, t), Math.max(0, v.duration - 0.05));
    setTimeout(done, 2500);
  });
}

// Small grey thumbnails over the clip; a frame's score is how much it differs from the one before.
async function scan(v, from, to, count, progress) {
  const c = document.createElement("canvas"); c.width = 32; c.height = 18;
  const g = c.getContext("2d", { willReadFrequently: true });
  let prev = null;
  const out = [];
  for (let i = 0; i < count; i++) {
    const t = from + (to - from) * (i + 0.5) / count;
    await seek(v, t);
    g.drawImage(v, 0, 0, 32, 18);
    const px = g.getImageData(0, 0, 32, 18).data;
    const luma = new Float32Array(32 * 18);
    for (let j = 0; j < luma.length; j++) luma[j] = px[j * 4] * 0.299 + px[j * 4 + 1] * 0.587 + px[j * 4 + 2] * 0.114;
    let diff = 0;
    if (prev) for (let j = 0; j < luma.length; j++) diff += Math.abs(luma[j] - prev[j]);
    out.push({ t, score: prev ? diff / luma.length : 255 });
    prev = luma;
    if (progress && i % 8 === 0) progress(`Watching ${Math.round(i / count * 100)}%`);
  }
  return out;
}

// Picks `want` times: half at the strongest picture changes, the rest spread evenly, in time order.
function pick(points, want, from, to) {
  if (points.length <= want) return points.map(p => p.t);
  const chosen = new Set();
  const gap = (to - from) / want / 2;
  for (const p of [...points].sort((a, b) => b.score - a.score)) {
    if (chosen.size >= Math.ceil(want / 2)) break;
    if ([...chosen].every(t => Math.abs(t - p.t) >= gap)) chosen.add(p.t);
  }
  for (let i = 0; chosen.size < want && i < want * 4; i++) {
    const t = from + (to - from) * ((i % want) + 0.5) / want;
    const near = points.reduce((a, b) => (Math.abs(b.t - t) < Math.abs(a.t - t) ? b : a)).t;
    if ([...chosen].every(x => Math.abs(x - near) >= gap / 2)) chosen.add(near);
  }
  return [...chosen].sort((a, b) => a - b);
}

// Draws frames at `times` into contact sheets of 4×4 tiles, each labelled with its time.
async function sheets(v, times, progress) {
  const out = [];
  for (let s = 0; s < times.length; s += PER_SHEET) {
    const part = times.slice(s, s + PER_SHEET);
    const rows = Math.ceil(part.length / COLS);
    const c = document.createElement("canvas"); c.width = TILE_W * Math.min(COLS, part.length); c.height = TILE_H * rows;
    const g = c.getContext("2d");
    g.fillStyle = "#000"; g.fillRect(0, 0, c.width, c.height);
    for (let i = 0; i < part.length; i++) {
      await seek(v, part[i]);
      const x = (i % COLS) * TILE_W, y = Math.floor(i / COLS) * TILE_H;
      const scale = Math.min(TILE_W / v.videoWidth, TILE_H / v.videoHeight);
      const w = v.videoWidth * scale, h = v.videoHeight * scale;
      g.drawImage(v, x + (TILE_W - w) / 2, y + (TILE_H - h) / 2, w, h);
      const label = clock(part[i]);
      g.font = "bold 16px system-ui, sans-serif";
      const tw = g.measureText(label).width;
      g.fillStyle = "rgba(0,0,0,.72)"; g.fillRect(x + 6, y + TILE_H - 28, tw + 12, 22);
      g.fillStyle = "#fff"; g.fillText(label, x + 12, y + TILE_H - 12);
      g.strokeStyle = "rgba(255,255,255,.35)"; g.strokeRect(x + 0.5, y + 0.5, TILE_W - 1, TILE_H - 1);
      if (progress) progress(`Frames ${s + i + 1}/${times.length}`);
    }
    out.push({ data: c.toDataURL("image/jpeg", 0.82).split(",")[1], from: part[0], to: part[part.length - 1] });
  }
  return out;
}

function wavBase64(samples, rate) {
  const out = new DataView(new ArrayBuffer(44 + samples.length * 2));
  const text = (o, s) => { for (let i = 0; i < s.length; i++) out.setUint8(o + i, s.charCodeAt(i)); };
  text(0, "RIFF"); out.setUint32(4, 36 + samples.length * 2, true); text(8, "WAVEfmt "); out.setUint32(16, 16, true);
  out.setUint16(20, 1, true); out.setUint16(22, 1, true); out.setUint32(24, rate, true); out.setUint32(28, rate * 2, true);
  out.setUint16(32, 2, true); out.setUint16(34, 16, true); text(36, "data"); out.setUint32(40, samples.length * 2, true);
  for (let i = 0; i < samples.length; i++) { const s = Math.max(-1, Math.min(1, samples[i])); out.setInt16(44 + i * 2, s < 0 ? s * 0x8000 : s * 0x7fff, true); }
  const bytes = new Uint8Array(out.buffer);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

// The sound as timed lines, or an empty list when the clip is silent, too large or nothing can transcribe.
async function transcript(file, progress) {
  if (file.size > AUDIO_DECODE_LIMIT) return [];
  let audio;
  try {
    const ctx = new OfflineAudioContext(1, 16000, 16000);
    audio = await ctx.decodeAudioData(await file.arrayBuffer());
  } catch (_) { return []; }
  const seconds = Math.min(audio.duration, AUDIO_MAX_SECONDS);
  const target = 16000;
  const rendered = await (async () => {
    const off = new OfflineAudioContext(1, Math.ceil(seconds * target), target);
    const src = off.createBufferSource(); src.buffer = audio; src.connect(off.destination); src.start();
    return (await off.startRendering()).getChannelData(0);
  })();
  const lines = [];
  for (let at = 0; at < seconds; at += AUDIO_PIECE) {
    const piece = rendered.subarray(Math.floor(at * target), Math.floor(Math.min(seconds, at + AUDIO_PIECE) * target));
    let energy = 0;
    for (let i = 0; i < piece.length; i += 16) energy += piece[i] * piece[i];
    // silence
    if (energy / (piece.length / 16) < 1e-5) continue;
    progress && progress(`Listening ${clock(at)}`);
    try {
      const text = await call("voice_transcribe", { data: wavBase64(piece, target), media_type: "audio/wav" });
      if (text && text.trim()) lines.push(`[${clock(at)}] ${text.trim()}`);
    } catch (_) { if (!lines.length) return []; }
  }
  return lines;
}

function addImage(name, data) {
  S.files.push({ name, type: "image", data, media_type: "image/jpeg" });
}
function room() {
  return Math.max(0, MAX_IMAGES - S.files.filter(f => f.type === "image").length);
}

const GUIDE = "Answer with times in [mm:ss] form (or [h:mm:ss]) so the person can jump to them. Each tile in the contact sheets is one frame, labelled with its time in the bottom-left corner; read them left to right, top to bottom. If you need a closer look at a span, write a line with only ZOOM mm:ss-mm:ss and denser frames of that span will follow.";

// Cascade's own watcher (src/vision/watch.rs): keyframes decoded in parallel, one frame per shot, a transcript cut
// at pauses. Much faster than seeking the player; `null` when it cannot read the file, so the player takes over.
async function watchNative(file, progress) {
  const invoke = window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke;
  if (!invoke || file.size > 1.5 * 1024 * 1024 * 1024) return null;
  progress("reading");
  const bytes = new Uint8Array(await file.arrayBuffer());
  progress("watching");
  try {
    return await invoke("video_watch", bytes, { headers: { name: encodeURIComponent(file.name), frames: String(Math.max(4, Math.min(room(), MAX_SHEETS) * PER_SHEET)), "per-sheet": String(PER_SHEET) } });
  } catch (e) { console.warn("native video watcher:", e); return null; }
}

async function watch(file) {
  const entry = { name: file.name + " (watching…)", type: "file", text: "" };
  S.files.push(entry); renderComposer();
  const progress = text => { entry.name = `${file.name} (${text})`; renderComposer(); };
  const url = URL.createObjectURL(file);
  if (!room()) { S.files = S.files.filter(f => f !== entry); renderComposer(); URL.revokeObjectURL(url); toast(`a message holds at most ${MAX_IMAGES} pictures; remove some first`); return; }
  const native = await watchNative(file, progress);
  if (native) {
    videos.set(file.name, { url, duration: native.duration, width: native.width, height: native.height, file, id: native.id });
    S.files = S.files.filter(f => f !== entry);
    native.sheets.forEach((s, i) => addImage(`${file.name} frames ${clock(s.from)}–${clock(s.to)}${native.sheets.length > 1 ? ` (${i + 1}/${native.sheets.length})` : ""}`, s.data));
    S.files.push({ name: `${file.name} · video index`, type: "file", text: native.index });
    renderComposer(); updateSend();
    toast(`Watched ${file.name}: ${native.shots} shots, ${native.frames} frames from ${native.decoded} decoded of ${native.coded}${native.transcript.length ? ", " + native.transcript.length + " transcript lines" : ""}`);
    showViewer(file.name);
    return;
  }
  try {
    const v = await openVideo(url);
    const d = v.duration;
    const sheetsAllowed = Math.min(MAX_SHEETS, room());
    if (!sheetsAllowed) throw new Error(`a message holds at most ${MAX_IMAGES} pictures; remove some first`);
    const want = Math.min(sheetsAllowed * PER_SHEET, Math.max(4, Math.ceil(d)));
    const points = await scan(v, 0, d, Math.min(SCAN_MAX, Math.max(want * 2, 16)), progress);
    const times = pick(points, want, 0, d);
    const made = await sheets(v, times, progress);
    const lines = await transcript(file, progress);
    videos.set(file.name, { url, duration: d, width: v.videoWidth, height: v.videoHeight, file });
    S.files = S.files.filter(f => f !== entry);
    made.forEach((s, i) => addImage(`${file.name} frames ${clock(s.from)}–${clock(s.to)}${made.length > 1 ? ` (${i + 1}/${made.length})` : ""}`, s.data));
    const text = [`Video: ${file.name}, ${clock(d)} long, ${v.videoWidth}×${v.videoHeight}.`, `${times.length} frames at: ${times.map(clock).join(", ")}.`, GUIDE, lines.length ? "Transcript of the sound:\n" + lines.join("\n") : "No speech was transcribed (silent clip, or no transcription model is set up)."].join("\n\n");
    S.files.push({ name: `${file.name} · video index`, type: "file", text });
    renderComposer(); updateSend();
    toast(`Watched ${file.name}: ${times.length} frames${lines.length ? ", " + lines.length + " transcript lines" : ""}`);
    showViewer(file.name);
  } catch (e) {
    S.files = S.files.filter(f => f !== entry); renderComposer();
    URL.revokeObjectURL(url);
    toast(`${file.name}: ${e.message || e}`);
  }
}

// Denser frames of one span of a watched video, attached to the composer.
async function zoom(name, from, to, auto) {
  const info = videos.get(name);
  if (!info) return false;
  from = Math.max(0, from); to = Math.min(info.duration, Math.max(to, from + 1));
  if (!room()) { toast("The message already holds the most pictures"); return false; }
  let closer = null;
  if (info.id) { try { closer = await call("video_zoom", { id: info.id, from, to, count: PER_SHEET }); } catch (_) { closer = null; } }
  if (closer) {
    addImage(`${name} closer ${clock(from)}–${clock(to)}`, closer.data);
    renderComposer(); updateSend();
    if (auto) { input.value = `Closer frames of ${name} from ${clock(from)} to ${clock(to)}, as you asked. Continue.`; window.send(); }
    return true;
  }
  const v = await openVideo(info.url);
  const want = PER_SHEET;
  const points = await scan(v, from, to, Math.min(SCAN_MAX, want * 3));
  const [sheet] = await sheets(v, pick(points, want, from, to));
  addImage(`${name} closer ${clock(from)}–${clock(to)}`, sheet.data);
  renderComposer(); updateSend();
  if (auto) {
    input.value = `Closer frames of ${name} from ${clock(from)} to ${clock(to)}, as you asked. Continue.`;
    window.send();
  }
  return true;
}

function currentVideo() {
  const c = conv();
  if (!c || !videos.size) return null;
  const json = JSON.stringify(c.msgs || []);
  let best = null, at = -1;
  for (const name of videos.keys()) { const i = json.lastIndexOf(name); if (i > at) { at = i; best = name; } }
  return best || (S.files.some(f => videos.has(f.name.replace(/ · video index$/, ""))) ? [...videos.keys()].pop() : null);
}

function showViewer(name, at) {
  const info = videos.get(name);
  if (!info) return;
  if (!viewer) {
    document.body.insertAdjacentHTML("beforeend", `<div id="videoViewer" role="region" aria-label="Video viewer"><div class="vv-head"><b></b><button class="icon-btn" data-vv-close title="Close">${ic("x")}</button></div><video controls playsinline></video><div class="vv-marks" title="Moments named in the answer"></div><div class="vv-row"><button class="btn" data-vv="moment">Ask about this moment</button><button class="btn" data-vv="span">Look closer here</button><button class="btn" data-vv="chapters">Chapters</button><button class="btn" data-vv="find">Find…</button></div><div class="vv-progress"></div></div>`);
    viewer = $("#videoViewer");
    viewer.addEventListener("click", onViewer);
  }
  viewer.hidden = false;
  viewer.dataset.name = name;
  viewer.querySelector("b").textContent = name;
  const v = viewer.querySelector("video");
  if (v.dataset.url !== info.url) { v.src = info.url; v.dataset.url = info.url; }
  if (at != null) { v.currentTime = Math.min(at, info.duration); v.play().catch(() => {}); }
  paintMarks();
}

function paintMarks() {
  if (!viewer || viewer.hidden) return;
  const info = videos.get(viewer.dataset.name);
  const box = viewer.querySelector(".vv-marks");
  const c = conv();
  const last = c && [...(c.msgs || [])].reverse().find(m => m.r === "assistant" && m.t);
  const marks = last ? [...new Set([...last.t.matchAll(STAMP)].map(m => seconds(m[1])).filter(t => t <= info.duration + 1))] : [];
  box.innerHTML = marks.map(t => `<i style="left:${(t / info.duration * 100).toFixed(2)}%" data-vv-at="${t}" title="${clock(t)}"></i>`).join("");
}

async function onViewer(e) {
  const v = viewer.querySelector("video"), name = viewer.dataset.name;
  if (e.target.closest("[data-vv-close]")) { v.pause(); viewer.hidden = true; return; }
  const mark = e.target.closest("[data-vv-at]");
  if (mark) { v.currentTime = +mark.dataset.vvAt; return; }
  const b = e.target.closest("[data-vv]");
  if (!b) return;
  const t = v.currentTime, note = viewer.querySelector(".vv-progress");
  const busy = async (text, work) => { note.textContent = text; try { await work(); } catch (err) { toast(String(err.message || err)); } note.textContent = ""; };
  if (b.dataset.vv === "moment") await busy("Taking frames…", async () => { if (await zoom(name, t - 4, t + 4)) { input.value = `At [${clock(t)}] in ${name}: `; input.focus(); } });
  else if (b.dataset.vv === "span") await busy("Taking frames…", async () => { if (await zoom(name, t - 15, t + 15)) { input.value = `Look closely at ${name} from [${clock(t - 15)}] to [${clock(t + 15)}]. `; input.focus(); } });
  else if (b.dataset.vv === "chapters") { input.value = `Split ${name} into chapters: one line each with the start time in [mm:ss] and a short title, then a two-sentence summary.`; input.focus(); }
  else if (b.dataset.vv === "find") { input.value = `Find the moments in ${name} where `; input.focus(); }
}

// Times in answers become buttons that jump the viewer.
const STAMP = /\[?\b((?:\d{1,2}:)?\d{1,2}:\d{2})\b\]?/g, HAS_STAMP = new RegExp(STAMP.source);
function linkStamps() {
  const name = currentVideo();
  if (!name) return;
  const info = videos.get(name);
  for (const bubble of document.querySelectorAll("#messages .message.assistant .bubble")) {
    if (bubble.dataset.vts === bubble.innerHTML.length + ":" + name) continue;
    const walker = document.createTreeWalker(bubble, NodeFilter.SHOW_TEXT, { acceptNode: n => (n.parentElement.closest("code,pre,.vts,a") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT) });
    const nodes = [];
    while (walker.nextNode()) if (HAS_STAMP.test(walker.currentNode.nodeValue)) nodes.push(walker.currentNode);
    for (const node of nodes) {
      const text = node.nodeValue, frag = document.createDocumentFragment();
      let last = 0;
      for (const m of text.matchAll(STAMP)) {
        const t = seconds(m[1]);
        if (!(t <= info.duration + 1)) continue;
        frag.append(text.slice(last, m.index));
        const btn = document.createElement("button");
        btn.className = "vts"; btn.dataset.vtsAt = t; btn.dataset.vtsName = name; btn.textContent = "▶ " + m[1];
        frag.append(btn);
        last = m.index + m[0].length;
      }
      frag.append(text.slice(last));
      node.replaceWith(frag);
    }
    bubble.dataset.vts = bubble.innerHTML.length + ":" + name;
  }
  paintMarks();
}

// A finished answer that asks for a closer look gets it, a few times per chat.
function autoZoom() {
  if (S.typing) return;
  const c = conv(), name = currentVideo();
  if (!c || !name) return;
  const idx = (c.msgs || []).length - 1, last = c.msgs[idx];
  if (!last || last.r !== "assistant" || !last.t || last.streaming) return;
  const key = c.id + ":" + idx;
  if (handled.has(key)) return;
  handled.add(key);
  const m = /^\s*ZOOM\s+((?:\d{1,2}:)?\d{1,2}:\d{2})\s*[-–]\s*((?:\d{1,2}:)?\d{1,2}:\d{2})\s*$/m.exec(last.t);
  if (!m) return;
  const done = zooms.get(c.id) || 0;
  if (done >= AUTO_ZOOMS) return;
  zooms.set(c.id, done + 1);
  zoom(name, seconds(m[1]), seconds(m[2]), true).catch(e => toast(String(e.message || e)));
}

let queued = false;
new MutationObserver(() => {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => { queued = false; linkStamps(); autoZoom(); });
}).observe($("#messages"), { childList: true, subtree: true, characterData: true });

$("#messages").addEventListener("click", e => {
  const b = e.target.closest(".vts");
  if (!b) return;
  e.stopPropagation();
  showViewer(b.dataset.vtsName, +b.dataset.vtsAt);
});

// Videos picked or dropped into the composer are watched here; other files go on as before.
function take(list, event) {
  const files = [...(list || [])];
  const vids = files.filter(isVideo);
  if (!vids.length) return false;
  event.preventDefault();
  event.stopImmediatePropagation();
  const rest = files.filter(f => !isVideo(f));
  if (rest.length && B.readPicked) B.readPicked(rest);
  (async () => { for (const f of vids) await watch(f); })();
  return true;
}
document.addEventListener("change", e => {
  if (e.target && e.target.id === "fileInput" && take(e.target.files, e)) e.target.value = "";
}, true);
document.addEventListener("drop", e => {
  if (e.target && e.target.closest && e.target.closest("#composer") && e.dataTransfer && take(e.dataTransfer.files, e)) $("#composer").classList.remove("drag");
}, true);

B.video = { watch, zoom, show: showViewer, list: () => [...videos.keys()] };
})();
