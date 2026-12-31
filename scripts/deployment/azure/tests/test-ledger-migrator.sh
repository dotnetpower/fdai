#!/usr/bin/env bash
# Regression suite for the ledger-aware PostgreSQL migrator (lib/az-common.sh
# fdai_ledger_migrator_script / fdai_ledger_migrator_cmd) and the migration execution order.
#
# Static checks always run. The live checks apply the real migration bundle to a throwaway
# pgvector container when Docker is usable (set FDAI_SKIP_PG_MIGRATION_TEST=1 to skip them):
#   1. fresh database: every file applies, in execution order;
#   2. re-run: nothing re-applies (the old full-bundle replay failed here on plain CREATE INDEX);
#   3. legacy database built by the old full-bundle runner from an older bundle (missing the
#      newest file): older files are adopted without replay, the newest file applies, and the
#      resulting schema is identical to a fresh install;
#   4. legacy database that already has every file: all are adopted and none runs again, even
#      trailing idempotent files whose probe succeeds. Only trailing files that build indexes
#      online (they cannot be probed) run once more, with the same resulting schema;
#   5. a broken new file after the ledger exists fails closed with exit 3.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
# shellcheck source=../lib/az-common.sh
source "$ROOT/scripts/deployment/azure/lib/az-common.sh"

fail() { echo "FAIL: $*" >&2; exit 1; }
WORK="$(mktemp -d)"
CONTAINER=""
cleanup() {
  [[ -n "$CONTAINER" ]] && docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

# Same bundle layout as build_migration_sql in deploy-console-azure.sh / publish-console-release.sh.
build_bundle() {
  local mdir="$ROOT/migrations" rel
  printf 'CREATE EXTENSION IF NOT EXISTS pgcrypto;\nCREATE EXTENSION IF NOT EXISTS "uuid-ossp";\nCREATE EXTENSION IF NOT EXISTS vector;\n'
  {
    jq -r '.files[]' "$mdir/0000_execution_order.json"
    find "$mdir" -maxdepth 1 -type f -name '00[0-9][0-9]_*.sql' ! -name '0000_*' ! -name '0001_*' -printf '%f\n' | sort
  } | awk '!seen[$0]++' | while IFS= read -r rel; do
    [[ -f "$mdir/$rel" ]] || continue
    printf '\n-- %s\n' "$rel"
    cat "$mdir/$rel"
    printf '\n'
  done
}

# --- static checks ---------------------------------------------------------------------------
fdai_ledger_migrator_script > "$WORK/runner.sh"
sh -n "$WORK/runner.sh" || fail "ledger runner is not valid POSIX sh"
cmd="$(fdai_ledger_migrator_cmd /tmp/x.sql)"
b64="$(sed -E 's/.*printf %s ([A-Za-z0-9+\/=]+) \| base64 -d.*/\1/' <<<"$cmd")"
[[ "$(printf %s "$b64" | base64 -d)" == "$(cat "$WORK/runner.sh")" ]] || fail "fdai_ledger_migrator_cmd does not embed the runner verbatim"
[[ "$cmd" == *'exec /bin/sh "$_fdai_m" /tmp/x.sql' ]] || fail "fdai_ledger_migrator_cmd does not pass the bundle path"
if grep -rqE '^-- [A-Za-z0-9_./-]+\.sql$' --include='*.sql' "$ROOT/migrations"; then
  fail "a migration file contains a line that looks like a bundle file header ('-- <name>.sql'); the runner would split there"
fi
build_bundle > "$WORK/full.sql"
headers="$(grep -cE '^-- [A-Za-z0-9_./-]+\.sql$' "$WORK/full.sql")"
expected="$(jq -r '.total_files' "$ROOT/migrations/0000_execution_order.json")"
[[ "$headers" == "$expected" ]] || fail "bundle has ${headers} file headers, execution order declares ${expected}"
# The update runs its database job from the library.
for s in deploy-console-azure.sh lib/update-database-job.sh publish-console-release.sh; do
  grep -q 'fdai_ledger_migrator_' "$ROOT/scripts/deployment/azure/$s" || fail "$s does not use the ledger migrator"
done
if grep -nE 'exec /usr/local/bin/fdai-run-migrations.sh|ON_ERROR_STOP=1 -f /tmp/fdai-migrations.sql' \
  "$ROOT/scripts/deployment/azure/deploy-console-azure.sh" "$ROOT/scripts/deployment/azure/update-console-azure.sh" "$ROOT/scripts/deployment/azure/lib/update-database-job.sh" "$ROOT/scripts/deployment/azure/publish-console-release.sh"; then
  fail "a migration path still replays the whole bundle instead of using the ledger runner"
fi
echo "PASS static ledger migrator checks (${headers} files)"

# --- live checks -----------------------------------------------------------------------------
if [[ "${FDAI_SKIP_PG_MIGRATION_TEST:-0}" == "1" ]] || ! command -v docker >/dev/null 2>&1 || ! docker info >/dev/null 2>&1; then
  echo "SKIP live ledger migrator checks (Docker unavailable or FDAI_SKIP_PG_MIGRATION_TEST=1)"
  exit 0
fi
IMAGE="${FDAI_PG_MIGRATION_TEST_IMAGE:-pgvector/pgvector:pg16}"
if ! docker image inspect "$IMAGE" >/dev/null 2>&1 && ! docker pull -q "$IMAGE" >/dev/null 2>&1; then
  echo "SKIP live ledger migrator checks (could not pull ${IMAGE})"
  exit 0
fi
chmod 0755 "$WORK"
chmod 0644 "$WORK"/*
CONTAINER="fdai-ledger-migrator-test-$$"
docker run -d --name "$CONTAINER" -e POSTGRES_USER=fdai -e POSTGRES_PASSWORD=fdai -e POSTGRES_DB=postgres \
  -v "$WORK:/w:ro" "$IMAGE" >/dev/null
for _ in $(seq 1 60); do
  docker exec "$CONTAINER" pg_isready -h 127.0.0.1 -U fdai >/dev/null 2>&1 && break
  sleep 1
done
sleep 2
pg() { docker exec -e PGHOST=127.0.0.1 -e PGUSER=fdai -e PGPASSWORD=fdai -e PGDATABASE="$1" "$CONTAINER" "${@:2}"; }
mkdb() { pg postgres psql -q -c "CREATE DATABASE $1" >/dev/null; }
# The migrator image runs as this user, which has no account or home in the image.
run() {
  docker exec -u 65532:65532 -e PGHOST=127.0.0.1 -e PGUSER=fdai -e PGPASSWORD=fdai -e PGDATABASE="$1" \
    "$CONTAINER" sh /w/runner.sh "$2" 2>&1
}
schema() { pg "$1" pg_dump -s --no-owner | grep -vE '^(--|\\restrict|\\unrestrict)' | grep -v '^ *$' | grep -v fdai_schema_migrations | sort; }

mkdb fresh
out="$(run fresh /w/full.sql)" || fail "fresh install failed: ${out}"
grep -q "applied=${expected} already_recorded=0" <<<"$out" || fail "fresh install did not apply every file: ${out}"
grep -q "ledger_total=${expected}" <<<"$out" || fail "fresh install did not verify ledger_total=${expected}: ${out}"
[[ "$(pg fresh psql -tAc "SELECT has_schema_privilege('fdai_core', 'public', 'USAGE') AND has_schema_privilege('fdai_operator', 'public', 'USAGE') AND has_schema_privilege('fdai_executor', 'public', 'USAGE');")" == "t" ]] \
  || fail "core runtime roles missing USAGE on schema public after fresh install"
out="$(run fresh /w/full.sql)" || fail "re-run failed: ${out}"
grep -q "applied=0 already_recorded=${expected}" <<<"$out" || fail "re-run re-applied files: ${out}"
echo "PASS fresh install + runtime role grants + idempotent re-run"

# Legacy prebuilt migrator images (e.g. 0.5.12..0.5.20) placed services/0104 before services/0107.
# Verify the runtime ledger migrator reorders 0107 before 0104 so fresh installs succeed identically.
awk '
  /^-- [A-Za-z0-9_.\/-]+\.sql$/ {
    if (cur == "107") { s107 = buf }
    else if (cur == "104") { s104 = buf; printf "%s", s104; printf "%s", s107; s104 = ""; s107 = "" }
    else if (buf != "") { printf "%s", buf }
    buf = $0 "\n"
    if ($0 == "-- services/0107_branches__document-ingestion-api__versions__20260905_sharepoint_delta_state.sql") cur = "107"
    else if ($0 == "-- services/0104_branches__document-ingestion-api__versions__20260905_native_sharepoint_connector_state.sql") cur = "104"
    else cur = ""
    next
  }
  { buf = buf $0 "\n" }
  END { if (buf != "") printf "%s", buf }
' "$WORK/full.sql" > "$WORK/legacy-order.sql"
chmod 0644 "$WORK/legacy-order.sql"
mkdb legacyorder
out="$(run legacyorder /w/legacy-order.sql)" || fail "legacy-ordered (0104 before 0107) fresh install failed: ${out}"
grep -q "normalized legacy bundle order (services/0107 before services/0104)" <<<"$out" || fail "legacy bundle order normalization was not triggered: ${out}"
grep -q "applied=${expected} already_recorded=0" <<<"$out" || fail "legacy-ordered fresh install did not apply all files: ${out}"
diff <(schema fresh) <(schema legacyorder) >"$WORK/legacyorder.diff" || fail "normalized legacy-order schema differs from fresh install: $(head -20 "$WORK/legacyorder.diff")"
echo "PASS legacy-ordered bundle (0104 before 0107, e.g. 0.5.20) healed on fresh install"

last="$(grep -nE '^-- [A-Za-z0-9_./-]+\.sql$' "$WORK/full.sql" | tail -1 | cut -d: -f1)"
head -n "$((last - 1))" "$WORK/full.sql" > "$WORK/older.sql"
chmod 0644 "$WORK/older.sql"
mkdb legacy
pg legacy psql -q -v ON_ERROR_STOP=1 -f /w/older.sql >/dev/null 2>&1 || fail "legacy full-bundle replay of the older bundle failed"
out="$(run legacy /w/full.sql)" || fail "legacy adoption failed: ${out}"
grep -q 'probing which files are already applied' <<<"$out" || fail "legacy database was not adopted: ${out}"
# A file that builds an index without blocking writers cannot be probed inside a transaction. It ends
# the adoption, so it and the files after it run once more and must leave the same schema behind.
rerun_from() {
  local adopted online
  adopted="$(sed -nE 's/.*Adopted files 1\.\.([0-9]+) of .*/\1/p' <<<"$1")"
  [[ -n "$adopted" ]] || return 1
  online="$(awk -v at="$((adopted + 1))" '/^-- [A-Za-z0-9_.\/-]+\.sql$/ { n++ }
    n == at && toupper($0) ~ /CONCURRENTLY|ADD VALUE|VACUUM/ { found = 1 } END { print found + 0 }' "$WORK/full.sql")"
  # Only such a file may end the adoption before the last file that the database holds.
  [[ "$online" == 1 || "$adopted" -ge "$2" ]] || return 1
  echo "$((expected - adopted))"
}
rerun="$(rerun_from "$out" "$((expected - 1))")" || fail "legacy adoption stopped too early: ${out}"
grep -q "applied=${rerun} already_recorded=$((expected - rerun)) " <<<"$out" || fail "legacy adoption re-ran files that were already applied: ${out}"
newest="$(grep -E '^-- [A-Za-z0-9_./-]+\.sql$' "$WORK/full.sql" | tail -1 | cut -c4-)"
[[ "$(pg legacy psql -tAc "SELECT mode FROM fdai_schema_migrations WHERE name = '${newest}'")" == "applied" ]] \
  || fail "the file missing from the legacy database was not applied"
# Role pre-creation ensures even the first fresh install on a brand-new cluster has identical
# schema & GRANTs to an adopted legacy database.
diff <(schema fresh) <(schema legacy) >"$WORK/schema.diff" || fail "adopted schema differs from brand-new fresh install: $(head -20 "$WORK/schema.diff")"
echo "PASS legacy adoption (schema & grants identical to brand-new fresh install)"

mkdb legacyfull
pg legacyfull psql -q -v ON_ERROR_STOP=1 -f /w/full.sql >/dev/null 2>&1 || fail "legacy full-bundle replay of the full bundle failed"
out="$(run legacyfull /w/full.sql)" || fail "up-to-date legacy adoption failed: ${out}"
rerun="$(rerun_from "$out" "$expected")" || fail "up-to-date adoption stopped too early: ${out}"
grep -q "applied=${rerun} already_recorded=$((expected - rerun)) " <<<"$out" || fail "an up-to-date legacy database re-ran applied files (allowed ${rerun}): ${out}"
diff <(schema fresh) <(schema legacyfull) >"$WORK/legacyfull.diff" || fail "schema after up-to-date adoption differs from a fresh install: $(head -20 "$WORK/legacyfull.diff")"
out="$(run legacyfull /w/full.sql)" || fail "second run after up-to-date adoption failed: ${out}"
grep -q "applied=0 already_recorded=${expected} " <<<"$out" || fail "second run after adoption re-ran files: ${out}"
echo "PASS up-to-date legacy adoption re-runs only the ${rerun} file(s) from the last online index on"

# Idempotent files that do have an effect must never be adopted as already applied. A two-file
# bundle keeps each case short; the second file recreates an identical trigger (no effect).
mini() {
  printf '%s\n' '-- services/0001_ledger_test_base.sql' \
    'CREATE TABLE public.fdai_base (id int);' \
    "CREATE FUNCTION public.fdai_base_fn() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END';" \
    '-- services/0002_ledger_test_trigger.sql' \
    'DROP TRIGGER IF EXISTS fdai_base_trg ON public.fdai_base;' \
    'CREATE TRIGGER fdai_base_trg BEFORE UPDATE ON public.fdai_base FOR EACH ROW EXECUTE FUNCTION public.fdai_base_fn();'
}
mini > "$WORK/mini.sql"
chmod 0644 "$WORK/mini.sql"
i=0
while IFS= read -r body; do
  i=$((i + 1))
  { mini; printf '%s\n%s\n' '-- services/0003_ledger_test_effect.sql' "$body"; } > "$WORK/effect${i}.sql"
  chmod 0644 "$WORK/effect${i}.sql"
  mkdb "effect${i}"
  pg "effect${i}" psql -q -v ON_ERROR_STOP=1 -f /w/mini.sql >/dev/null 2>&1 || fail "mini bundle replay failed"
  out="$(run "effect${i}" "/w/effect${i}.sql")" || fail "effect case ${i} failed: ${out}"
  grep -q "applied=1 already_recorded=2 " <<<"$out" || fail "wrong adoption for a file with an effect (${body}): ${out}"
done <<'EFFECTS'
CREATE TABLE IF NOT EXISTS public.fdai_probe (id int);
COMMENT ON TABLE public.fdai_base IS 'probe';
CREATE SEQUENCE IF NOT EXISTS public.fdai_seq; SELECT setval('public.fdai_seq', 42);
INSERT INTO public.fdai_base VALUES (1);
GRANT SELECT ON ALL TABLES IN SCHEMA public TO PUBLIC;
CREATE OR REPLACE FUNCTION public.fdai_base_fn() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN OLD; END';
DROP TRIGGER fdai_base_trg ON public.fdai_base; CREATE TRIGGER fdai_base_trg BEFORE DELETE ON public.fdai_base FOR EACH ROW EXECUTE FUNCTION public.fdai_base_fn();
EFFECTS
echo "PASS idempotent files with an effect still run"

{ cat "$WORK/full.sql"; printf '\n-- services/9999_ledger_test_broken.sql\nALTER TABLE fdai_missing_table ADD COLUMN x int;\n'; } > "$WORK/broken.sql"
chmod 0644 "$WORK/broken.sql"
rc=0
out="$(run fresh /w/broken.sql)" || rc=$?
[[ "$rc" -eq 3 ]] || fail "broken new migration did not fail closed with exit 3 (rc=${rc}): ${out}"
grep -q "migration 'services/9999_ledger_test_broken.sql' failed" <<<"$out" || fail "failure does not name the broken file: ${out}"
[[ -z "$(pg fresh psql -tAc "SELECT 1 FROM fdai_schema_migrations WHERE name = 'services/9999_ledger_test_broken.sql'")" ]] \
  || fail "a failed migration was recorded in the ledger"
echo "PASS broken migration fails closed"
