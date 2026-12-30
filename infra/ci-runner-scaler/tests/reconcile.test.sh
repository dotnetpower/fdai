#!/usr/bin/env bash
# Behavior checks for reconcile.sh with stubbed az and curl. No network access.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
box="$(mktemp -d)"
trap 'rm -rf "$box"' EXIT
mkdir "$box/bin"

cat >"$box/bin/az" <<'STUB'
#!/usr/bin/env bash
name=""; args=("$@")
for i in "${!args[@]}"; do [[ "${args[$i]}" == "-n" ]] && name="${args[$((i + 1))]}"; done
case "$2" in
  list) cat "$CASE/vms.json" ;;
  get-instance-view) echo "PowerState/$(cat "$CASE/power/$name")" ;;
  start | deallocate)
    echo "$2 $name" >>"$CASE/actions"
    [[ " $* " == *" --no-wait "* ]] && echo "$name" >>"$CASE/no-wait"
    [[ -e "$CASE/fail/$name" ]] && { echo "SkuNotAvailable: no Spot capacity" >&2; exit 1; }
    exit 0 ;;
esac
STUB
cat >"$box/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo call >>"$CASE/github"
for arg in "$@"; do
  [[ "$arg" == @* ]] && cat "${arg#@}" >>"$CASE/auth"
  [[ "$arg" == *secret-token* ]] && echo leaked >>"$CASE/auth"
done
[[ -e "$CASE/github-down" ]] && exit 22
url="${*: -1}"
if [[ "$url" == */jobs\?* ]]; then
  id="${url%/jobs*}"; cat "$CASE/jobs-${id##*/}.json"
else
  cat "$CASE/runs.json"
fi
STUB
chmod +x "$box/bin/az" "$box/bin/curl"

setup() { # <power of vm1..vm8>
  CASE="$(mktemp -d -p "$box")"; export CASE
  mkdir "$CASE/power" "$CASE/fail"; : >"$CASE/actions"; : >"$CASE/github"
  local i=0 rows=() tier power
  for power in "$@"; do
    i=$((i + 1)); tier=baseline; ((i > 4)) && tier=demand
    echo "$power" >"$CASE/power/vm-$i"
    rows+=("{\"name\":\"vm-$i\",\"tier\":\"$tier\",\"hold\":null}")
  done
  (IFS=,; echo "[${rows[*]}]") >"$CASE/vms.json"
  runs 1
}
runs() { # <count of active docker runs>
  jq -n --argjson n "$1" '{workflow_runs: ([range($n) | {id: (. + 1), status: "in_progress", path: "wf/docker.yml", created_at: "2026-01-01T00:0\(.):00Z"}]
    + [{id: 90, status: "queued", path: "wf/other.yml", created_at: "2026-01-01T00:00:00Z"}, {id: 91, status: "completed", path: "wf/docker.yml", created_at: "2026-01-01T00:00:00Z"}])}' >"$CASE/runs.json"
  local i; for i in $(seq 1 "$1"); do jobs "$i" 0 0; done
}
jobs() { # <run> <queued> <in progress> [age seconds]
  local at; at="$(date -u -d "@$(($(date +%s) - ${4:-10}))" +%FT%TZ)"
  jq -n --argjson q "$2" --argjson b "$3" --arg at "$at" '{jobs: ([range($q) | {status: "queued", labels: ["fdai-ci-docker"], created_at: $at}]
    + [range($b) | {status: "in_progress", labels: ["fdai-ci-docker"], created_at: $at}]
    + [{status: "queued", labels: ["ubuntu-24.04"], created_at: $at}])}' >"$CASE/jobs-$1.json"
}
pass() { # <case> <expected exit> <expected actions, comma separated>
  local code=0
  PATH="$box/bin:$PATH" RESOURCE_GROUP=rg GITHUB_REPOSITORY=o/r RUNNER_LABEL=fdai-ci-docker WORKFLOW_PATHS=wf/docker.yml \
    PREWARM="${PREWARM:-0}" bash "$root/reconcile.sh" >"$CASE/log" 2>&1 || code=$?
  local got; got="$(sort "$CASE/actions" | paste -sd, -)"
  if [[ "$code" != "$2" || "$got" != "$3" ]]; then
    echo "FAIL $1: exit=$code want=$2; actions=[$got] want=[$3]"; cat "$CASE/log"; exit 1
  fi
  echo "ok   $1"
}
R=running D=deallocated

setup $R $R $R $R $D $D $D $D; pass "idle pool does nothing" 0 ""
setup $R $D $R stopped $D $D $D $D; pass "baseline VMs restart" 0 "start vm-2,start vm-4"
setup $R $R $R $R $D $D $D $D; jobs 1 2 4; pass "waiting jobs start that many demand VMs" 0 "start vm-5,start vm-6"
setup $R $R $R $R $D $D $D $D; jobs 1 2 1; pass "free baseline VMs absorb jobs first" 0 ""
setup $R $R $R $R $D $D $D $D; jobs 1 9 4; pass "demand is capped at four" 0 "start vm-5,start vm-6,start vm-7,start vm-8"
setup $R $R $R $R $D $D $D $D; jobs 1 1 1 900; pass "a stuck job overrides apparently free VMs" 0 "start vm-5"
grep -q "WARNING: 1 job(s) wait" "$CASE/log"
setup $R $R $R $R $R stopped $D $D; pass "self-stopped demand VM is deallocated" 0 "deallocate vm-6"
setup $R $R $R $R $D $D $D deallocating; jobs 1 5 4; pass "transitioning VM is left alone" 0 "start vm-5,start vm-6,start vm-7"
setup $R $D $R $R $D $D $D $D; touch "$CASE/fail/vm-2"; jobs 1 1 3; pass "no Spot capacity reports failure" 1 "start vm-2,start vm-5"
setup $R $D $R $R $D $D $D $D; touch "$CASE/github-down"; pass "GitHub outage still recovers baseline" 1 "start vm-2"
setup $R $D $R $R $D $D $D $D; jq '.[1].hold="true" | .[4].hold="true"' "$CASE/vms.json" >"$CASE/v" && mv "$CASE/v" "$CASE/vms.json"; jobs 1 1 3; pass "held VMs are never touched" 0 "start vm-6"
setup $R $R $R $R $R $R $R $R; pass "full pool skips GitHub" 0 ""; [[ ! -s "$CASE/github" ]]
setup $R $R $R $R $D $D $D $D; runs 6; pass "GitHub calls stay bounded" 0 ""; [[ "$(wc -l <"$CASE/github")" == 4 ]]
setup $R $R $R $R $D $D $D $D; PREWARM=3 pass "prewarm starts demand VMs" 0 "start vm-5,start vm-6,start vm-7"
setup $R $R $R $R $D $D $D $D; runs 6; jobs 6 1 4; MAX_JOB_LOOKUPS=20 pass "a larger lookup limit sees the newest run" 0 "start vm-5"
[[ ! -e "$CASE/no-wait" && ! -e "$CASE/auth" ]]
setup $R $R $R $R $D stopped $D $D; jobs 1 1 4; GITHUB_TOKEN=secret-token NO_WAIT=true pass "a watching caller authenticates and does not wait" 0 "deallocate vm-6,start vm-5"
[[ "$(sort -u "$CASE/auth")" == "Authorization: Bearer secret-token" && "$(wc -l <"$CASE/no-wait")" == 2 ]]
# The scheduled scaler and the workflow must watch the same workflows.
repo="$(cd "$root/../.." && pwd)"
demand="$repo/.github/workflows/ci-runner-demand.yml"
scheduled="$(sed -n '/variable "workflow_paths"/,/^}/p' "$root/variables.tf" | grep -o '\.github/workflows/[a-z-]*\.yml')"
watched="$(grep 'WORKFLOW_PATHS:' "$demand" | grep -o '\.github/workflows/[a-z-]*\.yml')"
names="$(while read -r path; do sed -n 's/^name: //p' "$repo/$path"; done <<<"$scheduled" | paste -sd, - | sed 's/,/, /g')"
if [[ "$scheduled" != "$watched" ]] || ! grep -qF "workflows: [$names]" "$demand"; then
  echo "FAIL workflow lists differ"; exit 1
fi
echo "ok   both callers watch the same workflows"
echo "all passed"
