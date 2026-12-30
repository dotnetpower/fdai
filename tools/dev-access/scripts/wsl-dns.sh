#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd -- "${SCRIPT_DIR}/.." && pwd)"
INFRA_DIR="${ROOT_DIR}/infra"
ACTION="${1:-apply}"

source "${SCRIPT_DIR}/workspace.sh"

if [[ "${ACTION}" != "apply" && "${ACTION}" != "revert" && "${ACTION}" != "status" ]]; then
  printf 'usage: %s [apply|revert|status]\n' "$0" >&2
  exit 2
fi

if ! grep -qi microsoft /proc/version || [[ -z "${WSL_DISTRO_NAME:-}" ]]; then
  printf 'error: this helper expects WSL on Windows\n' >&2
  exit 1
fi

pushd "${INFRA_DIR}" >/dev/null
dns_resolver_ip="$(terraform output -raw dns_resolver_inbound_ip)"
routing_domains_json="$(terraform output -json fdai_private_dns_routing_domains)"
popd >/dev/null
extra_routing_domains_json="${FDAI_DEV_ACCESS_EXTRA_DNS_DOMAINS_JSON:-[]}"

route_line="$(ip route get "${dns_resolver_ip}" 2>/dev/null || true)"
if [[ -z "${route_line}" || "${route_line}" == *" via "* ]]; then
  printf 'error: no WSL VPN route to the Private DNS Resolver; connect Azure VPN Client first\n' >&2
  exit 1
fi

vpn_interface="$(printf '%s\n' "${route_line}" | awk '
  NR == 1 {
    for (field_index = 1; field_index <= NF; field_index++) {
      if ($field_index == "dev") {
        print $(field_index + 1)
        exit
      }
    }
  }
')"
if [[ ! "${vpn_interface}" =~ ^[A-Za-z0-9_.:-]+$ ]]; then
  printf 'error: no WSL route to the Private DNS Resolver; connect Azure VPN Client first\n' >&2
  exit 1
fi

case "${ACTION}" in
  apply)
    # Route only the FDAI private-service suffixes to the Resolver. Public
    # sign-in domains (login.microsoftonline.com and the rest) stay on the
    # workstation default resolver, so a catch-all cannot poison them.
    mapfile -t routing_domains < <(
      python3 - "${routing_domains_json}" "${extra_routing_domains_json}" <<'PY'
import json
import sys

names = sorted(set(json.loads(sys.argv[1])) | set(json.loads(sys.argv[2])))
print("\n".join("~" + name for name in names))
PY
    )
    if [[ ${#routing_domains[@]} -eq 0 ]]; then
      printf 'error: terraform output fdai_private_dns_routing_domains is empty\n' >&2
      exit 1
    fi
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl dns "${vpn_interface}" "${dns_resolver_ip}"
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl domain "${vpn_interface}" "${routing_domains[@]}"
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl default-route "${vpn_interface}" no
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl dnsovertls "${vpn_interface}" no
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl flush-caches
    ;;
  revert)
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl revert "${vpn_interface}"
    wsl.exe -d "${WSL_DISTRO_NAME}" -u root -- resolvectl flush-caches
    ;;
esac

resolvectl status "${vpn_interface}"
