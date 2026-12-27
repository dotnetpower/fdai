# Benchmark Adapters implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Migrated implementation notes

> **Implementation status:** Dormant. The independently packageable SDK and external driver
> packages remain implemented and focused-tested. The `EvaluationHost`, evaluation runtime entry
> points, focused host suite, and legacy compatibility facade were removed during the 2026-08-08
> service extraction and have no replacement in the current tree.

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Evaluation SDK package | implemented | `evaluation-sdk/src/fdai_evaluation_sdk/`; `evaluation-sdk/tests/`; evaluation-package CI job | Versioned contracts and runner lifecycle remain focused-tested and independently buildable while runtime integration is dormant. |
| FDAI evaluation host integration | deferred | Current-tree absence of `services/core-control-plane/src/fdai/evaluation/`; this document's [dormant-status decision](../../roadmap/interfaces/benchmark-adapters.md#dormant-status) | No public host, runtime entry point, or focused host suite exists. Reactivation requires a new reviewed implementation and evidence boundary. |
| SREGym driver package | implemented | `benchmarks/sregym/`; `benchmarks/sregym/tests/` | Adapter mechanics remain tested. No current FDAI host can run the adapter. |
| CyberGym package and independent shadow runner | implemented | `benchmarks/cybergym/`; `benchmarks/cybergym/tests/`; `scripts/benchmarking/run_cybergym.py` | Adapter mechanics remain tested, and the explicit repository shadow runner remains separate from FDAI host integration. |
| Evaluation dependency and boundary gates | implemented | Root `pyproject.toml`; `uv.lock`; `scripts/quality/architecture/check-evaluation-boundaries.py` | Runtime and root development dependencies omit the dormant packages; all-package CI preserves their isolated contracts and boundaries. |
| Governed live benchmark evidence | deferred | [Dormant status](../../roadmap/interfaces/benchmark-adapters.md#dormant-status) | No new live benchmark evidence is required while host integration remains dormant. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-08-14 | in-progress | Adopted the implementation ledger; earlier provenance was not reconstructed. | `current change`; package source, focused suites, and boundary checks listed in the scope table. | Retain governed readiness and benchmark-run evidence without raising execution authority. |
| 2026-08-21 | deferred | Corrected the stale active-host claim after service extraction had removed the host, runtime entry points, host tests, and compatibility facade. Removed the three dormant packages from the root `dev` dependency surface while retaining workspace package tests and builds. | `current change`; `pyproject.toml`; `uv.lock`; package READMEs; 68 package tests passed; lock check and all-package frozen sync passed. | Keep the integration dormant until a reviewed host design, focused host suite, and governed end-to-end evidence are approved together. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-10-13 | implemented | Kept the dormant SREGym OPA build aligned with Core and Cost Governance by disabling Go's experimental JSON v2 encoder. This preserves OPA's AST-object JSON output and changes no benchmark host availability or authority. | `current change`; shared Dockerfile parity test and exact pinned-Go container build evidence. | Keep benchmark host integration dormant until its separate reactivation criteria are met. |
| 2026-10-09 | implemented | Aligned the dormant SREGym OPA compiler and transitive-module pins with the repaired Core image profiles and made every override's embedded-version check explicit. | #2057; `benchmarks/sregym/Dockerfile`; three-recipe parity regressions. | Retain the isolated OPA builder result and exact-head CI; benchmark host integration remains dormant. |
| 2026-09-09 | implemented | Advanced the shared OPA `golang.org/x/crypto` override to `v0.56.0` across Core, Cost Governance, and SREGym after the image scanner reported two fixed denial-of-service vulnerabilities in `v0.55.0`. | `current change`; failed supply-chain run `34398041249`; focused three-image pin parity test; local Core OPA metadata and MEDIUM/HIGH/CRITICAL image scan passed. | Publish the exact images and retain a passing supply-chain receipt; benchmark host integration remains dormant. |
| 2026-12-27 | in-progress | Rewrote the owner document. The Rust drivers call the Console benchmark chat channel and act on the benchmark environment themselves; the evaluation SDK crate is an empty shell and the evaluation host doesn't exist. | `current change`; source reading of the files named in the owner document; no test was run | The items in the owner document. |

### Remaining work

- [x] Remove dormant SDK and benchmark packages from the root FDAI `dev` dependency surface while
  retaining independent workspace package tests and wheel builds.
- [ ] Before reactivation, implement a service-owned `EvaluationHost`, focused ingress, custody,
  attenuation, cleanup, and failure tests, an explicit runtime entry point, and one governed
  end-to-end receipt on the same reviewed revision.
- [ ] Keep conversational semantic regression under `eval/golden-dataset/`; do not route that
  corpus through this dormant host integration.
