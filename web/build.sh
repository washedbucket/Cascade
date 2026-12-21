#!/bin/sh
# Builds the engine for the browser and puts it next to the page: web/www is then the whole app, ready for any static
# web server. 128-bit SIMD runs in Chrome, Edge, Firefox and Safari 16.4 and later.
set -e
cd "$(dirname "$0")/.."
RUSTFLAGS="-C target-feature=+simd128" cargo build --release -p cascade-web --target wasm32-wasip1
cp target/wasm32-wasip1/release/cascade_web.wasm web/www/cascade_web.wasm
echo "web/www is ready; run web/deploy.py to build the site (see web/README.md)."
