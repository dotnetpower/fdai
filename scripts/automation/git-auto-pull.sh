#!/usr/bin/env bash
# git-auto-pull.sh - fetch and, when safe, fast-forward the checked-out branch to its remote, so
# the primary checkout follows `main` while changes are made in linked worktrees.
#
# Usage:
#   git-auto-pull.sh              loop forever (the VS Code "git: auto-pull" folderOpen task)
#   git-auto-pull.sh --once       run one cycle and exit (the systemd user timer)
#   git-auto-pull.sh --install    install and start the timer for the primary checkout
#   git-auto-pull.sh --uninstall  stop the timer and remove its unit files
#
# The timer keeps running while VS Code is closed. The loop exits when the timer already watches
# the same checkout. Read the timer's log with: journalctl --user -u fdai-git-auto-pull
#
# Safe by design: it NEVER advances a checkout with changes to tracked files or one that is
# mid-rebase - in those cases it only reports and waits, so it cannot clobber in-progress work.
# Untracked files do not stop it: a fast-forward refuses to overwrite them on its own.
#
# Interval (seconds) via FDAI_AUTOPULL_INTERVAL (default 180); --install records it in the timer.
#
# Every remote call is bounded, because a black-holed origin makes an unbounded
# `git fetch` stall the loop for far longer than the declared interval.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -uo pipefail

interval="${FDAI_AUTOPULL_INTERVAL:-180}"
fetch_timeout="${FDAI_AUTOPULL_FETCH_TIMEOUT:-60}"
advance_timeout="${FDAI_AUTOPULL_ADVANCE_TIMEOUT:-120}"
unit="fdai-git-auto-pull"
unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"

usage() {
  echo "usage: git-auto-pull.sh [--once|--install|--uninstall]" >&2
  exit 2
}

sync_once() {
  local branch git_dir changed remote behind ahead fetch_status
  branch="$(git symbolic-ref --short HEAD 2>/dev/null || echo "")"
  git_dir="$(git rev-parse --git-dir 2>/dev/null || echo .git)"
  if [ -d "$git_dir/rebase-merge" ] || [ -d "$git_dir/rebase-apply" ]; then
    echo "[auto-pull] rebase in progress - skipping remote fetch."
    return
  fi
  if [ -z "$branch" ]; then
    echo "[auto-pull] no branch is checked out - skipping remote fetch."
    return
  fi
  if ! changed="$(git status --porcelain --untracked-files=no 2>/dev/null)"; then
    echo "[auto-pull] git status failed - skipping remote fetch."
    return
  fi
  if [ -n "$changed" ]; then
    echo "[auto-pull] tracked files have uncommitted changes - skipping remote fetch:"
    head -n 5 <<<"$changed"
    return
  fi
  if [ -f "$validation_lock" ] && command -v flock >/dev/null 2>&1 \
    && ! flock -n "$validation_lock" -c true; then
    echo "[auto-pull] centralized validation is active - skipping remote fetch."
    return
  fi
  # The default fetch head file is shared by every process on this Git common directory, so a
  # concurrent fetch could redirect this comparison or advance the branch onto an unrelated
  # ref. The per-branch remote-tracking ref this fetch writes cannot be reused that way.
  remote="refs/remotes/origin/$branch"
  GIT_TERMINAL_PROMPT=0 timeout "$fetch_timeout" git fetch --quiet origin \
    "+refs/heads/$branch:$remote" 2>/dev/null
  fetch_status=$?
  if [ "$fetch_status" -eq 124 ]; then
    echo "[auto-pull] fetch did not complete within ${fetch_timeout}s - retrying next cycle."
    return
  elif [ "$fetch_status" -ne 0 ]; then
    echo "[auto-pull] fetch of $branch failed (exit $fetch_status) - retrying next cycle."
    return
  fi
  behind="$(git rev-list --count "HEAD..$remote" 2>/dev/null || echo 0)"
  ahead="$(git rev-list --count "$remote..HEAD" 2>/dev/null || echo 0)"
  [ "$behind" -gt 0 ] || return 0
  if [ "$ahead" -gt 0 ]; then
    echo "[auto-pull] $branch has diverged ($ahead ahead, $behind behind) - skipping. Rebase manually after reviewing local commits."
    return
  fi
  echo "[auto-pull] $branch is $behind behind origin - fast-forwarding..."
  # The branch is strictly behind, so advancing is a fast-forward over the ref already
  # fetched. A `pull --rebase` here would re-enter the network and could be killed
  # mid-rebase, leaving the developer a half-finished rebase to clean up by hand.
  if timeout "$advance_timeout" git merge --ff-only --quiet "$remote"; then
    echo "[auto-pull] up to date."
  else
    echo "[auto-pull] fast-forward failed - resolve manually (git status)."
  fi
}

# Succeed when the installed timer is running for the given checkout.
timer_watches() {
  command -v systemctl >/dev/null 2>&1 || return 1
  systemctl --user is-active --quiet "$unit.timer" 2>/dev/null || return 1
  [ "$(systemctl --user show -p WorkingDirectory --value "$unit.service" 2>/dev/null)" = "$1" ]
}

install_timer() {
  local primary="$1" script
  script="$primary/scripts/automation/git-auto-pull.sh"
  if ! command -v systemctl >/dev/null 2>&1; then
    echo "[auto-pull] systemd is not available; use the VS Code task or run this script without arguments." >&2
    exit 1
  fi
  if ! [[ "$interval" =~ ^[1-9][0-9]*$ ]]; then
    echo "[auto-pull] FDAI_AUTOPULL_INTERVAL must be a whole number of seconds." >&2
    exit 2
  fi
  case "$primary$PATH" in
    *[\"\\%\$]*)
      echo "[auto-pull] cannot write a unit: the checkout path or PATH contains a special character." >&2
      exit 1
      ;;
  esac
  if ! grep -q -- '--once' "$script" 2>/dev/null; then
    echo "[auto-pull] '$script' does not support --once yet; update the primary checkout first." >&2
    exit 1
  fi
  mkdir -p "$unit_dir" || exit 1
  # PATH is recorded because Git credential helpers often live outside the systemd default.
  cat >"$unit_dir/$unit.service" <<UNIT || exit 1
[Unit]
Description=Fast-forward the FDAI primary checkout to origin

[Service]
Type=oneshot
WorkingDirectory=$primary
Environment="PATH=$PATH"
ExecStart=/usr/bin/env bash "$script" --once
Nice=10
UNIT
  cat >"$unit_dir/$unit.timer" <<UNIT || exit 1
[Unit]
Description=Keep the FDAI primary checkout current with origin

[Timer]
OnActiveSec=5s
OnUnitInactiveSec=${interval}s
AccuracySec=5s

[Install]
WantedBy=timers.target
UNIT
  systemctl --user daemon-reload && systemctl --user enable --quiet "$unit.timer" \
    && systemctl --user restart "$unit.timer" || exit 1
  echo "[auto-pull] timer installed: '$primary' every ${interval}s."
  echo "[auto-pull] log: journalctl --user -u $unit"
}

uninstall_timer() {
  systemctl --user disable --quiet --now "$unit.timer" 2>/dev/null
  rm -f "${unit_dir:?}/${unit:?}.timer" "${unit_dir:?}/${unit:?}.service"
  systemctl --user daemon-reload
  echo "[auto-pull] timer removed."
}

[ $# -le 1 ] || usage
mode="${1:-loop}"
case "$mode" in
  loop | --once | --install) ;;
  --uninstall)
    uninstall_timer
    exit
    ;;
  *) usage ;;
esac

toplevel="$(git rev-parse --show-toplevel 2>/dev/null || echo "")"
if [ -z "$toplevel" ]; then
  echo "[auto-pull] not a git repository; exiting."
  exit 0
fi
cd "$toplevel" || exit 0
git_common_dir="$(git rev-parse --path-format=absolute --git-common-dir)" || exit 1
validation_lock="$git_common_dir/fdai-validation-queue/lock"

case "$mode" in
  --install) install_timer "$(dirname "$git_common_dir")" ;;
  --once) sync_once ;;
  loop)
    echo "[auto-pull] watching '$toplevel' every ${interval}s (safe: no tracked changes only)."
    while true; do
      if timer_watches "$toplevel"; then
        echo "[auto-pull] the $unit timer already watches this checkout; exiting."
        exit 0
      fi
      sync_once
      sleep "$interval"
    done
    ;;
esac
