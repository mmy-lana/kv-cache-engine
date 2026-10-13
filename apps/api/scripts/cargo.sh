#!/usr/bin/env bash
# Runs cargo inside Docker when the host has no Rust toolchain; target/ is
# bind-mounted so incremental rebuilds stay cheap.
set -euo pipefail
cd "$(dirname "$0")/.."
if command -v cargo >/dev/null 2>&1; then
  exec cargo "$@"
fi
mkdir -p .docker
exec docker run --rm -e CARGO_TARGET_DIR=/src/target -v "$PWD:/src" -w /src rust:1-slim cargo "$@"
