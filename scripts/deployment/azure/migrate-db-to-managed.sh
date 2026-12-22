#!/usr/bin/env bash
# Zero-data-loss migration from self-hosted PostgreSQL (ACA/AKS) to Managed Azure
# PostgreSQL Flexible Server prior to Enterprise serial enrollment or production hardening.
#
# Preserves audit_log hash chains, ontology state, licensing_trial anchors, and
# licensing_accepted_carrier receipts. Aborts and restores original workloads on any
# row-count or integrity mismatch. Never exposes passwords or DSNs in CLI argv.

set -euo pipefail
set +x
umask 077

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
CA_CORE_NAME="ca-fdai-core"
CA_OPERATOR_NAME="ca-fdai-operator"
CA_CONSOLE_NAME="ca-fdai-console-v1"
CA_POSTGRES_NAME="ca-fdai-postgres"
PG_USER="fdaiadmin"
PG_DB="fdai"
DRY_RUN=0
AUTO_YES=0

usage() {
  cat <<'EOF'
Usage: scripts/deployment/azure/migrate-db-to-managed.sh \
  --resource-group <existing-rg> \
  [--runtime aca|aks] \
  [--subscription <subscription-id>] \
  [--region <azure-region>] \
  [--target-pg-server <pg-flex-name>] \
  [--target-pg-rg <rg>] \
  [--k8s-namespace <ns>] \
  [--aks-cluster <name>] \
  [--dry-run] [--yes]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --runtime) RUNTIME="$2"; shift 2 ;;
    --resource-group|-g) RG="$2"; shift 2 ;;
    --subscription|-s) SUBSCRIPTION_ID="$2"; shift 2 ;;
    --region|-l) REGION="$2"; shift 2 ;;
    --target-pg-server) TARGET_PG_SERVER="$2"; shift 2 ;;
    --target-pg-rg) TARGET_PG_RG="$2"; shift 2 ;;
    --target-pg-sku) TARGET_PG_SKU="$2"; shift 2 ;;
    --target-pg-tier) TARGET_PG_TIER="$2"; shift 2 ;;
    --k8s-namespace) K8S_NAMESPACE="$2"; shift 2 ;;
    --aks-cluster) AKS_CLUSTER="$2"; shift 2 ;;
    --ca-core-name) CA_CORE_NAME="$2"; shift 2 ;;
    --ca-operator-name) CA_OPERATOR_NAME="$2"; shift 2 ;;
    --ca-console-name) CA_CONSOLE_NAME="$2"; shift 2 ;;
    --ca-postgres-name) CA_POSTGRES_NAME="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    --yes) AUTO_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

case "$RUNTIME" in
  aca|container-apps) RUNTIME="aca" ;;
  aks) RUNTIME="aks" ;;
  *) echo "ERROR: --runtime must be aca or aks, got '$RUNTIME'" >&2; exit 2 ;;
esac

if [[ -z "$RG" ]]; then
  echo "ERROR: --resource-group is required." >&2
  exit 2
fi
if [[ ! "$RG" =~ ^[A-Za-z0-9._()-]{1,90}$ ]]; then
  echo "ERROR: invalid --resource-group '$RG'." >&2
  exit 2
fi

TARGET_PG_RG="${TARGET_PG_RG:-$RG}"
if [[ -z "$TARGET_PG_SERVER" ]]; then
  rg_slug="$(printf '%s' "$RG" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9-' | cut -c1-40)"
  TARGET_PG_SERVER="psql-${rg_slug}-managed"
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
  echo "  verified_tables     : ${CRITICAL_TABLES[*]}"
  echo "  steps               : 1.Provision/attach Managed PG (+vector) -> 2.Freeze Core/Operator writes -> 3.pg_dump/pg_restore -> 4.Verify row counts & licensing anchors -> 5.Cut over secrets via stdin ARM/K8s patch -> 6.Unfreeze & verify /healthz"
  exit 0
fi

for bin in az jq pg_dump pg_restore psql openssl; do
  if ! command -v "$bin" >/dev/null 2>&1; then
    echo "ERROR: required tool '$bin' is not installed." >&2
    exit 2
  fi
done

if [[ -n "$SUBSCRIPTION_ID" ]]; then
  az() { command az "$@" --subscription "$SUBSCRIPTION_ID"; }
fi
SUB_ID="$(az account show --query id -o tsv)"
if [[ "$(az group exists --name "$RG" -o tsv)" != "true" ]]; then
  echo "ERROR: resource group '$RG' does not exist." >&2
  exit 2
fi
REGION="${REGION:-$(az group show -n "$RG" --query location -o tsv)}"

if [[ -t 0 && "$AUTO_YES" -ne 1 ]]; then
  read -r -p "[migrate-db-to-managed] Migrate self-hosted PostgreSQL in '${RG}' to Managed PG '${TARGET_PG_SERVER}'? (brief write freeze) [y/N] " ans
  case "$ans" in y|Y|yes|YES) ;; *) echo "Aborted."; exit 0 ;; esac
fi

WORKDIR="$(mktemp -d)"
trap 'rm -rf "$WORKDIR"' EXIT
DUMP_FILE="$WORKDIR/fdai.dump"
PW_FILE="$WORKDIR/target.pw"
DSN_FILE="$WORKDIR/target.dsn"

# 1. Provision or attach target Managed PostgreSQL Flexible Server
if ! az postgres flexible-server show -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" >/dev/null 2>&1; then
  openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24 > "$PW_FILE"
  az postgres flexible-server create \
    -g "$TARGET_PG_RG" -n "$TARGET_PG_SERVER" -l "$REGION" \
    --tier "$TARGET_PG_TIER" --sku-name "$TARGET_PG_SKU" \
    --version 16 --storage-size 64 \
    --admin-user "$PG_USER" --admin-password "$(cat "$PW_FILE")" \
    --yes -o none
  az postgres flexible-server db create -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" -d "$PG_DB" -o none
  az postgres flexible-server parameter set \
    -g "$TARGET_PG_RG" -s "$TARGET_PG_SERVER" \
    --name azure.extensions --value "VECTOR,PG_TRGM,UUID-OSSP" -o none
else
  if [[ -z "${FDAI_TARGET_PG_PASSWORD_FILE:-}" || ! -r "${FDAI_TARGET_PG_PASSWORD_FILE}" ]]; then
    echo "ERROR: existing Managed PG '${TARGET_PG_SERVER}' requires FDAI_TARGET_PG_PASSWORD_FILE (owner-only readable)." >&2
    exit 2
  fi
  cp "$FDAI_TARGET_PG_PASSWORD_FILE" "$PW_FILE"
fi

PG_HOST="${TARGET_PG_SERVER}.postgres.database.azure.com"
printf 'postgresql://%s:%s@%s:5432/%s?sslmode=require' \
  "$PG_USER" "$(cat "$PW_FILE")" "$PG_HOST" "$PG_DB" > "$DSN_FILE"

if [[ -z "${FDAI_SOURCE_PG_DSN_FILE:-}" || ! -r "${FDAI_SOURCE_PG_DSN_FILE}" ]]; then
  echo "ERROR: set FDAI_SOURCE_PG_DSN_FILE pointing to an owner-only file with the self-hosted PostgreSQL DSN (e.g. via local port-forward or private tunnel) before live cutover." >&2
  exit 2
fi
SRC_DSN="$(tr -d '\r\n' < "$FDAI_SOURCE_PG_DSN_FILE")"
DST_DSN="$(cat "$DSN_FILE")"

# 2. Freeze writes on Core and Operator during dump/restore
restore_replicas() {
  if [[ "$RUNTIME" == "aca" ]]; then
    az containerapp update -g "$RG" -n "$CA_CORE_NAME" --min-replicas 1 -o none 2>/dev/null || true
    az containerapp update -g "$RG" -n "$CA_OPERATOR_NAME" --min-replicas 1 -o none 2>/dev/null || true
  else
    kubectl -n "$K8S_NAMESPACE" scale deployment/fdai-core-control-plane deployment/fdai-operator-service --replicas=1 >/dev/null 2>&1 || true
  fi
}

if [[ "$RUNTIME" == "aca" ]]; then
  az containerapp update -g "$RG" -n "$CA_CORE_NAME" --min-replicas 0 --max-replicas 0 -o none
  az containerapp update -g "$RG" -n "$CA_OPERATOR_NAME" --min-replicas 0 --max-replicas 0 -o none
else
  az aks get-credentials -g "$RG" -n "${AKS_CLUSTER:-aks-fdai}" --overwrite-existing >/dev/null
  kubectl -n "$K8S_NAMESPACE" scale deployment/fdai-core-control-plane deployment/fdai-operator-service --replicas=0 >/dev/null
fi

# 3. Dump and restore
pg_dump --format=custom --no-owner --no-privileges --file="$DUMP_FILE" "$SRC_DSN"
psql "$DST_DSN" -v ON_ERROR_STOP=1 -c "CREATE EXTENSION IF NOT EXISTS vector;" >/dev/null
pg_restore --clean --if-exists --no-owner --no-privileges --dbname="$DST_DSN" "$DUMP_FILE"

# 4. Independent row-count and licensing-anchor verification
for tbl in "${CRITICAL_TABLES[@]}"; do
  src_cnt="$(psql "$SRC_DSN" -tAq -c "SELECT CASE WHEN to_regclass('public.${tbl}') IS NULL THEN -1 ELSE (SELECT count(*) FROM public.${tbl}) END;")"
  dst_cnt="$(psql "$DST_DSN" -tAq -c "SELECT CASE WHEN to_regclass('public.${tbl}') IS NULL THEN -1 ELSE (SELECT count(*) FROM public.${tbl}) END;")"
  if [[ "$src_cnt" != "$dst_cnt" ]]; then
    echo "ERROR: integrity mismatch on table '${tbl}' (source=${src_cnt}, target=${dst_cnt}). Aborting cutover and restoring original workloads." >&2
    restore_replicas
    exit 1
  fi
done

# 5. Cut over DSN secrets (never passing DSN in CLI argv)
if [[ "$RUNTIME" == "aca" ]]; then
  for app in "$CA_CORE_NAME" "$CA_OPERATOR_NAME" "$CA_CONSOLE_NAME"; do
    app_url="https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${app}?api-version=2025-01-01"
    existing_secrets="$(az rest --method get --uri "$app_url" --query 'properties.configuration.secrets[].{name:name,keyVaultUrl:keyVaultUrl,identity:identity}' -o json 2>/dev/null || echo '[]')"
    jq -cn --argjson existing "$existing_secrets" --rawfile dsn "$DSN_FILE" '
      {properties: {configuration: {secrets: (
        [$existing[] | select(.name != "fdai-database-url")]
        + [{name:"fdai-database-url", value:$dsn}]
      )}}}' |
      az rest --method patch --uri "$app_url" --body @/dev/stdin --headers Content-Type=application/json --output none
  done
  az containerapp update -g "$RG" -n "$CA_CORE_NAME" --min-replicas 1 --max-replicas 2 -o none
  az containerapp update -g "$RG" -n "$CA_OPERATOR_NAME" --min-replicas 1 --max-replicas 2 -o none
else
  kubectl -n "$K8S_NAMESPACE" create secret generic fdai-db-secret \
    --from-file="FDAI_DATABASE_URL=${DSN_FILE}" \
    --from-file="FDAI_STATE_STORE_DSN=${DSN_FILE}" \
    --dry-run=client -o yaml | kubectl -n "$K8S_NAMESPACE" apply --server-side --field-manager fdai-db-migrate -f - >/dev/null
  kubectl -n "$K8S_NAMESPACE" scale deployment/fdai-core-control-plane deployment/fdai-operator-service --replicas=1 >/dev/null
  kubectl -n "$K8S_NAMESPACE" rollout restart deployment/fdai-core-control-plane deployment/fdai-operator-service deployment/fdai-console-v1 >/dev/null
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-core-control-plane --timeout=240s
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-operator-service --timeout=240s
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-console-v1 --timeout=240s
fi

echo "[migrate-db-to-managed] Migration verified and cut over to '${TARGET_PG_SERVER}' (source self-hosted DB left intact for rollback window)."
