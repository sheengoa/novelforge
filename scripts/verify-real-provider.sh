#!/usr/bin/env bash
set -euo pipefail

required=(
  NOVELFORGE_REAL_PROVIDER_E2E
  NOVELFORGE_REAL_PROVIDER_BASE_URL
  NOVELFORGE_REAL_PROVIDER_MODEL
  NOVELFORGE_REAL_PROVIDER_API_KEY
)

for name in "${required[@]}"; do
  if [[ -z "${!name:-}" ]]; then
    echo "missing required env: ${name}" >&2
    exit 2
  fi
done

pushd frontend >/dev/null
NOVELFORGE_REAL_PROVIDER_E2E=1 npm run e2e -- real-provider.spec.ts
popd >/dev/null
