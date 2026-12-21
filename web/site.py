"""Assembles the web app into SITE: the desktop interface (frontend/dist, built by prepare-dist) running on the
WebAssembly engine, the IDE in ide/ and Studio in studio/. web/www holds the engine files the app uses.

    sh web/build.sh && (cd frontend && node scripts/prepare-dist.mjs) && python3 web/site.py SITE
"""

import hashlib
import json
import os
import re
import shutil
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

def at(*parts):
    return os.path.join(ROOT, *parts)

def beside(*monorepo, split):
    """A folder of the IDE or Studio: inside this repository before the split, in a sibling repository after it."""
    for path in (at(*monorepo), at("..", *split)):
        if os.path.isdir(path):
            return path
    sys.exit("missing %s: clone its repository beside this one" % split[0])

def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()

def inject(path, head="", body=""):
    """Puts `head` before every script of the page and `body` after them."""
    page = read(path)
    assert "<head>" in page and "</body>" in page, path + " has no head or body"
    page = page.replace("<head>", "<head>\n" + head, 1)
    end = page.rindex("</body>")
    page = page[:end] + body + page[end:]
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(page)

BACK = ('<style>#cascadeBack{position:fixed;z-index:2000;right:12px;bottom:34px;padding:5px 10px;border-radius:999px;background:#161616;'
        'border:1px solid #333;color:#ececec;font:12px system-ui,sans-serif;text-decoration:none}@media(max-width:700px){#cascadeBack{bottom:96px;right:8px}}</style>'
        '<a id="cascadeBack" href="../index.html">Cascade chat</a>\n')

def ide_defaults():
    """The IDE's commands, key bindings and colors, read from its Rust sources so that they cannot drift."""
    src = beside("ide", "src", split=("Ide", "editor", "src"))
    ipc, settings = read(os.path.join(src, "ipc.rs")), read(os.path.join(src, "settings.rs"))

    def pairs(source, name):
        block = re.search(r"const %s\b[^=]*=\s*&\[(.*?)\n\];" % name, source, re.S).group(1)
        found = re.findall(r'\(\s*("(?:[^"\\]|\\.)*")\s*,\s*("(?:[^"\\]|\\.)*")\s*,?\s*\)', block)
        assert found, name + " not found"
        return [[json.loads(a), json.loads(b)] for a, b in found]

    def theme(function):
        block = re.search(r"fn %s\(\) -> Theme \{(.*?)\n\}" % function, settings, re.S).group(1)
        colors = dict(re.findall(r'(\w+): "(#[0-9a-fA-F]+)"\.into\(\)', block))
        name = re.search(r'name: "([^"]+)"', block).group(1)
        return {"name": name, "dark": "dark: true" in block, "colors": colors, "tokens": {}}

    return {
        "commands": pairs(ipc, "COMMAND_TITLES"),
        "bindings": [{"key": k, "command": c} for k, c in pairs(settings, "DEFAULT_BINDINGS")],
        "themes": [theme("dark_theme"), theme("light_theme")],
    }

def main(site):
    shutil.copytree(at("web", "www"), site, dirs_exist_ok=True)
    assert os.path.exists(os.path.join(site, "cascade_web.wasm")), "run web/build.sh first"
    shutil.copytree(at("frontend", "dist"), site, dirs_exist_ok=True)
    for name in ("web-bridge.js", "web-git.js", "web-graph.js", "web-views.js"):
        shutil.copy(at("web", "desktop", name), site)
    # The stand-in for Tauri must exist before any of the interface's scripts; the view switch comes after them.
    inject(os.path.join(site, "index.html"), '<script src="./web-git.js"></script>\n<script src="./web-graph.js"></script>\n<script src="./web-bridge.js"></script>\n', '<script src="./web-views.js"></script>\n')

    ide = os.path.join(site, "ide")
    shutil.copytree(beside("ide", "ui", split=("Ide", "frontend")), ide, dirs_exist_ok=True, ignore=shutil.ignore_patterns("test-*", "demo.html"))
    shutil.copy(at("web", "desktop", "ide", "ide-bridge.js"), ide)
    with open(os.path.join(ide, "ide-defaults.js"), "w", encoding="utf-8", newline="\n") as f:
        f.write("window.CASCADE_IDE_DEFAULTS = %s;\n" % json.dumps(ide_defaults()))
    inject(os.path.join(ide, "index.html"), '<script src="./ide-defaults.js"></script>\n<script src="./ide-bridge.js"></script>\n', BACK)

    # Studio has its own browser stand-in (app/ui/js/bridge.js).
    studio = os.path.join(site, "studio")
    shutil.copytree(beside("cascade-studio", "app", "ui", split=("Studio", "app", "ui")), studio, dirs_exist_ok=True)
    # A browser tab has no window of its own to close or minimise.
    inject(os.path.join(studio, "index.html"), body="<style>.titlebar .lights{display:none}</style>" + BACK)
    stamp(site)

def stamp(site):
    """Names the service worker's cache after the site's contents, so a new build replaces what browsers kept."""
    digest = hashlib.sha256()
    for folder, folders, files in os.walk(site):
        folders.sort()
        for name in sorted(files):
            if name != "sw.js":
                with open(os.path.join(folder, name), "rb") as f:
                    digest.update(f.read())
    path = os.path.join(site, "sw.js")
    page, count = re.subn(r"const CACHE = '[^']*';", "const CACHE = 'cascade-web-%s';" % digest.hexdigest()[:12], read(path))
    assert count == 1, "sw.js has no cache name"
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(page)

if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]))
