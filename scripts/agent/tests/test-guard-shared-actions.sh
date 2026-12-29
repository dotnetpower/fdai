#!/usr/bin/env bash
# Regression tests for the lock of the shared local services and for the private content check.
# Uses a throwaway repository, a fake docker, and made-up values only. It never touches a service.
set -uo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX FDAI_ALLOW_PRIVATE_CONTENT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null LC_ALL=C.UTF-8
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com
export FDAI_ROLLBACK_DIR="$sandbox/rollback" FDAI_PRIVATE_TERMS="$sandbox/terms.txt"

primary="$sandbox/primary"
linked="$primary/.claude/worktrees/task"
git init -q -b main "$primary"
mkdir -p "$primary/scripts" "$primary/.githooks" "$primary/target/debug" "$sandbox/bin"
cp -r "$repo_root/scripts/agent" "$primary/scripts/"
cp "$repo_root/.githooks/commit-msg" "$primary/.githooks/"
echo target >"$primary/.gitignore"
git -C "$primary" add . && git -C "$primary" commit -q -m init
git -C "$primary" worktree add -q -b task "$linked"
echo program >"$primary/target/debug/fdai-console-v1"
printf '#!/bin/sh\n[ -z "$FAKE_DUMP_FAILS" ] || { echo partial; exit 1; }\necho dump\n' >"$sandbox/bin/docker"
chmod +x "$sandbox/bin/docker"
export PATH="$sandbox/bin:$PATH"

passed=0
failed=0
expect() { # <wanted exit> <description> <command...>
  local want="$1" what="$2" got=0
  shift 2
  "$@" >"$sandbox/out" 2>&1 || got=$?
  if [[ "$got" -eq "$want" ]]; then passed=$((passed + 1)); else
    failed=$((failed + 1))
    echo "FAIL: want $want, exit $got: $what" >&2
    sed 's/^/    /' "$sandbox/out" >&2
  fi
}
hook() { # <session> <cwd> <command>
  jq -n --arg s "$1" --arg cwd "$2" --arg c "$3" '{session_id: $s, cwd: $cwd, tool_input: {command: $c}}' |
    bash "$linked/scripts/agent/guard-shared-actions.sh"
}
services() { # <session> <args...>
  local session="$1"
  shift
  CLAUDE_CODE_SESSION_ID="$session" bash "$linked/scripts/agent/shared-services.sh" "$@"
}

changes=(
  'systemctl --user restart fdai-console-v1'
  'cd /tmp && systemctl --user stop fdai-core-control-plane.service'
  'timeout 60 systemctl --user restart fdai-operator-service'
  "mv -f new $primary/target/debug/fdai-console-v1"
  "install -m0755 target/debug/fdai-console-v1 $primary/target/debug/"
  # shellcheck disable=SC2016 # The variable is part of the inspected command.
  'mv -f x "$PRIMARY/target/debug/fdai-core-control-plane"'
  "cd $primary && cargo build --locked -p fdai-console-v1"
)
harmless=(
  'systemctl --user status fdai-console-v1'
  'systemctl --user start fdai-console-v1'
  'systemctl --user restart some-other.service'
  'journalctl --user -u fdai-console-v1 -n 50'
  'cargo build --locked -p fdai-console-v1'
  "cp -p $primary/target/debug/fdai-console-v1 /tmp/copy"
  'git commit -m "systemctl --user restart fdai-console-v1"'
)
for command in "${harmless[@]}"; do expect 0 "no lock: $command" hook a "$linked" "$command"; done
for command in "${changes[@]}"; do expect 2 "no lock: $command" hook a "$linked" "$command"; done

expect 0 "session a takes the lock" services a begin first
expect 0 "the backup holds the program and the dump" \
  bash -c "cd '$sandbox'/rollback/*-before-first && sha256sum -c SHA256SUMS && grep -q dump fdai.dump && test -f README.md"
for command in "${changes[@]}"; do expect 0 "holder: $command" hook a "$linked" "$command"; done
for command in "${changes[@]}"; do expect 2 "other session: $command" hook b "$linked" "$command"; done
touch -d '12 minutes ago' "$primary/.git/fdai-shared-services.lock/since"
expect 0 "status shows the minutes since the lock was taken" \
  bash -c "bash '$linked/scripts/agent/shared-services.sh' status | grep -F \"held for 'first' since \" | grep -F '(12 min ago) by session a'"
expect 1 "session b cannot take it" services b begin second
expect 1 "session b cannot release it" services b end
expect 0 "session a releases it" services a end
expect 2 "released: a restart is refused again" hook a "$linked" "${changes[0]}"
expect 0 "a plain restart needs no backup" services b begin plain --no-backup
touch -d '4 hours ago' "$primary/.git/fdai-shared-services.lock"
expect 0 "an abandoned lock is replaced" services a begin later --no-backup
expect 0 "session a holds the replaced lock" hook a "$linked" "${changes[0]}"
expect 0 "release" services a end

# A swap must not remove what another session put there. Session b builds in its own worktree.
other="$primary/.claude/worktrees/other"
git -C "$primary" worktree add -q -b other "$other"
git -C "$other" commit -q --allow-empty -m "work of session b"
mkdir -p "$other/target/debug"
echo "built by b" | tee "$other/target/debug/fdai-console-v1" >"$primary/target/debug/fdai-console-v1"
expect 1 "a program that nobody recorded" services a begin unknown
expect 2 "a refused swap leaves no lock" hook a "$linked" "${changes[0]}"
expect 0 "a plain restart changes no program" services a begin plain --no-backup
expect 0 "release" services a end
expect 0 "session b swaps" env CLAUDE_CODE_SESSION_ID=b bash "$other/scripts/agent/shared-services.sh" begin b --replace-anyway
expect 0 "session b records its commit" env CLAUDE_CODE_SESSION_ID=b bash "$other/scripts/agent/shared-services.sh" end
expect 1 "session a lacks the work of session b" services a begin lacking
expect 0 "the missing work is named" \
  bash -c "CLAUDE_CODE_SESSION_ID=a bash '$linked/scripts/agent/shared-services.sh' begin lacking 2>&1 | grep -q 'work of session b'"
git -C "$linked" merge -q --no-edit other
expect 0 "session a merged it" services a begin merged
expect 0 "release" services a end
echo "by hand" >"$primary/target/debug/fdai-console-v1"
expect 2 "only a real commit can be noted" services a note fdai-console-v1 nothing
expect 0 "a commit noted by hand" services a note fdai-console-v1 HEAD
expect 0 "a noted program can be replaced" services a begin noted
expect 0 "release" services a end
expect 1 "a failed dump stops the update" env FAKE_DUMP_FAILS=1 CLAUDE_CODE_SESSION_ID=a \
  bash "$linked/scripts/agent/shared-services.sh" begin broken
expect 2 "a failed dump leaves no lock" hook a "$linked" "${changes[0]}"

# Private content. The secrets are assembled here, so that this file never holds one.
printf '# customers\nFabrikam Bank\n패브리캠\n' >"$FDAI_PRIVATE_TERMS"
filler="$(printf 'a%.0s' {1..40})"
staged() { # <wanted exit> <description> <line>
  echo "$3" >"$linked/note.txt"
  git -C "$linked" add note.txt
  expect "$1" "$2" bash -c "cd '$linked' && bash scripts/agent/check-private-content.sh staged"
}
staged 0 "plain text" "Contoso uses example.com"
staged 1 "a customer name" "installed for fabrikam bank"
staged 1 "a Korean customer name" "패브리캠 설치"
staged 1 "a private key" "-----BEGIN RSA PRIVATE ""KEY-----"
staged 1 "a GitHub token" "ghp_""${filler:0:36}"
staged 1 "a storage key" "Account""Key=$filler"
staged 1 "a client secret" "abc8""Q~${filler:0:34}"
if grep -qi fabrikam "$sandbox/out"; then expect 0 "the value is not printed" false; fi
staged 0 "clean again" "nothing here"
git -C "$linked" config core.hooksPath "$primary/.githooks"
expect 1 "a commit message with a name" git -C "$linked" commit -m "fix: for Fabrikam Bank"
expect 0 "a clean commit message" git -C "$linked" commit -m "fix: for a tenant"
expect 2 "a pull request title with a name" hook a "$linked" 'gh pr create --title "Fabrikam Bank" --body x'
echo "for Fabrikam Bank" >"$linked/body.md"
expect 2 "a pull request body file with a name" hook a "$linked" 'gh pr create --title x --body-file body.md'
expect 0 "a clean pull request" hook a "$linked" 'gh pr create --title x --body y'
expect 0 "reading pull requests" hook a "$linked" 'gh pr list --search "Fabrikam Bank"'

echo "test-guard-shared-actions: $passed passed, $failed failed"
[[ "$failed" -eq 0 ]]
