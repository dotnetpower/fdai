#!/usr/bin/env bash
# Signs container images with Cosign as the running GitHub workflow, without a stored key, and checks each
# signature. An image that this workflow already signed stays as it is, so a reused image gets no second signature.
#
# Usage: scripts/build/sign-image.sh <registry/repository@sha256:digest>...
# Other scripts can source this file and call sign_image.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# sign_image <log tag> <registry/repository@sha256:digest>
sign_image() {
  local tag="$1" ref="$2" attempt
  local verify=(cosign verify
    --certificate-identity "${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_WORKFLOW_REF}"
    --certificate-oidc-issuer https://token.actions.githubusercontent.com "$ref")
  if "${verify[@]}" >/dev/null 2>&1; then
    echo "[${tag}] ${ref} is already signed."
    return 0
  fi
  for attempt in 1 2 3; do
    if cosign sign --yes "$ref" >/dev/null && "${verify[@]}" >/dev/null; then
      echo "[${tag}] Signed ${ref}"
      return 0
    fi
    [[ "$attempt" -eq 3 ]] || sleep $((attempt * 5))
  done
  echo "ERROR: could not sign ${ref}" >&2
  return 1
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  set -euo pipefail
  [[ $# -gt 0 ]] || { echo "Usage: scripts/build/sign-image.sh <registry/repository@sha256:digest>..." >&2; exit 2; }
  if [[ -z "${GITHUB_WORKFLOW_REF:-}" || -z "${ACTIONS_ID_TOKEN_REQUEST_URL:-}" ]]; then
    echo "ERROR: images are signed as a GitHub workflow with the id-token permission; run this in one." >&2
    exit 2
  fi
  for ref in "$@"; do
    [[ "$ref" =~ @sha256:[0-9a-f]{64}$ ]] || { echo "ERROR: '${ref}' does not name an image by its digest" >&2; exit 2; }
    sign_image sign-image "$ref"
  done
fi
