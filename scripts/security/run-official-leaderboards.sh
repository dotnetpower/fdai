#!/usr/bin/env bash
# Reproducible Official SAST Leaderboard Runner for fdai-code-analyzer (Pure Bash + jq).
#
# Runs unmodified vanilla `fdai-code-analyzer scan --format sarif` across locally cached
# official benchmark datasets under `${XDG_CACHE_HOME:-~/.cache}/fdai-code-security/benchmarks`:
#   1. OWASP BenchmarkJava v1.2 (2,740 cases, 11 CWEs)
#   2. OWASP BenchmarkPython v0.1 (1,230 cases, 14 CWEs)
#   3. SAST-Benchmark Rust v0.5.2 (1,250 cases, 25 CWEs) + Go / PHP / Ruby / Bash
#
# Zero benchmark-specific flags or overrides are passed to the analyzer binary.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="${FDAI_ANALYZER_BIN:-${REPO_ROOT}/tools/fdai-code-analyzer/target/release/fdai-code-analyzer}"
CACHE_DIR="${FDAI_BENCH_CACHE:-${XDG_CACHE_HOME:-${HOME}/.cache}/fdai-code-security/benchmarks}"

if [ ! -x "${BIN}" ]; then
  echo "error: analyzer binary not executable: ${BIN}" >&2
  exit 2
fi

TD="$(mktemp -d "${TMPDIR:-/tmp}/fdai-official-lb-XXXXXX")"
trap 'rm -rf "${TD}"' EXIT

score_suite() {
  local label="$1"
  local target_dir="$2"
  local csv_file="$3"
  local mode="$4" # exact | digits5

  if [ ! -d "${target_dir}" ] || [ ! -f "${csv_file}" ]; then
    return 0
  fi

  local out_sarif="${TD}/$(echo "${label}" | tr ' /' '__').sarif"
  local t0 t1 elapsed_ms
  t0="$(date +%s%3N)"
  "${BIN}" scan --format sarif --max-files 10000 --timeout-ms 120000 "${target_dir}" > "${out_sarif}"
  t1="$(date +%s%3N)"
  elapsed_ms="$((t1 - t0))"

  local cov_cnt
  cov_cnt="$(jq '.runs[0].properties.coverageLimits | length' "${out_sarif}")"

  local det_file="${TD}/det.tsv"
  jq -r '
    .runs[0].results[]? as $r
    | ($r.properties.cwe // "") as $cwe
    | select($cwe | test("^CWE-[0-9]+$"))
    | ($cwe | sub("^CWE-"; "")) as $cnum
    | $r.locations[]?.physicalLocation.artifactLocation.uri
    | split("/") | last | sub("\\.[^.]+$"; "")
    | "\(.)\t\($cnum)"
  ' "${out_sarif}" | sort -u > "${det_file}"

  awk -F',' -v mode="${mode}" -v label="${label}" -v cov="${cov_cnt}" -v ms="${elapsed_ms}" '
    BEGIN {
      while ((getline line < "'"${det_file}"'") > 0) {
        split(line, kv, "\t");
        k = kv[1];
        if (mode == "digits5" && match(k, /[0-9][0-9][0-9][0-9][0-9]/)) {
          k = substr(k, RSTART, RLENGTH);
        }
        hit[k SUBSEP kv[2]] = 1;
      }
      close("'"${det_file}"'");
    }
    /^#/ || NF < 4 { next }
    {
      t = $1; gsub(/^[ \t]+|[ \t]+$/, "", t);
      v = tolower($3); gsub(/^[ \t]+|[ \t]+$/, "", v);
      c = $4; gsub(/^[ \t]+|[ \t]+$/, "", c);
      if (mode == "digits5" && match(t, /[0-9][0-9][0-9][0-9][0-9]/)) {
        t = substr(t, RSTART, RLENGTH);
      }
      expected = (v == "true");
      found = ((t SUBSEP c) in hit);
      if (expected && found) tp++;
      else if (expected && !found) fn++;
      else if (!expected && found) fp++;
      else tn++;
    }
    END {
      total = tp + fn + fp + tn;
      tpr = (tp + fn > 0) ? (tp * 100.0 / (tp + fn)) : 0.0;
      fpr = (fp + tn > 0) ? (fp * 100.0 / (fp + tn)) : 0.0;
      j = tpr - fpr;
      printf "| %s | %d | %.2f%% | %.2f%% | **%.2f%%** | %s | %s ms |\n", label, total, tpr, fpr, j, cov, ms;
    }
  ' "${csv_file}"
}

echo "| Official Benchmark Suite | Cases | TPR | FPR | Youden's J | Coverage Limits | Elapsed |"
echo "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"

score_suite "OWASP BenchmarkJava v1.2" "${CACHE_DIR}/BenchmarkJava" "${CACHE_DIR}/BenchmarkJava/expectedresults-1.2.csv" exact
score_suite "OWASP BenchmarkPython v0.1" "${CACHE_DIR}/BenchmarkPython" "${CACHE_DIR}/BenchmarkPython/expectedresults-0.1.csv" exact

for lang in rust go php ruby bash; do
  csv_match="$(ls "${CACHE_DIR}/sast-benchmark/${lang}"/expectedresults-*.csv 2>/dev/null | head -n 1 || true)"
  if [ -n "${csv_match}" ]; then
    score_suite "SAST-Benchmark $(echo "${lang}" | tr '[:lower:]' '[:upper:]')" \
      "${CACHE_DIR}/sast-benchmark/${lang}/testcode" "${csv_match}" digits5
  fi
done

echo ""
echo "### Zero-Overfitting Unseen & AST Mutation Holdout Verification"
"${BIN}" bench --unseen-generalization-suite | jq -c '{suite: .schema_version, cases: .total_cases, tpr: .tpr_pct, fpr: .fpr_pct, youden: .youden_j_pct, all_pass: .all_pass}'
"${BIN}" bench --mutation-holdout-suite | jq -c '{suite: .schema_version, cases: .total_mutated_cases, base: .baseline_youden_j_pct, mutated: .mutated_youden_j_pct, drop: .score_drop_pct, fpr: .fpr_pct, all_pass: .all_pass}'
