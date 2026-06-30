#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_root="$(mktemp -d "${TMPDIR:-/tmp}/novelforge-manuscript-quality-test.XXXXXX")"
trap 'rm -rf "${tmp_root}"' EXIT

valid="${tmp_root}/valid.md"
repeated="${tmp_root}/repeated.md"
english="${tmp_root}/english.md"
long_paragraph="${tmp_root}/long-paragraph.md"
short_chapter="${tmp_root}/short-chapter.md"

cat >"${valid}" <<'EOF_VALID'
# 测试稿

## 第 1 章

青石街尽头亮起第一盏灯，少年把断剑藏进旧布袋里。

他没有急着进门，只听见院内有人低声提起昨夜的火。

## 第 2 章

藏经阁里有陈纸气，老人把冷茶推到他面前。

无字剑经没有字，只有一道细得像裂缝的剑痕。

## 第 3 章

晨钟响起时，沈秋已经等在演武场边。

这一次林辰没有拔剑，只把昨夜记下的剑痕落在脚步里。
EOF_VALID

cat >"${repeated}" <<'EOF_REPEATED'
# 重复稿

## 第 1 章

夜雨落在山门前，少年背着断剑登上石阶。

他压住丹田里的火种，听见台下有人嘲笑。

## 第 2 章

夜雨落在山门前，少年背着断剑登上石阶。

他压住丹田里的火种，听见台下有人嘲笑。

## 第 3 章

夜雨落在山门前，少年背着断剑登上石阶。

他压住丹田里的火种，听见台下有人嘲笑。
EOF_REPEATED

cat >"${english}" <<'EOF_ENGLISH'
# 英文残留

## 第 1 章

林辰站在藏经阁前。

This line should never remain in a Chinese manuscript draft.
EOF_ENGLISH

cat >"${long_paragraph}" <<'EOF_LONG'
# 超长段落

## 第 1 章

林辰站在山门前，雨水落在断剑上，寒意从剑柄一路漫进掌心，他想起父亲临终前的话，想起祠堂里的灰，想起沈秋在长老席下露出的笑，也想起那枚玄铁令烫得像一粒埋在骨头里的火，于是他没有后退，只把所有声音都压进喉咙深处，等着铜铃响起后的第一步，等着所有人都以为他会跪下的那一刻；远处钟声迟迟没有落下，长老席上却先传来杯盏轻响，像有人已经替他判好了输赢，而他偏要把这一步走得又慢又稳。
EOF_LONG

cat >"${short_chapter}" <<'EOF_SHORT'
# 短章

## 第 1 章

这一章太短，不符合七千到一万字的硬性要求。
EOF_SHORT

assert_fails_with() {
  local expected="$1"
  shift
  local output
  if output="$("$@" 2>&1)"; then
    echo "expected command to fail: $*" >&2
    echo "${output}" >&2
    exit 1
  fi
  if [[ "${output}" != *"${expected}"* ]]; then
    echo "expected failure output to contain: ${expected}" >&2
    echo "actual output:" >&2
    echo "${output}" >&2
    exit 1
  fi
}

bash "${repo_root}/scripts/check-manuscript-quality.sh" "${valid}" \
  --expected-chapters 3 --min-chars 1 --max-chars 1000
assert_fails_with "chapter_similarity_too_high" \
  bash "${repo_root}/scripts/check-manuscript-quality.sh" "${repeated}" \
    --expected-chapters 3 --min-chars 1 --max-chars 1000
assert_fails_with "english_sequences" \
  bash "${repo_root}/scripts/check-manuscript-quality.sh" "${english}" \
    --expected-chapters 1 --min-chars 1 --max-chars 1000
assert_fails_with "long_paragraphs" \
  bash "${repo_root}/scripts/check-manuscript-quality.sh" "${long_paragraph}" \
    --expected-chapters 1 --min-chars 1 --max-chars 1000
assert_fails_with "chapter_length_out_of_range" \
  bash "${repo_root}/scripts/check-manuscript-quality.sh" "${short_chapter}" --expected-chapters 1
