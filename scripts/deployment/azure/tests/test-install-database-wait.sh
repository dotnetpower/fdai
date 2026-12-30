#!/usr/bin/env bash
# The installer waits for a large database, but not for a job that never starts, and it keeps the Lifecycle Hub informed.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
fail() { echo "[test] FAIL: $1" >&2; exit 1; }
part() { # part <function>: its text in the installer, with any indentation
  awk -v f="$1" '!on && $0 ~ "^ *" f "\\(\\) \\{" { on = 1; match($0, /^ */); pad = substr($0, 1, RLENGTH) } on { print } on && $0 == pad "}" { exit }' deploy-console-azure.sh
}
for f in database_still_changing database_clock_start database_clock_stop aca_migration_progress wait_for_previous_aca_migration wait_for_aks_migration; do
  code="$(part "$f")"; [[ -n "$code" ]] || fail "no function $f"
  eval "$code"
done
source lib/az-common.sh
[[ "$FDAI_DB_JOB_SECS" -eq 14400 ]] || fail "time for a large database"
_CURRENT_STAGE=db_migrations RG=rg SUB_ID=sub K8S_NAMESPACE=fdai CAJ_MIGRATE_NAME=mig _DB_CLOCK_PID=""

# Azure Container Apps: "$W/polls" counts, "$W/running" says that the container runs.
az() {
  case "$*" in
    *"job start"*) echo exec-1 ;;
    *"job execution show"*) echo x >> "$W/polls"; [[ "$(wc -l < "$W/polls")" -lt "${DONE_AFTER:-3}" ]] && echo Running || echo Succeeded ;;
    *"job execution list"*) echo x >> "$W/lists"; [[ "$(wc -l < "$W/lists")" -ge 3 ]] || echo exec-0 ;;
    *replicas*) [[ -e "$W/running" ]] && s=Running || s=Terminated; echo "{\"value\":[{\"properties\":{\"containers\":[{\"runningState\":\"$s\",\"started\":true}]}}]}" ;;
  esac
}
export FDAI_ACA_POLL_DELAY=0.2 FDAI_DB_PROGRESS_SECS=0
start_aca() { _DB_JOB_SINCE=$SECONDS _DB_JOB_STARTED=0 _DB_JOB_NEXT=$SECONDS; FDAI_ACA_POLL_HOOK=aca_migration_progress run_aca_job_execution mig 100; }
touch "$W/running"
start_aca > "$W/out"
[[ "$ACA_JOB_STATUS" == Succeeded ]] && grep -q '^FDAI_STAGE_START=db_migrations$' "$W/out" || fail "a running job is waited for and reported"
rm "$W/running" "$W/polls"
FDAI_DB_START_SECS=0 DONE_AFTER=99 start_aca > "$W/out" 2>&1
[[ "$ACA_JOB_STATUS" == Running ]] && grep -q 'did not start' "$W/out" && ! grep -q FDAI_STAGE_START "$W/out" || fail "a job that never starts must not be waited for"
touch "$W/running"
wait_for_previous_aca_migration > "$W/out" || fail "the job of an earlier run ended"
[[ "$(grep -c 'earlier run is still changing' "$W/out")" -eq 2 ]] || fail "the job of an earlier run is waited for"
rm "$W/lists" "$W/running"
wait_for_previous_aca_migration > "$W/out" || fail "a job without a running container"
[[ ! -s "$W/out" ]] || fail "a job without a running container is not waited for"

# AKS
kubectl() { sed -n "$(( $(wc -l < "$W/k") + 1 ))p" "$W/states"; echo x >> "$W/k"; }
aks() { : > "$W/k"; printf '%s\n' "$@" > "$W/states"; wait_for_aks_migration mig > "$W/out"; }
aks '{"status":{"active":1}}' '{"status":{"active":1,"ready":1}}' '{"status":{"succeeded":1,"conditions":[{"type":"Complete","status":"True"}]}}' || fail "AKS job that ends"
grep -q '^FDAI_STAGE_START=db_migrations$' "$W/out" || fail "AKS progress"
aks '{"status":{"failed":3,"conditions":[{"type":"Failed","status":"True"}]}}' && fail "AKS job that failed"
FDAI_DB_START_SECS=0 aks '{"status":{"active":1}}' && fail "AKS job that never starts"

# A command without output: marks while it runs, nothing afterwards, and no program is left behind.
FDAI_DB_PROGRESS_SECS=0.2 database_clock_start > "$W/out"
pid="$_DB_CLOCK_PID"; sleep 0.7; database_clock_stop; n="$(wc -l < "$W/out")"
[[ "$n" -ge 2 ]] && ! kill -0 "$pid" 2>/dev/null || fail "marks of a silent command"
sleep 0.5; [[ "$(wc -l < "$W/out")" -eq "$n" ]] || fail "marks after the end"

# No short limit is left at the jobs that change the database.
[[ "$(grep -c 'replicaTimeout: \$secs' deploy-console-azure.sh)" -eq 2 ]] && grep -q 'activeDeadlineSeconds: \${FDAI_DB_JOB_SECS}' deploy-console-azure.sh || fail "limits of the jobs"
echo "[test] PASS: the installer waits for a large database."
