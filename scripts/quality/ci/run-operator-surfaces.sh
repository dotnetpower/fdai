#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

repo_root="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
cd "$repo_root"

npm --prefix console test
# `npm exec` does not change directory, so the project path is resolved from the repository root.
npm --prefix console exec -- tsc --noEmit -p console/tsconfig.tests.json
npm --prefix console run build
npm --prefix lifecycle_rs/hub/ui run typecheck
npm --prefix lifecycle_rs/hub/ui test
npm --prefix lifecycle_rs/hub/ui run build
npm --prefix lifecycle_rs/release-hub/ui run typecheck
npm --prefix lifecycle_rs/release-hub/ui test
npm --prefix lifecycle_rs/release-hub/ui run build
