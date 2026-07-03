#!/usr/bin/env bash
set -euo pipefail

profiles=(
  bigmodel_glm
  openai_compatible
  anthropic_messages
  gemini_generate_content
  ollama_chat
  azure_openai_chat_completions
)

provider_kind_for_profile() {
  case "$1" in
    bigmodel_glm|openai_compatible) echo "openai_compatible" ;;
    anthropic_messages) echo "anthropic_messages" ;;
    gemini_generate_content) echo "gemini_generate_content" ;;
    ollama_chat) echo "ollama_chat" ;;
    azure_openai_chat_completions) echo "azure_openai_chat_completions" ;;
    *) return 1 ;;
  esac
}

profile_prefix() {
  local upper
  upper="$(tr '[:lower:]' '[:upper:]' <<<"$1")"
  echo "NOVELFORGE_REAL_PROVIDER_${upper}"
}

matrix_dir() {
  echo "${NOVELFORGE_REAL_PROVIDER_MATRIX_DIR:-.novelforge/real-provider-matrix}"
}

json_escape() {
  local value="$1"
  value="${value//\\/\\\\}"
  value="${value//\"/\\\"}"
  value="${value//$'\n'/ }"
  printf '%s' "${value}"
}

base_url_host() {
  local base_url="$1"
  local without_scheme="${base_url#*://}"
  local host_port="${without_scheme%%/*}"
  printf '%s' "${host_port%%:*}"
}

write_summary() {
  local profile="$1"
  local provider_kind="$2"
  local model="$3"
  local base_url="$4"
  local api_key_env="$5"
  local status="$6"
  local trend_path="${7:-}"
  local output_dir
  output_dir="$(matrix_dir)"
  mkdir -p "${output_dir}"

  printf '{"profile":"%s","provider_kind":"%s","model":"%s","base_url_host":"%s","api_key_env":"%s","status":"%s","trend_path":"%s"}\n' \
    "$(json_escape "${profile}")" \
    "$(json_escape "${provider_kind}")" \
    "$(json_escape "${model}")" \
    "$(json_escape "$(base_url_host "${base_url}")")" \
    "$(json_escape "${api_key_env}")" \
    "$(json_escape "${status}")" \
    "$(json_escape "${trend_path}")" \
    >"${output_dir}/${profile}.json"
}

is_profile() {
  local requested="$1"
  local profile
  for profile in "${profiles[@]}"; do
    [[ "${profile}" == "${requested}" ]] && return 0
  done
  return 1
}

list_profiles() {
  local profile
  for profile in "${profiles[@]}"; do
    printf '%s\t%s\n' "${profile}" "$(provider_kind_for_profile "${profile}")"
  done
}

profile_env_value() {
  local profile="$1"
  local suffix="$2"
  local prefix
  prefix="$(profile_prefix "${profile}")"
  local name="${prefix}_${suffix}"
  printf '%s' "${!name:-}"
}

run_profile() {
  local profile="$1"
  if ! is_profile "${profile}"; then
    echo "unknown real provider profile: ${profile}" >&2
    return 2
  fi

  local provider_kind base_url model api_key api_key_env prefix
  provider_kind="$(provider_kind_for_profile "${profile}")"
  prefix="$(profile_prefix "${profile}")"
  api_key_env="${prefix}_API_KEY"
  base_url="$(profile_env_value "${profile}" BASE_URL)"
  model="$(profile_env_value "${profile}" MODEL)"
  api_key="$(profile_env_value "${profile}" API_KEY)"

  if [[ -z "${base_url}" || -z "${model}" || -z "${api_key}" ]]; then
    echo "SKIP ${profile}: missing env ${prefix}_BASE_URL, ${prefix}_MODEL, or ${prefix}_API_KEY"
    write_summary "${profile}" "${provider_kind}" "${model}" "${base_url}" "${api_key_env}" "skipped"
    return 0
  fi

  local trend_dir trend_path
  trend_dir="$(matrix_dir)/trends/${profile}"
  trend_path="trends/${profile}/real-provider-long-flow-trend.json"
  mkdir -p "${trend_dir}"

  set +e
  (
    pushd frontend >/dev/null
    NOVELFORGE_REAL_PROVIDER_E2E=1 \
      NOVELFORGE_REAL_PROVIDER_KIND="${provider_kind}" \
      NOVELFORGE_REAL_PROVIDER_BASE_URL="${base_url}" \
      NOVELFORGE_REAL_PROVIDER_MODEL="${model}" \
      NOVELFORGE_REAL_PROVIDER_API_KEY="${api_key}" \
      NOVELFORGE_REAL_PROVIDER_TREND_DIR="${trend_dir}" \
      npm run e2e -- real-provider.spec.ts
    popd >/dev/null
  )
  local status=$?
  set -e

  if [[ "${status}" -eq 0 ]]; then
    write_summary "${profile}" "${provider_kind}" "${model}" "${base_url}" "${api_key_env}" "passed" "${trend_path}"
  else
    write_summary "${profile}" "${provider_kind}" "${model}" "${base_url}" "${api_key_env}" "failed" "${trend_path}"
  fi

  return "${status}"
}

run_legacy() {
  local required=(
    NOVELFORGE_REAL_PROVIDER_E2E
    NOVELFORGE_REAL_PROVIDER_BASE_URL
    NOVELFORGE_REAL_PROVIDER_MODEL
    NOVELFORGE_REAL_PROVIDER_API_KEY
  )

  local name
  for name in "${required[@]}"; do
    if [[ -z "${!name:-}" ]]; then
      echo "missing required env: ${name}" >&2
      return 2
    fi
  done

  (
    pushd frontend >/dev/null
    NOVELFORGE_REAL_PROVIDER_E2E=1 \
      NOVELFORGE_REAL_PROVIDER_KIND="${NOVELFORGE_REAL_PROVIDER_KIND:-openai_compatible}" \
      NOVELFORGE_REAL_PROVIDER_TREND_DIR="$(matrix_dir)/trends/legacy" \
      npm run e2e -- real-provider.spec.ts
    popd >/dev/null
  )
}

usage() {
  cat <<'USAGE'
Usage:
  scripts/verify-real-provider.sh --list
  scripts/verify-real-provider.sh --profile <name>
  scripts/verify-real-provider.sh --all-configured

Profile env pattern:
  NOVELFORGE_REAL_PROVIDER_<PROFILE>_BASE_URL
  NOVELFORGE_REAL_PROVIDER_<PROFILE>_MODEL
  NOVELFORGE_REAL_PROVIDER_<PROFILE>_API_KEY

Legacy no-arg env is still supported:
  NOVELFORGE_REAL_PROVIDER_E2E
  NOVELFORGE_REAL_PROVIDER_BASE_URL
  NOVELFORGE_REAL_PROVIDER_MODEL
  NOVELFORGE_REAL_PROVIDER_API_KEY

Configured profile runs write redacted summaries and
trends/<profile>/real-provider-long-flow-trend.json under
NOVELFORGE_REAL_PROVIDER_MATRIX_DIR, defaulting to .novelforge/real-provider-matrix.
USAGE
}

main() {
  case "${1:-}" in
    --list)
      list_profiles
      ;;
    --profile)
      if [[ -z "${2:-}" ]]; then
        echo "--profile requires a profile name" >&2
        return 2
      fi
      run_profile "$2"
      ;;
    --all-configured)
      local profile failed=0
      for profile in "${profiles[@]}"; do
        if ! run_profile "${profile}"; then
          failed=1
        fi
      done
      return "${failed}"
      ;;
    -h|--help)
      usage
      ;;
    "")
      run_legacy
      ;;
    *)
      usage >&2
      return 2
      ;;
  esac
}

main "$@"
