#!/usr/bin/env bash
# Compare a running installation with its plan, before a new run changes anything. Somebody can delete or
# change a resource by hand, so the operator must see what differs, and what this run does about it.
#
# It only reads, keeps nothing on disk, and prints results with the function fdai_net_check:
#   warn        this run corrects the difference, or leaves it and says so
#   fail        the run cannot decide or correct it, so it must stop before the first change
#   unverified  the state cannot be read
# Source it after network-egress.sh and plan-check.sh.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Print a resource as JSON. Without an answer, print nothing and return 1.
_fdai_drift_az() { az "$@" --subscription "$_FDAI_DRIFT_SUB" -o json --only-show-errors 2>/dev/null </dev/null; }

# A read that fails is a line of its own, so a missing answer is never "no difference".
_fdai_drift_unread() { jq -cn --arg n "$1" '{issue: "unread", name: $n}'; }

# The group can hold resources of other people. jq filter for those of this installation: by tag or by name.
_fdai_drift_own() {
  jq -c --args '($ARGS.positional | map(select(. != "") | ascii_downcase)) as $names
    | map(select((.tags // {})["fdai:managed"] == "true" or (.name | ascii_downcase | IN($names[]))))' \
    "${CA_CONSOLE_NAME:-}" "${CA_OPERATOR_NAME:-}" "${CA_CORE_NAME:-}" "${CA_POSTGRES_NAME:-}" "${PE_ACR_NAME:-}" "${PE_KV_NAME:-}" "${PE_PG_NAME:-}" "${PE_FILE_NAME:-}" "${PE_AI_NAME:-}" \
    "${KEY_VAULT_NAME:-}" "${STORAGE_ACCOUNT:-}" "${ACR_NAME:-}" "${PG_SERVER:-}" "${AI_ACCOUNT_NAME:-}"
}

_fdai_drift_endpoints() {
  local json
  json="$(_fdai_drift_az network private-endpoint list -g "$RG")" || { _fdai_drift_unread "private endpoints"; return 0; }
  # "Rejected" and "Pending" are decisions of a person. "Disconnected" means that the target went away.
  jq -c '.[] | ((.privateLinkServiceConnections // []) + (.manualPrivateLinkServiceConnections // []))[0].privateLinkServiceConnectionState.status as $s
    | select($s != "Approved") | {issue: (if $s == "Rejected" or $s == "Pending" then "refused" else "cut" end), name}' < <(_fdai_drift_own <<<"$json")
}

_fdai_drift_addresses() {
  local json
  [[ "${EGRESS_MODE:-}" == "udr" ]] || return 0
  json="$(_fdai_drift_az network public-ip list -g "$RG")" || { _fdai_drift_unread "public IP addresses"; return 0; }
  jq -c '.[] | {issue: "address", name}' <<<"$json"
}

_fdai_drift_apps() {
  local json
  [[ "$RUNTIME" == "aca" ]] || return 0
  json="$(_fdai_drift_az containerapp list -g "$RG")" || { _fdai_drift_unread "container apps"; return 0; }
  jq -c --arg reg "${ACR_NAME:-}" '.[] | . as $a | .properties as $p
    | (if ($p.runningStatus // "Running") == "Stopped" then {issue: "stopped", name: $a.name}
       elif ($p.latestReadyRevisionName // "") != ($p.latestRevisionName // "") then {issue: "unready", name: $a.name} else empty end),
      (if $reg != "" and any($p.template.containers[]?; .image | startswith($reg + ".") | not) then {issue: "image", name: $a.name} else empty end)' < <(_fdai_drift_own <<<"$json")
}

# Print the resource $1 when it accepts public traffic.
_fdai_drift_public() {
  _fdai_drift_az resource show --ids "$1" \
    | jq -c 'select((.properties.publicNetworkAccess // .properties.network.publicNetworkAccess // "Disabled") != "Disabled") | {issue: "public", name}' 2>/dev/null || true
}

# $1 is the VNet as JSON, $2 the subnet of the apps.
_fdai_drift_vnet() {
  [[ "$EGRESS_MODE" != "udr" ]] || jq -c --arg n "$2" '.subnets[]? | select(.name == $n and .routeTable == null) | {issue: "noroute", name}' <<<"$1"
  jq -c '.virtualNetworkPeerings[]? | select(.peeringState != "Connected") | {issue: "peering", name}' <<<"$1"
  [[ -z "${NET_HUB_VNET_ID:-}" ]] || jq -c --arg hub "$NET_HUB_VNET_ID" '($hub | ascii_downcase) as $h
    | select([.virtualNetworkPeerings[]? | select((.remoteVirtualNetwork.id // "" | ascii_downcase) == $h)] == []) | {issue: "nopeering", name: ($hub | split("/") | last)}' <<<"$1"
}

# fdai_drift_check SUBSCRIPTION: print the differences of the installation in $RG.
fdai_drift_check() {
  local app="" list planned vnet="" diff names route issue id any=0 own_route=false
  _FDAI_DRIFT_SUB="$1"
  if [[ -n "${EGRESS_MODE:-}" ]]; then app="${SUBNET_ACA:-}"; [[ "$RUNTIME" != "aks" ]] || app="${AKS_SUBNET_NAME:-}"; fi
  if ! list="$(_fdai_drift_az resource list -g "$RG")"; then
    fdai_net_check drift unverified "The resources of this installation cannot be read, so changes made by hand stay unknown."
    return 0
  fi
  planned="$(fdai_plan_resources "$1" "${AKS_VM_SIZE:-Standard_D2ds_v5}" 2>/dev/null || echo '[]')"
  # An old installation can keep its VNet under another name.
  [[ -z "$app" ]] || vnet="$(_fdai_drift_az network vnet show -g "$RG" -n "$RESOLVED_VNET_NAME" || true)"
  # The registry can be a shared one of another resource group.
  if [[ -n "${ACR_NAME:-}" ]] && ! jq -e --arg n "$ACR_NAME" 'any(.[]; (.name | ascii_downcase) == ($n | ascii_downcase))' <<<"$list" >/dev/null \
    && _fdai_drift_az acr show -n "$ACR_NAME" >/dev/null; then
    planned="$(jq -c --arg n "$ACR_NAME" 'map(select(.name != $n))' <<<"$planned")"
  fi
  # A subnet that was prepared before keeps its own route table, so the planned one does not exist.
  if jq -e --arg n "$app" 'any(.subnets[]?; .name == $n and .routeTable != null)' <<<"$vnet" >/dev/null 2>&1; then own_route=true; fi
  # Each reader prints short lines, so they can share one output.
  diff="$(
    jq -cn --argjson have "$(jq -c 'map((.type + "/" + .name) | ascii_downcase)' <<<"$list")" --argjson planned "$planned" --argjson own "$own_route" '
      $planned[] | select(.optional | not) | select($own and (.type | ascii_downcase) == "microsoft.network/routetables" | not) | select((.type + "/" + .name) | ascii_downcase | IN($have[]) | not) | {issue: "missing", name}'
    _fdai_drift_endpoints &
    _fdai_drift_addresses &
    _fdai_drift_apps &
    [[ -z "$vnet" ]] || _fdai_drift_vnet "$vnet" "$app"
    if [[ "$NETWORK_MODE" != "public" ]]; then
      while IFS= read -r id; do
        [[ -z "$id" ]] || _fdai_drift_public "$id" &
      done < <(jq -r '.[] | select(.type | ascii_downcase | IN("microsoft.keyvault/vaults", "microsoft.storage/storageaccounts", "microsoft.containerregistry/registries", "microsoft.dbforpostgresql/flexibleservers", "microsoft.cognitiveservices/accounts")) | .id' < <(_fdai_drift_own <<<"$list"))
    fi
    wait
  )"
  for issue in $(jq -rs '[.[].issue] | unique | .[]' <<<"$diff"); do
    names="$(jq -rs --arg i "$issue" '[.[] | select(.issue == $i) | .name] | unique | join(", ")' <<<"$diff")"
    any=1
    case "$issue" in
      missing) fdai_net_check drift-missing warn "Resources of this installation are missing: ${names}. This run creates them again. Data that was only in them is lost." ;;
      public) fdai_net_check drift-public warn "Public network access was turned on: ${names}. The plan is private, so this run turns it off again." ;;
      refused) fdai_net_check drift-endpoint fail "Somebody refused the connection of these private endpoints, or did not approve it: ${names}. This run does not overrule that decision. Approve the connections, or delete the endpoints so that the installation creates them again." ;;
      cut) fdai_net_check drift-endpoint warn "These private endpoints lost the connection to their resource: ${names}. This run creates them again." ;;
      address) fdai_net_check drift-address warn "The resource group has public IP addresses that are not in the plan: ${names}. This run leaves them. Delete them if nobody needs them." ;;
      noroute) fdai_net_check drift-route warn "The subnet ${names} lost its route table, so its traffic does not pass the firewall. This run attaches the route table again." ;;
      nopeering) fdai_net_check drift-peering warn "The VNet of this installation has no peering to the hub VNet ${names}. This run creates it again, or prints the command for the hub administrator." ;;
      peering) fdai_net_check drift-peering warn "The peering ${names} is not connected. This run connects it again, or prints the command for the hub administrator." ;;
      stopped) fdai_net_check drift-stopped warn "These apps were stopped by hand: ${names}. This run starts them again." ;;
      unready) fdai_net_check drift-apps warn "The newest revision of these apps does not run: ${names}. This run deploys them again." ;;
      image) fdai_net_check drift-image warn "These apps run an image from another registry: ${names}. This run sets the image of the release again." ;;
      unread) fdai_net_check drift unverified "These parts of the installation cannot be read: ${names}." ;;
    esac
  done
  if [[ -n "$vnet" && "$EGRESS_MODE" == "udr" ]]; then
    route="$(_fdai_drift_az network route-table show -g "$RG" -n "rt-${RESOLVED_VNET_NAME}" | jq -r 'first(.routes[]? | select(.addressPrefix == "0.0.0.0/0") | .nextHopIpAddress // .nextHopType) // empty' 2>/dev/null || true)"
    if [[ -n "$route" && "$route" != "$EGRESS_NEXT_HOP_IP" ]]; then
      any=1
      fdai_net_check drift-route warn "The default route of rt-${RESOLVED_VNET_NAME} goes to ${route}. The plan says ${EGRESS_NEXT_HOP_IP}, so this run changes it back."
    fi
    # Somebody can attach another route table in place of the one of the installation.
    fdai_net_existing_vnet_checks "$vnet" "$RUNTIME" "$app" "" "$SUBNET_PE" "" 1 | jq -c 'select(.status != "pass")'
  fi
  [[ "$any" -eq 1 ]] || fdai_net_check drift pass "The running installation matches its plan."
}

# Undo changes by hand that no later step of the installation notices: public access of the storage and AI
# accounts, and apps that were stopped. Every correction is a fact in the report of the run.
fdai_drift_correct() {
  local list line id name
  _FDAI_DRIFT_SUB="$1"
  if [[ "$NETWORK_MODE" != "public" ]] && list="$(_fdai_drift_az resource list -g "$RG")"; then
    while IFS= read -r id; do
      [[ -n "$id" && -n "$(_fdai_drift_public "$id")" ]] || continue
      if az resource update --ids "$id" --set properties.publicNetworkAccess=Disabled -o none --only-show-errors </dev/null; then
        fdai_drift_fact "${id##*/}" "Public network access was turned on. This run turned it off."
      else
        fdai_drift_fact "${id##*/}" "Public network access was turned on, and this account cannot turn it off."
      fi
    done < <(jq -r --arg st "${STORAGE_ACCOUNT:-}" --arg ai "${AI_ACCOUNT_NAME:-}" '.[] | select((.type | ascii_downcase | IN("microsoft.storage/storageaccounts", "microsoft.cognitiveservices/accounts")) and (.name | IN($st, $ai))) | .id' <<<"$list")
  fi
  while IFS= read -r line; do
    name="$(jq -r 'select(.issue == "stopped") | .name' <<<"$line")"
    [[ -n "$name" ]] || continue
    if az rest --method post --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}/subscriptions/$1/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${name}/start?api-version=2024-03-01" -o none --only-show-errors </dev/null; then
      fdai_drift_fact "$name" "The app was stopped by hand. This run started it."
    else
      fdai_drift_fact "$name" "The app was stopped by hand, and this account cannot start it."
    fi
  done < <(_fdai_drift_apps)
}

# Record a difference and what this run did about it.
fdai_drift_fact() {
  echo "[drift-check] WARN: $1: $2"
  ! declare -F fdai_run_fact >/dev/null || fdai_run_fact "Changed outside the installer" "$1" attention "$2"
}
