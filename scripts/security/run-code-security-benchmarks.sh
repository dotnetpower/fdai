#!/usr/bin/env bash
# Reproducible FDAI Code & Container Security Benchmark Suite
# Evaluates:
#   1. Built-in 500k-node explosion-defense stress + 8-Language Safe-Twin parity suite
#   2. Optional official OWASP BenchmarkJava v1.2 (--owasp-java <dir>)
#   3. Optional official OWASP BenchmarkPython v0.1 (--owasp-python <dir>)
#   4. CycloneDX 1.5 + CISA/NTIA SBOM Minimum Elements self-validation
#   5. MITRE CWE 5.0 Compatibility Catalog generation
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="${REPO_ROOT}/tools/fdai-code-analyzer/target/release/fdai-code-analyzer"

if [ ! -x "${BIN}" ]; then
  cargo build --manifest-path "${REPO_ROOT}/tools/fdai-code-analyzer/Cargo.toml" --release
fi

echo "==> [1/4] Built-in 500k Stress & 8-Lang Safe-Twin Parity"
"${BIN}" bench --nodes 500000

echo "==> [2/4] MITRE CWE 5.0 Catalog Summary"
"${BIN}" cwe-catalog --format json | head -n 30

if [ "${1:-}" = "--owasp-java" ] && [ -n "${2:-}" ]; then
  echo "==> [3/4] Official OWASP BenchmarkJava v1.2 ($2)"
  "${BIN}" bench --owasp-java "$2"
elif [ "${1:-}" = "--owasp-python" ] && [ -n "${2:-}" ]; then
  echo "==> [3/4] Official OWASP BenchmarkPython v0.1 ($2)"
  "${BIN}" bench --owasp-python "$2"
else
  echo "==> [3/4] Pass '--owasp-java <dir>' or '--owasp-python <dir>' to run official OWASP scorecards"
fi

echo "==> [4/5] CycloneDX 1.5 & SPDX 2.3 Dual-Standard NTIA SBOM Validation"
TMP_CDX="$(mktemp /tmp/fdai-sbom-XXXXXX.cdx.json)"
TMP_SPDX="$(mktemp /tmp/fdai-sbom-XXXXXX.spdx.json)"
trap 'rm -f "${TMP_CDX}" "${TMP_SPDX}"' EXIT
"${BIN}" scan --sca --sbom-out "${TMP_CDX}" --sbom-format cyclonedx -- "${REPO_ROOT}/tools/fdai-code-analyzer" >/dev/null
"${BIN}" sbom-validate "${TMP_CDX}"
"${BIN}" scan --sca --sbom-out "${TMP_SPDX}" --sbom-format spdx -- "${REPO_ROOT}/tools/fdai-code-analyzer" >/dev/null
"${BIN}" sbom-validate "${TMP_SPDX}"

echo "==> [5/5] JUnit XML CI/CD Export Smoke Check"
"${BIN}" scan --format junit -- "${REPO_ROOT}/tools/fdai-code-analyzer/crates/analyzer-edb/src" | head -n 5
