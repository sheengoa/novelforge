#!/usr/bin/env bash
set -euo pipefail

from_ref="${1:-HEAD~20}"
to_ref="${2:-HEAD}"

git log --pretty=format:'- %s' "${from_ref}..${to_ref}"
