#!/usr/bin/env bash
# Offline tests for lib/install-readiness.sh: problems that must show before an installation starts.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
mkdir -p "$T/bin" "$T/home/.fdai"
export HOME="$T/home" PATH="$T/bin:$PATH"
SUB=11111111-1111-1111-1111-111111111111 APP=44444444-4444-4444-4444-444444444444
VNET="/subscriptions/$SUB/resourceGroups/rg-x/providers/Microsoft.Network/virtualNetworks/vnet-x"

cat >"$T/bin/az" <<'MOCK_AZ'
#!/usr/bin/env bash
case "$*" in
  *"vnet show"*addressPrefixes*) [[ -n "${M_VNET:-}" ]] || exit 3; echo "$M_VNET" ;;
  *"vnet show"*) [[ -n "${M_VNET:-}" ]] || exit 3 ;;
  *"vnet list"*"{n:name"*) echo "${M_VNETS:-[]}" ;;
  *"vnet list"*) echo "${M_USED:-[]}" ;;
  *"/routeTables?"*) echo "${M_ROUTES:-}" ;;
  *"resource list"*) echo "${M_APPS:-0}" ;;
  *"list-usages"*)
    [[ -z "${M_NOREAD:-}" ]] || exit 1
    jq -cn --argjson used "${M_IPS:-0}" '[{name:{value:"PublicIPAddresses"},currentValue:$used,limit:20},{name:{value:"VirtualNetworks"},currentValue:"3",limit:"1000"}]' ;;
  *"Microsoft.App/locations"*)
    jq -cn --argjson used "${M_ENVS:-0}" '{value:[{name:{value:"ManagedEnvironmentCount"},currentValue:$used,limit:2}]}' ;;
  *"/containerApps?"*) [[ -n "${M_IMAGES:-}" ]] || exit 3; printf '%s\n' $M_IMAGES ;;
  *"/managedEnvironments/"*) [[ -n "${M_INTERNAL:-}" ]] || exit 3; echo "$M_INTERNAL" ;;
  *"account show"*) echo tenant-1 ;;
esac
MOCK_AZ
cat >"$T/bin/curl" <<'MOCK_CURL'
#!/usr/bin/env bash
cat >/dev/null
echo "${M_ENTRA:-}"
MOCK_CURL
# Local routes of the test computer must not change the result.
printf '#!/usr/bin/env bash\n' >"$T/bin/ip"
chmod +x "$T/bin/az" "$T/bin/curl" "$T/bin/ip"

check() {
  bash "$SD/check-network-egress.sh" --subscription "$SUB" --network-mode private-backends --egress-mode nat \
    --resource-group rg-x --region koreacentral --vnet-id "$VNET" "$@" || true
}
want() {
  local id="$1" status="$2" part="$3" row
  shift 3
  row="$(check "$@" | sed -n 's/^FDAI_NETWORK_CHECK_JSON=//p' | jq -c --arg id "$id" 'select(.id == $id)')"
  [[ "$(jq -r .status <<<"$row")" == "$status" && "$(jq -r .detail <<<"$row")" == *"$part"* ]] || fail "$id: want $status '$part', got: $row"
}

want address-range warn "automatically: now 10.42.0.0/24."
M_ROUTES=$'0.0.0.0/0\n10.42.0.0/20\nAzureCloud' want address-range warn "now 172.29.0.0/24."
M_USED='[{"l":["10.42.0.0/16"],"p":[["172.29.0.0/20"]]}]' want address-range warn "now 172.27.0.0/24."
# Every range of the short pool is in use, so the next free /24 of the same blocks is assigned.
POOL='"10.42.0.0/24","172.29.0.0/24","172.27.0.0/24","172.28.0.0/24","10.237.0.0/24","10.238.0.0/24","192.168.240.0/24","172.26.0.0/24"'
M_USED="[{\"l\":[$POOL]}]" want address-range warn "now 10.42.1.0/24."
M_USED="[{\"l\":[$POOL,\"10.42.0.0/16\",\"10.237.1.0/25\"]}]" want address-range warn "now 10.237.2.0/24."
M_USED='[{"l":["10.0.0.0/8","172.16.0.0/12","192.168.0.0/16"]}]' want address-range fail "Enter a free /24"
M_VNETS='[{"n":"vnet-other","l":["10.157.201.0/24"]}]' want address-range warn "VNet vnet-other" --vnet-cidr 10.157.201.0/24
M_VNET=10.1.0.0/24 want address-range fail "already exists with 10.1.0.0/24" --vnet-cidr 10.2.0.0/24
M_VNET=10.1.0.0/24 want address-range pass "already exists with 10.1.0.0/24"
echo "PASS address range"

[[ "$(check)" != *FDAI_NETWORK_COMMAND=* ]] || fail "the commands are printed without a request"
traced="$(FDAI_NETWORK_TRACE=1 check)"
[[ "$traced" == *"FDAI_NETWORK_COMMAND=az network vnet list --subscription $SUB"* ]] || fail "the running commands are not printed"
[[ "$(grep -v '^FDAI_NETWORK_COMMAND=' <<<"$traced")" == "$(check)" ]] || fail "printing the commands changes the result"
echo "PASS running commands"

want azure-limits pass "have room"
M_IPS=20 want azure-limits fail "PublicIPAddresses 20/20"
M_ENVS=2 want azure-limits fail "ManagedEnvironmentCount 2/2"
M_NOREAD=1 want azure-limits unverified "cannot be read"
[[ "$(M_IPS=20 M_APPS=3 check)" != *azure-limits* ]] || fail "an installed environment needs no new limits"
M_APPS=3 want existing-installation warn "already runs FDAI"
[[ "$(check)" != *existing-installation* ]] || fail "a new installation is not an existing one"
echo "PASS Azure limits"

F="$HOME/.fdai/entra-client-secret" OK='{"access_token":"x"}'
REFUSED='{"error":"invalid_client","error_codes":[7000215]}'
want entra-secret warn "pauses at the sign-in stage" --entra-app-id "$APP"
echo good >"$F"
M_ENTRA="$OK" want entra-secret pass "accepted" --entra-app-id "$APP"
M_ENTRA='{"error":"unauthorized_client","error_codes":[700016]}' want entra-secret fail "has no app" --entra-app-id "$APP"
M_ENTRA="$REFUSED" want entra-secret fail "refused the client secret" --entra-app-id "$APP"
M_ENTRA="$REFUSED" M_APPS=2 want entra-secret warn "refused the client secret" --entra-app-id "$APP"
want entra-secret unverified "cannot be reached" --entra-app-id "$APP"
printf 'WARNING: The output includes credentials that you must protect.\nabc\n' >"$F"
M_ENTRA="$OK" want entra-secret fail "saved with other text" --entra-app-id "$APP"
[[ "$(check --entra-app-id "$APP")" != *abc* ]] || fail "the secret must not be printed"
: >"$F"
M_ENTRA="$OK" want entra-secret fail "refused the client secret" --entra-app-id "$APP"
echo "PASS Entra app and secret"

mode() ( source "$SD/lib/install-readiness.sh"; fdai_ready_network_mode "$SUB" rg-x env-x "$@" 2>&1 )
for case in "true 0 public" "false 1 private"; do
  read -r internal want name <<<"$case"
  ! out="$(M_INTERNAL="$internal" mode "$want" "$name")" || fail "network mode $case must be refused"
  [[ "$out" == *"cannot be converted to --network-mode $name"* ]] || fail "network mode $case: $out"
done
M_INTERNAL=true mode 1 private && M_INTERNAL=false mode 0 public && mode 0 public || fail "same or unknown network mode"
echo "PASS network mode of an existing installation"

version() ( source "$SD/lib/install-readiness.sh"; fdai_ready_version "$SUB" rg-x "$1" 2>&1 )
R=acr.azurecr.io
export M_IMAGES="$R/fdai-pgvector:pg16 $R/fdai-core-control-plane:0.6.37 $R/fdai-console-v1:0.6.9"
! out="$(version 0.6.15)" || fail "an older version must be refused"
[[ "$out" == *"already runs FDAI 0.6.37"*"cannot go back to 0.6.15"* ]] || fail "older version: $out"
for v in 0.6.37 0.6.82 0.10.0 1.0.0 latest abc1234; do version "$v" || fail "version $v must be accepted"; done
M_IMAGES="$R/fdai-console-v1@sha256:00" version 0.1.0 && M_IMAGES="" version 0.1.0 || fail "an unknown version is no finding"
grep -Fq 'fdai_ready_version "$DRY_SUB_ID" "$RG" "$IMAGE_TAG" || exit 1' "$SD/deploy-console-azure.sh" || fail "the dry run must check the version"
grep -Fq 'fdai_ready_version "$SUB_ID" "$RG" "$IMAGE_TAG" || exit 1' "$SD/deploy-console-azure.sh" || fail "the installation must check the version"
echo "PASS version of an existing installation"
