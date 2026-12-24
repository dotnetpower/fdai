#!/usr/bin/env bash
# guard-primary-checkout.sh - Claude Code PreToolUse hook for the Bash tool.
#
# The primary checkout is shared by every session and runs the local services, so it only follows
# `main`. This hook refuses Git commands that would commit there, switch it to another branch, or
# discard changes another session left in it. Linked worktrees and other repositories are untouched.
#
# It prevents accidents and is not a security boundary: a command that hides its directory in a
# variable, or runs Git from inside another script, is allowed. .githooks/pre-commit still refuses
# the commit itself, whichever tool runs it.
#
# Input: the hook payload on stdin. Exit 0 allows the command; exit 2 blocks it and returns the
# reason on stderr. Override one command by prefixing it with FDAI_ALLOW_PRIMARY_WRITE=1.
set -uo pipefail

payload="$(cat)"
case "$payload" in
  *git*) ;;
  *) exit 0 ;;
esac
if ! command -v jq >/dev/null 2>&1; then
  echo "guard-primary-checkout: jq is not installed; the command was not checked." >&2
  exit 0
fi
command_text="$(jq -r '.tool_input.command // empty' <<<"$payload" 2>/dev/null)" || exit 0
cwd="$(jq -r '.cwd // empty' <<<"$payload" 2>/dev/null)" || exit 0
[[ -n "$command_text" ]] || exit 0
cwd="${cwd:-$PWD}"

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
own_common_dir="$(git -C "$script_dir" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || exit 0

# Split the command into one simple command per line, with \037 between words. Quoted text stays
# inside its word and heredoc bodies are dropped, so a commit message that mentions a Git command
# is never read as one. Parentheses are printed alone so that `cd` in a subshell stays there.
split_commands() {
  awk '
    function end_word() {
      if (has) {
        if (skip) skip = 0
        else { line = line (words++ ? "\037" : "") word }
      }
      word = ""; has = 0
    }
    function end_command() { end_word(); skip = 0; if (words) print line; line = ""; words = 0 }
    BEGIN { quote = ""; first = 1; last = 0 }
    first <= last {
      text = $0
      if (strip[first]) sub(/^\t+/, "", text)
      if (text == delimiter[first]) first++
      next
    }
    {
      size = length($0); continued = 0
      for (i = 1; i <= size; i++) {
        c = substr($0, i, 1)
        if (quote == "\047") { if (c == quote) quote = ""; else word = word c; continue }
        if (quote == "\"") {
          if (c == "\\") { i++; word = word substr($0, i, 1) }
          else if (c == quote) quote = ""
          else word = word c
          continue
        }
        if (c == "\\") {
          if (i == size) continued = 1
          else { i++; word = word substr($0, i, 1); has = 1 }
        } else if (c == "\047" || c == "\"") { quote = c; has = 1 }
        else if (c == " " || c == "\t") end_word()
        else if (c == "#" && !has) break
        else if (c == "(" || c == ")") { end_command(); print c }
        else if (c == "&" && substr($0, i + 1, 1) == ">") end_word()
        else if (c == ";" || c == "&" || c == "|" || c == "`") end_command()
        else if (substr($0, i, 3) == "<<<") { end_word(); i += 2; skip = 1 }
        else if (substr($0, i, 2) == "<<") {
          end_word(); i += 2; tabs = 0
          if (substr($0, i, 1) == "-") { tabs = 1; i++ }
          while (substr($0, i, 1) ~ /[ \t]/) i++
          name = ""
          while (i <= size && substr($0, i, 1) !~ /[ \t;&|()<>]/) { name = name substr($0, i, 1); i++ }
          i--
          gsub(/[\047"\\]/, "", name)
          last++; delimiter[last] = name; strip[last] = tabs
        } else if (c == ">" || c == "<") {
          if (word ~ /^[0-9]+$/) { word = ""; has = 0 }
          end_word()
          while (substr($0, i + 1, 1) ~ /[>&|]/) i++
          skip = 1
        } else { word = word c; has = 1 }
      }
      if (quote != "") word = word " "
      else if (!continued) end_command()
    }
    END { end_command() }
  ' <<<"$1"
}

# Resolve a directory the way the shell would; print nothing when it cannot be known statically.
resolve_dir() {
  local base="$1" target="$2"
  # shellcheck disable=SC2088 # The tilde is literal text from the inspected command.
  case "$target" in
    "~") target="$HOME" ;;
    "~/"*) target="$HOME/${target:2}" ;;
  esac
  case "$target" in
    "" | - | *'$'*) return 0 ;;
    /*) printf '%s' "$target" ;;
    *) [[ -n "$base" ]] && printf '%s/%s' "$base" "$target" ;;
  esac
  return 0
}

is_primary_checkout() {
  local git_dir common_dir
  [[ -n "$1" && -d "$1" ]] || return 1
  git_dir="$(git -C "$1" rev-parse --path-format=absolute --git-dir 2>/dev/null)" || return 1
  common_dir="$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || return 1
  [[ "$git_dir" == "$common_dir" && "$common_dir" == "$own_common_dir" ]]
}

has_arg() {
  local pattern="$1" arg
  shift
  for arg in "$@"; do
    [[ "$arg" == "--" ]] && return 1
    [[ "$arg" =~ ^($pattern)$ ]] && return 0
  done
  return 1
}

# Succeed when `git <subcommand> <args>` may run in the primary checkout.
allowed_in_primary() {
  local subcommand="$1" arg
  shift
  case "$subcommand" in
    commit) has_arg '--dry-run' "$@" ;;
    merge) has_arg '--ff-only|--abort|--quit' "$@" ;;
    rebase | cherry-pick | revert | am) has_arg '--abort|--quit' "$@" ;;
    pull) has_arg '--ff-only' "$@" && ! has_arg '-r|--rebase(=.*)?|--autostash' "$@" ;;
    checkout | switch)
      # Returning to main is the only branch change; every other form moves or overwrites files.
      [[ $# -gt 0 ]] || return 0
      local target=""
      for arg in "$@"; do
        case "$arg" in
          -q | --quiet) ;;
          main) target="main" ;;
          *) return 1 ;;
        esac
      done
      [[ "$target" == "main" ]]
      ;;
    restore) has_arg '-S|--staged' "$@" && ! has_arg '-W|--worktree|-SW|-WS' "$@" ;;
    reset)
      # Only unstaging is allowed: no mode flag, and no commit other than HEAD.
      for arg in "$@"; do
        case "$arg" in
          --) return 0 ;;
          -q | --quiet | HEAD) ;;
          *) return 1 ;;
        esac
      done
      ;;
    clean) has_arg '-[a-zA-Z]*n[a-zA-Z]*|--dry-run' "$@" ;;
    stash) [[ "${1:-}" == "list" || "${1:-}" == "show" ]] ;;
    *) return 0 ;;
  esac
}

block() {
  cat >&2 <<MESSAGE
BLOCKED: 'git $1' in the primary checkout ($2).
Other sessions share this checkout and the local services run from it. It only follows main.
- To change files, work in your own worktree:
    git fetch origin && git worktree add --no-track -b <type>/<topic> .claude/worktrees/<topic> origin/main
- To update this checkout: git pull --ff-only
- Uncommitted changes here may belong to another session. Do not discard, stash, or move them.
If the user explicitly asked for this exact command here, prefix it with FDAI_ALLOW_PRIMARY_WRITE=1.
MESSAGE
  exit 2
}

dir="$cwd"
dir_stack=()
while IFS= read -r line; do
  if [[ "$line" == "(" ]]; then
    dir_stack+=("$dir")
    continue
  elif [[ "$line" == ")" ]]; then
    if [[ ${#dir_stack[@]} -gt 0 ]]; then
      dir="${dir_stack[-1]}"
      unset 'dir_stack[-1]'
    fi
    continue
  fi
  IFS=$'\037' read -r -a words <<<"$line"

  # Drop shell keywords, assignments, and wrappers that precede the real command.
  override=0
  while [[ ${#words[@]} -gt 0 ]]; do
    case "${words[0]}" in
      FDAI_ALLOW_PRIMARY_WRITE=1) override=1 ;;
      [A-Za-z_]*=*) ;;
      if | then | else | elif | do | while | until | '!' | '{' | time | command | exec | env | nohup) ;;
      timeout)
        words=("${words[@]:1}")
        while [[ "${words[0]:-}" == -* ]]; do words=("${words[@]:1}"); done
        ;;
      *) break ;;
    esac
    words=("${words[@]:1}")
  done
  [[ ${#words[@]} -gt 0 ]] || continue

  case "${words[0]}" in
    cd | pushd)
      target="${words[1]:-$HOME}"
      [[ "$target" == "--" ]] && target="${words[2]:-$HOME}"
      dir="$(resolve_dir "$dir" "$target")"
      continue
      ;;
    git | */git) ;;
    *) continue ;;
  esac

  git_dir="$dir"
  words=("${words[@]:1}")
  while [[ "${words[0]:-}" == -* ]]; do
    case "${words[0]}" in
      -C)
        git_dir="$(resolve_dir "$git_dir" "${words[1]:-}")"
        words=("${words[@]:2}")
        ;;
      -c | --git-dir | --work-tree | --namespace) words=("${words[@]:2}") ;;
      *) words=("${words[@]:1}") ;;
    esac
  done
  [[ ${#words[@]} -gt 0 && "$override" -eq 0 ]] || continue

  if ! allowed_in_primary "${words[@]}" && is_primary_checkout "$git_dir"; then
    block "${words[0]}" "$git_dir"
  fi
done < <(split_commands "$command_text")

exit 0
