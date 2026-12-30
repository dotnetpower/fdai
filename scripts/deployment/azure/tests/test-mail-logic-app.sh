#!/usr/bin/env bash
# Mocked regression suite for the mail Logic App. Zero live Azure calls. Runs the shared helpers and the
# deploy step extracted from deploy-console-azure.sh against a fake `az` that keeps resources as JSON files.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$SD/deploy-console-azure.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; [[ ! -f "$T/out" ]] || cat "$T/out" >&2; exit 1; }
has() { grep -Fq -- "$1" "$T/out" || fail "$2 (missing: $1)"; }
wrote() { grep -cE "^(provider register|rest --method PUT|role assignment create)" "$T/az.log" || true; }

TENANT=11111111-2222-3333-4444-555555555555
WEB=99999999-8888-7777-6666-555555555555
CORE=77777777-8888-7777-6666-555555555555
URL=https://prod-1.koreacentral.logic.azure.com/workflows/abc/triggers/manual/paths/invoke
CONN=/subscriptions/sub-x/resourceGroups/rg-x/providers/Microsoft.Web/connections/logic-fdai-mail

mkdir -p "$T/bin"
cat > "$T/bin/az" <<'EOF_AZ'
#!/usr/bin/env bash
echo "$*" >> "$AZ_LOG"
arg() { local want="$1"; shift; while [[ $# -gt 0 ]]; do [[ "$1" != "$want" ]] || { echo "$2"; return; }; shift; done; }
uri="$(arg --uri "$@")"
case "$uri" in */workflows/*) file="$STATE/workflow" ;; *) file="$STATE/connection" ;; esac
case "$*" in
  "provider show "*) [[ "${MOCK_READ:-ok}" != "denied" ]] || { echo "ERROR: AuthorizationFailed" >&2; exit 1; }
    if [[ -e "$STATE/$(arg -n "$@")" ]]; then echo Registered; else echo NotRegistered; fi ;;
  "provider register "*) touch "$STATE/$(arg -n "$@")" ;;
  "rest --method GET "*) [[ -e "$file" ]] || { echo 'ERROR: Not Found({"error":{"code":"ResourceNotFound"}})' >&2; exit 3; }; cat "$file" ;;
  "rest --method PUT "*)
    [[ "${MOCK_WRITE:-ok}" != "denied" ]] || { echo "WARNING: note" >&2; echo "ERROR: (AuthorizationFailed) no right" >&2; exit 1; }
    jq -c '.properties.accessEndpoint = "https://prod-1.koreacentral.logic.azure.com:443/workflows/abc"' <<<"$(arg --body "$@")" > "$file"
    cat "$file" ;;
  "role assignment list "*) if [[ -e "$STATE/role" ]]; then echo '["Logic App Contributor"]'; else echo '[]'; fi ;;
  "role assignment create "*) [[ "${MOCK_ROLE:-ok}" != "denied" ]] || { echo "ERROR: (AuthorizationFailed) no role right" >&2; exit 1; }; touch "$STATE/role" ;;
  *) echo "unexpected az call: $*" >&2; exit 9 ;;
esac
EOF_AZ
chmod +x "$T/bin/az"
export PATH="$T/bin:$PATH" AZ_LOG="$T/az.log" STATE="$T/state"
sed -n '/^# 4e\. Mail Logic App/,/^# Helper: emit ordered migration/p' "$SCRIPT" | sed '$d' > "$T/step.sh"
[[ "$(wc -l < "$T/step.sh")" -gt 15 ]] || fail "the Logic App step was not found in the deploy script"
fresh() { rm -rf "$STATE"; mkdir "$STATE"; }
run() {
  : > "$T/az.log"
  env MAIL_LOGIC_APP=1 SUB_ID=sub-x RG=rg-x REGION="Korea Central" TENANT_ID="$TENANT" UAMI_CONSOLE_PRINCIPAL="$WEB" UAMI_CORE_PRINCIPAL="$CORE" \
    FDAI_ARM_ENDPOINT=https://management.azure.com "$@" \
    bash -c 'set -euo pipefail; source "$1/lib/az-common.sh"; CONSOLE_MAIL_ENV_ARGS=(A=1); RESOURCE_TAGS=(env=prod service=fdai); eval "$(sed -n "/^az_tags_json_from_pairs()/,/^}/p" "$1/deploy-console-azure.sh")"; source "$2"
      echo "WEB=${CONSOLE_MAIL_ENV_ARGS[*]}"; echo "CORE=${CORE_MAIL_ENV_ARGS[*]}"
      echo "COMPARED=${MAIL_LOGIC_URL}|${MAIL_LOGIC_CONNECTION_ID}"' _ "$SD" "$T/step.sh" > "$T/out" 2>&1 || fail "the step must never stop the deployment"
}

echo "[test] 1. turned off, or another Azure cloud: no setting and no change"
fresh; run MAIL_LOGIC_APP=0; grep -qx "WEB=A=1" "$T/out" && grep -qx "COMPARED=|" "$T/out" || fail "setting"; [[ ! -s "$T/az.log" ]] || fail "no Azure call expected"
run FDAI_ARM_ENDPOINT=https://management.chinacloudapi.cn; grep -qx "CORE=" "$T/out" || fail "setting"; [[ "$(wrote)" == "0" ]] || fail "wrote"

echo "[test] 2. a first run creates everything, open only to the two identities"
run
grep -qx "WEB=A=1 FDAI_MAIL_LOGIC_APP_URL=$URL FDAI_MAIL_CONNECTION_ID=$CONN" "$T/out" || fail "console settings"
grep -qx "CORE=FDAI_MAIL_LOGIC_APP_URL=$URL" "$T/out" || fail "core settings"
grep -qx "COMPARED=$URL|$CONN" "$T/out" || fail "a rerun must compare what the apps receive"
jq -e --arg web "$WEB" --arg core "$CORE" --arg iss "https://sts.windows.net/$TENANT/" '.properties.accessControl.triggers
  | .sasAuthenticationPolicy.state == "Disabled"
  and ([.openAuthenticationPolicies.policies[].claims | from_entries? // (map({(.name): .value}) | add) | [.iss, .aud, .oid]] | sort)
    == ([[$iss, "https://management.azure.com/", $web], [$iss, "https://management.azure.com/", $core]] | sort)' "$STATE/workflow" >/dev/null || fail "wrong access: $(jq -c .properties.accessControl "$STATE/workflow")"
jq -e '.properties.definition | (.triggers.manual, .actions.Check_only.else.actions.Send_mail).runtimeConfiguration.secureData.properties == ["inputs","outputs"]' "$STATE/workflow" >/dev/null || fail "the run history must not keep mail contents"
jq -e '.properties.definition.actions.Check_only.else.actions.Send_mail.inputs.retryPolicy.type == "none"' "$STATE/workflow" >/dev/null || fail "a send must not repeat"
grep -q "^role assignment create .*$WEB .*--role Logic App Contributor --scope $CONN " "$T/az.log" || fail "the role must cover the connection only"
[[ "$(grep -c "^role assignment create" "$T/az.log")" == "1" ]] || fail "Core needs no role"

jq -e '.properties.api.id | endswith("/locations/koreacentral/managedApis/office365")' "$STATE/connection" >/dev/null || fail "wrong connection type"
jq -e '.properties.parameters["$connections"].value.office365.id | endswith("/locations/koreacentral/managedApis/office365")' "$STATE/workflow" >/dev/null || fail "Azure keeps the short region name, so another spelling is corrected on every first rerun"

for item in connection workflow; do
  jq -e '.tags == {env:"prod", service:"fdai", "fdai:managed":"true", "fdai:component":"mail"}' "$STATE/$item" >/dev/null || fail "$item lacks the installation tags"
done

echo "[test] 3. a rerun changes nothing, and an administrator's own state and tags stay"
run; [[ "$(wrote)" == "0" ]] || fail "rerun wrote: $(cat "$T/az.log")"
jq '.properties.state = "Disabled" | .tags.team = "x"' "$STATE/workflow" > "$STATE/w" && mv "$STATE/w" "$STATE/workflow"
run; [[ "$(wrote)" == "0" ]] || fail "a disabled Logic App must stay as it is"

echo "[test] 4. opened access is corrected; the signed-in connection is never written again; unknown Core keeps its access"
jq '.properties.accessControl.triggers.sasAuthenticationPolicy.state = "Enabled"' "$STATE/workflow" > "$STATE/w" && mv "$STATE/w" "$STATE/workflow"
run UAMI_CORE_PRINCIPAL=
[[ "$(wrote)" == "1" ]] && grep -q "^rest --method PUT .*/workflows/" "$T/az.log" || fail "only the Logic App may be written"
jq -e --arg core "$CORE" '.tags.team == "x" and .properties.state == "Disabled" and .properties.accessControl.triggers.sasAuthenticationPolicy.state == "Disabled"
  and .properties.accessControl.triggers.openAuthenticationPolicies.policies["fdai-core"].claims[2].value == $core' "$STATE/workflow" >/dev/null || fail "not corrected: $(cat "$STATE/workflow")"

echo "[test] 5. a missing right is a warning, and the next run completes"
fresh; run MOCK_READ=denied; has "could not be read" "reason"; grep -qx "CORE=" "$T/out" || fail "no setting may be invented"
run MOCK_WRITE=denied; has "is not complete (ERROR: (AuthorizationFailed) no right)" "reason"; grep -qx "WEB=A=1" "$T/out" || fail "no setting may be invented"
touch "$STATE/Microsoft.Logic" "$STATE/Microsoft.Web"; echo '{"tags":{"fdai:component":"mail"},"properties":{}}' > "$STATE/connection"
run MOCK_WRITE=denied; grep -qx "COMPARED=|" "$T/out" || fail "a connection without a Logic App must not be expected in the apps"; rm "$STATE/connection"
run MOCK_ROLE=denied; has "no role right" "reason"; has "FDAI_MAIL_CONNECTION_ID=$CONN" "the settings do not depend on the role"
run; [[ "$(wrote)" == "1" && -e "$STATE/role" ]] || fail "only the role was missing"

echo "[test] 6. a resource of someone else under this name is left alone"
jq 'del(.tags["fdai:component"])' "$STATE/connection" > "$STATE/w" && mv "$STATE/w" "$STATE/connection"
run; has "it is left alone" "reason"; [[ "$(wrote)" == "0" ]] || fail "wrote"; grep -qx "CORE=" "$T/out" || fail "setting"

echo "[test] 7. wiring"
[[ "$(grep -c '"${CORE_MAIL_ENV_ARGS\[@\]}"' "$SCRIPT")" -eq 2 ]] || fail "Core on Container Apps and AKS must both receive the setting"
[[ "$(grep -c 'select(.name == "FDAI_MAIL_LOGIC_APP_URL") | .value\]\[0\] // "") == $logic' "$SCRIPT")" -eq 2 ]] || fail "the skip check must compare both apps"
[[ "$(grep -cE -- '--arg logic "\$MAIL_LOGIC_URL" (--arg connection "\$MAIL_LOGIC_CONNECTION_ID" )?\\$' "$SCRIPT")" -eq 2 ]] || fail "the skip check must also work without a Logic App"
if FDAI_MAIL_LOGIC_APP=yes bash "$SCRIPT" --dry-run --resource-group rg-x > "$T/out" 2>&1; then fail "an unknown value must be rejected"; fi
has "FDAI_MAIL_LOGIC_APP must be 1 or 0" "validation message"

echo "[test] PASS: mail Logic App checks passed."
