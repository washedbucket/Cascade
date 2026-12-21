// Small comforts from other desktop apps: keyboard shortcuts for the things people do all day,
// copying the last answer, and calm motion on dialogs and docked cards (off with Animations: Off or reduced motion).

(() => {
const B = window.CascadeBridge;
if (!B) return;

document.head.insertAdjacentHTML("beforeend", `<style>
@media (prefers-reduced-motion:no-preference){
  body:not(.no-motion) .overlay{animation:fadeIn .16s ease both}
  body:not(.no-motion) .overlay>section,body:not(.no-motion) .overlay>.modal{animation:cascadePop .24s cubic-bezier(.2,.9,.3,1.15) both}
  body:not(.no-motion) #workDock:not([hidden]),body:not(.no-motion) #projectChip:not([hidden]){animation:fadeUp .2s ease both}
  body:not(.no-motion) .chat-item{transition:background .15s ease,transform .15s ease}
  body:not(.no-motion) .chat-item:active{transform:scale(.985)}
  body:not(.no-motion) .btn,body:not(.no-motion) .icon-btn{transition:transform .12s ease,background .15s ease,border-color .15s ease}
  body:not(.no-motion) .btn:active,body:not(.no-motion) .icon-btn:active{transform:scale(.96)}
}
@keyframes cascadePop{from{opacity:0;transform:translateY(8px) scale(.97)}to{opacity:1;transform:none}}
.kbd{display:inline-block;min-width:20px;padding:1px 6px;border:1px solid var(--line);border-bottom-width:2px;border-radius:6px;font:11.5px var(--mono,monospace);text-align:center;color:var(--text-2)}
</style>`);

const syncMotion = () => document.body.classList.toggle("no-motion", !!(S.set && S.set.anim === "Off"));
syncMotion();
setInterval(syncMotion, 2000);

function lastAnswer() {
  const c = conv();
  const m = c && [...c.msgs].reverse().find(x => x.r === "assistant" && x.t);
  return m ? m.t : "";
}

const SHORTCUTS = [
  ["Ctrl/⌘ K", "New chat"],
  ["Ctrl/⌘ ,", "Settings"],
  ["Ctrl/⌘ Shift F", "Search conversations"],
  ["Ctrl/⌘ Shift P", "Projects"],
  ["Ctrl/⌘ Shift M", "Project memory"],
  ["Ctrl/⌘ Shift C", "Copy the last answer"],
  ["Ctrl/⌘ Shift Backspace", "Clear the composer"],
  ["Esc", "Stop the answer (while the composer is focused)"],
  ["Ctrl/⌘ /", "This list"]
];
B.shortcutList = SHORTCUTS;

function help() {
  if (typeof TABS === "object" && TABS.some(t => t[0] === "shortcuts")) { openSettings("shortcuts"); return; }
  openModal(`<section class="settings" role="dialog" aria-label="Keyboard shortcuts" style="width:480px"><div class="settings-main"><div class="settings-head"><h2>Keyboard shortcuts</h2><button class="icon-btn" data-close title="Close">${ic("x")}</button></div><div class="settings-body">${SHORTCUTS.map(([k, what]) => `<div class="flex" style="justify-content:space-between;padding:6px 0;border-bottom:1px solid var(--line-2)"><span>${esc(what)}</span><span>${k.split(" ").map(x => `<span class="kbd">${esc(x)}</span>`).join(" ")}</span></div>`).join("")}</div></div></section>`);
}

document.addEventListener("keydown", e => {
  const mod = e.ctrlKey || e.metaKey, k = e.key.toLowerCase();
  if (mod && e.shiftKey && k === "f") { e.preventDefault(); const s = $("#convSearch"); if (s) { s.focus(); s.select(); } }
  else if (mod && e.shiftKey && k === "p") { e.preventDefault(); const b = $("#projectsOpen"); if (b) b.click(); }
  else if (mod && e.shiftKey && k === "m") { e.preventDefault(); if (typeof runCommand === "function") runCommand("/memory"); }
  else if (mod && e.shiftKey && k === "c") {
    e.preventDefault();
    const text = lastAnswer();
    if (!text) { toast("No answer to copy yet"); return; }
    navigator.clipboard.writeText(text).then(() => toast("Last answer copied"), () => toast("Could not copy"));
  }
  else if (mod && e.shiftKey && e.key === "Backspace" && document.activeElement === input) { e.preventDefault(); input.value = ""; autoGrow(); }
  else if (mod && e.key === "/") { e.preventDefault(); help(); }
  else if (e.key === "Escape" && document.activeElement === input && S.typing && !document.querySelector(".overlay")) { e.preventDefault(); cancelTyping(true); }
});

B.shortcuts = help;
})();
matchMedia("(max-width:640px)").addEventListener("change", e => { const app = document.getElementById("app"), expand = document.getElementById("expandBtn"); if (e.matches && app && !app.classList.contains("collapsed")) { app.classList.add("collapsed"); if (expand) expand.hidden = false; } });
