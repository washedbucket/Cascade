(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const T = window.__TAURI__;

Object.assign(P, {
  archive: '<rect x="3" y="4" width="18" height="4" rx="1"/><path d="M5 8v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>',
  volume: '<path d="M11 5 6 9H3v6h3l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M18.5 5.5a9 9 0 0 1 0 13"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0"/><path d="M12 18v3"/>'
});

async function reloadConv(id) {
  const c = S.convs.find(x => x.id === id);
  if (!c) return;
  try { B.adoptSession(await call("load_session", { id })); renderAll(); } catch (e) { fail(e); }
}

B.archiveConv = async function (c) {
  try {
    await call("archive_session", { id: c.id, archived: true });
    S.convs = S.convs.filter(x => x.id !== c.id);
    if (S.active === c.id) S.active = null;
    renderAll();
    toast("Conversation archived");
  } catch (e) { fail(e); }
};

function listModal(title, rows, empty) {
  openModal(`<section class="settings" role="dialog" aria-label="${esc(title)}" style="width:720px"><div class="settings-main"><div class="settings-head"><h2>${esc(title)}</h2><div class="flex"><button class="icon-btn" data-close title="Close">${ic("x")}</button></div></div><div class="settings-body" id="extrasList">${rows || `<div class="empty-list">${esc(empty)}</div>`}</div></div></section>`);
  return $("#extrasList");
}

B.showArchive = async function () {
  let list;
  try { list = await call("list_archived_sessions"); } catch (e) { fail(e); return; }
  const rows = list.map(s => `<div class="row" style="text-align:left"><span class="grow" style="min-width:0"><b>${esc(s.title)}</b><span style="display:block;font-size:10.5px;color:var(--text-3);margin-top:2px">${esc(s.mode)} · ${esc(String(s.updated_at).slice(0, 10))}</span></span><button class="btn sm" data-restore="${esc(s.id)}">${ic("undo")}Restore</button><button class="btn sm danger" data-remove="${esc(s.id)}">${ic("trash")}Delete</button></div>`).join("");
  const root = listModal("Archived conversations", rows, "Nothing is archived");
  root.onclick = async e => {
    const restore = e.target.closest("[data-restore]"), remove = e.target.closest("[data-remove]");
    try {
      if (restore) {
        const summary = await call("archive_session", { id: restore.dataset.restore, archived: false });
        S.convs.unshift(B.fromSummary(summary));
        restore.closest(".row").remove();
        renderAll();
        toast("Conversation restored");
      } else if (remove) {
        await call("delete_session", { id: remove.dataset.remove });
        remove.closest(".row").remove();
        toast("Conversation deleted");
      }
    } catch (err) { fail(err); }
  };
};

B.showScrapbox = async function () {
  let pages;
  try { pages = await call("scrapbox_list"); } catch (e) { fail(e); return; }
  const rows = pages.map(p => `<div class="row" style="text-align:left;cursor:pointer" data-page="${esc(p.title)}"><span class="grow" style="min-width:0"><b>${esc(p.title)}</b><span style="display:block;font-size:10.5px;color:var(--text-3);margin-top:2px">${esc(String(p.updated || "").slice(0, 10))}</span></span></div>`).join("");
  const root = listModal("Scrapbox", rows, "The scrapbox is empty");
  root.onclick = async e => {
    const row = e.target.closest("[data-page]");
    if (!row) return;
    try {
      const view = await call("scrapbox_page", { title: row.dataset.page });
      const page = view.page || view;
      root.innerHTML = `<div class="flex" style="margin-bottom:10px"><b class="grow">${esc(page.title)}</b><button class="btn sm" id="scrapCopy">${ic("copy")}Copy</button></div><div style="font:12px/1.6 var(--mono);white-space:pre-wrap;word-break:break-word">${esc(page.text)}</div>`;
      $("#scrapCopy").onclick = () => copyText(page.text);
    } catch (err) { fail(err); }
  };
};

B.forkFrom = async function (c, index) {
  try {
    const copy = await call("fork_session_from", { id: c.id, shown: index });
    const n = B.adoptSession(copy);
    S.convs.splice(S.convs.indexOf(n), 1);
    S.convs.splice(Math.max(0, S.convs.indexOf(c) + 1), 0, n);
    S.active = n.id;
    renderAll();
    toast("Forked from this message");
  } catch (e) { fail(e); }
};

const V = B.voice = { streams: {}, current: null, conversing: false, autoRead: false, mic: null };
V.wants = () => V.conversing || V.autoRead;

function clipUrl(data, type) {
  const bin = atob(data), bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type }));
}
function streamOf(id) {
  return V.streams[id] || (V.streams[id] = { id, clips: [], playing: null, heard: null, ended: false, born: Date.now() });
}
function release(s) {
  s.clips.forEach(c => URL.revokeObjectURL(c.url));
  s.clips = [];
  if (s.playing) { s.playing.audio.pause(); URL.revokeObjectURL(s.playing.url); s.playing = null; }
  delete V.streams[s.id];
}
function pump(s) {
  if (V.current !== s) return;
  if (s.playing) return;
  if (!s.clips.length) {
    if (s.ended) { release(s); V.current = null; paintVoice(); }
    return;
  }
  const clip = s.clips.shift();
  const audio = new Audio(clip.url);
  s.playing = { seq: clip.seq, audio, url: clip.url };
  const next = () => {
    if (!s.playing || s.playing.audio !== audio) return;
    URL.revokeObjectURL(clip.url);
    s.heard = clip.seq;
    s.playing = null;
    call("voice_played", { stream: s.id, seq: clip.seq }).catch(() => {});
    pump(s);
  };
  audio.onended = next;
  audio.onerror = next;
  audio.play().catch(next);
}
T.event.listen("cascade://voice", ev => {
  const p = ev.payload;
  const s = streamOf(p.stream);
  if (p.kind === "audio") s.clips.push({ seq: p.seq, url: clipUrl(p.data, p.media_type) });
  else {
    s.ended = true;
    if (p.kind === "error") fail(p.error);
  }
  if (V.current === s) pump(s);
  else if (s.ended && Date.now() - s.born > 60000) release(s);
}).then(u => B.listeners.push(u));

V.follow = function (id) {
  if (V.current && V.current.id !== id) V.stop();
  const s = streamOf(id);
  V.current = s;
  paintVoice();
  pump(s);
};
V.stop = function () {
  const s = V.current;
  if (!s) return;
  V.current = null;
  release(s);
  call("voice_stop", { stream: s.id }).catch(() => {});
  paintVoice();
};
V.interrupt = function () {
  const s = V.current;
  if (!s) return;
  const heard = s.playing ? s.playing.seq : s.heard;
  V.current = null;
  release(s);
  paintVoice();
  call("voice_interrupt", { stream: s.id, heard: heard == null ? null : heard })
    .then(() => { if (!S.typing) { const c = conv(); if (c) reloadConv(c.id); } })
    .catch(() => {});
};
V.read = async function (c, index) {
  try { V.follow(await call("voice_read", { session_id: c.id, shown: index })); }
  catch (e) { fail(e); }
};

const TARGET_RATE = 16000;
function wav(frames, rate) {
  const total = frames.reduce((n, f) => n + f.length, 0);
  const ratio = rate / TARGET_RATE, count = Math.floor(total / ratio);
  const joined = new Float32Array(total);
  let at = 0;
  for (const f of frames) { joined.set(f, at); at += f.length; }
  const out = new DataView(new ArrayBuffer(44 + count * 2));
  const text = (o, s) => { for (let i = 0; i < s.length; i++) out.setUint8(o + i, s.charCodeAt(i)); };
  text(0, "RIFF"); out.setUint32(4, 36 + count * 2, true); text(8, "WAVEfmt "); out.setUint32(16, 16, true);
  out.setUint16(20, 1, true); out.setUint16(22, 1, true); out.setUint32(24, TARGET_RATE, true); out.setUint32(28, TARGET_RATE * 2, true);
  out.setUint16(32, 2, true); out.setUint16(34, 16, true); text(36, "data"); out.setUint32(40, count * 2, true);
  for (let i = 0; i < count; i++) {
    const v = Math.max(-1, Math.min(1, joined[Math.floor(i * ratio)]));
    out.setInt16(44 + i * 2, v < 0 ? v * 0x8000 : v * 0x7fff, true);
  }
  const bytes = new Uint8Array(out.buffer);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

const BARGE_MS = 280, SILENCE_MS = 900, PREROLL = 8, MAX_UTTERANCE_MS = 60000;
async function openMic() {
  if (V.mic) return V.mic;
  const media = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
  const ctx = new AudioContext();
  const source = ctx.createMediaStreamSource(media);
  const node = ctx.createScriptProcessor(2048, 1, 1);
  const mic = V.mic = { media, ctx, node, rate: ctx.sampleRate, floor: 0.008, voiced: 0, quiet: 0, capturing: false, frames: [], ring: [], busy: false };
  const frameMs = 2048 / mic.rate * 1000;
  node.onaudioprocess = e => {
    const x = new Float32Array(e.inputBuffer.getChannelData(0));
    let sum = 0;
    for (let i = 0; i < x.length; i++) sum += x[i] * x[i];
    hear(mic, x, Math.sqrt(sum / x.length), frameMs);
  };
  source.connect(node);
  node.connect(ctx.destination);
  return mic;
}
function hear(mic, x, rms, frameMs) {
  if (!V.conversing || mic.busy) return;
  const loud = rms > Math.max(0.018, mic.floor * 3.5);
  if (!loud && !mic.capturing) mic.floor = mic.floor * 0.97 + rms * 0.03;
  if (!mic.capturing) {
    mic.ring.push(x);
    if (mic.ring.length > PREROLL) mic.ring.shift();
    mic.voiced = loud ? mic.voiced + frameMs : 0;
    if (mic.voiced < BARGE_MS) return;
    if (V.current) V.interrupt();
    if (V.native) { V.native.pause(); V.native = null; }
    if (S.typing) cancelTyping(true);
    mic.capturing = true;
    mic.frames = mic.ring.slice();
    mic.ring = [];
    mic.quiet = 0;
    paintVoice();
    return;
  }
  mic.frames.push(x);
  mic.quiet = loud ? 0 : mic.quiet + frameMs;
  const length = mic.frames.length * frameMs;
  if (mic.quiet >= SILENCE_MS || length >= MAX_UTTERANCE_MS) finishUtterance(mic);
}
async function finishUtterance(mic) {
  const frames = mic.frames;
  mic.capturing = false;
  mic.frames = [];
  mic.voiced = 0;
  mic.busy = true;
  paintVoice();
  try {
    // Models that hear and speak themselves get the recording itself, not a transcript.
    const native = /^provider:[^:]+:(.+)$/.exec(S.model || "");
    if (native && speaksNatively(native[1])) {
      await waitIdle();
      const c = conv();
      const got = await call("voice_native", { session_id: c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null, model: S.model, mode: S.mode === "code" ? "code" : S.sub === "Cowork" ? "cowork" : "chat", audio: wav(frames, mic.rate), voice: null });
      const target = B.adoptSession(got.session);
      S.active = target.id;
      renderAll();
      if (V.conversing) {
        const audio = V.native = new Audio(clipUrl(got.audio, got.media_type));
        audio.onended = () => { URL.revokeObjectURL(audio.src); if (V.native === audio) V.native = null; paintVoice(); };
        audio.play().catch(() => {});
      }
      return;
    }
    const text = await call("voice_transcribe", { data: wav(frames, mic.rate), media_type: "audio/wav" });
    if (text && text.trim() && V.conversing) {
      await waitIdle();
      input.value = text.trim();
      window.send();
    }
  } catch (e) { fail(e); }
  finally { mic.busy = false; paintVoice(); }
}
// Mirrors cascade_cli::model::capability::speaks_natively.
function speaksNatively(name) {
  const model = String(name).toLowerCase().split(/[/:]/).pop();
  return model.includes("gpt-4o-audio") || model.includes("gpt-4o-mini-audio") || model.startsWith("gpt-audio") || model.includes("-omni") || model.startsWith("omni-");
}
V.speaksNatively = speaksNatively;
function waitIdle() {
  return new Promise(resolve => {
    const tick = () => (S.typing ? setTimeout(tick, 80) : resolve());
    tick();
  });
}
function closeMic() {
  const mic = V.mic;
  if (!mic) return;
  V.mic = null;
  mic.node.disconnect();
  mic.media.getTracks().forEach(t => t.stop());
  mic.ctx.close().catch(() => {});
}
V.converse = async function (on) {
  V.conversing = on;
  if (on) {
    try { await openMic(); toast("Voice conversation on. Speak any time, even while Cascade is talking."); }
    catch (e) { V.conversing = false; fail(e); }
  } else {
    closeMic();
    V.stop();
    if (V.native) { V.native.pause(); V.native = null; }
    toast("Voice conversation off");
  }
  paintVoice();
};

function paintVoice() {
  document.body.dataset.voice = V.mic && V.mic.capturing ? "listening" : V.mic && V.mic.busy ? "thinking" : V.current || V.native ? "speaking" : V.conversing ? "ready" : "";
}

const baseRenderMessages = window.renderMessages;
window.renderMessages = function () {
  baseRenderMessages();
  $$("#messages .msg-actions").forEach(bar => {
    const regen = bar.querySelector("[data-regen]");
    if (!regen || bar.querySelector("[data-readmsg]")) return;
    const i = regen.dataset.regen;
    regen.insertAdjacentHTML("afterend", `<button class="icon-btn" data-readmsg="${i}" title="Read aloud">${ic("volume")}</button><button class="icon-btn" data-forkmsg="${i}" title="Fork from here">${ic("split")}</button>`);
  });
};
$("#messages").addEventListener("click", e => {
  const read = e.target.closest("[data-readmsg]"), fork = e.target.closest("[data-forkmsg]");
  const c = conv();
  if (!c || (!read && !fork)) return;
  e.stopPropagation();
  if (read) {
    const index = +read.dataset.readmsg;
    if (V.current && V.current.readIndex === index) { V.stop(); return; }
    V.read(c, index).then(() => { if (V.current) V.current.readIndex = index; });
  } else B.forkFrom(c, +fork.dataset.forkmsg);
}, true);

const EXTRA_COMMANDS = {
  "/archive": () => B.showArchive(),
  "/scrapbox": () => B.showScrapbox(),
  "/voice": () => V.converse(!V.conversing),
  "/updates": () => showUpdates()
};
COMMANDS.splice(COMMANDS.length - 1, 0, ["/archive", "Show archived conversations"], ["/scrapbox", "Open the scrapbox"], ["/voice", "Talk with Cascade by voice"], ["/updates", "Updates and earlier versions"]);
const baseRunCommand = window.runCommand;
window.runCommand = function (c) {
  const extra = EXTRA_COMMANDS[c];
  if (!extra) { baseRunCommand(c); return; }
  input.value = "";
  $("#commandMenu").hidden = true;
  autoGrow();
  extra();
};

B.pendingUpdate = null;
T.event.listen("cascade://update", ev => {
  B.pendingUpdate = ev.payload;
  toast(`Cascade ${ev.payload.version} is available. Type /updates to install it.`);
}).then(u => B.listeners.push(u));

async function showUpdates() {
  let versions = [];
  try { versions = await call("update_versions", { include_online: true }); } catch (e) { fail(e); }
  const next = B.pendingUpdate;
  const head = next ? `<div class="row" style="text-align:left"><span class="grow"><b>Cascade ${esc(next.version)} is available</b><span style="display:block;font-size:10.5px;color:var(--text-3);margin-top:2px">${esc(next.notes || "")}</span></span><button class="btn sm primary" data-install="${esc(next.version)}">${ic("download")}Install</button></div>` : "";
  const rows = versions.map(v => `<div class="row" style="text-align:left"><span class="grow"><b>${esc(v.version)}</b>${v.current ? " · this version" : ""}<span style="display:block;font-size:10.5px;color:var(--text-3);margin-top:2px">${v.kept ? "Kept on this computer" : "Downloaded when chosen"}${v.date ? " · " + esc(String(v.date).slice(0, 10)) : ""}</span></span>${v.current ? "" : `<button class="btn sm" data-rollback="${esc(v.version)}">${ic("refresh")}Reinstall</button>`}</div>`).join("");
  const root = listModal("Updates", head + rows, "No earlier versions are kept yet");
  root.onclick = async e => {
    const install = e.target.closest("[data-install]"), back = e.target.closest("[data-rollback]");
    try {
      if (install) { toast("Installing the update"); await call("update_install", { version: install.dataset.install }); }
      else if (back) { toast("Reinstalling " + back.dataset.rollback); await call("update_rollback", { version: back.dataset.rollback }); }
    } catch (err) { fail(err); }
  };
}
B.showUpdates = showUpdates;

B.ready && B.ready.then(async () => {
  try { V.autoRead = !!(await call("voice_settings")).read_answers; } catch (e) {}
});
})();
