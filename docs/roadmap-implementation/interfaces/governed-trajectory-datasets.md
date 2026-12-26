# Governed Trajectory Datasets implementation ledger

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
| Envelope and projection | implemented | `services/core-control-plane/src/fdai/core/trajectory/`; `services/core-control-plane/tests/core/trajectory/` | Focused tests cover bounded records, projection, version policy, retention decisions, and authorization-before-read. |
| Scanning, export, and offline validation | implemented | `services/core-control-plane/src/fdai/core/trajectory/scanning.py`; `validation.py`; `services/core-control-plane/src/fdai/delivery/trajectory/exporter.py`; `services/core-control-plane/tests/core/trajectory/test_export_and_validation.py` | Focused tests cover scanner findings without echoing the matched value, quarantine with no published artifact, cancellation cleanup, purpose and scope mismatch, record, manifest, and dataset checksums, and judge-only replay order and source mapping. Generated artifacts stay untracked through `.gitignore`. |
| Metadata persistence, retention, and Owner-only read routes | implemented | trajectory migrations; `services/core-control-plane/src/fdai/delivery/persistence/postgres_trajectory.py`; `services/core-control-plane/tests/persistence/test_postgres_trajectory.py`; `services/operator-service/src/fdai_operator_service/families/workflow/`; `services/operator-service/tests/test_operator_workflow_family.py` | The PostgreSQL adapter enforces exact duplicate metadata, scope-bound reads, due ordering, monotonic legal holds, a durable `deleting` claim, late-hold rejection, retryable artifact or tombstone failure, and a live downgrade guard. Governed runtime custody and deletion evidence remains open. |
| Offline CLI validation | implemented | `packages/deployment-cli/src/fdai_deployment_cli/trajectory_cli.py`; `packages/deployment-cli/src/fdai_deployment_cli/cli_parser.py`; `packages/deployment-cli/tests/test_trajectory_cli.py` (`5 passed`) | `fdaictl trajectory validate` verifies dataset JSONL record checksums, manifest integrity, purpose and `access-scope` (`principal_scope_digest`) bindings, forbidden payload keys, and canonical judge-only replay ordering offline without granting training or promotion authority. |
| Reviewed Norns intake | implemented | `services/core-control-plane/src/fdai/agents/norns.py`; `services/core-control-plane/tests/agents/test_norns_trajectory.py` | Norns accepts only `ReviewedTrajectoryDataset`, deduplicates by digest, and receives no raw record or automatic training authority. |
| Operational artifact custody and deletion | in-progress | `services/core-control-plane/src/fdai/core/trajectory/datasets.py`; `services/core-control-plane/src/fdai/delivery/trajectory/service.py` | Retention and cleanup behavior exist in code, but no governed runtime receipt proves end-to-end artifact deletion, legal-hold preservation, and retry after provider failure. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-05 | implemented | Expanded unit test coverage across `fdai.core.assurance_twin.{graph_learning,graph_model_registry,trajectory_ledger,typed_proposal,prediction_evidence}` to 100.00% branch coverage without changing trajectory export, retention, or review authority. | `current change`; `test_state_trajectory.py`, `test_graph_learning.py`, `test_model_registry.py`, `test_typed_proposal_review.py` (`70 passed`, 100.00% branch coverage). | Governed end-to-end runtime artifact custody and deletion evidence remains open. |
| 2026-08-14 | in-progress | Adopted the implementation ledger; earlier provenance was not reconstructed. | `current change`; current source and focused checks listed in the scope table. | Close the PostgreSQL, packaged CLI, and governed artifact-custody evidence below. |
| 2026-08-14 | implemented | Added the missing PostgreSQL trajectory metadata adapter and proved retention semantics against a live database. | `current change`; `test_postgres_trajectory.py` passed three cases with zero skips against a disposable supported database. | Add focused export and packaged CLI checks, then retain governed artifact-custody evidence. |
| 2026-08-14 | implemented | Hardened retention with a durable `deleting` claim and idempotent crash recovery before tombstone. | `current change`; focused core, PostgreSQL, and migration checks passed 186 cases. | Retain governed artifact-custody evidence over the same claim protocol. |
| 2026-08-14 | implemented | Blocked schema downgrade while any external deletion claim is active instead of guessing an unsafe completed state. | `current change`; focused Core, PostgreSQL, and migration checks passed 187 cases. | Reconcile active claims before an intentional downgrade. |
| 2026-08-14 | implemented | Executed the exact migration downgrade guard against an active PostgreSQL deletion claim and verified SQLSTATE `55000`. | `current change`; focused Core, PostgreSQL, and migration checks passed 188 cases. | Keep the guard in the migration-focused validation lane. |
| 2026-08-15 | implemented | Added focused exporter, scanner, quarantine, checksum, offline-validation, and judge-only replay checks over generated JSONL and manifest artifacts. | `current change`; `services/core-control-plane/tests/core/trajectory/test_export_and_validation.py`; `pytest services/core-control-plane/tests/core/trajectory/test_export_and_validation.py` (19 passed). | The packaged offline CLI command and governed runtime custody evidence remain open. |
| 2026-11-01 | implemented | Added the packaged `fdaictl trajectory validate` offline CLI command and parser registration, verifying dataset JSONL and manifest checksums, purpose and access-scope bindings, forbidden payload keys, and canonical replay order; migrated the owner status to this authoritative ledger. | `current change`; `packages/deployment-cli/src/fdai_deployment_cli/trajectory_cli.py`; `packages/deployment-cli/src/fdai_deployment_cli/cli_parser.py`; `packages/deployment-cli/tests/test_trajectory_cli.py`; `uv run pytest -q --no-cov packages/deployment-cli/tests/test_trajectory_cli.py` (`5 passed`). | Governed end-to-end runtime artifact custody and deletion evidence remains open. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [x] Run the focused PostgreSQL trajectory suite against the supported local database with no skips, including legal-hold compare-and-set, retryable deletion failure, and live downgrade guard coverage.
- [x] Focused exporter, scanner, quarantine, checksum, offline-validation, and judge-only replay checks exist in `services/core-control-plane/tests/core/trajectory/test_export_and_validation.py`, and `.gitignore` keeps every generated export, manifest, and partial artifact outside source control.
- [x] Implement and pass a packaged `fdaictl trajectory validate` check over generated JSONL and manifest artifacts, including purpose and access-scope mismatch cases (`packages/deployment-cli/tests/test_trajectory_cli.py`: `5 passed`).
- [ ] Record a governed end-to-end receipt that exports, validates, reviews, retains, and deletes one dataset while proving that legal hold blocks deletion and no raw record reaches Norns.
