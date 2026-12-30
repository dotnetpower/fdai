#!/usr/bin/env bash
# Regression tests for the Claude Code hook that notices untested code at the end of a turn.
# Uses a throwaway repository only.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
sandbox="$(mktemp -d)"
trap 'rm -rf "$sandbox"' EXIT
# Never inherit the repository of a calling Git hook, or a developer's opt-out.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX FDAI_VERIFY_BEFORE_STOP
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.com

repo="$sandbox/repo"
linked="$repo/.claude/worktrees/task"
other="$sandbox/other"
transcript="$sandbox/transcript.jsonl"
git init -q -b main "$other"
git init -q -b main "$repo"
mkdir -p "$repo/scripts/agent" "$repo/src" "$repo/docs"
cp -r "$repo_root/scripts/agent/verify-before-stop.sh" "$repo_root/scripts/agent/lib" "$repo/scripts/agent/"
echo 'fn a() {}' >"$repo/src/a.rs"
echo 'fn b() {}' >"$repo/src/b.rs"
echo text >"$repo/docs/a.md"
echo '.claude/' >"$repo/.gitignore"
git -C "$repo" add . && git -C "$repo" commit -q -m init
git -C "$repo" update-ref refs/remotes/origin/main HEAD
git -C "$repo" worktree add -q -b task "$linked"

passed=0
failed=0
session=none
number=0
record() { # <ok?> <description>
  if [[ "$1" -eq 0 ]]; then passed=$((passed + 1)); else
    failed=$((failed + 1))
    echo "FAIL: $2" >&2
  fi
}

hook() { bash "$repo/scripts/agent/verify-before-stop.sh"; }
start() { # Begin a new session on clean worktrees.
  number=$((number + 1))
  session="s$number"
  : >"$transcript"
  local tree
  for tree in "$repo" "$linked"; do
    git -C "$tree" reset -q --hard origin/main
    git -C "$tree" clean -qfd
  done
  open_session "${1:-$repo}"
}
open_session() {
  jq -n --arg s "$session" --arg cwd "$1" '{hook_event_name: "SessionStart", session_id: $s, cwd: $cwd}' | hook
}
edit() { # <file> <content> [cwd]
  printf '%s\n' "$2" >"$1"
  jq -n --arg s "$session" --arg f "$1" --arg cwd "${3:-$repo}" \
    '{hook_event_name: "PostToolUse", session_id: $s, cwd: $cwd, tool_name: "Edit", tool_input: {file_path: $f}}' | hook
}
run() { # <command> <output> [cwd] [background task id]
  jq -n --arg s "$session" --arg c "$1" --arg o "$2" --arg cwd "${3:-$repo}" --arg t "${4:-}" \
    '{hook_event_name: "PostToolUse", session_id: $s, cwd: $cwd, tool_name: "Bash", tool_input: {command: $c},
      tool_response: ({stdout: $o, stderr: ""} + if $t == "" then {} else {backgroundTaskId: $t} end)}' | hook
}
stop() { # <pass|report> <description> [stop_hook_active] [running task id] [task type]
  local got=pass rc=0
  jq -n --arg s "$session" --arg cwd "$repo" --argjson active "${3:-false}" --arg t "${4:-}" --arg k "${5:-shell}" \
    --arg tr "$transcript" \
    '{hook_event_name: "Stop", session_id: $s, cwd: $cwd, stop_hook_active: $active, transcript_path: $tr,
      background_tasks: (if $t == "" then [] else [{id: $t, type: $k, status: "running"}] end)}' |
    hook >"$sandbox/output" 2>/dev/null || rc=$?
  jq -r 'select(.decision == "block") | .reason' "$sandbox/output" >"$sandbox/message" 2>/dev/null
  [[ -s "$sandbox/message" ]] && got=report
  [[ "$rc" -eq 0 && "$got" == "$1" ]]
  record $? "want $1, got $got (exit $rc): $2"
}
notice() { # <task id> <exit code> <output>
  printf '%s\n' "$3" >"$sandbox/$1.output"
  jq -cn --arg c "<task-notification>
<task-id>$1</task-id>
<output-file>$sandbox/$1.output</output-file>
<summary>Background command \"tests\" completed (exit code $2)</summary>" '{type: "queue-operation", content: $c}' >>"$transcript"
}

ok='test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out'

# Turns that must never be held up.
start
stop pass "nothing changed"
edit "$repo/docs/a.md" changed
stop pass "only a document changed"
mkdir -p "$repo/ui/dist" && edit "$repo/ui/dist/app.js" built
stop pass "only a build output changed"
start "$other"
edit "$other/x.rs" 'fn x() {}' "$other"
stop pass "another repository"

# Changes that existed before the session belong to someone else.
start
echo 'fn old() {}' >"$repo/src/a.rs"
session=later open_session "$repo"
session=later
stop pass "change made before the session"
edit "$repo/src/b.rs" 'fn new() {}'
stop report "new change next to an old one"
grep -q 'src/b.rs' "$sandbox/message" && ! grep -q 'src/a.rs' "$sandbox/message"
record $? "the message names only the new change"

# One report per content.
start
edit "$repo/src/a.rs" 'fn one() {}'
stop report "untested change"
stop pass "already continuing because of this hook" true
stop pass "same content is not reported twice"
edit "$repo/src/a.rs" 'fn two() {}'
stop pass "a changed file does not loop inside one continuation" true
run 'ls' ''
stop report "content changed again"
run 'cargo test -p a' "$ok"
stop pass "tested after the report"
start
rm "$repo/src/a.rs"
run 'rm src/a.rs' ''
stop report "deleted code file"
start
sed -i 's/a/c/' "$repo/src/a.rs"
echo 'fn n() {}' >"$repo/src/new.rs"
run 'sed -i s/a/c/ src/a.rs' ''
stop report "files changed by a shell command"
grep -q 'src/new.rs' "$sandbox/message"
record $? "the message names an untracked file"

start
echo 'fn theirs() {}' >"$repo/src/a.rs"
stop pass "someone else edited during a turn that used no tool"
edit "$repo/src/b.rs" 'fn one() {}'
stop report "untested change"
edit "$repo/src/b.rs" 'fn two() {}'
stop pass "changed again while continuing" true
stop pass "a following question is not held up"
run 'ls' ''
stop report "the later change is reported once work resumes"

# The result survives history changes that keep the content.
start "$linked"
edit "$linked/src/a.rs" 'fn one() {}' "$linked"
git -C "$linked" commit -qam change
stop report "committed without a test"
start "$linked"
edit "$linked/src/a.rs" 'fn one() {}' "$linked"
run 'cargo test' "$ok" "$linked"
git -C "$linked" commit -qam change
stop pass "tested, then committed"

# A worktree first seen through an edit, or tested from elsewhere.
start
edit "$linked/src/a.rs" 'fn one() {}'
stop report "edit in a worktree outside the current directory"
run "cd $linked && cargo test" "$ok"
stop pass "tested through its path"
start
edit "$repo/src/a.rs" 'fn one() {}'
edit "$linked/src/a.rs" 'fn one() {}'
run "cargo test" "$ok"
stop report "a test in one worktree does not cover another"
grep -q 'src/a.rs' "$sandbox/message" && [[ "$(grep -c 'src/' "$sandbox/message")" -eq 1 ]]
record $? "only the untested worktree is reported"

start
edit "$repo/src/a.rs" 'fn one() {}'
edit "$linked/src/b.rs" 'fn one() {}'
run "cd $linked && cargo test" "$ok"
stop report "a test elsewhere does not cover the current worktree"
grep -q 'src/a.rs' "$sandbox/message" && ! grep -q 'src/b.rs' "$sandbox/message"
record $? "only the current worktree is reported"
start
echo 'fn theirs() {}' >"$linked/src/a.rs"
run "git -C $linked status" ''
stop pass "looking at the unfinished work of another worktree"
start
sleep 0.01
git -C "$repo" worktree add -q -b fresh "$repo/.claude/worktrees/fresh"
sed -i 's/a/c/' "$repo/.claude/worktrees/fresh/src/a.rs"
run 'cd .claude/worktrees/fresh && sed -i s/a/c/ src/a.rs' ''
stop report "first command in a worktree this session created"
git -C "$repo" worktree remove --force "$repo/.claude/worktrees/fresh"

# What counts as a passing test.
accepts() { start; edit "$repo/src/a.rs" 'fn one() {}'; run "$1" "$2"; stop pass "accepted: $1"; }
refuses() { start; edit "$repo/src/a.rs" 'fn one() {}'; run "$1" "$2"; stop report "refused: $1 -> $2"; }
accepts 'cargo test -q' ''
accepts 'cd src && timeout 60 cargo test 2>&1 | tail -3' "$ok"
accepts 'cargo test > log 2>&1; echo "rc=$?"' 'rc=0'
accepts 'FOO=1 python scripts/automation/with-local-test-database.py cargo test' ''
accepts 'node --test a.test.cjs | tail -9' '# pass 4
# fail 0'
accepts 'node ui/tests/menu_browser.check.cjs 2>&1 | tail' 'Menu browser check passed.'
accepts 'bash scripts/agent/tests/test-x.sh' ''
accepts 'npx vitest run' ' Tests  30 passed (30)'
accepts 'uv run pytest -q x.py' '3 passed in 0.1s'
accepts 'one() { cargo test "$1"; }; one check' "$ok"
accepts 'bash scripts/deployment/azure/tests/test-x.sh' 'PASS: fails closed with exit=2 and a message
error: refused as expected'
accepts 'cargo test -p a && cargo test -p b 2>&1' ''
refuses 'cargo test | tail -3' ''
refuses 'tail -5 /tmp/test.log' "$ok"
refuses 'gh pr checks 12' '5 passed, 0 failed'
refuses 'bash -n scripts/x/test-foo.sh' ''
refuses 'pytest --collect-only -q' ''
refuses 'npx vitest --version' ''
refuses 'make -n test' ''
refuses 'node run.js test | tail' '  PASS a
  FAIL b'
refuses 'npm test | tail' 'Passed: 5, Failed: 2
PASS'
refuses '! cargo test' ''
refuses 'cargo test & ls' ''
refuses 'cargo test typo' 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out'
refuses 'cargo test | tail -3' 'test result: FAILED. 3 passed; 1 failed; 0 ignored'
refuses 'cargo test -p a | tail; cargo test -p b | tail' "$ok
error: could not compile \`b\`"
refuses 'cargo test > log 2>&1; echo "rc=$?"' 'rc=101'
refuses 'cargo test typo | tail' 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out'
refuses 'cargo test --no-run' ''
refuses 'cargo build' ''
refuses 'git commit -m "run cargo test"' ''
refuses $'cat > notes <<E\ncargo test\nE' ''
refuses 'grep -rn "cargo test" docs' "docs/a.md: cargo test"

# The test-context tool.
mcp() {
  jq -n --arg s "$session" --arg r "$repo" --arg o "$1" '{hook_event_name: "PostToolUse", session_id: $s, cwd: $r,
    tool_name: "mcp__test-context__test_run", tool_input: {root: $r}, tool_response: [{type: "text", text: $o}]}' | hook
}
start
edit "$repo/src/a.rs" 'fn one() {}'
mcp '{"cached_files_count":0,"executed_files_count":2,"failed":2}'
mcp 'NO_TESTS_MATCHED targets=src'
stop report "failed or empty test-context run"
mcp '{"cached_files_count":0,"executed_files_count":2,"failed":0}'
stop pass "passing test-context run"

# Tests in the background count when they finish, for the content they started with.
start
edit "$repo/src/a.rs" 'fn one() {}'
run 'cargo test | tail' '' "$repo" bg1
stop pass "test still running" false bg1
notice bg1 0 "$ok"
stop pass "background test passed"
edit "$repo/src/a.rs" 'fn two() {}'
stop report "changed after the background test"
start
edit "$repo/src/a.rs" 'fn one() {}'
run 'PGPASSWORD=example-value cargo test' '' "$repo" bg2
! grep -rq example-value "$repo/.git/fdai-verify"
record $? "no command text is stored"
stop pass "ended, but its notice is on the way"
notice bg2 101 'error: test failed'
stop report "background test failed"
start
edit "$repo/src/a.rs" 'fn one() {}'
run 'cargo test' '' "$repo" bg3
edit "$repo/src/a.rs" 'fn two() {}'
notice bg3 0 "$ok"
stop report "changed while the background test ran"
start
edit "$repo/src/a.rs" 'fn one() {}'
stop report "an unrelated background task does not hide the change" false server1

start
edit "$repo/src/a.rs" 'fn one() {}'
run 'cargo test' '' "$repo" bg4
stop pass "waits once for the notice"
stop report "a notice that never comes"
start
edit "$repo/src/a.rs" 'fn one() {}'
stop pass "a subagent is still working" false agent1 subagent
stop report "after the subagent ended"

# The hook itself must not get in the way.
start
edit "$repo/src/a.rs" 'fn one() {}'
for payload in '' 'not json' '{}' '{"hook_event_name":"Stop","session_id":"../x"}' '{"hook_event_name":"Stop","session_id":"unknown"}'; do
  hook <<<"$payload" >/dev/null 2>&1
  record $? "unusable input is ignored: $payload"
done
FDAI_VERIFY_BEFORE_STOP=off stop pass "turned off"
edit "$repo/src/a.rs" 'fn unrecorded() {}'
for place in "$repo/.git/fdai-verify/$session"/*/; do rm -f "$place/reported" && mkdir "$place/reported"; done
stop pass "a report that cannot be recorded stays silent"
command="$(jq -r '.hooks.Stop[0].hooks[0].command' "$repo_root/.claude/settings.json")"
mkdir -p "$sandbox/broken/scripts/agent"
printf '<<<<<<< HEAD\nif\n' >"$sandbox/broken/scripts/agent/verify-before-stop.sh"
[[ -z "$(CLAUDE_PROJECT_DIR="$sandbox/broken" bash -c "$command" 2>/dev/null <<<'{}')" ]] &&
  CLAUDE_PROJECT_DIR="$sandbox/broken" bash -c "$command" >/dev/null 2>&1 <<<'{}'
record $? "a hook file that does not parse lets the turn end"
[[ -z "$(git -C "$repo" status --porcelain -- . ':!src')" ]]
record $? "records stay out of the worktree"
[[ "$(cut -f3 "$repo/.git/fdai-verify/log.tsv" | sort -u | tr '\n' ' ')" == "reported verified " ]]
record $? "the log counts reports and later tests"

echo "verify-before-stop: $passed passed, $failed failed"
[[ "$failed" -eq 0 ]]
