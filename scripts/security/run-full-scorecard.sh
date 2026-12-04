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
UNSEEN_JSON=$(cargo run --release --manifest-path "$REPO_ROOT/tools/fdai-code-analyzer/Cargo.toml" \
  --bin fdai-code-analyzer -- bench --unseen-generalization-suite)
printf '%s\n' "$UNSEEN_JSON"
python3 - "$UNSEEN_JSON" <<'PY'
import json, sys
doc = json.loads(sys.argv[1])
assert doc.get("all_pass") is True, f"unseen suite failed: {doc}"
assert float(doc.get("fpr_pct", 100.0)) == 0.0, f"unseen suite FPR != 0: {doc}"
PY

echo "=== [3/3] Code-Security Analyzer AST Mutation Zero-Overfitting Holdout ==="
MUT_JSON=$(cargo run --release --manifest-path "$REPO_ROOT/tools/fdai-code-analyzer/Cargo.toml" \
  --bin fdai-code-analyzer -- bench --mutation-holdout-suite)
printf '%s\n' "$MUT_JSON"
python3 - "$MUT_JSON" <<'PY'
import json, sys
doc = json.loads(sys.argv[1])
assert doc.get("all_pass") is True, f"mutation holdout failed: {doc}"
assert float(doc.get("fpr_pct", 100.0)) == 0.0, f"mutation holdout FPR != 0: {doc}"
assert float(doc.get("score_drop_pct", 100.0)) == 0.0, f"mutation holdout drop != 0: {doc}"
PY

echo "=== FDAI FULL REPRODUCIBLE SCORECARD PASS ==="
