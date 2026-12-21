// Put first in the page of every app shown inside Cascade. In an iframe it takes the window bridge of the Cascade page, prefixes the app's commands with its folder name and hides the app's own window frame. Opened on its own it does nothing.

(() => {
  if (window.parent === window || !window.parent.__TAURI__) return;
  const host = window.parent.__TAURI__;
  const app = location.pathname.split("/apps/")[1].split("/")[0];
  const invoke = (cmd, args, options) => host.core.invoke(cmd.startsWith("plugin:") ? cmd : `${app}/${cmd}`, args, options);
  window.__TAURI__ = { ...host, core: { ...host.core, invoke } };
  const style = document.createElement("style");
  style.textContent = ".winbar,.wf-controls,.wf-mac{display:none!important}";
  document.head.append(style);
  if (app === "scade" && window.parent.CascadeScade) addEventListener("DOMContentLoaded", () => {
    const pick = document.createElement("label");
    pick.textContent = "Open ~/.cascade/mcp-activity";
    pick.style.cssText = "position:fixed;right:16px;bottom:16px;padding:8px 12px;border:1px solid currentColor;border-radius:8px;cursor:pointer";
    const input = document.createElement("input");
    input.type = "file";
    input.webkitdirectory = true;
    input.hidden = true;
    input.onchange = () => window.parent.CascadeScade.load(input.files);
    pick.append(input);
    document.body.append(pick);
  });
})();
