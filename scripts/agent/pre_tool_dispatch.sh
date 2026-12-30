#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
payload="$(cat)"
case "$payload" in
  *apply_patch*|*create_file*|*read_file*|*run_in_terminal*|*runTests*|*parallel*)
    if [[ -x "$repo_root/target/debug/fdai-xtask" ]]; then
      printf '%s' "$payload" | "$repo_root/target/debug/fdai-xtask" pre-tool-dispatch
    elif [[ -x "$repo_root/target/release/fdai-xtask" ]]; then
      printf '%s' "$payload" | "$repo_root/target/release/fdai-xtask" pre-tool-dispatch
    else
      printf '{"continue":true}\n'
    fi
    ;;
  *)
    printf '{"continue":true}\n'
    ;;
esac
