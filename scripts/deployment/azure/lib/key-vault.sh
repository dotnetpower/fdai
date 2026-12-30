# shellcheck shell=bash
# Key Vault storage for FDAI application secrets. Source after lib/az-common.sh.
#
# Values are written through Azure Resource Manager, so an installer outside the VNet can write them
# while the vault refuses public traffic. Nothing here reads a value back from the vault. A value never
# appears in an argument or a log.
#
# Callers set SUB_ID and RG, then call fdai_kv_load or fdai_kv_ensure_vault, which set
# FDAI_KV_NAME, FDAI_KV_ID, and FDAI_KV_URI.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

if [[ -n "${_FDAI_KEY_VAULT_LOADED:-}" ]]; then
  return 0 2>/dev/null || true
fi
_FDAI_KEY_VAULT_LOADED=1

FDAI_KV_API_VERSION="2023-07-01"
FDAI_KV_SECRETS_USER_ROLE="4633458b-17de-408a-b874-0445c86b69e6"
FDAI_KV_SECRETS_OFFICER_ROLE="b86a8fe4-44ce-4948-aee5-eccb2c155cd7"
# Holds every secret that operators enter in Settings, as JSON. The Console and the Operator API change it.
# fdai-ignore: fdai-ql/shell-hardcoded-creds reason=the name of the Key Vault secret, not its value
FDAI_KV_SETTINGS_SECRET="fdai-settings-secrets"
FDAI_KV_NAME=""
FDAI_KV_ID=""
FDAI_KV_URI=""
# shellcheck disable=SC2034  # read by the scripts that source this file
FDAI_KV_PUBLIC_ACCESS=""
FDAI_ACA_OPERATION_ERROR=""
# shellcheck disable=SC2034  # read by the scripts that source this file
FDAI_ACA_OPERATION_ASYNC=0

fdai_kv_log() { echo "[fdai-key-vault] $*"; }

_fdai_kv_arm() { printf '%s' "${FDAI_ARM_ENDPOINT:-https://management.azure.com}"; }

# 3-24 characters: letters, digits, and single hyphens; starts with a letter, ends with a letter or digit.
fdai_kv_name_is_valid() {
  [[ "$1" =~ ^[A-Za-z][A-Za-z0-9-]{1,22}[A-Za-z0-9]$ && "$1" != *--* ]]
}

_fdai_kv_set_from_json() {
  FDAI_KV_NAME="$(jq -r '.name // empty' <<<"$1")"
  FDAI_KV_ID="$(jq -r '.id // empty' <<<"$1")"
  FDAI_KV_URI="$(jq -r '.properties.vaultUri // empty' <<<"$1")"
  FDAI_KV_URI="${FDAI_KV_URI%/}"
  FDAI_KV_PUBLIC_ACCESS="$(jq -r '.properties.publicNetworkAccess // "Enabled" | ascii_downcase' <<<"$1")"
  [[ -n "$FDAI_KV_NAME" && -n "$FDAI_KV_ID" && "$FDAI_KV_URI" == https://* ]]
}

# rc 0 found, 3 absent, 1 read failure.
fdai_kv_load() {
  local name="$1" json rc=0
  json="$(az_read keyvault show -g "$RG" -n "$name" -o json)" || rc=$?
  [[ "$rc" -eq 0 ]] || return "$rc"
  _fdai_kv_set_from_json "$json" || return 1
}

# Loads the vault that an installed app or SecretProviderClass already uses, whatever its name is.
# Arguments: the app JSON, or `kubectl get secretproviderclass -o json`. rc 0 found, 3 no reference, 1 failure.
fdai_kv_load_from_refs() {
  local name
  name="$(jq -r '[(.properties.configuration.secrets[]?.keyVaultUrl // empty | capture("^https://(?<n>[^./]+)\\.").n),
    (.items[]? | select(.metadata.name | startswith("fdai-kv-")) | .spec.parameters.keyvaultName // empty)][0] // empty' <<<"$1" 2>/dev/null || true)"
  [[ -n "$name" ]] || return 3
  fdai_kv_load "$name" || return 1
}

# Private DNS zone for the vault's cloud, derived from its URI (vault.azure.net -> vaultcore.azure.net).
fdai_kv_private_dns_zone() {
  local host="${FDAI_KV_URI#https://}"
  printf 'privatelink.vaultcore.%s' "${host#*.vault.}"
}

fdai_kv_secret_uri() { printf '%s/secrets/%s' "$FDAI_KV_URI" "$1"; }

# Print the resource group, region, end of the retention and "fdai:layer" tag of the deleted vault $2 in
# subscription $1, separated by tabs. Nothing means that there is none, or that the account cannot list them.
fdai_kv_deleted() {
  az keyvault list-deleted --subscription "$1" --resource-type vault --query "[?name=='$2'] | [0].properties" -o json --only-show-errors </dev/null 2>/dev/null \
    | jq -r 'select(. != null) | [(.vaultId | split("/")[4]), .location, ((.scheduledPurgeDate // "-")[0:10]), (.tags["fdai:layer"] // "")] | @tsv' 2>/dev/null
}

# What the line $1 of fdai_kv_deleted means for resource group $2 and region $3: recover, blocked or none. The
# Lifecycle Hub (FDAI_PLAN_APP or HUB_APP_NAME is set) never takes a vault of FDAI.
fdai_kv_deleted_use() {
  local group region layer
  [[ -n "$1" ]] || { echo none; return 0; }
  IFS=$'\t' read -r group region _ layer <<<"$1"
  if [[ "${group,,}" != "${2,,}" || "${region,,}" != "${3,,}" ]]; then echo blocked
  elif [[ -n "${FDAI_PLAN_APP:-${HUB_APP_NAME:-}}" && "$layer" == "control-plane" ]]; then echo blocked
  else echo recover; fi
}

# fdai_kv_ensure_vault <name> <region> <public|private> [az tag arguments...]
# Creates the vault, or recovers the one that a deleted installation left behind in the same resource group.
# Purge protection stays off unless KEY_VAULT_PURGE_PROTECTION=1: Azure can never turn it off again, and it
# would block the name for a new installation. FDAI never purges a deleted vault itself.
fdai_kv_ensure_vault() {
  local name="$1" region="$2" access="$3"
  shift 3
  local json rc=0 err deleted deleted_rg deleted_region
  local -a purge=()
  [[ "${KEY_VAULT_PURGE_PROTECTION:-0}" == "1" ]] && purge=(--enable-purge-protection true)
  json="$(az_read keyvault show -g "$RG" -n "$name" -o json)" || rc=$?
  if [[ "$rc" -eq 1 ]]; then
    echo "ERROR: could not read Key Vault '${name}' in '${RG}'. Check the Azure sign-in and network, then resume." >&2
    return 1
  fi
  if [[ "$rc" -eq 3 ]]; then
    # A deleted vault keeps its name until its retention ends. Without permission to list deleted vaults,
    # the create call below reports the conflict.
    deleted="$(fdai_kv_deleted "$SUB_ID" "$name" || true)"
    if [[ -n "$deleted" ]]; then
      IFS=$'\t' read -r deleted_rg deleted_region _ <<<"$deleted"
      if [[ "$(fdai_kv_deleted_use "$deleted" "$RG" "$region")" == "blocked" ]]; then
        cat >&2 <<KV_NAME_EOF
ERROR: the Key Vault name '${name}' still belongs to a deleted vault (resource group '${deleted_rg}', region '${deleted_region}').
Choose another name with --key-vault-name <name>, or, if nobody needs the deleted secrets, remove that vault permanently and resume:
  az keyvault purge --name "${name}" --location "${deleted_region}" --subscription "${SUB_ID}"
KV_NAME_EOF
        return 1
      fi
      fdai_kv_log "Recovering the deleted Key Vault '${name}' of this resource group..."
      if ! err="$(az keyvault recover -n "$name" -g "$RG" -o none </dev/null 2>&1)"; then
        echo "ERROR: could not recover the deleted Key Vault '${name}': ${err%%$'\n'*} Choose another name with --key-vault-name <name>, or ask an administrator to recover it." >&2
        return 1
      fi
    else
      local -a net=(--public-network-access Enabled --default-action Allow)
      if [[ "$access" != "public" ]]; then
        net=(--public-network-access Disabled --default-action Deny --bypass AzureServices)
      fi
      fdai_kv_log "Creating Key Vault '${name}' (${access} access, Azure RBAC)..."
      if ! err="$(az keyvault create -g "$RG" -n "$name" -l "$region" --enable-rbac-authorization true \
        --retention-days 7 "${purge[@]}" "${net[@]}" "$@" -o none </dev/null 2>&1)"; then
        # Azure's answer for a name in use also mentions deleted vaults, so test for it first.
        if grep -Eiq 'VaultAlreadyExists|already in use|already exists' <<<"$err"; then
          echo "ERROR: the Key Vault name '${name}' is already in use in Azure. Names are global, so another installation or a deleted vault may hold it. Choose another name with --key-vault-name <name>." >&2
        elif grep -Eiq 'soft.?delete|deleted state|recover or purge' <<<"$err"; then
          echo "ERROR: the Key Vault name '${name}' still belongs to a deleted vault. Choose another name with --key-vault-name <name>, or ask an administrator to purge or recover it." >&2
        elif grep -Eiq 'RequestDisallowedByPolicy|disallowed by policy' <<<"$err"; then
          echo "ERROR: an Azure Policy blocked Key Vault '${name}' (${access} access): $(grep -iE 'polic' <<<"$err" | head -n 1 | cut -c1-600)" >&2
          if [[ "$access" == "public" ]]; then
            echo "If the policy forbids public network access, install with a private network mode (--network-mode private-backends or full-private)." >&2
          fi
          if [[ "${KEY_VAULT_PURGE_PROTECTION:-0}" != "1" ]]; then
            echo "If the policy requires purge protection, add --key-vault-purge-protection. Azure can never turn it off again for this vault." >&2
          fi
        else
          echo "ERROR: could not create Key Vault '${name}': ${err}" >&2
        fi
        return 1
      fi
    fi
    rc=0
    json="$(az_read keyvault show -g "$RG" -n "$name" -o json)" || rc=$?
    if [[ "$rc" -ne 0 ]]; then
      echo "ERROR: Key Vault '${name}' is not readable after it was created. Resume to try again." >&2
      return 1
    fi
  fi
  _fdai_kv_set_from_json "$json" || { echo "ERROR: Azure returned incomplete data for Key Vault '${name}'." >&2; return 1; }
  if [[ "$(jq -r '.properties.enableRbacAuthorization // false' <<<"$json")" != "true" ]]; then
    echo "ERROR: Key Vault '${name}' uses access policies. FDAI grants access with Azure RBAC, so choose another name with --key-vault-name <name>." >&2
    return 1
  fi
  if [[ "${#purge[@]}" -gt 0 && "$(jq -r '.properties.enablePurgeProtection // false' <<<"$json")" != "true" ]]; then
    if ! err="$(az keyvault update -g "$RG" -n "$name" "${purge[@]}" -o none </dev/null 2>&1)"; then
      echo "ERROR: could not turn on purge protection for Key Vault '${name}': ${err%%$'\n'*}" >&2
      return 1
    fi
  fi
  local current
  current="$(jq -r '.properties.publicNetworkAccess // "Enabled" | ascii_downcase' <<<"$json")"
  if [[ "$access" != "public" ]]; then
    if [[ "$current" != "disabled" ]]; then
      if ! err="$(az keyvault update -g "$RG" -n "$name" --public-network-access Disabled --default-action Deny --bypass AzureServices -o none </dev/null 2>&1)"; then
        echo "ERROR: could not turn off public network access on Key Vault '${name}': ${err%%$'\n'*}" >&2
        return 1
      fi
    fi
  elif [[ "$current" == "disabled" ]]; then
    az keyvault update -g "$RG" -n "$name" --public-network-access Enabled --default-action Allow -o none </dev/null >/dev/null 2>&1 || true
    current="$(az keyvault show -g "$RG" -n "$name" --query properties.publicNetworkAccess -o tsv </dev/null 2>/dev/null || true)"
    if [[ "${current,,}" == "disabled" ]]; then
      echo "ERROR: Key Vault '${name}' does not accept public traffic, usually because an Azure Policy turned it off, and the 'public' network mode has no private path to it. Install with --network-mode private-backends or full-private." >&2
      return 1
    fi
  fi
}

# fdai_kv_put_secret <name> < value
fdai_kv_put_secret() {
  local name="$1" body err rc attempt
  body="$(jq -Rsc '{properties:{value:., attributes:{enabled:true}}}')" || return 1
  if [[ "$(jq -r '.properties.value | length' <<<"$body")" -eq 0 ]]; then
    echo "ERROR: refusing to store an empty value as Key Vault secret '${name}'." >&2
    return 1
  fi
  for attempt in 1 2 3 4 5; do
    rc=0
    err="$(printf '%s' "$body" | az rest --method put \
      --uri "$(_fdai_kv_arm)${FDAI_KV_ID}/secrets/${name}?api-version=${FDAI_KV_API_VERSION}" \
      --headers "Content-Type=application/json" --body @/dev/stdin -o none 2>&1)" || rc=$?
    [[ "$rc" -eq 0 ]] && return 0
    if [[ "$attempt" -lt 5 ]] && fdai_az_error_is_transient "$err"; then
      sleep $(( attempt * ${FDAI_KV_RETRY_DELAY:-5} ))
      continue
    fi
    break
  done
  echo "ERROR: could not store Key Vault secret '${name}' in '${FDAI_KV_NAME}': $(grep -oE '\([A-Za-z]+\)|"code": *"[^"]+"' <<<"$err" | head -n 1)" >&2
  return 1
}

# fdai_kv_ensure_secret <name> < first value : creates the secret once and never replaces what is stored.
fdai_kv_ensure_secret() {
  local name="$1" first rc=0
  first="$(cat)"
  az_read rest --method get --uri "$(_fdai_kv_arm)${FDAI_KV_ID}/secrets/${name}?api-version=${FDAI_KV_API_VERSION}" \
    --query name -o tsv >/dev/null </dev/null || rc=$?
  case "$rc" in
    0) return 0 ;;
    3) printf '%s' "$first" | fdai_kv_put_secret "$name" ;;
    *) echo "ERROR: could not check Key Vault secret '${name}' in '${FDAI_KV_NAME}'. Resume to try again." >&2; return 1 ;;
  esac
}

# Operators save entered secrets here.
fdai_kv_ensure_settings_secret() {
  printf '{}' | fdai_kv_ensure_secret "$FDAI_KV_SETTINGS_SECRET"
}

# Core derives the key of every AKS observer from this one. A new value would stop all enrolled observers.
# fdai-ignore: fdai-ql/shell-hardcoded-creds reason=the name of the Key Vault secret, not its value
FDAI_KV_OBSERVER_KEY_SECRET="connector-edge-hmac-key"
fdai_kv_ensure_observer_key() {
  openssl rand -hex 32 | fdai_kv_ensure_secret "$FDAI_KV_OBSERVER_KEY_SECRET"
}

# fdai_kv_aca_mount_settings < Container App JSON
# Mounts the settings secret as a file when the app refers to it, and leaves any other app unchanged.
fdai_kv_aca_mount_settings() {
  jq -c --arg name "$FDAI_KV_SETTINGS_SECRET" '
    if any(.properties.configuration.secrets[]?; .name == $name) then
      .properties.template.volumes = ((.properties.template.volumes // [] | map(select(.name != $name)))
        + [{name:$name, storageType:"Secret", secrets:[{secretRef:$name, path:$name}]}])
      | .properties.template.containers[0] |= (
          .volumeMounts = ((.volumeMounts // [] | map(select(.volumeName != $name))) + [{volumeName:$name, mountPath:"/mnt/\($name)"}])
          | .env = ((.env // [] | map(select(.name != "FDAI_SETTINGS_SECRET_DIR"))) + [{name:"FDAI_SETTINGS_SECRET_DIR", value:"/mnt/\($name)"}]))
    else . end'
}

# fdai_kv_ref_json <identity resource id> <secret name>... -> Container Apps secret array
fdai_kv_ref_json() {
  local identity="$1"
  shift
  jq -cn --arg uri "$FDAI_KV_URI" --arg id "$identity" \
    '[$ARGS.positional[] | {name:., keyVaultUrl:"\($uri)/secrets/\(.)", identity:$id}]' --args "$@"
}

# listSecrets returns the value next to a Key Vault reference. Keep only the reference, so that writing
# the list back never turns it into a stored value.
fdai_kv_strip_ref_values() {
  jq -c 'map(if (.keyVaultUrl // "") != "" then {name, keyVaultUrl, identity} else . end)'
}

# fdai_kv_app_uses_refs <app json> <secret name>... : every name is a reference to the loaded vault
fdai_kv_app_uses_refs() {
  local app="$1"
  shift
  jq -e --arg uri "${FDAI_KV_URI,,}" '
    [.properties.configuration.secrets[]? | select((.keyVaultUrl // "" | ascii_downcase) == ($uri + "/secrets/" + .name)) | .name] as $have
    | all($ARGS.positional[]; . as $n | $have | index($n) != null)' --args "$@" <<<"$app" >/dev/null 2>&1
}

# ---------------------------------------------------------------------------
# Access: each identity may read only the secrets that its app uses. A pair that ends in "|write" also
# allows changes to that one secret.
# ---------------------------------------------------------------------------

# _fdai_kv_pair <principal>|<secret>[|write] : sets principal, secret, role, and access of the caller
_fdai_kv_pair() {
  local mode=""
  IFS='|' read -r principal secret mode <<<"$1"
  role="$FDAI_KV_SECRETS_USER_ROLE"; access="read"
  if [[ "$mode" == "write" ]]; then role="$FDAI_KV_SECRETS_OFFICER_ROLE"; access="write"; fi
}

# fdai_kv_missing_grants <principal>|<secret>[|write]... prints the pairs without their role assignment.
fdai_kv_missing_grants() {
  local list rc=0
  # Without a filter, Azure returns the assignments above, at, and below the vault in one answer.
  list="$(az_read rest --method get \
    --uri "$(_fdai_kv_arm)${FDAI_KV_ID}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01" \
    --query "value[].{p:properties.principalId,s:properties.scope,r:properties.roleDefinitionId}" -o json)" || rc=$?
  [[ "$rc" -eq 0 ]] && jq -e 'type == "array"' <<<"$list" >/dev/null 2>&1 || list='[]'
  jq -r --arg vault "${FDAI_KV_ID,,}" --arg read "$FDAI_KV_SECRETS_USER_ROLE" --arg write "$FDAI_KV_SECRETS_OFFICER_ROLE" '
    [.[] | "\(.p | ascii_downcase)|\(.s | ascii_downcase)|\(.r // "" | ascii_downcase | split("/") | last)"] as $have
    | $ARGS.positional[]
    | (split("|")) as $pair
    | ($pair[0] | ascii_downcase) as $p
    | (if $pair[2] == "write" then $write else $read end) as $role
    | select(($have | index("\($p)|\($vault)/secrets/\($pair[1] | ascii_downcase)|\($role)")) == null
        and ($have | index("\($p)|\($vault)|\($role)")) == null)' --args "$@" <<<"$list"
}

# Stable assignment names let two runs, or a run and an administrator, ask for the same thing safely.
_fdai_kv_grant_guid() {
  local h
  h="$(printf '%s' "${FDAI_KV_ID,,}|$1" | fdai_sha256)"
  printf '%s-%s-5%s-a%s-%s' "${h:0:8}" "${h:8:4}" "${h:13:3}" "${h:17:3}" "${h:20:12}"
}

# rc 0 granted, 2 the signed-in account may not assign roles, 1 other failure
_fdai_kv_grant_one() {
  local pair="$1" principal secret role access err rc attempt
  _fdai_kv_pair "$pair"
  for attempt in 1 2 3 4 5 6 7 8 9 10 11 12; do
    rc=0
    err="$(az rest --method put \
      --uri "$(_fdai_kv_arm)${FDAI_KV_ID}/secrets/${secret}/providers/Microsoft.Authorization/roleAssignments/$(_fdai_kv_grant_guid "$pair")?api-version=2022-04-01" \
      --headers "Content-Type=application/json" \
      --body "$(jq -cn --arg p "$principal" --arg r "/subscriptions/${SUB_ID}/providers/Microsoft.Authorization/roleDefinitions/${role}" \
        '{properties:{roleDefinitionId:$r,principalId:$p,principalType:"ServicePrincipal"}}')" -o none </dev/null 2>&1)" || rc=$?
    [[ "$rc" -eq 0 ]] && return 0
    grep -qi 'RoleAssignmentExists' <<<"$err" && return 0
    grep -qiE 'AuthorizationFailed|LinkedAuthorizationFailed|does not have authorization' <<<"$err" && return 2
    # A new identity takes a moment to reach the role service (PrincipalNotFound).
    if [[ "$attempt" -lt 12 ]] && { grep -qi 'PrincipalNotFound' <<<"$err" || fdai_az_error_is_transient "$err"; }; then
      sleep "${FDAI_KV_RETRY_DELAY:-5}"
      continue
    fi
    break
  done
  # fdai-ignore: fdai-ql/shell-secret-echo reason=the variable holds the name of the secret, not its value
  echo "ERROR: could not grant ${access} access to Key Vault secret '${secret}': ${err%%$'\n'*}" >&2 # fdai-ignore: fdai-ql/shell-secret-log-cwe532 reason=the variable holds the name of the secret, not its value
  return 1
}

# fdai_kv_ensure_grants <principal>|<secret>[|write]... : rc 0 done, 2 the account may not assign roles, 1 failure
fdai_kv_ensure_grants() {
  local missing pair rc worst=0 pid
  local -a todo=() pids=()
  missing="$(fdai_kv_missing_grants "$@")" || return 1
  [[ -n "$missing" ]] && mapfile -t todo <<<"$missing"
  [[ ${#todo[@]} -gt 0 ]] || return 0
  fdai_kv_log "Granting access to ${#todo[@]} Key Vault secret(s)..."
  # The first call shows whether this account may assign roles before the others start.
  _fdai_kv_grant_one "${todo[0]}" || return $?
  for pair in "${todo[@]:1}"; do
    _fdai_kv_grant_one "$pair" &
    pids+=("$!")
  done
  for pid in "${pids[@]}"; do
    rc=0
    wait "$pid" || rc=$?
    [[ "$rc" -eq 0 ]] || worst="$rc"
  done
  return "$worst"
}

fdai_kv_print_grant_commands() {
  local pair principal secret role access
  for pair in "$@"; do
    _fdai_kv_pair "$pair"
    [[ -n "$principal" ]] || continue
    # fdai-ignore: fdai-ql/shell-secret-echo reason=prints the name of the secret, not its value
    echo "az role assignment create --assignee-object-id \"${principal}\" --assignee-principal-type ServicePrincipal --role \"${role}\" --scope \"${FDAI_KV_ID}/secrets/${secret}\"" # fdai-ignore: fdai-ql/shell-secret-log-cwe532 reason=prints the name of the secret, not its value
  done
}

# ---------------------------------------------------------------------------
# Container Apps: a rejected reference shows only in the asynchronous operation, after the PUT succeeded.
# ---------------------------------------------------------------------------
fdai_aca_error_is_key_vault() {
  grep -qiE "configuration\.secrets|unable to (get|fetch) (secret|value)|keyvaulturl" <<<"$1"
}

# fdai_aca_send <PUT|PATCH> <uri> <body file> : sends the change and waits until Azure applied it.
# On failure, FDAI_ACA_OPERATION_ERROR holds the reason, and FDAI_ACA_OPERATION_ASYNC is 1 when Azure
# accepted the request and failed later.
fdai_aca_send() {
  local method="$1" uri="$2" body="$3" log op="" json status="" rc=0 waited=0
  FDAI_ACA_OPERATION_ERROR=""
  FDAI_ACA_OPERATION_ASYNC=0
  # The verbose log carries the operation URL, and also the request, so it stays owner-only and brief.
  log="$(umask 077; mktemp "${TMPDIR:-/tmp}/.fdai-aca-op-XXXXXX")" || return 1
  az rest --verbose --method "$method" --uri "$uri" --headers "Content-Type=application/json" \
    --body "@${body}" -o none 2>"$log" </dev/null || rc=$?
  if [[ "$rc" -ne 0 ]]; then
    FDAI_ACA_OPERATION_ERROR="$(grep -vE '^(INFO|DEBUG|VERBOSE):' "$log" || true)"
    rm -f "$log"
    return "$rc"
  fi
  op="$(sed -nE "s/^INFO: +'[Aa]zure-[Aa]sync[Oo]peration': '(https:[^']+)'.*/\1/p" "$log" | tail -n 1)"
  rm -f "$log"
  [[ -n "$op" ]] || return 0
  while (( waited < ${FDAI_ACA_OPERATION_TIMEOUT:-600} )); do
    json="$(az rest --method get --uri "$op" -o json </dev/null 2>/dev/null || true)"
    status="$(jq -r '.status // empty' <<<"$json" 2>/dev/null || true)"
    case "$status" in
      Succeeded) return 0 ;;
      Failed|Canceled)
        FDAI_ACA_OPERATION_ASYNC=1
        FDAI_ACA_OPERATION_ERROR="$(jq -r '"(\(.error.code // "Failed")) \(.error.message // "Azure gave no reason.")"' <<<"$json")"
        return 1
        ;;
    esac
    sleep "${FDAI_ACA_POLL_DELAY:-5}"
    waited=$(( waited + 5 ))
  done
  return 0
}

# fdai_aca_send_with_refs <PUT|PATCH> <app|job resource id> < body JSON
# Sends the body and retries while a new role or private DNS record is still spreading.
fdai_aca_send_with_refs() {
  local method="$1" id="$2" file attempt rc
  file="$(umask 077; mktemp "${TMPDIR:-/tmp}/.fdai-aca-secrets-XXXXXX")" || return 1
  cat >"$file"
  for attempt in 1 2 3 4 5 6 7; do
    rc=0
    fdai_aca_send "$method" "$(_fdai_kv_arm)${id}?api-version=2025-01-01" "$file" || rc=$?
    [[ "$rc" -eq 0 ]] && break
    if [[ "$attempt" -lt 7 ]] && { fdai_aca_error_is_key_vault "$FDAI_ACA_OPERATION_ERROR" || fdai_az_error_is_transient "$FDAI_ACA_OPERATION_ERROR"; }; then
      echo "[fdai-key-vault] '${id##*/}' is not updated yet (attempt ${attempt}/7; a new role or private DNS record can take a few minutes) - retrying in ${FDAI_KV_REF_RETRY_DELAY:-30}s..." >&2
      sleep "${FDAI_KV_REF_RETRY_DELAY:-30}"
      continue
    fi
    break
  done
  rm -f "$file"
  [[ "$rc" -eq 0 ]] || fdai_kv_explain_ref_failure "${id##*/}"
  return "$rc"
}

# fdai_aca_patch_secrets <app|job resource id> <secret array json> : replaces the secret list
fdai_aca_patch_secrets() {
  printf '%s' "$2" | jq -c '{properties:{configuration:{secrets:.}}}' | fdai_aca_send_with_refs PATCH "$1"
}

fdai_kv_explain_ref_failure() {
  echo "ERROR: Container App '$1' was not updated: ${FDAI_ACA_OPERATION_ERROR:0:900}" >&2
  if fdai_aca_error_is_key_vault "$FDAI_ACA_OPERATION_ERROR"; then
    echo "The app could not read its secrets from Key Vault '${FDAI_KV_NAME}'. Check that its managed identity has 'Key Vault Secrets User' on the named secret, that '${FDAI_KV_URI#https://}' resolves to the Private Endpoint from the app subnet, and that the firewall allows sign-in to login.microsoftonline.com. Then resume." >&2
  fi
}

# ---------------------------------------------------------------------------
# AKS: the Secrets Store CSI driver mounts vault secrets and copies them to a Kubernetes Secret.
# ---------------------------------------------------------------------------

# fdai_kv_spc_json <namespace> <name> <client id> <tenant id> <vault secret>=<ENV KEY>[,<ENV KEY>]...
# The SecretProviderClass and the Kubernetes Secret that it fills share <name>. A secret without keys
# ("<vault secret>=") becomes only a file in the mount.
fdai_kv_spc_json() {
  local ns="$1" name="$2" client="$3" tenant="$4"
  shift 4
  jq -cn --arg ns "$ns" --arg name "$name" --arg client "$client" --arg tenant "$tenant" --arg vault "$FDAI_KV_NAME" \
    --arg cloud "${FDAI_CLOUD_NAME:-AzureCloud}" '
    [$ARGS.positional[] | (index("=")) as $i | {object: .[:$i], keys: (.[$i+1:] | split(",") | map(select(. != "")))}] as $items
    | [$items[] | .object as $o | .keys[] | {objectName: $o, key: .}] as $data
    | {
        apiVersion: "secrets-store.csi.x-k8s.io/v1", kind: "SecretProviderClass",
        metadata: {name: $name, namespace: $ns, labels: {"app.kubernetes.io/part-of": "fdai"}},
        spec: ({
          provider: "azure",
          parameters: ({
            usePodIdentity: "false", clientID: $client, tenantId: $tenant, keyvaultName: $vault,
            objects: ("array:\n" + ([$items[] | "  - |\n    objectName: \(.object)\n    objectType: secret\n"] | join("")))
          } + (if $cloud == "AzureCloud" then {} else {
            cloudName: ({AzureChinaCloud: "AzureChinaCloud", AzureUSGovernment: "AzureUSGovernmentCloud"}[$cloud] // $cloud)
          } end))
        } + (if $data == [] then {} else {secretObjects: [{secretName: $name, type: "Opaque", data: $data}]} end))
      }' --args "$@"
}

# fdai_kv_aks_federate <identity> <credential name> <issuer> <namespace> <service account>
# Pods read Key Vault through this link, so a link that is really missing is an error.
fdai_kv_aks_federate() {
  local identity="$1" name="$2" issuer="$3" subject="system:serviceaccount:$4:$5" attempt err
  for attempt in 1 2 3; do
    err="$(az identity federated-credential create -g "$RG" --identity-name "$identity" --name "$name" \
      --issuer "$issuer" --subject "$subject" --audience "api://AzureADTokenExchange" -o none 2>&1 </dev/null)" && return 0
    if az identity federated-credential list -g "$RG" --identity-name "$identity" -o json 2>/dev/null </dev/null \
      | jq -e --arg i "$issuer" --arg s "$subject" 'any(.[]?; .issuer == $i and .subject == $s)' >/dev/null 2>&1; then
      return 0
    fi
    [[ "$attempt" -lt 3 ]] && sleep $(( attempt * ${FDAI_KV_RETRY_DELAY:-5} ))
  done
  echo "ERROR: could not link managed identity '${identity}' to Kubernetes service account '$5': ${err%%$'\n'*}" >&2
  return 1
}

fdai_kv_aks_apply_class() {
  local ns="$1"
  fdai_kv_spc_json "$@" | kubectl -n "$ns" apply -f - >/dev/null
}

# fdai_kv_aks_classes <namespace> : SecretProviderClass list; an empty object when the cluster has no such type
fdai_kv_aks_classes() {
  local out
  if out="$(kubectl -n "$1" get secretproviderclass -o json 2>&1 </dev/null)"; then
    printf '%s' "$out"
  elif grep -qiE "doesn't have a resource type|could not find the requested resource|no matches for kind" <<<"$out"; then
    printf '{}'
  else
    echo "ERROR: could not read the Key Vault settings of namespace '$1': ${out%%$'\n'*}" >&2
    return 1
  fi
}

# fdai_kv_aks_reads_env <namespace> : the Console setting with the names of the secrets that each identity
# reads on AKS, so that the Console can compare its rights. Azure does not know this for AKS, and the Console has
# no right to read it from Kubernetes. Names only, never a value. Needs SUB_ID and RG. Prints nothing and
# returns 1 when the cluster could not be read, so the caller keeps the setting that is there.
fdai_kv_aks_reads_env() {
  local classes rows
  classes="$(fdai_kv_aks_classes "$1" 2>/dev/null)" || return 1
  rows="$(jq -c --arg vaults "/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.KeyVault/vaults/" '
    [.items[]? | select(.metadata.name | startswith("fdai-kv-")) | .spec.parameters // {}
      | select((.clientID // "") != "" and (.keyvaultName // "") != "")
      | {c: (.clientID | ascii_downcase), v: ($vaults + .keyvaultName),
         s: [.objects // "" | scan("objectName: *\"?([0-9A-Za-z-]+)") | .[0]]}]
    | group_by([.c, .v]) | map({c: .[0].c, v: .[0].v, s: (map(.s[]) | unique)}) | map(select(.s != []))' <<<"$classes")" || return 1
  if [[ "$rows" == "[]" ]]; then
    echo "FDAI_VAULT_READS_B64="
  else
    echo "FDAI_VAULT_READS_B64=$(printf '%s' "$rows" | base64 | tr -d '\n' | tr '+/' '-_')"
  fi
}

# fdai_kv_aks_ensure_driver <cluster> : turns on the CSI driver add-on when a cluster does not have it yet.
fdai_kv_aks_ensure_driver() {
  local cluster="$1" enabled err attempt
  enabled="$(az aks show -g "$RG" -n "$cluster" --query addonProfiles.azureKeyvaultSecretsProvider.enabled -o tsv </dev/null 2>/dev/null || true)"
  if [[ "${enabled,,}" != "true" ]]; then
    fdai_kv_log "Turning on the Key Vault secrets add-on of AKS cluster '${cluster}' (a few minutes)..."
    if ! err="$(az aks enable-addons -g "$RG" -n "$cluster" -a azure-keyvault-secrets-provider -o none </dev/null 2>&1)"; then
      echo "ERROR: could not turn on the Key Vault secrets add-on of AKS cluster '${cluster}': ${err%%$'\n'*}" >&2
      return 1
    fi
  fi
  for attempt in $(seq 1 30); do
    kubectl get crd secretproviderclasses.secrets-store.csi.x-k8s.io >/dev/null 2>&1 && return 0
    [[ "$attempt" -lt 30 ]] && sleep "${FDAI_KV_RETRY_DELAY:-5}"
  done
  echo "ERROR: the Key Vault secrets add-on of AKS cluster '${cluster}' did not register its Kubernetes types." >&2
  return 1
}

# fdai_kv_aks_attach <name> <ENV KEY>... < workload JSON
# Mounts the SecretProviderClass and reads the keys from the Kubernetes Secret it fills. Works on a
# Deployment, StatefulSet, Job, or CronJob, and replaces an earlier value of the same variables.
fdai_kv_aks_attach() {
  local name="$1"
  shift
  jq -c --arg name "$name" '
    def attach($keys):
      .volumes = ((.volumes // [] | map(select(.name != $name)))
        + [{name:$name, csi:{driver:"secrets-store.csi.k8s.io", readOnly:true, volumeAttributes:{secretProviderClass:$name}}}])
      | .containers[0] |= (
          .volumeMounts = ((.volumeMounts // [] | map(select(.name != $name))) + [{name:$name, mountPath:"/mnt/\($name)", readOnly:true}])
          | .env = ((.env // [] | map(select(.name as $n | $keys | index($n) == null)))
            + [$keys[] | {name:., valueFrom:{secretKeyRef:{name:$name, key:.}}}]));
    if .kind == "CronJob" then .spec.jobTemplate.spec.template.spec |= attach($ARGS.positional)
    else .spec.template.spec |= attach($ARGS.positional) end' --args "$@"
}

# fdai_kv_aks_secret_value <ns> <secret> <KEY> : prints the value; rc 0 found, 3 absent, 1 read failure
fdai_kv_aks_secret_value() {
  local json err_file rc=0
  err_file="$(mktemp "${TMPDIR:-/tmp}/.fdai-kv-read-XXXXXX")" || return 1
  json="$(kubectl -n "$1" get secret "$2" -o json 2>"$err_file" </dev/null)" || rc=$?
  if [[ "$rc" -ne 0 ]]; then
    rc=1
    grep -qiE 'NotFound|not found' "$err_file" && rc=3
    rm -f "$err_file"
    return "$rc"
  fi
  rm -f "$err_file"
  jq -e --arg k "$3" '.data[$k] // "" | length > 0' <<<"$json" >/dev/null 2>&1 || return 3
  jq -j --arg k "$3" '.data[$k] | @base64d' <<<"$json"
}

# fdai_kv_aks_first_value <ns> <KEY> <secret>... : the value from the first Secret that has it
fdai_kv_aks_first_value() {
  local ns="$1" key="$2" name rc attempt
  shift 2
  for name in "$@"; do
    for attempt in 1 2 3; do
      rc=0
      fdai_kv_aks_secret_value "$ns" "$name" "$key" || rc=$?
      [[ "$rc" -eq 0 ]] && return 0
      [[ "$rc" -eq 3 ]] && break
      [[ "$attempt" -lt 3 ]] && sleep $(( attempt * ${FDAI_AZ_RETRY_BASE_DELAY:-2} ))
    done
    [[ "$rc" -eq 3 ]] || return 1
  done
  return 3
}

# fdai_kv_aks_secret_is_current <ns> <secret> [<KEY> <value>]... : rc 0 same, 3 absent, 2 different, 1 read failure
# Values stay inside this shell; no other program receives them as an argument.
fdai_kv_aks_secret_is_current() {
  local ns="$1" name="$2" have rc
  shift 2
  while [[ $# -ge 2 ]]; do
    rc=0
    have="$(fdai_kv_aks_secret_value "$ns" "$name" "$1")" || rc=$?
    [[ "$rc" -eq 0 ]] || return "$rc"
    [[ "$have" == "$2" ]] || return 2
    shift 2
  done
}

# The driver fills the Kubernetes Secret only when it does not exist, so a changed value needs a deletion.
fdai_kv_aks_drop_stale_secret() {
  local rc=0
  fdai_kv_aks_secret_is_current "$@" || rc=$?
  [[ "$rc" -eq 2 ]] || return 0
  kubectl -n "$1" delete secret "$2" --ignore-not-found >/dev/null
}

fdai_kv_aks_rollout() {
  local ns="$1" workload="$2" timeout="${3:-240s}" waiting events
  kubectl -n "$ns" rollout status "$workload" --timeout="$timeout" && return 0
  echo "ERROR: Kubernetes ${workload} did not become ready in ${timeout}." >&2
  # What the containers wait for now. An event can be old: the mount may have worked after a retry.
  waiting="$(kubectl -n "$ns" get pods -o json 2>/dev/null \
    | jq -r --arg name "${workload#*/}-" '[.items[]? | select(.metadata.name | startswith($name))
        | (((.status.initContainerStatuses // []) + (.status.containerStatuses // []))[] | .state.waiting // empty),
          ((.status.conditions // [])[] | select(.type == "PodScheduled" and .status == "False"))
        | select((.reason // "") | IN("", "ContainerCreating", "PodInitializing") | not)
        | "\(.reason): \(.message // "")"] | unique | .[]' 2>/dev/null | cut -c1-900 || true)"
  if [[ -n "$waiting" ]]; then
    echo "The containers cannot start: ${waiting}" >&2
    return 1
  fi
  events="$(kubectl -n "$ns" get events --field-selector type=Warning,reason=FailedMount -o json 2>/dev/null \
    | jq -r '[.items[]? | select((.message // "") | test("secrets.store|keyvault|SecretProviderClass"; "i"))] | sort_by(.lastTimestamp // "") | last | .message // empty' 2>/dev/null | cut -c1-900 || true)"
  if [[ -n "$events" ]]; then
    echo "The pods could not mount their Key Vault secrets: ${events}" >&2
    echo "Check that the app identity has 'Key Vault Secrets User' on the named secret of '${FDAI_KV_NAME}' and that '${FDAI_KV_URI#https://}' resolves to the Private Endpoint from the AKS subnet. Then resume." >&2
  fi
  return 1
}

# fdai_kv_aks_converge <ns> <workload> <secret> [<KEY> <value>]...
# Waits for the workload and proves that its pods started with the values that are in the vault now. A pod
# of the previous rollout can fill the Secret with old values first; then the Secret is replaced again.
fdai_kv_aks_converge() {
  local ns="$1" workload="$2" name="$3" attempt rc
  shift 3
  fdai_kv_aks_rollout "$ns" "$workload" || return 1
  for attempt in 1 2 3; do
    rc=0
    fdai_kv_aks_secret_is_current "$ns" "$name" "$@" || rc=$?
    [[ "$rc" -eq 0 ]] && return 0
    kubectl -n "$ns" delete secret "$name" --ignore-not-found >/dev/null || return 1
    kubectl -n "$ns" rollout restart "$workload" >/dev/null || return 1
    fdai_kv_aks_rollout "$ns" "$workload" || return 1
  done
  rc=0
  fdai_kv_aks_secret_is_current "$ns" "$name" "$@" || rc=$?
  [[ "$rc" -eq 0 ]] && return 0
  echo "ERROR: Kubernetes Secret '${name}' does not carry the current Key Vault values. Resume to try again." >&2
  return 1
}

# fdai_kv_aks_probe_start <ns> <class> <service account> <image> <KEY> [<second class> <KEY>]
# Starts a small pod that reads the keys, to prove the vault path before a running database depends on it.
# The filled Secret lives as long as a pod mounts it, so the caller stops the probe afterwards.
fdai_kv_aks_probe_start() {
  local ns="$1" class="$2" sa="$3" image="$4" key="$5"
  fdai_kv_aks_probe_stop "$ns"
  jq -n --arg sa "$sa" --arg image "$image" '{
      apiVersion:"apps/v1", kind:"Deployment",
      metadata:{name:"fdai-kv-check", labels:{"app.kubernetes.io/part-of":"fdai"}},
      spec:{replicas:1, selector:{matchLabels:{app:"fdai-kv-check"}}, template:{
        metadata:{labels:{app:"fdai-kv-check"}},
        spec:{serviceAccountName:$sa, automountServiceAccountToken:false, terminationGracePeriodSeconds:1,
          securityContext:{runAsNonRoot:true, runAsUser:999, runAsGroup:999, seccompProfile:{type:"RuntimeDefault"}},
          containers:[{name:"check", image:$image, command:["/bin/sleep","3600"],
            resources:{requests:{cpu:"10m",memory:"16Mi"},limits:{cpu:"100m",memory:"64Mi"}},
            securityContext:{allowPrivilegeEscalation:false, readOnlyRootFilesystem:true, capabilities:{drop:["ALL"]}}}]}}}}' \
    | fdai_kv_aks_attach "$class" "$key" \
    | if [[ -n "${6:-}" ]]; then fdai_kv_aks_attach "$6" "$7"; else cat; fi \
    | kubectl -n "$ns" apply -f - >/dev/null || return 1
  fdai_kv_aks_rollout "$ns" deployment/fdai-kv-check 300s >/dev/null
}

fdai_kv_aks_probe_stop() {
  kubectl -n "$1" delete deployment fdai-kv-check --ignore-not-found --wait=false >/dev/null 2>&1 || true
}

# fdai_kv_aks_retire_secret <ns> <secret> [<KEY> <value>]...
# Removes a Secret of an installation from before Key Vault. While another workload still reads it, the
# Secret stays and gets the current values.
fdai_kv_aks_retire_secret() {
  local ns="$1" name="$2" workloads body='{}'
  shift 2
  kubectl -n "$ns" get secret "$name" >/dev/null 2>&1 || return 0
  workloads="$(kubectl -n "$ns" get deployments,statefulsets,daemonsets,cronjobs,jobs -o json 2>/dev/null)" || return 0
  if ! jq -e --arg n "$name" '[.. | objects | (.secretRef?.name, .secretKeyRef?.name, .secretName?)] | index($n) != null' \
    <<<"$workloads" >/dev/null 2>&1; then
    kubectl -n "$ns" delete secret "$name" --ignore-not-found >/dev/null || true
    fdai_kv_log "Removed Kubernetes Secret '${name}'; its values are in Key Vault now."
    return 0
  fi
  while [[ $# -ge 2 ]]; do
    body="$(jq -c --arg k "$1" --rawfile v /dev/fd/3 '.[$k] = $v' <<<"$body" 3< <(printf '%s' "$2"))"
    shift 2
  done
  jq -c --arg n "$name" '{apiVersion:"v1",kind:"Secret",metadata:{name:$n},type:"Opaque",stringData:.}' <<<"$body" \
    | kubectl -n "$ns" apply -f - >/dev/null
}

# Reads an app (JSON) from standard input and prints the settings that expand-enterprise-topology.sh added,
# one NAME=value a line. A redeploy replaces the whole list, so without them Core loses the executor.
fdai_aca_topology_env() {
  jq -r '(.properties.template.containers[0].env // [])[]
    | select(.name | IN("FDAI_EXECUTOR_URL", "FDAI_EXECUTOR_DISPATCH_TOKEN", "FDAI_DOCUMENT_INGESTION_URL"))
    | if .secretRef then "\(.name)=secretref:\(.secretRef)" elif .value then "\(.name)=\(.value)" else empty end'
}

# Adds the executor token of the installed app to the new secret list (standard input). $1: app resource ID.
fdai_aca_keep_executor_token() {
  local secrets
  secrets="$(az_retry rest --method POST --uri "${ARM_ENDPOINT:-https://management.azure.com}$1/listSecrets?api-version=2025-01-01" \
    --query value -o json)" || { echo "ERROR: could not read the executor token of the installed Core." >&2; return 1; }
  # fdai-ignore: fdai-ql/shell-path-traversal reason=jq reads from process substitution, not from a named file
  jq -c --slurpfile old <(fdai_kv_strip_ref_values <<<"$secrets") \
    '. + ($old[0] | map(select(.name == "executor-dispatch-token")))'
}
