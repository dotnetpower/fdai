#!/usr/bin/env bash
# Private endpoint and private DNS of one Azure resource. The installer and the updater share it.
#
# Uses RG, REGION, SUB_HASH, PRIVATE_DNS_MODE (auto|existing), PRIVATE_DNS_RG, SKIP_DNS_VNET_LINK, the tag
# helpers of the caller, and FDAI_LOG_TAG. The virtual network must be in RG.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

verify_private_endpoint_and_dns() {
  local zone_name="$1" group_id="$2" target_id="$3" pe_name="$4" vnet_name="$5"
  local dns_rg="$RG"
  [[ "$PRIVATE_DNS_MODE" == "existing" ]] && dns_rg="$PRIVATE_DNS_RG"
  local zone_id vnet_id pe_json pe_prov pe_target pe_group dzg_zone
  zone_id="$(az network private-dns zone show -g "$dns_rg" -n "$zone_name" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$zone_id" ]]; then
    STAGE_DRIFT_REASON="Private DNS zone '${zone_name}' missing in '${dns_rg}'"
    return 1
  fi
  vnet_id="$(az network vnet show -g "$RG" -n "$vnet_name" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$vnet_id" ]]; then
    STAGE_DRIFT_REASON="VNet '${vnet_name}' missing for Private DNS link '${zone_name}'"
    return 1
  fi
  if [[ "$PRIVATE_DNS_MODE" != "existing" || "${SKIP_DNS_VNET_LINK:-0}" != "1" ]]; then
    if ! az network private-dns link vnet list -g "$dns_rg" -z "$zone_name" --query "[].virtualNetwork.id" -o tsv 2>/dev/null | grep -Fxiq "$vnet_id"; then
      STAGE_DRIFT_REASON="VNet link missing on Private DNS zone '${zone_name}'"
      return 1
    fi
  fi
  pe_json="$(az network private-endpoint show -g "$RG" -n "$pe_name" -o json 2>/dev/null || true)"
  if [[ -z "$pe_json" ]]; then
    STAGE_DRIFT_REASON="Private Endpoint '${pe_name}' missing"
    return 1
  fi
  pe_prov="$(printf '%s' "$pe_json" | jq -r '.provisioningState // empty')"
  pe_target="$(printf '%s' "$pe_json" | jq -r '.privateLinkServiceConnections[0].privateLinkServiceId // empty')"
  pe_group="$(printf '%s' "$pe_json" | jq -r '.privateLinkServiceConnections[0].groupIds[0] // empty')"
  if [[ "$pe_prov" != "Succeeded" ]]; then
    STAGE_DRIFT_REASON="Private Endpoint '${pe_name}' provisioningState='${pe_prov:-unknown}'"
    return 1
  fi
  if [[ "$(jq -r '.privateLinkServiceConnections[0].privateLinkServiceConnectionState.status // "Approved"' <<<"$pe_json")" == "Disconnected" ]]; then
    STAGE_DRIFT_REASON="Private Endpoint '${pe_name}' lost the connection to its resource"
    return 1
  fi
  if [[ "${pe_target,,}" != "${target_id,,}" || "${pe_group,,}" != "${group_id,,}" ]]; then
    STAGE_DRIFT_REASON="Private Endpoint '${pe_name}' target/group mismatch"
    return 1
  fi
  dzg_zone="$(az network private-endpoint dns-zone-group list -g "$RG" --endpoint-name "$pe_name" \
    --query "[?name=='default'].privateDnsZoneConfigs[0].privateDnsZoneId | [0]" -o tsv 2>/dev/null || true)"
  if [[ -z "$dzg_zone" || "${dzg_zone,,}" != "${zone_id,,}" ]]; then
    STAGE_DRIFT_REASON="Private Endpoint '${pe_name}' DNS zone group missing or mismatched"
    return 1
  fi
  return 0
}

ensure_private_endpoint_and_dns() {
  local zone_name="$1" group_id="$2" target_id="$3" pe_name="$4" psc_name="$5" dns_link_name="$6" vnet_name="$7" pe_subnet="$8"
  local dns_rg="$RG"
  _LAST_PE_DNS_MUTATED=0
  if [[ "$PRIVATE_DNS_MODE" == "existing" ]]; then
    dns_rg="$PRIVATE_DNS_RG"
    if ! az network private-dns zone show -g "$dns_rg" -n "$zone_name" >/dev/null 2>&1; then
      echo "ERROR: existing Private DNS Zone '${zone_name}' not found in resource group '${dns_rg}'" >&2
      exit 1
    fi
  else
    if ! az network private-dns zone show -g "$dns_rg" -n "$zone_name" >/dev/null 2>&1; then
      az_tag_args_for_component "private-dns"
      az network private-dns zone create -g "$dns_rg" -n "$zone_name" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
      _LAST_PE_DNS_MUTATED=1
    fi
  fi
  local vnet_id vnet_custom_dns existing_linked_vnet effective_link_name
  vnet_id="$(az network vnet show -g "$RG" -n "$vnet_name" --query id -o tsv)"
  vnet_custom_dns="$(az network vnet show -g "$RG" -n "$vnet_name" --query "join(',', dhcpOptions.dnsServers || \`[]\`)" -o tsv 2>/dev/null || true)"
  if [[ -n "$vnet_custom_dns" && "$PRIVATE_DNS_MODE" == "auto" ]]; then
    echo "[${FDAI_LOG_TAG:-deploy-console-azure}] WARN: VNet '${vnet_name}' uses custom DNS servers (${vnet_custom_dns}); ensure those DNS servers forward '${zone_name}' to Azure DNS (168.63.129.16) or container image pulls/DB connections may fail with 'no such host'." >&2
  fi
  if az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1; then
    local existing_pe_json existing_pe_prov existing_pe_target existing_pe_group
    existing_pe_json="$(az network private-endpoint show -g "$RG" -n "$pe_name" -o json 2>/dev/null || true)"
    existing_pe_prov="$(printf '%s' "$existing_pe_json" | jq -r '.provisioningState // empty')"
    existing_pe_target="$(printf '%s' "$existing_pe_json" | jq -r '.privateLinkServiceConnections[0].privateLinkServiceId // empty')"
    existing_pe_group="$(printf '%s' "$existing_pe_json" | jq -r '.privateLinkServiceConnections[0].groupIds[0] // empty')"
    if [[ "$existing_pe_prov" == "Failed" || "$(jq -r '.privateLinkServiceConnections[0].privateLinkServiceConnectionState.status // empty' <<<"$existing_pe_json")" == "Disconnected" ]]; then
      echo "[${FDAI_LOG_TAG:-deploy-console-azure}] Repair: recreating Private Endpoint '${pe_name}' that failed or lost the connection to its resource..."
      az network private-endpoint delete -g "$RG" -n "$pe_name" -o none
      for _ in $(seq 1 20); do
        az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1 || break
        sleep 3
      done
      _LAST_PE_DNS_MUTATED=1
    elif [[ -n "$existing_pe_target" && "${existing_pe_target,,}" != "${target_id,,}" ]] || [[ -n "$existing_pe_group" && "${existing_pe_group,,}" != "${group_id,,}" ]]; then
      echo "[${FDAI_LOG_TAG:-deploy-console-azure}] Repair: recreating Private Endpoint '${pe_name}' (target/group changed from ${existing_pe_target##*/}:${existing_pe_group} to ${target_id##*/}:${group_id})..."
      az network private-endpoint delete -g "$RG" -n "$pe_name" -o none
      for _ in $(seq 1 20); do
        az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1 || break
        sleep 3
      done
      _LAST_PE_DNS_MUTATED=1
    fi
  fi
  if ! az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1; then
    az_tag_args_for_component "private-endpoint"
    az network private-endpoint create -g "$RG" -n "$pe_name" -l "$REGION" \
      --vnet-name "$vnet_name" --subnet "$pe_subnet" \
      --private-connection-resource-id "$target_id" \
      --group-id "$group_id" --connection-name "$psc_name" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
    _LAST_PE_DNS_MUTATED=1
  fi
  local zone_id dzg_list_json matching_dzg existing_default_dzg
  zone_id="$(az network private-dns zone show -g "$dns_rg" -n "$zone_name" --query id -o tsv)"
  dzg_list_json="$(az network private-endpoint dns-zone-group list -g "$RG" --endpoint-name "$pe_name" -o json 2>/dev/null || echo '[]')"
  matching_dzg="$(printf '%s' "$dzg_list_json" | jq -r --arg z "${zone_id,,}" '[.[] | select((.privateDnsZoneConfigs // []) | any((.privateDnsZoneId // "" | ascii_downcase) == $z))] | .[0].id // empty' 2>/dev/null || true)"
  if [[ -z "$matching_dzg" ]]; then
    existing_default_dzg="$(printf '%s' "$dzg_list_json" | jq -r '.[] | select(.name=="default") | .id // empty' 2>/dev/null | head -n 1 || true)"
    if [[ -n "$existing_default_dzg" ]]; then
      echo "[${FDAI_LOG_TAG:-deploy-console-azure}] Repair: recreating DNS zone group 'default' on Private Endpoint '${pe_name}' (zone mismatch)..."
      az network private-endpoint dns-zone-group delete -g "$RG" --endpoint-name "$pe_name" -n default -o none 2>/dev/null || true
    fi
    local _dzg_err="" _dzg_rc=0
    set +e
    _dzg_err="$(az network private-endpoint dns-zone-group create -g "$RG" --endpoint-name "$pe_name" \
      -n default --private-dns-zone "$zone_id" --zone-name "$group_id" -o none 2>&1)"
    _dzg_rc=$?
    set -e
    if [[ "$_dzg_rc" -ne 0 ]]; then
      if [[ "$PRIVATE_DNS_MODE" == "existing" ]]; then
        {
          echo "ERROR: failed to bind Private Endpoint '${pe_name}' to central Private DNS Zone '${zone_name}' (requires Microsoft.Network/privateDnsZones/join/action on '${dns_rg}'): ${_dzg_err}"
          echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---"
          echo "# Run as Private DNS Zone Contributor on '${dns_rg}' (or let central Azure Policy DINE bind the DNS zone group):"
          echo "az network private-endpoint dns-zone-group create -g \"${RG}\" --endpoint-name \"${pe_name}\" -n default --private-dns-zone \"${zone_id}\" --zone-name \"${group_id}\""
          echo "--- FDAI_PRIVILEGED_HANDOFF_END (azure_dns_admin) ---"
        } >&2
        exit 1
      fi
      echo "ERROR: failed to create DNS zone group on Private Endpoint '${pe_name}': ${_dzg_err}" >&2
      exit 1
    fi
    _LAST_PE_DNS_MUTATED=1
  fi
  # Wait for PE provisioning and its specific Private DNS A records BEFORE linking the VNet
  # so the VNet never sees an empty zone and negatively caches NXDOMAIN.
  local pe_state=""
  for _ in $(seq 1 15); do
    pe_state="$(az network private-endpoint show -g "$RG" -n "$pe_name" --query provisioningState -o tsv 2>/dev/null || true)"
    [[ "$pe_state" == "Succeeded" ]] && break
    sleep 3
  done
  local expected_records_json expected_cnt matched_cnt base_domain
  base_domain="${zone_name#privatelink.}"
  expected_records_json="$(az network private-endpoint show -g "$RG" -n "$pe_name" --query "customDnsConfigs[].fqdn" -o json 2>/dev/null || echo '[]')"
  expected_cnt="$(printf '%s' "$expected_records_json" | jq -r 'if type == "array" then length else 0 end' 2>/dev/null || echo 0)"
  if [[ "${expected_cnt:-0}" =~ ^[1-9][0-9]*$ ]]; then
    for _ in $(seq 1 15); do
      local zone_a_json
      zone_a_json="$(az network private-dns record-set a list -g "$dns_rg" -z "$zone_name" --query "[].name" -o json 2>/dev/null || echo '[]')"
      matched_cnt="$(jq -rn --argjson exp "$expected_records_json" --argjson actual "$zone_a_json" \
        --arg zone "${zone_name,,}" --arg base "${base_domain,,}" '
        ($actual | if type == "array" then map(ascii_downcase) else [] end) as $a
        | [$exp[] | ascii_downcase
            | if endswith("." + $zone) then rtrimstr("." + $zone)
              elif endswith("." + $base) then rtrimstr("." + $base)
              else split(".")[0] end
            | select(. as $n | $a | index($n) != null)] | length
      ' 2>/dev/null || echo 0)"
      if [[ "${matched_cnt:-0}" -ge "$expected_cnt" ]]; then
        break
      fi
      sleep 3
    done
  fi
  if [[ "$PRIVATE_DNS_MODE" == "existing" && "${SKIP_DNS_VNET_LINK:-0}" == "1" ]]; then
    echo "[${FDAI_LOG_TAG:-deploy-console-azure}] Skipping Private DNS VNet link on '${zone_name}' (--skip-dns-vnet-link enabled for Hub/Custom DNS)."
  else
    existing_linked_vnet="$(az network private-dns link vnet list -g "$dns_rg" -z "$zone_name" --query "[].virtualNetwork.id" -o tsv 2>/dev/null | grep -Fxi "$vnet_id" | head -n 1 || true)"
    if [[ -z "$existing_linked_vnet" ]]; then
      effective_link_name="$dns_link_name"
      if az network private-dns link vnet show -g "$dns_rg" -z "$zone_name" -n "$effective_link_name" >/dev/null 2>&1; then
        effective_link_name="${dns_link_name:0:71}-${SUB_HASH}"
      fi
      az_tag_args_for_component "private-dns"
      local _link_err="" _link_rc=0
      set +e
      _link_err="$(az network private-dns link vnet create -g "$dns_rg" -z "$zone_name" \
        -n "$effective_link_name" --virtual-network "$vnet_id" --registration-enabled false "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none 2>&1)"
      _link_rc=$?
      set -e
      if [[ "$_link_rc" -ne 0 ]]; then
        if [[ "$PRIVATE_DNS_MODE" == "existing" ]]; then
          local _dns_aaz_tags _dns_aaz_tags_esc
          _dns_aaz_tags="$(az_tags_json_for_component "private-dns")"
          _dns_aaz_tags_esc="$(shell_escape_single_quotes "$_dns_aaz_tags")"
          {
            echo "ERROR: failed to link VNet '${vnet_name}' to existing Private DNS Zone '${zone_name}' in RG '${dns_rg}': ${_link_err}"
            echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---"
            echo "# Run as Private DNS Zone Contributor on resource group '${dns_rg}' (or re-run with --skip-dns-vnet-link if Hub/Custom DNS resolves this zone):"
            echo "az network private-dns link vnet create -g \"${dns_rg}\" -z \"${zone_name}\" -n \"${effective_link_name}\" --virtual-network \"${vnet_id}\" --registration-enabled false --tags '${_dns_aaz_tags_esc}'"
            echo "--- FDAI_PRIVILEGED_HANDOFF_END (azure_dns_admin) ---"
          } >&2
          exit 1
        fi
        echo "ERROR: failed to create Private DNS VNet link '${effective_link_name}' on '${zone_name}': ${_link_err}" >&2
        exit 1
      fi
      _LAST_PE_DNS_MUTATED=1
      for _ in $(seq 1 10); do
        local _lstate
        _lstate="$(az network private-dns link vnet show -g "$dns_rg" -z "$zone_name" -n "$effective_link_name" --query virtualNetworkLinkState -o tsv 2>/dev/null || true)"
        [[ "$_lstate" == "Completed" ]] && break
        sleep 3
      done
    fi
  fi
  if [[ "$_LAST_PE_DNS_MUTATED" -eq 1 ]]; then
    sleep 10
  fi
}
