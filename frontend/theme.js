(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;

if (typeof P === "object" && !P.palette) P.palette = '<path d="M12 3a9 9 0 1 0 0 18c1.1 0 1.6-.8 1.6-1.6 0-.9-.7-1.2-.7-2.1 0-.9.8-1.6 1.7-1.6H17a4 4 0 0 0 4-4c0-4.9-4-8.7-9-8.7z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10.5" cy="7" r="1"/><circle cx="15" cy="7.5" r="1"/>';
const at = TABS.findIndex(t => t[0] === "general");
TABS.splice(at + 1, 0, ["appearance", "Appearance", "palette"]);

const DARK_BASE = `body{background:var(--bg-base)}.backdrop{background:var(--bg-base)!important}`;
// Two themes, black and white: Dark and Light. Colors come from the Studio look (studio.js); these set the tone.
const PRESETS = {
  dark: { name: "Dark", tone: "dark", vars: {}, css: DARK_BASE + `.backdrop{display:none!important}` },
  light: { name: "Light", tone: "light", vars: {}, css: `body{background:var(--bg-base)}.backdrop{display:none!important}` },
};
// Themes from older versions map to the one with the same tone.
const LEGACY = { graphite: "dark", godot: "dark", fjord: "dark", night: "dark", ember: "dark", cascade: "light", paper: "light", contrast: "light" };
const presetOf = id => PRESETS[id] ? id : LEGACY[id] || "dark";
const BACKDROPS = [["none", "Off"], ["mica", "Mica"], ["acrylic", "Acrylic"], ["tabbed", "Mica Alt"]];
const FILE_MARK = "/* cascade-theme ";

const T = { preset: "dark", palette: "", accent: "", scale: 1, css: "", backdrop: "none", tint: 0.42, render: "browser", draft: null };
SD.appearance = T;

function style(id) {
  let s = document.getElementById(id);
  if (!s) { s = document.createElement("style"); s.id = id; document.head.appendChild(s); }
  return s;
}

// Palettes for the Studio look (the 22 of Unsloth Studio): bg, surface, raised, hover, border, fg, muted, subtle,
// accent, accent text; light first, then dark. The light or dark half follows the theme's tone.
const PALETTES = {
  "emerald": ["#fefefd #ffffff #f3f3f3 #ececec #e1e8e4 #0f1114 #3d3d3d #7a7a7a #17b88b #ffffff", "#181818 #272727 #303030 #3a3a3a #3a3a3a #fcfcfc #d4d4d4 #b0b0b0 #17b88b #ffffff"],
  "blueberry": ["#f6f7fc #eef0f9 #e6e9f5 #dde1f0 #d5daec #1c2140 #4f5677 #8c92b0 #4a5bdc #ffffff", "#141726 #1b1f33 #232840 #2b314c #323958 #dde2f5 #a3aacb #6f779c #7c8cff #10121f"],
  "butterfly-pea": ["#f4f9fd #e9f2fa #deebf6 #d2e3f2 #c7dbee #0f2233 #3f5a70 #7f97ab #0077c8 #ffffff", "#0f1520 #141c2a #1a2434 #212c3f #283449 #dcebf8 #9fb8cf #6a8399 #38b6ff #07121d"],
  "cherry": ["#fdf6f6 #f9ebeb #f4e0e0 #eed4d4 #e8c9c9 #300f12 #6e4144 #a67f82 #c8102e #ffffff", "#1b1112 #241718 #2d1d1f #372426 #402a2d #f4dfe0 #c49ea1 #8e6a6d #ff4d5e #1b0508"],
  "cinnamon": ["#fcf7f4 #f6ece6 #f0e1d9 #e9d5cb #e2cabe #2e1a12 #6b4d40 #a3877a #a8461f #ffffff", "#1b1411 #241b17 #2d221d #372a24 #40312a #f0e1d8 #c0a597 #8b7063 #e8804f #1b0c05"],
  "cotton-candy": ["#fdf8fb #f7eef6 #f1e4f0 #eadaea #e4d0e4 #2a1830 #65496b #a288a6 #c2378f #ffffff", "#1a1420 #221a29 #2a2133 #33283e #3c2f48 #f5e4f4 #c4a6c8 #8d7093 #ff8fd0 #1f0a1a"],
  "dragon-fruit": ["#fdf6fa #f8eaf3 #f3deec #edd2e5 #e7c6dd #300c24 #6e3d5d #a67d98 #c2127f #ffffff", "#1c0f18 #261420 #301a29 #3a2032 #44263b #f8e0ef #c89db8 #926682 #ff3da8 #1c0512"],
  "earl-grey": ["#f6f7f9 #eceff3 #e3e7ec #d9dee5 #cfd5de #1c2129 #4c5563 #8a93a0 #4f6b8a #ffffff", "#15171b #1c1f24 #23272d #2b3037 #333840 #e2e6ec #a8b0bc #747c88 #9db4cf #11161c"],
  "espresso": ["#faf6f2 #f3ece5 #ece3da #e5d9cd #dfd2c4 #2b201a #6b584c #a08c7e #8a5a33 #ffffff", "#1c1613 #251d19 #2e2520 #382d27 #40342d #eadfd6 #b8a79a #85746a #d69a5e #1c1613"],
  "honey": ["#fdf9ef #f8f1de #f2e9d0 #ebe0c2 #e4d8b6 #2a2310 #675b3c #a0946f #c98a00 #1f1600", "#1a1710 #231f15 #2c271a #362f20 #3e3725 #f0e6cf #bfb193 #8a7e62 #f2b631 #1a1508"],
  "licorice": ["#fafafa #f2f2f3 #eaeaec #e3e3e6 #dcdce0 #111114 #55555f #8e8e99 #d12d34 #ffffff", "#0e0e10 #16161a #1d1d22 #26262c #2e2e35 #ececf1 #a4a4b0 #6c6c78 #e5484d #0e0e10"],
  "macaron": ["#fdf6f8 #f9ecf0 #f4e2e8 #eed7df #e8ccd6 #33121d #704553 #a8818e #d61f55 #ffffff", "#1d1216 #26181d #2f1f25 #39262d #422c35 #f3e0e6 #c4a1ad #8f6b78 #ff4f7b #1d0a10"],
  "matcha": ["#f6f8f1 #eef2e6 #e5ebda #dce4cf #d3dcc4 #1d2618 #4f5d47 #8a9782 #437a22 #ffffff", "#151a15 #1b221b #222b22 #2a352a #313d31 #e1ead9 #a7b59f #748270 #8cc265 #121a0e"],
  "mint": ["#f3f9f7 #e9f4f1 #dfeeea #d5e8e3 #cce1db #12302a #44645d #7e9c95 #0f9e80 #06201b", "#111b1a #172322 #1d2c2a #243633 #2b3f3c #dcefeb #9dbab4 #6a8883 #4fd1b3 #0b1a17"],
  "neon-cyberpunk": ["#f0fbfc #e2f6f8 #d4eff3 #c6e8ed #9fdce4 #0a0a0f #2f525b #6a959e #0a0a0f #fcee0a", "#070b14 #0d1424 #121b30 #0f2b3b #21506a #eafcff #7fdbe6 #4f8a96 #fcee0a #070b14"],
  "oat-milk": ["#fbf8f3 #f4efe7 #ede6db #e6ddcf #dfd5c6 #2e2921 #6a6152 #a19886 #86683f #ffffff", "#1d1b18 #25221e #2d2a25 #36322c #3e3a33 #ece6dc #b3aa9c #7f776b #d9b98c #1d1b18"],
  "peach": ["#fdf7f3 #f9eee7 #f4e4db #eed9ce #e8cfc2 #33211a #6f5247 #a88b80 #e0703d #1f0f08", "#1c1614 #251d1a #2e2521 #382c28 #41342f #f2e4dc #c2a99e #8d7369 #ffa07a #1c0f0a"],
  "pina-paraiso": ["#fffcf0 #fbf5df #f5edcf #eee4c0 #e7dab0 #2c2410 #675a36 #a29466 #f2b800 #2b1d00", "#17150c #201d11 #2a2616 #34301c #3d3822 #f6efd6 #c2b690 #8c8262 #ffd23f #1c1606"],
  "plum": ["#fbf7fd #f4ecf8 #ece2f3 #e4d7ee #dccde8 #2a1836 #634b74 #9d86ad #8b3fd1 #ffffff", "#1a1320 #22192a #2a2034 #33273f #3b2d48 #eadff2 #b7a3c6 #836f93 #c77dff #1a0f24"],
  "tangerine": ["#fdf8f3 #f9efe5 #f4e6d8 #eedccb #e8d2bf #2f1f10 #6e5540 #a88d75 #e36a00 #1f1206", "#1b1510 #241c15 #2d231a #372b20 #403226 #f3e5d6 #c3aa91 #8e7560 #ff8c2b #1b0e03"],
  "taro": ["#f9f7fc #f1edf8 #e9e3f3 #e0d9ee #d8cfe8 #241d33 #5a4f70 #9588ab #7b5fc4 #ffffff", "#17141f #1e1a28 #262131 #2e283b #362f45 #e6e0f2 #b0a6c6 #7b7192 #b69cf0 #15101f"],
  "wasabi": ["#f8faf2 #eef3e3 #e5ecd5 #dbe4c7 #d2dcba #1a2410 #4c5a3c #899878 #4f7d00 #ffffff", "#121710 #181f15 #1f281b #263222 #2d3b28 #e3eed8 #a8b89a #728465 #b4e33d #111a05"],
  "yuzu": ["#fcfcf2 #f5f6e4 #eef0d7 #e6e9ca #dfe3bf #22260f #585e3b #959b77 #d4c400 #1f1d00", "#16170f #1e2015 #26291b #2f3322 #383c28 #eeefd8 #b5b99a #7f8466 #e8dd3a #16170f"]
};
const paletteName = id => id.split("-").map(w => w[0].toUpperCase() + w.slice(1)).join(" ").replace("Pina Paraiso", "Piña Paraíso");
(function paletteCss() {
  const vars = s => {
    const [bg, surface, raised, hover, border, fg, muted, subtle, accent, on] = s.split(" ");
    return `--bg-base:${bg};--side-bg:${surface};--panel:${surface};--glass:${surface};--composer:${surface};--muted:${raised};--glass-2:${raised};--line-2:${raised};--active:${hover};--hover:${hover};--line:${border};--glass-border:${border};--text:${fg};--heading:${fg};--hover-text:${fg};--text-2:${muted};--text-3:${subtle};--accent:${accent};--ava:${accent};--send:${accent};--on-accent:${on};--accent-2:color-mix(in srgb,${accent} 82%,${fg});--accent-soft:color-mix(in srgb,${accent} 13%,transparent);--ring:color-mix(in srgb,${accent} 30%,transparent)`;
  };
  style("cascadePalettes").textContent = Object.entries(PALETTES).map(([id, [light, dark]]) =>
    `:root[data-cascade-look="studio"][data-palette="${id}"]:not([data-cascade-tone="dark"]){${vars(light)}}\n:root[data-cascade-look="studio"][data-palette="${id}"][data-cascade-tone="dark"]{${vars(dark)}}`).join("\n");
})();

function compose(theme) {
  const p = PRESETS[presetOf(theme.preset)];
  const vars = Object.assign({}, p.vars);
  if (theme.accent) {
    vars["--accent"] = theme.accent;
    vars["--accent-2"] = `color-mix(in srgb, ${theme.accent} 76%, black)`;
    vars["--accent-soft"] = `color-mix(in srgb, ${theme.accent} 12%, transparent)`;
    vars["--hover-text"] = `color-mix(in srgb, ${theme.accent} 80%, var(--text))`;
  }
  let css = Object.keys(vars).length ? `:root{${Object.entries(vars).map(([k, v]) => `${k}:${v}`).join(";")}}\n` : "";
  css += p.css ? p.css + "\n" : "";
  if (p.tone === "dark") css += `:root{color-scheme:dark}\n`;
  if (theme.scale && theme.scale !== 1) css += `body{zoom:${theme.scale}}\n`;
  if (theme.backdrop !== "none") {
    const a = Math.min(0.95, Math.max(0.05, +theme.tint || 0.42));
    const clear = p.tone === "dark" ? `rgba(16,16,16,${a.toFixed(3)})` : `rgba(255,255,255,${(a * 0.8).toFixed(3)})`;
    const side = p.tone === "dark" ? `rgba(22,22,22,${(a * 0.7).toFixed(3)})` : `rgba(255,255,255,${(a * 0.6).toFixed(3)})`;
    const glass = p.tone === "dark" ? `rgba(40,40,40,${(a * 0.9).toFixed(3)})` : `rgba(255,255,255,${a.toFixed(3)})`;
    css += `html,body{background:transparent!important}.backdrop{display:none!important}:root{--panel:${clear};--side-bg:${side};--bg-base:transparent;--glass:${glass}}\n`;
  }
  return css;
}

function paint(theme) {
  style("cascadeThemeBase").textContent = compose(theme);
  const custom = theme.css || "";
  if (typeof applyCustomCss === "function" && typeof DEFAULT_CSS === "string") applyCustomCss(custom || DEFAULT_CSS);
  else style("cascadeCustomCss").textContent = custom;
  document.documentElement.dataset.cascadeTone = (PRESETS[presetOf(theme.preset)]).tone;
  if (theme.palette && PALETTES[theme.palette]) document.documentElement.dataset.palette = theme.palette;
  else delete document.documentElement.dataset.palette;
}

function persist() {
  const theme = { preset: T.preset, palette: T.palette, accent: T.accent, scale: +T.scale || 1, css: T.css, backdrop: T.backdrop, tint: +T.tint || 0.42, render: T.render };
  try { if (typeof store === "object") store.set("css", T.css || (typeof DEFAULT_CSS === "string" ? DEFAULT_CSS : "")); } catch {}
  B.saveConfig({ theme });
}

function fromConfig(c) {
  const t = (c && c.theme) || {};
  Object.assign(T, { preset: presetOf(t.preset), palette: "", accent: "", scale: +t.scale || 1, css: t.css || "", backdrop: t.backdrop || "none", tint: +t.tint || 0.42, render: t.render || "browser" });
  if (!T.css) {
    try {
      const old = typeof store === "object" ? store.get("css", null) : null;
      // The old default custom CSS painted a blue accent and navy text over every theme; it is not a custom theme.
      if (old && (typeof DEFAULT_CSS !== "string" || old !== DEFAULT_CSS) && !old.includes("--accent: #4478d6")) T.css = old;
    } catch {}
  }
  paint(T);
}

const swatch = (id, p) => {
  const dark = p.tone === "dark", bg = dark ? "#000000" : "#ffffff", fg = dark ? "#ffffff" : "#000000", ac = fg, panel = dark ? "#141414" : "#f2f2f2";
  return `<button data-theme-preset="${id}" title="${esc(p.name)}" style="display:flex;flex-direction:column;gap:6px;align-items:stretch;width:112px;padding:6px;border-radius:12px;border:1.5px solid ${T.preset === id ? "var(--accent)" : "var(--line)"};background:var(--glass);cursor:pointer">
<span style="display:block;height:54px;border-radius:8px;background:${bg};position:relative;overflow:hidden;border:1px solid var(--line-2)"><span style="position:absolute;left:8px;top:8px;right:28px;height:8px;border-radius:4px;background:${fg};opacity:.8"></span><span style="position:absolute;left:8px;top:22px;right:8px;bottom:8px;border-radius:6px;background:${panel}"></span><span style="position:absolute;right:8px;top:6px;width:12px;height:12px;border-radius:50%;background:${ac}"></span></span>
<span style="font-size:11.5px;text-align:center">${esc(p.name)}</span></button>`;
};

VIEWS.appearance = () => {
  if (T.draft === null) T.draft = T.css;
  const scales = [[0.9, "Compact"], [1, "Default"], [1.1, "Large"], [1.2, "Larger"]];
  const seg = (attr, list, now) => `<div class="seg">${list.map(([v, l]) => `<button data-${attr}="${v}" class="${String(now) === String(v) ? "active" : ""}">${l}</button>`).join("")}</div>`;
  return `<div class="sec first">Theme</div>
<div class="flex" style="gap:10px;flex-wrap:wrap">${Object.entries(PRESETS).map(([id, p]) => swatch(id, p)).join("")}</div>
${row("Interface size", "Scales text and controls in the whole window.", seg("theme-scale", scales, T.scale))}
${window.CascadeWeb ? row("View", "The desktop interface, or a terminal view of the same chats.", `<div class="seg"><button class="active">Desktop</button><button data-web="cli">CLI</button></div>`) + row("Model file", "Add a GGUF file from this device.", `<button class="btn sm" data-web="gguf">Open GGUF</button>`) : ""}
<div class="sec">Themes from mods</div>
<p class="hint" style="margin-top:0">A mod can add themes with <code>[[ui.theme]]</code> in its cascade-mod.toml: a name, <code>dark = true</code> for dark themes, and color tokens such as --bg-base, --side-bg, --panel, --text, --text-3, --line, --hover and --accent. Mods that only add themes install without Developer mode and cannot do anything else. Their themes appear above next to the built-in ones. Transparency is not part of a theme; turn it on below with any theme.</p>
<div class="flex wrap" style="gap:8px"><button class="btn sm" data-theme-act="modImport">${ic("upload")}Add a theme mod</button><button class="btn sm" data-theme-act="modSave">${ic("download")}Save this look as a theme mod</button><button class="btn sm" data-theme-act="modTemplate">${ic("copy")}Copy a starter mod</button></div>
<div class="sec">Window</div>
${row("Transparent window", "Lets the desktop show through Cascade's window with Windows 11 materials. Mica tints with your wallpaper, Acrylic blurs what is behind the window, Mica Alt is a deeper tint. Works with every theme. Uses a little more graphics power.", seg("theme-backdrop", BACKDROPS, T.backdrop))}
${T.backdrop !== "none" ? row("See-through amount", "How much of the desktop shows through panels and the sidebar.", `<span class="flex" style="gap:10px"><input type="range" id="themeTint" min="5" max="95" step="1" value="${Math.round(100 - (+T.tint || 0.42) * 100)}" style="width:180px"><span class="hint" id="themeTintValue">${Math.round(100 - (+T.tint || 0.42) * 100)}%</span></span>`) : ""}
${row("Rendering", "Browser draws the window with the web view. Native draws it with Nrl, Cascade's own renderer, with no web view: lighter and faster, but screens not moved to Nrl yet open in Browser mode. Takes effect the next time Cascade starts.", seg("theme-render", [["browser", "Browser"], ["native", "Native"]], T.render))}
<div class="sec">Custom CSS</div>
<p class="hint" style="margin-top:0">Write CSS on top of the theme. Every color is a variable on :root, for example --accent, --text, --panel, --glass and --line; classes such as .sidebar, .msg and .composer style parts of the window. Changes preview as you type and are kept after you save. CSS cannot load anything from the internet: the window's security policy only allows Cascade's own files.</p>
<textarea class="textarea editor" id="themeCss" spellcheck="false" style="min-height:220px;font-family:var(--mono);font-size:12px" placeholder=":root { --accent: #7c5cff; }\n.sidebar { backdrop-filter: blur(24px); }">${esc(T.draft)}</textarea>
<div class="flex wrap mt" style="gap:8px"><button class="btn primary sm" data-theme-act="save">${ic("check")}Save</button><button class="btn sm" data-theme-act="revert">${ic("undo")}Revert</button><button class="btn sm" data-theme-act="import">${ic("upload")}Import theme</button><button class="btn sm" data-theme-act="export">${ic("copy")}Copy theme</button><button class="btn sm" data-theme-act="download">Save theme file</button><button class="btn sm danger" data-theme-act="reset">${ic("refresh")}Reset everything</button></div>
<p class="hint">A theme file is plain CSS with the theme, accent, size and window settings in its first line, so it can be shared and imported on another computer. Read imported themes before saving them: CSS can hide or move parts of the window.</p>
<input type="file" id="themeFile" accept=".css,text/css" style="display:none">`;
};

const ALIAS = { "--bg": "--bg-base", "--fg": "--text", "--muted": "--text-3", "--surface": "--panel", "--border": "--line", "--sidebar": "--side-bg" };
async function loadModThemes() {
  let list = [];
  try { list = (await call("mods_themes")) || []; } catch {}
  Object.keys(PRESETS).filter(k => k.startsWith("mod:")).forEach(k => delete PRESETS[k]);
  list.forEach(t => {
    const own = {};
    Object.entries(t.tokens || {}).forEach(([k, v]) => { own[ALIAS[k] || k] = v; });
    const vars = Object.assign({}, t.dark ? PRESETS.dark.vars : {}, own);
    PRESETS[`mod:${t.module}/${t.name}`] = { name: t.name.replace(/[-_]+/g, " ").replace(/^./, c => c.toUpperCase()), tone: t.dark ? "dark" : "light", vars, css: t.dark ? DARK_BASE + ".backdrop{display:none!important}" : "body{background:var(--bg-base,#f7faff)}", mod: t.module };
  });
}
function safeToken(k, v) {
  return /^--[a-z0-9-]{1,46}$/.test(k) && typeof v === "string" && v.length > 0 && v.length <= 160 && /^[a-zA-Z0-9 #%.,()\-_\/'"]+$/.test(v) && !/url|expression|image|import|attr|var\(/i.test(v);
}
function modText(starter) {
  const p = starter ? PRESETS.dark : PRESETS[presetOf(T.preset)];
  const vars = Object.assign({}, p.vars);
  if (!starter && T.accent) vars["--accent"] = T.accent;
  const keep = Object.entries(vars).filter(([k, v]) => safeToken(k, v)).slice(0, 128);
  const base = starter ? "my-theme" : ("my-" + String(p.name || "theme")).toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/-+$/, "");
  return `[mod]\nid = "${base}"\nversion = "1.0.0"\napi = 1\nname = "${starter ? "My theme" : String(p.name || "Theme") + " (mine)"}"\ndescription = "A Cascade theme."\n\n[[ui.theme]]\nname = "${base}"\ndark = ${p.tone === "dark" ? "true" : "false"}\n[ui.theme.tokens]\n${keep.map(([k, v]) => `"${k}" = ${JSON.stringify(v)}`).join("\n")}\n`;
}
B.loadModThemes = loadModThemes;

function exported() {
  const head = { preset: T.preset, accent: T.accent, scale: T.scale, backdrop: T.backdrop };
  return `${FILE_MARK}${JSON.stringify(head)} */\n${(T.draft ?? T.css) || ""}`;
}

function imported(text) {
  if (text.length > 256 * 1024) { toast("That theme is larger than 256 KB"); return; }
  let css = text;
  if (text.startsWith(FILE_MARK)) {
    const end = text.indexOf("*/");
    try {
      const head = JSON.parse(text.slice(FILE_MARK.length, end).trim());
      if (PRESETS[head.preset]) T.preset = head.preset;
      T.accent = /^#[0-9a-f]{6}$/i.test(head.accent || "") ? head.accent : "";
      if (+head.scale >= 0.85 && +head.scale <= 1.3) T.scale = +head.scale;
      if (BACKDROPS.some(b => b[0] === head.backdrop)) setBackdrop(head.backdrop);
    } catch {}
    css = text.slice(end + 2).replace(/^\s*\n/, "");
  }
  T.draft = css;
  paint(Object.assign({}, T, { css }));
  renderSettings();
  toast("Theme loaded: check it, then Save");
}

async function setBackdrop(kind) {
  T.backdrop = kind;
  try { await call("set_backdrop", { backdrop: kind }); } catch (e) { fail(e); }
  paint(T);
  persist();
}

let previewTimer = 0;
document.addEventListener("input", e => {
  const t = e.target;
  if (!t) return;
  if (t.id === "themeCss") {
    T.draft = t.value;
    clearTimeout(previewTimer);
    previewTimer = setTimeout(() => paint(Object.assign({}, T, { css: T.draft })), 250);
  } else if (t.id === "themeAccent") {
    T.accent = t.value;
    paint(Object.assign({}, T, { css: T.draft ?? T.css }));
    clearTimeout(previewTimer);
    previewTimer = setTimeout(persist, 400);
  }
}, true);

document.addEventListener("change", e => {
  const t = e.target;
  if (!t || t.id !== "themeFile" || !t.files || !t.files[0]) return;
  const file = t.files[0];
  t.value = "";
  file.text().then(imported).catch(fail);
}, true);

document.addEventListener("click", e => {
  const x = e.target.closest && e.target.closest("[data-theme-palette],[data-theme-preset],[data-theme-scale],[data-theme-backdrop],[data-theme-render],[data-theme-act]");
  if (!x) return;
  e.stopPropagation();
  const d = x.dataset;
  if (d.themePalette !== undefined) { T.palette = d.themePalette; paint(Object.assign({}, T, { css: T.draft ?? T.css })); persist(); renderSettings(); return; }
  if (d.themePreset) { T.preset = d.themePreset; paint(Object.assign({}, T, { css: T.draft ?? T.css })); persist(); renderSettings(); return; }
  if (d.themeScale) { T.scale = +d.themeScale; paint(Object.assign({}, T, { css: T.draft ?? T.css })); persist(); renderSettings(); return; }
  if (d.themeBackdrop) { setBackdrop(d.themeBackdrop).then(renderSettings); return; }
  if (d.themeRender) { T.render = d.themeRender; persist(); toast(T.render === "native" ? "Native rendering starts with the next launch" : "Browser rendering starts with the next launch"); renderSettings(); return; }
  switch (d.themeAct) {
    case "accentReset": T.accent = ""; paint(T); persist(); renderSettings(); break;
    case "save": T.css = ($("#themeCss") || {}).value ?? T.draft ?? ""; T.draft = T.css; paint(T); persist(); toast("Theme saved"); break;
    case "revert": T.draft = T.css; paint(T); renderSettings(); break;
    case "import": { const f = $("#themeFile"); if (f) f.click(); break; }
    case "export": (typeof copyText === "function" ? copyText : t => navigator.clipboard.writeText(t))(exported()); break;
    case "download": {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([exported()], { type: "text/css" }));
      a.download = "cascade-theme.css";
      document.body.appendChild(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
      break;
    }
    case "modImport":
      call("mods_import").then(async made => { if (!made) return; await loadModThemes(); toast(`${made.mod ? made.mod.name : "Mod"} installed`); renderSettings(); }).catch(fail);
      break;
    case "modSave": {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([modText(false)], { type: "application/toml" }));
      a.download = "cascade-mod.toml";
      document.body.appendChild(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
      break;
    }
    case "modTemplate": (typeof copyText === "function" ? copyText : t => navigator.clipboard.writeText(t))(modText(true)); break;
    case "reset":
      Object.assign(T, { preset: "dark", accent: "", scale: 1, css: "", draft: "" });
      setBackdrop("none").then(renderSettings);
      break;
  }
}, true);

const baseApplyCss = ACTS && ACTS.applyCss;
if (baseApplyCss) ACTS.applyCss = () => { baseApplyCss(); const v = SD.dev && SD.dev.css; T.css = v && (typeof DEFAULT_CSS !== "string" || v !== DEFAULT_CSS) ? v : ""; T.draft = T.css; persist(); };
const baseRestoreCss = ACTS && ACTS.restoreCss;
if (baseRestoreCss) ACTS.restoreCss = () => { baseRestoreCss(); T.css = ""; T.draft = ""; persist(); };

B.setTheme = async function (patch) {
  if (patch.backdrop !== undefined && patch.backdrop !== T.backdrop) await setBackdrop(patch.backdrop);
  if (patch.preset && PRESETS[patch.preset]) { T.preset = patch.preset; paint(Object.assign({}, T, { css: T.draft ?? T.css })); persist(); }
};
B.themePresets = () => Object.entries(PRESETS).map(([id, p]) => ({ id, name: p.name, tone: p.tone, bg: p.tone === "dark" ? "#000000" : "#ffffff", text: p.tone === "dark" ? "#ffffff" : "#000000", accent: p.tone === "dark" ? "#ffffff" : "#000000", panel: p.tone === "dark" ? "#121212" : "#f2f2f2" }));
B.theme = T;

let tintTimer = 0;
document.addEventListener("input", e => {
  if (!e.target || e.target.id !== "themeTint") return;
  T.tint = Math.min(0.95, Math.max(0.05, 1 - (+e.target.value) / 100));
  const v = $("#themeTintValue"); if (v) v.textContent = e.target.value + "%";
  paint(Object.assign({}, T, { css: T.draft ?? T.css }));
  clearTimeout(tintTimer); tintTimer = setTimeout(persist, 400);
});

B.ready && B.ready.then(async () => { await loadModThemes(); if (B.boot) fromConfig(B.boot.config); });
})();
