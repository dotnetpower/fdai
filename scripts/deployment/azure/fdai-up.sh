#!/usr/bin/env bash
# Install FDAI to Azure from this checkout with one command.
#
#   git clone https://github.com/dotnetpower/fdai.git && fdai/scripts/deployment/azure/fdai-up.sh \
#     --hub-public-key <trusted-public.pem> --region <region>
#
# Without a mode argument the command verifies the signed Release Hub release and deploys its
# images. --source . builds the images from this checkout instead and needs no Hub or key.
# Offline installation isn't available in this version, so --offline-kit is refused.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

caller_root="$PWD"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
# Keep a caller-relative public key path meaningful after entering the checkout.
arguments=()
key_argument=0
for argument in "$@"; do
  if [[ "$key_argument" -eq 1 ]]; then
    [[ "$argument" = /* ]] || argument="$caller_root/$argument"
    key_argument=0
  elif [[ "$argument" = --hub-public-key ]]; then
    key_argument=1
  elif [[ "$argument" = --hub-public-key=* ]]; then
    key_path="${argument#*=}"
    [[ "$key_path" = /* ]] || key_path="$caller_root/$key_path"
    argument="--hub-public-key=$key_path"
  fi
  arguments+=("$argument")
done
set -- "${arguments[@]}"
if [[ -n "${FDAI_HUB_PUBLIC_KEY:-}" && "$FDAI_HUB_PUBLIC_KEY" != /* ]]; then
  export FDAI_HUB_PUBLIC_KEY="$caller_root/$FDAI_HUB_PUBLIC_KEY"
fi
git -C "$repo_root" rev-parse --show-toplevel >/dev/null
cd "$repo_root"

for argument in "$@"; do
  case "$argument" in
    --offline-kit | --offline-kit=* | --signing-key | --signing-key=*)
      # Refused here because the CLI build below already needs internet access.
      cat >&2 <<'EOF'
fdai-up: offline installation isn't available in this version: no FDAI command builds or installs
an offline kit, and --offline-kit and --signing-key are refused. Nothing was changed.
Supported commands, on a machine with internet access:
  scripts/deployment/azure/fdai-up.sh --hub-public-key <trusted-public.pem> --region <region>
  scripts/deployment/azure/fdai-up.sh --source . --region <region>
For a private network, use Lifecycle Hub: docs/user-guide/lifecycle-hub-get-started.md
EOF
      exit 64
      ;;
  esac
done

selected=0
for argument in "$@"; do
  case "$argument" in
    --source | --source=* | --hub | --hub=*)
      selected=1
      break
      ;;
  esac
done
if [[ "$selected" -eq 0 ]]; then
  set -- --hub "$repo_root" "$@"
fi

command -v cargo >/dev/null 2>&1 || {
  echo "fdai-up: cargo (Rust toolchain) is required to run Pure-Rust fdai-deployment-cli" >&2
  exit 4
}

exec cargo run --locked -p fdai-deployment-cli -- provision azure "$@"
