---
title: Process Automation
---
# Process Automation

The [governed typed-selection read](../interfaces/governed-typed-selection-read.md) uses its own
qualified read binding and the existing fixed-role approval/recovery lifecycle. Neither its
selection receipt nor its read pointer promotes a Workflow, authorizes a workflow step or changes
workflow execution semantics. Unknown qualification remains held and the legacy candidate Function
remains deterministic and network-free.

Process automation turns a multi-step business process into a first-class, ontology-linked, governed artifact. A process is not a script that reaches around the control plane; it is a declarative sequence of ontology `ActionType` invocations that the same trust-routing control loop dispatches, one step at a time, under the same safety invariants as a single remediation.

This document is the machine-readable counterpart for the executable subset of
[agent-workflows.md](../agents/agent-workflows.md). The agent registry contains 13 metadata
choreographies; an exact-id inventory currently binds only `predictive-scale` and the optional
Cost Governance `cost-aware-remediation` workflow to executable catalog entries. The remaining
eleven stay metadata-only, and similarly named catalog workflows remain independent Processes.
This document defines the catalog schema, ontology additions, and runtime wiring for those
catalog-as-code workflows.

> **Status (2026-12-27):** Target design. Nothing runs a workflow yet. Core loads the workflow
> definitions, and the Console shows them, validates workflows, and stores drafts. The runner, the
> Process state that it would write, and the run, resume, cancel, and retry routes that this page
> describes were removed and have no Rust version. Links to `migrated/` paths show the code
> of an earlier commit.

> **Scope.** Everything here is customer-agnostic ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
> A workflow references only the upstream `ActionType` catalog under [`rule-catalog/action-types/`](../../../rule-catalog/action-types); it never declares a new mutation primitive.
> A process that needs a new capability is a signal to open an upstream `ActionType` doc PR first.
## 1. Four distinct concepts

Process automation composes four concepts that MUST NOT be conflated. Each has
a single responsibility.

| Concept | Responsibility | Backing |
|---------|----------------|---------|
| **ActionType** | one CSP-neutral mutation category with seven safeguards (stop, rollback, impact cap, dry-run, lock, idempotency, audit) | [`rule-catalog/action-types/`](../../../rule-catalog/action-types), [action-ontology.md](action-ontology.md) |
| **Workflow** | the *declaration* of a business process: an ordered list of steps, each referencing one `ActionType`, plus a trigger, a promotion gate, and a default mode | [`rule-catalog/workflows/`](../../../rule-catalog/workflows), schema below |
| **Process** | the *runtime instance and state* of a running workflow: which step is current, which resource it targets, which findings it advanced through | `Process` ObjectType (ontology) |
| **Runbook** | the *execution mechanism*: walk the step list, honor `on_failure`, write the aggregate audit row | [runbook code of an earlier commit](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/runbook) |

The separation matters: a `Workflow` declares *what* runs and *when*; a `Runbook` is the thin
executor a compiled `Workflow` produces; a `Process` is the audited state of one live run. Mutation
steps delegate to an `ActionType` and inherit its safety invariants. The read-only `evidence` step
instead uses `WorkflowEvidenceDispatcher`, has no action authority, and fails closed when browser
evidence is unavailable ([design](../interfaces/browser-evidence.md)).

## 2. Workflow catalog schema

A workflow is catalog-as-code under
[`rule-catalog/workflows/`](../../../rule-catalog/workflows), validated at load
against [`fdai_service_contracts/schemas/workflow/1.0.0.json`](../../../crates/contracts/fdai-contracts/src/)
and the `Workflow` pydantic model. All fields except `description` and
`anti_scope` are required.

```yaml
schema_version: "1.0.0"
name: cost-aware-remediation          # stable dotted id; the audit key
version: "1.0.0"
description: >-                        # <= 200 chars, English, no marketing
  Attach a cost impact to every SRE remediation so the verdict reflects
  reliability and finance together.
trigger:
  kind: signal                         # signal | schedule
  signal_type: object.drift            # required when kind == signal
  schedule: null                       # RFC-5545-style cron when kind == schedule
default_mode: shadow                   # NEW workflows MUST default to shadow
promotion_gate:
  min_shadow_days: 14
  min_samples: 100
  min_accuracy: 0.95
  max_policy_escapes: 0
steps:
  - id: estimate_cost
    action_type_ref: remediate.right-size   # MUST resolve to an ActionType name
    guard_rule_ref: null                     # optional Rule id that gates the step
    compensated_by: null                     # optional ActionType to undo this step
    on_failure: null                         # optional step id to run on failure
    params:                                  # optional scalar args; strings may template
      reason: "drift on ${event.resource_ref}"
  - id: apply_rightsize
    action_type_ref: remediate.right-size
    on_failure: null
anti_scope: >-                          # optional; what the workflow deliberately omits
  Not a budget enforcement path; it only annotates SRE actions with cost.
```

Field rules the loader enforces:

- `name` is a stable dotted id (`^[a-z][a-z0-9_.-]{0,79}$`); the loader dedupes
  on it across upstream and every fork addition.
- `steps` has at least one entry; step `id` is unique within the workflow.
- Every `action_type_ref` MUST resolve to a registered `ActionType` name from
  [`load_action_type_catalog`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/action_type.rs).
  A typo fails at load, not at first dispatch - the same cross-reference
  discipline the `remediates` link uses in
  [`rule.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/rule.rs).
- `compensated_by`, when set, MUST also resolve to an `ActionType` name. It is
  the saga rollback action for that step (see [section 5](#5-saga-compensation)).
- `on_failure`, when set, MUST reference an existing step `id` in the same
  workflow that appears **later** in the step list (never itself or an earlier
  step), exactly like a [`Runbook`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/runbook/models.rs)
  step. A backward fallback would make the runner re-run an already-applied
  step, so it is rejected at load.
- `guard_rule_ref`, when set, MUST resolve to a Rule id from the loaded rule
  catalog. The guard is the deterministic "when" for the step - a
  policy-as-code predicate, never model text.
- Upstream workflows MUST set `default_mode: shadow`. A workflow that ships
  `enforce` is a schema violation upstream; promotion to enforce is a separate,
  gated governance PR.
- `params`, when set, is a map of scalar (string / number / boolean) arguments
  for the step. A string value MAY carry `${event.resource_ref}` /
  `${event.trigger_ts}` / `${event.event_type}` tokens the orchestrator
  substitutes from the triggering event at run time; an unknown token is left
  verbatim so the unresolved reference is visible in the audit. The resolved
  params are recorded on the `workflow.step` audit row.

### 2.1 Known limitations (P1)

- **Resolved `signal_type` typing.** A `kind: signal` trigger now must resolve at
  catalog load to exactly one registered observation `SignalType` or one reviewed
  `workflow-trigger-events.yaml` request, command, or Workflow-only observation event. Unknown values fail
  closed, exact duplicates across the two vocabularies are ambiguous, and the
  loaded `WorkflowTrigger` records which vocabulary resolved the reference.
  Observation-style triggers such as `object.drift` stay in the existing
  `SignalType` registry, while request and command triggers such as
  `chaos.experiment.requested` stay out of T0 rule dispatch. The
  `object.capacity-forecast` workflow trigger is cataloged as a Workflow-only
  observation so it can start operational planning without widening `SignalType`
  dispatch.
- **`on_failure` also runs on the success path.** The compiled Runbook runner
  walks every declared step in order; an `on_failure` target is a normal step
  that runs on success too, and additionally runs as the fallback on failure.
  Until conditional branching is implemented and tested, any workflow with non-null `on_failure`
  is ineligible for enforce promotion and must remain shadow. Shipped workflows leave it null and
  use `compensated_by`; authoring an idempotent fallback does not waive the promotion block.

> **Resolved.** Branching is now failure-only. A step named as any step's
> `on_failure` target is skipped on the success path with reason
> `fallback_not_triggered` and executes only when its triggering step fails.
> An explicit resume (`start_step_id`) may still re-enter directly at a
> fallback step, and the `runbook.terminal` audit row records that step so the
> override is visible. A self-referential, backward, or chained fallback is
> rejected at construction rather than silently skipped. See
> [`runner.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/runbook/runner.rs)
> and
> [`test_runbook_runner.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/core/runbook/test_runbook_runner.py).

### 2.2 Definitions, ownership, and bindings

The catalog document and the operator's automation settings are separate
records:

- **`WorkflowDefinition`** is an immutable, content-hashed workflow document.
  It records `origin` (`upstream`, `tenant`, or `user`), `visibility`
  (`global`, `team`, or `private`), lifecycle, owner, provenance, the resolved
  ActionType versions, and an ActionType catalog digest.
- **`WorkflowBinding`** belongs to one authenticated principal and binds a
  visible definition to `deck_open`, `schedule`, or `signal`. Schedule bindings
  require a strict cron expression and IANA timezone; signal bindings require a
  signal type. Parameter values stay scalar and cannot define a new action.

The console groups definitions as **Built-in**, **Shared**, and **Mine**.
Built-in definitions originate in the upstream git catalog. Shared definitions
are tenant catalog artifacts that passed review. Mine contains private user
definitions; **My automations** lists the principal's bindings separately so a
new trigger or timezone reuses a definition instead of cloning its step graph.

Every action step still resolves through the ActionType catalog. A binding
cannot raise autonomy or add an unregistered action. Before a Process starts,
the compiler pins the workflow version, definition hash, resolved ActionType
versions, and catalog digest so replay does not depend on the current catalog.
Sharing or promoting a private definition remains a reviewed governance flow,
not an in-place visibility toggle.

## 3. Ontology additions

Process automation adds exactly one ObjectType and two LinkTypes. This is the
minimal, justified extension that makes a running process traversable in the
graph without duplicating the audit log.

### 3.1 `Process` ObjectType

[`rule-catalog/vocabulary/object-types/Process.yaml`](../../../rule-catalog/vocabulary/object-types/Process.yaml)
declares the runtime state of one workflow run. It keys on `id` like every
shipped built-in.

| Property | Type | Meaning |
|----------|------|---------|
| `id` | string | Idempotent process id derived from `(workflow_ref, target_resource_id, trigger_ts)`; retries reuse it. Uses 1-200 URL-safe letters, digits, `_`, `.`, `:`, or `-` so every stored Process is addressable through the Operator API. |
| `workflow_ref` | string | The `Workflow` name this process instantiates. |
| `workflow_version` | string | The immutable Workflow version selected for this run. |
| `status` | string | `pending`, `running`, `waiting`, `compensating`, `compensated`, `succeeded`, `failed`, `cancelled`, or `timed_out`. |
| `current_step` | string | Step id currently in flight (empty when terminal). |
| `target_resource_id` | string | Primary Resource the process operates on. |
| `started_at` | datetime | RFC 3339 UTC start timestamp. |
| `updated_at` | datetime | RFC 3339 UTC timestamp of the latest committed transition. |
| `correlation_id` | string | Correlation id shared by the Process journal, audit rows, and projections. |
| `revision` | integer | Optimistic concurrency revision of the authoritative snapshot. |

### 3.2 LinkTypes

| LinkType | Endpoints | Cardinality | Flags | Meaning |
|----------|-----------|-------------|-------|---------|
| `targets` | Process -> Resource | many_to_one | - | which resource the process operates on; lets the risk-gate compute blast radius over the process target. |
| `advances` | Process -> Finding | many_to_many | `temporal_order` | the ordered findings a process advanced through; a time-respecting chain for replay. |

The business-critical link - process step to `ActionType` - is not an ontology
LinkType, because `ActionType` instances live in the catalog and are
cross-referenced by name, exactly as `remediates` resolves a Rule to an
`ActionType`. The workflow loader enforces that linkage at load; the ontology
LinkTypes cover only the runtime graph edges between first-class object types.

## 4. Control-loop integration

The focused [Workflow Control-Loop Integration](workflow-control-loop-integration.md) document owns
orchestration, catalog-root, adapter routing, journals, commands, and sandbox execution details. [Alert noise governance](../operations/alert-noise-governance.md) reuses that runtime for three default-shadow `1.1.0` workflows and four registered provider-neutral direct-API actions that hold until a reviewed provider adapter is bound. Its retained binding pins the exact plan, evidence, workflow, target, mode, correlation, and Process across resume. Independent Var quorum, source fencing, promotion, safeguards, and outcome admission remain required; the adapter creates no second state machine or operational completion claim.

Workflow action delivery and outbound human notification delivery remain separate runtime compositions. Process steps continue to re-enter the typed action pipeline, while A2/A4 notices use the provider-neutral notification router with named bindings and durable per-channel fan-out. The runtime builds that router through one shared composition helper so incident and stewardship workflows cannot drift in endpoint, trust-tier, or HIL fallback resolution. An explicit Teams or Slack shadow binding receives the same runtime `StateStore` as its durable provider-payload recorder and performs no provider transport. A notification binding cannot select, advance, approve, or execute a workflow step.
## 5. Saga compensation

A multi-step process that fails partway MUST be able to undo the steps that
already applied. Each step MAY declare `compensated_by`, the `ActionType` that
reverses it. The compensation contract is:

- On a step failure, prior applied steps are compensated in reverse order by
  dispatching their `compensated_by` action through the same pipeline.
- Compensation actions are themselves `ActionType` invocations, so they carry
  their own rollback contract and audit entry - there is no unaudited undo.
- A step with no `compensated_by` and a non-reversible `ActionType` forces the
  workflow to stop forward dispatch, record the exact partial state, and route recovery to HIL.
  HIL does not make the partial state disappear.
- Failure, cancellation, or timeout after any applied step triggers reverse-dependency compensation
  before a normal terminal status. Parallel branches stop accepting new work and join their applied
  receipts before compensation order is computed.
- Missing, failed, or unscorable compensation ends with `status=failed` plus
  `recovery_incomplete=true`, cited applied/compensation receipts, and a durable automation hold on
  affected targets. Only reads and separately approved Vidar recovery may cross that hold. A
  verified full compensation may use `status=compensated`; no partial outcome becomes `succeeded`.

The process orchestrator now dispatches declared compensation through typed ingress. It writes a compensation intent before dispatch, records the proposal reference separately, and resumes the
same Process after a crash. A proposal reference proves dispatch only. `WorkflowOutcomeVerifier`
must independently validate each action and compensation receipt before a forward step completes or the Process becomes `compensated`. Missing, rejected, or malformed evidence remains waiting or closes as `recovery_incomplete`; it never becomes success. Verification keeps `not_attempted` distinct from `failed`, leaves pending evidence non-terminal, and preserves the same action identifier, event identity, and positive workflow attempt through retry, compensation, HIL resume, and terminal evidence; pre-executor no-effect exits pass through this recorder without provider invocation, and the step executor maps results without owning verification authority.
Core serializes automation-hold issuance on the same logical-target lock as dispatch; receipt encoding
stays separate from state transitions. The isolated Executor rechecks the current hold and exact workflow authorization inside its own target lock
immediately before provider I/O. Malformed or superseded authorization stops dispatch; a rejected
attempt is not cached as an applied result. Asynchronous dispatch receipts remain distinct from
authoritative sink status, lock release, and independent effect verification.

Before executor selection or target-lock acquisition, each Workflow action attempt records one immutable pre-bundle commitment over the full Action digest, selected execution path, execution fingerprint, and source revision. The selected executor must match that commitment and carries the finalized bundle digest through action, retry, compensation, and terminal Process evidence.
The recovery-admission boundary separately binds the complete `WorkflowApprovalSnapshot` quorum, exact hold revision, approval step and attempt, target digest, compensation receipt digests, distinct requester, approver, and executor identities, and source revision to one current `DecisionEvidenceAdmission`. It returns typed eligibility only and cannot release a hold or grant authority. The hold ledger exposes an atomic release operation that guards the current durable approval policy and admission window, consumes that admission, increments the fencing generation, and stores a content-addressed no-authority release receipt with terminal audit. The production compensation coordinator now consumes that guarded operation exclusively; the legacy verified-recovery release is removed from the hold ledger, so no path can close a hold without a current admission (#630). The production safeguard lifecycle coordinator performs the final dispatch recheck inside the executor's own logical-target lock, immediately before provider invocation, for every Core PR, direct-API, tool-call, and safeguard-bound isolated path (#640). Its expected lineage comes from the durable dispatch authorization bound to that exact Process step, never from whatever hold record is current at dispatch time. An approved recovery step receives a hold-scoped authorization naming the one active hold revision it may act under, and the guarded release replaces it with the released lineage that later steps must match. A hold reissued, released, or re-released after an authorization therefore denies dispatch instead of matching it, and an authorization that exists but cannot be reconstructed denies rather than reading as no authorization. The RiskGate reads the same proof. Its hold exception is granted only when durable state shows a hold-scoped dispatch authorization for that exact target, Process, canonical `recover_<attempt>` step, and the hold revision still active; a step name is never authority, so a generic `recover_` or `compensate_` string, a cross-Process lineage, and a superseded hold revision all stay denied, and an unreadable authorization fails closed to deny instead of reading as no hold.

The production integration is split into #652 for a distinct approval-before-dispatch recovery attempt, #656 for authoritative post-effect completion claims, and #658 for claim-fenced release and crash-safe Process and Saga terminalization. A failed immutable compensation proposal is never relabelled as a later successful recovery.
The independent observation ingress accepts the Heimdall-owned typed event only when its external observer identity matches the composition-supplied trusted set; topic ownership alone never authenticates the external authority.

`WorkflowRecoveryCoordinator` is the production composition of those parts. It derives one distinct attempt identity from the failed compensation proposal digest, hold revision, recovery action type, recovery payload digest, target digest, source revision, and attempt number, and rejects an attempt whose payload reuses the failed proposal. It requires a separate immutable human approval bound to that exact attempt, and no provider dispatch happens until the complete recovery admission proves current approval, quorum, absence of a rejection, a live expiry, no self-approval, executor separation, and a current decision-evidence admission. When no approval exists, the path asks for one through the existing approval journal and stays rejected; asking is never granting. It then takes one exclusive compare-and-set in-flight claim under the target fence and re-reads the hold revision after claiming, so a hold reissued between the claim and dispatch is stale and a concurrent recovery invokes the provider exactly once while the losing caller stays in doubt without reissuing a hold. The executor finalizes the safeguard bundle inside its own logical-target lock, so the workflow binds the finalized bundle that the production dispatch retained. Retention requires an execution that named its own provider invocation and returned a lifecycle-bound receipt, so a denied, duplicate, or unknown execution never supplies that bundle, and without it the attempt never claims an effect and the hold stays in force. A dispatch whose provider outcome is unknown stays in doubt, keeps the hold in force, and is resolved only by later provider reconciliation, never by a fresh dispatch. An independent authoritative observation outside executor and provider identity produces a content-addressed completion claim; a new generation supersedes the prior claim atomically. Only the exact current successful claim is consumed by the approval-guarded hold release, whose receipt is recorded in an immutable pre-release-keyed lookup. Terminalization stages a completion outbox for the Process event and the Saga audit, commits the Process transition under revision compare-and-set with the exact completion digest, and drains the outbox. A crash between hold release, Process compare-and-set, and Saga delivery is healed from the durable lookup and the committed completion digest without a second dispatch or a second release. Healing validates that the persisted hold still proves the same release receipt, released revision, fencing generation, Process, and consumed admission, and terminalizes at the instant that release consumed the claim, so a late repair still closes while a mismatched, reissued, or revoked lineage fails closed. The production compensation resume caller runs that healing before its own hold check, because a released hold is invisible to the held-recovery branch: a Process whose recovery released the hold but never committed its transition is repaired on the next resume after an arbitrary delay, and the Saga delivery is drained with it, instead of the Process closing outside the recovery completion it was released under. A missing observer or observation-intake binding is reported as a named `observer_unavailable` readiness outcome rather than a silent unverified effect, so an unfinished deployment is visible instead of looking like missing evidence.

[`recovery_attempt.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_attempt.py) provides attempt identity, exclusive pre-dispatch claim, separate approval and safeguard evidence, stable idempotency, and content-address verification. [`recovery_effect_claim.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_effect_claim.py) provides authoritative external verification, identity separation, monotonic claims, and supersession. [`recovery_terminalization.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_terminalization.py) provides immutable receipt lookup, independent Process/Saga outbox delivery, exact terminal guards, and reconstructed-entry verification.
[`recovery_effect_ingress.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_effect_ingress.py) is the versioned typed production ingress that independent post-effect observations arrive through. It belongs to the observer path: Huginn normalizes the raw external signal onto `object.event`, Heimdall proves Huginn produced it and relays the bounded declared fields onto the `object.recovery-effect-observation` topic Heimdall owns, and a dedicated `recovery-effect-observer` consumer group reads only that topic. Heimdall is therefore the sole authorized producing principal, and the sole privileged executor owns no topic on that path, so no producer reaches the intake by publishing a fully-formed payload onto the shared ingress topic. The ingress proves the supported `observation_schema_version`, an authorized producing principal that the bus authenticated on publish and that is never the sole privileged executor, an `authoritative_external` authority class, an observer identity distinct from both executor and provider, the attempt binding resolved from persisted Process and recovery-step lineage, the target digest, the provider receipt, the effect and envelope digests, a positive and non-future evidence window inside its freshness policy, finality on every watermark, and explicit containment fields before `StateStoreRecoveryEffectObservationJournal.record_independent_observation` persists it. The first authoritative record for an attempt and provider receipt wins, an exact replay is a duplicate, and a later disagreeing event is a conflict, so duplicate and reordered delivery are safe. Persisting is still not verifying: the recovery path re-reads the durable observation and re-applies identity separation, finality, and admission before any completion claim.
[`hold_dispatch_fence.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/executor/hold_dispatch_fence.py) fences forward dispatch against active, malformed, or unreadable hold state inside the logical-target lock, with an isolated-Executor equivalent that performs the same check without importing Core implementation.

The upstream headless runtime and production Operator API bind `StateStoreWorkflowOutcomeLedger` to the shared durable state store. Only an enforce Action whose identity matches its `ResponseOutcome` can record a receipt, success also requires independent effect evidence, and resolution uses exact proposal, Process, and step lineage rather than caller status. Shadow, unknown, missing, mismatched, or unscorable outcomes cannot advance the Process.

`StateStoreAutomationHoldLedger` writes a target-digested hold before a recovery-incomplete Process closes. Ordinary mutations deny on an active, failed, or malformed hold read; only exact authorized recovery lineage re-enters the safety pipeline at human approval, and every compensation still requires independent effect evidence. Only an admitted release clears the hold and permits the recovery-owned terminal `compensated` transition; remaining or newer holds close as `recovery_incomplete` and cannot be released by an older Process.

`OntologyFunctionGateEvaluator` resolves `gate_ref: ontology-function:<function>` through an `OntologyGateReader` for the exact Process
target. The gate opens only for a complete, receipted reading of that exact function whose age is within a configured positive maximum.
A missing, incomplete, stale, future-dated, mismatched, or unreceipted reading keeps it shut. Wrap it with
`AdmittedWorkflowGuardEvaluator` so an open gate still needs the shared evidence admission. A reading never grants execution authority.
`RegistryOntologyGateReader` backs the reader with the ontology function registry ([decision functions](../architecture/operating-ontology-platform.md#decision-functions)), and the coordinator composes the evaluator only when an installation supplies a reader. The catalog ships two shadow workflows that use it: `blast-radius-gated-service-restart` and `change-risk-gated-scale-in`. Without a reader they stay closed. The default runtime binds `OntologyBlastRadiusEvidenceReader` and `OntologyChangeRiskEvidenceReader` over the ontology instance graph and the provider-observed change feed, but only for gates configured in `<gate configuration>`. The Python version configured the blast-radius and change-risk gates. Cost of delay is a ranking signal with no gate, because a cost threshold is a business decision in a deployment currency that FinOps will own. Each reader marks truncated, stale, synthetic, conflicted, or unobserved evidence as incomplete, and the decision function then closes the gate. The design adds `ObjectSetWorkflowInput`, `ForEachObjectSetRunner`, receipt-bound `${step.<id>.output.<field>}` substitution, `evaluate_ontology_decision_branch`, `OntologyConditionTriggerEvaluator`, `OntologyOwnershipApprovalResolver`, and `OntologyAwareWorkflowRuntime` (coupling Wave 5 target/scope locks, approver briefings, and abstention recovery plans) without widening execution authority.

`ChangeWindowWorkflowGuardEvaluator` resolves `gate_ref: change-window.active` with the exact Process target and evaluation time. It
delegates other refs to the existing guard evaluator, so the architecture-review production gate remains unchanged. Guard resolution is
fail-closed: a stale evaluation clock, a raising or unavailable evaluator, and a non-boolean result each block the step and record a bounded
`guard_error`, while a clean policy block keeps `guard_error` null. Only the literal boolean `true` can open a workflow gate; other truthy
values remain blocked. An open gate is a positive decision, so a satisfied gate additionally needs a current shared decision-critical
evidence admission bound to that exact gate reference and Process lineage. When no admission provider is bound, or the admission does not
match, the gate stays closed. The runtime wraps every production gate evaluator with this admission check, including when no ontology store
is configured. It evaluates the gate before any approval request, evidence read, parallel branch, wait, or decision step can produce a side
effect or advance.

Accepting a durable step outcome follows the same rule. `StateStoreWorkflowOutcomeLedger` still
records every observed outcome, but it treats a receipt as a verified success only when a current
admission matches that exact record and Process lineage. Without one, `verify` returns false and
`resolve` refuses the receipt instead of advancing the Process.

An enforce-mode approval quorum is also decision-critical evidence. The executor binds the durable
Process, step, attempt, revision, requester, quorum, self-approval rule, and decision set into one
admission request before it records the approval step as complete. A missing, rejected, or
unavailable admission fails the step explicitly and cannot advance the Process.

The shipped
`planned-vm-start-change` workflow demonstrates the complete reusable pattern: active window,
Owner quorum, `ops.start-vm`, independent outcome verification, change summary, and
`ops.deallocate-vm` compensation. It pins those ActionTypes by versioned workflow design; runtime
selection of an arbitrary mutation is intentionally unsupported.

> **Not implemented:** No service has the public run, resume, cancel, and retry routes in this
> section.

The public workflow run route accepts context only for declared parameter substitution. It always
replaces `requester.principal` with the authenticated operator and rejects caller-supplied
`approval.*`, `action.*`, `compensation.*`, `decision.*`, `parallel.*`, `requester.*`, and
`wait.*` keys. Those namespaces are server-owned Process evidence. A public request cannot create
approval quorum, action success, recovery, or control-step progress.

Every new `process.created` event carries the minimal server-owned envelope needed to resume that exact Process. It records the original
trigger time and mode, `requester.principal`, and only the context keys referenced by workflow parameter templates. Values used by an
`x-fdai-redact` argument are omitted and mark the envelope incomplete, which blocks resume rather than persisting a secret. `POST
/workflows/{process_id}/resume` accepts no request body. The route reloads the Process snapshot and creation event, verifies the workflow
name and version plus the derived Process id, and then reuses the original target, correlation, trigger, mode, and safe context. A
Contributor can resume a shadow Process. An enforce Process still requires Owner and the current workflow enforce allowlist. Missing,
legacy, malformed, redacted, version-mismatched, or identity-mismatched evidence returns a typed conflict and dispatches no step.

`POST /workflows/{process_id}/cancel` also accepts no request body and resolves the same durable envelope. A Contributor can cancel a shadow
Process; an enforce Process requires Owner. The command records `process.cancellation-requested` only when the Process is `pending` or
`waiting`. A `running` Process returns `process_not_at_safe_boundary` because an in-flight dispatcher cannot be assumed idle. A waiting
action first reconciles its authoritative outcome. The executor blocks every new step, and any verified applied steps enter the existing
reverse compensation path. A waiting approval closes its durable Var state and every HIL slot, so a late approval cannot revive the
cancelled Process. Cancellation with no applied step closes as `cancelled`; verified recovery after an applied step closes as `compensated`.

Action dispatch and step journal identity include an explicit positive `attempt`, with `1` as the
compatibility default. `STEP_STARTED`, `ACTION_DISPATCHED`, branch, waiting, completion, failure,
terminal, and audit ids include that attempt, and `WorkflowActionDispatcher` uses it in the typed
proposal idempotency key. Two attempts therefore cannot collapse into one event or proposal.
Before the dispatcher publishes an enforce action, a replica writes an attempt-scoped
`action.dispatch-claimed` lease and publishes only while that claim is current. It records the single
durable `ACTION_DISPATCHED` record with the returned reference after publication. A replica that
loses its claim stops before publication. If a claimant crashes after publication but before
recording, redelivery after lease expiry republishes the same attempt-scoped idempotency key, and
the journal still admits only one forward dispatch record for that Process step attempt. A claim
without a dispatch record blocks retry because publication may already have happened.

`POST /workflows/{process_id}/retry` starts a new attempt from `failed`, or from `timed_out` only
when the terminal reason is `approval_timed_out`, and accepts no body. The terminal attempt must
have an allowlisted effect-free reason and no action dispatch, cancellation, or compensation
evidence. Approval evidence is admitted only for terminal `approval_rejected` or
`approval_timed_out`. A dispatcher exception is ambiguous even without a local dispatch event and
returns `retry_requires_recovery`. Shadow retry requires Contributor; enforce retry requires Owner
and the current enforce allowlist. The server-owned attempt limit defaults to 3 and cannot be
raised by the caller.

Workflow approval state and HIL slot identity bind Process, step, and attempt. Attempt 1 retains the legacy key for existing durable
records; later attempts use distinct keys. One rejection makes the complete quorum attempt terminal and closes every sibling slot, so a late
approval cannot race the rejection. A bounded retry after `approval_rejected` or `approval_timed_out` creates only fresh slots for the new
attempt. The terminal workflow CAS remains authoritative if sibling park closure is interrupted, so the queue hides stale or expired slots
and the next provider read heals their physical park state. Cancellation and timeout close the exact attempt, and rejection, cancellation,
and timeout cannot overwrite one another. The workflow provider owns timeout terminalization; the generic HIL expiry worker skips workflow
slots. Approval decisions are accepted only before the durable deadline. If a late decision changes the revision first, the executor rereads
that attempt and retries timeout CAS, so quorum completed after the deadline never advances the Process. Quorum completed before the
deadline remains valid when Process reconciliation resumes later. Callback and conversation approval surfaces compare normalized principals
for no-self-approval. Approval claim CAS retries scale with the immutable slot quorum rather than a fixed contention bound.

The workflow approval registry is the **only** owner of a quorum slot decision. A durable decision record published on
`fdai.hil.decisions` is routed by the parked `decision_route`: a `workflow` park is recorded through the registry, and only an
`action` park resumes through the HIL coordinator, which is the sole path that can reach an executor. Routing a slot to the
coordinator would bypass quorum accounting, duplicate-approver refusal, and requester self-approval refusal, so the registry itself
now refuses a decision whose normalized principal equals the recorded `requester_principal` while `no_self_approval` is set. That
refusal applies identically to the Operator callback, a replayed decision event, and a console tool. The consumer routes only an
`approve` or `reject` value and dead-letters any other before routing, and the HIL coordinator itself refuses a decision other than
approve, reject, or timeout before it reads a park. The broker message is transport, not authority. The Operator writes its durable
decision receipt in the same transaction that locks and validates the pending park, before it publishes. Before any route is read,
the consumer requires that receipt to record the same approval, park idempotency key, receipt reference, decision, approver,
justification, decision instant, and development attestation. A missing or divergent receipt dead-letters the message without
touching the park, the quorum slot, or an executor. A store failure is not a refusal: the consumer retries the read briefly, and a
store that stays unreadable fails the consumer without acknowledging the message, so the broker redelivers it after restart. An
Owner-only development park still re-reads the same receipt at admission.

Workflow audit uses each ActionType's `x-fdai-redact` paths. Redacted fields render as `[REDACTED]` and never enter the Process
journal. Because the workflow runtime has no secret custody provider, an enforce action whose resolved params include a redacted
field fails before typed dispatch. Secret-bearing workflow steps remain unavailable until a dedicated custody seam can supply the
value without persisting it in audit or replay state.

ChangeWindow evaluation follows the ontology vocabulary: `reviewed` and `active` are effective statuses; `allow`, `maintenance`,
and `emergency` permit the gate; `freeze` and `quiet` block it. Malformed, out-of-range, or truncated evidence remains blocked.

Recovery is composed from focused `recovery_coordinator_*` stage modules plus [`workflow_action_outcome.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/workflow_action_outcome.py), so no module owns more
than one stage. The ordering in [`recovery_coordinator.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/workflow/recovery_coordinator.py) stays authoritative, and a stage module holds evidence and collaboration
seams only: none grants execution, approval, or effect-verification authority.

## 6. Governance

- **Shadow-first.** Every workflow ships `default_mode: shadow`: it judges and
  logs each step without mutating. Promotion to enforce is an explicit,
  separately reviewed governance PR that measures the workflow's
  `promotion_gate` on the frozen scenario set.
- **HIL through Var, audit through Saga.** A step whose `ActionType` routes to
  HIL goes through the approver principal (Var); every terminal outcome is
  audited by Saga. Process automation adds no new approval or audit surface.
- **Human override applies.** An operator override on a rule that gates a step
  suppresses that step's execution on the override scope while the evaluator
  keeps recording what it would have done, feeding the discovery loop.
- **Fork customization by injection.** A fork adds its own workflows under its
  catalog root and registers them through the same loader seam; it never edits
  `core/`.

### 6.1 Approver assignment

A workflow step that routes to HIL needs a concrete answer to "who approves,
and how are they reached". Process automation does not add a new approval
surface; it bridges a workflow to the existing HIL machinery through the
[`WorkflowApprovalPlanner`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/workflow/approval.rs).

Given a `Workflow`, the planner produces a deterministic, read-only
`ApprovalPlan` - one `StepApproval` per step:

- **Is it a gate?** A step is an approval gate when its `ActionType`
  `ceiling_by_tier` has any `enforce_hil` tier, or its `prod_downgrade`
  collapses to `enforce_hil`. This is the same source of truth the risk-gate
  uses; the planner never invents a second rule.
- **Who approves?** The required human role is the highest `min_role` across the HIL tiers, resolved through RBAC
  [`GroupMapping`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/rbac/resolver.rs) to `aw-approvers` or `aw-owners`; ordinary gated steps retain no-self-approval.
  An explicitly selected full-authority development profile may instead use Owner, effective quorum one, and same-human approval for ActionType and explicit approval steps only after a trusted current binding matches the exact workflow version, step, original role, quorum, and no-self-approval value.
  Audit retains the original requirements, a missing or mismatched binding blocks profile use, typed records use the public contract-model facade, and digest helpers grant no authority.
- **How are they reached?** The A1 `hil_approval` route may dispatch through the
  [`HilChannel`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/ports/fdai-ports/src/migrated/providers/hil_channel.rs)
  seam. Teams Bot delivery and the separate authenticated callback are distinct from
  [Slack's outbound-only Block Kit post](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/chatops/slack_adapter.rs),
  selected by a [fail-closed binding](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/chatops/slack_binding.rs).
  Slack `poll` remains pending; a local post or receipt cannot complete a workflow approval.
  Durable repost reconciliation and browser actor binding remain open under
  [Channels and Notifications](../interfaces/channels-and-notifications.md).
  Email is a send-only alert lane, never an A1 approval back-channel.

An unavailable notification route lowers only workflows and incident paths that require that
route. The runtime reports the gap and keeps unrelated read, deny, queue, and shadow paths
available; it never treats a missing channel as delivered approval or a successful notification.

The plan supplies the role and channel assignment. In enforcement mode, the approval provider
parks one HIL slot per quorum member in the shared durable StateStore. A revision compare-and-set
records the exact Process, step, required role, normalized principal, decision, receipt, and time
with a Var audit entry before the receipt projection. Both the signed callback and `approve_hil`
recheck the required role and no-self-approval. One case-insensitive principal cannot claim two
slots. The Process can resume from the authoritative decision even when receipt projection is
interrupted. The headless runtime and production Operator API bind this provider; interactive local
enforcement also requires its durable database and Azure event transport. The specific on-call OID
and channel card remain integrations of
[`HilResumeCoordinator`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/hil_resume/coordinator.rs) and
[`OnCallResolver`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/oncall/resolver.rs); no second approval authority is added.

## 7. Loader and CI validation

[`load_workflow_catalog`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/workflow.rs) is
pure I/O plus validation, mirroring the `ActionType` and ObjectType loaders. It
fails closed: any issue in any file raises a single aggregated error carrying
every issue across every file. It cross-references each `action_type_ref` and
`compensated_by` against the `ActionType` catalog and each `guard_rule_ref`
against the rule catalog, and it enforces the upstream shadow-default policy.
The entry point loads the catalog at startup so a malformed workflow blocks
boot rather than surfacing at first dispatch.

### 7.1 Shared validation owner design

The `Workflow` model, workflow enums, trigger registries, `PromotionGate`, JSON
Schema, and pure `load_workflow_from_mapping` validator live in
[`fdai_service_contracts.workflow_catalog`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/workflow_catalog).
Core keeps the file-system catalog loader and YAML vocabulary loaders, then
re-exports the moved classes from the historical modules so object identity is
preserved. The Operator imports only the shared package. It does not import
Core.

Core materializes one revision-fenced validation-context projection,
`operator-projection:workflow:workflow.validation-context`, next to the
existing workflow palette and catalog projections. The projection carries the
ActionType names, rule ids, signal-type registry, workflow-trigger-event
registry, schema version, and catalog digest used to validate a posted draft.

**Critique.** A second Operator-only copy of the model or schema would let the
Console validate a draft that Core later rejects, and importing Core into the
Operator would break the independent-service boundary. A generic materialized
projection read is also insufficient because validation is computed from the
posted draft and must not require a pre-existing per-draft projection.

**Revision.** `POST /workflows/validate` is a dedicated Operator read handler.
It parses a bounded JSON object, reads the validation-context projection, runs
the shared validator, and returns the same `valid`, `issues`, and
`yaml_preview` contract the catalog loader uses. Missing, stale, or unreadable
validation context returns `200` with `valid: false` and a
`validation_context_*` issue so the Console keeps Save disabled. Malformed
request bodies remain `4xx`. The route writes no state and grants no
authority.

## 8. Authoring surface (console workflow-builder)

An operator authors a custom business process through the console's
**workflow-builder** view, not by hand-writing YAML from memory and not by
filling a multi-section form. The surface maps the process onto the ontology
and uses a bounded authoring contract: it validates, previews, and visualizes;
an explicit save creates only a principal-owned private `draft`. Publishing,
binding, enabling, and execution remain separate reviewed paths.

Step editors and other authoring groups are structural panels, not data cards. They use editor or
section semantics because they have no drill-down destination; data cards remain reserved for
summaries that link to an owned detail or evidence view.

The view has two modes. The default is a **read-only published-definition
workspace**: authoritative source and revision lead into four selected-workflow
facts, ownership and filter controls, a catalog rail, an ordered contract path,
a safety inspector, the raw catalog YAML disclosure, and principal-scoped run
history. The facts count authored approval steps separately from HIL-gated
ActionTypes and report the reviewed catalog state or the definition lifecycle,
never a fixed validation result. Text, ActionType category, and step-kind
filters narrow presentation only. The contract path shows readable schedules
(catalog schedules run in UTC), parallel branches, decision outcomes, and
failure and compensation paths. An action step's inspector links to its
promotion status, and run history links each Process to its journal without
offering a start control. Optional principal
definitions and Python-task capabilities degrade independently, so they never
hide an available built-in catalog. A single **"Design a new workflow"** entry opens the conversational designer.
**"Copy to new draft"** opens the same designer on a shadow copy of the selected
workflow, which is validated again before a private save. Both authoring modes
are URL-backed (`mode=new`, `mode=python`), and selection updates browser
history in place so Back restores the prior selection without discarding filters.

### 8.1 Conversational designer

The designer is a **chat that co-designs the workflow with the operator**, not a form. Its
deterministic interview engine asks plain-language questions, restates understanding, and offers
option chips without inventing mutations outside the `ActionType` palette. Free-text meaning comes
only from verified server-owned semantic judgment; a text-only browser call does not use lexical
fallback ([`workflow-builder.chat.ts`](../../../console/src/routes/workflow-builder.chat.ts)).

The engine walks a fixed set of stages
(`welcome -> need_action -> need_trigger -> confirm_plan -> offer_extra ->
confirm_safety -> confirm_name -> ready`) and, at each turn, returns one bot
message: a short explanation of what it now understands, the next question,
and clickable **option chips** whose values are echoed back to the engine.
Design properties:

- the welcome turn shows **worked examples** as text (e.g. "every week,
  rehearse a DR failover"), so the operator sees what kinds of processes are
  expressible. Typed text is kept as the workflow description and never selects
  an `ActionType` or trigger;
- while the designer asks for an action, a **searchable ActionType picker**
  lists the full reviewed palette with category, rollback contract, HIL tiers,
  and irreversibility. Search and category filters are presentation only, and
  nothing is selected until the operator clicks an entry;
- interview questions, chips, and signal labels come from the route message
  catalog with English fallback, while ActionType names, signal types, and the
  generated description stay canonical machine values;
- a verified semantic workflow judgment may prefill exact trigger and `ActionType` identities
  through [`suggestDraftFromJudgment`](../../../console/src/routes/workflow-builder.intent.ts).
  It requires confidence of at least `0.75`, no ambiguity, and `execution_authority=false`;
  unknown or duplicate identities leave the fields for the interview;
- after each answer the engine **restates its understanding** as one plain
  "when -> do" sentence, and at `offer_extra` it proposes further steps
  (another action, a guard, a notification) as chips the operator accepts or
  declines;
- inferred actions and triggers never advance without an explicit
  `confirm_plan` turn. When more than three distinct actions match the bounded
  proposal, the confirmation discloses that additional actions were omitted;
- `confirm_safety` states the fail-closed behavior, shadow posture, and
  promotion thresholds. The operator can record an `anti_scope` boundary
  before naming the workflow;
- the workflow name is **auto-suggested** from the goal (a snake_case id) and
  confirmed in one turn, so the operator never has to invent an identifier.

At the `ready` stage the UI
([`workflow-builder.chatpanel.tsx`](../../../console/src/routes/workflow-builder.chatpanel.tsx))
runs the existing validate + preview path on the accumulated draft and renders,
inline in the chat:

- an **inline flow-map visualization** (`when -> do -> ... -> done`) that draws
  the workflow as the node chain the operator will recognize from
  [`mocks/ui/workflow-builder.html`](../../../mocks/ui/workflow-builder.html),
  so the chat shows how the process will actually run;
- the **canonical YAML** as a copyable code block, presented as "here is the
  workflow I generated";
- **separate validation and history results**: `POST /workflows/validate` checks
  structure and catalog references only, while the authenticated principal-scoped Process
  projection summarizes at most 20 durable, non-synthetic historical records, exact targets, and
  observed workflow states. Neither result predicts a substrate mutation or grants authority;
- an explicit **Save private draft** action that calls
  `POST /workflows/definitions` with confirmation and creates a private
  `draft`. The saved definition isn't runnable and doesn't appear in
  Operations;
- a collapsible **Edit validated draft** surface for action steps. It supports
  ActionType replacement, insertion, removal, ordering, step ids, guard and
  recovery references, primitive parameters, trigger metadata, anti-scope,
  and promotion thresholds. Every edit invalidates the prior save result and
  reruns the same server structural validation after a short debounce;
- tab-scoped draft recovery in bounded `sessionStorage`. Defensive decoding
  drops malformed or oversized records instead of loading an untrusted draft.
  **Start a new draft** discards the tab session explicitly;
- the git-native next step: use the refreshable GitHub App credential provider to copy the YAML into
  `rule-catalog/workflows/<name>.yaml` and open an idempotent remediation PR.

Additional-step suggestions remain bounded to actions matched from the stated
goal plus communication follow-ups. The builder doesn't fill suggestion rows
with unrelated mutations merely to represent every ActionType category.

The engine's pure, stateless pieces are split into sibling modules so each has one axis of change and is unit-testable without a DOM: the
chip / form-slot builders and the option-token grammar
([`workflow-builder.chat.builders.ts`](../../../console/src/routes/workflow-builder.chat.builders.ts)), the inline-markdown tokenizer
([`workflow-builder.richtext.ts`](../../../console/src/routes/workflow-builder.richtext.ts)), and the flow-map derivation
([`workflow-builder.viz.ts`](../../../console/src/routes/workflow-builder.viz.ts)). The operator's own typed text is echoed as plain text
(never through the markdown parser), and only the newest turn's chips stay interactive so a stale suggestion cannot corrupt a later stage.

Three Reader-gated Operator API routes back validation and browsing as pure
projections that write no state (see
[`workflow`](https://github.com/dotnetpower/fdai/tree/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/operator-service/src/migrated/families/workflow)):

- **`GET /workflows/catalog`** - the built-in Workflow catalog. A read-only
  projection of the loaded `Workflow` catalog carrying each workflow's full
  content (trigger, steps, promotion gate, `step_count`, and the canonical
  YAML) so the console can list and inspect shipped processes before an
  operator drafts a new one.
- **`GET /workflows/action-types`** - the `ActionType` palette. A projection of
  the loaded `ActionType` catalog (name, category, `rollback_contract`,
  `irreversible`, `default_mode`, and the tiers whose ceiling escalates to HIL)
  so the builder offers a typed dropdown per step. Picking from the palette is
  what makes a step's `action_type_ref` resolvable at load time - the builder
  cannot invent an unknown reference.
- **`POST /workflows/validate`** - a pure function that runs the same
  [`load_workflow_from_mapping`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/workflow_catalog/loader.rs)
  the catalog loader uses (JSON Schema + the `Workflow` pydantic structural
  invariants + `ActionType` / rule / trigger cross-references), and returns the aggregated
  issues plus a canonical YAML preview. It reads
  `operator-projection:workflow:workflow.validation-context`, mutates nothing,
  and creates no PR. If that context is missing, stale, or unreadable, the
  route still returns `200` with `valid: false` and an explicit issue rather
  than `503`.

The catalog and palette are materialized from reviewed catalog snapshots. Draft
validation is computed per request from the shared validator and the durable
validation-context projection.

The console keeps the privileged read-only invariant ([app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md)):
the palette and catalog are GETs through the GET-only `OperatorApiClient`, validation is pure, and saving writes only a principal-owned
private authoring record. The save route never receives the executor identity and cannot publish, bind, enable, or run the definition. A
committed draft or binding returns the Operator store revision and appears only in that principal's
Mine or My automations read projection; built-in rows are seeded from the reviewed workflow catalog
and remain read-only to principals. Database triggers refuse any Operator-role definition insert other
than a private user draft, and any Operator-role binding that references another principal's private
definition. A valid draft also yields YAML the operator can propose at `rule-catalog/workflows/<name>.yaml` through the git-native path. New catalog
entries remain locked to `shadow`; promotion to enforce stays the separate governance PR of [section 6](#6-governance).

### 8.2 Dynamic runtime view

The **Processes** console route renders running and completed workflow instances
without embedding architecture-review logic in the frontend. The projection path is:

```text
Workflow -> Process snapshot + journal -> ontology projection
         -> ontology datasource -> ReportSpec -> ViewSpec
         -> RenderedView API -> generic console widgets
```

Each artifact has one responsibility:

- **Workflow** declares execution and control flow. It does not contain UI layout.
- **Process snapshot and journal** are the authoritative mutable state and history.
- **Ontology projection** gives the runtime state typed domain meaning and links.
- **ReportSpec** selects bounded datasets and widget data from the projection.
- **ViewSpec** maps a workflow reference to report regions and column spans. It is
  catalog-as-code under [`rule-catalog/views/`](../../../rule-catalog/views/).
- **ViewEngine** resolves the Process, matching ViewSpec, and reports into a bounded
  `RenderedView`. Reader-gated `GET /views/process` and
  `GET /views/process/{process_id}` expose the list and workflow-specific detail
  projections. `GET /views/process/{process_id}/events` returns the authoritative
  snapshot and append-only event journal for every Process, including workflows
  that don't register a ViewSpec.
- **Generic console renderer** supports the approved widget vocabulary only. It
  never turns arbitrary ontology properties into executable UI or action buttons.

The **Processes** route lists principal-scoped runs, summarizes active, completed, and failed
counts, and renders the selected Process timeline from oldest event to newest. Its authoritative
control projection joins the current Process revision, append-only events, and pinned reviewed
Workflow step. It shows wait deadlines, durable Var approval role, revision, counted receipts and
remaining quorum, decision outcomes, parallel branch receipts with the fixed all-branch join, and
gate evidence state.

The route renders only the resume, cancellation, or retry request that the
Operator API permits for the authenticated role and current revision. Every `POST` carries
`If-Match` and a stable idempotency key, and the workflow runtime rechecks authority and state.
Operator API acceptance is displayed as pending runtime review, never as operational success.
Stale, unavailable, unauthorized, self-approval, timeout, and invalid-transition states expose no
optimistic success. Human approval stays on the separate Var-owned Approvals route, so the Process
requester never receives a self-approval shortcut. The screen still exposes no start or direct
execute button.

An operational-planning Process also folds its append-only `planning.phase.recorded` child events
into a Planning Room inside the same detail route. The projection shows accountable agents,
candidate ActionTypes, expected ranges, constraint and simulation receipts, rejected reasons,
selection margin, and human-review status. It is rebuildable from the journal, adds no route, and
contains no approval or execution control.

The architecture map remains separate. It visualizes the actual infrastructure
topology returned by the inventory graph. Process views visualize workflow state
and domain projections. Neither surface is the source of truth for the other.

### 8.3 Workflow apps and menu exposure

A workflow that needs a reusable read surface registers a **WorkflowApp**
manifest separately from its Workflow and ViewSpec. The manifest controls
discovery only. It never adds execution logic, an action button, JavaScript, or
an arbitrary backend route.

The console exposes one stable **Workflow apps** entry in the Operations domain.
That hub lists the published manifests visible to the current principal. Each
app uses `/workflow-apps/{app_id}` and reuses the generic Process list, journal,
ViewSpec, ReportSpec, and widget renderer filtered by `workflow_ref`. A generated
workflow never becomes a new compiled `ConsolePanel` by itself, so runtime
catalog growth cannot change the frontend bundle or flood the Activity Bar.

The manifest lifecycle controls exposure:

- `draft` manifests remain visible only in authoring and never enter Operations.
- `shadow` manifests may provide a workflow-specific Process detail ViewSpec,
  but don't appear in the Workflow apps hub.
- `published` manifests appear in the hub after workflow, ViewSpec, and role
  cross-references validate.
- `retired` manifests leave navigation while existing audit and Process deep
  links remain readable.

`WorkflowApp` ids and routes are permanent machine references. The launchpad, catalog, detail,
automation, chat, and Python-task views localize labels through parity-checked route catalogs with
English fallback; workflow ids, serialized values, and validation results remain unchanged. The read
API returns only manifests authorized for the principal; browser hiding is not access control. New
interaction models or executable frontend code use build-time `EXTRA_PANELS`, an injected
`ReadPanel`, and a separate reviewed release, never conversation-generated remote code.

## 9. Relationship to agent-workflows.md

[agent-workflows.md](../agents/agent-workflows.md) is the design reference: the twelve
workflows, their agents, their sequence diagrams, and their exit criteria. This
document is the implementation contract those workflows compile into. The two
stay in sync: a new workflow lands as a doc entry in agent-workflows.md and a
catalog YAML under [`rule-catalog/workflows/`](../../../rule-catalog/workflows),
in the same PR.

## 10. Anti-patterns

- **A workflow that declares a new mutation primitive.** Steps reference the
  existing `ActionType` catalog; a missing capability is an upstream
  `ActionType` PR, not an inline step body.
- **A state-changing step that bypasses the risk-gate.** Every action step re-enters the typed
  pipeline. Evidence and control steps cannot call an executor.
- **An always-on process orchestrator.** Processes are event-driven and
  scale-to-zero; a polling daemon contradicts the app shape
  ([app-shape.instructions.md](../../../.github/instructions/app-shape.instructions.md)).
- **A workflow that ships `enforce`.** Upstream workflows are shadow-first;
  enforce is a separate gated promotion.
- **Partial state on failure with no compensation.** A non-reversible step
  without `compensated_by` MUST route failure to HIL, never leave the target
  half-changed.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/process-automation.md) |
