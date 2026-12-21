// Cascade IDE in a browser: stands in for the Rust side (`window.__TAURI__`). One project, /project, kept in
// localStorage. ide-defaults.js (written by web/site.py from the IDE's sources) gives the commands, keys and colors.
// Current limit: editing and files only; builds, git, terminals, language servers and the rest need the desktop app, and
// settings cannot be changed here. Browser storage holds about 5 MB.

(() => {
const KEY = "cascade.web.ide.files", ROOT = "/project";
const D = window.CASCADE_IDE_DEFAULTS;
const listeners = {};
const read = () => {
  try { const v = JSON.parse(localStorage.getItem(KEY)); if (v) return v; } catch (_) {}
  return { files: { "/project/README.md": "# Project\n\nFiles here are saved in this browser (localStorage).\n", "/project/main.rs": "fn main() {\n    println!(\"Hello\");\n}\n" }, dirs: [ROOT] };
};
function write(fs) {
  try { localStorage.setItem(KEY, JSON.stringify(fs)); } catch (_) { throw "Browser storage is full: nothing was saved"; }
}

const LANGUAGES = [
  ["rust", "Rust", "rs", "//"], ["javascript", "JavaScript", "js mjs cjs jsx", "//"], ["typescript", "TypeScript", "ts tsx", "//"],
  ["python", "Python", "py", "#"], ["html", "HTML", "html htm", null], ["css", "CSS", "css", null], ["json", "JSON", "json", null],
  ["markdown", "Markdown", "md markdown", null], ["toml", "TOML", "toml", "#"], ["yaml", "YAML", "yaml yml", "#"],
  ["c", "C", "c h", "//"], ["cpp", "C++", "cpp cc cxx hpp", "//"], ["java", "Java", "java", "//"], ["go", "Go", "go", "//"], ["shellscript", "Shell", "sh bash", "#"],
].map(([id, name, ext, line]) => ({
  id, name, extensions: ext.split(" ").map(e => "." + e), filenames: [],
  config: { line_comment: line, block_comment: line === "//" ? ["/*", "*/"] : null, brackets: [["(", ")"], ["[", "]"], ["{", "}"]], auto_closing: ["()", "[]", "{}", "\"\""].map(p => ({ open: p[0], close: p[1] })) },
}));
const language = path => LANGUAGES.find(l => l.extensions.some(e => path.toLowerCase().endsWith(e)));

const SETTINGS = {
  theme: D.themes[0].name, font_size: 14, ui_scale: 1, exclude: [], languages: {}, tasks: [], keymap: "cascade-ide", auto_tools: false,
  editor: { auto_close_pairs: true, auto_indent: true, suggest_on_type: true, word_suggestions: true, hover: false, live_problems: false, line_numbers: true, highlight_error_lines: true, trim_trailing_whitespace_on_save: false, format_on_save: false, font_family: "'Cascade Mono', Consolas, monospace", minimap: true, word_wrap: false, sticky_scroll: false, bracket_pair_colorization: true, render_whitespace: "selection", cursor_style: "line", indent_guides: true, git_gutter: false, inline_blame: false, usage_counts: false, inlay_hints: false, semantic_highlighting: false, key_mode: "default", line_height: 1.5, font_ligatures: true },
  layout: { files_panel: true, side_panel: true, bottom_panel: true, files_width: 250, side_width: 340, bottom_height: 240, markdown_preview: true },
  security: { strict_sandbox: false, allow_network: false }, terminal: { shell: "", args: [], env: {}, scrollback: 10000 },
  lsp: { enabled: false }, mouse_bindings: {}, context_menu: [], toolbar: [], ui_language: "auto", extensions: {}, disabled_inspections: [], structural_templates: [], architecture_rules: [],
};

const parent = p => p.slice(0, p.lastIndexOf("/")) || "/";
const under = (p, dir) => p === dir || p.startsWith(dir + "/");

const commands = {
  get_config: () => ({ config: { settings: SETTINGS, theme: D.themes[0], themes: D.themes, bindings: D.bindings, errors: [], config_dir: "/config" }, user_css: "", user_js: "", commands: D.commands }),
  get_languages: () => LANGUAGES,
  initial_folder: () => ROOT,
  pick_folder: () => ROOT,
  open_workspace: () => {
    // There is no symbol index here; say so once the interface has put up "indexing…".
    setTimeout(() => (listeners["index-ready"] || []).forEach(fn => fn({ payload: { files: Object.keys(read().files).length, symbols: 0, ms: 0 } })), 200);
    return { root: ROOT, name: "project", build_system: null, branch: null };
  },
  list_dir: ({ path }) => {
    const fs = read();
    const entry = (p, is_dir) => ({ name: p.slice(p.lastIndexOf("/") + 1), path: p, is_dir });
    return [...fs.dirs.filter(d => d !== path && parent(d) === path).map(d => entry(d, true)), ...Object.keys(fs.files).filter(f => parent(f) === path).map(f => entry(f, false))]
      .sort((a, b) => b.is_dir - a.is_dir || a.name.localeCompare(b.name));
  },
  read_file: ({ path }) => {
    const text = read().files[path];
    if (text === undefined) throw path + ": no such file";
    const l = language(path);
    return { text, language: l ? l.id : null, language_name: l ? l.name : null };
  },
  write_file: ({ path, text }) => {
    const fs = read();
    if (!fs.dirs.includes(parent(path))) throw path + ": the folder does not exist";
    fs.files[path] = text;
    write(fs);
  },
  create_path: ({ path, dir }) => {
    const fs = read();
    if (!under(path, ROOT) || path.includes("/../")) throw path + ": outside the project";
    if (path in fs.files || fs.dirs.includes(path)) throw path + " already exists";
    for (let d = parent(path); under(d, ROOT) && !fs.dirs.includes(d); d = parent(d)) fs.dirs.push(d);
    dir ? fs.dirs.push(path) : (fs.files[path] = "");
    write(fs);
  },
  rename_path: ({ from, to }) => {
    const fs = read();
    if (to in fs.files || fs.dirs.includes(to)) throw to + " already exists";
    if (!under(to, ROOT) || under(to, from) || !fs.dirs.includes(parent(to))) throw to + ": cannot move there";
    const moved = p => under(p, from) ? to + p.slice(from.length) : p;
    fs.dirs = fs.dirs.map(moved);
    fs.files = Object.fromEntries(Object.entries(fs.files).map(([p, t]) => [moved(p), t]));
    write(fs);
  },
  delete_path: ({ path }) => {
    if (path === ROOT) throw "The project folder cannot be deleted";
    const fs = read();
    fs.dirs = fs.dirs.filter(d => !under(d, path));
    fs.files = Object.fromEntries(Object.entries(fs.files).filter(([p]) => !under(p, path)));
    write(fs);
  },
  project_files: () => Object.keys(read().files),
  analyze_file: () => ({ problems: [], symbols: [] }),
  // Empty answers for what the interface asks for on its own.
  startup_ms: () => Math.round(performance.now()), git_status: () => null, git_head_text: () => null, vcs_blame: () => [],
  notify_open: () => null, ui_log: () => null, extensions_list: () => [], symbol_kinds: () => [], lsp_servers: () => [], lsp_signature: () => null,
  complete: () => null, hover: () => null, inlay_hints: () => [], semantic_tokens: () => [], code_lenses: () => [], editorconfig_props: () => ({}),
  db_sources: () => ({ sources: [], errors: [] }), db_drivers: () => [], app_logs: () => [], terminal_shells: () => [], recovery_list: () => [],
  tests_results: () => [], tests_discover: () => [], scratch_list: () => [], run_configs: () => [], dev_status: () => null, word_at_offset: () => "",
};

window.__TAURI__ = {
  core: {
    invoke: async (command, args = {}) => {
      if (!Object.hasOwn(commands, command)) throw "Available in the desktop app: " + command;
      return commands[command](args) ?? null;
    },
    convertFileSrc: p => p,
  },
  event: { listen: async (event, fn) => { (listeners[event] ||= []).push(fn); return () => {}; }, emit: async () => {} },
  window: { getCurrentWindow: () => ({ setTitle: async () => {}, onCloseRequested: async () => () => {} }) },
};
})();
