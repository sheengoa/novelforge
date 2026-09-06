#!/usr/bin/env bash
set -euo pipefail

skip_verify="${NOVELFORGE_SKIP_RELEASE_VERIFY:-0}"
if [[ "${skip_verify}" == "1" ]]; then
  if [[ -z "${NOVELFORGE_SKIP_REASON:-}" ]]; then
    echo "NOVELFORGE_SKIP_RELEASE_VERIFY=1 requires NOVELFORGE_SKIP_REASON" >&2
    exit 1
  fi
else
  ./scripts/verify.sh
fi

timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
release_root=".novelforge-release"
release_name="${NOVELFORGE_RELEASE_NAME:-${timestamp}}"
if [[ ! "${release_name}" =~ ^[A-Za-z0-9._-]+$ ]]; then
  echo "NOVELFORGE_RELEASE_NAME only allows [A-Za-z0-9._-], got: ${release_name}" >&2
  exit 1
fi

npm --prefix frontend run build
build_target_dir="${NOVELFORGE_TARGET_DIR:-target}"
CARGO_TARGET_DIR="${build_target_dir}" cargo build --release --workspace

release_dir="${release_root}/${release_name}"
release_notes="${release_dir}/RELEASE-NOTES.md"
commit_hash="$(git rev-parse HEAD)"
build_time_utc="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
rust_version="$(rustc --version)"
node_version="$(node --version)"
release_platform="${NOVELFORGE_RELEASE_PLATFORM:-$(uname -s | tr '[:upper:]' '[:lower:]')}"
release_archive_format="${NOVELFORGE_RELEASE_ARCHIVE_FORMAT:-tar.gz}"

rm -rf "${release_dir}"
mkdir -p "${release_dir}/bin" "${release_dir}/frontend"

server_binary="${build_target_dir}/release/novelforge-server"
cli_binary="${build_target_dir}/release/novelforge-cli"
if [[ -f "${server_binary}.exe" ]]; then server_binary="${server_binary}.exe"; fi
if [[ -f "${cli_binary}.exe" ]]; then cli_binary="${cli_binary}.exe"; fi
cp "${server_binary}" "${release_dir}/bin/"
cp "${cli_binary}" "${release_dir}/bin/"
cp README.md .env.example "${release_dir}/"
cp -R frontend/dist "${release_dir}/frontend/"
cp start.sh start-windows.ps1 start-windows.bat "${release_dir}/"

# release notes 基于最近可达 tag 到 HEAD；仓库没有任何 tag 时回退为最近 20 条提交。
notes_from_ref="$(git describe --tags --abbrev=0 2>/dev/null || echo "HEAD~20")"
./scripts/generate-release-notes.sh "${notes_from_ref}" HEAD > "${release_notes}"

cat > "${release_dir}/run-production.sh" <<'SCRIPT'
#!/usr/bin/env bash
set -euo pipefail
exec "$(dirname "$0")/start.sh" "$@"
SCRIPT

cat > "${release_dir}/LOCAL-RELEASE.md" <<'MARKDOWN'
# NovelForge 本地发布包

## 启动

```bash
./start.sh
```

首次启动会在发布包目录创建 `.env`、`.novelforge/` 和随机 session token，并自动打开浏览器。
Windows 用户双击 `start-windows.bat`；也可以使用 `start-windows.bat doctor`、`start-windows.bat stop` 等命令。

## 常用命令

```bash
./start.sh doctor
./start.sh backup:.novelforge/backups/pre-upgrade
./start.sh restore:.novelforge/backups/pre-upgrade
./start.sh stop
```

## 升级前备份

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  ./bin/novelforge-cli backup:.novelforge/backups/pre-upgrade
```

## 恢复演练

```bash
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  ./bin/novelforge-cli restore:.novelforge/backups/pre-upgrade
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  ./bin/novelforge-cli doctor
```

## 回滚

Stop the server, unpack the previous release package, restore the last verified backup, run `doctor`, then start the previous release with the previous environment.
MARKDOWN

chmod +x "${release_dir}/run-production.sh"
chmod +x "${release_dir}/start.sh"

# 与 .github/workflows/release.yml 的 frontend_asset_hash 计算方式保持一致：
# while IFS= read -r 逐行读取，避免 find|xargs 对文件名中的空格/特殊字符处理不当。
frontend_asset_hash="$(
  find "${release_dir}/frontend/dist" -type f | sort | while IFS= read -r file; do
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "${file}"; else shasum -a 256 "${file}"; fi
  done | if command -v sha256sum >/dev/null 2>&1; then sha256sum; else shasum -a 256; fi | awk '{print $1}'
)"

# SKIP 开关与豁免原因一并写入 manifest，保证发布包可追溯。
skip_verify_json="false"
skip_reason_json=""
if [[ "${skip_verify}" == "1" ]]; then
  skip_verify_json="true"
  skip_reason_json="$(
    printf '%s' "${NOVELFORGE_SKIP_REASON}" \
      | tr -d '\000-\010\013\014\016-\037' \
      | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'
  )"
fi

release_archive="${release_root}/${release_name}.${release_archive_format}"
release_checksum="${release_archive}.sha256"

cat > "${release_dir}/RELEASE-MANIFEST.json" <<MANIFEST
{
  "schema_version": 1,
  "platform": "${release_platform}",
  "created_at": "${timestamp}",
  "build_time_utc": "${build_time_utc}",
  "commit_hash": "${commit_hash}",
  "rust_version": "${rust_version}",
  "node_version": "${node_version}",
  "frontend_asset_hash": "${frontend_asset_hash}",
  "skip_release_verify": ${skip_verify_json},
  "skip_release_verify_reason": "${skip_reason_json}",
  "release_directory": "${release_dir}",
  "release_archive": "${release_archive}"
}
MANIFEST

case "${release_archive_format}" in
  tar.gz)
    tar -C "${release_root}" -czf "${release_archive}" "${release_name}"
    ;;
  zip)
    if command -v zip >/dev/null 2>&1; then
      (cd "${release_root}" && zip -qr "../${release_archive}" "${release_name}")
    elif command -v 7z >/dev/null 2>&1; then
      (cd "${release_root}" && 7z a -tzip "../${release_archive}" "${release_name}" >/dev/null)
    else
      echo "zip archive requested but neither zip nor 7z is installed" >&2
      exit 1
    fi
    ;;
  *)
    echo "unsupported NOVELFORGE_RELEASE_ARCHIVE_FORMAT: ${release_archive_format}" >&2
    exit 1
    ;;
esac

if command -v sha256sum >/dev/null 2>&1; then
  (cd "$(dirname "${release_archive}")" && sha256sum "$(basename "${release_archive}")") > "${release_checksum}"
elif command -v shasum >/dev/null 2>&1; then
  (cd "$(dirname "${release_archive}")" && shasum -a 256 "$(basename "${release_archive}")") > "${release_checksum}"
else
  echo "sha256sum or shasum is required to write the release checksum" >&2
  exit 1
fi

required_paths=(
  "${release_dir}/bin/$(basename "${server_binary}")"
  "${release_dir}/bin/$(basename "${cli_binary}")"
  "${release_dir}/frontend/dist/index.html"
  "${release_dir}/run-production.sh"
  "${release_dir}/start.sh"
  "${release_dir}/start-windows.ps1"
  "${release_dir}/start-windows.bat"
  "${release_dir}/LOCAL-RELEASE.md"
  "${release_dir}/RELEASE-MANIFEST.json"
  "${release_notes}"
)

for path in "${required_paths[@]}"; do
  if [[ ! -e "${path}" ]]; then
    echo "release package missing required path: ${path}" >&2
    exit 1
  fi
done

printf 'Release archive ready: %s\n' "${release_archive}"
printf 'Release checksum ready: %s\n' "${release_checksum}"

printf 'Release package ready: %s\n' "${release_dir}"
