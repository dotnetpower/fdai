#!/usr/bin/env bash
# Generate the Azure VPN Client profile of the development hub.
#
#   scripts/profile.sh <dns-suffix> [<dns-suffix>...]
#
# Only names under the given suffixes are sent to the hub DNS server, for example
# "<region>.azurecontainerapps.io". Without suffixes the VPN client would capture every lookup,
# including the public sign-in domains that it needs to connect.
set -euo pipefail
ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE_DIR="${FDAI_DEV_HUB_PROFILE_DIR:-${ROOT_DIR}/.profiles}"
[[ $# -gt 0 ]] || { echo "error: pass at least one DNS suffix" >&2; exit 2; }
for suffix in "$@"; do
  [[ "$suffix" =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ ]] || { echo "error: invalid DNS suffix '${suffix}'" >&2; exit 2; }
done
for command_name in az curl terraform unzip; do
  command -v "$command_name" >/dev/null 2>&1 || { echo "error: required command is unavailable: ${command_name}" >&2; exit 1; }
done

output() { terraform -chdir="${ROOT_DIR}/infra" output -raw "$1"; }
dns_ip="$(output hub_next_hop_ip)"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
url="$(az network vnet-gateway vpn-client generate --subscription "$(output subscription_id)" \
  -g "$(output resource_group_name)" -n "$(output vpn_gateway_name)" --processor-architecture Amd64 --only-show-errors -o tsv)"
curl --fail --location --silent --show-error --proto '=https' --output "${work}/client.zip" "$url"
unzip -p "${work}/client.zip" 'AzureVPN/azurevpnconfig*.xml' >"${work}/profile.xml"
grep -Fq "$dns_ip" "${work}/profile.xml" || { echo "error: the profile does not contain the hub DNS server ${dns_ip}; retry in a few minutes" >&2; exit 1; }

{
  echo "    <dnssuffixes>"
  printf '      <dnssuffix>.%s</dnssuffix>\n' "$@"
  echo "    </dnssuffixes>"
} >"${work}/suffixes"
sed -i "/<\/dnsservers>/r ${work}/suffixes" "${work}/profile.xml"
grep -Fq "<dnssuffixes>" "${work}/profile.xml" || { echo "error: the profile has no DNS server block" >&2; exit 1; }
mkdir -p "$PROFILE_DIR"
install -m 0600 "${work}/profile.xml" "${PROFILE_DIR}/azurevpnconfig.xml"
echo "Azure VPN Client profile: ${PROFILE_DIR}/azurevpnconfig.xml"
