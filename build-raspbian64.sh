#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
cd "$ROOT_DIR"

if ! command -v cross >/dev/null 2>&1; then
    echo "cross is required. Install it with: cargo install cross --locked" >&2
    exit 1
fi

exec cross build \
    --manifest-path Cargo.toml \
    --release \
    --target aarch64-unknown-linux-gnu \
    --package kodiproxy \
    "$@"