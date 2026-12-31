#!/usr/bin/env bash
# The AI model of one FDAI installation: find a usable one, or create an account with one chat model.
# The installer and the updater share this file, so an update can create what an installation left out.
#
# Uses SUB_ID, RG, REGION, NETWORK_MODE, PRIVATE_DNS_MODE, PRIVATE_DNS_RG, AI_MODEL_MODE (auto|existing),
# AI_ACCOUNT_NAME, az_tags_json_for_component of the caller, and FDAI_LOG_TAG.
# Sets OAI_RG, OAI_NAME, OAI_ID, OAI_ENDPOINT and OAI_DEPLOYMENT. Without a usable model it sets
# OAI_UNBOUND_CODE and OAI_UNBOUND_REASON instead. A missing model never stops the caller.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# The same order as the OpenAI models of t1.judge in rule-catalog/llm-registry.yaml (checked by a test).
OAI_MODEL_PREFERENCE=(gpt-6-luna gpt-5.6-luna gpt-5.4-mini gpt-5.4-nano gpt-5-mini gpt-5-nano)
# All of them bill per token. A policy can forbid the first one, and each has its own quota.
OAI_SKU_PREFERENCE=(GlobalStandard DataZoneStandard Standard)
OAI_MIN_CAPACITY=10
# The choice "--ai-model existing" of the installation, kept on the resource group for later updates.
FDAI_AI_MODEL_TAG="fdai-ai-model"
FDAI_OPENAI_MANAGER_ROLE="Cognitive Services OpenAI Contributor"

# openai_unbound <code> <reason>. The Hub and the update screen translate the code:
# quota, region, dns_zone, network, policy, permission, unreadable, existing_only, create_failed.
openai_unbound() {
  OAI_UNBOUND_CODE="$1"
  OAI_UNBOUND_REASON="$2"
  if [[ -n "$1" ]] && openai_time_is_up; then
    OAI_UNBOUND_CODE=network
    OAI_UNBOUND_REASON="Azure did not answer in time, so this step stopped (${2%.})"
  fi
}

# The caller sets FDAI_AZ_DEADLINE around the work on the model, so that it never holds up an update for long.
FDAI_AI_MODEL_READ_SECS="${FDAI_AI_MODEL_READ_SECS:-120}"
FDAI_AI_MODEL_CREATE_SECS="${FDAI_AI_MODEL_CREATE_SECS:-600}"
openai_time_is_up() { [[ -n "${FDAI_AZ_DEADLINE:-}" && "$SECONDS" -ge "$FDAI_AZ_DEADLINE" ]]; }

# The one line that says why no model is connected. The Hub reads "AI model missing (<code>):".
openai_missing_message() {
  printf 'AI model missing (%s): %s. AI chat returns only a fixed status message until a model is connected. After you fix the cause, run an update: it creates the model. You can also connect a model in the Console under Settings, AI models.' \
    "${OAI_UNBOUND_CODE:-unreadable}" "${OAI_UNBOUND_REASON:-no endpoint or chat deployment is configured}"
}

first_error_line() {
  local line
  line="$(grep -vE '^(WARNING|[[:space:]]*$)' <<<"$1" | head -n 1 | cut -c1-300 || true)"
  printf '%s' "${line#ERROR: }"
}

# Prints the reason code for an error of Azure.
openai_error_code() {
  if grep -qiE 'RequestDisallowedByPolicy|disallowed by policy' <<<"$1"; then echo policy
  elif grep -qiE 'quota|InsufficientCapacity' <<<"$1"; then echo quota
  elif grep -qiE 'AuthorizationFailed|does not have authorization|Forbidden' <<<"$1"; then echo permission
  else echo create_failed; fi
}

# Picks the best chat-capable deployment name from an `account deployment list` JSON on stdin.
pick_openai_chat_deployment() {
  jq -r '
    [ .[]
      | select((.properties.provisioningState // "Succeeded") == "Succeeded")
      # Azure states what a model can do. A model that only offers the Responses API does not answer the chat.
      | select((.properties.capabilities // {}) as $c | ($c | length) == 0 or (($c.chatCompletion // "false") | tostring | ascii_downcase) == "true")
      | { name: .name, model: ((.properties.model.name // .name) | ascii_downcase) }
      | select((.model | test("embed|whisper|tts|dall-e|image|sora|speech|transcribe|audio|realtime|moderation|rerank|ocr|codex|deep-research|computer-use|model-router|-pro($|-)")) | not)
      | . + { score: (
          if (.name | ascii_downcase | test("gpt-6-luna|t1-gpt-6|gpt-5\\.4|t2\\.reasoner")) then 100
          elif (.model | test("gpt-6|gpt-5|gpt-4\\.1|gpt-4o|gpt-chat")) then 80
          elif (.model | test("gpt-|phi-4|mai-")) then 50
          else 20 end
        ) }
    ] | sort_by(-.score) | .[0].name // empty
  ' 2>/dev/null || true
}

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

# openai_closed_account_resolves <endpoint>: an account without public access works only when the private DNS
# zone of this installation already knows its name.
openai_closed_account_resolves() {
  local host="${1#https://}" dns_rg="$RG"
  [[ "$NETWORK_MODE" != "public" ]] || return 1
  [[ "$PRIVATE_DNS_MODE" == "existing" && -n "$PRIVATE_DNS_RG" ]] && dns_rg="$PRIVATE_DNS_RG"
  az network private-dns record-set a show -g "$dns_rg" -z "$(openai_private_dns_zone)" -n "${host%%.*}" -o none >/dev/null 2>&1 </dev/null
}

# Looks for an account with a chat model in this subscription, and creates one in mode "auto".
discover_openai_account() {
  local FDAI_AZ_DEADLINE="${FDAI_AZ_DEADLINE:-$((SECONDS + FDAI_AI_MODEL_CREATE_SECS))}"
  local accounts cand_rg cand_name cand_id cand_ep cand_closed cand_ours cand_dep skipped=""
  if ! accounts="$(az cognitiveservices account list -o json 2>/dev/null)"; then
    openai_unbound unreadable "could not list Azure OpenAI accounts in subscription ${SUB_ID}"
    return 0
  fi
  while IFS=$'\t' read -r cand_rg cand_name cand_id cand_ep cand_closed cand_ours; do
    [[ -n "$cand_rg" && -n "$cand_name" && -n "$cand_ep" ]] || continue
    # An earlier run can have used another name for the account of this installation.
    [[ "$cand_ours" != "true" ]] || AI_ACCOUNT_NAME="$cand_name"
    if [[ "$AI_MODEL_MODE" == "auto" && "$cand_closed" == "true" && "$cand_ours" != "true" ]] && ! openai_closed_account_resolves "$cand_ep"; then
      skipped="${skipped:-${cand_rg}/${cand_name}}"
      continue
    fi
    cand_dep="$( (az cognitiveservices account deployment list -g "$cand_rg" -n "$cand_name" -o json 2>/dev/null </dev/null || echo '[]') | pick_openai_chat_deployment)"
    [[ -n "$cand_dep" ]] || continue
    OAI_RG="$cand_rg"
    OAI_NAME="$cand_name"
    OAI_ID="$cand_id"
    OAI_ENDPOINT="${cand_ep%/}"
    OAI_DEPLOYMENT="${OAI_DEPLOYMENT:-$cand_dep}"
    openai_unbound "" ""
    [[ "$cand_ours" != "true" || "$NETWORK_MODE" == "public" ]] || openai_adopt_endpoint_name
    return 0
  done < <(jq -r --arg reg "$REGION" --arg rg "$RG" '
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
          closed: (((.properties.publicNetworkAccess // "Enabled") | ascii_downcase) == "disabled"
            or ((.properties.networkAcls.defaultAction // "Allow") | ascii_downcase) == "deny"),
          ours: $fdai,
          prio: (
            (if $fdai then 1000 else 0 end)
            + (if .kind == "OpenAI" then 100 else 50 end)
            + (if ((.location // "") | ascii_downcase) == ($reg | ascii_downcase) then 30 else 0 end)
          )
        }
      | select(.ep != "")
    ] | sort_by(-.prio) | .[] | [.rg, .name, .id, .ep, .closed, .ours] | @tsv
  ' <<<"$accounts" 2>/dev/null || true)
  if jq -e 'any(.[]; .kind == "OpenAI" or .kind == "AIServices")' >/dev/null 2>&1 <<<"$accounts"; then
    openai_unbound existing_only "no usable chat model deployment was found in the Azure OpenAI accounts of subscription ${SUB_ID}"
  else
    openai_unbound existing_only "subscription ${SUB_ID} has no Azure OpenAI or AI Services account"
  fi
  if [[ "$AI_MODEL_MODE" != "auto" ]]; then
    OAI_UNBOUND_REASON+=", and this installation may only use an existing one"
    return 0
  fi
  create_openai_account
  if [[ -n "$OAI_UNBOUND_CODE" && -n "$skipped" ]]; then
    OAI_UNBOUND_REASON+=". The account ${skipped} was not used, because it accepts only private connections and the private DNS zone of this installation does not know it"
  fi
}

# Prints "<model> <version> <capacity> <sku>" (tab separated) for each preferred model that this region offers
# with free quota. One capacity unit is 1,000 tokens per minute; it limits the speed and costs nothing.
# Returns 1 when the models can't be read, 3 when the region offers none, 4 when only the quota is missing.
openai_model_candidates() {
  local models usage offers
  models="$(az cognitiveservices model list -l "$REGION" -o json 2>/dev/null)" || return 1
  usage="$(az cognitiveservices usage list -l "$REGION" -o json 2>/dev/null)" || usage='[]'
  offers="$(jq -cs --argjson min "$OAI_MIN_CAPACITY" --arg skus "${OAI_SKU_PREFERENCE[*]}" '
    (.[0] // []) as $models
    | ((.[1] // []) | map({key: .name.value, value: ((.limit // 0) - (.currentValue // 0))}) | from_entries) as $free
    | [ ($skus | split(" "))[] as $sku | $ARGS.positional[] as $want
        | [ $models[]
            | select(.kind == "OpenAI" and .model.name == $want and .model.lifecycleStatus == "GenerallyAvailable")
            | .model as $m | ($m.skus // [])[] | select(.name == $sku)
            | { model: $want, sku: $sku, default: ($m.isDefaultVersion // false), version: $m.version,
                free: (if ($free | length) == 0 then 100 else ($free[.usageName] // 0) end) } ]
        | sort_by([.default, .version]) | last // empty ]
    | {offered: length, usable: map(select(.free >= $min))}
  ' --args "${OAI_MODEL_PREFERENCE[@]}" <<<"${models:-[]}"$'\n'"${usage:-[]}")" || return 1
  [[ "$(jq '.offered' <<<"$offers")" != "0" ]] || return 3
  [[ "$(jq '.usable | length' <<<"$offers")" != "0" ]] || return 4
  jq -r '.usable[] | [.model, .version, ([.free, 200] | min | floor), .sku] | @tsv' <<<"$offers"
}

# A deleted account keeps its quota until it is purged. Prints a sentence when this region has such accounts.
openai_deleted_accounts_hint() {
  local count
  count="$(az cognitiveservices account list-deleted -o json 2>/dev/null </dev/null \
    | jq -r --arg r "$REGION" '[.[]? | select(((.location // "") | ascii_downcase | gsub(" "; "")) == ($r | ascii_downcase))] | length' 2>/dev/null || true)"
  [[ "$count" =~ ^[1-9][0-9]*$ ]] || return 0
  printf ' %s deleted AI accounts in this region can still hold quota for up to 48 hours: list them with az cognitiveservices account list-deleted, and purge the ones you do not need.' "$count"
}

openai_quota_reason() {
  printf "region %s has no free quota for %s in this subscription. Request quota in the Azure portal (Azure OpenAI, Quotas), or delete a model deployment that nobody uses.%s" \
    "$REGION" "${OAI_MODEL_PREFERENCE[*]}" "$(openai_deleted_accounts_hint)"
}

# put_openai_account <json body> : creates or changes the account and waits until Azure finished it.
# Prints the error of Azure and returns 1 when that failed.
put_openai_account() {
  local err state="" from
  from="$(date +%s)"
  err="$(az rest --method put --url "${FDAI_ARM_ENDPOINT:-https://management.azure.com}$(openai_own_account_id)?api-version=2024-10-01" \
    --headers "Content-Type=application/json" --body "$1" -o none 2>&1)" || { printf '%s\n' "$err"; return 1; }
  for _ in $(seq 1 60); do
    state="$(az cognitiveservices account show -g "$RG" -n "$AI_ACCOUNT_NAME" --query properties.provisioningState -o tsv 2>/dev/null || true)"
    case "$state" in
      Succeeded)
        ! declare -F fdai_installation_act >/dev/null || fdai_installation_act ai-account "$from" "$(openai_own_account_id)"
        return 0 ;;
      Failed|Canceled) break ;;
    esac
    ! openai_time_is_up || break
    sleep "${FDAI_OPENAI_POLL_SECS:-5}"
  done
  echo "the account is in state '${state:-unknown}'"
  return 1
}

# Creates the account and one chat model for this installation. It never stops the caller: a failure only
# sets the reason, and a later run continues with what is missing.
create_openai_account() {
  local FDAI_AZ_DEADLINE="${FDAI_AZ_DEADLINE:-$((SECONDS + FDAI_AI_MODEL_CREATE_SECS))}"
  local access="Enabled" zone domain body err="" candidates="" rc=0 model version capacity sku size from
  zone="$(openai_private_dns_zone)"
  if [[ "$NETWORK_MODE" != "public" ]]; then
    access="Disabled"
    if [[ "$PRIVATE_DNS_MODE" == "existing" ]] && ! az network private-dns zone show -g "$PRIVATE_DNS_RG" -n "$zone" >/dev/null 2>&1; then
      openai_unbound dns_zone "no AI account was created, because the private DNS zone '${zone}' does not exist in resource group '${PRIVATE_DNS_RG}'. Create this zone there"
      return 0
    fi
  fi
  echo "[${FDAI_LOG_TAG}] No usable AI model exists (${OAI_UNBOUND_REASON}); creating account '${AI_ACCOUNT_NAME}' with one chat model. Turn this off with --ai-model existing."
  if [[ "$(az provider show -n Microsoft.CognitiveServices --query registrationState -o tsv 2>/dev/null || true)" != "Registered" ]] \
    && ! err="$(az provider register -n Microsoft.CognitiveServices --wait 2>&1)"; then
    openai_unbound permission "no AI account was created, because the resource provider could not be registered ($(first_error_line "$err")). A subscription Contributor can run: az provider register -n Microsoft.CognitiveServices --subscription ${SUB_ID}"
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
        openai_unbound "$(openai_error_code "$err")" "the AI account '${AI_ACCOUNT_NAME}' could not be created ($(first_error_line "$err"))"
        return 0
      fi
      echo "[${FDAI_LOG_TAG}] Restored the deleted AI account '${AI_ACCOUNT_NAME}'."
    fi
  fi
  candidates="$(openai_model_candidates)" || rc=$?
  case "$rc" in
    0) ;;
    3) openai_unbound region "the AI account '${AI_ACCOUNT_NAME}' has no chat model, because region ${REGION} offers none of ${OAI_MODEL_PREFERENCE[*]}. Use a model in another region: create it, then connect it in the Console"
      return 0 ;;
    4) openai_unbound quota "the AI account '${AI_ACCOUNT_NAME}' has no chat model, because $(openai_quota_reason)"
      return 0 ;;
    *) openai_unbound unreadable "the AI account '${AI_ACCOUNT_NAME}' has no chat model, because the models of region ${REGION} could not be read"
      return 0 ;;
  esac
  while IFS=$'\t' read -r model version capacity sku; do
    ! openai_time_is_up || break
    for size in "$capacity" "$OAI_MIN_CAPACITY"; do
      from="$(date +%s)"
      if err="$(az cognitiveservices account deployment create -g "$RG" -n "$AI_ACCOUNT_NAME" --deployment-name "fdai-t1-${model}" \
        --model-name "$model" --model-version "$version" --model-format OpenAI \
        --sku-name "$sku" --sku-capacity "$size" -o none 2>&1 </dev/null)"; then
        ! declare -F fdai_installation_act >/dev/null || fdai_installation_act ai-model "$from" "$(openai_own_account_id)/deployments/fdai-t1-${model}"
        OAI_RG="$RG"
        OAI_NAME="$AI_ACCOUNT_NAME"
        OAI_ID="$(openai_own_account_id)"
        OAI_ENDPOINT="$(az cognitiveservices account show -g "$RG" -n "$AI_ACCOUNT_NAME" --query properties.endpoint -o tsv </dev/null)" || OAI_ENDPOINT=""
        OAI_ENDPOINT="${OAI_ENDPOINT%/}"
        if [[ -z "$OAI_ENDPOINT" ]]; then
          openai_unbound unreadable "the AI account '${AI_ACCOUNT_NAME}' was created, but its address could not be read"
          return 0
        fi
        OAI_DEPLOYMENT="fdai-t1-${model}"
        openai_unbound "" ""
        echo "[${FDAI_LOG_TAG}] Created AI model '${OAI_DEPLOYMENT}' (${model} ${version}, ${sku}, up to ${size}K tokens per minute) in '${AI_ACCOUNT_NAME}'."
        return 0
      fi
      # Another installation can have taken the quota since it was read, so a small request may still fit.
      [[ "$(openai_error_code "$err")" == "quota" && "$capacity" -gt "$OAI_MIN_CAPACITY" ]] || break
    done
    echo "[${FDAI_LOG_TAG}] NOTE: model ${model} (${sku}) could not be created ($(first_error_line "$err")); trying the next one." >&2
  done <<<"$candidates"
  openai_unbound "$(openai_error_code "$err")" "no chat model could be created in the AI account '${AI_ACCOUNT_NAME}' ($(first_error_line "$err"))"
}

# openai_allow_console_models <console principal id> <account id>: the Console can create a model in the account
# of this installation, after an Owner approved it there. The role covers model deployments and calls only, not
# the account, its network or its keys. Returns 1 with the error of Azure when the grant failed.
openai_allow_console_models() {
  local roles err
  roles="$(az role assignment list --assignee "$1" --scope "$2" --include-inherited --subscription "$SUB_ID" \
    --query "[].roleDefinitionName" -o json 2>/dev/null)" || roles='[]'
  ! jq -e --arg r "$FDAI_OPENAI_MANAGER_ROLE" 'any(.[]; IN($r, "Cognitive Services Contributor", "Contributor", "Owner"))' >/dev/null 2>&1 <<<"${roles:-[]}" || return 0
  err="$(az role assignment create --assignee-object-id "$1" --assignee-principal-type ServicePrincipal \
    --role "$FDAI_OPENAI_MANAGER_ROLE" --scope "$2" --subscription "$SUB_ID" -o none 2>&1)" && return 0
  ! grep -qi "RoleAssignmentExists" <<<"$err" || return 0
  first_error_line "$err" >&2
  return 1
}

# fdai_ai_model_remember <mode>: stores "existing" on the resource group, or takes it back. Best effort.
fdai_ai_model_remember() {
  local now
  now="$(az group show -n "$RG" --query "tags.\"${FDAI_AI_MODEL_TAG}\"" -o tsv 2>/dev/null </dev/null || true)"
  [[ "$now" != "None" && "$now" != "null" ]] || now=""
  [[ "${now:-auto}" != "$1" ]] || return 0
  az tag update --resource-id "/subscriptions/${SUB_ID}/resourceGroups/${RG}" --operation Merge \
    --tags "${FDAI_AI_MODEL_TAG}=$1" -o none >/dev/null 2>&1 </dev/null \
    || echo "[${FDAI_LOG_TAG}] WARNING: the choice '--ai-model $1' could not be stored on resource group '${RG}'. Give the option again at the next update." >&2
}

# openai_adopt_endpoint_name: uses the private endpoint that this group already has for the account, whatever its name.
openai_adopt_endpoint_name() {
  local name
  name="$(az network private-endpoint list -g "$RG" -o json 2>/dev/null </dev/null | jq -r --arg id "$OAI_ID" '
    [.[]? | select(any((.privateLinkServiceConnections // [])[]; ((.privateLinkServiceId // "") | ascii_downcase) == ($id | ascii_downcase))) | .name][0] // empty' 2>/dev/null || true)"
  [[ -z "$name" ]] || PE_AI_NAME="$name"
}

# openai_network_of_installation <recorded network mode>: finds the network of an installed FDAI from its other
# private endpoints. Sets NETWORK_MODE, PRIVATE_DNS_MODE, PRIVATE_DNS_RG, SKIP_DNS_VNET_LINK, OAI_VNET and
# OAI_PE_SUBNET. Returns 1 with a reason when a private installation does not show its network.
openai_network_of_installation() {
  local endpoints subnet vnet_id name zone linked
  NETWORK_MODE="${1:-}" PRIVATE_DNS_MODE=auto PRIVATE_DNS_RG="" SKIP_DNS_VNET_LINK=0 OAI_VNET="" OAI_PE_SUBNET=""
  [[ "$NETWORK_MODE" != "public" ]] || return 0
  if ! endpoints="$(az network private-endpoint list -g "$RG" -o json 2>/dev/null </dev/null)"; then
    openai_unbound network "the private endpoints in resource group '${RG}' could not be read"
    return 1
  fi
  # Installations before the network mode was recorded: no private endpoint means a public network.
  if [[ -z "$NETWORK_MODE" ]]; then
    if [[ "$(jq 'length' <<<"${endpoints:-[]}")" == "0" ]]; then NETWORK_MODE=public; return 0; fi
    NETWORK_MODE=private-backends
  fi
  IFS=$'\t' read -r name subnet < <(jq -r '
    [ .[] | ((.privateLinkServiceConnections // [])[0].groupIds[0] // "") as $g
      | select($g | IN("vault", "registry", "file", "postgresqlServer")) | [.name, (.subnet.id // "")] ][0] // empty | @tsv' <<<"${endpoints:-[]}") || true
  if [[ "$subnet" =~ ^(/subscriptions/[^/]+/resourceGroups/([^/]+)/providers/Microsoft.Network/virtualNetworks/([^/]+))/subnets/([^/]+)$ && "${BASH_REMATCH[2],,}" == "${RG,,}" ]]; then
    vnet_id="${BASH_REMATCH[1]}" OAI_VNET="${BASH_REMATCH[3]}" OAI_PE_SUBNET="${BASH_REMATCH[4]}"
  else
    openai_unbound network "the network for the private endpoint of an AI account was not found in resource group '${RG}'. Rerun the installation with its original options"
    return 1
  fi
  zone="$(az network private-endpoint dns-zone-group list -g "$RG" --endpoint-name "$name" -o json 2>/dev/null </dev/null \
    | jq -r '[.[]?.privateDnsZoneConfigs[]?.privateDnsZoneId][0] // empty' 2>/dev/null || true)"
  if [[ ! "$zone" =~ ^/subscriptions/([^/]+)/resourceGroups/([^/]+)/providers/Microsoft.Network/privateDnsZones/([^/]+)$ || "${BASH_REMATCH[1],,}" != "${SUB_ID,,}" ]]; then
    openai_unbound dns_zone "the private DNS zones of this installation are managed elsewhere, so the name of a new AI account would not resolve. Create an account with a private endpoint there, then connect it in the Console"
    return 1
  fi
  if [[ "${BASH_REMATCH[2],,}" != "${RG,,}" ]]; then
    PRIVATE_DNS_MODE=existing PRIVATE_DNS_RG="${BASH_REMATCH[2]}"
    # Without a link to this network, a central DNS server resolves the zones, and it does so for a new one too.
    linked="$(az network private-dns link vnet list -g "$PRIVATE_DNS_RG" -z "${BASH_REMATCH[3]}" --query "[].virtualNetwork.id" -o tsv 2>/dev/null </dev/null || true)"
    grep -Fxiq "$vnet_id" <<<"$linked" || SKIP_DNS_VNET_LINK=1
  fi
}
