# AKS Outbound Connector Deployment Proposals Implementation Ledger

This ledger tracks the documentation ownership split for [AKS Outbound Connector Deployment Proposals](../../roadmap/architecture/aks-outbound-connector-deployment-proposals.md).

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Documentation ownership | not-applicable | `current change`; `docs/roadmap/architecture/aks-outbound-connector-deployment-proposals.md` and its Korean pair; document-size and translation checks | This structural split changes no runtime behavior. |
| First informational publication | implemented | `kubernetes_connector_projection.py`, `postgres_notification_delivery.py`; `test_notification_dispatch_plan_missing.py` passed | Only the typed missing-plan condition permits first publication; it grants no installation authority. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-04 | implemented | Distinguish an absent first dispatch plan from corrupt plans and storage failures without weakening duplicate-delivery checks. | `current change`; #2917; focused missing-plan regression passed. | Existing installation and live delivery acceptance remain separate. |
| 2026-09-20 | not-applicable | Split one oversized roadmap owner into a focused bilingual companion without changing its contract. | `current change`; `docs/roadmap/architecture/aks-outbound-connector-deployment-proposals.md` and its Korean pair | No runtime implementation work is introduced by this split. |
| 2026-11-30 | implemented | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | None for bounded workspace cutover; live operational validation remains separately governed. |
| 2026-12-27 | in-progress | Rewrote the document against the Rust routes. Core recommends, configures, verifies, and renders on request. Automatic proposals, signed preflight receipts, the storage and artifact checks, the Console list, and the notification existed only in Python. | `current change`; source reading; no test was run | Decide whether a discovered private cluster should create a proposal that the Console shows. |

### Remaining work

- [x] Preserve the moved design content and pass the focused documentation gates.
