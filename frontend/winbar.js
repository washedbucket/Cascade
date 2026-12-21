// Sizes the child webview of a Cascade Browser window to the space below the title bar, on load and on resize.

(() => {
  const tauri = window.__TAURI__;
  if (!tauri) return;
  const label = tauri.window.getCurrentWindow().label.replace(/^frame-/, "");
  const fit = () => tauri.core.invoke("frame_fit", { label, width: innerWidth, height: innerHeight }).catch(() => {});
  addEventListener("resize", fit);
  fit();
})();
