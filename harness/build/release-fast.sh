#!/usr/bin/env sh
set -eu
RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=native" cargo build --profile release-fast
