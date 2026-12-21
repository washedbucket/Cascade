// The window's title bar, in the layout of a desktop app: the sidebar's top row holds the sidebar button, back
// and forward, and the chat/code switch; the main area's top row holds the chat's title on the left and the browser,
// terminal and files buttons beside the window buttons on the right. Both rows sit on one line and drag the window.
// Where the window buttons go follows the system: on the right on Windows, traffic lights on the left on macOS, and on
// Linux the side the desktop is set to. The browser build has no window buttons.

(() => {
const T = window.__TAURI__;
const win = T && T.window && T.window.getCurrentWindow && T.window.getCurrentWindow();
const B = window.CascadeBridge;
const $ = (s, r = document) => r.querySelector(s);
// The app state is a top-level `const S` in the page script: shared by name, not a property of window.
const state = () => (typeof S === "undefined" ? null : S);
const svg = (d, size = 16, w = 1.6) => `<svg viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
const ICON = {
  side: svg('<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16"/>'),
  back: svg('<path d="M15 6l-6 6 6 6"/>'),
  fwd: svg('<path d="M9 6l6 6-6 6"/>'),
  chat: svg('<path d="M4 18.5V7a3 3 0 0 1 3-3h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H8z"/>'),
  code: svg('<path d="M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14"/>'),
  term: svg('<path d="M5 7l5 5-5 5M12 18h7"/>'),
  search: svg('<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/>'),
};
const wsvg = d => `<svg viewBox="0 0 12 12" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.1">${d}</svg>`;
const WIN = {
  min: wsvg('<path d="M2 6.5h8"/>'),
  max: wsvg('<rect x="2.5" y="2.5" width="7" height="7" rx="1"/>'),
  restore: wsvg('<rect x="2.5" y="4" width="5.5" height="5.5" rx="1"/><path d="M4.5 4V3a.5.5 0 0 1 .5-.5h4a.5.5 0 0 1 .5.5v4a.5.5 0 0 1-.5.5H8"/>'),
  close: wsvg('<path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/>'),
};
document.head.insertAdjacentHTML("beforeend", `<style>
.sidebar .brand{gap:2px!important;padding:0 8px!important}
.sidebar .brand > :not(.tb-group){display:none!important}
.tb-group{display:flex;align-items:center;gap:2px;flex:1;min-width:0;height:100%}
.top-left .tb-group{flex:0 0 auto;margin-right:10px;padding-right:10px;border-right:1px solid var(--line)}
.tb-group .tb-sp{flex:1;min-width:8px;align-self:stretch}
.tb-btn{width:30px;height:30px;border-radius:8px;display:grid;place-items:center;border:0;background:none;color:var(--text-2);cursor:default;flex:0 0 auto}
.tb-btn:hover:not(:disabled){background:var(--hover);color:var(--text)}
.tb-btn:disabled{opacity:.35}
#modeToggle{display:none!important}
.topbar>.tb-switch{position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);-webkit-app-region:no-drag;app-region:no-drag}
.tb-switch{display:flex;gap:2px;padding:2px;border-radius:10px;background:var(--hover);width:200px}
.tb-switch button{flex:1;height:28px;border-radius:8px;border:0;background:none;color:var(--text-2);font-size:13px;font-weight:550;cursor:default}
.tb-switch button.on{background:var(--panel,var(--bg));color:var(--text);box-shadow:0 1px 2px rgba(0,0,0,.12)}
#expandBtn{display:none!important}
.composer .controls-row{flex-wrap:wrap;row-gap:4px}
.composer .controls-row>*{flex:0 0 auto;max-width:100%}
.composer .controls-row>:last-child{margin-left:auto}
.hm-head{flex-wrap:wrap;row-gap:6px}
.composer .controls .pill{white-space:nowrap;flex:0 0 auto}
.hero h1{max-width:100%;padding:0 16px;flex-wrap:wrap;justify-content:center;text-align:center}
@media(max-width:760px){.app:not(.collapsed) .sidebar{position:absolute;z-index:50;height:100%;box-shadow:0 0 0 100vmax rgba(0,0,0,.5)}.top-left .tb-group [data-tb="back"],.top-left .tb-group [data-tb="fwd"]{display:none}.topbar>.tb-switch{width:150px}}
.wf-controls{display:flex;align-items:center;gap:2px;height:32px;margin-left:6px;padding-left:8px;position:relative}
.wf-controls::before{content:"";position:absolute;left:0;top:8px;bottom:8px;width:1px;background:var(--line)}
.wf-controls button{width:34px;height:32px;border-radius:8px;display:grid;place-items:center;border:0;background:none;color:var(--text-2);cursor:default;transition:background .12s,color .12s}
.wf-controls button:hover{background:var(--hover);color:var(--text)}
.wf-controls button.wf-close:hover{background:#e81123;color:#fff}
.wf-left{display:flex;align-items:center;gap:2px;margin-right:6px}
.wf-left button{width:28px;height:28px;border-radius:50%;display:grid;place-items:center;border:0;background:none;color:var(--text-2);cursor:default}
.wf-left button:hover{background:var(--hover);color:var(--text)}
.wf-mac{width:70px;flex:none}
.top-actions{margin-right:-6px}
.p-card,.st-card,.art-card,.hm,.composer{border-radius:20px!important}
.btn,.p-input,.st-in,select.p-input{border-radius:11px}
.btn.sm{border-radius:9px}
.modal,.dialog,.settings,.fmenu-like,.apps-pop{border-radius:18px!important}
.page-head{margin-bottom:22px}
.p-sec{margin-top:22px;margin-bottom:8px}
.topbar{position:relative}
/* Side panels dock to the window's right edge like the sidebar on the left, instead of floating as cards. */
.content > aside.file-panel{margin:0!important;border:0!important;border-left:1px solid var(--line-2)!important;border-radius:0!important;box-shadow:none!important;backdrop-filter:none!important;-webkit-backdrop-filter:none!important;background:var(--side-bg,var(--panel))!important;animation:dockIn .18s ease}
@keyframes dockIn{from{opacity:0;transform:translateX(12px)}to{opacity:1;transform:none}}
#meshBtn{display:none!important}
.skel{display:grid;gap:10px;padding:14px 0}.skel i{display:block;height:46px;border-radius:12px;background:linear-gradient(90deg,var(--hover) 0,var(--line) 50%,var(--hover) 100%);background-size:200% 100%;animation:skel 1.2s ease-in-out infinite}.skel i:nth-child(2){width:86%}.skel i:nth-child(3){width:64%}
@keyframes skel{from{background-position:200% 0}to{background-position:-200% 0}}
@media (prefers-reduced-motion:reduce){.skel i{animation:none}}
/* One menu look everywhere: the theme's panel and hairline, a neutral shadow, no tinted glass or glowing rim. */
.fmenu,.fmenu-like,.apps-pop,.fpal,.st-morepop{background:var(--panel)!important;backdrop-filter:none!important;-webkit-backdrop-filter:none!important;border:1px solid var(--line)!important;box-shadow:0 12px 32px rgba(0,0,0,.24)!important}
.fmenu{max-height:min(420px,70vh);border-radius:14px!important;padding:6px;min-width:200px}
.fopt{min-height:34px;padding:0 10px;border-radius:9px;font-size:13px;color:var(--text)}.fopt small{font-size:12px}.fhead{font-size:12px;text-transform:none;letter-spacing:0}
.ob,#projectChip,#modelBtn.pill{background:transparent!important;border-color:transparent!important;box-shadow:none!important}
.ob{height:28px;font-size:12.5px;border-radius:9px}.ob.ws{font-family:inherit;font-size:12.5px}
.ob:hover,.ob.open,#projectChip:hover,#projectChip.open,#modelBtn.pill:hover,#modelBtn.pill.open{background:var(--hover)!important}
:focus-visible{outline:2px solid color-mix(in srgb,var(--text) 45%,transparent);outline-offset:1px}
select{appearance:none;-webkit-appearance:none;background-image:url("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='12' height='12' viewBox='0 0 24 24' fill='none' stroke='gray' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'><path d='M6 9l6 6 6-6'/></svg>");background-repeat:no-repeat;background-position:right 10px center;padding-right:28px!important}
#termPanel{width:min(640px,48vw);flex:0 0 auto}
#termPanel .term-host{flex:1;min-height:0;padding:6px 0 0 10px;background:var(--side-bg,var(--panel))}
#termPanel .term-tabs{display:flex;align-items:center;gap:4px;padding:6px 8px;border-bottom:1px solid var(--line-2)}
#termPanel .term-tabs b{font-size:12.5px;font-weight:500;color:var(--text-2);flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;padding-left:4px}
</style>`);

const sidebar = $(".sidebar"), brand = $(".sidebar .brand"), bar = $(".topbar"), actions = $(".top-actions"), topLeft = $(".top-left");
const app = $("#app");
if (!brand || !bar || !actions || !topLeft) return;

// ---------------------------------------------------------------- left group: sidebar, back, forward, chat/code
const group = document.createElement("div");
group.className = "tb-group";
group.innerHTML = `<button class="tb-btn" data-tb="side" title="Hide sidebar">${ICON.side}</button>
<button class="tb-btn" data-tb="back" title="Back" disabled>${ICON.back}</button>
<button class="tb-btn" data-tb="fwd" title="Forward" disabled>${ICON.fwd}</button>
<span class="tb-sp" data-tauri-drag-region></span>`;
brand.appendChild(group);
const modes = document.createElement("div");
modes.className = "tb-switch"; modes.setAttribute("role", "tablist");
modes.innerHTML = `<button data-mode-tab="chat">Chat</button><button data-mode-tab="work">Work</button>`;
bar.appendChild(modes);

const collapsed = () => app && app.classList.contains("collapsed");
function place() {
  // With the sidebar hidden, the group moves to the start of the main bar so its buttons stay where the eye expects.
  const home = collapsed() ? topLeft : brand;
  if (group.parentElement !== home) home.prepend(group);
  const side = group.querySelector('[data-tb="side"]');
  side.title = collapsed() ? "Show sidebar" : "Hide sidebar";
}
if (app) new MutationObserver(place).observe(app, { attributes: true, attributeFilter: ["class"] });
// A narrow window hides the sidebar; widening it again brings it back. Picking something in it closes it there.
const narrow = matchMedia("(max-width: 760px)");
let autoHidden = false;
function adapt() {
  if (!app) return;
  if (narrow.matches && !collapsed()) { app.classList.add("collapsed"); autoHidden = true; }
  else if (!narrow.matches && autoHidden) { app.classList.remove("collapsed"); autoHidden = false; }
}
narrow.addEventListener("change", adapt);
adapt();
const side_ = $(".sidebar");
if (side_) side_.addEventListener("click", e => { if (narrow.matches && e.target.closest(".chat-item[data-id],[data-nav],#newChat") && !e.target.closest("[data-more],[data-del]")) app.classList.add("collapsed"); });
place();

// Search moves from the brand row into the list under New, as in the reference layout.
const searchBtn = $("#sbSearchBtn"), nav = $("#sbNav"), newChat = $("#newChat");
if (searchBtn && nav && newChat && !$("#tbSearch")) {
  const item = document.createElement("button");
  item.className = "sb-item"; item.id = "tbSearch";
  // The same icon set and size as the other sidebar items, so the row lines up with them.
  item.innerHTML = `${B && B.shell ? B.shell.ti("tSearch") : ICON.search}<span>Search</span>`;
  item.onclick = () => searchBtn.click();
  newChat.after(item);
}

// Back and forward step through the places visited in this window: pages, chats and new-chat screens.
const V = () => (B && B.shell && B.shell.view) || {};
const place_ = () => { const st = state(); return { page: V().page || null, arg: V().arg || null, mode: st ? st.mode : "chat", active: st ? st.active : null }; };
const same = (a, b) => a && b && a.page === b.page && a.arg === b.arg && a.mode === b.mode && a.active === b.active;
const past = [place_()], ahead = [];
let moving = false;
function note() {
  if (moving) return;
  const now = place_();
  if (same(now, past[past.length - 1])) return;
  past.push(now); ahead.length = 0;
  if (past.length > 100) past.shift();
  paint();
}
function go(to) {
  moving = true;
  try {
    if (to.page && B && B.openPage) B.openPage(to.page, to.arg);
    else {
      if (B && B.closePage) B.closePage();
      const st = state();
      if (st) {
        if (st.mode !== to.mode && typeof setMode === "function") setMode(to.mode, () => { st.active = to.active; });
        else { st.active = to.active; if (typeof renderAll === "function") renderAll(); }
      }
    }
  } finally { setTimeout(() => { moving = false; paint(); }, 260); }
}
function paint() {
  group.querySelector('[data-tb="back"]').disabled = past.length < 2;
  group.querySelector('[data-tb="fwd"]').disabled = !ahead.length;
  const st = state(), work = !!st && (st.mode === "code" || st.sub === "Cowork");
  modes.querySelector('[data-mode-tab="chat"]').classList.toggle("on", !work);
  modes.querySelector('[data-mode-tab="work"]').classList.toggle("on", work);
}
if (typeof window.renderAll === "function") {
  const render = window.renderAll;
  window.renderAll = function () { const out = render.apply(this, arguments); note(); paint(); return out; };
}
// The sidebar opens pages through the shell's own function, so a page change is noticed on the page element and the
// title instead of by wrapping it.
let queued = false;
const later = () => { if (!queued) { queued = true; queueMicrotask(() => { queued = false; note(); paint(); }); } };
const pageEl = B && B.shell && B.shell.pageEl, title = $("#convTitle");
if (pageEl) new MutationObserver(later).observe(pageEl, { attributes: true, attributeFilter: ["hidden"] });
if (title) new MutationObserver(later).observe(title, { childList: true, characterData: true, subtree: true });
paint();

modes.addEventListener("click", e => {
  const b = e.target.closest("[data-mode-tab]"), st = state();
  if (!b || !st) return;
  const sub = b.dataset.modeTab === "work" ? "Cowork" : "Chat";
  if (B && B.closePage) B.closePage();
  const apply = () => { st.sub = sub; renderAll(); };
  if (st.mode !== "chat") setMode("chat", apply); else apply();
});
group.addEventListener("click", e => {
  const b = e.target.closest("[data-tb]");
  if (!b || b.disabled) return;
  const what = b.dataset.tb;
  if (what === "side") { const btn = collapsed() ? $("#expandBtn") : $("#collapseBtn"); if (btn) btn.click(); }
  else if (what === "back" && past.length > 1) { ahead.push(past.pop()); go(past[past.length - 1]); }
  else if (what === "fwd" && ahead.length) { const to = ahead.pop(); past.push(to); go(to); }
  paint();
});

// ---------------------------------------------------------------- selects
// A <select> opens Cascade's own menu instead of the system's drop-down list, so lists look like the rest of the app.
// Keyboard use (arrows, typing) still goes to the native control.
document.addEventListener("mousedown", e => {
  const sel = e.target.closest && e.target.closest("select");
  if (!sel || sel.multiple || sel.size > 1 || sel.disabled || e.button !== 0 || typeof popMenu !== "function") return;
  e.preventDefault();
  sel.focus();
  const items = [];
  const add = o => items.push({ label: o.textContent.trim(), selected: o.selected, onClick: () => { if (sel.value === o.value) return; sel.value = o.value; sel.dispatchEvent(new Event("input", { bubbles: true })); sel.dispatchEvent(new Event("change", { bubbles: true })); } });
  for (const child of sel.children) {
    if (child.tagName === "OPTGROUP") { items.push({ header: child.label }); [...child.children].filter(o => !o.disabled).forEach(add); }
    else if (!child.disabled) add(child);
  }
  popMenu(sel, items, { minW: sel.offsetWidth });
}, true);

// ---------------------------------------------------------------- right group: browser, terminal, files
const webBtn = $("#webBtn"), hubBtn = $("#hubBtn"), filesBtn = $("#filesBtn");
const termBtn = document.createElement("button");
termBtn.className = "icon-btn"; termBtn.id = "termBtn"; termBtn.title = "Terminal"; termBtn.innerHTML = ICON.term;
// Cascade's own terminal (cascade-term, the IDE's VT100/xterm emulator) on a real pseudo-terminal, docked on the right.
const content = $(".content");
if (content) content.insertAdjacentHTML("beforeend", `<aside class="file-panel" id="termPanel" hidden><div class="term-tabs"><b id="termTitle">Terminal</b><button class="icon-btn" id="termNew" title="Restart the shell">${svg('<path d="M12 5v14M5 12h14"/>', 15)}</button><button class="icon-btn" id="termClose" title="Close">${svg('<path d="M6 6l12 12M18 6L6 18"/>', 15)}</button></div><div class="term-host" id="termHost"></div></aside>`);
const TM = { term: null, fit: null, id: null, mod: null };
async function startShell() {
  const host = $("#termHost");
  if (!TM.mod) TM.mod = await import("./cascade-term.js");
  if (TM.id != null) B.call("pty_close", { id: TM.id }).catch(() => {});
  host.innerHTML = "";
  const cs = getComputedStyle(document.documentElement), v = n => cs.getPropertyValue(n).trim();
  TM.term = new TM.mod.Terminal({ fontFamily: "Cascade Mono, Consolas, monospace", fontSize: 12.5, cursorBlink: true, scrollback: 10000, theme: { background: v("--side-bg") || v("--panel"), foreground: v("--text"), cursor: v("--text"), selectionBackground: v("--sel") || "rgba(128,128,128,.3)" } });
  TM.fit = new TM.mod.FitAddon();
  TM.term.loadAddon(TM.fit);
  TM.term.open(host);
  TM.fit.fit();
  try {
    const info = await B.call("pty_open", { cols: TM.term.cols, rows: TM.term.rows, cwd: null });
    TM.id = info.id;
    $("#termTitle").textContent = info.cwd;
  } catch (e) { TM.term.write("Could not start a shell: " + e); return; }
  TM.term.onData(data => TM.id != null && B.call("pty_write", { id: TM.id, data }).catch(() => {}));
  TM.term.focus();
}
if (T && T.event) T.event.listen("cascade://pty", ({ payload: p }) => {
  if (p.id !== TM.id || !TM.term) return;
  if (p.data) TM.term.write(p.data);
  if (p.exited) { TM.id = null; TM.term.write("\r\n\x1b[2m[process exited, press + for a new shell]\x1b[0m\r\n"); }
});
new ResizeObserver(() => {
  if (!TM.term || $("#termPanel").hidden) return;
  TM.fit.fit();
  if (TM.id != null) B.call("pty_resize", { id: TM.id, cols: TM.term.cols, rows: TM.term.rows }).catch(() => {});
}).observe($("#termHost"));
function showTerm(open) {
  const panel = $("#termPanel");
  if (open) {
    document.querySelectorAll(".content > aside.file-panel").forEach(p => { if (p !== panel) p.hidden = true; });
    document.querySelectorAll(".top-actions .icon-btn").forEach(b => b.classList.toggle("active", b === termBtn));
  } else termBtn.classList.remove("active");
  panel.hidden = !open;
  if (open && !TM.term) startShell().catch(B.fail); else if (open) TM.term.focus();
}
termBtn.onclick = () => showTerm($("#termPanel").hidden);
$("#termClose").onclick = () => showTerm(false);
$("#termNew").onclick = () => startShell().catch(B.fail);
actions.addEventListener("click", e => { const b = e.target.closest(".icon-btn"); if (b && b !== termBtn && !$("#termPanel").hidden) showTerm(false); });
// The browser, the terminal and the files sit last, next to the window buttons.
[webBtn, termBtn, hubBtn, filesBtn].forEach(b => { if (b) actions.appendChild(b); });

// ---------------------------------------------------------------- window buttons
if (!win) return;
const drag = el => el && el.setAttribute("data-tauri-drag-region", "");
[bar, topLeft, actions, brand, $(".top-center")].forEach(drag);

function rightButtons() {
  actions.insertAdjacentHTML("beforeend", `<div class="wf-controls"><button class="wf-min" title="Minimize">${WIN.min}</button><button class="wf-max" title="Maximize">${WIN.max}</button><button class="wf-close" title="Close">${WIN.close}</button></div>`);
  return actions.querySelector(".wf-controls");
}
function leftButtons(mac) {
  const box = document.createElement("div");
  // macOS orders them close, minimize, zoom; GNOME's left layout uses the same order.
  box.className = mac ? "wf-mac" : "wf-left";
  if (!mac) box.innerHTML = `<button class="wf-close" title="Close">${WIN.close}</button><button class="wf-min" title="Minimize">${WIN.min}</button><button class="wf-max" title="Maximize">${WIN.max}</button>`;
  group.prepend(box);
  return box;
}
function wire(box, mac) {
  if (mac) return;
  box.querySelector(".wf-min").onclick = () => win.minimize();
  box.querySelector(".wf-max").onclick = () => win.toggleMaximize();
  box.querySelector(".wf-close").onclick = () => win.close();
  const paintMax = async () => {
    let max = false;
    try { max = await win.isMaximized(); } catch {}
    const b = box.querySelector(".wf-max");
    b.innerHTML = max ? WIN.restore : WIN.max;
    b.title = max ? "Restore" : "Maximize";
  };
  paintMax();
  win.onResized && win.onResized(paintMax);
}
const guess = /Mac/.test(navigator.platform || navigator.userAgent) ? "macos" : /Win/.test(navigator.platform || navigator.userAgent) ? "windows" : "linux";
function build(os, side) {
  document.querySelectorAll(".wf-controls,.wf-mac,.wf-left").forEach(e => e.remove());
  const mac = os === "macos";
  const box = mac || side === "left" ? leftButtons(mac) : rightButtons();
  wire(box, mac);
  document.documentElement.dataset.wfSide = mac || side === "left" ? "left" : "right";
}
build(guess, guess === "macos" ? "left" : "right");
// Linux follows the desktop's own setting, which only the backend can read.
if (guess === "linux" && B) B.call("window_buttons").then(w => { if (w && w.side === "left") build(w.os, w.side); }).catch(() => {});
})();
