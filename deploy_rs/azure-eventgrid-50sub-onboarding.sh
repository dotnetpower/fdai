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

set -euo pipefail

DRY_RUN=1
CORE_BASE_URL=""
SUBSCRIPTIONS_CSV=""
EVENT_SUB_NAME="fdai-realtime-resource-events"
ACTION_GROUP_NAME="fdai-realtime-monitor-ag"
ACTION_GROUP_RG="fdai-observability-rg"
MAX_PARALLEL=6

usage() {
  cat <<'EOF'
Usage:
  azure-eventgrid-50sub-onboarding.sh --core-url <https://core.example.com> [options]

Options:
  --core-url <url>          HTTPS base URL of FDAI core-control-plane (required)
  --subscriptions <csv>     Comma-separated Azure subscription IDs (default: all Enabled subs from `az account list`)
  --event-sub-name <name>   Event Grid subscription name (default: fdai-realtime-resource-events)
  --action-group-rg <rg>    Resource group name for Monitor Action Group (default: fdai-observability-rg)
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
    --action-group-rg) ACTION_GROUP_RG="${2:-}"; shift 2 ;;
    --apply) DRY_RUN=0; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ -z "$CORE_BASE_URL" ]]; then
  echo "ERROR: --core-url is required." >&2
  usage >&2
  exit 2
fi

CORE_BASE_URL="${CORE_BASE_URL%/}"
if [[ "$CORE_BASE_URL" != https://* && "$CORE_BASE_URL" != http://127.0.0.1* && "$CORE_BASE_URL" != http://localhost* ]]; then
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
    --included-event-types \
      Microsoft.Resources.ResourceWriteSuccess \
      Microsoft.Resources.ResourceDeleteSuccess \
      Microsoft.Resources.ResourceActionSuccess \
    --max-delivery-attempts 10 \
    --event-ttl 1440 \
    --only-show-errors >/dev/null

  if az group exists --subscription "$sub_id" --name "$ACTION_GROUP_RG" -o tsv | grep -qi true; then
    az monitor action-group create \
      --subscription "$sub_id" \
      --resource-group "$ACTION_GROUP_RG" \
      --name "$ACTION_GROUP_NAME" \
      --short-name "fdai-rt" \
      --action webhook fdai_core_rt "$MONITOR_ENDPOINT" usecommonalertschema=true \
      --only-show-errors >/dev/null
  fi
  echo "[applied] sub=${sub_id}: EventGrid + Monitor Action Group onboarded"
}

export -f onboard_one
export DRY_RUN EVENT_SUB_NAME EVENTGRID_ENDPOINT ACTION_GROUP_NAME ACTION_GROUP_RG MONITOR_ENDPOINT

printf '%s\n' "${SUBS[@]}" | xargs -P "$MAX_PARALLEL" -I{} bash -c 'onboard_one "$@"' _ {}
echo "[fdai-onboarding] completed for ${#SUBS[@]} subscription(s)."
