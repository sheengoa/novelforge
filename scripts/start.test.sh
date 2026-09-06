#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-start-test.XXXXXX")"
start_pid=""
cleanup() {
  if [[ -n "${start_pid}" ]] && kill -0 "${start_pid}" 2>/dev/null; then
    kill -TERM "${start_pid}" 2>/dev/null || true
    wait "${start_pid}" 2>/dev/null || true
  fi
  rm -rf "${tmp_root}"
}
trap cleanup EXIT

mkdir -p "${tmp_root}/bin" "${tmp_root}/nested"
cp "${repo_root}/start.sh" "${repo_root}/.env.example" "${tmp_root}/"
cat > "${tmp_root}/bin/novelforge-server" <<'SERVER'
#!/usr/bin/env bash
mkdir -p .novelforge
touch .novelforge/server-ready
trap 'exit 0' INT TERM
while :; do sleep 1; done
SERVER
cat > "${tmp_root}/bin/novelforge-cli" <<'CLI'
#!/usr/bin/env bash
set -euo pipefail
printf 'cwd=%s\n' "$PWD"
printf 'env=%s\n' "${NOVELFORGE_ENV:-}"
printf 'database=%s\n' "${NOVELFORGE_DATABASE_URL:-}"
CLI
cat > "${tmp_root}/bin/curl" <<'CURL'
#!/usr/bin/env bash
case "$*" in
  *"/api/health"*)
    # 模拟真实服务：仅在 fake server 启动后健康检查才通过。
    if [[ -f ".novelforge/server-ready" ]]; then exit 0; fi
    exit 1 ;;
  *) exit 1 ;;
esac
CURL
cat > "${tmp_root}/bin/xdg-open" <<'OPEN'
#!/usr/bin/env bash
exit 0
OPEN
chmod +x "${tmp_root}/start.sh" "${tmp_root}/bin/novelforge-server" "${tmp_root}/bin/novelforge-cli" "${tmp_root}/bin/curl" "${tmp_root}/bin/xdg-open"

(cd "${tmp_root}/nested" && "${tmp_root}/start.sh" doctor > "${tmp_root}/doctor.log")

test -d "${tmp_root}/.novelforge"
test -f "${tmp_root}/.env"
token="$(awk -F= '$1 == "NOVELFORGE_SESSION_TOKEN" { print $2; exit }' "${tmp_root}/.env")"
test -n "${token}"
test "${token}" != "local-dev-token"
grep -q "cwd=${tmp_root}" "${tmp_root}/doctor.log"
grep -q "env=production" "${tmp_root}/doctor.log"
grep -q "database=sqlite:.novelforge/novelforge.sqlite" "${tmp_root}/doctor.log"

# 使用独立端口，避免本机已有监听干扰 start.sh 的端口预检。
test_bind_addr="127.0.0.1:39231"
PATH="${tmp_root}/bin:${PATH}" NOVELFORGE_BIND_ADDR="${test_bind_addr}" \
  bash -c 'cd "$1" && exec "$2"' _ "${tmp_root}/nested" "${tmp_root}/start.sh" > "${tmp_root}/start.log" 2>&1 &
start_pid=$!
for _ in {1..20}; do
  if grep -q "NovelForge 已启动" "${tmp_root}/start.log" 2>/dev/null; then
    break
  fi
  sleep 0.1
done
grep -q "NovelForge 已启动" "${tmp_root}/start.log"
test -f "${tmp_root}/.novelforge/novelforge-server.pid"
test -f "${tmp_root}/.novelforge/logs/server.log"
kill -TERM "${start_pid}"
for _ in {1..30}; do
  kill -0 "${start_pid}" 2>/dev/null || break
  sleep 0.1
done
wait "${start_pid}" || true
test ! -f "${tmp_root}/.novelforge/novelforge-server.pid"
