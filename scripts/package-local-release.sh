#!/usr/bin/env bash
set -euo pipefail

./scripts/verify.sh
npm --prefix frontend run build
cargo build --release --workspace

timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
release_root=".novelforge-release"
release_dir="${release_root}/${timestamp}"

rm -rf "${release_dir}"
mkdir -p "${release_dir}/bin" "${release_dir}/frontend"

cp target/release/novelforge-server "${release_dir}/bin/"
cp target/release/novelforge-cli "${release_dir}/bin/"
cp README.md .env.example "${release_dir}/"
cp -R frontend/dist "${release_dir}/frontend/"

printf 'Release package ready: %s\n' "${release_dir}"
