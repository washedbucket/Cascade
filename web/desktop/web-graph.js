(() => {
const CODE = /\.(rs|py|js|mjs|cjs|jsx|ts|tsx|go|java|kt|c|h|cc|cpp|cxx|hpp|cs|php|rb|swift|scala|lua|sh)$/i;
const PATTERNS = [
  [/^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+|const\s+|unsafe\s+|extern\s+"C"\s+)*fn\s+(\w+)/, "function"],
  [/^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|trait|union)\s+(\w+)/, "type"],
  [/^\s*(?:async\s+)?def\s+(\w+)/, "function"],
  [/^\s*(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*(\w+)/, "function"],
  [/^\s*func\s+(?:\([^)]*\)\s*)?(\w+)/, "function"],
  [/^\s*(?:export\s+)?(?:default\s+)?(?:public\s+|private\s+|protected\s+|internal\s+|abstract\s+|final\s+|static\s+|sealed\s+|data\s+|open\s+)*(?:class|interface|object|record|module|protocol)\s+(\w+)/, "type"],
  [/^\s*(?:export\s+)?(?:const|let|var)\s+(\w+)\s*=\s*(?:async\s*)?(?:\([^)]*\)|\w+)\s*=>/, "function"],
  [/^\s*(?:public\s+|private\s+|protected\s+|internal\s+|static\s+|final\s+|override\s+|virtual\s+|async\s+|suspend\s+|inline\s+)*fun\s+(?:<[^>]*>\s*)?(?:\w+\.)?(\w+)/, "function"],
  [/^\s*(?:(?:public|private|protected|internal|static|final|override|virtual|async|synchronized|abstract)\s+)+[\w<>\[\],?. ]+?\s+(\w+)\s*\(/, "function"],
  [/^(?:[A-Za-z_][\w*\s]*?[\s*])(\w+)\s*\([^;]*\)\s*\{?\s*$/, "function"],
  [/^\s{2,}(?:static\s+|async\s+|get\s+|set\s+)*(\w+)\s*\([^)]*\)\s*\{\s*$/, "function"],
];
const WORDS = new Set(["if", "for", "while", "switch", "catch", "return", "else", "do", "match", "new", "sizeof", "function"]);
let graph = null;

function symbolsOf(path, lines) {
  const found = [];
  lines.forEach((text, i) => {
    if (text.length > 400) return;
    for (const [re, kind] of PATTERNS) {
      const name = re.exec(text)?.[1];
      if (!name || WORDS.has(name)) continue;
      found.push({ name, qualified: name, kind, path, line: i + 1, end: lines.length, signature: text.trim().slice(0, 160), doc: "", callers: 0, callees: 0 });
      break;
    }
  });
  found.forEach((s, i) => { if (found[i + 1]) s.end = found[i + 1].line - 1; });
  return found;
}

function link(files) {
  const nodes = [...files.values()].flatMap((f) => f.symbols);
  const byName = new Map();
  for (const n of nodes) (byName.get(n.name) || byName.set(n.name, []).get(n.name)).push(n);
  const edges = [];
  for (const n of nodes) {
    if (n.kind !== "function") continue;
    const lines = files.get(n.path).lines;
    const seen = new Set();
    for (let i = n.line - 1; i < n.end; i++) {
      for (const m of lines[i].matchAll(/(\w+)\s*(?:::<[^>]*>)?\(/g)) {
        const targets = byName.get(m[1]);
        if (!targets || (i === n.line - 1 && m[1] === n.name) || seen.has(m[1])) continue;
        const near = targets.find((t) => t.path === n.path) || (targets.length === 1 ? targets[0] : null);
        if (!near) continue;
        seen.add(m[1]);
        edges.push({ from: n, to: near, path: n.path, line: i + 1 });
        n.callees++;
        near.callers++;
      }
    }
  }
  return { nodes, edges };
}

async function index() {
  const started = performance.now();
  const tree = window.CascadeWebGit.files();
  if (!tree) throw new Error("Open a folder to index its code");
  const before = graph?.tree === tree ? graph.files : new Map();
  const files = new Map();
  let added = 0, changed = 0, skipped = 0, truncated = false;
  for (const [path, get] of tree) {
    if (path.startsWith(".git/") || !CODE.test(path)) continue;
    const file = await get();
    if (file.size > 1_000_000) { skipped++; continue; }
    if (files.size >= 20000) { truncated = true; break; }
    const stamp = `${file.size}:${file.lastModified}`;
    const old = before.get(path);
    if (old?.stamp === stamp) { files.set(path, old); continue; }
    old ? changed++ : added++;
    const lines = new TextDecoder().decode(await file.arrayBuffer()).split(/\r?\n/);
    files.set(path, { stamp, lines, symbols: symbolsOf(path, lines) });
  }
  const removed = [...before.keys()].filter((p) => !files.has(p)).length;
  files.forEach((f) => f.symbols.forEach((s) => { s.callers = 0; s.callees = 0; }));
  graph = { tree, files, ...link(files) };
  return { files: files.size, symbols: graph.nodes.length, added, changed, removed, skipped, truncated, notes_stale: 0, millis: Math.round(performance.now() - started) };
}

const need = async () => { if (!graph || graph.tree !== window.CascadeWebGit.files()) await index(); return graph; };
const terms = (text) => (String(text).replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase().match(/[a-z0-9]{2,}/g) || []).filter((w) => !["the", "what", "where", "how", "does", "is", "handles", "handle"].includes(w));

async function find({ question, limit = 30 }) {
  const g = await need();
  const wanted = terms(question);
  return g.nodes
    .map((node) => {
      const name = node.name.toLowerCase(), rest = `${node.path} ${node.signature}`.toLowerCase();
      const hit = wanted.reduce((s, w) => s + (name === w ? 8 : name.includes(w) ? 4 : rest.includes(w) ? 1 : 0), 0);
      return { node, score: hit && hit + Math.log1p(node.callers) / 4, note: null };
    })
    .filter((h) => h.score)
    .sort((a, b) => b.score - a.score)
    .slice(0, limit);
}

async function grep({ pattern, limit = 50 }) {
  const g = await need();
  let re;
  try { re = new RegExp(pattern, "i"); } catch { re = new RegExp(pattern.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "i"); }
  const groups = new Map();
  let total = 0, truncated = false;
  for (const [path, f] of g.files) {
    for (let i = 0; i < f.lines.length; i++) {
      if (!re.test(f.lines[i])) continue;
      if (total >= limit) { truncated = true; break; }
      total++;
      const symbol = f.symbols.findLast((s) => s.line <= i + 1)?.name || null;
      const key = `${path}\0${symbol}`;
      (groups.get(key) || groups.set(key, { path, symbol, hits: [] }).get(key)).hits.push({ line: i + 1, text: f.lines[i].trim().slice(0, 200) });
    }
    if (truncated) break;
  }
  return { groups: [...groups.values()], total, truncated };
}

function walk(g, roots, callers, depth) {
  const seen = new Set(roots), edges = [], reached = [];
  let front = roots;
  for (let d = 1; d <= depth && front.length; d++) {
    const next = [];
    const inFront = new Set(front);
    for (const e of g.edges) {
      if (!inFront.has(callers ? e.to : e.from)) continue;
      const other = callers ? e.from : e.to;
      edges.push({ from: e.from.name, to: e.to.name, depth: d, path: e.path, line: e.line });
      if (!seen.has(other)) { seen.add(other); next.push(other); reached.push({ node: other, depth: d }); }
    }
    front = next;
  }
  return { edges, reached };
}

async function trace({ symbol, direction = "callers", depth = 2 }) {
  const g = await need();
  const roots = g.nodes.filter((n) => n.name === symbol);
  const { edges } = walk(g, roots, direction === "callers", depth);
  return { roots, direction, edges: edges.slice(0, 200), truncated: edges.length > 200 };
}

async function impact({ paths } = {}) {
  const g = await need();
  const changed = paths || (await window.CascadeWebGit.commands.git_status()).files.map((f) => f.path);
  const roots = g.nodes.filter((n) => changed.includes(n.path));
  const { reached } = walk(g, roots, true, 3);
  return { changed_symbols: roots.length, affected: reached.slice(0, 100), files: changed };
}

async function map({ tokens = 2000 } = {}) {
  const g = await need();
  let out = "";
  const weight = (f) => f.symbols.reduce((s, n) => s + n.callers + 0.1, 0);
  for (const [path, f] of [...g.files].sort((a, b) => weight(b[1]) - weight(a[1]))) {
    const top = [...f.symbols].sort((a, b) => b.callers - a.callers).slice(0, 8).sort((a, b) => a.line - b.line);
    if (!top.length) continue;
    const block = `${path}\n${top.map((n) => `  ${n.line}: ${n.signature}`).join("\n")}\n`;
    if (out.length + block.length > tokens * 4) break;
    out += block;
  }
  return out || "No symbols found.";
}

window.CascadeWebGraph = {
  commands: {
    graph_status: index,
    graph_find: find,
    graph_grep: grep,
    graph_trace: trace,
    graph_impact: impact,
    graph_map: map,
    graph_clear: () => { graph = null; },
  },
};
})();
