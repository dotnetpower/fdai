#!/usr/bin/env bash
# Run the scan of the Console's Code security page on this checkout and fail on a finding.
#
# Dependencies are checked only when a lock file changed since the base commit, because that needs
# a download of the advisories. An advisory that the base commit already has does not fail.
#
# Usage: check-code-security.sh [base-commit]   (default: origin/main)

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
base="$(git rev-parse --verify --quiet "${1:-origin/main}^{commit}")" || {
  echo "error: base commit '${1:-origin/main}' is not in this checkout" >&2
  exit 2
}

analyzer="$(bash scripts/security/build-code-analyzer.sh --print-path)"
cargo build --locked --bin fdai-console-v1

changed="$(git diff --name-only "$base" --)"
args=()
if grep -Eq '(^|/)(Cargo\.lock|package-lock\.json)$' <<<"$changed"; then
  FDAI_OSV_DB_DIR="$(mktemp -d)"
  export FDAI_OSV_DB_DIR
  trap 'rm -rf "$FDAI_OSV_DB_DIR"' EXIT
  "$analyzer" update-db --ecosystems crates.io,npm --dir "$FDAI_OSV_DB_DIR" \
    | jq -e '.ok' >/dev/null || {
    echo "error: the advisories could not be downloaded, so the changed packages were not checked" >&2
    exit 1
  }
  args=(--base "$base")
fi

if ! FDAI_REPO_ROOT="$root" "${CARGO_TARGET_DIR:-target}/debug/fdai-console-v1" --check-code "${args[@]}"; then
  echo "Fix each finding. If the code is safe, accept it on the line above with a reason:" >&2
  echo "  // fdai-ignore: <rule-id> reason=<why this is safe>" >&2
  exit 1
fi
