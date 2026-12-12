#!/usr/bin/env bash
# Generic, customer-agnostic Azure deployment script for the Pure-Rust FDAI Management Console
# 3-service stack (fdai-console-v4 + fdai-operator-service + fdai-core-control-plane).
# Zero-Python implementation (Bash + Azure CLI + jq + openssl + sha1sum/sha256sum + awk).
#
# Supports a 2x2 same-region deployment matrix (compute and database are ALWAYS co-located):
#   --runtime  aca | aks                    (default: aca; aliases: container-apps -> aca)
#   --database managed | self-hosted        (default: managed; aliases: postgres-flex -> managed,
#                                            postgres-aks / postgres-aca -> self-hosted)
#
# Usage:
#   scripts/deployment/azure/deploy-console-azure.sh \
#     [--runtime aca|aks] \
#     [--database managed|self-hosted] \
#     [--resource-group <rg-name>] \
#     [--region <azure-region>] \
#     [--acr-name <acr-name>] \
#     [--image-tag <tag>] \
#     [--skip-build] \
#     [--pg-server <existing-pg-name> --pg-rg <rg>] \
#     [--no-allow-azure-services] \
#     [--storage-account <sa> --storage-share <share>] \
#     [--aks-cluster <name> --aks-node-count <n> --aks-vm-size <sku> --aks-service-type ClusterIP|LoadBalancer --k8s-namespace <ns>] \
#     [--custom-domain <fqdn> --dns-rg <rg> --dns-zone <zone>] \
#     [--dry-run]

set -euo pipefail
set +x
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
RUNTIME="aca"
DATABASE_MODE="managed"
RG=""
REGION=""
ACR_NAME=""
CUSTOM_DOMAIN=""
DNS_RG=""
DNS_ZONE=""
EXISTING_PG_SERVER=""
EXISTING_PG_RG=""
ALLOW_AZURE_SERVICES_FIREWALL=1
STORAGE_ACCOUNT=""
STORAGE_SHARE=""
AKS_CLUSTER=""
AKS_NODE_COUNT="2"
AKS_VM_SIZE=""
AKS_SERVICE_TYPE="ClusterIP"
K8S_NAMESPACE="fdai"
IMAGE_TAG="latest"
EDITION="lite-observe-alert"
DEFAULT_LANG="en"
STENCIL_PROFILE=""
SKIP_BUILD=0
DRY_RUN=0

WORK=""
TEMP_FILES=()
TEMP_FW_PG_RG=""
TEMP_FW_PG_SERVER=""

cleanup_resources() {
  if [[ -n "$TEMP_FW_PG_RG" && -n "$TEMP_FW_PG_SERVER" ]]; then
    az postgres flexible-server firewall-rule delete \
      -g "$TEMP_FW_PG_RG" -s "$TEMP_FW_PG_SERVER" -n temp-migrate --yes >/dev/null 2>&1 || true
  fi
  for tf in "${TEMP_FILES[@]}"; do
    [[ -n "$tf" && -e "$tf" ]] && rm -rf "$tf"
  done
  if [[ -n "$WORK" && -d "$WORK" ]]; then
    rm -rf "$WORK"
  fi
}
trap cleanup_resources EXIT

validate_safe_slug() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,89}$ ]]; then
    echo "ERROR: invalid ${label} '${val}' (allowed: [A-Za-z0-9._-], 1..90 chars)" >&2
    exit 2
  fi
}

validate_azure_region() {
  local val="$1"
  if [[ ! "$val" =~ ^[a-z0-9]{3,40}$ ]]; then
    echo "ERROR: invalid --region '${val}' (expected lowercase Azure region slug)" >&2
    exit 2
  fi
}

validate_positive_int() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[1-9][0-9]*$ ]]; then
    echo "ERROR: invalid ${label} '${val}' (expected positive integer)" >&2
    exit 2
  fi
}

validate_k8s_namespace() {
  local val="$1"
  if [[ ! "$val" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]]; then
    echo "ERROR: invalid --k8s-namespace '${val}' (expected DNS-1123 lowercase label)" >&2
    exit 2
  fi
}

# Pure-shell RFC 4122 UUIDv5 (DNS namespace 6ba7b810-9dad-11d1-80b4-00c04fd430c8)
uuid5_dns() {
  local name="$1"
  local ns_bin
  ns_bin="$(printf '\x6b\xa7\xb8\x10\x9d\xad\x11\xd1\x80\xb4\x00\xc0\x4f\xd4\x30\xc8')"
  local h
  h="$( (printf '%s' "$ns_bin"; printf '%s' "$name") | sha1sum | awk '{print $1}' )"
  local time_low="${h:0:8}"
  local time_mid="${h:8:4}"
  local time_hi="5${h:13:3}"
  local clk_hi_hex=$(( (0x${h:16:2} & 0x3f) | 0x80 ))
  local clk_hi
  clk_hi="$(printf '%02x' "$clk_hi_hex")"
  local clk_low="${h:18:2}"
  local node="${h:20:12}"
  printf '%s-%s-%s-%s%s-%s\n' "$time_low" "$time_mid" "$time_hi" "$clk_hi" "$clk_low" "$node"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --runtime|-r) RUNTIME="$2"; shift 2 ;;
    --database|--db-mode|-d) DATABASE_MODE="$2"; shift 2 ;;
    --resource-group|-g) RG="$2"; shift 2 ;;
    --region|-l) REGION="$2"; shift 2 ;;
    --acr-name) ACR_NAME="$2"; shift 2 ;;
    --custom-domain) CUSTOM_DOMAIN="$2"; shift 2 ;;
    --dns-rg) DNS_RG="$2"; shift 2 ;;
    --dns-zone) DNS_ZONE="$2"; shift 2 ;;
    --pg-server) EXISTING_PG_SERVER="$2"; shift 2 ;;
    --pg-rg) EXISTING_PG_RG="$2"; shift 2 ;;
    --no-allow-azure-services) ALLOW_AZURE_SERVICES_FIREWALL=0; shift ;;
    --storage-account) STORAGE_ACCOUNT="$2"; shift 2 ;;
    --storage-share) STORAGE_SHARE="$2"; shift 2 ;;
    --aks-cluster) AKS_CLUSTER="$2"; shift 2 ;;
    --aks-node-count) AKS_NODE_COUNT="$2"; shift 2 ;;
    --aks-vm-size) AKS_VM_SIZE="$2"; shift 2 ;;
    --aks-service-type) AKS_SERVICE_TYPE="$2"; shift 2 ;;
    --k8s-namespace) K8S_NAMESPACE="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; shift 2 ;;
    --edition) EDITION="$2"; shift 2 ;;
    --default-lang) DEFAULT_LANG="$2"; shift 2 ;;
    --stencil-profile) STENCIL_PROFILE="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      sed -n '2,28p' "$0"
      exit 0
      ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

case "$RUNTIME" in
  aca|container-apps) RUNTIME="aca" ;;
  aks) RUNTIME="aks" ;;
  *)
    echo "ERROR: --runtime must be 'aca' (or 'container-apps') or 'aks', got '${RUNTIME}'" >&2
    exit 2
    ;;
esac

case "$DATABASE_MODE" in
  managed|postgres-flex) DATABASE_MODE="managed" ;;
  self-hosted|postgres-aks|postgres-aca) DATABASE_MODE="self-hosted" ;;
  *)
    echo "ERROR: --database must be 'managed' (or 'postgres-flex') or 'self-hosted' (or 'postgres-aks'/'postgres-aca'), got '${DATABASE_MODE}'" >&2
    exit 2
    ;;
esac

case "$AKS_SERVICE_TYPE" in
  ClusterIP|LoadBalancer) ;;
  *)
    echo "ERROR: --aks-service-type must be 'ClusterIP' (default) or 'LoadBalancer', got '${AKS_SERVICE_TYPE}'" >&2
    exit 2
    ;;
esac

if [[ "$DATABASE_MODE" == "self-hosted" && -n "$EXISTING_PG_SERVER" ]]; then
  echo "ERROR: --pg-server can only be used with --database managed" >&2
  exit 2
fi

[[ -n "$REGION" ]] && validate_azure_region "$REGION"
[[ -n "$RG" ]] && validate_safe_slug "--resource-group" "$RG"
[[ -n "$ACR_NAME" ]] && validate_safe_slug "--acr-name" "$ACR_NAME"
[[ -n "$CUSTOM_DOMAIN" ]] && validate_safe_slug "--custom-domain" "$CUSTOM_DOMAIN"
[[ -n "$DNS_RG" ]] && validate_safe_slug "--dns-rg" "$DNS_RG"
[[ -n "$DNS_ZONE" ]] && validate_safe_slug "--dns-zone" "$DNS_ZONE"
[[ -n "$EXISTING_PG_SERVER" ]] && validate_safe_slug "--pg-server" "$EXISTING_PG_SERVER"
[[ -n "$EXISTING_PG_RG" ]] && validate_safe_slug "--pg-rg" "$EXISTING_PG_RG"
[[ -n "$AKS_CLUSTER" ]] && validate_safe_slug "--aks-cluster" "$AKS_CLUSTER"
[[ -n "$AKS_VM_SIZE" ]] && validate_safe_slug "--aks-vm-size" "$AKS_VM_SIZE"
validate_positive_int "--aks-node-count" "$AKS_NODE_COUNT"
validate_k8s_namespace "$K8S_NAMESPACE"
validate_safe_slug "--image-tag" "$IMAGE_TAG"
validate_safe_slug "--edition" "$EDITION"
case "$DEFAULT_LANG" in
  en|ko) ;;
  *)
    echo "ERROR: --default-lang must be 'en' or 'ko', got '${DEFAULT_LANG}'" >&2
    exit 2
    ;;
esac
if [[ -n "$STENCIL_PROFILE" ]]; then
  if [[ -L "$STENCIL_PROFILE" || ! -f "$STENCIL_PROFILE" ]]; then
    echo "ERROR: --stencil-profile must be a regular file: '${STENCIL_PROFILE}'" >&2
    exit 2
  fi
fi

# Resolve edition / stencil profile against SSOT config/console-menu-catalog.json
STENCIL_ID_RESOLVED="$EDITION"
STENCIL_ENABLED_PANELS_CSV=""
STENCIL_PANEL_COUNT="68"
STENCIL_INCLUDES_COST=0
STENCIL_INCLUDES_EXECUTOR=0
CATALOG_JSON="$ROOT/config/console-menu-catalog.json"

if command -v jq >/dev/null 2>&1 && [[ -f "$CATALOG_JSON" ]]; then
  if [[ -n "$STENCIL_PROFILE" ]]; then
    STENCIL_ID_RESOLVED="$(jq -r '(.profile.stencil.stencil_id // .profile.stencil_id // .stencil.stencil_id // .stencil_id // empty)' "$STENCIL_PROFILE")"
    STENCIL_ENABLED_PANELS_CSV="$(jq -r '(.profile.stencil.enabled_panel_ids // .profile.enabled_panel_ids // .stencil.enabled_panel_ids // .enabled_panel_ids // []) | unique | join(",")' "$STENCIL_PROFILE")"
    if [[ -z "$STENCIL_ID_RESOLVED" || -z "$STENCIL_ENABLED_PANELS_CSV" ]]; then
      echo "ERROR: --stencil-profile '${STENCIL_PROFILE}' missing stencil_id or enabled_panel_ids" >&2
      exit 2
    fi
  else
    case "${EDITION,,}" in
      lite|lite-observe-alert)
        STENCIL_ID_RESOLVED="lite-observe-alert"
        STENCIL_ENABLED_PANELS_CSV="$(jq -r '[.panels[] | select(.edition_tier=="lite") | .id] | sort | join(",")' "$CATALOG_JSON")"
        ;;
      standard|standard-sre)
        STENCIL_ID_RESOLVED="standard-sre"
        STENCIL_ENABLED_PANELS_CSV="$(jq -r '[.panels[] | select(.edition_tier=="lite" or .edition_tier=="standard") | .id] | sort | join(",")' "$CATALOG_JSON")"
        ;;
      enterprise|full|full-enterprise)
        STENCIL_ID_RESOLVED="full-enterprise"
        STENCIL_ENABLED_PANELS_CSV="$(jq -r '[.panels[].id] | sort | join(",")' "$CATALOG_JSON")"
        ;;
      sre|sre-agent|role-sre-agent|change|change-management|role-change-management|security|security-watch|role-security-watch|finops|finops-cost|cost|role-finops-cost)
        case "${EDITION,,}" in
          sre|sre-agent|role-sre-agent) STENCIL_ID_RESOLVED="role-sre-agent" ;;
          change|change-management|role-change-management) STENCIL_ID_RESOLVED="role-change-management" ;;
          security|security-watch|role-security-watch) STENCIL_ID_RESOLVED="role-security-watch" ;;
          finops|finops-cost|cost|role-finops-cost) STENCIL_ID_RESOLVED="role-finops-cost" ;;
        esac
        STENCIL_ENABLED_PANELS_CSV="$(jq -r --arg id "$STENCIL_ID_RESOLVED" '(.edition_templates[] | select(.id==$id) | .panels) | unique | sort | join(",")' "$CATALOG_JSON")"
        ;;
      *)
        echo "ERROR: unsupported --edition '${EDITION}' (use lite-observe-alert|standard-sre|full-enterprise|role-sre-agent|role-change-management|role-security-watch|role-finops-cost or pass --stencil-profile)" >&2
        exit 2
        ;;
    esac
  fi
  STENCIL_PANEL_COUNT="$(awk -F',' '{print NF}' <<< "$STENCIL_ENABLED_PANELS_CSV")"
  [[ ",${STENCIL_ENABLED_PANELS_CSV}," == *",cost-governance,"* ]] && STENCIL_INCLUDES_COST=1
  [[ ",${STENCIL_ENABLED_PANELS_CSV}," == *",hil-queue,"* ]] && STENCIL_INCLUDES_EXECUTOR=1
fi

SCRIPT_T0="$(date +%s%3N)"
log_stage_timing() {
  local stage="$1" start_ms="$2"
  local now_ms elapsed_ms
  now_ms="$(date +%s%3N)"
  elapsed_ms=$((now_ms - start_ms))
  echo "[deploy-console-azure][timing] stage=${stage} elapsed_ms=${elapsed_ms} total_ms=$((now_ms - SCRIPT_T0))"
}

if [[ "$RUNTIME" == "aks" ]]; then
  DB_PROFILE_LABEL="$( [[ "$DATABASE_MODE" == "managed" ]] && echo "postgres-flex" || echo "postgres-aks" )"
else
  DB_PROFILE_LABEL="$( [[ "$DATABASE_MODE" == "managed" ]] && echo "postgres-flex" || echo "postgres-aca" )"
fi

if [[ "$DRY_RUN" == "1" ]]; then
  REGION_DISPLAY="${REGION:-auto-same-region}"
  RG_DISPLAY="${RG:-rg-fdai-${RUNTIME}-${REGION_DISPLAY}}"
  echo "[deploy-console-azure] DRY-RUN plan (no Azure changes applied):"
  echo "  runtime          : ${RUNTIME} (same-region co-located)"
  echo "  database_mode    : ${DATABASE_MODE} (${DB_PROFILE_LABEL})"
  echo "  region           : ${REGION_DISPLAY}"
  echo "  resource_group   : ${RG_DISPLAY}"
  echo "  image_tag        : ${IMAGE_TAG} (skip_build=${SKIP_BUILD})"
  echo "  edition          : ${STENCIL_ID_RESOLVED} (panels=${STENCIL_PANEL_COUNT}, default_lang=${DEFAULT_LANG}, cost_rbac=${STENCIL_INCLUDES_COST}, executor=${STENCIL_INCLUDES_EXECUTOR})"
  [[ -n "$STENCIL_PROFILE" ]] && echo "  stencil_profile  : ${STENCIL_PROFILE}"
  if [[ "$RUNTIME" == "aca" ]]; then
    echo "  compute_topology : ACA Environment + ca-fdai-core (internal:8014) + ca-fdai-operator (internal:8010) + ca-fdai-console-v4 (external:5290 + Easy Auth v2)"
    if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
      echo "  database_target  : ACA internal TCP app ca-fdai-postgres:5432 (pinned pgvector:pg16@sha256; mount=${STORAGE_ACCOUNT:-ephemeral-dev})"
    else
      echo "  database_target  : Co-located Azure PostgreSQL Flexible Server (PG 16, SSL required, allow_azure_services=${ALLOW_AZURE_SERVICES_FIREWALL})"
    fi
  else
    echo "  compute_topology : AKS cluster (${AKS_CLUSTER:-aks-fdai-console}) namespace=${K8S_NAMESPACE} service_type=${AKS_SERVICE_TYPE} + split secrets (fdai-db-secret / fdai-easy-auth-secret)"
    if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
      echo "  database_target  : AKS StatefulSet deploy_rs/k8s-postgres-statefulset.yaml (pinned pgvector:pg16@sha256, 32Gi managed-csi-premium PVC, NetworkPolicy, ClusterIP fdai-postgres:5432)"
    else
      echo "  database_target  : Co-located Azure PostgreSQL Flexible Server (PG 16, SSL required, allow_azure_services=${ALLOW_AZURE_SERVICES_FIREWALL})"
    fi
  fi
  exit 0
fi

for req_bin in az jq openssl sha1sum sha256sum awk; do
  if ! command -v "$req_bin" >/dev/null 2>&1; then
    echo "ERROR: required tool '${req_bin}' not found on PATH" >&2
    exit 1
  fi
done

SUB_ID="$(az account show --query id -o tsv)"
TENANT_ID="$(az account show --query tenantId -o tsv)"
DEPLOYER_OID="$(az ad signed-in-user show --query id -o tsv)"
SUB_HASH="$(printf '%s' "$SUB_ID" | sha256sum | cut -c1-6)"

# 1. Select region (co-located compute + database)
if [[ -z "$REGION" ]]; then
  if [[ "$DATABASE_MODE" == "managed" ]]; then
    for candidate in koreacentral eastasia southeastasia westus3 westus2 eastus eastus2 northeurope westeurope; do
      cnt="$(az rest --method get \
        --url "https://management.azure.com/subscriptions/${SUB_ID}/providers/Microsoft.DBforPostgreSQL/locations/${candidate}/capabilities?api-version=2023-06-01-preview" \
        --query "length(value[0].supportedServerEditions[].supportedServerSkus[?status=='Available' || status=='Visible'][])" \
        -o tsv 2>/dev/null || echo 0)"
      if [[ "${cnt:-0}" -gt 0 ]]; then
        REGION="$candidate"
        break
      fi
    done
    REGION="${REGION:-westus3}"
  else
    REGION="koreacentral"
  fi
fi

RG="${RG:-rg-fdai-${RUNTIME}-${REGION}-${SUB_HASH}}"
ACR_NAME="${ACR_NAME:-crfdaiconsole${SUB_HASH}}"
ENV_NAME="cae-fdai-console-${REGION}"
AKS_CLUSTER="${AKS_CLUSTER:-aks-fdai-console-${REGION}-${SUB_HASH}}"
UAMI_CONSOLE="id-fdai-console-${REGION}"
UAMI_CORE="id-fdai-core-observer-${REGION}"
PG_SERVER="${EXISTING_PG_SERVER:-psql-fdai-console-${SUB_HASH}}"
PG_RG="${EXISTING_PG_RG:-$RG}"
PG_USER="fdaiadmin"
PG_DB="fdai"

echo "[deploy-console-azure] subscription=${SUB_ID} runtime=${RUNTIME} database=${DATABASE_MODE}(${DB_PROFILE_LABEL}) region=${REGION} rg=${RG} acr=${ACR_NAME}"

PROVIDERS=(Microsoft.ContainerRegistry Microsoft.ManagedIdentity Microsoft.OperationalInsights)
if [[ "$RUNTIME" == "aca" ]]; then
  PROVIDERS+=(Microsoft.App)
else
  PROVIDERS+=(Microsoft.ContainerService Microsoft.Network)
fi
if [[ "$DATABASE_MODE" == "managed" ]]; then
  PROVIDERS+=(Microsoft.DBforPostgreSQL)
fi
for p in "${PROVIDERS[@]}"; do
  az provider register -n "$p" --wait >/dev/null 2>&1 || true
done

az group create -n "$RG" -l "$REGION" -o none

# 2. ACR (create if absent in subscription)
ACR_RG="$(az acr list --query "[?name=='${ACR_NAME}'].resourceGroup | [0]" -o tsv 2>/dev/null || true)"
if [[ -z "$ACR_RG" ]]; then
  az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku Basic --admin-enabled false -o none
  ACR_RG="$RG"
fi
ACR_ID="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query id -o tsv)"
ACR_LOGIN="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query loginServer -o tsv)"

# 3. Build and push full-bundle distroless images (edition stencil baked at build time + parallel docker build/push)
if [[ "$SKIP_BUILD" != "1" ]]; then
  T_BUILD="$(date +%s%3N)"
  echo "[deploy-console-azure] Building Pure-Rust release binaries (stencil=${STENCIL_ID_RESOLVED}, panels=${STENCIL_PANEL_COUNT})..."
  FDAI_STENCIL_ID="$STENCIL_ID_RESOLVED" \
  FDAI_STENCIL_ENABLED_PANELS="$STENCIL_ENABLED_PANELS_CSV" \
  FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1 \
  cargo build --manifest-path "$ROOT/Cargo.toml" --release --locked \
    -p fdai-console-v4 --bin fdai-console-v4 \
    -p fdai-operator-service --bin fdai-operator-service \
    -p fdai-core-control-plane --bin fdai-core-control-plane
  log_stage_timing "cargo_release_build" "$T_BUILD"

  T_IMG="$(date +%s%3N)"
  WORK="$(mktemp -d /tmp/fdai-console-stack-XXXXXX)"
  mkdir -p "$WORK/console_rs" "$WORK/tools/architecture-diagrams/assets" "$WORK/docs"
  cp "$ROOT/target/release/fdai-console-v4" "$WORK/fdai-console-v4"
  cp "$ROOT/target/release/fdai-operator-service" "$WORK/fdai-operator-service"
  cp "$ROOT/target/release/fdai-core-control-plane" "$WORK/fdai-core-control-plane"
  cp -a "$ROOT/console_rs/assets" "$WORK/console_rs/assets"
  cp -a "$ROOT/tools/architecture-diagrams/assets/azure" "$WORK/tools/architecture-diagrams/assets/azure"
  cp -a "$ROOT/rule-catalog" "$WORK/rule-catalog"
  cp -a "$ROOT/config" "$WORK/config"
  cp -a "$ROOT/policies" "$WORK/policies"
  cp -a "$ROOT/docs/roadmap" "$WORK/docs/roadmap"

  cat > "$WORK/Dockerfile.stack" <<'DOCKER_EOF'
FROM gcr.io/distroless/cc-debian12:nonroot AS base
WORKDIR /app
COPY rule-catalog /app/rule-catalog
COPY config /app/config
COPY policies /app/policies
COPY docs/roadmap /app/docs/roadmap
ENV FDAI_REPO_ROOT=/app
USER nonroot:nonroot

FROM base AS console
COPY fdai-console-v4 /app/fdai-console-v4
COPY console_rs/assets /app/console_rs/assets
COPY tools/architecture-diagrams/assets/azure /app/tools/architecture-diagrams/assets/azure
ENV FDAI_CONSOLE_V4_HOST=0.0.0.0
ENV FDAI_CONSOLE_V4_PORT=5290
EXPOSE 5290
ENTRYPOINT ["/app/fdai-console-v4", "--host", "0.0.0.0", "--port", "5290"]

FROM base AS operator
COPY fdai-operator-service /app/fdai-operator-service
ENV FDAI_OPERATOR_SERVICE_HOST=0.0.0.0
ENV HOST=0.0.0.0
ENV FDAI_OPERATOR_SERVICE_PORT=8010
EXPOSE 8010
ENTRYPOINT ["/app/fdai-operator-service", "--host", "0.0.0.0", "--port", "8010"]

FROM base AS core
COPY fdai-core-control-plane /app/fdai-core-control-plane
ENV FDAI_CORE_CONTROL_PLANE_HOST=0.0.0.0
ENV HOST=0.0.0.0
ENV FDAI_CORE_CONTROL_PLANE_PORT=8014
EXPOSE 8014
ENTRYPOINT ["/app/fdai-core-control-plane", "--host", "0.0.0.0", "--port", "8014"]
DOCKER_EOF

  az acr login -n "$ACR_NAME" >/dev/null
  (
    docker build -f "$WORK/Dockerfile.stack" --target console -t "${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}" "$WORK" \
      && docker push "${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}"
  ) &
  PID_B1=$!
  (
    docker build -f "$WORK/Dockerfile.stack" --target operator -t "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}" "$WORK" \
      && docker push "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}"
  ) &
  PID_B2=$!
  (
    docker build -f "$WORK/Dockerfile.stack" --target core -t "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "$WORK" \
      && docker push "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
  ) &
  PID_B3=$!
  wait "$PID_B1" "$PID_B2" "$PID_B3"
  log_stage_timing "docker_parallel_build_push" "$T_IMG"
fi

# 4. Managed Identities (strict role separation: console/operator = AcrPull (+ OpenAI User); core = AcrPull + Reader)
UAMI_CONSOLE_ID="$(az identity create -g "$RG" -n "$UAMI_CONSOLE" -l "$REGION" --query id -o tsv)"
UAMI_CONSOLE_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query principalId -o tsv)"
UAMI_CONSOLE_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query clientId -o tsv)"
UAMI_CORE_ID="$(az identity create -g "$RG" -n "$UAMI_CORE" -l "$REGION" --query id -o tsv)"
UAMI_CORE_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_CORE" --query principalId -o tsv)"
UAMI_CORE_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_CORE" --query clientId -o tsv)"

az role assignment create --assignee-object-id "$UAMI_CONSOLE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
az role assignment create --assignee-object-id "$UAMI_CORE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
az role assignment create --assignee-object-id "$UAMI_CORE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role Reader --scope "/subscriptions/${SUB_ID}" -o none 2>/dev/null || true
if [[ "$STENCIL_INCLUDES_COST" == "1" ]]; then
  az role assignment create --assignee-object-id "$UAMI_CORE_PRINCIPAL" --assignee-principal-type ServicePrincipal --role "Cost Management Reader" --scope "/subscriptions/${SUB_ID}" -o none 2>/dev/null || true
fi

# 4b. Auto-discover existing Azure OpenAI / AI Services account in this subscription for keyless chat narration
OAI_ENDPOINT="${AZURE_OPENAI_ENDPOINT:-}"
OAI_DEPLOYMENT="${AZURE_OPENAI_DEPLOYMENT_NAME:-}"
OAI_API_VERSION="${AZURE_OPENAI_API_VERSION:-2024-10-21}"
if [[ -z "$OAI_ENDPOINT" ]]; then
  OAI_ROW="$(az cognitiveservices account list \
    --query "[?kind=='OpenAI' || kind=='AIServices'] | [0].[resourceGroup, name, id, properties.endpoint]" \
    -o tsv 2>/dev/null || true)"
  if [[ -n "$OAI_ROW" ]]; then
    OAI_RG="$(echo "$OAI_ROW" | awk 'NR==1{print $1}')"
    OAI_NAME="$(echo "$OAI_ROW" | awk 'NR==1{print $2}')"
    OAI_ID="$(echo "$OAI_ROW" | awk 'NR==1{print $3}')"
    OAI_ENDPOINT="$(echo "$OAI_ROW" | awk 'NR==1{print $4}' | sed 's|/$||')"
    if [[ -n "$OAI_ID" ]]; then
      az role assignment create \
        --assignee-object-id "$UAMI_CONSOLE_PRINCIPAL" \
        --assignee-principal-type ServicePrincipal \
        --role "Cognitive Services OpenAI User" \
        --scope "$OAI_ID" -o none 2>/dev/null || true
    fi
    if [[ -z "$OAI_DEPLOYMENT" && -n "$OAI_RG" && -n "$OAI_NAME" ]]; then
      OAI_DEPLOYMENT="$(az cognitiveservices account deployment list -g "$OAI_RG" -n "$OAI_NAME" \
        --query "[?!contains(properties.model.name,'embedding')].name | [0]" -o tsv 2>/dev/null || true)"
    fi
  fi
fi

# Helper: emit ordered migration SQL stream using pure Bash + jq
list_migration_files() {
  local mdir="$ROOT/migrations"
  {
    jq -r '.files[]' "$mdir/0000_execution_order.json"
    find "$mdir" -maxdepth 1 -type f -name '000[2-9]_*.sql' -printf '%f\n' | sort
  } | awk '!seen[$0]++'
}

build_migration_sql() {
  local mdir="$ROOT/migrations"
  printf 'CREATE EXTENSION IF NOT EXISTS pgcrypto;\nCREATE EXTENSION IF NOT EXISTS "uuid-ossp";\n'
  local rel
  while IFS= read -r rel; do
    if [[ -f "$mdir/$rel" ]]; then
      printf '\n-- %s\n' "$rel"
      cat "$mdir/$rel"
      printf '\n'
    fi
  done < <(list_migration_files)
}

# 5. Provision Managed PostgreSQL Flexible Server when --database managed
FDAI_DB_DSN=""
if [[ "$DATABASE_MODE" == "managed" ]]; then
  PG_HOST="${PG_SERVER}.postgres.database.azure.com"
  if [[ -z "$EXISTING_PG_SERVER" ]]; then
    PG_PW="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)"
    for spec in "Burstable|Standard_B1ms" "GeneralPurpose|Standard_D2ds_v5" "GeneralPurpose|Standard_D2ads_v5"; do
      TIER="${spec%%|*}"
      SKU="${spec#*|}"
      if az postgres flexible-server create -g "$PG_RG" -n "$PG_SERVER" -l "$REGION" \
        --admin-user "$PG_USER" --admin-password "$PG_PW" \
        --sku-name "$SKU" --tier "$TIER" --version 16 --storage-size 32 \
        --public-access 0.0.0.0 --yes -o none 2>/dev/null; then
        break
      fi
    done
    az postgres flexible-server db create -g "$PG_RG" -s "$PG_SERVER" -n "$PG_DB" -o none 2>/dev/null || true
    if [[ "$ALLOW_AZURE_SERVICES_FIREWALL" == "1" ]]; then
      echo "[deploy-console-azure] NOTE: Enabling AllowAzureServices firewall rule (pass --no-allow-azure-services when using Private Endpoints)."
      az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n AllowAzureServices --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none 2>/dev/null || true
    fi

    MY_IP="$(curl --proto '=https' --tlsv1.2 -fsS -m 10 https://api.ipify.org)"
    az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n temp-migrate --start-ip-address "$MY_IP" --end-ip-address "$MY_IP" -o none
    TEMP_FW_PG_RG="$PG_RG"
    TEMP_FW_PG_SERVER="$PG_SERVER"

    PG_MIGRATE_LOG="$(mktemp /tmp/.fdai-pg-migrate-XXXXXX.log)"
    TEMP_FILES+=("$PG_MIGRATE_LOG")
    set +e
    build_migration_sql | PGPASSWORD="$PG_PW" PGSSLMODE=require psql -h "$PG_HOST" -U "$PG_USER" -d "$PG_DB" -q -v ON_ERROR_STOP=0 >"$PG_MIGRATE_LOG" 2>&1
    PG_EXIT=$?
    set -e
    if [[ "$PG_EXIT" -ne 0 ]] || grep -qiE "FATAL:|could not connect|password authentication failed" "$PG_MIGRATE_LOG"; then
      echo "ERROR: PostgreSQL migration failed (exit=${PG_EXIT}); inspect redacted tail:" >&2
      tail -n 20 "$PG_MIGRATE_LOG" >&2
      exit 1
    fi
    echo "[deploy-console-azure] Managed PostgreSQL Flexible Server migrations verified (${PG_HOST})"
    FDAI_DB_DSN="postgresql://${PG_USER}:${PG_PW}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
    unset PG_PW
  else
    if [[ -z "${FDAI_DATABASE_URL:-}" ]]; then
      echo "ERROR: --pg-server requires FDAI_DATABASE_URL in environment" >&2
      exit 1
    fi
    FDAI_DB_DSN="$FDAI_DATABASE_URL"
  fi
fi

# 6. Shared Entra ID v2 App Registration (pure-shell RFC 4122 UUIDv5)
ASSERT_KEY="$(openssl rand -hex 32)"
ENTRA_APP_NAME="fdai-console-${RUNTIME}-${SUB_HASH}"
APP_ID="$(az ad app list --display-name "$ENTRA_APP_NAME" --query "[0].appId" -o tsv 2>/dev/null || true)"
if [[ -z "$APP_ID" ]]; then
  APP_ID="$(az ad app create --display-name "$ENTRA_APP_NAME" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv)"
fi
OBJ_ID="$(az ad app show --id "$APP_ID" --query id -o tsv)"
SCOPE_ID="$(uuid5_dns "${APP_ID}.access")"
ROLE_OWNER="$(uuid5_dns "${APP_ID}.role.Owner")"
ROLE_APPROVER="$(uuid5_dns "${APP_ID}.role.Approver")"
ROLE_CONTRIB="$(uuid5_dns "${APP_ID}.role.Contributor")"
ROLE_READER="$(uuid5_dns "${APP_ID}.role.Reader")"

patch_entra_app() {
  local redirects_json="$1"
  local entra_patch
  entra_patch="$(mktemp /tmp/.fdai-entra-XXXXXX.json)"
  TEMP_FILES+=("$entra_patch")
  cat > "$entra_patch" <<ENTRA_EOF
{
  "identifierUris": ["api://${APP_ID}"],
  "web": { "redirectUris": ${redirects_json} },
  "api": {
    "requestedAccessTokenVersion": 2,
    "oauth2PermissionScopes": [{
      "adminConsentDescription": "Access FDAI Operator API",
      "adminConsentDisplayName": "Access FDAI Operator API",
      "id": "${SCOPE_ID}",
      "isEnabled": true,
      "type": "User",
      "userConsentDescription": "Access FDAI Operator API",
      "userConsentDisplayName": "Access FDAI Operator API",
      "value": "access"
    }]
  },
  "appRoles": [
    {"allowedMemberTypes":["User"],"description":"FDAI Owner","displayName":"Owner","id":"${ROLE_OWNER}","isEnabled":true,"value":"Owner"},
    {"allowedMemberTypes":["User"],"description":"FDAI Approver","displayName":"Approver","id":"${ROLE_APPROVER}","isEnabled":true,"value":"Approver"},
    {"allowedMemberTypes":["User"],"description":"FDAI Contributor","displayName":"Contributor","id":"${ROLE_CONTRIB}","isEnabled":true,"value":"Contributor"},
    {"allowedMemberTypes":["User"],"description":"FDAI Reader","displayName":"Reader","id":"${ROLE_READER}","isEnabled":true,"value":"Reader"}
  ],
  "optionalClaims": {
    "idToken": [{"name": "idtyp", "essential": false}],
    "accessToken": [{"name": "idtyp", "essential": false}]
  }
}
ENTRA_EOF
  az rest --method PATCH --uri "https://graph.microsoft.com/v1.0/applications/${OBJ_ID}" \
    --headers "Content-Type=application/json" --body "@${entra_patch}" -o none
  rm -f "$entra_patch"

  local sp_id
  sp_id="$(az ad sp show --id "$APP_ID" --query id -o tsv 2>/dev/null || az ad sp create --id "$APP_ID" --query id -o tsv)"
  az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" \
    --headers "Content-Type=application/json" \
    --body "{\"principalId\":\"${DEPLOYER_OID}\",\"resourceId\":\"${sp_id}\",\"appRoleId\":\"${ROLE_OWNER}\"}" \
    -o none 2>/dev/null || true
}

# ==============================================================================
# PATH A: Azure Container Apps (ACA) same-region deployment
# ==============================================================================
if [[ "$RUNTIME" == "aca" ]]; then
  LLM_ENV_ARGS=("AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}" "FDAI_AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}")
  if [[ -n "$OAI_ENDPOINT" && -n "$OAI_DEPLOYMENT" ]]; then
    echo "[deploy-console-azure] Keyless Azure OpenAI bound: endpoint=${OAI_ENDPOINT} deployment=${OAI_DEPLOYMENT}"
    LLM_ENV_ARGS+=(
      "AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}"
      "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}"
      "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}"
      "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}"
      "LLM_MODE=azure"
    )
  fi

  if ! az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1; then
    az containerapp env create -g "$RG" -n "$ENV_NAME" -l "$REGION" -o none
  fi

  if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
    PG_PW="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)"
    STORAGE_MOUNTED=0
    echo "[deploy-console-azure] Deploying self-hosted PostgreSQL 16 (pgvector) inside ACA environment ${ENV_NAME}..."
    if [[ -n "$STORAGE_ACCOUNT" && -n "$STORAGE_SHARE" ]]; then
      SA_KEY="$(az storage account keys list -g "$RG" -n "$STORAGE_ACCOUNT" --query '[0].value' -o tsv 2>/dev/null || true)"
      if [[ -n "$SA_KEY" ]]; then
        az containerapp env storage set -g "$RG" -n "$ENV_NAME" \
          --storage-name pgdata --azure-file-account-name "$STORAGE_ACCOUNT" \
          --azure-file-account-key "$SA_KEY" --azure-file-share-name "$STORAGE_SHARE" \
          --access-mode ReadWrite -o none
        STORAGE_MOUNTED=1
        unset SA_KEY
      fi
    else
      echo "[deploy-console-azure] NOTE: ACA self-hosted PostgreSQL without --storage-account/--storage-share uses ephemeral storage (dev/test only; use --database managed or AKS StatefulSet PVC for durable production data)."
    fi

    az containerapp create -g "$RG" -n ca-fdai-postgres \
      --environment "$ENV_NAME" \
      --image "pgvector/pgvector:pg16@sha256:e6d8e5e37ceb25639628e11ca011b90ff6f2b7beb9c2698b2575f3b0038a4c30" \
      --ingress internal --transport tcp --target-port 5432 --exposed-port 5432 \
      --min-replicas 1 --max-replicas 1 --cpu 1.0 --memory 2.0Gi \
      --secrets "pg-password=${PG_PW}" \
      --env-vars \
        POSTGRES_USER="${PG_USER}" \
        POSTGRES_PASSWORD=secretref:pg-password \
        POSTGRES_DB="${PG_DB}" \
        PGDATA=/var/lib/postgresql/data/pgdata \
      -o none

    if [[ "$STORAGE_MOUNTED" == "1" ]]; then
      PG_YAML="$(mktemp /tmp/.fdai-aca-pg-XXXXXX.yaml)"
      PG_YAML_NEW="$(mktemp /tmp/.fdai-aca-pg-new-XXXXXX.yaml)"
      TEMP_FILES+=("$PG_YAML" "$PG_YAML_NEW")
      az containerapp show -g "$RG" -n ca-fdai-postgres -o yaml > "$PG_YAML"
      if ! grep -q "storageName: pgdata" "$PG_YAML"; then
        awk '
          !vol_done && /^      containers:$/ {
            print "      volumes:"
            print "      - name: pgdata-vol"
            print "        storageName: pgdata"
            print "        storageType: AzureFile"
            vol_done=1
          }
          !mnt_done && /^      - env:$/ {
            print "      - volumeMounts:"
            print "        - volumeName: pgdata-vol"
            print "          mountPath: /var/lib/postgresql/data"
            print "        env:"
            mnt_done=1
            next
          }
          { print }
        ' "$PG_YAML" > "$PG_YAML_NEW"
        az containerapp update -g "$RG" -n ca-fdai-postgres --yaml "$PG_YAML_NEW" -o none
      fi
    fi

    for _ in $(seq 1 30); do
      if az containerapp exec -g "$RG" -n ca-fdai-postgres --command "pg_isready -h 127.0.0.1 -p 5432 -U ${PG_USER} -d ${PG_DB}" >/dev/null 2>&1; then
        break
      fi
      sleep 3
    done

    echo "[deploy-console-azure] Applying repository SQL migrations to ca-fdai-postgres:5432 via stdin..."
    az containerapp exec -g "$RG" -n ca-fdai-postgres --command \
      "psql -U ${PG_USER} -d ${PG_DB} -q -v ON_ERROR_STOP=0" < <(build_migration_sql)
    echo "[deploy-console-azure] Self-hosted ACA PostgreSQL migrations applied (ca-fdai-postgres:5432)"

    FDAI_DB_DSN="postgresql://${PG_USER}:${PG_PW}@ca-fdai-postgres:5432/${PG_DB}?sslmode=disable"
    unset PG_PW
  fi

  az containerapp create -g "$RG" -n ca-fdai-core \
    --environment "$ENV_NAME" \
    --image "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" \
    --user-assigned "$UAMI_CORE_ID" \
    --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_CORE_ID" \
    --ingress internal --target-port 8014 --allow-insecure \
    --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.0Gi \
    --secrets "fdai-database-url=${FDAI_DB_DSN}" \
    --env-vars \
      FDAI_REPO_ROOT=/app \
      FDAI_CORE_CONTROL_PLANE_HOST=0.0.0.0 \
      HOST=0.0.0.0 \
      FDAI_CORE_CONTROL_PLANE_PORT=8014 \
      FDAI_DATABASE_URL=secretref:fdai-database-url \
      FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=1 \
      FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
      FDAI_AZURE_SUBSCRIPTION_IDS="${SUB_ID}" \
      AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
      FDAI_AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
      FDAI_MAINTAINERS="${DEPLOYER_OID}" \
      FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
      FDAI_API_AUDIENCE="api://${APP_ID}" \
    -o none

  az containerapp create -g "$RG" -n ca-fdai-operator \
    --environment "$ENV_NAME" \
    --image "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}" \
    --user-assigned "$UAMI_CONSOLE_ID" \
    --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_CONSOLE_ID" \
    --ingress internal --target-port 8010 --allow-insecure \
    --min-replicas 1 --max-replicas 2 --cpu 0.5 --memory 1.0Gi \
    --secrets "fdai-database-url=${FDAI_DB_DSN}" "easy-auth-assertion-key=${ASSERT_KEY}" \
    --env-vars \
      FDAI_REPO_ROOT=/app \
      FDAI_OPERATOR_SERVICE_HOST=0.0.0.0 \
      HOST=0.0.0.0 \
      FDAI_OPERATOR_SERVICE_PORT=8010 \
      FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
      FDAI_API_AUDIENCE="api://${APP_ID}" \
      FDAI_DATABASE_URL=secretref:fdai-database-url \
      FDAI_EASY_AUTH_ASSERTION_KEY=secretref:easy-auth-assertion-key \
      "${LLM_ENV_ARGS[@]}" \
    -o none

  CONSOLE_FQDN="$(az containerapp create -g "$RG" -n ca-fdai-console-v4 \
    --environment "$ENV_NAME" \
    --image "${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}" \
    --user-assigned "$UAMI_CONSOLE_ID" \
    --registry-server "$ACR_LOGIN" --registry-identity "$UAMI_CONSOLE_ID" \
    --ingress external --target-port 5290 \
    --min-replicas 1 --max-replicas 3 --cpu 0.5 --memory 1.0Gi \
    --secrets "fdai-database-url=${FDAI_DB_DSN}" "easy-auth-assertion-key=${ASSERT_KEY}" \
    --env-vars \
      FDAI_REPO_ROOT=/app \
      FDAI_OPERATOR_URL=http://ca-fdai-operator \
      FDAI_CORE_URL=http://ca-fdai-core \
      AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
      FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
      FDAI_CONSOLE_V4_TRUST_EASY_AUTH=1 \
      FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1 \
      FDAI_DEFAULT_LANG="${DEFAULT_LANG}" \
      FDAI_STENCIL_ID="${STENCIL_ID_RESOLVED}" \
      FDAI_STENCIL_ENABLED_PANELS="${STENCIL_ENABLED_PANELS_CSV}" \
      FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1 \
      FDAI_DATABASE_URL=secretref:fdai-database-url \
      FDAI_EASY_AUTH_ASSERTION_KEY=secretref:easy-auth-assertion-key \
      "${LLM_ENV_ARGS[@]}" \
    --query properties.configuration.ingress.fqdn -o tsv)"

  CORS_ORIGINS="https://${CONSOLE_FQDN}"
  REDIRECTS_JSON="[\"https://${CONSOLE_FQDN}/.auth/login/aad/callback\"]"
  if [[ -n "$CUSTOM_DOMAIN" ]]; then
    CORS_ORIGINS="https://${CUSTOM_DOMAIN},https://${CONSOLE_FQDN}"
    REDIRECTS_JSON="[\"https://${CUSTOM_DOMAIN}/.auth/login/aad/callback\",\"https://${CONSOLE_FQDN}/.auth/login/aad/callback\"]"
  fi

  az containerapp update -g "$RG" -n ca-fdai-console-v4 \
    --set-env-vars "FDAI_CONSOLE_V4_CORS_ORIGINS=${CORS_ORIGINS}" -o none

  patch_entra_app "$REDIRECTS_JSON"

  ENTRA_SECRET="$(az ad app credential reset --id "$APP_ID" --display-name "aca-easy-auth-${REGION}" --years 1 --query password -o tsv)"
  az containerapp secret set -g "$RG" -n ca-fdai-console-v4 --secrets "microsoft-provider-authentication-secret=${ENTRA_SECRET}" -o none
  unset ENTRA_SECRET ASSERT_KEY FDAI_DB_DSN

  AUTH_CFG="$(mktemp /tmp/.fdai-auth-XXXXXX.json)"
  TEMP_FILES+=("$AUTH_CFG")
  cat > "$AUTH_CFG" <<AUTH_EOF
{
  "properties": {
    "platform": { "enabled": true },
    "globalValidation": {
      "unauthenticatedClientAction": "RedirectToLoginPage",
      "redirectToProvider": "azureactivedirectory",
      "excludedPaths": ["/healthz", "/readyz"]
    },
    "identityProviders": {
      "azureActiveDirectory": {
        "enabled": true,
        "registration": {
          "openIdIssuer": "https://login.microsoftonline.com/${TENANT_ID}/v2.0",
          "clientId": "${APP_ID}",
          "clientSecretSettingName": "microsoft-provider-authentication-secret"
        },
        "login": { "loginParameters": ["scope=openid profile email offline_access api://${APP_ID}/access"] },
        "validation": {
          "allowedAudiences": ["${APP_ID}", "api://${APP_ID}"],
          "defaultAuthorizationPolicy": { "allowedApplications": ["${APP_ID}", "04b07795-8ddb-461a-bbee-02f9e1bf7b46"] }
        }
      }
    },
    "login": { "tokenStore": { "enabled": false }, "preserveUrlFragmentsForLogins": true }
  }
}
AUTH_EOF
  az rest --method PUT \
    --uri "https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/ca-fdai-console-v4/authConfigs/current?api-version=2025-01-01" \
    --headers "Content-Type=application/json" --body "@${AUTH_CFG}" -o none
  rm -f "$AUTH_CFG"

  if [[ -n "$CUSTOM_DOMAIN" && -n "$DNS_RG" && -n "$DNS_ZONE" ]]; then
    SUB_LABEL="${CUSTOM_DOMAIN%.${DNS_ZONE}}"
    VERIF_ID="$(az containerapp show -g "$RG" -n ca-fdai-console-v4 --query properties.customDomainVerificationId -o tsv)"
    az network dns record-set txt delete -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" --yes 2>/dev/null || true
    az network dns record-set txt add-record -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" -v "$VERIF_ID" --ttl 60 -o none
    az network dns record-set cname set-record -g "$DNS_RG" -z "$DNS_ZONE" -n "$SUB_LABEL" -c "$CONSOLE_FQDN" --ttl 60 -o none
    az containerapp hostname add -g "$RG" -n ca-fdai-console-v4 --hostname "$CUSTOM_DOMAIN" -o none
    az containerapp hostname bind -g "$RG" -n ca-fdai-console-v4 --hostname "$CUSTOM_DOMAIN" --environment "$ENV_NAME" --validation-method CNAME -o none
  fi

  echo "[deploy-console-azure] READY (ACA, db=${DATABASE_MODE}): https://${CUSTOM_DOMAIN:-$CONSOLE_FQDN} (default=https://${CONSOLE_FQDN}, region=${REGION})"
  exit 0
fi

# ==============================================================================
# PATH B: Azure Kubernetes Service (AKS) same-region deployment
# ==============================================================================
if ! command -v kubectl >/dev/null 2>&1; then
  echo "ERROR: kubectl is required for --runtime aks" >&2
  exit 1
fi

if ! az aks show -g "$RG" -n "$AKS_CLUSTER" >/dev/null 2>&1; then
  if [[ -z "$AKS_VM_SIZE" ]]; then
    for sku in Standard_D2ds_v5 Standard_D2ads_v5 Standard_D2s_v5 Standard_D2als_v7 Standard_B2ms; do
      avail="$(az vm list-skus -l "$REGION" --size "$sku" \
        --query "[?name=='${sku}' && length(restrictions)==\`0\`].name | [0]" -o tsv 2>/dev/null || true)"
      if [[ -n "$avail" ]]; then
        AKS_VM_SIZE="$avail"
        break
      fi
    done
    AKS_VM_SIZE="${AKS_VM_SIZE:-Standard_D2ds_v5}"
  fi
  echo "[deploy-console-azure] Creating AKS cluster ${AKS_CLUSTER} in ${REGION} (nodes=${AKS_NODE_COUNT}, vm=${AKS_VM_SIZE})..."
  az aks create -g "$RG" -n "$AKS_CLUSTER" -l "$REGION" \
    --node-count "$AKS_NODE_COUNT" \
    --node-vm-size "$AKS_VM_SIZE" \
    --enable-oidc-issuer \
    --enable-workload-identity \
    --network-plugin azure \
    --network-policy azure \
    --attach-acr "$ACR_ID" \
    --generate-ssh-keys \
    -o none
fi

az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --overwrite-existing >/dev/null
AKS_OIDC_ISSUER="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query oidcIssuerProfile.issuerUrl -o tsv)"

kubectl create namespace "$K8S_NAMESPACE" --dry-run=client -o yaml | kubectl apply -f - >/dev/null

az identity federated-credential create -g "$RG" --identity-name "$UAMI_CONSOLE" \
  --name "aks-${K8S_NAMESPACE}-console" \
  --issuer "$AKS_OIDC_ISSUER" \
  --subject "system:serviceaccount:${K8S_NAMESPACE}:fdai-console-sa" \
  --audience "api://AzureADTokenExchange" -o none 2>/dev/null || true

az identity federated-credential create -g "$RG" --identity-name "$UAMI_CORE" \
  --name "aks-${K8S_NAMESPACE}-core" \
  --issuer "$AKS_OIDC_ISSUER" \
  --subject "system:serviceaccount:${K8S_NAMESPACE}:fdai-core-sa" \
  --audience "api://AzureADTokenExchange" -o none 2>/dev/null || true

kubectl -n "$K8S_NAMESPACE" apply -f - <<SA_EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-console-sa
  annotations:
    azure.workload.identity/client-id: "${UAMI_CONSOLE_CLIENT_ID}"
---
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-core-sa
  annotations:
    azure.workload.identity/client-id: "${UAMI_CORE_CLIENT_ID}"
SA_EOF

if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
  PG_PW="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)"
  kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<PGSEC_EOF
apiVersion: v1
kind: Secret
metadata:
  name: fdai-postgres-auth
type: Opaque
stringData:
  POSTGRES_USER: "${PG_USER}"
  POSTGRES_PASSWORD: "${PG_PW}"
  POSTGRES_DB: "${PG_DB}"
PGSEC_EOF

  kubectl -n "$K8S_NAMESPACE" apply -f "$ROOT/deploy_rs/k8s-postgres-statefulset.yaml" >/dev/null
  echo "[deploy-console-azure] Waiting for AKS self-hosted PostgreSQL StatefulSet fdai-postgres-0..."
  kubectl -n "$K8S_NAMESPACE" rollout status statefulset/fdai-postgres --timeout=300s

  PG_MIGRATE_LOG="$(mktemp /tmp/.fdai-aks-pg-migrate-XXXXXX.log)"
  TEMP_FILES+=("$PG_MIGRATE_LOG")
  set +e
  build_migration_sql | kubectl -n "$K8S_NAMESPACE" exec -i fdai-postgres-0 -- \
    psql -U "$PG_USER" -d "$PG_DB" -q -v ON_ERROR_STOP=0 >"$PG_MIGRATE_LOG" 2>&1
  PG_EXIT=$?
  set -e
  if [[ "$PG_EXIT" -ne 0 ]] || grep -qiE "FATAL:|could not connect" "$PG_MIGRATE_LOG"; then
    echo "ERROR: AKS PostgreSQL migration failed (exit=${PG_EXIT})" >&2
    tail -n 20 "$PG_MIGRATE_LOG" >&2
    exit 1
  fi
  echo "[deploy-console-azure] AKS self-hosted PostgreSQL migrations verified (fdai-postgres:5432)"

  FDAI_DB_DSN="postgresql://${PG_USER}:${PG_PW}@fdai-postgres.${K8S_NAMESPACE}.svc.cluster.local:5432/${PG_DB}?sslmode=disable"
  unset PG_PW
fi

# Least-privilege split Secrets via stdin YAML:
# - fdai-db-secret: Core, Operator, Console
# - fdai-easy-auth-secret: Operator and Console ONLY (NEVER Core)
kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<RTSEC_EOF
apiVersion: v1
kind: Secret
metadata:
  name: fdai-db-secret
type: Opaque
stringData:
  FDAI_DATABASE_URL: "${FDAI_DB_DSN}"
---
apiVersion: v1
kind: Secret
metadata:
  name: fdai-easy-auth-secret
type: Opaque
stringData:
  FDAI_EASY_AUTH_ASSERTION_KEY: "${ASSERT_KEY}"
RTSEC_EOF
unset FDAI_DB_DSN ASSERT_KEY

kubectl -n "$K8S_NAMESPACE" apply -f "$ROOT/deploy_rs/k8s-core-deployment.yaml" >/dev/null
kubectl -n "$K8S_NAMESPACE" apply -f "$ROOT/deploy_rs/k8s-operator-deployment.yaml" >/dev/null
kubectl -n "$K8S_NAMESPACE" apply -f "$ROOT/deploy_rs/k8s-console-v4-deployment.yaml" >/dev/null

kubectl -n "$K8S_NAMESPACE" apply -f - <<SVC_EOF
apiVersion: v1
kind: Service
metadata:
  name: fdai-core-control-plane
spec:
  type: ClusterIP
  selector:
    app: fdai-core-control-plane
  ports:
    - port: 8014
      targetPort: 8014
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-operator-service
spec:
  type: ClusterIP
  selector:
    app: fdai-operator-service
  ports:
    - port: 8010
      targetPort: 8010
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-console-v4
spec:
  type: ${AKS_SERVICE_TYPE}
  selector:
    app: fdai-console-v4
  ports:
    - port: 80
      targetPort: 5290
SVC_EOF

kubectl -n "$K8S_NAMESPACE" set image deployment/fdai-core-control-plane \
  "core-control-plane=${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" >/dev/null
kubectl -n "$K8S_NAMESPACE" set image deployment/fdai-operator-service \
  "operator=${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}" >/dev/null
kubectl -n "$K8S_NAMESPACE" set image deployment/fdai-console-v4 \
  "console-v4=${ACR_LOGIN}/fdai-console-v4:${IMAGE_TAG}" >/dev/null

kubectl -n "$K8S_NAMESPACE" patch deployment/fdai-core-control-plane --type=merge -p \
  '{"spec":{"template":{"metadata":{"labels":{"azure.workload.identity/use":"true"}},"spec":{"serviceAccountName":"fdai-core-sa"}}}}' >/dev/null
kubectl -n "$K8S_NAMESPACE" patch deployment/fdai-operator-service --type=merge -p \
  '{"spec":{"template":{"metadata":{"labels":{"azure.workload.identity/use":"true"}},"spec":{"serviceAccountName":"fdai-console-sa"}}}}' >/dev/null
kubectl -n "$K8S_NAMESPACE" patch deployment/fdai-console-v4 --type=merge -p \
  '{"spec":{"template":{"metadata":{"labels":{"azure.workload.identity/use":"true"}},"spec":{"serviceAccountName":"fdai-console-sa"}}}}' >/dev/null

kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-core-control-plane \
  --from=secret/fdai-db-secret \
  FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_IDS="${SUB_ID}" \
  AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
  FDAI_AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
  FDAI_MAINTAINERS="${DEPLOYER_OID}" \
  FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
  FDAI_API_AUDIENCE="api://${APP_ID}" >/dev/null

K8S_LLM_ENVS=(
  "AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}"
  "FDAI_AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}"
)
if [[ -n "$OAI_ENDPOINT" && -n "$OAI_DEPLOYMENT" ]]; then
  K8S_LLM_ENVS+=(
    "AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}"
    "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}"
    "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}"
    "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}"
    "LLM_MODE=azure"
  )
fi

kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-operator-service \
  --from=secret/fdai-db-secret \
  --from=secret/fdai-easy-auth-secret \
  FDAI_REPO_ROOT=/app \
  FDAI_OPERATOR_SERVICE_HOST=0.0.0.0 \
  HOST=0.0.0.0 \
  FDAI_OPERATOR_SERVICE_PORT=8010 \
  FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
  FDAI_API_AUDIENCE="api://${APP_ID}" \
  "${K8S_LLM_ENVS[@]}" >/dev/null

K8S_CONSOLE_EXTRA_ENVS=(
  "FDAI_CONSOLE_V4_TRUST_EASY_AUTH=1"
  "FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1"
  "FDAI_DEFAULT_LANG=${DEFAULT_LANG}"
  "FDAI_STENCIL_ID=${STENCIL_ID_RESOLVED}"
  "FDAI_STENCIL_ENABLED_PANELS=${STENCIL_ENABLED_PANELS_CSV}"
  "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1"
)
if [[ -n "$CUSTOM_DOMAIN" ]]; then
  K8S_CONSOLE_EXTRA_ENVS+=("FDAI_CONSOLE_V4_CORS_ORIGINS=https://${CUSTOM_DOMAIN}")
fi

kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-console-v4 \
  --from=secret/fdai-db-secret \
  --from=secret/fdai-easy-auth-secret \
  AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  "${K8S_CONSOLE_EXTRA_ENVS[@]}" \
  "${K8S_LLM_ENVS[@]}" >/dev/null

kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-core-control-plane --timeout=240s
kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-operator-service --timeout=240s
kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-console-v4 --timeout=240s

REDIRECT_BASE="${CUSTOM_DOMAIN:+https://${CUSTOM_DOMAIN}}"
if [[ -n "$REDIRECT_BASE" ]]; then
  patch_entra_app "[\"${REDIRECT_BASE}/oauth2/callback\"]"
else
  patch_entra_app "[]"
fi

echo "[deploy-console-azure] READY (AKS, db=${DATABASE_MODE}, service_type=${AKS_SERVICE_TYPE}): cluster=${AKS_CLUSTER} namespace=${K8S_NAMESPACE} region=${REGION}"
echo "[deploy-console-azure] NOTE: Expose fdai-console-v4 only through an HTTPS Ingress/Gateway with Entra OIDC/Easy Auth before public browser access."
