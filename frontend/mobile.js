// Phones and tablets (the Android and iOS builds): no window buttons, the sidebar becomes a drawer that closes when a
// chat is picked or the page is tapped, controls get finger-sized, and the layout keeps clear of notches and the
// home bar. Features that need a desktop (separate browser windows, updates, background parts) are hidden.

(() => {
const phone = /Android|iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
if (!phone) return;
const root = document.documentElement;
root.classList.add("cascade-mobile");
const meta = document.querySelector('meta[name="viewport"]');
if (meta) meta.content = "width=device-width,initial-scale=1,viewport-fit=cover,interactive-widget=resizes-content";

const style = document.createElement("style");
style.textContent = `
.cascade-mobile body{padding:env(safe-area-inset-top) env(safe-area-inset-right) 0 env(safe-area-inset-left);overscroll-behavior:none;-webkit-tap-highlight-color:transparent}
.cascade-mobile .wf-controls,.cascade-mobile .wf-mac,.cascade-mobile .wf-left{display:none!important}
@media(max-width:759px){
.cascade-mobile .app:not(.collapsed) .sidebar{position:fixed;z-index:60;top:0;bottom:0;left:0;width:min(84vw,320px);flex-basis:auto;padding-top:calc(12px + env(safe-area-inset-top));box-shadow:0 0 40px rgba(0,0,0,.25)}
.cascade-mobile .app:not(.collapsed)::after{content:"";position:fixed;inset:0;z-index:55;background:rgba(0,0,0,.3)}
.cascade-mobile .file-panel,.cascade-mobile .settings{width:100vw!important;max-width:100vw;left:0;right:0}
}
.cascade-mobile #composerWrap{padding-bottom:calc(8px + env(safe-area-inset-bottom))}
.cascade-mobile button,.cascade-mobile .icon-btn{min-height:40px;min-width:40px}
.cascade-mobile input,.cascade-mobile textarea,.cascade-mobile select{font-size:16px}
.cascade-mobile [data-desktop-only]{display:none!important}
.cascade-mobile .topbar{display:flex!important;align-items:center;gap:8px}.cascade-mobile .topbar>.tb-switch{display:none!important}.cascade-mobile .topbar .top-left{min-width:0;flex:1 1 auto}.cascade-mobile .topbar .conv-title{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.cascade-mobile .topbar .top-actions{flex:0 0 auto}
`;
document.head.appendChild(style);

const app = document.getElementById("app"), expand = document.getElementById("expandBtn");
const narrow = () => matchMedia("(max-width:759px)").matches;
const close = () => { if (narrow() && app && !app.classList.contains("collapsed")) { app.classList.add("collapsed"); if (expand) expand.hidden = false; } };
close();
// Tapping outside the drawer (the dimmed page) or picking a chat closes it.
document.addEventListener("click", e => {
  if (!app || app.classList.contains("collapsed")) return;
  const side = app.querySelector(".sidebar");
  if (side && !side.contains(e.target) && !(expand && expand.contains(e.target))) close();
  else if (e.target.closest("#chatList [data-id], #chatList button, #newChat, [data-nav]")) setTimeout(close, 60);
}, true);
// A swipe from the left edge opens it, a swipe left closes it.
let touch = null;
document.addEventListener("touchstart", e => { const t = e.touches[0]; touch = { x: t.clientX, y: t.clientY }; }, { passive: true });
document.addEventListener("touchend", e => {
  if (!touch || !app) return;
  const t = e.changedTouches[0], dx = t.clientX - touch.x, dy = Math.abs(t.clientY - touch.y);
  if (dy < 60 && dx > 70 && touch.x < 28 && app.classList.contains("collapsed")) { app.classList.remove("collapsed"); if (expand) expand.hidden = true; }
  else if (dy < 60 && dx < -70) close();
  touch = null;
}, { passive: true });

// Commands whose windows or helpers only exist on a desktop.
//
// Tablets (760 px and wider) keep the sidebar docked beside the page and side panels at their own width; the overlay
// sidebar, the scrim, full width panels and auto-closing apply only below that.
const DESKTOP = ["/browse", "/update", "/components", "/tray"];
if (typeof COMMANDS !== "undefined" && Array.isArray(COMMANDS)) for (let i = COMMANDS.length - 1; i >= 0; i--) if (DESKTOP.includes(COMMANDS[i][0])) COMMANDS.splice(i, 1);
})();
