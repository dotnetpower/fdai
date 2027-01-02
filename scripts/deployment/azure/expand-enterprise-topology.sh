#!/usr/bin/env bash
# Incremental Enterprise workload topology expansion for an existing Lite FDAI installation.
#
# Enforces FDAI Constitution Principle 7 & 9 (Executor Privilege Separation):
# - Creates a dedicated user-assigned Managed Identity (`uami-fdai-executor`) strictly
#   separate from `uami-core` and `uami-console`.
# - Never silently grants subscription-wide Azure write RBAC. Role assignments require
#   explicit Owner approval via `--approve-executor-rbac --executor-scope <arm-scope>`.
# - Idempotently provisions incremental workloads, CronJobs, ClamAV sidecar, DB/control-token
#   secrets (Key Vault references with each workload's own identity, or ARM stdin / existing K8s
#   Secrets of an installation without a vault — zero argv secrets), and internal routing.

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
EDITION="full-enterprise"
RG=""
SUBSCRIPTION_ID=""
REGION=""
ACR_LOGIN=""
IMAGE_TAG="${FDAI_RELEASE_VERSION:-latest}"
ENV_NAME=""
AKS_CLUSTER=""
K8S_NAMESPACE="fdai"
CA_CORE_NAME=""
CA_OPERATOR_NAME=""
UAMI_EXECUTOR_NAME="uami-fdai-executor"
UAMI_INGESTION_NAME="uami-fdai-ingestion"
CLAMAV_IMAGE="${FDAI_CLAMAV_IMAGE:-}"
CLAMAV_IMAGE_EXPLICIT=0
[[ -n "$CLAMAV_IMAGE" ]] && CLAMAV_IMAGE_EXPLICIT=1
APPROVE_EXECUTOR_RBAC=0
EXECUTOR_SCOPE=""
EXECUTOR_ROLE="Reader"
# The release that the installation runs also has the image of the executor. The key is the public half that
# update-console-azure.sh uses for the same Release Hub.
OFFICIAL_HUB_URL="https://hub.msfdai.com"
OFFICIAL_HUB_PUBLIC_KEY_B64="jT2wdTLfB1nXCKVoythUVr0vk1hga6iGmS/3sfMX5YU="
RELEASE_HUB_URL="${FDAI_RELEASE_HUB_URL:-$OFFICIAL_HUB_URL}"
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: scripts/deployment/azure/expand-enterprise-topology.sh \
  --resource-group <existing-rg> \
  --edition standard-sre|full-enterprise \
  [--runtime aca|aks] \
  [--subscription <subscription-id>] \
  [--acr-login <acr.azurecr.io>] \
  [--image-tag <version>] \
  [--release-hub-url <https://release-hub>] \
  [--clamav-image <acr/repo@sha256:...>] \
  [--env-name <aca-env>] \
  [--aks-cluster <name> --k8s-namespace <ns>] \
  [--approve-executor-rbac --executor-scope <arm-scope> --executor-role <role>] \
  [--dry-run]
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --runtime) RUNTIME="$2"; shift 2 ;;
    --edition) EDITION="$2"; shift 2 ;;
    --resource-group|-g) RG="$2"; shift 2 ;;
    --subscription|-s) SUBSCRIPTION_ID="$2"; shift 2 ;;
    --region|-l) REGION="$2"; shift 2 ;;
    --acr-login) ACR_LOGIN="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; shift 2 ;;
    --release-hub-url) RELEASE_HUB_URL="$2"; shift 2 ;;
    --clamav-image) CLAMAV_IMAGE="$2"; CLAMAV_IMAGE_EXPLICIT=1; shift 2 ;;
    --env-name) ENV_NAME="$2"; shift 2 ;;
    --aks-cluster) AKS_CLUSTER="$2"; shift 2 ;;
    --k8s-namespace) K8S_NAMESPACE="$2"; shift 2 ;;
    --ca-core-name) CA_CORE_NAME="$2"; shift 2 ;;
    --ca-operator-name) CA_OPERATOR_NAME="$2"; shift 2 ;;
    --uami-executor-name) UAMI_EXECUTOR_NAME="$2"; shift 2 ;;
    --uami-ingestion-name) UAMI_INGESTION_NAME="$2"; shift 2 ;;
    --approve-executor-rbac) APPROVE_EXECUTOR_RBAC=1; shift ;;
    --executor-scope) EXECUTOR_SCOPE="$2"; shift 2 ;;
    --executor-role) EXECUTOR_ROLE="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

case "$RUNTIME" in
  aca|container-apps) RUNTIME="aca" ;;
  aks) RUNTIME="aks" ;;
  *) echo "ERROR: --runtime must be aca or aks, got '$RUNTIME'" >&2; exit 2 ;;
esac

case "$EDITION" in
  standard|standard-sre)
    EDITION="standard-sre"
    WORKLOADS=("isolated-executor")
    JOBS=("canary")
    ;;
  enterprise|full|full-enterprise)
    EDITION="full-enterprise"
    WORKLOADS=("isolated-executor" "document-ingestion-api" "document-processing-worker")
    JOBS=("canary" "cost-collector")
    ;;
  *)
    echo "ERROR: --edition must be standard-sre or full-enterprise for topology expansion, got '$EDITION'" >&2
    exit 2
    ;;
esac

if [[ -z "$RG" || ! "$RG" =~ ^[A-Za-z0-9._()-]{1,90}$ ]]; then
  echo "ERROR: valid --resource-group is required." >&2
  exit 2
fi
if [[ "$APPROVE_EXECUTOR_RBAC" -eq 1 && -z "$EXECUTOR_SCOPE" ]]; then
  echo "ERROR: --approve-executor-rbac requires an explicit --executor-scope (never silent subscription-wide mutation)." >&2
  exit 2
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "[expand-enterprise-topology] DRY RUN (no Azure resources mutated)"
  echo "  runtime              : ${RUNTIME}"
  echo "  resource_group       : ${RG}"
  echo "  target_edition       : ${EDITION}"
  echo "  dedicated_identities : ${UAMI_EXECUTOR_NAME} (isolated-executor only)$([[ "$EDITION" == "full-enterprise" ]] && echo ", ${UAMI_INGESTION_NAME}")"
  echo "  added_workloads      : ${WORKLOADS[*]}$([[ "$EDITION" == "full-enterprise" ]] && echo " (+ClamAV sidecar)")"
  echo "  added_jobs           : ${JOBS[*]}"
  echo "  wiring               : propagates DB/control-token secrets via ARM stdin / K8s Secrets + links Executor/Ingestion URLs back to Core & Operator"
  echo "  executor_rbac        : $([[ "$APPROVE_EXECUTOR_RBAC" -eq 1 ]] && echo "explicit scope=${EXECUTOR_SCOPE} role=${EXECUTOR_ROLE}" || echo "deferred (manual Owner review required; zero silent mutation RBAC)")"
  exit 0
fi

for bin in az jq; do
  if ! command -v "$bin" >/dev/null 2>&1; then
    echo "ERROR: required tool '$bin' is not installed." >&2
    exit 2
  fi
done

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
_rg_rc=0
_RG_LOCATION="$(az_read group show -n "$RG" --query location -o tsv)" || _rg_rc=$?
if [[ "$_rg_rc" -eq 3 ]]; then
  echo "ERROR: resource group '$RG' does not exist." >&2
  exit 2
elif [[ "$_rg_rc" -ne 0 || -z "$_RG_LOCATION" ]]; then
  echo "ERROR: could not read resource group '$RG' location (refusing to guess region)." >&2
  exit 1
fi
REGION="${REGION:-$_RG_LOCATION}"
if [[ -z "$ACR_LOGIN" ]]; then
  ACR_LOGIN="$(az acr list -g "$RG" --query '[0].loginServer' -o tsv)"
fi
if [[ -z "$ACR_LOGIN" ]]; then
  echo "ERROR: could not discover ACR in '${RG}'; pass --acr-login." >&2
  exit 2
fi
ACR_INFO_JSON="$(az acr list -g "$RG" -o json | jq -c --arg login "$ACR_LOGIN" '[.[] | select(.loginServer == $login)][0] // {}')"
ACR_ID="$(jq -r '.id // empty' <<<"$ACR_INFO_JSON")"
ACR_NAME="$(jq -r '.name // empty' <<<"$ACR_INFO_JSON")"
ACR_PUBLIC_ACCESS="$(jq -r '.publicNetworkAccess // "Enabled"' <<<"$ACR_INFO_JSON")"

# Auto-discover existing ACA / AKS resource names when not explicitly passed
ENV_DEFAULT_DOMAIN=""
if [[ "$RUNTIME" == "aca" ]]; then
  if [[ -z "$ENV_NAME" ]]; then
    ENV_NAME="$(az containerapp env list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
    ENV_NAME="${ENV_NAME:-cae-fdai-console}"
  fi
  ENV_DEFAULT_DOMAIN="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.defaultDomain -o tsv 2>/dev/null || true)"
  APPS_JSON="$(az containerapp list -g "$RG" -o json 2>/dev/null || echo '[]')"
  if [[ -z "$CA_CORE_NAME" ]]; then
    CA_CORE_NAME="$(jq -r '([.[] | select(any(.properties.template.containers[]?; (.image // "") | test("fdai-core-control-plane|core-control-plane"; "i")))] | .[0].name) // ([.[] | select(.name | test("core"; "i"))] | .[0].name) // "ca-fdai-core"' <<<"$APPS_JSON")"
  fi
  if [[ -z "$CA_OPERATOR_NAME" ]]; then
    CA_OPERATOR_NAME="$(jq -r '([.[] | select(any(.properties.template.containers[]?; (.image // "") | test("fdai-operator-service|operator-service"; "i")))] | .[0].name) // ([.[] | select(.name | test("operator|ops"; "i"))] | .[0].name) // "ca-fdai-operator-api"' <<<"$APPS_JSON")"
  fi
else
  if [[ -z "$AKS_CLUSTER" ]]; then
    AKS_CLUSTER="$(az aks list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
    AKS_CLUSTER="${AKS_CLUSTER:-aks-fdai}"
  fi
fi

# Resolve ClamAV sidecar image cleanly (prefer customer ACR mirror; fail closed in private ACR mode on external Docker Hub)
if [[ "$EDITION" == "full-enterprise" ]]; then
  if [[ "$CLAMAV_IMAGE_EXPLICIT" -eq 0 ]]; then
    if [[ -n "$ACR_NAME" ]] && az acr repository show-tags -n "$ACR_NAME" --repository fdai-clamav -o tsv </dev/null 2>/dev/null | grep -qx "stable"; then
      CLAMAV_IMAGE="${ACR_LOGIN}/fdai-clamav:stable"
    elif [[ "${ACR_PUBLIC_ACCESS,,}" == "disabled" ]]; then
      echo "ERROR: private ACR '${ACR_LOGIN}' detected and no mirrored 'fdai-clamav:stable' image was found. Mirror a digest-pinned ClamAV image into '${ACR_LOGIN}' and pass --clamav-image <acr/repo@sha256:...> (refusing unpinned Docker Hub pull in private mode)." >&2
      exit 2
    else
      echo "ERROR: --clamav-image (or FDAI_CLAMAV_IMAGE) with an ACR mirror or digest-pinned image reference (e.g. ${ACR_LOGIN}/fdai-clamav@sha256:...) is required for full-enterprise expansion (refusing unpinned Docker Hub 'clamav/clamav:stable')." >&2
      exit 2
    fi
  elif [[ "${ACR_PUBLIC_ACCESS,,}" == "disabled" && "$CLAMAV_IMAGE" != "${ACR_LOGIN}/"* ]]; then
    echo "ERROR: private ACR mode requires --clamav-image to reside inside '${ACR_LOGIN}/...' (got '${CLAMAV_IMAGE}')." >&2
    exit 2
  fi
fi

# W3-3: refuse to expand while DB-secret holders disagree on the database (split-brain after a
# partial migrate-db-to-managed.sh cutover) or while a migration write freeze is in progress, so
# new Enterprise workloads never start writing to a different database than Core.
verify_db_secret_consistency() {
  [[ "$RUNTIME" == "aca" ]] || return 0
  local holders jobs_json name kind url raw host core_host="" bad=0
  holders="$(jq -r '.[]? | select(any(.properties.configuration.secrets[]?; .name == "fdai-database-url")) | "app:\(.name)"' <<<"$APPS_JSON")"
  jobs_json="$(az_read containerapp job list -g "$RG" -o json)" || {
    [[ $? -eq 3 ]] && jobs_json="[]" || { echo "ERROR: could not list Container Apps Jobs in '${RG}'." >&2; return 1; }
  }
  holders+=$'\n'"$(jq -r '.[]? | select(any(.properties.configuration.secrets[]?; .name == "fdai-database-url")) | "job:\(.name)"' <<<"${jobs_json:-[]}")"
  while read -r kind_name; do
    [[ -n "$kind_name" ]] || continue
    kind="${kind_name%%:*}"; name="${kind_name#*:}"
    if [[ "$kind" == "app" ]]; then
      url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${name}/listSecrets?api-version=2025-01-01"
    else
      url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${name}/listSecrets?api-version=2025-01-01"
    fi
    if ! raw="$(az_retry rest --method post --uri "$url" --query 'value' -o json)" || ! jq -e 'type == "array"' <<<"$raw" >/dev/null 2>&1; then
      echo "ERROR: could not read secrets of ${kind} '${name}' to verify database consistency." >&2
      return 1
    fi
    host="$(jq -r '.[] | select(.name == "fdai-database-url") | .value // ""' <<<"$raw")"
    host="${host#*://}"; host="${host##*@}"; host="${host%%[:/?]*}"; host="${host,,}"
    if [[ "$name" == "$CA_CORE_NAME" ]]; then
      core_host="$host"
    fi
    printf '%s\t%s\n' "$name" "$host"
  done <<<"$holders" > "${_DBC_FILE:=$(mktemp)}"
  [[ -n "$core_host" ]] || { echo "ERROR: Core app '${CA_CORE_NAME}' has no fdai-database-url secret." >&2; rm -f "$_DBC_FILE"; return 1; }
  while IFS=$'\t' read -r name host; do
    if [[ "$host" != "$core_host" ]]; then
      echo "ERROR: '${name}' uses database host '${host:-<empty>}' but Core uses '${core_host}' (split database; finish or roll back migrate-db-to-managed.sh first)." >&2
      bad=1
    fi
  done < "$_DBC_FILE"
  rm -f "$_DBC_FILE"
  local frozen
  frozen="$(az_read containerapp revision list -g "$RG" -n "$CA_CORE_NAME" --query "[?properties.active].name" -o tsv)" || return 1
  if [[ -z "$frozen" ]]; then
    echo "ERROR: Core app '${CA_CORE_NAME}' has no active revision (a migrate-db-to-managed.sh write freeze may be in progress)." >&2
    bad=1
  fi
  return "$bad"
}

if [[ "$RUNTIME" == "aca" ]]; then
  verify_db_secret_consistency || exit 1
fi

# Copies the executor of the signed release into the registry of this installation, unless it is there. A
# private registry copies it too, because Azure does the copy and not this computer.
import_executor_image() {
  local repo="fdai-isolated-executor" helper="${FDAI_ENROLLMENT_HELPER:-fdai-hub}" key release digest registry
  [[ -n "$ACR_NAME" && "$IMAGE_TAG" != "latest" ]] || return 0
  if az acr repository show-tags -n "$ACR_NAME" --repository "$repo" -o tsv </dev/null 2>/dev/null | grep -qxF "$IMAGE_TAG"; then
    return 0
  fi
  if ! command -v "$helper" >/dev/null 2>&1; then
    echo "[expand-enterprise-topology] NOTE: '${helper}' was not found, so '${ACR_LOGIN}/${repo}:${IMAGE_TAG}' must already exist." >&2
    return 0
  fi
  key="${FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64:-}"
  [[ -n "$key" || "${RELEASE_HUB_URL%/}" != "$OFFICIAL_HUB_URL" ]] || key="$OFFICIAL_HUB_PUBLIC_KEY_B64"
  if ! release="$(FDAI_CUSTOMER_RELEASE_HUB_ORIGIN="$RELEASE_HUB_URL" FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64="$key" \
    "$helper" verify-installation-release "$RELEASE_HUB_URL" all "$IMAGE_TAG" </dev/null)"; then
    echo "ERROR: could not read version ${IMAGE_TAG} from ${RELEASE_HUB_URL}. Nothing was changed." >&2
    return 1
  fi
  digest="$(jq -r '.images["isolated-executor"] // empty' <<<"$release")"
  registry="$(jq -r '.registry // empty' <<<"$release")"
  if [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ || -z "$registry" ]]; then
    echo "ERROR: version ${IMAGE_TAG} has no image of the executor, and '${ACR_LOGIN}' has none either. Update FDAI and '${helper}' first, and pass the new version with --image-tag. Nothing was changed." >&2
    return 1
  fi
  fdai_check_image_signatures expand-enterprise-topology "$IMAGE_TAG" "$registry" "${repo}@${digest}" || return 1
  az_retry acr import -n "$ACR_NAME" --source "${registry}/${repo}@${digest}" -t "${repo}:${IMAGE_TAG}" --force -o none || {
    echo "ERROR: could not copy the executor of version ${IMAGE_TAG} into '${ACR_LOGIN}'." >&2
    return 1
  }
  echo "[expand-enterprise-topology] Copied the executor of version ${IMAGE_TAG} into ${ACR_LOGIN}."
  fdai_copy_image_signatures expand-enterprise-topology "$ACR_NAME" "$registry" "${repo}@${digest}"
}
import_executor_image || exit 1

# 1. Provision dedicated UAMI for isolated-executor (strictly separated from uami-core / uami-console)
az identity create -g "$RG" -n "$UAMI_EXECUTOR_NAME" -l "$REGION" -o none
UAMI_EXEC_ID="$(az identity show -g "$RG" -n "$UAMI_EXECUTOR_NAME" --query id -o tsv)"
UAMI_EXEC_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_EXECUTOR_NAME" --query principalId -o tsv)"
UAMI_EXEC_CLIENT="$(az identity show -g "$RG" -n "$UAMI_EXECUTOR_NAME" --query clientId -o tsv)"
if [[ -n "$ACR_ID" ]]; then
  az role assignment create --assignee-object-id "$UAMI_EXEC_PRINCIPAL" --assignee-principal-type ServicePrincipal \
    --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
fi

if [[ "$APPROVE_EXECUTOR_RBAC" -eq 1 ]]; then
  az role assignment create --assignee-object-id "$UAMI_EXEC_PRINCIPAL" --assignee-principal-type ServicePrincipal \
    --role "$EXECUTOR_ROLE" --scope "$EXECUTOR_SCOPE" -o none
else
  echo "[expand-enterprise-topology] NOTE: No Azure mutation RBAC was assigned to '${UAMI_EXECUTOR_NAME}'."
  echo "  Review and run explicitly as Owner when ready for governed execution:"
  echo "  az role assignment create --assignee-object-id ${UAMI_EXEC_PRINCIPAL} --assignee-principal-type ServicePrincipal --role 'Tag Contributor' --scope <target-arm-scope>"
  echo "  'Tag Contributor' covers tag changes. Other changes need a role for their resource type, such as"
  echo "  'Storage Account Contributor', 'Virtual Machine Contributor', 'Network Contributor' for security groups, or"
  echo "  'SQL Security Manager' for database encryption. Grant it only where FDAI may change something."
  echo "  Add 'Reader' on the resource group, so that a failed change also shows the reason that Azure gives."
  echo "  Turning on Azure RBAC for a key vault also needs 'Role Based Access Control Administrator' on that vault."
fi

if [[ "$EDITION" == "full-enterprise" ]]; then
  az identity create -g "$RG" -n "$UAMI_INGESTION_NAME" -l "$REGION" -o none
  UAMI_ING_ID="$(az identity show -g "$RG" -n "$UAMI_INGESTION_NAME" --query id -o tsv)"
  UAMI_ING_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_INGESTION_NAME" --query principalId -o tsv)"
  UAMI_ING_CLIENT="$(az identity show -g "$RG" -n "$UAMI_INGESTION_NAME" --query clientId -o tsv)"
  if [[ -n "$ACR_ID" ]]; then
    az role assignment create --assignee-object-id "$UAMI_ING_PRINCIPAL" --assignee-principal-type ServicePrincipal \
      --role AcrPull --scope "$ACR_ID" -o none 2>/dev/null || true
  fi
fi

# When Core reads its secrets from Key Vault, the new workloads read the same vault, each with its own
# identity. Otherwise FDAI_KV_NAME stays empty and they use copies, like the rest of that installation.
if [[ "$RUNTIME" == "aca" ]]; then
  _kv_refs="$(jq -c --arg n "$CA_CORE_NAME" '[.[]? | select(.name == $n)][0] // {}' <<<"$APPS_JSON")"
else
  az aks get-credentials -g "$RG" -n "${AKS_CLUSTER:-aks-fdai}" --overwrite-existing >/dev/null
  _kv_refs="$(fdai_kv_aks_classes "$K8S_NAMESPACE")" || exit 1
fi
_kv_rc=0
fdai_kv_load_from_refs "$_kv_refs" || _kv_rc=$?
if [[ "$_kv_rc" -eq 0 ]]; then
  _kv_grants=("${UAMI_EXEC_PRINCIPAL}|fdai-database-url" "${UAMI_EXEC_PRINCIPAL}|operator-control-token")
  if [[ "$EDITION" == "full-enterprise" ]]; then
    _kv_grants+=("${UAMI_ING_PRINCIPAL}|fdai-database-url" "${UAMI_ING_PRINCIPAL}|operator-control-token")
  fi
  if ! fdai_kv_ensure_grants "${_kv_grants[@]}"; then
    echo "ERROR: the new workload identities cannot read Key Vault '${FDAI_KV_NAME}' yet. An administrator can run:" >&2
    fdai_kv_print_grant_commands "${_kv_grants[@]}" >&2
    exit 1
  fi
elif [[ "$_kv_rc" -ne 3 ]]; then
  echo "ERROR: could not read the Key Vault that the installed Core uses (refusing to continue)." >&2
  exit 1
fi

# CA certificate of a self-hosted database; empty for a managed one.
if [[ "$RUNTIME" == "aca" ]]; then
  PG_CA_PEM=""
  if jq -e --arg n "$FDAI_PG_CA_NAME" --arg core "$CA_CORE_NAME" \
    'any(.[]? | select(.name == $core) | .properties.configuration.secrets[]?; .name == $n)' <<<"$APPS_JSON" >/dev/null; then
    PG_CA_PEM="$(az_read containerapp secret show -g "$RG" -n "$CA_CORE_NAME" --secret-name "$FDAI_PG_CA_NAME" -o json | jq -r '.value // empty')"
  fi
else
  PG_CA_PEM="$(fdai_pg_tls_aks_ca "$K8S_NAMESPACE")"
fi

# Helper: resolve internal HTTPS ACA URL using environment default domain
aca_internal_https_url() {
  local app="$1"
  if [[ -n "${ENV_DEFAULT_DOMAIN:-}" ]]; then
    printf 'https://%s.internal.%s' "$app" "$ENV_DEFAULT_DOMAIN"
  else
    printf 'https://%s' "$app"
  fi
}

# Helper: read Core shared secrets fail-closed (never silently fall back to empty array)
# read_core_shared_secrets <identity that reads Key Vault references>
read_core_shared_secrets() {
  local core_list_url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME}/listSecrets?api-version=2025-01-01"
  local raw filtered
  if ! raw="$(az rest --method post --uri "$core_list_url" --query 'value' -o json 2>/dev/null)" || ! jq -e 'type == "array"' <<<"$raw" >/dev/null 2>&1; then
    echo "ERROR: could not read secrets from '${CA_CORE_NAME}' via listSecrets (refusing to deploy workload without DB/control-token secrets)." >&2
    return 1
  fi
  filtered="$(jq -c --arg id "$1" '[.[] | select(.name == "fdai-database-url" or .name == "operator-control-token")
    | if (.keyVaultUrl // "") != "" then {name, keyVaultUrl, identity:$id} else . end]' <<<"$raw")"
  if [[ "$(jq 'length' <<<"$filtered")" -lt 2 ]]; then
    echo "ERROR: '${CA_CORE_NAME}' is missing required 'fdai-database-url' or 'operator-control-token' secret." >&2
    return 1
  fi
  printf '%s' "$filtered"
}

# Only Core may start work in the executor, so the two share a token that no other service has. It is
# created once, and later runs keep it.
EXECUTOR_TOKEN_NAME="executor-dispatch-token"
ensure_aca_executor_token() {
  local core_id="/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CORE_NAME}" secrets merged
  secrets="$(az_retry rest --method post --uri "${ARM}${core_id}/listSecrets?api-version=2025-01-01" --query 'value' -o json)" \
    && jq -e 'type == "array" and length > 0' <<<"$secrets" >/dev/null || {
      echo "ERROR: could not read secrets from '${CA_CORE_NAME}' to set up the executor token." >&2; return 1; }
  EXECUTOR_TOKEN="$(jq -r --arg n "$EXECUTOR_TOKEN_NAME" '.[] | select(.name == $n) | .value // empty' <<<"$secrets")"
  [[ -z "$EXECUTOR_TOKEN" ]] || return 0
  EXECUTOR_TOKEN="$(openssl rand -hex 32)"
  merged="$(fdai_kv_strip_ref_values <<<"$secrets" | EXECUTOR_TOKEN="$EXECUTOR_TOKEN" jq -c --arg n "$EXECUTOR_TOKEN_NAME" \
    'map(select(.name != $n)) + [{name:$n, value:env.EXECUTOR_TOKEN}]')" || return 1
  fdai_aca_patch_secrets "$core_id" "$merged"
}

# Sends an app or job definition from standard input and waits for the result. Azure checks secret references
# and pulls the images only after it accepted the request, so both can still be refused and are sent again.
put_aca_definition() {
  fdai_aca_send_with_refs PUT "/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/$1"
}

# Helper: idempotent ACA internal workload upsert with shared DB & control-token secrets via ARM stdin
upsert_aca_internal_app() {
  local app_name="$1" image="$2" port="$3" uami_id="$4" cpu="$5" mem="$6" env_json="$7" sidecar_json="${8:-[]}"
  local env_id secrets_json
  env_id="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)"
  secrets_json="$(read_core_shared_secrets "$uami_id")" || return 1
  if [[ "$app_name" == "ca-fdai-executor" ]]; then
    secrets_json="$(EXECUTOR_TOKEN="$EXECUTOR_TOKEN" jq -c --arg n "$EXECUTOR_TOKEN_NAME" \
      '. + [{name:$n, value:env.EXECUTOR_TOKEN}]' <<<"$secrets_json")" || return 1
  fi
  jq -cn \
    --arg loc "$REGION" --arg uami "$uami_id" --arg envId "$env_id" \
    --arg reg "$ACR_LOGIN" --arg name "$app_name" --arg img "$image" \
    --argjson port "$port" --argjson cpu "$cpu" --arg mem "$mem" \
    --argjson secrets "$secrets_json" --argjson envs "$env_json" --argjson sidecars "$sidecar_json" '
    {
      location: $loc,
      identity: { type: "UserAssigned", userAssignedIdentities: { ($uami): {} } },
      properties: {
        environmentId: $envId,
        configuration: {
          activeRevisionsMode: "Single",
          ingress: { external: false, targetPort: $port, allowInsecure: false },
          registries: [{ server: $reg, identity: $uami }],
          secrets: $secrets
        },
        template: {
          scale: { minReplicas: 1, maxReplicas: 2 },
          containers: ([{
            name: $name,
            image: $img,
            resources: { cpu: $cpu, memory: $mem },
            env: $envs
          }] + $sidecars)
        }
      }
    }' | fdai_pg_tls_aca_mount "$PG_CA_PEM" | put_aca_definition "containerApps/${app_name}"
}

upsert_aca_cron_job() {
  local job_name="$1" image="$2" cron="$3" uami_id="$4" cmd_arg="$5"
  local env_id secrets_json core_url
  env_id="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)"
  secrets_json="$(read_core_shared_secrets "$uami_id")" || return 1
  core_url="$(aca_internal_https_url "$CA_CORE_NAME")"
  jq -cn \
    --arg loc "$REGION" --arg uami "$uami_id" --arg envId "$env_id" \
    --arg reg "$ACR_LOGIN" --arg name "$job_name" --arg img "$image" \
    --arg cron "$cron" --arg arg "$cmd_arg" --arg core "$core_url" \
    --argjson secrets "$secrets_json" '
    {
      location: $loc,
      identity: { type: "UserAssigned", userAssignedIdentities: { ($uami): {} } },
      properties: {
        environmentId: $envId,
        configuration: {
          triggerType: "Schedule",
          replicaTimeout: 600,
          replicaRetryLimit: 1,
          scheduleTriggerConfig: { cronExpression: $cron, parallelism: 1, replicaCompletionCount: 1 },
          registries: [{ server: $reg, identity: $uami }],
          secrets: $secrets
        },
        template: {
          containers: [{
            name: $name,
            image: $img,
            args: [$arg],
            resources: { cpu: 0.25, memory: "0.5Gi" },
            env: [
              { name: "FDAI_DATABASE_URL", secretRef: "fdai-database-url" },
              { name: "FDAI_STATE_STORE_DSN", secretRef: "fdai-database-url" },
              { name: "FDAI_OPERATOR_CONTROL_TOKEN", secretRef: "operator-control-token" },
              { name: "FDAI_CORE_URL", value: $core }
            ]
          }]
        }
      }
    }' | fdai_pg_tls_aca_mount "$PG_CA_PEM" | put_aca_definition "jobs/${job_name}"
}

# 2. Deploy incremental workloads + CronJobs + internal wiring
if [[ "$RUNTIME" == "aca" ]]; then
  CORE_HTTPS_URL="$(aca_internal_https_url "$CA_CORE_NAME")"
  OP_HTTPS_URL="$(aca_internal_https_url "$CA_OPERATOR_NAME")"
  EXEC_HTTPS_URL="$(aca_internal_https_url "ca-fdai-executor")"
  EXEC_ENV="$(jq -cn --arg client "$UAMI_EXEC_CLIENT" --arg core "$CORE_HTTPS_URL" --arg op "$OP_HTTPS_URL" '[
    {name:"HOST", value:"0.0.0.0"},
    {name:"FDAI_ISOLATED_EXECUTOR_PORT", value:"8013"},
    {name:"AZURE_CLIENT_ID", value:$client},
    {name:"FDAI_CORE_URL", value:$core},
    {name:"FDAI_OPERATOR_URL", value:$op},
    {name:"FDAI_DATABASE_URL", secretRef:"fdai-database-url"},
    {name:"FDAI_STATE_STORE_DSN", secretRef:"fdai-database-url"},
    {name:"FDAI_OPERATOR_CONTROL_TOKEN", secretRef:"operator-control-token"},
    {name:"FDAI_EXECUTOR_DISPATCH_TOKEN", secretRef:"executor-dispatch-token"}
  ]')"
  ensure_aca_executor_token || exit 1
  upsert_aca_internal_app "ca-fdai-executor" "${ACR_LOGIN}/fdai-isolated-executor:${IMAGE_TAG}" 8013 "$UAMI_EXEC_ID" 0.5 "1.0Gi" "$EXEC_ENV"
  upsert_aca_cron_job "caj-fdai-canary" "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "*/15 * * * *" "$UAMI_EXEC_ID" "canary"

  WIRE_ENVS=("FDAI_EXECUTOR_URL=${EXEC_HTTPS_URL}")
  if [[ "$EDITION" == "full-enterprise" ]]; then
    ING_HTTPS_URL="$(aca_internal_https_url "ca-fdai-ingestion")"
    ING_ENV="$(jq -cn --arg client "$UAMI_ING_CLIENT" --arg core "$CORE_HTTPS_URL" --arg op "$OP_HTTPS_URL" '[
      {name:"HOST", value:"0.0.0.0"},
      {name:"FDAI_DOCUMENT_INGESTION_API_PORT", value:"8011"},
      {name:"AZURE_CLIENT_ID", value:$client},
      {name:"FDAI_CORE_URL", value:$core},
      {name:"FDAI_OPERATOR_URL", value:$op},
      {name:"FDAI_DATABASE_URL", secretRef:"fdai-database-url"},
      {name:"FDAI_STATE_STORE_DSN", secretRef:"fdai-database-url"},
      {name:"FDAI_OPERATOR_CONTROL_TOKEN", secretRef:"operator-control-token"}
    ]')"
    WORKER_ENV="$(jq -cn --arg client "$UAMI_ING_CLIENT" --arg core "$CORE_HTTPS_URL" '[
      {name:"HOST", value:"0.0.0.0"},
      {name:"FDAI_DOCUMENT_PROCESSING_WORKER_PORT", value:"8012"},
      {name:"AZURE_CLIENT_ID", value:$client},
      {name:"FDAI_CORE_URL", value:$core},
      {name:"FDAI_CLAMAV_HOST", value:"127.0.0.1"},
      {name:"FDAI_CLAMAV_PORT", value:"3310"},
      {name:"FDAI_DATABASE_URL", secretRef:"fdai-database-url"},
      {name:"FDAI_STATE_STORE_DSN", secretRef:"fdai-database-url"},
      {name:"FDAI_OPERATOR_CONTROL_TOKEN", secretRef:"operator-control-token"}
    ]')"
    CLAMAV_SIDECAR="$(jq -cn --arg img "$CLAMAV_IMAGE" '[{name:"clamav", image:$img, resources:{cpu:0.5, memory:"1.5Gi"}}]')"
    upsert_aca_internal_app "ca-fdai-ingestion" "${ACR_LOGIN}/fdai-document-ingestion-api:${IMAGE_TAG}" 8011 "$UAMI_ING_ID" 0.5 "1.0Gi" "$ING_ENV"
    upsert_aca_internal_app "ca-fdai-doc-worker" "${ACR_LOGIN}/fdai-document-processing-worker:${IMAGE_TAG}" 8012 "$UAMI_ING_ID" 0.5 "1.5Gi" "$WORKER_ENV" "$CLAMAV_SIDECAR"
    upsert_aca_cron_job "caj-fdai-cost-collector" "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "0 * * * *" "$UAMI_ING_ID" "cost-collector"
    WIRE_ENVS+=("FDAI_DOCUMENT_INGESTION_URL=${ING_HTTPS_URL}")
  fi
  az_retry containerapp update -g "$RG" -n "$CA_CORE_NAME" --set-env-vars "${WIRE_ENVS[@]}" \
    "FDAI_EXECUTOR_DISPATCH_TOKEN=secretref:${EXECUTOR_TOKEN_NAME}" -o none
  unset EXECUTOR_TOKEN
  az_retry containerapp update -g "$RG" -n "$CA_OPERATOR_NAME" --set-env-vars "${WIRE_ENVS[@]}" -o none
else
  _TOPOLOGY_KEYS=(FDAI_DATABASE_URL FDAI_STATE_STORE_DSN FDAI_OPERATOR_CONTROL_TOKEN)
  _topology_values=()
  if [[ -n "$FDAI_KV_NAME" ]]; then
    for _key in "${_TOPOLOGY_KEYS[@]}"; do
      _val="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" "$_key" fdai-kv-core fdai-kv-operator)" \
        || { echo "ERROR: could not read the values that Core uses now from Kubernetes (${_key})." >&2; exit 1; }
      _topology_values+=("$_key" "$_val")
    done
    unset _val
    _kv_tenant="$(jq -r '[.items[]? | select(.metadata.name == "fdai-kv-core") | .spec.parameters.tenantId][0] // empty' <<<"$_kv_refs")"
  fi
  # prepare_topology_class <class> <client id>
  prepare_topology_class() {
    [[ -n "$FDAI_KV_NAME" ]] || return 0
    fdai_kv_aks_apply_class "$K8S_NAMESPACE" "$1" "$2" "$_kv_tenant" \
      fdai-database-url=FDAI_DATABASE_URL,FDAI_STATE_STORE_DSN operator-control-token=FDAI_OPERATOR_CONTROL_TOKEN
    fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" "$1" "${_topology_values[@]}"
  }
  # Applies the manifests from standard input. With Key Vault, the workloads mount <class> in place of the
  # shared Kubernetes Secrets.
  apply_topology_manifests() {
    local class="$1" doc docs
    if [[ -z "$FDAI_KV_NAME" ]]; then
      kubectl -n "$K8S_NAMESPACE" apply -f -
      return
    fi
    docs="$(kubectl -n "$K8S_NAMESPACE" create --dry-run=client -f - -o json | jq -c 'if .kind == "List" then .items[] else . end')" || return 1
    while IFS= read -r doc; do
      if jq -e '.kind == "Deployment" or .kind == "CronJob"' <<<"$doc" >/dev/null; then
        jq -c 'walk(if type == "object" and has("envFrom") then del(.envFrom) else . end)' <<<"$doc" \
          | fdai_kv_aks_attach "$class" "${_TOPOLOGY_KEYS[@]}" | fdai_pg_tls_aks_mount "$PG_CA_PEM"
      else
        printf '%s\n' "$doc"
      fi
    done <<<"$docs" | jq -cs '{apiVersion:"v1", kind:"List", items:.}' | kubectl -n "$K8S_NAMESPACE" apply -f -
  }
  # wait_topology_workload <deployment> <class>
  wait_topology_workload() {
    if [[ -n "$FDAI_KV_NAME" ]]; then
      fdai_kv_aks_converge "$K8S_NAMESPACE" "deployment/$1" "$2" "${_topology_values[@]}"
    else
      kubectl -n "$K8S_NAMESPACE" rollout status "deployment/$1" --timeout=240s
    fi
  }
  # The token that only Core and the executor share. See ensure_aca_executor_token.
  # fdai-ignore: fdai-ql/shell-hardcoded-creds reason=the name of the Kubernetes secret, not its value
  EXECUTOR_TOKEN_SECRET="fdai-executor-dispatch-secret"
  _token_rc=0
  _token_created=0
  fdai_kv_aks_secret_value "$K8S_NAMESPACE" "$EXECUTOR_TOKEN_SECRET" FDAI_EXECUTOR_DISPATCH_TOKEN >/dev/null || _token_rc=$?
  if [[ "$_token_rc" -eq 3 ]]; then
    openssl rand -hex 32 | jq -Rc --arg n "$EXECUTOR_TOKEN_SECRET" \
      '{apiVersion:"v1", kind:"Secret", metadata:{name:$n}, type:"Opaque", stringData:{FDAI_EXECUTOR_DISPATCH_TOKEN:.}}' \
      | kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null
    _token_created=1
  elif [[ "$_token_rc" -ne 0 ]]; then
    echo "ERROR: could not read the Kubernetes Secret '${EXECUTOR_TOKEN_SECRET}' (refusing to replace it)." >&2
    exit 1
  fi
  AKS_OIDC="$(az aks show -g "$RG" -n "${AKS_CLUSTER:-aks-fdai}" --query oidcIssuerProfile.issuerUrl -o tsv)"
  fdai_kv_aks_federate "$UAMI_EXECUTOR_NAME" "aks-${K8S_NAMESPACE}-executor" "$AKS_OIDC" "$K8S_NAMESPACE" fdai-executor-sa

  prepare_topology_class fdai-kv-executor "$UAMI_EXEC_CLIENT"
  apply_topology_manifests fdai-kv-executor <<EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-executor-sa
  annotations:
    azure.workload.identity/client-id: "${UAMI_EXEC_CLIENT}"
automountServiceAccountToken: false
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-isolated-executor
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-isolated-executor }
  template:
    metadata:
      labels:
        app: fdai-isolated-executor
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: fdai-executor-sa
      securityContext:
        runAsNonRoot: true
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: isolated-executor
          image: "${ACR_LOGIN}/fdai-isolated-executor:${IMAGE_TAG}"
          ports: [{ containerPort: 8013 }]
          resources:
            requests: { cpu: "200m", memory: "256Mi" }
            limits: { cpu: "1000m", memory: "1Gi" }
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities: { drop: ["ALL"] }
          volumeMounts:
            - { name: tmp, mountPath: /tmp }
          envFrom:
            - secretRef: { name: fdai-db-secret }
            - secretRef: { name: fdai-control-token-secret }
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_ISOLATED_EXECUTOR_PORT, value: "8013" }
            - name: FDAI_EXECUTOR_DISPATCH_TOKEN
              valueFrom:
                secretKeyRef: { name: ${EXECUTOR_TOKEN_SECRET}, key: FDAI_EXECUTOR_DISPATCH_TOKEN }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_EXEC_CLIENT}" }
            - { name: FDAI_CORE_URL, value: "http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" }
            - { name: FDAI_OPERATOR_URL, value: "http://fdai-operator-service.${K8S_NAMESPACE}.svc.cluster.local:8010" }
      volumes:
        - name: tmp
          emptyDir: {}
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-isolated-executor
spec:
  selector: { app: fdai-isolated-executor }
  ports: [{ port: 8013, targetPort: 8013 }]
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: fdai-executor-ingress
spec:
  podSelector:
    matchLabels: { app: fdai-isolated-executor }
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector: { matchLabels: { app: fdai-core-control-plane } }
        - podSelector: { matchLabels: { app: fdai-operator-service } }
        - podSelector: { matchLabels: { app: fdai-console-v1 } }
      ports: [{ protocol: TCP, port: 8013 }]
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: fdai-core-ingress-enterprise
spec:
  podSelector:
    matchLabels: { app: fdai-core-control-plane }
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector: { matchLabels: { app: fdai-isolated-executor } }
        - podSelector: { matchLabels: { app: fdai-document-ingestion-api } }
        - podSelector: { matchLabels: { app: fdai-document-processing-worker } }
        - podSelector: { matchLabels: { app: fdai-canary } }
        - podSelector: { matchLabels: { app: fdai-cost-collector } }
      ports: [{ protocol: TCP, port: 8014 }]
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: fdai-operator-ingress-enterprise
spec:
  podSelector:
    matchLabels: { app: fdai-operator-service }
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector: { matchLabels: { app: fdai-isolated-executor } }
        - podSelector: { matchLabels: { app: fdai-document-ingestion-api } }
      ports: [{ protocol: TCP, port: 8010 }]
---
apiVersion: batch/v1
kind: CronJob
metadata:
  name: fdai-canary
spec:
  schedule: "*/15 * * * *"
  jobTemplate:
    spec:
      template:
        metadata:
          labels:
            app: fdai-canary
            azure.workload.identity/use: "true"
        spec:
          serviceAccountName: fdai-executor-sa
          restartPolicy: OnFailure
          securityContext:
            runAsNonRoot: true
            seccompProfile:
              type: RuntimeDefault
          containers:
            - name: canary
              image: "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
              args: ["canary"]
              resources:
                requests: { cpu: "100m", memory: "128Mi" }
                limits: { cpu: "500m", memory: "512Mi" }
              securityContext:
                allowPrivilegeEscalation: false
                readOnlyRootFilesystem: true
                capabilities: { drop: ["ALL"] }
              volumeMounts:
                - { name: tmp, mountPath: /tmp }
              envFrom:
                - secretRef: { name: fdai-db-secret }
                - secretRef: { name: fdai-control-token-secret }
              env:
                - { name: FDAI_CORE_URL, value: "http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" }
          volumes:
            - name: tmp
              emptyDir: {}
EOF
  wait_topology_workload fdai-isolated-executor fdai-kv-executor

  K8S_WIRE_ENVS=("FDAI_EXECUTOR_URL=http://fdai-isolated-executor.${K8S_NAMESPACE}.svc.cluster.local:8013")
  if [[ "$EDITION" == "full-enterprise" ]]; then
    fdai_kv_aks_federate "$UAMI_INGESTION_NAME" "aks-${K8S_NAMESPACE}-ingestion" "$AKS_OIDC" "$K8S_NAMESPACE" fdai-ingestion-sa
    prepare_topology_class fdai-kv-ingestion "$UAMI_ING_CLIENT"
    apply_topology_manifests fdai-kv-ingestion <<EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-ingestion-sa
  annotations:
    azure.workload.identity/client-id: "${UAMI_ING_CLIENT}"
automountServiceAccountToken: false
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-document-ingestion-api
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-document-ingestion-api }
  template:
    metadata:
      labels:
        app: fdai-document-ingestion-api
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: fdai-ingestion-sa
      securityContext:
        runAsNonRoot: true
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: document-ingestion-api
          image: "${ACR_LOGIN}/fdai-document-ingestion-api:${IMAGE_TAG}"
          ports: [{ containerPort: 8011 }]
          resources:
            requests: { cpu: "200m", memory: "256Mi" }
            limits: { cpu: "1000m", memory: "1Gi" }
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities: { drop: ["ALL"] }
          volumeMounts:
            - { name: tmp, mountPath: /tmp }
          envFrom:
            - secretRef: { name: fdai-db-secret }
            - secretRef: { name: fdai-control-token-secret }
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_DOCUMENT_INGESTION_API_PORT, value: "8011" }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_ING_CLIENT}" }
            - { name: FDAI_CORE_URL, value: "http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" }
      volumes:
        - name: tmp
          emptyDir: {}
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-document-ingestion-api
spec:
  selector: { app: fdai-document-ingestion-api }
  ports: [{ port: 8011, targetPort: 8011 }]
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: fdai-ingestion-ingress
spec:
  podSelector:
    matchLabels: { app: fdai-document-ingestion-api }
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector: { matchLabels: { app: fdai-core-control-plane } }
        - podSelector: { matchLabels: { app: fdai-operator-service } }
        - podSelector: { matchLabels: { app: fdai-console-v1 } }
      ports: [{ protocol: TCP, port: 8011 }]
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: fdai-document-processing-worker
spec:
  replicas: 1
  selector:
    matchLabels: { app: fdai-document-processing-worker }
  template:
    metadata:
      labels:
        app: fdai-document-processing-worker
        azure.workload.identity/use: "true"
    spec:
      serviceAccountName: fdai-ingestion-sa
      securityContext:
        runAsNonRoot: true
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: document-processing-worker
          image: "${ACR_LOGIN}/fdai-document-processing-worker:${IMAGE_TAG}"
          ports: [{ containerPort: 8012 }]
          resources:
            requests: { cpu: "200m", memory: "256Mi" }
            limits: { cpu: "1000m", memory: "1Gi" }
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities: { drop: ["ALL"] }
          volumeMounts:
            - { name: tmp, mountPath: /tmp }
          envFrom:
            - secretRef: { name: fdai-db-secret }
            - secretRef: { name: fdai-control-token-secret }
          env:
            - { name: HOST, value: "0.0.0.0" }
            - { name: FDAI_DOCUMENT_PROCESSING_WORKER_PORT, value: "8012" }
            - { name: AZURE_CLIENT_ID, value: "${UAMI_ING_CLIENT}" }
            - { name: FDAI_CLAMAV_HOST, value: "127.0.0.1" }
            - { name: FDAI_CLAMAV_PORT, value: "3310" }
        - name: clamav
          image: "${CLAMAV_IMAGE}"
          ports: [{ containerPort: 3310 }]
          resources:
            requests: { cpu: "250m", memory: "1Gi" }
            limits: { cpu: "1000m", memory: "2Gi" }
          securityContext:
            allowPrivilegeEscalation: false
            capabilities: { drop: ["ALL"] }
          volumeMounts:
            - { name: clamav-tmp, mountPath: /tmp }
      volumes:
        - name: tmp
          emptyDir: {}
        - name: clamav-tmp
          emptyDir: {}
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-document-processing-worker
spec:
  selector: { app: fdai-document-processing-worker }
  ports: [{ port: 8012, targetPort: 8012 }]
---
apiVersion: batch/v1
kind: CronJob
metadata:
  name: fdai-cost-collector
spec:
  schedule: "0 * * * *"
  jobTemplate:
    spec:
      template:
        metadata:
          labels:
            app: fdai-cost-collector
            azure.workload.identity/use: "true"
        spec:
          serviceAccountName: fdai-ingestion-sa
          restartPolicy: OnFailure
          securityContext:
            runAsNonRoot: true
            seccompProfile:
              type: RuntimeDefault
          containers:
            - name: cost-collector
              image: "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
              args: ["cost-collector"]
              resources:
                requests: { cpu: "100m", memory: "128Mi" }
                limits: { cpu: "500m", memory: "512Mi" }
              securityContext:
                allowPrivilegeEscalation: false
                readOnlyRootFilesystem: true
                capabilities: { drop: ["ALL"] }
              volumeMounts:
                - { name: tmp, mountPath: /tmp }
              envFrom:
                - secretRef: { name: fdai-db-secret }
                - secretRef: { name: fdai-control-token-secret }
              env:
                - { name: FDAI_CORE_URL, value: "http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" }
          volumes:
            - name: tmp
              emptyDir: {}
EOF
    wait_topology_workload fdai-document-ingestion-api fdai-kv-ingestion
    wait_topology_workload fdai-document-processing-worker fdai-kv-ingestion
    K8S_WIRE_ENVS+=("FDAI_DOCUMENT_INGESTION_URL=http://fdai-document-ingestion-api.${K8S_NAMESPACE}.svc.cluster.local:8011")
  fi
  kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-core-control-plane "${K8S_WIRE_ENVS[@]}" >/dev/null
  kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-core-control-plane --from="secret/${EXECUTOR_TOKEN_SECRET}" >/dev/null
  if [[ "$_token_created" -eq 1 ]]; then
    # A running pod keeps the value that it started with, so both read a new token together.
    kubectl -n "$K8S_NAMESPACE" rollout restart deployment/fdai-core-control-plane deployment/fdai-isolated-executor >/dev/null
    kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-isolated-executor --timeout=240s
  fi
  kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-operator-service "${K8S_WIRE_ENVS[@]}" >/dev/null
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-core-control-plane --timeout=240s
  kubectl -n "$K8S_NAMESPACE" rollout status deployment/fdai-operator-service --timeout=240s
  # The Console compares the rights of the new identities with what they read. It works without this list too.
  if [[ -n "$FDAI_KV_NAME" ]] && _vault_reads="$(fdai_kv_aks_reads_env "$K8S_NAMESPACE")"; then
    kubectl -n "$K8S_NAMESPACE" set env deployment/fdai-console-v1 "$_vault_reads" >/dev/null \
      || echo "[expand-enterprise-topology] NOTE: the Console did not get the list of secrets that the new workloads read." >&2
  fi
fi

echo "[expand-enterprise-topology] Expanded '${RG}' with ${EDITION} workloads (${WORKLOADS[*]}) & jobs (${JOBS[*]})."
