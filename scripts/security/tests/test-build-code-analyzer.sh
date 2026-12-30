#!/usr/bin/env bash
# Regression tests for build-code-analyzer.sh. Uses throwaway checkouts and a fake toolchain only.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
sandbox="$(mktemp -d)"
trap 'rm -rf "${sandbox:?}"' EXIT

passed=0
failed=0
ok() { # <description> <command...>
  local description="$1"
  shift
  if "$@"; then passed=$((passed + 1)); else
    failed=$((failed + 1))
    echo "FAIL: $description" >&2
  fi
}
same() { [[ "$1" == "$2" ]]; }

# The fake cargo counts builds and writes a binary that contains the current source.
mkdir -p "$sandbox/bin" "$sandbox/home"
cat >"$sandbox/bin/cargo" <<'FAKE'
#!/usr/bin/env bash
[[ "$1" == -V ]] && { echo "cargo 1.0.0"; exit 0; }
echo build >>"$BUILD_LOG"
[[ "${FAKE_FAIL:-0}" == 1 ]] && exit 101
profile=debug
while [[ $# -gt 0 ]]; do
  case "$1" in
    --target-dir) target="$2"; shift ;;
    --release) profile=release ;;
    --profile) profile="$2"; shift ;;
  esac
  shift
done
mkdir -p "$target/$profile"
cat "$target/../crates/a/src/lib.rs" >"$target/$profile/fdai-code-analyzer"
chmod 755 "$target/$profile/fdai-code-analyzer"
[[ -n "${FAKE_EDIT:-}" ]] && echo "// edited" >>"$target/../crates/a/src/lib.rs"
exit 0
FAKE
# shellcheck disable=SC2016
printf '#!/bin/sh\necho "rustc ${FAKE_RUSTC:-1.0.0}"\n' >"$sandbox/bin/rustc"
chmod +x "$sandbox/bin/"*
export PATH="$sandbox/bin:$PATH" HOME="$sandbox/home" BUILD_LOG="$sandbox/builds"
export FDAI_ANALYZER_CACHE_DIR="$sandbox/cache"
unset CARGO_FLAGS CARGO_HOME RUSTFLAGS FDAI_ANALYZER_CACHE_KEEP
: >"$BUILD_LOG"

checkout() { # <name>
  mkdir -p "$sandbox/$1/scripts/security" "$sandbox/$1/tools/fdai-code-analyzer/crates/a/src"
  cp "$repo_root/scripts/security/build-code-analyzer.sh" "$sandbox/$1/scripts/security/"
  (cd "$sandbox/$1/tools/fdai-code-analyzer" && touch Cargo.toml Cargo.lock README.md && echo "// one" >crates/a/src/lib.rs)
}
run() { # <checkout> [args...]
  local name="$1"
  shift
  bash "$sandbox/$name/scripts/security/build-code-analyzer.sh" "$@" 2>>"$sandbox/log"
}
builds() { wc -l <"$BUILD_LOG" | tr -d ' '; }
source_of() { echo "$sandbox/$1/tools/fdai-code-analyzer/crates/a/src/lib.rs"; }
binary_of() { echo "$sandbox/$1/tools/fdai-code-analyzer/target/release/fdai-code-analyzer"; }
current() { cmp -s "$(source_of "$1")" "$(binary_of "$1")"; }

checkout one
checkout two

run one
ok "first run builds" same "$(builds)" 1
run one
ok "unchanged rerun does not build" same "$(builds)" 1
path="$(run two --print-path)"
ok "another checkout with the same source does not build" same "$(builds)" 1
ok "--print-path prints only the path" same "$path" "$(binary_of two)"
ok "the reused binary is executable" test -x "$path"
echo doc >>"$sandbox/two/tools/fdai-code-analyzer/README.md"
CARGO_FLAGS="--locked --offline" run two
ok "documentation and --offline do not cause a build" same "$(builds)" 1

echo "// two" >"$(source_of two)"
run two
ok "a source change builds" same "$(builds)" 2
ok "the binary matches the changed source" current two
echo "// one" >"$(source_of two)"
run two
ok "reverting the source reuses the earlier build" same "$(builds)" 2
ok "the binary matches the reverted source" current two

touch "$sandbox/one/tools/fdai-code-analyzer/crates/a/src/new.rs"
run one
ok "a new source file builds" same "$(builds)" 3
rm "$sandbox/one/tools/fdai-code-analyzer/crates/a/src/new.rs"
FAKE_RUSTC=2.0.0 run one
ok "a new toolchain builds" same "$(builds)" 4
RUSTFLAGS=-Copt-level=1 run one
ok "different compiler flags build" same "$(builds)" 5
run one --features minimal
ok "different features build" same "$(builds)" 6
run one --profile debug
ok "a different profile builds" same "$(builds)" 7
run one --force
ok "--force builds" same "$(builds)" 8

echo garbage >"$(binary_of one)"
run one
ok "a wrong local binary is replaced without a build" same "$(builds)" 8
ok "the replaced binary matches the source" current one
for cached in "$FDAI_ANALYZER_CACHE_DIR"/*/fdai-code-analyzer; do echo garbage >"$cached"; done
run one
ok "a damaged cache entry is rebuilt" same "$(builds)" 9
ok "the rebuilt binary matches the source" current one

echo "// broken" >"$(source_of one)"
FAKE_FAIL=1 run one
ok "a failed build fails the script" test $? -ne 0
run one
ok "a failed build is not cached" same "$(builds)" 11
echo "// racing" >"$(source_of one)"
FAKE_EDIT=1 run one
echo "// racing" >"$(source_of one)"
run one
ok "a build whose source changed midway is not cached" same "$(builds)" 13

mkdir "$FDAI_ANALYZER_CACHE_DIR/unrelated"
echo "// last" >"$(source_of one)"
FDAI_ANALYZER_CACHE_KEEP=2 run one
ok "old entries are pruned" same "$(find "$FDAI_ANALYZER_CACHE_DIR" -name sha256 | wc -l | tr -d ' ')" 2
ok "unrelated files in the cache directory are kept" test -d "$FDAI_ANALYZER_CACHE_DIR/unrelated"
before="$(builds)"
run one
ok "the newest entry survives pruning" same "$(builds)" "$before"

touch "$sandbox/file"
FDAI_ANALYZER_CACHE_DIR="$sandbox/file/x" run one
ok "an unusable cache directory does not fail the build" test $? -eq 0

echo "build-code-analyzer: $passed passed, $failed failed"
[[ "$failed" == 0 ]]
