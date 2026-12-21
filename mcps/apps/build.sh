#!/bin/sh
set -e
out="${1:?give the folder for the .wasm files}"
cd "$(dirname "$0")/../.."
mkdir -p "$out"
for pair in draw:draw scene:3d studio:studio media:media; do
  feature="${pair%%:*}"
  name="${pair##*:}"
  cargo build --release -p cascade-mcp-apps --target wasm32-wasip1 --no-default-features --features "$feature"
  cp "${CARGO_TARGET_DIR:-target}/wasm32-wasip1/release/cascade_mcp_apps.wasm" "$out/$name.wasm"
done
