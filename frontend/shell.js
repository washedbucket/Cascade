(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;

const TI = {
  tShield: "<path d=\"M12 3.5l7 2.6v5.4c0 4.4-2.9 7.7-7 9-4.1-1.3-7-4.6-7-9V6.1z\"/>",
  tChartLine: "<path d=\"M4 19.5 L20 19.5 M4.5 15 L9 9.5 L13 12.5 L19.5 5.5\"/>",
  tHeartbeat: "<path d=\"M19 13.500L12 20.500 5 13.500A4.500 4.500 0 0 1 12 7.800a4.500 4.500 0 0 1 7 5.700z M7 12.5 L10 12.5 L11.5 10 L13 15 L14.5 12.5 L17 12.5\"/>",
  tSchool: "<path d=\"M3 9l9-4.500L21 9l-9 4.500z M6.500 11.200v4.300c0 1.500 2.500 3 5.500 3s5.500-1.500 5.500-3v-4.300 M21 9 L21 14.5\"/>",
  tCertificate: "<path d=\"M5.7 5h12.6a2.2 2.2 0 0 1 2.2 2.2v7.1a2.2 2.2 0 0 1 -2.2 2.2h-12.6a2.2 2.2 0 0 1 -2.2 -2.2v-7.1a2.2 2.2 0 0 1 2.2 -2.2z M7.5 9 L16.5 9 M7.5 12.5 L12 12.5 M14.500 16.500v4l1.800-1.200 1.800 1.200v-4\"/>",
  tLayoutGrid: "<path d=\"M5.8 4h2.9a1.8 1.8 0 0 1 1.8 1.8v2.9a1.8 1.8 0 0 1 -1.8 1.8h-2.9a1.8 1.8 0 0 1 -1.8 -1.8v-2.9a1.8 1.8 0 0 1 1.8 -1.8z M15.3 4h2.9a1.8 1.8 0 0 1 1.8 1.8v2.9a1.8 1.8 0 0 1 -1.8 1.8h-2.9a1.8 1.8 0 0 1 -1.8 -1.8v-2.9a1.8 1.8 0 0 1 1.8 -1.8z M5.8 13.5h2.9a1.8 1.8 0 0 1 1.8 1.8v2.9a1.8 1.8 0 0 1 -1.8 1.8h-2.9a1.8 1.8 0 0 1 -1.8 -1.8v-2.9a1.8 1.8 0 0 1 1.8 -1.8z M15.3 13.5h2.9a1.8 1.8 0 0 1 1.8 1.8v2.9a1.8 1.8 0 0 1 -1.8 1.8h-2.9a1.8 1.8 0 0 1 -1.8 -1.8v-2.9a1.8 1.8 0 0 1 1.8 -1.8z\"/>",
  tUpload: "<path d=\"M12 15.5 L12 4.5 M7.5 9 L12 4.5 L16.5 9 M4.5 15.5v2.5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.5\"/>",
  tDownload: "<path d=\"M12 4.5 L12 15.5 M7.5 11 L12 15.5 L16.5 11 M4.5 15.5v2.5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.5\"/>",
  tStack2: "<path d=\"M12 4l8.500 4.300L12 12.500 3.500 8.300z M3.500 12.200l8.500 4.300 8.500-4.300 M3.500 16l8.500 4.300 8.500-4.300\"/>",
  tSearch: "<path d=\"M4 10.5a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0 -13 0 M15.3 15.3 L20 20\"/>",
  tLayoutSidebar: "<path d=\"M6 4.5h12a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M9.5 4.5 L9.5 19.5\"/>",
  tPlus: "<path d=\"M12 5 L12 19 M5 12 L19 12\"/>",
  tLayoutCollage: "<path d=\"M5.8 4h3.4a1.8 1.8 0 0 1 1.8 1.8v6.4a1.8 1.8 0 0 1 -1.8 1.8h-3.4a1.8 1.8 0 0 1 -1.8 -1.8v-6.4a1.8 1.8 0 0 1 1.8 -1.8z M15.3 4h2.9a1.8 1.8 0 0 1 1.8 1.8v1.4a1.8 1.8 0 0 1 -1.8 1.8h-2.9a1.8 1.8 0 0 1 -1.8 -1.8v-1.4a1.8 1.8 0 0 1 1.8 -1.8z M15.3 11.5h2.9a1.8 1.8 0 0 1 1.8 1.8v4.9a1.8 1.8 0 0 1 -1.8 1.8h-2.9a1.8 1.8 0 0 1 -1.8 -1.8v-4.9a1.8 1.8 0 0 1 1.8 -1.8z M5.2 16.5h4.6a1.2 1.2 0 0 1 1.2 1.2v1.1a1.2 1.2 0 0 1 -1.2 1.2h-4.6a1.2 1.2 0 0 1 -1.2 -1.2v-1.1a1.2 1.2 0 0 1 1.2 -1.2z\"/>",
  tSettings2: "<path d=\"M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M12 3.5v2.2M12 18.3v2.2M3.5 12h2.2M18.3 12h2.2M6 6l1.6 1.6M16.4 16.4L18 18M6 18l1.6-1.6M16.4 7.6L18 6 M6.2 12a5.8 5.8 0 1 0 11.6 0a5.8 5.8 0 1 0 -11.6 0\"/>",
  tChevronRight: "<path d=\"M9.5 6.5 L15 12 L9.5 17.5\"/>",
  tChevronDown: "<path d=\"M6.5 9.5 L12 15 L17.5 9.5\"/>",
  tDots: "<path d=\"M6 12h.01 M12 12h.01 M18 12h.01\"/>",
  tSelector: "<path d=\"M8 9.5 L12 5.5 L16 9.5 M8 14.5 L12 18.5 L16 14.5\"/>",
  tBell: "<path d=\"M6.5 16.5v-5a5.5 5.5 0 0 1 11 0v5l1.5 1.8H5z M10 20.2a2.2 2.2 0 0 0 4 0\"/>",
  tCode: "<path d=\"M8.5 7.5 L4 12 L8.5 16.5 M15.5 7.5 L20 12 L15.5 16.5 M13.2 5.5 L10.8 18.5\"/>",
  tCompass: "<path d=\"M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0 M15.500 8.500l-2 5-5 2 2-5z\"/>",
  tMap: "<path d=\"M3.500 6.500l5.500-2.500 6 2.500 5.500-2.500v13l-5.500 2.500-6-2.500-5.500 2.500z M9 4 L9 16.5 M15 6.5 L15 19\"/>",
  tRepeat: "<path d=\"M5 11V9.500A3 3 0 0 1 8 6.500h11 M16 3.5 L19 6.5 L16 9.5 M19 13v1.500a3 3 0 0 1-3 3H5 M8 14.5 L5 17.5 L8 20.5\"/>",
  tNotebook: "<path d=\"M7.2 3.5h9.6a2.2 2.2 0 0 1 2.2 2.2v12.6a2.2 2.2 0 0 1 -2.2 2.2h-9.6a2.2 2.2 0 0 1 -2.2 -2.2v-12.6a2.2 2.2 0 0 1 2.2 -2.2z M9 3.5 L9 20.5 M12 8 L16 8 M12 11.5 L16 11.5\"/>",
  tWorld: "<path d=\"M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0 M3.5 12 L20.5 12 M12 3.5c2.6 2.4 3.8 5.2 3.8 8.5s-1.2 6.100-3.8 8.5c-2.6-2.4-3.8-5.2-3.8-8.5s1.2-6.100 3.8-8.5z\"/>",
  tFolder: "<path d=\"M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2.2h7.4a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z\"/>",
  tArrowLeft: "<path d=\"M19 12 L5 12 M10.5 6.5 L5 12 L10.5 17.5\"/>",
  tArrowRight: "<path d=\"M5 12 L19 12 M13.5 6.5 L19 12 L13.5 17.5\"/>",
  tRefresh: "<path d=\"M19.5 12a7.5 7.5 0 0 1-13 5.1 M6.5 17.1 L6.5 13.2 M6.5 17.1 L10.4 17.1 M4.5 12a7.5 7.5 0 0 1 13-5.1 M17.5 6.9 L17.5 10.8 M17.5 6.9 L13.6 6.9\"/>",
  tExternalLink: "<path d=\"M13 5h6v6 M19 5 L11 13 M17 14v3.5a2 2 0 0 1-2 2H6.5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2H10\"/>",
  tX: "<path d=\"M6 6 L18 18 M18 6 L6 18\"/>",
  tPhoto: "<path d=\"M6 4.5h12a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M7.3 10a1.7 1.7 0 1 0 3.4 0a1.7 1.7 0 1 0 -3.4 0 M4 17.500l4.500-4.500 3.500 3.500 3-3 5 5\"/>",
  tFile: "<path d=\"M14 3.5H7.5a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V8z M14 3.5 L14 8 L18.5 8\"/>",
  tNews: "<path d=\"M7 4.5h10a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-10a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M8 9 L16 9 M8 12.5 L16 12.5 M8 16 L12.5 16\"/>",
  tMapPin: "<path d=\"M12 20.500s6-5.500 6-10.500a6 6 0 0 0-12 0c0 5 6 10.500 6 10.500z M9.8 10a2.2 2.2 0 1 0 4.4 0a2.2 2.2 0 1 0 -4.4 0\"/>",
  tPlayerPlay: "<path d=\"M8 5.8v12.4a.9.9 0 0 0 1.4.75l9.2-6.2a.9.9 0 0 0 0-1.5L9.4 5.05A.9.9 0 0 0 8 5.8z\"/>",
  tTrash: "<path d=\"M4.5 7 L19.5 7 M9.5 7V4.8a.8.8 0 0 1 .8-.8h3.4a.8.8 0 0 1 .8.8V7 M6.5 7l.8 11.2a2 2 0 0 0 2 1.8h5.4a2 2 0 0 0 2-1.8L17.5 7 M10 11 L10 16 M14 11 L14 16\"/>",
  tUserCircle: "<path d=\"M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0 M9 10a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M6.500 18.200a6.500 6.500 0 0 1 11 0\"/>",
  tSparkles: "<path d=\"M10.5 7Q12.32 11.68 17 13.5Q12.32 15.32 10.5 20Q8.68 15.32 4 13.5Q8.68 11.68 10.5 7z M18 3Q18.84 5.16 21 6Q18.84 6.84 18 9Q17.16 6.84 15 6Q17.16 5.16 18 3z M18 16.3Q18.62 17.88 20.2 18.5Q18.62 19.12 18 20.7Q17.38 19.12 15.8 18.5Q17.38 17.88 18 16.3z\"/>",
  tMessage: "<path d=\"M5.5 5h13a2 2 0 0 1 2 2v8.2a2 2 0 0 1-2 2h-7L7 20.5v-3.3H5.5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M8 9.5 L16 9.5 M8 12.8 L13 12.8\"/>",
  tWorldWww: "<path d=\"M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0 M3.5 12 L20.5 12 M12 3.5c2.2 2.700 3.300 5.500 3.300 8.500S14.200 17.800 12 20.500 M12 3.5c-2.200 2.700-3.300 5.500-3.300 8.500S9.800 17.800 12 20.500\"/>",
  tBrandSafari: "<path d=\"M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0 M15.500 8.500l-2 5-5 2 2-5z\"/>",
  tBrowser: "<path d=\"M6 4.5h12a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M3.5 9 L20.5 9 M6.8 6.8h.01 M9.5 6.8h.01\"/>",
  tClock: "<path d=\"M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0 -17 0 M12 7.5 L12 12 L15.5 14\"/>",
  tCalendarRepeat: "<path d=\"M6 5.5h12a2.5 2.5 0 0 1 2.5 2.5v10a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-10a2.5 2.5 0 0 1 2.5 -2.5z M3.5 10 L20.5 10 M8 3.5 L8 7 M16 3.5 L16 7 M9 15a3 3 0 0 1 5-1 M15 15a3 3 0 0 1-5 1\"/>",
  tFolders: "<path d=\"M7 6.5V5.7a1.7 1.7 0 0 1 1.7-1.7h2.6l1.6 1.8h5.4a1.7 1.7 0 0 1 1.7 1.7v6.5a1.7 1.7 0 0 1-1.7 1.7H17 M3.5 9.5a1.7 1.7 0 0 1 1.7-1.7h2.6l1.6 1.8h5.4a1.7 1.7 0 0 1 1.7 1.7v6.2a1.7 1.7 0 0 1-1.7 1.7H5.2a1.7 1.7 0 0 1-1.7-1.7z\"/>",
  tFiles: "<path d=\"M15.5 3.5H10a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h7a2 2 0 0 0 2-2V7.5z M15.5 3.5 L15.5 7.5 L19 7.5 M5.5 7.5v11a2 2 0 0 0 2 2h8\"/>",
  tBook2: "<path d=\"M5.500 5.500a2 2 0 0 1 2-2H19v14.500H7.500a2 2 0 0 0-2 2z M5.500 18V5.500 M9 7.5 L15.5 7.5 M7.500 20.500H19v-2.500\"/>",
  tArrowUp: "<path d=\"M12 19 L12 5 M6.5 10.5 L12 5 L17.5 10.5\"/>",
  tAdjustmentsHorizontal: "<path d=\"M4.5 7 L19.5 7 M4.5 17 L19.5 17 M6.8 7a2.2 2.2 0 1 0 4.4 0a2.2 2.2 0 1 0 -4.4 0 M13.3 17a2.2 2.2 0 1 0 4.4 0a2.2 2.2 0 1 0 -4.4 0\"/>",
  tRoute: "<path d=\"M4.5 18a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M15.5 6a2 2 0 1 0 4 0a2 2 0 1 0 -4 0 M8.500 18H15a3 3 0 0 0 0-6H9a3 3 0 0 1 0-6h6.500\"/>",
  tCube: "<path d=\"M12 3.500l7.800 4.300v8.400L12 20.500l-7.800-4.300V7.800z M4.200 7.800L12 12.100l7.800-4.300 M12 12.1 L12 20.5\"/>",
};

Object.entries(TI).forEach(([k, v]) => { P[k] = v; });
const ti = (n, s = 18) => `<svg class="ti" width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">${TI[n] || P[n] || ""}</svg>`;
const mem = { get(k, d) { try { const v = localStorage.getItem("cascade-shell-" + k); return v ? JSON.parse(v) : d; } catch { return d; } }, set(k, v) { try { localStorage.setItem("cascade-shell-" + k, JSON.stringify(v)); } catch {} } };

document.head.insertAdjacentHTML("beforeend", `<style id="cascadeShell">
:root{--font:"Segoe UI Variable Text","Segoe UI Variable","Segoe UI",Cascade Sans,ui-sans-serif,system-ui,sans-serif;--serif:"Iowan Old Style",Charter,Georgia,Cambria,serif;--side-w:240px}
body{font-size:14px;font-weight:350}
.sidebar{width:var(--side-w);flex:0 0 var(--side-w);padding:0;gap:0;background:var(--side-bg,rgba(244,248,253,.5));border-right:1px solid var(--line-2)}
.app.collapsed .sidebar{margin-left:calc(-1 * var(--side-w))}
.sidebar .brand{height:56px;padding:0 12px 0 16px;gap:4px}
.sidebar .brand strong{font-size:15px;font-weight:550;letter-spacing:.01em}
.sidebar .brand .icon-btn{width:32px;height:32px;border-radius:10px;color:var(--text-3)}
.sidebar .brand .icon-btn:hover{color:var(--text);background:var(--hover)}
.cascademark{width:26px;height:26px}
.sb-nav{display:flex;flex-direction:column;padding:0 8px;margin-bottom:14px}
.sb-item{height:40px;width:100%;display:flex;align-items:center;gap:14px;padding:0 12px;border-radius:12px;color:var(--text);opacity:.86;font-size:14px;font-weight:350;text-align:left;border:0;background:none;box-shadow:none;transition:background .15s,opacity .15s}
.sb-item:hover{background:var(--hover);opacity:1;transform:none}
.sb-item.active{background:var(--hover);opacity:1}
.sb-item .ti{flex:0 0 18px;opacity:.9}
.sb-item .kbd{margin-left:auto;font-size:12px;color:var(--text-3)}
#newChat.sb-item{height:40px;border:0;background:none;box-shadow:none}
#newChat.sb-item:hover{background:var(--hover)}
#newChat>svg.i{display:none}
.sb-scroll{flex:1;min-height:0;overflow:auto;display:flex;flex-direction:column;padding:0 8px}
.sb-sec{display:flex;flex-direction:column;margin-bottom:10px}
.sb-sec.grow{flex:1;min-height:120px}
.sb-head{height:32px;display:flex;align-items:center;gap:6px;padding:0 6px 0 10px;border-radius:10px;color:var(--text-3);font-size:14px;font-weight:350;width:100%;text-align:left}
.sb-head:hover{background:var(--hover)}
.sb-head .grow{flex:1}
.sb-head .ti{transition:transform .18s;opacity:.8}
.sb-head .sb-add{width:24px;height:24px;border-radius:8px;display:grid;place-items:center;color:var(--text-3);opacity:0}
.sb-head:hover .sb-add{opacity:1}.sb-head .sb-add:hover{background:var(--hover);color:var(--text)}
.sb-sec.closed .sb-head>.ti:last-child{transform:rotate(-90deg)}
.sb-sec.closed .sb-body{display:none}
.sb-body{display:flex;flex-direction:column}
.sb-row{height:32px;display:flex;align-items:center;gap:8px;padding:0 10px 0 12px;border-radius:10px;color:var(--text);opacity:.86;font-size:14px;width:100%;text-align:left;white-space:nowrap;overflow:hidden}
.sb-row span{overflow:hidden;text-overflow:ellipsis;flex:1}
.sb-row:hover{background:var(--hover);opacity:1}.sb-row.active{background:var(--hover);opacity:1}
.sb-empty{padding:4px 12px;color:var(--text-3);font-size:14px}
.sidebar .chat-list{flex:1;overflow:visible}
.sidebar .chat-item{height:32px;border-radius:10px;padding:0 8px 0 12px;font-size:14px;font-weight:350}
.sidebar .chat-item .t{opacity:.86}
.sidebar .chat-item.active{background:var(--hover)}
.sidebar .group-label{padding:10px 12px 4px;font-size:12px;color:var(--text-3)}
.sidebar .empty-list{padding:4px 12px;text-align:left;color:var(--text-3);font-size:14px}
.sb-search{margin:0 0 6px;display:none}
.sb-search.open{display:block}
.sb-search .input{height:34px;border-radius:10px;background:var(--hover);border-color:transparent}
.sb-foot{display:flex;align-items:center;gap:4px;padding:10px 12px 12px 12px;border-top:1px solid var(--line-2)}
.sb-me{flex:1;min-width:0;display:flex;align-items:center;gap:10px;padding:4px;border-radius:12px;text-align:left}
.sb-me:hover{background:var(--hover)}
.sb-me .who{min-width:0;flex:1}
.sb-me b{display:block;font-size:14px;font-weight:400;color:var(--text);opacity:.65;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;line-height:18px}
.sb-me small{display:block;font-size:11px;color:var(--text-3);line-height:12px}
.sb-foot .icon-btn{width:32px;height:32px;border-radius:10px}
#settingsOpen.sb-gear{width:32px;height:32px;padding:0;justify-content:center;border-radius:10px}
#settingsOpen.sb-gear>svg.i{margin:0}
.avatar{border-radius:50%;background:var(--accent-soft);color:var(--accent);display:grid;place-items:center;font-weight:550;overflow:hidden;flex:0 0 auto;font-size:12px}
.avatar img{width:100%;height:100%;object-fit:cover;display:block}
.sidebar-bottom{display:none}
.sidebar>.field-ico{display:none}
#modeToggle{display:none!important}
.topbar{grid-template-columns:1fr auto;background:transparent;border-bottom:0;backdrop-filter:none;-webkit-backdrop-filter:none}
.top-actions{gap:2px}
.top-actions .icon-btn{width:34px;height:34px;border-radius:10px}
#artBtn,#mediaBtn{display:none!important}
.msg.assistant .bubble,.assistant .bubble{font-family:var(--serif);font-size:16px;line-height:1.65;font-weight:400}
.assistant .bubble code,.assistant .bubble pre{font-family:var(--mono)}
.page{flex:1;min-width:0;overflow:auto;padding:36px 40px 60px}
.page[hidden]{display:none}
.page-in{max-width:980px;margin:0 auto}
.page-head{display:flex;align-items:flex-end;gap:12px;margin-bottom:18px}
.page-head .grow{flex:1}
.page h1{font-size:26px;font-weight:450;margin:0;color:var(--heading);letter-spacing:-.01em}
.page .lede{color:var(--text-3);margin:6px 0 0;font-size:14px;line-height:1.5}
.page .hint{color:var(--text-3);font-size:12.5px}
.p-cards{display:grid;grid-template-columns:repeat(auto-fill,minmax(270px,1fr));gap:12px}
.p-card{border:1px solid var(--line-2);background:var(--hover);border-radius:16px;padding:16px;display:flex;flex-direction:column;gap:8px;min-width:0}
.p-card:hover{border-color:var(--line)}
.p-card.click{cursor:pointer}
.p-card h3{margin:0;font-size:15px;font-weight:500;line-height:1.35;color:var(--heading)}
.p-card p{margin:0;color:var(--text-2);font-size:13px;line-height:1.55}
.p-meta{font-size:12px;color:var(--text-3);display:flex;gap:8px;align-items:center;flex-wrap:wrap}
.p-actions{display:flex;gap:6px;margin-top:auto;padding-top:4px}
.p-chips{display:flex;gap:6px;flex-wrap:wrap;margin-bottom:18px}
.p-chip{height:32px;padding:0 14px;border-radius:999px;border:1px solid var(--line);color:var(--text-2);font-size:13px;display:inline-flex;align-items:center;gap:6px}
.p-chip:hover{color:var(--text);border-color:var(--text-3)}
.p-chip.active{background:var(--text);color:var(--bg-base,#fff);border-color:var(--text)}
.p-row{display:flex;gap:8px;align-items:center;flex-wrap:wrap}
.p-list{display:flex;flex-direction:column;gap:8px}
.p-sec{font-size:13px;color:var(--text-3);margin:22px 0 10px}
.p-empty{border:1px dashed var(--line);border-radius:16px;padding:28px;text-align:center;color:var(--text-3)}
.p-input{height:40px;border-radius:12px;padding:0 14px;background:var(--hover);border:1px solid var(--line-2);color:var(--text);font:inherit;min-width:0}
.p-input:focus{outline:none;border-color:var(--line)}
textarea.p-input{height:auto;padding:10px 14px;resize:vertical;line-height:1.5}
.p-switch{width:34px;height:20px;border-radius:999px;background:var(--line);position:relative;flex:0 0 auto}
.p-switch i{position:absolute;top:2px;left:2px;width:16px;height:16px;border-radius:50%;background:var(--text);transition:left .15s}
.p-switch.on{background:var(--accent)}.p-switch.on i{left:16px;background:#fff}
.map-wrap{display:grid;grid-template-columns:320px 1fr;gap:14px;height:calc(100vh - 170px);min-height:420px}
.map-side{display:flex;flex-direction:column;gap:10px;min-height:0;overflow:auto}
.map{position:relative;border-radius:16px;overflow:hidden;border:1px solid var(--line-2);background:#2a2c2e;cursor:grab;touch-action:none;user-select:none}
.map.grabbing{cursor:grabbing}.map.picking{cursor:crosshair}
.map canvas{position:absolute;inset:0;display:block}
.map>svg{position:absolute;inset:0;width:100%;height:100%;pointer-events:none}
.map-zoom{position:absolute;right:10px;top:10px;display:flex;flex-direction:column;gap:4px}
.map-zoom button{width:32px;height:32px;border-radius:10px;background:var(--panel);border:1px solid var(--line);color:var(--text);display:grid;place-items:center}
.map-attr{position:absolute;right:6px;bottom:4px;font-size:10.5px;color:#333;background:rgba(255,255,255,.7);padding:1px 6px;border-radius:6px}
.apps-pop{position:fixed;z-index:120;width:560px;display:grid;grid-template-columns:1fr 1fr;gap:2px;background:var(--panel);border:1px solid var(--line);border-radius:18px;box-shadow:var(--shadow);padding:8px;animation:pop .16s ease}
.apps-pop button{display:flex;align-items:center;gap:12px;width:100%;padding:10px 12px;border-radius:12px;text-align:left;color:var(--text)}
.apps-pop button:hover{background:var(--hover)}
.apps-pop .ico{width:36px;height:36px;border-radius:11px;background:var(--hover);display:grid;place-items:center;flex:0 0 auto}
.apps-pop b{display:block;font-weight:500;font-size:14px}.apps-pop small{display:block;color:var(--text-3);font-size:12px;line-height:1.35}
.map-note{position:absolute;left:12px;bottom:10px;font-size:12px;color:var(--text-2);background:var(--panel);padding:6px 10px;border-radius:10px;max-width:70%}
.stop{display:flex;align-items:center;gap:8px;padding:8px 10px;border-radius:12px;background:var(--hover);font-size:13px}
.stop b{width:20px;height:20px;border-radius:50%;background:var(--accent);color:#111;font-size:11px;display:grid;place-items:center;flex:0 0 auto}
.stop span{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.place{padding:9px 10px;border-radius:12px;cursor:pointer;font-size:13px;line-height:1.4;display:flex;gap:8px;align-items:flex-start}
.place:hover{background:var(--hover)}
.place.active{background:var(--hover);box-shadow:inset 3px 0 0 var(--accent)}
.side-dock{width:min(720px,52vw);flex:0 0 auto}
.web-bar{display:flex;align-items:center;gap:4px;padding:8px 10px;border-bottom:1px solid var(--line-2)}
.web-bar .icon-btn{width:30px;height:30px;border-radius:9px}
.web-bar input{flex:1;height:32px;border-radius:10px;border:1px solid var(--line-2);background:var(--hover);color:var(--text);padding:0 12px;font:inherit;font-size:13px;min-width:0}
.web-host{flex:1;min-height:0;position:relative;display:grid;place-items:center;color:var(--text-3);font-size:13px;text-align:center;padding:20px}
.web-tabs{display:flex;gap:2px;padding:2px;border-radius:10px;background:var(--hover)}
.web-tabs button{height:26px;padding:0 10px;border-radius:8px;font-size:12px;color:var(--text-2)}
.web-tabs button.active{background:var(--glass-2);color:var(--text)}
.hub-sec{font-size:12px;color:var(--text-3);padding:12px 14px 6px}
.hub-row{display:flex;align-items:center;gap:10px;padding:8px 14px;cursor:pointer;font-size:13.5px}
.hub-row:hover{background:var(--hover)}
.hub-row span{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.hub-row small{color:var(--text-3);font-size:12px}
.sp-veil{position:fixed;inset:0;z-index:300;background:rgba(0,0,0,.45);display:flex;align-items:center;justify-content:center}
.onb{position:fixed;inset:0;z-index:300;background:var(--bg-base,#0c0c0c);display:flex;align-items:center;justify-content:center;overflow:auto;animation:fadeIn .3s ease;font-family:var(--font)}
.onb-in{position:relative;width:min(560px,calc(100vw - 48px));display:flex;flex-direction:column;gap:12px;padding-bottom:6vh}
.onb-close{position:absolute;right:18px;top:16px;z-index:2}
.onb-head{display:flex;align-items:center;gap:14px;margin:0 0 14px;font-size:30px;font-weight:500;letter-spacing:-.02em;line-height:1.15;color:var(--heading)}
.onb-head .st-mascot{width:42px;height:42px}
.onb-say{font-size:15px;line-height:1.6;color:var(--text-2);margin:0 0 8px}
.onb-q{font-size:15px;line-height:1.6;color:var(--text-2);margin:0 0 4px}
.onb-opt{display:flex;align-items:center;gap:12px;height:52px;padding:0 16px;border-radius:14px;background:var(--composer,var(--hover));border:1px solid transparent;color:var(--text);font-size:14.5px;font-weight:500;text-align:left;width:100%;transition:background .15s,border-color .15s}
.onb-opt:hover{background:var(--hover)}
.onb-opt.active{border-color:var(--line)}
.onb-opt kbd{width:24px;height:24px;border-radius:7px;border:1px solid var(--line-2);display:grid;place-items:center;font:inherit;font-size:12px;color:var(--text-3)}
.onb-row{display:flex;gap:10px;align-items:center}
.onb-foot{display:flex;justify-content:space-between;align-items:center;margin-top:14px}
.onb-dots{display:flex;gap:6px}.onb-dots i{width:18px;height:4px;border-radius:2px;background:var(--line)}.onb-dots i.on{background:var(--text)}
.onb-swatches{display:grid;grid-template-columns:repeat(4,1fr);gap:10px}
.onb-sw{border-radius:14px;border:1px solid var(--line-2);background:var(--composer,var(--hover));padding:8px;display:flex;flex-direction:column;gap:6px;font-size:12.5px;color:var(--text-2);text-align:left}
.onb-sw.active{border-color:var(--text)}
.onb-sw span{height:46px;border-radius:9px;display:block}
.nb-src{display:flex;align-items:center;gap:10px;padding:10px 12px;border-radius:12px;background:var(--hover);font-size:13px}
.nb-src span{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.nb-answer{font-family:var(--serif);font-size:15.5px;line-height:1.65}
.run-ok{color:var(--green)}.run-bad{color:var(--red)}
:root[data-cascade-tone="dark"] .btn{background:var(--hover);border-color:var(--line)}
:root[data-cascade-tone="dark"] .btn:hover{background:color-mix(in srgb,var(--text) 10%,transparent);border-color:var(--line)}
:root[data-cascade-tone="dark"] .btn.primary{background:var(--accent);border-color:var(--accent);color:var(--on-accent,#fff)}
:root[data-cascade-tone="dark"] .seg button.active{background:var(--glass-2);color:var(--text);box-shadow:none}
:root[data-cascade-tone="dark"] .input,:root[data-cascade-tone="dark"] .textarea{background:var(--hover)}
:root[data-cascade-tone="dark"] .input:focus,:root[data-cascade-tone="dark"] .textarea:focus{border-color:var(--line);box-shadow:none}
:root[data-cascade-tone="dark"] .rename,:root[data-cascade-tone="dark"] .ob,:root[data-cascade-tone="dark"] .cselect,:root[data-cascade-tone="dark"] .row,:root[data-cascade-tone="dark"] .card,:root[data-cascade-tone="dark"] .domain,:root[data-cascade-tone="dark"] .provider,:root[data-cascade-tone="dark"] .hf-row,:root[data-cascade-tone="dark"] .mem-text,:root[data-cascade-tone="dark"] .fn-ico,:root[data-cascade-tone="dark"] .fpal-search input,:root[data-cascade-tone="dark"] .flow-name:hover,:root[data-cascade-tone="dark"] .flow-name:focus{background:var(--hover)}
:root[data-cascade-tone="dark"] .ob:hover,:root[data-cascade-tone="dark"] .ob.open,:root[data-cascade-tone="dark"] .cselect:hover,:root[data-cascade-tone="dark"] .diff-toggle:hover,:root[data-cascade-tone="dark"] .row:hover,:root[data-cascade-tone="dark"] .provider:hover,:root[data-cascade-tone="dark"] .fempty .addbig:hover{background:color-mix(in srgb,var(--text) 10%,transparent)}
:root[data-cascade-tone="dark"] .mode-thumb,:root[data-cascade-tone="dark"] .nav-btn.active,:root[data-cascade-tone="dark"] .fnode,:root[data-cascade-tone="dark"] .fzoom,:root[data-cascade-tone="dark"] .fhelp,:root[data-cascade-tone="dark"] .cascademark{background:var(--glass-2)}
:root[data-cascade-tone="dark"] .fmenu,:root[data-cascade-tone="dark"] .tooltip,:root[data-cascade-tone="dark"] .flow,:root[data-cascade-tone="dark"] .fpal,:root[data-cascade-tone="dark"] .fpanel{background:var(--panel)}
:root[data-cascade-tone="dark"] .fc{background:var(--bg-base)}
:root[data-cascade-tone="dark"] .composer{background:var(--glass-2)}
:root[data-cascade-tone="dark"] .composer{border-color:var(--line);box-shadow:none}
:root[data-cascade-tone="dark"] .nav-btn.active{color:var(--text)}
@media(max-width:900px){.map-wrap{grid-template-columns:1fr;height:auto}.map{height:420px}.page{padding:24px 18px}}
</style>`);

const sidebar = $(".sidebar");
const keep = { collapse: $("#collapseBtn"), newChat: $("#newChat"), search: $("#convSearch"), list: $("#chatList"), settings: $("#settingsOpen") };
const NAV = [
  ["artifacts", "Artifacts", "tLayoutCollage"],
  ["maps", "Maps", "tMap"],
  ["routines", "Routines", "tRepeat"],
  ["lookout", "Lookout", "tBell"],
  ["customize", "Customize", "tSettings2"],
];
sidebar.innerHTML = `<div class="brand"><div class="cascademark" data-i="sparkles"></div><strong>Cascade</strong><button class="icon-btn" id="sbSearchBtn" title="Search sessions">${ti("tSearch")}</button></div>
<nav class="sb-nav" id="sbNav"></nav>
<div class="sb-scroll">
  <div class="sb-sec grow" data-sec="sessions"><button class="sb-head" data-sec-toggle="sessions"><span class="grow" id="sbSessionsTitle">Sessions</span>${ti("tChevronDown", 16)}</button><div class="sb-body"><div class="sb-search" id="sbSearch"></div></div></div>
</div>
<div class="sb-foot"><button class="sb-me" id="sbMe" title="Profile"></button></div>`;
$(".brand", sidebar).appendChild(keep.collapse);
keep.collapse.removeAttribute("data-i");
keep.collapse.innerHTML = ti("tLayoutSidebar");
const nav = $("#sbNav");
keep.newChat.className = "sb-item";
keep.newChat.innerHTML = `${ti("tPlus")}<span>New</span><span class="kbd">Ctrl K</span>`;
nav.appendChild(keep.newChat);
nav.insertAdjacentHTML("beforeend", NAV.map(([id, label, icon]) => `<button class="sb-item" data-nav="${id}">${ti(icon)}<span>${label}</span></button>`).join(""));
$("#sbSearch").appendChild(keep.search);
keep.search.className = "input";
$('[data-sec="sessions"] .sb-body').appendChild(keep.list);
keep.settings.className = "icon-btn sb-gear";
keep.settings.removeAttribute("data-i");
keep.settings.innerHTML = ti("tSettings2");
keep.settings.title = "Settings";
$(".sb-foot").appendChild(keep.settings);
hydrate(sidebar);

const closed = mem.get("closed", {});
function paintSections() { $$(".sb-sec[data-sec]").forEach(s => s.classList.toggle("closed", !!closed[s.dataset.sec])); }
paintSections();

function initials() {
  const a = SD.acct || {};
  const name = (a.call_me || a.full_name || "").trim();
  if (!name) return "";
  return name.split(/\s+/).slice(0, 2).map(w => w[0]).join("").toUpperCase();
}
B.avatar = (size = 28) => {
  const a = SD.acct || {};
  const inner = a.avatar ? `<img loading="lazy" decoding="async" src="${esc(a.avatar)}" alt="">` : initials() ? esc(initials()) : ti("tUserCircle", Math.round(size * .7));
  return `<span class="avatar" style="width:${size}px;height:${size}px;font-size:${Math.round(size * .4)}px">${inner}</span>`;
};
function displayName() { const a = SD.acct || {}; return (a.call_me || a.full_name || "").trim() || "You"; }
function paintMe() {
  const model = typeof MODELS === "object" ? (MODELS.find(m => m.id === S.model) || {}).label : "";
  const net = B.boot && B.boot.network ? (B.boot.network.mode === "Deny" ? "Offline" : "Online by your rules") : "";
  $("#sbMe").innerHTML = `${B.avatar(28)}<span class="who"><b>${esc(displayName())}</b><small>${esc(model && model !== "No model" ? model : net || "On this computer")}</small></span>`;
}
B.paintMe = paintMe;

function pickImage() {
  return new Promise(resolve => {
    const input = document.createElement("input");
    input.type = "file"; input.accept = "image/png,image/jpeg,image/webp,image/gif";
    input.onchange = () => {
      const file = input.files && input.files[0];
      if (!file) return resolve(null);
      if (file.size > 20 * 1048576) { toast("Pick a picture under 20 MB"); return resolve(null); }
      const url = URL.createObjectURL(file), img = new Image();
      img.onload = () => {
        const side = 192, c = document.createElement("canvas");
        c.width = c.height = side;
        const s = Math.min(img.width, img.height), x = (img.width - s) / 2, y = (img.height - s) / 2;
        c.getContext("2d").drawImage(img, x, y, s, s, 0, 0, side, side);
        URL.revokeObjectURL(url);
        resolve(c.toDataURL("image/jpeg", .86));
      };
      img.onerror = () => { URL.revokeObjectURL(url); toast("That picture could not be read"); resolve(null); };
      img.src = url;
    };
    input.click();
  });
}
function saveProfile(patch) {
  Object.assign(SD.acct, patch);
  B.saveConfig({ profile: Object.assign({}, SD.acct) }, true);
  paintMe();
}
async function chooseAvatar() { const data = await pickImage(); if (data) { saveProfile({ avatar: data }); if ($("#setBody")) renderSettings(); if ($(".onb")) onb.paint(); } }
document.addEventListener("click", e => {
  const x = e.target.closest && e.target.closest("[data-shell]");
  if (!x) return;
  e.stopPropagation();
  if (x.dataset.shell === "avatarPick") chooseAvatar();
  if (x.dataset.shell === "avatarClear") { saveProfile({ avatar: "" }); if ($("#setBody")) renderSettings(); }
}, true);

const content = $(".content");
content.insertAdjacentHTML("afterbegin", `<section class="page" id="page" hidden></section>`);
const pageEl = $("#page");
const V = { page: null, arg: null };
const PAGES = {};

function sidePanels() { return $$(".content > aside.file-panel"); }
function hidePanels() { sidePanels().forEach(p => { p.hidden = true; }); $$(".top-actions .icon-btn.active").forEach(b => b.classList.remove("active")); web.place(); }

function openPage(id, arg) {
  V.page = id; V.arg = arg;
  S.pageSpace = ["discover", "finance", "health", "academic", "patents"].includes(id) ? id : null;
  hidePanels();
  $("#stage").hidden = true;
  pageEl.hidden = false;
  pageEl.scrollTop = 0;
  paintNav();
  const t = $("#convTitle"); if (t) t.textContent = { discover: "Discover", artifacts: "Artifacts", ideas: "Ideas", maps: "Maps", routines: "Routines", lookout: "Lookout", notebook: "Notebook", notebooks: "Notebooks", finance: "Finance", health: "Health", academic: "Academic", patents: "Patents", agents: "Scade" }[id] || "";
  PAGES[id].open(arg);
}
function closePage() {
  if (!V.page) return;
  if (PAGES[V.page] && PAGES[V.page].close) PAGES[V.page].close();
  V.page = null; V.arg = null; S.pageSpace = null;
  pageEl.hidden = true; pageEl.innerHTML = "";
  $("#stage").hidden = false;
  const c = conv(), t = $("#convTitle"); if (t) t.textContent = c ? c.title : "New chat";
  paintNav();
}
B.openPage = openPage; B.closePage = closePage;
B.shell = { pages: PAGES, pageEl, view: V, nav, keep, ti, head: (...a) => head(...a), mem, paintNav: () => paintNav(), repaint: () => repaintPage() };
function repaintPage() { if (V.page && PAGES[V.page]) PAGES[V.page].paint(); }

function paintNav() {
  $$("#sbNav [data-nav]").forEach(b => {
    const id = b.dataset.nav;
    b.classList.toggle("active", V.page === id);
  });
  keep.newChat.classList.toggle("active", !V.page && S.mode === "chat" && !S.active);
  $$("#sbNotebooks [data-nb]").forEach(b => b.classList.toggle("active", V.page === "notebook" && V.arg === b.dataset.nb));
  $("#sbSessionsTitle").textContent = "Sessions";
}

nav.addEventListener("click", e => {
  const b = e.target.closest("[data-nav]");
  if (!b) return;
  const id = b.dataset.nav;
  if (id === "customize") { openSettings("appearance"); return; }
  openPage(id);
});
keep.newChat.addEventListener("click", () => { closePage(); if (S.mode !== "chat") setMode("chat"); paintNav(); }, true);
keep.list.addEventListener("click", e => { if (e.target.closest(".chat-item[data-id]") && !e.target.closest("[data-more],[data-del]")) closePage(); }, true);
$("#sbSearchBtn").onclick = () => {
  const box = $("#sbSearch"), open = !box.classList.contains("open");
  box.classList.toggle("open", open);
  if (closed.sessions) { closed.sessions = false; mem.set("closed", closed); paintSections(); }
  if (open) keep.search.focus(); else { keep.search.value = ""; renderList(); }
};
sidebar.addEventListener("click", e => {
  const add = e.target.closest("[data-nb-new]");
  if (add) { e.stopPropagation(); newNotebook(); return; }
  const t = e.target.closest("[data-sec-toggle]");
  if (t) { const k = t.dataset.secToggle; closed[k] = !closed[k]; mem.set("closed", closed); paintSections(); return; }
  const nb = e.target.closest("[data-nb]");
  if (nb) openPage("notebook", nb.dataset.nb);
});
$("#sbMe").onclick = () => openSettings("account");

const baseSetMode = window.setMode;
window.setMode = function (m, after) { baseSetMode(m, after); setTimeout(paintNav, 260); };
const shellRenderAll = window.renderAll;
window.renderAll = function () { shellRenderAll(); paintNav(); paintMe(); if (B.filesPanel && B.filesPanel.open()) B.filesPanel.refresh(); };

function openChat(id) {
  const c = S.convs.find(x => x.id === id);
  if (!c) { toast("That chat is no longer here"); return false; }
  closePage();
  if (c.mode !== S.mode) setMode(c.mode, () => { S.active = id; });
  else { S.active = id; renderAll(); }
  return true;
}
B.openChat = openChat;

function waitFor(sel, root, ms = 2500) {
  return new Promise(resolve => {
    const t0 = Date.now();
    const tick = () => { const el = $(sel, root); if (el) return resolve(el); if (Date.now() - t0 > ms) return resolve(null); setTimeout(tick, 80); };
    tick();
  });
}
async function reveal(btnSel, panelSel, itemSel) {
  const btn = $(btnSel), panel = $(panelSel);
  if (!btn || !panel) return;
  if (panel.hidden) btn.click();
  if (!itemSel) return;
  const item = await waitFor(itemSel, panel);
  if (item) item.click();
}
B.reveal = reveal;

const topActions = $(".top-actions");
const meshBtn = $("#meshBtn");
const webBtn = document.createElement("button");
webBtn.className = "icon-btn"; webBtn.id = "webBtn"; webBtn.title = "Browser"; webBtn.innerHTML = ti("tWorld");
const hubBtn = document.createElement("button");
hubBtn.className = "icon-btn"; hubBtn.id = "hubBtn"; hubBtn.title = "Files made in this chat"; hubBtn.innerHTML = ti("tFolder");
if (meshBtn) { meshBtn.innerHTML = ti("tCube"); meshBtn.before(webBtn); meshBtn.after(hubBtn); } else { topActions.prepend(hubBtn); topActions.prepend(webBtn); }
const appsBtn = document.createElement("button");
appsBtn.className = "icon-btn"; appsBtn.id = "appsBtn"; appsBtn.title = "Discover and more"; appsBtn.innerHTML = ti("tLayoutGrid");
hubBtn.after(appsBtn);
const APPS = [
  ["discover", "tCompass", "Discover", "News and stories through Cascade's private search"],
  ["finance", "tChartLine", "Finance", "Markets, watchlist, crypto and currencies"],
  ["health", "tHeartbeat", "Health", "Conditions, medicines and research"],
  ["academic", "tSchool", "Academic", "Papers from OpenAlex and arXiv"],
  ["patents", "tCertificate", "Patents", "Patents and applications worldwide"],
  ["search", "tSearch", "Cascade Search", "Private web search in its own window"],
  ["maps", "tMap", "Maps", "OpenStreetMap on this computer"],
  ["firewall", "tShield", "Firewall", "Choose what Cascade may connect to"],
  ["artifacts", "tLayoutCollage", "Artifacts", "Everything Cascade has made for you"],
  ["ideas", "tBulb", "Ideas", "What you asked in chats and projects you deleted"],
  ["git", "tGitBranch", "Source control", "Changes, commits, branches and pushes"],
  ["graph", "tSitemap", "Code graph", "Symbols, callers and the impact of a change"],
  ["scrapbox", "tNotebook", "Scrapbox", "Linked pages with links and tags"],
  ["agents", "tHeartbeat", "Scade", "Agents on your MCP servers and what they did"],
  ["mods", "tPuzzle", "Mods", "Themes, model layouts and prompt fragments"],
];
function closeApps() { const p = $(".apps-pop"); if (p) p.remove(); appsBtn.classList.remove("active"); web.place(); }
appsBtn.onclick = e => {
  e.stopPropagation();
  if ($(".apps-pop")) { closeApps(); return; }
  const r = appsBtn.getBoundingClientRect();
  const pop = document.createElement("div");
  pop.className = "apps-pop fmenu-like";
  pop.style.top = (r.bottom + 6) + "px";
  pop.style.right = Math.max(8, innerWidth - r.right) + "px";
  pop.innerHTML = APPS.map(([id, icon, name, sub]) => `<button data-app="${id}"><span class="ico">${ti(icon, 18)}</span><span><b>${name}</b><small>${sub}</small></span></button>`).join("");
  document.body.appendChild(pop);
  appsBtn.classList.add("active");
  web.place();
};
document.addEventListener("mousedown", e => { if ($(".apps-pop") && !e.target.closest(".apps-pop") && !e.target.closest("#appsBtn")) closeApps(); });
document.addEventListener("click", e => {
  const b = e.target.closest && e.target.closest(".apps-pop [data-app]");
  if (!b) return;
  const id = b.dataset.app;
  closeApps();
  if (id === "search") call("search_open").catch(fail);
  else openPage(id);
});

$("#filePanel").insertAdjacentHTML("afterend", `<aside class="file-panel side-dock" id="webPanel" hidden><div class="web-strip" id="webStrip"></div><div class="web-bar"><button class="icon-btn" data-web="back" title="Back">${ti("tArrowLeft")}</button><button class="icon-btn" data-web="forward" title="Forward">${ti("tArrowRight")}</button><button class="icon-btn" data-web="reload" title="Reload">${ti("tRefresh")}</button><div class="web-addr"><span class="web-lock" id="webLock"></span><input id="webUrl" placeholder="Search or enter an address" spellcheck="false" autocomplete="off"></div><button class="icon-btn" data-web="star" id="webStar" title="Bookmark this page">${ti("tStar")}</button><button class="icon-btn" data-web="extensions" title="Extensions">${ti("tPuzzle")}</button><button class="icon-btn" data-web="keys" title="Passwords for this site">${ti("tKey")}</button><button class="icon-btn" data-web="menu" title="More">${ti("tDots")}</button><button class="icon-btn" data-web="close" title="Close">${ti("tX")}</button></div><div class="web-suggest" id="webSuggest" hidden></div><div class="web-find" id="webFind" hidden><input id="webFindText" placeholder="Find in page" spellcheck="false"><button class="icon-btn" data-web="find-prev" title="Previous">${ti("tArrowUp")}</button><button class="icon-btn" data-web="find-next" title="Next">${ti("tArrowDown")}</button><span class="hint" id="webFindNote"></span><button class="icon-btn" data-web="find-close" title="Close">${ti("tX")}</button></div><div class="web-host" id="webHost"><div>Type an address or a search to browse here.<br><span class="hint">Pages open through Cascade's network rules, firewall and blocker. When Cascade browses for you, its browser shows up here too.</span></div></div><div class="web-sheet" id="webSheet" hidden></div></aside>
<aside class="file-panel" id="hubPanel" hidden><div class="panel-head"><strong>Files</strong><span class="grow"></span><button class="icon-btn" id="hubClose" title="Close">${ti("tX")}</button></div><div class="files" id="hubBody"></div></aside>`);
document.head.insertAdjacentHTML("beforeend", `<style>
.web-strip{display:flex;gap:4px;padding:6px 8px 0;overflow-x:auto;scrollbar-width:none}
.web-strip button{display:flex;align-items:center;gap:6px;max-width:170px;height:28px;padding:0 6px 0 10px;border-radius:9px 9px 0 0;font-size:12px;color:var(--text-2);background:transparent;white-space:nowrap}
.web-strip button.active{background:var(--hover);color:var(--text)}
.web-strip button span.t{overflow:hidden;text-overflow:ellipsis}
.web-strip button i{font-style:normal;opacity:.6;padding:0 4px;border-radius:6px}
.web-strip button i:hover{opacity:1;background:var(--glass-2)}
.web-strip .pv{color:#b38cff}
.web-addr{flex:1;display:flex;align-items:center;gap:6px;height:32px;border-radius:10px;border:1px solid var(--line-2);background:var(--hover);padding:0 10px;min-width:0}
.web-addr input{flex:1;border:0;background:transparent;height:100%;padding:0;color:var(--text);font:inherit;font-size:13px;min-width:0;outline:none}
.web-lock{font-size:11px;color:var(--text-3);white-space:nowrap}
.web-lock.ok{color:#46a758}
.web-suggest{border-bottom:1px solid var(--line-2);padding:4px}
.web-suggest button{display:flex;gap:8px;width:100%;text-align:left;padding:6px 10px;border-radius:8px;font-size:12.5px;color:var(--text)}
.web-suggest button:hover,.web-suggest button.sel{background:var(--hover)}
.web-suggest small{color:var(--text-3);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.web-find{display:flex;align-items:center;gap:6px;padding:6px 10px;border-bottom:1px solid var(--line-2)}
.web-find input{flex:0 1 240px;height:28px;border-radius:8px;border:1px solid var(--line-2);background:var(--hover);color:var(--text);padding:0 10px;font:inherit;font-size:12.5px}
.web-sheet{flex:1;min-height:0;overflow:auto;padding:14px 16px}
.web-sheet h3{margin:4px 0 10px;font-size:15px;font-weight:500;color:var(--heading,var(--text))}
.web-sheet .row{display:flex;align-items:center;gap:10px;padding:8px 10px;border-radius:10px}
.web-sheet .row:hover{background:var(--hover)}
.web-sheet .grow{flex:1;min-width:0}
.web-sheet .sub{display:block;color:var(--text-3);font-size:12px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.web-sheet textarea,.web-sheet input.p-input{width:100%}
.web-sheet .stat{display:grid;grid-template-columns:repeat(auto-fill,minmax(120px,1fr));gap:8px;margin:8px 0 14px}
.web-sheet .stat div{background:var(--hover);border-radius:10px;padding:8px 10px}
.web-sheet .stat b{display:block;font-size:16px;font-weight:500}
.web-sheet .stat span{font-size:11.5px;color:var(--text-3)}
.web-sheet .note{font-size:12.5px;color:var(--text-2);margin:4px 0 10px;line-height:1.5}
.web-sheet .bar{height:6px;border-radius:4px;background:var(--line-2);overflow:hidden}
.web-sheet .bar i{display:block;height:100%;background:var(--accent)}
.web-reader{max-width:680px;margin:0 auto;font-family:var(--serif,Georgia,serif);font-size:17px;line-height:1.7;color:var(--text)}
.web-reader h1{font-size:26px;line-height:1.25}
.web-reader img{max-width:100%;border-radius:8px}
</style>`);
if (!TI.tStar) TI.tStar = "<path d=\"M12 17.75l-6.172 3.245l1.179 -6.873l-5 -4.867l6.9 -1l3.086 -6.253l3.086 6.253l6.9 1l-5 4.867l1.179 6.873z\"/>";
if (!TI.tKey) TI.tKey = "<path d=\"M16.555 3.843l3.602 3.602a2.877 2.877 0 0 1 0 4.069l-2.643 2.643a2.877 2.877 0 0 1 -4.069 0l-.301 -.301l-6.558 6.558a2 2 0 0 1 -1.239 .578l-.175 .008h-1.172a1 1 0 0 1 -.993 -.883l-.007 -.117v-1.172a2 2 0 0 1 .467 -1.284l.119 -.13l.414 -.414h2v-2h2v-2l2.144 -2.144l-.301 -.301a2.877 2.877 0 0 1 0 -4.069l2.643 -2.643a2.877 2.877 0 0 1 4.069 0z M15 9h.01\"/>";
if (!TI.tArrowDown) TI.tArrowDown = "<path d=\"M12 5l0 14 M18 13l-6 6 M6 13l6 6\"/>";

const OTHER_BTNS = ["#filesBtn", "#studyBtn", "#meshBtn", "#artBtn", "#mediaBtn"];
function showOnly(panel, btn) {
  sidePanels().forEach(p => { if (p !== panel) p.hidden = true; });
  $$(".top-actions .icon-btn").forEach(b => b.classList.toggle("active", b === btn));
  panel.hidden = false;
}

const ENGINES = { duckduckgo: ["DuckDuckGo", "https://duckduckgo.com/?q="], brave: ["Brave Search", "https://search.brave.com/search?q="], startpage: ["Startpage", "https://www.startpage.com/do/search?q="], mojeek: ["Mojeek", "https://www.mojeek.com/search?q="], ecosia: ["Ecosia", "https://www.ecosia.org/search?q="], qwant: ["Qwant", "https://www.qwant.com/?q="], google: ["Google", "https://www.google.com/search?q="], bing: ["Bing", "https://www.bing.com/search?q="] };
const web = (() => {
  const panel = $("#webPanel"), host = $("#webHost"), urlBox = $("#webUrl"), sheet = $("#webSheet"), strip = $("#webStrip"), suggest = $("#webSuggest"), finder = $("#webFind");
  const W = { tab: "dock", tabs: [], has: { pilot: false }, url: { pilot: "" }, frame: 0, next: 2, sheet: null, zoom: {}, suggestions: [], pick: 0, marks: [] };
  const tabOf = label => W.tabs.find(t => t.label === label);
  const blocked = () => !!($("#overlay") || $(".fmenu") || $(".onb") || $(".apps-pop") || $(".sp-veil"));
  const current = () => W.tab === "pilot" ? { label: "pilot", url: W.url.pilot, title: "Cascade's browser" } : tabOf(W.tab);
  function placeNow() {
    W.frame = 0;
    const r = host.getBoundingClientRect();
    const shown = !panel.hidden && !V.page && !blocked() && !W.sheet && r.width > 8;
    const labels = W.tabs.map(t => t.label).concat(W.has.pilot ? ["pilot"] : []);
    labels.forEach(label => {
      const visible = shown && W.tab === label;
      call("dock_place", { place: { label, x: r.left, y: r.top, width: r.width, height: r.height, visible } }).catch(() => {});
    });
  }
  function place() { if (!W.frame) W.frame = requestAnimationFrame(placeNow); }
  const hostName = u => { try { return new URL(u).hostname.replace(/^www\./, ""); } catch { return u || ""; } };
  function paintStrip() {
    const tabs = W.tabs.map(t => `<button data-web-tab="${t.label}" class="${W.tab === t.label ? "active" : ""}" title="${esc(t.url || "")}">${t.private ? `<b class="pv" title="Private tab">●</b>` : ""}<span class="t">${esc(t.title || hostName(t.url) || "New tab")}</span><i data-web-shut="${t.label}" title="Close tab">×</i></button>`).join("");
    const pilot = W.has.pilot ? `<button data-web-tab="pilot" class="${W.tab === "pilot" ? "active" : ""}">${ti("tSparkles", 13)}<span class="t">Cascade</span></button>` : "";
    strip.innerHTML = tabs + pilot + `<button data-web="new" title="New tab">+</button>`;
  }
  function paint() {
    const c = current();
    if (document.activeElement !== urlBox) urlBox.value = c ? c.url || "" : "";
    const secure = c && /^https:/.test(c.url || "");
    $("#webLock").textContent = c && c.url ? (secure ? "Secure" : "Not secure") : "";
    $("#webLock").className = "web-lock" + (secure ? " ok" : "");
    $("#webStar").classList.toggle("active", !!(c && W.marks.includes(c.url)));
    paintStrip();
    host.firstElementChild && (host.firstElementChild.style.visibility = c ? "hidden" : "visible");
    sheet.hidden = !W.sheet; host.hidden = !!W.sheet;
    place();
  }
  function show(open) {
    if (open) { closePage(); showOnly(panel, webBtn); } else { panel.hidden = true; webBtn.classList.remove("active"); }
    paint();
  }
  function engineUrl(text) {
    const id = mem.get("engine", "duckduckgo");
    const custom = mem.get("engine_custom", "");
    const base = id === "custom" && /^https:\/\//.test(custom) ? custom : (ENGINES[id] || ENGINES.duckduckgo)[1];
    return base.includes("%s") ? base.replace("%s", encodeURIComponent(text)) : base + encodeURIComponent(text);
  }
  function address(raw) {
    const text = String(raw || "").trim();
    if (!text) return "";
    if (/^https?:\/\//i.test(text)) return text;
    if (/^[\w-]+(\.[\w-]+)+(:\d+)?(\/.*)?$/.test(text) && !/\s/.test(text)) return "https://" + text;
    return engineUrl(text);
  }
  async function open(raw, opts = {}) {
    const said = String(raw || "").trim();
    // A !bang anywhere in the text goes straight to that site's search, as in Cascade Search.
    let bang = null;
    if (/(^|\s)![a-z0-9]/i.test(said)) { try { bang = await call("web_bang", { text: said }); } catch {} }
    const url = bang || address(raw);
    if (!url) return;
    let label = opts.newTab || !W.tabs.length || W.tab === "pilot" ? null : W.tab;
    if (!label) { label = W.tabs.length ? "dock-" + W.next++ : "dock"; W.tabs.push({ label, url, title: "", private: !!opts.private }); }
    W.tab = label; W.sheet = null;
    const t = tabOf(label);
    try { const at = await call("dock_open", { url, label, private: t.private }); t.url = at; show(true); }
    catch (e) { fail(e); if (!t.title && !t.opened) { W.tabs = W.tabs.filter(x => x !== t); W.tab = W.tabs.length ? W.tabs[W.tabs.length - 1].label : "dock"; } paint(); return; }
    t.opened = true;
  }
  async function closeTab(label) {
    await call("dock_close", { label }).catch(() => {});
    const at = W.tabs.findIndex(t => t.label === label);
    W.tabs = W.tabs.filter(t => t.label !== label);
    if (W.tab === label) W.tab = W.tabs.length ? W.tabs[Math.max(0, at - 1)].label : (W.has.pilot ? "pilot" : "dock");
    paint();
  }
  function blankTab(priv) {
    W.sheet = null; urlBox.value = "";
    const label = W.tabs.length ? "dock-" + W.next++ : "dock";
    W.tabs.push({ label, url: "", title: priv ? "Private tab" : "New tab", private: priv });
    W.tab = label; paint(); urlBox.focus();
    if (priv) toast("Private tab: nothing is kept after you close it");
  }
  async function refreshMarks() { try { W.marks = (await call("web_bookmarks")).map(b => b.url); } catch { W.marks = []; } paint(); }
  function sheetShow(name, html) { W.sheet = name; sheet.innerHTML = html; paint(); }
  function sheetClose() { W.sheet = null; sheet.innerHTML = ""; paint(); }
  const back = title => `<div class="p-row" style="justify-content:space-between;margin-bottom:6px"><h3>${title}</h3><button class="btn sm" data-web="sheet-close">Back to page</button></div>`;
  const kb = n => n >= 1048576 ? (n / 1048576).toFixed(1) + " MB" : n >= 1024 ? Math.round(n / 1024) + " KB" : n + " B";

  function menuSheet() {
    const c = current();
    const zoom = Math.round((W.zoom[W.tab] || 1) * 100);
    const eng = mem.get("engine", "duckduckgo");
    sheetShow("menu", `${back("Browser")}
<div class="p-row" style="flex-wrap:wrap;margin-bottom:12px"><button class="btn" data-web="new">${ti("tPlus", 14)}New tab</button><button class="btn" data-web="private">New private tab</button><button class="btn" data-web="window">Open in its own window</button></div>
${c && c.label !== "pilot" ? `<div class="p-row" style="margin-bottom:12px"><span class="hint">Zoom</span><button class="btn sm" data-web="zoom-out">−</button><b style="min-width:48px;text-align:center">${zoom}%</b><button class="btn sm" data-web="zoom-in">+</button><button class="btn sm" data-web="zoom-reset">Reset</button></div>
<div class="p-row" style="flex-wrap:wrap;margin-bottom:12px"><button class="btn" data-web="find">Find in page</button><button class="btn" data-web="reader">Reader view</button><button class="btn" data-web="inspect">Page inspector</button><button class="btn" data-web="style">Customize this site</button><button class="btn" data-web="hide">Hide an element</button></div>` : ""}
<div class="p-row" style="flex-wrap:wrap;margin-bottom:12px"><button class="btn" data-web="bookmarks">${ti("tStar", 14)}Bookmarks</button><button class="btn" data-web="history">${ti("tClock", 14)}History</button><button class="btn" data-web="passwords">${ti("tKey", 14)}Passwords</button><button class="btn" data-web="import">Import from another browser</button><button class="btn" data-web="firewall">${ti("tShield", 14)}Firewall</button></div>
<h3>Search engine for the address bar</h3><div class="p-row" style="flex-wrap:wrap">${Object.entries(ENGINES).map(([id, [name]]) => `<button class="btn sm${eng === id ? " primary" : ""}" data-web-engine="${id}">${name}</button>`).join("")}<button class="btn sm${eng === "custom" ? " primary" : ""}" data-web-engine="custom">Custom</button></div>${eng === "custom" ? `<input class="p-input" id="webEngineUrl" style="margin-top:8px" placeholder="https://searx.example/search?q=%s" value="${esc(mem.get("engine_custom", ""))}">` : ""}
<p class="note" style="margin-top:12px">Normal tabs keep cookies and history on this computer. Private tabs keep nothing after they close. Every tab goes through Cascade's network rules, HTTPS-only access, the firewall and the blocker.</p>`);
  }

  async function bookmarksSheet() {
    let list = [];
    try { list = await call("web_bookmarks"); } catch (e) { fail(e); }
    const folders = {};
    list.forEach(b => (folders[b.folder || "Bookmarks"] = folders[b.folder || "Bookmarks"] || []).push(b));
    sheetShow("bookmarks", back("Bookmarks") + (list.length ? Object.entries(folders).sort().map(([f, items]) => `<div class="hint" style="margin:10px 0 4px">${esc(f)}</div>` + items.map(b => `<div class="row"><span class="grow" data-web-go="${esc(b.url)}" style="cursor:pointer">${esc(b.title)}<span class="sub">${esc(b.url)}</span></span><button class="icon-btn" data-web-unmark="${esc(b.id)}" title="Remove">${ti("tTrash", 15)}</button></div>`).join("")).join("") : `<p class="note">No bookmarks yet. Use the star in the address bar, or import them from another browser.</p><button class="btn" data-web="import">Import bookmarks</button>`));
  }

  async function historySheet(query = "") {
    let list = [];
    try { list = await call("web_history", { query, limit: 300 }); } catch (e) { fail(e); }
    sheetShow("history", back("History") + `<div class="p-row" style="margin-bottom:8px"><input class="p-input" id="webHistQ" style="flex:1" placeholder="Search history" value="${esc(query)}"><button class="btn sm" data-web-forget="1">Clear last hour</button><button class="btn sm" data-web-forget="24">Last day</button><button class="btn sm" data-web-forget="all">Everything</button></div>` + (list.length ? list.map(v => `<div class="row"><span class="grow" data-web-go="${esc(v.url)}" style="cursor:pointer">${esc(v.title || v.url)}<span class="sub">${esc(v.url)} · ${new Date(v.last).toLocaleString()}${v.visits > 1 ? ` · ${v.visits} visits` : ""}</span></span><button class="icon-btn" data-web-forget-url="${esc(v.url)}" title="Remove">${ti("tX", 15)}</button></div>`).join("") : `<p class="note">Nothing here. Private tabs are never recorded.</p>`));
  }

  async function passwordsSheet(here) {
    let list = [];
    const c = current();
    try { list = here && c ? await call("web_logins_here", { label: c.label }) : await call("web_logins"); } catch (e) { if (here) toast(String(e)); else fail(e); }
    const site = c && c.url ? (() => { try { return new URL(c.url).origin; } catch { return ""; } })() : "";
    sheetShow("passwords", back(here ? `Passwords for ${esc(hostName(c && c.url))}` : "Passwords") + `<p class="note">Passwords are sealed with Cascade's vault key on this computer. Cascade fills them only when you press Fill, only on the HTTPS site they belong to, and the assistant never sees them.</p>
<div class="p-row" style="flex-wrap:wrap;margin-bottom:10px">${here ? `<button class="btn" data-web="capture">Save the login typed on this page</button>` : ""}<button class="btn" data-web="login-new">${ti("tPlus", 14)}Add a login</button><button class="btn" data-web="import-passwords">Import a CSV from another browser</button>${here ? `<button class="btn" data-web="passwords-all">All passwords</button>` : ""}</div>
<div id="webLoginForm"></div>` + (list.length ? list.map(l => `<div class="row"><span class="grow">${esc(l.username || "(no username)")}<span class="sub">${esc(l.origin)} · ${l.strength} password · changed ${new Date(l.updated).toLocaleDateString()}</span></span>${here ? `<button class="btn sm primary" data-web-fill="${esc(l.id)}">Fill</button>` : ""}<button class="btn sm" data-web-copy="${esc(l.id)}">Copy</button><button class="btn sm" data-web-edit="${esc(l.id)}" data-origin="${esc(l.origin)}" data-user="${esc(l.username)}">Edit</button><button class="icon-btn" data-web-forgetlogin="${esc(l.id)}" title="Delete">${ti("tTrash", 15)}</button></div>`).join("") : `<p class="note">${here ? "No saved login for this site." : "No saved logins yet."}</p>`));
    W.loginSite = site;
  }
  async function extensionsSheet() {
    let list = [];
    try { list = await call("webext_list"); } catch (e) { fail(e); }
    const row = x => {
      if (x.error) return `<div class="row"><span class="grow">${esc(x.name)}<span class="sub">Does not load: ${esc(x.error)}</span></span><button class="icon-btn" data-web-ext-rm="${esc(x.id)}" title="Remove">${ti("tTrash", 15)}</button></div>`;
      const parts = [`v${esc(x.version)}`, `Manifest V${x.manifest}`, x.scripts ? `${x.scripts} content script${x.scripts > 1 ? "s" : ""}` : "", x.rules ? `${x.rules} blocking rules` : "", x.hosts.length ? `${x.hosts.length} site permission${x.hosts.length > 1 ? "s" : ""}` : ""].filter(Boolean).join(" · ");
      const missing = x.unsupported.length ? `<span class="sub">Not available here: ${esc(x.unsupported.join(", "))}</span>` : "";
      return `<div class="row"><span class="grow">${esc(x.name)}<span class="sub">${parts}</span>${missing}</span><button class="btn sm${x.enabled ? "" : " primary"}" data-web-ext-toggle="${esc(x.id)}" data-on="${x.enabled ? "" : "1"}">${x.enabled ? "Turn off" : "Turn on"}</button><button class="icon-btn" data-web-ext-rm="${esc(x.id)}" title="Remove">${ti("tTrash", 15)}</button></div>`;
    };
    sheetShow("extensions", back("Extensions") + `<p class="note">Unpacked Chrome extensions (Manifest V2 and V3) for Cascade's browsers. Requests they make go through Cascade's network rules like any page. Private tabs run without them. Changes apply to tabs opened after Cascade restarts the browser.</p>
<div class="p-row" style="margin-bottom:10px"><button class="btn primary" data-web="ext-add">${ti("tPlus", 14)}Add an unpacked extension</button></div>` + (list.length ? list.map(row).join("") : `<p class="note">No extensions yet. Pick the folder that holds an extension's manifest.json.</p>`));
  }
  function loginForm(values = {}) {
    const box = $("#webLoginForm");
    if (!box) return;
    box.innerHTML = `<div class="p-card" style="gap:8px;margin-bottom:12px"><input class="p-input" id="lgSite" placeholder="https://example.com" value="${esc(values.site || W.loginSite || "")}"><input class="p-input" id="lgUser" placeholder="Username or email" value="${esc(values.username || "")}" autocomplete="off"><div class="p-row"><input class="p-input" id="lgPass" type="password" style="flex:1" placeholder="Password" value="${esc(values.password || "")}" autocomplete="new-password"><button class="btn sm" data-web="gen">Generate</button><button class="btn sm" data-web="peek">Show</button></div><input class="p-input" id="lgNote" placeholder="Note (optional)" value="${esc(values.note || "")}"><div class="p-row" style="justify-content:flex-end"><button class="btn" data-web="login-cancel">Cancel</button><button class="btn primary" data-web="login-save" data-id="${esc(values.id || "")}">Save</button></div></div>`;
  }

  async function importSheet() {
    let found = [];
    try { found = await call("web_import_sources"); } catch (e) { fail(e); }
    sheetShow("import", back("Import from another browser") + `<p class="note">Cascade reads bookmarks straight from Chrome, Edge, Brave, Vivaldi, Opera and Firefox on this computer. For passwords, export them as a CSV file from the other browser's password settings and import that file here; delete the CSV afterwards.</p>` + (found.length ? found.map(s => `<div class="row"><span class="grow">${esc(s.browser)}<span class="sub">${esc(s.path)}</span></span><button class="btn sm" data-web-import="${esc(s.path)}" data-browser="${esc(s.browser)}">Import bookmarks</button></div>`).join("") : `<p class="note">No other browser's bookmarks were found on this computer.</p>`) + `<div class="p-row" style="margin-top:12px;flex-wrap:wrap"><button class="btn" data-web="import-file">Import a bookmarks file (HTML or JSON)</button><button class="btn" data-web="import-passwords">Import passwords (CSV)</button></div>`);
  }

  async function readerSheet() {
    const c = current();
    if (!c) return;
    sheetShow("reader", back("Reader view") + `<p class="note">Reading the page…</p>`);
    try {
      const r = await call("web_reader", { label: c.label });
      if (!r || !r.blocks || !r.blocks.length) { sheetShow("reader", back("Reader view") + `<p class="note">This page has no article text to show.</p>`); return; }
      const body = r.blocks.map(b => b.t === "img" ? `<p><img src="${esc(b.src)}" alt="${esc(b.alt)}" referrerpolicy="no-referrer" loading="lazy"></p>` : b.t === "li" ? `<p>• ${esc(b.x)}</p>` : b.t === "pre" ? `<pre>${esc(b.x)}</pre>` : b.t === "blockquote" ? `<blockquote>${esc(b.x)}</blockquote>` : /^h[123]$/.test(b.t) ? `<${b.t === "h1" ? "h2" : "h3"}>${esc(b.x)}</${b.t === "h1" ? "h2" : "h3"}>` : `<p>${esc(b.x)}</p>`).join("");
      sheetShow("reader", back("Reader view") + `<article class="web-reader"><h1>${esc(r.title)}</h1><p class="hint">${esc(r.site)}${r.author ? " · " + esc(r.author) : ""}</p>${body}<p class="hint"><button class="btn sm" data-web="ask-page">Ask Cascade about this article</button></p></article>`);
      W.lastArticle = r;
    } catch (e) { sheetShow("reader", back("Reader view") + `<p class="note">${esc(String(e))}</p>`); }
  }

  async function inspectSheet() {
    const c = current();
    if (!c) return;
    sheetShow("inspect", back("Page inspector") + `<p class="note">Looking at the page…</p>`);
    let d;
    try { d = await call("web_inspect", { label: c.label }); } catch (e) { sheetShow("inspect", back("Page inspector") + `<p class="note">${esc(String(e))}</p>`); return; }
    const t = d.timing || {}, dom = d.dom || {};
    const third = (d.hosts || []).filter(h => h.third);
    const maxBytes = Math.max(1, ...(d.hosts || []).map(h => h.bytes));
    const verdicts = [];
    verdicts.push(d.secure ? "The connection is encrypted (HTTPS)." : "This page is not encrypted; anything you type here can be read on the way.");
    if (d.insecure.length) verdicts.push(`${d.insecure.length} files load without encryption (mixed content).`);
    if (third.length) verdicts.push(`It pulls files from ${third.length} other site${third.length > 1 ? "s" : ""}; the biggest is ${esc(third[0].host)}.`);
    if (d.scriptHosts.length) verdicts.push(`Code from ${d.scriptHosts.length} other site${d.scriptHosts.length > 1 ? "s" : ""} runs on this page.`);
    if (dom.passwords && !d.secure) verdicts.push("It asks for a password over an unencrypted connection. Do not sign in here.");
    if (dom.missingAlt) verdicts.push(`${dom.missingAlt} picture${dom.missingAlt > 1 ? "s have" : " has"} no text description, which screen readers need.`);
    if (dom.unlabeledButtons) verdicts.push(`${dom.unlabeledButtons} button${dom.unlabeledButtons > 1 ? "s have" : " has"} no label.`);
    if (!d.lang) verdicts.push("The page does not declare its language.");
    if ((d.errors || []).length) verdicts.push(`${d.errors.length} error${d.errors.length > 1 ? "s" : ""} happened in the page's code since it loaded.`);
    const speed = t.loaded ? (t.loaded < 1500 ? "fast" : t.loaded < 4000 ? "average" : "slow") : "unknown";
    sheetShow("inspect", back("Page inspector") + `<p class="note">${esc(d.title || d.url)}<br><span class="hint">${esc(d.url)}</span></p>
<div class="stat"><div><b>${t.loaded ? (t.loaded / 1000).toFixed(1) + " s" : "–"}</b><span>to load (${speed})</span></div><div><b>${d.files}</b><span>files</span></div><div><b>${kb(d.bytes)}</b><span>downloaded</span></div><div><b>${(d.hosts || []).length}</b><span>sites contacted</span></div><div><b>${dom.elements || 0}</b><span>page elements</span></div><div><b>${d.cookies}</b><span>cookies visible to scripts</span></div><div><b>${d.storage.keys}</b><span>saved items (${kb(d.storage.bytes)})</span></div><div><b>${dom.scripts || 0}</b><span>scripts (${dom.inlineScripts || 0} inline)</span></div></div>
<h3>In short</h3>${verdicts.map(v => `<p class="note">• ${v}</p>`).join("")}
<h3>Where the time went</h3><p class="note">Finding the server ${t.dns} ms · connecting ${t.connect} ms · waiting for the first byte ${t.wait} ms · downloading the page ${t.download} ms · ready to use at ${t.interactive} ms · fully loaded at ${t.loaded} ms.</p>
<h3>Sites this page talks to</h3>${(d.hosts || []).map(h => `<div class="row"><span class="grow">${esc(h.host)}${h.third ? ` <span class="hint">other site</span>` : ""}<span class="sub">${h.count} files · ${kb(h.bytes)}</span><span class="bar"><i style="width:${Math.max(2, h.bytes * 100 / maxBytes)}%"></i></span></span>${h.third ? `<button class="btn sm" data-web-fw="${esc(h.host)}">Block in firewall</button>` : ""}</div>`).join("")}
<h3>Heaviest files</h3>${(d.largest || []).map(f => `<div class="row"><span class="grow">${esc(f.url.split("/").pop().split("?")[0] || f.url)}<span class="sub">${esc(f.kind)} · ${kb(f.bytes)} · ${f.ms} ms · ${esc(hostName(f.url))}</span></span></div>`).join("")}
${(d.errors || []).length ? `<h3>Errors in the page's code</h3>${d.errors.map(e => `<div class="row"><span class="grow">${esc(e.message)}<span class="sub">${esc(e.source)}${e.line ? ":" + e.line : ""}</span></span></div>`).join("")}` : ""}
<h3>Page outline</h3>${(d.headings || []).length ? d.headings.map(h => `<div style="padding:2px 0 2px ${(h.level - 1) * 16}px;font-size:13px">${esc(h.text)}</div>`).join("") : `<p class="note">The page has no headings.</p>`}
<h3>Details for search engines and sharing</h3><p class="note">Description: ${esc(d.meta.description || "none")}<br>Shared title: ${esc(d.meta.ogTitle || "none")}<br>Canonical address: ${esc(d.meta.canonical || "none")}<br>Mobile layout: ${d.meta.viewport ? "yes" : "no"}${d.meta.robots ? `<br>Robots: ${esc(d.meta.robots)}` : ""}</p>
<div class="p-row"><button class="btn" data-web="ask-inspect">Ask Cascade to explain this page</button><button class="btn" data-web="inspect">Look again</button></div>`);
    W.lastInspect = d;
  }

  async function styleSheet() {
    const c = current();
    if (!c || !c.url) return;
    let all = {};
    try { all = await call("web_styles"); } catch (e) { fail(e); }
    const key = hostName(c.url);
    const s = all[key] || { css: "", html: "", script: "", enabled: true };
    sheetShow("style", back(`Customize ${esc(key)}`) + `<p class="note">Your changes are saved for ${esc(key)} and applied every time you open it. CSS changes the look; HTML is added at the end of the page; a page script runs inside the page like a userscript, so only use code you understand.</p>
<label class="p-row" style="gap:8px;margin-bottom:8px"><input type="checkbox" id="stOn" ${s.enabled !== false ? "checked" : ""}><span>Apply on this site</span></label>
<div class="hint">CSS</div><textarea class="p-input" id="stCss" rows="8" style="height:auto;padding:8px;font-family:var(--mono,monospace);font-size:12.5px" placeholder="body { font-size: 18px }">${esc(s.css)}</textarea>
<div class="p-row" style="flex-wrap:wrap;margin:6px 0 12px">${[["Dark", "html{filter:invert(.92) hue-rotate(180deg)}img,video,picture,svg{filter:invert(1) hue-rotate(180deg)}"], ["Larger text", "body{font-size:118%!important;line-height:1.6!important}"], ["Readable width", "body>*{max-width:900px;margin-left:auto!important;margin-right:auto!important}"], ["No animations", "*,*::before,*::after{animation:none!important;transition:none!important}"], ["Hide sticky bars", "[style*='position: fixed'],[style*='position:sticky']{position:static!important}"]].map(([n, css]) => `<button class="btn sm" data-web-snip="${esc(css)}">${n}</button>`).join("")}</div>
<div class="hint">HTML</div><textarea class="p-input" id="stHtml" rows="3" style="height:auto;padding:8px;font-family:var(--mono,monospace);font-size:12.5px" placeholder="<div>…</div>">${esc(s.html)}</textarea>
<div class="hint" style="margin-top:10px">Page script</div><textarea class="p-input" id="stJs" rows="4" style="height:auto;padding:8px;font-family:var(--mono,monospace);font-size:12.5px" placeholder="document.title = 'Mine'">${esc(s.script)}</textarea>
<div class="p-row" style="justify-content:flex-end;margin-top:10px"><button class="btn" data-web="style-clear">Remove all</button><button class="btn" data-web="hide">Hide an element</button><button class="btn primary" data-web="style-save">Save and apply</button></div>`);
  }

  async function pickElement() {
    const c = current();
    if (!c) return;
    sheetClose();
    try { await call("web_pick", { label: c.label, start: true }); } catch (e) { fail(e); return; }
    toast("Click the part of the page to hide. Press Esc to stop.");
    clearInterval(W.pick);
    let tries = 0;
    W.pick = setInterval(async () => {
      if (++tries > 120) { clearInterval(W.pick); return; }
      let picked;
      try { picked = await call("web_pick", { label: c.label, start: false }); } catch { clearInterval(W.pick); return; }
      if (picked === null || picked === undefined) return;
      clearInterval(W.pick);
      if (!picked) return;
      let all = {};
      try { all = await call("web_styles"); } catch {}
      const s = all[hostName(c.url)] || { css: "", html: "", script: "", enabled: true };
      s.css = (s.css ? s.css.trim() + "\n" : "") + `${picked} { display: none !important }`;
      s.enabled = true;
      try { await call("web_style_save", { label: c.label, site: c.url, style: s }); toast("Hidden. Undo it under Customize this site."); } catch (e) { fail(e); }
    }, 500);
  }

  let suggestTimer = 0;
  urlBox.addEventListener("input", () => {
    clearTimeout(suggestTimer);
    const text = urlBox.value;
    suggestTimer = setTimeout(async () => {
      // A word starting with "!" lists the bangs it could be; picking one completes it.
      const typing = text.match(/(?:^|\s)!([a-z0-9]*)$/i);
      if (typing) {
        let bangs = [];
        try { bangs = await call("web_bangs", { prefix: typing[1] }); } catch {}
        W.suggestions = null;
        suggest.hidden = !bangs.length || document.activeElement !== urlBox;
        suggest.innerHTML = bangs.map(([key, site]) => `<button data-web-bang="${esc(key)}">${ti("tSearch", 13)}<span>!${esc(key)}</span><small>Search ${esc(site)}</small></button>`).join("");
        place();
        return;
      }
      // Learned suggestions: pages on the topic (even without the typed words), and what Cascade remembers.
      let list = [];
      try { list = await call("web_suggest_learned", { text }); }
      catch { try { list = (await call("web_suggest", { text })).map(([title, url]) => ({ title, url, kind: "history", detail: "" })); } catch {} }
      W.suggestions = list;
      W.suggestedFor = text;
      suggest.hidden = !list.length || document.activeElement !== urlBox;
      suggest.innerHTML = list.map((it, i) => it.url
        ? `<button data-web-go="${esc(it.url)}" data-web-pick="${i}">${ti(it.kind === "bookmark" || W.marks.includes(it.url) ? "tStar" : it.kind === "indexed" ? "tSearch" : "tClock", 13)}<span>${esc(it.title || it.url)}</span><small>${esc(it.detail || it.url)}</small></button>`
        : `<button data-web-memory="${i}" title="${esc(it.detail)}">${ic("brain")}<span>${esc(it.title)}</span><small>From memory · ${esc(it.detail)}</small></button>`).join("");
      place();
    }, 120);
  });
  urlBox.addEventListener("blur", () => setTimeout(() => { suggest.hidden = true; place(); }, 150));
  urlBox.addEventListener("focus", () => urlBox.select());
  urlBox.addEventListener("keydown", e => {
    if (e.key === "Enter") { e.preventDefault(); suggest.hidden = true; open(urlBox.value); urlBox.blur(); }
    if (e.key === "Escape") { suggest.hidden = true; const c = current(); urlBox.value = c ? c.url || "" : ""; urlBox.blur(); place(); }
  });
  async function find(backwards) {
    const c = current();
    const text = $("#webFindText").value;
    if (!c) return;
    try { const r = await call("web_find", { label: c.label, text, backwards }); $("#webFindNote").textContent = text && r && !r.found ? "Not found" : ""; } catch (e) { fail(e); }
  }
  $("#webFindText").addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); find(e.shiftKey); } if (e.key === "Escape") { finder.hidden = true; place(); } });

  panel.addEventListener("input", e => {
    if (e.target.id === "webHistQ") { clearTimeout(W.hq); W.hq = setTimeout(() => historySheet(e.target.value).then(() => { const q = $("#webHistQ"); if (q) { q.focus(); q.setSelectionRange(q.value.length, q.value.length); } }), 250); }
    if (e.target.id === "webEngineUrl") mem.set("engine_custom", e.target.value.trim());
  });
  panel.addEventListener("click", async e => {
    const memo = e.target.closest("[data-web-memory]");
    if (memo && W.suggestions) { const it = W.suggestions[+memo.dataset.webMemory]; if (it) toast(it.title + ": " + it.detail); return; }
    const bangPick = e.target.closest("[data-web-bang]");
    if (bangPick) {
      urlBox.value = urlBox.value.replace(/!([a-z0-9]*)$/i, "!" + bangPick.dataset.webBang + " ");
      suggest.hidden = true; urlBox.focus(); place();
      return;
    }
    const t = e.target.closest("[data-web],[data-web-ext-toggle],[data-web-ext-rm],[data-web-tab],[data-web-shut],[data-web-go],[data-web-unmark],[data-web-forget],[data-web-forget-url],[data-web-fill],[data-web-copy],[data-web-edit],[data-web-forgetlogin],[data-web-import],[data-web-engine],[data-web-fw],[data-web-snip]");
    if (!t) return;
    const d = t.dataset, c = current();
    if (d.webShut) { e.stopPropagation(); closeTab(d.webShut); return; }
    if (d.webTab) { W.tab = d.webTab; W.sheet = null; paint(); return; }
    if (d.webGo) {
      suggest.hidden = true;
      if (d.webPick != null && W.suggestions) {
        const pick = W.suggestions[+d.webPick], shown = W.suggestions.slice(0, +d.webPick).filter(x => x.url);
        if (pick) call("web_learn", { text: W.suggestedFor || "", picked: [pick.title || "", pick.url], skipped: shown.map(x => [x.title || "", x.url]) }).catch(() => {});
      }
      open(d.webGo);
      return;
    }
    if (d.webEngine) { mem.set("engine", d.webEngine); menuSheet(); return; }
    if (d.webUnmark) { await call("web_unbookmark", { id: d.webUnmark }).catch(fail); await refreshMarks(); bookmarksSheet(); return; }
    if (d.webForget) { await call("web_forget", { hours: d.webForget === "all" ? null : +d.webForget, url: null }).catch(fail); historySheet(); return; }
    if (d.webForgetUrl) { await call("web_forget", { hours: null, url: d.webForgetUrl }).catch(fail); historySheet(($("#webHistQ") || {}).value || ""); return; }
    if (d.webFill && c) { try { const r = await call("web_login_fill", { label: c.label, id: d.webFill }); sheetClose(); toast(r && r.password ? "Filled" : "No password field was found on this page"); } catch (err) { fail(err); } return; }
    if (d.webCopy) { try { const p = await call("web_login_reveal", { id: d.webCopy }); await navigator.clipboard.writeText(p); toast("Password copied; the clipboard clears in 30 s"); setTimeout(() => navigator.clipboard.writeText("").catch(() => {}), 30000); } catch (err) { fail(err); } return; }
    if (d.webEdit) { try { const p = await call("web_login_reveal", { id: d.webEdit }); loginForm({ id: d.webEdit, site: d.origin, username: d.user, password: p }); } catch (err) { fail(err); } return; }
    if (d.webExtToggle) { await call("webext_toggle", { id: d.webExtToggle, on: !!d.on }).catch(fail); extensionsSheet(); return; }
    if (d.webExtRm) { if (!confirm("Remove this extension? Its copy in Cascade is deleted.")) return; await call("webext_remove", { id: d.webExtRm }).catch(fail); extensionsSheet(); return; }
    if (d.webForgetlogin) { if (!confirm("Delete this saved login?")) return; await call("web_login_remove", { id: d.webForgetlogin }).catch(fail); passwordsSheet(W.sheet === "passwords" && W.loginHere); return; }
    if (d.webImport) { try { const n = await call("web_import_bookmarks", { path: d.webImport, browser: d.browser }); toast(`${n} bookmarks imported`); refreshMarks(); } catch (err) { fail(err); } return; }
    if (d.webFw) { closePage(); openPage("firewall"); setTimeout(() => { FW.draft = { ...fwDraft(d.webFw), parts: ["browser"] }; repaintPage(); }, 300); return; }
    if (d.webSnip) { const box = $("#stCss"); if (box) box.value = (box.value ? box.value.trim() + "\n" : "") + d.webSnip; return; }
    const act = d.web;
    if (act === "close") { show(false); return; }
    if (act === "sheet-close") { sheetClose(); return; }
    if (act === "new" || act === "private") { blankTab(act === "private"); return; }
    if (act === "menu") { W.sheet === "menu" ? sheetClose() : menuSheet(); return; }
    if (act === "bookmarks") { bookmarksSheet(); return; }
    if (act === "history") { historySheet(); return; }
    if (act === "passwords" || act === "passwords-all") { W.loginHere = false; passwordsSheet(false); return; }
    if (act === "extensions") { W.sheet === "extensions" ? sheetClose() : extensionsSheet(); return; }
    if (act === "ext-add") { try { const [dir] = await call("pick_path", { kind: "folder", title: "Choose the extension's folder", filter_name: null, extensions: null }); if (!dir) return; await call("webext_add", { path: dir }); toast("Extension added"); extensionsSheet(); } catch (err) { fail(err); } return; }
    if (act === "keys") { W.loginHere = true; passwordsSheet(!!(c && c.url)); return; }
    if (act === "import") { importSheet(); return; }
    if (act === "firewall") { closePage(); openPage("firewall"); return; }
    if (act === "import-file") { try { const n = await call("web_import_file"); if (n != null) { toast(`${n} bookmarks imported`); refreshMarks(); } } catch (err) { fail(err); } return; }
    if (act === "import-passwords") { try { const n = await call("web_import_passwords"); if (n != null) toast(`${n} logins imported. Delete the CSV file now; it holds your passwords in plain text.`); if (W.sheet === "passwords") passwordsSheet(W.loginHere); } catch (err) { fail(err); } return; }
    if (act === "login-new") { loginForm({}); return; }
    if (act === "login-cancel") { const box = $("#webLoginForm"); if (box) box.innerHTML = ""; return; }
    if (act === "gen") { try { const p = await call("web_password_generate", { length: 20, symbols: true }); $("#lgPass").value = p; $("#lgPass").type = "text"; } catch (err) { fail(err); } return; }
    if (act === "peek") { const f = $("#lgPass"); f.type = f.type === "password" ? "text" : "password"; return; }
    if (act === "login-save") { try { await call("web_login_save", { id: d.id || null, site: $("#lgSite").value, username: $("#lgUser").value, password: $("#lgPass").value, note: $("#lgNote").value }); toast("Login saved"); passwordsSheet(W.loginHere); } catch (err) { fail(err); } return; }
    if (act === "capture" && c) { try { const got = await call("web_login_capture", { label: c.label }); if (!got) { toast("Type your username and password on the page first"); return; } loginForm(got); } catch (err) { fail(err); } return; }
    if (act === "star" && c && c.url) {
      if (W.marks.includes(c.url)) { const list = await call("web_bookmarks").catch(() => []); const b = list.find(x => x.url === c.url); if (b) await call("web_unbookmark", { id: b.id }).catch(fail); toast("Bookmark removed"); }
      else { await call("web_bookmark", { title: c.title || hostName(c.url), url: c.url, folder: "" }).catch(fail); toast("Bookmarked"); }
      refreshMarks(); return;
    }
    if (act === "window" && c && c.url) { call("browser_open", { request: { url: c.url, private: !!c.private } }).catch(fail); return; }
    if (act === "find") { sheetClose(); finder.hidden = false; place(); $("#webFindText").focus(); return; }
    if (act === "find-next" || act === "find-prev") { find(act === "find-prev"); return; }
    if (act === "find-close") { finder.hidden = true; call("web_find", { label: c.label, text: "", backwards: false }).catch(() => {}); place(); return; }
    if (act === "zoom-in" || act === "zoom-out" || act === "zoom-reset") { const z = act === "zoom-reset" ? 1 : Math.max(0.3, Math.min(3, (W.zoom[W.tab] || 1) + (act === "zoom-in" ? 0.1 : -0.1))); W.zoom[W.tab] = Math.round(z * 10) / 10; call("web_zoom", { label: c.label, factor: W.zoom[W.tab] }).catch(fail); menuSheet(); return; }
    if (act === "reader") { readerSheet(); return; }
    if (act === "inspect") { inspectSheet(); return; }
    if (act === "style") { styleSheet(); return; }
    if (act === "hide") { pickElement(); return; }
    if (act === "style-save" || act === "style-clear") {
      const style = act === "style-clear" ? { css: "", html: "", script: "", enabled: false } : { css: $("#stCss").value, html: $("#stHtml").value, script: $("#stJs").value, enabled: $("#stOn").checked };
      try { await call("web_style_save", { label: c.label, site: c.url, style }); toast(act === "style-clear" ? "Site changes removed; reload to see the original" : "Saved for this site"); if (act === "style-clear") sheetClose(); } catch (err) { fail(err); }
      return;
    }
    if (act === "ask-page" && W.lastArticle) { const a = W.lastArticle; askCascade(`Summarize this article and tell me what matters: "${a.title}" (${a.url})\n\n${a.blocks.filter(b => b.x).map(b => b.x).join("\n").slice(0, 12000)}`); return; }
    if (act === "ask-inspect" && W.lastInspect) { const x = W.lastInspect; askCascade(`Explain this web page's technical report in plain words and tell me if anything looks wrong (privacy, security, speed, accessibility):\n${JSON.stringify({ url: x.url, secure: x.secure, timing: x.timing, files: x.files, bytes: x.bytes, hosts: x.hosts, scriptHosts: x.scriptHosts, dom: x.dom, errors: x.errors, insecure: x.insecure }).slice(0, 10000)}`); return; }
    if (c && ["back", "forward", "reload"].includes(act)) call("dock_go", { label: c.label, action: act }).catch(fail);
  });
  webBtn.onclick = () => { show(panel.hidden); if (!panel.hidden && !W.marks.length) refreshMarks(); };
  OTHER_BTNS.forEach(s => { const b = $(s); if (b) b.addEventListener("click", () => { if (!panel.hidden) { panel.hidden = true; webBtn.classList.remove("active"); place(); } }); });
  if (typeof ResizeObserver === "function") new ResizeObserver(place).observe(host);
  addEventListener("resize", place);
  new MutationObserver(place).observe(document.body, { childList: true, subtree: false });
  new MutationObserver(place).observe($("#modalRoot"), { childList: true });
  new MutationObserver(place).observe(panel, { attributes: true, attributeFilter: ["hidden"] });
  addEventListener("keydown", e => {
    if (panel.hidden || V.page) return;
    const k = e.key.toLowerCase();
    if (e.ctrlKey && e.shiftKey && k === "n") { e.preventDefault(); blankTab(true); }
    else if (e.ctrlKey && k === "t") { e.preventDefault(); blankTab(false); }
    else if (e.ctrlKey && k === "w" && W.tab !== "pilot" && tabOf(W.tab)) { e.preventDefault(); closeTab(W.tab); }
    else if (e.ctrlKey && k === "l") { e.preventDefault(); urlBox.focus(); }
    else if (e.ctrlKey && k === "f") { e.preventDefault(); finder.hidden = false; place(); $("#webFindText").focus(); }
    else if (e.ctrlKey && k === "d") { e.preventDefault(); $("#webStar").click(); }
  });
  const T = window.__TAURI__;
  if (T && T.event) {
    T.event.listen("dock://page", ev => {
      const p = ev.payload || {};
      if (p.label === "pilot") {
        W.has.pilot = true;
        if (p.url) W.url.pilot = p.url;
        if (p.reveal) { W.tab = "pilot"; W.sheet = null; if (panel.hidden && !V.page) show(true); }
        paint(); return;
      }
      const t = tabOf(p.label);
      if (!t) return;
      if (p.url) t.url = p.url;
      if (p.title) t.title = p.title;
      if (!p.loading) call("dock_title", { label: p.label }).then(title => { if (title) { t.title = title; paint(); } }).catch(() => {});
      paint();
    }).then(u => B.listeners.push(u));
    T.event.listen("toolkit://browser", ev => {
      const n = ev.payload || {};
      if (!(n.window === "pilot" || tabOf(n.window))) return;
      if (n.kind === "blocked") toast(`Blocked: ${n.reason}`);
      if (n.kind === "verification") { W.tab = "pilot"; W.sheet = null; show(true); toast("The page wants a check only you can do; finish it in the browser panel"); }
      if (n.kind === "download_saved") toast("Saved to Downloads");
      if (n.kind === "download_held") toast(`Download held: ${(n.warnings || []).join("; ")}`);
    }).then(u => B.listeners.push(u));
  }
  return { place, go: url => open(url, { newTab: false }), newTab: url => open(url, { newTab: true }), show, state: W };
})();
B.browse = url => web.go(url);

const hub = (() => {
  const panel = $("#hubPanel"), body = $("#hubBody");
  const sessionOf = c => c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null;
  let busy = 0;
  function open() { return !panel.hidden; }
  async function refresh() {
    if (panel.hidden) return;
    const id = sessionOf(conv());
    if (!id) { body.innerHTML = `<div class="p-empty" style="margin:14px">Files Cascade makes in a chat show up here: documents and apps, pictures, videos, sounds and 3D models.</div>`; return; }
    const mine = ++busy;
    const [arts, media, meshes] = await Promise.all([
      call("artifact_list", { chat: id }).catch(() => []),
      call("media_list", { session_id: id }).catch(() => []),
      call("mesh_list", { session_id: id }).catch(() => []),
    ]);
    if (mine !== busy) return;
    const when = t => t ? new Date(t).toLocaleDateString("en", { month: "short", day: "numeric" }) : "";
    const kindIcon = k => ({ image: "tPhoto", video: "tPlayerPlay", audio: "music" })[k] || "tFile";
    let html = "";
    if (S.mode === "code") html += `<div class="hub-sec">Workspace</div><div class="hub-row" data-hub="changes">${ti("tFiles")}<span>Changed files</span><small>diff</small></div>`;
    if (arts.length) html += `<div class="hub-sec">Documents and apps</div>` + arts.map(a => `<div class="hub-row" data-hub="art" data-id="${esc(a.id)}">${ti(a.kind === "html" ? "tBrowser" : a.kind === "code" ? "tCode" : "tFile")}<span>${esc(a.title)}</span><small>${esc(a.kind)} · v${a.current}</small></div>`).join("");
    if (media.length) html += `<div class="hub-sec">Media</div>` + media.map(m => `<div class="hub-row" data-hub="media" data-id="${esc(m.id)}">${ti(kindIcon(m.kind))}<span>${esc(m.title || m.prompt || m.kind)}</span><small>${esc(m.kind)} · ${when(m.created)}</small></div>`).join("");
    if (meshes.length) html += `<div class="hub-sec">3D models</div>` + meshes.map(m => `<div class="hub-row" data-hub="mesh" data-id="${esc(m.id)}">${ti("tCube")}<span>${esc(m.title)}</span><small>${esc(m.status || "")}</small></div>`).join("");
    body.innerHTML = html || `<div class="p-empty" style="margin:14px">Nothing made in this chat yet. Ask Cascade for a document, an app, a picture, a sound or a 3D model and it lands here.</div>`;
    hydrate(body);
  }
  function show(openIt) {
    if (openIt) { closePage(); showOnly(panel, hubBtn); refresh(); } else { panel.hidden = true; hubBtn.classList.remove("active"); }
  }
  hubBtn.onclick = () => show(panel.hidden);
  $("#hubClose").onclick = () => show(false);
  OTHER_BTNS.concat(["#webBtn"]).forEach(s => { const b = $(s); if (b) b.addEventListener("click", () => { if (!panel.hidden) show(false); }); });
  body.addEventListener("click", e => {
    const r = e.target.closest("[data-hub]");
    if (!r) return;
    const id = r.dataset.id;
    show(false);
    if (r.dataset.hub === "changes") reveal("#filesBtn", "#filePanel");
    if (r.dataset.hub === "art") reveal("#artBtn", "#artPanel", `[data-art-open="${CSS.escape(id)}"]`);
    if (r.dataset.hub === "media") reveal("#mediaBtn", "#mediaPanel", `[data-md="open"][data-id="${CSS.escape(id)}"]`);
    if (r.dataset.hub === "mesh") reveal("#meshBtn", "#meshPanel", `[data-m="select"][data-id="${CSS.escape(id)}"]`);
  });
  return { open, refresh, show };
})();
B.filesPanel = hub;

const ago2 = t => {
  if (!t) return "";
  const s = (Date.now() - new Date(t).getTime()) / 1000;
  if (s < 90) return "just now";
  if (s < 3600) return Math.round(s / 60) + " min ago";
  if (s < 86400) return Math.round(s / 3600) + " h ago";
  if (s < 604800) return Math.round(s / 86400) + " d ago";
  return new Date(t).toLocaleDateString("en");
};
const SPACE_OF = { Discover: "discover", Finance: "finance", Health: "health", Academic: "academic", Patents: "patents" };
const head = (title, lede, right = "") => `<div class="page-head"><div class="grow"><h1>${title}</h1>${lede ? `<p class="lede">${lede}</p>` : ""}</div>${SPACE_OF[title] ? `<button class="btn" data-space-edit="${SPACE_OF[title]}" title="What Cascade follows when answering ${title} questions">${ti("tAdjustmentsHorizontal", 15)}Instructions</button>` : ""}${right}</div>`;
async function editSpace(id) {
  let list;
  try { list = await call("spaces_get"); } catch (e) { fail(e); return; }
  const s = list.find(x => x.id === id);
  if (!s) return;
  const box = document.createElement("div");
  box.className = "sp-veil";
  box.innerHTML = `<div class="p-card" style="width:min(560px,92vw);gap:12px"><h3 style="margin:0">${esc(s.name)} instructions</h3><p class="hint" style="margin:0">Cascade follows these when it summarizes this page, when you ask from here, and in any chat about this topic if you allow it below.</p><textarea class="p-input" id="spText" rows="7" maxlength="4096" style="width:100%;resize:vertical;height:auto;padding:10px" placeholder="${esc(s.default)}">${esc(s.instructions || s.default)}</textarea><label class="p-row" style="gap:8px"><input type="checkbox" id="spChats" ${s.in_chats ? "checked" : ""}><span>Also follow them in regular chats when the topic is ${esc(s.name.toLowerCase())}</span></label><div class="p-row" style="justify-content:flex-end"><button class="btn" data-sp="reset">Use Cascade's default</button><button class="btn" data-sp="cancel">Cancel</button><button class="btn primary" data-sp="save">Save</button></div></div>`;
  document.body.appendChild(box);
  box.addEventListener("click", async e => {
    const act = (e.target.closest("[data-sp]") || {}).dataset?.sp;
    if (e.target === box || act === "cancel") { box.remove(); return; }
    if (act === "reset") { $("#spText").value = s.default; return; }
    if (act === "save") {
      const text = $("#spText").value.trim();
      try { await call("spaces_set", { id, instructions: text === s.default ? "" : text, in_chats: $("#spChats").checked }); toast("Instructions saved"); box.remove(); } catch (err) { fail(err); }
    }
  });
}
document.addEventListener("click", e => { const b = e.target.closest("[data-space-edit]"); if (b) editSpace(b.dataset.spaceEdit); });
const FW_PARTS = [["browser", "Browser"], ["assistant", "Assistant"], ["commands", "Commands"], ["search", "Search"], ["models", "Model downloads"], ["connectors", "Connectors"], ["other", "Other"]];
const FW_SCHEMES = ["https", "http", "wss", "ws"];
const FW = { policy: null, log: [], draft: null, timer: 0, filter: "all" };
function fwDraft(target) { return { action: "block", target: target || "", ports: "", parts: [], schemes: [], note: "", enabled: true }; }
async function fwLoad() {
  try { FW.policy = await call("firewall_get"); FW.log = await call("firewall_log"); } catch (e) { fail(e); }
  repaintPage();
}
async function fwSave(rules, trackers) {
  try { FW.policy = await call("firewall_set", { rules, block_trackers: trackers }); if (B.boot) B.boot.network = FW.policy; toast("Firewall saved"); } catch (e) { fail(e); }
  repaintPage();
}
function fwRuleText(r) {
  const bits = [];
  if (r.parts && r.parts.length) bits.push(r.parts.map(p => (FW_PARTS.find(x => x[0] === p) || [p, p])[1]).join(", "));
  if (r.schemes && r.schemes.length) bits.push(r.schemes.join("/").toUpperCase());
  if (r.ports && r.ports.length) bits.push("port " + r.ports.join(", "));
  return bits.length ? bits.join(" · ") : "everything in Cascade";
}
PAGES.firewall = {
  open() { FW.draft = null; fwLoad(); clearInterval(FW.timer); FW.timer = setInterval(async () => { if (V.page !== "firewall") { clearInterval(FW.timer); return; } try { FW.log = await call("firewall_log"); const box = $("#fwLog"); if (box) box.innerHTML = fwLogHtml(); } catch {} }, 2000); },
  close() { clearInterval(FW.timer); },
  paint() {
    const p = FW.policy;
    if (!p) { pageEl.innerHTML = `<div class="page-in">${head("Firewall", "")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    const rules = p.firewall || [];
    const d = FW.draft;
    const chip = (group, value, label, on) => `<button class="btn sm${on ? " primary" : ""}" data-fw-chip="${group}" data-v="${value}">${label}</button>`;
    const form = d ? `<div class="p-card" style="gap:10px;margin-bottom:16px"><div class="p-row"><span class="seg">${chip("action", "block", "Block", d.action === "block")}${chip("action", "allow", "Allow", d.action === "allow")}</span><input class="p-input" id="fwTarget" style="flex:1" placeholder="example.com, *.ads.net, 203.0.113.0/24 or * for every host" value="${esc(d.target)}"></div><div class="hint">Which parts of Cascade (none chosen means all)</div><div class="p-row" style="flex-wrap:wrap">${FW_PARTS.map(([id, name]) => chip("parts", id, name, d.parts.includes(id))).join("")}</div><div class="hint">Protocols (none chosen means all)</div><div class="p-row" style="flex-wrap:wrap">${FW_SCHEMES.map(s => chip("schemes", s, s.toUpperCase(), d.schemes.includes(s))).join("")}</div><div class="p-row"><input class="p-input" id="fwPorts" style="width:200px" placeholder="Ports, for example 443, 8443" value="${esc(d.ports)}"><input class="p-input" id="fwNote" style="flex:1" placeholder="Note (optional)" maxlength="200" value="${esc(d.note)}"></div><div class="p-row" style="justify-content:flex-end"><button class="btn" data-fw="cancel">Cancel</button><button class="btn primary" data-fw="add">${d.index != null ? "Save rule" : "Add rule"}</button></div></div>` : "";
    const list = rules.length ? rules.map((r, i) => `<div class="hub-row" style="padding:10px 12px;border-radius:12px;gap:10px"><label style="display:flex;align-items:center"><input type="checkbox" data-fw-on="${i}" ${r.enabled !== false ? "checked" : ""} title="Rule on"></label><span style="flex:0 0 58px;font-weight:500;color:${r.action === "block" ? "var(--danger,#e5484d)" : "var(--ok,#46a758)"}">${r.action === "block" ? "Block" : "Allow"}</span><span style="flex:1;min-width:0"><b style="font-weight:500">${esc(r.target)}</b><span class="hint" style="display:block">${esc(fwRuleText(r))}${r.note ? " · " + esc(r.note) : ""}</span></span><button class="btn sm" data-fw-edit="${i}">Edit</button><button class="icon-btn" data-fw-del="${i}" title="Delete rule">${ti("tTrash", 16)}</button></div>`).join("") : `<p class="hint" style="padding:10px">No rules yet. Rules run top to bottom and the first match decides.</p>`;
    pageEl.innerHTML = `<div class="page-in">${head("Firewall", "Choose what each part of Cascade may connect to. These rules come on top of the network policy, HTTPS-only access and the blocker; they cover Cascade's own connections, not other apps on this computer.", `<button class="btn primary" data-fw="new">${ti("tPlus", 15)}New rule</button>`)}
${form}
<div class="p-row" style="margin-bottom:12px"><label class="p-row" style="gap:8px"><input type="checkbox" data-fw-trackers ${p.block_trackers !== false ? "checked" : ""}><span>Block known trackers everywhere in Cascade</span></label></div>
<div class="p-sec" style="margin-top:0">Rules</div><div class="p-card" style="padding:6px">${list}</div>
<div class="p-sec">Recent connections <span class="seg" style="margin-left:8px">${[["all", "All"], ["blocked", "Blocked"], ["allowed", "Allowed"]].map(([k, v]) => `<button data-fw-filter="${k}" class="${FW.filter === k ? "active" : ""}">${v}</button>`).join("")}</span><button class="btn sm" style="margin-left:8px" data-fw="clear">Clear</button></div>
<div class="p-card" style="padding:6px" id="fwLog">${fwLogHtml()}</div></div>`;
  },
};
function fwLogHtml() {
  const rows = FW.log.filter(e => FW.filter === "all" || (FW.filter === "blocked") === e.blocked).slice(0, 200);
  if (!rows.length) return `<p class="hint" style="padding:10px">Nothing yet. Connections show up here as Cascade makes them.</p>`;
  return rows.map(e => `<div class="hub-row" style="padding:7px 12px;border-radius:10px;gap:10px"><span class="hint" style="flex:0 0 64px">${new Date(e.at).toLocaleTimeString()}</span><span style="flex:0 0 110px">${esc((FW_PARTS.find(x => x[0] === e.part) || [e.part, e.part])[1])}</span><span style="flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(e.host)}${e.port ? `<span class="hint">:${e.port}</span>` : ""}${e.scheme ? ` <span class="hint">${esc(e.scheme)}</span>` : ""}</span><span style="flex:0 0 70px;color:${e.blocked ? "var(--danger,#e5484d)" : "inherit"}">${e.blocked ? "Blocked" : "Allowed"}</span>${e.blocked ? `<span class="hint" style="flex:0 0 160px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="${esc(e.rule || "")}">${esc(e.rule || "")}</span>` : `<button class="btn sm" data-fw-block="${esc(e.host)}" data-part="${esc(e.part)}">Block</button>`}</div>`).join("");
}
pageEl.addEventListener("click", e => {
  if (V.page !== "firewall") return;
  const t = e.target.closest("[data-fw],[data-fw-chip],[data-fw-del],[data-fw-edit],[data-fw-block],[data-fw-filter]");
  if (!t) return;
  const p = FW.policy || {}, rules = (p.firewall || []).slice(), trackers = p.block_trackers !== false, d = FW.draft;
  const read = () => { if (!d) return; d.target = ($("#fwTarget") || {}).value || d.target; d.ports = ($("#fwPorts") || {}).value || ""; d.note = ($("#fwNote") || {}).value || ""; };
  if (t.dataset.fwFilter) { FW.filter = t.dataset.fwFilter; repaintPage(); return; }
  if (t.dataset.fwChip && d) {
    read();
    const g = t.dataset.fwChip, v = t.dataset.v;
    if (g === "action") d.action = v; else d[g] = d[g].includes(v) ? d[g].filter(x => x !== v) : d[g].concat(v);
    repaintPage(); return;
  }
  if (t.dataset.fwDel !== undefined) { rules.splice(+t.dataset.fwDel, 1); fwSave(rules, trackers); return; }
  if (t.dataset.fwEdit !== undefined) { const r = rules[+t.dataset.fwEdit]; FW.draft = { ...fwDraft(), ...r, ports: (r.ports || []).join(", "), parts: r.parts || [], schemes: r.schemes || [], index: +t.dataset.fwEdit }; repaintPage(); return; }
  if (t.dataset.fwBlock) { FW.draft = { ...fwDraft(t.dataset.fwBlock), parts: t.dataset.part && t.dataset.part !== "other" ? [t.dataset.part] : [] }; repaintPage(); pageEl.scrollTop = 0; return; }
  const act = t.dataset.fw;
  if (act === "new") { FW.draft = fwDraft(); repaintPage(); }
  else if (act === "cancel") { FW.draft = null; repaintPage(); }
  else if (act === "clear") { call("firewall_clear_log").then(() => { FW.log = []; repaintPage(); }).catch(fail); }
  else if (act === "add" && d) {
    read();
    const ports = d.ports.split(/[\s,]+/).filter(Boolean).map(Number);
    if (ports.some(n => !Number.isInteger(n) || n < 1 || n > 65535)) { toast("Ports are whole numbers from 1 to 65535"); return; }
    if (!d.target.trim()) { toast("Enter a host, domain, address or *"); return; }
    const rule = { action: d.action, target: d.target.trim(), ports, parts: d.parts, schemes: d.schemes, note: d.note.trim(), enabled: d.enabled !== false };
    if (d.index != null) rules[d.index] = rule; else rules.push(rule);
    FW.draft = null;
    fwSave(rules, trackers);
  }
});
pageEl.addEventListener("change", e => {
  if (V.page !== "firewall" || !FW.policy) return;
  const rules = (FW.policy.firewall || []).slice();
  if (e.target.dataset.fwOn !== undefined) { rules[+e.target.dataset.fwOn] = { ...rules[+e.target.dataset.fwOn], enabled: e.target.checked }; fwSave(rules, FW.policy.block_trackers !== false); }
  else if (e.target.hasAttribute("data-fw-trackers")) fwSave(rules, e.target.checked);
});
function askCascade(text, space) {
  S.nextSpace = space || S.pageSpace || null;
  closePage();
  if (S.mode !== "chat") setMode("chat", () => { S.active = null; });
  else if (typeof newChat === "function") newChat();
  setTimeout(() => { const box = $("#input"); if (!box) return; box.value = text; box.dispatchEvent(new Event("input", { bubbles: true })); box.focus(); }, 260);
}

const DISCOVER = [["top", "Top stories", "top news today"], ["world", "World", "world news"], ["tech", "Technology", "technology news"], ["science", "Science", "science news"], ["business", "Business", "business and markets news"], ["health", "Health", "health news"], ["sports", "Sports", "sports news"], ["culture", "Culture", "arts and culture news"]];
const D = { topic: mem.get("topic", "top"), results: {}, loading: false, custom: "" };
PAGES.discover = {
  open() { this.paint(); },
  paint() {
    const r = D.results[D.topic];
    const t = DISCOVER.find(x => x[0] === D.topic);
    const label = t ? t[1] : D.topic;
    pageEl.innerHTML = `<div class="page-in">${head("Discover", "News and stories, found through Cascade's private search. Nothing is fetched until you ask, and every request follows your network rules.", `<button class="btn" data-dc="load" ${D.loading ? "disabled" : ""}>${ti("tRefresh", 16)}${D.loading ? "Loading…" : r ? "Refresh" : "Load stories"}</button>`)}
<div class="p-chips">${DISCOVER.map(([id, l]) => `<button class="p-chip${D.topic === id ? " active" : ""}" data-dc-topic="${id}">${l}</button>`).join("")}<span class="p-row" style="margin-left:auto"><input class="p-input" style="height:32px;width:200px" id="dcCustom" placeholder="Any topic" value="${esc(D.custom)}"></span></div>
${r ? (r.error ? `<div class="p-empty">${esc(r.error)}</div>` : r.items.length ? `<div class="p-cards">${r.items.map((it, i) => `<article class="p-card"><div class="p-meta">${ti("tNews", 14)}<span>${esc(it.source || host(it.url))}</span>${it.published ? `<span>· ${esc(it.published)}</span>` : ""}</div><h3>${esc(it.title)}</h3>${it.snippet ? `<p>${esc(it.snippet.slice(0, 240))}${it.snippet.length > 240 ? "…" : ""}</p>` : ""}<div class="p-actions"><button class="btn sm" data-dc-open="${i}">${ti("tWorld", 14)}Open</button><button class="btn sm" data-dc-ask="${i}">${ti("tSparkles", 14)}Ask Cascade</button></div></article>`).join("")}</div><p class="hint" style="margin-top:14px">${r.items.length} stories for ${esc(label)} · ${r.cached ? "from cache" : `${r.millis} ms`}</p>` : `<div class="p-empty">No stories found for ${esc(label)}.</div>`) : `<div class="p-empty">${ti("tCompass", 28)}<p>Pick a topic and choose Load stories.</p></div>`}</div>`;
  },
};
function host(u) { try { return new URL(u).hostname.replace(/^www\./, ""); } catch { return ""; } }
async function loadDiscover() {
  const t = DISCOVER.find(x => x[0] === D.topic);
  const text = t ? t[2] : D.topic;
  D.loading = true; repaintPage();
  try { const res = await call("se_search", { query: { text, category: "news", from_agent: false, fresh: false } }); D.results[D.topic] = res; }
  catch (e) { D.results[D.topic] = { error: String(e && e.message || e), items: [] }; }
  finally { D.loading = false; if (V.page === "discover") repaintPage(); }
}
pageEl.addEventListener("click", e => {
  if (V.page !== "discover") return;
  const t = e.target.closest("[data-dc],[data-dc-topic],[data-dc-open],[data-dc-ask]");
  if (!t) return;
  const items = (D.results[D.topic] || {}).items || [];
  if (t.dataset.dc === "load") loadDiscover();
  else if (t.dataset.dcTopic) { D.topic = t.dataset.dcTopic; mem.set("topic", D.topic); repaintPage(); }
  else if (t.dataset.dcOpen) { const it = items[+t.dataset.dcOpen]; if (it) { closePage(); web.go(it.url); } }
  else if (t.dataset.dcAsk) { const it = items[+t.dataset.dcAsk]; if (it) askCascade(`Tell me about this story and why it matters: "${it.title}" (${it.url})`); }
});
pageEl.addEventListener("keydown", e => {
  if (V.page === "discover" && e.target.id === "dcCustom" && e.key === "Enter") {
    const v = e.target.value.trim();
    if (!v) return;
    D.custom = v; D.topic = v; loadDiscover();
  }
});

// Artifacts: "create something new" tiles that open Cascade Studio's document, slide and design apps or start a
// dashboard in a chat, then everything Cascade has made, newest first, as preview cards or a list.
const A = { list: null, tab: mem.get("artTab", "all"), query: "", searching: false, view: mem.get("artView", "grid"), sort: mem.get("artSort", "recent") };
const KIND = { html: "App", svg: "Picture", markdown: "Document", code: "Code", csv: "Table", json: "Data", mermaid: "Diagram", text: "Text" };
const ART_TABS = [["all", "All", () => true], ["apps", "Apps and pages", a => a.kind === "html" || a.kind === "svg"], ["docs", "Documents", a => a.kind === "markdown" || a.kind === "text"], ["code", "Code and data", a => ["code", "csv", "json", "mermaid"].includes(a.kind)]];
const ART_NEW = [
  ["docs", "Documents", "tFileText", "#1d4ed8", "Studio"],
  ["slides", "Slides", "tPresentation", "#c2410c", "Studio"],
  ["notebooks", "Notebooks", "tNotebook", "#047857", "Sources"],
  ["design", "Design", "tPalette", "#6d28d9", "Studio"],
  ["dashboard", "Dashboard", "tChartBar", "#b91c1c", "Chat"],
];
if (!TI.tFileText) TI.tFileText = '<path d="M14 3v4a1 1 0 0 0 1 1h4"/><path d="M17 21H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7l5 5v11a2 2 0 0 1-2 2z"/><path d="M9 9h1M9 13h6M9 17h6"/>';
if (!TI.tPresentation) TI.tPresentation = '<path d="M3 4h18M4 4v10a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V4M12 16v4M9 20h6M8 12l3-3 2 2 3-3"/>';
if (!TI.tPalette) TI.tPalette = '<path d="M12 21a9 9 0 0 1 0-18c4.97 0 9 3.582 9 8 0 1.06-.474 2.078-1.318 2.828S17.693 15 16.5 15H14a2 2 0 0 0-1 3.75A1.3 1.3 0 0 1 12 21"/><path d="M7.5 10.5h.01M12 7.5h.01M16.5 10.5h.01"/>';
if (!TI.tChartBar) TI.tChartBar = '<path d="M3 13a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zM15 9a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1zM9 5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1zM4 20h14"/>';
if (!TI.tTable) TI.tTable = '<path d="M3 5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 10h18M10 3v18"/>';
if (!TI.tBraces) TI.tBraces = '<path d="M7 4a2 2 0 0 0-2 2v3a2 3 0 0 1-2 3a2 3 0 0 1 2 3v3a2 2 0 0 0 2 2M17 4a2 2 0 0 1 2 2v3a2 3 0 0 0 2 3a2 3 0 0 0-2 3v3a2 2 0 0 1-2 2"/>';
if (!TI.tSitemap) TI.tSitemap = '<path d="M3 15a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM15 15a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2zM9 5a2 2 0 0 1 2-2h2a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2zM6 13v-1a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v1M12 9v1"/>';
if (!TI.tList) TI.tList = '<path d="M9 6h11M9 12h11M9 18h11M5 6v.01M5 12v.01M5 18v.01"/>';
if (!TI.tSortDescending) TI.tSortDescending = '<path d="M4 6h9M4 12h7M4 18h7M15 15l3 3 3-3M18 6v12"/>';
document.head.insertAdjacentHTML("beforeend", `<style>
.art-bar{display:flex;align-items:center;gap:4px;margin:6px 0 22px}
.art-bar .tab{height:30px;padding:0 12px;border-radius:9px;border:0;background:none;color:var(--text-2);font:inherit;font-size:13px;cursor:default}
.art-bar .tab.on{background:var(--hover);color:var(--text)}
.art-bar .grow{flex:1}
.art-bar input{height:30px;width:200px;border-radius:9px;border:1px solid var(--line-2);background:var(--hover);color:var(--text);padding:0 10px;font:inherit;font-size:13px}
.art-sub{font-size:12px;color:var(--text-3);margin:0 0 10px}
.art-new{display:grid;grid-template-columns:repeat(auto-fill,minmax(136px,1fr));gap:12px;margin-bottom:34px}
.art-new button{display:flex;flex-direction:column;gap:8px;border:0;background:none;padding:0;text-align:left;color:var(--text);font:inherit;cursor:default}
.art-new .tile{height:96px;border-radius:14px;display:grid;place-items:center;color:var(--text);background:var(--hover);border:1px solid var(--line);position:relative;overflow:hidden;transition:transform .15s,background .15s}
.art-new button:hover .tile{transform:translateY(-1px);background:var(--line)}
.art-new .name{display:flex;align-items:center;gap:6px;font-size:13px;font-weight:500;padding-left:2px}
.art-new .badge2{font-size:10.5px;font-weight:500;padding:1px 6px;border-radius:999px;border:1px solid var(--line-2);color:var(--text-3)}
.art-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(250px,1fr));gap:14px}
.art-card{border:1px solid var(--line-2);border-radius:16px;overflow:hidden;background:var(--panel,var(--bg));cursor:default;transition:border-color .15s,box-shadow .15s}
.art-card:hover{border-color:var(--line);box-shadow:0 6px 22px rgba(0,0,0,.08)}
.art-prev{height:140px;padding:18px 22px 0;background:linear-gradient(160deg,var(--hover),transparent);position:relative;overflow:hidden}
.art-prev .sheet{height:100%;border-radius:10px 10px 0 0;background:var(--bg);border:1px solid var(--line-2);border-bottom:0;padding:12px 14px;box-shadow:0 8px 24px rgba(0,0,0,.08)}
.art-prev .sheet b{display:block;font-family:var(--serif,Georgia,serif);font-weight:400;font-size:15px;line-height:1.25;color:var(--text);overflow:hidden;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical}
.art-prev .sheet i{display:block;height:5px;border-radius:3px;background:var(--line-2);margin-top:8px}
.art-foot{display:flex;align-items:center;gap:10px;padding:12px 14px}
.art-foot .ico{width:32px;height:32px;border-radius:9px;background:var(--hover);display:grid;place-items:center;color:var(--text-2);flex:0 0 auto}
.art-foot .t{min-width:0;flex:1}
.art-foot .t b{display:block;font-size:13px;font-weight:500;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.art-foot .t small{color:var(--text-3);font-size:11.5px}
.art-rows .art-card{display:flex;border-radius:12px;margin-bottom:8px}
.art-rows .art-prev{display:none}
.art-rows .art-foot{flex:1}
</style>`);
function artIcon(kind) { return { html: "tLayoutCollage", svg: "tPhoto", markdown: "tFileText", code: "tCode", csv: "tTable", json: "tBraces", mermaid: "tSitemap", text: "tFileText" }[kind] || "tFileText"; }
PAGES.artifacts = {
  async open() { A.list = null; this.paint(); if (!NB.list.length) loadNotebooks().then(() => { if (V.page === "artifacts") this.paint(); }); try { A.list = await call("artifact_list", { chat: null }); } catch (e) { A.list = []; fail(e); } if (V.page === "artifacts") this.paint(); },
  paint() {
    const keep = A.searching && document.activeElement && document.activeElement.id === "artSearch";
    const filter = (ART_TABS.find(t => t[0] === A.tab) || ART_TABS[0])[2], q = A.query.trim().toLowerCase();
    const list = (A.list || []).filter(filter).filter(a => !q || a.title.toLowerCase().includes(q));
    list.sort(A.sort === "name" ? (a, b) => a.title.localeCompare(b.title) : (a, b) => new Date(b.updated || 0) - new Date(a.updated || 0));
    const when = a => new Date(a.updated || a.created).toLocaleDateString(undefined, { month: "short", day: "numeric" });
    const card = a => { const chat = S.convs.find(c => c.id === a.chat); return `<article class="art-card" data-art="${esc(a.id)}" data-chat="${esc(a.chat || "")}">
<div class="art-prev"><div class="sheet"><b>${esc(a.title)}</b><i style="width:82%"></i><i style="width:64%"></i><i style="width:74%"></i></div></div>
<div class="art-foot"><span class="ico">${ti(artIcon(a.kind), 16)}</span><span class="t"><b>${esc(a.title)}</b><small>${KIND[a.kind] || a.kind} · ${esc(when(a))}${chat ? ` · ${esc(chat.title)}` : ""}${a.current > 1 ? ` · v${a.current}` : ""}</small></span></div></article>`; };
    pageEl.innerHTML = `<div class="page-in">${head("Artifacts", "")}
<div class="art-bar">${ART_TABS.map(([id, label]) => `<button class="tab${A.tab === id ? " on" : ""}" data-art-tab="${id}">${label}</button>`).join("")}<span class="grow"></span>
${A.searching ? `<input id="artSearch" placeholder="Search artifacts" value="${esc(A.query)}">` : ""}
<button class="icon-btn" data-art-do="search" title="Search">${ti("tSearch", 17)}</button>
<button class="icon-btn" data-art-do="sort" title="${A.sort === "name" ? "Sorted by name" : "Sorted by most recent"}">${ti("tSortDescending", 17)}</button>
<button class="icon-btn" data-art-do="view" title="${A.view === "grid" ? "Show as a list" : "Show as cards"}">${ti(A.view === "grid" ? "tList" : "tLayoutGrid", 17)}</button></div>
<p class="art-sub">Create something new</p>
<div class="art-new">${ART_NEW.map(([id, label, icon, color, where]) => `<button data-art-new="${id}"><span class="tile">${ti(icon, 38)}</span><span class="name">${label}<span class="badge2">${where}</span></span></button>`).join("")}</div>
${NB.list.length && (A.tab === "all" || A.tab === "docs") ? `<p class="art-sub">Notebooks</p><div class="art-grid" style="margin-bottom:28px">${NB.list.filter(n => !q || n.title.toLowerCase().includes(q)).map(n => `<article class="art-card" data-nb="${esc(n.id)}"><div class="art-foot"><span class="ico">${ti("tNotebook", 16)}</span><span class="t"><b>${esc(n.title)}</b><small>Notebook</small></span></div></article>`).join("")}</div>` : ""}
${A.list === null ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : list.length ? `<div class="${A.view === "grid" ? "art-grid" : "art-rows"}">${list.map(card).join("")}</div>` : `<div class="p-empty">${q ? "Nothing matches that search." : "Nothing here yet. Ask for an app, a document or a diagram in any chat and it shows up here."}</div>`}</div>`;
    if (keep) { const box = $("#artSearch"); box.focus(); box.setSelectionRange(box.value.length, box.value.length); }
  },
};
pageEl.addEventListener("input", e => { if (V.page === "artifacts" && e.target.id === "artSearch") { A.query = e.target.value; repaintPage(); } });
pageEl.addEventListener("click", e => {
  if (V.page !== "artifacts") return;
  const nb = e.target.closest("[data-nb]");
  if (nb) { openPage("notebook", nb.dataset.nb); return; }
  const t = e.target.closest("[data-art-tab],[data-art-do],[data-art-new],[data-art]");
  if (!t) return;
  const d = t.dataset;
  if (d.artTab) { A.tab = d.artTab; mem.set("artTab", A.tab); repaintPage(); return; }
  if (d.artDo === "search") { A.searching = !A.searching; if (!A.searching) A.query = ""; repaintPage(); if (A.searching) $("#artSearch").focus(); return; }
  if (d.artDo === "sort") { A.sort = A.sort === "name" ? "recent" : "name"; mem.set("artSort", A.sort); repaintPage(); return; }
  if (d.artDo === "view") { A.view = A.view === "grid" ? "rows" : "grid"; mem.set("artView", A.view); repaintPage(); return; }
  if (d.artNew === "dashboard") { askCascade("Build me an interactive dashboard for "); return; }
  // Notebooks sit with the other things Cascade makes; the tile opens the notebook list, a card opens one notebook.
  if (d.artNew === "notebooks") { openPage("notebooks"); return; }
  if (d.artNew) { call("editor_open", { app: d.artNew, files: [] }).then(() => toast("Opening Cascade Studio")).catch(fail); return; }
  const id = d.art, chat = d.chat;
  if (!chat || !openChat(chat)) return;
  setTimeout(() => reveal("#artBtn", "#artPanel", `[data-art-open="${CSS.escape(id)}"]`), 450);
});

// Ideas: the prompts kept from deleted chats, and what deleted projects were about, so nothing you thought of is lost
// with the chat. Each can start a new chat or be forgotten for good.
if (!TI.tGitBranch) TI.tGitBranch = '<path d="M7 18a2 2 0 1 0 0 .01M7 6a2 2 0 1 0 0 .01M17 6a2 2 0 1 0 0 .01M7 8v8M9 18h6a2 2 0 0 0 2-2V8"/>';
if (!TI.tPuzzle) TI.tPuzzle = '<path d="M4 7h3a1 1 0 0 0 1-1V5a2 2 0 0 1 4 0v1a1 1 0 0 0 1 1h3a1 1 0 0 1 1 1v3a1 1 0 0 0 1 1h1a2 2 0 0 1 0 4h-1a1 1 0 0 0-1 1v3a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1v-1a2 2 0 0 0-4 0v1a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1h1a2 2 0 0 0 0-4H4a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1"/>';
if (!TI.tBulb) TI.tBulb = '<path d="M3 12h1m8-9v1m8 8h1M5.6 5.6l.7.7m12.1-.7l-.7.7M9 16a5 5 0 1 1 6 0a3.5 3.5 0 0 0-1 3a2 2 0 0 1-4 0a3.5 3.5 0 0 0-1-3M9.7 17h4.6"/>';
const ID = { list: null, query: "" };
function ideaParts(p) {
  // The page text is a note line, a link line and then quoted prompts ("> ...") or a project's sections.
  const lines = p.text.split("\n"), note = lines[0] || "";
  const body = lines.slice(2).join("\n").trim();
  const prompts = body.split(/\n\s*\n/).map(b => b.split("\n").filter(l => l.startsWith(">")).map(l => l.replace(/^> ?/, "")).join("\n").trim()).filter(Boolean);
  const files = (body.match(/^- .+$/gm) || []).map(l => l.slice(2));
  return { note, prompts, files, project: /^Ideas: project /.test(p.title) };
}
PAGES.ideas = {
  async open() { ID.list = null; this.paint(); try { ID.list = await call("ideas_list"); } catch (e) { ID.list = []; fail(e); } if (V.page === "ideas") this.paint(); },
  paint() {
    const q = ID.query.trim().toLowerCase();
    const list = (ID.list || []).filter(p => !q || p.title.toLowerCase().includes(q) || p.text.toLowerCase().includes(q));
    const title = p => p.title.replace(/^Ideas: (project )?/, "").replace(/ \(\d{4}-\d\d-\d\d \d\d:\d\d\)( \d+)?$/, "");
    pageEl.innerHTML = `<div class="page-in">${head("Ideas", "What you asked in chats and projects you deleted. Only your own words are kept, encrypted on this computer; answers and file contents are not.", `<input class="p-input" id="idSearch" style="height:34px;width:220px" placeholder="Search ideas" value="${esc(ID.query)}">`)}
${ID.list === null ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : list.length ? `<div class="p-cards">${list.map(p => { const x = ideaParts(p); return `<article class="p-card"><div class="p-meta">${ti(x.project ? "tFolder" : "tMessage", 14)}<span>${x.project ? "Project" : "Chat"}</span><span>· ${esc(new Date(p.created).toLocaleDateString())}</span></div>
<h3>${esc(title(p))}</h3>${x.prompts.slice(0, 3).map(t => `<p class="hint" style="white-space:pre-wrap;margin:0">${esc(t.length > 280 ? t.slice(0, 277) + "…" : t)}</p>`).join("")}${x.prompts.length > 3 ? `<p class="hint">and ${x.prompts.length - 3} more</p>` : ""}${x.files.length ? `<p class="hint">Files: ${esc(x.files.slice(0, 6).join(", "))}${x.files.length > 6 ? "…" : ""}</p>` : ""}
<div class="p-row" style="margin-top:auto"><button class="btn sm primary" data-idea-go="${esc(p.title)}">Start a chat</button><button class="btn sm" data-idea-forget="${esc(p.title)}">Forget</button></div></article>`; }).join("")}</div>` : `<div class="p-empty">${q ? "No idea matches that search." : "Nothing here yet. When you delete a chat or a project, what you asked in it is kept here."}</div>`}</div>`;
  },
};
pageEl.addEventListener("input", e => { if (V.page === "ideas" && e.target.id === "idSearch") { ID.query = e.target.value; const at = e.target.selectionStart; repaintPage(); const box = $("#idSearch"); box.focus(); box.setSelectionRange(at, at); } });
pageEl.addEventListener("click", async e => {
  if (V.page !== "ideas") return;
  const t = e.target.closest("[data-idea-go],[data-idea-forget]");
  if (!t) return;
  const page = (ID.list || []).find(p => p.title === (t.dataset.ideaGo || t.dataset.ideaForget));
  if (!page) return;
  if (t.dataset.ideaGo) {
    const x = ideaParts(page);
    askCascade(x.project ? `Let's pick up a project I had deleted. ${x.prompts.join("\n\n")}${x.files.length ? `\n\nIt had these files: ${x.files.join(", ")}` : ""}` : x.prompts.join("\n\n"));
    return;
  }
  if (!confirm("Forget this idea? It cannot be brought back.")) return;
  try { await call("scrapbox_delete", { title: page.title }); ID.list = ID.list.filter(p => p !== page); repaintPage(); } catch (err) { fail(err); }
});

const RT = { list: null, draft: null, drafting: false, request: "", runs: {}, open: null };
const DAY = { Mon: "Mon", Tue: "Tue", Wed: "Wed", Thu: "Thu", Fri: "Fri", Sat: "Sat", Sun: "Sun" };
function triggerText(t) {
  if (!t) return "";
  if (t.type === "at") return `${t.days && t.days.length ? t.days.map(d => DAY[d] || d).join(", ") : "Every day"} at ${t.time}`;
  if (t.type === "every") return t.minutes % 1440 === 0 ? `Every ${t.minutes / 1440} day${t.minutes === 1440 ? "" : "s"}` : t.minutes % 60 === 0 ? `Every ${t.minutes / 60} hour${t.minutes === 60 ? "" : "s"}` : `Every ${t.minutes} minutes`;
  if (t.type === "once") return `Once, ${new Date(t.at).toLocaleString("en")}`;
  if (t.type === "event") return `When ${t.source}${t.filter ? ` matches ${t.filter}` : ""}`;
  return t.type;
}
function stepText(s) {
  if (s.type === "prompt") return `Ask: ${s.text}`;
  if (s.type === "notify") return `Notify: ${s.title}`;
  if (s.type === "flow") return `Run flow ${s.name}`;
  if (s.type === "connector") return `${s.connector}: ${s.ability}`;
  return s.type;
}
PAGES.routines = {
  async open() { this.paint(); await loadRoutines(); },
  paint() {
    const list = RT.list, d = RT.draft;
    pageEl.innerHTML = `<div class="page-in">${head("Routines", "Tasks Cascade runs on a schedule or when something happens. Risky steps still wait for your approval.")}
<div class="p-card" style="margin-bottom:18px"><h3>New routine</h3><textarea class="p-input" id="rtRequest" rows="2" placeholder="Describe it, for example: every weekday at 8:00 summarize my unread email and notify me">${esc(RT.request)}</textarea><div class="p-row"><button class="btn primary" data-rt="draft" ${RT.drafting ? "disabled" : ""}>${ti("tSparkles", 15)}${RT.drafting ? "Drafting…" : "Draft with Cascade"}</button><span class="hint">Drafting uses your chosen model; nothing runs until you create it.</span></div>
${d ? `<div class="p-list" style="margin-top:6px"><div class="p-meta"><b style="color:var(--text)">${esc(d.name)}</b><span>· ${esc(triggerText(d.trigger))}</span><span>· ${esc(d.mode || "Manual")}</span></div>${d.description ? `<p>${esc(d.description)}</p>` : ""}${d.steps.map((s, i) => `<div class="stop"><b>${i + 1}</b><span>${esc(stepText(s))}</span></div>`).join("")}<div class="p-row"><button class="btn primary" data-rt="create">Create and turn on</button><button class="btn" data-rt="createOff">Create, keep off</button><button class="btn" data-rt="discard">Discard</button></div></div>` : ""}</div>
${list === null ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : list.length ? `<div class="p-list">${list.map(r => `<article class="p-card"><div class="p-row"><div style="flex:1;min-width:0"><h3>${esc(r.name)}</h3><div class="p-meta">${ti("tClock", 14)}<span>${esc(triggerText(r.trigger))}</span><span>· ${r.steps.length} step${r.steps.length === 1 ? "" : "s"}</span>${r.last_run ? `<span>· last run ${ago2(r.last_run)}</span>` : ""}</div></div><button class="p-switch${r.enabled ? " on" : ""}" data-rt-toggle="${esc(r.id)}" role="switch" aria-checked="${r.enabled}" title="${r.enabled ? "On" : "Off"}"><i></i></button></div>${r.description ? `<p>${esc(r.description)}</p>` : ""}<div class="p-actions"><button class="btn sm" data-rt-run="${esc(r.id)}">${ti("tPlayerPlay", 14)}Run now</button><button class="btn sm" data-rt-runs="${esc(r.id)}">${ti("tClock", 14)}History</button><button class="btn sm" data-rt-del="${esc(r.id)}">${ti("tTrash", 14)}Delete</button></div>${RT.open === r.id ? runsHtml(RT.runs[r.id]) : ""}</article>`).join("")}</div>` : `<div class="p-empty">No routines yet. Describe one above.</div>`}</div>`;
  },
};
function runsHtml(runs) {
  if (!runs) return `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`;
  if (!runs.length) return `<p class="hint">It has not run yet.</p>`;
  return `<div class="p-list">${runs.map(x => `<div class="p-meta"><span class="${x.ok ? "run-ok" : "run-bad"}">${x.ok ? "Done" : "Failed"}</span><span>${new Date(x.started).toLocaleString("en")}</span><span>· ${x.seconds.toFixed(1)} s</span><span>· ${esc(x.cause)}</span></div>`).join("")}</div>`;
}
async function loadRoutines() { try { RT.list = await call("routines_list"); } catch (e) { RT.list = []; fail(e); } if (V.page === "routines") repaintPage(); }
pageEl.addEventListener("input", e => { if (e.target.id === "rtRequest") RT.request = e.target.value; });
pageEl.addEventListener("click", async e => {
  if (V.page !== "routines") return;
  const t = e.target.closest("[data-rt],[data-rt-toggle],[data-rt-run],[data-rt-runs],[data-rt-del]");
  if (!t) return;
  const d = t.dataset;
  try {
    if (d.rt === "draft") {
      if (!RT.request.trim()) { toast("Describe the routine first"); return; }
      RT.drafting = true; repaintPage();
      try { RT.draft = await call("routine_draft", { request: RT.request, model: S.model || null }); } finally { RT.drafting = false; }
    } else if (d.rt === "create" || d.rt === "createOff") {
      await call("routine_create", { draft: RT.draft, chat: null, enabled: d.rt === "create" });
      RT.draft = null; RT.request = ""; toast("Routine created"); await loadRoutines();
    } else if (d.rt === "discard") RT.draft = null;
    else if (d.rtToggle) { const r = RT.list.find(x => x.id === d.rtToggle); await call("routine_set_enabled", { id: r.id, enabled: !r.enabled }); await loadRoutines(); }
    else if (d.rtRun) { await call("routine_run_now", { id: d.rtRun }); toast("Started"); }
    else if (d.rtRuns) { RT.open = RT.open === d.rtRuns ? null : d.rtRuns; repaintPage(); if (RT.open) { RT.runs[RT.open] = await call("routine_runs", { id: RT.open, limit: 20 }); } }
    else if (d.rtDel) { if (!confirm("Delete this routine?")) return; await call("routine_delete", { id: d.rtDel }); await loadRoutines(); }
  } catch (err) { fail(err); }
  repaintPage();
});

const DU = { items: null, settings: null, tags: null, watches: "", checking: false };
const URGENCY = { urgent: "Urgent", normal: "Soon", low: "Later" };
PAGES.lookout = {
  async open() { this.paint(); await loadLookout(); },
  paint() {
    const items = DU.items, st = DU.settings || { every_minutes: 180, watches: [], guidance: "" }, tg = DU.tags || { chats: [], persona: "" };
    const open = (items || []).filter(i => i.state === "open" || i.state === "waiting"), closed = (items || []).filter(i => i.state === "done" || i.state === "dismissed");
    const card = i => `<article class="p-card"><div class="p-meta">${ti("tBell", 14)}<span>${esc(URGENCY[i.urgency] || i.urgency)}</span><span>· ${ago2(i.at)}</span>${i.state === "waiting" ? `<span>· waiting for your confirmation</span>` : ""}</div><h3>${esc(i.title)}</h3>${i.why ? `<p>${esc(i.why)}</p>` : ""}${i.action ? `<p class="hint">Suggested: ${esc(i.action.summary || `${i.action.connector}: ${i.action.ability}`)}</p>` : ""}${i.result ? `<p class="hint">${esc(i.result)}</p>` : ""}${i.state === "open" ? `<div class="p-actions">${i.action ? `<button class="btn sm primary" data-du-approve="${esc(i.id)}">${ti("tPlayerPlay", 14)}Approve</button>` : ""}<button class="btn sm" data-du-done="${esc(i.id)}">Done</button><button class="btn sm" data-du-dismiss="${esc(i.id)}">Dismiss</button></div>` : ""}</article>`;
    pageEl.innerHTML = `<div class="page-in">${head("Lookout", "Reads the sources you choose every few hours and tells you what needs your attention. Nothing runs until you approve it.")}
<div class="p-row" style="margin-bottom:18px"><button class="btn primary" data-du="check" ${DU.checking ? "disabled" : ""}>${ti("tSparkles", 15)}${DU.checking ? "Checking…" : "Check now"}</button><span class="hint">Turn Lookout and Tags on in Customize. Sources are granted connector read abilities.</span></div>
${items === null ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>` : open.length ? `<div class="p-list">${open.map(card).join("")}</div>` : `<div class="p-empty">Nothing needs you right now.</div>`}
<div class="p-card" style="margin-top:18px"><h3>Sources</h3><textarea class="p-input" id="duWatches" rows="3" placeholder="One per line: connector ability, for example: microsoft365 mail">${esc(DU.watches)}</textarea>
<div class="p-row"><label class="hint">Check every <input class="p-input" id="duEvery" type="number" min="15" style="width:90px" value="${st.every_minutes}"> minutes</label></div>
<textarea class="p-input" id="duGuidance" rows="2" placeholder="What matters to you, who is important, what to ignore">${esc(st.guidance || "")}</textarea>
<div class="p-row"><button class="btn" data-du="save">Save sources</button></div></div>
<div class="p-card" style="margin-top:18px"><h3>Tags</h3><p class="hint">Answers when people tag your bot. Set up the Slack or Telegram connector first; answers follow its approval setting.</p>
<div class="p-row"><label><input type="checkbox" id="tgSlack" ${tg.chats.includes("slack") ? "checked" : ""}> Slack</label><label><input type="checkbox" id="tgTelegram" ${tg.chats.includes("telegram") ? "checked" : ""}> Telegram</label></div>
<textarea class="p-input" id="tgPersona" rows="2" placeholder="How the bot should answer">${esc(tg.persona || "")}</textarea>
<div class="p-row"><button class="btn" data-du="tags">Save Tags</button></div></div>
${closed.length ? `<h3 style="margin-top:18px">Handled</h3><div class="p-list">${closed.slice(0, 30).map(card).join("")}</div>` : ""}</div>`;
  },
};
async function loadLookout() {
  try {
    [DU.items, DU.settings, DU.tags] = await Promise.all([call("lookout_inbox"), call("lookout_settings"), call("tags_settings")]);
    DU.watches = DU.settings.watches.map(w => `${w.connector} ${w.ability}${w.input && Object.keys(w.input).length ? " " + JSON.stringify(w.input) : ""}`).join("\n");
  } catch (e) { DU.items = DU.items || []; fail(e); }
  if (V.page === "lookout") repaintPage();
}
function parseWatches(text) {
  return text.split("\n").map(l => l.trim()).filter(Boolean).map(l => {
    const [connector, ability, ...rest] = l.split(/\s+/);
    if (!ability) throw new Error(`"${l}" needs a connector and an ability`);
    return { connector, ability, input: rest.length ? JSON.parse(rest.join(" ")) : {} };
  });
}
pageEl.addEventListener("input", e => { if (e.target.id === "duWatches") DU.watches = e.target.value; });
pageEl.addEventListener("click", async e => {
  if (V.page !== "lookout") return;
  const t = e.target.closest("[data-du],[data-du-approve],[data-du-done],[data-du-dismiss]");
  if (!t) return;
  const d = t.dataset;
  try {
    if (d.du === "check") {
      DU.checking = true; repaintPage();
      try { const added = await call("lookout_check"); toast(added.length ? `${added.length} new` : "Nothing new"); } finally { DU.checking = false; }
    } else if (d.du === "save") {
      DU.settings = await call("lookout_set_settings", { settings: { every_minutes: Number($("#duEvery").value) || 180, watches: parseWatches(DU.watches), guidance: $("#duGuidance").value, model: S.model || null } });
      toast("Sources saved");
    } else if (d.du === "tags") {
      const chats = [["slack", "#tgSlack"], ["telegram", "#tgTelegram"]].filter(([, id]) => $(id).checked).map(([c]) => c);
      DU.tags = await call("tags_set_settings", { settings: { chats, persona: $("#tgPersona").value, model: S.model || null } });
      toast("Tags saved");
    } else if (d.duApprove) { await call("lookout_approve", { id: d.duApprove }); }
    else if (d.duDone) { await call("lookout_dismiss", { id: d.duDone, done: true }); }
    else if (d.duDismiss) { await call("lookout_dismiss", { id: d.duDismiss, done: false }); }
    await loadLookout();
  } catch (err) { fail(err); }
  repaintPage();
});

const AG = { sessions: null, id: null, calls: [] };
async function loadAgents() {
  try {
    AG.sessions = (await call("agent_sessions")) || [];
    if (AG.id) AG.calls = (await call("agent_calls", { id: AG.id })) || [];
  } catch (e) { AG.sessions = []; fail(e); }
  if (V.page === "agents") repaintPage();
}
PAGES.agents = {
  async open() { AG.id = null; this.paint(); await loadAgents(); },
  paint() {
    const card = (attrs, title, detail) => `<article class="p-card" ${attrs}><h3>${esc(title)}</h3><div class="p-meta">${esc(detail)}</div></article>`;
    const list = AG.sessions === null ? `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`
      : AG.id ? AG.calls.slice().reverse().slice(0, 200).map(c => card("", c.tool || "", `${c.ok === false ? "failed" : "ok"} ${c.error || ""}`)).join("")
      : AG.sessions.length ? AG.sessions.slice(0, 100).map(s => card(`data-ag-open="${esc(s.id)}" role="button" tabindex="0"`, s.agent || "Unknown agent", `${s.running ? "running · " : ""}${s.server} · ${s.calls} calls, ${s.failed} failed`)).join("")
      : `<div class="p-empty">No agent has connected yet.</div>`;
    pageEl.innerHTML = `<div class="page-in">${head("Scade", "Agents connected to the MCP servers on this device and what they did.")}
<div class="p-row" style="margin-bottom:18px">${AG.id ? `<button class="btn" data-ag="back">All sessions</button>` : ""}<button class="btn" data-ag="refresh">Refresh</button><button class="btn" data-ag="forget">Clear finished</button></div>
<div class="p-list">${list}</div></div>`;
  },
};
pageEl.addEventListener("click", async e => {
  if (V.page !== "agents") return;
  const t = e.target.closest("[data-ag],[data-ag-open]");
  if (!t) return;
  if (t.dataset.agOpen) AG.id = t.dataset.agOpen;
  else if (t.dataset.ag === "back") AG.id = null;
  else if (t.dataset.ag === "forget") { AG.id = null; await call("agent_forget").catch(fail); }
  await loadAgents();
});

const TURN_MARK = { depart: "●", arrive: "⚑", straight: "↑", left: "←", right: "→", slight_left: "↖", slight_right: "↗", sharp_left: "↙", sharp_right: "↘", uturn: "↶" };
const M = { saved: mem.get("mapSaved", []), step: null, center: mem.get("mapCenter", null), zoom: mem.get("mapZoom", 12), places: [], stops: [], route: null, profile: "car", how: "roads", query: "", picking: false, busy: false, regions: null, importing: false, data: null, want: null, fetching: 0 };
const TILE = 256;
const world = z => TILE * Math.pow(2, z);
function project(p, z) { const s = Math.sin(Math.max(-85, Math.min(85, p.lat)) * Math.PI / 180); return { x: (p.lon + 180) / 360 * world(z), y: (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * world(z) }; }
function unproject(x, y, z) { const w = world(z), lon = x / w * 360 - 180, n = Math.PI - 2 * Math.PI * y / w; return { lat: 180 / Math.PI * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n))), lon }; }
function km(m) { return m >= 1000 ? (m / 1000).toFixed(m < 10000 ? 1 : 0) + " km" : Math.round(m) + " m"; }
function dur(s) { const h = Math.floor(s / 3600), m = Math.round(s % 3600 / 60); return h ? `${h} h ${m} min` : `${m} min`; }
const MAP_STYLE = {
  light: { bg: "#f2efe9", water: "#aad3df", green: "#d3e8c8", text: "#333", halo: "rgba(255,255,255,.9)", rail: "#9a9a9a", roads: ["#e3955b", "#eab26b", "#f6d58f", "#ffffff", "#ffffff", "#ffffff", "#ffffff", "#c4a58a"], casing: "#c9c2b6" },
  dark: { bg: "#1c1d1f", water: "#1d3243", green: "#1e2a21", text: "#d6d5d4", halo: "rgba(20,20,20,.85)", rail: "#555", roads: ["#a8703f", "#9a7a45", "#7d6c4c", "#4a4a4a", "#444", "#3b3b3b", "#343434", "#4a4136"], casing: "#111" },
};
const ROAD_WIDTH = [4, 3.4, 2.8, 2.4, 2, 1.4, 1, 0.8];
async function loadRegions() {
  try { M.regions = (await call("maps_local_regions")) || []; } catch (e) { M.regions = []; }
  if (!M.center && M.regions.length) { const r = M.regions[0]; M.center = { lat: (r.south + r.north) / 2, lon: (r.west + r.east) / 2 }; M.zoom = 11; }
}
PAGES.maps = {
  async open() { this.paint(); await loadRegions(); if (V.page === "maps") this.paint(); },
  close() { if (M.center) { mem.set("mapCenter", M.center); mem.set("mapZoom", M.zoom); } },
  paint() {
    const r = M.route, regions = M.regions;
    const intro = `<div class="p-card"><h3>Maps that stay on this computer</h3><p>Cascade draws maps, finds places and plans routes from OpenStreetMap data stored on this computer, with no internet connection. Add the map file for your region once:</p><ol style="margin:4px 0 0 18px;padding:0;color:var(--text-2);font-size:13px;line-height:1.7"><li>In your web browser, download the <b>.osm.pbf</b> extract for your country or city from an OpenStreetMap extract provider, for example Geofabrik.</li><li>Choose <b>Add map data</b> and pick the file. Cascade reads it once and keeps a compact copy.</li></ol><div class="p-row"><button class="btn primary" data-mp="import" ${M.importing ? "disabled" : ""}>${ti("tUpload", 15)}${M.importing ? "Reading the map file…" : "Add map data"}</button></div>${M.importing ? `<p class="hint">Large countries take a few minutes. You can keep using Cascade meanwhile.</p>` : ""}</div>`;
    if (regions === null) { pageEl.innerHTML = `<div class="page-in">${head("Maps", "")}<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    if (!regions.length) { pageEl.innerHTML = `<div class="page-in">${head("Maps", "OpenStreetMap on this computer. Nothing is sent anywhere.")}${intro}<p class="hint" style="margin-top:12px">Map data © OpenStreetMap contributors, available under the Open Database License.</p></div>`; return; }
    pageEl.innerHTML = `<div class="page-in" style="max-width:none">${head("Maps", "OpenStreetMap on this computer. Searching, drawing and routing all happen here; nothing is sent anywhere.")}
<div class="map-wrap"><div class="map-side">
<div class="p-row"><input class="p-input" style="flex:1" id="mapQuery" placeholder="Search places and streets" value="${esc(M.query)}"><button class="btn" data-mp="search" ${M.busy ? "disabled" : ""}>${ti("tSearch", 15)}</button></div>
${M.places.length ? `<div class="p-list">${M.places.map((p, i) => `<div class="place" data-mp-place="${i}">${ti("tMapPin", 16)}<div style="flex:1;min-width:0"><div>${esc(p.title)}</div><div class="hint">${esc(p.snippet || "")}</div></div><button class="btn sm" data-mp-save="${i}" title="Save this place">${ti("tStar", 14)}</button><button class="btn sm" data-mp-add="${i}" title="Add as a stop">${ti("tPlus", 14)}</button></div>`).join("")}</div>` : ""}
${M.saved.length ? `<div class="p-sec" style="margin:8px 0 0">Saved places</div><div class="p-list">${M.saved.map((p, i) => `<div class="place" data-mp-goto="${i}">${ti("tStar", 16)}<div style="flex:1;min-width:0"><div>${esc(p.name)}</div></div><button class="btn sm" data-mp-stop="${i}" title="Add as a stop">${ti("tPlus", 14)}</button><button class="icon-btn" data-mp-unsave="${i}" title="Forget this place">${ti("tX", 14)}</button></div>`).join("")}</div>` : ""}
<div class="p-sec" style="margin:8px 0 0">Route</div>
${M.stops.length ? M.stops.map((s, i) => `<div class="stop"><b>${i + 1}</b><span>${esc(s.name)}</span><button class="icon-btn" data-mp-drop="${i}" title="Remove">${ti("tX", 14)}</button></div>`).join("") : `<p class="hint">Add stops from search results, or turn on picking and click the map.</p>`}
<div class="p-row"><button class="btn sm${M.picking ? " primary" : ""}" data-mp="pick">${ti("tMapPin", 14)}${M.picking ? "Picking on the map" : "Pick on the map"}</button>${M.stops.length > 1 ? `<button class="btn sm" data-mp="reverse" title="Swap start and end">⇅ Reverse</button>` : ""}${M.stops.length ? `<button class="btn sm" data-mp="clear">Clear</button>` : ""}</div>
<div class="seg">${[["car", "Car"], ["bike", "Bike"], ["foot", "Walk"]].map(([v, l]) => `<button data-mp-profile="${v}" class="${M.profile === v ? "active" : ""}">${l}</button>`).join("")}</div>
<div class="seg">${[["roads", "Along roads"], ["drawn", "Straight line"]].map(([v, l]) => `<button data-mp-how="${v}" class="${M.how === v ? "active" : ""}">${l}</button>`).join("")}</div>
<div class="p-row"><button class="btn primary" data-mp="route" ${M.stops.length < 2 || M.busy ? "disabled" : ""}>${ti("tRoute", 15)}${M.busy ? "Working…" : "Get route"}</button>${r ? `<button class="btn" data-mp="gpx">${ti("tDownload", 14)}Save GPX</button>` : ""}</div>
${r ? `<div class="p-card"><h3>${km(r.meters)} · ${dur(r.seconds)}</h3><div class="p-meta">${esc(r.source)}</div></div>${r.steps && r.steps.length ? `<div class="p-list" style="max-height:320px;overflow:auto">${r.steps.map((s, i) => `<div class="place${M.step === i ? " active" : ""}" data-mp-step="${i}"><b style="flex:0 0 22px;text-align:center;font-size:16px">${TURN_MARK[s.turn] || "↑"}</b><div style="flex:1;min-width:0"><div>${esc(s.text)}</div>${s.meters ? `<div class="hint">${km(s.meters)}${s.seconds >= 30 ? " · " + dur(s.seconds) : ""}</div>` : ""}</div></div>`).join("")}</div>` : ""}` : ""}
<div class="p-sec" style="margin:8px 0 0">Map data</div>
${regions.map(g => `<div class="stop">${ti("tStack2", 15)}<span title="${g.ways.toLocaleString("en")} map lines, ${g.places.toLocaleString("en")} places">${esc(g.name)}</span><small class="hint">${(g.bytes / 1048576).toFixed(0)} MB</small><button class="icon-btn" data-mp-region="${esc(g.id)}" title="Show">${ti("tMapPin", 14)}</button><button class="icon-btn" data-mp-unregion="${esc(g.id)}" title="Remove">${ti("tTrash", 14)}</button></div>`).join("")}
<div class="p-row"><button class="btn sm" data-mp="import" ${M.importing ? "disabled" : ""}>${ti("tUpload", 14)}${M.importing ? "Reading…" : "Add map data"}</button></div>
</div><div class="map${M.picking ? " picking" : ""}" id="map"><canvas id="mapCanvas"></canvas><svg id="mapOver"></svg><div class="map-zoom"><button data-mp-zoom="1" title="Zoom in">${ti("tPlus", 16)}</button><button data-mp-zoom="-1" title="Zoom out">${ti("minus", 16)}</button></div><span class="map-attr">© OpenStreetMap contributors</span></div></div></div>`;
    hydrate(pageEl);
    drawMap();
  },
};
function viewBox(margin = 0) {
  const box = $("#map");
  if (!box || !M.center) return null;
  const w = box.clientWidth, h = box.clientHeight, c = project(M.center, M.zoom);
  const a = unproject(c.x - w / 2 * (1 + margin), c.y - h / 2 * (1 + margin), M.zoom), b = unproject(c.x + w / 2 * (1 + margin), c.y + h / 2 * (1 + margin), M.zoom);
  return { south: b.lat, west: a.lon, north: a.lat, east: b.lon };
}
let fetchTimer = 0;
function needData() {
  const v = viewBox();
  if (!v) return;
  const d = M.data;
  if (d && d.zoom === M.zoom && v.south >= d.box.south && v.north <= d.box.north && v.west >= d.box.west && v.east <= d.box.east) return;
  clearTimeout(fetchTimer);
  fetchTimer = setTimeout(async () => {
    const box = viewBox(1);
    if (!box) return;
    const mine = ++M.fetching, zoom = M.zoom;
    try {
      const got = await call("maps_local_view", Object.assign({}, box, { zoom }));
      if (mine !== M.fetching) return;
      M.data = { box, zoom, features: got.features, labels: got.labels };
      drawMap(true);
    } catch (e) { if (mine === M.fetching) fail(e); }
  }, 110);
}
function drawBase() {
  const box = $("#map"), cv = $("#mapCanvas");
  if (!box || !cv || !M.center) return;
  const dpr = window.devicePixelRatio || 1, w = box.clientWidth, h = box.clientHeight;
  if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); cv.style.width = w + "px"; cv.style.height = h + "px"; }
  const g = cv.getContext("2d");
  const st = document.documentElement.dataset.cascadeTone === "dark" ? MAP_STYLE.dark : MAP_STYLE.light;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.fillStyle = st.bg; g.fillRect(0, 0, w, h);
  const d = M.data;
  if (!d) return;
  const z = M.zoom, c = project(M.center, z), ox = w / 2 - c.x, oy = h / 2 - c.y, W = world(z);
  const px = (lat, lon) => { const s = Math.sin(lat * Math.PI / 180); return [(lon + 180) / 360 * W + ox, (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * W + oy]; };
  const path = f => { const p = f.points; g.beginPath(); for (let i = 0; i < p.length; i += 2) { const [x, y] = px(p[i], p[i + 1]); if (i) g.lineTo(x, y); else g.moveTo(x, y); } };
  const scale = Math.max(0.5, Math.min(3, (z - 9) / 3));
  g.lineJoin = "round"; g.lineCap = "round";
  for (const f of d.features) {
    if (f.class === "Green" && f.area) { path(f); g.fillStyle = st.green; g.fill(); }
  }
  for (const f of d.features) {
    if (f.class === "Water" && f.area) { path(f); g.fillStyle = st.water; g.fill(); }
    else if (f.class === "Border") { path(f); g.save(); g.setLineDash([4 * scale, 3 * scale]); g.strokeStyle = st.border || "rgba(140,120,160,.75)"; g.lineWidth = 1; g.stroke(); g.restore(); }
    else if (f.class === "River" || f.class === "Coast" || (f.class === "Water" && !f.area)) { path(f); g.strokeStyle = st.water; g.lineWidth = f.class === "River" ? 1.6 * scale : 1.2; g.stroke(); }
  }
  for (const f of d.features) {
    if (f.class === "Rail") { path(f); g.setLineDash([4, 3]); g.strokeStyle = st.rail; g.lineWidth = 1; g.stroke(); g.setLineDash([]); }
  }
  const order = ["Path", "Service", "Minor", "Tertiary", "Secondary", "Primary", "Trunk", "Motorway"];
  const ROADS = { Motorway: 0, Trunk: 1, Primary: 2, Secondary: 3, Tertiary: 4, Minor: 5, Service: 6, Path: 7 };
  for (const cls of order) {
    const k = ROADS[cls], width = ROAD_WIDTH[k] * scale;
    if (cls !== "Path" && z >= 13) {
      g.strokeStyle = st.casing; g.lineWidth = width + 1.4;
      for (const f of d.features) if (f.class === cls) { path(f); g.stroke(); }
    }
    g.strokeStyle = st.roads[k]; g.lineWidth = width;
    if (cls === "Path") g.setLineDash([3, 3]);
    for (const f of d.features) if (f.class === cls) { path(f); g.stroke(); }
    g.setLineDash([]);
  }
  g.font = `500 ${z >= 14 ? 12 : 13}px ${getComputedStyle(document.body).fontFamily}`;
  g.textAlign = "center"; g.textBaseline = "middle";
  const taken = [];
  for (const l of d.labels) {
    const [x, y] = px(l.lat, l.lon);
    if (x < 0 || y < 0 || x > w || y > h) continue;
    const size = l.rank <= 1 ? 15 : l.rank <= 2 ? 13.5 : l.rank <= 4 ? 12.5 : 11.5;
    g.font = `${l.rank <= 2 ? 600 : 500} ${size}px ${getComputedStyle(document.body).fontFamily}`;
    const tw = g.measureText(l.name).width, box2 = [x - tw / 2 - 3, y - size / 2 - 2, x + tw / 2 + 3, y + size / 2 + 2];
    if (taken.some(t => !(box2[2] < t[0] || box2[0] > t[2] || box2[3] < t[1] || box2[1] > t[3]))) continue;
    taken.push(box2);
    g.lineWidth = 3; g.strokeStyle = st.halo; g.strokeText(l.name, x, y);
    g.fillStyle = st.text; g.fillText(l.name, x, y);
  }
}
function drawOverlay() {
  const box = $("#map"), svg = $("#mapOver");
  if (!box || !svg || !M.center) return;
  const w = box.clientWidth, h = box.clientHeight, z = M.zoom, c = project(M.center, z);
  const at = p => { const q = project(p, z); return [q.x - c.x + w / 2, q.y - c.y + h / 2]; };
  let s = "";
  if (M.route && M.route.points && M.route.points.length > 1) {
    const pts = M.route.points.map(p => at(p).map(v => v.toFixed(1)).join(",")).join(" ");
    s += `<polyline points="${pts}" fill="none" stroke="#000" stroke-opacity=".35" stroke-width="8" stroke-linejoin="round" stroke-linecap="round"/><polyline points="${pts}" fill="none" stroke="var(--accent)" stroke-width="5" stroke-linejoin="round" stroke-linecap="round"/>`;
  }
  M.places.forEach(p => { const [x, y] = at(p); s += `<circle cx="${x}" cy="${y}" r="5" fill="var(--panel)" stroke="var(--accent)" stroke-width="2.5"/>`; });
  M.saved.forEach(p => { const [x, y] = at(p); s += `<text x="${x}" y="${y + 5}" text-anchor="middle" font-size="15" fill="var(--amber, #e0a100)" stroke="#111" stroke-opacity=".5" stroke-width=".6">★</text>`; });
  M.stops.forEach((p, i) => { const [x, y] = at(p); s += `<circle cx="${x}" cy="${y}" r="11" fill="var(--accent)" stroke="#111" stroke-opacity=".4"/><text x="${x}" y="${y + 4}" text-anchor="middle" font-size="11" font-weight="700" fill="#111">${i + 1}</text>`; });
  const st = M.route && M.route.steps && M.step != null ? M.route.steps[M.step] : null;
  if (st) { const [x, y] = at(st); s += `<circle cx="${x}" cy="${y}" r="9" fill="none" stroke="var(--accent)" stroke-width="3"/><circle cx="${x}" cy="${y}" r="3" fill="var(--accent)"/>`; }
  const perPixel = 156543.034 * Math.cos(M.center.lat * Math.PI / 180) / Math.pow(2, z);
  const nice = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000, 100000, 200000, 500000].filter(m => m / perPixel <= 110).pop() || 1;
  const bar = nice / perPixel;
  s += `<g transform="translate(12 ${h - 16})"><rect x="-4" y="-16" width="${bar + 8}" height="22" rx="4" fill="var(--panel)" fill-opacity=".8"/><path d="M0 0v-5M0 0h${bar.toFixed(1)}v-5" fill="none" stroke="var(--text)" stroke-width="1.5"/><text x="${(bar / 2).toFixed(1)}" y="-5" text-anchor="middle" font-size="10" fill="var(--text)">${km(nice)}</text></g>`;
  svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
  svg.innerHTML = s;
}
function drawMap(fromFetch) { drawBase(); drawOverlay(); if (!fromFetch) needData(); }
function fit(points) {
  if (!points.length) return;
  const box = $("#map"); if (!box) return;
  if (points.length === 1) { M.center = { lat: points[0].lat, lon: points[0].lon }; M.zoom = Math.max(M.zoom, 15); return; }
  const lat = points.map(p => p.lat), lon = points.map(p => p.lon);
  const a = { lat: Math.max(...lat), lon: Math.min(...lon) }, b = { lat: Math.min(...lat), lon: Math.max(...lon) };
  let z = 18;
  while (z > 2) { const pa = project(a, z), pb = project(b, z); if (pb.x - pa.x < box.clientWidth - 80 && pb.y - pa.y < box.clientHeight - 80) break; z--; }
  M.zoom = z;
  M.center = unproject((project(a, z).x + project(b, z).x) / 2, (project(a, z).y + project(b, z).y) / 2, z);
}
let drag = null;
pageEl.addEventListener("pointerdown", e => {
  if (V.page !== "maps" || !M.center) return;
  const box = e.target.closest("#map");
  if (!box || e.target.closest(".map-zoom")) return;
  drag = { x: e.clientX, y: e.clientY, c: project(M.center, M.zoom), moved: false, box };
  box.setPointerCapture(e.pointerId);
});
pageEl.addEventListener("pointermove", e => {
  if (!drag) return;
  const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
  if (!drag.moved && Math.hypot(dx, dy) < 4) return;
  drag.moved = true; drag.box.classList.add("grabbing");
  M.center = unproject(drag.c.x - dx, drag.c.y - dy, M.zoom);
  drawMap();
});
pageEl.addEventListener("pointerup", e => {
  if (!drag) return;
  const d = drag; drag = null; d.box.classList.remove("grabbing");
  if (!d.moved && M.picking) {
    const r = d.box.getBoundingClientRect(), c = project(M.center, M.zoom);
    const p = unproject(c.x + (e.clientX - r.left) - r.width / 2, c.y + (e.clientY - r.top) - r.height / 2, M.zoom);
    M.stops.push({ lat: +p.lat.toFixed(6), lon: +p.lon.toFixed(6), name: `${p.lat.toFixed(4)}, ${p.lon.toFixed(4)}` });
    M.route = null; repaintPage();
  }
});
pageEl.addEventListener("wheel", e => {
  if (V.page !== "maps" || !M.center) return;
  const box = e.target.closest("#map");
  if (!box) return;
  e.preventDefault();
  zoomAt(e.deltaY < 0 ? 1 : -1, e.clientX, e.clientY, box);
}, { passive: false });
function zoomAt(step, cx, cy, box) {
  const z = Math.min(19, Math.max(3, M.zoom + step));
  if (z === M.zoom || !box) return;
  const r = box.getBoundingClientRect(), c = project(M.center, M.zoom);
  const ox = (cx ?? r.left + r.width / 2) - r.left - r.width / 2, oy = (cy ?? r.top + r.height / 2) - r.top - r.height / 2;
  const f = unproject(c.x + ox, c.y + oy, M.zoom), nf = project(f, z);
  M.zoom = z;
  M.center = unproject(nf.x - ox, nf.y - oy, z);
  drawMap();
}
async function mapSearch() {
  const q = (($("#mapQuery") || {}).value || "").trim();
  if (!q) return;
  M.query = q; M.busy = true; repaintPage();
  try {
    const found = (await call("maps_local_places", { query: q })) || [];
    M.places = found.filter(p => p.extra && isFinite(p.extra.lat)).map(p => ({ title: p.title, snippet: p.snippet, lat: p.extra.lat, lon: p.extra.lon }));
    if (!M.places.length) toast("Nothing by that name in your map data");
    M.busy = false; repaintPage(); fit(M.places.slice(0, 1)); drawMap();
  } catch (e) { fail(e); M.busy = false; repaintPage(); }
}
pageEl.addEventListener("keydown", e => { if (V.page === "maps" && e.target.id === "mapQuery" && e.key === "Enter") mapSearch(); });
document.addEventListener("keydown", e => {
  if (V.page !== "maps" || !M.center || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName) || e.ctrlKey || e.metaKey) return;
  const box = $("#map");
  if (e.key === "+" || e.key === "=") { zoomAt(1, null, null, box); e.preventDefault(); }
  else if (e.key === "-") { zoomAt(-1, null, null, box); e.preventDefault(); }
  else if (e.key.startsWith("Arrow")) {
    const c = project(M.center, M.zoom), k = 80;
    const dx = e.key === "ArrowLeft" ? -k : e.key === "ArrowRight" ? k : 0, dy = e.key === "ArrowUp" ? -k : e.key === "ArrowDown" ? k : 0;
    M.center = unproject(c.x + dx, c.y + dy, M.zoom); drawMap(); e.preventDefault();
  }
});
pageEl.addEventListener("click", async e => {
  if (V.page !== "maps") return;
  const t = e.target.closest("[data-mp],[data-mp-place],[data-mp-add],[data-mp-save],[data-mp-goto],[data-mp-stop],[data-mp-unsave],[data-mp-step],[data-mp-drop],[data-mp-profile],[data-mp-how],[data-mp-zoom],[data-mp-region],[data-mp-unregion]");
  if (!t) return;
  const d = t.dataset;
  if (d.mpZoom) { zoomAt(+d.mpZoom, null, null, $("#map")); return; }
  if (d.mpAdd !== undefined) { e.stopPropagation(); const p = M.places[+d.mpAdd]; M.stops.push({ lat: p.lat, lon: p.lon, name: p.title.split(",")[0] }); M.route = null; }
  else if (d.mpPlace !== undefined) { const p = M.places[+d.mpPlace]; fit([p]); drawMap(); return; }
  else if (d.mpSave !== undefined) { e.stopPropagation(); const p = M.places[+d.mpSave]; if (!M.saved.some(x => x.lat === p.lat && x.lon === p.lon)) { M.saved.push({ lat: p.lat, lon: p.lon, name: p.title.split(",")[0] }); mem.set("mapSaved", M.saved); toast("Saved"); } }
  else if (d.mpGoto !== undefined) { const p = M.saved[+d.mpGoto]; fit([p]); drawMap(); return; }
  else if (d.mpStop !== undefined) { e.stopPropagation(); const p = M.saved[+d.mpStop]; M.stops.push({ lat: p.lat, lon: p.lon, name: p.name }); M.route = null; }
  else if (d.mpUnsave !== undefined) { e.stopPropagation(); M.saved.splice(+d.mpUnsave, 1); mem.set("mapSaved", M.saved); }
  else if (d.mpStep !== undefined) { const s = M.route.steps[+d.mpStep]; M.step = +d.mpStep; M.center = { lat: s.lat, lon: s.lon }; M.zoom = Math.max(M.zoom, 17); repaintPage(); return; }
  else if (d.mpDrop !== undefined) { M.stops.splice(+d.mpDrop, 1); M.route = null; }
  else if (d.mpProfile) { M.profile = d.mpProfile; M.route = null; }
  else if (d.mpHow) { M.how = d.mpHow; M.route = null; }
  else if (d.mpRegion) { const g = M.regions.find(x => x.id === d.mpRegion); if (g) { fit([{ lat: g.north, lon: g.west }, { lat: g.south, lon: g.east }]); drawMap(); } return; }
  else if (d.mpUnregion) { if (!confirm("Remove this map data from Cascade? The file you imported is not touched.")) return; try { await call("maps_local_remove", { id: d.mpUnregion }); M.data = null; await loadRegions(); } catch (err) { fail(err); } }
  else if (d.mp === "search") { mapSearch(); return; }
  else if (d.mp === "import") {
    M.importing = true; repaintPage();
    try { const g = await call("maps_local_import"); if (g) { toast(`${g.name}: ${g.places.toLocaleString("en")} places ready`); M.data = null; M.center = null; await loadRegions(); } }
    catch (err) { fail(err); }
    M.importing = false;
  }
  else if (d.mp === "pick") M.picking = !M.picking;
  else if (d.mp === "clear") { M.stops = []; M.route = null; M.step = null; }
  else if (d.mp === "reverse") { M.stops.reverse(); M.route = null; M.step = null; }
  else if (d.mp === "route") {
    M.busy = true; repaintPage();
    const points = M.stops.map(s => ({ lat: s.lat, lon: s.lon }));
    M.step = null;
    try { M.route = M.how === "drawn" ? await call("maps_route", { points, profile: M.profile, how: "drawn" }) : await call("maps_local_route", { points, profile: M.profile }); M.busy = false; repaintPage(); fit(M.route.points); drawMap(); return; }
    catch (err) { fail(err); }
    M.busy = false;
  } else if (d.mp === "gpx") {
    try {
      const all = M.route.points, step = Math.ceil(all.length / 4900);
      const points = all.filter((_, i) => i % step === 0 || i === all.length - 1);
      const text = await call("maps_gpx", { points, profile: M.profile, name: M.stops.map(s => s.name).join(" to ").slice(0, 80) || "Route" });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([text], { type: "application/gpx+xml" }));
      a.download = "route.gpx"; document.body.appendChild(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    } catch (err) { fail(err); }
    return;
  }
  repaintPage();
});
addEventListener("resize", () => { if (V.page === "maps") drawMap(); });

const NB = { list: [], current: null, answer: null, asking: false, working: "", question: "", audio: null, adding: null };
const OUTPUTS = [["summary", "Summary"], ["study_guide", "Study guide"], ["faq", "FAQ"], ["timeline", "Timeline"], ["briefing", "Briefing"], ["mind_map", "Mind map"]];
async function loadNotebooks() { try { NB.list = (await call("notebooks_list")) || []; } catch (e) { NB.list = []; } paintNotebooks(); }
// Notebooks live on their own page (from Apps) instead of a sidebar section, so the sidebar keeps to sessions;
// their notes and plans also go to Studio's Notes and Whiteboard.
PAGES.notebooks = {
  async open() { this.paint(); await loadNotebooks(); if (V.page === "notebooks") this.paint(); },
  paint() {
    pageEl.innerHTML = `<div class="page-in">${head("Notebooks", "Collections of your own sources (text, web pages, chats, workspace files). Answers come only from the sources you turn on.", `<button class="btn primary" data-nb-new>${ti("tPlus", 14)}New notebook</button>`)}
${NB.list.length ? `<div class="p-list">${NB.list.map(n => `<button class="p-card sb-row" data-nb="${esc(n.id)}" style="text-align:left">${ti("tNotebook", 16)}<span>${esc(n.title)}</span></button>`).join("")}</div>` : `<div class="p-empty">No notebooks yet.</div>`}</div>`;
    hydrate(pageEl);
  },
};
pageEl.addEventListener("click", e => {
  if (V.page !== "notebooks") return;
  if (e.target.closest("[data-nb-new]")) { newNotebook(); return; }
  const nb = e.target.closest("[data-nb]");
  if (nb) openPage("notebook", nb.dataset.nb);
});
function paintNotebooks() {
  const box = $("#sbNotebooks");
  if (!box) return;
  box.innerHTML = NB.list.length ? NB.list.map(n => `<button class="sb-row" data-nb="${esc(n.id)}">${ti("tNotebook", 16)}<span>${esc(n.title)}</span></button>`).join("") : `<div class="sb-empty">No notebooks</div>`;
  paintNav();
}
async function newNotebook() {
  try { const n = await call("notebook_create", { title: "Untitled notebook" }); await loadNotebooks(); openPage("notebook", n.id); }
  catch (e) { fail(e); }
}
PAGES.notebook = {
  async open(id) { NB.current = null; NB.answer = null; NB.audio = null; NB.adding = null; this.paint(); try { NB.current = await call("notebook_get", { id }); } catch (e) { fail(e); closePage(); return; } if (V.page === "notebook") this.paint(); },
  paint() {
    const n = NB.current;
    if (!n) { pageEl.innerHTML = `<div class="page-in"><div class="skel" aria-label="Loading"><i></i><i></i><i></i></div></div>`; return; }
    const on = n.sources.filter(s => s.enabled).length;
    pageEl.innerHTML = `<div class="page-in"><div class="page-head"><div class="grow"><input class="p-input" id="nbTitle" style="font-size:22px;height:46px;width:100%;background:transparent;border-color:transparent;padding:0" value="${esc(n.title)}"><p class="lede">${n.sources.length} source${n.sources.length === 1 ? "" : "s"}, ${on} in use. Answers come only from the sources you turn on.</p></div><button class="btn" data-nb-act="delete">${ti("tTrash", 15)}Delete</button></div>
<div class="p-sec">Sources</div>
<div class="p-list">${n.sources.map(s => `<div class="nb-src">${ti(s.kind === "web" ? "tWorld" : s.kind === "chat" ? "tMessage" : "tFile", 16)}<span title="${esc(s.origin)}">${esc(s.title)}</span><small class="hint">${Math.round(s.chars / 1000)}k chars</small><button class="p-switch${s.enabled ? " on" : ""}" data-nb-src="${esc(s.id)}" title="Use this source"><i></i></button><button class="icon-btn" data-nb-rm="${esc(s.id)}" title="Remove">${ti("tX", 14)}</button></div>`).join("") || `<div class="p-empty">Add sources to start: paste text, a web page, a chat or a document from your workspace.</div>`}</div>
<div class="p-row" style="margin-top:10px"><button class="btn sm" data-nb-add="text">${ti("tPlus", 14)}Text</button><button class="btn sm" data-nb-add="web">${ti("tWorld", 14)}Web page</button><button class="btn sm" data-nb-add="chat">${ti("tMessage", 14)}Chat</button><button class="btn sm" data-nb-add="document">${ti("tFile", 14)}Workspace file</button></div>
${NB.adding ? addForm(NB.adding) : ""}
<div class="p-sec">Ask your sources</div>
<div class="p-row"><input class="p-input" style="flex:1" id="nbQuestion" placeholder="Ask a question about these sources" value="${esc(NB.question)}"><button class="btn primary" data-nb-act="ask" ${NB.asking || !on ? "disabled" : ""}>${NB.asking ? "Thinking…" : "Ask"}</button></div>
${NB.answer ? `<div class="p-card" style="margin-top:10px"><div class="nb-answer">${fmt(NB.answer.text)}</div>${NB.answer.citations.length ? `<div class="p-list">${NB.answer.citations.map(c => `<div class="hint"><b>[${c.number}]</b> ${esc(c.title)}: ${esc(c.excerpt.slice(0, 200))}</div>`).join("")}</div>` : ""}<div class="p-actions"><button class="btn sm" data-nb-act="saveAnswer">Save as note</button></div></div>` : ""}
<div class="p-sec">Make from sources</div>
<div class="p-row">${OUTPUTS.map(([v, l]) => `<button class="btn sm" data-nb-gen="${v}" ${NB.working || !on ? "disabled" : ""}>${NB.working === v ? "Writing…" : l}</button>`).join("")}<button class="btn sm" data-nb-act="audio" ${NB.working || !on ? "disabled" : ""}>${ti("music", 14)}${NB.working === "audio" ? "Recording…" : "Audio overview"}</button></div>
${NB.audio ? `<div style="margin-top:10px">${NB.audio.map(a => `<audio controls src="data:${esc(a.media_type)};base64,${a.data}" style="width:100%"></audio>`).join("")}</div>` : ""}
<div class="p-sec">Notes</div>
${n.notes.length ? `<div class="p-list">${n.notes.slice().reverse().map(x => `<article class="p-card"><div class="p-row"><h3 style="flex:1">${esc(x.title)}</h3><span class="hint">${ago2(x.created)}</span><button class="icon-btn" data-nb-note-rm="${esc(x.id)}" title="Delete note">${ti("tTrash", 14)}</button></div><div class="bubble" style="padding:0;background:none;border:0;box-shadow:none">${fmt(x.text)}</div></article>`).join("")}</div>` : `<p class="hint">Generated notes and saved answers appear here.</p>`}
</div>`;
    hydrate(pageEl);
  },
};
function addForm(kind) {
  if (kind === "text") return `<div class="p-card" style="margin-top:10px"><input class="p-input" id="nbAddTitle" placeholder="Title"><textarea class="p-input" id="nbAddText" rows="5" placeholder="Paste the text"></textarea><div class="p-row"><button class="btn primary" data-nb-act="addGo">Add</button><button class="btn" data-nb-act="addCancel">Cancel</button></div></div>`;
  if (kind === "web") return `<div class="p-card" style="margin-top:10px"><input class="p-input" id="nbAddUrl" placeholder="https://"><p class="hint">Cascade reads the page once through your network rules and keeps the text in this notebook.</p><div class="p-row"><button class="btn primary" data-nb-act="addGo">Add</button><button class="btn" data-nb-act="addCancel">Cancel</button></div></div>`;
  if (kind === "chat") return `<div class="p-card" style="margin-top:10px"><select class="p-input" id="nbAddChat">${S.convs.filter(c => c.persisted !== false).map(c => `<option value="${esc(c.id)}">${esc(c.title)}</option>`).join("")}</select><div class="p-row"><button class="btn primary" data-nb-act="addGo">Add</button><button class="btn" data-nb-act="addCancel">Cancel</button></div></div>`;
  return `<div class="p-card" style="margin-top:10px"><input class="p-input" id="nbAddPath" placeholder="Path inside your workspace, for example docs/report.pdf"><div class="p-row"><button class="btn primary" data-nb-act="addGo">Add</button><button class="btn" data-nb-act="addCancel">Cancel</button></div></div>`;
}
let nbTitleTimer = 0;
pageEl.addEventListener("input", e => {
  if (V.page !== "notebook" || !NB.current) return;
  if (e.target.id === "nbQuestion") NB.question = e.target.value;
  if (e.target.id === "nbTitle") {
    clearTimeout(nbTitleTimer);
    const title = e.target.value.trim(), id = NB.current.id;
    nbTitleTimer = setTimeout(async () => { if (!title) return; try { NB.current = await call("notebook_rename", { id, title }); loadNotebooks(); } catch (err) { fail(err); } }, 500);
  }
});
pageEl.addEventListener("keydown", e => { if (V.page === "notebook" && e.target.id === "nbQuestion" && e.key === "Enter") { const b = $('[data-nb-act="ask"]', pageEl); if (b && !b.disabled) b.click(); } });
pageEl.addEventListener("click", async e => {
  if (V.page !== "notebook" || !NB.current) return;
  const t = e.target.closest("[data-nb-act],[data-nb-add],[data-nb-src],[data-nb-rm],[data-nb-gen],[data-nb-note-rm]");
  if (!t) return;
  const d = t.dataset, id = NB.current.id, model = S.model || null;
  try {
    if (d.nbAdd) NB.adding = NB.adding === d.nbAdd ? null : d.nbAdd;
    else if (d.nbAct === "addCancel") NB.adding = null;
    else if (d.nbAct === "addGo") {
      const k = NB.adding;
      if (k === "text") { const text = $("#nbAddText").value; if (!text.trim()) return toast("Paste some text first"); await call("notebook_add_text", { id, title: $("#nbAddTitle").value.trim() || "Pasted text", text }); }
      if (k === "web") { const url = $("#nbAddUrl").value.trim(); if (!url) return; t.disabled = true; await call("notebook_add_web", { id, url }); }
      if (k === "chat") await call("notebook_add_chat", { id, session: $("#nbAddChat").value });
      if (k === "document") await call("notebook_add_document", { id, path: $("#nbAddPath").value.trim() });
      NB.adding = null;
      NB.current = await call("notebook_get", { id });
    }
    else if (d.nbSrc) { const s = NB.current.sources.find(x => x.id === d.nbSrc); NB.current = await call("notebook_source", { id, source: s.id, enabled: !s.enabled, remove: false }); }
    else if (d.nbRm) { NB.current = await call("notebook_source", { id, source: d.nbRm, enabled: null, remove: true }); }
    else if (d.nbAct === "ask") {
      if (!NB.question.trim()) return;
      NB.asking = true; repaintPage();
      try { NB.answer = await call("notebook_ask", { id, question: NB.question, model }); } finally { NB.asking = false; }
    }
    else if (d.nbAct === "saveAnswer" && NB.answer) { NB.current = await call("notebook_note", { id, title: NB.question.slice(0, 80) || "Answer", text: NB.answer.text, remove: null }); }
    else if (d.nbGen) { NB.working = d.nbGen; repaintPage(); try { await call("notebook_generate", { id, output: d.nbGen, model }); NB.current = await call("notebook_get", { id }); } finally { NB.working = ""; } }
    else if (d.nbAct === "audio") { NB.working = "audio"; repaintPage(); try { const o = await call("notebook_audio", { id, model }); NB.audio = o.audio; NB.current = await call("notebook_get", { id }); } finally { NB.working = ""; } }
    else if (d.nbNoteRm) { NB.current = await call("notebook_note", { id, title: null, text: null, remove: d.nbNoteRm }); }
    else if (d.nbAct === "delete") { if (!confirm("Delete this notebook and its sources?")) return; await call("notebook_delete", { id }); closePage(); await loadNotebooks(); return; }
  } catch (err) { fail(err); }
  if (V.page === "notebook") repaintPage();
});

const EX = { access: {}, summary: {}, summarizing: "" };
const VERTICAL_NAME = { finance: "Finance", health: "Health", academic: "Academic", patents: "Patents" };
async function gate(vertical) {
  try { EX.access[vertical] = await call("explore_access", { vertical }); } catch (e) { EX.access[vertical] = { hosts: [], blocked: [] }; }
  return !(EX.access[vertical].blocked || []).length;
}
function gateHtml(vertical) {
  const a = EX.access[vertical] || { blocked: [] };
  return `<div class="p-card" style="max-width:640px"><h3>${VERTICAL_NAME[vertical]} needs a few sites</h3><p>Cascade's network rules do not allow these sources yet. Cascade only contacts them when you open this page or search on it, and sends only your search words.</p><div class="p-list">${(a.blocked || []).map(h => `<div class="stop">${ti("tWorld", 15)}<span>${esc(h)}</span></div>`).join("")}</div><div class="p-row"><button class="btn primary" data-ex-allow="${vertical}">Allow these sites</button><button class="btn" data-ex-settings>Network settings</button></div></div>`;
}
function answerHtml(key) {
  const s = EX.summary[key];
  if (!s) return `<div class="p-row" style="margin:0 0 14px"><button class="btn" data-ex-sum="${key}" ${EX.summarizing ? "disabled" : ""}>${ti("tSparkles", 15)}${EX.summarizing === key ? "Summarizing…" : "Summarize with Cascade"}</button><span class="hint">Your chosen model reads the results below and answers with citations.</span></div>`;
  return `<div class="p-card" style="margin:0 0 16px"><div class="p-meta">${ti("tSparkles", 14)}<span>Answer from these results</span></div><div class="nb-answer">${fmt(s)}</div></div>`;
}
async function summarize(key, question, sources) {
  EX.summarizing = key; repaintPage();
  const space = key.split(":")[0];
  try { EX.summary[key] = await call("explore_overview", { question, sources: sources.slice(0, 10), model: S.model || null, space: Object.values(SPACE_OF).includes(space) ? space : null }); }
  catch (e) { fail(e); }
  finally { EX.summarizing = ""; repaintPage(); }
}
const nf = (v, d = 2) => v == null || !isFinite(v) ? "–" : Number(v).toLocaleString("en", { minimumFractionDigits: d, maximumFractionDigits: d });
const big = v => v == null || !isFinite(v) ? "–" : v >= 1e12 ? (v / 1e12).toFixed(2) + "T" : v >= 1e9 ? (v / 1e9).toFixed(2) + "B" : v >= 1e6 ? (v / 1e6).toFixed(2) + "M" : v >= 1e3 ? (v / 1e3).toFixed(1) + "K" : String(Math.round(v));
const pct = v => `${v >= 0 ? "+" : ""}${nf(v)}%`;
const tone = v => v >= 0 ? "var(--green)" : "var(--red)";
function spark(values, w = 96, h = 30, up = true) {
  if (!values || values.length < 2) return `<svg width="${w}" height="${h}"></svg>`;
  const min = Math.min(...values), max = Math.max(...values), span = max - min || 1;
  const pts = values.map((v, i) => `${(i / (values.length - 1) * w).toFixed(1)},${(h - 2 - (v - min) / span * (h - 4)).toFixed(1)}`).join(" ");
  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true"><polyline points="${pts}" fill="none" stroke="${up ? "var(--green)" : "var(--red)"}" stroke-width="1.5" stroke-linejoin="round"/></svg>`;
}
function bigChart(q) {
  const w = 760, h = 260, v = q.closes;
  if (!v || v.length < 2) return `<div class="p-empty">No chart data for this range.</div>`;
  const min = Math.min(...v, q.previous), max = Math.max(...v, q.previous), span = max - min || 1;
  const x = i => i / (v.length - 1) * w, y = val => h - 18 - (val - min) / span * (h - 36);
  const line = v.map((val, i) => `${x(i).toFixed(1)},${y(val).toFixed(1)}`).join(" ");
  const up = v[v.length - 1] >= q.previous, color = up ? "var(--green)" : "var(--red)";
  return `<div style="position:relative"><svg id="fxChart" viewBox="0 0 ${w} ${h}" style="width:100%;height:auto;display:block" preserveAspectRatio="none"><defs><linearGradient id="fxFill" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="${up ? "#3aa76d" : "#d05656"}" stop-opacity=".22"/><stop offset="1" stop-color="${up ? "#3aa76d" : "#d05656"}" stop-opacity="0"/></linearGradient></defs><line x1="0" x2="${w}" y1="${y(q.previous)}" y2="${y(q.previous)}" stroke="var(--line)" stroke-dasharray="3 4"/><polygon points="0,${h} ${line} ${w},${h}" fill="url(#fxFill)"/><polyline points="${line}" fill="none" stroke="${color}" stroke-width="2" vector-effect="non-scaling-stroke"/><line id="fxCross" x1="0" x2="0" y1="0" y2="${h}" stroke="var(--text-3)" stroke-width="1" vector-effect="non-scaling-stroke" visibility="hidden"/></svg><div id="fxTip" class="hint" style="position:absolute;top:4px;left:8px"></div></div>`;
}

const F = { markets: null, watch: [], watchQuotes: {}, symbol: null, range: "1d", quote: null, tickers: [], query: "", base: "USD", news: null, loading: false, error: "" };
const RANGES = [["1d", "1D"], ["5d", "5D"], ["1mo", "1M"], ["6mo", "6M"], ["ytd", "YTD"], ["1y", "1Y"], ["5y", "5Y"], ["max", "MAX"]];
const FX_SHOW = ["EUR", "USD", "GBP", "JPY", "TRY", "CHF", "CNY", "CAD", "AUD", "INR"];
PAGES.finance = {
  async open(symbol) {
    F.error = "";
    if (!(await gate("finance"))) { this.paint(); return; }
    if (symbol) { openQuote(symbol); return; }
    F.symbol = null; F.quote = null;
    this.paint();
    if (!F.markets) loadMarkets();
    loadWatch();
  },
  paint() {
    if ((EX.access.finance || {}).blocked && EX.access.finance.blocked.length) { pageEl.innerHTML = `<div class="page-in">${head("Finance", "")}${gateHtml("finance")}</div>`; return; }
    const search = `<div style="position:relative;flex:1;max-width:420px"><input class="p-input" style="width:100%" id="fxQuery" placeholder="Search stocks, ETFs, crypto, currencies" value="${esc(F.query)}" autocomplete="off">${F.tickers.length ? `<div class="apps-pop" style="position:absolute;top:44px;left:0;right:0;width:auto">${F.tickers.map(t => `<button data-fx-open="${esc(t.symbol)}"><span class="ico" style="font-size:11px;font-weight:600">${esc(t.symbol.slice(0, 5))}</span><span><b>${esc(t.name || t.symbol)}</b><small>${esc(t.symbol)} · ${esc(t.exchange)} · ${esc(t.kind)}</small></span></button>`).join("")}</div>` : ""}</div>`;
    if (F.symbol) { pageEl.innerHTML = `<div class="page-in">${head("Finance", "", `<button class="btn" data-fx-back>${ti("tArrowLeft", 15)}Markets</button>`)}<div class="p-row" style="margin-bottom:16px">${search}</div>${quoteHtml()}</div>`; bindChart(); return; }
    const m = F.markets;
    const indices = m ? `<div class="p-cards" style="grid-template-columns:repeat(auto-fill,minmax(200px,1fr))">${m.indices.map(q => `<article class="p-card click" data-fx-open="${esc(q.symbol)}" style="gap:4px"><div class="p-meta">${esc(q.name)}</div><div class="p-row" style="justify-content:space-between;align-items:flex-end"><div><div style="font-size:17px;font-weight:500">${nf(q.price)}</div><div style="color:${tone(q.percent)};font-size:12.5px">${pct(q.percent)}</div></div>${spark(q.closes, 90, 32, q.percent >= 0)}</div></article>`).join("")}</div>` : `<div class="p-empty">${F.loading ? "Loading markets…" : F.error ? esc(F.error) : ""}</div>`;
    const watch = F.watch.map(s => { const q = F.watchQuotes[s]; return `<div class="hub-row" data-fx-open="${esc(s)}" style="padding:10px 12px;border-radius:12px"><span style="flex:0 0 84px;font-weight:500">${esc(s)}</span><span class="hint" style="flex:1">${q ? esc(q.name) : ""}</span>${q ? spark(q.closes, 70, 24, q.percent >= 0) : ""}<span style="flex:0 0 90px;text-align:right">${q ? nf(q.price) : "…"}</span><span style="flex:0 0 72px;text-align:right;color:${q ? tone(q.percent) : "inherit"}">${q ? pct(q.percent) : ""}</span></div>`; }).join("");
    const coins = m && m.coins.length ? m.coins.map(c => `<div class="hub-row" data-fx-open="${esc(c.symbol)}-USD" style="padding:9px 12px;border-radius:12px"><span style="flex:0 0 56px;font-weight:500">${esc(c.symbol)}</span><span class="hint" style="flex:1">${esc(c.name)}</span><span style="flex:0 0 96px;text-align:right">$${nf(c.price, c.price < 1 ? 4 : 2)}</span><span style="flex:0 0 72px;text-align:right;color:${tone(c.percent)}">${pct(c.percent)}</span></div>`).join("") : "";
    const rates = m && m.rates.length ? m.rates.filter(([k]) => FX_SHOW.includes(k)).map(([k, v]) => `<div class="hub-row" data-fx-open="${esc(F.base + k)}=X" style="padding:9px 12px;border-radius:12px"><span style="flex:1">${esc(F.base)} → ${esc(k)}</span><span>${nf(v, 4)}</span></div>`).join("") : "";
    pageEl.innerHTML = `<div class="page-in">${head("Finance", "Markets, your watchlist, crypto and currencies. Prices can be delayed. This is information, not investment advice.", `<button class="btn" data-fx-refresh>${ti("tRefresh", 15)}Refresh</button>`)}
<div class="p-row" style="margin-bottom:18px">${search}</div>
${indices}
<div style="display:grid;grid-template-columns:minmax(0,1.3fr) minmax(0,1fr);gap:18px;margin-top:22px">
<div><div class="p-sec" style="margin-top:0">Watchlist</div><div class="p-card" style="padding:6px">${watch || `<p class="hint" style="padding:10px">Search for a symbol and add it.</p>`}</div></div>
<div><div class="p-sec" style="margin-top:0">Crypto</div><div class="p-card" style="padding:6px">${coins || `<p class="hint" style="padding:10px">${F.loading ? "Loading…" : "Not available"}</p>`}</div>
<div class="p-sec">Currencies <span class="seg" style="margin-left:8px">${["USD", "EUR", "TRY", "GBP"].map(b => `<button data-fx-base="${b}" class="${F.base === b ? "active" : ""}">${b}</button>`).join("")}</span></div><div class="p-card" style="padding:6px">${rates || `<p class="hint" style="padding:10px">${F.loading ? "Loading…" : "Not available"}</p>`}</div>${m && m.rates_date ? `<p class="hint">European Central Bank rates for ${esc(m.rates_date)}.</p>` : ""}</div>
</div>${m && m.errors.length ? `<p class="hint">Some sources did not answer: ${esc(m.errors.join("; "))}</p>` : ""}</div>`;
  },
};
function quoteHtml() {
  const q = F.quote;
  if (!q) return `<div class="p-empty">${F.error ? esc(F.error) : "Loading…"}</div>`;
  const inWatch = F.watch.includes(q.symbol);
  const stat = (k, v) => `<div><div class="hint">${k}</div><div>${v}</div></div>`;
  return `<div class="p-row" style="align-items:flex-end;justify-content:space-between;margin-bottom:10px"><div><div class="p-meta">${esc(q.symbol)} · ${esc(q.exchange)} · ${esc(q.currency)}</div><h2 style="margin:4px 0 2px;font-size:22px;font-weight:500;color:var(--heading)">${esc(q.name)}</h2><div style="font-size:30px;font-weight:450">${nf(q.price)} <span style="font-size:15px;color:${tone(q.change)}">${q.change >= 0 ? "+" : ""}${nf(q.change)} (${pct(q.percent)})</span></div></div><div class="p-row"><button class="btn" data-fx-watch>${inWatch ? "Remove from watchlist" : `${ti("tPlus", 14)}Watch`}</button><button class="btn" data-fx-ask>${ti("tSparkles", 14)}Ask Cascade</button></div></div>
<div class="seg" style="margin-bottom:10px">${RANGES.map(([v, l]) => `<button data-fx-range="${v}" class="${F.range === v ? "active" : ""}">${l}</button>`).join("")}</div>
<div class="p-card">${bigChart(q)}</div>
<div class="p-card" style="display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:14px;margin-top:12px">${stat("Previous close", nf(q.previous))}${stat("Day range", q.day_low != null ? `${nf(q.day_low)} – ${nf(q.day_high)}` : "–")}${stat("52-week range", q.year_low != null ? `${nf(q.year_low)} – ${nf(q.year_high)}` : "–")}${stat("Volume", big(q.volume))}${stat("Type", esc(q.kind || "–"))}</div>
<div class="p-sec">News</div>${F.news === null ? `<button class="btn" data-fx-news>${ti("tNews", 15)}Load news about ${esc(q.name)}</button>` : F.news.length ? `<div class="p-list">${F.news.map((n, i) => `<div class="place" data-fx-link="${i}"><div style="flex:1"><div>${esc(n.title)}</div><div class="hint">${esc(n.source || host(n.url))}${n.published ? " · " + esc(n.published) : ""}</div></div></div>`).join("")}</div>` : `<p class="hint">No news found.</p>`}
<p class="hint" style="margin-top:16px">Market data from Yahoo Finance, can be delayed. Not investment advice.</p>`;
}
function bindChart() {
  const svg = $("#fxChart"), q = F.quote;
  if (!svg || !q) return;
  svg.addEventListener("mousemove", e => {
    const r = svg.getBoundingClientRect(), i = Math.round((e.clientX - r.left) / r.width * (q.closes.length - 1));
    const idx = Math.max(0, Math.min(q.closes.length - 1, i));
    const cross = $("#fxCross"); cross.setAttribute("x1", idx / (q.closes.length - 1) * 760); cross.setAttribute("x2", idx / (q.closes.length - 1) * 760); cross.setAttribute("visibility", "visible");
    const t = new Date(q.times[idx] * 1000);
    $("#fxTip").textContent = `${nf(q.closes[idx])} · ${F.range === "1d" || F.range === "5d" ? t.toLocaleString("en", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" }) : t.toLocaleDateString("en", { year: "numeric", month: "short", day: "numeric" })}`;
  });
  svg.addEventListener("mouseleave", () => { $("#fxCross").setAttribute("visibility", "hidden"); $("#fxTip").textContent = ""; });
}
async function loadMarkets() {
  F.loading = true; F.error = ""; repaintPage();
  try { F.markets = await call("finance_markets", { base: F.base }); } catch (e) { F.error = String(e && e.message || e); }
  finally { F.loading = false; if (V.page === "finance") repaintPage(); }
}
async function loadWatch() {
  try { F.watch = await call("finance_watchlist", { list: null }) || []; } catch (e) { F.watch = []; }
  repaintPage();
  await Promise.all(F.watch.map(async s => { try { F.watchQuotes[s] = await call("finance_quote", { symbol: s, range: "1d" }); } catch {} }));
  if (V.page === "finance" && !F.symbol) repaintPage();
}
async function openQuote(symbol) {
  F.symbol = symbol; F.quote = null; F.news = null; F.tickers = []; F.error = "";
  if (V.page !== "finance") { openPage("finance", symbol); return; }
  repaintPage();
  try { F.quote = await call("finance_quote", { symbol, range: F.range }); } catch (e) { F.error = String(e && e.message || e); }
  if (V.page === "finance" && F.symbol === symbol) repaintPage();
}
let fxTimer = 0;
pageEl.addEventListener("input", e => {
  if (V.page !== "finance" || e.target.id !== "fxQuery") return;
  F.query = e.target.value;
  clearTimeout(fxTimer);
  const q = F.query.trim();
  if (q.length < 1) { F.tickers = []; repaintPage(); $("#fxQuery") && $("#fxQuery").focus(); return; }
  fxTimer = setTimeout(async () => {
    try { F.tickers = (await call("finance_search", { query: q })).slice(0, 8); } catch (err) { F.tickers = []; }
    if (V.page === "finance") { repaintPage(); const box = $("#fxQuery"); if (box) { box.focus(); box.setSelectionRange(box.value.length, box.value.length); } }
  }, 300);
});
pageEl.addEventListener("keydown", e => { if (V.page === "finance" && e.target.id === "fxQuery" && e.key === "Enter" && F.query.trim()) openQuote(F.tickers[0] ? F.tickers[0].symbol : F.query.trim().toUpperCase()); });
pageEl.addEventListener("click", async e => {
  const allow = e.target.closest("[data-ex-allow]");
  if (allow) { try { await call("explore_allow", { vertical: allow.dataset.exAllow }); toast("Allowed"); openPage(V.page, V.arg); } catch (err) { fail(err); } return; }
  if (e.target.closest("[data-ex-settings]")) { openSettings("network"); return; }
  if (V.page !== "finance") return;
  const t = e.target.closest("[data-fx-open],[data-fx-back],[data-fx-refresh],[data-fx-range],[data-fx-watch],[data-fx-ask],[data-fx-news],[data-fx-link],[data-fx-base]");
  if (!t) return;
  const d = t.dataset;
  if (d.fxOpen) { F.query = ""; openQuote(d.fxOpen); }
  else if (t.hasAttribute("data-fx-back")) { F.symbol = null; F.quote = null; repaintPage(); loadWatch(); }
  else if (t.hasAttribute("data-fx-refresh")) { loadMarkets(); loadWatch(); }
  else if (d.fxBase) { F.base = d.fxBase; loadMarkets(); }
  else if (d.fxRange) { F.range = d.fxRange; F.quote = null; repaintPage(); try { F.quote = await call("finance_quote", { symbol: F.symbol, range: F.range }); } catch (err) { F.error = String(err && err.message || err); } repaintPage(); }
  else if (t.hasAttribute("data-fx-watch") && F.quote) {
    const s = F.quote.symbol, next = F.watch.includes(s) ? F.watch.filter(x => x !== s) : F.watch.concat(s);
    try { F.watch = await call("finance_watchlist", { list: next }); F.watchQuotes[s] = F.watchQuotes[s] || F.quote; } catch (err) { fail(err); }
    repaintPage();
  }
  else if (t.hasAttribute("data-fx-ask") && F.quote) { const q = F.quote; askCascade(`Help me understand ${q.name} (${q.symbol}). It trades at ${nf(q.price)} ${q.currency}, ${pct(q.percent)} over ${RANGES.find(r => r[0] === F.range)[1]}. What has been driving it? Explain, do not give investment advice.`); }
  else if (t.hasAttribute("data-fx-news") && F.quote) { F.news = []; repaintPage(); try { const r = await call("se_search", { query: { text: `${F.quote.name} stock`, category: "news", from_agent: false, fresh: false } }); F.news = r.items.slice(0, 8); } catch (err) { fail(err); } repaintPage(); }
  else if (d.fxLink) { const n = F.news[+d.fxLink]; if (n) { closePage(); web.go(n.url); } }
});

const H = { query: "", result: null, loading: false, open: {}, label: 0 };
PAGES.health = {
  async open() { if (!(await gate("health"))) { this.paint(); return; } this.paint(); },
  paint() {
    if ((EX.access.health || {}).blocked && EX.access.health.blocked.length) { pageEl.innerHTML = `<div class="page-in">${head("Health", "")}${gateHtml("health")}</div>`; return; }
    const r = H.result;
    const warn = `<div class="p-card" style="border-color:color-mix(in srgb,var(--amber) 45%,transparent);margin-bottom:16px"><p style="color:var(--text)">Health information from the U.S. National Library of Medicine, the FDA and published research. It is general information, not medical advice. For a diagnosis or treatment talk to a doctor or pharmacist, and in an emergency call your local emergency number.</p></div>`;
    let body = "";
    if (H.loading) body = `<div class="p-empty">Searching…</div>`;
    else if (r) {
      const sources = [...r.topics.map(t => ({ title: t.title, url: t.url, snippet: t.summary })), ...r.labels.map(l => ({ title: `${l.name} label`, url: l.url || "https://open.fda.gov", snippet: l.sections.map(s => `${s[0]}: ${s[1]}`).join(" ") })), ...r.studies.map(s => ({ title: s.title, url: s.url, snippet: `${s.journal} ${s.year} ${s.authors}` }))];
      H.sources = sources;
      const label = r.labels[H.label] || r.labels[0];
      body = answerHtml("health:" + H.query)
        + (r.topics.length ? `<div class="p-sec" style="margin-top:0">Health topics</div><div class="p-list">${r.topics.map((t, i) => `<article class="p-card"><div class="p-meta">${ti("tBook2", 14)}<span>${esc(t.source)}</span></div><h3>${esc(t.title)}</h3>${t.also ? `<div class="hint">Also called ${esc(t.also)}</div>` : ""}<p>${esc(H.open[i] ? t.summary : t.summary.slice(0, 320) + (t.summary.length > 320 ? "…" : ""))}</p><div class="p-actions">${t.summary.length > 320 ? `<button class="btn sm" data-hl-more="${i}">${H.open[i] ? "Less" : "More"}</button>` : ""}<button class="btn sm" data-hl-link="${esc(t.url)}">${ti("tWorld", 14)}MedlinePlus</button></div></article>`).join("")}</div>` : "")
        + (label ? `<div class="p-sec">Medicine label</div><article class="p-card"><div class="p-row" style="justify-content:space-between"><div><h3>${esc(label.name)}</h3><div class="hint">${esc(label.maker)}</div></div>${r.labels.length > 1 ? `<div class="seg">${r.labels.map((l, i) => `<button data-hl-label="${i}" class="${i === H.label ? "active" : ""}">${esc(l.name.slice(0, 22))}</button>`).join("")}</div>` : ""}</div>${label.sections.map(([k, v]) => `<div><div class="hint" style="margin-top:6px">${esc(k)}</div><p>${esc(v)}</p></div>`).join("")}<p class="hint">From the FDA drug label through openFDA. Labels differ between products and countries.</p></article>` : "")
        + (r.studies.length ? `<div class="p-sec">Research</div><div class="p-list">${r.studies.map(s => `<div class="place" data-hl-link="${esc(s.url)}">${ti("tFile", 16)}<div style="flex:1;min-width:0"><div>${esc(s.title)}</div><div class="hint">${esc(s.authors)}${s.journal ? ` · ${esc(s.journal)}` : ""}${s.year ? ` · ${esc(s.year)}` : ""}${s.open ? " · open access" : ""}</div></div></div>`).join("")}</div>` : "")
        + (r.errors.length ? `<p class="hint">Some sources did not answer: ${esc(r.errors.join("; "))}</p>` : "")
        + (!r.topics.length && !r.labels.length && !r.studies.length ? `<div class="p-empty">Nothing found. Try a condition, symptom or medicine name in English.</div>` : "");
    } else body = `<div class="p-chips">${["Migraine", "High blood pressure", "Ibuprofen", "Vitamin D", "Sleep", "Allergies"].map(x => `<button class="p-chip" data-hl-try="${x}">${x}</button>`).join("")}</div>`;
    pageEl.innerHTML = `<div class="page-in">${head("Health", "Conditions, medicines and research from trusted public sources.")}${warn}<div class="p-row" style="margin-bottom:16px"><input class="p-input" style="flex:1" id="hlQuery" placeholder="Search a condition, symptom or medicine" value="${esc(H.query)}"><button class="btn primary" data-hl-go ${H.loading ? "disabled" : ""}>${ti("tSearch", 15)}Search</button></div>${body}</div>`;
    hydrate(pageEl);
  },
};
async function healthSearch(q) {
  if (!q.trim()) return;
  H.query = q.trim(); H.loading = true; H.result = null; H.open = {}; H.label = 0; repaintPage();
  try { H.result = await call("health_search", { query: H.query }); } catch (e) { fail(e); }
  finally { H.loading = false; if (V.page === "health") repaintPage(); }
}
pageEl.addEventListener("keydown", e => { if (V.page === "health" && e.target.id === "hlQuery" && e.key === "Enter") healthSearch(e.target.value); });
pageEl.addEventListener("click", e => {
  if (V.page !== "health") return;
  const t = e.target.closest("[data-hl-go],[data-hl-try],[data-hl-more],[data-hl-link],[data-hl-label],[data-ex-sum]");
  if (!t) return;
  const d = t.dataset;
  if (t.hasAttribute("data-hl-go")) healthSearch(($("#hlQuery") || {}).value || "");
  else if (d.hlTry) healthSearch(d.hlTry);
  else if (d.hlMore !== undefined) { H.open[d.hlMore] = !H.open[d.hlMore]; repaintPage(); }
  else if (d.hlLabel !== undefined) { H.label = +d.hlLabel; repaintPage(); }
  else if (d.hlLink) { closePage(); web.go(d.hlLink); }
  else if (d.exSum) summarize(d.exSum, `${H.query} (answer as general health information, not medical advice)`, H.sources || []);
});

// --- your own data on the Health and Finance pages ---------------------------------------------
//
// Scade page:
//
// `PAGES.agents` lists agent sessions from `agent_sessions`, opens one to show its calls, and clears finished ones.
// It is in the apps drawer on the desktop and on phones.
const MY = { health: null, book: null, values: {}, binance: null, busy: "" };
const fmtNum = (v, d = 1) => v == null ? "–" : Number(v).toLocaleString("en", { maximumFractionDigits: d });
function chartOf(type, title, unit, rows, metric, color) {
  const points = rows.filter(([, d]) => d[metric] != null).reverse();
  if (points.length < 2 || !window.CascadeCharts) return "";
  return `<div class="p-card" style="padding:10px 12px"><div class="hint" style="margin:0 0 4px">${esc(title)}</div>${window.CascadeCharts.chartSvg({ type, title, unit, x: points.map(([day]) => day.slice(5)), series: [{ name: title, data: points.map(([, d]) => d[metric]) }] })}</div>`;
}
function myHealthHtml() {
  const h = MY.health, imports = `<button class="btn" data-my-import="file">${ti("tUpload", 15)}Import Apple or Samsung export</button><button class="btn" data-my-import="folder">Samsung export folder</button>`;
  if (!h || !h.days.length) return `<div class="p-sec">Your health data</div><div class="p-card"><p>Bring in your own steps, heart rate, sleep, weight and workouts. They stay encrypted on this computer, and the assistant reads them only through the Apple Health and Samsung Health connector when you allow it.</p><p class="hint"><b>Apple Health:</b> on iPhone open Health, tap your picture, then Export All Health Data, and import the export.zip. <b>Samsung Health:</b> open Samsung Health, Settings, Download personal data, and import the folder, a zip of it, or single CSV files.</p><div class="p-row">${imports}</div></div>`;
  const cards = h.trends.map(t => { const delta = t.recent != null && t.before != null && t.before !== 0 ? (t.recent - t.before) / t.before * 100 : null; return `<div class="p-card" style="gap:2px"><div class="hint">${esc(t.label)}</div><div style="font-size:19px;font-weight:500">${fmtNum(t.recent ?? t.latest, t.unit === "" ? 0 : 1)} <span class="hint" style="display:inline">${esc(t.unit)}</span></div><div class="hint">${delta == null ? "7-day average" : `${delta >= 0 ? "▲" : "▼"} ${Math.abs(delta).toFixed(1)}% vs the week before`}</div></div>`; }).join("");
  return `<div class="p-sec">Your health data <span class="hint" style="display:inline;margin-left:6px">${esc(h.sources.join(" and "))} · ${esc(h.first || "")} to ${esc(h.last || "")}</span></div>
<div class="p-cards" style="grid-template-columns:repeat(auto-fill,minmax(160px,1fr))">${cards}</div>
<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:12px;margin-top:12px">${chartOf("bar", "Steps", "", h.days.slice(0, 30), "steps")}${chartOf("bar", "Sleep", "h", h.days.slice(0, 30), "sleep_hours")}${chartOf("line", "Resting heart rate", "bpm", h.days.slice(0, 60), "resting_hr")}${chartOf("line", "Weight", "kg", h.days.slice(0, 60), "weight_kg")}</div>
<div class="p-row" style="margin-top:12px">${imports}<button class="btn" data-my-ask>${ti("tSparkles", 15)}Ask Cascade about my trends</button><button class="btn danger" data-my-forget>Delete imported data</button></div>
<p class="hint">Tracker data, not a diagnosis. Talk to a doctor about anything that worries you.</p>`;
}
const baseHealthOpen = PAGES.health.open, baseHealthPaint = PAGES.health.paint;
PAGES.health.open = async function (arg) { await baseHealthOpen.call(this, arg); try { MY.health = await call("health_data", { days: 60 }); } catch { MY.health = null; } if (V.page === "health") repaintPage(); };
PAGES.health.paint = function () { baseHealthPaint.call(this); const host = pageEl.querySelector(".page-in"); if (host && !((EX.access.health || {}).blocked || []).length) host.insertAdjacentHTML("beforeend", myHealthHtml()); };

function myFinanceHtml() {
  const accounts = (MY.book && MY.book.paper) || [];
  const rows = accounts.map(a => {
    const v = MY.values[a.id];
    const positions = v ? v.positions.map(p => `<div class="hub-row" style="padding:6px 10px"><span style="flex:0 0 90px;font-weight:500">${esc(p.symbol)}</span><span class="hint" style="flex:1">${fmtNum(p.quantity, 6)} at ${fmtNum(p.average, 2)}</span><span style="flex:0 0 100px;text-align:right">${fmtNum(p.value, 2)}</span><span style="flex:0 0 90px;text-align:right;color:${p.gain >= 0 ? "var(--green)" : "var(--red)"}">${p.gain >= 0 ? "+" : ""}${fmtNum(p.gain, 2)}</span></div>`).join("") : "";
    return `<article class="p-card" style="gap:6px"><div class="p-row" style="justify-content:space-between"><div><b>${esc(a.name)}</b> <span class="hint" style="display:inline">cash ${fmtNum(a.cash, 2)} · started with ${fmtNum(a.start_cash, 0)} · ${a.trades.length} trades</span></div><div class="p-row">${v ? `<b>${fmtNum(v.total, 2)}</b><span style="color:${v.return_percent >= 0 ? "var(--green)" : "var(--red)"}">${v.return_percent >= 0 ? "+" : ""}${v.return_percent.toFixed(2)}%</span>` : `<button class="btn sm" data-my-value="${esc(a.id)}">Value now</button>`}<button class="btn sm danger" data-my-delpaper="${esc(a.id)}">Delete</button></div></div>${positions}
<div class="p-row"><input class="p-input" style="width:120px" placeholder="AAPL, BTC-USD" data-my-sym="${esc(a.id)}"><input class="p-input" style="width:90px" type="number" min="0" step="any" placeholder="Quantity" data-my-qty="${esc(a.id)}"><button class="btn sm" data-my-order="buy" data-acct="${esc(a.id)}">Buy</button><button class="btn sm" data-my-order="sell" data-acct="${esc(a.id)}">Sell</button></div></article>`;
  }).join("");
  const binance = MY.binance ? (MY.binance.length ? `<div class="p-card" style="padding:6px">${MY.binance.map(b => `<div class="hub-row" style="padding:6px 10px"><span style="flex:0 0 80px;font-weight:500">${esc(b.asset)}</span><span class="hint" style="flex:1">${fmtNum(b.free + b.locked, 8)}</span><span style="flex:0 0 110px;text-align:right">${b.usd == null ? "–" : "$" + fmtNum(b.usd, 2)}</span></div>`).join("")}<div class="hub-row" style="padding:6px 10px"><b style="flex:1">Total</b><b>$${fmtNum(MY.binance.reduce((s, b) => s + (b.usd || 0), 0), 2)}</b></div></div>` : `<p class="hint">The account has no balances.</p>`) : "";
  return `<div class="p-sec">Practice portfolios <span class="hint" style="display:inline;margin-left:6px">play money at live prices, 0.1% fee per trade, nothing real is traded</span></div>
<div class="p-list">${rows || `<p class="hint">Try an idea without risking money.</p>`}</div>
<div class="p-row" style="margin-top:8px"><input class="p-input" id="myPaperName" placeholder="Name, e.g. Tech ideas" style="width:200px"><input class="p-input" id="myPaperCash" type="number" value="10000" style="width:120px"><button class="btn" data-my-newpaper>${ti("tPlus", 14)}New practice account</button></div>
<div class="p-sec">Binance</div>
<div class="p-card"><p class="hint" style="margin:0">Reads your spot balances with a <b>read-only</b> API key (Binance, API Management, only Enable Reading), added under Settings, Connectors, Binance. Cascade never trades or withdraws.</p><div class="p-row" style="margin-top:8px"><button class="btn" data-my-binance="read" ${MY.busy ? "disabled" : ""}>${MY.busy === "binance" ? "Loading…" : "Load balances"}</button><button class="btn" data-my-binance="import">Copy into my holdings</button></div></div>${binance}`;
}
const baseFinanceOpen = PAGES.finance.open, baseFinancePaint = PAGES.finance.paint;
PAGES.finance.open = async function (arg) { await baseFinanceOpen.call(this, arg); try { MY.book = await call("finance_book"); } catch { MY.book = null; } if (V.page === "finance") repaintPage(); };
PAGES.finance.paint = function () { baseFinancePaint.call(this); const host = pageEl.querySelector(".page-in"); if (host && !F.symbol && !((EX.access.finance || {}).blocked || []).length) host.insertAdjacentHTML("beforeend", myFinanceHtml()); };

pageEl.addEventListener("click", async e => {
  if (V.page !== "health" && V.page !== "finance") return;
  const t = e.target.closest("[data-my-import],[data-my-ask],[data-my-forget],[data-my-value],[data-my-delpaper],[data-my-order],[data-my-newpaper],[data-my-binance]");
  if (!t) return;
  const d = t.dataset;
  try {
    if (d.myImport) {
      toast("Choose the export…");
      const r = await call("health_import", { folder: d.myImport === "folder" });
      if (r) { toast(`${r.source}: ${r.days} days from ${r.records.toLocaleString("en")} records`); MY.health = await call("health_data", { days: 60 }); repaintPage(); }
    } else if (t.hasAttribute("data-my-ask") && MY.health) {
      const lines = MY.health.trends.map(x => `${x.label}: ${fmtNum(x.recent)} ${x.unit} (previous week ${fmtNum(x.before)} ${x.unit})`).join("; ");
      askCascade(`These are my own tracker numbers, 7-day averages: ${lines}. What stands out, and what could I try? Answer as general wellness information, not medical advice.`);
    } else if (t.hasAttribute("data-my-forget")) {
      if (!confirm("Delete all imported health data from this computer?")) return;
      await call("health_forget"); MY.health = null; repaintPage();
    } else if (d.myValue) { MY.values[d.myValue] = await call("finance_paper_value", { account: d.myValue }); repaintPage(); }
    else if (d.myDelpaper) { if (!confirm("Delete this practice account?")) return; MY.book = await call("finance_paper_remove", { id: d.myDelpaper }); repaintPage(); }
    else if (d.myOrder) {
      const id = d.acct, sym = pageEl.querySelector(`[data-my-sym="${id}"]`).value.trim(), qty = +pageEl.querySelector(`[data-my-qty="${id}"]`).value;
      if (!sym || !(qty > 0)) { toast("Give a symbol and a quantity"); return; }
      MY.values[id] = await call("finance_paper_order", { account: id, symbol: sym, side: d.myOrder, quantity: qty });
      MY.book = await call("finance_book"); toast(`${d.myOrder === "buy" ? "Bought" : "Sold"} ${qty} ${sym.toUpperCase()} (practice)`); repaintPage();
    } else if (t.hasAttribute("data-my-newpaper")) {
      MY.book = await call("finance_paper_create", { name: $("#myPaperName").value.trim() || "Practice", cash: +$("#myPaperCash").value || 10000 }); repaintPage();
    } else if (d.myBinance) {
      MY.busy = "binance"; repaintPage();
      try { MY.binance = await call("finance_binance", { import: d.myBinance === "import" }); if (d.myBinance === "import") toast("Binance balances copied into your holdings"); }
      finally { MY.busy = ""; repaintPage(); }
    }
  } catch (err) { fail(err); }
});

const AC = { query: "", source: "openalex", sort: "relevance", results: null, loading: false, open: {}, adding: null };
PAGES.academic = {
  async open() { if (!(await gate("academic"))) { this.paint(); return; } this.paint(); },
  paint() {
    if ((EX.access.academic || {}).blocked && EX.access.academic.blocked.length) { pageEl.innerHTML = `<div class="page-in">${head("Academic", "")}${gateHtml("academic")}</div>`; return; }
    const r = AC.results;
    const sorts = AC.source === "arxiv" ? [["relevance", "Relevant"], ["newest", "Newest"]] : [["relevance", "Relevant"], ["cited", "Most cited"], ["newest", "Newest"]];
    let body = "";
    if (AC.loading) body = `<div class="p-empty">Searching papers…</div>`;
    else if (r) body = r.length ? answerHtml(`academic:${AC.source}:${AC.sort}:${AC.query}`) + `<div class="p-list">${r.map((p, i) => `<article class="p-card"><div class="p-meta">${ti("tBook2", 14)}<span>${esc(p.venue || p.source)}</span>${p.year ? `<span>· ${p.year}</span>` : ""}${p.citations != null ? `<span>· ${p.citations.toLocaleString("en")} citations</span>` : ""}${p.pdf ? `<span>· open access</span>` : ""}</div><h3>${esc(p.title)}</h3><div class="hint">${esc(p.authors.slice(0, 5).join(", "))}${p.authors.length > 5 ? " et al." : ""}</div>${p.summary ? `<p>${esc(AC.open[i] ? p.summary : p.summary.slice(0, 300) + (p.summary.length > 300 ? "…" : ""))}</p>` : ""}<div class="p-actions">${p.summary.length > 300 ? `<button class="btn sm" data-ac-more="${i}">${AC.open[i] ? "Less" : "Abstract"}</button>` : ""}<button class="btn sm" data-ac-link="${esc(p.url)}">${ti("tWorld", 14)}Open</button>${p.pdf ? `<button class="btn sm" data-ac-link="${esc(p.pdf)}">${ti("tFile", 14)}PDF</button>` : ""}<button class="btn sm" data-ac-note="${i}">${ti("tNotebook", 14)}Add to notebook</button><button class="btn sm" data-ac-ask="${i}">${ti("tSparkles", 14)}Ask Cascade</button></div>${AC.adding === i ? `<div class="p-row">${NB.list.map(n => `<button class="btn sm" data-ac-to="${esc(n.id)}">${esc(n.title)}</button>`).join("")}<button class="btn sm" data-ac-to="new">${ti("tPlus", 14)}New notebook</button></div>` : ""}</article>`).join("")}</div>` : `<div class="p-empty">No papers found.</div>`;
    pageEl.innerHTML = `<div class="page-in">${head("Academic", "Search scholarly papers from OpenAlex and arXiv, read abstracts, open free full texts and save papers to a notebook.")}
<div class="p-row" style="margin-bottom:10px"><input class="p-input" style="flex:1" id="acQuery" placeholder="Search papers, topics or authors" value="${esc(AC.query)}"><button class="btn primary" data-ac-go ${AC.loading ? "disabled" : ""}>${ti("tSearch", 15)}Search</button></div>
<div class="p-row" style="margin-bottom:16px"><div class="seg">${[["openalex", "OpenAlex"], ["arxiv", "arXiv"]].map(([v, l]) => `<button data-ac-source="${v}" class="${AC.source === v ? "active" : ""}">${l}</button>`).join("")}</div><div class="seg">${sorts.map(([v, l]) => `<button data-ac-sort="${v}" class="${AC.sort === v ? "active" : ""}">${l}</button>`).join("")}</div></div>${body}</div>`;
  },
};
async function academicSearch() {
  const q = AC.query.trim();
  if (!q) return;
  AC.loading = true; AC.results = null; AC.open = {}; AC.adding = null; repaintPage();
  try { AC.results = await call("academic_search", { query: q, source: AC.source, sort: AC.sort }); } catch (e) { fail(e); }
  finally { AC.loading = false; if (V.page === "academic") repaintPage(); }
}
pageEl.addEventListener("input", e => { if (V.page === "academic" && e.target.id === "acQuery") AC.query = e.target.value; if (V.page === "patents" && e.target.id === "ptQuery") PT.query = e.target.value; });
pageEl.addEventListener("keydown", e => { if (V.page === "academic" && e.target.id === "acQuery" && e.key === "Enter") academicSearch(); });
pageEl.addEventListener("click", async e => {
  if (V.page !== "academic") return;
  const t = e.target.closest("[data-ac-go],[data-ac-source],[data-ac-sort],[data-ac-more],[data-ac-link],[data-ac-note],[data-ac-to],[data-ac-ask],[data-ex-sum]");
  if (!t) return;
  const d = t.dataset, list = AC.results || [];
  if (t.hasAttribute("data-ac-go")) academicSearch();
  else if (d.acSource) { AC.source = d.acSource; if (AC.source === "arxiv" && AC.sort === "cited") AC.sort = "relevance"; AC.query.trim() ? academicSearch() : repaintPage(); }
  else if (d.acSort) { AC.sort = d.acSort; AC.query.trim() ? academicSearch() : repaintPage(); }
  else if (d.acMore !== undefined) { AC.open[d.acMore] = !AC.open[d.acMore]; repaintPage(); }
  else if (d.acLink) { closePage(); web.go(d.acLink); }
  else if (d.acNote !== undefined) { AC.adding = AC.adding === +d.acNote ? null : +d.acNote; if (!NB.list.length) await loadNotebooks(); repaintPage(); }
  else if (d.acTo) {
    const p = list[AC.adding];
    if (!p) return;
    try {
      let id = d.acTo;
      if (id === "new") { const n = await call("notebook_create", { title: p.title.slice(0, 80) }); id = n.id; await loadNotebooks(); }
      await call("notebook_add_text", { id, title: p.title, text: `${p.title}\n${p.authors.join(", ")}\n${p.venue} ${p.year || ""}\n${p.url}\n\n${p.summary}` });
      toast("Added to the notebook");
    } catch (err) { fail(err); }
    AC.adding = null; repaintPage();
  }
  else if (d.acAsk !== undefined) { const p = list[+d.acAsk]; if (p) askCascade(`Explain this paper in plain words, its method, findings and limits: "${p.title}" (${p.url})${p.summary ? `\n\nAbstract: ${p.summary}` : ""}`); }
  else if (d.exSum) summarize(d.exSum, AC.query, list.map(p => ({ title: p.title, url: p.url, snippet: `${p.authors.slice(0, 3).join(", ")} ${p.year || ""}. ${p.summary}` })));
});

const PT = { query: "", sort: "relevance", results: null, total: 0, loading: false };
PAGES.patents = {
  async open() { if (!(await gate("patents"))) { this.paint(); return; } this.paint(); },
  paint() {
    if ((EX.access.patents || {}).blocked && EX.access.patents.blocked.length) { pageEl.innerHTML = `<div class="page-in">${head("Patents", "")}${gateHtml("patents")}</div>`; return; }
    const r = PT.results;
    let body = "";
    if (PT.loading) body = `<div class="p-empty">Searching patents…</div>`;
    else if (r) body = r.length ? answerHtml(`patents:${PT.sort}:${PT.query}`) + `<p class="hint" style="margin:0 0 10px">About ${PT.total.toLocaleString("en")} patents</p><div class="p-list">${r.map((p, i) => `<article class="p-card"><div class="p-meta">${ti("tFile", 14)}<span>${esc(p.number)}</span>${p.assignee ? `<span>· ${esc(p.assignee)}</span>` : ""}</div><h3>${esc(p.title)}</h3>${p.inventors ? `<div class="hint">Inventors: ${esc(p.inventors)}</div>` : ""}<p>${esc(p.snippet)}</p><div class="p-meta">${p.priority ? `<span>Priority ${esc(p.priority)}</span>` : ""}${p.filed ? `<span>· Filed ${esc(p.filed)}</span>` : ""}${p.granted ? `<span>· Granted ${esc(p.granted)}</span>` : p.published ? `<span>· Published ${esc(p.published)}</span>` : ""}</div><div class="p-actions"><button class="btn sm" data-pt-link="${esc(p.url)}">${ti("tWorld", 14)}Open</button>${p.pdf ? `<button class="btn sm" data-pt-link="${esc(p.pdf)}">${ti("tFile", 14)}PDF</button>` : ""}<button class="btn sm" data-pt-ask="${i}">${ti("tSparkles", 14)}Ask Cascade</button></div></article>`).join("")}</div>` : `<div class="p-empty">No patents found.</div>`;
    pageEl.innerHTML = `<div class="page-in">${head("Patents", "Search patents and applications worldwide through Google Patents. Only your search words are sent.")}
<div class="p-row" style="margin-bottom:10px"><input class="p-input" style="flex:1" id="ptQuery" placeholder="Describe an invention, or search a number, company or inventor" value="${esc(PT.query)}"><button class="btn primary" data-pt-go ${PT.loading ? "disabled" : ""}>${ti("tSearch", 15)}Search</button></div>
<div class="seg" style="margin-bottom:16px">${[["relevance", "Relevant"], ["newest", "Newest"]].map(([v, l]) => `<button data-pt-sort="${v}" class="${PT.sort === v ? "active" : ""}">${l}</button>`).join("")}</div>${body}</div>`;
  },
};
async function patentSearch() {
  const q = PT.query.trim();
  if (!q) return;
  PT.loading = true; PT.results = null; repaintPage();
  try { const [total, list] = await call("patent_search", { query: q, sort: PT.sort }); PT.total = total; PT.results = list; } catch (e) { fail(e); }
  finally { PT.loading = false; if (V.page === "patents") repaintPage(); }
}
pageEl.addEventListener("keydown", e => { if (V.page === "patents" && e.target.id === "ptQuery" && e.key === "Enter") patentSearch(); });
pageEl.addEventListener("click", e => {
  if (V.page !== "patents") return;
  const t = e.target.closest("[data-pt-go],[data-pt-sort],[data-pt-link],[data-pt-ask],[data-ex-sum]");
  if (!t) return;
  const d = t.dataset, list = PT.results || [];
  if (t.hasAttribute("data-pt-go")) patentSearch();
  else if (d.ptSort) { PT.sort = d.ptSort; PT.query.trim() ? patentSearch() : repaintPage(); }
  else if (d.ptLink) { closePage(); web.go(d.ptLink); }
  else if (d.ptAsk !== undefined) { const p = list[+d.ptAsk]; if (p) askCascade(`Explain patent ${p.number}, "${p.title}" by ${p.assignee || "its owner"}, in plain words: what it claims and why it matters. ${p.url}`); }
  else if (d.exSum) summarize(d.exSum, PT.query, list.map(p => ({ title: `${p.number} ${p.title}`, url: p.url, snippet: `${p.assignee}. ${p.snippet}` })));
});

const USES = [["ask", "Ask questions and research"], ["work", "Get things done with files, documents and apps"], ["code", "Write and run code"], ["all", "A bit of everything"]];
const onb = (() => {
  const st = { step: 0, name: "", use: mem.get("use", "all"), preset: null, backdrop: null };
  let el = null;
  const STEPS = 4;
  const head = text => `<h1 class="onb-head"><span class="st-mascot"></span>${esc(text)}</h1>`;
  function dots() { return `<div class="onb-dots">${Array.from({ length: STEPS }, (_, i) => `<i class="${i === st.step ? "on" : ""}"></i>`).join("")}</div>`; }
  function paint() {
    if (!el) return;
    const themes = (B.themePresets ? B.themePresets() : []).filter(p => ["dark", "light"].includes(p.id));
    const preset = st.preset || (B.theme && B.theme.preset) || "dark";
    const backdrop = st.backdrop ?? (B.theme && B.theme.backdrop) ?? "none";
    let inner = "";
    if (st.step === 0) inner = `${head("Welcome to Cascade")}<p class="onb-say">Your assistant, running on this computer. Chats, files and keys stay here, and nothing goes online unless you allow it. Setup takes a minute.</p><button class="onb-opt" data-onb="next"><kbd>1</kbd>Let's go</button><button class="onb-opt" data-onb="skip"><kbd>2</kbd>Skip for now</button>`;
    if (st.step === 1) inner = `${head("What should I call you?")}<div class="onb-row">${B.avatar(56)}<input class="p-input" style="flex:1;height:48px;font-size:15px" id="onbName" placeholder="Your name or a nickname" maxlength="200" value="${esc(st.name)}"></div><div class="onb-row"><button class="btn sm" data-shell="avatarPick">${ti("tPhoto", 14)}Choose a profile picture</button>${SD.acct.avatar ? `<button class="btn sm" data-shell="avatarClear">Remove</button>` : ""}<span class="hint">It stays on this computer.</span></div>`;
    if (st.step === 2) inner = `${head("How will you use Cascade?")}${USES.map(([v, l], i) => `<button class="onb-opt${st.use === v ? " active" : ""}" data-onb-use="${v}"><kbd>${i + 1}</kbd>${l}</button>`).join("")}`;
    if (st.step === 3) inner = `${head("Pick a look")}<p class="onb-q">Change it any time under Customize.</p><div class="onb-swatches">${themes.map(p => `<button class="onb-sw${preset === p.id ? " active" : ""}" data-onb-theme="${p.id}"><span style="background:linear-gradient(135deg,${p.bg} 0 60%,${p.panel} 60% 100%);box-shadow:inset 0 0 0 1px rgba(128,128,128,.25)"><i style="display:block;margin:30px 0 0 10px;width:34px;height:6px;border-radius:3px;background:${p.accent}"></i></span>${esc(p.name)}</button>`).join("")}</div><label class="onb-row" style="gap:10px;cursor:pointer"><button class="p-switch${backdrop !== "none" ? " on" : ""}" data-onb="mica"><i></i></button><span>See-through window (Mica). Fine-tune it later in Customize.</span></label>`;
    el.innerHTML = `<button class="icon-btn onb-close" data-onb="skip" title="Close">${ti("tX")}</button><div class="onb-in">${inner}<div class="onb-foot">${dots()}<div class="onb-row">${st.step > 0 ? `<button class="btn" data-onb="back">Back</button>` : ""}${st.step > 0 ? `<button class="btn primary" data-onb="next">${st.step === STEPS - 1 ? "Start using Cascade" : "Continue"}</button>` : ""}</div></div></div>`;
    const input = $("#onbName", el);
    if (input) { input.focus(); input.setSelectionRange(input.value.length, input.value.length); }
  }
  function open() {
    if (el) return;
    st.step = 0; st.name = (SD.acct && SD.acct.call_me) || "";
    el = document.createElement("div");
    el.className = "onb";
    document.body.appendChild(el);
    paint();
  }
  function finish() {
    const patch = { onboarded: true };
    if (st.name.trim()) patch.call_me = st.name.trim();
    saveProfile(patch);
    mem.set("use", st.use);
    el && el.remove(); el = null;
    web.place();
    if (st.use === "code") setTimeout(() => setMode("code"), 50);
    const noModel = !S.model || (typeof MODELS === "object" && MODELS.length <= 1);
    if (noModel) setTimeout(() => toast("Next, pick a model to talk to"), 400);
  }
  document.addEventListener("input", e => { if (e.target.id === "onbName") st.name = e.target.value; });
  document.addEventListener("keydown", e => {
    if (!el) return;
    if (e.key === "Enter" && st.step !== 0) { e.preventDefault(); $('[data-onb="next"]', el).click(); }
    if (/^[1-4]$/.test(e.key) && e.target.tagName !== "INPUT") {
      const i = +e.key - 1;
      if (st.step === 0) { const b = $$("[data-onb]", el).filter(x => x.classList.contains("onb-opt"))[i]; if (b) b.click(); }
      if (st.step === 2 && USES[i]) { st.use = USES[i][0]; paint(); }
    }
  });
  document.addEventListener("click", async e => {
    if (!el || !el.contains(e.target)) return;
    const t = e.target.closest("[data-onb],[data-onb-use],[data-onb-theme]");
    if (!t) return;
    const d = t.dataset;
    if (d.onbUse) { st.use = d.onbUse; paint(); return; }
    if (d.onbTheme) { st.preset = d.onbTheme; if (B.setTheme) await B.setTheme({ preset: d.onbTheme }); paint(); return; }
    if (d.onb === "mica") { const next = (st.backdrop ?? (B.theme && B.theme.backdrop) ?? "none") === "none" ? "mica" : "none"; st.backdrop = next; if (B.setTheme) await B.setTheme({ backdrop: next }); paint(); return; }
    if (d.onb === "skip") { finish(); return; }
    if (d.onb === "back") { st.step = Math.max(0, st.step - 1); paint(); return; }
    if (d.onb === "next") { if (st.step === STEPS - 1) { finish(); return; } st.step++; paint(); }
  });
  return { open, paint };
})();
B.onboarding = onb;

document.addEventListener("keydown", e => {
  if (e.key === "Escape" && V.page && !$("#overlay") && !$(".onb")) closePage();
});

paintNav();
paintMe();
loadNotebooks();
B.ready && B.ready.then(() => {
  paintMe();
  if (B.boot && B.boot.config && !(B.boot.config.profile || {}).onboarded) onb.open();
});
})();
