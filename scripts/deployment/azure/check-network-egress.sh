#!/usr/bin/env bash
# Read-only check of the private-network egress settings. It creates and changes nothing.
#
#   check-network-egress.sh --subscription <spoke-sub> --network-mode private-backends \
#     --egress-mode udr --hub-vnet-id <vnet-id> --egress-next-hop-ip <ip> [--vnet-cidr <cidr>] [--vnet-id <FDAI VNet ID>]
#
# Prints FDAI_NETWORK_CHECK_JSON={id,status,detail} lines (pass, warn, fail, unverified).
# Exit 0: no check failed. Exit 1: at least one failed. Exit 2: invalid options.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/network-egress.sh
source "${SCRIPT_DIR}/lib/network-egress.sh"

NETWORK_MODE="" SPOKE_SUB="" SPOKE_CIDR="" SPOKE_ID=""
while [[ $# -gt 0 ]]; do
  [[ $# -ge 2 ]] || { echo "ERROR: $1 needs a value." >&2; exit 2; }
  case "$1" in
    --subscription) SPOKE_SUB="$2" ;;
    --network-mode) NETWORK_MODE="${2,,}" ;;
    --egress-mode) EGRESS_MODE="${2,,}" ;;
    --hub-vnet-id) NET_HUB_VNET_ID="$2" ;;
    --egress-next-hop-ip) EGRESS_NEXT_HOP_IP="$2" ;;
    --vnet-cidr) SPOKE_CIDR="$2" ;;
    --vnet-id) SPOKE_ID="$2" ;;
    *) echo "ERROR: unknown argument '$1'" >&2; exit 2 ;;
  esac
  shift 2
done
fdai_net_validate_options "$NETWORK_MODE" || exit 2
[[ "$NETWORK_MODE" == "public" ]] && exit 0

failed=0
emit() {
  while IFS= read -r line; do
    echo "FDAI_NETWORK_CHECK_JSON=${line}"
    if [[ "$(jq -r .status <<<"$line")" == "fail" ]]; then failed=1; fi
  done
}
emit < <(fdai_net_static_checks "$SPOKE_CIDR" "$SPOKE_ID")
if [[ -n "$NET_HUB_SUB" && -n "$SPOKE_SUB" ]]; then
  spoke_tenant="$(az account show --subscription "$SPOKE_SUB" --query tenantId -o tsv 2>/dev/null || true)"
  hub_tenant="$(az account show --subscription "$NET_HUB_SUB" --query tenantId -o tsv 2>/dev/null || true)"
  if [[ -z "$spoke_tenant" || -z "$hub_tenant" ]]; then
    emit < <(fdai_net_check hub-tenant unverified "The tenant of the hub or spoke subscription cannot be read.")
  elif [[ "$spoke_tenant" == "$hub_tenant" ]]; then
    emit < <(fdai_net_check hub-tenant pass "Hub and spoke use the same Entra tenant.")
  else
    emit < <(fdai_net_check hub-tenant fail "Hub and spoke are in different Entra tenants. This deployment does not support that peering.")
  fi
fi
exit "$failed"
