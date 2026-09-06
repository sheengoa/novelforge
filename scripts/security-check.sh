#!/usr/bin/env bash
set -euo pipefail

if ! command -v cargo-audit >/dev/null 2>&1; then
  echo "missing cargo-audit; install with: cargo install cargo-audit --locked" >&2
  exit 2
fi

if ! command -v rg >/dev/null 2>&1; then
  echo "missing rg (ripgrep); install with a system package manager, e.g. apt install ripgrep" >&2
  exit 2
fi

# RUSTSEC-2023-0071 is reported through sqlx's optional MySQL dependency graph in Cargo.lock.
# NovelForge builds sqlx with default-features=false and only the sqlite feature enabled.
audit_args=(--ignore RUSTSEC-2023-0071)
if [[ -d "${CARGO_HOME:-${HOME}/.cargo}/advisory-db" ]]; then
  audit_args+=(--no-fetch --stale)
fi
cargo audit "${audit_args[@]}"

# 密钥扫描：--no-ignore --hidden 覆盖被 gitignore 的文件，同时显式排除
# 依赖/构建产物、版本库内部目录、本地运行时目录（.novelforge*）与本脚本自身。
# .env 是本机运行时配置（含启动时生成的真实 token），属于密钥的合法存放位置，不参与扫描；
# .env.example 仍会被扫描，其占位默认值（local-dev-token、空 API key）不会命中下列模式。
rg_exclude_args=(
  --no-ignore
  --hidden
  -g '!node_modules/**'
  -g '!target/**'
  -g '!**/dist/**'
  -g '!.git/**'
  -g '!.novelforge*/**'
  -g '!.env'
  -g '!docs/**'
  -g '!frontend/playwright-report/**'
  -g '!frontend/test-results/**'
  -g '!scripts/security-check.sh'
)

# NOVELFORGE_SESSION_TOKEN=非默认值：值要求 16 位以上的令牌字符，
# 排除文档占位符（如 <change-this-token>）与代码中对变量名的引用；
# local-dev-token 是 .env.example 的占位默认值，另在结果中单独豁免。
session_token_hits="$(rg -n -e 'NOVELFORGE_SESSION_TOKEN=[A-Za-z0-9+/=_-]{16,}' "${rg_exclude_args[@]}" . || true)"
if [[ -n "${session_token_hits}" ]]; then
  session_token_hits="$(
    printf '%s\n' "${session_token_hits}" \
      | grep -v 'NOVELFORGE_SESSION_TOKEN=local-dev-token' || true
  )"
fi

secret_hits="$(rg -n \
  -e 'OPENAI_API_KEY=.+' \
  -e 'OPENAI_COMPATIBLE_API_KEY=.+' \
  -e 'BEGIN (RSA|OPENSSH|PRIVATE) KEY' \
  -e '\bsk-[A-Za-z0-9_-]{20,}' \
  "${rg_exclude_args[@]}" . || true)"

all_hits="${secret_hits}"
if [[ -n "${session_token_hits}" ]]; then
  all_hits="${all_hits}${all_hits:+$'\n'}${session_token_hits}"
fi

if [[ -n "${all_hits}" ]]; then
  echo "secret-like material found in tracked source paths" >&2
  printf '%s\n' "${all_hits}" >&2
  exit 1
fi
