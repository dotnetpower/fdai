#!/usr/bin/env bash
# Mocked regression suite for the account menu photo permission and organization name. Zero live Azure calls.
# Runs the shared helpers and the deploy step extracted from deploy-console-azure.sh against a fake `az`.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$SD/deploy-console-azure.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; [[ ! -f "$T/out" ]] || cat "$T/out" >&2; exit 1; }
has() { grep -Fq -- "$1" "$T/out" || fail "$2 (missing: $1)"; }
posts() { grep -c -- "--method POST" "$T/az.log" || true; }

mkdir -p "$T/bin"
cat > "$T/bin/az" <<'EOF_AZ'
#!/usr/bin/env bash
echo "$*" >> "$AZ_LOG"
case "$*" in
  "rest --method GET "*"/v1.0/servicePrincipals(appId='00000003-0000-0000-c000-000000000000')"*)
    [[ "${MOCK_GRAPH:-ok}" == "ok" ]] || exit 1
    echo '{"id":"graph-sp","appRoles":[{"id":"role-user","value":"User.Read.All","allowedMemberTypes":["Application"]},{"id":"role-photo","value":"ProfilePhoto.Read.All","allowedMemberTypes":["Application"]}]}' ;;
  "rest --method GET "*"/v1.0/servicePrincipals/p-console/appRoleAssignments"*)
    if [[ "${MOCK_HELD:-0}" == "1" ]]; then echo '{"value":[{"resourceId":"graph-sp","appRoleId":"role-photo"}]}'
    else echo '{"value":[{"resourceId":"graph-sp","appRoleId":"role-user"},{"resourceId":"other","appRoleId":"role-photo"}]}'; fi ;;
  "rest --method POST "*"/v1.0/servicePrincipals/p-console/appRoleAssignments"*)
    case "${MOCK_POST:-ok}" in
      denied) echo "ERROR: Forbidden (Authorization_RequestDenied) Insufficient privileges" >&2; exit 1 ;;
      race) echo "ERROR: Bad Request: Permission being assigned already exists on the object" >&2; exit 1 ;;
    esac ;;
  "rest --method GET --uri https://management.azure.com/tenants?api-version="*)
    case "${MOCK_TENANTS:-named}" in
      named) echo '{"value":[{"tenantId":"t-other","displayName":"Other"},{"tenantId":"T-HOME","displayName":" Contoso 한국 = R&D "}]}' ;;
      unnamed) echo '{"value":[{"tenantId":"t-home"}]}' ;; # what a managed identity can receive
      control) printf '{"value":[{"tenantId":"t-home","displayName":"a\\nFDAI_X=1"}]}' ;;
      *) exit 1 ;;
    esac ;;
  "containerapp show -g rg-x -n ca-console "*FDAI_CONSOLE_ORG_DISPLAY_NAME*) printf '%s\n' "${MOCK_RECORDED:-}" ;;
  *) echo "unexpected az call: $*" >&2; exit 9 ;;
esac
EOF_AZ
cat > "$T/bin/kubectl" <<'EOF_KUBECTL'
#!/usr/bin/env bash
[[ "$*" == "-n fdai get deployment/fdai-console-v1 -o json" && -n "${MOCK_RECORDED:-}" ]] || exit 1
jq -n --arg n "$MOCK_RECORDED" '{spec:{template:{spec:{containers:[{env:[{name:"FDAI_CONSOLE_ORG_DISPLAY_NAME",value:$n}]}]}}}}'
EOF_KUBECTL
chmod +x "$T/bin/az" "$T/bin/kubectl"
export PATH="$T/bin:$PATH" AZ_LOG="$T/az.log"

sed -n '/^# 4b\. Optional account menu extras/,/^# 4c\. /p' "$SCRIPT" | sed '$d' > "$T/step.sh"
[[ "$(wc -l < "$T/step.sh")" -gt 10 ]] || fail "the account menu step was not found in the deploy script"

# The AKS manifest step runs after the cluster credentials exist.
sed -n '/^if \[\[ -n "\$ACCOUNT_ORG_NAME" && -z "\$ORG_DISPLAY_NAME"/,/^fi$/p' "$SCRIPT" > "$T/aks.sh"
[[ "$(wc -l < "$T/aks.sh")" -gt 4 ]] || fail "the AKS organization name step was not found in the deploy script"

# run <graph|""> <arm|""> [VAR=value...]
run() {
  local photo="$1" org="$2"; shift 2
  : > "$T/az.log"
  env ACCOUNT_PHOTO="$photo" ACCOUNT_ORG_NAME="$org" UAMI_CONSOLE=id-console UAMI_CONSOLE_PRINCIPAL=p-console \
    RUNTIME=aca RG=rg-x CA_CONSOLE_NAME=ca-console K8S_NAMESPACE=fdai TENANT_ID=t-home ORG_DISPLAY_NAME= \
    FDAI_GRAPH_ENDPOINT=https://graph.microsoft.com FDAI_AAD_ENDPOINT=https://login.microsoftonline.com "$@" \
    bash -c 'set -euo pipefail; source "$1/lib/az-common.sh"; source "$2"; [[ "$RUNTIME" != aks ]] || source "$3"
      printf "%s\n" "${CONSOLE_ACCOUNT_ENV_ARGS[@]}" > "$4"; echo "ENV=${CONSOLE_ACCOUNT_ENV_ARGS[*]}"' _ "$SD" "$T/step.sh" "$T/aks.sh" "$T/env" \
    > "$T/out" 2>&1 || fail "the step must never stop the deployment"
}

echo "[test] 1. both turned off: no setting and no Microsoft Graph call"
run "" ""
grep -qx "ENV=" "$T/out" || fail "no setting may be added"
[[ ! -s "$T/az.log" ]] || fail "no Azure call expected"

echo "[test] 2. both runtimes receive the organization name of the installation tenant, without a Graph call"
for runtime in aca aks; do
  run "" arm RUNTIME="$runtime"
  grep -qx "FDAI_CONSOLE_ORG_NAME=arm" "$T/env" || fail "$runtime setting"
  grep -qx "FDAI_CONSOLE_ORG_DISPLAY_NAME=Contoso 한국 = R&D" "$T/env" || fail "$runtime name"
  ! grep -q "graph.microsoft.com" "$T/az.log" || fail "no Microsoft Graph call expected"
done

echo "[test] 2b. an installer that cannot read the name keeps the recorded one, or says how to set it"
for runtime in aca aks; do
  for tenants in unnamed control error; do
    run "" arm RUNTIME="$runtime" MOCK_TENANTS="$tenants" MOCK_RECORDED="Fabrikam Inc"
    grep -qx "FDAI_CONSOLE_ORG_DISPLAY_NAME=Fabrikam Inc" "$T/env" || fail "$runtime $tenants: recorded name lost"
  done
  run "" arm RUNTIME="$runtime" MOCK_TENANTS=unnamed
  [[ "$(cat "$T/env")" == "FDAI_CONSOLE_ORG_NAME=arm" ]] || fail "$runtime: no name may be invented"
  has "--org-display-name" "$runtime hint"
done
run "" arm ORG_DISPLAY_NAME="Given Name"
grep -qx "FDAI_CONSOLE_ORG_DISPLAY_NAME=Given Name" "$T/env" || fail "an explicit name wins"
[[ ! -s "$T/az.log" ]] || fail "an explicit name needs no lookup"

echo "[test] 3. a missing permission is granted once, with the exact role"
run graph arm
grep -qx "FDAI_CONSOLE_ORG_NAME=arm" "$T/env" && grep -qx "FDAI_CONSOLE_ACCOUNT_PHOTO=graph" "$T/env" || fail "settings"
[[ "$(posts)" == "1" ]] || fail "one grant expected"
grep -Fq '{"principalId":"p-console","resourceId":"graph-sp","appRoleId":"role-photo"}' "$T/az.log" || fail "wrong grant body"

echo "[test] 4. a held permission is not granted again, and a concurrent grant counts as done"
run graph "" MOCK_HELD=1
[[ "$(posts)" == "0" ]] || fail "already granted"
run graph "" MOCK_POST=race
has "holds ProfilePhoto.Read.All" "concurrent grant"

echo "[test] 5. without administrator rights the deployment continues and prints the command"
for denied in MOCK_POST=denied MOCK_GRAPH=error; do
  run graph "" "$denied"
  has "the account menu shows initials" "$denied warning"
  has '/v1.0/servicePrincipals/p-console/appRoleAssignments' "$denied command"
  has "ENV=FDAI_CONSOLE_ACCOUNT_PHOTO=graph" "$denied keeps the setting"
  # Lifecycle Hub reads these markers as the reason of a failed deployment.
  ! grep -q "FDAI_PRIVILEGED_HANDOFF" "$T/out" || fail "an optional permission must not look like a blocking handoff"
done
sed -n '/^GRAPH_SP_ID=/,$p' "$T/out" | grep -v '^ENV=' > "$T/grant.sh"
bash -n "$T/grant.sh" || fail "the printed command must be valid shell"

echo "[test] 6. permission state: present, missing, unknown"
state() { env "$@" bash -c 'source "$1/lib/az-common.sh"; fdai_photo_access_state p-console' _ "$SD"; }
[[ "$(state MOCK_HELD=1)" == "present" && "$(state MOCK_HELD=0)" == "missing" && "$(state MOCK_GRAPH=error)" == "unknown" ]] || fail "states"

echo "[test] 7. a sovereign cloud passes its sign-in host, the public cloud does not"
run "" arm FDAI_AAD_ENDPOINT=https://login.microsoftonline.us
has "AZURE_AUTHORITY_HOST=https://login.microsoftonline.us" "sovereign host"
run "" "" FDAI_AAD_ENDPOINT=https://login.microsoftonline.us
grep -qx "ENV=" "$T/out" || fail "no host without a feature"

echo "[test] 8. wiring: both runtimes pass the settings, and a changed setting is not skipped"
[[ "$(grep -cE '^ +"\$\{CONSOLE_ACCOUNT_ENV_ARGS\[@\]\}"$' "$SCRIPT")" -eq 2 ]] || fail "Container Apps and AKS must both receive the settings"
[[ "$(grep -cE 'select\(\.name == "FDAI_CONSOLE_(ACCOUNT_PHOTO|ORG_NAME|ORG_DISPLAY_NAME)"\) \| \.value\]\[0\] // ""\) ==' "$SCRIPT")" -eq 3 ]] || fail "the skip check must compare every setting"
if FDAI_CONSOLE_ACCOUNT_PHOTO=yes bash "$SCRIPT" --dry-run --resource-group rg-x > "$T/out" 2>&1; then fail "an unknown value must be rejected"; fi
has "accepts only 'graph'" "validation message"
if bash "$SCRIPT" --dry-run --resource-group rg-x --org-display-name $'a\nb' > "$T/out" 2>&1; then fail "a name with a line break must be rejected"; fi
has "--org-display-name needs" "name validation message"
grep -Fq 'ACCOUNT_ORG_NAME="${FDAI_CONSOLE_ORG_NAME-arm}"' "$SCRIPT" || fail "the organization name must be on by default"
grep -Fq -- '--no-account-org-name) ACCOUNT_ORG_NAME=""' "$SCRIPT" || fail "opt-out flag missing"

echo "[test] PASS: account photo access checks passed."
