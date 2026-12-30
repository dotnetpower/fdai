#!/usr/bin/env bash
# Single entry point for the Azure deployment script regression suites (mocked; no live Azure).
# Runs every tests/test-*.sh in its own bash process and exits non-zero if any suite fails.
# Suites share no files, ports, or container names, so several run at once; results print in order.
#   scripts/deployment/azure/tests/run-all.sh [--verbose] [--jobs N] [suite-name-filter]

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

TESTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
VERBOSE=0
FILTER=""
JOBS="${FDAI_TEST_JOBS:-}"
while [[ $# -gt 0 ]]; do
  case "$1" in
    -v|--verbose) VERBOSE=1 ;;
    -j|--jobs) JOBS="${2:-}"; [[ $# -gt 1 ]] && shift ;;
    *) FILTER="$1" ;;
  esac
  shift
done
if [[ -z "$JOBS" ]]; then
  JOBS="$(nproc 2>/dev/null || echo 2)"
  [[ "$JOBS" -le 6 ]] || JOBS=6
fi
if ! [[ "$JOBS" =~ ^[1-9][0-9]*$ ]]; then
  echo "[run-all] --jobs needs a positive number, got '${JOBS}'." >&2
  exit 2
fi

if ! command -v shellcheck >/dev/null 2>&1; then
  echo "[run-all] NOTE: shellcheck not installed; running bash -n syntax checks only."
fi
syntax_fail=0
for f in "$TESTS_DIR"/../*.sh "$TESTS_DIR"/../lib/*.sh "$TESTS_DIR"/*.sh; do
  [[ -f "$f" ]] || continue
  bash -n "$f" || { echo "[run-all] SYNTAX FAIL: $f" >&2; syntax_fail=1; }
done

LOG_DIR="$(mktemp -d)"
pids=()
cleanup() {
  [[ ${#pids[@]} -eq 0 ]] || kill "${pids[@]}" 2>/dev/null
  wait
  rm -rf "$LOG_DIR"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# The suites test the installer without Azure. test-plan-check.sh turns this check on for itself.
export FDAI_SKIP_PLAN_CHECK=1

names=()
for suite in "$TESTS_DIR"/test-*.sh; do
  [[ -f "$suite" ]] || continue
  name="$(basename "$suite")"
  [[ -n "$FILTER" && "$name" != *"$FILTER"* ]] && continue
  names+=("$name")
done
if [[ ${#names[@]} -eq 0 ]]; then
  echo "[run-all] no suite matches '${FILTER}'." >&2
  exit 1
fi

run_suite() {
  local name="$1" start=$SECONDS rc=0 child
  # The runner turns Ctrl-C into a stop request. Forward it, so that a suite still removes its own
  # container and files.
  trap '' INT
  trap 'kill "$child" 2>/dev/null; wait "$child"; exit 143' TERM
  bash "$TESTS_DIR/$name" >"$LOG_DIR/$name.log" 2>&1 &
  child=$!
  wait "$child" || rc=$?
  printf '%s %s\n' "$rc" "$((SECONDS - start))" >"$LOG_DIR/$name.result"
}

for name in "${names[@]}"; do
  while [[ "$(jobs -rp | wc -l)" -ge "$JOBS" ]]; do wait -n; done
  run_suite "$name" &
  pids+=("$!")
done
wait "${pids[@]}"
pids=()

passed=0
failed=0
for name in "${names[@]}"; do
  rc="no result" seconds=0
  [[ -f "$LOG_DIR/$name.result" ]] && read -r rc seconds <"$LOG_DIR/$name.result"
  if [[ "$rc" == 0 ]]; then
    passed=$((passed + 1))
    echo "[run-all] PASS ${name} (${seconds}s)"
    [[ "$VERBOSE" -eq 1 ]] && cat "$LOG_DIR/$name.log"
  else
    failed=$((failed + 1))
    echo "[run-all] FAIL ${name} (rc=${rc}, ${seconds}s); last 40 lines:" >&2
    tail -n 40 "$LOG_DIR/$name.log" >&2
  fi
done

syntax_note=""
[[ "$syntax_fail" -eq 0 ]] || syntax_note=" Syntax check FAILED."
echo "[run-all] ${passed} passed, ${failed} failed (${SECONDS}s, ${JOBS} at a time).${syntax_note}"
if [[ "$failed" -gt 0 || "$syntax_fail" -ne 0 ]]; then
  exit 1
fi
