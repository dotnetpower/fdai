#!/usr/bin/env bash
# Finds the newest published Lifecycle Hub image that FDAI signed. Reads only.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

FDAI_HUB_IMAGE_REGISTRY="${FDAI_HUB_IMAGE_REGISTRY:-crfdairh2610release.azurecr.io}"
# The registry sends the layers of an image from this address.
FDAI_HUB_IMAGE_DATA_HOST="${FDAI_HUB_IMAGE_DATA_HOST:-crfdairh2610release.koreacentral.data.azurecr.io}"
# The workflow that publishes and signs the Hub images.
FDAI_HUB_IMAGE_SIGNER="${FDAI_IMAGE_SIGNER_IDENTITY:-https://github.com/dotnetpower/fdai/.github/workflows/hub-image-publish.yml@refs/heads/main}"

# Print the newest image as <registry>/fdai-lifecycle-hub@sha256:<digest>. The caller sources az-common.sh first.
# Returns 1 when the registry cannot be read, and 2 when none of the newest images has an accepted signature.
fdai_newest_hub_image() {
  local registry="$FDAI_HUB_IMAGE_REGISTRY" repo=fdai-lifecycle-hub token tags tag digest
  token="$(curl -fsS --max-time 20 "https://${registry}/oauth2/token?service=${registry}&scope=repository:${repo}:pull" 2>/dev/null </dev/null \
    | jq -r '.access_token // empty' 2>/dev/null)" && [[ -n "$token" ]] || return 1
  # The token goes through stdin, so no process list shows it.
  tags="$(printf 'Authorization: Bearer %s' "$token" | curl -fsS --max-time 20 -H @- "https://${registry}/acr/v1/${repo}/_tags?orderby=timedesc&n=20" 2>/dev/null \
    | jq -r '[.tags[] | select((.name | test("^[0-9a-f]{8}$")) and (.digest | test("^sha256:[0-9a-f]{64}$")))] | .[0:5][] | [.name, .digest] | @tsv' 2>/dev/null)" && [[ -n "$tags" ]] || return 1
  # A build made by hand has no signature, and a new image gets its signature shortly after it appears.
  while IFS=$'\t' read -r tag digest; do
    if FDAI_IMAGE_SIGNER_IDENTITY="$FDAI_HUB_IMAGE_SIGNER" FDAI_ALLOW_UNSIGNED_IMAGES=0 \
      fdai_check_image_signatures hub-image "$tag" "$registry" "${repo}@${digest}" >/dev/null 2>&1; then
      printf '%s/%s@%s\n' "$registry" "$repo" "$digest"
      return 0
    fi
  done <<<"$tags"
  return 2
}

# Print the addresses that Container Apps needs for image $1, one per line. Without $1: for the newest published one.
fdai_hub_image_hosts() {
  local host="${1:-$FDAI_HUB_IMAGE_REGISTRY/}"
  host="${host%%/*}"
  [[ "$host" == *.* ]] || return 0
  echo "$host"
  [[ "$host" != "$FDAI_HUB_IMAGE_REGISTRY" ]] || echo "$FDAI_HUB_IMAGE_DATA_HOST"
}
