#!/usr/bin/env bash
# Zero-data-loss migration from self-hosted PostgreSQL (ACA/AKS) to Managed Azure
# PostgreSQL Flexible Server prior to Enterprise serial enrollment or production hardening.
#
# Preserves audit_log hash chains, ontology state, licensing_trial anchors, and
# licensing_accepted_carrier receipts. Freezes EVERY workload/job that holds the DB secret
# (ACA apps + jobs with secret `fdai-database-url`; AKS Deployments + CronJobs that consume
# `fdai-db-secret` or an `fdai-kv-*` Secret filled from Key Vault), aborts and restores them on any failure, row-count mismatch, or audit
# hash-chain break. Never exposes passwords or DSNs in CLI argv (ARM stdin PUT/PATCH and
# chmod-0600 PGPASSFILE).
#
# Safety rails:
#   - Refuses to re-run after cutover (current fdai-database-url host == target host, target
#     tag `fdai:migration-cutover-at`, or local marker) unless --force.
#   - Refuses to overwrite a target that already has public tables unless
#     --force-overwrite-target; a pre-restore pg_dump of the target is taken first.
#   - Records a PITR restore point timestamp before any target mutation.
#   - New Managed PG honours the deployment network mode (private => publicNetworkAccess
#     Disabled + Private Endpoint); AllowAzureServices (0.0.0.0) is opt-in.
#
# Exit codes: 0 success, 1 failure (workloads restored), 2 usage/precondition,
#             5 refused because cutover already happened (use --force).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
set +x
umask 077

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/az-common.sh
source "${FDAI_AZ_COMMON_LIB:-${SCRIPT_DIR}/lib/az-common.sh}"
# shellcheck source=lib/key-vault.sh
source "$(dirname "${FDAI_AZ_COMMON_LIB:-${SCRIPT_DIR}/lib/az-common.sh}")/key-vault.sh" # fdai-ignore: fdai-ql/shell-code-injection reason=the path is this script's own lib folder; only the person who runs the script can override it

RUNTIME="aca"
RG=""
SUBSCRIPTION_ID=""
REGION=""
TARGET_PG_SERVER=""
TARGET_PG_RG=""
TARGET_PG_SKU="Standard_D2ds_v5"
TARGET_PG_TIER="GeneralPurpose"
K8S_NAMESPACE="fdai"
AKS_CLUSTER=""
PG_USER="fdaiadmin"
PG_DB="fdai"
NETWORK_MODE="auto"
ALLOW_AZURE_SERVICES=0
VNET_SUBNET_ID=""
PE_NAME=""
PRIVATE_DNS_RG=""
FORCE=0
FORCE_OVERWRITE_TARGET=0
DRY_RUN=0
AUTO_YES=0

usage() {
  cat <<'EOF'
Usage: scripts/deployment/azure/migrate-db-to-managed.sh \
  --resource-group <existing-rg> \
  [--runtime aca|aks] \
  [--subscription <subscription-id>] \
  [--region <azure-region>] \
  [--target-pg-server <pg-flex-name>] [--target-pg-rg <rg>] \
  [--target-pg-sku <sku>] [--target-pg-tier <tier>] \
  [--network-mode auto|public|private-backends|full-private] \
  [--pe-subnet-id <subnet-arm-id>] [--pe-name <name>] [--private-dns-rg <rg>] \
  [--allow-azure-services] \
  [--k8s-namespace <ns>] [--aks-cluster <name>] \
  [--force] [--force-overwrite-target] \
  [--dry-run] [--yes]

Environment (live mode):
  FDAI_SOURCE_PG_HOST, FDAI_SOURCE_PG_USER, FDAI_SOURCE_PG_PASSFILE (chmod 600)  [required]
  FDAI_SOURCE_PG_PORT (5432), FDAI_SOURCE_PG_DB (fdai), FDAI_SOURCE_PG_SSLMODE (require)
  FDAI_SOURCE_PG_SSLROOTCERT / FDAI_TARGET_PG_SSLROOTCERT  -> sslmode=verify-full
  FDAI_TARGET_PG_PASSWORD_FILE  (existing target server admin password, owner-only)
  FDAI_SKIP_TEMP_PG_FIREWALL=1  (migrating over a private VNet)
EOF
}

require_arg() {
  if [[ "$2" -lt 2 ]]; then
    echo "ERROR: option '$1' requires a value." >&2
    exit 2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --runtime) require_arg "$1" "$#"; RUNTIME="$2"; shift 2 ;;
    --resource-group|-g) require_arg "$1" "$#"; RG="$2"; shift 2 ;;
    --subscription|-s) require_arg "$1" "$#"; SUBSCRIPTION_ID="$2"; shift 2 ;;
    --region|-l) require_arg "$1" "$#"; REGION="$2"; shift 2 ;;
    --target-pg-server) require_arg "$1" "$#"; TARGET_PG_SERVER="$2"; shift 2 ;;
    --target-pg-rg) require_arg "$1" "$#"; TARGET_PG_RG="$2"; shift 2 ;;
    --target-pg-sku) require_arg "$1" "$#"; TARGET_PG_SKU="$2"; shift 2 ;;
    --target-pg-tier) require_arg "$1" "$#"; TARGET_PG_TIER="$2"; shift 2 ;;
    --k8s-namespace) require_arg "$1" "$#"; K8S_NAMESPACE="$2"; shift 2 ;;
    --aks-cluster) require_arg "$1" "$#"; AKS_CLUSTER="$2"; shift 2 ;;
    --network-mode) require_arg "$1" "$#"; NETWORK_MODE="$2"; shift 2 ;;
    --pe-subnet-id) require_arg "$1" "$#"; VNET_SUBNET_ID="$2"; shift 2 ;;
    --pe-name) require_arg "$1" "$#"; PE_NAME="$2"; shift 2 ;;
    --private-dns-rg) require_arg "$1" "$#"; PRIVATE_DNS_RG="$2"; shift 2 ;;
    --ca-core-name|--ca-operator-name|--ca-console-name)
      require_arg "$1" "$#"
      echo "[migrate-db-to-managed] NOTE: $1 is deprecated; every Container App/Job holding 'fdai-database-url' is discovered automatically." >&2
      shift 2 ;;
    --allow-azure-services) ALLOW_AZURE_SERVICES=1; shift ;;
    --no-allow-azure-services) ALLOW_AZURE_SERVICES=0; shift ;;
    --force) FORCE=1; shift ;;
    --force-overwrite-target) FORCE_OVERWRITE_TARGET=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --yes|-y) AUTO_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

case "$RUNTIME" in
  aca|container-apps) RUNTIME="aca" ;;
  aks) RUNTIME="aks" ;;
  *) echo "ERROR: --runtime must be aca or aks, got '$RUNTIME'" >&2; exit 2 ;;
esac
case "$NETWORK_MODE" in
  auto|public|private-backends|full-private) ;;
  private) NETWORK_MODE="private-backends" ;;
  *) echo "ERROR: --network-mode must be auto, public, private-backends, or full-private (got '$NETWORK_MODE')" >&2; exit 2 ;;
esac

if [[ -z "$RG" || "$RG" == -* || ! "$RG" =~ ^[A-Za-z0-9._()-]{1,90}$ ]]; then
  echo "ERROR: valid --resource-group is required." >&2
  exit 2
fi

TARGET_PG_RG="${TARGET_PG_RG:-$RG}"
if [[ -z "$TARGET_PG_SERVER" ]]; then
  rg_slug="$(printf '%s' "$RG" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9-' | cut -c1-40)"
  TARGET_PG_SERVER="psql-${rg_slug}-managed"
fi
if [[ ! "$TARGET_PG_SERVER" =~ ^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$ ]]; then
  echo "ERROR: invalid --target-pg-server '${TARGET_PG_SERVER}'." >&2
  exit 2
fi

CRITICAL_TABLES=(
  "audit_log"
  "ontology_resource"
  "licensing_trial"
  "licensing_accepted_carrier"
  "licensing_entitlement_state"
)

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[migrate-db-to-managed] DRY RUN (no Azure resources or databases mutated)"
  echo "  runtime             : ${RUNTIME}"
  echo "  source_rg           : ${RG}"
  echo "  target_pg_rg        : ${TARGET_PG_RG}"
  echo "  target_pg_server    : ${TARGET_PG_SERVER} (${TARGET_PG_TIER}/${TARGET_PG_SKU})"
  echo "  network_mode        : ${NETWORK_MODE} (private => publicNetworkAccess=Disabled + Private Endpoint; allow_azure_services=${ALLOW_AZURE_SERVICES})"
  echo "  verified_tables     : ${CRITICAL_TABLES[*]}"
  echo "  audit_chain_check   : audit_log(seq, previous_hash, entry_hash) link continuity + source/target chain digest (missing table/columns fail)"
  echo "  frozen_workloads    : every ACA app/job with secret 'fdai-database-url' | every AKS Deployment/CronJob consuming 'fdai-db-secret' or an 'fdai-kv-*' Secret"
  echo "  rerun_guard         : refuse after cutover (DSN host/target tag/local marker) unless --force; non-empty target requires --force-overwrite-target"
  echo "  secret_hygiene      : ARM stdin PUT/PATCH + listSecrets merge + chmod-0600 PGPASSFILE (zero argv secrets); sslmode=require|verify-full"
  echo "  steps               : 1.Discover DB-secret holders + cutover guard -> 2.Provision/attach Managed PG (+vector, network mode) -> 3.Record PITR point (+pre-restore target dump) -> 4.Freeze all holders (EXIT auto-restore trap) -> 5.pg_dump/pg_restore -> 6.Verify row counts + audit hash-chain -> 7.Cut over secrets (listSecrets merge, revert on partial failure) + marker -> 8.Restore & restart all holders"
  exit 0
fi

need_bins=(az jq curl pg_dump pg_restore psql openssl)
[[ "$RUNTIME" == "aks" ]] && need_bins+=(kubectl)
for bin in "${need_bins[@]}"; do
  if ! command -v "$bin" >/dev/null 2>&1; then
    echo "ERROR: required tool '$bin' is not installed." >&2
    exit 2
  fi
done
fdai_require_tool_versions "${need_bins[@]}" || exit 2

if [[ ! -t 0 && "$AUTO_YES" -ne 1 ]]; then
  echo "ERROR: non-interactive shell requires --yes to run a live migration (or --dry-run to preview)." >&2
  exit 2
fi

# Require owner-only PG connection files (never passwords in CLI argv)
if [[ -z "${FDAI_SOURCE_PG_HOST:-}" || -z "${FDAI_SOURCE_PG_USER:-}" || -z "${FDAI_SOURCE_PG_PASSFILE:-}" || ! -r "${FDAI_SOURCE_PG_PASSFILE}" ]]; then
  echo "ERROR: set FDAI_SOURCE_PG_HOST, FDAI_SOURCE_PG_USER, and owner-only FDAI_SOURCE_PG_PASSFILE (chmod 600 pgpass file) before live cutover." >&2
  exit 2
fi
SRC_PG_PORT="${FDAI_SOURCE_PG_PORT:-5432}"
SRC_PG_DB="${FDAI_SOURCE_PG_DB:-$PG_DB}"
SRC_PG_SSLMODE="${FDAI_SOURCE_PG_SSLMODE:-require}"
SRC_SSL_ENV=()
if [[ -n "${FDAI_SOURCE_PG_SSLROOTCERT:-}" && -r "${FDAI_SOURCE_PG_SSLROOTCERT}" ]]; then
  SRC_PG_SSLMODE="${FDAI_SOURCE_PG_SSLMODE:-verify-full}"
  SRC_SSL_ENV=("PGSSLROOTCERT=${FDAI_SOURCE_PG_SSLROOTCERT}")
fi
case "$SRC_PG_SSLMODE" in
  require|verify-ca|verify-full) ;;
  disable|allow|prefer)
    echo "[migrate-db-to-managed] WARN: FDAI_SOURCE_PG_SSLMODE=${SRC_PG_SSLMODE} sends the source dump without enforced TLS (only acceptable over a private port-forward)." >&2 ;;
  *) echo "ERROR: invalid FDAI_SOURCE_PG_SSLMODE '${SRC_PG_SSLMODE}'." >&2; exit 2 ;;
esac
DST_PG_SSLMODE="require"
DST_SSL_ENV=()
if [[ -n "${FDAI_TARGET_PG_SSLROOTCERT:-}" && -r "${FDAI_TARGET_PG_SSLROOTCERT}" ]]; then
  DST_PG_SSLMODE="verify-full"
  DST_SSL_ENV=("PGSSLROOTCERT=${FDAI_TARGET_PG_SSLROOTCERT}")
fi

# ---------------------------------------------------------------------------
# Azure context
# ---------------------------------------------------------------------------
if [[ -n "$SUBSCRIPTION_ID" ]]; then
  SUB_ID="$(command az account show --subscription "$SUBSCRIPTION_ID" --query id -o tsv)"
else
  SUB_ID="$(command az account show --query id -o tsv)"
fi
if ! fdai_is_guid "$SUB_ID"; then
  echo "ERROR: could not resolve Azure subscription (run 'az login')." >&2
  exit 2
fi
SUB_ID="${SUB_ID,,}"
fdai_install_az_subscription_wrapper "$SUB_ID"
fdai_init_cloud_endpoints
ARM="$FDAI_ARM_ENDPOINT"

rc=0
RG_LOCATION="$(az_read group show -n "$RG" --query location -o tsv)" || rc=$?
if [[ "$rc" -eq 3 ]]; then
  echo "ERROR: resource group '$RG' does not exist." >&2
  exit 2
elif [[ "$rc" -ne 0 || -z "$RG_LOCATION" ]]; then
  echo "ERROR: could not read resource group '$RG' (refusing to guess region)." >&2
  exit 1
fi
REGION="${REGION:-$RG_LOCATION}"

STATE_DIR="$(fdai_secure_state_dir migrations)"
RUN_TS="$(date -u +%Y%m%dT%H%M%SZ)"
MARKER_FILE="${STATE_DIR}/${RG}.${TARGET_PG_SERVER}.cutover.json"
JOURNAL_FILE="${STATE_DIR}/${RG}.${TARGET_PG_SERVER}.${RUN_TS}.journal.json"
PERSISTED_PW_FILE="${STATE_DIR}/${TARGET_PG_SERVER}.admin.pw"
PG_HOST="${TARGET_PG_SERVER}.${FDAI_PG_DNS_SUFFIX}"

WORKDIR="$(mktemp -d)"
chmod 700 "$WORKDIR"
DUMP_FILE="$WORKDIR/fdai.dump"
PW_FILE="$WORKDIR/target.pw"
DSN_FILE="$WORKDIR/target.dsn"
ORIG_DSN_FILE="$WORKDIR/original.dsn"
DB_IN_KEY_VAULT=0
DST_PGPASS="$WORKDIR/dst.pgpass"
FROZEN_FILE="$WORKDIR/frozen.tsv"
PATCHED_FILE="$WORKDIR/patched.tsv"
: > "$FROZEN_FILE"
: > "$PATCHED_FILE"
WORKLOADS_FROZEN=0
TEMP_FW_CREATED=0
CUTOVER_STARTED=0
CUTOVER_DONE=0
_CLEANUP_DONE=0

log() { echo "[migrate-db-to-managed] $*"; }

dsn_host() {
  local d="$1"
  d="${d#*://}"
  d="${d##*@}"
  d="${d%%[:/?]*}"
  printf '%s' "${d,,}"
}

src_env() {
  env PGPASSFILE="$FDAI_SOURCE_PG_PASSFILE" PGHOST="$FDAI_SOURCE_PG_HOST" PGPORT="$SRC_PG_PORT" \
    PGUSER="$FDAI_SOURCE_PG_USER" PGDATABASE="$SRC_PG_DB" PGSSLMODE="$SRC_PG_SSLMODE" "${SRC_SSL_ENV[@]}" "$@"
}
dst_env() {
  env PGPASSFILE="$DST_PGPASS" PGHOST="$PG_HOST" PGPORT=5432 PGUSER="$PG_USER" PGDATABASE="$PG_DB" \
    PGSSLMODE="$DST_PG_SSLMODE" "${DST_SSL_ENV[@]}" "$@"
}

# ---------------------------------------------------------------------------
# Freeze / restore of every DB-secret holder
# ---------------------------------------------------------------------------
NEVER_CRON="0 0 31 2 *"

restore_workloads() {
  [[ "$WORKLOADS_FROZEN" -eq 1 ]] || return 0
  log "Restoring frozen DB-secret holders..." >&2
  local kind name a b rev
  while IFS=$'\t' read -r kind name a b; do
    [[ -n "$kind" ]] || continue
    case "$kind" in
      aca-app)
        IFS=',' read -r -a _revs <<<"$a"
        for rev in "${_revs[@]}"; do
          [[ -n "$rev" ]] || continue
          az containerapp revision activate -g "$RG" -n "$name" --revision "$rev" -o none >&2 \
            || echo "ERROR: failed to re-activate revision '${rev}' of '${name}' (activate it manually)." >&2
        done
        ;;
      aca-job-schedule)
        az containerapp job update -g "$RG" -n "$name" --cron-expression "$a" -o none >&2 \
          || echo "ERROR: failed to restore cron '${a}' on job '${name}' (restore it manually)." >&2
        ;;
      aca-job-event)
        az containerapp job update -g "$RG" -n "$name" --max-executions "$a" -o none >&2 \
          || echo "ERROR: failed to restore max-executions=${a} on job '${name}' (restore it manually)." >&2
        ;;
      k8s-deploy)
        kubectl -n "$K8S_NAMESPACE" scale "deployment/${name}" "--replicas=${a}" >/dev/null \
          || echo "ERROR: failed to restore replicas=${a} on deployment '${name}'." >&2
        ;;
      k8s-cronjob)
        kubectl -n "$K8S_NAMESPACE" patch "cronjob/${name}" --type merge -p "{\"spec\":{\"suspend\":${a}}}" >/dev/null \
          || echo "ERROR: failed to restore suspend=${a} on cronjob '${name}'." >&2
        ;;
    esac
  done < "$FROZEN_FILE"
  WORKLOADS_FROZEN=0
}

revert_partial_cutover() {
  [[ "$CUTOVER_STARTED" -eq 1 && "$CUTOVER_DONE" -eq 0 ]] || return 0
  echo "[migrate-db-to-managed] Reverting partially cut-over secrets to the original DSN..." >&2
  local kind name orig url
  if [[ "$DB_IN_KEY_VAULT" -eq 1 ]]; then
    fdai_kv_put_secret fdai-database-url <"$ORIG_DSN_FILE" \
      || echo "ERROR: failed to restore the original 'fdai-database-url' in Key Vault '${FDAI_KV_NAME}' (it may point at the new server)." >&2
    [[ "$RUNTIME" == "aks" ]] && delete_synced_k8s_secrets
  fi
  while IFS=$'\t' read -r kind name orig; do
    [[ -n "$kind" ]] || continue
    if jq -e 'any(.[]; .name == "fdai-database-url" and (.keyVaultUrl // "") != "")' "$orig" >/dev/null 2>&1; then
      fdai_aca_patch_secrets "$(aca_resource_id "${kind#aca-}" "$name")" "$(fdai_kv_strip_ref_values <"$orig")" \
        || echo "ERROR: failed to revert 'fdai-database-url' on ${kind} '${name}' (it may point at the new server)." >&2
      continue
    fi
    if [[ "$kind" == "aca-app" ]]; then
      url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${name}?api-version=2025-01-01"
    else
      url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${name}?api-version=2025-01-01"
    fi
    fdai_kv_strip_ref_values <"$orig" | jq -c '{properties: {configuration: {secrets: .}}}' |
      az rest --method patch --uri "$url" --body @/dev/stdin --headers Content-Type=application/json --output none \
      || echo "ERROR: failed to revert 'fdai-database-url' on ${kind} '${name}' (it may point at the new server)." >&2
  done < "$PATCHED_FILE"
}

delete_temp_pg_firewall() {
  if [[ "$TEMP_FW_CREATED" -eq 1 ]]; then
    az postgres flexible-server firewall-rule delete \
      -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" -n temp-migrate --yes -o none >/dev/null 2>&1 \
      || echo "[migrate-db-to-managed] WARN: could not delete temporary firewall rule 'temp-migrate' on '${TARGET_PG_SERVER}'." >&2
    TEMP_FW_CREATED=0
  fi
}

cleanup_on_exit() {
  local rc="${1:-$?}"
  if [[ "$_CLEANUP_DONE" -eq 1 ]]; then
    exit "$rc"
  fi
  _CLEANUP_DONE=1
  delete_temp_pg_firewall
  if [[ "$rc" -ne 0 ]]; then
    revert_partial_cutover
    restore_workloads
  fi
  rm -rf "$WORKDIR"
  exit "$rc"
}
trap 'cleanup_on_exit $?' EXIT
trap 'cleanup_on_exit 130' INT
trap 'cleanup_on_exit 143' TERM

# ---------------------------------------------------------------------------
# 1. Discover every holder of the DB secret + cutover guard
# ---------------------------------------------------------------------------
DB_APPS=()
DB_JOBS=()
DB_DEPLOYS=()
DB_CRONJOBS=()
CURRENT_DSN_HOSTS=()
DB_K8S_KV_SECRETS=()
K8S_NATIVE_IN_USE=0

aca_resource_id() {
  local type="containerApps"
  [[ "$1" == "job" ]] && type="jobs"
  printf '/subscriptions/%s/resourceGroups/%s/providers/Microsoft.App/%s/%s' "$SUB_ID" "$RG" "$type" "$2"
}

# The Key Vault driver fills a Kubernetes Secret only when it is absent.
delete_synced_k8s_secrets() {
  local secret
  for secret in "${DB_K8S_KV_SECRETS[@]}"; do
    [[ -n "$secret" ]] || continue
    kubectl -n "$K8S_NAMESPACE" delete secret "$secret" --ignore-not-found >/dev/null \
      || echo "ERROR: failed to delete Kubernetes Secret '${secret}'; it may keep the previous database URL." >&2
  done
}

# Loads the vault that holds the database URL, before anything is frozen.
load_db_key_vault() {
  if ! fdai_kv_load_from_refs "$1"; then
    echo "ERROR: could not read the Key Vault that holds 'fdai-database-url' in '${RG}' (refusing to continue)." >&2
    exit 1
  fi
  DB_IN_KEY_VAULT=1
}

aca_list_secrets() {
  # aca_list_secrets <app|job> <name>  -> JSON array (fail-closed)
  local kind="$1" name="$2" url out
  if [[ "$kind" == "app" ]]; then
    url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${name}/listSecrets?api-version=2025-01-01"
  else
    url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${name}/listSecrets?api-version=2025-01-01"
  fi
  if ! out="$(az_retry rest --method post --uri "$url" --query 'value' -o json)" || ! jq -e 'type == "array"' <<<"$out" >/dev/null 2>&1; then
    echo "ERROR: could not read secrets via listSecrets on Container ${kind} '${name}' (refusing to continue)." >&2
    return 1
  fi
  printf '%s' "$out"
}

if [[ "$RUNTIME" == "aca" ]]; then
  APPS_JSON="$(az_read containerapp list -g "$RG" -o json)" || { echo "ERROR: could not list Container Apps in '${RG}'." >&2; exit 1; }
  mapfile -t DB_APPS < <(jq -r '.[]? | select(any(.properties.configuration.secrets[]?; .name == "fdai-database-url")) | .name' <<<"${APPS_JSON:-[]}")
  _jrc=0
  JOBS_JSON="$(az_read containerapp job list -g "$RG" -o json)" || _jrc=$?
  if [[ "$_jrc" -eq 3 ]]; then
    JOBS_JSON="[]"
  elif [[ "$_jrc" -ne 0 ]]; then
    echo "ERROR: could not list Container Apps Jobs in '${RG}' (refusing to leave jobs writing to the old database)." >&2
    exit 1
  fi
  mapfile -t DB_JOBS < <(jq -r '.[]? | select(any(.properties.configuration.secrets[]?; .name == "fdai-database-url")) | .name' <<<"${JOBS_JSON:-[]}")
  if [[ "${#DB_APPS[@]}" -eq 0 ]]; then
    echo "ERROR: no Container App in '${RG}' holds secret 'fdai-database-url'." >&2
    exit 2
  fi
  for _app in "${DB_APPS[@]}"; do
    _secrets="$(aca_list_secrets app "$_app")" || exit 1
    printf '%s' "$_secrets" > "$WORKDIR/orig-app-${_app}.json"
    CURRENT_DSN_HOSTS+=("$(dsn_host "$(jq -r '.[] | select(.name == "fdai-database-url") | .value // ""' <<<"$_secrets")")")
  done
  for _job in "${DB_JOBS[@]}"; do
    _secrets="$(aca_list_secrets job "$_job")" || exit 1
    printf '%s' "$_secrets" > "$WORKDIR/orig-job-${_job}.json"
    CURRENT_DSN_HOSTS+=("$(dsn_host "$(jq -r '.[] | select(.name == "fdai-database-url") | .value // ""' <<<"$_secrets")")")
  done
  unset _secrets
  for _f in "$WORKDIR"/orig-app-*.json "$WORKDIR"/orig-job-*.json; do
    [[ -f "$_f" ]] || continue
    _ref="$(jq -c '{properties:{configuration:{secrets:[.[] | select(.name == "fdai-database-url" and (.keyVaultUrl // "") != "") | {name,keyVaultUrl,identity}]}}}' "$_f")"
    [[ "$(jq '.properties.configuration.secrets | length' <<<"$_ref")" -gt 0 ]] || continue
    if [[ "$DB_IN_KEY_VAULT" -eq 0 ]]; then
      load_db_key_vault "$_ref"
      jq -j '.[] | select(.name == "fdai-database-url") | .value // ""' "$_f" >"$ORIG_DSN_FILE"
      [[ -s "$ORIG_DSN_FILE" ]] || { echo "ERROR: could not read the current 'fdai-database-url' value (needed to undo a failed cutover)." >&2; exit 1; }
    elif ! fdai_kv_app_uses_refs "$_ref" fdai-database-url; then
      echo "ERROR: the workloads in '${RG}' read 'fdai-database-url' from different Key Vaults (refusing to continue)." >&2
      exit 1
    fi
  done
else
  if [[ -z "$AKS_CLUSTER" ]]; then
    AKS_CLUSTER="$(az_read aks list -g "$RG" --query '[0].name' -o tsv)" || { echo "ERROR: could not list AKS clusters in '${RG}'." >&2; exit 1; }
  fi
  if [[ -z "$AKS_CLUSTER" ]]; then
    echo "ERROR: no AKS cluster found in '${RG}' (pass --aks-cluster)." >&2
    exit 2
  fi
  az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --overwrite-existing >/dev/null
  K8S_SECRET_FILTER='def uses: (.envFrom // [] | any(.secretRef.name? // "" | test("^(fdai-db-secret|fdai-kv-.+)$"))) or (.env // [] | any(.valueFrom.secretKeyRef.name? // "" | test("^(fdai-db-secret|fdai-kv-.+)$")));'
  DEPLOYS_JSON="$(kubectl -n "$K8S_NAMESPACE" get deployments -o json)"
  mapfile -t DB_DEPLOYS < <(jq -r "${K8S_SECRET_FILTER}"' .items[]? | select(((.spec.template.spec.containers // []) + (.spec.template.spec.initContainers // [])) | any(uses)) | "\(.metadata.name)\t\(.spec.replicas // 1)"' <<<"$DEPLOYS_JSON")
  CRON_JSON="$(kubectl -n "$K8S_NAMESPACE" get cronjobs -o json)"
  mapfile -t DB_CRONJOBS < <(jq -r "${K8S_SECRET_FILTER}"' .items[]? | select(((.spec.jobTemplate.spec.template.spec.containers // []) + (.spec.jobTemplate.spec.template.spec.initContainers // [])) | any(uses)) | "\(.metadata.name)\t\(.spec.suspend // false)"' <<<"$CRON_JSON")
  if [[ "${#DB_DEPLOYS[@]}" -eq 0 ]]; then
    echo "ERROR: no Deployment in namespace '${K8S_NAMESPACE}' consumes secret 'fdai-db-secret' or an 'fdai-kv-*' Secret." >&2
    exit 2
  fi
  mapfile -t DB_K8S_KV_SECRETS < <(jq -rs '[.[].items[]? | (.spec.template // .spec.jobTemplate.spec.template) | .spec.containers[]?
    | .env[]? | select(.name == "FDAI_DATABASE_URL") | .valueFrom.secretKeyRef.name // empty | select(startswith("fdai-kv-"))] | unique | .[]' <<<"${DEPLOYS_JSON}${CRON_JSON}")
  jq -es '[.. | objects | (.secretRef?.name, .secretKeyRef?.name)] | index("fdai-db-secret") != null' <<<"${DEPLOYS_JSON}${CRON_JSON}" >/dev/null && K8S_NATIVE_IN_USE=1
  _dsn_rc=0
  _k8s_dsn="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" FDAI_DATABASE_URL "${DB_K8S_KV_SECRETS[@]}" fdai-db-secret)" || _dsn_rc=$?
  if [[ "${#DB_K8S_KV_SECRETS[@]}" -gt 0 ]]; then
    load_db_key_vault "$(kubectl -n "$K8S_NAMESPACE" get secretproviderclass -o json)"
    if [[ "$_dsn_rc" -ne 0 || -z "$_k8s_dsn" ]]; then
      echo "ERROR: could not read the current database URL from Kubernetes (needed to undo a failed cutover)." >&2
      exit 1
    fi
    printf '%s' "$_k8s_dsn" >"$ORIG_DSN_FILE"
  fi
  CURRENT_DSN_HOSTS+=("$(dsn_host "$_k8s_dsn")")
  unset _k8s_dsn
fi

log "DB-secret holders: apps=[${DB_APPS[*]:-}] jobs=[${DB_JOBS[*]:-}] deployments=[$(printf '%s ' "${DB_DEPLOYS[@]%%$'\t'*}")] cronjobs=[$(printf '%s ' "${DB_CRONJOBS[@]%%$'\t'*}")]"

CUTOVER_EVIDENCE=""
for _h in "${CURRENT_DSN_HOSTS[@]}"; do
  if [[ -n "$_h" && "$_h" == "${PG_HOST,,}" ]]; then
    CUTOVER_EVIDENCE="current fdai-database-url already points at ${PG_HOST}"
  fi
done
if [[ -f "$MARKER_FILE" ]]; then
  CUTOVER_EVIDENCE="${CUTOVER_EVIDENCE:+${CUTOVER_EVIDENCE}; }local marker ${MARKER_FILE}"
fi

# ---------------------------------------------------------------------------
# 2. Provision or attach target Managed PostgreSQL (zero argv passwords)
# ---------------------------------------------------------------------------
PG_ARM_URL="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${TARGET_PG_RG}/providers/Microsoft.DBforPostgreSQL/flexibleServers/${TARGET_PG_SERVER}?api-version=2024-08-01"
_pg_rc=0
PG_SHOW_JSON="$(az_read postgres flexible-server show -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" -o json)" || _pg_rc=$?
if [[ "$_pg_rc" -ne 0 && "$_pg_rc" -ne 3 ]]; then
  echo "ERROR: could not determine whether target Managed PG '${TARGET_PG_SERVER}' exists (refusing to create/overwrite on a read failure)." >&2
  exit 1
fi
if [[ "$_pg_rc" -eq 0 ]]; then
  _tag="$(jq -r '.tags["fdai:migration-cutover-at"] // empty' <<<"$PG_SHOW_JSON")"
  if [[ -n "$_tag" ]]; then
    CUTOVER_EVIDENCE="${CUTOVER_EVIDENCE:+${CUTOVER_EVIDENCE}; }target tag fdai:migration-cutover-at=${_tag}"
  fi
fi
if [[ -n "$CUTOVER_EVIDENCE" ]]; then
  if [[ "$FORCE" -ne 1 ]]; then
    echo "ERROR: migration to '${TARGET_PG_SERVER}' already cut over (${CUTOVER_EVIDENCE})." >&2
    echo "       Re-running would restore a stale source dump over live data. Pass --force only if you are certain." >&2
    exit 5
  fi
  echo "[migrate-db-to-managed] WARN: --force overrides cutover evidence (${CUTOVER_EVIDENCE})." >&2
fi

if [[ "$NETWORK_MODE" == "auto" ]]; then
  _pe_cnt="$(az_read network private-endpoint list -g "$RG" --query 'length(@)' -o tsv)" || { echo "ERROR: could not list private endpoints in '${RG}' to detect network mode (pass --network-mode)." >&2; exit 1; }
  if [[ "${_pe_cnt:-0}" =~ ^[1-9][0-9]*$ ]]; then
    NETWORK_MODE="private-backends"
  else
    NETWORK_MODE="public"
  fi
  log "Detected network mode: ${NETWORK_MODE}"
fi

if [[ "$_pg_rc" -eq 3 ]]; then
  if [[ "$NETWORK_MODE" != "public" && -z "$VNET_SUBNET_ID" ]]; then
    VNET_SUBNET_ID="$(az_read network private-endpoint list -g "$RG" --query '[0].subnet.id' -o tsv)" || true
    if [[ -z "$VNET_SUBNET_ID" ]]; then
      echo "ERROR: private network mode requires --pe-subnet-id (no existing private endpoint subnet found in '${RG}')." >&2
      exit 2
    fi
  fi
  if [[ -f "$PERSISTED_PW_FILE" ]]; then
    mv -f "$PERSISTED_PW_FILE" "${PERSISTED_PW_FILE}.${RUN_TS}.bak"
  fi
  # Guarantee Azure PG password complexity (uppercase + lowercase + digit, 24 chars, URL-safe)
  printf 'Fd%s9a' "$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 20)" > "$PERSISTED_PW_FILE"
  chmod 600 "$PERSISTED_PW_FILE"
  log "Generated target admin password persisted to ${PERSISTED_PW_FILE} (0600; move it to Key Vault)."
  PG_PUBLIC_ACCESS="Enabled"
  [[ "$NETWORK_MODE" != "public" ]] && PG_PUBLIC_ACCESS="Disabled"
  jq -cn --arg loc "$REGION" --arg tier "$TARGET_PG_TIER" --arg sku "$TARGET_PG_SKU" \
    --arg admin "$PG_USER" --rawfile pw "$PERSISTED_PW_FILE" --arg pna "$PG_PUBLIC_ACCESS" '
    {
      location: $loc,
      sku: { name: $sku, tier: $tier },
      tags: { "fdai:component": "state-store", "fdai:migrated-from": "self-hosted" },
      properties: {
        version: "16",
        administratorLogin: $admin,
        administratorLoginPassword: $pw,
        storage: { storageSizeGB: 64 },
        network: { publicNetworkAccess: $pna },
        backup: { backupRetentionDays: 7, geoRedundantBackup: "Disabled" },
        highAvailability: { mode: "Disabled" }
      }
    }' | az rest --method put --uri "$PG_ARM_URL" --body @/dev/stdin --headers Content-Type=application/json --output none
  pg_state=""
  for _ in $(seq 1 "${FDAI_PG_READY_POLLS:-48}"); do
    pg_state="$(az postgres flexible-server show -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" --query state -o tsv 2>/dev/null || echo '')"
    if [[ "$pg_state" == "Ready" ]]; then break; fi
    sleep "${FDAI_PG_READY_INTERVAL:-10}"
  done
  if [[ "$pg_state" != "Ready" ]]; then
    echo "ERROR: target Managed PostgreSQL server '${TARGET_PG_SERVER}' did not reach Ready state (last_state=${pg_state:-unknown})." >&2
    exit 1
  fi
  az postgres flexible-server db create -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" -n "$PG_DB" -o none
  az postgres flexible-server parameter set \
    -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" \
    --name azure.extensions --value "VECTOR,PG_TRGM,PGCRYPTO,UUID-OSSP" -o none
  if [[ "$NETWORK_MODE" == "public" && "$ALLOW_AZURE_SERVICES" -eq 1 ]]; then
    log "NOTE: --allow-azure-services: adding AllowAzureServices (0.0.0.0) firewall rule."
    az postgres flexible-server firewall-rule create -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" \
      -n AllowAzureServices --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none
  fi
  if [[ "$NETWORK_MODE" != "public" ]]; then
    PG_ID="$(az postgres flexible-server show -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" --query id -o tsv)"
    PE_NAME="${PE_NAME:-pep-${TARGET_PG_SERVER}-pg}"
    PG_ZONE="privatelink.${FDAI_PG_DNS_SUFFIX}"
    DNS_RG="${PRIVATE_DNS_RG:-$RG}"
    VNET_ID="${VNET_SUBNET_ID%/subnets/*}"
    _zrc=0
    az_read network private-dns zone show -g "$DNS_RG" -n "$PG_ZONE" --query id -o tsv >/dev/null || _zrc=$?
    if [[ "$_zrc" -eq 3 && -z "$PRIVATE_DNS_RG" ]]; then
      az network private-dns zone create -g "$DNS_RG" -n "$PG_ZONE" -o none
    elif [[ "$_zrc" -ne 0 ]]; then
      echo "ERROR: Private DNS zone '${PG_ZONE}' unavailable in '${DNS_RG}'." >&2
      exit 1
    fi
    _perc=0
    az_read network private-endpoint show -g "$RG" -n "$PE_NAME" --query id -o tsv >/dev/null || _perc=$?
    if [[ "$_perc" -eq 3 ]]; then
      az network private-endpoint create -g "$RG" -n "$PE_NAME" -l "$REGION" --subnet "$VNET_SUBNET_ID" \
        --private-connection-resource-id "$PG_ID" --group-id postgresqlServer --connection-name "${PE_NAME}-psc" -o none
    elif [[ "$_perc" -ne 0 ]]; then
      echo "ERROR: could not read Private Endpoint '${PE_NAME}'." >&2
      exit 1
    fi
    ZONE_ID="$(az network private-dns zone show -g "$DNS_RG" -n "$PG_ZONE" --query id -o tsv)"
    if ! az network private-endpoint dns-zone-group list -g "$RG" --endpoint-name "$PE_NAME" -o json | jq -e --arg z "${ZONE_ID,,}" 'any(.[]?; any(.privateDnsZoneConfigs[]?; (.privateDnsZoneId // "" | ascii_downcase) == $z))' >/dev/null 2>&1; then
      az network private-endpoint dns-zone-group create -g "$RG" --endpoint-name "$PE_NAME" \
        -n default --private-dns-zone "$ZONE_ID" --zone-name postgresqlServer -o none
    fi
    if ! az network private-dns link vnet list -g "$DNS_RG" -z "$PG_ZONE" --query "[].virtualNetwork.id" -o tsv | grep -Fxiq "$VNET_ID"; then
      az network private-dns link vnet create -g "$DNS_RG" -z "$PG_ZONE" -n "link-${TARGET_PG_SERVER}" \
        --virtual-network "$VNET_ID" --registration-enabled false -o none
    fi
    log "Managed PG '${TARGET_PG_SERVER}' is private (publicNetworkAccess=Disabled, PE=${PE_NAME}); run this script from inside the VNet."
  fi
  cp "$PERSISTED_PW_FILE" "$PW_FILE"
else
  if [[ -n "${FDAI_TARGET_PG_PASSWORD_FILE:-}" && -r "${FDAI_TARGET_PG_PASSWORD_FILE}" ]]; then
    cp "$FDAI_TARGET_PG_PASSWORD_FILE" "$PW_FILE"
  elif [[ -r "$PERSISTED_PW_FILE" ]]; then
    cp "$PERSISTED_PW_FILE" "$PW_FILE"
  else
    echo "ERROR: existing Managed PG '${TARGET_PG_SERVER}' requires FDAI_TARGET_PG_PASSWORD_FILE (owner-only readable)." >&2
    exit 2
  fi
fi
chmod 600 "$PW_FILE"

printf '%s:5432:%s:%s:%s\n' "$PG_HOST" "$PG_DB" "$PG_USER" "$(tr -d '\r\n' < "$PW_FILE")" > "$DST_PGPASS"
chmod 600 "$DST_PGPASS"
printf 'postgresql://%s:%s@%s:5432/%s?sslmode=require' \
  "$PG_USER" "$(tr -d '\r\n' < "$PW_FILE")" "$PG_HOST" "$PG_DB" > "$DSN_FILE"
chmod 600 "$DSN_FILE"

# Add temporary workstation firewall rule for psql/pg_restore when target PG allows public access
TARGET_PG_PUB_ACCESS="$(az_read postgres flexible-server show -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" --query network.publicNetworkAccess -o tsv)" || {
  echo "ERROR: could not read publicNetworkAccess of '${TARGET_PG_SERVER}'." >&2
  exit 1
}
if [[ "${TARGET_PG_PUB_ACCESS,,}" != "disabled" && "${FDAI_SKIP_TEMP_PG_FIREWALL:-0}" != "1" ]]; then
  MY_IP=""
  for ip_url in "https://api.ipify.org" "https://ifconfig.me/ip" "https://checkip.amazonaws.com"; do
    cand_ip="$(curl --proto '=https' --tlsv1.2 -fsS -m 10 "$ip_url" 2>/dev/null | tr -d '[:space:]' || true)"
    if [[ "$cand_ip" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]]; then
      MY_IP="$cand_ip"
      break
    fi
  done
  if [[ -z "$MY_IP" ]]; then
    echo "ERROR: could not determine workstation public IPv4 for temporary PostgreSQL firewall rule (set FDAI_SKIP_TEMP_PG_FIREWALL=1 if migrating over a private VNet)." >&2
    exit 1
  fi
  az postgres flexible-server firewall-rule create -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" \
    -n temp-migrate --start-ip-address "$MY_IP" --end-ip-address "$MY_IP" -o none
  TEMP_FW_CREATED=1
fi

# pg_dump major must be >= source server major
SRC_SERVER_NUM="$(src_env psql -tAq -v ON_ERROR_STOP=1 -c "SHOW server_version_num;" | tr -d '[:space:]')"
fdai_require_pg_dump_compatible "$(( ${SRC_SERVER_NUM:-0} / 10000 ))" || exit 2

# ---------------------------------------------------------------------------
# 3. Restore point + target overwrite guard
# ---------------------------------------------------------------------------
PITR_RESTORE_POINT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
TARGET_PUBLIC_TABLES="$(dst_env psql -tAq -v ON_ERROR_STOP=1 -c "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public';" | tr -d '[:space:]')"
if [[ ! "$TARGET_PUBLIC_TABLES" =~ ^[0-9]+$ ]]; then
  echo "ERROR: could not inspect target database '${PG_DB}' on '${PG_HOST}'." >&2
  exit 1
fi
PRE_RESTORE_DUMP=""
RESTORE_CLEAN_ARGS=()
if [[ "$TARGET_PUBLIC_TABLES" -gt 0 ]]; then
  if [[ "$FORCE_OVERWRITE_TARGET" -ne 1 ]]; then
    echo "ERROR: target database '${PG_DB}' on '${TARGET_PG_SERVER}' already has ${TARGET_PUBLIC_TABLES} public table(s). Pass --force-overwrite-target to replace it (a pre-restore dump is taken first)." >&2
    exit 2
  fi
  PRE_RESTORE_DUMP="${STATE_DIR}/${TARGET_PG_SERVER}.pre-restore.${RUN_TS}.dump"
  log "Taking pre-restore dump of target to ${PRE_RESTORE_DUMP} (0600)..."
  dst_env pg_dump --format=custom --no-owner --no-privileges --file="$PRE_RESTORE_DUMP"
  chmod 600 "$PRE_RESTORE_DUMP"
  RESTORE_CLEAN_ARGS=(--clean --if-exists)
fi
jq -n --arg rg "$RG" --arg srv "$TARGET_PG_SERVER" --arg host "$PG_HOST" --arg pitr "$PITR_RESTORE_POINT" \
  --arg pre "$PRE_RESTORE_DUMP" --arg tables "$TARGET_PUBLIC_TABLES" \
  '{resource_group:$rg, target_server:$srv, target_host:$host, pitr_restore_point:$pitr, target_public_tables_before:($tables|tonumber), pre_restore_dump:$pre, status:"started"}' > "$JOURNAL_FILE"
chmod 600 "$JOURNAL_FILE"
log "PITR restore point recorded: ${PITR_RESTORE_POINT} (journal ${JOURNAL_FILE})."

# ---------------------------------------------------------------------------
# 4. Freeze writes on every DB-secret holder
# ---------------------------------------------------------------------------
WORKLOADS_FROZEN=1
if [[ "$RUNTIME" == "aca" ]]; then
  for _job in "${DB_JOBS[@]}"; do
    _jjson="$(az_read containerapp job show -g "$RG" -n "$_job" -o json)" || { echo "ERROR: could not read job '${_job}'." >&2; exit 1; }
    _trigger="$(jq -r '.properties.configuration.triggerType // "Manual"' <<<"$_jjson")"
    case "$_trigger" in
      Schedule)
        _cron="$(jq -r '.properties.configuration.scheduleTriggerConfig.cronExpression // empty' <<<"$_jjson")"
        printf 'aca-job-schedule\t%s\t%s\t\n' "$_job" "$_cron" >> "$FROZEN_FILE"
        az containerapp job update -g "$RG" -n "$_job" --cron-expression "$NEVER_CRON" -o none
        ;;
      Event)
        _maxe="$(jq -r '.properties.configuration.eventTriggerConfig.scale.maxExecutions // 10' <<<"$_jjson")"
        printf 'aca-job-event\t%s\t%s\t\n' "$_job" "$_maxe" >> "$FROZEN_FILE"
        az containerapp job update -g "$RG" -n "$_job" --max-executions 0 -o none
        ;;
    esac
    while read -r _exec; do
      [[ -n "$_exec" ]] || continue
      az containerapp job stop -g "$RG" -n "$_job" --job-execution-name "$_exec" -o none
    done < <(az containerapp job execution list -g "$RG" -n "$_job" --query "[?properties.status=='Running'].name" -o tsv)
  done
  for _app in "${DB_APPS[@]}"; do
    _revs="$(az_read containerapp revision list -g "$RG" -n "$_app" --query "[?properties.active].name" -o tsv)" || { echo "ERROR: could not list revisions of '${_app}'." >&2; exit 1; }
    _revs_csv="$(tr '\n' ',' <<<"$_revs" | sed 's/,*$//')"
    printf 'aca-app\t%s\t%s\t\n' "$_app" "$_revs_csv" >> "$FROZEN_FILE"
    IFS=',' read -r -a _rev_arr <<<"$_revs_csv"
    for _rev in "${_rev_arr[@]}"; do
      [[ -n "$_rev" ]] || continue
      # ACA rejects maxReplicas=0, so writes are frozen by deactivating every active revision.
      az containerapp revision deactivate -g "$RG" -n "$_app" --revision "$_rev" -o none
    done
  done
  for _app in "${DB_APPS[@]}"; do
    _still=""
    for _ in $(seq 1 "${FDAI_FREEZE_POLLS:-24}"); do
      _still="$(az containerapp revision list -g "$RG" -n "$_app" --query "[?properties.active].name" -o tsv 2>/dev/null || echo unknown)"
      [[ -z "$_still" ]] && break
      sleep "${FDAI_FREEZE_INTERVAL:-5}"
    done
    if [[ -n "$_still" ]]; then
      echo "ERROR: Container App '${_app}' still has active revision(s) (${_still//$'\n'/,}); write freeze not confirmed." >&2
      exit 1
    fi
  done
else
  for _c in "${DB_CRONJOBS[@]}"; do
    _name="${_c%%$'\t'*}"; _susp="${_c#*$'\t'}"
    printf 'k8s-cronjob\t%s\t%s\t\n' "$_name" "$_susp" >> "$FROZEN_FILE"
    kubectl -n "$K8S_NAMESPACE" patch "cronjob/${_name}" --type merge -p '{"spec":{"suspend":true}}' >/dev/null
  done
  for _d in "${DB_DEPLOYS[@]}"; do
    _name="${_d%%$'\t'*}"; _reps="${_d#*$'\t'}"
    [[ "$_reps" =~ ^[0-9]+$ ]] || _reps=1
    printf 'k8s-deploy\t%s\t%s\t\n' "$_name" "$_reps" >> "$FROZEN_FILE"
    kubectl -n "$K8S_NAMESPACE" scale "deployment/${_name}" --replicas=0 >/dev/null
  done
  for _d in "${DB_DEPLOYS[@]}"; do
    _name="${_d%%$'\t'*}"
    _cur=""
    for _ in $(seq 1 "${FDAI_FREEZE_POLLS:-24}"); do
      _cur="$(kubectl -n "$K8S_NAMESPACE" get "deployment/${_name}" -o jsonpath='{.status.replicas}' 2>/dev/null || echo unknown)"
      [[ -z "$_cur" || "$_cur" == "0" ]] && break
      sleep "${FDAI_FREEZE_INTERVAL:-5}"
    done
    if [[ -n "$_cur" && "$_cur" != "0" ]]; then
      echo "ERROR: deployment '${_name}' still has ${_cur} replica(s); write freeze not confirmed." >&2
      exit 1
    fi
  done
  _active_jobs="$(kubectl -n "$K8S_NAMESPACE" get jobs -o json | jq -r '[.items[]? | select((.status.active // 0) > 0) | select(any(.metadata.ownerReferences[]?; .kind == "CronJob"))] | length')"
  if [[ "${_active_jobs:-0}" != "0" ]]; then
    echo "ERROR: ${_active_jobs} CronJob-owned Job(s) are still running; wait for them to finish and retry." >&2
    exit 1
  fi
fi
log "Write freeze confirmed on all DB-secret holders."

# ---------------------------------------------------------------------------
# 5. Dump & restore via PGPASSFILE (zero passwords or DSNs in CLI argv)
# ---------------------------------------------------------------------------
src_env pg_dump --format=custom --no-owner --no-privileges --file="$DUMP_FILE"
dst_env psql -v ON_ERROR_STOP=1 -c "CREATE EXTENSION IF NOT EXISTS vector;" >/dev/null
dst_env pg_restore "${RESTORE_CLEAN_ARGS[@]}" --no-owner --no-privileges --exit-on-error --dbname="$PG_DB" "$DUMP_FILE"

# ---------------------------------------------------------------------------
# 6. Independent row-count, licensing-anchor, and audit hash-chain verification
# ---------------------------------------------------------------------------
for tbl in "${CRITICAL_TABLES[@]}"; do
  q="SELECT CASE WHEN to_regclass('public.${tbl}') IS NULL THEN -1 ELSE (SELECT count(*) FROM public.${tbl}) END;"
  src_cnt="$(src_env psql -tAq -v ON_ERROR_STOP=1 -c "$q" | tr -d '[:space:]')"
  dst_cnt="$(dst_env psql -tAq -v ON_ERROR_STOP=1 -c "$q" | tr -d '[:space:]')"
  if [[ -z "$src_cnt" || "$src_cnt" != "$dst_cnt" ]]; then
    echo "ERROR: integrity mismatch on table '${tbl}' (source=${src_cnt:-?}, target=${dst_cnt:-?}). Aborting cutover." >&2
    exit 1
  fi
done

# audit_log schema (migrations/alembic/0001_*_base.sql): seq BIGSERIAL, previous_hash TEXT, entry_hash TEXT.
# Each row's previous_hash must equal the entry_hash of the preceding row (ordered by seq).
AUDIT_SCHEMA_Q="SELECT CASE WHEN to_regclass('public.audit_log') IS NULL THEN 'missing_table' WHEN (SELECT count(DISTINCT column_name) FROM information_schema.columns WHERE table_schema = 'public' AND table_name = 'audit_log' AND column_name IN ('seq', 'previous_hash', 'entry_hash')) < 3 THEN 'missing_columns' ELSE 'ok' END;"
AUDIT_CHAIN_Q="SELECT (SELECT count(*) FROM (SELECT previous_hash, lag(entry_hash) OVER (ORDER BY seq) AS expected_prev FROM public.audit_log) c WHERE c.expected_prev IS NOT NULL AND c.previous_hash IS DISTINCT FROM c.expected_prev) || '|' || COALESCE((SELECT md5(string_agg(seq::text || ':' || previous_hash || ':' || entry_hash, ',' ORDER BY seq)) FROM public.audit_log), 'empty');"
for side in source target; do
  if [[ "$side" == "source" ]]; then
    schema_state="$(src_env psql -tAq -v ON_ERROR_STOP=1 -c "$AUDIT_SCHEMA_Q" | tr -d '[:space:]')"
  else
    schema_state="$(dst_env psql -tAq -v ON_ERROR_STOP=1 -c "$AUDIT_SCHEMA_Q" | tr -d '[:space:]')"
  fi
  if [[ "$schema_state" != "ok" ]]; then
    echo "ERROR: audit_log hash-chain cannot be verified on ${side} (${schema_state:-query_failed}: requires seq, previous_hash, entry_hash). Aborting cutover." >&2
    exit 1
  fi
done
SRC_CHAIN="$(src_env psql -tAq -v ON_ERROR_STOP=1 -c "$AUDIT_CHAIN_Q" | tr -d '[:space:]')"
DST_CHAIN="$(dst_env psql -tAq -v ON_ERROR_STOP=1 -c "$AUDIT_CHAIN_Q" | tr -d '[:space:]')"
chain_breaks="${DST_CHAIN%%|*}"
if [[ ! "$chain_breaks" =~ ^[0-9]+$ || "$chain_breaks" != "0" ]]; then
  echo "ERROR: audit_log hash-chain continuity verification failed on target (${chain_breaks:-query_failed} broken link(s)). Aborting cutover." >&2
  exit 1
fi
if [[ -z "$SRC_CHAIN" || "$SRC_CHAIN" != "$DST_CHAIN" ]]; then
  echo "ERROR: audit_log chain digest differs between source and target (source=${SRC_CHAIN:-?}, target=${DST_CHAIN:-?}). Aborting cutover." >&2
  exit 1
fi

# Verification succeeded; delete temporary workstation firewall rule immediately
delete_temp_pg_firewall

# ---------------------------------------------------------------------------
# 7. Cut over DSN secrets (listSecrets merge; revert on partial failure) + marker
# ---------------------------------------------------------------------------
CUTOVER_STARTED=1
CUTOVER_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
if [[ "$DB_IN_KEY_VAULT" -eq 1 ]]; then
  fdai_kv_put_secret fdai-database-url <"$DSN_FILE"
fi
if [[ "$RUNTIME" == "aca" ]]; then
  for kind_name in "${DB_APPS[@]/#/app:}" "${DB_JOBS[@]/#/job:}"; do
    [[ "$kind_name" == *: ]] && continue
    kind="${kind_name%%:*}"; name="${kind_name#*:}"
    orig="$WORKDIR/orig-${kind}-${name}.json"
    if [[ "$kind" == "app" ]]; then
      url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${name}?api-version=2025-01-01"
    else
      url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${name}?api-version=2025-01-01"
    fi
    printf 'aca-%s\t%s\t%s\n' "$kind" "$name" "$orig" >> "$PATCHED_FILE"
    if jq -e 'any(.[]; .name == "fdai-database-url" and (.keyVaultUrl // "") != "")' "$orig" >/dev/null; then
      # Writing the same reference again makes Container Apps read the new value now.
      fdai_aca_patch_secrets "$(aca_resource_id "$kind" "$name")" "$(fdai_kv_strip_ref_values <"$orig")"
      continue
    fi
    jq -cn --slurpfile existing "$orig" --rawfile dsn "$DSN_FILE" '
      {properties: {configuration: {secrets: (
        [$existing[0][] | select(.name != "fdai-database-url")
          | if (.keyVaultUrl // "") != "" then {name, keyVaultUrl, identity} else . end]
        + [{name:"fdai-database-url", value:$dsn}]
      )}}}' |
      az rest --method patch --uri "$url" --body @/dev/stdin --headers Content-Type=application/json --output none
  done
else
  if [[ "$K8S_NATIVE_IN_USE" -eq 1 ]]; then
    kubectl -n "$K8S_NAMESPACE" create secret generic fdai-db-secret \
      --from-file="FDAI_DATABASE_URL=${DSN_FILE}" \
      --from-file="FDAI_STATE_STORE_DSN=${DSN_FILE}" \
      --dry-run=client -o yaml | kubectl -n "$K8S_NAMESPACE" apply --server-side --force-conflicts --field-manager fdai-db-migrate -f - >/dev/null
  fi
  delete_synced_k8s_secrets
fi
CUTOVER_DONE=1
jq -n --arg rg "$RG" --arg srv "$TARGET_PG_SERVER" --arg host "$PG_HOST" --arg at "$CUTOVER_AT" --arg pitr "$PITR_RESTORE_POINT" \
  --arg apps "${DB_APPS[*]:-}" --arg jobs "${DB_JOBS[*]:-}" \
  '{resource_group:$rg, target_server:$srv, target_host:$host, cutover_at:$at, pitr_restore_point:$pitr, apps:($apps|split(" ")|map(select(length>0))), jobs:($jobs|split(" ")|map(select(length>0)))}' > "$MARKER_FILE"
chmod 600 "$MARKER_FILE"
PG_ID="${PG_ID:-$(az postgres flexible-server show -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" --query id -o tsv)}"
az tag update --resource-id "$PG_ID" --operation Merge --tags "fdai:migration-cutover-at=${CUTOVER_AT}" -o none \
  || echo "[migrate-db-to-managed] WARN: could not tag '${TARGET_PG_SERVER}' with fdai:migration-cutover-at (local marker ${MARKER_FILE} still guards reruns)." >&2
jq '.status = "cutover"' "$JOURNAL_FILE" > "$JOURNAL_FILE.tmp" && mv "$JOURNAL_FILE.tmp" "$JOURNAL_FILE"

# ---------------------------------------------------------------------------
# 8. Restore original workloads and restart them onto the new DSN
# ---------------------------------------------------------------------------
restore_workloads
if [[ "$RUNTIME" == "aca" ]]; then
  for _app in "${DB_APPS[@]}"; do
    while read -r _rev; do
      [[ -n "$_rev" ]] || continue
      az containerapp revision restart -g "$RG" -n "$_app" --revision "$_rev" -o none
    done < <(az containerapp revision list -g "$RG" -n "$_app" --query "[?properties.active].name" -o tsv)
  done
else
  for _d in "${DB_DEPLOYS[@]}"; do
    _name="${_d%%$'\t'*}"; _reps="${_d#*$'\t'}"
    kubectl -n "$K8S_NAMESPACE" rollout restart "deployment/${_name}" >/dev/null
    if [[ "$_reps" != "0" ]]; then
      _kv_secret="$(jq -r --arg n "$_name" '[.items[] | select(.metadata.name == $n) | .spec.template.spec.containers[].env[]?
        | select(.name == "FDAI_DATABASE_URL") | .valueFrom.secretKeyRef.name // empty | select(startswith("fdai-kv-"))][0] // empty' <<<"$DEPLOYS_JSON")"
      if [[ -n "$_kv_secret" ]]; then
        fdai_kv_aks_converge "$K8S_NAMESPACE" "deployment/${_name}" "$_kv_secret" FDAI_DATABASE_URL "$(<"$DSN_FILE")"
      else
        kubectl -n "$K8S_NAMESPACE" rollout status "deployment/${_name}" --timeout=240s
      fi
    fi
  done
fi

log "Migration verified (tables + audit hash-chain) and cut over to '${TARGET_PG_SERVER}' (PITR restore point ${PITR_RESTORE_POINT}, marker ${MARKER_FILE})."
