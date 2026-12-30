#!/usr/bin/env bash
# Offline tests for lib/plan-check.sh: what Azure would refuse must show before the first resource exists.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
unset FDAI_SKIP_PLAN_CHECK
fail() { echo "FAIL: $*" >&2; exit 1; }
mkdir -p "$T/bin" "$T/home"
export HOME="$T/home" PATH="$T/bin:$PATH" CALLS="$T/calls" FDAI_PLAN_CHECK_WAIT=0
SUB=11111111-1111-1111-1111-111111111111

cat >"$T/bin/az" <<'MOCK_AZ'
#!/usr/bin/env bash
echo "$*" >>"$CALLS"
body() { local a; for a in "$@"; do [[ "$a" != @* ]] || cat "${a#@}"; done; }
case "$*" in
  *"length([?type"*) echo "${M_APPS:-0}" ;;
  *"resource list"*"--name"*) [[ -z "${M_OWNFAIL:-}" ]] || exit 1; [[ -z "${M_OWN:-}" ]] || echo "/subscriptions/x/resourceGroups/$M_OWN/providers/t/n" ;;
  *"resource list"*) [[ -n "${M_TYPES:-}" ]] || exit 3; printf '%s\n' $M_TYPES | tr = '\t' ;;
  *checkPolicyRestrictions*)
    [[ -z "${M_NOPOLICY:-}" ]] || exit 1
    if [[ -n "${M_DENY:-}" ]] && body "$@" | jq -e --arg t "$M_DENY" '.resourceDetails.resourceContent.type | endswith($t)' >/dev/null; then
      echo '{"contentEvaluationResult":{"policyEvaluations":[{"evaluationResult":"NonCompliant","effectDetails":{"policyEffect":"Deny"},"policyInfo":{"policyAssignmentId":"/providers/Microsoft.Authorization/policyAssignments/a1"}}]}}'
    else echo '{"contentEvaluationResult":{"policyEvaluations":[]}}'; fi ;;
  *policyAssignments/a1*) echo '{"properties":{"displayName":"No public storage"}}' ;;
  *capabilities*)
    jq -cn --arg r "${M_PG:-Disabled}" --argjson ha "${M_HA:-[\"ZoneRedundant\"]}" \
      '{value:[{restricted:$r,supportedServerEditions:[{supportedServerSkus:[{name:"Standard_D2ds_v5",supportedHaMode:$ha},{name:"Standard_B1ms"}]}]}]}' ;;
  *Microsoft.Compute/skus*)
    [[ -n "${M_SIZES+x}" ]] || exit 1
    jq -cn --arg s "$M_SIZES" '{value:([{resourceType:"virtualMachines",name:"Standard_D2ds_v5",restrictions:[{type:"Location"},{type:"Zone"}]},{resourceType:"virtualMachines",name:"Standard_D2s_v5",restrictions:(if env.M_ZONED then [{type:"Zone"}] else [{type:"Location"}] end)}] + ($s|split(" ")|map(select(. != "")|{resourceType:"virtualMachines",name:.,restrictions:[]})))}' ;;
  *checkNameAvailability*)
    [[ -z "${M_NONAMES:-}" ]] || exit 1
    if [[ -n "${M_TAKEN:-}" && "$*" == *"/providers/$M_TAKEN/"* ]]; then echo "{\"nameAvailable\":false,\"reason\":\"${M_REASON:-AlreadyExists}\"}"; else echo '{"nameAvailable":true}'; fi ;;
  *"list-deleted"*) [[ -z "${M_DELETED:-}" ]] && echo null || IFS=, read -r g l t <<<"$M_DELETED"
    [[ -z "${M_DELETED:-}" ]] || jq -cn --arg g "$g" --arg l "$l" --arg t "$t" '{vaultId:"/subscriptions/x/resourceGroups/\($g)/providers/Microsoft.KeyVault/vaults/v",location:$l,scheduledPurgeDate:"2027-03-01T00:00:00Z",tags:{"fdai:layer":$t}}' ;;
  *Authorization/locks*) jq -cn --arg l "${M_LOCK:-CanNotDelete}" '{value:[{name:"keep",properties:{level:$l}}]}' ;;
  *"private-dns zone list"*) printf '%s\n' ${M_ZONES:-} ;;
  *"list-usages"*) echo '[{"name":{"value":"PublicIPAddresses"},"currentValue":20,"limit":20},{"name":{"value":"VirtualNetworks"},"currentValue":'"${M_VNETS:-1}"',"limit":50}]' ;;
  *"Microsoft.App/locations"*) echo '{"value":[{"name":{"value":"ManagedEnvironmentCount"},"currentValue":'"${M_ENVS:-1}"',"limit":15}]}' ;;
  *"extension show"*) [[ -z "${M_NOEXT:-}" ]] ;;
  *"vnet show"*|*"group show"*) exit 3 ;;
  *"flexible-server show"*) echo "${M_PGADMIN:-}" ;;
  *"resource show"*Microsoft.App/containerApps/*) [[ -z "${M_HUBFAIL:-}" ]] || exit 1; [[ -n "${M_HUB:-}" ]] || exit 3; echo "$M_HUB" ;;
  *"get-access-token"*) [[ -z "${M_NOTOKEN:-}" ]] && echo secret-token ;;
  *"account show"*) echo 22222222-2222-2222-2222-222222222222 ;;
esac
MOCK_AZ
cat >"$T/bin/curl" <<'MOCK_CURL'
#!/usr/bin/env bash
# The validation answers 202 first, and the result comes from the address in the header.
[[ "$*" != *secret-token* ]] || { echo "curl shows the token" >>"$CALLS"; exit 1; }
case "$*" in
  *"/oauth2/token"*) [[ "${M_TAGS:-}" != none ]] && echo '{"access_token":"pull"}'; exit ;;
  *"/_tags?"*)
    grep -q 'Bearer pull' || exit 22
    jq -cn --arg a "$(printf 'a%.0s' {1..64})" --arg b "$(printf 'b%.0s' {1..64})" --arg c "$(printf 'c%.0s' {1..64})" \
      '{tags:[{name:"latest",digest:"sha256:\($c)"},{name:"aaaaaaaa",digest:"sha256:\($a)"},{name:"bbbbbbbb",digest:"sha256:\($b)"}]}'; exit ;;
  *"/token"*) [[ "${M_IMAGE:-200}" != 401 ]] && echo '{"access_token":"pull"}'; exit 0 ;;
  */manifests/*)
    [[ "${M_IMAGE:-200}" != none ]] || exit 6
    if grep -q 'Bearer pull'; then printf '%s' "${M_IMAGE:-200}"; exit; fi
    while [[ $# -gt 0 ]]; do [[ "$1" != -D ]] || printf 'HTTP/2 401\r\nWWW-Authenticate: Bearer realm="https://reg.example.com/token",service="reg"\r\n' >"$2"; shift; done
    printf 401; exit ;;
  *"/validate?"*|*"/operationResults/"*) ;;
  *) [[ -z "${M_OFFLINE:-}" ]]; exit ;;
esac
grep -q 'Authorization: Bearer secret-token' || exit 1
while [[ $# -gt 0 ]]; do
  case "$1" in -D) head="$2" ;; -o) out="$2" ;; --data) jq -e '.properties.template.resources | length > 0' "${2#@}" >/dev/null || exit 1 ;; esac
  url="$1"; shift
done
if [[ "$url" == *"/validate?"* ]]; then
  [[ "${M_VALIDATE:-}" != drop ]] || exit 7
  printf 'HTTP/2 202\r\nlocation: https://management.azure.com/operationResults/1\r\n' >"$head"; printf 202
elif [[ -z "${M_VALIDATE:-}" ]]; then echo '{"properties":{}}' >"$out"; printf 200
else printf '%s\n' "$M_VALIDATE" >"$out"; printf 400; fi
MOCK_CURL
chmod +x "$T/bin/az" "$T/bin/curl"

# run <mode> <runtime> [NAME=value ...]: one plan check with the variables of the installer.
run() (
  local mode="$1" setting
  set +e
  source "$SD/lib/network-egress.sh"; source "$SD/lib/install-readiness.sh"; source "$SD/lib/key-vault.sh"; source "$SD/lib/plan-check.sh"
  az_tags_json_object() { echo '{"env":"prod"}'; }
  good_release() { :; }
  bad_release() { echo "ERROR: no published release"; return 1; }
  unread_release() { echo "x WARNING: continuing without checked image signatures"; }
  RUNTIME="$2" RG=rg-x REGION=koreacentral NETWORK_MODE=private-backends NETWORK_INTERNAL=0 DATABASE_MODE=managed EPHEMERAL_DB=0
  DEPLOYMENT_MODE=production PRIVATE_DNS_MODE=create PRIVATE_DNS_RG="" EGRESS_MODE=udr RESOLVED_VNET_NAME=vnet-x VNET_CIDR=10.42.0.0/24
  VNET_ACA_PREFIX=10.42.0.0/26 VNET_PE_PREFIX=10.42.0.64/26 VNET_AKS_PREFIX=10.42.0.0/25 VNET_AKS_PE_PREFIX=10.42.0.128/26
  ACR_NAME=crx ACR_SKU=Premium KEY_VAULT_NAME=kv-x STORAGE_ACCOUNT=stx STORAGE_TYPE=NfsAzureFile PG_SERVER=psql-x LAW_NAME=log-x APPI_NAME=appi-x
  ENV_NAME=cae-x UAMI_CONSOLE=id-x PE_ACR_NAME=pe-acr PE_KV_NAME=pe-kv PE_PG_NAME=pe-pg PE_FILE_NAME=pe-file AKS_CLUSTER=aks-x RELEASE=good_release
  shift 2
  for setting in "$@"; do export "${setting?}"; done
  fdai_plan_check "$mode" "$SUB" "$RELEASE" 2>&1
  echo "EXIT=$?"
)
rows() { sed -n 's/^FDAI_PLAN_CHECK_JSON=//p'; }
# want <id> <status> <part of the detail> <exit code> <run arguments>: runs in the background, and settle
# waits for the results.
JOBS=()
want() {
  while (( $(jobs -rp | wc -l) >= 6 )); do sleep 0.05; done
  want_now "$@" & JOBS+=("$!")
}
settle() {
  local job bad=0
  for job in "${JOBS[@]}"; do wait "$job" || bad=1; done
  JOBS=()
  [[ "$bad" -eq 0 ]] || exit 1
}
want_now() {
  local id="$1" status="$2" part="$3" code="$4" out row
  shift 4
  out="$(run "$@")"
  row="$(rows <<<"$out" | jq -c --arg id "$id" 'select(.id == $id)')"
  [[ "$(jq -r .status <<<"$row")" == "$status" && "$(jq -r .detail <<<"$row")" == *"$part"* ]] || fail "$id: want $status '$part', got: $row"
  [[ "$out" == *"EXIT=$code" ]] || fail "$id: want exit $code, got: $(tail -n 2 <<<"$out")"
}

clean="$(run dry-run aca)"
[[ "$clean" == *"EXIT=0" && -z "$(rows <<<"$clean" | jq -c 'select(.status != "pass")')" ]] || fail "a plan without problems has findings: $clean"
[[ "$(rows <<<"$clean" | jq -rs 'map(.id) | sort | join(" ")')" == "azure-limits database locks names plan policy release tools" ]] || fail "missing checks: $clean"
echo "PASS plan without problems"

want policy fail "'No public storage' -> kv-x (vaults)" 1 dry-run aca M_DENY=KeyVault/vaults
want policy fail "-> pe-" 1 install aca M_DENY=privateEndpoints
want policy warn "appi-x (components)" 0 dry-run aca M_DENY=Insights/components
want policy warn "stx (storageAccounts)" 0 dry-run aca M_DENY=storageAccounts DATABASE_MODE=self-hosted
want policy fail "stx (storageAccounts)" 1 dry-run aca M_DENY=storageAccounts DATABASE_MODE=self-hosted STORAGE_TYPE=AzureFile
want policy unverified "cannot be asked" 0 dry-run aca M_NOPOLICY=1
settle; echo "PASS policy"

NESTED='{"error":{"code":"InvalidTemplateDeployment","message":"See inner errors","details":[{"code":"Quota","message":"Quota left 10, requested 24."},{"code":"SkuNotAvailable","message":"Size X is not available."}]}}'
want plan fail "Quota left 10, requested 24. | Size X is not available." 1 dry-run aca "M_VALIDATE=$NESTED"
SAME='{"error":{"code":"X","details":[{"code":"A","message":"Resource '"'a'"' is refused."},{"code":"A","message":"Resource '"'b'"' is refused."}]}}'
want plan fail "Resource 'a' is refused. (+1)" 1 dry-run aca "M_VALIDATE=$SAME"
want plan unverified "did not validate" 0 dry-run aca M_NOTOKEN=1
want plan warn "Quota left 10" 0 install aca "M_VALIDATE=$NESTED"
want plan warn "cannot create all planned resources" 0 dry-run aca 'M_VALIDATE={"code":"AuthorizationFailed","message":"The client does not have authorization."}'
want plan unverified "register resource providers" 0 dry-run aca 'M_VALIDATE={"code":"MissingSubscriptionRegistration","message":"Not registered: Microsoft.App"}'
want plan unverified "did not validate" 0 dry-run aca M_VALIDATE=drop
settle; echo "PASS deployment validation"

want database fail "does not let this subscription" 1 install aca M_PG=Enabled
want database fail "no zone-redundant PostgreSQL" 1 dry-run aca 'M_HA=["SameZone"]'
want database pass "can create" 0 dry-run aca 'M_HA=["SameZone"]' DEPLOYMENT_MODE=development
want locks fail "keep" 1 install aca M_LOCK=ReadOnly
want tools fail "cannot download it" 1 dry-run aca M_NOEXT=1 M_OFFLINE=1
want tools warn "downloads it" 0 dry-run aca M_NOEXT=1
want release fail "cannot be installed: no published release" 1 dry-run aca RELEASE=bad_release
want release warn "without that check" 0 dry-run aca RELEASE=unread_release
want azure-limits fail "PublicIPAddresses 20/20" 1 dry-run aca EGRESS_MODE=nat
want node-size fail "none of the node sizes" 1 dry-run aks M_SIZES=
want node-size pass "Standard_D2s_v4" 0 dry-run aks "M_SIZES=Standard_B2ms Standard_D2s_v4"
want dns-zones fail "lacks these private DNS zones: privatelink.vaultcore.azure.net" 1 dry-run aca PRIVATE_DNS_MODE=existing PRIVATE_DNS_RG=rg-dns \
  "M_ZONES=privatelink.azurecr.io privatelink.postgres.database.azure.com"
# A size with a limit for some zones works, because the cluster uses no zones. A size without limits comes first.
want node-size pass "Standard_D2s_v5" 0 dry-run aks M_SIZES= M_ZONED=1
want node-size pass "Standard_D2s_v5" 0 dry-run aks M_SIZES=Standard_B2ms M_ZONED=1
# Only the limits of resources that the installation creates count.
want azure-limits fail "ManagedEnvironmentCount 15/15" 1 dry-run aca M_ENVS=15
want azure-limits pass "have room" 0 dry-run aks M_ENVS=15 M_SIZES=Standard_B2ms
want azure-limits fail "VirtualNetworks 50/50" 1 dry-run aks M_VNETS=50 M_SIZES=Standard_B2ms
want azure-limits pass "have room" 0 dry-run aca M_VNETS=50 NETWORK_MODE=public EGRESS_MODE=
settle; echo "PASS services"

# Names that must be unique in Azure. The deployment validation accepts all of these.
want names pass "are free" 0 dry-run aca
want names unverified "whether these names are free: crx" 0 dry-run aca M_NONAMES=1
want names fail "kv-x: another installation or another Azure customer" 1 install aca M_TAKEN=Microsoft.KeyVault
want names fail "kv-x: Azure does not allow this name." 1 dry-run aca M_TAKEN=Microsoft.KeyVault M_REASON=AccountNameInvalid
want names fail "stx: the resource group rg-other uses this name." 1 dry-run aca M_TAKEN=Microsoft.Storage M_OWN=rg-other DATABASE_MODE=self-hosted
want names warn "crx: the installation shares this registry of the resource group rg-other." 0 dry-run aca M_TAKEN=Microsoft.ContainerRegistry M_OWN=rg-other
want names pass "are free" 0 dry-run aca M_TAKEN=Microsoft.KeyVault M_OWN=RG-X
want names unverified "free: kv-x" 0 dry-run aca M_TAKEN=Microsoft.KeyVault M_OWNFAIL=1
want names warn "kv-x: the installation recovers this deleted Key Vault." 0 dry-run aca M_TAKEN=Microsoft.KeyVault M_DELETED=RG-X,koreacentral,control-plane
want names fail "of the resource group rg-old in koreacentral keeps this name until 2027-03-01" 1 dry-run aca M_TAKEN=Microsoft.KeyVault M_DELETED=rg-old,koreacentral
settle; echo "PASS names"

several="$(run dry-run aca M_PG=Enabled M_LOCK=ReadOnly M_DENY=KeyVault/vaults | rows | jq -rs '[.[] | select(.status == "fail") | .id] | sort | join(" ")')"
[[ "$several" == "database locks policy" ]] || fail "all problems must show at once, got: $several"
[[ "$(run install aca M_APPS=3)" == "EXIT=0" ]] || fail "a running installation is checked like a new one"
[[ "$(run install aca FDAI_SKIP_PLAN_CHECK=1 M_PG=Enabled)" == "EXIT=0" ]] || fail "the check cannot be skipped"
# A stopped installation: its database and its network exist, so their limits say nothing.
again="$(run install aca M_PG=Enabled EGRESS_MODE=nat "M_TYPES=Microsoft.DBforPostgreSQL/flexibleServers=psql-x Microsoft.Network/publicIPAddresses=PIP-ng-vnet-x" M_LOCK=CanNotDelete)"
[[ "$again" == *"EXIT=0" && "$again" != *'"id":"database"'* && "$again" != *'"id":"azure-limits","status":"fail"'* ]] || fail "a resumed installation stops for resources that exist: $again"
want database fail "does not let this subscription" 1 install aca M_PG=Enabled "M_TYPES=Microsoft.DBforPostgreSQL/flexibleServers=psql-other"
settle; echo "PASS all at once, running and resumed installations"

# The dry run of the installer uses the check, and the installation runs it before the first change.
dry="$(M_PG=Enabled bash "$SD/deploy-console-azure.sh" --subscription "$SUB" --resource-group rg-x --region koreacentral \
  --network-mode private-backends --egress-mode nat --dry-run --build-from-source 2>&1)" && fail "a dry run with a refusal must fail"
[[ "$dry" == *'"id":"database","status":"fail"'* ]] || fail "the dry run does not run the plan check: $(tail -n 5 <<<"$dry")"
line_of() { grep -nF -- "$1" "$SD/deploy-console-azure.sh" | tail -n 1 | cut -d: -f1; }
[[ "$(line_of 'fdai_plan_check install')" -lt "$(line_of 'az group create')" ]] || fail "the check must run before the resource group is created"
echo "PASS installer"

# The Lifecycle Hub installer uses the same check for its own resources.
IMAGE="reg.example.com/fdai-lifecycle-hub@sha256:$(printf 'a%.0s' {1..64})"
# hub <expected exit code> <id> <status> <part of the detail> [NAME=value ...] -- <options>
hub() {
  while (( $(jobs -rp | wc -l) >= 6 )); do sleep 0.05; done
  hub_now "$@" & JOBS+=("$!")
}
hub_now() (
  code="$1" id="$2" status="$3" part="$4" rc=0
  shift 4
  while [[ "$1" != -- ]]; do export "${1?}"; shift; done
  shift
  out="$(bash "$SD/deploy-lifecycle-hub-azure.sh" --subscription "$SUB" --region koreacentral "$@" 2>&1 </dev/null)" || rc=$?
  row="$(rows <<<"$out" | jq -c --arg id "$id" 'select(.id == $id)')"
  [[ "$rc" == "$code" && "$(jq -r .status <<<"$row")" == "$status" && "$(jq -r .detail <<<"$row")" == *"$part"* ]] || \
    fail "hub $id: want $code $status '$part', got: $rc $row $(tail -n 3 <<<"$out")"
)
hub 0 policy pass "all 6 planned" -- --hub-image "$IMAGE" --dry-run
hub 1 policy pass "all 14 planned" -- --hub-image "$IMAGE" --dry-run --network-mode full-private --egress-mode nat
hub 0 database pass "can create" -- --hub-image "$IMAGE" --dry-run --database managed
hub 1 database fail "does not let this subscription" M_PG=Enabled -- --hub-image "$IMAGE" --dry-run --database managed
hub 1 policy fail "-> kv-fdai-hub-krc-" M_DENY=KeyVault/vaults -- --hub-image "$IMAGE" --yes
# The names of the Hub never lead to resources of FDAI. FDAI marks its resources with a tag.
HASH="$(printf '%s' "$SUB" | sha256sum | cut -c1-6)"
VAULT="Microsoft.KeyVault/vaults=kv-fdai-hub-krc-$HASH" PG="Microsoft.DBforPostgreSQL/flexibleServers=psql-fdai-hub-krc-$HASH"
hub 0 owner pass "uses no resource of FDAI" -- --hub-image "$IMAGE" --dry-run
hub 0 owner pass "uses no resource of FDAI" "M_TYPES=$VAULT=ops-bootstrap $PG=" M_PGADMIN=fdaihubadmin -- --hub-image "$IMAGE" --dry-run --database managed
hub 1 owner fail "resources of FDAI: kv-fdai-hub-krc-$HASH. Enter" "M_TYPES=$VAULT=control-plane" -- --hub-image "$IMAGE" --dry-run
hub 1 owner fail "resources of FDAI: kv-fdai-hub-krc-$HASH, psql-fdai-hub-krc-$HASH. Enter" "M_TYPES=$VAULT=control-plane ${PG^^}=control-plane" -- --hub-image "$IMAGE" --yes --database managed
hub 1 owner fail "resources of FDAI: psql-fdai-hub-krc-$HASH. Enter" "M_TYPES=$PG=" M_PGADMIN=fdaiadmin -- --hub-image "$IMAGE" --yes --database managed
hub 1 owner fail "resources of FDAI: ca-fdai-hub-krc-$HASH. Enter" $'M_HUB=/subscriptions/x\ncontrol-plane' -- --hub-image "$IMAGE" --yes
hub 1 owner fail "The resource group rg-shared holds FDAI" "M_TYPES=Microsoft.KeyVault/vaults=kv-other=control-plane" -- --hub-image "$IMAGE" --yes --resource-group rg-shared
hub 0 names warn "recovers this deleted Key Vault" M_TAKEN=Microsoft.KeyVault M_DELETED=rg-ops,koreacentral,ops-bootstrap -- --hub-image "$IMAGE" --dry-run --resource-group rg-ops
hub 1 names fail "It belongs to FDAI, so the Lifecycle Hub does not take it." M_TAKEN=Microsoft.KeyVault M_DELETED=rg-ops,koreacentral,control-plane -- --hub-image "$IMAGE" --yes --resource-group rg-ops
hub 1 image fail "whether a Lifecycle Hub runs already" M_HUBFAIL=1 -- --yes
hub 0 image pass "without a sign-in" -- --hub-image "$IMAGE" --dry-run
hub 1 image fail "has no image" M_IMAGE=404 -- --hub-image "$IMAGE" --dry-run
hub 1 image fail "only after a sign-in" M_IMAGE=401 -- --hub-image "$IMAGE" --yes
hub 0 image unverified "cannot read the image" M_IMAGE=none -- --hub-image "$IMAGE" --dry-run
# Without an image: the newest signed one. The helper of the test refuses the digests in M_REFUSED.
cat >"$T/bin/fdai-hub" <<'MOCK_HUB'
#!/usr/bin/env bash
[[ "$1" != --help ]] || { echo verify-image-signatures; exit; }
[[ "$FDAI_IMAGE_SIGNER_IDENTITY" == */hub-image-publish.yml@refs/heads/main ]] || { echo "wrong signer" >&2; exit 1; }
[[ -z "${M_REFUSED:-}" || ! "$4" =~ sha256:[$M_REFUSED] ]] || { echo "the image has no signature" >&2; exit 1; }
echo '{"status":"verified","signatures":{}}'
MOCK_HUB
chmod +x "$T/bin/fdai-hub"
NEWEST=crfdairh2610release.azurecr.io/fdai-lifecycle-hub@sha256
hub 0 image pass "$NEWEST:aaaa" -- --dry-run
hub 0 image pass "$NEWEST:bbbb" M_REFUSED=a -- --dry-run
hub 1 image fail "has an accepted signature" M_REFUSED=ab -- --yes
hub 1 image fail "cannot read the newest" M_TAGS=none -- --yes
mkdir -p "$T/git"
printf '#!/usr/bin/env bash\ncase "$*" in *--short*) echo abcd1234 ;; *status*) echo " M file" ;; esac\n' >"$T/git/git"; chmod +x "$T/git/git"
hub 1 release fail "cannot be installed: Refusing to build" "PATH=$T/git:$PATH" -- --build-from-source --yes
hub 0 policy pass "all 7 planned" "PATH=$T/git:$PATH" -- --build-from-source --allow-dirty --dry-run
settle
[[ "$(M_HUB="$IMAGE" bash "$SD/deploy-lifecycle-hub-azure.sh" --subscription "$SUB" --region koreacentral --hub-image "$IMAGE" --dry-run 2>&1 | rows)" == "" ]] || fail "a running Hub is checked like a new one"
kept="$(M_HUB="$IMAGE" bash "$SD/deploy-lifecycle-hub-azure.sh" --subscription "$SUB" --region koreacentral --dry-run 2>&1)" || fail "a running Hub: $kept"
[[ "$kept" == *"$IMAGE (the running Hub keeps it"* ]] || fail "a running Hub changes its image: $kept"
built="$(M_HUB="crown.azurecr.io/fdai-lifecycle-hub@sha256:1" bash "$SD/deploy-lifecycle-hub-azure.sh" --subscription "$SUB" --region koreacentral --acr-name crown --yes 2>&1)" && fail "an image built from source needs a choice"
[[ "$built" == *"No container image for the Lifecycle Hub (built)"* ]] || fail "a Hub built from source: $built"
hub_line() { grep -nF -- "$1" "$SD/deploy-lifecycle-hub-azure.sh" | tail -n 1 | cut -d: -f1; }
[[ "$(hub_line 'hub_plan_check install')" -lt "$(hub_line 'az provider register -n')" ]] || fail "the check must run before the first change of the Hub installation"
# The network test creates no container app, so it needs no image. It tests the registry of the image instead.
test_only="$(M_TAGS=none bash "$SD/deploy-lifecycle-hub-azure.sh" --subscription "$SUB" --region koreacentral --network-mode private-backends --egress-mode nat --prepare-network --dry-run 2>&1 | rows | jq -r .id)" || true
[[ -n "$test_only" && "$test_only" != *image* ]] || fail "the network test asks for an image: $test_only"
( source "$SD/lib/hub-image.sh"
  [[ "$(fdai_hub_image_hosts "" | paste -sd' ')" == "crfdairh2610release.azurecr.io crfdairh2610release.koreacentral.data.azurecr.io" ]]
  [[ "$(fdai_hub_image_hosts "$IMAGE")" == reg.example.com && -z "$(fdai_hub_image_hosts library/x)" ]] ) || fail "the addresses of the image"
echo "PASS Lifecycle Hub installer"

! grep -vE '^(keyvault list-deleted|containerapp show|postgres flexible-server show|group show|provider|version|resource|network|extension|account|rest -o json --only-show-errors --method (get|post)|rest --method (get|GET)) ?' "$CALLS" || fail "unexpected command"
! grep -E ' (create|update|delete|set|add|put|patch) ' "$CALLS" || fail "the check changes Azure"
! grep -q "shows the token" "$CALLS" || fail "a command line shows the token"
echo "PASS only reads"
