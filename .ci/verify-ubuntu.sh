#!/usr/bin/env bash
set -euo pipefail
tar -C /source --exclude=.git --exclude=target --exclude='*.sqlite3*' --exclude='.env*' -cf - . | tar -xf - -C /work
cd /work
cargo test --workspace --locked
cargo build --release --locked -p factory-desktop
bash .ci/package-linux.sh
