# Implementation Compatibility Record (2026-07-06 Standard Set) implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Historical standard-set decisions R1, R2, R3, R6, and R7 | not-applicable | [Current reconciliation](../../roadmap/fork-and-sequencing/implementation-plan.md#current-implementation-reconciliation) and linked owner documents | These proposals were not adopted and don't define current runtime behavior. |
| Historical R4 shared projection proposal | not-applicable | [`projection.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/projection.rs), [Assurance Twin](../../roadmap/operations/assurance-twin.md), [Deployment Preflight](../../roadmap/deployment/deployment-preflight.md) | A shared protocol exists, but the two consumers retain different current abstractions. Their owner documents track implementation. |
| M1.2 starter probe compatibility set | implemented | [`test_probe_catalog.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/rule_catalog/test_probe_catalog.py), [`rule-catalog/probes/`](../../../rule-catalog/probes) | The focused test enforces exact bidirectional parity between the four identifiers below and the shipped catalog. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-08-19 | implemented | Adopted the implementation ledger without reconstructing earlier provenance, classified the rejected standard-set proposals as historical compatibility identifiers, and retained the tested M1.2 probe set. | `current change`; current owner documents and the focused catalog parity test listed above. | No implementation is owned by this historical record; active work remains in the linked owner documents. |
| 2026-11-30 | implemented | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | None for bounded workspace cutover; live operational validation remains separately governed. |

### Remaining work

- [x] No implementation remains in this historical record. Current owners track active work, and
  `test_probe_catalog.py` enforces the retained M1.2 compatibility set.
