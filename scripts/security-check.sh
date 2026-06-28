#!/usr/bin/env bash
set -euo pipefail

if ! command -v cargo-audit >/dev/null 2>&1; then
  echo "missing cargo-audit; install with: cargo install cargo-audit --locked" >&2
  exit 2
fi

# RUSTSEC-2023-0071 is reported through sqlx's optional MySQL dependency graph in Cargo.lock.
# NovelForge builds sqlx with default-features=false and only the sqlite feature enabled.
audit_args=(--ignore RUSTSEC-2023-0071)
if [[ -d "${CARGO_HOME:-${HOME}/.cargo}/advisory-db" ]]; then
  audit_args+=(--no-fetch --stale)
fi
cargo audit "${audit_args[@]}"
npm --prefix frontend audit --audit-level=moderate

if rg -n "OPENAI_API_KEY=.+|OPENAI_COMPATIBLE_API_KEY=.+|BEGIN (RSA|OPENSSH|PRIVATE) KEY" . \
    -g '!target/**' \
    -g '!frontend/node_modules/**' \
    -g '!frontend/dist/**' \
    -g '!docs/**' \
    -g '!scripts/security-check.sh'
then
  echo "secret-like material found in tracked source paths" >&2
  exit 1
fi
