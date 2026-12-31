# shellcheck shell=bash
# Checks of the database before and while an update changes it. Sourced by az-common.sh.
#
# fdai_database_guard_script prints a part of the ledger migrator (see fdai_ledger_migrator_script), which runs
# as POSIX sh inside the migrator image. The environment decides what it does:
#   FDAI_DB_GUARD=         no check; an installation into an empty database needs none
#   FDAI_DB_GUARD=check    check only: every statement of the check is rolled back, then the job ends
#   FDAI_DB_GUARD=update   check, make the return point of a self-hosted database, then apply the files
#   FDAI_DB_GUARD=return*  go back to the return point (database-return-point.sh)
#   FDAI_DB_GUARD=restore-drill  read a restored server and compare it (database-return-point.sh)
#   FDAI_DB_ACCEPT=1       a person agreed that the update removes stored data or breaks the earlier version
#   FDAI_DB_NO_BACKUP=1    a person agreed to change a self-hosted database although no backup can be made. It does
#                          not count for an update that removes stored data
#   FDAI_DB_FREE_MB        free space of a managed server, which PostgreSQL itself cannot see
#   FDAI_DB_RESERVE_MB     space that must stay free (a managed server refuses writes before the disk is full)
#   FDAI_DB_TRIAL_MAX_MB   larger tables are not locked for the trial run (default 256)
#
# The check reads which existing tables the missing files change and how large they are, and runs these files
# against the real data in one transaction that always rolls back. So a row that breaks a new rule, or a table that
# somebody changed by hand, is found before the first change. A file that touches a large table is left out of the
# trial, because the trial holds the locks of that table. If such a file fails later, PostgreSQL undoes that file,
# the files before it stay recorded, and the next run continues there.
#
# The result is one line for the Lifecycle Hub: FDAI_DATABASE_JSON={...}. It names tables, rules and files, but
# never a stored value. Exit code 6: blocked, nothing was changed.
#
# shellcheck source=database-return-point.sh
source "${BASH_SOURCE[0]%/*}/database-return-point.sh"

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# A large table can take hours to change, and stopping the change in the middle wastes all of it. Used by the
# updater and by the installer for the time that they wait.
FDAI_DB_JOB_SECS="${FDAI_MIGRATION_TIMEOUT_SECS:-14400}"

fdai_database_guard_script() {
  fdai_database_guard_checks_script
  fdai_database_return_point_script
}
fdai_database_guard_checks_script() {
  cat <<'FDAI_DATABASE_GUARD_EOF'
GUARD="${FDAI_DB_GUARD:-}"
DUMP_DIR=/var/lib/postgresql/data
R_TRIAL=none R_TESTED=0 R_DEL="" R_FREE="${FDAI_DB_FREE_MB:-}" R_BACKUP="" R_BACKUP_MB="" R_BACKUP_AT="" R_BACKUP_FILE_MB="" NEED=0 R_NEWER=0 R_LEGACY=0 R_PENDING=0 EFF=""
RESERVE="${FDAI_DB_RESERVE_MB:-512}"
APPLIED=0
# Which existing tables a file changes, and how: "<file> <kind> <1 when writers are not blocked> <table>".
# Bodies of functions are left out, because they do not run now.
cat > "$W/effects.awk" <<'FDAI_AWK_EOF'
function emit(kind, online, tab) {
  gsub(/"/, "", tab); sub(/^public\./, "", tab)
  if (tab ~ /^[a-z_][a-z0-9_.]*$/ && tab !~ /^(on|or|only|set|if)$/) print file, kind, online, tab
}
function last(s,   p, k) { k = split(s, p, " "); return p[k] }
function classify(t,   r, tab, i, k, p) {
  if (match(t, /create (unique )?index (concurrently )?(if not exists )?([a-z0-9_".]+ )?on (only )?[a-z0-9_".]+/)) {
    r = substr(t, RSTART, RLENGTH); emit("index", r ~ / concurrently / ? 1 : 0, last(r))
  }
  if (match(t, /drop table (if exists )?[a-z0-9_"., ]+/)) {
    r = substr(t, RSTART, RLENGTH); sub(/drop table (if exists )?/, "", r); sub(/ (cascade|restrict).*/, "", r)
    k = split(r, p, ","); for (i = 1; i <= k; i++) { gsub(/ /, "", p[i]); emit("drop", 0, p[i]) }
  }
  if (match(t, /alter table (if exists )?(only )?[a-z0-9_".]+ /)) {
    tab = last(substr(t, RSTART, RLENGTH - 1)); r = " " substr(t, RSTART + RLENGTH)
    if (r ~ / drop column /) emit("dropcol", 0, tab)
    if (r ~ / rename / && r !~ / rename constraint /) emit("rename", 0, tab)
    if (r ~ / set schema /) emit("rename", 0, tab)
    if (r ~ / alter (column )?[a-z0-9_"]+ (set data )?type /) emit("rewrite", 0, tab)
    if (r ~ / add constraint | set not null| add (primary|foreign|unique|check|exclude)/) emit("check", 0, tab)
  }
  if (match(t, /delete from (only )?[a-z0-9_".]+/)) emit("delete", 0, last(substr(t, RSTART, RLENGTH)))
  if (match(t, /truncate (table )?(only )?[a-z0-9_".]+/)) emit("truncate", 0, last(substr(t, RSTART, RLENGTH)))
  if (match(t, /update (only )?[a-z0-9_".]+ (as )?([a-z0-9_]+ )?set /)) {
    r = substr(t, RSTART + 7, RLENGTH); sub(/^only /, "", r); split(r, p, " "); emit("data", 0, p[1])
  }
}
{ sub(/--.*/, ""); all = all " " tolower($0) }
END {
  gsub(/[ \t\r]+/, " ", all)
  while (match(all, /create (or replace )?(function|procedure) /)) {
    head = substr(all, 1, RSTART - 1); rest = substr(all, RSTART + RLENGTH)
    if (match(rest, /\$[a-z0-9_]*\$/) && (index(rest, ";") == 0 || index(rest, ";") > RSTART)) {
      tag = substr(rest, RSTART, RLENGTH); rest = substr(rest, RSTART + RLENGTH)
      rest = substr(rest, index(rest, tag) + length(tag))
    }
    all = head " " rest
  }
  n = split(all, st, ";"); for (s = 1; s <= n; s++) classify(st[s] " ")
}
FDAI_AWK_EOF
cat > "$W/facts.sql" <<'FDAI_SQL_EOF'
WITH e AS (
  SELECT split_part(x, ':', 1)::int AS n, split_part(x, ':', 2) AS kind, split_part(x, ':', 3) = '1' AS online,
         to_regclass(split_part(x, ':', 4)) AS oid
  FROM regexp_split_to_table(:'eff', ',') AS x WHERE x <> ''),
t AS (
  SELECT c.oid, c.oid::regclass::text AS tab, max(z.bytes) AS bytes, max(z.nrows) AS nrows, bool_or(z.filled) AS filled,
         array_agg(DISTINCT e.kind) AS kinds, count(*) FILTER (WHERE e.kind = 'index') AS indexes,
         bool_or(NOT e.online AND e.kind IN ('index', 'rewrite', 'check', 'data', 'delete')) AS pauses,
         min(e.n) FILTER (WHERE e.kind IN ('index', 'rewrite', 'check', 'data', 'delete')) AS heavy_from,
         max(e.n) FILTER (WHERE e.kind = 'delete') AS delete_in
  FROM e JOIN pg_class c ON c.oid = e.oid AND c.relkind IN ('r', 'p')
  CROSS JOIN LATERAL (
    SELECT sum(pg_total_relation_size(m.oid))::bigint AS bytes, bool_or(pg_relation_size(m.oid) > 0) AS filled,
           CASE WHEN bool_or(k.reltuples < 0) THEN NULL ELSE sum(k.reltuples)::bigint END AS nrows
    FROM (SELECT c.oid UNION SELECT p.relid FROM pg_partition_tree(c.oid) p WHERE p.isleaf) m
    JOIN pg_class k ON k.oid = m.oid AND (k.relkind = 'r' OR k.oid = c.oid)
    WHERE c.relkind = 'r' OR k.relkind = 'r') z
  GROUP BY c.oid),
d AS (SELECT to_regclass(split_part(x, '|', 2)) AS oid, split_part(x, '|', 3)::bigint AS n
  FROM regexp_split_to_table(:'del', ',') AS x WHERE x <> ''),
gone AS (
  SELECT t.tab, CASE WHEN 'drop' = ANY (kinds) THEN 'drop' WHEN 'truncate' = ANY (kinds) THEN 'truncate'
      WHEN 'dropcol' = ANY (kinds) THEN 'dropcol' ELSE 'delete' END AS how, coalesce(d.n, CASE WHEN kinds && '{drop,truncate}' THEN t.nrows END) AS nrows
  FROM t LEFT JOIN d ON d.oid = t.oid
  WHERE t.filled AND (kinds && '{drop,truncate,dropcol}' OR d.n > 0
    OR ('delete' = ANY (kinds) AND NOT (:'trial' IN ('passed', 'partial') AND delete_in <= :'tested_to'::int)))),
f AS (
  SELECT coalesce(ceil(1.2 * sum(CASE WHEN kinds && '{rewrite,data}' THEN bytes ELSE 0 END + indexes * bytes * 0.25) / 1048576), 0)::bigint AS need,
         coalesce(min(heavy_from) FILTER (WHERE bytes > :'trial_max'::bigint * 1048576), 0) AS large_from
  FROM t)
FDAI_SQL_EOF
# facts <query>: one query over the changed tables (t), what is removed (gone) and the space (f).
facts() {
  { cat "$W/facts.sql"; printf '%s\n' "$1"; } | q -tA -v eff="$EFF" -v del="$R_DEL" -v trial="$R_TRIAL" -v tested_to="$R_TESTED_TO" \
    -v trial_max="${FDAI_DB_TRIAL_MAX_MB:-256}" -v mode="$GUARD" -v result="${2:-}" -v reason="${3:-}" -v state="${4:-}" -v tab="${5:-}" \
    -v rule="${6:-}" -v file="${7:-}" -v pending="$R_PENDING" -v tested="$R_TESTED" -v applied="$APPLIED" -v newer="$R_NEWER" \
    -v legacy="$R_LEGACY" -v free="$R_FREE" -v reserve="$RESERVE" -v backup="$R_BACKUP" \
    -v backup_mb="$R_BACKUP_MB" -v backup_at="$R_BACKUP_AT" -v backup_file_mb="$R_BACKUP_FILE_MB" -v records="${R_RECORDS:-}" -f -
}
# report <result> <reason> <sqlstate> <table> <rule> <file>
report() {
  [ -n "$GUARD" ] || return 0
  facts "SELECT 'FDAI_DATABASE_JSON=' || jsonb_strip_nulls(jsonb_build_object(
    'mode', :'mode', 'result', :'result', 'reason', nullif(:'reason', ''), 'sqlstate', nullif(:'state', ''),
    'table', nullif(:'tab', ''), 'rule', nullif(:'rule', ''), 'file', nullif(:'file', ''),
    'pending', :'pending'::int, 'applied', :'applied'::int, 'tested', :'tested'::int, 'trial', :'trial',
    'newer', :'newer'::int, 'legacy', :'legacy' = '1',
    'db_mb', pg_database_size(current_database()) / 1048576, 'need_mb', (SELECT need FROM f),
    'free_mb', nullif(:'free', '')::bigint, 'reserve_mb', :'reserve'::bigint, 'backup', nullif(:'backup', ''),
    'backup_mb', nullif(:'backup_mb', '')::bigint, 'backup_at', nullif(:'backup_at', ''), 'backup_file_mb', nullif(:'backup_file_mb', '')::bigint,
    'records', nullif(:'records', '')::jsonb,
    'tables', (SELECT jsonb_agg(jsonb_build_object('name', tab, 'mb', bytes / 1048576, 'rows', nrows, 'pauses', pauses, 'kinds', kinds) ORDER BY bytes DESC, tab)
      FROM (SELECT * FROM t WHERE heavy_from IS NOT NULL ORDER BY bytes DESC, tab LIMIT 12) x),
    'removes', (SELECT jsonb_agg(jsonb_build_object('table', tab, 'how', how, 'rows', nrows) ORDER BY tab) FROM (SELECT * FROM gone ORDER BY tab LIMIT 12) x),
    'breaks_old', (SELECT jsonb_agg(tab ORDER BY tab) FROM t WHERE kinds && '{rename,drop,dropcol}')))::text;" "$@" 2>/dev/null \
    || echo "FDAI_DATABASE_JSON={\"mode\":\"$GUARD\",\"result\":\"$1\",\"reason\":\"${2:-}\"}"
}
blocked() { report blocked "$@"; echo "[fdai-pg-migrator] The database check stopped the update ($1). Nothing was changed." >&2; exit 6; }
sql_state() { grep -oE ':  [0-9A-Z]{5}: ' "$1" | tail -n 1 | tr -d ': '; }
error_field() { sed -n "s/^$2 NAME:  *//p" "$1" | tail -n 1; }
reason_for() {
  case "$1" in
    23*|22*) echo data_conflict ;;
    53100) echo disk ;;
    25006) echo read_only ;;
    42501) echo permission ;;
    55P03|40P01|40001|57014) echo busy ;;
    08*|57P*|53300|'') echo unreachable ;;
    *) echo structure_conflict ;;
  esac
}
# Files bring their own BEGIN and COMMIT. Without them the file and its record stay in one transaction.
tx_body() { sed -E '/^[[:space:]]*(BEGIN|COMMIT)[[:space:]]*;[[:space:]]*$/d' "$1"; }
self_hosted() { [ "$(q -tAc "SELECT current_setting('is_superuser') = 'on' AND current_setting('data_directory') LIKE '$DUMP_DIR%';")" = t ]; }
disk_free() {
  printf '%s\n' 'BEGIN;' 'CREATE TEMP TABLE fdai_df (l text) ON COMMIT DROP;' "COPY fdai_df FROM PROGRAM 'df -Pm $DUMP_DIR | tail -n 1';" \
    "SELECT split_part(regexp_replace(l, '[[:space:]]+', ' ', 'g'), ' ', 4) FROM fdai_df;" 'ROLLBACK;' | q -tA -f - 2>/dev/null | grep -E '^[0-9]+$' || true
}
R_TESTED_TO=0
# Runs the missing files below number $1 (0: all) in one transaction that is rolled back.
trial_run() {
  : > "$W/trial.list"
  while read -r n name; do
    [ "$1" = 0 ] || [ "$n" -lt "$1" ] || break
    grep -qiE '(^|[^_a-z])VACUUM([^_a-z]|$)' "$W/$n.sql" && break
    echo "$n $name" >> "$W/trial.list"
  done < "$W/pending"
  R_TESTED="$(wc -l < "$W/trial.list" | tr -d ' ')"
  [ "$R_TESTED" != 0 ] || { R_TRIAL=skipped; return 0; }
  limits="SET LOCAL lock_timeout = '3s'; SET LOCAL statement_timeout = '60s';"
  {
    printf 'BEGIN;\n%s\n' "$limits"; cat "$W/0.sql"
    while read -r n name; do
      printf '\n\\echo fdai_file %s %s\n' "$n" "$name"; tx_body "$W/$n.sql" | sed 's/ CONCURRENTLY//Ig'; printf '\n%s\n' "$limits"
    done < "$W/trial.list"
    printf '%s\n' 'SET CONSTRAINTS ALL IMMEDIATE;' '\echo fdai_end'
    echo "SELECT 'fdai_del|' || quote_ident(schemaname) || '.' || quote_ident(relname) || '|' || n_tup_del FROM pg_stat_xact_user_tables WHERE n_tup_del > 0;"
    echo 'ROLLBACK;'
  } > "$W/trial.sql"
  if q -v VERBOSITY=verbose -tA -f "$W/trial.sql" > "$W/trial.out" 2> "$W/trial.err"; then
    R_DEL="$(grep '^fdai_del|' "$W/trial.out" | tr '\n' ',')"
    R_TESTED_TO="$(tail -n 1 "$W/trial.list" | cut -d' ' -f1)"
    R_TRIAL=passed; [ "$R_TESTED" = "$R_PENDING" ] || R_TRIAL=partial
    return 0
  fi
  R_TESTED=0
  state="$(sql_state "$W/trial.err")"
  # 55P04: a new value of an enum cannot be used in the transaction that adds it. That is a limit of the trial only.
  case "$(reason_for "$state")/$state" in busy/*|*/55P04) R_TRIAL=busy; return 0 ;; esac
  R_TRIAL=failed
  grep -vE '^(DETAIL|CONTEXT|LOCATION):' "$W/trial.err" | tail -n 6 >&2
  blocked "$(reason_for "$state")" "$state" "$(error_field "$W/trial.err" TABLE)" "$(error_field "$W/trial.err" CONSTRAINT)" \
    "$(grep '^fdai_file ' "$W/trial.out" | tail -n 1 | cut -d' ' -f3)"
}
# One file on the volume of the database, and the one before it. The database program itself writes it, so no
# password and no other machine is needed.
backup_room() {
  R_BACKUP_MB="$(q -tAc 'SELECT pg_database_size(current_database()) / 1048576 / 2;')"
  if [ -z "$R_FREE" ]; then R_BACKUP=failed; return 1; fi
  if [ "$R_FREE" -lt $((R_BACKUP_MB + NEED + RESERVE)) ]; then R_BACKUP=no_room; return 1; fi
}
backup_database() {
  backup_room || return 0
  db="$(q -tAc 'SELECT current_database();')"; user="$(q -tAc 'SELECT current_user;')"
  case "$db$user" in *[!A-Za-z0-9_-]*) R_BACKUP=failed; return 0 ;; esac
  echo "[fdai-pg-migrator] Backing up the database to $DUMP_DIR/fdai-pre-update.dump..."
  d="$DUMP_DIR/fdai-pre-update"
  if q -c "COPY (SELECT 1) TO PROGRAM 'cat >/dev/null; pg_dump -w -U $user -d $db -Fc -f $d.part && pg_restore -f /dev/null $d.part && { [ ! -f $d.dump ] || mv -f $d.dump $d.previous.dump; } && mv -f $d.part $d.dump';" > "$W/log" 2>&1; then
    R_BACKUP=done
    return_file && { R_BACKUP_AT="$RP_AT"; R_BACKUP_FILE_MB="$RP_MB"; } || true
  else
    R_BACKUP=failed; tail -n 5 "$W/log" >&2
  fi
}
# protect_data <removed tables>: no change of a self-hosted database without a backup, unless a person agreed.
protect_data() {
  self_hosted || return 0
  [ "$GUARD" != update ] || drop_returned
  R_FREE="$(disk_free)"
  if [ "$GUARD" = update ]; then backup_database; else backup_room || true; fi
  case "$R_BACKUP" in ''|done) return 0 ;; esac
  [ "$1" = 0 ] && [ "${FDAI_DB_NO_BACKUP:-}" = 1 ] || blocked no_backup
}
# What an earlier return to an earlier version kept. The new return point takes its place.
drop_returned() {
  live="$(q -tAc 'SELECT current_database();')"
  drop_db "${live}_return"; drop_db "${live}_replaced"
}
guard_database() {
  case "$GUARD" in return*) return_to_point; exit 0 ;; restore-drill) restore_drill; exit 0 ;; esac
  [ "$(q -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public' AND table_name <> 'fdai_schema_migrations';")" != 0 ] || { GUARD=""; [ "$FDAI_DB_GUARD" != check ] || exit 0; return 0; }
  : > "$W/recorded"
  if [ "$(q -tAc "SELECT to_regclass('public.fdai_schema_migrations') IS NOT NULL;")" = t ]; then
    q -tAc 'SELECT name FROM public.fdai_schema_migrations;' > "$W/recorded"
  fi
  [ -s "$W/recorded" ] || R_LEGACY=1
  awk -v r="$W/recorded" 'BEGIN { while ((getline l < r) > 0) seen[l] = 1 } !($2 in seen)' "$W/index" > "$W/pending"
  R_NEWER="$(awk -v i="$W/index" 'BEGIN { while ((getline l < i) > 0) { split(l, p, " "); seen[p[2]] = 1 } } !($0 in seen)' "$W/recorded" | wc -l | tr -d ' ')"
  [ "$(q -tAc "SELECT current_setting('transaction_read_only') = 'on' OR pg_is_in_recovery();")" = f ] || blocked read_only
  if [ "$R_LEGACY" = 1 ]; then protect_data 0; return 0; fi
  R_PENDING="$(wc -l < "$W/pending" | tr -d ' ')"
  if [ "$R_PENDING" = 0 ]; then
    # Nothing changes in the structure, so a missing return point does not hold up the new apps. They write too, though.
    [ "$GUARD" != update ] || ! self_hosted || { drop_returned; R_FREE="$(disk_free)"; backup_database; }
    return 0
  fi
  while read -r n name; do awk -v file="$n" -f "$W/effects.awk" "$W/$n.sql"; done < "$W/pending" | sort -u > "$W/effects"
  EFF="$(tr ' ' ':' < "$W/effects" | tr '\n' ',')"
  trial_run "$(facts 'SELECT large_from FROM f;')"
  NEED="$(facts 'SELECT need FROM f;')"
  if self_hosted; then R_FREE="$(disk_free)"; fi
  if [ -n "$R_FREE" ] && [ "$R_FREE" -lt $((NEED + RESERVE)) ]; then blocked disk; fi
  removes="$(facts 'SELECT count(*) FROM gone;')"
  breaks="$(facts "SELECT count(*) FROM t WHERE kinds && '{rename,drop,dropcol}';")"
  if [ "$removes$breaks" != 00 ] && [ "${FDAI_DB_ACCEPT:-}" != 1 ]; then blocked needs_consent; fi
  protect_data "$removes"
}
FDAI_DATABASE_GUARD_EOF
}
