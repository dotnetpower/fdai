#!/usr/bin/env bash
# Backwards-compatible wrapper for Azure Container Apps deployment of the Pure-Rust
# FDAI Management Console stack. Delegates to deploy-console-azure.sh --runtime aca
# (supports --database managed|self-hosted, --dry-run, and all ACA options).
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec "${SCRIPT_DIR}/deploy-console-azure.sh" --runtime aca "$@"
