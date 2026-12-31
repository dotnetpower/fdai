#!/usr/bin/env bash
# Checks the return point of an update (lib/database-return-point.sh) against a throwaway PostgreSQL: the update reads
# its copy back, going back shows first which records would be missing, clients that are connected do not stop it, the
# replaced database can come back, and a damaged copy or a full disk changes nothing.
# Set FDAI_SKIP_PG_MIGRATION_TEST=1 to skip it.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
# shellcheck source=../lib/az-common.sh
source "$ROOT/scripts/deployment/azure/lib/az-common.sh"

fail() { echo "FAIL: $*" >&2; exit 1; }
IMAGE="${FDAI_PG_MIGRATION_TEST_IMAGE:-pgvector/pgvector:pg16}"
if [[ "${FDAI_SKIP_PG_MIGRATION_TEST:-0}" == "1" ]] || ! docker info >/dev/null 2>&1 \
  || { ! docker image inspect "$IMAGE" >/dev/null 2>&1 && ! docker pull -q "$IMAGE" >/dev/null 2>&1; }; then
  echo "SKIP database return point checks (Docker or ${IMAGE} unavailable)"
  exit 0
fi
WORK="$(mktemp -d)"
C="fdai-return-point-test-$$"
cleanup() { docker rm -fv "$C" "$C-restored" >/dev/null 2>&1 || true; rm -rf "$WORK"; }
trap cleanup EXIT
chmod 0755 "$WORK"
fdai_ledger_migrator_script > "$WORK/runner.sh"
BASE='-- 1_base.sql
CREATE EXTENSION vector;
CREATE TABLE incidents (id bigint PRIMARY KEY, title text);
CREATE TABLE approvals (id bigserial PRIMARY KEY, note text, v vector(3));'
printf '%s\n' "$BASE" > "$WORK/one.sql"
printf '%s\n-- 2_more.sql\nALTER TABLE incidents ADD COLUMN state text NOT NULL DEFAULT $$new$$;\nCREATE TABLE added (id int);\nGRANT SELECT ON added TO fdai_core;\n' "$BASE" > "$WORK/two.sql"
chmod 0644 "$WORK"/*
start() { # start <container>
  docker run -d --name "$1" --network "${2:-bridge}" -e POSTGRES_USER=fdai -e POSTGRES_PASSWORD=fdai -e POSTGRES_DB=fdai -v "$WORK:/w:ro" "$IMAGE" >/dev/null
  for _ in $(seq 1 60); do docker exec "$1" pg_isready -h 127.0.0.1 -U fdai >/dev/null 2>&1 && break; sleep 1; done
}
sql() { docker exec -i -e PGPASSWORD=fdai "${ON:-$C}" psql -h 127.0.0.1 -U "${PGROLE:-fdai}" -d "$1" -X -q -tA -v ON_ERROR_STOP=1 -c "$2"; }
run() { # run <bundle> [NAME=value...]: OUT, RC, J (result of the update) and R (result of going back)
  local bundle="$1" args=() kv
  shift
  for kv in "$@"; do args+=(-e "$kv"); done
  RC=0
  OUT="$(docker exec -u 65532:65532 -e FDAI_DATABASE_URL="postgres://${PGROLE:-fdai}:fdai@127.0.0.1:5432/${DB:-fdai}?sslmode=prefer" \
    -e FDAI_DB_LOCK_WAIT=5 "${args[@]}" "$C" sh /w/runner.sh "/w/$bundle.sql" 2>&1)" || RC=$?
  J="$(sed -n 's/^FDAI_DATABASE_JSON=//p' <<<"$OUT" | tail -n 1)"
  R="$(sed -n 's/^FDAI_RETURN_JSON=//p' <<<"$OUT" | tail -n 1)"
}
is() { # is <what> <exit code> <J|R> <jq condition>
  local json="${!3}"
  [[ "$RC" -eq "$2" ]] || fail "$1: exit ${RC} instead of $2: ${OUT}"
  jq -e "$4" <<<"$json" >/dev/null || fail "$1: unexpected result ${json}: ${OUT}"
  echo "PASS $1"
}
start "$C"
run one FDAI_DB_GUARD=update
[[ "$RC" -eq 0 ]] || fail "first installation: ${OUT}"
sql fdai "INSERT INTO incidents SELECT g, 'secret-title-' || g FROM generate_series(1, 5) g; INSERT INTO approvals (note, v) VALUES ('a', '[1,2,3]');
  REVOKE TEMPORARY ON DATABASE fdai FROM PUBLIC; GRANT CONNECT ON DATABASE fdai TO fdai_core;"
run one FDAI_DB_GUARD=return-check
is "without an update there is nothing to go back to" 6 R '.result == "blocked" and .reason == "no_return_point"'

run two FDAI_DB_GUARD=update
is "the update reads its return point back before it changes anything" 0 J '.result == "updated" and .applied == 1 and .backup == "done"
  and (.backup_at | test("^20.*Z$")) and .backup_file_mb >= 1 and .records.before.incidents == 5 and .records.after.incidents == 5'
sql fdai "INSERT INTO incidents VALUES (6, 'x'), (7, 'y'); INSERT INTO added VALUES (1); DELETE FROM approvals;"

run two FDAI_DB_GUARD=return-check
is "what would be missing is shown first" 0 R '.result == "ok" and .mode == "return-check" and .lost == {"incidents": 2} and .rows.incidents == 7 and (.at | length) == 20'
[[ "$(sql fdai 'SELECT count(*) FROM incidents;')" == 7 ]] || fail "the check changed the database"
docker exec -d -e PGPASSWORD=fdai "$C" sh -c 'while :; do psql -h 127.0.0.1 -U fdai -d fdai -c "SELECT pg_sleep(30)"; sleep 0.1; done'
sleep 1
run two FDAI_DB_GUARD=return
is "going back works while programs are connected" 0 R '.result == "ok" and .lost == {"incidents": 2}'
grep -q 'is already prepared' <<<"$OUT" || fail "the prepared copy was made again: ${OUT}"
[[ "$(sql fdai "SELECT count(*) || '|' || (SELECT count(*) FROM approvals) || '|' || (to_regclass('added') IS NULL) || '|' || (SELECT v FROM approvals) FROM incidents;")" == "5|1|true|[1,2,3]" ]] \
  || fail "the database is not as it was before the update"
[[ "$(sql fdai 'SELECT count(*) FROM fdai_schema_migrations;')" == 1 ]] || fail "the ledger is not the earlier one"
[[ "$(sql fdai "SELECT has_database_privilege('fdai_core', 'fdai', 'CONNECT') AND NOT has_database_privilege('public', 'fdai', 'TEMPORARY');")" == t ]] || fail "the rights of the database were lost"
[[ "$(sql fdai_replaced 'SELECT count(*) FROM incidents;')" == 7 ]] || fail "the records from after the update were not kept"
sql fdai "INSERT INTO approvals (note) VALUES ('b');" || fail "the restored database does not count on"
! grep -q 'secret-title' <<<"$OUT" || fail "a stored value is in the output"

run two FDAI_DB_GUARD=return-undo
is "the replaced database comes back" 0 R '.result == "ok"'
[[ "$(sql fdai 'SELECT count(*) FROM incidents;')" == 7 && "$(sql fdai 'SELECT count(*) FROM fdai_schema_migrations;')" == 2 ]] || fail "the records from after the update are missing"
run two FDAI_DB_GUARD=return-undo
is "a second undo has nothing" 6 R '.reason == "nothing_kept"'

run two FDAI_DB_GUARD=update
is "an update without a change of the structure has a return point too" 0 J '.result == "updated" and .applied == 0 and .pending == 0 and .backup == "done"'
[[ "$(sql fdai "SELECT count(*) FROM pg_database WHERE datname LIKE 'fdai\_%';")" == 0 ]] || fail "databases of an earlier return stayed behind"

run two FDAI_DB_GUARD=return-check FDAI_DB_RESERVE_MB=99999999
is "a full disk stops before anything changes" 6 R '.reason == "no_room"'
docker exec "$C" sh -c 'f=/var/lib/postgresql/data/fdai-pre-update.dump; s=$(stat -c %s $f); head -c $((s / 2)) $f > $f.x; mv $f.x $f; chown postgres $f'
run two FDAI_DB_GUARD=return
is "a damaged return point is refused" 6 R '.reason == "unreadable"'
[[ "$(sql fdai 'SELECT count(*) FROM incidents;')" == 7 && "$(sql fdai "SELECT count(*) FROM pg_database WHERE datname LIKE 'fdai\_%';")" == 0 ]] || fail "a refused return changed something"

# --- a managed server: Azure restores a second server, and its database is copied into the first one ---
# On Azure the administrator may create the extensions that the server allows.
docker exec "$C" sh -c 'echo "trusted = true" >> /usr/share/postgresql/16/extension/vector.control'
sql fdai "CREATE ROLE app LOGIN PASSWORD 'fdai' CREATEROLE CREATEDB;"
sql fdai 'CREATE DATABASE managed OWNER app;'
sql managed 'CREATE EXTENSION vector;'
sed 's/^CREATE EXTENSION vector;$//' "$WORK/one.sql" > "$WORK/managed.sql"; chmod 0644 "$WORK/managed.sql"
DB=managed PGROLE=app run managed
[[ "$RC" -eq 0 ]] || fail "managed base: ${OUT}"
PGROLE=app sql managed "INSERT INTO incidents VALUES (1, 'x');"
sql fdai 'CREATE DATABASE source TEMPLATE managed;' # stands for the server that Azure restored
PGROLE=app sql managed "INSERT INTO incidents VALUES (2, 'y'), (3, 'z');"
sql fdai "ALTER DATABASE source OWNER TO app; UPDATE pg_database SET datistemplate = false WHERE datname = 'source';"
DB=managed PGROLE=app run managed FDAI_DB_GUARD=return FDAI_RETURN_AT=2026-12-31T01:17:00Z FDAI_RETURN_SOURCE_URL='postgres://app:fdai@127.0.0.1:5432/source'
is "a managed server goes back through a restored server" 0 R '.result == "ok" and .at == "2026-12-31T01:17:00Z" and .lost == {"incidents": 2}'
[[ "$(sql managed 'SELECT count(*) FROM incidents;')" == 1 && "$(sql managed_replaced 'SELECT count(*) FROM incidents;')" == 3 ]] || fail "the managed database did not go back"
DB=managed PGROLE=app run managed FDAI_DB_GUARD=return FDAI_RETURN_SOURCE_URL='postgres://app:fdai@127.0.0.1:5432/nowhere'
is "a restored server that does not answer changes nothing" 6 R '.reason == "unreadable"'
[[ "$(sql managed 'SELECT count(*) FROM incidents;')" == 1 ]] || fail "the failed return changed the database"

# --- a restore drill reads the restored server in full and never writes ---
SOURCE='postgres://app:fdai@127.0.0.1:5432/source'
before="$(sql fdai "SELECT string_agg(datname, ',' ORDER BY datname) FROM pg_database;")"
PGROLE=app sql managed "INSERT INTO approvals (note) SELECT 'n' FROM generate_series(1, 150);"
DB=managed PGROLE=app run managed FDAI_DB_GUARD=restore-drill FDAI_RETURN_SOURCE_URL="$SOURCE"
is "a restore drill reads the restored server and counts it" 0 R '.result == "ok" and .mode == "restore-drill" and .tables == 2 and .rows == 1 and .mb > 0 and .missing == [] and .empty == ["approvals"]'
[[ "$(sql fdai "SELECT string_agg(datname, ',' ORDER BY datname) FROM pg_database;")" == "$before" ]] || fail "the drill created a database"
! grep -q 'secret-title' <<<"$OUT" || fail "a stored value is in the output"
PGROLE=app sql source "DROP TABLE approvals;"
DB=managed PGROLE=app run managed FDAI_DB_GUARD=restore-drill FDAI_RETURN_SOURCE_URL="$SOURCE"
is "a missing table fails the drill" 6 R '.reason == "tables_missing" and .missing == ["approvals"]'
PGROLE=app sql source "ALTER TABLE incidents OWNER TO app;"
sql source "ALTER TABLE incidents OWNER TO fdai; REVOKE ALL ON incidents FROM app;"
DB=managed PGROLE=app run managed FDAI_DB_GUARD=restore-drill FDAI_RETURN_SOURCE_URL="$SOURCE"
is "records that cannot be read fail the drill" 6 R '.reason == "unreadable"'
DB=managed PGROLE=app run managed FDAI_DB_GUARD=restore-drill FDAI_DRILL_CONNECT_TRIES=1 FDAI_RETURN_SOURCE_URL='postgres://app:fdai@127.0.0.1:5432/nowhere'
is "a server that does not answer fails the drill" 6 R '.reason == "source_unreachable"'
echo "PASS database return point"
