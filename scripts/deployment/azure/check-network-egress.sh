#!/usr/bin/env bash
# Read-only check of the private-network egress settings, and of the range, Azure limits and Entra app
# that a new installation needs. It creates and changes nothing.
#
#   check-network-egress.sh --subscription <spoke-sub> --network-mode private-backends \
#     --egress-mode udr --hub-vnet-id <vnet-id> --egress-next-hop-ip <ip> [--vnet-cidr <cidr>] [--vnet-id <FDAI VNet ID>] \
#     [--hub-peering-name <name>] [--fdai-peering-name <name>] \
#     [--resource-group <name>] [--region <region>] [--runtime aca|aks] [--entra-app-id <App ID>]
#
# Prints FDAI_NETWORK_CHECK_JSON={id,status,detail} lines (pass, warn, fail, unverified).
# With FDAI_NETWORK_TRACE=1 it also prints each Azure read as FDAI_NETWORK_COMMAND=<command>, so that
# the Lifecycle Hub can show what runs now.
# Exit 0: no check failed. Exit 1: at least one failed. Exit 2: invalid options.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/az-common.sh
source "${SCRIPT_DIR}/lib/az-common.sh"
# shellcheck source=lib/network-egress.sh
source "${SCRIPT_DIR}/lib/network-egress.sh"
# shellcheck source=lib/install-readiness.sh
source "${SCRIPT_DIR}/lib/install-readiness.sh"

NETWORK_MODE="" SPOKE_SUB="" SPOKE_CIDR="" SPOKE_ID="" SPOKE_RG="" REGION="" RUNTIME=aca ENTRA_APP=""
while [[ $# -gt 0 ]]; do
  [[ $# -ge 2 ]] || { echo "ERROR: $1 needs a value." >&2; exit 2; }
  case "$1" in
    --subscription) SPOKE_SUB="$2" ;;
    --network-mode) NETWORK_MODE="${2,,}" ;;
    --egress-mode) EGRESS_MODE="${2,,}" ;;
    --hub-vnet-id) NET_HUB_VNET_ID="$2" ;;
    --egress-next-hop-ip) EGRESS_NEXT_HOP_IP="$2" ;;
    --hub-peering-name) NET_HUB_PEERING_NAME="$2" ;;
    --fdai-peering-name) NET_FDAI_PEERING_NAME="$2" ;;
    --vnet-cidr) SPOKE_CIDR="$2" ;;
    --vnet-id) SPOKE_ID="$2" ;;
    --resource-group) SPOKE_RG="$2" ;;
    --region) REGION="$2" ;;
    --runtime) RUNTIME="$2" ;;
    --entra-app-id) ENTRA_APP="$2" ;;
    *) echo "ERROR: unknown argument '$1'" >&2; exit 2 ;;
  esac
  shift 2
done
fdai_net_validate_options "$NETWORK_MODE" || exit 2
if [[ "${FDAI_NETWORK_TRACE:-}" == "1" ]]; then
  # Functions capture stdout, so the commands go to a copy of it.
  exec 3>&1
  az() {
    local shown="$*"
    printf 'FDAI_NETWORK_COMMAND=az %s\n' "${shown//$'\n'/ }" >&3
    command az "$@"
  }
fi
[[ "$NETWORK_MODE" == "public" ]] && exit 0

failed=0
emit() {
  while IFS= read -r line; do
    echo "FDAI_NETWORK_CHECK_JSON=${line}"
    if [[ "$(jq -r .status <<<"$line")" == "fail" ]]; then failed=1; fi
  done
}
# These reads do not depend on the hub checks, so they run at the same time as them.
readiness() {
  local state public_ips=0 environments=1
  state="$(fdai_ready_state "$SPOKE_SUB" "$SPOKE_RG" "$SPOKE_ID")"
  [[ "$EGRESS_MODE" != "nat" ]] || public_ips=1
  [[ "$RUNTIME" != "aks" ]] || environments=0
  fdai_ready_range "$SPOKE_SUB" "$SPOKE_RG" "$SPOKE_ID" "$SPOKE_CIDR" >"$out/2" &
  [[ "$state" != "installed" ]] || fdai_net_check existing-installation warn "The resource group ${SPOKE_RG} already runs FDAI. This installation keeps its data and applies the values that you entered. To only change the version, use the update function of the Console." >"$out/1"
  [[ "$state" == "installed" ]] || fdai_ready_limits "$SPOKE_SUB" "$REGION" "$public_ips" 1 "$environments" >"$out/3" &
  [[ -z "$ENTRA_APP" ]] || fdai_ready_entra "$SPOKE_SUB" "$ENTRA_APP" "$state" >"$out/4" &
  wait
}
tenants() {
  local spoke_tenant hub_tenant
  spoke_tenant="$(az account show --subscription "$SPOKE_SUB" --query tenantId -o tsv 2>/dev/null || true)"
  hub_tenant="$(az account show --subscription "$NET_HUB_SUB" --query tenantId -o tsv 2>/dev/null || true)"
  if [[ -z "$spoke_tenant" || -z "$hub_tenant" ]]; then
    fdai_net_check hub-tenant unverified "The tenant of the hub or spoke subscription cannot be read."
  elif [[ "$spoke_tenant" == "$hub_tenant" ]]; then
    fdai_net_check hub-tenant pass "Hub and spoke use the same Entra tenant."
  else
    fdai_net_check hub-tenant fail "Hub and spoke are in different Entra tenants. This deployment does not support that peering."
  fi
}
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
if [[ -n "$NET_HUB_SUB" && -n "$SPOKE_SUB" ]]; then tenants >"$out/0" & fi
if [[ -n "$SPOKE_SUB" && -n "$REGION" ]]; then readiness & fi
emit < <(fdai_net_static_checks "$SPOKE_CIDR" "$SPOKE_ID")
wait
emit < <(cat "$out"/* 2>/dev/null)
exit "$failed"
