(() => {
const T = window.__TAURI__;
if (!T || !T.core) {
  window.CascadeBridge = { call: () => Promise.reject(new Error("Cascade runtime is not available")), fail: e => console.warn(String(e && e.message || e)), boot: null, turns: {}, listeners: [] };
  return;
}
const call = (command, args) => T.core.invoke(command, args);
const fail = e => { const m = String(e && e.message || e); toast(m.length > 140 ? m.slice(0, 137) + "…" : m); console.error(e); };
const B = window.CascadeBridge = { call, fail, boot: null, turns: {}, listeners: [] };
const NO_MODEL = { id: "", label: "No model", size: "" };
S.convs = [];
MODELS.splice(0, MODELS.length, NO_MODEL);
renderAll();

const DAY = 86400000;
function groupOf(date) {
  const now = new Date(), d = new Date(date);
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const t = d.getTime();
  if (t >= start) return "Today";
  if (t >= start - DAY) return "Yesterday";
  if (t >= start - 6 * DAY) return "This week";
  return "Older";
}
function ago(date) {
  const s = Math.max(0, (Date.now() - new Date(date).getTime()) / 1000);
  if (s < 60) return "now";
  if (s < 3600) return Math.floor(s / 60) + "m";
  if (s < DAY / 1000) return Math.floor(s / 3600) + "h";
  if (s < 7 * DAY / 1000) return Math.floor(s / 86400) + "d";
  return Math.floor(s / 604800) + "w";
}
const uiMode = m => m === "code" ? "code" : "chat";
const backendMode = () => S.mode === "code" ? "code" : S.sub === "Cowork" ? "cowork" : "chat";

function fromSummary(s, existing) {
  const c = existing || { msgs: [], loaded: false };
  Object.assign(c, { id: s.id, mode: uiMode(s.mode), backendMode: s.mode, title: s.title, group: s.pinned ? "Today" : groupOf(s.updated_at), time: ago(s.updated_at), pinned: !!s.pinned, updated: s.updated_at, model: s.model, project: s.project || null, temporary: !!s.temporary });
  return c;
}
function fromMessage(m) {
  if (m.role === "user" || m.role === "you") return { r: "user", t: m.content, files: (m.files || []).map(f => ({ name: f.name, type: f.kind })) };
  const out = { r: "assistant", t: m.content, model: m.model || S.model };
  if (m.thought_seconds) out.thought = Math.max(1, Math.round(m.thought_seconds));
  if (m.thinking) out.thinking = m.thinking;
  return out;
}
const SHOWN_ROLES = ["user", "you", "assistant", "cascade"];
function adoptSession(session) {
  let c = S.convs.find(x => x.id === session.id);
  c = fromSummary(session, c);
  // `at` is the message's place in the saved chat, which also holds messages the chat does not show.
  c.msgs = session.messages.map((m, at) => [m, at]).filter(([m]) => SHOWN_ROLES.includes(m.role)).map(([m, at]) => Object.assign(fromMessage(m), { at, pin: m.pin || null }));
  c.loaded = true;
  if (!S.convs.includes(c)) S.convs.unshift(c);
  return c;
}
B.adoptSession = adoptSession;
B.fromSummary = fromSummary;

async function refreshSessions() {
  const list = await call("list_sessions");
  const old = new Map(S.convs.map(c => [c.id, c]));
  S.convs = list.map(s => fromSummary(s, old.get(s.id)));
}
B.refreshSessions = refreshSessions;

async function ensureLoaded(c) {
  if (!c || c.loaded || c.loading) return;
  c.loading = true;
  try { adoptSession(await call("load_session", { id: c.id })); }
  catch (e) { fail(e); }
  finally { c.loading = false; }
  if (S.active === c.id) baseRenderAll();
}

// Parallel conversations: each conversation answers on its own, so a long answer in one never holds up another.
// S.typing reads and writes the open conversation's entry; turns record theirs by session id.
S.typingBy = {};
const typingKey = () => { const c = conv(); return c ? c.id : "__new"; };
Object.defineProperty(S, "typing", { configurable: true, get() { return S.typingBy[typingKey()] || null; }, set(v) { const k = typingKey(); if (v) S.typingBy[k] = v; else delete S.typingBy[k]; } });
document.head.insertAdjacentHTML("beforeend", `<style>.run-dot{width:7px;height:7px;border-radius:50%;background:var(--accent);flex:none;margin-right:6px;animation:runDot 1.2s ease-in-out infinite}@keyframes runDot{50%{opacity:.35}}@media (prefers-reduced-motion:reduce){.run-dot{animation:none}}</style>`);
const baseChatItem = window.chatItem;
window.chatItem = c => { const html = baseChatItem(c); return S.typingBy[c.id] ? html.replace('<span class="t">', '<span class="run-dot" title="Answering…"></span><span class="t">') : html; };

const baseRenderAll = renderAll;
window.renderAll = function () {
  const c = conv();
  if (c && c.id === S.active && c.sub && S.mode === "chat" && S.sub !== c.sub) S.sub = c.sub;
  baseRenderAll();
  try { paintWorkDock(); } catch (_) {}
  try { if (B.paintProjectChip) B.paintProjectChip(); } catch (_) {}
  if (c && !c.loaded) ensureLoaded(c);
};

const baseRenderMessages = renderMessages;
window.renderMessages = function () {
  const c = conv();
  const live = c && c.msgs.find(m => m.streaming);
  let raw = null;
  if (live) {
    raw = live.t;
    const parsed = thinkingText(raw);
    live.t = parsed.body;
    if (!parsed.body) {
      const index = c.msgs.indexOf(live);
      c.msgs.splice(index, 1);
      baseRenderMessages();
      c.msgs.splice(index, 0, live);
      live.t = raw;
      decorateThoughts(c);
      liveThought(parsed.thinking);
      return;
    }
  }
  baseRenderMessages();
  if (live) live.t = raw;
  decorateThoughts(c);
  if (S.typing && S.typing.streaming && live) {
    const rows = $$("#messages .message.assistant");
    const last = rows[rows.length - 1];
    if (last && last.querySelector(".dots")) last.remove();
    const kept = $$("#messages .message.assistant");
    const row = kept[kept.length - 1];
    if (row && row.querySelector(".bubble")) row.dataset.live = "1";
  }
};

const THOUGHT_STYLE = "white-space:pre-wrap;word-break:break-word;font-size:12px;line-height:1.55;color:var(--text-3);border-left:2px solid var(--line);padding:2px 0 2px 10px;margin:2px 0 8px;max-height:320px;overflow:auto";
function decorateThoughts(c) {
  if (!c || B.showThinking === false) return;
  const rows = $$("#messages .message.assistant");
  const shown = c.msgs.filter(m => m.r === "assistant" && !(m.streaming && !thinkingText(m.t).body));
  shown.forEach((m, i) => {
    const row = rows[i];
    if (!row) return;
    const text = m.streaming ? thinkingText(m.t).thinking : m.thinking;
    if (!text || !text.trim()) return;
    let head = row.querySelector(".thinking");
    const bubble = row.querySelector(".bubble");
    if (!head && bubble) { bubble.insertAdjacentHTML("beforebegin", `<div class="thinking">${ic("brain")}Thoughts</div>`); head = row.querySelector(".thinking"); }
    if (!head) return;
    head.style.cursor = "pointer";
    head.tabIndex = 0;
    head.setAttribute("role", "button");
    head.setAttribute("aria-expanded", m.thoughtOpen ? "true" : "false");
    head.title = m.thoughtOpen ? "Hide the model's thinking" : "Show the model's thinking";
    const flip = () => { m.thoughtOpen = !m.thoughtOpen; renderMessages(); };
    head.onclick = flip;
    head.onkeydown = e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); flip(); } };
    if (m.thoughtOpen) head.insertAdjacentHTML("afterend", `<div class="thought-text" style="${THOUGHT_STYLE}">${esc(text.trim())}</div>`);
  });
}
function liveThought(text) {
  if (!text || !text.trim() || B.showThinking === false) return;
  const rows = $$("#messages .message.assistant");
  const row = rows[rows.length - 1];
  if (!row || !row.querySelector(".dots")) return;
  let box = row.querySelector(".thought-live");
  if (!box) {
    const host = row.querySelector(".msg-body") || row;
    host.insertAdjacentHTML("beforeend", `<div class="thought-text thought-live" style="${THOUGHT_STYLE};max-height:140px" aria-live="off"></div>`);
    box = row.querySelector(".thought-live");
  }
  const tail = text.trim().slice(-1600);
  if (box.textContent !== tail) { box.textContent = tail; box.scrollTop = box.scrollHeight; }
}

const STREAM_MS = 60;
function paintStream(c) {
  const live = c.msgs.find(m => m.streaming);
  const row = $("#messages .message.assistant[data-live]");
  const bubble = row && row.querySelector(".bubble");
  const parsed = live ? thinkingText(live.t) : null;
  const body = parsed ? parsed.body : "";
  // While the model only thinks, update the thinking box in place instead of repainting the whole chat every tick.
  if (live && !body && $("#messages .message.assistant .dots") && (!parsed.thinking || B.showThinking === false || $("#messages .thought-live"))) { liveThought(parsed.thinking); return; }
  if (!live || !bubble || !body) { renderMessages(); return; }
  const html = fmt(body);
  if (bubble.innerHTML !== html) bubble.innerHTML = html;
  const el = $("#messages");
  if ((!B.autoScroll || B.autoScroll()) && el.scrollHeight - el.scrollTop - el.clientHeight < 140) el.scrollTop = el.scrollHeight;
}
B.paintStream = paintStream;
function scheduleStream(turn, c) {
  if (turn.frame) return;
  const wait = Math.max(0, STREAM_MS - (Date.now() - (turn.painted || 0)));
  turn.frame = setTimeout(() => { turn.frame = 0; turn.painted = Date.now(); paintStream(c); }, wait);
}

window.delConv = async function (id) {
  try {
    await call("delete_session", { id });
    S.convs = S.convs.filter(c => c.id !== id);
    if (S.active === id) S.active = null;
    renderAll();
    toast("Conversation deleted");
  } catch (e) { fail(e); }
};

window.forkConv = async function (c) {
  try {
    const copy = await call("fork_session", { id: c.id, mode: null });
    const n = adoptSession(copy);
    S.convs.splice(S.convs.indexOf(n), 1);
    S.convs.splice(Math.max(0, S.convs.indexOf(c) + 1), 0, n);
    S.active = n.id;
    renderAll();
    toast("Conversation forked");
  } catch (e) { fail(e); }
};

window.openIn = function (c, target) {
  const move = async (mode) => {
    try {
      const copy = mode === c.backendMode ? null : await call("fork_session", { id: c.id, mode });
      const n = copy ? adoptSession(copy) : c;
      S.active = n.id;
      if (mode === "cowork") n.sub = "Cowork";
      renderAll();
    } catch (e) { fail(e); }
  };
  if (target === "code") setMode("code", () => move("code"));
  else setMode("chat", () => { S.sub = "Cowork"; move("cowork"); });
};

const EVENT_ICONS = { user_message: "message", system_prompt: "book", memory_recalled: "database", compacted: "merge", model_reply: "sparkles", tool_request: "globe", tool_result: "globe", approval: "shield", error: "x" };
async function showTrajectory(c) {
  let events;
  try { events = await call("session_events", { session_id: c.id, from: 0 }); }
  catch (e) { fail(e); return; }
  const rows = events.length ? events.map(e => `<div class="row" style="text-align:left;align-items:flex-start">
    <span class="fn-ico" style="width:28px;height:28px;flex-basis:28px">${ic(EVENT_ICONS[e.kind] || "file")}</span>
    <span class="grow" style="min-width:0"><b>${esc(e.kind.replace(/_/g, " "))}</b>
      <span style="display:block;font-size:10.5px;color:var(--text-3);margin-top:2px">${esc(e.source)}${e.model ? " · " + esc(e.model) : ""} · ${esc(String(e.at).slice(11, 19))}${e.bytes ? " · " + e.bytes + " bytes" : ""}</span>
      <span style="display:block;font:11px/1.6 var(--mono);color:var(--code-text);margin-top:6px;white-space:pre-wrap;word-break:break-word;max-height:150px;overflow:auto">${esc(e.text)}</span></span></div>`).join("") : `<div class="empty-list">This conversation has no log records yet</div>`;
  openModal(`<section class="settings" role="dialog" aria-label="Session log" style="width:820px"><div class="settings-main"><div class="settings-head"><h2>Session log</h2><div class="flex"><button class="btn sm" id="trajectoryCopy">${ic("copy")}Copy JSON</button><button class="icon-btn" data-close title="Close">${ic("x")}</button></div></div><div class="settings-body">${rows}</div></div></section>`);
  $("#trajectoryCopy").onclick = () => copyText(JSON.stringify(events, null, 2));
}
B.showTrajectory = showTrajectory;

window.convMenu = function (btn, c) {
  const item = btn.closest(".chat-item"); item.classList.add("menu-open");
  const openItems = [{ label: "New window", icon: "external", onClick: () => call("open_window").catch(fail) }];
  if (c.mode !== "code") openItems.push({ label: "Code", icon: "code", onClick: () => openIn(c, "code") });
  openItems.push({ label: "Cowork", icon: "users", onClick: () => openIn(c, "cowork") });
  popMenu(btn, [
    { label: c.pinned ? "Unpin" : "Pin on top", icon: "pin", onClick: async () => { try { fromSummary(await call("pin_session", { id: c.id, pinned: !c.pinned }), c); renderList(); } catch (e) { fail(e); } } },
    { label: "Rename", icon: "pencil", onClick: () => { S.renaming = c.id; renderList(); } },
    { label: "Open in", icon: "external", sub: openItems },
    { label: "Fork", icon: "split", onClick: () => forkConv(c) },
    { label: "Archive", icon: "archive", onClick: () => B.archiveConv && B.archiveConv(c) },
    { label: "Copy as Markdown", icon: "copy", onClick: async () => { try { copyText(await call("session_markdown", { id: c.id })); } catch (e) { fail(e); } } },
    { label: "Session log", icon: "terminal", onClick: () => showTrajectory(c) },
    { label: "Copy as JSON", icon: "copy", onClick: async () => { try { await ensureLoaded(c); copyText(JSON.stringify({ id: c.id, title: c.title, mode: c.backendMode, messages: c.msgs }, null, 2)); } catch (e) { fail(e); } } },
    { sep: 1 },
    { label: "Delete", icon: "trash", danger: true, onClick: () => delConv(c.id) }
  ], { onClose: () => item.classList.remove("menu-open") });
};

window.commitRename = async function (input, save) {
  const c = S.convs.find(x => x.id === input.dataset.rename);
  if (!c || S.renaming !== c.id) return;
  S.renaming = null;
  const title = input.value.trim();
  if (save && title && title !== c.title) {
    try { fromSummary(await call("rename_session", { id: c.id, title }), c); }
    catch (e) { fail(e); }
  }
  renderAll();
};

function escapeHtml(s) { return esc(s); }
function inline(text) {
  return escapeHtml(text).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>").replace(/`([^`]+)`/g, "<code>$1</code>");
}
window.fmt = function (t) {
  const out = [];
  const parts = String(t || "").split(/```/);
  parts.forEach((part, i) => {
    if (i % 2 === 1) {
      const nl = part.indexOf("\n");
      const lang = nl > 0 ? part.slice(0, nl).trim() : "";
      const src = nl >= 0 ? part.slice(nl + 1).replace(/\n$/, "") : part;
      out.push(codeCard({ lang: lang || "text", src }));
    } else {
      part.split(/\n{2,}/).forEach(p => { if (p.trim()) out.push("<p>" + inline(p).replace(/\n/g, "<br>") + "</p>"); });
    }
  });
  return out.join("");
};

function thinkingText(text) {
  const value = String(text);
  const close = value.indexOf("</think>");
  if (close >= 0) return { body: value.slice(close + 8).trimStart(), thinking: value.slice(0, close).replace(/^\s*<think>/, ""), open: false };
  if (/^\s*<think>/.test(value)) return { body: "", thinking: value.replace(/^\s*<think>/, ""), open: true };
  return { body: value, thinking: null, open: false };
}
B.thinkingText = thinkingText;

function approvalModal(turn, approval) {
  const rows = approval.requests.map(r => `<div class="row" style="text-align:left"><span class="grow"><b>${esc(r.tool)}</b><span style="display:block;font-size:11px;color:var(--text-3);margin-top:3px;word-break:break-all">${esc(r.outgoing.join(" · "))}</span><span style="display:block;font-size:11px;color:var(--text-3);margin-top:3px">${esc(r.reason)} · ${esc(r.data_scope)}</span></span></div>`).join("");
  openModal(`<div class="dialog" style="width:520px"><div class="big">${ic("globe")}</div>${approval.requests.some(r => String(r.tool).startsWith("computer_")) ? "<h3>Allow computer use?</h3><p>The assistant wants to look at or use your computer. Nothing happens until you allow it; move the mouse to the top-left corner to stop it at any time.</p>" : "<h3>Allow network request?</h3><p>The model wants to reach the web. Nothing is sent until you allow it.</p>"}${rows}<div class="flex mt" style="justify-content:center"><button class="btn" id="approvalDeny">Decline</button><button class="btn primary" id="approvalAllow">${ic("check")}Allow</button></div></div>`);
  const answer = allow => {
    closeModal();
    turn.approvalOpen = false;
    call("answer_tool", { turn_id: turn.id, session_id: turn.session, approval_id: approval.id, allow }).catch(e => { fail(e); finishTurn(turn); });
  };
  $("#approvalAllow").onclick = () => answer(true);
  $("#approvalDeny").onclick = () => answer(false);
  $("#overlay").onmousedown = null;
  turn.approvalOpen = true;
}

// The assistant's to-do list and its background commands, docked above the composer while they matter.
function paintWorkDock() {
  let dock = $("#workDock");
  if (!dock) {
    const composer = $("#composer");
    if (!composer) return;
    composer.insertAdjacentHTML("beforebegin", `<div id="workDock" hidden style="margin:0 0 8px;border:1px solid var(--line);border-radius:14px;background:var(--panel);padding:10px 14px;font-size:13px"></div>`);
    dock = $("#workDock");
    dock.addEventListener("click", e => {
      const c = conv();
      if (e.target.closest("[data-dock-toggle]")) { dock.classList.toggle("folded"); paintWorkDock(); }
      else if (e.target.closest("[data-dock-clear]") && c) { c.tasks = []; try { localStorage.removeItem("cascade.tasks." + c.id); } catch (_) {} paintWorkDock(); }
    });
  }
  const c = conv();
  if (c && !c.tasks) { try { c.tasks = JSON.parse(localStorage.getItem("cascade.tasks." + c.id) || "[]"); } catch (_) { c.tasks = []; } }
  const tasks = (c && c.tasks) || [], running = (c && c.background) || [];
  const open = tasks.filter(t => t.status !== "done").length;
  if (!tasks.length && !running.length) { dock.hidden = true; return; }
  dock.hidden = false;
  const done = tasks.length - open, folded = dock.classList.contains("folded");
  const mark = t => t.status === "done" ? "✓" : t.status === "active" ? "▸" : "○";
  const head = `<div style="display:flex;align-items:center;gap:8px;cursor:pointer" data-dock-toggle><b style="flex:1;color:var(--heading)">${tasks.length ? `Plan · ${done}/${tasks.length}` : "Working"}${running.length ? ` · ${running.length} running` : ""}</b>${!open && tasks.length ? `<button class="btn" data-dock-clear style="padding:2px 8px">Clear</button>` : ""}<span class="hint" style="margin:0">${folded ? "Show" : "Hide"}</span></div>`;
  const bar = tasks.length ? `<div style="height:4px;border-radius:3px;background:var(--line-2);margin:6px 0;overflow:hidden"><i style="display:block;height:100%;width:${(done / tasks.length * 100).toFixed(1)}%;background:var(--accent)"></i></div>` : "";
  const items = folded ? "" : tasks.map(t => `<div style="display:flex;gap:8px;padding:2px 0;${t.status === "done" ? "color:var(--text-3);text-decoration:line-through" : t.status === "active" ? "color:var(--heading);font-weight:600" : ""}"><span style="width:14px;text-align:center">${mark(t)}</span><span>${esc(t.text)}</span></div>`).join("")
    + running.map(r => `<div style="display:flex;gap:8px;padding:2px 0;color:var(--text-2)"><span class="spin" style="width:14px;text-align:center">⟳</span><span>${esc(r)}</span></div>`).join("");
  dock.innerHTML = head + bar + items;
}
B.paintWorkDock = paintWorkDock;

function finishTurn(turn) {
  const done = S.convs.find(x => B.turns[turn.id] && x.id === turn.session);
  if (done) done.background = [];
  delete B.turns[turn.id];
  for (const [k, v] of Object.entries(S.typingBy)) if (v && v.id === turn.id) delete S.typingBy[k];
  renderAll();
  drainQueue();
}

function onTurnEvent(ev) {
  const p = ev.payload, turn = B.turns[p.turn_id];
  if (!turn) return;
  const c = S.convs.find(x => x.id === p.session_id);
  if (p.kind === "round") { turn.text = ""; if (turn.msg) turn.msg.t = ""; return; }
  if (p.kind === "token" || p.kind === "snapshot") {
    turn.text = p.kind === "token" ? turn.text + p.text : p.text;
    if (c) {
      if (!turn.msg) { turn.msg = { r: "assistant", t: "", model: turn.model, streaming: true }; c.msgs.push(turn.msg); }
      turn.msg.t = turn.text;
      if (S.typingBy[c.id]) S.typingBy[c.id].streaming = true;
      if (S.active === c.id) scheduleStream(turn, c);
    }
    return;
  }
  if (p.kind === "tasks" || p.kind === "background") {
    if (c) {
      if (p.kind === "tasks") { c.tasks = p.tasks || []; try { localStorage.setItem("cascade.tasks." + c.id, JSON.stringify(c.tasks)); } catch (_) {} }
      else c.background = p.background || [];
      if (S.active === c.id) paintWorkDock();
    }
    return;
  }
  if (p.kind === "approval") { approvalModal(turn, p.approval); return; }
  if (turn.frame) { clearTimeout(turn.frame); turn.frame = 0; }
  if (p.kind === "done" || p.kind === "cancelled") {
    if (c) {
      if (!turn.msg) { turn.msg = { r: "assistant", t: "", model: turn.model }; c.msgs.push(turn.msg); }
      turn.msg.t = p.text != null ? p.text : thinkingText(turn.text).body;
      if (p.thought_seconds) turn.msg.thought = Math.max(1, Math.round(p.thought_seconds));
      const thinking = p.thinking || thinkingText(turn.text).thinking;
      if (thinking && thinking.trim()) turn.msg.thinking = thinking;
      delete turn.msg.streaming;
      if (p.session) fromSummary(p.session, c);
    }
    if (p.error) fail(p.error);
    if (p.kind === "cancelled") toast("Response stopped");
    else playNotif(S.mode === "code" ? "codeNotif" : "respNotif");
  } else if (p.kind === "error") {
    if (c && turn.msg && !turn.msg.t) c.msgs.splice(c.msgs.indexOf(turn.msg), 1);
    fail(p.error || "The model could not answer");
  }
  finishTurn(turn);
}
T.event.listen("cascade://turn", onTurnEvent).then(u => B.listeners.push(u));

async function startTurn(c, text, files, regenerate) {
  const model = S.model;
  const request = { session_id: c && c.persisted !== false ? c.id : null, mode: backendMode(), prompt: text, model, files, search: S.search, think: S.think, effort: S.effort, regenerate: !!regenerate, temporary: !!((c && c.temporary) || ((!c || c.persisted === false) && S.temporary)), speak: !!(B.voice && B.voice.wants()), space: (c && c.space) || null, project: (c && c.project) || null };
  const key = c ? c.id : "__new";
  S.typingBy[key] = { id: null, streaming: false };
  renderAll();
  try {
    const started = await call("send_message", { request });
    const session = started.session;
    let target = c;
    if (!c || c.persisted === false) {
      if (c) S.convs = S.convs.filter(x => x !== c);
      target = adoptSession(session);
      if (c && c.space) target.space = c.space;
      S.active = target.id;
    } else {
      fromSummary(session, target);
      target.msgs = session.messages.filter(m => SHOWN_ROLES.includes(m.role)).map(fromMessage);
      target.loaded = true;
    }
    if (backendMode() === "cowork") target.sub = "Cowork";
    if (started.speech && B.voice) B.voice.follow(started.speech);
    const turn = { id: started.turn_id, session: session.id, model: started.routed ? started.routed.reference : model, text: "", msg: null };
    if (started.routed) toast("Auto → " + started.routed.reason);
    if (started.gauge && B.onGauge) B.onGauge(started.gauge);
    B.turns[turn.id] = turn;
    delete S.typingBy[key];
    S.typingBy[target.id] = { id: turn.id, streaming: false };
    renderAll();
  } catch (e) {
    delete S.typingBy[key];
    renderAll();
    fail(e);
  }
}

B.queue = [];
function drainQueue() {
  const at = B.queue.findIndex(q => !S.typingBy[q.session]);
  if (at < 0) return;
  const next = B.queue.splice(at, 1)[0];
  const c = S.convs.find(x => x.id === next.session) || conv();
  if (!c) return;
  const pending = c.msgs.find(m => m.pending && m.t === next.text);
  if (pending) delete pending.pending;
  startTurn(c, next.text, next.files, false);
}
B.drainQueue = drainQueue;

window.send = function () {
  const text = input.value.trim();
  if (!text && !S.files.length) return;
  if (S.typing) {
    const c = conv();
    if (!c) return;
    const missing = S.files.find(f => f.text == null && f.data == null);
    if (missing) { toast(missing.name + " is still loading"); return; }
    const files = S.files.map(f => f.text != null ? { name: f.name, text: f.text } : { name: f.name, data: f.data, media_type: f.media_type });
    c.msgs.push({ r: "user", t: text, files: S.files.slice(), pending: true });
    B.queue.push({ session: c.id, text, files });
    input.value = ""; S.files = []; autoGrow();
    renderAll();
    toast("Queued for after this answer");
    return;
  }
  if (COMMANDS.some(x => x[0] === text)) { runCommand(text); return; }
  let c = conv();
  const missing = S.files.find(f => f.text == null && f.data == null);
  if (missing) { toast(missing.name + " is still loading or could not be read"); return; }
  const files = S.files.map(f => f.text != null ? { name: f.name, text: f.text } : { name: f.name, data: f.data, media_type: f.media_type });
  if (!c) {
    c = { id: "pending-" + Date.now(), mode: S.mode, title: (text || S.files[0].name).slice(0, 42), group: "Today", time: "now", msgs: [], persisted: false, loaded: true, space: S.nextSpace || null };
    S.nextSpace = null;
    S.convs.unshift(c); S.active = c.id;
  }
  c.msgs.push({ r: "user", t: text, files: S.files.slice() });
  input.value = ""; S.files = []; autoGrow(); $("#commandMenu").hidden = true;
  startTurn(c, text, files, false);
};

window.respond = function (c) {
  const lastUser = [...c.msgs].reverse().find(m => m.r === "user");
  if (!lastUser || S.typing) return;
  startTurn(c, lastUser.t, [], true);
};

window.cancelTyping = function (user) {
  if (!S.typing) return;
  if (S.typing.id) call("cancel_turn", { turn_id: S.typing.id }).catch(fail);
  else if (user) { S.typing = null; renderAll(); }
};

window.newChat = function () {
  S.active = null; S.files = []; input.value = ""; renderAll(); input.focus();
};
$("#newChat").onclick = newChat;

const IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];
const TEXT_LIMIT = 512 * 1024, IMAGE_LIMIT = 20 * 1024 * 1024, FILE_LIMIT = 32 * 1024 * 1024;
function toBase64(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 0x8000) out += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(out);
}
function readPicked(fileList) {
  for (const file of [...fileList]) {
    const image = IMAGE_TYPES.includes(file.type);
    const entry = { name: file.name, type: image ? "image" : "file" };
    if (image && file.size > IMAGE_LIMIT) { toast(file.name + " is larger than 20 MiB"); continue; }
    if (!image && file.size > FILE_LIMIT) { toast(file.name + " is larger than 32 MiB"); continue; }
    S.files.push(entry);
    const reader = new FileReader();
    reader.onerror = () => { S.files = S.files.filter(f => f !== entry); renderComposer(); toast("Could not read " + file.name); };
    if (image) {
      reader.onload = () => { const url = String(reader.result); entry.data = url.slice(url.indexOf(",") + 1); entry.media_type = file.type; updateSend(); };
      reader.readAsDataURL(file);
    } else {
      reader.onload = () => {
        const bytes = new Uint8Array(reader.result);
        let text = null;
        if (bytes.length <= TEXT_LIMIT && !bytes.subarray(0, 8192).includes(0)) { try { text = new TextDecoder("utf-8", { fatal: true }).decode(bytes); } catch { text = null; } }
        if (text != null) entry.text = text;
        else { entry.data = toBase64(bytes); entry.media_type = file.type || "application/octet-stream"; }
        updateSend();
      };
      reader.readAsArrayBuffer(file);
    }
  }
  renderComposer();
}
$("#fileInput").onchange = e => { readPicked(e.target.files); e.target.value = ""; };
B.readPicked = readPicked;
$("#composer").addEventListener("drop", e => { e.preventDefault(); e.stopImmediatePropagation(); $("#composer").classList.remove("drag"); readPicked(e.dataTransfer.files); }, true);
window.attach = function (kind) {
  if (kind === "file" || kind === "image") { const fi = $("#fileInput"); fi.accept = kind === "image" ? IMAGE_TYPES.join(",") : ""; fi.click(); return; }
  if (kind === "clip") {
    navigator.clipboard?.readText?.().then(t => {
      if (!t) { toast("Clipboard is empty"); return; }
      if (t.length > TEXT_LIMIT) { toast("Clipboard text is larger than 512 KiB"); return; }
      S.files.push({ name: "Clipboard: " + t.slice(0, 24), type: "file", text: t });
      renderComposer();
    }).catch(() => toast("Clipboard access denied"));
  }
};

const CTX = { "4k": 4096, "8k": 8192, "32k": 32768, "128k": 131072, "256k": 262144, "1M": 1048576 };
function ctxLabel(n) { const hit = Object.entries(CTX).find(([, v]) => v === n); return hit ? hit[0] : n >= 1048576 ? "1M" : n >= 262144 ? "256k" : n >= 131072 ? "128k" : n >= 32768 ? "32k" : n >= 8192 ? "8k" : "4k"; }
function cfgFromBackend(config) {
  SD.cfg.ctx = ctxLabel(config.context_window);
  SD.cfg.temp = config.temperature;
  SD.cfg.topP = config.top_p;
  SD.cfg.max = config.max_tokens;
  SD.cfg.stream = config.streaming;
  SD.cfg.safety = config.safety;
  SD.cfg.autoTitle = config.auto_title;
  SD.cfg.lang = config.language;
  SD.cfg.model = S.model;
}
let lastCfg = "";
function syncCfg() {
  const now = JSON.stringify(SD.cfg);
  if (now === lastCfg || !B.boot) return;
  lastCfg = now;
  if (SD.cfg.model && SD.cfg.model !== S.model && MODELS.some(m => m.id === SD.cfg.model)) { S.model = SD.cfg.model; store.set("model", S.model); renderComposer(); }
  B.saveConfig({ context_window: CTX[SD.cfg.ctx] || 32768, temperature: +SD.cfg.temp, top_p: +SD.cfg.topP, max_tokens: +SD.cfg.max, streaming: !!SD.cfg.stream, safety: !!SD.cfg.safety, auto_title: !!SD.cfg.autoTitle, language: SD.cfg.lang, model: SD.cfg.model || null });
}
const baseToggleSw = toggleSw;
window.toggleSw = function (x) { baseToggleSw(x); syncCfg(); };
const baseOnSlider = onSlider;
window.onSlider = function (path, value) { baseOnSlider(path, value); if (String(path).startsWith("cfg.")) syncCfg(); };
const baseSetClick = onSetClick;
window.onSetClick = function (e) { baseSetClick(e); setTimeout(syncCfg, 0); };
const baseRenderSettings = renderSettings;
window.renderSettings = function (anim) { baseRenderSettings(anim); syncCfg(); };
const baseRenderComposer = renderComposer;
window.renderComposer = function () {
  baseRenderComposer();
  if (B.boot && S.model && B.boot.config.model !== S.model && MODELS.some(m => m.id === S.model)) {
    B.boot.config.model = S.model;
    SD.cfg.model = S.model;
    lastCfg = JSON.stringify(SD.cfg);
    B.saveConfig({ model: S.model });
  }
};

let searchTimer = 0;
B.searchHits = [];
const baseRenderList = renderList;
window.renderList = function () {
  const query = $("#convSearch").value.trim();
  if (query.length >= 2) {
    const matched = new Set(B.searchHits.filter(h => h.query === query).map(h => h.session_id));
    const hidden = S.convs.filter(c => matched.has(c.id) && !c.title.toLowerCase().includes(query.toLowerCase()));
    if (hidden.length) {
      const titles = new Map(hidden.map(c => [c.id, c.title]));
      hidden.forEach(c => { c.title = c.title + " — " + (B.searchHits.find(h => h.session_id === c.id) || {}).snippet; });
      baseRenderList();
      hidden.forEach(c => { c.title = titles.get(c.id); });
      return;
    }
  }
  baseRenderList();
};
$("#convSearch").oninput = () => {
  const query = $("#convSearch").value.trim();
  renderList();
  clearTimeout(searchTimer);
  if (query.length < 2) { B.searchHits = []; return; }
  searchTimer = setTimeout(async () => {
    try {
      const hits = await call("search_history", { query });
      B.searchHits = hits.map(h => Object.assign({ query }, h));
      renderList();
    } catch (e) { B.searchHits = []; }
  }, 220);
};

ACTS.exportChats = async () => { try { copyText(await call("export_sessions")); } catch (e) { fail(e); } };
ACTS.clearChats = async () => {
  if (!confirm("Delete all conversations?")) return;
  try { await call("delete_all_sessions"); S.convs = []; S.active = null; renderAll(); toast("All conversations deleted"); } catch (e) { fail(e); }
};

let configTimer = 0, configPatch = {};
B.saveConfig = function (patch, immediate) {
  Object.assign(configPatch, patch);
  clearTimeout(configTimer);
  const flush = async () => {
    if (!B.boot) return;
    const next = Object.assign({}, B.boot.config, configPatch);
    configPatch = {};
    try { B.boot.config = await call("save_config", { config_value: next, confirm_bypass: next.permissions === "Bypass" }); }
    catch (e) { fail(e); }
  };
  if (immediate) return flush();
  configTimer = setTimeout(flush, 500);
};
window.onRenderChoice = function (v) {
  const render = v === "Web" ? "browser" : "native";
  if (B.boot) { B.saveConfig({ theme: Object.assign({}, B.boot.config.theme, { render }) }, true); toast("Rendering changes the next time Cascade starts"); }
  else toast("Rendering changes the next time Cascade starts");
};
const baseSetInput = onSetInput;
window.onSetInput = function (e) {
  baseSetInput(e);
  const bind = e.target && e.target.dataset && e.target.dataset.bind;
  if (bind === "set.persona" && B.boot && B.boot.config.persona !== S.set.persona) B.saveConfig({ persona: S.set.persona });
};
ACTS.saveInstr = async () => {
  const mode = SD.sub.instructions;
  try { await call("set_mode_instructions", { mode, instructions: SD.instr[mode] }); toast("Instructions saved"); }
  catch (e) { fail(e); }
};
async function loadInstructions() {
  for (const mode of ["chat", "cowork", "code"]) {
    try { SD.instr[mode] = await call("get_mode_instructions", { mode }); } catch (e) { fail(e); }
  }
}

const QUANT = /[-_.](i?q\d[\w]*|f16|f32|bf16|fp16)$/i;
function prettyModel(id) {
  return id.replace(/\.(gguf|safetensors)$/i, "").replace(QUANT, "").replace(/[-_]+/g, " ").trim();
}
function sizeLabel(m) {
  if (m.parameters) { const b = m.parameters / 1e9; return (b >= 10 ? b.toFixed(0) : b.toFixed(1)) + "B"; }
  const gb = m.bytes / 1073741824;
  return gb >= 1 ? gb.toFixed(1) + " GB" : Math.round(m.bytes / 1048576) + " MB";
}
const KEY_HIDDEN = "••••••••", KEY_FROM_ENV = "(from environment)", KEY_NONE = "(free, no key needed)";
const PROVIDER_NAMES = { free: "Free (no sign-in)", openai: "OpenAI", anthropic: "Anthropic", google: "Google Gemini", mistral: "Mistral AI", deepseek: "DeepSeek", openrouter: "OpenRouter", kilo: "Kilo Gateway", pollinations: "Pollinations", orcarouter: "OrcaRouter", tokenrouter: "TokenRouter", huggingface: "Hugging Face", github: "GitHub Models", groq: "Groq", together: "Together AI", fireworks: "Fireworks AI", xai: "xAI", cerebras: "Cerebras", perplexity: "Perplexity", deepinfra: "DeepInfra", nvidia: "NVIDIA NIM", moonshot: "Moonshot AI", zai: "Z.ai", qwen: "Qwen", minimax: "MiniMax", cohere: "Cohere", sambanova: "SambaNova", nebius: "Nebius", novita: "Novita AI", hyperbolic: "Hyperbolic", siliconflow: "SiliconFlow", chutes: "Chutes", custom: "Custom endpoint", ollama: "Ollama" };
B.providerModels = {};
B.providerStates = [];
function applyModels(boot) {
  const list = [];
  for (const m of boot.models || []) if (m.format === "gguf") list.push({ id: "local:" + m.id, label: prettyModel(m.id), size: sizeLabel(m), local: true, info: m });
  for (const state of B.providerStates) {
    if (!state.connected || state.id === "elevenlabs") continue;
    const names = B.providerModels[state.id] || (state.default_model ? [state.default_model] : []);
    if (!names.length) list.push({ id: "provider:" + state.id, label: PROVIDER_NAMES[state.id] || state.id, size: "API", provider: state.id });
    for (const name of names) list.push({ id: "provider:" + state.id + ":" + name, label: name, size: PROVIDER_NAMES[state.id] || state.id, provider: state.id });
  }
  // Auto: a router picks one of these models for every message (see /router).
  if (list.length > 1) list.unshift({ id: "auto", label: "Auto", size: "Router", auto: true });
  MODELS.splice(0, MODELS.length, ...(list.length ? list : [NO_MODEL]));
  const wanted = [S.model, boot.config && boot.config.model].filter(Boolean);
  const pick = wanted.find(w => MODELS.some(m => m.id === w));
  S.model = pick || (MODELS[0] && MODELS[0].id) || "";
  if (SD.cfg) SD.cfg.model = S.model;
}
B.applyModels = applyModels;

async function refreshProviders(fetchModels) {
  try { B.providerStates = await call("provider_states"); } catch (e) { fail(e); return; }
  const known = SD.keys || {};
  SD.keys = {};
  for (const state of B.providerStates) if (state.connected) SD.keys[state.id] = known[state.id] || (state.key_from_environment ? KEY_FROM_ENV : state.has_key ? KEY_HIDDEN : KEY_NONE);
  if (fetchModels && B.boot && B.boot.network && B.boot.network.mode !== "Deny") {
    await Promise.all(B.providerStates.filter(s => s.connected && s.id !== "elevenlabs").map(async s => {
      try { B.providerModels[s.id] = (await call("provider_models", { id: s.id })).slice(0, 40); } catch { delete B.providerModels[s.id]; }
    }));
  }
  if (B.boot) applyModels(B.boot);
  renderComposer();
}
B.refreshProviders = refreshProviders;

async function refreshLocalModels() {
  try { B.boot.models = await call("local_models"); applyModels(B.boot); renderComposer(); if ($("#setBody")) renderSettings(); } catch (e) { fail(e); }
}
B.refreshLocalModels = refreshLocalModels;

async function loadProviderKey(id) {
  const state = B.providerStates.find(s => s.id === id);
  if (!state) return;
  if (state.base_url && id === "custom") SD.baseUrl = state.base_url;
  if (!state.connected || state.key_from_environment) return;
  try {
    const key = await call("provider_key", { id });
    if (key != null) { SD.keys[id] = key; if (SD.provider === id && $("#setBody")) renderSettings(); }
  } catch (e) { fail(e); }
}

ACTS.saveKey = async () => {
  const id = SD.provider, typed = $("#apiKey").value.trim();
  const key = typed === KEY_HIDDEN || typed === KEY_FROM_ENV || typed === KEY_NONE ? "" : typed;
  const baseUrl = $("#baseUrl") ? $("#baseUrl").value.trim() : null;
  const state = B.providerStates.find(s => s.id === id) || {};
  if (!key && !state.connected) { toast("Enter an API key first"); return; }
  try {
    await call("save_provider", { id, key, base_url: baseUrl, default_model: null });
    if (key) SD.keys[id] = key;
    if (baseUrl != null) SD.baseUrl = baseUrl;
    await refreshProviders(true);
    renderSettings();
    toast("Provider saved");
  } catch (e) { fail(e); }
};
ACTS.removeKey = async () => {
  const id = SD.provider;
  try { await call("remove_provider", { id }); delete SD.keys[id]; delete B.providerModels[id]; await refreshProviders(false); renderSettings(); toast("Provider removed"); }
  catch (e) { fail(e); }
};

const baseModelsView = VIEWS.models;
VIEWS.models = function () {
  if (SD.sub.models !== "local") return baseModelsView();
  const all = MODELS.slice();
  const locals = all.filter(m => m.local);
  MODELS.splice(0, MODELS.length, ...locals);
  try {
    const html = baseModelsView();
    return locals.length ? html : html + `<div class="empty-list">No local models yet. Download one from the Hugging Face tab.</div>`;
  } finally { MODELS.splice(0, MODELS.length, ...all); }
};

const LOGO_ORGS = [[/llama/i, "meta-llama"], [/qwen/i, "Qwen"], [/mi[sx]tral|codestral/i, "mistralai"], [/gemma|gemini/i, "google"], [/phi/i, "microsoft"], [/deepseek/i, "deepseek-ai"], [/smol/i, "HuggingFaceTB"], [/glm/i, "zai-org"], [/gpt|openai|o\d/i, "openai"], [/claude|anthropic/i, "Anthropic"], [/openrouter/i, "openrouter"], [/granite/i, "ibm-granite"], [/olmo/i, "allenai"]];
function logoOwner(org) {
  const value = String(org || "");
  if (value.startsWith("provider:")) {
    const rest = value.slice(9), id = rest.split(":")[0], name = rest.slice(id.length + 1);
    const byName = name && LOGO_ORGS.find(([re]) => re.test(name));
    if (id === "openrouter" && byName) return byName[1];
    return { openai: "openai", anthropic: "Anthropic", google: "google", mistral: "mistralai", deepseek: "deepseek-ai", openrouter: "openrouter" }[id] || (byName && byName[1]) || null;
  }
  if (value.startsWith("local:")) { const hit = LOGO_ORGS.find(([re]) => re.test(value.slice(6))); return hit ? hit[1] : null; }
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,95}$/.test(value) ? value : null;
}
// Logos come back as data: URLs; older builds cached https ones, which the page's CSP blocks and which drew a blank
// circle. Those are dropped, and a model with no logo (Auto, local models of unknown makers) shows Cascade's mark.
for (const k of Object.keys(LOGO_URL)) if (!String(LOGO_URL[k] || "").startsWith("data:")) delete LOGO_URL[k];
store.set("logos", LOGO_URL);
const CASCADE_MARK = s => `<svg viewBox="0 0 24 24" width="${Math.round(s * .72)}" height="${Math.round(s * .72)}" fill="currentColor" fill-rule="evenodd"><path d="M19.1 1.1L20 1.1L20.3 1.3L20.6 1.3L20.9 1.7L21.2 1.8L21.3 2.1L21.4 2.2L21.6 2.7L21.6 3.3L21.4 3.4L21.5 3.7L21.3 3.9L21.3 4.3L21.1 4.6L21.1 4.9L20.9 5L20.9 5.3L20.7 5.5L20.4 6.1L20.3 6.2L20.2 6.5L20 6.6L20 6.8L19.9 6.9L19.9 7L19.2 7.6L19 7.9L18.8 8.1L18.7 8.3L18.6 8.3L18.5 8.4L17.9 8.7L17.6 9L17.3 9.1L17.2 9.2L16.8 9.2L16.7 9.4L16.5 9.3L16.3 9L16.4 8.8L16.2 8.8L16.4 8.3L16.9 7.6L16.9 7.3L17.2 7.1L17.2 6.9L17.6 6.5L17.6 6.3L17.8 6.2L17.9 5.7L18.1 5.6L18.2 5.3L18.4 4.9L18.5 4.6L18.7 4.1L18.7 3.8L18.8 3.7L18.8 3.6L18.4 3.8L18.1 3.8L18.1 3.9L17.8 3.9L17.7 4L17.3 4.1L16.7 4.5L16.2 4.7L16.1 4.8L15.6 5L15.3 5.3L15.2 5.3L15 5.5L14.8 5.5L14.5 5.7L13.9 6.3L13 6.8L12.8 7L12.7 7.1L12 7.6L11.8 7.9L11.3 8.3L11.2 8.5L11 8.5L10.3 9.2L10.2 9.2L9.9 9.5L9.8 9.7L9.7 9.8L9.4 10.1L9.1 10.3L9.1 10.4L8.7 10.7L8.2 11.4L7.5 12.1L7 12.6L7 12.8L6.8 12.9L6.5 13.4L6.4 13.4L6.2 13.6L6.1 13.9L5.9 14L5.8 14.2L5.7 14.3L5.5 14.6L5.4 14.7L5.4 14.9L4.8 15.7L4.3 16.7L4.3 16.8L4 17.1L3.7 17.9L3.6 18L3.2 19.6L3.3 20L3.6 20.2L3.9 20.2L4 20.3L4.4 20.3L4.7 20.2L4.9 20.2L5.4 20L5.9 20L6.1 19.8L6.5 19.8L6.5 19.7L6.9 19.7L6.9 19.6L7.2 19.6L7.4 19.5L7.8 19.4L7.9 19.2L8.2 19.2L9 18.8L9.5 18.7L9.6 18.6L9.8 18.6L10 18.4L10.3 18.3L10.7 18.2L11 18.1L11.2 18L11.3 17.9L11.5 17.9L11.6 17.7L12.7 17.5L12.9 17.3L13.3 17.2L13.4 17L13.9 17L14 16.9L14.3 16.8L15.1 16.3L15.6 16.3L16 16L16.6 15.9L17.1 15.6L17.4 15.5L17.9 15.3L18.1 15.3L18.2 15.1L19.4 14.7L20 14.5L20.2 14.4L20.8 14.2L20.9 14.1L21.4 14L21.7 13.8L22.1 13.8L22.3 13.6L22.6 13.7L22.7 13.6L23 13.6L23 13.5L23.3 13.6L23.3 13.7L23.5 13.9L23.4 14.4L23.1 14.7L22.9 14.7L22.8 14.9L22.4 15.1L22.2 15.1L22 15.2L21.6 15.3L21.4 15.5L21.1 15.6L21 15.8L20.3 15.9L19.7 16.3L18.5 16.8L18.1 17.2L16.4 17.9L15.8 18.3L15.6 18.3L15 18.6L14.8 18.6L14.3 18.9L14.3 19L13.9 19.3L13.6 19.3L13.3 19.4L13 19.7L12.6 19.7L12.2 20.1L11.7 20.1L11.1 20.5L10.8 20.6L10.6 20.7L10.4 20.7L10.1 21L9.6 21L9.5 21.2L8.8 21.5L8.4 21.7L8.2 21.7L8 21.8L7.6 21.9L7.5 22.1L7 22.1L6.4 22.4L6.1 22.4L6 22.5L5.7 22.5L5.6 22.7L5 22.7L4.6 22.9L4.2 22.8L4 22.9L3.3 22.9L3.3 22.8L2.5 22.8L2.1 22.5L1.6 22.4L1.2 22L1.1 21.6L0.7 21.1L0.7 20.8L0.5 20.5L0.6 20L0.5 19.8L0.6 19.1L0.7 19L0.8 18.5L0.8 18.4L0.9 18.3L0.9 17.7L1.1 17.6L1.1 17.5L1.3 17L1.3 16.8L1.5 16.5L1.5 16.2L1.8 15.7L2.2 15.3L2.5 14.5L3 13.9L3 13.7L3.4 13.1L3.7 12.9L4.1 12.2L4.4 12.1L4.8 11.3L5.1 11.1L5.2 10.9L5.7 10.4L5.7 10.2L5.9 10L7 9L7 8.9L7.2 8.8L7.6 8.3L7.8 8.3L7.9 8L8.2 7.9L8.4 7.5L8.6 7.5L9 7L9.5 6.7L9.7 6.5L10.1 6.2L10.2 6L10.5 5.9L10.9 5.5L11.1 5.5L11.3 5.2L11.6 5L11.8 4.8L12.2 4.6L12.5 4.2L12.8 4.2L13 3.9L13.6 3.7L14.1 3.3L14.3 3.3L14.4 3.1L15.9 2.4L16.7 1.9L17.1 1.8L17.3 1.6L17.5 1.5L17.8 1.5L18.6 1.2Z"/></svg>`;
window.logo = function (org, s = 16) {
  const u = LOGO_URL[org];
  if (u) return `<span class="logo" data-org="${esc(org)}" style="width:${s}px;height:${s}px;font-size:${s}px"><img loading="lazy" decoding="async" src="${esc(u)}" alt=""></span>`;
  if (!logoOwner(org) || org === "auto") return `<span class="logo cascade-logo" style="width:${s}px;height:${s}px;display:inline-grid;place-items:center;border-radius:50%;background:var(--text);color:var(--bg-base)">${CASCADE_MARK(s)}</span>`;
  if (typeof fetchLogo === "function") fetchLogo(org).then(url => { if (url) document.querySelectorAll(`.logo[data-org="${CSS.escape(org)}"]`).forEach(el => { el.innerHTML = `<img loading="lazy" decoding="async" src="${esc(url)}" alt="">`; }); });
  return `<span class="logo" data-org="${esc(org)}" style="width:${s}px;height:${s}px;font-size:${s}px"><b>${esc((org || "?")[0].toUpperCase())}</b></span>`;
};
const LOGO_PENDING = {};
window.fetchLogo = function (org) {
  if (org in LOGO_URL) return Promise.resolve(LOGO_URL[org]);
  if (LOGO_PENDING[org]) return LOGO_PENDING[org];
  const owner = logoOwner(org);
  if (!owner || !B.boot || !B.boot.network || B.boot.network.mode === "Deny") return Promise.resolve(null);
  return LOGO_PENDING[org] = call("hub_avatar", { owner }).then(url => {
    if (url) { LOGO_URL[org] = url; store.set("logos", LOGO_URL); }
    return url || null;
  }).catch(() => null);
};

window.fetchHF = function () {
  const h = SD.hf, id = ++h.req;
  h.loading = true; h.error = false; updateHfList();
  call("hub_search", { query: h.q, task: h.task, format: h.format, sort: h.sort })
    .then(items => { if (id !== h.req) return; h.items = items; h.loading = false; updateHfList(); })
    .catch(e => { if (id !== h.req) return; h.loading = false; h.error = true; updateHfList(); fail(e); });
};

const DOWNLOADING = {};
function formatBytes(n) { if (n == null) return "?"; const gb = n / 1073741824; return gb >= 1 ? gb.toFixed(2) + " GB" : Math.round(n / 1048576) + " MB"; }
function paintDownload(repo) {
  const btn = document.querySelector(`[data-hfdl="${CSS.escape(repo)}"]`);
  const job = Object.values(DOWNLOADING).find(d => d.repo === repo);
  if (!btn) return;
  if (!job) { btn.innerHTML = ic("download") + "Download"; btn.disabled = false; return; }
  const pct = job.total ? Math.floor(job.written * 100 / job.total) : null;
  btn.innerHTML = ic("x") + (pct == null ? formatBytes(job.written) : pct + "%");
  btn.title = "Cancel download";
}
T.event.listen("cascade://download", ev => {
  const p = ev.payload, job = DOWNLOADING[p.id];
  if (!job) return;
  if (p.kind === "progress") { job.written = p.written; job.total = p.total; paintDownload(job.repo); return; }
  delete DOWNLOADING[p.id];
  paintDownload(job.repo);
  if (p.kind === "done") { toast(job.file + " installed"); refreshLocalModels(); }
  else fail(p.error || "Download failed");
}).then(u => B.listeners.push(u));

async function startDownload(button, repo) {
  const active = Object.entries(DOWNLOADING).find(([, d]) => d.repo === repo);
  if (active) { call("cancel_download", { id: active[0] }); return; }
  let files;
  try { files = await call("hub_files", { repo }); } catch (e) { fail(e); return; }
  const gguf = files.filter(f => /\.gguf$/i.test(f.name) && !/mmproj/i.test(f.name));
  const projectors = files.filter(f => /mmproj.*\.gguf$/i.test(f.name));
  if (!gguf.length) { toast("This repository has no GGUF files the local engine can run"); return; }
  const items = [{ header: "Choose a file" }, ...gguf.map(f => ({ label: f.name.split("/").pop(), hint: formatBytes(f.bytes), icon: "download", onClick: () => begin(f) }))];
  if (projectors.length) items.push({ sep: 1 }, { header: "Vision projector" }, ...projectors.map(f => ({ label: f.name.split("/").pop(), hint: formatBytes(f.bytes), icon: "image", onClick: () => begin(f) })));
  popMenu(button, items, { align: "end" });
  async function begin(f) {
    try {
      const id = await call("download_model", { repo, file: f.name });
      DOWNLOADING[id] = { repo, file: f.name.split("/").pop(), written: 0, total: f.bytes };
      paintDownload(repo);
    } catch (e) { fail(e); }
  }
}

const basePhase3Click = onSetClick;
window.onSetClick = function (e) {
  const dl = e.target.closest && e.target.closest("[data-hfdl]");
  if (dl) { e.stopPropagation(); startDownload(dl, dl.dataset.hfdl); return; }
  const provider = e.target.closest && e.target.closest("[data-provider]");
  basePhase3Click(e);
  if (provider) loadProviderKey(provider.dataset.provider);
};
function memoryFromBackend(m) {
  return { id: m.id, title: m.title, text: m.text, date: String(m.created_at).slice(0, 10), source: m.source };
}
let lastMem = "";
async function refreshMemory() {
  try {
    const state = await call("memory_state");
    SD.mem.enable = state.settings.enabled;
    SD.mem.auto = state.settings.create_from_chats;
    SD.mem.past = state.settings.use_previous;
    SD.mem.scope = state.settings.scope;
    SD.mem.max = state.settings.per_response;
    SD.memories = state.items.map(memoryFromBackend);
    lastMem = JSON.stringify(SD.mem);
    if ($("#setBody") && tab === "memory") renderSettings();
  } catch (e) { fail(e); }
}
B.refreshMemory = refreshMemory;
function syncMem() {
  const now = JSON.stringify(SD.mem);
  if (now === lastMem) return;
  lastMem = now;
  call("memory_settings", { settings: { enabled: !!SD.mem.enable, create_from_chats: !!SD.mem.auto, use_previous: !!SD.mem.past, scope: SD.mem.scope, per_response: +SD.mem.max } }).catch(fail);
}
ACTS.addMem = async () => {
  const field = $("#newMem"), value = field.value.trim();
  if (!value) return;
  try { const m = await call("memory_add", { text_value: value }); SD.memories.unshift(memoryFromBackend(m)); renderSettings(); $("#newMem").focus(); }
  catch (e) { fail(e); }
};
ACTS.memSave = async () => {
  const m = SD.memories[SD.memView], value = $("#memEditText").value.trim();
  if (!m || !value) return;
  try { Object.assign(m, memoryFromBackend(await call("memory_edit", { id: m.id, text_value: value }))); SD.memEdit = false; renderSettings(); toast("Memory updated"); }
  catch (e) { fail(e); }
};
ACTS.memDelete = async () => {
  const m = SD.memories[SD.memView];
  if (!m) return;
  try { await call("memory_delete", { id: m.id }); SD.memories.splice(SD.memView, 1); SD.memView = null; SD.memEdit = false; renderSettings(true); toast("Memory deleted"); }
  catch (e) { fail(e); }
};
async function runImport(source) {
  toast("Choose the " + source + " export");
  try {
    const report = await call("import_data", { source });
    if (!report) return;
    const parts = [];
    if (report.conversations) parts.push(report.conversations + " conversations");
    if (report.memories) parts.push(report.memories + " memories");
    if (report.skipped) parts.push(report.skipped + " skipped");
    toast("Imported " + (parts.join(", ") || "nothing"));
    if (report.warnings && report.warnings.length) console.warn(report.warnings);
    await refreshSessions();
    await refreshMemory();
    renderAll();
  } catch (e) { fail(e); }
}
T.event.listen("cascade://memory", ev => {
  const saved = ev.payload.saved || [];
  if (!saved.length) return;
  SD.memories.unshift(...saved.map(memoryFromBackend));
  toast(saved.length === 1 ? "Memory saved: " + saved[0].title : saved.length + " memories saved");
  if ($("#setBody") && tab === "memory") renderSettings();
}).then(u => B.listeners.push(u));
const basePhase4Toggle = toggleSw;
window.toggleSw = function (x) { basePhase4Toggle(x); if (String(x.dataset.sw).startsWith("mem.")) syncMem(); };
const basePhase4Slider = onSlider;
window.onSlider = function (path, value) { basePhase4Slider(path, value); if (String(path).startsWith("mem.")) syncMem(); };
const basePhase4Click = onSetClick;
window.onSetClick = function (e) {
  const imp = e.target.closest && e.target.closest("[data-import]");
  if (imp) { e.stopPropagation(); runImport(imp.dataset.import); return; }
  basePhase4Click(e);
  setTimeout(syncMem, 0);
};

const basePhase3Update = updateHfList;
window.updateHfList = function () { basePhase3Update(); Object.values(DOWNLOADING).forEach(d => paintDownload(d.repo)); };
const basePhase3Open = openSettings;
window.openSettings = function (t) { basePhase3Open(t); loadProviderKey(SD.provider); };

B.ready = (async () => {
  try {
    const boot = B.boot = await call("bootstrap");
    SD.hw = { ram: Math.round(boot.hardware.ram_bytes / 1073741824), vram: boot.hardware.gpu ? Math.round(boot.hardware.gpu.vram_bytes / 1073741824 * 10) / 10 : 0 };
    try { B.providerStates = await call("provider_states"); } catch (e) { fail(e); }
    applyModels(boot);
    // The code workspace chip and the trust dialog show the real workspace, not the design's sample folder.
    if (boot.workspace && S.ws) { S.ws.path = boot.workspace; S.ws.name = boot.workspace.split(/[\\/]/).filter(Boolean).pop() || boot.workspace; if (typeof renderWs === "function") renderWs(); }
    refreshProviders(true);
    cfgFromBackend(boot.config);
    lastCfg = JSON.stringify(SD.cfg);
    S.set.render = boot.config.theme && boot.config.theme.render === "native" ? "Nrl (Beta)" : "Web";
    if (boot.config.persona) S.set.persona = boot.config.persona;
    else if (S.set.persona) B.saveConfig({ persona: S.set.persona });
    await loadInstructions();
    await refreshMemory();
    await refreshSessions();
    B.emit && B.emit("boot", boot);
    renderAll();
  } catch (e) { fail(e); }
})();
})();
