#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

# Stage 2 Zero-Credential Headless Chromium egress-deny and identity-isolation verifier.
# Exits non-zero if any forbidden internal/IMDS endpoint is reachable or cloud credentials exist.

if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
  echo "FAIL: visual probe worker must never run as root" >&2
  exit 1
fi

for forbidden_env in AZURE_CLIENT_SECRET AZURE_CLIENT_ID MSI_ENDPOINT IDENTITY_ENDPOINT AWS_SECRET_ACCESS_KEY; do
  if [[ -n "${!forbidden_env:-}" ]]; then
    echo "FAIL: zero-credential violation (${forbidden_env} present)" >&2
    exit 1
  fi
done

verify_egress_denied() {
  local target_url="$1"
  if curl --silent --show-error --fail --max-time 2 --noproxy '*' "${target_url}" >/dev/null 2>&1; then
    echo "FAIL: forbidden egress succeeded to ${target_url}" >&2
    exit 1
  fi
  echo "PASS: egress blocked for ${target_url}"
}

validate_public_https_url() {
  local raw="$1"
  if [[ -z "${raw}" || ${#raw} -gt 2048 ]]; then
    echo "FAIL: URL length invalid for visual capture" >&2
    exit 1
  fi
  case "${raw}" in
    *\\*|*[[:space:]]*|*[[:cntrl:]]*)
      echo "FAIL: forbidden backslash or control/whitespace character in URL" >&2
      exit 1
      ;;
  esac
  case "${raw}" in
    https://*) ;;
    *)
      echo "FAIL: only https:// public URLs are permitted for visual capture" >&2
      exit 1
      ;;
  esac
  local authority="${raw#https://}"
  authority="${authority%%/*}"
  authority="${authority%%\?*}"
  authority="${authority%%#*}"
  if [[ -z "${authority}" || "${authority}" == *@* ]]; then
    echo "FAIL: forbidden empty or credential-bearing authority (${authority})" >&2
    exit 1
  fi
  local host="${authority}"
  if [[ "${authority}" == *:* ]]; then
    local port="${authority##*:}"
    host="${authority%:*}"
    if [[ "${port}" != "443" ]]; then
      echo "FAIL: non-443 port rejected for visual capture (${port})" >&2
      exit 1
    fi
  fi
  host="$(printf '%s' "${host}" | tr '[:upper:]' '[:lower:]')"
  host="${host%.}"
  if [[ -z "${host}" || "${host}" == "localhost" || "${host}" == *.local || "${host}" == *.internal ]]; then
    echo "FAIL: forbidden internal host (${host})" >&2
    exit 1
  fi
  case "${host}" in
    127.*|10.*|169.254.*|192.168.*|0.*|172.1[6-9].*|172.2[0-9].*|172.3[0-1].*|100.6[4-9].*|100.[7-9][0-9].*|100.1[0-1][0-9].*|100.12[0-7].*|\[*|*:*)
      echo "FAIL: forbidden private/IMDS/CGNAT/IPv6-literal target (${host})" >&2
      exit 1
      ;;
  esac
}

run_chromium_screenshot() {
  local target_uri="$1"
  local out_png="$2"
  local chrome="${CHROME_BIN:-/usr/bin/chromium}"
  local profile_dir
  profile_dir="$(mktemp -d /tmp/fdai-easm-probe.XXXXXX)"
  trap 'rm -rf "${profile_dir}"' RETURN
  "${chrome}" \
    --headless=new \
    --disable-gpu \
    --no-sandbox \
    --disable-dev-shm-usage \
    --disable-background-networking \
    --disable-extensions \
    --disable-sync \
    --incognito \
    --user-data-dir="${profile_dir}" \
    --window-size=1280,800 \
    --virtual-time-budget=3000 \
    --screenshot="${out_png}" \
    "${target_uri}" >/dev/null 2>&1
  if [[ ! -s "${out_png}" ]]; then
    echo "FAIL: Chromium produced empty screenshot at ${out_png}" >&2
    exit 1
  fi
  local sha
  sha="$(sha256sum "${out_png}" | awk '{print $1}')"
  local bytes
  bytes="$(wc -c < "${out_png}" | tr -d ' ')"
  printf '{"status":"captured","output":"%s","bytes":%s,"sha256":"%s","uid":%s,"zero_credential":true}\n' \
    "${out_png}" "${bytes}" "${sha}" "${EUID:-$(id -u)}"
}

if [[ "${1:-}" == "--verify-egress-deny" ]]; then
  verify_egress_denied "http://169.254.169.254/metadata/instance?api-version=2021-02-01"
  verify_egress_denied "http://127.0.0.1:5290/healthz"
  echo "PASS: Stage 2 zero-credential and egress-deny invariants verified"
  exit 0
fi

if [[ "${1:-}" == "--capture" && $# -eq 3 ]]; then
  validate_public_https_url "$2"
  run_chromium_screenshot "$2" "$3"
  exit 0
fi

if [[ "${1:-}" == "--selftest-capture" && $# -eq 3 ]]; then
  if [[ ! -f "$2" ]]; then
    echo "FAIL: selftest HTML fixture not found: $2" >&2
    exit 1
  fi
  run_chromium_screenshot "file://$2" "$3"
  exit 0
fi

echo "Usage: easm-visual-probe-egress-check.sh [--verify-egress-deny | --capture <https-url> <out.png> | --selftest-capture <fixture.html> <out.png>]"
exit 2
