---
title: Recovery and Chaos Enforcement
---
# Recovery and Chaos Enforcement

This document defines how FDAI turns a grounded causal hypothesis into a recoverable action plan
and how an approved chaos experiment can run in enforcement mode without exceeding its impact
scope. Recovery and experiment execution reuse the existing ActionType, workflow, safety check,
approval, executor, and audit contracts.

> **Authority boundary:** Impact analysis can preserve or lower autonomy. It cannot promote an
> action, approve an experiment, or replace the authoritative promotion registry.
>
> **Chaos boundary:** Loki proposes experiments and every chaos enforcement run requires human
> approval. Thor remains the sole privileged executor, Var remains the independent approver, and
> Vidar owns rollback and recovery control.
>
## Design at a glance

FDAI calculates an expected impact scope from the ontology graph, compiles a recovery plan before
any mutation, and asks for one decision covering injection, stop, rollback, and verification. The
runtime then compares observed impact with the approved envelope continuously. Exceeding any bound
stops the experiment and starts the already authorized recovery path.

![Design at a glance. The main stages are Grounded causal hypothesis, DecisionCase, Fresh ontology graph, ImpactEnvelope, RecoveryPlan, Dry run and approval, Thor executes, Continuous impact guard, Verify expected effect, Vidar recovery control, Thor compensation actions, ObservedOutcome and audit.](../../diagrams/generated/fdai-roadmap-decisioning-recovery-and-chaos-enforcement-01.en.svg)

## Ontology contract

The design reuses `DecisionCase`, `ActionOption`, `ExpectedEffect`, `Experiment`, `Process`,
`ActionRun`, `ObservedOutcome`, `RecoveryObjective`, `ServiceObjective`, `Resource`, and
`Workload`. It adds two immutable objects.

### `ImpactEnvelope` ObjectType

`ImpactEnvelope` is the approved upper bound for one action or experiment. Forseti owns the
accepted envelope because it is decision evidence; Loki can propose inputs but cannot approve its
own predicted impact.

| Property | Type | Meaning |
|----------|------|---------|
| `id` | string | Stable id from decision, graph revision, target set digest, and envelope version. |
| `decision_case_id` | string | Immutable decision context that accepted the envelope. |
| `graph_revision` | string | Inventory and operating-model revision used for impact traversal. |
| `target_set_digest` | string | Digest of the allowed direct targets. |
| `affected_set_digest` | string | Digest of the maximum direct and indirect affected set. |
| `max_affected_resources` | integer | Hard resource-count ceiling. |
| `max_dependency_depth` | integer | Maximum ontology traversal depth. |
| `max_duration_seconds` | integer | Hard time in the mutated state. |
| `objective_bounds` | json | Typed SLI degradation bounds and evaluation windows. |
| `required_signals` | json | Signals that should appear if the mechanism is correct. |
| `forbidden_signals` | json | Signals that immediately stop the run. |
| `telemetry_requirements` | json | Required providers, freshness, and sample cadence. |
| `uncertainty` | number | Residual uncertainty in `[0, 1]`; unknown values use `1`. |
| `expires_at` | datetime | Time after which topology and readiness should be evaluated again. |

The digests do not replace the bounded resource list retained in the decision evidence store. They
provide stable audit and replay handles without placing a large topology snapshot on the event bus.

### `RecoveryPlan` ObjectType

`RecoveryPlan` is a compiled, version-pinned sequence that returns the target to an acceptable
state. Vidar owns the plan and its readiness status. Every mutation still executes through Thor.

| Property | Type | Meaning |
|----------|------|---------|
| `id` | string | Stable id from decision, target, workflow version, and catalog digest. |
| `strategy` | string | `rollback`, `compensate`, `state_forward`, `failover`, or `restore`. |
| `status` | string | `draft`, `ready`, `stale`, `executing`, `verifying`, `recovered`, `escalated`, or `failed`. |
| `workflow_ref` | string | Versioned workflow used for recovery. |
| `action_type_refs` | json | Ordered recovery ActionTypes and pinned versions. |
| `compensation_order` | json | Reverse dependency order for already applied steps. |
| `impact_envelope_id` | string | Envelope that bounds both injection and recovery. |
| `recovery_objective_ref` | string | RTO/RPO objective the plan should satisfy. |
| `verification_probes` | json | Independent health, SLI, and state checks. |
| `last_rehearsed_at` | datetime | Latest successful rehearsal using the same mechanism version. |
| `expires_at` | datetime | Readiness expiration based on topology and provider drift. |

A plan marked `ready` has resolved every ActionType, validated arguments, completed dry-run, fresh
verification probes, and a tested stop condition. A free-form runbook cannot become a ready plan.

### Recovery and impact LinkTypes

| LinkType | Endpoints | Meaning |
|----------|-----------|---------|
| `envelope_bounds_experiment` | ImpactEnvelope -> Experiment | Approved impact boundary for a chaos run. |
| `envelope_bounds_action_option` | ImpactEnvelope -> ActionOption | Approved boundary for an ordinary recovery option. |
| `envelope_protects_objective` | ImpactEnvelope -> ServiceObjective | Objective whose degradation is bounded. |
| `recovery_addresses_hypothesis` | RecoveryPlan -> CausalHypothesis | Grounded cause the plan is intended to reverse. |
| `recovery_targets_resource` | RecoveryPlan -> Resource | Direct recovery target. |
| `recovery_realized_as_process` | RecoveryPlan -> Process | Durable execution journal for the plan. |
| `outcome_evaluates_envelope` | ObservedOutcome -> ImpactEnvelope | Independent comparison of observed and approved impact. |

Each physical declaration has one concrete source and target ObjectType. Conceptual unions compile
to explicit LinkType names rather than an untyped relationship.

## Impact analysis

Impact analysis runs before dry-run and again immediately before execution. It starts from the
ActionType's declared blast-radius traversal and adds operating context.

### Affected-set traversal

The traversal computes four sets:

1. **Direct targets:** Resources the executor can mutate.
2. **Runtime dependents:** Reverse `depends_on`, `runs_on`, and `implemented_by` paths that may
   observe the mutation.
3. **Protected services:** Business services and objectives reachable from those workloads.
4. **Control dependencies:** Telemetry, identity, audit, lock, and recovery resources required to
   keep the run safe.

The traversal is bounded by link allowlist, depth, node count, edge count, byte size, and deadline.
A stale, conflicted, or truncated graph makes the envelope incomplete and blocks chaos enforcement.

### Impact feature vector

The safety check records these inputs rather than collapsing them into one unexplained score:

| Feature | Source | Safety use |
|---------|--------|------------|
| Environment and service criticality | Operating ontology | Raises approval and quorum requirements. |
| Direct and indirect resource count | Graph traversal | Enforces the hard affected-set cap. |
| Dependency fan-out and critical path position | Typed links | Detects cascade potential. |
| Error-budget and objective headroom | ServiceObjective observations | Limits allowed degradation and duration. |
| Data-plane and stateful-resource exposure | ActionType and Resource interfaces | Requires stronger recovery and approval. |
| Recovery readiness and rehearsal age | RecoveryPlan | Blocks execution when recovery is stale. |
| Telemetry completeness and lag | Evidence providers | Blocks execution when guard observations cannot arrive in time. |
| Concurrent changes, incidents, and experiments | Operating context | Prevents ambiguous or compounding interventions. |
| Graph freshness and traversal truncation | Inventory projection | Lowers authority or blocks execution. |
| Prediction uncertainty | Impact model receipt | Lowers authority as uncertainty grows. |

The existing risk table remains authoritative. These features feed never-raising ceiling axes and
preconditions; they do not create a second decision engine.

## Recovery plan compilation

Vidar compiles a plan from one selected ActionOption and its grounded hypothesis. Compilation pins:

- the exact ActionType and workflow versions;
- pre-action state or snapshot reference needed by the rollback contract;
- forward and compensation dependencies;
- per-step idempotency keys and resource locks;
- stop conditions and maximum execution time;
- verification probes, expected ranges, and observation windows;
- escalation target when the primary recovery cannot meet RTO/RPO.

Compensation order follows reverse topological order over applied steps, not merely reverse YAML
order. A cycle, unresolved dependency, missing inverse action, or untested stateful restore keeps
the plan out of `ready`.

### Pre-authorized recovery

An approved experiment decision covers the bounded injection plus its stop, rollback,
compensation, and verification sequence. This lets Vidar start recovery immediately when a stop
condition fires without waiting for another human response while the fault is active.

Pre-authorization is valid only inside the same target set, ActionType versions, time box, and
impact envelope. A recovery that needs a wider scope, a destructive action, a different failover
target, or an expired plan pauses and requests a new approval.

## Chaos enforcement eligibility

Chaos can run in enforcement mode after every gate below passes. "Enforcement" means the approved
experiment injects a real fault; it does not mean autonomous experiment approval.

| Gate | Required evidence |
|------|-------------------|
| Catalog | Scenario schema valid, source provenance present, injector and probe registered. |
| Promotion | Scenario and every mutation ActionType are promoted by the authoritative registry. |
| Causal purpose | Named hypothesis, mechanism, expected signals, and refutation query. |
| Target | Explicit inventory targets, supported environment, owner, and maintenance window. |
| Graph | Fresh, complete, bounded impact traversal with no unresolved critical link. |
| Objectives | Sufficient error-budget and recovery-objective headroom. |
| Recovery | `RecoveryPlan.status=ready`, rehearsal fresh, rollback evidence available. |
| Telemetry | Baseline samples present and continuous guard latency below the stop budget. |
| Concurrency | No conflicting action, incident response, experiment, or protected change. |
| Safety | Dry-run receipt, locks, idempotency, kill switch, stop conditions, and audit ready. |
| Approval | Var records distinct-principal approval; production or stateful scope requires quorum 2. |

The upstream posture keeps every chaos experiment human-approved. A deployment can promote the
execution mechanics from shadow to enforce, but it cannot promote Loki into self-approval.

## Runtime state machine

An enforcement run follows a monotonic state machine:

```text
planned -> impact_checked -> dry_run_verified -> approved -> injecting
injecting -> observing -> verified -> recovering -> verifying -> recovered
injecting|observing -> stop_triggered -> recovering
verifying -> recovered|escalated|failed
```

Each transition is compare-and-swap, append-only, safe to retry, and keyed by the experiment and
target set. A process restart resumes from the last committed state and never repeats an injection
whose receipt already exists.

## Continuous impact guard

Heimdall evaluates the approved envelope throughout injection and recovery. It checks:

- observed affected resources remain a subset of the approved set;
- required telemetry remains fresh enough to enforce the stop budget;
- objective burn, latency, error rate, saturation, and availability stay within bounds;
- no forbidden signal, unexpected dependency failure, or security event appears;
- the injector and recovery backends remain reachable;
- elapsed time remains below the hard duration.

Any unknown value on a required guard is unsafe because FDAI can no longer prove containment. The
guard publishes a typed stop event. Vidar owns recovery control, and Thor executes the already
authorized recovery ActionTypes.

## Recovery verification

Stopping the injector is not recovery. Heimdall independently checks all declared postconditions:

1. The mutation or injected fault is absent.
2. Direct target health returned to its accepted range.
3. Protected service objectives recovered within the declared window.
4. Indirect affected resources no longer show the predicted propagated symptoms.
5. No compensation or rollback step remains partial.
6. The recurrence window closes without the same causal fingerprint.

The terminal outcome is `recovered`, `partially_recovered`, `not_recovered`, or `unscorable`.
Only `recovered` with complete telemetry can count as positive promotion evidence.

## Promotion and automatic demotion

Promotion evidence keeps mechanics, detection, containment, and recovery separate:

| Measure | Example acceptance criterion |
|---------|------------------------------|
| Detection | Expected signal observed within its declared latency budget. |
| Containment | Zero resources outside the envelope and zero forbidden objective breaches. |
| Recovery | Recovery completed within RTO with every verification probe passing. |
| Repeatability | Minimum samples and days met across the frozen scenario set. |
| Decision quality | False-positive, missed-stop, and policy-escape rates within configured limits. |

The criteria are configuration and should be set before the observation period. Any policy escape,
out-of-envelope impact, missed stop, rollback failure, stale graph, or material detector regression
automatically returns the scenario and affected ActionTypes to shadow mode.

## SRE scenario application

The design supports the S1-S14 pack without hard-coding those identifiers into core:

- **Kubernetes faults:** The envelope follows workload, service, ingress, and objective links;
  recovery verifies replicas, rollout, endpoints, and service-level signals.
- **VM stress and network delay:** The envelope includes host dependents and control-plane access;
  recovery verifies process exit, queue discipline, memory, CPU, and dependency latency.
- **Database saturation:** The plan protects data integrity, stops load, cleans test data, and
  verifies credits, throughput, latency, and connection recovery.
- **Rate limiting:** The hypothesis distinguishes demand, quota, provider, and deployment changes;
  recovery can stop load, apply backoff, switch a promoted route, or request quota action.
- **Gateway cascade:** The graph predicts downstream propagation and verifies both backend health
  and external service objectives.
- **Bad deployment:** Recovery pins the prior revision, performs forward rollback, and verifies the
  rollout plus dependent service health.
- **Drift and alert triggers:** Non-fault scenarios use the same hypothesis and recovery contracts
  but do not require an Experiment or injector.

## Governed execution path

Live catalog runs from `scripts/catalog/run-catalog-scenario.py --run`, `--run-sweep`, or
`--run-all` go only through `GovernedChaosExecutionAdapter`, the implementation of the chaos tool's
`GovernedChaosExecution` seam. The command submits the same typed `tool.run-chaos-experiment`
request that the chaos tool's enforce path delegates, but it still calls the adapter directly.
Routing it through the Core proposal, risk gate, Var approval, and Thor pipeline remains open. The
raw reference-sweep driver was removed, and the detection-latency driver now runs one selected
catalog or reference scenario through the same adapter when deployment bindings are present.

**Detection-latency measurement (decided 2026-09-29).** The governed harness does not poll for the
expected signal during the fault hold. In-fault polling would add probe traffic to the blast window,
contend with the stop-condition guard, and change what `detected` means. Latency is instead the
difference between the injection start and the detector's own authoritative first-observation time
for the expected signal, read after the hold within the `[injection start, hold end]` window. A
probe that cannot return that authoritative time reports latency as unknown. It never substitutes
the hold duration or its own read time, and the `detected` verdict keeps its current meaning.

- **Selection:** `--run` accepts a catalog id or a reference scenario id, and `--run-sweep` selects
  the reference sweep in demo order. `fdai.core.chaos.reference_sweep` maps each reference scenario
  to the `mild` catalog entry that raises the same `expected_signal`, and the catalog entry's
  parameters, blast-radius cap, and rollback note govern the run. Selection grants no authority: an
  unpromoted, unbound, or target-unresolvable selection refuses like any other enforce request.

- **Bindings:** A deployment supplies `GovernedChaosBindings` through exactly one
  `fdai.governed_chaos` entry point named `catalog-scenario`. The bindings name the durable state
  store, the ActionType mode source, the scenario promotion ledger, the Var approval verifier, the
  run planner for Vidar's recovery plan and Heimdall's guard, the Thor recovery dispatcher, the
  independent recovery evidence collector, and a distributed logical-target lock. Upstream ships
  no provider, so an unbound checkout refuses enforcement with exit status 3 and a structured
  refusal report before substrate access.

### Scenario-lab provider package design

The scenario-lab binding is an optional installable extension package, `fdai-governed-chaos-provider`,
under `extensions_rs/governed-chaos-provider/`. It registers exactly one Python entry point:

```toml
[project.entry-points."fdai.governed_chaos"]
catalog-scenario = "fdai_governed_chaos_provider:build_governed_chaos_bindings"
```

The package follows the fork-customization seam: Core owns the `GovernedChaosBindings` Protocol and
the adapter; the extension supplies concrete collaborators through dependency injection. Installing
the package makes the provider discoverable, but it does not enable a run, promote a scenario,
grant approval, or select an Azure target. The protected scenario-lab workflow installs workspace
packages only for an approved apply with `run_reference_sweep=true`, so plan-only runs still perform
no live chaos work.

**Initial design.** Bind every collaborator from deployment configuration and the existing durable
state store:

- `PostgresStateStore` is the Saga-audited run store and audit chain source.
- `StateStoreActionPromotionRegistry` is the ActionType mode source. Missing or unverifiable
  promotion returns `shadow`.
- `ScenarioPromotionLedger` is loaded from a reviewed JSONL promotion-evidence file emitted by the
  existing governed promotion path. The provider never writes this ledger and cannot promote a
  scenario.
- The Var approval verifier reads one bounded approval record from `StateStore` by approval
  reference. It requires the exact scenario id, run id when present, target digests, approver ids,
  initiator id, intent (`enforce` or `closure`), and an unexpired `Var` principal.
- The run planner reads one prepared plan record from `StateStore`. The record supplies Vidar's
  recovery plan, Heimdall's guard profile, dry-run receipt, causal and refutation references,
  owner reference, and readiness booleans. The planner cannot assert promotion, approval, lock,
  idempotency, or audit readiness.
- The Thor recovery dispatcher consumes a pre-authorized recovery dispatch receipt from `StateStore`
  for each recovery action and idempotency key. Dispatch acceptance alone is not success.
- The independent recovery evidence collector reads fresh Heimdall probe observations from
  `StateStore` after recovery. A missing probe or incomplete telemetry makes recovery unscorable.
- `PostgresAdvisoryResourceLock` supplies the distributed logical-target lock.

**Critique.** The initial design could still be misread as a provider-owned authority path if the
extension accepted broad environment values, synthesized recovery dispatch receipts, or treated a
pre-recorded dispatch receipt as recovery success. It also left the scenario-lab target selector
implicit, which could let a protected runner carry the package but point at an unintended lab.

**Revision.** The provider accepts only bounded references and immutable roots:

- A single scenario-lab target binding id comes from the protected workflow input context and must
  match the prepared plan record. Tenant, subscription, resource group, host name, and resource ids
  remain in deployment variables or state-store records and are never committed.
- The provider refuses construction when the promotion ledger path is absent, unreadable, or
  malformed; the resulting CLI refusal occurs before substrate access.
- Approval, plan, dispatch, and evidence records are read-only inputs. The provider appends no
  promotion evidence and does not write a successful recovery outcome. `GovernedChaosRunner` records
  success only after recovery dispatch succeeds and independent Heimdall evidence verifies all
  postconditions.
- The seven safeguards remain independently sourced: stop condition from the ActionType request,
  tested rollback from the plan, blast-radius limit from the scenario and mutation-scope check,
  successful dry run from the plan, logical-target lock from PostgreSQL advisory locks, stable
  idempotency from `catalog_enforce_request`, and two-phase audit from the state-store run/audit
  transitions.
- Scenario eligibility continues to require both runtime catalog membership (`load_promoted`) and
  the authoritative promotion ledger reaching `enforce_eligible`. The provider cannot move a
  scenario from `collected` to `promoted`, and it cannot turn shadow evidence into enforcement.

The exact operator handoff for #1207 is therefore:

1. Promote only the selected `aks-pod-cpu-spike` catalog scenario through the existing governed
   promotion path, retaining the JSONL evidence ledger and the ActionType promotion receipt.
2. Dispatch the protected `sre-demo-lab` workflow on the exact protected `main` commit with
   `action=plan`, review the refreshed plan, then dispatch `action=apply` with the same approved
   commit, expiry, `run_reference_sweep=true`, `scenario_id=aks-pod-cpu-spike`, and the current
   approval reference.
3. Let the workflow run exactly one governed fault. Record the Store Demo storefront readback and
   the governed recovery receipt. If recovery is unverified, keep the target locked until a
   separate Var-approved closure records manual recovery.
- **Targets:** Each run targets the canonical identity of the resource its `target_type` mutates:
  the VM for `vm` and the workload pods for `pod`, `disk`, and `dns`. Other target types are
  refused. Every factory-built injector declares the resources it mutates, and each target must be
  exactly the one resource its injection mutates, so a run with an unapproved mutation or a surplus
  target is denied and no resource is injected twice.
- **Authority:** The adapter derives promotion, approval, the ActionType tier ceiling, locks,
  idempotency, and audit readiness from their authoritative sources, and the deterministic
  eligibility check decides. Catalog runs are T0 requests, the `shadow_only` ceilings for T1 and T2
  deny enforcement, and a request without a recognized tier is denied. A request-supplied approval
  reference is only a claim that the verifier must confirm.
- **Concurrency and restart:** The run id binds the request idempotency key, scenario, and target
  set. Only the writer whose compare-and-swap applies `injecting` may inject. A durable per-target
  claim denies a new run until the holder verifiably left nothing live: it recovered, it was denied,
  or it failed without attempting an injection. An injection call that raises, such as a client
  timeout after the provider accepted the change, counts as injected: the harness rolls it back and
  the run passes through recovery, so the target is released only after independent verification.
  An escalated run, a run that failed after an attempted injection, and a run orphaned by a stopped
  process keep their targets. A terminal run replays its recorded outcome,
  an interrupted run resumes recovery without injecting again, and a catalog sweep halts after any
  run whose rollback is not verified.
- **Closure:** After manual recovery, `run-catalog-scenario.py --close <scenario> --confirm-closure
  --closure-reason <text>` releases a held target only through a separate closure decision. The
  approval comes from `FDAI_CHAOS_CLOSURE_APPROVAL_REF`, and the verifier's `verify_closure` must
  confirm a distinct Var approver with the `closure` intent for that exact run and its targets.
  Each run binds the digest of the enforce approval that admitted it, and that approval can never
  close it. Closure is addressed by target, so it also works for an orphan whose request can no
  longer be rebuilt. Closing a run before `injecting` denies it through a compare-and-swap, and the
  exclusive `injecting` transition re-checks closure, so a closed run can never inject. The closure
  record is create-only and audited, and a refused closure is audited.
- **Outcome:** Only verified recovery reports success, and detection is a separate verdict. A run
  passes only when it recovered and validated its expected signal, so an undetected fault makes the
  command exit non-zero. A run that produced a measured experiment also lands in the run's
  `enforce-report.json`, the importable contract the durable report feed reads; a refused,
  replayed, or errored run contributes no record, so the report never carries an unmeasured result.

Example: `--run <scenario> --confirm-enforce` without a current Var approval -> typed
`tool.run-chaos-experiment` request -> eligibility denial with `var_approval_required` -> audited
`denied` run transition -> no injection.

## Delivery status

The implementation is split into independently testable slices:

1. Add `ImpactEnvelope`, `RecoveryPlan`, and the seven typed LinkTypes.
2. Implement bounded affected-set traversal and persist its decision evidence.
3. Compile recovery workflows with reverse-topological compensation and readiness expiry.
4. Add the continuous impact guard and typed stop event.
5. Bind pre-authorized Vidar recovery control to Thor's registered recovery actions.
6. Add independent recovery verification and promotion/demotion evidence.
7. Run the S1-S14 disposable-substrate campaign in shadow, approved enforce, and forced-stop modes.

Slices 1-6 are implemented in core and covered by focused regression tests. Slice 7 is deployment
evidence: it requires promoted scenario and ActionType versions plus injected Thor, Vidar, Heimdall,
telemetry, inventory, and audit bindings. Enabling an environment flag does not substitute for
those bindings. The [governed execution path](#governed-execution-path) is the only seam that binds
them, and upstream ships no provider.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/recovery-and-chaos-enforcement.md) |
| Causal hypotheses and evidence grades | [Causal Incident Graph](../rules-and-detection/causal-incident-graph.md) |
| Shared service, objective, and outcome meaning | [FDAI Operating Ontology](../architecture/operating-ontology.md) |
| Action safety declarations | [Action Ontology](action-ontology.md) |
| Workflow journal and compensation | [Process Automation](process-automation.md) |
| Baseline safety classification | [Risk Classification](risk-classification.md) |
