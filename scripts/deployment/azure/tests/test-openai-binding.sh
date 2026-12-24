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
case "$1 $2 $3" in
  "cognitiveservices account list")
    [[ "${MOCK_ACCOUNTS:-one}" != "error" ]] || exit 1
    [[ "${MOCK_ACCOUNTS:-one}" != "none" ]] || { echo '[]'; exit 0; }
    echo '[{"kind":"OpenAI","resourceGroup":"rg-ai","name":"oai-1","id":"/sub/oai-1","location":"koreacentral","properties":{"endpoint":"https://oai-1.example/"}}]' ;;
  "cognitiveservices account deployment")
    model="gpt-5.4"; [[ "${MOCK_ACCOUNTS:-one}" != "embedding" ]] || model="text-embedding-3-large"
    printf '[{"name":"dep-1","properties":{"provisioningState":"Succeeded","model":{"name":"%s"}}}]\n' "$model" ;;
  "role assignment list")
    if grep -qx "$principal" "$ROLES"; then echo "/x/roleAssignments/$principal"; fi ;;
  "role assignment create")
    if [[ " ${MOCK_DENY:-} " == *" $principal "* ]]; then echo "ERROR: (AuthorizationFailed) roleAssignments/write" >&2; exit 1; fi
    echo "$principal" >> "$ROLES" ;;
  *) echo "unexpected az call: $*" >&2; exit 9 ;;
esac
EOF_AZ
chmod +x "$T/bin/az"

{
  cat <<'EOF_HEAD'
#!/usr/bin/env bash
set -euo pipefail
SUB_ID=sub-1 RG=rg-test REGION=koreacentral NETWORK_MODE=public PRIVATE_DNS_MODE=auto PRIVATE_DNS_RG="" ACR_ID=/sub/acr RUNTIME=aca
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
echo "--- recap"
print_openai_warnings
EOF_TAIL
} > "$T/harness.sh"

# run <expected-rc> [ENV=value ...]
run() {
  local want="$1" rc=0; shift
  : > "$T/roles"
  [[ -z "${PRESET_ROLES:-}" ]] || printf '%s\n' $PRESET_ROLES > "$T/roles"
  env -u AZURE_OPENAI_ENDPOINT -u AZURE_OPENAI_DEPLOYMENT_NAME -u AZURE_OPENAI_API_VERSION \
    PATH="$T/bin:$PATH" ROLES="$T/roles" "$@" bash "$T/harness.sh" > "$T/out" 2>&1 || rc=$?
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

echo "[test] 5. fully explicit endpoint stays bound but reports that access was not checked"
run 0 AZURE_OPENAI_ENDPOINT=https://other.example AZURE_OPENAI_DEPLOYMENT_NAME=chat
has "BOUND endpoint=https://other.example deployment=chat" "explicit values must be kept"
has "access was not checked for the configured endpoint https://other.example" "must warn about unchecked access"

echo "[test] 6. explicit endpoint fails closed on the operator grant and the handoff lists it once"
PRESET_ROLES="p-console p-core" run 1 AZURE_OPENAI_ENDPOINT=https://oai-1.example MOCK_DENY="p-operator"
[[ "$(grep -c '^az role assignment create .*p-operator.*OpenAI User' "$T/out")" -eq 1 ]] || fail "handoff must list the operator grant once"

echo "[test] 7. wiring: both identity paths bind, and every completion marker follows the recap"
[[ "$(grep -cE '^ *bind_openai_rbac$' "$SCRIPT")" -eq 2 ]] || fail "skip and repair paths must both call bind_openai_rbac"
[[ "$(grep -cE '^ *emit_deploy_complete "' "$SCRIPT")" -eq "$(grep -B1 -E '^ *emit_deploy_complete "' "$SCRIPT" | grep -cE '^ *print_openai_warnings$')" ]] \
  || fail "each emit_deploy_complete must be preceded by print_openai_warnings"

echo "[test] PASS: Azure OpenAI binding checks passed."
