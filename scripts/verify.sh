#!/usr/bin/env bash
set -euo pipefail

cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

pushd frontend >/dev/null
npm run build
npm run test
npm run e2e
popd >/dev/null
