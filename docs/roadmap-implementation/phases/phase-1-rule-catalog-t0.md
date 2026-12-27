# Phase 1 - Rule Catalog and T0 Deterministic Engine implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Migrated implementation notes

> **Implementation status**: Authored rule, Rego, and remediation seeds; the ActionType catalog;
> T0 engine; OPA evaluator; control-loop orchestration; GitOps draft-PR adapter; Azure inventory
> snapshot/delta primitives; and frozen-scenario replay are implemented. This document's
> "shadow only" language is the phase boundary when P1 first lands, not the current mode of the
> whole runtime. The repository now also contains later-phase promotion, risk/HIL, and
> enforce-capable adapters. Production inventory and GitOps delivery require deployment-specific
> provider and credential bindings.
> Rego evaluation now pins the exact `data.<package>.deny` decision path, OPA version, source and
> normalized AST semantic digests, canonical input digest, and result digest. T0 retains receipts
> for both allow and deny outcomes in the audit hint; denied findings carry the same receipt.

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Catalog loaders, resource vocabulary, and ActionTypes | implemented | `services/core-control-plane/src/fdai/rule_catalog/schema/`; `rule-catalog/vocabulary/resource-types.yaml`; `rule-catalog/action-types/`; `uv run pytest -q --no-cov services/core-control-plane/tests/rule_catalog/test_rule_catalog.py services/core-control-plane/tests/rule_catalog/test_action_type_catalog.py services/core-control-plane/tests/rule_catalog/test_resource_type_registry.py` passed 120 cases | Resource, rule, policy, remediation, and ActionType references fail closed, and every shipped ActionType defaults to shadow. |
| Base authored rules, Rego, and remediation templates | implemented | `rule-catalog/catalog/`; `policies/`; `rule-catalog/remediation/`; `extensions/cost-governance/src/fdai_cost_governance/resources/`; `config/cost-governance-package-inventory.json`; focused package resource, inventory, and boundary checks | Phase 1 base owns the four non-cost historical seeds. The VMSS over-provisioning rule, policy, template, and ActionType binding have one active owner in the optional Cost Governance extension; package absence contributes no cost assets. |
| Collector, parser, and inert review handoff | implemented | `services/core-control-plane/src/fdai/rule_catalog/pipeline/{collect_cli,snapshot_mirror,review}.py`; `services/core-control-plane/src/fdai/delivery/rule_catalog_delivery.py`; focused collect, parser, mirror, review, and orchestration checks (`111 passed`) | Phase 1 supports four explicit parser families and returns typed unsupported outcomes for reserved parsers. Verified snapshots become content-addressed mirrors and no-authority review packages only. Phase 2 retains separate activation and rollback ownership. |
| T0 rule index, OPA evaluation, and exact receipts | implemented | `services/core-control-plane/src/fdai/core/tiers/t0_deterministic/`; `uv run pytest -q --no-cov services/core-control-plane/tests/core/tiers/t0_deterministic/test_engine.py services/core-control-plane/tests/core/tiers/t0_deterministic/test_index.py services/core-control-plane/tests/core/tiers/t0_deterministic/test_opa_evaluator.py` passed 47 cases | Deterministic ordering, exact policy entrypoints, bounded OPA execution, and digest-bound allow/deny receipts pass locally. Staging and production still require the OPA binary. |
| What-if and configuration-drift integration | implemented | `services/core-control-plane/src/fdai/core/control_loop/change_safety_evidence.py`; `_process.py`; `services/core-control-plane/src/fdai/core/executor/action_builder.py`; focused evidence, ActionBuilder, risk-ceiling, and control-loop checks (`174 passed`) | Out-of-band findings are preserved while missing, stale, conflicting, failed, future, mismatched, synthetic, or incomplete evidence holds before authorization and risk. Valid what-if count feeds the existing risk axis; dry-run prediction remains distinct from effect verification. |
| Shadow executor and GitOps adapter | implemented | `services/core-control-plane/src/fdai/core/executor/`; `services/core-control-plane/src/fdai/delivery/gitops_pr/`; `services/core-control-plane/tests/core/executor/test_executor.py`; `services/core-control-plane/tests/delivery/gitops_pr/test_adapter.py`; included in the 165-case executor, adapter, and pipeline command below | Local safeguards, idempotency, draft shadow labels, and terminal audit pass. Real publishing remains deployment-gated. |
| P1 control-loop orchestration | implemented | `services/core-control-plane/src/fdai/core/control_loop/`; `change_safety_evidence.py`; `_process.py`; `executor/action_builder.py`; focused Change Safety and control-loop tests (`61 passed`) | Event ingest, routing, T0, audited what-if and drift evidence, action build, shadow execution, and audit pass locally. Provider binding and exact-revision live evidence remain separate. |
| Change Safety out-of-band detection | implemented | `services/core-control-plane/src/fdai/core/verticals/change_safety/detector.py`; `services/core-control-plane/src/fdai/core/control_loop/_process.py`; `services/core-control-plane/src/fdai/composition/_helpers.py`; focused detector, metrics, control-loop, and risk checks (`193 passed`) | Phase 1 supports Azure Activity Log only. Declared unsupported kinds are explicit audited outcomes. Inventory freshness gates action authority after finding formation and cannot suppress findings or authorize stale-target execution. |
| Azure inventory full-scan and fallback seams | implemented | `services/core-control-plane/src/fdai/delivery/azure/inventory.py`; `services/core-control-plane/src/fdai/delivery/azure/arg_query.py`; `services/core-control-plane/src/fdai/delivery/azure/arm_inventory.py`; `services/core-control-plane/src/fdai/composition/wire_inventory.py`; `uv run pytest -q --no-cov services/core-control-plane/tests/delivery/azure/test_inventory.py services/core-control-plane/tests/delivery/azure/test_arg_query.py services/core-control-plane/tests/delivery/azure/test_arm_inventory.py` passed 25 cases | Provider-neutral full scan, ARG and ARM fallback, and composition pass locally. No production generation receipt is claimed. |
| Frozen scenario replay | implemented | `services/core-control-plane/tests/scenarios/test_v2026_07_replay.py`; `services/core-control-plane/tests/scenarios/manifests/v2026.07.json`; `uv run pytest -q --no-cov services/core-control-plane/tests/scenarios/test_v2026_07_replay.py` passed 16 cases | The shipped catalog replays through the real control loop. Constitutional capability coverage remains incomplete under issue #76. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-28 | in-progress | Re-scoped the Phase 1 live evidence under the #1541 observation-first decision. Issue #341 keeps the live inventory and observation evidence; GitOps draft-PR publication moves to an optional write add-on. | `current change`; owner decision recorded 2026-09-28 on #1541 and #341 | Retain the live inventory receipt and no-mutation observation; the GitOps add-on is needed only when a deployment selects it. |
| 2026-08-31 | implemented | Defined the Phase 1/2 collector boundary around the existing snapshot mirror and inert review package. Phase 1 never mutates the active catalog; Phase 2 owns reviewed shadow promotion and rollback. | `current change`; 111 focused collect, parser, snapshot-mirror, review, and orchestrator checks passed. | Bind live PR delivery separately before claiming operational validation. |
| 2026-08-31 | implemented | Reconciled the historical Phase 1 seed list with the implemented Cost Governance package boundary. VMSS over-provisioning remains extension-owned and base replay composes the package explicitly when needed. | `current change`; package resource, package inventory, and base import-boundary checks. | No remaining work for issue #338; later live package validation stays in the Cost Governance delivery ledger. |
| 2026-08-31 | implemented | Narrowed the Phase 1 out-of-band detector to its implemented Azure Activity Log source, added explicit audited unsupported-signal outcomes, and exposed the detector through the provider-neutral Container binding. Documented inventory freshness as an authority gate after finding formation. | `current change`; 193 focused detector, metrics, control-loop, and risk checks passed. | Add another signal only with an authoritative completeness/freshness contract and focused parity checks. |
| 2026-08-31 | implemented | Added the audited Change Safety pre-authority join after Action construction and before execution authorization and risk. Removed the success-shaped graph-derived count fallback; only current typed what-if evidence can populate the affected count. | `current change`; 45 focused evidence/ActionBuilder/risk checks plus 129 control-loop regression checks passed. | Bind an authoritative provider in deployment; unbound out-of-band actions remain held. |
| 2026-08-29 | in-progress | Replaced the placeholder scope row with bounded evidence-backed areas while preserving the migrated narrative note, then reran the current catalog, T0, executor/GitOps/control-loop, Change Safety, Azure inventory, and frozen replay slices. | `current change`; exact commands and outcomes are recorded in the corresponding scope rows: 120 catalog, 47 T0, 165 executor/GitOps/control-loop, 87 Change Safety, 25 Azure inventory, and 16 frozen replay cases passed. | Resolve the scope and integration issues below, then retain exact-revision live evidence before any validation claim. |
| 2026-08-24 | in-progress | Migrated the legacy status into the delegated ledger without reconstructing earlier provenance. | current change; preserved owner status from `docs/roadmap/phases/phase-1-rule-catalog-t0.md`. | Replace the legacy summary with bounded evidence-backed scope rows and observable exits. |
| 2026-09-12 | implemented | Removed the stale orchestration note after the accepted audited what-if and configuration-drift integration was verified in the current control loop. | `current change`; `test_change_safety_evidence.py` and `test_control_loop_e2e.py` (`61 passed`); issue #342 remains recorded complete. | Retain exact-revision provider and shadow GitOps evidence separately under issue #341. |
| 2026-09-12 | implemented | Corrected pre-authority freshness evaluation to use the injected control-loop clock after independent review found frozen replay could be judged against wall time. | `current change`; `core/control_loop/_process.py`; frozen detector, evidence, audit, and risk-handoff e2e regression plus focused evidence tests (`7 passed`). | Retain exact-revision provider and shadow GitOps evidence separately under issue #341. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-12-27 | in-progress | Corrected the design document after the move to Rust: Core evaluates the Rego policies and records shadow results; it opens no pull request. | `current change`; [design](../../roadmap/phases/phase-1-rule-catalog-t0.md); [`part2_forseti_evaluate_with_opa.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/part2_forseti_evaluate_with_opa.rs) | Collect shadow evidence in an operating environment. |

### Remaining work

- [x] Replace the migrated placeholder scope row with bounded rows and rerun the six focused local validation slices.
- [x] Reconcile the historical base-catalog seed list with optional Cost Governance ownership under [issue #338](https://github.com/dotnetpower/fdai/issues/338).
- [x] Decide and implement or defer collector snapshot promotion into the runtime catalog under [issue #340](https://github.com/dotnetpower/fdai/issues/340).
- [x] Bind what-if and configuration-drift evidence into one audited Phase 1 T0 path, or narrow the integration claim, under [issue #342](https://github.com/dotnetpower/fdai/issues/342).
- [x] Resolve the supported Change Safety signal set and inventory-before-verdict boundary under [issue #339](https://github.com/dotnetpower/fdai/issues/339).
- [ ] Complete constitutional capability-pack coverage under [issue #76](https://github.com/dotnetpower/fdai/issues/76).
- [ ] Retain exact-revision live Azure inventory evidence under
  [issue #341](https://github.com/dotnetpower/fdai/issues/341): a read-only inventory identity binding
  without secrets, one complete generation receipt with scope, freshness, coverage, and revision, and
  an independent observation that the run mutated no managed resource.
- [ ] Optional GitOps write add-on, split from #341 under the #1541 observation-first decision and
  without an active issue: bind the reviewed GitOps destination, produce one frozen-scenario draft
  shadow PR with exact rule and action labels and an append-only audit record, and prove no merge.
