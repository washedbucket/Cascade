// Temporary chats and pinned messages.
// A temporary chat, as in Unsloth Studio, is left out of the chat list and of memory and is deleted once you leave it.
// Any message can be pinned as a chapter (a named stop in the chat's outline on the right) or to the chat (kept in a
// strip at the top); both are saved with the chat.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const msgs = $("#messages");
if (!msgs) return;

Object.assign(P, {
  ghost: '<path d="M12 3a7 7 0 0 0-7 7v10l2.3-1.6L9.7 20 12 18.4 14.3 20l2.4-1.6L19 20V10a7 7 0 0 0-7-7z" stroke-dasharray="2.4 2.2"/><circle cx="9.5" cy="10.5" r=".6"/><circle cx="14.5" cy="10.5" r=".6"/>',
  chapter: '<path d="M6 4h9l3 3v13H6z"/><path d="M9 10h6M9 14h4"/>',
});

document.head.insertAdjacentHTML("beforeend", `<style>
#tmpBtn.on{background:var(--accent);color:var(--on-accent,#fff)}
.tmp-note{display:flex;align-items:center;gap:8px;justify-content:center;margin:0 auto 12px;padding:6px 14px;border-radius:999px;border:1px dashed var(--line);color:var(--text-2);font-size:12.5px;width:max-content;max-width:90%}
.tmp-note svg{width:15px;height:15px}
.pn-btn{position:absolute;top:2px;right:-36px;width:26px;height:26px;border-radius:8px;display:grid;place-items:center;border:0;background:var(--panel);color:var(--text-3);opacity:0;transition:opacity .12s;cursor:pointer;box-shadow:0 0 0 1px var(--line-2)}
.pn-btn svg{width:14px;height:14px}
.message{position:relative}.message:hover .pn-btn,.pn-btn.on{opacity:1}.pn-btn.on{color:var(--accent)}
.pn-chapter{display:flex;align-items:center;gap:10px;max-width:780px;margin:22px auto 8px;font:600 12px var(--font-heading,inherit);letter-spacing:.02em;color:var(--text-3);text-transform:uppercase}
.pn-chapter::after{content:"";flex:1;height:1px;background:var(--line)}
.pn-strip{position:sticky;top:0;z-index:4;display:flex;gap:6px;flex-wrap:wrap;padding:8px 0;max-width:780px;margin:0 auto 6px;background:linear-gradient(var(--bg-base) 70%,transparent)}
.pn-chip{display:flex;align-items:center;gap:6px;max-width:260px;height:28px;padding:0 6px 0 10px;border-radius:999px;border:1px solid var(--line);background:var(--panel);font-size:12px;color:var(--text-2);cursor:pointer}
.pn-chip span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.pn-chip svg{width:13px;height:13px;flex:none}
.pn-chip button{border:0;background:none;color:var(--text-3);width:18px;height:18px;border-radius:50%;display:grid;place-items:center;cursor:pointer}.pn-chip button:hover{background:var(--hover)}
.pn-outline{position:fixed;right:18px;top:120px;width:190px;max-height:50vh;overflow:auto;padding:10px;border-radius:14px;border:1px solid var(--line-2);background:var(--panel);box-shadow:var(--shadow);z-index:6;font-size:12.5px}
.pn-outline b{display:block;font-size:11px;color:var(--text-3);font-weight:600;margin:0 4px 6px;text-transform:uppercase;letter-spacing:.04em}
.pn-outline button{display:block;width:100%;text-align:left;border:0;background:none;padding:5px 6px;border-radius:8px;color:var(--text-2);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;cursor:pointer}
.pn-outline button:hover,.pn-outline button.here{background:var(--hover);color:var(--text)}
.pn-outline[hidden]{display:none}
@media(max-width:1499px){.pn-outline{display:none}}
#pnChapters[hidden]{display:none}
</style>`);

// ---------------------------------------------------------------- temporary chat
S.temporary = false;
const actions = $(".top-actions");
if (actions) {
  actions.insertAdjacentHTML("afterbegin", `<button class="icon-btn" id="tmpBtn" title="Temporary chat"><svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="2.6 2.4"><path d="M4 18.5V7a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H8z"/></svg></button>`);
  actions.insertAdjacentHTML("afterbegin", `<button class="icon-btn" id="pnChapters" title="Chapters" hidden>${ic("chapter")}</button>`);
  $("#pnChapters").onclick = e => {
    e.stopPropagation();
    const list = rows().filter(r => r.m.pin && r.m.pin.kind === "chapter");
    popMenu($("#pnChapters"), [{ header: "Chapters" }, ...list.map(({ m, i }) => ({ label: m.pin.title, icon: "chapter", onClick: () => go(i) }))], { align: "end" });
  };
  $("#tmpBtn").onclick = () => {
    const c = conv();
    if (c && c.temporary) { leave(c); newChat(); toast("Temporary chat ended"); return; }
    if (c && c.msgs && c.msgs.length) { newChat(); S.temporary = true; }
    else S.temporary = !S.temporary;
    renderAll();
    if (S.temporary) toast("Temporary chat: not saved to your chats or memory");
  };
}
let last = null;
async function leave(c) {
  if (!c || !c.temporary) return;
  S.convs = S.convs.filter(x => x !== c);
  if (c.persisted !== false && !String(c.id).startsWith("pending")) call("delete_session", { id: c.id }).catch(() => {});
}
function paintTemporary() {
  const c = conv(), on = c ? !!c.temporary : S.temporary;
  if (c && !c.temporary && S.temporary && c.persisted !== false) S.temporary = false;
  const b = $("#tmpBtn");
  if (b) { b.classList.toggle("on", on); b.title = on ? "End the temporary chat" : "Temporary chat"; }
  $$(".tmp-note").forEach(n => n.remove());
  if (on) {
    const note = `<div class="tmp-note">${ic("ghost")}Temporary chat · not saved to your chats or memory, and deleted when you leave it</div>`;
    const where = !c || !c.msgs || !c.msgs.length ? $("#heroSlot") || $("#composerWrap") : $("#composerWrap");
    if (where) where.insertAdjacentHTML("afterbegin", note);
  }
  // Temporary chats never appear in the list.
  S.convs.filter(x => x.temporary).forEach(x => $$(`.chat-item[data-id="${CSS.escape(String(x.id))}"]`).forEach(el => el.remove()));
  if (last && last !== c && last.temporary) leave(last);
  last = c;
}

// ---------------------------------------------------------------- pins
async function savedIndex(c, i) {
  if (c.msgs[i] && c.msgs[i].at !== undefined) return c.msgs[i].at;
  if (!c.id || c.persisted === false) return null;
  B.adoptSession(await call("load_session", { id: c.id }));
  const again = conv();
  return again && again.msgs[i] ? again.msgs[i].at : null;
}
function ask(title, value) {
  return new Promise(done => {
    openModal(`<section class="settings" role="dialog" aria-label="${esc(title)}" style="width:440px;height:auto"><div class="settings-main"><div class="settings-head"><h2>${esc(title)}</h2><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body"><input class="input" id="pnTitle" value="${esc(value)}" maxlength="120" style="width:100%"><div class="flex" style="justify-content:flex-end;gap:8px;margin-top:14px"><button class="btn sm" data-close>Cancel</button><button class="btn sm primary" id="pnOk">Save</button></div></div></div></section>`);
    const input = $("#pnTitle"), ok = () => { const v = input.value.trim(); closeModal(); done(v || value); };
    input.focus(); input.select();
    input.onkeydown = e => { if (e.key === "Enter") ok(); if (e.key === "Escape") { closeModal(); done(null); } };
    $("#pnOk").onclick = ok;
    $$("#modalRoot [data-close]").forEach(b => b.addEventListener("click", () => done(null)));
  });
}
const snippet = m => String(m.t || "").replace(/<think>[\s\S]*?<\/think>/g, "").replace(/[#*_`>\[\]]/g, "").replace(/\s+/g, " ").trim().slice(0, 48) || (m.r === "user" ? "Your message" : "Answer");
async function setPin(c, i, kind) {
  const m = c.msgs[i];
  let title = m.pin ? m.pin.title : snippet(m);
  if (kind === "chapter") { title = await ask(m.pin && m.pin.kind === "chapter" ? "Rename chapter" : "New chapter", title); if (title === null) return; }
  try {
    const at = await savedIndex(c, i);
    if (at === null || at === undefined) { toast("Send a message first, then pin it"); return; }
    const session = await call("pin_message", { id: c.id, index: at, kind: kind || null, title: kind ? title : null });
    B.adoptSession(session);
    renderMessages();
    toast(kind === "chapter" ? "Chapter added" : kind === "chat" ? "Pinned to the chat" : "Unpinned");
  } catch (e) { fail(e); }
}
function rows() {
  const c = conv();
  if (!c || !c.msgs) return [];
  const els = $$("#messages > .message");
  return c.msgs.map((m, i) => ({ m, i, el: els[i] })).filter(r => r.el);
}
function paintPins() {
  const c = conv();
  $$("#messages .pn-chapter, #messages .pn-strip").forEach(x => x.remove());
  let outline = $("#pnOutline");
  if (!c || !c.msgs || !c.msgs.length || c.temporary) { if (outline) outline.hidden = true; const top = $("#pnChapters"); if (top) top.hidden = true; return; }
  const list = rows();
  list.forEach(({ m, i, el }) => {
    if (!el.querySelector(":scope > .pn-btn")) el.insertAdjacentHTML("beforeend", `<button class="pn-btn" data-pin="${i}" title="Pin">${ic("pin")}</button>`);
    const b = el.querySelector(":scope > .pn-btn");
    b.dataset.pin = i;
    b.classList.toggle("on", !!m.pin);
    if (m.pin && m.pin.kind === "chapter") el.insertAdjacentHTML("beforebegin", `<div class="pn-chapter" data-chapter="${i}">${esc(m.pin.title)}</div>`);
  });
  const pinned = list.filter(r => r.m.pin && r.m.pin.kind === "chat");
  if (pinned.length) msgs.insertAdjacentHTML("afterbegin", `<div class="pn-strip">${pinned.map(({ m, i }) => `<div class="pn-chip" data-goto="${i}" title="${esc(snippet(m))}">${ic("pin")}<span>${esc(m.pin.title || snippet(m))}</span><button data-unpin="${i}" title="Unpin">${ic("x")}</button></div>`).join("")}</div>`);
  const chapters = list.filter(r => r.m.pin && r.m.pin.kind === "chapter");
  if (!outline) { document.body.insertAdjacentHTML("beforeend", `<nav class="pn-outline" id="pnOutline" hidden></nav>`); outline = $("#pnOutline"); outline.onclick = e => { const g = e.target.closest("[data-goto]"); if (g) go(+g.dataset.goto); }; }
  outline.hidden = !chapters.length || !!(B.shell && B.shell.view && B.shell.view.page);
  const top = $("#pnChapters"); if (top) top.hidden = !chapters.length;
  outline.innerHTML = `<b>Chapters</b>${chapters.map(({ m, i }) => `<button data-goto="${i}">${esc(m.pin.title)}</button>`).join("")}`;
}
function go(i) {
  const r = rows().find(x => x.i === i);
  if (!r) return;
  const head = msgs.querySelector(`[data-chapter="${i}"]`) || r.el;
  msgs.scrollTo({ top: head.offsetTop - 60, behavior: "smooth" });
}
msgs.addEventListener("click", e => {
  const c = conv(); if (!c) return;
  const pin = e.target.closest("[data-pin]"), gotoEl = e.target.closest("[data-goto]"), un = e.target.closest("[data-unpin]");
  if (un) { e.stopPropagation(); setPin(c, +un.dataset.unpin, null); return; }
  if (gotoEl) { e.stopPropagation(); go(+gotoEl.dataset.goto); return; }
  if (!pin) return;
  e.stopPropagation();
  const i = +pin.dataset.pin, m = c.msgs[i];
  const items = [
    { label: m.pin && m.pin.kind === "chapter" ? "Rename chapter" : "Pin as chapter", icon: "chapter", onClick: () => setPin(c, i, "chapter") },
    { label: "Pin to the chat", icon: "pin", selected: !!(m.pin && m.pin.kind === "chat"), onClick: () => setPin(c, i, "chat") },
  ];
  if (m.pin) items.push({ sep: 1 }, { label: "Unpin", icon: "x", onClick: () => setPin(c, i, null) });
  popMenu(pin, items, { align: "end" });
}, true);
msgs.addEventListener("scroll", () => {
  const o = $("#pnOutline"); if (!o || o.hidden) return;
  let here = null;
  $$("#messages .pn-chapter").forEach(h => { if (h.offsetTop - msgs.scrollTop < 140) here = h.dataset.chapter; });
  o.querySelectorAll("[data-goto]").forEach(b => b.classList.toggle("here", b.dataset.goto === here));
}, { passive: true });

const baseRender = window.renderMessages;
window.renderMessages = function () { baseRender.apply(this, arguments); paintPins(); };
const baseAll = window.renderAll;
window.renderAll = function () { baseAll.apply(this, arguments); paintTemporary(); paintPins(); paintChrome(); };
paintTemporary();

// ---------------------------------------------------------------- Composer, outlines and the chat-only top bar
// The composer keeps what shapes the message on the left (attach, mode, search, style) and what runs it on the right
// (effort, context used, send). The sidebar and the composer get a hairline outline, message avatars keep their
// size, and a plain chat hides "Files made in this chat": a plain chat only talks, it never writes files.
document.head.insertAdjacentHTML("beforeend", `<style>
:root[data-cascade-look="studio"] .sidebar{border-right:1px solid var(--line)!important}
:root[data-cascade-look="studio"] .composer{border:1px solid var(--line)!important;box-shadow:0 1px 2px rgba(0,0,0,.04)!important;padding:12px 10px 8px 16px}
:root[data-cascade-look="studio"] .composer.focus{border-color:color-mix(in srgb,var(--text) 28%,var(--line))!important}
:root[data-cascade-look="studio"] .controls-row{padding:6px 0 0;gap:6px}
:root[data-cascade-look="studio"] .controls{display:flex;align-items:center;gap:2px;min-width:0;flex-wrap:nowrap}
:root[data-cascade-look="studio"] .controls .pill,:root[data-cascade-look="studio"] .cz-run .pill{height:30px;padding:0 9px;font-size:13px;font-weight:500;color:var(--text-2);border:0!important;background:transparent!important;box-shadow:none!important;border-radius:8px;gap:5px}
:root[data-cascade-look="studio"] .controls .pill.sq{width:30px;padding:0}
:root[data-cascade-look="studio"] :is(.controls,.cz-run) .pill svg{width:15px;height:15px}
:root[data-cascade-look="studio"] :is(.controls,.cz-run) .pill:hover{background:var(--hover)!important;color:var(--text)}
:root[data-cascade-look="studio"] :is(.controls,.cz-run) .pill:is(.is-active,[aria-pressed="true"]){color:var(--text);background:var(--active)!important}
.cz-sep{width:1px;height:16px;background:var(--line);margin:0 4px;flex:0 0 auto}
.cz-run{display:flex;align-items:center;gap:2px;flex:0 0 auto}
.cz-run .us-ctx{position:static;height:30px;padding:0 8px;border-radius:8px}
:root[data-cascade-look="studio"] .send{width:32px;height:32px;margin-left:4px}
.msg .avatar,.message .avatar{flex:0 0 auto;align-self:flex-start;height:auto;aspect-ratio:1}
</style>`);
function paintChrome() {
  const hub = $("#hubBtn");
  if (hub) {
    const plain = S.mode === "chat" && S.sub !== "Cowork";
    hub.hidden = plain;
    if (plain && hub.classList.contains("active")) hub.click();
  }
  const row = $(".controls-row"), left = row && row.querySelector(".controls");
  const right = row && row.lastElementChild !== left ? row.lastElementChild : null;
  if (!left || !right) return;
  let run = right.querySelector(".cz-run");
  if (!run) { run = document.createElement("div"); run.className = "cz-run"; right.prepend(run); }
  const attach = left.querySelector('[data-pop="attach"]');
  if (attach && !left.querySelector(".cz-sep")) attach.insertAdjacentHTML("afterend", '<span class="cz-sep"></span>');
  ["#thinkBtn", "#effortBtn", "#usCtx"].forEach(sel => { const el = $(sel); if (el && el.parentElement !== run) run.appendChild(el); });
}
const composer = $("#composer");
if (composer) new MutationObserver(() => { if (composer.querySelector(":scope > #usCtx")) paintChrome(); }).observe(composer, { childList: true });
paintChrome();

// ---------------------------------------------------------------- Save code blocks and artifacts as files
// Next to Copy, a code block in an answer and an open artifact get Save: the text goes to a file the user names, with
// the extension of its language (.py, .md, .html and so on).
const EXT = { python: "py", py: "py", javascript: "js", js: "js", jsx: "jsx", typescript: "ts", ts: "ts", tsx: "tsx", rust: "rs", go: "go", java: "java", kotlin: "kt", swift: "swift", c: "c", cpp: "cpp", "c++": "cpp", csharp: "cs", "c#": "cs", ruby: "rb", php: "php", lua: "lua", r: "r", sql: "sql", bash: "sh", sh: "sh", shell: "sh", zsh: "sh", powershell: "ps1", ps1: "ps1", bat: "bat", html: "html", css: "css", scss: "scss", json: "json", yaml: "yml", yml: "yml", toml: "toml", xml: "xml", svg: "svg", csv: "csv", markdown: "md", md: "md", mermaid: "mmd", tex: "tex", latex: "tex", dockerfile: "Dockerfile", text: "txt", txt: "txt" };
B.saveText = async (title, lang, content) => {
  const ext = EXT[String(lang || "text").toLowerCase()] || "txt";
  const base = String(title || "snippet").replace(/[^\p{L}\p{N} _-]+/gu, "").trim().slice(0, 60) || "snippet";
  const name = ext === "Dockerfile" ? "Dockerfile" : `${base}.${ext}`;
  try { if (await call("save_text", { name, content })) toast("Saved"); } catch (e) { fail(e); }
};
document.addEventListener("click", e => {
  const x = e.target.closest && e.target.closest("[data-dlcode]");
  if (!x) return;
  const card = x.closest(".code-card"), lang = (card.querySelector(".lang") || {}).textContent || "text";
  B.saveText("snippet", lang, card.querySelector("pre").textContent);
});
})();
