#!/usr/bin/env bash
# shared-services.sh - one session at a time changes the shared local services (5290, 8010, 8014).
#
#   begin <topic> [--no-backup]   take the lock, then copy the programs and the database
#   end                           release the lock
#   status                        show who holds it and for how many minutes
#
# --no-backup is for a plain restart that changes no program and no data. The lock is a folder in the
# Git common directory, so all worktrees see it. A lock older than FDAI_SERVICES_LOCK_HOURS (3) belongs
# to a session that ended without releasing it and is replaced. guard-shared-services.sh reads it.
set -euo pipefail

common_dir="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --path-format=absolute --git-common-dir)"
primary="$(dirname "$common_dir")"
lock="$common_dir/fdai-shared-services.lock"
backup_root="${FDAI_ROLLBACK_DIR:-$HOME/.local/share/fdai-rollback}"
session="${CLAUDE_CODE_SESSION_ID:-shell-$(id -un)}"
hours="${FDAI_SERVICES_LOCK_HOURS:-3}"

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

# Called from a condition, where `set -e` does not apply, so every step returns its own failure.
back_up() {
  local folder program
  folder="$backup_root/$(date +%F-%H%M)-before-$1"
  mkdir -p "$folder" || return 1
  for program in fdai-console-v1 fdai-core-control-plane fdai-operator-service; do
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
    [[ "$topic" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || { echo "Usage: $0 begin <topic> [--no-backup]" >&2; exit 2; }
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
    rm -rf "$lock"
    echo "Released."
    ;;
  status) if [[ -d "$lock" ]]; then describe; else echo "Free."; fi ;;
  *) echo "Usage: $0 begin <topic> [--no-backup] | end | status" >&2; exit 2 ;;
esac
