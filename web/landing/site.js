// Small behaviour for the project page (`index.html`).
//
// - Sections marked `rv` rise into view the first time they are scrolled to. The `js` class on the root element switches this on, so the page reads fully without scripts.
// - Elements with `data-type` type their `|`-separated lines in turn, translated through `window.cascadeLang`.
// - The floating terminal (`#term`) replays a short sample log. It is an illustration, not a live session.
//
// With reduced motion set, the text is shown once and nothing moves.

(() => {
  document.documentElement.classList.add("js");
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const seen = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { e.target.classList.add("in"); seen.unobserve(e.target); }
  }, { rootMargin: "0px 0px -8% 0px" });
  document.querySelectorAll(".rv").forEach((el) => seen.observe(el));
  const tr = (s) => (window.cascadeLang ? window.cascadeLang.t(s) : s);
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  const type = async (el) => {
    const lines = el.dataset.type.split("|");
    if (still) { el.textContent = tr(lines[0]); return; }
    for (let i = 0; ; i = (i + 1) % lines.length) {
      const text = tr(lines[i]);
      for (let n = 1; n <= text.length; n++) { el.textContent = text.slice(0, n); await wait(45); }
      await wait(1800);
      el.textContent = "";
      await wait(300);
    }
  };
  document.querySelectorAll("[data-type]").forEach(type);
  const term = document.getElementById("term");
  const log = ["> cascade chat --mode code", "Read  stats.py", "Edit  stats.py  +3 -1", "Run   python -m pytest", "2 passed", "Done."];
  const run = async () => {
    for (;;) {
      term.textContent = "";
      for (const line of log) { term.textContent += line + "\n"; await wait(still ? 0 : 750); }
      if (still) return;
      await wait(3000);
    }
  };
  if (term) run();
  const lazy = (target, src) => {
    if (!target) return;
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      seen.disconnect();
      const script = document.createElement("script");
      script.src = src;
      script.onload = () => target.removeAttribute("aria-busy");
      script.onerror = () => { target.removeAttribute("aria-busy"); target.textContent = "This part did not load. Reload the page to try again."; };
      document.body.append(script);
    }, { rootMargin: "600px 0px" });
    seen.observe(target);
  };
  lazy(document.getElementById("stage"), "demo.js");
  lazy(document.getElementById("fx"), "shader.js");
})();
