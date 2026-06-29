#!/usr/bin/env bash
set -euo pipefail

if ! command -v cargo-deny >/dev/null 2>&1; then
  echo "missing cargo-deny; install with: cargo install cargo-deny --locked" >&2
  exit 2
fi

cargo-deny check advisories bans licenses sources
