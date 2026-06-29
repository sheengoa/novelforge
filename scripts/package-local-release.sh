#!/usr/bin/env bash
set -euo pipefail

if [[ "${NOVELFORGE_SKIP_RELEASE_VERIFY:-0}" != "1" ]]; then
  ./scripts/verify.sh
fi
npm --prefix frontend run build
cargo build --release --workspace

timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
release_root=".novelforge-release"
release_dir="${release_root}/${timestamp}"
release_notes="${release_dir}/RELEASE-NOTES.md"
commit_hash="$(git rev-parse HEAD)"
build_time_utc="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
rust_version="$(rustc --version)"
node_version="$(node --version)"

rm -rf "${release_dir}"
mkdir -p "${release_dir}/bin" "${release_dir}/frontend"

cp target/release/novelforge-server "${release_dir}/bin/"
cp target/release/novelforge-cli "${release_dir}/bin/"
cp README.md .env.example "${release_dir}/"
cp -R frontend/dist "${release_dir}/frontend/"

./scripts/generate-release-notes.sh HEAD~20 HEAD > "${release_notes}"

cat > "${release_dir}/run-production.sh" <<'SCRIPT'
#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${NOVELFORGE_SESSION_TOKEN:-}" || "${NOVELFORGE_SESSION_TOKEN}" == "local-dev-token" ]]; then
  echo "Set NOVELFORGE_SESSION_TOKEN to a non-default random token before production start." >&2
  exit 1
fi

export NOVELFORGE_ENV="${NOVELFORGE_ENV:-production}"
export NOVELFORGE_DATABASE_URL="${NOVELFORGE_DATABASE_URL:-sqlite:.novelforge/novelforge.sqlite}"
export NOVELFORGE_STATIC_DIR="${NOVELFORGE_STATIC_DIR:-frontend/dist}"

exec "$(dirname "$0")/bin/novelforge-server"
SCRIPT

cat > "${release_dir}/LOCAL-RELEASE.md" <<'MARKDOWN'
# NovelForge Local Release

## Start

```bash
NOVELFORGE_SESSION_TOKEN=<change-this-token> ./run-production.sh
```

## Backup Before Upgrade

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  ./bin/novelforge-cli backup:.novelforge/backups/pre-upgrade
```

## Restore Rehearsal

```bash
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  ./bin/novelforge-cli restore:.novelforge/backups/pre-upgrade
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  ./bin/novelforge-cli doctor
```

## Rollback

Stop the server, unpack the previous release package, restore the last verified backup, run `doctor`, then start the previous release with the previous environment.
MARKDOWN

chmod +x "${release_dir}/run-production.sh"

frontend_asset_hash="$(
  find "${release_dir}/frontend/dist" -type f | sort | xargs sha256sum | sha256sum | awk '{print $1}'
)"

cat > "${release_dir}/RELEASE-MANIFEST.json" <<MANIFEST
{
  "schema_version": 1,
  "created_at": "${timestamp}",
  "build_time_utc": "${build_time_utc}",
  "commit_hash": "${commit_hash}",
  "rust_version": "${rust_version}",
  "node_version": "${node_version}",
  "frontend_asset_hash": "${frontend_asset_hash}",
  "release_directory": "${release_dir}",
  "release_tarball": "${release_root}/${timestamp}.tar.gz"
}
MANIFEST

release_tarball="${release_root}/${timestamp}.tar.gz"
release_checksum="${release_tarball}.sha256"

tar -C "${release_root}" -czf "${release_tarball}" "${timestamp}"
sha256sum "${release_tarball}" > "${release_checksum}"

required_paths=(
  "${release_dir}/bin/novelforge-server"
  "${release_dir}/bin/novelforge-cli"
  "${release_dir}/frontend/dist/index.html"
  "${release_dir}/run-production.sh"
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

printf 'Release archive ready: %s\n' "${release_tarball}"
printf 'Release checksum ready: %s\n' "${release_checksum}"

printf 'Release package ready: %s\n' "${release_dir}"
