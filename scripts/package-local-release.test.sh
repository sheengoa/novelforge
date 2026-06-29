#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-release-package-test.XXXXXX")"
trap 'rm -rf "${tmp_root}"' EXIT

fake_bin="${tmp_root}/bin"
mkdir -p "${fake_bin}"

cat >"${fake_bin}/cargo" <<'FAKE_CARGO'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$1" == "build" && "$2" == "--release" ]]; then
  mkdir -p target/release
  printf '#!/usr/bin/env bash\nexit 0\n' > target/release/novelforge-server
  printf '#!/usr/bin/env bash\nexit 0\n' > target/release/novelforge-cli
  chmod +x target/release/novelforge-server target/release/novelforge-cli
  exit 0
fi
if [[ "$1" == "fmt" ]]; then
  exit 0
fi
if [[ "$1" == "test" ]]; then
  exit 0
fi
echo "unexpected cargo invocation: $*" >&2
exit 1
FAKE_CARGO
chmod +x "${fake_bin}/cargo"

cat >"${fake_bin}/npm" <<'FAKE_NPM'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$1" == "--prefix" && "$3" == "run" && "$4" == "build" ]]; then
  mkdir -p frontend/dist
  printf '<html></html>\n' > frontend/dist/index.html
  exit 0
fi
echo "unexpected npm invocation: $*" >&2
exit 1
FAKE_NPM
chmod +x "${fake_bin}/npm"

PATH="${fake_bin}:${PATH}" \
NOVELFORGE_SKIP_RELEASE_VERIFY=1 \
  bash "${repo_root}/scripts/package-local-release.sh" >/dev/null

release_dir="$(find "${repo_root}/.novelforge-release" -mindepth 1 -maxdepth 1 -type d | sort | tail -n 1)"
test -f "${release_dir}/RELEASE-MANIFEST.json"
test -f "${release_dir}.tar.gz"
test -f "${release_dir}.tar.gz.sha256"

grep -q '"schema_version": 1' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"commit_hash":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"rust_version":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"node_version":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"frontend_asset_hash":' "${release_dir}/RELEASE-MANIFEST.json"
tar -tzf "${release_dir}.tar.gz" | grep -q "${release_dir#${repo_root}/.novelforge-release/}/RELEASE-MANIFEST.json"
