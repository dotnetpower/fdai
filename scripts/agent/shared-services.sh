#!/usr/bin/env bash
# shared-services.sh - one session at a time changes the shared local services (5290, 8010, 8014).
#
#   begin <topic> [--no-backup | --replace-anyway]
#                                 take the lock, then copy the programs and the database
#   end                           record what runs now, then release the lock
#   note <program> <commit>       record by hand which commit a running program was built from
#   status                        show who holds it and for how many minutes
#
# begin refuses when the commit of a running program is not part of HEAD, because the swap would remove
# the work of another session. --replace-anyway is for a way back that the user agreed to.
# --no-backup is for a plain restart that changes no program and no data. The lock is a folder in the
# Git common directory, so all worktrees see it. A lock older than FDAI_SERVICES_LOCK_HOURS (3) belongs
# to a session that ended without releasing it and is replaced. guard-shared-services.sh reads it.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

common_dir="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --path-format=absolute --git-common-dir)"
primary="$(dirname "$common_dir")"
worktree="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
lock="$common_dir/fdai-shared-services.lock"
backup_root="${FDAI_ROLLBACK_DIR:-$HOME/.local/share/fdai-rollback}"
session="${CLAUDE_CODE_SESSION_ID:-shell-$(id -un)}"
hours="${FDAI_SERVICES_LOCK_HOURS:-3}"

programs=(fdai-console-v1 fdai-core-control-plane fdai-operator-service)
# One line per program: name, checksum, commit it was built from.
running="$common_dir/fdai-shared-services.running"

read_lock() { cat "$lock/$1" 2>/dev/null || true; }
# Minutes since the time that `since` shows; the folder stands in while a new lock is still being written.
held_minutes() {
  local taken
  taken="$(stat -c %Y "$lock/since" 2>/dev/null || stat -c %Y "$lock" 2>/dev/null || date +%s)"
  echo $((($(date +%s) - taken) / 60))
}
describe() {
  echo "held for '$(read_lock topic)' since $(read_lock since) ($(held_minutes) min ago) by session $(read_lock session)"
}

take_lock() {
  if ! mkdir "$lock" 2>/dev/null; then
    if [[ "$(read_lock session)" == "$session" ]]; then
      echo "This session already holds the lock ($(read_lock topic))."
    elif [[ -n "$(find "$lock" -maxdepth 0 -mmin "+$((hours * 60))")" ]]; then
      echo "Replacing an abandoned lock: $(describe)"
      rm -rf "$lock"
      mkdir "$lock" || return 1
    else
      echo "BLOCKED: $(describe). Wait for it to end; do not remove it." >&2
      return 1
    fi
  fi
  printf '%s\n' "$session" >"$lock/session"
  printf '%s\n' "$1" >"$lock/topic"
  date '+%F %T %Z' >"$lock/since"
}

checksum() { sha256sum "$1" 2>/dev/null | cut -d' ' -f1 || true; }
recorded_commit() { awk -v p="$1" -v s="$2" '$1 == p && $2 == s { print $3 }' "$running" 2>/dev/null || true; }

# A program that another session put there shows up as an unknown checksum or as a commit outside HEAD.
check_running() {
  local program sum commit bad=0
  # On a computer that never recorded anything there is nothing to compare with.
  [[ -f "$running" ]] || return 0
  for program in "${programs[@]}"; do
    [[ -f "$primary/target/debug/$program" ]] || continue
    sum="$(checksum "$primary/target/debug/$program")"
    commit="$(recorded_commit "$program" "$sum")"
    if [[ -z "$commit" ]]; then
      echo "$program: nobody recorded which commit runs. Ask the session that made the newest folder in $backup_root, then use 'note'." >&2
      bad=1
    elif ! git -C "$worktree" merge-base --is-ancestor "$commit" HEAD 2>/dev/null; then
      echo "$program runs ${commit:0:10}, which HEAD does not contain. Merge it first:" >&2
      git -C "$worktree" log --oneline -5 "HEAD..$commit" >&2 2>/dev/null || true
      bad=1
    fi
  done
  return "$bad"
}

# Only a program that equals the build of this worktree is known to come from its HEAD.
record_running() {
  local program sum commit tmp
  tmp="$(mktemp "$running.XXXXXX")"
  for program in "${programs[@]}"; do
    sum="$(checksum "$primary/target/debug/$program")"
    [[ -n "$sum" ]] || continue
    if [[ "$sum" == "$(checksum "$worktree/target/debug/$program")" && "$worktree" != "$primary" ]]; then
      commit="$(git -C "$worktree" rev-parse HEAD)"
    else
      commit="$(recorded_commit "$program" "$sum")"
    fi
    if [[ -n "$commit" ]]; then
      echo "$program $sum $commit" >>"$tmp"
    else
      echo "$program: its commit is unknown, because it is not the build of this worktree." >&2
    fi
  done
  mv "$tmp" "$running"
}

# Called from a condition, where `set -e` does not apply, so every step returns its own failure.
back_up() {
  local folder program
  folder="$backup_root/$(date +%F-%H%M)-before-$1"
  mkdir -p "$folder" || return 1
  for program in "${programs[@]}"; do
    [[ ! -f "$primary/target/debug/$program" ]] || cp -p "$primary/target/debug/$program" "$folder/" || return 1
  done
  program="$primary/tools/fdai-code-analyzer/target/release/fdai-code-analyzer"
  [[ ! -f "$program" ]] || cp -p "$program" "$folder/" || return 1
  # shellcheck disable=SC2016 # The variables belong to the container.
  docker exec fdai-postgres sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Fc' >"$folder/fdai.dump" ||
    { echo "The database dump failed." >&2; return 1; }
  [[ -s "$folder/fdai.dump" ]] || { echo "The database dump is empty." >&2; return 1; }
  (cd "$folder" && sha256sum -- * >"$sums_tmp" && mv "$sums_tmp" SHA256SUMS) || return 1
  cat >"$folder/README.md" <<TEXT
State before "$1", $(date '+%F %H:%M %Z').
Way back: copy each program beside its target, then mv it over:
- fdai-console-v1, fdai-core-control-plane, fdai-operator-service to $primary/target/debug/
- fdai-operator-service also to ~/.local/bin/
- fdai-code-analyzer to $primary/tools/fdai-code-analyzer/target/release/
Then restart fdai-operator-service, fdai-core-control-plane, fdai-console-v1.
fdai.dump is the whole database. Restoring it loses everything written since, so ask the user first.
TEXT
  echo "Backup: $folder"
}

case "${1:-}" in
  begin)
    topic="${2:-}"
    [[ "$topic" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || { echo "Usage: $0 begin <topic> [--no-backup | --replace-anyway]" >&2; exit 2; }
    if [[ -z "${3:-}" ]] && ! check_running; then
      echo "BLOCKED: this swap could remove the work of another session. Ask it, or the user." >&2
      exit 1
    fi
    take_lock "$topic" || exit 1
    if [[ "${3:-}" != "--no-backup" ]]; then
      sums_tmp="$(mktemp)"
      if ! back_up "$topic"; then
        rm -rf "$lock"
        echo "BLOCKED: the backup failed, so the lock was released." >&2
        exit 1
      fi
    fi
    echo "Locked for this session. Run '$0 end' when the check on the real address is done."
    ;;
  end)
    [[ -d "$lock" ]] || { echo "No lock."; exit 0; }
    [[ "$(read_lock session)" == "$session" ]] || { echo "BLOCKED: $(describe)." >&2; exit 1; }
    record_running
    rm -rf "$lock"
    echo "Released."
    ;;
  note)
    [[ " ${programs[*]} " == *" ${2:-} "* && -n "${3:-}" ]] || { echo "Usage: $0 note <program> <commit>" >&2; exit 2; }
    commit="$(git -C "$worktree" rev-parse --verify --quiet "$3^{commit}")" || { echo "No commit $3." >&2; exit 2; }
    tmp="$(mktemp "$running.XXXXXX")"
    awk -v p="$2" '$1 != p' "$running" >"$tmp" 2>/dev/null || true
    echo "$2 $(checksum "$primary/target/debug/$2") $commit" >>"$tmp"
    mv "$tmp" "$running"
    ;;
  status)
    if [[ -d "$lock" ]]; then describe; else echo "Free."; fi
    check_running && echo "HEAD contains everything that runs." || true
    ;;
  *) echo "Usage: $0 begin <topic> [--no-backup | --replace-anyway] | end | note <program> <commit> | status" >&2; exit 2 ;;
esac
