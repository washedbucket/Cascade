(() => {
const SKIP = new Set(["node_modules", "target", ".venv", "__pycache__", "dist", "build"]);
const dec = new TextDecoder();
const enc = new TextEncoder();
const hex = (u8) => [...u8].map((b) => b.toString(16).padStart(2, "0")).join("");
const unhex = (h) => Uint8Array.from(h.match(/../g).map((x) => parseInt(x, 16)));

let tree = null;
let rootName = "";
let cache = new Map();
let packs = null;
let dir = null;
let crlf = false;

async function inflate(bytes) {
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

async function sha1(bytes) {
  return hex(new Uint8Array(await crypto.subtle.digest("SHA-1", bytes)));
}

function concat(parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

async function walkHandle(handle, prefix, out) {
  for await (const [name, child] of handle.entries()) {
    if (child.kind === "directory") {
      if (SKIP.has(name) && prefix !== ".git/") continue;
      await walkHandle(child, prefix + name + "/", out);
    } else {
      out.set(prefix + name, async () => child.getFile());
    }
  }
}

async function pick() {
  const out = new Map();
  if (window.showDirectoryPicker) {
    const handle = await window.showDirectoryPicker({ mode: "readwrite" });
    dir = handle;
    rootName = handle.name;
    await walkHandle(handle, "", out);
  } else {
    dir = null;
    const files = await new Promise((resolve, reject) => {
      const input = document.createElement("input");
      input.type = "file";
      input.webkitdirectory = true;
      input.multiple = true;
      input.onchange = () => (input.files.length ? resolve([...input.files]) : reject(new Error("No folder was chosen")));
      input.oncancel = () => reject(new Error("No folder was chosen"));
      input.click();
    });
    rootName = files[0].webkitRelativePath.split("/")[0];
    for (const f of files) {
      const rel = f.webkitRelativePath.split("/").slice(1).join("/");
      const top = rel.split("/");
      if (top.some((s, i) => SKIP.has(s) && !(i === 0 && s === ".git"))) continue;
      out.set(rel, async () => f);
    }
  }
  tree = out;
  cache = new Map();
  packs = null;
  const config = (await textOf(".git/config")) || "";
  crlf = /^\s*autocrlf\s*=\s*true/im.test(config);
  return rootName;
}

async function bytesOf(path) {
  const get = tree.get(path);
  if (!get) return null;
  return new Uint8Array(await (await get()).arrayBuffer());
}

async function textOf(path) {
  const b = await bytesOf(path);
  return b ? dec.decode(b) : null;
}

async function loadPacks() {
  if (packs) return packs;
  packs = [];
  for (const path of tree.keys()) {
    if (!/^\.git\/objects\/pack\/pack-[0-9a-f]+\.idx$/.test(path)) continue;
    const idx = await bytesOf(path);
    const view = new DataView(idx.buffer, idx.byteOffset, idx.byteLength);
    if (view.getUint32(0) !== 0xff744f63 || view.getUint32(4) !== 2) continue;
    const fan = Array.from({ length: 256 }, (_, i) => view.getUint32(8 + i * 4));
    const count = fan[255];
    const names = 8 + 1024;
    const crc = names + count * 20;
    const offs = crc + count * 4;
    const big = offs + count * 4;
    const entries = new Map();
    const sorted = [];
    for (let i = 0; i < count; i++) {
      const id = hex(idx.subarray(names + i * 20, names + i * 20 + 20));
      let off = view.getUint32(offs + i * 4);
      if (off & 0x80000000) off = Number(view.getBigUint64(big + (off & 0x7fffffff) * 8));
      entries.set(id, off);
      sorted.push(off);
    }
    sorted.sort((a, b) => a - b);
    packs.push({ path: path.replace(/\.idx$/, ".pack"), entries, sorted, data: null });
  }
  return packs;
}

function applyDelta(base, delta) {
  let i = 0;
  const varint = () => { let n = 0, s = 0, b; do { b = delta[i++]; n |= (b & 0x7f) << s; s += 7; } while (b & 0x80); return n >>> 0; };
  varint();
  const size = varint();
  const out = new Uint8Array(size);
  let o = 0;
  while (i < delta.length) {
    const op = delta[i++];
    if (op & 0x80) {
      let off = 0, len = 0;
      if (op & 1) off |= delta[i++];
      if (op & 2) off |= delta[i++] << 8;
      if (op & 4) off |= delta[i++] << 16;
      if (op & 8) off |= delta[i++] << 24;
      if (op & 16) len |= delta[i++];
      if (op & 32) len |= delta[i++] << 8;
      if (op & 64) len |= delta[i++] << 16;
      if (!len) len = 0x10000;
      out.set(base.subarray(off, off + len), o);
      o += len;
    } else {
      out.set(delta.subarray(i, i + op), o);
      o += op;
      i += op;
    }
  }
  return out;
}

const TYPES = ["", "commit", "tree", "blob", "tag"];

async function packObject(pack, offset) {
  if (!pack.data) pack.data = await bytesOf(pack.path);
  const d = pack.data;
  let i = offset;
  let b = d[i++];
  const type = (b >> 4) & 7;
  while (b & 0x80) b = d[i++];
  const next = pack.sorted[pack.sorted.indexOf(offset) + 1] ?? d.length - 20;
  if (type === 6) {
    let c = d[i++];
    let back = c & 0x7f;
    while (c & 0x80) { c = d[i++]; back = ((back + 1) << 7) | (c & 0x7f); }
    const base = await packObject(pack, offset - back);
    const delta = await inflate(d.subarray(i, next));
    return { type: base.type, data: applyDelta(base.data, delta) };
  }
  if (type === 7) {
    const id = hex(d.subarray(i, i + 20));
    i += 20;
    const base = await readObject(id);
    const delta = await inflate(d.subarray(i, next));
    return { type: base.type, data: applyDelta(base.data, delta) };
  }
  return { type: TYPES[type], data: await inflate(d.subarray(i, next)) };
}

async function readObject(id) {
  if (cache.has(id)) return cache.get(id);
  let obj = null;
  const loose = await bytesOf(`.git/objects/${id.slice(0, 2)}/${id.slice(2)}`);
  if (loose) {
    const raw = await inflate(loose);
    const nul = raw.indexOf(0);
    const [type] = dec.decode(raw.subarray(0, nul)).split(" ");
    obj = { type, data: raw.subarray(nul + 1) };
  } else {
    for (const pack of await loadPacks()) {
      if (pack.entries.has(id)) { obj = await packObject(pack, pack.entries.get(id)); break; }
    }
  }
  if (!obj) throw new Error("object " + id.slice(0, 10) + " is not in this folder");
  cache.set(id, obj);
  return obj;
}

async function readTree(id) {
  const { data } = await readObject(id);
  const out = [];
  let i = 0;
  while (i < data.length) {
    let sp = data.indexOf(32, i);
    const mode = dec.decode(data.subarray(i, sp));
    const nul = data.indexOf(0, sp);
    const name = dec.decode(data.subarray(sp + 1, nul));
    out.push({ mode, name, id: hex(data.subarray(nul + 1, nul + 21)) });
    i = nul + 21;
  }
  return out;
}

async function flatten(id, prefix = "", out = new Map()) {
  for (const e of await readTree(id)) {
    if (e.mode === "40000") await flatten(e.id, prefix + e.name + "/", out);
    else if (e.mode !== "160000") out.set(prefix + e.name, { id: e.id, mode: e.mode });
  }
  return out;
}

async function commitOf(id) {
  const { data } = await readObject(id);
  const text = dec.decode(data);
  const cut = text.indexOf("\n\n");
  const head = text.slice(0, cut);
  const message = text.slice(cut + 2);
  const parents = [...head.matchAll(/^parent (\w+)$/gm)].map((m) => m[1]);
  const treeId = /^tree (\w+)/m.exec(head)[1];
  const author = /^author (.*) <.*> (\d+) ([+-]\d{4})$/m.exec(head) || [];
  return { id, tree: treeId, parents, author: author[1] || "", date: author[2] ? new Date(Number(author[2]) * 1000).toISOString() : "", subject: message.split("\n")[0] };
}

async function refs() {
  const out = new Map();
  const base = ".git/refs/";
  for (const path of tree.keys()) {
    if (path.startsWith(base)) out.set(path.slice(5), (await textOf(path)).trim());
  }
  const packed = await textOf(".git/packed-refs");
  if (packed) {
    for (const line of packed.split("\n")) {
      const m = /^(\w{40}) (refs\/.+)$/.exec(line);
      if (m && !out.has(m[2])) out.set(m[2], m[1]);
    }
  }
  return out;
}

async function head() {
  const text = ((await textOf(".git/HEAD")) || "").trim();
  const m = /^ref: (.+)$/.exec(text);
  const all = await refs();
  if (m) return { branch: m[1].replace(/^refs\/heads\//, ""), ref: m[1], id: all.get(m[1]) || null };
  return { branch: null, ref: null, id: text || null };
}

async function annotatedTarget(id) {
  const o = await readObject(id);
  if (o.type !== "tag") return id;
  return annotatedTarget(/^object (\w+)/m.exec(dec.decode(o.data))[1]);
}

function lines(text) {
  if (!text) return [];
  const a = text.split("\n");
  if (a[a.length - 1] === "") a.pop();
  return a;
}

function diffLines(a, b) {
  let s = 0;
  while (s < a.length && s < b.length && a[s] === b[s]) s++;
  let ea = a.length, eb = b.length;
  while (ea > s && eb > s && a[ea - 1] === b[eb - 1]) { ea--; eb--; }
  const ma = a.slice(s, ea), mb = b.slice(s, eb);
  const ops = [];
  for (let i = 0; i < s; i++) ops.push([" ", a[i]]);
  if (ma.length * mb.length > 4_000_000) {
    ma.forEach((l) => ops.push(["-", l]));
    mb.forEach((l) => ops.push(["+", l]));
  } else {
    const w = mb.length + 1;
    const t = new Uint32Array((ma.length + 1) * w);
    for (let i = ma.length - 1; i >= 0; i--) {
      for (let j = mb.length - 1; j >= 0; j--) {
        t[i * w + j] = ma[i] === mb[j] ? t[(i + 1) * w + j + 1] + 1 : Math.max(t[(i + 1) * w + j], t[i * w + j + 1]);
      }
    }
    let i = 0, j = 0;
    while (i < ma.length && j < mb.length) {
      if (ma[i] === mb[j]) { ops.push([" ", ma[i]]); i++; j++; }
      else if (t[(i + 1) * w + j] >= t[i * w + j + 1]) ops.push(["-", ma[i++]]);
      else ops.push(["+", mb[j++]]);
    }
    while (i < ma.length) ops.push(["-", ma[i++]]);
    while (j < mb.length) ops.push(["+", mb[j++]]);
  }
  for (let i = ea; i < a.length; i++) ops.push([" ", a[i]]);
  return ops;
}

function unified(path, a, b) {
  const ops = diffLines(lines(a), lines(b));
  const out = [`diff --git a/${path} b/${path}`, `--- ${a === null ? "/dev/null" : "a/" + path}`, `+++ ${b === null ? "/dev/null" : "b/" + path}`];
  const near = new Array(ops.length).fill(false);
  ops.forEach(([k], i) => { if (k !== " ") for (let d = -3; d <= 3; d++) if (i + d >= 0 && i + d < ops.length) near[i + d] = true; });
  let i = 0, ai = 0, bi = 0;
  let added = 0, removed = 0;
  while (i < ops.length) {
    if (!near[i]) { if (ops[i][0] !== "+") ai++; if (ops[i][0] !== "-") bi++; i++; continue; }
    let j = i, na = 0, nb = 0;
    while (j < ops.length && near[j]) { if (ops[j][0] !== "+") na++; if (ops[j][0] !== "-") nb++; j++; }
    out.push(`@@ -${na ? ai + 1 : ai},${na} +${nb ? bi + 1 : bi},${nb} @@`);
    for (let k = i; k < j; k++) {
      out.push(ops[k][0] + ops[k][1]);
      if (ops[k][0] === "+") added++;
      if (ops[k][0] === "-") removed++;
    }
    ai += na; bi += nb; i = j;
  }
  return { text: out.join("\n"), added, removed };
}

async function blobText(id) {
  if (!id) return null;
  const { data } = await readObject(id);
  if (data.subarray(0, 8000).includes(0)) return "";
  return dec.decode(data);
}

async function readIndex() {
  const raw = await bytesOf(".git/index");
  const entries = new Map();
  if (!raw) return entries;
  const v = new DataView(raw.buffer, raw.byteOffset, raw.byteLength);
  const version = v.getUint32(4);
  const count = v.getUint32(8);
  let i = 12;
  let prev = "";
  for (let n = 0; n < count; n++) {
    const start = i;
    const mtime = v.getUint32(i + 8);
    const mode = v.getUint32(i + 24).toString(8);
    const size = v.getUint32(i + 36);
    const id = hex(raw.subarray(i + 40, i + 60));
    const flags = v.getUint16(i + 60);
    i += 62;
    if (version >= 3 && flags & 0x4000) i += 2;
    let path;
    if (version === 4) {
      let strip = 0, c, s = 0;
      do { c = raw[i++]; strip |= (c & 0x7f) << s; s += 7; } while (c & 0x80 && (strip += 1 << s) > 0);
      const nul = raw.indexOf(0, i);
      path = prev.slice(0, prev.length - strip) + dec.decode(raw.subarray(i, nul));
      i = nul + 1;
    } else {
      const nul = raw.indexOf(0, i);
      path = dec.decode(raw.subarray(i, nul));
      i = start + Math.ceil((62 + (version >= 3 && flags & 0x4000 ? 2 : 0) + (nul - (start + 62 + (version >= 3 && flags & 0x4000 ? 2 : 0))) + 1) / 8) * 8;
    }
    prev = path;
    if (((flags >> 12) & 3) === 0) entries.set(path, { id, mode, size, mtime });
  }
  return entries;
}

function ignoreRules(text) {
  const rules = [];
  for (let line of (text || "").split("\n")) {
    line = line.trim();
    if (!line || line.startsWith("#")) continue;
    const neg = line.startsWith("!");
    if (neg) line = line.slice(1);
    const dir = line.endsWith("/");
    if (dir) line = line.slice(0, -1);
    const anchored = line.includes("/");
    line = line.replace(/^\//, "");
    const re = new RegExp("^" + line.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*\*/g, "\0").replace(/\*/g, "[^/]*").replace(/\?/g, "[^/]").replace(/\0/g, ".*") + "$");
    rules.push({ re, neg, dir, anchored });
  }
  return rules;
}

function ignored(rules, path) {
  let out = false;
  const parts = path.split("/");
  for (const r of rules) {
    let hit = false;
    for (let k = 1; k <= parts.length && !hit; k++) {
      const sub = parts.slice(0, k).join("/");
      const last = k === parts.length;
      if (r.dir && last) continue;
      hit = r.anchored ? r.re.test(sub) : r.re.test(parts[k - 1]);
    }
    if (hit) out = !r.neg;
  }
  return out;
}

async function status() {
  if (!tree) throw new Error("Open a folder to see its repository");
  if (!tree.has(".git/HEAD")) throw new Error("That folder holds no git repository");
  const h = await head();
  const index = await readIndex();
  const base = h.id ? await flatten((await commitOf(h.id)).tree) : new Map();
  const rules = ignoreRules((await textOf(".gitignore")) + "\n" + ((await textOf(".git/info/exclude")) || ""));
  const files = new Map();
  const row = (path) => files.get(path) || files.set(path, { path, staged: ".", changed: ".", untracked: false }).get(path);
  for (const [path, e] of index) {
    const b = base.get(path);
    if (!b) row(path).staged = "A";
    else if (b.id !== e.id) row(path).staged = "M";
  }
  for (const path of base.keys()) if (!index.has(path)) row(path).staged = "D";
  for (const [path, e] of index) {
    const get = tree.get(path);
    if (!get) { row(path).changed = "D"; continue; }
    const f = await get();
    if (f.size === e.size && Math.floor(f.lastModified / 1000) === e.mtime) continue;
    const id = await sha1(framed("blob", stored(new Uint8Array(await f.arrayBuffer()))));
    if (id !== e.id) row(path).changed = "M";
  }
  for (const path of tree.keys()) {
    if (path.startsWith(".git/") || index.has(path) || ignored(rules, path)) continue;
    row(path).untracked = true;
  }
  const upstream = h.branch ? ((await textOf(".git/config")) || "").match(new RegExp(`\\[branch "${h.branch.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}"\\][^\\[]*?remote = (\\S+)[^\\[]*?merge = refs/heads/(\\S+)`)) : null;
  return { branch: h.branch, upstream: upstream ? `${upstream[1]}/${upstream[2]}` : null, ahead: 0, behind: 0, files: [...files.values()].sort((a, b) => a.path.localeCompare(b.path)) };
}

async function graph(limit = 400) {
  const h = await head();
  const all = await refs();
  const tips = [];
  const starts = new Set();
  if (h.id) starts.add(h.id);
  for (const [name, raw] of all) {
    const id = await annotatedTarget(raw);
    if (name.startsWith("refs/heads/")) tips.push({ name: name.slice(11), id, remote: false, tag: false, current: name === h.ref });
    else if (name.startsWith("refs/remotes/")) { if (!name.endsWith("/HEAD")) tips.push({ name: name.slice(13), id, remote: true, tag: false, current: false }); }
    else if (name.startsWith("refs/tags/")) tips.push({ name: name.slice(10), id, remote: false, tag: true, current: false });
    starts.add(id);
  }
  const seen = new Map();
  const queue = [...starts];
  while (queue.length && seen.size < limit * 3) {
    const id = queue.shift();
    if (seen.has(id)) continue;
    const c = await commitOf(id);
    seen.set(id, c);
    queue.push(...c.parents);
  }
  const commits = [...seen.values()].sort((a, b) => Date.parse(b.date) - Date.parse(a.date)).slice(0, limit).map(({ id, parents, author, date, subject }) => ({ id, parents, author, date, subject }));
  return { branch: h.branch, head: h.id, tips, commits };
}

async function show(id) {
  const c = await commitOf(id);
  const after = await flatten(c.tree);
  const before = c.parents[0] ? await flatten((await commitOf(c.parents[0])).tree) : new Map();
  const paths = [...new Set([...after.keys(), ...before.keys()])].sort();
  const parts = [];
  const files = [];
  let added = 0, removed = 0;
  for (const p of paths) {
    const a = before.get(p), b = after.get(p);
    if (a && b && a.id === b.id) continue;
    const d = unified(p, a ? await blobText(a.id) : null, b ? await blobText(b.id) : null);
    parts.push(d.text);
    added += d.added; removed += d.removed;
    files.push({ path: p, status: !a ? "A" : !b ? "D" : "M" });
  }
  return { files, added, removed, text: parts.join("\n") };
}

async function diff({ staged, path }) {
  const index = await readIndex();
  const e = index.get(path);
  if (staged) {
    const h = await head();
    const base = h.id ? await flatten((await commitOf(h.id)).tree) : new Map();
    const a = base.get(path);
    return unified(path, a ? await blobText(a.id) : null, e ? await blobText(e.id) : null);
  }
  const get = tree.get(path);
  const now = get ? dec.decode(new Uint8Array(await (await get()).arrayBuffer())) : null;
  return unified(path, e ? await blobText(e.id) : null, now);
}

function framed(type, data) {
  return concat([enc.encode(`${type} ${data.length}\0`), data]);
}

function stored(bytes) {
  if (!crlf || bytes.subarray(0, 8000).includes(0)) return bytes;
  const out = new Uint8Array(bytes.length);
  let n = 0;
  for (let i = 0; i < bytes.length; i++) if (bytes[i] !== 13 || bytes[i + 1] !== 10) out[n++] = bytes[i];
  return out.subarray(0, n);
}

function writable() {
  if (!tree) throw new Error("Open a folder first");
  if (!dir) throw new Error("Changing a repository needs folder write access: use Chrome or Edge, or the Cascade desktop app");
}

async function parent(path, create) {
  const parts = path.split("/");
  const name = parts.pop();
  let at = dir;
  for (const part of parts) at = await at.getDirectoryHandle(part, { create });
  return [at, name];
}

async function write(path, bytes) {
  const [at, name] = await parent(path, true);
  const file = await at.getFileHandle(name, { create: true });
  const stream = await file.createWritable();
  await stream.write(bytes);
  await stream.close();
  tree.set(path, async () => file.getFile());
}

async function remove(path) {
  try {
    const [at, name] = await parent(path, false);
    await at.removeEntry(name);
  } catch (e) {
    if (e.name !== "NotFoundError") throw e;
  }
  tree.delete(path);
}

async function writeObject(type, data) {
  const whole = framed(type, data);
  const id = await sha1(whole);
  const path = `.git/objects/${id.slice(0, 2)}/${id.slice(2)}`;
  if (!tree.has(path)) {
    const packed = (await loadPacks()).some((p) => p.entries.has(id));
    if (!packed) {
      const zipped = new Blob([whole]).stream().pipeThrough(new CompressionStream("deflate"));
      await write(path, new Uint8Array(await new Response(zipped).arrayBuffer()));
    }
  }
  return id;
}

async function writeIndex(index) {
  const paths = [...index.keys()].map((p) => [p, enc.encode(p)]).sort(([, a], [, b]) => {
    for (let i = 0; i < a.length && i < b.length; i++) if (a[i] !== b[i]) return a[i] - b[i];
    return a.length - b.length;
  });
  const head = new Uint8Array(12);
  head.set(enc.encode("DIRC"));
  new DataView(head.buffer).setUint32(4, 2);
  new DataView(head.buffer).setUint32(8, paths.length);
  const parts = [head];
  for (const [path, name] of paths) {
    const e = index.get(path);
    const row = new Uint8Array(Math.ceil((62 + name.length + 1) / 8) * 8);
    const v = new DataView(row.buffer);
    v.setUint32(8, e.mtime || 0);
    v.setUint32(24, parseInt(e.mode, 8));
    v.setUint32(36, e.size || 0);
    row.set(unhex(e.id), 40);
    v.setUint16(60, Math.min(name.length, 0xfff));
    row.set(name, 62);
    parts.push(row);
  }
  const body = concat(parts);
  await write(".git/index", concat([body, unhex(await sha1(body))]));
}

async function headTree() {
  const h = await head();
  return h.id ? flatten((await commitOf(h.id)).tree) : new Map();
}

async function stage({ paths }) {
  writable();
  const index = await readIndex();
  for (const path of paths) {
    const get = tree.get(path);
    if (!get) { index.delete(path); continue; }
    const file = await get();
    const bytes = new Uint8Array(await file.arrayBuffer());
    const id = await writeObject("blob", stored(bytes));
    index.set(path, { id, mode: index.get(path)?.mode || "100644", size: file.size, mtime: Math.floor(file.lastModified / 1000) });
  }
  await writeIndex(index);
}

async function unstage({ paths }) {
  writable();
  const index = await readIndex();
  const base = await headTree();
  for (const path of paths) {
    const e = base.get(path);
    if (e) index.set(path, { id: e.id, mode: e.mode, size: 0, mtime: 0 });
    else index.delete(path);
  }
  await writeIndex(index);
}

async function writeTrees(index) {
  const root = new Map();
  for (const [path, e] of index) {
    const parts = path.split("/");
    const name = parts.pop();
    let at = root;
    for (const part of parts) at = at.get(part) || at.set(part, new Map()).get(part);
    at.set(name, e);
  }
  const make = async (node) => {
    const rows = [];
    for (const [name, v] of node) {
      const folder = v instanceof Map;
      rows.push({ key: enc.encode(folder ? name + "/" : name), name, mode: folder ? "40000" : v.mode, id: folder ? await make(v) : v.id });
    }
    rows.sort((a, b) => {
      for (let i = 0; i < a.key.length && i < b.key.length; i++) if (a.key[i] !== b.key[i]) return a.key[i] - b.key[i];
      return a.key.length - b.key.length;
    });
    return writeObject("tree", concat(rows.flatMap((r) => [enc.encode(`${r.mode} ${r.name}\0`), unhex(r.id)])));
  };
  return make(root);
}

async function identity() {
  const config = (await textOf(".git/config")) || "";
  const read = (key) => new RegExp(`^\\s*${key}\\s*=\\s*(.+)$`, "m").exec(config)?.[1].trim().replace(/^"|"$/g, "");
  let name = read("name") || localStorage.getItem("cascade.web.git.name");
  let email = read("email") || localStorage.getItem("cascade.web.git.email");
  if (!name || !email) {
    name = window.prompt("Name for your commits");
    email = name && window.prompt("Email for your commits");
    if (!name || !email) throw new Error("A commit needs a name and an email");
    localStorage.setItem("cascade.web.git.name", name);
    localStorage.setItem("cascade.web.git.email", email);
  }
  return `${name.replace(/[<>\n]/g, "")} <${email.replace(/[<>\n]/g, "")}>`;
}

const SECRET = /-----BEGIN [A-Z ]*PRIVATE KEY-----|\bAKIA[0-9A-Z]{16}\b|\bgh[pousr]_[A-Za-z0-9]{36}\b|\bsk-[A-Za-z0-9_-]{32,}\b|\bhf_[A-Za-z0-9]{34}\b/;

async function commit({ message, allow_secrets }) {
  writable();
  if (!String(message || "").trim()) throw new Error("Write a commit message");
  const index = await readIndex();
  const h = await head();
  if (!h.id && !index.size) throw new Error("Nothing is staged");
  const root = await writeTrees(index);
  if (h.id && (await commitOf(h.id)).tree === root) throw new Error("Nothing is staged");
  if (!allow_secrets) {
    const base = await headTree();
    for (const [path, e] of index) {
      if (base.get(path)?.id !== e.id && SECRET.test(await blobText(e.id))) throw new Error(`${path} holds what looks like a secret key`);
    }
  }
  const who = await identity();
  const minutes = -new Date().getTimezoneOffset();
  const zone = (minutes < 0 ? "-" : "+") + String(Math.floor(Math.abs(minutes) / 60)).padStart(2, "0") + String(Math.abs(minutes) % 60).padStart(2, "0");
  const when = `${Math.floor(Date.now() / 1000)} ${zone}`;
  const text = `tree ${root}\n${h.id ? `parent ${h.id}\n` : ""}author ${who} ${when}\ncommitter ${who} ${when}\n\n${message.trim()}\n`;
  const id = await writeObject("commit", enc.encode(text));
  await write(h.ref ? `.git/${h.ref}` : ".git/HEAD", enc.encode(id + "\n"));
  return { id };
}

async function change({ branch, create }) {
  writable();
  if (!/^(?!-)(?!.*(\.\.|@\{|\/\/))[^\s~^:?*[\\]+(?<![/.])$/.test(branch)) throw new Error("That is not a valid branch name");
  const ref = `refs/heads/${branch}`;
  const h = await head();
  const known = (await refs()).get(ref);
  if (create) {
    if (known) throw new Error("That branch already exists");
    if (h.id) await write(`.git/${ref}`, enc.encode(h.id + "\n"));
  } else {
    if (!known) throw new Error("There is no branch " + branch);
    const now = await status();
    if (now.files.some((f) => !f.untracked)) throw new Error("Commit your changes before switching branches");
    const from = await headTree();
    const to = await flatten((await commitOf(known)).tree);
    for (const path of to.keys()) {
      if (!from.has(path) && tree.has(path)) throw new Error(`Switching would overwrite the untracked file ${path}`);
    }
    const index = await readIndex();
    for (const path of from.keys()) {
      if (!to.has(path)) { await remove(path); index.delete(path); }
    }
    for (const [path, e] of to) {
      if (from.get(path)?.id === e.id) continue;
      let { data } = await readObject(e.id);
      if (crlf && !data.subarray(0, 8000).includes(0)) data = enc.encode(dec.decode(data).replace(/\r?\n/g, "\r\n"));
      await write(path, data);
      const file = await tree.get(path)();
      index.set(path, { id: e.id, mode: e.mode, size: file.size, mtime: Math.floor(file.lastModified / 1000) });
    }
    await writeIndex(index);
  }
  await write(".git/HEAD", enc.encode(`ref: ${ref}\n`));
}

async function init() {
  if (!tree) await pick();
  writable();
  if (tree.has(".git/HEAD")) return;
  await write(".git/HEAD", enc.encode("ref: refs/heads/main\n"));
  await write(".git/config", enc.encode("[core]\n\trepositoryformatversion = 0\n\tfilemode = false\n\tbare = false\n"));
  await dir.getDirectoryHandle(".git", { create: true }).then(async (git) => {
    await git.getDirectoryHandle("objects", { create: true });
    await (await git.getDirectoryHandle("refs", { create: true })).getDirectoryHandle("heads", { create: true });
  });
}

const network = () => { throw new Error("Browsers block git servers from answering web pages: clone, fetch and push need the Cascade desktop app"); };

window.CascadeWebGit = {
  files: () => tree,
  commands: {
    initial_repo: () => null,
    pick_folder: pick,
    git_status: status,
    git_graph: ({ limit } = {}) => graph(limit),
    git_show: ({ id }) => show(id),
    git_diff: diff,
    git_init: init,
    git_stage: stage,
    git_unstage: unstage,
    git_commit: commit,
    git_switch: change,
    git_clone: network,
    git_remote: network,
  },
};
})();
