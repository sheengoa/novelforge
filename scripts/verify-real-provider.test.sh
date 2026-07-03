#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-real-provider-test.XXXXXX")"
trap 'rm -rf "${tmp_root}"' EXIT

fake_bin="${tmp_root}/bin"
mkdir -p "${fake_bin}"

cat >"${fake_bin}/npm" <<'FAKE_NPM'
#!/usr/bin/env bash
set -euo pipefail
{
  echo "PWD=${PWD}"
  echo "ARGS=$*"
  echo "KIND=${NOVELFORGE_REAL_PROVIDER_KIND:-}"
  echo "BASE=${NOVELFORGE_REAL_PROVIDER_BASE_URL:-}"
  echo "MODEL=${NOVELFORGE_REAL_PROVIDER_MODEL:-}"
  echo "KEY=${NOVELFORGE_REAL_PROVIDER_API_KEY:-}"
  echo "TREND=${NOVELFORGE_REAL_PROVIDER_TREND_DIR:-}"
} >>"${NOVELFORGE_FAKE_NPM_LOG:?}"
if [[ -n "${NOVELFORGE_REAL_PROVIDER_TREND_DIR:-}" ]]; then
  mkdir -p "${NOVELFORGE_REAL_PROVIDER_TREND_DIR}"
  printf '{"samples":[{"step":"fake-real-provider","durationMs":1}]}\n' \
    >"${NOVELFORGE_REAL_PROVIDER_TREND_DIR}/real-provider-long-flow-trend.json"
fi
FAKE_NPM
chmod +x "${fake_bin}/npm"

assert_contains() {
  local haystack="$1"
  local needle="$2"
  if [[ "${haystack}" != *"${needle}"* ]]; then
    echo "expected output to contain: ${needle}" >&2
    echo "actual output:" >&2
    echo "${haystack}" >&2
    exit 1
  fi
}

list_output="$(PATH="${fake_bin}:${PATH}" "${repo_root}/scripts/verify-real-provider.sh" --list)"
for profile in \
  bigmodel_glm \
  openai_compatible \
  anthropic_messages \
  gemini_generate_content \
  ollama_chat \
  azure_openai_chat_completions
do
  assert_contains "${list_output}" "${profile}"
done

skip_dir="${tmp_root}/skip-summary"
skip_log="${tmp_root}/skip-npm.log"
NOVELFORGE_FAKE_NPM_LOG="${skip_log}" \
PATH="${fake_bin}:${PATH}" \
NOVELFORGE_REAL_PROVIDER_MATRIX_DIR="${skip_dir}" \
  "${repo_root}/scripts/verify-real-provider.sh" --all-configured

if [[ -s "${skip_log}" ]]; then
  echo "expected no npm calls for unconfigured matrix" >&2
  cat "${skip_log}" >&2
  exit 1
fi

if ! grep -q '"status":"skipped"' "${skip_dir}/openai_compatible.json"; then
  echo "expected skipped summary for openai_compatible" >&2
  cat "${skip_dir}/openai_compatible.json" >&2
  exit 1
fi

run_dir="${tmp_root}/run-summary"
run_log="${tmp_root}/run-npm.log"
provider_key_env_name="NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_API_KEY"
provider_key_value="redacted-test-token"
NOVELFORGE_FAKE_NPM_LOG="${run_log}" \
PATH="${fake_bin}:${PATH}" \
NOVELFORGE_REAL_PROVIDER_MATRIX_DIR="${run_dir}" \
NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_BASE_URL="https://api.example.com/v1" \
NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_MODEL="test-model" \
env "${provider_key_env_name}=${provider_key_value}" \
  "${repo_root}/scripts/verify-real-provider.sh" --profile openai_compatible

if [[ "$(grep -c '^ARGS=run e2e -- real-provider.spec.ts$' "${run_log}")" -ne 1 ]]; then
  echo "expected exactly one real-provider npm e2e call" >&2
  cat "${run_log}" >&2
  exit 1
fi

if ! grep -q '^TREND=.*/trends/openai_compatible$' "${run_log}"; then
  echo "expected real provider e2e to receive a trend output directory" >&2
  cat "${run_log}" >&2
  exit 1
fi

if grep -q "${provider_key_value}" "${run_dir}/openai_compatible.json"; then
  echo "summary leaked API key value" >&2
  cat "${run_dir}/openai_compatible.json" >&2
  exit 1
fi

grep -q '"status":"passed"' "${run_dir}/openai_compatible.json"
grep -q "\"api_key_env\":\"${provider_key_env_name}\"" \
  "${run_dir}/openai_compatible.json"
grep -q '"trend_path":"trends/openai_compatible/real-provider-long-flow-trend.json"' \
  "${run_dir}/openai_compatible.json"
