# shellcheck shell=bash
# Shared helpers for FDAI Azure deploy/update/migration scripts.
#
# Source with:
#   source "$(dirname "${BASH_SOURCE[0]}")/lib/az-common.sh"
#
# The Hub binary materializes deploy-console-azure.sh / update-console-azure.sh into a temp
# directory; this file must be materialized next to them as lib/az-common.sh.
#
# Provides:
#   fdai_require_bash4                 - abort on bash < 4 (macOS /bin/bash 3.2)
#   fdai_is_guid / fdai_lower          - GUID validation and lowercase helper
#   fdai_sha256 / fdai_sha1            - portable digests (sha256sum | shasum -a 256 | openssl)
#   fdai_install_az_subscription_wrapper <sub>  - scope every ARM `az` call to <sub>
#   az_retry <az args...>              - retry on 429/5xx/Conflict/AnotherOperationInProgress
#   az_read <az args...>               - rc 0 found, rc 3 not found, rc 1 read failure
#   fdai_init_cloud_endpoints          - FDAI_ARM_ENDPOINT / FDAI_PG_DNS_SUFFIX from `az cloud show`
#   fdai_version_ge / fdai_require_tool_versions - minimum tool versions
#   fdai_require_pg_dump_compatible <server_major> - pg_dump major >= server major
#   fdai_ledger_migrator_script / fdai_ledger_migrator_cmd [bundle] - apply each migration file
#                                      once, recorded in public.fdai_schema_migrations
#
# This file must stay parseable by bash 3.2 up to (and including) the version guard.

if [ -z "${BASH_VERSINFO:-}" ] || [ "${BASH_VERSINFO[0]:-0}" -lt 4 ]; then
  echo "ERROR: bash >= 4 is required (found ${BASH_VERSION:-unknown}). On macOS install a modern bash (e.g. 'brew install bash') and re-run with it." >&2
  exit 2
fi

if [[ -n "${_FDAI_AZ_COMMON_LOADED:-}" ]]; then
  return 0 2>/dev/null || true
fi
_FDAI_AZ_COMMON_LOADED=1

fdai_require_bash4() {
  if (( BASH_VERSINFO[0] < 4 )); then
    echo "ERROR: bash >= 4 is required (found ${BASH_VERSION})." >&2
    exit 2
  fi
}

fdai_lower() {
  printf '%s' "${1,,}"
}

fdai_is_guid() {
  [[ "${1:-}" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]]
}

# ---------------------------------------------------------------------------
# Portable digests
# ---------------------------------------------------------------------------
fdai_sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    command sha256sum "$@" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    command shasum -a 256 "$@" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then
    if [[ $# -gt 0 ]]; then
      openssl dgst -sha256 -r "$@" | awk '{print $1}'
    else
      openssl dgst -sha256 -r | awk '{print $1}'
    fi
  else
    echo "ERROR: no SHA-256 tool available (sha256sum, shasum, or openssl)." >&2
    return 1
  fi
}

fdai_sha1() {
  if command -v sha1sum >/dev/null 2>&1; then
    command sha1sum "$@" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    command shasum -a 1 "$@" | awk '{print $1}'
  else
    openssl dgst -sha1 -r "$@" | awk '{print $1}'
  fi
}

# Provide GNU coreutils-compatible sha256sum/sha1sum shims on macOS/BSD (shasum output and
# `-c` check format are identical), so legacy `| sha256sum | cut -c1-6` call sites keep working.
if ! command -v sha256sum >/dev/null 2>&1 && command -v shasum >/dev/null 2>&1; then
  sha256sum() { command shasum -a 256 "$@"; }
fi
if ! command -v sha1sum >/dev/null 2>&1 && command -v shasum >/dev/null 2>&1; then
  sha1sum() { command shasum -a 1 "$@"; }
fi

# ---------------------------------------------------------------------------
# Subscription-scoped az wrapper
# ---------------------------------------------------------------------------
FDAI_AZ_SUBSCRIPTION_ID="${FDAI_AZ_SUBSCRIPTION_ID:-}"

fdai_install_az_subscription_wrapper() {
  FDAI_AZ_SUBSCRIPTION_ID="$1"
  # Scope ARM reads/writes to FDAI_AZ_SUBSCRIPTION_ID without mutating the global CLI default,
  # skipping tenant/global subcommands that do not accept --subscription.
  az() {
    case "${1:-}" in
      ad|rest|extension|account|login|logout|version|config|configure|cloud|bicep)
        command az "$@"
        return $?
        ;;
    esac
    local _arg
    for _arg in "$@"; do
      case "$_arg" in
        --subscription|--subscription=*)
          command az "$@"
          return $?
          ;;
      esac
    done
    if [[ -n "${FDAI_AZ_SUBSCRIPTION_ID:-}" ]]; then
      command az "$@" --subscription "$FDAI_AZ_SUBSCRIPTION_ID"
    else
      command az "$@"
    fi
  }
}

# ---------------------------------------------------------------------------
# Retry / read classification
# ---------------------------------------------------------------------------
fdai_az_error_is_transient() {
  local err="$1"
  grep -qiE '(^|[^0-9])(429|500|502|503|504)([^0-9]|$)|TooManyRequests|Throttl|Retry-After|RetryableError|InternalServerError|ServiceUnavailable|GatewayTimeout|BadGateway|\(Conflict\)|Code: Conflict|"code": *"Conflict"|AnotherOperationInProgress|OperationNotAllowed.*(in progress|is in progress)|ServerBusy|Connection (reset|aborted|refused)|timed out|Read timed out|Temporary failure in name resolution|RemoteDisconnected' <<<"$err"
}

fdai_az_error_is_not_found() {
  local err="$1"
  grep -qiE 'ResourceNotFound|ResourceGroupNotFound|ParentResourceNotFound|SecretNotFound|NotFound\)|Code: NotFound|"code": *"NotFound"|was not found|could not be found|cannot be found|does not exist|not found in|No secret|[Ss]ecret not found|(^|[^0-9])404([^0-9]|$)' <<<"$err"
}

fdai_az_retry_after_secs() {
  local err="$1" ra
  ra="$(grep -oiE 'retry-after[^0-9]{0,6}[0-9]+' <<<"$err" | grep -oE '[0-9]+$' | head -n 1 || true)"
  [[ "$ra" =~ ^[0-9]+$ ]] && printf '%s' "$ra"
}

# az_retry <az args...>
#   Runs `az` (the subscription wrapper when installed) with bounded exponential backoff on
#   throttling/5xx/Conflict/AnotherOperationInProgress, honouring Retry-After. stdout of the
#   successful attempt is printed; the final stderr is printed to stderr (or written to
#   $FDAI_AZ_ERR_FILE when set). Do NOT use for commands that read a body from stdin.
#   Tunables: FDAI_AZ_RETRY_ATTEMPTS (default 5), FDAI_AZ_RETRY_BASE_DELAY (default 2s),
#   FDAI_AZ_RETRY_MAX_DELAY (default 60s).
az_retry() {
  local attempts="${FDAI_AZ_RETRY_ATTEMPTS:-5}"
  local base="${FDAI_AZ_RETRY_BASE_DELAY:-2}"
  local max_delay="${FDAI_AZ_RETRY_MAX_DELAY:-60}"
  local n=1 rc=0 out="" err="" wait_s ra errf
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-az-err-XXXXXX")"
  while :; do
    rc=0
    out="$(az "$@" 2>"$errf")" || rc=$?
    if [[ "$rc" -eq 0 ]]; then
      rm -f "$errf"
      [[ -n "$out" ]] && printf '%s\n' "$out"
      return 0
    fi
    err="$(cat "$errf" 2>/dev/null || true)"
    if (( n < attempts )) && fdai_az_error_is_transient "$err"; then
      ra="$(fdai_az_retry_after_secs "$err" || true)"
      if [[ -n "$ra" ]]; then
        wait_s="$ra"
      else
        wait_s=$(( base * (1 << (n - 1)) ))
      fi
      (( wait_s > max_delay )) && wait_s="$max_delay"
      echo "[fdai-az] transient Azure CLI error (attempt ${n}/${attempts}, rc=${rc}); retrying in ${wait_s}s: ${err%%$'\n'*}" >&2
      sleep "$wait_s"
      n=$(( n + 1 ))
      continue
    fi
    if [[ -n "${FDAI_AZ_ERR_FILE:-}" ]]; then
      printf '%s' "$err" > "$FDAI_AZ_ERR_FILE"
    else
      [[ -n "$err" ]] && printf '%s\n' "$err" >&2
    fi
    rm -f "$errf"
    return "$rc"
  done
}

# az_read <az args...>
#   Read path that distinguishes "resource absent" from "could not read":
#     rc 0 -> found (stdout = value)
#     rc 3 -> not found (ResourceNotFound / 404 / does not exist)
#     rc 1 -> read failure after retries (throttling, auth, network) - callers must fail closed
az_read() {
  local errf rc=0 out err
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-az-read-XXXXXX")"
  out="$(FDAI_AZ_ERR_FILE="$errf" az_retry "$@")" || rc=$?
  if [[ "$rc" -eq 0 ]]; then
    rm -f "$errf"
    [[ -n "$out" ]] && printf '%s\n' "$out"
    return 0
  fi
  err="$(cat "$errf" 2>/dev/null || true)"
  rm -f "$errf"
  if fdai_az_error_is_not_found "$err"; then
    return 3
  fi
  echo "[fdai-az] Azure read failed (rc=${rc}): az ${1:-} ${2:-} ${3:-} ...: ${err%%$'\n'*}" >&2
  return 1
}

# ---------------------------------------------------------------------------
# Sovereign-cloud aware endpoints (derived once from `az cloud show`)
# ---------------------------------------------------------------------------
FDAI_ARM_ENDPOINT="${FDAI_ARM_ENDPOINT:-}"
FDAI_PG_DNS_SUFFIX="${FDAI_PG_DNS_SUFFIX:-}"
FDAI_CLOUD_NAME="${FDAI_CLOUD_NAME:-}"

fdai_init_cloud_endpoints() {
  if [[ -n "$FDAI_ARM_ENDPOINT" && -n "$FDAI_PG_DNS_SUFFIX" ]]; then
    return 0
  fi
  local cj arm pg name
  cj="$(command az cloud show -o json 2>/dev/null || true)"
  if [[ -n "$cj" ]] && jq -e 'type == "object"' <<<"$cj" >/dev/null 2>&1; then
    arm="$(jq -r '.endpoints.resourceManager // empty' <<<"$cj")"
    pg="$(jq -r '.suffixes.postgresqlServerEndpoint // empty' <<<"$cj")"
    name="$(jq -r '.name // empty' <<<"$cj")"
  fi
  arm="${arm:-https://management.azure.com/}"
  pg="${pg:-.postgres.database.azure.com}"
  FDAI_ARM_ENDPOINT="${FDAI_ARM_ENDPOINT:-${arm%/}}"
  FDAI_PG_DNS_SUFFIX="${FDAI_PG_DNS_SUFFIX:-${pg#.}}"
  FDAI_CLOUD_NAME="${FDAI_CLOUD_NAME:-${name:-AzureCloud}}"
  if [[ ! "$FDAI_ARM_ENDPOINT" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?$ ]]; then
    echo "ERROR: invalid ARM endpoint '${FDAI_ARM_ENDPOINT}' from 'az cloud show'." >&2
    exit 2
  fi
  if [[ ! "$FDAI_PG_DNS_SUFFIX" =~ ^[A-Za-z0-9.-]+$ ]]; then
    echo "ERROR: invalid PostgreSQL DNS suffix '${FDAI_PG_DNS_SUFFIX}' from 'az cloud show'." >&2
    exit 2
  fi
  export FDAI_ARM_ENDPOINT FDAI_PG_DNS_SUFFIX FDAI_CLOUD_NAME
}

# ---------------------------------------------------------------------------
# Tool version guards
# ---------------------------------------------------------------------------
# fdai_version_ge <actual> <minimum>  (dotted numeric; leading 'v'/'jq-' tolerated)
fdai_version_ge() {
  local a="${1#v}" b="${2#v}"
  a="${a#jq-}"
  local -a av bv
  IFS='.' read -r -a av <<<"${a%%[^0-9.]*}"
  IFS='.' read -r -a bv <<<"${b%%[^0-9.]*}"
  local i x y
  for i in 0 1 2; do
    x="${av[$i]:-0}"; y="${bv[$i]:-0}"
    [[ "$x" =~ ^[0-9]+$ ]] || x=0
    [[ "$y" =~ ^[0-9]+$ ]] || y=0
    if (( 10#$x > 10#$y )); then return 0; fi
    if (( 10#$x < 10#$y )); then return 1; fi
  done
  return 0
}

_fdai_check_min_version() {
  local tool="$1" actual="$2" min="$3"
  if [[ -z "$actual" ]]; then
    echo "[fdai-preflight] WARN: could not determine ${tool} version (minimum ${min}); continuing." >&2
    return 0
  fi
  if ! fdai_version_ge "$actual" "$min"; then
    echo "ERROR: ${tool} ${actual} is older than the required minimum ${min}. Upgrade ${tool} (or set FDAI_SKIP_TOOL_VERSION_CHECK=1 at your own risk)." >&2
    return 1
  fi
}

# fdai_require_tool_versions <tool>...   (supported: az jq kubectl pg_dump psql)
FDAI_MIN_AZ_VERSION="${FDAI_MIN_AZ_VERSION:-2.61.0}"
FDAI_MIN_JQ_VERSION="${FDAI_MIN_JQ_VERSION:-1.6}"
FDAI_MIN_KUBECTL_VERSION="${FDAI_MIN_KUBECTL_VERSION:-1.27.0}"
FDAI_MIN_PG_CLIENT_VERSION="${FDAI_MIN_PG_CLIENT_VERSION:-14.0}"
fdai_require_tool_versions() {
  [[ "${FDAI_SKIP_TOOL_VERSION_CHECK:-0}" == "1" ]] && return 0
  local tool v rc=0
  for tool in "$@"; do
    command -v "$tool" >/dev/null 2>&1 || continue
    v=""
    case "$tool" in
      az)
        v="$(command az version -o json 2>/dev/null | jq -r '."azure-cli" // empty' 2>/dev/null || true)"
        _fdai_check_min_version az "$v" "$FDAI_MIN_AZ_VERSION" || rc=1
        ;;
      jq)
        v="$(jq --version 2>/dev/null | sed -E 's/^jq-//' || true)"
        _fdai_check_min_version jq "$v" "$FDAI_MIN_JQ_VERSION" || rc=1
        ;;
      kubectl)
        v="$(kubectl version --client -o json 2>/dev/null | jq -r '.clientVersion.gitVersion // empty' 2>/dev/null || true)"
        _fdai_check_min_version kubectl "${v#v}" "$FDAI_MIN_KUBECTL_VERSION" || rc=1
        ;;
      pg_dump|psql|pg_restore)
        v="$("$tool" --version 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)+' | head -n 1 || true)"
        _fdai_check_min_version "$tool" "$v" "$FDAI_MIN_PG_CLIENT_VERSION" || rc=1
        ;;
    esac
  done
  return "$rc"
}

# fdai_pg_client_major <tool>  -> prints client major version (e.g. 16)
fdai_pg_client_major() {
  "${1:-pg_dump}" --version 2>/dev/null | grep -oE '[0-9]+(\.[0-9]+)*' | head -n 1 | cut -d. -f1
}

# fdai_require_pg_dump_compatible <server_major>
fdai_require_pg_dump_compatible() {
  local server_major="$1" client_major
  [[ "${FDAI_SKIP_TOOL_VERSION_CHECK:-0}" == "1" ]] && return 0
  client_major="$(fdai_pg_client_major pg_dump)"
  if [[ ! "$server_major" =~ ^[0-9]+$ || ! "$client_major" =~ ^[0-9]+$ ]]; then
    echo "[fdai-preflight] WARN: could not compare pg_dump (${client_major:-?}) and server (${server_major:-?}) major versions; continuing." >&2
    return 0
  fi
  if (( client_major < server_major )); then
    echo "ERROR: pg_dump major ${client_major} is older than source server major ${server_major}; install PostgreSQL client >= ${server_major}." >&2
    return 1
  fi
}

# fdai_secure_state_dir <subdir>  -> creates ~/.fdai/<subdir> (0700) and prints its path
fdai_secure_state_dir() {
  local base="${FDAI_STATE_HOME:-${HOME:-/tmp}/.fdai}" d
  d="${base}/${1}"
  mkdir -p "$d"
  chmod 700 "$base" "$d" 2>/dev/null || true
  printf '%s' "$d"
}

# --- Ledger-aware PostgreSQL migrator -------------------------------------------------------
# The migrator SQL bundle concatenates every migration file behind a "-- <relative path>.sql"
# header. Replaying the whole bundle on an existing database fails on the first non-idempotent
# DDL (for example a plain CREATE INDEX), so this runner applies each file at most once, in its
# own transaction, and records it in public.fdai_schema_migrations inside that transaction.
#
# Legacy databases migrated before the ledger existed (public tables present, ledger empty) were
# built by exactly one successful full replay of an older bundle, because every later replay
# failed. They are adopted without re-running old files: each file is probed in a transaction
# that always rolls back, the last file whose probe fails is the newest file the old bundle
# already applied, and every file up to it is recorded as mode='adopted'. Idempotent files right
# after it succeed whether or not they were applied, so each is adopted only while a rolled-back
# run proves it changes nothing: no system catalog row, no user row and no sequence. Own OIDs are
# ignored, so dropping and recreating an identical trigger or policy is no change. The first
# file with any effect, or whose effect cannot be measured, ends adoption; it and later files
# run for real. Re-running old files is wrong: an older CREATE OR REPLACE FUNCTION or GRANT
# would silently override the newer definition a later file had already applied. Once the
# ledger is populated, only unrecorded files run and any error fails closed.
#
# The runner is POSIX sh and needs only psql, awk, grep, sha256sum, and mktemp, so it runs in
# both the Debian pgvector image and the Alpine migrator image.
fdai_ledger_migrator_script() {
  cat <<'FDAI_LEDGER_MIGRATOR_EOF'
#!/bin/sh
set -eu
SQL="${1:-/tmp/fdai-migrations.sql}"
[ -r "$SQL" ] || { echo "[fdai-pg-migrator] ERROR: migration bundle '$SQL' is not readable." >&2; exit 2; }
CONN=""
if [ -n "${FDAI_DATABASE_URL:-}" ] && [ -z "${PGHOST:-}" ]; then CONN="$FDAI_DATABASE_URL"; fi
export PGOPTIONS="${PGOPTIONS:-} -c client_min_messages=warning"
W="$(mktemp -d /tmp/fdai-mig-XXXXXX)"
trap 'rm -rf "$W"' EXIT INT TERM
q() { psql ${CONN:+"$CONN"} -X -q -v ON_ERROR_STOP=1 "$@"; }
NONTX='CONCURRENTLY|ADD VALUE|VACUUM'
# Split the bundle: $W/0.sql is the preamble, $W/<n>.sql is file n, $W/index lists "<n> <name>".
awk -v d="$W" 'BEGIN { n = 0; out = d "/0.sql"; printf "" > out }
  /^-- [A-Za-z0-9_.\/-]+\.sql$/ { n++; out = d "/" n ".sql"; printf "" > out; print n, substr($0, 4) >> (d "/index"); next }
  { print >> out }' "$SQL"
[ -s "$W/index" ] || { echo "[fdai-pg-migrator] ERROR: no '-- <file>.sql' headers found in '$SQL'." >&2; exit 2; }
q -f "$W/0.sql"
q -c "CREATE TABLE IF NOT EXISTS public.fdai_schema_migrations (name text PRIMARY KEY, sha256 text NOT NULL, mode text NOT NULL DEFAULT 'applied', applied_at timestamptz NOT NULL DEFAULT now());"
LEDGER_N="$(q -tAc "SELECT count(*) FROM public.fdai_schema_migrations;")"
PRE_TABLES="$(q -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public' AND table_name <> 'fdai_schema_migrations';")"
if [ "$LEDGER_N" = "0" ] && [ "$PRE_TABLES" != "0" ]; then
  echo "[fdai-pg-migrator] Existing schema without a migration ledger (${PRE_TABLES} public tables): probing which files are already applied."
  LAST=0
  while read -r n name; do
    grep -qiE "$NONTX" "$W/$n.sql" && continue
    if ! { cat "$W/$n.sql"; printf '\nDO $fdai$ BEGIN RAISE EXCEPTION %s; END $fdai$;\n' "'fdai_probe_rollback'"; } \
      | q --single-transaction -f - > "$W/probe.log" 2>&1 && ! grep -q 'fdai_probe_rollback' "$W/probe.log"; then
      LAST="$n"
    fi
  done < "$W/index"
  cat > "$W/fp.sql" <<'FDAI_FP_EOF'
CREATE FUNCTION pg_temp.fdai_fp() RETURNS text LANGUAGE plpgsql SET search_path = pg_catalog AS $fdai_fp$
DECLARE r record; h text; acc text := '';
BEGIN
  IF current_setting('track_counts') <> 'on' THEN RAISE EXCEPTION 'fdai_fp needs track_counts'; END IF;
  FOR r IN SELECT c.oid::regclass AS rel FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = 'pg_catalog' AND has_table_privilege(c.oid, 'SELECT')
      AND ((c.relkind = 'r' AND c.relname NOT LIKE 'pg\_statistic%' AND c.relname NOT IN ('pg_database', 'pg_shdepend'))
        OR c.relname IN ('pg_roles', 'pg_sequences', 'pg_stats_ext'))
    ORDER BY c.relname
  LOOP
    EXECUTE format('SELECT md5(coalesce(string_agg(x, '''' ORDER BY x), '''')) FROM (SELECT md5((to_jsonb(t) - ''{oid,relpages,reltuples,relallvisible,relfrozenxid,relminmxid}''::text[])::text) AS x FROM %s t) s',
      CASE r.rel::text WHEN 'pg_depend' THEN '(SELECT pg_describe_object(classid, objid, objsubid) AS o, pg_describe_object(refclassid, refobjid, refobjsubid) AS r, deptype FROM pg_depend)' ELSE r.rel::text END) INTO h;
    acc := acc || h;
  END LOOP;
  SELECT coalesce(sum(n_tup_ins + n_tup_upd + n_tup_del), 0)::text INTO h FROM pg_stat_xact_all_tables
    WHERE schemaname NOT IN ('pg_catalog', 'pg_toast', 'information_schema');
  RETURN md5(acc || h);
END $fdai_fp$;
SELECT pg_temp.fdai_fp() AS fdai_before \gset
FDAI_FP_EOF
  while read -r n name; do
    [ "$n" -gt "$LAST" ] || continue
    grep -qiE "$NONTX" "$W/$n.sql" && break
    { cat "$W/fp.sql" "$W/$n.sql"; printf "\nSELECT 'fdai_probe_noop' WHERE pg_temp.fdai_fp() = :'fdai_before';\nROLLBACK;\n"; } \
      | q --single-transaction -tA -f - > "$W/probe.log" 2>/dev/null || break
    grep -qx 'fdai_probe_noop' "$W/probe.log" || break
    LAST="$n"
  done < "$W/index"
  awk -v last="$LAST" '$1 <= last { print $1, $2 }' "$W/index" | while read -r n name; do
    printf "INSERT INTO public.fdai_schema_migrations (name, sha256, mode) VALUES ('%s', '%s', 'adopted') ON CONFLICT (name) DO NOTHING;\n" "$name" "$(sha256sum "$W/$n.sql" | cut -d' ' -f1)"
  done > "$W/adopt.sql"
  q --single-transaction -f "$W/adopt.sql"
  echo "[fdai-pg-migrator] Adopted files 1..${LAST} of $(wc -l < "$W/index") as already applied; applying the rest."
fi
q -tAc "SELECT name FROM public.fdai_schema_migrations;" > "$W/applied"
APPLIED=0 SKIPPED=0
while read -r n name; do
  f="$W/$n.sql"
  if grep -qxF "$name" "$W/applied"; then SKIPPED=$((SKIPPED + 1)); continue; fi
  sha="$(sha256sum "$f" | cut -d' ' -f1)"
  rec="INSERT INTO public.fdai_schema_migrations (name, sha256, mode) VALUES ('$name', '$sha', 'applied') ON CONFLICT (name) DO NOTHING;"
  rc=0
  if grep -qiE "$NONTX" "$f"; then
    { q -f "$f" && q -c "$rec"; } > "$W/log" 2>&1 || rc=$?
  else
    { cat "$f"; printf '\n%s\n' "$rec"; } | q --single-transaction -f - > "$W/log" 2>&1 || rc=$?
  fi
  if [ "$rc" -ne 0 ]; then
    echo "[fdai-pg-migrator] ERROR: migration '$name' failed (exit=$rc):" >&2
    tail -n 20 "$W/log" >&2
    exit 3
  fi
  APPLIED=$((APPLIED + 1))
done < "$W/index"
TABLE_COUNT="$(q -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public';")"
echo "[fdai-pg-migrator] applied=${APPLIED} already_recorded=${SKIPPED} public_tables=${TABLE_COUNT}"
echo "$TABLE_COUNT" | grep -Eq '^[1-9][0-9]*$'
FDAI_LEDGER_MIGRATOR_EOF
}

# Prints a /bin/sh -c command that materializes the ledger migrator and runs it against $1
# (default /tmp/fdai-migrations.sql). Use it to override the entrypoint of prebuilt migrator
# images whose baked fdai-run-migrations.sh still replays the whole bundle.
fdai_ledger_migrator_cmd() {
  local sql="${1:-/tmp/fdai-migrations.sql}" b64
  b64="$(fdai_ledger_migrator_script | base64 | tr -d '\n')"
  printf '_fdai_m="$(mktemp /tmp/fdai-ledger-migrate-XXXXXX)"; printf %%s %s | base64 -d > "$_fdai_m"; exec /bin/sh "$_fdai_m" %s' "$b64" "$sql"
}
