#!/usr/bin/env bash
# Regression suite for aks-postgres-backup.sh.
#
# Static checks always run. The live checks make a real backup and a real restore of the full FDAI
# schema in throwaway pgvector containers when Docker is usable (set FDAI_SKIP_PG_MIGRATION_TEST=1 to
# skip them). A stand-in for kubectl passes "exec" on to the container; the database side is real:
#   1. a backup during writes is one consistent snapshot, and it equals the restored database;
#   2. a plain restore leaves the live database alone;
#   3. --replace refuses while a client is connected, then switches and keeps the old database;
#   4. a damaged backup, and a restore that differs from the backup, are refused;
#   5. a new server without any FDAI role accepts the backup (lost volume).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
# shellcheck source=../lib/az-common.sh
source "$ROOT/scripts/deployment/azure/lib/az-common.sh"
SCRIPT="$ROOT/scripts/deployment/azure/aks-postgres-backup.sh"

fail() { echo "FAIL: $*" >&2; exit 1; }
WORK="$(mktemp -d)"
CONTAINERS=()
cleanup() {
  [[ ${#CONTAINERS[@]} -eq 0 ]] || docker rm -fv "${CONTAINERS[@]}" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

# --- static checks ---------------------------------------------------------------------------
rc=0; "$SCRIPT" >/dev/null 2>&1 || rc=$?
[[ "$rc" -eq 2 ]] || fail "a call without a command must be a usage error (rc=${rc})"
rc=0; "$SCRIPT" backup --dir "$WORK/x" --replace >/dev/null 2>&1 || rc=$?
[[ "$rc" -eq 2 ]] || fail "backup must refuse --replace (rc=${rc})"
if grep -nE 'DROP |dropdb|DELETE FROM|TRUNCATE|POSTGRES_PASSWORD|PGPASSWORD' "$SCRIPT"; then
  fail "the script must not delete data or handle a password"
fi
echo "PASS static checks"

# --- live checks -----------------------------------------------------------------------------
if [[ "${FDAI_SKIP_PG_MIGRATION_TEST:-0}" == "1" ]] || ! command -v docker >/dev/null 2>&1 || ! docker info >/dev/null 2>&1; then
  echo "SKIP live backup and restore checks (Docker unavailable or FDAI_SKIP_PG_MIGRATION_TEST=1)"
  exit 0
fi
IMAGE="${FDAI_PG_MIGRATION_TEST_IMAGE:-pgvector/pgvector:pg16}"
if ! docker image inspect "$IMAGE" >/dev/null 2>&1 && ! docker pull -q "$IMAGE" >/dev/null 2>&1; then
  echo "SKIP live backup and restore checks (could not pull ${IMAGE})"
  exit 0
fi

mkdir "$WORK/bin" "$WORK/sql"
cat > "$WORK/bin/kubectl" <<'SHIM'
#!/usr/bin/env bash
[[ "$1 $2" == "-n fdai" ]] || exit 9
shift 2
case "$1" in
  get) exec docker inspect --format ok "$3" ;;
  exec) [[ "$2 $4 $5 $6" == "-i -c postgres --" ]] || exit 9; pod="$3"; shift 6; exec docker exec -i "$pod" "$@" ;;
  *) exit 9 ;;
esac
SHIM
chmod +x "$WORK/bin/kubectl"
export PATH="$WORK/bin:$PATH"

{
  printf 'CREATE EXTENSION IF NOT EXISTS pgcrypto;\nCREATE EXTENSION IF NOT EXISTS "uuid-ossp";\nCREATE EXTENSION IF NOT EXISTS vector;\n'
  {
    jq -r '.files[]' "$ROOT/migrations/0000_execution_order.json"
    find "$ROOT/migrations" -maxdepth 1 -type f -name '00[0-9][0-9]_*.sql' ! -name '0000_*' ! -name '0001_*' -printf '%f\n' | sort
  } | awk '!seen[$0]++' | while IFS= read -r rel; do
    [[ -f "$ROOT/migrations/$rel" ]] || continue
    printf '\n-- %s\n' "$rel"; cat "$ROOT/migrations/$rel"; printf '\n'
  done
} > "$WORK/sql/full.sql"
fdai_ledger_migrator_script > "$WORK/sql/runner.sh"
chmod 0755 "$WORK" "$WORK/sql"; chmod 0644 "$WORK/sql"/*

# The same user and limits as the container in deploy_rs/k8s-postgres-statefulset.yaml.
start_server() {
  CONTAINERS+=("$1")
  docker run -d --name "$1" --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
    --user 999:999 --tmpfs /tmp --tmpfs /var/run/postgresql:uid=999 \
    -e POSTGRES_USER=fdaiadmin -e POSTGRES_DB=fdai -e POSTGRES_PASSWORD=throwaway \
    -v "$WORK/sql:/w:ro" "$IMAGE" >/dev/null
  local _
  for _ in $(seq 1 60); do
    docker exec "$1" pg_isready -h 127.0.0.1 -U fdaiadmin -d fdai >/dev/null 2>&1 && return 0
    sleep 1
  done
  fail "PostgreSQL did not start in $1"
}
q() { docker exec -i "$1" psql -X -At -v ON_ERROR_STOP=1 -U fdaiadmin -d "$2" -c "$3"; }
AUDIT="INSERT INTO audit_log(event_id, actor, action_kind, mode, entry, previous_hash, entry_hash)
  SELECT gen_random_uuid(), 'test', 'test', 'shadow', jsonb_build_object('text', E'line\n| \"quoted\" ' || i), md5((i - 1)::text), md5(i::text) FROM"

A="fdai-backup-test-a-$$"; B="fdai-backup-test-b-$$"
start_server "$A"
docker exec -e PGUSER=fdaiadmin -e PGDATABASE=fdai "$A" sh /w/runner.sh /w/full.sql >/dev/null 2>&1 || fail "could not load the FDAI schema"
q "$A" fdai "$AUDIT generate_series(1, 2000) i" >/dev/null
q "$A" fdai "REVOKE TEMPORARY ON DATABASE fdai FROM PUBLIC; GRANT CONNECT ON DATABASE fdai TO fdai_core" >/dev/null

# 1. Backup while another client writes.
(for i in $(seq 2001 2060); do q "$A" fdai "$AUDIT generate_series($i, $i) i" >/dev/null; done) &
writer=$!
"$SCRIPT" backup --pod "$A" --dir "$WORK/backup" >"$WORK/out" 2>&1 || fail "backup failed: $(cat "$WORK/out")"
wait "$writer"
saved="$(sed -n 's/^table|public.audit_log|\([0-9]*\)|.*/\1/p' "$WORK/backup/checks")"
[[ "$saved" -ge 2000 && "$saved" -le 2060 ]] || fail "unexpected number of audit records in the backup: ${saved}"
[[ "$(stat -c %a "$WORK/backup") $(stat -c %a "$WORK/backup/fdai.dump")" == "700 600" ]] || fail "other users can read the backup"
grep -qi 'password' "$WORK/backup/roles.sql" && fail "the roles file contains a password"
[[ -z "$(docker exec "$A" sh -c 'ls -d /tmp/fdai-backup.* 2>/dev/null')" ]] || fail "backup files remain in the pod"
"$SCRIPT" backup --pod "$A" --dir "$WORK/backup" >/dev/null 2>&1 && fail "an existing backup was overwritten"

# 2. A plain restore equals the backup and leaves the live database alone.
"$SCRIPT" restore --pod "$A" --dir "$WORK/backup" >"$WORK/out" 2>&1 || fail "restore failed: $(cat "$WORK/out")"
grep -q 'VERIFIED' "$WORK/out" || fail "restore did not compare the tables"
[[ "$(q "$A" fdai 'SELECT count(*) FROM audit_log')" == "2060" ]] || fail "a plain restore changed the live database"
echo "PASS consistent backup during writes + verified restore"

# 3. Switch over.
q "$A" fdai "SELECT pg_sleep(600)" >/dev/null 2>&1 &
for _ in $(seq 1 50); do [[ "$(q "$A" postgres "SELECT count(*) FROM pg_stat_activity WHERE query LIKE 'SELECT pg_sleep%'")" == "1" ]] && break; sleep 0.1; done
rc=0; "$SCRIPT" restore --pod "$A" --dir "$WORK/backup" --replace >"$WORK/out" 2>&1 || rc=$?
[[ "$rc" -eq 2 ]] && grep -q 'psql from the pod: 1' "$WORK/out" || fail "--replace did not refuse an open connection (rc=${rc}): $(cat "$WORK/out")"
q "$A" postgres "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE query LIKE 'SELECT pg_sleep%'" >/dev/null
"$SCRIPT" restore --pod "$A" --dir "$WORK/backup" --replace >"$WORK/out" 2>&1 || fail "--replace failed: $(cat "$WORK/out")"
[[ "$(q "$A" fdai 'SELECT count(*) FROM audit_log')" == "$saved" ]] || fail "the live database is not the restored one"
old="$(q "$A" postgres "SELECT datname FROM pg_database WHERE datname LIKE 'fdai_before_%'")"
[[ "$(q "$A" "$old" 'SELECT count(*) FROM audit_log')" == "2060" ]] || fail "the previous database was not kept complete"
q "$A" fdai "$AUDIT generate_series(9001, 9001) i" >/dev/null || fail "the restored database does not accept new audit records"
echo "PASS switch over"

# 4. Damaged and different data.
cp -r "$WORK/backup" "$WORK/damaged"; printf x >> "$WORK/damaged/fdai.dump"
"$SCRIPT" restore --pod "$A" --dir "$WORK/damaged" >"$WORK/out" 2>&1 && fail "a damaged backup was restored"
cp -r "$WORK/backup" "$WORK/different"
sed -i 's/^\(table|public.audit_log|[0-9]*\)|.*/\1|1/' "$WORK/different/checks"
(cd "$WORK/different" && sha256sum fdai.dump checks roles.sql > SHA256SUMS)
"$SCRIPT" restore --pod "$A" --dir "$WORK/different" --replace >"$WORK/out" 2>&1 && fail "a restore that differs from the backup was accepted"
grep -q 'differs from the backup' "$WORK/out" || fail "the difference was not reported: $(cat "$WORK/out")"
[[ "$(q "$A" fdai 'SELECT count(*) FROM audit_log')" == "$((saved + 1))" ]] || fail "a refused restore changed the live database"
echo "PASS damaged and different backups are refused"

# 5. A new server, as after a lost volume.
start_server "$B"
"$SCRIPT" restore --pod "$B" --dir "$WORK/backup" --replace >"$WORK/out" 2>&1 || fail "restore on a new server failed: $(cat "$WORK/out")"
[[ "$(q "$B" fdai 'SELECT count(*) FROM audit_log')" == "$saved" ]] || fail "the new server does not have the audit records"
[[ "$(q "$B" fdai "SELECT has_table_privilege('fdai_core', 'audit_log', 'SELECT'), has_database_privilege('fdai_operator', 'fdai', 'TEMPORARY')")" == \
   "$(q "$A" fdai "SELECT has_table_privilege('fdai_core', 'audit_log', 'SELECT'), has_database_privilege('fdai_operator', 'fdai', 'TEMPORARY')")" ]] \
  || fail "the privileges of the FDAI roles differ on the new server"
docker exec -e PGUSER=fdaiadmin -e PGDATABASE=fdai "$B" sh /w/runner.sh /w/full.sql 2>&1 | grep -q 'applied=0 ' || fail "the restored database lost its migration ledger"
echo "PASS restore on a new server"
echo "OK: aks-postgres-backup"
