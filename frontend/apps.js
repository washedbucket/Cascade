// Adds Git, MiniS and Scade to the sidebar and opens them, the IDE and Studio as frames over the main area. A frame is created on first use and kept, so its state survives switching. Choosing anything else in the sidebar hides the frames. Builds without the app folders (web, mobile) keep the old behaviour.
//
// Phones skip these buttons: the embedded apps run only in the desktop build.

(() => {
  if (!window.__TAURI__ || (!window.CascadeWeb && /Android|iPhone|iPad|iPod/.test(navigator.userAgent))) return;
  const nav = document.querySelector("#sbNav");
  const main = document.querySelector("main.main");
  if (!nav || !main) return;
  const web = !!window.CascadeWeb;
  const APPS = { ide: "Cascade IDE", editor: "Cascade Studio", app_git: "Git", app_minis: "MiniS", app_scade: "Scade" };
  const FOLDER = { ide: web ? "ide" : "apps/ide", editor: web ? "studio" : "apps/studio", app_git: "apps/git", app_minis: "apps/minis", app_scade: "apps/scade" };
  const ICON = {
    app_git: '<path d="M6 3v12"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>',
    app_minis: '<path d="M22 7.7c0-.6-.4-1.2-.8-1.5l-6.3-3.9a1.7 1.7 0 0 0-1.7 0l-10.3 6c-.5.3-.9.9-.9 1.5v6.6c0 .5.4 1.2.8 1.5l6.3 3.9a1.7 1.7 0 0 0 1.7 0l10.3-6c.5-.3.9-1 .9-1.5zM10 22v-8L2.1 9.1M10 14l11.9-6.9M14 19.8v-8.1M18 17.5V9.4"/>',
    app_scade: '<circle cx="12" cy="4.5" r="2.5"/><circle cx="4.5" cy="12" r="2.5"/><circle cx="19.5" cy="12" r="2.5"/><circle cx="12" cy="19.5" r="2.5"/><path d="m10.2 6.3-3.9 3.9M7 12h10M13.8 17.7l3.9-3.9"/>',
  };
  const style = document.createElement("style");
  style.textContent = "main.main{position:relative}.app-frame{position:absolute;inset:0;width:100%;height:100%;border:0;background:var(--bg,#000);z-index:30}.app-frame[hidden]{display:none!important}@media(max-width:759px){.app-frame{inset:56px 0 0 0;height:calc(100% - 56px)}}";
  document.head.append(style);
  const frames = {};
  let ready = false;
  const hide = () => { Object.values(frames).forEach((f) => { f.hidden = true; }); };
  const show = (id) => {
    window.CascadeBridge?.closePage?.();
    const shell = document.getElementById("app");
    if (shell && matchMedia("(max-width:759px)").matches && !shell.classList.contains("collapsed")) { shell.classList.add("collapsed"); document.getElementById("expandBtn")?.removeAttribute("hidden"); }
    hide();
    nav.querySelectorAll("[data-nav]").forEach((b) => b.classList.toggle("active", b.dataset.nav === id));
    if (!frames[id]) {
      const frame = document.createElement("iframe");
      frame.className = "app-frame";
      frame.title = APPS[id];
      frame.src = `${FOLDER[id]}/index.html`;
      if (web) frame.addEventListener("load", () => { try { const d = frame.contentDocument, st = d.createElement("style"); st.textContent = ".winbar,.wf-controls,.wf-mac,.window-controls{display:none!important}"; d.head.append(st); } catch (_) {} });
      main.append(frame);
      frames[id] = frame;
    }
    frames[id].hidden = false;
    frames[id].focus();
    nav.querySelectorAll("[data-nav]").forEach((b) => b.classList.toggle("active", b.dataset.nav === id));
  };
  fetch("apps/scade/index.html").then((r) => {
    ready = r.ok;
    if (!ready) return;
    const after = nav.querySelector('[data-nav="ide"]');
    for (const id of web ? ["app_scade", "app_git"] : ["app_scade", "app_minis", "app_git"]) {
      const b = document.createElement("button");
      b.className = "sb-item";
      b.dataset.nav = id;
      b.innerHTML = `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${ICON[id]}</svg><span>${APPS[id]}</span>`;
      if (after) after.after(b); else nav.append(b);
    }
  }).catch(() => {});
  window.addEventListener("click", (e) => {
    const item = e.target.closest?.("[data-nav]");
    if (ready && item && APPS[item.dataset.nav]) {
      e.preventDefault();
      e.stopImmediatePropagation();
      show(item.dataset.nav);
    } else if (e.target.closest?.(".sidebar, .sb, aside.sidebar")) hide();
  }, true);
})();
