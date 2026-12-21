set -eu
cd "$(dirname "$0")"
command -v rustc >/dev/null
command -v cargo >/dev/null
command -v node >/dev/null
test -f package.json
npm install
npm run prepare:dist
if [ "${CASCADE_CUDA:-0}" = "1" ]; then
  npm run tauri build -- --features cuda
else
  npm run tauri build
fi
