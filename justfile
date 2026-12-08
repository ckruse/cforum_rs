default: build

deps:
    npm ci --ignore-scripts

clean-assets:
    rm -rf static/css static/js static/media static/sw.js static/sw.js.map static/nav.js static/nav.js.map

assets: clean-assets
    npm run --silent build

watch:
    npm run --silent watch

build: assets
    cargo build

release: assets
    cargo build --release

upload-sourcemaps +origins:
    scripts/upload-sourcemaps.sh {{origins}}

dev: assets
    #!/usr/bin/env bash
    set -euo pipefail
    trap 'kill 0' EXIT
    npm run --silent watch &
    watchexec --restart --watch src --watch crates --watch templates --watch migrations \
        --exts rs,j2,toml,sql -- cargo run

check:
    cargo clippy --workspace --all-targets
    scripts/check-js.sh

test:
    cargo test --workspace
    npm run --silent test
