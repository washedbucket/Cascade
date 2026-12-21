// Browser only: a terminal view of the same chats and the picker that adds a model file, both reached from
// Settings > Appearance. The terminal view mirrors the CLI's look; it is not the CLI itself.

(() => {
const W = window.CascadeWeb;
document.head.insertAdjacentHTML("beforeend", `<style>
#sbNav [data-nav]:not([data-nav="models"],[data-nav="library"],[data-nav="ide"],[data-nav="editor"]),
#stCreate,#stMore,#webBtn,#termBtn,.topbar [data-mode-tab],#modeToggle,#permSeg,#wsRow{display:none!important}
#sbNav [data-nav="editor"][hidden]{display:flex!important}#sbNav .sb-item[data-nav="editor"]{padding-left:10px;height:35px}
</style>`);
document.head.insertAdjacentHTML("beforeend", `<style>
#webBack{all:unset;position:absolute;top:12px;right:14px;cursor:pointer;padding:5px 10px;border-radius:7px;border:1px solid #555}
#webBack:focus-visible{outline:2px solid currentColor}
#webCli{position:fixed;inset:0;z-index:1999;display:flex;flex-direction:column;padding:20px 24px;background:#0c0c0c;color:#ececec;font:13px/1.5 "Cascade Mono",Consolas,monospace}
#webCli[hidden]{display:none}
#webCli.light{background:#fff;color:#181818}
#webLogo{margin:0 0 14px;line-height:1.15;color:#ececec;white-space:pre}
#webCli.light #webLogo{color:#181818}
#webLogo i{font-style:normal;color:#7d7d7d}
#webOut{flex:1;overflow:auto;white-space:pre-wrap;word-break:break-word}
#webOut .you{color:#9a9a9a}
#webCli form{display:flex;gap:8px;border-left:2px solid currentColor;padding:8px 10px;background:rgba(127,127,127,.12)}
#webCli input{all:unset;flex:1}
</style>`);
document.body.insertAdjacentHTML("beforeend", `<div id="webCli" hidden><button id="webBack" type="button">Desktop</button>
<pre id="webLogo" aria-label="cascade"></pre><div id="webOut" role="log" aria-live="polite"></div>
<form><span>&gt;</span><input aria-label="Message or command" autocomplete="off" spellcheck="false" placeholder="Message, or /help"></form></div>
<input id="webModel" type="file" accept=".gguf" hidden>`);

const cli = document.getElementById("webCli"), out = document.getElementById("webOut"), form = cli.querySelector("form"), line = form.querySelector("input");
const picker = document.getElementById("webModel");

// "cascade" in the CLI's half-block letters; "cas" muted.
const GLYPHS = { c: ["    ", "█▀▀▀", "█   ", "▀▀▀▀"], a: ["    ", "▀▀▀█", "█▀▀█", "▀▀▀▀"], s: ["    ", "█▀▀▀", "▀▀▀█", "▀▀▀▀"], d: ["   █", "█▀▀█", "█  █", "▀▀▀▀"], e: ["    ", "█▀▀█", "█▀▀▀", "▀▀▀▀"] };
document.getElementById("webLogo").innerHTML = [0, 1, 2, 3].map(row => "<i>" + [..."cas"].map(k => GLYPHS[k][row]).join(" ") + "</i> " + [..."cade"].map(k => GLYPHS[k][row]).join(" ")).join("\n");

let session = null, model = null, turn = null;
function print(text, cls) {
  const el = document.createElement("div");
  if (cls) el.className = cls;
  el.textContent = text;
  out.append(el);
  out.scrollTop = out.scrollHeight;
  return el;
}
const names = async () => (await W.invoke("local_models")).map(m => m.id);

async function showSession() {
  out.replaceChildren();
  const id = typeof S !== "undefined" && S.active;
  session = null;
  if (id) { try { const s = await W.invoke("load_session", { id }); session = s.id; for (const m of s.messages) print((m.role === "user" ? "> " : "") + m.content, m.role === "user" ? "you" : ""); } catch (_) {} }
  if (!session) print("Open a GGUF model with /open, then type a message. /help lists the commands.", "you");
}

async function show(view) {
  const isCli = view === "cli";
  if (isCli === !cli.hidden) return;
  cli.hidden = !isCli;
  if (isCli) { if (!turn) await showSession(); line.focus(); return; }
  const B = window.CascadeBridge;
  if (!B) return;
  await B.refreshSessions();
  const c = S.convs.find(x => x.id === session);
  if (c) { S.active = c.id; try { B.adoptSession(await W.invoke("load_session", { id: c.id })); } catch (e) { console.error(e); } }
  renderAll();
}

const HELP = "/open        add a GGUF file\n/models      list the models\n/model NAME  use one\n/new         start a new chat\n/theme       dark or light\n/stop        stop the answer\n/desktop     back to the desktop view";
async function run(text) {
  const [command, ...rest] = text.split(" ");
  if (command === "/help") return print(HELP);
  if (command === "/open") return picker.click();
  if (command === "/models") return print((await names()).join("\n") || "No model yet: /open");
  if (command === "/model") { const want = rest.join(" "); if (!(await names()).includes(want)) return print("No model named " + want); model = want; return print("Using " + want); }
  if (command === "/new") { session = null; if (typeof S !== "undefined") S.active = null; return out.replaceChildren(); }
  if (command === "/theme") return cli.classList.toggle("light");
  if (command === "/stop") return W.invoke("cancel_turn");
  if (command === "/desktop") return show("desktop");
  if (command.startsWith("/")) return print("Unknown command: " + command);
  const all = await names();
  const use = all.includes(model) ? model : all[0];
  if (!use) return print("Add a model first: /open");
  if (turn) return print("Still answering. /stop to stop.");
  print("> " + text, "you");
  const started = await W.invoke("send_message", { request: { session_id: session, mode: "chat", prompt: text, model: "local:" + use } });
  session = started.session.id;
  if (typeof S !== "undefined") S.active = session;
  turn = { id: started.turn_id, el: print("…") , text: "" };
}
W.listen("cascade://turn", ({ payload: p }) => {
  if (!turn || p.turn_id !== turn.id) return;
  if (p.kind === "token") { turn.text += p.text; turn.el.textContent = turn.text; out.scrollTop = out.scrollHeight; return; }
  if (p.kind === "error") turn.el.textContent = "Error: " + p.error;
  if (p.kind === "cancelled") print("Stopped.", "you");
  turn = null;
});

form.addEventListener("submit", e => {
  e.preventDefault();
  const text = line.value.trim();
  line.value = "";
  if (text) run(text).catch(err => print("Error: " + err.message));
});
// The desktop interface has page-wide shortcuts; keys typed in the terminal stay in it.
cli.addEventListener("keydown", e => e.stopPropagation());
document.getElementById("webBack").onclick = () => show("desktop").catch(console.error);
document.addEventListener("click", e => {
  const b = e.target.closest("[data-web],[data-nav]");
  if (!b) return;
  if (b.dataset.web === "gguf") picker.click();
  else if (b.dataset.web === "cli") { if (typeof closeModal === "function") closeModal(); show("cli").catch(console.error); }
  else if (b.dataset.nav === "editor") { e.stopPropagation(); location.href = "studio/index.html"; }
}, true);
picker.addEventListener("change", async () => {
  const file = picker.files[0];
  picker.value = "";
  if (!file) return;
  try {
    model = await W.addModel(file);
    const B = window.CascadeBridge;
    if (B) { S.model = "local:" + model; B.applyModels(await W.invoke("bootstrap")); renderAll(); }
    if (!cli.hidden) print("Added " + model);
  } catch (e) { if (cli.hidden) alert(e.message); else print("Error: " + e.message); }
});
})();
