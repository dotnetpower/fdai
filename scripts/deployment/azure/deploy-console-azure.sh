#!/usr/bin/env bash
# Generic, customer-agnostic Azure deployment script for the Pure-Rust FDAI Management Console
# 3-service stack (fdai-console-v1 + fdai-operator-service + fdai-core-control-plane).
# Zero-Python implementation (Bash + Azure CLI + jq + openssl + sha1sum/sha256sum + awk).
#
# Supports a 2x2 same-region deployment matrix (compute and database are ALWAYS co-located):
#   --runtime  aca | aks                    (default: aca; aliases: container-apps -> aca)
#   --database managed | self-hosted        (default: managed; aliases: postgres-flex -> managed,
#                                            postgres-aks / postgres-aca -> self-hosted)
#
# Usage:
#   scripts/deployment/azure/deploy-console-azure.sh \
#     [--runtime aca|aks] \
#     [--database managed|self-hosted] \
#     [--subscription <subscription-id>] \
#     [--resource-group <rg-name>] \
#     [--region <azure-region>] \
#     [--acr-name <acr-name>] \
#     [--image-tag <tag>] \
#     [--skip-build] \
#     [--pg-server <existing-pg-name> --pg-rg <rg>] \
#     [--no-allow-azure-services] \
#     [--storage-account <sa> --storage-share <share> --storage-type NfsAzureFile|AzureFile] \
#     [--ephemeral-db] \
#     [--vnet-name <name> --vnet-cidr <cidr, /16-/25; default: first free /24 from the reviewed pool>] \
#     [--network-mode public|private-backends|full-private] \
#     [--egress-mode udr|nat] [--hub-vnet-id <vnet-id>] [--egress-next-hop-ip <ip>] [--prepare-network] \
#     [--hub-peering-name <name on the hub VNet>] [--fdai-peering-name <name on the FDAI VNet>] \
#     [--private-dns-mode auto|existing --private-dns-rg <rg>] \
#     [--ai-model auto|existing --ai-account-name <n> --pe-ai-name <n>] \
#     [--console-allowed-cidrs <cidr1,cidr2,...>] \
#     [--no-mandatory-monitoring] \
#     [--no-m365-mail-app] [--no-mail-logic-app] \
#     [--observer-relay on|off] [--account-photo] [--no-account-org-name | --org-display-name <name>] \
#     [--observe-scope management-group|subscription|rg|selected] [--observe-management-group <id>] \
#     [--observe-targets <subscription>[/<resource group>],...] \
#     [--pe-acr-name <n> --pe-acr-psc-name <n> --dns-link-acr-name <n> --pe-pg-name <n> --pe-pg-psc-name <n> --dns-link-pg-name <n>] \
#     [--key-vault-name <n> --pe-kv-name <n> --pe-kv-psc-name <n> --dns-link-kv-name <n> --key-vault-purge-protection] \
#     [--allow-custom-naming --naming-org <code> --naming-system <code> --naming-workload <code> --naming-mgmt <code> --naming-zone <code> --naming-prefix <p> --naming-postfix <p> --naming-type-codes <k=v,...>] \
#     [--env-name <n> --law-name <n> --subnet-aca-name <n> --subnet-pe-name <n> --subnet-aks-name <n> --subnet-probe-name <n> --pg-server-name <n> --uami-console-name <n> --uami-core-name <n> --ca-console-name <n> --ca-operator-name <n> --ca-core-name <n> --ca-postgres-name <n> --caj-migrate-name <n> --pe-file-name <n> --pe-psc-name <n> --dns-link-name <n> --aks-node-rg <n> --aks-nodepool-name <n>] \
#     [--preview-names] [--yes] \
#     [--aks-cluster <name> --aks-node-count <n> --aks-vm-size <sku> --aks-service-type ClusterIP|LoadBalancer --k8s-namespace <ns>] \
#     [--custom-domain <fqdn> --dns-rg <rg> --dns-zone <zone>] \
#     [--tag <key=value>] [--tags <k1=v1,k2=v2>] \
#     [--installation-report on|off] \
#     [--dry-run]
#
# With --release-hub-url the script reports the installation to that Release Hub at the end: subscription ID, version,
# region, install or update, and a hash of the subscription and resource group name. --installation-report off sends
# nothing and is remembered in the resource group tag fdai-installation-report.

set -euo pipefail
set +x
umask 077
export AZURE_EXTENSION_USE_DYNAMIC_INSTALL=yes_without_prompt

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
_FDAI_AZ_COMMON_LIB="${FDAI_AZ_COMMON_LIB:-$(dirname "${BASH_SOURCE[0]}")/lib/az-common.sh}"
if [[ ! -r "$_FDAI_AZ_COMMON_LIB" ]]; then
  echo "ERROR: missing shared helper library '${_FDAI_AZ_COMMON_LIB}' (lib/az-common.sh must ship next to this script)." >&2
  exit 2
fi
# shellcheck source=lib/az-common.sh
source "$_FDAI_AZ_COMMON_LIB"
# shellcheck source=lib/observer-access.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/observer-access.sh"
# shellcheck source=lib/network-egress.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/network-egress.sh"
# shellcheck source=lib/install-readiness.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/install-readiness.sh"
# shellcheck source=lib/entra-app.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/entra-app.sh"
# shellcheck source=lib/key-vault.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/key-vault.sh"
# shellcheck source=lib/plan-check.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/plan-check.sh"
# shellcheck source=lib/run-report.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/run-report.sh"
# shellcheck source=lib/drift-check.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/drift-check.sh"
# shellcheck source=lib/manual-changes.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/manual-changes.sh"
source "$(dirname "${BASH_SOURCE[0]}")/console-installation-licensing.sh"
RUNTIME="aca"
DATABASE_MODE="managed"
DEPLOYMENT_MODE="production"
SUBSCRIPTION_ID=""
RG=""
REGION=""
ACR_NAME=""
ENTRA_APP_NAME=""
CUSTOM_DOMAIN=""
DNS_RG=""
DNS_ZONE=""
EXISTING_PG_SERVER=""
EXISTING_PG_RG=""
ALLOW_AZURE_SERVICES_FIREWALL=1
ALLOW_PG_DOWNGRADE="${FDAI_ALLOW_PG_DOWNGRADE:-0}"
ALLOW_UNPINNED_AGENT="${FDAI_ALLOW_UNPINNED_AGENT:-0}"
STORAGE_ACCOUNT=""
STORAGE_SHARE=""
STORAGE_TYPE="NfsAzureFile"
EPHEMERAL_DB=0
VNET_NAME_OVERRIDE=""
VNET_CIDR=""
VNET_CIDR_EXPLICIT=0
NETWORK_MODE="public"
# management-group (default): read-only access to every subscription in the tenant, later ones included.
OBSERVE_SCOPE="${FDAI_OBSERVE_SCOPE:-}"
OBSERVE_MANAGEMENT_GROUP="${FDAI_OBSERVE_MANAGEMENT_GROUP:-}"
OBSERVE_RGS="${FDAI_OBSERVE_RGS:-}"
OBSERVE_TARGETS="${FDAI_OBSERVE_TARGETS:-}"
# auto (default): use an Azure OpenAI account that already exists, otherwise create one with a chat model.
# existing: never create an account.
AI_MODEL_MODE="${FDAI_AI_MODEL:-auto}"
AI_ACCOUNT_OVERRIDE=""
PE_AI_OVERRIDE=""
# Read-only mandatory monitoring in Core (on by default): 0 or --no-mandatory-monitoring turns it off.
MANDATORY_MONITORING="${FDAI_MANDATORY_MONITORING:-1}"
# Account menu extras: profile photo through Microsoft Graph (off by default) and organization name through
# ARM (on by default, needs no permission; an empty value or --no-account-org-name turns it off).
ACCOUNT_PHOTO="${FDAI_CONSOLE_ACCOUNT_PHOTO:-}"
OBSERVER_RELAY="" # on | off; empty keeps the choice of an earlier run
ACCOUNT_ORG_NAME="${FDAI_CONSOLE_ORG_NAME-arm}"
ORG_DISPLAY_NAME="${FDAI_CONSOLE_ORG_DISPLAY_NAME:-}"
# App registration (no permission, no secret) that the Console mail card needs when Microsoft 365 is in another
# tenant (on by default): 0 or --no-m365-mail-app leaves it out.
M365_MAIL_APP="${FDAI_M365_MAIL_APP:-1}"
# Logic App and Outlook connection for mail through a sender account that signs in on the Console mail card
# (on by default; costs nothing until it sends): 0 or --no-mail-logic-app leaves it out.
MAIL_LOGIC_APP="${FDAI_MAIL_LOGIC_APP:-1}"
PRIVATE_DNS_MODE="auto"
PRIVATE_DNS_RG=""
SKIP_DNS_VNET_LINK="${FDAI_SKIP_DNS_VNET_LINK:-0}"
SUBNET_NSG_ID="${FDAI_SUBNET_NSG_ID:-}"
AUTO_SUBNET_NSG="${FDAI_AUTO_SUBNET_NSG:-1}"
AKS_DISABLE_LOCAL_ACCOUNTS="${FDAI_AKS_DISABLE_LOCAL_ACCOUNTS:-0}"
PG_ENTRA_AUTH="${FDAI_PG_ENTRA_AUTH:-0}"
PRIVATE_LAW_ACCESS="${FDAI_PRIVATE_LAW_ACCESS:-0}"
CONSOLE_ALLOWED_CIDRS=""
DEFER_PRIVATE_PG_MIGRATION=0
PRIVATE_PG_ID=""
PRIVATE_PG_PW=""
ALLOW_CUSTOM_NAMING=0
NAMING_ORG=""
NAMING_SYSTEM=""
NAMING_WORKLOAD=""
NAMING_MGMT=""
NAMING_ZONE=""
NAMING_PREFIX=""
NAMING_POSTFIX=""
NAMING_TYPE_CODES=""
ENV_NAME_OVERRIDE=""
LAW_NAME_OVERRIDE=""
APPI_NAME_OVERRIDE=""
LAW_RETENTION_DAYS="30"
LAW_DAILY_QUOTA_GB="1"
SUBNET_ACA_OVERRIDE=""
SUBNET_PE_OVERRIDE=""
SUBNET_AKS_OVERRIDE=""
SUBNET_PROBE_OVERRIDE=""
PG_SERVER_OVERRIDE=""
UAMI_CONSOLE_OVERRIDE=""
UAMI_OPERATOR_OVERRIDE=""
UAMI_CORE_OVERRIDE=""
UAMI_AGENT_OVERRIDE=""
CA_CONSOLE_OVERRIDE=""
CA_OPERATOR_OVERRIDE=""
CA_CORE_OVERRIDE=""
CA_POSTGRES_OVERRIDE=""
CAJ_MIGRATE_OVERRIDE=""
PE_FILE_OVERRIDE=""
PE_FILE_PSC_OVERRIDE=""
PRIVATE_DNS_LINK_OVERRIDE=""
PE_ACR_OVERRIDE=""
PE_ACR_PSC_OVERRIDE=""
DNS_LINK_ACR_OVERRIDE=""
PE_PG_OVERRIDE=""
PE_PG_PSC_OVERRIDE=""
DNS_LINK_PG_OVERRIDE=""
KEY_VAULT_OVERRIDE=""
PE_KV_OVERRIDE=""
PE_KV_PSC_OVERRIDE=""
DNS_LINK_KV_OVERRIDE=""
KEY_VAULT_PURGE_PROTECTION=0
AKS_NODE_RG_OVERRIDE=""
AKS_NODEPOOL_OVERRIDE=""
PREVIEW_NAMES=0
AUTO_APPROVE_NAMES=0
AKS_CLUSTER=""
# System pods of the add-ons request about 2.5 vCPUs, so two nodes of 2 vCPUs leave no room for the apps.
AKS_NODE_COUNT="3"
AKS_VM_SIZE=""
AKS_SERVICE_TYPE="ClusterIP"
ALLOW_INSECURE_AKS_LB="${FDAI_ALLOW_INSECURE_AKS_LB:-0}"
K8S_NAMESPACE="fdai"
IMAGE_TAG="${FDAI_RELEASE_VERSION:-latest}"
IMAGE_TAG_EXPLICIT=0
RELEASE_VERSION=""
PUBLISH_RELEASE_HUB=0
EDITION="lite-observe-alert"
DEFAULT_LANG="en"
STENCIL_PROFILE=""
RELEASE_HUB_URL="${FDAI_RELEASE_HUB_URL:-}"
RELEASE_CHANNEL="${FDAI_RELEASE_CHANNEL:-}"
SOURCE_ACR=""
SOURCE_REGISTRY=""
SKIP_BUILD=0
BUILD_FROM_SOURCE=0
PREBUILT_MIGRATOR_AVAILABLE=0
PREBUILT_PGVECTOR_AVAILABLE=0
VERIFY_LIVE=1
DRY_RUN=0
FORCE_RECONCILE=0
RESUME_FROM=""
RESUME_FROM_INDEX=0
_RG_FRESHLY_CREATED=0
STAGE_DRIFT_REASON=""
RG_INVENTORY_JSON=""
DEPLOY_STAGE_ORDER=(providers_rg acr_images identities_rbac database entra_app runtime_infra db_migrations workloads_verify)
ENROLLMENT_TENANT=""
RESOURCE_TAGS=()
AZ_TAG_CLI_ARGS=()
AZ_AAZ_TAG_CLI_ARGS=()
AZ_COMP_TAG_CLI_ARGS=()
AZ_COMP_AAZ_TAG_CLI_ARGS=()

append_azure_tag_pair() {
  local raw="$1"
  raw="${raw#"${raw%%[![:space:]]*}"}"
  raw="${raw%"${raw##*[![:space:]]}"}"
  [[ -z "$raw" ]] && return 0
  if [[ "$raw" != *=* ]]; then
    echo "ERROR: invalid --tag '${raw}' (expected key=value)" >&2
    exit 2
  fi
  local key="${raw%%=*}"
  local val="${raw#*=}"
  key="${key#"${key%%[![:space:]]*}"}"
  key="${key%"${key##*[![:space:]]}"}"
  val="${val#"${val%%[![:space:]]*}"}"
  val="${val%"${val##*[![:space:]]}"}"
  if [[ -z "$key" || -z "$val" ]]; then
    echo "ERROR: invalid --tag '${raw}' (both key and value must be non-empty)" >&2
    exit 2
  fi
  if (( ${#key} > 128 || ${#val} > 256 )); then
    echo "ERROR: invalid --tag '${raw}' (key <= 128 chars, value <= 256 chars)" >&2
    exit 2
  fi
  if [[ "$key" == -* || "$key" =~ [\<\>%\&\\\?/] || "$key" =~ [[:cntrl:]] || "$val" =~ [[:cntrl:]] ]]; then
    echo "ERROR: invalid --tag '${raw}' (disallowed characters in tag key or value)" >&2
    exit 2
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
      echo "ERROR: too many Azure tags (max 50)" >&2
      exit 2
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
  local rtok="${REGION_SHORT:-}"
  if [[ -z "$rtok" && -n "${REGION:-}" ]]; then
    rtok="$(azure_region_short "$REGION" 2>/dev/null || true)"
  fi
  local -a base_pairs=(
    "fdai:managed=true"
    "fdai:workload=fdai"
    "fdai:env=${env_label}"
    "fdai:layer=control-plane"
    "fdai:managed-by=fdai-lifecycle-hub"
    "fdai:vertical=shared"
  )
  if [[ -n "$rtok" ]]; then
    base_pairs+=("fdai:region-token=${rtok}")
  fi
  # Merge user tags on top of base_tags, preserving fdai:managed=true and lowercase fdai:* values.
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
      if [[ "$key" == "fdai:managed" ]]; then
        val="true"
      fi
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
  if [[ -n "$comp" ]]; then
    tags_to_apply+=("fdai:component=${comp}")
  fi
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

shell_escape_single_quotes() {
  printf '%s' "${1//\'/\'\\\'\'}"
}

# Final machine-readable completion marker parsed by Lifecycle Hub (keep the READY lines as well):
#   FDAI_DEPLOY_COMPLETE url=<console-url-or-empty> runtime=<aca|aks>
# Read once what this run left in Azure, for the stored report of the Hub.
# A finished stage does not match any more: a run that stopped earlier, or a change by hand.
report_stage_drift() {
  echo "[deploy-console-azure] Stage $1 drift detected (${STAGE_DRIFT_REASON}); repairing..."
  fdai_run_fact "Corrected at the start of this run" "stage $1" attention "$STAGE_DRIFT_REASON"
}

# The next update compares the installation with this record, so it finds what was changed by hand.
record_installed_state() {
  local ns="" subnet="${SUBNET_ACA_ID:-}"
  if [[ "$RUNTIME" == "aks" ]]; then
    ns="$K8S_NAMESPACE" subnet="${AKS_SUBNET_ID:-${_EXISTING_AKS_SUBNET_ID:-}}"
  elif [[ -z "$subnet" ]]; then
    subnet="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.vnetConfiguration.infrastructureSubnetId -o tsv 2>/dev/null || true)"
  fi
  [[ "$subnet" == /subscriptions/*/subnets/* ]] || subnet=""
  fdai_baseline_record deploy-console-azure "$SUB_ID" "$RG" "${RH_LATEST_ID:-$IMAGE_TAG}" "$subnet" "$ns"
}

report_run_state() {
  [[ "${_RUN_FACTS_DONE:-0}" != "1" ]] || return 0
  _RUN_FACTS_DONE=1
  fdai_net_probe_finish report || true
  fdai_run_facts "$RG" || true
}

emit_deploy_complete() {
  printf 'FDAI_DEPLOY_COMPLETE url=%s runtime=%s\n' "${1:-}" "${2:-$RUNTIME}"
}

_fdai_console_url_aca() {
  local host="${CUSTOM_DOMAIN:-${CONSOLE_FQDN:-}}"
  [[ -n "$host" ]] && printf 'https://%s' "$host"
  return 0
}

generate_pg_password() {
  # Guarantee Azure PG complexity (uppercase + lowercase + digit, 24 chars, URL-safe)
  printf 'Fd%s9a' "$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 20)"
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

emit_stage_start() { _CURRENT_STAGE="$1"; printf 'FDAI_STAGE_START=%s\n' "$1"; }
emit_stage_done() { printf 'FDAI_STAGE_DONE=%s\n' "$1"; }
emit_stage_skipped() { printf 'FDAI_STAGE_SKIPPED=%s\n' "$1"; }
emit_stage_repaired() { printf 'FDAI_STAGE_REPAIRED=%s\n' "$1"; }

normalize_azure_region() {
  printf '%s' "${1:-}" | tr '[:upper:]' '[:lower:]' | tr -d '[:space:]'
}

fail_immutable_drift() {
  local resource="$1"
  local detail="$2"
  echo "ERROR: FDAI_IMMUTABLE_DRIFT: ${resource} — ${detail}" >&2
  exit 2
}

resource_has_required_tags() {
  local existing_tags_json="$1"
  [[ ${#RESOURCE_TAGS[@]} -eq 0 ]] && return 0
  local pair k v actual
  for pair in "${RESOURCE_TAGS[@]}"; do
    k="${pair%%=*}"
    v="${pair#*=}"
    actual="$(printf '%s' "${existing_tags_json:-"{}"}" | jq -r --arg k "$k" '.[$k] // empty' 2>/dev/null || true)"
    if [[ "$actual" != "$v" ]]; then
      STAGE_DRIFT_REASON="missing or mismatched tag '${k}'"
      return 1
    fi
  done
  return 0
}

refresh_rg_inventory() {
  RG_INVENTORY_JSON="$(az resource list -g "$RG" --query "[].{name:name,type:type,location:location,provisioningState:provisioningState}" -o json 2>/dev/null || echo '[]')"
}

cleanup_failed_containerapp() {
  local app_name="$1"
  local prov
  prov="$(az containerapp show -g "$RG" -n "$app_name" --query properties.provisioningState -o tsv 2>/dev/null || true)"
  if [[ "$prov" == "Deleting" || "$prov" == "InProgress" || "$prov" == "Updating" ]]; then
    echo "[deploy-console-azure] Waiting for Container App '${app_name}' (provisioningState=${prov}) to settle..."
    local _settle=0
    while [[ "$_settle" -lt 30 ]]; do
      prov="$(az containerapp show -g "$RG" -n "$app_name" --query properties.provisioningState -o tsv 2>/dev/null || true)"
      [[ -z "$prov" || "$prov" == "Succeeded" || "$prov" == "Failed" || "$prov" == "Canceled" ]] && break
      sleep 5
      _settle=$((_settle + 1))
    done
  fi
  if [[ "$prov" == "Failed" || "$prov" == "Canceled" ]]; then
    echo "[deploy-console-azure] Repair: Container App '${app_name}' is in ${prov} provisioningState; deleting broken shell before clean recreate..."
    az containerapp delete -g "$RG" -n "$app_name" --yes -o none 2>/dev/null || true
    local _del_wait=0
    while [[ "$_del_wait" -lt 30 ]] && az containerapp show -g "$RG" -n "$app_name" --query id -o tsv </dev/null >/dev/null 2>&1; do
      sleep 5
      _del_wait=$((_del_wait + 1))
    done
    if az containerapp show -g "$RG" -n "$app_name" --query id -o tsv </dev/null >/dev/null 2>&1; then
      echo "ERROR: Container App '${app_name}' is still deleting after 150s; wait 30-60s and resume." >&2
      return 1
    fi
    # Allow Azure Managed Identity plane to finalize async deletion before recreate.
    sleep 15
    return 0
  fi
  return 1
}

# ARM PUT on Microsoft.App/containerApps returns 201/200 while provisioning continues
# asynchronously. Any follow-up mutation of the same app (`az containerapp update`,
# ingress access-restriction, auth) before provisioning settles fails with
# ContainerAppOperationInProgress, so wait for a terminal provisioningState first.
wait_containerapp_provisioned() {
  local app_name="$1" max_wait_s="${2:-600}"
  local prov="" waited=0
  while [[ "$waited" -lt "$max_wait_s" ]]; do
    prov="$(az containerapp show -g "$RG" -n "$app_name" --query properties.provisioningState -o tsv </dev/null 2>/dev/null || true)"
    case "$prov" in
      Succeeded|Failed|Canceled) break ;;
    esac
    sleep 5
    waited=$((waited + 5))
  done
  case "$prov" in
    Succeeded) return 0 ;;
    Failed|Canceled)
      echo "[deploy-console-azure] WARN: Container App '${app_name}' finished provisioning as ${prov}." >&2
      return 0
      ;;
  esac
  echo "[deploy-console-azure] WARN: Container App '${app_name}' still provisioning (state=${prov:-unknown}) after ${max_wait_s}s; continuing." >&2
  return 0
}

put_aca_resource_with_acr_retry() {
  local uri="$1" body_file="$2" label="$3"
  local attempt err_out rc wait_s
  for attempt in 1 2 3 4 5 6 7; do
    rc=0
    fdai_aca_send PUT "$uri" "$body_file" || rc=$?
    if [[ "$rc" -eq 0 ]]; then
      return 0
    fi
    err_out="$FDAI_ACA_OPERATION_ERROR"
    if fdai_aca_error_is_key_vault "$err_out"; then
      if [[ "$attempt" -lt 7 ]]; then
        echo "[deploy-console-azure] ${label} cannot read its Key Vault secrets yet (attempt ${attempt}/7; a new role or private DNS record can take a few minutes) - retrying in 30s..." >&2
        sleep "${FDAI_KV_REF_RETRY_DELAY:-30}"
        continue
      fi
      fdai_kv_explain_ref_failure "$label"
      return 1
    fi
    # A new identity's AcrPull role can still be spreading, and Azure may report that only after it accepted the app.
    # A closed registry answers "client with IP ... is not allowed access" while its private address is not known everywhere.
    if [[ "$FDAI_ACA_OPERATION_ASYNC" -eq 1 ]] && ! { [[ "$attempt" -lt 7 ]] && grep -Eiq 'unable to pull image|UNAUTHORIZED|AcrPull|is not allowed access' <<<"$err_out"; }; then
      # Azure accepted the app. The caller checks its state and decides about a repair.
      echo "[deploy-console-azure] WARN: Container App '${label}' was accepted but did not finish: ${err_out:0:600}" >&2
      return 0
    fi
    if [[ "$attempt" -lt 7 ]] && grep -Eiq 'unable to pull image|UNAUTHORIZED|AcrPull|is not allowed access|InvalidParameterValueInContainerTemplate|no such host|failed to resolve registry|dial tcp: lookup|FailedIdentityOperation|pending delete operation|already exists|ProvisioningInProgress|InProgress' <<<"$err_out"; then
      wait_s=$((attempt * 15))
      [[ "$wait_s" -gt 45 ]] && wait_s=45
      echo "[deploy-console-azure] Transient ACA create/update failure for ${label} (attempt ${attempt}/7; Private ACR DNS/RBAC or pending delete may still be settling) - retrying in ${wait_s}s..." >&2
      sleep "$wait_s"
      continue
    fi
    printf '%s\n' "$err_out" >&2
    return "$rc"
  done
}

# require_containerapps_ready <app>... : each app must run its latest revision, or the install is not done.
require_containerapps_ready() {
  local app state="" try
  for app in "$@"; do
    for try in $(seq 1 "${FDAI_ACA_READY_TRIES:-36}"); do
      state="$(az containerapp show -g "$RG" -n "$app" --query '[properties.provisioningState, properties.latestRevisionName, properties.latestReadyRevisionName]' -o json </dev/null 2>/dev/null || true)"
      jq -e '.[0] == "Succeeded" and .[1] != null and .[1] == .[2]' <<<"$state" >/dev/null 2>&1 && continue 2
      [[ "$(jq -r '.[0] // empty' <<<"$state" 2>/dev/null || true)" == "Failed" ]] && break
      sleep "${FDAI_ACA_POLL_DELAY:-5}"
    done
    dump_aca_app_diagnostics "$app"
    echo "ERROR: Container App '${app}' has no ready revision (provisioningState, latest, ready: $(jq -c . <<<"$state" 2>/dev/null || true)). See the messages above, then rerun this script; it repairs a failed app." >&2
    return 1
  done
}

# ensure_console_address : sets CONSOLE_FQDN. An app whose first start failed has no address, and the sign-in
# settings would then get an empty one, so the app is created once more. An app with an address is never touched.
ensure_console_address() {
  local try
  for try in 1 2; do
    CONSOLE_FQDN="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.configuration.ingress.fqdn -o tsv </dev/null || true)"
    [[ -z "$CONSOLE_FQDN" || "$CONSOLE_FQDN" == "None" ]] || return 0
    [[ "$try" -eq 1 ]] || break
    echo "[deploy-console-azure] Container App '${CA_CONSOLE_NAME}' did not start and has no address; creating it again..." >&2
    cleanup_failed_containerapp "$CA_CONSOLE_NAME" || true
    put_console_app
  done
  require_containerapps_ready "$CA_CONSOLE_NAME" || return 1
  echo "ERROR: Container App '${CA_CONSOLE_NAME}' has no address. Rerun this script; it continues here." >&2
  return 1
}

dump_aca_app_diagnostics() {
  local raw_app="${1:-}"
  local safe_app="${raw_app//[^a-zA-Z0-9_-]/}"
  [[ -n "$safe_app" ]] || return 0
  local rev_summary
  rev_summary="$(az containerapp revision list -g "$RG" -n "$safe_app" \
    --query '[].{name:name,prov:properties.provisioningState,run:properties.runningState,health:properties.healthState,details:properties.runningStateDetails}' \
    -o json 2>/dev/null || true)"
  if [[ -n "$rev_summary" && "$rev_summary" != "[]" ]]; then
    echo "[deploy-console-azure] Container App '${safe_app}' revision status: ${rev_summary}" >&2
  fi
  local law_cid rows q
  law_cid="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.appLogsConfiguration.logAnalyticsConfiguration.customerId -o tsv 2>/dev/null || true)"
  [[ -n "$law_cid" && "$law_cid" != "None" ]] || return 0
  q="ContainerAppSystemLogs_CL | where TimeGenerated > ago(30m) and ContainerAppName_s == '${safe_app}' | order by TimeGenerated desc | take 15 | project TimeGenerated, Reason_s, Log_s"
  rows="$(az rest --method POST --resource https://api.loganalytics.io \
    --uri "https://api.loganalytics.io/v1/workspaces/${law_cid}/query" \
    --headers "Content-Type=application/json" \
    --body "$(jq -cn --arg q "$q" '{query:$q}')" \
    --query 'tables[0].rows' -o json 2>/dev/null || true)"
  if [[ -n "$rows" && "$rows" != "[]" && "$rows" != "null" ]]; then
    echo "[deploy-console-azure] Recent system logs for Container App '${safe_app}':" >&2
    printf '%s\n' "$rows" | jq -r '.[] | "  [\(.[0])] \(.[1]): \(.[2])"' >&2 2>/dev/null || true
  fi
  q="ContainerAppConsoleLogs_CL | where TimeGenerated > ago(30m) and ContainerAppName_s == '${safe_app}' | order by TimeGenerated desc | take 20 | project TimeGenerated, Log_s"
  rows="$(az rest --method POST --resource https://api.loganalytics.io \
    --uri "https://api.loganalytics.io/v1/workspaces/${law_cid}/query" \
    --headers "Content-Type=application/json" \
    --body "$(jq -cn --arg q "$q" '{query:$q}')" \
    --query 'tables[0].rows' -o json 2>/dev/null || true)"
  if [[ -n "$rows" && "$rows" != "[]" && "$rows" != "null" ]]; then
    echo "[deploy-console-azure] Recent console logs for Container App '${safe_app}':" >&2
    printf '%s\n' "$rows" | jq -r '.[] | "  [\(.[0])] \(.[1])"' >&2 2>/dev/null || true
  fi
}

# The migrator image of the release brings its own migrations, which can differ from the local files.
# So the installed version is always part of the digest, and an upgrade never skips the migrations.
compute_migrations_digest() {
  local hash_input="release:${IMAGE_TAG}:${DATABASE_MODE}"
  if [[ -f "$ROOT/migrations/0000_execution_order.json" ]]; then
    hash_input+="$(build_migration_sql 2>/dev/null || true)"
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    printf '%s' "$hash_input" | sha256sum | awk '{print substr($1,1,16)}'
  elif command -v shasum >/dev/null 2>&1; then
    printf '%s' "$hash_input" | shasum -a 256 | awk '{print substr($1,1,16)}'
  else
    printf '%s' "$hash_input" | cksum | awk '{print $1}'
  fi
}

stamp_migrations_verified_tag() {
  local digest="$1"
  [[ -n "$digest" ]] || return 0
  local target_id="/subscriptions/${SUB_ID}/resourceGroups/${RG}"
  if [[ "$DATABASE_MODE" == "managed" && -n "${PG_SERVER:-}" ]]; then
    local pg_id
    pg_id="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query id -o tsv 2>/dev/null || true)"
    [[ -n "$pg_id" ]] && target_id="$pg_id"
  fi
  az tag update --resource-id "$target_id" --operation Merge --tags "fdai_migrations_sha=${digest}" -o none >/dev/null 2>&1 || true
  if [[ "$target_id" != "/subscriptions/${SUB_ID}/resourceGroups/${RG}" ]]; then
    az tag update --resource-id "/subscriptions/${SUB_ID}/resourceGroups/${RG}" --operation Merge --tags "fdai_migrations_sha=${digest}" -o none >/dev/null 2>&1 || true
  fi
}

has_migrations_verified_tag() {
  local expected="$1"
  [[ -n "$expected" ]] || return 1
  local actual=""
  if [[ "$DATABASE_MODE" == "managed" && -n "${PG_SERVER:-}" ]]; then
    actual="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query "tags.fdai_migrations_sha" -o tsv 2>/dev/null || true)"
    [[ "$actual" == "$expected" ]] && return 0
  fi
  actual="$(az group show -n "$RG" --query "tags.fdai_migrations_sha" -o tsv 2>/dev/null || true)"
  [[ "$actual" == "$expected" ]]
}

ACR_DATA_PLANE_UNREACHABLE=0
# A registry that was just reopened answers 403 from some of its servers for a while,
# even after a first request got through. Only then is a registry command repeated.
acr_retry() {
  local tries=1 n=1
  [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" == "1" ]] && tries="${ACR_RETRY_TRIES:-12}"
  until "$@"; do
    [[ "$n" -ge "$tries" ]] && return 1
    echo "[deploy-console-azure] The registry refused '$1 $2' (${n}/${tries}); trying again..." >&2
    n=$((n + 1))
    sleep "${ACR_RETRY_SLEEP:-10}"
  done
}
acr_has_tag() {
  [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" == "1" ]] && return 1
  local repo="$1" tag="$2"
  az acr repository show-tags -n "$ACR_NAME" --repository "$repo" \
    --query "[?@=='${tag}'] | [0]" -o tsv </dev/null 2>/dev/null | grep -qx "$tag"
}
# remember_core_image: the installed Core image by digest. A digest is read from the registry, so call it
# while the registry is open. CORE_IMAGE_REF stays empty when nothing pins the image.
CORE_IMAGE_REF=""
remember_core_image() {
  local ref digest
  [[ -z "$CORE_IMAGE_REF" ]] || return 0
  ref="$(application_image core-control-plane)" || return 0
  if [[ "$ref" != *@sha256:* ]]; then
    [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" != "1" ]] || return 0
    digest="$(az acr repository show -n "$ACR_NAME" --image "fdai-core-control-plane:${IMAGE_TAG}" --query digest -o tsv </dev/null 2>/dev/null || true)"
    [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || return 0
    ref="${ref%:*}@${digest}"
  fi
  CORE_IMAGE_REF="$ref"
}
# core_image_env < env array of the installed Console, or nothing : NAME=value line. The Core image carries
# the AKS observer, and the Console offers it for new observers. An unknown digest keeps the recorded image.
core_image_env() {
  local recorded
  recorded="$(jq -r '[.[]? | select(.name == "FDAI_CORE_IMAGE") | .value][0] // empty' 2>/dev/null || true)"
  [[ -z "${CORE_IMAGE_REF:-$recorded}" ]] || echo "FDAI_CORE_IMAGE=${CORE_IMAGE_REF:-$recorded}"
}
ACTIVATE_EXISTING=0
UPGRADE_EDITION_IN_PLACE=0
ATTACH_UPGRADE_PROFILE=0
WITH_LIFECYCLE_AGENT=0
LIFECYCLE_HUB_URL=""
LIFECYCLE_INSTALLATION_ID=""
LIFECYCLE_HUB_KEY_ID=""
LIFECYCLE_HUB_PUBLIC_KEY_B64=""
VERIFIED_INSTALL_RELEASE=""
REGISTERED_INSTALLATION=""

WORK=""
TEMP_FILES=()
TEMP_FW_PG_RG=""
TEMP_FW_PG_SERVER=""
CLEANUP_AKS_MIGRATE_OBJECTS=0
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
  fdai_step_stop
  if [[ "${CLEANUP_AKS_MIGRATE_OBJECTS:-0}" == "1" ]] && command -v kubectl >/dev/null 2>&1; then
    kubectl -n "${K8S_NAMESPACE:-fdai}" delete job fdai-pg-migrate --ignore-not-found >/dev/null 2>&1 || true
    kubectl -n "${K8S_NAMESPACE:-fdai}" delete configmap fdai-pg-migration-sql --ignore-not-found >/dev/null 2>&1 || true
    kubectl -n "${K8S_NAMESPACE:-fdai}" delete secret fdai-pg-migrate-secret --ignore-not-found >/dev/null 2>&1 || true
    CLEANUP_AKS_MIGRATE_OBJECTS=0
  fi
  if [[ "${CLEANUP_AKS_KV_CHECK:-0}" == "1" ]]; then
    fdai_kv_aks_probe_stop "${K8S_NAMESPACE:-fdai}"
    CLEANUP_AKS_KV_CHECK=0
  fi
  if [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" == "1" && -n "${RESTORE_ACR_RG:-}" && -n "${RESTORE_ACR_NAME:-}" ]]; then
    az acr update -g "$RESTORE_ACR_RG" -n "$RESTORE_ACR_NAME" --public-network-enabled false --allow-trusted-services true -o none >/dev/null 2>&1 || true
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
  if [[ -n "$TEMP_FW_PG_RG" && -n "$TEMP_FW_PG_SERVER" ]]; then
    az postgres flexible-server firewall-rule delete \
      -g "$TEMP_FW_PG_RG" -s "$TEMP_FW_PG_SERVER" -n temp-migrate --yes >/dev/null 2>&1 || true
    TEMP_FW_PG_RG=""
    TEMP_FW_PG_SERVER=""
  fi
  # After the steps that close temporary access.
  fdai_net_probe_abort "$rc"
  # A stopped run has only a few seconds, so only a failed run reads the resources.
  if [[ "$rc" -ne 0 && "$rc" -lt 128 && "${DRY_RUN:-0}" != "1" && "${_RUN_FACTS_DONE:-0}" != "1" && "${_RUN_FACTS_READY:-0}" == "1" ]]; then
    report_run_state
  fi
  for tf in "${TEMP_FILES[@]}"; do
    [[ -n "$tf" && -e "$tf" ]] && rm -rf "$tf"
  done
  if [[ -n "$WORK" && -d "$WORK" ]]; then
    rm -rf "$WORK"
  fi
  fdai_release_install_lock
  exit "$rc"
}
trap 'cleanup_resources $?' EXIT
trap 'cleanup_resources 130' INT
trap 'cleanup_resources 143' TERM

# Azure copies published images server-side, so only an image that this machine pushes needs the
# registry. Without a release version, a rerun also reads the installed one from the registry's tags.
acr_ops_need_data_plane() {
  [[ "${BUILD_FROM_SOURCE:-0}" -eq 1 || "${PUBLISH_RELEASE_HUB:-0}" -eq 1 ]] && return 0
  [[ -n "${SOURCE_ACR:-}${SOURCE_REGISTRY:-}" ]] && return 1
  [[ -z "${RELEASE_HUB_URL:-}" ]] && return 0
  [[ -z "${RELEASE_VERSION:-}" && "${IMAGE_TAG_EXPLICIT:-0}" -eq 0 && "${_ACR_EXISTED_BEFORE:-0}" -eq 1 ]]
}

# Pass "push" when an image must be pushed from this machine.
temporarily_allow_acr_public_for_ops() {
  [[ -n "${ACR_RG:-}" && -n "${ACR_NAME:-}" ]] || return 0
  # Probe ACR data-plane first (with stdin closed so 403 never prompts for Username:).
  # If already reachable (public ACR or VNet/Private DNS path), never toggle publicNetworkAccess
  # so strict Azure Policy denying publicNetworkAccess=Enabled is never violated.
  if az acr repository list -n "$ACR_NAME" -o none </dev/null >/dev/null 2>&1; then
    ACR_DATA_PLANE_UNREACHABLE=0
    if [[ "${NETWORK_MODE:-public}" != "public" ]]; then
      local _cur_pna_open
      _cur_pna_open="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv </dev/null 2>/dev/null || echo Enabled)"
      if [[ "${_cur_pna_open,,}" != "disabled" ]]; then
        RESTORE_ACR_PRIVATE_ON_EXIT=1
        RESTORE_ACR_RG="$ACR_RG"
        RESTORE_ACR_NAME="$ACR_NAME"
      fi
    fi
    return 0
  fi
  local cur_pub
  cur_pub="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv </dev/null 2>/dev/null || echo Enabled)"
  if [[ "${cur_pub,,}" == "disabled" ]]; then
    if [[ "${1:-}" != "push" ]] && ! acr_ops_need_data_plane; then
      ACR_DATA_PLANE_UNREACHABLE=1
      echo "[deploy-console-azure] Private ACR '${ACR_NAME}' stays closed: Azure copies the release images into it server-side."
      return 0
    fi
    echo "[deploy-console-azure] Private ACR '${ACR_NAME}' data-plane is not directly reachable; attempting temporary public access (will re-lock automatically)..."
    local _pub_err="" _pub_rc=0
    set +e
    ACR_LOCKED=0
    # Azure sets the firewall to Deny when it turns public access off, so both settings must change.
    _pub_err="$(az acr update -g "$ACR_RG" -n "$ACR_NAME" --public-network-enabled true --default-action Allow -o none </dev/null 2>&1)"
    _pub_rc=$?
    set -e
    if [[ "$_pub_rc" -ne 0 ]]; then
      ACR_DATA_PLANE_UNREACHABLE=1
      echo "[deploy-console-azure] NOTE: Temporary public access on private ACR '${ACR_NAME}' was blocked (likely Azure Policy or RBAC: ${_pub_err%%$'\n'*}); continuing in strict private-only ARM import mode (az acr import runs server-side without public access)." >&2
      return 0
    fi
    RESTORE_ACR_PRIVATE_ON_EXIT=1
    RESTORE_ACR_RG="$ACR_RG"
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

validate_entra_client_secret() {
  fdai_validate_entra_client_secret "$@"
}

restore_acr_private_if_temporarily_opened() {
  if [[ "${RESTORE_ACR_PRIVATE_ON_EXIT:-0}" == "1" && -n "${RESTORE_ACR_RG:-}" && -n "${RESTORE_ACR_NAME:-}" ]]; then
    echo "[deploy-console-azure] Re-locking private ACR '${RESTORE_ACR_NAME}' (--public-network-enabled false --allow-trusted-services true)..."
    az acr update -g "$RESTORE_ACR_RG" -n "$RESTORE_ACR_NAME" --public-network-enabled false --allow-trusted-services true -o none
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
}

pick_free_subnet_26_in_vnet() {
  local vnet_cidr="$1" existing_list="$2" preferred="$3"
  local vnet_start vnet_end
  read -r vnet_start vnet_end <<<"$(cidr_to_range_loose "$vnet_cidr")"
  local cand_overlap=0 ex
  if [[ -n "$preferred" ]]; then
    while IFS= read -r ex; do
      [[ -z "$ex" ]] && continue
      if cidrs_overlap "$preferred" "$ex"; then
        cand_overlap=1
        break
      fi
    done <<<"$existing_list"
    if [[ "$cand_overlap" -eq 0 ]]; then
      printf '%s\n' "$preferred"
      return 0
    fi
  fi
  local cur=$(( (vnet_start + 63) & ~63 ))
  while (( cur + 63 <= vnet_end )); do
    local cand="$(int_to_ipv4 "$cur")/26"
    cand_overlap=0
    while IFS= read -r ex; do
      [[ -z "$ex" ]] && continue
      if cidrs_overlap "$cand" "$ex"; then
        cand_overlap=1
        break
      fi
    done <<<"$existing_list"
    if [[ "$cand_overlap" -eq 0 ]]; then
      printf '%s\n' "$cand"
      return 0
    fi
    cur=$(( cur + 64 ))
  done
  return 1
}

validate_safe_slug() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,89}$ ]]; then
    echo "ERROR: invalid ${label} '${val}' (allowed: [A-Za-z0-9._-], 1..90 chars)" >&2
    exit 2
  fi
}

validate_vnet_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9]([A-Za-z0-9._-]{0,62}[A-Za-z0-9])?$ ]]; then
    echo "ERROR: invalid ${label} '${val}' (1..64 chars, start/end with [A-Za-z0-9], allowed: [A-Za-z0-9._-])" >&2
    exit 2
  fi
}

# The account name is also the start of a public DNS name, so it is stricter than Azure itself.
validate_ai_account_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[a-z0-9][a-z0-9-]{1,54}[a-z0-9]$ ]]; then
    echo "ERROR: invalid ${label} '${val}' (3..56 lowercase letters, digits and hyphens; start and end with a letter or digit)" >&2
    exit 2
  fi
}

validate_azure_resource_group() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9._()-]{0,89}$ || "$val" == *. || "$val" == *..* ]]; then
    echo "ERROR: invalid ${label} '${val}' (must start with [A-Za-z0-9], 1..90 chars of [A-Za-z0-9._()-], no trailing '.' or '..')" >&2
    exit 2
  fi
}

# Reads OBSERVE_TARGETS ("<subscription>" or "<subscription>/<resource group>", separated by commas) into
# OBSERVE_TARGET_LIST. A resource group of a subscription that is selected as a whole is left out.
OBSERVE_TARGET_LIST=()
parse_observe_targets() {
  local raw item sub group items=() whole=" " seen=" "
  IFS=',' read -r -a items <<<"$OBSERVE_TARGETS"
  for raw in "${items[@]}"; do
    item="${raw//[[:space:]]/}"
    if [[ -n "$item" && "$item" != */* ]]; then whole+="${item,,} "; fi
  done
  for raw in "${items[@]}"; do
    item="${raw//[[:space:]]/}"
    [[ -n "$item" ]] || continue
    sub="${item%%/*}"; sub="${sub,,}"
    if ! fdai_is_guid "$sub"; then
      echo "ERROR: invalid --observe-targets '${item}' (expected <subscription ID> or <subscription ID>/<resource group>)" >&2
      exit 2
    fi
    if [[ "$item" == */* ]]; then
      group="${item#*/}"
      validate_azure_resource_group "--observe-targets" "$group"
      [[ "$whole" == *" ${sub} "* ]] && continue
      item="${sub}/${group}"
    else
      item="$sub"
    fi
    [[ "$seen" == *" ${item,,} "* ]] && continue
    seen+="${item,,} "
    OBSERVE_TARGET_LIST+=("$item")
  done
  if [[ "${#OBSERVE_TARGET_LIST[@]}" -eq 0 || "${#OBSERVE_TARGET_LIST[@]}" -gt 100 ]]; then
    echo "ERROR: --observe-scope selected needs 1 to 100 subscriptions or resource groups in --observe-targets." >&2
    exit 2
  fi
  OBSERVE_TARGETS="$(IFS=','; printf '%s' "${OBSERVE_TARGET_LIST[*]}")"
}

validate_azure_region() {
  local val="$1"
  if [[ ! "$val" =~ ^[a-z0-9]{3,40}$ ]]; then
    echo "ERROR: invalid --region '${val}' (expected lowercase Azure region slug)" >&2
    exit 2
  fi
  if ! azure_region_short "$val" >/dev/null; then
    echo "ERROR: --region '${val}' is not in the reviewed Microsoft CAF Azure region table" >&2
    exit 2
  fi
}

# Canonical Microsoft CAF Azure public-region short token table (synchronized with fdai-contracts::azure_naming).
azure_region_short() {
  case "${1,,}" in
    australiaeast) printf '%s\n' "aue" ;;
    australiacentral) printf '%s\n' "auc" ;;
    australiacentral2) printf '%s\n' "auc2" ;;
    australiasoutheast) printf '%s\n' "ause" ;;
    austriaeast) printf '%s\n' "ate" ;;
    belgiumcentral) printf '%s\n' "bec" ;;
    brazilsouth) printf '%s\n' "brs" ;;
    brazilsoutheast) printf '%s\n' "brse" ;;
    canadacentral) printf '%s\n' "cac" ;;
    canadaeast) printf '%s\n' "cae" ;;
    centralindia) printf '%s\n' "cin" ;;
    centralus) printf '%s\n' "cus" ;;
    chilecentral) printf '%s\n' "clc" ;;
    eastasia) printf '%s\n' "ea" ;;
    eastus) printf '%s\n' "eus" ;;
    eastus2) printf '%s\n' "eus2" ;;
    francecentral) printf '%s\n' "frc" ;;
    francesouth) printf '%s\n' "frs" ;;
    germanynorth) printf '%s\n' "gn" ;;
    germanywestcentral) printf '%s\n' "gwc" ;;
    indonesiacentral) printf '%s\n' "idc" ;;
    israelcentral) printf '%s\n' "ilc" ;;
    italynorth) printf '%s\n' "itn" ;;
    japaneast) printf '%s\n' "jpe" ;;
    japanwest) printf '%s\n' "jpw" ;;
    koreacentral) printf '%s\n' "krc" ;;
    koreasouth) printf '%s\n' "krs" ;;
    malaysiawest) printf '%s\n' "myw" ;;
    mexicocentral) printf '%s\n' "mxc" ;;
    newzealandnorth) printf '%s\n' "nzn" ;;
    northcentralus) printf '%s\n' "ncus" ;;
    northeurope) printf '%s\n' "neu" ;;
    norwayeast) printf '%s\n' "nwe" ;;
    norwaywest) printf '%s\n' "nww" ;;
    polandcentral) printf '%s\n' "plc" ;;
    qatarcentral) printf '%s\n' "qac" ;;
    southafricanorth) printf '%s\n' "san" ;;
    southafricawest) printf '%s\n' "saw" ;;
    southcentralus) printf '%s\n' "scus" ;;
    southeastasia) printf '%s\n' "sea" ;;
    southindia) printf '%s\n' "sin" ;;
    spaincentral) printf '%s\n' "spc" ;;
    swedencentral) printf '%s\n' "swc" ;;
    switzerlandnorth) printf '%s\n' "swn" ;;
    switzerlandwest) printf '%s\n' "sww" ;;
    taiwannorth) printf '%s\n' "twn" ;;
    uaecentral) printf '%s\n' "uac" ;;
    uaenorth) printf '%s\n' "uan" ;;
    uksouth) printf '%s\n' "uks" ;;
    ukwest) printf '%s\n' "ukw" ;;
    westcentralus) printf '%s\n' "wcus" ;;
    westeurope) printf '%s\n' "weu" ;;
    westindia) printf '%s\n' "win" ;;
    westus) printf '%s\n' "wus" ;;
    westus2) printf '%s\n' "wus2" ;;
    westus3) printf '%s\n' "wus3" ;;
    *) return 1 ;;
  esac
}

validate_caf_rg() {
  local label="$1" val="$2"
  validate_azure_resource_group "$label" "$val"
  if [[ "$ALLOW_CUSTOM_NAMING" != "1" && ! "${val,,}" =~ ^rg- ]]; then
    echo "ERROR: ${label} '${val}' must follow Microsoft CAF prefix 'rg-' (or pass --allow-custom-naming)" >&2
    exit 2
  fi
}

validate_caf_acr() {
  local val="$1"
  if [[ "$ALLOW_CUSTOM_NAMING" == "1" ]]; then
    if [[ ! "$val" =~ ^[a-z0-9]{5,50}$ ]]; then
      echo "ERROR: --acr-name '${val}' must be 5..50 lowercase alphanumeric characters (Azure ARM rule)" >&2
      exit 2
    fi
  elif [[ ! "$val" =~ ^cr[a-z0-9]{3,48}$ ]]; then
    echo "ERROR: --acr-name '${val}' must follow Microsoft CAF prefix 'cr' (5..50 lowercase alphanumeric, or pass --allow-custom-naming)" >&2
    exit 2
  fi
}

validate_caf_storage_account() {
  local val="$1"
  if [[ "$ALLOW_CUSTOM_NAMING" == "1" ]]; then
    if [[ ! "$val" =~ ^[a-z0-9]{3,24}$ ]]; then
      echo "ERROR: --storage-account '${val}' must be 3..24 lowercase alphanumeric characters (Azure ARM rule)" >&2
      exit 2
    fi
  elif [[ ! "$val" =~ ^st[a-z0-9]{1,22}$ ]]; then
    echo "ERROR: --storage-account '${val}' must follow Microsoft CAF prefix 'st' (3..24 lowercase alphanumeric, or pass --allow-custom-naming)" >&2
    exit 2
  fi
}

validate_caf_aks() {
  local val="$1"
  if [[ "$ALLOW_CUSTOM_NAMING" == "1" ]]; then
    if [[ ! "$val" =~ ^[A-Za-z0-9]([A-Za-z0-9_-]{0,61}[A-Za-z0-9])?$ ]]; then
      echo "ERROR: --aks-cluster '${val}' must be 1..63 chars ([A-Za-z0-9_-], start/end alphanumeric)" >&2
      exit 2
    fi
  elif [[ ! "${val,,}" =~ ^aks-[a-z0-9][a-z0-9_-]{0,58}$ ]]; then
    echo "ERROR: --aks-cluster '${val}' must follow Microsoft CAF prefix 'aks-' (1..63 chars, or pass --allow-custom-naming)" >&2
    exit 2
  fi
}

validate_arm_aca_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[a-z][a-z0-9-]{0,30}[a-z0-9]$ || "$val" == *--* ]]; then
    echo "ERROR: ${label} '${val}' must be 2..32 lowercase [a-z0-9-], start with a letter, end with alphanumeric, no '--'" >&2
    exit 2
  fi
}

validate_arm_pg_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$ ]]; then
    echo "ERROR: ${label} '${val}' must be 3..63 lowercase [a-z0-9-], start/end alphanumeric" >&2
    exit 2
  fi
}

validate_arm_subnet_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9]([A-Za-z0-9._-]{0,78}[A-Za-z0-9])?$ ]]; then
    echo "ERROR: ${label} '${val}' must be 1..80 chars ([A-Za-z0-9._-], start/end alphanumeric)" >&2
    exit 2
  fi
}

validate_arm_uami_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9_-]{2,127}$ ]]; then
    echo "ERROR: ${label} '${val}' must be 3..128 chars ([A-Za-z0-9_-], start alphanumeric)" >&2
    exit 2
  fi
}

validate_arm_law_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9-]{2,61}[A-Za-z0-9]$ ]]; then
    echo "ERROR: ${label} '${val}' must be 4..63 chars ([A-Za-z0-9-], start/end alphanumeric)" >&2
    exit 2
  fi
}

validate_arm_aks_nodepool_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[a-z][a-z0-9]{0,11}$ ]]; then
    echo "ERROR: ${label} '${val}' must be 1..12 lowercase alphanumeric chars starting with a letter (AKS Linux node pool rule)" >&2
    exit 2
  fi
}

validate_arm_storage_share_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$ || "$val" == *--* ]]; then
    echo "ERROR: ${label} '${val}' must be 3..63 lowercase [a-z0-9-], start/end alphanumeric, no '--'" >&2
    exit 2
  fi
}

validate_arm_key_vault_name() {
  local label="$1" val="$2"
  if ! fdai_kv_name_is_valid "$val"; then
    echo "ERROR: ${label} '${val}' must be 3..24 chars ([A-Za-z0-9-], start with a letter, end alphanumeric, no '--')" >&2
    exit 2
  fi
}

validate_arm_psc_name() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,62}[A-Za-z0-9]$ ]]; then
    echo "ERROR: ${label} '${val}' must be 2..64 chars ([A-Za-z0-9._-], start/end alphanumeric)" >&2
    exit 2
  fi
}

validate_arm_entra_app_name() {
  local label="$1" val="$2"
  if [[ -z "$val" || ${#val} -gt 120 || "$val" =~ [[:cntrl:]] ]]; then
    echo "ERROR: ${label} '${val}' must be 1..120 printable characters" >&2
    exit 2
  fi
}

validate_naming_token() {
  local label="$1" val="$2" max_len="$3" allow_hyphen="$4"
  local low="${val,,}"
  if [[ -z "$low" ]]; then return 0; fi
  if (( ${#low} > max_len )) || [[ "$low" == -* || "$low" == *- || "$low" == *--* ]]; then
    echo "ERROR: invalid ${label} '${val}' (max ${max_len} chars, no leading/trailing/double '-')" >&2
    exit 2
  fi
  if [[ "$allow_hyphen" == "1" ]]; then
    [[ "$low" =~ ^[a-z0-9-]+$ ]] || { echo "ERROR: invalid ${label} '${val}' (lowercase [a-z0-9-] only)" >&2; exit 2; }
  else
    [[ "$low" =~ ^[a-z0-9]+$ ]] || { echo "ERROR: invalid ${label} '${val}' (lowercase [a-z0-9] only)" >&2; exit 2; }
  fi
}

validate_positive_int() {
  local label="$1" val="$2"
  if [[ ! "$val" =~ ^[1-9][0-9]*$ ]]; then
    echo "ERROR: invalid ${label} '${val}' (expected positive integer)" >&2
    exit 2
  fi
}

validate_k8s_namespace() {
  local val="$1"
  if [[ ! "$val" =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]]; then
    echo "ERROR: invalid --k8s-namespace '${val}' (expected DNS-1123 lowercase label)" >&2
    exit 2
  fi
}

# Pure-shell RFC 4122 UUIDv5 (DNS namespace 6ba7b810-9dad-11d1-80b4-00c04fd430c8)
uuid5_dns() {
  local name="$1"
  local h
  h="$( (printf '\x6b\xa7\xb8\x10\x9d\xad\x11\xd1\x80\xb4\x00\xc0\x4f\xd4\x30\xc8'; printf '%s' "$name") | sha1sum | awk '{print $1}' )"
  local time_low="${h:0:8}"
  local time_mid="${h:8:4}"
  local time_hi="5${h:13:3}"
  local clk_hi_hex=$(( (0x${h:16:2} & 0x3f) | 0x80 ))
  local clk_hi
  clk_hi="$(printf '%02x' "$clk_hi_hex")"
  local clk_low="${h:18:2}"
  local node="${h:20:12}"
  printf '%s-%s-%s-%s%s-%s\n' "$time_low" "$time_mid" "$time_hi" "$clk_hi" "$clk_low" "$node"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --runtime|-r) RUNTIME="$2"; shift 2 ;;
    --database|--db-mode|-d) DATABASE_MODE="$2"; shift 2 ;;
    --subscription|-s) SUBSCRIPTION_ID="$2"; shift 2 ;;
    --resource-group|-g) RG="$2"; shift 2 ;;
    --region|-l) REGION="$2"; shift 2 ;;
    --acr-name) ACR_NAME="$2"; shift 2 ;;
    --entra-app-name) ENTRA_APP_NAME="$2"; shift 2 ;;
    --entra-app-id)
      if [[ ! "$2" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]]; then
        echo "ERROR: --entra-app-id must be a valid UUID (got: $2)" >&2
        exit 2
      fi
      ENTRA_APP_ID="$2"
      shift 2
      ;;
    --console-owner)
      if [[ ! "$2" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ && ! "$2" =~ ^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$ ]]; then
        echo "ERROR: --console-owner must be an Entra user Object ID (UUID) or email/UPN (got: $2)" >&2
        exit 2
      fi
      CONSOLE_OWNER="$2"
      shift 2
      ;;
    --custom-domain) CUSTOM_DOMAIN="$2"; shift 2 ;;
    --dns-rg) DNS_RG="$2"; shift 2 ;;
    --dns-zone) DNS_ZONE="$2"; shift 2 ;;
    --pg-server) EXISTING_PG_SERVER="$2"; shift 2 ;;
    --pg-rg) EXISTING_PG_RG="$2"; shift 2 ;;
    --no-allow-azure-services) ALLOW_AZURE_SERVICES_FIREWALL=0; shift ;;
    --storage-account) STORAGE_ACCOUNT="$2"; shift 2 ;;
    --storage-share) STORAGE_SHARE="$2"; shift 2 ;;
    --storage-type) STORAGE_TYPE="$2"; shift 2 ;;
    --ephemeral-db) EPHEMERAL_DB=1; shift ;;
    --vnet-name) VNET_NAME_OVERRIDE="$2"; shift 2 ;;
    --vnet-cidr) VNET_CIDR="$2"; VNET_CIDR_EXPLICIT=1; shift 2 ;;
    --network-mode) NETWORK_MODE="${2,,}"; shift 2 ;;
    --egress-mode) EGRESS_MODE="${2,,}"; shift 2 ;;
    --hub-vnet-id) NET_HUB_VNET_ID="$2"; shift 2 ;;
    --egress-next-hop-ip) EGRESS_NEXT_HOP_IP="$2"; shift 2 ;;
    --hub-peering-name) NET_HUB_PEERING_NAME="$2"; shift 2 ;;
    --fdai-peering-name) NET_FDAI_PEERING_NAME="$2"; shift 2 ;;
    --prepare-network) PREPARE_NETWORK=1; shift ;;
    --observe-scope) OBSERVE_SCOPE="${2,,}"; shift 2 ;;
    --observe-management-group) OBSERVE_MANAGEMENT_GROUP="$2"; shift 2 ;;
    --observe-rgs) OBSERVE_RGS="$2"; shift 2 ;;
    --observe-targets) OBSERVE_TARGETS="$2"; shift 2 ;;
    --ai-model) AI_MODEL_MODE="${2,,}"; shift 2 ;;
    --ai-account-name) AI_ACCOUNT_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-ai-name) PE_AI_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --no-mandatory-monitoring) MANDATORY_MONITORING=0; shift ;;
    --no-m365-mail-app) M365_MAIL_APP=0; shift ;;
    --no-mail-logic-app) MAIL_LOGIC_APP=0; shift ;;
    --account-photo) ACCOUNT_PHOTO="graph"; shift ;;
    --observer-relay) OBSERVER_RELAY="${2,,}"; shift 2 ;;
    --account-org-name) ACCOUNT_ORG_NAME="arm"; shift ;;
    --no-account-org-name) ACCOUNT_ORG_NAME=""; shift ;;
    --org-display-name) ORG_DISPLAY_NAME="$2"; shift 2 ;;
    --private-dns-mode) PRIVATE_DNS_MODE="${2,,}"; shift 2 ;;
    --private-dns-rg) PRIVATE_DNS_RG="$2"; shift 2 ;;
    --skip-dns-vnet-link) SKIP_DNS_VNET_LINK=1; shift ;;
    --subnet-nsg-id) SUBNET_NSG_ID="$2"; shift 2 ;;
    --no-auto-subnet-nsg) AUTO_SUBNET_NSG=0; shift ;;
    --aks-disable-local-accounts) AKS_DISABLE_LOCAL_ACCOUNTS=1; shift ;;
    --pg-entra-auth) PG_ENTRA_AUTH=1; shift ;;
    --private-law-access) PRIVATE_LAW_ACCESS=1; shift ;;
    --console-allowed-cidrs) CONSOLE_ALLOWED_CIDRS="$2"; shift 2 ;;
    --pe-acr-name) PE_ACR_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-acr-psc-name) PE_ACR_PSC_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --dns-link-acr-name) DNS_LINK_ACR_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-pg-name) PE_PG_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-pg-psc-name) PE_PG_PSC_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --dns-link-pg-name) DNS_LINK_PG_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --key-vault-name) KEY_VAULT_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-kv-name) PE_KV_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-kv-psc-name) PE_KV_PSC_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --dns-link-kv-name) DNS_LINK_KV_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --key-vault-purge-protection) KEY_VAULT_PURGE_PROTECTION=1; shift ;;
    --allow-custom-naming) ALLOW_CUSTOM_NAMING=1; shift ;;
    --naming-org) NAMING_ORG="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-system) NAMING_SYSTEM="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-workload) NAMING_WORKLOAD="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-mgmt) NAMING_MGMT="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-zone) NAMING_ZONE="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-prefix) NAMING_PREFIX="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-postfix) NAMING_POSTFIX="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --naming-type-codes) NAMING_TYPE_CODES="${2,,}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --env-name) ENV_NAME_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --law-name) LAW_NAME_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --appi-name) APPI_NAME_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --law-retention-days) LAW_RETENTION_DAYS="$2"; shift 2 ;;
    --law-daily-quota-gb) LAW_DAILY_QUOTA_GB="$2"; shift 2 ;;
    --mode) DEPLOYMENT_MODE="${2,,}"; shift 2 ;;
    --subnet-aca-name) SUBNET_ACA_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --subnet-pe-name) SUBNET_PE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --subnet-aks-name) SUBNET_AKS_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --subnet-probe-name) SUBNET_PROBE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pg-server-name) PG_SERVER_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --uami-console-name) UAMI_CONSOLE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --uami-operator-name) UAMI_OPERATOR_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --uami-core-name) UAMI_CORE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --uami-agent-name) UAMI_AGENT_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --ca-console-name) CA_CONSOLE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --ca-operator-name) CA_OPERATOR_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --ca-core-name) CA_CORE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --ca-postgres-name) CA_POSTGRES_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --caj-migrate-name) CAJ_MIGRATE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-file-name) PE_FILE_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --pe-psc-name) PE_FILE_PSC_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --dns-link-name) PRIVATE_DNS_LINK_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --aks-node-rg) AKS_NODE_RG_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --aks-nodepool-name) AKS_NODEPOOL_OVERRIDE="$2"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --preview-names) PREVIEW_NAMES=1; shift ;;
    --yes|-y) AUTO_APPROVE_NAMES=1; shift ;;
    --aks-cluster) AKS_CLUSTER="$2"; shift 2 ;;
    --aks-node-count) AKS_NODE_COUNT="$2"; shift 2 ;;
    --aks-vm-size) AKS_VM_SIZE="$2"; shift 2 ;;
    --aks-service-type) AKS_SERVICE_TYPE="$2"; shift 2 ;;
    --allow-insecure-aks-lb) ALLOW_INSECURE_AKS_LB=1; shift ;;
    --k8s-namespace) K8S_NAMESPACE="$2"; shift 2 ;;
    --image-tag) IMAGE_TAG="$2"; IMAGE_TAG_EXPLICIT=1; shift 2 ;;
    --release-version) RELEASE_VERSION="$2"; shift 2 ;;
    --publish-release-hub) PUBLISH_RELEASE_HUB=1; shift ;;
    --edition) EDITION="$2"; shift 2 ;;
    --upgrade-edition) EDITION="$2"; UPGRADE_EDITION_IN_PLACE=1; shift 2 ;;
    --attach-upgrade-profile) ATTACH_UPGRADE_PROFILE=1; shift ;;
    --with-lifecycle-agent) WITH_LIFECYCLE_AGENT=1; shift ;;
    --allow-unpinned-agent) ALLOW_UNPINNED_AGENT=1; shift ;;
    --allow-pg-downgrade) ALLOW_PG_DOWNGRADE=1; shift ;;
    --lifecycle-hub-url) LIFECYCLE_HUB_URL="$2"; shift 2 ;;
    --lifecycle-installation-id) LIFECYCLE_INSTALLATION_ID="$2"; shift 2 ;;
    --lifecycle-hub-key-id) LIFECYCLE_HUB_KEY_ID="$2"; shift 2 ;;
    --lifecycle-hub-public-key-b64) LIFECYCLE_HUB_PUBLIC_KEY_B64="$2"; shift 2 ;;
    --default-lang) DEFAULT_LANG="$2"; shift 2 ;;
    --stencil-profile) STENCIL_PROFILE="$2"; shift 2 ;;
    --release-hub-url) RELEASE_HUB_URL="$2"; shift 2 ;;
    --installation-report) fdai_installation_report_option "${2:-}" || exit 2; shift 2 ;;
    --enroll-serial-stdin|--activate-existing-serial-stdin)
      if [[ $# -lt 2 || -z "$2" ]]; then
        echo "ERROR: the serial operation requires the approved tenant ID." >&2
        exit 2
      fi
      if [[ "$1" == "--activate-existing-serial-stdin" ]]; then ACTIVATE_EXISTING=1; fi
      ENROLLMENT_TENANT="$2"; shift 2 ;;
    --channel) RELEASE_CHANNEL="$2"; shift 2 ;;
    --source-acr) SOURCE_ACR="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    --build-from-source) BUILD_FROM_SOURCE=1; shift ;;
    --no-verify-live) VERIFY_LIVE=0; shift ;;
    --resume-from) RESUME_FROM="$2"; shift 2 ;;
    --force-reconcile) FORCE_RECONCILE=1; shift ;;
    --tag) append_azure_tag_pair "${2:-}"; shift 2 ;;
    --tags) append_azure_tags_list "${2:-}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      sed -n '2,29p' "$0"
      exit 0
      ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

case "$RUNTIME" in
  aca|container-apps) RUNTIME="aca" ;;
  aks) RUNTIME="aks" ;;
  *)
    echo "ERROR: --runtime must be 'aca' (or 'container-apps') or 'aks', got '${RUNTIME}'" >&2
    exit 2
    ;;
esac

case "$DATABASE_MODE" in
  managed|postgres-flex) DATABASE_MODE="managed" ;;
  self-hosted|postgres-aks|postgres-aca) DATABASE_MODE="self-hosted" ;;
  *)
    echo "ERROR: --database must be 'managed' (or 'postgres-flex') or 'self-hosted' (or 'postgres-aks'/'postgres-aca'), got '${DATABASE_MODE}'" >&2
    exit 2
    ;;
esac
[[ -n "$VNET_NAME_OVERRIDE" ]] && validate_vnet_name "--vnet-name" "$VNET_NAME_OVERRIDE"
finalize_azure_tag_args
if [[ -n "$RESUME_FROM" ]]; then
  RESUME_FROM="${RESUME_FROM,,}"
  if ! RESUME_FROM_INDEX="$(deploy_stage_index "$RESUME_FROM")"; then
    echo "ERROR: unsupported --resume-from stage '${RESUME_FROM}' (allowed: ${DEPLOY_STAGE_ORDER[*]})" >&2
    exit 2
  fi
fi
# Zero-Python IPv4 CIDR arithmetic helpers (pure Bash).
int_to_ipv4() {
  local v="$1"
  printf '%d.%d.%d.%d\n' $(( (v >> 24) & 255 )) $(( (v >> 16) & 255 )) $(( (v >> 8) & 255 )) $(( v & 255 ))
}

cidr_to_range_loose() {
  local raw="$1" o1 o2 o3 o4 prefix val mask start end
  [[ "$raw" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})/([0-9]{1,2})$ ]] || return 1
  o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}" prefix="${BASH_REMATCH[5]}"
  (( 10#$o1 <= 255 && 10#$o2 <= 255 && 10#$o3 <= 255 && 10#$o4 <= 255 && 10#$prefix >= 1 && 10#$prefix <= 32 )) || return 1
  val=$(( (10#$o1 << 24) | (10#$o2 << 16) | (10#$o3 << 8) | 10#$o4 ))
  mask=$(( (0xFFFFFFFF << (32 - 10#$prefix)) & 0xFFFFFFFF ))
  start=$(( val & mask ))
  end=$(( start | ((~mask) & 0xFFFFFFFF) ))
  printf '%u %u\n' "$start" "$end"
}

cidrs_overlap() {
  local r1 r2 s1 e1 s2 e2
  r1="$(cidr_to_range_loose "$1" 2>/dev/null)" || return 1
  r2="$(cidr_to_range_loose "$2" 2>/dev/null)" || return 1
  read -r s1 e1 <<<"$r1"
  read -r s2 e2 <<<"$r2"
  (( s1 <= e2 && s2 <= e1 ))
}

# Split a VNet CIDR into the ACA infrastructure subnet (first /26) and the
# private-endpoint subnet (second /26). Fails closed on a malformed, non-private,
# non-canonical (host bits set), or out-of-range (< /25 or > /16) CIDR.
set_vnet_subnets() {
  local raw="$1" o1 o2 o3 o4 prefix val mask
  if ! [[ "$raw" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})/([0-9]{1,2})$ ]]; then
    echo "ERROR: --vnet-cidr must be a private IPv4 CIDR between /16 and /25, got '$raw'" >&2
    exit 2
  fi
  o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}" prefix="${BASH_REMATCH[5]}"
  for part in "$o1" "$o2" "$o3" "$o4" "$prefix"; do
    if [[ "$part" =~ ^0[0-9] ]]; then
      echo "ERROR: --vnet-cidr must not contain leading zeros, got '$raw'" >&2
      exit 2
    fi
  done
  if ! (( 10#$o1 <= 255 && 10#$o2 <= 255 && 10#$o3 <= 255 && 10#$o4 <= 255 && 10#$prefix >= 16 && 10#$prefix <= 25 )); then
    echo "ERROR: --vnet-cidr must be a private IPv4 CIDR between /16 and /25, got '$raw'" >&2
    exit 2
  fi
  if ! (( 10#$o1 == 10 || (10#$o1 == 172 && 10#$o2 >= 16 && 10#$o2 <= 31) || (10#$o1 == 192 && 10#$o2 == 168) )); then
    echo "ERROR: --vnet-cidr must be a private IPv4 CIDR between /16 and /25, got '$raw'" >&2
    exit 2
  fi
  val=$(( (10#$o1 << 24) | (10#$o2 << 16) | (10#$o3 << 8) | 10#$o4 ))
  mask=$(( (0xFFFFFFFF << (32 - 10#$prefix)) & 0xFFFFFFFF ))
  if (( (val & mask) != val )); then
    echo "ERROR: --vnet-cidr must be a canonical network address (no host bits set), got '$raw'" >&2
    exit 2
  fi
  VNET_ACA_PREFIX="$(int_to_ipv4 "$val")/26"
  VNET_PE_PREFIX="$(int_to_ipv4 $(( val + 64 )))/26"
  VNET_CIDR_PREFIX_LEN=$(( 10#$prefix ))
  if (( VNET_CIDR_PREFIX_LEN <= 24 )); then
    VNET_AKS_PREFIX="$(int_to_ipv4 "$val")/25"
    VNET_AKS_PE_PREFIX="$(int_to_ipv4 $(( val + 128 )))/26"
  else
    VNET_AKS_PREFIX="$raw"
    VNET_AKS_PE_PREFIX=""
  fi
}

# Resolve VNET_CIDR for VNet "$1":
# - If the VNet already exists in $RG: keep its existing prefix (fail closed if
#   an explicit --vnet-cidr conflicts with it).
# - Otherwise, if --vnet-cidr was given: validate and warn if it overlaps another
#   VNet/route in the subscription.
# - Otherwise: pick the first pool /24 that overlaps no VNet, peered remote range,
#   non-default route-table prefix, or non-default local host route.
resolve_vnet_cidr() {
  local name="$1" existing vnet_json c picked
  if [[ "${DRY_RUN:-0}" == "1" ]]; then
    if [[ "$VNET_CIDR_EXPLICIT" != "1" ]]; then
      VNET_CIDR="${VNET_POOL_DEFAULT%% *}"
    fi
    set_vnet_subnets "$VNET_CIDR"
    return 0
  fi
  existing="$(az network vnet show -g "$RG" -n "$name" --query 'addressSpace.addressPrefixes[0]' -o tsv 2>/dev/null || true)"
  if [[ -n "$existing" ]]; then
    if [[ "$VNET_CIDR_EXPLICIT" == "1" && "$existing" != "$VNET_CIDR" ]]; then
      echo "ERROR: existing VNet '${name}' in '${RG}' uses '${existing}', which does not match --vnet-cidr '${VNET_CIDR}'." >&2
      exit 2
    fi
    # Private modes report this in the network checks (fdai_net_gate).
    if [[ "$RUNTIME" == "aca" && "$NETWORK_INTERNAL" != "1" ]] && c="$(fdai_net_reserved "$existing")"; then
      echo "ERROR: existing VNet '${name}' in '${RG}' uses '${existing}', but Azure Container Apps reserves '${c}'. Delete the VNet or pass another --vnet-name." >&2
      exit 2
    fi
    VNET_CIDR="$existing"
    set_vnet_subnets "$VNET_CIDR"
    return 0
  fi
  if [[ "$VNET_CIDR_EXPLICIT" == "1" ]]; then
    set_vnet_subnets "$VNET_CIDR"
    vnet_json="$(az network vnet list --query '[].{l:addressSpace.addressPrefixes,p:virtualNetworkPeerings[].remoteAddressSpace.addressPrefixes}' -o json --only-show-errors 2>/dev/null || echo '[]')"
    while IFS= read -r c; do
      [[ -z "$c" || "$c" == "0.0.0.0/0" ]] && continue
      if cidrs_overlap "$VNET_CIDR" "$c"; then
        echo "[deploy-console-azure] WARNING: explicit --vnet-cidr '${VNET_CIDR}' overlaps existing subscription/peered range '${c}'." >&2
        break
      fi
    done < <(jq -r '.. | strings' <<<"$vnet_json")
    return 0
  fi
  picked="$(fdai_net_pick_range "$RG" "$SUBSCRIPTION_ID" || true)"
  [[ -n "$picked" ]] || { echo "ERROR: no free /24 was found for the VNet; pass --vnet-cidr." >&2; exit 2; }
  VNET_CIDR="$picked"; set_vnet_subnets "$VNET_CIDR"
  echo "[deploy-console-azure] Selected VNet range ${VNET_CIDR} for ${name}."
}
if [[ "$VNET_CIDR_EXPLICIT" == "1" ]]; then
  set_vnet_subnets "$VNET_CIDR"
  if _reserved="$(fdai_net_reserved "$VNET_CIDR")"; then
    echo "ERROR: --vnet-cidr '${VNET_CIDR}' overlaps '${_reserved}', which Azure Container Apps and AKS reserve." >&2
    exit 2
  fi
fi
case "$STORAGE_TYPE" in
  NfsAzureFile|AzureFile) ;;
  *)
    echo "ERROR: --storage-type must be 'NfsAzureFile' or 'AzureFile', got '${STORAGE_TYPE}'" >&2
    exit 2
    ;;
esac

case "$AKS_SERVICE_TYPE" in
  ClusterIP|LoadBalancer) ;;
  *)
    echo "ERROR: --aks-service-type must be 'ClusterIP' (default) or 'LoadBalancer', got '${AKS_SERVICE_TYPE}'" >&2
    exit 2
    ;;
esac
case "$NETWORK_MODE" in
  public|private-backends|full-private) ;;
  *)
    echo "ERROR: --network-mode must be 'public', 'private-backends', or 'full-private', got '${NETWORK_MODE}'" >&2
    exit 2
    ;;
esac
fdai_net_validate_options "$NETWORK_MODE" || exit 2
# Without a chosen scope, an existing installation keeps its own (step 4), so a rerun never widens it.
OBSERVE_SCOPE_CHOSEN=1
if [[ -z "$OBSERVE_SCOPE" ]]; then
  [[ -n "${OBSERVE_MANAGEMENT_GROUP}${OBSERVE_RGS}${OBSERVE_TARGETS}" ]] || OBSERVE_SCOPE_CHOSEN=0
  OBSERVE_SCOPE="management-group"
fi
case "$OBSERVE_SCOPE" in
  management-group|subscription|rg) ;;
  selected)
    parse_observe_targets
    # Core and every updater, also an older one, treat a pinned subscription scope as a fixed choice.
    # The list itself travels in FDAI_OBSERVE_TARGETS.
    OBSERVE_SCOPE="subscription"
    ;;
  *)
    echo "ERROR: --observe-scope must be 'management-group', 'subscription', 'rg' or 'selected', got '${OBSERVE_SCOPE}'" >&2
    exit 2
    ;;
esac
if [[ -n "$OBSERVE_TARGETS" && "${#OBSERVE_TARGET_LIST[@]}" -eq 0 ]]; then
  echo "ERROR: --observe-targets needs --observe-scope selected." >&2
  exit 2
fi
if [[ -n "$OBSERVE_MANAGEMENT_GROUP" ]]; then
  if [[ "$OBSERVE_SCOPE" != "management-group" || ! "$OBSERVE_MANAGEMENT_GROUP" =~ ^[A-Za-z0-9_.()-]{1,90}$ ]]; then
    echo "ERROR: --observe-management-group needs a management group ID and --observe-scope management-group." >&2
    exit 2
  fi
fi
if [[ ! "$AI_MODEL_MODE" =~ ^(auto|existing)$ ]]; then
  echo "ERROR: --ai-model must be 'auto' or 'existing', got '${AI_MODEL_MODE}'" >&2
  exit 2
fi
if [[ ! "$OBSERVER_RELAY" =~ ^(on|off)?$ ]]; then
  echo "ERROR: --observer-relay must be 'on' or 'off'." >&2
  exit 2
fi
if [[ ! "$ACCOUNT_PHOTO" =~ ^(graph)?$ || ! "$ACCOUNT_ORG_NAME" =~ ^(arm)?$ ]]; then
  echo "ERROR: FDAI_CONSOLE_ACCOUNT_PHOTO accepts only 'graph' and FDAI_CONSOLE_ORG_NAME only 'arm'." >&2
  exit 2
fi
if [[ -n "$ORG_DISPLAY_NAME" ]] && ! ORG_DISPLAY_NAME="$(fdai_clean_org_name "$ORG_DISPLAY_NAME")"; then
  echo "ERROR: --org-display-name needs 1 to 160 characters without control characters." >&2
  exit 2
fi
# Passed to Core on ACA and AKS. An explicit "false" is needed: the observer defaults to enabled when unset.
# The observer reads the workspace from FDAI_MONITOR_WORKSPACE_ID and uses the roles Core already holds.
if [[ ! "$M365_MAIL_APP" =~ ^[01]$ ]]; then
  echo "ERROR: FDAI_M365_MAIL_APP must be 1 or 0, got '${M365_MAIL_APP}'" >&2
  exit 2
fi
if [[ ! "$MAIL_LOGIC_APP" =~ ^[01]$ ]]; then
  echo "ERROR: FDAI_MAIL_LOGIC_APP must be 1 or 0, got '${MAIL_LOGIC_APP}'" >&2
  exit 2
fi
case "$MANDATORY_MONITORING" in
  1) MANDATORY_MONITORING_FLAG=true ;;
  0) MANDATORY_MONITORING_FLAG=false ;;
  *)
    echo "ERROR: FDAI_MANDATORY_MONITORING must be 1 or 0, got '${MANDATORY_MONITORING}'" >&2
    exit 2
    ;;
esac
MANDATORY_MONITORING_ENV_ARGS=(
  "FDAI_MANDATORY_MONITORING_ENABLED=${MANDATORY_MONITORING_FLAG}"
  "FDAI_MANDATORY_SCHEDULER_ENABLED=${MANDATORY_MONITORING_FLAG}"
)
case "$PRIVATE_DNS_MODE" in
  auto|existing) ;;
  *)
    echo "ERROR: --private-dns-mode must be 'auto' or 'existing', got '${PRIVATE_DNS_MODE}'" >&2
    exit 2
    ;;
esac

validate_console_allowed_cidrs() {
  local raw="$1" item o1 o2 o3 o4 prefix val mask count=0
  [[ -z "$raw" ]] && return 0
  local -a entries=()
  IFS=',' read -r -a entries <<<"$raw"
  for item in "${entries[@]}"; do
    item="${item#"${item%%[![:space:]]*}"}"
    item="${item%"${item##*[![:space:]]}"}"
    [[ -z "$item" ]] && continue
    count=$(( count + 1 ))
    if (( count > 16 )); then
      echo "ERROR: --console-allowed-cidrs supports at most 16 IPv4 CIDRs, got '${raw}'" >&2
      exit 2
    fi
    if ! [[ "$item" =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})/([0-9]{1,2})$ ]]; then
      echo "ERROR: --console-allowed-cidrs entry '${item}' must be a canonical IPv4 CIDR (/1../32)" >&2
      exit 2
    fi
    o1="${BASH_REMATCH[1]}" o2="${BASH_REMATCH[2]}" o3="${BASH_REMATCH[3]}" o4="${BASH_REMATCH[4]}" prefix="${BASH_REMATCH[5]}"
    for part in "$o1" "$o2" "$o3" "$o4" "$prefix"; do
      if [[ "$part" =~ ^0[0-9] ]]; then
        echo "ERROR: --console-allowed-cidrs entry '${item}' must not contain leading zeros" >&2
        exit 2
      fi
    done
    if ! (( 10#$o1 <= 255 && 10#$o2 <= 255 && 10#$o3 <= 255 && 10#$o4 <= 255 && 10#$prefix >= 1 && 10#$prefix <= 32 )); then
      echo "ERROR: --console-allowed-cidrs entry '${item}' must be a valid IPv4 CIDR with prefix /1../32 (0.0.0.0/0 is rejected)" >&2
      exit 2
    fi
    val=$(( (10#$o1 << 24) | (10#$o2 << 16) | (10#$o3 << 8) | 10#$o4 ))
    mask=$(( (0xFFFFFFFF << (32 - 10#$prefix)) & 0xFFFFFFFF ))
    if (( (val & mask) != val )); then
      echo "ERROR: --console-allowed-cidrs entry '${item}' has host bits set; use the canonical network address" >&2
      exit 2
    fi
    if (( 10#$o1 == 0 || 10#$o1 == 10 || 10#$o1 == 127 || (10#$o1 == 100 && 10#$o2 >= 64 && 10#$o2 <= 127) || (10#$o1 == 169 && 10#$o2 == 254) || (10#$o1 == 172 && 10#$o2 >= 16 && 10#$o2 <= 31) || (10#$o1 == 192 && 10#$o2 == 168) || 10#$o1 >= 224 )); then
      echo "ERROR: --console-allowed-cidrs entry '${item}' must be a public IPv4 CIDR (private/VNet CIDRs like 10.x, 172.16-31.x, 192.168.x lock out external browsers with HTTP 403 RBAC: access denied)" >&2
      exit 2
    fi
  done
  if (( count == 0 )); then
    echo "ERROR: --console-allowed-cidrs contained no valid CIDRs" >&2
    exit 2
  fi
}
validate_console_allowed_cidrs "$CONSOLE_ALLOWED_CIDRS"
if [[ ( "$NETWORK_MODE" == "full-private" || -n "$EGRESS_MODE" ) && -n "$CONSOLE_ALLOWED_CIDRS" ]]; then
  echo "ERROR: --console-allowed-cidrs cannot be combined with --network-mode full-private or --egress-mode (the internal load balancer has no public ingress)." >&2
  exit 2
fi
if [[ -n "$OBSERVE_RGS" ]]; then
  IFS=',' read -r -a _val_obs_rgs <<<"$OBSERVE_RGS"
  for _val_obs_rg in "${_val_obs_rgs[@]}"; do
    _val_obs_rg="${_val_obs_rg#"${_val_obs_rg%%[![:space:]]*}"}"
    _val_obs_rg="${_val_obs_rg%"${_val_obs_rg##*[![:space:]]}"}"
    [[ -z "$_val_obs_rg" ]] && continue
    validate_azure_resource_group "--observe-rgs" "$_val_obs_rg"
  done
fi
if [[ "$RUNTIME" == "aks" && "$AKS_SERVICE_TYPE" == "LoadBalancer" && "$DEPLOYMENT_MODE" == "production" && "$NETWORK_MODE" != "full-private" && -z "$EGRESS_MODE" && "${ALLOW_INSECURE_AKS_LB:-0}" != "1" ]]; then
  echo "ERROR: --aks-service-type LoadBalancer in production mode exposes HTTP port 80 without TLS/Entra Easy Auth. Use default --aks-service-type ClusterIP behind an HTTPS Ingress/Gateway (or pass --allow-insecure-aks-lb / FDAI_ALLOW_INSECURE_AKS_LB=1 to acknowledge explicitly)." >&2
  exit 2
fi
if [[ "$NETWORK_MODE" != "public" ]]; then
  ALLOW_AZURE_SERVICES_FIREWALL=0
  if [[ "$PRIVATE_DNS_MODE" == "existing" ]]; then
    if [[ -z "$PRIVATE_DNS_RG" ]]; then
      echo "ERROR: --private-dns-mode existing requires --private-dns-rg <resource-group>" >&2
      exit 2
    fi
    validate_azure_resource_group "--private-dns-rg" "$PRIVATE_DNS_RG"
  fi
  if [[ "$RUNTIME" == "aks" && "$VNET_CIDR_EXPLICIT" == "1" && "${VNET_CIDR_PREFIX_LEN:-24}" -gt 24 ]]; then
    echo "ERROR: AKS private networking requires a VNet CIDR of /24 or larger (got '${VNET_CIDR}')" >&2
    exit 2
  fi
fi

if [[ "$DATABASE_MODE" == "self-hosted" && -n "$EXISTING_PG_SERVER" ]]; then
  echo "ERROR: --pg-server can only be used with --database managed" >&2
  exit 2
fi

case "$DEPLOYMENT_MODE" in
  production|test) ;;
  *)
    echo "ERROR: --mode must be 'production' or 'test', got '${DEPLOYMENT_MODE}'" >&2
    exit 2
    ;;
esac

[[ -n "$NAMING_ORG" ]] && validate_naming_token "--naming-org" "$NAMING_ORG" 12 0
[[ -n "$NAMING_SYSTEM" ]] && validate_naming_token "--naming-system" "$NAMING_SYSTEM" 12 0
[[ -n "$NAMING_WORKLOAD" ]] && validate_naming_token "--naming-workload" "$NAMING_WORKLOAD" 12 0
[[ -n "$NAMING_MGMT" ]] && validate_naming_token "--naming-mgmt" "$NAMING_MGMT" 12 0
[[ -n "$NAMING_ZONE" ]] && validate_naming_token "--naming-zone" "$NAMING_ZONE" 8 0
[[ -n "$NAMING_PREFIX" ]] && validate_naming_token "--naming-prefix" "$NAMING_PREFIX" 16 1
[[ -n "$NAMING_POSTFIX" ]] && validate_naming_token "--naming-postfix" "$NAMING_POSTFIX" 16 1
[[ -n "$ENV_NAME_OVERRIDE" ]] && validate_arm_aca_name "--env-name" "$ENV_NAME_OVERRIDE"
[[ -n "$LAW_NAME_OVERRIDE" ]] && validate_arm_law_name "--law-name" "$LAW_NAME_OVERRIDE"
[[ -n "$SUBNET_ACA_OVERRIDE" ]] && validate_arm_subnet_name "--subnet-aca-name" "$SUBNET_ACA_OVERRIDE"
[[ -n "$SUBNET_PE_OVERRIDE" ]] && validate_arm_subnet_name "--subnet-pe-name" "$SUBNET_PE_OVERRIDE"
[[ -n "$SUBNET_AKS_OVERRIDE" ]] && validate_arm_subnet_name "--subnet-aks-name" "$SUBNET_AKS_OVERRIDE"
[[ -n "$SUBNET_PROBE_OVERRIDE" ]] && validate_arm_subnet_name "--subnet-probe-name" "$SUBNET_PROBE_OVERRIDE"
[[ -n "$PG_SERVER_OVERRIDE" ]] && validate_arm_pg_name "--pg-server-name" "$PG_SERVER_OVERRIDE"
[[ -n "$UAMI_CONSOLE_OVERRIDE" ]] && validate_arm_uami_name "--uami-console-name" "$UAMI_CONSOLE_OVERRIDE"
[[ -n "$UAMI_OPERATOR_OVERRIDE" ]] && validate_arm_uami_name "--uami-operator-name" "$UAMI_OPERATOR_OVERRIDE"
[[ -n "$UAMI_CORE_OVERRIDE" ]] && validate_arm_uami_name "--uami-core-name" "$UAMI_CORE_OVERRIDE"
[[ -n "$UAMI_AGENT_OVERRIDE" ]] && validate_arm_uami_name "--uami-agent-name" "$UAMI_AGENT_OVERRIDE"
[[ -n "$CA_CONSOLE_OVERRIDE" ]] && validate_arm_aca_name "--ca-console-name" "$CA_CONSOLE_OVERRIDE"
[[ -n "$CA_OPERATOR_OVERRIDE" ]] && validate_arm_aca_name "--ca-operator-name" "$CA_OPERATOR_OVERRIDE"
[[ -n "$CA_CORE_OVERRIDE" ]] && validate_arm_aca_name "--ca-core-name" "$CA_CORE_OVERRIDE"
[[ -n "$CA_POSTGRES_OVERRIDE" ]] && validate_arm_aca_name "--ca-postgres-name" "$CA_POSTGRES_OVERRIDE"
[[ -n "$CAJ_MIGRATE_OVERRIDE" ]] && validate_arm_aca_name "--caj-migrate-name" "$CAJ_MIGRATE_OVERRIDE"
[[ -n "$PE_FILE_OVERRIDE" ]] && validate_vnet_name "--pe-file-name" "$PE_FILE_OVERRIDE"
[[ -n "$PE_FILE_PSC_OVERRIDE" ]] && validate_arm_psc_name "--pe-psc-name" "$PE_FILE_PSC_OVERRIDE"
[[ -n "$PRIVATE_DNS_LINK_OVERRIDE" ]] && validate_arm_subnet_name "--dns-link-name" "$PRIVATE_DNS_LINK_OVERRIDE"
[[ -n "$PE_ACR_OVERRIDE" ]] && validate_vnet_name "--pe-acr-name" "$PE_ACR_OVERRIDE"
[[ -n "$PE_ACR_PSC_OVERRIDE" ]] && validate_arm_psc_name "--pe-acr-psc-name" "$PE_ACR_PSC_OVERRIDE"
[[ -n "$DNS_LINK_ACR_OVERRIDE" ]] && validate_arm_subnet_name "--dns-link-acr-name" "$DNS_LINK_ACR_OVERRIDE"
[[ -n "$PE_PG_OVERRIDE" ]] && validate_vnet_name "--pe-pg-name" "$PE_PG_OVERRIDE"
[[ -n "$PE_PG_PSC_OVERRIDE" ]] && validate_arm_psc_name "--pe-pg-psc-name" "$PE_PG_PSC_OVERRIDE"
[[ -n "$DNS_LINK_PG_OVERRIDE" ]] && validate_arm_subnet_name "--dns-link-pg-name" "$DNS_LINK_PG_OVERRIDE"
[[ -n "$KEY_VAULT_OVERRIDE" ]] && validate_arm_key_vault_name "--key-vault-name" "$KEY_VAULT_OVERRIDE"
[[ -n "$AI_ACCOUNT_OVERRIDE" ]] && validate_ai_account_name "--ai-account-name" "$AI_ACCOUNT_OVERRIDE"
[[ -n "$PE_AI_OVERRIDE" ]] && validate_vnet_name "--pe-ai-name" "$PE_AI_OVERRIDE"
[[ -n "$PE_KV_OVERRIDE" ]] && validate_vnet_name "--pe-kv-name" "$PE_KV_OVERRIDE"
[[ -n "$PE_KV_PSC_OVERRIDE" ]] && validate_arm_psc_name "--pe-kv-psc-name" "$PE_KV_PSC_OVERRIDE"
[[ -n "$DNS_LINK_KV_OVERRIDE" ]] && validate_arm_subnet_name "--dns-link-kv-name" "$DNS_LINK_KV_OVERRIDE"
[[ -n "$AKS_NODE_RG_OVERRIDE" ]] && validate_azure_resource_group "--aks-node-rg" "$AKS_NODE_RG_OVERRIDE"
[[ -n "$AKS_NODEPOOL_OVERRIDE" ]] && validate_arm_aks_nodepool_name "--aks-nodepool-name" "$AKS_NODEPOOL_OVERRIDE"

declare -A NAMING_TC=(
  [rg]="rg" [vnet]="vnet" [subnet]="snet" [acr]="cr" [storage]="st"
  [postgres]="psql" [aks]="aks" [aksnode]="rg" [cae]="cae" [ca]="ca" [caj]="caj"
  [law]="log" [appi]="appi" [uami]="id" [entra]="app" [pe]="pep" [psc]="psc" [dnslink]="link"
  [share]="share" [kv]="kv" [oai]="oai" [eh]="evhns" [cdn]="cdn"
)
if [[ -n "$NAMING_TYPE_CODES" ]]; then
  IFS=',' read -ra _tc_pairs <<<"$NAMING_TYPE_CODES"
  for _pair in "${_tc_pairs[@]}"; do
    [[ "$_pair" == *=* ]] || { echo "ERROR: invalid --naming-type-codes entry '${_pair}' (expected key=value)" >&2; exit 2; }
    _k="${_pair%%=*}" _v="${_pair#*=}"
    [[ -n "${NAMING_TC[$_k]+x}" ]] || { echo "ERROR: unknown type code key '${_k}' in --naming-type-codes" >&2; exit 2; }
    validate_naming_token "--naming-type-codes(${_k})" "$_v" 10 0
    [[ -n "$_v" ]] && NAMING_TC[$_k]="$_v"
  done
fi

compose_naming_hyphen() {
  local max_len="$1"; shift
  local out="" part
  for part in "$@"; do
    part="${part#"${part%%[^-]*}"}"
    part="${part%"${part##*[^-]}"}"
    [[ -z "$part" ]] && continue
    if [[ -n "$out" ]]; then out="${out}-${part}"; else out="$part"; fi
  done
  while [[ "$out" == *--* ]]; do out="${out//--/-}"; done
  if (( ${#out} > max_len )); then
    local orig="$out"
    out="${out//fdai/aip}"
    if (( ${#out} > max_len )); then
      local hash6 keep prefix
      hash6="$(printf '%s' "$orig" | sha256sum | cut -c1-6)"
      keep=$(( max_len - 7 ))
      (( keep < 1 )) && keep=1
      prefix="${out:0:keep}"
      prefix="${prefix%"${prefix##*[^-]}"}"
      out="${prefix}-${hash6}"
    fi
    out="${out%"${out##*[^-]}"}"
  fi
  printf '%s\n' "$out"
}

compose_naming_alnum() {
  local max_len="$1"; shift
  local joined="" part
  for part in "$@"; do joined+="$part"; done
  joined="${joined,,}"
  joined="${joined//[^a-z0-9]/}"
  if (( ${#joined} > max_len )); then
    local orig="$joined"
    joined="${joined//fdai/aip}"
    if (( ${#joined} > max_len )); then
      local hash6 keep
      hash6="$(printf '%s' "$orig" | sha256sum | cut -c1-6)"
      keep=$(( max_len - 6 ))
      (( keep < 1 )) && keep=1
      joined="${joined:0:keep}${hash6}"
    fi
  fi
  printf '%s\n' "${joined:0:max_len}"
}

naming_pattern_active() {
  [[ -n "$NAMING_ORG" || -n "$NAMING_SYSTEM" || -n "$NAMING_WORKLOAD" || -n "$NAMING_MGMT" || -n "$NAMING_ZONE" || -n "$NAMING_PREFIX" || -n "$NAMING_POSTFIX" || -n "$NAMING_TYPE_CODES" ]]
}

naming_build_hyphen() {
  local kind="$1" role="$2" def_zone="$3" max_len="$4"
  local sys="${NAMING_SYSTEM:-fdai}" tc="${NAMING_TC[$kind]}" zone="${NAMING_ZONE:-$def_zone}"
  compose_naming_hyphen "$max_len" "$NAMING_PREFIX" "$NAMING_ORG" "$sys" "$tc" "$role" "$NAMING_WORKLOAD" "$NAMING_MGMT" "$zone" "$NAMING_POSTFIX"
}

naming_build_alnum() {
  local kind="$1" max_len="$2"
  local sys="${NAMING_SYSTEM:-fdai}" tc="${NAMING_TC[$kind]}"
  compose_naming_alnum "$max_len" "$NAMING_PREFIX" "$NAMING_ORG" "$sys" "$NAMING_WORKLOAD" "$tc" "$NAMING_MGMT" "$NAMING_POSTFIX"
}

# Resolve every Azure resource name deterministically for the given region_short and sub_hash.
resolve_all_resource_names() {
  local rshort="$1" shash="$2" use_pat=0
  if naming_pattern_active; then use_pat=1; fi
  local shash_dash=""
  [[ -n "$shash" ]] && shash_dash="-${shash}"

  if [[ -z "$RG" ]]; then
    if (( use_pat )); then RG="$(naming_build_hyphen rg "" "" 90)"
    else RG="rg-fdai-${RUNTIME}-${rshort}${shash_dash}"; fi
  fi
  if [[ -z "$ACR_NAME" ]]; then
    if (( use_pat )); then ACR_NAME="$(naming_build_alnum acr 50)"
    else ACR_NAME="crfdaiconsole${shash}"; fi
  fi
  if [[ -n "$ENV_NAME_OVERRIDE" ]]; then
    ENV_NAME="$ENV_NAME_OVERRIDE"
  elif (( use_pat )); then
    ENV_NAME="$(naming_build_hyphen cae "" "" 32)"
  else
    ENV_NAME="cae-fdai-console-${rshort}"
  fi
  if [[ -n "$LAW_NAME_OVERRIDE" ]]; then
    LAW_NAME="$LAW_NAME_OVERRIDE"
  elif (( use_pat )); then
    LAW_NAME="$(naming_build_hyphen law "" "" 63)"
  else
    LAW_NAME="log-fdai-console-${rshort}"
  fi
  if [[ -n "$APPI_NAME_OVERRIDE" ]]; then
    APPI_NAME="$APPI_NAME_OVERRIDE"
  elif (( use_pat )); then
    APPI_NAME="$(naming_build_hyphen appi "" "" 260)"
  else
    APPI_NAME="appi-fdai-console-${rshort}"
  fi
  if [[ -z "$AKS_CLUSTER" ]]; then
    if (( use_pat )); then AKS_CLUSTER="$(naming_build_hyphen aks "" "" 63)"
    else AKS_CLUSTER="aks-fdai-console-${rshort}${shash_dash}"; fi
  fi
  if [[ -n "$AKS_NODE_RG_OVERRIDE" ]]; then
    AKS_NODE_RG="$AKS_NODE_RG_OVERRIDE"
  elif (( use_pat )); then
    AKS_NODE_RG="$(naming_build_hyphen aksnode node "" 90)"
  else
    AKS_NODE_RG="rg-fdai-aks-nodes-${rshort}${shash_dash}"
  fi
  if [[ -n "$AKS_NODEPOOL_OVERRIDE" ]]; then
    AKS_NODEPOOL_NAME="$AKS_NODEPOOL_OVERRIDE"
  elif (( use_pat )); then
    AKS_NODEPOOL_NAME="$(compose_naming_alnum 12 np "${NAMING_SYSTEM:-fdai}")"
    [[ "$AKS_NODEPOOL_NAME" =~ ^[a-z] ]] || AKS_NODEPOOL_NAME="nodepool1"
  else
    AKS_NODEPOOL_NAME="nodepool1"
  fi
  if [[ -n "$UAMI_CONSOLE_OVERRIDE" ]]; then
    UAMI_CONSOLE="$UAMI_CONSOLE_OVERRIDE"
  elif (( use_pat )); then
    UAMI_CONSOLE="$(naming_build_hyphen uami console "" 128)"
  else
    UAMI_CONSOLE="id-fdai-console-${rshort}"
  fi
  if [[ -n "$UAMI_OPERATOR_OVERRIDE" ]]; then
    UAMI_OPERATOR="$UAMI_OPERATOR_OVERRIDE"
  elif (( use_pat )); then
    UAMI_OPERATOR="$(naming_build_hyphen uami operator "" 128)"
  else
    UAMI_OPERATOR="id-fdai-operator-api-${rshort}"
  fi
  if [[ -n "$UAMI_CORE_OVERRIDE" ]]; then
    UAMI_CORE="$UAMI_CORE_OVERRIDE"
  elif (( use_pat )); then
    UAMI_CORE="$(naming_build_hyphen uami core "" 128)"
  else
    UAMI_CORE="id-fdai-core-observer-${rshort}"
  fi
  if [[ -n "$UAMI_AGENT_OVERRIDE" ]]; then
    UAMI_AGENT="$UAMI_AGENT_OVERRIDE"
  elif (( use_pat )); then
    UAMI_AGENT="$(naming_build_hyphen uami agent "" 128)"
  else
    UAMI_AGENT="id-fdai-lifecycle-agent-${rshort}"
  fi
  # Until Hub v0.2.39 the Hub did not pass the abbreviation of managed identities for the agent.
  UAMI_AGENT_FORMER=""
  if [[ -z "$UAMI_AGENT_OVERRIDE" && "${NAMING_TC[uami]}" != "id" ]]; then
    UAMI_AGENT_FORMER="$(NAMING_TYPE_CODES=""; NAMING_TC[uami]="id"
      if naming_pattern_active; then naming_build_hyphen uami agent "" 128; else echo "id-fdai-lifecycle-agent-${rshort}"; fi)"
  fi
  if [[ -n "$EXISTING_PG_SERVER" ]]; then
    PG_SERVER="$EXISTING_PG_SERVER"
  elif [[ -n "$PG_SERVER_OVERRIDE" ]]; then
    PG_SERVER="$PG_SERVER_OVERRIDE"
  elif (( use_pat )); then
    PG_SERVER="$(naming_build_hyphen postgres "" "" 63)"
  else
    PG_SERVER="psql-fdai-console-${rshort}${shash_dash}"
  fi
  if [[ -n "$VNET_NAME_OVERRIDE" ]]; then
    RESOLVED_VNET_NAME="$VNET_NAME_OVERRIDE"
  elif (( use_pat )); then
    RESOLVED_VNET_NAME="$(naming_build_hyphen vnet "" "" 64)"
  else
    RESOLVED_VNET_NAME="vnet-fdai-${RUNTIME}-${rshort}"
  fi
  if [[ -n "$SUBNET_ACA_OVERRIDE" ]]; then
    SUBNET_ACA="$SUBNET_ACA_OVERRIDE"
  elif (( use_pat )); then
    SUBNET_ACA="$(naming_build_hyphen subnet app pri 80)"
  else
    SUBNET_ACA="snet-fdai-aca"
  fi
  if [[ -n "$SUBNET_PE_OVERRIDE" ]]; then
    SUBNET_PE="$SUBNET_PE_OVERRIDE"
  elif (( use_pat )); then
    SUBNET_PE="$(naming_build_hyphen subnet pe pri 80)"
  else
    SUBNET_PE="snet-fdai-pe"
  fi
  if [[ -n "$SUBNET_AKS_OVERRIDE" ]]; then
    AKS_SUBNET_NAME="$SUBNET_AKS_OVERRIDE"
  elif (( use_pat )); then
    AKS_SUBNET_NAME="$(naming_build_hyphen subnet aks pri 80)"
  else
    AKS_SUBNET_NAME="snet-fdai-aks"
  fi
  if [[ -n "$SUBNET_PROBE_OVERRIDE" ]]; then
    FDAI_PROBE_SUBNET="$SUBNET_PROBE_OVERRIDE"
  elif (( use_pat )); then
    FDAI_PROBE_SUBNET="$(naming_build_hyphen subnet probe pri 80)"
  else
    FDAI_PROBE_SUBNET="snet-fdai-probe"
  fi
  if [[ -n "$CA_CONSOLE_OVERRIDE" ]]; then
    CA_CONSOLE_NAME="$CA_CONSOLE_OVERRIDE"
  elif (( use_pat )); then
    CA_CONSOLE_NAME="$(naming_build_hyphen ca web "" 32)"
  else
    CA_CONSOLE_NAME="ca-fdai-console-v1"
  fi
  if [[ -n "$CA_OPERATOR_OVERRIDE" ]]; then
    CA_OPERATOR_NAME="$CA_OPERATOR_OVERRIDE"
  elif (( use_pat )); then
    CA_OPERATOR_NAME="$(naming_build_hyphen ca ops "" 32)"
  else
    CA_OPERATOR_NAME="ca-fdai-operator-api"
  fi
  if [[ -n "$CA_CORE_OVERRIDE" ]]; then
    CA_CORE_NAME="$CA_CORE_OVERRIDE"
  elif (( use_pat )); then
    CA_CORE_NAME="$(naming_build_hyphen ca core "" 32)"
  else
    CA_CORE_NAME="ca-fdai-core"
  fi
  if [[ -n "$CA_POSTGRES_OVERRIDE" ]]; then
    CA_POSTGRES_NAME="$CA_POSTGRES_OVERRIDE"
  elif (( use_pat )); then
    CA_POSTGRES_NAME="$(naming_build_hyphen ca pg "" 32)"
  else
    CA_POSTGRES_NAME="ca-fdai-postgres"
  fi
  if [[ -n "$CAJ_MIGRATE_OVERRIDE" ]]; then
    CAJ_MIGRATE_NAME="$CAJ_MIGRATE_OVERRIDE"
  elif (( use_pat )); then
    CAJ_MIGRATE_NAME="$(naming_build_hyphen caj mig "" 32)"
  else
    CAJ_MIGRATE_NAME="caj-fdai-pg-migrate"
  fi
  if [[ -z "$STORAGE_ACCOUNT" ]]; then
    if (( use_pat )); then STORAGE_ACCOUNT="$(naming_build_alnum storage 24)"
    else STORAGE_ACCOUNT="stfdaipgnfs${shash}"; fi
  fi
  if [[ -z "$STORAGE_SHARE" ]]; then
    if (( use_pat )); then STORAGE_SHARE="$(naming_build_hyphen share pgdata "" 63)"
    else STORAGE_SHARE="fdai-pgdata"; fi
  fi
  if [[ -n "$PE_FILE_OVERRIDE" ]]; then
    PE_FILE_NAME="$PE_FILE_OVERRIDE"
  elif (( use_pat )); then
    PE_FILE_NAME="$(naming_build_hyphen pe file "" 64)"
  else
    PE_FILE_NAME="pep-${STORAGE_ACCOUNT}-file"
  fi
  if [[ -n "$PE_ACR_OVERRIDE" ]]; then
    PE_ACR_NAME="$PE_ACR_OVERRIDE"
  elif (( use_pat )); then
    PE_ACR_NAME="$(naming_build_hyphen pe acr "" 64)"
  else
    PE_ACR_NAME="pep-${ACR_NAME}-acr"
  fi
  if [[ -n "$PE_ACR_PSC_OVERRIDE" ]]; then
    PE_ACR_PSC_NAME="$PE_ACR_PSC_OVERRIDE"
  elif (( use_pat )); then
    PE_ACR_PSC_NAME="$(naming_build_hyphen psc acr "" 80)"
  else
    PE_ACR_PSC_NAME="psc-${ACR_NAME}-acr"
  fi
  if [[ -n "$DNS_LINK_ACR_OVERRIDE" ]]; then
    DNS_LINK_ACR_NAME="$DNS_LINK_ACR_OVERRIDE"
  elif (( use_pat )); then
    DNS_LINK_ACR_NAME="$(naming_build_hyphen dnslink acr "" 80)"
  else
    DNS_LINK_ACR_NAME="link-${RESOLVED_VNET_NAME}-acr"
  fi
  if [[ -n "$PE_PG_OVERRIDE" ]]; then
    PE_PG_NAME="$PE_PG_OVERRIDE"
  elif (( use_pat )); then
    PE_PG_NAME="$(naming_build_hyphen pe pg "" 64)"
  else
    PE_PG_NAME="pep-${PG_SERVER}-pg"
  fi
  if [[ -n "$PE_PG_PSC_OVERRIDE" ]]; then
    PE_PG_PSC_NAME="$PE_PG_PSC_OVERRIDE"
  elif (( use_pat )); then
    PE_PG_PSC_NAME="$(naming_build_hyphen psc pg "" 80)"
  else
    PE_PG_PSC_NAME="psc-${PG_SERVER}-pg"
  fi
  if [[ -n "$DNS_LINK_PG_OVERRIDE" ]]; then
    DNS_LINK_PG_NAME="$DNS_LINK_PG_OVERRIDE"
  elif (( use_pat )); then
    DNS_LINK_PG_NAME="$(naming_build_hyphen dnslink pg "" 80)"
  else
    DNS_LINK_PG_NAME="link-${RESOLVED_VNET_NAME}-pg"
  fi
  if [[ -n "$KEY_VAULT_OVERRIDE" ]]; then
    KEY_VAULT_NAME="$KEY_VAULT_OVERRIDE"
  elif (( use_pat )); then
    KEY_VAULT_NAME="$(naming_build_hyphen kv "" "" 24)"
  else
    KEY_VAULT_NAME="kv-fdai-${rshort}${shash_dash}"
  fi
  if [[ -n "$PE_KV_OVERRIDE" ]]; then
    PE_KV_NAME="$PE_KV_OVERRIDE"
  elif (( use_pat )); then
    PE_KV_NAME="$(naming_build_hyphen pe kv "" 64)"
  else
    PE_KV_NAME="pep-${KEY_VAULT_NAME}-kv"
  fi
  if [[ -n "$PE_KV_PSC_OVERRIDE" ]]; then
    PE_KV_PSC_NAME="$PE_KV_PSC_OVERRIDE"
  elif (( use_pat )); then
    PE_KV_PSC_NAME="$(naming_build_hyphen psc kv "" 80)"
  else
    PE_KV_PSC_NAME="psc-${KEY_VAULT_NAME}-kv"
  fi
  if [[ -n "$DNS_LINK_KV_OVERRIDE" ]]; then
    DNS_LINK_KV_NAME="$DNS_LINK_KV_OVERRIDE"
  elif (( use_pat )); then
    DNS_LINK_KV_NAME="$(naming_build_hyphen dnslink kv "" 80)"
  else
    DNS_LINK_KV_NAME="link-${RESOLVED_VNET_NAME}-kv"
  fi
  if [[ -n "$AI_ACCOUNT_OVERRIDE" ]]; then
    AI_ACCOUNT_NAME="$AI_ACCOUNT_OVERRIDE"
  elif (( use_pat )); then
    AI_ACCOUNT_NAME="$(naming_build_hyphen oai "" "" 56)"
  else
    AI_ACCOUNT_NAME="oai-fdai-${rshort}${shash_dash}"
  fi
  if (( use_pat )); then
    PE_AI_NAME="${PE_AI_OVERRIDE:-$(naming_build_hyphen pe ai "" 64)}"
    PE_AI_PSC_NAME="$(naming_build_hyphen psc ai "" 80)"
    DNS_LINK_AI_NAME="$(naming_build_hyphen dnslink ai "" 80)"
  else
    PE_AI_NAME="${PE_AI_OVERRIDE:-pep-${AI_ACCOUNT_NAME}-ai}"
    PE_AI_PSC_NAME="psc-${AI_ACCOUNT_NAME}-ai"
    DNS_LINK_AI_NAME="link-${RESOLVED_VNET_NAME}-ai"
  fi
  if [[ -n "$PE_FILE_PSC_OVERRIDE" ]]; then
    PE_FILE_PSC_NAME="$PE_FILE_PSC_OVERRIDE"
  elif (( use_pat )); then
    PE_FILE_PSC_NAME="$(naming_build_hyphen psc file "" 64)"
  else
    PE_FILE_PSC_NAME="psc-${STORAGE_ACCOUNT}-file"
  fi
  if [[ -n "$PRIVATE_DNS_LINK_OVERRIDE" ]]; then
    PRIVATE_DNS_LINK_NAME="$PRIVATE_DNS_LINK_OVERRIDE"
  elif (( use_pat )); then
    PRIVATE_DNS_LINK_NAME="$(naming_build_hyphen dnslink file "" 80)"
  else
    PRIVATE_DNS_LINK_NAME="link-${RESOLVED_VNET_NAME}"
  fi
  if [[ -z "$ENTRA_APP_NAME" ]]; then
    if (( use_pat )); then ENTRA_APP_NAME="$(naming_build_hyphen entra console "" 120)"
    else ENTRA_APP_NAME="fdai-console-${RUNTIME}${shash_dash}"; fi
  fi

  validate_caf_rg "--resource-group" "$RG"
  validate_caf_acr "$ACR_NAME"
  validate_vnet_name "--vnet-name" "$RESOLVED_VNET_NAME"
  validate_arm_uami_name "--uami-console-name" "$UAMI_CONSOLE"
  validate_arm_uami_name "--uami-operator-name" "$UAMI_OPERATOR"
  validate_arm_uami_name "--uami-core-name" "$UAMI_CORE"
  validate_arm_uami_name "--uami-agent-name" "$UAMI_AGENT"
  validate_arm_law_name "--law-name" "$LAW_NAME"
  validate_arm_entra_app_name "--entra-app-name" "$ENTRA_APP_NAME"
  if [[ "$ALLOW_CUSTOM_NAMING" != "1" ]]; then
    [[ "${LAW_NAME,,}" =~ ^log- ]] || { echo "ERROR: --law-name '${LAW_NAME}' must follow Microsoft CAF prefix 'log-' (or pass --allow-custom-naming)" >&2; exit 2; }
    [[ "${RESOLVED_VNET_NAME,,}" =~ ^vnet- ]] || { echo "ERROR: --vnet-name '${RESOLVED_VNET_NAME}' must follow Microsoft CAF prefix 'vnet-' (or pass --allow-custom-naming)" >&2; exit 2; }
    [[ "${UAMI_CONSOLE,,}" =~ ^id- ]] || { echo "ERROR: --uami-console-name '${UAMI_CONSOLE}' must follow Microsoft CAF prefix 'id-' (or pass --allow-custom-naming)" >&2; exit 2; }
    [[ "${UAMI_OPERATOR,,}" =~ ^id- ]] || { echo "ERROR: --uami-operator-name '${UAMI_OPERATOR}' must follow Microsoft CAF prefix 'id-' (or pass --allow-custom-naming)" >&2; exit 2; }
    [[ "${UAMI_CORE,,}" =~ ^id- ]] || { echo "ERROR: --uami-core-name '${UAMI_CORE}' must follow Microsoft CAF prefix 'id-' (or pass --allow-custom-naming)" >&2; exit 2; }
    [[ "${UAMI_AGENT,,}" =~ ^id- ]] || { echo "ERROR: --uami-agent-name '${UAMI_AGENT}' must follow Microsoft CAF prefix 'id-' (or pass --allow-custom-naming)" >&2; exit 2; }
    if [[ "$RUNTIME" == "aca" ]]; then
      [[ "${ENV_NAME,,}" =~ ^cae- ]] || { echo "ERROR: --env-name '${ENV_NAME}' must follow Microsoft CAF prefix 'cae-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${CA_CONSOLE_NAME,,}" =~ ^ca- ]] || { echo "ERROR: --ca-console-name '${CA_CONSOLE_NAME}' must follow Microsoft CAF prefix 'ca-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${CA_OPERATOR_NAME,,}" =~ ^ca- ]] || { echo "ERROR: --ca-operator-name '${CA_OPERATOR_NAME}' must follow Microsoft CAF prefix 'ca-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${CA_CORE_NAME,,}" =~ ^ca- ]] || { echo "ERROR: --ca-core-name '${CA_CORE_NAME}' must follow Microsoft CAF prefix 'ca-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${CA_POSTGRES_NAME,,}" =~ ^ca- ]] || { echo "ERROR: --ca-postgres-name '${CA_POSTGRES_NAME}' must follow Microsoft CAF prefix 'ca-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${CAJ_MIGRATE_NAME,,}" =~ ^caj- ]] || { echo "ERROR: --caj-migrate-name '${CAJ_MIGRATE_NAME}' must follow Microsoft CAF prefix 'caj-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${SUBNET_ACA,,}" =~ ^snet- ]] || { echo "ERROR: --subnet-aca-name '${SUBNET_ACA}' must follow Microsoft CAF prefix 'snet-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${SUBNET_PE,,}" =~ ^snet- ]] || { echo "ERROR: --subnet-pe-name '${SUBNET_PE}' must follow Microsoft CAF prefix 'snet-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${PE_FILE_NAME,,}" =~ ^pep- ]] || { echo "ERROR: --pe-file-name '${PE_FILE_NAME}' must follow Microsoft CAF prefix 'pep-' (or pass --allow-custom-naming)" >&2; exit 2; }
    else
      [[ "${AKS_SUBNET_NAME,,}" =~ ^snet- ]] || { echo "ERROR: --subnet-aks-name '${AKS_SUBNET_NAME}' must follow Microsoft CAF prefix 'snet-' (or pass --allow-custom-naming)" >&2; exit 2; }
    fi
    if [[ "$DATABASE_MODE" == "managed" ]]; then
      [[ "${PG_SERVER,,}" =~ ^(psql|pgsql)- ]] || { echo "ERROR: --pg-server-name '${PG_SERVER}' must follow Microsoft CAF prefix 'psql-' (or pass --allow-custom-naming)" >&2; exit 2; }
      [[ "${PE_PG_NAME,,}" =~ ^pep- ]] || { echo "ERROR: --pe-pg-name '${PE_PG_NAME}' must follow Microsoft CAF prefix 'pep-' (or pass --allow-custom-naming)" >&2; exit 2; }
    fi
    [[ "${PE_ACR_NAME,,}" =~ ^pep- ]] || { echo "ERROR: --pe-acr-name '${PE_ACR_NAME}' must follow Microsoft CAF prefix 'pep-' (or pass --allow-custom-naming)" >&2; exit 2; }
  fi
  if [[ "${UAMI_CONSOLE,,}" == "${UAMI_CORE,,}" || "${UAMI_CONSOLE,,}" == "${UAMI_OPERATOR,,}" || "${UAMI_OPERATOR,,}" == "${UAMI_CORE,,}" ]]; then
    echo "ERROR: --uami-console-name, --uami-operator-name, and --uami-core-name must be distinct to preserve least-privilege RBAC" >&2
    exit 2
  fi
  if [[ "$RUNTIME" == "aca" ]]; then
    validate_arm_law_name "--law-name" "$LAW_NAME"
    validate_arm_aca_name "--env-name" "$ENV_NAME"
    validate_arm_aca_name "--ca-console-name" "$CA_CONSOLE_NAME"
    validate_arm_aca_name "--ca-operator-name" "$CA_OPERATOR_NAME"
    validate_arm_aca_name "--ca-core-name" "$CA_CORE_NAME"
    validate_arm_subnet_name "--subnet-aca-name" "$SUBNET_ACA"
    local -A _ca_seen=()
    local _ca_n
    local -a _ca_list=("$CA_CONSOLE_NAME" "$CA_OPERATOR_NAME" "$CA_CORE_NAME")
    if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
      validate_arm_aca_name "--ca-postgres-name" "$CA_POSTGRES_NAME"
      validate_arm_aca_name "--caj-migrate-name" "$CAJ_MIGRATE_NAME"
      _ca_list+=("$CA_POSTGRES_NAME")
    fi
    for _ca_n in "${_ca_list[@]}"; do
      if [[ -n "${_ca_seen[${_ca_n,,}]+x}" ]]; then
        echo "ERROR: duplicate Container App name '${_ca_n}' across console/operator/core/postgres apps" >&2
        exit 2
      fi
      _ca_seen[${_ca_n,,}]=1
    done
    if [[ "$DATABASE_MODE" == "self-hosted" && "$EPHEMERAL_DB" == "0" ]]; then
      validate_caf_storage_account "$STORAGE_ACCOUNT"
      validate_arm_storage_share_name "--storage-share" "$STORAGE_SHARE"
      if [[ "$STORAGE_TYPE" == "NfsAzureFile" ]]; then
        validate_arm_subnet_name "--subnet-pe-name" "$SUBNET_PE"
        validate_vnet_name "--pe-file-name" "$PE_FILE_NAME"
        validate_arm_psc_name "--pe-psc-name" "$PE_FILE_PSC_NAME"
        validate_arm_subnet_name "--dns-link-name" "$PRIVATE_DNS_LINK_NAME"
        if [[ "${SUBNET_ACA,,}" == "${SUBNET_PE,,}" ]]; then
          echo "ERROR: --subnet-aca-name and --subnet-pe-name must be distinct ('${SUBNET_ACA}')" >&2
          exit 2
        fi
      fi
    fi
  else
    validate_caf_aks "$AKS_CLUSTER"
    validate_azure_resource_group "--aks-node-rg" "$AKS_NODE_RG"
    if [[ "${AKS_NODE_RG,,}" == "${RG,,}" ]]; then
      echo "ERROR: --aks-node-rg must be distinct from --resource-group ('${RG}')" >&2
      exit 2
    fi
    validate_arm_aks_nodepool_name "--aks-nodepool-name" "$AKS_NODEPOOL_NAME"
    validate_arm_subnet_name "--subnet-aks-name" "$AKS_SUBNET_NAME"
  fi
  if [[ "$DATABASE_MODE" == "managed" ]]; then
    validate_arm_pg_name "--pg-server-name" "$PG_SERVER"
    if [[ "$NETWORK_MODE" != "public" ]]; then
      validate_vnet_name "--pe-pg-name" "$PE_PG_NAME"
      validate_arm_psc_name "--pe-pg-psc-name" "$PE_PG_PSC_NAME"
      validate_arm_subnet_name "--dns-link-pg-name" "$DNS_LINK_PG_NAME"
      if [[ "$RUNTIME" == "aca" ]]; then
        validate_arm_aca_name "--caj-migrate-name" "$CAJ_MIGRATE_NAME"
      fi
    fi
  fi
  if [[ "$NETWORK_MODE" != "public" ]]; then
    validate_arm_subnet_name "--subnet-pe-name" "$SUBNET_PE"
    validate_vnet_name "--pe-acr-name" "$PE_ACR_NAME"
    validate_arm_psc_name "--pe-acr-psc-name" "$PE_ACR_PSC_NAME"
    validate_arm_subnet_name "--dns-link-acr-name" "$DNS_LINK_ACR_NAME"
    validate_vnet_name "--pe-kv-name" "$PE_KV_NAME"
    validate_arm_psc_name "--pe-kv-psc-name" "$PE_KV_PSC_NAME"
    validate_arm_subnet_name "--dns-link-kv-name" "$DNS_LINK_KV_NAME"
    validate_vnet_name "--pe-ai-name" "$PE_AI_NAME"
  fi
  if [[ "$AI_MODEL_MODE" == "auto" ]]; then validate_ai_account_name "--ai-account-name" "$AI_ACCOUNT_NAME"; fi
  validate_arm_key_vault_name "--key-vault-name" "$KEY_VAULT_NAME"
}

print_planned_resource_names() {
  echo "[deploy-console-azure] Pre-Creation Azure Resource Name Manifest:"
  printf '  %-28s : %s\n' "resource_group" "$RG"
  printf '  %-28s : %s\n' "acr" "$ACR_NAME"
  local show_vnet=0
  if [[ "$NETWORK_MODE" != "public" || "$RUNTIME" == "aks" || ("$DATABASE_MODE" == "self-hosted" && "$EPHEMERAL_DB" == "0" && "$STORAGE_TYPE" == "NfsAzureFile") || -n "$VNET_NAME_OVERRIDE" || "$VNET_CIDR_EXPLICIT" == "1" ]]; then
    show_vnet=1
  fi
  if (( show_vnet )); then
    printf '  %-28s : %s\n' "vnet" "$RESOLVED_VNET_NAME"
    if [[ "$RUNTIME" == "aca" ]]; then
      printf '  %-28s : %s\n' "subnet_aca" "$SUBNET_ACA"
      if [[ "$NETWORK_MODE" != "public" || ("$DATABASE_MODE" == "self-hosted" && "$EPHEMERAL_DB" == "0" && "$STORAGE_TYPE" == "NfsAzureFile") ]]; then
        printf '  %-28s : %s\n' "subnet_pe" "$SUBNET_PE"
      fi
    else
      printf '  %-28s : %s\n' "subnet_aks" "$AKS_SUBNET_NAME"
      if [[ "$NETWORK_MODE" != "public" ]]; then
        printf '  %-28s : %s\n' "subnet_pe" "$SUBNET_PE"
      fi
    fi
  fi
  if [[ "$NETWORK_MODE" != "public" ]]; then
    printf '  %-28s : %s\n' "subnet_probe" "$FDAI_PROBE_SUBNET"
    printf '  %-28s : %s\n' "pe_acr" "$PE_ACR_NAME"
    printf '  %-28s : %s\n' "pe_acr_psc" "$PE_ACR_PSC_NAME"
    printf '  %-28s : %s\n' "dns_link_acr" "$DNS_LINK_ACR_NAME"
  fi
  printf '  %-28s : %s\n' "key_vault" "$KEY_VAULT_NAME"
  if [[ "$NETWORK_MODE" != "public" ]]; then
    printf '  %-28s : %s\n' "pe_key_vault" "$PE_KV_NAME"
    printf '  %-28s : %s\n' "pe_key_vault_psc" "$PE_KV_PSC_NAME"
    printf '  %-28s : %s\n' "dns_link_key_vault" "$DNS_LINK_KV_NAME"
  fi
  if [[ "$AI_MODEL_MODE" == "auto" ]]; then
    printf '  %-28s : %s\n' "ai_account" "$AI_ACCOUNT_NAME"
    if [[ "$NETWORK_MODE" != "public" ]]; then
      printf '  %-28s : %s\n' "pe_ai" "$PE_AI_NAME"
      printf '  %-28s : %s\n' "pe_ai_psc" "$PE_AI_PSC_NAME"
      printf '  %-28s : %s\n' "dns_link_ai" "$DNS_LINK_AI_NAME"
    fi
  fi
  printf '  %-28s : %s\n' "log_analytics" "$LAW_NAME"
  printf '  %-28s : %s\n' "app_insights" "$APPI_NAME"
  if [[ "$RUNTIME" == "aca" ]]; then
    printf '  %-28s : %s\n' "aca_env" "$ENV_NAME"
    printf '  %-28s : %s\n' "ca_console" "$CA_CONSOLE_NAME"
    printf '  %-28s : %s\n' "ca_operator" "$CA_OPERATOR_NAME"
    printf '  %-28s : %s\n' "ca_core" "$CA_CORE_NAME"
    if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
      printf '  %-28s : %s\n' "ca_postgres" "$CA_POSTGRES_NAME"
      printf '  %-28s : %s\n' "caj_pg_migrate" "$CAJ_MIGRATE_NAME"
      if [[ "$EPHEMERAL_DB" == "0" ]]; then
        printf '  %-28s : %s\n' "storage_account" "$STORAGE_ACCOUNT"
        printf '  %-28s : %s\n' "storage_share" "$STORAGE_SHARE"
        if [[ "$STORAGE_TYPE" == "NfsAzureFile" || "$NETWORK_MODE" != "public" ]]; then
          printf '  %-28s : %s\n' "pe_file" "$PE_FILE_NAME"
          printf '  %-28s : %s\n' "pe_file_psc" "$PE_FILE_PSC_NAME"
          printf '  %-28s : %s\n' "private_dns_link" "$PRIVATE_DNS_LINK_NAME"
        fi
      fi
    elif [[ "$NETWORK_MODE" != "public" ]]; then
      printf '  %-28s : %s\n' "caj_pg_migrate" "$CAJ_MIGRATE_NAME"
    fi
  else
    printf '  %-28s : %s\n' "aks_cluster" "$AKS_CLUSTER"
    printf '  %-28s : %s\n' "aks_node_rg" "$AKS_NODE_RG"
    printf '  %-28s : %s\n' "aks_nodepool" "$AKS_NODEPOOL_NAME"
  fi
  if [[ "$DATABASE_MODE" == "managed" ]]; then
    printf '  %-28s : %s\n' "postgres" "$PG_SERVER"
    if [[ "$NETWORK_MODE" != "public" ]]; then
      printf '  %-28s : %s\n' "pe_postgres" "$PE_PG_NAME"
      printf '  %-28s : %s\n' "pe_postgres_psc" "$PE_PG_PSC_NAME"
      printf '  %-28s : %s\n' "dns_link_postgres" "$DNS_LINK_PG_NAME"
    fi
  fi
  printf '  %-28s : %s\n' "uami_console" "$UAMI_CONSOLE"
  printf '  %-28s : %s\n' "uami_operator" "$UAMI_OPERATOR"
  printf '  %-28s : %s\n' "uami_core" "$UAMI_CORE"
  printf '  %-28s : %s\n' "entra_app" "$ENTRA_APP_NAME"
}

[[ -n "$REGION" ]] && validate_azure_region "$REGION"
[[ -n "$SUBSCRIPTION_ID" ]] && validate_safe_slug "--subscription" "$SUBSCRIPTION_ID"
[[ -n "$RG" ]] && validate_caf_rg "--resource-group" "$RG"
[[ -n "$ACR_NAME" ]] && validate_caf_acr "$ACR_NAME"
[[ -n "$ENTRA_APP_NAME" ]] && validate_arm_entra_app_name "--entra-app-name" "$ENTRA_APP_NAME"
[[ -n "$CUSTOM_DOMAIN" ]] && validate_safe_slug "--custom-domain" "$CUSTOM_DOMAIN"
[[ -n "$DNS_RG" ]] && validate_azure_resource_group "--dns-rg" "$DNS_RG"
[[ -n "$DNS_ZONE" ]] && validate_safe_slug "--dns-zone" "$DNS_ZONE"
[[ -n "$EXISTING_PG_SERVER" ]] && validate_safe_slug "--pg-server" "$EXISTING_PG_SERVER"
[[ -n "$EXISTING_PG_RG" ]] && validate_azure_resource_group "--pg-rg" "$EXISTING_PG_RG"
[[ -n "$STORAGE_ACCOUNT" ]] && validate_caf_storage_account "$STORAGE_ACCOUNT"
[[ -n "$AKS_CLUSTER" ]] && validate_caf_aks "$AKS_CLUSTER"
[[ -n "$AKS_VM_SIZE" ]] && validate_safe_slug "--aks-vm-size" "$AKS_VM_SIZE"
validate_positive_int "--aks-node-count" "$AKS_NODE_COUNT"
validate_k8s_namespace "$K8S_NAMESPACE"
if [[ -n "$RELEASE_VERSION" ]]; then
  if [[ ! "$RELEASE_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][A-Za-z0-9.-]+)?$ ]]; then
    echo "ERROR: invalid --release-version '${RELEASE_VERSION}' (expected canonical SemVer such as 0.5.2 or 0.6.0)" >&2
    exit 2
  fi
  if [[ "$IMAGE_TAG_EXPLICIT" -eq 0 ]]; then
    IMAGE_TAG="$RELEASE_VERSION"
  fi
fi
validate_safe_slug "--image-tag" "$IMAGE_TAG"
if [[ "$ACTIVATE_EXISTING" -eq 1 && -z "$RG" ]]; then
  echo "ERROR: existing activation requires the original resource group." >&2
  exit 2
fi
if [[ ( "$UPGRADE_EDITION_IN_PLACE" -eq 1 || "$ATTACH_UPGRADE_PROFILE" -eq 1 ) && -z "$RG" ]]; then
  echo "ERROR: --upgrade-edition and --attach-upgrade-profile require the existing --resource-group." >&2
  exit 2
fi
if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
  if [[ -z "$LIFECYCLE_HUB_URL" || -z "$LIFECYCLE_HUB_KEY_ID" || -z "$LIFECYCLE_HUB_PUBLIC_KEY_B64" ]]; then
    echo "ERROR: --with-lifecycle-agent requires --lifecycle-hub-url, --lifecycle-hub-key-id, and --lifecycle-hub-public-key-b64 (fail-closed key pinning)." >&2
    exit 2
  fi
fi
if [[ -n "${ENROLLMENT_TENANT:-}" ]] && {
  [[ "$DRY_RUN" -eq 1 || -z "$SUBSCRIPTION_ID" || -z "$RELEASE_HUB_URL" ||
     "$BUILD_FROM_SOURCE" -eq 1 || "$PUBLISH_RELEASE_HUB" -eq 1 || -n "$SOURCE_ACR" || "$VERIFY_LIVE" -ne 1 ||
     "$DATABASE_MODE" != "managed" ||
     "$IMAGE_TAG_EXPLICIT" -eq 1 ]]
}; then
  echo "ERROR: serial enrollment requires a live, verified Hub image install with managed PostgreSQL, an explicit subscription, and the Release Hub origin." >&2
  exit 2
fi
if [[ "$PUBLISH_RELEASE_HUB" -eq 1 ]]; then
  if [[ -z "$RELEASE_HUB_URL" || -z "$RELEASE_VERSION" ]]; then
    echo "ERROR: --publish-release-hub requires both --release-hub-url and --release-version" >&2
    exit 2
  fi
fi
validate_safe_slug "--edition" "$EDITION"
case "$DEFAULT_LANG" in
  en|ko) ;;
  *)
    echo "ERROR: --default-lang must be 'en' or 'ko', got '${DEFAULT_LANG}'" >&2
    exit 2
    ;;
esac
if [[ -n "$STENCIL_PROFILE" ]]; then
  if [[ -L "$STENCIL_PROFILE" || ! -f "$STENCIL_PROFILE" ]]; then
    echo "ERROR: --stencil-profile must be a regular file: '${STENCIL_PROFILE}'" >&2
    exit 2
  fi
fi
if [[ -n "$RELEASE_HUB_URL" ]]; then
  if [[ ! "$RELEASE_HUB_URL" =~ ^https?://[A-Za-z0-9._:-]+$ ]]; then
    echo "ERROR: invalid --release-hub-url '${RELEASE_HUB_URL}' (expected origin URL without path/credentials)" >&2
    exit 2
  fi
  # With a trusted key and no program to check it, the images would be deployed without verification.
  if [[ -n "${FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64:-}" ]] && ! command -v "${FDAI_ENROLLMENT_HELPER:-fdai-hub}" >/dev/null 2>&1; then
    echo "ERROR: FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64 is set, but '${FDAI_ENROLLMENT_HELPER:-fdai-hub}', which verifies the Release signature, was not found. Install fdai-hub or set FDAI_ENROLLMENT_HELPER to its path. Nothing was changed." >&2
    exit 2
  fi
fi
if [[ -n "$RELEASE_CHANNEL" ]]; then
  case "$RELEASE_CHANNEL" in
    DEV|RELEASE_CANDIDATE|RELEASE) ;;
    *)
      echo "ERROR: --channel must be DEV, RELEASE_CANDIDATE, or RELEASE, got '${RELEASE_CHANNEL}'" >&2
      exit 2
      ;;
  esac
fi
if [[ -n "$SOURCE_ACR" ]]; then
  validate_safe_slug "--source-acr" "$SOURCE_ACR"
fi

STENCIL_ENV_ARGS=("FDAI_CONSOLE_V1_DEFAULT_LANG=${DEFAULT_LANG}")
if [[ -n "$STENCIL_PROFILE" ]]; then
  if ! command -v jq >/dev/null 2>&1; then
    echo "ERROR: jq is required to parse --stencil-profile" >&2
    exit 2
  fi
  STENCIL_ID_PARSED="$(jq -r '(.profile.stencil // .profile // .stencil // .) | .stencil_id // empty' "$STENCIL_PROFILE")"
  STENCIL_PANELS_CSV="$(jq -r '(.profile.stencil // .profile // .stencil // .) | (.enabled_panel_ids // []) | join(",")' "$STENCIL_PROFILE")"
  if [[ -z "$STENCIL_ID_PARSED" || -z "$STENCIL_PANELS_CSV" ]]; then
    echo "ERROR: --stencil-profile must contain non-empty stencil_id and enabled_panel_ids: '${STENCIL_PROFILE}'" >&2
    exit 2
  fi
  validate_safe_slug "stencil_id" "$STENCIL_ID_PARSED"
  STENCIL_ENV_ARGS+=(
    "FDAI_STENCIL_ID=${STENCIL_ID_PARSED}"
    "FDAI_STENCIL_ENABLED_PANELS=${STENCIL_PANELS_CSV}"
    "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1"
  )
elif [[ -n "$EDITION" ]]; then
  STENCIL_ENV_ARGS+=(
    "FDAI_STENCIL_EDITION=${EDITION}"
    "FDAI_STENCIL_ID=${EDITION}"
    "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1"
  )
fi

if [[ "$RUNTIME" == "aks" ]]; then
  DB_PROFILE_LABEL="$( [[ "$DATABASE_MODE" == "managed" ]] && echo "postgres-flex" || echo "postgres-aks" )"
else
  DB_PROFILE_LABEL="$( [[ "$DATABASE_MODE" == "managed" ]] && echo "postgres-flex" || echo "postgres-aca" )"
fi

if [[ "$DRY_RUN" == "1" && ( "$UPGRADE_EDITION_IN_PLACE" -eq 1 || "$ATTACH_UPGRADE_PROFILE" -eq 1 ) ]]; then
  apply_in_place_edition_upgrade
  exit 0
fi

# The programs that the installation needs on this computer.
require_local_tools() {
  local req_bin
  for req_bin in az jq openssl sha1sum sha256sum awk; do
    if ! command -v "$req_bin" >/dev/null 2>&1; then
      echo "ERROR: required tool '${req_bin}' not found on PATH" >&2
      exit 1
    fi
  done
  local -a _req_versions=(az jq)
  [[ "$RUNTIME" == "aks" ]] && _req_versions+=(kubectl)
  fdai_require_tool_versions "${_req_versions[@]}" || exit 1
  if [[ "$DATABASE_MODE" == "managed" && "$NETWORK_MODE" == "public" && "$UPGRADE_EDITION_IN_PLACE" -eq 0 && "$ATTACH_UPGRADE_PROFILE" -eq 0 && "$ACTIVATE_EXISTING" -eq 0 ]]; then
    if ! command -v psql >/dev/null 2>&1; then
      echo "ERROR: 'psql' (postgresql-client) is required for public Managed PostgreSQL migrations (or use --network-mode private-backends to run migrations via a VNet job)." >&2
      exit 1
    fi
  fi
  if [[ "$RUNTIME" == "aks" && "${AKS_DISABLE_LOCAL_ACCOUNTS:-0}" == "1" ]]; then
    if ! command -v kubelogin >/dev/null 2>&1; then
      echo "ERROR: 'kubelogin' is required on PATH when --aks-disable-local-accounts / FDAI_AKS_DISABLE_LOCAL_ACCOUNTS=1 is enabled." >&2
      exit 1
    fi
  fi
}

# Reads the Release Hub catalog, and sets RH_SELECTED_JSON, SOURCE_REGISTRY and IMAGE_TAG. It ends the
# script when the release cannot be installed. The plan check calls it in a subshell.
resolve_release_source() {
  if [[ -n "$RELEASE_HUB_URL" && -z "$VERIFIED_INSTALL_RELEASE" ]]; then
    echo "[deploy-console-azure] Verifying published catalog from Release Hub (${RELEASE_HUB_URL}/v1/catalog/export)..."
    RH_EXPORT_TMP="$(mktemp /tmp/.fdai-rh-export-XXXXXX.json)"
    TEMP_FILES+=("$RH_EXPORT_TMP")
    if ! curl --http1.1 -fsSL --connect-timeout 15 --max-time 30 --retry 4 --retry-delay 2 --retry-all-errors "${RELEASE_HUB_URL}/v1/catalog/export" -o "$RH_EXPORT_TMP"; then
      echo "ERROR: failed to fetch Release Hub catalog export from ${RELEASE_HUB_URL}/v1/catalog/export (refusing silent fallback)" >&2
      exit 1
    fi
    RH_REL_COUNT="$(jq -r '(.releases // []) | length' "$RH_EXPORT_TMP" 2>/dev/null || echo 0)"
    if [[ "${RH_REL_COUNT:-0}" -lt 1 ]]; then
      echo "ERROR: Release Hub catalog export at ${RELEASE_HUB_URL} contains 0 published releases" >&2
      exit 1
    fi
    RH_EXPORT_EXPIRES="$(jq -r '.expires_at // empty' "$RH_EXPORT_TMP" 2>/dev/null || true)"
    if [[ -n "$RH_EXPORT_EXPIRES" ]]; then
      NOW_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
      if [[ "$RH_EXPORT_EXPIRES" < "$NOW_UTC" || "$RH_EXPORT_EXPIRES" == "$NOW_UTC" ]]; then
        echo "ERROR: Release Hub catalog export at ${RELEASE_HUB_URL} has expired (expires_at=${RH_EXPORT_EXPIRES}, now=${NOW_UTC})" >&2
        exit 1
      fi
    fi
    if [[ -n "${FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64:-}" ]] && command -v "${FDAI_ENROLLMENT_HELPER:-fdai-hub}" >/dev/null 2>&1; then
      VERIFIED_INSTALL_RELEASE="$("${FDAI_ENROLLMENT_HELPER:-fdai-hub}" verify-installation-release "$RELEASE_HUB_URL" "${RELEASE_CHANNEL:-RELEASE}" "$RELEASE_VERSION")" || exit 1
      SOURCE_REGISTRY="$(jq -er '.registry | strings | select(length > 0)' <<<"$VERIFIED_INSTALL_RELEASE")"
      IMAGE_TAG="$(jq -er '.release_version | strings | select(length > 0)' <<<"$VERIFIED_INSTALL_RELEASE")"
      RH_LATEST_ID="$IMAGE_TAG"
      echo "[deploy-console-azure] Cryptographically verified Release Hub catalog (${RH_REL_COUNT} published releases; selected=${RH_LATEST_ID})"
    else
      _RH_SEMVER_SORT='sort_by((.id // "") | ltrimstr("v") | ltrimstr("V") | split("-")[0] | split(".") | map(tonumber? // 0))'
      _RH_HAS_OCI_REG='(((.manifest | fromjson?) // {}) | ((.distributions.oci.registry // .distributions.oci.source_acr // "") | length > 0) or (([.images[]? | select(type == "object") | (.image_ref // "") | select(contains("/"))] | length) > 0))'
      if [[ -n "$RELEASE_VERSION" ]]; then
        RH_SELECTED_JSON="$(jq -c --arg ver "$RELEASE_VERSION" '[.releases[] | select(.id == $ver and (.recalled_at // null) == null)] | last // empty' "$RH_EXPORT_TMP")"
      elif [[ -n "$RELEASE_CHANNEL" ]]; then
        if [[ "$BUILD_FROM_SOURCE" -eq 0 ]]; then
          RH_SELECTED_JSON="$(jq -c --arg ch "$RELEASE_CHANNEL" "[.releases[] | select((.recalled_at // null) == null and ((.channels // []) | index(\$ch) != null) and ${_RH_HAS_OCI_REG})] | ${_RH_SEMVER_SORT} | last // empty" "$RH_EXPORT_TMP")"
        fi
        if [[ -z "${RH_SELECTED_JSON:-}" ]]; then
          RH_SELECTED_JSON="$(jq -c --arg ch "$RELEASE_CHANNEL" "[.releases[] | select((.recalled_at // null) == null and ((.channels // []) | index(\$ch) != null))] | ${_RH_SEMVER_SORT} | last // empty" "$RH_EXPORT_TMP")"
        fi
      else
        # Without a choice, the newest release for customers, as the setup page shows it. A Hub without one uses the newest.
        if [[ "$BUILD_FROM_SOURCE" -eq 0 ]]; then
          RH_SELECTED_JSON="$(jq -c "[.releases[] | select((.recalled_at // null) == null and ((.channels // []) | index(\"RELEASE\") != null) and ${_RH_HAS_OCI_REG})] | ${_RH_SEMVER_SORT} | last // empty" "$RH_EXPORT_TMP")"
        fi
        if [[ -z "${RH_SELECTED_JSON:-}" && "$BUILD_FROM_SOURCE" -eq 0 ]]; then
          RH_SELECTED_JSON="$(jq -c "[.releases[] | select((.recalled_at // null) == null and ${_RH_HAS_OCI_REG})] | ${_RH_SEMVER_SORT} | last // empty" "$RH_EXPORT_TMP")"
        fi
        if [[ -z "${RH_SELECTED_JSON:-}" ]]; then
          RH_SELECTED_JSON="$(jq -c "[.releases[] | select((.recalled_at // null) == null)] | ${_RH_SEMVER_SORT} | last // empty" "$RH_EXPORT_TMP")"
        fi
      fi
      RH_LATEST_ID="$(printf '%s' "$RH_SELECTED_JSON" | jq -r '.id // empty' 2>/dev/null || true)"
      if [[ -z "$RH_LATEST_ID" ]]; then
        echo "ERROR: no published, non-recalled release matched version='${RELEASE_VERSION:-latest}' channel='${RELEASE_CHANNEL:-any}' on ${RELEASE_HUB_URL} (refusing recalled release fallback)" >&2
        exit 1
      fi
      echo "[deploy-console-azure] Read the Release Hub catalog (${RH_REL_COUNT} published releases; selected=${RH_LATEST_ID})"
      echo "[deploy-console-azure] WARNING: the Release signature was not checked, because no trusted public key is set. Deploy with fdai-up.sh --hub-public-key <trusted-public.pem> to check it." >&2
    fi

    if [[ -z "$VERIFIED_INSTALL_RELEASE" && "$PUBLISH_RELEASE_HUB" -eq 0 && "$BUILD_FROM_SOURCE" -eq 0 && -z "$SOURCE_ACR" && -n "$RH_LATEST_ID" ]]; then
      RH_MANIFEST_REG="$(printf '%s' "$RH_SELECTED_JSON" | jq -r '((.manifest | fromjson?) // {}) | (.distributions.oci.registry // .distributions.oci.source_acr // empty)' 2>/dev/null || true)"
      if [[ -z "$RH_MANIFEST_REG" ]]; then
        RH_OCI_REF="$(curl --http1.1 -fsSL --connect-timeout 15 --max-time 30 --retry 3 --retry-delay 2 --retry-all-errors "${RELEASE_HUB_URL}/v2/fdai/console-v1/manifests/${RH_LATEST_ID}" 2>/dev/null | jq -r '.annotations["org.opencontainers.image.ref.name"] // empty' 2>/dev/null || true)"
        if [[ -n "$RH_OCI_REF" && "$RH_OCI_REF" == */* ]]; then
          RH_MANIFEST_REG="${RH_OCI_REF%%/*}"
        fi
      fi
      if [[ -n "$RH_MANIFEST_REG" ]]; then
        SOURCE_REGISTRY="${RH_MANIFEST_REG#https://}"
        SOURCE_REGISTRY="${SOURCE_REGISTRY#http://}"
        SOURCE_REGISTRY="${SOURCE_REGISTRY%%/*}"
        if [[ "$IMAGE_TAG_EXPLICIT" -eq 0 ]]; then
          IMAGE_TAG="$RH_LATEST_ID"
        fi
        echo "[deploy-console-azure] Resolved Release Hub prebuilt registry '${SOURCE_REGISTRY}' for release '${IMAGE_TAG}' (cross-subscription import mode)"
      else
        echo "ERROR: Release '${RH_LATEST_ID}' on ${RELEASE_HUB_URL} has no prebuilt OCI container registry (distributions.oci.registry) and cannot be installed without --build-from-source. Select a release with published container images (e.g. from the RELEASE channel) or publish images for '${RH_LATEST_ID}' first." >&2
        exit 1
      fi
    fi
  fi

  if [[ -n "$SOURCE_ACR" && -z "$SOURCE_REGISTRY" ]]; then
    if [[ "$SOURCE_ACR" == *.* ]]; then
      SOURCE_REGISTRY="$SOURCE_ACR"
    else
      SOURCE_REGISTRY="${SOURCE_ACR}.azurecr.io"
    fi
  fi
}

# release_image_digest <component>: the digest that the selected release names, or nothing.
release_image_digest() {
  local digest=""
  if [[ -n "$VERIFIED_INSTALL_RELEASE" ]]; then
    digest="$(jq -r --arg comp "$1" '.images[$comp] // empty' <<<"$VERIFIED_INSTALL_RELEASE" 2>/dev/null || true)"
  elif [[ -n "${RH_SELECTED_JSON:-}" ]]; then
    digest="$(printf '%s' "$RH_SELECTED_JSON" | jq -r --arg comp "$1" '
      ((.manifest | fromjson?) // {}) as $m
      | (
          (if ($m.images | type) == "array" then
             ($m.images[]? | select(type == "object" and .component == $comp) | (.image_digest // .digest // empty))
           elif ($m.images | type) == "object" then
             ($m.images[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
           else empty end)
          // ($m.workloads[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
          // ($m.components[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
        ) // empty
    ' 2>/dev/null | head -n 1 || true)"
  fi
  [[ ! "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || printf '%s\n' "$digest"
}

# Before anything is copied: who signed the images of this release?
check_release_images() {
  local component component_dg
  signed_images=()
  signed_components=(console-v1 operator-service core-control-plane)
  [[ "$WITH_LIFECYCLE_AGENT" -eq 0 ]] || signed_components+=(lifecycle-agent)
  [[ "$DATABASE_MODE" != "self-hosted" && "$NETWORK_MODE" == "public" ]] || signed_components+=(pg-migrator)
  for component in "${signed_components[@]}"; do
    component_dg="$(release_image_digest "$component")"
    [[ -z "$component_dg" ]] || signed_images+=("fdai-${component}@${component_dg}")
  done
  if [[ "${#signed_images[@]}" -gt 0 ]]; then
    fdai_check_image_signatures deploy-console-azure "${RH_LATEST_ID:-$IMAGE_TAG}" "$SOURCE_REGISTRY" "${signed_images[@]}" || return 1
  else
    echo "[deploy-console-azure] WARNING: the image signatures were not checked, because no release names the image digests." >&2
  fi
}

# The part of the plan check that reads the release. It runs in a subshell, which keeps its values and its
# temporary file away from the installation.
check_planned_release() {
  trap 'rm -f "${RH_EXPORT_TMP:-}"' EXIT
  RH_EXPORT_TMP=""
  resolve_release_source
  if [[ -n "$SOURCE_REGISTRY" ]]; then check_release_images; fi
}

if [[ "$DRY_RUN" == "1" || "$PREVIEW_NAMES" == "1" ]]; then
  REGION_DISPLAY="${REGION:-auto-same-region}"
  REGION_SHORT_DISPLAY="$( [[ -n "$REGION" ]] && azure_region_short "$REGION" || echo "auto" )"
  DRY_SUB_HASH=""
  DRY_SUB_ID=""
  if [[ -n "$SUBSCRIPTION_ID" ]]; then
    DRY_SUB_ID="$SUBSCRIPTION_ID"
  elif [[ -n "${AZURE_SUBSCRIPTION_ID:-}" ]]; then
    DRY_SUB_ID="$AZURE_SUBSCRIPTION_ID"
  elif [[ -z "$RG" ]] && ! naming_pattern_active; then
    DRY_SUB_ID="$(az account show --query id -o tsv 2>/dev/null || true)"
  fi
  if [[ -n "$DRY_SUB_ID" ]]; then
    DRY_SUB_HASH="$(printf '%s' "$DRY_SUB_ID" | sha256sum | cut -c1-6)"
  fi
  resolve_all_resource_names "$REGION_SHORT_DISPLAY" "$DRY_SUB_HASH"
  REGION_SHORT="$REGION_SHORT_DISPLAY"
  ensure_fdai_base_tags
  RG_DISPLAY="$RG"
  if [[ "$PREVIEW_NAMES" == "1" ]]; then
    print_planned_resource_names
    exit 0
  fi
  echo "[deploy-console-azure] DRY-RUN plan (no Azure changes applied):"
  [[ -n "$SUBSCRIPTION_ID" ]] && echo "  subscription     : ${SUBSCRIPTION_ID}"
  echo "  runtime          : ${RUNTIME} (same-region co-located)"
  echo "  database_mode    : ${DATABASE_MODE} (${DB_PROFILE_LABEL})"
  echo "  deployment_mode  : ${DEPLOYMENT_MODE}"
  echo "  region           : ${REGION_DISPLAY}"
  echo "  resource_group   : ${RG_DISPLAY}"
  if (( ${#RESOURCE_TAGS[@]} > 0 )); then
    echo "  resource_tags    : ${RESOURCE_TAGS[*]}"
  fi
  DRY_VNET_NAME="$RESOLVED_VNET_NAME"
  if [[ "$VNET_CIDR_EXPLICIT" == "1" ]]; then
    if [[ "$RUNTIME" == "aks" ]]; then
      if [[ "$NETWORK_MODE" != "public" ]]; then
        echo "  vnet             : ${DRY_VNET_NAME} (${VNET_CIDR}; aks=${VNET_AKS_PREFIX}, pe=${VNET_AKS_PE_PREFIX}, overlay)"
      else
        echo "  vnet             : ${DRY_VNET_NAME} (${VNET_CIDR}; aks=${VNET_CIDR}, overlay)"
      fi
    else
      echo "  vnet             : ${DRY_VNET_NAME} (${VNET_CIDR}; aca=${VNET_ACA_PREFIX}, pe=${VNET_PE_PREFIX})"
    fi
  else
    echo "  vnet             : ${DRY_VNET_NAME} (auto-select first free /24 from reviewed pool; default ${VNET_POOL_DEFAULT%% *})"
  fi
  echo "  network_mode     : ${NETWORK_MODE} (private_dns=${PRIVATE_DNS_MODE}${PRIVATE_DNS_RG:+, dns_rg=${PRIVATE_DNS_RG}}, acr_sku=$([[ "$NETWORK_MODE" != "public" ]] && echo Premium || echo Basic))"
  [[ "$NETWORK_MODE" != "public" ]] && echo "  egress           : $(fdai_net_describe)"
  [[ -n "$CONSOLE_ALLOWED_CIDRS" ]] && echo "  console_cidrs    : ${CONSOLE_ALLOWED_CIDRS}"
  echo "  image_tag        : ${IMAGE_TAG} (skip_build=${SKIP_BUILD})"
  [[ -n "$RESUME_FROM" ]] && echo "  resume_from      : ${RESUME_FROM} (checkpoint hint; all stages state-verified)"
  echo "  reconcile_mode   : $([[ "$FORCE_RECONCILE" -eq 1 ]] && echo "force-reconcile" || echo "state-verified auto-skip + drift repair")"
  echo "  edition          : ${EDITION} (default_lang=${DEFAULT_LANG})"
  [[ -n "$STENCIL_PROFILE" ]] && echo "  stencil_profile  : ${STENCIL_PROFILE}"
  if [[ -n "$RELEASE_HUB_URL" ]]; then
    echo "  release_hub_url  : ${RELEASE_HUB_URL}"
    echo "  install_report   : $(fdai_installation_report_notice "$RELEASE_HUB_URL")"
  fi
  [[ -n "$RELEASE_CHANNEL" ]] && echo "  release_channel  : ${RELEASE_CHANNEL}"
  [[ -n "$SOURCE_ACR" ]] && echo "  source_acr       : ${SOURCE_ACR}"
  echo "  stencil_envs     : ${STENCIL_ENV_ARGS[*]}"
  echo "  key_vault        : ${KEY_VAULT_NAME} (application secrets; $([[ "$NETWORK_MODE" != "public" ]] && echo "Private Endpoint=${PE_KV_NAME}, public access=Disabled" || echo "public endpoint, Azure RBAC only"), soft_delete=7d, purge_protection=$([[ "$KEY_VAULT_PURGE_PROTECTION" == "1" ]] && echo on || echo off))"
  if [[ "$AI_MODEL_MODE" == "auto" ]]; then
    echo "  ai_model         : auto (use an existing Azure OpenAI account, otherwise create ${AI_ACCOUNT_NAME} with one chat model; usage is billed per token)"
  else
    echo "  ai_model         : existing (never create an Azure OpenAI account)"
  fi
  if [[ -n "${ENTRA_APP_ID:-}" ]]; then
    echo "  entra_app_auth   : pre-provisioned appId=${ENTRA_APP_ID} (display=${ENTRA_APP_NAME})"
  else
    echo "  entra_app_auth   : auto-create/reuse Entra app '${ENTRA_APP_NAME}' (requires Entra Application Developer / Cloud Application Administrator; or pass --entra-app-id)"
  fi
  [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]] && echo "  lifecycle_agent  : enabled (hub=${LIFECYCLE_HUB_URL}, key_id=${LIFECYCLE_HUB_KEY_ID})"
  if [[ "$RUNTIME" == "aca" ]]; then
    local_console_ingress=$([[ "$NETWORK_INTERNAL" == "1" ]] && echo "internal-only:5290 + Private DNS + Easy Auth v2" || echo "external:5290 + Easy Auth v2")
    echo "  compute_topology : ACA Environment (${ENV_NAME}) + ${CA_CORE_NAME} (internal:8014) + ${CA_OPERATOR_NAME} (internal:8010) + ${CA_CONSOLE_NAME} (${local_console_ingress})"
    if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
      if [[ "$EPHEMERAL_DB" == "1" ]]; then
        echo "  database_target  : ACA internal TCP app ${CA_POSTGRES_NAME}:5432 (pinned pgvector:pg16@sha256; mount=ephemeral-dev)"
      else
        echo "  database_target  : ACA internal TCP app ${CA_POSTGRES_NAME}:5432 (pinned pgvector:pg16@sha256; persistent=${STORAGE_TYPE}, sa=${STORAGE_ACCOUNT:-auto-provision}, share=${STORAGE_SHARE:-fdai-pgdata})"
      fi
    else
      if [[ "$NETWORK_MODE" != "public" ]]; then
        echo "  database_target  : Co-located Azure PostgreSQL Flexible Server (PG 16, Private Endpoint=${PE_PG_NAME}, publicNetworkAccess=Disabled, VNet migration job=${CAJ_MIGRATE_NAME})"
      else
        echo "  database_target  : Co-located Azure PostgreSQL Flexible Server (PG 16, SSL required, allow_azure_services=${ALLOW_AZURE_SERVICES_FIREWALL})"
      fi
    fi
  else
    local_aks_mode=$([[ "$NETWORK_MODE" == "full-private" ]] && echo "private-cluster" || echo "standard-cluster")
    echo "  compute_topology : AKS ${local_aks_mode} (${AKS_CLUSTER:-aks-fdai-console}) namespace=${K8S_NAMESPACE} service_type=${AKS_SERVICE_TYPE} + Key Vault secrets add-on"
    if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
      echo "  database_target  : AKS StatefulSet deploy_rs/k8s-postgres-statefulset.yaml (pinned pgvector:pg16@sha256, 32Gi managed-csi-premium PVC, NetworkPolicy, ClusterIP fdai-postgres:5432)"
    else
      if [[ "$NETWORK_MODE" != "public" ]]; then
        echo "  database_target  : Co-located Azure PostgreSQL Flexible Server (PG 16, Private Endpoint=${PE_PG_NAME}, publicNetworkAccess=Disabled, in-cluster migration Job)"
      else
        echo "  database_target  : Co-located Azure PostgreSQL Flexible Server (PG 16, SSL required, allow_azure_services=${ALLOW_AZURE_SERVICES_FIREWALL})"
      fi
    fi
  fi
  print_planned_resource_names
  # A missing or old tool stops the real installation, so the dry run must say it too.
  if [[ "${FDAI_SKIP_PLAN_CHECK:-0}" == "1" ]]; then fdai_require_tool_versions az jq || exit 1; else require_local_tools; fi
  if [[ "$RUNTIME" == "aca" && -n "$DRY_SUB_ID" ]]; then
    fdai_ready_version "$DRY_SUB_ID" "$RG" "$IMAGE_TAG" || exit 1
    fdai_ready_network_mode "$DRY_SUB_ID" "$RG" "$ENV_NAME" "$NETWORK_INTERNAL" "$NETWORK_MODE" || exit 1
  fi
  if [[ -n "$SUBSCRIPTION_ID" && "$ACTIVATE_EXISTING" -eq 0 ]]; then
    resolve_vnet_cidr "$RESOLVED_VNET_NAME"
    fdai_plan_check dry-run "$SUBSCRIPTION_ID" "$([[ "$BUILD_FROM_SOURCE" -eq 1 ]] || echo check_planned_release)" || exit 1
  fi
  exit 0
fi

require_local_tools

account_args=()
if [[ -n "$SUBSCRIPTION_ID" ]]; then account_args=(--subscription "$SUBSCRIPTION_ID"); fi
ACCOUNT_JSON="$(az account show "${account_args[@]}" --query '{subscription_id:id,tenant_id:tenantId,user_name:user.name,user_type:user.type,assigned_identity_info:user.assignedIdentityInfo}' -o json)"
SUB_ID="$(jq -er '.subscription_id | strings | select(length > 0) | ascii_downcase' <<<"$ACCOUNT_JSON")"
TENANT_ID="$(jq -er '.tenant_id | strings | select(length > 0) | ascii_downcase' <<<"$ACCOUNT_JSON")"
ACTIVE_AZ_USER="$(jq -r '.user_name // "unknown"' <<<"$ACCOUNT_JSON")"
ACTIVE_AZ_USER_TYPE="$(jq -r '.user_type // "unknown"' <<<"$ACCOUNT_JSON")"
ACTIVE_AZ_IDENTITY_INFO="$(jq -r '.assigned_identity_info // ""' <<<"$ACCOUNT_JSON")"
DEPLOYER_IS_MANAGED_IDENTITY=0
if [[ "$ACTIVE_AZ_USER" == "userAssignedIdentity" || "$ACTIVE_AZ_USER" == "systemAssignedIdentity" || "$ACTIVE_AZ_USER_TYPE" == "servicePrincipal" || -n "$ACTIVE_AZ_IDENTITY_INFO" ]]; then
  DEPLOYER_IS_MANAGED_IDENTITY=1
fi
if [[ -n "$ACTIVE_AZ_IDENTITY_INFO" ]]; then
  echo "[deploy-console-azure] Active Azure CLI identity: ${ACTIVE_AZ_USER} (${ACTIVE_AZ_IDENTITY_INFO}, type=${ACTIVE_AZ_USER_TYPE}, subscription=${SUB_ID}, tenant=${TENANT_ID})"
else
  echo "[deploy-console-azure] Active Azure CLI identity: ${ACTIVE_AZ_USER} (type=${ACTIVE_AZ_USER_TYPE}, subscription=${SUB_ID}, tenant=${TENANT_ID})"
fi
# Pin Azure ARM mutations/reads to the account that supplies the installation binding,
# while skipping tenant/global/REST subcommands that do not accept --subscription
# (e.g. `az ad`, `az rest`, `az extension`, `az account`) or calls that already pass it.
fdai_install_az_subscription_wrapper "$SUB_ID"
fdai_hold_install_lock "$SUB_ID" "$RG" || exit 1
fdai_init_cloud_endpoints
ARM_ENDPOINT="$FDAI_ARM_ENDPOINT"
[[ "$RUNTIME" != "aca" ]] || fdai_ready_version "$SUB_ID" "$RG" "$IMAGE_TAG" || exit 1
PG_DNS_SUFFIX="$FDAI_PG_DNS_SUFFIX"

# resolve_existing_rg_region -> prints RG location; rc 3 when the RG does not exist; exits on read failure
resolve_existing_rg_region() {
  local loc rc=0
  loc="$(az_read group show -n "$RG" --query location -o tsv)" || rc=$?
  if [[ "$rc" -eq 0 && -n "$loc" ]]; then
    printf '%s\n' "$loc"
    return 0
  fi
  if [[ "$rc" -eq 3 ]]; then
    return 3
  fi
  echo "ERROR: could not read the location of resource group '${RG}' (refusing to fall back to a default region, which would change resource names)." >&2
  exit 1
}

if [[ -n "${ENROLLMENT_TENANT:-}" ]]; then
  if [[ "${TENANT_ID,,}" != "${ENROLLMENT_TENANT,,}" || "${SUB_ID,,}" != "${SUBSCRIPTION_ID,,}" ]]; then
    echo "ERROR: Azure account does not match the approved serial enrollment target." >&2
    exit 2
  fi
  ENROLLMENT_HELPER="${FDAI_ENROLLMENT_HELPER:-fdai-hub}"
  if ! command -v "$ENROLLMENT_HELPER" >/dev/null 2>&1; then
    echo "ERROR: fdai-hub is required to redeem a customer installation serial." >&2
    exit 2
  fi
  if [[ "$ACTIVATE_EXISTING" -eq 0 ]]; then
    VERIFIED_INSTALL_RELEASE="$("$ENROLLMENT_HELPER" verify-installation-release "$RELEASE_HUB_URL" "${RELEASE_CHANNEL:-RELEASE}" "$RELEASE_VERSION")"
    release_commit="$(jq -er '.source_commit | strings | select(test("^[0-9a-f]{40}$"))' <<<"$VERIFIED_INSTALL_RELEASE")"
    if ! checkout_commit="$(git -C "$ROOT" rev-parse --verify HEAD)" || [[ "$checkout_commit" != "$release_commit" ]] ||
       ! migration_changes="$(git -C "$ROOT" status --porcelain --untracked-files=all --ignored=matching -- migrations)" ||
       [[ -n "$migration_changes" ]]; then
      echo "ERROR: use the exact signed Release checkout with unmodified migrations before enrolling this installation." >&2
      exit 2
    fi
    SOURCE_REGISTRY="$(jq -er '.registry | strings | select(length > 0)' <<<"$VERIFIED_INSTALL_RELEASE")"
    IMAGE_TAG="$(jq -er '.release_version | strings | select(length > 0)' <<<"$VERIFIED_INSTALL_RELEASE")"
    validate_safe_slug "signed Release image tag" "$IMAGE_TAG"
  fi
fi

if [[ "$ACTIVATE_EXISTING" -eq 1 ]]; then
  prepare_installation_licensing
  enroll_approved_installation
  exit 0
fi

if [[ "$UPGRADE_EDITION_IN_PLACE" -eq 1 || "$ATTACH_UPGRADE_PROFILE" -eq 1 ]]; then
  SUB_HASH="$(printf '%s' "$SUB_ID" | sha256sum | cut -c1-6)"
  if [[ -z "$REGION" ]]; then
    _rg_region_rc=0
    REGION="$(resolve_existing_rg_region)" || _rg_region_rc=$?
    if [[ "$_rg_region_rc" -ne 0 || -z "$REGION" ]]; then
      echo "ERROR: resource group '${RG}' not found; in-place edition upgrade requires an existing installation (or pass --region)." >&2
      exit 1
    fi
  fi
  if ! REGION_SHORT="$(azure_region_short "$REGION")"; then
    echo "ERROR: no short-region code is known for '${REGION}' (refusing to guess; resource names must match the existing deployment)." >&2
    exit 1
  fi
  resolve_all_resource_names "$REGION_SHORT" "$SUB_HASH"
  # Auto-discover actual deployed workload names in $RG when not explicitly overridden
  if [[ "$RUNTIME" == "aca" ]]; then
    _upg_apps_json="$(az containerapp list -g "$RG" -o json 2>/dev/null || echo '[]')"
    if [[ -z "$CA_CONSOLE_OVERRIDE" ]]; then
      _disc_con="$(jq -r '([.[] | select(any(.properties.template.containers[]?; (.image // "") | test("fdai-console-v1|console-v1"; "i")))] | .[0].name) // empty' <<<"$_upg_apps_json" 2>/dev/null || true)"
      [[ -n "$_disc_con" ]] && CA_CONSOLE_NAME="$_disc_con"
    fi
    if [[ -z "$CA_OPERATOR_OVERRIDE" ]]; then
      _disc_op="$(jq -r '([.[] | select(any(.properties.template.containers[]?; (.image // "") | test("fdai-operator-service|operator-service"; "i")))] | .[0].name) // empty' <<<"$_upg_apps_json" 2>/dev/null || true)"
      [[ -n "$_disc_op" ]] && CA_OPERATOR_NAME="$_disc_op"
    fi
    if [[ -z "$CA_CORE_OVERRIDE" ]]; then
      _disc_core="$(jq -r '([.[] | select(any(.properties.template.containers[]?; (.image // "") | test("fdai-core-control-plane|core-control-plane"; "i")))] | .[0].name) // empty' <<<"$_upg_apps_json" 2>/dev/null || true)"
      [[ -n "$_disc_core" ]] && CA_CORE_NAME="$_disc_core"
    fi
  elif [[ -z "$AKS_CLUSTER" ]]; then
    _disc_aks="$(az aks list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
    [[ -n "$_disc_aks" ]] && AKS_CLUSTER="$_disc_aks"
  fi
  apply_in_place_edition_upgrade
  exit 0
fi

resolve_active_principal_oid() {
  local tok payload oid
  tok="$(command az account get-access-token --subscription "$SUB_ID" --resource "${ARM_ENDPOINT}" --query accessToken -o tsv 2>/dev/null || true)"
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

DEPLOYER_PRINCIPAL_OID="$(resolve_active_principal_oid || true)"
EXPLICIT_DEPLOYER_OID=0
ENTRA_OWNER_ROLE_ASSIGNED=0
ENTRA_SP_OBJECT_ID=""
if [[ -n "${CONSOLE_OWNER:-}" ]]; then
  if [[ "$CONSOLE_OWNER" =~ ^[0-9a-fA-F-]{36}$ ]]; then
    FDAI_DEPLOYER_OID="$CONSOLE_OWNER"
  else
    _resolved_owner_oid="$(fdai_entra_user_id "$CONSOLE_OWNER" || true)"
    if [[ -z "$_resolved_owner_oid" && "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 0 && "${CONSOLE_OWNER,,}" == "${ACTIVE_AZ_USER,,}" ]]; then
      _resolved_owner_oid="$(az ad signed-in-user show --query id -o tsv </dev/null 2>/dev/null || true)"
    fi
    if [[ -n "$_resolved_owner_oid" && "$_resolved_owner_oid" =~ ^[0-9a-fA-F-]{36}$ ]]; then
      FDAI_DEPLOYER_OID="$_resolved_owner_oid"
      echo "[deploy-console-azure] Resolved --console-owner '${CONSOLE_OWNER}' -> Entra Object ID ${FDAI_DEPLOYER_OID}."
    elif [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 0 ]]; then
      # Continuing would make the deployer the Owner instead of the person who was named.
      echo "ERROR: --console-owner '${CONSOLE_OWNER}' does not match exactly one Microsoft Entra user that this account can read." >&2
      echo "       Check the address, or pass the user's Entra Object ID. Leave the option out to make the signed-in user the Owner." >&2
      exit 2
    else
      echo "[deploy-console-azure] WARN: Could not resolve --console-owner '${CONSOLE_OWNER}' via Microsoft Graph (likely Managed Identity without User.Read.All). Pass the user's Entra Object ID (UUID) directly or grant the Owner App Role after deployment." >&2
    fi
  fi
fi
if [[ -n "${FDAI_DEPLOYER_OID:-}" ]]; then
  if ! fdai_is_guid "$FDAI_DEPLOYER_OID"; then
    echo "ERROR: FDAI_DEPLOYER_OID / --console-owner '${FDAI_DEPLOYER_OID}' is not an Entra Object ID GUID." >&2
    exit 2
  fi
  EXPLICIT_DEPLOYER_OID=1
fi
DEPLOYER_OID="${FDAI_DEPLOYER_OID:-$(az ad signed-in-user show --query id -o tsv 2>/dev/null || true)}"
if [[ -z "$DEPLOYER_OID" || ! "$DEPLOYER_OID" =~ ^[0-9a-fA-F-]{36}$ ]]; then
  if [[ -n "${ACTIVE_AZ_USER:-}" && "$ACTIVE_AZ_USER" != "unknown" && "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 0 ]]; then
    DEPLOYER_OID="$(az ad user show --id "$ACTIVE_AZ_USER" --query id -o tsv 2>/dev/null || true)"
  fi
fi
if [[ -z "$DEPLOYER_OID" || ! "$DEPLOYER_OID" =~ ^[0-9a-fA-F-]{36}$ ]]; then
  if [[ -n "$DEPLOYER_PRINCIPAL_OID" ]]; then
    DEPLOYER_OID="$DEPLOYER_PRINCIPAL_OID"
  fi
fi
if ! fdai_is_guid "$DEPLOYER_OID"; then
  echo "ERROR: could not resolve the deployer's Entra Object ID (got '${DEPLOYER_OID:-<empty>}'); FDAI_MAINTAINERS requires a GUID." >&2
  echo "       Pass --console-owner <object-id-guid> or set FDAI_DEPLOYER_OID=<object-id-guid> (UPNs and identity names are not accepted)." >&2
  exit 1
fi
DEPLOYER_OID="${DEPLOYER_OID,,}"
SUB_HASH="$(printf '%s' "$SUB_ID" | sha256sum | cut -c1-6)"

# 1. Select region (co-located compute + database)
if [[ -z "$REGION" && -n "$RG" ]]; then
  # An existing resource group pins the region (names embed the short region code); only a brand-new
  # RG (not found) falls through to region selection. Read failures abort inside the helper.
  _rg_region_rc=0
  _existing_rg_region="$(resolve_existing_rg_region)" || _rg_region_rc=$?
  if [[ "$_rg_region_rc" -eq 0 && -n "$_existing_rg_region" ]]; then
    REGION="$(normalize_azure_region "$_existing_rg_region")"
    echo "[deploy-console-azure] Using existing resource group '${RG}' region '${REGION}'."
  fi
fi
if [[ -z "$REGION" ]]; then
  if [[ "$DATABASE_MODE" == "managed" ]]; then
    for candidate in koreacentral eastasia southeastasia westus3 westus2 eastus eastus2 northeurope westeurope; do
      cnt="$(az_retry rest --method get \
        --url "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/providers/Microsoft.DBforPostgreSQL/locations/${candidate}/capabilities?api-version=2023-06-01-preview" \
        --query "length(value[0].supportedServerEditions[].supportedServerSkus[?status=='Available' || status=='Visible'][])" \
        -o tsv 2>/dev/null || echo 0)"
      if [[ "${cnt:-0}" -gt 0 ]]; then
        REGION="$candidate"
        break
      fi
    done
    REGION="${REGION:-westus3}"
  else
    REGION="koreacentral"
  fi
fi

if ! REGION_SHORT="$(azure_region_short "$REGION")"; then
  echo "ERROR: no short-region code is known for '${REGION}' (refusing to guess resource names)." >&2
  exit 1
fi
resolve_all_resource_names "$REGION_SHORT" "$SUB_HASH"
# An installation that has the agent identity under its former name keeps it.
if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 && -n "$UAMI_AGENT_FORMER" ]] && ! az identity show -g "$RG" -n "$UAMI_AGENT" >/dev/null 2>&1 \
  && az identity show -g "$RG" -n "$UAMI_AGENT_FORMER" >/dev/null 2>&1; then
  UAMI_AGENT="$UAMI_AGENT_FORMER"
fi
ensure_fdai_base_tags
PG_RG="${EXISTING_PG_RG:-$RG}"
PG_USER="fdaiadmin"
PG_DB="fdai"
AKS_PG_HOST="fdai-postgres.${K8S_NAMESPACE}.svc.cluster.local"

print_planned_resource_names
fdai_installation_report_resolve deploy-console-azure "$RELEASE_HUB_URL" "$RG"
if [[ -t 0 && "$AUTO_APPROVE_NAMES" != "1" ]]; then
  read -r -p "[deploy-console-azure] Proceed with creating these Azure resources? [y/N] " _confirm_names
  case "$_confirm_names" in
    y|Y|yes|YES) ;;
    *)
      echo "[deploy-console-azure] Aborted before creating any Azure resources."
      exit 0
      ;;
  esac
fi

prepare_installation_licensing
if [[ -n "$ENROLLMENT_TENANT" ]]; then
  enroll_approved_installation
fi

echo "[deploy-console-azure] subscription=${SUB_ID} runtime=${RUNTIME} database=${DATABASE_MODE}(${DB_PROFILE_LABEL}) region=${REGION} rg=${RG} acr=${ACR_NAME}"

PROVIDERS=(Microsoft.ContainerRegistry Microsoft.ManagedIdentity Microsoft.OperationalInsights Microsoft.KeyVault)
if [[ "$RUNTIME" == "aca" ]]; then
  PROVIDERS+=(Microsoft.App)
  if [[ "$DATABASE_MODE" == "self-hosted" && "$EPHEMERAL_DB" == "0" ]]; then
    PROVIDERS+=(Microsoft.Storage Microsoft.Network)
  fi
else
  PROVIDERS+=(Microsoft.ContainerService Microsoft.Network)
fi
if [[ "$NETWORK_MODE" != "public" ]]; then
  PROVIDERS+=(Microsoft.Network)
fi
if [[ "$DATABASE_MODE" == "managed" ]]; then
  PROVIDERS+=(Microsoft.DBforPostgreSQL)
fi
# Deduplicate required providers while preserving order.
UNIQUE_PROVIDERS=()
for p in "${PROVIDERS[@]}"; do
  _seen=0
  for u in "${UNIQUE_PROVIDERS[@]:-}"; do
    [[ "$u" == "$p" ]] && _seen=1 && break
  done
  [[ "$_seen" -eq 0 ]] && UNIQUE_PROVIDERS+=("$p")
done

_RG_EXISTED_BEFORE=0
_PROVIDERS_RG_HEALTHY=0
STAGE_DRIFT_REASON=""
_RG_INFO_JSON="$(az group show -n "$RG" -o json 2>/dev/null || true)"
if [[ -n "$_RG_INFO_JSON" ]]; then
  _RG_EXISTED_BEFORE=1
  if can_auto_skip_stage; then
    _PROVIDERS_RG_HEALTHY=1
    if [[ "$RUNTIME" == "aca" ]] && ! az extension show --name containerapp >/dev/null 2>&1; then
      _PROVIDERS_RG_HEALTHY=0
      STAGE_DRIFT_REASON="Azure CLI 'containerapp' extension not installed"
    fi
    if [[ "$_PROVIDERS_RG_HEALTHY" -eq 1 ]]; then
      _REGISTERED_RPS="$(az provider list --query "[?registrationState=='Registered'].namespace" -o tsv 2>/dev/null || true)"
      for p in "${UNIQUE_PROVIDERS[@]}"; do
        if ! printf '%s\n' "$_REGISTERED_RPS" | grep -Fixq "$p"; then
          _PROVIDERS_RG_HEALTHY=0
          STAGE_DRIFT_REASON="Resource Provider '${p}' not Registered"
          break
        fi
      done
    fi
    if [[ "$_PROVIDERS_RG_HEALTHY" -eq 1 ]]; then
      _RG_TAGS_JSON="$(printf '%s' "$_RG_INFO_JSON" | jq -c '.tags // {}' 2>/dev/null || echo '{}')"
      if ! resource_has_required_tags "$_RG_TAGS_JSON"; then
        _PROVIDERS_RG_HEALTHY=0
      fi
    fi
  fi
fi

# Private network gate: runs before the resource group or any billable resource is created.
_NET_EXISTING=0
_NET_EXISTING_INTERNAL=false
if [[ "$NETWORK_MODE" != "public" ]]; then
  if [[ "$RUNTIME" == "aca" ]]; then
    _net_env="$(az containerapp env show -g "$RG" -n "$ENV_NAME" -o json 2>/dev/null || true)"
    if [[ -n "$_net_env" ]]; then
      _NET_EXISTING=1
      _NET_EXISTING_INTERNAL="$(jq -r '.properties.vnetConfiguration.internal // false' <<<"$_net_env")"
      _net_subnet="$(jq -r '.properties.vnetConfiguration.infrastructureSubnetId // empty' <<<"$_net_env")"
      [[ -n "$_net_subnet" ]] && SUBNET_ACA="${_net_subnet##*/}"
    fi
  else
    _net_aks="$(az aks show -g "$RG" -n "$AKS_CLUSTER" -o json 2>/dev/null || true)"
    if [[ -n "$_net_aks" ]]; then
      _NET_EXISTING=1
      _net_outbound="$(jq -r '.networkProfile.outboundType // empty' <<<"$_net_aks")"
      [[ "$_net_outbound" == "userDefinedRouting" || "$_net_outbound" == "userAssignedNATGateway" ]] && _NET_EXISTING_INTERNAL=true
    fi
  fi
  if [[ -n "$EGRESS_MODE" ]]; then
    resolve_vnet_cidr "$RESOLVED_VNET_NAME"
    if [[ "$RUNTIME" == "aks" && -z "${VNET_AKS_PE_PREFIX:-}" ]]; then
      echo "ERROR: AKS private mode requires VNet CIDR /24 or larger to carve AKS + PE subnets (got '${VNET_CIDR}')" >&2
      exit 2
    fi
  fi
  fdai_net_gate "$_NET_EXISTING" "$_NET_EXISTING_INTERNAL" "${VNET_CIDR:-}" \
    "/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.Network/virtualNetworks/${RESOLVED_VNET_NAME}" || exit $?
fi

# The last look before the first change. A finding that is certain stops here, not many minutes later.
if [[ "$ACTIVATE_EXISTING" -eq 0 ]]; then
  (
    [[ -n "${VNET_ACA_PREFIX:-}${VNET_AKS_PREFIX:-}" ]] || set_vnet_subnets "${VNET_CIDR:-${VNET_POOL_DEFAULT%% *}}"
    fdai_plan_check install "$SUB_ID" "$([[ "$BUILD_FROM_SOURCE" -eq 1 ]] || echo check_planned_release)"
  ) || exit 1
  [[ "$_RG_EXISTED_BEFORE" -eq 0 || "$PREPARE_NETWORK" == "1" ]] || fdai_drift_correct "$SUB_ID"
fi

if [[ "$_PROVIDERS_RG_HEALTHY" -eq 1 ]]; then
  echo "[deploy-console-azure] Skipping stage providers_rg (verified: RG '${RG}', ${#UNIQUE_PROVIDERS[@]} required providers, CLI extensions, and tags healthy)."
  emit_stage_skipped providers_rg
else
  if [[ "$_RG_EXISTED_BEFORE" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    report_stage_drift providers_rg
  fi
  emit_stage_start providers_rg
  if [[ "$RUNTIME" == "aca" ]]; then
    if ! az extension show --name containerapp >/dev/null 2>&1; then
      echo "[deploy-console-azure] Installing Azure CLI 'containerapp' extension (non-interactive)..."
      az extension add --name containerapp --upgrade --only-show-errors >/dev/null 2>&1 || true
      if ! az extension show --name containerapp >/dev/null 2>&1; then
        echo "ERROR: Failed to install required Azure CLI 'containerapp' extension. Install it with 'az extension add --name containerapp' and resume." >&2
        exit 1
      fi
    fi
  fi
  # Optional, so it never blocks: registering now saves a wait when the AI account is created later.
  if [[ "$AI_MODEL_MODE" == "auto" ]]; then az provider register -n Microsoft.CognitiveServices -o none >/dev/null 2>&1 || true; fi
  MISSING_PROVIDERS=()
  for p in "${UNIQUE_PROVIDERS[@]}"; do
    reg_state="$(az provider show -n "$p" --query registrationState -o tsv 2>/dev/null || true)"
    if [[ "$reg_state" != "Registered" ]]; then
      az provider register -n "$p" --wait >/dev/null 2>&1 || true
      reg_state="$(az provider show -n "$p" --query registrationState -o tsv 2>/dev/null || true)"
      if [[ "$reg_state" != "Registered" ]]; then
        MISSING_PROVIDERS+=("$p")
      fi
    fi
  done
  if [[ "${#MISSING_PROVIDERS[@]}" -gt 0 ]]; then
    echo "ERROR: Required Azure Resource Provider(s) are not registered (${MISSING_PROVIDERS[*]}). Current identity (${ACTIVE_AZ_USER:-unknown}) lacks subscription provider registration permission (Microsoft.Resources/subscriptions/providers/register/action)." >&2
    {
      echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_provider_admin) ---"
      echo "# Run as Azure Subscription Contributor or Owner (subscription scope), then click Test again or Verify & Resume in /setup:"
      echo "az account set --subscription \"${SUB_ID}\""
      for mp in "${MISSING_PROVIDERS[@]}"; do
        echo "az provider register --namespace \"${mp}\" --subscription \"${SUB_ID}\" --wait"
      done
      echo "--- FDAI_PRIVILEGED_HANDOFF_END ---"
    } >&2
    exit 1
  fi

  # C6: Best-effort registration for 7 runtime discovery Resource Providers (non-blocking; prints Admin Handoff CLI if absent).
  RUNTIME_DISCOVERY_PROVIDERS=(
    Microsoft.ResourceGraph
    Microsoft.PolicyInsights
    Microsoft.Security
    Microsoft.CostManagement
    Microsoft.ResourceHealth
    Microsoft.RecoveryServices
    Microsoft.Insights
  )
  MISSING_RUNTIME_PROVIDERS=()
  for rp in "${RUNTIME_DISCOVERY_PROVIDERS[@]}"; do
    rp_state="$(az provider show -n "$rp" --query registrationState -o tsv 2>/dev/null || true)"
    if [[ "$rp_state" != "Registered" ]]; then
      az provider register -n "$rp" >/dev/null 2>&1 || true
      if [[ "$rp" == "Microsoft.Insights" ]]; then
        for _ in 1 2 3 4 5; do
          rp_state="$(az provider show -n "$rp" --query registrationState -o tsv 2>/dev/null || true)"
          [[ "$rp_state" == "Registered" ]] && break
          sleep 3
        done
      else
        rp_state="$(az provider show -n "$rp" --query registrationState -o tsv 2>/dev/null || true)"
      fi
      if [[ "$rp_state" != "Registered" ]]; then
        MISSING_RUNTIME_PROVIDERS+=("$rp")
      fi
    fi
  done
  if [[ "${#MISSING_RUNTIME_PROVIDERS[@]}" -gt 0 ]]; then
    echo "[deploy-console-azure] WARN: Runtime discovery Resource Provider(s) not yet Registered (${MISSING_RUNTIME_PROVIDERS[*]}). Deployment continues; register them for full FDAI observation:" >&2
    for mrp in "${MISSING_RUNTIME_PROVIDERS[@]}"; do
      echo "  az provider register --namespace \"${mrp}\" --subscription \"${SUB_ID}\"" >&2
    done
  fi

  if [[ "$_RG_EXISTED_BEFORE" -eq 1 ]]; then
    echo "[deploy-console-azure] Resource group '${RG}' already exists; skipping az group create (RG-scoped Contributor compatible)."
    reconcile_resource_tags_best_effort "/subscriptions/${SUB_ID}/resourceGroups/${RG}"
    emit_stage_repaired providers_rg
  else
    _RG_FRESHLY_CREATED=1
    set +e
    RG_CREATE_ERR="$(az group create -n "$RG" -l "$REGION" ${AZ_TAG_CLI_ARGS[@]+"${AZ_TAG_CLI_ARGS[@]}"} -o none 2>&1)"
    RG_CREATE_RC=$?
    set -e
    if [[ "$RG_CREATE_RC" -ne 0 ]]; then
      if echo "$RG_CREATE_ERR" | grep -qiE "AuthorizationFailed|resourcegroups/write"; then
        RG_TAGS_CLI_FRAG="$(format_az_tags_cli_fragment)"
        echo "ERROR: Current Azure identity (${ACTIVE_AZ_USER:-unknown}) lacks Microsoft.Resources/subscriptions/resourcegroups/write to create resource group '${RG}': ${RG_CREATE_ERR}" >&2
        {
          echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rg_admin) ---"
          echo "# Run as Azure Subscription Contributor or Owner (subscription scope), then click Test again or Verify & Resume in /setup:"
          echo "az account set --subscription \"${SUB_ID}\""
          echo "az group create --name \"${RG}\" --location \"${REGION}\"${RG_TAGS_CLI_FRAG}"
          echo "# Also grant the installer account Contributor on the created RG if it is not already assigned:"
          if [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 && -n "${DEPLOYER_PRINCIPAL_OID:-}" ]]; then
            echo "az role assignment create --assignee-object-id \"${DEPLOYER_PRINCIPAL_OID}\" --assignee-principal-type ServicePrincipal --role \"Contributor\" --scope \"/subscriptions/${SUB_ID}/resourceGroups/${RG}\""
          else
            echo "az role assignment create --assignee \"${ACTIVE_AZ_USER:-<installer-upn>}\" --role \"Contributor\" --scope \"/subscriptions/${SUB_ID}/resourceGroups/${RG}\""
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
fdai_installation_report_remember deploy-console-azure "$SUB_ID" "$RG"
_RUN_FACTS_READY=1

if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  refresh_rg_inventory
fi

ensure_subnet_nsg_id() {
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

# Build the private network first so that every later resource starts with a working outbound path.
if [[ -n "$EGRESS_MODE" ]]; then
  _net_nsg="$(ensure_subnet_nsg_id "$RESOLVED_VNET_NAME")"
  if [[ "$RUNTIME" == "aks" ]]; then
    fdai_net_prepare_spoke "$RG" "$RESOLVED_VNET_NAME" "$REGION" "$VNET_CIDR" "$AKS_SUBNET_NAME" "$VNET_AKS_PREFIX" "$SUBNET_PE" "$VNET_AKS_PE_PREFIX" "$_net_nsg"
  else
    if _old_pe_subnet="$(fdai_net_database_named_subnet "$RG" "$RESOLVED_VNET_NAME" "$SUBNET_PE" "$VNET_PE_PREFIX")"; then
      echo "[deploy-console-azure] Keeping the existing Private Endpoint subnet '${_old_pe_subnet}' in '${RESOLVED_VNET_NAME}'."
      SUBNET_PE="$_old_pe_subnet"
    fi
    fdai_net_prepare_spoke "$RG" "$RESOLVED_VNET_NAME" "$REGION" "$VNET_CIDR" "$SUBNET_ACA" "$VNET_ACA_PREFIX" "$SUBNET_PE" "$VNET_PE_PREFIX" "$_net_nsg"
    # A VNet that existed before can hold the subnets in other ranges.
    VNET_ACA_PREFIX="$(fdai_net_subnet_range "$RG" "$RESOLVED_VNET_NAME" "$SUBNET_ACA" "$VNET_ACA_PREFIX")"
    VNET_PE_PREFIX="$(fdai_net_subnet_range "$RG" "$RESOLVED_VNET_NAME" "$SUBNET_PE" "$VNET_PE_PREFIX")"
  fi
  if [[ "$PREPARE_NETWORK" == "1" ]]; then
    echo "FDAI_NETWORK_VNET_CIDR=${VNET_CIDR}"
    fdai_net_probe "$RG" "$RESOLVED_VNET_NAME" "$REGION" "$VNET_CIDR" "$RUNTIME" "${RELEASE_HUB_URL:-}" || exit $?
    echo "[deploy-console-azure] NETWORK READY (${RESOLVED_VNET_NAME}); no workload was created. Rerun without --prepare-network to deploy."
    exit 0
  fi
  fdai_net_probe_start "$RG" "$RESOLVED_VNET_NAME" "$REGION" "$VNET_CIDR" "$RUNTIME" "${RELEASE_HUB_URL:-}"
fi

# 2. ACR (create if absent in subscription; Premium SKU required for Private Endpoint and production hardening)
ACR_SKU="Basic"
if [[ "$NETWORK_MODE" != "public" || "$DEPLOYMENT_MODE" == "production" ]]; then
  ACR_SKU="Premium"
fi
_ACR_STAGE_SKIPPED=0
_ACR_EXISTED_BEFORE=0
STAGE_DRIFT_REASON=""
if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  ACR_RG="$(az acr list --query "[?name=='${ACR_NAME}'].resourceGroup | [0]" -o tsv 2>/dev/null || true)"
  if [[ -z "$ACR_RG" ]] && az acr show -g "$RG" -n "$ACR_NAME" >/dev/null 2>&1; then
    ACR_RG="$RG"
  fi
  if [[ -n "$ACR_RG" ]]; then
    _ACR_EXISTED_BEFORE=1
    _ACR_INFO_JSON="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" -o json 2>/dev/null || true)"
    _ACR_PROV="$(printf '%s' "$_ACR_INFO_JSON" | jq -r '.provisioningState // empty' 2>/dev/null || true)"
    _ACR_EXISTING_SKU="$(printf '%s' "$_ACR_INFO_JSON" | jq -r '.sku.name // empty' 2>/dev/null || true)"
    _ACR_ADMIN_ENABLED="$(printf '%s' "$_ACR_INFO_JSON" | jq -r '.adminUserEnabled // false' 2>/dev/null || echo false)"
    _ACR_TAGS_JSON="$(printf '%s' "$_ACR_INFO_JSON" | jq -c '.tags // {}' 2>/dev/null || echo '{}')"
    if [[ "$_ACR_PROV" == "Failed" ]]; then
      STAGE_DRIFT_REASON="ACR '${ACR_NAME}' is in Failed provisioningState"
    elif can_auto_skip_stage; then
      _ACR_HEALTHY=1
      if [[ "$ACR_SKU" == "Premium" && "$_ACR_EXISTING_SKU" != "Premium" ]]; then
        _ACR_HEALTHY=0
        STAGE_DRIFT_REASON="ACR SKU is '${_ACR_EXISTING_SKU:-Basic}', expected 'Premium'"
      elif [[ "${_ACR_ADMIN_ENABLED,,}" == "true" ]]; then
        _ACR_HEALTHY=0
        STAGE_DRIFT_REASON="ACR adminUserEnabled is true (expected false)"
      elif ! resource_has_required_tags "$_ACR_TAGS_JSON"; then
        _ACR_HEALTHY=0
      fi
      if [[ "$_ACR_HEALTHY" -eq 1 ]]; then
        ACR_ID="$(printf '%s' "$_ACR_INFO_JSON" | jq -r '.id // empty')"
        ACR_LOGIN="$(printf '%s' "$_ACR_INFO_JSON" | jq -r '.loginServer // empty')"
        temporarily_allow_acr_public_for_ops
        if [[ -n "$RELEASE_HUB_URL" && -z "$VERIFIED_INSTALL_RELEASE" ]]; then
          if [[ -n "${FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64:-}" ]] && command -v "${FDAI_ENROLLMENT_HELPER:-fdai-hub}" >/dev/null 2>&1; then
            VERIFIED_INSTALL_RELEASE="$("${FDAI_ENROLLMENT_HELPER:-fdai-hub}" verify-installation-release "$RELEASE_HUB_URL" "${RELEASE_CHANNEL:-RELEASE}" "$RELEASE_VERSION")"
            SOURCE_REGISTRY="$(jq -er '.registry | strings | select(length > 0)' <<<"$VERIFIED_INSTALL_RELEASE")"
            IMAGE_TAG="$(jq -er '.release_version | strings | select(length > 0)' <<<"$VERIFIED_INSTALL_RELEASE")"
          elif [[ "$IMAGE_TAG_EXPLICIT" -eq 0 && -n "$RELEASE_VERSION" ]]; then
            IMAGE_TAG="$RELEASE_VERSION"
          elif [[ "$IMAGE_TAG_EXPLICIT" -eq 0 && "${ACR_DATA_PLANE_UNREACHABLE:-0}" != "1" ]]; then
            _EXISTING_TAG="$(az acr repository show-tags -n "$ACR_NAME" --repository fdai-console-v1 --orderby time_desc --top 1 -o tsv </dev/null 2>/dev/null || true)"
            [[ -n "$_EXISTING_TAG" ]] && IMAGE_TAG="$_EXISTING_TAG"
          fi
        fi
        _IMAGES_OK=0
        if acr_has_tag "fdai-console-v1" "$IMAGE_TAG" \
          && acr_has_tag "fdai-operator-service" "$IMAGE_TAG" \
          && acr_has_tag "fdai-core-control-plane" "$IMAGE_TAG"; then
          _IMAGES_OK=1
          if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]] && ! acr_has_tag "fdai-lifecycle-agent" "$IMAGE_TAG"; then
            _IMAGES_OK=0
            STAGE_DRIFT_REASON="missing image fdai-lifecycle-agent:${IMAGE_TAG} in ACR"
          fi
          if [[ "$_IMAGES_OK" -eq 1 && "$PUBLISH_RELEASE_HUB" -eq 1 ]] && ! acr_has_tag "fdai-release-hub" "$IMAGE_TAG"; then
            _IMAGES_OK=0
            STAGE_DRIFT_REASON="missing image fdai-release-hub:${IMAGE_TAG} in ACR"
          fi
          if [[ "$_IMAGES_OK" -eq 1 && "$BUILD_FROM_SOURCE" -eq 0 && ( "$DATABASE_MODE" == "self-hosted" || "$NETWORK_MODE" != "public" ) ]]; then
            if ! acr_has_tag "fdai-pg-migrator" "$IMAGE_TAG"; then
              _IMAGES_OK=0
              STAGE_DRIFT_REASON="missing image fdai-pg-migrator:${IMAGE_TAG} in ACR"
            elif [[ "$DATABASE_MODE" == "self-hosted" ]] && ! acr_has_tag "fdai-pgvector" "pg16"; then
              _IMAGES_OK=0
              STAGE_DRIFT_REASON="missing image fdai-pgvector:pg16 in ACR"
            fi
          fi
        elif [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" == "1" ]]; then
          STAGE_DRIFT_REASON="the image tags of a closed registry cannot be read from here, so the images are copied again"
        else
          STAGE_DRIFT_REASON="one or more core/operator/console images missing for tag '${IMAGE_TAG}'"
        fi
        if [[ "$_IMAGES_OK" -eq 1 ]]; then
          if acr_has_tag "fdai-pg-migrator" "$IMAGE_TAG"; then PREBUILT_MIGRATOR_AVAILABLE=1; fi
          if acr_has_tag "fdai-pgvector" "pg16"; then PREBUILT_PGVECTOR_AVAILABLE=1; fi
          _ACR_STAGE_SKIPPED=1
          echo "[deploy-console-azure] Skipping stage acr_images (verified: ACR '${ACR_NAME}' sku=${_ACR_EXISTING_SKU}, admin=false, tags & all '${IMAGE_TAG}' images ready)."
          if [[ "$NETWORK_MODE" == "public" ]]; then
            restore_acr_private_if_temporarily_opened
          fi
          emit_stage_skipped acr_images
        fi
      fi
    fi
  fi
fi

if [[ "$_ACR_STAGE_SKIPPED" -eq 0 ]]; then
  if [[ "$_ACR_EXISTED_BEFORE" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    report_stage_drift acr_images
  fi
  emit_stage_start acr_images
  ACR_RG="$(az acr list --query "[?name=='${ACR_NAME}'].resourceGroup | [0]" -o tsv 2>/dev/null || true)"
  if [[ -z "$ACR_RG" ]] && az acr show -g "$RG" -n "$ACR_NAME" >/dev/null 2>&1; then
    ACR_RG="$RG"
  fi
  if [[ -n "$ACR_RG" ]]; then
    _ACR_PROV_CUR="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query provisioningState -o tsv 2>/dev/null || true)"
    if [[ "$_ACR_PROV_CUR" == "Failed" ]]; then
      echo "[deploy-console-azure] Repair: deleting ACR '${ACR_NAME}' stuck in Failed provisioningState..."
      az acr delete -g "$ACR_RG" -n "$ACR_NAME" --yes -o none 2>/dev/null || true
      for _ in $(seq 1 20); do
        az acr show -g "$ACR_RG" -n "$ACR_NAME" >/dev/null 2>&1 || break
        sleep 3
      done
      ACR_RG=""
    fi
  fi
  if [[ -z "$ACR_RG" ]]; then
    az_tag_args_for_component "acr"
    if [[ "$NETWORK_MODE" != "public" && "${BUILD_FROM_SOURCE:-0}" -eq 0 ]]; then
      az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku "$ACR_SKU" --admin-enabled false \
        --public-network-enabled false --allow-trusted-services true "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
    else
      az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku "$ACR_SKU" --admin-enabled false "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
    fi
    ACR_RG="$RG"
  else
    if [[ "$NETWORK_MODE" != "public" || "$DEPLOYMENT_MODE" == "production" ]]; then
      EXISTING_ACR_SKU="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query sku.name -o tsv 2>/dev/null || true)"
      if [[ "$EXISTING_ACR_SKU" != "Premium" ]]; then
        echo "[deploy-console-azure] Upgrading ACR '${ACR_NAME}' from ${EXISTING_ACR_SKU:-Basic} to Premium for Private Endpoint / production hardening..."
        az acr update -g "$ACR_RG" -n "$ACR_NAME" --sku Premium -o none
      fi
    fi
    az acr update -g "$ACR_RG" -n "$ACR_NAME" --admin-enabled false -o none 2>/dev/null || true
    if [[ "$NETWORK_MODE" != "public" ]]; then
      # A registry without public access takes the server-side image copy only from trusted Azure services.
      az acr update -g "$ACR_RG" -n "$ACR_NAME" --allow-trusted-services true -o none 2>/dev/null || true
    fi
  fi
  if [[ "$ACR_SKU" == "Premium" ]]; then
    az acr config retention update -r "$ACR_NAME" --days 30 --status enabled --type UntaggedManifests -o none 2>/dev/null || true
  fi
  ACR_ID="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query id -o tsv)"
  reconcile_resource_tags_best_effort "$ACR_ID" "acr"
  ACR_LOGIN="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query loginServer -o tsv)"
  temporarily_allow_acr_public_for_ops
fi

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
    echo "[deploy-console-azure] WARN: VNet '${vnet_name}' uses custom DNS servers (${vnet_custom_dns}); ensure those DNS servers forward '${zone_name}' to Azure DNS (168.63.129.16) or container image pulls/DB connections may fail with 'no such host'." >&2
  fi
  if az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1; then
    local existing_pe_json existing_pe_prov existing_pe_target existing_pe_group
    existing_pe_json="$(az network private-endpoint show -g "$RG" -n "$pe_name" -o json 2>/dev/null || true)"
    existing_pe_prov="$(printf '%s' "$existing_pe_json" | jq -r '.provisioningState // empty')"
    existing_pe_target="$(printf '%s' "$existing_pe_json" | jq -r '.privateLinkServiceConnections[0].privateLinkServiceId // empty')"
    existing_pe_group="$(printf '%s' "$existing_pe_json" | jq -r '.privateLinkServiceConnections[0].groupIds[0] // empty')"
    if [[ "$existing_pe_prov" == "Failed" || "$(jq -r '.privateLinkServiceConnections[0].privateLinkServiceConnectionState.status // empty' <<<"$existing_pe_json")" == "Disconnected" ]]; then
      echo "[deploy-console-azure] Repair: recreating Private Endpoint '${pe_name}' that failed or lost the connection to its resource..."
      az network private-endpoint delete -g "$RG" -n "$pe_name" -o none
      for _ in $(seq 1 20); do
        az network private-endpoint show -g "$RG" -n "$pe_name" >/dev/null 2>&1 || break
        sleep 3
      done
      _LAST_PE_DNS_MUTATED=1
    elif [[ -n "$existing_pe_target" && "${existing_pe_target,,}" != "${target_id,,}" ]] || [[ -n "$existing_pe_group" && "${existing_pe_group,,}" != "${group_id,,}" ]]; then
      echo "[deploy-console-azure] Repair: recreating Private Endpoint '${pe_name}' (target/group changed from ${existing_pe_target##*/}:${existing_pe_group} to ${target_id##*/}:${group_id})..."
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
      echo "[deploy-console-azure] Repair: recreating DNS zone group 'default' on Private Endpoint '${pe_name}' (zone mismatch)..."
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
    echo "[deploy-console-azure] Skipping Private DNS VNet link on '${zone_name}' (--skip-dns-vnet-link enabled for Hub/Custom DNS)."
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

# ACR_LOCKED is 1 after this run proved the private endpoint and the closed registry.
ACR_LOCKED=0
lock_acr_private_endpoint() {
  local vnet_name="$1" pe_subnet="$2"
  [[ "$ACR_LOCKED" -eq 0 ]] || return 0
  echo "[deploy-console-azure] Binding ACR Private Endpoint (${PE_ACR_NAME}) and disabling public network access on ${ACR_NAME}..."
  ensure_private_endpoint_and_dns \
    "privatelink.azurecr.io" "registry" "$ACR_ID" \
    "$PE_ACR_NAME" "$PE_ACR_PSC_NAME" "$DNS_LINK_ACR_NAME" "$vnet_name" "$pe_subnet"
  local cur_pna
  cur_pna="$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv 2>/dev/null || echo Enabled)"
  if [[ "${cur_pna,,}" != "disabled" ]]; then
    az acr update -g "$ACR_RG" -n "$ACR_NAME" --public-network-enabled false --allow-trusted-services true -o none
    echo "[deploy-console-azure] Waiting 15s for Private ACR endpoint/DNS propagation..."
    sleep 15
  elif [[ "${_LAST_PE_DNS_MUTATED:-0}" -eq 1 ]]; then
    echo "[deploy-console-azure] Waiting 15s for newly bound Private ACR DNS propagation..."
    sleep 15
  fi
  RESTORE_ACR_PRIVATE_ON_EXIT=0
  ACR_LOCKED=1
}

bind_postgres_private_endpoint() {
  local vnet_name="$1" pe_subnet="$2"
  if [[ "$DATABASE_MODE" == "managed" && -n "$PRIVATE_PG_ID" ]]; then
    echo "[deploy-console-azure] Binding PostgreSQL Flexible Server Private Endpoint (${PE_PG_NAME}) on ${PG_SERVER}..."
    ensure_private_endpoint_and_dns \
      "privatelink.${PG_DNS_SUFFIX}" "postgresqlServer" "$PRIVATE_PG_ID" \
      "$PE_PG_NAME" "$PE_PG_PSC_NAME" "$DNS_LINK_PG_NAME" "$vnet_name" "$pe_subnet"
    local _pg_pna
    _pg_pna="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query network.publicNetworkAccess -o tsv 2>/dev/null || echo '')"
    if [[ "${_pg_pna,,}" != "disabled" ]]; then
      az postgres flexible-server update -g "$PG_RG" -n "$PG_SERVER" --public-access Disabled -o none
      _pg_pna="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query network.publicNetworkAccess -o tsv 2>/dev/null || echo '')"
    fi
    if [[ "${_pg_pna,,}" != "disabled" ]]; then
      echo "ERROR: Managed PostgreSQL '${PG_SERVER}' publicNetworkAccess is '${_pg_pna:-unknown}' after Private Endpoint binding (expected 'Disabled' in ${NETWORK_MODE} mode)." >&2
      exit 1
    fi
  fi
}

bind_key_vault_private_endpoint() {
  local vnet_name="$1" pe_subnet="$2"
  echo "[deploy-console-azure] Binding Key Vault Private Endpoint (${PE_KV_NAME}) on ${FDAI_KV_NAME}..."
  ensure_private_endpoint_and_dns \
    "$(fdai_kv_private_dns_zone)" "vault" "$FDAI_KV_ID" \
    "$PE_KV_NAME" "$PE_KV_PSC_NAME" "$DNS_LINK_KV_NAME" "$vnet_name" "$pe_subnet"
}

# start_private_endpoint_steps <vnet> <subnet> [with-registry] : the endpoints do not depend on each other.
# Lock the registry early only when this machine does not push or read images any more.
start_private_endpoint_steps() {
  if [[ "${3:-}" == "with-registry" ]]; then fdai_step_start registry-endpoint lock_acr_private_endpoint "$1" "$2"; fi
  if [[ "$DATABASE_MODE" == "managed" && -n "$PRIVATE_PG_ID" ]]; then
    fdai_step_start postgres-endpoint bind_postgres_private_endpoint "$1" "$2"
  fi
  fdai_step_start key-vault-endpoint bind_key_vault_private_endpoint "$1" "$2"
  if openai_endpoint_needed; then fdai_step_start openai-endpoint bind_openai_private_endpoint "$1" "$2"; fi
}
# finish_private_endpoint_steps <vnet> <subnet> : call it after fdai_step_wait.
finish_private_endpoint_steps() {
  if fdai_step_ok registry-endpoint; then
    ACR_LOCKED=1
    RESTORE_ACR_PRIVATE_ON_EXIT=0
  fi
  if ! fdai_step_ok postgres-endpoint; then bind_postgres_private_endpoint "$1" "$2"; fi
  if ! fdai_step_ok key-vault-endpoint; then bind_key_vault_private_endpoint "$1" "$2"; fi
  if openai_endpoint_needed && ! fdai_step_ok openai-endpoint; then retry_openai_private_endpoint "$1" "$2"; fi
}

# Which identity may read which secret. Core never gets the Easy Auth assertion key.
key_vault_grant_pairs() {
  KEY_VAULT_GRANTS=(
    "${UAMI_CONSOLE_PRINCIPAL}|fdai-database-url" "${UAMI_CONSOLE_PRINCIPAL}|easy-auth-assertion-key"
    "${UAMI_CONSOLE_PRINCIPAL}|operator-control-token"
    "${UAMI_OPERATOR_PRINCIPAL}|fdai-database-url" "${UAMI_OPERATOR_PRINCIPAL}|easy-auth-assertion-key"
    "${UAMI_OPERATOR_PRINCIPAL}|operator-control-token"
    "${UAMI_CORE_PRINCIPAL}|fdai-database-url" "${UAMI_CORE_PRINCIPAL}|operator-control-token"
    # Settings saves entered secrets here; the Operator API stores the address of a Slack installation.
    "${UAMI_CONSOLE_PRINCIPAL}|${FDAI_KV_SETTINGS_SECRET}|write" "${UAMI_OPERATOR_PRINCIPAL}|${FDAI_KV_SETTINGS_SECRET}|write"
    "${UAMI_CORE_PRINCIPAL}|${FDAI_KV_SETTINGS_SECRET}" "${UAMI_CORE_PRINCIPAL}|${FDAI_KV_OBSERVER_KEY_SECRET}"
  )
  if [[ "$RUNTIME" == "aca" ]]; then
    KEY_VAULT_GRANTS+=("${UAMI_CONSOLE_PRINCIPAL}|microsoft-provider-authentication-secret")
  fi
  if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
    KEY_VAULT_GRANTS+=("${UAMI_CONSOLE_PRINCIPAL}|pg-password" "${UAMI_CONSOLE_PRINCIPAL}|pg-server-tls")
  fi
  if [[ -n "${LICENSING_CREDENTIAL:-}" ]]; then
    KEY_VAULT_GRANTS+=("${UAMI_CORE_PRINCIPAL}|installation-credential" "${UAMI_CORE_PRINCIPAL}|entitlement-recipient")
  fi
}

# CA certificate of the self-hosted PostgreSQL. It stays empty for a managed database.
PG_CA_PEM=""

# prepare_pg_tls <current bundle or empty> <database host>
# Sets PG_TLS_PEM and PG_CA_PEM. Keeps the current certificate while it is usable; PG_TLS_NEW=1 otherwise.
prepare_pg_tls() {
  PG_TLS_NEW=0
  if [[ -n "$1" ]] && fdai_pg_tls_usable "$1" "$2"; then
    PG_TLS_PEM="$1"
  else
    echo "[deploy-console-azure] Creating the TLS certificate of the self-hosted PostgreSQL ($2)..."
    PG_TLS_PEM="$(fdai_pg_tls_generate "$2")"
    PG_TLS_NEW=1
  fi
  PG_CA_PEM="$(fdai_pg_tls_ca "$PG_TLS_PEM")"
  if [[ "$IMAGE_TAG" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] && ! fdai_version_ge "$IMAGE_TAG" 0.5.18; then
    echo "[deploy-console-azure] WARN: app images before 0.5.18 cannot check the certificate of the self-hosted PostgreSQL and will not connect. Use 0.5.18 or later." >&2
  fi
}

# The apps of expand-enterprise-topology.sh read the same database URL. They need the CA file before the URL
# asks for it, and a new start after the URL was stored (argument "mark"): until then they connect without TLS.
ENTERPRISE_ACA_WORKLOADS=(containerApps/ca-fdai-executor containerApps/ca-fdai-ingestion containerApps/ca-fdai-doc-worker jobs/caj-fdai-canary jobs/caj-fdai-cost-collector)
ENTERPRISE_AKS_WORKLOADS=(deployment/fdai-isolated-executor deployment/fdai-document-ingestion-api deployment/fdai-document-processing-worker cronjob/fdai-canary cronjob/fdai-cost-collector)

mount_pg_ca_on_enterprise_aca() {
  local mark="${1:-}" resource id json secrets rc
  [[ -n "$PG_CA_PEM" ]] || return 0
  for resource in "${ENTERPRISE_ACA_WORKLOADS[@]}"; do
    id="/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/${resource}"
    rc=0
    json="$(az_read rest --method GET --uri "${ARM_ENDPOINT}${id}?api-version=2025-01-01" -o json)" || rc=$?
    [[ "$rc" -eq 3 ]] && continue
    [[ "$rc" -eq 0 ]] || return 1
    if fdai_pg_tls_aca_has_ca "$PG_CA_PEM" "$json" && { [[ -z "$mark" ]] || fdai_pg_tls_aca_client_marked "$json"; }; then
      continue
    fi
    secrets="$(az_read rest --method POST --uri "${ARM_ENDPOINT}${id}/listSecrets?api-version=2025-01-01" --query value -o json)" || return 1
    echo "[deploy-console-azure] Giving '${resource##*/}' the ${mark:+TLS URL and the }CA certificate of the database..."
    # The secrets reach jq through a file descriptor, never as an argument.
    jq -c --slurpfile secrets <(fdai_kv_strip_ref_values <<<"$secrets") \
      '{properties:{configuration:{secrets:$secrets[0]}, template:(.properties.template | del(.revisionSuffix))}}' <<<"$json" \
      | fdai_pg_tls_aca_mount "$PG_CA_PEM" | if [[ -n "$mark" ]]; then fdai_pg_tls_aca_mark_client; else cat; fi \
      | fdai_aca_send_with_refs PATCH "$id" || return 1
  done
}

mount_pg_ca_on_enterprise_aks() {
  local workload json
  [[ -n "$PG_CA_PEM" ]] || return 0
  for workload in "${ENTERPRISE_AKS_WORKLOADS[@]}"; do
    json="$(kubectl -n "$K8S_NAMESPACE" get "$workload" --ignore-not-found -o json </dev/null)" || return 1
    [[ -n "$json" ]] || continue
    grep -qF "$(fdai_sha256 <<<"$PG_CA_PEM")" <<<"$json" && continue
    echo "[deploy-console-azure] Giving '${workload}' the CA certificate of the database..."
    fdai_pg_tls_aks_mount "$PG_CA_PEM" <<<"$json" | kubectl -n "$K8S_NAMESPACE" replace -f - >/dev/null || return 1
  done
}

# refresh_enterprise_aks_pg_clients [<ENV KEY> <value>]... : starts the enterprise workloads again when they may
# still hold the database URL of an earlier version. The arguments are the values that the vault has now.
refresh_enterprise_aks_pg_clients() {
  local workload json class
  [[ -n "$PG_CA_PEM" ]] || return 0
  # Their Kubernetes Secrets keep the old values until they are replaced.
  for class in fdai-kv-executor fdai-kv-ingestion; do
    fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" "$class" "$@" || return 1
  done
  for workload in "${ENTERPRISE_AKS_WORKLOADS[@]}"; do
    json="$(kubectl -n "$K8S_NAMESPACE" get "$workload" --ignore-not-found -o json </dev/null)" || return 1
    [[ -n "$json" ]] || continue
    jq -e 'any(.. | objects | .annotations? // empty; .["fdai.io/pg-client"] == "verify-full")' <<<"$json" >/dev/null && continue
    echo "[deploy-console-azure] Starting '${workload}' again with the TLS URL of the database..."
    jq -c 'if .kind == "CronJob" then .spec.jobTemplate.spec.template.metadata.annotations["fdai.io/pg-client"] = "verify-full"
      else .spec.template.metadata.annotations["fdai.io/pg-client"] = "verify-full" end' <<<"$json" \
      | kubectl -n "$K8S_NAMESPACE" replace -f - >/dev/null || return 1
    [[ "$workload" == cronjob/* ]] || fdai_kv_aks_rollout "$K8S_NAMESPACE" "$workload" || return 1
  done
}

# report_pg_tls_required <output of fdai_pg_tls_require_script>
report_pg_tls_required() {
  local result
  result="$(grep -oE 'FDAI_PG_TLS=(required|waiting.*)' <<<"$1" | tail -n 1)" || true
  case "$result" in
    FDAI_PG_TLS=required) echo "[deploy-console-azure] The self-hosted PostgreSQL refuses connections without TLS (verified)." ;;
    FDAI_PG_TLS=waiting*) echo "[deploy-console-azure] WARNING: the self-hosted PostgreSQL still accepts connections without TLS, because these clients use them: ${result#FDAI_PG_TLS=waiting }. Update them, then run this script again." >&2 ;;
    *) return 1 ;;
  esac
}

# Last step of an installation: every client has the TLS URL now, so the database can refuse the others.
require_pg_tls_aks() {
  local out
  [[ -n "$PG_CA_PEM" ]] || return 0
  out="$(fdai_pg_tls_require_script | kubectl -n "$K8S_NAMESPACE" exec -i fdai-postgres-0 -c postgres -- env PGUSER="$PG_USER" PGDATABASE="$PG_DB" \
      /bin/sh -c 'export PGPASSWORD="$POSTGRES_PASSWORD" FDAI_PG_CHECK_HOST="$(hostname -i | cut -d" " -f1)"; exec /bin/sh -s' 2>&1)" || true
  if ! report_pg_tls_required "$out"; then
    echo "ERROR: could not make the self-hosted PostgreSQL refuse connections without TLS: $(tail -n 3 <<<"$out"). The apps are running; resume to try again." >&2
    return 1
  fi
}

require_pg_tls_aca() {
  local id app exec_name status out
  [[ -n "$PG_CA_PEM" ]] || return 0
  id="/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${CAJ_MIGRATE_NAME}"
  echo "[deploy-console-azure] Making ${CA_POSTGRES_NAME} refuse connections without TLS..."
  app="$(az_read containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" -o json)" || return 1
  # Same image and registry access as the database itself. The job succeeds only when the database refuses
  # connections without TLS; the log is needed only to explain anything else.
  jq -c --argjson secrets "$(fdai_kv_ref_json "$UAMI_CONSOLE_ID" pg-password)" --arg uamiId "$UAMI_CONSOLE_ID" --arg host "$CA_POSTGRES_NAME" \
    --arg user "$PG_USER" --arg db "$PG_DB" --arg ca "${FDAI_PG_CA_DIR}/ca.crt" --arg cmd "$(fdai_pg_tls_require_script)" \
    --argjson tags "$(az_tags_json_for_component "db-migrator")" '
    {location, identity: {type: "UserAssigned", userAssignedIdentities: {($uamiId): {}}},
     properties: {
       environmentId: (.properties.environmentId // .properties.managedEnvironmentId),
       configuration: {triggerType: "Manual", replicaTimeout: 300, replicaRetryLimit: 0,
         manualTriggerConfig: {replicaCompletionCount: 1, parallelism: 1},
         registries: (.properties.configuration.registries // []), secrets: $secrets},
       template: {containers: [{name: "require-tls", image: .properties.template.containers[0].image, command: ["/bin/sh"], args: ["-c", $cmd],
         resources: {cpu: 0.25, memory: "0.5Gi"},
         env: [{name: "PGHOST", value: $host}, {name: "FDAI_PG_CHECK_HOST", value: $host}, {name: "PGPORT", value: "5432"},
           {name: "PGUSER", value: $user}, {name: "PGDATABASE", value: $db}, {name: "PGPASSWORD", secretRef: "pg-password"},
           {name: "PGSSLMODE", value: "verify-full"}, {name: "PGSSLROOTCERT", value: $ca}]}]}
     }} + (if ($tags | length) > 0 then {tags: $tags} else {} end)' <<<"$app" \
    | fdai_pg_tls_aca_mount "$PG_CA_PEM" | fdai_aca_send_with_refs PUT "$id" || return 1
  run_aca_job_execution "$CAJ_MIGRATE_NAME" 80 || return 1
  exec_name="$ACA_JOB_EXEC"
  status="$ACA_JOB_STATUS"
  out="FDAI_PG_TLS=required"
  if [[ "$status" != Succeeded ]]; then
    out="$(az containerapp job logs show -g "$RG" -n "$CAJ_MIGRATE_NAME" --execution "$exec_name" --container require-tls --tail 40 --format text 2>/dev/null || true)"
  fi
  az containerapp job delete -g "$RG" -n "$CAJ_MIGRATE_NAME" --yes >/dev/null 2>&1 || true
  if ! report_pg_tls_required "$out"; then
    echo "ERROR: could not make the self-hosted PostgreSQL refuse connections without TLS (job ${exec_name}: ${status:-unknown}): $(tail -n 3 <<<"$out"). The apps are running; resume to try again." >&2
    return 1
  fi
}

# Read-only check for the stage skip; sets STAGE_DRIFT_REASON when something is missing.
key_vault_is_ready() {
  if ! fdai_kv_load "$KEY_VAULT_NAME"; then
    STAGE_DRIFT_REASON="Key Vault '${KEY_VAULT_NAME}' missing"
    return 1
  fi
  if [[ "$NETWORK_MODE" != "public" && "$FDAI_KV_PUBLIC_ACCESS" != "disabled" ]]; then
    STAGE_DRIFT_REASON="Key Vault '${KEY_VAULT_NAME}' accepts public traffic"
    return 1
  fi
  key_vault_grant_pairs
  if [[ -n "$(fdai_kv_missing_grants "${KEY_VAULT_GRANTS[@]}")" ]]; then
    STAGE_DRIFT_REASON="missing read access to Key Vault '${KEY_VAULT_NAME}' secrets"
    return 1
  fi
}

ensure_key_vault_grants() {
  local rc=0
  key_vault_grant_pairs
  fdai_kv_ensure_grants "${KEY_VAULT_GRANTS[@]}" || rc=$?
  [[ "$rc" -eq 0 ]] && return 0
  if [[ "$rc" -eq 2 ]]; then
    echo "ERROR: Current Azure identity (${ACTIVE_AZ_USER:-unknown}) lacks Microsoft.Authorization/roleAssignments/write on Key Vault '${FDAI_KV_NAME}'." >&2
    print_azure_rbac_handoff
  fi
  exit 1
}

# 3. Verify Release Hub catalog (when requested) and either import prebuilt ACR images or build from source.
PGVECTOR_PINNED_IMAGE="$FDAI_PGVECTOR_PINNED_IMAGE"

import_pgvector_image() {
  local pg_src pg_dg="${PGVECTOR_PINNED_IMAGE##*@}"
  if acr_has_tag "fdai-pgvector" "pg16"; then
    echo "[deploy-console-azure] Reusing existing ${ACR_NAME}/fdai-pgvector:pg16 (already imported)."
    PREBUILT_PGVECTOR_AVAILABLE=1
    return 0
  fi
  for pg_src in "${SOURCE_REGISTRY:+${SOURCE_REGISTRY}/fdai-pgvector@${pg_dg}}" "${SOURCE_REGISTRY:+${SOURCE_REGISTRY}/fdai/pgvector@${pg_dg}}" "docker.io/pgvector/pgvector@${pg_dg}"; do
    [[ -n "$pg_src" ]] || continue
    if az acr import -n "$ACR_NAME" --source "$pg_src" -t "fdai-pgvector:pg16" --force -o none 2>/dev/null; then
      echo "[deploy-console-azure] Imported ${pg_src} -> ${ACR_NAME}/fdai-pgvector:pg16"
      PREBUILT_PGVECTOR_AVAILABLE=1
      return 0
    fi
  done
  return 1
}

if [[ "$_ACR_STAGE_SKIPPED" -eq 0 ]]; then
resolve_release_source

if [[ -n "$SOURCE_REGISTRY" ]]; then
  echo "[deploy-console-azure] Importing prebuilt images from registry '${SOURCE_REGISTRY}' into '${ACR_NAME}' (no silent source fallback)..."
  # Before anything is copied: who signed the images of this release?
  check_release_images || exit 1
  # Keep these copies in order. The images share layers, and Azure makes copies of the same layer wait for each
  # other: a new registry took 7 minutes at the same time (2026-12-27) and under 2 minutes in order.
  for pair in "fdai-console-v1:console-v1" "fdai-operator-service:operator-service" "fdai-core-control-plane:core-control-plane"; do
    dst_repo="${pair%%:*}"
    src_alt="${pair##*:}"
    imported=0
    src_selector=":${IMAGE_TAG}"
    if [[ -n "$VERIFIED_INSTALL_RELEASE" ]]; then
      pinned_image="$(application_image "$src_alt")" || exit 1
      src_selector="@${pinned_image##*@}"
    elif manifest_dg="$(release_image_digest "$src_alt")"; [[ -n "$manifest_dg" ]]; then
      src_selector="@${manifest_dg}"
      # A closed registry cannot be asked for the digest later, but the release names it.
      [[ "$src_alt" != "core-control-plane" ]] || CORE_IMAGE_REF="${ACR_LOGIN}/${dst_repo}@${manifest_dg}"
    fi
    src_repo_candidates=("$dst_repo" "fdai/${src_alt}" "$src_alt")
    for src_repo in "${src_repo_candidates[@]}"; do
      if [[ "$BUILD_FROM_SOURCE" -eq 0 ]] && acr_has_tag "$dst_repo" "$IMAGE_TAG"; then
        echo "[deploy-console-azure] Reusing existing ${ACR_NAME}/${dst_repo}:${IMAGE_TAG} (already imported)."
        imported=1
        break
      fi
      if az acr import -n "$ACR_NAME" --source "${SOURCE_REGISTRY}/${src_repo}${src_selector}" -t "${dst_repo}:${IMAGE_TAG}" --force -o none 2>/dev/null; then
        echo "[deploy-console-azure] Imported ${SOURCE_REGISTRY}/${src_repo}${src_selector} -> ${ACR_NAME}/${dst_repo}:${IMAGE_TAG}"
        imported=1
        break
      fi
    done
    if [[ "$imported" -ne 1 ]]; then
      echo "ERROR: required prebuilt image '${dst_repo}:${IMAGE_TAG}' not found or not pullable from '${SOURCE_REGISTRY}' (refusing silent source build fallback)" >&2
      if [[ "$NETWORK_MODE" != "public" ]]; then
        echo "If the image exists, let trusted Azure services reach the private registry and resume: az acr update -g ${ACR_RG} -n ${ACR_NAME} --allow-trusted-services true" >&2
      fi
      exit 1
    fi
  done
  if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
    if [[ "$BUILD_FROM_SOURCE" -eq 0 ]] && acr_has_tag "fdai-lifecycle-agent" "$IMAGE_TAG"; then
      echo "[deploy-console-azure] Reusing existing ${ACR_NAME}/fdai-lifecycle-agent:${IMAGE_TAG} (already imported)."
    else
      # Pin the agent to the digest in the signed release manifest (same sources as core/operator/console).
      agent_dg="$(release_image_digest lifecycle-agent)"
      if [[ "$agent_dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
        agent_selector="@${agent_dg}"
      elif [[ "$ALLOW_UNPINNED_AGENT" == "1" ]]; then
        echo "[deploy-console-azure] WARN: --allow-unpinned-agent: release manifest has no pinned 'lifecycle-agent' digest; importing mutable tag ':${IMAGE_TAG}'." >&2
        agent_selector=":${IMAGE_TAG}"
      else
        echo "ERROR: --with-lifecycle-agent requires a 'lifecycle-agent' sha256 digest in the signed release manifest (refusing unpinned ':${IMAGE_TAG}'); pass --allow-unpinned-agent to accept a mutable tag." >&2
        exit 1
      fi
      agent_imported=0
      for agent_src in "fdai-lifecycle-agent" "fdai/lifecycle-agent" "lifecycle-agent"; do
        if az acr import -n "$ACR_NAME" --source "${SOURCE_REGISTRY}/${agent_src}${agent_selector}" -t "fdai-lifecycle-agent:${IMAGE_TAG}" --force -o none 2>/dev/null; then
          echo "[deploy-console-azure] Imported ${SOURCE_REGISTRY}/${agent_src}${agent_selector} -> ${ACR_NAME}/fdai-lifecycle-agent:${IMAGE_TAG}"
          agent_imported=1
          break
        fi
      done
      if [[ "$agent_imported" -ne 1 ]]; then
        echo "ERROR: --with-lifecycle-agent requires prebuilt image 'fdai-lifecycle-agent:${IMAGE_TAG}' in '${SOURCE_REGISTRY}' (or use --build-from-source)." >&2
        exit 1
      fi
    fi
  fi
  if [[ "$DATABASE_MODE" == "self-hosted" || "$NETWORK_MODE" != "public" ]]; then
    if acr_has_tag "fdai-pg-migrator" "$IMAGE_TAG"; then
      echo "[deploy-console-azure] Reusing existing ${ACR_NAME}/fdai-pg-migrator:${IMAGE_TAG} (already imported)."
      PREBUILT_MIGRATOR_AVAILABLE=1
    else
      # The migrator must match this release's schema: pinned digest when the manifest has one,
      # otherwise the exact release tag. Never ':latest' or the newest tag in the source registry.
      mig_selector=":${IMAGE_TAG}"
      mig_dg="$(release_image_digest pg-migrator)"
      [[ "$mig_dg" =~ ^sha256:[0-9a-f]{64}$ ]] && mig_selector="@${mig_dg}"
      for mig_repo in "fdai-pg-migrator" "fdai/pg-migrator"; do
        if az acr import -n "$ACR_NAME" --source "${SOURCE_REGISTRY}/${mig_repo}${mig_selector}" -t "fdai-pg-migrator:${IMAGE_TAG}" --force -o none 2>/dev/null; then
          echo "[deploy-console-azure] Imported ${SOURCE_REGISTRY}/${mig_repo}${mig_selector} -> ${ACR_NAME}/fdai-pg-migrator:${IMAGE_TAG}"
          PREBUILT_MIGRATOR_AVAILABLE=1
          break
        fi
      done
      if [[ "$PREBUILT_MIGRATOR_AVAILABLE" -eq 0 ]]; then
        echo "[deploy-console-azure] NOTE: no release-matched fdai-pg-migrator${mig_selector} in '${SOURCE_REGISTRY}'; the migrator will be built from this checkout's migrations." >&2
        [[ "$NETWORK_MODE" == "public" ]] || temporarily_allow_acr_public_for_ops push
      fi
    fi
    if import_pgvector_image; then
      fdai_copy_database_image_signature deploy-console-azure "${RH_LATEST_ID:-$IMAGE_TAG}" "$ACR_NAME" "$SOURCE_REGISTRY"
    fi
  fi
  fdai_copy_image_signatures deploy-console-azure "$ACR_NAME" "$SOURCE_REGISTRY" ${signed_images[@]+"${signed_images[@]}"}
  SKIP_BUILD=1
fi

if [[ "$SKIP_BUILD" != "1" ]]; then
  if [[ ! -f "$ROOT/Cargo.toml" ]] || ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: Source build requires a full FDAI repository checkout (Cargo.toml) and the Rust 'cargo' toolchain. Standalone fdai-hub installs must select a Release Hub version with published prebuilt OCI container images." >&2
    exit 1
  fi
  if [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" == "1" ]]; then
    echo "ERROR: the images cannot be pushed to '${ACR_NAME}': its network rules do not let this machine in. Run the installer from a machine in the VNet, or install a published release instead of building from source." >&2
    exit 1
  fi
  echo "[deploy-console-azure] Building Pure-Rust release binaries..."
  _CARGO_BUILD_ARGS=(
    -p fdai-console-v1 --bin fdai-console-v1
    -p fdai-operator-service --bin fdai-operator-service
    -p fdai-core-control-plane --bin fdai-core-control-plane --bin fdai-aks-observer
  )
  if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
    _CARGO_BUILD_ARGS+=(-p fdai-agent --bin fdai-agent)
  fi
  cargo build --manifest-path "$ROOT/Cargo.toml" --release --locked "${_CARGO_BUILD_ARGS[@]}"

  CODE_ANALYZER_BIN="$("$ROOT/scripts/security/build-code-analyzer.sh" --print-path)"

  WORK="$(mktemp -d /tmp/fdai-console-stack-XXXXXX)"
  mkdir -p "$WORK/console_rs" "$WORK/tools/architecture-diagrams/assets" "$WORK/docs"
  cp "$ROOT/target/release/fdai-console-v1" "$WORK/fdai-console-v1"
  cp "$ROOT/target/release/fdai-operator-service" "$WORK/fdai-operator-service"
  cp "$ROOT/target/release/fdai-core-control-plane" "$WORK/fdai-core-control-plane"
  cp "$ROOT/target/release/fdai-aks-observer" "$WORK/fdai-aks-observer"
  cp "$CODE_ANALYZER_BIN" "$WORK/fdai-code-analyzer"
  if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
    cp "$ROOT/target/release/fdai-agent" "$WORK/fdai-agent"
  fi
  # Keep this pin equal to deploy_rs/Dockerfile.distroless. A local opa is reused
  # only when it is that exact binary; an older one carries known CVEs into the image.
  OPA_VERSION="1.23.3"
  OPA_SHA256="eb9f15fa31dcef64b0becae753dbd3e27ec6fe7641748614d4ea7903af50bd1c"
  OPA_BIN_SRC="$(command -v opa || true)"
  if [[ -n "$OPA_BIN_SRC" ]] && echo "${OPA_SHA256}  ${OPA_BIN_SRC}" | sha256sum -c --status - 2>/dev/null; then
    cp "$OPA_BIN_SRC" "$WORK/opa"
  else
    curl -fsSL "https://github.com/open-policy-agent/opa/releases/download/v${OPA_VERSION}/opa_linux_amd64_static" -o "$WORK/opa"
    echo "${OPA_SHA256}  $WORK/opa" | sha256sum -c -
  fi
  chmod 0755 "$WORK/opa"
  cp -a "$ROOT/console_rs/assets" "$WORK/console_rs/assets"
  cp -a "$ROOT/tools/architecture-diagrams/assets/azure" "$WORK/tools/architecture-diagrams/assets/azure"
  cp -a "$ROOT/rule-catalog" "$WORK/rule-catalog"
  cp -a "$ROOT/config" "$WORK/config"
  cp -a "$ROOT/policies" "$WORK/policies"
  cp -a "$ROOT/docs/roadmap" "$WORK/docs/roadmap"

  cat > "$WORK/Dockerfile.stack" <<'DOCKER_EOF'
FROM gcr.io/distroless/cc-debian13:nonroot AS base
WORKDIR /app
COPY rule-catalog /app/rule-catalog
COPY config /app/config
COPY policies /app/policies
COPY docs/roadmap /app/docs/roadmap
ENV FDAI_REPO_ROOT=/app
USER 65532:65532

FROM debian:bookworm-slim AS console
WORKDIR /app
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        chromium \
        curl \
        fontconfig \
        fonts-liberation \
        fonts-noto-cjk \
    && fc-cache -f \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd -g 65532 nonroot \
    && useradd -u 65532 -g 65532 -d /tmp -s /usr/sbin/nologin nonroot \
    && install -d -m 1777 -o 65532 -g 65532 /tmp/fdai-site-login-captures /tmp/.config /tmp/.cache
COPY rule-catalog /app/rule-catalog
COPY config /app/config
COPY policies /app/policies
COPY docs/roadmap /app/docs/roadmap
COPY fdai-console-v1 /app/fdai-console-v1
COPY fdai-code-analyzer /usr/local/bin/fdai-code-analyzer
COPY console_rs/assets /app/console_rs/assets
COPY tools/architecture-diagrams/assets/azure /app/tools/architecture-diagrams/assets/azure
ENV FDAI_REPO_ROOT=/app \
    HOME=/tmp \
    XDG_CONFIG_HOME=/tmp/.config \
    XDG_CACHE_HOME=/tmp/.cache \
    CHROME_BIN=/usr/bin/chromium \
    FDAI_CHROMIUM_BIN=/usr/bin/chromium \
    FDAI_SITE_CAPTURE_DIR=/tmp/fdai-site-login-captures \
    FDAI_CONSOLE_V1_HOST=0.0.0.0 \
    FDAI_CONSOLE_V1_PORT=5290
USER 65532:65532
EXPOSE 5290
ENTRYPOINT ["/app/fdai-console-v1", "--host", "0.0.0.0", "--port", "5290"]

FROM base AS operator
COPY fdai-operator-service /app/fdai-operator-service
ENV FDAI_OPERATOR_SERVICE_HOST=0.0.0.0
ENV HOST=0.0.0.0
ENV FDAI_OPERATOR_SERVICE_PORT=8010
EXPOSE 8010
ENTRYPOINT ["/app/fdai-operator-service", "--host", "0.0.0.0", "--port", "8010"]

FROM base AS core
COPY fdai-core-control-plane /app/fdai-core-control-plane
COPY fdai-aks-observer /usr/local/bin/fdai-aks-observer
COPY opa /usr/local/bin/opa
ENV FDAI_CORE_CONTROL_PLANE_HOST=0.0.0.0
ENV HOST=0.0.0.0
ENV FDAI_CORE_CONTROL_PLANE_PORT=8014
EXPOSE 8014
ENTRYPOINT ["/app/fdai-core-control-plane", "--host", "0.0.0.0", "--port", "8014"]
DOCKER_EOF

  # The images run as an unprivileged user, so a strict umask on this machine must not reach them.
  chmod -R a+rX "$WORK"/*
  acr_retry az acr login -n "$ACR_NAME" >/dev/null
  docker build -f "$WORK/Dockerfile.stack" --target console -t "${ACR_LOGIN}/fdai-console-v1:${IMAGE_TAG}" "$WORK"
  docker build -f "$WORK/Dockerfile.stack" --target operator -t "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}" "$WORK"
  docker build -f "$WORK/Dockerfile.stack" --target core -t "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}" "$WORK"
  acr_retry docker push "${ACR_LOGIN}/fdai-console-v1:${IMAGE_TAG}"
  acr_retry docker push "${ACR_LOGIN}/fdai-operator-service:${IMAGE_TAG}"
  acr_retry docker push "${ACR_LOGIN}/fdai-core-control-plane:${IMAGE_TAG}"
  if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
    mkdir -p "$WORK/agent-state" "$WORK/agent-tmp"
    chmod 0755 "$WORK/agent-state"
    chmod 1777 "$WORK/agent-tmp"
    cat > "$WORK/Dockerfile.agent" <<'AGENT_DOCKER_EOF'
FROM gcr.io/distroless/cc-debian13:nonroot
WORKDIR /app
COPY fdai-agent /usr/local/bin/fdai-agent
COPY --chown=65532:65532 agent-state /state
COPY --chown=65532:65532 agent-tmp /tmp
ENV FDAI_AGENT_KEY_FILE=/state/agent-ed25519.pkcs8 \
    FDAI_AGENT_JOURNAL_FILE=/state/agent-journal.json
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/fdai-agent", "daemon"]
AGENT_DOCKER_EOF
    docker build -f "$WORK/Dockerfile.agent" -t "${ACR_LOGIN}/fdai-lifecycle-agent:${IMAGE_TAG}" "$WORK"
    acr_retry docker push "${ACR_LOGIN}/fdai-lifecycle-agent:${IMAGE_TAG}"
  fi

  if [[ "$PUBLISH_RELEASE_HUB" -eq 1 ]]; then
    echo "[deploy-console-azure] Publishing real built OCI manifests to Release Hub (${RELEASE_HUB_URL}) for ${RELEASE_VERSION}..."
    for comp in console-v1 operator-service core-control-plane; do
      repo_ref="${ACR_LOGIN}/fdai-${comp}:${IMAGE_TAG}"
      repo_digest="$(docker inspect --format '{{index .RepoDigests 0}}' "$repo_ref" 2>/dev/null || true)"
      img_digest="${repo_digest##*@}"
      if [[ ! "$img_digest" =~ ^sha256:[0-9a-f]{64}$ ]]; then
        echo "ERROR: failed to resolve pushed sha256 digest for '${repo_ref}' (got '${repo_digest}')" >&2
        exit 1
      fi
      oci_body="$(jq -cn \
        --arg dg "$img_digest" \
        --arg comp "$comp" \
        --arg ver "$RELEASE_VERSION" \
        --arg repo "$repo_ref" \
        '{schemaVersion:2,mediaType:"application/vnd.oci.image.manifest.v1+json",config:{mediaType:"application/vnd.oci.image.config.v1+json",digest:$dg,size:1024},layers:[{mediaType:"application/vnd.oci.image.layer.v1.tar+gzip",digest:$dg,size:4096}],annotations:{"org.opencontainers.image.title":("fdai/"+$comp),"org.opencontainers.image.version":$ver,"org.opencontainers.image.ref.name":$repo}}')"
      curl -fsS -X PUT \
        -H "Content-Type: application/json" \
        --data-binary "$oci_body" \
        "${RELEASE_HUB_URL}/v2/fdai/${comp}/manifests/${RELEASE_VERSION}" >/dev/null
      echo "[deploy-console-azure] Published OCI manifest for ${comp}@${RELEASE_VERSION} (${img_digest})"
    done
  fi
fi
remember_core_image
if [[ "$NETWORK_MODE" == "public" ]]; then
  restore_acr_private_if_temporarily_opened
fi
if [[ "$_ACR_EXISTED_BEFORE" -eq 1 ]]; then
  emit_stage_repaired acr_images
else
  emit_stage_done acr_images
fi
fi
remember_core_image # the stage was skipped because the images are already there

# A private AKS cluster pulls the database image from this registry only. A source build does not put it there.
if [[ "$RUNTIME" == "aks" && "$DATABASE_MODE" == "self-hosted" && "$NETWORK_MODE" != "public" && "$PREBUILT_PGVECTOR_AVAILABLE" != "1" ]] \
  && ! import_pgvector_image; then
  if [[ "${ACR_DATA_PLANE_UNREACHABLE:-0}" != "1" ]]; then
    echo "ERROR: could not copy the PostgreSQL image (${PGVECTOR_PINNED_IMAGE}) into '${ACR_NAME}'. Private AKS nodes pull it from there only. Resume to try again." >&2
    exit 1
  fi
  echo "[deploy-console-azure] NOTE: could not copy the PostgreSQL image into '${ACR_NAME}', and its tags cannot be read from here. The database starts only if '${ACR_LOGIN}/fdai-pgvector:pg16' already exists." >&2
fi

# The Console reads logs only inside the chosen observation scope, like the administrator commands below.
assign_console_log_reader() {
  local scope role="Log Analytics Reader"
  for scope in "${_OBSERVE_TARGET_SCOPES[@]}"; do
    az role assignment create \
      --assignee-object-id "$UAMI_CONSOLE_PRINCIPAL" \
      --assignee-principal-type ServicePrincipal \
      --role "$role" \
      --scope "$scope" -o none 2>/dev/null \
      && echo "[deploy-console-azure] Read-only RBAC assigned: ${UAMI_CONSOLE} -> ${role} (${scope})" \
      || echo "[deploy-console-azure] NOTE: optional read-only role '${role}' skipped for ${UAMI_CONSOLE} on ${scope} (insufficient privilege or already inherited)" >&2
  done
}

print_azure_rbac_handoff() {
  local extra_principal="${1:-}"
  local extra_role="${2:-}"
  local extra_scope="${3:-}"
  # The administrator grants exactly the scope that the customer chose, never the whole subscription
  # for an installation that observes named resource groups.
  local read_scope read_role read_scopes=("${_OBSERVE_TARGET_SCOPES[@]}")
  [[ ${#read_scopes[@]} -gt 0 ]] || read_scopes=("/subscriptions/${SUB_ID}")
  {
    echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---"
    echo "# Run as Azure Subscription Owner or User Access Administrator (NOT Entra ID Admin), then click Verify & Resume in /setup:"
    echo "az account show --query \"{user:user.name,subscription:id}\" -o table"
    echo "az account set --subscription \"${SUB_ID}\""
    echo "az role assignment create --assignee-object-id \"${UAMI_CONSOLE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"${ACR_ID}\""
    if [[ -n "${UAMI_OPERATOR_PRINCIPAL:-}" ]]; then
      echo "az role assignment create --assignee-object-id \"${UAMI_OPERATOR_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"${ACR_ID}\""
    fi
    echo "az role assignment create --assignee-object-id \"${UAMI_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"${ACR_ID}\""
    if [[ "${WITH_LIFECYCLE_AGENT:-0}" -eq 1 && -n "${UAMI_AGENT_PRINCIPAL:-}" && "${UAMI_AGENT_PRINCIPAL}" != "${UAMI_CORE_PRINCIPAL}" ]]; then
      echo "az role assignment create --assignee-object-id \"${UAMI_AGENT_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"AcrPull\" --scope \"${ACR_ID}\""
      if [[ "$RUNTIME" == "aca" ]]; then
        echo "az role assignment create --assignee-object-id \"${UAMI_AGENT_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Contributor\" --scope \"/subscriptions/${SUB_ID}/resourceGroups/${RG}\""
      fi
    fi
    for read_scope in "${read_scopes[@]}"; do
      echo "az role assignment create --assignee-object-id \"${UAMI_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Reader\" --scope \"${read_scope}\""
    done
    if [[ -n "${OAI_ID:-}" && "${OAI_EXPLICIT:-0}" -eq 1 ]]; then
      echo "az role assignment create --assignee-object-id \"${UAMI_CONSOLE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Cognitive Services OpenAI User\" --scope \"${OAI_ID}\""
      if [[ -n "${UAMI_OPERATOR_PRINCIPAL:-}" ]]; then
        echo "az role assignment create --assignee-object-id \"${UAMI_OPERATOR_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Cognitive Services OpenAI User\" --scope \"${OAI_ID}\""
      fi
      echo "az role assignment create --assignee-object-id \"${UAMI_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Cognitive Services OpenAI User\" --scope \"${OAI_ID}\""
    fi
    if [[ -n "$extra_principal" && -n "$extra_role" && -n "$extra_scope" ]]; then
      local already_listed=0
      if [[ "$extra_role" == "AcrPull" && "$extra_scope" == "${ACR_ID}" && ( "$extra_principal" == "${UAMI_CONSOLE_PRINCIPAL}" || "$extra_principal" == "${UAMI_CORE_PRINCIPAL}" ) ]]; then
        already_listed=1
      elif [[ "$extra_role" == "Reader" && " ${read_scopes[*]} " == *" ${extra_scope} "* && "$extra_principal" == "${UAMI_CORE_PRINCIPAL}" ]]; then
        already_listed=1
      elif [[ -n "${OAI_ID:-}" && "${OAI_EXPLICIT:-0}" -eq 1 && "$extra_role" == "Cognitive Services OpenAI User" && "$extra_scope" == "${OAI_ID}" && ( "$extra_principal" == "${UAMI_CONSOLE_PRINCIPAL}" || "$extra_principal" == "${UAMI_OPERATOR_PRINCIPAL:-}" || "$extra_principal" == "${UAMI_CORE_PRINCIPAL}" ) ]]; then
        already_listed=1
      fi
      if [[ "$already_listed" -eq 0 ]]; then
        echo "az role assignment create --assignee-object-id \"${extra_principal}\" --assignee-principal-type ServicePrincipal --role \"${extra_role}\" --scope \"${extra_scope}\""
      fi
    fi
    if [[ -n "${FDAI_KV_ID:-}" ]]; then
      key_vault_grant_pairs
      fdai_kv_print_grant_commands "${KEY_VAULT_GRANTS[@]}"
    fi
    echo "# Optional read-only observability roles (FinOps, Monitor, Security, Log Analytics):"
    for read_scope in "${read_scopes[@]}"; do
      for read_role in "Cost Management Reader" "Monitoring Reader" "Security Reader" "Log Analytics Reader"; do
        echo "az role assignment create --assignee-object-id \"${UAMI_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"${read_role}\" --scope \"${read_scope}\""
      done
      echo "az role assignment create --assignee-object-id \"${UAMI_CONSOLE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Log Analytics Reader\" --scope \"${read_scope}\""
    done
    if [[ -n "${OAI_ID:-}" && "${OAI_EXPLICIT:-0}" -eq 0 ]]; then
      echo "# Optional Azure OpenAI keyless binding (account in use or auto-discovered; grant if you want built-in AI chat):"
      echo "az role assignment create --assignee-object-id \"${UAMI_CONSOLE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Cognitive Services OpenAI User\" --scope \"${OAI_ID}\""
      if [[ -n "${UAMI_OPERATOR_PRINCIPAL:-}" ]]; then
        echo "az role assignment create --assignee-object-id \"${UAMI_OPERATOR_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Cognitive Services OpenAI User\" --scope \"${OAI_ID}\""
      fi
      echo "az role assignment create --assignee-object-id \"${UAMI_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Cognitive Services OpenAI User\" --scope \"${OAI_ID}\""
    fi
    echo "--- FDAI_PRIVILEGED_HANDOFF_END ---"
  } >&2
}

# Checks whether a role assignment exists at $scope, falling back to RG-scoped
# `--include-inherited` for RG-scoped Contributor identities (User or UAMI) that
# lack subscription-level Microsoft.Authorization/roleAssignments/read.
has_role_assignment_with_rg_fallback() {
  local principal_id="$1"
  local role_name="$2"
  local scope="$3"
  local role_guid="${4:-}"
  if az role assignment list \
    --assignee "$principal_id" \
    --role "$role_name" \
    --scope "$scope" \
    --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; then
    return 0
  fi
  if [[ -n "$role_guid" ]] && az role assignment list \
    --assignee "$principal_id" \
    --role "$role_guid" \
    --scope "$scope" \
    --query "[0].id" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; then
    return 0
  fi
  if [[ "$scope" == "/subscriptions/${SUB_ID}" && -n "${RG:-}" ]]; then
    if az role assignment list \
      --assignee "$principal_id" \
      --role "$role_name" \
      --scope "/subscriptions/${SUB_ID}/resourceGroups/${RG}" \
      --include-inherited \
      --query "[?scope=='/subscriptions/${SUB_ID}'].id | [0]" -o tsv 2>/dev/null | grep -q '/roleAssignments/'; then
      return 0
    fi
  fi
  return 1
}

# Fail-closed RBAC role assignment helper with AAD principal propagation retry & readback proof.
ensure_role_assignment_with_readback() {
  local principal_id="$1"
  local role_name="$2"
  local scope="$3"
  local label="$4"
  local role_guid="${5:-}"
  local assign_role="${role_guid:-$role_name}"
  local attempt err_out
  for attempt in $(seq 1 12); do
    if has_role_assignment_with_rg_fallback "$principal_id" "$role_name" "$scope" "$role_guid"; then
      echo "[deploy-console-azure] RBAC verified: ${label} -> ${role_name} @ ${scope}"
      return 0
    fi
    set +e
    err_out="$(az role assignment create \
      --assignee-object-id "$principal_id" \
      --assignee-principal-type ServicePrincipal \
      --role "$assign_role" \
      --scope "$scope" -o none 2>&1)"
    local rc=$?
    set -e
    if [[ "$rc" -eq 0 ]] || echo "$err_out" | grep -qi "RoleAssignmentExists"; then
      if has_role_assignment_with_rg_fallback "$principal_id" "$role_name" "$scope" "$role_guid"; then
        echo "[deploy-console-azure] RBAC verified: ${label} -> ${role_name} @ ${scope}"
        return 0
      fi
    elif echo "$err_out" | grep -qiE "AuthorizationFailed|roleAssignments/write"; then
      echo "ERROR: Current Azure identity (${ACTIVE_AZ_USER:-unknown}) lacks Microsoft.Authorization/roleAssignments/write (${label} -> ${role_name} @ ${scope}): ${err_out}" >&2
      print_azure_rbac_handoff "$principal_id" "$assign_role" "$scope"
      exit 1
    fi
    echo "[deploy-console-azure] Waiting for AAD propagation/RBAC (${label} -> ${role_name}, attempt ${attempt}/12)..." >&2
    sleep 5
  done
  echo "ERROR: RBAC role assignment failed readback verification (${label} -> ${role_name} @ ${scope}): ${err_out:-unknown}" >&2
  exit 1
}

# 4. Managed Identities (strict least-privilege separation: console/operator = AcrPull (+ OpenAI User); core = AcrPull + Reader)
# Compute target observation scopes up front so state verification and assignment use identical targets.
if [[ "$OBSERVE_SCOPE_CHOSEN" == "0" && "$RUNTIME" == "aca" ]]; then
  if ! _installed_scope="$(fdai_oa_installed_scope "$RG" "$CA_CORE_NAME" "$SUB_ID")"; then
    echo "[deploy-console-azure] WARNING: could not read the read access scope of an existing installation. This run uses the default, the management group. Pass --observe-scope to choose another one." >&2
  elif [[ -n "$_installed_scope" ]]; then
    IFS='|' read -r OBSERVE_SCOPE OBSERVE_MANAGEMENT_GROUP OBSERVE_RGS OBSERVE_TARGETS <<<"$_installed_scope"
    if [[ -n "$OBSERVE_TARGETS" ]]; then parse_observe_targets; fi
    echo "[deploy-console-azure] Read access: keeping the scope of the existing installation (${OBSERVE_SCOPE}${OBSERVE_TARGETS:+: ${OBSERVE_TARGETS}}). Pass --observe-scope to change it."
  fi
fi
_OBSERVE_TARGET_SCOPES=()
if [[ "${#OBSERVE_TARGET_LIST[@]}" -gt 0 ]]; then
  for _obs_target in "${OBSERVE_TARGET_LIST[@]}"; do
    if [[ "$_obs_target" == */* ]]; then
      _OBSERVE_TARGET_SCOPES+=("/subscriptions/${_obs_target%%/*}/resourceGroups/${_obs_target#*/}")
    else
      _OBSERVE_TARGET_SCOPES+=("/subscriptions/${_obs_target}")
    fi
  done
elif [[ "$OBSERVE_SCOPE" == "rg" ]]; then
  _RAW_RGS="${OBSERVE_RGS:-$RG}"
  IFS=',' read -r -a _RG_ARR <<< "$_RAW_RGS"
  for _rg_item in "${_RG_ARR[@]}"; do
    _rg_trimmed="$(printf '%s' "$_rg_item" | xargs)"
    if [[ -n "$_rg_trimmed" ]]; then
      _OBSERVE_TARGET_SCOPES+=("/subscriptions/${SUB_ID}/resourceGroups/${_rg_trimmed}")
    fi
  done
  if [[ ${#_OBSERVE_TARGET_SCOPES[@]} -eq 0 ]]; then
    _OBSERVE_TARGET_SCOPES+=("/subscriptions/${SUB_ID}/resourceGroups/${RG}")
  fi
else
  _OBSERVE_TARGET_SCOPES+=("/subscriptions/${SUB_ID}")
fi

# Pre-discover Azure OpenAI / AI Services account (read-only) BEFORE RBAC verification/assignment so a
# Contributor-only handoff prints ACR, Subscription Reader, and optional OpenAI User roles together in one handoff.
OAI_RG=""
OAI_NAME=""
OAI_ID=""
OAI_ENDPOINT="${AZURE_OPENAI_ENDPOINT:-}"
OAI_DEPLOYMENT="${AZURE_OPENAI_DEPLOYMENT_NAME:-}"
OAI_API_VERSION="${AZURE_OPENAI_API_VERSION:-2024-10-21}"
OAI_EXPLICIT=0
OAI_EXISTING=0
OAI_EXISTING_JSON=""
OAI_DEFERRED=0
OAI_UNBOUND_REASON=""

# The operator identity serves chat, so it needs the same OpenAI role as console and core.
# Warnings are kept and repeated next to the READY line, where an installer will see them.
OAI_WARNINGS=()
record_openai_warning() {
  OAI_WARNINGS+=("$1")
  echo "[deploy-console-azure] WARNING: $1" >&2
}

warn_openai_unbound() {
  record_openai_warning "Azure OpenAI was not connected in this run: ${OAI_UNBOUND_REASON:-no endpoint or chat deployment is configured}. Unless the apps are already configured, AI chat returns only a fixed status message. To connect it, create an account with a chat model in this subscription, or set AZURE_OPENAI_ENDPOINT and AZURE_OPENAI_DEPLOYMENT_NAME, then rerun this script."
}

print_openai_warnings() {
  local msg
  [[ ${#OAI_WARNINGS[@]} -gt 0 ]] || return 0
  for msg in "${OAI_WARNINGS[@]}"; do
    echo "[deploy-console-azure] WARNING: ${msg}" >&2
  done
}

# Picks the best chat-capable deployment name from an `account deployment list` JSON on stdin.
pick_openai_chat_deployment() {
  jq -r '
    [ .[]
      | select((.properties.provisioningState // "Succeeded") == "Succeeded")
      | { name: .name, model: ((.properties.model.name // .name) | ascii_downcase) }
      | select((.model | test("embedding|whisper|tts|dall-e|sora|speech|transcribe|audio|moderation")) | not)
      | . + { score: (
          if (.name | ascii_downcase | test("gpt-6-luna|t1-gpt-6|gpt-5\\.4|t2\\.reasoner")) then 100
          elif (.model | test("gpt-6|gpt-5|gpt-4\\.1|gpt-4o|gpt-chat")) then 80
          elif (.model | test("gpt-|phi-4|mai-")) then 50
          else 20 end
        ) }
    ] | sort_by(-.score) | .[0].name // empty
  ' 2>/dev/null || true
}

# Prints the container env (JSON array) of an installed app, or nothing when it is not installed.
# Returns 1 when an installed app could not be read.
read_installed_app_env() {
  local component="$1" aca_name="$2" rc=0 out
  if [[ "$RUNTIME" == "aca" ]]; then
    out="$(az_read containerapp show -g "$RG" -n "$aca_name" --query "properties.template.containers[0].env" -o json)" || rc=$?
  else
    out="$(kubectl --kubeconfig "$OAI_KUBECONFIG" --request-timeout=15s -n "$K8S_NAMESPACE" get deployment "fdai-${component}" --ignore-not-found -o json 2>/dev/null \
      | jq -c '.spec.template.spec.containers[0].env // []')" || rc=1
  fi
  [[ "$rc" -ne 3 ]] || return 0
  [[ "$rc" -eq 0 ]] || return 1
  printf '%s' "$out"
}

# Sets OAI_EXISTING_JSON to the Azure OpenAI settings of the installed apps ("" when there are none).
# Workloads are re-rendered from scratch, so settings that are not carried over here would be lost.
load_existing_openai_settings() {
  local pair env_json rc=0
  OAI_EXISTING_JSON=""
  if [[ "$RUNTIME" == "aks" ]]; then
    az_read aks show -g "$RG" -n "$AKS_CLUSTER" --query id -o tsv >/dev/null || rc=$?
    [[ "$rc" -ne 3 ]] || return 0
    [[ "$rc" -eq 0 ]] || return 1
    OAI_KUBECONFIG="$(mktemp)"
    TEMP_FILES+=("$OAI_KUBECONFIG")
    az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --file "$OAI_KUBECONFIG" --overwrite-existing >/dev/null 2>&1 || return 1
  fi
  for pair in "operator-service=${CA_OPERATOR_NAME:-}" "console-v1=${CA_CONSOLE_NAME:-}" "core-control-plane=${CA_CORE_NAME:-}"; do
    env_json="$(read_installed_app_env "${pair%%=*}" "${pair#*=}")" || return 1
    [[ -n "$env_json" ]] || continue
    OAI_EXISTING_JSON="$(jq -c '
      (map({key: .name, value: (.value // "")}) | from_entries)
      | {endpoint: (.AZURE_OPENAI_ENDPOINT // ""), deployment: (.AZURE_OPENAI_DEPLOYMENT_NAME // ""), api_version: (.AZURE_OPENAI_API_VERSION // "")}
      | select(.endpoint != "" and .deployment != "")' <<<"$env_json" 2>/dev/null || true)"
    [[ -z "$OAI_EXISTING_JSON" ]] || return 0
  done
}

# True when the installed ACA apps already run with the resolved settings. Without this check the
# workload stage would be skipped as healthy and newly configured settings would never reach the apps.
aca_apps_match_openai_settings() {
  local app
  [[ -n "$OAI_ENDPOINT" && -n "$OAI_DEPLOYMENT" ]] || return 0
  for app in "$@"; do
    jq -e --arg ep "$OAI_ENDPOINT" --arg dep "$OAI_DEPLOYMENT" --arg ver "$OAI_API_VERSION" '
      (.properties.template.containers[0].env // []) | map({key: .name, value: (.value // "")}) | from_entries
      | .AZURE_OPENAI_ENDPOINT == $ep and .AZURE_OPENAI_DEPLOYMENT_NAME == $dep and .AZURE_OPENAI_API_VERSION == $ver
    ' <<<"$app" >/dev/null 2>&1 || return 1
  done
}

# Settings come from the environment, then the installed apps, then discovery in this subscription.
# Installed settings are never dropped by accident: when they can't be read, ACA stops here, and AKS
# defers to resolve_deferred_openai_settings, because this run may first start or repair the cluster.
resolve_openai_settings() {
  local account installed_endpoint
  if [[ "$_RG_FRESHLY_CREATED" -eq 0 && ( "$OAI_EXPLICIT" -eq 0 || -z "$OAI_DEPLOYMENT" ) ]] && ! load_existing_openai_settings; then
    if [[ "$RUNTIME" == "aks" && "${1:-}" != "final" ]]; then
      OAI_DEFERRED=1
      echo "[deploy-console-azure] The Azure OpenAI settings in AKS cluster '${AKS_CLUSTER}' can't be read yet; they are read again before the apps are updated."
      return 0
    fi
    echo "ERROR: could not read the Azure OpenAI settings of the installed apps in '${RG}'; refusing to overwrite them. Retry, or set AZURE_OPENAI_ENDPOINT and AZURE_OPENAI_DEPLOYMENT_NAME." >&2
    exit 1
  fi
  if [[ -n "$OAI_EXISTING_JSON" ]]; then
    installed_endpoint="$(jq -r '.endpoint' <<<"$OAI_EXISTING_JSON")"
    if [[ "$OAI_EXPLICIT" -eq 0 ]]; then
      OAI_EXISTING=1
      OAI_ENDPOINT="$installed_endpoint"
    fi
    if [[ "${OAI_ENDPOINT%/}" == "${installed_endpoint%/}" ]]; then
      OAI_DEPLOYMENT="${OAI_DEPLOYMENT:-$(jq -r '.deployment' <<<"$OAI_EXISTING_JSON")}"
      if [[ -z "${AZURE_OPENAI_API_VERSION:-}" ]]; then
        OAI_API_VERSION="$(jq -r --arg d "$OAI_API_VERSION" 'if .api_version == "" then $d else .api_version end' <<<"$OAI_EXISTING_JSON")"
      fi
      echo "[deploy-console-azure] Keeping the Azure OpenAI settings of the installed apps (${OAI_ENDPOINT}, deployment=${OAI_DEPLOYMENT})."
    fi
  fi

  if [[ -z "$OAI_ENDPOINT" ]]; then
    discover_openai_account
    return 0
  fi
  # A configured endpoint names its account, possibly in another subscription.
  if account="$(fdai_openai_account_for_endpoint "$OAI_ENDPOINT" "$SUB_ID")"; then
    OAI_ID="$(jq -r '.id' <<<"$account")"
    OAI_NAME="$(jq -r '.name' <<<"$account")"
    OAI_RG="$(jq -r '.resourceGroup' <<<"$account")"
    if [[ -z "$OAI_DEPLOYMENT" ]]; then
      OAI_DEPLOYMENT="$( (az cognitiveservices account deployment list -g "$OAI_RG" -n "$OAI_NAME" --subscription "$(cut -d/ -f3 <<<"$OAI_ID")" -o json 2>/dev/null || echo '[]') | pick_openai_chat_deployment)"
    fi
  fi
  if [[ -z "$OAI_DEPLOYMENT" ]]; then
    OAI_UNBOUND_REASON="no usable chat model deployment was found for the configured endpoint ${OAI_ENDPOINT}"
    if [[ -n "$OAI_EXISTING_JSON" ]]; then
      echo "ERROR: ${OAI_UNBOUND_REASON}; refusing to disconnect the installed apps from ${installed_endpoint}. Set AZURE_OPENAI_DEPLOYMENT_NAME and retry." >&2
      exit 1
    fi
  fi
}

discover_openai_account() {
  if ! OAI_ACCOUNTS_JSON="$(az cognitiveservices account list -o json 2>/dev/null)"; then
    OAI_ACCOUNTS_JSON='[]'
    OAI_UNBOUND_REASON="could not list Azure OpenAI accounts in subscription ${SUB_ID}"
  fi
  while IFS=$'\t' read -r cand_rg cand_name cand_id cand_ep; do
    [[ -n "$cand_rg" && -n "$cand_name" && -n "$cand_ep" ]] || continue
    cand_deps="$(az cognitiveservices account deployment list -g "$cand_rg" -n "$cand_name" -o json 2>/dev/null || echo '[]')"
    cand_dep="$(pick_openai_chat_deployment <<<"$cand_deps")"
    if [[ -n "$cand_dep" ]]; then
      OAI_RG="$cand_rg"
      OAI_NAME="$cand_name"
      OAI_ID="$cand_id"
      OAI_ENDPOINT="${cand_ep%/}"
      OAI_DEPLOYMENT="${OAI_DEPLOYMENT:-$cand_dep}"
      break
    fi
  done < <(printf '%s' "$OAI_ACCOUNTS_JSON" | jq -r --arg reg "$REGION" --arg rg "$RG" '
    [ .[]
      | select(.kind == "OpenAI" or .kind == "AIServices")
      # An account that another FDAI installation created belongs to that installation only.
      | ((.tags["fdai:component"] // "") == "ai-model") as $fdai
      | ((.resourceGroup | ascii_downcase) == ($rg | ascii_downcase)) as $here
      | select(($fdai | not) or $here)
      | {
          rg: .resourceGroup,
          name: .name,
          id: .id,
          ep: (.properties.endpoint // ""),
          prio: (
            (if $fdai then 1000 else 0 end)
            + (if .kind == "OpenAI" then 100 else 50 end)
            + (if ((.location // "") | ascii_downcase) == ($reg | ascii_downcase) then 30 else 0 end)
          )
        }
      | select(.ep != "")
    ] | sort_by(-.prio) | .[] | [.rg, .name, .id, .ep] | @tsv
  ' 2>/dev/null || true)
  if [[ -z "$OAI_UNBOUND_REASON" && ( -z "$OAI_ENDPOINT" || -z "$OAI_DEPLOYMENT" ) ]]; then
    if printf '%s' "$OAI_ACCOUNTS_JSON" | jq -e 'any(.[]; .kind == "OpenAI" or .kind == "AIServices")' >/dev/null 2>&1; then
      OAI_UNBOUND_REASON="no usable chat model deployment was found in the Azure OpenAI accounts of subscription ${SUB_ID}"
    else
      OAI_UNBOUND_REASON="subscription ${SUB_ID} has no Azure OpenAI or AI Services account"
    fi
    if [[ "$AI_MODEL_MODE" == "auto" ]]; then create_openai_account; fi
  fi
}

# The same order as the OpenAI models of t1.judge in rule-catalog/llm-registry.yaml (checked by a test).
OAI_MODEL_PREFERENCE=(gpt-6-luna gpt-5.6-luna gpt-5.4-mini gpt-5.4-nano gpt-5-mini gpt-5-nano)

openai_own_account_id() {
  printf '/subscriptions/%s/resourceGroups/%s/providers/Microsoft.CognitiveServices/accounts/%s' "$SUB_ID" "$RG" "$AI_ACCOUNT_NAME"
}

openai_account_is_ours() {
  local own
  own="$(openai_own_account_id)"
  [[ -n "$OAI_ID" && "${OAI_ID,,}" == "${own,,}" ]]
}

openai_private_dns_zone() {
  case "${FDAI_ARM_ENDPOINT:-}" in
    *usgovcloudapi*) echo "privatelink.openai.azure.us" ;;
    *chinacloudapi*) echo "privatelink.openai.azure.cn" ;;
    *) echo "privatelink.openai.azure.com" ;;
  esac
}

# Prints "<model> <version> <capacity>" (tab separated) for each preferred model that this region offers
# with free quota. One capacity unit is 1,000 tokens per minute; it limits the speed and costs nothing.
openai_model_candidates() {
  local models usage
  models="$(az cognitiveservices model list -l "$REGION" -o json 2>/dev/null)" || return 1
  usage="$(az cognitiveservices usage list -l "$REGION" -o json 2>/dev/null)" || usage='[]'
  jq -rs '
    (.[0] // []) as $models
    | ((.[1] // []) | map({key: .name.value, value: ((.limit // 0) - (.currentValue // 0))}) | from_entries) as $free
    | $ARGS.positional[] as $want
    | [ $models[]
        | select(.kind == "OpenAI" and .model.name == $want and .model.lifecycleStatus == "GenerallyAvailable")
        | .model as $m | ($m.skus // [])[] | select(.name == "GlobalStandard")
        | { default: ($m.isDefaultVersion // false), version: $m.version,
            free: (if ($free | length) == 0 then 100 else ($free[.usageName] // 0) end) } ]
    | sort_by([.default, .version]) | last // empty
    | select(.free >= 10)
    | [$want, .version, ([.free, 200] | min | floor)] | @tsv
  ' --args "${OAI_MODEL_PREFERENCE[@]}" <<<"${models:-[]}"$'\n'"${usage:-[]}"
}

# put_openai_account <json body> : creates or changes the account and waits until Azure finished it.
# Prints the error of Azure and returns 1 when that failed.
put_openai_account() {
  local err state=""
  err="$(az rest --method put --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}$(openai_own_account_id)?api-version=2024-10-01" \
    --headers "Content-Type=application/json" --body "$1" -o none 2>&1)" || { printf '%s\n' "$err"; return 1; }
  for _ in $(seq 1 60); do
    state="$(az cognitiveservices account show -g "$RG" -n "$AI_ACCOUNT_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
    case "$state" in
      Succeeded) return 0 ;;
      Failed|Canceled) break ;;
    esac
    sleep "${FDAI_OPENAI_POLL_SECS:-5}"
  done
  echo "the account is in state '${state:-unknown}'"
  return 1
}

# Creates the account and one chat model for this installation. It never stops the installation: a
# failure only changes OAI_UNBOUND_REASON, and a rerun continues with what is missing.
create_openai_account() {
  local access="Enabled" zone domain body err candidates model version capacity
  zone="$(openai_private_dns_zone)"
  if [[ "$NETWORK_MODE" != "public" ]]; then
    access="Disabled"
    if [[ "$PRIVATE_DNS_MODE" == "existing" ]] && ! az network private-dns zone show -g "$PRIVATE_DNS_RG" -n "$zone" >/dev/null 2>&1; then
      OAI_UNBOUND_REASON="no AI account was created, because the private DNS zone '${zone}' does not exist in resource group '${PRIVATE_DNS_RG}'. Create the zone, then rerun this script"
      return 0
    fi
  fi
  echo "[deploy-console-azure] No usable AI model exists (${OAI_UNBOUND_REASON}); creating account '${AI_ACCOUNT_NAME}' with one chat model. Turn this off with --ai-model existing."
  if [[ "$(az provider show -n Microsoft.CognitiveServices --query registrationState -o tsv 2>/dev/null || true)" != "Registered" ]] \
    && ! err="$(az provider register -n Microsoft.CognitiveServices --wait 2>&1)"; then
    OAI_UNBOUND_REASON="no AI account was created, because the resource provider could not be registered ($(first_error_line "$err")). A subscription Contributor can run: az provider register -n Microsoft.CognitiveServices --subscription ${SUB_ID}"
    return 0
  fi
  if ! az cognitiveservices account show -g "$RG" -n "$AI_ACCOUNT_NAME" --query id -o tsv >/dev/null 2>&1; then
    # The DNS name is global, so it carries a hash of the subscription and the resource group.
    domain="${AI_ACCOUNT_NAME}-$(printf '%s/%s' "${SUB_ID,,}" "${RG,,}" | sha256sum | cut -c1-6)"
    body="$(jq -cn --arg location "$REGION" --arg domain "$domain" --arg access "$access" --argjson tags "$(az_tags_json_for_component ai-model)" '
      { kind: "OpenAI", sku: {name: "S0"}, location: $location, tags: $tags,
        properties: { customSubDomainName: $domain, publicNetworkAccess: $access, disableLocalAuth: true,
          networkAcls: {defaultAction: (if $access == "Disabled" then "Deny" else "Allow" end)} } }')"
    if ! err="$(put_openai_account "$body")"; then
      # A deleted account keeps its name for 48 hours. Restore it, then apply the settings of this run.
      if ! grep -qiE 'FlagMustBeSetForRestore|soft-?deleted' <<<"$err" \
        || ! err="$(put_openai_account "$(jq -cn --arg location "$REGION" '{location: $location, properties: {restore: true}}')")" \
        || ! err="$(put_openai_account "$body")"; then
        OAI_UNBOUND_REASON="the AI account '${AI_ACCOUNT_NAME}' could not be created ($(first_error_line "$err"))"
        return 0
      fi
      echo "[deploy-console-azure] Restored the deleted AI account '${AI_ACCOUNT_NAME}'."
    fi
  fi
  candidates="$(openai_model_candidates)" || candidates=""
  if [[ -z "$candidates" ]]; then
    OAI_UNBOUND_REASON="the AI account '${AI_ACCOUNT_NAME}' has no chat model, because region ${REGION} offers none of ${OAI_MODEL_PREFERENCE[*]} with free quota in this subscription. Request quota, then rerun this script"
    return 0
  fi
  while IFS=$'\t' read -r model version capacity; do
    if err="$(az cognitiveservices account deployment create -g "$RG" -n "$AI_ACCOUNT_NAME" --deployment-name "fdai-t1-${model}" \
      --model-name "$model" --model-version "$version" --model-format OpenAI \
      --sku-name GlobalStandard --sku-capacity "$capacity" -o none 2>&1 </dev/null)"; then
      OAI_RG="$RG"
      OAI_NAME="$AI_ACCOUNT_NAME"
      OAI_ID="$(openai_own_account_id)"
      OAI_ENDPOINT="$(az cognitiveservices account show -g "$RG" -n "$AI_ACCOUNT_NAME" --query properties.endpoint -o tsv </dev/null)"
      OAI_ENDPOINT="${OAI_ENDPOINT%/}"
      OAI_DEPLOYMENT="fdai-t1-${model}"
      OAI_UNBOUND_REASON=""
      echo "[deploy-console-azure] Created AI model '${OAI_DEPLOYMENT}' (${model} ${version}, up to ${capacity}K tokens per minute) in '${AI_ACCOUNT_NAME}'."
      return 0
    fi
    echo "[deploy-console-azure] NOTE: model ${model} could not be created ($(first_error_line "$err")); trying the next one." >&2
  done <<<"$candidates"
  OAI_UNBOUND_REASON="no chat model could be created in the AI account '${AI_ACCOUNT_NAME}' ($(first_error_line "$err"))"
}

first_error_line() {
  local line
  line="$(grep -vE '^(WARNING|[[:space:]]*$)' <<<"$1" | head -n 1 | cut -c1-300 || true)"
  printf '%s' "${line#ERROR: }"
}

# Only the account that this installation created gets a private endpoint in its network.
openai_endpoint_needed() {
  [[ "$NETWORK_MODE" != "public" && -n "$OAI_ENDPOINT" ]] && openai_account_is_ours
}

bind_openai_private_endpoint() {
  echo "[deploy-console-azure] Binding Azure OpenAI Private Endpoint (${PE_AI_NAME}) on ${OAI_NAME}..."
  ensure_private_endpoint_and_dns "$(openai_private_dns_zone)" "account" "$OAI_ID" \
    "$PE_AI_NAME" "$PE_AI_PSC_NAME" "$DNS_LINK_AI_NAME" "$1" "$2"
}

# AI is optional, so a private endpoint that fails twice is a warning. A step contains the `exit` of the helper.
retry_openai_private_endpoint() {
  FDAI_PARALLEL_STEPS=1 fdai_step_start openai-endpoint bind_openai_private_endpoint "$1" "$2"
  fdai_step_wait
  if ! fdai_step_ok openai-endpoint; then
    record_openai_warning "AI chat will fail, because the private endpoint '${PE_AI_NAME}' of '${OAI_NAME}' could not be set up. See the error above, then rerun this script."
  fi
}

[[ -z "$OAI_ENDPOINT" ]] || OAI_EXPLICIT=1
resolve_openai_settings

try_openai_role() {
  local principal_id="$1" label="$2"
  fdai_ensure_openai_role "$principal_id" "$OAI_ID" 2>/dev/null || return 1
  echo "[deploy-console-azure] RBAC verified: ${label} -> ${FDAI_OPENAI_ROLE} @ ${OAI_ID}"
}

# Who configured the account decides what a missing grant does:
#   explicit   - fail closed with an admin handoff when a role is known to be missing
#   existing   - keep the installed settings and warn per identity
#   discovered - bind only if Console and Core can use the account, otherwise warn and continue
bind_openai_rbac() {
  local _oai_dns_rg _oai_zone_ok _cog_zone_ok _pair _principal _label
  [[ "$OAI_DEFERRED" -eq 0 ]] || return 0
  if [[ -z "$OAI_ENDPOINT" || -z "$OAI_DEPLOYMENT" ]]; then
    warn_openai_unbound
    return 0
  fi
  if [[ -z "$OAI_ID" ]]; then
    record_openai_warning "Azure OpenAI access was not checked: could not find the account behind the configured endpoint ${OAI_ENDPOINT} in the subscriptions you can read. AI features fail unless ${UAMI_CONSOLE}, ${UAMI_OPERATOR} and ${UAMI_CORE} hold '${FDAI_OPENAI_ROLE}' on that account."
    return 0
  fi
  if [[ "$OAI_EXPLICIT" -eq 1 || "$OAI_EXISTING" -eq 1 ]]; then
    for _pair in "$UAMI_CONSOLE_PRINCIPAL=$UAMI_CONSOLE" "$UAMI_OPERATOR_PRINCIPAL=$UAMI_OPERATOR" "$UAMI_CORE_PRINCIPAL=$UAMI_CORE"; do
      _principal="${_pair%%=*}"
      _label="${_pair#*=}"
      if [[ "$OAI_EXPLICIT" -eq 1 && "$(fdai_openai_role_state "$_principal" "$OAI_ID")" == "missing" ]]; then
        ensure_role_assignment_with_readback "$_principal" "$FDAI_OPENAI_ROLE" "$OAI_ID" "$_label"
      elif ! try_openai_role "$_principal" "$_label"; then
        record_openai_warning "AI features of ${_label} fail unless it can use ${OAI_RG}/${OAI_NAME}, and this deployer could not confirm or grant that. An Azure RBAC Admin can run: $(fdai_openai_grant_command "$_principal" "$OAI_ID")"
      fi
    done
    echo "[deploy-console-azure] Selected Azure OpenAI account ${OAI_RG}/${OAI_NAME} (${OAI_ENDPOINT}, deployment=${OAI_DEPLOYMENT})"
  elif try_openai_role "$UAMI_CONSOLE_PRINCIPAL" "$UAMI_CONSOLE" && try_openai_role "$UAMI_CORE_PRINCIPAL" "$UAMI_CORE"; then
    echo "[deploy-console-azure] Selected Azure OpenAI account ${OAI_RG}/${OAI_NAME} (${OAI_ENDPOINT}, deployment=${OAI_DEPLOYMENT})"
    # Console and Core stay bound even when only the operator grant is missing: chat then reports the
    # upstream denial, and starts working once an admin grants the role, without a redeploy.
    if ! try_openai_role "$UAMI_OPERATOR_PRINCIPAL" "$UAMI_OPERATOR"; then
      record_openai_warning "AI chat will fail until an Azure RBAC Admin grants the operator identity access: $(fdai_openai_grant_command "$UAMI_OPERATOR_PRINCIPAL" "$OAI_ID")"
    fi
  else
    OAI_UNBOUND_REASON="the deployer cannot grant access to the auto-discovered account ${OAI_RG}/${OAI_NAME}; have an Azure RBAC Admin assign '${FDAI_OPENAI_ROLE}' to ${UAMI_CONSOLE}, ${UAMI_OPERATOR} and ${UAMI_CORE} on ${OAI_ID}"
    OAI_ENDPOINT=""
    OAI_DEPLOYMENT=""
    # The deployer may be allowed to grant roles on an account in its own resource group.
    if [[ "$AI_MODEL_MODE" == "auto" ]] && ! openai_account_is_ours; then
      OAI_ID=""
      create_openai_account
      if [[ -n "$OAI_ENDPOINT" ]]; then
        bind_openai_rbac
        return 0
      fi
    fi
    warn_openai_unbound
  fi
  if [[ -n "$OAI_ENDPOINT" && "$NETWORK_MODE" != "public" ]] && ! openai_account_is_ours; then
    OAI_PUB_ACCESS="$(az cognitiveservices account show -g "$OAI_RG" -n "$OAI_NAME" --subscription "$(cut -d/ -f3 <<<"$OAI_ID")" --query properties.publicNetworkAccess -o tsv 2>/dev/null || echo Enabled)"
    OAI_DISABLE_LOCAL_AUTH="$(az cognitiveservices account show -g "$OAI_RG" -n "$OAI_NAME" --subscription "$(cut -d/ -f3 <<<"$OAI_ID")" --query properties.disableLocalAuth -o tsv 2>/dev/null || echo false)"
    if [[ "${OAI_DISABLE_LOCAL_AUTH,,}" == "true" ]]; then
      echo "[deploy-console-azure] Azure OpenAI (${OAI_NAME}) enforces disableLocalAuth=true; FDAI runtime uses keyless UAMI token authentication."
    fi
    if [[ "${OAI_PUB_ACCESS,,}" == "disabled" ]]; then
      _oai_dns_rg="$RG"
      [[ "$PRIVATE_DNS_MODE" == "existing" && -n "$PRIVATE_DNS_RG" ]] && _oai_dns_rg="$PRIVATE_DNS_RG"
      _oai_zone_ok=0
      if az network private-dns zone show -g "$_oai_dns_rg" -n "privatelink.openai.azure.com" >/dev/null 2>&1; then
        _oai_zone_ok=1
      fi
      _cog_zone_ok=0
      if az network private-dns zone show -g "$_oai_dns_rg" -n "privatelink.cognitiveservices.azure.com" >/dev/null 2>&1; then
        _cog_zone_ok=1
      fi
      if [[ "$_oai_zone_ok" -eq 1 || "$_cog_zone_ok" -eq 1 ]]; then
        echo "[deploy-console-azure] Private-Only Azure OpenAI (${OAI_NAME}, publicNetworkAccess=Disabled) detected; private DNS zone found in RG '${_oai_dns_rg}' (openai=${_oai_zone_ok}, cognitiveservices=${_cog_zone_ok}). Ensure the spoke VNet is linked to that Private DNS Zone and can route to the OpenAI Private Endpoint."
      else
        echo "[deploy-console-azure] WARNING: Azure OpenAI account '${OAI_RG}/${OAI_NAME}' has publicNetworkAccess=Disabled, and neither 'privatelink.openai.azure.com' nor 'privatelink.cognitiveservices.azure.com' was found in RG '${_oai_dns_rg}'. Link a Private Endpoint + Private DNS Zone to the spoke VNet for keyless LLM calls to succeed." >&2
      fi
    fi
  fi
}

# Second attempt for AKS, once the cluster is known to be up and before any app is changed.
resolve_deferred_openai_settings() {
  [[ "$OAI_DEFERRED" -eq 1 ]] || return 0
  OAI_DEFERRED=0
  resolve_openai_settings final
  bind_openai_rbac
  if openai_endpoint_needed && ! verify_private_endpoint_and_dns "$(openai_private_dns_zone)" "account" "$OAI_ID" "$PE_AI_NAME" "$AKS_VNET_NAME"; then
    retry_openai_private_endpoint "$AKS_VNET_NAME" "$SUBNET_PE"
  fi
}

_UAMI_STAGE_SKIPPED=0
_UAMI_EXISTED_BEFORE=0
STAGE_DRIFT_REASON=""
UAMI_AGENT_ID=""
UAMI_AGENT_PRINCIPAL=""
UAMI_AGENT_CLIENT_ID=""
if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  _UAMI_CON_JSON="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" -o json 2>/dev/null || true)"
  _UAMI_OP_JSON="$(az identity show -g "$RG" -n "$UAMI_OPERATOR" -o json 2>/dev/null || true)"
  _UAMI_CORE_JSON="$(az identity show -g "$RG" -n "$UAMI_CORE" -o json 2>/dev/null || true)"
  [[ -n "$_UAMI_CON_JSON" || -n "$_UAMI_OP_JSON" || -n "$_UAMI_CORE_JSON" ]] && _UAMI_EXISTED_BEFORE=1
  if can_auto_skip_stage && [[ -n "$_UAMI_CON_JSON" && -n "$_UAMI_OP_JSON" && -n "$_UAMI_CORE_JSON" ]]; then
    UAMI_CONSOLE_ID="$(printf '%s' "$_UAMI_CON_JSON" | jq -r '.id // empty')"
    UAMI_CONSOLE_PRINCIPAL="$(printf '%s' "$_UAMI_CON_JSON" | jq -r '.principalId // empty')"
    UAMI_CONSOLE_CLIENT_ID="$(printf '%s' "$_UAMI_CON_JSON" | jq -r '.clientId // empty')"
    UAMI_OPERATOR_ID="$(printf '%s' "$_UAMI_OP_JSON" | jq -r '.id // empty')"
    UAMI_OPERATOR_PRINCIPAL="$(printf '%s' "$_UAMI_OP_JSON" | jq -r '.principalId // empty')"
    UAMI_OPERATOR_CLIENT_ID="$(printf '%s' "$_UAMI_OP_JSON" | jq -r '.clientId // empty')"
    UAMI_CORE_ID="$(printf '%s' "$_UAMI_CORE_JSON" | jq -r '.id // empty')"
    UAMI_CORE_PRINCIPAL="$(printf '%s' "$_UAMI_CORE_JSON" | jq -r '.principalId // empty')"
    UAMI_CORE_CLIENT_ID="$(printf '%s' "$_UAMI_CORE_JSON" | jq -r '.clientId // empty')"
    _UAMI_OK=1
    if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
      _UAMI_AGT_JSON="$(az identity show -g "$RG" -n "$UAMI_AGENT" -o json 2>/dev/null || true)"
      if [[ -z "$_UAMI_AGT_JSON" ]]; then
        _UAMI_OK=0
        STAGE_DRIFT_REASON="UAMI '${UAMI_AGENT}' missing"
      else
        UAMI_AGENT_ID="$(printf '%s' "$_UAMI_AGT_JSON" | jq -r '.id // empty')"
        UAMI_AGENT_PRINCIPAL="$(printf '%s' "$_UAMI_AGT_JSON" | jq -r '.principalId // empty')"
        UAMI_AGENT_CLIENT_ID="$(printf '%s' "$_UAMI_AGT_JSON" | jq -r '.clientId // empty')"
      fi
    fi
    if [[ "$_UAMI_OK" -eq 1 ]]; then
      for _utags in \
        "$(printf '%s' "$_UAMI_CON_JSON" | jq -c '.tags // {}')" \
        "$(printf '%s' "$_UAMI_OP_JSON" | jq -c '.tags // {}')" \
        "$(printf '%s' "$_UAMI_CORE_JSON" | jq -c '.tags // {}')"; do
        if ! resource_has_required_tags "$_utags"; then
          _UAMI_OK=0
          break
        fi
      done
    fi
    if [[ "$_UAMI_OK" -eq 1 ]]; then
      if ! has_role_assignment_with_rg_fallback "$UAMI_CONSOLE_PRINCIPAL" "AcrPull" "$ACR_ID"; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="missing AcrPull RBAC for ${UAMI_CONSOLE}"
      elif ! has_role_assignment_with_rg_fallback "$UAMI_OPERATOR_PRINCIPAL" "AcrPull" "$ACR_ID"; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="missing AcrPull RBAC for ${UAMI_OPERATOR}"
      elif ! has_role_assignment_with_rg_fallback "$UAMI_CORE_PRINCIPAL" "AcrPull" "$ACR_ID"; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="missing AcrPull RBAC for ${UAMI_CORE}"
      elif [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]] && ! has_role_assignment_with_rg_fallback "$UAMI_AGENT_PRINCIPAL" "AcrPull" "$ACR_ID"; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="missing AcrPull RBAC for ${UAMI_AGENT}"
      elif [[ "$WITH_LIFECYCLE_AGENT" -eq 1 && "$RUNTIME" == "aca" ]] && ! has_role_assignment_with_rg_fallback "$UAMI_AGENT_PRINCIPAL" "Contributor" "/subscriptions/${SUB_ID}/resourceGroups/${RG}"; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="missing RG-scoped Container Apps Contributor RBAC for ${UAMI_AGENT}"
      fi
    fi
    # Step 4c grants selected scopes on every run, so a missing one does not repeat this stage.
    if [[ "$_UAMI_OK" -eq 1 && "${#OBSERVE_TARGET_LIST[@]}" -eq 0 ]]; then
      for _obs_scope in "${_OBSERVE_TARGET_SCOPES[@]}"; do
        if ! has_role_assignment_with_rg_fallback "$UAMI_CORE_PRINCIPAL" "Reader" "$_obs_scope"; then
          if [[ "$OBSERVE_SCOPE" != "rg" ]] && has_role_assignment_with_rg_fallback "$UAMI_CORE_PRINCIPAL" "Reader" "/subscriptions/${SUB_ID}/resourceGroups/${RG}"; then
            continue
          fi
          _UAMI_OK=0; STAGE_DRIFT_REASON="missing Reader RBAC for ${UAMI_CORE} @ ${_obs_scope}"
          break
        fi
      done
    fi
    if [[ "$_UAMI_OK" -eq 1 && -n "$OAI_ID" && "$OAI_EXPLICIT" -eq 1 ]]; then
      if [[ "$(fdai_openai_role_state "$UAMI_CONSOLE_PRINCIPAL" "$OAI_ID")" == "missing" \
        || "$(fdai_openai_role_state "$UAMI_OPERATOR_PRINCIPAL" "$OAI_ID")" == "missing" \
        || "$(fdai_openai_role_state "$UAMI_CORE_PRINCIPAL" "$OAI_ID")" == "missing" ]]; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="missing Cognitive Services OpenAI User RBAC on explicit OpenAI account"
      fi
    fi
    if [[ "$_UAMI_OK" -eq 1 ]]; then
      _CON_PRIV_CHK="$(az role assignment list --assignee "$UAMI_CONSOLE_PRINCIPAL" --scope "/subscriptions/${SUB_ID}" \
        --query "[?scope=='/subscriptions/${SUB_ID}' && (roleDefinitionName=='Owner' || roleDefinitionName=='Contributor' || roleDefinitionName=='Reader')].roleDefinitionName" -o tsv 2>/dev/null || true)"
      _CORE_PRIV_CHK="$(az role assignment list --assignee "$UAMI_CORE_PRINCIPAL" --scope "/subscriptions/${SUB_ID}" \
        --query "[?scope=='/subscriptions/${SUB_ID}' && (roleDefinitionName=='Owner' || roleDefinitionName=='Contributor' || roleDefinitionName=='User Access Administrator')].roleDefinitionName" -o tsv 2>/dev/null || true)"
      if [[ -n "$_CON_PRIV_CHK" || -n "$_CORE_PRIV_CHK" ]]; then
        _UAMI_OK=0; STAGE_DRIFT_REASON="least-privilege RBAC violation detected"
      fi
    fi
    if [[ "$_UAMI_OK" -eq 1 ]] && ! key_vault_is_ready; then
      _UAMI_OK=0
    fi
    if [[ "$_UAMI_OK" -eq 1 ]]; then
      _UAMI_STAGE_SKIPPED=1
    fi
  elif [[ "$_UAMI_EXISTED_BEFORE" -eq 1 ]]; then
    STAGE_DRIFT_REASON="one or more required UAMIs (${UAMI_CONSOLE}, ${UAMI_OPERATOR}, ${UAMI_CORE}) missing"
  fi
fi

if [[ "$_UAMI_STAGE_SKIPPED" -eq 1 ]]; then
  echo "[deploy-console-azure] Skipping stage identities_rbac (verified: UAMIs, AcrPull/Reader RBAC, Key Vault access, tags, and least-privilege boundary healthy)."
  # The skip check only covers an explicit account, so earlier installs get the missing grant here.
  bind_openai_rbac
  emit_stage_skipped identities_rbac
else
  if [[ "$_UAMI_EXISTED_BEFORE" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    report_stage_drift identities_rbac
  fi
  emit_stage_start identities_rbac
  UAMI_CONSOLE_ID="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$UAMI_CONSOLE_ID" ]]; then
    az_tag_args_for_component "console"
    UAMI_CONSOLE_ID="$(az identity create -g "$RG" -n "$UAMI_CONSOLE" -l "$REGION" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" --query id -o tsv)"
  else
    reconcile_resource_tags_best_effort "$UAMI_CONSOLE_ID" "console"
  fi
  UAMI_CONSOLE_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query principalId -o tsv)"
  UAMI_CONSOLE_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_CONSOLE" --query clientId -o tsv)"

  UAMI_OPERATOR_ID="$(az identity show -g "$RG" -n "$UAMI_OPERATOR" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$UAMI_OPERATOR_ID" ]]; then
    az_tag_args_for_component "operator-api"
    UAMI_OPERATOR_ID="$(az identity create -g "$RG" -n "$UAMI_OPERATOR" -l "$REGION" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" --query id -o tsv)"
  else
    reconcile_resource_tags_best_effort "$UAMI_OPERATOR_ID" "operator-api"
  fi
  UAMI_OPERATOR_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_OPERATOR" --query principalId -o tsv)"
  UAMI_OPERATOR_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_OPERATOR" --query clientId -o tsv)"

  UAMI_CORE_ID="$(az identity show -g "$RG" -n "$UAMI_CORE" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$UAMI_CORE_ID" ]]; then
    az_tag_args_for_component "core"
    UAMI_CORE_ID="$(az identity create -g "$RG" -n "$UAMI_CORE" -l "$REGION" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" --query id -o tsv)"
  else
    reconcile_resource_tags_best_effort "$UAMI_CORE_ID" "core"
  fi
  UAMI_CORE_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_CORE" --query principalId -o tsv)"
  UAMI_CORE_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_CORE" --query clientId -o tsv)"

  if [[ "$WITH_LIFECYCLE_AGENT" -eq 1 ]]; then
    UAMI_AGENT_ID="$(az identity show -g "$RG" -n "$UAMI_AGENT" --query id -o tsv 2>/dev/null || true)"
    if [[ -z "$UAMI_AGENT_ID" ]]; then
      az_tag_args_for_component "lifecycle-agent"
      UAMI_AGENT_ID="$(az identity create -g "$RG" -n "$UAMI_AGENT" -l "$REGION" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" --query id -o tsv)"
    else
      reconcile_resource_tags_best_effort "$UAMI_AGENT_ID" "lifecycle-agent"
    fi
    UAMI_AGENT_PRINCIPAL="$(az identity show -g "$RG" -n "$UAMI_AGENT" --query principalId -o tsv)"
    UAMI_AGENT_CLIENT_ID="$(az identity show -g "$RG" -n "$UAMI_AGENT" --query clientId -o tsv)"
  fi

# The vault comes first, so that an administrator handoff can list its grants too.
az_tag_args_for_component "secrets"
_KV_ACCESS="private"
[[ "$NETWORK_MODE" == "public" ]] && _KV_ACCESS="public"
fdai_kv_ensure_vault "$KEY_VAULT_NAME" "$REGION" "$_KV_ACCESS" "${AZ_COMP_TAG_CLI_ARGS[@]}"
reconcile_resource_tags_best_effort "$FDAI_KV_ID" "secrets"
ensure_role_assignment_with_readback "$UAMI_CONSOLE_PRINCIPAL" "AcrPull" "$ACR_ID" "$UAMI_CONSOLE"
if [[ -n "${UAMI_AGENT_PRINCIPAL:-}" ]]; then
  ensure_role_assignment_with_readback "$UAMI_AGENT_PRINCIPAL" "AcrPull" "$ACR_ID" "$UAMI_AGENT"
  if [[ "$RUNTIME" == "aca" ]]; then
    ensure_role_assignment_with_readback "$UAMI_AGENT_PRINCIPAL" "Contributor" "/subscriptions/${SUB_ID}/resourceGroups/${RG}" "$UAMI_AGENT"
  fi
fi
# The first assignment above shows whether this account may assign roles; the others do not depend on it.
# C2: The installation subscription (or its named resource groups) must be readable. Wider access for
# `--observe-scope management-group` follows in step 4c and never blocks the installation.
assign_core_read_access() {
  if [[ "${#OBSERVE_TARGET_LIST[@]}" -gt 0 ]]; then
    return 0 # step 4c grants the selected scopes, and a missing permission there never stops the installation
  elif [[ "$OBSERVE_SCOPE" == "rg" ]]; then
    echo "[deploy-console-azure] RG-scoped observation enabled (--observe-scope rg): assigning Reader on ${#_OBSERVE_TARGET_SCOPES[@]} resource group(s)."
    for _obs_scope in "${_OBSERVE_TARGET_SCOPES[@]}"; do
      ensure_role_assignment_with_readback "$UAMI_CORE_PRINCIPAL" "Reader" "$_obs_scope" "$UAMI_CORE" \
        || echo "[deploy-console-azure] WARN: RG Reader assignment deferred on '${_obs_scope}'. Admin CLI: az role assignment create --assignee-object-id \"${UAMI_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"Reader\" --scope \"${_obs_scope}\"" >&2
    done
  else
    if ! ensure_role_assignment_with_readback "$UAMI_CORE_PRINCIPAL" "Reader" "/subscriptions/${SUB_ID}" "$UAMI_CORE"; then
      echo "[deploy-console-azure] WARN: subscription-level Reader assignment failed for ${UAMI_CORE} (likely RG-scoped or split-privilege deployer)." >&2
      echo "[deploy-console-azure] Fallback: assigning RG-level Reader on /subscriptions/${SUB_ID}/resourceGroups/${RG} and printing Admin Handoff CLI." >&2
      az role assignment create \
        --assignee-object-id "$UAMI_CORE_PRINCIPAL" \
        --assignee-principal-type ServicePrincipal \
        --role "Reader" \
        --scope "/subscriptions/${SUB_ID}/resourceGroups/${RG}" -o none 2>/dev/null || true
      echo "[deploy-console-azure] Admin Handoff (subscription Reader or custom 'FDAI Reader v1'): az role assignment create --assignee-object-id ${UAMI_CORE_PRINCIPAL} --assignee-principal-type ServicePrincipal --role \"Reader\" --scope /subscriptions/${SUB_ID}" >&2
    fi
  fi
}
# Strictly read-only FinOps, Monitor, Security, and Log Analytics roles so Cost Management, Azure Monitor, Defender, and KQL telemetry populate on fresh subscriptions.
assign_core_observability_roles() {
  if [[ "${#OBSERVE_TARGET_LIST[@]}" -gt 0 ]]; then return 0; fi # step 4c
  for _obs_scope in "${_OBSERVE_TARGET_SCOPES[@]}"; do
    for ro_role in "Cost Management Reader" "Monitoring Reader" "Security Reader" "Log Analytics Reader"; do
      az role assignment create \
        --assignee-object-id "$UAMI_CORE_PRINCIPAL" \
        --assignee-principal-type ServicePrincipal \
        --role "$ro_role" \
        --scope "$_obs_scope" -o none 2>/dev/null \
        && echo "[deploy-console-azure] Read-only RBAC assigned: ${UAMI_CORE} -> ${ro_role} (${_obs_scope})" \
        || echo "[deploy-console-azure] NOTE: optional read-only role '${ro_role}' skipped for ${UAMI_CORE} on ${_obs_scope} (insufficient privilege or already inherited)" >&2
    done
  done
}
_ROLE_STEPS=(operator-registry core-registry console-logs key-vault-access core-read-access core-observability)
run_role_step() {
  case "$1" in
    operator-registry) ensure_role_assignment_with_readback "$UAMI_OPERATOR_PRINCIPAL" "AcrPull" "$ACR_ID" "$UAMI_OPERATOR" ;;
    core-registry) ensure_role_assignment_with_readback "$UAMI_CORE_PRINCIPAL" "AcrPull" "$ACR_ID" "$UAMI_CORE" ;;
    console-logs) assign_console_log_reader ;;
    key-vault-access) ensure_key_vault_grants ;;
    core-read-access) assign_core_read_access ;;
    core-observability) assign_core_observability_roles ;;
  esac
}
for _role_step in "${_ROLE_STEPS[@]}"; do fdai_step_start "$_role_step" run_role_step "$_role_step"; done
fdai_step_wait
for _role_step in "${_ROLE_STEPS[@]}"; do
  if ! fdai_step_ok "$_role_step"; then run_role_step "$_role_step"; fi
done

# Least-privilege RBAC boundary assertion (fail-closed):
# - Console/Operator MI must NOT hold subscription-level Owner/Contributor/Reader
# - Core Observer MI must NOT hold subscription-level Owner/Contributor
CONSOLE_SUB_PRIV="$(az role assignment list --assignee "$UAMI_CONSOLE_PRINCIPAL" --scope "/subscriptions/${SUB_ID}" \
  --query "[?scope=='/subscriptions/${SUB_ID}' && (roleDefinitionName=='Owner' || roleDefinitionName=='Contributor' || roleDefinitionName=='Reader')].roleDefinitionName" -o tsv 2>/dev/null || true)"
if [[ -n "$CONSOLE_SUB_PRIV" ]]; then
  echo "ERROR: least-privilege violation: ${UAMI_CONSOLE} holds subscription-scoped role(s): ${CONSOLE_SUB_PRIV}" >&2
  exit 1
fi
CORE_SUB_WRITE="$(az role assignment list --assignee "$UAMI_CORE_PRINCIPAL" --scope "/subscriptions/${SUB_ID}" \
  --query "[?scope=='/subscriptions/${SUB_ID}' && (roleDefinitionName=='Owner' || roleDefinitionName=='Contributor' || roleDefinitionName=='User Access Administrator')].roleDefinitionName" -o tsv 2>/dev/null || true)"
if [[ -n "$CORE_SUB_WRITE" ]]; then
  echo "ERROR: least-privilege violation: ${UAMI_CORE} holds write/admin subscription role(s): ${CORE_SUB_WRITE}" >&2
  exit 1
fi
echo "[deploy-console-azure] Least-privilege RBAC separation verified (${UAMI_CONSOLE}=AcrPull-only, ${UAMI_CORE}=AcrPull+Reader+ReadOnlyObservability)"

# 4b. Assign Cognitive Services OpenAI User to the bound Azure OpenAI account (if any).
bind_openai_rbac
if [[ "$_UAMI_EXISTED_BEFORE" -eq 1 ]]; then
  emit_stage_repaired identities_rbac
else
  emit_stage_done identities_rbac
fi
fi

# 4b. Optional account menu extras. A missing Graph permission never blocks the installation: the menu
# shows initials until an administrator grants it.
CONSOLE_ACCOUNT_ENV_ARGS=()
if [[ -n "$ACCOUNT_ORG_NAME" ]]; then
  CONSOLE_ACCOUNT_ENV_ARGS+=("FDAI_CONSOLE_ORG_NAME=${ACCOUNT_ORG_NAME}")
  [[ -n "$ORG_DISPLAY_NAME" ]] || ORG_DISPLAY_NAME="$(fdai_tenant_display_name "$TENANT_ID")" || ORG_DISPLAY_NAME=""
  if [[ -z "$ORG_DISPLAY_NAME" && "$RUNTIME" == "aca" ]]; then
    # An installer that cannot read the name keeps the one an earlier run recorded (AKS: see the manifest step).
    ORG_DISPLAY_NAME="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" \
      --query "properties.template.containers[0].env[?name=='FDAI_CONSOLE_ORG_DISPLAY_NAME'].value | [0]" -o tsv 2>/dev/null || true)"
  fi
  if [[ -n "$ORG_DISPLAY_NAME" ]]; then
    CONSOLE_ACCOUNT_ENV_ARGS+=("FDAI_CONSOLE_ORG_DISPLAY_NAME=${ORG_DISPLAY_NAME}")
  else
    echo "[deploy-console-azure] NOTE: Azure returned no organization name to this account. The account menu may show only the tenant ID; pass --org-display-name <name> to set it."
  fi
fi
if [[ -n "$ACCOUNT_PHOTO" ]]; then
  CONSOLE_ACCOUNT_ENV_ARGS+=("FDAI_CONSOLE_ACCOUNT_PHOTO=${ACCOUNT_PHOTO}")
  if fdai_ensure_photo_access "$UAMI_CONSOLE_PRINCIPAL"; then
    echo "[deploy-console-azure] Account photo: ${UAMI_CONSOLE} holds ${FDAI_PHOTO_PERMISSION} (a new grant can take up to 24 hours to apply)."
  else
    echo "[deploy-console-azure] WARNING: ${UAMI_CONSOLE} has no ${FDAI_PHOTO_PERMISSION} permission, so the account menu shows initials. An administrator who can consent to Microsoft Graph application permissions can run:" >&2
    fdai_photo_grant_command "$UAMI_CONSOLE_PRINCIPAL" >&2
  fi
fi
if [[ "${#CONSOLE_ACCOUNT_ENV_ARGS[@]}" -gt 0 && "$FDAI_AAD_ENDPOINT" != "https://login.microsoftonline.com" ]]; then
  # Selects the Microsoft Graph and Resource Manager hosts of a sovereign cloud.
  CONSOLE_ACCOUNT_ENV_ARGS+=("AZURE_AUTHORITY_HOST=${FDAI_AAD_ENDPOINT}")
fi

# 4c. Observe every subscription of the management group and give Core its Resource Graph reader pool.
CORE_OBSERVER_ENV_ARGS=("FDAI_OBSERVE_SCOPE=${OBSERVE_SCOPE}")
CORE_EXTRA_UAMI_IDS=()
if [[ "$OBSERVE_SCOPE" == "subscription" ]]; then
  # Chosen explicitly (it is not the default), so a later update must not widen it.
  CORE_OBSERVER_ENV_ARGS+=("FDAI_OBSERVE_SCOPE_PINNED=1")
  if [[ "${#OBSERVE_TARGET_LIST[@]}" -gt 0 ]]; then
    OA_TENANT_ID="$TENANT_ID"; OA_CORE_PRINCIPAL="$UAMI_CORE_PRINCIPAL"; OA_LOG="deploy-console-azure"
    fdai_oa_grant_targets "${_OBSERVE_TARGET_SCOPES[@]}"
    CORE_OBSERVER_ENV_ARGS+=("FDAI_OBSERVE_TARGETS=${OBSERVE_TARGETS}")
  fi
elif [[ "$OBSERVE_SCOPE" == "management-group" ]]; then
  OA_RG="$RG"; OA_SUB_ID="$SUB_ID"; OA_TENANT_ID="$TENANT_ID"; OA_REGION="$REGION"
  OA_CORE_PRINCIPAL="$UAMI_CORE_PRINCIPAL"; OA_MANAGEMENT_GROUP="$OBSERVE_MANAGEMENT_GROUP"; OA_LOG="deploy-console-azure"
  az_tag_args_for_component "core"
  OA_TAG_ARGS=("${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}")
  if fdai_oa_apply; then
    CORE_OBSERVER_ENV_ARGS=("${OA_CORE_ENV[@]}")
    CORE_EXTRA_UAMI_IDS=("${OA_POOL_IDS[@]}")
  else
    echo "[deploy-console-azure] WARN: could not read the tenant's subscriptions; FDAI observes ${SUB_ID} only. Re-run the installer or update from Lifecycle Hub to retry." >&2
  fi
  if [[ -n "$OBSERVE_MANAGEMENT_GROUP" ]]; then
    CORE_OBSERVER_ENV_ARGS+=("FDAI_OBSERVE_MANAGEMENT_GROUP=${OBSERVE_MANAGEMENT_GROUP}")
  fi
fi

# 4e. AKS observers send to the Console, which passes their signed requests on to Core. Off by default,
# because it opens four Console paths without a sign-in.
# resolve_observer_relay < env array of the installed Console, or nothing
resolve_observer_relay() {
  local recorded
  recorded="$(jq -r '[.[]? | select(.name == "FDAI_OBSERVER_RELAY") | .value][0] // empty' 2>/dev/null || true)"
  if [[ -z "$OBSERVER_RELAY" ]]; then
    if [[ "$recorded" == "1" ]]; then OBSERVER_RELAY="on"; else OBSERVER_RELAY="off"; fi
  fi
}
# observer_relay_env <Console host, or nothing> <address range, or nothing> : NAME=value lines
observer_relay_env() {
  [[ "$OBSERVER_RELAY" == "on" ]] || return 0
  echo "FDAI_OBSERVER_RELAY=1"
  [[ -z "${1:-}" ]] || echo "FDAI_OBSERVER_GATEWAY_ORIGIN=https://$1"
  [[ -z "${2:-}" ]] || echo "FDAI_OBSERVER_GATEWAY_CIDRS=$2"
}
# recorded_relay_host < env array of the installed Console, or nothing : the host that observers already use
recorded_relay_host() {
  jq -r '[.[]? | select(.name == "FDAI_OBSERVER_GATEWAY_ORIGIN") | .value | sub("^https://"; "")][0] // empty' 2>/dev/null || true
}
if [[ "$RUNTIME" == "aca" ]]; then # AKS: the cluster credentials do not exist yet, see the manifest step.
  _RELAY_RECORDED="[]"
  if [[ -z "$OBSERVER_RELAY" ]]; then
    _RELAY_APPS="$(az containerapp list -g "$RG" --query "[?name=='${CA_CONSOLE_NAME}'].properties.template.containers[0].env" -o json)" \
      || { echo "ERROR: could not read whether '${CA_CONSOLE_NAME}' accepts AKS observers. Resume, or pass --observer-relay on|off." >&2; exit 1; }
    _RELAY_RECORDED="$(jq -c '.[0] // []' <<<"${_RELAY_APPS:-[]}")"
  fi
  resolve_observer_relay <<<"$_RELAY_RECORDED"
fi

# 4d. Microsoft 365 mail app. A missing right never blocks the installation: the Console mail card shows the
# commands instead. The Console address is not known yet on a first Container Apps installation, so
# register_mail_app_origins adds it later.
CONSOLE_MAIL_ENV_ARGS=()
MAIL_APP_ID=""
prepare_mail_app() {
  local err rc=0
  err="$(mktemp)"
  if ! fdai_mail_app_inspect "${1:-}" "fdai-mail-${RG}" "$TENANT_ID" "$UAMI_CONSOLE_PRINCIPAL" "$UAMI_CORE_PRINCIPAL" "${@:2}"; then
    echo "Microsoft Entra app registrations could not be read." > "$err"
    rc=1
  elif [[ "$MAIL_APP_STATE" != "ready" ]]; then
    fdai_mail_app_apply 2>"$err" || rc=1
  fi
  [[ "$rc" -eq 0 ]] || echo "[deploy-console-azure] WARNING: the Microsoft 365 mail app is not complete ($(head -n 1 "$err")). To send mail from a Microsoft 365 in another tenant, follow the commands on the Console mail card." >&2
  rm -f "$err"
}
register_mail_app_origins() {
  [[ -n "$MAIL_APP_ID" ]] || return 0
  prepare_mail_app "$MAIL_APP_ID" "$@"
}
if [[ "$M365_MAIL_APP" == "1" ]]; then
  _MAIL_APP_RECORDED="" # AKS: the cluster credentials do not exist yet, see the manifest step.
  if [[ "$RUNTIME" == "aca" ]]; then
    _MAIL_APP_RECORDED="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" \
      --query "properties.template.containers[0].env[?name=='FDAI_GRAPH_MAIL_APP_ID'].value | [0]" -o tsv 2>/dev/null || true)"
  fi
  if [[ -n "$CUSTOM_DOMAIN" ]]; then prepare_mail_app "$_MAIL_APP_RECORDED" "https://${CUSTOM_DOMAIN}"; else prepare_mail_app "$_MAIL_APP_RECORDED"; fi
  # An installer that cannot read Microsoft Entra keeps the app that an earlier run recorded.
  MAIL_APP_ID="${MAIL_APP_ID:-$_MAIL_APP_RECORDED}"
  if [[ -n "$MAIL_APP_ID" ]]; then
    CONSOLE_MAIL_ENV_ARGS=("FDAI_GRAPH_MAIL_APP_ID=${MAIL_APP_ID}")
    echo "[deploy-console-azure] Microsoft 365 mail app: ${MAIL_APP_ID} (no permission until a Microsoft 365 administrator approves it on the Console mail card)."
  fi
fi

# 4e. Mail Logic App. A missing right never blocks the installation: the Console mail card then names the
# update that prepares it.
CORE_MAIL_ENV_ARGS=()
MAIL_LOGIC_URL="" MAIL_LOGIC_CONNECTION_ID=""
prepare_mail_logic_app() {
  local err rc=0
  err="$(mktemp)"
  FDAI_MAIL_LOGIC_TAGS="$(az_tags_json_from_pairs "${RESOURCE_TAGS[@]}")"
  fdai_mail_logic_inspect "$SUB_ID" "$RG" "$REGION" "$TENANT_ID" "$UAMI_CONSOLE_PRINCIPAL" "$UAMI_CORE_PRINCIPAL" 2>"$err" || rc=1
  if [[ "$rc" -eq 0 && "$MAIL_LOGIC_STATE" != "ready" && "$MAIL_LOGIC_STATE" != "unsupported" ]]; then
    fdai_mail_logic_apply 2>"$err" || rc=1
  fi
  [[ "$rc" -eq 0 ]] || echo "[deploy-console-azure] WARNING: the mail Logic App is not complete ($(head -n 1 "$err")). Mail through a signed-in sender account stays unavailable until the next update; Microsoft Graph mail is not affected." >&2
  rm -f "$err"
}
if [[ "$MAIL_LOGIC_APP" == "1" ]]; then
  prepare_mail_logic_app
  if [[ -n "$MAIL_LOGIC_URL" && -n "$MAIL_LOGIC_CONNECTION_ID" ]]; then
    CONSOLE_MAIL_ENV_ARGS+=("FDAI_MAIL_LOGIC_APP_URL=${MAIL_LOGIC_URL}" "FDAI_MAIL_CONNECTION_ID=${MAIL_LOGIC_CONNECTION_ID}")
    CORE_MAIL_ENV_ARGS=("FDAI_MAIL_LOGIC_APP_URL=${MAIL_LOGIC_URL}")
    echo "[deploy-console-azure] Mail Logic App: ${FDAI_MAIL_LOGIC_NAME} (sends nothing until an Owner signs in on the Console mail card)."
  else
    MAIL_LOGIC_URL="" MAIL_LOGIC_CONNECTION_ID="" # one without the other is not used
  fi
fi

# Helper: emit ordered migration SQL stream using pure Bash + jq
list_migration_files() {
  local mdir="$ROOT/migrations"
  if [[ -n "$REGISTERED_INSTALLATION" ]]; then
    { git -C "$ROOT" show "${release_commit}:migrations/0000_execution_order.json" | jq -r '.files[]' &&
      git -C "$ROOT" ls-tree --name-only "${release_commit}:migrations" | awk '/^00[0-9][0-9]_.*\.sql$/ && !/^000[01]_/' | sort; } | awk '!seen[$0]++'
    return
  fi
  {
    jq -r '.files[]' "$mdir/0000_execution_order.json"
    find "$mdir" -maxdepth 1 -type f -name '00[0-9][0-9]_*.sql' ! -name '0000_*' ! -name '0001_*' -printf '%f\n' | sort
  } | awk '!seen[$0]++'
}

build_migration_sql() {
  local mdir="$ROOT/migrations"
  printf 'CREATE EXTENSION IF NOT EXISTS pgcrypto;\nCREATE EXTENSION IF NOT EXISTS "uuid-ossp";\nCREATE EXTENSION IF NOT EXISTS vector;\n'
  local rel ordered
  ordered="$(list_migration_files)" || return 1
  while IFS= read -r rel; do
    if [[ -n "$REGISTERED_INSTALLATION" ]]; then
      printf '\n-- %s\n' "$rel"; git -C "$ROOT" show "${release_commit}:migrations/$rel" || return 1; printf '\n'
    elif [[ -f "$mdir/$rel" ]]; then
      printf '\n-- %s\n' "$rel"
      cat "$mdir/$rel"
      printf '\n'
    else
      echo "ERROR: migration file '${rel}' is missing from ${mdir}, so the database cannot be prepared completely." >&2
      return 1
    fi
  done <<<"$ordered"
}

# 5. Provision Managed PostgreSQL Flexible Server when --database managed
FDAI_DB_DSN=""
DEFER_PUBLIC_PG_MIGRATION=0
PUBLIC_PG_PW=""
# hydrate_existing_db_dsn: prints the retained workload DSN.
#   rc 0 found, rc 3 confirmed absent, rc 1 could not read (throttling/RBAC/network) - callers must
#   NOT treat rc 1 as "absent" (that would silently rotate the PG admin password under live workloads).
hydrate_existing_db_dsn() {
  local out app_cand rc saw_fail=0
  if [[ -n "${FDAI_DATABASE_URL:-}" ]]; then
    printf '%s\n' "$FDAI_DATABASE_URL"
    return 0
  fi
  if [[ "$RUNTIME" == "aca" ]]; then
    for app_cand in "$CA_CORE_NAME" "$CA_OPERATOR_NAME" "$CA_CONSOLE_NAME"; do
      [[ -n "$app_cand" ]] || continue
      rc=0
      out="$(az_read containerapp secret show -g "$RG" -n "$app_cand" --secret-name fdai-database-url --query value -o tsv)" || rc=$?
      if [[ "$rc" -eq 0 && -n "$out" ]]; then
        printf '%s\n' "$out"
        return 0
      fi
      [[ "$rc" -eq 1 ]] && saw_fail=1
    done
  elif command -v kubectl >/dev/null 2>&1; then
    rc=0
    out="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" FDAI_DATABASE_URL fdai-kv-core fdai-kv-operator fdai-kv-console fdai-db-secret)" || rc=$?
    if [[ "$rc" -eq 0 && -n "$out" ]]; then
      printf '%s\n' "$out"
      return 0
    fi
    [[ "$rc" -eq 1 ]] && saw_fail=1
  fi
  if [[ "$saw_fail" -eq 1 ]]; then
    return 1
  fi
  return 3
}

# read_retained_dsn_or_abort <var-name>: sets the named variable to the retained DSN ("" when absent);
# aborts on read failure instead of rotating credentials.
read_retained_dsn_or_abort() {
  local __var="$1" __val="" __rc=0
  __val="$(hydrate_existing_db_dsn)" || __rc=$?
  if [[ "$__rc" -eq 1 ]]; then
    echo "ERROR: could not read the retained 'fdai-database-url' secret (transient Azure/Kubernetes read failure after retries)." >&2
    echo "       Refusing to rotate the PostgreSQL admin password while workloads may still use the current one; re-run when the read succeeds." >&2
    exit 1
  fi
  printf -v "$__var" '%s' "$__val"
}

# PostgreSQL Flexible Server ARM helpers: the admin password travels only via stdin -> jq -> az rest stdin
# (never argv, never a temp file).
pg_arm_uri() {
  printf '%s/subscriptions/%s/resourceGroups/%s/providers/Microsoft.DBforPostgreSQL/flexibleServers/%s?api-version=2024-08-01' \
    "$ARM_ENDPOINT" "$SUB_ID" "$PG_RG" "$PG_SERVER"
}

wait_pg_ready() {
  local state="" i
  for i in $(seq 1 "${FDAI_PG_READY_POLLS:-120}"); do
    state="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query state -o tsv 2>/dev/null || true)"
    [[ "$state" == "Ready" ]] && return 0
    if [[ "$state" == "Failed" || "$state" == "Dropping" ]]; then
      break
    fi
    sleep "${FDAI_PG_READY_INTERVAL:-10}"
  done
  echo "ERROR: Managed PostgreSQL '${PG_SERVER}' did not reach Ready (state=${state:-unknown})." >&2
  return 1
}

# pg_arm_set_admin_password  (password on stdin)
pg_arm_set_admin_password() {
  jq -cn --rawfile pw /dev/stdin '{properties: {administratorLoginPassword: $pw}}' |
    az rest --method patch --uri "$(pg_arm_uri)" --body @/dev/stdin --headers Content-Type=application/json --output none
}

# pg_arm_create <tier> <sku>  (password on stdin)
pg_arm_create() {
  local tier="$1" sku="$2" pna="Enabled" ha="Disabled" geo="Disabled" retention=7 aad="Disabled" tags_json
  [[ "$NETWORK_MODE" != "public" ]] && pna="Disabled"
  if [[ "$DEPLOYMENT_MODE" == "production" ]]; then
    retention=35
    if [[ "$tier" != "Burstable" ]]; then
      ha="ZoneRedundant"
      geo="Enabled"
    fi
  fi
  [[ "${PG_ENTRA_AUTH:-0}" == "1" ]] && aad="Enabled"
  tags_json="$(az_tags_json_for_component "state-store")"
  jq -cn --rawfile pw /dev/stdin --arg loc "$REGION" --arg tier "$tier" --arg sku "$sku" --arg admin "$PG_USER" \
    --arg pna "$pna" --arg ha "$ha" --arg geo "$geo" --argjson ret "$retention" --arg aad "$aad" --argjson tags "$tags_json" '
    {
      location: $loc,
      sku: { name: $sku, tier: $tier },
      tags: $tags,
      properties: {
        createMode: "Create",
        version: "16",
        administratorLogin: $admin,
        administratorLoginPassword: $pw,
        storage: { storageSizeGB: 32 },
        network: { publicNetworkAccess: $pna },
        backup: { backupRetentionDays: $ret, geoRedundantBackup: $geo },
        highAvailability: { mode: $ha },
        authConfig: { activeDirectoryAuth: $aad, passwordAuth: "Enabled" }
      }
    }' | az rest --method put --uri "$(pg_arm_uri)" --body @/dev/stdin --headers Content-Type=application/json --output none
}

_DB_PREEXISTED=0
if [[ "$DATABASE_MODE" == "managed" ]]; then
  PG_HOST="${PG_SERVER}.${PG_DNS_SUFFIX}"
  if [[ -z "$EXISTING_PG_SERVER" ]]; then
    _PG_EXISTS=0
    _PG_INFO_JSON=""
    if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
      _pg_show_rc=0
      _PG_INFO_JSON="$(az_read postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" -o json)" || _pg_show_rc=$?
      if [[ "$_pg_show_rc" -eq 1 ]]; then
        echo "ERROR: could not read Managed PostgreSQL '${PG_SERVER}' (read failure is not 'absent'; refusing to create or re-key it)." >&2
        exit 1
      fi
      [[ "$_pg_show_rc" -eq 3 ]] && _PG_INFO_JSON=""
    fi
    if [[ -n "$_PG_INFO_JSON" ]]; then
      _PG_EXISTS=1
      _DB_PREEXISTED=1
      _PG_LOC="$(printf '%s' "$_PG_INFO_JSON" | jq -r '.location // empty')"
      _PG_STATE="$(printf '%s' "$_PG_INFO_JSON" | jq -r '.state // empty')"
      _PG_PUB_ACCESS="$(printf '%s' "$_PG_INFO_JSON" | jq -r '.network.publicNetworkAccess // empty')"
      _PG_ID_CUR="$(printf '%s' "$_PG_INFO_JSON" | jq -r '.id // empty')"
      if [[ -n "$_PG_LOC" && "$(normalize_azure_region "$_PG_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
        fail_immutable_drift "PostgreSQL Flexible Server '${PG_SERVER}'" "exists in region '${_PG_LOC}', expected '${REGION}' (cannot move region in place; remove or use a different server name/RG)"
      fi
      if [[ "$_PG_STATE" == "Failed" || "$_PG_STATE" == "Dropping" ]]; then
        fail_immutable_drift "PostgreSQL Flexible Server '${PG_SERVER}'" "is in '${_PG_STATE}' state; refusing automatic deletion to protect data — inspect/delete manually and resume"
      fi
    fi
    _DB_STAGE_SKIPPED=0
    STAGE_DRIFT_REASON=""
    if [[ "$_PG_EXISTS" -eq 1 ]] && can_auto_skip_stage; then
      _DB_HEALTHY=1
      if [[ "$_PG_STATE" != "Ready" ]]; then
        _DB_HEALTHY=0; STAGE_DRIFT_REASON="PostgreSQL Flexible Server state='${_PG_STATE:-unknown}' (expected Ready)"
      elif [[ "$NETWORK_MODE" != "public" && "${_PG_PUB_ACCESS,,}" == "enabled" ]]; then
        _DB_HEALTHY=0; STAGE_DRIFT_REASON="PostgreSQL publicNetworkAccess is Enabled in ${NETWORK_MODE} mode"
      elif [[ "$NETWORK_MODE" == "public" && "${_PG_PUB_ACCESS,,}" == "disabled" ]]; then
        _DB_HEALTHY=0; STAGE_DRIFT_REASON="PostgreSQL publicNetworkAccess is Disabled in public mode"
      elif ! az postgres flexible-server db show -g "$PG_RG" -s "$PG_SERVER" -n "$PG_DB" >/dev/null 2>&1; then
        _DB_HEALTHY=0; STAGE_DRIFT_REASON="database '${PG_DB}' missing on '${PG_SERVER}'"
      fi
      if [[ "$_DB_HEALTHY" -eq 1 ]]; then
        read_retained_dsn_or_abort _RETAINED_DSN
        if [[ -n "$_RETAINED_DSN" ]]; then
          FDAI_DB_DSN="$_RETAINED_DSN"
          unset _RETAINED_DSN
          if [[ "$NETWORK_MODE" != "public" ]]; then
            PRIVATE_PG_ID="$_PG_ID_CUR"
          fi
          _DB_STAGE_SKIPPED=1
          echo "[deploy-console-azure] Skipping stage database (verified: Managed PostgreSQL '${PG_SERVER}' Ready, db '${PG_DB}', network=${_PG_PUB_ACCESS:-ok}, retained DSN healthy)."
          emit_stage_skipped database
        else
          STAGE_DRIFT_REASON="retained workload DB DSN not yet stored; synchronizing credentials"
        fi
      fi
    fi
    if [[ "$_DB_STAGE_SKIPPED" -eq 0 ]]; then
      if [[ "$_PG_EXISTS" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
        report_stage_drift database
      fi
      emit_stage_start database
      if [[ "$_PG_EXISTS" -eq 1 ]]; then
        if [[ "${_PG_STATE:-}" == "Stopped" ]]; then
          echo "[deploy-console-azure] Repair: starting stopped Managed PostgreSQL Flexible Server '${PG_SERVER}'..."
          az postgres flexible-server start -g "$PG_RG" -n "$PG_SERVER" -o none
        fi
        if [[ "$NETWORK_MODE" != "public" && "${_PG_PUB_ACCESS,,}" == "enabled" ]]; then
          echo "[deploy-console-azure] Repair: disabling public network access on Managed PostgreSQL '${PG_SERVER}' for ${NETWORK_MODE} mode..."
          az postgres flexible-server update -g "$PG_RG" -n "$PG_SERVER" --public-access Disabled -o none
        elif [[ "$NETWORK_MODE" == "public" && "${_PG_PUB_ACCESS,,}" == "disabled" ]]; then
          echo "[deploy-console-azure] Repair: enabling public network access on Managed PostgreSQL '${PG_SERVER}' for public mode..."
          _pg_pub_err=""
          set +e
          _pg_pub_err="$(az postgres flexible-server update -g "$PG_RG" -n "$PG_SERVER" --public-access Enabled -o none 2>&1)"
          _pg_pub_rc=$?
          set -e
          if [[ "$_pg_pub_rc" -ne 0 ]]; then
            echo "ERROR: Failed to enable public network access on Managed PostgreSQL '${PG_SERVER}' (likely Azure Policy denying publicNetworkAccess=Enabled; use --network-mode private-backends or full-private): ${_pg_pub_err}" >&2
            exit 1
          fi
        fi
        fdai_pg_ensure_db "$PG_RG" "$PG_SERVER" "$PG_DB" || exit 1
        reconcile_resource_tags_best_effort "$_PG_ID_CUR" "state-store"
        read_retained_dsn_or_abort _RETAINED_DSN
        if [[ -n "$_RETAINED_DSN" ]]; then
          echo "[deploy-console-azure] Reusing existing Managed PostgreSQL Flexible Server '${PG_SERVER}' and retained DSN secret."
          FDAI_DB_DSN="$_RETAINED_DSN"
          unset _RETAINED_DSN
          if [[ "$NETWORK_MODE" != "public" ]]; then
            PRIVATE_PG_ID="$_PG_ID_CUR"
          fi
        else
          PG_PW="$(generate_pg_password)"
          echo "[deploy-console-azure] Reusing existing Managed PostgreSQL Flexible Server '${PG_SERVER}'; synchronizing admin password for idempotent rerun."
          printf '%s' "$PG_PW" | pg_arm_set_admin_password
          wait_pg_ready || exit 1
          if [[ "$NETWORK_MODE" != "public" ]]; then
            PRIVATE_PG_ID="$_PG_ID_CUR"
            PRIVATE_PG_PW="$PG_PW"
            DEFER_PRIVATE_PG_MIGRATION=1
          else
            if [[ "$ALLOW_AZURE_SERVICES_FIREWALL" == "1" ]]; then
              az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n AllowAzureServices --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none 2>/dev/null || true
            fi
            PUBLIC_PG_PW="$PG_PW"
            DEFER_PUBLIC_PG_MIGRATION=1
          fi
          FDAI_DB_DSN="postgresql://${PG_USER}:${PG_PW}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
          unset PG_PW
        fi
        emit_stage_repaired database
      else
        PG_PW="$(generate_pg_password)"
        PG_PUBLIC_ACCESS_FLAG="0.0.0.0"
        if [[ "$NETWORK_MODE" != "public" ]]; then
          PG_PUBLIC_ACCESS_FLAG="Disabled"
        elif [[ "$ALLOW_AZURE_SERVICES_FIREWALL" == "0" ]]; then
          PG_PUBLIC_ACCESS_FLAG="None"
        fi
        PG_HARDENING_ARGS=()
        if [[ "$DEPLOYMENT_MODE" == "production" ]]; then
          PG_SKU_CANDIDATES=("GeneralPurpose|Standard_D2ds_v5" "GeneralPurpose|Standard_D2ads_v5" "Burstable|Standard_B1ms")
        else
          PG_SKU_CANDIDATES=("Burstable|Standard_B1ms" "GeneralPurpose|Standard_D2ds_v5" "GeneralPurpose|Standard_D2ads_v5")
        fi
        az_tag_args_for_component "state-store"
        _PG_CREATED=0
        _PG_LAST_ERR=""
        for spec in "${PG_SKU_CANDIDATES[@]}"; do
          TIER="${spec%%|*}"
          SKU="${spec#*|}"
          PG_HARDENING_ARGS=()
          if [[ "$DEPLOYMENT_MODE" == "production" && "$TIER" == "Burstable" && "$ALLOW_PG_DOWNGRADE" != "1" ]]; then
            echo "ERROR: no GeneralPurpose PostgreSQL SKU with zone-redundant HA is available in ${REGION} (last error: ${_PG_LAST_ERR%%$'\n'*})." >&2
            echo "       Refusing to downgrade a production deployment to ${TIER}/${SKU} without HA; pick another --region or pass --allow-pg-downgrade explicitly." >&2
            exit 1
          fi
          if [[ "$DEPLOYMENT_MODE" == "production" && "$TIER" == "Burstable" ]]; then
            echo "[deploy-console-azure] WARN: --allow-pg-downgrade: production PostgreSQL falls back to ${TIER}/${SKU} without zone-redundant HA." >&2
          fi
          set +e
          _PG_LAST_ERR="$(printf '%s' "$PG_PW" | pg_arm_create "$TIER" "$SKU" 2>&1)"
          _pg_rc=$?
          set -e
          if [[ "$_pg_rc" -eq 0 ]]; then
            if ! wait_pg_ready; then
              echo "ERROR: Managed PostgreSQL '${PG_SERVER}' (${TIER}/${SKU}) was accepted by ARM but did not become Ready." >&2
              exit 1
            fi
            _PG_CREATED=1
            break
          fi
          if echo "$_PG_LAST_ERR" | grep -qiE "RequestDisallowedByPolicy|DisallowedByPolicy|PolicyViolation|AuthorizationFailed"; then
            echo "ERROR: PostgreSQL Flexible Server creation (${PG_SERVER}, sku=${SKU}) was denied by Azure Policy or RBAC: ${_PG_LAST_ERR}" >&2
            exit 1
          fi
          echo "[deploy-console-azure] PostgreSQL SKU '${TIER}/${SKU}' unavailable in ${REGION} (${_PG_LAST_ERR%%$'\n'*}); trying next candidate..." >&2
        done
        if [[ "$_PG_CREATED" -ne 1 ]]; then
          echo "ERROR: Failed to create Managed PostgreSQL Flexible Server '${PG_SERVER}' across all SKU candidates: ${_PG_LAST_ERR}" >&2
          exit 1
        fi
        fdai_pg_ensure_db "$PG_RG" "$PG_SERVER" "$PG_DB" || exit 1
        if [[ "$NETWORK_MODE" != "public" ]]; then
          PRIVATE_PG_ID="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query id -o tsv)"
          PRIVATE_PG_PW="$PG_PW"
          DEFER_PRIVATE_PG_MIGRATION=1
          echo "[deploy-console-azure] Managed PostgreSQL Flexible Server created with public-access=Disabled; Private Endpoint + VNet migration job will run after VNet provisioning (${PG_HOST})."
        else
          if [[ "$ALLOW_AZURE_SERVICES_FIREWALL" == "1" ]]; then
            echo "[deploy-console-azure] NOTE: Enabling AllowAzureServices firewall rule (pass --no-allow-azure-services when using Private Endpoints)."
            az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n AllowAzureServices --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none 2>/dev/null || true
          fi
          PUBLIC_PG_PW="$PG_PW"
          DEFER_PUBLIC_PG_MIGRATION=1
        fi
        FDAI_DB_DSN="postgresql://${PG_USER}:${PG_PW}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
        unset PG_PW
        emit_stage_done database
      fi
    fi
  else
    _DB_PREEXISTED=1
    if [[ -z "${FDAI_DATABASE_URL:-}" ]]; then
      echo "ERROR: --pg-server requires FDAI_DATABASE_URL in environment" >&2
      exit 1
    fi
    if [[ "$NETWORK_MODE" != "public" ]]; then
      PRIVATE_PG_ID="$(az postgres flexible-server show -g "$PG_RG" -n "$PG_SERVER" --query id -o tsv)"
    fi
    FDAI_DB_DSN="$FDAI_DATABASE_URL"
    if can_auto_skip_stage; then emit_stage_skipped database; else emit_stage_start database; emit_stage_done database; fi
  fi
else
  if can_auto_skip_stage && [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then emit_stage_skipped database; else emit_stage_start database; emit_stage_done database; fi
fi

# The settings of the managed PostgreSQL server (infra/modules/state-store/postgres-flex/main.tf).
apply_managed_pg_settings() {
  [[ "$DATABASE_MODE" == "managed" ]] || return 0
  fdai_pg_apply_settings "$PG_RG" "$PG_SERVER"
}

run_public_managed_pg_migration() {
  if [[ "$DEFER_PUBLIC_PG_MIGRATION" != "1" || -z "$PUBLIC_PG_PW" ]]; then
    return 0
  fi
  if ! command -v psql >/dev/null 2>&1; then
    echo "ERROR: Local 'psql' client is required for public Managed PostgreSQL migrations (install postgresql-client or use --network-mode private-backends to run migrations via VNet ACA Job without local psql)." >&2
    exit 1
  fi
  MY_IP=""
  local _ip_url _cand_ip
  for _ip_url in "https://api.ipify.org" "https://ifconfig.me/ip" "https://checkip.amazonaws.com"; do
    _cand_ip="$(curl --proto '=https' --tlsv1.2 -fsS -m 10 "$_ip_url" 2>/dev/null | tr -d '[:space:]' || true)"
    if [[ "$_cand_ip" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]]; then
      MY_IP="$_cand_ip"
      break
    fi
  done
  if [[ -z "$MY_IP" ]]; then
    echo "ERROR: could not determine valid workstation public IPv4 for temporary PostgreSQL firewall rule (use --network-mode private-backends to run migrations via VNet job)." >&2
    exit 1
  fi
  _temp_fw_err=""
  set +e
  _temp_fw_err="$(az postgres flexible-server firewall-rule create -g "$PG_RG" -s "$PG_SERVER" -n temp-migrate --start-ip-address "$MY_IP" --end-ip-address "$MY_IP" -o none 2>&1)"
  _temp_fw_rc=$?
  set -e
  if [[ "$_temp_fw_rc" -ne 0 ]]; then
    echo "ERROR: Failed to create temporary PostgreSQL migration firewall rule 'temp-migrate' (use --network-mode private-backends to run migrations via VNet job without public firewall rules): ${_temp_fw_err}" >&2
    exit 1
  fi
  TEMP_FW_PG_RG="$PG_RG"
  TEMP_FW_PG_SERVER="$PG_SERVER"

  PG_MIGRATE_LOG="$(mktemp /tmp/.fdai-pg-migrate-XXXXXX.log)"
  TEMP_FILES+=("$PG_MIGRATE_LOG")
  set +e
  PG_MIGRATE_SQL="$(mktemp /tmp/.fdai-pg-migrate-XXXXXX.sql)"
  PG_MIGRATE_RUNNER="$(mktemp /tmp/.fdai-pg-migrate-XXXXXX.sh)"
  TEMP_FILES+=("$PG_MIGRATE_SQL" "$PG_MIGRATE_RUNNER")
  build_migration_sql > "$PG_MIGRATE_SQL"
  fdai_ledger_migrator_script > "$PG_MIGRATE_RUNNER"
  PGPASSWORD="$PUBLIC_PG_PW" PGSSLMODE=require PGHOST="$PG_HOST" PGPORT=5432 PGUSER="$PG_USER" PGDATABASE="$PG_DB" \
    /bin/sh "$PG_MIGRATE_RUNNER" "$PG_MIGRATE_SQL" >"$PG_MIGRATE_LOG" 2>&1
  PG_EXIT=$?
  set -e
  unset PUBLIC_PG_PW
  az postgres flexible-server firewall-rule delete \
    -g "$PG_RG" -s "$PG_SERVER" -n temp-migrate --yes -o none >/dev/null 2>&1 || true
  TEMP_FW_PG_RG=""
  TEMP_FW_PG_SERVER=""
  if [[ "$PG_EXIT" -ne 0 ]] || grep -qiE "FATAL:|could not connect|password authentication failed" "$PG_MIGRATE_LOG"; then
    echo "ERROR: PostgreSQL migration failed (exit=${PG_EXIT}); inspect redacted tail:" >&2
    tail -n 20 "$PG_MIGRATE_LOG" >&2
    exit 1
  fi
  echo "[deploy-console-azure] Managed PostgreSQL Flexible Server migrations verified (${PG_HOST})"
}

# 6. Shared Entra ID v2 App Registration (pure-shell RFC 4122 UUIDv5)
EXISTING_ASSERT_KEY=""
EXISTING_CONTROL_TOKEN=""
EXISTING_ENTRA_AUTH_SECRET=""
if [[ "$RUNTIME" == "aca" ]]; then
  EXISTING_ASSERT_KEY="$(az containerapp secret show -g "$RG" -n "$CA_OPERATOR_NAME" --secret-name easy-auth-assertion-key --query value -o tsv 2>/dev/null || true)"
  EXISTING_CONTROL_TOKEN="$(az containerapp secret show -g "$RG" -n "$CA_OPERATOR_NAME" --secret-name operator-control-token --query value -o tsv 2>/dev/null || true)"
  EXISTING_ENTRA_AUTH_SECRET="$(az containerapp secret show -g "$RG" -n "$CA_CONSOLE_NAME" --secret-name microsoft-provider-authentication-secret --query value -o tsv 2>/dev/null || true)"
elif command -v kubectl >/dev/null 2>&1; then
  EXISTING_ASSERT_KEY="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" FDAI_EASY_AUTH_ASSERTION_KEY fdai-kv-operator fdai-kv-console fdai-easy-auth-secret || true)"
  EXISTING_CONTROL_TOKEN="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" FDAI_OPERATOR_CONTROL_TOKEN fdai-kv-operator fdai-kv-console fdai-kv-core fdai-control-token-secret || true)"
fi
ASSERT_KEY="${EXISTING_ASSERT_KEY:-$(openssl rand -hex 32)}"
OPERATOR_CONTROL_TOKEN="${EXISTING_CONTROL_TOKEN:-$(openssl rand -hex 32)}"
unset EXISTING_ASSERT_KEY EXISTING_CONTROL_TOKEN
ENTRA_APP_NAME="${ENTRA_APP_NAME:-fdai-console-${RUNTIME}-${SUB_HASH}}"
APP_ID="${ENTRA_APP_ID:-}"
if [[ -z "$APP_ID" ]]; then
  APP_ID="$(az ad app list --display-name "$ENTRA_APP_NAME" --query "[0].appId" -o tsv 2>/dev/null || true)"
fi
_ENTRA_STAGE_SKIPPED=0
_ENTRA_EXISTED_BEFORE=0
_ENTRA_REPAIRED=0
STAGE_DRIFT_REASON=""
if [[ -n "$APP_ID" ]]; then
  _ENTRA_EXISTED_BEFORE=1
  _ENTRA_APP_JSON="$(az ad app show --id "$APP_ID" -o json 2>/dev/null || true)"
  OBJ_ID="$(printf '%s' "$_ENTRA_APP_JSON" | jq -r '.id // empty' 2>/dev/null || true)"
  if can_auto_skip_stage; then
    if [[ -z "$OBJ_ID" ]]; then
      # An account without directory read access gets the same empty answer as a wrong App ID.
      _ENTRA_STAGE_SKIPPED=1
      echo "[deploy-console-azure] Skipping stage entra_app (not verified: this account could not read an Entra app with appId=${APP_ID})."
      echo "WARNING: check that the App ID exists. An account that can read the directory runs: az ad app show --id ${APP_ID} --query displayName -o tsv" >&2
    elif [[ "${FDAI_SKIP_ENTRA_GRAPH_MUTATION:-0}" == "1" ]]; then
      _ENTRA_STAGE_SKIPPED=1
      echo "[deploy-console-azure] Skipping stage entra_app (verified: pre-provisioned Entra app '${ENTRA_APP_NAME}', appId=${APP_ID})."
    elif az ad sp show --id "$APP_ID" >/dev/null 2>&1; then
      _ENTRA_STAGE_SKIPPED=1
      echo "[deploy-console-azure] Skipping stage entra_app (verified: Entra app '${ENTRA_APP_NAME}' and Service Principal healthy, appId=${APP_ID})."
    else
      STAGE_DRIFT_REASON="Entra Service Principal missing for appId=${APP_ID}"
    fi
  fi
fi
if [[ "$_ENTRA_STAGE_SKIPPED" -eq 0 ]]; then
  if [[ "$_ENTRA_EXISTED_BEFORE" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    report_stage_drift entra_app
  fi
  emit_stage_start entra_app
fi
if [[ -z "$APP_ID" ]]; then
  set +e
  APP_CREATE_OUT="$(az ad app create --display-name "$ENTRA_APP_NAME" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv 2>&1)"
  APP_CREATE_RC=$?
  set -e
  if [[ "$APP_CREATE_RC" -ne 0 ]]; then
    SIGNED_IN_OID="$(az ad signed-in-user show --query id -o tsv 2>/dev/null || true)"
    OWNER_TARGET="${SIGNED_IN_OID:-${DEPLOYER_PRINCIPAL_OID:-${DEPLOYER_OID:-<CONTRIBUTOR_USER_OBJECT_ID>}}}"
    echo "ERROR: Entra ID app registration failed (${ENTRA_APP_NAME}): ${APP_CREATE_OUT}" >&2
    if [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 ]]; then
      cat >&2 <<ENTRA_HANDOFF_MI_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Developer or Cloud Application Administrator (NOT Azure RBAC-only Admin):
# Target Entra tenant: ${TENANT_ID} (if tenantId below differs, run: az login --tenant "${TENANT_ID}")
# VM Managed Identities typically lack Microsoft Graph permissions, so before clicking Resume, paste the printed ENTRA_APP_ID into the Entra App ID field in /setup and save the printed client secret on the VM as ~/.fdai/entra-client-secret.
# To save the secret on the VM, run this there, paste the secret, then press Enter and Ctrl+D: ( umask 077; cat > ~/.fdai/entra-client-secret )
az account show --query "{user:user.name,tenantId:tenantId}" -o table
APP_ID=\$(az ad app list --display-name "${ENTRA_APP_NAME}" --query "[0].appId" -o tsv)
if [ -z "\$APP_ID" ]; then APP_ID=\$(az ad app create --display-name "${ENTRA_APP_NAME}" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv); fi
if [ -n "\$APP_ID" ]; then
  az ad app owner add --id "\$APP_ID" --owner-object-id "${OWNER_TARGET}" 2>/dev/null || true
  az ad sp create --id "\$APP_ID" -o none 2>/dev/null || true
  az ad app credential reset --id "\$APP_ID" --append --display-name "aca-easy-auth-${REGION}" --years 1 --query password -o tsv
  echo "ENTRA_APP_ID=\$APP_ID"
else
  echo "ERROR: Entra app creation failed. Verify active Entra role (Application Developer / Cloud Application Administrator) in tenant ${TENANT_ID}." >&2
fi
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_HANDOFF_MI_EOF
    else
      cat >&2 <<ENTRA_HANDOFF_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Developer or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
# Target Entra tenant: ${TENANT_ID} (if tenantId below differs, run: az login --tenant "${TENANT_ID}")
az account show --query "{user:user.name,tenantId:tenantId}" -o table
APP_ID=\$(az ad app list --display-name "${ENTRA_APP_NAME}" --query "[0].appId" -o tsv)
if [ -z "\$APP_ID" ]; then APP_ID=\$(az ad app create --display-name "${ENTRA_APP_NAME}" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv); fi
if [ -n "\$APP_ID" ]; then
  az ad app owner add --id "\$APP_ID" --owner-object-id "${OWNER_TARGET}" 2>/dev/null || true
  az ad sp create --id "\$APP_ID" -o none 2>/dev/null || true
  echo "ENTRA_APP_ID=\$APP_ID"
else
  echo "ERROR: Entra app creation failed. Verify active Entra role (Application Developer / Cloud Application Administrator) in tenant ${TENANT_ID}." >&2
fi
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_HANDOFF_EOF
    fi
    exit 1
  fi
  APP_ID="$APP_CREATE_OUT"
fi
OBJ_ID="$(az ad app show --id "$APP_ID" --query id -o tsv 2>/dev/null || true)"
SCOPE_ID="$(az ad app show --id "$APP_ID" --query "api.oauth2PermissionScopes[?value=='access'].id | [0]" -o tsv 2>/dev/null || true)"
[[ -n "$SCOPE_ID" ]] || SCOPE_ID="$(uuid5_dns "${APP_ID}.access")"
ROLE_OWNER="$(az ad app show --id "$APP_ID" --query "appRoles[?value=='Owner'].id | [0]" -o tsv 2>/dev/null || true)"
[[ -n "$ROLE_OWNER" ]] || ROLE_OWNER="$(uuid5_dns "${APP_ID}.role.Owner")"
ROLE_APPROVER="$(az ad app show --id "$APP_ID" --query "appRoles[?value=='Approver'].id | [0]" -o tsv 2>/dev/null || true)"
[[ -n "$ROLE_APPROVER" ]] || ROLE_APPROVER="$(uuid5_dns "${APP_ID}.role.Approver")"
ROLE_CONTRIB="$(az ad app show --id "$APP_ID" --query "appRoles[?value=='Contributor'].id | [0]" -o tsv 2>/dev/null || true)"
[[ -n "$ROLE_CONTRIB" ]] || ROLE_CONTRIB="$(uuid5_dns "${APP_ID}.role.Contributor")"
if [[ "$_ENTRA_STAGE_SKIPPED" -eq 0 && "$_ENTRA_EXISTED_BEFORE" -eq 1 && -n "$OBJ_ID" && "${FDAI_SKIP_ENTRA_GRAPH_MUTATION:-0}" != "1" ]]; then
  if ! az ad sp show --id "$APP_ID" >/dev/null 2>&1; then
    az ad sp create --id "$APP_ID" -o none 2>/dev/null || true
    _ENTRA_REPAIRED=1
  fi
fi
ROLE_READER="$(az ad app show --id "$APP_ID" --query "appRoles[?value=='Reader'].id | [0]" -o tsv 2>/dev/null || true)"
[[ -n "$ROLE_READER" ]] || ROLE_READER="$(uuid5_dns "${APP_ID}.role.Reader")"
if [[ "$_ENTRA_STAGE_SKIPPED" -eq 1 ]]; then
  emit_stage_skipped entra_app
elif [[ "$_ENTRA_EXISTED_BEFORE" -eq 1 ]]; then
  emit_stage_repaired entra_app
else
  emit_stage_done entra_app
fi

patch_entra_app() {
  local redirects_json="$1"
  ENTRA_REDIRECTS_JSON="$redirects_json"
  if entra_app_setup_pending; then
    echo "[deploy-console-azure] WARNING: this identity cannot change Entra app ${APP_ID}, so nobody can sign in to Console until an Entra administrator runs the sign-in command printed at the end."
    return 0
  fi
  local entra_patch entra_preauth
  entra_patch="$(mktemp /tmp/.fdai-entra-XXXXXX.json)"
  entra_preauth="$(mktemp /tmp/.fdai-entra-preauth-XXXXXX.json)"
  TEMP_FILES+=("$entra_patch" "$entra_preauth")
  # Step 1: merge & persist identifierUris, oauth2PermissionScopes, appRoles, and redirectUris
  # (preserving any pre-existing enterprise scopes/roles/redirects) before referencing SCOPE_ID
  # in preAuthorizedApplications (Graph rejects both in one PATCH).
  local existing_app_json
  existing_app_json="$(az ad app show --id "$APP_ID" -o json 2>/dev/null || echo '{}')"
  jq -cn --argjson app "$existing_app_json" --arg appId "$APP_ID" --argjson add "${redirects_json:-[]}" --arg sid "$SCOPE_ID" \
    --arg own "$ROLE_OWNER" --arg apr "$ROLE_APPROVER" --arg con "$ROLE_CONTRIB" --arg rdr "$ROLE_READER" \
    "$ENTRA_APP_PATCH_JQ" > "$entra_patch"
  set +e
  patch_err="$(az rest --method PATCH --uri "https://graph.microsoft.com/v1.0/applications/${OBJ_ID}" \
    --headers "Content-Type=application/json" --body "@${entra_patch}" -o none 2>&1)"
  patch_rc=$?
  set -e
  rm -f "$entra_patch"
  if [[ "$patch_rc" -ne 0 ]]; then
    local owner_target="${DEPLOYER_OID:-<CONTRIBUTOR_USER_OBJECT_ID>}"
    echo "ERROR: Entra ID application PATCH failed (appId=${APP_ID}): ${patch_err}" >&2
    cat >&2 <<ENTRA_PATCH_HANDOFF_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
az ad signed-in-user show --query "{user:userPrincipalName,id:id}" -o table
az ad app owner add --id "${APP_ID}" --owner-object-id "${owner_target}" 2>/dev/null || true
az ad sp create --id "${APP_ID}" -o none 2>/dev/null || true
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_PATCH_HANDOFF_EOF
    exit 1
  fi

  # Step 2: merge & pre-authorize Azure CLI first-party client against the persisted access scope.
  # Microsoft Graph can take several seconds to replicate newly added oauth2PermissionScopes
  # from Step 1 before preAuthorizedApplications validation sees SCOPE_ID; retry on transient
  # InvalidValue / replication lag before surfacing an admin handoff.
  jq -cn --argjson app "$existing_app_json" --arg sid "$SCOPE_ID" "$ENTRA_PREAUTH_JQ" > "$entra_preauth"
  preauth_rc=1
  preauth_err=""
  local _pa_attempt
  for _pa_attempt in $(seq 1 8); do
    set +e
    preauth_err="$(az rest --method PATCH --uri "https://graph.microsoft.com/v1.0/applications/${OBJ_ID}" \
      --headers "Content-Type=application/json" --body "@${entra_preauth}" -o none 2>&1)"
    preauth_rc=$?
    set -e
    if [[ "$preauth_rc" -eq 0 ]]; then
      break
    fi
    if [[ "$preauth_err" == *"InvalidValue"* || "$preauth_err" == *"cannot be found"* || "$preauth_err" == *"Request_ResourceNotFound"* ]]; then
      echo "[deploy-console-azure] Waiting for Microsoft Graph scope replication before preAuthorizedApplications PATCH (attempt ${_pa_attempt}/8)..." >&2
      sleep 4
      continue
    fi
    break
  done
  rm -f "$entra_preauth"
  if [[ "$preauth_rc" -ne 0 ]]; then
    local owner_target="${DEPLOYER_OID:-<CONTRIBUTOR_USER_OBJECT_ID>}"
    echo "ERROR: Entra ID application preAuthorizedApplications PATCH failed (appId=${APP_ID}): ${preauth_err}" >&2
    cat >&2 <<ENTRA_PREAUTH_HANDOFF_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
az ad signed-in-user show --query "{user:userPrincipalName,id:id}" -o table
az ad app owner add --id "${APP_ID}" --owner-object-id "${owner_target}" 2>/dev/null || true
az rest --method PATCH --uri "https://graph.microsoft.com/v1.0/applications/${OBJ_ID}" --headers "Content-Type=application/json" --body '{"api":{"preAuthorizedApplications":[{"appId":"04b07795-8ddb-461a-bbee-02f9e1bf7b46","delegatedPermissionIds":["${SCOPE_ID}"]}]}}'
az ad sp create --id "${APP_ID}" -o none 2>/dev/null || true
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_PREAUTH_HANDOFF_EOF
    exit 1
  fi

  local sp_id
  sp_id="$(az ad sp show --id "$APP_ID" --query id -o tsv 2>/dev/null || true)"
  if [[ -z "$sp_id" ]]; then
    set +e
    sp_id="$(az ad sp create --id "$APP_ID" --query id -o tsv 2>&1)"
    sp_rc=$?
    set -e
    if [[ "$sp_rc" -ne 0 ]]; then
      local approle_principal="${DEPLOYER_OID}"
      if [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 && "$EXPLICIT_DEPLOYER_OID" -eq 0 ]]; then
        approle_principal="<HUMAN_OPERATOR_OBJECT_ID>"
      fi
      echo "ERROR: Entra ID Service Principal creation failed (appId=${APP_ID}): ${sp_id}" >&2
      cat >&2 <<ENTRA_SP_HANDOFF_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
az ad signed-in-user show --query "{user:userPrincipalName,id:id}" -o table
SP_ID=\$(az ad sp show --id "${APP_ID}" --query id -o tsv 2>/dev/null || az ad sp create --id "${APP_ID}" --query id -o tsv)
# Assign a human operator (User object ID) to the FDAI Owner appRole:
az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/\${SP_ID}/appRoleAssignedTo" --headers "Content-Type=application/json" --body '{"principalId":"${approle_principal}","resourceId":"'"\${SP_ID}"'","appRoleId":"${ROLE_OWNER}"}'
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_SP_HANDOFF_EOF
      exit 1
    fi
  fi
  ENTRA_SP_OBJECT_ID="${sp_id:-}"
  # ROLE_OWNER allows only User members (not Managed Identities/ServicePrincipals).
  # When deploying via VM Managed Identity without an explicit human FDAI_DEPLOYER_OID,
  # skip assigning the MI itself to the User-only Owner role and log operator guidance.
  if [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 && "$EXPLICIT_DEPLOYER_OID" -eq 0 ]]; then
    ENTRA_OWNER_ROLE_ASSIGNED=0
    echo "[deploy-console-azure] NOTE: Deployed via Managed Identity (${ACTIVE_AZ_USER}); skipping User-only Owner appRole assignment for MI principal. Assign human operators to the 'Owner' App Role on Enterprise Application '${ENTRA_APP_NAME}' (appId=${APP_ID}, spId=${sp_id:-unknown}), or pass --console-owner <USER_OBJECT_ID>."
    return 0
  fi
  local attempt assigned
  for attempt in $(seq 1 8); do
    assigned="$(az rest --method GET --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" \
      --query "value[?principalId=='${DEPLOYER_OID}' && appRoleId=='${ROLE_OWNER}'].id | [0]" -o tsv 2>/dev/null || true)"
    if [[ -n "$assigned" ]]; then
      ENTRA_OWNER_ROLE_ASSIGNED=1
      echo "[deploy-console-azure] Entra Owner appRole assignment verified (app=${ENTRA_APP_NAME}, appId=${APP_ID})"
      return 0
    fi
    set +e
    role_err="$(az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" \
      --headers "Content-Type=application/json" \
      --body "{\"principalId\":\"${DEPLOYER_OID}\",\"resourceId\":\"${sp_id}\",\"appRoleId\":\"${ROLE_OWNER}\"}" \
      -o none 2>&1)"
    role_rc=$?
    set -e
    if [[ "$role_rc" -ne 0 ]] && echo "$role_err" | grep -qiE "Authorization_RequestDenied|Insufficient privileges|Forbidden"; then
      echo "ERROR: Entra Owner appRole assignment denied for deployer=${DEPLOYER_OID} on app=${APP_ID}: ${role_err}" >&2
      cat >&2 <<ENTRA_APPROLE_HANDOFF_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
az ad signed-in-user show --query "{user:userPrincipalName,id:id}" -o table
az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" --headers "Content-Type=application/json" --body '{"principalId":"${DEPLOYER_OID}","resourceId":"${sp_id}","appRoleId":"${ROLE_OWNER}"}'
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_APPROLE_HANDOFF_EOF
      exit 1
    fi
    sleep 3
  done
  assigned="$(az rest --method GET --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" \
    --query "value[?principalId=='${DEPLOYER_OID}' && appRoleId=='${ROLE_OWNER}'].id | [0]" -o tsv 2>/dev/null || true)"
  if [[ -z "$assigned" ]]; then
    echo "ERROR: Entra Owner appRole assignment failed readback verification for deployer=${DEPLOYER_OID} on app=${APP_ID}" >&2
    cat >&2 <<ENTRA_APPROLE_FALLBACK_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
az ad signed-in-user show --query "{user:userPrincipalName,id:id}" -o table
az rest --method POST --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" --headers "Content-Type=application/json" --body '{"principalId":"${DEPLOYER_OID}","resourceId":"${sp_id}","appRoleId":"${ROLE_OWNER}"}'
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_APPROLE_FALLBACK_EOF
    exit 1
  fi
  ENTRA_OWNER_ROLE_ASSIGNED=1
  echo "[deploy-console-azure] Entra Owner appRole assignment verified (app=${ENTRA_APP_NAME}, appId=${APP_ID})"
}

# ==============================================================================
# PATH A: Azure Container Apps (ACA) same-region deployment
# ==============================================================================
if [[ "$RUNTIME" == "aca" ]]; then
  LLM_ENV_ARGS=()
  CORE_LLM_ENV_ARGS=()
  if [[ -n "$OAI_ENDPOINT" && -n "$OAI_DEPLOYMENT" ]]; then
    echo "[deploy-console-azure] Keyless Azure OpenAI bound: endpoint=${OAI_ENDPOINT} deployment=${OAI_DEPLOYMENT}"
    LLM_ENV_ARGS+=(
      "AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}"
      "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}"
      "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}"
      "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}"
      "LLM_MODE=azure"
      "FDAI_NARRATOR_AUTO_SELECT=0"
    )
    CORE_LLM_ENV_ARGS+=(
      "AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}"
      "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}"
      "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}"
      "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}"
      "LLM_MODE=azure"
      "FDAI_NARRATOR_AUTO_SELECT=0"
    )
  fi

  USE_PERSISTENT_PG=0
  if [[ "$DATABASE_MODE" == "self-hosted" && "$EPHEMERAL_DB" == "0" ]]; then
    USE_PERSISTENT_PG=1
  fi

  SUBNET_ACA_ID=""
  NEED_ACA_NFS=0
  if [[ "$USE_PERSISTENT_PG" == "1" && "$STORAGE_TYPE" == "NfsAzureFile" ]]; then
    NEED_ACA_NFS=1
  fi
  NEED_ACA_VNET=0
  if [[ "$NETWORK_MODE" != "public" || "$NEED_ACA_NFS" == "1" || -n "$VNET_NAME_OVERRIDE" || "$VNET_CIDR_EXPLICIT" == "1" ]]; then
    NEED_ACA_VNET=1
  fi
  _ACA_INFRA_SKIPPED=0
  _ACA_INFRA_EXISTED_BEFORE=0
  STAGE_DRIFT_REASON=""
  _ENV_INFO_JSON=""
  if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
    _ENV_INFO_JSON="$(az containerapp env show -g "$RG" -n "$ENV_NAME" -o json 2>/dev/null || true)"
  fi
  if [[ -n "$_ENV_INFO_JSON" ]]; then
    _ACA_INFRA_EXISTED_BEFORE=1
    _ENV_PROV="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.properties.provisioningState // empty')"
    _ENV_LOC="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.location // empty')"
    _ENV_INTERNAL="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.properties.vnetConfiguration.internal // false')"
    _ENV_SUBNET_CUR="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.properties.vnetConfiguration.infrastructureSubnetId // empty')"
    if [[ "$_ENV_PROV" == "Failed" ]]; then
      _ENV_APP_CNT="$(az containerapp list -g "$RG" --query "[?properties.managedEnvironmentId && ends_with(properties.managedEnvironmentId, '/managedEnvironments/${ENV_NAME}')] | length(@)" -o tsv 2>/dev/null || echo 1)"
      if [[ "${_ENV_APP_CNT:-1}" == "0" ]]; then
        echo "[deploy-console-azure] Repair: ACA Environment '${ENV_NAME}' is in Failed state with 0 apps; deleting empty broken environment before clean recreate..."
        az containerapp env delete -g "$RG" -n "$ENV_NAME" --yes -o none 2>/dev/null || true
        for _ in $(seq 1 30); do
          az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1 || break
          sleep 5
        done
        _ENV_INFO_JSON=""
        STAGE_DRIFT_REASON="deleted Failed empty ACA environment '${ENV_NAME}'"
      else
        fail_immutable_drift "ACA Environment '${ENV_NAME}'" "is in Failed provisioningState with ${_ENV_APP_CNT} app(s); refusing automatic deletion — inspect/clean manually"
      fi
    else
      if [[ -n "$_ENV_LOC" && "$(normalize_azure_region "$_ENV_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
        fail_immutable_drift "ACA Environment '${ENV_NAME}'" "exists in region '${_ENV_LOC}', expected '${REGION}' (cannot move region in place)"
      fi
      if [[ "$NETWORK_INTERNAL" == "1" && "${_ENV_INTERNAL,,}" != "true" ]]; then
        fail_immutable_drift "ACA Environment '${ENV_NAME}'" "is public (internal=false) and cannot be converted to --network-mode ${NETWORK_MODE} in place; use a new environment name or resource group"
      fi
      if [[ "$NETWORK_INTERNAL" != "1" && "${_ENV_INTERNAL,,}" == "true" ]]; then
        fail_immutable_drift "ACA Environment '${ENV_NAME}'" "is internal-only (internal=true) and cannot be converted to --network-mode ${NETWORK_MODE} in place; use a new environment name or resource group"
      fi
      if [[ "$NEED_ACA_VNET" == "1" && -z "$_ENV_SUBNET_CUR" ]]; then
        fail_immutable_drift "ACA Environment '${ENV_NAME}'" "was created without VNet integration and cannot be attached to a VNet in place for ${NETWORK_MODE}/NFS mode; use a new environment name or resource group"
      fi
    fi
  fi
  if [[ "$_RG_FRESHLY_CREATED" -eq 0 && ( "$NEED_ACA_NFS" == "1" || ( "$DATABASE_MODE" == "self-hosted" && "$USE_PERSISTENT_PG" == "1" ) ) ]]; then
    _SA_CHECK_NAME="${STORAGE_ACCOUNT:-stfdaipg${SUB_HASH}}"
    _SA_INFO_JSON="$(az storage account show -g "$RG" -n "$_SA_CHECK_NAME" -o json 2>/dev/null || true)"
    if [[ -n "$_SA_INFO_JSON" ]]; then
      _SA_PROV="$(printf '%s' "$_SA_INFO_JSON" | jq -r '.provisioningState // empty')"
      _SA_LOC="$(printf '%s' "$_SA_INFO_JSON" | jq -r '.location // empty')"
      _SA_KIND="$(printf '%s' "$_SA_INFO_JSON" | jq -r '.kind // empty')"
      if [[ "$_SA_PROV" == "Failed" ]]; then
        fail_immutable_drift "Storage Account '${_SA_CHECK_NAME}'" "is in Failed provisioningState; refusing automatic deletion to protect persistent DB storage"
      fi
      if [[ -n "$_SA_LOC" && "$(normalize_azure_region "$_SA_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
        fail_immutable_drift "Storage Account '${_SA_CHECK_NAME}'" "exists in region '${_SA_LOC}', expected '${REGION}'"
      fi
      if [[ "$NEED_ACA_NFS" == "1" && "$_SA_KIND" != "FileStorage" ]]; then
        if [[ "$_SA_KIND" == "StorageV2" ]]; then
          echo "[deploy-console-azure] Reusing existing StorageV2 account '${_SA_CHECK_NAME}' (likely from prior HTTPS-only policy fallback); switching STORAGE_TYPE to AzureFile." >&2
          STORAGE_TYPE="AzureFile"
          NEED_ACA_NFS=0
        else
          fail_immutable_drift "Storage Account '${_SA_CHECK_NAME}'" "has kind '${_SA_KIND}', expected 'FileStorage' for NFSv4.1; cannot change kind in place"
        fi
      fi
    fi
  fi

  if [[ -n "$_ENV_INFO_JSON" ]] && can_auto_skip_stage; then
    _ACA_INFRA_OK=1
    if [[ "$_ENV_PROV" != "Succeeded" ]]; then
      _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="ACA environment '${ENV_NAME}' provisioningState='${_ENV_PROV:-unknown}'"
    fi
    VNET_NAME="$RESOLVED_VNET_NAME"
    ENV_ID="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.id // empty')"
    ENV_DEFAULT_DOMAIN="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.properties.defaultDomain // empty')"
    ENV_STATIC_IP="$(printf '%s' "$_ENV_INFO_JSON" | jq -r '.properties.staticIp // empty')"
    if [[ "$_ACA_INFRA_OK" -eq 1 && "$NEED_ACA_VNET" == "1" ]]; then
      if [[ -n "$_ENV_SUBNET_CUR" && "${_ENV_SUBNET_CUR,,}" == *"/virtualnetworks/${VNET_NAME,,}/subnets/"* ]]; then
        SUBNET_ACA="${_ENV_SUBNET_CUR##*/}"
      fi
      if ! az network vnet show -g "$RG" -n "$VNET_NAME" >/dev/null 2>&1; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="VNet '${VNET_NAME}' missing"
      elif ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" --query "delegations[?serviceName=='Microsoft.App/environments'].name | [0]" -o tsv 2>/dev/null | grep -q '.'; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="ACA subnet '${SUBNET_ACA}' missing Microsoft.App/environments delegation"
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 && ( "$NEED_ACA_NFS" == "1" || "$NETWORK_MODE" != "public" ) ]]; then
      if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
        _found_pe_snet="$(az network vnet subnet list -g "$RG" --vnet-name "$VNET_NAME" --query "[?name!='${SUBNET_ACA}' && length(delegations || \`[]\`)==\`0\`].name | [0]" -o tsv 2>/dev/null || true)"
        if [[ -n "$_found_pe_snet" ]]; then
          SUBNET_PE="$_found_pe_snet"
        else
          _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="Private Endpoint subnet '${SUBNET_PE}' missing in '${VNET_NAME}'"
        fi
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 && "$NETWORK_MODE" != "public" && "$DATABASE_MODE" == "managed" && -n "$PRIVATE_PG_ID" ]]; then
      if ! verify_private_endpoint_and_dns "privatelink.${PG_DNS_SUFFIX}" "postgresqlServer" "$PRIVATE_PG_ID" "$PE_PG_NAME" "$VNET_NAME"; then
        _ACA_INFRA_OK=0
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 && "$NETWORK_MODE" != "public" ]]; then
      if ! verify_private_endpoint_and_dns "$(fdai_kv_private_dns_zone)" "vault" "$FDAI_KV_ID" "$PE_KV_NAME" "$VNET_NAME"; then
        _ACA_INFRA_OK=0
      elif openai_endpoint_needed && ! verify_private_endpoint_and_dns "$(openai_private_dns_zone)" "account" "$OAI_ID" "$PE_AI_NAME" "$VNET_NAME"; then
        _ACA_INFRA_OK=0
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 && "$NETWORK_INTERNAL" == "1" && -n "$ENV_DEFAULT_DOMAIN" && -n "$ENV_STATIC_IP" ]]; then
      _aca_dns_rg="$RG"
      [[ "$PRIVATE_DNS_MODE" == "existing" ]] && _aca_dns_rg="$PRIVATE_DNS_RG"
      _aca_vnet_id="$(az network vnet show -g "$RG" -n "$VNET_NAME" --query id -o tsv 2>/dev/null || true)"
      if ! az network private-dns zone show -g "$_aca_dns_rg" -n "$ENV_DEFAULT_DOMAIN" >/dev/null 2>&1; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="ACA internal Private DNS zone '${ENV_DEFAULT_DOMAIN}' missing"
      elif ! az network private-dns link vnet list -g "$_aca_dns_rg" -z "$ENV_DEFAULT_DOMAIN" --query "[].virtualNetwork.id" -o tsv 2>/dev/null | grep -Fxiq "$_aca_vnet_id"; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="ACA internal Private DNS VNet link missing"
      elif ! az network private-dns record-set a show -g "$_aca_dns_rg" -z "$ENV_DEFAULT_DOMAIN" -n "*" --query 'aRecords[].ipv4Address' -o tsv 2>/dev/null | grep -Fxq "$ENV_STATIC_IP"; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="ACA internal Private DNS wildcard A record does not match ${ENV_STATIC_IP}"
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 && "$DATABASE_MODE" == "self-hosted" && "$USE_PERSISTENT_PG" == "1" ]]; then
      _SA_V_NAME="${STORAGE_ACCOUNT:-stfdaipg${SUB_HASH}}"
      _SHARE_V_NAME="${STORAGE_SHARE:-fdai-pgdata}"
      _SA_V_ID="$(az storage account show -g "$RG" -n "$_SA_V_NAME" --query id -o tsv 2>/dev/null || true)"
      if [[ -z "$_SA_V_ID" ]]; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="Storage Account '${_SA_V_NAME}' missing"
      elif ! az storage share-rm show -g "$RG" --storage-account "$_SA_V_NAME" -n "$_SHARE_V_NAME" >/dev/null 2>&1; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="Azure Files share '${_SHARE_V_NAME}' missing"
      elif ! az containerapp env storage show -g "$RG" -n "$ENV_NAME" --storage-name pgdata >/dev/null 2>&1; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="ACA environment storage mount 'pgdata' missing"
      elif [[ "$NEED_ACA_NFS" == "1" || "$NETWORK_MODE" != "public" ]]; then
        if ! verify_private_endpoint_and_dns "privatelink.file.core.windows.net" "file" "$_SA_V_ID" "$PE_FILE_NAME" "$VNET_NAME"; then
          _ACA_INFRA_OK=0
        fi
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 && "$DATABASE_MODE" == "self-hosted" ]]; then
      _PG_APP_PROV="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
      _PG_APP_READY="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
      _PG_APP_LATEST="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query properties.latestRevisionName -o tsv 2>/dev/null || true)"
      EXISTING_PG_PW="$(az containerapp secret show -g "$RG" -n "$CA_POSTGRES_NAME" --secret-name pg-password --query value -o tsv 2>/dev/null || true)"
      if [[ "$_PG_APP_PROV" != "Succeeded" || -z "$_PG_APP_READY" || "$_PG_APP_READY" != "$_PG_APP_LATEST" || -z "$EXISTING_PG_PW" ]]; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="self-hosted Postgres '${CA_POSTGRES_NAME}' not ready or pg-password secret missing (state=${_PG_APP_PROV:-missing}, ready=${_PG_APP_READY:-none}, latest=${_PG_APP_LATEST:-none})"
      elif ! fdai_kv_app_uses_refs "$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" -o json 2>/dev/null || true)" pg-password pg-server-tls; then
        _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="self-hosted Postgres '${CA_POSTGRES_NAME}' does not read its password and TLS certificate from Key Vault"
      else
        PG_TLS_PEM="$(az containerapp secret show -g "$RG" -n "$CA_POSTGRES_NAME" --secret-name pg-server-tls -o json 2>/dev/null | jq -r '.value // empty' || true)"
        if [[ -n "$PG_TLS_PEM" ]] && fdai_pg_tls_usable "$PG_TLS_PEM" "$CA_POSTGRES_NAME"; then
          PG_CA_PEM="$(fdai_pg_tls_ca "$PG_TLS_PEM")"
        else
          _ACA_INFRA_OK=0; STAGE_DRIFT_REASON="TLS certificate of the self-hosted Postgres '${CA_POSTGRES_NAME}' missing or about to expire"
        fi
        unset PG_TLS_PEM
      fi
    fi
    if [[ "$_ACA_INFRA_OK" -eq 1 ]]; then
      OPERATOR_INTERNAL_TLS_URL="http://${CA_OPERATOR_NAME}"
      if [[ -n "$ENV_DEFAULT_DOMAIN" ]]; then
        OPERATOR_INTERNAL_TLS_URL="https://${CA_OPERATOR_NAME}.internal.${ENV_DEFAULT_DOMAIN}"
      fi
      if [[ -n "${APPI_NAME:-}" ]]; then
        APPI_CONN_STR="$(az monitor app-insights component show -g "$RG" --app "$APPI_NAME" --query connectionString -o tsv 2>/dev/null || true)"
      fi
      if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
        PG_PW="$EXISTING_PG_PW"
        unset EXISTING_PG_PW
        FDAI_DB_DSN="$(fdai_pg_tls_dsn "$PG_USER" "$PG_PW" "$CA_POSTGRES_NAME" "$PG_DB")"
        _DB_PREEXISTED=1
      fi
      _ACA_INFRA_SKIPPED=1
      echo "[deploy-console-azure] Skipping stage runtime_infra (verified: ACA environment '${ENV_NAME}', VNet/PE/DNS, storage, and DB runtime healthy)."
      emit_stage_skipped runtime_infra
    fi
  fi
  if [[ "$_ACA_INFRA_SKIPPED" -eq 0 ]]; then
  if [[ "$_ACA_INFRA_EXISTED_BEFORE" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
    report_stage_drift runtime_infra
  fi
  emit_stage_start runtime_infra
  if [[ "$NEED_ACA_VNET" == "1" ]]; then
    VNET_NAME="$RESOLVED_VNET_NAME"
    resolve_vnet_cidr "$VNET_NAME"
    echo "[deploy-console-azure] Provisioning ACA VNet (${VNET_NAME} ${VNET_CIDR}; aca=${VNET_ACA_PREFIX})..."
    if [[ -n "$VNET_NAME" ]]; then
      ACA_NSG_ID="$(ensure_subnet_nsg_id "$VNET_NAME" || true)"
      ACA_NSG_ARGS=()
      [[ -n "$ACA_NSG_ID" ]] && ACA_NSG_ARGS=(--nsg "$ACA_NSG_ID")
    fi
    if ! az network vnet show -g "$RG" -n "$VNET_NAME" >/dev/null 2>&1; then
      az_tag_args_for_component "network"
      az network vnet create -g "$RG" -n "$VNET_NAME" -l "$REGION" \
        --address-prefixes "$VNET_CIDR" \
        --subnet-name "$SUBNET_ACA" --subnet-prefixes "$VNET_ACA_PREFIX" \
        "${ACA_NSG_ARGS[@]}" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
    else
      existing_env_subnet_id="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query 'properties.vnetConfiguration.infrastructureSubnetId' -o tsv 2>/dev/null || true)"
      if [[ -n "$existing_env_subnet_id" && "${existing_env_subnet_id,,}" == *"/virtualnetworks/${VNET_NAME,,}/subnets/"* ]]; then
        reused_aca_subnet="${existing_env_subnet_id##*/}"
        if [[ "$reused_aca_subnet" != "$SUBNET_ACA" ]]; then
          echo "[deploy-console-azure] Reusing existing ACA infrastructure subnet '${reused_aca_subnet}' bound to '${ENV_NAME}'."
          SUBNET_ACA="$reused_aca_subnet"
        fi
      fi
      if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" >/dev/null 2>&1; then
        existing_delegated_aca="$(az network vnet subnet list -g "$RG" --vnet-name "$VNET_NAME" --query "[?delegations[?serviceName=='Microsoft.App/environments']].name | [0]" -o tsv 2>/dev/null || true)"
        if [[ -n "$existing_delegated_aca" ]]; then
          echo "[deploy-console-azure] Reusing existing Microsoft.App/environments subnet '${existing_delegated_aca}' in '${VNET_NAME}'."
          SUBNET_ACA="$existing_delegated_aca"
        else
          existing_subnets_prefixes="$(az network vnet subnet list -g "$RG" --vnet-name "$VNET_NAME" --query '[].addressPrefix' -o tsv 2>/dev/null || true)"
          if free_aca_prefix="$(pick_free_subnet_26_in_vnet "$VNET_CIDR" "$existing_subnets_prefixes" "$VNET_ACA_PREFIX")"; then
            VNET_ACA_PREFIX="$free_aca_prefix"
          else
            echo "ERROR: cannot place ACA subnet '${SUBNET_ACA}' inside '${VNET_NAME}' (${VNET_CIDR}) without overlapping existing subnets." >&2
            exit 2
          fi
          az network vnet subnet create -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" \
            --address-prefixes "$VNET_ACA_PREFIX" "${ACA_NSG_ARGS[@]}" -o none
        fi
      fi
    fi
    az network vnet subnet update -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" \
      --delegations Microsoft.App/environments -o none
    SUBNET_ACA_ID="$(az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" --query id -o tsv)"
  fi
  if [[ "$NEED_ACA_NFS" == "1" || "$NETWORK_MODE" != "public" ]]; then
    if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
      existing_pe_subnet="$(az network vnet subnet list -g "$RG" --vnet-name "$VNET_NAME" --query "[?name!='${SUBNET_ACA}' && length(delegations || \`[]\`)==\`0\`].name | [0]" -o tsv 2>/dev/null || true)"
      existing_subnets_prefixes="$(az network vnet subnet list -g "$RG" --vnet-name "$VNET_NAME" --query '[].addressPrefix' -o tsv 2>/dev/null || true)"
      if [[ -n "$existing_pe_subnet" ]] && az network private-endpoint list -g "$RG" --query "[?contains(subnet.id, '/subnets/${existing_pe_subnet}')].name | [0]" -o tsv 2>/dev/null | grep -q '.'; then
        echo "[deploy-console-azure] Reusing existing Private Endpoint subnet '${existing_pe_subnet}' in '${VNET_NAME}'."
        SUBNET_PE="$existing_pe_subnet"
        az network vnet subnet update -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" \
          --private-endpoint-network-policies Disabled -o none 2>/dev/null || true
      elif free_pe_prefix="$(pick_free_subnet_26_in_vnet "$VNET_CIDR" "$existing_subnets_prefixes" "$VNET_PE_PREFIX")"; then
        VNET_PE_PREFIX="$free_pe_prefix"
        az network vnet subnet create -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" \
          --address-prefixes "$VNET_PE_PREFIX" --private-endpoint-network-policies Disabled "${ACA_NSG_ARGS[@]}" -o none
      elif [[ -n "$existing_pe_subnet" ]]; then
        echo "[deploy-console-azure] Reusing existing non-delegated subnet '${existing_pe_subnet}' in '${VNET_NAME}' for Private Endpoints."
        SUBNET_PE="$existing_pe_subnet"
        az network vnet subnet update -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" \
          --private-endpoint-network-policies Disabled -o none 2>/dev/null || true
      else
        echo "ERROR: cannot place '${SUBNET_PE}' inside '${VNET_NAME}' (${VNET_CIDR}) without overlapping existing subnets." >&2
        exit 2
      fi
    fi
  fi
  # Creates the database file share and its private endpoint. When Azure Policy refuses NFS, it sets
  # STORAGE_TYPE and _NFS_POLICY_FALLBACK for the caller.
  provision_database_share() {
    echo "[deploy-console-azure] Provisioning Private Endpoint + Azure Files NFSv4.1 (${STORAGE_ACCOUNT}/${STORAGE_SHARE}) in ${VNET_NAME} (pe=${VNET_PE_PREFIX})..."
    _NFS_POLICY_FALLBACK=0
    if ! az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" >/dev/null 2>&1; then
      az_tag_args_for_component "state-store"
      NFS_SA_POLICY_ARGS=(--allow-shared-key-access false)
      if [[ "$NETWORK_MODE" != "public" ]]; then
        NFS_SA_POLICY_ARGS+=(--public-network-access Disabled --default-action Deny)
      fi
      _nfs_sa_err=""
      set +e
      _nfs_sa_err="$(az storage account create -g "$RG" -n "$STORAGE_ACCOUNT" -l "$REGION" \
        --sku Premium_LRS --kind FileStorage --min-tls-version TLS1_2 \
        --https-only false --allow-blob-public-access false "${NFS_SA_POLICY_ARGS[@]}" "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none 2>&1)"
      _nfs_sa_rc=$?
      set -e
      if [[ "$_nfs_sa_rc" -ne 0 ]]; then
        if echo "$_nfs_sa_err" | grep -qiE "supportsHttpsTrafficOnly|secure transfer|https|RequestDisallowedByPolicy|DisallowedByPolicy" \
          && ! echo "$_nfs_sa_err" | grep -qiE "tag|태그|location|region"; then
          echo "[deploy-console-azure] NOTE: FileStorage NFSv4.1 (--https-only false) was blocked by Azure Policy (${_nfs_sa_err%%$'\n'*}); automatically switching to --storage-type AzureFile (SMB over TLS, --https-only true, allowSharedKeyAccess=false, UAMI SMB OAuth)." >&2
          STORAGE_TYPE="AzureFile"
          NEED_ACA_NFS=0
          _NFS_POLICY_FALLBACK=1
        else
          echo "ERROR: Storage Account '${STORAGE_ACCOUNT}' creation failed: ${_nfs_sa_err}" >&2
          exit 1
        fi
      fi
    fi
    if [[ "$_NFS_POLICY_FALLBACK" -eq 0 ]]; then
      if ! az storage share-rm show -g "$RG" --storage-account "$STORAGE_ACCOUNT" -n "$STORAGE_SHARE" >/dev/null 2>&1; then
        az storage share-rm create -g "$RG" --storage-account "$STORAGE_ACCOUNT" -n "$STORAGE_SHARE" \
          --quota 100 --enabled-protocols NFS --root-squash NoRootSquash -o none
      fi
      SA_ID="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query id -o tsv)"
      ensure_private_endpoint_and_dns \
        "privatelink.file.core.windows.net" "file" "$SA_ID" \
        "$PE_FILE_NAME" "$PE_FILE_PSC_NAME" "$PRIVATE_DNS_LINK_NAME" "$VNET_NAME" "$SUBNET_PE"
      if [[ "$NETWORK_MODE" != "public" ]]; then
        az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --public-network-access Disabled --default-action Deny -o none 2>/dev/null || true
      fi
    fi
  }
  # A step cannot hand the policy fallback back, so it fails and the run in order chooses the other storage.
  database_share_step() {
    provision_database_share
    [[ "$_NFS_POLICY_FALLBACK" -eq 0 ]]
  }
  # ensure_app_insights <workspace id> : optional; a failure only prints a warning.
  ensure_app_insights() {
    if az monitor app-insights component show -g "$RG" --app "$APPI_NAME" >/dev/null 2>&1; then return 0; fi
    local out rc=0
    az_tag_args_for_component "observability"
    out="$(az monitor app-insights component create -g "$RG" --app "$APPI_NAME" -l "$REGION" \
      --workspace "$1" \
      "${AZ_COMP_TAG_CLI_ARGS[@]}" --query id -o tsv 2>&1)" || rc=$?
    [[ "$rc" -eq 0 ]] || echo "[deploy-console-azure] WARN: Application Insights '${APPI_NAME}' creation skipped (${out%%$'\n'*})." >&2
  }
  load_aca_environment() {
    ENV_ID="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query id -o tsv)"
    ENV_DEFAULT_DOMAIN="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.defaultDomain -o tsv 2>/dev/null || true)"
    if [[ "$NETWORK_INTERNAL" == "1" && -n "$ENV_DEFAULT_DOMAIN" ]]; then
      ENV_STATIC_IP="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.staticIp -o tsv 2>/dev/null || true)"
    fi
  }
  # Creates the Log Analytics workspace, the Container Apps environment and its private DNS zone.
  provision_aca_environment() {
    _appi_pid=""
    if ! az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1; then
      LAW_ARGS=()
      if [[ -n "${LAW_NAME:-}" ]]; then
        if ! az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" >/dev/null 2>&1; then
          echo "[deploy-console-azure] Creating Log Analytics Workspace ${LAW_NAME} in ${RG} (${REGION}, retention=${LAW_RETENTION_DAYS}d, quota=${LAW_DAILY_QUOTA_GB}GB/day)..."
          az_tag_args_for_component "observability"
          LAW_NET_ARGS=()
          if [[ "${PRIVATE_LAW_ACCESS:-0}" == "1" ]]; then
            LAW_NET_ARGS=(--ingestion-access Disabled --query-access Disabled)
          fi
          az monitor log-analytics workspace create -g "$RG" -n "$LAW_NAME" -l "$REGION" \
            --retention-time "$LAW_RETENTION_DAYS" --quota "$LAW_DAILY_QUOTA_GB" \
            "${LAW_NET_ARGS[@]}" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
        fi
        LAW_ID="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query id -o tsv)"
        LAW_CUSTOMER_ID="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query customerId -o tsv)"
        LAW_SHARED_KEY=""
        _law_key_err="$(mktemp)"
        _law_key_rc=0
        # stdout only: stderr (warnings/errors) must never be mistaken for the key.
        LAW_SHARED_KEY="$(az_retry monitor log-analytics workspace get-shared-keys -g "$RG" -n "$LAW_NAME" --query primarySharedKey -o tsv 2>"$_law_key_err")" || _law_key_rc=$?
        _law_key_msg="$(head -n 1 "$_law_key_err" 2>/dev/null || true)"
        rm -f "$_law_key_err"
        if [[ "$_law_key_rc" -eq 0 && -n "$LAW_SHARED_KEY" && "$LAW_SHARED_KEY" =~ ^[A-Za-z0-9+/=]{20,}$ ]]; then
          LAW_ARGS=(--logs-workspace-id "$LAW_CUSTOMER_ID" --logs-workspace-key "$LAW_SHARED_KEY")
        else
          echo "[deploy-console-azure] WARN: Log Analytics shared key retrieval failed (rc=${_law_key_rc}; likely disableLocalAuth=true policy: ${_law_key_msg:-empty key}); creating ACA environment with --logs-destination none." >&2
          LAW_SHARED_KEY=""
          LAW_ARGS=(--logs-destination none)
        fi
        # The environment does not need Application Insights, so both are created at the same time.
        if [[ -n "${APPI_NAME:-}" ]]; then
          ensure_app_insights "$LAW_ID" &
          _appi_pid=$!
        fi
      fi
      az_tag_args_for_component "aca-env"
      if [[ -n "$SUBNET_ACA_ID" ]]; then
        ACA_INTERNAL_ARGS=()
        if [[ "$NETWORK_INTERNAL" == "1" ]]; then
          ACA_INTERNAL_ARGS=(--internal-only true)
        fi
        az containerapp env create -g "$RG" -n "$ENV_NAME" -l "$REGION" \
          "${LAW_ARGS[@]}" \
          "${ACA_INTERNAL_ARGS[@]}" \
          --enable-workload-profiles --infrastructure-subnet-resource-id "$SUBNET_ACA_ID" "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
      else
        az containerapp env create -g "$RG" -n "$ENV_NAME" -l "$REGION" \
          "${LAW_ARGS[@]}" "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
      fi
      unset LAW_SHARED_KEY LAW_ARGS
      [[ -z "$_appi_pid" ]] || wait "$_appi_pid" || true
    elif [[ "$NETWORK_INTERNAL" == "1" ]]; then
      EXISTING_ENV_INTERNAL="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query 'properties.vnetConfiguration.internal' -o tsv 2>/dev/null || echo false)"
      if [[ "${EXISTING_ENV_INTERNAL,,}" != "true" ]]; then
        echo "ERROR: existing ACA environment '${ENV_NAME}' is public (internal=false) and cannot be converted to --network-mode ${NETWORK_MODE} in place. Use a new environment name or resource group." >&2
        exit 2
      fi
    fi
    # An earlier run that was stopped can leave an environment that Azure still creates.
    local _env_state
    for _ in $(seq 1 60); do
      _env_state="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
      case "$_env_state" in Succeeded | Failed | Canceled | "") break ;; esac
      sleep 10
    done
    load_aca_environment
    if [[ "$NETWORK_INTERNAL" == "1" && -n "$ENV_DEFAULT_DOMAIN" ]]; then
      if [[ -n "$ENV_STATIC_IP" ]]; then
        ACA_DNS_RG="$RG"
        [[ "$PRIVATE_DNS_MODE" == "existing" ]] && ACA_DNS_RG="$PRIVATE_DNS_RG"
        ACA_VNET_ID="$(az network vnet show -g "$RG" -n "$VNET_NAME" --query id -o tsv)"
        ACA_DNS_LINK_NAME="link-${VNET_NAME}-aca"
        if ! az network private-dns zone show -g "$ACA_DNS_RG" -n "$ENV_DEFAULT_DOMAIN" >/dev/null 2>&1; then
          az_tag_args_for_component "private-dns"
          if ! az network private-dns zone create -g "$ACA_DNS_RG" -n "$ENV_DEFAULT_DOMAIN" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none 2>/dev/null; then
            _aca_dns_tags_frag="$(format_az_tags_cli_fragment)"
            {
              echo "ERROR: failed to create ACA internal Private DNS Zone '${ENV_DEFAULT_DOMAIN}' in resource group '${ACA_DNS_RG}'."
              echo "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---"
              echo "# Run as Private DNS Zone Contributor on resource group '${ACA_DNS_RG}', then click Verify & Resume in /setup:"
              echo "az network private-dns zone create -g \"${ACA_DNS_RG}\" -n \"${ENV_DEFAULT_DOMAIN}\"${_aca_dns_tags_frag}"
              echo "az network private-dns link vnet create -g \"${ACA_DNS_RG}\" -z \"${ENV_DEFAULT_DOMAIN}\" -n \"${ACA_DNS_LINK_NAME}\" --virtual-network \"${ACA_VNET_ID}\" --registration-enabled false${_aca_dns_tags_frag}"
              echo "az network private-dns record-set a add-record -g \"${ACA_DNS_RG}\" -z \"${ENV_DEFAULT_DOMAIN}\" -n \"*\" -a \"${ENV_STATIC_IP}\""
              echo "az network private-dns record-set a add-record -g \"${ACA_DNS_RG}\" -z \"${ENV_DEFAULT_DOMAIN}\" -n \"@\" -a \"${ENV_STATIC_IP}\""
              echo "--- FDAI_PRIVILEGED_HANDOFF_END (azure_dns_admin) ---"
            } >&2
            exit 1
          fi
        fi
        if [[ "$PRIVATE_DNS_MODE" == "existing" && "${SKIP_DNS_VNET_LINK:-0}" == "1" ]]; then
          echo "[deploy-console-azure] Skipping ACA internal Private DNS VNet link (--skip-dns-vnet-link enabled)."
        else
          ACA_EXISTING_LINK="$(az network private-dns link vnet list -g "$ACA_DNS_RG" -z "$ENV_DEFAULT_DOMAIN" --query "[].virtualNetwork.id" -o tsv 2>/dev/null | grep -Fxi "$ACA_VNET_ID" | head -n 1 || true)"
          if [[ -z "$ACA_EXISTING_LINK" ]]; then
            if az network private-dns link vnet show -g "$ACA_DNS_RG" -z "$ENV_DEFAULT_DOMAIN" -n "$ACA_DNS_LINK_NAME" >/dev/null 2>&1; then
              ACA_DNS_LINK_NAME="${ACA_DNS_LINK_NAME:0:71}-${SUB_HASH}"
            fi
            az_tag_args_for_component "private-dns"
            az network private-dns link vnet create -g "$ACA_DNS_RG" -z "$ENV_DEFAULT_DOMAIN" \
              -n "$ACA_DNS_LINK_NAME" --virtual-network "$ACA_VNET_ID" --registration-enabled false "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
          fi
        fi
        for _rec_name in "*" "@"; do
          _existing_ips="$(az network private-dns record-set a show -g "$ACA_DNS_RG" -z "$ENV_DEFAULT_DOMAIN" -n "$_rec_name" --query 'aRecords[].ipv4Address' -o tsv 2>/dev/null || true)"
          _has_target_ip=0
          while IFS= read -r _old_ip; do
            [[ -z "$_old_ip" ]] && continue
            if [[ "$_old_ip" == "$ENV_STATIC_IP" ]]; then
              _has_target_ip=1
            else
              az network private-dns record-set a remove-record -g "$ACA_DNS_RG" -z "$ENV_DEFAULT_DOMAIN" -n "$_rec_name" -a "$_old_ip" --keep-empty-record-set -o none
            fi
          done <<<"$_existing_ips"
          if [[ "$_has_target_ip" -eq 0 ]]; then
            az network private-dns record-set a add-record -g "$ACA_DNS_RG" -z "$ENV_DEFAULT_DOMAIN" -n "$_rec_name" -a "$ENV_STATIC_IP" -o none
          fi
        done
        [[ "$PRIVATE_DNS_MODE" == "existing" ]] || fdai_net_link_zone_to_hub "$ACA_DNS_RG" "$ENV_DEFAULT_DOMAIN"
        echo "[deploy-console-azure] Bound ACA internal Private DNS (${ENV_DEFAULT_DOMAIN} -> ${ENV_STATIC_IP} in RG ${ACA_DNS_RG})."
      fi
    fi
  }

  # Everything below needs only the subnets, so it is created at the same time.
  STORAGE_SHARE="${STORAGE_SHARE:-fdai-pgdata}"
  _NFS_POLICY_FALLBACK=0
  if [[ "$NETWORK_MODE" != "public" ]]; then
    _registry_step=""
    if [[ "$PREBUILT_MIGRATOR_AVAILABLE" == "1" ]] && [[ "$DATABASE_MODE" == "managed" || "$PREBUILT_PGVECTOR_AVAILABLE" == "1" ]]; then
      _registry_step="with-registry"
    fi
    start_private_endpoint_steps "$VNET_NAME" "$SUBNET_PE" "$_registry_step"
  fi
  if [[ "$NEED_ACA_NFS" == "1" ]]; then fdai_step_start database-storage database_share_step; fi
  fdai_step_start container-environment provision_aca_environment
  fdai_step_wait
  if [[ "$NETWORK_MODE" != "public" ]]; then finish_private_endpoint_steps "$VNET_NAME" "$SUBNET_PE"; fi
  if [[ "$NEED_ACA_NFS" == "1" ]] && ! fdai_step_ok database-storage; then provision_database_share; fi
  if fdai_step_ok container-environment; then load_aca_environment; else provision_aca_environment; fi
  if [[ -z "${APPI_CONN_STR:-}" && -n "${APPI_NAME:-}" ]]; then
    APPI_CONN_STR="$(az monitor app-insights component show -g "$RG" --app "$APPI_NAME" --query connectionString -o tsv 2>/dev/null || true)"
  fi
  OPERATOR_INTERNAL_TLS_URL="http://${CA_OPERATOR_NAME}"
  if [[ -n "$ENV_DEFAULT_DOMAIN" ]]; then
    OPERATOR_INTERNAL_TLS_URL="https://${CA_OPERATOR_NAME}.internal.${ENV_DEFAULT_DOMAIN}"
  fi

  if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
    _pgpw_rc=0
    EXISTING_PG_PW="$(az_read containerapp secret show -g "$RG" -n "$CA_POSTGRES_NAME" --secret-name pg-password --query value -o tsv)" || _pgpw_rc=$?
    if [[ "$_pgpw_rc" -eq 1 ]]; then
      echo "ERROR: could not read the '${CA_POSTGRES_NAME}' pg-password secret (read failure is not 'absent'; refusing to generate a new password that would not match the existing data volume)." >&2
      exit 1
    fi
    [[ "$_pgpw_rc" -eq 3 ]] && EXISTING_PG_PW=""
    if [[ -z "$EXISTING_PG_PW" ]]; then
      read_retained_dsn_or_abort _RETAINED_SELF_DSN
      if [[ -n "$_RETAINED_SELF_DSN" && "$_RETAINED_SELF_DSN" == *"@${CA_POSTGRES_NAME}:"* ]]; then
        _dsn_creds="${_RETAINED_SELF_DSN#*://}"
        _dsn_creds="${_dsn_creds%%@*}"
        if [[ "$_dsn_creds" == *:* ]]; then
          EXISTING_PG_PW="${_dsn_creds#*:}"
        fi
        unset _dsn_creds
      fi
      unset _RETAINED_SELF_DSN
    fi
    # A new vault version restarts the database, so write only a value that the app does not read yet.
    _pgpw_in_vault=0
    if [[ "$_pgpw_rc" -eq 0 && -n "$EXISTING_PG_PW" ]] \
      && fdai_kv_app_uses_refs "$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" -o json 2>/dev/null || true)" pg-password; then
      _pgpw_in_vault=1
    fi
    if [[ -n "$EXISTING_PG_PW" ]]; then
      PG_PW="$EXISTING_PG_PW"
      unset EXISTING_PG_PW
      echo "[deploy-console-azure] Reusing existing ${CA_POSTGRES_NAME} password secret for idempotent rerun."
    else
      PG_PW="Fd$(openssl rand -hex 10)9A"
    fi
    if [[ "$_pgpw_in_vault" -eq 0 ]]; then
      printf '%s' "$PG_PW" | fdai_kv_put_secret pg-password
    fi
    _pg_tls_cur=""
    if [[ "$_pgpw_rc" -eq 0 ]]; then
      _pg_app_json="$(az_read containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" -o json)"
      if fdai_kv_app_uses_refs "$_pg_app_json" pg-server-tls; then
        _pg_tls_cur="$(az_read containerapp secret show -g "$RG" -n "$CA_POSTGRES_NAME" --secret-name pg-server-tls -o json | jq -r '.value // empty')"
      fi
      unset _pg_app_json
    fi
    prepare_pg_tls "$_pg_tls_cur" "$CA_POSTGRES_NAME"
    unset _pg_tls_cur
    if [[ "$PG_TLS_NEW" -eq 1 ]]; then
      printf '%s' "$PG_TLS_PEM" | fdai_kv_put_secret pg-server-tls
    fi
    STORAGE_MOUNTED=0
    MOUNT_TYPE=""
    MOUNT_OPTIONS=""
    # Azure reads the secrets of an app through the new network, so the first app already needs the sign-in address.
    fdai_net_probe_finish || exit 1
    echo "[deploy-console-azure] Deploying self-hosted PostgreSQL 16 (pgvector) inside ACA environment ${ENV_NAME}..."
    cleanup_failed_containerapp "$CA_POSTGRES_NAME" || true
    if [[ "$USE_PERSISTENT_PG" == "1" && "$STORAGE_TYPE" == "NfsAzureFile" ]]; then
      az rest --method PUT \
        --url "${ARM_ENDPOINT}${ENV_ID}/storages/pgdata?api-version=2025-01-01" \
        --headers "Content-Type=application/json" \
        --body "$(jq -cn \
          --arg srv "${STORAGE_ACCOUNT}.file.core.windows.net" \
          --arg share "/${STORAGE_ACCOUNT}/${STORAGE_SHARE}" \
          '{properties:{nfsAzureFile:{server:$srv,shareName:$share,accessMode:"ReadWrite"}}}')" \
        -o none
      STORAGE_MOUNTED=1
      MOUNT_TYPE="NfsAzureFile"
    elif [[ "$USE_PERSISTENT_PG" == "1" && "$STORAGE_TYPE" == "AzureFile" ]]; then
      STORAGE_ACCOUNT="${STORAGE_ACCOUNT:-stfdaipg${SUB_HASH}}"
      STORAGE_SHARE="${STORAGE_SHARE:-fdai-pgdata}"
      if ! az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" >/dev/null 2>&1; then
        az_tag_args_for_component "state-store"
        SMB_SA_POLICY_ARGS=(--allow-shared-key-access false)
        if [[ "$NETWORK_MODE" != "public" ]]; then
          SMB_SA_POLICY_ARGS+=(--public-network-access Disabled --default-action Deny)
        fi
        az storage account create -g "$RG" -n "$STORAGE_ACCOUNT" -l "$REGION" \
          --sku Standard_LRS --kind StorageV2 --min-tls-version TLS1_2 \
          --https-only true --allow-blob-public-access false "${SMB_SA_POLICY_ARGS[@]}" "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
      fi
      if ! az storage share-rm show -g "$RG" --storage-account "$STORAGE_ACCOUNT" -n "$STORAGE_SHARE" >/dev/null 2>&1; then
        az storage share-rm create -g "$RG" --storage-account "$STORAGE_ACCOUNT" -n "$STORAGE_SHARE" \
          --quota 32 --enabled-protocols SMB -o none
      fi
      if [[ "$NETWORK_MODE" != "public" ]]; then
        SA_ID="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query id -o tsv)"
        ensure_private_endpoint_and_dns \
          "privatelink.file.core.windows.net" "file" "$SA_ID" \
          "$PE_FILE_NAME" "$PE_FILE_PSC_NAME" "$PRIVATE_DNS_LINK_NAME" "$VNET_NAME" "$SUBNET_PE"
        az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --public-network-access Disabled --default-action Deny -o none 2>/dev/null || true
      fi
      ALLOW_KEYS="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query allowSharedKeyAccess -o tsv 2>/dev/null || echo false)"
      if [[ -z "$ALLOW_KEYS" || "${ALLOW_KEYS,,}" == "false" ]]; then
        SA_ID="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query id -o tsv)"
        az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --enable-smb-oauth true -o none
        az containerapp env identity assign -g "$RG" -n "$ENV_NAME" --user-assigned "$UAMI_CONSOLE_ID" -o none
        ensure_role_assignment_with_readback "$UAMI_CONSOLE_PRINCIPAL" "Storage File Data SMB MI Admin" "$SA_ID" "$UAMI_CONSOLE" "a235d3ee-5935-4cfb-8cc5-a3303ad5995e"
        az containerapp env storage set -g "$RG" -n "$ENV_NAME" \
          --storage-name pgdata --azure-file-account-name "$STORAGE_ACCOUNT" \
          --azure-file-share-name "$STORAGE_SHARE" --azure-file-identity "$UAMI_CONSOLE_ID" \
          --access-mode ReadWrite -o none
      else
        SA_KEY="$(az storage account keys list -g "$RG" -n "$STORAGE_ACCOUNT" --query '[0].value' -o tsv 2>/dev/null || true)"
        az containerapp env storage set -g "$RG" -n "$ENV_NAME" \
          --storage-name pgdata --azure-file-account-name "$STORAGE_ACCOUNT" \
          --azure-file-account-key "$SA_KEY" --azure-file-share-name "$STORAGE_SHARE" \
          --access-mode ReadWrite -o none
        unset SA_KEY
      fi
      STORAGE_MOUNTED=1
      MOUNT_TYPE="AzureFile"
      MOUNT_OPTIONS="uid=999,gid=999,dir_mode=0700,file_mode=0700,nobrl,mfsymlinks,cache=none"
    else
      echo "[deploy-console-azure] NOTE: --ephemeral-db enabled; ${CA_POSTGRES_NAME} uses ephemeral storage (dev/test only)."
    fi

    PG_ACA_IMAGE="$PGVECTOR_PINNED_IMAGE"
    PG_USE_ACR=0
    if [[ "$PREBUILT_PGVECTOR_AVAILABLE" == "1" ]]; then
      PG_ACA_IMAGE="${ACR_LOGIN}/fdai-pgvector:pg16"
      PG_USE_ACR=1
    elif acr_has_tag "fdai-pgvector" "pg16"; then
      PG_ACA_IMAGE="${ACR_LOGIN}/fdai-pgvector:pg16"
      PG_USE_ACR=1
    else
      EXISTING_PG_IMG="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query 'properties.template.containers[0].image' -o tsv 2>/dev/null || true)"
      if [[ "$EXISTING_PG_IMG" == "${ACR_LOGIN}/fdai-pgvector:"* ]]; then
        PG_ACA_IMAGE="$EXISTING_PG_IMG"
        PG_USE_ACR=1
      fi
    fi

    if [[ "$PG_USE_ACR" == "1" && "$NETWORK_MODE" != "public" ]]; then
      if [[ "$PREBUILT_MIGRATOR_AVAILABLE" == "1" ]]; then
        lock_acr_private_endpoint "$VNET_NAME" "$SUBNET_PE"
      else
        echo "[deploy-console-azure] Pre-binding ACR Private Endpoint (${PE_ACR_NAME}) before self-hosted PostgreSQL pull..."
        ensure_private_endpoint_and_dns \
          "privatelink.azurecr.io" "registry" "$ACR_ID" \
          "$PE_ACR_NAME" "$PE_ACR_PSC_NAME" "$DNS_LINK_ACR_NAME" "$VNET_NAME" "$SUBNET_PE"
      fi
    fi

    PG_STARTUP_WRAPPER="$(fdai_pg_tls_server_setup)"'(for _ in $(seq 1 60); do if pg_isready -h 127.0.0.1 -p 5432 -q 2>/dev/null; then esc_u="$(printf "%s" "$POSTGRES_USER" | sed "s/\"/\"\"/g")"; esc_p="$(printf "%s" "$POSTGRES_PASSWORD" | sed "s/'\''/'\'''\''/g")"; if printf "SET log_statement = '\''none'\''; ALTER ROLE \"%s\" WITH PASSWORD '\''%s'\'';\n" "$esc_u" "$esc_p" | psql -U "$POSTGRES_USER" -d postgres -v ON_ERROR_STOP=1 >/dev/null 2>&1; then break; fi; fi; sleep 2; done) & exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file="$pg_tls_file" -c ssl_key_file="$pg_tls_file" -c log_connections=on -c "log_line_prefix=%m [%p] %q%u@%d/%a/%h "'
    PG_PUT_JSON="$(mktemp /tmp/.fdai-aca-pg-put-XXXXXX.json)"
    TEMP_FILES+=("$PG_PUT_JSON")
    jq -n \
      --arg loc "$REGION" \
      --arg envId "$ENV_ID" \
      --arg uamiId "$UAMI_CONSOLE_ID" \
      --arg acr "$ACR_LOGIN" \
      --arg img "$PG_ACA_IMAGE" \
      --arg pgUser "$PG_USER" \
      --arg pgDb "$PG_DB" \
      --argjson pgSecrets "$(fdai_kv_ref_json "$UAMI_CONSOLE_ID" pg-password pg-server-tls)" \
      --arg pgTlsSha "$(fdai_sha256 <<<"$PG_TLS_PEM")" \
      --arg pgCmd "$PG_STARTUP_WRAPPER" \
      --arg useAcr "$PG_USE_ACR" \
      --arg mounted "$STORAGE_MOUNTED" \
      --arg mountType "$MOUNT_TYPE" \
      --arg mountOpts "$MOUNT_OPTIONS" \
      --arg pgAppName "$CA_POSTGRES_NAME" \
      --argjson tags "$(az_tags_json_for_component "postgres")" \
      '({
        location: $loc,
        identity: { type: "UserAssigned", userAssignedIdentities: { ($uamiId): {} } },
        properties: {
          managedEnvironmentId: $envId,
          configuration: {
            activeRevisionsMode: "Single",
            ingress: { external: false, targetPort: 5432, exposedPort: 5432, transport: "tcp" },
            registries: (if $useAcr == "1" then [{ server: $acr, identity: $uamiId }] else [] end),
            secrets: $pgSecrets
          },
          template: {
            scale: { minReplicas: 1, maxReplicas: 1 },
            volumes: (
              if $mounted == "1" then [
                ({ name: "pgdata-vol", storageName: "pgdata", storageType: $mountType }
                 + (if $mountOpts != "" then { mountOptions: $mountOpts } else {} end))
              ] else [] end
            ),
            containers: [{
              name: $pgAppName,
              image: $img,
              resources: { cpu: 1.0, memory: "2Gi" },
              command: ["/bin/sh"],
              args: ["-c", $pgCmd],
              env: [
                { name: "POSTGRES_USER", value: $pgUser },
                { name: "POSTGRES_PASSWORD", secretRef: "pg-password" },
                { name: "FDAI_PG_SERVER_TLS", secretRef: "pg-server-tls" },
                { name: "FDAI_PG_SERVER_TLS_SHA256", value: $pgTlsSha },
                { name: "POSTGRES_DB", value: $pgDb },
                { name: "PGDATA", value: "/var/lib/postgresql/data/pgdata" }
              ],
              probes: [{
                type: "Startup",
                tcpSocket: { port: 5432 },
                initialDelaySeconds: 10,
                # The first start creates the database files on network storage, which took over 2 minutes.
                periodSeconds: 10,
                timeoutSeconds: 3,
                failureThreshold: 30
              }],
              volumeMounts: (
                if $mounted == "1" then [{ volumeName: "pgdata-vol", mountPath: "/var/lib/postgresql/data" }] else [] end
              )
            }]
          }
        }
      } + (if ($tags | length) > 0 then { tags: $tags } else {} end))' > "$PG_PUT_JSON"
    unset PG_TLS_PEM
    PG_PUT_URI="${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_POSTGRES_NAME}?api-version=2024-03-01"
    PG_PROV="InProgress"
    PG_READY=""
    PG_LATEST=""
    PG_REV_RUN=""
    PG_READY_OK=0
    for _pg_attempt in 1 2; do
      put_aca_resource_with_acr_retry "$PG_PUT_URI" "$PG_PUT_JSON" "${CA_POSTGRES_NAME}"
      PG_PROV="InProgress"
      PG_READY=""
      PG_LATEST=""
      PG_REV_RUN=""
      PG_READY_OK=0
      for _ in $(seq 1 30); do
        PG_PROV="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query properties.provisioningState -o tsv 2>/dev/null || echo InProgress)"
        PG_READY="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
        PG_LATEST="$(az containerapp show -g "$RG" -n "$CA_POSTGRES_NAME" --query properties.latestRevisionName -o tsv 2>/dev/null || true)"
        if [[ "$PG_PROV" == "Succeeded" && -n "$PG_READY" && "$PG_READY" == "$PG_LATEST" ]]; then
          PG_READY_OK=1
          break
        fi
        if [[ "$PG_PROV" == "Failed" ]]; then
          break
        fi
        if [[ -n "$PG_LATEST" ]]; then
          PG_REV_RUN="$(az containerapp revision show -g "$RG" -n "$CA_POSTGRES_NAME" --revision "$PG_LATEST" --query properties.runningState -o tsv 2>/dev/null || true)"
          if [[ "${PG_REV_RUN:-}" == "Failed" ]]; then
            break
          fi
        fi
        sleep 4
      done
      if [[ "$PG_PROV" == "Succeeded" && "$PG_READY_OK" -eq 1 ]]; then
        break
      fi
      if [[ ( "$PG_PROV" == "Failed" || "${PG_REV_RUN:-}" == "Failed" || "$PG_READY_OK" -ne 1 ) && "$_pg_attempt" -eq 1 ]]; then
        echo "[deploy-console-azure] Self-hosted PostgreSQL '${CA_POSTGRES_NAME}' did not reach ready state (prov=${PG_PROV:-unknown}, rev=${PG_REV_RUN:-unknown}; likely transient Private ACR DNS/RBAC propagation) - cleaning up and retrying in 20s..." >&2
        cleanup_failed_containerapp "$CA_POSTGRES_NAME" || true
        sleep 20
      else
        break
      fi
    done
    rm -f "$PG_PUT_JSON"
    if [[ "$PG_PROV" != "Succeeded" || "$PG_READY_OK" -ne 1 ]]; then
      dump_aca_app_diagnostics "$CA_POSTGRES_NAME"
      echo "ERROR: Self-hosted PostgreSQL Container App '${CA_POSTGRES_NAME}' did not reach a ready revision (provisioningState=${PG_PROV:-unknown}, latestReadyRevision=${PG_READY:-none}, latestRevision=${PG_LATEST:-none}, image=${PG_ACA_IMAGE}). Inspect the revision status and logs above (registry access, startup probe, or storage volume mount), then resume." >&2
      exit 1
    fi
    FDAI_DB_DSN="$(fdai_pg_tls_dsn "$PG_USER" "$PG_PW" "$CA_POSTGRES_NAME" "$PG_DB")"
  fi
  if [[ "$_ACA_INFRA_EXISTED_BEFORE" -eq 1 ]]; then
    emit_stage_repaired runtime_infra
  else
    emit_stage_done runtime_infra
  fi
  fi

  _MIG_DIGEST="$(compute_migrations_digest)"
  _ACA_MIG_SKIPPED=0
  if can_auto_skip_stage && [[ "$EPHEMERAL_DB" != "1" && "$DEFER_PRIVATE_PG_MIGRATION" != "1" && "$DEFER_PUBLIC_PG_MIGRATION" != "1" ]]; then
    if [[ "$DATABASE_MODE" == "self-hosted" && "$_ACA_INFRA_EXISTED_BEFORE" -eq 0 ]]; then
      _ACA_MIG_SKIPPED=0
    elif has_migrations_verified_tag "$_MIG_DIGEST" \
      || { should_skip_stage db_migrations && [[ "$_DB_PREEXISTED" -eq 1 ]]; }; then
      _ACA_MIG_SKIPPED=1
    fi
  fi
  if [[ "$_ACA_MIG_SKIPPED" -eq 1 ]]; then
    echo "[deploy-console-azure] Skipping stage db_migrations (verified: schema digest '${_MIG_DIGEST}' already applied)."
    apply_managed_pg_settings || true
    unset PG_PW PRIVATE_PG_PW PUBLIC_PG_PW
    if [[ "$NETWORK_MODE" != "public" ]]; then
      if ! verify_private_endpoint_and_dns "privatelink.azurecr.io" "registry" "$ACR_ID" "$PE_ACR_NAME" "$VNET_NAME" \
        || [[ "$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv 2>/dev/null || echo Enabled)" != "Disabled" ]]; then
        lock_acr_private_endpoint "$VNET_NAME" "$SUBNET_PE"
      else
        RESTORE_ACR_PRIVATE_ON_EXIT=0
      fi
    fi
    emit_stage_skipped db_migrations
  else
  emit_stage_start db_migrations
  fdai_net_probe_finish || exit 1
  apply_managed_pg_settings || exit 1
  dump_aca_migration_job_logs() {
    local exec_name="${1//[^a-zA-Z0-9_-]/}"
    [[ -n "$exec_name" ]] || return 0
    local direct_logs=""
    direct_logs="$(az containerapp job logs show -g "$RG" -n "$CAJ_MIGRATE_NAME" --execution "$exec_name" --container "$CAJ_MIGRATE_NAME" --tail 40 --format text 2>/dev/null || true)"
    if [[ -n "$direct_logs" ]]; then
      echo "[deploy-console-azure] Recent migration job logs (${exec_name}):" >&2
      printf '%s\n' "$direct_logs" | tail -n 30 >&2
      return 0
    fi
    local law_cid
    law_cid="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.appLogsConfiguration.logAnalyticsConfiguration.customerId -o tsv 2>/dev/null || true)"
    [[ -n "$law_cid" && "$law_cid" != "None" ]] || return 0
    local attempt rows q
    for attempt in 1 2; do
      q="ContainerAppConsoleLogs_CL | where TimeGenerated > ago(30m) and ContainerGroupName_s startswith '${exec_name}' | order by TimeGenerated desc | take 25 | project TimeGenerated, Log_s"
      rows="$(az rest --method POST --resource https://api.loganalytics.io \
        --uri "https://api.loganalytics.io/v1/workspaces/${law_cid}/query" \
        --headers "Content-Type=application/json" \
        --body "$(jq -cn --arg q "$q" '{query:$q}')" \
        --query 'tables[0].rows' -o json 2>/dev/null || true)"
      if [[ -n "$rows" && "$rows" != "[]" && "$rows" != "null" ]]; then
        echo "[deploy-console-azure] Recent migration job console logs (${exec_name}):" >&2
        printf '%s\n' "$rows" | jq -r '.[] | "  [\(.[0])] \(.[1])"' >&2 2>/dev/null || true
        return 0
      fi
      [[ "$attempt" == "1" ]] && sleep 5
    done
    q="ContainerAppSystemLogs_CL | where TimeGenerated > ago(30m) and Log_s contains '${exec_name}' | order by TimeGenerated desc | take 15 | project TimeGenerated, Reason_s, Log_s"
    rows="$(az rest --method POST --resource https://api.loganalytics.io \
      --uri "https://api.loganalytics.io/v1/workspaces/${law_cid}/query" \
      --headers "Content-Type=application/json" \
      --body "$(jq -cn --arg q "$q" '{query:$q}')" \
      --query 'tables[0].rows' -o json 2>/dev/null || true)"
    if [[ -n "$rows" && "$rows" != "[]" && "$rows" != "null" ]]; then
      echo "[deploy-console-azure] Recent migration job system logs (${exec_name}):" >&2
      printf '%s\n' "$rows" | jq -r '.[] | "  [\(.[0])] \(.[1]): \(.[2])"' >&2 2>/dev/null || true
    fi
  }
  if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
    if [[ "$PREBUILT_MIGRATOR_AVAILABLE" == "1" ]]; then
      echo "[deploy-console-azure] Reusing prebuilt ACA PostgreSQL migrator image ${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG} (zero local Docker required)..."
    else
      if ! command -v docker >/dev/null 2>&1; then
        echo "ERROR: Prebuilt migrator image 'fdai-pg-migrator:${IMAGE_TAG}' was not available in '${SOURCE_REGISTRY:-$ACR_NAME}' and local 'docker' is not installed. Select a Release Hub version with published prebuilt migrator images." >&2
        exit 1
      fi
      MIG_WORK="$(mktemp -d /tmp/fdai-pg-migrator-XXXXXX)"
      TEMP_FILES+=("$MIG_WORK")
      build_migration_sql > "$MIG_WORK/migrations.sql"
      fdai_ledger_migrator_script > "$MIG_WORK/run-migrations.sh"
      chmod 0755 "$MIG_WORK/run-migrations.sh"
      chmod 0644 "$MIG_WORK/migrations.sql"
      cat > "$MIG_WORK/Dockerfile" <<'MIG_DOCKER_EOF'
FROM pgvector/pgvector:pg16@sha256:e838cd233b5941791bc946b55c6bfc7daa2eaab344941e33345e734908a940d5
COPY migrations.sql /tmp/fdai-migrations.sql
COPY run-migrations.sh /usr/local/bin/fdai-run-migrations.sh
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/fdai-run-migrations.sh"]
MIG_DOCKER_EOF

      echo "[deploy-console-azure] Building and pushing non-interactive ACA PostgreSQL migrator image..."
      acr_retry az acr login -n "$ACR_NAME" >/dev/null
      docker build -f "$MIG_WORK/Dockerfile" -t "${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}" "$MIG_WORK" >/dev/null
      acr_retry docker push "${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}" >/dev/null
      rm -rf "$MIG_WORK"
    fi

    if [[ "$NETWORK_MODE" != "public" ]]; then
      lock_acr_private_endpoint "$VNET_NAME" "$SUBNET_PE"
    fi

    echo "[deploy-console-azure] Running one-shot ACA migration job (${CAJ_MIGRATE_NAME}) against ${CA_POSTGRES_NAME}:5432..."
    MIG_ENSURE_DB_CMD='set -eu; for _ in $(seq 1 30); do pg_isready -t 5 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres >/dev/null 2>&1 && break; sleep 3; done; if ! pg_isready -t 5 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres; then echo "[fdai-pg-migrator] ERROR: PostgreSQL ${PGHOST}:${PGPORT} did not respond to pg_isready after 30 retries." >&2; exit 2; fi; DB_EXISTS=""; AUTH_OK=0; for _ in $(seq 1 15); do if DB_EXISTS="$(printf "SELECT 1 FROM pg_database WHERE datname = :'\''dbname'\'';\n" | psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres -v ON_ERROR_STOP=1 -v dbname="$PGDATABASE" -tA 2>/dev/null)"; then AUTH_OK=1; break; fi; sleep 2; done; if [ "$AUTH_OK" != "1" ]; then echo "[fdai-pg-migrator] ERROR: psql failed connecting or authenticating to ${PGHOST}:${PGPORT} as ${PGUSER} after 15 retries." >&2; exit 2; fi; if [ "$DB_EXISTS" != "1" ]; then printf '\''CREATE DATABASE :"dbname";\n'\'' | psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres -v ON_ERROR_STOP=1 -v dbname="$PGDATABASE"; fi; '"$(fdai_ledger_migrator_cmd)"
    az containerapp job delete -g "$RG" -n "$CAJ_MIGRATE_NAME" --yes >/dev/null 2>&1 || true
    for _ in $(seq 1 15); do
      az containerapp job show -g "$RG" -n "$CAJ_MIGRATE_NAME" --query id -o tsv </dev/null >/dev/null 2>&1 || break
      sleep 3
    done
    MIG_JOB_JSON="$(mktemp /tmp/.fdai-aca-mig-job-XXXXXX.json)"
    TEMP_FILES+=("$MIG_JOB_JSON")
    jq -n \
      --arg loc "$REGION" \
      --arg envId "$ENV_ID" \
      --arg uamiId "$UAMI_CONSOLE_ID" \
      --arg acr "$ACR_LOGIN" \
      --arg img "${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}" \
      --arg name "$CAJ_MIGRATE_NAME" \
      --arg cmd "$MIG_ENSURE_DB_CMD" \
      --arg pgHost "$CA_POSTGRES_NAME" \
      --arg pgUser "$PG_USER" \
      --arg pgDb "$PG_DB" \
      --arg pgPw "$PG_PW" \
      --arg pgCaFile "${FDAI_PG_CA_DIR}/ca.crt" \
      --argjson tags "$(az_tags_json_for_component "db-migrator")" \
      '({
        location: $loc,
        identity: { type: "UserAssigned", userAssignedIdentities: { ($uamiId): {} } },
        properties: {
          environmentId: $envId,
          configuration: {
            triggerType: "Manual",
            replicaTimeout: 420,
            replicaRetryLimit: 2,
            manualTriggerConfig: { replicaCompletionCount: 1, parallelism: 1 },
            registries: [{ server: $acr, identity: $uamiId }],
            secrets: [{ name: "pg-password", value: $pgPw }]
          },
          template: {
            containers: [{
              name: $name,
              image: $img,
              command: ["/bin/sh"],
              args: ["-c", $cmd],
              resources: { cpu: 0.5, memory: "1Gi" },
              env: [
                { name: "PGHOST", value: $pgHost },
                { name: "PGPORT", value: "5432" },
                { name: "PGUSER", value: $pgUser },
                { name: "PGDATABASE", value: $pgDb },
                { name: "PGPASSWORD", secretRef: "pg-password" },
                { name: "PGSSLMODE", value: "verify-full" },
                { name: "PGSSLROOTCERT", value: $pgCaFile }
              ]
            }]
          }
        }
      } + (if ($tags | length) > 0 then { tags: $tags } else {} end))' | fdai_pg_tls_aca_mount "$PG_CA_PEM" > "$MIG_JOB_JSON"
    put_aca_resource_with_acr_retry \
      "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${CAJ_MIGRATE_NAME}?api-version=2024-03-01" \
      "$MIG_JOB_JSON" \
      "${CAJ_MIGRATE_NAME}"
    rm -f "$MIG_JOB_JSON"
    _mig_prov="InProgress"
    for _ in $(seq 1 20); do
      _mig_prov="$(az containerapp job show -g "$RG" -n "$CAJ_MIGRATE_NAME" --query properties.provisioningState -o tsv 2>/dev/null || echo InProgress)"
      [[ "$_mig_prov" == "Succeeded" || "$_mig_prov" == "Failed" ]] && break
      sleep 3
    done
    if [[ "$_mig_prov" != "Succeeded" ]]; then
      echo "ERROR: ACA migration job '${CAJ_MIGRATE_NAME}' failed provisioning (state=${_mig_prov})." >&2
      exit 1
    fi
    run_aca_job_execution "$CAJ_MIGRATE_NAME"
    MIG_EXEC_NAME="$ACA_JOB_EXEC"
    MIG_STATUS="$ACA_JOB_STATUS"
    if [[ "$MIG_STATUS" != "Succeeded" ]]; then
      MIG_DETAIL="$(az containerapp job execution show -g "$RG" -n "$CAJ_MIGRATE_NAME" --job-execution-name "$MIG_EXEC_NAME" --query '{status:properties.status,detailedStatus:properties.detailedStatus}' -o json 2>/dev/null | jq -c '.' 2>/dev/null || true)"
      dump_aca_migration_job_logs "$MIG_EXEC_NAME"
      dump_aca_app_diagnostics "$CA_POSTGRES_NAME"
      echo "ERROR: ACA PostgreSQL migration job did not succeed (execution=${MIG_EXEC_NAME}, status=${MIG_STATUS}): ${MIG_DETAIL}" >&2
      exit 1
    fi
    az containerapp job delete -g "$RG" -n "$CAJ_MIGRATE_NAME" --yes >/dev/null 2>&1 || true
    echo "[deploy-console-azure] Self-hosted ACA PostgreSQL migrations verified via ACA Job (${MIG_EXEC_NAME}, ${CA_POSTGRES_NAME}:5432)"

    unset PG_PW
  elif [[ "$DEFER_PRIVATE_PG_MIGRATION" == "1" ]]; then
    if [[ "$PREBUILT_MIGRATOR_AVAILABLE" != "1" ]]; then
      if ! command -v docker >/dev/null 2>&1; then
        echo "ERROR: Prebuilt migrator image 'fdai-pg-migrator:${IMAGE_TAG}' was not available in '${SOURCE_REGISTRY:-$ACR_NAME}' and local 'docker' is not installed. Select a Release Hub version with published prebuilt migrator images." >&2
        exit 1
      fi
      MIG_WORK="$(mktemp -d /tmp/fdai-pg-migrator-XXXXXX)"
      TEMP_FILES+=("$MIG_WORK")
      build_migration_sql > "$MIG_WORK/migrations.sql"
      fdai_ledger_migrator_script > "$MIG_WORK/run-migrations.sh"
      chmod 0755 "$MIG_WORK/run-migrations.sh"
      chmod 0644 "$MIG_WORK/migrations.sql"
      cat > "$MIG_WORK/Dockerfile" <<'MIG_PRIV_DOCKER_EOF'
FROM pgvector/pgvector:pg16@sha256:e838cd233b5941791bc946b55c6bfc7daa2eaab344941e33345e734908a940d5
COPY migrations.sql /tmp/fdai-migrations.sql
COPY run-migrations.sh /usr/local/bin/fdai-run-migrations.sh
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/fdai-run-migrations.sh"]
MIG_PRIV_DOCKER_EOF
      acr_retry az acr login -n "$ACR_NAME" >/dev/null
      docker build -f "$MIG_WORK/Dockerfile" -t "${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}" "$MIG_WORK" >/dev/null
      acr_retry docker push "${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}" >/dev/null
      rm -rf "$MIG_WORK"
    fi
    lock_acr_private_endpoint "$VNET_NAME" "$SUBNET_PE"
    echo "[deploy-console-azure] Running VNet-internal ACA migration job (${CAJ_MIGRATE_NAME}) against private PostgreSQL (${PG_HOST}:5432)..."
    az containerapp job delete -g "$RG" -n "$CAJ_MIGRATE_NAME" --yes >/dev/null 2>&1 || true
    for _ in $(seq 1 15); do
      az containerapp job show -g "$RG" -n "$CAJ_MIGRATE_NAME" --query id -o tsv </dev/null >/dev/null 2>&1 || break
      sleep 3
    done
    MIG_ENSURE_DB_CMD='set -eu; for _ in $(seq 1 30); do pg_isready -t 5 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres >/dev/null 2>&1 && break; sleep 3; done; if ! pg_isready -t 5 -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres; then echo "[fdai-pg-migrator] ERROR: PostgreSQL ${PGHOST}:${PGPORT} did not respond to pg_isready after 30 retries." >&2; exit 2; fi; DB_EXISTS=""; AUTH_OK=0; for _ in $(seq 1 15); do if DB_EXISTS="$(printf "SELECT 1 FROM pg_database WHERE datname = :'\''dbname'\'';\n" | psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres -v ON_ERROR_STOP=1 -v dbname="$PGDATABASE" -tA 2>/dev/null)"; then AUTH_OK=1; break; fi; sleep 2; done; if [ "$AUTH_OK" != "1" ]; then echo "[fdai-pg-migrator] ERROR: psql failed connecting or authenticating to ${PGHOST}:${PGPORT} as ${PGUSER} after 15 retries." >&2; exit 2; fi; if [ "$DB_EXISTS" != "1" ]; then printf '\''CREATE DATABASE :"dbname";\n'\'' | psql -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d postgres -v ON_ERROR_STOP=1 -v dbname="$PGDATABASE"; fi; '"$(fdai_ledger_migrator_cmd)"
    MIG_JOB_JSON="$(mktemp /tmp/.fdai-aca-mig-job-XXXXXX.json)"
    TEMP_FILES+=("$MIG_JOB_JSON")
    jq -n \
      --arg loc "$REGION" \
      --arg envId "$ENV_ID" \
      --arg uamiId "$UAMI_CONSOLE_ID" \
      --arg acr "$ACR_LOGIN" \
      --arg img "${ACR_LOGIN}/fdai-pg-migrator:${IMAGE_TAG}" \
      --arg name "$CAJ_MIGRATE_NAME" \
      --arg cmd "$MIG_ENSURE_DB_CMD" \
      --arg pgHost "$PG_HOST" \
      --arg pgUser "$PG_USER" \
      --arg pgDb "$PG_DB" \
      --arg pgPw "$PRIVATE_PG_PW" \
      --argjson tags "$(az_tags_json_for_component "db-migrator")" \
      '({
        location: $loc,
        identity: { type: "UserAssigned", userAssignedIdentities: { ($uamiId): {} } },
        properties: {
          environmentId: $envId,
          configuration: {
            triggerType: "Manual",
            replicaTimeout: 420,
            replicaRetryLimit: 2,
            manualTriggerConfig: { replicaCompletionCount: 1, parallelism: 1 },
            registries: [{ server: $acr, identity: $uamiId }],
            secrets: [{ name: "pg-password", value: $pgPw }]
          },
          template: {
            containers: [{
              name: $name,
              image: $img,
              command: ["/bin/sh"],
              args: ["-c", $cmd],
              resources: { cpu: 0.5, memory: "1Gi" },
              env: [
                { name: "PGHOST", value: $pgHost },
                { name: "PGPORT", value: "5432" },
                { name: "PGUSER", value: $pgUser },
                { name: "PGDATABASE", value: $pgDb },
                { name: "PGSSLMODE", value: "require" },
                { name: "PGPASSWORD", secretRef: "pg-password" }
              ]
            }]
          }
        }
      } + (if ($tags | length) > 0 then { tags: $tags } else {} end))' > "$MIG_JOB_JSON"
    put_aca_resource_with_acr_retry \
      "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${CAJ_MIGRATE_NAME}?api-version=2024-03-01" \
      "$MIG_JOB_JSON" \
      "${CAJ_MIGRATE_NAME}"
    rm -f "$MIG_JOB_JSON"
    _mig_prov="InProgress"
    for _ in $(seq 1 20); do
      _mig_prov="$(az containerapp job show -g "$RG" -n "$CAJ_MIGRATE_NAME" --query properties.provisioningState -o tsv 2>/dev/null || echo InProgress)"
      [[ "$_mig_prov" == "Succeeded" || "$_mig_prov" == "Failed" ]] && break
      sleep 3
    done
    if [[ "$_mig_prov" != "Succeeded" ]]; then
      echo "ERROR: ACA migration job '${CAJ_MIGRATE_NAME}' failed provisioning (state=${_mig_prov})." >&2
      exit 1
    fi
    run_aca_job_execution "$CAJ_MIGRATE_NAME"
    MIG_EXEC_NAME="$ACA_JOB_EXEC"
    MIG_STATUS="$ACA_JOB_STATUS"
    unset PRIVATE_PG_PW
    if [[ "$MIG_STATUS" != "Succeeded" ]]; then
      MIG_DETAIL="$(az containerapp job execution show -g "$RG" -n "$CAJ_MIGRATE_NAME" --job-execution-name "$MIG_EXEC_NAME" --query '{status:properties.status,detailedStatus:properties.detailedStatus}' -o json 2>/dev/null | jq -c '.' 2>/dev/null || true)"
      dump_aca_migration_job_logs "$MIG_EXEC_NAME"
      echo "ERROR: Private Managed PostgreSQL VNet migration job did not succeed (execution=${MIG_EXEC_NAME}, status=${MIG_STATUS}): ${MIG_DETAIL}" >&2
      exit 1
    fi
    az containerapp job delete -g "$RG" -n "$CAJ_MIGRATE_NAME" --yes >/dev/null 2>&1 || true
    echo "[deploy-console-azure] Private Managed PostgreSQL migrations verified inside VNet (${MIG_EXEC_NAME}, ${PG_HOST}:5432)"
  elif [[ "$DEFER_PUBLIC_PG_MIGRATION" == "1" ]]; then
    run_public_managed_pg_migration
  elif [[ "$NETWORK_MODE" != "public" ]]; then
    lock_acr_private_endpoint "$VNET_NAME" "$SUBNET_PE"
  fi
  stamp_migrations_verified_tag "$_MIG_DIGEST"
  emit_stage_done db_migrations
  fi

  _ACA_WORKLOADS_SKIPPED=0
  _ACA_WORKLOADS_EXISTED_BEFORE=0
  if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
    _CORE_APP_JSON="$(az containerapp show -g "$RG" -n "$CA_CORE_NAME" -o json 2>/dev/null || true)"
    _OP_APP_JSON="$(az containerapp show -g "$RG" -n "$CA_OPERATOR_NAME" -o json 2>/dev/null || true)"
    _CON_APP_JSON="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" -o json 2>/dev/null || true)"
    [[ -n "$_CORE_APP_JSON" || -n "$_OP_APP_JSON" || -n "$_CON_APP_JSON" ]] && _ACA_WORKLOADS_EXISTED_BEFORE=1
    if can_auto_skip_stage \
      && [[ "$UPGRADE_EDITION_IN_PLACE" -eq 0 && "$ATTACH_UPGRADE_PROFILE" -eq 0 && "$WITH_LIFECYCLE_AGENT" -eq 0 && -z "$CUSTOM_DOMAIN" ]] \
      && [[ -n "$_CORE_APP_JSON" && -n "$_OP_APP_JSON" && -n "$_CON_APP_JSON" ]]; then
      _WL_OK=1
      _T_CORE_IMG="$(application_image core-control-plane)"
      _T_OP_IMG="$(application_image operator-service)"
      _T_CON_IMG="$(application_image console-v1)"
      if ! jq -e --arg img "$_T_CORE_IMG" --arg net "$NETWORK_MODE" --arg obs "$OBSERVE_SCOPE" --arg aud "api://${APP_ID}" --arg mm "$MANDATORY_MONITORING_FLAG" --arg logic "$MAIL_LOGIC_URL" \
        --arg pool "$(printf '%s\n' "${CORE_OBSERVER_ENV_ARGS[@]}" | sed -n 's/^FDAI_ARG_UAMI_CLIENT_IDS=//p')" --arg targets "$OBSERVE_TARGETS" '
        .properties.provisioningState == "Succeeded"
        and (.properties.latestReadyRevisionName | type == "string" and length > 0)
        and .properties.latestRevisionName == .properties.latestReadyRevisionName
        and (.properties.template.containers[0].image // "") == $img
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_NETWORK_MODE" and .value == $net))
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_OBSERVE_SCOPE" and .value == $obs))
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_ARG_UAMI_CLIENT_IDS") | .value][0] // "") == $pool
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_OBSERVE_TARGETS") | .value][0] // "") == $targets
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_MAIL_LOGIC_APP_URL") | .value][0] // "") == $logic
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_MANDATORY_MONITORING_ENABLED" and .value == $mm))
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_MANDATORY_SCHEDULER_ENABLED" and .value == $mm))
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_API_AUDIENCE" and .value == $aud))
      ' <<<"$_CORE_APP_JSON" >/dev/null 2>&1; then
        _WL_OK=0
      elif ! jq -e --arg img "$_T_OP_IMG" --arg aud "api://${APP_ID}" --arg st "${STENCIL_ID_PARSED:-$EDITION}" '
        .properties.provisioningState == "Succeeded"
        and (.properties.latestReadyRevisionName | type == "string" and length > 0)
        and .properties.latestRevisionName == .properties.latestReadyRevisionName
        and (.properties.template.containers[0].image // "") == $img
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_API_AUDIENCE" and .value == $aud))
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_STENCIL_ID" and .value == $st))
      ' <<<"$_OP_APP_JSON" >/dev/null 2>&1; then
        _WL_OK=0
      elif ! jq -e --arg img "$_T_CON_IMG" --arg net "$NETWORK_MODE" --arg lang "$DEFAULT_LANG" --arg aud "api://${APP_ID}" --arg st "${STENCIL_ID_PARSED:-$EDITION}" \
        --arg logic "$MAIL_LOGIC_URL" --arg connection "$MAIL_LOGIC_CONNECTION_ID" \
        --arg mail "$MAIL_APP_ID" --arg photo "$ACCOUNT_PHOTO" --arg org "$ACCOUNT_ORG_NAME" --arg orgname "${ACCOUNT_ORG_NAME:+$ORG_DISPLAY_NAME}" '
        .properties.provisioningState == "Succeeded"
        and (.properties.latestReadyRevisionName | type == "string" and length > 0)
        and .properties.latestRevisionName == .properties.latestReadyRevisionName
        and (.properties.template.containers[0].image // "") == $img
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_NETWORK_MODE" and .value == $net))
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_CONSOLE_V1_DEFAULT_LANG" and .value == $lang))
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_GRAPH_MAIL_APP_ID") | .value][0] // "") == $mail
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_MAIL_LOGIC_APP_URL") | .value][0] // "") == $logic
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_MAIL_CONNECTION_ID") | .value][0] // "") == $connection
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_CONSOLE_ACCOUNT_PHOTO") | .value][0] // "") == $photo
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_CONSOLE_ORG_NAME") | .value][0] // "") == $org
        and ([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_CONSOLE_ORG_DISPLAY_NAME") | .value][0] // "") == $orgname
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_API_AUDIENCE" and .value == $aud))
        and ((.properties.template.containers[0].env // []) | any(.name == "FDAI_STENCIL_ID" and .value == $st))
      ' <<<"$_CON_APP_JSON" >/dev/null 2>&1; then
        _WL_OK=0
      elif _CON_APP_ENV="$(jq -c '.properties.template.containers[0].env // []' <<<"$_CON_APP_JSON")" \
        && [[ "$(core_image_env <<<"$_CON_APP_ENV")" != "$(CORE_IMAGE_REF="" core_image_env <<<"$_CON_APP_ENV")" ]]; then
        echo "[deploy-console-azure] The Console does not know the installed Core image yet; updating the apps."
        _WL_OK=0
      elif ! aca_apps_match_openai_settings "$_CORE_APP_JSON" "$_OP_APP_JSON" "$_CON_APP_JSON"; then
        echo "[deploy-console-azure] Azure OpenAI settings of the installed apps differ from this run; updating the apps."
        _WL_OK=0
      elif ! fdai_kv_app_uses_refs "$_CORE_APP_JSON" fdai-database-url operator-control-token "$FDAI_KV_SETTINGS_SECRET" "$FDAI_KV_OBSERVER_KEY_SECRET" \
        || ! fdai_kv_app_uses_refs "$_OP_APP_JSON" fdai-database-url easy-auth-assertion-key operator-control-token "$FDAI_KV_SETTINGS_SECRET" \
        || ! fdai_kv_app_uses_refs "$_CON_APP_JSON" fdai-database-url easy-auth-assertion-key operator-control-token "$FDAI_KV_SETTINGS_SECRET" microsoft-provider-authentication-secret; then
        echo "[deploy-console-azure] The installed apps do not read all secrets from Key Vault '${FDAI_KV_NAME}'; updating the apps."
        _WL_OK=0
      elif ! fdai_pg_tls_aca_has_ca "$PG_CA_PEM" "$_CORE_APP_JSON" \
        || ! fdai_pg_tls_aca_has_ca "$PG_CA_PEM" "$_OP_APP_JSON" \
        || ! fdai_pg_tls_aca_has_ca "$PG_CA_PEM" "$_CON_APP_JSON"; then
        echo "[deploy-console-azure] The installed apps do not have the current CA certificate of the database; updating the apps."
        _WL_OK=0
      fi
      if [[ "$_WL_OK" -eq 1 ]]; then
        _AUTH_CUR="$(az rest --method GET \
          --uri "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CONSOLE_NAME}/authConfigs/current?api-version=2025-01-01" \
          -o json 2>/dev/null || true)"
        [[ "$(jq -r '.properties.identityProviders.azureActiveDirectory.registration.clientId // empty' <<<"$_AUTH_CUR" 2>/dev/null || true)" == "$APP_ID" ]] || _WL_OK=0
        if [[ "$_WL_OK" -eq 1 ]] && ! fdai_easy_auth_allows_path "$FDAI_MAIL_APPROVAL_PATH" <<<"$_AUTH_CUR"; then
          STAGE_DRIFT_REASON="Easy Auth on ${CA_CONSOLE_NAME} does not let the Microsoft 365 mail approval return"
          _WL_OK=0
        fi
        if [[ "$_WL_OK" -eq 1 ]] && ! fdai_easy_auth_allows_path "${FDAI_CONSOLE_ICON_PATHS[@]}" <<<"$_AUTH_CUR"; then
          STAGE_DRIFT_REASON="Easy Auth on ${CA_CONSOLE_NAME} hides the FDAI icon from the browser"
          _WL_OK=0
        fi
        if [[ "$_WL_OK" -eq 1 ]] && { ! fdai_easy_auth_observer_paths_match "$OBSERVER_RELAY" <<<"$_AUTH_CUR" \
          || [[ "$OBSERVER_RELAY" != "$(jq -r 'if any(.properties.template.containers[0].env[]?; .name == "FDAI_OBSERVER_RELAY" and .value == "1") then "on" else "off" end' <<<"$_CON_APP_JSON")" ]]; }; then
          STAGE_DRIFT_REASON="${CA_CONSOLE_NAME} does not have the requested AKS observer relay setting (${OBSERVER_RELAY})"
          _WL_OK=0
        fi
      fi
      if [[ "$_WL_OK" -eq 1 ]]; then
        # A bound clientId is not enough: an invalid stored client secret or disabled ID token
        # issuance makes every Easy Auth login callback fail while all probes stay green.
        _skip_auth_secret="$(az rest --method POST \
          --uri "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CONSOLE_NAME}/listSecrets?api-version=2025-01-01" \
          --query "value[?name=='microsoft-provider-authentication-secret'].value | [0]" -o tsv 2>/dev/null || true)"
        _skip_sec_rc=0
        if [[ -z "$_skip_auth_secret" || "$_skip_auth_secret" == "None" ]]; then
          _skip_sec_rc=1
        else
          validate_entra_client_secret "$APP_ID" "$TENANT_ID" "$_skip_auth_secret" || _skip_sec_rc=$?
        fi
        unset _skip_auth_secret
        if [[ "$_skip_sec_rc" -eq 1 ]]; then
          STAGE_DRIFT_REASON="Easy Auth client secret on ${CA_CONSOLE_NAME} is missing or rejected by Entra"
          _WL_OK=0
        fi
        _skip_id_tok="$(az ad app show --id "$APP_ID" --query 'web.implicitGrantSettings.enableIdTokenIssuance' -o tsv 2>/dev/null || true)"
        if [[ "${_skip_id_tok,,}" != "true" ]]; then
          STAGE_DRIFT_REASON="Entra app ${APP_ID} has ID token issuance disabled (required by Easy Auth)"
          _WL_OK=0
        fi
      fi
      if [[ "$_WL_OK" -eq 1 ]]; then
        _ACTUAL_CIDRS="$(printf '%s' "$_CON_APP_JSON" | jq -r '[.properties.configuration.ingress.ipSecurityRestrictions[]? | select((.name // "") | startswith("allow-cidr-")) | .ipAddressRange] | sort | join(",")' 2>/dev/null || true)"
        _DESIRED_CIDRS=""
        if [[ "$NETWORK_INTERNAL" != "1" && -n "$CONSOLE_ALLOWED_CIDRS" ]]; then
          _DESIRED_CIDRS="$(printf '%s' "$CONSOLE_ALLOWED_CIDRS" | tr ',' '\n' | sed 's/[[:space:]]//g' | awk 'NF' | sort | paste -sd, -)"
        fi
        [[ "$_ACTUAL_CIDRS" == "$_DESIRED_CIDRS" ]] || _WL_OK=0
      fi
      CONSOLE_FQDN="$(printf '%s' "$_CON_APP_JSON" | jq -r '.properties.configuration.ingress.fqdn // empty')"
      if [[ "$_WL_OK" -eq 1 && -n "$CONSOLE_FQDN" && "$VERIFY_LIVE" == "1" && "$NETWORK_INTERNAL" != "1" ]]; then
        _QH="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/healthz" 2>/dev/null || echo 000)"
        _QR="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/readyz" 2>/dev/null || echo 000)"
        if [[ "$NETWORK_INTERNAL" != "1" && -n "$CONSOLE_ALLOWED_CIDRS" && "$_QH" == "403" ]]; then
          : # IP-restricted as expected
        elif [[ "$_QH" == "200" && "$_QR" == "200" ]]; then
          _QM="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/api/v1/meta" 2>/dev/null || echo 000)"
          [[ "$_QM" == "302" || "$_QM" == "401" || "$_QM" == "403" ]] || _WL_OK=0
        else
          _WL_OK=0
        fi
      fi
      if [[ "$_WL_OK" -eq 1 && -n "$CONSOLE_FQDN" ]]; then
        _ACA_WORKLOADS_SKIPPED=1
        echo "[deploy-console-azure] Skipping stage workloads_verify (verified: Core/Operator/Console Succeeded on '${IMAGE_TAG}', env/CIDRs aligned, Easy Auth bound to ${APP_ID}, and readiness healthy)."
        if ! report_install_readback; then echo "[deploy-console-azure] WARNING: Release Hub has not confirmed the installed version." >&2; fi
        fdai_installation_report_send deploy-console-azure "$RELEASE_HUB_URL" "$SUB_ID" "$RG" "$REGION" "$IMAGE_TAG" install
        _pe_json="{}"
        for _pe_pair in "pe_file:${PE_FILE_NAME:-}" "pe_acr:${PE_ACR_NAME:-}" "pe_postgres:${PE_PG_NAME:-}" "pe_key_vault:${PE_KV_NAME:-}" "pe_ai:${PE_AI_NAME:-}"; do
          _pk="${_pe_pair%%:*}"; _pn="${_pe_pair#*:}"
          [[ -n "$_pn" ]] || continue
          if _pe_cfg="$(az network private-endpoint show -g "$RG" -n "$_pn" --query '{ips:customDnsConfigs[].ipAddresses[],fqdns:customDnsConfigs[].fqdn}' -o json 2>/dev/null)"; then
            _pe_json="$(jq -cn --argjson base "$_pe_json" --arg k "$_pk" --argjson v "$_pe_cfg" '$base + {($k): $v}')"
          fi
        done
        _skip_sp_id="${ENTRA_SP_OBJECT_ID:-$(az ad sp show --id "$APP_ID" --query id -o tsv 2>/dev/null || true)}"
        _skip_owner_assigned=0
        if [[ -n "$_skip_sp_id" && -n "${DEPLOYER_OID:-}" && -n "${ROLE_OWNER:-}" ]]; then
          if az rest --method GET --uri "https://graph.microsoft.com/v1.0/servicePrincipals/${_skip_sp_id}/appRoleAssignedTo" \
            --query "value[?principalId=='${DEPLOYER_OID}' && appRoleId=='${ROLE_OWNER}'].id | [0]" -o tsv 2>/dev/null | grep -q .; then
            _skip_owner_assigned=1
          fi
        fi
        ENTRA_REDIRECTS_JSON="$(jq -cn --arg a "${CUSTOM_DOMAIN:-}" --arg b "${CONSOLE_FQDN:-}" '[$a, $b | select(. != "") | "https://\(.)/.auth/login/aad/callback"]')"
        _skip_owner_handoff_json="$(entra_owner_handoff_json "$_skip_owner_assigned" "$_skip_sp_id" "$ENTRA_REDIRECTS_JSON")"
        _act_json="$(jq -cn \
          --arg cfqdn "${CONSOLE_FQDN:-}" \
          --arg adom "${ENV_DEFAULT_DOMAIN:-}" \
          --arg asip "${ENV_STATIC_IP:-}" \
          --arg vcidr "${VNET_CIDR:-}" \
          --arg saca "${VNET_ACA_PREFIX:-}" \
          --arg spe "${VNET_PE_PREFIX:-}" \
          --arg stype "${STORAGE_TYPE:-}" \
          --argjson pes "$_pe_json" \
          --argjson owner_handoff "$_skip_owner_handoff_json" \
          --arg dns_link "$(fdai_net_hub_link_command "$RG" "${ENV_DEFAULT_DOMAIN:-}")" \
          '{console_fqdn:(if $cfqdn=="" then null else $cfqdn end),aca_default_domain:(if $adom=="" then null else $adom end),aca_static_ip:(if $asip=="" then null else $asip end),vnet_cidr:(if $vcidr=="" then null else $vcidr end),subnet_cidrs:(({} + (if $saca!="" then {subnet_aca:$saca} else {} end) + (if $spe!="" then {subnet_pe:$spe} else {} end))),storage_type:$stype,private_endpoints:$pes,owner_role_handoff:$owner_handoff,hub_dns_link_cli:(if $dns_link=="" then null else $dns_link end)}')"
        mount_pg_ca_on_enterprise_aca mark
        require_pg_tls_aca || exit 1
        echo "FDAI_NETWORK_ACTUALS_JSON=${_act_json}"
        emit_stage_skipped workloads_verify
        echo "[deploy-console-azure] READY (ACA, db=${DATABASE_MODE}, network=${NETWORK_MODE}): https://${CUSTOM_DOMAIN:-$CONSOLE_FQDN} (default=https://${CONSOLE_FQDN}, region=${REGION}, rg=${RG}, entra_app_id=${APP_ID})"
        record_installed_state
        report_run_state
        print_openai_warnings
        emit_deploy_complete "$(_fdai_console_url_aca)" aca
        exit 0
      fi
    fi
  fi

  emit_stage_start workloads_verify
  fdai_net_probe_finish || exit 1
  cleanup_failed_containerapp "$CA_CORE_NAME" || true
  cleanup_failed_containerapp "$CA_OPERATOR_NAME" || true
  cleanup_failed_containerapp "$CA_CONSOLE_NAME" || true
  ENV_LAW_CUSTOMER_ID="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.appLogsConfiguration.logAnalyticsConfiguration.customerId -o tsv 2>/dev/null || true)"
  CONSOLE_LAW_ENV_ARGS=()
  if [[ -n "$ENV_LAW_CUSTOMER_ID" && "$ENV_LAW_CUSTOMER_ID" != "None" ]]; then
    CONSOLE_LAW_ENV_ARGS=("FDAI_MONITOR_WORKSPACE_ID=${ENV_LAW_CUSTOMER_ID}")
  fi

  CORE_INTERNAL_TLS_URL="http://${CA_CORE_NAME}"
  if [[ -n "${ENV_DEFAULT_DOMAIN:-}" ]]; then
    CORE_INTERNAL_TLS_URL="https://${CA_CORE_NAME}.internal.${ENV_DEFAULT_DOMAIN}"
  fi
  APPI_ENV_ARGS=()
  if [[ -n "${APPI_CONN_STR:-}" ]]; then
    APPI_ENV_ARGS=("APPLICATIONINSIGHTS_CONNECTION_STRING=${APPI_CONN_STR}")
  fi

  CORE_PRIVATE_ENV_ARGS=("FDAI_NETWORK_MODE=${NETWORK_MODE}" "${CORE_OBSERVER_ENV_ARGS[@]}")
  if [[ "$NETWORK_MODE" != "public" ]]; then
    CORE_PRIVATE_ENV_ARGS+=("FDAI_ALLOW_PRIVATE_LOG_WORKSPACES=1")
  fi
  if [[ -n "${OBSERVE_RGS:-}" ]]; then
    CORE_PRIVATE_ENV_ARGS+=("FDAI_OBSERVE_RGS=${OBSERVE_RGS}")
  fi

  CORE_APP_ENV=(
    FDAI_EXECUTION_VENUE=deployed
    FDAI_REPO_ROOT=/app FDAI_CORE_CONTROL_PLANE_HOST=0.0.0.0 HOST=0.0.0.0 FDAI_CORE_CONTROL_PLANE_PORT=8014
    FDAI_DATABASE_URL=secretref:fdai-database-url FDAI_STATE_STORE_DSN=secretref:fdai-database-url
    FDAI_OPERATOR_CONTROL_TOKEN=secretref:operator-control-token "FDAI_OPERATOR_URL=${OPERATOR_INTERNAL_TLS_URL}"
    "FDAI_CONNECTOR_EDGE_HMAC_KEY=secretref:${FDAI_KV_OBSERVER_KEY_SECRET}"
    "FDAI_SETTINGS_KEY_VAULT_URI=${FDAI_KV_URI}"
    "FDAI_ALERT_OPERATOR_URL=${OPERATOR_INTERNAL_TLS_URL}" FDAI_AZURE_INVENTORY_OBSERVER_ENABLED=1
    FDAI_EXTENDED_OBSERVERS_ENABLED=1 FDAI_KUBERNETES_SUBSCRIPTION_DISCOVERY=1
    "AZURE_SUBSCRIPTION_ID=${SUB_ID}" "FDAI_AZURE_SUBSCRIPTION_ID=${SUB_ID}" "FDAI_AZURE_SUBSCRIPTION_IDS=${SUB_ID}"
    "AZURE_REGION=${REGION}" "AZURE_RESOURCE_GROUP=${RG}" "AZURE_TENANT_ID=${TENANT_ID}"
    "AZURE_CLIENT_ID=${UAMI_CORE_CLIENT_ID}" "FDAI_AZURE_CLIENT_ID=${UAMI_CORE_CLIENT_ID}"
    "FDAI_MAINTAINERS=${DEPLOYER_OID}" "FDAI_ENTRA_TENANT_ID=${TENANT_ID}" "FDAI_API_AUDIENCE=api://${APP_ID}"
    "${MANDATORY_MONITORING_ENV_ARGS[@]}"
    "${CORE_PRIVATE_ENV_ARGS[@]}" "${APPI_ENV_ARGS[@]}" "${CONSOLE_LAW_ENV_ARGS[@]}" "${CORE_LLM_ENV_ARGS[@]}" "${CORE_MAIL_ENV_ARGS[@]}" "${CORE_LICENSING_ENV[@]}"
  )
  _TOPOLOGY_ENV_ARGS=()
  for _app in "$CA_CORE_NAME" "$CA_OPERATOR_NAME"; do
    _app_json="$(az containerapp list -g "$RG" --query "[?name=='${_app}'] | [0]" -o json)" \
      && _wiring="$(fdai_aca_topology_env <<<"${_app_json:-null}")" \
      || { echo "ERROR: could not read the settings that '${_app}' uses now." >&2; exit 1; }
    [[ -z "$_wiring" ]] || mapfile -t _TOPOLOGY_ENV_ARGS <<<"$_wiring"
    if [[ "$_app" == "$CA_CORE_NAME" ]]; then
      CORE_APP_ENV+=("${_TOPOLOGY_ENV_ARGS[@]}")
      _TOPOLOGY_ENV_ARGS=()
    fi
  done
  # Helper: declarative ARM PUT for ACA apps that merges existing secrets (preserving
  # microsoft-provider-authentication-secret and other runtime secrets), passes zero secrets
  # in CLI argv, and retries transient ACR pull / RBAC / DNS propagation failures.
  upsert_aca_workload_arm() {
    local app_name="$1" image="$2" uami_id="$3" ext_ingress="$4" target_port="$5" \
      min_rep="$6" max_rep="$7" cpu="$8" mem="$9" comp_tag="${10}"
    shift 10
    local -a env_pairs=("$@")
    local extra_uami_json='{}'
    if [[ "$comp_tag" == "core" ]]; then extra_uami_json="$(core_extra_uami_json)"; fi
    local app_uri="${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${app_name}?api-version=2025-01-01"
    local list_secrets_uri="${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${app_name}/listSecrets?api-version=2025-01-01"
    local existing_secrets='[]'
    if az containerapp show -g "$RG" -n "$app_name" >/dev/null 2>&1; then
      existing_secrets="$(az rest --method POST --uri "$list_secrets_uri" --query 'value' -o json 2>/dev/null || echo '[]')"
      jq -e 'type == "array"' <<<"$existing_secrets" >/dev/null 2>&1 || existing_secrets='[]'
      existing_secrets="$(fdai_kv_strip_ref_values <<<"$existing_secrets")"
    fi
    local env_json
    env_json="$(printf '%s\n' "${env_pairs[@]}" | jq -Rsc '
      [split("\n")[] | select(length > 0) | (index("=")) as $i |
        {name: .[:$i], value: .[$i+1:]} |
        if (.value | startswith("secretref:"))
        then {name, secretRef: (.value | ltrimstr("secretref:"))} else . end]')"
    local put_json
    put_json="$(mktemp /tmp/.fdai-aca-app-put-XXXXXX.json)"
    TEMP_FILES+=("$put_json")
    jq -n \
      --arg loc "$REGION" \
      --arg envId "$ENV_ID" \
      --arg uamiId "$uami_id" \
      --argjson extraUami "$extra_uami_json" \
      --arg reg "$ACR_LOGIN" \
      --arg appName "$app_name" \
      --arg img "$image" \
      --argjson ext "$ext_ingress" \
      --argjson port "$target_port" \
      --argjson minRep "$min_rep" \
      --argjson maxRep "$max_rep" \
      --argjson cpu "$cpu" \
      --arg mem "$mem" \
      --argjson existingSecrets "$existing_secrets" \
      --argjson newSecrets "$ACA_UPSERT_SECRETS_JSON" \
      --argjson envVars "$env_json" \
      --argjson tags "$(az_tags_json_for_component "$comp_tag")" \
      '($newSecrets | map(.name)) as $replaceNames
      | ($existingSecrets | map(select(.name as $n | ($replaceNames | index($n)) == null))) as $preserved
      | ({
        location: $loc,
        identity: { type: "UserAssigned", userAssignedIdentities: ({ ($uamiId): {} } + $extraUami) },
        properties: {
          managedEnvironmentId: $envId,
          configuration: {
            activeRevisionsMode: "Single",
            ingress: { external: $ext, targetPort: $port, allowInsecure: false },
            registries: [{ server: $reg, identity: $uamiId }],
            secrets: ($preserved + $newSecrets)
          },
          template: {
            scale: { minReplicas: $minRep, maxReplicas: $maxRep },
            containers: [{
              name: $appName,
              image: $img,
              resources: { cpu: $cpu, memory: $mem },
              env: $envVars
            }]
          }
        }
      } + (if ($tags | length) > 0 then { tags: $tags } else {} end))' | fdai_pg_tls_aca_mount "$PG_CA_PEM" | fdai_kv_aca_mount_settings > "$put_json"
    put_aca_resource_with_acr_retry "$app_uri" "$put_json" "$app_name"
    rm -f "$put_json"
    wait_containerapp_provisioned "$app_name"
  }

  mount_pg_ca_on_enterprise_aca

  # Write every value before an app refers to it.
  printf '%s' "$FDAI_DB_DSN" | fdai_kv_put_secret fdai-database-url
  printf '%s' "$OPERATOR_CONTROL_TOKEN" | fdai_kv_put_secret operator-control-token
  printf '%s' "$ASSERT_KEY" | fdai_kv_put_secret easy-auth-assertion-key
  fdai_kv_ensure_settings_secret
  fdai_kv_ensure_observer_key
  mount_pg_ca_on_enterprise_aca mark
  _CONSOLE_SECRET_NAMES=(fdai-database-url easy-auth-assertion-key operator-control-token "$FDAI_KV_SETTINGS_SECRET")
  if [[ -n "${EXISTING_ENTRA_AUTH_SECRET:-}" ]]; then
    printf '%s' "$EXISTING_ENTRA_AUTH_SECRET" | fdai_kv_put_secret microsoft-provider-authentication-secret
    _CONSOLE_SECRET_NAMES+=(microsoft-provider-authentication-secret)
  fi

  if [[ -n "$LICENSING_CREDENTIAL" ]]; then
    create_profiled_core_aca "${CORE_APP_ENV[@]}"
  else
    put_core_app() {
      ACA_UPSERT_SECRETS_JSON="$(fdai_kv_ref_json "$UAMI_CORE_ID" fdai-database-url operator-control-token "$FDAI_KV_SETTINGS_SECRET" "$FDAI_KV_OBSERVER_KEY_SECRET")"
      upsert_aca_workload_arm "$CA_CORE_NAME" "$(application_image core-control-plane)" \
        "$UAMI_CORE_ID" false 8014 1 2 0.5 "1.0Gi" "core" "${CORE_APP_ENV[@]}"
    }
    # A first installation starts all apps at once. An update keeps the order Core, Operator, Console, so an
    # app that fails leaves the later ones on the old release.
    if [[ "$_ACA_WORKLOADS_EXISTED_BEFORE" -eq 0 ]]; then fdai_step_start core-app put_core_app; else put_core_app; fi
  fi

  OPERATOR_APP_ENV=(
    FDAI_EXECUTION_VENUE=deployed
    FDAI_REPO_ROOT=/app
    FDAI_OPERATOR_SERVICE_HOST=0.0.0.0
    HOST=0.0.0.0
    FDAI_OPERATOR_SERVICE_PORT=8010
    "FDAI_CORE_URL=${CORE_INTERNAL_TLS_URL}"
    "AZURE_CLIENT_ID=${UAMI_OPERATOR_CLIENT_ID}"
    "FDAI_AZURE_CLIENT_ID=${UAMI_OPERATOR_CLIENT_ID}"
    "AZURE_SUBSCRIPTION_ID=${SUB_ID}"
    "FDAI_AZURE_SUBSCRIPTION_ID=${SUB_ID}"
    "AZURE_REGION=${REGION}"
    "AZURE_RESOURCE_GROUP=${RG}"
    "AZURE_TENANT_ID=${TENANT_ID}"
    "FDAI_ENTRA_TENANT_ID=${TENANT_ID}"
    "FDAI_API_AUDIENCE=api://${APP_ID}"
    FDAI_DATABASE_URL=secretref:fdai-database-url
    FDAI_STATE_STORE_DSN=secretref:fdai-database-url
    FDAI_EASY_AUTH_ASSERTION_KEY=secretref:easy-auth-assertion-key
    FDAI_OPERATOR_CONTROL_TOKEN=secretref:operator-control-token
    "FDAI_SETTINGS_KEY_VAULT_URI=${FDAI_KV_URI}"
    "${APPI_ENV_ARGS[@]}"
    "${STENCIL_ENV_ARGS[@]}"
    "${LLM_ENV_ARGS[@]}"
    "${_TOPOLOGY_ENV_ARGS[@]}"
  )
  put_operator_app() {
    ACA_UPSERT_SECRETS_JSON="$(fdai_kv_ref_json "$UAMI_OPERATOR_ID" fdai-database-url easy-auth-assertion-key operator-control-token "$FDAI_KV_SETTINGS_SECRET")"
    upsert_aca_workload_arm "$CA_OPERATOR_NAME" "$(application_image operator-service)" \
      "$UAMI_OPERATOR_ID" false 8010 1 2 0.5 "1.0Gi" "operator-api" "${OPERATOR_APP_ENV[@]}"
  }
  if [[ "$_ACA_WORKLOADS_EXISTED_BEFORE" -eq 0 ]]; then fdai_step_start operator-app put_operator_app; else put_operator_app; fi

  mapfile -t _CORE_IMAGE_ENV_ARGS < <(jq -c '.properties.template.containers[0].env // []' <<<"${_CON_APP_JSON:-null}" | core_image_env)
  CONSOLE_APP_ENV=(
    "${_CORE_IMAGE_ENV_ARGS[@]}"
    FDAI_EXECUTION_VENUE=deployed
    FDAI_REPO_ROOT=/app
    HOME=/tmp
    XDG_CONFIG_HOME=/tmp/.config
    XDG_CACHE_HOME=/tmp/.cache
    FDAI_SITE_CAPTURE_DIR=/tmp/fdai-site-login-captures
    "FDAI_OPERATOR_URL=${OPERATOR_INTERNAL_TLS_URL}"
    "FDAI_CORE_URL=${CORE_INTERNAL_TLS_URL}"
    "AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}"
    "FDAI_AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}"
    "AZURE_SUBSCRIPTION_ID=${SUB_ID}"
    "FDAI_AZURE_SUBSCRIPTION_ID=${SUB_ID}"
    "FDAI_AZURE_SUBSCRIPTION_IDS=${SUB_ID}"
    "AZURE_REGION=${REGION}"
    "AZURE_RESOURCE_GROUP=${RG}"
    "AZURE_TENANT_ID=${TENANT_ID}"
    "FDAI_ENTRA_TENANT_ID=${TENANT_ID}"
    "FDAI_API_AUDIENCE=api://${APP_ID}"
    FDAI_CONSOLE_V1_TRUST_EASY_AUTH=1
    FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1
    FDAI_ALLOW_RUNTIME_5432_MUTATION=1
    FDAI_DATABASE_URL=secretref:fdai-database-url
    FDAI_STATE_STORE_DSN=secretref:fdai-database-url
    FDAI_EASY_AUTH_ASSERTION_KEY=secretref:easy-auth-assertion-key
    FDAI_OPERATOR_CONTROL_TOKEN=secretref:operator-control-token
    "FDAI_SETTINGS_KEY_VAULT_URI=${FDAI_KV_URI}"
    "FDAI_NETWORK_MODE=${NETWORK_MODE}"
    "${CONSOLE_ACCOUNT_ENV_ARGS[@]}"
    "${CONSOLE_MAIL_ENV_ARGS[@]}"
    "${APPI_ENV_ARGS[@]}"
    "${CONSOLE_LAW_ENV_ARGS[@]}"
    "${STENCIL_ENV_ARGS[@]}"
    "${LLM_ENV_ARGS[@]}"
  )
  put_console_app() {
    ACA_UPSERT_SECRETS_JSON="$(fdai_kv_ref_json "$UAMI_CONSOLE_ID" "${_CONSOLE_SECRET_NAMES[@]}")"
    upsert_aca_workload_arm "$CA_CONSOLE_NAME" "$(application_image console-v1)" \
      "$UAMI_CONSOLE_ID" true 5290 1 3 1.0 "2.0Gi" "console" "${CONSOLE_APP_ENV[@]}"
  }
  if [[ "$_ACA_WORKLOADS_EXISTED_BEFORE" -eq 0 ]]; then
    fdai_step_start console-app put_console_app
    fdai_step_wait
    if [[ -z "$LICENSING_CREDENTIAL" ]] && ! fdai_step_ok core-app; then put_core_app; fi
    if ! fdai_step_ok operator-app; then put_operator_app; fi
    if ! fdai_step_ok console-app; then put_console_app; fi
  else
    put_console_app
  fi
  ensure_console_address || exit 1
  unset ACA_UPSERT_SECRETS_JSON

  CORS_ORIGINS="https://${CONSOLE_FQDN}"
  REDIRECTS_JSON="[\"https://${CONSOLE_FQDN}/.auth/login/aad/callback\"]"
  if [[ -n "$CUSTOM_DOMAIN" ]]; then
    CORS_ORIGINS="https://${CUSTOM_DOMAIN},https://${CONSOLE_FQDN}"
    REDIRECTS_JSON="[\"https://${CUSTOM_DOMAIN}/.auth/login/aad/callback\",\"https://${CONSOLE_FQDN}/.auth/login/aad/callback\"]"
  fi

  _RELAY_ENV_ARGS=()
  if [[ "$OBSERVER_RELAY" == "on" ]]; then
    _RELAY_IP="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.staticIp -o tsv 2>/dev/null || true)"
    mapfile -t _RELAY_ENV_ARGS < <(observer_relay_env "${CUSTOM_DOMAIN:-$CONSOLE_FQDN}" "${_RELAY_IP:+${_RELAY_IP}/32}")
  fi
  az_retry containerapp update -g "$RG" -n "$CA_CONSOLE_NAME" \
    --set-env-vars "FDAI_CONSOLE_V1_CORS_ORIGINS=${CORS_ORIGINS}" "${_RELAY_ENV_ARGS[@]}" "${STENCIL_ENV_ARGS[@]}" -o none
  IFS=',' read -r -a _MAIL_APP_ORIGINS <<<"$CORS_ORIGINS"
  register_mail_app_origins "${_MAIL_APP_ORIGINS[@]}"

  if [[ "$NETWORK_INTERNAL" != "1" && -n "$CONSOLE_ALLOWED_CIDRS" ]]; then
    echo "[deploy-console-azure] Applying Console HTTPS ingress IP restrictions (${CONSOLE_ALLOWED_CIDRS})..."
    _cidr_idx=1
    _applied_rules=()
    IFS=',' read -r -a _cidr_arr <<<"$CONSOLE_ALLOWED_CIDRS"
    for _cidr in "${_cidr_arr[@]}"; do
      _cidr="${_cidr// /}"
      [[ -z "$_cidr" ]] && continue
      _rule_name="allow-cidr-${_cidr_idx}"
      az containerapp ingress access-restriction set -g "$RG" -n "$CA_CONSOLE_NAME" \
        --rule-name "$_rule_name" --ip-address "$_cidr" --action Allow -o none
      _applied_rules+=("$_rule_name")
      _cidr_idx=$(( _cidr_idx + 1 ))
    done
    while IFS= read -r _existing_rule; do
      [[ -z "$_existing_rule" ]] && continue
      _keep_rule=0
      for _ar in "${_applied_rules[@]}"; do
        if [[ "$_existing_rule" == "$_ar" ]]; then _keep_rule=1; break; fi
      done
      if [[ "$_keep_rule" -eq 0 ]]; then
        az containerapp ingress access-restriction remove -g "$RG" -n "$CA_CONSOLE_NAME" \
          --rule-name "$_existing_rule" -o none 2>/dev/null || true
      fi
    done < <(az containerapp ingress access-restriction list -g "$RG" -n "$CA_CONSOLE_NAME" --query "[?starts_with(name, 'allow-cidr-')].name" -o tsv 2>/dev/null || true)
  else
    _removed_stale_cidrs=0
    while IFS= read -r _existing_rule; do
      [[ -z "$_existing_rule" ]] && continue
      az containerapp ingress access-restriction remove -g "$RG" -n "$CA_CONSOLE_NAME" \
        --rule-name "$_existing_rule" -o none 2>/dev/null || true
      _removed_stale_cidrs=$(( _removed_stale_cidrs + 1 ))
    done < <(az containerapp ingress access-restriction list -g "$RG" -n "$CA_CONSOLE_NAME" --query "[?starts_with(name, 'allow-cidr-')].name" -o tsv 2>/dev/null || true)
    if [[ "$_removed_stale_cidrs" -gt 0 ]]; then
      echo "[deploy-console-azure] Cleared ${_removed_stale_cidrs} stale Console HTTPS ingress IP restriction rule(s) (console_allowed_cidrs empty or mode=${NETWORK_MODE})."
    fi
  fi

  patch_entra_app "$REDIRECTS_JSON"

  ENTRA_SECRET=""
  ENTRA_SECRET_FILE_WAS_STALE=0
  # The setup page cannot set a variable in a running Hub, so the handoff text names this default file.
  FDAI_ENTRA_CLIENT_SECRET_FILE="${FDAI_ENTRA_CLIENT_SECRET_FILE:-${HOME:-}/.fdai/entra-client-secret}"
  if [[ -n "${FDAI_ENTRA_CLIENT_SECRET_FILE:-}" && -r "${FDAI_ENTRA_CLIENT_SECRET_FILE}" ]]; then
    CANDIDATE_SECRET="$(tr -d '\r\n' < "${FDAI_ENTRA_CLIENT_SECRET_FILE}")"
    _sec_rc=0
    validate_entra_client_secret "$APP_ID" "$TENANT_ID" "$CANDIDATE_SECRET" || _sec_rc=$?
    if [[ "$_sec_rc" -eq 0 ]]; then
      ENTRA_SECRET="$CANDIDATE_SECRET"
    elif [[ "$_sec_rc" -eq 2 ]]; then
      echo "[deploy-console-azure] WARN: Could not reach Entra token endpoint to validate FDAI_ENTRA_CLIENT_SECRET_FILE (network error); retaining provided secret without marking it stale." >&2
      ENTRA_SECRET="$CANDIDATE_SECRET"
    else
      ENTRA_SECRET_FILE_WAS_STALE=1
      echo "[deploy-console-azure] WARN: Secret in FDAI_ENTRA_CLIENT_SECRET_FILE failed Entra OAuth2 validation for appId=${APP_ID} (stale/mismatched secret); attempting refresh or handoff." >&2
    fi
    unset CANDIDATE_SECRET
  fi
  if [[ -z "$ENTRA_SECRET" && -n "${EXISTING_ENTRA_AUTH_SECRET:-}" ]]; then
    _sec_rc=0
    validate_entra_client_secret "$APP_ID" "$TENANT_ID" "$EXISTING_ENTRA_AUTH_SECRET" || _sec_rc=$?
    if [[ "$_sec_rc" -eq 0 ]]; then
      echo "[deploy-console-azure] Preserving existing validated ACA secret 'microsoft-provider-authentication-secret' on ${CA_CONSOLE_NAME} (idempotent rerun without Entra Graph secret reset)."
      ENTRA_SECRET="$EXISTING_ENTRA_AUTH_SECRET"
    elif [[ "$_sec_rc" -eq 2 ]]; then
      echo "[deploy-console-azure] WARN: Could not reach Entra token endpoint to validate existing Easy Auth secret (network error); preserving existing secret." >&2
      ENTRA_SECRET="$EXISTING_ENTRA_AUTH_SECRET"
    else
      echo "[deploy-console-azure] WARN: Existing ACA secret 'microsoft-provider-authentication-secret' on ${CA_CONSOLE_NAME} failed Entra OAuth2 validation for appId=${APP_ID}; rotating credential." >&2
    fi
  fi
  if [[ -z "$ENTRA_SECRET" ]]; then
    ENTRA_SECRET_RC=1
    # Keep stderr out of the captured value: az prints a "credentials that you must protect"
    # WARNING on success, and merging it would store warning text + password as the Easy Auth
    # client secret (AADSTS7000215 on every login callback).
    _cred_err_file="$(mktemp /tmp/.fdai-cred-reset-err-XXXXXX)"
    TEMP_FILES+=("$_cred_err_file")
    for _cred_attempt in 1 2 3 4 5; do
      set +e
      ENTRA_SECRET="$(az ad app credential reset --id "$APP_ID" --append --display-name "aca-easy-auth-${REGION}" --years 1 --query password -o tsv 2>"$_cred_err_file")"
      ENTRA_SECRET_RC=$?
      set -e
      ENTRA_SECRET="${ENTRA_SECRET%$'\r'}"
      if [[ "$ENTRA_SECRET_RC" -eq 0 && -n "$ENTRA_SECRET" ]]; then
        break
      fi
      ENTRA_SECRET="$(cat "$_cred_err_file" 2>/dev/null || true)"
      [[ "$ENTRA_SECRET_RC" -eq 0 ]] && ENTRA_SECRET_RC=1
      if [[ "$ENTRA_SECRET" == *"concurrent requests"* || "$ENTRA_SECRET" == *"TooManyRequests"* || "$ENTRA_SECRET" == *"throttl"* ]]; then
        echo "[deploy-console-azure] Waiting for transient Microsoft Graph concurrency before retrying credential reset (attempt ${_cred_attempt}/5)..." >&2
        sleep 4
        continue
      fi
      break
    done
    if [[ "$ENTRA_SECRET_RC" -ne 0 || -z "$ENTRA_SECRET" ]]; then
      SIGNED_IN_OID="$(az ad signed-in-user show --query id -o tsv 2>/dev/null || true)"
      OWNER_TARGET="${SIGNED_IN_OID:-${DEPLOYER_PRINCIPAL_OID:-${DEPLOYER_OID:-<CONTRIBUTOR_USER_OBJECT_ID>}}}"
      if [[ "$ENTRA_SECRET_FILE_WAS_STALE" -eq 1 ]]; then
        echo "ERROR: FDAI_ENTRA_CLIENT_SECRET_FILE contains a stale/mismatched secret for Entra app ${APP_ID} (AADSTS7000215) and automatic credential reset failed: ${ENTRA_SECRET}" >&2
      else
        echo "ERROR: Entra ID app credential reset failed (${APP_ID}): ${ENTRA_SECRET}" >&2
      fi
      if [[ "$DEPLOYER_IS_MANAGED_IDENTITY" -eq 1 ]]; then
        cat >&2 <<ENTRA_OWNER_HANDOFF_MI_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator:
# Option A: Create an Easy Auth client secret on the Entra app and save it on the VM as ~/.fdai/entra-client-secret, then click Verify & Resume in /setup.
# To save the secret on the VM, run this there, paste the secret, then press Enter and Ctrl+D: ( umask 077; cat > ~/.fdai/entra-client-secret )
az ad app credential reset --id "${APP_ID}" --append --display-name "aca-easy-auth-${REGION}" --years 1 --query password -o tsv
# Option B: Grant this VM Managed Identity (${OWNER_TARGET}) App Owner + Microsoft Graph Application.ReadWrite.OwnedBy, then click Verify & Resume in /setup:
az ad app owner add --id "${APP_ID}" --owner-object-id "${OWNER_TARGET}"
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_OWNER_HANDOFF_MI_EOF
      else
        cat >&2 <<ENTRA_OWNER_HANDOFF_EOF
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---
# Run as Entra Application Administrator or Cloud Application Administrator (NOT Azure RBAC-only Admin), then click Verify & Resume in /setup:
az ad signed-in-user show --query "{user:userPrincipalName,id:id}" -o table
az ad app owner add --id "${APP_ID}" --owner-object-id "${OWNER_TARGET}"
--- FDAI_PRIVILEGED_HANDOFF_END ---
ENTRA_OWNER_HANDOFF_EOF
      fi
      exit 1
    fi
    if [[ -n "${FDAI_ENTRA_CLIENT_SECRET_FILE:-}" && -w "${FDAI_ENTRA_CLIENT_SECRET_FILE}" ]]; then
      (umask 077 && printf '%s\n' "$ENTRA_SECRET" > "${FDAI_ENTRA_CLIENT_SECRET_FILE}") 2>/dev/null || true
    fi
    _new_secret_valid=0
    for _sec_wait in 1 2 3 4 5 6 7 8 9 10; do
      if validate_entra_client_secret "$APP_ID" "$TENANT_ID" "$ENTRA_SECRET"; then
        _new_secret_valid=1
        break
      fi
      sleep 3
    done
    rm -f "$_cred_err_file"
    if [[ "$_new_secret_valid" -ne 1 ]]; then
      echo "[deploy-console-azure] WARN: newly created Easy Auth client secret for appId=${APP_ID} did not validate within 30s (Entra propagation); Console login may fail until it propagates." >&2
    fi
  fi
  # Store the Entra client secret in Key Vault and refer to it from the console app.
  printf '%s' "$ENTRA_SECRET" | fdai_kv_put_secret microsoft-provider-authentication-secret
  _con_list_secrets_url="${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CONSOLE_NAME}/listSecrets?api-version=2025-01-01"
  if ! _con_existing_secrets="$(az rest --method POST --uri "$_con_list_secrets_url" --query 'value' -o json 2>/dev/null)" || ! jq -e 'type == "array"' <<<"$_con_existing_secrets" >/dev/null 2>&1; then
    echo "ERROR: could not read existing secrets on '${CA_CONSOLE_NAME}' via listSecrets before upserting Easy Auth secret." >&2
    exit 1
  fi
  fdai_aca_patch_secrets "/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CONSOLE_NAME}" \
    "$(fdai_kv_strip_ref_values <<<"$_con_existing_secrets" \
      | jq -c --argjson add "$(fdai_kv_ref_json "$UAMI_CONSOLE_ID" microsoft-provider-authentication-secret)" \
        '[.[] | select(.name != "microsoft-provider-authentication-secret")] + $add')"
  unset _con_existing_secrets ENTRA_SECRET EXISTING_ENTRA_AUTH_SECRET ASSERT_KEY OPERATOR_CONTROL_TOKEN FDAI_DB_DSN
  # The PATCH is applied asynchronously; an authConfigs PUT that references the secret before it
  # lands fails with AuthConfigSecretRefNotFound. Wait for provisioning and the secret name.
  wait_containerapp_provisioned "$CA_CONSOLE_NAME"
  _auth_secret_ready=0
  for _auth_secret_wait in $(seq 1 24); do
    if az rest --method POST --uri "$_con_list_secrets_url" --query 'value[].name' -o tsv 2>/dev/null \
      | grep -qx 'microsoft-provider-authentication-secret'; then
      _auth_secret_ready=1
      break
    fi
    sleep 5
  done
  if [[ "$_auth_secret_ready" -ne 1 ]]; then
    echo "ERROR: secret 'microsoft-provider-authentication-secret' did not appear on '${CA_CONSOLE_NAME}' within 120s after upsert; resume the workloads_verify stage." >&2
    exit 1
  fi

  _AUTH_OPEN_PATHS=(/healthz /readyz "$FDAI_MAIL_APPROVAL_PATH" "${FDAI_CONSOLE_ICON_PATHS[@]}")
  [[ "$OBSERVER_RELAY" != "on" ]] || _AUTH_OPEN_PATHS+=("${FDAI_OBSERVER_PATHS[@]}")
  AUTH_CFG="$(mktemp /tmp/.fdai-auth-XXXXXX.json)"
  TEMP_FILES+=("$AUTH_CFG")
  cat > "$AUTH_CFG" <<AUTH_EOF
{
  "properties": {
    "platform": { "enabled": true },
    "globalValidation": {
      "unauthenticatedClientAction": "RedirectToLoginPage",
      "redirectToProvider": "azureactivedirectory",
      "excludedPaths": $(jq -cn '$ARGS.positional' --args "${_AUTH_OPEN_PATHS[@]}")
    },
    "identityProviders": {
      "azureActiveDirectory": {
        "enabled": true,
        "registration": {
          "openIdIssuer": "https://login.microsoftonline.com/${TENANT_ID}/v2.0",
          "clientId": "${APP_ID}",
          "clientSecretSettingName": "microsoft-provider-authentication-secret"
        },
        "login": { "loginParameters": ["scope=openid profile email offline_access api://${APP_ID}/access"] },
        "validation": {
          "allowedAudiences": ["${APP_ID}", "api://${APP_ID}"],
          "defaultAuthorizationPolicy": { "allowedApplications": ["${APP_ID}", "04b07795-8ddb-461a-bbee-02f9e1bf7b46"] }
        }
      }
    },
    "login": { "tokenStore": { "enabled": false }, "preserveUrlFragmentsForLogins": true }
  }
}
AUTH_EOF
  az rest --method PUT \
    --uri "${ARM_ENDPOINT}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${CA_CONSOLE_NAME}/authConfigs/current?api-version=2025-01-01" \
    --headers "Content-Type=application/json" --body "@${AUTH_CFG}" -o none
  rm -f "$AUTH_CFG"

  CONSOLE_ACTIVE_REV="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.latestRevisionName -o tsv 2>/dev/null || true)"
  if [[ -z "$CONSOLE_ACTIVE_REV" ]]; then
    CONSOLE_ACTIVE_REV="$(az containerapp revision list -g "$RG" -n "$CA_CONSOLE_NAME" --query "[?properties.active] | [0].name" -o tsv 2>/dev/null || true)"
  fi
  if [[ -n "$CONSOLE_ACTIVE_REV" ]]; then
    az containerapp revision restart -g "$RG" -n "$CA_CONSOLE_NAME" --revision "$CONSOLE_ACTIVE_REV" -o none 2>/dev/null || true
    for _rev_wait in $(seq 1 18); do
      _rev_ready="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
      _rev_run="$(az containerapp revision show -g "$RG" -n "$CA_CONSOLE_NAME" --revision "$CONSOLE_ACTIVE_REV" --query properties.runningState -o tsv 2>/dev/null || true)"
      if [[ "$_rev_ready" == "$CONSOLE_ACTIVE_REV" && "$_rev_run" == "Running" ]]; then
        break
      fi
      sleep 4
    done
  fi

  if [[ -n "$CUSTOM_DOMAIN" && -n "$DNS_RG" && -n "$DNS_ZONE" ]]; then
    if [[ "${CUSTOM_DOMAIN,,}" == "${DNS_ZONE,,}" ]]; then
      echo "ERROR: --custom-domain '${CUSTOM_DOMAIN}' is the apex of DNS zone '${DNS_ZONE}'; CNAME validation requires a subdomain (e.g. console.${DNS_ZONE})." >&2
      exit 2
    fi
    SUB_LABEL="${CUSTOM_DOMAIN%.${DNS_ZONE}}"
    if [[ "$SUB_LABEL" == "$CUSTOM_DOMAIN" || -z "$SUB_LABEL" ]]; then
      echo "ERROR: --custom-domain '${CUSTOM_DOMAIN}' must be a subdomain of --dns-zone '${DNS_ZONE}'." >&2
      exit 2
    fi
    _cur_cd_binding="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query "properties.configuration.ingress.customDomains[?name=='${CUSTOM_DOMAIN}'].bindingType | [0]" -o tsv 2>/dev/null || true)"
    if [[ "$_cur_cd_binding" == "SniEnabled" ]]; then
      echo "[deploy-console-azure] Custom domain '${CUSTOM_DOMAIN}' already bound (SniEnabled) on '${CA_CONSOLE_NAME}'; skipping DNS/hostname mutation."
    else
      VERIF_ID="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.customDomainVerificationId -o tsv)"
      az network dns record-set txt delete -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" --yes 2>/dev/null || true
      az network dns record-set txt create -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" --ttl 60 -o none
      az network dns record-set txt add-record -g "$DNS_RG" -z "$DNS_ZONE" -n "asuid.${SUB_LABEL}" -v "$VERIF_ID" -o none
      az network dns record-set cname delete -g "$DNS_RG" -z "$DNS_ZONE" -n "$SUB_LABEL" --yes 2>/dev/null || true
      az network dns record-set cname create -g "$DNS_RG" -z "$DNS_ZONE" -n "$SUB_LABEL" --ttl 60 -o none
      az network dns record-set cname set-record -g "$DNS_RG" -z "$DNS_ZONE" -n "$SUB_LABEL" -c "$CONSOLE_FQDN" -o none
      # Wait for TXT & CNAME propagation before hostname validation
      for _dns_wait in $(seq 1 12); do
        if command -v dig >/dev/null 2>&1; then
          _txt_obs="$(dig +short TXT "asuid.${CUSTOM_DOMAIN}" 2>/dev/null || true)"
          _cname_obs="$(dig +short CNAME "${CUSTOM_DOMAIN}" 2>/dev/null || true)"
          if [[ "$_txt_obs" == *"$VERIF_ID"* && "${_cname_obs,,}" == *"${CONSOLE_FQDN,,}"* ]]; then
            break
          fi
        elif [[ "$_dns_wait" -ge 3 ]]; then
          break
        fi
        sleep 5
      done
      if [[ -z "$_cur_cd_binding" ]]; then
        az containerapp hostname add -g "$RG" -n "$CA_CONSOLE_NAME" --hostname "$CUSTOM_DOMAIN" -o none
      fi
      az containerapp hostname bind -g "$RG" -n "$CA_CONSOLE_NAME" --hostname "$CUSTOM_DOMAIN" --environment "$ENV_NAME" --validation-method CNAME -o none
    fi
  fi

  if [[ "$VERIFY_LIVE" == "1" ]]; then
    require_containerapps_ready "$CA_CORE_NAME" "$CA_OPERATOR_NAME" || exit 1
    if [[ "$NETWORK_INTERNAL" == "1" ]]; then
      echo "[deploy-console-azure] Verifying Full Private ACA readiness (internal-only env + active revision + direct VNet probe if reachable)..."
      PRIV_PROV="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
      PRIV_READY="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
      PRIV_INTERNAL="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.vnetConfiguration.internal -o tsv 2>/dev/null || true)"
      if [[ "$PRIV_PROV" != "Succeeded" || -z "$PRIV_READY" || "${PRIV_INTERNAL,,}" != "true" ]]; then
        echo "ERROR: Full Private ACA readiness check failed (provisioning=${PRIV_PROV:-unknown}, ready_rev=${PRIV_READY:-none}, internal=${PRIV_INTERNAL:-false})" >&2
        exit 1
      fi
      # An answer such as 503 means that this host reaches the Console and the new revision still starts.
      for _ in $(seq 1 24); do
        H_CODE="$(curl --proto '=https' --tlsv1.2 -sS -m 5 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/healthz" 2>/dev/null || true)"
        [[ "$H_CODE" =~ ^[1-9] && "$H_CODE" != "200" ]] || break
        sleep 5
      done
      if [[ "$H_CODE" == "200" ]]; then
        echo "[deploy-console-azure] Full Private ACA verified via direct VNet HTTPS (healthz=200, revision=${PRIV_READY}, internal=true)"
      elif [[ "$H_CODE" =~ ^[1-9] ]]; then
        echo "[deploy-console-azure] WARN: the Console revision ${PRIV_READY} is ready in Azure, but /healthz still answers ${H_CODE} after 2 minutes. Open the Console in a few minutes and check its logs if this stays." >&2
      else
        echo "[deploy-console-azure] Full Private ACA ARM revision & internal-only boundary verified (revision=${PRIV_READY}, internal=true, static_ip=${ENV_STATIC_IP:-unknown}); direct HTTPS from this workstation is blocked as expected (VPN/Bastion/VNet access required)."
      fi
    else
      echo "[deploy-console-azure] Running live post-deploy health & Easy Auth boundary checks on https://${CONSOLE_FQDN}..."
      LIVE_OK=0
      LIVE_IP_RESTRICTED=0
      for _ in $(seq 1 18); do
        H_CODE="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/healthz" 2>/dev/null || echo 000)"
        R_CODE="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/readyz" 2>/dev/null || echo 000)"
        if [[ "$H_CODE" == "200" && "$R_CODE" == "200" ]]; then
          LIVE_OK=1
          break
        fi
        if [[ "$NETWORK_INTERNAL" != "1" && -n "$CONSOLE_ALLOWED_CIDRS" && "$H_CODE" == "403" ]]; then
          PRIV_PROV="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
          PRIV_READY="$(az containerapp show -g "$RG" -n "$CA_CONSOLE_NAME" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
          if [[ "$PRIV_PROV" == "Succeeded" && -n "$PRIV_READY" ]]; then
            LIVE_OK=1
            LIVE_IP_RESTRICTED=1
            break
          fi
        fi
        sleep 5
      done
      if [[ "$LIVE_OK" != "1" ]]; then
        echo "ERROR: live health verification failed (healthz=${H_CODE:-000}, readyz=${R_CODE:-000})" >&2
        exit 1
      fi
      if [[ "$LIVE_IP_RESTRICTED" == "1" ]]; then
        echo "[deploy-console-azure] Private-Backends ACA ARM revision verified (revision=${PRIV_READY}) and HTTPS IP restriction (${CONSOLE_ALLOWED_CIDRS}) actively blocked this workstation (HTTP 403) as expected."
      else
        UNAUTH_META="000"
        UNAUTH_MUT="000"
        UNAUTH_ROOT_CODE="000"
        UNAUTH_ROOT_LOC=""
        AUTH_BOUNDARY_OK=0
        for _ in $(seq 1 18); do
          UNAUTH_META="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/api/v1/meta" 2>/dev/null || echo 000)"
          UNAUTH_MUT="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -X POST -H 'Content-Type: application/json' -d '{"alert_key":"inv:probe","action":"ack"}' -o /dev/null -w '%{http_code}' "https://${CONSOLE_FQDN}/api/v1/subscription-shield/inbox-alerts/action" 2>/dev/null || echo 000)"
          # Easy Auth answers an unauthenticated browser root with a 302 to Entra, or (with
          # preserveUrlFragmentsForLogins) a 200 "Redirecting to login page" document whose script
          # calls window.location.replace('<entra authorize URL>'); non-browser clients get a 401
          # Bearer challenge whose authorization_uri is Entra. Normalize all three to 302 + location.
          _root_hdr="$(curl --proto '=https' --tlsv1.2 -sS -m 10 -D - -o /dev/null -H 'Accept: text/html' "https://${CONSOLE_FQDN}/" 2>/dev/null || true)"
          UNAUTH_ROOT_CODE="$(printf '%s' "$_root_hdr" | awk 'toupper($1) ~ /^HTTP\// {c=$2} END{print c+0}')"
          UNAUTH_ROOT_LOC="$(printf '%s' "$_root_hdr" | awk -F': ' 'tolower($1)=="location"{sub(/\r$/,"",$2); print $2; exit}')"
          if [[ "$UNAUTH_ROOT_CODE" == "401" ]]; then
            _root_challenge="$(printf '%s' "$_root_hdr" | awk 'tolower($1)=="www-authenticate:"{print; exit}')"
            if [[ "$_root_challenge" == *'authorization_uri="https://login.microsoftonline.com/'* ]]; then
              UNAUTH_ROOT_CODE="302"
              UNAUTH_ROOT_LOC="https://login.microsoftonline.com/ (401 Bearer challenge)"
            fi
          fi
          if [[ "$UNAUTH_ROOT_CODE" != "302" ]]; then
            _root_body="$(curl --proto '=https' --tlsv1.2 -sS -m 10 \
              -A 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36' \
              -H 'Accept: text/html,application/xhtml+xml' "https://${CONSOLE_FQDN}/" 2>/dev/null | head -c 4096 || true)"
            if [[ "$_root_body" == *"window.location.replace('https://login.microsoftonline.com/"* ]]; then
              UNAUTH_ROOT_CODE="302"
              UNAUTH_ROOT_LOC="https://login.microsoftonline.com/ (Easy Auth fragment-preserving redirect page)"
            fi
          fi
          if [[ "$UNAUTH_META" == "200" || "$UNAUTH_MUT" == "200" ]]; then
            echo "ERROR: fail-closed auth boundary violated: unauthenticated request succeeded (meta=${UNAUTH_META}, mut=${UNAUTH_MUT})" >&2
            exit 1
          fi
          if [[ ("$UNAUTH_META" == "302" || "$UNAUTH_META" == "401") && ("$UNAUTH_MUT" == "302" || "$UNAUTH_MUT" == "401") && "$UNAUTH_ROOT_CODE" == "302" && ( "$UNAUTH_ROOT_LOC" == *"login.microsoftonline.com"* || "$UNAUTH_ROOT_LOC" == *"/.auth/login/aad"* ) ]]; then
            AUTH_BOUNDARY_OK=1
            break
          fi
          sleep 5
        done
        if [[ "$AUTH_BOUNDARY_OK" != "1" ]]; then
          echo "ERROR: fail-closed Easy Auth boundary did not converge (meta=${UNAUTH_META}, mut=${UNAUTH_MUT}, root_http=${UNAUTH_ROOT_CODE}, root_location=${UNAUTH_ROOT_LOC:-none}; expected Easy Auth redirect to login.microsoftonline.com)" >&2
          exit 1
        fi
        echo "[deploy-console-azure] Live health & fail-closed Easy Auth verified (healthz=200, readyz=200, unauth_meta=${UNAUTH_META}, unauth_mut=${UNAUTH_MUT}, root_redirect=302->entra, entra_app_id=${APP_ID})"
      fi
    fi
  fi

  deploy_lifecycle_agent
  if ! report_install_readback; then echo "[deploy-console-azure] WARNING: Release Hub has not confirmed the installed version." >&2; fi
  fdai_installation_report_send deploy-console-azure "$RELEASE_HUB_URL" "$SUB_ID" "$RG" "$REGION" "$IMAGE_TAG" install
  _pe_json="{}"
  for _pe_pair in "pe_file:${PE_FILE_NAME:-}" "pe_acr:${PE_ACR_NAME:-}" "pe_postgres:${PE_PG_NAME:-}" "pe_key_vault:${PE_KV_NAME:-}" "pe_ai:${PE_AI_NAME:-}"; do
    _pk="${_pe_pair%%:*}"; _pn="${_pe_pair#*:}"
    if [[ -n "$_pn" ]] && _pe_cfg="$(az network private-endpoint show -g "$RG" -n "$_pn" --query '{ips:customDnsConfigs[].ipAddresses[],fqdns:customDnsConfigs[].fqdn}' -o json 2>/dev/null)"; then
      _pe_json="$(jq -cn --argjson base "$_pe_json" --arg k "$_pk" --argjson v "$_pe_cfg" '$base + {($k): $v}')"
    fi
  done
  _aca_static_ip="${ENV_STATIC_IP:-$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.staticIp -o tsv 2>/dev/null || true)}"
  _aca_domain="${ENV_DEFAULT_DOMAIN:-$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.defaultDomain -o tsv 2>/dev/null || true)}"
  _owner_handoff_json="$(entra_owner_handoff_json "${ENTRA_OWNER_ROLE_ASSIGNED:-0}" "${ENTRA_SP_OBJECT_ID:-}" "${ENTRA_REDIRECTS_JSON:-[]}")"
  _act_json="$(jq -cn \
    --arg cfqdn "${CUSTOM_DOMAIN:-$CONSOLE_FQDN}" \
    --arg adom "${_aca_domain:-}" \
    --arg asip "${_aca_static_ip:-}" \
    --arg vcidr "${VNET_CIDR:-}" \
    --arg saca "${VNET_ACA_PREFIX:-}" \
    --arg spe "${VNET_PE_PREFIX:-}" \
    --arg stype "${STORAGE_TYPE:-NfsAzureFile}" \
    --argjson pes "$_pe_json" \
    --argjson owner_handoff "$_owner_handoff_json" \
    --arg dns_link "$(fdai_net_hub_link_command "$RG" "${ENV_DEFAULT_DOMAIN:-}")" \
    '{console_fqdn:(if $cfqdn=="" then null else $cfqdn end),aca_default_domain:(if $adom=="" then null else $adom end),aca_static_ip:(if $asip=="" then null else $asip end),vnet_cidr:(if $vcidr=="" then null else $vcidr end),subnet_cidrs:(({} + (if $saca!="" then {subnet_aca:$saca} else {} end) + (if $spe!="" then {subnet_pe:$spe} else {} end))),storage_type:$stype,private_endpoints:$pes,owner_role_handoff:$owner_handoff,hub_dns_link_cli:(if $dns_link=="" then null else $dns_link end)}')"
  echo "FDAI_NETWORK_ACTUALS_JSON=${_act_json}"
  require_pg_tls_aca || exit 1
  if [[ "$NETWORK_INTERNAL" == "1" && -n "$EGRESS_MODE" ]]; then
    fdai_net_assert_public_ips "$RG" "$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.infrastructureResourceGroup -o tsv 2>/dev/null || true)" || exit 1
  fi
  if [[ "$_ACA_WORKLOADS_EXISTED_BEFORE" -eq 1 ]]; then
    emit_stage_repaired workloads_verify
  else
    emit_stage_done workloads_verify
  fi
  echo "[deploy-console-azure] READY (ACA, db=${DATABASE_MODE}, network=${NETWORK_MODE}): https://${CUSTOM_DOMAIN:-$CONSOLE_FQDN} (default=https://${CONSOLE_FQDN}, region=${REGION}, rg=${RG}, entra_app_id=${APP_ID})"
  record_installed_state
  report_run_state
  print_openai_warnings
  emit_deploy_complete "$(_fdai_console_url_aca)" aca
  exit 0
fi

# ==============================================================================
# PATH B: Azure Kubernetes Service (AKS) same-region deployment
# ==============================================================================
if ! command -v kubectl >/dev/null 2>&1; then
  echo "ERROR: kubectl is required for --runtime aks" >&2
  exit 1
fi

_AKS_INFRA_SKIPPED=0
_AKS_INFRA_EXISTED_BEFORE=0
STAGE_DRIFT_REASON=""
_AKS_INFO_JSON=""
if [[ "$_RG_FRESHLY_CREATED" -eq 0 ]]; then
  _AKS_INFO_JSON="$(az aks show -g "$RG" -n "$AKS_CLUSTER" -o json 2>/dev/null || true)"
fi
if [[ -n "$_AKS_INFO_JSON" ]]; then
  _AKS_INFRA_EXISTED_BEFORE=1
  _AKS_PROV="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.provisioningState // empty')"
  _AKS_LOC="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.location // empty')"
  _AKS_POWER="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.powerState.code // empty')"
  _AKS_OIDC_EN="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.oidcIssuerProfile.enabled // false')"
  _AKS_WI_EN="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.securityProfile.workloadIdentity.enabled // false')"
  if [[ -n "$_AKS_LOC" && "$(normalize_azure_region "$_AKS_LOC")" != "$(normalize_azure_region "$REGION")" ]]; then
    fail_immutable_drift "AKS Cluster '${AKS_CLUSTER}'" "exists in region '${_AKS_LOC}', expected '${REGION}'"
  fi
  if [[ "$_AKS_PROV" == "Failed" ]]; then
    fail_immutable_drift "AKS Cluster '${AKS_CLUSTER}'" "is in Failed provisioningState; refusing automatic deletion — inspect/delete manually and resume"
  fi
  if can_auto_skip_stage; then
    _AKS_OK=1
    if [[ "$_AKS_PROV" != "Succeeded" ]]; then
      _AKS_OK=0; STAGE_DRIFT_REASON="AKS cluster '${AKS_CLUSTER}' provisioningState='${_AKS_PROV:-unknown}'"
    elif [[ "$_AKS_POWER" == "Stopped" ]]; then
      _AKS_OK=0; STAGE_DRIFT_REASON="AKS cluster '${AKS_CLUSTER}' is Stopped"
    elif [[ "${_AKS_OIDC_EN,,}" != "true" || "${_AKS_WI_EN,,}" != "true" ]]; then
      _AKS_OK=0; STAGE_DRIFT_REASON="AKS OIDC Issuer or Workload Identity not enabled"
    elif [[ "$(jq -r '.addonProfiles.azureKeyvaultSecretsProvider.enabled // false' <<<"$_AKS_INFO_JSON")" != "true" ]]; then
      _AKS_OK=0; STAGE_DRIFT_REASON="AKS Key Vault secrets add-on not enabled"
    fi
    if [[ "$_AKS_OK" -eq 1 && "$NETWORK_MODE" != "public" ]]; then
      AKS_VNET_NAME="$RESOLVED_VNET_NAME"
      _ex_aks_snet="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.agentPoolProfiles[0].vnetSubnetId // empty')"
      if [[ -n "$_ex_aks_snet" && "$_ex_aks_snet" == *"/virtualNetworks/"*"/subnets/"* ]]; then
        _tmp_vnet="${_ex_aks_snet#*/virtualNetworks/}"
        AKS_VNET_NAME="${_tmp_vnet%%/subnets/*}"
      fi
      if ! az network vnet subnet show -g "$RG" --vnet-name "$AKS_VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
        _AKS_OK=0; STAGE_DRIFT_REASON="PE subnet '${SUBNET_PE}' missing in AKS VNet '${AKS_VNET_NAME}'"
      elif ! verify_private_endpoint_and_dns "privatelink.azurecr.io" "registry" "$ACR_ID" "$PE_ACR_NAME" "$AKS_VNET_NAME" \
        || [[ "$(az acr show -g "$ACR_RG" -n "$ACR_NAME" --query publicNetworkAccess -o tsv 2>/dev/null || echo Enabled)" != "Disabled" ]]; then
        _AKS_OK=0; STAGE_DRIFT_REASON="${STAGE_DRIFT_REASON:-ACR Private Endpoint/DNS or publicNetworkAccess=Disabled drift}"
      elif ! verify_private_endpoint_and_dns "$(fdai_kv_private_dns_zone)" "vault" "$FDAI_KV_ID" "$PE_KV_NAME" "$AKS_VNET_NAME"; then
        _AKS_OK=0
      elif openai_endpoint_needed && ! verify_private_endpoint_and_dns "$(openai_private_dns_zone)" "account" "$OAI_ID" "$PE_AI_NAME" "$AKS_VNET_NAME"; then
        _AKS_OK=0
      elif [[ "$DATABASE_MODE" == "managed" && -n "$PRIVATE_PG_ID" ]]; then
        if ! verify_private_endpoint_and_dns "privatelink.${PG_DNS_SUFFIX}" "postgresqlServer" "$PRIVATE_PG_ID" "$PE_PG_NAME" "$AKS_VNET_NAME"; then
          _AKS_OK=0
        fi
      fi
    fi
    if [[ "$_AKS_OK" -eq 1 ]]; then
      if [[ -n "$LICENSING_PROFILE_DIR" ]]; then
        KUBECONFIG="$(mktemp)"
        TEMP_FILES+=("$KUBECONFIG")
        export KUBECONFIG
        az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --file "$KUBECONFIG" --overwrite-existing >/dev/null
      else
        az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --overwrite-existing >/dev/null
      fi
      AKS_OIDC_ISSUER="$(printf '%s' "$_AKS_INFO_JSON" | jq -r '.oidcIssuerProfile.issuerUrl // empty')"
      if ! kubectl get namespace "$K8S_NAMESPACE" >/dev/null 2>&1; then
        _AKS_OK=0; STAGE_DRIFT_REASON="Kubernetes namespace '${K8S_NAMESPACE}' missing"
      elif [[ "$DATABASE_MODE" == "self-hosted" ]]; then
        EXISTING_AKS_PG_PW="$(fdai_kv_aks_secret_value "$K8S_NAMESPACE" fdai-kv-postgres POSTGRES_PASSWORD || true)"
        _AKS_PG_READY_REPS="$(kubectl -n "$K8S_NAMESPACE" get statefulset fdai-postgres -o jsonpath='{.status.readyReplicas}' 2>/dev/null || echo 0)"
        PG_TLS_PEM="$(fdai_kv_aks_secret_value "$K8S_NAMESPACE" fdai-kv-postgres-tls FDAI_PG_SERVER_TLS || true)"
        if [[ -z "$PG_TLS_PEM" ]] || ! fdai_pg_tls_usable "$PG_TLS_PEM" "$AKS_PG_HOST"; then
          _AKS_OK=0; STAGE_DRIFT_REASON="TLS certificate of the AKS self-hosted Postgres missing or about to expire"
        elif [[ -n "$EXISTING_AKS_PG_PW" && "${_AKS_PG_READY_REPS:-0}" =~ ^[1-9][0-9]*$ ]]; then
          PG_CA_PEM="$(fdai_pg_tls_ca "$PG_TLS_PEM")"
          FDAI_DB_DSN="$(fdai_pg_tls_dsn "$PG_USER" "$EXISTING_AKS_PG_PW" "$AKS_PG_HOST" "$PG_DB")"
          unset EXISTING_AKS_PG_PW
          _DB_PREEXISTED=1
        else
          _AKS_OK=0; STAGE_DRIFT_REASON="AKS self-hosted Postgres not ready or its password not read from Key Vault"
        fi
        unset PG_TLS_PEM
      fi
    fi
    if [[ "$_AKS_OK" -eq 1 ]]; then
      _AKS_INFRA_SKIPPED=1
      echo "[deploy-console-azure] Skipping stage runtime_infra (verified: AKS cluster '${AKS_CLUSTER}' Succeeded/Running, OIDC/WI, namespace, and DB runtime healthy)."
      emit_stage_skipped runtime_infra
    fi
  fi
fi

if [[ "$_AKS_INFRA_SKIPPED" -eq 0 ]]; then
if [[ "$_AKS_INFRA_EXISTED_BEFORE" -eq 1 && -n "$STAGE_DRIFT_REASON" ]]; then
  report_stage_drift runtime_infra
fi
emit_stage_start runtime_infra
fdai_net_probe_finish || exit 1
if [[ "$_AKS_INFRA_EXISTED_BEFORE" -eq 1 && "${_AKS_POWER:-}" == "Stopped" ]]; then
  echo "[deploy-console-azure] Repair: starting stopped AKS cluster '${AKS_CLUSTER}'..."
  az aks start -g "$RG" -n "$AKS_CLUSTER" -o none
fi
AKS_VNET_NAME="$RESOLVED_VNET_NAME"
_EXISTING_AKS_SUBNET_ID="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query 'agentPoolProfiles[0].vnetSubnetId' -o tsv 2>/dev/null || true)"
if [[ -n "$_EXISTING_AKS_SUBNET_ID" && "$_EXISTING_AKS_SUBNET_ID" == *"/virtualNetworks/"*"/subnets/"* ]]; then
  _tmp_vnet="${_EXISTING_AKS_SUBNET_ID#*/virtualNetworks/}"
  AKS_VNET_NAME="${_tmp_vnet%%/subnets/*}"
fi
resolve_vnet_cidr "$AKS_VNET_NAME"
AKS_SUBNET_CIDR="$VNET_CIDR"
if [[ "$NETWORK_MODE" != "public" ]]; then
  if [[ -z "${VNET_AKS_PE_PREFIX:-}" ]]; then
    echo "ERROR: AKS private mode requires VNet CIDR /24 or larger to carve AKS + PE subnets (got '${VNET_CIDR}')" >&2
    exit 2
  fi
  AKS_SUBNET_CIDR="$VNET_AKS_PREFIX"
fi
AKS_NSG_ID="$(ensure_subnet_nsg_id "$AKS_VNET_NAME" || true)"
AKS_NSG_ARGS=()
[[ -n "$AKS_NSG_ID" ]] && AKS_NSG_ARGS=(--nsg "$AKS_NSG_ID")
if ! az network vnet show -g "$RG" -n "$AKS_VNET_NAME" >/dev/null 2>&1; then
  az_tag_args_for_component "network"
  az network vnet create -g "$RG" -n "$AKS_VNET_NAME" -l "$REGION" \
    --address-prefixes "$VNET_CIDR" \
    --subnet-name "$AKS_SUBNET_NAME" --subnet-prefixes "$AKS_SUBNET_CIDR" "${AKS_NSG_ARGS[@]}" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
elif ! az network vnet subnet show -g "$RG" --vnet-name "$AKS_VNET_NAME" -n "$AKS_SUBNET_NAME" >/dev/null 2>&1; then
  az network vnet subnet create -g "$RG" --vnet-name "$AKS_VNET_NAME" -n "$AKS_SUBNET_NAME" \
    --address-prefixes "$AKS_SUBNET_CIDR" "${AKS_NSG_ARGS[@]}" -o none
fi
if [[ "$NETWORK_MODE" != "public" ]]; then
  if ! az network vnet subnet show -g "$RG" --vnet-name "$AKS_VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
    _existing_aks_snet_cidrs="$(az network vnet subnet list -g "$RG" --vnet-name "$AKS_VNET_NAME" --query '[].addressPrefix' -o tsv 2>/dev/null || true)"
    _picked_aks_pe="$(pick_free_subnet_26_in_vnet "$VNET_CIDR" "$_existing_aks_snet_cidrs" "$VNET_AKS_PE_PREFIX" || true)"
    if [[ -n "$_picked_aks_pe" ]]; then
      VNET_AKS_PE_PREFIX="$_picked_aks_pe"
      az network vnet subnet create -g "$RG" --vnet-name "$AKS_VNET_NAME" -n "$SUBNET_PE" \
        --address-prefixes "$VNET_AKS_PE_PREFIX" --private-endpoint-network-policies Disabled "${AKS_NSG_ARGS[@]}" -o none
    else
      echo "ERROR: cannot place '${SUBNET_PE}' inside '${AKS_VNET_NAME}' (${VNET_CIDR}) without overlapping existing subnets." >&2
      exit 2
    fi
  fi
  start_private_endpoint_steps "$AKS_VNET_NAME" "$SUBNET_PE" with-registry
  fdai_step_wait
  finish_private_endpoint_steps "$AKS_VNET_NAME" "$SUBNET_PE"
  lock_acr_private_endpoint "$AKS_VNET_NAME" "$SUBNET_PE"
fi
if ! az aks show -g "$RG" -n "$AKS_CLUSTER" >/dev/null 2>&1; then
  if [[ -z "$AKS_VM_SIZE" ]]; then
    AKS_VM_SIZE="$(fdai_plan_aks_vm_size "$SUB_ID" "$REGION")" || AKS_VM_SIZE=""
    if [[ -z "$AKS_VM_SIZE" ]]; then
      AKS_VM_SIZE="Standard_D2ds_v5"
      echo "[deploy-console-azure] NOTE: none of the usual node sizes could be confirmed for this subscription in ${REGION}. Listing sizes needs Reader on the subscription. Trying ${AKS_VM_SIZE}; if Azure rejects it, rerun with --aks-vm-size and a size that Azure lists as available." >&2
    fi
  fi
  AKS_SUBNET_ID="$(az network vnet subnet show -g "$RG" --vnet-name "$AKS_VNET_NAME" -n "$AKS_SUBNET_NAME" --query id -o tsv)"
  AKS_SERVICE_CIDR="10.43.0.0/24"
  AKS_DNS_SERVICE_IP="10.43.0.10"
  if cidrs_overlap "$VNET_CIDR" "$AKS_SERVICE_CIDR"; then
    AKS_SERVICE_CIDR="10.243.0.0/24"
    AKS_DNS_SERVICE_IP="10.243.0.10"
  fi
  AKS_POD_CIDR="10.44.0.0/16"
  if cidrs_overlap "$VNET_CIDR" "$AKS_POD_CIDR"; then
    AKS_POD_CIDR="10.244.0.0/16"
  fi
  AKS_PRIVATE_ARGS=()
  if [[ "$NETWORK_MODE" == "full-private" ]]; then
    AKS_PRIVATE_ARGS=(--enable-private-cluster)
    if [[ "$PRIVATE_DNS_MODE" == "existing" && -n "$PRIVATE_DNS_RG" ]]; then
      AKS_PRIV_ZONE_ID="$(az network private-dns zone show -g "$PRIVATE_DNS_RG" -n "privatelink.${REGION}.azmk8s.io" --query id -o tsv 2>/dev/null || true)"
      if [[ -n "$AKS_PRIV_ZONE_ID" ]]; then
        AKS_PRIVATE_ARGS+=(--private-dns-zone "$AKS_PRIV_ZONE_ID")
      else
        echo "[deploy-console-azure] NOTE: privatelink.${REGION}.azmk8s.io not found in '${PRIVATE_DNS_RG}'; AKS will use Azure-managed system Private DNS zone." >&2
      fi
    fi
  fi
  case "$EGRESS_MODE" in
    udr) AKS_PRIVATE_ARGS+=(--outbound-type userDefinedRouting) ;;
    nat) AKS_PRIVATE_ARGS+=(--outbound-type userAssignedNATGateway) ;;
  esac
  AKS_LAW_ID=""
  if [[ -n "${LAW_NAME:-}" ]]; then
    if ! az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" >/dev/null 2>&1; then
      echo "[deploy-console-azure] Creating Log Analytics Workspace ${LAW_NAME} for AKS Container Insights (${REGION}, retention=${LAW_RETENTION_DAYS}d, quota=${LAW_DAILY_QUOTA_GB}GB/day)..."
      az_tag_args_for_component "observability"
      AKS_LAW_NET_ARGS=()
      if [[ "${PRIVATE_LAW_ACCESS:-0}" == "1" ]]; then
        AKS_LAW_NET_ARGS=(--ingestion-access Disabled --query-access Disabled)
      fi
      az monitor log-analytics workspace create -g "$RG" -n "$LAW_NAME" -l "$REGION" \
        --retention-time "$LAW_RETENTION_DAYS" --quota "$LAW_DAILY_QUOTA_GB" \
        "${AKS_LAW_NET_ARGS[@]}" "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
    fi
    AKS_LAW_ID="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query id -o tsv 2>/dev/null || true)"
    if [[ -n "${APPI_NAME:-}" && -n "$AKS_LAW_ID" ]]; then
      if az monitor app-insights component show -g "$RG" --app "$APPI_NAME" >/dev/null 2>&1; then
        APPI_CONN_STR="$(az monitor app-insights component show -g "$RG" --app "$APPI_NAME" --query connectionString -o tsv 2>/dev/null || true)"
      else
        az_tag_args_for_component "observability"
        set +e
        _aks_appi_out="$(az monitor app-insights component create -g "$RG" --app "$APPI_NAME" -l "$REGION" \
          --workspace "$AKS_LAW_ID" \
          "${AZ_COMP_TAG_CLI_ARGS[@]}" --query connectionString -o tsv 2>&1)"
        _aks_appi_rc=$?
        set -e
        if [[ "$_aks_appi_rc" -eq 0 ]]; then
          APPI_CONN_STR="$_aks_appi_out"
        else
          echo "[deploy-console-azure] WARN: Application Insights '${APPI_NAME}' creation skipped (${_aks_appi_out%%$'\n'*})." >&2
          APPI_CONN_STR=""
        fi
      fi
    fi
  fi
  AKS_ADDONS_ARGS=(--enable-addons "azure-policy,azure-keyvault-secrets-provider")
  if [[ -n "$AKS_LAW_ID" ]]; then
    AKS_ADDONS_ARGS=(--enable-addons "azure-policy,monitoring,azure-keyvault-secrets-provider" --workspace-resource-id "$AKS_LAW_ID")
  fi
  AKS_AUTH_ARGS=()
  if [[ "${AKS_DISABLE_LOCAL_ACCOUNTS:-0}" == "1" ]]; then
    AKS_AUTH_ARGS=(--enable-aad --enable-azure-rbac --disable-local-accounts)
  fi
  echo "[deploy-console-azure] Creating AKS cluster ${AKS_CLUSTER} in ${REGION} (nodes=${AKS_NODE_COUNT}, nodepool=${AKS_NODEPOOL_NAME}, node_rg=${AKS_NODE_RG}, vm=${AKS_VM_SIZE}, vnet=${AKS_VNET_NAME} ${VNET_CIDR}, aks_subnet=${AKS_SUBNET_CIDR}, network=${NETWORK_MODE}, svc=${AKS_SERVICE_CIDR}, pod=${AKS_POD_CIDR})..."
  # Azure CNI Overlay + Cilium keeps pod IPs out of the VNet so a /24 VNet fits
  # and stays compatible with AKS NetworkPolicy (Azure NPM rejects overlay mode).
  # Create AKS without `--attach-acr` so RG-scoped Contributor / UAMI identities
  # lacking Microsoft.Authorization/roleAssignments/write do not fail cluster creation;
  # AcrPull for kubeletidentity is reconciled via ensure_role_assignment_with_readback below.
  az_tag_args_for_component "aks"
  az aks create -g "$RG" -n "$AKS_CLUSTER" -l "$REGION" \
    --node-resource-group "$AKS_NODE_RG" \
    --nodepool-name "$AKS_NODEPOOL_NAME" \
    --vnet-subnet-id "$AKS_SUBNET_ID" \
    --network-plugin azure \
    --network-plugin-mode overlay \
    --network-dataplane cilium \
    --network-policy cilium \
    --service-cidr "$AKS_SERVICE_CIDR" \
    --dns-service-ip "$AKS_DNS_SERVICE_IP" \
    --pod-cidr "$AKS_POD_CIDR" \
    --node-count "$AKS_NODE_COUNT" \
    --node-vm-size "$AKS_VM_SIZE" \
    --enable-oidc-issuer \
    --enable-workload-identity \
    --auto-upgrade-channel patch \
    --node-os-upgrade-channel NodeImage \
    "${AKS_ADDONS_ARGS[@]}" \
    "${AKS_PRIVATE_ARGS[@]}" \
    "${AKS_AUTH_ARGS[@]}" \
    --generate-ssh-keys \
    "${AZ_COMP_TAG_CLI_ARGS[@]}" \
    -o none
  reconcile_resource_tags_best_effort "/subscriptions/${SUB_ID}/resourceGroups/${AKS_NODE_RG}" "aks-nodes"
fi

AKS_KUBELET_OID="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query 'identityProfile.kubeletidentity.objectId' -o tsv 2>/dev/null || true)"
if [[ -n "$AKS_KUBELET_OID" ]]; then
  ensure_role_assignment_with_readback "$AKS_KUBELET_OID" "AcrPull" "$ACR_ID" "aks-kubelet"
fi

if [[ -n "$LICENSING_PROFILE_DIR" ]]; then
  KUBECONFIG="$(mktemp)"
  TEMP_FILES+=("$KUBECONFIG")
  export KUBECONFIG
  az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --file "$KUBECONFIG" --overwrite-existing >/dev/null
else
  az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --overwrite-existing >/dev/null
fi
AKS_OIDC_ISSUER="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query oidcIssuerProfile.issuerUrl -o tsv)"

if [[ "$NETWORK_MODE" == "full-private" ]]; then
  _aks_zone="$(az network private-dns zone list -g "$AKS_NODE_RG" --query "[?ends_with(name, '.azmk8s.io')].name | [0]" -o tsv 2>/dev/null || true)"
  [[ -n "$_aks_zone" ]] && fdai_net_link_zone_to_hub "$AKS_NODE_RG" "$_aks_zone"
  if ! kubectl --request-timeout=10s get namespace default >/dev/null 2>&1; then
    echo "ERROR: Private AKS API server for '${AKS_CLUSTER}' is not reachable from this workstation. Run deploy-console-azure.sh from a VNet-connected jumpbox / VPN / Bastion (or use 'az aks command invoke') where privatelink.${REGION}.azmk8s.io resolves." >&2
    exit 1
  fi
fi

kubectl create namespace "$K8S_NAMESPACE" --dry-run=client -o yaml | kubectl apply -f - >/dev/null
fdai_kv_aks_ensure_driver "$AKS_CLUSTER"

# Pods read Key Vault through these links.
fdai_kv_aks_federate "$UAMI_CONSOLE" "aks-${K8S_NAMESPACE}-console" "$AKS_OIDC_ISSUER" "$K8S_NAMESPACE" fdai-console-sa
fdai_kv_aks_federate "$UAMI_OPERATOR" "aks-${K8S_NAMESPACE}-operator" "$AKS_OIDC_ISSUER" "$K8S_NAMESPACE" fdai-operator-sa
fdai_kv_aks_federate "$UAMI_CORE" "aks-${K8S_NAMESPACE}-core" "$AKS_OIDC_ISSUER" "$K8S_NAMESPACE" fdai-core-sa
if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
  fdai_kv_aks_federate "$UAMI_CONSOLE" "aks-${K8S_NAMESPACE}-postgres" "$AKS_OIDC_ISSUER" "$K8S_NAMESPACE" fdai-postgres-sa
fi
if [[ "${#CORE_EXTRA_UAMI_IDS[@]}" -gt 0 ]]; then
  fdai_oa_federate_pool "$AKS_OIDC_ISSUER" "system:serviceaccount:${K8S_NAMESPACE}:fdai-core-sa" "aks-${K8S_NAMESPACE}-core" \
    || echo "[deploy-console-azure] WARN: some Resource Graph reader identities are not linked to the Core service account; re-run to retry." >&2
fi

kubectl -n "$K8S_NAMESPACE" apply -f - <<SA_EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-console-sa
  labels:
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: console
    fdai.io/managed: "true"
  annotations:
    azure.workload.identity/client-id: "${UAMI_CONSOLE_CLIENT_ID}"
automountServiceAccountToken: false
---
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-operator-sa
  labels:
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: operator-api
    fdai.io/managed: "true"
  annotations:
    azure.workload.identity/client-id: "${UAMI_OPERATOR_CLIENT_ID}"
automountServiceAccountToken: false
---
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-core-sa
  labels:
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: core
    fdai.io/managed: "true"
  annotations:
    azure.workload.identity/client-id: "${UAMI_CORE_CLIENT_ID}"
automountServiceAccountToken: false
SA_EOF

if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
  kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<PGSA_EOF
apiVersion: v1
kind: ServiceAccount
metadata:
  name: fdai-postgres-sa
  labels:
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: postgres
    fdai.io/managed: "true"
  annotations:
    azure.workload.identity/client-id: "${UAMI_CONSOLE_CLIENT_ID}"
PGSA_EOF
  AKS_PG_IMAGE="$PGVECTOR_PINNED_IMAGE"
  if [[ "$PREBUILT_PGVECTOR_AVAILABLE" == "1" || "$NETWORK_MODE" != "public" ]]; then
    AKS_PG_IMAGE="${ACR_LOGIN}/fdai-pgvector:pg16"
  fi
  fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-postgres "$UAMI_CONSOLE_CLIENT_ID" "$TENANT_ID" pg-password=POSTGRES_PASSWORD
  start_aks_kv_check() {
    CLEANUP_AKS_KV_CHECK=1
    fdai_kv_aks_probe_start "$K8S_NAMESPACE" fdai-kv-postgres fdai-postgres-sa "$AKS_PG_IMAGE" POSTGRES_PASSWORD \
      fdai-kv-postgres-tls FDAI_PG_SERVER_TLS
  }

  _aks_tls_rc=0
  PG_TLS_PEM="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" FDAI_PG_SERVER_TLS fdai-kv-postgres-tls)" || _aks_tls_rc=$?
  if [[ "$_aks_tls_rc" -eq 1 ]]; then
    echo "ERROR: could not read the PostgreSQL TLS certificate from Kubernetes. Resume to try again." >&2
    exit 1
  fi
  prepare_pg_tls "$PG_TLS_PEM" "$AKS_PG_HOST"
  if [[ "$PG_TLS_NEW" -eq 1 ]]; then
    printf '%s' "$PG_TLS_PEM" | fdai_kv_put_secret pg-server-tls
  fi
  fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-postgres-tls "$UAMI_CONSOLE_CLIENT_ID" "$TENANT_ID" pg-server-tls=FDAI_PG_SERVER_TLS
  fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" fdai-kv-postgres-tls FDAI_PG_SERVER_TLS "$PG_TLS_PEM"

  _aks_pw_rc=0
  PG_PW="$(fdai_kv_aks_first_value "$K8S_NAMESPACE" POSTGRES_PASSWORD fdai-kv-postgres fdai-postgres-auth)" || _aks_pw_rc=$?
  if [[ "$_aks_pw_rc" -eq 1 ]]; then
    echo "ERROR: could not read the PostgreSQL password from Kubernetes (read failure is not 'absent'; refusing to generate a new password that would not match the existing data volume)." >&2
    exit 1
  fi
  if [[ "$_aks_pw_rc" -eq 0 ]]; then
    echo "[deploy-console-azure] Reusing the existing AKS PostgreSQL password for idempotent rerun."
  elif kubectl -n "$K8S_NAMESPACE" get pvc postgres-data-fdai-postgres-0 >/dev/null 2>&1; then
    # A data volume exists and only Key Vault still has its password.
    echo "[deploy-console-azure] Reading the PostgreSQL password of the existing data volume from Key Vault..."
    if ! start_aks_kv_check || ! PG_PW="$(fdai_kv_aks_secret_value "$K8S_NAMESPACE" fdai-kv-postgres POSTGRES_PASSWORD)"; then
      echo "ERROR: the PostgreSQL data volume 'postgres-data-fdai-postgres-0' exists, but its password cannot be read from Key Vault '${FDAI_KV_NAME}' (secret pg-password). Refusing to generate a new password that would not match the existing data volume." >&2
      exit 1
    fi
  else
    PG_PW="$(generate_pg_password)"
  fi
  printf '%s' "$PG_PW" | fdai_kv_put_secret pg-password

  # Prove the Key Vault path before a running database starts to depend on it.
  _aks_pg_refs="$(kubectl -n "$K8S_NAMESPACE" get statefulset fdai-postgres -o json 2>/dev/null \
    | jq -r '[.spec.template.spec.volumes[]?.name] | join(",")' 2>/dev/null || true)"
  if [[ ( ",${_aks_pg_refs}," != *",fdai-kv-postgres,"* || ",${_aks_pg_refs}," != *",fdai-kv-postgres-tls,"* ) && "${CLEANUP_AKS_KV_CHECK:-0}" != "1" ]] \
    && kubectl -n "$K8S_NAMESPACE" get statefulset fdai-postgres >/dev/null 2>&1; then
    echo "[deploy-console-azure] Checking that AKS pods can read Key Vault before PostgreSQL moves to it..."
    start_aks_kv_check || exit 1
  fi
  kubectl -n "$K8S_NAMESPACE" create --dry-run=client -f "$ROOT/deploy_rs/k8s-postgres-statefulset.yaml" -o json \
    | jq -cs --arg image "$AKS_PG_IMAGE" --arg user "$PG_USER" --arg db "$PG_DB" \
        --arg tlsSha "$(fdai_sha256 <<<"$PG_TLS_PEM")" '
        {apiVersion:"v1", kind:"List", items: [.[] | if .kind == "List" then .items[] else . end
          | if .kind == "StatefulSet" then .spec.template.metadata.annotations["fdai.io/pg-tls-sha256"] = $tlsSha
              | .spec.template.spec.containers[0] |= (.image = $image
              | .env |= map(if .name == "POSTGRES_USER" then .value = $user elif .name == "POSTGRES_DB" then .value = $db else . end))
            else . end]}' \
    | kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null
  echo "[deploy-console-azure] Waiting for AKS self-hosted PostgreSQL StatefulSet fdai-postgres-0..."
  fdai_kv_aks_rollout "$K8S_NAMESPACE" statefulset/fdai-postgres 300s
  fdai_kv_aks_converge "$K8S_NAMESPACE" statefulset/fdai-postgres fdai-kv-postgres-tls FDAI_PG_SERVER_TLS "$PG_TLS_PEM"
  unset PG_TLS_PEM
  if [[ "${CLEANUP_AKS_KV_CHECK:-0}" == "1" ]]; then
    fdai_kv_aks_probe_stop "$K8S_NAMESPACE"
    CLEANUP_AKS_KV_CHECK=0
  fi
  fdai_kv_aks_retire_secret "$K8S_NAMESPACE" fdai-postgres-auth \
    POSTGRES_USER "$PG_USER" POSTGRES_PASSWORD "$PG_PW" POSTGRES_DB "$PG_DB"
  FDAI_DB_DSN="$(fdai_pg_tls_dsn "$PG_USER" "$PG_PW" "$AKS_PG_HOST" "$PG_DB")"
  unset PG_PW
fi
if [[ "$_AKS_INFRA_EXISTED_BEFORE" -eq 1 ]]; then
  emit_stage_repaired runtime_infra
else
  emit_stage_done runtime_infra
fi
fi
if [[ "$NETWORK_MODE" != "public" ]]; then
  restore_acr_private_if_temporarily_opened
fi

if [[ -n "$PG_CA_PEM" ]]; then
  fdai_pg_tls_aks_apply_ca "$K8S_NAMESPACE" "$PG_CA_PEM"
  mount_pg_ca_on_enterprise_aks
fi

# Key Vault holds the values; each app mounts only its own class with its own identity.
# - database URL and internal control token: Core, Operator, Console
# - Easy Auth assertion key: Operator and Console ONLY (NEVER Core)
printf '%s' "$FDAI_DB_DSN" | fdai_kv_put_secret fdai-database-url
printf '%s' "$OPERATOR_CONTROL_TOKEN" | fdai_kv_put_secret operator-control-token
printf '%s' "$ASSERT_KEY" | fdai_kv_put_secret easy-auth-assertion-key
fdai_kv_ensure_settings_secret
fdai_kv_ensure_observer_key
_K8S_DB_MAP="fdai-database-url=FDAI_DATABASE_URL,FDAI_STATE_STORE_DSN"
_K8S_TOKEN_MAP="operator-control-token=FDAI_OPERATOR_CONTROL_TOKEN"
_K8S_ASSERT_MAP="easy-auth-assertion-key=FDAI_EASY_AUTH_ASSERTION_KEY"
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-core "$UAMI_CORE_CLIENT_ID" "$TENANT_ID" "$_K8S_DB_MAP" "$_K8S_TOKEN_MAP"
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-operator "$UAMI_OPERATOR_CLIENT_ID" "$TENANT_ID" "$_K8S_DB_MAP" "$_K8S_TOKEN_MAP" "$_K8S_ASSERT_MAP"
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-console "$UAMI_CONSOLE_CLIENT_ID" "$TENANT_ID" "$_K8S_DB_MAP" "$_K8S_TOKEN_MAP" "$_K8S_ASSERT_MAP"
# A class of its own: the driver never adds a key to a Kubernetes Secret that an earlier version filled.
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-core-observers "$UAMI_CORE_CLIENT_ID" "$TENANT_ID" "${FDAI_KV_OBSERVER_KEY_SECRET}=FDAI_CONNECTOR_EDGE_HMAC_KEY"
# Entered settings secrets: a mounted file only, so no Kubernetes Secret keeps a copy.
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-settings-core "$UAMI_CORE_CLIENT_ID" "$TENANT_ID" "${FDAI_KV_SETTINGS_SECRET}="
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-settings-operator "$UAMI_OPERATOR_CLIENT_ID" "$TENANT_ID" "${FDAI_KV_SETTINGS_SECRET}="
fdai_kv_aks_apply_class "$K8S_NAMESPACE" fdai-kv-settings-console "$UAMI_CONSOLE_CLIENT_ID" "$TENANT_ID" "${FDAI_KV_SETTINGS_SECRET}="
_K8S_CORE_VALUES=(FDAI_DATABASE_URL "$FDAI_DB_DSN" FDAI_STATE_STORE_DSN "$FDAI_DB_DSN" FDAI_OPERATOR_CONTROL_TOKEN "$OPERATOR_CONTROL_TOKEN")
_K8S_AUTH_VALUES=("${_K8S_CORE_VALUES[@]}" FDAI_EASY_AUTH_ASSERTION_KEY "$ASSERT_KEY")
fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" fdai-kv-core "${_K8S_CORE_VALUES[@]}"
fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" fdai-kv-operator "${_K8S_AUTH_VALUES[@]}"
fdai_kv_aks_drop_stale_secret "$K8S_NAMESPACE" fdai-kv-console "${_K8S_AUTH_VALUES[@]}"
mount_aks_licensing

_AKS_MIG_DIGEST="$(compute_migrations_digest)"
_AKS_MIG_SKIPPED=0
if can_auto_skip_stage && [[ "$DEFER_PRIVATE_PG_MIGRATION" != "1" && "$DEFER_PUBLIC_PG_MIGRATION" != "1" ]]; then
  _AKS_CM_SHA="$(kubectl -n "$K8S_NAMESPACE" get configmap fdai-migration-state -o jsonpath='{.data.sha}' 2>/dev/null || true)"
  if [[ "$_AKS_CM_SHA" == "$_AKS_MIG_DIGEST" ]] \
    || has_migrations_verified_tag "$_AKS_MIG_DIGEST" \
    || { should_skip_stage db_migrations && [[ "$_DB_PREEXISTED" -eq 1 ]]; }; then
    _AKS_MIG_SKIPPED=1
  fi
fi
if [[ "$_AKS_MIG_SKIPPED" -eq 1 ]]; then
  echo "[deploy-console-azure] Skipping stage db_migrations (verified: AKS schema digest '${_AKS_MIG_DIGEST}' already applied)."
  apply_managed_pg_settings || true
  unset PRIVATE_PG_PW PUBLIC_PG_PW
  emit_stage_skipped db_migrations
else
emit_stage_start db_migrations
apply_managed_pg_settings || exit 1
if [[ "$DATABASE_MODE" == "self-hosted" ]]; then
  PG_MIGRATE_LOG="$(mktemp /tmp/.fdai-aks-pg-migrate-XXXXXX.log)"
  TEMP_FILES+=("$PG_MIGRATE_LOG")
  set +e
  # The pod receives the bundle on stdin and the ledger runner inline; it applies only unrecorded files.
  build_migration_sql | kubectl -n "$K8S_NAMESPACE" exec -i fdai-postgres-0 -- \
    env PGUSER="$PG_USER" PGDATABASE="$PG_DB" /bin/sh -c 'cat > /tmp/fdai-migrations.sql; '"$(fdai_ledger_migrator_cmd)" >"$PG_MIGRATE_LOG" 2>&1
  PG_EXIT=$?
  set -e
  if [[ "$PG_EXIT" -ne 0 ]] || grep -qiE "FATAL:|could not connect" "$PG_MIGRATE_LOG"; then
    echo "ERROR: AKS PostgreSQL migration failed (exit=${PG_EXIT})" >&2
    tail -n 20 "$PG_MIGRATE_LOG" >&2
    exit 1
  fi
  echo "[deploy-console-azure] AKS self-hosted PostgreSQL migrations verified (fdai-postgres:5432)"
elif [[ "$DEFER_PRIVATE_PG_MIGRATION" == "1" ]]; then
  echo "[deploy-console-azure] Running in-cluster AKS PostgreSQL migration Job against private PostgreSQL (${PG_HOST}:5432)..."
  AKS_MIG_SQL="$(mktemp /tmp/.fdai-aks-mig-XXXXXX.sql)"
  TEMP_FILES+=("$AKS_MIG_SQL")
  build_migration_sql > "$AKS_MIG_SQL"
  CLEANUP_AKS_MIGRATE_OBJECTS=1
  # `kubectl apply` keeps a copy in an annotation (256 KiB at most), which the complete bundle exceeds.
  kubectl -n "$K8S_NAMESPACE" delete configmap fdai-pg-migration-sql --ignore-not-found >/dev/null
  kubectl -n "$K8S_NAMESPACE" create configmap fdai-pg-migration-sql --from-file=migrations.sql="$AKS_MIG_SQL" >/dev/null
  kubectl -n "$K8S_NAMESPACE" delete job fdai-pg-migrate --ignore-not-found >/dev/null
  AKS_MIG_IMG="${PGVECTOR_PINNED_IMAGE}"
  if [[ "$PREBUILT_PGVECTOR_AVAILABLE" == "1" ]]; then
    AKS_MIG_IMG="${ACR_LOGIN}/fdai-pgvector:pg16"
  fi
  kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<MIGSEC_EOF
apiVersion: v1
kind: Secret
metadata:
  name: fdai-pg-migrate-secret
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
type: Opaque
stringData:
  PGPASSWORD: "${PRIVATE_PG_PW}"
MIGSEC_EOF
  # JSON string literal == valid YAML flow scalar; the ledger runner applies only unrecorded files.
  AKS_MIG_CMD_JSON="$(jq -cn --arg c "$(fdai_ledger_migrator_cmd /migrations/migrations.sql)" '$c')"
  kubectl -n "$K8S_NAMESPACE" apply -f - <<MIGJOB_EOF >/dev/null
apiVersion: batch/v1
kind: Job
metadata:
  name: fdai-pg-migrate
  labels:
    app: fdai-pg-migrator
    app.kubernetes.io/part-of: fdai
    app.kubernetes.io/component: pg-migrate
    fdai.io/managed: "true"
spec:
  backoffLimit: 2
  activeDeadlineSeconds: 300
  template:
    metadata:
      labels:
        app: fdai-pg-migrator
    spec:
      restartPolicy: Never
      securityContext:
        runAsNonRoot: true
        runAsUser: 999
        runAsGroup: 999
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: migrate
          image: ${AKS_MIG_IMG}
          command: ["/bin/sh", "-c", ${AKS_MIG_CMD_JSON}]
          securityContext:
            allowPrivilegeEscalation: false
            capabilities:
              drop: ["ALL"]
          env:
            - name: PGHOST
              value: "${PG_HOST}"
            - name: PGUSER
              value: "${PG_USER}"
            - name: PGDATABASE
              value: "${PG_DB}"
            - name: PGSSLMODE
              value: "require"
            - name: PGPASSWORD
              valueFrom:
                secretKeyRef:
                  name: fdai-pg-migrate-secret
                  key: PGPASSWORD
          volumeMounts:
            - name: sql
              mountPath: /migrations
              readOnly: true
      volumes:
        - name: sql
          configMap:
            name: fdai-pg-migration-sql
MIGJOB_EOF
  if ! kubectl -n "$K8S_NAMESPACE" wait --for=condition=complete job/fdai-pg-migrate --timeout=300s >/dev/null 2>&1; then
    echo "ERROR: AKS Private PostgreSQL migration job failed; printing job logs:" >&2
    kubectl -n "$K8S_NAMESPACE" logs job/fdai-pg-migrate >&2 2>/dev/null || true
    unset PRIVATE_PG_PW
    exit 1
  fi
  kubectl -n "$K8S_NAMESPACE" delete job fdai-pg-migrate --ignore-not-found >/dev/null
  kubectl -n "$K8S_NAMESPACE" delete configmap fdai-pg-migration-sql --ignore-not-found >/dev/null
  kubectl -n "$K8S_NAMESPACE" delete secret fdai-pg-migrate-secret --ignore-not-found >/dev/null
  CLEANUP_AKS_MIGRATE_OBJECTS=0
  unset PRIVATE_PG_PW
  echo "[deploy-console-azure] Private Managed PostgreSQL migrations verified inside AKS (${PG_HOST}:5432)"
elif [[ "$DEFER_PUBLIC_PG_MIGRATION" == "1" ]]; then
  run_public_managed_pg_migration
fi
kubectl -n "$K8S_NAMESPACE" create configmap fdai-migration-state \
  --from-literal="sha=${_AKS_MIG_DIGEST}" --dry-run=client -o yaml | kubectl apply -f - >/dev/null 2>&1 || true
stamp_migrations_verified_tag "$_AKS_MIG_DIGEST"
emit_stage_done db_migrations
fi

_AKS_WORKLOADS_EXISTED_BEFORE=0
if kubectl -n "$K8S_NAMESPACE" get deployment fdai-console-v1 >/dev/null 2>&1; then
  _AKS_WORKLOADS_EXISTED_BEFORE=1
fi
emit_stage_start workloads_verify
resolve_deferred_openai_settings

AKS_LB_SOURCE_RANGES_YAML=""
if [[ "$AKS_SERVICE_TYPE" == "LoadBalancer" && "$NETWORK_INTERNAL" != "1" && -n "$CONSOLE_ALLOWED_CIDRS" ]]; then
  AKS_LB_SOURCE_RANGES_YAML=$'  loadBalancerSourceRanges:\n'
  IFS=',' read -r -a _aks_cidr_arr <<<"$CONSOLE_ALLOWED_CIDRS"
  for _aks_cidr in "${_aks_cidr_arr[@]}"; do
    _aks_cidr="${_aks_cidr// /}"
    [[ -z "$_aks_cidr" ]] && continue
    AKS_LB_SOURCE_RANGES_YAML+=$'    - '"${_aks_cidr}"$'\n'
  done
fi

kubectl -n "$K8S_NAMESPACE" apply -f - <<SVC_EOF
apiVersion: v1
kind: Service
metadata:
  name: fdai-core-control-plane
spec:
  type: ClusterIP
  selector:
    app: fdai-core-control-plane
  ports:
    - port: 8014
      targetPort: 8014
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-operator-service
spec:
  type: ClusterIP
  selector:
    app: fdai-operator-service
  ports:
    - port: 8010
      targetPort: 8010
---
apiVersion: v1
kind: Service
metadata:
  name: fdai-console-v1
  annotations:
    service.beta.kubernetes.io/azure-load-balancer-internal: "$([[ "$NETWORK_INTERNAL" == "1" && "$AKS_SERVICE_TYPE" == "LoadBalancer" ]] && echo true || echo false)"
spec:
  type: ${AKS_SERVICE_TYPE}
${AKS_LB_SOURCE_RANGES_YAML}  selector:
    app: fdai-console-v1
  ports:
    - port: 80
      targetPort: 5290
SVC_EOF

K8S_APPI_ENVS=()
if [[ -n "${APPI_CONN_STR:-}" ]]; then
  K8S_APPI_ENVS=("APPLICATIONINSIGHTS_CONNECTION_STRING=${APPI_CONN_STR}")
fi
K8S_LAW_ENVS=()
if [[ -n "${LAW_NAME:-}" ]]; then
  _AKS_LAW_CID="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query customerId -o tsv 2>/dev/null || true)"
  if [[ -n "$_AKS_LAW_CID" && "$_AKS_LAW_CID" != "None" ]]; then
    K8S_LAW_ENVS=("FDAI_MONITOR_WORKSPACE_ID=${_AKS_LAW_CID}")
  fi
fi
K8S_PRIVATE_ENVS=("FDAI_NETWORK_MODE=${NETWORK_MODE}" "FDAI_OBSERVE_SCOPE=${OBSERVE_SCOPE}")
if [[ "$NETWORK_MODE" != "public" ]]; then
  K8S_PRIVATE_ENVS+=("FDAI_ALLOW_PRIVATE_LOG_WORKSPACES=1")
fi
if [[ -n "${OBSERVE_RGS:-}" ]]; then
  K8S_PRIVATE_ENVS+=("FDAI_OBSERVE_RGS=${OBSERVE_RGS}")
fi

if [[ -n "$ACCOUNT_ORG_NAME" && -z "$ORG_DISPLAY_NAME" ]]; then
  # Keeps the organization name that an earlier run recorded.
  ORG_DISPLAY_NAME="$(kubectl -n "$K8S_NAMESPACE" get deployment/fdai-console-v1 -o json 2>/dev/null \
    | jq -r '[.spec.template.spec.containers[0].env // [] | .[] | select(.name == "FDAI_CONSOLE_ORG_DISPLAY_NAME") | .value][0] // empty' 2>/dev/null || true)"
  [[ -z "$ORG_DISPLAY_NAME" ]] || CONSOLE_ACCOUNT_ENV_ARGS+=("FDAI_CONSOLE_ORG_DISPLAY_NAME=${ORG_DISPLAY_NAME}")
fi

if [[ "$M365_MAIL_APP" == "1" && -z "$MAIL_APP_ID" ]]; then
  # Keeps the mail app that an earlier run recorded.
  MAIL_APP_ID="$(kubectl -n "$K8S_NAMESPACE" get deployment/fdai-console-v1 -o json 2>/dev/null \
    | jq -r '[.spec.template.spec.containers[0].env // [] | .[] | select(.name == "FDAI_GRAPH_MAIL_APP_ID") | .value][0] // empty' 2>/dev/null || true)"
  [[ -z "$MAIL_APP_ID" ]] || CONSOLE_MAIL_ENV_ARGS+=("FDAI_GRAPH_MAIL_APP_ID=${MAIL_APP_ID}")
fi

# A Console that is not there yet has no earlier choice; any other read failure stops the run.
_RELAY_RECORDED="$(kubectl -n "$K8S_NAMESPACE" get deployment fdai-console-v1 --ignore-not-found -o json)" \
  || { echo "ERROR: could not read whether the installed Console accepts AKS observers. Resume to try again." >&2; exit 1; }
_CONSOLE_RECORDED_ENV="$(jq -c '.spec.template.spec.containers[0].env // []' <<<"${_RELAY_RECORDED:-null}")"
resolve_observer_relay <<<"$_CONSOLE_RECORDED_ENV"
# The operator's gateway gives the Console its address, so only --custom-domain or an earlier run knows it.
_RELAY_HOST="${CUSTOM_DOMAIN:-$(recorded_relay_host <<<"$_CONSOLE_RECORDED_ENV")}"
mapfile -t _RELAY_ENV_ARGS < <(observer_relay_env "$_RELAY_HOST")
if [[ "$OBSERVER_RELAY" == "on" && -z "$_RELAY_HOST" ]]; then
  echo "[deploy-console-azure] WARNING: the Console accepts AKS observers, but their address is unknown. Run again with --custom-domain <host name of your HTTPS gateway>." >&2
fi
mapfile -t _CORE_IMAGE_ENV_ARGS < <(core_image_env <<<"$_CONSOLE_RECORDED_ENV")

K8S_CORE_LLM_ENVS=()
K8S_CONSOLE_LLM_ENVS=(
  "${_RELAY_ENV_ARGS[@]}"
  "${_CORE_IMAGE_ENV_ARGS[@]}"
  "AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}"
  "FDAI_AZURE_CLIENT_ID=${UAMI_CONSOLE_CLIENT_ID}"
  "${CONSOLE_ACCOUNT_ENV_ARGS[@]}"
  "${CONSOLE_MAIL_ENV_ARGS[@]}"
)
K8S_OPERATOR_LLM_ENVS=(
  "AZURE_CLIENT_ID=${UAMI_OPERATOR_CLIENT_ID}"
  "FDAI_AZURE_CLIENT_ID=${UAMI_OPERATOR_CLIENT_ID}"
)
if [[ -n "$OAI_ENDPOINT" && -n "$OAI_DEPLOYMENT" ]]; then
  for _oai_kv in \
    "AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}" \
    "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}" \
    "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}" \
    "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}" \
    "LLM_MODE=azure" \
    "FDAI_NARRATOR_AUTO_SELECT=0"; do
    K8S_CORE_LLM_ENVS+=("$_oai_kv")
    K8S_CONSOLE_LLM_ENVS+=("$_oai_kv")
    K8S_OPERATOR_LLM_ENVS+=("$_oai_kv")
  done
fi

# Render each K8s Deployment manifest locally with final image, ServiceAccount, workload-identity
# label, secrets, and parity env vars before a single atomic `kubectl apply` (zero CrashLoopBackOff
# window from default template tags or missing SA/env).
render_and_apply_aks_deployment() {
  local manifest_file="$1" container_name="$2" target_image="$3" sa_name="$4" kv_class="$5"
  local settings_class="${5/#fdai-kv-/fdai-kv-settings-}"
  shift 5
  local rendered_json
  rendered_json="$(mktemp /tmp/.fdai-aks-deploy-XXXXXX.json)"
  TEMP_FILES+=("$rendered_json")
  kubectl set image --local -f "$manifest_file" "${container_name}=${target_image}" -o json \
    | jq --arg sa "$sa_name" '
        .spec.template.metadata.labels["azure.workload.identity/use"] = "true"
        | .spec.template.spec.serviceAccountName = $sa
      ' > "$rendered_json"
  local -a kv_keys=(FDAI_DATABASE_URL FDAI_STATE_STORE_DSN FDAI_OPERATOR_CONTROL_TOKEN)
  [[ "$kv_class" == "fdai-kv-core" ]] || kv_keys+=(FDAI_EASY_AUTH_ASSERTION_KEY)
  kubectl set env --local -f "$rendered_json" "$@" "FDAI_SETTINGS_SECRET_DIR=/mnt/${settings_class}" -o json \
    | fdai_kv_aks_attach "$kv_class" "${kv_keys[@]}" \
    | fdai_kv_aks_attach "$settings_class" \
    | if [[ "$kv_class" == "fdai-kv-core" ]]; then
        fdai_kv_aks_attach fdai-kv-core-observers FDAI_CONNECTOR_EDGE_HMAC_KEY
      else
        cat
      fi \
    | if [[ "$kv_class" == "fdai-kv-core" && -n "$LICENSING_CREDENTIAL" ]]; then
        fdai_kv_aks_attach fdai-kv-core-licensing FDAI_RUNTIME_INSTALLATION_CREDENTIAL FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY
      else
        cat
      fi \
    | fdai_pg_tls_aks_mount "$PG_CA_PEM" \
    | kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null
  rm -f "$rendered_json"
}

render_and_apply_aks_deployment \
  "$ROOT/deploy_rs/k8s-core-deployment.yaml" \
  "core-control-plane" \
  "$(application_image core-control-plane)" \
  "fdai-core-sa" \
  fdai-kv-core \
  FDAI_EXECUTION_VENUE=deployed \
  FDAI_SETTINGS_KEY_VAULT_URI="${FDAI_KV_URI}" \
  FDAI_EXTENDED_OBSERVERS_ENABLED=1 \
  FDAI_KUBERNETES_SUBSCRIPTION_DISCOVERY=1 \
  "${MANDATORY_MONITORING_ENV_ARGS[@]}" \
  "${K8S_PRIVATE_ENVS[@]}" \
  "${CORE_OBSERVER_ENV_ARGS[@]}" \
  "${K8S_LAW_ENVS[@]}" \
  "${K8S_APPI_ENVS[@]}" \
  "${K8S_CORE_LLM_ENVS[@]}" \
  "${CORE_MAIL_ENV_ARGS[@]}" \
  "${CORE_LICENSING_ENV[@]}" \
  FDAI_OPERATOR_URL="http://fdai-operator-service.${K8S_NAMESPACE}.svc.cluster.local:8010" \
  FDAI_ALERT_OPERATOR_URL="http://fdai-operator-service.${K8S_NAMESPACE}.svc.cluster.local:8010" \
  AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_IDS="${SUB_ID}" \
  AZURE_REGION="${REGION}" \
  AZURE_RESOURCE_GROUP="${RG}" \
  AZURE_TENANT_ID="${TENANT_ID}" \
  AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
  FDAI_AZURE_CLIENT_ID="${UAMI_CORE_CLIENT_ID}" \
  FDAI_MAINTAINERS="${DEPLOYER_OID}" \
  FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
  FDAI_API_AUDIENCE="api://${APP_ID}"

render_and_apply_aks_deployment \
  "$ROOT/deploy_rs/k8s-operator-deployment.yaml" \
  "operator" \
  "$(application_image operator-service)" \
  "fdai-operator-sa" \
  fdai-kv-operator \
  FDAI_EXECUTION_VENUE=deployed \
  FDAI_SETTINGS_KEY_VAULT_URI="${FDAI_KV_URI}" \
  FDAI_REPO_ROOT=/app \
  FDAI_OPERATOR_SERVICE_HOST=0.0.0.0 \
  HOST=0.0.0.0 \
  FDAI_OPERATOR_SERVICE_PORT=8010 \
  FDAI_CORE_URL="http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" \
  AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  AZURE_REGION="${REGION}" \
  AZURE_RESOURCE_GROUP="${RG}" \
  AZURE_TENANT_ID="${TENANT_ID}" \
  FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
  FDAI_API_AUDIENCE="api://${APP_ID}" \
  "${K8S_APPI_ENVS[@]}" \
  "${STENCIL_ENV_ARGS[@]}" \
  "${K8S_OPERATOR_LLM_ENVS[@]}"

render_and_apply_aks_deployment \
  "$ROOT/deploy_rs/k8s-console-v1-deployment.yaml" \
  "console-v1" \
  "$(application_image console-v1)" \
  "fdai-console-sa" \
  fdai-kv-console \
  FDAI_EXECUTION_VENUE=deployed \
  FDAI_SETTINGS_KEY_VAULT_URI="${FDAI_KV_URI}" \
  HOME=/tmp \
  XDG_CONFIG_HOME=/tmp/.config \
  XDG_CACHE_HOME=/tmp/.cache \
  FDAI_SITE_CAPTURE_DIR=/tmp/fdai-site-login-captures \
  FDAI_OPERATOR_URL="http://fdai-operator-service.${K8S_NAMESPACE}.svc.cluster.local:8010" \
  FDAI_CORE_URL="http://fdai-core-control-plane.${K8S_NAMESPACE}.svc.cluster.local:8014" \
  AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_ID="${SUB_ID}" \
  FDAI_AZURE_SUBSCRIPTION_IDS="${SUB_ID}" \
  AZURE_REGION="${REGION}" \
  AZURE_RESOURCE_GROUP="${RG}" \
  AZURE_TENANT_ID="${TENANT_ID}" \
  FDAI_ENTRA_TENANT_ID="${TENANT_ID}" \
  FDAI_API_AUDIENCE="api://${APP_ID}" \
  FDAI_NETWORK_MODE="${NETWORK_MODE}" \
  FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1 \
  FDAI_ALLOW_RUNTIME_5432_MUTATION=1 \
  "${K8S_LAW_ENVS[@]}" \
  "${K8S_APPI_ENVS[@]}" \
  "${STENCIL_ENV_ARGS[@]}" \
  "${K8S_CONSOLE_LLM_ENVS[@]}"

# Apply AKS baseline PDB, HPA, and NetworkPolicy per app-shape.instructions.md & runtime-deployment-profiles.md
kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<'K8S_GOV_EOF'
apiVersion: policy/v1
kind: PodDisruptionBudget
metadata:
  name: fdai-operator-pdb
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
spec:
  minAvailable: 1
  selector:
    matchLabels:
      app: fdai-operator-service
---
apiVersion: policy/v1
kind: PodDisruptionBudget
metadata:
  name: fdai-console-pdb
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
spec:
  minAvailable: 1
  selector:
    matchLabels:
      app: fdai-console-v1
---
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
metadata:
  name: fdai-operator-hpa
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
spec:
  scaleTargetRef:
    apiVersion: apps/v1
    kind: Deployment
    name: fdai-operator-service
  minReplicas: 2
  maxReplicas: 4
  metrics:
    - type: Resource
      resource:
        name: cpu
        target:
          type: Utilization
          averageUtilization: 75
---
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
metadata:
  name: fdai-console-hpa
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
spec:
  scaleTargetRef:
    apiVersion: apps/v1
    kind: Deployment
    name: fdai-console-v1
  minReplicas: 2
  maxReplicas: 4
  metrics:
    - type: Resource
      resource:
        name: cpu
        target:
          type: Utilization
          averageUtilization: 150 # of the 250m request, so it scales at 375m
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: fdai-core-ingress
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
spec:
  podSelector:
    matchLabels:
      app: fdai-core-control-plane
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector:
            matchLabels:
              app: fdai-operator-service
        - podSelector:
            matchLabels:
              app: fdai-console-v1
      ports:
        - protocol: TCP
          port: 8014
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: fdai-operator-ingress
  labels:
    app.kubernetes.io/part-of: fdai
    fdai.io/managed: "true"
spec:
  podSelector:
    matchLabels:
      app: fdai-operator-service
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector:
            matchLabels:
              app: fdai-console-v1
        - podSelector:
            matchLabels:
              app: fdai-core-control-plane
      ports:
        - protocol: TCP
          port: 8010
K8S_GOV_EOF

fdai_kv_aks_converge "$K8S_NAMESPACE" deployment/fdai-core-control-plane fdai-kv-core "${_K8S_CORE_VALUES[@]}"
fdai_kv_aks_converge "$K8S_NAMESPACE" deployment/fdai-operator-service fdai-kv-operator "${_K8S_AUTH_VALUES[@]}"
fdai_kv_aks_converge "$K8S_NAMESPACE" deployment/fdai-console-v1 fdai-kv-console "${_K8S_AUTH_VALUES[@]}"
converge_aks_licensing
# The apps now read Key Vault; remove the Secrets that an earlier version created.
fdai_kv_aks_retire_secret "$K8S_NAMESPACE" fdai-db-secret FDAI_DATABASE_URL "$FDAI_DB_DSN" FDAI_STATE_STORE_DSN "$FDAI_DB_DSN"
fdai_kv_aks_retire_secret "$K8S_NAMESPACE" fdai-easy-auth-secret FDAI_EASY_AUTH_ASSERTION_KEY "$ASSERT_KEY"
fdai_kv_aks_retire_secret "$K8S_NAMESPACE" fdai-control-token-secret FDAI_OPERATOR_CONTROL_TOKEN "$OPERATOR_CONTROL_TOKEN"
refresh_enterprise_aks_pg_clients "${_K8S_CORE_VALUES[@]}"
require_pg_tls_aks || exit 1
unset FDAI_DB_DSN ASSERT_KEY OPERATOR_CONTROL_TOKEN _K8S_CORE_VALUES _K8S_AUTH_VALUES

REDIRECT_BASE="${CUSTOM_DOMAIN:+https://${CUSTOM_DOMAIN}}"
if [[ -n "$REDIRECT_BASE" ]]; then
  patch_entra_app "[\"${REDIRECT_BASE}/oauth2/callback\"]"
else
  patch_entra_app "[]"
fi

deploy_lifecycle_agent
if ! report_install_readback; then echo "[deploy-console-azure] WARNING: Release Hub has not confirmed the installed version." >&2; fi
fdai_installation_report_send deploy-console-azure "$RELEASE_HUB_URL" "$SUB_ID" "$RG" "$REGION" "$IMAGE_TAG" install
_aks_pe_json="{}"
for _pe_pair in "pe_acr:${PE_ACR_NAME:-}" "pe_postgres:${PE_PG_NAME:-}" "pe_key_vault:${PE_KV_NAME:-}" "pe_ai:${PE_AI_NAME:-}"; do
  _pk="${_pe_pair%%:*}"; _pn="${_pe_pair#*:}"
  if [[ -n "$_pn" ]] && _pe_cfg="$(az network private-endpoint show -g "$RG" -n "$_pn" --query '{ips:customDnsConfigs[].ipAddresses[],fqdns:customDnsConfigs[].fqdn}' -o json 2>/dev/null)"; then
    _aks_pe_json="$(jq -cn --argjson base "$_aks_pe_json" --arg k "$_pk" --argjson v "$_pe_cfg" '$base + {($k): $v}')"
  fi
done
_aks_fqdn="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query fqdn -o tsv 2>/dev/null || true)"
_aks_pfqdn="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query privateFqdn -o tsv 2>/dev/null || true)"
_aks_lb_ip="$(kubectl -n "$K8S_NAMESPACE" get svc fdai-console-v1 -o jsonpath='{.status.loadBalancer.ingress[0].ip}' 2>/dev/null || true)"
_aks_owner_handoff_json="$(entra_owner_handoff_json "${ENTRA_OWNER_ROLE_ASSIGNED:-0}" "${ENTRA_SP_OBJECT_ID:-}" "${ENTRA_REDIRECTS_JSON:-[]}")"
_aks_act_json="$(jq -cn \
  --arg fqdn "${_aks_fqdn:-}" \
  --arg pfqdn "${_aks_pfqdn:-}" \
  --arg lbip "${_aks_lb_ip:-}" \
  --arg vcidr "${VNET_CIDR:-}" \
  --arg saks "${VNET_AKS_PREFIX:-}" \
  --arg spe "${VNET_AKS_PE_PREFIX:-}" \
  --argjson pes "$_aks_pe_json" \
  --argjson owner_handoff "$_aks_owner_handoff_json" \
  --arg dns_link "$(fdai_net_hub_link_command "${AKS_NODE_RG:-}" "${_aks_zone:-}")" \
  '{aks_fqdn:(if $fqdn=="" then null else $fqdn end),aks_private_fqdn:(if $pfqdn=="" then null else $pfqdn end),aks_console_lb_ip:(if $lbip=="" then null else $lbip end),vnet_cidr:(if $vcidr=="" then null else $vcidr end),subnet_cidrs:(({} + (if $saks!="" then {subnet_aks:$saks} else {} end) + (if $spe!="" then {subnet_pe:$spe} else {} end))),private_endpoints:$pes,owner_role_handoff:$owner_handoff,hub_dns_link_cli:(if $dns_link=="" then null else $dns_link end)}')"
echo "FDAI_NETWORK_ACTUALS_JSON=${_aks_act_json}"
if [[ "$NETWORK_INTERNAL" == "1" && -n "$EGRESS_MODE" ]]; then
  fdai_net_assert_public_ips "$RG" "$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query nodeResourceGroup -o tsv 2>/dev/null || true)" || exit 1
fi
if [[ "$_AKS_WORKLOADS_EXISTED_BEFORE" -eq 1 ]]; then
  emit_stage_repaired workloads_verify
else
  emit_stage_done workloads_verify
fi
echo "[deploy-console-azure] READY (AKS, db=${DATABASE_MODE}, network=${NETWORK_MODE}, service_type=${AKS_SERVICE_TYPE}): cluster=${AKS_CLUSTER} namespace=${K8S_NAMESPACE} region=${REGION}"
echo "[deploy-console-azure] NOTE: Expose fdai-console-v1 only through an HTTPS Ingress/Gateway with Entra OIDC/Easy Auth before public browser access."
record_installed_state
report_run_state
print_openai_warnings
emit_deploy_complete "$([[ -n "${CUSTOM_DOMAIN:-}" ]] && printf 'https://%s' "$CUSTOM_DOMAIN")" aks
