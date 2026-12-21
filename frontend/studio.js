// Studio: an Unsloth Studio-style workspace on top of Cascade's shell.
// Sidebar: New chat, Model hub, Library, Train, Code and a More menu with the rest of Cascade; Projects-style sections and
// Recents below. The top bar picks the model; a Run settings panel holds the preset, system prompt and sampling.
// Pages use Cascade's own commands: Hugging Face and models already on disk (any folder), every chat and artifact,
// side-by-side model battles, LoRA training with live charts, documents to datasets, and export to GGUF or safetensors.

(() => {
const B = window.CascadeBridge;
if (!B || !B.shell) return;
const { call, fail } = B;
const { pages: PAGES, pageEl, view: V, nav, mem } = B.shell;
const head = (t, l, r) => B.shell.head(t, l, r);

const IC = {
  arena: "<path d=\"M5 19 L19 5 M14.5 5 L19 5 L19 9.5 M5 5 L19 19 M14.5 19 L19 19 L19 14.5\"/>",
  cube: "<path d=\"M12 3.500l7.800 4.300v8.400L12 20.500l-7.800-4.300V7.800z M4.200 7.800L12 12.100l7.800-4.300 M12 12.1 L12 20.5\"/>",
  train: "<path d=\"M3.5 12 L7.5 12 L10.5 19.5 L14 5 L16.5 12 L20.5 12\"/>",
  data: "<path d=\"M4.500 6.200c0-1.500 3.400-2.700 7.500-2.700s7.500 1.200 7.500 2.700-3.400 2.700-7.500 2.700-7.500-1.200-7.500-2.700z M4.500 6.200v11.600c0 1.500 3.400 2.700 7.500 2.700s7.500-1.200 7.500-2.700V6.200\"/>",
  export: "<path d=\"M12 14.5 L12 4 M8 8 L12 4 L16 8 M5 13v5.500a1.500 1.500 0 0 0 1.500 1.500h11a1.500 1.500 0 0 0 1.500-1.500V13\"/>",
  folder: "<path d=\"M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2.2h7.4a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z\"/>",
  file: "<path d=\"M14 3.5H7.5a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V8z M14 3.5 L14 8 L18.5 8\"/>",
  x: "<path d=\"M6 6 L18 18 M18 6 L6 18\"/>",
  chat: "<path d=\"M5.500 5h13a2 2 0 0 1 2 2v8.200a2 2 0 0 1-2 2h-7L7 20.500v-3.300H5.500a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z\"/>",
  bubble: "<path d=\"M5.5 5h13a2 2 0 0 1 2 2v8.2a2 2 0 0 1-2 2h-7L7 20.5v-3.3H5.5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z\"/>",
  edit: "<path d=\"M4.500 19.500h4L19 9a2.600 2.600 0 0 0-4-4L4.500 15.500z M13 7 L17 11\"/>",
  apps: "<path d=\"M4.2 7a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0 -5.6 0 M14.2 7a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0 -5.6 0 M4.2 17a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0 -5.6 0 M14.2 17a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0 -5.6 0\"/>",
  books: "<path d=\"M5.5 4h1.5a1 1 0 0 1 1 1v14a1 1 0 0 1 -1 1h-1.5a1 1 0 0 1 -1 -1v-14a1 1 0 0 1 1 -1z M11 4h1.5a1 1 0 0 1 1 1v14a1 1 0 0 1 -1 1h-1.5a1 1 0 0 1 -1 -1v-14a1 1 0 0 1 1 -1z M15.500 6.500l3.300-1 3 13-3.300 1z\"/>",
  flask: "<path d=\"M9.5 4 L14.5 4 M10.5 4 L10.5 10 M13.5 4 L13.5 10 M10.500 10L5.200 18a1.700 1.700 0 0 0 1.400 2.500h10.800A1.700 1.700 0 0 0 18.800 18L13.500 10 M8 15 L16 15\"/>",
  code: "<path d=\"M8.5 7.5 L4 12 L8.5 16.5 M15.5 7.5 L20 12 L15.5 16.5 M13.2 5.5 L10.8 18.5\"/>",
  dots: "<path d=\"M6 12h.01 M12 12h.01 M18 12h.01\"/>",
  chev: "<path d=\"M6.5 9.5 L12 15 L17.5 9.5\"/>",
  side: "<path d=\"M6 4.5h12a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M9.5 4.5 L9.5 19.5\"/>",
  heart: "<path d=\"M12 19.500s-7.500-4.500-7.500-10A4.200 4.200 0 0 1 12 7.300a4.200 4.200 0 0 1 7.500 2.200c0 5.500-7.500 10-7.500 10z\"/>",
  download: "<path d=\"M12 4.5 L12 15.5 M7.5 11 L12 15.5 L16.5 11 M4.5 15.5v2.5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.5\"/>",
  search: "<path d=\"M4 10.5a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0 -13 0 M15.3 15.3 L20 20\"/>",
  grid: "<path d=\"M5.5 4h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1 -1.5 1.5h-3.5a1.5 1.5 0 0 1 -1.5 -1.5v-3.5a1.5 1.5 0 0 1 1.5 -1.5z M15 4h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1 -1.5 1.5h-3.5a1.5 1.5 0 0 1 -1.5 -1.5v-3.5a1.5 1.5 0 0 1 1.5 -1.5z M5.5 13.5h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1 -1.5 1.5h-3.5a1.5 1.5 0 0 1 -1.5 -1.5v-3.5a1.5 1.5 0 0 1 1.5 -1.5z M15 13.5h3.5a1.5 1.5 0 0 1 1.5 1.5v3.5a1.5 1.5 0 0 1 -1.5 1.5h-3.5a1.5 1.5 0 0 1 -1.5 -1.5v-3.5a1.5 1.5 0 0 1 1.5 -1.5z\"/>",
  list: "<path d=\"M8.5 7 L20 7 M8.5 12 L20 12 M8.5 17 L20 17 M4.5 7h.01 M4.5 12h.01 M4.5 17h.01\"/>",
  sort: "<path d=\"M7 5 L7 19 M4 8 L7 5 L10 8 M17 19 L17 5 M14 16 L17 19 L20 16\"/>",
  cpu: "<path d=\"M8.5 6.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1 -2 2h-7a2 2 0 0 1 -2 -2v-7a2 2 0 0 1 2 -2z M10.5 9.5h3a1 1 0 0 1 1 1v3a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1z M9.5 3.5 L9.5 6.5 M14.5 3.5 L14.5 6.5 M9.5 17.5 L9.5 20.5 M14.5 17.5 L14.5 20.5 M3.5 9.5 L6.5 9.5 M3.5 14.5 L6.5 14.5 M17.5 9.5 L20.5 9.5 M17.5 14.5 L20.5 14.5\"/>",
  ram: "<path d=\"M4.5 8h15a1.5 1.5 0 0 1 1.5 1.5v5a1.5 1.5 0 0 1 -1.5 1.5h-15a1.5 1.5 0 0 1 -1.5 -1.5v-5a1.5 1.5 0 0 1 1.5 -1.5z M6.5 16 L6.5 18.5 M10 16 L10 18.5 M14 16 L14 18.5 M17.5 16 L17.5 18.5 M7 11 L7 13 M12 11 L12 13 M17 11 L17 13\"/>",
  gpu: "<path d=\"M5 6.5h14a2 2 0 0 1 2 2v6a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-6a2 2 0 0 1 2 -2z M6.2 11.5a2.8 2.8 0 1 0 5.6 0a2.8 2.8 0 1 0 -5.6 0 M14.5 9.5 L18 9.5 M14.5 13.5 L18 13.5 M6 16.5 L6 19\"/>",
  cal: "<path d=\"M6 5.5h12a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M3.5 10 L20.5 10 M8 3.5 L8 7 M16 3.5 L16 7\"/>",
  link: "<path d=\"M10.200 13.800a3.600 3.600 0 0 0 5.100 0l3-3a3.600 3.600 0 0 0-5.100-5.100l-.9.9 M13.800 10.200a3.600 3.600 0 0 0-5.100 0l-3 3a3.600 3.600 0 0 0 5.100 5.100l.9-.9\"/>",
  refresh: "<path d=\"M19.5 12a7.5 7.5 0 0 1-13 5.1 M6.5 17.1 L6.5 13.2 M6.5 17.1 L10.4 17.1 M4.5 12a7.5 7.5 0 0 1 13-5.1 M17.5 6.9 L17.5 10.8 M17.5 6.9 L13.6 6.9\"/>",
  pin: "<path d=\"M9 4.500h6l-.8 5 3.300 3.500v1.500h-12V13l3.300-3.500z M12 15 L12 20.5\"/>",
  plus: "<path d=\"M12 5 L12 19 M5 12 L19 12\"/>",
  check: "<path d=\"M5 12.5 L10 17.5 L19 7.5\"/>",
  shape: "<path d=\"M12 4l5 9H7z M13.5 17a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0 -7 0 M5.7 14.5h3.6a1.2 1.2 0 0 1 1.2 1.2v3.6a1.2 1.2 0 0 1 -1.2 1.2h-3.6a1.2 1.2 0 0 1 -1.2 -1.2v-3.6a1.2 1.2 0 0 1 1.2 -1.2z\"/>",
};
const ico = (n, s = 18) => `<svg class="ti" width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">${IC[n] || ""}</svg>`;
const GB = n => n == null ? "" : n >= 1073741824 ? (n / 1073741824).toFixed(n >= 10737418240 ? 0 : 1) + " GB" : Math.round(n / 1048576) + " MB";
const params = n => !n ? "" : n >= 1e9 ? (n / 1e9).toFixed(1) + "B" : Math.round(n / 1e6) + "M";
const count = n => n >= 1e6 ? (n / 1e6).toFixed(1).replace(/\.0$/, "") + "M" : n >= 1e3 ? (n / 1e3).toFixed(1).replace(/\.0$/, "") + "K" : String(n || 0);
const ago = t => { if (!t) return ""; const s = (Date.now() - new Date(t)) / 1000; if (!(s >= 0)) return ""; return s < 60 ? "just now" : s < 3600 ? Math.floor(s / 60) + " min. ago" : s < 86400 ? Math.floor(s / 3600) + " hr. ago" : s < 2592000 ? Math.floor(s / 86400) + "d ago" : s < 31536000 ? Math.floor(s / 2592000) + "mo ago" : Math.floor(s / 31536000) + "y ago"; };
const pick = (kind, opts = {}) => call("pick_path", { kind, title: opts.title || null, filter_name: opts.filter || null, extensions: opts.ext || null }).catch(e => { fail(e); return []; });
const localModels = () => MODELS.filter(m => m.local && m.info);
const chatModels = () => MODELS.filter(m => !m.auto && m.id && m.id !== "none");
const field = (label, html, hint = "") => `<label class="st-field"><span>${label}</span>${html}${hint ? `<small>${hint}</small>` : ""}</label>`;
const opt = (list, sel) => list.map(([v, l]) => `<option value="${esc(v)}" ${v === sel ? "selected" : ""}>${esc(l)}</option>`).join("");
const avatarOf = (org, s = 32) => typeof logo === "function" && org ? logo(org, s) : `<span class="st-ava" style="width:${s}px;height:${s}px">${esc((org || "?")[0].toUpperCase())}</span>`;
const orgName = id => typeof orgOf === "function" ? orgOf(id) : String(id).split("/")[0];

// ---------------------------------------------------------------- look
document.head.insertAdjacentHTML("beforeend", `<style id="studioStyle">
@font-face{font-family:"Cascade Sans";src:url(./fonts/cascade-sans.woff2) format("woff2");font-weight:100 900;font-display:swap}

@font-face{font-family:"Cascade Grotesk";src:url(./fonts/cascade-grotesk.woff2) format("woff2");font-weight:300 700;font-display:swap}
@font-face{font-family:"Cascade Mono";src:url(./fonts/cascade-mono.woff2) format("woff2");font-weight:100 800;font-display:swap}
:root[data-cascade-look="studio"]{--accent:#0f1114;--accent-2:#2c3036;--accent-soft:rgba(15,17,20,.07);--on-accent:#ffffff;--ring:rgba(38,38,38,.22);--send:#0f1114;--ava:#0f1114;--bg-base:#fefefd;--side-bg:#ffffff;--panel:#ffffff;--muted:#f3f3f3;--active:#ececec;--composer:#ffffff;--glass:#ffffff;--glass-2:#f3f3f3;--glass-border:#e1e8e4;--line:#e1e8e4;--line-2:#f2f2f2;--hover:#ececec;--hover-text:#262626;--text:#0f1114;--text-2:#3d3d3d;--text-3:#7a7a7a;--heading:#0f1114;--shadow:0 2px 8px -2px rgba(0,0,0,.16);--shadow-sm:none;--font:"Cascade Sans",ui-sans-serif,system-ui,"Segoe UI",Roboto,Arial,sans-serif;--font-heading:"Cascade Grotesk","Cascade Sans",sans-serif;--mono:"Cascade Mono",ui-monospace,"Cascadia Code",Consolas,monospace;--r:14px}
:root[data-cascade-look="studio"][data-cascade-tone="dark"]{--accent:#f4f4f4;--accent-2:#d6d6d6;--accent-soft:rgba(255,255,255,.1);--on-accent:#111214;--send:#ffffff;--ava:#f4f4f4;--ring:rgba(223,223,223,.3);--bg-base:#000000;--side-bg:#0b0b0b;--panel:#121212;--muted:#1a1a1a;--active:#242424;--composer:#121212;--glass:#121212;--glass-2:#1a1a1a;--glass-border:#262626;--line:#2a2a2a;--line-2:#1c1c1c;--hover:#1f1f1f;--hover-text:#ffffff;--text:#ffffff;--text-2:#cfcfcf;--text-3:#8f8f8f;--heading:#ffffff;--shadow:0 4px 20px 4px #000000}
:root[data-cascade-look="studio"] body{background:var(--bg-base)!important;font-family:var(--font);font-size:14px;font-weight:450;-webkit-font-smoothing:antialiased}
:root[data-cascade-look="studio"] :is(button,input,select,textarea){font-family:inherit}
:root[data-cascade-look="studio"] :is(code,pre,kbd,.mono){font-family:var(--mono)}
:root[data-cascade-look="studio"] .sidebar{--side-w:272px;background:var(--side-bg);border-right:0;backdrop-filter:none;-webkit-backdrop-filter:none}
:root[data-cascade-look="studio"] .sidebar .brand{height:60px;padding:0 12px 0 10px;gap:8px}
:root[data-cascade-look="studio"] .sidebar .brand strong{font-family:var(--font-heading);font-size:21px;font-weight:600;letter-spacing:-.02em;color:var(--heading)}
:root[data-cascade-look="studio"] :is(h1,h2,h3,.st-title){font-family:var(--font-heading);font-weight:500}
:root[data-cascade-look="studio"] .cascademark{width:30px;height:30px;border-radius:8px;background:url(./icons/cascade.png) center/cover no-repeat;border:0;color:transparent;box-shadow:none}
:root[data-cascade-look="studio"] .cascademark svg{display:none}
:root[data-cascade-look="studio"] .sb-nav{padding:2px 8px;margin-bottom:22px;gap:1px}
:root[data-cascade-look="studio"] .sb-item{height:34px;gap:10px;padding:0 10px;border-radius:10px;color:var(--text);opacity:1;font-size:14.5px;font-weight:500}
:root[data-cascade-look="studio"] .sb-item .ti{flex:0 0 17px;width:17px;height:17px;opacity:.95}
:root[data-cascade-look="studio"] .sb-item:hover{background:var(--hover)}
:root[data-cascade-look="studio"] .sb-item.active{background:var(--active)}
:root[data-cascade-look="studio"] .sb-item.st-more-item{display:none}
:root[data-cascade-look="studio"] .sb-scroll{padding:0 8px}
:root[data-cascade-look="studio"] .sb-head{height:28px;font-size:13px;font-weight:500;color:var(--text-3);padding:0 6px 0 4px}
:root[data-cascade-look="studio"] .sb-head:hover{background:none;color:var(--text-2)}
:root[data-cascade-look="studio"] .sb-head>.ti:last-child{opacity:0}
:root[data-cascade-look="studio"] .sb-head:hover>.ti:last-child{opacity:.7}
:root[data-cascade-look="studio"] :is(.sb-empty,.sidebar .empty-list){padding:4px 4px;font-size:13px;color:var(--text-3)}
:root[data-cascade-look="studio"] :is(.sb-row,.sidebar .chat-item){height:32px;border-radius:10px;padding:0 8px 0 4px;font-size:14px;font-weight:500;opacity:1}
:root[data-cascade-look="studio"] .sidebar .chat-item .t{opacity:1}
:root[data-cascade-look="studio"] .sidebar .chat-item:hover{background:var(--hover);padding-left:8px}
:root[data-cascade-look="studio"] .sidebar .chat-item.active{background:var(--active);padding-left:8px}
:root[data-cascade-look="studio"] .sidebar .group-label{display:none}
:root[data-cascade-look="studio"] .sb-foot{border-top:0;padding:10px 10px 12px}
:root[data-cascade-look="studio"] .sb-me b{opacity:1;font-weight:650;font-size:14px}
:root[data-cascade-look="studio"] .sb-me small{font-size:12px}
:root[data-cascade-look="studio"] .avatar{background:var(--ava);color:var(--on-accent,#fff);font-weight:650}
:root[data-cascade-look="studio"] .topbar{height:56px;flex-basis:56px;padding:0 14px 0 18px;background:transparent;border-bottom:0;backdrop-filter:none;-webkit-backdrop-filter:none}
:root[data-cascade-look="studio"] .conv-title{display:none}
:root[data-cascade-look="studio"] .top-actions .icon-btn{width:32px;height:32px;border-radius:8px;color:var(--text-2)}
:root[data-cascade-look="studio"] .top-actions .icon-btn:hover,:root[data-cascade-look="studio"] .top-actions .icon-btn.active{background:var(--hover);color:var(--text)}
.st-model{height:34px;display:inline-flex;align-items:center;gap:6px;padding:0 10px;border-radius:10px;font-size:15px;font-weight:550;color:var(--heading);max-width:420px}
.st-model span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.st-model:hover{background:var(--hover)}
.st-model .ti{color:var(--text-3);flex:0 0 auto}
body.st-onpage .st-model:not(.st-imgmodel){display:none}
:root[data-cascade-look="studio"] .hero{padding-bottom:12vh}
:root[data-cascade-look="studio"] .hero h1{display:flex;align-items:center;gap:14px;margin:0 0 30px;font-size:30px;font-weight:500;letter-spacing:-.02em;color:var(--heading);text-shadow:none}
.st-mascot{width:46px;height:46px;border-radius:12px;background:url(./icons/cascade.png) center/cover no-repeat;flex:0 0 auto}
:root[data-cascade-look="studio"] .composer{background:var(--composer)!important;border:0!important;border-radius:22px;box-shadow:none!important;padding:14px 14px 10px 20px}
:root[data-cascade-look="studio"] .composer.focus{box-shadow:none!important}
:root[data-cascade-look="studio"] .chat-input{font-size:15px;font-family:var(--font)}
:root[data-cascade-look="studio"] .chat-input::placeholder{color:var(--text-3)}
:root[data-cascade-look="studio"] .controls .pill{border:0!important;background:transparent!important;box-shadow:none!important;color:var(--text);font-weight:550;font-size:14px;padding:0 8px;height:32px;border-radius:9px}
:root[data-cascade-look="studio"] .controls .pill:hover{background:var(--hover)!important}
:root[data-cascade-look="studio"] .controls .pill[aria-pressed="true"]{color:var(--accent)}
:root[data-cascade-look="studio"] #modelBtn{display:none}
:root[data-cascade-look="studio"] .send{width:36px;height:36px;border-radius:50%;background:var(--send)!important;color:var(--on-accent,#fff);border:0;box-shadow:none}
:root[data-cascade-look="studio"] .send:disabled{opacity:.55}
:root[data-cascade-look="studio"] :is(.p-card,.modal,.menu){border-radius:14px}
:root[data-cascade-look="studio"] :is(.btn.primary,.st-go){background:var(--send);color:var(--on-accent,#fff);border-color:transparent}
:root[data-cascade-look="studio"] :is(.btn.primary,.st-go):hover{filter:brightness(1.12)}
:root[data-cascade-look="studio"] .p-switch.on{background:var(--accent)}
:root[data-cascade-look="studio"] .page{padding:40px 56px 60px}
:root[data-cascade-look="studio"] .page-in{max-width:1280px}
:root[data-cascade-look="studio"] .page-head{align-items:flex-start;margin-bottom:26px}
:root[data-cascade-look="studio"] .page-head h1{font-size:34px;font-weight:550;letter-spacing:-.03em;margin:0 0 6px;color:var(--heading)}
:root[data-cascade-look="studio"] .page-head .lede{font-size:14px;color:var(--text-2);margin:0;max-width:760px;line-height:1.5}
:root[data-cascade-look="studio"] .p-chip{border-radius:999px;height:32px;padding:0 14px;font-weight:550;border:0;background:var(--muted);color:var(--text-2)}
:root[data-cascade-look="studio"] .p-chip.active{background:var(--active);color:var(--text)}
.st-spin{margin-left:auto;width:15px;height:15px;border-radius:50%;border:2px solid var(--text-3);border-top-color:transparent;animation:stSpin .9s linear infinite}
@keyframes stSpin{to{transform:rotate(360deg)}}
.st-ava{border-radius:8px;background:var(--active);color:var(--text);display:grid;place-items:center;font-weight:650;flex:0 0 auto}
.st-chips{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
.st-chip{height:32px;display:inline-flex;align-items:center;gap:6px;padding:0 12px;border-radius:999px;background:var(--muted);font-size:13px;font-weight:550;color:var(--text);white-space:nowrap}
.st-chip .ti{color:var(--text-2)}
.st-chip.off{color:var(--text-3)}
button.st-chip:hover{background:var(--active)}
.st-seg{display:flex;padding:4px;border-radius:999px;background:var(--muted);gap:4px}
.st-seg button{flex:1;height:34px;padding:0 18px;border-radius:999px;font-size:14px;font-weight:550;color:var(--text-2);white-space:nowrap}
.st-seg button.on{background:var(--active);color:var(--text)}
.st-search{position:relative;flex:1;min-width:180px}
.st-search .ti{position:absolute;left:14px;top:50%;transform:translateY(-50%);color:var(--text-3);pointer-events:none}
.st-search input{width:100%;height:42px;border-radius:999px;border:0;background:var(--muted);color:var(--text);padding:0 16px 0 40px;font:inherit;font-size:14px;outline:0}
.st-search input:focus{box-shadow:0 0 0 2px var(--ring)}
.st-select{height:42px;border-radius:999px;border:0;background:var(--muted);color:var(--text);padding:0 14px;font:inherit;font-weight:550;font-size:13.5px;outline:0;cursor:pointer}
.st-iconbtn{width:42px;height:42px;border-radius:50%;display:grid;place-items:center;background:var(--muted);color:var(--text-2)}
.st-iconbtn:hover,.st-iconbtn.on{background:var(--active);color:var(--text)}
.st-bar2{display:flex;gap:10px;align-items:center;flex-wrap:wrap;margin-bottom:22px}
.st-hub{display:grid;grid-template-columns:minmax(300px,420px) minmax(0,1fr);gap:28px;height:calc(100vh - 250px);min-height:420px}
.st-col{overflow:auto;min-width:0;padding-right:4px}
.st-colhead{display:flex;align-items:center;gap:8px;font-size:18px;font-weight:600;letter-spacing:-.01em;margin:4px 0 12px;color:var(--heading)}
.st-colhead .grow{flex:1}
.st-item{width:100%;display:flex;align-items:center;gap:12px;padding:10px 12px;border-radius:14px;text-align:left;color:var(--text)}
.st-item:hover{background:var(--hover)}
.st-item.sel{background:var(--active)}
.st-item .st-ava,.st-item .logo{border-radius:10px}
.st-item .nm{flex:1;min-width:0}
.st-item .nm b{display:block;font-size:13.5px;font-weight:650;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.st-item .nm small{display:flex;align-items:center;gap:5px;font-size:12px;color:var(--text-3)}
.st-item .nm small i{width:12px;height:12px;border-radius:50%;background:var(--accent);display:inline-grid;place-items:center}
.st-item .meta{text-align:right;font-size:11.5px;color:var(--text-3);display:flex;flex-direction:column;gap:3px;align-items:flex-end;white-space:nowrap}
.st-item .meta span{display:inline-flex;gap:3px;align-items:center}
.st-detail h2{font-size:26px;font-weight:600;letter-spacing:-.02em;margin:0;color:var(--heading);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.st-dhead{display:flex;gap:16px;align-items:center;margin-bottom:16px}
.st-dhead .grow{flex:1;min-width:0}
.st-dhead small{font-size:14px;color:var(--text-2);display:flex;align-items:center;gap:6px}
.st-pill{display:inline-flex;align-items:center;gap:6px;height:28px;padding:0 12px;border-radius:999px;font-size:12.5px;font-weight:600;background:var(--muted);color:var(--text-2)}
.st-pill.blue{background:rgba(59,130,246,.16);color:#60a5fa}.st-pill.purple{background:rgba(168,85,247,.16);color:#c084fc}.st-pill.green{background:var(--accent-soft);color:var(--accent)}.st-pill.amber{background:rgba(245,158,11,.16);color:#fbbf24}
:root[data-cascade-look="studio"]:not([data-cascade-tone="dark"]) .st-pill.blue{color:#2563eb}:root[data-cascade-look="studio"]:not([data-cascade-tone="dark"]) .st-pill.purple{color:#9333ea}:root[data-cascade-look="studio"]:not([data-cascade-tone="dark"]) .st-pill.amber{color:#b45309}
.st-dl{display:flex;align-items:center;gap:10px;padding:8px 8px 8px 18px;border-radius:999px;background:var(--muted);margin:18px 0}
.st-dl select{flex:1;min-width:0;height:36px;border:0;background:transparent;color:var(--text);font:inherit;font-weight:600;font-size:13.5px;outline:0;cursor:pointer}
.st-dl .st-fit{font-size:12px;font-weight:600;white-space:nowrap}
.st-fit.ok{color:var(--accent)}.st-fit.mid{color:#d97706}.st-fit.no{color:#dc2626}
.st-dlbtn{height:38px;padding:0 16px;border-radius:999px;display:inline-flex;align-items:center;gap:8px;font-weight:600;color:var(--text);background:var(--active)}
.st-dlbtn:hover{filter:brightness(1.1)}
.st-readme{border-top:1px solid var(--line);margin-top:22px;padding-top:6px;font-size:14px;line-height:1.65;color:var(--text-2);overflow-wrap:anywhere}
.st-readme h1,.st-readme h2,.st-readme h3{color:var(--heading);letter-spacing:-.01em;margin:22px 0 8px}
.st-readme h1{font-size:22px}.st-readme h2{font-size:19px}.st-readme h3{font-size:16px}
.st-readme pre{background:var(--muted);padding:12px 14px;border-radius:12px;overflow:auto;font-size:12.5px}
.st-readme code{font-size:12.5px;background:var(--muted);padding:1px 5px;border-radius:5px}
.st-readme pre code{background:none;padding:0}
.st-readme table{border-collapse:collapse;font-size:13px;margin:10px 0;display:block;overflow:auto}
.st-readme td,.st-readme th{border:1px solid var(--line);padding:5px 9px}
.st-readme a{color:var(--accent)}
.st-tabs2{display:flex;gap:6px;flex-wrap:wrap;margin-bottom:12px}
.st-tabs2 button{height:36px;padding:0 16px;border-radius:999px;font-size:14.5px;font-weight:550;color:var(--text-2)}
.st-tabs2 button:hover{color:var(--text)}
.st-tabs2 button.on{background:var(--active);color:var(--text)}
.st-sub{display:flex;gap:4px;margin-bottom:18px}
.st-sub button{height:32px;padding:0 12px;border-radius:999px;font-size:13.5px;font-weight:550;color:var(--text-3);display:inline-flex;align-items:center;gap:6px}
.st-sub button.on{color:var(--text)}
.st-lib{width:100%;border-collapse:collapse;font-size:14px}
.st-lib th{text-align:left;font-weight:550;font-size:13px;color:var(--text-2);padding:10px 12px}
.st-lib td{padding:9px 12px;vertical-align:middle}
.st-lib tbody tr{cursor:pointer}
.st-lib tbody tr:hover td{background:var(--hover)}
.st-lib tbody tr td:first-child{border-radius:12px 0 0 12px}.st-lib tbody tr td:last-child{border-radius:0 12px 12px 0}
.st-lib .nm{display:flex;align-items:center;gap:14px;font-weight:550}
.st-lib .box{width:38px;height:38px;border-radius:10px;background:var(--muted);display:grid;place-items:center;color:var(--text-2);flex:0 0 auto}
.st-libgrid{display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:12px}
.st-libcard{display:flex;flex-direction:column;gap:10px;padding:16px;border-radius:16px;background:var(--muted);text-align:left;color:var(--text);min-height:120px}
.st-libcard:hover{background:var(--active)}
.st-libcard b{font-weight:600;font-size:14.5px}
.st-libcard small{color:var(--text-3);font-size:12.5px;margin-top:auto}
.st-new{height:40px;padding:0 16px;border-radius:999px;background:var(--heading);color:var(--bg-base);font-weight:600;display:inline-flex;align-items:center;gap:6px}
.st-run{width:300px;flex:0 0 300px;background:var(--side-bg);border-left:0;display:flex;flex-direction:column;overflow:auto;padding:0 18px 24px}
.st-run[hidden]{display:none}
:root .content>aside.st-run{margin:0!important;border-radius:0!important;border:0!important;box-shadow:none!important;height:auto;align-self:stretch;backdrop-filter:none;-webkit-backdrop-filter:none}
:root[data-cascade-look="studio"] .send svg{width:18px!important;height:18px!important}
.st-runhead{height:56px;display:flex;align-items:center;justify-content:space-between;font-size:16px;font-weight:650;color:var(--heading);position:sticky;top:0;background:var(--side-bg);z-index:1}
.st-sec{border-bottom:1px solid var(--line);padding:14px 0}
.st-sec:last-child{border-bottom:0}
.st-sechead{width:100%;display:flex;align-items:center;justify-content:space-between;font-size:13px;font-weight:550;color:var(--text-2)}
.st-sec.closed .st-secbody{display:none}
.st-sec.closed .st-sechead .ti{transform:rotate(-90deg)}
.st-secbody{margin-top:14px;display:flex;flex-direction:column;gap:12px}
.st-run select,.st-run textarea{width:100%;border:0;background:var(--active);color:var(--text);border-radius:12px;font:inherit;font-size:13.5px;outline:0}
.st-run select{height:38px;padding:0 12px;font-weight:600;cursor:pointer}
.st-run textarea{min-height:80px;padding:12px 14px;resize:vertical;line-height:1.5}
.st-run .st-btns{display:flex;gap:8px}
.st-run .st-btns button{height:32px;padding:0 16px;border-radius:999px;background:var(--active);font-size:13px;font-weight:550;color:var(--text-2)}
.st-run .st-btns button:disabled{opacity:.45}
.st-slider{display:flex;flex-direction:column;gap:9px}
.st-slider label{display:flex;justify-content:space-between;font-size:13px;font-weight:650;color:var(--text)}
.st-slider label span{font-variant-numeric:tabular-nums}
.st-slider input{-webkit-appearance:none;appearance:none;width:100%;height:4px;border-radius:99px;background:linear-gradient(to right,var(--text-3) var(--p),var(--active) var(--p));outline:0;margin:4px 0}
.st-slider input::-webkit-slider-thumb{-webkit-appearance:none;width:14px;height:14px;border-radius:50%;background:var(--text-2);border:0;cursor:pointer}
.st-slider input::-moz-range-thumb{width:14px;height:14px;border-radius:50%;background:var(--text-2);border:0;cursor:pointer}
.st-note{font-size:12px;color:var(--text-3);line-height:1.45}
.st-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:12px}
.st-two{display:grid;grid-template-columns:1fr 1fr;gap:16px}
.st-train{display:grid;grid-template-columns:minmax(0,1fr) 340px;gap:16px;align-items:start}
.st-stack{display:flex;flex-direction:column;gap:16px;min-width:0}
.st-sticky{position:sticky;top:8px}
.st-panel{background:var(--panel);border:1px solid var(--line);border-radius:16px;padding:20px;min-width:0}
:root[data-cascade-look="studio"][data-cascade-tone="dark"] .st-panel{background:var(--muted);border-color:transparent}
.st-panel h3{margin:0 0 4px;font-size:16px;font-weight:650;letter-spacing:-.01em;color:var(--heading);display:flex;align-items:center;gap:8px}
.st-panel h3 .st-n{width:22px;height:22px;border-radius:999px;background:var(--accent-soft);color:var(--accent);font-size:12px;display:grid;place-items:center;font-weight:700}
.st-desc{margin:0 0 16px;font-size:13px;color:var(--text-3);line-height:1.5}
.st-field{display:flex;flex-direction:column;gap:6px;font-size:13px;font-weight:550;color:var(--text);min-width:0}
.st-field small{color:var(--text-3);font-size:12px;font-weight:400}
.st-field :is(.p-input,select){width:100%;height:38px;border-radius:var(--r);border:1px solid var(--line);background:var(--bg-base);color:var(--text);padding:0 12px;font:inherit;font-weight:450;transition:border-color .15s,box-shadow .15s}
:root[data-cascade-look="studio"][data-cascade-tone="dark"] .st-field :is(.p-input,select){background:var(--active);border-color:transparent}
.st-field :is(.p-input,select):focus{outline:0;border-color:var(--accent);box-shadow:0 0 0 3px var(--ring)}
.st-field textarea.p-input{height:auto;min-height:96px;padding:10px 12px;line-height:1.5}
.st-field input[type=number]{font-family:var(--mono);font-size:13px}
.st-fields{display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:14px}
.st-row{display:flex;gap:8px;align-items:center;flex-wrap:wrap}
.st-go{height:38px;padding:0 18px;border-radius:999px;font-weight:600;display:inline-flex;align-items:center;justify-content:center;gap:8px}
.st-go.big{height:44px;width:100%;font-size:14.5px}
.st-go:disabled{opacity:.5;cursor:default}
.st-ghost{height:38px;padding:0 14px;border-radius:999px;border:0;color:var(--text);display:inline-flex;align-items:center;gap:6px;background:var(--active);font-size:13.5px;font-weight:550}
.st-ghost:hover{filter:brightness(1.1)}
.st-ghost.danger{color:#ef4444}
.st-pills{display:inline-flex;gap:6px;flex-wrap:wrap}
.st-tabs{display:inline-flex;padding:4px;border-radius:999px;background:var(--active);gap:2px;margin-bottom:14px}
.st-tabs button{height:30px;padding:0 14px;border-radius:999px;font-size:13px;font-weight:550;color:var(--text-3)}
.st-tabs button.on{background:var(--bg-base);color:var(--text)}
.st-more{border-top:1px solid var(--line);margin-top:16px;padding-top:12px}
.st-more>summary{cursor:pointer;font-size:13.5px;font-weight:600;list-style:none;display:flex;align-items:center;gap:6px;color:var(--text)}
.st-more>summary::before{content:"";width:6px;height:6px;border-right:1.5px solid currentColor;border-bottom:1.5px solid currentColor;transform:rotate(-45deg);transition:transform .15s;margin:0 4px 0 2px}
.st-more[open]>summary::before{transform:rotate(45deg)}
.st-more>summary::-webkit-details-marker{display:none}
.st-more>div{margin-top:14px}
.st-table{width:100%;border-collapse:collapse;font-size:13.5px}
.st-table th{text-align:left;font-weight:550;color:var(--text-2);font-size:13px;padding:10px 12px}
.st-table td{padding:10px 12px;vertical-align:middle}
.st-table tbody tr:hover td{background:var(--hover)}
.st-wrap{overflow:auto}
.st-path{color:var(--text-3);font-family:var(--mono);font-size:11.5px;max-width:340px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;direction:rtl;text-align:left}
.st-tag{display:inline-flex;align-items:center;height:22px;padding:0 9px;border-radius:999px;font-size:11.5px;font-weight:600;background:var(--accent-soft);color:var(--accent)}
.st-stats{display:grid;grid-template-columns:repeat(3,1fr);gap:10px}
.st-stat{display:flex;flex-direction:column;gap:3px;padding:12px 14px;background:var(--active);border-radius:12px}.st-stat b{font-size:20px;font-weight:650;letter-spacing:-.02em;color:var(--heading);font-variant-numeric:tabular-nums}.st-stat span{font-size:12px;color:var(--text-3)}
.st-charts{display:grid;grid-template-columns:repeat(3,1fr);gap:14px;margin-top:16px}
.st-chartcard{border-radius:14px;padding:14px 14px 8px;background:var(--active)}
.st-chartcard .st-ct{display:flex;justify-content:space-between;align-items:baseline;font-size:13px;font-weight:600;margin-bottom:6px}
.st-chartcard .st-ct span{font-family:var(--mono);font-size:12px;color:var(--text-3);font-weight:400}
.st-chart{width:100%;height:170px;display:block}
.st-out{white-space:pre-wrap;line-height:1.65;font-size:14px;max-height:480px;overflow:auto}
.st-bar{height:8px;border-radius:99px;background:var(--active);overflow:hidden}.st-bar i{display:block;height:100%;background:var(--accent);border-radius:99px;transition:width .3s}
.st-drop{border:1.5px dashed var(--line);border-radius:14px;padding:28px;text-align:center;color:var(--text-3);font-size:13.5px}
.st-empty{padding:40px 10px;text-align:center;color:var(--text-3);font-size:14px}
.st-status{display:inline-flex;align-items:center;gap:6px;font-size:12.5px;font-weight:600;color:var(--text-2)}
.st-status i{width:8px;height:8px;border-radius:99px;background:var(--text-3)}.st-status.run i{background:var(--accent);box-shadow:0 0 0 3px var(--ring);animation:stPulse 1.4s infinite}
@keyframes stPulse{50%{box-shadow:0 0 0 6px transparent}}
.st-kv{display:flex;justify-content:space-between;gap:10px;font-size:13px;padding:7px 0;border-bottom:1px solid var(--line)}.st-kv:last-child{border-bottom:0}.st-kv span{color:var(--text-3)}.st-kv b{font-weight:500;font-family:var(--mono);font-size:12.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
@media(max-width:1100px){.st-train{grid-template-columns:1fr}.st-sticky{position:static}.st-charts{grid-template-columns:1fr 1fr}}
@media(max-width:900px){.st-hub{grid-template-columns:1fr;height:auto}.st-two,.st-charts{grid-template-columns:1fr}.st-stats{grid-template-columns:repeat(2,1fr)}:root[data-cascade-look="studio"] .page{padding:24px 18px}}
.st-grouphead .st-ico:last-child,.st-grouphead svg:last-child{margin-left:auto;transition:transform .15s;opacity:.6;transform:rotate(-90deg)}
.st-grouphead.open svg:last-child{transform:none}
.st-grouphead.has-active{background:var(--active)}
:root[data-cascade-look="studio"] .sb-item.st-ingroup,.sb-item.st-ingroup{padding-left:26px;height:32px;font-size:14px}
.sb-item.st-ingroup[hidden]{display:none}
.st-sbtabs{display:flex;align-items:center;gap:2px;padding:2px 2px 6px;position:sticky;top:0;background:var(--side-bg);z-index:1}
.st-sbtabs [data-sbt]{height:26px;padding:0 9px;border-radius:999px;font-size:12.5px;font-weight:500;color:var(--text-3)}
.st-sbtabs [data-sbt]:hover{color:var(--text)}.st-sbtabs [data-sbt].on{background:var(--active);color:var(--text)}
.st-sbtabs .grow{flex:1}.st-sbadd{width:26px;height:26px;border-radius:8px;display:grid;place-items:center;color:var(--text-3)}.st-sbadd:hover{background:var(--hover);color:var(--text)}
.sb-scroll .sb-sec[hidden]{display:none}
.sb-scroll .sb-sec>.sb-head{display:none}
.sb-row.st-dim{color:var(--text-3)}
.sb-empty a{color:var(--text-2)}
.st-morepop{position:fixed;z-index:9000;width:440px;padding:8px;border-radius:14px;background:var(--panel);border:1px solid var(--line);box-shadow:0 12px 40px rgba(0,0,0,.28);animation:stPop .14s ease}
@keyframes stPop{from{opacity:0;transform:translateY(-4px) scale(.98)}to{opacity:1;transform:none}}
.st-moregrid{display:grid;grid-template-columns:1fr 1fr;gap:2px}
.st-morepop button{display:flex;align-items:center;gap:10px;height:36px;padding:0 10px;border-radius:8px;font-size:13px;color:var(--text);text-align:left;background:none;border:0}
.st-morepop button:hover{background:var(--hover)}
.st-morepop button svg{color:var(--text-2);flex:0 0 auto}
.st-morefoot{border-top:1px solid var(--line-2);margin-top:6px;padding-top:6px}
.st-morefoot button{color:var(--text-2);height:32px}
</style>`);
const LOOK = mem.get("look", "studio");
document.documentElement.dataset.cascadeLook = LOOK;
B.setLook = look => { mem.set("look", look); document.documentElement.dataset.cascadeLook = look; };

// ---------------------------------------------------------------- sidebar
const STUDIO = [["models", "Model hub", "apps"], ["library", "Library", "books"], ["train", "Train", "flask"], ["data", "Data Recipes", "data"], ["export", "Export", "export"], ["arena", "Model Arena", "arena"]];
const MORE = ["data", "export", "arena", "artifacts", "maps", "routines", "customize"];
const TITLES = Object.fromEntries(STUDIO.map(([id, l]) => [id, l]));
const newChat = B.shell.keep.newChat;
newChat.innerHTML = `${ico("edit")}<span>New chat</span>`;
newChat.insertAdjacentHTML("afterend", STUDIO.map(([id, label, i]) => `<button class="sb-item" data-nav="${id}">${ico(i)}<span>${label}</span>${id === "train" ? `<span class="st-spin" id="stTrainSpin" hidden></span>` : ""}</button>`).join(""));
MORE.forEach(id => { const b = nav.querySelector(`[data-nav="${id}"]`); if (b) b.classList.add("st-more-item"); });
nav.insertAdjacentHTML("beforeend", `<button class="sb-item" id="stMore">${ico("dots")}<span>More</span></button>`);
const go = id => { if (typeof NAV_ACTIONS === "object" && NAV_ACTIONS[id]) NAV_ACTIONS[id](); else if (TITLES[id]) B.openPage(id); else { const b = nav.querySelector(`[data-nav="${id}"]`); if (b) b.click(); } };
$("#stMore").addEventListener("click", e => {
  e.stopPropagation();
  popMenu($("#stMore"), MORE.map(id => { const b = nav.querySelector(`[data-nav="${id}"]`); return b ? { label: b.textContent.trim(), onClick: () => go(id) } : null; }).filter(Boolean), { align: "start" });
});
const baseOpen = B.openPage;
B.openPage = (id, arg) => { baseOpen(id, arg); const t = $("#convTitle"); if (t && TITLES[id]) t.textContent = TITLES[id]; };
nav.addEventListener("click", e => {
  const b = e.target.closest("[data-nav]");
  if (b && TITLES[b.dataset.nav]) { e.stopImmediatePropagation(); B.openPage(b.dataset.nav); }
}, true);
const sessionsTitle = $("#sbSessionsTitle");
if (sessionsTitle) new MutationObserver(() => { const want = S.mode === "code" ? "Recent work" : "Recents"; if (sessionsTitle.textContent !== want) sessionsTitle.textContent = want; }).observe(sessionsTitle, { childList: true, characterData: true, subtree: true });
if (sessionsTitle) sessionsTitle.textContent = "Recents";
new MutationObserver(() => document.body.classList.toggle("st-onpage", !pageEl.hidden)).observe(pageEl, { attributes: true, attributeFilter: ["hidden"] });
const chatWith = id => { S.model = id; store.set("model", id); B.closePage(); if (S.mode !== "chat") setMode("chat"); renderComposer(); toast("Chatting with " + ((MODELS.find(m => m.id === id) || {}).label || id)); };

// ---------------------------------------------------------------- top bar: model picker, greeting, run settings
$(".top-left").insertAdjacentHTML("beforeend", `<button class="st-model" id="stModel"></button>`);
const modelBtn = $("#stModel");
function paintModel() { const m = MODELS.find(x => x.id === S.model); modelBtn.innerHTML = `<span>${esc(m && m.id !== "none" ? m.label : "Select model")}</span>${ico("chev", 16)}`; }
modelBtn.addEventListener("click", () => popMenu(modelBtn, [{ header: "Models" }, ...MODELS.map(m => ({ label: m.label, logo: typeof orgOf === "function" ? orgOf(m.id) : undefined, hint: m.size, selected: m.id === S.model, onClick: () => { S.model = m.id; store.set("model", m.id); renderComposer(); } })), { sep: 1 }, { label: "Model hub", icon: "search", onClick: () => B.openPage("models") }, { label: "Open a model folder", icon: "folder", onClick: () => addPath("folder") }], { align: "start" }));
const input = $("#input");
const baseComposer = window.renderComposer;
window.renderComposer = function () { baseComposer.apply(this, arguments); paintModel(); if (input && S.mode === "chat" && document.documentElement.dataset.cascadeLook === "studio") input.placeholder = "Ask anything"; };
paintModel();
const DEFAULT_SLOGAN = "What are we making today?";
function greeting() { const h = new Date().getHours(); return h < 5 ? "Late night ideas?" : h < 12 ? "Good morning. What's first?" : h < 18 ? "What are we making today?" : h < 22 ? "Evening thoughts?" : "Late night ideas?"; }
function paintGreeting() {
  const el = $("#slogan");
  if (!el || document.documentElement.dataset.cascadeLook !== "studio") return;
  const custom = S.set && S.set.slogan && S.set.slogan !== DEFAULT_SLOGAN && S.set.slogan !== "Soar The Skies" ? S.set.slogan : "";
  el.innerHTML = `<span class="st-mascot" role="img" aria-label="Cascade"></span><span>${esc(custom || greeting())}</span>`;
}
if (typeof window.applyGeneral === "function") { const baseGeneral = window.applyGeneral; window.applyGeneral = function () { baseGeneral.apply(this, arguments); paintGreeting(); }; }
paintGreeting();
setInterval(paintGreeting, 600000);

const RUN_DEFAULTS = { temperature: 0.7, top_p: 0.9, top_k: 40, min_p: 0, repeat_penalty: 1.1, presence_penalty: 0, max_tokens: 4096 };
const SAMPLERS = [
  ["temperature", "Temperature", 0, 2, 0.05, v => v.toFixed(2)],
  ["top_p", "Top P", 0, 1, 0.01, v => v.toFixed(2)],
  ["top_k", "Top K", 0, 200, 1, v => v ? String(v) : "Off"],
  ["min_p", "Min P", 0, 1, 0.01, v => v ? v.toFixed(2) : "Off"],
  ["repeat_penalty", "Repetition Penalty", 1, 2, 0.01, v => v > 1 ? v.toFixed(2) : "Off"],
  ["presence_penalty", "Presence Penalty", -2, 2, 0.1, v => v ? v.toFixed(1) : "Off"],
  ["max_tokens", "Max Tokens", 16, 32768, 16, v => v >= 32768 ? "Max" : String(v)],
];
const RS = { closed: mem.get("runClosed", {}), presets: mem.get("runPresets", {}), preset: mem.get("runPreset", "Default") };
const cfg = () => (B.boot && B.boot.config) || RUN_DEFAULTS;
const runVal = k => { const v = cfg()[k]; return v == null ? RUN_DEFAULTS[k] : +v; };
$(".content").insertAdjacentHTML("beforeend", `<aside class="file-panel st-run" id="stRun" hidden></aside>`);
const runEl = $("#stRun");
$(".top-actions").insertAdjacentHTML("beforeend", `<button class="icon-btn" id="stRunBtn" title="Run settings">${ico("side")}</button>`);
const runBtn = $("#stRunBtn");
const pct = (k, v) => { const s = SAMPLERS.find(x => x[0] === k); return ((v - s[2]) / (s[3] - s[2]) * 100).toFixed(1) + "%"; };
function paintRun() {
  const sec = (id, title, body, extra = "") => `<div class="st-sec ${RS.closed[id] ? "closed" : ""}" data-sec="${id}"><button class="st-sechead" data-rs-toggle="${id}"><span>${title}</span><span class="st-row" style="gap:6px">${extra}${ico("chev", 15)}</span></button><div class="st-secbody">${body}</div></div>`;
  const names = ["Default", ...Object.keys(RS.presets)];
  runEl.innerHTML = `<div class="st-runhead">Run settings<button class="icon-btn" data-rs="close" title="Close">${ico("side", 17)}</button></div>
${sec("preset", "Preset", `<select data-rs="preset">${opt(names.map(n => [n, n]), RS.preset)}</select><div class="st-btns"><button data-rs="save">Save</button><button data-rs="delete" ${RS.preset === "Default" ? "disabled" : ""}>Delete</button></div>`)}
${sec("system", "System Prompt", `<textarea data-rs="persona" placeholder="Example: You are a helpful assistant…">${esc(cfg().persona || "")}</textarea>`)}
${sec("sampling", "Sampling", SAMPLERS.map(([k, label, lo, hi, step, show]) => { const v = runVal(k); return `<div class="st-slider"><label>${label}<span data-rs-out="${k}">${show(v)}</span></label><input type="range" min="${lo}" max="${hi}" step="${step}" value="${v}" data-rs-k="${k}" style="--p:${pct(k, v)}"></div>`; }).join("") + `<p class="st-note">Top K, Min P and the penalties shape models running in Cascade's own engine; API models take temperature, Top P and max tokens.</p>`)}
${sec("context", "Context", `<div class="st-slider"><label>Context length<span>${Math.round((cfg().context_window || 32768) / 1024)}K</span></label></div><p class="st-note">Change it, and memory and compaction, in Settings → Models.</p>`)}`;
}
function showRun(open) {
  if (open) { document.querySelectorAll(".content > aside.file-panel").forEach(p => { if (p !== runEl) p.hidden = true; }); document.querySelectorAll(".top-actions .icon-btn.active").forEach(b => b.classList.remove("active")); paintRun(); }
  runEl.hidden = !open; runBtn.classList.toggle("active", open);
}
runBtn.addEventListener("click", () => showRun(runEl.hidden));
document.querySelector(".top-actions").addEventListener("click", e => { const b = e.target.closest(".icon-btn"); if (b && b !== runBtn && !runEl.hidden) showRun(false); });
let personaTimer = 0;
function saveRun(patch) {
  if (!B.saveConfig) return;
  B.saveConfig(patch);
  if (typeof SD === "object" && SD.cfg) { if ("temperature" in patch) SD.cfg.temp = patch.temperature; if ("top_p" in patch) SD.cfg.topP = patch.top_p; if ("max_tokens" in patch) SD.cfg.max = patch.max_tokens; }
  if (B.boot && B.boot.config) Object.assign(B.boot.config, patch);
}
runEl.addEventListener("input", e => {
  const r = e.target.closest("[data-rs-k]");
  if (r) { const k = r.dataset.rsK, v = +r.value, s = SAMPLERS.find(x => x[0] === k); r.style.setProperty("--p", pct(k, v)); runEl.querySelector(`[data-rs-out="${k}"]`).textContent = s[5](v); return; }
  if (e.target.dataset.rs === "persona") { const v = e.target.value; clearTimeout(personaTimer); personaTimer = setTimeout(() => { saveRun({ persona: v }); if (S.set) S.set.persona = v; }, 500); }
});
runEl.addEventListener("change", e => {
  const r = e.target.closest("[data-rs-k]");
  if (r) { saveRun({ [r.dataset.rsK]: +r.value }); if (RS.preset !== "Default") { RS.preset = "Default"; mem.set("runPreset", RS.preset); paintRun(); } return; }
  if (e.target.dataset.rs === "preset") {
    RS.preset = e.target.value; mem.set("runPreset", RS.preset);
    saveRun(Object.assign({}, RUN_DEFAULTS, RS.presets[RS.preset] || {}));
    paintRun();
  }
});
runEl.addEventListener("click", e => {
  const t = e.target.closest("[data-rs-toggle]"), a = e.target.closest("button[data-rs]");
  if (t) { const id = t.dataset.rsToggle; RS.closed[id] = !RS.closed[id]; mem.set("runClosed", RS.closed); t.parentElement.classList.toggle("closed", !!RS.closed[id]); return; }
  if (!a) return;
  if (a.dataset.rs === "close") showRun(false);
  if (a.dataset.rs === "save") {
    const name = RS.preset !== "Default" ? RS.preset : `My preset ${Object.keys(RS.presets).length + 1}`;
    RS.presets[name] = Object.fromEntries(SAMPLERS.map(([k]) => [k, runVal(k)]));
    RS.preset = name; mem.set("runPresets", RS.presets); mem.set("runPreset", name); paintRun(); toast("Saved as " + name);
  }
  if (a.dataset.rs === "delete" && RS.preset !== "Default") { delete RS.presets[RS.preset]; RS.preset = "Default"; mem.set("runPresets", RS.presets); mem.set("runPreset", "Default"); paintRun(); }
});

// ---------------------------------------------------------------- Model hub: Hugging Face and everything on disk
const MD = { folders: null, auto: true, busy: false };
async function loadFolders() { try { const f = await call("model_folders"); MD.folders = f.folders; MD.auto = f.auto_detect; } catch (e) { MD.folders = []; fail(e); } }
async function addPath(kind) {
  const chosen = await pick(kind, kind === "folder" ? { title: "Choose a folder with models" } : { title: "Choose a model file", filter: "Models", ext: ["gguf", "safetensors"] });
  if (!chosen.length) return;
  MD.busy = true; if (V.page === "models") PAGES.models.paint();
  try {
    const found = await call("add_model_folder", { path: chosen[0] });
    toast(found.length ? `${found.length} model${found.length > 1 ? "s" : ""} found, ready to use` : "No GGUF or safetensors files there");
    await B.refreshLocalModels(); await loadFolders();
    if (found.length) { HB.tab = "device"; HB.local = found[0].id ? "local:" + found[0].id : HB.local; }
  } catch (e) { fail(e); }
  MD.busy = false; if (V.page === "models") PAGES.models.paint();
}
const HUB_SORTS = [["trendingScore", "Trending"], ["downloads", "Most downloads"], ["likes", "Most likes"], ["lastModified", "Recently updated"]];
const HUB_FORMATS = [["gguf", "GGUF"], ["safetensors", "Safetensors"], ["any", "Any format"]];
const HB = { tab: mem.get("hubTab", "discover"), q: "", sort: "trendingScore", format: "gguf", items: null, loading: false, error: "", req: 0, sel: null, files: null, file: "", readme: null, local: null, jobs: {} };
const offline = () => !B.boot || !B.boot.network || B.boot.network.mode === "Deny";
async function searchHub() {
  const id = ++HB.req;
  HB.loading = true; HB.error = ""; PAGES.models.paint();
  try {
    const items = await call("hub_search", { query: HB.q, task: "any", format: HB.format, sort: HB.sort });
    if (id !== HB.req) return;
    HB.items = items; if (!HB.sel && items[0]) selectRepo(items[0].id);
  } catch (e) { if (id !== HB.req) return; HB.items = []; HB.error = String(e && e.message || e); }
  HB.loading = false; if (V.page === "models") PAGES.models.paint();
}
async function selectRepo(repo) {
  HB.sel = repo; HB.files = null; HB.file = ""; HB.readme = null; PAGES.models.paint();
  const [files, readme] = await Promise.all([call("hub_files", { repo }).catch(() => []), call("hub_readme", { repo }).catch(() => "")]);
  if (HB.sel !== repo) return;
  HB.files = files.filter(f => /\.gguf$/i.test(f.name) && !/mmproj/i.test(f.name) && !/-0000[2-9]-of-|-000[1-9]\d-of-/i.test(f.name));
  if (!HB.files.length) HB.files = files;
  // A file already on this computer wins, so an installed quant (UD, Q6…) shows as installed instead of offering Q4_K_M.
  const pref = HB.files.find(f => installedAs(f.name)) || HB.files.find(f => /Q4_K_M/i.test(f.name)) || HB.files.find(f => /Q4/i.test(f.name)) || HB.files[0];
  HB.file = pref ? pref.name : ""; HB.readme = readme;
  if (V.page === "models") PAGES.models.paint();
}
function fit(bytes) {
  const hw = (B.boot && B.boot.hardware) || {}, vram = hw.gpu ? hw.gpu.vram_bytes : 0, ram = hw.ram_bytes || 0;
  if (!bytes) return null;
  const need = bytes * 1.15 + 536870912;
  return need <= vram ? { c: "ok", l: "Fits on GPU" } : need <= vram + ram * .7 ? { c: "mid", l: "Partly on CPU" } : { c: "no", l: "Too large" };
}
// Whether the local engine runs a model's architecture (from the hub listing or the file on disk).
function engineBadge(x) {
  if (!x || x.compatible == null) return "";
  const arch = x.architecture ? esc(x.architecture) : "";
  return x.compatible ? `<span class="st-pill green" title="${arch}">Engine compatible</span>` : `<span class="st-pill amber" title="${arch}">Not supported by the engine${arch ? " · " + arch : ""}</span>`;
}
// The model on this computer that is this hub file, matched by file name.
function installedAs(file) {
  if (!file) return null;
  const base = file.split("/").pop().toLowerCase();
  return localModels().find(m => String(m.info.path || "").replace(/\\/g, "/").split("/").pop().toLowerCase() === base) || null;
}
function markdown(src) {
  const inline = t => esc(t).replace(/!\[[^\]]*\]\([^)]*\)/g, "").replace(/\[([^\]]+)\]\((https?:[^)\s]+)[^)]*\)/g, (m, l, u) => `<a href="${u}" target="_blank" rel="noopener">${l}</a>`).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>").replace(/`([^`]+)`/g, "<code>$1</code>").replace(/(^|\s)\*([^*\s][^*]*)\*/g, "$1<em>$2</em>");
  const body = String(src || "").replace(/^---\n[\s\S]*?\n---\n/, "").replace(/<[^>]+>/g, "");
  const out = [], lines = body.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (/^```/.test(l)) { const code = []; while (++i < lines.length && !/^```/.test(lines[i])) code.push(lines[i]); out.push(`<pre><code>${esc(code.join("\n"))}</code></pre>`); continue; }
    const h = l.match(/^(#{1,6})\s+(.*)/); if (h) { const n = Math.min(h[1].length, 3); out.push(`<h${n}>${inline(h[2])}</h${n}>`); continue; }
    if (/^\s*\|.*\|\s*$/.test(l)) { const rows = []; while (i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i])) rows.push(lines[i++]); i--; out.push(`<table>${rows.filter(r => !/^\s*\|[\s:|-]+\|\s*$/.test(r)).map(r => `<tr>${r.trim().slice(1, -1).split("|").map(c => `<td>${inline(c.trim())}</td>`).join("")}</tr>`).join("")}</table>`); continue; }
    if (/^\s*[-*+]\s+/.test(l)) { const items = []; while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) items.push(lines[i++].replace(/^\s*[-*+]\s+/, "")); i--; out.push(`<ul>${items.map(x => `<li>${inline(x)}</li>`).join("")}</ul>`); continue; }
    if (l.trim()) out.push(`<p>${inline(l)}</p>`);
  }
  return out.join("");
}
const PILL = { "text-generation": ["Text Generation", "purple"], "image-text-to-text": ["Image Text To Text", "blue"], conversational: ["Conversational", "purple"], "feature-extraction": ["Embeddings", "amber"], "automatic-speech-recognition": ["Speech", "amber"], gguf: ["GGUF", "green"], vision: ["Vision", "blue"], multilingual: ["Multilingual", "blue"] };
function pills(m) {
  const tags = new Set([m.pipeline_tag, ...(m.tags || [])].filter(Boolean));
  const out = [...tags].filter(t => PILL[t]).slice(0, 5).map(t => `<span class="st-pill ${PILL[t][1]}">${PILL[t][0]}</span>`);
  const lic = [...tags].find(t => t.startsWith("license:")), base = [...tags].find(t => t.startsWith("base_model:") && !t.includes(":quantized:") && !t.includes(":finetune:"));
  if (base) out.push(`<span class="st-pill">Base&nbsp;<b style="color:var(--text)">${esc(base.split(":").pop())}</b></span>`);
  if (lic) out.push(`<span class="st-pill">License&nbsp;<b style="color:var(--text)">${esc(lic.slice(8))}</b></span>`);
  return out.join("");
}
function hfDialog() {
  openModal(`<section class="st-custom" role="dialog" aria-label="Hugging Face"><div class="st-row" style="justify-content:space-between;align-items:flex-start"><div><h2>Hugging Face</h2><p class="st-note" style="margin:0">${HB.account ? `Signed in as <b>${esc(HB.account)}</b>.` : "A read token lets Cascade download gated models (Llama, Gemma, FLUX dev…) and your private ones."} Create one at <a href="https://huggingface.co/settings/tokens" target="_blank" rel="noopener">huggingface.co/settings/tokens</a>. It is stored encrypted on this computer and only sent to huggingface.co.</p></div><button class="icon-btn" data-close title="Close">${ico("x", 16)}</button></div>
<input class="st-in" id="stHfToken" type="password" placeholder="hf_…" autocomplete="off" style="margin-top:14px"><div class="st-row" style="margin-top:12px;gap:8px;justify-content:flex-end">${HB.account ? `<button class="st-ghost" id="stHfOut">Sign out</button>` : ""}<button class="st-go" id="stHfSave">Save token</button></div></section>`);
  const save = async token => {
    try { HB.account = (await call("set_hub_token", { token })) || ""; toast(HB.account ? "Signed in as " + HB.account : "Signed out"); document.querySelector("[data-close]") && document.querySelector("[data-close]").click(); if (V.page === "models") PAGES.models.paint(); } catch (err) { fail(err); }
  };
  $("#stHfSave").onclick = () => save($("#stHfToken").value);
  if ($("#stHfOut")) $("#stHfOut").onclick = () => save(null);
}
B.hfDialog = hfDialog;
function hubJob(repo) { return Object.entries(HB.jobs).find(([, j]) => j.repo === repo); }
function hwChips() {
  const hw = (B.boot && B.boot.hardware) || {};
  const gb = n => Math.round(n / 1073741824);
  if (HB.account === undefined) { HB.account = null; call("hub_account").then(a => { HB.account = a || ""; if (V.page === "models") PAGES.models.paint(); }).catch(() => { HB.account = ""; }); }
  return `<button class="st-chip" data-hb="hf" title="${HB.account ? "Signed in to Hugging Face as " + esc(HB.account) : "Add a Hugging Face token for gated and private models"}">🤗 ${HB.account ? esc(HB.account) : "Sign in"}</button><button class="st-chip" data-hb="openfolder" title="Open a folder with models">${ico("folder", 15)}</button><span class="st-chip">${ico("file", 15)}${localModels().length} Local</span>${hw.gpu ? `<span class="st-chip" title="${esc(hw.gpu.name)}">${ico("gpu", 15)}${gb(hw.gpu.vram_bytes)} GiB VRAM</span>` : `<span class="st-chip off">${ico("gpu", 15)}No GPU</span>`}${hw.ram_bytes ? `<span class="st-chip">${ico("ram", 15)}${gb(hw.ram_bytes)} GiB RAM</span>` : ""}${hw.cpu_threads ? `<span class="st-chip">${ico("cpu", 15)}${hw.cpu_threads} CPU</span>` : ""}`;
}
function discoverHtml() {
  const list = HB.loading && !HB.items ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : HB.error ? `<div class="st-empty">${offline() ? "Cascade is offline. Allow internet access in Settings → Network to browse Hugging Face." : "Couldn't reach Hugging Face."}<div style="margin-top:12px"><button class="st-ghost" data-hb="retry">${ico("refresh", 15)}Retry</button></div></div>` : !HB.items || !HB.items.length ? `<div class="st-empty">No models match.</div>` : HB.items.map(m => { const org = m.id.split("/")[0], name = m.id.split("/").slice(1).join("/"); return `<button class="st-item ${HB.sel === m.id ? "sel" : ""}" data-repo="${esc(m.id)}">${avatarOf(org, 40)}<span class="nm"><b>${esc(name)}</b><small>${esc(org)}</small></span><span class="meta"><span>${ico("heart", 12)}${count(m.likes)}&nbsp;&nbsp;${ico("download", 12)}${count(m.downloads)}</span><span>${m.compatible === false ? "Unsupported" : ago(m.created_at)}</span></span></button>`; }).join("");
  const m = HB.items && HB.items.find(x => x.id === HB.sel);
  let detail = `<div class="st-empty">Pick a model to see its files and card.</div>`;
  if (m) {
    const org = m.id.split("/")[0], name = m.id.split("/").slice(1).join("/"), f = HB.files && HB.files.find(x => x.name === HB.file), ft = f && fit(f.bytes), job = hubJob(m.id);
    const jp = job && job[1].total ? Math.floor(job[1].written * 100 / job[1].total) + "%" : job ? GB(job[1].written) : "";
    detail = `<div class="st-dhead">${avatarOf(org, 60)}<div class="grow"><h2 title="${esc(name)}">${esc(name)}</h2><small>${esc(org)}</small></div><button class="icon-btn" data-hb="copy" title="Copy the repository name">${ico("file", 16)}</button><a class="icon-btn" href="https://huggingface.co/${esc(m.id)}" target="_blank" rel="noopener" title="Open on Hugging Face">${ico("link", 16)}</a></div>
<div class="st-chips">${engineBadge(m)}${pills(m)}</div>
${HB.files === null ? `<div class="st-dl"><span class="hint">Reading the file list…</span></div>` : HB.files.length ? `<div class="st-dl"><select data-hb="file">${HB.files.map(x => `<option value="${esc(x.name)}" ${x.name === HB.file ? "selected" : ""}>${esc(x.name.split("/").pop().replace(/\.gguf$/i, ""))}  ·  ${GB(x.bytes)}</option>`).join("")}</select>${ft ? `<span class="st-fit ${ft.c}">${ft.l}</span>` : ""}${(() => { const have = !job && installedAs(HB.file); return have ? `<button class="st-dlbtn" data-chat="${esc(have.id)}">${ico("bubble", 16)}Installed · Chat</button>` : `<button class="st-dlbtn" data-hb="download">${job ? ico("x", 16) + jp : ico("download", 16) + "Download"}</button>`; })()}</div>` : `<div class="st-dl"><span class="hint">No files the local engine can run.</span></div>`}
<div class="st-chips"><span class="st-chip">${ico("cal", 14)}${ago(m.created_at) || "–"}</span><span class="st-chip">${ico("download", 14)}${count(m.downloads)}</span><span class="st-chip">${ico("heart", 14)}${count(m.likes)}</span>${f && f.bytes ? `<span class="st-chip">${ico("ram", 14)}${GB(f.bytes)}</span>` : ""}${HB.files ? `<span class="st-chip">${ico("file", 14)}${HB.files.length} files</span>` : ""}</div>
<div class="st-readme">${HB.readme === null ? `<p class="hint">Loading the model card…</p>` : HB.readme ? markdown(HB.readme) : `<p class="hint">This model has no card.</p>`}</div>`;
  }
  return `<div class="st-hub"><div class="st-col"><div class="st-colhead"><span class="grow">${HB.q ? `Results for “${esc(HB.q)}”` : (HUB_SORTS.find(s => s[0] === HB.sort) || HUB_SORTS[0])[1] + " models"}</span><button class="icon-btn" data-hb="retry" title="Refresh">${ico("refresh", 16)}</button></div>${list}</div><div class="st-col st-detail">${detail}</div></div>`;
}
function deviceHtml() {
  const locals = localModels();
  if (!HB.local || !locals.some(m => m.id === HB.local)) HB.local = locals[0] ? locals[0].id : null;
  const list = locals.length ? locals.map(m => `<button class="st-item ${HB.local === m.id ? "sel" : ""}" data-local="${esc(m.id)}">${avatarOf(orgName(m.id), 40)}<span class="nm"><b>${esc(m.label)}</b><small>${esc(m.info.format.toUpperCase())} · ${GB(m.info.bytes)}</small></span><span class="meta"><span>${params(m.info.parameters)}</span></span></button>`).join("") : `<div class="st-empty">No models on this computer yet.<br>Open a folder where you keep GGUF files, or download one from Discover.</div>`;
  const m = locals.find(x => x.id === HB.local);
  const folders = MD.folders === null ? `<p class="hint">Looking…</p>` : MD.folders.length ? `<table class="st-table"><tbody>${MD.folders.map(f => `<tr><td style="width:24px">${ico("folder", 15)}</td><td><div class="st-path" style="max-width:420px" title="${esc(f.path)}">${esc(f.path)}</div></td><td><span class="st-tag">${esc(f.source)}</span></td><td style="white-space:nowrap">${f.exists ? f.models + " models" : "missing"}</td><td>${f.source === "added" ? `<button class="icon-btn" data-unfolder="${esc(f.path)}" title="Stop using this folder">${ico("x", 15)}</button>` : ""}</td></tr>`).join("")}</tbody></table>` : `<p class="hint">No extra folders yet.</p>`;
  const detail = `${m ? `<div class="st-dhead">${avatarOf(orgName(m.id), 60)}<div class="grow"><h2 title="${esc(m.label)}">${esc(m.label)}</h2><small class="mono" title="${esc(m.info.path)}" style="font-size:12px">${esc(m.info.path)}</small></div></div>
<div class="st-chips">${engineBadge(m.info)}<span class="st-pill green">${esc(m.info.format.toUpperCase())}</span>${m.info.parameters ? `<span class="st-pill purple">${params(m.info.parameters)} parameters</span>` : ""}${m.info.context ? `<span class="st-pill blue">${Math.round(m.info.context / 1024)}K context</span>` : ""}${(() => { const ft = fit(m.info.bytes); return ft ? `<span class="st-pill ${ft.c === "ok" ? "green" : "amber"}">${ft.l}</span>` : ""; })()}<span class="st-pill">${GB(m.info.bytes)}</span></div>
<div class="st-row" style="margin:20px 0 6px"><button class="st-go" data-chat="${esc(m.id)}">${ico("bubble", 16)}Chat</button><button class="st-ghost" data-hb="train">${ico("flask", 16)}Fine-tune</button><button class="st-ghost" data-hb="export">${ico("export", 16)}Export</button><button class="st-ghost" data-hb="arena">${ico("arena", 16)}Compare</button></div>` : ""}
<div class="st-panel" style="margin-top:22px"><div class="st-row" style="justify-content:space-between;margin-bottom:6px"><h3 style="margin:0">Model folders</h3><label class="st-row" style="font-size:13px;color:var(--text-2);cursor:pointer;font-weight:550"><span class="p-switch ${MD.auto ? "on" : ""}" data-md="auto"><i></i></span>Find other apps' models</label></div><p class="st-desc">Models you already downloaded open in place: nothing is copied or downloaded again. LM Studio, Hugging Face, llama.cpp, Jan and GPT4All folders are found on their own.</p>${folders}<div class="st-row" style="margin-top:14px"><button class="st-go" data-md="folder" ${MD.busy ? "disabled" : ""}>${ico("folder", 16)}${MD.busy ? "Scanning…" : "Open model folder"}</button><button class="st-ghost" data-md="file">${ico("file", 16)}Open model file</button></div></div>`;
  return `<div class="st-hub"><div class="st-col"><div class="st-colhead"><span class="grow">On this computer · ${locals.length}</span></div>${list}</div><div class="st-col st-detail">${detail}</div></div>`;
}
PAGES.models = {
  async open() {
    MD.folders = null; this.paint();
    if (HB.tab === "discover" && !HB.items && !HB.loading) searchHub();
    await loadFolders(); if (V.page === "models") this.paint();
  },
  paint() {
    const searchVal = document.activeElement && document.activeElement.dataset && document.activeElement.dataset.hb === "q";
    pageEl.innerHTML = `<div class="page-in">${head("Model hub", "Discover and download models, or open the ones already on this computer.", `<div class="st-chips">${hwChips()}</div>`)}
<div class="st-bar2"><div class="st-seg" style="min-width:280px"><button class="${HB.tab === "discover" ? "on" : ""}" data-hbtab="discover">Discover</button><button class="${HB.tab === "device" ? "on" : ""}" data-hbtab="device">On Device</button></div>
${HB.tab === "discover" ? `<label class="st-search">${ico("search", 17)}<input data-hb="q" value="${esc(HB.q)}" placeholder="Search all models" spellcheck="false"></label><select class="st-select" data-hb="format">${opt(HUB_FORMATS, HB.format)}</select><select class="st-select" data-hb="sort">${opt(HUB_SORTS, HB.sort)}</select>` : `<div style="flex:1"></div><button class="st-ghost" data-md="folder" ${MD.busy ? "disabled" : ""}>${ico("folder", 16)}Open model folder</button>`}</div>
${HB.tab === "discover" ? discoverHtml() : deviceHtml()}</div>`;
    if (searchVal) { const q = pageEl.querySelector('[data-hb="q"]'); q.focus(); q.setSelectionRange(q.value.length, q.value.length); }
  },
};
let qTimer = 0;
pageEl.addEventListener("input", e => {
  if (V.page !== "models" || e.target.dataset.hb !== "q") return;
  HB.q = e.target.value; clearTimeout(qTimer); qTimer = setTimeout(() => { HB.sel = null; searchHub(); }, 450);
});
pageEl.addEventListener("change", e => {
  if (V.page !== "models") return;
  const k = e.target.dataset.hb;
  if (k === "sort" || k === "format") { HB[k] = e.target.value; HB.sel = null; searchHub(); }
  if (k === "file") { HB.file = e.target.value; PAGES.models.paint(); }
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "models") return;
  const tab = e.target.closest("[data-hbtab]"), repo = e.target.closest("[data-repo]"), loc = e.target.closest("[data-local]"), a = e.target.closest("[data-hb]"), md = e.target.closest("[data-md]"), c = e.target.closest("[data-chat]"), u = e.target.closest("[data-unfolder]");
  if (tab) { HB.tab = tab.dataset.hbtab; mem.set("hubTab", HB.tab); PAGES.models.paint(); if (HB.tab === "discover" && !HB.items) searchHub(); return; }
  if (repo) { selectRepo(repo.dataset.repo); return; }
  if (loc) { HB.local = loc.dataset.local; PAGES.models.paint(); return; }
  if (c) return chatWith(c.dataset.chat);
  if (u) { try { await call("remove_model_folder", { path: u.dataset.unfolder }); await B.refreshLocalModels(); await loadFolders(); PAGES.models.paint(); } catch (err) { fail(err); } return; }
  if (md) {
    const k = md.dataset.md;
    if (k === "folder" || k === "file") addPath(k);
    if (k === "auto") { try { await call("set_model_autodetect", { on: !MD.auto }); MD.auto = !MD.auto; await B.refreshLocalModels(); await loadFolders(); PAGES.models.paint(); } catch (err) { fail(err); } }
    return;
  }
  if (!a || a.tagName === "INPUT" || a.tagName === "SELECT") return;
  const k = a.dataset.hb, lm = localModels().find(x => x.id === HB.local);
  if (k === "openfolder") addPath("folder");
  if (k === "hf") { hfDialog(); return; }
  if (k === "retry") searchHub();
  if (k === "copy" && HB.sel) { navigator.clipboard && navigator.clipboard.writeText(HB.sel); toast("Copied " + HB.sel); }
  if (k === "train" && lm) { TR.model = lm.info.path; B.openPage("train"); }
  if (k === "export" && lm) B.openPage("export", { model: lm.info.path });
  if (k === "arena" && lm) { AR.a = lm.id; B.openPage("arena"); }
  if (k === "download" && HB.sel) {
    const job = hubJob(HB.sel);
    if (job) { call("cancel_download", { id: job[0] }).catch(fail); return; }
    if (!HB.file) return;
    const f = HB.files.find(x => x.name === HB.file);
    try { const id = await call("download_model", { repo: HB.sel, file: HB.file }); HB.jobs[id] = { repo: HB.sel, file: HB.file, written: 0, total: f ? f.bytes : null }; PAGES.models.paint(); } catch (err) { fail(err); }
  }
});
if (window.__TAURI__ && window.__TAURI__.event) window.__TAURI__.event.listen("cascade://download", ev => {
  const p = ev.payload, job = HB.jobs[p.id];
  if (!job) return;
  if (p.kind === "progress") { job.written = p.written; job.total = p.total || job.total; }
  else { delete HB.jobs[p.id]; if (p.kind === "done" && B.refreshLocalModels) B.refreshLocalModels().then(() => { if (V.page === "models") PAGES.models.paint(); }); }
  if (V.page === "models" && HB.tab === "discover") { const btn = pageEl.querySelector('[data-hb="download"]'); if (btn && HB.sel === job.repo) btn.innerHTML = HB.jobs[p.id] ? ico("x", 16) + (job.total ? Math.floor(job.written * 100 / job.total) + "%" : GB(job.written)) : ico("download", 16) + "Download"; }
});

// ---------------------------------------------------------------- Library: every chat, code session and artifact
const LB = { tab: mem.get("libTab", "chats"), q: "", sort: "modified", view: mem.get("libView", "list"), arts: null };
const LIBTABS = [["pinned", "Pinned"], ["chats", "Chats"], ["code", "Code"], ["artifacts", "Artifacts"], ["all", "All"]];
PAGES.library = {
  async open() { this.paint(); if (LB.arts === null) { try { LB.arts = await call("artifact_list", { chat: null }); } catch { LB.arts = []; } if (V.page === "library") this.paint(); } },
  paint() {
    const q = LB.q.trim().toLowerCase();
    let rows = [];
    const convs = (S.convs || []).filter(c => !q || (c.title || "").toLowerCase().includes(q));
    if (LB.tab !== "artifacts") rows = convs.filter(c => LB.tab === "all" || (LB.tab === "pinned" ? c.pinned : LB.tab === "code" ? c.mode === "code" : c.mode !== "code")).map(c => ({ kind: c.mode === "code" ? "code" : "chat", id: c.id, title: c.title || "Untitled", what: (c.mode === "code" ? "Code session" : "Chat") + (c.model ? " · " + ((MODELS.find(m => m.id === c.model) || {}).label || c.model.replace(/^local:/, "")) : ""), at: c.updated }));
    if (LB.tab === "artifacts" || LB.tab === "all") rows = rows.concat((LB.arts || []).filter(a => !q || (a.title || "").toLowerCase().includes(q)).map(a => ({ kind: "art", id: a.id, chat: a.chat, title: a.title, what: `Artifact · ${a.kind} · v${a.current}`, at: a.updated })));
    rows.sort((x, y) => LB.sort === "name" ? x.title.localeCompare(y.title) : new Date(y.at || 0) - new Date(x.at || 0));
    const icon = r => ico(r.kind === "code" ? "code" : r.kind === "art" ? "shape" : "bubble", 18);
    const attrs = r => r.kind === "art" ? `data-lib-art="${esc(r.id)}" data-lib-chat="${esc(r.chat || "")}"` : `data-lib-open="${esc(r.id)}"`;
    const body = !rows.length ? `<div class="st-empty">${LB.tab === "artifacts" && LB.arts === null ? "Loading…" : q ? "Nothing matches." : "Nothing here yet."}</div>` : LB.view === "grid" ? `<div class="st-libgrid">${rows.map(r => `<button class="st-libcard" ${attrs(r)}><span class="box st-ava" style="width:38px;height:38px">${icon(r)}</span><b>${esc(r.title)}</b><small>${esc(r.what)} · ${ago(r.at)}</small></button>`).join("")}</div>` : `<table class="st-lib"><thead><tr><th>Name</th><th>Contents</th><th>${LB.sort === "name" ? "Name ↓" : "Last modified ↓"}</th></tr></thead><tbody>${rows.map(r => `<tr ${attrs(r)}><td><span class="nm"><span class="box">${icon(r)}</span>${esc(r.title)}</span></td><td style="color:var(--text-2)">${esc(r.what)}</td><td style="color:var(--text-2);white-space:nowrap">${ago(r.at)}</td></tr>`).join("")}</tbody></table>`;
    const focused = document.activeElement && document.activeElement.dataset && document.activeElement.dataset.lb === "q";
    pageEl.innerHTML = `<div class="page-in">${head("Library", "", `<div class="st-row" style="gap:10px"><button class="st-iconbtn" data-lb="sort" title="Sort">${ico("sort", 17)}</button><button class="st-iconbtn ${LB.view === "grid" ? "on" : ""}" data-lb="grid" title="Grid">${ico("grid", 17)}</button><button class="st-iconbtn ${LB.view === "list" ? "on" : ""}" data-lb="list" title="List">${ico("list", 17)}</button><label class="st-search" style="width:240px;flex:0 0 auto">${ico("search", 16)}<input data-lb="q" value="${esc(LB.q)}" placeholder="Search" spellcheck="false"></label><button class="st-new" data-lb="new">New${ico("chev", 15)}</button></div>`)}
<div class="st-tabs2">${LIBTABS.filter(([id]) => id === LB.tab || !(mem.get("libHidden", []) || []).includes(id)).map(([id, l]) => `<button class="${LB.tab === id ? "on" : ""}" data-lbtab="${id}">${l}</button>`).join("")}</div>${body}</div>`;
    if (focused) { const el = pageEl.querySelector('[data-lb="q"]'); el.focus(); el.setSelectionRange(el.value.length, el.value.length); }
  },
};
pageEl.addEventListener("input", e => { if (V.page === "library" && e.target.dataset.lb === "q") { LB.q = e.target.value; PAGES.library.paint(); } });
pageEl.addEventListener("click", e => {
  if (V.page !== "library") return;
  const t = e.target.closest("[data-lbtab]"), o = e.target.closest("[data-lib-open]"), ar = e.target.closest("[data-lib-art]"), a = e.target.closest("[data-lb]");
  if (t) { LB.tab = t.dataset.lbtab; mem.set("libTab", LB.tab); PAGES.library.paint(); return; }
  if (o) { B.openChat(o.dataset.libOpen); return; }
  if (ar) { const chat = ar.dataset.libChat, id = ar.dataset.libArt; if (chat && B.openChat(chat) && B.reveal) setTimeout(() => B.reveal("#artBtn", "#artPanel", `[data-art-open="${CSS.escape(id)}"]`), 450); return; }
  if (!a || a.tagName === "INPUT") return;
  const k = a.dataset.lb;
  if (k === "grid" || k === "list") { LB.view = k; mem.set("libView", k); PAGES.library.paint(); }
  if (k === "sort") popMenu(a, [{ label: "Last modified", selected: LB.sort === "modified", onClick: () => { LB.sort = "modified"; PAGES.library.paint(); } }, { label: "Name", selected: LB.sort === "name", onClick: () => { LB.sort = "name"; PAGES.library.paint(); } }], { align: "end" });
  if (k === "new") popMenu(a, [{ label: "New chat", icon: "message", onClick: () => newChat.click() }, { label: "New work session", icon: "code", onClick: () => setMode("code", () => { S.active = null; }) }], { align: "end" });
});

// ---------------------------------------------------------------- Model Arena
const AR = { a: mem.get("arenaA", ""), b: mem.get("arenaB", ""), system: "", prompt: "", out: {}, busy: false, votes: mem.get("arenaVotes", {}), voted: false };
const label = id => (MODELS.find(m => m.id === id) || {}).label || id;
PAGES.arena = {
  open() { const ms = chatModels(); if (!AR.a && ms[0]) AR.a = ms[0].id; if (!AR.b && ms[1]) AR.b = ms[1].id; this.paint(); },
  paint() {
    const ms = chatModels().map(m => [m.id, m.label]);
    const side = k => { const o = AR.out[k]; return `<div class="st-panel"><h3>${esc(label(AR[k]))}</h3>${o ? o.error ? `<div class="hint" style="color:var(--red)">${esc(o.error)}</div>` : `<div class="st-out">${esc(o.text)}</div><div class="hint" style="margin-top:10px">${o.seconds.toFixed(1)} s · ${o.words_per_second.toFixed(1)} words/s</div>` : AR.busy ? `<div class="hint">Thinking…</div>` : `<div class="hint">The answer appears here.</div>`}</div>`; };
    const board = Object.entries(AR.votes).sort((x, y) => y[1] - x[1]).slice(0, 8);
    pageEl.innerHTML = `<div class="page-in" style="max-width:1200px">${head("Model Arena", "Ask two models the same thing side by side: compare a fine-tune with its base, a local model with an API model, or two quantizations.")}
<div class="st-panel"><div class="st-two">${field("Model A", `<select data-ar="a">${opt(ms, AR.a)}</select>`)}${field("Model B", `<select data-ar="b">${opt(ms, AR.b)}</select>`)}</div>
<div style="margin-top:12px">${field("System prompt (optional)", `<input class="p-input" data-ar="system" value="${esc(AR.system)}">`)}</div>
<div style="margin-top:12px">${field("Prompt", `<textarea class="p-input" data-ar="prompt" rows="3">${esc(AR.prompt)}</textarea>`)}</div>
<div class="st-row" style="margin-top:12px;justify-content:flex-end"><button class="st-go" data-ar-go ${AR.busy ? "disabled" : ""}>${ico("arena", 16)}${AR.busy ? "Running…" : "Battle"}</button></div></div>
<div class="st-two" style="margin-top:14px">${side("a")}${side("b")}</div>
${AR.out.a && AR.out.b && !AR.voted ? `<div class="st-row" style="justify-content:center;margin-top:12px"><button class="st-ghost" data-vote="a">A is better</button><button class="st-ghost" data-vote="tie">Tie</button><button class="st-ghost" data-vote="b">B is better</button></div>` : ""}
${board.length ? `<div class="st-panel" style="margin-top:14px"><h3>Your leaderboard</h3><div class="st-wrap"><table class="st-table"><tbody>${board.map(([id, n], i) => `<tr><td>${i + 1}</td><td>${esc(label(id))}</td><td>${n} win${n === 1 ? "" : "s"}</td></tr>`).join("")}</tbody></table></div></div>` : ""}</div>`;
  },
};
pageEl.addEventListener("input", e => { if (V.page !== "arena") return; const f = e.target.closest("[data-ar]"); if (f) { AR[f.dataset.ar] = f.value; if (f.dataset.ar === "a" || f.dataset.ar === "b") mem.set("arena" + f.dataset.ar.toUpperCase(), f.value); } });
pageEl.addEventListener("click", async e => {
  if (V.page !== "arena") return;
  const v = e.target.closest("[data-vote]");
  if (v) { const w = v.dataset.vote; if (w !== "tie") { const id = AR[w]; AR.votes[id] = (AR.votes[id] || 0) + 1; mem.set("arenaVotes", AR.votes); } AR.voted = true; PAGES.arena.paint(); return; }
  if (!e.target.closest("[data-ar-go]")) return;
  if (!AR.prompt.trim()) { toast("Write a prompt first"); return; }
  if (!AR.a || !AR.b) { toast("Pick two models"); return; }
  AR.busy = true; AR.out = {}; AR.voted = false; PAGES.arena.paint();
  const run = k => call("arena_ask", { model: AR[k], prompt: AR.prompt, system: AR.system || null }).then(r => { AR.out[k] = r; }).catch(err => { AR.out[k] = { error: String(err && err.message || err) }; }).finally(() => { if (V.page === "arena") PAGES.arena.paint(); });
  await Promise.all([run("a"), run("b")]);
  AR.busy = false; if (V.page === "arena") PAGES.arena.paint();
});

// ---------------------------------------------------------------- Train: Cascade adapter or LoRA with live charts and history
const PRESETS = {
  quick: { label: "Quick test", rank: 8, alpha: 16, learning_rate: 2e-4, epochs: 1, max_len: 256, accumulate: 4, warmup: 10 },
  balanced: { label: "Balanced", rank: 16, alpha: 32, learning_rate: 2e-4, epochs: 2, max_len: 512, accumulate: 8, warmup: 20 },
  quality: { label: "Best quality", rank: 32, alpha: 64, learning_rate: 1e-4, epochs: 3, max_len: 1024, accumulate: 16, warmup: 50 },
};
const TR = Object.assign({ model: "", data: "", output: "", preset: "balanced" }, PRESETS.balanced, mem.get("trainForm", {}));
const RUN = { id: null, points: [], last: null, started: 0, done: null, error: null };
const HISTORY = mem.get("trainHistory", []);
function chart(values, color) {
  const W = 400, H = 180, L = 40, T = 8, R = 6, Bm = 20;
  if (values.length < 2) return `<svg class="st-chart" viewBox="0 0 ${W} ${H}"><text x="${W / 2}" y="${H / 2}" text-anchor="middle" fill="var(--text-3)" font-size="12">Waiting for the first steps</text></svg>`;
  const lo = Math.min(...values), hi = Math.max(...values), span = hi - lo || 1, n = values.length;
  const x = i => L + i / (n - 1) * (W - L - R), y = v => T + (1 - (v - lo) / span) * (H - T - Bm);
  const pts = values.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(" ");
  const grid = [0, .25, .5, .75, 1].map(f => { const v = lo + f * span, yy = y(v).toFixed(1); return `<line x1="${L}" x2="${W - R}" y1="${yy}" y2="${yy}" stroke="var(--line-2)" stroke-width="1"/><text x="${L - 6}" y="${(+yy + 3.5).toFixed(1)}" text-anchor="end" fill="var(--text-3)" font-size="9.5" font-family="var(--mono)">${Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(3)}</text>`; }).join("");
  const id = "g" + Math.random().toString(36).slice(2, 8);
  return `<svg class="st-chart" viewBox="0 0 ${W} ${H}" preserveAspectRatio="none"><defs><linearGradient id="${id}" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="${color}" stop-opacity=".22"/><stop offset="1" stop-color="${color}" stop-opacity="0"/></linearGradient></defs>${grid}<polygon points="${L},${H - Bm} ${pts} ${W - R},${H - Bm}" fill="url(#${id})"/><polyline points="${pts}" fill="none" stroke="${color}" stroke-width="2" stroke-linejoin="round" vector-effect="non-scaling-stroke"/><text x="${L}" y="${H - 5}" fill="var(--text-3)" font-size="9.5" font-family="var(--mono)">1</text><text x="${W - R}" y="${H - 5}" text-anchor="end" fill="var(--text-3)" font-size="9.5" font-family="var(--mono)">${n}</text></svg>`;
}
const TAB = { set: mem.get("trainTab", "local"), hp: mem.get("trainHp", "simple"), view: "configure" };
// A model trained from nothing: a language model shape (dense, MoE, MLA, hybrid, MTP) or another base (classifier,
// vision, audio, omni, picture, video or 3D generation).
const NEW = Object.assign({ base: "hub", repo: "", width: 256, layers: 4, context: 512, data: "", name: "my-model", epochs: 2, learning_rate: 0.001, prompt: "", answer: null, list: null }, mem.get("newModel", {}), { list: null, answer: null, arch: null, archError: "", found: [] });
const FOLDER_BASES = ["image", "video", "shape"];
async function newBases() {
  if (!NEW.list) { try { NEW.list = await call("train_bases"); } catch (e) { fail(e); NEW.list = { presets: [], bases: [] }; } }
  return NEW.list;
}
async function loadArch() {
  NEW.arch = null; NEW.archError = "";
  if (NEW.repo) {
    try { NEW.arch = await call("train_arch", { repo: NEW.repo, width: NEW.width, layers: NEW.layers, context: NEW.context }); }
    catch (e) { NEW.archError = String(e.message || e); }
  }
  PAGES.train.paint();
}
async function findArch(query) {
  try { NEW.found = (await call("hub_search", { query, task: "any", format: "safetensors", sort: "downloads" })).filter(m => m.compatible !== false).slice(0, 30); } catch (e) { fail(e); }
  PAGES.train.paint();
}
function archHtml() {
  const a = NEW.arch, b = a && a.blueprint;
  const num = (k, label) => `<div><div class="st-lab">${label} (0 = original)</div><input class="st-in" type="number" min="0" data-nf="${k}" value="${NEW[k]}"></div>`;
  return `<div class="st-card">${chead("cube", "Architecture", "Taken from a hub model; the weights start from zero")}
<div class="st-row" style="flex-wrap:nowrap"><input class="st-in" data-nf="repo" list="stArch" value="${esc(NEW.repo)}" placeholder="Type a name and press Enter, or paste owner/model"><datalist id="stArch">${NEW.found.map(m => `<option value="${esc(m.id)}"></option>`).join("")}</datalist></div>
<div class="st-two" style="margin-top:10px">${num("layers", "Layers")}${num("width", "Width")}</div><div class="st-two" style="margin-top:10px">${num("context", "Context")}</div>
<p class="st-note" style="margin-top:8px">${NEW.archError ? esc(NEW.archError) : b ? `${esc(a.kind)} · ${b.layers} layers · width ${b.width} · ${b.heads}/${b.heads_kv} heads · ${b.experts ? b.experts + " experts · " : ""}${(a.weights / 1e6).toFixed(1)}M weights` : "Llama, Mistral, Mixtral, Qwen2, Qwen3 and Qwen3-MoE models work."}</p></div>`;
}
function newModelHtml() {
  const L = NEW.list;
  if (!L) { newBases().then(() => PAGES.train.paint()); return `<div class="st-empty">Loading the bases…</div>`; }
  const isPreset = NEW.base === "hub" || !L.bases.some(b => b.name === NEW.base);
  if (isPreset) NEW.base = "hub";
  const folder = FOLDER_BASES.includes(NEW.base);
  const card = (b) => `<button class="st-base${NEW.base === b.name ? " on" : ""}" data-nb="${esc(b.name)}"><b>${esc(b.name)}</b><span>${esc(b.about)}</span></button>`;
  const hint = isPreset ? "JSONL with chat messages, prompt/completion pairs or text lines; the vocabulary is learned from it."
    : NEW.base === "classifier" ? `JSONL lines such as {"text": "...", "label": "..."} or {"features": {"age": 41}, "label": "..."}.`
    : ["vision", "audio", "omni"].includes(NEW.base) ? `JSONL lines such as {"image": "cat.png", "audio": "q.wav", "prompt": "...", "text": "answer"}; paths are relative to the file.`
    : `A folder of ${NEW.base === "image" ? "pictures" : NEW.base === "video" ? "videos" : ".glb, .obj or .stl models"} (each file name is its prompt), or a JSONL file with {"${NEW.base === "shape" ? "model" : NEW.base}": "...", "text": "prompt"}.`;
  const tryBox = RUN.done && RUN.base && !isPreset && RUN.base === NEW.base ? `<div class="st-card">${chead("flask", "Try it", "Run the model you just trained")}
<div class="st-row" style="flex-wrap:nowrap"><input class="st-in" data-nf="prompt" value="${esc(NEW.prompt)}" placeholder="${NEW.base === "classifier" ? "Text (or JSON numbers) to classify" : FOLDER_BASES.includes(NEW.base) ? "A prompt to generate from" : "A question"}"><button class="st-go" data-nm="try">${ico("flask", 15)}Run</button></div>
${NEW.answer ? `<div class="hint" style="margin-top:10px">${NEW.answer.text ? esc(NEW.answer.text) : ""}${(NEW.answer.labels || []).slice(0, 5).map(([l, p]) => `<div>${esc(l)}: ${(p * 100).toFixed(1)}%</div>`).join("")}${NEW.answer.file ? `Saved to <span class="mono">${esc(NEW.answer.file)}</span>` : ""}</div>` : ""}</div>` : "";
  return `<div class="st-train"><div class="st-stack">
<div class="st-card">${chead("cube", "Language models", "Text models the engine serves")}<div class="st-bases">${card({ name: "hub", about: "The architecture of any supported Hugging Face model" })}</div></div>
${isPreset ? archHtml() : ""}
<div class="st-card">${chead("flask", "Other bases", "Classifiers, multimodal models and generators")}<div class="st-bases">${L.bases.map(card).join("")}</div></div>
<div class="st-card">${chead("data", "Data", "What the model learns from")}
<div class="st-two"><div><div class="st-lab">${folder ? "Folder or JSONL" : "Dataset"}</div><button class="st-in st-pickbtn" data-nm="${folder ? "folder" : "file"}">${ico("data", 15)}<span>${NEW.data ? esc(NEW.data.split(/[\\/]/).pop()) : "Select data"}</span>${ico("chev", 15)}</button>${folder ? `<button class="st-link" data-nm="file">Use a JSONL file instead</button>` : ""}</div>
<div><div class="st-lab">Name</div><input class="st-in" data-nf="name" value="${esc(NEW.name)}"></div></div><p class="st-note" style="margin-top:8px">${esc(hint)}</p>
<div class="st-two" style="margin-top:10px"><div><div class="st-lab">Epochs</div><input class="st-in" type="number" min="1" max="200" data-nf="epochs" value="${NEW.epochs}"></div><div><div class="st-lab">Learning rate</div><input class="st-in" type="number" step="0.0001" min="0.00001" max="0.01" data-nf="learning_rate" value="${NEW.learning_rate}"></div></div></div>
${tryBox}</div>
<div class="st-card st-sticky st-preview"><span class="st-note" style="font-weight:600;color:var(--text-2)">New model</span><h2>${esc(NEW.name)}</h2><div class="st-kv"><span>Base</span><b>${esc(NEW.base)}</b></div><div class="st-kv"><span>Data</span><b>${NEW.data ? esc(NEW.data.split(/[\\/]/).pop()) : "–"}</b></div><div class="st-kv"><span>Epochs</span><b>${NEW.epochs}</b></div>
<div style="margin-top:18px">${RUN.id ? `<button class="st-ghost danger" style="width:100%;justify-content:center;height:44px" data-tr="stop">Stop training</button>` : `<button class="st-go big" data-nm="start" ${NEW.data ? "" : "disabled"}>${ico("flask", 16)}${NEW.data ? "Train from nothing" : "Choose the data"}</button>`}</div>
<p class="st-note" style="margin-top:10px">Trains on this computer. Small shapes train in minutes; generators need many epochs.</p></div></div>`;
}
const chead = (icon, title, sub, right = "") => `<div class="st-chead"><span class="st-cico">${ico(icon, 18)}</span><div class="grow"><b>${title}</b><small>${sub}</small></div>${right}</div>`;
const seg2 = (attr, list, cur) => `<div class="st-seg sm">${list.map(([k, l]) => `<button class="${cur === k ? "on" : ""}" ${attr}="${k}">${l}</button>`).join("")}</div>`;
const slider = (k, label, lo, hi, step, show = v => String(v)) => `<div class="st-pslider"><div class="st-row" style="justify-content:space-between"><span class="st-lab">${label}</span><input class="st-num" type="number" min="${lo}" max="${hi}" step="${step}" data-tf="${k}" value="${TR[k]}"></div><input type="range" min="${lo}" max="${hi}" step="${step}" data-tf="${k}" value="${TR[k]}" style="--p:${Math.max(0, Math.min(100, (TR[k] - lo) / (hi - lo) * 100))}%"></div>`;
function monitorHtml() {
  const p = RUN.last, running = !!RUN.id;
  if (!RUN.points.length && !running && !RUN.done && !RUN.error) return `<div class="st-empty">${ico("flask", 28)}<br>No run yet. Configure one and start training.</div>`;
  const pct = p && p.total ? Math.round(p.step / p.total * 100) : 0;
  const eta = p && p.step && RUN.started ? (Date.now() - RUN.started) / p.step * (p.total - p.step) / 1000 : 0;
  const fmt = (v, d) => p && Number.isFinite(v) ? v.toFixed(d) : "–";
  return `<div class="st-panel"><div class="st-row" style="justify-content:space-between;margin-bottom:14px"><h3 style="margin:0">${running ? "Training" : RUN.error ? "Stopped" : "Finished"}</h3><span class="st-status ${running ? "run" : ""}"><i></i>${running ? `${pct}%` : RUN.error ? "Stopped" : "Done"}${p && p.note ? " · " + esc(p.note) : ""}</span></div>
<div class="st-bar"><i style="width:${RUN.done ? 100 : pct}%"></i></div>
<div class="st-stats" style="margin-top:16px"><div class="st-stat"><b>${p ? p.step + " / " + p.total : "–"}</b><span>Step${p ? ` · epoch ${p.epoch + 1}` : ""}</span></div><div class="st-stat"><b>${fmt(p && p.loss, 4)}</b><span>Training loss</span></div><div class="st-stat"><b>${fmt(p && p.grad_norm, 3)}</b><span>Gradient norm</span></div><div class="st-stat"><b>${p ? Math.round(p.tokens_per_second) : "–"}</b><span>Tokens / s</span></div><div class="st-stat"><b>${p && p.trainable ? params(p.trainable) : "–"}</b><span>Trainable parameters</span></div><div class="st-stat"><b>${running && eta ? (eta < 60 ? Math.ceil(eta) + " s" : Math.ceil(eta / 60) + " min") : "–"}</b><span>Time left</span></div></div>
<div class="st-charts">${[["Training loss", "loss", "var(--accent)", 4], ["Gradient norm", "grad_norm", "#d97706", 3], ["Tokens / s", "tps", "#2563eb", 0]].map(([t, k, c, d]) => { const v = RUN.points.map(x => x[k]).filter(Number.isFinite); return `<div class="st-chartcard"><div class="st-ct">${t}<span>${v.length ? v[v.length - 1].toFixed(d) : ""}</span></div>${chart(v, c)}</div>`; }).join("")}</div>
${RUN.done ? `<div class="st-row" style="margin-top:14px;justify-content:space-between"><span class="hint">Saved to <span class="mono">${esc(RUN.done)}</span></span><div class="st-row"><button class="st-ghost" data-tr="arena">${ico("arena", 15)}Compare in Arena</button><button class="st-go" data-tr="export">${ico("export", 15)}Export</button></div></div>` : RUN.error ? `<div class="hint" style="color:var(--red);margin-top:12px">${esc(RUN.error)}</div>` : ""}
${running ? `<div class="st-row" style="margin-top:14px;justify-content:flex-end"><button class="st-ghost danger" data-tr="stop">Stop training</button></div>` : ""}</div>`;
}
PAGES.train = {
  open(arg) { if (arg && arg.data) { TR.data = arg.data; TAB.set = "recipe"; } if (!TR.model && localModels()[0]) TR.model = localModels()[0].info.path; if (RUN.id) TAB.view = "run"; this.paint(); },
  paint() {
    const ms = localModels().map(m => [m.info.path, `${m.label} · ${GB(m.info.bytes)}`]);
    const hw = (B.boot && B.boot.hardware) || {}, running = !!RUN.id, ready = !!(TR.model && TR.data);
    const tabs = `<div class="st-uline">${[["configure", "Fine-tune"], ["new", "New model"], ["run", "Current Run"], ["history", "History"]].map(([k, l]) => `<button class="${TAB.view === k ? "on" : ""}" data-trv="${k}">${l}${k === "run" && running ? `<span class="st-livedot"></span>` : ""}</button>`).join("")}</div>`;
    let body;
    if (TAB.view === "run") body = monitorHtml();
    else if (TAB.view === "new") body = newModelHtml();
    else if (TAB.view === "history") body = HISTORY.length ? `<table class="st-lib"><thead><tr><th>When</th><th>Model</th><th>Dataset</th><th>Final loss</th><th>Adapter</th><th></th></tr></thead><tbody>${HISTORY.slice().reverse().map((h, i) => `<tr><td>${ago(h.at)}</td><td>${esc(h.model.split(/[\\/]/).pop())}</td><td>${esc(h.data.split(/[\\/]/).pop())}</td><td class="mono">${h.loss != null ? h.loss.toFixed(4) : "–"}</td><td><div class="st-path" title="${esc(h.output)}">${esc(h.output)}</div></td><td><button class="st-ghost" data-hist="${HISTORY.length - 1 - i}">${ico("export", 15)}Export</button></td></tr>`).join("")}</tbody></table>` : `<div class="st-empty">${ico("flask", 28)}<br>Finished runs show up here.</div>`;
    else {
      const model = `<div class="st-card">${chead("cube", "Model", "Select model and training method")}
<div class="st-lab">Model</div><select class="st-in" data-tf="model">${opt(ms.length ? ms : [["", "Open or download a model first"]], TR.model)}</select>
<div class="st-two" style="margin-top:16px"><div><div class="st-lab">Method</div><select class="st-in" data-tr-method><option value="cascade"${TR.method !== "lora" ? " selected" : ""}>● Cascade adapter (recommended)</option><option value="lora"${TR.method === "lora" ? " selected" : ""}>LoRA (classic)</option><option value="distill">Distillation from a teacher</option></select></div><div><div class="st-lab">Save adapter to</div><div class="st-row" style="flex-wrap:nowrap"><input class="st-in" data-tf="output" value="${esc(TR.output)}" placeholder="Next to the model"><button class="st-iconbtn sm" data-tr="pickout" title="Choose">${ico("folder", 15)}</button></div></div></div></div>`;
      const dataset = `<div class="st-card">${chead("data", "Dataset", "Select or create training data", seg2("data-tab", [["local", "Browse"], ["recipe", "Data Recipes"]], TAB.set))}
${TAB.set === "local" ? `<div class="st-two"><div><div class="st-lab">Dataset</div><button class="st-in st-pickbtn" data-tr="pickdata">${ico("data", 15)}<span>${TR.data ? esc(TR.data.split(/[\\/]/).pop()) : "Select dataset"}</span>${ico("chev", 15)}</button></div><div><div class="st-lab">Or make one from documents</div><button class="st-dashed" data-tr="recipes">${ico("download", 15)}Open Data Recipes</button></div></div><p class="st-note" style="margin-top:8px">JSONL with prompt/response pairs, chat messages or plain text. Data Recipes reads CSV, JSON, PDF, DOCX, PPTX, XLSX, TXT and MD.</p>`
        : `<div class="st-row" style="justify-content:space-between"><span class="hint">${TR.data ? esc(TR.data.split(/[\\/]/).pop()) : "Turn PDFs, Office files and notes into a dataset first."}</span><button class="st-ghost" data-tr="recipes">${ico("data", 15)}Open Data Recipes</button></div>`}</div>`;
      const paramsCard = `<div class="st-card">${chead("sort", "Parameters", "Configure training parameters", seg2("data-hp", [["simple", "Simple"], ["advanced", "Advanced"]], TAB.hp))}
<div class="st-pills" style="margin-bottom:16px">${Object.entries(PRESETS).map(([k, v]) => `<button class="p-chip ${TR.preset === k ? "active" : ""}" data-preset="${k}">${v.label}</button>`).join("")}${TR.preset === "custom" ? `<button class="p-chip active">Custom</button>` : ""}</div>
<div class="st-two">${slider("epochs", "Epochs", 1, 20, 1)}${slider("max_len", "Context length", 64, 8192, 64)}${slider("learning_rate", "Learning rate", 0.00001, 0.001, 0.00001)}${slider("rank", "Adapter rank", 1, 128, 1)}</div>
${TAB.hp === "advanced" ? `<div class="st-two" style="margin-top:6px">${slider("alpha", "Adapter alpha", 1, 256, 1)}${slider("accumulate", "Gradient accumulation", 1, 64, 1)}${slider("warmup", "Warmup steps", 0, 500, 5)}</div>` : ""}</div>`;
      const preview = `<div class="st-card st-sticky st-preview"><div class="st-row" style="justify-content:space-between"><span class="st-note" style="font-weight:600;color:var(--text-2)">Run preview</span><span class="st-badge ${ready ? "ok" : ""}">${running ? "Running" : ready ? "Ready" : "Not ready"}</span></div>
<h2 class="${TR.model ? "" : "dim"}">${TR.model ? esc(TR.model.split(/[\\/]/).pop().replace(/\.gguf$/i, "")) : "Model pending"}</h2><div class="mono st-note" style="margin:-4px 0 18px">${TR.data ? esc(TR.data.split(/[\\/]/).pop()) : "Dataset pending"}</div>
<div class="st-kv"><span>Method</span><b>${TR.method === "lora" ? "LoRA" : "Cascade"} · r${TR.rank} α${TR.alpha}</b></div><div class="st-kv"><span>Length</span><b>${TR.epochs} epoch${TR.epochs === 1 ? "" : "s"}</b></div><div class="st-kv"><span>Accumulation</span><b>${TR.accumulate}</b></div><div class="st-kv"><span>Context</span><b>${Number(TR.max_len).toLocaleString()}</b></div><div class="st-kv"><span>LR</span><b>${TR.learning_rate}</b></div><div class="st-kv"><span>Settings</span><b>${TR.preset === "custom" ? "Custom" : (PRESETS[TR.preset] || {}).label || "Custom"}</b></div>
<div style="height:14px"></div><div class="st-kv"><span>Hardware</span><b style="white-space:normal;text-align:right">${hw.gpu ? esc(hw.gpu.name) : "CPU"}</b></div>${hw.gpu ? `<div class="st-kv"><span>VRAM</span><b>${Math.round(hw.gpu.vram_bytes / 1073741824)} GiB</b></div>` : ""}${hw.ram_bytes ? `<div class="st-kv"><span>RAM</span><b>${Math.round(hw.ram_bytes / 1073741824)} GiB</b></div>` : ""}
<div style="margin-top:18px">${running ? `<button class="st-ghost danger" style="width:100%;justify-content:center;height:44px" data-tr="stop">Stop training</button>` : `<button class="st-go big" data-tr="start" ${ready ? "" : "disabled"}>${ico("flask", 16)}${ready ? "Start training" : "Choose model and dataset"}</button>`}</div>
<div class="st-row" style="margin-top:10px"><button class="st-link" data-tr="savecfg">Save settings</button><button class="st-link" data-tr="reset">Reset</button></div></div>`;
      body = `<div class="st-train"><div class="st-stack">${model}${dataset}${paramsCard}</div>${preview}</div>`;
    }
    pageEl.innerHTML = `<div class="page-in">${head("Train", "Configure and start training")}${tabs}${body}</div>`;
  },
};
const saveNew = () => mem.set("newModel", { base: NEW.base, repo: NEW.repo, width: NEW.width, layers: NEW.layers, context: NEW.context, data: NEW.data, name: NEW.name, epochs: NEW.epochs, learning_rate: NEW.learning_rate });
pageEl.addEventListener("input", e => {
  if (V.page !== "train") return;
  const f = e.target.closest("[data-nf]");
  if (!f) return;
  const k = f.dataset.nf;
  NEW[k] = ["epochs", "learning_rate", "width", "layers", "context"].includes(k) ? Number(f.value) : f.value.trim();
  if (k !== "prompt") saveNew();
});
pageEl.addEventListener("change", e => {
  if (V.page !== "train") return;
  const f = e.target.closest("[data-nf]");
  if (!f) return;
  const k = f.dataset.nf;
  if (k === "repo" && NEW.repo && !NEW.repo.includes("/")) findArch(NEW.repo);
  else if (["repo", "width", "layers", "context"].includes(k)) loadArch();
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "train") return;
  const b = e.target.closest("[data-nb]"), a = e.target.closest("[data-nm]");
  if (b) { NEW.base = b.dataset.nb; NEW.answer = null; if (/^my-/.test(NEW.name)) NEW.name = "my-" + NEW.base; saveNew(); PAGES.train.paint(); return; }
  if (!a) return;
  const k = a.dataset.nm;
  if (k === "file") { const f = await pick("file", { title: "Choose the training data", filter: "Datasets", ext: ["jsonl", "json", "txt"] }); if (f[0]) { NEW.data = f[0]; saveNew(); PAGES.train.paint(); } return; }
  if (k === "folder") { const f = await pick("folder", { title: "Choose a folder of files" }); if (f[0]) { NEW.data = f[0]; saveNew(); PAGES.train.paint(); } return; }
  if (k === "try") {
    try { NEW.answer = await call("train_base_run", { model: RUN.done, request: { prompt: NEW.prompt } }); } catch (err) { fail(err); }
    PAGES.train.paint();
    return;
  }
  if (k === "start") {
    const L = await newBases();
    if (NEW.base === "hub" && !NEW.arch) await loadArch();
    if (NEW.base === "hub" && !NEW.arch) { toast(NEW.archError || "Pick a hub model first"); return; }
    const preset = NEW.base === "hub" ? NEW.arch : null, base = L.bases.find(p => p.name === NEW.base);
    const schedule = { epochs: NEW.epochs, learning_rate: NEW.learning_rate };
    try {
      if (preset) RUN.id = await call("train_create", { job: { blueprint: Object.assign({}, preset.blueprint, { name: NEW.name }), tokenizer: "", data: NEW.data, output: "", vocab: 0, metadata: {}, schedule } });
      else RUN.id = await call("train_base", { job: { spec: Object.assign({}, base.spec, { name: NEW.name }), data: NEW.data, output: "", tokenizer: "", schedule } });
      Object.assign(RUN, { points: [], last: null, started: Date.now(), done: null, error: null, output: "", model: NEW.base, data: NEW.data, base: preset ? null : NEW.base });
      NEW.answer = null; TAB.view = "run"; PAGES.train.paint();
    } catch (err) { fail(err); }
  }
});
const saveForm = () => mem.set("trainForm", { model: TR.model, data: TR.data, output: TR.output, preset: TR.preset, method: TR.method, rank: TR.rank, alpha: TR.alpha, learning_rate: TR.learning_rate, epochs: TR.epochs, max_len: TR.max_len, accumulate: TR.accumulate, warmup: TR.warmup });
pageEl.addEventListener("input", e => {
  if (V.page !== "train") return;
  const f = e.target.closest("[data-tf]");
  if (!f) return;
  const k = f.dataset.tf;
  TR[k] = ["model", "data", "output"].includes(k) ? f.value : Number(f.value);
  pageEl.querySelectorAll(`[data-tf="${k}"]`).forEach(x => { if (x !== f) x.value = f.value; if (x.type === "range") x.style.setProperty("--p", Math.max(0, Math.min(100, (x.value - x.min) / (x.max - x.min) * 100)) + "%"); });
  if (!["model", "data", "output"].includes(k)) TR.preset = "custom";
  saveForm();
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "train") return;
  const pr = e.target.closest("[data-preset]"), h = e.target.closest("[data-hist]"), a = e.target.closest("[data-tr]");
  const tv = e.target.closest("[data-trv]");
  if (tv) { TAB.view = tv.dataset.trv; PAGES.train.paint(); return; }
  const tb = e.target.closest("[data-tab]"), hb = e.target.closest("[data-hp]");
  if (tb) { TAB.set = tb.dataset.tab; mem.set("trainTab", TAB.set); PAGES.train.paint(); return; }
  if (hb) { TAB.hp = hb.dataset.hp; mem.set("trainHp", TAB.hp); PAGES.train.paint(); return; }
  if (pr) { Object.assign(TR, PRESETS[pr.dataset.preset], { preset: pr.dataset.preset }); delete TR.label; saveForm(); PAGES.train.paint(); return; }
  if (h) { const r = HISTORY[Number(h.dataset.hist)]; B.openPage("export", { model: r.model, adapter: r.output }); return; }
  if (!a) return;
  const k = a.dataset.tr;
  if (k === "distill") { if (B.distillPanel) B.distillPanel(); else toast("Type /distill in a chat to open distillation"); return; }
  if (k === "pickdata") { const f = await pick("file", { title: "Choose a dataset", filter: "Datasets", ext: ["jsonl", "json", "txt", "csv"] }); if (f[0]) { TR.data = f[0]; saveForm(); PAGES.train.paint(); } return; }
  if (k === "pickout") { const f = await pick("save", { title: "Save the adapter as", filter: "GGUF", ext: ["gguf"] }); if (f[0]) { TR.output = f[0]; saveForm(); PAGES.train.paint(); } return; }
  if (k === "export") { B.openPage("export", { model: TR.model, adapter: RUN.done }); return; }
  if (k === "recipes") { B.openPage("data"); return; }
  if (k === "arena") { B.openPage("arena"); return; }
  if (k === "savecfg") { saveForm(); toast("Settings saved"); return; }
  if (k === "reset") { Object.assign(TR, PRESETS.balanced, { preset: "balanced" }); delete TR.label; saveForm(); PAGES.train.paint(); return; }
  if (k === "stop" && !confirm("Stop training?")) return;
  if (k === "stop") { try { await call("train_cancel", { id: RUN.id }); } catch (err) { fail(err); } return; }
  if (k === "start") {
    if (!TR.model || !TR.data) { toast("Pick a base model and a dataset"); return; }
    const output = TR.output || TR.model.replace(/\.gguf$/i, "") + `-${TR.method === "lora" ? "lora" : "adapter"}-${new Date().toISOString().slice(0, 10)}.gguf`;
    const job = { model: TR.model, data: TR.data, output, method: TR.method === "lora" ? "lora" : "cascade", rank: TR.rank, alpha: TR.alpha, schedule: { learning_rate: TR.learning_rate, epochs: TR.epochs, max_len: TR.max_len, accumulate: TR.accumulate, warmup: TR.warmup } };
    try {
      TAB.view = "run"; RUN.id = await call("train_lora", { job }); Object.assign(RUN, { points: [], last: null, started: Date.now(), done: null, error: null, output, model: TR.model, data: TR.data });
      const spin = $("#stTrainSpin"); if (spin) spin.hidden = false;
      PAGES.train.paint();
    } catch (err) { fail(err); }
  }
});
pageEl.addEventListener("change", e => {
  if (V.page !== "train") return;
  if (e.target.matches("[data-tr-method]")) { if (e.target.value !== "distill") { TR.method = e.target.value; saveForm(); PAGES.train.paint(); return; } if (e.target.value === "distill") { e.target.value = TR.method === "lora" ? "lora" : "cascade"; if (B.distillPanel) B.distillPanel(); else toast("Type /distill in a chat to open distillation"); } return; }
  if (e.target.closest("[data-tf]")) PAGES.train.paint();
});
let paintQueued = false;
if (window.__TAURI__ && window.__TAURI__.event) window.__TAURI__.event.listen("cascade://train", ev => {
  const u = ev.payload;
  if (!RUN.id || u.id !== RUN.id) return;
  if (u.progress) { RUN.last = u.progress; RUN.points.push({ loss: u.progress.loss, grad_norm: u.progress.grad_norm, tps: u.progress.tokens_per_second }); if (RUN.points.length > 2000) RUN.points.splice(0, RUN.points.length - 2000); }
  else {
    if (u.done) { RUN.done = u.done; HISTORY.push({ at: Date.now(), model: RUN.model, data: RUN.data, output: u.done, loss: RUN.last && Number.isFinite(RUN.last.loss) ? RUN.last.loss : null }); mem.set("trainHistory", HISTORY.slice(-50)); toast("Training finished"); }
    if (u.error) RUN.error = u.error;
    RUN.id = null;
  }
  const spin = $("#stTrainSpin"); if (spin) spin.hidden = !RUN.id;
  if (V.page === "train" && !paintQueued) { paintQueued = true; requestAnimationFrame(() => { paintQueued = false; if (V.page === "train") PAGES.train.paint(); }); }
});

// ---------------------------------------------------------------- Data Recipes: documents to a dataset
const DR = { tab: mem.get("drTab", "docs"), files: [], mode: "qa", model: "", pairs: 4, chunk: 3000, output: "", busy: false, progress: null, finished: null };
PAGES.data = {
  open() { if (!DR.model && chatModels()[0]) DR.model = chatModels()[0].id; this.paint(); },
  paint() {
    if (DR.tab === "synth") { paintSynth(); return; }
    const ms = chatModels().map(m => [m.id, m.label]), p = DR.progress;
    pageEl.innerHTML = `<div class="page-in">${drTabs()}${head("Data Recipes", "Turn PDFs, Word, PowerPoint, Excel, CSV, JSON, Markdown and text files into a training set. A model writes question-and-answer pairs from each passage, or the passages are kept as plain text for continued pretraining.")}
<div class="st-panel"><h3>1 · Sources</h3>${DR.files.length ? `<div class="st-wrap"><table class="st-table"><tbody>${DR.files.map((f, i) => `<tr><td>${ico("file", 15)}</td><td><div class="st-path" style="max-width:640px" title="${esc(f)}">${esc(f)}</div></td><td><button class="icon-btn" data-dr-rm="${i}">${ico("x", 15)}</button></td></tr>`).join("")}</tbody></table></div>` : `<div class="st-drop">No files yet.</div>`}
<div class="st-row" style="margin-top:10px"><button class="st-ghost" data-dr="add">${ico("file", 15)}Add files</button></div></div>
<div class="st-panel" style="margin-top:14px"><h3>2 · Recipe</h3><div class="st-row" style="margin-bottom:12px"><button class="p-chip ${DR.mode === "qa" ? "active" : ""}" data-dr-mode="qa">Questions and answers</button><button class="p-chip ${DR.mode === "text" ? "active" : ""}" data-dr-mode="text">Plain text</button></div>
<div class="st-two">${DR.mode === "qa" ? field("Model that writes the pairs", `<select data-df="model">${opt(ms, DR.model)}</select>`) + field("Pairs per passage", `<input class="p-input" type="number" min="1" max="20" data-df="pairs" value="${DR.pairs}">`) : ""}${field("Passage size (characters)", `<input class="p-input" type="number" min="500" max="20000" step="500" data-df="chunk" value="${DR.chunk}">`)}</div></div>
<div class="st-panel" style="margin-top:14px"><h3>3 · Output</h3>${field("Save dataset to", `<div class="st-row" style="flex-wrap:nowrap"><input class="p-input" data-df="output" value="${esc(DR.output)}" placeholder="dataset.jsonl"><button class="st-ghost" data-dr="out">${ico("folder", 15)}</button></div>`)}
${p ? `<div style="margin-top:12px"><div class="st-bar"><i style="width:${p.total ? Math.round(p.done / p.total * 100) : 0}%"></i></div><div class="hint" style="margin-top:6px">${p.done} of ${p.total} passages · ${p.pairs} examples${p.file ? " · " + esc(p.file) : ""}</div></div>` : ""}
<div class="st-row" style="margin-top:12px;justify-content:flex-end">${DR.finished ? `<button class="st-ghost" data-dr="train">${ico("train", 15)}Train on it</button>` : ""}<button class="st-go" data-dr="go" ${DR.busy ? "disabled" : ""}>${DR.busy ? "Cooking…" : "Create dataset"}</button></div></div></div>`;
  },
};
// Recipe Studio: a synthetic dataset designed column by column (src/recipes.rs)
const drTabs = () => `<div class="st-row" style="margin-bottom:14px"><button class="p-chip ${DR.tab === "docs" ? "active" : ""}" data-drtab="docs">From documents</button><button class="p-chip ${DR.tab === "synth" ? "active" : ""}" data-drtab="synth">Recipe Studio</button></div>`;
const SYN_KINDS = [["category", "Category"], ["number", "Number"], ["template", "Template"], ["llm", "Model writes"], ["judge", "Model scores"]];
const SYN_START = { rows: 200, seed: 1, model: "", layout: { kind: "chat", prompt: "question", response: "answer" }, keep: { on: true, column: "quality", min: 4 }, columns: [
  { kind: "category", name: "topic", values: "cooking, travel, personal finance, gardening, programming, history", weights: "" },
  { kind: "category", name: "level", values: "beginner, intermediate, expert", weights: "" },
  { kind: "llm", name: "question", system: "", prompt: "Write one realistic question a {{level}} might ask about {{topic}}. Reply with the question only." },
  { kind: "llm", name: "answer", system: "You are a helpful, accurate assistant.", prompt: "{{question}}" },
  { kind: "judge", name: "quality", scale: 5, prompt: "Question: {{question}}\nAnswer: {{answer}}\nHow correct, complete and helpful is the answer?" },
] };
const SYN = Object.assign({ preview: null, busy: false, progress: null, finished: null, output: "", previewing: false }, { recipe: mem.get("synthRecipe", null) || JSON.parse(JSON.stringify(SYN_START)) });
const synSave = () => mem.set("synthRecipe", SYN.recipe);
function synRecipe() {
  const r = SYN.recipe, list = t => String(t || "").split(",").map(x => x.trim()).filter(Boolean);
  const columns = r.columns.map(c => c.kind === "category" ? { kind: "category", name: c.name, values: list(c.values), weights: list(c.weights).map(Number) }
    : c.kind === "number" ? { kind: "number", name: c.name, min: +c.min || 0, max: +c.max || 0, integer: !!c.integer }
    : c.kind === "template" ? { kind: "template", name: c.name, template: c.template || "" }
    : c.kind === "llm" ? { kind: "llm", name: c.name, prompt: c.prompt || "", system: c.system || "" }
    : { kind: "judge", name: c.name, prompt: c.prompt || "", scale: +c.scale || 5 });
  return { columns, rows: Math.max(1, +r.rows || 1), seed: +r.seed || 0, model: r.model || (chatModels()[0] || {}).id || "", layout: r.layout.kind === "chat" ? { kind: "chat", prompt: r.layout.prompt, response: r.layout.response } : { kind: "raw" }, keep_if: r.keep.on && r.keep.column ? [r.keep.column, +r.keep.min || 1] : null };
}
function paintSynth() {
  const r = SYN.recipe, names = r.columns.map(c => [c.name, c.name]), judges = r.columns.filter(c => c.kind === "judge").map(c => [c.name, c.name]), ms = chatModels().map(m => [m.id, m.label]), p = SYN.progress;
  const inp = (i, k, v, ph = "", w = "") => `<input class="p-input" data-syn="${i}" data-sk="${k}" value="${esc(v ?? "")}" placeholder="${esc(ph)}" ${w ? `style="width:${w}"` : ""}>`;
  const area = (i, k, v, ph) => `<textarea class="p-input" data-syn="${i}" data-sk="${k}" rows="2" placeholder="${esc(ph)}" style="width:100%;resize:vertical">${esc(v ?? "")}</textarea>`;
  const body = (c, i) => c.kind === "category" ? `${field("Values, separated by commas", inp(i, "values", c.values, "red, green, blue"))}${field("Weights (optional)", inp(i, "weights", c.weights, "3, 1, 1"))}`
    : c.kind === "number" ? `<div class="st-row" style="gap:10px">${field("From", inp(i, "min", c.min, "0", "90px"))}${field("To", inp(i, "max", c.max, "100", "90px"))}<label class="st-row" style="gap:6px;margin-top:18px"><input type="checkbox" data-syn="${i}" data-sk="integer" ${c.integer ? "checked" : ""}>Whole numbers</label></div>`
    : c.kind === "template" ? field("Text — use {{column}} for other columns", area(i, "template", c.template, "A {{level}} question about {{topic}}"))
    : c.kind === "llm" ? `${field("Prompt — use {{column}} for other columns", area(i, "prompt", c.prompt, "Write a question about {{topic}}"))}${field("System prompt (optional)", inp(i, "system", c.system, "You are…"))}`
    : `${field("What to score — use {{column}}", area(i, "prompt", c.prompt, "How good is {{answer}}?"))}${field("Highest score", inp(i, "scale", c.scale, "5", "90px"))}`;
  const cols = r.columns.map((c, i) => `<div class="st-panel" style="margin-top:10px"><div class="st-row" style="gap:8px;margin-bottom:8px">${inp(i, "name", c.name, "column_name", "180px")}<select class="p-input" data-syn="${i}" data-sk="kind" style="width:150px">${opt(SYN_KINDS, c.kind)}</select><span style="flex:1"></span><button class="icon-btn" data-synact="up" data-i="${i}" title="Move up" ${i ? "" : "disabled"}>↑</button><button class="icon-btn" data-synact="down" data-i="${i}" title="Move down" ${i < r.columns.length - 1 ? "" : "disabled"}>↓</button><button class="icon-btn" data-synact="rm" data-i="${i}" title="Remove">${ico("x", 15)}</button></div>${body(c, i)}</div>`).join("");
  const prev = SYN.preview && SYN.preview.length ? `<div class="st-wrap" style="margin-top:10px"><table class="st-table"><thead><tr>${Object.keys(SYN.preview[0]).map(k => `<th>${esc(k)}</th>`).join("")}</tr></thead><tbody>${SYN.preview.map(row => `<tr>${Object.values(row).map(v => `<td style="max-width:320px;white-space:pre-wrap">${esc(typeof v === "string" ? v.slice(0, 600) : JSON.stringify(v))}</td>`).join("")}</tr>`).join("")}</tbody></table></div>` : "";
  pageEl.innerHTML = `<div class="page-in">${drTabs()}${head("Recipe Studio", "Design a synthetic dataset column by column: sampled values, templates, text a model writes and scores a model gives. Preview a few rows, then make the whole set for training.")}
<div class="st-panel"><h3>1 · Columns</h3><p class="hint" style="margin-top:0">Columns are made top to bottom; a column can use any column above it as {{name}}.</p>${cols}
<div class="st-row" style="margin-top:10px;gap:8px;flex-wrap:wrap">${SYN_KINDS.map(([k, l]) => `<button class="st-ghost" data-synact="add" data-kind="${k}">${ico("plus", 14)}${l}</button>`).join("")}<span style="flex:1"></span><button class="st-ghost" data-synact="reset">Start from the example</button></div></div>
<div class="st-panel" style="margin-top:14px"><h3>2 · Settings</h3><div class="st-two">${field("Model for written and scored columns", `<select class="p-input" data-synr="model">${opt(ms, r.model || (ms[0] || [""])[0])}</select>`)}${field("Rows", `<input class="p-input" type="number" min="1" max="100000" data-synr="rows" value="${r.rows}">`)}
${field("Layout", `<select class="p-input" data-synr="layout">${opt([["chat", "Training pairs (prompt → response)"], ["raw", "Every column"]], r.layout.kind)}</select>`)}${r.layout.kind === "chat" ? field("Prompt and response columns", `<div class="st-row" style="gap:8px"><select class="p-input" data-synr="lp">${opt(names, r.layout.prompt)}</select><select class="p-input" data-synr="lr">${opt(names, r.layout.response)}</select></div>`) : field("Seed", `<input class="p-input" type="number" data-synr="seed" value="${r.seed}">`)}
${judges.length ? field("Keep only good rows", `<div class="st-row" style="gap:8px"><input type="checkbox" data-synr="keep" ${r.keep.on ? "checked" : ""}><select class="p-input" data-synr="kc">${opt(judges, r.keep.column)}</select><span>at least</span><input class="p-input" type="number" data-synr="km" value="${r.keep.min}" style="width:70px"></div>`) : ""}</div>
<div class="st-row" style="margin-top:12px;gap:8px"><button class="st-ghost" data-synact="preview" ${SYN.previewing ? "disabled" : ""}>${SYN.previewing ? "Making 3 rows…" : "Preview 3 rows"}</button></div>${prev}</div>
<div class="st-panel" style="margin-top:14px"><h3>3 · Output</h3>${field("Save dataset to", `<div class="st-row" style="flex-wrap:nowrap"><input class="p-input" data-synout value="${esc(SYN.output)}" placeholder="dataset.jsonl"><button class="st-ghost" data-synact="out">${ico("folder", 15)}Choose</button></div>`)}
${p ? `<div style="margin-top:12px"><div class="st-bar"><i style="width:${p.total ? Math.round(p.done / p.total * 100) : 0}%"></i></div><div class="hint" style="margin-top:6px">${p.done} of ${p.total} rows · ${p.written} kept${p.failed ? ` · ${p.failed} failed` : ""}</div></div>` : ""}
<div class="st-row" style="margin-top:12px;justify-content:flex-end;gap:8px">${SYN.finished ? `<button class="st-ghost" data-synact="train">${ico("train", 15)}Train on it</button>` : ""}${SYN.busy ? `<button class="st-ghost" data-synact="stop">Stop</button>` : ""}<button class="st-go" data-synact="go" ${SYN.busy ? "disabled" : ""}>${SYN.busy ? "Making…" : "Make the dataset"}</button></div></div></div>`;
}
pageEl.addEventListener("input", e => {
  if (V.page !== "data" || DR.tab !== "synth") return;
  const t = e.target, r = SYN.recipe;
  if (t.dataset.syn !== undefined) { const c = r.columns[+t.dataset.syn], k = t.dataset.sk; c[k] = t.type === "checkbox" ? t.checked : t.value; synSave(); if (k === "kind") paintSynth(); return; }
  if (t.dataset.synr) { const k = t.dataset.synr, v = t.type === "checkbox" ? t.checked : t.value;
    if (k === "layout") { r.layout.kind = v; } else if (k === "lp") r.layout.prompt = v; else if (k === "lr") r.layout.response = v; else if (k === "keep") r.keep.on = v; else if (k === "kc") r.keep.column = v; else if (k === "km") r.keep.min = +v; else r[k] = ["rows", "seed"].includes(k) ? +v : v;
    synSave(); if (["layout"].includes(k)) paintSynth(); return; }
  if (t.dataset.synout !== undefined) SYN.output = t.value;
});
pageEl.addEventListener("change", e => { if (V.page === "data" && DR.tab === "synth" && e.target.dataset.sk === "name") paintSynth(); });
pageEl.addEventListener("click", async e => {
  if (V.page !== "data") return;
  const tab = e.target.closest("[data-drtab]");
  if (tab) { DR.tab = tab.dataset.drtab; mem.set("drTab", DR.tab); PAGES.data.paint(); return; }
  const a = e.target.closest("[data-synact]"); if (!a) return;
  const k = a.dataset.synact, i = +a.dataset.i, cols = SYN.recipe.columns;
  if (k === "add") { const kind = a.dataset.kind; let n = kind, j = 1; while (cols.some(c => c.name === n)) n = kind + "_" + ++j; cols.push({ kind, name: n, values: "", weights: "", min: 0, max: 10, template: "", prompt: "", system: "", scale: 5 }); }
  if (k === "rm") cols.splice(i, 1);
  if (k === "up" && i > 0) [cols[i - 1], cols[i]] = [cols[i], cols[i - 1]];
  if (k === "down" && i < cols.length - 1) [cols[i + 1], cols[i]] = [cols[i], cols[i + 1]];
  if (k === "reset") SYN.recipe = JSON.parse(JSON.stringify(SYN_START));
  if (k === "out") { const f = await pick("save", { title: "Save the dataset as", filter: "JSONL", ext: ["jsonl"] }); if (f[0]) SYN.output = f[0]; }
  if (k === "train") { B.openPage("train", { data: SYN.finished }); return; }
  if (k === "stop") { call("synth_stop").catch(() => {}); return; }
  if (k === "preview") { SYN.previewing = true; paintSynth(); try { SYN.preview = await call("synth_preview", { recipe: synRecipe(), rows: 3 }); } catch (err) { fail(err); } SYN.previewing = false; }
  if (k === "go") {
    if (!SYN.output) { toast("Choose where to save the dataset"); return; }
    try { SYN.busy = true; SYN.finished = null; SYN.progress = { done: 0, total: SYN.recipe.rows, written: 0, failed: 0 }; paintSynth(); await call("synth_run", { recipe: synRecipe(), output: SYN.output }); }
    catch (err) { SYN.busy = false; SYN.progress = null; fail(err); }
  }
  synSave(); paintSynth();
});
if (window.__TAURI__ && window.__TAURI__.event) window.__TAURI__.event.listen("cascade://synth", ev => {
  const p = ev.payload;
  if (p.error) { SYN.busy = false; fail(p.error); }
  else if (p.finished) { SYN.busy = false; SYN.finished = p.finished; SYN.progress = p; toast(`Dataset ready: ${p.written} rows`); }
  else SYN.progress = p;
  if (V.page === "data" && DR.tab === "synth") paintSynth();
});
pageEl.addEventListener("input", e => { if (V.page !== "data") return; const f = e.target.closest("[data-df]"); if (f) DR[f.dataset.df] = ["pairs", "chunk"].includes(f.dataset.df) ? Number(f.value) : f.value; });
pageEl.addEventListener("click", async e => {
  if (V.page !== "data") return;
  const m = e.target.closest("[data-dr-mode]"), rm = e.target.closest("[data-dr-rm]"), a = e.target.closest("[data-dr]");
  if (m) { DR.mode = m.dataset.drMode; PAGES.data.paint(); return; }
  if (rm) { DR.files.splice(Number(rm.dataset.drRm), 1); PAGES.data.paint(); return; }
  if (!a) return;
  const k = a.dataset.dr;
  if (k === "add") { const f = await pick("files", { title: "Choose documents", filter: "Documents", ext: ["pdf", "docx", "pptx", "xlsx", "csv", "json", "jsonl", "md", "txt", "html", "htm", "rtf", "odt"] }); DR.files.push(...f.filter(x => !DR.files.includes(x))); PAGES.data.paint(); return; }
  if (k === "out") { const f = await pick("save", { title: "Save the dataset as", filter: "JSONL", ext: ["jsonl"] }); if (f[0]) { DR.output = f[0]; PAGES.data.paint(); } return; }
  if (k === "train") { B.openPage("train", { data: DR.finished }); return; }
  if (k === "go") {
    if (!DR.files.length) { toast("Add at least one file"); return; }
    if (!DR.output) { toast("Choose where to save the dataset"); return; }
    DR.busy = true; DR.finished = null; DR.progress = { done: 0, total: 0, pairs: 0, file: "" }; PAGES.data.paint();
    try { await call("data_recipe", { files: DR.files, output: DR.output, model: DR.mode === "qa" ? DR.model : null, mode: DR.mode, pairs: DR.pairs, chunk_chars: DR.chunk }); }
    catch (err) { DR.busy = false; DR.progress = null; fail(err); PAGES.data.paint(); }
  }
});
if (window.__TAURI__ && window.__TAURI__.event) window.__TAURI__.event.listen("cascade://recipe", ev => {
  const p = ev.payload;
  if (p.error) { DR.busy = false; fail(p.error); }
  else if (p.finished) { DR.busy = false; DR.finished = p.finished; DR.progress = p; toast(`Dataset ready: ${p.pairs} examples`); }
  else DR.progress = p;
  if (V.page === "data") PAGES.data.paint();
});

// ---------------------------------------------------------------- Export
const FORMATS = [["gguf-q4_0", "GGUF Q4_0 · smallest, llama.cpp / LM Studio / Ollama"], ["gguf-q8_0", "GGUF Q8_0 · near lossless"], ["gguf-f16", "GGUF F16 · full quality"], ["hf-f16", "Safetensors F16 · vLLM / Transformers"]];
const EX = { model: "", adapter: "", format: "gguf-q4_0", output: "", busy: false, result: null };
PAGES.export = {
  open(arg) { if (arg) { EX.model = arg.model || EX.model; EX.adapter = arg.adapter || ""; } if (!EX.model && localModels()[0]) EX.model = localModels()[0].info.path; EX.result = null; this.paint(); },
  paint() {
    const ms = localModels().map(m => [m.info.path, m.label]);
    if (EX.model && !ms.some(([p]) => p === EX.model)) ms.unshift([EX.model, EX.model.split(/[\\/]/).pop()]);
    pageEl.innerHTML = `<div class="page-in">${head("Export", "Save a model, or a model with your trained adapter merged in, for llama.cpp, LM Studio, Ollama, vLLM or Transformers.")}
<div class="st-panel">${field("Model", `<div class="st-row" style="flex-wrap:nowrap"><select data-ef="model">${opt(ms, EX.model)}</select><button class="st-ghost" data-ex="pickmodel">${ico("file", 15)}</button></div>`)}
<div style="margin-top:10px">${field("Adapter to merge (optional)", `<div class="st-row" style="flex-wrap:nowrap"><input class="p-input" data-ef="adapter" value="${esc(EX.adapter)}" placeholder="Cascade or LoRA adapter from Train"><button class="st-ghost" data-ex="pickadapter">${ico("file", 15)}</button></div>`)}</div>
<div style="margin-top:10px">${field("Format", `<select data-ef="format">${opt(FORMATS, EX.format)}</select>`)}</div>
<div style="margin-top:10px">${field("Save to", `<div class="st-row" style="flex-wrap:nowrap"><input class="p-input" data-ef="output" value="${esc(EX.output)}" placeholder="model-q4_0.gguf or a folder for safetensors"><button class="st-ghost" data-ex="pickout">${ico("folder", 15)}</button></div>`)}</div>
<div class="st-row" style="margin-top:14px;justify-content:flex-end"><button class="st-go" data-ex="go" ${EX.busy ? "disabled" : ""}>${ico("export", 16)}${EX.busy ? "Exporting…" : "Export"}</button></div>
${EX.result ? `<div class="hint" style="margin-top:10px">Saved: ${esc(EX.result)}</div>` : ""}</div></div>`;
  },
};
pageEl.addEventListener("input", e => { if (V.page !== "export") return; const f = e.target.closest("[data-ef]"); if (f) EX[f.dataset.ef] = f.value; });
pageEl.addEventListener("click", async e => {
  if (V.page !== "export") return;
  const a = e.target.closest("[data-ex]");
  if (!a) return;
  const k = a.dataset.ex;
  if (k === "pickmodel") { const f = await pick("file", { title: "Choose a model", filter: "Models", ext: ["gguf", "safetensors"] }); if (f[0]) { EX.model = f[0]; PAGES.export.paint(); } return; }
  if (k === "pickadapter") { const f = await pick("file", { title: "Choose an adapter", filter: "GGUF", ext: ["gguf"] }); if (f[0]) { EX.adapter = f[0]; PAGES.export.paint(); } return; }
  if (k === "pickout") { const f = EX.format === "hf-f16" ? await pick("folder", { title: "Choose a folder" }) : await pick("save", { title: "Save as", filter: "GGUF", ext: ["gguf"] }); if (f[0]) { EX.output = f[0]; PAGES.export.paint(); } return; }
  if (k !== "go") return;
  if (!EX.model || !EX.output) { toast("Pick a model and where to save it"); return; }
  EX.busy = true; EX.result = null; PAGES.export.paint();
  try {
    let source = EX.model;
    if (EX.adapter.trim()) {
      const merged = EX.output.replace(/(\.gguf)?$/i, "-merged-f16.gguf");
      source = await call("train_merge", { base: EX.model, adapter: EX.adapter, output: merged, strength: null });
    }
    EX.result = await call("model_export", { model: source, output: EX.output, format: EX.format });
    toast("Export finished");
  } catch (err) { fail(err); }
  EX.busy = false; if (V.page === "export") PAGES.export.paint();
});

// ---------------------------------------------------------------- Unsloth-style cards, train tabs, images, profile
document.head.insertAdjacentHTML("beforeend", `<style id="studioStyle2">
.st-field>span,.st-lab{font-size:11.5px;letter-spacing:.06em;text-transform:uppercase;color:var(--text-3);font-weight:650}
.st-lab{display:block;margin-bottom:8px}
.st-uline{display:flex;gap:24px;border-bottom:1px solid var(--line);margin:-6px 0 26px}
.st-uline button{height:38px;font-size:14px;font-weight:550;color:var(--text-3);border-bottom:2px solid transparent;margin-bottom:-1px;display:inline-flex;align-items:center;gap:6px}
.st-uline button.on{color:var(--heading);border-bottom-color:var(--heading)}
.st-livedot{width:7px;height:7px;border-radius:50%;background:var(--accent)}
.st-card{background:var(--muted);border-radius:28px;padding:24px 22px;min-width:0}
.st-bases{display:grid;grid-template-columns:repeat(auto-fill,minmax(210px,1fr));gap:10px;margin-top:6px}
.st-base{display:flex;flex-direction:column;gap:4px;text-align:left;padding:12px 14px;border-radius:14px;border:1.5px solid var(--line);background:var(--panel);cursor:pointer;color:var(--text)}
.st-base span{font-size:12.5px;color:var(--text-2)}
.st-base.on{border-color:var(--accent);box-shadow:0 0 0 3px var(--accent-soft)}
:root[data-cascade-look="studio"]:not([data-cascade-tone="dark"]) .st-card{background:var(--side-bg)}
.st-chead{display:flex;align-items:center;gap:12px;margin-bottom:22px}
.st-chead b{display:block;font-size:14.5px;font-weight:650;color:var(--heading)}
.st-chead small{display:block;font-size:12.5px;color:var(--text-3)}
.st-chead .grow{flex:1;min-width:0}
.st-cico{width:38px;height:38px;border-radius:50%;background:var(--active);display:grid;place-items:center;color:var(--accent);flex:0 0 auto}
.st-in{width:100%;height:38px;border-radius:12px;border:0;background:var(--active);color:var(--text);padding:0 14px;font:inherit;font-size:13.5px;font-weight:550;outline:0}
.st-in:focus{box-shadow:0 0 0 2px var(--ring)}
textarea.st-in{height:auto;min-height:120px;padding:14px;line-height:1.5;resize:vertical;font-weight:450}
.st-pickbtn{display:flex;align-items:center;gap:8px;text-align:left}.st-pickbtn span{flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.st-dashed{width:100%;height:38px;border-radius:12px;border:1.5px dashed var(--line);display:flex;align-items:center;justify-content:center;gap:8px;font-weight:600;font-size:13px;color:var(--text)}
:root[data-cascade-look="studio"][data-cascade-tone="dark"] .st-dashed{border-color:#4a4a4a}
.st-dashed:hover{background:var(--hover)}
.st-seg.sm{padding:3px}.st-seg.sm button{height:32px;padding:0 16px;font-size:13px}
.st-iconbtn.sm{width:38px;height:38px;flex:0 0 auto}
.st-pslider{display:flex;flex-direction:column;gap:6px;margin-bottom:14px}
.st-pslider input[type=range]{-webkit-appearance:none;appearance:none;width:100%;height:5px;border-radius:99px;background:linear-gradient(to right,var(--accent) var(--p),var(--active) var(--p));outline:0}
.st-pslider input[type=range]::-webkit-slider-thumb{-webkit-appearance:none;width:16px;height:16px;border-radius:50%;background:#fff;border:0;cursor:pointer;box-shadow:0 1px 3px rgba(0,0,0,.3)}
.st-pslider input[type=range]::-moz-range-thumb{width:16px;height:16px;border-radius:50%;background:#fff;border:0;cursor:pointer}
.st-num{width:84px;height:28px;border-radius:999px;border:0;background:var(--active);color:var(--text);text-align:right;padding:0 12px;font-family:var(--mono);font-size:12px;font-weight:600;outline:0}
.st-preview{border-radius:28px;padding:22px}
.st-preview h2{font-size:22px;font-weight:600;letter-spacing:-.01em;margin:16px 0 8px;color:var(--heading);overflow-wrap:anywhere}
.st-preview h2.dim{color:var(--text-3)}
.st-preview .st-kv{border:0;padding:6px 0}
.st-preview .st-kv b{font-family:var(--font);font-weight:650;color:var(--heading)}
.st-badge{font-size:11.5px;font-weight:600;padding:3px 10px;border-radius:999px;background:var(--active);color:var(--text-3)}
.st-badge.ok{background:var(--accent-soft);color:var(--accent)}
.st-link{font-size:13px;font-weight:550;color:var(--text-3);padding:4px 6px;border-radius:8px}
.st-link:hover{color:var(--text);background:var(--hover)}
.st-subnav{display:flex;flex-direction:column;gap:1px;padding:2px 0 4px 18px}
.st-subnav[hidden]{display:none}
.st-subnav button{height:30px;display:flex;align-items:center;gap:9px;padding:0 10px;border-radius:9px;font-size:13px;font-weight:550;color:var(--text)}
.st-subnav button:hover{background:var(--hover)}.st-subnav button.on{background:var(--active)}
.st-img{display:grid;grid-template-columns:380px minmax(0,1fr);height:calc(100vh - 56px);margin:-40px -56px -60px}
.st-imgform{border-right:1px solid var(--line);overflow:auto;padding:30px 30px 24px;display:flex;flex-direction:column;gap:14px}
.st-imgform h2{display:flex;align-items:center;gap:10px;font-size:20px;font-weight:600;margin:0;color:var(--heading)}
.st-imgform h2+p{margin:-10px 0 6px;font-size:12.5px;color:var(--text-3)}
.st-imgform .st-go{margin-top:auto;align-self:center;min-width:150px;height:46px}
.st-imgview{overflow:auto;padding:30px;display:flex;flex-direction:column}
.st-imggrid{display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:14px}
.st-imggrid button{border-radius:16px;overflow:hidden;background:var(--muted);aspect-ratio:1;position:relative;outline:0}
.st-imggrid button.sel{box-shadow:0 0 0 3px var(--accent)}
.st-vidgrid{grid-template-columns:repeat(auto-fill,minmax(300px,1fr))}
.st-vidgrid video{width:100%;border-radius:16px;background:#000;aspect-ratio:16/9;object-fit:contain}
.st-imggrid img{width:100%;height:100%;object-fit:cover;display:block}
.st-imgempty{margin:auto;text-align:center;color:var(--text-2);font-size:14px;display:flex;flex-direction:column;align-items:center;gap:14px;max-width:360px}
.st-imgempty .ti{color:var(--text-2)}
.st-stagebox{position:relative;align-self:center;max-width:100%;user-select:none}
.st-stagebox img{max-width:100%;max-height:calc(100vh - 220px);border-radius:16px;display:block}
.st-rect{position:absolute;border:2px solid var(--accent);background:rgba(23,184,117,.15);border-radius:6px;pointer-events:none}
.st-bigstats{display:grid;grid-template-columns:repeat(5,1fr);gap:8px;background:var(--muted);border-radius:22px;padding:20px}
.st-bigstats div{text-align:center}.st-bigstats b{display:block;font-size:22px;font-weight:650;color:var(--heading)}.st-bigstats span{font-size:12.5px;color:var(--text-2)}
.st-custom{width:640px;max-width:calc(100vw - 32px);max-height:calc(100vh - 80px);overflow:auto;background:var(--panel);border-radius:22px;padding:24px 26px;box-shadow:var(--shadow)}
.st-custom h2{font-size:17px;font-weight:600;margin:0 0 4px;color:var(--heading)}
.st-navrow{display:flex;align-items:center;gap:12px;height:40px;padding:0 10px;border-radius:10px;font-size:14px;font-weight:550}
.st-navrow:hover{background:var(--hover)}
.st-navrow .grip{cursor:grab;color:var(--text-3);letter-spacing:-2px}
.st-navrow.drag{opacity:.4}
.st-navbox{background:var(--muted);border-radius:18px;padding:8px;margin-top:14px}
.st-looks{display:flex;flex-wrap:wrap;gap:6px}.st-look{height:28px;padding:0 11px;border-radius:999px;border:1px solid var(--line,transparent);background:var(--active);color:var(--text);font-size:12.5px;font-weight:550}.st-look.on{background:var(--accent);color:#fff}.st-shot{display:grid;grid-template-columns:22px 1fr 30px;gap:8px;align-items:start}.st-shot b{padding-top:9px;font-size:12px;opacity:.7}
.st-imgslider{display:grid;grid-template-columns:90px 1fr 44px;align-items:center;gap:12px;font-size:13px;font-weight:650;color:var(--text)}
.st-imgslider b{text-align:right;font-variant-numeric:tabular-nums}
.st-imgslider input{-webkit-appearance:none;appearance:none;width:100%;height:5px;border-radius:99px;background:linear-gradient(to right,var(--text-2) var(--p),var(--active) var(--p));outline:0}
.st-imgslider input::-webkit-slider-thumb{-webkit-appearance:none;width:16px;height:16px;border-radius:50%;background:#fff;border:0;cursor:pointer;box-shadow:0 1px 3px rgba(0,0,0,.3)}
.st-imgslider input::-moz-range-thumb{width:16px;height:16px;border-radius:50%;background:#fff;border:0;cursor:pointer}
.st-imgmore{border-top:1px solid var(--line);padding-top:12px}
.st-imgmore>summary{cursor:pointer;list-style:none;display:flex;align-items:center;gap:8px;font-size:13.5px;font-weight:650;color:var(--text)}
.st-imgmore>summary::-webkit-details-marker{display:none}
.st-imgmore[open]>summary{margin-bottom:12px}
.st-imgmore>div{margin-bottom:12px}
.st-packs{max-width:640px;margin:auto;width:100%}
.st-packs h3{font-size:20px;font-weight:600;margin:0 0 6px;color:var(--heading)}
.st-pack{display:flex;align-items:center;gap:14px;padding:14px 16px;border-radius:16px;background:var(--muted);margin-top:10px}
.st-pack>div{flex:1;min-width:0}.st-pack b{display:block;font-size:14.5px;font-weight:650}.st-pack small{display:block;color:var(--text-3);font-size:12.5px;margin-top:2px}
@media(max-width:900px){.st-img{grid-template-columns:1fr;height:auto;margin:0}.st-bigstats{grid-template-columns:repeat(2,1fr)}}
</style>`);
Object.entries(IC).forEach(([k, v]) => { if (typeof P === "object") P["st_" + k] = v; });
IC.photo = "<path d=\"M15 8h.01 M3 6a3 3 0 0 1 3 -3h12a3 3 0 0 1 3 3v12a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3z M3 16l5 -5c.928 -.893 2.072 -.893 3 0l5 5 M14 14l1 -1c.928 -.893 2.072 -.893 3 0l3 3\"/>";
IC.movie = "<path d=\"M3 6a2 2 0 0 1 2 -2h14a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2z M8 4v16 M16 4v16 M3 8h5 M3 16h5 M3 12h18 M16 8h5 M16 16h5\"/>";
IC.wave = "<path d=\"M3 12h1 M7 8v8 M11 5v14 M15 9v6 M19 7v10 M21 12h1\"/>";
IC.wand = "<path d=\"M6 21l15 -15l-3 -3l-15 15l3 3 M15 6l3 3 M9 3a2 2 0 0 0 2 2a2 2 0 0 0 -2 2a2 2 0 0 0 -2 -2a2 2 0 0 0 2 -2 M19 13a2 2 0 0 0 2 2a2 2 0 0 0 -2 2a2 2 0 0 0 -2 -2a2 2 0 0 0 2 -2\"/>";
IC.brush = "<path d=\"M3 21v-4a4 4 0 1 1 4 4h-4 M21 3a16 16 0 0 0 -12.8 10.2 M21 3a16 16 0 0 1 -10.2 12.8 M10.6 9a9 9 0 0 1 4.4 4.4\"/>";
IC.user = "<path d=\"M12 12m-9 0a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M12 10m-3 0a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M6.168 18.849a4 4 0 0 1 3.832 -2.849h4a4 4 0 0 1 3.834 2.855\"/>";
IC.layout = "<path d=\"M4 4h16v16h-16z M9 4v16\"/>";
IC.upload = "<path d=\"M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2 -2v-2 M7 9l5 -5l5 5 M12 4v12\"/>";
IC.terminal = "<path d=\"M5 7l5 5l-5 5 M12 19h7\"/>";
["photo", "movie", "wave", "wand", "brush", "user", "layout", "upload"].forEach(k => { if (typeof P === "object") P["st_" + k] = IC[k]; });

// sidebar: Images with its tools, pins and order (Customize sidebar), icons in More, profile menu
TITLES.images = "Images"; TITLES.profile = "Profile";
const imgBtn = document.createElement("button");
imgBtn.className = "sb-item"; imgBtn.dataset.nav = "images"; imgBtn.innerHTML = `${ico("photo")}<span>Images</span>`;
nav.querySelector('[data-nav="library"]').after(imgBtn);
const IMG_TOOLS = [["create", "Create", "wand"], ["edit", "Edit", "edit"], ["inpaint", "Inpaint", "brush"], ["video", "Video", "movie"]];
imgBtn.insertAdjacentHTML("afterend", `<div class="st-subnav" id="stImgSub" hidden>${IMG_TOOLS.map(([k, l, i]) => `<button data-imgtool="${k}">${ico(i, 15)}${l}</button>`).join("")}</div>`);
TITLES.api = "API"; TITLES.audio = "Audio";
const audBtn = document.createElement("button");
audBtn.className = "sb-item"; audBtn.dataset.nav = "audio"; audBtn.innerHTML = `${ico("wave")}<span>Audio</span>`;
imgBtn.after(audBtn);
const apiBtn = document.createElement("button");
apiBtn.className = "sb-item"; apiBtn.dataset.nav = "api"; apiBtn.innerHTML = `${ico("code")}<span>API</span>`;
nav.appendChild(apiBtn);
// The rest of Cascade in the sidebar: Cascade Studio, the shell's pages (Discover, Finance, Health, Academic, Patents,
// Firewall), Cascade Search, the browser and 3D, and the pages in more.js (Portfolio, Extensions, Flows, Safety)
Object.assign(IC, {
  pen: "<path d=\"M20 17v-12c0 -1.121 -.879 -2 -2 -2s-2 .879 -2 2v12l2 2l2 -2z M16 7h4 M18 19h-13a2 2 0 1 1 0 -4h4a2 2 0 1 0 0 -4h-3\"/>",
  compass: "<path d=\"M8 16l2 -6l6 -2l-2 6l-6 2 M12 12m-9 0a9 9 0 1 0 18 0a9 9 0 1 0 -18 0\"/>",
  chart: "<path d=\"M4 19l16 0 M4 15l4 -6l4 2l4 -5l4 4\"/>",
  wallet: "<path d=\"M17 8v-3a1 1 0 0 0 -1 -1h-10a2 2 0 0 0 0 4h12a1 1 0 0 1 1 1v3m0 4v3a1 1 0 0 1 -1 1h-12a2 2 0 0 1 -2 -2v-12 M20 12v4h-4a2 2 0 0 1 0 -4h4\"/>",
  pulse: "<path d=\"M3 12h4.5l1.5 -6l4 12l2 -9l1.5 3h4.5\"/>",
  school: "<path d=\"M22 9l-10 -4l-10 4l10 4l10 -4v6 M6 10.6v5.4a6 3 0 0 0 12 0v-5.4\"/>",
  cert: "<path d=\"M15 15m-3 0a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M13 17.5v4.5l2 -1.5l2 1.5v-4.5 M10 19h-5a2 2 0 0 1 -2 -2v-10c0 -1.1 .9 -2 2 -2h14a2 2 0 0 1 2 2v10a2 2 0 0 1 -1 1.73 M6 9l12 0 M6 12l3 0 M6 15l2 0\"/>",
  world: "<path d=\"M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0 M3.6 9h16.8 M3.6 15h16.8 M11.5 3a17 17 0 0 0 0 18 M12.5 3a17 17 0 0 1 0 18\"/>",
  shield: "<path d=\"M12 3a12 12 0 0 0 8.5 3a12 12 0 0 1 -8.5 15a12 12 0 0 1 -8.5 -15a12 12 0 0 0 8.5 -3\"/>",
  plug: "<path d=\"M9.785 6l8.215 8.215l-2.054 2.054a5.81 5.81 0 1 1 -8.215 -8.215l2.054 -2.054z M4 20l3.5 -3.5 M15 4l-3.5 3.5 M20 9l-3.5 3.5\"/>",
  flow: "<path d=\"M4 6a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M16 18a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M16 6a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M8 6h8 M18 8v8\"/>",
  history: "<path d=\"M12 8l0 4l2 2 M3.05 11a9 9 0 1 1 .5 4m-.5 5v-5h5\"/>",
  bulb: "<path d=\"M3 12h1m8 -9v1m8 8h1m-15.4 -6.4l.7 .7m12.1 -.7l-.7 .7 M9 16a5 5 0 1 1 6 0a3.5 3.5 0 0 0 -1 3a2 2 0 0 1 -4 0a3.5 3.5 0 0 0 -1 -3 M9.7 17l4.6 0\"/>",
  branch: "<path d=\"M7 18m-2 0a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M7 6m-2 0a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M17 6m-2 0a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M7 8l0 8 M9 18h6a2 2 0 0 0 2 -2v-5 M14 14l3 -3l3 3\"/>",
  graph: "<path d=\"M3 19a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M17 19a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M10 5a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M5 17l6 -10 M19 17l-6 -10\"/>",
  note: "<path d=\"M6 4h11a2 2 0 0 1 2 2v12a2 2 0 0 1 -2 2h-11a1 1 0 0 1 -1 -1v-14a1 1 0 0 1 1 -1m3 0v18 M13 8l2 0 M13 12l2 0\"/>",
  puzzle: "<path d=\"M4 7h3a1 1 0 0 0 1 -1v-1a2 2 0 0 1 4 0v1a1 1 0 0 0 1 1h3a1 1 0 0 1 1 1v3a1 1 0 0 0 1 1h1a2 2 0 0 1 0 4h-1a1 1 0 0 0 -1 1v3a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-1a2 2 0 0 0 -4 0v1a1 1 0 0 1 -1 1h-3a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1h1a2 2 0 0 0 0 -4h-1a1 1 0 0 1 -1 -1v-3a1 1 0 0 1 1 -1\"/>",
  users: "<path d=\"M5 7a4 4 0 1 0 8 0a4 4 0 1 0 -8 0 M3 21v-2a4 4 0 0 1 4 -4h4a4 4 0 0 1 4 4v2 M16 3.13a4 4 0 0 1 0 7.75 M21 21v-2a4 4 0 0 0 -3 -3.85\"/>",
  bell: "<path d=\"M10 5a2 2 0 1 1 4 0a7 7 0 0 1 4 6v3a4 4 0 0 0 2 3h-16a4 4 0 0 0 2 -3v-3a7 7 0 0 1 4 -6 M9 17v1a3 3 0 0 0 6 0v-1\"/>",
});
["terminal", "pen", "compass", "chart", "wallet", "pulse", "school", "cert", "world", "shield", "plug", "flow", "history", "search", "cube"].forEach(k => { if (typeof P === "object") P["st_" + k] = IC[k]; });
const EXTRA_NAV = [["editor", "Cascade Studio", "pen"], ["ide", "Cascade IDE", "code"], ["notebooks", "Notebooks", "books"], ["discover", "Discover", "compass"], ["finance", "Finance", "chart"], ["portfolio", "Portfolio", "wallet"], ["health", "Health", "pulse"], ["academic", "Academic", "school"], ["patents", "Patents", "cert"], ["search", "Cascade Search", "search"], ["browser", "Browser", "world"], ["meshes", "3D", "cube"], ["extensions", "Extensions", "plug"], ["flows", "Flows", "flow"], ["firewall", "Firewall", "shield"], ["safety", "Safety", "history"], ["sandboxes", "Sandboxes", "server"], ["helpers", "Helpers", "users"], ["ideas", "Ideas", "bulb"], ["git", "Source control", "branch"], ["graph", "Code graph", "graph"], ["scrapbox", "Scrapbox", "note"], ["mods", "Mods", "puzzle"]];
const NAV_ACTIONS = {
  browser: () => { const b = $("#webBtn"); if (b) { B.closePage(); b.click(); } },
  search: () => call("search_open").catch(fail),
  ide: () => call("ide_open").catch(fail),
  meshes: () => { const b = $("#meshBtn"); if (b) { B.closePage(); b.click(); } else toast("The 3D workspace is still loading"); },
};
EXTRA_NAV.forEach(([id, label]) => { if (!NAV_ACTIONS[id]) TITLES[id] = label; });
EXTRA_NAV.slice().reverse().forEach(([id, label, icon]) => {
  if (nav.querySelector(`[data-nav="${id}"]`)) return;
  const b = document.createElement("button");
  b.className = "sb-item"; b.dataset.nav = id; b.innerHTML = `${ico(icon)}<span>${label}</span>`;
  apiBtn.after(b);
});
nav.addEventListener("click", e => {
  const b = e.target.closest("[data-nav]");
  if (b && NAV_ACTIONS[b.dataset.nav]) { e.stopImmediatePropagation(); NAV_ACTIONS[b.dataset.nav](); }
}, true);
const NAVICON = { lookout: "bell", audio: "wave", api: "code", models: "apps", library: "books", images: "photo", train: "flask", code: "code", data: "data", export: "export", arena: "arena", artifacts: "shape", maps: "layout", routines: "refresh", customize: "edit", ...Object.fromEntries(EXTRA_NAV.map(([id, , i]) => [id, i])) };
const ALL_NAV = ["models", "library", "images", "audio", "editor", "train", "data", "export", "arena", "api", ...EXTRA_NAV.map(([id]) => id).filter(id => id !== "editor"), "artifacts", "maps", "routines", "lookout", "customize"];
// A short sidebar: what people open every day. Everything else lives in More.
const NAV_PINS = { models: true, library: true, images: true, audio: true, editor: true, ide: true };
const NAVPREF = Object.assign({ order: ALL_NAV.slice(), pinned: Object.assign({}, NAV_PINS) }, mem.get("sidebarNav", {}));
// Tabs that no longer exist leave saved orders.
NAVPREF.order = NAVPREF.order.filter(id => ALL_NAV.includes(id));
// Tabs added after the sidebar was customized take their default pin.
ALL_NAV.forEach(id => { if (!NAVPREF.order.includes(id)) { NAVPREF.order.push(id); if (NAV_PINS[id]) NAVPREF.pinned[id] = true; } });
// Routines, Artifacts and Maps came back to the sidebar; pin them once for sidebars customized before.
if (!NAVPREF.v2) { ["routines", "artifacts", "maps"].forEach(id => { NAVPREF.pinned[id] = true; }); NAVPREF.order = NAVPREF.order.filter(id => !["routines", "artifacts", "maps"].includes(id)); NAVPREF.order.splice(Math.max(0, NAVPREF.order.indexOf("train") + 1), 0, "routines", "artifacts", "maps"); NAVPREF.v2 = true; mem.set("sidebarNav", NAVPREF); }
// Decluttered: Train, Routines, Artifacts, Maps and Lookout move to More once, for sidebars customized before.
if (!NAVPREF.v3) { ["train", "routines", "artifacts", "maps", "lookout"].forEach(id => { NAVPREF.pinned[id] = false; }); NAVPREF.v3 = true; mem.set("sidebarNav", NAVPREF); }
const navLabel = id => { const b = nav.querySelector(`[data-nav="${id}"]`); return b ? b.textContent.trim() : id; };
function applyNav() {
  const more = $("#stMore"), sub = $("#stImgSub");
  NAVPREF.order.forEach(id => { const b = nav.querySelector(`[data-nav="${id}"]`); if (!b) return; more.before(b); if (id === "images") more.before(sub); b.classList.toggle("st-more-item", !NAVPREF.pinned[id]); });
  sub.hidden = !(V.page === "images" && NAVPREF.pinned.images);
  groupCreate();
}
// Images, Audio, Cascade Studio and 3D fold into one "Create" row, so the sidebar stays short; it opens on its own
// while one of them is the open page.
const CREATE = ["images", "audio", "editor", "meshes"];
function groupCreate() {
  let head = $("#stCreate");
  const items = NAVPREF.order.filter(id => CREATE.includes(id) && NAVPREF.pinned[id]).map(id => nav.querySelector(`[data-nav="${id}"]`)).filter(Boolean);
  if (items.length < 2) { if (head) head.remove(); nav.querySelectorAll(".st-ingroup").forEach(b => b.classList.remove("st-ingroup")); return; }
  if (!head) {
    head = document.createElement("button");
    head.id = "stCreate"; head.className = "sb-item st-grouphead"; head.innerHTML = `${ico("wand")}<span>Create</span>${ico("chev", 15)}`;
    head.addEventListener("click", e => { e.stopPropagation(); mem.set("createOpen", !mem.get("createOpen", false)); paintCreate(); });
  }
  items[0].before(head);
  let at = head;
  items.forEach(b => { at.after(b); at = b; b.classList.add("st-ingroup"); });
  if (items.includes(nav.querySelector('[data-nav="images"]'))) nav.querySelector('[data-nav="images"]').after($("#stImgSub"));
  paintCreate();
}
function paintCreate() {
  const head = $("#stCreate"); if (!head) return;
  const here = CREATE.includes(V.page) && !pageEl.hidden, open = mem.get("createOpen", false) || here;
  head.classList.toggle("open", open);
  head.classList.toggle("has-active", here && !mem.get("createOpen", false));
  nav.querySelectorAll(".st-ingroup").forEach(b => { b.hidden = !open; });
  const sub = $("#stImgSub"); if (sub && !open) sub.hidden = true;
}
applyNav();
B.applyNav = applyNav;
const moreBtn = $("#stMore"), moreClone = moreBtn.cloneNode(true);
moreBtn.replaceWith(moreClone);
// More is the one place for the rest of Cascade (the title bar's grid button is gone): a two-column grid beside the sidebar.
function closeMore() { const p = $(".st-morepop"); if (p) p.remove(); moreClone.classList.remove("active"); }
moreClone.addEventListener("click", e => {
  e.stopPropagation();
  if ($(".st-morepop")) { closeMore(); return; }
  const items = NAVPREF.order.filter(id => !NAVPREF.pinned[id] && id !== "customize" && nav.querySelector(`[data-nav="${id}"]`));
  const pop = document.createElement("div");
  pop.className = "st-morepop";
  pop.innerHTML = `<div class="st-moregrid">${items.map(id => `<button data-morego="${id}">${ico(NAVICON[id] || "dots", 17)}<span>${esc(navLabel(id))}</span></button>`).join("")}</div><div class="st-morefoot"><button data-morego="@customize">${ico("edit", 15)}<span>Customize sidebar</span></button></div>`;
  document.body.appendChild(pop);
  const r = moreClone.getBoundingClientRect(), h = pop.offsetHeight;
  pop.style.left = (r.right + 8) + "px";
  pop.style.top = Math.max(8, Math.min(r.top, innerHeight - h - 8)) + "px";
  moreClone.classList.add("active");
  pop.addEventListener("click", ev => { const b = ev.target.closest("[data-morego]"); if (!b) return; closeMore(); const id = b.dataset.morego; if (id === "@customize") customizeSidebar(); else go(id); });
});
document.addEventListener("mousedown", e => { if ($(".st-morepop") && !e.target.closest(".st-morepop") && !e.target.closest("#stMore")) closeMore(); });
document.addEventListener("keydown", e => { if (e.key === "Escape") closeMore(); });
{ const grid = $("#appsBtn"); if (grid) grid.remove(); }
function customizeSidebar() {
  const rows = () => NAVPREF.order.filter(id => nav.querySelector(`[data-nav="${id}"]`)).map(id => `<div class="st-navrow" draggable="true" data-navrow="${id}"><span class="grip">⋮⋮</span>${ico(NAVICON[id] || "dots", 17)}<span style="flex:1">${esc(navLabel(id))}</span><span class="p-switch ${NAVPREF.pinned[id] ? "on" : ""}" data-pin="${id}"><i></i></span></div>`).join("");
  openModal(`<section class="st-custom" role="dialog" aria-label="Sidebar navigation"><div class="st-row" style="justify-content:space-between;align-items:flex-start"><div><h2>Sidebar navigation</h2><p class="st-note" style="margin:0">Pin and reorder the sidebar tabs. Unpinned tabs go to the More menu.</p></div><button class="icon-btn" data-close title="Close">${ico("x", 16)}</button></div><div class="st-navbox"><div class="st-navrow" style="color:var(--text-3)"><span class="grip" style="visibility:hidden">⋮⋮</span>${ico("edit", 17)}<span>New chat</span></div><div id="stNavRows">${rows()}</div><div class="st-navrow" style="color:var(--text-3)"><span class="grip" style="visibility:hidden">⋮⋮</span>${ico("dots", 17)}<span>More (${NAVPREF.order.filter(id => !NAVPREF.pinned[id]).length})</span></div></div></section>`);
  const box = $("#stNavRows");
  const save = () => { mem.set("sidebarNav", NAVPREF); applyNav(); B.shell.paintNav(); };
  box.addEventListener("click", e => { const s = e.target.closest("[data-pin]"); if (!s) return; NAVPREF.pinned[s.dataset.pin] = !NAVPREF.pinned[s.dataset.pin]; s.classList.toggle("on"); save(); });
  let dragging = null;
  box.addEventListener("dragstart", e => { dragging = e.target.closest("[data-navrow]"); if (dragging) dragging.classList.add("drag"); });
  box.addEventListener("dragover", e => { e.preventDefault(); const over = e.target.closest("[data-navrow]"); if (!dragging || !over || over === dragging) return; const r = over.getBoundingClientRect(); over[e.clientY < r.top + r.height / 2 ? "before" : "after"](dragging); });
  box.addEventListener("dragend", () => { if (!dragging) return; dragging.classList.remove("drag"); dragging = null; NAVPREF.order = [...box.querySelectorAll("[data-navrow]")].map(r => r.dataset.navrow).concat(NAVPREF.order.filter(id => !box.querySelector(`[data-navrow="${id}"]`))); save(); });
}
B.customizeSidebar = customizeSidebar;
const me = $("#sbMe");
if (me) me.onclick = e => { e.stopPropagation(); popMenu(me, [{ label: "Profile & stats", icon: "st_user", onClick: () => B.openPage("profile") }, { label: "Account", icon: "settings", onClick: () => openSettings("account") }, { label: "Settings", icon: "settings", onClick: () => openSettings() }, { label: "Customize sidebar", icon: "st_edit", onClick: customizeSidebar }, { label: "Take the tour", icon: "st_wand", onClick: () => tour(0) }], { prefer: "top", align: "start" }); };
new MutationObserver(() => { const sub = $("#stImgSub"); if (sub) sub.hidden = !(V.page === "images" && !pageEl.hidden && NAVPREF.pinned.images); paintCreate(); }).observe(pageEl, { attributes: true, attributeFilter: ["hidden"], childList: true });

// ---------------------------------------------------------------- sidebar lists: Recents, Projects and Notebooks share
// one place with small tabs on top instead of three stacked sections, and empty ones say so in a single line
const SBT = { tab: mem.get("sbTab", "recents") };
(function sideLists() {
  const scroll = $(".sb-scroll"), sessions = $('.sb-sec[data-sec="sessions"]'), books = $('.sb-sec[data-sec="notebooks"]');
  if (!scroll || !sessions || !books) return;
  books.insertAdjacentHTML("beforebegin", `<div class="sb-sec" data-sec="projects"><div class="sb-body" id="sbProjects"></div></div>`);
  scroll.insertAdjacentHTML("afterbegin", `<div class="st-sbtabs" id="stSbTabs">${[["recents", "Recents"], ["projects", "Projects"], ["notebooks", "Notebooks"]].map(([id, l]) => `<button data-sbt="${id}">${l}</button>`).join("")}<span class="grow"></span><button class="st-sbadd" data-sbt-add title="New">${ico("plus", 15)}</button></div>`);
  const tabs = $("#stSbTabs");
  tabs.addEventListener("click", async e => {
    const t = e.target.closest("[data-sbt]"), add = e.target.closest("[data-sbt-add]");
    if (t) { SBT.tab = t.dataset.sbt; mem.set("sbTab", SBT.tab); paintLists(); }
    if (add) {
      if (SBT.tab === "projects") B.projectsPage && B.projectsPage();
      else if (SBT.tab === "notebooks") { const b = $("[data-nb-new]"); if (b) b.click(); }
      else $("#newChat") && $("#newChat").click();
    }
  });
  $("#sbProjects").addEventListener("click", e => { const r = e.target.closest("[data-proj]"); if (r) B.openProject(r.dataset.proj); if (e.target.closest("[data-projall]")) B.projectsPage(); });
  paintLists();
})();
async function paintProjects() {
  const box = $("#sbProjects"); if (!box || !B.projects) return;
  let list = B.projects.list();
  if (!list.length && !SBT.loadedProjects) { SBT.loadedProjects = true; list = await B.projects.refresh(); }
  const live = list.filter(p => !p.archived);
  box.innerHTML = live.length ? live.slice(0, 30).map(p => `<button class="sb-row" data-proj="${esc(p.id)}">${ico("folder", 16)}<span>${esc(p.name)}</span></button>`).join("") + `<button class="sb-row st-dim" data-projall>${ico("dots", 16)}<span>All projects</span></button>` : `<div class="sb-empty">No projects · <a href="#" data-projall>New project</a></div>`;
}
function paintLists() {
  const tabs = $("#stSbTabs"); if (!tabs) return;
  tabs.querySelectorAll("[data-sbt]").forEach(b => b.classList.toggle("on", b.dataset.sbt === SBT.tab));
  const show = { recents: "sessions", projects: "projects", notebooks: "notebooks" }[SBT.tab];
  $$(".sb-scroll .sb-sec[data-sec]").forEach(sec => { sec.hidden = sec.dataset.sec !== show; sec.classList.remove("closed"); });
  tabs.querySelector("[data-sbt-add]").title = SBT.tab === "projects" ? "New project" : SBT.tab === "notebooks" ? "New notebook" : "New chat";
  if (SBT.tab === "projects") paintProjects();
}
B.paintSideLists = paintLists;

// Images: draw, edit and inpaint on this computer with Cascade's own engine (SD 1.x/2.x/XL, SD3, FLUX.1), or with the
// picture model of an OpenAI-compatible provider; Video: text to video with Wan 2.1 / 2.2 on this computer
const IMG = { looks: mem.get("imgLooks", []), presets: [], story: false, shots: ["", ""], tool: "create", prompt: mem.get("imgPrompt", ""), negative: mem.get("imgNegative", ""), size: "1024x1024", items: null, sel: null, busy: false, tools: null, rect: null, session: mem.get("imgSession", null),
  models: null, model: mem.get("imgModel", ""), vmodel: mem.get("vidModel", ""), videos: null, set: mem.get("imgSettings", {}), job: null, progress: null, more: false, downloads: {} };
const RATIOS = [["1024x1024", "Square (1:1)"], ["1536x1024", "Landscape (3:2)"], ["1024x1536", "Portrait (2:3)"], ["auto", "Auto"]];
const ASPECTS = [["1:1", "Square (1:1)"], ["4:3", "Landscape (4:3)"], ["3:2", "Landscape (3:2)"], ["16:9", "Wide (16:9)"], ["3:4", "Portrait (3:4)"], ["2:3", "Portrait (2:3)"], ["9:16", "Tall (9:16)"]];
const IMG_SAMPLERS = [["dpm_pp2m", "DPM++ 2M"], ["euler", "Euler"], ["euler_a", "Euler ancestral"], ["heun", "Heun"], ["dpm2", "DPM2"], ["dpm_pp2s_a", "DPM++ 2S ancestral"], ["lcm", "LCM"]];
const IMG_SCHEDULES = [["karras", "Karras"], ["normal", "Normal"], ["trailing", "Trailing"], ["leading", "Leading"]];
const PACKS = [
  { name: "SDXL Turbo", note: "Pictures in 1–4 steps at 512 px; the quickest start on a CPU.", files: [["stabilityai/sdxl-turbo", "sd_xl_turbo_1.0_fp16.safetensors"]] },
  { name: "SD Turbo", note: "The smallest fast model (SD 2.1 Turbo), 512 px.", files: [["stabilityai/sd-turbo", "sd_turbo.safetensors"]] },
  { name: "SDXL Lightning", note: "SDXL quality in 4 steps at 1024 px.", files: [["ByteDance/SDXL-Lightning", "sdxl_lightning_4step.safetensors"]] },
  { name: "Stable Diffusion 1.5", note: "The classic; thousands of community fine-tunes open the same way.", files: [["stable-diffusion-v1-5/stable-diffusion-v1-5", "v1-5-pruned-emaonly.safetensors"]] },
  { name: "FLUX.1 schnell", note: "Top quality in 4 steps; wants a GPU. Q4 transformer, Q4 T5, CLIP-L and the autoencoder.", files: [["city96/FLUX.1-schnell-gguf", "flux1-schnell-Q4_K_S.gguf"], ["city96/t5-v1_1-xxl-encoder-gguf", "t5-v1_1-xxl-encoder-Q4_K_M.gguf"], ["comfyanonymous/flux_text_encoders", "clip_l.safetensors"], ["camenduru/FLUX.1-dev", "ae.safetensors"]] },
  { name: "Wan 2.1 1.3B", video: true, note: "Text to video at 480p, the smallest Wan; about 8 GB of memory. umT5 text encoder (FP8) and the Wan autoencoder.", files: [["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/diffusion_models/wan2.1_t2v_1.3B_fp16.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/text_encoders/umt5_xxl_fp8_e4m3fn_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/vae/wan_2.1_vae.safetensors"]] },
  { name: "Wan 2.2 A14B", video: true, note: "The strongest open video model at 480p–720p; wants a large GPU. High- and low-noise models in FP8.", files: [["Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/diffusion_models/wan2.2_t2v_high_noise_14B_fp8_scaled.safetensors"], ["Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/diffusion_models/wan2.2_t2v_low_noise_14B_fp8_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/text_encoders/umt5_xxl_fp8_e4m3fn_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/vae/wan_2.1_vae.safetensors"]] },
  { name: "Wan 2.2 TI2V 5B", video: true, note: "Text or a first picture to 720p video on one 24 GB GPU, with the Wan 2.2 autoencoder.", files: [["Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/diffusion_models/wan2.2_ti2v_5B_fp16.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/text_encoders/umt5_xxl_fp8_e4m3fn_scaled.safetensors"], ["Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/vae/wan2.2_vae.safetensors"]] },
  { name: "Wan 2.2 I2V A14B", video: true, note: "A picture (and optionally a last one) to video, high- and low-noise models in FP8; wants a large GPU.", files: [["Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/diffusion_models/wan2.2_i2v_high_noise_14B_fp8_scaled.safetensors"], ["Comfy-Org/Wan_2.2_ComfyUI_Repackaged", "split_files/diffusion_models/wan2.2_i2v_low_noise_14B_fp8_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/text_encoders/umt5_xxl_fp8_e4m3fn_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/vae/wan_2.1_vae.safetensors"]] },
  { name: "Wan 2.1 I2V 480p", video: true, note: "A picture to 480p video (14B, FP8) with the CLIP vision model.", files: [["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/diffusion_models/wan2.1_i2v_480p_14B_fp8_e4m3fn.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/clip_vision/clip_vision_h.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/text_encoders/umt5_xxl_fp8_e4m3fn_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/vae/wan_2.1_vae.safetensors"]] },
  { name: "Wan 2.1 FLF2V 720p", video: true, note: "A video between a first and a last picture (14B, FP8).", files: [["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/diffusion_models/wan2.1_flf2v_720p_14B_fp8_e4m3fn.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/clip_vision/clip_vision_h.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/text_encoders/umt5_xxl_fp8_e4m3fn_scaled.safetensors"], ["Comfy-Org/Wan_2.1_ComfyUI_repackaged", "split_files/vae/wan_2.1_vae.safetensors"]] },
  { name: "LTX-2.3 distilled", video: true, note: "Video with its own sound in 8 steps (22B, Q4 GGUF): the video and audio autoencoders, the prompt connectors and Gemma 3 12B, which reads the prompt.", files: [["unsloth/LTX-2.3-GGUF", "distilled/ltx-2.3-22b-distilled-Q4_K_M.gguf"], ["unsloth/LTX-2.3-GGUF", "vae/ltx-2.3-22b-distilled_video_vae.safetensors"], ["unsloth/LTX-2.3-GGUF", "vae/ltx-2.3-22b-distilled_audio_vae.safetensors"], ["unsloth/LTX-2.3-GGUF", "text_encoders/ltx-2.3-22b-distilled_embeddings_connectors.safetensors"], ["unsloth/gemma-3-12b-it-GGUF", "gemma-3-12b-it-Q4_K_M.gguf"]] },
  { name: "LTX-2 dev", video: true, note: "LTX-2 (19B, Q4 GGUF) with guidance for 20–40 steps; slower than distilled, with sound.", files: [["unsloth/LTX-2-GGUF", "ltx-2-19b-dev-Q4_K_M.gguf"], ["unsloth/LTX-2-GGUF", "vae/ltx-2-19b-dev_video_vae.safetensors"], ["unsloth/LTX-2-GGUF", "vae/ltx-2-19b-dev_audio_vae.safetensors"], ["unsloth/LTX-2-GGUF", "text_encoders/ltx-2-19b-dev_embeddings_connectors.safetensors"], ["unsloth/gemma-3-12b-it-GGUF", "gemma-3-12b-it-Q4_K_M.gguf"]] },
  { name: "FLUX.1 dev", note: "FLUX's most detailed model in about 20 steps; wants a GPU.", files: [["city96/FLUX.1-dev-gguf", "flux1-dev-Q4_K_S.gguf"], ["city96/t5-v1_1-xxl-encoder-gguf", "t5-v1_1-xxl-encoder-Q4_K_M.gguf"], ["comfyanonymous/flux_text_encoders", "clip_l.safetensors"], ["camenduru/FLUX.1-dev", "ae.safetensors"]] },
];
const mediaOrigin = /Windows/.test(navigator.userAgent) ? "http://media.localhost/" : "media://localhost/";
const imgSrc = it => `${mediaOrigin}${encodeURIComponent(IMG.session)}/${it.id}`;
const forVideo = () => IMG.tool === "video";
const isVideoFamily = f => f === "wan" || f === "ltx2";
const fits = m => isVideoFamily(m.family) === forVideo();
const curModel = () => forVideo() ? IMG.vmodel : IMG.model;
const setModel = id => { if (forVideo()) { IMG.vmodel = id; mem.set("vidModel", id); } else { IMG.model = id; mem.set("imgModel", id); } };
const localModel = () => (IMG.models || []).find(m => m.id === curModel() && fits(m));
const useProvider = () => !forVideo() && (IMG.model === "provider" || !localModel());
// Sensible settings for a model, from its family and name.
function defaults(m) {
  const n = (m.label + " " + m.files.model).toLowerCase();
  const fast = /turbo|lightning|lcm|hyper|schnell/.test(n);
  const steps = (n.match(/(\d)\s*-?\s*step/) || [])[1];
  switch (m.family) {
    case "sd1": return { side: 512, steps: 25, cfg: 7, sampler: "dpm_pp2m", schedule: "karras" };
    case "sd2": return fast ? { side: 512, steps: 2, cfg: 1, sampler: "euler_a", schedule: "trailing" } : { side: 768, steps: 25, cfg: 7, sampler: "dpm_pp2m", schedule: "karras" };
    case "sdxl": return /turbo/.test(n) ? { side: 512, steps: 2, cfg: 1, sampler: "euler_a", schedule: "trailing" } : fast ? { side: 1024, steps: +(steps || 4), cfg: 1, sampler: "euler", schedule: "trailing" } : { side: 1024, steps: 25, cfg: 6, sampler: "dpm_pp2m", schedule: "karras" };
    case "wan": return { side: 624, steps: 30, cfg: 5, aspect: "16:9", frames: 33 };
    case "ltx2": return /distill/.test(n) ? { side: 768, steps: 8, cfg: 1, aspect: "16:9", frames: 121 } : { side: 768, steps: 30, cfg: 3, aspect: "16:9", frames: 121 };
    case "sd3": return fast ? { side: 1024, steps: 4, cfg: 1, sampler: "euler", schedule: "normal" } : { side: 1024, steps: 28, cfg: 4.5, sampler: "euler", schedule: "normal" };
    default: return { side: 1024, steps: /schnell/.test(n) ? 4 : 20, cfg: 1, guidance: 3.5, sampler: "euler", schedule: "normal" };
  }
}
function settings() {
  const m = localModel();
  const d = m ? defaults(m) : { side: 1024, steps: 20, cfg: 7, sampler: "euler", schedule: "normal" };
  const s = Object.assign({ aspect: d.aspect || "1:1", frames: d.frames || 33, side: d.side, steps: d.steps, cfg: d.cfg, guidance: d.guidance || 3.5, sampler: d.sampler, schedule: d.schedule, seed: "", strength: 0.75 }, (m && IMG.set[m.id]) || {});
  const [a, b] = s.aspect.split(":").map(Number);
  const area = s.side * s.side, unit = m && (m.family === "flux" || m.family === "sd3" || m.family === "wan") ? 16 : 8;
  s.width = Math.round(Math.sqrt(area * a / b) / unit) * unit;
  s.height = Math.round(Math.sqrt(area * b / a) / unit) * unit;
  return s;
}
function saveSetting(k, v) {
  const m = localModel(); if (!m) return;
  IMG.set[m.id] = Object.assign({}, IMG.set[m.id] || {}, { [k]: v });
  mem.set("imgSettings", IMG.set);
}
async function imgSession() {
  if (IMG.session && (S.convs || []).some(c => c.id === IMG.session)) return IMG.session;
  const s = await call("new_session", { mode: "chat", model: null });
  try { await call("rename_session", { id: s.id, title: "Images" }); } catch {}
  IMG.session = s.id; mem.set("imgSession", s.id);
  if (B.refreshSessions) B.refreshSessions().catch(() => {});
  return s.id;
}
async function loadImages() {
  let [tools, models, presets] = await Promise.all([call("media_tools").catch(() => ({ images: false })), call("image_models").catch(() => []), IMG.presets.length ? IMG.presets : call("generation_presets").catch(() => [])]);
  IMG.presets = presets || [];
  IMG.tools = tools || { images: false }; IMG.models = Array.isArray(models) ? models : [];
  models = IMG.models;
  const pictures = models.filter(m => !isVideoFamily(m.family)), videos = models.filter(m => isVideoFamily(m.family));
  if (!IMG.model || (IMG.model !== "provider" && !pictures.some(m => m.id === IMG.model))) IMG.model = pictures[0] ? pictures[0].id : tools.images ? "provider" : "";
  if (!videos.some(m => m.id === IMG.vmodel)) IMG.vmodel = videos[0] ? videos[0].id : "";
  let media = [];
  if (IMG.session) { try { media = await call("media_list", { session_id: IMG.session }); } catch {} }
  IMG.items = media.filter(i => i.kind === "image"); IMG.videos = media.filter(i => i.kind === "video");
  if (!IMG.sel && IMG.items[0]) IMG.sel = IMG.items[IMG.items.length - 1].id;
}
const familyName = { sd1: "SD 1.x", sd2: "SD 2.x", sdxl: "SDXL", sd3: "SD3", flux: "FLUX.1", wan: "Wan", ltx2: "LTX-2" };
function modelMenu(anchor) {
  const list = (IMG.models || []).filter(fits), what = forVideo() ? "video" : "picture";
  const items = [{ header: "On this computer" }, ...list.map(m => ({ label: m.label, hint: familyName[m.family] + (m.missing.length ? " · needs " + m.missing.join(", ") : ""), selected: m.id === curModel(), onClick: () => { setModel(m.id); PAGES.images.paint(); } }))];
  if (!list.length) items.push({ label: `No ${what} models yet`, disabled: true });
  items.push({ sep: 1 });
  if (!forVideo()) items.push({ label: "Provider's image model (online)", selected: IMG.model === "provider", onClick: () => { setModel("provider"); PAGES.images.paint(); } });
  items.push({ label: `Get a ${what} model`, icon: "st_download", onClick: () => { setModel(""); PAGES.images.paint(); } }, { label: "Open a model folder", icon: "st_folder", onClick: () => addPath("folder").then(() => { IMG.models = null; PAGES.images.open(); }) });
  popMenu(anchor, items, { align: "start" });
}
const imgSlider = (k, label, lo, hi, step, v, show = x => x) => `<div class="st-imgslider"><span>${label}</span><input type="range" min="${lo}" max="${hi}" step="${step}" value="${v}" data-imgset="${k}" style="--p:${(v - lo) / (hi - lo) * 100}%"><b data-imgout="${k}">${show(v)}</b></div>`;
function packsHtml() {
  return `<div class="st-packs"><h3>Get a ${forVideo() ? "video" : "picture"} model</h3><p class="st-note">Everything runs on this computer with Cascade's own engine. Models you already have open from <b>Open a model folder</b>; ${forVideo() ? "the umT5 text encoder and the Wan autoencoder" : "FLUX and SD3 parts (text encoders, autoencoder)"} are matched from the same folder.</p>${PACKS.map((p, i) => { if (!!p.video !== forVideo()) return ""; const dl = IMG.downloads[i]; return `<div class="st-pack"><div><b>${esc(p.name)}</b><small>${esc(p.note)}</small></div><button class="st-ghost" data-pack="${i}" ${dl ? "disabled" : ""}>${ico("download", 15)}${dl ? esc(dl) : "Download"}</button></div>`; }).join("")}</div>`;
}
// Higgsfield-style looks: chips for camera moves, effects and styles, added to the prompt.
function looksHtml(groups) {
  const names = { camera: "Camera move", effect: "Effect", style: "Style" };
  return groups.map(g => { const list = IMG.presets.filter(p => p.group === g); return list.length ? `<div><div class="st-lab">${names[g]}</div><div class="st-looks">${list.map(p => `<button class="st-look ${IMG.looks.includes(p.id) ? "on" : ""}" data-look="${esc(p.id)}" title="${esc(p.prompt)}">${esc(p.name)}</button>`).join("")}</div></div>` : ""; }).join("");
}
// The prompt, negative prompt, frames and guidance with the chosen looks added (the engine's presets::apply).
function withLooks(prompt, negative, frames, cfg, groups) {
  const join = (a, b) => !a.trim() ? b : !b.trim() ? a : a.trim().replace(/[,.]+$/, "") + ", " + b;
  let f = 0, c = 0;
  for (const p of IMG.presets.filter(p => IMG.looks.includes(p.id) && groups.includes(p.group))) { prompt = join(prompt, p.prompt); negative = join(negative, p.negative); f = Math.max(f, p.frames); c = Math.max(c, p.cfg); }
  return { prompt, negative, frames: f || frames, cfg: c || cfg };
}
const storyHtml = () => `<div><div class="st-row" style="justify-content:space-between"><div class="st-lab" style="margin:0">Story</div><label class="st-row" style="gap:6px;font-size:13px"><input type="checkbox" data-img="story" ${IMG.story ? "checked" : ""}>Several shots</label></div>${IMG.story ? `<p class="st-note">Each shot starts on the last frame of the one before, so the scene and its people stay the same. The prompt above and the looks apply to every shot.</p>${IMG.shots.map((t, i) => `<div class="st-shot"><b>${i + 1}</b><textarea class="st-in" data-shot="${i}" style="min-height:52px" placeholder="${i ? "Then: she turns and walks into the crowd…" : "First: a woman stands on a rooftop at dawn…"}">${esc(t)}</textarea><button class="st-iconbtn sm" data-unshot="${i}" title="Remove this shot" ${IMG.shots.length < 2 ? "disabled" : ""}>${ico("x", 14)}</button></div>`).join("")}<button class="st-ghost" data-img="addshot" style="height:30px;margin-top:6px" ${IMG.shots.length >= 12 ? "disabled" : ""}>${ico("plus", 14)}Add a shot</button>` : ""}</div>`;
PAGES.images = {
  async open(arg) { if (arg && arg.tool) IMG.tool = arg.tool; this.paint(); await loadImages(); if (V.page === "images") this.paint(); },
  paint() {
    $$("#stImgSub [data-imgtool]").forEach(b => b.classList.toggle("on", b.dataset.imgtool === IMG.tool));
    const tool = IMG_TOOLS.find(t => t[0] === IMG.tool), items = IMG.items || [], sel = items.find(i => i.id === IMG.sel);
    const needsPic = IMG.tool === "edit" || IMG.tool === "inpaint";
    const m = localModel(), provider = useProvider() && IMG.model === "provider", s = settings();
    const ready = IMG.prompt.trim() && (!forVideo() || !m || m.picture !== "required" || IMG.vfirst) && (!needsPic || sel) && (IMG.tool !== "inpaint" || IMG.rect) && (provider || (m && !m.missing.length));
    const local = m && !provider && forVideo() ? `
<div><div class="st-lab">Aspect ratio</div><select class="st-in" data-imgset="aspect">${opt(ASPECTS, s.aspect)}</select></div>
<div><div class="st-lab">Resolution</div><select class="st-in" data-imgset="side">${opt([[624, "480p"], [960, "720p"]].map(([v, l]) => [String(v), v === s.side ? `${l} · ${s.width}×${s.height}` : l]), String(s.side))}</select></div>
${m.picture ? `<div><div class="st-lab">Start frame${m.picture === "optional" ? " (optional)" : ""}</div><div class="st-row" style="flex-wrap:nowrap"><select class="st-in" data-img="vfirst">${opt([["", m.picture === "optional" ? "None: from the prompt only" : "Pick a picture"], ...items.map(i => [i.id, i.title || i.id])], IMG.vfirst || "")}</select><button class="st-iconbtn sm" data-img="add" title="Add a picture from this computer">${ico("upload", 15)}</button></div></div>${m.picture === "required" ? `<div><div class="st-lab">End frame (optional)</div><select class="st-in" data-img="vlast">${opt([["", "None"], ...items.map(i => [i.id, i.title || i.id])], IMG.vlast || "")}</select></div>` : ""}` : ""}
${looksHtml(["camera", "effect", "style"])}
${storyHtml()}
${imgSlider("frames", "Frames", 5, 81, 4, s.frames, v => `${v} · ${(v / 16).toFixed(1)} s`)}
${imgSlider("steps", "Steps", 1, 60, 1, s.steps)}
${imgSlider("cfg", "Guidance", 1, 15, 0.5, s.cfg)}
<div><div class="st-lab">Seed</div><input class="st-in" data-imgset="seed" value="${esc(s.seed)}" placeholder="Random if empty" inputmode="numeric"></div>
<details class="st-imgmore" ${IMG.more ? "open" : ""}><summary>${ico("dots", 15)}Advanced</summary><div><div class="st-lab">Negative prompt</div><textarea class="st-in" data-img="negative" style="min-height:70px" placeholder="What to keep out of the video">${esc(IMG.negative)}</textarea></div></details>` : m && !provider ? `
${IMG.tool === "create" ? `<div><div class="st-lab">Aspect ratio</div><select class="st-in" data-imgset="aspect">${opt(ASPECTS, s.aspect)}</select></div>
<div><div class="st-lab">Resolution</div><select class="st-in" data-imgset="side">${opt([[512, "512 px"], [640, "640 px"], [768, "768 px"], [896, "896 px"], [1024, "1024 px"], [1280, "1280 px"], [1536, "1536 px"]].map(([v, l]) => [String(v), `${l} · ${v === s.side ? s.width + "×" + s.height : ""}`.replace(/ · $/, "")]), String(s.side))}</select></div>${looksHtml(["style"])}` : imgSlider("strength", "Strength", 0.05, 1, 0.05, s.strength, v => (+v).toFixed(2))}
${imgSlider("steps", "Steps", 1, 60, 1, s.steps)}
${m.family === "flux" ? imgSlider("guidance", "Guidance", 1, 10, 0.5, s.guidance) : imgSlider("cfg", "Guidance", 1, 15, 0.5, s.cfg)}
<div><div class="st-lab">Seed</div><input class="st-in" data-imgset="seed" value="${esc(s.seed)}" placeholder="Random if empty" inputmode="numeric"></div>
<details class="st-imgmore" ${IMG.more ? "open" : ""}><summary>${ico("dots", 15)}Advanced</summary>
${m.family === "flux" ? "" : `<div><div class="st-lab">Negative prompt</div><textarea class="st-in" data-img="negative" style="min-height:70px" placeholder="What to keep out of the picture">${esc(IMG.negative)}</textarea></div>`}
${m.family === "sd3" || m.family === "flux" ? "" : `<div><div class="st-lab">Sampler</div><select class="st-in" data-imgset="sampler">${opt(IMG_SAMPLERS, s.sampler)}</select></div><div><div class="st-lab">Schedule</div><select class="st-in" data-imgset="schedule">${opt(IMG_SCHEDULES, s.schedule)}</select></div>`}
</details>` : provider ? `${IMG.tool === "create" ? `<div><div class="st-lab">Aspect ratio</div><select class="st-in" data-img="size">${opt(RATIOS, IMG.size)}</select></div>` : ""}<p class="st-note">Pictures come from the image model of your OpenAI-compatible provider and are saved on this computer.</p>` : "";
    const pick = needsPic ? `<div><div class="st-lab">Picture</div><div class="st-row" style="flex-wrap:nowrap"><button class="st-in st-pickbtn" data-img="pick">${ico("photo", 15)}<span>${sel ? esc(sel.title) : "Pick one on the right"}</span></button><button class="st-iconbtn sm" data-img="add" title="Add a picture from this computer">${ico("upload", 15)}</button></div>${IMG.tool === "inpaint" ? `<p class="st-note" style="margin-top:8px">${IMG.rect ? "Area chosen. Drag again to change it." : "Drag a box over the area to change."}</p>` : ""}</div>` : "";
    const warn = m && !provider && m.missing.length ? `<p class="st-note" style="color:#d97706">This model still needs ${esc(m.missing.join(", "))}. Put the file in the same folder, or download FLUX.1 parts below.</p>` : "";
    const p = IMG.progress;
    const form = `<button class="st-model st-imgmodel" data-img="model" style="align-self:flex-start;margin:-6px 0 6px -10px"><span>${provider ? "Provider's image model" : m ? esc(m.label) : forVideo() ? "Select video model" : "Select image model"}</span>${ico("chev", 16)}</button>
<h2>${ico(tool[2], 20)}${{ create: "Create images", edit: "Edit an image", inpaint: "Inpaint", video: "Create video" }[IMG.tool]}</h2><p>${{ create: "Generate a new image from a prompt", edit: "Change a picture by describing what should be different", inpaint: "Drag a box on the picture, then describe what goes there", video: "Generate a short video from a prompt" }[IMG.tool]}</p>
<div><div class="st-lab">Prompt</div><textarea class="st-in" data-img="prompt" placeholder="${IMG.tool === "video" ? "A red fox trotting through fresh snow in a pine forest, soft morning light…" : IMG.tool === "create" ? "A cozy wooden cabin on a snowy mountain at dusk, warm light in the windows…" : "Make the sky stormy…"}">${esc(IMG.prompt)}</textarea></div>
${pick}${local}${warn}
${IMG.busy && p ? `<div><div class="st-bar"><i style="width:${p.total ? Math.round(p.done / p.total * 100) : 4}%"></i></div><p class="st-note" style="margin-top:6px">${esc(p.stage)}${p.total ? ` · ${p.done}/${p.total}` : ""}</p></div>` : ""}
${IMG.busy && IMG.job ? `<button class="st-ghost" data-img="stop" style="align-self:center">Stop</button>` : `<button class="st-go" data-img="go" ${IMG.busy || !ready ? "disabled" : ""}>${IMG.busy ? "Working…" : IMG.tool === "create" || IMG.tool === "video" ? "Generate" : "Apply"}</button>`}`;
    let view;
    const vids = IMG.videos || [];
    if (!curModel() && IMG.models !== null) view = packsHtml();
    else if (forVideo()) view = vids.length ? `<div class="st-imggrid st-vidgrid">${vids.slice().reverse().map(i => `<video src="${imgSrc(i)}" title="${esc(i.prompt || i.title)}" controls loop muted playsinline preload="metadata"></video>`).join("")}</div>` : `<div class="st-imgempty">${ico("movie", 46)}<span>${IMG.videos === null ? "Loading…" : m ? "Your videos appear here." : "Select a video model to start"}</span>${!m && IMG.models !== null ? `<button class="st-ghost" data-img="packs">${ico("download", 15)}Get a video model</button>` : ""}</div>`;
    else if (provider && IMG.tools && !IMG.tools.images) view = `<div class="st-imgempty">${ico("photo", 46)}<span>Add an OpenAI provider under Settings → Models & API, or pick a model on this computer.</span><button class="st-ghost" data-img="providers">Open Models & API</button></div>`;
    else if (needsPic && sel) view = `<div class="st-stagebox" id="stStage"><img src="${imgSrc(sel)}" alt="" draggable="false">${IMG.rect ? `<div class="st-rect" style="left:${IMG.rect.x * 100}%;top:${IMG.rect.y * 100}%;width:${IMG.rect.w * 100}%;height:${IMG.rect.h * 100}%"></div>` : ""}</div>${items.length > 1 ? `<div class="st-imggrid" style="margin-top:20px;grid-template-columns:repeat(auto-fill,minmax(90px,1fr))">${items.slice().reverse().map(i => `<button class="${i.id === IMG.sel ? "sel" : ""}" data-imgsel="${esc(i.id)}"><img src="${imgSrc(i)}" alt="" loading="lazy"></button>`).join("")}</div>` : ""}`;
    else if (items.length) view = `<div class="st-imggrid">${items.slice().reverse().map(i => `<button class="${i.id === IMG.sel ? "sel" : ""}" data-imgsel="${esc(i.id)}" title="${esc(i.prompt || i.title)}"><img src="${imgSrc(i)}" alt="" loading="lazy"></button>`).join("")}</div>`;
    else view = `<div class="st-imgempty">${ico("photo", 46)}<span>${IMG.items === null ? "Loading…" : needsPic ? "Add a picture to start." : m ? "Your pictures appear here." : "Select an image model to start"}</span>${!m && !provider && IMG.models !== null ? `<button class="st-ghost" data-img="packs">${ico("download", 15)}Get a picture model</button>` : ""}</div>`;
    const focus = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.img || document.activeElement.dataset.imgset : null;
    pageEl.innerHTML = `<div class="st-img"><div class="st-imgform">${form}</div><div class="st-imgview">${view}</div></div>`;
    if (focus) { const el = pageEl.querySelector(`[data-img="${focus}"],[data-imgset="${focus}"]`); if (el && el.focus) { el.focus(); if (el.setSelectionRange && el.value != null) el.setSelectionRange(el.value.length, el.value.length); } }
  },
};
pageEl.addEventListener("input", e => {
  if (V.page !== "images") return;
  const k = e.target.dataset.img, set = e.target.dataset.imgset;
  if (k === "prompt") { IMG.prompt = e.target.value; mem.set("imgPrompt", IMG.prompt); const g = pageEl.querySelector('[data-img="go"]'); if (g) { const m = localModel(), provider = useProvider() && IMG.model === "provider"; g.disabled = IMG.busy || !IMG.prompt.trim() || ((IMG.tool === "edit" || IMG.tool === "inpaint") && !IMG.sel) || (IMG.tool === "inpaint" && !IMG.rect) || !(provider || (m && !m.missing.length)); } }
  if (e.target.dataset.shot != null) { IMG.shots[+e.target.dataset.shot] = e.target.value; return; }
  if (k === "story") { IMG.story = e.target.checked; PAGES.images.paint(); return; }
  if (k === "negative") { IMG.negative = e.target.value; mem.set("imgNegative", IMG.negative); }
  if (k === "size") IMG.size = e.target.value;
  if (k === "vfirst" || k === "vlast") { IMG[k] = e.target.value; PAGES.images.paint(); return; }
  if (set) {
    const v = e.target.type === "range" || set === "side" ? +e.target.value : e.target.value;
    saveSetting(set, v);
    if (e.target.type === "range") { e.target.style.setProperty("--p", (v - e.target.min) / (e.target.max - e.target.min) * 100 + "%"); const out = pageEl.querySelector(`[data-imgout="${set}"]`); if (out) out.textContent = set === "strength" ? v.toFixed(2) : set === "frames" ? `${v} · ${(v / 16).toFixed(1)} s` : v; }
  }
});
pageEl.addEventListener("change", e => { if (V.page === "images" && ["aspect", "side"].includes(e.target.dataset.imgset)) PAGES.images.paint(); });
pageEl.addEventListener("toggle", e => { if (V.page === "images" && e.target.matches(".st-imgmore")) IMG.more = e.target.open; }, true);
$("#stImgSub").addEventListener("click", e => { const b = e.target.closest("[data-imgtool]"); if (!b) return; e.stopPropagation(); IMG.tool = b.dataset.imgtool; IMG.rect = null; if (V.page !== "images") B.openPage("images"); else PAGES.images.paint(); });
if (window.__TAURI__ && window.__TAURI__.event) {
  window.__TAURI__.event.listen("cascade://imagegen", ev => { const p = ev.payload; if (!IMG.job || p.id !== IMG.job) return; IMG.progress = p; if (V.page === "images") PAGES.images.paint(); });
  window.__TAURI__.event.listen("cascade://download", ev => {
    const p = ev.payload, i = Object.keys(IMG.downloads).find(k => (IMG.dlIds || {})[k] && IMG.dlIds[k].includes(p.id));
    if (i == null) return;
    if (p.kind === "progress") IMG.downloads[i] = p.total ? Math.floor(p.written * 100 / p.total) + "%" : Math.round(p.written / 1048576) + " MB";
    else { IMG.dlIds[i] = IMG.dlIds[i].filter(x => x !== p.id); if (p.kind === "error") fail(p.error || "Download failed"); if (!IMG.dlIds[i].length) { delete IMG.downloads[i]; toast(PACKS[i].name + " is ready"); IMG.models = null; loadImages().then(() => V.page === "images" && PAGES.images.paint()); } }
    if (V.page === "images") PAGES.images.paint();
  });
}
pageEl.addEventListener("click", async e => {
  if (V.page !== "images") return;
  const s = e.target.closest("[data-imgsel]"), a = e.target.closest("[data-img]"), pk = e.target.closest("[data-pack]");
  const lk = e.target.closest("[data-look]"), us = e.target.closest("[data-unshot]");
  if (lk) { const id = lk.dataset.look; IMG.looks = IMG.looks.includes(id) ? IMG.looks.filter(x => x !== id) : [...IMG.looks, id]; mem.set("imgLooks", IMG.looks); PAGES.images.paint(); return; }
  if (us) { IMG.shots.splice(+us.dataset.unshot, 1); PAGES.images.paint(); return; }
  if (a && a.dataset.img === "addshot") { IMG.shots.push(""); PAGES.images.paint(); return; }
  if (s) { IMG.sel = s.dataset.imgsel; IMG.rect = null; if (IMG.tool === "create") { IMG.tool = "edit"; } PAGES.images.paint(); return; }
  if (pk) {
    const i = +pk.dataset.pack; IMG.dlIds = IMG.dlIds || {}; IMG.dlIds[i] = []; IMG.downloads[i] = "Starting…"; PAGES.images.paint();
    const have = new Set((IMG.models || []).flatMap(m => Object.values(m.files)).filter(Boolean).map(f => String(f).split(/[\\/]/).pop()));
    for (const [repo, file] of PACKS[i].files) { if (have.has(file.split("/").pop())) continue; try { IMG.dlIds[i].push(await call("download_model", { repo, file, save_as: null })); } catch (err) { if (!String(err).includes("already")) fail(err); } }
    if (!IMG.dlIds[i].length) { delete IMG.downloads[i]; toast("Already on this computer"); PAGES.images.paint(); }
    return;
  }
  if (!a || a.tagName === "TEXTAREA" || a.tagName === "SELECT" || a.tagName === "INPUT") return;
  const k = a.dataset.img;
  if (k === "model") { modelMenu(a); return; }
  if (k === "packs") { setModel(""); PAGES.images.paint(); return; }
  if (k === "providers") { SD.sub.models = "providers"; openSettings("models"); return; }
  if (k === "add") { try { const sid = await imgSession(); const it = await call("media_add", { session_id: sid }); if (it) { await loadImages(); if (forVideo()) IMG.vfirst = it.id; else IMG.sel = it.id; PAGES.images.paint(); } } catch (err) { fail(err); } return; }
  if (k === "stop") { if (IMG.job) call("image_cancel", { id: IMG.job }).catch(() => {}); return; }
  if (k !== "go") return;
  if (!IMG.prompt.trim()) { toast("Write a prompt first"); return; }
  IMG.busy = true; IMG.progress = { stage: "Starting", done: 0, total: 0 }; PAGES.images.paint();
  try {
    const sid = await imgSession();
    let it;
    if (forVideo()) {
      const m = localModel(), st = settings();
      IMG.job = "vid-" + Date.now().toString(36);
      const fps = m.family === "ltx2" ? 24 : 16, seed = /^\d+$/.test(String(st.seed).trim()) ? +st.seed : 0;
      const shots = IMG.shots.map(t => t.trim()).filter(Boolean);
      if (IMG.story && shots.length) {
        // The engine adds the looks to every shot itself, so the prompt goes as written.
        const l = withLooks("", "", st.frames, st.cfg, ["camera", "effect", "style"]), userSet = IMG.set[m.id] || {};
        const options = { prompt: IMG.prompt, negative: IMG.negative, width: st.width, height: st.height, steps: st.steps, cfg: userSet.cfg != null ? st.cfg : l.cfg, frames: userSet.frames != null ? st.frames : l.frames, fps, seed };
        it = await call("video_story", { story: { id: IMG.job, session_id: sid, files: m.files, options, source: (m.picture && IMG.vfirst) || null, region: null, style: IMG.looks, shots: shots.map(prompt => ({ prompt })) } });
      } else {
        const l = withLooks(IMG.prompt, IMG.negative, st.frames, st.cfg, ["camera", "effect", "style"]);
        const userSet = (IMG.set[m.id] || {});
        const options = { prompt: l.prompt, negative: l.negative, width: st.width, height: st.height, steps: st.steps, cfg: userSet.cfg != null ? st.cfg : l.cfg, frames: userSet.frames != null ? st.frames : l.frames, fps, seed };
        it = await call("video_generate", { job: { id: IMG.job, session_id: sid, files: m.files, options, source: (m.picture && IMG.vfirst) || null, last: (m.picture === "required" && IMG.vlast) || null, region: null } });
      }
      await loadImages(); toast("Video ready");
      it = null;
    } else if (IMG.model === "provider") {
      it = IMG.tool === "create" ? await call("media_create", { session_id: sid, prompt: IMG.prompt, size: IMG.size }) : await call("media_edit", { session_id: sid, id: IMG.sel, prompt: IMG.prompt, region: IMG.tool === "inpaint" ? IMG.rect : null });
    } else {
      const m = localModel(), st = settings();
      IMG.job = "img-" + Date.now().toString(36);
      const l = IMG.tool === "create" ? withLooks(IMG.prompt, IMG.negative, 0, 0, ["style"]) : { prompt: IMG.prompt, negative: IMG.negative };
      const options = { prompt: l.prompt, negative: m.family === "flux" ? "" : l.negative, width: IMG.tool === "create" ? st.width : 0, height: IMG.tool === "create" ? st.height : 0, steps: st.steps, cfg: st.cfg, guidance: st.guidance, sampler: st.sampler, schedule: st.schedule, seed: /^\d+$/.test(String(st.seed).trim()) ? +st.seed : 0, strength: IMG.tool === "inpaint" ? 1 : st.strength };
      const r = IMG.rect;
      it = await call("image_generate", { job: { id: IMG.job, session_id: sid, files: m.files, options, source: IMG.tool === "create" ? null : IMG.sel, region: IMG.tool === "inpaint" && r ? [r.x, r.y, r.w, r.h] : null } });
    }
    if (it) { await loadImages(); IMG.sel = it.id; IMG.rect = null; toast(IMG.tool === "create" ? "Picture ready" : "Edit ready"); }
  } catch (err) { if (!/stopped/.test(String(err))) fail(err); else toast("Stopped"); }
  IMG.busy = false; IMG.job = null; IMG.progress = null; if (V.page === "images") PAGES.images.paint();
});
pageEl.addEventListener("pointerdown", e => {
  if (V.page !== "images" || IMG.tool !== "inpaint") return;
  const stage = e.target.closest("#stStage"); if (!stage) return;
  e.preventDefault();
  const r = stage.getBoundingClientRect(), x0 = (e.clientX - r.left) / r.width, y0 = (e.clientY - r.top) / r.height;
  const clamp = v => Math.max(0, Math.min(1, v));
  let box = stage.querySelector(".st-rect");
  if (!box) { box = document.createElement("div"); box.className = "st-rect"; stage.appendChild(box); }
  const move = ev => { const x1 = clamp((ev.clientX - r.left) / r.width), y1 = clamp((ev.clientY - r.top) / r.height); IMG.rect = { x: Math.min(x0, x1), y: Math.min(y0, y1), w: Math.abs(x1 - x0), h: Math.abs(y1 - y0) }; Object.assign(box.style, { left: IMG.rect.x * 100 + "%", top: IMG.rect.y * 100 + "%", width: IMG.rect.w * 100 + "%", height: IMG.rect.h * 100 + "%" }); };
  const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); if (!IMG.rect || IMG.rect.w < .02 || IMG.rect.h < .02) IMG.rect = null; PAGES.images.paint(); };
  window.addEventListener("pointermove", move); window.addEventListener("pointerup", up);
});

// Profile: name, picture and stats counted from the chats on this computer
// Your stats from the chats on this computer: totals, streaks and the models used most.
function profileStats() {
  const a = (typeof SD === "object" && SD.acct) || {}, convs = S.convs || [];
  const key = t => new Date(t).toDateString(), back = (d, n) => { const c = new Date(d); c.setDate(c.getDate() - n); return c; };
  const perDay = {}; convs.forEach(c => { if (c.updated) { const k = key(c.updated); perDay[k] = (perDay[k] || 0) + 1; } });
  const days = Object.keys(perDay).map(k => new Date(k)).sort((x, y) => x - y);
  let longest = 0, run = 0; days.forEach((d, i) => { run = i && Math.round((d - days[i - 1]) / 86400000) === 1 ? run + 1 : 1; longest = Math.max(longest, run); });
  let current = 0, cur = new Date(); if (!perDay[key(cur)]) cur = back(cur, 1); while (perDay[key(cur)]) { current++; cur = back(cur, 1); }
  const peak = Math.max(0, ...Object.values(perDay));
  const models = {}; convs.forEach(c => { if (c.model) models[c.model] = (models[c.model] || 0) + 1; });
  const top = Object.entries(models).sort((x, y) => y[1] - x[1]).slice(0, 5), most = top[0] ? top[0][1] : 1;
  return `<h3 style="margin:0 0 4px;font-size:16px;font-weight:600;color:var(--heading)">Your stats</h3><p class="st-note" style="margin:0 0 14px">Counted from the chats on this computer, by the day each one was last used. Nothing is sent anywhere.</p>
<div class="st-bigstats"><div><b>${convs.length}</b><span>Chats</span></div><div><b>${convs.filter(c => c.mode === "code").length}</b><span>Code sessions</span></div><div><b>${peak}</b><span>Peak day</span></div><div><b>${current} day${current === 1 ? "" : "s"}</b><span>Current streak</span></div><div><b>${longest} day${longest === 1 ? "" : "s"}</b><span>Longest streak</span></div></div>
<div class="st-two" style="margin-top:14px"><div class="st-card" style="border-radius:22px"><b style="font-size:14px">Activity insights</b><div class="st-kv" style="margin-top:12px"><span>Total chats</span><b>${convs.length}</b></div><div class="st-kv"><span>Pinned</span><b>${convs.filter(c => c.pinned).length}</b></div><div class="st-kv"><span>In projects</span><b>${convs.filter(c => c.project).length}</b></div><div class="st-kv"><span>Models on this computer</span><b>${localModels().length}</b></div></div>
<div class="st-card" style="border-radius:22px"><b style="font-size:14px">Most used models</b><p class="st-note" style="margin:2px 0 12px">Ranked by chats</p>${top.length ? top.map(([id, n], i) => `<div style="margin-bottom:10px"><div class="st-row" style="justify-content:space-between;font-size:13px"><span>${i + 1}&nbsp;&nbsp;<b>${esc((MODELS.find(m => m.id === id) || {}).label || id.replace(/^local:/, ""))}</b></span><span class="st-note">${n} chat${n === 1 ? "" : "s"}</span></div><div class="st-bar" style="height:5px;margin-top:6px"><i style="width:${n / most * 100}%"></i></div></div>`).join("") : `<p class="st-note">No chats yet.</p>`}</div></div></div>`;
}
PAGES.profile = {
  open() { this.paint(); },
  paint() {
    const a = (typeof SD === "object" && SD.acct) || {};
    pageEl.innerHTML = `<div class="page-in" style="max-width:980px">${head("Profile", "How your profile appears in Cascade.")}
<div class="st-row" style="gap:28px;align-items:center;margin-bottom:30px">${B.avatar ? B.avatar(128) : ""}<div style="flex:1;min-width:240px"><div class="st-lab">Display name</div><div class="st-in" style="display:flex;align-items:center;margin-bottom:14px">${esc(a.full_name || "You")}</div><div class="st-lab">What should Cascade call you?</div><div class="st-in" style="display:flex;align-items:center;color:${a.call_me ? "var(--text)" : "var(--text-3)"}">${esc(a.call_me || "Nickname")}</div><button class="st-link" style="margin-top:8px" data-pf="edit">Edit in Settings → Account</button></div></div>
${profileStats()}`;
  },
};
B.profileStats = profileStats;
pageEl.addEventListener("click", e => { if (V.page === "profile" && e.target.closest('[data-pf="edit"]')) openSettings("account"); });

B.shell.paintNav();
call("launch_intent").then(paths => { if (paths && paths.length) setTimeout(async () => { await B.refreshLocalModels(); B.openPage("models"); toast("Opened " + paths.map(p => p.split(/[\\/]/).pop()).join(", ")); }, 600); }).catch(() => {});

// ---------------------------------------------------------------- tour: spotlight steps over the main parts, once
const TOUR = [
  ['#sbNav [data-nav="models"]', "Model hub", "Find models on Hugging Face, or open the ones already on this computer. Sign in with a token for gated models."],
  ["#input", "Chat", "Ask anything. The model menu at the top picks who answers; Run settings change how it answers."],
  ['#sbNav [data-nav="images"]', "Images and video", "Make, edit and inpaint pictures, and make short videos, on this computer."],
  ['#sbNav [data-nav="train"]', "Train", "Fine-tune a model on your own data, watch it learn, then export it."],
  ['#sbNav [data-nav="data"]', "Data Recipes", "Design a synthetic dataset column by column and generate it with any model."],
  ["#sbMe", "Profile and settings", "Your stats, settings, color palettes and the sidebar layout. The tour is here again."],
];
function tour(i) {
  $$(".st-tour").forEach(x => x.remove());
  const steps = TOUR.filter(([sel]) => { const el = $(sel); if (!el || !el.offsetParent) return false; const r = el.getBoundingClientRect(); return r.right > 0 && r.left < innerWidth; });
  if (i >= steps.length) { mem.set("tourDone", true); return; }
  const [sel, title, text] = steps[i];
  const box = document.createElement("div");
  box.className = "st-tour";
  box.innerHTML = `<div class="st-tour-hole"></div><div class="st-tour-card"><small>${i + 1} of ${steps.length}</small><b>${esc(title)}</b><p>${esc(text)}</p><div class="st-row" style="justify-content:space-between"><button class="st-ghost" data-tour="skip">Skip</button><button class="st-go" data-tour="next">${i + 1 === steps.length ? "Done" : "Next"}</button></div></div>`;
  // Outside body, so the interface size setting (a zoom on body) does not scale the measured positions a second time.
  document.body.appendChild(box);
  const [hole, card] = box.children;
  let last = "";
  // Followed every frame: the target moves while pages animate in, the window resizes or the sidebar changes.
  const follow = () => {
    if (!box.isConnected) return;
    requestAnimationFrame(follow);
    const el = $(sel);
    if (!el) return;
    const r = el.getBoundingClientRect(), w = card.offsetWidth, h = card.offsetHeight;
    const key = [r.left, r.top, r.width, r.height, w, h, innerWidth, innerHeight].join();
    if (key === last) return;
    last = key;
    Object.assign(hole.style, { left: `${r.left - 6}px`, top: `${r.top - 6}px`, width: `${r.width + 12}px`, height: `${r.height + 12}px` });
    const clamp = (v, max) => Math.max(12, Math.min(max - 12, v));
    const right = r.right + 16 + w + 12 <= innerWidth, below = r.bottom + 16 + h + 12 <= innerHeight;
    card.style.left = `${right ? r.right + 16 : clamp(r.left, innerWidth - w)}px`;
    card.style.top = `${clamp(right ? r.top - 6 : below ? r.bottom + 16 : r.top - h - 16, innerHeight - h)}px`;
  };
  follow();
  box.addEventListener("click", e => { const b = e.target.closest("[data-tour]"); if (!b) return; if (b.dataset.tour === "skip") { box.remove(); mem.set("tourDone", true); } else tour(i + 1); });
}
B.tour = tour;
document.head.insertAdjacentHTML("beforeend", `<style>.st-tour{position:fixed;inset:0;z-index:9000;font:450 14px var(--font)}.st-tour-hole{position:absolute;border-radius:12px;box-shadow:0 0 0 100vmax rgba(0,0,0,.45)}.st-tour-card{position:absolute;width:min(320px,calc(100vw - 24px));padding:16px;border-radius:16px;background:var(--panel);color:var(--text);box-shadow:0 12px 32px -12px rgba(0,0,0,.35);display:flex;flex-direction:column;gap:6px}.st-tour-card small{color:var(--text-3)}.st-tour-card b{font-family:var(--font-heading);font-size:16px;font-weight:600}.st-tour-card p{margin:0 0 8px;color:var(--text-2);line-height:1.5}</style>`);
if (!mem.get("tourDone", false)) {
  const wait = setInterval(() => { if ($(".onb") || !B.boot || V.page) return; clearInterval(wait); setTimeout(() => !mem.get("tourDone", false) && tour(0), 800); }, 1500);
}

// ---------------------------------------------------------------- cascade:// links
// cascade://page/<name>, cascade://model/<org>/<repo>, cascade://chat/<id>, cascade://new?prompt=…,
// cascade://images?prompt=…, cascade://video?prompt=…
function openLink(link) {
  let u;
  try { u = new URL(link); } catch { return; }
  const where = u.hostname || u.pathname.replace(/^\/+/, "").split("/")[0], rest = (u.hostname ? u.pathname : u.pathname.replace(/^\/+[^/]*/, "")).replace(/^\/+/, "");
  const prompt = (u.searchParams.get("prompt") || "").slice(0, 20000);
  if (where === "page" && PAGES[rest]) B.openPage(rest);
  else if (where === "model" && /^[\w.-]+\/[\w.-]+$/.test(rest)) { HB.tab = "discover"; B.openPage("models"); HB.q = rest; searchHub().then(() => selectRepo(rest)); }
  else if (where === "chat" && rest) B.openChat(rest);
  else if (where === "new") { if (B.closePage) B.closePage(); const box = $("#input"); if (box) { box.value = prompt; box.dispatchEvent(new Event("input", { bubbles: true })); box.focus(); } }
  else if (where === "images" || where === "video") { IMG.tool = where === "video" ? "video" : "create"; if (prompt) { IMG.prompt = prompt; mem.set("imgPrompt", prompt); } B.openPage("images"); }
  else toast("Cascade can't open " + link.slice(0, 80));
}
if (window.__TAURI__ && window.__TAURI__.event) {
  window.__TAURI__.event.listen("cascade://deeplink", () => call("deep_links").then(list => list.forEach(openLink)).catch(() => {}));
  setTimeout(() => call("deep_links").then(list => list.forEach(openLink)).catch(() => {}), 1200);
}

// ---------------------------------------------------------------- API: the local OpenAI/Anthropic-compatible server,
// its keys, app approvals, live traffic and the model the engine keeps in memory
const AP = { port: null, keys: [], pending: [], traffic: [], loaded: [], secret: null, timer: null, want: mem.get("apiPort", 8686), lan: mem.get("apiLan", false), exposure: null, relay: mem.get("apiRelay", "pinggy"), opening: false, routers: [], models: [], draft: { members: [] } };
async function loadApi() {
  const [port, keys, pending, traffic, loaded, exposure] = await Promise.all([call("gateway_status").catch(() => null), call("gateway_keys").catch(() => []), call("gateway_pending").catch(() => []), call("gateway_traffic", { clear: false }).catch(() => []), call("loaded_models").catch(() => []), call("gateway_exposure").catch(() => null)]);
  Object.assign(AP, { port, keys, pending, traffic, loaded, exposure });
  const [routers, agents] = await Promise.all([call("gateway_routers").catch(() => []), AP.models.length ? null : call("coding_agents").catch(() => null)]);
  AP.routers = routers;
  if (agents) AP.models = agents.models || [];
}
const apiTime = t => new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
// Other devices: the local network (the server listens on every interface) and the internet (an SSH tunnel).
function exposureHtml() {
  const x = AP.exposure || { lan: false, relays: [] };
  const copy = url => `<button class="st-ghost" data-api="copyurl" data-url="${esc(url)}">Copy</button>`;
  const lan = AP.port && x.lan ? `<div class="st-pack"><div><b>On your network</b><small><code style="user-select:all">${esc(x.lan_url || "no network address found")}</code> · phones and computers on the same Wi-Fi, each with its own key, over HTTPS${x.lan_fingerprint ? ` · certificate <code style="user-select:all">${esc(x.lan_fingerprint)}</code>` : ""}</small></div>${x.lan_url ? copy(x.lan_url) : ""}</div>` : "";
  const relays = (x.relays || []).map(r => `<option value="${esc(r.id)}"${r.id === AP.relay ? " selected" : ""}>${esc(r.name)}</option>`).join("");
  const note = ((x.relays || []).find(r => r.id === AP.relay) || {}).note || "";
  const tunnel = x.tunnel ? `<div class="st-pack"><div><b>On the internet through ${esc(x.relay || "a tunnel")}</b><small><code style="user-select:all">${esc(x.tunnel)}</code> · HTTPS; every request still needs a key and new apps your approval</small></div><div class="st-row" style="gap:8px">${copy(x.tunnel)}<button class="st-ghost" data-api="tunnel-close">Close</button></div></div>`
    : `<div class="st-row" style="gap:8px;flex-wrap:wrap"><select class="st-select" data-api="relay">${relays}</select><button class="st-go" data-api="tunnel-open" ${AP.port && !AP.opening ? "" : "disabled"}>${AP.opening ? "Opening…" : "Open a public address"}</button><span class="st-note" style="margin:0">${esc(note)}</span></div>`;
  return `<section class="st-card" style="margin-bottom:16px"><div class="st-row" style="justify-content:space-between;gap:12px;margin-bottom:10px;flex-wrap:wrap"><div><h3 style="margin:0 0 4px">Other devices</h3><p class="st-note" style="margin:0">Let your phone or another computer use your models.${AP.port ? "" : " Start the server first."}</p></div><label class="st-row" style="gap:8px;font-size:13px">Local network <span class="p-switch ${AP.lan ? "on" : ""}" data-api="lan"><i></i></span></label></div>${lan}<div style="margin-top:10px">${tunnel}</div></section>`;
}
// The API sections; `parts` picks which, so Settings ▸ API and Settings ▸ Remote & LAN can show their own.
// Combined models: one name that stands for several local and hosted models, with fallback or turn-taking.
function routersHtml() {
  const label = ref => { const m = AP.models.find(x => x[0] === ref); return m ? m[1] : ref; };
  const list = AP.routers.map((r, i) => `<div class="st-pack"><div><b>${esc(r.name)}</b> <span class="st-pill">${r.strategy === "balance" ? "Takes turns" : "Fallback"}</span><small>${r.members.map(m => esc(label(m))).join(r.strategy === "balance" ? " · " : " → ")} · ${r.timeout_secs} s each</small></div><div class="st-row" style="gap:8px"><button class="st-ghost" data-api="router-edit" data-id="${i}">Edit</button><button class="st-ghost" data-api="router-remove" data-id="${i}">Remove</button></div></div>`).join("");
  const d = AP.draft;
  const options = AP.models.filter(m => !d.members.includes(m[0])).map(m => `<option value="${esc(m[0])}">${esc(m[1])}${m[2] ? "" : " (hosted)"}</option>`).join("");
  const chips = d.members.map((m, i) => `<span class="st-pill" style="display:inline-flex;align-items:center;gap:4px">${i + 1}. ${esc(label(m))}<button class="st-ghost" style="padding:0 4px;min-height:0" data-api="router-drop" data-id="${i}" title="Remove">×</button></span>`).join(" ");
  return `<section class="st-card" style="margin-bottom:16px"><h3 style="margin:0 0 4px">Combined models</h3><p class="st-note" style="margin:0 0 10px">One model name for apps that stands for several local models and hosted APIs. Fallback asks them in order until one answers; Takes turns spreads requests across them and still moves on when one fails. Hosted members need a key that may use hosted models.</p>${list || ""}
<div class="st-row" style="gap:8px;flex-wrap:wrap;margin-top:10px"><input class="st-in" data-api="router-name" placeholder="Name apps ask for, e.g. always-on" value="${esc(d.name || "")}" style="width:220px"><select class="st-select" data-api="router-strategy"><option value="fallback"${d.strategy === "balance" ? "" : " selected"}>Fallback</option><option value="balance"${d.strategy === "balance" ? " selected" : ""}>Takes turns</option></select><label class="st-row st-note" style="gap:6px;margin:0">Wait <input class="st-in" type="number" min="5" max="600" data-api="router-wait" value="${d.timeout_secs || 120}" style="width:76px"> s per model</label></div>
<div class="st-row" style="gap:8px;flex-wrap:wrap;margin-top:8px"><select class="st-select" data-api="router-pick" style="min-width:240px">${options || '<option value="">No more models</option>'}</select><button class="st-ghost" data-api="router-add">${ico("plus", 15)}Add model</button>${chips}</div>
<div class="st-row" style="gap:8px;margin-top:10px"><button class="st-go" data-api="router-save" ${d.members.length ? "" : "disabled"}>${d.index != null ? "Save changes" : "Create combined model"}</button>${d.index != null || d.members.length ? `<button class="st-ghost" data-api="router-cancel">Cancel</button>` : ""}</div></section>`;
}
function apiHtml(parts = ["server", "pending", "exposure", "loaded", "routers", "keys", "traffic"]) {
  const base = AP.port ? (window.CascadeWeb ? new URL("v1", location.href).href : `http://127.0.0.1:${AP.port}/v1`) : "";
  const loaded = AP.loaded.length ? AP.loaded.map(m => `<div class="st-pack"><div><b>${esc(String(m.path).split(/[\\/]/).pop())}</b><small>${GB(m.bytes)} · context ${m.context} · ${m.answers} answers · since ${apiTime(m.since * 1000)}${m.helper ? " · with a draft helper" : ""}</small></div><button class="st-ghost" data-api="unload">Unload</button></div>`).join("") : `<p class="st-note">No local model is in memory. One loads with the first answer and stays until another model is used or you unload it.</p>`;
  const keys = AP.keys.length ? `<div class="st-wrap"><table class="st-table"><thead><tr><th>Key</th><th>Apps</th><th>Last used</th><th></th></tr></thead><tbody>${AP.keys.map(k => `<tr><td><b>${esc(k.label)}</b>${k.revoked ? ' <span class="st-pill">revoked</span>' : ""}</td><td>${k.clients.length}</td><td>${k.last_used ? ago(k.last_used) : "never"}</td><td style="text-align:right">${k.revoked ? `<button class="st-ghost" data-api="delete" data-id="${esc(k.id)}">Delete</button>` : `<button class="st-ghost" data-api="revoke" data-id="${esc(k.id)}">Revoke</button>`}</td></tr>`).join("")}</tbody></table></div>` : `<p class="st-note">No keys yet. Each app gets its own key; the first request from a new app waits for your approval here.</p>`;
  const pending = AP.pending.map(p => `<div class="st-pack"><div><b>${esc(p.client_label || "An app")} wants to use “${esc(p.key_label)}”</b><small>Approval code ${esc(p.code)} · ${apiTime(p.at)}</small></div><div class="st-row" style="gap:8px"><button class="st-ghost" data-api="deny" data-id="${esc(p.id)}">Deny</button><button class="st-go" data-api="allow" data-id="${esc(p.id)}">Allow</button></div></div>`).join("");
  const rows = AP.traffic.slice().reverse().slice(0, 200).map(t => `<tr><td>${apiTime(t.at)}</td><td><code>${esc(t.method)} ${esc(t.path)}</code></td><td>${esc(t.key || "–")}</td><td>${esc(t.model || "–")}</td><td><span class="st-fit ${t.status < 300 ? "ok" : t.status < 500 ? "mid" : "no"}">${t.status}</span></td><td>${t.millis < 1000 ? t.millis + " ms" : (t.millis / 1000).toFixed(1) + " s"}</td><td>${t.input_tokens || t.output_tokens ? `${t.input_tokens} → ${t.output_tokens}` : "–"}</td></tr>`).join("");
  const html = {
    server: `<section class="st-card" style="margin-bottom:16px"><div class="st-row" style="justify-content:space-between;gap:12px;flex-wrap:wrap"><div><h3 style="margin:0 0 4px">Server ${AP.port ? '<span class="st-fit ok">Running</span>' : '<span class="st-fit">Stopped</span>'}</h3><p class="st-note" style="margin:0">${AP.port ? `Base URL <code>${base}</code> — works with OpenAI SDKs, Claude Code (<code>ANTHROPIC_BASE_URL=http://127.0.0.1:${AP.port}</code>) and Codex.` : "Only programs on this computer can reach it, each with a key you create."}</p></div><div class="st-row" style="gap:8px">${AP.port ? `<button class="st-ghost" data-api="copy">Copy URL</button><button class="st-ghost" data-api="stop">Stop</button>` : `<input class="st-in" data-api="port" value="${AP.want}" style="width:90px" inputmode="numeric" title="Port"><button class="st-go" data-api="start">Start</button>`}</div></div></section>`,
    pending: `${pending ? `<section class="st-card" style="margin-bottom:16px"><h3 style="margin:0 0 10px">Waiting for approval</h3>${pending}</section>` : ""}`,
    exposure: exposureHtml(),
    routers: routersHtml(),
    loaded: `<section class="st-card" style="margin-bottom:16px"><h3 style="margin:0 0 10px">Loaded model</h3>${loaded}</section>`,
    keys: `<section class="st-card" style="margin-bottom:16px"><div class="st-row" style="justify-content:space-between;margin-bottom:10px"><h3 style="margin:0">Keys</h3><div class="st-row" style="gap:8px"><input class="st-in" data-api="label" placeholder="App name" style="width:180px"><label class="st-row st-note" style="gap:6px;margin:0"><input type="checkbox" data-api="cloud"> Hosted models too</label><button class="st-ghost" data-api="newkey">${ico("plus", 15)}New key</button></div></div>${AP.secret ? `<div class="st-pack" style="margin-bottom:10px"><div><b>Copy this key now; it is not shown again</b><small><code style="user-select:all">${esc(AP.secret)}</code></small></div><button class="st-ghost" data-api="copysecret">Copy</button></div>` : ""}${keys}</section>`,
    traffic: `<section class="st-card"><div class="st-row" style="justify-content:space-between;margin-bottom:10px"><h3 style="margin:0">Traffic</h3>${AP.traffic.length ? `<button class="st-ghost" data-api="clear">Clear</button>` : ""}</div>${rows ? `<div class="st-wrap"><table class="st-table"><thead><tr><th>Time</th><th>Request</th><th>Key</th><th>Model</th><th>Status</th><th>Time taken</th><th>Tokens</th></tr></thead><tbody>${rows}</tbody></table></div>` : `<p class="st-note">${AP.port ? "Requests appear here as they come in." : "Start the server to see requests here."}</p>`}</section>`,
  };
  return parts.map(p => html[p]).join("\n");
}
PAGES.api = {
  async open() { this.paint(); await loadApi(); this.paint(); clearInterval(AP.timer); AP.timer = setInterval(async () => { if (V.page !== "api") { clearInterval(AP.timer); return; } await loadApi(); if (!pageEl.querySelector("input:focus")) this.paint(); }, 2500); },
  paint() { pageEl.innerHTML = `<div class="page-in" style="max-width:1080px">${head("API", "Let other apps on this computer use your models through an OpenAI- and Anthropic-compatible server.")}${window.CascadeWeb ? `<p class="st-note">In the browser the server answers OpenAI chat requests from pages of this site while this tab is open. Other programs need the desktop app.</p>` : ""}${apiHtml()}</div>`; },
};
// One API button, from the page or from Settings: `root` holds its inputs and `repaint` redraws it.
async function apiAct(b, root, repaint) {
  const k = b.dataset.api, id = b.dataset.id;
  try {
    if (k === "start") { const port = +(root.querySelector('[data-api="port"]') || {}).value || 8686; AP.want = port; mem.set("apiPort", port); try { await call("feature_set", { id: "gateway", on: true }); } catch {} await call("gateway_start", { port, lan: AP.lan }); toast("API server running"); }
    if (k === "lan") {
      AP.lan = !AP.lan; mem.set("apiLan", AP.lan);
      // The listening address changes, so a running server restarts on the same port.
      if (AP.port) { const port = AP.port; await call("gateway_stop"); await call("gateway_start", { port, lan: AP.lan }); }
      toast(AP.lan ? "Devices on your network can reach the API" : "Only this computer can reach the API");
    }
    if (k === "relay") return;
    if (k === "copyurl") { navigator.clipboard && navigator.clipboard.writeText(b.dataset.url); toast("Copied"); return; }
    if (k === "tunnel-open") { AP.relay = (root.querySelector('[data-api="relay"]') || {}).value || AP.relay; mem.set("apiRelay", AP.relay); AP.opening = true; repaint(); try { const url = await call("tunnel_open", { relay: AP.relay }); toast("Public address: " + url); } finally { AP.opening = false; } }
    if (k === "tunnel-close") await call("tunnel_close");
    if (k === "stop") await call("gateway_stop");
    if (k === "copy") { navigator.clipboard && navigator.clipboard.writeText(window.CascadeWeb ? new URL("v1", location.href).href : `http://127.0.0.1:${AP.port}/v1`); toast("Copied"); return; }
    if (k === "copysecret") { navigator.clipboard && navigator.clipboard.writeText(AP.secret); toast("Key copied"); return; }
    if (k === "newkey") { const label = ((root.querySelector('[data-api="label"]') || {}).value || "").trim() || "My app"; const cloud = !!(root.querySelector('[data-api="cloud"]') || {}).checked; const made = await call("gateway_create_key", { label, scopes: { models: [], cloud }, limits: { per_minute: 30, daily_tokens: null, monthly_budget: null } }); AP.secret = made.secret; }
    if (k.startsWith("router-")) {
      const d = AP.draft, field = n => root.querySelector(`[data-api="router-${n}"]`) || {};
      d.name = field("name").value != null ? field("name").value : d.name; d.strategy = field("strategy").value || d.strategy; d.timeout_secs = +field("wait").value || d.timeout_secs || 120;
      if (k === "router-add") { const m = field("pick").value; if (m) d.members.push(m); }
      if (k === "router-drop") d.members.splice(+id, 1);
      if (k === "router-cancel") AP.draft = { members: [] };
      if (k === "router-edit") { const r = AP.routers[+id]; AP.draft = { index: +id, name: r.name, strategy: r.strategy, timeout_secs: r.timeout_secs, members: r.members.slice() }; }
      if (k === "router-remove") { AP.routers = await call("gateway_set_routers", { routers: AP.routers.filter((_, i) => i !== +id) }); toast("Removed"); }
      if (k === "router-save") {
        if (!(d.name || "").trim()) { toast("Give the combined model a name"); return; }
        const r = { name: d.name.trim(), strategy: d.strategy || "fallback", members: d.members, timeout_secs: Math.max(5, Math.min(600, d.timeout_secs || 120)) };
        const next = AP.routers.slice(); if (d.index != null) next[d.index] = r; else next.push(r);
        AP.routers = await call("gateway_set_routers", { routers: next }); AP.draft = { members: [] }; toast(`Apps can now ask for “${r.name}”`);
      }
      repaint(); return;
    }
    if (k === "revoke") await call("gateway_revoke", { id });
    if (k === "delete") await call("gateway_delete", { id });
    if (k === "allow" || k === "deny") await call("gateway_answer", { id, allow: k === "allow" });
    if (k === "clear") await call("gateway_traffic", { clear: true });
    if (k === "unload") { await call("unload_model"); toast("The model leaves memory after its current answer"); setTimeout(() => loadApi().then(() => repaint()), 800); }
    await loadApi(); repaint();
  } catch (err) { fail(err); }
}
pageEl.addEventListener("click", e => {
  if (V.page !== "api") return;
  const b = e.target.closest("[data-api]"); if (!b || b.tagName === "INPUT" || b.tagName === "SELECT") return;
  apiAct(b, pageEl, () => PAGES.api.paint());
});
// Combined-model fields keep what was typed through the page's periodic repaints.
document.addEventListener("input", e => {
  const f = e.target.dataset && e.target.dataset.api;
  if (f === "router-name") AP.draft.name = e.target.value;
  if (f === "router-wait") AP.draft.timeout_secs = +e.target.value || 120;
}, true);
document.addEventListener("change", e => { if (e.target.dataset && e.target.dataset.api === "router-strategy") AP.draft.strategy = e.target.value; }, true);
B.api = { load: loadApi, html: apiHtml, act: apiAct, state: AP };
if (window.__TAURI__ && window.__TAURI__.event) window.__TAURI__.event.listen("toolkit://gateway-approval", () => { toast("An app is asking to use your API"); if (V.page === "api") loadApi().then(() => PAGES.api.paint()); });

// ---------------------------------------------------------------- Coding agents: Codex, OpenCode and
// others on any local model or provider key, through the API server (src/agents.rs). They live in Settings ▸ Coding
// agents, as in Unsloth Studio; `B.agents` renders them into the settings body.
const AG = { list: null, models: [], model: mem.get("agentModel", ""), folder: mem.get("agentFolder", ""), busy: "", context: mem.get("agentContext", 0) };
const AG_CONTEXTS = [[0, "Model default"], [32768, "32K"], [65536, "64K"], [131072, "128K"], [262144, "256K"]];
async function loadAgents() {
  try { const r = await call("coding_agents"); AG.list = r.agents; AG.models = r.models; if (!AG.model || !AG.models.some(m => m[0] === AG.model)) AG.model = r.default || (AG.models[0] || [""])[0]; } catch (err) { AG.list = []; fail(err); }
}
function agentsHtml() {
  const models = AG.models.map(([ref, label, local]) => `<option value="${esc(ref)}"${ref === AG.model ? " selected" : ""}>${esc(label)}${local ? "" : " (API)"}</option>`).join("");
  const cards = AG.list === null ? `<p class="st-note">Looking for installed agents…</p>` : AG.list.map(a => `<div class="st-pack"><div><b>${esc(a.name)}</b> ${a.installed ? '<span class="st-fit ok">Installed</span>' : '<span class="st-fit">Not installed</span>'}<small>${a.installed ? `Runs in a terminal on the model above; your files stay on this computer when the model is local.` : `Install with <code style="user-select:all">${esc(a.install)}</code>`} · <a href="#" data-ag="docs" data-url="${esc(a.docs)}">Docs</a></small></div><div class="st-row" style="gap:8px"><button class="st-ghost" data-ag="copy" data-id="${a.id}" title="Copy the command for a terminal">Copy command</button><button class="st-go" data-ag="open" data-id="${a.id}"${a.installed && !AG.busy ? "" : " disabled"}>${AG.busy === a.id ? "Opening…" : "Open"}</button></div></div>`).join("");
  return `<p class="hint" style="margin-top:0">Use Claude Code, Codex, OpenCode, Aider, Qwen Code or Goose with your local models or API keys. Cascade serves each agent in the format it expects, tool calls included.</p>
<div class="st-card" style="margin:12px 0;display:grid;grid-template-columns:1fr 1fr;gap:12px"><label class="st-field"><span>Model</span><select class="st-in" data-ag="model">${models || "<option>No models yet</option>"}</select></label><label class="st-field"><span>Context length</span><select class="st-in" data-ag="context">${AG_CONTEXTS.map(([v, l]) => `<option value="${v}"${+AG.context === v ? " selected" : ""}>${l}</option>`).join("")}</select></label><label class="st-field" style="grid-column:1/-1"><span>Project folder</span><div class="st-row" style="gap:8px"><input class="st-in" data-ag="folder" value="${esc(AG.folder)}" placeholder="Folder the agent works in" style="flex:1"><button class="st-ghost" data-ag="pick">Choose…</button></div></label></div>
<p class="hint">The agents talk to Cascade's API server on this computer, which starts when you open one. Bigger local models (Qwen3.8 27B, GLM, Devstral) follow tool instructions best; coding agents need a long context, 64K or more.</p>
<div style="display:grid;gap:8px;margin-top:10px">${cards}</div>`;
}
async function onAgents(e, repaint) {
  const b = e.target.closest("[data-ag]"); if (!b || b.tagName === "INPUT" || b.tagName === "SELECT") return;
  e.preventDefault();
  const k = b.dataset.ag, id = b.dataset.id;
  try {
    if (k === "docs") { if (window.__TAURI__ && window.__TAURI__.opener) window.__TAURI__.opener.openUrl(b.dataset.url); else window.open(b.dataset.url); return; }
    if (k === "pick") { const d = window.__TAURI__ && window.__TAURI__.dialog; const picked = d ? await d.open({ directory: true, multiple: false }) : null; if (picked) { AG.folder = String(picked); mem.set("agentFolder", AG.folder); repaint(); } return; }
    if (k === "copy") { const cmd = `cascade start ${id}${AG.model ? ` --model ${AG.model}` : ""}`; navigator.clipboard && navigator.clipboard.writeText(cmd); toast("Copied: " + cmd); return; }
    if (k === "open") {
      if (!AG.folder) { toast("Choose a project folder first"); return; }
      AG.busy = id; repaint();
      try {
        try { await call("feature_set", { id: "gateway", on: true }); } catch {}
        if (+AG.context) B.saveConfig({ context_window: +AG.context }, true);
        await call("coding_agent_open", { agent: id, model: AG.model || null, folder: AG.folder }); toast("Opened in a terminal");
      } finally { AG.busy = ""; repaint(); }
    }
  } catch (err) { fail(err); }
}
function onAgentsChange(e) {
  const t = e.target.closest("[data-ag]"); if (!t) return;
  if (t.dataset.ag === "model") { AG.model = t.value; mem.set("agentModel", AG.model); }
  if (t.dataset.ag === "context") { AG.context = +t.value; mem.set("agentContext", AG.context); }
  if (t.dataset.ag === "folder") { AG.folder = t.value.trim(); mem.set("agentFolder", AG.folder); }
}
B.agents = { load: loadAgents, html: agentsHtml, click: onAgents, change: onAgentsChange, loaded: () => AG.list !== null };

// ---------------------------------------------------------------- Audio: speech in named voices, cloned voices and
// music, made on this computer (src/audiogen)
//
// New model, language models:
//
// The language-model base is `hub`: the person types a name (hub search) or `owner/model`, and `train_arch` turns
// that model's architecture into a blueprint. `0` in a size field keeps the model's own size.
const AU = { tool: mem.get("audTool", "speech"), models: null, model: mem.get("audModel", {}), text: mem.get("audText", ""), voice: mem.get("audVoice", "tara"), ref: null, transcript: "", seconds: 10, cfg: 3, seed: "", busy: false, job: null, progress: null, items: [], downloads: {}, dlIds: {} };
const AU_TOOLS = [["speech", "Speak", "Read text aloud in a built-in voice"], ["clone", "Clone", "Speak in the voice of a short clip"], ["music", "Music", "Make music from a description"], ["stems", "Stems", "Separate vocals, drums, bass and the rest"]];
const AU_VOICES = ["tara", "leah", "jess", "leo", "dan", "mia", "zac", "zoe"];
const SNAC = ["playerfh/Snac-24Khz_safetensors", "Snac-24Khz.safetensors"];
const AU_PACKS = [
  { tool: "speech", name: "Orpheus 3B voices", note: "Natural English speech in eight voices, with laughs and sighs (<laugh>, <sigh>). Q4 GGUF, about 2 GB, runs on Cascade's engine.", files: [["unsloth/orpheus-3b-0.1-ft-GGUF", "orpheus-3b-0.1-ft-Q4_K_M.gguf"], SNAC] },
  { tool: "clone", name: "Orpheus 3B pretrained", note: "Continues the voice of a 5–15 second WAV clip and its transcript. Q4 GGUF, about 2 GB.", files: [["HorizonNexusAI/orpheus-3b-0.1-pretrained-GGUF", "unsloth.Q4_K_M.gguf", "orpheus-3b-0.1-pretrained-Q4_K_M.gguf"], SNAC] },
  { tool: "music", name: "MusicGen small", note: "Instrumental music from a description, up to 30 seconds at 32 kHz. 2.4 GB.", files: [["facebook/musicgen-small", "model.safetensors", "musicgen-small.safetensors"]] },
  { tool: "stems", name: "Hybrid Transformer Demucs", note: "Vocals, drums, bass and other from any song (WAV).", files: [["AEmotionStudio/htdemucs-models", "htdemucs.safetensors"]] },
  { tool: "stems", name: "Demucs six stems", note: "Also splits guitar and piano.", files: [["AEmotionStudio/htdemucs-models", "htdemucs_6s.safetensors"]] },
  { tool: "music", name: "MusicGen medium", note: "Richer music; slower and larger. 8 GB.", files: [["facebook/musicgen-medium", "model.safetensors", "musicgen-medium.safetensors"]] },
];
const audModels = () => (AU.models || []).filter(m => m.kind === AU.tool);
const audModel = () => audModels().find(m => m.id === AU.model[AU.tool]) || audModels()[0];
async function loadAudio() {
  AU.models = await call("audio_models").catch(() => []);
  if (IMG.session) { try { AU.items = (await call("media_list", { session_id: IMG.session })).filter(i => i.kind === "audio"); } catch { AU.items = []; } }
}
PAGES.audio = {
  async open() { this.paint(); await loadAudio(); if (V.page === "audio") this.paint(); },
  paint() {
    const m = audModel(), tool = AU_TOOLS.find(t => t[0] === AU.tool), p = AU.progress, clips = AU.items || [];
    const ready = (AU.tool === "stems" ? AU.ref : AU.text.trim()) && m && !m.missing.length && (AU.tool !== "clone" || (AU.ref && AU.transcript.trim()));
    const packs = AU_PACKS.map((pk, i) => pk.tool !== AU.tool ? "" : `<div class="st-pack"><div><b>${esc(pk.name)}</b><small>${esc(pk.note)}</small></div><button class="st-ghost" data-aupack="${i}" ${AU.downloads[i] ? "disabled" : ""}>${ico("download", 15)}${AU.downloads[i] ? esc(AU.downloads[i]) : "Download"}</button></div>`).join("");
    const form = `<div class="st-seg" style="margin-bottom:10px">${AU_TOOLS.map(([k, l, d]) => `<button class="${AU.tool === k ? "on" : ""}" data-autool="${k}" title="${d}" style="padding:0 8px">${l}</button>`).join("")}</div>
<h2>${ico("wave", 20)}${tool[1]}</h2><p>${tool[2]}</p>
${audModels().length ? `<div><div class="st-lab">Model</div><select class="st-in" data-au="model">${opt(audModels().map(x => [x.id, x.label + (x.missing.length ? " (needs " + x.missing.join(", ") + ")" : "")]), m ? m.id : "")}</select></div>` : ""}
${AU.tool === "stems" ? `<div><div class="st-lab">Song (WAV)</div><div class="st-row" style="flex-wrap:nowrap"><select class="st-in" data-au="ref">${opt([["", "Pick a song"], ...clips.map(c => [c.id, c.title || c.id])], AU.ref || "")}</select><button class="st-iconbtn sm" data-auact="add" title="Add a song from this computer">${ico("upload", 15)}</button></div></div>` : ""}
<div ${AU.tool === "stems" ? "hidden" : ""}><div class="st-lab">${AU.tool === "music" ? "Description" : "Text"}</div><textarea class="st-in" data-au="text" placeholder="${AU.tool === "music" ? "Warm lo-fi hip hop with soft piano and vinyl crackle, 80 bpm" : "Hello! <laugh> I can read anything you write here."}">${esc(AU.text)}</textarea></div>
${AU.tool === "speech" ? `<div><div class="st-lab">Voice</div><select class="st-in" data-au="voice">${opt(AU_VOICES.map(v => [v, v[0].toUpperCase() + v.slice(1)]), AU.voice)}</select></div>` : ""}
${AU.tool === "clone" ? `<div><div class="st-lab">Voice clip (WAV, 5–15 s)</div><div class="st-row" style="flex-wrap:nowrap"><select class="st-in" data-au="ref">${opt([["", "Pick a clip"], ...clips.map(c => [c.id, c.title || c.id])], AU.ref || "")}</select><button class="st-iconbtn sm" data-auact="add" title="Add a clip from this computer">${ico("upload", 15)}</button></div></div><div><div class="st-lab">What the clip says</div><textarea class="st-in" data-au="transcript" style="min-height:60px" placeholder="The exact words spoken in the clip">${esc(AU.transcript)}</textarea></div>` : ""}
${AU.tool === "music" ? `${imgSlider("seconds", "Length", 2, 30, 1, AU.seconds, v => v + " s").replace(/data-imgset/g, "data-auset").replace(/data-imgout/g, "data-auout")}${imgSlider("cfg", "Guidance", 1, 8, 0.5, AU.cfg).replace(/data-imgset/g, "data-auset").replace(/data-imgout/g, "data-auout")}` : ""}
${AU.tool === "stems" ? "" : `<div><div class="st-lab">Seed</div><input class="st-in" data-au="seed" value="${esc(AU.seed)}" placeholder="Random if empty" inputmode="numeric"></div>`}
${AU.busy && p ? `<div><div class="st-bar"><i style="width:${p.total ? Math.round(p.done / p.total * 100) : 4}%"></i></div><p class="st-note" style="margin-top:6px">${esc(p.stage)}</p></div>` : ""}
${AU.busy ? `<button class="st-ghost" data-auact="stop" style="align-self:center">Stop</button>` : `<button class="st-go" data-auact="go" ${ready ? "" : "disabled"}>Generate</button>`}`;
    const list = clips.length ? clips.slice().reverse().map(c => `<div class="st-pack"><div style="min-width:0;flex:1"><b>${esc(c.title || "Clip")}</b><audio src="${imgSrc(c)}" controls preload="none" style="width:100%;margin-top:8px"></audio></div></div>`).join("") : `<div class="st-imgempty">${ico("wave", 46)}<span>${AU.models === null ? "Loading…" : m ? "Your sounds appear here." : "Get a model to start"}</span></div>`;
    pageEl.innerHTML = `<div class="st-img"><div class="st-imgform">${form}</div><div class="st-imgview">${!m && AU.models !== null ? `<div class="st-packs"><h3>Get a model</h3><p class="st-note">Everything runs on this computer with Cascade's own engine.</p>${packs}</div>` : ""}${list}</div></div>`;
  },
};
pageEl.addEventListener("input", e => {
  if (V.page !== "audio") return;
  const t = e.target, k = t.dataset.au, set = t.dataset.auset;
  if (k === "model") { AU.model[AU.tool] = t.value; mem.set("audModel", AU.model); }
  else if (k === "text") { AU.text = t.value; mem.set("audText", AU.text); }
  else if (k === "voice") { AU.voice = t.value; mem.set("audVoice", AU.voice); }
  else if (k === "ref") { AU.ref = t.value || null; PAGES.audio.paint(); return; }
  else if (k === "transcript") AU.transcript = t.value;
  else if (k === "seed") AU.seed = t.value;
  if (set) { AU[set] = +t.value; t.style.setProperty("--p", (t.value - t.min) / (t.max - t.min) * 100 + "%"); const out = pageEl.querySelector(`[data-auout="${set}"]`); if (out) out.textContent = set === "seconds" ? t.value + " s" : t.value; }
  const g = pageEl.querySelector('[data-auact="go"]'); if (g) { const m = audModel(); g.disabled = !((AU.tool === "stems" ? AU.ref : AU.text.trim()) && m && !m.missing.length && (AU.tool !== "clone" || (AU.ref && AU.transcript.trim()))); }
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "audio") return;
  const tool = e.target.closest("[data-autool]"), pk = e.target.closest("[data-aupack]"), a = e.target.closest("[data-auact]");
  if (tool) { AU.tool = tool.dataset.autool; mem.set("audTool", AU.tool); PAGES.audio.paint(); return; }
  if (pk) {
    const i = +pk.dataset.aupack; AU.dlIds[i] = []; AU.downloads[i] = "Starting…"; PAGES.audio.paint();
    const have = new Set((AU.models || []).flatMap(m => [m.model, m.codec]).filter(Boolean).map(f => String(f).split(/[\\/]/).pop()));
    for (const [repo, file, save_as] of AU_PACKS[i].files) { if (have.has(save_as || file.split("/").pop())) continue; try { AU.dlIds[i].push(await call("download_model", { repo, file, save_as: save_as || null })); } catch (err) { if (!String(err).includes("already")) fail(err); } }
    if (!AU.dlIds[i].length) { delete AU.downloads[i]; toast("Already on this computer"); await loadAudio(); PAGES.audio.paint(); }
    return;
  }
  if (!a) return;
  const k = a.dataset.auact;
  if (k === "add") { try { const sid = await imgSession(); const it = await call("media_add", { session_id: sid }); if (it) { await loadAudio(); AU.ref = it.id; PAGES.audio.paint(); } } catch (err) { fail(err); } return; }
  if (k === "stop") { if (AU.job) call("image_cancel", { id: AU.job }).catch(() => {}); return; }
  if (k !== "go") return;
  const m = audModel(); if (!m) return;
  AU.busy = true; AU.job = "aud-" + Date.now().toString(36); AU.progress = { stage: "Starting", done: 0, total: 0 }; PAGES.audio.paint();
  try {
    const sid = await imgSession();
    await call("audio_generate", { job: { id: AU.job, session_id: sid, kind: AU.tool, model: m.model, codec: m.codec, text: AU.text, voice: AU.voice, reference: AU.tool === "clone" || AU.tool === "stems" ? AU.ref : null, transcript: AU.transcript, seconds: AU.seconds, cfg: AU.cfg, seed: /^\d+$/.test(String(AU.seed).trim()) ? +AU.seed : 0 } });
    await loadAudio(); toast("Ready");
  } catch (err) { if (!/stopped/.test(String(err))) fail(err); else toast("Stopped"); }
  AU.busy = false; AU.job = null; AU.progress = null; if (V.page === "audio") PAGES.audio.paint();
});
if (window.__TAURI__ && window.__TAURI__.event) {
  window.__TAURI__.event.listen("cascade://imagegen", ev => { const p = ev.payload; if (!AU.job || p.id !== AU.job) return; AU.progress = p; if (V.page === "audio") PAGES.audio.paint(); });
  window.__TAURI__.event.listen("cascade://download", ev => {
    const p = ev.payload, i = Object.keys(AU.downloads).find(k => (AU.dlIds[k] || []).includes(p.id));
    if (i == null) return;
    if (p.kind === "progress") AU.downloads[i] = p.total ? Math.floor(p.written * 100 / p.total) + "%" : Math.round(p.written / 1048576) + " MB";
    else { AU.dlIds[i] = AU.dlIds[i].filter(x => x !== p.id); if (p.kind === "error") fail(p.error || "Download failed"); if (!AU.dlIds[i].length) { delete AU.downloads[i]; toast(AU_PACKS[i].name + " is ready"); loadAudio().then(() => V.page === "audio" && PAGES.audio.paint()); } }
    if (V.page === "audio") PAGES.audio.paint();
  });
}
B.studio = { ico, IC, head, GB, ago, field, opt, pick, count, LIBTABS };
})();
