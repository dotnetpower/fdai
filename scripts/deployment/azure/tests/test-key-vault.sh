#!/usr/bin/env bash
# Mocked regression suite for lib/key-vault.sh. Uses fake `az` and `kubectl` commands with state files;
# no Azure or Kubernetes call is made.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/tmp"
export MOCK_DIR="$T/state" TMPDIR="$T/tmp"

cat > "$T/bin/az" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "$MOCK_DIR/log"
arg() { local want="$1"; shift; while [[ $# -gt 0 ]]; do [[ "$1" == "$want" ]] && { echo "$2"; return; }; shift; done; }
vault_json() { # <name> <region> <access> <purge>
  jq -cn --arg n "$1" --arg l "$2" --arg a "$3" --argjson p "$4" '{name:$n, location:$l,
    id:"/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-mock/providers/Microsoft.KeyVault/vaults/\($n)",
    properties:{vaultUri:"https://\($n).vault.azure.net/", publicNetworkAccess:$a, enableRbacAuthorization:true, enablePurgeProtection:$p}}'
}
case "$1 ${2:-}" in
  "keyvault show")
    [[ -f "$MOCK_DIR/show-error" ]] && { cat "$MOCK_DIR/show-error" >&2; exit 1; }
    [[ -f "$MOCK_DIR/vault.json" ]] || { echo "(ResourceNotFound) was not found" >&2; exit 3; }
    if [[ "$(arg --query "$@")" == "properties.publicNetworkAccess" ]]; then
      jq -r .properties.publicNetworkAccess "$MOCK_DIR/vault.json"
    else cat "$MOCK_DIR/vault.json"; fi ;;
  "keyvault list-deleted") cat "$MOCK_DIR/deleted.json" 2>/dev/null || echo null ;;
  "keyvault recover") vault_json "$(arg -n "$@")" koreacentral Disabled false > "$MOCK_DIR/vault.json" ;;
  "keyvault create")
    [[ -f "$MOCK_DIR/create-error" ]] && { cat "$MOCK_DIR/create-error" >&2; exit 1; }
    purge=false; [[ "$*" == *--enable-purge-protection* ]] && purge=true
    vault_json "$(arg -n "$@")" "$(arg -l "$@")" "$(arg --public-network-access "$@")" "$purge" > "$MOCK_DIR/vault.json" ;;
  "keyvault update")
    [[ -f "$MOCK_DIR/policy-locked" ]] && exit 0
    v="$(arg --public-network-access "$@")"
    [[ -z "$v" ]] || { jq -c --arg v "$v" '.properties.publicNetworkAccess=$v' "$MOCK_DIR/vault.json" > "$MOCK_DIR/v"; mv "$MOCK_DIR/v" "$MOCK_DIR/vault.json"; } ;;
  "rest "*)
    uri="$(arg --uri "$@")"; method="$(arg --method "$@")"; body="$(arg --body "$@")"
    case "${method,,} $uri" in
      get*/operations/*)
        n="$(cat "$MOCK_DIR/op-count" 2>/dev/null || echo 0)"
        if [[ "$n" -gt 0 ]]; then
          echo $((n - 1)) > "$MOCK_DIR/op-count"
          jq -cn '{status:"Failed", error:{code:"ContainerAppOperationError", message:"Field '"'configuration.secrets'"' is invalid: Unable to get value using Managed identity"}}'
        else echo '{"status":"Succeeded"}'; fi ;;
      get*/roleAssignments*) cat "$MOCK_DIR/roles.json" 2>/dev/null || echo '[]' ;;
      put*/roleAssignments/*)
        [[ -f "$MOCK_DIR/deny-roles" ]] && { echo '(AuthorizationFailed) no' >&2; exit 1; }
        if [[ -f "$MOCK_DIR/principal-lag" ]]; then rm "$MOCK_DIR/principal-lag"; echo '(PrincipalNotFound)' >&2; exit 1; fi
        echo "$uri" >> "$MOCK_DIR/granted" ;;
      put*/vaults/*/secrets/*)
        if [[ -f "$MOCK_DIR/secret-error" ]]; then cat "$MOCK_DIR/secret-error" >&2; cat >/dev/null; exit 1; fi
        n="${uri##*/secrets/}"; cat > "$MOCK_DIR/secret-${n%%\?*}.json" ;;
      get*/vaults/*/secrets/*)
        [[ -f "$MOCK_DIR/secret-read-error" ]] && { echo "Connection reset" >&2; exit 1; }
        n="${uri##*/secrets/}"
        [[ -f "$MOCK_DIR/secret-${n%%\?*}.json" ]] || { echo "(SecretNotFound) was not found" >&2; exit 3; }
        echo "${n%%\?*}" ;;
      *Microsoft.App/*)
        cp "${body#@}" "$MOCK_DIR/app-body.json"
        [[ "$*" == *--verbose* ]] && echo "INFO:     'Azure-AsyncOperation': 'https://management.azure.com/operations/op1?t=secret-token'" >&2
        exit 0 ;;
      *) echo "unexpected rest $method $uri" >&2; exit 1 ;;
    esac ;;
  *) echo "unexpected az $*" >&2; exit 1 ;;
esac
MOCK
cat > "$T/bin/kubectl" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "$MOCK_DIR/klog"
[[ "$1" == "-n" ]] && shift 2
case "$1 ${2:-}" in
  "get secret")
    [[ -f "$MOCK_DIR/k-error" ]] && { echo "connection refused" >&2; exit 1; }
    [[ -f "$MOCK_DIR/k-$3.json" ]] || { echo 'Error from server (NotFound): secrets not found' >&2; exit 1; }
    cat "$MOCK_DIR/k-$3.json" ;;
  "get deployments,"*) cat "$MOCK_DIR/workloads.json" ;;
  "get pods") cat "$MOCK_DIR/pods.json" 2>/dev/null || echo '{"items":[]}' ;;
  "get events") cat "$MOCK_DIR/events.json" 2>/dev/null || echo '{"items":[]}' ;;
  "delete secret") rm -f "$MOCK_DIR/k-$3.json" ;;
  "delete deployment") ;;
  "rollout status") [[ ! -f "$MOCK_DIR/rollout-fails" ]] ;;
  "rollout restart") [[ -f "$MOCK_DIR/next.json" ]] && cp "$MOCK_DIR/next.json" "$MOCK_DIR/k-fdai-kv-core.json" ;;
  "apply -f") cat > "$MOCK_DIR/applied.json" ;;
  *) echo "unexpected kubectl $*" >&2; exit 1 ;;
esac
MOCK
chmod +x "$T/bin/az" "$T/bin/kubectl"
export PATH="$T/bin:$PATH" FDAI_AZ_RETRY_ATTEMPTS=1 FDAI_KV_RETRY_DELAY=0 FDAI_KV_REF_RETRY_DELAY=0 FDAI_ACA_POLL_DELAY=0 FDAI_AZ_RETRY_BASE_DELAY=0

# shellcheck source=../lib/az-common.sh
source "$SD/lib/az-common.sh"
# shellcheck source=../lib/key-vault.sh
source "$SD/lib/key-vault.sh"
export SUB_ID=00000000-0000-0000-0000-000000000001 RG=rg-mock
V=kv-fdai-mock
VID="/subscriptions/$SUB_ID/resourceGroups/rg-mock/providers/Microsoft.KeyVault/vaults/$V"

fail() { echo "FAIL: $*" >&2; exit 1; }
eq() { [[ "$1" == "$2" ]] || fail "$3: expected '$2', got '$1'"; }
has() { grep -qF -- "$2" "$1" || fail "$3: '$2' is missing in $(cat "$1")"; }
hasnt() { ! grep -qF -- "$2" "$1" || fail "$3: '$2' must not appear"; }
rc_of() { local rc=0; "$@" >"$T/out" 2>&1 || rc=$?; echo "$rc"; }
reset() { rm -rf "$MOCK_DIR"; mkdir -p "$MOCK_DIR"; : > "$MOCK_DIR/log"; : > "$MOCK_DIR/klog"; unset KEY_VAULT_PURGE_PROTECTION; }
ksecret() { jq -cn --arg k "$2" --arg v "$3" '{data:{($k):($v|@base64)}}' > "$MOCK_DIR/k-$1.json"; }

# 1. Names
for n in kv-fdai-1 acme1-fdai-kv-prd abc; do fdai_kv_name_is_valid "$n" || fail "valid name $n"; done
for n in 1kv kv--x ab kv- kv_x a23456789012345678901234x; do ! fdai_kv_name_is_valid "$n" || fail "invalid name $n"; done

# 2. New vault: purge protection off, 7 days, private access closed; a second run creates nothing.
reset
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral private --tags a=b)" 0 "create"
has "$MOCK_DIR/log" "--retention-days 7" "create"; has "$MOCK_DIR/log" "--public-network-access Disabled" "create"
has "$MOCK_DIR/log" "--enable-rbac-authorization true" "create"; hasnt "$MOCK_DIR/log" "purge" "create"
: > "$MOCK_DIR/log"; fdai_kv_ensure_vault "$V" koreacentral private >/dev/null
hasnt "$MOCK_DIR/log" "keyvault create" "rerun"; hasnt "$MOCK_DIR/log" "keyvault update" "rerun"
eq "$FDAI_KV_URI|$FDAI_KV_PUBLIC_ACCESS|$(fdai_kv_private_dns_zone)" "https://$V.vault.azure.net|disabled|privatelink.vaultcore.azure.net" "vault data"
reset; KEY_VAULT_PURGE_PROTECTION=1 fdai_kv_ensure_vault "$V" koreacentral public >/dev/null
has "$MOCK_DIR/log" "--enable-purge-protection true" "opt-in"

# 3. Reinstall with the same name: the deleted vault of this group is recovered, any other is left alone.
reset
jq -cn --arg id "$VID" '{vaultId:$id, location:"koreacentral"}' > "$MOCK_DIR/deleted.json"
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral private)" 0 "recover"
has "$MOCK_DIR/log" "keyvault recover" "recover"; hasnt "$MOCK_DIR/log" "keyvault create" "recover"
reset
jq -cn --arg id "${VID/rg-mock/rg-other}" '{vaultId:$id, location:"koreacentral"}' > "$MOCK_DIR/deleted.json"
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral private)" 1 "other group"
has "$T/out" "--key-vault-name" "other group"; has "$T/out" "az keyvault purge" "other group"
hasnt "$MOCK_DIR/log" "keyvault purge" "FDAI must not purge"

# 4. Failures say what to do, and an unreadable vault is never treated as absent.
reset; echo "(VaultAlreadyExists) name is already in use. The vault will need to be purged; see soft delete." > "$MOCK_DIR/create-error"
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral private)" 1 "taken"; has "$T/out" "Names are global" "taken"
reset; echo "(RequestDisallowedByPolicy) policy x" > "$MOCK_DIR/create-error"
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral private)" 1 "policy"; has "$T/out" "--key-vault-purge-protection" "policy"
reset; echo "Connection reset" > "$MOCK_DIR/show-error"
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral private)" 1 "unreadable"; hasnt "$MOCK_DIR/log" "keyvault create" "unreadable"
reset; fdai_kv_ensure_vault "$V" koreacentral public >/dev/null; fdai_kv_ensure_vault "$V" koreacentral private >/dev/null
eq "$(jq -r .properties.publicNetworkAccess "$MOCK_DIR/vault.json")" Disabled "public to private"
touch "$MOCK_DIR/policy-locked"
eq "$(rc_of fdai_kv_ensure_vault "$V" koreacentral public)" 1 "policy closed"; has "$T/out" "private-backends" "policy closed"

# 5. A value goes in through standard input only, unchanged, and never into an error message.
reset; fdai_kv_ensure_vault "$V" koreacentral private >/dev/null
SECRET=$'p@ss"word\\with \'quotes\' $HOME'
printf '%s' "$SECRET" | fdai_kv_put_secret pg-password
eq "$(jq -r .properties.value "$MOCK_DIR/secret-pg-password.json")" "$SECRET" "stored value"
hasnt "$MOCK_DIR/log" 'p@ss' "value in arguments"
eq "$(printf '' | rc_of fdai_kv_put_secret pg-password)" 1 "empty value"
printf '{"error":{"code":"BadRequest","message":"%s"}}' leaked-value > "$MOCK_DIR/secret-error"
eq "$(printf leaked-value | rc_of fdai_kv_put_secret pg-password)" 1 "failed write"; hasnt "$T/out" leaked-value "failed write"

# 6. References
refs="$(fdai_kv_ref_json /ids/core fdai-database-url operator-control-token)"
app="$(jq -c '{properties:{configuration:{secrets:.}}}' <<<"$refs")"
fdai_kv_app_uses_refs "$app" fdai-database-url operator-control-token || fail "references"
! fdai_kv_app_uses_refs "$app" fdai-database-url pg-password || fail "missing reference"
! fdai_kv_app_uses_refs '{"properties":{"configuration":{"secrets":[{"name":"fdai-database-url"}]}}}' fdai-database-url || fail "stored value is no reference"
eq "$(jq -c '.[0].value="x" | .+[{name:"n",value:"v"}]' <<<"$refs" | fdai_kv_strip_ref_values)" "$(jq -c '.+[{name:"n",value:"v"}]' <<<"$refs")" "strip"
FDAI_KV_NAME=""; fdai_kv_load_from_refs "$app"; eq "$FDAI_KV_NAME" "$V" "load from app"
spc="$(fdai_kv_spc_json fdai fdai-kv-core cid tid fdai-database-url=FDAI_DATABASE_URL,FDAI_STATE_STORE_DSN operator-control-token=FDAI_OPERATOR_CONTROL_TOKEN)"
FDAI_KV_NAME=""; fdai_kv_load_from_refs "$(jq -c '{items:[.]}' <<<"$spc")"; eq "$FDAI_KV_NAME" "$V" "load from class"
eq "$(rc_of fdai_kv_load_from_refs '{}')" 3 "no reference"
eq "$(jq -c '[.spec.secretObjects[0].data[] | .objectName+"="+.key]' <<<"$spc")" '["fdai-database-url=FDAI_DATABASE_URL","fdai-database-url=FDAI_STATE_STORE_DSN","operator-control-token=FDAI_OPERATOR_CONTROL_TOKEN"]' "class keys"

# 7. Grants: only the missing pairs, scoped to one secret; a denied account gets commands, not an error.
jq -cn --arg s "$VID/secrets/fdai-database-url" '[{p:"P1",s:$s,r:"/x/4633458b-17de-408a-b874-0445c86b69e6"}]' > "$MOCK_DIR/roles.json"
touch "$MOCK_DIR/principal-lag"
fdai_kv_ensure_grants "p1|fdai-database-url" "p1|operator-control-token" "p2|fdai-database-url" >/dev/null
eq "$(wc -l < "$MOCK_DIR/granted")" 2 "missing grants"; hasnt "$MOCK_DIR/granted" "$VID/providers" "vault-wide grant"
touch "$MOCK_DIR/deny-roles"
eq "$(rc_of fdai_kv_ensure_grants "p3|pg-password")" 2 "denied"
fdai_kv_print_grant_commands "p3|pg-password" > "$T/out"; has "$T/out" "--scope \"$VID/secrets/pg-password\"" "commands"

# 8. Container Apps: a late rejection is retried, then reported; the operation address and temp files never stay.
APP=/subscriptions/x/resourceGroups/rg-mock/providers/Microsoft.App/containerApps/ca-core
echo 2 > "$MOCK_DIR/op-count"; eq "$(rc_of fdai_aca_patch_secrets "$APP" "$refs")" 0 "late rejection"
eq "$(jq -c .properties.configuration.secrets "$MOCK_DIR/app-body.json")" "$refs" "patch body"
echo 99 > "$MOCK_DIR/op-count"; eq "$(rc_of fdai_aca_patch_secrets "$APP" "$refs")" 1 "lasting rejection"
has "$T/out" "Key Vault Secrets User" "lasting rejection"; hasnt "$T/out" secret-token "operation address"
eq "$(find "$TMPDIR" -type f | wc -l)" 0 "temp files"

# 9. AKS: workloads read the class; a second attach changes nothing.
for kind in Deployment CronJob; do
  if [[ $kind == CronJob ]]; then w='{"kind":"CronJob","spec":{"jobTemplate":{"spec":{"template":{"spec":{"containers":[{"name":"a","env":[{"name":"K","value":"old"},{"name":"Z","value":"1"}]}]}}}}}}'; p='.spec.jobTemplate.spec.template.spec'
  else w='{"kind":"Deployment","spec":{"template":{"spec":{"containers":[{"name":"a","env":[{"name":"K","value":"old"},{"name":"Z","value":"1"}]}]}}}}'; p='.spec.template.spec'; fi
  once="$(fdai_kv_aks_attach fdai-kv-core K <<<"$w")"
  eq "$(jq -c "$p | [.containers[0].env[].name, .volumes[0].csi.volumeAttributes.secretProviderClass, .containers[0].volumeMounts[0].mountPath]" <<<"$once")" '["Z","K","fdai-kv-core","/mnt/fdai-kv-core"]' "attach $kind"
  eq "$(fdai_kv_aks_attach fdai-kv-core K <<<"$once")" "$once" "attach twice $kind"
done

# 9b. AKS: the Console gets the names of the secrets per identity, never a value.
eval "$(declare -f fdai_kv_aks_classes | sed '1s/.*/kv_classes_real ()/')"
fdai_kv_aks_classes() { [[ ! -f "$MOCK_DIR/classes-error" ]] || return 1; cat "$MOCK_DIR/classes.json"; }
(
  # shellcheck disable=SC2030  # only for this block
  FDAI_KV_NAME=kv-mock SUB_ID=sub-1 RG=rg-mock
  { fdai_kv_spc_json fdai fdai-kv-core CID-core t fdai-database-url=A,B operator-control-token=C
    fdai_kv_spc_json fdai fdai-kv-settings-core CID-core t fdai-settings-secrets= fdai-database-url=A
    fdai_kv_spc_json fdai fdai-kv-console CID-con t fdai-database-url=A
    fdai_kv_spc_json fdai someone-else CID-x t other=A
  } | jq -cs '{items:.}' > "$MOCK_DIR/classes.json"
  names="$(fdai_kv_aks_reads_env fdai)"
  eq "$(sed 's/^FDAI_VAULT_READS_B64=//' <<<"$names" | tr -- '-_' '+/' | base64 -d | jq -c '[.[] | [.c, (.v | split("/") | [.[2], .[4], .[8]] | join(" ")), .s]]')" \
    '[["cid-con","sub-1 rg-mock kv-mock",["fdai-database-url"]],["cid-core","sub-1 rg-mock kv-mock",["fdai-database-url","fdai-settings-secrets","operator-control-token"]]]' "names per identity"
  echo '{}' > "$MOCK_DIR/classes.json"; eq "$(fdai_kv_aks_reads_env fdai)" "FDAI_VAULT_READS_B64=" "no Key Vault clears an older list"
  touch "$MOCK_DIR/classes-error"; eq "$(fdai_kv_aks_reads_env fdai || echo "rc=$?")" "rc=1" "unreadable keeps the older list"
) || exit 1
rm "$MOCK_DIR/classes-error"
eval "$(declare -f kv_classes_real | sed '1s/.*/fdai_kv_aks_classes ()/')"

# 10. AKS values: absent, unreadable, and old values are three different things.
eq "$(rc_of fdai_kv_aks_first_value fdai K fdai-kv-core fdai-db-secret)" 3 "absent"
ksecret fdai-db-secret K native; eq "$(fdai_kv_aks_first_value fdai K fdai-kv-core fdai-db-secret)" native "older installation"
ksecret fdai-kv-core K old; eq "$(fdai_kv_aks_first_value fdai K fdai-kv-core fdai-db-secret)" old "vault first"
touch "$MOCK_DIR/k-error"; eq "$(rc_of fdai_kv_aks_first_value fdai K fdai-kv-core)" 1 "unreadable"
eq "$(rc_of fdai_kv_aks_drop_stale_secret fdai fdai-kv-core K new)" 0 "unreadable keeps"; rm "$MOCK_DIR/k-error"
[[ -f "$MOCK_DIR/k-fdai-kv-core.json" ]] || fail "an unreadable Secret was deleted"
jq -cn '{data:{K:("new"|@base64)}}' > "$MOCK_DIR/next.json"
eq "$(rc_of fdai_kv_aks_converge fdai deployment/core fdai-kv-core K new)" 0 "converge"
eq "$(grep -c 'rollout restart' "$MOCK_DIR/klog")" 1 "one restart"
hasnt "$MOCK_DIR/klog" native "value in arguments"
touch "$MOCK_DIR/rollout-fails"
echo '{"items":[{"message":"failed to mount secrets store objects: Forbidden"}]}' > "$MOCK_DIR/events.json"
eq "$(rc_of fdai_kv_aks_converge fdai deployment/core fdai-kv-core K new)" 1 "mount failure"; has "$T/out" "Forbidden" "mount failure"
# An old mount event must not hide what the containers wait for now.
echo '{"items":[{"metadata":{"name":"core-1"},"status":{"containerStatuses":[{"state":{"waiting":{"reason":"ImagePullBackOff","message":"db:pg16 not found"}}}]}},{"metadata":{"name":"core-2"},"status":{"conditions":[{"type":"PodScheduled","status":"False","reason":"Unschedulable","message":"2 Insufficient cpu"}]}},{"metadata":{"name":"other-1"},"status":{"containerStatuses":[{"state":{"waiting":{"reason":"CrashLoopBackOff"}}}]}}]}' > "$MOCK_DIR/pods.json"
eq "$(rc_of fdai_kv_aks_rollout fdai deployment/core)" 1 "image failure"
has "$T/out" "ImagePullBackOff: db:pg16 not found" "image failure"; hasnt "$T/out" "Forbidden" "old event"; hasnt "$T/out" "CrashLoopBackOff" "other workload"
has "$T/out" "Unschedulable: 2 Insufficient cpu" "no room on the nodes"

# 11. The Secret of an older installation goes away only when nothing reads it.
echo '{"items":[{"spec":{"template":{"spec":{"containers":[{"envFrom":[{"secretRef":{"name":"fdai-db-secret"}}]}]}}}}]}' > "$MOCK_DIR/workloads.json"
fdai_kv_aks_retire_secret fdai fdai-db-secret K new
[[ -f "$MOCK_DIR/k-fdai-db-secret.json" ]] || fail "a Secret in use was deleted"
eq "$(jq -r .stringData.K "$MOCK_DIR/applied.json")" new "Secret in use gets the current value"
echo '{"items":[]}' > "$MOCK_DIR/workloads.json"; fdai_kv_aks_retire_secret fdai fdai-db-secret K new >/dev/null
[[ ! -f "$MOCK_DIR/k-fdai-db-secret.json" ]] || fail "an unused Secret stays"

# 12. Settings secrets: created once, never replaced, writable only through this one secret.
reset; fdai_kv_ensure_vault "$V" koreacentral private >/dev/null
S="$FDAI_KV_SETTINGS_SECRET"
fdai_kv_ensure_settings_secret; eq "$(jq -r .properties.value "$MOCK_DIR/secret-$S.json")" '{}' "empty settings secret"
echo '{"properties":{"value":"saved"}}' > "$MOCK_DIR/secret-$S.json"
fdai_kv_ensure_settings_secret; eq "$(jq -r .properties.value "$MOCK_DIR/secret-$S.json")" saved "saved settings stay"
touch "$MOCK_DIR/secret-read-error"; rm "$MOCK_DIR/secret-$S.json"
eq "$(rc_of fdai_kv_ensure_settings_secret)" 1 "unreadable settings secret"
[[ ! -f "$MOCK_DIR/secret-$S.json" ]] || fail "an unreadable settings secret was replaced"
jq -cn --arg s "$VID/secrets/$S" '[{p:"P1",s:$s,r:"/x/4633458b-17de-408a-b874-0445c86b69e6"}]' > "$MOCK_DIR/roles.json"
eq "$(fdai_kv_missing_grants "p1|$S" "p1|$S|write")" "p1|$S|write" "read access does not allow changes"
fdai_kv_print_grant_commands "p1|$S|write" > "$T/out"
has "$T/out" "--role \"b86a8fe4-44ce-4948-aee5-eccb2c155cd7\" --scope \"$VID/secrets/$S\"" "write command"
app="$(jq -cn --argjson s "$(fdai_kv_ref_json /ids/core "$S")" '{properties:{configuration:{secrets:$s},template:{containers:[{name:"a"}]}}}')"
once="$(fdai_kv_aca_mount_settings <<<"$app")"
eq "$(jq -c '.properties.template | [.volumes[0].secrets[0].secretRef, .containers[0].volumeMounts[0].mountPath, .containers[0].env[0].value]' <<<"$once")" "[\"$S\",\"/mnt/$S\",\"/mnt/$S\"]" "settings mount"
eq "$(fdai_kv_aca_mount_settings <<<"$once")" "$once" "settings mount twice"
other='{"properties":{"configuration":{"secrets":[]},"template":{"containers":[{"name":"a"}]}}}'
eq "$(fdai_kv_aca_mount_settings <<<"$other")" "$other" "an app without the secret stays unchanged"
eq "$(fdai_kv_spc_json fdai fdai-kv-settings-core cid tid "$S=" | jq -c '.spec | [has("secretObjects"), (.parameters.objects | contains("objectName: '"$S"'"))]')" '[false,true]' "file only, no Kubernetes copy"

# 13. The observer key: random, created once, and never replaced, because that would stop every observer.
O="$FDAI_KV_OBSERVER_KEY_SECRET"
rm -f "$MOCK_DIR/secret-read-error"; fdai_kv_ensure_observer_key
first="$(jq -r .properties.value "$MOCK_DIR/secret-$O.json")"
[[ "$first" =~ ^[0-9a-f]{64}$ ]] || fail "the observer key is not 256 random bits"
fdai_kv_ensure_observer_key; eq "$(jq -r .properties.value "$MOCK_DIR/secret-$O.json")" "$first" "a rerun keeps the observer key"
! grep -q "$first" "$MOCK_DIR/log" || fail "the observer key was passed as an argument"
touch "$MOCK_DIR/secret-read-error"; eq "$(rc_of fdai_kv_ensure_observer_key)" 1 "unreadable observer key"
eq "$(jq -r .properties.value "$MOCK_DIR/secret-$O.json")" "$first" "an unreadable observer key is not replaced"

echo "PASS: key vault library"
