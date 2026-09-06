#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-release-package-test.XXXXXX")"
fake_bin="${tmp_root}/bin"
release_name="test-${tmp_root##*/}"
archive_format="${NOVELFORGE_RELEASE_ARCHIVE_FORMAT:-tar.gz}"
archive_path="${repo_root}/.novelforge-release/${release_name}.${archive_format}"
mkdir -p "${fake_bin}"
trap 'rm -rf "${tmp_root}"' EXIT

cat >"${fake_bin}/cargo" <<'FAKE_CARGO'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$1" == "build" && "$2" == "--release" ]]; then
  target_dir="${CARGO_TARGET_DIR:-target}/release"
  mkdir -p "${target_dir}"
  printf '#!/usr/bin/env bash\nexit 0\n' > "${target_dir}/novelforge-server"
  printf '#!/usr/bin/env bash\nexit 0\n' > "${target_dir}/novelforge-cli"
  chmod +x "${target_dir}/novelforge-server" "${target_dir}/novelforge-cli"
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
NOVELFORGE_SKIP_REASON="test harness skips full verify" \
NOVELFORGE_TARGET_DIR="${tmp_root}/target" \
NOVELFORGE_RELEASE_NAME="${release_name}" \
NOVELFORGE_RELEASE_ARCHIVE_FORMAT="${archive_format}" \
  bash "${repo_root}/scripts/package-local-release.sh" >/dev/null

release_dir="${repo_root}/.novelforge-release/${release_name}"
test -f "${release_dir}/RELEASE-MANIFEST.json"
test -f "${archive_path}"
test -f "${archive_path}.sha256"
test -f "${release_dir}/start.sh"
test -f "${release_dir}/start-windows.ps1"
test -f "${release_dir}/start-windows.bat"

grep -q '"schema_version": 1' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"commit_hash":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"rust_version":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"node_version":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"frontend_asset_hash":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"platform":' "${release_dir}/RELEASE-MANIFEST.json"
grep -q '"skip_release_verify": true' "${release_dir}/RELEASE-MANIFEST.json"
grep -qF "test harness skips full verify" "${release_dir}/RELEASE-MANIFEST.json"
if [[ "${archive_format}" == "zip" ]]; then
  unzip -Z1 "${archive_path}" | grep -q "${release_name}/RELEASE-MANIFEST.json"
else
  tar -tzf "${archive_path}" | grep -q "${release_name}/RELEASE-MANIFEST.json"
fi
if command -v sha256sum >/dev/null 2>&1; then
  (cd "$(dirname "${archive_path}")" && sha256sum -c "$(basename "${archive_path}").sha256")
else
  (cd "$(dirname "${archive_path}")" && shasum -a 256 -c "$(basename "${archive_path}").sha256")
fi

assert_fails_with() {
  local expected="$1"
  shift
  local output status
  set +e
  output="$("$@" 2>&1)"
  status=$?
  set -e
  if [[ "${status}" -eq 0 ]]; then
    echo "expected failure but command succeeded" >&2
    echo "${output}" >&2
    exit 1
  fi
  if ! grep -qF -- "${expected}" <<<"${output}"; then
    echo "expected output to contain: ${expected}" >&2
    echo "actual output:" >&2
    echo "${output}" >&2
    exit 1
  fi
}

# OPS-08：非法 release name 直接拒绝（无需先构建）。
assert_fails_with "NOVELFORGE_RELEASE_NAME only allows" \
  env NOVELFORGE_SKIP_RELEASE_VERIFY=1 NOVELFORGE_SKIP_REASON=test \
  NOVELFORGE_TARGET_DIR="${tmp_root}/target" NOVELFORGE_RELEASE_NAME="bad/name" \
  bash "${repo_root}/scripts/package-local-release.sh"

# OPS-09：SKIP=1 缺少 SKIP_REASON 直接拒绝。
assert_fails_with "requires NOVELFORGE_SKIP_REASON" \
  env NOVELFORGE_SKIP_RELEASE_VERIFY=1 \
  NOVELFORGE_TARGET_DIR="${tmp_root}/target" NOVELFORGE_RELEASE_NAME="${release_name}-skip-no-reason" \
  bash "${repo_root}/scripts/package-local-release.sh"

# OPS-09：SKIP=1 提供 SKIP_REASON 时打包成功且原因写入 manifest。
skip_name="${release_name}-skipped"
PATH="${fake_bin}:${PATH}" \
NOVELFORGE_SKIP_RELEASE_VERIFY=1 NOVELFORGE_SKIP_REASON='本地验证已由其他流程覆盖 "quote" test' \
  NOVELFORGE_TARGET_DIR="${tmp_root}/target" NOVELFORGE_RELEASE_NAME="${skip_name}" \
  bash "${repo_root}/scripts/package-local-release.sh" >/dev/null
skip_dir="${repo_root}/.novelforge-release/${skip_name}"
grep -q '"skip_release_verify": true' "${skip_dir}/RELEASE-MANIFEST.json"
grep -qF '\"quote\"' "${skip_dir}/RELEASE-MANIFEST.json"
