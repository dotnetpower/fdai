#!/usr/bin/env bash
# Offline tests for lib/network-egress.sh and its use in both deploy scripts. No Azure calls.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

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
az() { echo "az $*" >>"$T/az.log"; case "$*" in *"public-ip list"*) printf '%s' "${PIPS:-}"; case "$*" in *"-g ${PIP_DENIED:-none} "*) echo "ERROR: (AuthorizationFailed) no read"; return 1 ;; esac; return "${PIP_RC:-0}" ;; esac; return 0; }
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
PIPS=$'/ip/1\ttrue' ; fdai_net_assert_public_ips rg-a >/dev/null 2>&1 && fail "1 IP with udr must fail"
PIPS=$'/ip/own\tNone'; [[ "$(fdai_net_assert_public_ips rg-a)" == *"Public IP own: It is in the resource group"* ]] || fail "an address of somebody else is only reported"
fdai_net_assert_public_ips rg-a rg-managed >/dev/null 2>&1 && fail "every address of the managed group counts"
PIPS=$'/ip/1\ttrue'
EGRESS_MODE=nat; fdai_net_assert_public_ips rg-a >/dev/null || fail "1 IP with nat must pass"
fdai_net_assert_public_ips rg-a rg-b 2>/dev/null && fail "2 IPs with nat must fail"
PIPS="" ; fdai_net_assert_public_ips rg-a "" 2>/dev/null && fail "an unknown managed group must not pass"
PIP_RC=1; fdai_net_assert_public_ips rg-a 2>/dev/null && fail "an unreadable group must not pass"
PIP_RC=0
# An installer with rights on its own group only: the group of Azure is reported as not checked, never as passed.
PIPS="" PIP_DENIED=rg-managed EGRESS_MODE=udr
out="$(fdai_net_assert_public_ips rg-a rg-managed 2>&1)" || fail "an installer without rights on the managed group must finish: $out"
[[ "$out" == *"rg-managed: Not checked"*"public-ip list -g rg-managed"* && "$out" == *"in: rg-a" ]] || fail "it must say what was not checked: $out"
fdai_net_assert_public_ips rg-managed 2>/dev/null && fail "the own group must stay readable"
PIP_DENIED=none
# The address of the NAT gateway counts as the own one, also with the broken tag of earlier installations.
PIPS=$'/ip/pip-ng-vnet\tNone' EGRESS_MODE=nat; out="$(fdai_net_assert_public_ips rg-a 2>&1)" || fail "the NAT address must pass"
[[ "$out" != *"did not create it"* ]] || fail "the NAT address is no foreign address: $out"
PIPS=$'/ip/pip-ng-vnet\ttrue\n/ip/other\ttrue'; fdai_net_assert_public_ips rg-a >/dev/null 2>&1 && fail "only the NAT address is allowed"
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
# TCP opened and TLS stalled: curl reports tcp_secs = 0 here, so only the extra TCP test shows it. A
# port rule is not the cause then. "timeout" and "failed" of that test stay a blocked port.
for case in "0.01|0|0|9|12|The TCP connection opens, but no TLS answer" "0.01|0|0|9|timeout|TCP 443 is blocked" \
  "0.01|0|0|9|failed|TCP 443 is blocked" "0.01|0.02|0.05|9||TLS works, but no HTTPS answer" "0.000000|0|0|9|timeout|DNS lookup timed out"; do
  fdai_net_probe_verdict <<<"FDAI_PROBE|1|a.example|28|000||${case%|*}|1.2.3.4|Connection timed out"$'\nFDAI_PROBE_DONE' >"$T/v" && fail "a timeout must fail"
  grep -q "a.example: ${case##*|}" "$T/v" || fail "'${case%|*}' must read '${case##*|}': $(cat "$T/v")"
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
host="${*: -1}"
# The TCP test uses plain HTTP to port 443: one address never opens, the other opens and stays silent.
case "$host" in http://blocked.example:443/) printf 0.000000; exit 28 ;; http://silent.example:443/) printf 0.012345; exit 28 ;; esac
host="${host#https://}"; host="${host%/}"
# The image does not know these two authorities. One is public, the other belongs to a firewall.
if [[ "$host" == @(public|inspected).example ]]; then case "$1" in
  -skv) [[ "$host" == public.example ]] && echo "*  issuer: C=US; O=Let's Encrypt; CN=YE1" >&2 || echo "*  issuer: O=Example Corp; CN=DigiCert Proxy" >&2; exit 0 ;;
  -k) printf '302|1.2.3.4|0.004|0.010|0.030|'; exit 0 ;;
  *) printf '000||0.004|0.010|0|unable to get local issuer certificate'; exit 60 ;;
esac; fi
count="$PROBE_STATE/$host"
echo x >>"$count"
if [[ "$host" == @(blocked|silent).example ]] || (( $(wc -l <"$count") < 4 )); then printf '000||0.004|0|0|timed out | after 8001 ms'; exit 28; fi
printf '200|1.2.3.4|0.004|0.010|0.030|'
MOCK
printf '#!/usr/bin/env bash\necho "1.2.3.9 STREAM blocked.example"\necho "1.2.3.9 DGRAM"\n' >"$T/bin/getent"
printf '#!/usr/bin/env bash\nexec /bin/sleep 0.1\n' >"$T/bin/sleep"
chmod +x "$T"/bin/*
probe() { # probe SECONDS CHANNEL...
  local secs="$1" state; shift; state="$(mktemp -d -p "$T")"
  ( CHANNELS=("$@"); FDAI_PROBE_RETRY_SECS="$secs"
    fdai_net_channels() { printf '%s\n' "${CHANNELS[@]}"; }
    fdai_net_probe_script ) >"$T/probe.sh"
  PROBE_STATE="$state" PATH="$T/bin:$PATH" bash "$T/probe.sh"
}
probe 20 '1|late.example' >"$T/p"
grep -qx 'FDAI_PROBE|1|late.example|0|200|1.2.3.4|0.004|0.010|0.030|4|||' "$T/p" || fail "an address that answers later must pass: $(cat "$T/p")"
probe 3 '1|blocked.example' '1|silent.example' '0|late.example' >"$T/p"
grep -qE '^FDAI_PROBE\|1\|blocked.example\|28\|000\|\|0.004\|0\|0\|[0-9]+\|timeout\|1.2.3.9\|timed out \| after 8001 ms$' "$T/p" || fail "a blocked address must fail: $(cat "$T/p")"
grep -qE '^FDAI_PROBE\|1\|silent.example\|28\|.*\|13\|1.2.3.9\|' "$T/p" || fail "an open port must show its time: $(cat "$T/p")"
[[ "$(tail -1 "$T/p")" == FDAI_PROBE_DONE ]] || fail "the probe must end after its limit"
probe 3 '0|public.example' '0|inspected.example' >"$T/p"
grep -qx 'FDAI_PROBE|0|public.example|0|302|1.2.3.4|0.004|0.010|0.030|1|||' "$T/p" || fail "a public certificate authority is no block: $(cat "$T/p")"
grep -q '^FDAI_PROBE|0|inspected.example|60|.*Certificate from O=Example Corp; CN=DigiCert Proxy$' "$T/p" || fail "the certificate of a firewall must stay a fault: $(cat "$T/p")"
grep -q -- '-w "%{http_code}|%{remote_ip}|%{time_namelookup}|' "$T/probe.sh" || fail "the probe must report the lookup time"
grep -qE '^FDAI_PROBE_SELF\|[^|]*\|' "$T/p" || fail "the probe must name its own address: $(cat "$T/p")"
echo "PASS probe waits for a new route"

# A failed test leaves facts for the network team. They are read before the cleanup, they never change
# the checks, and a fact that cannot be read says so.
SPOKE_JSON="$(jq -cn --arg h "$HUB" '{id:"/subscriptions/s/resourceGroups/rg-spoke/providers/Microsoft.Network/virtualNetworks/vnet-spoke",name:"vnet-spoke",
  addressSpace:{addressPrefixes:["10.20.0.0/24"]},dhcpOptions:{dnsServers:["10.9.0.53"]},subnets:[{name:"snet-fdai-probe",routeTable:{id:"/rt"}}],
  virtualNetworkPeerings:[{name:"fdai-to-hub",remoteVirtualNetwork:{id:($h|ascii_upcase)},peeringState:"Connected",allowVirtualNetworkAccess:true,allowForwardedTraffic:false}]}')"
run_probe() { # run_probe PROBE_OUTPUT [ENV=VALUE...]
  : >"$T/calls"
  ( PROBE_OUT="$1" LOGS_RC=0 VNET_RC=0 CREATE_RC=0; shift; for kv in "$@"; do declare "$kv"; done
    NET_HUB_VNET_ID="$HUB" EGRESS_MODE=udr FDAI_PROBE_RETRY_SECS=-59
    fdai_net_hub_json() { echo "(AuthorizationFailed) no read" >&2; return 1; }
    sleep() { :; }
    az() { echo "$*" >>"$T/calls"; case "$*" in
      "container create"*) [[ "$CREATE_RC" == 0 ]] || { echo "(ServiceUnavailable) no capacity" >&2; return 1; } ;;
      "container logs"*) [[ "$LOGS_RC" == 0 ]] || { echo "(ContainerNotReady) wait" >&2; return 1; }; printf '%s' "$PROBE_OUT" ;;
      "container show"*) echo '{"ipAddress":{"ip":"10.20.0.196"},"containers":[{"instanceView":{"currentState":{"state":"Terminated","exitCode":0},"events":[{"name":"Pulled","message":"ok\nline"}]}}]}' ;;
      "network vnet show"*) [[ "$VNET_RC" == 0 ]] || { echo "(Denied) read" >&2; return 1; }; echo "$SPOKE_JSON" ;;
      "network route-table show"*) echo '{"name":"rt-spoke","routes":[{"addressPrefix":"0.0.0.0/0","nextHopType":"VirtualAppliance","nextHopIpAddress":"10.9.0.4"}]}' ;;
    esac; }
    fdai_net_probe rg-spoke vnet-spoke koreacentral 10.20.0.0/24 aca https://hub.example.com ) >"$T/out" 2>"$T/err"
}
fact() { sed -n 's/^FDAI_NETWORK_EVIDENCE_JSON=//p' "$T/out" | jq -r "select(.kind == \"$1\") | $2"; }
is() { [[ "$2" == "$3" ]] || fail "$1: want '$3', got '$2'"; }
self=$'FDAI_PROBE_SELF|10.20.0.196|10.9.0.53\n'
run_probe "${self}"$'FDAI_PROBE|1|a.example|28|000||0.0121|0|0|21|timeout|1.2.3.4|timed out | after \x1b[1m8001 ms\nFDAI_PROBE|1|b.example|0|200|1.2.3.5|0.004|0.010|0.030|1|||\nFDAI_PROBE_DONE' && fail "a blocked address must fail"
is channel "$(fact channel '[.host,.stage,.ip,.attempts,.dns_ms,.tcp_ms,.tls_ms,.error]|@csv')" $'"a.example","tcp","1.2.3.4",21,13,,,"timed out after [1m8001 ms"\n"b.example","ok","1.2.3.5",1,4,10,30,""'
is self "$(fact probe '.addresses[0]+" "+.dns_servers[0]')" "10.20.0.196 10.9.0.53"
is "FDAI peering" "$(fact peering 'select(.side=="fdai")|"\(.name) \(.state) \(.vnet_access) \(.forwarded_traffic)"')" "fdai-to-hub Connected true false"
is "hub peering" "$(fact peering 'select(.side=="hub")|"\(.unread) \(.error)"')" "true (AuthorizationFailed) no read"
is route "$(fact route '.table+" "+.routes[0].prefix+" "+.routes[0].next_hop')" "rt-spoke 0.0.0.0/0 10.9.0.4"
is vnet "$(fact vnet '.ranges[0]+" "+.dns_servers[0]')" "10.20.0.0/24 10.9.0.53"
is container "$(fact container '"\(.address) \(.state) \(.exit_code) \(.events[0])"')" "10.20.0.196 Terminated 0 Pulled: ok line"
is "failed checks" "$(sed -n 's/^FDAI_NETWORK_CHECK_JSON=//p' "$T/out" | jq -r 'select(.status=="fail").id' | sort -u)" channel:a.example
(( $(grep -n 'container show' "$T/calls" | cut -d: -f1) < $(grep -n 'container delete' "$T/calls" | cut -d: -f1) )) || fail "the facts must be read before the cleanup"
run_probe "${self}"$'FDAI_PROBE|1|a.example|0|200|1.2.3.4|0.01|0.02|0.03|1|||\nFDAI_PROBE_DONE' || fail "a working network must pass"
grep -q EVIDENCE "$T/out" && fail "a passed test needs no facts"
# The way in is asked once, from this computer, and only when the caller wants it.
way_in() { # way_in CURL_EXIT_CODE -> status of the check
  ( curl() { echo "$*" >>"$T/curl"; return "$CODE"; }; CODE="$1"; fdai_net_way_in 10.20.0.196 ) | sed -n 's/^FDAI_NETWORK_CHECK_JSON=//p' | jq -r '.id+" "+.status'
}
is "refused" "$(way_in 7)" "console-path pass"
is "silent" "$(way_in 28)" "console-path warn"
is "no curl" "$(way_in 127)" "console-path unverified"
is "no address" "$(fdai_net_way_in 'x;id')" ""
curl() { echo "$*" >>"$T/curl"; return 7; }; : >"$T/curl"
done_probe="${self}"$'FDAI_PROBE|1|a.example|0|200|1.2.3.4|0.01|0.02|0.03|1|||\nFDAI_PROBE_DONE'
run_probe "$done_probe" && [[ ! -s "$T/curl" ]] || fail "the way in must not be tested without a request"
run_probe "$done_probe" FDAI_PROBE_WAY_IN=1 || fail "a reachable network must pass"
is "asked address" "$(grep -c 'http://10.20.0.196:443/' "$T/curl")" 1
grep -q '"id":"console-path","status":"pass"' <(tr -d ' ' <"$T/out") || fail "the way in is missing: $(cat "$T/out")"
unset -f curl
echo "PASS way in from this computer"
( fdai_net_set_feature_hosts api.telegram.org,slack.com && fdai_net_channels aca https://hub.example.com ) >"$T/v"
grep -qx '0|api.telegram.org' "$T/v" && grep -qx '0|slack.com' "$T/v" || fail "the chosen features must be tested: $(cat "$T/v")"
for bad in '' 'a.example,' 'a b' '*.a.example' '$(id)'; do fdai_net_set_feature_hosts "$bad" && fail "bad host list accepted: $bad"; done
[[ -z "${FDAI_NET_FEATURE_HOSTS:-}" ]] || fail "a bad list must not stay"
echo "PASS addresses of chosen features"
# A managed identity in Container Apps signs in over addresses of the region, so those are required too.
is "sign-in of the region" "$(FDAI_NET_REGION=eastus2 fdai_net_channels aca https://hub.example.com | grep eastus2 | tr '\n' ' ')" \
  "1|eastus2.login.microsoft.com 1|control-eastus2.identity.azure.net "
is "AKS" "$(FDAI_NET_REGION=eastus2 fdai_net_channels aks https://hub.example.com | grep -c eastus2)" 0
is "another cloud" "$(FDAI_NET_REGION=usgovvirginia FDAI_AAD_ENDPOINT=https://login.microsoftonline.us fdai_net_channels aca '' | grep -c usgov)" 0
for region in '' 'a b' 'x;id' northcentralusstage; do is "region '$region'" "$(fdai_net_identity_hosts "$region")" ""; done
run_probe "$done_probe" || fail "a reachable network must pass"
sent="$(sed -n "s/.*echo \([A-Za-z0-9+/=]*\) | base64 -d.*/\1/p" "$T/calls" | base64 -d)"
[[ "$sent" == *"p 1 koreacentral.login.microsoft.com "*"p 1 control-koreacentral.identity.azure.net "* ]] || fail "the test must use the region of the installation: $sent"
echo "PASS sign-in addresses of the region"
run_probe "" LOGS_RC=1 VNET_RC=1 && fail "a container without output must fail"
is "logs error" "$(fact container .logs_error)" "(ContainerNotReady) wait"
is "unread VNet" "$(fact vnet '"\(.unread) \(.error)"')" "true (Denied) read"
run_probe "" CREATE_RC=1 && fail "a container that cannot start must fail"
grep -q 'could not start: (ServiceUnavailable)' "$T/err" || fail "the start error is hidden: $(cat "$T/err")"
[[ -n "$(fact peering .side)" ]] || fail "a container that cannot start needs the facts too"
echo "PASS facts of a failed test"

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
names "$(gone hub-renamed "$SPOKE")" '[]' && fail "a dead peering with another name must stop"; expect hub-peering-dead fail
names "$(gone hub_to_fdai "$SPOKE")" '[]' || fail "a dead peering of this installation is replaced: $(cat "$T/out")"
expect hub-peering-dead warn
[[ "$(head -1 "$T/created")" == "DELETE "*"--vnet-name vnet-hub -n hub_to_fdai "* && "$(grep -c "peering create" "$T/created")" == 2 ]] || fail "both sides must be created again: $(cat "$T/created")"
open="$(peerings hub-renamed "$SPOKE" | jq -c '.[0] += {allowVirtualNetworkAccess:true,allowForwardedTraffic:true}')"
closed="$(peerings fdai-renamed "$HUB" | jq -c '.[0] += {allowVirtualNetworkAccess:true,allowForwardedTraffic:false}')"
names "$open" "$closed" || fail "settings are a warning only"
expect peering-settings warn; grep -q 'The peering fdai-renamed does not' "$T/v" || fail "wrong peering named: $(cat "$T/v")"
names "$open" "$(peerings fdai-renamed "$HUB")" && [[ -z "$(status_of peering-settings <"$T/v")" ]] || fail "correct settings must not warn"
names '[]' '(ResourceNotFound) no VNet' || true; expect fdai-peering-name pass
names '[]' '(AuthorizationFailed) denied' || true; expect fdai-peering-name unverified
echo "PASS peering names"

# Hub v0.2.29 and older named the endpoint subnet after the database. A rerun must keep it.
old_subnet() { # <subnets json>
  SUBNETS="$1" bash -c 'source "$1"; az() { printf "%s" "$SUBNETS"; }; fdai_net_database_named_subnet rg vnet acme-fdai-snet-pe-pri 10.1.0.64/26 || echo none' _ "$SD/lib/network-egress.sh"
}
db='{"name":"acme-fdai-snet-db-pri","addressPrefix":"10.1.0.64/26","delegations":[]}'
[[ "$(old_subnet "[$db]")" == "acme-fdai-snet-db-pri" ]] || { echo "FAIL old endpoint subnet is kept"; exit 1; }
[[ "$(old_subnet "[${db/\"addressPrefix\":\"10.1.0.64\/26\"/\"addressPrefixes\":[\"10.1.0.64\/26\"]}]")" == "acme-fdai-snet-db-pri" ]] || { echo "FAIL old endpoint subnet with a range list"; exit 1; }
[[ "$(old_subnet "[$db,{\"name\":\"acme-fdai-snet-pe-pri\"}]")" == none ]] || { echo "FAIL the named subnet wins"; exit 1; }
[[ "$(old_subnet "[${db/10.1.0.64/10.1.0.128}]")" == none && "$(old_subnet "[${db/snet-db/snet-app}]")" == none && "$(old_subnet "")" == none ]] || { echo "FAIL a subnet of another use is not taken"; exit 1; }
echo "PASS old endpoint subnet"

# Some subscriptions refuse every public IP until a feature is registered.
nat() { # <what public-ip create prints>
  ANSWER="$1" SUB_ID=sub-1 EGRESS_MODE=nat bash -ec 'source "$1"; EGRESS_MODE=nat
    az() { case "$*" in *"nat gateway show"*) return 1 ;; *"public-ip create"*) [[ -z "$ANSWER" ]] || { echo "$ANSWER" >&2; return 1; } ;; *"nat gateway create"*) echo CREATED ;; esac; }
    fdai_net_ensure_egress rg vnet region; echo "ARGS ${EGRESS_SUBNET_ARGS[*]}"' _ "$SD/lib/network-egress.sh" 2>&1
}
[[ "$(nat "")" == $'CREATED\nARGS --nat-gateway ng-vnet' ]] || fail "nat gateway: $(nat "")"
out="$(nat "ERROR: not registered for feature Microsoft.Network/AllowBringYourOwnPublicIpAddress required")" && fail "a refused public IP must stop"
[[ "$out" == *"ERROR: not registered"*"HANDOFF_BEGIN (azure_provider_admin)"*'--name AllowBringYourOwnPublicIpAddress --subscription "sub-1"'* && "$out" != *CREATED* ]] || fail "public IP handoff: $out"
out="$(nat "ERROR: PublicIPCountLimitReached")" && fail "a public IP error must stop"
[[ "$out" == *PublicIPCountLimitReached* && "$out" != *HANDOFF* && "$out" != *CREATED* ]] || fail "other public IP error: $out"
# This one command turns JSON tags into a single broken tag, so it gets them as key=value.
out="$(SUB_ID=sub-1 EGRESS_MODE=nat bash -ec 'source "$1"; EGRESS_MODE=nat
  az_tag_args_for_component() { AZ_COMP_TAG_CLI_ARGS=(--tags fdai:managed=true "fdai:component=$1"); AZ_COMP_AAZ_TAG_CLI_ARGS=(--tags "{\"fdai:managed\":\"true\"}"); }
  az() { case "$*" in *"nat gateway show"*) return 1 ;; *"public-ip create"*) echo "$*" >&2; echo refused; return 1 ;; esac; }
  fdai_net_ensure_egress rg vnet region' _ "$SD/lib/network-egress.sh" 2>&1)" && fail "a refused public IP must stop"
[[ "$out" == *"--tags fdai:managed=true fdai:component=network"* && "$out" != *'{"fdai'* ]] || fail "tags of the public IP: $out"
echo "PASS public IP feature"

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

# A VNet that a customer prepared: its subnets, route tables and free ranges.
[[ "$(fdai_net_free_block 10.1.0.0/24 "" 10.1.0.0/26 26)" == 10.1.0.0/26 ]] || fail "the usual range is free"
[[ "$(fdai_net_free_block 10.1.0.0/24 $'10.1.0.0/28\n10.1.0.64/26' 10.1.0.0/26 26)" == 10.1.0.128/26 ]] || fail "the first free range"
[[ "$(fdai_net_free_block 10.1.0.0/24 "" 10.9.0.0/26 26)" == 10.1.0.0/26 ]] || fail "a range outside the VNet is not used"
fdai_net_free_block 10.1.0.0/25 $'10.1.0.0/26\n10.1.0.65/32' 10.1.0.0/26 26 && fail "a full VNet has no range"
prepared() { # <subnets json> <route table json> [runtime exists]
  ( EGRESS_MODE=udr EGRESS_NEXT_HOP_IP=10.0.0.4
    az() { case "$*" in *"route-table show"*) [[ -n "$TABLE" ]] && echo "$TABLE" ;; *"nsg show"*) echo '{"securityRules":[{"name":"no-out","direction":"Outbound","access":"Deny"}]}' ;; esac; }
    TABLE="$2"
    fdai_net_existing_vnet_checks "$(jq -cn --argjson s "$1" '{name:"corp",addressSpace:{addressPrefixes:["10.1.0.0/24"]},subnets:$s}')" aca apps 10.1.0.0/26 pe 10.1.0.64/26 "${3:-0}" ) >"$T/v" 2>&1
}
state_of() { jq -r --arg i "$1" 'select(.id == $i) | .status' "$T/v"; }
app='{"name":"apps","addressPrefix":"10.1.0.64/26","routeTable":{"id":"/s/routeTables/corp-rt"}}'
rt() { printf '{"routes":[{"addressPrefix":"0.0.0.0/0","nextHopType":"VirtualAppliance","nextHopIpAddress":"%s"}]}' "$1"; }
prepared "[$app]" "$(rt 10.0.0.4)"
[[ "$(state_of app-subnet) $(state_of app-route) $(state_of pe-subnet)" == "pass pass pass" ]] || fail "a prepared network is used: $(cat "$T/v")"
grep -q '10.1.0.0/26' "$T/v" || fail "the endpoint subnet goes to a free range: $(cat "$T/v")"
prepared "[$app]" "$(rt 10.0.0.9)"; [[ "$(state_of app-route)" == fail ]] && grep -q 'goes to 10.0.0.9 and not to 10.0.0.4' "$T/v" || fail "another next hop: $(cat "$T/v")"
prepared "[$app]" '{"routes":[]}'; [[ "$(state_of app-route)" == fail ]] || fail "a route table without a default route"
prepared "[$app]" ""; [[ "$(state_of app-route)" == unverified ]] || fail "an unreadable route table"
prepared '[{"name":"apps","addressPrefix":"10.1.0.0/28"}]' ""; [[ "$(state_of app-subnet)" == fail ]] || fail "a small subnet"
prepared '[{"name":"apps","addressPrefix":"10.1.0.0/26","delegations":[{"serviceName":"Microsoft.Web/serverFarms"}]}]' ""; [[ "$(state_of app-subnet)" == fail ]] || fail "a subnet of another service"
busy='[{"name":"apps","addressPrefix":"10.1.0.0/26","ipConfigurations":[{"id":"/subscriptions/s/resourceGroups/g/providers/Microsoft.Network/networkInterfaces/vm1"}]}]'
prepared "$busy" ""; [[ "$(state_of app-subnet)" == fail ]] || fail "a subnet in use"
prepared "$busy" "" 1; [[ "$(state_of app-subnet)" == pass ]] || fail "the subnet of this installation"
prepared '[{"name":"all","addressPrefix":"10.1.0.0/24"}]' ""; [[ "$(state_of app-subnet) $(state_of pe-subnet)" == "fail fail" ]] || fail "a full VNet: $(cat "$T/v")"
prepared '[{"name":"apps","addressPrefix":"10.1.0.0/26","networkSecurityGroup":{"id":"/s/corp-nsg"}}]' ""; [[ "$(state_of app-nsg)" == warn ]] || fail "a rule that denies outbound traffic"
echo "PASS prepared network"

# An installation without the network test: it names blocked addresses and waits only for the essential ones.
during() { # <results of the probes, separated by |> -> output, rc in $T/rc
  ( EGRESS_MODE=udr EGRESS_NEXT_HOP_IP=10.0.0.4 FDAI_PROBE_POLL_SECS=0 FDAI_NET_WAIT_SECS="${LIMIT:-60}" TEMP_FILES=() EGRESS_SUBNET_ARGS=() _CURRENT_STAGE=db_migrations
    az() { [[ "$*" != *"subnet show"* ]]; }
    : >"$T/n"
    fdai_net_probe() { local n; echo x >>"$T/n"; n="$(grep -c x "$T/n")"; for h in $(cut -d'|' -f"$n" <<<"$RESULTS"); do echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check "channel:${h#*=}" "${h%%=*}" d)"; done; }
    RESULTS="$1"
    fdai_net_probe_start rg vnet region 10.1.0.0/24 aca https://hub.example; fdai_net_probe_finish ${MODE:-}; echo "rc=$?" ) 2>&1
}
out="$(during 'pass=mcr.microsoft.com fail=hub.example fail=graph.microsoft.com')"
[[ "$out" == *"hub.example is blocked"*"cannot see or install new versions"* && "$out" == *"graph.microsoft.com is blocked"* && "$out" == *"rc=0"* && "$out" != *"installation waits"* ]] || fail "an optional address must not stop: $out"
out="$(during 'fail=login.microsoftonline.com|fail=login.microsoftonline.com|pass=login.microsoftonline.com')"
[[ "$out" == *"installation waits"*"10.1.0.0/24"*"The essential addresses answer now"*"rc=0"* && "$out" == *"FDAI_STAGE_START=db_migrations"* ]] || fail "it must wait and continue: $out"
out="$(during 'fail=mcr.microsoft.com fail=hub.example fail=graph.microsoft.com|pass=mcr.microsoft.com pass=hub.example fail=graph.microsoft.com')"
[[ "$out" == *"hub.example answers now"*"rc=0"* && "$out" != *"graph.microsoft.com answers now"* ]] || fail "an address that somebody opened during the wait: $out"
out="$(LIMIT=0 during 'fail=mcr.microsoft.com')"; [[ "$out" == *"ERROR: the new network still cannot reach mcr.microsoft.com"*"rc=1"* ]] || fail "it must end with the cause: $out"
out="$(MODE=report during 'fail=mcr.microsoft.com')"; [[ "$out" == *"rc=0"* && "$out" != *"installation waits"* ]] || fail "a finished installation must not wait: $out"
out="$(during 'fail=eastus2.login.microsoft.com')"
[[ "$out" == *"FDAI cannot sign in to Azure, so the Console stays empty. The firewall list names this address as *.login.microsoft.com."*"rc=0"* && "$out" != *"installation waits"* ]] || fail "a blocked sign-in of the region: $out"
# The test subnet has the name from the naming rules, and an old one with the fixed name is removed.
for name in snet-fdai-probe acme-fdai-sbn-probe-pri; do
  ( FDAI_PROBE_SUBNET="$name" EGRESS_MODE=udr EGRESS_NEXT_HOP_IP=10.0.0.4 FDAI_PROBE_POLL_SECS=0 TEMP_FILES=() EGRESS_SUBNET_ARGS=()
    az() { echo "$*" >>"$T/subnets"; [[ "$*" != *"subnet show"*"-n $name" ]]; }
    fdai_net_probe() { :; }
    : >"$T/subnets"; fdai_net_probe_start rg vnet region 10.1.0.0/24 aca https://hub.example; fdai_net_probe_finish ) >/dev/null 2>&1
  is "created subnet" "$(sed -n 's/.*subnet create.* -n \([^ ]*\).*/\1/p' "$T/subnets")" "$name"
  is "deleted subnets" "$(sed -n 's/.*subnet delete.* -n \([^ ]*\).*/\1/p' "$T/subnets" | sort -u | tr '\n' ' ')" "$([[ "$name" == snet-* ]] || echo "$name ")snet-fdai-probe "
done
echo "PASS name of the test subnet"
abort() { # a run that stops: <results> <seconds of the test>
  ( EGRESS_MODE=udr EGRESS_NEXT_HOP_IP=10.0.0.4 TEMP_FILES=() EGRESS_SUBNET_ARGS=()
    az() { :; }; _fdai_stop_tree() { kill "$1" 2>/dev/null; }
    fdai_net_probe() { sleep "$SLOW"; for h in $RESULTS; do echo "FDAI_NETWORK_CHECK_JSON=$(fdai_net_check "channel:${h#*=}" "${h%%=*}" d)"; done; }
    RESULTS="$1" SLOW="$2"
    fdai_net_probe_start rg vnet region 10.1.0.0/24 aca https://hub.example; sleep 0.5; fdai_net_probe_abort; echo "rc=$?" ) 2>&1
}
out="$(abort 'fail=login.microsoftonline.com fail=hub.example' 0)"
[[ "$out" == *"login.microsoftonline.com is blocked from the new network. Azure cannot start the apps or read their secrets. Allow TCP 443 to it for 10.1.0.0/24"*"hub.example is blocked"*"rc=0"* && "$out" != *"installation continues"* ]] || fail "a run that stops names the blocked addresses: $out"
out="$(abort 'fail=hub.example' 30)"; [[ "$out" == *"rc=0"* && "$out" != *"hub.example is blocked"* ]] || fail "a running test is stopped: $out"
echo "PASS test during an installation"
