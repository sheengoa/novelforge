#!/usr/bin/env bash
set -euo pipefail

cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p novelforge-cli backup_
cargo test -p novelforge-cli restore_
for test_script in scripts/*.test.sh; do
  bash "${test_script}"
done

pushd frontend >/dev/null
npm run build
npm run test
npm audit --audit-level=moderate
CI=1 npm run e2e
popd >/dev/null
