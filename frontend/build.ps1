$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
if (-not (Get-Command rustc -ErrorAction SilentlyContinue)) { throw "Rust toolchain is required" }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "Cargo is required" }
if (-not (Get-Command node -ErrorAction SilentlyContinue)) { throw "Node.js is required" }
if (-not (Test-Path "package.json")) { throw "desktop package.json not found" }
npm install
npm run prepare:dist
if ($env:CASCADE_CUDA -eq "1") {
  npm run tauri build -- --features cuda
} else {
  npm run tauri build
}
