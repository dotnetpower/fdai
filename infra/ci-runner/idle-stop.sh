#!/usr/bin/env bash
# Power off an on-demand runner that has had no job for IDLE_STOP_MINUTES.
# The guest cannot release its own Azure allocation: infra/ci-runner-scaler deallocates
# a demand VM once it reports the stopped state.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

marker="${IDLE_STOP_MARKER:-/run/fdai-ci-last-busy}"
minutes="${IDLE_STOP_MINUTES:?}"

unit="$(systemctl list-units --type=service --state=running --plain --no-legend 'actions.runner.*' | awk 'NR==1{print $1}')"
# Before registration completes there is nothing to drain, so restart the idle clock.
if [[ -z "$unit" ]] || pgrep -x Runner.Worker >/dev/null || [[ ! -e "$marker" ]]; then
  touch "$marker"
  exit 0
fi

idle_seconds=$(( $(date +%s) - $(stat -c %Y "$marker") ))
(( idle_seconds >= minutes * 60 )) || exit 0

# Going offline before the shutdown keeps GitHub from assigning a job to a dying host.
echo "idle for ${idle_seconds}s; powering off"
systemctl stop "$unit"
systemctl poweroff
