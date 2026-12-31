#!/usr/bin/env bash
# Mock suite for update-console-azure.sh --restore-drill: what is shown first, what is created, and that the second
# server is deleted and looked up again after a success, a failure, a stop and a killed run.
# test-database-return-point.sh runs the part next to the database against a real PostgreSQL.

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
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 FDAI_MIGRATION_POLL_INTERVAL=1 FDAI_DRILL_DELETE_DELAY=0 FDAI_DRILL_DELETE_TRIES=20
OUT="$TMPDIR_TEST/oai.out"
NOTES="$TMPDIR_TEST/fdai-home/restore-drills"
GOOD='FDAI_RETURN_JSON={"mode":"restore-drill","result":"ok","reason":"","tables":120,"rows":4567,"mb":88,"missing":[],"empty":["events"]}'
PRIVATE='[{"name":"pep-pg","location":"koreacentral","subnet":{"id":"/s/pe"},"privateLinkServiceConnections":[{"privateLinkServiceId":"/subscriptions/s/PG"}]}]'

has() { grep -qF -- "$1" "$OUT" || oai_fail "missing: $1"; }
called() { grep -qE -- "$1" "$MOCK_LOG" || oai_fail "not called: $1"; }
not_called() { ! grep -qE -- "$1" "$MOCK_LOG" || oai_fail "called: $1"; }
report() { sed -n 's/^FDAI_DRILL_JSON=//p' "$OUT" | tail -n 1 | jq -e "$1" >/dev/null || oai_fail "report does not match: $1"; }
nothing_left() {
  [[ ! -e "$STATE_DIR/pg_drill" && ! -e "$STATE_DIR/pep_drill" ]] || oai_fail "a temporary resource stayed behind"
  [[ -z "$(find "$NOTES" -name '*.json' 2>/dev/null)" ]] || oai_fail "the note of the drill stayed behind"
}
CHANGES="flexible-server (restore|delete|update)|private-endpoint (create|delete)|containerapp (update|job start)|acr import"
current_images

echo "[test] 1. A database without Azure backups or without a private address is refused, and nothing is created"
oai_run 3 --restore-drill plan
report '.mode == "plan" and .result == "blocked" and .reason == "self_hosted"'
export MOCK_DB_HOST=psql-mock.postgres.database.azure.com
oai_run 3 --restore-drill run
report '.mode == "run" and .result == "blocked" and .reason == "no_private_network"'
not_called "$CHANGES"
export MOCK_PRIVATE_ENDPOINTS="$PRIVATE"
MOCK_PG_EARLIEST=2999-01-01T00:00:00Z oai_run 3 --restore-drill plan
report '.reason == "no_backup"'
oai_run 2 --restore-drill now
oai_run 2 --restore-drill run --rollback "$MOCK_CATALOG_FILE"

echo "[test] 2. The plan names what would be created and changes nothing"
MOCK_PG_LIST='[{"name":"psql-mock-drill01010101","tags":{"fdai:temporary":"restore-drill"}},{"name":"psql-mock","tags":{}}]' oai_run 0 --restore-drill plan
report '.result == "ready" and .used == "psql-mock" and .sku == "Standard_D2ds_v5" and .disk_gb == 32 and (.server | test("^psql-mock-drill[0-9]{8}$")) and .endpoint == "pep-\(.server)" and .minutes == [10, 60] and has("hourly_usd") and .leftovers == ["psql-mock-drill01010101"]'
not_called "$CHANGES"
report '.hourly_usd == null'
MOCK_PRICES='{"Items":[{"skuName":"2 vCore","armSkuName":"Standard_D2ds_v5","unitOfMeasure":"1 Hour","meterName":"vCore","retailPrice":0.2},{"skuName":"Storage","armSkuName":"Storage","unitOfMeasure":"1 GB/Month","meterName":"Storage Data Stored","retailPrice":0.146}]}' oai_run 0 --restore-drill plan
report '.hourly_usd == 0.217'

echo "[test] 3. A drill restores, reads through the private address, deletes both and looks them up again"
MOCK_DB_LOG="$GOOD" MOCK_DRILL_BUSY=2 oai_run 0 --restore-drill run --yes
report '.result == "ok" and .tables == 120 and .rows == 4567 and .empty == ["events"] and .deleted == true and .total_secs >= 0'
called "flexible-server restore .*--source-server /subscriptions/s/pg --restore-time"
called "flexible-server update .*-drill.*--public-access Disabled --tags fdai:temporary=restore-drill"
called "private-endpoint create .*--subnet /s/pe"
not_called "firewall-rule|containerapp update|flexible-server delete .*-n psql-mock --yes"
[[ "$(wc -l < "$STATE_DIR/drill_deletes")" -eq 3 ]] || oai_fail "a refused deletion must be tried again"
jq -e '.properties.template.containers[0].env | any(.name == "FDAI_DB_GUARD" and .value == "restore-drill")' "$STATE_DIR/last_job.json" >/dev/null || oai_fail "settings of the job"
jq -e '.properties.configuration.secrets[] | select(.name == "fdai-return-source-url") | .value | contains("@psql-mock-drill")' "$STATE_DIR/last_job.json" >/dev/null || oai_fail "address of the restored server"
[[ ! -e "$STATE_DIR/job_exists" ]] || oai_fail "the job stayed behind"
nothing_left

echo "[test] 4. Every failure deletes the server too, and says why"
MOCK_RESTORE_ERROR="(QuotaExceeded) no cores" oai_run 3 --restore-drill run
report '.result == "failed" and .reason == "restore_refused" and .deleted == true'
nothing_left
MOCK_DRILL_PUBLIC=Enabled oai_run 3 --restore-drill run
report '.reason == "network" and .deleted == true'
not_called "job start"
nothing_left
MOCK_JOB_STATUS=Failed MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"restore-drill","result":"blocked","reason":"tables_missing","tables":3,"rows":1,"mb":1,"missing":["notes"],"empty":[]}' oai_run 3 --restore-drill run
report '.reason == "tables_missing" and .missing == ["notes"] and .deleted == true'
nothing_left
MOCK_JOB_STATUS=Failed MOCK_DB_LOG='FDAI_DATABASE_JSON={"mode":"restore-drill","result":"blocked","reason":"unreachable"}' oai_run 3 --restore-drill run
report '.reason == "used_unreachable" and .deleted == true'
has "the used database did not answer"
nothing_left
MOCK_DB_LOG=nothing oai_run 3 --restore-drill run
report '.result == "failed" and .reason == "no_result" and .deleted == true'
nothing_left

echo "[test] 5. A stopped drill deletes the server"
rm -f "$STATE_DIR/drill_deletes"
: > "$MOCK_LOG"
MOCK_RESTORE_SECS=30 setsid bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --restore-drill run > "$OUT" 2>&1 < /dev/null &
pid=$!
for _ in $(seq 1 300); do [[ ! -e "$STATE_DIR/pg_drill" ]] || break; sleep 0.1; done
[[ -e "$STATE_DIR/pg_drill" ]] || oai_fail "the restore did not start"
kill -TERM -- "-$pid"
rc=0; wait "$pid" || rc=$?
[[ "$rc" -eq 143 ]] || oai_fail "exit code $rc"
report '.result == "failed" and .reason == "stopped" and .deleted == true'
nothing_left

echo "[test] 6. A killed drill leaves its note, and the next clean-up deletes the server"
MOCK_RESTORE_SECS=30 setsid bash "$SCRIPTS_DIR/update-console-azure.sh" --resource-group rg-fdai-mock --restore-drill run > "$OUT" 2>&1 < /dev/null &
pid=$!
for _ in $(seq 1 300); do [[ ! -e "$STATE_DIR/pg_drill" ]] || break; sleep 0.1; done
oai_run 1 --restore-drill clean # the drill still runs and holds the lock
[[ -e "$STATE_DIR/pg_drill" ]] || oai_fail "a running drill must keep its server"
kill -KILL -- "-$pid"; wait "$pid" 2>/dev/null || true
[[ "$(find "$NOTES" -name '*.json' | wc -l)" -eq 1 ]] || oai_fail "the note must stay"
oai_run 0 --restore-drill clean
report '.mode == "clean" and .result == "ok" and .found and .deleted'
nothing_left
oai_run 0 --restore-drill clean
report '.found == false'
not_called "flexible-server delete"

echo "[test] 7. A server that Azure does not delete is reported with the command, and the note stays"
MOCK_DB_LOG="$GOOD" MOCK_DRILL_BUSY=999 FDAI_DRILL_DELETE_TRIES=2 oai_run 0 --restore-drill run
report '.result == "ok" and .deleted == false'
has "Delete it with: az postgres flexible-server delete -g rg-fdai-mock -n psql-mock-drill"
[[ "$(find "$NOTES" -name '*.json' | wc -l)" -eq 1 ]] || oai_fail "the note must stay"

echo "[test] PASS: the restore drill passed."
