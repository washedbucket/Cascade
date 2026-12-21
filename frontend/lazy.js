(() => {
const B = window.CascadeBridge;
if (!B) return;
// The 3D workspace, the artifact viewer and the media gallery are not needed for the first screen. They load in order
// once the window has painted and the browser is idle (or at the latest after a second and a half), then one render
// lets them catch up with the chat that is already open. B.loadLater() loads them at once when something needs them.
const LATER = ["meshes.js", "artifacts.js", "gallery.js"];
let started = null;
B.loadLater = () => started || (started = LATER.reduce((ready, src) => ready.then(() => new Promise(done => {
  const s = document.createElement("script");
  s.src = "./" + src;
  s.onload = s.onerror = done;
  document.body.appendChild(s);
})), Promise.resolve()).then(() => { try { window.renderAll(); } catch (_) {} }));
const idle = window.requestIdleCallback || (f => setTimeout(f, 200));
const schedule = () => idle(() => B.loadLater(), { timeout: 1500 });
if (document.readyState === "complete") schedule(); else addEventListener("load", schedule, { once: true });
})();
