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
pools="$(grep -h -A12 '^VNET_POOL_DEFAULT=' "$SD/deploy-console-azure.sh" "$SD/select-vnet-cidr.sh" | grep -oE '[0-9.]+/24')"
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
fdai_net_probe_verdict <<<"FDAI_PROBE|1|a.example|0|200|1.2.3.4" >/dev/null && fail "an unfinished probe must not pass"
fdai_net_probe_verdict <<<"" >/dev/null && fail "an empty probe must not pass"
echo "PASS probe verdicts"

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
