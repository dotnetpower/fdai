#!/usr/bin/env bash
# Prints the version of the Lifecycle Hub (fdai-hub) for the checked-out commit.
#
# lifecycle_rs/hub/Cargo.toml holds the version of a line, such as 0.2.0. The last number goes up
# by one for each commit after the commit that set that version, so each new build of main gets a
# higher version and the same commit always gives the same one. To start a new line, change only
# the version in Cargo.toml.
#
# Usage: scripts/build/hub-version.sh [--fetch-history]
#   --fetch-history  In a shallow clone (CI), fetch the commit history first, without file contents.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
manifest="lifecycle_rs/hub/Cargo.toml"
fetch_history=0
case "${1:-}" in
  "") ;;
  --fetch-history) fetch_history=1 ;;
  *) echo "Usage: scripts/build/hub-version.sh [--fetch-history]" >&2; exit 2 ;;
esac

version_line() { sed -n 's/^version = "\([0-9]*\.[0-9]*\.[0-9]*\)"$/\1/p' | head -n 1; }

current="$(version_line <"$root/$manifest")"
[[ -n "$current" ]] || { echo "hub-version: $manifest has no x.y.z version" >&2; exit 1; }

cd "$root"
if [[ "$(git rev-parse --is-shallow-repository)" == "true" ]]; then
  if [[ "$fetch_history" -eq 0 ]]; then
    echo "hub-version: this clone has no full history; use --fetch-history" >&2
    exit 3
  fi
  git fetch --quiet --unshallow --filter=blob:none origin
fi

# A version that is not committed yet starts its own line.
if [[ "$(git show "HEAD:$manifest" | version_line)" != "$current" ]]; then
  echo "$current"
  exit 0
fi

base="$(git log -1 --format=%H -G'^version = "' HEAD -- "$manifest")"
[[ -n "$base" ]] || { echo "hub-version: cannot find the commit that set $current" >&2; exit 1; }
echo "${current%.*}.$((${current##*.} + $(git rev-list --count "$base..HEAD")))"
