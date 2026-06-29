#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-dependency-check-test.XXXXXX")"
trap 'rm -rf "${tmp_root}"' EXIT

fake_bin="${tmp_root}/bin"
mkdir -p "${fake_bin}"

cat >"${fake_bin}/cargo-deny" <<'FAKE_DENY'
#!/usr/bin/env bash
set -euo pipefail
{
  echo "PWD=${PWD}"
  echo "ARGS=$*"
} >>"${NOVELFORGE_FAKE_DENY_LOG:?}"
exit 0
FAKE_DENY
chmod +x "${fake_bin}/cargo-deny"

run_log="${tmp_root}/deny.log"
NOVELFORGE_FAKE_DENY_LOG="${run_log}" \
PATH="${fake_bin}:${PATH}" \
  bash "${repo_root}/scripts/dependency-check.sh"

grep -q '^ARGS=check advisories bans licenses sources$' "${run_log}"
