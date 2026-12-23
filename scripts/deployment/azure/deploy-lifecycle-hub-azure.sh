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
#     [--hub-image <registry/repo:tag-or-digest>] \
#     [--release-hub-url <https-url>] \
#     [--entra-tenant-id <uuid>] \
#     [--entra-client-id <uuid>] \
#     [--entra-operator-scope <scope>] \
#     [--entra-operator-ids <oid1,oid2>] \
#     [--bind-entra-only] \
#     [--resume-from <stage>] \
#     [--tag <key=value>] [--tags <k1=v1,k2=v2>] \
#     [--yes] [--dry-run]

set -euo pipefail
set +x
umask 077
export AZURE_EXTENSION_USE_DYNAMIC_INSTALL=yes_without_prompt

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/../../.." 2>/dev/null && pwd || pwd)"

REGION="${FDAI_BOOTSTRAP_REGION:-koreacentral}"
SUBSCRIPTION_ID=""
RG=""
DATABASE_MODE="embedded-files"
DEPLOYMENT_MODE="production"
NETWORK_MODE="public"
PRIVATE_DNS_MODE="auto"
PRIVATE_DNS_RG=""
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
UAMI_HUB_NAME=""
STORAGE_ACCOUNT=""
STORAGE_SHARE="fdai-hub-state"
PG_SERVER=""
PG_DB="fdai_hub"
ACR_NAME=""
HUB_IMAGE="${FDAI_LIFECYCLE_HUB_IMAGE:-}"
IMAGE_TAG="${FDAI_RELEASE_VERSION:-latest}"
RELEASE_HUB_URL="${FDAI_RELEASE_HUB_URL:-https://hub.msfdai.com}"
ENTRA_TENANT_ID=""
ENTRA_CLIENT_ID=""
ENTRA_OPERATOR_SCOPE=""
ENTRA_OPERATOR_IDS=""
BIND_ENTRA_ONLY=0
RESUME_FROM=""
RESUME_FROM_INDEX=0
DEPLOY_STAGE_ORDER=(providers_rg acr_images runtime_infra database workloads_verify verify)
AUTO_APPROVE=0
DRY_RUN=0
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
  local idx
  idx="$(deploy_stage_index "$1")" || return 1
  [[ "$RESUME_FROM_INDEX" -gt "$idx" ]]
}

emit_stage_start() { printf 'FDAI_STAGE_START=%s\n' "$1"; }
emit_stage_done() { printf 'FDAI_STAGE_DONE=%s\n' "$1"; }
emit_stage_skipped() { printf 'FDAI_STAGE_SKIPPED=%s\n' "$1"; }

usage() {
  sed -n '2,32p' "${BASH_SOURCE[0]}"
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
    --private-dns-mode) PRIVATE_DNS_MODE="${2,,}"; shift 2 ;;
    --private-dns-rg) PRIVATE_DNS_RG="${2:-}"; shift 2 ;;
    --allowed-cidrs|--console-allowed-cidrs) ALLOWED_CIDRS="${2:-}"; shift 2 ;;
    --vnet-name) VNET_NAME="${2:-}"; shift 2 ;;
    --vnet-cidr) VNET_CIDR="${2:-}"; shift 2 ;;
    --subnet-aca-name) SUBNET_ACA="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --subnet-pe-name) SUBNET_PE="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
    --allow-custom-naming) ALLOW_CUSTOM_NAMING=1; shift ;;
    --build-from-source) BUILD_FROM_SOURCE=1; shift ;;
    --law-name) LAW_NAME="${2:-}"; ALLOW_CUSTOM_NAMING=1; shift 2 ;;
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
    --image-tag) IMAGE_TAG="${2:-}"; shift 2 ;;
    --release-hub-url) RELEASE_HUB_URL="${2:-}"; shift 2 ;;
    --entra-tenant-id) ENTRA_TENANT_ID="${2:-}"; shift 2 ;;
    --entra-client-id) ENTRA_CLIENT_ID="${2:-}"; shift 2 ;;
    --entra-operator-scope) ENTRA_OPERATOR_SCOPE="${2:-}"; shift 2 ;;
    --entra-operator-ids) ENTRA_OPERATOR_IDS="${2:-}"; shift 2 ;;
    --bind-entra-only) BIND_ENTRA_ONLY=1; shift ;;
    --resume-from) RESUME_FROM="${2:-}"; shift 2 ;;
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

case "${PRIVATE_DNS_MODE,,}" in
  auto|existing) PRIVATE_DNS_MODE="${PRIVATE_DNS_MODE,,}" ;;
  *) die "Unsupported --private-dns-mode '${PRIVATE_DNS_MODE}'. Use 'auto' or 'existing'." ;;
esac
if [[ "$NETWORK_MODE" != "public" && "$PRIVATE_DNS_MODE" == "existing" && -z "$PRIVATE_DNS_RG" ]]; then
  die "--private-dns-mode existing requires --private-dns-rg <resource-group>."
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
[[ -z "$UAMI_HUB_NAME" ]] && UAMI_HUB_NAME="id-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$VNET_NAME" ]] && VNET_NAME="vnet-fdai-hub-${RSHORT}"
[[ -z "$STORAGE_ACCOUNT" ]] && STORAGE_ACCOUNT="$(printf 'stfdaihub%s%s' "$RSHORT" "$SUB_HASH" | tr -cd 'a-z0-9' | cut -c1-24)"
[[ -z "$PG_SERVER" ]] && PG_SERVER="psql-fdai-hub-${RSHORT}-${SUB_HASH}"
[[ -z "$ACR_NAME" ]] && ACR_NAME="$(printf 'crfdaihub%s%s' "$RSHORT" "$SUB_HASH" | tr -cd 'a-z0-9' | cut -c1-50)"

if [[ "$ALLOW_CUSTOM_NAMING" != "1" && "$BIND_ENTRA_ONLY" -ne 1 ]]; then
  [[ "${RG,,}" =~ ^rg- ]] || die "--resource-group '${RG}' must follow Microsoft CAF prefix 'rg-' (or pass --allow-custom-naming)"
  [[ "${HUB_APP_NAME,,}" =~ ^ca- ]] || die "--hub-app-name '${HUB_APP_NAME}' must follow Microsoft CAF prefix 'ca-' (or pass --allow-custom-naming)"
  [[ "${ENV_NAME,,}" =~ ^cae- ]] || die "--env-name '${ENV_NAME}' must follow Microsoft CAF prefix 'cae-' (or pass --allow-custom-naming)"
  [[ "${LAW_NAME,,}" =~ ^log- ]] || die "--law-name '${LAW_NAME}' must follow Microsoft CAF prefix 'log-' (or pass --allow-custom-naming)"
  [[ "${UAMI_HUB_NAME,,}" =~ ^id- ]] || die "--uami-hub-name '${UAMI_HUB_NAME}' must follow Microsoft CAF prefix 'id-' (or pass --allow-custom-naming)"
  [[ "${STORAGE_ACCOUNT}" =~ ^st[a-z0-9]{1,22}$ ]] || die "--storage-account '${STORAGE_ACCOUNT}' must follow Microsoft CAF prefix 'st' (3..24 lowercase alnum)"
  [[ "${PG_SERVER,,}" =~ ^(psql|pgsql)- ]] || die "--pg-server-name '${PG_SERVER}' must follow Microsoft CAF prefix 'psql-' (or pass --allow-custom-naming)"
  [[ "${ACR_NAME}" =~ ^cr[a-z0-9]{3,48}$ ]] || die "--acr-name '${ACR_NAME}' must follow Microsoft CAF prefix 'cr' (5..50 lowercase alnum)"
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
  [[ -n "$SUBSCRIPTION_ID" ]] && az account set --subscription "$SUBSCRIPTION_ID"

  HUB_FQDN="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query 'properties.configuration.ingress.fqdn' -o tsv)"
  [[ -n "$HUB_FQDN" ]] || die "Could not resolve HTTPS FQDN for Container App '${HUB_APP_NAME}' in '${RG}'."
  HUB_URL="https://${HUB_FQDN}"

  ENTRA_ENV_VARS=("FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN=${HUB_URL}")
  build_entra_env_args ENTRA_ENV_VARS

  log_info "Updating Container App '${HUB_APP_NAME}' with Entra operator_auth..."
  az containerapp update \
    -g "$RG" \
    -n "$HUB_APP_NAME" \
    --set-env-vars "${ENTRA_ENV_VARS[@]}" \
    -o none

  log_info "Verifying HTTPS readiness at ${HUB_URL}/healthz..."
  READY_OK=0
  for _ in $(seq 1 24); do
    if curl -fsS --max-time 5 "${HUB_URL}/healthz" >/dev/null 2>&1; then
      READY_OK=1
      break
    fi
    sleep 5
  done
  [[ "$READY_OK" -eq 1 ]] || die "Lifecycle Hub health check failed after Entra binding at ${HUB_URL}/healthz"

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
log_info "  ACA Environment : ${ENV_NAME}"
log_info "  Log Analytics   : ${LAW_NAME} (retention=${LAW_RETENTION_DAYS}d, quota=${LAW_DAILY_QUOTA_GB}GB/day)"
log_info "  Hub Identity    : ${UAMI_HUB_NAME}"
log_info "  Container App   : ${HUB_APP_NAME}"
if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
  log_info "  State Storage   : ${STORAGE_ACCOUNT} (Azure Files share: ${STORAGE_SHARE}, single replica)"
else
  log_info "  PostgreSQL Flex : ${PG_SERVER} (database: ${PG_DB}, same region ${REGION})"
fi
log_info "  Container Image : ${HUB_IMAGE:-auto (build/import fdai-lifecycle-hub:${IMAGE_TAG} in ${ACR_NAME})}"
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
  print_phase2_handoff "https://${HUB_APP_NAME}.<cae-domain>.${REGION}.azurecontainerapps.io"
  log_info "DRY-RUN VERIFIED (0 Azure resources modified)."
  exit 0
fi

for cmd in az jq openssl curl; do
  command -v "$cmd" >/dev/null 2>&1 || die "Required tool '${cmd}' is not installed."
done

if [[ -z "$SUBSCRIPTION_ID" ]]; then
  die "No active Azure subscription found. Run 'az login' or pass --subscription <id>."
fi
az account set --subscription "$SUBSCRIPTION_ID"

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

if should_skip_stage providers_rg && az group show --name "$RG" >/dev/null 2>&1; then
  log_info "[1/6] Skipping resource group '${RG}' (resume checkpoint; already exists)."
  emit_stage_skipped providers_rg
else
  emit_stage_start providers_rg
  if ! az extension show --name containerapp >/dev/null 2>&1; then
    log_info "[1/6] Installing Azure CLI 'containerapp' extension (non-interactive)..."
    az extension add --name containerapp --upgrade --only-show-errors >/dev/null 2>&1 || true
  fi
  HUB_PROVIDERS=(Microsoft.App Microsoft.OperationalInsights Microsoft.ManagedIdentity)
  if [[ "$NETWORK_MODE" != "public" ]]; then
    HUB_PROVIDERS+=(Microsoft.Network)
  fi
  if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
    HUB_PROVIDERS+=(Microsoft.Storage)
  else
    HUB_PROVIDERS+=(Microsoft.DBforPostgreSQL)
  fi
  if [[ -z "$HUB_IMAGE" ]]; then
    HUB_PROVIDERS+=(Microsoft.ContainerRegistry)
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
  if az group show --name "$RG" >/dev/null 2>&1; then
    log_info "[1/6] Resource group '${RG}' already exists; skipping az group create (RG-scoped Contributor compatible)."
    reconcile_resource_tags_best_effort "/subscriptions/${SUBSCRIPTION_ID}/resourceGroups/${RG}"
  else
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
  fi
  emit_stage_done providers_rg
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

HUB_ACR_SKU="Basic"
if [[ "$NETWORK_MODE" != "public" || "$DEPLOYMENT_MODE" == "production" ]]; then
  HUB_ACR_SKU="Premium"
fi

REGISTRY_ARGS=()
RESOLVED_IMAGE="$HUB_IMAGE"
_HUB_ACR_SKIP_READY=0
if [[ -z "$RESOLVED_IMAGE" ]] && az acr show -g "$RG" -n "$ACR_NAME" >/dev/null 2>&1; then
  if az acr repository show-tags -n "$ACR_NAME" --repository fdai-lifecycle-hub --query "[?@=='${IMAGE_TAG}'] | [0]" -o tsv 2>/dev/null | grep -qx "${IMAGE_TAG}"; then
    _HUB_ACR_SKIP_READY=1
  fi
fi
if should_skip_stage acr_images && { [[ -n "$RESOLVED_IMAGE" ]] || [[ "$_HUB_ACR_SKIP_READY" -eq 1 ]]; }; then
  log_info "[2/6] Skipping Lifecycle Hub image build (resume checkpoint; image already available)."
  if [[ -z "$RESOLVED_IMAGE" ]]; then
    ACR_ID="$(az acr show -g "$RG" -n "$ACR_NAME" --query id -o tsv)"
    ACR_LOGIN="$(az acr show -g "$RG" -n "$ACR_NAME" --query loginServer -o tsv)"
    RESOLVED_IMAGE="${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG}"
    az role assignment create --assignee-object-id "$UAMI_HUB_PRINCIPAL" --assignee-principal-type ServicePrincipal --role "AcrPull" --scope "$ACR_ID" -o none 2>/dev/null || true
    REGISTRY_ARGS=(--registry-server "$ACR_LOGIN" --registry-identity "$UAMI_HUB_ID")
  fi
  emit_stage_skipped acr_images
else
  emit_stage_start acr_images
  log_info "[2/6] Resolving Lifecycle Hub container image..."
  if [[ -z "$RESOLVED_IMAGE" ]]; then
    if [[ "$BUILD_FROM_SOURCE" -eq 1 && -f "${ROOT}/deploy_rs/Dockerfile.hubs.rust" ]]; then
      log_info "Ensuring ACR '${ACR_NAME}' in '${RG}' (sku=${HUB_ACR_SKU}, admin-enabled=false)..."
      if ! az acr show -g "$RG" -n "$ACR_NAME" >/dev/null 2>&1; then
        az_tag_args_for_component "acr"
        az acr create -g "$RG" -n "$ACR_NAME" -l "$REGION" --sku "$HUB_ACR_SKU" --admin-enabled false "${AZ_COMP_TAG_CLI_ARGS[@]}" -o none
      else
        az acr update -g "$RG" -n "$ACR_NAME" --admin-enabled false -o none 2>/dev/null || true
      fi
      if [[ "$HUB_ACR_SKU" == "Premium" ]]; then
        az acr config retention update -r "$ACR_NAME" --days 30 --status enabled --type UntaggedManifests -o none 2>/dev/null || true
      fi
      ACR_ID="$(az acr show -g "$RG" -n "$ACR_NAME" --query id -o tsv)"
      ACR_LOGIN="$(az acr show -g "$RG" -n "$ACR_NAME" --query loginServer -o tsv)"
      az role assignment create --assignee-object-id "$UAMI_HUB_PRINCIPAL" --assignee-principal-type ServicePrincipal --role "AcrPull" --scope "$ACR_ID" -o none 2>/dev/null || true
      if [[ "$_HUB_ACR_SKIP_READY" -eq 1 ]]; then
        log_info "Reusing existing image ${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG} in ACR '${ACR_NAME}' (idempotent rerun)."
      else
        HUB_BUILD_SHA="${FDAI_BUILD_SHA:-$(git -C "$ROOT" rev-parse --short=8 HEAD 2>/dev/null || true)}"
        HUB_BUILD_TIME="${FDAI_BUILD_TIME:-$(date -u +%Y-%m-%dT%H:%M:%SZ)}"
        log_info "Building lifecycle-hub image in ACR '${ACR_NAME}' (target: lifecycle-hub, sha: ${HUB_BUILD_SHA:-none})..."
        az acr build \
          -r "$ACR_NAME" \
          -g "$RG" \
          -f "${ROOT}/deploy_rs/Dockerfile.hubs.rust" \
          --target lifecycle-hub \
          --build-arg "FDAI_BUILD_SHA=${HUB_BUILD_SHA}" \
          --build-arg "FDAI_BUILD_TIME=${HUB_BUILD_TIME}" \
          -t "fdai-lifecycle-hub:${IMAGE_TAG}" \
          "$ROOT"
      fi
      RESOLVED_IMAGE="${ACR_LOGIN}/fdai-lifecycle-hub:${IMAGE_TAG}"
      REGISTRY_ARGS=(--registry-server "$ACR_LOGIN" --registry-identity "$UAMI_HUB_ID")
    else
      die "No --hub-image specified. Pass a digest-pinned --hub-image <registry/fdai-lifecycle-hub@sha256:...> (or pass --build-from-source explicitly from a local checkout; silent source build fallback is prohibited)."
    fi
  fi
  emit_stage_done acr_images
fi

if should_skip_stage runtime_infra && az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1; then
  log_info "[3/6] Skipping Log Analytics & ACA Environment '${ENV_NAME}' (resume checkpoint; already exists)."
  emit_stage_skipped runtime_infra
else
  emit_stage_start runtime_infra
  log_info "[3/6] Ensuring Log Analytics workspace '${LAW_NAME}' (retention=${LAW_RETENTION_DAYS}d, quota=${LAW_DAILY_QUOTA_GB}GB/day) and Container Apps environment '${ENV_NAME}'..."
  if ! az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" >/dev/null 2>&1; then
    az_tag_args_for_component "observability"
    az monitor log-analytics workspace create -g "$RG" -n "$LAW_NAME" -l "$REGION" \
      --retention-time "$LAW_RETENTION_DAYS" --quota "$LAW_DAILY_QUOTA_GB" \
      "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
  fi
  LAW_CUSTOMER_ID="$(az monitor log-analytics workspace show -g "$RG" -n "$LAW_NAME" --query customerId -o tsv)"
  LAW_SHARED_KEY="$(az monitor log-analytics workspace get-shared-keys -g "$RG" -n "$LAW_NAME" --query primarySharedKey -o tsv)"

  SUBNET_ACA_ID=""
  if [[ "$NETWORK_MODE" != "public" ]]; then
    VNET_CIDR="${VNET_CIDR:-10.220.0.0/24}"
    VNET_ACA_PREFIX="${VNET_CIDR%/*}/25"
    VNET_PE_PREFIX="$(printf '%s' "${VNET_CIDR%/*}" | awk -F. '{printf "%d.%d.%d.128/26",$1,$2,$3}')"
    if ! az network vnet show -g "$RG" -n "$VNET_NAME" >/dev/null 2>&1; then
      az_tag_args_for_component "network"
      az network vnet create -g "$RG" -n "$VNET_NAME" -l "$REGION" \
        --address-prefixes "$VNET_CIDR" \
        --subnet-name "$SUBNET_ACA" --subnet-prefixes "$VNET_ACA_PREFIX" \
        "${AZ_COMP_AAZ_TAG_CLI_ARGS[@]}" -o none
      az network vnet subnet update -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" \
        --delegations Microsoft.App/environments -o none
    fi
    if ! az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" >/dev/null 2>&1; then
      az network vnet subnet create -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_PE" \
        --address-prefixes "$VNET_PE_PREFIX" --private-endpoint-network-policies Disabled -o none
    fi
    SUBNET_ACA_ID="$(az network vnet subnet show -g "$RG" --vnet-name "$VNET_NAME" -n "$SUBNET_ACA" --query id -o tsv)"
  fi

  if ! az containerapp env show -g "$RG" -n "$ENV_NAME" >/dev/null 2>&1; then
    az_tag_args_for_component "aca-env"
    ENV_NET_ARGS=()
    if [[ -n "$SUBNET_ACA_ID" ]]; then
      ENV_NET_ARGS=(--enable-workload-profiles --infrastructure-subnet-resource-id "$SUBNET_ACA_ID")
      [[ "$NETWORK_MODE" == "full-private" ]] && ENV_NET_ARGS+=(--internal-only true)
    fi
    az containerapp env create \
      -g "$RG" -n "$ENV_NAME" -l "$REGION" \
      --logs-workspace-id "$LAW_CUSTOMER_ID" \
      --logs-workspace-key "$LAW_SHARED_KEY" \
      "${ENV_NET_ARGS[@]}" \
      "${AZ_COMP_TAG_CLI_ARGS[@]}" \
      -o none
  fi
  emit_stage_done runtime_infra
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
MAX_REPLICAS="1"
MOUNT_AZURE_FILES=0

_HUB_DB_SKIP_READY=0
if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
  if az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" >/dev/null 2>&1 && az containerapp env storage show -g "$RG" -n "$ENV_NAME" --storage-name hubstate >/dev/null 2>&1; then
    _HUB_DB_SKIP_READY=1
  fi
else
  if az postgres flexible-server show -g "$RG" -n "$PG_SERVER" >/dev/null 2>&1; then
    _HUB_DB_SKIP_READY=1
  fi
fi

if should_skip_stage database && [[ "$_HUB_DB_SKIP_READY" -eq 1 ]]; then
  log_info "[4/6] Skipping durable state provisioning (${DATABASE_MODE}; resume checkpoint)."
  if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
    MOUNT_AZURE_FILES=1
  else
    PG_ADMIN="fdaihubadmin"
    PG_HOST="${PG_SERVER}.postgres.database.azure.com"
    EXISTING_HUB_DSN="$(az containerapp secret show -g "$RG" -n "$HUB_APP_NAME" --secret-name fdai-hub-database-url --query value -o tsv 2>/dev/null || true)"
    if [[ -n "$EXISTING_HUB_DSN" ]]; then
      HUB_DB_DSN="$EXISTING_HUB_DSN"
      unset EXISTING_HUB_DSN
    else
      PG_PASS="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)Aa1!"
      az postgres flexible-server update -g "$RG" -n "$PG_SERVER" --admin-password "$PG_PASS" -o none
      HUB_DB_DSN="postgresql://${PG_ADMIN}:${PG_PASS}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
      unset PG_PASS
    fi
    APP_SECRETS+=("fdai-hub-database-url=${HUB_DB_DSN}")
    APP_ENV_VARS+=("FDAI_LIFECYCLE_HUB_DATABASE_URL=secretref:fdai-hub-database-url")
    MAX_REPLICAS="2"
  fi
  emit_stage_skipped database
else
  emit_stage_start database
  log_info "[4/6] Provisioning durable state (${DATABASE_MODE})..."
  if [[ "$DATABASE_MODE" == "embedded-files" ]]; then
    if ! az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" >/dev/null 2>&1; then
      az_tag_args_for_component "state-store"
      az storage account create \
        -g "$RG" -n "$STORAGE_ACCOUNT" -l "$REGION" \
        --sku Standard_LRS --kind StorageV2 \
        --https-only true --min-tls-version TLS1_2 --allow-blob-public-access false \
        "${AZ_COMP_TAG_CLI_ARGS[@]}" \
        -o none
    fi
    az storage share-rm create \
      --resource-group "$RG" \
      --storage-account "$STORAGE_ACCOUNT" \
      --name "$STORAGE_SHARE" \
      --quota 5 \
      -o none
    if [[ "$NETWORK_MODE" != "public" ]]; then
      az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --public-network-access Disabled -o none 2>/dev/null || true
    fi
    ALLOW_KEYS="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query allowSharedKeyAccess -o tsv 2>/dev/null || echo true)"
    if [[ "$ALLOW_KEYS" == "false" ]]; then
      SA_ID="$(az storage account show -g "$RG" -n "$STORAGE_ACCOUNT" --query id -o tsv)"
      az storage account update -g "$RG" -n "$STORAGE_ACCOUNT" --enable-smb-oauth true -o none
      az containerapp env identity assign -g "$RG" -n "$ENV_NAME" --user-assigned "$UAMI_HUB_ID" -o none
      az role assignment create --assignee-object-id "$UAMI_HUB_PRINCIPAL" --assignee-principal-type ServicePrincipal --role "Storage File Data Privileged Contributor" --scope "$SA_ID" -o none 2>/dev/null || true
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
      EXISTING_HUB_DSN="$(az containerapp secret show -g "$RG" -n "$HUB_APP_NAME" --secret-name fdai-hub-database-url --query value -o tsv 2>/dev/null || true)"
      if [[ -n "$EXISTING_HUB_DSN" ]]; then
        log_info "Reusing existing PostgreSQL Flexible Server '${PG_SERVER}' and retained Hub DSN secret."
        HUB_DB_DSN="$EXISTING_HUB_DSN"
        unset EXISTING_HUB_DSN
      else
        PG_PASS="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)Aa1!"
        log_info "Reusing existing PostgreSQL Flexible Server '${PG_SERVER}'; synchronizing admin password for idempotent rerun."
        az postgres flexible-server update -g "$RG" -n "$PG_SERVER" --admin-password "$PG_PASS" -o none
        HUB_DB_DSN="postgresql://${PG_ADMIN}:${PG_PASS}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
        unset PG_PASS
      fi
    else
      PG_PASS="$(openssl rand -base64 24 | tr -dc 'A-Za-z0-9' | head -c 24)Aa1!"
      PG_PUB_ACCESS="0.0.0.0"
      [[ "$NETWORK_MODE" != "public" ]] && PG_PUB_ACCESS="None"
      PG_TIER="Burstable"
      PG_SKU="Standard_B1ms"
      PG_HARDENING_ARGS=()
      if [[ "$DEPLOYMENT_MODE" == "production" ]]; then
        PG_TIER="GeneralPurpose"
        PG_SKU="Standard_D2ds_v5"
        PG_HARDENING_ARGS=(--backup-retention 35 --high-availability ZoneRedundant --geo-redundant-backup Enabled)
      fi
      az_tag_args_for_component "state-store"
      az postgres flexible-server create \
        -g "$RG" -n "$PG_SERVER" -l "$REGION" \
        --admin-user "$PG_ADMIN" --admin-password "$PG_PASS" \
        --version 16 --tier "$PG_TIER" --sku-name "$PG_SKU" \
        --storage-size 32 --public-access "$PG_PUB_ACCESS" \
        "${PG_HARDENING_ARGS[@]}" \
        "${AZ_COMP_TAG_CLI_ARGS[@]}" \
        --yes -o none
      az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name azure.extensions --value "VECTOR,PG_TRGM,PGAUDIT" -o none 2>/dev/null || true
      az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name pgaudit.log --value "DDL,ROLE,WRITE" -o none 2>/dev/null || true
      az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name connection_throttle.enable --value "on" -o none 2>/dev/null || true
      az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name log_connections --value "on" -o none 2>/dev/null || true
      az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name log_disconnections --value "on" -o none 2>/dev/null || true
      az postgres flexible-server parameter set -g "$RG" -s "$PG_SERVER" --name log_checkpoints --value "on" -o none 2>/dev/null || true
      HUB_DB_DSN="postgresql://${PG_ADMIN}:${PG_PASS}@${PG_HOST}:5432/${PG_DB}?sslmode=require"
      unset PG_PASS
    fi
    az postgres flexible-server db create -g "$RG" -s "$PG_SERVER" -n "$PG_DB" -o none 2>/dev/null || true
    APP_SECRETS+=("fdai-hub-database-url=${HUB_DB_DSN}")
    APP_ENV_VARS+=("FDAI_LIFECYCLE_HUB_DATABASE_URL=secretref:fdai-hub-database-url")
    MAX_REPLICAS="2"
  fi
  emit_stage_done database
fi

build_entra_env_args APP_ENV_VARS

if should_skip_stage workloads_verify && az containerapp show -g "$RG" -n "$HUB_APP_NAME" >/dev/null 2>&1; then
  log_info "[5/6] Skipping Container App '${HUB_APP_NAME}' deploy (resume checkpoint; already exists)."
  HUB_FQDN="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query 'properties.configuration.ingress.fqdn' -o tsv)"
  [[ -n "$HUB_FQDN" ]] || die "Failed to read HTTPS FQDN for '${HUB_APP_NAME}'."
  HUB_URL="https://${HUB_FQDN}"
  emit_stage_skipped workloads_verify
else
  emit_stage_start workloads_verify
  log_info "[5/6] Deploying Container App '${HUB_APP_NAME}'..."
  HUB_INGRESS="external"
  [[ "$NETWORK_MODE" == "full-private" ]] && HUB_INGRESS="internal"
  CREATE_ARGS=(
    -g "$RG"
    -n "$HUB_APP_NAME"
    --environment "$ENV_NAME"
    --image "$RESOLVED_IMAGE"
    --user-assigned "$UAMI_HUB_ID"
    --ingress "$HUB_INGRESS"
    --target-port 8080
    --min-replicas 1
    --max-replicas "$MAX_REPLICAS"
    --cpu 0.5
    --memory 1.0Gi
  )
  if [[ ${#REGISTRY_ARGS[@]} -gt 0 ]]; then
    CREATE_ARGS+=("${REGISTRY_ARGS[@]}")
  fi
  if [[ ${#APP_SECRETS[@]} -gt 0 ]]; then
    CREATE_ARGS+=(--secrets "${APP_SECRETS[@]}")
  fi
  CREATE_ARGS+=(--env-vars "${APP_ENV_VARS[@]}")
  az_tag_args_for_component "lifecycle-hub"
  CREATE_ARGS+=("${AZ_COMP_TAG_CLI_ARGS[@]}")

  if az containerapp show -g "$RG" -n "$HUB_APP_NAME" >/dev/null 2>&1; then
    log_info "Updating existing Container App '${HUB_APP_NAME}'..."
    if [[ ${#APP_SECRETS[@]} -gt 0 ]]; then
      az containerapp secret set -g "$RG" -n "$HUB_APP_NAME" --secrets "${APP_SECRETS[@]}" -o none
    fi
    UPDATE_ARGS=(-g "$RG" -n "$HUB_APP_NAME" --image "$RESOLVED_IMAGE" --min-replicas 1 --max-replicas "$MAX_REPLICAS" --set-env-vars "${APP_ENV_VARS[@]}")
    az containerapp update "${UPDATE_ARGS[@]}" -o none
    HUB_APP_RES_ID="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query id -o tsv 2>/dev/null || true)"
    reconcile_resource_tags_best_effort "$HUB_APP_RES_ID" "lifecycle-hub"
  else
    az containerapp create "${CREATE_ARGS[@]}" -o none
  fi
  if [[ "$NETWORK_MODE" == "private-backends" && -n "$ALLOWED_CIDRS" ]]; then
    log_info "Applying Lifecycle Hub HTTPS ingress IP restrictions (${ALLOWED_CIDRS})..."
    _hub_cidr_idx=1
    IFS=',' read -r -a _hub_cidr_arr <<<"$ALLOWED_CIDRS"
    for _hub_cidr in "${_hub_cidr_arr[@]}"; do
      _hub_cidr="$(printf '%s' "$_hub_cidr" | xargs)"
      [[ -n "$_hub_cidr" ]] || continue
      az containerapp ingress access-restriction set -g "$RG" -n "$HUB_APP_NAME" \
        --rule-name "allow-${_hub_cidr_idx}" --ip-address "$_hub_cidr" --action Allow -o none 2>/dev/null || true
      _hub_cidr_idx=$(( _hub_cidr_idx + 1 ))
    done
  fi

  if [[ "$MOUNT_AZURE_FILES" -eq 1 ]]; then
    log_info "Mounting durable Azure Files volume (/state) on '${HUB_APP_NAME}'..."
    TMP_YAML="$(mktemp)"
    trap 'rm -f "$TMP_YAML"' EXIT
    az containerapp show -g "$RG" -n "$HUB_APP_NAME" -o json \
      | jq '.properties.template.volumes = [{"name":"hubstate","storageType":"AzureFile","storageName":"hubstate"}]
            | .properties.template.containers[0].volumeMounts = [{"volumeName":"hubstate","mountPath":"/state"}]' \
      > "$TMP_YAML"
    az containerapp update -g "$RG" -n "$HUB_APP_NAME" --yaml "$TMP_YAML" -o none
  fi

  HUB_FQDN="$(az containerapp show -g "$RG" -n "$HUB_APP_NAME" --query 'properties.configuration.ingress.fqdn' -o tsv)"
  [[ -n "$HUB_FQDN" ]] || die "Failed to read HTTPS FQDN for '${HUB_APP_NAME}'."
  HUB_URL="https://${HUB_FQDN}"

  log_info "Locking remote origin to ${HUB_URL}..."
  az containerapp update \
    -g "$RG" -n "$HUB_APP_NAME" \
    --set-env-vars "FDAI_LIFECYCLE_HUB_REMOTE_ORIGIN=${HUB_URL}" \
    -o none
  emit_stage_done workloads_verify
fi

emit_stage_start verify
log_info "[6/6] Verifying HTTPS readiness at ${HUB_URL}/healthz..."
READY_OK=0
for _ in $(seq 1 30); do
  if curl -fsS --max-time 5 "${HUB_URL}/healthz" >/dev/null 2>&1; then
    READY_OK=1
    break
  fi
  sleep 5
done
[[ "$READY_OK" -eq 1 ]] || die "Lifecycle Hub health check timed out at ${HUB_URL}/healthz"

if [[ -z "$ENTRA_TENANT_ID" || -z "$ENTRA_CLIENT_ID" ]]; then
  print_phase2_handoff "$HUB_URL"
fi

HUB_STATIC_IP="$(az containerapp env show -g "$RG" -n "$ENV_NAME" --query properties.staticIp -o tsv 2>/dev/null || true)"
printf 'FDAI_NETWORK_ACTUALS_JSON={"hub_fqdn":"%s","aca_static_ip":%s}\n' \
  "$HUB_FQDN" \
  "$(if [[ -n "$HUB_STATIC_IP" ]]; then printf '"%s"' "$HUB_STATIC_IP"; else printf 'null'; fi)"
emit_stage_done verify
printf 'LIFECYCLE_HUB_READY %s\n' "$HUB_URL"
