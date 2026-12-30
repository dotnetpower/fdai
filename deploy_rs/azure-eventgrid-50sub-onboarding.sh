#!/usr/bin/env bash
# Idempotent 50+ Azure Subscription Real-Time Event Grid & Monitor Webhook Onboarding Script.
#
# Binds Azure Event Grid subscription events (ResourceWriteSuccess, ResourceDeleteSuccess,
# ResourceActionSuccess) and Azure Monitor Action Group webhooks across all targeted Azure
# subscriptions to FDAI Core Control Plane's real-time push ingress:
#   - <CORE_INGRESS_BASE_URL>/api/v1/ingress/azure-eventgrid
#   - <CORE_INGRESS_BASE_URL>/api/v1/ingress/azure-monitor-alert
#
# Safety defaults:
# - Dry-run by default (`--apply` is required to mutate Azure subscriptions).
# - Zero hardcoded tenant/subscription IDs or secrets (customer-agnostic).
# - Uses the operator's active `az login` session (keyless RBAC).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

DRY_RUN=1
CORE_BASE_URL=""
SUBSCRIPTIONS_CSV=""
EVENT_SUB_NAME="evgs-fdai-realtime-resource-events"
ACTION_GROUP_NAME="ag-fdai-realtime-monitor"
ACTION_GROUP_RG="rg-fdai-observability"
AAD_TENANT_ID="${FDAI_EVENTGRID_AAD_TENANT_ID:-}"
AAD_APP_ID_OR_URI="${FDAI_EVENTGRID_AAD_APP_ID_OR_URI:-}"
AAD_OBJECT_ID="${FDAI_MONITOR_AAD_OBJECT_ID:-}"
MAX_PARALLEL=6

usage() {
  cat <<'EOF'
Usage:
  azure-eventgrid-50sub-onboarding.sh --core-url <https://core.example.com> [options]

Options:
  --core-url <url>          HTTPS base URL of FDAI core-control-plane (required)
  --subscriptions <csv>     Comma-separated Azure subscription IDs (default: all Enabled subs from `az account list`)
  --event-sub-name <name>   Event Grid subscription name (default: evgs-fdai-realtime-resource-events, CAF prefix: evgs-)
  --action-group-name <n>   Monitor Action Group name (default: ag-fdai-realtime-monitor, CAF prefix: ag-)
  --action-group-rg <rg>    Resource group name for Monitor Action Group (default: rg-fdai-observability, CAF prefix: rg-)
  --aad-tenant-id <guid>    Entra ID tenant ID for authenticated Event Grid & Monitor webhook delivery
  --aad-app-id <id-or-uri>  Entra ID App ID / Identifier URI for Event Grid & Monitor webhook delivery
  --aad-object-id <guid>    Entra ID Service Principal Object ID for Monitor Action Group AAD webhook
  --apply                   Execute Azure CLI mutations (default is --dry-run)
  --dry-run                 Print planned commands without mutating Azure (default)
  -h, --help                Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --core-url) CORE_BASE_URL="${2:-}"; shift 2 ;;
    --subscriptions) SUBSCRIPTIONS_CSV="${2:-}"; shift 2 ;;
    --event-sub-name) EVENT_SUB_NAME="${2:-}"; shift 2 ;;
    --action-group-name) ACTION_GROUP_NAME="${2:-}"; shift 2 ;;
    --action-group-rg) ACTION_GROUP_RG="${2:-}"; shift 2 ;;
    --aad-tenant-id) AAD_TENANT_ID="${2:-}"; shift 2 ;;
    --aad-app-id) AAD_APP_ID_OR_URI="${2:-}"; shift 2 ;;
    --aad-object-id) AAD_OBJECT_ID="${2:-}"; shift 2 ;;
    --apply) DRY_RUN=0; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ ! "${EVENT_SUB_NAME,,}" =~ ^evgs-[a-z0-9][a-z0-9-]{1,58}$ ]]; then
  echo "ERROR: --event-sub-name '${EVENT_SUB_NAME}' must follow Microsoft CAF prefix 'evgs-'" >&2
  exit 2
fi
if [[ ! "${ACTION_GROUP_NAME,,}" =~ ^ag-[a-z0-9][a-z0-9-]{1,255}$ ]]; then
  echo "ERROR: --action-group-name '${ACTION_GROUP_NAME}' must follow Microsoft CAF prefix 'ag-'" >&2
  exit 2
fi
if [[ ! "${ACTION_GROUP_RG,,}" =~ ^rg-[a-z0-9._()-]{1,87}$ ]]; then
  echo "ERROR: --action-group-rg '${ACTION_GROUP_RG}' must follow Microsoft CAF prefix 'rg-'" >&2
  exit 2
fi

if [[ $DRY_RUN -eq 0 && ( -z "$AAD_TENANT_ID" || -z "$AAD_APP_ID_OR_URI" ) ]]; then
  echo "ERROR: --apply requires --aad-tenant-id and --aad-app-id (or FDAI_EVENTGRID_AAD_TENANT_ID / FDAI_EVENTGRID_AAD_APP_ID_OR_URI) because FDAI ingress enforces Entra ID RBAC Bearer auth." >&2
  exit 2
fi

if [[ -z "$CORE_BASE_URL" ]]; then
  echo "ERROR: --core-url is required." >&2
  usage >&2
  exit 2
fi

CORE_BASE_URL="${CORE_BASE_URL%/}"
LOOPBACK_URL='^http://(127\.0\.0\.1|localhost)(:[0-9]+)?(/|$)'
if [[ "$CORE_BASE_URL" != https://* && ! "$CORE_BASE_URL" =~ $LOOPBACK_URL ]]; then
  echo "ERROR: --core-url must use https:// (or loopback http:// for local validation)." >&2
  exit 2
fi

EVENTGRID_ENDPOINT="${CORE_BASE_URL}/api/v1/ingress/azure-eventgrid"
MONITOR_ENDPOINT="${CORE_BASE_URL}/api/v1/ingress/azure-monitor-alert"

declare -a SUBS=()
if [[ -n "$SUBSCRIPTIONS_CSV" ]]; then
  IFS=',' read -r -a SUBS <<< "$SUBSCRIPTIONS_CSV"
else
  if ! command -v az >/dev/null 2>&1; then
    echo "ERROR: Azure CLI (az) is required when --subscriptions is not explicitly supplied." >&2
    exit 1
  fi
  mapfile -t SUBS < <(az account list --query "[?state=='Enabled'].id" -o tsv | tr -d '\r' | awk 'NF')
fi

if [[ ${#SUBS[@]} -eq 0 ]]; then
  echo "ERROR: No target Azure subscriptions discovered." >&2
  exit 1
fi

echo "[fdai-onboarding] mode=$([[ $DRY_RUN -eq 1 ]] && echo DRY-RUN || echo APPLY) subscriptions=${#SUBS[@]} max_parallel=${MAX_PARALLEL}"
echo "[fdai-onboarding] eventgrid_endpoint=${EVENTGRID_ENDPOINT}"
echo "[fdai-onboarding] monitor_endpoint=${MONITOR_ENDPOINT}"

onboard_one() {
  local sub_id="$1"
  sub_id="$(echo "$sub_id" | tr -d '[:space:]')"
  [[ -z "$sub_id" ]] && return 0

  if [[ $DRY_RUN -eq 1 ]]; then
    echo "[dry-run] sub=${sub_id}: register Microsoft.EventGrid + bind ${EVENT_SUB_NAME} -> ${EVENTGRID_ENDPOINT}"
    echo "[dry-run] sub=${sub_id}: ensure Monitor Action Group ${ACTION_GROUP_NAME} in ${ACTION_GROUP_RG} -> ${MONITOR_ENDPOINT}"
    return 0
  fi

  az provider register --subscription "$sub_id" --namespace Microsoft.EventGrid --only-show-errors >/dev/null
  az eventgrid event-subscription create \
    --name "$EVENT_SUB_NAME" \
    --source-resource-id "/subscriptions/${sub_id}" \
    --endpoint "$EVENTGRID_ENDPOINT" \
    --endpoint-type webhook \
    --azure-active-directory-tenant-id "$AAD_TENANT_ID" \
    --azure-active-directory-application-id-or-uri "$AAD_APP_ID_OR_URI" \
    --included-event-types \
      Microsoft.Resources.ResourceWriteSuccess \
      Microsoft.Resources.ResourceWriteFailure \
      Microsoft.Resources.ResourceDeleteSuccess \
      Microsoft.Resources.ResourceDeleteFailure \
      Microsoft.Resources.ResourceActionSuccess \
      Microsoft.Resources.ResourceActionFailure \
    --max-delivery-attempts 10 \
    --event-ttl 1440 \
    --only-show-errors >/dev/null

  if az group exists --subscription "$sub_id" --name "$ACTION_GROUP_RG" -o tsv | grep -qi true; then
    local ag_aad_args=()
    if [[ -n "$AAD_OBJECT_ID" ]]; then
      ag_aad_args+=(useaadauth=true "objectid=${AAD_OBJECT_ID}" "identifieruri=${AAD_APP_ID_OR_URI}" "tenantid=${AAD_TENANT_ID}")
    fi
    az monitor action-group create \
      --subscription "$sub_id" \
      --resource-group "$ACTION_GROUP_RG" \
      --name "$ACTION_GROUP_NAME" \
      --short-name "fdai-rt" \
      --action webhook fdai_core_rt "$MONITOR_ENDPOINT" usecommonalertschema=true "${ag_aad_args[@]}" \
      --only-show-errors >/dev/null
  fi
  echo "[applied] sub=${sub_id}: EventGrid + Monitor Action Group (AAD-authenticated) onboarded"
}

export -f onboard_one
export DRY_RUN EVENT_SUB_NAME EVENTGRID_ENDPOINT ACTION_GROUP_NAME ACTION_GROUP_RG MONITOR_ENDPOINT AAD_TENANT_ID AAD_APP_ID_OR_URI AAD_OBJECT_ID

printf '%s\n' "${SUBS[@]}" | xargs -P "$MAX_PARALLEL" -I{} bash -c 'onboard_one "$@"' _ {}
echo "[fdai-onboarding] completed for ${#SUBS[@]} subscription(s)."
