#!/usr/bin/env bash
set -euo pipefail

package_root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${package_root}"

env_file="${package_root}/.env"
pid_file="${package_root}/.novelforge/novelforge-server.pid"
server_bin="${package_root}/bin/novelforge-server"
cli_bin="${package_root}/bin/novelforge-cli"

usage() {
  cat <<'USAGE'
用法: ./start.sh [start|stop|doctor|backup:<目录>|restore:<目录>]

默认命令为 start。发布包会自动创建 .env、SQLite 数据目录和随机 session token。
USAGE
}

generate_token() {
  if command -v openssl >/dev/null 2>&1; then
    openssl rand -hex 32
  else
    od -An -N32 -tx1 /dev/urandom | tr -d ' \n'
  fi
}

replace_env_value() {
  local key="$1"
  local value="$2"
  local tmp_file="${env_file}.tmp"
  awk -v key="${key}" -v value="${value}" '
    BEGIN { replaced = 0 }
    $0 ~ "^" key "=" {
      print key "=" value
      replaced = 1
      next
    }
    { print }
    END {
      if (!replaced) print key "=" value
    }
  ' "${env_file}" > "${tmp_file}"
  mv "${tmp_file}" "${env_file}"
}

prepare_env() {
  mkdir -p "${package_root}/.novelforge"
  if [[ ! -f "${env_file}" ]]; then
    if [[ -f "${package_root}/.env.example" ]]; then
      cp "${package_root}/.env.example" "${env_file}"
    else
      : > "${env_file}"
    fi
  fi

  local configured_token
  configured_token="$(awk -F= '$1 == "NOVELFORGE_SESSION_TOKEN" { print substr($0, index($0, "=") + 1); exit }' "${env_file}")"
  if [[ -z "${configured_token}" || "${configured_token}" == "local-dev-token" ]]; then
    replace_env_value "NOVELFORGE_SESSION_TOKEN" "$(generate_token)"
  fi
  chmod 600 "${env_file}" 2>/dev/null || true

  set -a
  # shellcheck disable=SC1090
  . "${env_file}"
  set +a

  export NOVELFORGE_ENV="production"
  export NOVELFORGE_DATABASE_URL="${NOVELFORGE_DATABASE_URL:-sqlite:.novelforge/novelforge.sqlite}"
  export NOVELFORGE_BIND_ADDR="${NOVELFORGE_BIND_ADDR:-127.0.0.1:3000}"
  export NOVELFORGE_STATIC_DIR="${NOVELFORGE_STATIC_DIR:-frontend/dist}"
}

resolve_binaries() {
  if [[ ! -x "${server_bin}" ]]; then
    server_bin="${package_root}/target/release/novelforge-server"
    cli_bin="${package_root}/target/release/novelforge-cli"
  fi
  if [[ ! -x "${server_bin}" ]]; then
    echo "未找到 novelforge-server，请使用正式发布包，或先执行 cargo build --release --workspace。" >&2
    exit 1
  fi
}

stop_server() {
  if [[ ! -f "${pid_file}" ]]; then
    echo "NovelForge 未在此目录运行。"
    return 0
  fi
  local pid
  pid="$(cat "${pid_file}")"
  if kill -0 "${pid}" 2>/dev/null; then
    kill -TERM "${pid}"
    for _ in {1..30}; do
      kill -0 "${pid}" 2>/dev/null || break
      sleep 0.2
    done
    if kill -0 "${pid}" 2>/dev/null; then
      kill -KILL "${pid}"
    fi
  fi
  rm -f "${pid_file}"
  echo "NovelForge 已停止。"
}

open_browser() {
  local url="http://${NOVELFORGE_BIND_ADDR}"
  case "$(uname -s)" in
    Darwin) open "${url}" >/dev/null 2>&1 || true ;;
    Linux) xdg-open "${url}" >/dev/null 2>&1 || true ;;
  esac
}

wait_for_health() {
  local url="http://${NOVELFORGE_BIND_ADDR}/api/health"
  for _ in {1..60}; do
    if command -v curl >/dev/null 2>&1 && curl --fail --silent --show-error "${url}" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.5
  done
  echo "NovelForge 启动超时，最近的服务日志如下：" >&2
  return 1
}

start_server() {
  prepare_env
  resolve_binaries
  if [[ -f "${pid_file}" ]] && kill -0 "$(cat "${pid_file}")" 2>/dev/null; then
    echo "NovelForge 已在运行: http://${NOVELFORGE_BIND_ADDR}"
    open_browser
    return 0
  fi

  "${server_bin}" &
  local server_pid=$!
  echo "${server_pid}" > "${pid_file}"
  cleanup() {
    trap - INT TERM EXIT
    if kill -0 "${server_pid}" 2>/dev/null; then
      kill -TERM "${server_pid}" 2>/dev/null || true
      wait "${server_pid}" 2>/dev/null || true
    fi
    rm -f "${pid_file}"
  }
  trap cleanup INT TERM EXIT

  if ! wait_for_health; then
    cleanup
    exit 1
  fi
  echo "NovelForge 已启动: http://${NOVELFORGE_BIND_ADDR}"
  open_browser
  wait "${server_pid}"
}

command_name="${1:-start}"
case "${command_name}" in
  start) start_server ;;
  stop) stop_server ;;
  doctor|backup:*|restore:*)
    prepare_env
    resolve_binaries
    exec "${cli_bin}" "${command_name}"
    ;;
  -h|--help|help) usage ;;
  *) echo "未知命令: ${command_name}" >&2; usage >&2; exit 2 ;;
esac
