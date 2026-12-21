$ErrorActionPreference = "Stop"
$env:RUSTFLAGS = (("$env:RUSTFLAGS").Trim() + " -C target-cpu=native").Trim()
cargo build --profile release-fast
