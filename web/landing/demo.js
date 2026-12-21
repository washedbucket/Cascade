// A working demo of the chat window on the page: prepared answers, a work session, the model hub and the library.

(() => {
  const stage = document.getElementById("stage");
  const side = document.querySelector("#demo .side");
  if (!stage || !side) return;
  const L = (s) => (window.cascadeLang ? window.cascadeLang.t(s) : s);
  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  };
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

  const INTRO = "Could you introduce yourself?";
  const FIX = "Fix the failing test in my project";
  const SUM = "Summarize this document";
  const LOGO = "Make a logo sketch";
  const TASK = "Sort my downloads folder";
  const ANSWERS = {
    [INTRO]: { text: "I am Cascade, a workspace that runs on your own computer. I can help with:", list: ["Everyday work with documents and data", "Coding: fix bugs, build features, run tests", "Research with sources", "Images, video, audio and 3D"] },
    [FIX]: { text: "Found it: the test expects 3 items but the list has 4. I changed the expected value and ran the tests again. All passed." },
    [SUM]: { text: "Three points: the plan is approved, the budget is unchanged, and the launch moves to May." },
    [LOGO]: { text: "Here is a sketch idea: a brush stroke shaped like a C, in white on dark gray. Open Studio to draw it." },
  };
  const FALLBACK = { text: "This is a demo with prepared answers. Open the app to talk to a model on your own computer." };
  const STEPS = ["Reading 128 files", "Grouping them by type", "Moving them into folders", "Done: 128 files sorted"];
  const MODELS = [["SmolLM2-135M-Instruct", "270 MB"], ["Qwen3-0.6B", "480 MB"], ["Llama-3.2-1B-Instruct", "810 MB"]];
  const FILES = ["notes.md", "budget.csv", "logo.svg"];

  const state = { mode: "chat", view: "chat", msgs: [{ me: INTRO }, { ai: INTRO }], model: null, steps: STEPS.length, query: "" };
  let timer = 0;

  function answerFor(text) {
    const q = text.toLowerCase();
    if (/test|bug|fix/.test(q)) return FIX;
    if (/summar/.test(q)) return SUM;
    if (/logo|draw|sketch/.test(q)) return LOGO;
    if (/who|introduc|cascade/.test(q)) return INTRO;
    return null;
  }

  function stop() { clearTimeout(timer); timer = 0; }

  function ask(text, key) {
    stop();
    state.view = "chat";
    state.mode = "chat";
    state.msgs.push(key ? { me: key } : { raw: text });
    const answer = key || answerFor(text);
    state.msgs.push({ ai: answer, typing: !still });
    render();
    if (!still) type();
  }

  function type() {
    const last = state.msgs[state.msgs.length - 1];
    if (!last || !last.typing) return;
    const full = (ANSWERS[last.ai] || FALLBACK).text;
    last.shown = (last.shown || 0) + 3;
    const bubble = stage.querySelector(".msgs .ai:last-child .t");
    if (last.shown >= L(full).length) { last.typing = false; render(); return; }
    if (bubble) bubble.textContent = L(full).slice(0, last.shown);
    timer = setTimeout(type, 24);
    const box = stage.querySelector(".msgs");
    if (box) box.scrollTop = box.scrollHeight;
  }

  function work() {
    stop();
    state.mode = "work";
    state.view = "chat";
    state.steps = still ? STEPS.length : 0;
    render();
    const tick = () => {
      if (state.mode !== "work" || state.steps >= STEPS.length) return;
      state.steps += 1;
      render();
      timer = setTimeout(tick, 800);
    };
    if (!still) timer = setTimeout(tick, 500);
  }

  function head(text) { return el("b", "h", L(text)); }

  function chatView() {
    const box = el("div", "msgs");
    box.setAttribute("aria-live", "polite");
    for (const m of state.msgs) {
      if (m.me || m.raw) { box.append(el("div", "me", m.raw || L(m.me))); continue; }
      const a = ANSWERS[m.ai] || FALLBACK;
      const bubble = el("div", "ai");
      const text = L(a.text);
      bubble.append(el("div", "t", m.typing ? text.slice(0, m.shown || 0) : text));
      if (a.list && !m.typing) {
        const ol = el("ol");
        for (const item of a.list) ol.append(el("li", "", L(item)));
        bubble.append(ol);
      }
      box.append(bubble);
    }
    return box;
  }

  function workView() {
    const box = el("div", "msgs");
    box.append(el("div", "me", L(TASK)));
    const ul = el("ul", "steps2");
    STEPS.forEach((s, i) => {
      const li = el("li", i < state.steps ? "done" : i === state.steps ? "now" : "", L(s));
      ul.append(li);
    });
    box.append(ul);
    if (state.steps >= STEPS.length) {
      const again = el("button", "chip", L("Run again"));
      again.type = "button";
      again.onclick = work;
      box.append(again);
    }
    return box;
  }

  function composer() {
    const form = el("form", "field");
    const ta = el("textarea");
    ta.rows = 1;
    ta.placeholder = L("Ask anything, / commands, @ files");
    ta.setAttribute("aria-label", ta.placeholder);
    const model = el("button", "modelbtn", state.model || L("Local model"));
    model.type = "button";
    model.onclick = () => { state.view = "hub"; render(); };
    const send = el("button", "send", "↑");
    send.type = "submit";
    send.setAttribute("aria-label", "Send");
    form.append(ta, model, send);
    form.onsubmit = (e) => {
      e.preventDefault();
      const text = ta.value.trim();
      if (!text) return;
      if (state.mode === "work") { work(); return; }
      ask(text, null);
    };
    ta.onkeydown = (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); form.requestSubmit(); } };
    return form;
  }

  function chips() {
    const row = el("div", "chips");
    const list = state.mode === "work" ? [TASK] : [FIX, SUM, LOGO];
    for (const key of list) {
      const b = el("button", "chip", L(key));
      b.type = "button";
      b.onclick = () => (state.mode === "work" ? work() : ask(key, key));
      row.append(b);
    }
    return row;
  }

  function hubView() {
    const box = el("div", "msgs");
    box.append(head("Model hub"));
    for (const [name, size] of MODELS) {
      const row = el("div", "item");
      row.append(el("span", "grow", name), el("small", "", size));
      const use = el("button", "chip", state.model === name ? "✓" : L("Use"));
      use.type = "button";
      use.onclick = () => { state.model = name; state.view = "chat"; render(); };
      row.append(use);
      box.append(row);
    }
    return box;
  }

  function libraryView() {
    const box = el("div", "msgs");
    box.append(head("Library"));
    for (const name of FILES) {
      const a = el("a", "item");
      a.href = "app/studio/index.html";
      a.append(el("span", "grow", name), el("small", "", L("Opens in Studio")));
      box.append(a);
    }
    return box;
  }

  function searchView() {
    const box = el("div", "msgs");
    const input = el("input", "find");
    input.type = "search";
    input.value = state.query;
    input.placeholder = L("Search chats");
    input.setAttribute("aria-label", input.placeholder);
    const results = el("div");
    const fill = () => {
      results.textContent = "";
      const q = input.value.trim().toLowerCase();
      for (const key of [INTRO, FIX, SUM, LOGO]) {
        if (q && !L(key).toLowerCase().includes(q)) continue;
        const b = el("button", "item", "");
        b.type = "button";
        b.append(el("span", "grow", L(key)));
        b.onclick = () => ask(key, key);
        results.append(b);
      }
    };
    input.oninput = () => { state.query = input.value; fill(); };
    fill();
    box.append(input, results);
    return box;
  }

  function render() {
    const focus = document.activeElement && stage.contains(document.activeElement) ? document.activeElement.tagName : "";
    stage.textContent = "";
    side.querySelectorAll("[data-mode]").forEach((b) => b.classList.toggle("on", b.dataset.mode === state.mode));
    side.querySelectorAll("[data-view]").forEach((b) => b.classList.toggle("on", state.view === b.dataset.view || (b.dataset.view === "new" && state.view === "chat" && state.mode === "chat" && !state.msgs.length)));
    const inChat = state.view === "chat";
    if (inChat) stage.append(head(state.mode === "work" ? "Work" : state.msgs.length ? "Meet Cascade" : "New chat"));
    stage.append(inChat ? (state.mode === "work" ? workView() : chatView()) : state.view === "hub" ? hubView() : state.view === "library" ? libraryView() : searchView());
    if (inChat) stage.append(chips(), composer());
    const box = stage.querySelector(".msgs");
    if (box) box.scrollTop = box.scrollHeight;
    if (focus === "TEXTAREA") stage.querySelector("textarea")?.focus({ preventScroll: true });
  }

  side.addEventListener("click", (e) => {
    const t = e.target.closest("[data-mode],[data-view]");
    if (!t) return;
    stop();
    if (t.dataset.mode) {
      if (t.dataset.mode === "work") { work(); return; }
      state.mode = "chat";
      state.view = "chat";
    } else if (t.dataset.view === "new") {
      state.mode = "chat";
      state.view = "chat";
      state.msgs = [];
    } else {
      state.view = t.dataset.view;
    }
    render();
  });

  document.addEventListener("langchange", () => {
    stop();
    for (const m of state.msgs) m.typing = false;
    render();
  });
  render();
})();
