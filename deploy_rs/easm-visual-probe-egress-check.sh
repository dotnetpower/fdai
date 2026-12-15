#!/usr/bin/env bash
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

if [[ "${1:-}" == "--verify-egress-deny" ]]; then
  verify_egress_denied "http://169.254.169.254/metadata/instance?api-version=2021-02-01"
  verify_egress_denied "http://127.0.0.1:5290/healthz"
  echo "PASS: Stage 2 zero-credential and egress-deny invariants verified"
  exit 0
fi

echo "Usage: easm-visual-probe-egress-check.sh --verify-egress-deny"
exit 2
