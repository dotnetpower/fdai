#!/usr/bin/env bash
# Generic, customer-agnostic Azure Container Apps deployment script for an always-on
# FDAI Lifecycle Hub (fdai-hub).
# Zero-Python implementation (Bash + Azure CLI + jq + openssl + curl).
#
# Supports two-phase customer separation of duties:
#   Phase 1 (Azure Contributor, zero Entra permissions required):
#     Provisions Azure Container Apps Environment, durable state storage
#     (Azure Files /state mount or same-region PostgreSQL Flexible Server),
#     and the fdai-hub HTTPS Container App in fail-closed remote mode.
#   Phase 2 (Entra Operator Auth handoff):
#     Binds Entra ID operator_auth (FDAI_ENTRA_TENANT_ID, FDAI_API_AUDIENCE,
#     FDAI_HUB_SPA_CLIENT_ID, FDAI_HUB_OPERATOR_SCOPE, optional FDAI_HUB_OPERATOR_IDS)
#     either inline during Phase 1 or afterwards via --bind-entra-only.
#
# Usage:
#   scripts/deployment/azure/deploy-lifecycle-hub-azure.sh \
#     [--region <azure-region>] \
#     [--subscription <subscription-id>] \
#     [--resource-group <rg-name>] \
#     [--database embedded-files|managed] \
#     [--hub-app-name <container-app-name>] \
#     [--env-name <cae-name>] \
#     [--acr-name <acr-name>] \
#     [--hub-image <registry/repo@sha256:digest>] (default: the newest published image) \
#     [--build-from-source [--image-tag <immutable-tag>] [--allow-dirty]] \
#     [--key-vault-name <kv-name>] \
#     [--allow-pg-downgrade] \
#     [--release-hub-url <https-url>] \
#     [--entra-tenant-id <uuid>] \
#     [--entra-client-id <uuid>] \
#     [--entra-operator-scope <scope>] \
#     [--entra-operator-ids <oid1,oid2>] \
#     [--bind-entra-only] \
#     [--resume-from <stage>] \
#     [--tag <key=value>] [--tags <k1=v1,k2=v2>] \
#     [--yes] [--dry-run]

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
set +x
umask 077
export AZURE_EXTENSION_USE_DYNAMIC_INSTALL=yes_without_prompt

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../../.." 2>/dev/null && pwd || pwd)"
# shellcheck source=lib/network-egress.sh
source "${SCRIPT_DIR}/lib/network-egress.sh"
# shellcheck source=lib/install-readiness.sh
source "${SCRIPT_DIR}/lib/install-readiness.sh"
# shellcheck source=lib/key-vault.sh
source "${SCRIPT_DIR}/lib/key-vault.sh"
# shellcheck source=lib/plan-check.sh
source "${SCRIPT_DIR}/lib/plan-check.sh"
# shellcheck source=lib/hub-image.sh
source "${SCRIPT_DIR}/lib/hub-image.sh"

REGION="${FDAI_BOOTSTRAP_REGION:-koreacentral}"
SUBSCRIPTION_ID=""
RG=""
DATABASE_MODE="embedded-files"
DEPLOYMENT_MODE="production"
NETWORK_MODE="public"
PRIVATE_DNS_MODE="auto"
PRIVATE_DNS_RG=""
SKIP_DNS_VNET_LINK="${FDAI_SKIP_DNS_VNET_LINK:-0}"
SUBNET_NSG_ID="${FDAI_SUBNET_NSG_ID:-}"
AUTO_SUBNET_NSG="${FDAI_AUTO_SUBNET_NSG:-1}"
ALLOW_AZURE_SERVICES_FIREWALL=1
PRIVATE_LAW_ACCESS="${FDAI_PRIVATE_LAW_ACCESS:-0}"
PG_ENTRA_AUTH="${FDAI_PG_ENTRA_AUTH:-0}"
ALLOWED_CIDRS=""
VNET_NAME=""
VNET_CIDR=""
SUBNET_ACA="snet-fdai-hub-aca"
SUBNET_PE="snet-fdai-hub-pe"
ALLOW_CUSTOM_NAMING=0
BUILD_FROM_SOURCE=0
LAW_RETENTION_DAYS="30"
LAW_DAILY_QUOTA_GB="1"
HUB_APP_NAME=""
ENV_NAME=""
LAW_NAME=""
APPI_NAME=""
UAMI_HUB_NAME=""
STORAGE_ACCOUNT=""
STORAGE_SHARE="fdai-hub-state"
PG_SERVER=""
PG_DB="fdai_hub"
ACR_NAME=""
HUB_IMAGE="${FDAI_LIFECYCLE_HUB_IMAGE:-}"
HUB_IMAGE_PROBLEM=""
# Never default to a mutable `latest` tag: an empty value resolves to the git short SHA of
# the checkout (see resolve_hub_image_tag); dirty trees are refused unless --allow-dirty.
IMAGE_TAG="${FDAI_RELEASE_VERSION:-}"
IMAGE_TAG_EXPLICIT=0
[[ -n "$IMAGE_TAG" ]] && IMAGE_TAG_EXPLICIT=1
ALLOW_DIRTY=0
HUB_TAG_REUSABLE=0
ALLOW_PG_DOWNGRADE=0
KEY_VAULT_NAME=""
# Key Vault secret names (stable contract; see docs/roadmap/deployment/hub-managed-lifecycle.md).
HUB_SIGNING_KEY_SECRET_NAME="fdai-hub-signing-key-pkcs8-b64"
HUB_METRICS_BEARER_SECRET_NAME="fdai-hub-metrics-bearer"
RELEASE_HUB_URL="${FDAI_RELEASE_HUB_URL:-https://hub.msfdai.com}"
ENTRA_TENANT_ID=""
ENTRA_CLIENT_ID=""
ENTRA_OPERATOR_SCOPE=""
ENTRA_OPERATOR_IDS=""
BIND_ENTRA_ONLY=0
FORCE_RECONCILE=0
RESUME_FROM=""
RESUME_FROM_INDEX=0
_RG_FRESHLY_CREATED=0
STAGE_DRIFT_REASON=""
DEPLOY_STAGE_ORDER=(providers_rg acr_images runtime_infra database workloads_verify verify)
AUTO_APPROVE=0
DRY_RUN=0
RESOURCE_TAGS=()
AZ_TAG_CLI_ARGS=()
AZ_AAZ_TAG_CLI_ARGS=()
AZ_COMP_TAG_CLI_ARGS=()
AZ_COMP_AAZ_TAG_CLI_ARGS=()
TEMP_FILES=()
RESTORE_ACR_PRIVATE_ON_EXIT=0
RESTORE_ACR_RG=""
RESTORE_ACR_NAME=""
_CLEANUP_DONE=0

cleanup_resources() {
  local rc="${1:-$?}"
  if [[ "$_CLEANUP_DONE" -eq 1 ]]; then
    exit "$rc"
  fi
  _CLEANUP_DONE=1
  if [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" == "1" && -n "${RESTORE_ACR_RG:-}" && -n "${RESTORE_ACR_NAME:-}" ]]; then
    az acr update -g "$RESTORE_ACR_RG" -n "$RESTORE_ACR_NAME" --public-network-enabled false --allow-trusted-services true -o none >/dev/null 2>&1 || true
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
  for tf in "${TEMP_FILES[@]}"; do
    [[ -n "$tf" && -e "$tf" ]] && rm -rf "$tf"
  done
  exit "$rc"
}
trap 'cleanup_resources $?' EXIT
trap 'cleanup_resources 130' INT
trap 'cleanup_resources 143' TERM

restore_acr_private_if_temporarily_opened() {
  if [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" == "1" && -n "${RESTORE_ACR_RG:-}" && -n "${RESTORE_ACR_NAME:-}" ]]; then
    log_info "Re-locking private ACR '${RESTORE_ACR_NAME}' (--public-network-enabled false --allow-trusted-services true)..."
    az acr update -g "$RESTORE_ACR_RG" -n "$RESTORE_ACR_NAME" --public-network-enabled false --allow-trusted-services true -o none
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
}

int_to_ipv4() {
  local v="$1"
  printf '%d.%d.%d.%d\n' $(( (v >> 24) & 255 )) $(( (v >> 16) & 255 )) $(( (v >> 8) & 255 )) $(( v & 255 ))
}

set_hub_vnet_subnets() {
  local raw="$1" o1 o2 o3 o4 prefix val mask
  if ! [[ "$raw" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})/([0-9]{1,2})$ ]]; then
    die "--vnet-cidr must be a private IPv4 CIDR between /16 and /25, got '${raw}'"
  fi
  o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}" prefix="${BASH_REMATCH[5]}"
  for part in "$o1" "$o2" "$o3" "$o4" "$prefix"; do
    [[ "$part" =~ ^0[0-9] ]] && die "--vnet-cidr must not contain leading zeros, got '${raw}'"
  done
  (( 10#$o1 <= 255 && 10#$o2 <= 255 && 10#$o3 <= 255 && 10#$o4 <= 255 && 10#$prefix >= 16 && 10#$prefix <= 25 )) || \
    die "--vnet-cidr must be a private IPv4 CIDR between /16 and /25, got '${raw}'"
  (( 10#$o1 == 10 || (10#$o1 == 172 && 10#$o2 >= 16 && 10#$o2 <= 31) || (10#$o1 == 192 && 10#$o2 == 168) )) || \
    die "--vnet-cidr must be a private RFC1918 IPv4 CIDR, got '${raw}'"
  val=$(( (10#$o1 << 24) | (10#$o2 << 16) | (10#$o3 << 8) | 10#$o4 ))
  mask=$(( (0xFFFFFFFF << (32 - 10#$prefix)) & 0xFFFFFFFF ))
  (( (val & mask) == val )) || die "--vnet-cidr must be a canonical network address (no host bits set), got '${raw}'"
  VNET_ACA_PREFIX="$(int_to_ipv4 "$val")/26"
  VNET_PE_PREFIX="$(int_to_ipv4 $(( val + 64 )))/26"
}

validate_hub_allowed_cidrs() {
  local raw="$1" item o1 o2 o3 o4 prefix val mask count=0
  [[ -z "$raw" ]] && return 0
  local -a entries=()
  IFS=',' read -r -a entries <<<"$raw"
  for item in "${entries[@]}"; do
    item="${item#"${item%%[![:space:]]*}"}"
    item="${item%"${item##*[![:space:]]}"}"
    [[ -z "$item" ]] && continue
    count=$(( count + 1 ))
    (( count <= 16 )) || die "--allowed-cidrs supports at most 16 IPv4 CIDRs"
    [[ "$item" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})/([0-9]{1,2})$ ]] || \
      die "--allowed-cidrs entry '${item}' must be a canonical IPv4 CIDR (/1../32)"
    o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}" prefix="${BASH_REMATCH[5]}"
    for part in "$o1" "$o2" "$o3" "$o4" "$prefix"; do
      [[ "$part" =~ ^0[0-9] ]] && die "--allowed-cidrs entry '${item}' must not contain leading zeros"
    done
    (( 10#$o1 <= 255 && 10#$o2 <= 255 && 10#$o3 <= 255 && 10#$o4 <= 255 && 10#$prefix >= 1 && 10#$prefix <= 32 )) || \
      die "--allowed-cidrs entry '${item}' must have prefix /1../32 (0.0.0.0/0 is rejected)"
    val=$(( (10#$o1 << 24) | (10#$o2 << 16) | (10#$o3 << 8) | 10#$o4 ))
    mask=$(( (0xFFFFFFFF << (32 - 10#$prefix)) & 0xFFFFFFFF ))
    (( (val & mask) == val )) || die "--allowed-cidrs entry '${item}' has host bits set"
  done
  (( count > 0 )) || die "--allowed-cidrs contained no valid CIDRs"
}

ACR_DATA_PLANE_UNREACHABLE=0
acr_has_tag() {
  [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" == "1" ]] && return 1
  local repo="$1" tag="$2"
  az acr repository show-tags -n "$ACR_NAME" --repository "$repo" \
    --query "[?@=='${tag}'] | [0]" -o tsv </dev/null 2>/dev/null | grep -qx "$tag"
}

ensure_hub_subnet_nsg_id() {
  local vnet_name="$1"
  if [[ -n "${SUBNET_NSG_ID:-}" ]]; then
    printf '%s' "$SUBNET_NSG_ID"
    return 0
  fi
  if [[ "${AUTO_SUBNET_NSG:-1}" != "1" ]]; then
    return 0
  fi
  local nsg_name="nsg-${vnet_name}"
  nsg_name="${nsg_name:0:80}"
  if ! az network nsg show -g "$RG" -n "$nsg_name" >/dev/null 2>&1; then
    az_tag_args_for_component "network"
    az network nsg create -g "$RG" -n "$nsg_name" -l "$REGION" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none </dev/null >/dev/null
  fi
  az network nsg show -g "$RG" -n "$nsg_name" --query id -o tsv </dev/null
}

temporarily_allow_acr_public_for_ops() {
  [[ -n "${ACR_NAME:-}" ]] || return 0
  # Probe ACR data-plane first (with stdin closed so 403 never prompts for Username:).
  if az acr repository list -n "$ACR_NAME" -o none </dev/null >/dev/null 2>&1; then
    ACR_DATA_PLANE_UNREACHABLE=0
    if [[ "${NETWORK_MODE:-public}" != "public" ]]; then
      local _cur_pna_open
      _cur_pna_open="$(az acr show -g "$RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv </dev/null 2>/dev/null || echo Enabled)"
      if [[ "${_cur_pna_open,,}" != "disabled" ]]; then
        RESTORE_ACR_PRIVATE_ON_EXIT=1
        RESTORE_ACR_RG="$RG"
        RESTORE_ACR_NAME="$ACR_NAME"
      fi
    fi
    return 0
  fi
  local cur_pub
  cur_pub="$(az acr show -g "$RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv </dev/null 2>/dev/null || echo Enabled)"
  if [[ "${cur_pub,,}" == "disabled" ]]; then
    log_info "Private ACR '${ACR_NAME}' data-plane is not directly reachable; attempting temporary public access for image verification/build (will re-lock automatically)..."
    local _pub_err="" _pub_rc=0
    set +e
    # Azure sets the firewall to Deny when it turns public access off, so both settings must change.
    _pub_err="$(az acr update -g "$RG" -n "$ACR_NAME" --public-network-enabled true --default-action Allow -o none </dev/null 2>&1)"
    _pub_rc=$?
    set -e
    if [[ "$_pub_rc" -ne 0 ]]; then
      ACR_DATA_PLANE_UNREACHABLE=1
      log_info "NOTE: Temporary public access on private ACR '${ACR_NAME}' was blocked (likely Azure Policy or RBAC: ${_pub_err%%$'\n'*}); continuing in strict private-only mode."
      return 0
    fi
    RESTORE_ACR_PRIVATE_ON_EXIT=1
    RESTORE_ACR_RG="$RG"
    RESTORE_ACR_NAME="$ACR_NAME"
  elif [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" != "1" ]]; then
    ACR_DATA_PLANE_UNREACHABLE=1
    return 0
  fi
  # Reached right after opening it, and also when this run opened it earlier: every later change
  # of a registry setting can bring back refusals for a while.
  local _acr_wait
  for _acr_wait in $(seq 1 "${ACR_WAIT_TRIES:-40}"); do
    if az acr repository list -n "$ACR_NAME" -o none </dev/null >/dev/null 2>&1; then
      ACR_DATA_PLANE_UNREACHABLE=0
      return 0
    fi
    sleep "${ACR_WAIT_SLEEP:-3}"
  done
  ACR_DATA_PLANE_UNREACHABLE=1
}

verify_private_endpoint_and_dns() {
  local zone_name="$1" group_id="$2" target_id="$3" pe_name="$4"
  local dns_rg="$RG"
  [[ "$PRIVATE_DNS_MODE" == "existing" ]] && dns_rg="$PRIVATE_DNS_RG"
  local zone_id vnet_id pe_json pe_prov pe_target pe_group dzg_zone
  zone_id="$(az network private-dns zone show -g "$dns_rg" -n "$zone_name" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$zone_id" ]]; then
    STAGE_DRIFT_REASON="Private DNS zone '${zone_name}' missing in '${dns_rg}'"
    return 1
  fi
  vnet_id="$(az network vnet show -g "$RG" -n "$VNET_NAME" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$vnet_id" ]]; then
    STAGE_DRIFT_REASON="VNet '${VNET_NAME}' missing"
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
  local zone_name="$1" group_id="$2" target_id="$3" pe_name="$4" psc_name="$5" dns_link_name="$6"
  local dns_rg="$RG"
  local _mutated=0
  if [[ "$PRIVATE_DNS_MODE" == "existing" ]]; then
    dns_rg="$PRIVATE_DNS_RG"
    if ! az network private-dns zone show -g "$dns_rg" -n "$zone_name" >/dev/null 2>&1; then
      die "Existing Private DNS Zone '${zone_name}' not found in resource group '${dns_rg}'."
    fi
  else
    if ! az network private-dns zone show -g "$dns_rg" -n "$zone_name" >/dev/null 2>&1; then
      az_tag_args_for_component "private-dns"
      az network private-dns zone create -g "$dns_rg" -n "$zone_name" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
      _mutated=1
    fi
  fi
  local vnet_id existing_linked_vnet effective_link_name
  vnet_id="$(az network vnet show -g "$RG" -n "$VNET_NAME" --query id -o tsv)"

  # Create/repair Private Endpoint FIRST (wait for deletion if recreating)
  if az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1; then
    local existing_pe_json existing_pe_prov existing_pe_target existing_pe_group
    existing_pe_json="$(az network private-endpoint show -g "$RG" -n "$pe_name" -o json 2>/dev/null || true)"
    existing_pe_prov="$(printf '%s' "$existing_pe_json" | jq -r '.provisioningState // empty')"
    existing_pe_target="$(printf '%s' "$existing_pe_json" | jq -r '.privateLinkServiceConnections[0].privateLinkServiceId // empty')"
    existing_pe_group="$(printf '%s' "$existing_pe_json" | jq -r '.privateLinkServiceConnections[0].groupIds[0] // empty')"
    if [[ "$existing_pe_prov" == "Failed" ]] || [[ -n "$existing_pe_target" && "${existing_pe_target,,}" != "${target_id,,}" ]] || [[ -n "$existing_pe_group" && "${existing_pe_group,,}" != "${group_id,,}" ]]; then
      log_info "Repair: recreating Private Endpoint '${pe_name}' (state=${existing_pe_prov:-unknown})..."
      az network private-endpoint delete -g "$RG" -n "$pe_name" -o none
      for _ in $(seq 1 20); do
        az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1 || break
        sleep 3
      done
      _mutated=1
    fi
  fi
  if ! az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1; then
    az_tag_args_for_component "private-endpoint"
    az network private-endpoint create -g "$RG" -n "$pe_name" -l "$REGION" \
      --vnet-name "$VNET_NAME" --subnet "$SUBNET_PE" \
      --private-connection-resource-id "$target_id" \
      --group-id "$group_id" --connection-name "$psc_name" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
    _mutated=1
  fi
  local zone_id dzg_list_json matching_dzg existing_default_dzg
  zone_id="$(az network private-dns zone show -g "$dns_rg" -n "$zone_name" --query id -o tsv)"
  dzg_list_json="$(az network private-endpoint dns-zone-group list -g "$RG" --endpoint-name "$pe_name" -o json 2>/dev/null || echo '[]')"
  matching_dzg="$(printf '%s' "$dzg_list_json" | jq -r --arg z "${zone_id,,}" '[.[] | select((.privateDnsZoneConfigs // []) | any((.privateDnsZoneId // "" | ascii_downcase) == $z))] | .[0].id // empty' 2>/dev/null || true)"
  if [[ -z "$matching_dzg" ]]; then
    existing_default_dzg="$(printf '%s' "$dzg_list_json" | jq -r '.[] | select(.name=="default") | .id // empty' 2>/dev/null | head -n 1 || true)"
    if [[ -n "$existing_default_dzg" ]]; then
      log_info "Repair: recreating DNS zone group 'default' on Private Endpoint '${pe_name}' (zone mismatch)..."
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
    _mutated=1
  fi

  # Wait for PE provisioning AND specific Private DNS A-records BEFORE linking the VNet
  # so the VNet never sees an empty zone and negatively caches NXDOMAIN.
  for _ in $(seq 1 15); do
    local pe_state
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
    log_info "Skipping Private DNS VNet link on '${zone_name}' (--skip-dns-vnet-link enabled for Hub/Custom DNS)."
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
          local _dns_tags_frag
          _dns_tags_frag="$(format_az_tags_cli_fragment)"
          {
            echo "ERROR: failed to link VNet '${VNET_NAME}' to existing Private DNS Zone '${zone_name}' in RG '${dns_rg}': ${_link_err}"
            echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---"
            echo "# Run as Private DNS Zone Contributor on resource group '${dns_rg}' (or re-run with --skip-dns-vnet-link if Hub/Custom DNS resolves this zone):"
            echo "az network private-dns link vnet create -g \"${dns_rg}\" -z \"${zone_name}\" -n \"${effective_link_name}\" --virtual-network \"${vnet_id}\" --registration-enabled false${_dns_tags_frag}"
            echo "--- FDAI_PRIVILEGED_HANDOFF_END (azure_dns_admin) ---"
          } >&2
          exit 1
        fi
        echo "ERROR: failed to create Private DNS VNet link '${effective_link_name}' on '${zone_name}': ${_link_err}" >&2
        exit 1
      fi
      _mutated=1
      for _ in $(seq 1 10); do
        local _lstate
        _lstate="$(az network private-dns link vnet show -g "$dns_rg" -z "$zone_name" -n "$effective_link_name" --query virtualNetworkLinkState -o tsv 2>/dev/null || true)"
        [[ "$_lstate" == "Completed" ]] && break
        sleep 3
      done
    fi
  fi
  if [[ "$_mutated" -eq 1 ]]; then
    sleep 8
  fi
}

verify_hub_readiness() {
  local hub_url="$1"
  local effective_mode="$NETWORK_MODE"
  local env_id_for_app env_name_for_app env_internal
  env_id_for_app="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query properties.environmentId -o tsv 2>/dev/null || true)"
  if [[ -n "$env_id_for_app" ]]; then
    env_name_for_app="${env_id_for_app##*/}"
    env_internal="$(az containerapp env show -g "$RG" -n "$env_name_for_app" --query properties.vnetConfiguration.internal -o tsv 2>/dev/null || echo false)"
    if [[ "${env_internal,,}" == "true" ]]; then
      effective_mode="full-private"
    fi
  fi

  if [[ "$effective_mode" == "full-private" ]]; then
    local priv_prov priv_ready
    priv_prov="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
    priv_ready="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
    if [[ "$priv_prov" != "Succeeded" || -z "$priv_ready" ]]; then
      die "Full Private Lifecycle Hub ARM readiness check failed (provisioning=${priv_prov:-unknown}, ready_rev=${priv_ready:-none})."
    fi
    local h_code
    h_code="$(curl --proto '=https' --tlsv1.2 -sS -m 5 -o /dev/null -w '%{http_code}' "${hub_url}/healthz" 2>/dev/null || echo 000)"
    if [[ "$h_code" == "200" ]]; then
      log_info "Full Private Lifecycle Hub verified via direct VNet HTTPS (healthz=200, revision=${priv_ready})."
    else
      log_info "Full Private Lifecycle Hub ARM revision & internal-only boundary verified (revision=${priv_ready}); direct HTTPS from this workstation is blocked as expected (VPN/Bastion/VNet access required)."
    fi
    return 0
  fi

  log_info "Verifying HTTPS readiness at ${hub_url}/healthz..."
  local ready_ok=0 h_code="000"
  for _ in $(seq 1 30); do
    h_code="$(curl --proto '=https' --tlsv1.2 -sS --max-time 5 -o /dev/null -w '%{http_code}' "${hub_url}/healthz" 2>/dev/null || echo 000)"
    if [[ "$h_code" == "200" ]]; then
      ready_ok=1
      break
    fi
    if [[ "$h_code" == "403" && "$effective_mode" != "full-private" && -n "$ALLOWED_CIDRS" ]]; then
      local prov_st ready_rev
      prov_st="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
      ready_rev="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
      if [[ "$prov_st" == "Succeeded" && -n "$ready_rev" ]]; then
        log_info "Lifecycle Hub ARM revision verified (revision=${ready_rev}) and HTTPS IP restriction actively blocked this workstation (HTTP 403) as expected."
        ready_ok=1
        break
      fi
    fi
    sleep 5
  done
  [[ "$ready_ok" -eq 1 ]] || die "Lifecycle Hub health check timed out at ${hub_url}/healthz (last_http=${h_code})"
}

append_azure_tag_pair() {
  local raw="$1"
  raw="${raw#"${raw%%[![:space:]]*}"}"
  raw="${raw%"${raw##*[![:space:]]}"}"
  [[ -z "$raw" ]] && return 0
  if [[ "$raw" != *=* ]]; then
    die "Invalid --tag '${raw}' (expected key=value)"
  fi
  local key="${raw%%=*}"
  local val="${raw#*=}"
  key="${key#"${key%%[![:space:]]*}"}"
  key="${key%"${key##*[![:space:]]}"}"
  val="${val#"${val%%[![:space:]]*}"}"
  val="${val%"${val##*[![:space:]]}"}"
  if [[ -z "$key" || -z "$val" ]]; then
    die "Invalid --tag '${raw}' (both key and value must be non-empty)"
  fi
  if (( ${#key} > 128 || ${#val} > 256 )); then
    die "Invalid --tag '${raw}' (key <= 128 chars, value <= 256 chars)"
  fi
  if [[ "$key" == -* || "$key" =~ [\<\>%\&\\\?/] || "$key" =~ [[:cntrl:]] || "$val" =~ [[:cntrl:]] ]]; then
    die "Invalid --tag '${raw}' (disallowed characters in tag key or value)"
  fi
  local i replaced=0
  for i in "${!RESOURCE_TAGS[@]}"; do
    if [[ "${RESOURCE_TAGS[$i]%%=*}" == "$key" ]]; then
      RESOURCE_TAGS[$i]="${key}=${val}"
      replaced=1
      break
    fi
  done
  if [[ "$replaced" -eq 0 ]]; then
    if (( ${#RESOURCE_TAGS[@]} >= 50 )); then
      die "Too many Azure tags (max 50)"
    fi
    RESOURCE_TAGS+=("${key}=${val}")
  fi
}

append_azure_tags_list() {
  local raw="$1" entry
  local normalized="${raw//$'\r'/,}"
  normalized="${normalized//$'\n'/,}"
  normalized="${normalized//;/,}"
  local IFS=','
  local -a entries=()
  read -r -a entries <<<"$normalized"
  for entry in "${entries[@]}"; do
    append_azure_tag_pair "$entry"
  done
}

ensure_fdai_base_tags() {
  local env_label="prod"
  if [[ "${DEPLOYMENT_MODE,,}" == "test" ]]; then
    env_label="dev"
  fi
  local -a base_pairs=(
    "fdai:managed=true"
    "fdai:workload=fdai"
    "fdai:env=${env_label}"
    "fdai:layer=ops-bootstrap"
    "fdai:managed-by=fdai-lifecycle-hub"
    "fdai:vertical=shared"
  )
  if [[ -n "${RSHORT:-}" ]]; then
    base_pairs+=("fdai:region-token=${RSHORT}")
  fi
  local -a user_saved=("${RESOURCE_TAGS[@]}")
  RESOURCE_TAGS=()
  local pair key val
  for pair in "${base_pairs[@]}"; do
    append_azure_tag_pair "$pair"
  done
  for pair in "${user_saved[@]}"; do
    key="${pair%%=*}"
    val="${pair#*=}"
    if [[ "${key,,}" == fdai:* ]]; then
      key="${key,,}"
      val="${val,,}"
      [[ "$key" == "fdai:managed" ]] && val="true"
    fi
    append_azure_tag_pair "${key}=${val}"
  done
  finalize_azure_tag_args
}

az_tags_json_from_pairs() {
  local -a keys=() vals=()
  local pair key val i replaced
  for pair in "$@"; do
    [[ "$pair" == *=* ]] || continue
    key="${pair%%=*}"
    val="${pair#*=}"
    replaced=0
    for i in "${!keys[@]}"; do
      if [[ "${keys[$i]}" == "$key" ]]; then
        vals[$i]="$val"
        replaced=1
        break
      fi
    done
    if [[ "$replaced" -eq 0 ]]; then
      keys+=("$key")
      vals+=("$val")
    fi
  done
  local out="{" sep="" ek ev
  for i in "${!keys[@]}"; do
    ek="${keys[$i]//\\/\\\\}"
    ek="${ek//\"/\\\"}"
    ev="${vals[$i]//\\/\\\\}"
    ev="${ev//\"/\\\"}"
    out+="${sep}\"${ek}\":\"${ev}\""
    sep=","
  done
  out+="}"
  printf '%s' "$out"
}

az_tags_json_object() {
  if (( ${#RESOURCE_TAGS[@]} == 0 )); then
    printf '{}'
    return 0
  fi
  az_tags_json_from_pairs "${RESOURCE_TAGS[@]}"
}

az_tags_json_for_component() {
  local comp="$1" vertical="${2:-}"
  local -a pairs=("${RESOURCE_TAGS[@]}" "fdai:component=${comp}")
  if [[ -n "$vertical" ]]; then
    pairs+=("fdai:vertical=${vertical}")
  fi
  az_tags_json_from_pairs "${pairs[@]}"
}

finalize_azure_tag_args() {
  AZ_TAG_CLI_ARGS=()
  AZ_AAZ_TAG_CLI_ARGS=()
  if (( ${#RESOURCE_TAGS[@]} > 0 )); then
    AZ_TAG_CLI_ARGS=(--tags "${RESOURCE_TAGS[@]}")
    AZ_AAZ_TAG_CLI_ARGS=(--tags "$(az_tags_json_object)")
  fi
}

az_tag_args_for_component() {
  local comp="$1" vertical="${2:-}"
  AZ_COMP_TAG_CLI_ARGS=(--tags "${RESOURCE_TAGS[@]}" "fdai:component=${comp}")
  if [[ -n "$vertical" ]]; then
    AZ_COMP_TAG_CLI_ARGS+=("fdai:vertical=${vertical}")
  fi
  AZ_COMP_AAZ_TAG_CLI_ARGS=(--tags "$(az_tags_json_for_component "$comp" "$vertical")")
}

reconcile_resource_tags_best_effort() {
  local res_id="$1" comp="${2:-}"
  [[ -n "$res_id" ]] || return 0
  local -a tags_to_apply=("${RESOURCE_TAGS[@]}")
  [[ -n "$comp" ]] && tags_to_apply+=("fdai:component=${comp}")
  (( ${#tags_to_apply[@]} > 0 )) || return 0
  az tag update --resource-id "$res_id" --operation Merge --tags "${tags_to_apply[@]}" -o none 2>/dev/null || true
}

format_az_tags_cli_fragment() {
  (( ${#RESOURCE_TAGS[@]} > 0 )) || return 0
  local out=" --tags" pair esc
  for pair in "${RESOURCE_TAGS[@]}"; do
    esc="${pair//\\/\\\\}"
    esc="${esc//\"/\\\"}"
    esc="${esc//\$/\\\$}"
    esc="${esc//\`/\\\`}"
    out+=" \"${esc}\""
  done
  printf '%s' "$out"
}

if [[ -n "${FDAI_AZURE_TAGS:-}" ]]; then
  append_azure_tags_list "$FDAI_AZURE_TAGS"
fi

deploy_stage_index() {
  local target="$1" i
  for i in "${!DEPLOY_STAGE_ORDER[@]}"; do
    if [[ "${DEPLOY_STAGE_ORDER[$i]}" == "$target" ]]; then
      printf '%s\n' "$i"
      return 0
    fi
  done
  return 1
}

should_skip_stage() {
  [[ "$FORCE_RECONCILE" -eq 0 ]] || return 1
  local idx
  idx="$(deploy_stage_index "$1")" || return 1
  [[ "$RESUME_FROM_INDEX" -gt "$idx" ]]
}

can_auto_skip_stage() {
  [[ "$FORCE_RECONCILE" -eq 0 ]]
}

emit_stage_start() { printf 'FDAI_STAGE_START=%s\n' "$1"; }
emit_stage_done() { printf 'FDAI_STAGE_DONE=%s\n' "$1"; }
emit_stage_skipped() { printf 'FDAI_STAGE_SKIPPED=%s\n' "$1"; }
emit_stage_repaired() { printf 'FDAI_STAGE_REPAIRED=%s\n' "$1"; }

# Creates the workspace-based Application Insights component when it is missing and sets
# HUB_APPI_CONN_STR. It never blocks the installation: Hub logs still reach Log Analytics.
# The Hub binary does not export telemetry to this component yet.
ensure_hub_app_insights() {
  local law_id out rc=0
  local -a net_args=()
  HUB_APPI_CONN_STR="$(az monitor app-insights component show -g "$RG" --app "$APPI_NAME" --query connectionString -o tsv 2>/dev/null || true)"
  [[ -z "$HUB_APPI_CONN_STR" ]] || return 0
  law_id="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$law_id" ]]; then
    log_info "WARN: Application Insights '${APPI_NAME}' was not created: Log Analytics workspace '${LAW_NAME}' could not be read."
    return 0
  fi
  if [[ "${PRIVATE_LAW_ACCESS:-0}" == "1" ]]; then
    net_args=(--ingestion-access Disabled --query-access Disabled)
  fi
  az_tag_args_for_component "observability"
  out="$(az monitor app-insights component create -g "$RG" --app "$APPI_NAME" -l "$REGION" \
    --workspace "$law_id" "${net_args[@]}" "${AZ_COMP_TAG_CLI_ARGS[@]}" \
    --query connectionString -o tsv 2>&1)" || rc=$?
  # Extension notices can precede the value, so accept only the connection string itself.
  if [[ "$rc" -eq 0 ]]; then
    HUB_APPI_CONN_STR="$(grep -E '^InstrumentationKey=' <<<"$out" | tail -1 || true)"
  fi
  if [[ -z "$HUB_APPI_CONN_STR" ]]; then
    log_info "WARN: Application Insights '${APPI_NAME}' is not available (${out%%$'\n'*}); continuing without it. Rerun this script to retry."
  else
    log_info "Created Application Insights '${APPI_NAME}' on workspace '${LAW_NAME}'."
  fi
}

normalize_azure_region() {
  printf '%s' "${1:-}" | tr '[:upper:]' '[:lower:]' | tr -d '[:space:]'
}

fail_immutable_drift() {
  local resource="$1"
  local detail="$2"
  printf '[deploy-lifecycle-hub] ERROR: FDAI_IMMUTABLE_DRIFT: %s — %s\n' "$resource" "$detail" >&2
  exit 2
}

resource_has_required_tags() {
  local existing_tags_json="$1"
  [[ ${#RESOURCE_TAGS[@]} -eq 0 ]] && return 0
  local pair k v actual
  for pair in "${RESOURCE_TAGS[@]}"; do
    k="${pair%%=*}"
    v="${pair#*=}"
    actual="$(printf '%s' "${existing_tags_json:-{\}}" | jq -r --arg k "$k" '.[$k] // empty' 2>/dev/null || true)"
    if [[ "$actual" != "$v" ]]; then
      STAGE_DRIFT_REASON="missing or mismatched tag '${k}'"
      return 1
    fi
  done
  return 0
}

cleanup_failed_containerapp() {
  local app_name="$1"
  local prov
  prov="$(az containerapp show -g "$RG" -n "$app_name" --query properties.provisioningState -o tsv 2>/dev/null || true)"
  if [[ "$prov" == "Failed" || "$prov" == "Canceled" ]]; then
    log_info "Repair: Container App '${app_name}' is in ${prov} provisioningState; deleting broken shell before clean recreate..."
    az containerapp delete -g "$RG" -n "$app_name" --yes -o none 2>/dev/null || true
    for _ in $(seq 1 30); do
      az containerapp show -g "$RG" -n "$app_name" --query id -o tsv </dev/null >/dev/null 2>&1 || break
      sleep 5
    done
    sleep 10
    return 0
  fi
  return 1
}

ensure_hub_role_assignment_with_readback() {
  local principal_id="$1" role_name="$2" scope="$3" label="$4" role_guid="${5:-}"
  local attempt err_out rc
  local check_role="${role_guid:-$role_name}"
  for attempt in $(seq 1 12); do
    if az role assignment list --assignee "$principal_id" --role "$role_name" --scope "$scope" --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; then
      log_info "RBAC verified: ${label} -> ${role_name} @ ${scope}"
      return 0
    fi
    if [[ -n "$role_guid" ]] && az role assignment list --assignee "$principal_id" --role "$role_guid" --scope "$scope" --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; then
      log_info "RBAC verified: ${label} -> ${role_name} (${role_guid}) @ ${scope}"
      return 0
    fi
    set +e
    err_out="$(az role assignment create --assignee-object-id "$principal_id" --assignee-principal-type ServicePrincipal --role "$check_role" --scope "$scope" -o none 2>&1)"
    rc=$?
    set -e
    if [[ "$rc" -eq 0 ]] || echo "$err_out" | grep -qi "RoleAssignmentExists"; then
      if az role assignment list --assignee "$principal_id" --role "$role_name" --scope "$scope" --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/' \
        || { [[ -n "$role_guid" ]] && az role assignment list --assignee "$principal_id" --role "$role_guid" --scope "$scope" --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; }; then
        log_info "RBAC verified: ${label} -> ${role_name} @ ${scope}"
        return 0
      fi
    elif echo "$err_out" | grep -qiE "AuthorizationFailed|roleAssignments/write"; then
      {
        echo "ERROR: Failed to grant '${role_name}' to '${label}' on '${scope}': ${err_out}"
        echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---"
        echo "az role assignment create --assignee-object-id \"${principal_id}\" --assignee-principal-type ServicePrincipal --role \"${check_role}\" --scope \"${scope}\""
        echo "--- FDAI_PRIVILEGED_HANDOFF_END (azure_rbac_admin) ---"
      } >&2
      exit 1
    fi
    log_info "Waiting for AAD propagation/RBAC (${label} -> ${role_name}, attempt ${attempt}/12)..."
    sleep 5
  done
  die "RBAC role assignment failed readback verification (${label} -> ${role_name} @ ${scope}): ${err_out:-unknown}"
}

# hub_app_final_state <app> : waits until Azure applied the last change, and prints the state (empty when unknown).
hub_app_final_state() {
  local state="" _
  for _ in $(seq 1 60); do
    state="$(az containerapp show -g "$RG" -n "$1" --query properties.provisioningState -o tsv 2>/dev/null || true)"
    case "$state" in InProgress|Updating|Creating|Waiting) sleep 5 ;; *) break ;; esac
  done
  printf '%s' "$state"
}

put_hub_aca_resource_with_acr_retry() {
  local uri="$1" body_file="$2" label="$3"
  local attempt err_out rc wait_s failed_later=0
  for attempt in 1 2 3 4 5 6 7; do
    set +e
    err_out="$(az rest --method PUT --uri "$uri" --headers "Content-Type=application/json" --body "@${body_file}" -o none 2>&1)"
    rc=$?
    set -e
    if [[ "$rc" -eq 0 ]]; then
      # Azure can accept the app and refuse the image pull later. The state does not name the reason, so an app
      # that failed is sent only twice more. The later steps report an app that still does not work.
      [[ "$failed_later" -lt 2 && "$(hub_app_final_state "$label")" == "Failed" ]] || return 0
      failed_later=$((failed_later + 1))
      log_warn "Azure accepted ${label}, but could not start it (${failed_later}/2) - sending it again in 15s..."
      sleep 15
      continue
    fi
    if [[ "$attempt" -lt 7 ]] && grep -Eiq 'unable to pull image|UNAUTHORIZED|AcrPull|is not allowed access|Get "https://[^"]+/v2/|InvalidParameterValueInContainerTemplate|no such host|failed to resolve registry|dial tcp: lookup|FailedIdentityOperation|pending delete operation|already exists|ProvisioningInProgress|InProgress|KeyVault|Key Vault|keyVaultUrl|secretRef' <<<"$err_out"; then
      wait_s=$((attempt * 15))
      [[ "$wait_s" -gt 45 ]] && wait_s=45
      log_warn "Transient ACA create/update failure for ${label} (attempt ${attempt}/7; Private ACR DNS/RBAC may still be settling) - retrying in ${wait_s}s..."
      sleep "$wait_s"
      continue
    fi
    printf '%s\n' "$err_out" >&2
    return "$rc"
  done
}

# update_hub_app <az containerapp update args...> : a changed app pulls its image again, and a closed registry can
# refuse single pulls while its private address is not known everywhere.
update_hub_app() {
  local attempt err_out rc
  for attempt in 1 2 3 4 5; do
    rc=0
    err_out="$(az containerapp update "$@" 2>&1 >/dev/null)" || rc=$?
    [[ "$rc" -eq 0 ]] && return 0
    [[ "$attempt" -lt 5 ]] && grep -Eiq 'unable to pull image|is not allowed access|Get "https://[^"]+/v2/' <<<"$err_out" || break
    log_warn "The registry refused one image pull (attempt ${attempt}/5) - trying again in 15s..."
    sleep 15
  done
  printf '%s\n' "$err_out" >&2
  return "$rc"
}

# ------------------------------------------------------------------------------
# Immutable image tag + digest resolution (no mutable `latest`).
# ------------------------------------------------------------------------------
resolve_hub_image_tag() {
  local head_sha="" dirty=0
  if command -v git >/dev/null 2>&1 && git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    head_sha="$(git -C "$ROOT" rev-parse --short=8 HEAD 2>/dev/null || true)"
    if [[ -n "$(git -C "$ROOT" status --porcelain --untracked-files=no 2>/dev/null || true)" ]]; then
      dirty=1
    fi
  fi
  if [[ "$BUILD_FROM_SOURCE" -eq 1 && "$dirty" -eq 1 && "$ALLOW_DIRTY" -ne 1 ]]; then
    die "Refusing to build the Lifecycle Hub image from a dirty git working tree (commit/stash changes or pass --allow-dirty)."
  fi
  if [[ -z "$IMAGE_TAG" ]]; then
    [[ -n "$head_sha" ]] || die "Cannot derive an immutable image tag (no git checkout); pass --hub-image <repo@sha256:...> or --image-tag <immutable-tag>."
    IMAGE_TAG="$head_sha"
    if [[ "$dirty" -eq 1 ]]; then
      # Unique, never-reused tag for operator-approved dirty builds.
      IMAGE_TAG="${head_sha}-dirty-$(date -u +%Y%m%d%H%M%S)"
    fi
  fi
  [[ "${IMAGE_TAG,,}" != "latest" ]] || die "Image tag 'latest' is mutable and refused."
  HUB_TAG_REUSABLE=0
  if [[ -n "$head_sha" && "$dirty" -eq 0 && "$IMAGE_TAG" == "$head_sha" ]]; then
    # Only a clean git SHA tag that matches HEAD may short-circuit the rebuild.
    HUB_TAG_REUSABLE=1
  fi
}

# Without --hub-image and --build-from-source: a Hub that runs keeps its image, and a new one gets the newest
# published image. HUB_IMAGE_PROBLEM says why no image was found.
choose_hub_image() {
  local current rc=0
  # The network test creates no container app.
  [[ -z "$HUB_IMAGE" && "$BUILD_FROM_SOURCE" -eq 0 && "$PREPARE_NETWORK" != "1" ]] || return 0
  current="$(az resource show --ids "/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${HUB_APP_NAME}" \
    --query 'properties.template.containers[0].image' -o tsv --only-show-errors 2>/dev/null </dev/null)" || rc=$?
  # The Azure CLI ends with 3 when the app does not exist. After any other failure a Hub can run there, and a
  # new image would replace its image.
  if [[ "$rc" -ne 0 && "$rc" -ne 3 ]]; then
    HUB_IMAGE_PROBLEM=unknown
    return 0
  fi
  rc=0
  if [[ "$current" == "${ACR_NAME}."*/* ]]; then
    # This image was built from source, and only that path signs the app in to its registry.
    HUB_IMAGE_PROBLEM=built
    return 0
  elif [[ -n "$current" ]]; then
    HUB_IMAGE="$current"
    log_info "Lifecycle Hub image: ${HUB_IMAGE} (the running Hub keeps it; pass --hub-image to change it)"
    return 0
  fi
  # shellcheck source=lib/az-common.sh
  HUB_IMAGE="$(source "${SCRIPT_DIR}/lib/az-common.sh" && fdai_newest_hub_image)" || rc=$?
  case "$rc" in
    0) log_info "Lifecycle Hub image: ${HUB_IMAGE} (the newest published image)" ;;
    2) HUB_IMAGE="" HUB_IMAGE_PROBLEM=unsigned ;;
    *) HUB_IMAGE="" HUB_IMAGE_PROBLEM=unreadable ;;
  esac
}

# The part of the plan check that reads the source of the image.
check_planned_hub_source() {
  [[ -f "${ROOT}/deploy_rs/Dockerfile.hubs.rust" ]] || \
    die "--build-from-source needs a complete checkout, and deploy_rs/Dockerfile.hubs.rust is missing. Pass a digest-pinned --hub-image instead."
  resolve_hub_image_tag
}

# hub_plan_check <dry-run|install>: ask Azure about the resources that this script creates, before the first
# one. The body is a subshell: it names them like deploy-console-azure.sh, and this script keeps its own values.
hub_plan_check() (
  release=""
  RUNTIME=aca EPHEMERAL_DB=0 EXISTING_PG_SERVER="" AI_MODEL_MODE="" STORAGE_TYPE=AzureFile
  FDAI_PLAN_APP="$HUB_APP_NAME" FDAI_PLAN_VNET=0
  UAMI_CONSOLE="$UAMI_HUB_NAME" RESOLVED_VNET_NAME="$VNET_NAME" KEY_VAULT_PURGE_PROTECTION=1 KEY_VAULT_RETENTION_DAYS=90
  PE_ACR_NAME="pep-${ACR_NAME}-acr" PE_KV_NAME="pep-${KEY_VAULT_NAME}-kv" PE_PG_NAME="pep-${PG_SERVER}-pg" PE_FILE_NAME="pep-${STORAGE_ACCOUNT}-file"
  if [[ "$NETWORK_MODE" != "public" ]]; then
    FDAI_PLAN_VNET=1
    VNET_CIDR="${VNET_CIDR:-10.220.0.0/24}"
    set_hub_vnet_subnets "$VNET_CIDR"
  fi
  [[ "$DATABASE_MODE" == "managed" ]] || DATABASE_MODE=self-hosted
  if [[ -z "$HUB_IMAGE" && "$BUILD_FROM_SOURCE" -eq 1 ]]; then
    release=check_planned_hub_source
    ACR_SKU=Basic
    if [[ "$NETWORK_MODE" != "public" || "$DEPLOYMENT_MODE" == "production" ]]; then ACR_SKU=Premium; fi
  else
    ACR_NAME=""
    if [[ "$PREPARE_NETWORK" != "1" ]]; then FDAI_PLAN_IMAGE="$HUB_IMAGE" FDAI_PLAN_IMAGE_PROBLEM="$HUB_IMAGE_PROBLEM"; fi
  fi
  fdai_plan_check "$1" "$SUBSCRIPTION_ID" "$release"
)

# Prints "<login>/<repo>@sha256:..." for a tag in the Hub ACR (deploy by digest).
resolve_hub_image_digest_ref() {
  local login="$1" repo="$2" tag="$3" dg="" attempt
  for attempt in 1 2 3; do
    dg="$(az acr repository show -n "$ACR_NAME" --image "${repo}:${tag}" --query digest -o tsv </dev/null 2>/dev/null || true)"
    [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]] && break
    sleep 3
  done
  if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
    printf '%s/%s@%s' "$login" "$repo" "$dg"
    return 0
  fi
  return 1
}

# ------------------------------------------------------------------------------
# Key Vault secrets via the ARM control plane (works with KV public access
# disabled; values only travel through 0600 temp files / stdin, never argv/logs).
# ------------------------------------------------------------------------------
hub_kv_secret_arm_url() {
  printf 'https://management.azure.com/subscriptions/%s/resourceGroups/%s/providers/Microsoft.KeyVault/vaults/%s/secrets/%s?api-version=2023-07-01' \
    "$SUBSCRIPTION_ID" "$RG" "$KEY_VAULT_NAME" "$1"
}

# Returns 0 when the secret exists, 3 when it is definitively absent, 1 on read failure.
hub_kv_secret_state() {
  local name="$1" attempt err rc url
  url="$(hub_kv_secret_arm_url "$name")"
  for attempt in 1 2 3 4; do
    set +e
    err="$(az rest --method get --uri "$url" -o none 2>&1 </dev/null)"
    rc=$?
    set -e
    [[ "$rc" -eq 0 ]] && return 0
    if grep -Eiq 'SecretNotFound|ResourceNotFound|\(NotFound\)|Not Found|404' <<<"$err"; then
      return 3
    fi
    sleep $(( attempt * 3 ))
  done
  log_warn "Key Vault secret '${name}' metadata read failed: ${err%%$'\n'*}"
  return 1
}

# Creates the secret from a 0600 file ONLY when absent (never rotates silently).
ensure_hub_kv_secret_from_file() {
  local name="$1" value_file="$2" content_type="$3" state=0
  hub_kv_secret_state "$name" || state=$?
  case "$state" in
    0)
      log_info "Key Vault secret '${name}' already exists in '${KEY_VAULT_NAME}'; keeping current value (no silent rotation)."
      return 0
      ;;
    3) ;;
    *) die "Could not determine whether Key Vault secret '${name}' exists (read failure); refusing to create/overwrite it." ;;
  esac
  [[ -s "$value_file" ]] || die "Internal error: empty value file for Key Vault secret '${name}'."
  jq -cn --rawfile v "$value_file" --arg ct "$content_type" '{properties:{value:($v | rtrimstr("\n")), contentType:$ct}}' \
    | az rest --method put --uri "$(hub_kv_secret_arm_url "$name")" --headers "Content-Type=application/json" --body @/dev/stdin -o none
  log_info "Created Key Vault secret '${name}' in '${KEY_VAULT_NAME}'."
}

# Writes base64(PKCS#8 v2 Ed25519 with embedded public key) into a 0600 file.
# ring's Ed25519KeyPair::from_pkcs8 requires the v2 (RFC 8410 OneAsymmetricKey) encoding,
# while `openssl genpkey` emits v1, so the v2 document is assembled from the seed + public key.
generate_hub_signing_key_b64_file() {
  local out="$1" d
  d="$(mktemp -d /tmp/.fdai-hub-key-XXXXXX)"
  TEMP_FILES+=("$d")
  chmod 700 "$d"
  openssl genpkey -algorithm ed25519 -outform DER -out "$d/v1.der" >/dev/null 2>&1 || die "openssl failed to generate an Ed25519 key."
  openssl pkey -inform DER -in "$d/v1.der" -pubout -outform DER -out "$d/pub.der" >/dev/null 2>&1 || die "openssl failed to derive the Ed25519 public key."
  [[ "$(wc -c <"$d/v1.der" | tr -d ' ')" == "48" && "$(wc -c <"$d/pub.der" | tr -d ' ')" == "44" ]] || die "Unexpected Ed25519 DER sizes from openssl."
  {
    printf '\x30\x51\x02\x01\x01\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'
    tail -c 32 "$d/v1.der"
    printf '\x81\x21\x00'
    tail -c 32 "$d/pub.der"
  } >"$d/v2.der"
  [[ "$(wc -c <"$d/v2.der" | tr -d ' ')" == "83" ]] || die "Failed to assemble PKCS#8 v2 Ed25519 document."
  : >"$out"
  chmod 600 "$out"
  base64 <"$d/v2.der" | tr -d '\n' >"$out"
  rm -rf "$d"
}

# ------------------------------------------------------------------------------
# Managed PostgreSQL secret hygiene helpers.
# ------------------------------------------------------------------------------
# Prints the retained Hub DSN. Returns 0 found, 3 definitively missing (app or secret
# absent), 1 on read failure (caller must NOT rotate the admin password).
read_hub_dsn_secret() {
  local attempt out rc app_state=0 err
  set +e
  err="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query id -o tsv 2>&1 </dev/null)"
  rc=$?
  set -e
  if [[ "$rc" -ne 0 ]]; then
    if grep -Eiq 'ResourceNotFound|was not found|could not be found|NotFound' <<<"$err"; then
      return 3
    fi
    app_state=1
  fi
  local url="https://management.azure.com/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${HUB_APP_NAME}/listSecrets?api-version=2025-01-01"
  for attempt in 1 2 3 4; do
    set +e
    out="$(az rest --method post --uri "$url" -o json 2>/dev/null </dev/null)"
    rc=$?
    set -e
    if [[ "$rc" -eq 0 ]] && jq -e '.value | type == "array"' <<<"$out" >/dev/null 2>&1; then
      local v
      v="$(jq -r '.value[] | select(.name == "fdai-hub-database-url") | .value // empty' <<<"$out")"
      if [[ -n "$v" ]]; then
        printf '%s' "$v"
        return 0
      fi
      return 3
    fi
    sleep $(( attempt * 3 ))
  done
  [[ "$app_state" -eq 0 ]] || log_warn "Container App '${HUB_APP_NAME}' lookup failed: ${err%%$'\n'*}"
  return 1
}

# Upgrade the retained DSN TLS mode: fdai-adapter-postgres verifies chain + hostname
# against webpki roots (DigiCert/Microsoft roots used by Azure PG) for verify-full.
normalize_hub_dsn_tls() {
  local dsn="$1"
  if [[ "$dsn" == *"sslmode=require"* ]]; then
    dsn="${dsn//sslmode=require/sslmode=verify-full}"
  fi
  printf '%s' "$dsn"
}

hub_pg_arm_url() {
  printf 'https://management.azure.com/subscriptions/%s/resourceGroups/%s/providers/Microsoft.DBforPostgreSQL/flexibleServers/%s?api-version=2024-08-01' \
    "$SUBSCRIPTION_ID" "$RG" "$PG_SERVER"
}

# Rotate the PG admin password via ARM PATCH (stdin body; never --admin-password argv).
set_hub_pg_admin_password_arm() {
  local pw_file="$1"
  jq -cn --rawfile pw "$pw_file" '{properties:{administratorLoginPassword:($pw | rtrimstr("\n"))}}' \
    | az rest --method patch --uri "$(hub_pg_arm_url)" --headers "Content-Type=application/json" --body @/dev/stdin -o none
}

wait_hub_pg_ready() {
  local st="" i
  for i in $(seq 1 90); do
    st="$(az postgres flexible-server show -g "$RG" -n "$PG_SERVER" --query state -o tsv 2>/dev/null || true)"
    case "$st" in
      Ready) return 0 ;;
      Failed|Dropping|Disabled) break ;;
    esac
    sleep 10
  done
  log_warn "PostgreSQL Flexible Server '${PG_SERVER}' did not reach Ready (last_state=${st:-absent})."
  return 1
}

# Azure refuses every setting until the standby of a zone-redundant server exists, minutes after the server
# reports Ready. A value that an operator chose stays.
apply_hub_pg_settings() {
  local pair name err i told=0
  for pair in "azure.extensions=VECTOR,PG_TRGM,PGCRYPTO,UUID-OSSP,PGAUDIT" ssl_min_protocol_version=TLSv1.2 \
    pgaudit.log=DDL,ROLE,WRITE connection_throttle.enable=on log_connections=on log_disconnections=on log_checkpoints=on; do
    name="${pair%%=*}"
    [[ "$(az postgres flexible-server parameter show -g "$RG" -s "$PG_SERVER" --name "$name" --query source -o tsv 2>/dev/null || true)" != "user-override" ]] || continue
    for i in $(seq 1 "${FDAI_PG_SETTING_POLLS:-80}"); do
      err="$(az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name "$name" --value "${pair#*=}" -o none 2>&1 >/dev/null)" && continue 2
      grep -qiE 'UpdateUnAllowedDuringHA|provisioned with high availability|ServerIsBusy' <<<"$err" || break
      if [[ "$told" -eq 0 ]]; then
        log_info "Waiting until Azure finishes the standby of '${PG_SERVER}'. It refuses settings until then, usually for about 5 minutes..."
        told=1
      fi
      sleep "${FDAI_PG_SETTING_INTERVAL:-15}"
    done
    log_warn "The setting '${name}' of the PostgreSQL server '${PG_SERVER}' was not applied: $(tail -n 3 <<<"$err" | cut -c1-500)"
  done
}

# Sets HUB_PG_PW_FILE to a fresh 0600 file holding a complex random admin password.
new_hub_pg_password_file() {
  HUB_PG_PW_FILE="$(mktemp /tmp/.fdai-hub-pgpw-XXXXXX)"
  TEMP_FILES+=("$HUB_PG_PW_FILE")
  chmod 600 "$HUB_PG_PW_FILE"
  printf 'Fd%s9a' "$(openssl rand -base64 32 | tr -dc 'A-Za-z0-9' | head -c 24)" >"$HUB_PG_PW_FILE"
}

hub_dsn_from_password_file() {
  local pw_file="$1"
  printf 'postgresql://%s:%s@%s:5432/%s?sslmode=verify-full' "$PG_ADMIN" "$(tr -d '\r\n' <"$pw_file")" "$PG_HOST" "$PG_DB"
}

# ACA health probes for the Hub container (port 8080). /readyz gates traffic until the
# signing key is loaded, the audit chain is intact and PG hydration succeeded; /healthz is
# a cheap liveness check. Both are exempt from the remote Host allowlist (probe Host = pod IP).
# ACA caps failureThreshold at 10, so the startup budget is 10s + 10 x 20s = ~210s.
hub_probes_json() {
  jq -cn '[
    {type:"Startup", httpGet:{path:"/readyz", port:8080, scheme:"HTTP"},
     initialDelaySeconds:10, periodSeconds:20, timeoutSeconds:5, failureThreshold:10},
    {type:"Readiness", httpGet:{path:"/readyz", port:8080, scheme:"HTTP"},
     periodSeconds:10, timeoutSeconds:5, failureThreshold:3, successThreshold:1},
    {type:"Liveness", httpGet:{path:"/healthz", port:8080, scheme:"HTTP"},
     periodSeconds:30, timeoutSeconds:5, failureThreshold:3}
  ]'
}

usage() {
  sed -n '2,36p' "${BASH_SOURCE[0]}"
}

log_info() {
  printf '[deploy-lifecycle-hub] %s\n' "$*"
}

log_warn() {
  printf '[deploy-lifecycle-hub] WARN: %s\n' "$*" >&2
}

die() {
  printf '[deploy-lifecycle-hub] ERROR: %s\n' "$*" >&2
  exit 1
}

# Canonical Microsoft CAF Azure public-region short token table (synchronized with fdai-contracts::azure_naming).
# Fail-closed on unknown regions (no truncation).
region_short() {
  case "${1,,}" in
    australiaeast) printf 'aue' ;;
    australiacentral) printf 'auc' ;;
    australiacentral2) printf 'auc2' ;;
    australiasoutheast) printf 'ause' ;;
    austriaeast) printf 'ate' ;;
    belgiumcentral) printf 'bec' ;;
    brazilsouth) printf 'brs' ;;
    brazilsoutheast) printf 'brse' ;;
    canadacentral) printf 'cac' ;;
    canadaeast) printf 'cae' ;;
    centralindia) printf 'cin' ;;
    centralus) printf 'cus' ;;
    chilecentral) printf 'clc' ;;
    eastasia) printf 'ea' ;;
    eastus) printf 'eus' ;;
    eastus2) printf 'eus2' ;;
    francecentral) printf 'frc' ;;
    francesouth) printf 'frs' ;;
    germanynorth) printf 'gn' ;;
    germanywestcentral) printf 'gwc' ;;
    indonesiacentral) printf 'idc' ;;
    israelcentral) printf 'ilc' ;;
    italynorth) printf 'itn' ;;
    japaneast) printf 'jpe' ;;
    japanwest) printf 'jpw' ;;
    koreacentral) printf 'krc' ;;
    koreasouth) printf 'krs' ;;
    malaysiawest) printf 'myw' ;;
    mexicocentral) printf 'mxc' ;;
    newzealandnorth) printf 'nzn' ;;
    northcentralus) printf 'ncus' ;;
    northeurope) printf 'neu' ;;
    norwayeast) printf 'nwe' ;;
    norwaywest) printf 'nww' ;;
    polandcentral) printf 'plc' ;;
    qatarcentral) printf 'qac' ;;
    southafricanorth) printf 'san' ;;
    southafricawest) printf 'saw' ;;
    southcentralus) printf 'scus' ;;
    southeastasia) printf 'sea' ;;
    southindia) printf 'sin' ;;
    spaincentral) printf 'spc' ;;
    swedencentral) printf 'swc' ;;
    switzerlandnorth) printf 'swn' ;;
    switzerlandwest) printf 'sww' ;;
    taiwannorth) printf 'twn' ;;
    uaecentral) printf 'uac' ;;
    uaenorth) printf 'uan' ;;
    uksouth) printf 'uks' ;;
    ukwest) printf 'ukw' ;;
    westcentralus) printf 'wcus' ;;
    westeurope) printf 'weu' ;;
    westindia) printf 'win' ;;
    westus) printf 'wus' ;;
    westus2) printf 'wus2' ;;
    westus3) printf 'wus3' ;;
    *) return 1 ;;
  esac
}

is_uuid() {
  [[ "$1" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]]
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --region) REGION="${2:-}"; shift 2 ;;
    --subscription) SUBSCRIPTION_ID="${2:-}"; shift 2 ;;
    --resource-group) RG="${2:-}"; shift 2 ;;
    --database) DATABASE_MODE="${2:-}"; shift 2 ;;
    --mode) DEPLOYMENT_MODE="${2,,}"; shift 2 ;;
    --network-mode) NETWORK_MODE="${2,,}"; shift 2 ;;
    --egress-mode) EGRESS_MODE="${2,,}"; shift 2 ;;
    --hub-vnet-id) NET_HUB_VNET_ID="${2:-}"; shift 2 ;;
    --egress-next-hop-ip) EGRESS_NEXT_HOP_IP="${2:-}"; shift 2 ;;
    --hub-peering-name) NET_HUB_PEERING_NAME="${2:-}"; shift 2 ;;
    --fdai-peering-name) NET_FDAI_PEERING_NAME="${2:-}"; shift 2 ;;
    --prepare-network) PREPARE_NETWORK=1; shift ;;
    --private-dns-mode) PRIVATE_DNS_MODE="${2,,}"; shift 2 ;;
    --private-dns-rg) PRIVATE_DNS_RG="${2:-}"; shift 2 ;;
    --skip-dns-vnet-link) SKIP_DNS_VNET_LINK=1; shift ;;
    --subnet-nsg-id) SUBNET_NSG_ID="${2:-}"; shift 2 ;;
    --no-auto-subnet-nsg) AUTO_SUBNET_NSG=0; shift ;;
    --no-allow-azure-services) ALLOW_AZURE_SERVICES_FIREWALL=0; shift ;;
    --private-law-access) PRIVATE_LAW_ACCESS=1; shift ;;
    --pg-entra-auth) PG_ENTRA_AUTH=1; shift ;;
    --allowed-cidrs|--console-allowed-cidrs) ALLOWED_CIDRS="${2:-}"; shift 2 ;;
    --vnet-name) VNET_NAME="${2:-}"; shift 2 ;;
    --vnet-cidr) VNET_CIDR="${2:-}"; shift 2 ;;
    --subnet-aca-name) SUBNET_ACA="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --subnet-pe-name) SUBNET_PE="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --subnet-probe-name) FDAI_PROBE_SUBNET="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --allow-custom-naming) ALLOW_CUSTOM_NAMING=1; shift ;;
    --build-from-source) BUILD_FROM_SOURCE=1; shift ;;
    --law-name) LAW_NAME="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --appi-name) APPI_NAME="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --law-retention-days) LAW_RETENTION_DAYS="${2:-}"; shift 2 ;;
    --law-daily-quota-gb) LAW_DAILY_QUOTA_GB="${2:-}"; shift 2 ;;
    --uami-hub-name) UAMI_HUB_NAME="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --storage-account) STORAGE_ACCOUNT="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --storage-share) STORAGE_SHARE="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pg-server-name) PG_SERVER="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --hub-app-name) HUB_APP_NAME="${2:-}"; shift 2 ;;
    --env-name) ENV_NAME="${2:-}"; shift 2 ;;
    --acr-name) ACR_NAME="${2:-}"; shift 2 ;;
    --hub-image) HUB_IMAGE="${2:-}"; shift 2 ;;
    --image-tag) IMAGE_TAG="${2:-}"; IMAGE_TAG_EXPLICIT=1; shift 2 ;;
    --allow-dirty) ALLOW_DIRTY=1; shift ;;
    --allow-pg-downgrade) ALLOW_PG_DOWNGRADE=1; shift ;;
    --key-vault-name) KEY_VAULT_NAME="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --release-hub-url) RELEASE_HUB_URL="${2:-}"; shift 2 ;;
    --entra-tenant-id) ENTRA_TENANT_ID="${2:-}"; shift 2 ;;
    --entra-client-id) ENTRA_CLIENT_ID="${2:-}"; shift 2 ;;
    --entra-operator-scope) ENTRA_OPERATOR_SCOPE="${2:-}"; shift 2 ;;
    --entra-operator-ids) ENTRA_OPERATOR_IDS="${2:-}"; shift 2 ;;
    --bind-entra-only) BIND_ENTRA_ONLY=1; shift ;;
    --resume-from) RESUME_FROM="${2:-}"; shift 2 ;;
    --force-reconcile) FORCE_RECONCILE=1; shift ;;
    --tag) append_azure_tag_pair "${2:-}"; shift 2 ;;
    --tags) append_azure_tags_list "${2:-}"; shift 2 ;;
    --yes) AUTO_APPROVE=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "Unknown argument: $1" ;;
  esac
done

# Normalize database mode aliases
case "${DATABASE_MODE,,}" in
  embedded-files|embedded|self-hosted|postgres-aca|files)
    DATABASE_MODE="embedded-files"
    ;;
  managed|postgres-flex|postgresql)
    DATABASE_MODE="managed"
    ;;
  *)
    die "Unsupported --database '${DATABASE_MODE}'. Use 'embedded-files' or 'managed'."
    ;;
esac

case "${DEPLOYMENT_MODE,,}" in
  production|test) DEPLOYMENT_MODE="${DEPLOYMENT_MODE,,}" ;;
  *) die "Unsupported --mode '${DEPLOYMENT_MODE}'. Use 'production' or 'test'." ;;
esac

case "${NETWORK_MODE,,}" in
  public|private-backends|full-private) NETWORK_MODE="${NETWORK_MODE,,}" ;;
  *) die "Unsupported --network-mode '${NETWORK_MODE}'. Use 'public', 'private-backends', or 'full-private'." ;;
esac

fdai_net_validate_options "$NETWORK_MODE" || exit 1

case "${PRIVATE_DNS_MODE,,}" in
  auto|existing) PRIVATE_DNS_MODE="${PRIVATE_DNS_MODE,,}" ;;
  *) die "Unsupported --private-dns-mode '${PRIVATE_DNS_MODE}'. Use 'auto' or 'existing'." ;;
esac
if [[ "$NETWORK_MODE" != "public" && "$PRIVATE_DNS_MODE" == "existing" && -z "$PRIVATE_DNS_RG" ]]; then
  die "--private-dns-mode existing requires --private-dns-rg <resource-group>."
fi
validate_hub_allowed_cidrs "$ALLOWED_CIDRS"
if [[ ( "$NETWORK_MODE" == "full-private" || -n "$EGRESS_MODE" ) && -n "$ALLOWED_CIDRS" ]]; then
  die "--allowed-cidrs cannot be combined with --network-mode full-private or --egress-mode (internal-only VNet ILB has no public ingress)."
fi
if [[ -n "$VNET_CIDR" ]]; then
  set_hub_vnet_subnets "$VNET_CIDR"
  if _reserved="$(fdai_net_reserved "$VNET_CIDR")"; then
    die "--vnet-cidr '${VNET_CIDR}' overlaps '${_reserved}', which Azure Container Apps reserves."
  fi
fi

REGION="${REGION,,}"
if [[ ! "$REGION" =~ ^[a-z0-9]{2,32}$ ]]; then
  die "Invalid Azure region: '${REGION}'"
fi
if ! RSHORT="$(region_short "$REGION")"; then
  die "Azure region '${REGION}' is not in the reviewed Microsoft CAF region token table."
fi
ensure_fdai_base_tags

if [[ -n "$ENTRA_TENANT_ID" ]] && ! is_uuid "$ENTRA_TENANT_ID"; then
  die "Invalid --entra-tenant-id (must be a UUID): '${ENTRA_TENANT_ID}'"
fi
if [[ -n "$ENTRA_CLIENT_ID" ]] && ! is_uuid "$ENTRA_CLIENT_ID"; then
  die "Invalid --entra-client-id (must be a UUID): '${ENTRA_CLIENT_ID}'"
fi
if [[ -n "$ENTRA_TENANT_ID" && -z "$ENTRA_CLIENT_ID" ]] || [[ -z "$ENTRA_TENANT_ID" && -n "$ENTRA_CLIENT_ID" ]]; then
  die "Both --entra-tenant-id and --entra-client-id must be provided together."
fi
if [[ "$BIND_ENTRA_ONLY" -eq 1 && ( -z "$ENTRA_TENANT_ID" || -z "$ENTRA_CLIENT_ID" ) ]]; then
  die "--bind-entra-only requires both --entra-tenant-id and --entra-client-id."
fi

if [[ -n "$ENTRA_CLIENT_ID" && -z "$ENTRA_OPERATOR_SCOPE" ]]; then
  ENTRA_OPERATOR_SCOPE="api://${ENTRA_CLIENT_ID}/Hub.Operator"
fi

if [[ -n "$RESUME_FROM" ]]; then
  RESUME_FROM="${RESUME_FROM,,}"
  if ! RESUME_FROM_INDEX="$(deploy_stage_index "$RESUME_FROM")"; then
    die "Unsupported --resume-from stage '${RESUME_FROM}'. Allowed: ${DEPLOY_STAGE_ORDER[*]}"
  fi
fi

# Resolve subscription context only for live runs (skip slow `az` startup during --dry-run)
if [[ -z "$SUBSCRIPTION_ID" && "$DRY_RUN" -ne 1 ]]; then
  if command -v az >/dev/null 2>&1; then
    SUBSCRIPTION_ID="$(az account show --query id -o tsv 2>/dev/null || true)"
  fi
fi

SUB_HASH="000000"
if [[ -n "$SUBSCRIPTION_ID" ]]; then
  SUB_HASH="$(printf '%s' "$SUBSCRIPTION_ID" | sha256sum | cut -c1-6)"
fi

[[ -z "$RG" ]] && RG="rg-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$HUB_APP_NAME" ]] && HUB_APP_NAME="ca-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$ENV_NAME" ]] && ENV_NAME="cae-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$LAW_NAME" ]] && LAW_NAME="log-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$APPI_NAME" ]] && APPI_NAME="appi-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$UAMI_HUB_NAME" ]] && UAMI_HUB_NAME="id-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$VNET_NAME" ]] && VNET_NAME="vnet-fdai-hub-${RSHORT}"
[[ -z "$STORAGE_ACCOUNT" ]] && STORAGE_ACCOUNT="$(printf 'stfdaihub%s%s' "$RSHORT" "$SUB_HASH" | tr -cd 'a-z0-9' | cut -c1-24)"
[[ -z "$PG_SERVER" ]] && PG_SERVER="psql-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$ACR_NAME" ]] && ACR_NAME="$(printf 'crfdaihub%s%s' "$RSHORT" "$SUB_HASH" | tr -cd 'a-z0-9' | cut -c1-50)"
[[ -z "$KEY_VAULT_NAME" ]] && KEY_VAULT_NAME="kv-fdai-hub-${RSHORT}-${SUB_HASH}"
if [[ "$BIND_ENTRA_ONLY" -ne 1 ]]; then
  [[ "$KEY_VAULT_NAME" =~ ^[A-Za-z][A-Za-z0-9-]{1,22}[A-Za-z0-9]$ && "$KEY_VAULT_NAME" != *--* ]] || \
    die "--key-vault-name '${KEY_VAULT_NAME}' must be 3..24 chars (letters, digits, single hyphens; start with a letter)"
  if [[ "$IMAGE_TAG_EXPLICIT" -eq 1 ]]; then
    [[ "$IMAGE_TAG" =~ ^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$ ]] || die "--image-tag '${IMAGE_TAG}' is not a valid OCI tag"
    [[ "${IMAGE_TAG,,}" != "latest" ]] || die "--image-tag 'latest' is mutable and refused; use a git SHA or release version"
  fi
fi

if [[ "$ALLOW_CUSTOM_NAMING" != "1" && "$BIND_ENTRA_ONLY" -ne 1 ]]; then
  [[ "${RG,,}" =~ ^rg- ]] || die "--resource-group '${RG}' must follow Microsoft CAF prefix 'rg-' (or pass --allow-custom-naming)"
  [[ "${HUB_APP_NAME,,}" =~ ^ca- ]] || die "--hub-app-name '${HUB_APP_NAME}' must follow Microsoft CAF prefix 'ca-' (or pass --allow-custom-naming)"
  [[ "${ENV_NAME,,}" =~ ^cae- ]] || die "--env-name '${ENV_NAME}' must follow Microsoft CAF prefix 'cae-' (or pass --allow-custom-naming)"
  [[ "${LAW_NAME,,}" =~ ^log- ]] || die "--law-name '${LAW_NAME}' must follow Microsoft CAF prefix 'log-' (or pass --allow-custom-naming)"
  [[ "${APPI_NAME,,}" =~ ^appi- ]] || die "--appi-name '${APPI_NAME}' must follow Microsoft CAF prefix 'appi-' (or pass --allow-custom-naming)"
  [[ "${UAMI_HUB_NAME,,}" =~ ^id- ]] || die "--uami-hub-name '${UAMI_HUB_NAME}' must follow Microsoft CAF prefix 'id-' (or pass --allow-custom-naming)"
  [[ "${STORAGE_ACCOUNT}" =~ ^st[a-z0-9]{1,22}$ ]] || die "--storage-account '${STORAGE_ACCOUNT}' must follow Microsoft CAF prefix 'st' (3..24 lowercase alnum)"
  [[ "${PG_SERVER,,}" =~ ^(psql|pgsql)- ]] || die "--pg-server-name '${PG_SERVER}' must follow Microsoft CAF prefix 'psql-' (or pass --allow-custom-naming)"
  [[ "${ACR_NAME}" =~ ^cr[a-z0-9]{3,48}$ ]] || die "--acr-name '${ACR_NAME}' must follow Microsoft CAF prefix 'cr' (5..50 lowercase alnum)"
  [[ "${KEY_VAULT_NAME,,}" =~ ^kv- ]] || die "--key-vault-name '${KEY_VAULT_NAME}' must follow Microsoft CAF prefix 'kv-' (or pass --allow-custom-naming)"
fi

print_phase2_handoff() {
  local hub_url="$1"
  cat <<EOF
------------------------------------------------------------------------
[deploy-lifecycle-hub] Phase 2: Entra Operator Auth Handoff
  Hub HTTPS Origin : ${hub_url}
  SPA Redirect URI : ${hub_url}
  App Role / Scope : Hub.Operator (api://<APP_CLIENT_ID>/Hub.Operator)

  [Step A - Entra Admin runs once to create the SPA app registration]
    APP_JSON=\$(az ad app create \\
      --display-name "fdai-lifecycle-hub" \\
      --sign-in-audience AzureADMyOrg \\
      --query "{appId:appId, id:id}" -o json)
    APP_ID=\$(echo "\$APP_JSON" | jq -r .appId)
    APP_OBJ=\$(echo "\$APP_JSON" | jq -r .id)
    az ad app update --id "\$APP_ID" --identifier-uris "api://\${APP_ID}"
    az rest --method PATCH \\
      --url "https://graph.microsoft.com/v1.0/applications/\${APP_OBJ}" \\
      --headers "Content-Type=application/json" \\
      --body "{\\"spa\\":{\\"redirectUris\\":[\\"${hub_url}\\"]}}"
    echo "ENTRA_CLIENT_ID=\$APP_ID"

  [Step B - Contributor binds Entra auth onto the deployed Hub]
    scripts/deployment/azure/deploy-lifecycle-hub-azure.sh \\
      --bind-entra-only \\
      --resource-group "${RG}" \\
      --hub-app-name "${HUB_APP_NAME}" \\
      --entra-tenant-id "<TENANT_ID>" \\
      --entra-client-id "<APP_CLIENT_ID>" \\
      --entra-operator-ids "<OPERATOR_OBJECT_ID>"
------------------------------------------------------------------------
EOF
}

build_entra_env_args() {
  local -n _out_ref=$1
  if [[ -n "$ENTRA_TENANT_ID" && -n "$ENTRA_CLIENT_ID" ]]; then
    _out_ref+=(
      "FDAI_ENTRA_TENANT_ID=${ENTRA_TENANT_ID}"
      "FDAI_API_AUDIENCE=api://${ENTRA_CLIENT_ID}"
      "FDAI_HUB_SPA_CLIENT_ID=${ENTRA_CLIENT_ID}"
      "FDAI_HUB_OPERATOR_SCOPE=${ENTRA_OPERATOR_SCOPE}"
    )
    if [[ -n "$ENTRA_OPERATOR_IDS" ]]; then
      _out_ref+=("FDAI_HUB_OPERATOR_IDS=${ENTRA_OPERATOR_IDS}")
    fi
  fi
}

# ------------------------------------------------------------------------------
# Phase 2 only: bind Entra Operator Auth onto an existing Container App
# ------------------------------------------------------------------------------
if [[ "$BIND_ENTRA_ONLY" -eq 1 ]]; then
  log_info "Phase 2 Entra Operator Auth binding plan:"
  log_info "  Subscription    : ${SUBSCRIPTION_ID:-<active>}"
  log_info "  Resource Group  : ${RG}"
if (( ${#RESOURCE_TAGS[@]} > 0 )); then
  log_info "  Resource Tags   : ${RESOURCE_TAGS[*]}"
fi
  log_info "  Container App   : ${HUB_APP_NAME}"
  log_info "  Entra Tenant ID : ${ENTRA_TENANT_ID}"
  log_info "  Entra Client ID : ${ENTRA_CLIENT_ID}"
  log_info "  Operator Scope  : ${ENTRA_OPERATOR_SCOPE}"
  log_info "  Operator IDs    : ${ENTRA_OPERATOR_IDS:-<any authenticated tenant user with role/scope>}"

  if [[ "$DRY_RUN" -eq 1 ]]; then
    log_info "DRY-RUN: Would run az containerapp update --resource-group ${RG} --name ${HUB_APP_NAME} with Entra operator_auth env vars."
    log_info "DRY-RUN VERIFIED (0 Azure resources modified)."
    exit 0
  fi

  command -v az >/dev/null 2>&1 || die "Azure CLI (az) is required."
  if [[ -n "$SUBSCRIPTION_ID" ]]; then
    az() {
      case "${1:-}" in
        ad|rest|extension|account|login|logout|version|config|configure|cloud)
          command az "$@"
          return $?
          ;;
      esac
      local _arg
      for _arg in "$@"; do
        case "$_arg" in
          --subscription|--subscription=*)
            command az "$@"
            return $?
            ;;
        esac
      done
      command az "$@" --subscription "$SUBSCRIPTION_ID"
    }
  fi

  HUB_FQDN="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query 'properties.configuration.ingress.fqdn' -o tsv)"
  [[ -n "$HUB_FQDN" ]] || die "Could not resolve HTTPS FQDN for Container App '${HUB_APP_NAME}' in '${RG}'."
  HUB_URL="https://${HUB_FQDN}"

  ENTRA_ENV_VARS=("FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN=${HUB_URL}")
  build_entra_env_args ENTRA_ENV_VARS

  log_info "Updating Container App '${HUB_APP_NAME}' with Entra operator_auth..."
  update_hub_app \
    -g "$RG" \
    -n "$HUB_APP_NAME" \
    --set-env-vars "${ENTRA_ENV_VARS[@]}" \
    -o none

  verify_hub_readiness "$HUB_URL"

  printf 'LIFECYCLE_HUB_ENTRA_BOUND READY %s\n' "$HUB_URL"
  exit 0
fi

# ------------------------------------------------------------------------------
# Phase 1 (+ optional inline Phase 2): Always-on Lifecycle Hub ACA provisioning
# ------------------------------------------------------------------------------
log_info "Always-on Lifecycle Hub deployment plan:"
log_info "  Subscription    : ${SUBSCRIPTION_ID:-<active>}"
log_info "  Region          : ${REGION}"
log_info "  Resource Group  : ${RG}"
if (( ${#RESOURCE_TAGS[@]} > 0 )); then
  log_info "  Resource Tags   : ${RESOURCE_TAGS[*]}"
fi
log_info "  Database Mode   : ${DATABASE_MODE}"
log_info "  Deployment Mode : ${DEPLOYMENT_MODE}"
log_info "  Network Mode    : ${NETWORK_MODE} (private_dns=${PRIVATE_DNS_MODE}${PRIVATE_DNS_RG:+, dns_rg=${PRIVATE_DNS_RG}})"
[[ "$NETWORK_MODE" != "public" ]] && log_info "  Egress          : $(fdai_net_describe)"
[[ "$NETWORK_MODE" == "public" ]] || log_info "  Virtual Network : ${VNET_NAME}"
log_info "  ACA Environment : ${ENV_NAME}"
log_info "  Log Analytics   : ${LAW_NAME} (retention=${LAW_RETENTION_DAYS}d, quota=${LAW_DAILY_QUOTA_GB}GB/day)"
log_info "  App Insights    : ${APPI_NAME}"
log_info "  Hub Identity    : ${UAMI_HUB_NAME}"
log_info "  Container App   : ${HUB_APP_NAME}"
if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
  log_info "  State Storage   : ${STORAGE_ACCOUNT} (Azure Files share: ${STORAGE_SHARE}, single replica)"
else
  log_info "  PostgreSQL Flex : ${PG_SERVER} (database: ${PG_DB}, same region ${REGION})"
fi
if [[ -n "$HUB_IMAGE" || "$BUILD_FROM_SOURCE" -eq 1 ]]; then
  log_info "  Container Image : ${HUB_IMAGE:-auto (build fdai-lifecycle-hub:${IMAGE_TAG:-<git-short-sha>} in ${ACR_NAME}, deployed by digest)}"
else
  log_info "  Container Image : auto (the newest published image, or the image of the running Hub)"
fi
log_info "  Key Vault       : ${KEY_VAULT_NAME} (Hub signing key + metrics bearer via UAMI secret references)"
log_info "  Release Hub URL : ${RELEASE_HUB_URL}"
if [[ -n "$ENTRA_TENANT_ID" && -n "$ENTRA_CLIENT_ID" ]]; then
  log_info "  Entra Auth      : inline (${ENTRA_TENANT_ID} / ${ENTRA_CLIENT_ID})"
else
  log_info "  Entra Auth      : deferred (fail-closed standby until Phase 2 handoff; zero Entra permissions required)"
fi
if [[ -n "$RESUME_FROM" ]]; then
  log_info "  Resume From     : ${RESUME_FROM} (skipping prior completed stages when resources exist)"
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  if [[ -z "$SUBSCRIPTION_ID" ]]; then
    log_info "Pass --subscription to let the dry run ask Azure whether it accepts these resources."
  elif ! { command -v az && command -v jq && command -v curl; } >/dev/null 2>&1; then
    log_warn "The dry run did not ask Azure, because az, jq or curl is not installed. The installation needs all three."
  else
    choose_hub_image
    hub_plan_check dry-run || exit 1
  fi
  print_phase2_handoff "https://${HUB_APP_NAME}.<cae-domain>.${REGION}.azurecontainerapps.io"
  log_info "DRY-RUN VERIFIED (0 Azure resources modified)."
  exit 0
fi

for cmd in az jq openssl curl; do
  command -v "$cmd" >/dev/null 2>&1 || die "Required tool '${cmd}' is not installed."
done
# Keep this minimum equal to FDAI_MIN_AZ_VERSION in lib/az-common.sh.
_MIN_AZ="${FDAI_MIN_AZ_VERSION:-2.88.0}"
_AZ_VERSION="$(command az version --query '"azure-cli"' -o tsv 2>/dev/null || true)"
if [[ "${FDAI_SKIP_TOOL_VERSION_CHECK:-0}" != "1" && "$_AZ_VERSION" =~ ^[0-9]+\.[0-9]+ \
   && "$(printf '%s\n%s\n' "$_MIN_AZ" "$_AZ_VERSION" | sort -V | head -n1)" != "$_MIN_AZ" ]]; then
  die "Azure CLI ${_AZ_VERSION} is older than the required minimum ${_MIN_AZ}. Upgrade it with 'az upgrade'."
fi

if [[ -z "$SUBSCRIPTION_ID" ]]; then
  die "No active Azure subscription found. Run 'az login' or pass --subscription <id>."
fi
az() {
  case "${1:-}" in
    ad|rest|extension|account|login|logout|version|config|configure|cloud)
      command az "$@"
      return $?
      ;;
  esac
  local _arg
  for _arg in "$@"; do
    case "$_arg" in
      --subscription|--subscription=*)
        command az "$@"
        return $?
        ;;
    esac
  done
  command az "$@" --subscription "$SUBSCRIPTION_ID"
}

resolve_active_principal_oid() {
  local tok payload oid
  tok="$(command az account get-access-token --subscription "$SUBSCRIPTION_ID" --resource https://management.azure.com --query accessToken -o tsv 2>/dev/null || true)"
  if [[ -n "$tok" && "$tok" == *.*.* ]]; then
    payload="$(printf '%s' "$tok" | cut -d. -f2 | tr '_-' '/+')"
    case $(( ${#payload} % 4 )) in
      2) payload="${payload}==" ;;
      3) payload="${payload}=" ;;
    esac
    oid="$(printf '%s' "$payload" | base64 -d 2>/dev/null | jq -r '.oid // empty' 2>/dev/null || true)"
    if [[ "$oid" =~ ^[0-9a-fA-F-]{36}$ ]]; then
      printf '%s\n' "$oid"
      return 0
    fi
  fi
  return 1
}

ACTIVE_AZ_USER="$(az account show --query user.name -o tsv 2>/dev/null || echo 'unknown')"
ACTIVE_AZ_USER_TYPE="$(az account show --query user.type -o tsv 2>/dev/null || echo 'unknown')"
DEPLOYER_IS_MANAGED_IDENTITY=0
if [[ "$ACTIVE_AZ_USER" == "userAssignedIdentity" || "$ACTIVE_AZ_USER" == "systemAssignedIdentity" || "$ACTIVE_AZ_USER_TYPE" == "servicePrincipal" ]]; then
  DEPLOYER_IS_MANAGED_IDENTITY=1
fi
DEPLOYER_PRINCIPAL_OID="$(resolve_active_principal_oid || true)"
log_info "Active Azure CLI identity: ${ACTIVE_AZ_USER} (type=${ACTIVE_AZ_USER_TYPE}, subscription=${SUBSCRIPTION_ID})"

if [[ "$AUTO_APPROVE" -ne 1 ]]; then
  printf 'Proceed with always-on Lifecycle Hub deployment into %s (%s)? [y/N]: ' "$RG" "$REGION"
  read -r REPLY
  [[ "${REPLY,,}" == "y" || "${REPLY,,}" == "yes" ]] || die "Deployment cancelled by operator."
fi

choose_hub_image

HUB_PROVIDERS=(Microsoft.App Microsoft.OperationalInsights Microsoft.ManagedIdentity Microsoft.KeyVault)
if [[ "$NETWORK_MODE" != "public" ]]; then
  HUB_PROVIDERS+=(Microsoft.Network)
fi
if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
  HUB_PROVIDERS+=(Microsoft.Storage)
else
  HUB_PROVIDERS+=(Microsoft.DBforPostgreSQL)
fi
if [[ -z "$HUB_IMAGE" && "$BUILD_FROM_SOURCE" -eq 1 ]]; then
  HUB_PROVIDERS+=(Microsoft.ContainerRegistry)
fi

_HUB_RG_EXISTED=0
_HUB_RG_HEALTHY=0
STAGE_DRIFT_REASON=""
_HUB_RG_JSON="$(az group show --name "$RG" -o json 2>/dev/null || true)"
if [[ -n "$_HUB_RG_JSON" ]]; then
  _HUB_RG_EXISTED=1
  if can_auto_skip_stage; then
    _HUB_RG_HEALTHY=1
    if ! az extension show --name containerapp >/dev/null 2>&1; then
      _HUB_RG_HEALTHY=0; STAGE_DRIFT_REASON="Azure CLI 'containerapp' extension not installed"
    fi
    if [[ "$_HUB_RG_HEALTHY" -eq 1 ]]; then
      _HUB_REG_RPS="$(az provider list --query "[?registrationState=='Registered'].namespace" -o tsv 2>/dev/null || true)"
      for p in "${HUB_PROVIDERS[@]}"; do
        if ! printf '%s\n' "$_HUB_REG_RPS" | grep -Fixq "$p"; then
          _HUB_RG_HEALTHY=0; STAGE_DRIFT_REASON="Resource Provider '${p}' not Registered"
          break
        fi
      done
    fi
    if [[ "$_HUB_RG_HEALTHY" -eq 1 ]]; then
      _HUB_RG_TAGS="$(printf '%s' "$_HUB_RG_JSON" | jq -c '.tags // {}' 2>/dev/null || echo '{}')"
      if ! resource_has_required_tags "$_HUB_RG_TAGS"; then
        _HUB_RG_HEALTHY=0
      fi
    fi
  fi
fi

# Private network gate: runs before the resource group or any billable resource is created.
if [[ "$NETWORK_MODE" != "public" ]]; then
  _net_existing=0 _net_internal=false
  _net_env="$(az containerapp env show -g "$RG" -n "$ENV_NAME" -o json 2>/dev/null || true)"
  if [[ -n "$_net_env" ]]; then
    _net_existing=1
    _net_internal="$(jq -r '.properties.vnetConfiguration.internal // false' <<<"$_net_env")"
  fi
  if [[ -n "$EGRESS_MODE" ]]; then
    _net_cur_cidr="$(az network vnet show -g "$RG" -n "$VNET_NAME" --query 'addressSpace.addressPrefixes[0]' -o tsv 2>/dev/null || true)"
    [[ -n "$_net_cur_cidr" && -n "$VNET_CIDR" && "$_net_cur_cidr" != "$VNET_CIDR" ]] && \
      die "Existing VNet '${VNET_NAME}' uses '${_net_cur_cidr}', which does not match --vnet-cidr '${VNET_CIDR}'."
    VNET_CIDR="${_net_cur_cidr:-${VNET_CIDR:-10.220.0.0/24}}"
    set_hub_vnet_subnets "$VNET_CIDR"
  fi
  fdai_net_gate "$_net_existing" "$_net_internal" "$VNET_CIDR" \
    "/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}/providers/Microsoft.Network/virtualNetworks/${VNET_NAME}" || exit $?
fi

# The last look before the first change. A finding that is certain stops here, not many minutes later.
hub_plan_check install || exit 1
[[ -n "$HUB_IMAGE" || "$BUILD_FROM_SOURCE" -eq 1 || "$PREPARE_NETWORK" == "1" ]] || \
  die "No container image for the Lifecycle Hub (${HUB_IMAGE_PROBLEM}). Pass a digest-pinned --hub-image <registry/fdai-lifecycle-hub@sha256:...>, or --build-from-source from a complete checkout."

if [[ "$_HUB_RG_HEALTHY" -eq 1 ]]; then
  log_info "[1/6] Skipping resource group '${RG}' (verified: RG, ${#HUB_PROVIDERS[@]} providers, CLI extension, and tags healthy)."
  emit_stage_skipped providers_rg
else
  if [[ "$_HUB_RG_EXISTED" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    log_info "[1/6] Stage providers_rg drift detected (${STAGE_DRIFT_REASON}); repairing..."
  fi
  emit_stage_start providers_rg
  if ! az extension show --name containerapp >/dev/null 2>&1; then
    log_info "[1/6] Installing Azure CLI 'containerapp' extension (non-interactive)..."
    az extension add --name containerapp --upgrade --only-show-errors >/dev/null 2>&1 || true
  fi
  MISSING_HUB_PROVIDERS=()
  for p in "${HUB_PROVIDERS[@]}"; do
    reg_state="$(az provider show -n "$p" --query registrationState -o tsv 2>/dev/null || true)"
    if [[ "$reg_state" != "Registered" ]]; then
      az provider register -n "$p" --wait >/dev/null 2>&1 || true
      reg_state="$(az provider show -n "$p" --query registrationState -o tsv 2>/dev/null || true)"
      if [[ "$reg_state" != "Registered" ]]; then
        MISSING_HUB_PROVIDERS+=("$p")
      fi
    fi
  done
  if [[ "${#MISSING_HUB_PROVIDERS[@]}" -gt 0 ]]; then
    echo "ERROR: Required Azure Resource Provider(s) are not registered (${MISSING_HUB_PROVIDERS[*]}). Current identity (${ACTIVE_AZ_USER:-unknown}) lacks subscription provider registration permission (Microsoft.Resources/subscriptions/providers/register/action)." >&2
    {
      echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_provider_admin) ---"
      echo "# Run as Azure Subscription Contributor or Owner (subscription scope), then click Verify & Resume in /setup:"
      echo "az account set --subscription \"${SUBSCRIPTION_ID}\""
      for mp in "${MISSING_HUB_PROVIDERS[@]}"; do
        echo "az provider register --namespace \"${mp}\" --subscription \"${SUBSCRIPTION_ID}\" --wait"
      done
      echo "--- FDAI_PRIVILEGED_HANDOFF_END ---"
    } >&2
    exit 1
  fi
  if [[ "$_HUB_RG_EXISTED" -eq 1 ]]; then
    log_info "[1/6] Resource group '${RG}' already exists; skipping az group create (RG-scoped Contributor compatible)."
    reconcile_resource_tags_best_effort "/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}"
    emit_stage_repaired providers_rg
  else
    _RG_FRESHLY_CREATED=1
    log_info "[1/6] Ensuring resource group '${RG}' in '${REGION}'..."
    set +e
    RG_CREATE_ERR="$(az group create --name "$RG" --location "$REGION" ${AZ_TAG_CLI_ARGS[@]+"${AZ_TAG_CLI_ARGS[@]}"} -o none 2>&1)"
    RG_CREATE_RC=$?
    set -e
    if [[ "$RG_CREATE_RC" -ne 0 ]]; then
      if echo "$RG_CREATE_ERR" | grep -qiE "AuthorizationFailed|resourcegroups/write"; then
        RG_TAGS_CLI_FRAG="$(format_az_tags_cli_fragment)"
        echo "ERROR: Current Azure identity (${ACTIVE_AZ_USER:-unknown}) lacks Microsoft.Resources/subscriptions/resourcegroups/write to create resource group '${RG}': ${RG_CREATE_ERR}" >&2
        {
          echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rg_admin) ---"
          echo "# Run as Azure Subscription Contributor or Owner (subscription scope), then click Verify & Resume in /setup:"
          echo "az account set --subscription \"${SUBSCRIPTION_ID}\""
          echo "az group create --name \"${RG}\" --location \"${REGION}\"${RG_TAGS_CLI_FRAG}"
          echo "# Also grant the installer account Contributor on the created RG if it is not already assigned:"
          if [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 && -n "${DEPLOYER_PRINCIPAL_OID:-}" ]]; then
            echo "az role assignment create --assignee-object-id \"${DEPLOYER_PRINCIPAL_OID}\" --assignee-principal-type ServicePrincipal --role \"Contributor\" --scope \"/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}\""
          elif [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 ]]; then
            echo "az role assignment create --assignee-object-id \"<MANAGED_IDENTITY_PRINCIPAL_OID>\" --assignee-principal-type ServicePrincipal --role \"Contributor\" --scope \"/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}\""
          else
            echo "az role assignment create --assignee \"${ACTIVE_AZ_USER:-<installer-upn>}\" --role \"Contributor\" --scope \"/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}\""
          fi
          echo "--- FDAI_PRIVILEGED_HANDOFF_END ---"
        } >&2
      else
        echo "ERROR: Failed to create resource group '${RG}': ${RG_CREATE_ERR}" >&2
      fi
      exit 1
    fi
    emit_stage_done providers_rg
  fi
fi

# Build the private network first so that every later resource starts with a working outbound path.
if [[ -n "$EGRESS_MODE" ]]; then
  _net_nsg="$(ensure_hub_subnet_nsg_id "$VNET_NAME")"
  fdai_net_prepare_spoke "$RG" "$VNET_NAME" "$REGION" "$VNET_CIDR" "$SUBNET_ACA" "$VNET_ACA_PREFIX" "$SUBNET_PE" "$VNET_PE_PREFIX" "$_net_nsg"
  if [[ "$PREPARE_NETWORK" == "1" ]]; then
    _net_image_hosts=()
    [[ "$BUILD_FROM_SOURCE" -eq 1 ]] || mapfile -t _net_image_hosts < <(fdai_hub_image_hosts "$HUB_IMAGE")
    fdai_net_probe "$RG" "$VNET_NAME" "$REGION" "$VNET_CIDR" aca "$RELEASE_HUB_URL" "${_net_image_hosts[@]}" || exit $?
    log_info "NETWORK READY (${VNET_NAME}); no workload was created. Rerun without --prepare-network to deploy."
    exit 0
  fi
fi

# Dedicated User-Assigned Managed Identity for Zero-Trust ACR pull and Azure Files OAuth
UAMI_HUB_ID="$(az identity show -g "$RG" -n "$UAMI_HUB_NAME" --query id -o tsv 2>/dev/null || true)"
if [[ -z "$UAMI_HUB_ID" ]]; then
  az_tag_args_for_component "lifecycle-hub"
  UAMI_HUB_ID="$(az identity create -g "$RG" -n "$UAMI_HUB_NAME" -l "$REGION" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" --query id -o tsv)"
else
  reconcile_resource_tags_best_effort "$UAMI_HUB_ID" "lifecycle-hub"
fi
UAMI_HUB_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_HUB_NAME" --query principalId -o tsv)"
UAMI_HUB_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_HUB_NAME" --query clientId -o tsv)"

if [[ -z "$HUB_IMAGE" ]]; then
  resolve_hub_image_tag
  log_info "Lifecycle Hub image tag: ${IMAGE_TAG} (reusable_without_rebuild=${HUB_TAG_REUSABLE})"
elif [[ "$HUB_IMAGE" != *@sha256:* ]]; then
  log_warn "--hub-image '${HUB_IMAGE}' is not digest-pinned; prefer <registry>/fdai-lifecycle-hub@sha256:<digest> for reproducible deploys."
fi

HUB_ACR_SKU="Basic"
if [[ "$NETWORK_MODE" != "public" || "$DEPLOYMENT_MODE" == "production" ]]; then
  HUB_ACR_SKU="Premium"
fi

HUB_ACR_USED=0
ACR_ID=""
REGISTRY_ARGS=()
RESOLVED_IMAGE="$HUB_IMAGE"
_HUB_ACR_SKIP_READY=0
_HUB_ACR_EXISTED=0
_HUB_ACR_HEALTHY=0
STAGE_DRIFT_REASON=""
if [[ -n "$RESOLVED_IMAGE" ]]; then
  _HUB_ACR_HEALTHY=1
elif [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  _HUB_ACR_JSON="$(az acr show -g "$RG" -n "$ACR_NAME" -o json 2>/dev/null || true)"
  if [[ -n "$_HUB_ACR_JSON" ]]; then
    _HUB_ACR_EXISTED=1
    _HUB_ACR_PROV="$(printf '%s' "$_HUB_ACR_JSON" | jq -r '.provisioningState // empty')"
    _HUB_ACR_SKU_CUR="$(printf '%s' "$_HUB_ACR_JSON" | jq -r '.sku.name // empty')"
    _HUB_ACR_ADMIN_CUR="$(printf '%s' "$_HUB_ACR_JSON" | jq -r '.adminUserEnabled // false')"
    _HUB_ACR_ID_CUR="$(printf '%s' "$_HUB_ACR_JSON" | jq -r '.id // empty')"
    if [[ "$_HUB_ACR_PROV" == "Failed" ]]; then
      STAGE_DRIFT_REASON="ACR '${ACR_NAME}' is in Failed provisioningState"
    else
      temporarily_allow_acr_public_for_ops
      # Skip the rebuild only for a clean git-SHA tag matching HEAD (never for mutable tags).
      if [[ "$HUB_TAG_REUSABLE" -eq 1 ]] && acr_has_tag "fdai-lifecycle-hub" "$IMAGE_TAG"; then
        _HUB_ACR_SKIP_READY=1
      fi
      if [[ "$_HUB_ACR_SKIP_READY" -eq 1 ]] && can_auto_skip_stage; then
        _HUB_ACR_HEALTHY=1
        if [[ "$HUB_ACR_SKU" == "Premium" && "$_HUB_ACR_SKU_CUR" != "Premium" ]]; then
          _HUB_ACR_HEALTHY=0; STAGE_DRIFT_REASON="ACR SKU is '${_HUB_ACR_SKU_CUR:-Basic}', expected 'Premium'"
        elif [[ "${_HUB_ACR_ADMIN_CUR,,}" == "true" ]]; then
          _HUB_ACR_HEALTHY=0; STAGE_DRIFT_REASON="ACR adminUserEnabled is true"
        elif ! az role assignment list --assignee "$UAMI_HUB_PRINCIPAL" --role "AcrPull" --scope "$_HUB_ACR_ID_CUR" --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; then
          _HUB_ACR_HEALTHY=0; STAGE_DRIFT_REASON="missing AcrPull RBAC for ${UAMI_HUB_NAME} on ACR '${ACR_NAME}'"
        fi
      fi
    fi
  fi
fi

if can_auto_skip_stage && [[ "$_HUB_ACR_HEALTHY" -eq 1 ]]; then
  log_info "[2/6] Skipping Lifecycle Hub image build (verified: image, ACR SKU/security, and AcrPull RBAC healthy)."
  if [[ -z "$RESOLVED_IMAGE" ]]; then
    ACR_ID="$(az acr show -g "$RG" -n "$ACR_NAME" --query id -o tsv)"
    ACR_LOGIN="$(az acr show -g "$RG" -n "$ACR_NAME" --query loginServer -o tsv)"
    HUB_ACR_USED=1
    RESOLVED_IMAGE="$(resolve_hub_image_digest_ref "$ACR_LOGIN" "fdai-lifecycle-hub" "$IMAGE_TAG")" || \
      die "Could not resolve the sha256 digest of ${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG}; refusing tag-based deploy."
    log_info "Deploying Lifecycle Hub by digest: ${RESOLVED_IMAGE}"
    REGISTRY_ARGS=(--registry-server "$ACR_LOGIN" --registry-identity "$UAMI_HUB_ID")
  fi
  if [[ "$NETWORK_MODE" == "public" ]]; then
    restore_acr_private_if_temporarily_opened
  fi
  emit_stage_skipped acr_images
else
  if [[ "$_HUB_ACR_EXISTED" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    log_info "[2/6] Stage acr_images drift detected (${STAGE_DRIFT_REASON}); repairing..."
  fi
  emit_stage_start acr_images
  log_info "[2/6] Resolving Lifecycle Hub container image..."
  if [[ -z "$RESOLVED_IMAGE" ]]; then
    if [[ "$BUILD_FROM_SOURCE" -eq 1 && -f "${ROOT}/deploy_rs/Dockerfile.hubs.rust" ]]; then
      log_info "Ensuring ACR '${ACR_NAME}' in '${RG}' (sku=${HUB_ACR_SKU}, admin-enabled=false)..."
      if [[ "${_HUB_ACR_PROV:-}" == "Failed" ]]; then
        log_info "Repair: deleting ACR '${ACR_NAME}' stuck in Failed provisioningState..."
        az acr delete -g "$RG" -n "$ACR_NAME" --yes -o none 2>/dev/null || true
        for _ in $(seq 1 20); do
          az acr show -g "$RG" -n "$ACR_NAME" >/dev/null 2>&1 || break
          sleep 3
        done
      fi
      if ! az acr show -g "$RG" -n "$ACR_NAME" >/dev/null 2>&1; then
        az_tag_args_for_component "acr"
        if [[ "$NETWORK_MODE" != "public" ]]; then
          az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku "$HUB_ACR_SKU" --admin-enabled false \
            --public-network-enabled false --allow-trusted-services true "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
        else
          az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku "$HUB_ACR_SKU" --admin-enabled false "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
        fi
      else
        if [[ "$HUB_ACR_SKU" == "Premium" ]]; then
          EXISTING_HUB_ACR_SKU="$(az acr show -g "$RG" -n "$ACR_NAME" --query sku.name -o tsv 2>/dev/null || true)"
          if [[ "$EXISTING_HUB_ACR_SKU" != "Premium" ]]; then
            log_info "Upgrading ACR '${ACR_NAME}' from ${EXISTING_HUB_ACR_SKU:-Basic} to Premium for Private Endpoint / production hardening..."
            az acr update -g "$RG" -n "$ACR_NAME" --sku Premium -o none
          fi
        fi
        az acr update -g "$RG" -n "$ACR_NAME" --admin-enabled false -o none 2>/dev/null || true
      fi
      temporarily_allow_acr_public_for_ops
      if [[ "$HUB_ACR_SKU" == "Premium" ]]; then
        az acr config retention update -r "$ACR_NAME" --days 30 --status enabled --type UntaggedManifests -o none 2>/dev/null || true
      fi
      ACR_ID="$(az acr show -g "$RG" -n "$ACR_NAME" --query id -o tsv)"
      ACR_LOGIN="$(az acr show -g "$RG" -n "$ACR_NAME" --query loginServer -o tsv)"
      HUB_ACR_USED=1
      ensure_hub_role_assignment_with_readback "$UAMI_HUB_PRINCIPAL" "AcrPull" "$ACR_ID" "$UAMI_HUB_NAME"
      if [[ "$_HUB_ACR_SKIP_READY" -eq 1 ]]; then
        log_info "Reusing existing image ${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG} in ACR '${ACR_NAME}' (idempotent rerun)."
      else
        HUB_BUILD_SHA="${FDAI_BUILD_SHA:-$(git -C "$ROOT" rev-parse --short=8 HEAD 2>/dev/null || true)}"
        HUB_BUILD_VERSION="${FDAI_HUB_BUILD_VERSION:-$("$ROOT/scripts/build/hub-version.sh" 2>/dev/null || true)}"
        HUB_BUILD_TIME="${FDAI_BUILD_TIME:-$(date -u +%Y-%m-%dT%H:%M:%SZ)}"
        HUB_BASE_BUILD_ARGS=()
        if az acr repository show-tags -n "$ACR_NAME" --repository "docker-hub/library/node" --query "[?@=='22-bookworm-slim']" -o tsv 2>/dev/null | grep -q '^22-bookworm-slim$'; then
          HUB_BASE_BUILD_ARGS+=(--build-arg "NODE_BASE_IMAGE=${ACR_LOGIN}/docker-hub/library/node:22-bookworm-slim")
        fi
        if az acr repository show-tags -n "$ACR_NAME" --repository "docker-hub/library/rust" --query "[?@=='1-slim-bookworm']" -o tsv 2>/dev/null | grep -q '^1-slim-bookworm$'; then
          HUB_BASE_BUILD_ARGS+=(--build-arg "RUST_BASE_IMAGE=${ACR_LOGIN}/docker-hub/library/rust:1-slim-bookworm")
        fi
        log_info "Building lifecycle-hub image in ACR '${ACR_NAME}' (target: lifecycle-hub, sha: ${HUB_BUILD_SHA:-none})..."
        az acr build \
          -r "$ACR_NAME" \
          -g "$RG" \
          -f "${ROOT}/deploy_rs/Dockerfile.hubs.rust" \
          --target lifecycle-hub \
          "${HUB_BASE_BUILD_ARGS[@]}" \
          --build-arg "FDAI_HUB_BUILD_VERSION=${HUB_BUILD_VERSION}" \
          --build-arg "FDAI_BUILD_SHA=${HUB_BUILD_SHA}" \
          --build-arg "FDAI_BUILD_TIME=${HUB_BUILD_TIME}" \
          -t "fdai-lifecycle-hub:${IMAGE_TAG}" \
          "$ROOT"
      fi
      if RESOLVED_IMAGE="$(resolve_hub_image_digest_ref "$ACR_LOGIN" "fdai-lifecycle-hub" "$IMAGE_TAG")"; then
        log_info "Deploying Lifecycle Hub by digest: ${RESOLVED_IMAGE}"
      elif [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" == "1" ]]; then
        # Strict private-only ACR: the data plane cannot be queried from this workstation.
        # The tag is an immutable git SHA (never `latest`), so fall back to it with a warning.
        RESOLVED_IMAGE="${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG}"
        log_warn "ACR data plane unreachable; deploying immutable tag ${RESOLVED_IMAGE} (digest readback unavailable)."
      else
        die "Could not resolve the sha256 digest of ${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG}; refusing tag-based deploy."
      fi
      REGISTRY_ARGS=(--registry-server "$ACR_LOGIN" --registry-identity "$UAMI_HUB_ID")
      if [[ "$NETWORK_MODE" == "public" ]]; then
        restore_acr_private_if_temporarily_opened
      fi
    else
      die "No --hub-image specified. Pass a digest-pinned --hub-image <registry/fdai-lifecycle-hub@sha256:...> (or pass --build-from-source explicitly from a local checkout; silent source build fallback is prohibited)."
    fi
  fi
  if [[ "$_HUB_ACR_EXISTED" -eq 1 ]]; then
    emit_stage_repaired acr_images
  else
    emit_stage_done acr_images
  fi
fi

_HUB_INFRA_EXISTED=0
_HUB_INFRA_HEALTHY=0
STAGE_DRIFT_REASON=""
_HUB_ENV_JSON=""
if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  _HUB_ENV_JSON="$(az containerapp env show -g "$RG" -n "$ENV_NAME" -o json 2>/dev/null || true)"
fi
if [[ -n "$_HUB_ENV_JSON" ]]; then
  _HUB_INFRA_EXISTED=1
  _HUB_ENV_PROV="$(printf '%s' "$_HUB_ENV_JSON" | jq -r '.properties.provisioningState // empty')"
  _HUB_ENV_LOC="$(printf '%s' "$_HUB_ENV_JSON" | jq -r '.location // empty')"
  _HUB_ENV_INT="$(printf '%s' "$_HUB_ENV_JSON" | jq -r '.properties.vnetConfiguration.internal // false')"
  _HUB_ENV_SUBNET="$(printf '%s' "$_HUB_ENV_JSON" | jq -r '.properties.vnetConfiguration.infrastructureSubnetId // empty')"
  if [[ "$_HUB_ENV_PROV" == "Failed" ]]; then
    _HUB_ENV_APPS="$(az containerapp list -g "$RG" --query "[?properties.managedEnvironmentId && ends_with(properties.managedEnvironmentId, '/managedEnvironments/${ENV_NAME}')] | length(@)" -o tsv 2>/dev/null || echo 1)"
    if [[ "${_HUB_ENV_APPS:-1}" == "0" ]]; then
      log_info "Repair: ACA environment '${ENV_NAME}' is Failed with 0 apps; deleting empty broken environment..."
      az containerapp env delete -g "$RG" -n "$ENV_NAME" --yes -o none 2>/dev/null || true
      for _ in $(seq 1 30); do
        az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1 || break
        sleep 5
      done
      _HUB_ENV_JSON=""
      STAGE_DRIFT_REASON="deleted Failed empty ACA environment '${ENV_NAME}'"
    else
      fail_immutable_drift "ACA Environment '${ENV_NAME}'" "is in Failed state with ${_HUB_ENV_APPS} app(s); inspect/delete manually"
    fi
  else
    if [[ -n "$_HUB_ENV_LOC" && "$(normalize_azure_region "$_HUB_ENV_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
      fail_immutable_drift "ACA Environment '${ENV_NAME}'" "exists in region '${_HUB_ENV_LOC}', expected '${REGION}'"
    fi
    if [[ "$NETWORK_INTERNAL" == "1" && "${_HUB_ENV_INT,,}" != "true" ]]; then
      fail_immutable_drift "ACA Environment '${ENV_NAME}'" "is public (internal=false) and cannot be converted to --network-mode ${NETWORK_MODE} in place"
    fi
    if [[ "$NETWORK_INTERNAL" != "1" && "${_HUB_ENV_INT,,}" == "true" ]]; then
      fail_immutable_drift "ACA Environment '${ENV_NAME}'" "is internal-only (internal=true) and cannot be converted to --network-mode ${NETWORK_MODE} in place"
    fi
    if [[ "$NETWORK_MODE" != "public" && -z "$_HUB_ENV_SUBNET" ]]; then
      fail_immutable_drift "ACA Environment '${ENV_NAME}'" "was created without VNet integration and cannot be attached to a VNet in place"
    fi
  fi
fi

if [[ -n "$_HUB_ENV_JSON" ]] && can_auto_skip_stage; then
  _HUB_INFRA_HEALTHY=1
  if [[ "$_HUB_ENV_PROV" != "Succeeded" ]]; then
    _HUB_INFRA_HEALTHY=0; STAGE_DRIFT_REASON="ACA environment '${ENV_NAME}' provisioningState='${_HUB_ENV_PROV:-unknown}'"
  elif ! az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" >/dev/null 2>&1; then
    _HUB_INFRA_HEALTHY=0; STAGE_DRIFT_REASON="Log Analytics workspace '${LAW_NAME}' missing"
  fi
  if [[ "$_HUB_INFRA_HEALTHY" -eq 1 && "$NETWORK_MODE" != "public" ]]; then
    if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
      _HUB_INFRA_HEALTHY=0; STAGE_DRIFT_REASON="PE subnet '${SUBNET_PE}' missing in VNet '${VNET_NAME}'"
    elif [[ "$HUB_ACR_USED" -eq 1 && -n "$ACR_ID" ]]; then
      if ! verify_private_endpoint_and_dns "privatelink.azurecr.io" "registry" "$ACR_ID" "pep-${ACR_NAME}-acr" \
        || [[ "$(az acr show -g "$RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv 2>/dev/null || echo Enabled)" != "Disabled" ]]; then
        _HUB_INFRA_HEALTHY=0
      fi
    fi
  fi
  if [[ "$_HUB_INFRA_HEALTHY" -eq 1 && "$NETWORK_INTERNAL" == "1" ]]; then
    _h_dom="$(printf '%s' "$_HUB_ENV_JSON" | jq -r '.properties.defaultDomain // empty')"
    _h_sip="$(printf '%s' "$_HUB_ENV_JSON" | jq -r '.properties.staticIp // empty')"
    _h_drg="$RG"; [[ "$PRIVATE_DNS_MODE" == "existing" ]] && _h_drg="$PRIVATE_DNS_RG"
    if [[ -n "$_h_dom" && -n "$_h_sip" ]]; then
      if ! az network private-dns record-set a show -g "$_h_drg" -z "$_h_dom" -n "*" --query 'aRecords[].ipv4Address' -o tsv 2>/dev/null | grep -Fxq "$_h_sip"; then
        _HUB_INFRA_HEALTHY=0; STAGE_DRIFT_REASON="Hub ACA internal Private DNS record mismatch for '${_h_dom}'"
      fi
    fi
  fi
fi

if [[ "$_HUB_INFRA_HEALTHY" -eq 1 ]]; then
  log_info "[3/6] Skipping Log Analytics & ACA Environment '${ENV_NAME}' (verified: LAW, ACA Env, VNet/PE/DNS healthy)."
  restore_acr_private_if_temporarily_opened
  emit_stage_skipped runtime_infra
else
  if [[ "$_HUB_INFRA_EXISTED" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    log_info "[3/6] Stage runtime_infra drift detected (${STAGE_DRIFT_REASON}); repairing..."
  fi
  emit_stage_start runtime_infra
  log_info "[3/6] Ensuring Log Analytics workspace '${LAW_NAME}' (retention=${LAW_RETENTION_DAYS}d, quota=${LAW_DAILY_QUOTA_GB}GB/day) and Container Apps environment '${ENV_NAME}'..."
  if ! az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" >/dev/null 2>&1; then
    az_tag_args_for_component "observability"
    LAW_CREATE_NET_ARGS=()
    if [[ "${PRIVATE_LAW_ACCESS:-0}" == "1" ]]; then
      LAW_CREATE_NET_ARGS=(--ingestion-access Disabled --query-access Disabled)
    fi
    az monitor log-analytics workspace create -g "$RG" -n "$LAW_NAME" -l "$REGION" \
      --retention-time "$LAW_RETENTION_DAYS" --quota "$LAW_DAILY_QUOTA_GB" \
      "${LAW_CREATE_NET_ARGS[@]}" \
      "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
  fi
  LAW_CUSTOMER_ID="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query customerId -o tsv)"
  LAW_SHARED_KEY=""
  _hub_law_key_err=""
  set +e
  LAW_SHARED_KEY="$(az monitor log-analytics workspace get-shared-keys -g "$RG" -n "$LAW_NAME" --query primarySharedKey -o tsv 2>&1)"
  _hub_law_key_rc=$?
  set -e
  HUB_ENV_LOG_ARGS=()
  if [[ "$_hub_law_key_rc" -eq 0 && -n "$LAW_SHARED_KEY" ]]; then
    HUB_ENV_LOG_ARGS=(--logs-workspace-id "$LAW_CUSTOMER_ID" --logs-workspace-key "$LAW_SHARED_KEY")
  else
    _hub_law_key_err="$LAW_SHARED_KEY"
    LAW_SHARED_KEY=""
    log_info "WARN: Log Analytics shared key retrieval failed (likely disableLocalAuth=true policy: ${_hub_law_key_err%%$'\n'*}); creating ACA environment with --logs-destination none."
    HUB_ENV_LOG_ARGS=(--logs-destination none)
  fi

  SUBNET_ACA_ID=""
  if [[ "$NETWORK_MODE" != "public" ]]; then
    VNET_CIDR="${VNET_CIDR:-10.220.0.0/24}"
    set_hub_vnet_subnets "$VNET_CIDR"
    HUB_NSG_ID="$(ensure_hub_subnet_nsg_id "$VNET_NAME" || true)"
    HUB_NSG_ARGS=()
    [[ -n "$HUB_NSG_ID" ]] && HUB_NSG_ARGS=(--nsg "$HUB_NSG_ID")
    if ! az network vnet show -g "$RG" -n "$VNET_NAME" >/dev/null 2>&1; then
      az_tag_args_for_component "network"
      az network vnet create -g "$RG" -n "$VNET_NAME" -l "$REGION" \
        --address-prefixes "$VNET_CIDR" \
        --subnet-name "$SUBNET_ACA" --subnet-prefixes "$VNET_ACA_PREFIX" \
        "${HUB_NSG_ARGS[@]}" \
        "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
      az network vnet subnet update -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" \
        --delegations Microsoft.App/environments -o none
    else
      if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" >/dev/null 2>&1; then
        az network vnet subnet create -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" \
          --address-prefixes "$VNET_ACA_PREFIX" --delegations Microsoft.App/environments \
          "${HUB_NSG_ARGS[@]}" -o none
      else
        _cur_hub_del="$(az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" --query 'delegations[].serviceName' -o tsv 2>/dev/null || true)"
        if ! grep -Fq "Microsoft.App/environments" <<<"$_cur_hub_del"; then
          az network vnet subnet update -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" \
            --delegations Microsoft.App/environments -o none
        fi
      fi
    fi
    if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
      az network vnet subnet create -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" \
        --address-prefixes "$VNET_PE_PREFIX" --private-endpoint-network-policies Disabled \
        "${HUB_NSG_ARGS[@]}" -o none
    fi
    SUBNET_ACA_ID="$(az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" --query id -o tsv)"
    if [[ "$HUB_ACR_USED" -eq 1 && -n "$ACR_ID" ]]; then
      log_info "Binding ACR Private Endpoint for '${ACR_NAME}' and disabling public network access..."
      ensure_private_endpoint_and_dns \
        "privatelink.azurecr.io" "registry" "$ACR_ID" \
        "pep-${ACR_NAME}-acr" "psc-${ACR_NAME}-acr" "link-${VNET_NAME}-acr"
      az acr update -g "$RG" -n "$ACR_NAME" --public-network-enabled false --allow-trusted-services true -o none
      RESTORE_ACR_PRIVATE_ON_EXIT=0
    fi
  fi

  if ! az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1; then
    az_tag_args_for_component "aca-env"
    ENV_NET_ARGS=()
    if [[ -n "$SUBNET_ACA_ID" ]]; then
      ENV_NET_ARGS=(--enable-workload-profiles --infrastructure-subnet-resource-id "$SUBNET_ACA_ID")
      [[ "$NETWORK_INTERNAL" == "1" ]] && ENV_NET_ARGS+=(--internal-only true)
    fi
    az containerapp env create \
      -g "$RG" -n "$ENV_NAME" -l "$REGION" \
      "${HUB_ENV_LOG_ARGS[@]}" \
      "${ENV_NET_ARGS[@]}" \
      "${AZ_COMP_TAG_CLI_ARGS[@]}" \
      -o none
  elif [[ "$NETWORK_INTERNAL" == "1" ]]; then
    EXISTING_HUB_ENV_INTERNAL="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query 'properties.vnetConfiguration.internal' -o tsv 2>/dev/null || echo false)"
    if [[ "${EXISTING_HUB_ENV_INTERNAL,,}" != "true" ]]; then
      die "Existing ACA environment '${ENV_NAME}' is public (internal=false) and cannot be converted to --network-mode ${NETWORK_MODE} in place."
    fi
  fi
  if [[ "$NETWORK_INTERNAL" == "1" ]]; then
    HUB_ENV_DEFAULT_DOMAIN="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.defaultDomain -o tsv 2>/dev/null || true)"
    HUB_ENV_STATIC_IP="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.staticIp -o tsv 2>/dev/null || true)"
    if [[ -n "$HUB_ENV_DEFAULT_DOMAIN" && -n "$HUB_ENV_STATIC_IP" ]]; then
      HUB_ACA_DNS_RG="$RG"
      [[ "$PRIVATE_DNS_MODE" == "existing" ]] && HUB_ACA_DNS_RG="$PRIVATE_DNS_RG"
      HUB_VNET_ID="$(az network vnet show -g "$RG" -n "$VNET_NAME" --query id -o tsv)"
      HUB_ACA_LINK_NAME="link-${VNET_NAME}-aca"
      if ! az network private-dns zone show -g "$HUB_ACA_DNS_RG" -n "$HUB_ENV_DEFAULT_DOMAIN" >/dev/null 2>&1; then
        az_tag_args_for_component "private-dns"
        if ! az network private-dns zone create -g "$HUB_ACA_DNS_RG" -n "$HUB_ENV_DEFAULT_DOMAIN" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none 2>/dev/null; then
          _hub_dns_tags_frag="$(format_az_tags_cli_fragment)"
          {
            echo "ERROR: failed to create ACA internal Private DNS Zone '${HUB_ENV_DEFAULT_DOMAIN}' in RG '${HUB_ACA_DNS_RG}'."
            echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---"
            echo "az network private-dns zone create -g \"${HUB_ACA_DNS_RG}\" -n \"${HUB_ENV_DEFAULT_DOMAIN}\"${_hub_dns_tags_frag}"
            echo "az network private-dns link vnet create -g \"${HUB_ACA_DNS_RG}\" -z \"${HUB_ENV_DEFAULT_DOMAIN}\" -n \"${HUB_ACA_LINK_NAME}\" --virtual-network \"${HUB_VNET_ID}\" --registration-enabled false${_hub_dns_tags_frag}"
            echo "az network private-dns record-set a add-record -g \"${HUB_ACA_DNS_RG}\" -z \"${HUB_ENV_DEFAULT_DOMAIN}\" -n \"*\" -a \"${HUB_ENV_STATIC_IP}\""
            echo "az network private-dns record-set a add-record -g \"${HUB_ACA_DNS_RG}\" -z \"${HUB_ENV_DEFAULT_DOMAIN}\" -n \"@\" -a \"${HUB_ENV_STATIC_IP}\""
            echo "--- FDAI_PRIVILEGED_HANDOFF_END (azure_dns_admin) ---"
          } >&2
          exit 1
        fi
      fi
      if [[ "$PRIVATE_DNS_MODE" == "existing" && "${SKIP_DNS_VNET_LINK:-0}" == "1" ]]; then
        log_info "Skipping Hub ACA Private DNS VNet link (--skip-dns-vnet-link enabled)."
      else
        HUB_EXISTING_LINK="$(az network private-dns link vnet list -g "$HUB_ACA_DNS_RG" -z "$HUB_ENV_DEFAULT_DOMAIN" --query "[].virtualNetwork.id" -o tsv 2>/dev/null | grep -Fxi "$HUB_VNET_ID" | head -n 1 || true)"
        if [[ -z "$HUB_EXISTING_LINK" ]]; then
          if az network private-dns link vnet show -g "$HUB_ACA_DNS_RG" -z "$HUB_ENV_DEFAULT_DOMAIN" -n "$HUB_ACA_LINK_NAME" >/dev/null 2>&1; then
            HUB_ACA_LINK_NAME="${HUB_ACA_LINK_NAME:0:71}-${SUB_HASH}"
          fi
          az_tag_args_for_component "private-dns"
          az network private-dns link vnet create -g "$HUB_ACA_DNS_RG" -z "$HUB_ENV_DEFAULT_DOMAIN" \
            -n "$HUB_ACA_LINK_NAME" --virtual-network "$HUB_VNET_ID" --registration-enabled false "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
        fi
      fi
      for _hrec in "*" "@"; do
        _h_ips="$(az network private-dns record-set a show -g "$HUB_ACA_DNS_RG" -z "$HUB_ENV_DEFAULT_DOMAIN" -n "$_hrec" --query 'aRecords[].ipv4Address' -o tsv 2>/dev/null || true)"
        _h_has=0
        while IFS= read -r _hip; do
          [[ -z "$_hip" ]] && continue
          if [[ "$_hip" == "$HUB_ENV_STATIC_IP" ]]; then
            _h_has=1
          else
            az network private-dns record-set a remove-record -g "$HUB_ACA_DNS_RG" -z "$HUB_ENV_DEFAULT_DOMAIN" -n "$_hrec" -a "$_hip" --keep-empty-record-set -o none
          fi
        done <<<"$_h_ips"
        if [[ "$_h_has" -eq 0 ]]; then
          az network private-dns record-set a add-record -g "$HUB_ACA_DNS_RG" -z "$HUB_ENV_DEFAULT_DOMAIN" -n "$_hrec" -a "$HUB_ENV_STATIC_IP" -o none
        fi
      done
      [[ "$PRIVATE_DNS_MODE" == "existing" ]] || fdai_net_link_zone_to_hub "$HUB_ACA_DNS_RG" "$HUB_ENV_DEFAULT_DOMAIN"
      log_info "Bound Hub ACA internal Private DNS (${HUB_ENV_DEFAULT_DOMAIN} -> ${HUB_ENV_STATIC_IP} in RG ${HUB_ACA_DNS_RG})."
    fi
  fi
  if [[ "$_HUB_INFRA_EXISTED" -eq 1 ]]; then
    emit_stage_repaired runtime_infra
  else
    emit_stage_done runtime_infra
  fi
fi

APP_SECRETS=()
APP_ENV_VARS=(
  "FDAI_EXECUTION_VENUE=deployed"
  "AZURE_CLIENT_ID=${UAMI_HUB_CLIENT_ID}"
  "FDAI_LIFECYCLE_HUB_HOST=0.0.0.0"
  "FDAI_LIFECYCLE_HUB_PORT=8080"
  "FDAI_LIFECYCLE_HUB_STATIC_DIR=/app/ui"
  "FDAI_LIFECYCLE_HUB_STATE_PATH=/state/lifecycle-hub-state.json"
  "FDAI_LIFECYCLE_HUB_KEY_FILE=/state/lifecycle-hub-ed25519.pkcs8"
  "FDAI_RELEASE_HUB_ENDPOINT=${RELEASE_HUB_URL}"
)
# Outside the skippable stage, so rerunning the script also adds it to an existing Hub.
HUB_APPI_CONN_STR=""
ensure_hub_app_insights
if [[ -n "$HUB_APPI_CONN_STR" ]]; then
  APP_ENV_VARS+=("APPLICATIONINSIGHTS_CONNECTION_STRING=${HUB_APPI_CONN_STR}")
fi
MAX_REPLICAS="1"
MOUNT_AZURE_FILES=0

_HUB_DB_SKIP_READY=0
_HUB_DB_EXISTED=0
STAGE_DRIFT_REASON=""
if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
    _HSA_JSON="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" -o json 2>/dev/null || true)"
    if [[ -n "$_HSA_JSON" ]]; then
      _HUB_DB_EXISTED=1
      _HSA_PROV="$(printf '%s' "$_HSA_JSON" | jq -r '.provisioningState // empty')"
      _HSA_LOC="$(printf '%s' "$_HSA_JSON" | jq -r '.location // empty')"
      _HSA_ID="$(printf '%s' "$_HSA_JSON" | jq -r '.id // empty')"
      _HSA_PUB="$(printf '%s' "$_HSA_JSON" | jq -r '.publicNetworkAccess // empty')"
      if [[ "$_HSA_PROV" == "Failed" ]]; then
        fail_immutable_drift "Storage Account '${STORAGE_ACCOUNT}'" "is in Failed provisioningState; refusing automatic deletion to protect Hub state"
      fi
      if [[ -n "$_HSA_LOC" && "$(normalize_azure_region "$_HSA_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
        fail_immutable_drift "Storage Account '${STORAGE_ACCOUNT}'" "exists in region '${_HSA_LOC}', expected '${REGION}'"
      fi
      if can_auto_skip_stage && [[ "$_HSA_PROV" == "Succeeded" ]]; then
        _HDB_OK=1
        if ! az storage share-rm show -g "$RG" --storage-account "$STORAGE_ACCOUNT" -n "$STORAGE_SHARE" >/dev/null 2>&1; then
          _HDB_OK=0; STAGE_DRIFT_REASON="Azure Files share '${STORAGE_SHARE}' missing"
        elif ! az containerapp env storage show -g "$RG" -n "$ENV_NAME" --storage-name hubstate >/dev/null 2>&1; then
          _HDB_OK=0; STAGE_DRIFT_REASON="ACA environment storage 'hubstate' missing"
        elif [[ "$(az storage account file-service-properties show -g "$RG" --account-name "$STORAGE_ACCOUNT" --query shareDeleteRetentionPolicy.enabled -o tsv 2>/dev/null || echo false)" != "true" ]]; then
          _HDB_OK=0; STAGE_DRIFT_REASON="Azure Files share soft delete disabled on '${STORAGE_ACCOUNT}'"
        elif [[ "$NETWORK_MODE" != "public" ]]; then
          if ! verify_private_endpoint_and_dns "privatelink.file.core.windows.net" "file" "$_HSA_ID" "pep-${STORAGE_ACCOUNT}-file"; then
            _HDB_OK=0
          elif [[ "${_HSA_PUB,,}" != "disabled" ]]; then
            _HDB_OK=0; STAGE_DRIFT_REASON="Storage Account '${STORAGE_ACCOUNT}' publicNetworkAccess is '${_HSA_PUB}' (expected Disabled)"
          fi
        fi
        [[ "$_HDB_OK" -eq 1 ]] && _HUB_DB_SKIP_READY=1
      fi
    fi
  else
    _HPG_JSON="$(az postgres flexible-server show -g "$RG" -n "$PG_SERVER" -o json 2>/dev/null || true)"
    if [[ -n "$_HPG_JSON" ]]; then
      _HUB_DB_EXISTED=1
      _HPG_STATE="$(printf '%s' "$_HPG_JSON" | jq -r '.state // empty')"
      _HPG_LOC="$(printf '%s' "$_HPG_JSON" | jq -r '.location // empty')"
      _HPG_ID="$(printf '%s' "$_HPG_JSON" | jq -r '.id // empty')"
      if [[ "$_HPG_STATE" == "Failed" || "$_HPG_STATE" == "Dropping" ]]; then
        fail_immutable_drift "PostgreSQL Flexible Server '${PG_SERVER}'" "is in '${_HPG_STATE}' state; refusing automatic deletion to protect Hub data"
      fi
      if [[ -n "$_HPG_LOC" && "$(normalize_azure_region "$_HPG_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
        fail_immutable_drift "PostgreSQL Flexible Server '${PG_SERVER}'" "exists in region '${_HPG_LOC}', expected '${REGION}'"
      fi
      if can_auto_skip_stage && [[ "$_HPG_STATE" == "Ready" ]]; then
        _HDB_OK=1
        if ! az postgres flexible-server db show -g "$RG" -s "$PG_SERVER" -n "$PG_DB" >/dev/null 2>&1; then
          _HDB_OK=0; STAGE_DRIFT_REASON="database '${PG_DB}' missing on '${PG_SERVER}'"
        elif [[ "$NETWORK_MODE" != "public" ]] && ! verify_private_endpoint_and_dns "privatelink.postgres.database.azure.com" "postgresqlServer" "$_HPG_ID" "pep-${PG_SERVER}-pg"; then
          _HDB_OK=0
        fi
        if [[ "$_HDB_OK" -eq 1 ]]; then
          EXISTING_HUB_DSN=""
          if EXISTING_HUB_DSN="$(read_hub_dsn_secret)"; then
            _HUB_DB_SKIP_READY=1
          else
            EXISTING_HUB_DSN=""
            STAGE_DRIFT_REASON="retained Hub DB DSN secret not yet stored (or unreadable)"
          fi
        fi
      fi
    fi
  fi
fi

if [[ "$_HUB_DB_SKIP_READY" -eq 1 ]]; then
  log_info "[4/6] Skipping durable state provisioning (${DATABASE_MODE}; verified healthy)."
  if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
    MOUNT_AZURE_FILES=1
  else
    PG_ADMIN="fdaihubadmin"
    PG_HOST="${PG_SERVER}.postgres.database.azure.com"
    HUB_DB_DSN="$(normalize_hub_dsn_tls "$EXISTING_HUB_DSN")"
    unset EXISTING_HUB_DSN
    APP_SECRETS+=("fdai-hub-database-url=${HUB_DB_DSN}")
    APP_ENV_VARS+=("FDAI_LIFECYCLE_HUB_DATABASE_URL=secretref:fdai-hub-database-url")
    # Single writer until the Hub ships compare-and-swap (CAS) state persistence (plan W0-3):
    # each replica keeps in-memory state, so >1 replica risks split-brain / lost updates.
    MAX_REPLICAS="1"
  fi
  emit_stage_skipped database
else
  if [[ "$_HUB_DB_EXISTED" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    log_info "[4/6] Stage database drift detected (${STAGE_DRIFT_REASON}); repairing..."
  fi
  emit_stage_start database
  log_info "[4/6] Provisioning durable state (${DATABASE_MODE})..."
  if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
    if ! az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" >/dev/null 2>&1; then
      az_tag_args_for_component "state-store"
      HUB_SA_POLICY_ARGS=(--allow-shared-key-access false)
      if [[ "$NETWORK_MODE" != "public" ]]; then
        HUB_SA_POLICY_ARGS+=(--public-network-access Disabled --default-action Deny)
      fi
      az storage account create \
        -g "$RG" -n "$STORAGE_ACCOUNT" -l "$REGION" \
        --sku Standard_LRS --kind StorageV2 \
        --https-only true --min-tls-version TLS1_2 --allow-blob-public-access false \
        "${HUB_SA_POLICY_ARGS[@]}" \
        "${AZ_COMP_TAG_CLI_ARGS[@]}" \
        -o none
    fi
    if ! az storage share-rm show -g "$RG" --storage-account "$STORAGE_ACCOUNT" -n "$STORAGE_SHARE" >/dev/null 2>&1; then
      az storage share-rm create \
        --resource-group "$RG" \
        --storage-account "$STORAGE_ACCOUNT" \
        --name "$STORAGE_SHARE" \
        --quota 5 \
        -o none
    fi
    # Share soft delete: a deleted share (and the Hub signing key/state on it) stays
    # recoverable for 14 days (restore runbook: docs/roadmap/deployment/hub-managed-lifecycle.md).
    if ! az storage account file-service-properties update -g "$RG" --account-name "$STORAGE_ACCOUNT" \
      --enable-delete-retention true --delete-retention-days 14 -o none; then
      log_warn "Could not enable Azure Files share soft delete on '${STORAGE_ACCOUNT}' (check Azure Policy/RBAC); Hub state has no deletion safety net."
    fi
    if [[ "$NETWORK_MODE" != "public" ]]; then
      SA_ID="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query id -o tsv)"
      log_info "Binding Storage File Private Endpoint for '${STORAGE_ACCOUNT}' and ensuring public network access is disabled..."
      ensure_private_endpoint_and_dns \
        "privatelink.file.core.windows.net" "file" "$SA_ID" \
        "pep-${STORAGE_ACCOUNT}-file" "psc-${STORAGE_ACCOUNT}-file" "link-${VNET_NAME}-file"
      az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --public-network-access Disabled --default-action Deny -o none 2>/dev/null || true
    fi
    ALLOW_KEYS="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query allowSharedKeyAccess -o tsv 2>/dev/null || echo false)"
    if [[ -z "$ALLOW_KEYS" || "${ALLOW_KEYS,,}" == "false" ]]; then
      SA_ID="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query id -o tsv)"
      az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --enable-smb-oauth true -o none
      az containerapp env identity assign -g "$RG" -n "$ENV_NAME" --user-assigned "$UAMI_HUB_ID" -o none
      ensure_hub_role_assignment_with_readback "$UAMI_HUB_PRINCIPAL" "Storage File Data SMB MI Admin" "$SA_ID" "$UAMI_HUB_NAME" "a235d3ee-5935-4cfb-8cc5-a3303ad5995e"
      az containerapp env storage set \
        -g "$RG" -n "$ENV_NAME" \
        --storage-name hubstate \
        --azure-file-account-name "$STORAGE_ACCOUNT" \
        --azure-file-share-name "$STORAGE_SHARE" \
        --azure-file-identity "$UAMI_HUB_ID" \
        --access-mode ReadWrite \
        -o none
    else
      SA_KEY="$(az storage account keys list -g "$RG" -n "$STORAGE_ACCOUNT" --query '[0].value' -o tsv)"
      az containerapp env storage set \
        -g "$RG" -n "$ENV_NAME" \
        --storage-name hubstate \
        --azure-file-account-name "$STORAGE_ACCOUNT" \
        --azure-file-account-key "$SA_KEY" \
        --azure-file-share-name "$STORAGE_SHARE" \
        --access-mode ReadWrite \
        -o none
      unset SA_KEY
    fi
    MOUNT_AZURE_FILES=1
  else
    PG_ADMIN="fdaihubadmin"
    PG_HOST="${PG_SERVER}.postgres.database.azure.com"
    EXISTING_HUB_DSN=""
    if az postgres flexible-server show -g "$RG" -n "$PG_SERVER" >/dev/null 2>&1; then
      if [[ "${_HPG_STATE:-}" == "Stopped" ]]; then
        log_info "Repair: starting stopped PostgreSQL Flexible Server '${PG_SERVER}'..."
        az postgres flexible-server start -g "$RG" -n "$PG_SERVER" -o none
      fi
      _dsn_rc=0
      EXISTING_HUB_DSN="$(read_hub_dsn_secret)" || _dsn_rc=$?
      if [[ "$_dsn_rc" -eq 0 && -n "$EXISTING_HUB_DSN" ]]; then
        log_info "Reusing existing PostgreSQL Flexible Server '${PG_SERVER}' and retained Hub DSN secret."
        HUB_DB_DSN="$(normalize_hub_dsn_tls "$EXISTING_HUB_DSN")"
        unset EXISTING_HUB_DSN
      elif [[ "$_dsn_rc" -eq 3 ]]; then
        # Secret definitively absent (no Hub app yet or secret never stored): rotate once.
        new_hub_pg_password_file
        log_info "Reusing existing PostgreSQL Flexible Server '${PG_SERVER}'; retained Hub DSN secret is absent, rotating admin password (ARM PATCH via stdin)."
        set_hub_pg_admin_password_arm "$HUB_PG_PW_FILE"
        wait_hub_pg_ready || die "PostgreSQL Flexible Server '${PG_SERVER}' did not return to Ready after the admin password update."
        HUB_DB_DSN="$(hub_dsn_from_password_file "$HUB_PG_PW_FILE")"
        rm -f "$HUB_PG_PW_FILE"
      else
        die "Could not read the retained Hub DSN secret from '${HUB_APP_NAME}' (read failure after retries); refusing to rotate the PostgreSQL admin password. Re-run once ARM access is healthy."
      fi
    else
      new_hub_pg_password_file
      PG_PUB_ACCESS="Enabled"
      PG_ALLOW_AZURE_FW=0
      if [[ "$NETWORK_MODE" != "public" ]]; then
        PG_PUB_ACCESS="Disabled"
      elif [[ "${ALLOW_AZURE_SERVICES_FIREWALL:-1}" != "0" ]]; then
        PG_ALLOW_AZURE_FW=1
      fi
      if [[ "$DEPLOYMENT_MODE" == "production" ]]; then
        PG_SKU_CANDIDATES=("GeneralPurpose|Standard_D2ds_v5" "GeneralPurpose|Standard_D2ads_v5")
        if [[ "$ALLOW_PG_DOWNGRADE" -eq 1 ]]; then
          # Operator-approved: Burstable drops zone-redundant HA and geo-redundant backup.
          PG_SKU_CANDIDATES+=("Burstable|Standard_B1ms")
        fi
      else
        PG_SKU_CANDIDATES=("Burstable|Standard_B1ms" "GeneralPurpose|Standard_D2ds_v5" "GeneralPurpose|Standard_D2ads_v5")
      fi
      _HUB_PG_TAGS_JSON="$(az_tags_json_for_component "state-store")"
      _HUB_PG_CREATED=0
      _HUB_PG_LAST_ERR=""
      for _spec in "${PG_SKU_CANDIDATES[@]}"; do
        PG_TIER="${_spec%%|*}"
        PG_SKU="${_spec#*|}"
        _pg_ha="Disabled"; _pg_geo="Disabled"; _pg_retention=7
        if [[ "$DEPLOYMENT_MODE" == "production" ]]; then
          _pg_retention=35
          if [[ "$PG_TIER" != "Burstable" ]]; then
            _pg_ha="ZoneRedundant"; _pg_geo="Enabled"
          else
            log_warn "Production PostgreSQL falling back to Burstable (--allow-pg-downgrade): no zone-redundant HA / geo-redundant backup."
          fi
        fi
        _pg_aad="Disabled"
        [[ "${PG_ENTRA_AUTH:-0}" == "1" ]] && _pg_aad="Enabled"
        set +e
        _HUB_PG_LAST_ERR="$(jq -cn \
          --arg loc "$REGION" --arg tier "$PG_TIER" --arg sku "$PG_SKU" \
          --arg admin "$PG_ADMIN" --rawfile pw "$HUB_PG_PW_FILE" \
          --arg ha "$_pg_ha" --arg geo "$_pg_geo" --argjson ret "$_pg_retention" \
          --arg pna "$PG_PUB_ACCESS" --arg aad "$_pg_aad" \
          --argjson tags "$_HUB_PG_TAGS_JSON" '
          {
            location: $loc,
            sku: { name: $sku, tier: $tier },
            properties: {
              version: "16",
              administratorLogin: $admin,
              administratorLoginPassword: ($pw | rtrimstr("\n")),
              storage: { storageSizeGB: 32 },
              backup: { backupRetentionDays: $ret, geoRedundantBackup: $geo },
              highAvailability: { mode: $ha },
              network: { publicNetworkAccess: $pna },
              authConfig: { passwordAuth: "Enabled", activeDirectoryAuth: $aad }
            }
          } + (if ($tags | length) > 0 then { tags: $tags } else {} end)' \
          | az rest --method put --uri "$(hub_pg_arm_url)" --headers "Content-Type=application/json" --body @/dev/stdin -o none 2>&1)"
        _hub_pg_rc=$?
        set -e
        if [[ "$_hub_pg_rc" -eq 0 ]]; then
          if wait_hub_pg_ready; then
            _HUB_PG_CREATED=1
            break
          fi
          _HUB_PG_LAST_ERR="server provisioning did not reach Ready for ${PG_TIER}/${PG_SKU}"
          log_warn "Deleting failed PostgreSQL Flexible Server '${PG_SERVER}' (${PG_TIER}/${PG_SKU}) before trying the next SKU candidate..."
          az postgres flexible-server delete -g "$RG" -n "$PG_SERVER" --yes -o none 2>/dev/null || true
          for _ in $(seq 1 60); do
            az postgres flexible-server show -g "$RG" -n "$PG_SERVER" >/dev/null 2>&1 || break
            sleep 10
          done
          continue
        fi
        if echo "$_HUB_PG_LAST_ERR" | grep -qiE "RequestDisallowedByPolicy|DisallowedByPolicy|PolicyViolation|AuthorizationFailed"; then
          die "PostgreSQL Flexible Server creation (${PG_SERVER}, sku=${PG_SKU}) was denied by Azure Policy or RBAC: ${_HUB_PG_LAST_ERR}"
        fi
        log_warn "PostgreSQL SKU '${PG_TIER}/${PG_SKU}' unavailable in ${REGION} (${_HUB_PG_LAST_ERR%%$'\n'*}); trying next candidate..."
      done
      if [[ "$_HUB_PG_CREATED" -ne 1 ]]; then
        if [[ "$DEPLOYMENT_MODE" == "production" && "$ALLOW_PG_DOWNGRADE" -ne 1 ]]; then
          die "Failed to create a zone-redundant GeneralPurpose PostgreSQL Flexible Server '${PG_SERVER}' in ${REGION}: ${_HUB_PG_LAST_ERR}. Production refuses a silent SKU/HA downgrade; pass --allow-pg-downgrade to accept Burstable without HA."
        fi
        die "Failed to create Managed PostgreSQL Flexible Server '${PG_SERVER}' across all SKU candidates: ${_HUB_PG_LAST_ERR}"
      fi
      if [[ "$PG_ALLOW_AZURE_FW" -eq 1 ]]; then
        az postgres flexible-server firewall-rule create -g "$RG" -s "$PG_SERVER" -n AllowAllAzureServicesAndResourcesWithinAzureIps \
          --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none \
          || log_warn "Could not allow Azure services to reach PostgreSQL server '${PG_SERVER}'. The Hub cannot connect to its database until you add that firewall rule."
      fi
      HUB_DB_DSN="$(hub_dsn_from_password_file "$HUB_PG_PW_FILE")"
      rm -f "$HUB_PG_PW_FILE"
    fi
    _HUB_PG_DB_ERR="$(az postgres flexible-server db create -g "$RG" -s "$PG_SERVER" -n "$PG_DB" -o none 2>&1 >/dev/null)" \
      || az postgres flexible-server db show -g "$RG" -s "$PG_SERVER" -n "$PG_DB" -o none >/dev/null 2>&1 \
      || die "Azure did not create the database '${PG_DB}' on the PostgreSQL server '${PG_SERVER}': ${_HUB_PG_DB_ERR:0:500}"
    if [[ "$NETWORK_MODE" != "public" ]]; then
      HUB_PG_ID="$(az postgres flexible-server show -g "$RG" -n "$PG_SERVER" --query id -o tsv)"
      log_info "Binding PostgreSQL Private Endpoint for '${PG_SERVER}'..."
      ensure_private_endpoint_and_dns \
        "privatelink.postgres.database.azure.com" "postgresqlServer" "$HUB_PG_ID" \
        "pep-${PG_SERVER}-pg" "psc-${PG_SERVER}-pg" "link-${VNET_NAME}-pg"
      _hub_pg_pna="$(az postgres flexible-server show -g "$RG" -n "$PG_SERVER" --query network.publicNetworkAccess -o tsv 2>/dev/null || echo '')"
      if [[ "${_hub_pg_pna,,}" != "disabled" ]]; then
        az postgres flexible-server update -g "$RG" -n "$PG_SERVER" --public-access Disabled -o none
        _hub_pg_pna="$(az postgres flexible-server show -g "$RG" -n "$PG_SERVER" --query network.publicNetworkAccess -o tsv 2>/dev/null || echo '')"
      fi
      if [[ "${_hub_pg_pna,,}" != "disabled" ]]; then
        die "Managed PostgreSQL '${PG_SERVER}' publicNetworkAccess is '${_hub_pg_pna:-unknown}' after Private Endpoint binding (expected 'Disabled' in ${NETWORK_MODE} mode)."
      fi
    fi
    apply_hub_pg_settings
    APP_SECRETS+=("fdai-hub-database-url=${HUB_DB_DSN}")
    APP_ENV_VARS+=("FDAI_LIFECYCLE_HUB_DATABASE_URL=secretref:fdai-hub-database-url")
    # Single writer until the Hub ships compare-and-swap (CAS) state persistence (plan W0-3).
    MAX_REPLICAS="1"
  fi
  if [[ "$_HUB_DB_EXISTED" -eq 1 ]]; then
    emit_stage_repaired database
  else
    emit_stage_done database
  fi
fi

# ------------------------------------------------------------------------------
# Key Vault: durable Hub signing key + metrics bearer (UAMI secret references).
# The Hub reads FDAI_LIFECYCLE_HUB_SIGNING_KEY_PKCS8_B64 and fails closed in remote mode
# when it is absent, so replicas/revisions/restarts always sign with the same key.
# ------------------------------------------------------------------------------
log_info "Ensuring Key Vault '${KEY_VAULT_NAME}' (RBAC, purge protection) for Hub secrets..."
_HUB_KV_JSON="$(az keyvault show -g "$RG" -n "$KEY_VAULT_NAME" -o json 2>/dev/null || true)"
if [[ -z "$_HUB_KV_JSON" ]]; then
  # The vault of a removed Hub keeps its name for 90 days. The new Hub gets it back with its signing key.
  _HUB_KV_DELETED="$(fdai_kv_deleted "$SUBSCRIPTION_ID" "$KEY_VAULT_NAME" || true)"
  if [[ "$(fdai_kv_deleted_use "$_HUB_KV_DELETED" "$RG" "$REGION")" == "recover" ]]; then
    log_info "Recovering the deleted Key Vault '${KEY_VAULT_NAME}' of this resource group..."
    _kv_err="$(az keyvault recover -g "$RG" -n "$KEY_VAULT_NAME" -o none </dev/null 2>&1)" || \
      die "Could not recover the deleted Key Vault '${KEY_VAULT_NAME}': ${_kv_err%%$'\n'*} Ask an administrator to recover it, or pass --key-vault-name <unique-name>."
    _HUB_KV_JSON="$(az keyvault show -g "$RG" -n "$KEY_VAULT_NAME" -o json)"
  fi
fi
if [[ -z "$_HUB_KV_JSON" ]]; then
  az_tag_args_for_component "secrets"
  HUB_KV_NET_ARGS=(--public-network-access Enabled)
  if [[ "$NETWORK_MODE" != "public" ]]; then
    HUB_KV_NET_ARGS=(--public-network-access Disabled --default-action Deny --bypass AzureServices)
  fi
  set +e
  _kv_err="$(az keyvault create -g "$RG" -n "$KEY_VAULT_NAME" -l "$REGION" \
    --enable-rbac-authorization true --enable-purge-protection true --retention-days 90 \
    "${HUB_KV_NET_ARGS[@]}" ${AZ_COMP_TAG_CLI_ARGS[@]+"${AZ_COMP_TAG_CLI_ARGS[@]}"} -o none 2>&1)"
  _kv_rc=$?
  set -e
  if [[ "$_kv_rc" -ne 0 ]]; then
    if grep -Eiq 'soft.?delete|deleted state|VaultAlreadyExists|ConflictError' <<<"$_kv_err"; then
      die "Key Vault '${KEY_VAULT_NAME}' name is unavailable (soft-deleted or taken). Recover it with 'az keyvault recover --name ${KEY_VAULT_NAME}' or pass --key-vault-name <unique-name>: ${_kv_err%%$'\n'*}"
    fi
    die "Key Vault '${KEY_VAULT_NAME}' creation failed: ${_kv_err}"
  fi
  _HUB_KV_JSON="$(az keyvault show -g "$RG" -n "$KEY_VAULT_NAME" -o json)"
else
  if [[ "$(jq -r '.properties.enableRbacAuthorization // false' <<<"$_HUB_KV_JSON")" != "true" ]]; then
    die "Key Vault '${KEY_VAULT_NAME}' uses access policies; the Hub requires RBAC authorization (az keyvault update --enable-rbac-authorization true)."
  fi
  reconcile_resource_tags_best_effort "$(jq -r '.id' <<<"$_HUB_KV_JSON")" "secrets"
fi
HUB_KV_ID="$(jq -r '.id // empty' <<<"$_HUB_KV_JSON")"
HUB_KV_URI="$(jq -r '.properties.vaultUri // empty' <<<"$_HUB_KV_JSON")"
HUB_KV_URI="${HUB_KV_URI%/}"
[[ -n "$HUB_KV_ID" && "$HUB_KV_URI" == https://* ]] || die "Could not resolve id/vaultUri for Key Vault '${KEY_VAULT_NAME}'."
if [[ "$NETWORK_MODE" != "public" ]]; then
  if ! verify_private_endpoint_and_dns "privatelink.vaultcore.azure.net" "vault" "$HUB_KV_ID" "pep-${KEY_VAULT_NAME}-kv"; then
    log_info "Binding Key Vault Private Endpoint for '${KEY_VAULT_NAME}'..."
    ensure_private_endpoint_and_dns \
      "privatelink.vaultcore.azure.net" "vault" "$HUB_KV_ID" \
      "pep-${KEY_VAULT_NAME}-kv" "psc-${KEY_VAULT_NAME}-kv" "link-${VNET_NAME}-kv"
  fi
  az keyvault update -g "$RG" -n "$KEY_VAULT_NAME" --public-network-access Disabled --default-action Deny --bypass AzureServices -o none 2>/dev/null || true
fi
ensure_hub_role_assignment_with_readback "$UAMI_HUB_PRINCIPAL" "Key Vault Secrets User" "$HUB_KV_ID" "$UAMI_HUB_NAME" "4633458b-17de-408a-b874-0445c86b69e6"

HUB_USE_KV_SIGNING_KEY=1
_hub_sk_state=0
hub_kv_secret_state "$HUB_SIGNING_KEY_SECRET_NAME" || _hub_sk_state=$?
case "$_hub_sk_state" in
  0)
    log_info "Hub signing key: using existing Key Vault secret '${HUB_SIGNING_KEY_SECRET_NAME}' (stable across restarts/revisions)."
    ;;
  3)
    if [[ "$DATABASE_MODE" == "embedded-files" ]] && az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query id -o tsv >/dev/null 2>&1; then
      # Existing embedded-files Hub: its signing key lives on the Azure Files share and is
      # pinned by every enrolled Agent. Never swap it implicitly; keep the file key until the
      # operator runs the one-time migration (docs/roadmap/deployment/hub-managed-lifecycle.md).
      HUB_USE_KV_SIGNING_KEY=0
      log_warn "Existing embedded-files Hub detected without Key Vault secret '${HUB_SIGNING_KEY_SECRET_NAME}'; keeping /state/lifecycle-hub-ed25519.pkcs8 (see 'Signing key migration to Key Vault' in the Hub ops runbook)."
    else
      _hub_sk_file="$(mktemp /tmp/.fdai-hub-sk-XXXXXX)"
      TEMP_FILES+=("$_hub_sk_file")
      generate_hub_signing_key_b64_file "$_hub_sk_file"
      ensure_hub_kv_secret_from_file "$HUB_SIGNING_KEY_SECRET_NAME" "$_hub_sk_file" "application/pkcs8;base64"
      rm -f "$_hub_sk_file"
    fi
    ;;
  *)
    die "Could not read Key Vault secret '${HUB_SIGNING_KEY_SECRET_NAME}' metadata (read failure); refusing to generate a replacement Hub signing key."
    ;;
esac

_hub_mb_file="$(mktemp /tmp/.fdai-hub-mb-XXXXXX)"
TEMP_FILES+=("$_hub_mb_file")
chmod 600 "$_hub_mb_file"
openssl rand -hex 32 >"$_hub_mb_file"
ensure_hub_kv_secret_from_file "$HUB_METRICS_BEARER_SECRET_NAME" "$_hub_mb_file" "text/plain"
rm -f "$_hub_mb_file"

HUB_KV_SECRETS_JSON="$(jq -cn \
  --arg uami "$UAMI_HUB_ID" \
  --arg sk "${HUB_KV_URI}/secrets/${HUB_SIGNING_KEY_SECRET_NAME}" \
  --arg mb "${HUB_KV_URI}/secrets/${HUB_METRICS_BEARER_SECRET_NAME}" \
  --argjson use_sk "$([[ "$HUB_USE_KV_SIGNING_KEY" -eq 1 ]] && echo true || echo false)" \
  '(if $use_sk then [{name:"fdai-hub-signing-key", keyVaultUrl:$sk, identity:$uami}] else [] end)
   + [{name:"fdai-hub-metrics-bearer", keyVaultUrl:$mb, identity:$uami}]')"
if [[ "$HUB_USE_KV_SIGNING_KEY" -eq 1 ]]; then
  APP_ENV_VARS+=("FDAI_LIFECYCLE_HUB_SIGNING_KEY_PKCS8_B64=secretref:fdai-hub-signing-key")
fi
APP_ENV_VARS+=("FDAI_METRICS_BEARER=secretref:fdai-hub-metrics-bearer")

build_entra_env_args APP_ENV_VARS

_HUB_APP_EXISTED=0
_HUB_APP_SKIP=0
if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  _HUB_APP_JSON="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" -o json 2>/dev/null || true)"
  if [[ -n "$_HUB_APP_JSON" ]]; then
    _HUB_APP_EXISTED=1
    if can_auto_skip_stage; then
      _HAPP_PROV="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.provisioningState // empty')"
      _HAPP_IMG="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].image // empty')"
      _HAPP_REV="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.latestReadyRevisionName // empty')"
      _HAPP_LATEST="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.latestRevisionName // empty')"
      _HAPP_FQDN="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.configuration.ingress.fqdn // empty')"
      _HAPP_ORIGIN="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].env[]? | select(.name=="FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN") | .value' 2>/dev/null || true)"
      if [[ "$_HAPP_PROV" == "Succeeded" && -n "$_HAPP_REV" && "$_HAPP_REV" == "$_HAPP_LATEST" && -n "$_HAPP_FQDN" && "$_HAPP_IMG" == "$RESOLVED_IMAGE" && "$_HAPP_ORIGIN" == "https://${_HAPP_FQDN}" ]]; then
        _HAPP_VOL_OK=1
        if [[ "$MOUNT_AZURE_FILES" -eq 1 ]]; then
          _HAPP_VOL="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.volumes[]? | select(.name=="hubstate") | .name' 2>/dev/null || true)"
          [[ -n "$_HAPP_VOL" ]] || _HAPP_VOL_OK=0
        fi
        _HAPP_ENTRA_OK=1
        if [[ -n "$ENTRA_TENANT_ID" && -n "$ENTRA_CLIENT_ID" ]]; then
          _cur_et="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].env[]? | select(.name=="FDAI_ENTRA_TENANT_ID") | .value' 2>/dev/null || true)"
          _cur_ec="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].env[]? | select(.name=="FDAI_HUB_SPA_CLIENT_ID") | .value' 2>/dev/null || true)"
          _cur_es="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].env[]? | select(.name=="FDAI_HUB_OPERATOR_SCOPE") | .value' 2>/dev/null || true)"
          _cur_eo="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].env[]? | select(.name=="FDAI_HUB_OPERATOR_IDS") | .value' 2>/dev/null || true)"
          if [[ "$_cur_et" != "$ENTRA_TENANT_ID" || "$_cur_ec" != "$ENTRA_CLIENT_ID" || "$_cur_es" != "$ENTRA_OPERATOR_SCOPE" ]]; then
            _HAPP_ENTRA_OK=0
          elif [[ -n "$ENTRA_OPERATOR_IDS" && "$_cur_eo" != "$ENTRA_OPERATOR_IDS" ]]; then
            _HAPP_ENTRA_OK=0
          fi
        fi
        # Desired-spec drift: replicas, probes, and every desired env var name must be present.
        _HAPP_SPEC_OK=1
        _cur_maxrep="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.scale.maxReplicas // empty')"
        _cur_probes="$(printf '%s' "$_HUB_APP_JSON" | jq -r '[.properties.template.containers[0].probes[]?.type] | sort | join(",")')"
        [[ "$_cur_maxrep" == "$MAX_REPLICAS" ]] || _HAPP_SPEC_OK=0
        [[ "$_cur_probes" == "Liveness,Readiness,Startup" ]] || _HAPP_SPEC_OK=0
        _cur_env_names="$(printf '%s' "$_HUB_APP_JSON" | jq -r '.properties.template.containers[0].env[]?.name')"
        for _want_env in "${APP_ENV_VARS[@]}"; do
          grep -Fxq "${_want_env%%=*}" <<<"$_cur_env_names" || { _HAPP_SPEC_OK=0; break; }
        done
        if [[ "$_HAPP_VOL_OK" -eq 1 && "$_HAPP_ENTRA_OK" -eq 1 && "$_HAPP_SPEC_OK" -eq 1 ]]; then
          _H_ACTUAL_CIDRS="$(printf '%s' "$_HUB_APP_JSON" | jq -r '[.properties.configuration.ingress.ipSecurityRestrictions[]? | select((.name // "") | startswith("allow-cidr-")) | .ipAddressRange] | sort | join(",")' 2>/dev/null || true)"
          _H_DESIRED_CIDRS=""
          if [[ "$NETWORK_INTERNAL" != "1" && -n "$ALLOWED_CIDRS" ]]; then
            _H_DESIRED_CIDRS="$(printf '%s' "$ALLOWED_CIDRS" | tr ',' '\n' | sed 's/[[:space:]]//g' | awk 'NF' | sort | paste -sd, -)"
          fi
          if [[ "$_H_ACTUAL_CIDRS" == "$_H_DESIRED_CIDRS" ]]; then
            _HUB_APP_SKIP=1
            HUB_FQDN="$_HAPP_FQDN"
            HUB_URL="https://${HUB_FQDN}"
          fi
        fi
      fi
    fi
  fi
fi

if [[ "$_HUB_APP_SKIP" -eq 1 ]]; then
  log_info "[5/6] Skipping Container App '${HUB_APP_NAME}' deploy (verified: Succeeded on '${RESOLVED_IMAGE}', origin locked, volume ready)."
  emit_stage_skipped workloads_verify
else
  emit_stage_start workloads_verify
  cleanup_failed_containerapp "$HUB_APP_NAME" || true
  log_info "[5/6] Deploying Container App '${HUB_APP_NAME}' (declarative ARM PUT with volume/registry/secrets)..."
  HUB_ENV_ID="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)"
  HUB_ENV_JSON="$(printf '%s\n' "${APP_ENV_VARS[@]}" | jq -Rsc '
    [split("\n")[] | select(length > 0) | (index("=")) as $i |
      {name: .[:$i], value: .[$i+1:]} |
      if (.value | startswith("secretref:"))
      then {name, secretRef: (.value | ltrimstr("secretref:"))} else . end]')"
  HUB_SECRETS_JSON='[]'
  if [[ ${#APP_SECRETS[@]} -gt 0 ]]; then
    HUB_SECRETS_JSON="$(printf '%s\n' "${APP_SECRETS[@]}" | jq -Rsc '
      [split("\n")[] | select(length > 0) | (index("=")) as $i |
        {name: .[:$i], value: .[$i+1:]}]')"
  fi
  HUB_REG_JSON='[]'
  if [[ "$HUB_ACR_USED" -eq 1 && -n "${ACR_LOGIN:-}" ]]; then
    HUB_REG_JSON="$(jq -cn --arg srv "$ACR_LOGIN" --arg id "$UAMI_HUB_ID" '[{server:$srv, identity:$id}]')"
  fi
  HUB_VOLUMES_JSON='[]'
  HUB_MOUNTS_JSON='[]'
  if [[ "$MOUNT_AZURE_FILES" -eq 1 ]]; then
    HUB_VOLUMES_JSON='[{"name":"hubstate","storageType":"AzureFile","storageName":"hubstate"}]'
    HUB_MOUNTS_JSON='[{"volumeName":"hubstate","mountPath":"/state"}]'
  fi
  HUB_PROBES_JSON="$(hub_probes_json)"
  HUB_PUT_JSON="$(mktemp /tmp/.fdai-hub-app-put-XXXXXX.json)"
  TEMP_FILES+=("$HUB_PUT_JSON")
  jq -n \
    --arg loc "$REGION" \
    --arg envId "$HUB_ENV_ID" \
    --arg uamiId "$UAMI_HUB_ID" \
    --arg appName "$HUB_APP_NAME" \
    --arg img "$RESOLVED_IMAGE" \
    --argjson maxRep "$MAX_REPLICAS" \
    --argjson regs "$HUB_REG_JSON" \
    --argjson secrets "$HUB_SECRETS_JSON" \
    --argjson kvSecrets "${HUB_KV_SECRETS_JSON:-[]}" \
    --argjson probes "$HUB_PROBES_JSON" \
    --argjson envVars "$HUB_ENV_JSON" \
    --argjson vols "$HUB_VOLUMES_JSON" \
    --argjson mounts "$HUB_MOUNTS_JSON" \
    --argjson tags "$(az_tags_json_for_component "lifecycle-hub")" \
    '({
      location: $loc,
      identity: { type: "UserAssigned", userAssignedIdentities: { ($uamiId): {} } },
      properties: {
        managedEnvironmentId: $envId,
        configuration: {
          activeRevisionsMode: "Single",
          ingress: { external: true, targetPort: 8080, allowInsecure: false },
          registries: $regs,
          secrets: ($secrets + $kvSecrets)
        },
        template: {
          scale: { minReplicas: 1, maxReplicas: $maxRep },
          volumes: $vols,
          containers: [{
            name: $appName,
            image: $img,
            resources: { cpu: 0.5, memory: "1.0Gi" },
            env: $envVars,
            probes: $probes,
            volumeMounts: $mounts
          }]
        }
      }
    } + (if ($tags | length) > 0 then { tags: $tags } else {} end))' > "$HUB_PUT_JSON"
  put_hub_aca_resource_with_acr_retry \
    "https://management.azure.com/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${HUB_APP_NAME}?api-version=2025-01-01" \
    "$HUB_PUT_JSON" \
    "${HUB_APP_NAME}"
  rm -f "$HUB_PUT_JSON"
  unset HUB_SECRETS_JSON

  if [[ "$NETWORK_INTERNAL" != "1" && -n "$ALLOWED_CIDRS" ]]; then
    log_info "Applying Lifecycle Hub HTTPS ingress IP restrictions (${ALLOWED_CIDRS})..."
    _hcidr_idx=1
    _h_applied=()
    IFS=',' read -r -a _hcidr_arr <<<"$ALLOWED_CIDRS"
    for _hc in "${_hcidr_arr[@]}"; do
      _hc="${_hc// /}"
      [[ -z "$_hc" ]] && continue
      _hrule="allow-cidr-${_hcidr_idx}"
      az containerapp ingress access-restriction set -g "$RG" -n "$HUB_APP_NAME" \
        --rule-name "$_hrule" --ip-address "$_hc" --action Allow -o none
      _h_applied+=("$_hrule")
      _hcidr_idx=$(( _hcidr_idx + 1 ))
    done
    while IFS= read -r _hexisting; do
      [[ -z "$_hexisting" ]] && continue
      _hkeep=0
      for _ha in "${_h_applied[@]}"; do
        if [[ "$_hexisting" == "$_ha" ]]; then _hkeep=1; break; fi
      done
      if [[ "$_hkeep" -eq 0 ]]; then
        az containerapp ingress access-restriction remove -g "$RG" -n "$HUB_APP_NAME" \
          --rule-name "$_hexisting" -o none 2>/dev/null || true
      fi
    done < <(az containerapp ingress access-restriction list -g "$RG" -n "$HUB_APP_NAME" --query "[?starts_with(name, 'allow-cidr-')].name" -o tsv 2>/dev/null || true)
  else
    _h_removed=0
    while IFS= read -r _hexisting; do
      [[ -z "$_hexisting" ]] && continue
      az containerapp ingress access-restriction remove -g "$RG" -n "$HUB_APP_NAME" \
        --rule-name "$_hexisting" -o none 2>/dev/null || true
      _h_removed=$(( _h_removed + 1 ))
    done < <(az containerapp ingress access-restriction list -g "$RG" -n "$HUB_APP_NAME" --query "[?starts_with(name, 'allow-cidr-')].name" -o tsv 2>/dev/null || true)
    if [[ "$_h_removed" -gt 0 ]]; then
      log_info "Cleared ${_h_removed} stale Lifecycle Hub HTTPS ingress IP restriction rule(s)."
    fi
  fi

  HUB_FQDN="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query 'properties.configuration.ingress.fqdn' -o tsv)"
  [[ -n "$HUB_FQDN" ]] || die "Failed to read HTTPS FQDN for '${HUB_APP_NAME}'."
  HUB_URL="https://${HUB_FQDN}"

  log_info "Locking remote origin to ${HUB_URL}..."
  update_hub_app \
    -g "$RG" -n "$HUB_APP_NAME" \
    --set-env-vars "FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN=${HUB_URL}" \
    -o none
  if [[ "$_HUB_APP_EXISTED" -eq 1 ]]; then
    emit_stage_repaired workloads_verify
  else
    emit_stage_done workloads_verify
  fi
fi

emit_stage_start verify
verify_hub_readiness "$HUB_URL"

if [[ -z "$ENTRA_TENANT_ID" || -z "$ENTRA_CLIENT_ID" ]]; then
  print_phase2_handoff "$HUB_URL"
fi

HUB_STATIC_IP="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.staticIp -o tsv 2>/dev/null || true)"
_hub_pe_json="{}"
for _hpe_pair in "pe_file:pep-${STORAGE_ACCOUNT}-file" "pe_acr:pep-${ACR_NAME}-acr" "pe_postgres:pep-${PG_SERVER}-pg"; do
  _hpk="${_hpe_pair%%:*}"; _hpn="${_hpe_pair#*:}"
  if _hpe_cfg="$(az network private-endpoint show -g "$RG" -n "$_hpn" --query '{ips:customDnsConfigs[].ipAddresses[],fqdns:customDnsConfigs[].fqdn}' -o json 2>/dev/null)"; then
    _hub_pe_json="$(jq -cn --argjson base "$_hub_pe_json" --arg k "$_hpk" --argjson v "$_hpe_cfg" '$base + {($k): $v}')"
  fi
done
_hub_act_json="$(jq -cn \
  --arg fqdn "${HUB_FQDN:-}" \
  --arg sip "${HUB_STATIC_IP:-}" \
  --arg vcidr "${VNET_CIDR:-}" \
  --arg saca "${VNET_ACA_PREFIX:-}" \
  --arg spe "${VNET_PE_PREFIX:-}" \
  --argjson pes "$_hub_pe_json" \
  '{hub_fqdn:(if $fqdn=="" then null else $fqdn end),aca_static_ip:(if $sip=="" then null else $sip end),vnet_cidr:(if $vcidr=="" then null else $vcidr end),subnet_cidrs:({} + (if $saca!="" then {subnet_aca:$saca} else {} end) + (if $spe!="" then {subnet_pe:$spe} else {} end)),private_endpoints:$pes}')"
printf 'FDAI_NETWORK_ACTUALS_JSON=%s\n' "$_hub_act_json"
if [[ "$NETWORK_INTERNAL" == "1" && -n "$EGRESS_MODE" ]]; then
  fdai_net_assert_public_ips "$RG" "$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.infrastructureResourceGroup -o tsv 2>/dev/null || true)" || exit 1
fi
emit_stage_done verify
printf 'LIFECYCLE_HUB_READY %s\n' "$HUB_URL"
