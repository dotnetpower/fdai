#!/usr/bin/env bash
# verify-before-stop.sh - Claude Code hook that notices code left untested at the end of a turn.
#
# It never runs a test. It remembers the content of the changed code files whenever a test command
# passes, and when the turn ends it sends Claude back once if code changed after that. The same
# content is never reported twice, so a turn that cannot be tested only has to say so.
#
#   SessionStart          remember the changes that existed before this session
#   PostToolUse           remember which files were edited, and what a passing test covered
#   Stop                  print a "block" decision that names the untested files
#
# It checks that a test ran, not that the right test ran. It compares file content, so a change made
# by a branch switch or by someone else in the same worktree counts too. In a worktree that already
# existed and is first used through the shell, the first command's own edits are not noticed.
#
# Every exit code is 0 and settings.json ignores failures, so a broken hook never holds a turn. Turn
# it off with FDAI_VERIFY_BEFORE_STOP=off. Records stay in the Git directory under fdai-verify/ and
# hold paths, content hashes, and counts, never command text; log.tsv shows how often it fires.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

payload="$(cat)"
[[ "${FDAI_VERIFY_BEFORE_STOP:-on}" != "off" ]] || exit 0
command -v jq >/dev/null 2>&1 || exit 0
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/agent/lib/split-commands.sh
source "$script_dir/lib/split-commands.sh" || exit 0

field() { jq -r "$1 // empty" <<<"$payload" 2>/dev/null; }

{ read -r event; read -r session; read -r tool; read -r cwd; } < <(
  jq -r '.hook_event_name // "", .session_id // "", .tool_name // "", .cwd // ""' <<<"$payload" 2>/dev/null
)
[[ "$session" =~ ^[A-Za-z0-9_-]+$ ]] || exit 0
common_dir="$(git -C "$script_dir" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || exit 0
store="$common_dir/fdai-verify"
state="$store/$session"

log_event() { printf '%s\t%s\t%s\t%s\n' "$(date -u +%FT%TZ)" "$session" "$1" "$2" >>"$store/log.tsv"; }

# Print the worktree of this repository that contains a path; fail for any other place.
worktree_of() {
  local dir="$1" root common
  while [[ -n "$dir" && ! -d "$dir" ]]; do
    [[ "$dir" == */* ]] || return 1
    dir="${dir%/*}"
  done
  { read -r root; read -r common; } < <(
    git -C "${dir:-/}" rev-parse --path-format=absolute --show-toplevel --git-common-dir 2>/dev/null
  )
  [[ -n "$root" && "$common" == "$common_dir" ]] || return 1
  printf '%s\n' "$root"
}

is_code() {
  case "/$1" in
    */dist/* | */target/* | */node_modules/* | */generated/* | */vendor/*) return 1 ;;
    *.rs | *.sh | *.bash | *.py | *.js | *.cjs | *.mjs | *.jsx | *.ts | *.tsx | *.html | *.sql | *.tf | *.rego) return 0 ;;
  esac
  return 1
}

# Print "<hash> <path>" for each code file that differs from the shared history. Comparing content
# with the merge base keeps the result the same across commits, rebases, and merges of main.
snapshot() {
  local root="$1" base path files=()
  base="$(git -C "$root" merge-base HEAD refs/remotes/origin/main 2>/dev/null)" || base=HEAD
  while IFS= read -r -d '' path; do
    is_code "$path" || continue
    if [[ -f "$root/$path" ]]; then files+=("$path"); else printf 'deleted %s\n' "$path"; fi
  done < <(
    git -C "$root" diff --name-only --no-renames -z "$base" -- 2>/dev/null
    git -C "$root" ls-files --others --exclude-standard -z 2>/dev/null
  )
  [[ ${#files[@]} -gt 0 ]] || return 0
  paste -d' ' <(printf '%s\n' "${files[@]}" | git -C "$root" hash-object --no-filters --stdin-paths 2>/dev/null) \
    <(printf '%s\n' "${files[@]}")
}

# Succeed when this session created the worktree, so everything uncommitted there is its own work.
created_here() {
  local git_dir
  git_dir="$(git -C "$1" rev-parse --path-format=absolute --git-dir 2>/dev/null)" || return 1
  [[ -f "$state/started" && "$git_dir/commondir" -nt "$state/started" ]]
}

# Each worktree the session uses has a directory: root, seen (content that needs no test), and
# reported (content already reported once).
track() {
  local root="$1" edited="${2:-}" id
  id="$(printf '%s' "$root" | git hash-object --stdin)" || return 1
  place="$state/${id:0:16}"
  [[ ! -f "$place/seen" ]] || return 0
  mkdir -p "$place" || return 1
  printf '%s\n' "$root" >"$place/root"
  if created_here "$root"; then
    : >"$place/seen"
    return 0
  fi
  # The first sight of a worktree can be an edit: what was there before is not this session's work.
  snapshot "$root" | awk -v edited="$edited" '{ path = $0; sub(/^[^ ]+ /, "", path) } path != edited' >"$place/seen"
}

# Drop shell keywords, assignments, and wrappers that precede the real command in `words`.
strip_wrappers() {
  while [[ ${#words[@]} -gt 0 ]]; do
    case "${words[0]}" in
      [A-Za-z_]*=* | if | then | else | elif | do | while | until | '!' | '{' | time | command | exec | env | nohup | npx) ;;
      nice | timeout | ionice)
        while [[ "${words[1]:-}" =~ ^-|^[0-9.]+[smh]?$ ]]; do words=("${words[@]:1}"); done
        ;;
      uv) [[ "${words[1]:-}" == run ]] && words=("${words[@]:1}") ;;
      bash | sh | python | python3)
        while [[ "${words[1]:-}" =~ ^-[a-zA-Z]+$ && "${words[1]}" != -[cmn] ]]; do words=("${words[@]:1}"); done
        [[ "${words[1]:-}" == -m ]] && words=("${words[@]:1}")
        ;;
      *with-local-test-database.py) ;;
      *) break ;;
    esac
    words=("${words[@]:1}")
  done
}

# Succeed when one of the simple commands runs tests.
runs_tests() {
  local line words rest
  while IFS= read -r line; do
    IFS=$'\037' read -r -a words <<<"$line"
    strip_wrappers
    [[ ${#words[@]} -gt 0 ]] || continue
    rest=" ${words[*]:1} "
    # These only describe the tests.
    [[ "$rest" =~ \ (--no-run|--list|--help|--version|--collect-only|--co)\  ]] && continue
    case "${words[0]##*/}" in
      cargo) [[ "$rest" =~ \ (test|nextest)\  ]] && return 0 ;;
      pytest | vitest | jest | bats) return 0 ;;
      node) [[ "$rest" =~ \ --test|\.(test|check|spec)\.[cm]?js\  ]] && return 0 ;;
      npm | pnpm | yarn | bun | playwright | terraform | opa | go) [[ "$rest" =~ \ test(:[a-z:-]+)?\  ]] && return 0 ;;
      make) [[ "$rest" =~ \ (test|check|verify|validation)[a-z-]*\  && ! "$rest" =~ \ (-n|--dry-run)\  ]] && return 0 ;;
      verify.sh | run-all.sh | test-*.sh | test_*.sh | *_test.sh | *-test.sh | test_*.py) return 0 ;;
    esac
  done < <(split_commands "$1")
  return 1
}

# Succeed when a command starts something other than tools that only print files or remote results.
runs_something() {
  local line words
  while IFS= read -r line; do
    IFS=$'\037' read -r -a words <<<"$line"
    strip_wrappers
    case "${words[0]:-}" in
      "" | "(" | ")" | "}" | done | fi | for | cd | cat | tail | head | less | grep | rg | sed | awk | cut | sort | uniq | tr | wc) ;;
      ls | echo | printf | sleep | wait | jq | gh | git | cctx | tee) ;;
      *) return 0 ;;
    esac
  done < <(split_commands "$1")
  return 1
}

# Succeed when the exit code of a command is the result of its last test. The shell reports only the
# last command of a pipeline or list.
is_simple() {
  local text="${1//&&/}"
  text="${text//[0-9]>&[0-9]/}"
  text="${text//&>/}"
  [[ "$text" != *[\|\;\&]* && "$text" != *$'\n'* && ! "$text" =~ (^|[[:space:]])!  ]]
}

# Succeed when a finished test command passed. A simple command already reported success; the others
# need a visible result.
shows_pass() { # <simple|compound> <output>
  local output="$2" code='(rc|exit([ _]code)?)=|[[:alnum:]] (exit|exit code) |^(rc|exit|exit code)[: ]+'
  # A filter that matched nothing passes without testing anything.
  if ! grep -qE '(^|[^0-9.])[1-9][0-9]* passed' <<<"$output" &&
    grep -qE '\b0 passed;.* [1-9][0-9]* filtered out' <<<"$output"; then
    return 1
  fi
  [[ "$1" != simple ]] || return 0
  grep -qiE "($code)[1-9][0-9]*([[:space:]]|\$)" <<<"$output" && return 1
  grep -qE 'test result: FAILED|^error(\[|:)|(^|[^0-9.])[1-9][0-9]* (failed|failures?|errors?)\b|[Ff]ailed[:=] *[1-9]|^[[:space:]]*(FAIL|FAILED|not ok|✗|✘)([^[:alnum:]_]|$)|^(#|ℹ) fail [1-9]' <<<"$output" && return 1
  grep -qE '(^|[^0-9.])[1-9][0-9]* (tests? )?passed|checks? passed|^(#|ℹ) pass [1-9]|\bPASS(ED)?\b|test result: ok' <<<"$output" && return 0
  grep -qiE "($code)0([[:space:]]|\$)" <<<"$output"
}

# Succeed when the output carries the summary line of a test runner. This recognizes tests started
# through a shell function or a helper script.
shows_summary() {
  grep -qE '^ *(test result: ok\. [1-9]|(#|ℹ) pass [1-9]|(=+ )?[1-9][0-9]* passed|Tests +[1-9][0-9]* passed)' <<<"$1"
}

# Print the existing paths inside linked worktrees that a command names.
linked_paths() {
  local path
  grep -oE "(/[^[:space:]'\";|&()<>]*/|(^|[[:space:]'\"=]))\.claude/worktrees/[^/[:space:]'\";|&()<>]+" <<<"$1" |
    sed -E "s/^[[:space:]'\"=]+//" | sort -u | head -n 8 |
    while IFS= read -r path; do
      [[ "$path" == /* ]] || path="${common_dir%/.git}/$path"
      worktree_of "$path"
    done | sort -u
}

# Print the worktrees a test command covers: the linked ones it names, or else the current one.
targets_of() {
  local named
  named="$(linked_paths "$1")"
  if [[ -n "$named" ]]; then printf '%s\n' "$named"; else worktree_of "$cwd"; fi
}

# Record content as covered by a passing test.
accept() { # <file with a snapshot> <place>
  cat "$1" >>"$2/seen"
  [[ ! -s "$2/reported" ]] || log_event verified "$(wc -l <"$1")"
  : >"$2/reported"
}

on_test() { # <command or path> <task id when it runs in the background> <simple|compound>
  local root current
  while IFS= read -r root; do
    [[ -n "$root" ]] && track "$root" || continue
    current="$(mktemp "$place/snapshot.XXXXXX")" || continue
    snapshot "$root" >"$current"
    if [[ -n "$2" ]]; then
      mv "$current" "$place/task-$2"
      printf '%s\n' "$3" >"$place/kind-$2"
    else
      accept "$current" "$place"
      rm -f "$current"
    fi
  done < <(targets_of "$1")
}

on_tool() {
  local command output task path root kind=compound
  case "$tool" in
    Edit | Write | MultiEdit)
      path="$(field '.tool_input.file_path')"
      root="$(worktree_of "${path%/*}")" && track "$root" "${path#"$root"/}" && : >"$state/active"
      ;;
    Bash)
      command="$(field '.tool_input.command')"
      root="$(worktree_of "$cwd")" && track "$root" && : >"$state/active"
      if [[ "$command" == *.claude/worktrees/* ]]; then
        while IFS= read -r root; do track "$root" && : >"$state/active"; done < <(linked_paths "$command")
      fi
      task="$(field '.tool_response.backgroundTaskId')"
      output="$(field '.tool_response | if type == "object" then "\(.stdout // "")\n\(.stderr // "")" else tostring end')"
      if ! runs_tests "$command"; then
        [[ -z "$task" && "$command" =~ test|check ]] && shows_summary "$output" && runs_something "$command" || return 0
      elif is_simple "$command"; then
        kind=simple
      fi
      if [[ "$task" =~ ^[A-Za-z0-9_-]+$ ]]; then
        on_test "$command" "$task" "$kind"
      elif [[ -z "$task" ]]; then
        shows_pass "$kind" "$output" && on_test "$command" "" "$kind"
      fi
      ;;
    mcp__*test_run)
      output="$(field '.tool_response | tostring' | tr -d '\\')"
      [[ "$output" =~ \"failed\":0[,}] && "$output" =~ \"(passed|executed_files_count|cached_files_count)\":[1-9] ]] || return 0
      path="$(field '.tool_input.root')"
      cwd="${path:-$cwd}"
      on_test "$cwd" "" simple
      ;;
  esac
}

# A background test counts once its notice reports exit code 0. Fails while a test or an agent is
# still running, because its notice will start another turn.
settle_background_work() {
  local transcript receipt task dir notice output_file output running=0
  [[ -z "$(field '.background_tasks[]? | select((.type | test("subagent|teammate|workflow")) and .status == "running") | .id')" ]] || return 1
  transcript="$(field '.transcript_path')"
  for receipt in "$state"/*/task-*; do
    [[ -f "$receipt" ]] || continue
    dir="${receipt%/*}"
    task="${receipt##*/task-}"
    if [[ -n "$(field ".background_tasks[]? | select(.id == \"$task\" and .status == \"running\") | .id")" ]]; then
      running=1
      continue
    fi
    notice="$(grep -F -m1 "<task-id>$task</task-id>" "$transcript" 2>/dev/null)"
    if [[ -z "$notice" && ! -f "$dir/late-$task" ]]; then
      # The task has just ended and its notice is on the way: wait for it once.
      : >"$dir/late-$task" && running=1
      continue
    fi
    if [[ "$notice" == *"(exit code 0)"* ]]; then
      output_file="$(sed -nE 's/.*<output-file>([^<]*)<\/output-file>.*/\1/p' <<<"$notice" | head -n 1)"
      output=""
      [[ -f "$output_file" ]] && output="$(tail -c 200000 "$output_file")"
      shows_pass "$(cat "$dir/kind-$task" 2>/dev/null)" "$output" && accept "$receipt" "$dir"
    fi
    rm -f "$receipt" "$dir/kind-$task" "$dir/late-$task"
  done
  [[ "$running" -eq 0 ]]
}

on_stop() {
  local dir root untested="" count=0 shown
  # Only a turn that used the shell or edited a file is examined, and only once.
  [[ -f "$state/active" ]] || return 0
  if [[ "$(field '.stop_hook_active')" == "true" ]]; then
    rm -f "$state/active"
    return 0
  fi
  settle_background_work || return 0
  rm -f "$state/active"
  for dir in "$state"/*/; do
    dir="${dir%/}"
    root="$(cat "$dir/root" 2>/dev/null)"
    [[ -d "$root" ]] || continue
    shown="$(snapshot "$root" | grep -vxFf <(cat "$dir/seen" "$dir/reported" 2>/dev/null))" || continue
    # Without a record the same content would be reported again, so stay silent instead.
    { printf '%s\n' "$shown" >>"$dir/reported"; } 2>/dev/null || continue
    count=$((count + $(wc -l <<<"$shown")))
    untested+="$(sed -E "s|^[^ ]+ |  |" <<<"$shown")"$'\n'
  done
  [[ "$count" -gt 0 ]] || return 0
  log_event reported "$count"
  {
    echo "These code files changed after the last passing test in this session ($count):"
    head -n 12 <<<"${untested%$'\n'}"
    [[ "$count" -le 12 ]] || echo "  ... and $((count - 12)) more"
    cat <<'MESSAGE'
Before you finish, once:
- Run the narrowest test that covers them. Do not run a whole suite for this.
- If no test applies, or the work is deliberately unfinished, say plainly what is not verified.
- Check that every item of the request is done and that the same cause does not remain elsewhere.
This notice does not repeat for the same content.
MESSAGE
  } | jq -Rs '{decision: "block", reason: .}'
}

case "$event" in
  SessionStart)
    mkdir -p "$state" && [[ -f "$state/started" ]] || : >"$state/started"
    [[ -d "$store" ]] && find "$store" -mindepth 1 -maxdepth 1 -type d -mtime +14 -exec rm -rf {} + 2>/dev/null
    root="$(worktree_of "$cwd")" && track "$root"
    ;;
  PostToolUse) on_tool ;;
  Stop) on_stop ;;
esac
exit 0
