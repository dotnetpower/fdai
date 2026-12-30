#!/usr/bin/env bash
# Synthetic mock suite for update-console-azure.sh: an update connects or creates the AI model that an
# installation left out, says why when Azure refuses, and never changes a model that exists.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPTS_DIR="$ROOT/scripts/deployment/azure"
TMPDIR_TEST="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_TEST"' EXIT
export FDAI_SKIP_AI_MODEL=0
# shellcheck source=update-console-mocks.sh
source "$(dirname "${BASH_SOURCE[0]}")/update-console-mocks.sh"
write_catalog "2099-01-01T00:00:00Z" "$MOCK_CATALOG_FILE"
export FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 FDAI_SKIP_M365_MAIL_APP=1 FDAI_SKIP_MAIL_LOGIC_APP=1 FDAI_SKIP_OBSERVER_ACCESS=1
export FDAI_OPENAI_POLL_SECS=0

SUB=11111111-2222-3333-4444-555555555555
GROUP=/subscriptions/$SUB/resourceGroups/rg-fdai-mock
VNET=$GROUP/providers/Microsoft.Network/virtualNetworks/vnet-1
OWN=oai-fdai-koreacentral-$(printf '%s' "$SUB" | sha256sum | cut -c1-6)
OWN_ID=$GROUP/providers/Microsoft.CognitiveServices/accounts/$OWN
export AI_STATE="$TMPDIR_TEST/ai" SUB GROUP VNET OWN OWN_ID
mkdir -p "$AI_STATE" "$TMPDIR_TEST/ai-bin"
# Answers the AI and network calls, and gives everything else to the shared mock.
{ printf '#!/usr/bin/env bash\nREAL_AZ=%q\n' "$MOCK_BIN/az"; cat <<'EOF_AZ'
log() { echo "AZ: $*" >> "$MOCK_LOG"; }
zone=/subscriptions/$SUB/resourceGroups/${MOCK_DNS_RG:-rg-fdai-mock}/providers/Microsoft.Network/privateDnsZones
# A network that drops packets: the call gives no answer. The sleep of this suite returns at once, so take the real one.
[[ -z "${MOCK_HANG:-}" ]] || ! grep -qE "$MOCK_HANG" <<<"$*" || { log "$@"; /bin/sleep 120; exit 1; }
case "$*" in
  "cognitiveservices account list-deleted "*) echo '[]' ;;
  "cognitiveservices account list "*)
    if [[ "${MOCK_AI:-none}" == "error" ]]; then exit 1; fi
    if [[ -e "$AI_STATE/account" ]]; then
      jq -cn --arg id "$OWN_ID" --arg n "$OWN" '[{kind:"OpenAI",resourceGroup:"rg-fdai-mock",name:$n,id:$id,location:"koreacentral",tags:{"fdai:component":"ai-model"},properties:{endpoint:"https://own.openai.azure.com/",publicNetworkAccess:"Disabled"}}]'
    elif [[ "${MOCK_AI:-none}" == "other" ]]; then
      echo '[{"kind":"OpenAI","resourceGroup":"rg-ai","name":"oai-1","id":"/subscriptions/s/resourceGroups/rg-ai/providers/x/accounts/oai-1","location":"koreacentral","properties":{"endpoint":"https://oai-1.openai.azure.com/"}}]'
    else echo '[]'; fi ;;
  "cognitiveservices account deployment list "*)
    if [[ "$*" == *"$OWN"* ]]; then cat "$AI_STATE/deployments" 2>/dev/null || echo '[]'
    else echo '[{"name":"chat","properties":{"provisioningState":"Succeeded","model":{"name":"gpt-5.4"},"capabilities":{"chatCompletion":"true"}}}]'; fi ;;
  "cognitiveservices account deployment create "*)
    log "$@"
    [[ "${MOCK_NO_CREATE:-0}" == "0" ]] || { echo "ERROR: (InsufficientQuota) no quota" >&2; exit 1; }
    echo '[{"name":"fdai-t1-gpt-6-luna","properties":{"provisioningState":"Succeeded","model":{"name":"gpt-6-luna"}}}]' > "$AI_STATE/deployments" ;;
  "cognitiveservices account show "*)
    [[ -e "$AI_STATE/account" ]] || exit 3
    case "$*" in *provisioningState*) echo Succeeded ;; *properties.endpoint*) echo https://own.openai.azure.com/ ;; *) echo "$OWN_ID" ;; esac ;;
  "cognitiveservices model list "*) echo '[{"kind":"OpenAI","model":{"name":"gpt-6-luna","version":"1","isDefaultVersion":true,"lifecycleStatus":"GenerallyAvailable","skus":[{"name":"GlobalStandard","usageName":"q"}]}}]' ;;
  "cognitiveservices usage list "*) echo "[{\"name\":{\"value\":\"q\"},\"limit\":100,\"currentValue\":${MOCK_QUOTA_USED:-0}}]" ;;
  "provider show -n Microsoft.CognitiveServices "*) echo Registered ;;
  "rest --method put "*"/Microsoft.CognitiveServices/accounts/"*) log "$@"; : > "$AI_STATE/account" ;;
  "network private-endpoint list "*)
    [[ -n "${MOCK_PRIVATE:-}" ]] || { echo '[]'; exit 0; }
    jq -cn --arg s "$VNET/subnets/snet-pe" '[{name:"pep-kv",subnet:{id:$s},privateLinkServiceConnections:[{groupIds:["vault"],privateLinkServiceId:"/kv"}]}]' ;;
  "network private-endpoint dns-zone-group list "*"-n "*|"network private-endpoint dns-zone-group list "*)
    if [[ "$*" == *"pep-kv"* ]]; then jq -cn --arg z "$zone/privatelink.vaultcore.azure.net" '[{privateDnsZoneConfigs:[{privateDnsZoneId:$z}]}]'
    elif [[ -e "$AI_STATE/pe" && "$*" == *"[?name=="* ]]; then echo "$zone/privatelink.openai.azure.com"; else echo '[]'; fi ;;
  "network private-endpoint dns-zone-group create "*) log "$@" ;;
  "network private-dns zone show "*) [[ "$*" != *openai* || "${MOCK_OAI_ZONE:-1}" == "1" ]] || exit 3; echo "$zone/privatelink.openai.azure.com" ;;
  "network private-dns link vnet list "*) echo "$VNET" ;;
  "network private-dns record-set "*) echo '[]' ;;
  "network vnet show "*dnsServers*) echo "" ;;
  "network vnet show "*) echo "$VNET" ;;
  "network private-endpoint create "*) log "$@"; [[ "${MOCK_PE:-ok}" == "ok" ]] || { echo "ERROR: (LinkedAuthorizationFailed) no join" >&2; exit 1; }; : > "$AI_STATE/pe" ;;
  "network private-endpoint show "*)
    [[ -e "$AI_STATE/pe" ]] || exit 3
    case "$*" in
      *"--query provisioningState"*) echo Succeeded ;;
      *customDnsConfigs*) echo '[]' ;;
      *) jq -cn --arg id "$OWN_ID" '{provisioningState:"Succeeded",privateLinkServiceConnections:[{privateLinkServiceId:$id,groupIds:["account"]}]}' ;;
    esac ;;
  "role assignment create "*"OpenAI Contributor"*) log "$@" ;;
  "tag update "*) log "$@" ;;
  "group show "*"--query tags"*) echo "${MOCK_GROUP_TAGS:-null}" ;;
  *) exec "$REAL_AZ" "$@" ;;
esac
EOF_AZ
} > "$TMPDIR_TEST/ai-bin/az"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TMPDIR_TEST/ai-bin/sleep"
chmod +x "$TMPDIR_TEST/ai-bin/az" "$TMPDIR_TEST/ai-bin/sleep"
export PATH="$TMPDIR_TEST/ai-bin:$PATH"

# apps <core endpoint=deployment> <operator> <console> [network mode]
apps() {
  jq --arg c "$1" --arg o "$2" --arg w "$3" --arg net "${4:-public}" '
    def bind($v; $id): ($v | split("=")) as $p
      | .identity.userAssignedIdentities = {("/uami/" + $id): {clientId: ("cid-" + $id), principalId: ("p-" + $id)}}
      | .properties.template.containers[0].env = ([{name: "AZURE_CLIENT_ID", value: ("cid-" + $id)}, {name: "FDAI_NETWORK_MODE", value: $net}]
          + (if $v == "" then [] else [{name: "AZURE_OPENAI_ENDPOINT", value: $p[0]}, {name: "AZURE_OPENAI_DEPLOYMENT_NAME", value: $p[1]}] end));
    map(if .name == "ca-custom-core" then bind($c; "core") elif .name == "ca-custom-ops" then bind($o; "ops") else bind($w; "web") end)
  ' "$MOCK_ACA_LIST" > "$MOCK_ACA_LIST.tmp"
  mv "$MOCK_ACA_LIST.tmp" "$MOCK_ACA_LIST"
}
reset() { rm -rf "${AI_STATE:?}"/*; }
wrote() { grep -cE "$1" "$MOCK_LOG" || true; }
told() { grep -oE -- "-n ca-custom-(core|ops|web) .*AZURE_OPENAI_ENDPOINT=$1 FDAI_LLM_ENDPOINT=$1 AZURE_OPENAI_DEPLOYMENT_NAME=$2 " "$MOCK_LOG" | cut -d' ' -f2 | sort -u | paste -sd, -; }
no_change() { [[ "$(wrote "rest --method put|deployment create|private-endpoint create|set-env-vars|role assignment create")" == "0" ]] || oai_fail "nothing may change: $1"; }
ALL=ca-custom-core,ca-custom-ops,ca-custom-web

echo "[test] 1. the plan shows the missing model, and the update creates it and tells every app"
reset; old_images; apps "" "" ""
oai_run 0 --dry-run
oai_has "AI model: WILL BE CREATED: an Azure OpenAI account '$OWN' with one chat model"
no_change "dry run"
MOCK_GROUP_TAGS='{"env":"prd","fdai-installation-report":"off"}' oai_run 0 --yes
grep "rest --method put" "$MOCK_LOG" | grep '"env":"prd"' | grep '"fdai:component":"ai-model"' | grep -vq "installation-report" || oai_fail "tags of the group"
[[ "$(told https://own.openai.azure.com fdai-t1-gpt-6-luna)" == "$ALL" ]] || oai_fail "every app must know the model: $(told https://own.openai.azure.com fdai-t1-gpt-6-luna)"
[[ "$(wrote 'role assignment create .*OpenAI User')" == "3" ]] || oai_fail "every app needs the role"
grep -q "role assignment create .*p-web .*OpenAI Contributor --scope $OWN_ID" "$MOCK_LOG" || oai_fail "the Console may create models in this account"
oai_has "AI model connected in the settings: fdai-t1-gpt-6-luna"; oai_has "over the network was not tested"; oai_has "READY: updated"

echo "[test] 2. an installation on the current release gets its model too, and a second run changes nothing"
reset; current_images; apps "" "" ""
oai_run 0 --yes; oai_has "AI model connected in the settings"
apps "https://own.openai.azure.com=fdai-t1-gpt-6-luna" "https://own.openai.azure.com=fdai-t1-gpt-6-luna" "https://own.openai.azure.com=fdai-t1-gpt-6-luna"
MOCK_ROLE_HELD="p-core p-ops p-web" oai_run 0 --yes
oai_has "AI model: exists; the connection from the apps is not tested"; oai_has "No changes needed"; no_change "ready model"

echo "[test] 3. without quota, or when Azure refuses, the update goes on and names the reason"
reset; old_images; apps "" "" ""
MOCK_QUOTA_USED=100 oai_run 0 --dry-run; oai_has "AI model: MISSING (quota)"
MOCK_QUOTA_USED=100 oai_run 0 --yes
oai_has "WARNING: AI model missing (quota): region koreacentral has no free quota"; oai_has "READY: updated"
[[ "$(wrote "rest --method put")" == "0" ]] || oai_fail "an account without a model helps nobody"
MOCK_NO_CREATE=1 oai_run 0 --yes; oai_has "AI model missing (quota): no chat model could be created"; oai_has "READY: updated"
reset; current_images; apps "" "" ""
MOCK_QUOTA_USED=100 oai_run 0 --yes; oai_has "No changes needed"; oai_has "WARNING: AI model missing (quota)"

echo "[test] 4. the choice of the installation counts, and --ai-model is remembered"
MOCK_GROUP_TAGS='{"fdai-ai-model":"existing"}' oai_run 0 --yes; oai_has "AI model: MISSING (existing_only)"; no_change "only an existing model"
MOCK_GROUP_TAGS='{"fdai-ai-model":"existing"}' oai_run 0 --yes --ai-model auto; oai_has "AI model connected in the settings"
oai_run 0 --yes --skip-ai-model; oai_has "AI model: skipped"; no_change "--skip-ai-model"
oai_run 2 --ai-model other
reset; old_images; apps "" "" ""
oai_run 0 --yes --ai-model existing; grep -q "tag update .*fdai-ai-model=existing" "$MOCK_LOG" || oai_fail "the choice must be stored"

echo "[test] 5. a usable model of the subscription is connected instead of creating one"
reset; old_images; apps "" "" ""
MOCK_AI=other oai_run 0 --yes
oai_has "WILL BE CONNECTED: model 'chat' in account rg-ai/oai-1"
[[ "$(told https://oai-1.openai.azure.com chat)" == "$ALL" && "$(wrote "rest --method put|deployment create")" == "0" ]] || oai_fail "must connect the existing model"

echo "[test] 6. a model that one app uses is shared with the others, and never replaced"
reset; old_images; apps "https://oai-1.openai.azure.com=chat" "" ""
MOCK_AI=other MOCK_ROLE_HELD="p-core" oai_run 0 --yes
oai_has "WILL BE CONNECTED: operator-service console-v1 to the model that core-control-plane uses"
[[ "$(told https://oai-1.openai.azure.com chat)" == "ca-custom-ops,ca-custom-web" ]] || oai_fail "only the unconnected apps"
apps "https://oai-1.openai.azure.com=gone" "https://oai-1.openai.azure.com=gone" "https://oai-1.openai.azure.com=gone"
MOCK_AI=other MOCK_ROLE_HELD="p-core p-ops p-web" oai_run 0 --yes
oai_has "the model deployment 'gone' does not exist any more in the account oai-1"
[[ "$(wrote "AZURE_OPENAI_ENDPOINT=|deployment create")" == "0" ]] || oai_fail "a model that somebody chose must stay"

echo "[test] 7. a deleted model in the own account is created again"
reset; : > "$AI_STATE/account"; old_images
O="https://own.openai.azure.com=old-name"; apps "$O" "$O" "$O"
MOCK_ROLE_HELD="p-core p-ops p-web" oai_run 0 --yes
[[ "$(told https://own.openai.azure.com fdai-t1-gpt-6-luna)" == "$ALL" && "$(wrote "rest --method put")" == "0" ]] || oai_fail "the account stays, the model comes back"

echo "[test] 8. a private installation gets a private endpoint in its own network, or an exact reason"
reset; old_images; apps "" "" "" private-backends
export MOCK_PRIVATE=1
oai_run 0 --yes
grep "rest --method put" "$MOCK_LOG" | grep -q '"publicNetworkAccess":"Disabled"' || oai_fail "public access must be off"
grep -q "private-endpoint create .*-n pep-$OWN-ai .*--vnet-name vnet-1 --subnet snet-pe .*--private-connection-resource-id $OWN_ID" "$MOCK_LOG" || oai_fail "private endpoint"
oai_has "AI model connected in the settings"
reset; MOCK_PE=fail oai_run 0 --yes
oai_has "AI model missing (network): the model exists, but the private endpoint"; oai_has "no join"; oai_has "READY: updated"
[[ "$(wrote "AZURE_OPENAI_ENDPOINT=")" == "0" ]] || oai_fail "no app may get an address that it can't reach"
reset; MOCK_DNS_RG=rg-hub MOCK_OAI_ZONE=0 oai_run 0 --yes
oai_has "AI model missing (dns_zone): the private DNS zone 'privatelink.openai.azure.com' does not exist in resource group 'rg-hub'"
[[ "$(wrote "rest --method put")" == "0" ]] || oai_fail "nothing may be created without the zone"
unset MOCK_PRIVATE

echo "[test] 9. when Azure gives no answer, the update stops waiting, finishes, and keeps an existing connection"
export FDAI_AI_MODEL_READ_SECS=4 FDAI_AI_MODEL_CREATE_SECS=4
hang() { # <pattern> : a complete update must end long before the first call without an answer would
  local began=$SECONDS
  MOCK_HANG="$1" MOCK_ROLE_HELD="p-core p-ops p-web" oai_run 0 --yes
  [[ $((SECONDS - began)) -lt 90 ]] || oai_fail "the update waited $((SECONDS - began)) s for: $1"
  oai_has "READY: updated"
}
for calls in "^cognitiveservices " "cognitiveservices (model|usage) list" "rest --method put .*CognitiveServices" "account deployment create" "account show .*provisioningState"; do
  reset; old_images; apps "" "" ""
  hang "$calls"
  oai_has "AI model missing (network): Azure did not answer in time"
  [[ "$(wrote "AZURE_OPENAI_ENDPOINT=")" == "0" ]] || oai_fail "no app may get a model that is not there: $calls"
done
reset; old_images; apps "" "" "" private-backends
MOCK_PRIVATE=1 hang "private-endpoint create"; oai_has "AI model missing (network)"
[[ "$(wrote "AZURE_OPENAI_ENDPOINT=")" == "0" ]] || oai_fail "no app may get an address that it can't reach"
reset; old_images; O="https://oai-1.openai.azure.com=chat"; apps "$O" "$O" "$O"
hang "^cognitiveservices "
[[ "$(wrote "AZURE_OPENAI_|rest --method put|deployment create")" == "0" ]] || oai_fail "an existing connection must stay"

echo "[test] PASS: the AI model checks of the update passed."
