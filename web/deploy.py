"""Assembles the public website into OUT: the project page at the root and the web app (see site.py) in app/.

    sh web/build.sh && (cd frontend && node scripts/prepare-dist.mjs) && python3 web/deploy.py OUT
"""

import os
import shutil
import sys

from importlib.util import module_from_spec, spec_from_file_location

def load_site():
    spec = spec_from_file_location("cascade_site", os.path.join(os.path.dirname(os.path.abspath(__file__)), "site.py"))
    module = module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

def main(out):
    site = load_site()
    shutil.copytree(site.at("web", "landing"), out, dirs_exist_ok=True)
    shutil.copy(site.at("brand", "cascade.svg"), os.path.join(out, "icon.svg"))
    shutil.copytree(site.at("frontend", "fonts"), os.path.join(out, "fonts"), dirs_exist_ok=True)
    # A rebuild starts the app afresh: site.py renames the simple page, which fails over an old copy.
    shutil.rmtree(os.path.join(out, "app"), ignore_errors=True)
    site.main(os.path.join(out, "app"))

if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]))
