#!/usr/bin/env bash
# Mocked regression suite for the Azure OpenAI binding in deploy-console-azure.sh. Zero live Azure calls.
# Runs the real discovery block and binding functions, extracted from the script, against a fake `az`.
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
  "cognitiveservices account show") echo "${MOCK_PUBLIC_ACCESS:-Enabled}" ;;
  "network private-dns zone") exit 1 ;;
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
  "aks show -g") echo "${MOCK_AKS_STATE:-Succeeded}" ;;
  "aks get-credentials -g") [[ "${MOCK_AKS_CREDS:-ok}" == "ok" ]] ;;
  "cognitiveservices account list")
    [[ "${MOCK_ACCOUNTS:-one}" != "error" ]] || exit 1
    [[ "${MOCK_ACCOUNTS:-one}" != "none" ]] || { echo '[]'; exit 0; }
    echo '[{"kind":"OpenAI","resourceGroup":"rg-ai","name":"oai-1","id":"/subscriptions/sub-1/oai-1","location":"koreacentral","properties":{"endpoint":"https://oai-1.example/"}}]' ;;
  "cognitiveservices account deployment")
    model="gpt-5.4"; [[ "${MOCK_ACCOUNTS:-one}" != "embedding" ]] || model="text-embedding-3-large"
    printf '[{"name":"dep-1","properties":{"provisioningState":"Succeeded","model":{"name":"%s"}}}]\n' "$model" ;;
  "role assignment list")
    [[ "${MOCK_ROLE_READ:-ok}" == "ok" ]] || { echo "ERROR: (AuthorizationFailed) denied" >&2; exit 1; }
    held=0; ! grep -qx "$principal" "$ROLES" || held=1
    if [[ "$*" == *"--include-inherited"* ]]; then
      if [[ "$held" -eq 1 ]]; then echo '["Cognitive Services OpenAI User"]'; else echo "${MOCK_INHERITED:-[\"Reader\"]}"; fi
    elif [[ "$held" -eq 1 ]]; then echo "/x/roleAssignments/$principal"; fi ;;
  "role assignment create")
    if [[ " ${MOCK_DENY:-} " == *" $principal "* ]]; then echo "ERROR: (AuthorizationFailed) roleAssignments/write" >&2; exit 1; fi
    echo "$principal" >> "$ROLES" ;;
  *) echo "unexpected az call: $*" >&2; exit 9 ;;
esac
EOF_AZ
cat > "$T/bin/kubectl" <<'EOF_KUBECTL'
#!/usr/bin/env bash
[[ "${MOCK_KUBECTL:-ok}" == "ok" ]] || exit 1
[[ "$*" == *"deployment fdai-operator-service"* ]] || exit 0
echo '{"spec":{"template":{"spec":{"containers":[{"env":[{"name":"AZURE_OPENAI_ENDPOINT","value":"https://remote.openai.azure.com"},{"name":"AZURE_OPENAI_DEPLOYMENT_NAME","value":"kept"}]}]}}}}'
EOF_KUBECTL
chmod +x "$T/bin/az" "$T/bin/kubectl"

{
  cat <<'EOF_HEAD'
#!/usr/bin/env bash
set -euo pipefail
source "$COMMON_LIB"
SUB_ID=sub-1 RG=rg-test REGION=koreacentral NETWORK_MODE="${T_NETWORK:-public}" PRIVATE_DNS_MODE=auto PRIVATE_DNS_RG="" ACR_ID=/sub/acr RUNTIME="${T_RUNTIME:-aca}"
CA_CONSOLE_NAME=ca-web CA_OPERATOR_NAME=ca-ops CA_CORE_NAME=ca-core AKS_CLUSTER=aks-1 K8S_NAMESPACE=fdai TEMP_FILES=()
_RG_FRESHLY_CREATED="${T_FRESH:-0}"
UAMI_CONSOLE=id-console UAMI_OPERATOR=id-operator UAMI_CORE=id-core
UAMI_CONSOLE_PRINCIPAL=p-console UAMI_OPERATOR_PRINCIPAL=p-operator UAMI_CORE_PRINCIPAL=p-core
EOF_HEAD
  awk '
    /^print_azure_rbac_handoff\(\)/,/^}/ { print }
    /^has_role_assignment_with_rg_fallback\(\)/,/^}/ { print }
    /^ensure_role_assignment_with_readback\(\)/,/^}/ { print }
    /^OAI_RG=""$/ { on = 1 }
    /^_UAMI_STAGE_SKIPPED=0$/ { on = 0 }
    on { print }
  ' "$SCRIPT"
  cat <<'EOF_TAIL'
bind_openai_rbac
echo "BOUND endpoint=${OAI_ENDPOINT} deployment=${OAI_DEPLOYMENT}"
echo "API=${OAI_API_VERSION}"
echo "--- recap"
print_openai_warnings
EOF_TAIL
} > "$T/harness.sh"

# run <expected-rc> [ENV=value ...]
run() {
  local want="$1" rc=0; shift
  : > "$T/roles"; : > "$T/az.log"
  [[ -z "${PRESET_ROLES:-}" ]] || printf '%s\n' $PRESET_ROLES > "$T/roles"
  env -u AZURE_OPENAI_ENDPOINT -u AZURE_OPENAI_DEPLOYMENT_NAME -u AZURE_OPENAI_API_VERSION \
    PATH="$T/bin:$PATH" ROLES="$T/roles" AZ_LOG="$T/az.log" COMMON_LIB="$ROOT/scripts/deployment/azure/lib/az-common.sh" "$@" bash "$T/harness.sh" > "$T/out" 2>&1 || rc=$?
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
  sed -n '/^--- recap$/,$p' "$T/out" | grep -Fq "$1" || fail "recap must repeat the warning"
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

echo "[test] 6. explicit endpoint fails closed on a missing role and the handoff lists it once"
for endpoint_args in "AZURE_OPENAI_ENDPOINT=https://oai-1.example" "AZURE_OPENAI_ENDPOINT=$REMOTE AZURE_OPENAI_DEPLOYMENT_NAME=chat"; do
  # shellcheck disable=SC2086
  PRESET_ROLES="p-console p-core" run 1 $endpoint_args MOCK_DENY="p-operator"
  [[ "$(grep -c '^az role assignment create .*p-operator.*OpenAI User' "$T/out")" -eq 1 ]] || fail "handoff must list the operator grant once"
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

echo "[test] 9. AKS redeploy keeps settings; an unreadable cluster warns and stays repairable"
run 0 T_RUNTIME=aks; has "BOUND endpoint=$REMOTE deployment=kept" "AKS settings must be kept"
run 0 T_RUNTIME=aks MOCK_KUBECTL=fail; has "Could not read the current Azure OpenAI settings from AKS cluster 'aks-1'" "must warn"
sed -n '/^--- recap$/,$p' "$T/out" | grep -Fq "Could not read the current" || fail "recap must repeat the AKS warning"
run 0 T_RUNTIME=aks MOCK_AKS_STATE=Failed; hasnt "Could not read" "a cluster that never finished has no settings"

echo "[test] 10. a private-only account is detected on private networks"
run 0 T_NETWORK=private MOCK_PUBLIC_ACCESS=Disabled; has "has publicNetworkAccess=Disabled" "must warn about missing private DNS"

echo "[test] 7. wiring: both identity paths bind, and every completion marker follows the recap"
[[ "$(grep -cE '^ *bind_openai_rbac$' "$SCRIPT")" -eq 2 ]] || fail "skip and repair paths must both call bind_openai_rbac"
[[ "$(grep -cE '^ *emit_deploy_complete "' "$SCRIPT")" -eq "$(grep -B1 -E '^ *emit_deploy_complete "' "$SCRIPT" | grep -cE '^ *print_openai_warnings$')" ]] \
  || fail "each emit_deploy_complete must be preceded by print_openai_warnings"

echo "[test] PASS: Azure OpenAI binding checks passed."
