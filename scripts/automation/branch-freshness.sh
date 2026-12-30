#!/usr/bin/env bash
# branch-freshness.sh - tell the developer or agent when a checkout is behind origin/main.
#
# Usage:
#   branch-freshness.sh                 report on the current directory
#   branch-freshness.sh --session-hook  Claude Code SessionStart hook; reads {"cwd": ...} on stdin
#
# It prints nothing when the checkout is current, never changes files or branches, and always
# exits 0: a notice must not stop a session or a push. .githooks/pre-push also runs it.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

if [[ "${1:-}" == "--session-hook" ]]; then
  cwd=""
  command -v jq >/dev/null 2>&1 && cwd="$(jq -r '.cwd // empty' 2>/dev/null)"
  cd "${cwd:-$PWD}" 2>/dev/null || exit 0
  # The session may be in another repository.
  script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  own="$(git -C "$script_dir" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"
  here="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"
  [[ -n "$own" && "$own" == "$here" ]] || exit 0
fi

git_dir="$(git rev-parse --path-format=absolute --git-dir 2>/dev/null)" || exit 0
common_dir="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || exit 0
main="refs/remotes/origin/main"

stale=""
GIT_TERMINAL_PROMPT=0 timeout "${FDAI_FRESHNESS_FETCH_TIMEOUT:-10}" \
  git fetch --quiet origin "+refs/heads/main:$main" >/dev/null 2>&1 ||
  stale=" (origin could not be reached, so the real number may be higher)"
behind="$(git rev-list --count "HEAD..$main" 2>/dev/null)" || exit 0
[[ "$behind" -gt 0 ]] || exit 0
branch="$(git symbolic-ref --quiet --short HEAD 2>/dev/null || true)"

if [[ "$git_dir" == "$common_dir" && "$branch" == "main" ]]; then
  echo "NOTICE: the primary checkout is $behind commit(s) behind origin/main$stale."
  changed="$(git status --porcelain --untracked-files=no 2>/dev/null | head -n 5)"
  if [[ -n "$changed" ]]; then
    echo "Uncommitted changes to tracked files stop the automatic pull. They may belong to another session:"
    echo "$changed"
  elif [[ "$(git rev-list --count "$main..HEAD" 2>/dev/null)" != 0 ]]; then
    echo "It also has commits that are not on origin/main, so it cannot fast-forward."
  else
    echo "Update it with: git pull --ff-only"
  fi
  exit 0
fi

echo "NOTICE: ${branch:-this detached checkout} is $behind commit(s) behind origin/main$stale."
base="$(git merge-base HEAD "$main" 2>/dev/null)" || exit 0
overlap="$(comm -12 \
  <(git diff --name-only "$base" HEAD 2>/dev/null | LC_ALL=C sort) \
  <(git diff --name-only "$base" "$main" 2>/dev/null | LC_ALL=C sort))"
if [[ -n "$overlap" ]]; then
  echo "Files changed on both sides ($(wc -l <<<"$overlap")):"
  head -n 10 <<<"$overlap" | sed 's/^/  /'
fi
if [[ -n "$branch" ]] && git rev-parse --verify --quiet "refs/remotes/origin/$branch" >/dev/null; then
  echo "Commit your work, then update with: git merge origin/main"
else
  echo "Commit your work, then update with: git rebase origin/main"
fi
exit 0
