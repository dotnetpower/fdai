#!/usr/bin/env bash
# Reproducible FDAI Code & Container Security Benchmark Suite
# Evaluates:
#   1. Built-in 500k-node explosion-defense stress + 8-Language Safe-Twin parity suite
#   2. Optional official OWASP BenchmarkJava v1.2 (--owasp-java <dir>)
#   3. Optional official OWASP BenchmarkPython v0.1 (--owasp-python <dir>)
#   4. CycloneDX 1.5 + CISA/NTIA SBOM Minimum Elements self-validation
#   5. MITRE CWE 5.0 Compatibility Catalog generation

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# Builds only when the analyzer inputs changed, so the suite never measures an outdated binary.
BIN="$(bash "${REPO_ROOT}/scripts/security/build-code-analyzer.sh" --print-path)"

echo "==> [1/4] Built-in 500k Stress & 8-Lang Safe-Twin Parity"
"${BIN}" bench --nodes 500000

echo "==> [2/4] MITRE CWE 5.0 Catalog Summary"
"${BIN}" cwe-catalog --format json | head -n 30

DEFAULT_BENCH_DIR="${XDG_CACHE_HOME:-${HOME}/.cache}/fdai-code-security/benchmarks"
if [ "${1:-}" = "--owasp-java" ] && [ -n "${2:-}" ]; then
  echo "==> [3/5] Official OWASP BenchmarkJava v1.2 ($2)"
  "${BIN}" bench --owasp-java "$2"
elif [ "${1:-}" = "--owasp-python" ] && [ -n "${2:-}" ]; then
  echo "==> [3/5] Official OWASP BenchmarkPython v0.1 ($2)"
  "${BIN}" bench --owasp-python "$2"
elif [ -f "${DEFAULT_BENCH_DIR}/BenchmarkJava/expectedresults-1.2.csv" ] || [ -f "${DEFAULT_BENCH_DIR}/BenchmarkPython/expectedresults-0.1.csv" ]; then
  if [ -f "${DEFAULT_BENCH_DIR}/BenchmarkJava/expectedresults-1.2.csv" ]; then
    echo "==> [3a/5] Official OWASP BenchmarkJava v1.2 (${DEFAULT_BENCH_DIR}/BenchmarkJava)"
    "${BIN}" bench --owasp-java "${DEFAULT_BENCH_DIR}/BenchmarkJava"
  fi
  if [ -f "${DEFAULT_BENCH_DIR}/BenchmarkPython/expectedresults-0.1.csv" ]; then
    echo "==> [3b/5] Official OWASP BenchmarkPython v0.1 (${DEFAULT_BENCH_DIR}/BenchmarkPython)"
    "${BIN}" bench --owasp-python "${DEFAULT_BENCH_DIR}/BenchmarkPython"
  fi
else
  echo "==> [3/5] Pass '--owasp-java <dir>' or '--owasp-python <dir>' to run official OWASP scorecards"
fi

echo "==> [4a/7] 48-Case Multi-Language Real-World Blind CVE Benchmark Suite"
"${BIN}" bench --realworld-cve

echo "==> [4b/8] 64-Case Multi-File Interprocedural Blind CVE Benchmark Suite"
"${BIN}" bench --multifile-cve

echo "==> [4c/11] 80-Case Enterprise 3-Hop & Exploit-Chain Blind CVE Benchmark Suite"
"${BIN}" bench --enterprise-80

echo "==> [4d/11] 100-Case Mega-Leap Static Analysis Core 2.0 Blind Suite (FDQL 1,056 + WCOJ + Typestate + 12 Langs + C# ABI15 + C Macros)"
"${BIN}" bench --core2-100

echo "==> [4e/11] 100-Case Real-World Historical CVE Vulnerable-vs-Patched Commit-Pair Suite"
"${BIN}" bench --real-cve-commits

echo "==> [4f/11] 60-Case NIST Juliet C/C++ Memory/Buffer/Format/Integer/Typestate Suite"
"${BIN}" bench --juliet-c

echo "==> [4f2/14] Securibench Micro Precision Suite (Aliasing/Collections/Interproc/Strong-Update/SMT)"
"${BIN}" bench --securibench

echo "==> [4f3/15] Apex Core 5.0 Framework Precision & Interval/Octagon Suite"
"${BIN}" bench --framework-suite

echo "==> [4f4/16] Project Logos Core 6.0 HOT x Causality Suite (SCM do-Calculus, Bipolar HOT, Chokepoints, Auto-Fix 4.0)"
"${BIN}" bench --causal-suite

echo "==> [4f5/17] Project Nous Core 7.0 Security Ontology Suite (344-CWE Distillation, Compound Attack Chains, Lateral Gaps)"
"${BIN}" bench --ontology-suite

echo "==> [4f6/17] Project Aegis Core 8.0 Open-Source White-Box Fortress & SOTA LLM Challenge Suite (WB-01..WB-11)"
"${BIN}" bench --whitebox-evasion-suite

echo "==> [4f7/17] Enterprise DX Verification (Auto-Fix 5.0, Binary EDB v5 SHA-256 Cache, RFC-Strict Delta LSP)"
"${BIN}" bench --dx-verify

DEFAULT_OSS_DIR="${XDG_CACHE_HOME:-${HOME}/.cache}/fdai-code-security/oss-corpus"
if [ -d "${DEFAULT_OSS_DIR}" ]; then
  echo "==> [4g/11] Real-World External 6-Ecosystem OSS Corpus Blind Audit (${DEFAULT_OSS_DIR})"
  "${BIN}" bench --oss-dir "${DEFAULT_OSS_DIR}"
fi

echo "==> [5/8] CycloneDX 1.5, SPDX 2.3, OpenVEX 0.2.0 & Attestation Validation"
TMP_CDX="$(mktemp /tmp/fdai-sbom-XXXXXX.cdx.json)"
TMP_SPDX="$(mktemp /tmp/fdai-sbom-XXXXXX.spdx.json)"
TMP_VEX="$(mktemp /tmp/fdai-vex-XXXXXX.openvex.json)"
TMP_ATT="$(mktemp /tmp/fdai-att-XXXXXX.json)"
trap 'rm -f "${TMP_CDX}" "${TMP_SPDX}" "${TMP_VEX}" "${TMP_ATT}"' EXIT
"${BIN}" scan --sca --sbom-out "${TMP_CDX}" --sbom-format cyclonedx --vex-out "${TMP_VEX}" --attestation-out "${TMP_ATT}" -- "${REPO_ROOT}/tools/fdai-code-analyzer" >/dev/null
"${BIN}" sbom-validate "${TMP_CDX}"
"${BIN}" sbom-validate "${TMP_VEX}"
head -n 12 "${TMP_ATT}"
"${BIN}" scan --sca --sbom-out "${TMP_SPDX}" --sbom-format spdx -- "${REPO_ROOT}/tools/fdai-code-analyzer" >/dev/null
"${BIN}" sbom-validate "${TMP_SPDX}"

echo "==> [6/6] JUnit XML CI/CD Export Smoke Check"
"${BIN}" scan --format junit -- "${REPO_ROOT}/tools/fdai-code-analyzer/crates/analyzer-edb/src" | head -n 5
