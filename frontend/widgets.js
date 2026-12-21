// This file draws the interactive widgets that appear inside assistant replies. A widget can be a set of flashcards, a quiz, a question, a task, or a checklist. The file parses the widget description, renders it, stores the answers, schedules reminders from a trigger, offers a study mode, and exports flashcards to Anki.
//
//
// - `KINDS`: the widget kinds that are supported.
// - `SPECS` and `STATE`: the parsed widget specs and the saved answers.
// - `hash` and `store`: identify a widget and save its state.
// - `parse(kind, src)`: reads the widget description.
// - `describeWhen` and `trigger`: describe and evaluate the time a widget is due. Days use `DAYS`.
// - `render(kind, key)` and `widget(kind, src, streaming)`: draw a widget, including while the reply is still streaming.
// - `repaint` and `fresh`: redraw a widget, or start it again.
// - `reply(message)`: handles a widget reply.
// - `anki(cards)`: builds an Anki export.
// - `STUDY`: the study mode.

(() => {
const B = window.CascadeBridge;
if (!B) return;
const { call, fail } = B;
const KINDS = new Set(["flashcards", "quiz", "ask", "task", "checklist"]);
const SPECS = new Map();
const STATE = new Map();
const DAYS = { mon: "Mon", tue: "Tue", wed: "Wed", thu: "Thu", fri: "Fri", sat: "Sat", sun: "Sun" };

document.head.insertAdjacentHTML("beforeend", `<style>
.sw{border:1px solid var(--line);border-radius:14px;background:var(--panel);padding:14px 16px;margin:10px 0;display:grid;gap:10px}
.sw-head{display:flex;align-items:center;gap:8px;font-weight:600;color:var(--heading)}
.sw-head .grow{flex:1}
.sw-sub{font-size:11.5px;color:var(--text-3);font-weight:400}
.sw-card{min-height:120px;border:1px solid var(--line-2);border-radius:12px;display:grid;place-items:center;padding:18px;text-align:center;cursor:pointer;background:var(--code-bg);transition:transform .2s var(--ease)}
.sw-card:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.sw-card .side{font-size:10.5px;letter-spacing:.06em;text-transform:uppercase;color:var(--text-3);margin-bottom:6px}
.sw-row{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
.sw-choice{text-align:left;width:100%;justify-content:flex-start}
.sw-choice.right{border-color:var(--green);background:color-mix(in srgb,var(--green) 12%,transparent)}
.sw-choice.wrong{border-color:var(--red);background:color-mix(in srgb,var(--red) 12%,transparent)}
.sw-why{font-size:12.5px;color:var(--text-2)}
.sw-check{display:flex;gap:8px;align-items:flex-start;cursor:pointer}
.sw-check input{margin-top:3px;accent-color:var(--accent)}
.sw-check.done span{text-decoration:line-through;color:var(--text-3)}
.sw-other{flex:1;min-width:160px;border:1px solid var(--line-2);border-radius:8px;background:transparent;color:var(--text);padding:6px 10px;font:inherit}
@media (prefers-reduced-motion:reduce){.sw-card{transition:none}}
</style>`);

function hash(text) {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) { h ^= text.charCodeAt(i); h = Math.imul(h, 16777619); }
  return (h >>> 0).toString(36);
}

function store(key, value) {
  try { if (value === undefined) return JSON.parse(localStorage.getItem("cascade.widget." + key) || "null"); localStorage.setItem("cascade.widget." + key, JSON.stringify(value)); } catch (_) { return null; }
  return null;
}

const text = v => typeof v === "string" ? v.trim() : "";

function parse(kind, src) {
  let v;
  try { v = JSON.parse(src); } catch (_) { return null; }
  if (!v || typeof v !== "object") return null;
  if (kind === "flashcards") {
    const cards = (Array.isArray(v.cards) ? v.cards : []).map(c => ({ front: text(c && c.front), back: text(c && c.back) })).filter(c => c.front && c.back).slice(0, 200);
    return cards.length ? { title: text(v.title) || "Flashcards", cards } : null;
  }
  if (kind === "quiz") {
    const questions = (Array.isArray(v.questions) ? v.questions : []).map(q => ({ q: text(q && q.q), choices: (Array.isArray(q && q.choices) ? q.choices : []).map(text).filter(Boolean).slice(0, 8), answer: Number(q && q.answer), why: text(q && q.why) })).filter(q => q.q && q.choices.length > 1 && q.answer >= 0 && q.answer < q.choices.length).slice(0, 50);
    return questions.length ? { title: text(v.title) || "Quiz", questions } : null;
  }
  if (kind === "ask") {
    const options = (Array.isArray(v.options) ? v.options : []).map(text).filter(Boolean).slice(0, 8);
    return text(v.question) ? { question: text(v.question), options, multi: !!v.multi, other: v.other !== false || !options.length } : null;
  }
  if (kind === "task") {
    const when = v.when && typeof v.when === "object" ? v.when : {};
    return text(v.title) ? { title: text(v.title).slice(0, 100), note: text(v.note).slice(0, 1000), prompt: text(v.prompt).slice(0, 4000), when } : null;
  }
  if (kind === "checklist") {
    const items = (Array.isArray(v.items) ? v.items : []).map(i => text(typeof i === "string" ? i : i && i.text)).filter(Boolean).slice(0, 100);
    return items.length ? { title: text(v.title) || "Checklist", items } : null;
  }
  return null;
}

function describeWhen(when) {
  if (when.in_minutes > 0) return `in ${when.in_minutes} min (${new Date(Date.now() + when.in_minutes * 60000).toLocaleString()})`;
  if (text(when.on)) { const d = new Date(when.on); return isNaN(d) ? "an unreadable date" : d.toLocaleString(); }
  if (text(when.at)) return `every ${Array.isArray(when.days) && when.days.length ? when.days.join(", ") : "day"} at ${when.at}`;
  if (when.every_minutes > 0) return `every ${when.every_minutes} min`;
  return "no time given";
}

function trigger(when) {
  if (when.in_minutes > 0) return { type: "once", at: new Date(Date.now() + Math.round(when.in_minutes) * 60000).toISOString() };
  if (text(when.on)) { const d = new Date(when.on); if (isNaN(d) || d < new Date()) throw new Error("the date is unreadable or already past"); return { type: "once", at: d.toISOString() }; }
  if (/^\d{1,2}:\d{2}$/.test(text(when.at))) {
    const days = (Array.isArray(when.days) ? when.days : []).map(d => DAYS[String(d).slice(0, 3).toLowerCase()]).filter(Boolean);
    return { type: "at", time: when.at.padStart(5, "0"), days };
  }
  if (when.every_minutes >= 1) return { type: "every", minutes: Math.round(when.every_minutes) };
  throw new Error("the task has no time");
}

function render(kind, key) {
  const s = SPECS.get(key), st = STATE.get(key);
  const head = (icon, title, sub, extra = "") => `<div class="sw-head">${ic(icon)}<span class="grow">${esc(title)}${sub ? ` <span class="sw-sub">${esc(sub)}</span>` : ""}</span>${extra}</div>`;
  if (kind === "flashcards") {
    return `<div class="sw" data-wkey="${key}">${head("book", s.title, `${s.cards.length} cards · kept with this chat`)}<div class="sw-row"><button class="btn sm primary" data-w="study">${ic("book")}Study</button><button class="btn sm" data-w="anki">${ic("copy")}Copy for Anki</button></div></div>`;
  }
  if (kind === "quiz") {
    const q = s.questions[st.at];
    if (!q) return `<div class="sw" data-wkey="${key}">${head("target", s.title, "finished")}<div><b>${st.score} of ${s.questions.length}</b> correct</div><div class="sw-row"><button class="btn sm primary" data-w="restart">${ic("refresh")}Try again</button><button class="btn sm" data-w="review">Ask Cascade to explain my mistakes</button></div></div>`;
    const picked = st.picked;
    const choices = q.choices.map((c, i) => `<button class="btn sw-choice${picked == null ? "" : i === q.answer ? " right" : i === picked ? " wrong" : ""}" data-w="pick" data-i="${i}" ${picked == null ? "" : "disabled"}>${String.fromCharCode(65 + i)}. ${esc(c)}</button>`).join("");
    return `<div class="sw" data-wkey="${key}">${head("target", s.title, `question ${st.at + 1} of ${s.questions.length} · ${st.score} correct`)}<div>${esc(q.q)}</div><div style="display:grid;gap:6px">${choices}</div>${picked != null && q.why ? `<div class="sw-why">${esc(q.why)}</div>` : ""}${picked != null ? `<div class="sw-row"><button class="btn sm primary" data-w="next">${st.at + 1 < s.questions.length ? "Next question" : "See score"}</button></div>` : ""}</div>`;
  }
  if (kind === "ask") {
    if (st.answered) return `<div class="sw" data-wkey="${key}">${head("message", s.question, "answered")}<div class="sw-why">${esc(st.answered)}</div></div>`;
    const opts = s.multi
      ? s.options.map((o, i) => `<label class="sw-check"><input type="checkbox" data-w="toggle" data-i="${i}" ${st.chosen.includes(i) ? "checked" : ""}><span>${esc(o)}</span></label>`).join("")
      : s.options.map((o, i) => `<button class="btn sw-choice" data-w="answer" data-i="${i}">${esc(o)}</button>`).join("");
    const other = s.other ? `<div class="sw-row"><input class="sw-other" data-w-other placeholder="${s.options.length ? "Something else" : "Your answer"}" aria-label="Your answer"><button class="btn sm${s.multi ? " primary" : ""}" data-w="submit">${s.multi ? "Send" : "Send answer"}</button></div>` : s.multi ? `<div class="sw-row"><button class="btn sm primary" data-w="submit">Send</button></div>` : "";
    return `<div class="sw" data-wkey="${key}">${head("message", s.question, s.multi ? "pick any" : "")}<div style="display:grid;gap:6px">${opts}</div>${other}</div>`;
  }
  if (kind === "task") {
    const saved = st.scheduled;
    return `<div class="sw" data-wkey="${key}">${head("bell", s.title, describeWhen(s.when))}${s.note ? `<div class="sw-why">${esc(s.note)}</div>` : ""}${s.prompt ? `<div class="sw-why">Cascade will run: ${esc(s.prompt)}</div>` : ""}<div class="sw-row">${saved ? `<span class="chip">${ic("check")}<span>Scheduled</span></span><button class="btn sm" data-w="open">Open tasks</button>` : `<button class="btn sm primary" data-w="schedule">${ic("clock")}Schedule</button>`}</div></div>`;
  }
  if (kind === "checklist") {
    const done = st.done.filter(Boolean).length;
    return `<div class="sw" data-wkey="${key}">${head("list", s.title, `${done} of ${s.items.length} done`)}<div style="display:grid;gap:6px">${s.items.map((item, i) => `<label class="sw-check${st.done[i] ? " done" : ""}"><input type="checkbox" data-w="tick" data-i="${i}" ${st.done[i] ? "checked" : ""}><span>${esc(item)}</span></label>`).join("")}</div></div>`;
  }
  return "";
}

function fresh(kind, key, spec) {
  if (kind === "quiz") return { at: 0, picked: null, score: 0, wrong: [] };
  if (kind === "ask") return { answered: store(key) || null, chosen: [] };
  if (kind === "task") return { scheduled: !!store(key) };
  if (kind === "checklist") return { done: store(key) || [] };
  return {};
}

function widget(kind, src, streaming) {
  const spec = parse(kind, src);
  if (!spec) return streaming || src.trim() === "" ? `<div class="sw"><div class="sw-head">${ic("sparkles")}<span class="sw-sub">Preparing ${esc(kind)}…</span></div></div>` : null;
  const key = kind[0] + hash(src);
  SPECS.set(key, spec);
  if (!STATE.has(key)) STATE.set(key, fresh(kind, key, spec));
  STATE.get(key).kind = kind;
  return render(kind, key);
}

const baseFmt = window.fmt;
window.fmt = function (t) {
  const value = String(t || "");
  if (!/```(flashcards|quiz|ask|task|checklist)\b/.test(value)) return baseFmt(value);
  const parts = value.split(/```/);
  let out = "";
  parts.forEach((part, i) => {
    if (i % 2 === 1) {
      const nl = part.indexOf("\n");
      const lang = (nl > 0 ? part.slice(0, nl) : part).trim().toLowerCase();
      if (KINDS.has(lang)) {
        const html = widget(lang, nl >= 0 ? part.slice(nl + 1) : "", i === parts.length - 1);
        if (html) { out += html; return; }
      }
      out += baseFmt("```" + part + "```");
    } else out += baseFmt(part);
  });
  return out;
};

function repaint(el, key) {
  const st = STATE.get(key);
  el.outerHTML = render(st.kind, key);
}

function reply(message) {
  if (S.typing) { toast("Wait for the current reply to finish"); return false; }
  input.value = message;
  autoGrow();
  send();
  return true;
}

$("#messages").addEventListener("click", async e => {
  const target = e.target.closest("[data-w]");
  const box = e.target.closest("[data-wkey]");
  if (!target || !box) return;
  e.stopPropagation();
  const key = box.dataset.wkey, st = STATE.get(key), spec = SPECS.get(key);
  if (!st || !spec) return;
  const act = target.dataset.w, i = +target.dataset.i;
  if (st.kind === "flashcards") {
    if (act === "study") STUDY.open(spec);
    else if (act === "anki") { copyText(anki(spec.cards)); toast("Copied as tab-separated cards for Anki import"); }
    return;
  } else if (st.kind === "quiz") {
    const q = spec.questions[st.at];
    if (act === "pick" && st.picked == null) { st.picked = i; if (i === q.answer) st.score++; else st.wrong.push(st.at); }
    else if (act === "next") { st.at++; st.picked = null; }
    else if (act === "restart") STATE.set(key, Object.assign(fresh("quiz", key, spec), { kind: "quiz" }));
    else if (act === "review") {
      const list = st.wrong.map(n => `- ${spec.questions[n].q} (right answer: ${spec.questions[n].choices[spec.questions[n].answer]})`).join("\n");
      reply(st.wrong.length ? `In the quiz "${spec.title}" I got these wrong. Explain each one simply and give me one new practice question per topic:\n${list}` : `I got every question in "${spec.title}" right. Give me a harder round.`);
      return;
    }
  } else if (st.kind === "ask") {
    const other = box.querySelector("[data-w-other]");
    let answer = null;
    if (act === "answer") answer = spec.options[i];
    else if (act === "toggle") { st.chosen = target.checked ? st.chosen.concat(i) : st.chosen.filter(x => x !== i); return; }
    else if (act === "submit") {
      const picked = st.chosen.map(n => spec.options[n]);
      const extra = other && other.value.trim();
      if (extra) picked.push(extra);
      if (!picked.length) { toast("Pick an option or type an answer"); return; }
      answer = picked.join(", ");
    }
    if (answer == null) return;
    if (!reply(answer)) return;
    st.answered = answer;
    store(key, answer);
  } else if (st.kind === "task") {
    if (act === "open") { if (window.openSettings) openSettings("automation"); return; }
    if (act !== "schedule" || st.scheduled) return;
    try {
      const steps = [{ type: "notify", title: spec.title, body: spec.note || spec.title }];
      if (spec.prompt) steps.push({ type: "prompt", text: spec.prompt });
      const c = conv();
      const chat = c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null;
      await call("routine_create", { draft: { name: spec.title, description: spec.note, trigger: trigger(spec.when), steps, mode: "Manual" }, chat, enabled: true });
      st.scheduled = true;
      store(key, true);
      toast("Task scheduled");
    } catch (err) { fail(err); return; }
  } else if (st.kind === "checklist") {
    if (act !== "tick") return;
    st.done[i] = target.checked;
    store(key, st.done);
  }
  repaint(box, key);
}, true);

function anki(cards) {
  return cards.map(c => `${c.front.replace(/[\t\n]/g, " ")}\t${c.back.replace(/[\t\n]/g, " ")}`).join("\n");
}

const STUDY = (() => {
  const cache = new Map();
  const seen = new Map();
  const view = { deck: null, flipped: false, all: false, current: null };
  $("#filePanel").insertAdjacentHTML("afterend", `<aside class="file-panel" id="studyPanel" hidden><div class="panel-head"><strong>Flashcards</strong><button class="icon-btn" id="studyClose" title="Close">${ic("x")}</button></div><div class="files" id="studyBody" style="padding:12px;display:grid;gap:10px;align-content:start"></div><div class="file-foot" id="studyFoot"></div></aside>`);
  $("#filesBtn").insertAdjacentHTML("beforebegin", `<button class="icon-btn" id="studyBtn" title="Flashcards in this chat" hidden>${ic("book")}</button>`);
  const panel = $("#studyPanel"), body = $("#studyBody"), foot = $("#studyFoot"), btn = $("#studyBtn");
  const sessionOf = c => c && c.persisted !== false && !String(c.id).startsWith("pending-") ? c.id : null;
  const due = card => !card.due || Date.parse(card.due) <= Date.now();
  const current = () => { const id = sessionOf(conv()); return id ? cache.get(id) : null; };
  function show(open) {
    panel.hidden = !open;
    btn.classList.toggle("active", open);
    if (open) { $("#filePanel").hidden = true; $("#filesBtn").classList.remove("active"); }
  }
  function queue(deck) {
    const at = i => Date.parse(deck.cards[i].due || 0) || 0;
    return deck.cards.map((c, i) => i).filter(i => view.all || due(deck.cards[i])).sort((a, b) => at(a) - at(b));
  }
  function when(ms) {
    const minutes = Math.round((ms - Date.now()) / 60000);
    if (minutes < 60) return `in ${Math.max(1, minutes)} min`;
    if (minutes < 1440) return `in ${Math.round(minutes / 60)} h`;
    return `in ${Math.round(minutes / 1440)} days`;
  }
  function paint() {
    const study = current();
    const decks = study ? study.decks : [];
    btn.hidden = !decks.length;
    if (!decks.length) { show(false); return; }
    if (panel.hidden) return;
    const deck = decks.find(d => d.id === view.deck);
    if (!deck) {
      view.deck = null;
      body.innerHTML = decks.map(d => {
        const waiting = d.cards.filter(due).length;
        return `<button class="btn sw-choice" data-s="deck" data-id="${esc(d.id)}" style="display:grid;gap:2px;height:auto;padding:10px 12px"><b>${esc(d.title)}</b><span class="sw-sub">${d.cards.length} cards · ${waiting ? `${waiting} to review` : "all caught up"}</span></button>`;
      }).join("");
      foot.textContent = `${decks.length} deck${decks.length > 1 ? "s" : ""} in this chat`;
      return;
    }
    const order = queue(deck);
    const learned = deck.cards.filter(c => c.level >= 3).length;
    const top = `<div class="sw-row"><button class="btn sm" data-s="back">${ic("arrowLeft")}Decks</button><span style="flex:1"></span><button class="icon-btn" data-s="anki" title="Copy for Anki">${ic("copy")}</button><button class="icon-btn" data-s="reset" title="Reset progress">${ic("refresh")}</button><button class="icon-btn" data-s="remove" title="Remove deck">${ic("trash")}</button></div><div class="sw-head">${ic("book")}<span class="grow">${esc(deck.title)}</span></div>`;
    if (!order.length) {
      const next = deck.cards.map(c => Date.parse(c.due || 0)).filter(Boolean).sort((a, b) => a - b)[0];
      body.innerHTML = `${top}<div class="sw-why">All caught up.${next ? ` The next card is due ${when(next)}.` : ""}</div><div class="sw-row"><button class="btn sm primary" data-s="all">Review all anyway</button></div>`;
    } else {
      if (!order.includes(view.current)) { view.current = order[0]; view.flipped = false; }
      const card = deck.cards[view.current];
      const actions = view.flipped
        ? `<button class="btn sm" data-s="again">${ic("undo")}Again</button><span style="flex:1"></span><button class="btn sm primary" data-s="knew">${ic("check")}Knew it</button>`
        : `<button class="btn sm primary" data-s="flip" style="flex:1;justify-content:center">Show answer</button>`;
      body.innerHTML = `${top}<div class="sw-card" tabindex="0" role="button" data-s="flip" aria-label="Flip card"><div><div class="side">${view.flipped ? "Answer" : "Question"}</div>${esc(view.flipped ? card.back : card.front).replace(/\n/g, "<br>")}</div></div><div class="sw-row">${actions}</div>`;
    }
    foot.textContent = `${order.length} to review · ${learned} of ${deck.cards.length} learned`;
  }
  async function refresh(id) {
    try { cache.set(id, await call("study_get", { session_id: id })); } catch (_) { return; }
    paint();
  }
  async function act(name, extra) {
    const id = sessionOf(conv());
    if (!id) return;
    try { cache.set(id, await call(name, Object.assign({ session_id: id, deck: view.deck }, extra || {}))); } catch (e) { fail(e); return; }
    paint();
  }
  panel.addEventListener("click", async e => {
    const t = e.target.closest("[data-s]");
    if (!t) return;
    const study = current(), deck = study && study.decks.find(d => d.id === view.deck);
    const s = t.dataset.s;
    if (s === "deck") { view.deck = t.dataset.id; view.flipped = false; view.all = false; view.current = null; }
    else if (s === "back") view.deck = null;
    else if (s === "flip") view.flipped = !view.flipped;
    else if (s === "all") view.all = true;
    else if (s === "anki") { if (deck) { copyText(anki(deck.cards)); toast("Copied as tab-separated cards for Anki import"); } return; }
    else if (s === "knew" || s === "again") { const card = view.current; view.flipped = false; view.current = null; await act("study_grade", { card, knew: s === "knew" }); return; }
    else if (s === "reset") { view.all = false; await act("study_reset"); return; }
    else if (s === "remove") { await act("study_remove"); view.deck = null; paint(); return; }
    paint();
  });
  panel.addEventListener("keydown", e => {
    const card = e.target.closest(".sw-card");
    if (card && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); card.click(); }
  });
  $("#studyClose").onclick = () => show(false);
  btn.onclick = () => { show(panel.hidden); paint(); };
  $("#filesBtn").addEventListener("click", () => { if (!$("#filePanel").hidden) show(false); });
  const baseRender = window.renderAll;
  window.renderAll = function () {
    baseRender.apply(this, arguments);
    const c = conv(), id = sessionOf(c);
    if (!id) { btn.hidden = true; show(false); return; }
    const count = c.msgs ? c.msgs.filter(m => !m.streaming).length : 0;
    if (seen.get(id) !== count && !(S.typing && S.typing.streaming)) { seen.set(id, count); refresh(id); }
    else paint();
  };
  return {
    async open(spec) {
      const id = sessionOf(conv());
      if (!id) { toast("The deck appears here once the reply is saved"); return; }
      await refresh(id);
      const deck = (current() || { decks: [] }).decks.find(d => d.title === spec.title && d.cards.length === spec.cards.length);
      view.deck = deck ? deck.id : null;
      view.flipped = false; view.all = false; view.current = null;
      show(true);
      paint();
    }
  };
})();

$("#messages").addEventListener("keydown", e => {
  const card = e.target.closest(".sw-card");
  if (card && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); card.click(); }
  if (e.target.matches("[data-w-other]") && e.key === "Enter") { e.preventDefault(); e.target.closest("[data-wkey]").querySelector('[data-w="submit"]').click(); }
});
})();
