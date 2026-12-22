#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p factory-desktop --features visual-tests
export AI_FACTORY_DATA_DIR
AI_FACTORY_DATA_DIR=$(mktemp -d)
trap 'rm -rf "$AI_FACTORY_DATA_DIR"' EXIT
touch "$AI_FACTORY_DATA_DIR/.window-size-test"
app="${CARGO_TARGET_DIR:-target}/debug/factory-desktop"
"$app" --window-size-test --resize
"$app" --window-size-test --move-only
"$app" --window-size-test
