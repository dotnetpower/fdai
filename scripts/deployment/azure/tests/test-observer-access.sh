#!/usr/bin/env bash
# Mocked regression suite for lib/observer-access.sh. Uses a fake `az` with in-memory state files;
# no Azure call is made.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"

TENANT="00000000-0000-0000-0000-0000000000aa"
OTHER_TENANT="00000000-0000-0000-0000-0000000000bb"
CORE="00000000-0000-0000-0000-0000000000cc"
export MOCK_DIR="$T/state" MOCK_TENANT="$TENANT"

cat > "$T/bin/az" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "$MOCK_DIR/log"
arg() { local want="$1"; shift; while [[ $# -gt 0 ]]; do [[ "$1" == "$want" ]] && { echo "$2"; return; }; shift; done; }
case "$1 $2" in
  "account show") echo "${MOCK_DEFAULT_TENANT:-$MOCK_TENANT}" ;;
  "containerapp list") cat "$MOCK_DIR/apps.json"; exit "${MOCK_APPS_RC:-0}" ;;
  "group show") cat "$MOCK_DIR/group-tag" 2>/dev/null || true ;;
  "tag update") tag="$(arg --tags "$@")"; echo "${tag#*=}" > "$MOCK_DIR/group-tag" ;;
  "account list") cat "$MOCK_DIR/account-list.json" ;;
  "identity list")
    jq -sc '.' "$MOCK_DIR"/identity-*.json 2>/dev/null || echo '[]' ;;
  "identity create")
    n="$(arg -n "$@")"
    [[ "${MOCK_DENY_IDENTITY:-0}" == "1" ]] && { echo "(AuthorizationFailed) denied" >&2; exit 1; }
    jq -cn --arg n "$n" '{name:$n, id:("/ids/"+$n), clientId:("client-"+$n), principalId:("principal-"+$n)}' > "$MOCK_DIR/identity-$n.json" ;;
  "identity federated-credential") [[ "$3" == "show" ]] && exit 3; exit 0 ;;
  "rest "*)
    url="$(arg --url "$@")"
    if [[ "$url" == https://graph.example.invalid/* ]]; then
      [[ "${MOCK_DENY_GRAPH:-}" != *"$(arg --method "$@")"* ]] || { echo "Forbidden (Authorization_RequestDenied)" >&2; exit 1; }
      case "$(arg --method "$@") $url" in
        "POST "*/groups) echo "$MOCK_GROUP" ;;
        "POST "*/members/*) jq -r '."@odata.id" | split("/")[-1]' <<<"$(arg --body "$@")" >> "$MOCK_DIR/members" ;;
        "GET "*/members/*) jq -Rn '{value: [inputs | {id: .}]}' < <(cat "$MOCK_DIR/members" 2>/dev/null || true) ;;
        "GET "*) echo "{\"id\":\"$MOCK_GROUP\",\"securityEnabled\":${MOCK_GROUP_SECURITY:-true},\"groupTypes\":[]}" ;;
      esac
      exit 0
    fi
    path="${url#https://management.azure.com}"; path="${path%%\?*}"
    if [[ "$(arg --method "$@")" == "PUT" ]]; then
      scope="${path%/providers/Microsoft.Authorization/*}"
      if grep -qxF -- "$scope" "$MOCK_DIR/deny"; then
        echo 'Forbidden({"error":{"code":"AuthorizationFailed"}})' >&2; exit 1
      fi
      if [[ -f "$MOCK_DIR/principal-lag" ]]; then
        rm -f "$MOCK_DIR/principal-lag"
        echo 'Bad Request({"error":{"code":"PrincipalNotFound"}})' >&2; exit 1
      fi
      key="$(printf '%s' "$path" | sha256sum | cut -c1-24)"
      jq -c --arg s "$scope" '. + {scope:$s} | .properties.scope = $s' <<<"$(arg --body "$@")" > "$MOCK_DIR/ra-$key.json"
      exit 0
    fi
    case "$path" in
      /subscriptions)
        if [[ "$url" == *skip=1* ]]; then cat "$MOCK_DIR/subs-2.json"; else cat "$MOCK_DIR/subs-1.json"; fi ;;
      */descendants) cat "$MOCK_DIR/descendants.json" ;;
      */roleAssignments)
        scope="${path%/providers/Microsoft.Authorization/*}"
        jq -sc --arg s "$scope" --arg mg "${MOCK_INHERIT_FROM:-}" \
          '{value: [.[] | select(.scope == $s or ($mg != "" and .scope == $mg))]}' "$MOCK_DIR"/ra-*.json 2>/dev/null || echo '{"value":[]}' ;;
      *) echo "unexpected GET $path" >&2; exit 1 ;;
    esac ;;
  "containerapp identity") [[ "${MOCK_ATTACH_FAIL:-0}" == "1" ]] && exit 1; exit 0 ;;
  "containerapp update") exit 0 ;;
  "aks show") echo "https://issuer.example.invalid/" ;;
  *) echo "unexpected az $*" >&2; exit 1 ;;
esac
MOCK
chmod +x "$T/bin/az"
export PATH="$T/bin:$PATH" FDAI_OA_RETRY_DELAY=0 FDAI_AZ_RETRY_ATTEMPTS=1
export FDAI_ARM_ENDPOINT=https://management.azure.com FDAI_GRAPH_ENDPOINT=https://graph.example.invalid
export MOCK_GROUP="00000000-0000-0000-0000-0000000000ee"

sub_id() { printf '00000000-0000-0000-0000-%012d' "$1"; }
reset_state() {
  local count="$1" i
  rm -rf "$MOCK_DIR"; mkdir -p "$MOCK_DIR"; : > "$MOCK_DIR/deny"; : > "$MOCK_DIR/log"; echo '[]' > "$MOCK_DIR/account-list.json"
  for (( i = 1; i <= count; i++ )); do
    jq -cn --arg id "$(sub_id "$i")" --arg n "sub $i" --arg t "$TENANT" '{subscriptionId:$id, displayName:$n, state:"Enabled", tenantId:$t}'
  done | jq -sc '{value: .[:1], nextLink: "https://management.azure.com/subscriptions?api-version=2022-12-01&skip=1"}, {value: .[1:]}' > "$T/pages"
  sed -n 1p "$T/pages" > "$MOCK_DIR/subs-1.json"
  sed -n 2p "$T/pages" | jq -c --arg t "$TENANT" --arg o "$OTHER_TENANT" '.value += [
    {subscriptionId:"00000000-0000-0000-0000-0000000000d1", displayName:"disabled", state:"Disabled", tenantId:$t},
    {subscriptionId:"00000000-0000-0000-0000-0000000000d2", displayName:"other tenant", state:"Enabled", tenantId:$o}]' > "$MOCK_DIR/subs-2.json"
}
fail() { echo "FAIL: $*" >&2; exit 1; }
eq() { [[ "$1" == "$2" ]] || fail "$3: expected '$2', got '$1'"; }
puts() { grep -c -- "--method PUT" "$MOCK_DIR/log" || true; }
env_value() { local kv; for kv in "${OA_CORE_ENV[@]}"; do [[ "$kv" == "$1="* ]] && { echo "${kv#*=}"; return; }; done; }

# shellcheck source=../lib/az-common.sh
source "$SD/lib/az-common.sh"
# shellcheck source=../lib/observer-access.sh
source "$SD/lib/observer-access.sh"
fdai_install_az_subscription_wrapper "$(sub_id 1)"
OA_RG=rg-fdai-mock; OA_SUB_ID="$(sub_id 1)"; OA_TENANT_ID="$TENANT"; OA_REGION=koreacentral; OA_CORE_PRINCIPAL="$CORE"
MG="/providers/Microsoft.Management/managementGroups/${TENANT}"

echo "[1] inspect is read-only, follows pages and ignores disabled and foreign subscriptions"
reset_state 3
fdai_oa_inspect
eq "$OA_SUBS_TOTAL" 3 "subscriptions"; eq "$OA_STATE" pending "state"; eq "${#OA_POOL_MISSING[@]}" 3 "missing identities"
! grep -qE -- "--method PUT|identity create" "$MOCK_DIR/log" || fail "inspect changed Azure"

echo "[2] management group: identities created, one Reader each, core extras, then idempotent"
touch "$MOCK_DIR/principal-lag"
fdai_oa_apply >/dev/null
eq "$OA_MODE" management-group "mode"; eq "${#OA_POOL_IDS[@]}" 3 "pool"; eq "$OA_UNCOVERED_JSON" "[]" "uncovered"
eq "$(jq -sr --arg s "$MG" '[.[] | select(.scope == $s)] | length' "$MOCK_DIR"/ra-*.json)" 8 "assignments (4 readers + 4 core extras)"
eq "$(jq -sr 'map(select(.scope | startswith("/subscriptions/"))) | length' "$MOCK_DIR"/ra-*.json)" 0 "no per-subscription grant"
eq "$(env_value FDAI_ARG_UAMI_CLIENT_IDS)" "client-id-fdai-arg-reader-00,client-id-fdai-arg-reader-01,client-id-fdai-arg-reader-02" "client ids"
: > "$MOCK_DIR/log"
fdai_oa_apply >/dev/null
eq "$OA_STATE" ready "second run"; eq "$(puts)" 0 "second run writes"

echo "[3] no management group rights: falls back to every subscription and prints the admin command"
reset_state 3; echo "$MG" > "$MOCK_DIR/deny"
out="$(fdai_oa_apply 2>&1)"
[[ "$out" == *"3 of 3 subscription(s) readable (subscription scope)"* && "$out" == *"--role Reader --scope \"${MG}\""* ]] || fail "fallback output: $out"
fdai_oa_inspect; eq "$OA_STATE" ready "fallback state is complete"

echo "[4] partly denied: the denied subscription is reported by name, the rest is granted"
reset_state 3; { echo "$MG"; echo "/subscriptions/$(sub_id 2)"; } > "$MOCK_DIR/deny"
fdai_oa_apply >/dev/null 2>&1
eq "$(jq -r '.[].name' <<<"$OA_UNCOVERED_JSON")" "sub 2" "uncovered"
eq "$(env_value FDAI_PENDING_SUBSCRIPTIONS_B64 | tr -- '-_' '+/' | base64 -d | jq -r '.[0].id')" "$(sub_id 2)" "pending env"

echo "[5] pool never exceeds 20 identities"
reset_state 27
fdai_oa_apply >/dev/null
eq "${#OA_POOL_IDS[@]}" 20 "pool cap"

echo "[6] a narrower management group is a hard boundary"
reset_state 3
jq -cn --arg id "$(sub_id 1)" --arg b "$(sub_id 2)" '{value:[{name:$id,type:"/subscriptions"},{name:$b,type:"/subscriptions"},{name:"child",type:"Microsoft.Management/managementGroups"}]}' > "$MOCK_DIR/descendants.json"
echo "/providers/Microsoft.Management/managementGroups/mg-narrow" > "$MOCK_DIR/deny"
OA_MANAGEMENT_GROUP=mg-narrow
fdai_oa_apply >/dev/null 2>&1
eq "$(jq -r '.[].name' <<<"$OA_UNCOVERED_JSON")" "sub 3" "outside boundary"
! grep -- "--method PUT" "$MOCK_DIR/log" | grep -q "$(sub_id 3)" || fail "granted outside the boundary"
unset OA_MANAGEMENT_GROUP

echo "[7] identities cannot be created: core still gets access"
reset_state 2
MOCK_DENY_IDENTITY=1 fdai_oa_apply >/dev/null 2>&1
eq "${#OA_POOL_IDS[@]}" 0 "no pool"; eq "$OA_MODE" management-group "core access"; eq "$(env_value FDAI_ARG_UAMI_CLIENT_IDS)" "" "no pool env"

echo "[8] unreadable subscriptions: nothing is changed"
reset_state 1; echo '{"value":[]}' > "$MOCK_DIR/subs-1.json"
! fdai_oa_apply >/dev/null 2>&1 || fail "must report unreadable state"
eq "$(puts)" 0 "no write"

echo "[9] default CLI account in another tenant: never writes at a management group"
reset_state 2; jq -c '.value' "$MOCK_DIR/subs-1.json" > "$MOCK_DIR/account-list.json"
MOCK_DEFAULT_TENANT="$OTHER_TENANT" fdai_oa_apply >/dev/null 2>&1
! grep -- "--method PUT" "$MOCK_DIR/log" | grep -q managementGroups || fail "management group write in the wrong tenant"

echo "[10] only read-only built-in roles are ever assigned"
eq "$(jq -sr '[.[].properties.roleDefinitionId | split("/")[-1]] | unique | length <= 5' "$MOCK_DIR"/ra-*.json)" true "role set"
! grep -qE "8e3af657|b24988ac|18d7d88d" "$SD/lib/observer-access.sh" || fail "write role id present"

# --- update-console-azure.sh: the real functions, with rollout verification stubbed -----------------
UPD="$SD/update-console-azure.sh"
awk '/^OBSERVER_ACCESS_PENDING=0$/ { on = 1 } on && /^inspect_observer_access$/ { on = 0 } on' "$UPD" > "$T/fn.sh"
awk '/^set_app_env\(\) \{$/ { on = 1 } on && /^for _i in / { exit } on' "$UPD" >> "$T/fn.sh"
bash -n "$T/fn.sh"
grep -q "apply_observer_access_if_needed()" "$T/fn.sh" || fail "could not extract the update functions"
verify_workload_readback() { VERIFY_CALLS=$((VERIFY_CALLS + 1)); [[ "$VERIFY_CALLS" -gt "${VERIFY_FAILS:-0}" ]]; }
prepare_update() {
  local scope="$1" pinned="${2:-}"
  # shellcheck disable=SC1091
  source "$T/fn.sh"
  VERIFY_CALLS=0 RUNTIME=aca SKIP_OBSERVER_ACCESS=0 RG="$OA_RG" SUB_ID="$OA_SUB_ID" RG_LOCATION=koreacentral
  declare -gA APP_NAMES=([core-control-plane]=ca-core) APP_CONTAINER_NAMES=([core-control-plane]=core) COMP_SELECTED=([core-control-plane]=1)
  T_COMP=(core-control-plane) T_NAME=(ca-core) T_TGT_IMG=(image@new)
  jq -cn --arg n core --arg c client-core --arg p "$CORE" '{name:$n, id:"/ids/core", clientId:$c, principalId:$p}' > "$MOCK_DIR/identity-core.json"
  ACA_APPS_JSON="$(jq -cn --arg s "$scope" --arg p "$pinned" '[{name:"ca-core", identity:{userAssignedIdentities:{"/ids/core":{}}},
    properties:{template:{containers:[{env:[{name:"FDAI_OBSERVE_SCOPE",value:$s},{name:"FDAI_OBSERVE_SCOPE_PINNED",value:$p},{name:"FDAI_AZURE_CLIENT_ID",value:"client-core"}]}]}}}]')"
}

echo "[11] update: an existing installation gets identities, access and Core settings"
reset_state 3; prepare_update subscription
inspect_observer_access
eq "$OBSERVER_ACCESS_PENDING" 1 "pending"; eq "$(grep -cE -- "--method PUT|create|assign|update" "$MOCK_DIR/log" || true)" 0 "preflight writes"
apply_observer_access_if_needed >/dev/null
grep -q "containerapp identity assign .*--user-assigned /ids/id-fdai-arg-reader-00 /ids/id-fdai-arg-reader-01 /ids/id-fdai-arg-reader-02" "$MOCK_DIR/log" || fail "identities not attached"
grep -q "containerapp update .*FDAI_OBSERVE_SCOPE=management-group .*FDAI_ARG_UAMI_CLIENT_IDS=client-id-fdai-arg-reader-00," "$MOCK_DIR/log" || fail "core env not set"

echo "[12] update: a finished installation is not touched again"
ACA_APPS_JSON="$(jq -c --argjson ids "$(printf '%s\n' "${OA_POOL_IDS[@]}" | jq -Rn '[inputs | {(.): {}}] | add')" \
  --argjson env "$(printf '%s\n' "${OA_CORE_ENV[@]}" | jq -Rn '[inputs | capture("^(?<name>[^=]+)=(?<value>.*)$")]')" \
  '.[0].identity.userAssignedIdentities += $ids | .[0].properties.template.containers[0].env = ($env + [{name:"FDAI_AZURE_CLIENT_ID",value:"client-core"}])' <<<"$ACA_APPS_JSON")"
OBSERVER_ACCESS_PENDING=0; inspect_observer_access
eq "$OBSERVER_ACCESS_PENDING" 0 "second update"

echo "[13] update: chosen narrower scopes and opt-out stay as they are"
for case in "rg:" "subscription:1"; do
  reset_state 3; prepare_update "${case%%:*}" "${case#*:}"; inspect_observer_access
  eq "$OBSERVER_ACCESS_PENDING" 0 "scope $case"; [[ "$OBSERVER_ACCESS_STATUS" == unchanged* ]] || fail "status: $OBSERVER_ACCESS_STATUS"
done
prepare_update subscription; SKIP_OBSERVER_ACCESS=1; inspect_observer_access; eq "$OBSERVER_ACCESS_PENDING" 0 "opt-out"

echo "[14] update: Core not ready with new settings gets the previous ones back"
reset_state 2; prepare_update subscription; inspect_observer_access
VERIFY_FAILS=1 apply_observer_access_if_needed >/dev/null 2>&1 || fail "restored Core must not fail the update"
tail -n 1 <(grep "containerapp update" "$MOCK_DIR/log") | grep -q "FDAI_OBSERVE_SCOPE=subscription .*FDAI_ARG_UAMI_CLIENT_IDS= " || fail "previous settings not restored"
VERIFY_CALLS=0
! VERIFY_FAILS=9 apply_observer_access_if_needed >/dev/null 2>&1 || fail "unrecoverable Core must trigger the image rollback"

echo "[15] update: a failed attach leaves Core settings unchanged"
reset_state 2; prepare_update subscription; inspect_observer_access
MOCK_ATTACH_FAIL=1 apply_observer_access_if_needed >/dev/null 2>&1
! grep -q "containerapp update" "$MOCK_DIR/log" || fail "settings changed without identities"

echo "[16] install: administrator commands name only the chosen observation scope"
handoff() (
  SUB_ID=sub-1 RG=rg-a RUNTIME=aca ACR_ID=/acr UAMI_CONSOLE_PRINCIPAL=p-web UAMI_OPERATOR_PRINCIPAL=p-ops UAMI_CORE_PRINCIPAL=p-core FDAI_KV_ID="" OAI_ID=""
  _OBSERVE_TARGET_SCOPES=("$@")
  eval "$(sed -n '/^print_azure_rbac_handoff()/,/^}/p' "$(dirname "${BASH_SOURCE[0]}")/../deploy-console-azure.sh")"
  print_azure_rbac_handoff p-core Reader "$1" 2>&1
)
out="$(handoff /subscriptions/sub-1/resourceGroups/rg-a /subscriptions/sub-1/resourceGroups/rg-b)"
! grep -q -- '--scope "/subscriptions/sub-1"$' <<<"$out" || fail "resource group observation asks for a subscription role"
eq "$(grep -c -- '--role "Reader"' <<<"$out")" 2 "one Reader command per resource group"
out="$(handoff /subscriptions/sub-1)"
eq "$(grep -c -- '--scope "/subscriptions/sub-1"$' <<<"$out")" 6 "subscription observation"

echo "[17] install: the Console log role stays inside the chosen observation scope"
console_role() (
  UAMI_CONSOLE_PRINCIPAL=p-web UAMI_CONSOLE=id-web
  _OBSERVE_TARGET_SCOPES=("$@")
  az() { echo "$*"; }
  eval "$(sed -n '/^assign_console_log_reader()/,/^}/p' "$(dirname "${BASH_SOURCE[0]}")/../deploy-console-azure.sh")"
  assign_console_log_reader 2>&1 | grep "role assignment create"
)
out="$(console_role /subscriptions/sub-1/resourceGroups/rg-a /subscriptions/sub-1/resourceGroups/rg-b)"
eq "$(grep -c -- '--role Log Analytics Reader --scope /subscriptions/sub-1/resourceGroups/rg-[ab] ' <<<"$out")" 2 "one Console log role per resource group"
! grep -q -- '--scope /subscriptions/sub-1 ' <<<"$out" || fail "resource group observation gives the Console a subscription role"
eq "$(console_role /subscriptions/sub-1 | grep -c -- '--scope /subscriptions/sub-1 ')" 1 "subscription observation"

echo "[17b] install: a role that an administrator already gave is not listed as missing"
pending_roles() ( # pending_roles ROLE_THAT_EXISTS : the account may not assign roles, but it can read them
  given="$1" SUB_ID=sub-1 RG=rg-a UAMI_CONSOLE_PRINCIPAL=p-web UAMI_CONSOLE=id-web UAMI_CORE_PRINCIPAL=p-core UAMI_CORE=id-core
  _OBSERVE_TARGET_SCOPES=(/subscriptions/sub-1/resourceGroups/rg-a) OBSERVE_TARGET_LIST=()
  az() { case "$*" in *"assignment list"*"--role $given "*) echo /x/roleAssignments/1 ;; *"assignment create"*) return 1 ;; esac; }
  fdai_access_pending() { echo "PENDING $3 $4"; }
  for fn in has_role_assignment_with_rg_fallback assign_console_log_reader assign_core_observability_roles; do
    eval "$(sed -n "/^${fn}()/,/^}/p" "$(dirname "${BASH_SOURCE[0]}")/../deploy-console-azure.sh")"
  done
  { assign_console_log_reader; assign_core_observability_roles; } 2>/dev/null | grep -c '^PENDING'
)
eq "$(pending_roles "No such role")" 5 "every refused role is listed"
eq "$(pending_roles "Log Analytics Reader")" 3 "the two existing roles are left out"

echo "[18] install: selected scopes get read-only roles exactly there, and nothing else"
S1="$(sub_id 1)"; S2="$(sub_id 2)"
reset_state 2
OA_TENANT_ID="$TENANT"; OA_CORE_PRINCIPAL="$CORE"; OA_LOG="test"
fdai_oa_grant_targets "/subscriptions/$S1" "/subscriptions/$S2/resourceGroups/rg-a" >"$T/out" 2>&1
eq "${#OA_DENIED[@]}" 0 "nothing denied"
eq "$(cat "$MOCK_DIR"/ra-*.json | jq -r .scope | sort | uniq -c | awk '{print $1, $2}' | paste -sd' ')" \
  "5 /subscriptions/$S1 5 /subscriptions/$S2/resourceGroups/rg-a" "five read-only roles per scope"
! grep -q "identity create" "$MOCK_DIR/log" || fail "selected scopes need no reader identities"
fdai_oa_grant_targets "/subscriptions/$S1" >/dev/null 2>&1
eq "$(grep -c -- '--method PUT' "$MOCK_DIR/log")" 10 "a second run grants nothing again"

echo "[19] install: a selected scope without permission is reported and never stops the run"
reset_state 2
echo "/subscriptions/$S2" > "$MOCK_DIR/deny"
fdai_oa_grant_targets "/subscriptions/$S1" "/subscriptions/$S2" >"$T/out" 2>&1 || fail "a denied scope stopped the run"
eq "${OA_DENIED[*]}" "/subscriptions/$S2" "denied scope"
grep -q -- "--role Reader --scope \"/subscriptions/$S2\"" "$T/out" || fail "no administrator command"
grep -q "1 of 2 selected scope(s) readable" "$T/out" || fail "wrong count"

echo "[20] install: an inherited role does not replace the selected one, and is named for removal"
reset_state 1
MG="/providers/Microsoft.Management/managementGroups/$TENANT"
_oa_grant "$MG" "$CORE" "$OA_ROLE_READER"
MOCK_INHERIT_FROM="$MG" fdai_oa_grant_targets "/subscriptions/$S1/resourceGroups/rg-a" >"$T/out" 2>&1
eq "$(cat "$MOCK_DIR"/ra-*.json | jq -r .scope | grep -c resourceGroups/rg-a)" 5 "own roles at the group"
grep -q "az role assignment delete --assignee \"$CORE\" --scope \"$MG\"" "$T/out" || fail "the wider role is not named"

echo "[21] install: --observe-targets is checked and reduced to what it means"
targets() (
  D="$(dirname "${BASH_SOURCE[0]}")/../deploy-console-azure.sh"
  eval "$(sed -n '/^validate_azure_resource_group()/,/^}/p; /^OBSERVE_TARGET_LIST=()/p; /^parse_observe_targets()/,/^}/p' "$D")"
  OBSERVE_TARGETS="$1"; parse_observe_targets 2>&1; echo "$OBSERVE_TARGETS"
)
eq "$(targets " ${S1^^} , $S2/rg-a,$S2/RG-A,$S1/rg-b,")" "$S1,$S2/rg-a" "normalized list"
for bad in "" "rg-a" "$S1/rg a;id" "$S1/" "$S1/rg-a/x" '$(id)'; do
  if targets "$bad" >/dev/null; then fail "accepted '$bad'"; fi
done
if targets "$(for i in $(seq 1 101); do printf '%s/rg-%s,' "$S1" "$i"; done)" >/dev/null; then fail "accepted 101 targets"; fi

echo "[22] install again: the scope of the existing installation is kept"
apps() { jq -cn --args '[{name:"ca-other", properties:{template:{containers:[{env:[{name:"FDAI_OBSERVE_SCOPE",value:"rg"}]}]}}},
  {name:"ca-core", properties:{template:{containers:[{env:[$ARGS.positional[] | split("=") | {name:.[0], value:.[1]}]}]}}}]' "$@" > "$MOCK_DIR/apps.json"; }
installed() { fdai_oa_installed_scope rg-own ca-core "$S1"; }
apps "OTHER=x" "FDAI_OBSERVE_SCOPE=subscription" "FDAI_OBSERVE_SCOPE_PINNED=1" "FDAI_OBSERVE_TARGETS=$S1,$S2/rg-a"
eq "$(installed)" "subscription|||$S1,$S2/rg-a" "selection"
IFS='|' read -r a b c d <<<"$(installed)"; eq "$a/$b/$c/$d" "subscription///$S1,$S2/rg-a" "empty fields stay in place"
apps "FDAI_OBSERVE_SCOPE=rg" "FDAI_OBSERVE_RGS=rg-a,rg-b"; eq "$(installed)" "rg||rg-a,rg-b|" "groups by name"
apps "FDAI_OBSERVE_SCOPE=management-group" "FDAI_OBSERVE_MANAGEMENT_GROUP=mg-a"; eq "$(installed)" "management-group|mg-a||" "management group"
apps "OTHER=x"; eq "$(installed)" "" "an app without a scope"
echo '[]' > "$MOCK_DIR/apps.json"; eq "$(installed)" "" "no app"
apps "FDAI_OBSERVE_SCOPE=other"; if installed; then fail "accepted an unknown scope"; fi
echo '(ResourceGroupNotFound) none' > "$MOCK_DIR/apps.json"; eq "$(MOCK_APPS_RC=3 installed)" "" "no resource group"
echo '(AuthorizationFailed) denied' > "$MOCK_DIR/apps.json"; if MOCK_APPS_RC=1 installed; then fail "a failed read looks like a new installation"; fi


echo "[23] reader group: one assignment for the group, members added, and the next run changes nothing"
at_mg() { jq -sr --arg s "$MG" '[.[] | select(.scope == $s) | .properties | "\(.principalType) \(.principalId)"] | unique | join(",")' "$MOCK_DIR"/ra-*.json; }
reset_state 3
OA_READER_GROUP=create fdai_oa_apply >/dev/null 2>&1
eq "$OA_GROUP_ID" "$MOCK_GROUP" "group"; eq "${#OA_GROUP_MISSING[@]}" 0 "all members added"
eq "$(sort "$MOCK_DIR/members" | paste -sd,)" "principal-id-fdai-arg-reader-00,principal-id-fdai-arg-reader-01,principal-id-fdai-arg-reader-02" "members"
eq "$(at_mg)" "Group $MOCK_GROUP,ServicePrincipal $CORE" "assignments at the management group"
eq "$(jq -sr --arg g "$MOCK_GROUP" '[.[] | select(.properties.principalId == $g) | .properties.roleDefinitionId | split("/")[-1]] | join(",")' "$MOCK_DIR"/ra-*.json)" "$OA_ROLE_READER" "the group only reads"
: > "$MOCK_DIR/log"
fdai_oa_apply >/dev/null 2>&1
eq "$OA_STATE" ready "remembered group"; eq "$(grep -cE -- "--method (PUT|POST)" "$MOCK_DIR/log" || true)" 0 "second run writes"

echo "[24] reader group: moving an existing installation keeps the individual assignments"
reset_state 2; fdai_oa_apply >/dev/null 2>&1; before="$(ls "$MOCK_DIR"/ra-*.json | wc -l)"
OA_READER_GROUP="$MOCK_GROUP" fdai_oa_apply >/dev/null 2>&1
eq "$(ls "$MOCK_DIR"/ra-*.json | wc -l)" "$((before + 1))" "only the group assignment is new"
! grep -q -- "--method DELETE\|assignment delete" "$MOCK_DIR/log" || fail "an assignment was removed"
OA_READER_GROUP=individual fdai_oa_apply >/dev/null 2>&1; fdai_oa_inspect
eq "$OA_GROUP_ID" "" "back to individual"; eq "$OA_STATE" ready "individual assignments are still there"

echo "[25] reader group: missing Entra rights never stop the run"
reset_state 2
out="$(MOCK_DENY_GRAPH=POST; export MOCK_DENY_GRAPH; OA_READER_GROUP=create fdai_oa_apply 2>&1)" || fail "a denied group stopped the run"
[[ "$out" == *"each reader identity gets its own assignment"* && "$(at_mg)" != *Group* ]] || fail "no individual assignments: $out"
reset_state 2
export MOCK_DENY_GRAPH=POST; OA_READER_GROUP="$MOCK_GROUP" fdai_oa_apply >"$T/out" 2>&1 || fail "a denied membership stopped the run"; unset MOCK_DENY_GRAPH
eq "${#OA_GROUP_MISSING[@]}" 2 "members left to add"; eq "$(at_mg)" "Group $MOCK_GROUP,ServicePrincipal $CORE" "group assignment"
grep -q "az ad group member add --group \"$MOCK_GROUP\"" "$T/out" || fail "no command for the group owner"
reset_state 2
MOCK_GROUP_SECURITY=false; export MOCK_GROUP_SECURITY; OA_READER_GROUP="$MOCK_GROUP" fdai_oa_apply >/dev/null 2>&1; unset MOCK_GROUP_SECURITY
eq "$OA_GROUP_ID" "" "a group that cannot hold roles is not used"
echo "observer-access: all checks passed"
