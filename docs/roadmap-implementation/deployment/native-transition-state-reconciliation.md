# Native transition state reconciliation implementation

This ledger tracks the bounded reconciliation implementation owned by
[Native transition state reconciliation](../../roadmap/deployment/native-transition-state-reconciliation.md).

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

The implementation covers Hub approval, Agent state locking, immutable receipt verification,
canonical state replacement, rollback backup, audited submission, exact retry, and planning
resumption. It does not authorize general state repair.

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Hub approval and completion | implemented | Focused API/store tests | Exact installation row lock |
| Agent atomic reconciliation | implemented | Advancing-clock, restart, rollback and retry tests | Current state only |
| Dual canonical receipt validation | implemented | Exact retained live receipt fixture plus digest, timestamp, field, restart and retry regressions | Immutable and regenerated receipt digests stay independently verified |
| Legacy precision bounds | implemented | Exact millisecond/full-precision canonical digest regressions | Positive delta no greater than one millisecond |
| Legacy artifact inventory compatibility | implemented | Exact retained live fixture; duplicate, order, wrong-digest, strict-target and retry regressions | Legacy source bytes and digest remain unchanged; the target is uniquely sorted |
| Expired unconsumed approval renewal | implemented | Hub API/store and Agent CLI tests plus isolated PostgreSQL expiry, retry, changed-evidence and row-lock concurrency cases | Only request identity and bounded timing can change; each expired approval has at most one successor |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-27 | implemented | Accepted the Hub's RFC 3339 `Z` reserialization only after verifying the immutable receipt's original `+00:00` digest and identical UTC instant. | Focused 65 passed; PostgreSQL retry 2 passed. | Deliver and rerun live reconciliation. |
| 2026-10-27 | implemented | Added bounded legacy transition state reconciliation without changing immutable transition receipts. | Focused tests 116 passed; PostgreSQL cohort 16 passed; strict mypy, Ruff and repository gates passed. | Deliver and verify the live reconciliation and subsequent Plan admission. |
| 2026-10-27 | implemented | Corrected reconciliation for an immutable full-precision receipt whose embedded state digest is millisecond-canonical while the audited Hub completion binds the regenerated full-precision receipt. | Current change; focused Agent, Hub and deployment CLI tests: 53 passed; isolated PostgreSQL reconciliation cohort: 20 passed; strict source mypy, Ruff, design-route, roadmap, translation, punctuation, and Hangul gates passed. | Deliver and verify the live reconciliation and subsequent Plan admission. |
| 2026-10-27 | implemented | Added a reconciliation-only legacy reported-state contract that preserves artifact order and duplicates, validates the stored digest, compares legacy inventories as multisets, and derives a strict uniquely sorted target without mutating the source digest. | Current change; deployment CLI contract tests: 6 passed; Agent reconciliation tests: 15 passed; Hub PostgreSQL reconciliation tests: 22 passed; strict source mypy and Ruff passed. | Deliver and verify the live reconciliation and subsequent Plan admission. |
| 2026-10-27 | implemented | Added bounded renewal for an expired, audited and unconsumed reconciliation approval, with exact evidence/identity/state continuity, one-successor audit linkage and Agent CLI preparation. | Current change; focused contract/Agent/Hub tests: 77 passed, 2 skipped; isolated PostgreSQL renewal cohort: 21 passed, 1 SQLite-only concurrency skip; strict source mypy and Ruff passed. | Deliver and verify the live reconciliation and subsequent Plan admission. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [ ] Record one successful live reconciliation and the first admitted Plan that uses the reconciled
  source-state digest.
