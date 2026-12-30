#!/usr/bin/env bash
# Regression tests for git-auto-pull.sh and branch-freshness.sh.
# Uses throwaway repositories and a fake systemctl only.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
sandbox="$(mktemp -d)"
trap 'rm -rf "${sandbox:?}"' EXIT
# Never inherit the repository of a calling Git hook.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com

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
lacks() { [[ "$1" != *"$2"* ]]; }
same() { [[ "$1" == "$2" ]]; }

# A fake systemctl records its calls; SYSTEMCTL_ACTIVE_FOR names the checkout the timer watches.
mkdir -p "$sandbox/bin" "$sandbox/config"
cat >"$sandbox/bin/systemctl" <<'FAKE'
#!/usr/bin/env bash
echo "$*" >>"$SYSTEMCTL_LOG"
case "$*" in
  *is-active*) [[ -n "${SYSTEMCTL_ACTIVE_FOR:-}" ]] ;;
  *"show -p WorkingDirectory"*) echo "${SYSTEMCTL_ACTIVE_FOR:-}" ;;
esac
FAKE
chmod +x "$sandbox/bin/systemctl"
export PATH="$sandbox/bin:$PATH" SYSTEMCTL_LOG="$sandbox/systemctl.log" XDG_CONFIG_HOME="$sandbox/config"

origin="$sandbox/origin.git"
writer="$sandbox/writer"
primary="$sandbox/primary"
linked="$primary/.claude/worktrees/task"
git init -q --bare -b main "$origin"
git init -q -b main "$writer"
mkdir -p "$writer/scripts/automation"
cp "$repo_root/scripts/automation/git-auto-pull.sh" "$repo_root/scripts/automation/branch-freshness.sh" \
  "$writer/scripts/automation/"
echo one >"$writer/a.txt"
echo one >"$writer/b.txt"
git -C "$writer" add . && git -C "$writer" commit -q -m init
git -C "$writer" remote add origin "$origin" && git -C "$writer" push -q origin main
git clone -q "$origin" "$primary"

pull="$primary/scripts/automation/git-auto-pull.sh"
fresh="$primary/scripts/automation/branch-freshness.sh"
upstream() { # <file> <text>: publish one more commit on origin/main
  echo "$2" >"$writer/$1"
  git -C "$writer" add . && git -C "$writer" commit -q -m "$2" && git -C "$writer" push -q origin main
}
head_of() { git -C "$1" rev-parse HEAD; }
once() { (cd "$primary" && bash "$pull" --once 2>&1); }
notice() { (cd "$1" && bash "$fresh" 2>&1); }

# --- auto-pull ---
ok "current checkout is silent" same "$(once)" ""

git -C "$primary" worktree add -q --no-track -b task "$linked" origin/main
upstream a.txt two
out="$(once)"
ok "an untracked worktree folder does not stop the pull: $out" same "$(head_of "$primary")" "$(head_of "$writer")"

upstream a.txt three
before="$(head_of "$primary")"
echo local >"$primary/b.txt"
ok "notice explains why the primary checkout is behind" has "$(notice "$primary")" "b.txt"
out="$(once)"
ok "a modified tracked file stops the pull" same "$(head_of "$primary")" "$before"
ok "the reason names the file" has "$out" "b.txt"
git -C "$primary" add b.txt
once >/dev/null
ok "a staged file stops the pull" same "$(head_of "$primary")" "$before"
git -C "$primary" reset -q --hard
ok "notice offers the fast-forward pull" has "$(notice "$primary")" "git pull --ff-only"
once >/dev/null
ok "the pull resumes once the change is gone" same "$(head_of "$primary")" "$(head_of "$writer")"

echo mine >"$primary/new.txt"
upstream new.txt theirs
before="$(head_of "$primary")"
out="$(once)"
ok "an untracked file in the way is kept" same "$(cat "$primary/new.txt")" "mine"
ok "HEAD stays when an untracked file is in the way" same "$(head_of "$primary")" "$before"
ok "the failed fast-forward is reported" has "$out" "fast-forward failed"
rm "$primary/new.txt"
once >/dev/null

git -C "$primary" checkout -q --detach
ok "a detached checkout is skipped" has "$(once)" "no branch is checked out"
git -C "$primary" checkout -q main

git -C "$primary" commit -q --allow-empty -m local
upstream a.txt four
before="$(head_of "$primary")"
ok "a diverged branch is reported" has "$(once)" "diverged"
ok "a diverged branch is not moved" same "$(head_of "$primary")" "$before"
ok "notice reports commits that are not on origin/main" has "$(notice "$primary")" "cannot fast-forward"
git -C "$primary" reset -q --hard origin/main

git -C "$primary" remote set-url origin "$sandbox/missing.git"
ok "an unreachable origin is reported" has "$(once)" "fetch of main failed"
git -C "$primary" remote set-url origin "$origin"

# --- timer ---
out="$(cd "$linked" && bash scripts/automation/git-auto-pull.sh --install 2>&1)"
service="$XDG_CONFIG_HOME/systemd/user/fdai-git-auto-pull.service"
timer="$XDG_CONFIG_HOME/systemd/user/fdai-git-auto-pull.timer"
ok "installing from a worktree targets the primary checkout: $out" \
  grep -qxF "WorkingDirectory=$primary" "$service"
ok "the service runs one cycle" grep -qF "\"$pull\" --once" "$service"
ok "the timer uses the interval" grep -qxF "OnUnitInactiveSec=180s" "$timer"
ok "the timer is enabled" grep -qF -- "enable --quiet fdai-git-auto-pull.timer" "$SYSTEMCTL_LOG"
if command -v systemd-analyze >/dev/null 2>&1; then
  out="$(systemd-analyze --user verify "$service" "$timer" 2>&1 | grep -F fdai-git-auto-pull)"
  ok "systemd accepts the units: $out" same "$out" ""
fi
(cd "$primary" && FDAI_AUTOPULL_INTERVAL=soon bash "$pull" --install >/dev/null 2>&1)
ok "an invalid interval is refused" same "$?" 2
out="$(cd "$primary" && SYSTEMCTL_ACTIVE_FOR="$primary" timeout 10 bash "$pull" 2>&1)"
ok "the loop leaves the checkout to its timer" has "$out" "already watches this checkout"
(cd "$primary" && SYSTEMCTL_ACTIVE_FOR="$sandbox/elsewhere" timeout 2 bash "$pull" >/dev/null 2>&1)
ok "the loop runs when the timer watches another checkout" same "$?" 124
(cd "$primary" && bash "$pull" --uninstall >/dev/null 2>&1)
ok "uninstall removes the service" test ! -e "$service"
ok "uninstall removes the timer" test ! -e "$timer"
(cd "$primary" && bash "$pull" --bogus >/dev/null 2>&1)
ok "an unknown option is refused" same "$?" 2

# --- freshness notice ---
git -C "$linked" reset -q --hard origin/main
ok "a current worktree is silent" same "$(notice "$linked")" ""
echo task >"$linked/a.txt"
git -C "$linked" commit -q -am task
upstream a.txt five
upstream b.txt six
out="$(notice "$linked")"
ok "a worktree learns how far it is behind" has "$out" "task is 2 commit(s) behind"
ok "files changed on both sides are named" has "$out" "  a.txt"
ok "files changed on one side are not named" lacks "$out" "b.txt"
ok "an unpublished branch rebases" has "$out" "git rebase origin/main"
git -C "$linked" push -q origin task
ok "a published branch merges" has "$(notice "$linked")" "git merge origin/main"

session() { jq -n --arg cwd "$1" '{cwd: $cwd}' | (cd "$sandbox" && bash "$fresh" --session-hook 2>&1); }
ok "the session hook reports on the session directory" has "$(session "$linked")" "behind origin/main"
ok "the session hook ignores other repositories" same "$(session "$writer")" ""
ok "the session hook ignores plain folders" same "$(session "$sandbox")" ""
git -C "$primary" remote set-url origin "$sandbox/missing.git"
out="$(notice "$linked")"
ok "an unreachable origin is mentioned and does not fail" has "$out" "could not be reached"

echo "test-git-auto-pull: $passed passed, $failed failed"
[[ "$failed" -eq 0 ]]
