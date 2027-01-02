#!/usr/bin/env bash
# Mocked regression suite for the Microsoft 365 mail app registration. Zero live Azure calls.
# Runs the shared helpers and the deploy step extracted from deploy-console-azure.sh against a fake `az`
# that keeps one tenant's app registrations in a JSON file.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$SD/deploy-console-azure.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; [[ ! -f "$T/out" ]] || cat "$T/out" >&2; exit 1; }
has() { grep -Fq -- "$1" "$T/out" || fail "$2 (missing: $1)"; }
wrote() { grep -cE "^ad app (create|update|federated-credential create)" "$T/az.log" || true; }
app() { jq -r "$1" "$T/apps.json"; }

TENANT=11111111-2222-3333-4444-555555555555
NEW=aaaaaaaa-0000-0000-0000-000000000001
OLD=aaaaaaaa-0000-0000-0000-000000000002
WEB=99999999-8888-7777-6666-555555555555
CORE=77777777-8888-7777-6666-555555555555
ISS="https://login.microsoftonline.com/$TENANT/v2.0"

mkdir -p "$T/bin"
cat > "$T/bin/az" <<'EOF_AZ'
#!/usr/bin/env bash
echo "$*" >> "$AZ_LOG"
arg() { local want="$1"; shift; while [[ $# -gt 0 ]]; do [[ "$1" != "$want" ]] || { echo "$2"; return; }; shift; done; }
id="$(arg --id "$@")"
save() { jq "$@" "$APPS" > "$APPS.new" && mv "$APPS.new" "$APPS"; }
[[ "${MOCK_ENTRA:-ok}" != "unreadable" || "$1" != "ad" ]] || { echo "ERROR: Insufficient privileges" >&2; exit 1; }
case "$*" in
  "ad signed-in-user show "*) [[ "${MOCK_USER:-me}" != "none" ]] || exit 1; echo me ;;
  "ad app list "*) jq -c '[.[] | select((.name | startswith("fdai-mail")) and .aud == "AzureADMultipleOrgs" and (.secret | not)) | {id, name}]' "$APPS" ;;
  "ad app show "*)
    jq -e --arg id "$id" 'any(.[]; .id == $id)' "$APPS" >/dev/null || { echo "ERROR: Resource '$id' does not exist" >&2; exit 3; }
    jq -c --arg id "$id" '.[] | select(.id == $id) | {web: {redirectUris: .redirects}}' "$APPS" ;;
  "ad app owner list "*) jq -c --arg id "$id" '.[] | select(.id == $id) | .owners' "$APPS" ;;
  "ad app federated-credential list "*) jq -c --arg id "$id" '.[] | select(.id == $id) | .creds' "$APPS" ;;
  "ad app create "*)
    [[ "${MOCK_CREATE:-ok}" != "denied" ]] || { echo "ERROR: Insufficient privileges to complete the operation." >&2; exit 1; }
    echo "WARNING: note" >&2
    save --arg id "$NEW" --arg n "$(arg --display-name "$@")" --arg a "$(arg --sign-in-audience "$@")" --arg r "$(arg --web-redirect-uris "$@")" \
      '. + [{id:$id, name:$n, aud:$a, redirects:([$r] - [""]), owners:[], creds:[]}]'
    echo "$NEW" ;;
  "ad app update "*)
    uris="$(sed -E 's/.*--web-redirect-uris (.*) -o none$/\1/' <<<"$*")"
    save --arg id "$id" --arg u "$uris" 'map(if .id == $id then .redirects = ($u | split(" ")) else . end)' ;;
  "ad app federated-credential create "*)
    if [[ "${MOCK_LAG:-0}" -gt 0 && "$(grep -c "federated-credential create" "$AZ_LOG")" -le "$MOCK_LAG" ]]; then echo "ERROR: Resource '$id' does not exist" >&2; exit 1; fi
    [[ "${MOCK_CRED:-ok}" != "denied" ]] || { echo "ERROR: Insufficient privileges" >&2; exit 1; }
    save --arg id "$id" --argjson c "$(arg --parameters "$@")" 'map(if .id == $id then .creds += [$c] else . end)' ;;
  "rest --method GET "*) [[ "${MOCK_AUTH:-ok}" != "unreadable" ]] || exit 1; cat "$AUTH" ;;
  "rest --method PUT "*)
    [[ "${MOCK_AUTH:-ok}" != "denied" ]] || { echo "ERROR: Forbidden" >&2; exit 1; }
    body="$(arg --body "$@")"
    # "lossy" drops a setting from every write that adds the path, as a service with another schema would.
    if [[ "${MOCK_AUTH:-ok}" == "lossy" ]] && grep -q mail-approval <<<"$body"; then body="$(jq -c 'del(.properties.login)' <<<"$body")"; fi
    jq -c '. + {id: "x"}' <<<"$body" > "$AUTH" ;;
  "containerapp show -g rg-x -n ca-console "*FDAI_GRAPH_MAIL_APP_ID*) printf '%s\n' "${MOCK_RECORDED:-}" ;;
  *) echo "unexpected az call: $*" >&2; exit 9 ;;
esac
EOF_AZ
chmod +x "$T/bin/az"
export PATH="$T/bin:$PATH" AZ_LOG="$T/az.log" APPS="$T/apps.json" AUTH="$T/auth.json" NEW FDAI_MAIL_APP_RETRY_SECS=0

sed -n '/^# 4d\. Microsoft 365 mail app/,/^# 4e\. Mail Logic App/p' "$SCRIPT" | sed '$d' > "$T/step.sh"
[[ "$(wc -l < "$T/step.sh")" -gt 20 ]] || fail "the mail app step was not found in the deploy script"

cred() { jq -cn --arg s "$1" --arg i "${2:-$ISS}" '{name:"c", issuer:$i, subject:$s, audiences:["api://AzureADTokenExchange"]}'; }
# run [VAR=value...]: the deploy step, then the address that is known after the Container App exists.
run() {
  : > "$T/az.log"
  env M365_MAIL_APP=1 RUNTIME=aca RG=rg-x CA_CONSOLE_NAME=ca-console CUSTOM_DOMAIN= TENANT_ID="$TENANT" \
    UAMI_CONSOLE_PRINCIPAL="$WEB" UAMI_CORE_PRINCIPAL="$CORE" FDAI_AAD_ENDPOINT=https://login.microsoftonline.com "$@" \
    bash -c 'set -euo pipefail; source "$1/lib/az-common.sh"; source "$2"; register_mail_app_origins https://console.example
      echo "ENV=${CONSOLE_MAIL_ENV_ARGS[*]}"' _ "$SD" "$T/step.sh" > "$T/out" 2>&1 || fail "the step must never stop the deployment"
}

echo "[test] 1. turned off: no setting and no Azure call"
echo '[]' > "$T/apps.json"
run M365_MAIL_APP=0
has "ENV=" "output"; [[ ! -s "$T/az.log" ]] || fail "no Azure call expected"

echo "[test] 2. a first run creates one multitenant app without a permission, and trusts both identities"
run MOCK_LAG=2
has "ENV=FDAI_GRAPH_MAIL_APP_ID=$NEW" "setting"
[[ "$(app 'length')" == "1" && "$(app '.[0] | .name + " " + .aud')" == "fdai-mail-rg-x AzureADMultipleOrgs" ]] || fail "wrong app: $(app .)"
[[ "$(app '[.[0].creds[] | .name + "=" + .subject] | join(" ")')" == "fdai-console-99999999=$WEB fdai-core-77777777=$CORE" ]] || fail "wrong trust: $(app .)"
[[ "$(app '.[0].creds | map(.issuer) | unique | join(" ")')" == "$ISS" ]] || fail "wrong issuer"
[[ "$(app '.[0].redirects | join(" ")')" == "https://console.example/setup/mail-approval" ]] || fail "wrong address"
! grep -qE "permission|credential reset|secret" "$T/az.log" || fail "the app must get no permission and no secret"

echo "[test] 3. a rerun changes nothing, recorded or not, and one identity for both is trusted once"
run MOCK_RECORDED="$NEW"; [[ "$(wrote)" == "0" ]] || fail "recorded app changed"
run; [[ "$(wrote)" == "0" ]] || fail "unrecorded app changed"
has "ENV=FDAI_GRAPH_MAIL_APP_ID=$NEW" "found again"
echo '[]' > "$T/apps.json"; run UAMI_CORE_PRINCIPAL="$WEB"
[[ "$(app '.[0].creds | length')" == "1" ]] || fail "one identity needs one trust"

echo "[test] 4. an app set up by hand is completed, and its other addresses stay"
jq -n --arg id "$OLD" --argjson c "$(cred "$WEB")" '[{id:$id, name:"fdai-mail", aud:"AzureADMultipleOrgs", redirects:["https://kept.example/x"], owners:[], creds:[$c]}]' > "$T/apps.json"
run
[[ "$(app 'length')" == "1" && "$(app '.[0].creds | length')" == "2" ]] || fail "not completed: $(app .)"
[[ "$(app '.[0].redirects | sort | join(" ")')" == "https://console.example/setup/mail-approval https://kept.example/x" ]] || fail "addresses: $(app .)"

echo "[test] 5. an app that someone else could use is never taken over"
for theirs in '.owners = ["someone"]' '.secret = true' ".creds += [$(cred other-principal)]" ".creds[0].issuer = \"https://evil.example\""; do
  jq -n --arg id "$OLD" --argjson c "$(cred "$WEB")" "[{id:\$id, name:\"fdai-mail-rg-x\", aud:\"AzureADMultipleOrgs\", redirects:[], owners:[], creds:[\$c]} | $theirs]" > "$T/apps.json"
  run
  has "ENV=FDAI_GRAPH_MAIL_APP_ID=$NEW" "own app ($theirs)"
done

echo "[test] 6. an unfinished app is completed, also by a service principal; a recorded app that was deleted is replaced"
echo '[]' > "$T/apps.json"
run MOCK_CRED=denied
has "the Microsoft 365 mail app is not complete (ERROR: Insufficient privileges)" "reason"
run MOCK_USER=none
[[ "$(app 'length')" == "1" && "$(app '.[0].creds | length')" == "2" ]] || fail "not completed: $(app .)"
echo '[]' > "$T/apps.json"
run MOCK_RECORDED="$OLD"
has "ENV=FDAI_GRAPH_MAIL_APP_ID=$NEW" "replacement"

echo "[test] 7. without the right to register apps the deployment continues and keeps the recorded app"
echo '[]' > "$T/apps.json"
run MOCK_CREATE=denied; has "follow the commands on the Console mail card" "hint"; grep -qx "ENV=" "$T/out" || fail "no setting may be invented"
run MOCK_ENTRA=unreadable MOCK_RECORDED="$OLD"
has "ENV=FDAI_GRAPH_MAIL_APP_ID=$OLD" "recorded app lost"
[[ "$(wrote)" == "0" ]] || fail "nothing may be created when apps cannot be read"
! grep -q "FDAI_PRIVILEGED_HANDOFF" "$T/out" || fail "an optional app must not look like a blocking handoff"

echo "[test] 8. wiring: both runtimes pass the setting, a changed one is not skipped, and the Console uses the same address"
[[ "$(grep -cE '^ +"\$\{CONSOLE_MAIL_ENV_ARGS\[@\]\}"$' "$SCRIPT")" -eq 2 ]] || fail "Container Apps and AKS must both receive the setting"
grep -Fq 'select(.name == "FDAI_GRAPH_MAIL_APP_ID") | .value][0] // "") == $mail' "$SCRIPT" || fail "the skip check must compare the setting"
if FDAI_M365_MAIL_APP=yes bash "$SCRIPT" --dry-run --resource-group rg-x > "$T/out" 2>&1; then fail "an unknown value must be rejected"; fi
has "FDAI_M365_MAIL_APP must be 1 or 0" "validation message"
WEB_SRC="$SD/../../../console_rs"
for file in templates/settings/scripts/13-graph-mail.js src/access_gate.rs src/domains/settings/part1_diagnostic_http_client.rs; do
  grep -Fq '"/setup/mail-approval"' "$WEB_SRC/$file" || fail "$file uses another return address"
done
grep -Fq '_AUTH_OPEN_PATHS=(/healthz /readyz "$FDAI_MAIL_APPROVAL_PATH" "${FDAI_CONSOLE_OPEN_PATHS[@]}")' "$SCRIPT" || fail "a new installation must let the approval return"
grep -Fq '! fdai_easy_auth_allows_path "$FDAI_MAIL_APPROVAL_PATH" <<<"$_AUTH_CUR"' "$SCRIPT" || fail "the skip check must compare the sign-in exception"

echo "[test] 9. the sign-in exception adds one path, keeps every other setting, and is undone when Azure changes more"
BEFORE='{"id":"x","properties":{"platform":{"enabled":true},"globalValidation":{"unauthenticatedClientAction":"RedirectToLoginPage","excludedPaths":["/healthz"]},"login":{"preserveUrlFragmentsForLogins":true}}}'
allow() { : > "$T/az.log"; env "$@" bash -c 'source "$1/lib/az-common.sh"; fdai_easy_auth_allow_path https://arm.example/current "$FDAI_MAIL_APPROVAL_PATH"' _ "$SD" > "$T/out" 2>&1; }
puts() { grep -c "^rest --method PUT" "$T/az.log" || true; }
same() { jq -e --argjson b "$BEFORE" "$1" "$T/auth.json" >/dev/null || fail "$2: $(cat "$T/auth.json")"; }
echo "$BEFORE" > "$T/auth.json"
allow A=1 || fail "the exception was not added"
same '.properties == ($b.properties | .globalValidation.excludedPaths += ["/setup/mail-approval"])' "only one path may change"
allow A=1 && [[ "$(puts)" == "0" ]] || fail "a rerun must not write"
echo "$BEFORE" > "$T/auth.json"
if allow MOCK_AUTH=lossy; then fail "a changed setting must be reported"; fi
has "the previous ones were restored" "reason"; same '.properties == $b.properties' "not restored"
icons() { bash -c 'source "$1/lib/az-common.sh"; fdai_easy_auth_allow_path https://arm.example/current "${FDAI_CONSOLE_OPEN_PATHS[@]}"' _ "$SD" > "$T/out" 2>&1; }
jq '.properties.globalValidation.excludedPaths += ["/favicon.ico"]' <<<"$BEFORE" > "$T/auth.json"; : > "$T/az.log"
icons || fail "the icon exceptions were not added"
same '.properties == ($b.properties | .globalValidation.excludedPaths += ["/favicon.ico", "/apple-touch-icon.png", "/brand/fdai-favicon.svg", "/teams", "/api/v1/outside-calls"])' "each icon must be added once"
[[ "$(puts)" == "1" ]] || fail "all icons belong in one write"
for icon in favicon.ico apple-touch-icon.png fdai-favicon.svg; do [[ -s "$WEB_SRC/assets/brand/$icon" ]] || fail "the Console has no $icon"; done
echo "$BEFORE" > "$T/auth.json"
for broken in denied unreadable; do
  if allow MOCK_AUTH="$broken"; then fail "$broken must be reported"; fi
  same '.properties == $b.properties' "$broken changed the settings"
done

echo "[test] PASS: Microsoft 365 mail app checks passed."
