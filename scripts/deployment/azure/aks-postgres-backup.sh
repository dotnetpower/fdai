#!/usr/bin/env bash
# Backup and restore of the PostgreSQL database that runs inside an AKS cluster
# (deploy_rs/k8s-postgres-statefulset.yaml). Managed PostgreSQL has its own point-in-time restore.
#
# backup   Writes one folder with the dump, the roles (without passwords), and a checksum of every
#          table, all from one database snapshot. The installation keeps running.
# restore  Restores that folder into a NEW database on the same server and compares every table with
#          the checksums from the backup. With --replace it then makes that database the live one and
#          keeps the old one under another name. It never deletes a database or an audit record.
#
# The commands run in the database pod over its local socket, so no password is read or printed.
#
# Exit codes: 0 success, 1 failure, 2 usage or precondition.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
set +x
umask 077

NAMESPACE="fdai"
POD="fdai-postgres-0"
CONTEXT=""
DIR=""
REPLACE=0

usage() {
  cat <<'USAGE'
Usage:
  scripts/deployment/azure/aks-postgres-backup.sh backup  --dir <new folder> [options]
  scripts/deployment/azure/aks-postgres-backup.sh restore --dir <backup folder> [--replace] [options]

Options:
  --dir <folder>       backup: a folder that doesn't exist yet. restore: a folder that backup wrote
  --replace            restore: make the restored database the live one. Stop the FDAI workloads first
  --namespace <name>   Kubernetes namespace (default: fdai)
  --pod <name>         Database pod (default: fdai-postgres-0)
  --context <name>     kubectl context (default: the current one)

The backup holds all FDAI data, including audit records. Store it encrypted and outside the cluster.
USAGE
}

die() { echo "ERROR: $1" >&2; exit "${2:-1}"; }
log() { echo "[aks-postgres-backup] $*"; }

COMMAND="${1:-}"
case "$COMMAND" in
  backup | restore) shift ;;
  -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dir | --namespace | --pod | --context)
      [[ -n "${2:-}" ]] || { echo "ERROR: $1 needs a value." >&2; exit 2; }
      case "$1" in
        --dir) DIR="${2%/}" ;;
        --namespace) NAMESPACE="$2" ;;
        --pod) POD="$2" ;;
        --context) CONTEXT="$2" ;;
      esac
      shift 2
      ;;
    --replace) REPLACE=1; shift ;;
    -h | --help) usage; exit 0 ;;
    *) echo "ERROR: unknown option '$1'." >&2; usage >&2; exit 2 ;;
  esac
done
[[ -n "$DIR" ]] || { echo "ERROR: --dir is required." >&2; exit 2; }
[[ "$COMMAND" == "restore" || "$REPLACE" -eq 0 ]] || { echo "ERROR: --replace belongs to restore." >&2; exit 2; }
for tool in kubectl sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || { echo "ERROR: '$tool' is not installed." >&2; exit 2; }
done

KUBECTL=(kubectl)
[[ -z "$CONTEXT" ]] || KUBECTL+=(--context "$CONTEXT")
KUBECTL+=(-n "$NAMESPACE")
# Runs a Bash program in the database container: in_pod <program> [args...], with stdin passed on.
in_pod() { "${KUBECTL[@]}" exec -i "$POD" -c postgres -- bash -euo pipefail -c "$1" fdai-backup "${@:2}"; }

# One line for each table (rows and a sum over the full row contents) and for each database privilege.
# Equal output means equal data. The fixed settings make the text form of a row the same everywhere.
CHECKS_SQL="SET TimeZone = 'UTC'; SET DateStyle = 'ISO, MDY'; SET IntervalStyle = 'postgres'; SET extra_float_digits = 1; SET bytea_output = 'hex';
SELECT 'table|' || format('%I.%I', n.nspname, c.relname) || '|' || array_to_string(xpath('/row/*/text()', query_to_xml(
  format('SELECT count(*) AS n, coalesce(sum(hashtextextended(t::text, 0)), 0) AS s FROM ONLY %I.%I t', n.nspname, c.relname), true, true, '')), '|')
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind = 'r' AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_' ORDER BY 1;
SELECT 'privilege|' || CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(a.grantee)) END || '|' || a.privilege_type
FROM pg_database d CROSS JOIN aclexplode(coalesce(d.datacl, acldefault('d', d.datdba))) a
WHERE d.datname = current_database() AND a.grantee <> d.datdba ORDER BY 1;"

"${KUBECTL[@]}" get pod "$POD" >/dev/null || die "cannot read pod '${POD}' in namespace '${NAMESPACE}'." 2

if [[ "$COMMAND" == "backup" ]]; then
  [[ ! -e "$DIR" ]] || die "'${DIR}' already exists. Choose a new folder." 2
  TMP="${DIR}.partial"
  mkdir -p "$(dirname -- "$DIR")"
  # mkdir fails when the folder exists, so two backups never write into the same one.
  mkdir "$TMP" || die "cannot create '${TMP}'. If it is left from an interrupted backup, remove it, then start again." 2
  POD_DIR="$(in_pod 'mktemp -d "/tmp/fdai-backup.XXXXXXXXXX"' </dev/null)" || { rmdir -- "$TMP"; die "cannot create a folder in the pod."; }
  # shellcheck disable=SC2064
  trap "in_pod 'rm -rf -- \"\$1\"' '$POD_DIR' </dev/null >/dev/null 2>&1 || true; rm -rf -- '$TMP'" EXIT

  log "Backing up the database in ${NAMESPACE}/${POD}..."
  # psql holds the snapshot open; pg_dump and the checksums both read from it. Only the dump goes to
  # stdout. Its checksum is taken in the pod, because a cut kubectl stream can still end with status 0.
  # shellcheck disable=SC2016
  in_pod '
    umask 077
    export FDAI_DIR="$1"
    printf "%s\n" "set -euo pipefail" "mkfifo \"\$FDAI_DIR/pipe\"" \
      "sha256sum <\"\$FDAI_DIR/pipe\" >\"\$FDAI_DIR/dump.sha256\" & sum=\$!" \
      "pg_dump -U \"\$POSTGRES_USER\" -d \"\$POSTGRES_DB\" --snapshot=\"\$FDAI_SNAPSHOT\" -Fc | tee \"\$FDAI_DIR/pipe\"" \
      "wait \$sum" > "$1/dump.sh"
    printf "%s\n" "$2" > "$1/checks.sql"
    psql -X -q -At -v ON_ERROR_STOP=1 -v dir="$1" -U "$POSTGRES_USER" -d "$POSTGRES_DB" <<"SQL"
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT pg_export_snapshot() AS snapshot \gset
\setenv FDAI_SNAPSHOT :snapshot
\! bash "$FDAI_DIR/dump.sh"
\if :SHELL_ERROR
  DO $$ BEGIN RAISE EXCEPTION $m$pg_dump failed$m$; END $$;
\endif
\cd :dir
\o checks
\i checks.sql
\o
COMMIT;
SQL
    pg_dumpall -U "$POSTGRES_USER" --roles-only --no-role-passwords > "$1/roles.sql"
  ' "$POD_DIR" "$CHECKS_SQL" </dev/null > "$TMP/fdai.dump" || die "the backup failed. Nothing was kept."
  for file in dump.sha256 checks roles.sql; do
    # shellcheck disable=SC2016
    in_pod 'cat -- "$1"' "$POD_DIR/$file" </dev/null > "$TMP/$file" || die "could not read ${file} from the pod."
  done
  expected="$(cut -d' ' -f1 "$TMP/dump.sha256")"
  [[ "$expected" =~ ^[0-9a-f]{64}$ && "$(sha256sum < "$TMP/fdai.dump" | cut -d' ' -f1)" == "$expected" ]] \
    || die "the dump changed on its way out of the pod. Nothing was kept; start again."
  grep -q '^table|public.audit_log|' "$TMP/checks" || die "the backup has no audit_log table. Is '${POD}' the FDAI database?"
  rm -f "$TMP/dump.sha256"
  (cd "$TMP" && sha256sum fdai.dump checks roles.sql > SHA256SUMS)
  mv -- "$TMP" "$DIR"
  log "DONE: ${DIR} ($(grep -c '^table|' "$DIR/checks") tables, $(sed -n 's/^table|public.audit_log|\([0-9]*\)|.*/\1/p' "$DIR/checks") audit records)."
  log "Store it encrypted and outside the cluster. A backup is proven only after a restore."
  exit 0
fi

# --- restore -------------------------------------------------------------------------------------
for file in fdai.dump checks roles.sql SHA256SUMS; do
  [[ -f "$DIR/$file" ]] || die "'${DIR}' is not a complete backup: ${file} is missing." 2
done
(cd "$DIR" && sha256sum --check --strict --quiet SHA256SUMS) || die "the backup in '${DIR}' is damaged."

# Prints the clients that still use the live database.
live_clients() {
  # shellcheck disable=SC2016
  in_pod 'psql -X -At -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres -v db="$POSTGRES_DB"' <<'SQL'
SELECT coalesce(nullif(application_name, ''), 'unnamed client') || ' from ' || coalesce(client_addr::text, 'the pod') || ': ' || count(*)
FROM pg_stat_activity WHERE datname = :'db' AND pid <> pg_backend_pid() GROUP BY application_name, client_addr ORDER BY 1;
SQL
}
require_no_clients() {
  local clients
  clients="$(live_clients)" || die "could not read the open database connections."
  [[ -z "$clients" ]] || {
    printf '%s\n' "$clients" | sed 's/^/  /' >&2
    die "the clients above still use the live database. Scale the FDAI workloads to zero, then run the restore again. The live database was not changed." 2
  }
}
[[ "$REPLACE" -eq 0 ]] || require_no_clients

STAMP="$(date -u +%Y%m%d%H%M%S)"
TARGET="fdai_restore_${STAMP}"
log "Restoring into the new database '${TARGET}'. The live database stays as it is..."
# Roles belong to the server, not to the database. An existing role is expected; it keeps its password.
# shellcheck disable=SC2016
role_errors="$(in_pod 'psql -X -q -U "$POSTGRES_USER" -d postgres 2>&1 >/dev/null' < "$DIR/roles.sql" | grep 'ERROR:' | grep -v 'already exists' || true)"
[[ -z "$role_errors" ]] || { printf '%s\n' "$role_errors" >&2; die "could not restore the database roles."; }
# shellcheck disable=SC2016
in_pod 'createdb -U "$POSTGRES_USER" --template=template0 "$1"' "$TARGET" </dev/null
# shellcheck disable=SC2016
in_pod 'pg_restore -U "$POSTGRES_USER" -d "$1" --single-transaction --exit-on-error' "$TARGET" < "$DIR/fdai.dump" \
  || die "the restore failed. The live database was not changed. The incomplete database '${TARGET}' remains; remove it when you have the cause."
# shellcheck disable=SC2016
{
  echo 'SELECT current_database() AS db \gset'
  echo 'REVOKE ALL ON DATABASE :"db" FROM PUBLIC;'
  # The role name in "checks" is already a quoted identifier.
  sed -n 's/^privilege|\(.*\)|\([A-Z]*\)$/GRANT \2 ON DATABASE :"db" TO \1;/p' "$DIR/checks"
} | in_pod 'psql -X -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$1"' "$TARGET" || die "could not restore the database privileges in '${TARGET}'."

log "Comparing every table with the backup..."
# shellcheck disable=SC2016
printf '%s\n' "$CHECKS_SQL" | in_pod 'psql -X -q -At -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$1"' "$TARGET" \
  | diff "$DIR/checks" - >&2 || die "the restored database '${TARGET}' differs from the backup (see above). The live database was not changed."
log "VERIFIED: '${TARGET}' equals the backup ($(grep -c '^table|' "$DIR/checks") tables)."

if [[ "$REPLACE" -eq 0 ]]; then
  log "DONE. FDAI still uses its live database. To switch over, stop the workloads and restore with --replace."
  exit 0
fi

require_no_clients
# Both renames are one transaction, and PostgreSQL refuses them while a client is connected.
# shellcheck disable=SC2016
in_pod 'psql -X -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres -v live="$POSTGRES_DB" -v old="${POSTGRES_DB}_before_$2" -v new="$1"' "$TARGET" "$STAMP" <<'SQL' \
  || die "could not switch the databases. The live database was not changed; the restored one is '${TARGET}'."
BEGIN;
ALTER DATABASE :"live" RENAME TO :"old";
ALTER DATABASE :"new" RENAME TO :"live";
COMMIT;
SQL
log "DONE: the restored database is live. The previous one is kept with the ending '_before_${STAMP}'."
log "Start the FDAI workloads again."
