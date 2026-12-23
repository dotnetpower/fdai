#!/usr/bin/env bash
# Generic, customer-agnostic Azure Console updater powered by Release Hub (https://hub.msfdai.com).
# Zero-Python implementation (Bash + Azure CLI + jq + curl).
#
# Discovers an existing FDAI Console installation (ACA or AKS) in --resource-group,
# resolves the latest published, non-recalled SemVer release from Release Hub
# (optional Ed25519 signature verification when --hub-public-key or
# FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64 is provided), imports digest-pinned images
# (anonymous-pull compatible across tenants) or uses direct anonymous pull, runs
# fdai-pg-migrator when available, rolls out selected components in order
# (core-control-plane -> operator-service -> console-v1), verifies readback &
# health, and automatically rolls back on failure.
#
# Usage:
#   scripts/deployment/azure/update-console-azure.sh \
#     --resource-group <existing-rg> \
#     [--subscription <subscription-id>] \
#     [--runtime auto|aca|aks] \
#     [--hub-url <https://hub.msfdai.com>] \
#     [--channel <RELEASE|RELEASE_CANDIDATE|DEV|all>] \
#     [--version <semver>] \
#     [--hub-public-key <path-or-base64>] \
#     [--allow-unsigned] \
#     [--allow-dev] \
#     [--only <console-v1|operator-service|core-control-plane[,...]>] \
#     [--acr-name <target-acr>] \
#     [--direct-pull] \
#     [--ca-console-name <name>] [--ca-operator-name <name>] [--ca-core-name <name>] \
#     [--aks-cluster <name>] [--k8s-namespace <ns>] \
#     [--skip-migrations] \
#     [--no-verify-live] \
#     [--allow-rollback] \
#     [--override-lifecycle-agent] \
#     [--dry-run] \
#     [--yes|-y]

set -euo pipefail
set +x
umask 077
export AZURE_EXTENSION_USE_DYNAMIC_INSTALL=yes_without_prompt

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"

RG=""
SUBSCRIPTION_ID=""
RUNTIME="auto"
HUB_URL="${FDAI_RELEASE_HUB_URL:-https://hub.msfdai.com}"
CHANNEL="${FDAI_RELEASE_CHANNEL:-RELEASE}"
TARGET_VERSION=""
HUB_PUBLIC_KEY="${FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64:-}"
ALLOW_UNSIGNED="${FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG:-0}"
ALLOW_DEV="${FDAI_ALLOW_DEV_UPDATE:-0}"
ONLY_RAW=""
ACR_NAME_OVERRIDE=""
DIRECT_PULL=0
CA_CONSOLE_OVERRIDE=""
CA_OPERATOR_OVERRIDE=""
CA_CORE_OVERRIDE=""
AKS_CLUSTER_OVERRIDE=""
K8S_NAMESPACE="fdai"
SKIP_MIGRATIONS=0
VERIFY_LIVE=1
ALLOW_ROLLBACK=0
OVERRIDE_LIFECYCLE_AGENT=0
DRY_RUN=0
AUTO_YES=0

TEMP_FILES=()
RESTORE_ACR_PRIVATE_ON_EXIT=0
RESTORE_ACR_RG=""
RESTORE_ACR_NAME=""
ROLLBACK_NEEDED=0
_CLEANUP_DONE=0

cleanup() {
  local rc="${1:-$?}"
  if [[ "$_CLEANUP_DONE" -eq 1 ]]; then
    exit "$rc"
  fi
  _CLEANUP_DONE=1
  if [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" == "1" && -n "${RESTORE_ACR_RG:-}" && -n "${RESTORE_ACR_NAME:-}" ]]; then
    echo "[update-console-azure] Restoring private network access on ACR '${RESTORE_ACR_NAME}'..." >&2
    az acr update -g "$RESTORE_ACR_RG" -n "$RESTORE_ACR_NAME" \
      --public-network-enabled false --allow-trusted-services true -o none >/dev/null 2>&1 || true
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
  for tf in "${TEMP_FILES[@]}"; do
    [[ -n "$tf" && -e "$tf" ]] && rm -rf "$tf"
  done
  exit "$rc"
}
trap 'cleanup $?' EXIT
trap 'cleanup 130' INT
trap 'cleanup 143' TERM

usage() {
  sed -n '2,38p' "$0" | sed 's/^# \{0,1\}//'
}

require_opt_arg() {
  if [[ "$2" -lt 2 ]]; then
    echo "ERROR: option '$1' requires a value." >&2
    exit 2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --resource-group|-g) require_opt_arg "$1" "$#"; RG="$2"; shift 2 ;;
    --subscription|-s) require_opt_arg "$1" "$#"; SUBSCRIPTION_ID="$2"; shift 2 ;;
    --runtime|-r) require_opt_arg "$1" "$#"; RUNTIME="${2,,}"; shift 2 ;;
    --hub-url|--release-hub-url) require_opt_arg "$1" "$#"; HUB_URL="${2%/}"; shift 2 ;;
    --channel) require_opt_arg "$1" "$#"; CHANNEL="$2"; shift 2 ;;
    --version|--release-version) require_opt_arg "$1" "$#"; TARGET_VERSION="$2"; shift 2 ;;
    --hub-public-key) require_opt_arg "$1" "$#"; HUB_PUBLIC_KEY="$2"; shift 2 ;;
    --allow-unsigned) ALLOW_UNSIGNED=1; shift ;;
    --allow-dev) ALLOW_DEV=1; shift ;;
    --only|--component) require_opt_arg "$1" "$#"; ONLY_RAW="$2"; shift 2 ;;
    --acr-name) require_opt_arg "$1" "$#"; ACR_NAME_OVERRIDE="$2"; shift 2 ;;
    --direct-pull) DIRECT_PULL=1; shift ;;
    --ca-console-name) require_opt_arg "$1" "$#"; CA_CONSOLE_OVERRIDE="$2"; shift 2 ;;
    --ca-operator-name) require_opt_arg "$1" "$#"; CA_OPERATOR_OVERRIDE="$2"; shift 2 ;;
    --ca-core-name) require_opt_arg "$1" "$#"; CA_CORE_OVERRIDE="$2"; shift 2 ;;
    --aks-cluster) require_opt_arg "$1" "$#"; AKS_CLUSTER_OVERRIDE="$2"; shift 2 ;;
    --k8s-namespace) require_opt_arg "$1" "$#"; K8S_NAMESPACE="$2"; shift 2 ;;
    --skip-migrations) SKIP_MIGRATIONS=1; shift ;;
    --no-verify-live) VERIFY_LIVE=0; shift ;;
    --allow-rollback) ALLOW_ROLLBACK=1; shift ;;
    --override-lifecycle-agent) OVERRIDE_LIFECYCLE_AGENT=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --yes|-y) AUTO_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

# ---------------------------------------------------------------------------
# Input validation
# ---------------------------------------------------------------------------
if [[ -z "$RG" || "$RG" == -* || ! "$RG" =~ ^[A-Za-z0-9._()-]{1,90}$ ]]; then
  echo "ERROR: a valid --resource-group is required (must not start with '-')." >&2
  exit 2
fi

case "$RUNTIME" in
  auto|aca|aks) ;;
  container-apps) RUNTIME="aca" ;;
  *) echo "ERROR: --runtime must be auto, aca, or aks (got '${RUNTIME}')" >&2; exit 2 ;;
esac

if [[ ! "$HUB_URL" =~ ^https://[A-Za-z0-9.-]+(:[0-9]{1,5})?$ ]]; then
  echo "ERROR: --hub-url must be an HTTPS origin (got '${HUB_URL}')" >&2
  exit 2
fi

if [[ -n "$TARGET_VERSION" && ! "$TARGET_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$ ]]; then
  echo "ERROR: --version must be canonical SemVer (got '${TARGET_VERSION}')" >&2
  exit 2
fi

if [[ -n "$ACR_NAME_OVERRIDE" && ! "$ACR_NAME_OVERRIDE" =~ ^[a-z0-9]{5,50}$ ]]; then
  echo "ERROR: --acr-name must be 5..50 lowercase alphanumeric characters (got '${ACR_NAME_OVERRIDE}')" >&2
  exit 2
fi

case "${CHANNEL^^}" in
  RELEASE|RELEASE_CANDIDATE|ALL) ;;
  DEV)
    if [[ "${ALLOW_DEV:-0}" != "1" ]]; then
      echo "ERROR: --channel DEV is blocked by default for customer updates; pass --allow-dev (or set FDAI_ALLOW_DEV_UPDATE=1) to opt in." >&2
      exit 2
    fi
    ;;
  *)
    echo "ERROR: --channel must be RELEASE, RELEASE_CANDIDATE, DEV, or all (got '${CHANNEL}')" >&2
    exit 2
    ;;
esac

# Resolve ordered component list (always applied in safe order: core -> operator -> console)
ALL_COMPONENTS=("core-control-plane" "operator-service" "console-v1")
SELECTED_COMPONENTS=()
declare -A COMP_SELECTED=()

normalize_component_name() {
  case "${1,,}" in
    core|core-control-plane|fdai-core-control-plane) echo "core-control-plane" ;;
    operator|operator-api|operator-service|fdai-operator-service) echo "operator-service" ;;
    console|console-web|console-v1|fdai-console-v1|web) echo "console-v1" ;;
    *) return 1 ;;
  esac
}

if [[ -z "$ONLY_RAW" ]]; then
  for c in "${ALL_COMPONENTS[@]}"; do
    COMP_SELECTED["$c"]=1
    SELECTED_COMPONENTS+=("$c")
  done
else
  IFS=',' read -r -a _raw_comps <<<"$ONLY_RAW"
  for raw_c in "${_raw_comps[@]}"; do
    raw_c="${raw_c// /}"
    [[ -z "$raw_c" ]] && continue
    norm="$(normalize_component_name "$raw_c" || true)"
    if [[ -z "$norm" ]]; then
      echo "ERROR: unsupported component '${raw_c}' in --only (allowed: core-control-plane, operator-service, console-v1)" >&2
      exit 2
    fi
    COMP_SELECTED["$norm"]=1
  done
  for c in "${ALL_COMPONENTS[@]}"; do
    if [[ "${COMP_SELECTED[$c]:-0}" == "1" ]]; then
      SELECTED_COMPONENTS+=("$c")
    fi
  done
  if [[ "${#SELECTED_COMPONENTS[@]}" -eq 0 ]]; then
    echo "ERROR: --only did not match any valid components." >&2
    exit 2
  fi
fi

for cmd in az jq curl; do
  command -v "$cmd" >/dev/null 2>&1 || { echo "ERROR: required command '${cmd}' not found." >&2; exit 1; }
done

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------
semver_compare() {
  # Returns -1 if $1 < $2, 0 if equal, 1 if $1 > $2 (strip leading v/V and prerelease for numeric core compare)
  local a="${1#v}"; a="${a#V}"; a="${a%%[-+]*}"
  local b="${2#v}"; b="${b#V}"; b="${b%%[-+]*}"
  local a1 a2 a3 b1 b2 b3
  IFS='.' read -r a1 a2 a3 <<<"$a"
  IFS='.' read -r b1 b2 b3 <<<"$b"
  a1="${a1:-0}"; a2="${a2:-0}"; a3="${a3:-0}"
  b1="${b1:-0}"; b2="${b2:-0}"; b3="${b3:-0}"
  if (( 10#$a1 != 10#$b1 )); then
    (( 10#$a1 < 10#$b1 )) && echo -1 || echo 1
  elif (( 10#$a2 != 10#$b2 )); then
    (( 10#$a2 < 10#$b2 )) && echo -1 || echo 1
  elif (( 10#$a3 != 10#$b3 )); then
    (( 10#$a3 < 10#$b3 )) && echo -1 || echo 1
  else
    echo 0
  fi
}

extract_image_digest() {
  local img="$1"
  if [[ "$img" == *"@sha256:"* ]]; then
    printf 'sha256:%s' "${img##*@sha256:}"
  fi
}

extract_image_tag() {
  local img="$1"
  local no_digest="${img%@*}"
  local last="${no_digest##*/}"
  if [[ "$last" == *:* ]]; then
    printf '%s' "${last##*:}"
  fi
}

extract_image_registry() {
  local img="$1"
  if [[ "$img" == */* ]]; then
    printf '%s' "${img%%/*}"
  fi
}

repo_for_component() {
  case "$1" in
    core-control-plane) echo "fdai-core-control-plane" ;;
    operator-service) echo "fdai-operator-service" ;;
    console-v1) echo "fdai-console-v1" ;;
    pg-migrator) echo "fdai-pg-migrator" ;;
    *) return 1 ;;
  esac
}

k8s_container_for_component() {
  case "$1" in
    core-control-plane) echo "core-control-plane" ;;
    operator-service) echo "operator" ;;
    console-v1) echo "console-v1" ;;
    *) return 1 ;;
  esac
}

resolve_public_key_b64() {
  local raw="$1"
  [[ -z "$raw" ]] && return 0
  if [[ -f "$raw" ]]; then
    if grep -q "BEGIN PUBLIC KEY" "$raw" 2>/dev/null; then
      # Extract 32-byte raw Ed25519 key from SubjectPublicKeyInfo PEM (last 32 bytes of DER)
      openssl pkey -pubin -in "$raw" -outform DER 2>/dev/null | tail -c 32 | base64 | tr -d '\n'
    else
      tr -d '[:space:]' < "$raw"
    fi
  else
    printf '%s' "$raw" | tr -d '[:space:]'
  fi
}

# ---------------------------------------------------------------------------
# Step 1: Azure context & existing installation discovery (read-only)
# ---------------------------------------------------------------------------
if [[ -n "$SUBSCRIPTION_ID" ]]; then
  SUB_ID="$(command az account show --subscription "$SUBSCRIPTION_ID" --query id -o tsv 2>/dev/null || true)"
else
  SUB_ID="$(command az account show --query id -o tsv 2>/dev/null || true)"
fi
if [[ -z "$SUB_ID" ]]; then
  echo "ERROR: not logged in to Azure CLI or subscription unavailable. Run 'az login' first." >&2
  exit 1
fi
# Scope all ARM reads/writes to SUB_ID without mutating global Azure CLI default subscription.
az() {
  case "${1:-}" in
    ad|rest|extension|account|login|logout|version|config|configure|cloud)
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
  command az "$@" --subscription "$SUB_ID"
}
if ! command az account get-access-token --subscription "$SUB_ID" -o none >/dev/null 2>&1; then
  echo "ERROR: Azure CLI access token is expired or unavailable for subscription '${SUB_ID}'. Run 'az login' and retry." >&2
  exit 1
fi
if ! az group exists -n "$RG" -o tsv 2>/dev/null | grep -qi '^true$'; then
  echo "ERROR: resource group '${RG}' not found in subscription '${SUB_ID}'." >&2
  exit 1
fi

echo "[update-console-azure] Inspecting existing installation in resource group '${RG}' (subscription=${SUB_ID})..."

declare -A APP_NAMES=()
declare -A APP_CONTAINER_NAMES=()
declare -A CURRENT_IMAGES=()
declare -A CURRENT_DIGESTS=()
declare -A CURRENT_VERSIONS=()
declare -A PREV_REVISIONS=()
LIFECYCLE_AGENT_DETECTED=0
ACA_ENV_ID=""
ACA_ENV_INTERNAL="false"
ACA_REGION=""
ACA_UAMI_MIGRATE=""
CONSOLE_FQDN=""
CONSOLE_INGRESS_EXTERNAL="true"
CONSOLE_INGRESS_IP_RESTRICTED=0
TARGET_ACR_NAME=""
TARGET_ACR_RG=""
TARGET_ACR_LOGIN=""
TARGET_ACR_PUBLIC_ACCESS=""

discover_aca() {
  local apps_json
  apps_json="$(az containerapp list -g "$RG" -o json 2>/dev/null || echo '[]')"
  local count
  count="$(jq -r 'length' <<<"$apps_json")"
  [[ "${count:-0}" -gt 0 ]] || return 1

  ACA_REGION="$(jq -r '.[0].location // empty' <<<"$apps_json")"
  ACA_ENV_ID="$(jq -r '.[0].properties.environmentId // empty' <<<"$apps_json")"
  if [[ -n "$ACA_ENV_ID" ]]; then
    local env_int
    env_int="$(az containerapp env show --ids "$ACA_ENV_ID" --query properties.vnetConfiguration.internal -o tsv 2>/dev/null || echo false)"
    if [[ "${env_int,,}" == "true" ]]; then
      ACA_ENV_INTERNAL="true"
    fi
  fi

  local agent_found
  agent_found="$(jq -r '[.[] | select((.name | test("lifecycle-agent"; "i")) or any(.properties.template.containers[]?; (.image // "") | test("fdai-lifecycle-agent"; "i")))] | length' <<<"$apps_json")"
  if [[ "${agent_found:-0}" -gt 0 ]]; then
    LIFECYCLE_AGENT_DETECTED=1
  fi

  local comp override_name matched_name
  for comp in "${ALL_COMPONENTS[@]}"; do
    override_name=""
    case "$comp" in
      console-v1) override_name="$CA_CONSOLE_OVERRIDE" ;;
      operator-service) override_name="$CA_OPERATOR_OVERRIDE" ;;
      core-control-plane) override_name="$CA_CORE_OVERRIDE" ;;
    esac
    if [[ -n "$override_name" ]]; then
      matched_name="$(jq -r --arg n "$override_name" '.[] | select(.name == $n) | .name' <<<"$apps_json" | head -n 1)"
    else
      local img_pat name_pat
      case "$comp" in
        console-v1) img_pat="fdai-console-v1|console-v1|fdai-console-v4"; name_pat="console|web" ;;
        operator-service) img_pat="fdai-operator-service|operator-service"; name_pat="operator|ops" ;;
        core-control-plane) img_pat="fdai-core-control-plane|core-control-plane"; name_pat="core" ;;
      esac
      matched_name="$(jq -r --arg ip "$img_pat" --arg np "$name_pat" '
        ( [.[] | select(any(.properties.template.containers[]?; (.image // "") | test($ip; "i")))] | .[0].name )
        // ( [.[] | select(.name | test($np; "i"))] | .[0].name )
        // empty
      ' <<<"$apps_json")"
    fi
    if [[ -n "$matched_name" ]]; then
      APP_NAMES["$comp"]="$matched_name"
      APP_CONTAINER_NAMES["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.template.containers[0].name // empty' <<<"$apps_json")"
      CURRENT_IMAGES["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.template.containers[0].image // empty' <<<"$apps_json")"
      PREV_REVISIONS["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.latestReadyRevisionName // .properties.latestRevisionName // empty' <<<"$apps_json")"
      if [[ "$comp" == "console-v1" ]]; then
        CONSOLE_FQDN="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.configuration.ingress.fqdn // empty' <<<"$apps_json")"
        CONSOLE_INGRESS_EXTERNAL="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | if .properties.configuration.ingress.external == false then "false" else "true" end' <<<"$apps_json")"
        local _ip_rule_cnt
        _ip_rule_cnt="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | (.properties.configuration.ingress.ipSecurityRestrictions // []) | length' <<<"$apps_json" 2>/dev/null || echo 0)"
        if [[ "${_ip_rule_cnt:-0}" -gt 0 ]]; then
          CONSOLE_INGRESS_IP_RESTRICTED=1
        fi
        ACA_UAMI_MIGRATE="$(jq -r --arg n "$matched_name" '
          .[] | select(.name == $n)
          | ([.properties.configuration.registries[]? | select((.identity // "") != "" and .identity != "system") | .identity][0])
            // ((.identity.userAssignedIdentities // {} | keys[0]))
            // empty
        ' <<<"$apps_json")"
      fi
      if [[ -z "$ACA_UAMI_MIGRATE" && "$comp" == "core-control-plane" ]]; then
        ACA_UAMI_MIGRATE="$(jq -r --arg n "$matched_name" '
          .[] | select(.name == $n)
          | ([.properties.configuration.registries[]? | select((.identity // "") != "" and .identity != "system") | .identity][0])
            // ((.identity.userAssignedIdentities // {} | keys[0]))
            // empty
        ' <<<"$apps_json")"
      fi
    fi
  done

  # Ensure every requested component was discovered
  for comp in "${SELECTED_COMPONENTS[@]}"; do
    if [[ -z "${APP_NAMES[$comp]:-}" ]]; then
      return 1
    fi
  done
  return 0
}

discover_aks() {
  command -v kubectl >/dev/null 2>&1 || return 1
  local aks_name="$AKS_CLUSTER_OVERRIDE"
  if [[ -z "$aks_name" ]]; then
    aks_name="$(az aks list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
  fi
  [[ -n "$aks_name" ]] || return 1
  AKS_CLUSTER="$aks_name"
  az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --overwrite-existing >/dev/null 2>&1 || return 1

  if kubectl -n "$K8S_NAMESPACE" get deployment fdai-lifecycle-agent >/dev/null 2>&1; then
    LIFECYCLE_AGENT_DETECTED=1
  fi

  local comp deploy_name img
  for comp in "${ALL_COMPONENTS[@]}"; do
    deploy_name="fdai-${comp}"
    if kubectl -n "$K8S_NAMESPACE" get deployment "$deploy_name" >/dev/null 2>&1; then
      img="$(kubectl -n "$K8S_NAMESPACE" get deployment "$deploy_name" -o jsonpath='{.spec.template.spec.containers[0].image}' 2>/dev/null || true)"
      APP_NAMES["$comp"]="$deploy_name"
      CURRENT_IMAGES["$comp"]="$img"
      PREV_REVISIONS["$comp"]="$(kubectl -n "$K8S_NAMESPACE" get deployment "$deploy_name" -o jsonpath='{.metadata.annotations.deployment\.kubernetes\.io/revision}' 2>/dev/null || true)"
    fi
  done

  for comp in "${SELECTED_COMPONENTS[@]}"; do
    if [[ -z "${APP_NAMES[$comp]:-}" ]]; then
      return 1
    fi
  done
  return 0
}

if [[ "$RUNTIME" == "auto" ]]; then
  if discover_aca; then
    RUNTIME="aca"
  elif discover_aks; then
    RUNTIME="aks"
  else
    echo "ERROR: could not discover an existing FDAI Console ACA or AKS deployment in resource group '${RG}'." >&2
    exit 1
  fi
elif [[ "$RUNTIME" == "aca" ]]; then
  discover_aca || { echo "ERROR: failed to discover ACA Console workloads in '${RG}'." >&2; exit 1; }
elif [[ "$RUNTIME" == "aks" ]]; then
  discover_aks || { echo "ERROR: failed to discover AKS Console workloads in '${RG}' (namespace=${K8S_NAMESPACE})." >&2; exit 1; }
fi

if [[ "$LIFECYCLE_AGENT_DETECTED" -eq 1 && "$OVERRIDE_LIFECYCLE_AGENT" -ne 1 ]]; then
  echo "ERROR: Lifecycle Agent detected in '${RG}'. Manual updates may be overwritten by Lifecycle Hub reconciliation." >&2
  echo "       Re-run with --override-lifecycle-agent to proceed anyway, or promote via Lifecycle Hub." >&2
  exit 3
fi

# Extract current registry / digest / version metadata
DETECTED_CURRENT_REGISTRY=""
for comp in "${SELECTED_COMPONENTS[@]}"; do
  img="${CURRENT_IMAGES[$comp]:-}"
  CURRENT_DIGESTS["$comp"]="$(extract_image_digest "$img")"
  CURRENT_VERSIONS["$comp"]="$(extract_image_tag "$img")"
  if [[ -z "$DETECTED_CURRENT_REGISTRY" ]]; then
    DETECTED_CURRENT_REGISTRY="$(extract_image_registry "$img")"
  fi
done

# Discover target ACR in subscription (unless --direct-pull)
_ALL_ACRS_JSON=""
if [[ "$DIRECT_PULL" -eq 0 ]]; then
  _ALL_ACRS_JSON="$(az acr list -o json 2>/dev/null || echo '[]')"
  if ! jq -e 'type == "array"' <<<"$_ALL_ACRS_JSON" >/dev/null 2>&1; then
    _ALL_ACRS_JSON="[]"
  fi
fi
if [[ -n "$ACR_NAME_OVERRIDE" ]]; then
  TARGET_ACR_NAME="$ACR_NAME_OVERRIDE"
elif [[ "$DIRECT_PULL" -eq 0 ]]; then
  # 1. Prefer ACR matching the currently running container image registry
  if [[ "$DETECTED_CURRENT_REGISTRY" == *.azurecr.io ]]; then
    cand_acr="${DETECTED_CURRENT_REGISTRY%.azurecr.io}"
    cand_rg="$(jq -r --arg name "$cand_acr" '[.[] | select(.name == $name)][0].resourceGroup // empty' <<<"$_ALL_ACRS_JSON" 2>/dev/null || true)"
    if [[ -n "$cand_rg" ]]; then
      TARGET_ACR_NAME="$cand_acr"
      TARGET_ACR_RG="$cand_rg"
    fi
  fi
  # 2. Fallback to any ACR in the same RG
  if [[ -z "$TARGET_ACR_NAME" ]]; then
    TARGET_ACR_NAME="$(az acr list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
    [[ -n "$TARGET_ACR_NAME" ]] && TARGET_ACR_RG="$RG"
  fi
fi

if [[ -n "$TARGET_ACR_NAME" && "$DIRECT_PULL" -eq 0 ]]; then
  if [[ -z "$TARGET_ACR_RG" ]]; then
    TARGET_ACR_RG="$(jq -r --arg name "$TARGET_ACR_NAME" '[.[] | select(.name == $name)][0].resourceGroup // empty' <<<"$_ALL_ACRS_JSON" 2>/dev/null || true)"
    TARGET_ACR_RG="${TARGET_ACR_RG:-$RG}"
  fi
  _acr_info="$(az acr show -g "$TARGET_ACR_RG" -n "$TARGET_ACR_NAME" -o json 2>/dev/null || true)"
  TARGET_ACR_LOGIN="$(jq -r '.loginServer // empty' <<<"$_acr_info")"
  TARGET_ACR_PUBLIC_ACCESS="$(jq -r '.publicNetworkAccess // "Enabled"' <<<"$_acr_info")"
fi

# ---------------------------------------------------------------------------
# Step 2: Query Release Hub (https://hub.msfdai.com) for latest eligible release
# ---------------------------------------------------------------------------
echo "[update-console-azure] Querying Release Hub catalog (${HUB_URL}, channel=${CHANNEL}, version=${TARGET_VERSION:-latest})..."

SOURCE_REGISTRY=""
RESOLVED_VERSION=""
SOURCE_COMMIT=""
SCHEMA_TARGET=""
SIGNATURE_VERIFIED=0
declare -A TARGET_DIGESTS=()
declare -A TARGET_REPOS=()

PUBKEY_B64="$(resolve_public_key_b64 "$HUB_PUBLIC_KEY")"
HELPER_BIN="${FDAI_ENROLLMENT_HELPER:-fdai-hub}"

if [[ -n "$PUBKEY_B64" ]] && command -v "$HELPER_BIN" >/dev/null 2>&1; then
  # Cryptographically verified Ed25519 path
  echo "[update-console-azure] Public key configured; verifying signed catalog via '${HELPER_BIN}'..."
  VERIFIED_JSON="$(FDAI_CUSTOMER_RELEASE_HUB_ORIGIN="$HUB_URL" \
    FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64="$PUBKEY_B64" \
    "$HELPER_BIN" verify-installation-release "$HUB_URL" "$CHANNEL" "$TARGET_VERSION")"
  RESOLVED_VERSION="$(jq -er '.release_version' <<<"$VERIFIED_JSON")"
  SOURCE_REGISTRY="$(jq -er '.registry' <<<"$VERIFIED_JSON")"
  SOURCE_COMMIT="$(jq -r '.source_commit // empty' <<<"$VERIFIED_JSON")"
  for comp in core-control-plane operator-service console-v1 pg-migrator; do
    dg="$(jq -r --arg c "$comp" '.images[$c] // empty' <<<"$VERIFIED_JSON")"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      TARGET_DIGESTS["$comp"]="$dg"
      TARGET_REPOS["$comp"]="$(repo_for_component "$comp")"
    fi
  done
  SIGNATURE_VERIFIED=1
else
  if [[ "${ALLOW_UNSIGNED:-0}" != "1" ]]; then
    if [[ -n "$PUBKEY_B64" ]]; then
      echo "ERROR: --hub-public-key was provided, but '${HELPER_BIN}' is not installed on PATH to verify Ed25519 signatures (refusing unsigned catalog fallback; install '${HELPER_BIN}' or pass --allow-unsigned)." >&2
    else
      echo "ERROR: Release Hub Ed25519 public key is required (--hub-public-key or FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64) to verify catalog signatures (fail-closed). Pass --allow-unsigned or set FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 to opt in to unverified catalog mode." >&2
    fi
    exit 2
  fi
  echo "[update-console-azure] WARNING: proceeding in unsigned catalog mode (--allow-unsigned / FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1)." >&2
  EXPORT_TMP="$(mktemp /tmp/.fdai-update-export-XXXXXX.json)"
  TEMP_FILES+=("$EXPORT_TMP")
  if ! curl --proto '=https' --tlsv1.2 --http1.1 -fsSL \
    --connect-timeout 15 --max-time 30 --retry 3 --retry-delay 2 \
    "${HUB_URL}/v1/catalog/export" -o "$EXPORT_TMP"; then
    echo "ERROR: failed to fetch Release Hub catalog from ${HUB_URL}/v1/catalog/export (refusing silent source fallback)." >&2
    exit 1
  fi

  EXPORT_EXPIRES="$(jq -r '.expires_at // empty' "$EXPORT_TMP" 2>/dev/null || true)"
  if [[ -z "$EXPORT_EXPIRES" || ! "$EXPORT_EXPIRES" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]+)?Z$ ]]; then
    echo "ERROR: Release Hub catalog export is missing a valid UTC RFC3339 expires_at timestamp (got '${EXPORT_EXPIRES:-<empty>}')." >&2
    exit 1
  fi
  NOW_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  if [[ "$EXPORT_EXPIRES" < "$NOW_UTC" || "$EXPORT_EXPIRES" == "$NOW_UTC" ]]; then
    echo "ERROR: Release Hub catalog export has expired (expires_at=${EXPORT_EXPIRES}, now=${NOW_UTC})." >&2
    exit 1
  fi

  SEMVER_SORT='sort_by((.id // "") | ltrimstr("v") | ltrimstr("V") | split("-")[0] | split(".") | map(tonumber? // 0))'
  if [[ -n "$TARGET_VERSION" ]]; then
    SELECTED_ROW="$(jq -c --arg ver "$TARGET_VERSION" '
      [.releases[]? | select(.id == $ver and (.recalled_at // null) == null and (.published_at // null) != null)] | last // empty
    ' "$EXPORT_TMP")"
  elif [[ "${CHANNEL,,}" == "all" ]]; then
    SELECTED_ROW="$(jq -c --argjson allow_dev "$([[ "${ALLOW_DEV:-0}" == "1" ]] && echo true || echo false)" "
      (.channels.DEV // []) as \$dev_members
      | (.channels.RELEASE // []) as \$rel_members
      | (.channels.RELEASE_CANDIDATE // []) as \$rc_members
      | [.releases[]?
          | .id as \$rid
          | select(
              (.recalled_at // null) == null
              and (.published_at // null) != null
              and ((\$rid // \"\") | test(\"^[0-9]+\\\\.[0-9]+\\\\.[0-9]+\"))
              and (
                \$allow_dev
                or (
                  ((.channels // []) | map(select(. != \"DEV\")) | length) > 0
                  or ((\$rel_members | index(\$rid)) != null)
                  or ((\$rc_members | index(\$rid)) != null)
                  or (
                    ((.channels // []) | length) == 0
                    and ((\$dev_members | index(\$rid)) == null)
                  )
                )
              )
            )
        ]
      | ${SEMVER_SORT} | last // empty
    " "$EXPORT_TMP")"
  else
    SELECTED_ROW="$(jq -c --arg ch "$CHANNEL" "
      (.channels[\$ch] // []) as \$ch_members
      | [.releases[]?
          | .id as \$rid
          | select(
              (.recalled_at // null) == null
              and (.published_at // null) != null
              and ((\$rid // \"\") | test(\"^[0-9]+\\\\.[0-9]+\\\\.[0-9]+\"))
              and (
                ((\$ch_members | index(\$rid)) != null)
                or (((.channels // []) | index(\$ch)) != null)
              )
            )
        ]
      | ${SEMVER_SORT} | last // empty
    " "$EXPORT_TMP")"
  fi

  if [[ -z "$SELECTED_ROW" ]]; then
    echo "ERROR: no published, non-recalled release matched channel='${CHANNEL}' version='${TARGET_VERSION:-latest}' on ${HUB_URL}." >&2
    exit 1
  fi

  RESOLVED_VERSION="$(jq -r '.id // empty' <<<"$SELECTED_ROW")"
  MANIFEST_STR="$(jq -r '.manifest // empty' <<<"$SELECTED_ROW")"
  if [[ -z "$RESOLVED_VERSION" || -z "$MANIFEST_STR" ]]; then
    echo "ERROR: selected release row is missing id or manifest." >&2
    exit 1
  fi

  SOURCE_COMMIT="$(jq -r '.source_commit // empty' <<<"$MANIFEST_STR" 2>/dev/null || true)"
  SCHEMA_TARGET="$(jq -r '.schema_target // empty' <<<"$MANIFEST_STR" 2>/dev/null || true)"
  SOURCE_REGISTRY="$(jq -r '(.distributions.oci.registry // .distributions.oci.source_acr // empty)' <<<"$MANIFEST_STR" 2>/dev/null || true)"

  # Fallback: resolve source registry from OCI manifest ref annotation if not in manifest JSON
  if [[ -z "$SOURCE_REGISTRY" ]]; then
    oci_ref="$(curl --proto '=https' --tlsv1.2 --http1.1 -fsSL --connect-timeout 10 --max-time 20 \
      "${HUB_URL}/v2/fdai/console-v1/manifests/${RESOLVED_VERSION}" 2>/dev/null \
      | jq -r '.annotations["org.opencontainers.image.ref.name"] // empty' 2>/dev/null || true)"
    if [[ -n "$oci_ref" && "$oci_ref" == */* ]]; then
      SOURCE_REGISTRY="${oci_ref%%/*}"
    fi
  fi
  SOURCE_REGISTRY="${SOURCE_REGISTRY#https://}"
  SOURCE_REGISTRY="${SOURCE_REGISTRY#http://}"
  SOURCE_REGISTRY="${SOURCE_REGISTRY%/}"

  for comp in core-control-plane operator-service console-v1 pg-migrator; do
    legacy=""
    [[ "$comp" == "console-v1" ]] && legacy="console-v4"
    dg="$(jq -r --arg comp "$comp" --arg legacy "$legacy" '
      (
        (.images[]? | select(.component == $comp) | (.image_digest // .digest // empty))
        // (.workloads[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
        // (.components[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
        // (if $legacy != "" then (.images[]? | select(.component == $legacy) | (.image_digest // .digest // empty)) else empty end)
      ) // empty
    ' <<<"$MANIFEST_STR" 2>/dev/null | head -n 1 || true)"
    repo="$(jq -r --arg comp "$comp" '
      (.images[]? | select(.component == $comp) | (.repository // empty)) // empty
    ' <<<"$MANIFEST_STR" 2>/dev/null | head -n 1 || true)"
    [[ -z "$repo" ]] && repo="$(repo_for_component "$comp")"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      TARGET_DIGESTS["$comp"]="$dg"
      TARGET_REPOS["$comp"]="$repo"
    fi
  done
fi

if [[ -z "$SOURCE_REGISTRY" || ! "$SOURCE_REGISTRY" =~ ^[a-zA-Z0-9.-]+(:[0-9]+)?$ ]]; then
  echo "ERROR: invalid or missing source OCI registry '${SOURCE_REGISTRY:-<empty>}' for release '${RESOLVED_VERSION}'." >&2
  exit 1
fi

for comp in core-control-plane operator-service console-v1 pg-migrator; do
  if [[ -n "${TARGET_REPOS[$comp]:-}" && ! "${TARGET_REPOS[$comp]}" =~ ^[a-z0-9][a-z0-9._/-]{0,127}$ ]]; then
    echo "ERROR: invalid OCI repository name '${TARGET_REPOS[$comp]}' for component '${comp}' in release '${RESOLVED_VERSION}'." >&2
    exit 1
  fi
done

for comp in "${SELECTED_COMPONENTS[@]}"; do
  if [[ -z "${TARGET_DIGESTS[$comp]:-}" ]]; then
    echo "ERROR: release '${RESOLVED_VERSION}' manifest is missing a valid sha256 digest for '${comp}'." >&2
    exit 1
  fi
done

# Determine pull mode:
# - If --direct-pull is set, OR no customer ACR exists, OR apps already pull directly from SOURCE_REGISTRY -> direct anonymous pull
USE_DIRECT_PULL=0
EFFECTIVE_REGISTRY=""
if [[ "$DIRECT_PULL" -eq 1 || -z "$TARGET_ACR_LOGIN" || "$TARGET_ACR_LOGIN" == "$SOURCE_REGISTRY" ]]; then
  USE_DIRECT_PULL=1
  EFFECTIVE_REGISTRY="$SOURCE_REGISTRY"
else
  USE_DIRECT_PULL=0
  EFFECTIVE_REGISTRY="$TARGET_ACR_LOGIN"
fi

# ---------------------------------------------------------------------------
# Step 3: Plan display, No-op check, and Downgrade guard
# ---------------------------------------------------------------------------
ALL_ALREADY_CURRENT=1
DOWNGRADE_DETECTED=0
declare -A TARGET_IMAGES=()

echo ""
echo "=========================================================================="
echo " FDAI Console Update Plan"
echo "=========================================================================="
echo "  Resource Group   : ${RG} (${RUNTIME^^})"
echo "  Release Hub      : ${HUB_URL} (channel=${CHANNEL})"
echo "  Target Release   : ${RESOLVED_VERSION} (signature_verified=${SIGNATURE_VERIFIED})"
echo "  Source Registry  : ${SOURCE_REGISTRY}"
if [[ "$USE_DIRECT_PULL" -eq 1 ]]; then
  echo "  Delivery Mode    : direct anonymous pull (${EFFECTIVE_REGISTRY})"
else
  echo "  Delivery Mode    : digest import -> ${TARGET_ACR_NAME} (${TARGET_ACR_LOGIN})"
fi
echo "  Components       : ${SELECTED_COMPONENTS[*]}"
if [[ -n "${TARGET_DIGESTS[pg-migrator]:-}" ]]; then
  echo "  DB Migrator      : ${TARGET_REPOS[pg-migrator]}@${TARGET_DIGESTS[pg-migrator]}"
else
  echo "  DB Migrator      : none pinned (fail-closed unless --skip-migrations or --allow-unsigned)"
fi
echo "--------------------------------------------------------------------------"

for comp in "${SELECTED_COMPONENTS[@]}"; do
  repo="${TARGET_REPOS[$comp]}"
  dg="${TARGET_DIGESTS[$comp]}"
  tgt_img="${EFFECTIVE_REGISTRY}/${repo}@${dg}"
  TARGET_IMAGES["$comp"]="$tgt_img"

  cur_img="${CURRENT_IMAGES[$comp]:-<unknown>}"
  cur_dg="${CURRENT_DIGESTS[$comp]:-}"
  cur_ver="${CURRENT_VERSIONS[$comp]:-}"
  app="${APP_NAMES[$comp]}"

  # Compare digest if currently digest-pinned, or resolve current tag digest in target ACR
  if [[ -z "$cur_dg" && -n "$cur_ver" && -n "$TARGET_ACR_NAME" && "$USE_DIRECT_PULL" -eq 0 ]]; then
    cur_dg="$(az acr manifest list-metadata -r "$TARGET_ACR_NAME" -n "$repo" -o json </dev/null 2>/dev/null \
      | jq -r --arg tag "$cur_ver" 'if type == "array" then ([.[] | select((.tags // []) | index($tag) != null)][0].digest // empty) else empty end' 2>/dev/null || true)"
  fi
  # Reverse-resolve SemVer from catalog when workload is already digest-pinned (no tag) so downgrade guard stays active
  if [[ -z "$cur_ver" && -n "$cur_dg" && -n "${EXPORT_TMP:-}" && -f "${EXPORT_TMP:-}" ]]; then
    cur_ver="$(jq -r --arg comp "$comp" --arg dg "$cur_dg" '
      [.releases[]?
        | .id as $rid
        | select((.recalled_at // null) == null and (($rid // "") | test("^[0-9]+\\.[0-9]+\\.[0-9]+")))
        | ((.manifest // "{}") | fromjson? // {}) as $m
        | select(
            any($m.images[]?; .component == $comp and ((.image_digest // .digest // "") == $dg))
          )
        | $rid
      ]
      | sort_by(ltrimstr("v") | ltrimstr("V") | split("-")[0] | split(".") | map(tonumber? // 0))
      | last // empty
    ' "$EXPORT_TMP" 2>/dev/null || true)"
  fi

  status="UPDATE"
  if [[ "$cur_img" == "$tgt_img" || ( -n "$cur_dg" && "$cur_dg" == "$dg" ) ]]; then
    status="UP-TO-DATE"
  else
    ALL_ALREADY_CURRENT=0
  fi

  if [[ "$status" != "UP-TO-DATE" && "$cur_ver" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+ ]]; then
    cmp="$(semver_compare "$RESOLVED_VERSION" "$cur_ver")"
    if [[ "$cmp" == "-1" ]]; then
      DOWNGRADE_DETECTED=1
      status="DOWNGRADE"
    fi
  fi

  printf '  %-20s [%s]\n' "$comp" "$status"
  printf '    workload : %s\n' "$app"
  printf '    current  : %s\n' "$cur_img"
  printf '    target   : %s\n' "$tgt_img"
done
echo "=========================================================================="

if [[ "$DOWNGRADE_DETECTED" -eq 1 && "$ALLOW_ROLLBACK" -ne 1 ]]; then
  echo "ERROR: target release '${RESOLVED_VERSION}' is older than the currently running version." >&2
  echo "       Re-run with --allow-rollback if a downgrade is intentional." >&2
  exit 3
fi

if [[ "$ALL_ALREADY_CURRENT" -eq 1 ]]; then
  echo "[update-console-azure] All selected components are already running release '${RESOLVED_VERSION}'. No changes needed."
  exit 0
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[update-console-azure] DRY-RUN complete. No Azure resources were modified."
  exit 0
fi

if [[ "$AUTO_YES" -ne 1 ]]; then
  if [[ -t 0 ]]; then
    printf 'Proceed with updating %s to release %s? [y/N]: ' "$RG" "$RESOLVED_VERSION"
    read -r confirm
    if [[ ! "${confirm,,}" =~ ^(y|yes)$ ]]; then
      echo "[update-console-azure] Aborted by user."
      exit 0
    fi
  else
    echo "ERROR: non-interactive shell requires --yes to apply updates (or --dry-run to preview)." >&2
    exit 2
  fi
fi

# Record rollback snapshot before any mutation
SNAPSHOT_FILE="$(mktemp /tmp/.fdai-update-snapshot-XXXXXX.json)"
TEMP_FILES+=("$SNAPSHOT_FILE")
jq -cn --arg rg "$RG" --arg rt "$RUNTIME" --arg ver "$RESOLVED_VERSION" \
  '{resource_group:$rg, runtime:$rt, target_release:$ver, previous:{}}' > "$SNAPSHOT_FILE"
for comp in "${SELECTED_COMPONENTS[@]}"; do
  tmp_snap="$(mktemp /tmp/.fdai-update-snapshot-next-XXXXXX.json)"
  TEMP_FILES+=("$tmp_snap")
  jq --arg c "$comp" --arg app "${APP_NAMES[$comp]}" --arg img "${CURRENT_IMAGES[$comp]}" --arg rev "${PREV_REVISIONS[$comp]:-}" \
    '.previous[$c] = {workload:$app, image:$img, revision:$rev}' "$SNAPSHOT_FILE" > "$tmp_snap"
  mv "$tmp_snap" "$SNAPSHOT_FILE"
done

# ---------------------------------------------------------------------------
# Step 4: Digest-pinned ACR import (anonymous-pull compatible across tenants)
# ---------------------------------------------------------------------------
MIGRATOR_IMAGE_REF=""

if [[ "$USE_DIRECT_PULL" -eq 0 ]]; then
  if [[ "${TARGET_ACR_PUBLIC_ACCESS,,}" == "disabled" ]]; then
    # Probe ACR data-plane first (with stdin closed so 403 never prompts for Username:).
    # If already reachable (e.g. VNet/Private DNS) or if Azure Policy blocks toggling publicNetworkAccess,
    # proceed directly with server-side ARM `az acr import` without failing.
    if az acr repository list -n "$TARGET_ACR_NAME" -o none </dev/null >/dev/null 2>&1; then
      echo "[update-console-azure] Private ACR '${TARGET_ACR_NAME}' is already reachable via private network; skipping publicNetworkAccess toggle."
    else
      echo "[update-console-azure] Temporarily enabling public network access on Private ACR '${TARGET_ACR_NAME}' for import..."
      _pub_err=""
      _pub_rc=0
      set +e
      _pub_err="$(az acr update -g "$TARGET_ACR_RG" -n "$TARGET_ACR_NAME" --public-network-enabled true -o none </dev/null 2>&1)"
      _pub_rc=$?
      set -e
      if [[ "$_pub_rc" -eq 0 ]]; then
        RESTORE_ACR_PRIVATE_ON_EXIT=1
        RESTORE_ACR_RG="$TARGET_ACR_RG"
        RESTORE_ACR_NAME="$TARGET_ACR_NAME"
      else
        echo "[update-console-azure] NOTE: Temporary public access on Private ACR '${TARGET_ACR_NAME}' was blocked (likely Azure Policy or RBAC: ${_pub_err%%$'\n'*}); continuing in strict private-only ARM import mode." >&2
      fi
    fi
  fi

  for comp in "${SELECTED_COMPONENTS[@]}"; do
    repo="${TARGET_REPOS[$comp]}"
    dg="${TARGET_DIGESTS[$comp]}"
    echo "[update-console-azure] Importing ${SOURCE_REGISTRY}/${repo}@${dg} -> ${TARGET_ACR_NAME}/${repo}:${RESOLVED_VERSION}..."
    # Using FQDN --source without --registry enables cross-tenant anonymous pull when source ACR allows it.
    if ! az acr import -n "$TARGET_ACR_NAME" \
      --source "${SOURCE_REGISTRY}/${repo}@${dg}" \
      -t "${repo}:${RESOLVED_VERSION}" \
      --force -o none; then
      echo "ERROR: failed to import ${SOURCE_REGISTRY}/${repo}@${dg} into ACR '${TARGET_ACR_NAME}' (no silent source fallback)." >&2
      exit 1
    fi
  done

  if [[ "$SKIP_MIGRATIONS" -eq 0 ]]; then
    if [[ -n "${TARGET_DIGESTS[pg-migrator]:-}" ]]; then
      mig_repo="${TARGET_REPOS[pg-migrator]}"
      mig_dg="${TARGET_DIGESTS[pg-migrator]}"
      echo "[update-console-azure] Importing DB migrator ${SOURCE_REGISTRY}/${mig_repo}@${mig_dg} -> ${TARGET_ACR_NAME}/${mig_repo}:${RESOLVED_VERSION}..."
      if az acr import -n "$TARGET_ACR_NAME" \
        --source "${SOURCE_REGISTRY}/${mig_repo}@${mig_dg}" \
        -t "${mig_repo}:${RESOLVED_VERSION}" \
        --force -o none; then
        MIGRATOR_IMAGE_REF="${TARGET_ACR_LOGIN}/${mig_repo}@${mig_dg}"
      else
        echo "ERROR: failed to import signed DB migrator ${SOURCE_REGISTRY}/${mig_repo}@${mig_dg}." >&2
        exit 1
      fi
    elif [[ "${ALLOW_UNSIGNED:-0}" == "1" ]]; then
      echo "[update-console-azure] WARNING: release '${RESOLVED_VERSION}' has no digest-pinned pg-migrator; skipping automated migration (mutable tag fallback disabled)." >&2
    else
      echo "ERROR: release '${RESOLVED_VERSION}' is missing a digest-pinned pg-migrator image (refusing mutable tag fallback; pass --skip-migrations or --allow-unsigned)." >&2
      exit 1
    fi
  fi

  if [[ "$RESTORE_ACR_PRIVATE_ON_EXIT" -eq 1 ]]; then
    echo "[update-console-azure] Restoring private network access on ACR '${TARGET_ACR_NAME}' before rollout..."
    az acr update -g "$TARGET_ACR_RG" -n "$TARGET_ACR_NAME" \
      --public-network-enabled false --allow-trusted-services true -o none
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
else
  # Direct anonymous pull mode
  if [[ "$SKIP_MIGRATIONS" -eq 0 ]]; then
    if [[ -n "${TARGET_DIGESTS[pg-migrator]:-}" ]]; then
      MIGRATOR_IMAGE_REF="${SOURCE_REGISTRY}/${TARGET_REPOS[pg-migrator]}@${TARGET_DIGESTS[pg-migrator]}"
    elif [[ "${ALLOW_UNSIGNED:-0}" != "1" ]]; then
      echo "ERROR: release '${RESOLVED_VERSION}' is missing a digest-pinned pg-migrator image (refusing mutable tag fallback; pass --skip-migrations or --allow-unsigned)." >&2
      exit 1
    fi
  fi
fi

# ---------------------------------------------------------------------------
# Step 5: DB migrations (expand-first via fdai-pg-migrator job)
# ---------------------------------------------------------------------------
run_aca_migration_job() {
  local mig_img="$1"
  local ref_app="${APP_NAMES[core-control-plane]:-${APP_NAMES[operator-service]:-${APP_NAMES[console-v1]}}}"
  local db_url
  db_url="$(az containerapp secret show -g "$RG" -n "$ref_app" --secret-name fdai-database-url --query value -o tsv 2>/dev/null || true)"
  if [[ -z "$db_url" ]]; then
    echo "ERROR: could not read 'fdai-database-url' secret from '${ref_app}'; aborting before workload rollout (pass --skip-migrations only if schema is already compatible)." >&2
    exit 1
  fi
  local job_name="caj-fdai-update-migrate"
  echo "[update-console-azure] Running ACA DB migration job '${job_name}' (${mig_img})..."
  az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null 2>&1 || true
  for _ in $(seq 1 15); do
    az containerapp job show -g "$RG" -n "$job_name" --query id -o tsv </dev/null >/dev/null 2>&1 || break
    sleep 3
  done

  local job_json
  job_json="$(mktemp /tmp/.fdai-update-migjob-XXXXXX.json)"
  TEMP_FILES+=("$job_json")

  local reg_cfg='[]'
  local id_cfg='{"type":"None"}'
  if [[ "$USE_DIRECT_PULL" -eq 0 && -n "$ACA_UAMI_MIGRATE" ]]; then
    reg_cfg="$(jq -cn --arg s "$TARGET_ACR_LOGIN" --arg i "$ACA_UAMI_MIGRATE" '[{server:$s, identity:$i}]')"
    id_cfg="$(jq -cn --arg i "$ACA_UAMI_MIGRATE" '{type:"UserAssigned", userAssignedIdentities:{($i):{}}}')"
  fi

  local mig_cmd='set -eu; if [ -x /usr/local/bin/fdai-run-migrations.sh ]; then exec /usr/local/bin/fdai-run-migrations.sh; fi; psql "$FDAI_DATABASE_URL" -v ON_ERROR_STOP=1 -q -f /tmp/fdai-migrations.sql; TABLE_COUNT="$(psql "$FDAI_DATABASE_URL" -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = '\''public'\'';")"; echo "[fdai-pg-migrator] public_tables=${TABLE_COUNT}"; echo "$TABLE_COUNT" | grep -Eq "^[1-9][0-9]*$"'

  jq -n \
    --arg loc "${ACA_REGION:-koreacentral}" \
    --arg envId "$ACA_ENV_ID" \
    --arg img "$mig_img" \
    --arg cmd "$mig_cmd" \
    --arg dbUrl "$db_url" \
    --argjson regs "$reg_cfg" \
    --argjson ident "$id_cfg" \
    '{
      location: $loc,
      identity: $ident,
      properties: {
        environmentId: $envId,
        configuration: {
          triggerType: "Manual",
          replicaTimeout: 600,
          replicaRetryLimit: 0,
          registries: $regs,
          secrets: [{ name: "fdai-database-url", value: $dbUrl }],
          manualTriggerConfig: { replicaCompletionCount: 1, parallelism: 1 }
        },
        template: {
          containers: [{
            name: "pg-migrator",
            image: $img,
            command: ["/bin/sh", "-c", $cmd],
            resources: { cpu: 0.5, memory: "1Gi" },
            env: [{ name: "FDAI_DATABASE_URL", secretRef: "fdai-database-url" }]
          }]
        }
      }
    }' > "$job_json"
  unset db_url

  az rest --method PUT \
    --uri "https://management.azure.com/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${job_name}?api-version=2024-03-01" \
    --headers "Content-Type=application/json" --body "@${job_json}" -o none
  rm -f "$job_json"

  local job_prov="InProgress"
  for _ in $(seq 1 20); do
    job_prov="$(az containerapp job show -g "$RG" -n "$job_name" --query properties.provisioningState -o tsv 2>/dev/null || echo InProgress)"
    [[ "$job_prov" == "Succeeded" || "$job_prov" == "Failed" || "$job_prov" == "Canceled" ]] && break
    sleep 3
  done
  if [[ "$job_prov" != "Succeeded" ]]; then
    echo "ERROR: ACA DB migration job '${job_name}' failed provisioning (state=${job_prov}). Aborting before workload rollout." >&2
    az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null 2>&1 || true
    exit 1
  fi

  local exec_name status="Running"
  exec_name="$(az containerapp job start -g "$RG" -n "$job_name" --query name -o tsv)"
  for _ in $(seq 1 125); do
    status="$(az containerapp job execution show -g "$RG" -n "$job_name" --job-execution-name "$exec_name" --query properties.status -o tsv 2>/dev/null || echo Running)"
    [[ "$status" == "Succeeded" || "$status" == "Failed" ]] && break
    sleep 5
  done
  if [[ "$status" != "Succeeded" ]]; then
    echo "ERROR: ACA DB migration job failed (execution=${exec_name}, status=${status}). Execution summary:" >&2
    az containerapp job execution show -g "$RG" -n "$job_name" --job-execution-name "$exec_name" -o json >&2 2>/dev/null || true
    az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null 2>&1 || true
    echo "ERROR: Aborting before workload rollout." >&2
    exit 1
  fi
  az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null 2>&1 || true
  echo "[update-console-azure] ACA DB migration job succeeded (${exec_name})."
}

run_aks_migration_job() {
  local mig_img="$1"
  echo "[update-console-azure] Running AKS DB migration job 'fdai-update-migrate' (${mig_img})..."
  kubectl -n "$K8S_NAMESPACE" delete job fdai-update-migrate --ignore-not-found >/dev/null 2>&1 || true
  kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<EOF
apiVersion: batch/v1
kind: Job
metadata:
  name: fdai-update-migrate
  labels:
    app: fdai-pg-migrator
spec:
  backoffLimit: 0
  ttlSecondsAfterFinished: 300
  template:
    metadata:
      labels:
        app: fdai-pg-migrator
    spec:
      restartPolicy: Never
      securityContext:
        runAsNonRoot: true
        runAsUser: 999
        runAsGroup: 999
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: pg-migrator
          image: ${mig_img}
          command:
            - /bin/sh
            - -c
            - 'set -eu; if [ -x /usr/local/bin/fdai-run-migrations.sh ]; then exec /usr/local/bin/fdai-run-migrations.sh; fi; psql "\$FDAI_DATABASE_URL" -v ON_ERROR_STOP=1 -q -f /tmp/fdai-migrations.sql; TABLE_COUNT="\$(psql "\$FDAI_DATABASE_URL" -tAc "SELECT count(*) FROM information_schema.tables WHERE table_schema = '\''public'\'';")"; echo "[fdai-pg-migrator] public_tables=\${TABLE_COUNT}"; echo "\$TABLE_COUNT" | grep -Eq "^[1-9][0-9]*\$"'
          securityContext:
            allowPrivilegeEscalation: false
            capabilities:
              drop:
                - ALL
          env:
            - name: FDAI_DATABASE_URL
              valueFrom:
                secretKeyRef:
                  name: fdai-db-secret
                  key: FDAI_DATABASE_URL
EOF
  if ! kubectl -n "$K8S_NAMESPACE" wait --for=condition=complete job/fdai-update-migrate --timeout=300s >/dev/null 2>&1; then
    echo "ERROR: AKS DB migration job failed. Aborting before workload rollout." >&2
    kubectl -n "$K8S_NAMESPACE" logs job/fdai-update-migrate >&2 2>/dev/null || true
    kubectl -n "$K8S_NAMESPACE" delete job fdai-update-migrate --ignore-not-found >/dev/null 2>&1 || true
    exit 1
  fi
  kubectl -n "$K8S_NAMESPACE" delete job fdai-update-migrate --ignore-not-found >/dev/null 2>&1 || true
  echo "[update-console-azure] AKS DB migration job succeeded."
}

if [[ "$SKIP_MIGRATIONS" -eq 0 ]]; then
  if [[ -n "$MIGRATOR_IMAGE_REF" ]]; then
    if [[ "$RUNTIME" == "aca" ]]; then
      run_aca_migration_job "$MIGRATOR_IMAGE_REF"
    else
      run_aks_migration_job "$MIGRATOR_IMAGE_REF"
    fi
  else
    echo "[update-console-azure] NOTE: release '${RESOLVED_VERSION}' has no prebuilt fdai-pg-migrator image; skipping automated DB migration."
  fi
else
  echo "[update-console-azure] Skipping DB migrations (--skip-migrations)."
fi

# ---------------------------------------------------------------------------
# Step 6: Sequential rollout + independent readback + automatic rollback
# ---------------------------------------------------------------------------
UPDATED_COMPONENTS=()

rollback_updated_components() {
  if [[ "${#UPDATED_COMPONENTS[@]}" -eq 0 ]]; then
    return 0
  fi
  echo "[update-console-azure] ROLLBACK: restoring previous images for: ${UPDATED_COMPONENTS[*]}..." >&2
  local i comp app prev_img k8s_c
  for (( i=${#UPDATED_COMPONENTS[@]}-1; i>=0; i-- )); do
    comp="${UPDATED_COMPONENTS[$i]}"
    app="${APP_NAMES[$comp]}"
    prev_img="${CURRENT_IMAGES[$comp]}"
    echo "[update-console-azure] ROLLBACK: ${comp} (${app}) -> ${prev_img}" >&2
    if [[ "$RUNTIME" == "aca" ]]; then
      local c_args=()
      [[ -n "${APP_CONTAINER_NAMES[$comp]:-}" ]] && c_args=(--container-name "${APP_CONTAINER_NAMES[$comp]}")
      az containerapp update -g "$RG" -n "$app" --image "$prev_img" "${c_args[@]}" -o none >&2 || true
    else
      k8s_c="$(k8s_container_for_component "$comp")"
      kubectl -n "$K8S_NAMESPACE" set image "deployment/${app}" "${k8s_c}=${prev_img}" >/dev/null 2>&1 || true
      kubectl -n "$K8S_NAMESPACE" rollout status "deployment/${app}" --timeout=180s >&2 || true
    fi
  done
  echo "[update-console-azure] ROLLBACK completed." >&2
}

verify_component_readback() {
  local comp="$1"
  local app="${APP_NAMES[$comp]}"
  local expected_img="${TARGET_IMAGES[$comp]}"
  if [[ "$RUNTIME" == "aca" ]]; then
    local max_attempts="${FDAI_ACA_READBACK_MAX_ATTEMPTS:-36}"
    local sleep_secs="${FDAI_ACA_READBACK_INTERVAL_SECS:-5}"
    local attempt obs prov latest_rev ready_rev img_ok rev_obs rev_prov rev_run rev_err
    prov=""
    latest_rev=""
    ready_rev=""
    img_ok="no"
    for attempt in $(seq 1 "$max_attempts"); do
      obs="$(az containerapp show -g "$RG" -n "$app" --query properties -o json 2>/dev/null || true)"
      if [[ -n "$obs" ]] && jq -e --arg img "$expected_img" '
        .provisioningState == "Succeeded"
        and (.latestReadyRevisionName | type == "string" and length > 0)
        and (.latestRevisionName == .latestReadyRevisionName)
        and any(.template.containers[]?; .image == $img)
      ' <<<"$obs" >/dev/null 2>&1; then
        return 0
      fi

      prov="$(jq -r '.provisioningState // ""' <<<"$obs" 2>/dev/null || true)"
      latest_rev="$(jq -r '.latestRevisionName // ""' <<<"$obs" 2>/dev/null || true)"
      ready_rev="$(jq -r '.latestReadyRevisionName // ""' <<<"$obs" 2>/dev/null || true)"
      img_ok="$(jq -r --arg img "$expected_img" 'if any(.template.containers[]?; .image == $img) then "yes" else "no" end' <<<"$obs" 2>/dev/null || echo "no")"

      if [[ "$prov" == "Failed" || "$prov" == "Canceled" ]]; then
        echo "ERROR: ACA app '${app}' entered provisioningState=${prov} during rollout (latest=${latest_rev:-none}, ready=${ready_rev:-none})." >&2
        return 1
      fi

      if [[ -n "$latest_rev" && "$latest_rev" != "$ready_rev" ]]; then
        rev_obs="$(az containerapp revision show -g "$RG" -n "$app" --revision "$latest_rev" --query properties -o json 2>/dev/null || true)"
        rev_prov="$(jq -r '.provisioningState // ""' <<<"$rev_obs" 2>/dev/null || true)"
        rev_run="$(jq -r '.runningState // ""' <<<"$rev_obs" 2>/dev/null || true)"
        rev_err="$(jq -r '.provisioningError // .runningStateDetails // ""' <<<"$rev_obs" 2>/dev/null || true)"
        if [[ "$rev_prov" == "Failed" || "$rev_run" == "Failed" ]]; then
          echo "ERROR: ACA revision '${latest_rev}' failed for ${comp} (${app}): provisioning=${rev_prov}, running=${rev_run}${rev_err:+, detail=${rev_err}}." >&2
          return 1
        fi
      fi

      if [[ "$attempt" -lt "$max_attempts" ]]; then
        if [[ "$attempt" -eq 1 || $((attempt % 3)) -eq 0 ]]; then
          echo "[update-console-azure] Waiting for ACA revision readiness on ${comp} (${app}): provisioning=${prov:-unknown}, latest=${latest_rev:-none}, ready=${ready_rev:-none}, image_matched=${img_ok} (${attempt}/${max_attempts})..."
        fi
        sleep "$sleep_secs"
      fi
    done

    echo "ERROR: ACA readback timed out for ${comp} (${app}) after ${max_attempts} checks (provisioning=${prov:-unknown}, latest=${latest_rev:-none}, ready=${ready_rev:-none}, image_matched=${img_ok})." >&2
    return 1
  else
    kubectl -n "$K8S_NAMESPACE" rollout status "deployment/${app}" --timeout=240s >/dev/null 2>&1 || return 1
    local obs
    obs="$(kubectl -n "$K8S_NAMESPACE" get "deployment/${app}" -o json 2>/dev/null || true)"
    jq -e --arg img "$expected_img" '
      .status.observedGeneration == .metadata.generation
      and (.status.availableReplicas // 0) > 0
      and (.status.availableReplicas // 0) == (.spec.replicas // 1)
      and any(.spec.template.spec.containers[]?; .image == $img)
    ' <<<"$obs" >/dev/null 2>&1
  fi
}

verify_console_live_health() {
  [[ "$VERIFY_LIVE" -eq 1 ]] || return 0
  [[ "${COMP_SELECTED[console-v1]:-0}" == "1" ]] || return 0
  [[ "$RUNTIME" == "aca" && -n "$CONSOLE_FQDN" ]] || return 0

  if [[ "${CONSOLE_INGRESS_EXTERNAL,,}" == "false" || "${ACA_ENV_INTERNAL,,}" == "true" ]]; then
    echo "[update-console-azure] Full-private ACA (internal environment/ingress) ARM readiness verified; skipping external HTTPS probe."
    return 0
  fi

  echo "[update-console-azure] Verifying live console readiness at https://${CONSOLE_FQDN}..."
  local attempt qh qr
  for attempt in $(seq 1 12); do
    qh="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/healthz" 2>/dev/null || echo 000)"
    qr="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/readyz" 2>/dev/null || echo 000)"
    if [[ "$qh" == "200" && "$qr" == "200" ]]; then
      echo "[update-console-azure] Console live health verified (/healthz=200, /readyz=200)."
      return 0
    fi
    if [[ "$qh" == "403" && "${CONSOLE_INGRESS_IP_RESTRICTED:-0}" -eq 1 ]]; then
      echo "[update-console-azure] Console ingress returned 403 (IP-restricted ingress rules configured); accepting ARM readback."
      return 0
    fi
    sleep 5
  done
  echo "ERROR: Console live health check failed after rollout (https://${CONSOLE_FQDN}: /healthz=${qh}, /readyz=${qr})." >&2
  return 1
}

for comp in "${SELECTED_COMPONENTS[@]}"; do
  app="${APP_NAMES[$comp]}"
  tgt_img="${TARGET_IMAGES[$comp]}"
  echo "[update-console-azure] Rolling out ${comp} (${app}) -> ${tgt_img}..."
  # Record component BEFORE mutation so a failed/partial update is also rolled back.
  UPDATED_COMPONENTS+=("$comp")
  if [[ "$RUNTIME" == "aca" ]]; then
    c_args=()
    [[ -n "${APP_CONTAINER_NAMES[$comp]:-}" ]] && c_args=(--container-name "${APP_CONTAINER_NAMES[$comp]}")
    if ! az containerapp update -g "$RG" -n "$app" --image "$tgt_img" "${c_args[@]}" -o none; then
      echo "ERROR: failed to update ACA app '${app}'." >&2
      rollback_updated_components
      exit 1
    fi
  else
    k8s_c="$(k8s_container_for_component "$comp")"
    if ! kubectl -n "$K8S_NAMESPACE" set image "deployment/${app}" "${k8s_c}=${tgt_img}" >/dev/null; then
      echo "ERROR: failed to update AKS deployment '${app}'." >&2
      rollback_updated_components
      exit 1
    fi
  fi

  if ! verify_component_readback "$comp"; then
    echo "ERROR: independent readback verification failed for ${comp} (${app})." >&2
    rollback_updated_components
    exit 1
  fi
  echo "[update-console-azure] Verified ${comp} (${app}) on ${tgt_img}."
done

if ! verify_console_live_health; then
  rollback_updated_components
  exit 1
fi

echo ""
echo "[update-console-azure] READY: updated ${RG} (${RUNTIME^^}) -> release ${RESOLVED_VERSION} (${SELECTED_COMPONENTS[*]})."
if [[ -n "$CONSOLE_FQDN" ]]; then
  echo "[update-console-azure] Console URL: https://${CONSOLE_FQDN}"
fi
