#!/usr/bin/env bash
# Regression tests for the primary checkout rules: the Claude Code hook and .githooks/pre-commit.
# Uses throwaway repositories only.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
# Never inherit the repository of a calling Git hook.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com

primary="$sandbox/primary"
linked="$primary/.claude/worktrees/task"
other="$sandbox/other"
git init -q -b main "$other"
git init -q -b main "$primary"
mkdir -p "$primary/scripts/agent" "$primary/scripts/integrity" "$primary/.githooks" "$primary/docs"
cp -r "$repo_root/scripts/agent/guard-primary-checkout.sh" "$repo_root/scripts/agent/check-private-content.sh" "$repo_root/scripts/agent/lib" "$primary/scripts/agent/"
cp "$repo_root/.githooks/pre-commit" "$primary/.githooks/"
echo 'exit 0' >"$primary/scripts/integrity/resign-if-surface-staged.sh"
echo text >"$primary/docs/a.md"
git -C "$primary" add . && git -C "$primary" commit -q -m init
git -C "$primary" worktree add -q -b task "$linked"

passed=0
failed=0
record() { # <ok?> <description>
  if [[ "$1" -eq 0 ]]; then passed=$((passed + 1)); else
    failed=$((failed + 1))
    echo "FAIL: $2" >&2
  fi
}

check() { # <allow|block> <cwd> <command>
  local want=0 got=0
  [[ "$1" == block ]] && want=2
  jq -n --arg cwd "$2" --arg command "$3" '{tool_name: "Bash", cwd: $cwd, tool_input: {command: $command}}' |
    bash "$primary/scripts/agent/guard-primary-checkout.sh" >/dev/null 2>&1 || got=$?
  [[ "$got" -eq "$want" ]]
  record $? "want $1, exit $got, in ${2#"$sandbox"/}: $3"
}

# Blocked in the primary checkout.
while IFS= read -r command; do check block "$primary" "$command"; done <<'COMMANDS'
git commit -m x
git commit -m "x" -- docs/a.md
git switch -c topic
git switch topic
git checkout -b topic
git checkout topic
git checkout -- docs/a.md
git checkout main docs/a.md
git switch --discard-changes main
git restore docs/a.md
git restore --staged --worktree docs/a.md
git reset --hard origin/main
git reset --soft HEAD~1
git reset HEAD~1
git clean -fd
git stash
git stash pop
git stash push -u -m tag
git pull
git pull --rebase
git pull --ff-only --autostash
git merge origin/main
git rebase origin/main
git cherry-pick abc123
git status && git reset --hard
git status --porcelain; git reset --hard 2>/dev/null
git fetch origin || true; if true; then git reset --hard; fi
echo "$(git reset --hard)" ; (git reset --hard)
timeout 60 git reset --hard
GIT_EDITOR=true git commit --amend
git -c user.name=x commit -m x
cd docs && git commit -m x
(cd .claude/worktrees/task && git commit -m x); git commit -m x
git -C . reset --hard
COMMANDS
check block "$primary" $'git reset \\\n  --hard'
check block "$linked" "git -C $primary reset --hard"
check block "$linked" "cd $primary && git commit -m x"
check block "$primary/docs" 'git stash'
check block "$primary" $'cat <<EOT > note\nhello\nEOT\ngit reset --hard'

# Allowed in the primary checkout.
while IFS= read -r command; do check allow "$primary" "$command"; done <<'COMMANDS'
git status
git log --oneline -5
git diff
git fetch origin
git pull --ff-only
git pull -q --ff-only origin main
git merge --ff-only origin/main
git merge --abort
git switch main
git checkout -q main 2>/dev/null
git restore --staged docs/a.md
git reset
git reset -q -- docs/a.md
git reset HEAD -- docs/a.md
git clean -nd
git stash list
git stash show -p stash@{0}
git worktree add --no-track -b topic .claude/worktrees/topic origin/main
git worktree remove .claude/worktrees/task
git branch -d topic
echo "git reset --hard"
grep -rn 'git stash' docs
gh pr create --title "x; git commit" --body 'run git reset --hard'
ls # git reset --hard
FDAI_ALLOW_PRIMARY_WRITE=1 git switch topic
cd .claude/worktrees/task && git commit -m x
git -C .claude/worktrees/task commit -m x
cd "$worktree" && git commit -m x
COMMANDS
check allow "$primary" $'cat > note <<\'EOT\'\ngit reset --hard\nEOT'
check allow "$primary" "git -C $other commit -m x"
check allow "$primary" "cd $other && git reset --hard"

# Everything is allowed in a linked worktree.
for command in 'git commit -m x' 'git rebase origin/main' 'git reset --hard' 'git switch -c topic'; do
  check allow "$linked" "$command"
done
check block "$primary" 'FDAI_ALLOW_PRIMARY_WRITE=1 git switch topic; git reset --hard'

# .githooks/pre-commit, with the Rust gates stubbed out.
mkdir -p "$sandbox/bin"
printf '#!/bin/sh\nexit 0\n' >"$sandbox/bin/cargo"
chmod +x "$sandbox/bin/cargo" "$primary/.githooks/pre-commit"
git -C "$primary" config core.hooksPath "$primary/.githooks"
try_commit() { # <checkout> [ENV=value...]
  local checkout="$1"
  shift
  echo "$RANDOM" >>"$checkout/docs/a.md"
  env PATH="$sandbox/bin:$PATH" "$@" git -C "$checkout" commit -q -m change -- docs/a.md >/dev/null 2>&1
}
! try_commit "$primary"
record $? "pre-commit must block the primary checkout"
try_commit "$linked"
record $? "pre-commit must allow a linked worktree"
try_commit "$primary" FDAI_ALLOW_PRIMARY_WRITE=1
record $? "pre-commit must honor the one-off override"
git -C "$primary" config fdai.allowPrimaryCommit true
try_commit "$primary"
record $? "pre-commit must honor the per-clone setting"

echo "guard-primary-checkout: $passed passed, $failed failed"
[[ "$failed" -eq 0 ]]
