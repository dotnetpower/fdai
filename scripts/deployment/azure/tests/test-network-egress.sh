#!/usr/bin/env bash
# Offline tests for lib/network-egress.sh and its use in both deploy scripts. No Azure calls.
set -euo pipefail
SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
HUB="/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub"
UDR=(--egress-mode udr --hub-vnet-id "$HUB" --egress-next-hop-ip 10.72.0.36)

# Option rules, through the real scripts.
con() { bash "$SD/deploy-console-azure.sh" --resource-group rg-fdai-test --region koreacentral --dry-run "$@" 2>&1; }
hub() { bash "$SD/deploy-lifecycle-hub-azure.sh" --resource-group rg-fdai-test --region koreacentral --dry-run "$@" 2>&1; }
for s in con hub; do
  "$s" --network-mode private-backends "${UDR[@]}" >"$T/out" || fail "$s rejects a valid udr plan: $(tail -2 "$T/out")"
  grep -q 'next_hop=10.72.0.36; 0 public IPs' "$T/out" || fail "$s does not show the udr plan"
  "$s" --network-mode full-private --egress-mode nat >"$T/out" || fail "$s rejects a valid nat plan"
  grep -q '1 egress public IP' "$T/out" || fail "$s hides the NAT public IP"
  "$s" --network-mode private-backends >"$T/out" || fail "$s must still plan an existing installation without egress"
  grep -q 'not configured' "$T/out" || fail "$s hides the missing outbound path"
  "$s" "${UDR[@]}" >/dev/null && fail "$s accepts egress in public mode"
  "$s" --network-mode private-backends --egress-mode udr >/dev/null && fail "$s accepts udr without a hub"
  "$s" --network-mode private-backends --egress-mode udr --hub-vnet-id "$HUB" --egress-next-hop-ip 20.1.2.3 >/dev/null && fail "$s accepts a public next hop"
  "$s" --network-mode private-backends --egress-mode udr --hub-vnet-id vnet-hub --egress-next-hop-ip 10.1.2.3 >/dev/null && fail "$s accepts a bare VNet name"
  "$s" --network-mode private-backends "${UDR[@]}" --hub-peering-name hub_to_fdai --fdai-peering-name fdai_to_hub >/dev/null || fail "$s rejects peering names"
  "$s" --network-mode private-backends "${UDR[@]}" --hub-peering-name '_bad;name' >/dev/null && fail "$s accepts a malformed peering name"
  "$s" --network-mode private-backends --egress-mode nat --fdai-peering-name fdai_to_hub >/dev/null && fail "$s accepts a peering name without a hub"
  "$s" --network-mode private-backends "${UDR[@]}" --allowed-cidrs 203.0.113.0/24 --console-allowed-cidrs 203.0.113.0/24 >/dev/null && fail "$s accepts public CIDRs with internal ingress"
done
echo "PASS option rules"

# Library behavior with a mocked Azure CLI.
# shellcheck source=../lib/network-egress.sh
source "$SD/lib/network-egress.sh"
az() { echo "az $*" >>"$T/az.log"; case "$*" in *"public-ip list"*) printf '%s' "${PIPS:-}"; return "${PIP_RC:-0}" ;; esac; return 0; }
status_of() { jq -r --arg id "$1" 'select(.id == $id) | .status'; }

fdai_net_overlap 10.72.0.0/16 10.72.0.0/24 || fail "overlap missed"
fdai_net_overlap 10.73.0.0/24 10.72.0.0/24 && fail "false overlap"
# Azure refuses subnets in the reserved ranges, so neither a pool nor an option may use them.
[[ "$(fdai_net_reserved 172.30.0.0/24)" == 172.30.0.0/16 && "$(fdai_net_reserved 172.31.4.0/25)" == 172.31.0.0/16 ]] || fail "reserved range missed"
fdai_net_reserved 172.29.0.0/24 >/dev/null && fail "172.29.0.0/24 is not reserved"
pools="$(grep -h -A12 '^VNET_POOL_DEFAULT=' "$SD/lib/network-egress.sh" "$SD/select-vnet-cidr.sh" | grep -oE '[0-9.]+/24')"
(( $(wc -l <<<"$pools") >= 15 )) || fail "VNet pools not found"
while IFS= read -r c; do if fdai_net_reserved "$c" >/dev/null; then fail "pool range ${c} is reserved by Azure"; fi; done <<<"$pools"
for s in con hub; do
  "$s" --network-mode private-backends "${UDR[@]}" --vnet-cidr 172.30.0.0/24 >"$T/out" && fail "$s accepts a reserved range"
  grep -q "overlaps '172.30.0.0/16'" "$T/out" || fail "$s does not explain the reserved range: $(tail -2 "$T/out")"
  "$s" --network-mode private-backends "${UDR[@]}" --vnet-cidr 172.28.0.0/24 >"$T/out" || fail "$s rejects 172.28.0.0/24"
done
NETWORK_MODE=private-backends NETWORK_INTERNAL=1 EGRESS_MODE=nat
fdai_net_gate 0 false 172.30.0.0/24 >"$T/out" 2>/dev/null && fail "a new installation in a reserved range must stop"
grep -q '"id":"reserved-range","status":"fail"' "$T/out" || fail "the reserved range check is missing"
fdai_net_gate 1 true 172.30.0.0/24 >/dev/null 2>&1 || fail "a running environment must keep its range"
echo "PASS reserved ranges"

fdai_net_is_private_ip 172.32.0.1 && fail "172.32.0.1 is public"

NETWORK_MODE=private-backends NETWORK_INTERNAL=1 EGRESS_MODE=""
fdai_net_gate 0 false 2>/dev/null && fail "a new private installation without egress must stop"
fdai_net_gate 1 false 2>/dev/null || fail "an existing external installation must keep working"
[[ "$NETWORK_INTERNAL" == 0 ]] || fail "an existing external installation must stay external"
NETWORK_INTERNAL=1 EGRESS_MODE=nat
fdai_net_gate 1 false 2>/dev/null && fail "an external environment cannot switch to private egress in place"
fdai_net_gate 0 false >/dev/null || fail "nat gate failed"
echo "PASS deployment gate"

PIPS="" EGRESS_MODE=udr; fdai_net_assert_public_ips rg-a rg-b >/dev/null || fail "0 IPs with udr must pass"
PIPS="/ip/1" ; fdai_net_assert_public_ips rg-a 2>/dev/null && fail "1 IP with udr must fail"
EGRESS_MODE=nat; fdai_net_assert_public_ips rg-a >/dev/null || fail "1 IP with nat must pass"
fdai_net_assert_public_ips rg-a rg-b 2>/dev/null && fail "2 IPs with nat must fail"
PIPS="" ; fdai_net_assert_public_ips rg-a "" 2>/dev/null && fail "an unknown managed group must not pass"
PIP_RC=1; fdai_net_assert_public_ips rg-a 2>/dev/null && fail "an unreadable group must not pass"
PIP_RC=0
echo "PASS public IP check"

lb='{"name":"lb","id":"/lb","sku":{"name":"Standard"},"frontendIPConfigurations":[{"id":"/F","privateIPAddress":"10.72.0.36"}],"loadBalancingRules":[{"protocol":"All","frontendPort":0,"backendPort":0,"frontendIPConfiguration":{"id":"/f"}}],"backendAddressPools":[]}'
EGRESS_NEXT_HOP_IP=10.72.0.36
[[ "$(fdai_net_lb_checks "$lb" | status_of next-hop)" == pass ]] || fail "HA-ports load balancer rejected"
[[ "$(fdai_net_lb_checks "${lb//\"All\"/\"Tcp\"}" | status_of next-hop)" == fail ]] || fail "single-port rule accepted"
[[ "$(fdai_net_lb_checks "$lb" | status_of appliance-health)" == unverified ]] || fail "missing health data must be unverified"
echo "PASS load balancer checks"

good=$'FDAI_PROBE|1|a.example|0|200|1.2.3.4\nFDAI_PROBE|0|b.example|28|000|\nFDAI_PROBE_DONE'
fdai_net_probe_verdict <<<"$good" >"$T/v" || fail "an optional channel must not fail the probe"
[[ "$(sed 's/^FDAI_NETWORK_CHECK_JSON=//' "$T/v" | status_of channel:b.example)" == warn ]] || fail "optional failure must warn"
for rc in 6 28 60; do
  fdai_net_probe_verdict <<<"FDAI_PROBE|1|a.example|${rc}|000|"$'\nFDAI_PROBE_DONE' >/dev/null && fail "curl exit ${rc} must fail"
done
# curl ends with 28 in both cases. A finished lookup, or no lookup time at all, is not a DNS problem.
for case in "0.000000|DNS lookup timed out" "0.006568|TCP 443 is blocked" "|TCP 443 is blocked"; do
  fdai_net_probe_verdict <<<"FDAI_PROBE|1|a.example|28|000||${case%%|*}"$'\nFDAI_PROBE_DONE' >"$T/v" && fail "a timeout must fail"
  grep -q "a.example: ${case#*|}" "$T/v" || fail "lookup time '${case%%|*}' must read '${case#*|}': $(cat "$T/v")"
done
fdai_net_probe_verdict <<<"FDAI_PROBE|1|a.example|0|200|1.2.3.4" >/dev/null && fail "an unfinished probe must not pass"
fdai_net_probe_verdict <<<"" >/dev/null && fail "an empty probe must not pass"
echo "PASS probe verdicts"

# The probe is a script that bash runs in the spoke, so a host name must stay one word of data.
probe="$(fdai_net_probe_script container-apps 'https://hub.example.com;echo${IFS}INJECTED')"
ran="$(sed -n '/^p /p' <<<"$probe" | { echo 'p() { echo "host=$2"; }'; cat; echo wait; } | bash)"
grep -qx 'host=hub.example.com;echo${IFS}INJECTED' <<<"$ran" || fail "the probe changed the host name: ${ran}"
grep -qx INJECTED <<<"$ran" && fail "the probe ran a command from the release hub address"
echo "PASS probe host names"

# A new route can need more than a minute, so the probe keeps trying. A blocked address still ends.
mkdir -p "$T/bin"
cat >"$T/bin/curl" <<'MOCK'
#!/usr/bin/env bash
host="${*: -1}"; host="${host#https://}"; host="${host%/}"; count="$PROBE_STATE/$host"
echo x >>"$count"
if [[ "$host" == blocked.example ]] || (( $(wc -l <"$count") < 4 )); then printf '000||0.004'; exit 28; fi
printf '200|1.2.3.4|0.004'
MOCK
printf '#!/usr/bin/env bash\nexec /bin/sleep 0.1\n' >"$T/bin/sleep"
chmod +x "$T/bin/curl" "$T/bin/sleep"
probe() { # probe SECONDS CHANNEL...
  local secs="$1" state; shift; state="$(mktemp -d -p "$T")"
  ( CHANNELS=("$@"); FDAI_PROBE_RETRY_SECS="$secs"
    fdai_net_channels() { printf '%s\n' "${CHANNELS[@]}"; }
    fdai_net_probe_script ) >"$T/probe.sh"
  PROBE_STATE="$state" PATH="$T/bin:$PATH" bash "$T/probe.sh"
}
probe 20 '1|late.example' >"$T/p"
grep -qx 'FDAI_PROBE|1|late.example|0|200|1.2.3.4|0.004' "$T/p" || fail "an address that answers later must pass: $(cat "$T/p")"
probe 3 '1|blocked.example' '0|late.example' >"$T/p"
grep -q '^FDAI_PROBE|1|blocked.example|28|' "$T/p" || fail "a blocked address must fail: $(cat "$T/p")"
[[ "$(tail -1 "$T/p")" == FDAI_PROBE_DONE ]] || fail "the probe must end after its limit"
grep -q -- '-w "%{http_code}|%{remote_ip}|%{time_namelookup}"' "$T/probe.sh" || fail "the probe must report the lookup time"
echo "PASS probe waits for a new route"

# A helper used before its definition fails only at run time, so compare line numbers.
for pair in "deploy-console-azure.sh ensure_subnet_nsg_id" "deploy-lifecycle-hub-azure.sh ensure_hub_subnet_nsg_id"; do
  read -r script helper <<<"$pair"
  body="$(cat "$(dirname "${BASH_SOURCE[0]}")/../${script}")"
  defined="$(grep -n "^${helper}()" <<<"$body" | head -1 | cut -d: -f1)"
  prepared="$(grep -n "_net_nsg=\"\$(${helper} " <<<"$body" | head -1 | cut -d: -f1)"
  [[ -n "$defined" && -n "$prepared" ]] || fail "${script}: ${helper} definition or network call not found"
  (( defined < prepared )) || fail "${script}: ${helper} is called on line ${prepared} before line ${defined}"
  grep -q "_net_nsg=.*|| true" <<<"$body" && fail "${script}: a security group failure is ignored"
done
echo "PASS security group before network"

# Peering with a mocked hub: both sides are handed off when the account may not join the hub VNet.
SPOKE="/subscriptions/00000000-0000-0000-0000-000000000002/resourceGroups/rg-spoke/providers/Microsoft.Network/virtualNetworks/vnet-spoke"
NET_HUB_VNET_ID="$HUB" NET_HUB_SUB=00000000-0000-0000-0000-000000000001 NET_HUB_RG=rg-hub NET_HUB_VNET=vnet-hub
fdai_net_gateway_state() { echo ready; }
fdai_net_hub_json() { printf '%s' "$HUB_JSON"; }
az() {
  case "$*" in
    *"vnet show"*) echo "$SPOKE" ;;
    *"peering list"*) echo '[]' ;;
    *"providers/Microsoft.Authorization/permissions"*) echo "$PERMS" ;;
    *"peering create --subscription"*) echo "(AuthorizationFailed) hub" >&2; return 1 ;;
    *"peering create"*) echo "$SPOKE_ERR" >&2; return 1 ;;
  esac
}
HUB_JSON='{"virtualNetworkPeerings":[]}' PERMS='{"value":[]}' SPOKE_ERR=""
fdai_net_ensure_peering rg-spoke vnet-spoke 2>"$T/out" && fail "a denied peering passes"
[[ "$(grep -c '^az network vnet peering create' "$T/out")" == 2 ]] || fail "both peering sides must be handed off: $(cat "$T/out")"
grep -q -- "-g \"rg-spoke\" --vnet-name \"vnet-spoke\" -n \"peer-hub\" --remote-vnet \"$HUB\".*--use-remote-gateways true" "$T/out" || fail "wrong FDAI side command"
( NET_HUB_PEERING_NAME=hub_to_fdai NET_FDAI_PEERING_NAME=fdai_to_hub; fdai_net_ensure_peering rg-spoke vnet-spoke ) 2>"$T/out" && fail "a denied peering passes"
grep -q -- '--vnet-name "vnet-hub" -n "hub_to_fdai" ' "$T/out" && grep -q -- '--vnet-name "vnet-spoke" -n "fdai_to_hub" ' "$T/out" || fail "the handoff ignores the peering names: $(cat "$T/out")"
PERMS='{"value":[{"actions":["Microsoft.Network/virtualNetworks/peer/action"],"notActions":[]}]}'
fdai_net_ensure_peering rg-spoke vnet-spoke 2>"$T/out" && fail "a denied peering passes"
[[ "$(grep -c '^az network vnet peering create' "$T/out")" == 1 ]] || fail "only the hub side is missing"
HUB_JSON="$(jq -cn --arg id "$SPOKE" '{virtualNetworkPeerings:[{name:"p",remoteVirtualNetwork:{id:$id}}]}')"
SPOKE_ERR="(LinkedAuthorizationFailed) no peer/action"
fdai_net_ensure_peering rg-spoke vnet-spoke 2>"$T/out" && fail "a denied FDAI side passes"
grep -q '^az network vnet peering create .*rg-spoke' "$T/out" || fail "a denied FDAI side needs a handoff"
grep -q 'LinkedAuthorizationFailed' "$T/out" || fail "the Azure error is hidden"
SPOKE_ERR="(RemotePeeringIsDisconnected) other"
fdai_net_ensure_peering rg-spoke vnet-spoke 2>"$T/out" && fail "a failed FDAI side passes"
grep -q FDAI_PRIVILEGED_HANDOFF_BEGIN "$T/out" && fail "only a denied call is a handoff"
echo "PASS peering handoff"

# A finished peering needs no permission, so the check must not ask for the command again.
EGRESS_MODE=nat PERMS='{"value":[]}'
peered() { jq -cn --arg id "$SPOKE" --arg s "$1" '{addressSpace:{addressPrefixes:["10.0.0.0/24"]},virtualNetworkPeerings:[{remoteVirtualNetwork:{id:$id},peeringState:$s}]}'; }
HUB_JSON="$(peered Connected)"
[[ "$(fdai_net_static_checks "" "$SPOKE" | status_of hub-peering-permission)" == pass ]] || fail "a connected hub still warns"
[[ "$(fdai_net_static_checks "" "" | status_of hub-peering-permission)" == warn ]] || fail "an unknown VNet must warn"
HUB_JSON="$(peered Disconnected)"
[[ "$(fdai_net_static_checks "" "$SPOKE" | status_of hub-peering-permission)" == warn ]] || fail "a broken peering must warn"
HUB_JSON="$(jq -c '.virtualNetworkPeerings[0].remoteAddressSpace.addressPrefixes=["10.20.0.0/24"]' <<<"$(peered Connected)")"
[[ "$(fdai_net_static_checks 10.20.0.0/24 "$SPOKE" | status_of address-overlap)" == pass ]] || fail "the VNet overlaps itself"
[[ "$(fdai_net_static_checks 10.20.0.0/24 "${SPOKE}-other" | status_of address-overlap)" == fail ]] || fail "another VNet with the same range must fail"
echo "PASS connected hub"

# The operator can name both peerings. A name must never replace the peering of another VNet, and a
# peering that exists keeps its name.
peerings() { jq -cn --arg n "$1" --arg id "$2" '[{name:$n,remoteVirtualNetwork:{id:$id},peeringState:"Connected"}]'; }
other="${SPOKE%/*}/vnet-other"
[[ "$(fdai_net_peering_name_state "$(peerings Hub_to_Fdai "$other")" hub_to_fdai "$SPOKE")" == taken ]] || fail "a name in use must be found in any case"
[[ "$(fdai_net_peering_name_state "$(peerings Hub_to_Fdai "$SPOKE")" hub_to_fdai "${SPOKE^^}")" == same ]] || fail "the same peering must match"
[[ "$(fdai_net_peering_name_state "$(peerings peer-old "$SPOKE")" hub_to_fdai "$SPOKE")" == other:peer-old ]] || fail "an existing peering must be named"
[[ "$(fdai_net_peering_name_state '[]' hub_to_fdai "")" == free ]] || fail "an unused name must be free"
names() { # names HUB_PEERINGS SPOKE_PEERINGS_OR_ERROR
  HUB_JSON="$(jq -cn --argjson p "$1" '{addressSpace:{addressPrefixes:["10.0.0.0/24"]},virtualNetworkPeerings:$p}')" SPOKE_PEERINGS="$2"
  ( NET_HUB_PEERING_NAME=hub_to_fdai NET_FDAI_PEERING_NAME=fdai_to_hub
    az() { case "$*" in *"peering list"*) echo "$SPOKE_PEERINGS"; [[ "$SPOKE_PEERINGS" == "["* ]] ;; *"vnet show"*) echo "$SPOKE" ;; *"peering create"*) echo "$*" >>"$T/created" ;; *"peering delete"*) echo "DELETE $*" >>"$T/created" ;; *"peering show"*) echo Connected ;; esac; }
    fdai_net_static_checks "" "$SPOKE" >"$T/v"; : >"$T/created"; fdai_net_ensure_peering rg-spoke vnet-spoke >"$T/out" 2>&1 )
}
expect() { [[ "$(status_of "$1" <"$T/v")" == "$2" ]] || fail "$1 must be $2: $(cat "$T/v")"; }
names '[]' '[]' || fail "free names must work: $(cat "$T/out")"
expect hub-peering-name pass; expect fdai-peering-name pass
grep -q -- '-n hub_to_fdai ' "$T/created" && grep -q -- '-n fdai_to_hub ' "$T/created" || fail "the names are not used: $(cat "$T/created")"
names "$(peerings hub_to_fdai "$other")" '[]' && fail "a name of another peering must stop"
expect hub-peering-name fail; [[ ! -s "$T/created" ]] || fail "nothing may be created: $(cat "$T/created")"
names '[]' "$(peerings fdai_to_hub "$other")" && fail "a name of another FDAI peering must stop"
expect fdai-peering-name fail; [[ ! -s "$T/created" ]] || fail "nothing may be created: $(cat "$T/created")"
names "$(peerings peer-old "$SPOKE")" "$(peerings peer-hub "$HUB")" || fail "existing peerings must be kept: $(cat "$T/out")"
expect hub-peering-name warn; expect fdai-peering-name warn; [[ ! -s "$T/created" ]] || fail "an existing peering is created again"
# Somebody deleted one side or created the peering again under another name, then runs the Hub again.
gone() { peerings "$@" | jq -c '.[0].peeringState="Disconnected"'; }
plain() { ( unset NET_HUB_PEERING_NAME NET_FDAI_PEERING_NAME; NET_HUB_PEERING_NAME="" NET_FDAI_PEERING_NAME=""
  az() { case "$*" in *"peering list"*) echo "$SPOKE_PEERINGS" ;; *"vnet show"*) echo "$SPOKE" ;; *"peering create"*) echo "$*" >>"$T/created" ;; *"peering delete"*) echo "DELETE $*" >>"$T/created" ;; *"peering show"*"-n $SHOWN "*) echo Connected ;; esac; }
  sleep() { :; }; : >"$T/created"; fdai_net_ensure_peering rg-spoke vnet-spoke >"$T/out" 2>&1 ); }
hub_with() { HUB_JSON="$(jq -cn --argjson p "$1" '{addressSpace:{addressPrefixes:["10.0.0.0/24"]},virtualNetworkPeerings:$p}')"; }
hub_with "$(peerings hub-renamed "$SPOKE")"; SPOKE_PEERINGS="$(peerings fdai-renamed "$HUB")" SHOWN=fdai-renamed
plain || fail "a renamed peering must be used: $(cat "$T/out")"
[[ ! -s "$T/created" ]] || fail "a renamed peering is changed: $(cat "$T/created")"
hub_with '[]'; SPOKE_PEERINGS="$(gone fdai-renamed "$HUB")"
plain || fail "a deleted hub side must be created again: $(cat "$T/out")"
[[ "$(grep -c . "$T/created")" == 3 && "$(head -1 "$T/created")" == "DELETE "*"-g rg-spoke "*"-n fdai-renamed "* && "$(tail -1 "$T/created")" == *"-g rg-spoke "*"-n fdai-renamed "* ]] || fail "wrong repair: $(cat "$T/created")"
hub_with "$(gone hub-renamed "$SPOKE")"; SPOKE_PEERINGS='[]'
plain && fail "a hub side without its FDAI side cannot connect"
[[ ! -s "$T/created" ]] || fail "the hub must not be changed: $(cat "$T/created")"
grep -q 'peering delete --subscription .*--vnet-name "vnet-hub" -n "hub-renamed"' "$T/out" || fail "the command for the hub is missing: $(cat "$T/out")"
open="$(peerings hub-renamed "$SPOKE" | jq -c '.[0] += {allowVirtualNetworkAccess:true,allowForwardedTraffic:true}')"
closed="$(peerings fdai-renamed "$HUB" | jq -c '.[0] += {allowVirtualNetworkAccess:true,allowForwardedTraffic:false}')"
names "$open" "$closed" || fail "settings are a warning only"
expect peering-settings warn; grep -q 'The peering fdai-renamed does not' "$T/v" || fail "wrong peering named: $(cat "$T/v")"
names "$open" "$(peerings fdai-renamed "$HUB")" && [[ -z "$(status_of peering-settings <"$T/v")" ]] || fail "correct settings must not warn"
names '[]' '(ResourceNotFound) no VNet' || true; expect fdai-peering-name pass
names '[]' '(AuthorizationFailed) denied' || true; expect fdai-peering-name unverified
echo "PASS peering names"

# Without rights on the hub, the zone link command must reach the operator, also on a later run.
SUB_ID=sub-spoke LINKS=""
az() { case "$*" in *"link vnet list"*) printf '%s\n' "$LINKS" ;; *"link vnet create"*) return 1 ;; esac; }
fdai_net_link_zone_to_hub rg-spoke zone.example 2>"$T/out" || fail "a denied link must not stop the deployment"
want="$(fdai_net_hub_link_command rg-spoke zone.example)"
[[ "$want" == *"-z \"zone.example\""*"--virtual-network \"$HUB\""* ]] || fail "wrong link command: $want"
grep -Fq "$want" "$T/out" || fail "the link command is not printed"
LINKS="$HUB"
[[ -z "$(fdai_net_hub_link_command rg-spoke zone.example)" ]] || fail "a linked zone needs no command"
LINKS="" && [[ -z "$(PRIVATE_DNS_MODE=existing; fdai_net_hub_link_command rg-spoke zone.example)" ]] || fail "a central zone needs no command"
echo "PASS hub DNS link"
