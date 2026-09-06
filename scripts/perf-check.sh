#!/usr/bin/env bash
set -euo pipefail

# 单项关键交互的时长断言在 frontend/e2e/performance.spec.ts 内完成；
# 这里的墙钟只是防止整套 e2e 失控挂起的兜底上限，不再承担精确的性能门禁。
pushd frontend >/dev/null
started_at="$(date +%s)"
CI=1 npm run e2e -- workbench.spec.ts accessibility.spec.ts performance.spec.ts
popd >/dev/null

ended_at="$(date +%s)"
duration=$((ended_at - started_at))
if [[ "${duration}" -gt 600 ]]; then
  echo "Playwright e2e suite exceeded the 600-second fallback budget: ${duration}s" >&2
  exit 1
fi
