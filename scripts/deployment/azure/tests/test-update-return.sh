#!/usr/bin/env bash
# Mock suite for the way back of update-console-azure.sh: --rollback with --return-data and --undo-return-data.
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
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 FDAI_SKIP_M365_MAIL_APP=1 FDAI_SKIP_MAIL_LOGIC_APP=1 FDAI_MIGRATION_POLL_INTERVAL=1
OUT="$TMPDIR_TEST/oai.out"
MANAGED=psql-mock.postgres.database.azure.com

has() { grep -qF -- "$1" "$OUT" || oai_fail "missing: $1"; }
called() { grep -qE -- "$1" "$MOCK_LOG" || oai_fail "not called: $1"; }
not_called() { ! grep -qE -- "$1" "$MOCK_LOG" || oai_fail "called: $1"; }
report() { sed -n 's/^FDAI_RETURN_JSON=//p' "$OUT" | tail -n 1 | jq -e "$1" >/dev/null || oai_fail "return report does not match: $1"; }
job_env() { jq -r --arg n "$1" '.properties.template.containers[0].env[] | select(.name == $n) | .value // .secretRef // empty' "$STATE_DIR/last_job.json"; }
order() { # order <first> <second>: the first call comes before the second one
  local a b
  a="$(grep -nE -- "$1" "$MOCK_LOG" | tail -n 1 | cut -d: -f1)"; b="$(grep -nE -- "$2" "$MOCK_LOG" | head -n 1 | cut -d: -f1)"
  [[ -n "$a" && -n "$b" && "$a" -lt "$b" ]] || oai_fail "wrong order: $1 (${a:-none}), $2 (${b:-none})"
}
snapshot() { find "$TMPDIR_TEST/fdai-home/update-snapshots" -name '*.json' -printf '%T@ %p\n' | sort -n | tail -n 1 | cut -d' ' -f2-; }
update() { old_images; rm -f "$STATE_DIR/last_job.json" "$STATE_DIR/job_exists"; MOCK_DB_LOG="FDAI_DATABASE_JSON=$1" oai_run 0 --yes; }

echo "[test] 1. An update remembers its return point and tells the Hub"
update '{"mode":"update","result":"updated","applied":2,"backup":"done","backup_at":"2026-01-02T03:04:05Z","backup_file_mb":7,"records":{"before":{"notes":3},"after":{"notes":3}}}'
SNAP="$(snapshot)"
jq -e '.return_point_at == "2026-01-02T03:04:05Z" and .records == "{\"notes\":3}" and (.migrator_image | contains("fdai-pg-migrator@sha256:")) and .aca_environment != "" and .finished_at != "" and .from_release == "1.2.0"' "$SNAP" >/dev/null || oai_fail "snapshot"
sed -n 's/^FDAI_RETURN_POINT_JSON=//p' "$OUT" | jq -e --arg s "${SNAP##*/}" '.snapshot == $s and .at == "2026-01-02T03:04:05Z" and .mb == 7 and .records.after.notes == 3' >/dev/null || oai_fail "return point for the Hub"

echo "[test] 2. A dry run counts what would be missing and changes no app"
MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return-check","result":"ok","reason":"","at":"2026-01-02T03:04:05Z","mb":7,"lost":{"notes":2,"events":5},"rows":{"notes":5}}' oai_run 0 --rollback "$SNAP" --return-data --dry-run
report '.mode == "return-check" and .lost.events == 5'
has "7 records in 2 tables were added since then and would be missing: events 5, notes 2"
[[ "$(job_env FDAI_DB_GUARD)" == return-check && "$(job_env FDAI_RETURN_EXPECT)" == 2026-01-02T03:04:05Z ]] || oai_fail "settings of the check"
called "job delete .*update-migrate"
not_called "containerapp update|revision restart"

echo "[test] 3. The apps go back first, then the data, and the apps start again"
MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return","result":"ok","reason":"","at":"2026-01-02T03:04:05Z"}' oai_run 0 --rollback "$SNAP" --return-data --yes
[[ "$(job_env FDAI_DB_GUARD)" == return ]] || oai_fail "settings of the return"
order "containerapp update " "containerapp job start"
order "containerapp job start" "revision restart"
has "Verified: the stored data is as it was at 2026-01-02T03:04:05Z"
has "READY: rolled back"
has "    version  : 1.10.0 -> 1.2.0"
jq -e '.went_back == "data"' "$SNAP" >/dev/null || oai_fail "the snapshot must say that the data went back"
report '.mode == "return" and .result == "ok"'

echo "[test] 4. A return that is not possible leaves the data, and the apps already work"
MOCK_JOB_STATUS=Failed MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return","result":"blocked","reason":"no_room"}' oai_run 3 --rollback "$SNAP" --return-data --yes
has "too little free space for a second copy"
has "FDAI uses its database as it was"
not_called "revision restart"
MOCK_JOB_STATUS=Failed MOCK_DB_LOG='FDAI_DATABASE_JSON={"mode":"return","result":"blocked","reason":"unreachable"}' oai_run 3 --rollback "$SNAP" --return-data --yes
report '.mode == "return" and .reason == "unreachable"'
has "the database did not answer"
MOCK_JOB_STATUS=Failed MOCK_DB_LOG='nothing' oai_run 3 --rollback "$SNAP" --return-data --yes
report '.reason == "no_result"'

echo "[test] 5. Undo brings the later data back and changes no image"
MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return-undo","result":"ok","reason":""}' oai_run 0 --rollback "${SNAP##*/}" --undo-return-data --yes
[[ "$(job_env FDAI_DB_GUARD)" == return-undo ]] || oai_fail "settings of the undo"
called "revision restart"
not_called "containerapp update "

echo "[test] 6. Without data, only the apps go back. Wrong combinations are refused"
oai_run 0 --rollback "$SNAP" --yes
not_called "containerapp job start"
oai_run 2 --return-data --yes
oai_run 2 --rollback "$SNAP" --return-data --undo-return-data --yes

echo "[test] 7. After a later update, only its return point counts"
sleep 1
update '{"mode":"update","result":"updated","backup":"done","backup_at":"2026-01-03T00:00:00Z","backup_file_mb":7}'
oai_run 3 --rollback "$SNAP" --return-data --yes
report '.reason == "other_point"'
not_called "containerapp update |job start"

echo "[test] 8. A managed server: the check compares counts, the return restores into a temporary server and deletes it"
export MOCK_DB_HOST="$MANAGED"
sleep 1
update '{"mode":"update","result":"updated","records":{"before":{"notes":3,"events":10},"after":{"notes":3,"events":10}}}'
SNAP="$(snapshot)"
MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return-check","result":"ok","reason":"","rows":{"notes":3,"events":14}}' oai_run 0 --rollback "$SNAP" --return-data --dry-run
report '.managed and .lost == {"events": 4}'
not_called "flexible-server restore"
export MOCK_PRIVATE_ENDPOINTS='[{"name":"pep-pg","location":"koreacentral","subnet":{"id":"/s/pe"},"privateLinkServiceConnections":[{"privateLinkServiceId":"/subscriptions/s/PG"}]}]'
MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return","result":"ok","reason":""}' oai_run 0 --rollback "$SNAP" --return-data --yes
called "flexible-server restore .*--source-server /subscriptions/s/pg --restore-time"
called "private-endpoint create .*--subnet /s/pe"
called "dns-zone-group create .*--private-dns-zone /zones/pg"
[[ "$(job_env FDAI_RETURN_SOURCE_URL)" == fdai-return-source-url ]] || oai_fail "the address of the restored server must be a secret"
jq -e '.properties.configuration.secrets[] | select(.name == "fdai-return-source-url") | .value | contains("@psql-mock-back")' "$STATE_DIR/last_job.json" >/dev/null || oai_fail "address of the restored server"
order "containerapp job start" "flexible-server delete .*psql-mock-back"
order "containerapp job start" "private-endpoint delete .*pep-psql-mock-back"
not_called "flexible-server delete .*-n psql-mock --yes"

echo "[test] 9. The temporary server is deleted after a failure, and an expired backup stops the return"
MOCK_JOB_STATUS=Failed MOCK_DB_LOG='FDAI_RETURN_JSON={"mode":"return","result":"blocked","reason":"unreadable"}' oai_run 3 --rollback "$SNAP" --return-data --yes
called "flexible-server delete .*psql-mock-back"
MOCK_PG_EARLIEST=2999-01-01T00:00:00Z oai_run 3 --rollback "$SNAP" --return-data --yes
has "Azure keeps no backup"
not_called "flexible-server (restore|delete)|job start"

echo "[test] PASS: the way back of the updater passed."
