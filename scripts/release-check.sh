#!/usr/bin/env bash
set -euo pipefail

# 发布特有检查：README 生产运维文档标记、备份/恢复演练、生产模式拒绝默认 token。
# 通用校验（cargo fmt/clippy/test、npm audit、cargo audit、cargo-deny、e2e 等）
# 由 verify.sh / security-check.sh / dependency-check.sh / perf-check.sh 覆盖，
# 此处不再重复执行（CI 中按步骤分别调用，避免同一检查跑两遍）。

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
