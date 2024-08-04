#!/usr/bin/env bash

set -euo pipefail

cd "$(dirname "$0")/.."

npm ci --ignore-scripts >/dev/null
npm run --silent fmt:check
npm run --silent lint
npm run --silent typecheck
npm run --silent test
