#!/usr/bin/env bash
# Regression tests for build-modules.sh. Uses --dry-run only, so nothing is compiled.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$repo_root" || exit 1
unset CARGO_FLAGS FDAI_CARGO_OFFLINE ANALYZER_FEATURES GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX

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
has() { [[ "$1" == *"$2"* ]]; }
same() { [[ "$1" == "$2" ]]; }
plan() { bash scripts/build/build-modules.sh --dry-run "$@" 2>&1; }
available() { [[ -f "$1" ]] && ! git check-ignore -q --no-index "$1"; }
rejects() { ! plan "$@" >/dev/null; }

known="$(git ls-files '*Cargo.toml' | xargs sed -n 's/^name = "\(fdai-[a-z0-9-]*\)"$/\1/p' | sort -u)"
groups="$(bash scripts/build/build-modules.sh --list | awk '$2 == "->" {print $1}')"
ok "--list prints the groups" same "$(wc -w <<<"$groups" | tr -d ' ')" 13
for group in $groups; do
  output="$(plan "$group")"
  ok "group $group resolves" has "$output" "+ "
  while read -r _ package; do
    [[ -z "$package" ]] || ok "$group: $package is a Cargo package" grep -qx "$package" <<<"$known"
  done < <(grep -oE -- '-p fdai-[a-z0-9-]+' <<<"$output")
done

ok "no argument selects the default group" same "$(plan)" "$(plan default)"
ok "commas and spaces select the same modules" same "$(plan hubs,console)" "$(plan hubs console)"
ok "a package chosen twice is passed once" same "$(plan services core | grep -o 'fdai-operator-service' | wc -l | tr -d ' ')" 1
ok "a raw package name is accepted" has "$(plan fdai-xtask)" "-p fdai-xtask"
ok "test mode selects no doctests" has "$(plan --mode test tools)" "cargo test"
ok "the release profile is passed on" has "$(plan --release console)" "--release"
ok "FDAI_CARGO_OFFLINE is honored" has "$(FDAI_CARGO_OFFLINE=1 plan console)" "--locked --offline"
ok "building the analyzer uses the build that skips unchanged inputs" \
  has "$(plan --release analyzer)" "build-code-analyzer.sh --profile release --features full"
ok "checking the analyzer uses cargo" has "$(plan --mode check --analyzer-features minimal analyzer)" "-p analyzer-cli --no-default-features"
ok "an unknown module is rejected" rejects nonsense
ok "an unknown option is rejected" rejects --nonsense
ok "an unknown profile is rejected" rejects --profile nonsense console

while read -r script; do
  ok "Makefile script $script exists and is not ignored by git" available "$script"
done < <(grep -oE 'scripts/[A-Za-z0-9_./-]+\.sh' Makefile | sort -u)

echo "build-modules: $passed passed, $failed failed"
[[ "$failed" == 0 ]]
