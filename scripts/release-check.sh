#!/usr/bin/env bash
set -euo pipefail

if ! command -v cargo-audit >/dev/null 2>&1; then
  echo "missing cargo-audit; install with: cargo install cargo-audit --locked" >&2
  exit 2
fi

./scripts/verify.sh
./scripts/security-check.sh
./scripts/dependency-check.sh
./scripts/perf-check.sh

readme_required_markers=(
  "./start.sh"
  "random session token"
  "Production Start Command"
  "backup:.novelforge/backups/pre-upgrade"
  "novelforge-restore-check.sqlite"
  "Rollback Procedure"
  "Known Local-First Limitations"
)

for marker in "${readme_required_markers[@]}"; do
  if ! grep -q "${marker}" README.md; then
    echo "README.md is missing required production-operation documentation: ${marker}" >&2
    exit 1
  fi
done

tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-release-check.XXXXXX")"
trap 'rm -rf "${tmp_root}"' EXIT

source_db="${tmp_root}/source.sqlite"
restore_db="${tmp_root}/restore.sqlite"
backup_dir="${tmp_root}/backup"

env NOVELFORGE_DATABASE_URL="sqlite:${source_db}" cargo run -p novelforge-cli -- demo-seed >/dev/null
env NOVELFORGE_DATABASE_URL="sqlite:${source_db}" cargo run -p novelforge-cli -- "backup:${backup_dir}" >/dev/null
env NOVELFORGE_DATABASE_URL="sqlite:${restore_db}" cargo run -p novelforge-cli -- "restore:${backup_dir}" >/dev/null
env NOVELFORGE_DATABASE_URL="sqlite:${restore_db}" cargo run -p novelforge-cli -- doctor >/dev/null

set +e
production_default_output="$(
  timeout 10s env NOVELFORGE_ENV=production NOVELFORGE_SESSION_TOKEN=local-dev-token \
    cargo run -p novelforge-server 2>&1
)"
production_default_status=$?
set -e

if [[ "${production_default_status}" -eq 0 ]]; then
  echo "production mode accepted insecure default token" >&2
  exit 1
fi

if ! grep -q "production session token must be changed" <<<"${production_default_output}"; then
  echo "production default-token check failed for the wrong reason" >&2
  echo "${production_default_output}" >&2
  exit 1
fi

echo "Release check passed"
