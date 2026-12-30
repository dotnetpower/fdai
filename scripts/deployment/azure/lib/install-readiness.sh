#!/usr/bin/env bash
# Read-only checks for problems that otherwise stop an installation after several minutes: the
# network range, the Azure limits and the Entra app. Source it after network-egress.sh.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Print what the resource group already holds: installed, network or new.
fdai_ready_state() {
  local sub="$1" rg="$2" vnet_id="$3" apps
  [[ -n "$rg" ]] || { echo new; return 0; }
  apps="$(az resource list --subscription "$sub" -g "$rg" --query "length([?type=='Microsoft.App/containerApps' || type=='Microsoft.ContainerService/managedClusters'])" -o tsv --only-show-errors 2>/dev/null || true)"
  if [[ "$apps" =~ ^[1-9] ]]; then echo installed
  elif [[ -n "$vnet_id" ]] && az network vnet show --ids "$vnet_id" --query id -o tsv --only-show-errors >/dev/null 2>&1; then echo network
  else echo new; fi
}

# The range of a new VNet. $4 is the range that the operator entered, if any.
fdai_ready_range() {
  local sub="$1" rg="$2" vnet_id="$3" cidr="$4" current picked c vnets
  if [[ -n "$vnet_id" ]] && current="$(az network vnet show --ids "$vnet_id" --query 'addressSpace.addressPrefixes[0]' -o tsv --only-show-errors 2>/dev/null)" && [[ -n "$current" ]]; then
    if [[ -n "$cidr" && "$cidr" != "$current" ]]; then
      fdai_net_check address-range fail "The VNet of this installation already exists with ${current}, not ${cidr}. Enter ${current}, or choose another VNet name."
    else
      fdai_net_check address-range pass "The VNet of this installation already exists with ${current}."
    fi
    return 0
  fi
  if [[ -z "$cidr" ]]; then
    if picked="$(fdai_net_pick_range "$rg" "$sub" 2>/dev/null)"; then
      fdai_net_check address-range warn "No range was entered, so the installation assigns a free /24 automatically: now ${picked}. Azure does not know your on-premises ranges. Enter a range yourself if this one is in use there."
    else
      fdai_net_check address-range fail "No range was entered, and no free /24 was found for the automatic assignment. Enter a free /24 range."
    fi
    return 0
  fi
  if ! vnets="$(az network vnet list --subscription "$sub" --query '[].{n:name,l:addressSpace.addressPrefixes}' -o json --only-show-errors 2>/dev/null)"; then
    fdai_net_check address-range unverified "The VNets of the subscription cannot be read, so ${cidr} was not compared with them."
    return 0
  fi
  while IFS=$'\t' read -r current c; do
    if [[ -n "$c" ]] && fdai_net_overlap "$cidr" "$c"; then
      fdai_net_check address-range warn "${cidr} overlaps ${c} of VNet ${current} in this subscription. The two networks can never be connected, so choose another range if they must be."
      return 0
    fi
  done < <(jq -r '.[] | .n as $n | .l[]? | [$n, .] | @tsv' <<<"$vnets")
  fdai_net_check address-range pass "No other VNet in this subscription uses ${cidr}."
}

# Azure limits of a region that a new installation needs. $3 is the number of public IP addresses, $4 of VNets
# and $5 of Container Apps environments.
fdai_ready_limits() {
  local sub="$1" region="$2" ips="$3" vnets="${4:-1}" envs="${5:-1}" net env name need used limit full="" unread=""
  net="$(az network list-usages --subscription "$sub" --location "$region" -o json --only-show-errors 2>/dev/null)" || unread=1
  env="$(az rest --method get --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${sub}/providers/Microsoft.App/locations/${region}/usages?api-version=2024-03-01" -o json --only-show-errors 2>/dev/null)" || unread=1
  while read -r name need; do
    [[ "$need" -gt 0 ]] || continue
    read -r used limit < <(jq -rs --arg n "$name" 'first(.[] | (if type == "object" then .value else . end)[]? | select(.name.value == $n) | "\(.currentValue | tonumber | floor) \(.limit | tonumber | floor)") // empty' <<<"${net:-[]} ${env:-[]}") || { used="" limit=""; continue; }
    if [[ -n "$limit" ]] && (( limit >= 0 && used + need > limit )); then full+="${full:+, }${name} ${used}/${limit}"; fi
  done <<<"VirtualNetworks ${vnets}
PublicIPAddresses ${ips}
StandardSkuPublicIpAddresses ${ips}
NatGateways ${ips}
ManagedEnvironmentCount ${envs}"
  if [[ -n "$full" ]]; then
    fdai_net_check azure-limits fail "An Azure limit in ${region} is used up: ${full}. Delete unused resources, request a higher quota, or choose another region."
  elif [[ -n "$unread" ]]; then
    fdai_net_check azure-limits unverified "The Azure limits of ${region} cannot be read. The installation can stop if one is used up."
  else
    fdai_net_check azure-limits pass "The network and Container Apps limits of ${region} have room for this installation."
  fi
}

# The Entra app and its client secret. $3 is the state from fdai_ready_state. The secret is not printed.
fdai_ready_entra() {
  local sub="$1" app="$2" state="$3" file tenant secret rc=0 bad=fail
  file="${FDAI_ENTRA_CLIENT_SECRET_FILE:-${HOME:-}/.fdai/entra-client-secret}"
  # An installed Console keeps its own secret, and the deployment uses it when the file is wrong.
  [[ "$state" != "installed" ]] || bad=warn
  if [[ ! -r "$file" ]]; then
    [[ "$state" == "installed" ]] || fdai_net_check entra-secret warn "The file ~/.fdai/entra-client-secret does not exist on this computer. Unless this account can change the Entra app, the installation pauses at the sign-in stage."
    return 0
  fi
  tenant="$(az account show --subscription "$sub" --query tenantId -o tsv --only-show-errors 2>/dev/null || true)"
  if [[ -z "$tenant" ]]; then
    fdai_net_check entra-secret unverified "The Entra tenant cannot be read, so the client secret was not checked."
    return 0
  fi
  secret="$(tr -d '\r\n' <"$file")"
  fdai_validate_entra_client_secret "$app" "$tenant" "$secret" || rc=$?
  unset secret
  if [[ "${FDAI_ENTRA_APP_UNKNOWN:-0}" == "1" ]]; then
    fdai_net_check entra-secret "$bad" "The Entra tenant has no app with the App ID ${app}. Check the App ID. A new app can take a few minutes to appear."
  elif [[ "$rc" -eq 0 ]]; then
    fdai_net_check entra-secret pass "Entra accepted the client secret for the App ID ${app}."
  elif [[ "$rc" -eq 2 ]]; then
    fdai_net_check entra-secret unverified "Entra cannot be reached from this computer, so the client secret was not checked."
  else
    fdai_net_check entra-secret "$bad" "Entra refused the client secret in ~/.fdai/entra-client-secret for the App ID ${app}. It is wrong, expired, or saved with other text. Create a new secret and save only its value in the file."
  fi
}

# An ACA environment cannot change between public and internal, and the installation would find that out
# only at stage 6. Read-only; an environment that is missing or unreadable is no finding.
#   fdai_ready_network_mode SUBSCRIPTION RG ENV_NAME WANT_INTERNAL(0|1) NETWORK_MODE
fdai_ready_network_mode() {
  local internal
  internal="$(az rest --method GET --query "to_string(properties.vnetConfiguration.internal || \`false\`)" -o tsv --only-show-errors \
    --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/$1/resourceGroups/$2/providers/Microsoft.App/managedEnvironments/$3?api-version=2025-01-01" 2>/dev/null)" || return 0
  case "${internal,,}:$4" in
    true:0) echo "ERROR: the resource group '$2' already runs FDAI in the private ACA environment '$3'. It cannot be converted to --network-mode $5. Choose the private network mode, or another resource group." >&2; return 1 ;;
    false:1) echo "ERROR: the resource group '$2' already runs FDAI in the public ACA environment '$3'. It cannot be converted to --network-mode $5. Choose the public network mode, or another resource group." >&2; return 1 ;;
  esac
}

# An older release does not know the database of a newer one, and the installation would find that out only
# in the migration. Read-only; an unreadable version, a digest or AKS is no finding.
#   fdai_ready_version SUBSCRIPTION RG VERSION
fdai_ready_version() {
  local want="${3#v}" now
  [[ -n "$1" && -n "$2" && "$want" =~ ^[0-9]+\.[0-9]+\.[0-9]+ ]] || return 0
  now="$(az rest --method GET --query 'value[].properties.template.containers[0].image' -o tsv --only-show-errors \
    --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/$1/resourceGroups/$2/providers/Microsoft.App/containerApps?api-version=2025-01-01" 2>/dev/null \
    | sed -nE 's#.*/fdai-(console-v1|operator-service|core-control-plane):v?([0-9]+\.[0-9]+\.[0-9]+).*#\2#p' | sort -V | tail -n 1)" || return 0
  want="${want%%[-+]*}"
  [[ -n "$now" && "$now" != "$want" && "$(printf '%s\n' "$want" "$now" | sort -V | head -n 1)" == "$want" ]] || return 0
  echo "ERROR: the resource group '$2' already runs FDAI ${now}. An installation cannot go back to ${3}. Choose ${now} or a newer version." >&2
  return 1
}
