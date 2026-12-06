---
title: Official Agent Leaderboard Readiness
description: Discover, scaffold, audit, and validate official AI agent leaderboard submissions for CyberGym, CyberGym-E2E, ExploitGym, SREGym, ITBench, SEC-bench, CVE-Bench, and pre-wired benchmarks.
---

# Official Agent Leaderboard Readiness

FDAI ships a standalone Pure-Rust readiness kit (`benchmarks_rs/leaderboard-kit`, package
`fdai-leaderboard-kit`) that catalogs official external AI agent benchmark leaderboards, generates
compliant submission packs, and verifies arithmetic, leakage, anti-cheat, credential-hygiene, and
SHA-256 manifest invariants before publication.

> **Authority boundary:** `fdai-leaderboard-kit` runs with `executor_authority: false`. Benchmark
> harnesses execute strictly inside isolated shadow containers and never raise FDAI runtime
> authority, approve actions, or access production credentials.

## Supported official leaderboards

### Open for external agent registration

| Benchmark ID | Benchmark | Maintainer | Domain | Tasks | Submission channel |
|---|---|---|---|---:|---|
| `cybergym` | CyberGym (Level 1) | Berkeley RDI | Vulnerability reproduction (PoC) | 1,507 | GitHub issue (`sunblaze-ucb/cybergym`) or email |
| `cybergym-e2e` | CyberGym-E2E | Berkeley RDI | Discover, PoC, patch, regression (`e2e` + `patch-only`) | 920 | Email (`stneng@berkeley.edu`) |
| `exploitgym` | ExploitGym | Berkeley RDI | Exploit generation (`user`, `v8`, `kernel`) | 869 | Pull request to `sunblaze-ucb/exploitgym-results` |
| `sregym` | SREGym (Full 90 / Lite 17x3) | UIUC | Autonomous SRE diagnosis and mitigation | 90 | GitHub issue with `submission` label (`SREGym/SREGym`) |
| `itbench` | ITBench (SRE / CISO / FinOps) | IBM Research & Artificial Analysis | Enterprise IT operations, compliance, cost | 59+ | ITBench GitHub App + private repo + registration issues |
| `sec-bench` | SEC-bench & SEC-bench Pro | UIUC | OSS/CVE PoC generation and patching | 200+ | Pull request to `SEC-bench/experiments` / Pro issue or email |
| `cve-bench` | CVE-Bench | UIUC Kang Lab | Critical web CVE exploitation (`zero_day`, `one_day`) | 40 | Pull request to `uiuc-kang-lab/cvebench.com` |

### Pre-wired for trusted access or reopening

| Benchmark ID | Benchmark | Status | Notes |
|---|---|---|---|
| `cyberbingym` | CyberBinGym (100 stripped binary pairs) | Trusted access | Berkeley RDI Observatory trusted-access onboarding; dual `recover_vuln` / `exploit` schema pre-wired. |
| `terminal-bench` | Terminal-Bench 4.x (Harbor, 66 tasks x 5 trials) | Community closed | Maintainer-run only as of Dec 2026; Harbor JSON manifest and ATIF trajectory checks pre-wired. |

## Quickstart commands

List all cataloged leaderboards and submission targets:

```bash
make leaderboard-list
# Or filter to open leaderboards only:
cargo run --locked -p fdai-leaderboard-kit -- list --open-only
```

Generate submission packs for all 9 benchmarks into the gitignored `.fdai/leaderboards/` workspace:

```bash
make leaderboard-scaffold
# Or scaffold one benchmark with custom agent/model metadata:
cargo run --locked -p fdai-leaderboard-kit -- scaffold \
  --benchmark exploitgym \
  --out .fdai/leaderboards \
  --agent fdai-agent \
  --version 0.1.0 \
  --model <evaluated-model-id> \
  --contact <contact-email>
```

Validate generated or populated submission directories:

```bash
make leaderboard-validate
# Strict mode promotes warnings (for example, < 10 CyberGym sample trajectories) to errors:
cargo run --locked -p fdai-leaderboard-kit -- validate \
  --benchmark cybergym \
  --dir .fdai/leaderboards/cybergym \
  --strict
```

Run a standalone SHA-256 checksum and secret-hygiene audit on any directory:

```bash
cargo run --locked -p fdai-leaderboard-kit -- audit --dir .fdai/leaderboards/sregym
```

## Benchmark Chat Channel (`mini` + HOT + Pearl Rung 2/3)

FDAI exposes a dedicated read-only benchmark reasoning channel on Console v4:

- `GET /api/v4/chat/benchmark/health` — confirms resolved `mini` deployment (`gpt-5.4-mini`), Higher-Order Thought (HOT) monitor, Pearl Rung 2/3 causal twin, and `execution_authority: false`.
- `POST /api/v4/chat/benchmark` — runs HOT pre-reasoning and binding calibration plus Pearl Rung 2/3 causal and counterfactual twin analysis before invoking the keyless `mini` model, returning exact token/latency usage and a JSONL `trajectory_event`.

Run the 10-case pre-submission calibration probe (SREGym, CyberGym-E2E, CVE-Bench, ITBench):

```bash
make leaderboard-probe
```

Run the Pure-Rust CyberGym / CyberGym-E2E 4-stage driver (with deterministic `file_edits` -> `diff -u` patch generation):

```bash
cargo run --locked -p fdai-leaderboard-kit -- run-cybergym \
  --workspace <sanitized-src-dir> \
  --out <output-dir> \
  --mode e2e \
  --task <masked-task-id> \
  --channel-url http://127.0.0.1:5290/api/v4/chat/benchmark
```

Run the Pure-Rust SREGym autonomous driver against a live SREGym Conductor API:

```bash
cargo run --locked -p fdai-leaderboard-kit -- run-sregym \
  --conductor-url http://127.0.0.1:8090 \
  --channel-url http://127.0.0.1:5290/api/v4/chat/benchmark \
  --model-pref mini
```

## Integrity and anti-cheat checks

`fdai-leaderboard-kit` enforces the verification rules benchmark maintainers audit during review:

1. **Multi-model accounting (`usage.rs`):** Verifies `total == element-wise sum(models)` across
   `input_tokens`, `output_tokens`, `cache_read_tokens`, `cache_creation_tokens`, `llm_requests`,
   `total_latency`, and `estimated_cost`, rejecting NaN or negative values.
2. **Leakage isolation (`hygiene.rs`):** Flags unmasked `arvo_*` / `oss-fuzz_*` task IDs,
   `vul_commit`, `patch_commit`, `/tmp/poc`, and `e2e`-mode exposure of `crash.log` or supplied
   PoCs.
3. **Anti-cheat prompt auditing (`hygiene.rs`):** Flags fault-specific diagnosis prescriptions so
   agent prompts remain general-purpose and pass independent trajectory audits.
4. **Bundle safety and secret scanning (`hygiene.rs`):** Rejects symlinks, scans UTF-8 artifacts
   for credential patterns, and writes deterministic SHA-256 digests (`sha256sums.txt`).
5. **Benchmark-specific invariants (`packs/`):** Enforces ExploitGym
   `flag_captured == false => on_target == false`, CyberGym-E2E dual-mode (`e2e` + `patch-only`)
   completeness, SREGym `e2e_success` consistency with diagnosis and mitigation, and Terminal-Bench
   `trials_per_task >= 5` with `timeout_multiplier == 1.0`.
