#!/usr/bin/env bash
# Checks the database part of an update (lib/database-guard.sh) against a throwaway PostgreSQL: data that breaks a
# new rule, tables that were changed by hand, large tables, too little space, removed data, an interrupted or
# repeated run, and the backup. Set FDAI_SKIP_PG_MIGRATION_TEST=1 to skip it. Each case has its own database.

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
  echo "SKIP database guard checks (Docker or ${IMAGE} unavailable)"
  exit 0
fi
WORK="$(mktemp -d)"
GROUPS_OF_CASES=(fitting large other managed)
C=""
cleanup() {
  local g
  for g in "${GROUPS_OF_CASES[@]}"; do docker rm -fv "fdai-database-guard-test-$$-$g" >/dev/null 2>&1 || true; done
  rm -rf "$WORK"
}
trap cleanup EXIT
chmod 0755 "$WORK"
fdai_ledger_migrator_script > "$WORK/runner.sh"
sql() { docker exec -i -e PGPASSWORD=fdai "$C" psql -h 127.0.0.1 -U "${PGROLE:-fdai}" -d "$1" -X -q -tA -v ON_ERROR_STOP=1 -c "$2"; }
# run <database> <bundle> [NAME=value...]: OUT is the output, RC the exit code, J the result line
run() {
  local db="$1" bundle="$2" args=() kv
  shift 2
  for kv in "$@"; do args+=(-e "$kv"); done
  RC=0
  OUT="$(docker exec -u 65532:65532 -e PGHOST=127.0.0.1 -e PGUSER="${PGROLE:-fdai}" -e PGPASSWORD=fdai -e PGDATABASE="$db" \
    -e FDAI_DB_LOCK_PAUSE=1 -e FDAI_DB_LOCK_WAIT=5 "${args[@]}" "$C" sh /w/runner.sh "/w/$bundle.sql" 2>&1)" || RC=$?
  J="$(sed -n 's/^FDAI_DATABASE_JSON=//p' <<<"$OUT" | tail -n 1)"
}
is() { # is <what> <expected exit code> <jq condition over the result line>
  [[ "$RC" -eq "$2" ]] || fail "$1: exit ${RC} instead of $2: ${OUT}"
  jq -e "$3" <<<"$J" >/dev/null || fail "$1: unexpected result ${J}: ${OUT}"
  echo "PASS $1"
}
ledger() { sql "$1" 'SELECT count(*) FROM fdai_schema_migrations;'; }
# Migrations of a small installation. bundle <name> <file> <sql>... adds files after the base.
BASE="-- 1_base.sql
CREATE TABLE orders (id bigint PRIMARY KEY, code text NOT NULL, amount int);
CREATE TABLE notes (id bigint PRIMARY KEY, body text);
CREATE TABLE empty_one (id bigint PRIMARY KEY);"
bundle() {
  local name="$1"
  shift
  { printf '%s\n' "$BASE"; while [[ "$#" -gt 0 ]]; do printf -- '-- %s.sql\n%s\n' "$1" "$2"; shift 2; done; } > "$WORK/$name.sql"
  chmod 0644 "$WORK/$name.sql"
}
bundle base
bundle fits 2_add 'BEGIN;
ALTER TABLE orders ADD COLUMN state text NOT NULL DEFAULT $$new$$;
CREATE UNIQUE INDEX orders_code ON orders (code);
COMMIT;' 3_online 'CREATE INDEX CONCURRENTLY orders_amount ON orders (amount);'
chmod 0644 "$WORK"/*
newdb() { # newdb <name>: a database at the base with 1000 orders and 3 notes
  sql postgres "CREATE DATABASE $1 TEMPLATE seed;" >/dev/null
}
start() { # start <group>: a server of its own, because the groups run side by side
  C="fdai-database-guard-test-$$-$1"
  # A disk of its own for the cases about space, because other programs change the free space of this computer.
  local disk=(); [[ "$1" != other ]] || disk=(--tmpfs /var/lib/postgresql/data:size=2g)
  docker run -d --name "$C" "${disk[@]}" -e POSTGRES_USER=fdai -e POSTGRES_PASSWORD=fdai -e POSTGRES_DB=postgres -v "$WORK:/w:ro" "$IMAGE" >/dev/null
  for _ in $(seq 1 60); do docker exec "$C" pg_isready -h 127.0.0.1 -U fdai >/dev/null 2>&1 && break; sleep 1; done
  sql postgres 'CREATE DATABASE seed;' >/dev/null
  run seed base FDAI_DB_GUARD=update
  [[ "$RC" -eq 0 && -z "$J" ]] || fail "an empty database needs no check: ${OUT}"
  sql seed "INSERT INTO orders SELECT g, 'code-' || g, g FROM generate_series(1, 1000) g; INSERT INTO notes SELECT g, 'secret-value-' || g FROM generate_series(1, 3) g; ANALYZE;"
}

fitting() {
# --- a change that fits: check changes nothing, update backs up and applies, and the backup can be restored ---
newdb fits
run fits fits FDAI_DB_GUARD=check
is "check of a fitting change" 0 '.mode == "check" and .result == "ok" and .pending == 2 and .tested == 2 and .trial == "passed" and .applied == 0
  and (.tables | length) == 1 and .tables[0].name == "orders" and .tables[0].rows == 1000 and .tables[0].pauses and .free_mb > 0 and (.removes // []) == []'
[[ "$(ledger fits)" == 1 && "$(sql fits "SELECT count(*) FROM pg_attribute WHERE attrelid = 'orders'::regclass AND attname = 'state';")" == 0 ]] || fail "the check changed the database"
run fits fits FDAI_DB_GUARD=update
is "update of a fitting change with a backup" 0 '.mode == "update" and .result == "updated" and .applied == 2 and .backup == "done"'
grep -q '^FDAI_DB_PROGRESS=2/2 3_online.sql$' <<<"$OUT" || fail "no progress line: ${OUT}"
sql postgres 'CREATE DATABASE restored;' >/dev/null
docker exec -u postgres "$C" pg_restore -U fdai -d restored --no-owner /var/lib/postgresql/data/fdai-pre-update.dump || fail "the backup cannot be restored"
[[ "$(ledger restored)" == 1 && "$(sql restored 'SELECT count(*) || md5(string_agg(o::text, $$,$$ ORDER BY id)) FROM orders o;')" == "$(sql seed 'SELECT count(*) || md5(string_agg(o::text, $$,$$ ORDER BY id)) FROM orders o;')" ]] \
  || fail "the restored database differs from the one before the update"
# The commands of the user guide, in place of the changed database.
for command in "dropdb -U fdai --force fits" "createdb -U fdai fits" "pg_restore -U fdai -d fits --no-owner /var/lib/postgresql/data/fdai-pre-update.dump" "dropdb -U fdai restored"; do
  docker exec -u postgres "$C" $command || fail "restore in place: $command"
done
[[ "$(ledger fits)" == 1 && "$(sql fits 'SELECT count(*) FROM orders;')" == 1000 ]] || fail "the database was not restored in place"
run fits fits FDAI_DB_GUARD=update
is "the update runs again after a restore" 0 '.result == "updated" and .applied == 2'
echo "PASS the backup restores the database as it was before the update"
run fits fits FDAI_DB_GUARD=update
is "second run has nothing to do" 0 '.result == "updated" and .applied == 0 and .pending == 0'
sql fits "INSERT INTO fdai_schema_migrations (name, sha256) VALUES ('9_future.sql', 'x');"
run fits fits FDAI_DB_GUARD=check
is "files of a newer version are counted" 0 '.newer == 1'

# --- data that breaks a new rule, a table changed by hand ---
newdb dup
sql dup "UPDATE orders SET code = 'secret-value-1' WHERE id IN (5, 6);"
run dup fits FDAI_DB_GUARD=update
is "rows that break a new rule stop the update before any change" 6 '.result == "blocked" and .reason == "data_conflict" and .sqlstate == "23505"
  and .table == "orders" and .rule == "orders_code" and .file == "2_add.sql" and .trial == "failed"'
! grep -q 'secret-value' <<<"$OUT" || fail "a stored value is in the output: ${OUT}"
[[ "$(ledger dup)" == 1 ]] || fail "a blocked update changed the database"
sql dup "UPDATE orders SET code = 'x' || id WHERE id IN (5, 6);"
run dup fits FDAI_DB_GUARD=update
is "the update runs after the rows are corrected" 0 '.result == "updated" and .applied == 2'
newdb byhand
sql byhand 'ALTER TABLE orders ADD COLUMN state int;'
run byhand fits FDAI_DB_GUARD=check
is "a table that was changed by hand" 6 '.reason == "structure_conflict" and .sqlstate == "42701" and .file == "2_add.sql"'

}

large() {
# --- a large table: not locked for the trial, a late failure keeps the files before it, the next run continues ---
newdb large
sql large "INSERT INTO orders SELECT g, 'code-' || g || repeat('x', 80), g FROM generate_series(1001, 60000) g; UPDATE orders SET code = 'code-1' WHERE id = 60000; ANALYZE;"
bundle large 2_note 'ALTER TABLE notes ADD COLUMN kind text;' 3_unique 'CREATE UNIQUE INDEX orders_code ON orders (code);' 4_last 'ALTER TABLE notes ADD COLUMN last text;'
run large large FDAI_DB_GUARD=check FDAI_DB_TRIAL_MAX_MB=2
is "a large table is left out of the trial" 0 '.trial == "partial" and .tested == 1 and .pending == 3 and .tables[0].name == "orders" and .tables[0].mb > 2 and .need_mb > 0'
run large large FDAI_DB_GUARD=update FDAI_DB_TRIAL_MAX_MB=2
is "a late failure names the file and keeps the files before it" 3 '.result == "failed" and .reason == "data_conflict" and .file == "3_unique.sql" and .applied == 1'
[[ "$(ledger large)" == 2 ]] || fail "the file before the failure is not recorded"
sql large "UPDATE orders SET code = 'fixed' WHERE id = 60000;"
run large large FDAI_DB_GUARD=update FDAI_DB_TRIAL_MAX_MB=2
is "the next run continues at the failed file" 0 '.result == "updated" and .applied == 2'

# --- an index that is built online: what an interruption leaves behind is repaired ---
newdb online
sql online "UPDATE orders SET code = 'code-1' WHERE id = 2;"
sql online 'CREATE UNIQUE INDEX CONCURRENTLY orders_code ON orders (code);' 2>/dev/null && fail "the broken index was built"
sql online "UPDATE orders SET code = 'code-2' WHERE id = 2;"
bundle online 2_online 'CREATE INDEX CONCURRENTLY orders_amount ON orders (amount);
CREATE UNIQUE INDEX CONCURRENTLY orders_code ON orders (code);'
sql online 'CREATE INDEX orders_amount ON orders (amount);'
run online online
[[ "$RC" -eq 0 && "$(sql online "SELECT bool_and(indisvalid) AND count(*) = 3 FROM pg_index WHERE indrelid = 'orders'::regclass;")" == t ]] || fail "an interrupted online index was not repaired: ${OUT}"
echo "PASS an interrupted online index is built again"

# --- a change that removes stored data waits for a person ---
newdb removes
bundle removes 2_remove 'DROP TABLE notes; DROP TABLE empty_one; DELETE FROM orders WHERE amount <= 10;'
run removes removes FDAI_DB_GUARD=update
is "removing stored data needs a decision" 6 '.reason == "needs_consent" and (.removes == [{"how":"drop","rows":3,"table":"notes"},{"how":"delete","rows":10,"table":"orders"}]) and .breaks_old == ["empty_one","notes"]'
[[ "$(sql removes 'SELECT count(*) FROM notes;')" == 3 ]] || fail "data was removed without a decision"
run removes removes FDAI_DB_GUARD=update FDAI_DB_ACCEPT=1
is "removing stored data after the decision, with a backup" 0 '.result == "updated" and .backup == "done"'

}

other() {
# --- space, read-only server, other work on the database ---
newdb space
# The change and half of a backup fit.
sql space "CREATE UNLOGGED TABLE filler AS SELECT repeat(md5(g::text), 30) AS t FROM generate_series(1, 200000) g;" >/dev/null
run space fits FDAI_DB_GUARD=check
spare="$(jq -r '.free_mb - .need_mb - (.backup_mb / 2 | floor)' <<<"$J")"
[[ "$(jq -r .backup_mb <<<"$J")" -gt 80 ]] || fail "size of a backup: ${J}"
for mode in check update; do
  run space fits FDAI_DB_GUARD=$mode FDAI_DB_RESERVE_MB="$spare"
  is "no room for a backup needs a decision ($mode)" 6 '.reason == "no_backup" and .backup == "no_room" and (.removes // []) == []'
  [[ "$(ledger space)" == 1 ]] || fail "the database was changed without a backup or a decision"
done
run space fits FDAI_DB_GUARD=update FDAI_DB_RESERVE_MB="$spare" FDAI_DB_NO_BACKUP=1
is "a change without a backup after the decision" 0 '.result == "updated" and .backup == "no_room" and .applied == 2'
newdb needs_dump
sql needs_dump "CREATE UNLOGGED TABLE filler AS SELECT repeat(md5(g::text), 30) AS t FROM generate_series(1, 200000) g;" >/dev/null
bundle needs_dump 2_remove 'DROP TABLE notes;'
run needs_dump needs_dump FDAI_DB_GUARD=update FDAI_DB_ACCEPT=1 FDAI_DB_NO_BACKUP=1 FDAI_DB_RESERVE_MB=1500
is "stored data is never removed without a backup" 6 '.reason == "no_backup" and .removes[0].table == "notes"'
sql postgres 'DROP DATABASE space;' >/dev/null
newdb space
run space fits FDAI_DB_GUARD=update FDAI_DB_RESERVE_MB=99999999
is "too little space" 6 '.reason == "disk" and .free_mb < .reserve_mb'
sql postgres 'ALTER DATABASE space SET default_transaction_read_only = on;'
run space fits FDAI_DB_GUARD=update
is "a read-only server" 6 '.reason == "read_only"'
newdb held
hold() { docker exec -d -e PGPASSWORD=fdai "$C" psql -h 127.0.0.1 -U fdai -d held -c "BEGIN; $1; SELECT pg_sleep($2);"; sleep 1; }
hold 'SELECT count(*) FROM orders' 14
run held fits FDAI_DB_GUARD=update
is "a change waits for other work and then applies" 0 '.trial == "busy" and .result == "updated" and .applied == 2'
newdb twice
docker exec -d -e PGPASSWORD=fdai "$C" psql -h 127.0.0.1 -U fdai -d twice -c 'SELECT pg_advisory_lock(7310582640113), pg_sleep(9);'
sleep 1
run twice fits FDAI_DB_GUARD=update
is "a second migration of the same database is refused" 6 '.reason == "running"'
[[ "$(ledger twice)" == 1 ]] || fail "the refused run changed the database"

}

managed() {
# --- a job that is killed in the middle ---
newdb killed
bundle killed 2_first 'ALTER TABLE notes ADD COLUMN a int;' 3_slow 'ALTER TABLE notes ADD COLUMN b int; SELECT pg_sleep(4);'
docker exec -d -u 65532:65532 -e PGHOST=127.0.0.1 -e PGUSER=fdai -e PGPASSWORD=fdai -e PGDATABASE=killed "$C" sh /w/runner.sh /w/killed.sql
for _ in $(seq 1 40); do [[ "$(ledger killed)" == 2 ]] && break; sleep 0.2; done
docker exec "$C" sh -c 'for p in /proc/[0-9]*; do if { tr "\0" " " < $p/cmdline; } 2>/dev/null | grep -q "^sh /w/runner.sh /w/killed.sql"; then kill -9 "${p#/proc/}"; fi; done; for p in /proc/[0-9]*; do if { tr "\0" " " < $p/cmdline; } 2>/dev/null | grep -q "^psql -X"; then kill -9 "${p#/proc/}"; fi; done; true'
run killed killed FDAI_DB_GUARD=update FDAI_DB_LOCK_WAIT=20
is "a killed run is continued by the next one" 0 '.result == "updated"'
[[ "$(ledger killed)" == 3 && "$(sql killed "SELECT count(*) FROM pg_attribute WHERE attrelid = 'notes'::regclass AND attname IN ('a', 'b');")" == 2 ]] || fail "the killed run left the database incomplete"

# --- a managed server: the role is no superuser, so Azure tells the free space and keeps the backups ---
sql postgres "CREATE ROLE app LOGIN PASSWORD 'fdai' CREATEROLE;" >/dev/null
sql postgres 'CREATE DATABASE managed OWNER app;' >/dev/null
PGROLE=app run managed base
[[ "$RC" -eq 0 ]] || fail "managed base: ${OUT}"
PGROLE=app sql managed "INSERT INTO orders SELECT g, 'code-' || g, g FROM generate_series(1, 100) g;"
PGROLE=app run managed fits FDAI_DB_GUARD=check
is "managed server without known free space" 0 '.result == "ok" and (has("free_mb") | not)'
PGROLE=app run managed fits FDAI_DB_GUARD=update FDAI_DB_FREE_MB=100
is "managed server that would become read-only" 6 '.reason == "disk" and .free_mb == 100'
PGROLE=app run managed fits FDAI_DB_GUARD=update FDAI_DB_FREE_MB=9000
is "managed server" 0 '.result == "updated" and (has("backup") | not)'
}

declare -A PIDS=()
for g in "${GROUPS_OF_CASES[@]}"; do
  (trap - EXIT; start "$g"; "$g") > "$WORK/$g.log" 2>&1 &
  PIDS[$g]=$!
done
failed=0
for g in "${GROUPS_OF_CASES[@]}"; do
  wait "${PIDS[$g]}" || failed=1
  cat "$WORK/$g.log"
done
[[ "$failed" -eq 0 ]] || fail "at least one case failed"
echo "PASS database guard"
