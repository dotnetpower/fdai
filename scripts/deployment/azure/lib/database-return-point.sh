# shellcheck shell=bash
# The return point of an update: a copy of the database from right before the change that was read back in full, and
# the way to go back to it. Sourced by database-guard.sh.
#
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1
#
# fdai_database_return_point_script prints a part of the ledger migrator, which runs as POSIX sh inside the migrator
# image, next to the database. More values of FDAI_DB_GUARD belong to it:
#   return-check   puts the return point into a second database and counts the records that exist only now
#   return         the same, and then lets the two databases change places
#   return-undo    lets them change places again, so the records from after the update are back
#   restore-drill  reads all of a restored server and compares its tables with the used database, which is only read
# The database that is replaced stays on the server as <name>_replaced until the next update. So going back never
# deletes a record. A failure before the last step leaves the used database as it is, and the two renames of the
# last step happen together or not at all.
#
#   FDAI_RETURN_SOURCE_URL   a server that Azure restored to the time before the update. Without it, the copy comes
#                            from the file that the update left on the volume of the database.
#   FDAI_RETURN_AT           the time to which that server was restored, for the report
#   FDAI_RETURN_EXPECT       the time of the return point that is wanted. Another one is refused
#
# The result is one line: FDAI_RETURN_JSON={...}. It names tables and counts, never a stored value.

fdai_database_return_point_script() {
  cat <<'FDAI_DATABASE_RETURN_EOF'
RP_FILE="$DUMP_DIR/fdai-pre-update"
# in_db <database> <psql options>: a connection to another database of the same server.
in_db() {
  other="$1"; shift
  if [ -n "$CONN" ]; then
    psql "$(printf '%s' "$CONN" | sed -E "s#^([a-z]+://[^/]*/)[^?]*#\1$other#")" -X -q -v ON_ERROR_STOP=1 "$@"
  else
    PGDATABASE="$other" psql -X -q -v ON_ERROR_STOP=1 "$@"
  fi
}
# row_counts <in_db database>: "<table>|<rows>" of every table of FDAI. Very large tables are estimated.
row_counts() {
  in_db "$1" -tA -c "SELECT format('SELECT %L || ''|'' || %s;', c.relname,
      CASE WHEN pg_total_relation_size(c.oid) > 1073741824 THEN greatest(c.reltuples, 0)::bigint::text ELSE format('(SELECT count(*) FROM public.%I)', c.relname) END)
    FROM pg_class c WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r' AND c.relname <> 'fdai_schema_migrations' ORDER BY 1;" > "$W/count.sql"
  in_db "$1" -tA -f "$W/count.sql"
}
# rows_json: reads "<table>|<rows>" and prints a JSON object. Names of tables need no escaping.
rows_json() { awk -F'|' 'BEGIN { printf "{" } NF == 2 { printf "%s\"%s\":%s", (n++ ? "," : ""), $1, $2 } END { printf "}" }'; }
RP_AT="" RP_MB=""
# The time and the size of the file that the last update left.
return_file() {
  r="$(q -tAc "SELECT to_char(modification AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') || '|' || ceil(size / 1048576.0) FROM pg_stat_file('$RP_FILE.dump', true) WHERE size > 0;" 2>/dev/null || true)"
  [ -n "$r" ] || return 1
  RP_AT="${r%%|*}"; RP_MB="${r##*|}"
}
return_report() { # return_report <result> <reason>
  printf 'FDAI_RETURN_JSON={"mode":"%s","result":"%s","reason":"%s"%s%s%s}\n' "$GUARD" "$1" "${2:-}" \
    "$([ -z "$RP_AT" ] || printf ',"at":"%s"' "$RP_AT")" "$([ -z "$RP_MB" ] || printf ',"mb":%s' "$RP_MB")" \
    "$([ ! -s "$W/lost" ] || printf ',"lost":%s' "$(rows_json < "$W/lost")")$([ ! -s "$W/now" ] || printf ',"rows":%s' "$(rows_json < "$W/now")")"
}
return_stop() {
  return_report blocked "$1"
  echo "[fdai-pg-migrator] The database was not taken back ($1). FDAI still uses its database as it was." >&2
  exit 6
}
exists_db() { [ "$(q -tAc "SELECT count(*) FROM pg_database WHERE datname = '$1';")" = 1 ]; }
drop_db() { ! exists_db "$1" || q -c "DROP DATABASE \"$1\" WITH (FORCE);"; }
# change_places <from> <to> <kept as>: <from> becomes the used database, and the used one is kept as <kept as>.
change_places() {
  acl="$(q -tAc "SELECT string_agg(format('GRANT %s ON DATABASE %I TO %s;', a.privilege_type, '$2', CASE WHEN a.grantee = 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(a.grantee)) END), ' ')
    FROM pg_database d, aclexplode(coalesce(d.datacl, acldefault('d', d.datdba))) a WHERE d.datname = '$2';")"
  home=postgres; exists_db postgres || home=template1
  # The lock of this program is a connection too.
  exec 9>&- || true
  for try in 1 2 3 4 5 6; do
    if printf '%s\n' "ALTER DATABASE \"$2\" ALLOW_CONNECTIONS false;" "ALTER DATABASE \"$1\" ALLOW_CONNECTIONS false;" \
      "SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity WHERE datname IN ('$2', '$1') AND pid <> pg_backend_pid();" \
      "SELECT pg_sleep(1);" 'BEGIN;' "ALTER DATABASE \"$2\" RENAME TO \"$3\";" "ALTER DATABASE \"$1\" RENAME TO \"$2\";" \
      "REVOKE ALL ON DATABASE \"$2\" FROM PUBLIC;" "$acl" 'COMMIT;' | in_db "$home" -tA -f - > "$W/log" 2>&1; then
      in_db "$home" -c "ALTER DATABASE \"$2\" ALLOW_CONNECTIONS true;" && in_db "$home" -c "ALTER DATABASE \"$3\" ALLOW_CONNECTIONS true;"
      return 0
    fi
    in_db "$home" -c "ALTER DATABASE \"$2\" ALLOW_CONNECTIONS true;" > /dev/null 2>&1 || true
    in_db "$home" -c "ALTER DATABASE \"$1\" ALLOW_CONNECTIONS true;" > /dev/null 2>&1 || true
    sleep 2
  done
  tail -n 5 "$W/log" >&2
  return 1
}
return_to_point() {
  db="$(q -tAc 'SELECT current_database();')"; user="$(q -tAc 'SELECT current_user;')"
  case "$db$user" in *[!A-Za-z0-9_-]*) return_stop name ;; esac
  new="${db}_return" old="${db}_replaced"
  if [ "$GUARD" = return-undo ]; then
    exists_db "$old" || return_stop nothing_kept
    drop_db "$new"
    change_places "$old" "$db" "$new" || return_stop in_use
    return_report ok; return 0
  fi
  if [ -z "${FDAI_RETURN_SOURCE_URL:-}" ] && ! self_hosted; then
    # Azure keeps the backups of this server. The caller compares these counts with the ones from before the update.
    [ "$GUARD" = return-check ] || return_stop no_return_point
    row_counts "$db" > "$W/now" || return_stop unreadable
    return_report ok; return 0
  elif [ -z "${FDAI_RETURN_SOURCE_URL:-}" ]; then
    return_file || return_stop no_return_point
    # A later update has written its own return point into the same file.
    [ -z "${FDAI_RETURN_EXPECT:-}" ] || [ "$FDAI_RETURN_EXPECT" = "$RP_AT" ] || return_stop other_point
  else
    RP_AT="${FDAI_RETURN_AT:-}"
  fi
  row_counts "$db" > "$W/now" || return_stop unreadable
  # A database that a check prepared from the same file is used again.
  if [ -n "$RP_AT" ] && [ "$(q -tAc "SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = '$new';")" = "fdai return point $RP_AT" ]; then
    echo "[fdai-pg-migrator] The return point of $RP_AT is already prepared."
  else
    drop_db "$new"
    free="${FDAI_DB_FREE_MB:-}"; [ -n "$free" ] || free="$(disk_free)"
    need="$(q -tAc 'SELECT pg_database_size(current_database()) / 1048576;')"
    [ -z "$free" ] || [ "$free" -ge $((need + RESERVE)) ] || { echo "[fdai-pg-migrator] The volume has ${free} MiB free, and $((need + RESERVE)) MiB are needed." >&2; return_stop no_room; }
    echo "[fdai-pg-migrator] Reading the return point into a second database..."
    q -c "CREATE DATABASE \"$new\" TEMPLATE template0;"
    if [ -n "${FDAI_RETURN_SOURCE_URL:-}" ]; then
      to="$new"
      [ -z "$CONN" ] || to="$(printf '%s' "$CONN" | sed -E "s#^([a-z]+://[^/]*/)[^?]*#\1$new#")"
      { pg_dump -w -Fc -d "$FDAI_RETURN_SOURCE_URL" || : > "$W/broken"; } 2> "$W/dump.log" | pg_restore -w -d "$to" --exit-on-error --single-transaction --no-comments > "$W/log" 2>&1 || : > "$W/broken"
    else
      q -c "COPY (SELECT 1) TO PROGRAM 'cat >/dev/null; pg_restore -w -U $user -d $new --exit-on-error --single-transaction $RP_FILE.dump';" > "$W/log" 2>&1 || : > "$W/broken"
    fi
    if [ -e "$W/broken" ]; then
      grep -hvE 'DETAIL|CONTEXT' "$W/log" "$W/dump.log" 2>/dev/null | tail -n 6 >&2
      drop_db "$new"; return_stop unreadable
    fi
    in_db "$new" -c 'ANALYZE;' 2>/dev/null || true
    q -c "COMMENT ON DATABASE \"$new\" IS 'fdai return point $RP_AT';"
  fi
  row_counts "$new" > "$W/then" || return_stop unreadable
  [ -s "$W/then" ] || return_stop unreadable
  awk -F'|' 'NR == FNR { was[$1] = $2; next } ($1 in was) && $2 > was[$1] { print $1 "|" $2 - was[$1] }' "$W/then" "$W/now" > "$W/lost"
  [ "$GUARD" = return ] || { return_report ok; return 0; }
  drop_db "$old"
  change_places "$new" "$db" "$old" || return_stop in_use
  return_report ok
}
# names_json: reads "<table>|<rows>" and prints the first names as a JSON list.
names_json() { awk -F'|' 'BEGIN { printf "[" } NF == 2 && n < 12 { printf "%s\"%s\"", (n++ ? "," : ""), $1 } END { printf "]" }'; }
drill_result() { # drill_result <result> <reason>
  touch "$W/then" "$W/missing" "$W/empty"
  printf 'FDAI_RETURN_JSON={"mode":"%s","result":"%s","reason":"%s","tables":%s,"rows":%s,"mb":%s,"missing":%s,"empty":%s}\n' "$GUARD" "$1" "$2" \
    "$(grep -c . "$W/then" || true)" "$(awk -F'|' '{ n += $2 } END { printf "%d", n }' "$W/then")" "${DRILL_MB:-0}" "$(names_json < "$W/missing")" "$(names_json < "$W/empty")"
  [ "$1" = ok ] || { echo "[fdai-pg-migrator] The restore drill failed ($2). The used database was only read." >&2; exit 6; }
}
restore_drill() {
  # From here on, no statement can change a database, neither the used one nor the restored one.
  export PGOPTIONS="${PGOPTIONS:-} -c default_transaction_read_only=on"
  db="$(q -tAc 'SELECT current_database();')"
  [ -n "${FDAI_RETURN_SOURCE_URL:-}" ] || drill_result blocked source_unreachable
  # The name of a new private address needs a while until it is known here.
  i=0
  until psql "$FDAI_RETURN_SOURCE_URL" -X -q -tAc 'SELECT 1;' > /dev/null 2> "$W/log"; do
    i=$((i + 1))
    [ "$i" -lt "${FDAI_DRILL_CONNECT_TRIES:-60}" ] || { tail -n 3 "$W/log" >&2; drill_result blocked source_unreachable; }
    sleep 5
  done
  echo "[fdai-pg-migrator] Reading every record of the restored database..."
  { pg_dump -w -Fc -Z 0 -d "$FDAI_RETURN_SOURCE_URL" || : > "$W/broken"; } 2> "$W/dump.log" | wc -c > "$W/bytes"
  if [ -e "$W/broken" ] || [ "$(cat "$W/bytes")" -lt 1000 ]; then
    grep -vE 'DETAIL|CONTEXT' "$W/dump.log" | tail -n 6 >&2
    drill_result blocked unreadable
  fi
  (CONN="$FDAI_RETURN_SOURCE_URL"; row_counts "$(q -tAc 'SELECT current_database();')") > "$W/then" || drill_result blocked unreadable
  row_counts "$db" > "$W/now" || drill_result blocked unreadable
  DRILL_MB="$(psql "$FDAI_RETURN_SOURCE_URL" -X -q -tAc 'SELECT ceil(pg_database_size(current_database()) / 1048576.0);')"
  awk -F'|' 'NR == FNR { was[$1] = 1; next } !($1 in was)' "$W/then" "$W/now" > "$W/missing"
  # A table that filled up only after the backup can be empty there, so this is shown and does not fail the drill.
  awk -F'|' 'NR == FNR { was[$1] = $2; next } ($1 in was) && was[$1] == 0 && $2 >= 100' "$W/then" "$W/now" > "$W/empty"
  [ ! -s "$W/missing" ] || drill_result blocked tables_missing
  [ "$(awk -F'|' '{ n += $2 } END { printf "%d", n }' "$W/then")" -gt 0 ] || drill_result blocked unreadable
  drill_result ok ""
}
FDAI_DATABASE_RETURN_EOF
}
