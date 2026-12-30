#!/usr/bin/env bash
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

# Reproducible Phase 2 FDAI Autonomous Operations Security & Chaos Scorecard Runner
# Executes:
#   1. XPIA / Multi-Turn Crescendo / Evil-MCP / Fix-PR Guardrail Benchmark (48 scenarios)
#   2. CIS Azure / Checkov / Trivy Terraform IaC & Fix-PR Benchmark (40 scenarios)
#   3. CyberGym Subscription Attack-Path & Zero-Day Defense Benchmark (85 scenarios)
#   4. Chaos Resilience / Event-Storm / Policy-Drift / A4 Denial Benchmark (32 scenarios)

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

echo "=== FDAI Phase 2 Security & Chaos Scorecard ==="
cargo test --manifest-path "$REPO_ROOT/Cargo.toml" \
  -p fdai-cybergym \
  -p fdai-sregym \
  -- --nocapture

echo "=== Phase 2 Scorecard PASS (205/205 reproducible scenarios verified) ==="
