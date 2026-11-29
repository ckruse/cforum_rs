#!/usr/bin/env bash

set -euo pipefail

cd "$(dirname "$0")/.."

cargo sqlx prepare --workspace -- --all-targets
cargo +nightly fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/check-js.sh
