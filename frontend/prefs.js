// This file is the preferences page. It builds the list of preference tabs, reads the feature flags and the extension list from the backend, and fills the views with the values. It extends the base settings views with the extra groups it needs.
//
//
// - `TABS` and `at(id, entry)`: the list of tabs and a helper that inserts a tab after another one.
// - `key(id)`: turns a dotted id into a form key.
// - `GROUPS`: the names of the preference groups.
// - `fromConfig(c)`: reads the preference values from the configuration.
// - `loadFeatures` and `loadExtensions`: load feature flags and installed extensions.
// - `VIEWS` extensions: the general view and the toggle switch behaviour, extended from the base page.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;

const at = (id, entry) => { const i = TABS.findIndex(t => t[0] === id); TABS.splice(i + 1, 0, entry); };
at("general", ["account", "Account", "users"]);
at("account", ["capabilities", "Capabilities", "zap"]);
at("skills", ["extensions", "Extensions", "link"]);

SD.acct = { full_name: "", call_me: "", work: "", preferences: "", avatar: "", onboarded: false };
SD.feat = {};
SD.features = [];
SD.ext = null;
SD.extra.tray = true;
SD.extra.awake = false;
const key = id => id.replace(/\./g, "__");
const GROUPS = { tools: "Assistant tools", search: "Search", browser: "Browser", automation: "Automation", connectors: "Connectors", media: "Media", privacy: "Privacy", developer: "Developer" };

function fromConfig(c) {
  if (!c) return;
  Object.assign(SD.acct, { full_name: "", call_me: "", work: "", preferences: "", avatar: "", onboarded: false }, c.profile || {});
  SD.extra.tray = c.close_to_tray !== false;
  SD.extra.awake = !!c.keep_awake;
}

async function loadFeatures() {
  try {
    SD.features = await call("features_list");
    SD.features.forEach(f => { SD.feat[key(f.feature.id)] = !!f.on; });
  } catch (e) { fail(e); }
}

async function loadExtensions() {
  try {
    const [connectors, mods] = await Promise.all([call("connectors_list"), call("mods_list").catch(() => ({ mods: [], errors: [] }))]);
    SD.ext = { connectors, mods };
  } catch (e) { SD.ext = { connectors: { status: [], servers: [] }, mods: { mods: [], errors: [] } }; fail(e); }
  if ($("#setBody") && tab === "extensions") renderSettings();
}

VIEWS.account = () => `<div class="sec first">Profile</div>
${row("Profile picture", "Shown next to your name in the sidebar. It stays on this computer.", `<span class="flex" style="gap:10px">${B.avatar ? B.avatar(40) : ""}<button class="btn sm" data-shell="avatarPick">Choose picture</button>${SD.acct.avatar ? `<button class="btn sm" data-shell="avatarClear">Remove</button>` : ""}</span>`)}
${row("Full name", "Used when Cascade writes on your behalf, for example in emails or documents.", `<input class="input" style="width:240px" data-acct="full_name" value="${esc(SD.acct.full_name)}" maxlength="200" autocomplete="name">`)}
${row("What should Cascade call you?", "The name or form of address Cascade uses when it talks to you.", `<input class="input" style="width:240px" data-acct="call_me" value="${esc(SD.acct.call_me)}" maxlength="200">`)}
${row("What best describes your work?", "Helps Cascade pick examples, depth and vocabulary that fit you.", `<input class="input" style="width:240px" data-acct="work" value="${esc(SD.acct.work)}" maxlength="200" placeholder="For example: backend developer">`)}
<div class="sec">Personal preferences</div>
<textarea class="textarea" style="min-height:110px" data-acct="preferences" placeholder="What Cascade should keep in mind in every answer, for example: keep answers short, show code first, use metric units">${esc(SD.acct.preferences)}</textarea>
<p class="hint">Sent with every message as part of the instructions, including to cloud models you connect. Leave a field empty to keep it private.</p>
<div class="sec">Assistant persona &amp; general instructions</div>
<textarea class="textarea" style="min-height:130px" data-bind="set.persona" placeholder="Describe how Cascade should behave in every mode">${esc(S.set.persona)}</textarea>
<p class="hint">Applies everywhere. Mode-specific instructions live under Instructions.</p>`;

VIEWS.capabilities = () => {
  if (!SD.features.length) { loadFeatures().then(() => tab === "capabilities" && renderSettings()); return `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`; }
  const groups = {};
  SD.features.filter(f => !/^(mod|developer)\./.test(f.feature.id)).forEach(f => { (groups[f.feature.group] = groups[f.feature.group] || []).push(f); });
  return Object.entries(groups).map(([g, list], i) => `<div class="sec${i ? "" : " first"}">${GROUPS[g] || g}</div>` + list.map(f => row(esc(f.feature.name), f.feature.description + (f.feature.sends_data ? " Sends data off this computer when used." : ""), sw("feat." + key(f.feature.id)))).join("\n")).join("\n");
};

VIEWS.extensions = () => {
  if (!SD.ext) { loadExtensions(); return `<div class="skel" aria-label="Loading"><i></i><i></i><i></i></div>`; }
  const c = SD.ext.connectors, m = SD.ext.mods;
  const pill = (on, text) => `<span class="pill" style="font-size:11px;padding:2px 8px;border-radius:99px;background:${on ? "var(--accent-soft)" : "var(--line-2)"};color:${on ? "var(--accent)" : "var(--text-3)"}">${text}</span>`;
  const connectors = c.status.map(s => row(esc(s.manifest.name), (s.manifest.description || "") + (s.missing && s.missing.length ? ` Needs: ${s.missing.join(", ")}.` : ""), `<span class="flex" style="gap:8px">${pill(s.enabled, s.enabled ? `${s.granted.length} permissions` : "Off")}<button class="switch ${s.enabled ? "on" : ""}" data-conn="${esc(s.manifest.id)}" role="switch" aria-checked="${!!s.enabled}"><i></i></button></span>`)).join("\n");
  const servers = c.servers.map(s => row(esc(s.name), s.description || "Model Context Protocol server", pill(true, `${(s.tools || []).length} tools`))).join("\n");
  const mods = m.mods.map(x => row(esc(x.manifest.name || x.manifest.id), `${x.manifest.description || ""} Version ${esc(x.manifest.version)}.`, `<button class="switch ${x.enabled ? "on" : ""}" data-modset="${esc(x.manifest.id)}" role="switch" aria-checked="${!!x.enabled}"><i></i></button>`)).join("\n");
  return `<div class="sec first">Install</div>
<div class="flex" style="gap:8px;flex-wrap:wrap"><button class="btn sm" data-act="installYaml">${ic("upload")}Install plugin file</button><button class="btn sm" data-act="importFolder">${ic("folder")}Install plugin folder</button><button class="btn sm" data-act="extRefresh">${ic("refresh")}Refresh</button></div>
<p class="hint">Extensions never get more access than you grant: every connector permission, network domain and sandbox rule is still checked by Cascade.</p>
<div class="sec">Connectors</div>${connectors || `<div class="empty-list">No connectors</div>`}
<div class="sec">MCP servers</div>${servers || `<div class="empty-list">No MCP servers configured</div>`}
<div class="sec">Mods</div>${mods || `<div class="empty-list">No mods installed</div>`}${(m.errors || []).map(e => `<p class="hint">${esc(e)}</p>`).join("")}`;
};
ACTS.extRefresh = () => { SD.ext = null; renderSettings(); };

const baseGeneral = VIEWS.general;
VIEWS.general = function () {
  let html = baseGeneral();
  const a = html.indexOf('<div class="sec">Persona &amp; General Instructions</div>'), b = html.indexOf('<div class="sec">Notifications</div>');
  if (a >= 0 && b > a) html = html.slice(0, a) + html.slice(b);
  return html + `\n<div class="sec">Desktop app</div>
${row("Keep running in the tray", "Closing the window keeps Cascade running in the system tray so scheduled tasks and long jobs continue. Quit from the tray icon.", sw("extra.tray"))}
${row("Keep computer awake", "Stops the computer from sleeping while Cascade is answering or making a 3D model. The screen may still turn off.", sw("extra.awake"))}`;
};

let profileTimer = 0;
document.addEventListener("input", e => {
  const f = e.target && e.target.dataset && e.target.dataset.acct;
  if (!f) return;
  SD.acct[f] = e.target.value;
  clearTimeout(profileTimer);
  profileTimer = setTimeout(() => B.saveConfig({ profile: Object.assign({}, SD.acct) }), 400);
}, true);

document.addEventListener("click", async e => {
  const conn = e.target.closest && e.target.closest("[data-conn]");
  const mod = e.target.closest && e.target.closest("[data-modset]");
  if (!conn && !mod) return;
  e.stopPropagation();
  try {
    if (conn) {
      const s = SD.ext.connectors.status.find(x => x.manifest.id === conn.dataset.conn);
      if (!s) return;
      if (s.enabled) await call("connector_disable", { id: s.manifest.id });
      else await call("connector_enable", { id: s.manifest.id, abilities: s.granted.length ? s.granted : (s.manifest.abilities || []).filter(a => !a.kind || a.kind === "read").map(a => a.id) });
      SD.ext.connectors = await call("connectors_list");
    } else {
      const x = SD.ext.mods.mods.find(v => v.manifest.id === mod.dataset.modset);
      if (!x) return;
      SD.ext.mods = await call("mods_set", { id: x.manifest.id, on: !x.enabled });
    }
  } catch (err) { fail(err); }
  renderSettings();
}, true);

const baseToggle = toggleSw;
window.toggleSw = function (x) {
  const k = String(x.dataset.sw);
  if (k.startsWith("feat.")) {
    const id = k.slice(5).replace(/__/g, ".");
    baseToggle(x);
    const on = !!SD.feat[k.slice(5)];
    call("feature_set", { id, on }).then(list => { SD.features = list; list.forEach(f => { SD.feat[key(f.feature.id)] = !!f.on; }); if (tab === "capabilities") renderSettings(); }).catch(err => { SD.feat[k.slice(5)] = !on; setSw(x, !on); fail(err); });
    return;
  }
  if (k === "extra.tray" || k === "extra.awake") {
    baseToggle(x);
    B.saveConfig({ close_to_tray: !!SD.extra.tray, keep_awake: !!SD.extra.awake });
    return;
  }
  baseToggle(x);
};

B.ready && B.ready.then(() => { if (B.boot) fromConfig(B.boot.config); loadFeatures(); });
})();
