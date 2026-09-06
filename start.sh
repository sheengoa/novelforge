#!/usr/bin/env bash
set -euo pipefail

package_root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${package_root}"

env_file="${package_root}/.env"
pid_file="${package_root}/.novelforge/novelforge-server.pid"
server_log_dir="${package_root}/.novelforge/logs"
server_log="${server_log_dir}/server.log"
server_bin="${package_root}/bin/novelforge-server"
cli_bin="${package_root}/bin/novelforge-cli"

usage() {
  cat <<'USAGE'
用法: ./start.sh [start|stop|doctor|backup:<目录>|restore:<目录>]

默认命令为 start。发布包会自动创建 .env、SQLite 数据目录和随机 session token。

start 运行方式说明:
  - 默认前台运行：脚本启动服务后会持续等待进程，请保持终端窗口开启，
    Ctrl+C 或关闭窗口会停止服务。
  - 设置 NOVELFORGE_DETACH=1 时以 setsid/nohup 脱离终端后台运行，
    健康检查通过后脚本即退出，停止服务请执行 ./start.sh stop。
  - 服务日志始终写入 .novelforge/logs/server.log（启动前超过 10MB
    自动轮转为 server.log.1）。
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

env_var_is_set() {
  local key="$1"
  # ${!key+x} 在变量已定义（即使值为空）时展开为 x，与 dotenvy 的"存在即不覆盖"一致。
  [[ "${!key+x}" == "x" ]]
}

# 展开双引号值中的转义序列（与 dotenvy 一致：\n、\r、\t、\"、\\），逐字符左到右处理。
unescape_double_quoted() {
  local input="$1"
  local output=""
  local index=0
  local length=${#input}
  local ch next
  while (( index < length )); do
    ch="${input:index:1}"
    if [[ "${ch}" == "\\" ]] && (( index + 1 < length )); then
      next="${input:index+1:1}"
      case "${next}" in
        n) output+=$'\n' ;;
        r) output+=$'\r' ;;
        t) output+=$'\t' ;;
        '"') output+='"' ;;
        \\) output+="\\" ;;
        *) output+="${ch}${next}" ;;
      esac
      index=$((index + 2))
    else
      output+="${ch}"
      index=$((index + 1))
    fi
  done
  printf '%s' "${output}"
}

# SEC-07：逐行解析 .env（KEY=VALUE），与 Rust 侧 dotenvy 语义对齐，
# 不再把 .env 当 shell 代码执行：
#   - 跳过空行与整行注释（# 开头）；
#   - 支持 export 前缀；
#   - 支持成对单引号（字面量）与双引号（展开 \n、\r、\t、\"、\\）；
#   - 未加引号的值支持行内注释（首个 " #" 之后的内容被丢弃）；
#   - 已存在的环境变量优先，.env 不覆盖（dotenvy 默认行为）；
#   - 已知局限：不支持 dotenvy 的跨行引号值。
parse_env_file() {
  local file="$1"
  local line key value
  while IFS= read -r line || [[ -n "${line}" ]]; do
    line="${line%$'\r'}"
    line="${line#"${line%%[![:space:]]*}"}"
    if [[ -z "${line}" || "${line}" == "#"* ]]; then
      continue
    fi
    if [[ "${line}" == "export "* ]]; then
      line="${line#"export "}"
      line="${line#"${line%%[![:space:]]*}"}"
    fi
    if [[ "${line}" != *=* ]]; then
      echo "warning: .env 中存在无法解析的行，已跳过: ${line}" >&2
      continue
    fi
    key="${line%%=*}"
    key="${key%"${key##*[![:space:]]}"}"
    if [[ ! "${key}" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
      echo "warning: .env 中存在非法变量名的行，已跳过: ${line}" >&2
      continue
    fi
    value="${line#*=}"
    if [[ "${value}" == '"'* ]]; then
      # 双引号值：取首尾引号之间的内容并展开转义，引号后的剩余内容视为注释。
      value="${value#\"}"
      value="${value%\"*}"
      value="$(unescape_double_quoted "${value}")"
    elif [[ "${value}" == "'"* ]]; then
      # 单引号值：字面量，不做转义展开。
      value="${value#\'}"
      value="${value%\'*}"
    else
      # 未加引号的值：先去掉行内注释（首个 " #" 起），再去除两端空白。
      value="${value%%[[:space:]]#*}"
      value="${value#"${value%%[![:space:]]*}"}"
      value="${value%"${value##*[![:space:]]}"}"
    fi
    if ! env_var_is_set "${key}"; then
      export "${key}=${value}"
    fi
  done < "${file}"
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

  parse_env_file "${env_file}"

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

resolve_bind_port() {
  local addr="${NOVELFORGE_BIND_ADDR:-127.0.0.1:3000}"
  local port="${addr##*:}"
  if [[ ! "${port}" =~ ^[0-9]+$ ]]; then
    port=3000
  fi
  printf '%s' "${port}"
}

# OPS-04：启动前端口预检。
# 已有进程监听且 /api/health 返回 200 → 视为本服务已在运行，提示后退出 0；
# 端口被其他进程占用（health 不合法或连接成功但非本服务）→ 明确报错退出。
preflight_port() {
  local port="$1"
  local health_url="http://127.0.0.1:${port}/api/health"
  if command -v curl >/dev/null 2>&1 && curl --fail --silent --max-time 2 "${health_url}" >/dev/null 2>&1; then
    echo "NovelForge 已在运行: http://${NOVELFORGE_BIND_ADDR}（如需重启请先执行 $0 stop）"
    exit 0
  fi
  if (exec 3<>"/dev/tcp/127.0.0.1/${port}") 2>/dev/null; then
    echo "端口 ${port} 已被其他进程占用（/api/health 无法确认是本服务），" >&2
    echo "请更换 NOVELFORGE_BIND_ADDR 或释放该端口后重试。" >&2
    exit 1
  fi
}

rotate_server_log() {
  mkdir -p "${server_log_dir}"
  if [[ ! -f "${server_log}" ]]; then
    return 0
  fi
  local size
  size="$(stat -c %s "${server_log}" 2>/dev/null || stat -f %z "${server_log}" 2>/dev/null || echo 0)"
  if (( size > 10 * 1024 * 1024 )); then
    mv -f "${server_log}" "${server_log}.1"
  fi
}

stop_server() {
  if [[ ! -f "${pid_file}" ]]; then
    echo "NovelForge 未在此目录运行。"
    return 0
  fi
  local pid
  pid="$(cat "${pid_file}")"
  if ! [[ "${pid}" =~ ^[0-9]+$ ]]; then
    echo "pid 文件内容无效（${pid_file}），请人工确认后处理。" >&2
    exit 1
  fi
  if kill -0 "${pid}" 2>/dev/null; then
    # OPS-07：kill 前核对目标进程确为 novelforge-server，避免 pid 复用误杀其他进程。
    # /proc/<pid>/comm 在 Linux 上截断为 15 字符，因此补充 ps 的完整命令行核对。
    local proc_comm proc_args
    proc_comm="$(cat "/proc/${pid}/comm" 2>/dev/null || true)"
    proc_args="$(ps -p "${pid}" -o args= 2>/dev/null || true)"
    if [[ "${proc_comm}${proc_args}" != *novelforge-server* ]]; then
      echo "pid ${pid} 不是 novelforge-server 进程（comm=${proc_comm:-unknown}），拒绝停止。" >&2
      exit 1
    fi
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
  echo "NovelForge 启动超时，${server_log} 最后 30 行日志如下：" >&2
  tail -n 30 "${server_log}" 2>/dev/null >&2 || true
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

  preflight_port "$(resolve_bind_port)"

  rotate_server_log
  local detach="${NOVELFORGE_DETACH:-0}"
  if [[ "${detach}" == "1" ]]; then
    # 脱离终端：优先 setsid，缺失时回退 nohup；stdin 接 /dev/null。
    if command -v setsid >/dev/null 2>&1; then
      setsid "${server_bin}" >>"${server_log}" 2>&1 </dev/null &
    else
      nohup "${server_bin}" >>"${server_log}" 2>&1 </dev/null &
    fi
  else
    "${server_bin}" >>"${server_log}" 2>&1 </dev/null &
  fi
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
  if [[ "${detach}" != "1" ]]; then
    echo "前台运行中：请保持本窗口开启，关闭窗口或 Ctrl+C 会停止服务。"
  fi
  open_browser
  if [[ "${detach}" == "1" ]]; then
    # 已确认健康，移除退出兜底让服务脱离本脚本继续运行。
    trap - INT TERM EXIT
    echo "NOVELFORGE_DETACH=1：服务已在后台脱离终端运行（停止: $0 stop）。"
  else
    # 前台等待：保持窗口开启是预期行为，见 usage 说明。
    wait "${server_pid}"
  fi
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
