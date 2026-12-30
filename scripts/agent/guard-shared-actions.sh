#!/usr/bin/env bash
# guard-shared-actions.sh - Claude Code PreToolUse hook for the Bash tool.
#
# 1. Refuses to restart or stop the shared local services, or to replace their programs in the primary
#    checkout, unless this session holds the lock of shared-services.sh.
# 2. Refuses GitHub pull request, issue, and release text that holds a secret or a private name.
#
# Like guard-primary-checkout.sh it prevents accidents and is not a security boundary: a command hidden
# in another script is allowed. Exit 0 allows the command; exit 2 blocks it with the reason on stderr.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

payload="$(cat)"
case "$payload" in
  *fdai-console-v1* | *fdai-core-control-plane* | *fdai-operator-service* | *"gh "*) ;;
  *) exit 0 ;;
esac
command -v jq >/dev/null 2>&1 || exit 0
command_text="$(jq -r '.tool_input.command // empty' <<<"$payload" 2>/dev/null)" || exit 0
cwd="$(jq -r '.cwd // empty' <<<"$payload" 2>/dev/null)" || exit 0
session="$(jq -r '.session_id // empty' <<<"$payload" 2>/dev/null)" || exit 0
[[ -n "$command_text" ]] || exit 0

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
common_dir="$(git -C "$script_dir" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || exit 0
primary="$(dirname "$common_dir")"
lock="$common_dir/fdai-shared-services.lock"
# shellcheck source=scripts/agent/lib/split-commands.sh
source "$script_dir/lib/split-commands.sh" || exit 0

service='fdai-(console-v1|core-control-plane|operator-service)'

need_lock() {
  [[ "$(cat "$lock/session" 2>/dev/null)" != "$session" || -z "$session" ]] || return 0
  local holder="Nobody holds the lock now."
  [[ ! -d "$lock" ]] || holder="Another session holds it for '$(cat "$lock/topic" 2>/dev/null)' since $(cat "$lock/since" 2>/dev/null)."
  cat >&2 <<MESSAGE
BLOCKED: $1.
Every session and the user share the services on 5290, 8010 and 8014, so one session changes them at a
time, after a backup. $holder
Follow .github/skills/local-services-update/SKILL.md; the lock is taken with:
  scripts/agent/shared-services.sh begin <topic>
To test a build, run it from your own worktree on another port.
MESSAGE
  exit 2
}

check_text() {
  bash "$script_dir/check-private-content.sh" text || exit 2
}

dir="${cwd:-$PWD}"
while IFS= read -r line; do
  IFS=$'\037' read -r -a words <<<"$line"
  while [[ ${#words[@]} -gt 0 ]]; do
    case "${words[0]}" in
      [A-Za-z_]*=* | if | then | else | elif | do | while | until | '!' | '{' | time | command | exec | env | nohup | sudo) ;;
      timeout) words=("${words[@]:1}") ;;
      *) break ;;
    esac
    words=("${words[@]:1}")
  done
  [[ ${#words[@]} -gt 0 ]] || continue

  case "${words[0]}" in
    cd | pushd)
      case "${words[1]:-}" in
        /*) dir="${words[1]}" ;;
        "" | -* | *'$'* | '~'*) ;;
        *) dir="$dir/${words[1]}" ;;
      esac
      ;;
    systemctl)
      [[ " ${words[*]} " =~ \ (restart|try-restart|reload-or-restart|stop|kill|disable|mask)\  ]] || continue
      [[ "${words[*]}" =~ $service ]] && need_lock "this restarts or stops a shared local service"
      ;;
    cp | mv | install | ln | rsync)
      target="${words[-1]}"
      [[ "$target" == /* || "$target" == *'$'* ]] || target="$dir/$target"
      # A path that starts with a variable is taken for the primary checkout.
      [[ "$target" =~ ^(\$[^/]*|"$primary")/target/debug/($service)?$ ]] || continue
      [[ "${words[*]}" =~ $service ]] && need_lock "this replaces the program of a shared local service"
      ;;
    cargo)
      [[ "$(realpath -m -- "$dir" 2>/dev/null)" == "$primary" && " ${words[*]} " == *" build "* ]] || continue
      [[ "${words[*]}" =~ $service ]] && need_lock "this build overwrites the program of a shared local service"
      ;;
    gh)
      if [[ "${words[1]:-}" == api && " ${words[*]} " =~ \ (-f|-F|--field|--raw-field|--input) ]]; then
        check_text <<<"$command_text"
        for ((i = 2; i < ${#words[@]}; i++)); do
          case "${words[i]}" in
            --input) file="${words[i + 1]:-}" ;;
            --input=*) file="${words[i]#*=}" ;;
            *=@*) file="${words[i]#*=@}" ;;
            *) continue ;;
          esac
          [[ "$file" == /* ]] || file="$dir/$file"
          [[ ! -f "$file" ]] || check_text <"$file"
        done
        continue
      fi
      [[ "${words[1]:-}" =~ ^(pr|issue|release)$ && "${words[2]:-}" =~ ^(create|edit|comment|review|merge|close)$ ]] || continue
      check_text <<<"$command_text"
      for ((i = 3; i < ${#words[@]}; i++)); do
        case "${words[i]}" in
          -F | --body-file | --notes-file) file="${words[i + 1]:-}" ;;
          --body-file=* | --notes-file=*) file="${words[i]#*=}" ;;
          *) continue ;;
        esac
        [[ "$file" == /* ]] || file="$dir/$file"
        [[ ! -f "$file" ]] || check_text <"$file"
      done
      ;;
  esac
done < <(split_commands "$command_text")
exit 0
