#!/usr/bin/env bash
# Private-network egress for the FDAI deploy scripts: hub checks, spoke wiring, live probe, and the
# public-IP check. Source it after az-common.sh:
#
#   source "$(dirname "${BASH_SOURCE[0]}")/lib/network-egress.sh"
#
# Non-public network modes create no public ingress. Outbound traffic uses one of:
#   udr  default route to an internal load balancer (or firewall) in a hub VNet, which can be in
#        another subscription. The deployment creates no public IP.
#   nat  NAT gateway in the FDAI resource group. The deployment creates one egress public IP.
#
# Check functions print one JSON object per line: {id, status, detail}. Status is pass, warn, fail
# or unverified. Callers must treat only "pass" as proof.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

EGRESS_MODE="${FDAI_EGRESS_MODE:-}"
NET_HUB_VNET_ID="${FDAI_HUB_VNET_ID:-}"
EGRESS_NEXT_HOP_IP="${FDAI_EGRESS_NEXT_HOP_IP:-}"
# Optional names of the two peering resources: one on the hub VNet, one on the FDAI VNet.
NET_HUB_PEERING_NAME="${FDAI_HUB_PEERING_NAME:-}"
NET_FDAI_PEERING_NAME="${FDAI_VNET_PEERING_NAME:-}"
PREPARE_NETWORK=0
NETWORK_INTERNAL=0
NET_HUB_SUB="" NET_HUB_RG="" NET_HUB_VNET=""

fdai_net_log() { echo "[network-egress] $*"; }

# Tell the Lifecycle Hub which step runs now: hub, vnet, peering, route, subnets, probe, channels or
# cleanup. Do not call it from a function whose stdout is data.
fdai_net_step() { echo "FDAI_NETWORK_STEP=$1"; }

fdai_net_check() {
  jq -cn --arg id "$1" --arg s "$2" --arg d "$3" '{id:$id,status:$s,detail:$d}'
}

fdai_net_range() {
  local o1 o2 o3 o4 p v m
  [[ "$1" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})(/([0-9]{1,2}))?$ ]] || return 1
  o1=$((10#${BASH_REMATCH[1]})) o2=$((10#${BASH_REMATCH[2]})) o3=$((10#${BASH_REMATCH[3]})) o4=$((10#${BASH_REMATCH[4]}))
  p=$((10#${BASH_REMATCH[6]:-32}))
  (( o1 <= 255 && o2 <= 255 && o3 <= 255 && o4 <= 255 && p <= 32 )) || return 1
  v=$(( (o1 << 24) | (o2 << 16) | (o3 << 8) | o4 ))
  m=$(( (0xFFFFFFFF << (32 - p)) & 0xFFFFFFFF ))
  echo "$(( v & m )) $(( (v & m) | (~m & 0xFFFFFFFF) ))"
}

fdai_net_overlap() {
  local a b s1 e1 s2 e2
  a="$(fdai_net_range "$1")" && b="$(fdai_net_range "$2")" || return 1
  read -r s1 e1 <<<"$a"; read -r s2 e2 <<<"$b"
  (( s1 <= e2 && s2 <= e1 ))
}

# Azure Container Apps and AKS use these ranges inside the platform and refuse subnets in them.
FDAI_NET_RESERVED_RANGES="172.30.0.0/16 172.31.0.0/16"

# Print the reserved range that CIDR $1 overlaps. Fails when it overlaps none.
fdai_net_reserved() {
  local r
  for r in $FDAI_NET_RESERVED_RANGES; do
    if fdai_net_overlap "$1" "$r"; then echo "$r"; return 0; fi
  done
  return 1
}

# Reviewed default pool of /24 VNet ranges (first entry is the historical default). Keep ranges in
# FDAI_NET_RESERVED_RANGES out of it.
VNET_POOL_DEFAULT="10.42.0.0/24 172.29.0.0/24 172.27.0.0/24 172.28.0.0/24 10.237.0.0/24 10.238.0.0/24 192.168.240.0/24 172.26.0.0/24"

# Ranges that a new VNet must not use: every VNet and peered range of subscription $2, or only of
# resource group $1 when the subscription cannot be read, route tables, the hub, and local routes.
fdai_net_used_ranges() {
  local rg="$1" sub="${2:-}" q='[].{l:addressSpace.addressPrefixes,p:virtualNetworkPeerings[].remoteAddressSpace.addressPrefixes}'
  local -a scope=()
  [[ -z "$sub" ]] || scope=(--subscription "$sub")
  if ! az network vnet list ${scope[@]+"${scope[@]}"} --query "$q" -o json --only-show-errors 2>/dev/null; then
    echo "[network-egress] NOTE: subscription-wide VNet list unavailable (RG-scoped Contributor); checking VNets in resource group '${rg}'." >&2
    [[ -z "$rg" ]] || az network vnet list ${scope[@]+"${scope[@]}"} -g "$rg" --query "$q" -o json --only-show-errors 2>/dev/null || true
  fi | jq -r '.. | strings' || true
  # "az network route-table list" needs a resource group, so read the subscription directly.
  [[ -n "$sub" ]] || sub="$(az account show --query id -o tsv --only-show-errors 2>/dev/null || true)"
  az rest --method get --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${sub}/providers/Microsoft.Network/routeTables?api-version=2024-05-01" \
    --query 'value[].properties.routes[].properties.addressPrefix' -o tsv --only-show-errors 2>/dev/null || true
  fdai_net_hub_ranges
  if command -v ip >/dev/null 2>&1; then
    ip -4 route show table all 2>/dev/null | awk '{print ($1 == "local" || $1 == "broadcast" || $1 == "unreachable" || $1 == "prohibit" || $1 == "blackhole") ? $2 : $1}' || true
  fi
}

# When every pool range is in use, the other /24 ranges of these reviewed /16 blocks follow.
VNET_POOL_BLOCKS="10.42.0.0/16 10.237.0.0/16 10.238.0.0/16 172.29.0.0/16 172.27.0.0/16 172.28.0.0/16 172.26.0.0/16"

# Print the first range of the pool, then of the blocks, that nothing uses. The setup check and the deployment both call it, so
# the range that the operator sees is the one that the deployment takes.
fdai_net_pick_range() {
  local c range s e cand cs ce overlap idx
  local -a used_s=() used_e=()
  while IFS= read -r c; do
    [[ -z "$c" || "$c" == "default" || "$c" == "0.0.0.0/0" ]] && continue
    if range="$(fdai_net_range "$c")"; then
      read -r s e <<<"$range"
      used_s+=("$s"); used_e+=("$e")
    fi
  done < <(fdai_net_used_ranges "$@")
  for cand in $VNET_POOL_DEFAULT; do
    read -r cs ce <<<"$(fdai_net_range "$cand")"
    overlap=0
    for (( idx=0; idx<${#used_s[@]}; idx++ )); do
      if (( cs <= used_e[idx] && used_s[idx] <= ce )); then overlap=1; break; fi
    done
    if (( overlap == 0 )); then echo "$cand"; return 0; fi
  done
  for cand in $VNET_POOL_BLOCKS; do
    read -r s e <<<"$(fdai_net_range "$cand")"
    for (( cs=s; cs<e; cs+=256 )); do
      overlap=0
      for (( idx=0; idx<${#used_s[@]}; idx++ )); do
        if (( cs <= used_e[idx] && used_s[idx] <= cs + 255 )); then overlap=1; break; fi
      done
      if (( overlap == 0 )); then
        echo "$(( cs >> 24 )).$(( (cs >> 16) & 255 )).$(( (cs >> 8) & 255 )).0/24"
        return 0
      fi
    done
  done
  return 1
}

fdai_net_is_private_ip() {
  [[ "$1" != */* ]] || return 1
  fdai_net_overlap "$1" 10.0.0.0/8 || fdai_net_overlap "$1" 172.16.0.0/12 || fdai_net_overlap "$1" 192.168.0.0/16
}

# Azure rules for the name of a peering.
fdai_net_is_peering_name() {
  [[ "$1" =~ ^[A-Za-z0-9]([A-Za-z0-9_.-]{0,78}[A-Za-z0-9_])?$ ]]
}

# Validate the option combination. Azure is not called.
fdai_net_validate_options() {
  local mode="$1" name
  for name in "$NET_HUB_PEERING_NAME" "$NET_FDAI_PEERING_NAME"; do
    [[ -n "$name" ]] || continue
    if ! fdai_net_is_peering_name "$name"; then
      echo "ERROR: '${name}' is not a valid peering name. Use 1 to 80 letters, digits, '_', '.' or '-', start with a letter or digit, and end with a letter, digit or '_'." >&2
      return 2
    fi
    if [[ -z "$NET_HUB_VNET_ID" ]]; then
      echo "ERROR: --hub-peering-name and --fdai-peering-name need --hub-vnet-id." >&2
      return 2
    fi
  done
  if [[ "$mode" == "public" ]]; then
    if [[ -n "$EGRESS_MODE$NET_HUB_VNET_ID$EGRESS_NEXT_HOP_IP" || "$PREPARE_NETWORK" == "1" ]]; then
      echo "ERROR: egress options need --network-mode private-backends or full-private." >&2
      return 2
    fi
    return 0
  fi
  NETWORK_INTERNAL=1
  case "$EGRESS_MODE" in
    "")
      if [[ -n "$NET_HUB_VNET_ID$EGRESS_NEXT_HOP_IP" || "$PREPARE_NETWORK" == "1" ]]; then
        echo "ERROR: --egress-mode udr or nat is required with the hub and --prepare-network options." >&2
        return 2
      fi
      ;;
    nat)
      if [[ -n "$EGRESS_NEXT_HOP_IP" ]]; then
        echo "ERROR: --egress-next-hop-ip applies only to --egress-mode udr." >&2
        return 2
      fi
      ;;
    udr)
      if [[ -z "$NET_HUB_VNET_ID" || -z "$EGRESS_NEXT_HOP_IP" ]]; then
        echo "ERROR: --egress-mode udr needs --hub-vnet-id and --egress-next-hop-ip." >&2
        return 2
      fi
      if ! fdai_net_is_private_ip "$EGRESS_NEXT_HOP_IP"; then
        echo "ERROR: --egress-next-hop-ip must be a private IPv4 address, got '${EGRESS_NEXT_HOP_IP}'." >&2
        return 2
      fi
      ;;
    *)
      echo "ERROR: --egress-mode must be 'udr' or 'nat', got '${EGRESS_MODE}'." >&2
      return 2
      ;;
  esac
  if [[ -n "$NET_HUB_VNET_ID" ]]; then
    if ! [[ "$NET_HUB_VNET_ID" =~ ^/subscriptions/([0-9a-fA-F-]{36})/resourceGroups/([A-Za-z0-9_.()-]{1,90})/providers/Microsoft\.Network/virtualNetworks/([A-Za-z0-9_.-]{2,64})$ ]]; then
      echo "ERROR: --hub-vnet-id must be a complete VNet resource ID." >&2
      return 2
    fi
    NET_HUB_SUB="${BASH_REMATCH[1]}" NET_HUB_RG="${BASH_REMATCH[2]}" NET_HUB_VNET="${BASH_REMATCH[3]}"
  fi
}

fdai_net_describe() {
  case "$EGRESS_MODE" in
    udr) echo "udr (hub=${NET_HUB_VNET}, hub_subscription=${NET_HUB_SUB}, next_hop=${EGRESS_NEXT_HOP_IP}; 0 public IPs)" ;;
    nat) echo "nat (NAT gateway in the FDAI resource group; 1 egress public IP)${NET_HUB_VNET:+, hub=${NET_HUB_VNET}}" ;;
    *) echo "not configured (a new private deployment stops until --egress-mode udr or nat is set)" ;;
  esac
}

fdai_net_hub_json() {
  az network vnet show --ids "$NET_HUB_VNET_ID" --subscription "$NET_HUB_SUB" -o json --only-show-errors
}

# Ranges a new spoke must not use: hub, its peers, and VPN client pools.
fdai_net_hub_ranges() {
  [[ -n "$NET_HUB_VNET_ID" ]] || return 0
  fdai_net_hub_json 2>/dev/null | jq -r '.addressSpace.addressPrefixes[], (.virtualNetworkPeerings[]?.remoteAddressSpace.addressPrefixes[]?)' || true
  az network vnet-gateway list --subscription "$NET_HUB_SUB" -g "$NET_HUB_RG" -o json --only-show-errors 2>/dev/null \
    | jq -r '.[].vpnClientConfiguration.vpnClientAddressPool.addressPrefixes[]?' || true
}

# Print none, pending, ready or unknown for the gateway in hub JSON $1.
fdai_net_gateway_state() {
  local states
  if [[ "$(jq '[.subnets[]? | select(.name == "GatewaySubnet") | .ipConfigurations[]?] | length' <<<"$1")" -eq 0 ]]; then
    echo none
    return 0
  fi
  states="$(az network vnet-gateway list --subscription "$NET_HUB_SUB" -g "$NET_HUB_RG" -o json --only-show-errors 2>/dev/null \
    | jq -r --arg v "${NET_HUB_VNET_ID,,}/subnets/gatewaysubnet" '.[] | select(any(.ipConfigurations[]?; (.subnet.id // "" | ascii_downcase) == $v)) | .provisioningState' || true)"
  if [[ -z "$states" ]]; then echo unknown
  elif grep -qvx Succeeded <<<"$states"; then echo pending
  else echo ready; fi
}

# Read-only hub checks. $1 = planned or existing spoke CIDR (optional), $2 = spoke VNet ID (optional).
fdai_net_static_checks() {
  local spoke_cidr="${1:-}" spoke_id="${2:-}" hub hub_err lb lbs ranges c hit="" action missing="" perms reserved peerings closed dead
  # A running environment proves that Azure accepted its range, so only a new one is checked.
  if [[ -n "$spoke_cidr" && "${net_runtime_exists:-0}" != "1" ]] && reserved="$(fdai_net_reserved "$spoke_cidr")"; then
    fdai_net_check reserved-range fail "${spoke_cidr} is inside ${reserved}, which Azure Container Apps and AKS reserve. Choose another range such as 10.42.0.0/24. If the VNet already exists with this range, delete it or choose another VNet name."
  fi
  [[ "$EGRESS_MODE" == "udr" || -n "$NET_HUB_VNET_ID" ]] || {
    fdai_net_check egress "$([[ "$EGRESS_MODE" == "nat" ]] && echo pass || echo fail)" "$(fdai_net_describe)"
    return 0
  }
  hub_err="$(mktemp)"
  if ! hub="$(fdai_net_hub_json 2>"$hub_err")"; then
    fdai_net_check hub-vnet fail "Hub VNet cannot be read: $(tr '\n' ' ' <"$hub_err" | cut -c1-240)"
    rm -f "$hub_err"
    return 0
  fi
  rm -f "$hub_err"
  fdai_net_check hub-vnet pass "${NET_HUB_VNET} in subscription ${NET_HUB_SUB} ($(jq -r '.addressSpace.addressPrefixes | join(", ")' <<<"$hub"))"

  if [[ -n "$spoke_cidr" ]]; then
    ranges="$(jq -r --arg self "${spoke_id,,}" '.addressSpace.addressPrefixes[], (.virtualNetworkPeerings[]? | select((.remoteVirtualNetwork.id // "" | ascii_downcase) != $self) | .remoteAddressSpace.addressPrefixes[]?)' <<<"$hub")"
    while IFS= read -r c; do
      if [[ -n "$c" ]] && fdai_net_overlap "$spoke_cidr" "$c"; then hit="$c"; break; fi
    done <<<"$ranges"
    if [[ -n "$hit" ]]; then
      fdai_net_check address-overlap fail "${spoke_cidr} overlaps ${hit}, which the hub or one of its peers uses."
    else
      fdai_net_check address-overlap pass "${spoke_cidr} does not overlap the hub or its peers."
    fi
  fi

  if [[ -n "$spoke_id" ]] && jq -e --arg id "${spoke_id,,}" 'any(.virtualNetworkPeerings[]?; (.remoteVirtualNetwork.id // "" | ascii_downcase) == $id and .peeringState == "Connected")' <<<"$hub" >/dev/null; then
    fdai_net_check hub-peering-permission pass "The hub is already connected to this VNet, so no peering permission is needed."
  elif perms="$(az rest --method get --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}${NET_HUB_VNET_ID}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01" -o json 2>/dev/null)"; then
    for action in Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write Microsoft.Network/virtualNetworks/peer/action; do
      fdai_net_has_action "$perms" "$action" || { missing="$action"; break; }
    done
    if [[ -n "$missing" ]]; then
      fdai_net_check hub-peering-permission warn "This account cannot run ${missing} on the hub. A hub administrator must run the peering command that the deployment prints."
    else
      fdai_net_check hub-peering-permission pass "This account can create the hub side of the peering."
    fi
  else
    fdai_net_check hub-peering-permission unverified "Permissions on the hub VNet cannot be read."
  fi

  if [[ -n "$NET_HUB_PEERING_NAME" ]]; then
    fdai_net_peering_name_check hub-peering-name "$(jq -c '.virtualNetworkPeerings // []' <<<"$hub")" "$NET_HUB_PEERING_NAME" "$spoke_id"
  fi
  # Without the VNet, no name on it can be in use.
  if peerings="$(fdai_net_spoke_peerings "$spoke_id" 2>&1)" || [[ "$peerings" == *NotFound* ]]; then
    [[ "$peerings" == "["* ]] || peerings="[]"
    if [[ -n "$NET_FDAI_PEERING_NAME" ]]; then
      fdai_net_peering_name_check fdai-peering-name "$peerings" "$NET_FDAI_PEERING_NAME" "$NET_HUB_VNET_ID"
    fi
  else
    if [[ -n "$NET_FDAI_PEERING_NAME" ]]; then
      fdai_net_check fdai-peering-name unverified "The peerings of the FDAI VNet cannot be read."
    fi
    peerings="[]"
  fi
  if [[ -n "$spoke_id" ]] && dead="$(fdai_net_dead_hub_peering "$hub" "$spoke_id")" && [[ -n "$dead" ]]; then
    if [[ "${dead,,}" == "$(fdai_net_hub_peering_name "${spoke_id##*/}" "$spoke_id" | tr '[:upper:]' '[:lower:]')" ]]; then
      fdai_net_check hub-peering-dead warn "The peering ${dead} on the hub lost its FDAI side and carries no traffic. The deployment deletes it and creates both sides again."
    else
      fdai_net_check hub-peering-dead fail "The peering ${dead} on the hub lost its FDAI side, and Azure cannot connect it again. An administrator of the hub must delete it first: $(fdai_net_hub_peering_delete_command "$dead")"
    fi
  fi
  closed="$(fdai_net_closed_peerings "$hub" "$peerings" "$spoke_id")"
  if [[ -n "$closed" ]]; then
    fdai_net_check peering-settings warn "The peering ${closed} does not allow network access or forwarded traffic, so outbound traffic through the hub can fail. Turn on both settings."
  fi

  case "$(fdai_net_gateway_state "$hub")" in
    ready) fdai_net_check hub-gateway pass "The hub has a VPN or ExpressRoute gateway that the spoke can use." ;;
    pending) fdai_net_check hub-gateway fail "The hub gateway is still being created or updated. Wait until it is Succeeded." ;;
    unknown) fdai_net_check hub-gateway unverified "The hub has a gateway, but its state cannot be read." ;;
    *) fdai_net_check hub-gateway warn "The hub has no gateway. The Console is reachable only from networks that can already route to the spoke." ;;
  esac

  [[ "$EGRESS_MODE" == "udr" ]] || return 0
  if ! lbs="$(az network lb list --subscription "$NET_HUB_SUB" -o json --only-show-errors 2>/dev/null)"; then
    fdai_net_check next-hop unverified "Load balancers in the hub subscription cannot be read."
    return 0
  fi
  lb="$(jq -c --arg ip "$EGRESS_NEXT_HOP_IP" --arg v "${NET_HUB_VNET_ID,,}/subnets/" \
    'first(.[] | select(any(.frontendIPConfigurations[]?; .privateIPAddress == $ip and ((.subnet.id // "" | ascii_downcase) | startswith($v))))) // empty' <<<"$lbs")"
  if [[ -z "$lb" ]]; then
    fdai_net_next_hop_without_lb
    return 0
  fi
  fdai_net_lb_checks "$lb"
}

# Peerings of FDAI VNet $1 (resource ID, may be empty) as a JSON array.
fdai_net_spoke_peerings() {
  local sub rg vnet
  [[ -n "$1" ]] || { echo '[]'; return 0; }
  IFS=/ read -r _ _ sub _ rg _ _ _ vnet <<<"$1"
  az network vnet peering list --subscription "$sub" -g "$rg" --vnet-name "$vnet" -o json --only-show-errors
}

# Names of the peerings between the hub ($1, VNet JSON) and FDAI VNet $3 (peerings $2) that somebody
# created without the settings that this deployment uses. The Azure portal leaves one of them off.
fdai_net_closed_peerings() {
  jq -rn --argjson hub "$1" --argjson spoke "$2" --arg h "${NET_HUB_VNET_ID,,}" --arg s "${3,,}" '
    def to($id): select($id != "" and (.remoteVirtualNetwork.id // "" | ascii_downcase) == $id);
    [($hub.virtualNetworkPeerings[]? | to($s)), ($spoke[] | to($h))
      | select(.allowVirtualNetworkAccess == false or .allowForwardedTraffic == false) | .name] | join(", ")'
}

# Compare name $2 with the peerings $1 (JSON array) of one VNet, where $3 is the VNet to connect.
# Prints "free", "same", "taken" (by a peering with another VNet), or "other:<name>" when a peering
# with $3 already exists under another name.
fdai_net_peering_name_state() {
  jq -r --arg n "${2,,}" --arg id "${3,,}" '
    (first(.[] | select($id != "" and (.remoteVirtualNetwork.id // "" | ascii_downcase) == $id) | .name) // "") as $now
    | if $now != "" then (if ($now | ascii_downcase) == $n then "same" else "other:" + $now end)
      elif any(.[]; (.name | ascii_downcase) == $n) then "taken" else "free" end' <<<"$1"
}

fdai_net_peering_name_check() {
  local id="$1" name="$3" state old status detail
  state="$(fdai_net_peering_name_state "$2" "$3" "$4")"
  old="${state#other:}"
  case "$state" in
    taken) status=fail detail="The name ${name} belongs to a peering with another VNet. Choose another name." ;;
    other:*) status=warn detail="The peering ${old} already connects the two networks, so the installation uses it and not the name ${name}. To change the name, delete both sides of the peering, then test again." ;;
    *) status=pass detail="The peering name ${name} can be used." ;;
  esac
  fdai_net_check "$id" "$status" "$detail"
}

# True when an ARM permissions response allows action $2.
fdai_net_has_action() {
  jq -e --arg a "${2,,}" '
    def hit: ("^" + (ascii_downcase | gsub("[.]"; "\\.") | gsub("[*]"; ".*")) + "$") as $re | $a | test($re);
    any(.value[]; any(.actions[]?; hit) and (any(.notActions[]?; hit) | not))' <<<"$1" >/dev/null
}

# "az network firewall" needs a CLI extension that a new computer does not have.
fdai_net_next_hop_without_lb() {
  local fw
  fw="$(az resource list --subscription "$NET_HUB_SUB" --resource-type Microsoft.Network/azureFirewalls --query '[].id' -o tsv 2>/dev/null || true)"
  if [[ -n "$fw" ]] && az rest --method get --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/${NET_HUB_SUB}/providers/Microsoft.Network/azureFirewalls?api-version=2024-05-01" --query 'value[].properties.ipConfigurations[].properties.privateIPAddress' -o tsv 2>/dev/null | grep -Fxq "$EGRESS_NEXT_HOP_IP"; then
    fdai_net_check next-hop pass "${EGRESS_NEXT_HOP_IP} is an Azure Firewall in the hub subscription."
  else
    fdai_net_check next-hop fail "No internal load balancer or Azure Firewall in the hub VNet uses ${EGRESS_NEXT_HOP_IP}."
  fi
}

fdai_net_lb_checks() {
  local lb="$1" name id nic nic_id fwd bad=0 seen=0 health
  name="$(jq -r .name <<<"$lb")"; id="$(jq -r .id <<<"$lb")"
  if [[ "$(jq -r .sku.name <<<"$lb")" != "Standard" ]]; then
    fdai_net_check next-hop fail "Load balancer ${name} is not Standard SKU, so it cannot forward all ports."
  elif ! jq -e --arg ip "$EGRESS_NEXT_HOP_IP" '(first(.frontendIPConfigurations[] | select(.privateIPAddress == $ip)).id | ascii_downcase) as $f
      | any(.loadBalancingRules[]?; .protocol == "All" and .frontendPort == 0 and .backendPort == 0 and ((.frontendIPConfiguration.id | ascii_downcase) == $f))' <<<"$lb" >/dev/null; then
    fdai_net_check next-hop fail "Load balancer ${name} has no HA-ports rule for ${EGRESS_NEXT_HOP_IP}."
  else
    fdai_net_check next-hop pass "Load balancer ${name} forwards all ports on ${EGRESS_NEXT_HOP_IP}."
  fi
  while IFS= read -r nic; do
    [[ "$nic" == */networkInterfaces/*/ipConfigurations/* && "$nic" != */virtualMachineScaleSets/* ]] || continue
    nic_id="${nic%/ipConfigurations/*}"; seen=1
    fwd="$(az network nic show --ids "$nic_id" --subscription "$NET_HUB_SUB" --query enableIPForwarding -o tsv 2>/dev/null || true)"
    [[ "${fwd,,}" == "true" ]] || bad=1
  done < <(jq -r '.backendAddressPools[]?.backendIPConfigurations[]?.id' <<<"$lb")
  if (( seen == 0 )); then
    fdai_net_check appliance-forwarding unverified "The backend of ${name} has no readable network interface."
  elif (( bad )); then
    fdai_net_check appliance-forwarding fail "IP forwarding is off on a firewall network interface behind ${name}."
  else
    fdai_net_check appliance-forwarding pass "IP forwarding is on for every firewall network interface behind ${name}."
  fi
  health="$(az monitor metrics list --resource "$id" --metric DipAvailability --aggregation Average --interval PT1M --offset 10m -o json 2>/dev/null \
    | jq -r '[.value[0].timeseries[]?.data[]? | .average | select(. != null)] | last // empty' || true)"
  if [[ -z "$health" ]]; then
    fdai_net_check appliance-health unverified "No recent health metric for ${name}. The firewall VMs may be stopped."
  elif jq -en --argjson h "$health" '$h > 0' >/dev/null; then
    fdai_net_check appliance-health pass "Health probe of ${name}: ${health}% available."
  else
    fdai_net_check appliance-health fail "Every firewall behind ${name} fails its health probe."
  fi
}

# First /$4 block inside VNet range $1 that overlaps no range in $2 (one per line). $3 is tried first.
fdai_net_free_block() {
  local start end size cur cand used first last
  hit() { while IFS= read -r used; do [[ -n "$used" ]] && fdai_net_overlap "$1" "$used" && return 0; done <<<"$2"; return 1; }
  [[ "$4" =~ ^([12]?[0-9]|3[0-2])$ ]] || return 1
  read -r start end <<<"$(fdai_net_range "$1")"
  if [[ -n "$3" ]]; then
    read -r first last <<<"$(fdai_net_range "$3")"
    if (( first >= start && last <= end )) && ! hit "$3" "$2"; then echo "$3"; return 0; fi
  fi
  # fdai-ignore: fdai-ql/shell-cmdi reason=the first line of this function accepts only a number from 0 to 32
  size=$(( 1 << (32 - $4) ))
  # A large VNet has thousands of blocks. The first 512 are enough.
  # fdai-ignore: fdai-ql/shell-unbounded-loop reason=the loop ends after 512 blocks
  for (( cur = start; cur + size - 1 <= end && cur < start + 512 * size; cur += size )); do
    cand="$(( cur >> 24 & 255 )).$(( cur >> 16 & 255 )).$(( cur >> 8 & 255 )).$(( cur & 255 ))/$4"
    hit "$cand" "$2" || { echo "$cand"; return 0; }
  done
  return 1
}

fdai_net_subnet_ranges() { jq -r '.subnets[]? | .addressPrefix // empty, (.addressPrefixes // [])[]' <<<"$1" | sort -u; }

# Compare an existing FDAI VNet ($1, JSON) with what this installation needs, before anything changes. A VNet or
# subnet that somebody prepared is used as it is. Only what cannot work is a failure.
#   fdai_net_existing_vnet_checks VNET_JSON RUNTIME APP_SUBNET APP_PREFIX PE_SUBNET PE_PREFIX RUNTIME_EXISTS
fdai_net_existing_vnet_checks() {
  local vnet="$1" runtime="$2" app="$3" pe="$5" runtime_exists="${7:-0}" name json dns used table route ranges block cidr min=27 size
  [[ "$runtime" != "aks" ]] || min=25
  name="$(jq -r .name <<<"$vnet")"
  cidr="$(jq -r '.addressSpace.addressPrefixes[0]' <<<"$vnet")"
  dns="$(jq -r '(.dhcpOptions.dnsServers // []) | join(", ")' <<<"$vnet")"
  if [[ -n "$dns" ]]; then
    fdai_net_check vnet-dns warn "The VNet ${name} uses its own DNS servers (${dns}). They must forward the privatelink zones to Azure DNS (168.63.129.16), or the apps cannot find the registry, the database and Key Vault."
  fi
  json="$(jq -c --arg n "$app" 'first(.subnets[]? | select(.name == $n)) // empty' <<<"$vnet")"
  if [[ -n "$json" ]]; then
    size="$(jq -r '.addressPrefix // .addressPrefixes[0] | split("/")[1]' <<<"$json")"
    used="$(jq -r '[(.ipConfigurations // [])[].id, (.serviceAssociationLinks // [])[].linkedResourceType] | first // empty' <<<"$json")"
    if (( size > min )); then
      fdai_net_check app-subnet fail "The existing subnet ${app} is a /${size}. The apps need /${min} or larger. Enlarge the subnet, or enter another subnet name."
    elif jq -e --arg r "$runtime" '(.delegations // []) | any(.serviceName != "Microsoft.App/environments" or $r == "aks")' <<<"$json" >/dev/null; then
      fdai_net_check app-subnet fail "The existing subnet ${app} is delegated to $(jq -r '[.delegations[].serviceName] | join(", ")' <<<"$json"), so the apps cannot use it. Enter another subnet name."
    elif [[ -n "$used" && "$runtime_exists" != "1" ]]; then
      fdai_net_check app-subnet fail "The existing subnet ${app} is already used by another resource (${used##*/subscriptions/*/providers/}). The apps need a subnet of their own. Enter another subnet name."
    else
      fdai_net_check app-subnet pass "The existing subnet ${app} is used as it is."
    fi
    table="$(jq -r '.routeTable.id // empty' <<<"$json")"
    if [[ "$EGRESS_MODE" == "udr" && -n "$table" && "${table##*/}" != "rt-${name}" ]]; then
      if ! route="$(az network route-table show --ids "$table" -o json --only-show-errors 2>/dev/null)"; then
        fdai_net_check app-route unverified "The route table ${table##*/} of subnet ${app} cannot be read."
      else
        route="$(jq -r 'first(.routes[]? | select(.addressPrefix == "0.0.0.0/0") | .nextHopIpAddress // .nextHopType) // "nowhere"' <<<"$route")"
        if [[ "$route" == "$EGRESS_NEXT_HOP_IP" ]]; then
          fdai_net_check app-route pass "The route table ${table##*/} already sends the default route to ${route} and is kept."
        else
          fdai_net_check app-route fail "Subnet ${app} uses the route table ${table##*/}, whose default route (0.0.0.0/0) goes to ${route} and not to ${EGRESS_NEXT_HOP_IP}. Correct the route, or enter the next hop that the route table uses."
        fi
      fi
    fi
    used="$(jq -r '.networkSecurityGroup.id // empty' <<<"$json")"
    if [[ -n "$used" && "${used##*/}" != "nsg-${name}" ]] && used="$(az network nsg show --ids "$used" -o json --only-show-errors 2>/dev/null \
      | jq -r '[.securityRules[]? | select(.direction == "Outbound" and .access == "Deny") | .name] | join(", ")')" && [[ -n "$used" ]]; then
      fdai_net_check app-nsg warn "The security group of subnet ${app} denies outbound traffic (${used}). Allow TCP 443 to the addresses in the firewall list, and TCP 445, 2049, 5432 inside the VNet."
    fi
  fi
  ranges="$(fdai_net_subnet_ranges "$vnet")"
  if [[ -z "$json" ]]; then
    size=26; [[ "$runtime" != "aks" ]] || size=25
    if block="$(fdai_net_free_block "$cidr" "$ranges" "$4" "$size")"; then
      fdai_net_check app-subnet pass "The VNet ${name} has room for the subnet ${app} (${block})."
      ranges+=$'\n'"$block"
    else
      fdai_net_check app-subnet fail "The VNet ${name} (${cidr}) has no free /${size} for the subnet ${app}. Add an address range, or enter the name of a prepared subnet."
    fi
  fi
  if ! jq -e --arg n "$pe" 'any(.subnets[]?; .name == $n)' <<<"$vnet" >/dev/null; then
    if block="$(fdai_net_free_block "$cidr" "$ranges" "$6" 26)"; then
      fdai_net_check pe-subnet pass "The VNet ${name} has room for the subnet ${pe} (${block})."
    else
      fdai_net_check pe-subnet fail "The VNet ${name} (${cidr}) has no free /26 for the subnet ${pe}. Add an address range, or enter the name of a prepared subnet."
    fi
  elif jq -e --arg n "$pe" 'any(.subnets[]?; .name == $n and ((.delegations // []) | length) > 0)' <<<"$vnet" >/dev/null; then
    fdai_net_check pe-subnet fail "The existing subnet ${pe} is delegated to a service, so it cannot hold private endpoints. Enter another subnet name."
  fi
}

# Decide whether this run may proceed, before anything is created.
#   $1 = 1 when the ACA environment or AKS cluster already exists
#   $2 = true when that existing workload is internal
# An existing external private-backends installation keeps its ingress: Azure cannot convert it.
fdai_net_gate() {
  local existing="$1" internal="$2" line failed=0 net_runtime_exists="$1"
  if [[ "$existing" == "1" && "${internal,,}" != "true" && "$NETWORK_MODE" == "private-backends" ]]; then
    if [[ -n "$EGRESS_MODE" ]]; then
      echo "ERROR: the existing environment has public ingress and Azure cannot convert it. Use a new environment name or resource group for --egress-mode ${EGRESS_MODE}." >&2
      return 2
    fi
    NETWORK_INTERNAL=0
    echo "WARNING: this existing installation keeps its public ingress IP. To remove it, install into a new resource group with --egress-mode udr or nat." >&2
    return 0
  fi
  if [[ -z "$EGRESS_MODE" ]]; then
    [[ "$existing" == "1" ]] && return 0
    echo "ERROR: a new --network-mode ${NETWORK_MODE} deployment needs an outbound path. Pass --egress-mode udr with --hub-vnet-id and --egress-next-hop-ip, or --egress-mode nat." >&2
    return 2
  fi
  fdai_net_step hub
  while IFS= read -r line; do
    echo "FDAI_NETWORK_CHECK_JSON=${line}"
    [[ "$(jq -r .status <<<"$line")" == "fail" ]] && failed=1
  done < <(fdai_net_static_checks "${3:-}" "${4:-}")
  if (( failed )); then
    echo "ERROR: hub network checks failed. Nothing was created." >&2
    return 2
  fi
}

# $4 lists the sides that are missing: "hub", "spoke" or "hub spoke". The hub side comes first, because
# the spoke side can use the hub gateway only after the hub side allows it.
fdai_net_peering_handoff() {
  local spoke_id="$1" name="$2" transit="$3" sides="${4:-hub}" spoke_name="${5:-${NET_FDAI_PEERING_NAME:-peer-hub}}" gw_arg="" role="Network Contributor on the hub VNet"
  local spoke_sub spoke_rg spoke_vnet
  IFS=/ read -r _ _ spoke_sub _ spoke_rg _ _ _ spoke_vnet <<<"$spoke_id"
  [[ "$transit" == "true" ]] && gw_arg=" --use-remote-gateways true"
  [[ "$sides" == *spoke* ]] && role="Network Contributor on both the hub VNet and the FDAI VNet"
  {
    echo "ERROR: this account cannot create the VNet peering with the hub (missing side: ${sides// /, })."
    echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_network_admin) ---"
    echo "# Run as ${role}, then click Test again or Verify & Resume in /setup:"
    [[ "$sides" == *hub* ]] && echo "az network vnet peering create --subscription \"${NET_HUB_SUB}\" -g \"${NET_HUB_RG}\" --vnet-name \"${NET_HUB_VNET}\" -n \"${name}\" --remote-vnet \"${spoke_id}\" --allow-vnet-access true --allow-forwarded-traffic true --allow-gateway-transit ${transit}"
    [[ "$sides" == *spoke* ]] && echo "az network vnet peering create --subscription \"${spoke_sub}\" -g \"${spoke_rg}\" --vnet-name \"${spoke_vnet}\" -n \"${spoke_name}\" --remote-vnet \"${NET_HUB_VNET_ID}\" --allow-vnet-access true --allow-forwarded-traffic true${gw_arg}"
    echo "--- FDAI_PRIVILEGED_HANDOFF_END ---"
  } >&2
}

# The spoke side also needs peer/action on the hub VNet. Unreadable permissions count as missing.
fdai_net_can_join_hub() {
  local perms
  perms="$(az rest --method get --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}${NET_HUB_VNET_ID}/providers/Microsoft.Authorization/permissions?api-version=2022-04-01" -o json 2>/dev/null)" || return 1
  fdai_net_has_action "$perms" Microsoft.Network/virtualNetworks/peer/action
}

# Name of the hub peering that this installation uses for FDAI VNet $1 (name) $2 (resource ID).
fdai_net_hub_peering_name() {
  local name
  name="peer-${1}-$(printf '%s' "${2,,}" | sha256sum | cut -c1-6)"
  printf '%s' "${NET_HUB_PEERING_NAME:-${name:0:80}}"
}

# Name of the hub peering (hub VNet JSON $1) to FDAI VNet $2 that lost its other side. It carries no traffic.
fdai_net_dead_hub_peering() {
  jq -r --arg id "${2,,}" 'first(.virtualNetworkPeerings[]? | select((.remoteVirtualNetwork.id // "" | ascii_downcase) == $id and .peeringState == "Disconnected") | .name) // empty' <<<"$1"
}

fdai_net_hub_peering_delete_command() {
  echo "az network vnet peering delete --subscription \"${NET_HUB_SUB}\" -g \"${NET_HUB_RG}\" --vnet-name \"${NET_HUB_VNET}\" -n \"$1\""
}

# Peer spoke $1/$2 with the hub in both directions. A peering is found by the VNet it points to, never
# by its name, so one that somebody deleted and created again under another name is used as it is.
fdai_net_ensure_peering() {
  local rg="$1" vnet="$2" spoke_id hub gw=false hub_side spoke_side spoke_name spoke_peerings name state err sides from remote_gw_args=()
  [[ -n "$NET_HUB_VNET_ID" ]] || return 0
  spoke_id="$(az network vnet show -g "$rg" -n "$vnet" --query id -o tsv)"
  hub="$(fdai_net_hub_json)"
  case "$(fdai_net_gateway_state "$hub")" in
    none) ;;
    pending) echo "ERROR: the hub gateway is still being created or updated; retry when it is Succeeded." >&2; return 1 ;;
    *) gw=true; remote_gw_args=(--use-remote-gateways true) ;;
  esac
  hub_side="$(jq -r --arg id "${spoke_id,,}" 'first(.virtualNetworkPeerings[]? | select((.remoteVirtualNetwork.id | ascii_downcase) == $id) | .name) // empty' <<<"$hub")"
  spoke_peerings="$(az network vnet peering list -g "$rg" --vnet-name "$vnet" -o json)"
  spoke_side="$(jq -r --arg id "${NET_HUB_VNET_ID,,}" 'first(.[] | select((.remoteVirtualNetwork.id | ascii_downcase) == $id) | .name) // empty' <<<"$spoke_peerings")"
  spoke_name="${spoke_side:-${NET_FDAI_PEERING_NAME:-peer-hub}}"
  # One deleted side leaves the other side Disconnected for good: Azure needs both created again.
  name="$(fdai_net_hub_peering_name "$vnet" "$spoke_id")"
  if [[ -n "$hub_side" && "$(fdai_net_dead_hub_peering "$hub" "$spoke_id")" == "$hub_side" ]]; then
    # The hub belongs to another team. Only the dead peering with the name of this installation is replaced.
    if [[ "${hub_side,,}" != "${name,,}" ]] || ! az network vnet peering delete --subscription "$NET_HUB_SUB" -g "$NET_HUB_RG" --vnet-name "$NET_HUB_VNET" -n "$hub_side" -o none; then
      echo "ERROR: the hub peering '${hub_side}' lost its FDAI side, and Azure cannot connect it again. An administrator of the hub must delete it, then test again: $(fdai_net_hub_peering_delete_command "$hub_side")" >&2
      return 1
    fi
    fdai_net_changed "Peering ${hub_side}" "Its FDAI side was deleted, so it carried no traffic. This run creates both sides again."
    hub="$(jq -c --arg n "$hub_side" '.virtualNetworkPeerings |= map(select(.name != $n))' <<<"$hub")" hub_side=""
  fi
  if [[ -n "$spoke_side" && "$(jq -r --arg n "$spoke_side" '.[] | select(.name == $n) | .peeringState' <<<"$spoke_peerings")" == Disconnected ]]; then
    fdai_net_log "The hub side of peering ${spoke_side} was deleted. Creating the FDAI side again..."
    az network vnet peering delete -g "$rg" --vnet-name "$vnet" -n "$spoke_side" -o none || return 1
    spoke_peerings="$(jq -c --arg n "$spoke_side" 'map(select(.name != $n))' <<<"$spoke_peerings")"
    spoke_name="${NET_FDAI_PEERING_NAME:-$spoke_side}" spoke_side=""
  fi
  # A create call with a name in use would change the peering of another VNet. Check both sides first.
  if [[ -z "$hub_side" && "$(fdai_net_peering_name_state "$(jq -c '.virtualNetworkPeerings // []' <<<"$hub")" "$name" "$spoke_id")" == taken ]]; then
    echo "ERROR: the hub already has a peering named '${name}' with another VNet. Choose another peering name." >&2
    return 1
  fi
  if [[ -z "$spoke_side" && "$(fdai_net_peering_name_state "$spoke_peerings" "$spoke_name" "$NET_HUB_VNET_ID")" == taken ]]; then
    echo "ERROR: the FDAI VNet already has a peering named '${spoke_name}' with another VNet. Choose another peering name." >&2
    return 1
  fi
  if [[ -z "$hub_side" ]]; then
    from="$(date +%s)"
    if ! az network vnet peering create --subscription "$NET_HUB_SUB" -g "$NET_HUB_RG" --vnet-name "$NET_HUB_VNET" -n "$name" \
      --remote-vnet "$spoke_id" --allow-vnet-access true --allow-forwarded-traffic true --allow-gateway-transit "$gw" -o none; then
      sides="hub"
      [[ -n "$spoke_side" ]] || fdai_net_can_join_hub || sides="hub spoke"
      fdai_net_peering_handoff "$spoke_id" "$name" "$gw" "$sides" "$spoke_name"
      return 1
    fi
    ! declare -F fdai_installation_act >/dev/null || fdai_installation_act peering "$from" "${NET_HUB_VNET_ID}/virtualNetworkPeerings/${name}"
  fi
  if [[ -z "$spoke_side" ]]; then
    spoke_side="$spoke_name"
    from="$(date +%s)"
    if ! err="$(az network vnet peering create -g "$rg" --vnet-name "$vnet" -n "$spoke_side" --remote-vnet "$NET_HUB_VNET_ID" \
      --allow-vnet-access true --allow-forwarded-traffic true ${remote_gw_args[@]+"${remote_gw_args[@]}"} -o none 2>&1)"; then
      echo "$err" >&2
      # A role change does not fix any other failure, so only a denied call becomes a handoff.
      [[ "$err" == *AuthorizationFailed* ]] && fdai_net_peering_handoff "$spoke_id" "$name" "$gw" spoke "$spoke_name"
      return 1
    fi
    ! declare -F fdai_installation_act >/dev/null || fdai_installation_act peering "$from" "${spoke_id}/virtualNetworkPeerings/${spoke_side}"
  fi
  for _ in $(seq 1 12); do
    state="$(az network vnet peering show -g "$rg" --vnet-name "$vnet" -n "$spoke_side" --query peeringState -o tsv 2>/dev/null || true)"
    [[ "$state" == "Connected" ]] && { fdai_net_log "Peering ${vnet} <-> ${NET_HUB_VNET} is Connected (gateway transit=${gw})."; return 0; }
    sleep 5
  done
  echo "ERROR: peering '${spoke_side}' is '${state:-unknown}', expected Connected. If a peer was deleted and recreated, delete both sides and retry." >&2
  return 1
}

# Some subscriptions, mostly Microsoft-internal ones, may create a public IP only after this feature is
# registered. The registration changes the subscription, so its owner decides. An outbound path through a hub
# (udr) needs no public IP and no registration.
fdai_net_public_ip_handoff() {
  local sub="${SUB_ID:-${SUBSCRIPTION_ID:-}}"
  {
    echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_provider_admin) ---"
    echo "# Only for --egress-mode nat. With --egress-mode udr no public IP is created, and these commands are not needed."
    echo "# Run as Azure Subscription Contributor or Owner. Repeat the second command until it prints Registered:"
    echo "az feature register --namespace Microsoft.Network --name AllowBringYourOwnPublicIpAddress --subscription \"${sub}\""
    echo "az feature show --namespace Microsoft.Network --name AllowBringYourOwnPublicIpAddress --subscription \"${sub}\" --query properties.state -o tsv"
    echo "az provider register --namespace Microsoft.Network --subscription \"${sub}\" --wait"
    echo "--- FDAI_PRIVILEGED_HANDOFF_END ---"
  } >&2
}

# Record a setting that somebody changed after the last run, and what this run did about it.
fdai_net_changed() {
  fdai_net_log "WARN: $1: $2"
  ! declare -F fdai_run_fact >/dev/null || fdai_run_fact "Changed outside the installer" "$1" attention "$2"
}

# Create the egress path for VNet $2 and set EGRESS_SUBNET_ARGS for its workload subnets.
fdai_net_ensure_egress() {
  local rg="$1" vnet="$2" region="$3" app="${4:-}" rt="rt-$2" nat="ng-$2" pip="pip-ng-$2" current err
  EGRESS_SUBNET_ARGS=()
  # Keep the route table that somebody attached to the prepared subnet. The checks proved its default route.
  if [[ "$EGRESS_MODE" == "udr" && -n "$app" ]]; then
    current="$(az network vnet subnet show -g "$rg" --vnet-name "$vnet" -n "$app" --query routeTable.id -o tsv 2>/dev/null || true)"
    if [[ -n "$current" && "${current##*/}" != "$rt" ]]; then
      EGRESS_SUBNET_ARGS=(--route-table "$current")
      fdai_net_log "Keeping the route table ${current##*/} of subnet ${app}."
      return 0
    fi
  fi
  declare -F az_tag_args_for_component >/dev/null && az_tag_args_for_component "network"
  case "$EGRESS_MODE" in
    udr)
      if ! az network route-table show -g "$rg" -n "$rt" >/dev/null 2>&1; then
        az network route-table create -g "$rg" -n "$rt" -l "$region" ${AZ_COMP_AAZ_TAG_CLI_ARGS[@]+"${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}"} -o none || return 1
      fi
      current="$(az network route-table route show -g "$rg" --route-table-name "$rt" -n default-via-hub --query nextHopIpAddress -o tsv 2>/dev/null || true)"
      if [[ "$current" != "$EGRESS_NEXT_HOP_IP" ]]; then
        [[ -z "$current" ]] || fdai_net_changed "Route table ${rt}" "The default route went to ${current}. This run changed it to ${EGRESS_NEXT_HOP_IP}, the address in the plan."
        az network route-table route create -g "$rg" --route-table-name "$rt" -n default-via-hub \
          --address-prefix 0.0.0.0/0 --next-hop-type VirtualAppliance --next-hop-ip-address "$EGRESS_NEXT_HOP_IP" -o none || return 1
      fi
      EGRESS_SUBNET_ARGS=(--route-table "$rt")
      ;;
    nat)
      if ! az network nat gateway show -g "$rg" -n "$nat" >/dev/null 2>&1; then
        # Unlike the other network commands, this one takes tags only as key=value. JSON becomes one broken tag.
        if ! err="$(az network public-ip create -g "$rg" -n "$pip" -l "$region" --sku Standard --allocation-method Static ${AZ_COMP_TAG_CLI_ARGS[@]+"${AZ_COMP_TAG_CLI_ARGS[@]}"} -o none --only-show-errors 2>&1)"; then
          printf '%s\n' "$err" >&2
          [[ "$err" == *AllowBringYourOwnPublicIpAddress* ]] && fdai_net_public_ip_handoff
          return 1
        fi
        az network nat gateway create -g "$rg" -n "$nat" -l "$region" --public-ip-addresses "$pip" ${AZ_COMP_AAZ_TAG_CLI_ARGS[@]+"${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}"} -o none || return 1
      fi
      EGRESS_SUBNET_ARGS=(--nat-gateway "$nat")
      ;;
  esac
}

# Print the range of subnet $3, or $4 when Azure does not name it.
fdai_net_subnet_range() {
  local range
  range="$(az network vnet subnet show -g "$1" --vnet-name "$2" -n "$3" -o json --only-show-errors 2>/dev/null | jq -r '.addressPrefix // .addressPrefixes[0] // empty' 2>/dev/null || true)"
  printf '%s' "${range:-$4}"
}

# fdai_net_database_named_subnet <resource group> <vnet> <endpoint subnet> <its range>
# Until Hub v0.2.29 the naming rule for Container Apps put "db" into the name of the Private Endpoint subnet.
# Print that subnet when it exists and the new one does not: two subnets cannot share the range.
fdai_net_database_named_subnet() {
  local names
  names="$(az network vnet subnet list -g "$1" --vnet-name "$2" -o json 2>/dev/null | jq -r --arg want "$3" --arg range "$4" '
    if any(.[]; .name == $want) then empty
    else first(.[] | select((.addressPrefix == $range or ((.addressPrefixes // []) | index($range))) and (.name | test("db"; "i")) and ((.delegations // []) | length) == 0) | .name) end' 2>/dev/null || true)"
  [[ -n "$names" ]] && printf '%s' "$names"
}

# Build the spoke before any workload exists. Order matters: a workload created before its route
# cannot reach the registry or Entra.
#   fdai_net_prepare_spoke RG VNET REGION CIDR APP_SUBNET APP_PREFIX PE_SUBNET PE_PREFIX NSG_ID
fdai_net_prepare_spoke() {
  local rg="$1" vnet="$2" region="$3" cidr="$4" app="$5" app_prefix="$6" pe="$7" pe_prefix="$8" nsg="$9" nsg_args=() vnet_json ranges attached_table
  [[ -n "$EGRESS_MODE" ]] || return 0
  [[ -n "$nsg" ]] && nsg_args=(--nsg "$nsg")
  fdai_net_step vnet
  if ! az network vnet show -g "$rg" -n "$vnet" >/dev/null 2>&1; then
    declare -F az_tag_args_for_component >/dev/null && az_tag_args_for_component "network"
    az network vnet create -g "$rg" -n "$vnet" -l "$region" --address-prefixes "$cidr" ${AZ_COMP_AAZ_TAG_CLI_ARGS[@]+"${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}"} -o none
  fi
  fdai_net_step peering
  fdai_net_ensure_peering "$rg" "$vnet" || return 1
  fdai_net_step route
  fdai_net_ensure_egress "$rg" "$vnet" "$region" "$app" || return 1
  fdai_net_step subnets
  vnet_json="$(az network vnet show -g "$rg" -n "$vnet" -o json --only-show-errors)" || return 1
  ranges="$(fdai_net_subnet_ranges "$vnet_json")"
  if jq -e --arg n "$app" 'any(.subnets[]?; .name == $n)' <<<"$vnet_json" >/dev/null; then
    attached_table="$(jq -r --arg n "$app" '.subnets[] | select(.name == $n) | .routeTable.id // empty' <<<"$vnet_json")"
    if [[ "$EGRESS_MODE" == "udr" && -z "$attached_table" ]] && jq -e --arg n "$app" '.subnets[] | select(.name == $n) | (.serviceAssociationLinks // []) + (.ipConfigurations // []) | length > 0' <<<"$vnet_json" >/dev/null; then
      fdai_net_changed "Subnet ${app}" "It had no route table, so the apps did not use the firewall. This run attached the route table again."
    fi
    az network vnet subnet update -g "$rg" --vnet-name "$vnet" -n "$app" "${EGRESS_SUBNET_ARGS[@]}" -o none
  else
    if ! app_prefix="$(fdai_net_free_block "$cidr" "$ranges" "$app_prefix" "${app_prefix##*/}")"; then
      echo "ERROR: the VNet ${vnet} (${cidr}) has no free range for the subnet ${app}. Add an address range, or enter the name of a prepared subnet." >&2
      return 1
    fi
    ranges+=$'\n'"$app_prefix"
    az network vnet subnet create -g "$rg" --vnet-name "$vnet" -n "$app" --address-prefixes "$app_prefix" \
      --default-outbound-access false "${EGRESS_SUBNET_ARGS[@]}" ${nsg_args[@]+"${nsg_args[@]}"} -o none
  fi
  if ! jq -e --arg n "$pe" 'any(.subnets[]?; .name == $n)' <<<"$vnet_json" >/dev/null; then
    if ! pe_prefix="$(fdai_net_free_block "$cidr" "$ranges" "$pe_prefix" 26)"; then
      echo "ERROR: the VNet ${vnet} (${cidr}) has no free range for the subnet ${pe}. Add an address range, or enter the name of a prepared subnet." >&2
      return 1
    fi
    az network vnet subnet create -g "$rg" --vnet-name "$vnet" -n "$pe" --address-prefixes "$pe_prefix" \
      --private-endpoint-network-policies Disabled --default-outbound-access false ${nsg_args[@]+"${nsg_args[@]}"} -o none
  fi
  # A subnet from an earlier run may lack the security group. Never replace one that is attached.
  if [[ -n "$nsg" ]]; then
    local subnet attached
    for subnet in "$app" "$pe"; do
      attached="$(az network vnet subnet show -g "$rg" --vnet-name "$vnet" -n "$subnet" --query networkSecurityGroup.id -o tsv)"
      [[ -n "$attached" ]] || az network vnet subnet update -g "$rg" --vnet-name "$vnet" -n "$subnet" "${nsg_args[@]}" -o none
    done
  fi
  fdai_net_log "Spoke ${vnet} (${cidr}) is ready: $(fdai_net_describe)"
}

# Prints the command that links a zone to the hub VNet, or nothing when no hub is used or the link
# exists. Arguments: resource group and name of the zone.
fdai_net_hub_link_command() {
  [[ -n "$NET_HUB_VNET_ID" && -n "$1" && -n "$2" && "${PRIVATE_DNS_MODE:-}" != "existing" ]] || return 0
  if az network private-dns link vnet list -g "$1" -z "$2" --query '[].virtualNetwork.id' -o tsv 2>/dev/null | grep -Fxiq "$NET_HUB_VNET_ID"; then
    return 0
  fi
  printf 'az network private-dns link vnet create --subscription "%s" -g "%s" -z "%s" -n "link-hub-%s" --virtual-network "%s" --registration-enabled false\n' \
    "${SUB_ID:-${SUBSCRIPTION_ID:-}}" "$1" "$2" "$(printf '%s' "${NET_HUB_VNET_ID,,}" | sha256sum | cut -c1-6)" "$NET_HUB_VNET_ID"
}

# Let hub-connected clients (VPN users) resolve a zone that only this deployment owns. Shared
# privatelink zones are left alone: a VNet accepts one link per zone name.
fdai_net_link_zone_to_hub() {
  local zone_rg="$1" zone="$2" command
  command="$(fdai_net_hub_link_command "$zone_rg" "$zone")"
  [[ -n "$command" ]] || return 0
  if ! az network private-dns link vnet create -g "$zone_rg" -z "$zone" -n "link-hub-$(printf '%s' "${NET_HUB_VNET_ID,,}" | sha256sum | cut -c1-6)" \
    --virtual-network "$NET_HUB_VNET_ID" --registration-enabled false -o none; then
    {
      echo "WARNING: could not link '${zone}' to the hub VNet, so VPN users cannot resolve the Console name yet. A hub administrator can run:"
      echo "  ${command}"
    } >&2
  fi
}

# Fail when the deployment owns an unexpected public IP. Arguments: the resource group of the installation,
# then the group that Azure manages for it. Somebody can keep an address of their own in the first group. It has
# no tag of FDAI, so it is only reported. The address of the NAT gateway is known by its name, because
# earlier installations gave it a broken tag. An installer with rights on its own group only may not read the
# group that Azure manages. That is no fault of the installation, so it is reported as not checked.
fdai_net_assert_public_ips() {
  local rg ids="" out count allowed=0 id managed note own="$1" checked=()
  [[ "$EGRESS_MODE" == "nat" ]] && allowed=1
  for rg in "$@"; do
    if [[ -z "$rg" ]]; then
      echo "ERROR: the managed resource group name is unknown, so the no-public-IP result is unverified." >&2
      return 1
    fi
    if ! out="$(az network public-ip list -g "$rg" --query '[].[id, tags."fdai:managed"]' -o tsv --only-show-errors 2>&1)"; then
      if [[ "$rg" != "$own" && "$out" == *AuthorizationFailed* ]]; then
        note="Not checked: this account may not read the resource group that Azure manages. The workloads are set to internal addresses only. An administrator can confirm it: az network public-ip list -g ${rg} -o table"
        fdai_net_log "WARN: Public IPs in ${rg}: ${note}"
        ! declare -F fdai_run_fact >/dev/null || fdai_run_fact "Public IP addresses" "$rg" attention "$note"
        continue
      fi
      echo "ERROR: public IPs in '${rg}' cannot be listed, so the no-public-IP result is unverified: ${out%%$'\n'*}" >&2
      return 1
    fi
    checked+=("$rg")
    while IFS=$'\t' read -r id managed; do
      [[ -n "$id" ]] || continue
      if [[ "$rg" == "$own" && "$EGRESS_MODE" == "nat" && "${id##*/}" == pip-ng-* ]]; then
        allowed=0
      elif [[ "$rg" == "$own" && "$managed" != "true" ]]; then
        fdai_net_changed "Public IP ${id##*/}" "It is in the resource group, but the installation did not create it. It stays, and FDAI does not use it."
      else
        ids+="${id}"$'\n'
      fi
    done <<<"$out"
  done
  count="$(grep -c . <<<"$ids" || true)"
  if (( count > allowed )); then
    echo "ERROR: found ${count} public IP(s), expected ${allowed}:" >&2
    printf '%s' "$ids" >&2
    return 1
  fi
  fdai_net_log "Public IP check passed: ${count} found, ${allowed} allowed (egress=${EGRESS_MODE:-none}) in: ${checked[*]}"
}

# Outbound channels a spoke needs, one "required|host" per line. The Hub whitelist manifest lists
# the same hosts for firewall requests (hub_bootstrap_whitelist.rs). Arguments after the second one are more
# required hosts, such as the registry that the workload pulls its image from.
fdai_net_channels() {
  local runtime="$1" release_hub="${2:-}" host
  for host in "${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}" "${FDAI_ARM_ENDPOINT:-https://management.azure.com}" \
    "${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}" https://mcr.microsoft.com "$release_hub"; do
    host="${host#*://}"; host="${host%%/*}"; host="${host%%:*}"
    [[ -n "$host" ]] && echo "1|${host}"
  done
  for host in "${@:3}"; do echo "1|${host}"; done
  [[ "$runtime" == "aks" ]] || fdai_net_identity_hosts "${FDAI_NET_REGION:-}" | sed 's/^/1|/'
  echo "0|global.handler.control.monitor.azure.com"
  if [[ "$runtime" == "aks" ]]; then
    printf '1|%s\n' packages.microsoft.com acs-mirror.azureedge.net packages.aks.azure.com
  fi
  # Addresses of the features that the operator chose. Closed ones stop only that feature.
  local -a feature_hosts=()
  read -ra feature_hosts <<<"${FDAI_NET_FEATURE_HOSTS:-}" || true
  for host in ${feature_hosts[@]+"${feature_hosts[@]}"}; do echo "0|${host}"; done
}

# Addresses of a region over which a managed identity in Container Apps signs in. The firewall list names them
# as *.login.microsoft.com and *.identity.azure.net. Nothing for another cloud or a region name that is not plain.
fdai_net_identity_hosts() {
  [[ "${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}" =~ ^https://login\.microsoftonline\.com/?$ && "$1" =~ ^[a-z]+[0-9]?$ && "$1" != *stage ]] || return 0
  printf '%s\n' "$1.login.microsoft.com" "control-$1.identity.azure.net"
}

# Reads the value of --also-test-hosts: host names with commas between them.
fdai_net_set_feature_hosts() {
  [[ "$1" =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?(,[a-z0-9]([a-z0-9.-]*[a-z0-9])?)*$ ]] || return 1
  FDAI_NET_FEATURE_HOSTS="${1//,/ }"
}

# Script that runs inside the spoke. It prints one "FDAI_PROBE_SELF|addresses|dns_servers" line, then
# "FDAI_PROBE|required|host|curl_exit|http|ip|dns_secs|tcp_secs|tls_secs|attempts|tcp|address|error".
# curl ends with 28 when DNS, the TCP connection or the TLS answer never came. Only dns_secs = 0 shows
# the first. curl also reports tcp_secs = 0 when TCP connects and TLS stalls, so a failed address gets
# its own TCP test with plain HTTP: "tcp" is the time in ms, "timeout", "failed", or empty when it was
# not tested.
# The image trusts only the certificate authorities that Microsoft services use. Slack or Telegram use others, so
# an unknown authority is no fault by itself: a public one counts as reached, and any other one is the
# certificate of a device that inspects the traffic.
# Seconds that a required address may stay unreachable. A new peering and route can need more than a
# minute before they carry traffic, so an early timeout is not proof of a blocked channel.
FDAI_PROBE_RETRY_SECS="${FDAI_PROBE_RETRY_SECS:-180}"
fdai_net_probe_script() {
  local req host
  cat <<'PROBE'
PUBLIC_CA='O=("?)(DigiCert|GoDaddy|Starfield|Let.s Encrypt|Google Trust Services|Sectigo|COMODO|Amazon|GlobalSign|Microsoft Corporation|SSL Corp|Entrust|IdenTrust|Certum|Asseco|Actalis|Buypass|Cloudflare|ZeroSSL|HARICA|Hellenic|SwissSign|QuoVadis|Certainly)'
c() { curl $2 -sS -o /dev/null --connect-timeout 8 -m 15 -w "%{http_code}|%{remote_ip}|%{time_namelookup}|%{time_connect}|%{time_appconnect}|%{errormsg}" "https://$1/" 2>/dev/null; }
t() {
  s="$(curl -s -o /dev/null --connect-timeout 8 -m 9 -w "%{time_connect}" "http://$1:443/" 2>/dev/null)"; k=$?; s="${s/[.,]/}"
  while [ "${s#0}" != "$s" ]; do s="${s#0}"; done
  if [ -n "$s" ]; then echo "$(((s + 999) / 1000))"; elif [ "$k" = 28 ]; then echo timeout; else echo failed; fi
}
p() {
  l="$3"; [ "$1" = 1 ] || l=$((l / 3))
  end=$((SECONDS + l)); n=0; tcp=""; addr=""
  while :; do n=$((n + 1)); o="$(c "$2")"; r=$?; if [ "$r" = 0 ] || [ "$r" = 60 ] || [ "$SECONDS" -ge "$end" ]; then break; fi; sleep 3; done
  if [ "$r" = 60 ]; then
    i="$(curl -skv -o /dev/null --connect-timeout 8 -m 15 "https://$2/" 2>&1 | grep -m 1 -i "issuer: ")"; i="${i#*ssuer: }"
    if [[ "$i" =~ $PUBLIC_CA ]]; then o="$(c "$2" -k)"; r=$?; else o="$o. Certificate from ${i:-an unknown issuer}"; fi
  fi
  case "$r" in 7|28) tcp="$(t "$2")"; addr="$(timeout 5 getent ahostsv4 "$2" 2>/dev/null | head -n 1)"; addr="${addr%% *}" ;; esac
  e="${o#*|*|*|*|*|}"
  echo "FDAI_PROBE|$1|$2|$r|${o%"|$e"}|$n|$tcp|$addr|${e//$'\n'/ }"
}
self="" dns="" ip=""
while read -r a b x; do case "$a" in '|--') ip="$b" ;; /32) [ "$b $x" = "host LOCAL" ] && case ",$self,127.0.0.1," in *",$ip,"*) ;; *) self="${self:+$self,}$ip" ;; esac ;; esac; done 2>/dev/null </proc/net/fib_trie
while read -r a b x; do [ "$a" = nameserver ] && dns="${dns:+$dns,}$b"; done 2>/dev/null </etc/resolv.conf
echo "FDAI_PROBE_SELF|$self|$dns"
PROBE
  # An optional address does not decide the result, so p gives it a third of the time.
  fdai_net_channels "$@" | while IFS='|' read -r req host; do
    printf 'p %q %q %q &\n' "$req" "$host" "$FDAI_PROBE_RETRY_SECS"
  done
  echo 'wait; echo FDAI_PROBE_DONE'
  # The container answers only while it runs, and the way in is tested after the logs arrived.
  [[ -z "${FDAI_PROBE_WAY_IN:-}" ]] || echo 'sleep 90'
}

# Name the step where a probe stopped: ok, dns-name, dns-timeout, tcp, tls-silent, http-silent, tls or other.
#   fdai_net_probe_stage CURL_EXIT DNS_SECS TLS_SECS TCP
fdai_net_probe_stage() {
  local zero='^0*([.,]0*)?$'
  case "$1" in
    0) echo ok ;;
    6) echo dns-name ;;
    7) echo tcp ;;
    28)
      if [[ -n "$2" && "$2" =~ $zero ]]; then echo dns-timeout
      elif [[ ! "$3" =~ $zero ]]; then echo http-silent
      elif [[ "$4" =~ ^[0-9]+$ ]]; then echo tls-silent
      else echo tcp; fi ;;
    35|51|58|60) echo tls ;;
    *) echo other ;;
  esac
}

# Turn probe output on stdin into check lines. Returns 1 when a required channel is not proven.
fdai_net_probe_verdict() {
  local out tag req host rc http ip dns tls tcp status detail failed=0
  out="$(cat)"
  while IFS='|' read -r tag req host rc http ip dns _ tls _ tcp _; do
    [[ "$tag" == "FDAI_PROBE" ]] || continue
    case "$(fdai_net_probe_stage "$rc" "$dns" "$tls" "$tcp")" in
      ok) status=pass detail="${host}: DNS, TCP 443 and TLS work (HTTP ${http}, ${ip})." ;;
      dns-name) status=fail detail="${host}: DNS name does not resolve from the spoke." ;;
      dns-timeout) status=fail detail="${host}: DNS lookup timed out from the spoke." ;;
      tcp) status=fail detail="${host}: TCP 443 is blocked or timed out from the spoke." ;;
      tls-silent) status=fail detail="${host}: The TCP connection opens, but no TLS answer comes back." ;;
      http-silent) status=fail detail="${host}: TLS works, but no HTTPS answer comes back." ;;
      tls) status=fail detail="${host}: TLS failed. The firewall closed the connection, because it blocks this name or inspects the traffic. Allow the host, without TLS inspection." ;;
      *) status=fail detail="${host}: HTTPS failed (curl exit ${rc})." ;;
    esac
    [[ "$status" == "fail" && "$req" != "1" ]] && { status=warn; detail+=" This channel is optional."; }
    [[ "$status" == "fail" ]] && failed=1
    echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check "channel:${host}" "$status" "$detail")"
  done <<<"${out//$'\r'/}"
  if [[ "$out" != *FDAI_PROBE_DONE* ]]; then
    echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check channel-probe unverified "The probe did not finish, so outbound access is not proven.")"
    failed=1
  fi
  return "$failed"
}

# Print one fact about a failed test for the network team. A fact is not a check: it never changes the
# result or the number of failed checks. Takes jq arguments; the last one builds the object.
fdai_net_fact() {
  local fact
  fact="$(jq -cn "$@" 2>/dev/null)" && [[ -n "$fact" ]] && echo "FDAI_NETWORK_EVIDENCE_JSON=${fact}"
  return 0
}

# One short printable line of a command message.
fdai_net_one_line() { tr '\n\r\t|' '    ' | LC_ALL=C tr -cd '[:print:]' | sed 's/  */ /g; s/^ //; s/ $//' | cut -c1-200; }

# Facts from the output of the probe: the container's own addresses, and how each address ended.
fdai_net_probe_facts() {
  local tag req host rc http ip dns connect tls tries tcp addr error
  while IFS='|' read -r tag req host rc http ip dns connect tls tries tcp addr error; do
    case "$tag" in
      FDAI_PROBE_SELF) fdai_net_fact --arg ip "$req" --arg dns "$host" '{kind:"probe", addresses:($ip | split(",")), dns_servers:($dns | split(","))}' ;;
      FDAI_PROBE)
        [[ "$tcp" =~ ^[0-9]+$ ]] && connect="" || tcp="${tcp//[^a-z]/}"
        fdai_net_fact --arg host "$host" --arg req "$req" --arg rc "$rc" --arg http "$http" --arg ip "${ip:-$addr}" --arg tries "$tries" \
          --arg dns "$dns" --arg connect "$connect" --arg tls "$tls" --arg tcp "$tcp" --arg error "$(fdai_net_one_line <<<"$error")" \
          --arg stage "$(fdai_net_probe_stage "$rc" "$dns" "$tls" "$tcp")" '
          def ms: (sub(","; ".") | tonumber? // 0) as $s | if $s > 0 then ($s * 1000 | ceil) else null end;
          {kind:"channel", host:$host, required:($req == "1"), stage:$stage, curl_exit:$rc, http:$http, ip:$ip,
            attempts:($tries | tonumber? // null), dns_ms:($dns | ms), tcp_ms:($tcp | tonumber? // ($connect | ms)), tls_ms:($tls | ms), error:$error}' ;;
    esac
  done
}

# Facts from Azure that explain a failed probe. Reads only. A fact that cannot be read says so.
#   fdai_net_azure_facts RG VNET SUBNET CONTAINER [LOGS_ERROR]
fdai_net_azure_facts() {
  local rg="$1" vnet="$2" subnet="$3" name="$4" logs_error="${5:-}" err json hub table
  local peer='def to($id): select((.remoteVirtualNetwork.id // "" | ascii_downcase) == ($id | ascii_downcase));
    [$v.virtualNetworkPeerings[]? | to($id)][0] as $p | if $p == null then {kind:"peering", side:$side, missing:true}
    else {kind:"peering", side:$side, name:$p.name, state:$p.peeringState, vnet_access:$p.allowVirtualNetworkAccess, forwarded_traffic:$p.allowForwardedTraffic} end'
  local unread='{kind:$kind, side:$side, unread:true, error:$error}'
  err="$(mktemp)"
  if json="$(az network vnet show -g "$rg" -n "$vnet" -o json --only-show-errors 2>"$err")" && jq -e .id >/dev/null 2>&1 <<<"$json"; then
    fdai_net_fact --argjson v "$json" '{kind:"vnet", name:$v.name, ranges:$v.addressSpace.addressPrefixes, dns_servers:($v.dhcpOptions.dnsServers // [])}'
    if [[ -n "$NET_HUB_VNET_ID" ]]; then
      fdai_net_fact --argjson v "$json" --arg id "$NET_HUB_VNET_ID" --arg side fdai "$peer"
      if hub="$(fdai_net_hub_json 2>"$err")" && jq -e . >/dev/null 2>&1 <<<"$hub"; then
        fdai_net_fact --argjson v "$hub" --arg id "$(jq -r .id <<<"$json")" --arg side hub "$peer"
      else
        fdai_net_fact --arg kind peering --arg side hub --arg error "$(fdai_net_one_line <"$err")" "$unread"
      fi
    fi
    table="$(jq -r --arg s "$subnet" 'first(.subnets[]? | select(.name == $s) | .routeTable.id) // empty' <<<"$json")"
    if [[ -z "$table" ]]; then
      [[ "$EGRESS_MODE" != "udr" ]] || fdai_net_fact --arg s "$subnet" '{kind:"route", subnet:$s, missing:true}'
    elif json="$(az network route-table show --ids "$table" -o json --only-show-errors 2>"$err")" && jq -e . >/dev/null 2>&1 <<<"$json"; then
      fdai_net_fact --argjson t "$json" --arg s "$subnet" '{kind:"route", subnet:$s, table:$t.name,
        routes:[$t.routes[]? | {prefix:.addressPrefix, type:.nextHopType, next_hop:(.nextHopIpAddress // "")}][:5]}'
    else
      fdai_net_fact --arg kind route --arg side "" --arg error "$(fdai_net_one_line <"$err")" "$unread"
    fi
  else
    fdai_net_fact --arg kind vnet --arg side "" --arg error "$(fdai_net_one_line <"$err")" "$unread"
  fi
  if json="$(az container show -g "$rg" -n "$name" -o json --only-show-errors 2>"$err")" && jq -e . >/dev/null 2>&1 <<<"$json"; then
    fdai_net_fact --argjson c "$json" --arg logs "$(fdai_net_one_line <<<"$logs_error")" '$c.containers[0].instanceView as $i
      | {kind:"container", address:($c.ipAddress.ip // ""), state:($i.currentState.state // $c.instanceView.state // ""), exit_code:$i.currentState.exitCode,
        events:[($c.instanceView.events[]?, $i.events[]?) | "\(.name // ""): \(.message // "")" | gsub("[[:cntrl:]]+"; " ") | .[:160]][-5:], logs_error:$logs}'
  else
    fdai_net_fact --arg kind container --arg side "" --arg error "$(fdai_net_one_line <"$err")" "$unread"
  fi
  rm -f "$err"
}

# Range of the test subnet: the usual place at .192, or the first free one in a VNet that has other subnets.
fdai_net_probe_range() {
  local start ranges
  read -r start _ <<<"$(fdai_net_range "$3")"
  start=$(( start + 192 ))
  ranges="$(fdai_net_subnet_ranges "$(az network vnet show -g "$1" -n "$2" -o json --only-show-errors 2>/dev/null || echo '{}')")"
  # fdai-ignore: fdai-ql/shell-cmdi reason=start is a number that fdai_net_range calculated from a checked address
  fdai_net_free_block "$3" "$ranges" "$(( start >> 24 & 255 )).$(( start >> 16 & 255 )).$(( start >> 8 & 255 )).$(( start & 255 ))/28" 28
}

# Subnet of the temporary test container. The caller sets it from the naming rules.
FDAI_PROBE_SUBNET="${FDAI_PROBE_SUBNET:-snet-fdai-probe}"

# Test every channel from inside the spoke with a temporary container that has no public IP.
#   fdai_net_probe RG VNET REGION CIDR RUNTIME RELEASE_HUB_URL [MORE HOSTS...]
fdai_net_probe() {
  local rg="$1" vnet="$2" region="$3" cidr="$4" runtime="$5" release_hub="$6" subnet="$FDAI_PROBE_SUBNET" name script out="" read_now logs_error="" rc=0 prefix="${4##*/}" err shown="" line deadline way_in=""
  if (( prefix > 24 )); then
    echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check channel-probe unverified "The live probe needs a /24 or larger VNet; ${cidr} has no free range.")"
    return 1
  fi
  name="${FDAI_PROBE_NAME:-ci-fdai-probe-$(date +%s)}"
  fdai_net_step probe
  fdai_net_log "Testing outbound channels from inside ${vnet} (temporary container ${name}, no public IP)..."
  if ! az network vnet subnet show -g "$rg" --vnet-name "$vnet" -n "$subnet" >/dev/null 2>&1; then
    az network vnet subnet create -g "$rg" --vnet-name "$vnet" -n "$subnet" --address-prefixes "$(fdai_net_probe_range "$rg" "$vnet" "$cidr")" \
      --default-outbound-access false --delegations Microsoft.ContainerInstance/containerGroups "${EGRESS_SUBNET_ARGS[@]}" -o none
  fi
  script="$(FDAI_NET_REGION="$region" fdai_net_probe_script "$runtime" "$release_hub" "${@:7}" | base64 | tr -d '\n')"
  err="$(mktemp)"
  if az container create -g "$rg" -n "$name" -l "$region" --image "${FDAI_PROBE_IMAGE:-mcr.microsoft.com/azurelinux/base/core:3.0}" \
    --os-type Linux --cpu 0.5 --memory 0.5 --restart-policy Never --vnet "$vnet" --subnet "$subnet" \
    --command-line "/bin/bash -c 'echo ${script} | base64 -d | bash'" -o none --only-show-errors 2>"$err"; then # fdai-ignore: fdai-ql/shell-cmdi reason=the script is base64 text, and fdai_net_probe_script quotes each host name with %q
    fdai_net_step channels
    # The last try can start just before the limit and take 15 seconds, and the logs arrive late.
    deadline=$(( SECONDS + FDAI_PROBE_RETRY_SECS + 60 ))
    while (( SECONDS < deadline )); do
      # A failed read keeps the output that already arrived, and its reason if no later read works.
      if read_now="$(az container logs -g "$rg" -n "$name" --only-show-errors 2>"$err")"; then
        out="$read_now" logs_error=""
      else
        logs_error="$(<"$err")"
      fi
      if [[ -n "${FDAI_PROBE_WAY_IN:-}" && -z "$way_in" && "$out" == *FDAI_PROBE_SELF\|* ]]; then
        way_in="${out#*FDAI_PROBE_SELF|}" way_in="${way_in%%[|,]*}"
        fdai_net_way_in "$way_in"
        way_in=done
      fi
      [[ "$out" == *FDAI_PROBE_DONE* ]] && break
      # Show each channel as soon as it answers. The last line can be incomplete, so it waits for the
      # next read. The verdict below prints every channel again and decides the result.
      while IFS= read -r line; do
        [[ -n "$line" && "$shown" != *"$line"* ]] || continue
        shown+="${line}"$'\n'
        echo "$line"
      done < <([[ "$out" == *$'\n'* ]] && fdai_net_probe_verdict <<<"${out%$'\n'*}"$'\nFDAI_PROBE_DONE')
      sleep 5
    done
  else
    echo "ERROR: the probe container could not start: $(tr '\n' ' ' <"$err" | cut -c1-400)" >&2
  fi
  rm -f "$err"
  fdai_net_probe_verdict <<<"$out" || rc=1
  if (( rc )); then
    # The container and its subnet are deleted below, so the facts are read first.
    fdai_net_probe_facts <<<"${out//$'\r'/}" || true
    fdai_net_azure_facts "$rg" "$vnet" "$subnet" "$name" "$logs_error" || true
  fi
  if [[ "$EGRESS_MODE" == "nat" ]]; then
    # Measured: a container in a subnet without any outbound path still reached the Internet
    # through the platform, so only a udr route makes this probe conclusive.
    echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check nat-path unverified "The probe cannot show that traffic used the NAT gateway. Check it after deployment.")"
  fi
  fdai_net_step cleanup
  az container delete -g "$rg" -n "$name" --yes -o none 2>/dev/null || true
  [[ "${FDAI_PROBE_KEEP_SUBNET:-0}" == "1" ]] || fdai_net_probe_delete_subnet "$rg" "$vnet"
  return "$rc"
}

# Users open an internal Console from the company network, and only that network can show whether it reaches
# the FDAI VNet. This computer asks the test container on the port of the Console. Nothing listens there,
# so "refused" is the answer of the container and proves the way there and back. Silence proves nothing
# about other computers, so this is never a failure.
#   fdai_net_way_in ADDRESS
fdai_net_way_in() {
  local ip="$1" rc=0
  [[ "$ip" =~ ^[0-9]+(\.[0-9]+){3}$ ]] || return 0
  curl -s -o /dev/null --noproxy '*' --connect-timeout 5 -m 8 "http://${ip}:443/" 2>/dev/null || rc=$?
  case "$rc" in
    28) echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check console-path warn "This computer gets no answer from the FDAI network (${ip}, TCP 443). The Console will not open from here until the firewall and the routes allow TCP 443 from the user computers to the range of the FDAI VNet.")" ;;
    0|7|52|56) echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check console-path pass "This computer reaches the FDAI network (${ip}, TCP 443), so the Console can open from here after the installation.")" ;;
    *) echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check console-path unverified "The way from this computer to the FDAI network could not be tested (curl exit ${rc}).")" ;;
  esac
}

fdai_net_probe_delete_subnet() {
  local _
  for _ in 1 2 3 4 5 6; do
    az network vnet subnet delete -g "$1" --vnet-name "$2" -n "$FDAI_PROBE_SUBNET" -o none 2>/dev/null && break
    sleep "${FDAI_PROBE_POLL_SECS:-10}"
  done
  # Until Hub v0.2.39 the test subnet always had this name, and a run that was stopped left it behind.
  if [[ "$FDAI_PROBE_SUBNET" != "snet-fdai-probe" ]] && az network vnet subnet show -g "$1" --vnet-name "$2" -n snet-fdai-probe >/dev/null 2>&1; then
    az network vnet subnet delete -g "$1" --vnet-name "$2" -n snet-fdai-probe -o none 2>/dev/null || true
  fi
}

# An installation can start without the network test. These functions then test the outbound path beside the
# first stages, say what each blocked address means, and wait only for the addresses without which Azure
# cannot start a container.
FDAI_PROBE_PID=""
FDAI_PROBE_OUT=""
FDAI_PROBE_BG_NAME=""
FDAI_PROBE_ARGS=()
FDAI_NET_WAIT_SECS="${FDAI_NET_WAIT_SECS:-3600}"

#   fdai_net_probe_start RG VNET REGION CIDR RUNTIME RELEASE_HUB_URL
fdai_net_probe_start() {
  local prefix="${4##*/}"
  [[ "${EGRESS_MODE:-}" == "udr" && "${FDAI_NET_PROBE_DURING_INSTALL:-1}" == "1" ]] || return 0
  if (( prefix > 24 )); then
    fdai_net_log "NOTE: ${4} has no free range for the outbound test, so blocked addresses are not listed in this run."
    return 0
  fi
  FDAI_PROBE_ARGS=("$@")
  # The subnet is made here and deleted later in the foreground: Azure refuses two changes of one VNet at once.
  if ! az network vnet subnet show -g "$1" --vnet-name "$2" -n "$FDAI_PROBE_SUBNET" >/dev/null 2>&1 \
    && ! az network vnet subnet create -g "$1" --vnet-name "$2" -n "$FDAI_PROBE_SUBNET" --address-prefixes "$(fdai_net_probe_range "$1" "$2" "$4")" \
      --default-outbound-access false --delegations Microsoft.ContainerInstance/containerGroups "${EGRESS_SUBNET_ARGS[@]}" -o none 2>/dev/null; then
    fdai_net_log "NOTE: the subnet for the outbound test could not be created, so blocked addresses are not listed in this run."
    FDAI_PROBE_ARGS=()
    return 0
  fi
  FDAI_PROBE_OUT="$(mktemp "${TMPDIR:-/tmp}/.fdai-probe-XXXXXX")"
  TEMP_FILES+=("$FDAI_PROBE_OUT")
  fdai_net_log "Testing the outbound path beside the installation. The installation does not wait for it now."
  FDAI_PROBE_BG_NAME="ci-fdai-probe-$(date +%s)"
  ( trap - EXIT INT TERM; FDAI_PROBE_NAME="$FDAI_PROBE_BG_NAME" FDAI_PROBE_KEEP_SUBNET=1 fdai_net_probe "$@" ) </dev/null >"$FDAI_PROBE_OUT" 2>&1 &
  FDAI_PROBE_PID=$!
}

# Stop the test when the installation ends early. Azure deletes the container after the command returns.
# A result that is ready is shown first, because a blocked address is a frequent cause of the failure.
# $1 is the exit code. A run that somebody stopped (128 and more) has only a few seconds, so it shows nothing.
fdai_net_probe_abort() {
  [[ -n "$FDAI_PROBE_PID" ]] || return 0
  if (( ${1:-1} < 128 )) && ! kill -0 "$FDAI_PROBE_PID" 2>/dev/null; then
    fdai_net_probe_finish failed || true
    return 0
  fi
  _fdai_stop_tree "$FDAI_PROBE_PID"
  FDAI_PROBE_PID=""
  az container delete -g "${FDAI_PROBE_ARGS[0]}" -n "$FDAI_PROBE_BG_NAME" --yes -o none >/dev/null 2>&1 </dev/null || true
}

# Addresses without which Azure starts no container in the new network. AKS nodes also load their packages.
fdai_net_is_essential() {
  local host hosts=("${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}" https://mcr.microsoft.com)
  [[ "${FDAI_PROBE_ARGS[4]:-}" != "aks" ]] \
    || hosts+=("${FDAI_ARM_ENDPOINT:-https://management.azure.com}" packages.microsoft.com acs-mirror.azureedge.net packages.aks.azure.com)
  for host in "${hosts[@]}"; do
    host="${host#*://}"
    [[ "$1" != "${host%%/*}" ]] || return 0
  done
  return 1
}

# What does not work while an address is blocked.
fdai_net_blocked_effect() {
  local graph="${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}" arm="${FDAI_ARM_ENDPOINT:-https://management.azure.com}" hub="${FDAI_PROBE_ARGS[5]:-}"
  hub="${hub#*://}"
  if fdai_net_is_essential "$1"; then
    echo "Azure cannot start the apps or read their secrets."
    return 0
  fi
  case "$1" in
    "${graph#*://}") echo "The Console cannot read names, groups and photos of people, and cannot send approval mail." ;;
    "${arm#*://}") echo "FDAI cannot read or change Azure resources, so the Console stays empty." ;;
    *.login.microsoft.com|*.identity.azure.net) echo "FDAI cannot sign in to Azure, so the Console stays empty. The firewall list names this address as *.${1#*.}." ;;
    "${hub%%/*}") echo "The Console cannot see or install new versions." ;;
    global.handler.control.monitor.azure.com) echo "FDAI cannot send its own metrics to Azure Monitor." ;;
    *) echo "A part of FDAI that needs this address does not work." ;;
  esac
}

# Hosts with a failed or optional blocked channel in probe output on stdin.
fdai_net_blocked_hosts() {
  sed -n 's/.*FDAI_NETWORK_CHECK_JSON=//p' | jq -r 'select((.id | startswith("channel:")) and (.status == "fail" or .status == "warn")) | .id[8:]' 2>/dev/null
}

# Show the result of the test, and wait while an essential address is blocked. With "report" (the installation is
# finished) or "failed" (it stops) it never waits.
fdai_net_probe_finish() {
  local host essential=() optional=() began="$SECONDS" out blocked
  [[ -n "$FDAI_PROBE_PID" ]] || return 0
  if kill -0 "$FDAI_PROBE_PID" 2>/dev/null; then fdai_net_log "Waiting for the result of the outbound test..."; fi
  wait "$FDAI_PROBE_PID" || true
  FDAI_PROBE_PID=""
  out="$(<"$FDAI_PROBE_OUT")"
  printf '%s\n' "$out"
  while IFS= read -r host; do
    if [[ "${1:-}" == "failed" ]]; then
      echo "[network-egress] WARN: ${host} is blocked from the new network. $(fdai_net_blocked_effect "$host") Allow TCP 443 to it for ${FDAI_PROBE_ARGS[3]} on the firewall at ${EGRESS_NEXT_HOP_IP:-the next hop}, then resume." >&2
    elif [[ "${1:-}" != "report" ]] && fdai_net_is_essential "$host"; then
      essential+=("$host")
    else
      optional+=("$host")
      echo "[network-egress] WARN: ${host} is blocked from the new network. The installation continues. $(fdai_net_blocked_effect "$host") Allow it on the firewall at any time; nothing must be installed again." >&2
    fi
  done < <(fdai_net_blocked_hosts <<<"$out")
  while (( ${#essential[@]} > 0 )); do
    if (( SECONDS - began >= FDAI_NET_WAIT_SECS )); then
      echo "ERROR: the new network still cannot reach ${essential[*]} over TCP 443, so Azure cannot start containers there. Allow these addresses on the firewall at ${EGRESS_NEXT_HOP_IP:-the next hop}, then resume." >&2
      fdai_net_probe_delete_subnet "${FDAI_PROBE_ARGS[0]}" "${FDAI_PROBE_ARGS[1]}"
      return 1
    fi
    echo "[network-egress] WARN: the installation waits, because Azure cannot start containers while ${essential[*]} is blocked. Allow TCP 443 to it for ${FDAI_PROBE_ARGS[3]} on the firewall at ${EGRESS_NEXT_HOP_IP:-the next hop}. The installation then continues by itself ($(( (SECONDS - began) / 60 )) of $(( FDAI_NET_WAIT_SECS / 60 )) minutes)." >&2
    # The Hub ends a stage that shows no progress marker for 30 minutes.
    [[ -z "${_CURRENT_STAGE:-}" ]] || echo "FDAI_STAGE_START=${_CURRENT_STAGE}"
    sleep "${FDAI_PROBE_POLL_SECS:-10}"
    out="$(FDAI_PROBE_KEEP_SUBNET=1 FDAI_PROBE_RETRY_SECS=45 fdai_net_probe "${FDAI_PROBE_ARGS[@]}" 2>&1 || true)"
    grep 'FDAI_NETWORK_CHECK_JSON=' <<<"$out" || true
    if [[ "$out" == *'"channel-probe"'* ]]; then continue; fi
    essential=()
    blocked="$(fdai_net_blocked_hosts <<<"$out")"
    while IFS= read -r host; do if fdai_net_is_essential "$host"; then essential+=("$host"); fi; done <<<"$blocked"
    for host in "${optional[@]}"; do
      grep -qxF "$host" <<<"$blocked" || fdai_net_log "${host} answers now from the new network."
    done
    mapfile -t optional < <(for host in "${optional[@]}"; do if grep -qxF "$host" <<<"$blocked"; then echo "$host"; fi; done)
    (( ${#essential[@]} > 0 )) || fdai_net_log "The essential addresses answer now. The installation continues."
  done
  fdai_net_probe_delete_subnet "${FDAI_PROBE_ARGS[0]}" "${FDAI_PROBE_ARGS[1]}"
}
