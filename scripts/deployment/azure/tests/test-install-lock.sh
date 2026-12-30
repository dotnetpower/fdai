#!/usr/bin/env bash
# Checks that two installers cannot change the same resource group from one computer. No Azure call.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
export TMPDIR="$T"
fail() { echo "FAIL: $*" >&2; exit 1; }
# hold <sub> <rg> [command]: takes the lock in its own process, runs the command, and releases the lock.
hold() {
  bash -c 'source "$0/lib/az-common.sh"; trap fdai_release_install_lock EXIT
    fdai_hold_install_lock "$1" "$2" || exit 1; eval "${3:-:}"' "$SD" "$@"
}

echo "[test] 1. a second run for the same group stops, another group does not"
hold SUB-1 rg-a 'touch "$TMPDIR/held"; while [[ -e "$TMPDIR/held" ]]; do sleep 0.05; done' &
first=$!
until [[ -e "$T/held" ]]; do sleep 0.05; done
out="$(hold sub-1 RG-A 2>&1)" && fail "a second run must stop"
[[ "$out" == *"another FDAI installation"* ]] || fail "unclear message: $out"
hold sub-1 rg-b || fail "another group must be free"
hold sub-2 rg-a || fail "another subscription must be free"
[[ "$(find "$T" -name '*.lock' | wc -l)" -eq 1 ]] || fail "the refused run removed the lock of the first"

echo "[test] 2. the lock is free after the first run ends"
rm "$T/held"; wait "$first"
hold sub-1 rg-a || fail "the lock was not released"
[[ -z "$(find "$T" -name '*.lock')" ]] || fail "a lock was left behind"

echo "[test] 3. the lock of a killed run does not block the next one"
hold sub-1 rg-a 'kill -9 $$' 2>/dev/null || true
[[ -n "$(find "$T" -name '*.lock')" ]] || fail "the killed run left no lock, so this checks nothing"
hold sub-1 rg-a || fail "a lock without a process must not block"

echo "[test] 4. both installers take the lock and release it"
for script in deploy-console-azure.sh update-console-azure.sh; do
  grep -Fq 'fdai_hold_install_lock "$SUB_ID" "$RG" || exit 1' "$SD/$script" || fail "$script takes no lock"
  grep -Fxq '  fdai_release_install_lock' "$SD/$script" || fail "$script does not release the lock"
done
echo "[test] PASS: installer lock"
