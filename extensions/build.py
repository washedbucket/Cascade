"""Puts the web app (Cascade running on WebAssembly) inside the browser and VS Code extensions.

    python extensions/build.py [APP]

APP is a built web app folder (the one with index.html and cascade_web.wasm). Without it, web/site.py builds one, which
needs `sh web/build.sh` and `node scripts/prepare-dist.mjs` (in frontend/) to have run.
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def externalize(app):
    """Moves every inline script into a file beside its page: an extension may not run inline ones."""
    for folder, _, files in os.walk(app):
        for name in files:
            if not name.endswith(".html"):
                continue
            path = os.path.join(folder, name)
            with open(path, encoding="utf-8", newline="") as f:
                page = f.read()
            count = 0

            def move(match):
                nonlocal count
                attrs, code = match.group(1), match.group(2)
                if "src=" in attrs or re.search(r'type="(?!module|text/javascript)', attrs):
                    return match.group(0)
                count += 1
                script = "%s.%d.js" % (name[:-5], count)
                with open(os.path.join(folder, script), "w", encoding="utf-8", newline="") as out:
                    out.write(code)
                return '<script%s src="%s"></script>' % (attrs, script)

            page = re.sub(r"<script\b([^>]*)>(.*?)</script>", move, page, flags=re.S)
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(page)


def main(app):
    for name in ("index.html", "cascade_web.wasm"):
        if not os.path.isfile(os.path.join(app, name)):
            sys.exit("%s is not a built web app: it has no %s" % (app, name))
    for extension in ("browser", "vscode"):
        out = os.path.join(HERE, extension, "app")
        shutil.rmtree(out, ignore_errors=True)
        shutil.copytree(app, out)
        externalize(out)
        print(out)


if len(sys.argv) > 1:
    main(sys.argv[1])
else:
    with tempfile.TemporaryDirectory() as temporary:
        site = os.path.join(temporary, "site")
        subprocess.run([sys.executable, os.path.join(HERE, "..", "web", "site.py"), site], check=True)
        main(site)
