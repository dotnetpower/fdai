#!/usr/bin/env bash
#
# dev-logs.sh - tail both services.
#
# Optional arg: a service name (`postgres` or `redpanda`) to filter.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

repo_root="$(git rev-parse --show-toplevel)"
cd "${repo_root}/infra/local"

if [[ $# -eq 0 ]]; then
  docker compose logs -f --tail=200
else
  docker compose logs -f --tail=200 "$@"
fi
