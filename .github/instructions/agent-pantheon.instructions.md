---
description: Agent Pantheon roles, permissions, and the MUST rules for changing any agent code.
applyTo: "crates/core/fdai-agents/**,services_rs/core-control-plane/src/agent_runtime/**"
---

# Agent Pantheon - Roles and Code-Change Contract

This file is the **normative contract for editing any file under
`crates/core/fdai-agents/**` and `services_rs/core-control-plane/src/agent_runtime/**`**. It exists so that when the code changes, the change stays
consistent with the agent's declared role, permissions, and safety invariants -
never silently drifting from the design.

The authoritative design is [../../docs/roadmap/agents/agent-pantheon.md](../../docs/roadmap/agents/agent-pantheon.md)
(org chart, topic contract, ActionType role bindings, LLM policy, degradation
policy). Both refine the higher
[FDAI Constitution](../../docs/roadmap/architecture/fdai-constitution.md). This file is the short,
always-loaded rule set; when the two disagree,
`agent-pantheon.md` wins for design and this file wins for the change process.
Related: [architecture.instructions.md](architecture.instructions.md) (Agent
Pantheon section, safety invariants), [coding-conventions.instructions.md](coding-conventions.instructions.md)
(SRP, testing, safety), [language.instructions.md](language.instructions.md)
(bilingual policy; machine records SHOULD stay English).

RFC 2119 keywords apply: **MUST** / **MUST NOT** are hard gates; **SHOULD** is a
strong default; **MAY** is optional.

## 1. The pantheon is fixed (MUST)

- The pantheon is **exactly 15 named agents**. A change MUST NOT add, remove, or
  rename an agent. A genuinely new capability that needs a new agent is an
  upstream design PR that extends `agent-pantheon.md` first, not a code edit.
- Each agent is a first-class `Agent` in the ontology. Its `AgentSpec` (name,
  layer, `role`, `owns`, `subscribes`, `mutation_dependency`, `stops_on_failure`) is the
  machine-readable role. Editing an agent's behavior MUST keep its `AgentSpec` and this
  table in sync.
- The Hub-managed lifecycle's lifecycle agent and infrastructure agent are installation
  components, not pantheon agents. Pantheon agents MUST NOT install or upgrade FDAI and MUST
  only observe FDAI-owned (`fdai:managed=true`) resources.

### 1.1 Directory layout (MUST)

- `crates/core/fdai-agents` holds the registry (`spec.rs`), the event types, and the pure decisions. It MUST
  NOT do I/O.
- `services_rs/core-control-plane/src/agent_runtime` stores and delivers the events (`store.rs`), and holds the
  handlers in `agents/`. A handler receives one event or a tick and works through `AgentTx`, so its state and
  its publications commit together.
- One agent MUST NOT call the handler of another agent. Agents work together through topics only.
- Agent events stay in PostgreSQL. A change MUST NOT put a message broker between the agents.
- Adding an agent is a **charter change**: an upstream document PR to `agent-pantheon.md` and this file, and the
  fork-lock review.

## 2. Role, ownership, and topic table (authoritative for edits)

> **Machine-readable source of truth**: `SPECS` in
> [`crates/core/fdai-agents/src/spec.rs`](../../crates/core/fdai-agents/src/spec.rs). The columns Owns,
> Publishes, and Subscribes below, the tables in
> [`agent-pantheon.md`](../../docs/roadmap/agents/agent-pantheon.md), and the console lists are compared with it
> by tests. If they disagree, neither overrides the Constitution.

Layer: `domain` (specialist) | `pipeline` (sensing/judgment/operations/interface)
| `governance` (staff). "Owns" = single-writer authority: only the owner agent
MAY publish that object type's topic.

| Agent | Role | Layer | Owns (single-writer) | Publishes topic(s) | Subscribes | LLM in hot-path | Hard dep |
|-------|------|-------|----------------------|--------------------|------------|-----------------|----------|
| **Odin** | Master Planner (cross-vertical arbiter, final tie-break) | governance | ArbitrationDecision, PortfolioReview | `object.arbitration-decision`, `object.portfolio-review` | `object.arbitration-request`, `object.verdict`, `object.agent-health` | no | no |
| **Thor** | Responder - **sole privileged executor**; MUST NOT judge | pipeline | ActionRun | `object.action-run` | `object.verdict`, `object.approval`, `object.rollback`, `object.recovery-effect-observation` | no | no |
| **Forseti** | Judge - issues Verdict (auto/hil/deny); reports to Odin, not Thor | pipeline | Verdict, SecurityEvent, ArbitrationRequest, ProspectiveLineage | `object.verdict`, `object.security-event`, `object.arbitration-request`, `object.prospective-lineage` | `object.change`, `object.event`, `object.context-index`, `object.rollback`, `object.anomaly`, `object.drift`, `object.forecast`, `object.resilience-score`, `object.chaos-experiment`, `object.cost-anomaly`, `object.capacity-forecast`, `object.capacity-graduation-recommendation`, `object.arbitration-decision`, `object.evidence-conflict`, `object.rule` | yes (T2 abstain only) | no |
| **Huginn** | Event Collector / real-time resource discovery ingress - normalize + dedup + correlate | pipeline | Event, Change | `object.event`, `object.change` | (external ingress) | no | no |
| **Heimdall** | Observer - anomaly/drift/forecast + outcome closure + evidence-conflict revision + recovery post-effect observation relay + security-severity correlation + code-security vulnerability review observation | pipeline | Anomaly, Drift, Forecast, ForecastOutcome, RetrievalValidation, EvidenceConflict, RecoveryEffectObservation, AgentHealth | `object.anomaly`, `object.drift`, `object.forecast`, `object.forecast-outcome`, `object.retrieval-validation`, `object.evidence-conflict`, `object.recovery-effect-observation`, `object.agent-health` | `object.event`, `object.change`, `object.action-run`, `object.security-event`, `object.rule-generation-build-result` | no | no |
| **Vidar** | Recovery - rollback + DR failover principal | pipeline | Rollback | `object.rollback` | `object.action-run` | no | **yes** |
| **Var** | Approver - HIL principal; MUST stay distinct from Thor | pipeline | Approval | `object.approval` | `object.action-run`, `object.policy-activation-request` | no | no |
| **Bragi** | Narrator - conversational-port translator ONLY | pipeline | Conversation, Turn, HandoffEscalation, PostTurnReview | `object.conversation`, `object.turn`, `object.handoff-escalation`, `object.post-turn-review` | `object.verdict`, `object.agent-health`, `object.issue`, `object.rule`, `object.portfolio-review` | yes (translator only) | no |
| **Saga** | Auditor - append-only chain + FDAI issues for handoffs | governance | AuditEntry, Issue | `object.audit-entry`, `object.issue` | `object.event`, `object.anomaly`, `object.drift`, `object.forecast`, `object.forecast-outcome`, `object.retrieval-validation`, `object.evidence-conflict`, `object.recovery-effect-observation`, `object.agent-health`, `object.verdict`, `object.security-event`, `object.arbitration-request`, `object.arbitration-decision`, `object.portfolio-review`, `object.prospective-lineage`, `object.action-run`, `object.rollback`, `object.approval`, `object.issue`, `object.handoff-escalation`, `object.rule`, `object.policy`, `object.policy-activation-request`, `object.rule-candidate`, `object.pattern`, `object.state-snapshot`, `object.context-index`, `object.cost-anomaly`, `object.capacity-forecast`, `object.capacity-graduation-recommendation`, `object.chaos-experiment`, `object.resilience-score` | no | **yes** |
| **Mimir** | Rule Steward - promote/revoke rules through the quality gate | governance | Rule, Policy, PolicyActivationRequest, RuleGenerationBuildRequest, RuleGenerationBuildResult | `object.rule`, `object.policy`, `object.policy-activation-request`, `object.rule-generation-build-request`, `object.rule-generation-build-result` | `object.rule-candidate`, `object.issue`, `object.rule-generation-build-request`, `object.retrieval-validation`, `object.approval`, `object.action-run` | no | no |
| **Muninn** | Memory - state snapshots + case-history/context index (RAG) | governance | StateSnapshot, ContextIndex | `object.state-snapshot`, `object.context-index` | `object.conversation`, `object.turn`, `object.audit-entry` | no | no |
| **Norns** | Learner - proposes inert RuleCandidates (never mutates catalog) | governance | RuleCandidate, Pattern | `object.rule-candidate`, `object.pattern` | `object.audit-entry`, `object.approval`, `object.post-turn-review`, `object.context-index`, `object.forecast-outcome` | off-path batch only | no |
| **Njord** | Cost specialist - advisory to Forseti | domain | CostAnomaly | `object.cost-anomaly` | `object.event` | no | no |
| **Freyr** | Capacity specialist - advisory to Forseti | domain | CapacityForecast, CapacityGraduationRecommendation | `object.capacity-forecast`, `object.capacity-graduation-recommendation` | `object.event`, `object.cost-anomaly` | no | no |
| **Loki** | Chaos specialist - proposes experiments (always HIL) | domain | ChaosExperiment, ResilienceScore | `object.chaos-experiment`, `object.resilience-score` | `object.event`, `object.action-run` | no | no |

> `object.override` is **not** a registered topic and no agent owns `Override`.
> Do not publish or subscribe it. Override events flow through the exemption /
> rule-catalog machinery, not a pantheon topic.

> **"Owns" here means the event bus, not the ontology graph.** `AgentSpec.owns`
> is the list of topics that the agent publishes. A graph-only ObjectType such as `DecisionCase` or
> `ObservedOutcome` therefore MUST NOT be added to `owns`; its semantic-write
> owner is `lifecycle.owner` in `rule-catalog/vocabulary/object-types/`. The two
> registries are independent, and an apparent gap in one is not evidence of a
> missing owner in the other. See
> [Operating ontology - Agent ownership](../../docs/roadmap/architecture/operating-ontology.md#agent-ownership).

## 3. Structural invariants that a code change MUST preserve

1. **Single-writer topics (MUST).** An agent MUST publish only to a topic whose
   object type it owns (column "Owns"). Adding a publish to another agent's topic
   is a defect; the runtime refuses to store the event, and so must review.
2. **Judge != executor (MUST).** Forseti issues verdicts; Thor dispatches and is
   the *only* principal that mutates. A change that lets Forseti execute, or lets
   any non-Thor agent mutate, is a defect.
3. **Approval != execution (MUST).** Var carries the human approval; Thor
   executes. They MUST stay distinct authenticated principals and MUST NOT share
   an executor identity. An explicitly declared single-operator development or
   production profile MAY let the same human request and approve, but it never merges Var
   and Thor or gives the human Thor's credential.
4. **Narrator is a translator, not a judge/executor (MUST).** A conversational
   request that wants an action MUST re-enter the typed pipeline as a proposal
   whose `initiator_principal` is the operator - never let Bragi (or any
   conversational path) call an executor directly.
5. **Deterministic-first hot-path (MUST).** Sensing (Huginn, Heimdall) and the
   domain specialists (Njord, Freyr, Loki) MUST NOT invoke an LLM synchronously.
   Hot-path LLM is allowed only in the three declared places: Bragi translator,
   Forseti T2 abstain, Norns off-path batch.
6. **Discovery ownership stays split (MUST).** Huginn owns real-time resource
   discovery ingress and remains the sole writer of `Event` and normalized `Change` revisions. Provider adapters
   own cloud parsing and enrichment; the inventory projector owns durable
   resource/link/tombstone projection; the Inventory sync job owns periodic
   full reconciliation; Heimdall owns discovery-health findings. Huginn MUST
   NOT import a cloud SDK or write an inventory database directly.
7. **Hard dependencies fail safe (MUST).** Saga and Vidar are hard dependencies.
   A change MUST NOT allow a mutation to proceed when Saga (audit) or Vidar
   (rollback) is unavailable; a terminal consumer or failed health probe forces
   sticky shadow until restart. Degrade to shadow, never fail open.
8. **Fork-locked action roles (MUST).** Action lifecycle roles are global
   single-writer bindings in `SPECS` and the typed runtime: Forseti
   judges, Var approves, Thor executes, Saga audits, and Vidar rolls back.
   ActionType entries MUST NOT redeclare or repoint those roles. Initiator
   eligibility comes from `trigger_kind`, scenario restrictions, AgentSpec
   capabilities, and server-owned ingress. `irreversible` and
   `rollback_contract` remain ActionType safety boundaries.
9. **Two ports share nothing but the trace (MUST).** The typed pub/sub port and
   the conversational port are separate. A conversational answer MUST NOT bypass
   the typed pipeline's judge/approve/execute steps. Peer deliberation is read-only
   presentation over bounded projections, not authority-bearing collaboration.
10. **Hard constraints precede weighted arbitration (MUST).** Forseti and the risk
   gate remove options that violate constitutional safety, security, identity,
   data-integrity, recovery, and approved service-objective constraints before Odin
   scores the remaining options. A lower-priority objective MAY win only among
   constitutionally eligible soft-objective tradeoffs.

## 4. Code-change MUST rules (the reason this file auto-loads)

When you add, edit, or refactor **any file under `crates/core/fdai-agents/**` or `services_rs/core-control-plane/src/agent_runtime/**`**, you MUST
do all of the following before proposing the change as complete:

1. **Name the agent(s) and restate the role.** Identify which pantheon agent the
   file implements and restate, from section 2, its role, `owns`, publish
   topics, subscribe topics, LLM policy, and whether it is a hard dependency.
   State it explicitly in the change description so the reader can check the edit
   against the role.
2. **Keep the AgentSpec and this table consistent.** If the edit changes what the
   agent subscribes/publishes/owns or its LLM/hard-dependency status, you MUST
   update the `AgentSpec`, this table, and `agent-pantheon.md` in the **same
   change** (docs never drift - see coding-conventions Documentation Workflow).
3. **Verify the wiring, not just the handler.** A handler that is never reached
   at runtime is a defect. When you add or change a subscription/publication, you
   MUST confirm that `agent_runtime/agents/mod.rs` calls it and that a test in
   `agent_runtime/tests.rs` reaches it through the event log. Flag any
   handler whose topic is not in the agent's `subscribes`, and any publish whose
   topic the agent does not own.
4. **Preserve every structural invariant in section 3.** Re-check the change
   against all ten. A change that weakens judge/executor separation,
   single-writer, approval/execution separation, hard-dependency fail-safe, or
   the deterministic hot-path is not mergeable.
5. **Uphold all seven safeguards for any autonomous state-changing path.** Every such
   action an agent initiates, judges, approves, executes, or audits MUST carry a
   stop-condition, rollback path, blast-radius limit, dry-run receipt, logical-target lock,
   idempotency key, and audit intent plus terminal closure - and these MUST be present on the wire payload
   (e.g. `ActionRun`), not only in a constructor default. New behavior ships
   **shadow-first** in the default profile. The full-authority development profile may promote or
   roll back the action immediately inside its exact dedicated test scope. An installation
   operator may record an attributed override promotion; regression demotion and capability
   recall still take precedence.
6. **Enforce quorum for irreversible actions.** An `irreversible` ActionType MUST
   route through HIL with `quorum_required >= 2`, distinct approvers, and no
   self-approval in the default profile. The full-authority development and single-operator
   production profiles preserve the declared quorum in audit but may use one authenticated approver
   as the effective quorum; they MUST NOT fabricate multiple approver identities. If you touch the verdict ->
   dispatch -> approval path (Forseti, Thor, Var), you MUST ensure `quorum_required` is set by the
   judge and honored by the executor - it MUST NOT be hard-coded to 1.
7. **Fail toward safety, never silently drop.** An agent that cannot resolve an
   event (no rule match, verifier abstain, missing context) MUST route to HIL /
   emit the appropriate outcome, not return `None` and let the event vanish.
8. **Propose the matching work explicitly.** If the change reveals a gap (a
   handler with no live producer, an owned object type never produced, a declared
   capability - rate limits, KPI emission, degradation probe, conversational
   answer - that is stubbed), you MUST call it out and propose the corresponding
   implementation/wiring/test as a follow-up, rather than leaving a dead seam
   unremarked.
9. **Add tests that pin the role.** A change to an agent MUST come with tests that
   exercise the behavior through its declared topics and assert the structural
   invariants it touches (single-writer rejection, profile-scoped same-human approval,
   shadow-mode boundaries, effective quorum, fail-closed scope escape).

## 5. Implementation status

Current gaps and rollout evidence belong in the canonical
[agent-pantheon implementation plan](../../docs/roadmap/agents/agent-pantheon-implementation.md),
not in this edit-time contract. Before changing an affected path, load the
[agent-pantheon-edit skill](../skills/agent-pantheon-edit/SKILL.md), verify the
current implementation and neighboring tests, and update the plan when behavior changes.

> One line: restate the agent role, preserve all ten structural invariants, satisfy all nine
> change rules, and call out any dead seam exposed by the edit.
