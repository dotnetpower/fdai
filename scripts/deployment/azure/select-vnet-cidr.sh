#!/usr/bin/env bash
# Zero-Python reviewed /24 VNet CIDR selector for FDAI Terraform & CLI deployments.
# Queries subscription VNets, peerings (including Disconnected peerings so leftover
# remote ranges stay reserved), non-default route-table prefixes, and local host
# routes (excluding 0.0.0.0/0 default routes), then returns free /24 CIDR(s).
#
# Usage:
#   scripts/deployment/azure/select-vnet-cidr.sh \
#     [--subscription <sub-id>] \
#     [--count 1|2] \
#     [--exclude <cidr1,cidr2,...>] \
#     [--format plain|tfvars|json]
#
# Output:
#   plain  : one CIDR per line (default)
#   tfvars : ops_address_space = "..." / app_vnet_address_space = "..." (when --count 2)
#   json   : JSON array of selected CIDR strings

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SUBSCRIPTION_ID=""
COUNT=1
EXCLUDE_CSV=""
FORMAT="plain"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --subscription) SUBSCRIPTION_ID="$2"; shift 2 ;;
    --count) COUNT="$2"; shift 2 ;;
    --exclude) EXCLUDE_CSV="$2"; shift 2 ;;
    --format) FORMAT="$2"; shift 2 ;;
    -h|--help)
      sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument '$1'" >&2
      exit 2
      ;;
  esac
done

case "$COUNT" in
  1|2) ;;
  *) echo "ERROR: --count must be 1 or 2, got '$COUNT'" >&2; exit 2 ;;
esac
case "$FORMAT" in
  plain|tfvars|json) ;;
  *) echo "ERROR: --format must be plain, tfvars, or json, got '$FORMAT'" >&2; exit 2 ;;
esac

for req_bin in az jq; do
  if ! command -v "$req_bin" >/dev/null 2>&1; then
    echo "ERROR: required tool '${req_bin}' not found on PATH" >&2
    exit 1
  fi
done

# Reviewed /24 deployment network pool (ordered so existing pools keep precedence).
# Azure Container Apps and AKS reserve 172.30.0.0/16 and 172.31.0.0/16, so neither may be listed.
VNET_POOL_DEFAULT=(
  "10.70.0.0/24"
  "10.60.0.0/24"
  "10.42.0.0/24"
  "172.29.0.0/24"
  "172.27.0.0/24"
  "172.28.0.0/24"
  "10.237.0.0/24"
  "10.238.0.0/24"
  "192.168.240.0/24"
  "172.26.0.0/24"
)

cidr_to_range() {
  local raw="$1" ip prefix o1 o2 o3 o4 val mask start end
  [[ "$raw" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})/([0-9]{1,2})$ ]] || return 1
  o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}" prefix="${BASH_REMATCH[5]}"
  (( 10#$o1 <= 255 && 10#$o2 <= 255 && 10#$o3 <= 255 && 10#$o4 <= 255 && 10#$prefix >= 1 && 10#$prefix <= 32 )) || return 1
  val=$(( (10#$o1 << 24) | (10#$o2 << 16) | (10#$o3 << 8) | 10#$o4 ))
  mask=$(( (0xFFFFFFFF << (32 - 10#$prefix)) & 0xFFFFFFFF ))
  start=$(( val & mask ))
  end=$(( start | ((~mask) & 0xFFFFFFFF) ))
  printf '%u %u\n' "$start" "$end"
}

AZ_SUB_ARGS=()
[[ -n "$SUBSCRIPTION_ID" ]] && AZ_SUB_ARGS=(--subscription "$SUBSCRIPTION_ID")

# 1. Subscription VNets and all peering remote ranges (Disconnected kept reserved).
vnet_json="$(az network vnet list "${AZ_SUB_ARGS[@]}" \
  --query '[].{l:addressSpace.addressPrefixes,p:virtualNetworkPeerings[].remoteAddressSpace.addressPrefixes}' \
  -o json --only-show-errors)" \
  || { echo "ERROR: failed to list Azure VNets for CIDR overlap check" >&2; exit 2; }

# 2. Subscription route tables (non-default routes only; 0.0.0.0/0 excluded).
# "az network route-table list" needs a resource group, so read the subscription directly.
rt_sub="${AZ_SUB_ARGS[1]:-$(az account show --query id -o tsv --only-show-errors 2>/dev/null || true)}"
rt_json="$(az rest --method get --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${rt_sub}/providers/Microsoft.Network/routeTables?api-version=2024-05-01" \
  --query 'value[].properties.routes[].properties.addressPrefix' \
  -o json --only-show-errors 2>/dev/null || echo '[]')"

used_starts=()
used_ends=()
add_used_cidr() {
  local c="$1" range s e
  [[ -z "$c" || "$c" == "0.0.0.0/0" || "$c" == "default" ]] && return 0
  if range="$(cidr_to_range "$c" 2>/dev/null)"; then
    read -r s e <<<"$range"
    used_starts+=("$s")
    used_ends+=("$e")
  fi
}

while IFS= read -r c; do
  add_used_cidr "$c"
done < <(jq -r '.. | strings' <<<"$vnet_json")

while IFS= read -r c; do
  add_used_cidr "$c"
done < <(jq -r '.. | strings' <<<"$rt_json")

if command -v ip >/dev/null 2>&1; then
  while IFS= read -r dst; do
    [[ "$dst" == "default" || "$dst" == "0.0.0.0/0" ]] && continue
    [[ "$dst" != */* ]] && dst="${dst}/32"
    add_used_cidr "$dst"
  done < <(ip -4 route show table all 2>/dev/null | awk '{print ($1 == "local" || $1 == "broadcast" || $1 == "unreachable" || $1 == "prohibit" || $1 == "blackhole") ? $2 : $1}')
fi

if [[ -n "$EXCLUDE_CSV" ]]; then
  IFS=',' read -ra extra_excl <<<"$EXCLUDE_CSV"
  for c in "${extra_excl[@]}"; do
    add_used_cidr "$c"
  done
fi

selected=()
for cand in "${VNET_POOL_DEFAULT[@]}"; do
  read -r cs ce <<<"$(cidr_to_range "$cand")"
  overlap=0
  for (( idx=0; idx<${#used_starts[@]}; idx++ )); do
    if (( cs <= used_ends[idx] && used_starts[idx] <= ce )); then
      overlap=1
      break
    fi
  done
  if (( overlap == 0 )); then
    selected+=("$cand")
    used_starts+=("$cs")
    used_ends+=("$ce")
    if (( ${#selected[@]} >= COUNT )); then
      break
    fi
  fi
done

if (( ${#selected[@]} < COUNT )); then
  echo "ERROR: no non-overlapping /24 deployment networks available (available=${#selected[@]}, required=${COUNT}); specify explicit CIDR(s)" >&2
  exit 2
fi

case "$FORMAT" in
  plain)
    printf '%s\n' "${selected[@]}"
    ;;
  tfvars)
    if (( COUNT == 1 )); then
      printf 'ops_address_space = "%s"\n' "${selected[0]}"
    else
      printf 'ops_address_space = "%s"\napp_vnet_address_space = "%s"\n' "${selected[0]}" "${selected[1]}"
    fi
    ;;
  json)
    printf '%s\n' "${selected[@]}" | jq -R . | jq -s .
    ;;
esac
