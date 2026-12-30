#!/usr/bin/env bash
# Regression tests for scripts/build/hub-version.sh: the last number of the Hub version goes up with
# each commit, and every image build that contains fdai-hub gets that version.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
is() { [[ "$2" == "$3" ]] || fail "$1: expected '$3', got '$2'"; echo "  ok: $1"; }

repo="$WORK/repo"
manifest="lifecycle_rs/hub/Cargo.toml"
mkdir -p "$repo/lifecycle_rs/hub" "$repo/scripts/build"
cp "$ROOT/scripts/build/hub-version.sh" "$repo/scripts/build/"
git -C "$repo" init -q -b main
git -C "$repo" config user.name test
git -C "$repo" config user.email test@example.com
git -C "$repo" config commit.gpgsign false
git -C "$repo" config uploadpack.allowFilter true
set_version() { printf '[package]\nname = "fdai-hub"\nversion = "%s"\n\n[dependencies]\nserde = { version = "1" }\n' "$1" >"$repo/$manifest"; }
commit() { git -C "$repo" add -A; git -C "$repo" commit -q --no-verify --allow-empty -m "$1"; }
version() { bash "$repo/scripts/build/hub-version.sh"; }

set_version 0.1.0; commit old; commit work
set_version 0.2.0
is "a version that is not committed yet is used as it is" "$(version)" 0.2.0
commit "start 0.2"
is "the commit that sets the version has exactly that version" "$(version)" 0.2.0
commit "a change"
is "the next commit goes up by one" "$(version)" 0.2.1
is "the same commit gives the same version again" "$(version)" 0.2.1
echo 'tokio = { version = "2" }' >>"$repo/$manifest"; commit "a dependency"
is "a dependency change does not start a new line" "$(version)" 0.2.2
set_version 0.3.0; commit "start 0.3"; commit "a change"
is "a new line starts again from its own version" "$(version)" 0.3.1

git clone -q --depth 1 "file://$repo" "$WORK/shallow"
shallow_rc=0
bash "$WORK/shallow/scripts/build/hub-version.sh" >"$WORK/out" 2>/dev/null || shallow_rc=$?
is "a shallow clone stops instead of printing a wrong version" "$shallow_rc:$(cat "$WORK/out")" "3:"
is "a shallow clone can fetch the history" "$(bash "$WORK/shallow/scripts/build/hub-version.sh" --fetch-history)" 0.3.1

for file in .github/workflows/lifecycle-hub-deploy.yml .github/workflows/container-supply-chain.yml \
  .github/workflows/hub-image-publish.yml \
  scripts/deployment/azure/deploy-lifecycle-hub-azure.sh; do
  grep -q 'scripts/build/hub-version.sh' "$ROOT/$file" && grep -q 'FDAI_HUB_BUILD_VERSION=' "$ROOT/$file" \
    || fail "$file builds fdai-hub without its version"
done
echo "  ok: the image builds pass the version"
echo "PASS: hub version"
