#!/usr/bin/env bash
# Mocked regression suite for the Azure OpenAI binding in deploy-console-azure.sh. Zero live Azure calls.
# Runs the real discovery block and binding functions, extracted from the script, against a fake `az`.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SCRIPT="${FDAI_TEST_DEPLOY_SCRIPT:-$ROOT/scripts/deployment/azure/deploy-console-azure.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; [[ ! -f "$T/out" ]] || cat "$T/out" >&2; exit 1; }
has() { grep -Fq -- "$1" "$T/out" || fail "$2 (missing: $1)"; }
hasnt() { ! grep -Fq -- "$1" "$T/out" || fail "$2 (unexpected: $1)"; }

mkdir -p "$T/bin"
cat > "$T/bin/az" <<'EOF_AZ'
#!/usr/bin/env bash
principal=""
args=("$@")
for ((i = 0; i < ${#args[@]}; i++)); do
  case "${args[$i]}" in --assignee|--assignee-object-id) principal="${args[$((i + 1))]}" ;; esac
done
echo "$*" >> "$AZ_LOG"
case "$1 $2 $3" in
  "cognitiveservices account show")
    if [[ "$*" == *"-n oai-own"* ]]; then
      [[ -e "$AZ_LOG.account" ]] || exit 3
      case "$*" in
        *provisioningState*) echo "${MOCK_ACCOUNT_STATE:-Succeeded}" ;;
        *properties.endpoint*) echo "https://oai-own-abc123.openai.azure.com/" ;;
        *) echo /own ;;
      esac
    else echo "${MOCK_PUBLIC_ACCESS:-Enabled}"; fi ;;
  "network private-dns zone") exit 1 ;;
  "network private-dns record-set") [[ "${MOCK_DNS_RECORD:-none}" == "found" ]] ;;
  "cognitiveservices account list-deleted") echo "${MOCK_DELETED:-[]}" ;;
  "provider show -n") echo "${MOCK_PROVIDER:-Registered}" ;;
  "provider register -n") [[ "${MOCK_REGISTER:-ok}" == "ok" ]] || { echo "ERROR: (AuthorizationFailed) no register/action" >&2; exit 1; } ;;
  "rest --method put")
    if [[ "${MOCK_CREATE:-ok}" == "denied" ]]; then echo "ERROR: Forbidden({\"code\":\"RequestDisallowedByPolicy\"})" >&2; exit 1; fi
    if [[ "${MOCK_CREATE:-ok}" == "deleted" && ! -e "$AZ_LOG.restored" ]]; then
      [[ "$*" == *'"restore":true'* ]] || { echo "ERROR: Conflict({\"code\":\"FlagMustBeSetForRestore\"})" >&2; exit 1; }
      : > "$AZ_LOG.restored"
    fi
    : > "$AZ_LOG.account" ;;
  "cognitiveservices model list") cat "$MODELS" ;;
  "cognitiveservices usage list") cat "$USAGE" ;;
  "rest --method POST")
    # Resource Graph: an account in another subscription
    [[ "${MOCK_GRAPH:-found}" != "error" ]] || exit 1
    [[ "$*" == *"https://remote.openai.azure.com"* || "$*" == *"=~ 'remote'"* ]] || { echo '{"data":[]}'; exit 0; }
    echo '{"data":[{"id":"/subscriptions/sub-2/oai-remote","name":"oai-remote","resourceGroup":"rg-remote","properties":{"customSubDomainName":"remote","endpoint":"https://remote.openai.azure.com/"}}]}' ;;
  "containerapp show -g")
    case "${MOCK_APPS:-none}" in
      none) echo "ERROR: The containerapp does not exist" >&2; exit 3 ;;
      error) echo "ERROR: (AuthorizationFailed) denied" >&2; exit 1 ;;
      plain) echo '[{"name":"HOST","value":"0.0.0.0"},{"name":"S","secretRef":"x"}]' ;;
      *) printf '[{"name":"S","secretRef":"x"},{"name":"AZURE_OPENAI_ENDPOINT","value":"%s"},{"name":"AZURE_OPENAI_DEPLOYMENT_NAME","value":"kept"},{"name":"AZURE_OPENAI_API_VERSION","value":"2099-01-01"}]\n' "$MOCK_APPS" ;;
    esac ;;
  "aks show -g")
    [[ "${MOCK_AKS:-ok}" != "missing" ]] || { echo "ERROR: (ResourceNotFound) aks-1 was not found" >&2; exit 3; }
    [[ "${MOCK_AKS:-ok}" == "ok" ]] || { echo "ERROR: (AuthorizationFailed) denied" >&2; exit 1; }
    echo "/subscriptions/sub-1/aks-1" ;;
  "aks get-credentials -g") [[ "${MOCK_AKS_CREDS:-ok}" == "ok" ]] ;;
  "cognitiveservices account list")
    [[ "${MOCK_ACCOUNTS:-one}" != "error" ]] || exit 1
    [[ "${MOCK_ACCOUNTS:-one}" != "none" ]] || { echo '[]'; exit 0; }
    if [[ "${MOCK_ACCOUNTS:-one}" == "other-fdai" ]]; then
      echo '[{"kind":"OpenAI","resourceGroup":"rg-other","name":"oai-x","id":"/x","location":"koreacentral","tags":{"fdai:component":"ai-model"},"properties":{"endpoint":"https://x.example/"}}]'; exit 0
    fi
    if [[ "${MOCK_ACCOUNTS:-one}" == "closed" ]]; then
      echo '[{"kind":"OpenAI","resourceGroup":"rg-ai","name":"oai-1","id":"/subscriptions/sub-1/oai-1","location":"koreacentral","properties":{"endpoint":"https://oai-1.example/","publicNetworkAccess":"Disabled"}}]'; exit 0
    fi
    if [[ "${MOCK_ACCOUNTS:-one}" == "renamed" ]]; then
      echo '[{"kind":"OpenAI","resourceGroup":"rg-test","name":"oai-old","id":"/subscriptions/sub-1/resourceGroups/rg-test/providers/Microsoft.CognitiveServices/accounts/oai-old","location":"koreacentral","tags":{"fdai:component":"ai-model"},"properties":{"endpoint":"https://oai-old.example/","publicNetworkAccess":"Disabled"}}]'; exit 0
    fi
    if [[ "${MOCK_ACCOUNTS:-one}" == "own" ]]; then
      echo '[{"kind":"OpenAI","resourceGroup":"rg-ai","name":"oai-1","id":"/subscriptions/sub-1/oai-1","location":"koreacentral","properties":{"endpoint":"https://oai-1.example/"}},
        {"kind":"OpenAI","resourceGroup":"RG-test","name":"oai-own","id":"/subscriptions/sub-1/resourceGroups/RG-test/providers/Microsoft.CognitiveServices/accounts/oai-own","location":"koreacentral","tags":{"fdai:component":"ai-model"},"properties":{"endpoint":"https://oai-own-abc123.openai.azure.com/"}}]'; exit 0
    fi
    echo '[{"kind":"OpenAI","resourceGroup":"rg-ai","name":"oai-1","id":"/subscriptions/sub-1/oai-1","location":"koreacentral","properties":{"endpoint":"https://oai-1.example/"}}]' ;;
  "cognitiveservices account deployment")
    if [[ "$4" == "create" ]]; then
      if [[ -n "${MOCK_NO_SKU:-}" && "$*" == *"--sku-name ${MOCK_NO_SKU} "* ]]; then echo "ERROR: (RequestDisallowedByPolicy) disallowed by policy" >&2; exit 1; fi
      if [[ -n "${MOCK_MAX_CAPACITY:-}" && "$(sed -E 's/.*--sku-capacity ([0-9]+).*/\1/' <<<"$*")" -gt "$MOCK_MAX_CAPACITY" ]]; then echo "ERROR: (InsufficientQuota) no quota" >&2; exit 1; fi
      if [[ " ${MOCK_NO_MODEL:-} " == *" $(sed -E 's/.*--model-name ([^ ]+).*/\1/' <<<"$*") "* ]]; then echo "ERROR: (InsufficientQuota) no quota" >&2; exit 1; fi
      exit 0
    fi
    if [[ -n "${MOCK_DEPLOYMENTS:-}" ]]; then echo "$MOCK_DEPLOYMENTS"; exit 0; fi
    model="gpt-5.4"; [[ "${MOCK_ACCOUNTS:-one}" != "embedding" ]] || model="text-embedding-3-large"
    printf '[{"name":"dep-1","properties":{"provisioningState":"Succeeded","model":{"name":"%s"}}}]\n' "$model" ;;
  "role assignment list")
    [[ "${MOCK_ROLE_READ:-ok}" == "ok" ]] || { echo "ERROR: (AuthorizationFailed) denied" >&2; exit 1; }
    held=0; ! grep -qx "$principal" "$ROLES" || held=1
    if [[ "$*" == *"--include-inherited"* ]]; then
      if [[ "$held" -eq 1 ]]; then echo '["Cognitive Services OpenAI User"]'; else echo "${MOCK_INHERITED:-[\"Reader\"]}"; fi
    elif [[ "$held" -eq 1 ]]; then echo "/x/roleAssignments/$principal"; fi ;;
  "role assignment create")
    if [[ "$*" == *"OpenAI Contributor"* ]]; then
      [[ "${MOCK_MANAGER:-ok}" == "ok" ]] || { echo "ERROR: (AuthorizationFailed) roleAssignments/write" >&2; exit 1; }
      echo "$principal ${args[*]}" >> "$ROLES.manager"; exit 0
    fi
    if [[ " ${MOCK_DENY:-} " == *" $principal "* ]]; then echo "ERROR: (AuthorizationFailed) roleAssignments/write" >&2; exit 1; fi
    echo "$principal" >> "$ROLES" ;;
  *) echo "unexpected az call: $*" >&2; exit 9 ;;
esac
EOF_AZ
cat > "$T/bin/kubectl" <<'EOF_KUBECTL'
#!/usr/bin/env bash
[[ "${MOCK_KUBECTL:-ok}" != "fail" ]] || exit 1
# "late": the cluster only answers from the second attempt on, like one that this run starts first
[[ "${MOCK_KUBECTL:-ok}" != "late" || -e "$AZ_LOG.up" ]] || { : > "$AZ_LOG.up"; exit 1; }
[[ "$*" == *"deployment fdai-operator-service"* ]] || exit 0
echo '{"spec":{"template":{"spec":{"containers":[{"env":[{"name":"AZURE_OPENAI_ENDPOINT","value":"https://remote.openai.azure.com"},{"name":"AZURE_OPENAI_DEPLOYMENT_NAME","value":"kept"}]}]}}}}'
EOF_KUBECTL
chmod +x "$T/bin/az" "$T/bin/kubectl"

{
  cat <<'EOF_HEAD'
#!/usr/bin/env bash
set -euo pipefail
source "$COMMON_LIB"
source "$(dirname "$COMMON_LIB")/run-report.sh"
source "$(dirname "$COMMON_LIB")/ai-model.sh"
FDAI_LOG_TAG=deploy-console-azure
fdai_access_pending() { echo "PENDING $*"; }
az_tags_json_for_component() { printf '{"fdai:component":"%s"}' "$1"; }
verify_private_endpoint_and_dns() { return 1; }
ensure_private_endpoint_and_dns() { echo "ENDPOINT $*"; [[ "${MOCK_ENDPOINT:-ok}" == "ok" ]] || { echo "ERROR: no join" >&2; exit 1; }; }
AI_MODEL_MODE="${T_AI:-existing}" AI_ACCOUNT_NAME=oai-own PE_AI_NAME=pe-ai PE_AI_PSC_NAME=psc-ai DNS_LINK_AI_NAME=link-ai
AKS_VNET_NAME=vnet SUBNET_PE=snet-pe
SUB_ID=sub-1 RG=rg-test REGION=koreacentral NETWORK_MODE="${T_NETWORK:-public}" PRIVATE_DNS_MODE="${T_DNS:-auto}" PRIVATE_DNS_RG=rg-dns ACR_ID=/sub/acr RUNTIME="${T_RUNTIME:-aca}"
CA_CONSOLE_NAME=ca-web CA_OPERATOR_NAME=ca-ops CA_CORE_NAME=ca-core AKS_CLUSTER=aks-1 K8S_NAMESPACE=fdai TEMP_FILES=()
_RG_FRESHLY_CREATED="${T_FRESH:-0}"
UAMI_CONSOLE=id-console UAMI_OPERATOR=id-operator UAMI_CORE=id-core
UAMI_CONSOLE_PRINCIPAL=p-console UAMI_OPERATOR_PRINCIPAL=p-operator UAMI_CORE_PRINCIPAL=p-core
EOF_HEAD
  awk '
    /^print_azure_rbac_handoff\(\)/,/^}/ { print }
    /^grant_or_record\(\)/,/^}/ { print }
    /^has_role_assignment_with_rg_fallback\(\)/,/^}/ { print }
    /^ensure_role_assignment_with_readback\(\)/,/^}/ { print }
    /^OAI_RG=""$/ { on = 1 }
    /^_UAMI_STAGE_SKIPPED=0$/ { on = 0 }
    on { print }
  ' "$SCRIPT"
  cat <<'EOF_TAIL'
bind_openai_rbac
resolve_deferred_openai_settings
if [[ "${T_ENDPOINT:-0}" == "1" ]] && openai_endpoint_needed; then retry_openai_private_endpoint vnet snet-pe; fi
echo "BOUND endpoint=${OAI_ENDPOINT} deployment=${OAI_DEPLOYMENT}"
echo "API=${OAI_API_VERSION}"
[[ -z "${T_APPS:-}" ]] || { mapfile -t apps <<<"$T_APPS"; aca_apps_match_openai_settings "${apps[@]}" && echo "APPS=match" || echo "APPS=differ"; }
echo "--- recap"
print_openai_warnings
EOF_TAIL
} > "$T/harness.sh"

# run <expected-rc> [ENV=value ...]
run() {
  local want="$1" rc=0; shift
  : > "$T/roles"; : > "$T/az.log"; rm -f "$T/az.log".* "$T/roles.manager"
  [[ -z "${PRESET_ROLES:-}" ]] || printf '%s\n' $PRESET_ROLES > "$T/roles"
  env -u AZURE_OPENAI_ENDPOINT -u AZURE_OPENAI_DEPLOYMENT_NAME -u AZURE_OPENAI_API_VERSION \
    PATH="$T/bin:$PATH" MODELS="${MODELS:-$T/models.json}" USAGE="${USAGE:-$T/usage.json}" FDAI_STEP_POLL_SECS=0.05 FDAI_OPENAI_POLL_SECS=0 ROLES="$T/roles" AZ_LOG="$T/az.log" COMMON_LIB="$ROOT/scripts/deployment/azure/lib/az-common.sh" "$@" bash "$T/harness.sh" > "$T/out" 2>&1 || rc=$?
  [[ "$rc" -eq "$want" ]] || fail "exit code $rc, expected $want ($*)"
}
roles() { sort "$T/roles" | paste -sd, -; }

echo "[test] 1. auto-discovered account grants console, operator and core"
run 0
[[ "$(roles)" == "p-console,p-core,p-operator" ]] || fail "granted roles: $(roles)"
has "BOUND endpoint=https://oai-1.example deployment=dep-1" "must bind the account"
hasnt "WARNING" "healthy binding must not warn"

echo "[test] 2. earlier install missing only the operator role is repaired"
PRESET_ROLES="p-console p-core" run 0
[[ "$(roles)" == "p-console,p-core,p-operator" ]] || fail "granted roles: $(roles)"

echo "[test] 3. denied operator grant keeps the binding and prints the exact fix"
PRESET_ROLES="p-console p-core" run 0 MOCK_DENY="p-operator"
has "BOUND endpoint=https://oai-1.example deployment=dep-1" "console/core binding must survive"
has 'grants the operator identity access: az role assignment create --assignee-object-id "p-operator"' "must print the grant"

echo "[test] 4. each unbound cause installs with a specific warning, repeated in the recap"
check_unbound() {
  has "BOUND endpoint= deployment=" "must stay unbound"
  has "$1" "must name the cause"
  grep -Fq "$1" < <(sed -n '/^--- recap$/,$p' "$T/out") || fail "recap must repeat the warning"
}
run 0 MOCK_ACCOUNTS=none;      check_unbound "subscription sub-1 has no Azure OpenAI or AI Services account"
run 0 MOCK_ACCOUNTS=error;     check_unbound "could not list Azure OpenAI accounts in subscription sub-1"
run 0 MOCK_ACCOUNTS=embedding; check_unbound "no usable chat model deployment was found"
run 0 MOCK_DENY="p-console p-operator p-core"; check_unbound "the deployer cannot grant access to the auto-discovered account rg-ai/oai-1"

echo "[test] 5. explicit endpoint and deployment: the account is found, also in another subscription, and granted"
REMOTE=https://remote.openai.azure.com
run 0 AZURE_OPENAI_ENDPOINT="$REMOTE" AZURE_OPENAI_DEPLOYMENT_NAME=chat
[[ "$(roles)" == "p-console,p-core,p-operator" ]] || fail "granted roles: $(roles)"
has "BOUND endpoint=$REMOTE deployment=chat" "explicit values must be kept"
hasnt "WARNING" "a verified explicit account must not warn"
! grep -q "containerapp show" "$T/az.log" || fail "explicit settings must not read the installed apps"

echo "[test] 6. explicit endpoint goes on without a missing role, records it for the Console and names the command once"
for endpoint_args in "AZURE_OPENAI_ENDPOINT=https://oai-1.example" "AZURE_OPENAI_ENDPOINT=$REMOTE AZURE_OPENAI_DEPLOYMENT_NAME=chat"; do
  # shellcheck disable=SC2086
  PRESET_ROLES="p-console p-core" run 0 $endpoint_args MOCK_DENY="p-operator"
  has "PENDING operator id-operator p-operator Cognitive Services OpenAI User" "the missing role must be recorded"
  has "BOUND endpoint=" "the explicit account stays bound"
  [[ "$(grep -c 'az role assignment create .*p-operator.*OpenAI User' "$T/out")" -eq 1 ]] || fail "the operator grant must be listed once"
done

echo "[test] 6b. explicit endpoint never matches another account, and unverifiable access only warns"
for ep in https://other.example https://koreacentral.api.cognitive.microsoft.com https://a.remote.openai.azure.com "https://x' or true or 'https://remote.openai.azure.com"; do
  run 0 AZURE_OPENAI_ENDPOINT="$ep" AZURE_OPENAI_DEPLOYMENT_NAME=chat
  has "BOUND endpoint=$ep deployment=chat" "explicit values must be kept"
  has "access was not checked" "must warn about unchecked access"
  [[ -z "$(roles)" ]] || fail "must not grant anything for $ep: $(roles)"
done
run 0 AZURE_OPENAI_ENDPOINT="$REMOTE" AZURE_OPENAI_DEPLOYMENT_NAME=chat MOCK_GRAPH=error; has "access was not checked" "lookup failure must warn"
run 0 AZURE_OPENAI_ENDPOINT="$REMOTE" AZURE_OPENAI_DEPLOYMENT_NAME=chat MOCK_ROLE_READ=denied MOCK_DENY="p-console p-operator p-core"
has "AI features of id-operator fail unless it can use rg-remote/oai-remote" "unreadable roles must warn, not abort"
has '--scope "/subscriptions/sub-2/oai-remote" --subscription "sub-2"' "must print the exact grant"

echo "[test] 6c. explicit endpoint without a deployment uses its own account, not the auto-discovered one"
run 0 AZURE_OPENAI_ENDPOINT="$REMOTE"
has "BOUND endpoint=$REMOTE deployment=dep-1" "must pick a deployment from the configured account"
grep -q "account deployment list -g rg-remote -n oai-remote --subscription sub-2" "$T/az.log" || fail "must list deployments of the configured account"

echo "[test] 6d. a role inherited from a broader scope, or a broader role, needs no new grant"
run 0 MOCK_INHERITED='["Cognitive Services User"]'
[[ -z "$(roles)" ]] || fail "must not add redundant grants: $(roles)"

echo "[test] 8. redeploy keeps the settings of the installed apps and repairs missing roles"
PRESET_ROLES="p-console p-core" run 0 MOCK_APPS="$REMOTE"
has "BOUND endpoint=$REMOTE deployment=kept" "installed settings must win over discovery"
has "API=2099-01-01" "installed API version must be kept"
[[ "$(roles)" == "p-console,p-core,p-operator" ]] || fail "granted roles: $(roles)"
run 0 MOCK_APPS="$REMOTE" MOCK_DENY="p-console p-operator p-core"
has "BOUND endpoint=$REMOTE deployment=kept" "a denied grant must not drop installed settings"
[[ "$(grep -c 'WARNING: AI features of id-' "$T/out")" -eq 6 ]] || fail "each identity must be warned about, once and in the recap"
run 0 MOCK_APPS="$REMOTE" AZURE_OPENAI_ENDPOINT=https://oai-1.example AZURE_OPENAI_DEPLOYMENT_NAME=new
has "BOUND endpoint=https://oai-1.example deployment=new" "explicit settings must replace installed ones"
run 0 MOCK_APPS=plain; has "BOUND endpoint=https://oai-1.example deployment=dep-1" "unconfigured apps must still use discovery"
run 0 T_FRESH=1 MOCK_APPS=error; has "BOUND endpoint=https://oai-1.example deployment=dep-1" "a new resource group has no apps to read"
run 1 MOCK_APPS=error; has "refusing to overwrite them" "unreadable apps must fail closed"

echo "[test] 8b. an explicit endpoint alone never changes the installed model or disconnects the apps"
run 0 MOCK_APPS="$REMOTE" AZURE_OPENAI_ENDPOINT="$REMOTE/"; has "BOUND endpoint=$REMOTE/ deployment=kept" "same endpoint keeps the installed deployment"
has "API=2099-01-01" "same endpoint keeps the installed API version"
run 0 MOCK_APPS="$REMOTE" AZURE_OPENAI_ENDPOINT=https://oai-1.example; has "BOUND endpoint=https://oai-1.example deployment=dep-1" "a new endpoint must use its own deployment"
has "API=2024-10-21" "a new endpoint must not inherit the old API version"
run 1 MOCK_APPS="$REMOTE" AZURE_OPENAI_ENDPOINT=https://gateway.example; has "refusing to disconnect the installed apps from $REMOTE" "must not drop working settings"
run 0 MOCK_APPS="$REMOTE" AZURE_OPENAI_DEPLOYMENT_NAME=new; has "BOUND endpoint=$REMOTE deployment=new" "a deployment alone changes only the model"

echo "[test] 9. AKS redeploy keeps settings; a cluster that is not up yet is read again before the apps change"
run 0 T_RUNTIME=aks; has "BOUND endpoint=$REMOTE deployment=kept" "AKS settings must be kept"
run 0 T_RUNTIME=aks MOCK_KUBECTL=late; has "are read again before the apps are updated" "must say that the read is deferred"
has "BOUND endpoint=$REMOTE deployment=kept" "deferred settings must be kept"
hasnt "WARNING" "a deferred read must not be reported as unconnected"
[[ "$(roles)" == "p-console,p-core,p-operator" ]] || fail "granted roles: $(roles)"
! grep "role assignment create" "$T/az.log" | grep -vq "oai-remote" || fail "must not grant access to an account the apps do not use"
run 1 T_RUNTIME=aks MOCK_KUBECTL=fail; has "refusing to overwrite them" "settings that stay unreadable must fail closed"
run 1 T_RUNTIME=aks MOCK_AKS=error; has "refusing to overwrite them" "an unreadable cluster must not look like a missing one"
run 0 T_RUNTIME=aks MOCK_AKS=missing; has "BOUND endpoint=https://oai-1.example deployment=dep-1" "without a cluster, discovery applies"
hasnt "read again" "a missing cluster has nothing to defer"
run 0 T_RUNTIME=aks MOCK_KUBECTL=fail AZURE_OPENAI_ENDPOINT="$REMOTE" AZURE_OPENAI_DEPLOYMENT_NAME=chat; has "BOUND endpoint=$REMOTE deployment=chat" "explicit settings need no cluster read"

echo "[test] 9b. ACA apps count as current only when all of them run with the resolved settings"
app() { printf '{"properties":{"template":{"containers":[{"env":[{"name":"S","secretRef":"x"},{"name":"AZURE_OPENAI_ENDPOINT","value":"%s"},{"name":"AZURE_OPENAI_DEPLOYMENT_NAME","value":"%s"},{"name":"AZURE_OPENAI_API_VERSION","value":"2024-10-21"}]}]}}}' "$1" "$2"; }
bare='{"properties":{"template":{"containers":[{"env":null}]}}}'
good="$(app https://oai-1.example dep-1)"
match() { run 0 T_APPS="$2"$'\n'"$3"$'\n'"$4" "${@:5}"; has "APPS=$1" "settings comparison"; }
match match "$good" "$good" "$good"
match differ "$good" "$bare" "$good"
match differ "$good" "$good" "$(app https://oai-1.example other)"
match differ "$(app https://old.example dep-1)" "$good" "$good"
match match "$bare" "$bare" "$bare" MOCK_ACCOUNTS=none

echo "[test] 10. a private-only account is detected on private networks"
run 0 T_NETWORK=private MOCK_PUBLIC_ACCESS=Disabled; has "has publicNetworkAccess=Disabled" "must warn about missing private DNS"

echo "[test] 11. without a usable account, --ai-model auto creates one with the first model that has quota"
ID_OWN=/subscriptions/sub-1/resourceGroups/rg-test/providers/Microsoft.CognitiveServices/accounts/oai-own
model() { printf '{"kind":"%s","model":{"name":"%s","version":"%s","isDefaultVersion":%s,"lifecycleStatus":"%s","skus":[{"name":"%s","usageName":"q.%s"}]}}' "$1" "$2" "$3" "$4" "$5" "$6" "$2"; }
printf '[%s,%s,%s,%s,%s,%s]' "$(model OpenAI gpt-6-luna 2026-09-22 true GenerallyAvailable GlobalStandard)" \
  "$(model OpenAI gpt-5.6-luna 1 true Preview GlobalStandard)" "$(model OpenAI gpt-5.4-mini old false GenerallyAvailable GlobalStandard)" \
  "$(model OpenAI gpt-5.4-mini new true GenerallyAvailable GlobalStandard)" "$(model OpenAI gpt-5.4-nano 1 true GenerallyAvailable Standard)" \
  "$(model OpenAI gpt-5-mini 1 true GenerallyAvailable GlobalStandard)" > "$T/models.json"
usage() { printf '[{"name":{"value":"q.gpt-6-luna"},"limit":%s,"currentValue":%s},{"name":{"value":"q.gpt-5.4-mini"},"limit":60,"currentValue":10},{"name":{"value":"q.gpt-5-mini"},"limit":500,"currentValue":0}]' "$1" "$2" > "$T/usage.json"; }
created() { grep -oE 'deployment create .*' "$T/az.log" | tail -n 1; }
usage 1000 0
run 0 T_AI=auto MOCK_ACCOUNTS=none
has "BOUND endpoint=https://oai-own-abc123.openai.azure.com deployment=fdai-t1-gpt-6-luna" "must bind the new model"
[[ "$(created)" == *"--model-version 2026-09-22 "*"--sku-capacity 200 "* ]] || fail "model request: $(created)"
[[ "$(roles)" == "p-console,p-core,p-operator" ]] || fail "granted roles: $(roles)"
grep -q "role assignment create .*--scope $ID_OWN " "$T/az.log" || fail "roles must be on the new account"
grep "rest --method put" "$T/az.log" | grep '"disableLocalAuth":true' | grep '"publicNetworkAccess":"Enabled"' | grep -q '"fdai:component":"ai-model"' || fail "account settings"
hasnt "WARNING" "a created model must not warn"
has 'FDAI_RUN_FACT_JSON={"group":"AI model","name":"fdai-t1-gpt-6-luna","state":"ok"' "the report must name the model"
[[ "$(wc -l < "$T/roles.manager")" -eq 1 ]] && grep -q "^p-console .*--scope $ID_OWN " "$T/roles.manager" || fail "only the Console may create models, and only in the new account"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_MANAGER=denied
has "BOUND endpoint=https://oai-own-abc123.openai.azure.com deployment=fdai-t1-gpt-6-luna" "a missing right for the Console must not disconnect the chat"
hasnt "WARNING" "it is a note, because the chat works"
run 0 T_AI=auto MOCK_ACCOUNTS=embedding; has "deployment=fdai-t1-gpt-6-luna" "an account without a chat model must not stop the creation"
run 0 T_AI=auto MOCK_ACCOUNTS=other-fdai; has "deployment=fdai-t1-gpt-6-luna" "the account of another installation must not be used"
usage 1000 995; run 0 T_AI=auto MOCK_ACCOUNTS=none; has "deployment=fdai-t1-gpt-5.4-mini" "a model without quota must be skipped"
[[ "$(created)" == *"--model-version new "*"--sku-capacity 50 "* ]] || fail "must use the default version and the free quota: $(created)"
usage 1000 0; run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_NO_MODEL="gpt-6-luna gpt-5.4-mini"; has "deployment=fdai-t1-gpt-5-mini" "a refused model must fall through to the next one"


echo "[test] 11a. every way to a model is tried before the installation goes on without one"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_MAX_CAPACITY=10
has "deployment=fdai-t1-gpt-6-luna" "quota that another installation took must be retried with a small size"
[[ "$(created)" == *"--sku-capacity 10 "* ]] || fail "small size: $(created)"
printf '[%s,%s]' "$(model OpenAI gpt-6-luna 1 true GenerallyAvailable GlobalStandard)" "$(model OpenAI gpt-6-luna 1 true GenerallyAvailable DataZoneStandard)" > "$T/zones.json"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_NO_SKU=GlobalStandard MODELS="$T/zones.json"
has "deployment=fdai-t1-gpt-6-luna" "a policy against Global must fall through to the data zone"
[[ "$(created)" == *"--sku-name DataZoneStandard "* ]] || fail "data zone: $(created)"
run 0 T_AI=auto MOCK_ACCOUNTS=closed; has "deployment=fdai-t1-gpt-6-luna" "an account that this network can't reach must not be used"
run 0 T_AI=auto MOCK_ACCOUNTS=closed T_NETWORK=private MOCK_DNS_RECORD=found; has "BOUND endpoint=https://oai-1.example deployment=dep-1" "a private account that resolves here must be used"
run 0 T_AI=auto MOCK_ACCOUNTS=closed MODELS=<(echo '[]'); has "The account rg-ai/oai-1 was not used" "must say why the existing account was left out"
run 0 T_AI=auto MOCK_ACCOUNTS=renamed; has "BOUND endpoint=https://oai-old.example deployment=dep-1" "an own account with another name must be found"
! grep -q "rest --method put" "$T/az.log" || fail "a second account must not be created"
dep() { printf '{"name":"%s","properties":{"provisioningState":"Succeeded","model":{"name":"%s"},"capabilities":{%s}}}' "$1" "$2" "$3"; }
run 0 MOCK_DEPLOYMENTS="[$(dep img gpt-image-2 '"imageGenerations":"true"'),$(dep code gpt-5.4-codex '"responses":"true"'),$(dep live gpt-realtime ''),$(dep chat phi-4 '"chatCompletion":"true"')]"
has "deployment=chat" "a model that can't answer the chat must not be chosen"

echo "[test] 11b. it never creates anything when a usable account exists or creation is off"
nothing_created() { ! grep -qE 'rest --method put|deployment create|provider register' "$T/az.log" || fail "must not create: $1"; }
run 0 T_AI=auto; nothing_created "usable account"; has "BOUND endpoint=https://oai-1.example deployment=dep-1" "discovery first"
run 0 T_AI=auto MOCK_APPS="$REMOTE"; nothing_created "installed settings"
run 0 T_AI=auto AZURE_OPENAI_ENDPOINT="$REMOTE" AZURE_OPENAI_DEPLOYMENT_NAME=chat; nothing_created "explicit settings"
run 0 T_AI=existing MOCK_ACCOUNTS=none; nothing_created "--ai-model existing"
run 0 T_AI=auto MOCK_ACCOUNTS=error; nothing_created "unreadable accounts"

echo "[test] 11c. rerun and reinstallation: an own account is found first, and a deleted one is restored"
run 0 T_AI=auto MOCK_ACCOUNTS=own; nothing_created "own account"; has "BOUND endpoint=https://oai-own-abc123.openai.azure.com deployment=dep-1" "the own account must win over others"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_CREATE=deleted
has "Restored the deleted AI account" "a soft-deleted account must be restored"
[[ "$(grep -c 'rest --method put' "$T/az.log")" -eq 3 ]] || fail "create, restore, then apply the settings again"

echo "[test] 11d. a failed creation keeps the installation going and names the cause"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_CREATE=denied; check_unbound "RequestDisallowedByPolicy"; has "AI model missing (policy)" "code"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_PROVIDER=NotRegistered MOCK_REGISTER=denied; check_unbound "az provider register -n Microsoft.CognitiveServices --subscription sub-1"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_ACCOUNT_STATE=Failed; check_unbound "the account is in state 'Failed'"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_NO_MODEL="gpt-6-luna gpt-5.4-mini gpt-5-mini"; check_unbound "no chat model could be created in the AI account 'oai-own' ((InsufficientQuota) no quota)"
run 0 T_AI=auto MOCK_ACCOUNTS=none MODELS=<(echo '[]'); check_unbound "AI model missing (region)"
usage 1000 995; printf '[{"name":{"value":"q.other"},"limit":1,"currentValue":1}]' > "$T/usage.json"
run 0 T_AI=auto MOCK_ACCOUNTS=none MOCK_DELETED='[{"location":"koreacentral"},{"location":"westus"}]'
check_unbound "AI model missing (quota)"; has "Request quota" "must say what to do"; has " 1 deleted AI accounts in this region" "deleted accounts can hold the quota"
has '"name":"(none)","state":"attention","detail":"quota: ' "the report must show the missing model"
usage 1000 0
run 0 T_AI=auto MOCK_DENY="p-console p-operator p-core"; has "the deployer cannot grant access to the auto-discovered account rg-test/oai-own" "a denied grant on both accounts must warn once"

echo "[test] 11e. private networks close the new account and give it a private endpoint"
run 0 T_AI=auto MOCK_ACCOUNTS=none T_NETWORK=private-backends T_ENDPOINT=1
grep "rest --method put" "$T/az.log" | grep -q '"publicNetworkAccess":"Disabled"' || fail "public access must be off"
has "ENDPOINT privatelink.openai.azure.com account $ID_OWN pe-ai psc-ai link-ai vnet snet-pe" "private endpoint"
hasnt "WARNING" "a private endpoint that works must not warn"
run 0 T_AI=auto MOCK_ACCOUNTS=none T_NETWORK=private-backends T_ENDPOINT=1 MOCK_ENDPOINT=fail; has "AI chat will fail, because the private endpoint 'pe-ai'" "a failed endpoint must warn, not stop"
run 0 T_AI=auto T_NETWORK=private-backends T_ENDPOINT=1; hasnt "ENDPOINT " "an account of somebody else gets no endpoint"
run 0 T_AI=auto MOCK_ACCOUNTS=none T_NETWORK=private-backends T_DNS=existing; check_unbound "AI model missing (dns_zone): no AI account was created, because the private DNS zone 'privatelink.openai.azure.com' does not exist"
nothing_created "missing central DNS zone"

echo "[test] 11f. the model order follows the model registry"
want="$(awk '/^  t1.judge:/ { on = 1; next } on && /^  [a-z]/ { exit } on && /publisher: OpenAI/ { gsub(/.*family: |}.*/, ""); print }' "$ROOT/rule-catalog/llm-registry.yaml" | head -n 6 | paste -sd ' ' -)"
[[ "$(sed -n 's/^OAI_MODEL_PREFERENCE=(\(.*\))$/\1/p' "$ROOT/scripts/deployment/azure/lib/ai-model.sh")" == "$want" ]] || fail "OAI_MODEL_PREFERENCE must be: $want"

echo "[test] 7. wiring: both identity paths bind, and every completion marker follows the recap"
[[ "$(grep -cE '^ *bind_openai_rbac$' "$SCRIPT")" -eq 4 ]] || fail "the skip, repair and deferred AKS paths, and an own account after a denied one, must all call bind_openai_rbac"
grep -qE '^ *elif ! aca_apps_match_openai_settings "\$_CORE_APP_JSON" "\$_OP_APP_JSON" "\$_CON_APP_JSON"; then$' "$SCRIPT" || fail "the ACA skip check must compare the Azure OpenAI settings"
grep -qx resolve_deferred_openai_settings < <(sed -n '/^_AKS_WORKLOADS_EXISTED_BEFORE=0$/,/^K8S_CORE_LLM_ENVS=()$/p' "$SCRIPT") || fail "AKS must resolve deferred settings before rendering the apps"
[[ "$(grep -cE '^ *emit_deploy_complete "' "$SCRIPT")" -eq "$(grep -B1 -E '^ *emit_deploy_complete "' "$SCRIPT" | grep -cE '^ *print_openai_warnings$')" ]] \
  || fail "each emit_deploy_complete must be preceded by print_openai_warnings"

echo "[test] PASS: Azure OpenAI binding checks passed."
