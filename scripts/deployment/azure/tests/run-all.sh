#!/usr/bin/env bash
# Single entry point for the Azure deployment script regression suites (mocked; no live Azure).
# Runs every tests/test-*.sh in its own bash process and exits non-zero if any suite fails.
#   scripts/deployment/azure/tests/run-all.sh [--verbose] [suite-name-filter]
set -uo pipefail

TESTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
VERBOSE=0
FILTER=""
for arg in "$@"; do
  case "$arg" in
    -v|--verbose) VERBOSE=1 ;;
    *) FILTER="$arg" ;;
  esac
done

if ! command -v shellcheck >/dev/null 2>&1; then
  echo "[run-all] NOTE: shellcheck not installed; running bash -n syntax checks only."
fi
syntax_fail=0
for f in "$TESTS_DIR"/../*.sh "$TESTS_DIR"/../lib/*.sh "$TESTS_DIR"/*.sh; do
  [[ -f "$f" ]] || continue
  bash -n "$f" || { echo "[run-all] SYNTAX FAIL: $f" >&2; syntax_fail=1; }
done

passed=()
failed=()
for suite in "$TESTS_DIR"/test-*.sh; do
  [[ -f "$suite" ]] || continue
  name="$(basename "$suite")"
  [[ -n "$FILTER" && "$name" != *"$FILTER"* ]] && continue
  log="$(mktemp)"
  start=$SECONDS
  if bash "$suite" >"$log" 2>&1; then
    passed+=("$name")
    echo "[run-all] PASS ${name} ($((SECONDS - start))s)"
    [[ "$VERBOSE" -eq 1 ]] && cat "$log"
  else
    rc=$?
    failed+=("$name")
    echo "[run-all] FAIL ${name} (rc=${rc}, $((SECONDS - start))s); last 40 lines:" >&2
    tail -n 40 "$log" >&2
  fi
  rm -f "$log"
done

echo "[run-all] ${#passed[@]} passed, ${#failed[@]} failed."
if [[ "${#failed[@]}" -gt 0 || "$syntax_fail" -ne 0 ]]; then
  exit 1
fi
