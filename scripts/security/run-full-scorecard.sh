#!/usr/bin/env bash
set -euo pipefail

# Unified Reproducible FDAI Security, Chaos, and Zero-Overfitting Scorecard Runner
# Runs entirely offline with execution_authority = false and requires no cloud credentials or LLM calls.
#
# Suites verified:
#   1. Phase 2 Autonomous Ops Security & Chaos Scorecard (205 scenarios: XPIA, CIS Azure/Terraform IaC,
#      CyberGym subscription defense, Chaos event storms & policy drift)
#   2. Pure-Rust Code-Security Analyzer unseen-generalization zero-shot suite
#   3. Pure-Rust Code-Security Analyzer AST mutation Zero-Overfitting holdout (60 mutated cases)

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

echo "=== [1/3] Autonomous Operations Security, IaC & Chaos Scorecard (205 scenarios) ==="
bash "$REPO_ROOT/scripts/security/run-phase2-scorecard.sh"

echo "=== [2/3] Code-Security Analyzer Unseen-Generalization Zero-Shot Suite ==="
cargo run --release --manifest-path "$REPO_ROOT/tools/fdai-code-analyzer/Cargo.toml" \
  --bin fdai-code-analyzer -- bench --unseen-generalization-suite

echo "=== [3/3] Code-Security Analyzer AST Mutation Zero-Overfitting Holdout ==="
cargo run --release --manifest-path "$REPO_ROOT/tools/fdai-code-analyzer/Cargo.toml" \
  --bin fdai-code-analyzer -- bench --mutation-holdout-suite

echo "=== FDAI FULL REPRODUCIBLE SCORECARD PASS ==="
