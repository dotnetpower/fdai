# Agent Operational ownership and Ownership handover implementation ledger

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
| Ownership schema, resolver, and pantheon parity | implemented | `services/core-control-plane/src/fdai/core/stewardship/`; `services/core-control-plane/tests/core/stewardship/test_resolver.py`; `test_pantheon_parity.py`; `uv run pytest -q --no-cov services/core-control-plane/tests/core/stewardship` (71 passed) | Schema v1 remains readable, schema v2 preserves ordered duties, and invalid or incomplete mappings fail closed. |
| Schema v2 migration | implemented | `scripts/governance/migrate-stewardship-v2.py`; `services/core-control-plane/tests/core/stewardship/test_migration.py` | Migration renders a reviewable candidate and doesn't edit the active map in place. |
| Coverage, escalation, and notification primitives | implemented | `services/core-control-plane/src/fdai/core/stewardship/coverage.py`; `escalation.py`; `notify.py`; focused stewardship suite (71 passed) | These deterministic primitives compute findings and recipients. Runtime scheduling and delivery belong to the lifecycle owner document. |
| Grounded ownership handover bootstrap | implemented | `services/core-control-plane/src/fdai/core/stewardship/handover_bootstrap/`; `services/core-control-plane/tests/core/stewardship/handover_bootstrap/test_interpreter_binding.py`; focused stewardship suite | Strict structured assignment parsing and review-hold behavior exist. The `HandoverInterpreter` deployment seam is covered: an unbound deployment stays abstaining, a bound interpreter is consulted per document, and an ungrounded, low-confidence, or unresolved proposal never reaches an applied mapping. No adaptive interpreter ships upstream, so adaptive interpretation is not operationally available. |
| Generic upstream handover map | implemented | `config/agent-stewardship.yaml`; `bash scripts/governance/check-stewardship.sh` (15 agents, 2 maintainers) | The tracked map intentionally uses placeholder identities and schema v1. It proves generic shape, not deployment readiness or live backup coverage. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-08-13 | implemented | Adopted the implementation ledger without reconstructing earlier provenance and bounded this document to schema, deterministic ownership primitives, migration, and handover bootstrap. | `current change`; ownership source and focused checks listed in the scope table. | Record deployment-specific schema v2 primary and backup coverage without placing tenant identities in the upstream repository. |
| 2026-08-15 | implemented | Added focused evidence for the `HandoverInterpreter` deployment seam covering the abstaining default, per-document consultation, and proposal gating. | `current change`; `services/core-control-plane/tests/core/stewardship/handover_bootstrap/test_interpreter_binding.py`; `pytest services/core-control-plane/tests/core/stewardship/handover_bootstrap/` (26 passed). | A concrete adaptive interpreter deployment binding and its runtime receipt remain open. |
| 2026-08-21 | implemented | Removed the per-agent domain-keyword classifier from handover extraction. The deterministic path now accepts only the explicit structured assignment form; other prose requires the grounded `HandoverInterpreter` or remains held. | `current change`; focused stewardship checks passed 20 cases and the semantic-routing guard reports no migrate paths. | A concrete adaptive interpreter deployment binding and its runtime receipt remain open. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |

### Remaining work

- [ ] Retain a governed deployment receipt showing schema v2, one live primary, and one distinct live backup or escalation subject for every non-autonomous agent while the upstream map remains customer-agnostic.
- [x] Focused evidence for the `HandoverInterpreter` deployment binding exists in `services/core-control-plane/tests/core/stewardship/handover_bootstrap/test_interpreter_binding.py`, covering the abstaining default, per-document consultation, grounding, confidence, identity, and never-applied behavior.
- [ ] Bind a concrete adaptive interpreter in a deployment and retain its governed runtime receipt before describing adaptive interpretation as operationally available.
