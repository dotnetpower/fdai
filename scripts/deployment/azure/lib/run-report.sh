#!/usr/bin/env bash
# Report the real state of the resources at the end of an installation. The Hub stores these lines with the
# output of the run, so an engineer sees at once what exists, what runs, and what differs from the plan.
#
# Each line is FDAI_RUN_FACT_JSON={"group","name","state","detail"}. state is "ok", "attention" or "unknown".
# This file only reads. A resource that cannot be read is "unknown", and it never stops the installation.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

fdai_run_fact() {
  echo "FDAI_RUN_FACT_JSON=$(jq -cn --arg g "$1" --arg n "$2" --arg s "$3" --arg d "$4" '{group:$g, name:$n, state:$s, detail:($d | gsub("[[:cntrl:]]+"; " ") | .[:600])}')"
}

# Turn a JSON list of {name, state, detail} on stdin into facts of one group.
fdai_run_facts_from() {
  jq -c --arg g "$1" '.[]? | {group:$g, name, state, detail:((.detail // "") | gsub("[[:cntrl:]]+"; " ") | .[:600])}' 2>/dev/null | sed 's/^/FDAI_RUN_FACT_JSON=/' || true
}

# Run a read command and give its JSON, or report the group as unknown.
fdai_run_read() {
  local group="$1" err out
  shift
  err="$(mktemp)"
  if out="$("$@" -o json --only-show-errors 2>"$err" </dev/null)" && jq -e . >/dev/null 2>&1 <<<"$out"; then
    printf '%s' "$out"
  else
    fdai_run_fact "$group" "(could not be read)" unknown "$(tr '\n' ' ' <"$err" | cut -c1-300)" >&3
    printf 'null'
  fi
  rm -f "$err"
}

fdai_run_facts_apps() {
  fdai_run_read "Container apps" az containerapp list -g "$1" 3>&1 >"$2.apps"
  jq -c '[.[]? | .properties as $p | {name,
    state:(if $p.provisioningState == "Succeeded" and ($p.latestReadyRevisionName // "") != "" and $p.latestReadyRevisionName == $p.latestRevisionName then "ok" else "attention" end),
    detail:"provisioning \($p.provisioningState), ready revision \($p.latestReadyRevisionName // "none") of \($p.latestRevisionName // "none"), replicas \($p.template.scale.minReplicas // 0) to \($p.template.scale.maxReplicas // "default"), image \($p.template.containers[0].image // "none"), ingress \(if $p.configuration.ingress then (if $p.configuration.ingress.external then "outside the environment " else "environment only " end) + ($p.configuration.ingress.fqdn // "") else "none" end)"}]' "$2.apps" | fdai_run_facts_from "Container apps"
  # Replica restarts and failed probes are visible only in the revision.
  local app rev
  while IFS=$'\t' read -r app rev; do
    [[ -n "$rev" ]] || continue
    az containerapp replica list -g "$1" -n "$app" --revision "$rev" -o json --only-show-errors 2>/dev/null </dev/null \
      | jq -c --arg app "$app" '[.[]? | {name:"\($app) replica \(.name | split("-")[-1])", state:(if ([.properties.containers[]?.restartCount // 0] | add // 0) > 0 or any(.properties.containers[]?; .ready != true) then "attention" else "ok" end),
        detail:([.properties.containers[]? | "\(.name) \(.runningState // "unknown"), ready \(.ready // false), restarts \(.restartCount // 0)\(if (.runningStateDetails // "") != "" then ", " + .runningStateDetails else "" end)"] | join("; "))}]' 2>/dev/null \
      | fdai_run_facts_from "Container replicas"
  done < <(jq -r '.[]? | [.name, (.properties.latestRevisionName // "")] | @tsv' "$2.apps")
}

fdai_run_facts_network() {
  local rg="$1" tmp="$2"
  fdai_run_read "Private endpoints" az network private-endpoint list -g "$rg" 3>&1 >"$tmp.pe"
  jq -c '[.[]? | ((.privateLinkServiceConnections // []) + (.manualPrivateLinkServiceConnections // []))[0] as $c | {name,
      state:(if .provisioningState == "Succeeded" and $c.privateLinkServiceConnectionState.status == "Approved" then "ok" else "attention" end),
      detail:"provisioning \(.provisioningState), connection \($c.privateLinkServiceConnectionState.status // "unknown")\([.customDnsConfigs[]? | ", \(.fqdn) = \(.ipAddresses | join(" "))"] | join(""))"}]' "$tmp.pe" | fdai_run_facts_from "Private endpoints"
  fdai_run_read "Virtual networks" az network vnet list -g "$rg" 3>&1 >"$tmp.vnet"
  jq -c '[.[]? | {name, state:(if .provisioningState == "Succeeded" then "ok" else "attention" end),
      detail:"range \(.addressSpace.addressPrefixes | join(" ")), DNS \((.dhcpOptions.dnsServers // []) | if length > 0 then join(" ") else "Azure" end), subnets \([.subnets[]? | "\(.name) \(.addressPrefix // (.addressPrefixes // [] | join(" ")))\(if .routeTable then " with route table" else "" end)"] | join(", "))"}]' "$tmp.vnet" | fdai_run_facts_from "Virtual networks"
  jq -c '[.[]? | .name as $v | .virtualNetworkPeerings[]? | {name:"\($v) to \(.remoteVirtualNetwork.id | split("/")[-1])",
      state:(if .peeringState == "Connected" and .peeringSyncLevel == "FullyInSync" and .allowForwardedTraffic then "ok" else "attention" end),
      detail:"peering \(.name), \(.peeringState), \(.peeringSyncLevel // "unknown"), forwarded traffic \(.allowForwardedTraffic)"}]' "$tmp.vnet" | fdai_run_facts_from "Peerings"
  fdai_run_read "Route tables" az network route-table list -g "$rg" 3>&1 >"$tmp.rt"
  jq -c --arg hop "${EGRESS_NEXT_HOP_IP:-}" '[.[]? | [.routes[]? | select(.addressPrefix == "0.0.0.0/0")][0] as $d | {name,
      state:(if $hop == "" or $d.nextHopIpAddress == $hop then "ok" else "attention" end),
      detail:"\([.routes[]? | "\(.addressPrefix) to \(.nextHopIpAddress // .nextHopType)"] | join(", "))\(if $hop != "" and $d.nextHopIpAddress != $hop then " (expected default next hop \($hop))" else "" end), \((.subnets // []) | length) subnets"}]' "$tmp.rt" | fdai_run_facts_from "Route tables"
  fdai_run_read "Public IP addresses" az network public-ip list -g "$rg" 3>&1 >"$tmp.ip"
  if [[ "$(jq 'if type == "array" then length else -1 end' "$tmp.ip")" == "0" ]]; then
    fdai_run_fact "Public IP addresses" "$rg" ok "none in the resource group"
  else
    EGRESS_MODE_FACT="${EGRESS_MODE:-}" jq -c '[.[]? | {name, state:(if env.EGRESS_MODE_FACT == "udr" then "attention" else "ok" end), detail:"\(.ipAddress // "no address"), used by \(.ipConfiguration.id // .natGateway.id // "nothing" | split("/")[-1])"}]' "$tmp.ip" | fdai_run_facts_from "Public IP addresses"
  fi
}

fdai_run_facts_data() {
  local rg="$1" tmp="$2"
  fdai_run_read "Data and secrets" az resource list -g "$rg" --query "[?type=='Microsoft.KeyVault/vaults' || type=='Microsoft.Storage/storageAccounts' || type=='Microsoft.ContainerRegistry/registries' || type=='Microsoft.DBforPostgreSQL/flexibleServers' || type=='Microsoft.CognitiveServices/accounts' || type=='Microsoft.ContainerService/managedClusters' || type=='Microsoft.App/managedEnvironments'].{name:name,type:type,id:id}" 3>&1 >"$tmp.res"
  local name type id
  while IFS=$'\t' read -r name type id; do
    az resource show --ids "$id" -o json --only-show-errors 2>/dev/null </dev/null \
      | NETWORK_MODE_FACT="${NETWORK_MODE:-public}" jq -c '[{name:"\(.name) (\(.type | split("/")[-1]))",
          state:(if ((.properties.provisioningState // .properties.state // "Succeeded") | IN("Succeeded", "Ready"))
              and (env.NETWORK_MODE_FACT == "public" or (.type | test("managedEnvironments|managedClusters"; "i")) or (.properties.publicNetworkAccess // .properties.network.publicNetworkAccess // "Disabled") == "Disabled") then "ok" else "attention" end),
          detail:"state \(.properties.provisioningState // .properties.state // "unknown"), public access \(.properties.publicNetworkAccess // .properties.network.publicNetworkAccess // "not stated"), region \(.location)"}]' 2>/dev/null \
      | fdai_run_facts_from "Data and platform" &
  done < <(jq -r '.[]? | [.name, .type, .id] | @tsv' "$tmp.res")
  wait
}

# Print every fact about a resource group. Runs the groups at the same time; takes about ten seconds.
fdai_run_facts() {
  local rg="$1" dir part
  command -v jq >/dev/null 2>&1 || return 0
  az group show -n "$rg" -o none >/dev/null 2>&1 </dev/null || return 0
  dir="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-facts-XXXXXX")" || return 0
  for part in apps network data; do
    # fdai-ignore: fdai-ql/shell-unbounded-loop reason=a fixed list of three parts, and the wait below collects them
    ( trap - EXIT INT TERM; set +e; "fdai_run_facts_${part}" "$rg" "${dir}/${part}" ) >"${dir}/${part}.out" 2>/dev/null &
  done
  wait
  cat "$dir"/*.out
  rm -rf "$dir"
  return 0
}
