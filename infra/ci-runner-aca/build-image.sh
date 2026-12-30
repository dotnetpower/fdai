#!/usr/bin/env bash
# Build the ephemeral CI runner image in Azure Container Registry from the declared toolchain.
#
# Usage: build-image.sh REGISTRY_NAME [TAG]
# Uses the signed-in Azure identity; no credential is read or printed. The build context is a
# small temporary directory so only the manifest-owned files leave this checkout.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

registry="${1:?registry name is required}"
repository_root="$(git rev-parse --show-toplevel)"
tag="${2:-$(git -C "$repository_root" rev-parse --short=12 HEAD)}"
[[ "$registry" =~ ^[a-z0-9]{5,50}$ ]] || { echo "invalid registry name" >&2; exit 1; }
[[ "$tag" =~ ^[A-Za-z0-9_.-]{1,64}$ ]] || { echo "invalid image tag" >&2; exit 1; }

context="$(mktemp -d)"
trap 'rm -rf "$context"' EXIT
cp "$repository_root"/infra/ci-runner/{toolchain.json,provision-toolchain.sh} "$context/"
cp "$repository_root"/infra/ci-runner-aca/{Dockerfile,entrypoint.sh} "$context/"
deploy_cli="${FDAI_DEPLOYMENT_CLI_BIN:-$repository_root/target/release/fdai-deployment-cli}"
if [[ ! -x "$deploy_cli" ]]; then
  cargo build --manifest-path "$repository_root/Cargo.toml" --release --locked -p fdai-deployment-cli --bin fdai-deployment-cli
fi
cp "$deploy_cli" "$context/fdai-deployment-cli"
opa="$(command -v opa 2>/dev/null || true)"
[[ -x "$opa" ]] || { echo "checksum-pinned local opa is required to build the runner image" >&2; exit 1; }
opa_sha="$(jq -er '.pinned_tools.opa.sha256' "$context/toolchain.json")"
printf '%s  %s\n' "$opa_sha" "$opa" | sha256sum --check --strict
cp "$opa" "$context/opa"

az acr build --registry "$registry" --image "fdai-ci-runner:${tag}" --platform linux/amd64 "$context"
echo "fdai-ci-runner:${tag}"
