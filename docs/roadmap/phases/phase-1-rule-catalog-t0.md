---
title: Phase 1 - Rule Catalog and T0 Deterministic Engine
---
# Phase 1 - Rule Catalog and T0 Deterministic Engine

> **Pure-Rust workspace cutover:** Per [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover.md), the T0 deterministic engine and Rule Catalog pipeline run in `crates/core/fdai-domain-core/` and `services_rs/core-control-plane/` over `rule-catalog/` and `policies/`.

**Goal**: stand up the deterministic core (T0) that resolves the majority of events without any
LLM, and deliver the first autonomous vertical - Change Safety - entirely in **shadow mode**
(judge and log, never execute). This phase builds coverage and measurement, not enforcement;
promotion to enforce is out of scope and belongs to
[phase-2-quality-and-t1.md](phase-2-quality-and-t1.md).

This phase implements the T0 tier and rule catalog defined in
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md),
under the safety and coding rules in
[coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)
and the customer-agnostic scope in
[generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md).
It consumes the telemetry, baseline, and identity/policy unblocking delivered by
[phase-0-instrumentation.md](phase-0-instrumentation.md) and feeds
[phase-2-quality-and-t1.md](phase-2-quality-and-t1.md).

## Scope

- **In scope**: rule-catalog schema and collectors, the T0 deterministic engine (policy-as-code
  + what-if + drift), shadow-mode remediation-PR generation, and out-of-band change detection
  for Change Safety.
- **Out of scope**: any enforce-mode execution, auto-revert, the T1/T2 tiers, the LLM quality
  gate, and the continuous rule-update pipeline - all deferred to Phase 2.

## Deliverables

- **Rule catalog** (catalog-as-code) with a normalized, CSP-neutral schema and multi-source
  collectors that map each source into that schema. The first authored rules ship under
  [`rule-catalog/catalog/`](../../../rule-catalog/catalog) - one YAML per rule id, each
  exercising exactly one ActionType via the required `remediates` field:
  `object-storage.public-access.deny`, `object-storage.owner-tag.required`,
  `secret-store.rotation-overdue`, `sql-database.tde-required`. The VMSS cost rule
  `compute.vm-scale-set.over-provisioned`, its Rego policy, remediation template, and
  `remediate.right-size` binding are owned by the optional Cost Governance extension. Phase 1 base
  replay composes that package explicitly when cost behavior is in scope; absence or disablement of
  the package contributes no cost assets. The loader
  [`services/core-control-plane/src/fdai/rule_catalog/schema/rule.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/rule.rs)
  cross-checks every rule's `remediates` / `alternatives` against the ActionType catalog,
  `resource_type` against the CSP-neutral vocabulary, **and** - when a `policies_root` is
  supplied - every `check_logic.reference` that starts with `policies/` against a Rego file
  that exists on disk at load time (fail-closed).
- **Authored Rego policies** - the four base rules above ship with their `check_logic.reference`
  Rego bodies under [`policies/`](../../../policies) (one folder per resource-type family):
  `policies/object_storage/{public_access,owner_tag_required}.rego`,
  `policies/secret_store/rotation_overdue.rego`,
  `policies/sql_database/tde_required.rego`. Every module exports a
  `default deny := false` + `deny if { ... }` entrypoint and reads
  `input.parameters.<name>` with an authored default so per-assignment
  overrides ([rule-governance.md](../rules-and-detection/rule-governance.md)) flow through
  without editing the rule.

The first design retained the historical VMSS seed in the base list while implementation moved the
same asset tuple into the extension. Keeping both claims would create duplicate ownership or make
an optional vertical a hidden Phase 1 prerequisite. The revised design preserves the implemented
package boundary and requires explicit package composition for cost replay.
- **Canonical `resource_type` vocabulary** - [`rule-catalog/vocabulary/resource-types.yaml`](../../../rule-catalog/vocabulary/resource-types.yaml)
  enumerates the initial CSP-neutral identifier set covering the three verticals; loader +
  JSON Schema in `services_rs/core-control-plane/src/rule_catalog/schema/`.
- **Initial ActionType catalog** - five shadow-mode `ActionType` instances under
  [`rule-catalog/action-types/`](../../../rule-catalog/action-types): `remediate.disable-public-access`,
  `remediate.tag-add`, `remediate.right-size`, `remediate.rotate-secret`, `remediate.enable-tde`.
  Each declares `default_mode: shadow` + a measurable `promotion_gate`; the loader enforces the
  shadow-first invariant at load-time so an accidental `default_mode: enforce` cannot ship.
- **T0 deterministic engine**: policy-as-code gate (OPA/Rego) + what-if (dry-run) + drift
  detection, emitting a verdict and the citing rule ids for every event.
  Pre-authority evidence uses the control loop's injected clock, so frozen replay evaluates
  freshness on the same timeline as action creation and audit instead of the host wall clock.
  [`services/core-control-plane/src/fdai/core/tiers/t0_deterministic/`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/tiers/t0_deterministic)
  ships a `RuleIndex` keyed on `resource_type` (severity-desc ordered), a `T0Engine`
  orchestrator, and a `PolicyEvaluator` DI seam. Two evaluators land in P1:
  the fail-closed `AbstainEvaluator` (fallback when OPA is not installed) and
  [`OpaRegoEvaluator`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/tiers/t0_deterministic/opa_evaluator.rs)
  - a subprocess-backed adapter that shells out to `opa eval --stdin-input --format json`
  under a bounded timeout, queries `data.fdai.<derived-path>`, and interprets
  `deny` + `deny_reason`. Fail-fast on missing binary; fail-close per rule on timeout,
  non-zero exit, or non-JSON output so one broken policy cannot silence the catalog. CI
  installs a checksum-pinned OPA build ([`.github/workflows/ci.yml`](../../../.github/workflows/ci.yml)).
- **Shadow remediation-PR** path via the GitOps delivery adapter (generated but not merged).
  Five Terraform patch templates ship under
  [`rule-catalog/remediation/`](../../../rule-catalog/remediation), one per shipped
  rule; the loader cross-checks that every `remediation.template_ref` exists on disk
  at load time (fail-closed, symmetric to the `check_logic.reference` gate). The
  executor
  ([`services/core-control-plane/src/fdai/core/executor/`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/executor))
  enforces every safety invariant on the way out:
  per-resource serialization via `ResourceLockManager`, in-process dedup by
  `Action.idempotency_key`, blast-radius caps (`ExecutorConfig.max_affected_resources` /
  `max_rate_per_minute`), shadow-only mode invariant (an `enforce`-mode Action is
  rejected without any mutation), and an append-only audit entry on every terminal
  path - `PUBLISHED` / `ALREADY_EXISTED` / `ABSTAINED_BLAST_RADIUS` /
  `ABSTAINED_RENDER_ERROR` / `REJECTED_MODE` / `REJECTED_INVARIANT`. The delivery
  layer ships
  [`GitOpsPrAdapter`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/gitops_pr/adapter.rs), a
  GitHub REST implementation of the CSP-neutral
  [`RemediationPrPublisher`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/remediation_pr.rs)
  Protocol - Bearer-authed, probes for an existing open PR before writing,
  creates a shadow branch + commits the patch via the Contents API, opens the PR as
  a **draft** with the `shadow` label + `rule:<id>` + `action:<type>`. It never merges
  and never removes the `shadow` label; those paths are Phase 2 promotion territory.
- **Pipeline orchestrator** -
  [`ControlLoop`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/control_loop/orchestrator.rs) wires the P1 stages
  end-to-end: [`EventIngest`](../../../crates/core/fdai-domain-core/src/)
  (normalize + dedup by `idempotency_key`) →
  [`TrustRouter`](../../../crates/core/fdai-domain-core/src/) (route to T0
  when a rule matches the event's `resource_type`, otherwise abstain) → `T0Engine` →
  [`ActionBuilder`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/executor/action_builder.rs) (Finding
  → `Action` with the safety invariants derived from the ActionType) → `ShadowExecutor`.
  Every terminal outcome (`DEDUPED` / `ABSTAINED_ROUTING` / `ABSTAINED_T0` / `EXECUTED`
  / `ABSTAINED_ACTION_BUILD`) writes an append-only audit record; the shipped rules +
  Rego + IaC templates fire end-to-end in
  [`services/core-control-plane/tests/pipeline/test_control_loop_e2e.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/pipeline/test_control_loop_e2e.py)
  under real OPA (skipped gracefully when `opa` is absent).
- **Out-of-band change detection** for console/manual changes, with an explicit
  false-positive-suppression strategy.
- **Inventory adapter (Azure)** - the Azure implementation of the
  [inventory contract](../architecture/csp-neutrality.md#5-inventory-contract---resource-graph): an initial
  **parallelized full-scan** against Azure Resource Graph (sharded by `resource_type` with
  bounded concurrency) plus an **Activity-Log-driven delta** consumed off the event bus.
  Populates `ontology_resource` + `ontology_link` (`contains`, `attached_to`, `depends_on`) so
  T0 can cite CSP-neutral resource ids and the risk-gate can compute a real blast radius over
  the graph. The Protocol scaffold ships in
  [`services/core-control-plane/src/fdai/shared/providers/inventory.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/inventory.rs);
  the Azure adapter in
  [`services/core-control-plane/src/fdai/delivery/azure/inventory.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/inventory.rs)
  provides the bounded-concurrency parallel-shard structure, the `final=True`
  atomic-promote fence, and the idempotent-upsert dedup pre-condition; the real
  Kusto-over-ARG REST wiring lives beside it in
  [`services/core-control-plane/src/fdai/delivery/azure/arg_query.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/arg_query.rs)
  as an `AzureArgQueryFactory` that resolves the CSP-neutral `resource_type` to
  its `azure_arm_type` from the vocabulary, calls
  `POST /providers/Microsoft.ResourceGraph/resources` under an OIDC token from
  the injected `WorkloadIdentity`, follows `$skipToken` pagination under a
  bounded page cap, and truncates untrusted vendor properties before returning
  CSP-neutral records. The scheduled collector uses a separate read-only
  identity, falls back to direct paged ARM lists, stages immutable candidates in
  PostgreSQL, and swaps the active pointer only after the final fence and whole-graph
  validation. `contains` / `attached_to` / `depends_on` extraction is live; the
  production Operator API serves only the active last-known-good generation.
- **Fixtures and a regression suite** covering the initial rule set and the detection paths.
- **Frozen scenario replay harness** -
  [`services/core-control-plane/tests/scenarios/test_v2026_07_replay.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/scenarios/test_v2026_07_replay.py)
  parametrizes every scenario under
  [`services/core-control-plane/tests/scenarios/v2026.07/`](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/scenarios/v2026.07) through
  the real `ControlLoop.process(...)` using the shipped catalog + Rego +
  IaC templates. Each frozen scenario is either paired with a
  concrete-payload overlay under
  [`services/core-control-plane/tests/scenarios/enrichment/v2026.07/`](https://github.com/dotnetpower/fdai/tree/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/scenarios/enrichment/v2026.07)
  (P1-replayable) or marked `xfail` with an in-code reason (T1/T2 or
  risk-gate not wired yet). A guard test ensures no scenario is silently
  skipped without an explicit reason.

### Collector review boundary

Phase 1 owns source fetch, content-addressed snapshot retention, parser selection, normalization,
verification, durable mirroring, and publication of an inert collection-review package. Supported
parsers are `rule-yaml`, `rego`, `azure-policy-json`, and `kube-bench`. Reserved parser ids such as
`checkov-yaml` and `gatekeeper-templates` return an explicit unsupported outcome; they never pass
raw source through as a rule.

Phase 2 owns shadow evaluation, regression, Mimir-governed catalog-as-code review, activation, and
rollback to the last-good revision. A collection-review package carries provenance and
`grants_authority=false`; merging or storing it cannot mutate the runtime catalog. The first design
considered promoting collector output directly in Phase 1. That would combine observation with
catalog authority and bypass review. The revised design keeps the review artifact inert and makes
activation a separate Phase 2 transition.

## Rule Catalog

### Normalized Schema

Every rule normalizes to a common, CSP-neutral schema so sources can be merged, deduplicated,
and versioned. Required fields:

| Field | Type | Meaning |
|-------|------|---------|
| `id` | stable string | globally unique, source-independent rule identity (basis for dedup) |
| `version` | semver | changes are traceable and reversible; a rule set pins rule versions |
| `source` | enum | originating catalog (see Sources) with a fixed source-priority rank |
| `severity` | enum | `critical` > `high` > `medium` > `low` (drives precedence) |
| `category` | enum | domain grouping (e.g. `security`, `reliability`, `cost`, `config-drift`) |
| `resource-type` | CSP-neutral string | normalized target type, not a vendor-specific ARM path |
| `check-logic` | ref/expr | deterministic predicate (OPA/Rego module ref or expression) |
| `remediation` | ref | remediation template producing an IaC/PR diff |
| `remediates` | ActionType id (M:1) | ontology dispatch: the `ActionType` this rule proposes on match. Cross-checked at load against [`rule-catalog/action-types/`](../../../rule-catalog/action-types); optional `alternatives[]` ranks alternates that only the T2 quality gate may swap in |
| `provenance` | object | source URL/commit, imported-at timestamp, mapping author |

`provenance` is mandatory for auditability and rollback; `version` is mandatory so a bad rule
set can be reverted (see Versioning). Fields carry no customer-identifying values; examples use
placeholders only per
[generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md).

### Sources

Azure WAF / AKS Baseline / MCSB / Azure Policy / Advisor, CIS Benchmarks, OPA/Gatekeeper
libraries, IaC scanners (Checkov, tfsec, KICS, Trivy), kube-bench, and static analyzers. Each
source has a collector that maps its native format into the normalized schema and records
`provenance`. `resource-type` is normalized to a CSP-neutral vocabulary so a rule authored for
one provider can be evaluated against an equivalent resource on another; vendor specifics stay
behind the provider adapter, not in the rule.

Where each source lives, how it is fetched, its license constraints, and the YAML shapes are
detailed in [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md).

### Deduplication, Conflict, and Precedence

Multiple sources routinely emit overlapping rules for one event. Resolution is deterministic:

1. **Deduplicate** by `id`; identical logic from multiple sources collapses to one rule with
   merged `provenance`.
2. **Precedence** when distinct rules match the same event: order by `severity`, then by
   `source` priority rank; break remaining ties by the higher `version`.
3. **Unresolved ties or contradictory remediations** (one rule would revert what another
   applies) **abstain and escalate to HIL** rather than auto-selecting - fail toward safety.

Conflict outcomes are logged with the competing rule ids so precedence decisions are auditable.

### Versioning

The catalog is stored as **catalog-as-code**; each promotion pins a rule-set version, and a bad
set is revertible by version. (The *continuous* collect → shadow-eval → regression → promote
pipeline is Phase 2; Phase 1 loads a versioned, manually reviewed catalog.)

## T0 Engine

The engine evaluates each normalized, deduplicated event (post `event-ingest`) and produces a
verdict plus the citing rule ids. Three deterministic checks:

- **Policy evaluation** - run `check-logic` (OPA/Rego) and checklists against the event; a match
  yields a violation with its rule id(s).
- **What-if (dry-run)** - simulate the candidate remediation's predicted effect *without
  applying it*, to confirm it resolves the violation and to compute the blast radius (scope,
  count, and rate of affected resources).
- **Drift detection** - compare observed resource state against the declared IaC/desired state;
  report the drift delta (added/removed/changed attributes).

### Change Safety pre-authority order

For an out-of-band Change Safety finding, the control loop preserves the original T0 finding and
then applies this exact order: build the typed Action, join current drift and what-if evidence,
record the joined evidence under the same correlation id, evaluate execution authorization, evaluate
the unified risk gate, create a dry-run receipt, and dispatch only if every later safeguard permits.
Independent post-action observation remains a separate terminal stage and cannot be satisfied by the
what-if record.

The first design considered running drift in parallel with T0 and treating missing evidence as an
informational record. That could let an unresolved target continue toward authority. The revised
design keeps finding formation independent but holds the action before authorization and risk when
the provider is missing or failed or when evidence is stale, conflicting, future-dated, synthetic,
identity-mismatched, or incomplete. Valid what-if evidence supplies the observed affected count to
the existing risk gate. The authored ActionType cap is never copied into the Action as if it were a
measurement. Duplicate events retain the existing ingest idempotency key and replay-stable action
identity.

On violation the engine emits a **remediation PR** (see below) rather than executing directly;
audit, rollback, and approval come free from git. In Phase 1 every verdict is **shadow only** -
no PR is merged and no state is mutated.

## Fix PR (observation mode)

Even though nothing merges in Phase 1, each generated PR MUST already carry the seven safeguards
invariants from
[coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md),
so the artifact is enforce-ready when Phase 2 promotes it:

- **Idempotency** - keyed to the event's stable idempotency key; regenerating for the same event
  produces the same diff and never a duplicate change.
- **Rollback path** - the PR references the prior desired-state revision so the change is
  revertible by a single follow-up PR.
- **Blast-radius limit** - the what-if-computed scope/count/rate is recorded in the PR and
  capped; a change exceeding the cap is marked HIL-only.
- **Audit entry** - every generated PR (including no-op and abstain outcomes) writes an
  append-only audit record: event id, tier (`T0`), decision, citing rule ids, idempotency key,
  mode (`shadow`), and rollback reference.

PRs are labeled `shadow` and opened as draft (or against a shadow branch) so they are reviewable
but cannot be merged by the normal flow.

## Out-of-Band Detection (Change Safety)

- **Supported signal**: Phase 1 accepts only normalized Azure Activity Log records with
  `signal_kind=azure.activity_log`. Resource Graph, Change Analysis, Deployment Stacks
  deny-assignment events, and IaC drift feeds remain unsupported detector inputs until their own
  authority, completeness, and freshness contracts exist. A declared unsupported kind produces an
  audited `unsupported_signal` result; it is never silently treated as healthy or out-of-band.
- **Attribution**: classify each detected change as authorized (originating from a merged
  remediation PR / known pipeline principal) or out-of-band (manual/console), using the actor
  identity and correlation id so pipeline-driven changes are not misflagged.
- **False-positive control**: suppress eventually-consistent and reconciliation noise
  (propagation lag, provider-side auto-heal, tag/system-metadata churn) via a debounce/settling
  window before a change is declared out-of-band; record the suppression reason.
- **False negatives**: signal feeds can lag or drop; detection completeness is a measured guard
  (see Exit Criteria), not assumed.
- **Inventory boundary**: inventory freshness does not suppress deterministic finding formation.
  It is evaluated after Action construction and before the risk decision. Missing or stale required
  inventory caps authority at HIL or deny, so silence cannot hide a finding and stale state cannot
  authorize execution.

The first design named several future signal families without shipped completeness contracts and
implied inventory-before-verdict ordering. That could turn an unobserved feed into a false absence
or suppress a valid deterministic finding. The revised design narrows detection to the implemented
Activity Log contract and moves inventory freshness to the action-authority boundary, where it can
only preserve or lower autonomy.
- **Response (shadow)**: an out-of-band change on a policy-violating resource generates a
  *shadow* revert-or-reconcile PR and an alert; it is **judged and logged only**. Auto-revert
  and reconcile-to-IaC execution are gated off until Phase 2 validation.

## Autonomy Level

- Everything ships in **shadow mode**: the engine judges and logs; there is no enforce path.
- Low-risk auto-merge/reconcile and high-risk HIL routing are wired through the `risk-gate` but
  gated off until Phase 2 promotion.
- A property-level invariant holds for this phase: **shadow mode never mutates state** - no PR
  is merged and no resource is changed, and this is asserted in tests.

## Testability

- **Fixtures** follow the normalized rule schema and the `event-ingest` event schema; they are
  free of secrets and customer values. Stable keys, identifiers, and paths remain ASCII/English;
  natural-language values may be English or Korean. Include multi-source overlap fixtures that
  exercise dedup and precedence, and contradictory-remediation fixtures that must escalate.
- **Regression suite** covers: policy verdicts, what-if blast-radius computation, drift deltas,
  conflict/precedence resolution, out-of-band attribution, and false-positive suppression.
- **Safety-core coverage**: the deterministic engine and `risk-gate` paths meet the high
  coverage bar required by coding-conventions.
- **Property tests**: "shadow never mutates", "remediation is idempotent (re-apply is a no-op)",
  and "unresolved rule conflict never auto-selects".

## Exit Criteria

Each criterion is measurable against the Phase 0 telemetry and scenario set, not narrative:

- The Change gate runs in **shadow** against the frozen Phase 0 scenario set with every decision
  logged (event id, tier, verdict, citing rule ids, mode).
- The rule catalog covers a defined initial target set (enumerated per source) and is
  version-pinned; dedup/precedence resolves the fixture conflict cases with zero unresolved
  auto-selections.
- Remediation PRs are generated, carry all seven safeguards, and are reviewable; no PR is
  mergeable in shadow.
- Out-of-band detection reports **precision and recall against a labeled fixture set**, with the
  false-positive suppression rate recorded - establishing the detection baseline Phase 2 must
  not regress.
- Every terminal path (violation, no-op, abstain, HIL-route) writes an audit entry; audit
  completeness is asserted.
- The **inventory graph is populated** before any T0 verdict fires: the parallel full-scan
  completes atomically (fail-closed on partial failure), links land under the CSP-neutral
  vocabulary, and re-running the scan is a no-op idempotent upsert. Between scans, Azure resource
  changes enter through Huginn and an ordered durable overlay applies resource, link, and tombstone
  deltas. Graph-dependent actions read snapshot plus overlay freshness at the RiskGate and route
  to HIL when freshness or coverage is unknown, degraded, or stale.

## Dependencies

- **Phase 0** ([phase-0-instrumentation.md](phase-0-instrumentation.md)): telemetry backbone
  (event schema, audit/state/KPI store), the frozen scenario set and reference baseline, and the
  resolved identity/authorization and policy-exemption blockers
  ([security-and-identity.md](../architecture/security-and-identity.md)). T0 shadow decisions are logged
  through the Phase 0 audit store; without it, exit criteria are unmeasurable.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/phases/phase-1-rule-catalog-t0.md) |
