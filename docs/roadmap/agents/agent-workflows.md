---
title: Agent Workflows
---

# Agent Workflows

Use this guide to review the thirteen cross-agent workflows that the pantheon composes into product-level
capabilities. Each workflow names its participating agents, its trigger,
its end-to-end sequence, and its exit criteria. Every workflow ships in
shadow mode first ([agent-pantheon-implementation.md § Wave 7](agent-pantheon-implementation.md#11-wave-7---cross-agent-workflows-in-shadow))
and is promoted per-workflow after Wave 8 measures its KPIs.

> **Scope:** the workflows are customer-agnostic. Concrete resource names
> in examples are placeholders
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **Contract:** every step is a pub/sub event on a schema-checked topic
> (see [agent-pantheon.md § 6.1](agent-pantheon.md#61-typed-port)). No
> workflow uses direct RPC between agents. HIL steps go through Var; audit
> goes through Saga. There are no shortcuts.
>
> **Machine-readable form.** Shipped executable workflows live under
> [`rule-catalog/workflows/`](../../../rule-catalog/workflows) or a package-owned equivalent.
> The exact-id boundary inventory currently binds `predictive-scale` and the optional
> `cost-aware-remediation` package workflow. The other eleven design workflows remain
> metadata-only agent choreography and do not imply one file per section. Similar but differently
> named Process workflows are independent catalog entries. The schema, `Process` ObjectType, and compile-to-Runbook wiring are
> defined in [process-automation.md](../decisioning/process-automation.md).

## Implementation status

### Implementation scope

The 15 agents run these flows in the Rust runtime, in shadow by default. The tests are in
[`agent_runtime/tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs) and run against a real PostgreSQL. No flow has been checked
in a deployed installation yet. Each section below says what runs today and what isn't built.

| Flow | State | Test |
|------|-------|------|
| 1. Cost-aware fix | partial | `a_scale_out_during_a_cost_peak_needs_a_person_and_shows_why` |
| 2. Predictive scale | partial | `freyr_warns_before_a_disk_is_full_and_heimdall_settles_forecasts` |
| 3. DR drill orchestration | partial | `loki_proposes_one_drill_a_week_and_a_person_decides` |
| 4. Override -> Discovery | implemented | `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` |
| 5. Security escalation | partial | `security_events_reach_a_person_and_a_burst_becomes_one_critical_anomaly` |
| 6. Handoff -> Capability | partial | `a_problem_that_returns_after_a_fix_needs_a_person` |
| 7. Agent health degradation | partial | `a_stopped_agent_is_reported_once_and_the_roster_shows_it` |
| 8. Judgment coherence audit | partial | `forseti_repeats_its_judgments_and_reports_a_difference` |
| 9. Rollback rehearsal | partial | `a_shadow_change_rehearses_its_own_rollback` |
| 10. Retrospective what-if | partial | `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` |
| 11. Operational readiness handoff | partial | `a_handover_is_reviewed_with_the_open_findings_of_its_scope` |
| 12. Scheduled governed Python task | not-started | - |
| 13. Detection readiness assurance | partial | `without_a_working_resource_check_every_change_needs_a_person_and_people_are_told` |

| Area | State | Notes |
|------|-------|-------|
| Real changes in Azure | partial | The isolated executor can add or change a resource tag and undo it. All other actions stay in shadow. |
| Measured promotion gates | not-started | No operating environment has produced the shadow durations or KPI baselines in this document. |
| Promotion verdicts | stale | [`workflow-promotion-verdicts.json`](../../../config/workflow-promotion-verdicts.json) still describes the workflow registry of the removed Python runtime. |
| Sequence diagrams | stale | They show the designed messages. The topic table in [agent-pantheon.md](agent-pantheon.md#61-typed-port) shows the real ones. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-25 | implemented | Moved the 15 agents to the Rust runtime on the PostgreSQL event log and connected 12 of the 13 flows. The evidence in the earlier rows belongs to the removed Python runtime. | `agent_runtime/tests.rs` | Check in a deployed environment, and build executors for actions other than tags. |
| 2026-10-15 | implemented | Recorded and gated the non-1:1 metadata-to-executable boundary for all 13 workflows. Exact ids bind two entries; the other eleven are metadata-only, and similar-name substitution or duplicate exact ids fail closed. | `current change`; workflow verdict config/schema/checker; 10 focused checker tests. | Retain operational shadow duration, KPI baseline, policy-escape, and trace evidence before any eligible promotion. |
| 2026-10-15 | implemented | Extended the boundary across all 16 executable YAML workflows. Fourteen independent process-catalog entries are explicit, and canonical definition digests invalidate the inventory when triggers, steps, default modes, promotion gates, or other declaration fields drift. | `current change`; workflow verdict config/schema/checker; 15 focused checker tests. | Retain operational shadow duration, KPI baseline, policy-escape, and trace evidence before any eligible promotion. |
| 2026-10-01 | implemented | Recorded the implemented workflow steps from the I12 batch in the workflow registry, trace assertions, planned-agent exit conditions, and doc parity tests without changing any workflow mode. | `current change`; `services/core-control-plane/src/fdai/agents/_framework/workflows.py`; `services/core-control-plane/tests/agents/test_wave7_workflows.py`; `docs/roadmap/agents/agent-workflows.md`; `docs/roadmap/agents/agent-workflows-ko.md`; focused Wave 7, Pantheon doc parity, localization, roadmap, link, punctuation, readable-Hangul, and core-import checks. | Retain operational shadow duration, KPI baseline, policy-escape, and promotion evidence before any enforce-mode change. |
| 2026-09-16 | implemented | Recorded one fail-closed verdict for every metadata workflow without treating implementation traces as operational measurements. Exact catalog and definition digests make a new or changed workflow fail the inventory gate until its verdict is reviewed again. | `current change`; `config/workflow-promotion-verdicts{,.schema}.json`; `scripts/quality/architecture/check-workflow-promotion-verdicts.py`; focused checker tests passed 7 cases. | Retain the named runtime duration, KPI baseline, guard-regression, and policy-escape evidence before replacing any deferral. No workflow mode changed. |
| 2026-08-20 | validated | Retained exact-source CI, Pages deployment, and live bilingual geometry evidence for the corrected workflow diagrams. Every one of the 24 deployed SVGs exposes a message body for every node, centers the sequence with zero delta, and has zero text overflow or node overlap; the English and Korean routes also have no page or diagram-host overflow at desktop, constrained-desktop, or mobile widths. | Commit `c22ea624b`; [CI run 32336843459](https://github.com/dotnetpower/fdai/actions/runs/32336843459); [Pages run 32336843527](https://github.com/dotnetpower/fdai/actions/runs/32336843527); live `1440x900`, `993x641`, and `390x844` checks. | None for the published sequence-diagram regression. Runtime promotion evidence remains separately open. |
| 2026-08-20 | implemented | Corrected the published sequence presentation after live review found that every workflow collapsed into a narrow left-aligned actor chain, hid typed messages from the visible cards, and truncated return-arrow senders such as Njord. Sequence cards now expose bounded message bodies, center the ordered chain, and preserve complete participant aliases. | `current change`; twelve bilingual workflow specs and mirrored assets; 95 diagram compiler tests, typecheck, artifact freshness, 35-pair public migration, 10 focused site contracts, and direct EN/KO geometry checks passed with zero text overflow or node overlap. | Retain exact-source Pages deployment evidence before closing the visual regression. Runtime promotion evidence remains separately open. |
| 2026-08-13 | implemented | Adopted the implementation ledger and reconciled the workflow inventory with the metadata registry and focused shadow tests. Earlier implementation provenance was not reconstructed. | current change; focused workflow tests | Complete catalog projection where required, retain operational shadow evidence, and evaluate promotion gates independently. |

### Remaining work

- [x] Record and gate the exact-id catalog boundary for all 13 design workflows and all 16
  executable YAML workflows: two exact ids are joined, eleven design workflows remain
  metadata-only, and fourteen executable workflows are explicitly process-catalog-only.
- [ ] Retain per-workflow shadow-duration, KPI-baseline, policy-escape, and trace evidence from an operating environment.
- [x] Record one exact-definition promotion verdict for every metadata workflow. The current inventory defers 12 workflows for named missing evidence and keeps retrospective what-if permanently shadow; it grants no authority.

## 0. Workflow shape

Every workflow declaration follows the same structure:

- **Purpose** - what business capability the workflow delivers.
- **Trigger** - the event or schedule that starts the flow.
- **Agents** - primary and supporting, with role labels.
- **Sequence** - a static SVG diagram showing typed-port messages.
- **Exit criteria** - measurable conditions for shadow trace success.
- **Promotion gate** - the KPI thresholds required for enforce mode.
- **Anti-scope** - what the workflow deliberately does not do.

Workflows do not add new ontology types or ActionTypes; they consume the
existing catalog under `rule-catalog/action-types/` and the object types
under `rule-catalog/vocabulary/object-types/`. A workflow that needs new
types is a signal to open an upstream doc PR first.

## 1. Cost-aware fix

**Purpose.** Every SRE remediation carries an attached cost impact so the
verdict reflects both reliability and finance. Prevents automation from
saving one dollar of on-call time by spending ten dollars of compute.

**Trigger.** Heimdall publishes `object.drift` (declared vs actual state
mismatch) or `object.anomaly` on a resource with an existing rule match.

**Agents.** Heimdall (initiator), Njord (cost advisor), Forseti (judge),
Thor (executor), Saga (auditor).

**Runs today.** Njord, Forseti, Var, Thor, and Saga. Every verdict carries `cost_impact` with a
direction: `increase`, `decrease`, `none`, or `unknown`. If Njord saw a cost peak in the same scope
during the last 7 days, a change that raises cost needs a person.

**Not built.** The amount of money. `cost_impact.amount` is always `not_measured`.

![1. Cost-aware remediation. The main stages are object.drift {resource, delta}, typed query {proposed_action, target_resource}, cost_estimate {monthly_delta_usd, confidence}, verdict = auto|hil|deny + cost_annotation, object.verdict {risk_verdict, cost_annotation}, dispatch by risk_verdict, object.action-run {outcome, execution_audit_receipt}, attribution event (async).](../../diagrams/generated/fdai-agent-workflows-01.en.svg)

**Exit criteria.**

- The runtime test `a_scale_out_during_a_cost_peak_needs_a_person_and_shows_why` passes.

**Promotion gate.** 14 days shadow; Njord cost forecast MAPE < 20% on
this workflow's audit sample; zero missing cost_annotation on remediations.

**Anti-scope.** Not a budget enforcement (Njord already emits
`CostAnomaly` for that separately); this only annotates SRE actions with
cost.

## 2. Predictive scale

**Purpose.** Scale proactively before Freyr's forecast trips a threshold
instead of reactively after Heimdall detects saturation.

**Trigger.** Freyr recurring forecast run (hourly). When the forecast
predicts threshold breach within `fork_config.predictive_horizon`
(default 2 hours).

**Agents.** Freyr (initiator), Heimdall (early-signal cross-check), Njord
(cost check), Odin (arbitration if cost blocks scale), Forseti, Thor.

**Runs today.** Freyr, Forseti, Odin, Var, Thor, and Saga. Freyr forecasts when a resource runs out,
Forseti turns the forecast into an `ops.scale-out` proposal, and Odin decides between opposed
proposals for one resource.

**Not built.** The scale change itself. The isolated executor changes tags only, so a scale-out
stays a shadow record.

![2. Predictive scale. The main stages are proposed_action {scale_out, target, size}, typed query {resource, recent_signals}, signal_confirm {leading_indicators, confidence}, cost_impact query, cost_estimate, arbitration_request {sre_intent, cost_block}, arbitration_response, verdict {scale_out, size}, dispatch (auto if under ceiling).](../../diagrams/generated/fdai-agent-workflows-02.en.svg)

**Exit criteria.**

- The runtime test `freyr_warns_before_a_disk_is_full_and_heimdall_settles_forecasts` passes.

**Promotion gate.** 30 days shadow; Freyr forecast MAPE < 15% on this
workflow's samples; false-positive scale rate < 5%.

**Anti-scope.** Not autoscale rules (existing platform autoscale keeps
running); this triggers *deliberate* scale actions attributable to
Freyr's forecast.

## 3. DR drill orchestration

**Purpose.** Regular disaster-recovery rehearsal without waiting for a
real incident. Verifies Vidar's rollback paths, DR failover mechanics,
and observability all still work.

**Trigger.** Loki schedule (weekly by default, fork-configurable).

**Agents.** Loki (planner), Forseti (judge), Var (approver), Vidar (execution),
Heimdall (observation), Norns (learning), Saga.

**Runs today.** Loki, Forseti, Var, Thor, and Saga. Once a week, Loki proposes one drill for the
resource with the lowest resilience score. A person decides every drill.

**Not built.** The drill itself. No chaos or failover action has an executor, so an approved drill
stays a shadow record.

![3. DR drill orchestration. The main stages are proposed_action {dr_drill, scope, blast_radius}, verdict = hil (drills are always HIL), approval, verdict {execute_drill}, execute rollback / failover in shadow env, observe_request, observations, object.rollback {result, observations, recovery_time}, audit signal, compare to baseline, emit drift signal if MTTR degraded.](../../diagrams/generated/fdai-agent-workflows-03.en.svg)

**Exit criteria.**

- The runtime test `loki_proposes_one_drill_a_week_and_a_person_decides` passes.

**Promotion gate.** 3 successful drills in shadow; drill duration <
declared budget; zero unplanned production side-effects (measured by
Heimdall's blast-radius audit).

**Anti-scope.** Not real DR - this is rehearsal only. Real DR
failover uses the same Vidar action type but with a different trigger
(incident-classified emergency).

## 4. Override -> Discovery

**Purpose.** Every human override of a rule verdict becomes a signal
for rule refinement. Frequent overrides on the same rule mean the rule
is either wrong, over-scoped, or missing a critical exception.

**Trigger.** Var records `Approval` where the operator's decision differs
from Forseti's proposed verdict (approve on deny, reject on auto, etc.).

**Agents.** Var (initiator), Saga (aggregator), Norns (learner), Mimir
(rule steward).

**Runs today.** Var, Saga, Norns, Mimir, and Forseti. Five refusals of the same rule and action
become a pattern, Mimir asks a person to activate the change, and the next judgment follows it.

**Not built.** Nothing in this flow.

![4. Override -> Discovery. The main stages are object.approval {rule_id, override_signal}, signal (batched), rolling count per rule_id, threshold check, object.rule-candidate {rule_id, pattern, proposed_revision}, shadow evaluation on override cases.](../../diagrams/generated/fdai-agent-workflows-04.en.svg)

**Exit criteria.**

- The runtime test `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` passes.

**Promotion gate.** 60 days shadow; override-to-candidate conversion
rate matches expected pattern (i.e., not every override becomes a
candidate); false-candidate rate < 10% (Mimir reject rate).

**Anti-scope.** Does not auto-modify rules. Every candidate goes through
Mimir's normal promotion pipeline.

## 5. Security escalation

**Purpose.** Formalizes the privilege-escalation monitoring flow from
[agent-pantheon.md § 9](agent-pantheon.md#9-security-and-privilege-escalation-monitoring)
as a first-class workflow with promotion gate.

**Trigger.** Forseti emits `object.security-event` with
`type: privilege_escalation_attempt`.

**Agents.** Forseti (initiator), Heimdall (correlator), Odin (critical
severity path), Var (admin notification delivery via ChatOps), Saga.

**Runs today.** Huginn, Forseti, Heimdall, Bragi, and Saga. A security event reaches people, and a
burst becomes one critical anomaly.

**Not built.** One card with a counter for repeated alerts of the same user, and an hourly limit for
each user.

![5. Security escalation. The main stages are object.security-event {initiator, action, severity_hint}, audit, correlate with recent events (rolling window), classify severity: low|medium|high|critical, propose notify_admin_privilege_violation, verdict = auto (governance notification), audit (card sent), escalate {evidence}, page on-call security channel.](../../diagrams/generated/fdai-agent-workflows-05.en.svg)

**Exit criteria.**

- The runtime test `security_events_reach_a_person_and_a_burst_becomes_one_critical_anomaly` passes.
- Every RBAC-deny produces exactly one `SecurityEvent`.
- Severity classification is deterministic (counter + table only).

**Promotion gate.** 30 days shadow; zero false negatives on injected
critical patterns; false-positive rate on high < 5%.

**Anti-scope.** Does not implement permission-upgrade flow (that is
future work, see pantheon § 9.5).

## 6. Handoff -> Capability

**Purpose.** Every unhandled request (Handoff) is a capability gap.
Repeated handoffs of the same fingerprint should convert into new
rules or new agent capabilities.

**Trigger.** Saga writes `object.issue` (via `escalate_to_github_issue`
action). Norns aggregates by fingerprint.

**Agents.** Saga (initiator), Norns (aggregator), Mimir (rule steward),
Bragi (updated on capability delivery).

**Runs today.** Forseti, Bragi, Saga, Norns, and Mimir. A signal without a safe action reaches
people. After five of them, Norns proposes a new rule, and Mimir drafts it with the evidence. A
problem that returns after a fix needs a person.

**Not built.** The check and the action of a new rule, which a person writes, and closing the
related issue after the rule is active.

![6. Handoff -> Capability. The main stages are object.issue (open), aggregate by fingerprint (rolling), object.rule-candidate {source: handoff, evidence}, shadow evaluation, rule promoted, close_issue signal, comment on GitHub issue + close, capability update (visible in operator briefing).](../../diagrams/generated/fdai-agent-workflows-06.en.svg)

**Exit criteria.**

- The runtime test `a_problem_that_returns_after_a_fix_needs_a_person` passes.
- Handoff fingerprint occurrence count monotonically tracked.

**Promotion gate.** 90 days shadow; conversion rate (handoff ->
promoted rule) baseline captured; false-close rate < 2%.

**Anti-scope.** Does not auto-write rule text. Candidates carry
evidence and a proposed shape; Mimir + humans review and refine.

## 7. Agent health degradation

**Purpose.** When an agent itself is failing, the system detects it,
adjusts portfolio priority, and briefs operators - not silently
degrading and only surfacing when a workflow breaks.

**Trigger.** Heimdall recurring agent-health probe (per-minute
heartbeat + KPI compare vs baseline). Detects heartbeat gap, high
error rate, or KPI drift.

**Agents.** Heimdall (detector), Odin (portfolio re-planner), Bragi
(operator briefing), Saga.

**Runs today.** Heimdall, Odin, Bragi, and Saga. Heimdall reports an agent that stopped, Odin
updates the portfolio, and Bragi tells people. Changes stop while a required agent is down.

**Not built.** A comparison of agent KPIs with a baseline.

![7. Agent health degradation. The main stages are probe each agent (heartbeat + KPI), audit event, agent_health_signal {agent, severity, evidence}, apply degradation policy per pantheon 11, briefing_update {impact, mitigation_active}, proactive card to admins.](../../diagrams/generated/fdai-agent-workflows-07.en.svg)

**Exit criteria.**

- The runtime test `a_stopped_agent_is_reported_once_and_the_roster_shows_it` passes.

**Promotion gate.** 30 days shadow; every declared degradation policy
tested by injected failure at least once; briefing latency p99 < 60s.

**Anti-scope.** Not self-heal - Heimdall does not restart failing
agents. Recovery is a separate operator action (ideally through Vidar
if a rollback path exists).

## 8. Judgment coherence audit

**Purpose.** Verifies that Forseti's verdicts remain consistent over
time - the same input should produce the same verdict, absent rule
change. Catches model drift, rule catalog corruption, and
non-determinism bugs.

**Trigger.** Forseti recurring self-test (daily). Samples recent
verdicts, re-runs them, compares.

**Agents.** Forseti (self-tester), Muninn (audit sample), Norns (drift
analyzer), Mimir (reviews if drift is caused by rule change), Saga.

**Runs today.** Forseti, Bragi, and Saga. Once a day, Forseti judges the verdicts of the last day
again (at most 500) from the recorded grounds. If a result differs, people are told.

**Not built.** A classification of the cause and a review by Mimir.

![8. Judgment coherence audit. The main stages are fetch recent audit sample (N=1000), re-run judgment on same inputs, coherence_report {mismatches}, classify: rule_change | model_drift | non_determinism, confirm rule delta explains mismatch, object.rule-candidate {type: coherence_alert}, audit alert.](../../diagrams/generated/fdai-agent-workflows-08.en.svg)

**Exit criteria.**

- The runtime test `forseti_repeats_its_judgments_and_reports_a_difference` passes.

**Promotion gate.** 60 days shadow; mismatch rate baseline captured;
false-drift-alert rate < 5%.

**Anti-scope.** Does not roll back rule changes automatically. Any
alert is investigatory.

## 9. Rollback rehearsal

**Purpose.** Proactively test that rollback paths declared in
ActionType `rollback_contract` actually work. Prevents finding out at
incident time that rollback is broken.

**Trigger.** Loki schedule (monthly). Picks a subset of ActionTypes
based on `fork_config.rollback_rehearsal_scope`.

**Agents.** Loki (planner), Forseti (judge), Var (approver), Vidar (rehearser),
Heimdall (observer), Saga.

**Runs today.** Thor, Vidar, and Saga. The dry run of a shadow change reads the current value, and
Vidar records what an undo restores as a `rehearsed` rollback. Nothing changes.

**Not built.** A monthly schedule, and an undo that really runs in a test scope.

![9. Rollback rehearsal. The main stages are proposed_action {rehearse_rollback, action_type_id}, verdict = hil (all rehearsals HIL), approval, verdict {execute}, apply mutation in shadow env, invoke rollback per rollback_contract, observe post-rollback state, state matches pre-mutation baseline?, audit {rehearsal_result, deviation}.](../../diagrams/generated/fdai-agent-workflows-09.en.svg)

**Exit criteria.**

- The runtime test `a_shadow_change_rehearses_its_own_rollback` passes.

**Promotion gate.** 3 successful rehearsals per ActionType before that
type is eligible for enforce mode outside shadow. Rehearsal cadence
enforced by Loki schedule.

**Anti-scope.** Not production rollback (that uses the real path when
Vidar responds to a real failure).

## 10. Retrospective what-if

**Purpose.** Given a past incident (in audit log), re-play judgment
under different rule configurations to answer "if we had had this
rule at the time, would the incident have been prevented?" - crucial
for Mimir's rule promotion decisions.

**Trigger.** Manual (operator via Bragi) or scheduled (post-incident).

**Agents.** Saga (data source), Forseti (re-judge), Norns (delta
analysis), Mimir (rule evaluation), Bragi (report).

**Runs today.** Norns, Mimir, Var, and Saga. Before a person activates a learned change, Mimir
judges up to 200 earlier verdicts again with it and shows how many would run without a person, need
one, or not be proposed.

**Not built.** A what-if question from an operator through Bragi, and rules other than learned
changes.

![10. Retrospective what-if. The main stages are if rule X existed on 2026-07-01, what would have happened?, fetch audit slice, fetch rule X (shadow overlay), replay with overlay, what-if verdicts, delta analysis, diff summary, report.](../../diagrams/generated/fdai-agent-workflows-10.en.svg)

**Exit criteria.**

- The runtime test `refusals_teach_the_agents_and_an_activated_rule_changes_the_next_judgment` passes.
- Replay is judge-only (never re-executes).

**Promotion gate.** Not applicable (this workflow is inherently
shadow - it never executes changes).

**Anti-scope.** Does not modify Saga audit log. Overlay is a
read-time projection.

## 11. Operational readiness handoff

**Purpose.** Gate the dev-to-ops boundary: before a dev-owned scope becomes
the operations team's responsibility, review its accumulated governance,
security, RBAC, and reliability posture and return one verdict
(`clear` / `needs_review` / `blocked`). Catches gaps a per-change review
misses - an over-privileged workload identity, a guest holding Owner, missing
backup - that no single diff introduced. Full design:
[operational-readiness.md](../operations/operational-readiness.md).

**Trigger.** Huginn normalizes an `ownership_transfer` signal (a handoff PR
label, a `lifecycle-stage: handoff` tag, or an operator `request_ops_handoff`)
carrying the target scope, submitter, and target environment.

**Agents.** Huginn (collector), Mimir (applicable rule set), Forseti (judge /
ReadinessReport), Var (HIL approver on blocked handoff + proposed fixes), Thor
(executor of approved fixes), Saga (auditor).

**Runs today.** Huginn, Forseti, Bragi, and Saga. A signal whose kind ends with `ownership_transfer`
makes Forseti count the open findings of the scope. The result is `clear`, `needs_review`, or
`blocked`, and people are told unless it is `clear`.

**Not built.** RBAC and backup checks that belong to the handoff only, and an `ownership_transfer`
signal from a pull request label or a tag.

![11. Operational readiness handoff. The main stages are object.ownership-transfer {scope, submitter, environment}, applicable rules for scope, rule set (+ profile mode), run assurance-twin + deploy-preflight over scope, compose ReadinessReport (clear|needs_review|blocked), audit {verdict, blocks_handoff}, request approval + shadow remediation-PR proposals, approved fixes, object.action-run {result}.](../../diagrams/generated/fdai-agent-workflows-11.en.svg)

**Exit criteria.**

- The runtime test `a_handover_is_reviewed_with_the_open_findings_of_its_scope` passes.

**Promotion gate.** 30 days shadow per environment; zero false negatives on
injected critical identity patterns; false-positive rate on blocking findings
< 5%.

**Anti-scope.** Does not execute fixes itself (proposes only; RBAC fixes route
to HIL via `remediate.right-size-role`). Does not define the environment model
(consumes [scope-expansion.md](../fork-and-sequencing/scope-expansion.md)). Not a per-deploy check
(that is [deployment-preflight.md](../deployment/deployment-preflight.md)).

## 12. Scheduled governed Python task

**Purpose.** Run an immutable generated Python artifact on one inventory-selected
GPU VM without giving the authoring surface a VM identity or accepting shell text.

**Trigger.** Strict five-field cron schedule materialized by the scheduler with a
target Resource and `PythonTask` artifact binding.

**Agents.** Bragi owns authoring translation, Forseti owns the risk verdict,
Var owns Owner HIL approval, Thor owns Managed Run Command execution, and Saga
owns the audit record. The current runtime maps these responsibilities to the
authoring API, scheduler plus `EventIngest`, unified risk gate, HIL resume
coordinator, and tool executor. The optional Pantheon consumer remains a shadow
observer and does not execute the proposal.

**Runs today.** Nothing. The Python runtime that ran these tasks was removed.

**Not built.** The whole flow. The isolated executor has no action that runs a Python task.

![12. Scheduled governed Python task. The main stages are raw operator_request {artifact_ref, target}, canonical Event plus trusted inventory context, validate ActionType, capability, freshness, blast radius, Owner HIL request, approval, tool.run-python-on-vm, stage, rehash cache, preflight, bounded execute, VmTaskRun receipt.](../../diagrams/generated/fdai-agent-workflows-12.en.svg)

**Exit criteria.**

- To be defined when the flow is built.

**Promotion gate.** 14 days and 30 shadow plans; accuracy >= 99%; zero policy
escapes; explicit Owner review before `FDAI_VM_TASK_ENFORCE=1`.

**Anti-scope.** Does not provision VMs, install packages or drivers, accept shell
commands, pass source through the event bus, or bypass the risk gate.

## 13. Detection readiness assurance

**Purpose.** Reduce per-target detection-pipeline signals across six dimensions
(discovery, collector configuration, telemetry, detector binding, pipeline
coverage, and action governance) into one authoritative readiness decision, so
that incomplete, malformed, or stale detection coverage never lets an
auto-execution verdict rise above `shadow` for that target.

**Trigger.** `detection.readiness.observed` events arriving on the raw ingress
topic, one per readiness dimension per target and pass.

**Agents.** Huginn ingests and deduplicates raw observations by idempotency
key. Heimdall reduces a completed pass's six dimension observations for a
resource into a decision (`ready`, `partial`, `blocked`, `stale`,
`unauthorized`, or `unknown`) and publishes `object.drift`; a still-in-progress
pass is never replaced by an overlapping or later pass until it completes, and
a completed drift is never re-emitted for a new pass at the same resource.
Muninn persists exactly one durable snapshot per resource, rejecting
duplicate or out-of-order deliveries by `generated_at`, and Saga audits the
resulting state-snapshot transition. Forseti records the decision on its own
drift stream without creating a verdict, then demotes any subsequent
auto-execution verdict for that resource to `hil` while its readiness ceiling
remains below the required level. Bragi is planned for operator presentation;
the current runtime does not yet route detection-readiness traffic through it.

**Runs today.** Heimdall, Forseti, Bragi, and Saga. Heimdall reports when the resource check is
`ready`, `stale`, or `unknown`. Unless it is `ready`, every change needs a person, and people are
told when it stops working.

**Not built.** A decision for each resource and for each of the six dimensions. Today, one state
covers the whole installation.

**Exit criteria.**

- The runtime test `without_a_working_resource_check_every_change_needs_a_person_and_people_are_told` passes.

**Promotion gate.** 30 days shadow per target; zero false-ready snapshots;
stale-detection p99 < 15 minutes.

**Anti-scope.** Does not execute or verify any action itself, does not create
a risk verdict directly (only demotes verdicts raised by the normal event
path), does not treat a partial or malformed observation set as ready, and
does not bypass Muninn's ordering/dedup checks for late or duplicate
snapshots.

## 14. Workflow catalog summary

| # | Name | Trigger | Primary agent | Enforce prerequisite |
|---|------|---------|---------------|----------------------|
| 1 | Cost-aware remediation | Drift / anomaly | Heimdall + Njord | Cost forecast MAPE < 20% |
| 2 | Predictive scale | Freyr forecast (hourly) | Freyr | Forecast MAPE < 15%, FP < 5% |
| 3 | DR drill orchestration | Loki schedule (weekly) | Loki | 3 shadow drills clean |
| 4 | Override -> Discovery | Var override event | Var | Conversion rate baseline |
| 5 | Security escalation | Forseti RBAC deny | Forseti | Zero critical FN, FP < 5% |
| 6 | Handoff -> Capability | Saga issue creation | Saga | Conversion baseline, FC < 2% |
| 7 | Agent health degradation | Heimdall probe | Heimdall | Every degradation tested |
| 8 | Judgment coherence audit | Forseti self-test | Forseti | Drift-alert FP < 5% |
| 9 | Rollback rehearsal | Loki schedule (monthly) | Loki | 3 rehearsals per ActionType |
| 10 | Retrospective what-if | Operator or post-incident | Bragi | (inherently shadow) |
| 11 | Operational readiness handoff | `ownership_transfer` signal | Forseti | 30d shadow/env, zero critical FN, FP < 5% |
| 12 | Scheduled governed Python task | Strict cron schedule | Forseti + Thor | 30 plans, >= 99% accuracy, zero escapes, Owner HIL |
| 13 | Detection readiness assurance | `detection.readiness.observed` | Heimdall | 30d shadow/target, zero false-ready, stale p99 < 15m |
## Next steps

| To learn about | Read |
|----------------|------|
| The pantheon roles referenced above | [agent-pantheon.md](agent-pantheon.md) |
| The wave plan that lands each workflow | [agent-pantheon-implementation.md § Wave 7](agent-pantheon-implementation.md#11-wave-7---cross-agent-workflows-in-shadow) |
| ActionType schema each workflow consumes | [action-ontology.md](../decisioning/action-ontology.md) |
| Risk classification each verdict resolves against | [risk-classification.md](../decisioning/risk-classification.md) |
