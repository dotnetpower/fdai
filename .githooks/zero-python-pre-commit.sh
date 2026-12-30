#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
cargo run --offline -p fdai-xtask -- pre-commit
cargo test --workspace --offline
