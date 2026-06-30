#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <manuscript.md>" >&2
  exit 2
fi

manuscript="$1"
bash scripts/check-manuscript-quality.sh "${manuscript}" \
  --expected-chapters 10 \
  --min-chars 7000 \
  --max-chars 10000
