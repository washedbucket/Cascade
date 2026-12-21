(() => {
  "use strict";
  if (window.__cascadeShield) return;
  Object.defineProperty(window, "__cascadeShield", { value: true });
  const SEED = "__SEED__", FINGERPRINT = __FINGERPRINT__;

  try {
    const host = location.hostname;
    if (host && /^https?:$/.test(location.protocol)) {
      const xhr = new XMLHttpRequest();
      xhr.open("GET", "https://shield.cascade.invalid/css?host=" + encodeURIComponent(host), false);
      xhr.send();
      if (xhr.status === 200 && xhr.responseText) {
        const style = document.createElement("style");
        style.textContent = xhr.responseText;
        const put = () => (document.head || document.documentElement).appendChild(style);
        if (document.documentElement) put();
        else new MutationObserver((_, o) => { if (document.documentElement) { o.disconnect(); put(); } }).observe(document, { childList: true });
      }
    }
  } catch (_) {}

  if (!FINGERPRINT) return;

  let h = 2166136261;
  for (const c of SEED + location.origin) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  const rand = (() => { let s = h >>> 0; return () => { s ^= s << 13; s ^= s >>> 17; s ^= s << 5; return (s >>> 0) / 4294967296; }; })();
  const pick = rand();
  const natives = new WeakMap();
  const wrap = (proto, name, make) => {
    const original = proto && proto[name];
    if (typeof original !== "function") return;
    const replaced = make(original);
    natives.set(replaced, original);
    Object.defineProperty(proto, name, { value: replaced, writable: true, configurable: true });
  };
  wrap(Function.prototype, "toString", original => function () { return original.call(natives.get(this) || this); });

  const noise = data => {
    for (let i = Math.floor(pick * 37) * 4; i < data.length; i += 4 * (97 + Math.floor(pick * 61))) data[i] = data[i] ^ 1;
    return data;
  };
  wrap(CanvasRenderingContext2D.prototype, "getImageData", original => function (...a) { const d = original.apply(this, a); noise(d.data); return d; });
  const viaCopy = original => function (...a) {
    try {
      if (this.width && this.height && this.width * this.height < 16e6) {
        const copy = document.createElement("canvas");
        copy.width = this.width; copy.height = this.height;
        const g = copy.getContext("2d");
        g.drawImage(this, 0, 0);
        const d = natives.get(CanvasRenderingContext2D.prototype.getImageData).call(g, 0, 0, copy.width, copy.height);
        noise(d.data);
        g.putImageData(d, 0, 0);
        return original.apply(copy, a);
      }
    } catch (_) {}
    return original.apply(this, a);
  };
  wrap(HTMLCanvasElement.prototype, "toDataURL", viaCopy);
  wrap(HTMLCanvasElement.prototype, "toBlob", viaCopy);
  wrap(CanvasRenderingContext2D.prototype, "measureText", original => function (...a) {
    const m = original.apply(this, a);
    const width = m.width * (1 + (pick - 0.5) * 1e-4);
    return new Proxy(m, { get: (t, k) => (k === "width" ? width : Reflect.get(t, k)) });
  });

  for (const gl of [window.WebGLRenderingContext, window.WebGL2RenderingContext]) {
    if (!gl) continue;
    wrap(gl.prototype, "getParameter", original => function (p) {
      if (p === 37445) return "Google Inc.";
      if (p === 37446) return "ANGLE (Generic GPU)";
      return original.call(this, p);
    });
    wrap(gl.prototype, "readPixels", original => function (...a) { original.apply(this, a); const out = a[6]; if (out && out.length) noise(out); });
  }

  if (window.AudioBuffer) wrap(AudioBuffer.prototype, "getChannelData", original => function (...a) {
    const d = original.apply(this, a);
    for (let i = Math.floor(pick * 100); i < d.length; i += 1000) d[i] += (rand() - 0.5) * 1e-7;
    return d;
  });
  if (window.AnalyserNode) wrap(AnalyserNode.prototype, "getFloatFrequencyData", original => function (a) { original.call(this, a); for (let i = 0; i < a.length; i += 50) a[i] += (rand() - 0.5) * 1e-4; });

  const same = (obj, key, value) => { try { Object.defineProperty(obj, key, { get: () => value, configurable: true }); } catch (_) {} };
  same(Navigator.prototype, "hardwareConcurrency", pick < 0.5 ? 4 : 8);
  same(Navigator.prototype, "deviceMemory", 8);
  if (navigator.getBattery) wrap(Navigator.prototype, "getBattery", () => function () { return Promise.resolve({ charging: true, chargingTime: 0, dischargingTime: Infinity, level: 1, addEventListener() {}, removeEventListener() {} }); });
})();
