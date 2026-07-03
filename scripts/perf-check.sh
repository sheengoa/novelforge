#!/usr/bin/env bash
set -euo pipefail

pushd frontend >/dev/null
started_at="$(date +%s)"
CI=1 npm run e2e -- workbench.spec.ts accessibility.spec.ts performance.spec.ts
ended_at="$(date +%s)"
duration=$((ended_at - started_at))
if [[ "${duration}" -gt 120 ]]; then
  echo "Playwright performance suite exceeded 120 seconds: ${duration}s" >&2
  exit 1
fi
popd >/dev/null
