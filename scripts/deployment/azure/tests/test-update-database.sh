#!/usr/bin/env bash
# Mock suite for the database part of update-console-azure.sh: the check, its result, the disk of a managed server, and
# what happens when the job stops. test-database-guard.sh runs the check itself against a real PostgreSQL.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT
# shellcheck source=update-console-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-console-mocks.sh"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 FDAI_SKIP_M365_MAIL_APP=1 FDAI_SKIP_MAIL_LOGIC_APP=1
OUT="$TMPDIR_TEST/oai.out"
MANAGED=psql-mock.postgres.database.azure.com

has() { grep -qF -- "$1" "$OUT" || oai_fail "missing: $1"; }
hasnt() { ! grep -qF -- "$1" "$OUT" || oai_fail "unexpected: $1"; }
called() { grep -qE -- "$1" "$MOCK_LOG" || oai_fail "not called: $1"; }
not_called() { ! grep -qE -- "$1" "$MOCK_LOG" || oai_fail "called: $1"; }
result() { # result <jq condition>
  sed -n 's/^FDAI_DATABASE_JSON=//p' "$OUT" | tail -n 1 | jq -e "$1" >/dev/null || oai_fail "result does not match: $1"
}
job_env() { jq -r --arg n "$1" '.properties.template.containers[0].env[] | select(.name == $n) | .value // empty' "$STATE_DIR/last_job.json"; }
fresh() { old_images; rm -f "$STATE_DIR/last_job.json" "$STATE_DIR/pg_disk" "$STATE_DIR/job_exists"; }
line() { printf '2026-01-01T00:00:00Z stdout F FDAI_DATABASE_JSON=%s' "$1"; }

echo "[test] 1. A preview reads the disk of a managed server and starts no job"
fresh
MOCK_DB_HOST="$MANAGED" oai_run 0 --dry-run
result '.mode == "plan" and .managed and .disk_gb == 32 and .free_mb == 20000 and .autogrow'
not_called "containerapp job (start|delete)|acr import|flexible-server update"
result '.backup_command == null'

echo "[test] 1b. A preview of a database in the installation itself holds a backup command without the password"
fresh
oai_run 0 --dry-run
result '.managed == false and (.backup_command | startswith("az containerapp exec -g ") and contains("-n pg --command") and contains("fdai-manual.dump") and (contains(":pass") | not))'
has "No Azure resources were modified"

echo "[test] 2. A preview with the check runs one job in check mode and deletes it"
fresh
MOCK_DB_HOST="$MANAGED" MOCK_DB_LOG="$(line '{"mode":"check","result":"ok","pending":2,"need_mb":10}')" oai_run 0 --dry-run --check-database
result '.mode == "check" and .result == "ok" and .managed and .disk_gb == 32'
[[ "$(job_env FDAI_DB_GUARD)" == check && "$(job_env FDAI_DB_FREE_MB)" == 20000 && "$(job_env FDAI_DB_RESERVE_MB)" == 5120 && -z "$(job_env FDAI_DB_ACCEPT | grep -v '^0$')" ]] || oai_fail "settings of the check job"
called "acr import .*fdai-pg-migrator"
called "containerapp job delete"
not_called "acr import .*fdai-console|containerapp update|flexible-server update"
hasnt "No Azure resources were modified"
fresh
MOCK_DB_LOG="nothing useful" oai_run 1 --dry-run --check-database
has "the result could not be read"
oai_run 2 --yes --check-database

# A person who stops the check leaves no job behind. A job that already changes the database is never deleted.
for mode in check update; do
  fresh
  : > "$MOCK_LOG"
  args=(--dry-run --check-database)
  [[ "$mode" == check ]] || args=(--yes)
  MOCK_JOB_STATUS=Running FDAI_MIGRATION_POLL_INTERVAL=1 bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock "${args[@]}" > "$OUT" 2>&1 < /dev/null &
  pid=$!
  for _ in $(seq 1 600); do grep -q "job execution show" "$MOCK_LOG" && break; sleep 0.2; done
  kill -TERM "$pid"
  rc=0; wait "$pid" || rc=$?
  [[ "$rc" -eq 143 ]] || oai_fail "a stopped $mode ended with $rc"
  if [[ "$mode" == check ]]; then called "containerapp job delete .*update-migrate"; else not_called "containerapp job delete .*update-migrate"; fi
done

echo "[test] 3. A blocked database changes no app, and the reason reaches the output"
fresh
MOCK_JOB_STATUS=Failed MOCK_DB_LOG="$(line '{"mode":"update","result":"blocked","reason":"data_conflict","table":"orders","rule":"orders_code","file":"2_add.sql"}')" oai_run 3 --yes
has "ERROR: The database was not changed, because stored rows do not fit a rule of the new version (table orders, rule orders_code, file 2_add.sql)."
[[ "$(job_env FDAI_DB_GUARD)" == update ]] || oai_fail "an update must run the check"
called "containerapp job delete"
not_called "containerapp update"

echo "[test] 4. The log of a closed network comes from the workspace"
fresh
MOCK_LOG_CUSTOMER=11111111-2222-3333-4444-555555555555 MOCK_JOB_STATUS=Failed \
  MOCK_DB_WORKSPACE_ROWS='{"tables":[{"rows":[["FDAI_DATABASE_JSON={\"mode\":\"update\",\"result\":\"blocked\",\"reason\":\"running\"}"]]}]}' oai_run 3 --yes
has "another change of the same database is still running"

echo "[test] 5. Too little space names the next disk size, and the update enlarges the disk on request"
fresh
full='{"mode":"update","result":"blocked","reason":"disk","need_mb":40000,"free_mb":6000,"reserve_mb":5120}'
MOCK_DB_HOST="$MANAGED" MOCK_DB_FREE_MB=6000 MOCK_JOB_STATUS=Failed MOCK_DB_LOG="$(line "$full")" oai_run 3 --yes
result '.grow_to_gb == 128 and .disk_gb == 32'
has "--grow-database-disk 128"
not_called "--storage-size"
fresh
MOCK_DB_HOST="$MANAGED" MOCK_DB_FREE_MB=6000 MOCK_DB_LOG="$(line '{"mode":"check","result":"ok"}')" oai_run 0 --dry-run --check-database --grow-database-disk 128
[[ "$(job_env FDAI_DB_FREE_MB)" == $((6000 + 96 * 1024)) ]] || oai_fail "the check must count the space that the update adds"
not_called "--storage-size"
fresh
MOCK_DB_HOST="$MANAGED" MOCK_DB_FREE_MB=6000 MOCK_DB_LOG="$(line '{"mode":"update","result":"updated","applied":2}')" oai_run 0 --yes --grow-database-disk 128
called "flexible-server update .*--storage-size 128 --yes"
[[ "$(job_env FDAI_DB_FREE_MB)" == $((6000 + 96 * 1024)) ]] || oai_fail "the update must count the added space"
result '.result == "updated" and .disk_gb == 128'
fresh
MOCK_DB_HOST="$MANAGED" MOCK_GROW_DENIED=1 oai_run 1 --yes --grow-database-disk 64
has "Azure did not enlarge the disk"
not_called "containerapp job start|containerapp update"
fresh
oai_run 1 --yes --grow-database-disk 64
has "works only for Azure Database for PostgreSQL"
oai_run 2 --yes --grow-database-disk 33

echo "[test] 6. Removing data needs a decision, which reaches the job"
fresh
MOCK_JOB_STATUS=Failed MOCK_DB_LOG="$(line '{"mode":"update","result":"blocked","reason":"needs_consent","removes":[{"table":"notes","how":"drop","rows":3}],"breaks_old":["notes"]}')" oai_run 3 --yes
has "notes (3 rows)"
has "--accept-database-changes"
fresh
MOCK_DB_LOG="$(line '{"mode":"update","result":"updated","backup":"done"}')" oai_run 0 --yes --accept-database-changes
[[ "$(job_env FDAI_DB_ACCEPT)" == 1 ]] || oai_fail "the decision did not reach the job"
has "Verified: the database was copied"

fresh
full='{"mode":"update","result":"blocked","reason":"no_backup","backup":"no_room","free_mb":900,"backup_mb":600,"need_mb":100,"reserve_mb":512}'
MOCK_JOB_STATUS=Failed MOCK_DB_LOG="$(line "$full")" oai_run 3 --yes
[[ "$(job_env FDAI_DB_NO_BACKUP)" == 0 ]] || oai_fail "a run without a decision must need a backup"
has "900 MiB free, 1212 MiB needed"
has "--without-database-backup"
fresh
MOCK_JOB_STATUS=Failed MOCK_DB_LOG="$(line "$(jq -c '. + {removes: [{table: "notes", how: "drop"}]}' <<<"$full")")" oai_run 3 --yes --accept-database-changes
has "does not run without a backup"
fresh
MOCK_DB_LOG="$(line '{"mode":"update","result":"updated","backup":"no_room"}')" oai_run 0 --yes --without-database-backup
[[ "$(job_env FDAI_DB_NO_BACKUP)" == 1 ]] || oai_fail "the decision about the backup did not reach the job"
has "WARNING: the database was updated without a backup"
fresh
MOCK_DB_LOG="$(line '{"mode":"check","result":"ok","backup":"no_room"}')" oai_run 0 --dry-run --check-database --without-database-backup
has "WARNING: the database will be updated without a backup"

fresh
MOCK_DB_LOG="$(line '{"mode":"update","result":"updated","pending":0,"applied":0}')" oai_run 0 --yes
hasnt "needs no change"
hasnt "is backed up|was backed up"
fresh
MOCK_DB_LOG="$(line '{"mode":"check","result":"ok","pending":0}')" oai_run 0 --dry-run --check-database
has "The database needs no change. The update still keeps a copy of it first."
fresh
MOCK_DB_LOG="$(line '{"mode":"update","result":"updated","pending":1,"applied":1,"backup":"done"}')" oai_run 0 --yes
hasnt "needs no change"

echo "[test] 7. A change that fails in the middle keeps the apps and says that the next update continues"
fresh
MOCK_JOB_STATUS=Failed MOCK_DB_LOG="$(line '{"mode":"update","result":"failed","reason":"busy","file":"3_x.sql","applied":1}')" oai_run 1 --yes
has "the next update continues at this change"
not_called "containerapp update"
fresh
MOCK_JOB_STATUS=Failed MOCK_DB_LOG="something else went wrong" oai_run 1 --yes
has "something else went wrong"
fresh
MOCK_JOB_STATUS=Stopped oai_run 1 --yes
has "the database job was stopped before it finished"
has '"reason":"stopped"'
not_called "containerapp update"

echo "[test] 8. AKS: the same check, result and decision"
for d in core-control-plane operator-service console-v1; do printf '%s' "custacr123.azurecr.io/fdai-${d}:1.2.0" > "$STATE_DIR/k8s_fdai-${d}"; done
rm -f "$STATE_DIR/k8s_job_applied"
export MOCK_MODE=aks
MOCK_DB_LOG='FDAI_DATABASE_JSON={"mode":"check","result":"ok"}' oai_run 0 --dry-run --check-database
grep -q '{ name: FDAI_DB_GUARD, value: "check" }' "$STATE_DIR/last_k8s_apply.yaml" || oai_fail "AKS check job settings"
grep -q '{ name: FDAI_DB_FREE_MB, value: "20000" }' "$STATE_DIR/last_k8s_apply.yaml" || oai_fail "AKS check job space"
called "delete job fdai-update-migrate"
not_called "set image"
rm -f "$STATE_DIR/k8s_job_applied"
MOCK_K8S_JOB_STATE=failed MOCK_DB_LOG='FDAI_DATABASE_JSON={"mode":"update","result":"blocked","reason":"structure_conflict","table":"orders"}' oai_run 3 --yes
has "the database is not as the installed version made it (table orders)"
not_called "set image"

echo "[test] PASS: the database checks of the updater passed."
