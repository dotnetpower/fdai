---
title: Agent Pantheon Implementation Plan
---

# Agent Pantheon Implementation Plan

This document coordinates the implementation of the fixed 15-agent pantheon. It keeps the
append-only delivery ledger, the W0-W8 dependency order, and the runtime composition contract in
one place. Agent roles and invariants live in [Agent Pantheon](agent-pantheon.md), while each
cross-agent workflow has an independent rollout record in
[Agent Workflow Shadow Rollout](agent-workflow-rollout.md).

> **Scope:** The plan is customer-agnostic and Azure-first. Forks configure provider and delivery
> bindings through the supported dependency-injection seams. They don't rename agents, change
> role bindings, or bypass shadow promotion.

## Implementation status

> **Current state (2026-12-25).** The agents run in Rust, as
> [How the agents run](agent-pantheon.md#how-the-agents-run) describes, and
> [Agent workflows](agent-workflows.md#implementation-status) lists what works. The rest of this document records the
> Python runtime that FDAI removed. A row that says `implemented` with a `.py` file or a Python test isn't evidence for
> the Rust runtime.

| Area of the Rust runtime | State | Evidence |
|--------------------------|-------|----------|
| Registry, topics, and pure decisions | implemented | [`fdai-agents`](../../../crates/core/fdai-agents/src/spec.rs) and its tests |
| Durable event log, retry, order, and two replicas | implemented | [`agent_runtime/store.rs`](../../../services_rs/core-control-plane/src/agent_runtime/store.rs) and the PostgreSQL tests |
| Finding -> verdict -> approval -> run -> observed effect -> case | implemented | [`agent_runtime/tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs) |
| Learning from decisions, activated by a person | implemented | the same tests |
| Real change in Azure | partial | The [isolated executor](../../../services_rs/isolated-executor/src/executor_gateway.rs) performs 13 kinds of action. A tag change and blob soft delete ran in Azure on 2026-12-25; the others are tested without Azure |
| Console controls for the kill switch, real changes, drafted rules, and Python tasks | implemented | [`controls.rs`](../../../console_rs/src/domains/agents/controls.rs) and the browser checks |
| Check in a deployed installation | partial | All 15 agents were active in two Container Apps installations on 2026-12-25. AKS isn't checked |

Standard Core bootstrap now supplies its existing service-owned StateStore to ordered poison
halt persistence and the receipt-gated clear handler. Halt recovery cannot deliberately fall
back to process-only state. The StateStore issue adapter globally binds each operation id to
one fingerprint and request digest before mutation; rehydration restores the same bindings for
older retained issue histories and rejects conflicts. Freyr recurring sampling requires valid
timezone-aware source observation time instead of fabricating collection-time freshness.
An opt-in GitHub App adapter now preserves that local operation journal while adding shared
fingerprint claims, digest-only remote markers and exact issue/comment readback. Focused remote,
durability/bootstrap/issue checks: 122 passed; Freyr checks: 11 passed; focused mypy passed.
These source repairs change no role, approval, risk classification or executor and do not prove
actual broker/database restart or deployed GitHub App/replica acceptance.


### Implementation scope

Saga's provider-backed inner chain now shares a revision-fenced head and bounded digest journal
through atomic StateStore CAS-with-audit. A/B/A, overlapping replicas, failed/canceled commits,
malformed state, exhausted budgets and legacy migration/holds have focused evidence. Owning
adapter/authority/restart/outbox/layout checks: 165 passed; 1,500-append bounded restart: one
passed; actual isolated PostgreSQL replica, reader, rollback and legacy checks: five passed.
Five-source strict mypy and Ruff passed. The retained projection is not full historical replay.
All old writers must be stopped before migration; histories beyond 512 total audit rows require
separately reviewed migration. Remote GitHub App identity and deployed acceptance remain open.

Standard Loki scheduling is source-bound through `runtime/bootstrap_chaos_schedule.py` when a
deployment supplies `FDAI_LOKI_SCHEDULE_JSON`. The closed declaration requires `schedule_id`,
integer `cadence_seconds` from 1 through 31536000, 1-32 unique canonical `targets`, registered
Chaos `action_type`, timezone-aware `start_at`, `causal_hypothesis_ref`, `refutation_query_ref`,
`impact_envelope_id`, `recovery_plan_id`, and `dry_run_receipt`. Optional `correlation_id` is
nonblank and at most 256 characters. The entire input is at most 16 KiB and duplicate JSON keys
fail. Missing configuration stays unbound. References remain candidate evidence, not approval
or independently verified rollback receipts. Bootstrap and adjacent Loki/structure checks:
57 passed; focused mypy and Ruff passed. Actual configured schedule and Chaos acceptance remain
separate, and the off-path adversarial source remains unbound.

Standard Mimir source polling now reads ControlLoop's current validated Rule generation snapshot
through `MimirActiveCatalogPoller`. It records one complete active-membership source, not a
guessed file subset. Create-only audit artifacts and revision CAS preserve restart and replica
observations, retain at most 1,000 content-free artifacts, reject corrupted records and
same-digest membership substitution, and count a changed generation once. The read grants no
Rule activation, regression-pass, promotion or issue-close authority. Focused observation,
issue-close and bootstrap checks: 20 passed; two-file mypy and Ruff passed.

Mimir's promotion consumer rejects future promotion timestamps before running regression. Clean
regression evidence must start at or after promotion and finish by the observation clock; an old
pre-promotion run cannot begin Saga's quiet window. Focused issue-close/layout checks: 35 passed;
one-file mypy and Ruff passed. These checks supply no promotion, regression or deprecation reader.

Standard bootstrap now supplies those three read-only Mimir ports from one deployment-reviewed
immutable file. The binding requires an absolute regular file, exact SHA-256, exact
`FDAI_SOURCE_REVISION`, a closed schema, bounded records, one snapshot review reference, and a
one-to-one promotion/regression identity set. Missing configuration remains unbound; partial or
changed input fails startup. The source may report an empty reviewed snapshot. It never turns the
draft-only operational catalog-review PR into promotion evidence and never performs review,
regression, promotion, deprecation, or issue closure. Focused evidence/bootstrap/issue-close/layout
checks: 58 passed; strict mypy and Ruff passed. A real reviewed manifest and retained runtime
receipt remain deployment evidence.

Loki recurring schedules require an explicit timezone-aware `start_at`. A missing anchor stays
held instead of using each tick's current time as a fresh window. The existing window id and
always-HIL proposal gates remain unchanged. Focused schedule/adversarial/sampling checks: 25
passed. The development binding source is also present in current runtime composition through
`PreparedDevelopmentBindingRegistry`, shared with ControlLoop and Pantheon; existing composition
and durable-source checks: 26 passed. Earlier source-absence wording is superseded by that
source fact only, not by a selected profile, real Owner approval or live execution receipt.

Standard bootstrap now binds Loki's off-path generator and frozen corpus from one exact-digest,
exact-source-revision reviewed file. The closed bounded snapshot reuses the recurring schedule
validator, rejects unknown ActionTypes and duplicate schedule, scenario, evidence or coverage
identities, and binds generation to one exact design reference. Missing configuration remains
unbound and partial or changed input fails startup. The runtime still requires an explicit
off-path call and emits only inert audited candidates. Focused source/bootstrap/adversarial/
schedule/layout checks: 49 passed; strict mypy and Ruff passed. Actual configured input, explicit
invocation, Human approval, Chaos execution and recovery evidence remain separate.

Freyr's standard source binding is `runtime/bootstrap_capacity_sampling.py`. Deployment may
provide `FDAI_FREYR_TARGETS_JSON`, a bounded mapping of logical Resource ids to canonical types.
Without targets, a real MetricProvider or the current inventory reader it stays unavailable.
The sampler uses the reviewed `resource.cpu.utilization_pct` declaration, verifies exact
provider references before and after the read, preserves original source timestamps, rejects
invalid/old/future values and generation/reference changes, and never truncates configured
targets. Its source key binds the metric declaration digest. Sampling stays read-only and does
not authorize scaling. Local routed-provider, sampling and bootstrap checks: 56 passed.

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Grounded recurrent-query input | implemented | `post_turn_procedure.py`; `norns_recurrent_queries.py`; `test_recurrent_query_signal.py`; 571 focused regression passes including four isolated PostgreSQL scenarios | Actual human read-plan shapes reach Norns through validated shared receipts and the consent-gated Operator/Bragi path. Durable distinct-principal counting emits only an inert existing-stream input; default five/week, no raw argument values, no new topic or authority. H02 operational qualification remains incomplete. |
| Post-turn correction privacy boundary | implemented | `agents/_framework/{bragi_publication,norns_event_learning}.py`; `test_post_turn_correction_consent.py`; `test_post_turn_review_ingress.py`; 91 focused checks | Bragi strips unconsented correction text before checkpointing; Norns checks all raw text; recovery holds legacy rows lacking matching recorded consent. Actual production consent bridging and semantic review input remain open in the [owning ledger](../../roadmap-implementation/decisioning/post-turn-improvement-review.md). |
| Saga shared inner-chain revision | implemented | `audit_chain_journal.py`; `audit_chain_rehydrate.py`; 165 owning checks, one bounded restart and five real isolated PostgreSQL checks; five-source strict mypy and Ruff | Atomic shared head/audit, bounded verified mirror and explicit legacy holds. Quiesced deployment migration, longer legacy histories and remote issue identity remain separate. |
| Reviewed Mimir maintenance evidence source | implemented | `mimir_maintenance_evidence.py`; `bootstrap_mimir_maintenance.py`; standard Pantheon bootstrap; focused evidence/bootstrap/issue-close/layout checks: 58 passed; strict mypy and Ruff | One exact-revision immutable snapshot binds the existing promotion, regression and deprecation ports. Actual reviewed input and runtime receipts remain deployment-owned; the adapter grants no Rule or issue authority. |
| Reviewed Loki off-path scenario source | implemented | `loki_scenario_evidence.py`; `bootstrap_loki_scenarios.py`; shared schedule validation; source/bootstrap/adversarial/schedule/layout checks: 49 passed; strict mypy and Ruff | One reviewed immutable snapshot binds the generator and frozen corpus without invoking it or granting approval/execution. Actual input, invocation, approval, Chaos and recovery receipts remain open. |
| Explicit standard Loki recurring schedule | implemented | `bootstrap_chaos_schedule.py`; `bootstrap_pantheon.py`; initialization/Loki/adversarial/sampling/layout checks: 57 passed | Complete explicit declarations reach the existing Loki handler without enabling enforcement or fabricating input. Actual deployment schedule, approval and execution evidence remain open. |
| Current ordered-halt and local issue-operation binding | implemented | `bootstrap_pantheon.py`; `state_store_issue_tracker.py`; bootstrap/poison-clear/runtime/Mimir issue checks: 114 passed | Supersedes the source opt-in halt absence and local per-fingerprint operation-id gap. The local adapter remains the default when remote delivery is not selected. |
| Saga GitHub App issue operation binding | implemented | `delivery/github_issue_tracker.py`; `runtime/bootstrap_saga_issue_tracker.py`; remote/durability/bootstrap/issue/layout checks: 122 passed; strict mypy and Ruff | Explicit opt-in requires one exact GitHub App repository and least-privilege issue scope. Shared fingerprint leases, operation markers and provider readback preserve retry identity. Actual App installation, network and deployed replica/restart acceptance remain external. |
| Ontology ContextIndex owner routing | implemented | `agents/_framework/ontology_index.py`; `test_ontology_context_index.py`; real in-memory EventBus phase-chain test | Huginn ingress, Muninn preparation/transition publication, Heimdall validation publication, and Saga audit/seal publication use existing owned topics. The wrapper rejects owner, topic, content, and phase drift and isolates ordinary judgment and learning. Mechanical handlers in this routing test are synthetic; durable source/lifecycle workers and production bootstrap remain open. |
| W0-W1 documentation, ontology, and framework scaffolding | implemented | [`test_framework_layout.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_framework_layout.py), [`test_pantheon_doc_parity.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_pantheon_doc_parity.py), [`test_topics.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_topics.py) | The fixed registry, package boundary, documentation parity, and typed-topic foundation are executable and checked. |
| Bus and graph ownership separation | implemented | `_framework/{pantheon,topics}.py`; ontology alignment, topic, registry, doc-parity, and Console agent-contract tests | `AgentSpec.owns` now lists only producible event-bus objects. `Budget` and `SizingRecommendation` retain Njord and Freyr graph lifecycle ownership without inventing dead topics; embedded ActionRun attempt state and core RCA projections remain outside the bus registry. |
| Owned-topic producer completeness | implemented | [`test_registry.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_registry.py) | AST-backed registry validation requires every `AgentSpec.publishes` topic to reach a concrete publish call and rejects producer evidence for undeclared topics. Literal calls, imported topic constants, and exact dynamic-topic comparisons are recognized without treating arbitrary string mentions as producers. |
| W2-W6 governance, pipeline, interface, specialist, handoff, and security mechanics | implemented | [`test_runtime_chain.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_runtime_chain.py), [`test_thor_durable.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_thor_durable.py), [`test_conversational_port.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_conversational_port.py), [`test_prompt_deliberation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_prompt_deliberation.py) | Focused synthetic tests exercise the bounded mechanics, including T1 answer evaluation before optional T2 synthesis. They do not establish live operational validation. |
| Durable authority, recovery, handoff, and learning replay | implemented | [`test_runtime.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_runtime.py), [`test_wave2_governance.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_wave2_governance.py), [`test_wave3_pipeline.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_wave3_pipeline.py), [`test_bootstrap_config.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/runtime/test_bootstrap_config.py) | StateStore-backed CAS, lease, checkpoint, outbox, and startup recovery paths have focused restart and concurrency evidence. Two bounded Low-severity cross-replica and operation-identity residuals remain open below. |
| Full-authority development approval and recovery | in-progress | `agents/{forseti,thor,var,vidar}.py`; `agents/_framework/*development_authority*.py`; [`test_development_authority.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_development_authority.py) | Explicit composition carries one trusted-source-verified confirmation from Forseti through Var and Thor, with Vidar/restart revalidation and no fabricated identities. Roles, topics, and `PANTHEON_SPECS` are unchanged. No upstream authoritative binding source is implemented or deployed. |
| Forseti baseline evaluation materialization | implemented | `agents/{forseti.py,_framework/forseti_baseline_evaluation.py}`; [`test_forseti_baseline_evaluation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_forseti_baseline_evaluation.py); Pantheon layout/parity tests | Forseti can evaluate one complete inventory generation with the active T0 engine and write compliant, violated, and abstained terminal records only after a Saga audit binder supplies the required audit reference. A compliant record requires every property the Rule declares in `evaluates`; otherwise the pair abstains with `property_unobserved`. `PANTHEON_SPECS`, topics, `owns`, `subscribes`, approval, and execution authority are unchanged. Outcomes are kept as a newest-N window of two generations (at least 10,000 rows), so a long-lived deployment does not grow them without bound. |
| Saga baseline evaluation audit binding | implemented | `agents/saga.py`; [`test_saga_baseline_evaluation_audit.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_saga_baseline_evaluation_audit.py); focused Saga/Forseti/Pantheon tests | Saga appends replayable audit evidence for baseline evaluation outcomes and completions, then returns stable audit references and digests to Forseti. Saga still does not judge, approve, execute, or project Rule findings. |
| Durable Huginn ingress deduplication | implemented | `agents/{huginn.py,_framework/huginn_dedup.py}`; focused discovery and runtime tests | Production composition persists bounded key claims in at most 64 exact-capacity shards, exact normalized retry payloads, owner leases, and publication checkpoints before starting ingress consumers. Routine claims use non-authoritative revision CAS without duplicating each event in audit; recovery and migration remain audited. Startup idempotently migrates and compacts the legacy single-row journal. A crash after broker acceptance and before the checkpoint can still redeliver the same stable idempotency key under the event bus's at-least-once contract. Hydrated ARG change events are validated with the inventory transport bounds instead of the generic raw bounds, so a deeply nested provider property no longer rejects the change and strands its coverage fence. |
| Loki ResilienceScore production | implemented | `agents/{loki.py,_framework/loki_resilience.py}`; focused Wave 5 and cross-vertical candidate tests | Loki validates Huginn-owned normalized score Events against the consumer's exact candidate contract, publishes `object.resilience-score`, and retains only a bounded read-only score projection. Candidates grant no judgment, approval, or execution authority. |
| Bragi session-object production | implemented | `agents/{bragi.py,_framework/bragi_publication.py}`; focused Bragi, conversational, Norns, runtime, and governance tests | The first in-process session publishes one content-free `Conversation`. Explicit methods accept only validated `UserPreferenceRecord` and consent-filtered `PostTurnReviewInput` values, publish their owned topics, and expose no judgment, approval, or execution path. Deployment-owned store and queue bindings remain separate. |
| W7 cross-agent shadow workflow mechanics | implemented | [`test_wave7_workflows.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_wave7_workflows.py) | Workflows have executable synthetic shadow traces and no evidence here of a default enforce workflow. |
| W8 KPI, promotion, and degradation machinery | implemented | [`test_wave8_kpi_degradation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_wave8_kpi_degradation.py) | KPI reports distinguish measured values from unavailable evidence, promotion fails closed on missing evidence, and injected degradation drills cover the fixed pantheon. |
| W3 trace-continuity evidence handoff | implemented | `huginn.py`; `heimdall.py`; `test_trace_continuity_chain.py` | The sensing path preserves only bounded allowlisted continuity evidence and carries an observed reason into one Incident candidate without changing roles, topics, or action authority. |
| Operational activity attribution | implemented | `control_loop/_measurement.py`; `control_loop/_rca.py`; `agents/_framework/provider_adapters.py`; `delivery/{agent_activity,observation_campaign,startup_probe}.py`; Operator activity projection and focused tests | Mechanical actors remain distinct from accountable Pantheon owners. Periodic runtime snapshots preserve active handler state and publish independent agent records concurrently. Authenticated bus publishers alone populate `producer_principal`; unknown legacy custom sources remain audit evidence and do not become invented agent activity. |
| Terminal ActionRun effect-observation path | implemented | [`executed_action_observation.py`](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/executed_action_observation.rs), [`wire_azure_operational_evidence.py`](../../../services_rs/core-control-plane/src/migrated/fdai/composition/wire_azure_operational_evidence.rs), [`test_executed_action_observation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/delivery/test_executed_action_observation.py) | Heimdall consumes Thor's terminal ActionRun, restores exact pre-dispatch artifacts, and stores only verifier-accepted independent observations. Deployment-owned signed context and live closure evidence remain open. |
| O7 operational-promotion evidence measurement | implemented | [`operational_promotion.py`](../../../crates/core/fdai-domain-core/src/migrated/measurement/operational_promotion.rs), [`operational_promotion_evidence.py`](../../../services_rs/core-control-plane/src/migrated/fdai/delivery/measurement/operational_promotion_evidence.rs), [`test_operational_promotion_evidence.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/delivery/test_operational_promotion_evidence.py) | The runner consumes manifest-bound immutable batches and fails closed on missing causal, unit, recurrence, or policy-escape evidence. No runtime producer currently materializes the complete live batches. |
| Live operational KPI validation and actual enforce promotion | in-progress | [Operational Learning Ontology](../rules-and-detection/operational-learning-ontology.md), [Goals and Metrics](../architecture/goals-and-metrics.md) | Measurement and observation consumers exist, but no complete retained live-shadow cohort, operational promotion receipt, independent review, or actual pantheon enforce promotion is evidenced by this plan. |
| Observation-first learned and predicted output boundary | implemented | `agents/_framework/{advisory_verdicts,forseti_learned_outputs,thor_persistence,action_run_identity}.py`; `StateStoreActionRunStore.reserve_correlation`; `core/control_loop/_learned_reuse.py`; `runtime/{control_loop,bootstrap_pantheon}.py`; `test_learned_output_profile_boundary.py`; `test_learned_output_arbitration_gate.py`; `test_learned_output_durable_gate.py`; `test_learned_reuse_profile_boundary.py`; `test_bootstrap_pantheon_product_selection.py` | Without the `governed-execution` product add-on, forecasts, Freyr capacity arbitration, and T1 reuse of learned patterns produce ActionType-free advisory evidence that Thor ignores. A settled advisory arbitration holds later observed signals on its correlation from automatic execution, including after a Core restart or gate eviction, through Thor's durable non-action correlation claim. Selecting the add-on reopens the existing gates with one deliberate restriction: a forecast-derived action Verdict without an exact `mode: enforce` is capped at `shadow_only`. The selection comes only from the product profile; T2 proposals are outside this row. |
| Phase-2 execution receipts and failover contracts | implemented | `agents/{thor.py,vidar.py}`; `_framework/{thor_preflight,thor_execution,vidar_dr,vidar_rehearsal}.py`; `test_wave7_workflows.py`; `test_thor_durable.py` | Thor records exact-identity pre-flight simulation receipts for high-risk and obligation-only runs before executor I/O. Vidar accepts or holds DR failover contracts and records bounded rollback rehearsal receipts. |
| Phase-2 learning and governance loops | implemented | `agents/{huginn.py,bragi.py,mimir.py,norns.py}`; `_framework/{huginn_schema_learning,bragi_intent_training,norns_issue_close_support}.py`; `test_mimir_issue_close_evidence.py`; `test_wave7_workflows.py`; `test_runtime.py` | Signed operator-request receipts, schema-cluster evidence, shadow-only Bragi intent-training evidence, Mimir promotion/deprecation evidence, and Norns quiet-window eligibility remain inert unless a reviewed activation or Saga-owned close path consumes them. |
| Reviewed Bragi training batch source | implemented | `delivery/bragi_intent_training_evidence.py`; `runtime/bootstrap_bragi_intent_training.py`; source, existing training, bootstrap and layout checks: 59 passed | One exact-revision immutable batch binds consented corpus, externally produced results and distinct evaluator/reviewer identities, then invokes the existing shadow-only path once. It neither proves semantic quality nor activates runtime routing. |
| Phase-2 specialist sampling and scenario generation | implemented | `agents/{freyr.py,loki.py}`; `_framework/{capacity_utilization,loki_scheduling,loki_adversarial}.py`; `test_sensing_specialist_contracts.py`; `test_loki_recurring_scheduler.py`; `test_loki_adversarial_generation.py` | Freyr samples through an injected read-only sampler and emits capacity forecasts or shadow/HIL scale proposals. Loki schedules always-HIL proposals or holds and can generate inert adversarial scenario candidates through an unbound-by-default off-path port. |
| Phase-2 replay, cost, and backlog controls | implemented | `agents/{forseti.py,odin.py,muninn.py,thor.py}`; `_framework/{forseti_what_if,thor_persistence}.py`; `test_forseti_retrospective_what_if.py`; `test_wave7_workflows.py`; `muninn.py` compaction regressions | Cost annotations stay explicit across Forseti, Odin, and Thor; retrospective what-if replay is inert; Muninn publication outbox compaction and provider replay evidence bound retained state. Durable poison-halt storage remains opt-in. |
| Reviewed Forseti historical replay source | implemented | `delivery/forseti_historical_replay.py`; `runtime/bootstrap_forseti_replay.py`; source, what-if, bootstrap and layout checks: 64 passed | One exact-digest, exact-source-revision archive can supply a reviewed complete finite window without falling back to the recent 512-record projection. Actual reviewed archive input and deployed provider acceptance remain external. |
| Saga no-rule-match audit aggregation | implemented | [`saga_verdict_aggregation.py`](https://github.com/dotnetpower/fdai/blob/d2b02db2cfb70d57aacb9e581b66dc0c1533930a/services_rs/core-control-plane/src/migrated/fdai/agents/framework/saga_verdict_aggregation.rs); [`test_saga_verdict_aggregation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/tests/agents/test_saga_verdict_aggregation.py); PostgreSQL pair-audit integration test | Bounded durable staging, atomic audit sealing, per-subject revision fencing, inbox recovery, and completeness health are covered by focused local tests. Agent roles, topic ownership, and action authority are unchanged. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-11-04 | implemented | Hardened `archive-audit-segments.py --prune` and `compact-local-database.py`: bound Saga compact recovery retention directly to `AUDIT_JOURNAL_LIMIT` (512 rows), enforced monotonic anchor advancement across repeated prunes so `archived_rows` and `segment_count` cover the full prefix `1..through_seq` and no-op prunes do not rewrite `state_kv`, and added `audit_log` vacuuming alongside `state_kv`. | `current change`; `test_database_growth_scripts.py` and `test_maintain_development_database.py` (`77 passed`), Ruff, and strict mypy passed. | Restart running local services when convenient so in-memory processes load the updated code. |
| 2026-11-04 | implemented | Replaced byte-size database recreation limits and warnings with lifecycle-governed retention: added per-generation audit archive directories (`<out>/<generation_id>/`), `archive-audit-segments.py --verify`, `--final`, and `--prune`, a pre-recreation archive-and-verify guard in `maintain-development-database.py`, and anchor-aware `PostgresStateStore.verify_chain` (`audit-archive:anchor` in `state_kv`, `postgres_audit_history.py`) so verified cold segments are pruned without recreating the database while preserving the hot tail, the 256-row Saga compact checkpoint window, and canonical incident rows. Skipped no-op ontology link rewrites (`IS DISTINCT FROM` in `postgres_ontology.py`), set the local analyzer tick default to 300 s (`run-console-service.sh`), bounded `measurement:control-loop:` to 1,000 rows in `compact-local-database.py`, replaced byte-bound warnings in `report-database-growth.py` with lifecycle leak warnings, and recorded the exact pre-recreation archive count (789,594 rows in 41 segments, correcting the earlier 789,623 figure). | `current change`; `test_database_growth_scripts.py`, `test_maintain_development_database.py`, `test_postgres_state_store.py::test_verify_chain_accepts_anchored_pruned_prefix_and_rejects_corruption`, and `test_postgres_ontology_instance.py::test_postgres_unchanged_link_upsert_does_not_rewrite_the_row` passed; 6,088 script integration tests, Ruff, and strict mypy passed. | Audit record aggregation remains deferred because individual decision records are retained in the zstd archive and cold segments are pruned through verified archive anchors. |
| 2026-11-04 | validated | Recreated the disposable development database after verifying a zstd audit archive (789,623 rows, 7.4x), then restarted the stack on the new code. Measured over about 40 minutes: steady-state audit growth fell from about 2,300 to about 220 rows per 10 minutes, the largest Huginn dedup shard from about 225 KB to 1.7 KB, and `state_kv` TOAST churn from 48 million to 42 thousand chunks; the database stayed at 111 MiB. Two startup defects surfaced and were fixed: the materializer wrote the Operator-only alert principal map into the Core environment, and a never-notified Kubernetes observer proposal failed the inventory service because its dispatch plan did not exist yet. | `current change`; local measurements above; 799 delivery tests and two new focused tests passed. | Hot/cold audit deletion needs a chain verifier that accepts an archive anchor, and audit aggregation changes the evidence model; neither is justified at the measured growth and both remain open for approval. |
| 2026-11-04 | implemented | Cut Huginn ingress dedup write amplification: shards keep only in-flight claims and the terminal receipt is the completed-key fence, pruned every few hundred completions. An older-layout shard is compacted once on first touch, writing receipts before removal so the fence never narrows (the receipt window is four dedup windows). The record codec moved to `huginn_dedup_codec.py` with no behavior change. | `current change`; shard-size, idempotent completion, unknown-claim, and older-layout compaction tests added; 3,018 Core agent tests passed; Ruff and mypy passed. | Real-workload write counts need a restart onto this code; audit hot/cold purge remains open. |
| 2026-11-03 | implemented | Bounded database growth from repeated full-reconciliation inventory observations. The Inventory Job omits Resources whose type, provider reference, property digest, and property-freshness metadata equal the previous fully delivered generation (collection timestamp ignored), with a full redelivery when the previous delivery is incomplete, none is recorded, or `FDAI_INVENTORY_CONFIGURATION_FULL_REDELIVERY_SECONDS` (default 21600, `0` disables) elapsed; event identity, shape, and shadow authority are unchanged. Heimdall no longer tracks an observation Huginn self-correlated to its own generation-scoped key, and its maintenance tick reclaims superseded copy-on-write checkpoint rows only when the verified versioned root cannot reach them, one hour has passed, the stored root matches memory, and the checkpoint writer is idle (`PostgresStateKeysetMixin.read_state_keys_before`, `heimdall_checkpoint_gc.py`). `compact-local-database.py` previews and applies the same reachability rule and the growth report adds `heimdall_versions`, `heimdall_manifests`, `huginn_ingress_dedup`, and `audit_families`. | `current change`; delta, Heimdall reclamation (exact restore, age, divergence, legacy layout, unsupported store), aged keyset PostgreSQL, and compaction tests added; 13,561 Core agents, delivery, runtime, control-loop, and persistence tests passed with the validation database wrapper for the database suites; Ruff, mypy, and agent import-boundary checks passed. On the loopback development database, unchanged generations dropped from 807 to 99 Resources per delivery and cleanup removed 341k unreachable rows, shrinking the database from 2,811 MiB to 1,840 MiB after `VACUUM FULL` of `state_kv`. | Hot/cold audit tiering with verified archive and partition retention remains open and needs its own design; running services need a restart to load this change; Saga still records one `audit.record` per accepted event. |
| 2026-10-30 | implemented | Added bounded Forseti no-rule-match verdict aggregation with durable staging, atomic chain sealing, per-subject audit fences, inbox recovery, and health completeness reporting. Agent roles, topics, ownership, and authority are unchanged. | `current change`; `test_saga_verdict_aggregation.py` (9 passed); `test_saga_audit_backpressure.py` (7 passed); `test_framework_layout.py` (14 passed); PostgreSQL pair-audit integration test (1 passed); Ruff and strict mypy passed. | Commit the completed package, verify PR CI, and reconcile #2651 evidence before closure. |
| 2026-10-27 | implemented | Isolated each retained inventory claim during Huginn's bounded pending-recovery pass, so one deterministically failing claim no longer starves the other claims on the same page. The failed claim stays pending with its retained evidence, `ingress_recovery:claim_failed` is recorded, and the first failure is re-raised after the page completes. No role, topic, ownership, or authority changed. | `current change`; 7 Huginn recovery tests and the agent layout tests passed; Ruff check and format clean. | Quarantine or typed rejection of a claim whose observation has no current incarnation, and live confirmation that the local inventory snapshot refreshes. |
| 2026-10-19 | implemented | Wired typed executed-plan metadata through Operator and Bragi into Norns-owned rolling-week recurrence and Mimir's existing candidate input. Preserved current publication gates, source replay, owner checkpoint retry, finite deadlines, and ordinary-answer wire budgets. | `current change`; recurrent-query, semantic processor/bridge, learning, publication, bootstrap and layout/parity selectors: `571 passed`, no skips; four actual isolated PostgreSQL scenarios; ten-source mypy passed. | Retain installed transport and actual cohort qualification; daily jobs, operating decisions and parent H02 stabilization remain open. |
| 2026-10-19 | implemented | Hardened the existing Bragi-to-Norns correction-text boundary, including durable recovery, without changing agent roles, topics, model policy or authority. | `current change`; 91 focused publication, consumer, outbox, ingress, bootstrap, eligibility, layout and parity checks; strict two-source mypy. | Bind authoritative production consent and actual semantic review input; deployed restart, current-consent revalidation and H02 recurrence qualification remain separate. |
| 2026-10-15 | implemented | Added an opt-in Saga GitHub App issue adapter that preserves the global StateStore operation binding, serializes fingerprint mutations, recovers ambiguous effects by digest-only markers and independently reads back issue/comment identities. | `current change`; `github_issue_tracker.py`; `bootstrap_saga_issue_tracker.py`; remote/durability/bootstrap/issue/layout checks: 122 passed; strict mypy and Ruff. | Supply and verify the actual GitHub App installation, network and deployed replica/restart acceptance. The adapter grants no merge, promotion, approval or execution authority. |
| 2026-10-15 | implemented | Bound Bragi's existing off-path training contract to one exact-digest, exact-source-revision reviewed batch with consented corpus, complete external results and distinct evaluator/reviewer principals, then invoked it once at configured startup. | `current change`; `bragi_intent_training_evidence.py`; `bootstrap_bragi_intent_training.py`; source/training/bootstrap/layout checks: 59 passed; strict mypy and Ruff. | Supply an actual consented, independently evaluated reviewed batch and retain deployed-provider acceptance. No semantic-quality, activation, or runtime-routing claim is inferred. |
| 2026-10-15 | implemented | Bound Forseti's inert retrospective what-if path to one exact-digest, exact-source-revision reviewed historical archive with explicit finite completeness, ordered inputs and no recent-window fallback. | `current change`; `forseti_historical_replay.py`; `bootstrap_forseti_replay.py`; source, what-if, bootstrap and layout checks: 64 passed; strict mypy and Ruff. | Supply an actual reviewed archive and retain deployed database/broker acceptance. The source does not create history, certify operational completeness, approve, or execute. |
| 2026-10-15 | implemented | Bound Loki's off-path generator and frozen corpus to one exact-digest, exact-source-revision reviewed immutable snapshot with duplicate coverage rejection and exact design-reference invocation. | `current change`; `loki_scenario_evidence.py`; `bootstrap_loki_scenarios.py`; source/bootstrap/adversarial/schedule/layout checks: 49 passed; strict mypy and Ruff. | Supply actual reviewed input and retain explicit invocation, Human approval, Chaos execution and verified recovery receipts; no authority or operational acceptance is inferred. |
| 2026-10-15 | implemented | Bound Mimir's promotion, regression and deprecation maintenance ports to one exact-digest, exact-source-revision, closed immutable evidence snapshot without treating draft catalog review as promotion. | `current change`; `mimir_maintenance_evidence.py`; `bootstrap_mimir_maintenance.py`; focused evidence/bootstrap/issue-close/layout checks: 58 passed; strict mypy and Ruff. | Supply a genuinely reviewed deployment manifest and retain runtime receipts; this source change does not perform review, regression, promotion, deprecation or issue closure. |
| 2026-10-15 | implemented | Added the conditional `operator.kill-switch.requests` command consumer to Var without changing Pantheon ownership, judgment, approval, execution, or LLM roles. | `0398357455`; Var/runtime/layout tests passed 96; strict mypy and Ruff passed. | Implement authorized state readback and retain deployed engage/no-execute/disengage evidence. |
| 2026-10-15 | implemented | Repaired the reproduced A/B/A inner-chain fork using a shared content-hashed revision journal and atomic head/audit commit; preserved bounded legacy records or held unverifiable migration. | `current change`; #2149; `audit_chain_journal.py`; `audit_chain_rehydrate.py`; 165 owning checks, one 1,500-append restart and five real isolated PostgreSQL checks; five-source strict mypy and Ruff. | Quiesce old writers before deployment; separately review longer legacy migration; retain remote identity and actual deployment acceptance. |
| 2026-10-15 | implemented | Isolated Bragi evaluator revision inputs, rejected changed baseline/candidate content or JSON types before storage/publication, and protected returned candidates from retained evaluator references. | `current change`; `bragi_intent_training.py`; five new mutation/isolation regressions; learning/layout checks: 35 passed; one-source mypy and Ruff passed. | Independent evaluator, consent-filtered source corpus, reviewed activation and deployed-provider acceptance remain open. |
| 2026-10-15 | implemented | Bound Bragi training run/publication/stage identity to the complete corpus, consent, candidate and stage snapshot; retained distinct review revisions without changing runtime routing. | `current change`; `bragi_intent_training.py`, `bragi_runtime_helpers.py`, `bragi.py`; six new identity/storage regressions; learning/layout checks: 30 passed; three-source mypy and Ruff passed. | Independent evaluator, consent-filtered source corpus, reviewed activation and deployed-provider acceptance remain open. |
| 2026-10-15 | implemented | Added request-pinned Forseti what-if outbox delivery with closed/content-hashed records, claim-fenced replica publication, completed-only compaction, startup/maintenance recovery and identical-key crash replay. | `current change`; `forseti_what_if_publication.py`; focused what-if/outbox/layout/workflow/primary-pipeline checks: 211 passed; three-source mypy and Ruff passed. | Bounded retained-request deduplication is implemented; full historical context, deployed database/broker acceptance and other maintenance-source bindings remain open. |
| 2026-10-15 | implemented | Prevented explicit empty or mismatched single-target declarations from falling through to an undeclared outer resource; preserved exact single-target execution and reconciled the existing batch implementation. | `current change`; `thor_batch.py`; batch/layout/workflow checks: 51 passed; one-file mypy and Ruff passed. | Existing target-scoped rollback, rollup audit and durable approval/restart mechanics pass synthetic checks; deployed identity, rollback/effect and broker acceptance remain separate. |
| 2026-10-15 | implemented | Persisted the bounded v1 Forseti comparison window through the existing StateStore: 512 records, closed fields, content hashes, eight bounded CAS attempts and two-second storage deadlines. Startup and each comparison restore validated committed inputs; storage faults preserve primary judgments and hold comparison. | `current change`; `forseti_quality_retention.py`; what-if/layout/workflow/primary-pipeline checks: 176 passed; four-source mypy and Ruff passed. | Publication deduplication and complete historical Rule/policy/evidence replay remain open; memory-provider tests are not deployed database or broker acceptance. |
| 2026-10-15 | implemented | Preserved Forseti's original no-rule ActionType and recorded judgment-table digest when retrospective comparison follows a table update. | `current change`; `forseti_quality_runtime.py`, `forseti_what_if.py`; what-if/layout/workflow checks: 41 passed; two-file mypy and Ruff passed. | Retain complete historical inputs and publication deduplication durably; full-context replay and provider restart acceptance remain open. |
| 2026-10-15 | implemented | Bound Mimir issue-close regression evidence to the post-promotion observation window; future promotion, pre-promotion regression and future completion publish nothing and leave Saga issues open. | `current change`; `mimir_governance_maintenance.py`; issue-close/layout checks: 35 passed; one-file mypy and Ruff passed. | Bind reviewed promotion/regression/deprecation producers and retain runtime receipts; temporal checks do not create source authority. |
| 2026-10-15 | implemented | Isolated Bragi candidate construction from holdout records, rejected shared input digests before evaluation, and bound exactly one evaluation result to each frozen baseline and expected owner. | `current change`; `bragi_intent_training.py`; learning/layout checks: 24 passed; one-file mypy and Ruff passed. | Bind an independent evaluator and consent-filtered source corpus; reviewed activation and runtime acceptance remain open. |
| 2026-10-15 | implemented | Connected explicit bounded Loki recurring schedules to standard initialization with exact catalog validation, required source anchor/evidence references, duplicate-key rejection and no authority-bearing extra fields. | `current change`; bootstrap/Loki/adversarial/sampling/layout checks: 57 passed; focused mypy and Ruff passed. | Retain actual declared-schedule/HIL/recovery/Chaos receipts; off-path generation and other original integrations remain open. |
| 2026-10-15 | implemented | Bound Mimir's read-only active Rule generation poller through standard bootstrap with create-only audit, bounded retention and revision CAS. | `current change`; observation/issue-close/bootstrap checks: 20 passed; restart, concurrent change and corruption/substitution checks; Ruff and two-file mypy passed. | Promotion/regression/deprecation readers, Bragi evaluator and actual runtime receipts remain open. |
| 2026-10-15 | implemented | Required an explicit aware Loki schedule anchor and reconciled the current shared development binding-source implementation against actual code. | `current change`; schedule/adversarial/sampling checks: 25 passed; one-file mypy and Ruff; development composition/source checks: 26 passed. | Reviewed schedule/scenario sources, actual profile/Owner receipts and other operational acceptance remain open. |
| 2026-10-15 | implemented | Added explicit current-inventory Freyr MetricProvider sampling and standard bootstrap binding without default targets or fabricated freshness. | `current change`; routed provider/sampling/bootstrap checks: 56 passed; seven source substitution/positive cases; Ruff and two-file mypy passed. | Retain actual configured sampler receipts. Reviewed Loki scheduling, maintenance sources and operational acceptance remain open. |
| 2026-10-15 | implemented | Bound standard ordered-poison halt persistence to the existing service-owned StateStore and globally bound local Saga issue operation identity, including retained-history rehydration. | `current change`; bootstrap, poison-clear, runtime and Mimir issue checks: 114 passed; Ruff and two-file mypy passed. Freyr source-time checkpoint `6014bf1bd9`: 11 passed. | Remote broker/database restart, remote GitHub App identity, Saga replica publication, recurring source bindings and governed handover remain open. |
| 2026-10-08 | implemented | Forseti's baseline evaluation records `compliant` only when the resource carries every property the Rule declares in `evaluates`; otherwise the pair abstains with `property_unobserved`. A deny stays `violated`. | `current change`; `forseti_baseline_evaluation.py`; `test_forseti_baseline_evaluation.py` with worker and Saga audit suites. | Inventory collection still has to supply the normalized properties ([framework Rule evidence ledger](../../roadmap-implementation/rules-and-detection/framework-rule-evidence.md)). |
| 2026-10-04 | implemented | Hardened Forseti's prospective-lineage publication path without changing `PANTHEON_SPECS`, topics, role bindings, approval, or execution authority. Missing Forseti-owned judgment values now produce no `ProspectiveLineage` and an explicit unavailable reason on the Verdict, while complete values still publish only through Forseti's owned `object.prospective-lineage` topic. | `current change`; `agents/_framework/forseti_arbitration.py`; `delivery/prospective_lineage.py`; focused prospective-lineage and agent layout checks. | Retain the operating-ontology residual: one complete governed runtime episode is required before claiming source/projector replay evidence. |
| 2026-10-02 | implemented | Added Saga's append-only audit binder for baseline evaluation outcome and completion records. | `current change`; `saga.py`; `test_saga_baseline_evaluation_audit.py`; focused Saga/Forseti/Pantheon tests. | Operator projection and Console status remain in their own #1199 package. |
| 2026-10-02 | implemented | Added Forseti-owned complete-inventory baseline evaluation materialization through a focused `_framework` helper and typed Forseti method. | `current change`; `forseti_baseline_evaluation.py`; `forseti.py`; focused Forseti and Pantheon tests. | Saga persistence, Operator projection, and Console status remain in their own #1199 packages. |
| 2026-10-01 | implemented | Closed critique rounds six to eight. Mimir, Muninn, and Saga route their remaining publications through fenced outboxes; Operator Incident creation is signed and Core verifies the receipt before opening an Incident; the default payload validator covers issue, audit-entry, rule, and policy records and accepts every real producer shape; Thor republishes a claimed terminal ActionRun byte-identically after a crash; replay fences finalize regardless of expiry and report post-side-effect failures as applied-but-unfinalized; and Huginn, Loki, Vidar, Forseti, and Norns report publication only after broker acceptance. Round eight found no Medium or higher finding. | `current change`; `services/core-control-plane/src/fdai/agents/**`; `services/core-control-plane/src/fdai_core_service/incident_creation_consumer.py`; `services/operator-service/src/fdai_operator_service/action_confirmation_runtime.py`; `packages/service-contracts/src/fdai_service_contracts/incident_creation.py`; `pytest services/core-control-plane/tests/{agents,runtime,scenarios,providers}`: 4533 passed, 1 skipped; real provider matrix on loopback Redpanda and PostgreSQL: 63 passed twice. | Bind and validate the remaining production ports and live or deployment evidence listed below. |
| 2026-10-01 | implemented | Closed the fifth critique round. Saga issue auto-close became a checkpointed two-phase flow with a recurrence re-check and cancellation audit; a failed first ActionRun publication rolls back the unpublished run and its exact resource claim; enforce startup validates per-`(ActionType, rollback_contract)` coverage; `object.rollback` records are schema-validated; Vidar rehearsal cadence waits for publication; Bragi outboxes are claim-fenced; Heimdall keeps large replay payloads; and Loki, Freyr, and Njord no longer report unpublished or stale work as complete. | `current change`; `services/core-control-plane/src/fdai/agents/**`; `test_bragi_outbox_fencing.py`, `test_heimdall_large_publication.py`, `test_stale_sample_fences.py`, `test_mimir_issue_close_evidence.py`, `test_vidar_dr_failover_rehearsal.py`, `test_thor_durable.py`, `test_runtime.py`, `test_governance_authority.py`; `pytest services/core-control-plane/tests/{agents,runtime,scenarios,providers}`: 4463 passed, 1 skipped. | Bind and validate the remaining production ports and live or deployment evidence listed below. |
| 2026-10-01 | implemented | Hardened the phase-2 Agent Pantheon capabilities through repeated critique rounds: signed, fence-ordered ordered-poison-halt clears; receipt schema `1.1.0` with presence-aware workflow lineage and pending-then-final replay fences; token-fenced durable publication outboxes with bounded publish, paged recovery, per-row deferral, and maintenance re-drive; per-ActionType rollback readiness; batch refusal accounting; bounded specialist sampling and recoverable Loki windows; and exact-key `delete_state` retention. Oversized members moved into `_framework` capability modules without behavior change. | `current change`; `services/core-control-plane/src/fdai/agents/**`; `services/operator-service/src/fdai_operator_service/**`; `services/core-control-plane/tests/agents/test_outbox_publication_hardening.py`; `pytest services/core-control-plane/tests/{agents,runtime,scenarios,providers}`: 4407 passed, 1 skipped; real provider matrix on loopback Redpanda and PostgreSQL passed twice. | Bind and validate the remaining production ports and live or deployment evidence listed below. |
| 2026-10-01 | implemented | Documented the phase-2 Agent Pantheon capabilities: pre-flight receipts, DR contracts, signed operator-request receipts, schema learning, intent-training evidence, Mimir and Norns issue-close support, Freyr/Loki specialist loops, poison-halt clear semantics, cost annotations, multi-target batch semantics, and Muninn compaction. | `current change`; `docs/roadmap/agents/agent-pantheon*.md`; `docs/roadmap/agents/agent-pantheon-implementation*.md`; `docs/roadmap-implementation/agents/agent-pantheon.md`; focused checks listed in the final report. | Bind and validate the remaining production ports and live/deployment evidence listed below. |
| 2026-09-29 | implemented | Thor, Heimdall, Mimir, and Forseti now record the independent verifier's explicit rejection class and cite its rejection record while keeping their roles, owned objects, and topics. Thor's test-context dispatch hold sets the `ActionRun` outcome and `evidence_rejection_ref` on `object.action-run`; Heimdall excludes scoring in `ForecastOutcome` `1.2.0` on `object.forecast-outcome`; Mimir appends a `test_context.transition_refused` audit entry and publishes no `object.policy`; Forseti's held verdict carries `evidence_rejection_ref`. Only `unavailable` keeps each generic reason, issuance stays a bounded provider call, and no execution or promotion authority changes. | `current change`; `agents/_framework/{thor_execution,thor_action_run,thor_persistence,forseti_judgment}.py`; `tests/agents/test_operational_evidence_owner_records.py`; see the [independent operational evidence ledger](../../roadmap-implementation/rules-and-detection/independent-operational-evidence.md) | Purposes without a bound verifier readback still reach these agents only as `unavailable`. |
| 2026-09-28 | implemented | Closed the residual default-profile paths by which learned patterns and predictions became action proposals, gated on the existing `governed-execution` product add-on. The control-loop builder passes `RuntimeProductSelection.governed_execution` to the control loop, and Pantheon composition passes the control loop's value to Forseti, so no second selection input exists. Without the add-on, Forseti answers forecasts and capacity-fed arbitration with ActionType-free Verdicts and builds no decision options or kinetic proposals from a prediction, and the control loop stops T1 learned reuse before it builds an Action. Every settled advisory arbitration marks its correlation unresolved as the governed path does, publishes one Verdict under a per-correlation lock, and Thor holds the correlation durably with a terminal non-action claim in its ActionRun store, so a later Verdict on it is refused after a restart or gate eviction as a reused correlation is refused on the governed path; no ActionRun, approval, or executor call results. With the add-on, the existing gates run with one deliberate restriction: an action Verdict derived from a forecast without an exact `mode: enforce` is capped at `shadow_only`. Roles, topics, and `PANTHEON_SPECS` are unchanged. | `current change`; 50 cases in `test_learned_output_profile_boundary.py`, `test_learned_output_arbitration_gate.py`, `test_learned_output_durable_gate.py`, `test_learned_reuse_profile_boundary.py`, and `test_bootstrap_pantheon_product_selection.py`, a mutation check for each gate, the unresolved mark, the publication retry and lock, the durable hold, and both composition hand-offs, and the governed-path arbitration, decision-case, specialist, and T1 wire tests updated to select the add-on through the product profile; framework layout, Ruff, and strict mypy passed. | Review T2, anomaly-action, alert-noise, and other learned-evidence consumers. No live validation was performed. |
| 2026-09-27 | in-progress | Integrated a trusted-source-verified full-authority development envelope through the real Forseti, Var, Thor, and Vidar typed path while preserving fixed roles and topics. Original and effective quorum remain distinct, and replay identity includes the exact grant only for the selected profile. | `current change`; 723 focused authority, bus, replay, and adjacent cases passed; layout, Ruff, and strict typing checks passed. | Implement and bind the authoritative deployment source, then retain governed runtime receipts. No live validation was performed. |
| 2026-09-22 | validated | Repaired local Core startup and shutdown resource ownership. Runtime settings now reuse the one runtime-owned StateStore pool, Pantheon consumer shutdown grants bounded finalization after the first drain deadline, and destructive local broker reset holds every managed service lock so a disconnected live consumer cannot appear idle. Agent roles, topics, model policy, promotion state, and authority are unchanged. | `current change`; focused shared-store, ordered shutdown, delayed stream-close, consumer retry, broker reset fence, framework layout, Ruff, and strict typing checks; the managed restart reached 12/12 readiness with one lock-owned process pair per service and no repaired error signature after the new generation marker. | No work remains for this bounded lifecycle repair. Deployed runtime validation and promotion evidence remain separate. |
| 2026-09-21 | implemented | Added a closed ontology ContextIndex envelope and owner-specific runtime subscription wrapper, with Heimdall and Saga ContextIndex subscriptions and typed Huginn ingress. Corrected the domain-schema/transport-version distinction exposed by the real bus test. | `current change`; focused ContextIndex routing, framework layout, adjacent Rule-generation flow, and exact audit-before-seal checks. | Bind real source/vector validation, audited pointer admission, terminal replay, and runtime consumers. The fixed agent roles, hot-path model policy, package activation, and execution authority remain unchanged. |
| 2026-09-21 | implemented | Split Forseti's owner-authenticated cross-vertical intake, Odin arbitration, decision-case finalization, HIL fallback, kinetic proposal validation, and prospective-lineage publication into one focused private framework mixin. Forseti remains the Judge and sole publisher of its four owned object topics; it gains no approval or execution authority. | `current change`; `agents/{forseti.py,_framework/forseti_arbitration.py}`; 12-lens critique; 145 focused role/arbitration/quorum tests plus layout, parity, import, Ruff, and strict mypy gates. | Retain governed runtime evidence for timeout HIL closure, Odin outage, duplicate delivery, and prospective-lineage materialization. |
| 2026-09-21 | implemented | Split Thor's durable ActionRun codec, verdict validation, audit-gated execution phase, replay/publication lifecycle, effect closure support, and read-only conversation projection into focused private framework modules. Durable replay now rejects prospective lineage without its paired kinetic proposal. Thor remains the sole privileged executor and ActionRun publisher; AgentSpec, topics, quorum, approval, audit, rollback, effect-verification, and model policy are unchanged. | `current change`; `agents/{thor.py,_framework/thor_*.py}`; Thor durability, conversation, and framework-layout checks passed 203 cases; focused strict mypy passed. | Retain governed runtime evidence for degraded shadow, audit-before-I/O, restart replay, independent effect closure, and the existing live-promotion prerequisites. |
| 2026-09-20 | implemented | Made legacy pipeline tests inject their intended operator RBAC and ActionType semantics, retained unknown-principal denial and missing-catalog quorum two, and aligned the Bragi fixture with Conversation-before-Turn publication. Runtime code changed only by a comment compaction at the existing 800-line ceiling. | `current change`; 83 focused agent tests and 122 frozen replay tests passed; focused Ruff and strict mypy passed. | Retain protected CI evidence; no role, topic, approval, execution, or recovery authority changed. |
| 2026-09-20 | implemented | Split Huginn's bounded durable ingress journal across at most 64 deterministic shards and added revision-CAS migration that compacts the legacy single row. Routine claim and publication updates no longer duplicate authority-free delivery checkpoints into audit; recovery and migration remain audited. Exact total capacity, pending leases, normalized retry payloads, restart replay, collision rejection, and the broker acceptance/checkpoint boundary are unchanged. | `current change`; focused legacy migration, eviction, restart, lease, collision, checkpoint-audit, discovery, Ruff, and strict mypy checks. | Retain governed broker interruption and restart evidence; at-least-once redelivery remains possible across the broker-acceptance/checkpoint crash window. |
| 2026-09-20 | implemented | Made Huginn discovery health fail-visible. The snapshot reports projection binding and marks delivery-owned cursor, backpressure, and source-health signals `not_observed` instead of implying that absent observations are healthy. | `current change`; focused Huginn health contract and discovery suite. | Bind deployment-owned observations when available; no cursor, transport, or provider authority moved into Huginn. |
| 2026-09-20 | implemented | Reconciled the earlier ownership-correction and Loki rows: their Bragi and ResilienceScore source residuals are superseded by the later producer-completion rows above. | `current change`; append-only ledger ordering and focused producer evidence. | Deployed Bragi callbacks and governed runtime evidence remain; no source producer is still unimplemented. |
| 2026-09-20 | implemented | Removed Loki's raw `detected_at`/attribute timestamp fallback. ResilienceScore candidate cutoff now uses only Huginn-validated `occurred_at` or trusted `ingested_at`, so the real normalized producer path is reachable without accepting an unvalidated time source. | `current change`; focused source-time, ingestion-time fallback, raw-time rejection, and Huginn-to-Loki end-to-end checks. | Retain governed runtime score-refresh evidence; no durability claim is made for the bounded conversational projection. |
| 2026-09-20 | implemented | Added a bidirectional producer-completeness regression over all owned Pantheon topics. It would reject the removed dead claims and future ownership declarations without a concrete call path. | `current change`; complete registry invariant suite. | Extend the extractor only when a reviewed producer introduces a new call shape; do not add allowlisted dead topics. |
| 2026-09-20 | implemented | Added Bragi's missing `Conversation`, `UserPreference`, and `PostTurnReview` producer boundaries. Conversation publication is once per session and precedes its first Turn; preference payloads hash the principal and bind revision to a separate content digest; post-turn review reaches Norns only through the Bragi-owned topic. | `current change`; focused producer, privacy, idempotency, no-bus, Norns intake, conversational, runtime, governance, Ruff, mypy, import, and LOC checks. | Bind the deployed Operator preference store and non-blocking post-turn queue to the typed Bragi methods; retain restart and duplicate-delivery receipts. |
| 2026-09-20 | implemented | Added Loki's missing `object.resilience-score` producer from a strict Huginn-owned normalized Event. Boolean, non-finite, out-of-range, incomplete, or forged inputs produce no candidate; a valid candidate remains pending at Forseti until the other verticals arrive. The score participates in replay identity, so same-key score substitution closes to HIL instead of appearing duplicate. | `current change`; focused Loki producer, invalid-input, owner-authentication, score-substitution, Forseti pending-state, Wave 5, and cross-vertical checks. | Implement the separately declared Bragi session events and retain governed runtime score-refresh evidence. |
| 2026-09-20 | implemented | Removed four unproduced event-bus claims from `AgentSpec.owns`: embedded `ActionAttempt`, core RCA projection, and graph-only `Budget` and `SizingRecommendation`. The fixed 15 agents and global judge, approver, executor, auditor, and recovery roles are unchanged. | `current change`; Pantheon registry, topics, ontology alignment, doc parity, Console agent contract, and focused specialist checks. | Implement the separately declared Bragi session events and Loki `ResilienceScore` producer; retain graph materialization evidence separately from bus publication. |
| 2026-09-20 | implemented | Replaced process-only Huginn deduplication in production composition with a bounded StateStore CAS journal. Pending publication retains the original normalized Event and Change, active replica leases prevent concurrent takeover, startup restores completed keys, and idempotency-key payload substitution fails closed. | `current change`; focused publish-interruption, lease-expiry restart, live-claim collision, completed-key rehydration, payload-collision, discovery, runtime, Ruff, and mypy checks. | Retain governed broker interruption and restart evidence; at-least-once redelivery remains possible across the broker-acceptance/checkpoint crash window. |
| 2026-09-19 | implemented | Persisted Loki's proposal-level blast-radius reservations through revision-fenced StateStore updates and restored them before consumers start. Loki now reads Thor-owned safe terminal ActionRuns only to release an exact experiment, ActionType, and target reservation; failed, unknown, forged, or mismatched closure retains the reservation. Loki remains advisory and gains no judgment, approval, or execution authority. | `current change`; `loki_reservations.py`; Loki, runtime, subscription, restart, replay, and cross-replica focused checks; strict mypy and Ruff. | Retain a governed deployed chaos proposal, HIL, terminal ActionRun, and reservation-release trace; no Chaos enforce promotion is inferred. |
| 2026-09-19 | implemented | Removed ActionType-name heuristics from the shared irreversible-action decision. The catalog's `irreversible` field is now the only positive reversibility evidence; an unavailable catalog fails closed to quorum two. Forseti remains the judge, Var remains the approver, and Thor remains the sole executor. | `current change`; `action_semantics.py`; focused quorum and catalog regressions; framework layout, strict mypy, and Ruff. | Retain a deployed irreversible-action decision receipt with the pinned ActionType digest; no promotion state changes. |
| 2026-09-19 | implemented | Removed the example-principal fallback from Forseti's operator RBAC. An absent deployment policy now grants no operator action authority, while explicitly injected policies retain the same deny-and-security-event behavior. Agent roles, topics, model policy, and execution authority are unchanged. | `current change`; `forseti.py`; focused RBAC regressions; Wave 3 and framework layout checks; strict mypy and Ruff. | Retain deployed RBAC decision evidence with the existing live-shadow cohort; no enforce promotion is inferred. |
| 2026-09-17 | implemented | Restored Heimdall's explicit public export for the existing `ActionObservationHook` after integration exposed a strict-typing mismatch. Roles, topics, observation behavior, and authority are unchanged. | `current change`; `heimdall.py`; framework layout checks; targeted strict mypy. | No operational validation is inferred; retain the existing live effect-closure work. |
| 2026-09-16 | implemented | Preserved active handler state across periodic runtime snapshots and published the 15 independent agent records concurrently, so one slow Event Hubs round trip no longer serially extends every refresh. Roles, topics, judgment, and authority are unchanged. | `current change`; `delivery/agent_activity.py`; `runtime/bootstrap_pantheon.py`; focused agent activity, runtime shutdown, inventory, analyzer, and observation checks passed 260 cases; strict mypy and Ruff passed. | Retain deployed activity evidence. Initial full-inventory Rule evaluation and its current findings summary remain tracked by [issue #1199](https://github.com/dotnetpower/fdai/issues/1199). |
| 2026-09-15 | implemented | Repaired prediction-foundation CI registrations and moved Mimir context handling, Muninn Pattern reads, Heimdall history ingress, and Forseti readiness recording into focused framework helpers. Roles, owned topics, bounded waits, and authority are unchanged. | `current change`; [PR #1029](https://github.com/dotnetpower/fdai/pull/1029); 234 focused extraction tests, 316 admission-path tests, 55 structural regressions, three actual loopback PostgreSQL tests, strict mypy and Ruff. | Protected CI and merge remain pending; prediction follow-up work stays in issues #1021 through #1026. |
| 2026-09-15 | implemented | Reconciled Var's public pending-ticket types with protected main and moved its existing assignment-review binding into the focused assignment workflow helper after rebase. | `current change`; 125 focused layout, assignment, and Wave 3 tests; strict mypy, Ruff, and enforced LOC. | No approval, assignment, role, or authority behavior changed; resolve the recorded Low-severity residuals. |
| 2026-09-15 | implemented | Moved Var shadow-review records, bounded ticket eviction, and blocked-attempt deduplication into the focused ticket-identity helper after rebasing onto protected main. | `current change`; Wave 3, runtime, and quorum suites passed 193 tests; strict mypy, Ruff, agent-import, and enforced LOC passed with Var at 800 lines. | No approval behavior or authority changed; resolve the two recorded Low-severity residuals. |
| 2026-09-15 | implemented | Validated active durable ActionRun identity before lifecycle-rank suppression and before Thor can reserve idempotency or claim a resource. A peer generation sharing a correlation now fails before execution and cannot hide the canonical active run. | `current change`; active-row and cross-replica conflict regressions; provider lease helpers extracted under the LOC ceiling. | Resolve the two recorded Low-severity residuals. |
| 2026-09-15 | withdrawn | Withdrew reused-correlation generation replacement after independent review found decision, delivery-order, delete, and resource-claim races. Thor, Var, and durable adapters now bind each correlation to one immutable ActionRun identity and reject every distinct generation; exact same-generation replay remains idempotent. | `current change`; live and durable reuse rejection, legacy tombstone, released-claim, stale authority, and shadow partial-quorum restart regressions passed 300 tests. | Resolve the two recorded Low-severity residuals. |
| 2026-09-15 | implemented | Preserved the prior action idempotency generation in inactive Thor tombstones and CAS-replaced the row only for a distinct generation. Reused correlations now persist a new shadow HIL run without resurrecting the completed run. | `current change`; stale-generation suppression, tombstone replacement, and reused-correlation partial-quorum restart regressions passed. | Resolve the two recorded Low-severity residuals. |
| 2026-09-15 | implemented | Persisted Thor ActionRuns in production shadow mode whenever Var uses durable recovery, so an incomplete quorum and its exact matching run rehydrate together before the second approval. | `current change`; partial-quorum shadow restart plus runtime and bootstrap suites passed 137 tests; strict mypy and Ruff passed. | Resolve the two recorded Low-severity residuals. |
| 2026-09-15 | implemented | Bound Var approvals and Vidar rollbacks to one lifecycle-stable ActionRun digest, scoped their durable records by that identity, and made Thor reject stale authority messages before execution or claim release. | `current change`; authority identity, correlation-reuse, rollback, and full Agent suites; strict mypy, Ruff, agent-import, and LOC gates passed. | Persist matching Thor ActionRuns in shadow mode, then resolve the two recorded Low-severity residuals. |
| 2026-09-15 | implemented | Required Vidar to normalize a bounded non-whitespace rollback receipt before recording success, made the durable terminal codec reject blank/noncanonical receipts, and made Thor independently retain the resource claim for a blank succeeded payload. | `current change`; Wave 3, T2 recovery-chain, and Thor durability suites passed 161 tests; strict mypy and Ruff passed. | No source-level work remains for rollback receipt completeness; three Low-severity residuals remain open. |
| 2026-09-15 | implemented | Kept a saturated Norns recovery retryable by appending the inert fingerprint candidate before marking the fingerprint proposed. Capacity failure can no longer make an unpublished candidate appear delivered. | `current change`; focused saturation reproduction plus Norns durability, coverage, and runtime suites passed 162 tests; strict mypy and Ruff passed. | Resolve the three recorded Low-severity residuals without widening agent roles or authority. |
| 2026-09-15 | implemented | Consolidated the implemented T1/T2, Var, Vidar, Saga, Norns, and Bragi replay contracts in this focused runtime owner after the legacy Pantheon and project-structure documents reached their size ratchets. | `current change`; 1,372 campaign safety tests, 170 Cost Governance isolation tests with one environment-dependent PostgreSQL skip, strict mypy, Ruff, and structural/documentation gates. | Close the two recorded Low-severity residuals without widening agent roles or authority. |
| 2026-09-15 | implemented | Restored final CI compatibility without changing runtime behavior: moved verified execution-outcome classification to its focused module, bound the rubric test candidate to its trusted target, exercised Norns through `object.issue`, and renamed Var's locked private decision helper so the natural-language semantic detector does not misclassify canonical enum validation. | `current change`; focused ControlLoop package, rubric, and tier tests; Norns, Var, framework-layout, semantic-routing, Ruff, strict mypy, LOC, translation, and design checks. | The two recorded Low-severity residuals remain; no role, topic, approval, execution, or promotion authority changed. |
| 2026-09-14 | implemented | Removed an unrelated ActionRun fingerprint field from the activity-attribution change so durable and recovery identity remains unchanged. | `current change`; full mypy plus focused Thor durability and recovery regressions. | Retain deployed audit and activity evidence for the exact merged revision. |
| 2026-09-14 | implemented | Separated operational activity attribution into mechanical actor, accountable `owner_agent`, and authenticated `producer_principal`. Control-loop measurements map to Heimdall, RCA to Forseti, startup audit to Saga, observation campaigns to their declared owner, and Saga audit mirrors identify Saga without replacing the audited principal. | `current change`; service-contract, control-loop, provider-adapter, observation-campaign, startup-probe, pipeline, and Operator projection tests. | Retain deployed audit and activity evidence for the exact merged revision; no role, topic, or execution authority changed. |
| 2026-08-13 | in-progress | Replaced the broad W0-W8 completion claim with independently evidenced implementation areas. | current change | Gather live evidence and complete separately reviewed promotion before claiming validation or enforce operation. |
| 2026-08-14 | implemented | Made optional conversational T2 synthesis conditional on deterministic conflict evaluation over bounded T1 answer signals. | `current change`; 36 focused deliberation tests and framework-layout checks. | Retain governed runtime evidence for the no-escalation and conflict-escalation branches. |
| 2026-08-17 | implemented | Added a bounded Huginn-to-Heimdall continuity evidence handoff and retained the recognized observed reason on the Incident candidate. | `current change`; focused trace-to-Incident chain passed with forged action-like input excluded. | Retain the governed live scenario evidence tracked by issue #142. |
| 2026-08-23 | implemented | Added Heimdall's typed terminal ActionRun observation path with exact artifact restoration and independently verified Azure effect collection. | `current change`; executed-action observation, Azure collector, composition, runtime topic, and Pantheon parity checks. | Bind the deployment-owned signed-context issuer and retain a governed live closure receipt. |
| 2026-08-23 | implemented | Added the O7 immutable evidence consumer, manifest-bound causal and measurement-unit verifiers, durable receipt sink, and opt-in measurement job. | `current change`; operational-promotion source, runner, persistence, CLI, and Terraform checks. | Implement the governed live-batch producer and accumulate action-specific evidence before promotion review. |
| 2026-08-24 | implemented | Preserved every selected expected effect and its independent outcome in the operational hypothesis lineage without changing any agent role, topic, or authority. Singular-only stored records retain one-effect read compatibility, and ambiguous dual-field records fail closed. | `current change`; `hypothesis_lineage.py`; `ActionOption.yaml`; focused lineage and competency checks passed 15 cases. | Complete the remaining lineage producer, signed-context, and live-batch prerequisites. |
| 2026-08-25 | implemented | Made Thor recheck the live startup-readiness authority ceiling both when dispatching a Verdict and immediately after Human approval. A degraded, expired, or failed refresh now forces new and parked runs to shadow before executor I/O without changing AgentSpec, topics, judgment, approval, audit, or rollback ownership. | `current change`; Thor durable auto, approval, and authority-provider failure regressions; Pantheon layout and import gates. | Retain one deployed degraded-shadow ActionRun and prove the privileged executor was not invoked. |

### Remaining work

- [x] Reconcile one-to-many `expects` links with runtime expected-effect lineage and preserve one
  independent outcome per selected effect, as recorded in
  [Operational Learning Ontology](../rules-and-detection/operational-learning-ontology.md).
- [ ] Advance Saga audit and `object.issue` publication checkpoints through monotonic revision CAS,
  then retain a two-replica regression showing one audit append and one publication.
- [ ] Bind each issue operation id globally to one fingerprint and request digest, then retain a
  regression showing that reuse across fingerprints fails closed.
- [ ] Complete the remaining prerequisites: bind the deployment-owned signed-context issuer,
  preserve the remaining Forseti-owned causal lineage properties, construct the real runtime
  producer, and implement the governed live-batch producer.
- [ ] Demonstrate declared degradation behavior against operating dependencies, without widening
  any agent's role, topic ownership, model policy, or action authority.
- [ ] Complete [issue #1199](https://github.com/dotnetpower/fdai/issues/1199) by emitting durable
  baseline evaluation work from complete inventory, retaining Forseti judgment and Saga audit
  ownership, and materializing a current Rule findings summary without inferring zero from gaps.
- [ ] Run the declared KPI collectors against a retained live-shadow cohort on one pinned runtime,
  catalog, ActionType, workflow, and scenario-set revision.
- [ ] Retain authoritative outcome, recurrence, rollback, and zero-escape evidence with sample counts
  and confidence intervals for each promotion candidate.
- [ ] Complete an independent promotion review and record the authoritative promoted-set receipt
  before enabling or reporting pantheon enforce operation.
- [ ] Review T2 proposals grounded on retrieved case history, anomaly-action candidates,
  alert-noise learning, and every other learned-evidence consumer against the
  [learned and predicted output boundary](#learned-and-predicted-output-boundary), then close or
  record each path with a focused test. This is a follow-up hardening item for the closed
  [issue #1541](https://github.com/dotnetpower/fdai/issues/1541).
- [ ] Supply a real reviewed Mimir maintenance manifest and retain its runtime receipt; retain an
  actual configured Freyr sampling receipt; supply reviewed Loki scenario input and invocation
  receipts; bind Bragi reviewed activation; record focused runtime evidence for each configured
  port.
- [ ] Port Forseti retrospective what-if retained-input replay to durable storage and record a
  restart-safe regression for replayed inputs.
- [ ] Decide whether durable ordered-poison-halt storage should be enabled in production, then
  record either the bound storage evidence or the explicit opt-in decision.

## Design at a glance

The waves describe dependency order, not separate sources of authority. Completed implementation
detail belongs to the current agent, workflow, ontology, and runtime owners. This document retains
only the coordination summary and the composition rules that connect those owners in a live
process.

| Wave | Bounded outcome | Current owner |
|------|-----------------|---------------|
| **W0** | Documentation and ontology foundations | [Agent Pantheon](agent-pantheon.md), [Agent Workflows](agent-workflows.md) |
| **W1** | Agent framework, fixed registry, topics, and two-port skeleton | [`agents/_framework/`](../../../services_rs/core-control-plane/src/) |
| **W2** | Saga, Mimir, Muninn, and Norns governance mechanics | [Agent Pantheon](agent-pantheon.md) |
| **W3** | Sensing, judgment, risk, rollback, and shadow execution chain | [Agent Pantheon](agent-pantheon.md) |
| **W4** | Deterministic-first conversation and arbitration | [Conversational Deliberation](conversational-deliberation.md) |
| **W5** | Cost, capacity, and resilience specialists | [Agent Pantheon](agent-pantheon.md) |
| **W6** | Audited handoff and security escalation | [Agent Pantheon](agent-pantheon.md) |
| **W7** | Independently promoted cross-agent workflows | [Agent Workflow Shadow Rollout](agent-workflow-rollout.md) |
| **W8** | KPI, promotion, and degradation evidence | [Agent Pantheon KPI and degradation policy](agent-pantheon.md#42-per-agent-kpi-success-and-degradation-signals) |

## 11. Wave 7 - Cross-agent workflows in shadow

The rollout order, per-workflow shadow gate, dependency, and anti-scope are owned by
[Agent Workflow Shadow Rollout](agent-workflow-rollout.md). Each workflow remains an independent
review, and no workflow reaches enforcement during this wave.

## Runtime composition contract

`PantheonRuntime` is the composition boundary for the fixed agent set. The implementation lives in
`services/core-control-plane/src/fdai/agents/_framework/runtime.py` and is assembled by
`services/core-control-plane/src/fdai/runtime/bootstrap_pantheon.py`.

### Durable authority and replay

These runtime contracts preserve the fixed role boundaries in [Agent Pantheon](agent-pantheon.md).
They provide restart and concurrency safety but do not grant judgment, approval, execution, audit,
recovery, or publication authority to a different agent.

#### Durable outbox rule

Every owner-local durable outbox follows the same retry contract: write a pending intent with the
stable idempotency key, publish the owned event, and only then mark the intent published. Startup
recovery republishes pending intents with the same idempotency key, so delivery is at-least-once and
consumers rely on their own idempotency fences instead of a best-effort broker acknowledgement.
Cancelled publish-to-mark windows are treated as replayable, not as proof that the work completed.
Terminal outbox rows compact into digest-only tombstones after the documented replay window for the
owning projection. The tombstone keeps the idempotency key, owner, topic, digest, and retention
deadline needed to suppress duplicate redelivery; it drops full payload bodies and mutable delivery
metadata.

Publication claims are fenced. Before it publishes, an owner claims the pending row with a unique
per-claim owner token and a `claimed_at` lease on its injected clock. Broker publication runs under a
timeout shorter than the lease and is cancelled and awaited on timeout or caller cancellation. Only a
compare-and-swap that still matches the claim token marks the row published or releases it after a
transport failure, so a late publisher whose lease was reclaimed cannot complete or reopen another
claim. Startup recovery pages `pending` rows and expired `publishing` rows up to an explicit backlog
cap and republishes them with their original idempotency keys and payloads. A row that fails to
publish, or a malformed row, is recorded and deferred instead of aborting startup, and bounded
maintenance re-drives deferred rows. Var final approvals, Saga audit entries (including derived
test-context, prospective-lineage, shadow-review, catalog-review, and document decision seals),
Muninn operational publications and investigation-strategy cohorts, Heimdall observation
publications, Mimir rule, policy, test-context policy, and issue-close evidence publications, and
Bragi publication outboxes follow this contract. Unpublished rows always keep their full replay payload;
Heimdall drops bodies above 8 KiB only from published tombstones and rejects a publication above
512 KiB before it writes any checkpoint.

An owner reports a publication, an acceptance, or a learned outcome as complete only after broker
acceptance. Claimed but unpublished Thor terminal ActionRuns, Huginn Events and Changes, Loki
chaos proposals, Vidar Rollback records, schema-cluster Events, Norns quiet-window support, and
Forseti retrospective what-if Verdicts stay retryable. Thor persists a terminal publication claim
with the original `terminal_at` before it publishes, so a terminal ActionRun republished after a
crash is byte-identical to the first copy and consumers deduplicate it by idempotency key.

#### Tier, approval, and command identity

- The authority ceiling evaluates an action at its actual originating T0, T1, or T2 tier. A
  fallback action cannot inherit T0 authority.
- Routing resolves nested `resource.type`, nested `resource.resource_type`, then the legacy flat
  form without guessing. T1 rejects malformed reuse identity, counter, confidence, and similarity
  evidence.
- T2 binds target, resource type, citations, and ActionType to trusted routing context. Exactly one
  cited routed rule authorizes the ActionType through `remediates` or `alternatives`, and that same
  rule flows through risk, human approval, and execution rendering. Catalog-declared
  `alternatives` are deterministic grounding evidence before semantic similarity.
- Mixed-model agreement requires distinct bounded canonical model identities. Different wrappers
  cannot let one model satisfy its own quorum.
- Var preserves the source ActionRun idempotency key and joins every normalized principal decision
  into an audited StateStore compare-and-swap (CAS) aggregate. Concurrent replicas derive quorum
  from the same immutable decision set.
- Var stores one final approval and its publication checkpoint before removing the ticket. Startup
  queries exact pending fields, finalizes terminal aggregates, and republishes stored final payloads
  before consumers start without asking a person to decide again.
- Thor stamps one lifecycle-stable ActionRun identity over correlation, action id and type, resource,
  action idempotency, parameters, quorum, initiator, rollback contract, verdict, and workflow
  lineage. Before any idempotency or resource claim, Thor atomically creates the initial durable
  ActionRun as a pending correlation claim. The first durable lifecycle publication promotes it to
  active; resource contention leaves it retryable but excludes it from restart recovery. Only the
  canonical identity is authoritative while pending, so a retry refreshes live non-identity fields
  such as shadow posture before promotion. Active rows and terminal tombstones preserve the
  canonical identity digest, so only an exact replay can recover the row. Duplicate dispatch reads
  only that correlation and never runs the cross-replica restart recovery sweep or changes an
  unrelated resource claim. A peer returns an exact active replay without caching the foreign run
  or its local mutex, and a pre-upgrade tombstone accepts only its matching non-empty idempotency
  generation as completed. Var scopes decision and final records by this identity, echoes it with
  explicit action fields, and Thor rejects a stale approval before execution. Thor and Var also
  claim the correlation for this identity; a different idempotency generation cannot reuse it.
- Restart never resurrects expired approval windows. Thor closes an approval that elapsed while the
  process was down with the same visible fail-closed expiry outcome it uses during live
  maintenance, so a resource is not held by a stale human-approval ticket.

#### Rollback claims and terminal replay

- Vidar claims the correlation and canonical rollback-command digest with an owner token and bounded
  lease before provider recovery. One stable effect-bearing field allowlist defines both executor
  input and digest, including parameters, action identity, workflow lineage, and rollback data while
  excluding regenerated delivery metadata such as `terminal_at`.
- A competing replica leaves a live lease unchanged and raises a retryable handler failure. After
  verified expiry, redrive closes the ambiguous claim as `execution_unknown`; revision CAS fences a
  late owner completion.
- In-process and durable replay validate the complete command digest. Terminal replay also validates
  schema, revision, owner tokens, lease, bounded identity, state, notes, and receipt. A successful
  rollback requires a normalized, non-whitespace, bounded `rollback_ref`. Thor independently
  validates the same receipt boundary before releasing its resource claim.
- Vidar scopes claim, terminal, and publication records by the same ActionRun identity and echoes it
  with action type, resource, and rollback contract. Thor ignores a stale or mismatched rollback
  without changing the current run or releasing its claim.

#### Parameter validation, idempotency, and safeguards

Correlation reuse is validated at execution. A retry with the same action identity remains
idempotent, but a different action under the same correlation becomes an auditable terminal
rejection rather than an ambiguous dispatch. Thor bounds verdict parameters before it creates or
persists an `ActionRun`; oversized, deeply nested, or non-schema fields are rejected before they
can become durable executor context, approval context, or audit material.

Thor records a visible terminal `ActionRun` rejection, rather than a dead letter, when a resource is
already held by an active or approval-parked run. It validates verdict risk vocabulary and quorum
fields before any execution transition; unknown risk words or malformed quorum values become
visible non-executing rejections with bounded behavior evidence. Heimdall refuses to publish an
Anomaly without the required correlation identity and records the missing-correlation no-op instead
of letting uncorrelated evidence reach incident or action consumers.

Executable non-shadow verdicts carry all seven safeguards on the wire: stop condition, tested
rollback, impact scope, dry-run, logical target lock, stable idempotency key, and two-phase audit.
Thor denies a Forseti-delivered `auto` or `hil` verdict with any missing safeguard before executor
I/O, regardless of idempotency-key shape or an attached kinetic proposal. Direct
`dispatch_verdict()` calls are an in-process test seam; a source-boundary test pins Thor's typed
port as the only production caller. Forseti emits those safeguards on executable rule and
arbitration verdicts; advisory verdicts keep typed stable idempotency keys without granting action
authority. Forseti's rule cache accepts only strictly newer, Mimir-authenticated rule revisions.

The `dry_run_evidence` safeguard field states where the dry-run safeguard comes from.
`upstream_receipt` cites a what-if or dry-run receipt carried by the triggering event.
`declared_obligation` is a deterministic obligation identity, not proof that a dry-run ran. Thor
counts each non-shadow dispatch that relies on an obligation as `dispatch:dry_run_obligation_only`.
Core executor paths that call `evaluate_pre_dispatch` compute their own dry-run receipt; Thor's
pre-flight simulator supplies the receipt for high-risk or obligation-only dispatch, as described in
[Pre-flight simulation and receipts](#pre-flight-simulation-and-receipts).

A failed first `object.action-run` publication is not a lifecycle handoff. Thor removes the
unpublished run, abandons an exact unpublished resource claim on the enforce `auto` path, and
releases the resource lock, so a redelivered verdict retries with the same idempotency key. A
durable row that no longer matches the failed attempt is left intact and counted.

#### Impact scope and batch semantics

The current runtime does not expose `ActionAttempt`, `attempt_id`, or a typed per-attempt rollup
field. Batch semantics remain planned. Exit condition: a multi-target ActionType produces
independent attempt identities, per-target rollback isolation, a typed rollup field, and Saga
per-attempt plus rollup audit entries. Planned failure isolation keeps a failing attempt scoped to
its own target, preserves sibling successes, records the mixed outcome on the rollup `ActionRun`,
and writes both per-attempt and rollup audit entries. Partition keys preserve per-resource, not
cross-resource, ordering.

#### Rollback quorum and recovery decisions

Thor re-derives the irreversible-action quorum from ActionType semantics before leaving
`verdicted` for any executable state. Human approvals bind to the exact `ActionRun` identity, Var
producer evidence, approval idempotency key, approver set, and quorum evidence; when durable Var
readback is configured, Thor requires the current stored approval before it advances. The readback
accepts Var's `pending`, `publishing`, and `published` outbox states, because Var persists the
decision before it claims publication and a consumer can receive the approval mid-publication.
Thor's cached `ActionRun` identity revalidates every lifecycle-stable field on each read, so an
approval or rollback never binds parameters the run no longer carries. Var also re-derives quorum
from ActionType semantics and treats unknown or catalog-missing actions as requiring the
irreversible minimum. Vidar admits rollback only for Thor-owned `ActionRun` messages with matching
identity and rollback evidence.

Forseti treats `auto` as an upper bound. Without governed reversible ActionType semantics, or when
the verdict requires quorum `>= 2`, the runtime caps the decision to human approval (`hil`). The
judgment table is injected and digest-stamped; Forseti records deterministic verdict keys from the
event identity and action instead of falling back to a bare correlation. Retired or revoked rules
also cap `auto` to `hil`. Arbitration decisions are accepted only from Odin, and per-domain
dispositions are honored before a resolved arbitration verdict is emitted. Resolved arbitration
verdicts carry the resulting autonomy ceiling and the action idempotency key Thor will enforce.

`execution_unknown` is a recovery decision, not a successful or failed action. Vidar closes it only
through the rollback contract or a visible `rollback_refused` state when the required durable
rollback preconditions are missing. Thor releases or fences the resource lock after failed or
refused rollback so the stuck run remains visible without holding the resource indefinitely.

Rollback readiness is validated per `(ActionType, rollback_contract)` pair. Before startup,
enforce composition derives every executable pair from the bound ActionType semantics catalog and
requires either a generic executor for that contract or an exact action-specific executor;
irreversible and no-executor contracts are exempt. A contract name alone does not prove that a
bound executor can recover a different ActionType. For example, the AKS acceptance `ops.scale-out` executor is bound
for non-shadow execution only when its matching `state_forward_only` rollback adapter is supplied.

#### Arbitration, narration, audit, and specialist replay

- Forseti persists pending arbitration context, cross-vertical candidate deadlines, completed
  candidate fences, and arbitration completion markers. After restart it can consume Odin's stored
  decision, close unresolved cases visibly, and avoid emitting a second completion for the same
  arbitration. Pending cross-vertical deadlines are scheduled by one bounded timer over ordered
  deadlines instead of one sleeping task per correlation.
- Bragi persists conversation, handoff, and turn outboxes with arrival-ordered turn reservations, so
  a slow responder or broker publish cannot reorder a session transcript after recovery.
- Bragi-owned handoff escalation and post-turn review publications use the same durable outbox
  rule as other owner-local publications: recovery republishes the same idempotency key and marks a
  row published only after broker publish returns.
- Saga's audit chain resumes from the durable head. It checkpoints mutation, publication, and
  completion before consumers start, so the local audit mirror does not fork a new chain after a
  restart. Both in-memory and provider-backed audit chains recompute entry hashes to detect field
  tampering and compare against a sealed head or expected length to detect truncation. Saga verifies
  incrementally from anchored checkpoints and serves correlation replay through an index rather than
  scanning the full chain.
- Odin stores the per-correlation arbitration decision fence. A redelivered arbitration request
  replays the original decision instead of asking Odin to rank the same case again.
- Forseti preserves per-domain arbitration lineage and freshness in each request. Stale domain
  signals are counted, excluded from the join, and never converted into a synthetic fresh
  arbitration input.
- Heimdall, Njord, and Freyr recover their observation, advisory, and forecast fences from the
  injected store before accepting replayed source events, so redelivery can complete unfinished
  publications without advancing duplicate windows or stale baselines.

#### Durable handoff and learning

- Saga claims each escalation in the runtime StateStore before external mutation. Typed handoff uses
  the additive `IdempotentIssueTrackerAdapter`, which binds one stable operation id to exact issue
  content. Legacy `IssueTrackerAdapter` implementations remain available for direct escalation.
- The shipped `StateStoreIssueTrackerAdapter` CAS-persists issue state and exact operation results
  and rehydrates its bounded live projection before consumers start. A live provider override
  provides equivalent provider-side durability; `InMemoryGithubIssueAdapter` remains test-only for
  typed runtime handoff.
- Saga checkpoints mutation, audit, publication, and completion. It records completion only after
  `object.issue` publication; a missing bus keeps prior checkpoints pending and raises a retryable
  failure. Closure stays outside the bounded occurrence-comment list and is validated before CAS.
- Saga handoff issue materialization recovers unpublished `object.issue` records on restart before
  it reports materialization complete.
  Legacy handoff fallbacks deduplicate by the problem fingerprint before creating or commenting on
  an issue.
- Norns claims the handoff idempotency key, CAS-applies a pending operation to a durable fingerprint
  count, and retains each candidate until publication or deterministic hold marks it delivered.
  Startup queries exact pending fields one bounded item at a time. A blocked head pauses recovery,
  while the next successful flush continues with durable candidates behind it. Capacity is
  validated and the candidate is appended before its fingerprint enters the proposed set, so a
  saturated recovery remains retryable.

> **Current limitations:** Concurrent Saga replicas can append duplicate audit and issue-publication
> events after the single operation-bound external mutation. Downstream publication idempotency and
> Norns deduplication bound the effect. The shipped issue adapter also scopes operation-id binding to
> one fingerprint; Saga's separate durable handoff claim mitigates the shipped typed caller.

#### Bounded shared state

`StateStore` exposes two removal primitives. `delete_states_beyond(prefix, retain_newest)` drops the
oldest rows past a projection bound in the same order returned by `read_states`. `delete_state(key)`
removes one exact non-authority row, such as an expired replay fence, after its owner records a
bounded retained summary. Neither primitive is used for audit entries or authority records.
Enforcement composition
requires explicit `thor_state_store`, `vidar_state_store`, `var_state_store`, and
`forseti_state_store` bindings. Production provides the durable Thor store in shadow and enforce
modes whenever Var recovery is durable, and it binds the optional governance and specialist stores
to the incident audit store: `forseti_state_store`, `bragi_state_store`, `odin_state_store`,
`proposal_rate_limit_state_store`, `heimdall_state_store`, `njord_state_store`, and
`freyr_state_store`. `ordered_poison_halt_state_store` remains opt-in: the Owner-only Operator clear
surface exists, and production enablement of durable halt storage is a recorded remaining decision.
Enforcement still requires every exact agent-owned binding before process-local approval or rollback state can be used. An inactive
Thor row retains its stable idempotency generation. The same generation remains suppressed, while a
different generation fails closed, including pre-campaign tombstones whose generation is unknown.
Active rows are validated before resource claim, lifecycle-rank suppression, or execution. Released
resource claims require the same correlation, idempotency key, and action fingerprint.
Long-lived agents page durable recovery state in bounded slices before they accept replayed work.
Per-key locks are reference-counted or reclaimed after terminal completion, so an evicted or
completed key cannot leave an unbounded process-local lock behind.
The in-process bus, testing bus, and local bus keep bounded retained envelopes and dead letters;
abandoned consumer groups expire rather than accumulating indefinitely. Maintenance ticks coalesce
when a prior tick is still running, so slow health work cannot create an unbounded backlog. Redrive
loads dead-letter batches through explicit caps and records any remaining backlog for the next
operator action instead of draining without a bound.

### Conversational action re-entry

Bragi uses a `proposal_sink` wired to `Huginn.ingest`, the sole writer of `object.event`, and never
publishes a mutation topic. The proposal carries the operator as `initiator_principal`, returns a
trackable correlation id, and renders typed pipeline progress without executing. Forseti and Thor
preserve the initiator, and Var enforces no-self-approval. Entry RBAC rejects action requests below
`Contributor`. Huginn accepts operator proposal fields only for
`event_type == "operator_request"` and treats `operator_initiated` as a strict Boolean, so an
external signal cannot spoof an operator action.
The initiator principal participates in idempotency material, and typed params carry only action
arguments plus digests or refs for conversational lineage, never raw question text or raw session
identifiers. Huginn bounds raw request shape and depth, rejects unsafe identity characters,
normalizes accepted source times to UTC with bounded skew, and records content-free rejection
counters for inputs it cannot trust. Raw operator requests keep strictly bounded fields and a
server-owned channel: `ingress` for authenticated service producers and `conversation` for Bragi's
in-process proposal entry point. Huginn never copies unowned authority fields such as
caller-supplied initiator, ActionType, or params from raw ingress, and Forseti's RBAC denies unknown
initiators before a verdict can form.

### Phase-2 capability mechanics

These mechanics extend the fixed roles without adding new role bindings or default execution
authority.

#### Pre-flight simulation and receipts

`ThorPreflightSimulator` supplies bounded read-only simulation before high-risk or obligation-only
executor I/O. A passing receipt records schema version, ActionRun identity, ActionType, target,
parameter digest, simulator identity/version, outcome, timestamps, reason, and receipt digest.
Thor uses the receipt digest as `dry_run_receipt`; unbound, failed, timeout, error, or mutating
simulation fails closed before executor I/O.

#### DR failover contract and rollback rehearsal

Vidar accepts or holds `dr_failover_contract` decisions on the exact ActionRun identity before Thor
continues `ops.failover-primary`. Held decisions and injected-clock timeouts deny the run. The
rollback rehearsal port is dry-run-only; unbound ports record visible no-op evidence, while bound
ports produce digest-bound rehearsal receipts and DR readiness facts. A rehearsal completes its
cadence only after the receipt is published on `object.rollback`; recovery republishes a persisted
unpublished receipt with its original identity.

#### Issue-close promotion evidence and governed Mimir maintenance

Mimir polls rule sources, runs regression evidence, and records deprecation candidates through
injected read-only ports. A reviewed promotion can emit at most one Saga issue-close promotion
evidence record for its fingerprint, promotion PR, and correlation. Pending publication replays
with the same key, and recurrence after the clean start requires a new reviewed promotion.

#### Norns quiet-window eligibility

Norns publishes inert quiet-window close eligibility on `object.rule-candidate`. It never mutates
issues. Saga remains the issue closer and waits for Mimir promotion evidence plus the clean
recurrence window before closing. Saga keeps issue-close eligibility in bounded durable state and
rehydrates it before any close scan. Each auto-close is a durable checkpoint advanced by revision
compare-and-swap: an `issue_auto_close_intent` audit, a recurrence re-check immediately before the
idempotent external close, the terminal `issue_auto_close` audit, `object.issue` publication, and
completion. A recurrence cancels the close with a terminal `issue_auto_close_cancelled` audit.
Recovery pages pending checkpoints, including ones whose issue is already closed.

#### Operator-request receipts and schema learning

Raw-ingress `operator_request` events carry a signed receipt binding the idempotency key,
correlation id, initiator, ActionType, canonical params digest, resource id, producer identity, and
validity window. Huginn rejects missing, expired, replayed, mismatched, unverifiable, or
unknown-producer receipts. Schema learning records bounded content-free fingerprints on the hot
path and publishes inert `schema_cluster.evidence` during maintenance.

Receipt schema `1.1.0` is the default and also binds `canonical_workflow_action_digest`. Its
workflow lineage digest is presence-aware, so an absent lineage and an empty lineage produce
different digests. Schema `1.0.0` is accepted only for requests without workflow lineage. Huginn
reserves the receipt replay fence as pending before it publishes, finalizes the fence after the
publish and deduplication checkpoint succeed, and releases only its own pending reservation when
publication fails. Fences expire after `expires_at` plus the allowed clock skew on the injected
clock and are removed with a bounded aggregate summary. Core derives trusted producer public keys
at startup from the Core and Operator signing seeds and signs only as `core-control-plane`.
Schema-cluster evidence is recorded only after the event-type authorization gates pass.

A replay fence finalizes the caller's own pending reservation regardless of the current time,
because expiry is already enforced when the receipt is verified and reserved. If finalization fails
after the side effect, such as a published Event or an opened Incident, the owner records an
applied-but-unfinalized outcome instead of rejecting the applied request. Operator Incident creation
uses the same receipt: the signed params bind the principal id, roles, target, arguments, and
source request id, and Core verifies the trusted `operator-service` key, expiry, exact binding, and
replay before it opens or reuses the Incident. Requests without a valid receipt are dead-lettered
with a distinct reason. The default payload validator also covers `object.issue`,
`object.audit-entry`, `object.rule`, and `object.policy`, and accepts every real producer shape.

#### Freyr sampling and Loki scheduling/adversarial generation

Freyr samples utilization through an injected read-only sampler. If unbound, the sampler reports a
visible no-op rather than a degraded runtime. A sampler call is bounded by a timeout that records
`capacity_sampling:timeout`. Freyr and Njord complete the duplicate fence of a stale sample, so a
redelivered stale sample is a duplicate rather than reprocessed work. Forecasts remain advisory unless the governed advisory-to-verdict path
emits shadow/HIL proposals through Forseti.
Njord owns a bounded durable cost-anomaly outbox instead of the base proposal queue. A rate-limited
or bus-less anomaly is persisted as pending with its accepted-sample fence left open; redelivery
neither re-analyzes nor republishes it, and maintenance re-drives pending rows oldest first within
the proposal budget before completing the fence. Compaction never deletes a pending row, and a full
outbox is reported as `cost_anomaly:outbox_full`. Runtime bootstrap binds Njord to the incident audit
store; a composition without a state store keeps a bounded process-local outbox that a restart
loses.

Loki validates chaos proposal evidence before reservation and publication. Incomplete proposals
stay held for review, target truncation is recorded explicitly, and only complete proposals publish
`object.chaos-experiment` for Heimdall observation.
Loki's deterministic recurring scheduler emits one complete always-HIL chaos proposal per due
window or a visible hold. A claimed window is either recovered after restart or held with a bounded
reason, never silently skipped. Without a durable outbox and a bus, a proposal is
`publication_unavailable` and releases its reservation. Loki never falls back to the base
process-local proposal queue, so a rate-limited proposal stays in its durable outbox or is reported
unavailable. Its adversarial scenario generator is an injected off-path port with no default
binding; accepted candidates are inert and regression-gated against the frozen corpus, and a
candidate is retained as `accepted_inert` only after its inert audit payload publishes.
Heimdall's recovery-effect observation key includes the published resource id, so observations for
different resources in one correlation never collapse into one key.

#### Poison-halt clear surface and publication replay evidence

Ordered poison halts clear only through the Owner-only Operator route that durably accepts a request
on the logical `fdai.operator.ordered-poison-halt.clear.v1` topic multiplexed over the shared
pantheon-object transport. Core validates topic, group, agent, halt revision/digest, retained DLQ
parked-record key, offset, and digest before an audited compare-and-swap clear resumes the
consumer. Durable halt storage remains opt-in.

The Operator signs the exact canonical clear request, including the principal, the halt, and the
parked-record evidence digests, with an operator-request receipt. The route returns `503` when no
receipt issuer is configured. Acceptance claims the stored proposal with a lease and owner token
before it publishes, marks it published by compare-and-swap on that claim, and releases it only
after a transport failure; a concurrent live claim reports the request as accepted and pending.
Core verifies the trusted `operator-service` producer, expiry, replay fence, Owner role, halt-marker
key, offset, group, and topic binding, multi-handler group grammar, and request TTL. It reserves
the receipt replay fence, performs the audited halt compare-and-swap, and then finalizes the fence;
a failed or mismatched clear releases the reservation so the same signed request can be retried,
and a finalize failure after the clear reports `applied_but_unfinalized` with the halt cleared. It
bounds DLQ evidence scans by timeout and record count and resumes only the cleared ordinal consumer
group. Rejected clears are audited, queryable, and counted. The runtime clear binding resumes the
halted consumer whenever the durable halt is no longer held, including `applied_but_unfinalized`,
counts that outcome separately, and records a failed resume as a visible rejection and health
counter instead of stopping the clear-request consumer.

Provider-harness restart replay tests cover Bragi, Var final approval, Saga audit outbox, Muninn,
Mimir, Heimdall, and Odin publication replay. The real provider matrix for durable publication
replay and Odin redelivery passed twice against loopback Redpanda v26.2.2 and PostgreSQL (30 tests
each run). Real broker evidence for a deployed environment remains a deployment-owned validation
step.

#### Forseti what-if and cost annotations

Forseti retrospective what-if replay is judge-only and inert. It compares retained judgment inputs
through a versioned contract and publishes disagreement evidence without changing authority. What-if
keys include the correlation, so replays of the same rule for different events stay distinct.
Executable and advisory Verdicts and ArbitrationRequests carry bounded `cost_annotation` evidence
or an explicit unavailable state; Odin preserves it and Thor stores it as non-identity metadata.

Original outcomes use their recorded ActionType and judgment-table digest, never a substitute
from the current table. A no-rule abstention therefore remains an empty original ActionType even
after a matching rule appears. Missing source digests remain unknown. This source-fidelity fix
alone does not certify complete historical Rule, policy or evidence replay. The v1 retention
implementation below stores selected comparison inputs and pins delivery of each retained request.

The bounded v1 retention design uses Forseti's existing StateStore and a 512-record revision-CAS
window of content-free event kind, recorded decision, table digest and tier. It retains only
selected comparison inputs, not complete historical execution context. Design critique identified
replica lost updates, malformed journal data and a new primary-path dependency: bounded CAS,
closed-field validation and explicit comparison holds address them. Quality-storage failures do
not replace the original judgment or silently fall back to memory. The separate delivery window
below supplies no execution, activation or effect-verification authority.

`forseti_quality_retention.py` implements that window using closed records and content hashes,
eight CAS attempts inside a two-second deadline. Same-key input substitution is rejected; only
validated committed records replace the memory window at startup and before comparison. The
primary judgment remains unchanged after auxiliary storage failure. Standard bootstrap supplies
the existing `incident_audit_store` as `forseti_state_store`; absent storage preserves explicitly
unbound local behavior rather than claiming durability. Focused checks: 176 passed, including
restart, replica race, bounded retention, six corruptions and primary-path compatibility.

The reviewed delivery design pins the first comparison result to correlation, alternate-table
digest and normalized sample bound. Critique identified restart duplication, changed-input retries,
live-claim races, abandoned pending work and request-slot substitution. The implementation uses
`forseti_what_if_publication.py` with closed/content-hashed records, revision CAS and the shared
claim-fenced outbox helper. Limits are 512 requests/512 KiB, eight CAS attempts with two-second
storage deadlines, a four-second claim lease and an eight-second publication ceiling. Recovery
handles at most 16 eligible records within 15 seconds at startup and on maintenance. It does not
run the comparison again and does not require the original input window. Active leases defer;
malformed storage holds, and only completed records may leave the bounded window. A new comparison
over newer inputs requires a new correlation. Broker acceptance before checkpoint can replay the
same bytes and idempotency key, not a different result. Inactive storage preserves explicitly
process-local behavior; this is not full historical Rule/policy/evidence or live effect acceptance.

#### Bragi intent-training loop

Bragi records shadow-only intent-training evidence from bounded, consent-filtered, digest-only
verified routing outcomes. Candidate evaluation is off-path, deterministic, regression-gated, and
audited. It never changes routing authority; reviewed activation remains a separate binding. Norns
records this evidence, and any other non-review kind on `object.post-turn-review`, as an observable
non-learning outcome; only `kind: post_turn_review` enters learner review.

Candidate calibration entries use targeted corrections only. Holdout input digests must be
disjoint from training input digests and never enter candidate lineage or support counts. The
evaluator must return exactly one result per frozen case without replacing its baseline or
expected owner. These integrity checks do not supply an evaluator, source corpus, or activation
authority; those bindings remain separate.

Run and publication identity bind the contract version, corpus digest, candidate digest and all
stage results. The corpus digest includes the consent reference. Changed input, correction,
consent, evaluation or review creates a new run; exact replay preserves its payload and key.
Each stage key and audit binds that run, so a reviewed revision cannot reuse a previous held
stage. Existing rows remain unchanged until the established retention policy removes them.
At-least-once transport may repeat identical payloads; this is not exactly-once publication.

The evaluator receives deep copies of the baseline and candidate revisions. Canonical JSON
digests must remain unchanged after evaluation, including nested values and their JSON types;
otherwise the run is rejected before any stage is retained or published. References retained by
the evaluator cannot change the returned original candidate after evaluation.

#### Multi-target batches

A multi-target Verdict with an explicit bounded target list creates one rollup `ActionRun` and one
independent per-target `ActionRun`. Attempts have stable identities, resource locks, idempotency
keys, safeguards, pre-flight/audit/executor/effect paths, and target-scoped Vidar rollback. The
rollup records counts, failed and rolled-back target digests, terminal rules, and the durable
bounded target list so approval after restart binds the same set. The rollup counts rejected and
`deny_dropped` targets separately; a terminal batch with any rejected or deny-dropped attempt
becomes `rollback_failed` with outcome `batch_refused_attempt`. Single-target runs keep unchanged
identity and payloads.

Explicit empty declarations and single-target declarations with a missing or different
`resource_id` yield `batch_target_set_unknown` before executor I/O. Exact matching single-target
declarations retain the legacy identity and path. Both `targets` and `target_set` are covered;
the owning batch tests also exercise target-scoped rollback, rollup audit, no repeated execution
after recovery, and approval against the durable target set.

#### Muninn compaction

Muninn compacts its publication outbox every 64 published rows and on maintenance, bounded within
64 rows of the 5,000-row retention window. The in-memory StateStore test double snapshots only
touched rows for audited-write rollback.

### Assembly and lifecycle

- `PantheonRuntime.build(provider, raw_event_topic)` instantiates the enabled agents, binds one
  `EventBusBridge`, and registers each declared subscription under an agent-specific consumer group.
- Raw ingress uses a distinct pantheon consumer group and enters through Huginn. It runs beside the
  primary control loop without stealing records or becoming its dependency.
- `run()` isolates consumer failures, restarts bounded transient failures, and keeps healthy sibling
  consumers running. Shutdown remains bounded.
- Startup binds the recovery-effect observer intake, restores ContextIndex recovery before replay,
  and fails closed if ContextIndex sealing cannot use durable Saga audit. A clean runtime stop
  reports `stopped`, while unobserved degradation windows report `not_observed`.
- The runtime is enabled and shadow by default. `FDAI_START_PANTHEON=0` disables it, and missing
  consumer composition causes an explicit skip rather than an in-memory substitute.
- Thor remains `enforce=False` unless a separately reviewed promotion enables enforcement. Enforce
  composition requires a durable Saga audit binding and durable in-flight ActionRun storage.
- During cross-vertical arbitration, constitutional hard constraints remove ineligible options
  before Odin ranks the remaining soft objectives.

### Learned and predicted output boundary

In the default observation-first profile, learned patterns and predictions remain advisory
evidence. The `governed-execution` add-on of the
[runtime deployment profile](../deployment/runtime-deployment-profiles.md#design-at-a-glance)
is the only selection. Core composition reads it once through
`RuntimeProductSelection.governed_execution`: the control-loop builder passes the value to the
control loop, and Pantheon composition passes the control loop's value to Forseti. Environment
names, fork markers, package presence, `FDAI_PANTHEON_ENFORCE`, and executor bindings never
select it. Selection grants no authority by itself: the unchanged risk gate, Var approval, Thor
lifecycle, safeguards, and promotion state still decide every outcome.

| Input | Default profile | `governed-execution` add-on selected |
|-------|-----------------|------------------------------------|
| Heimdall `object.forecast` | Forseti publishes an ActionType-free Verdict with reason `governed_execution_unselected`, `advisory_source: forecast`, and a `shadow_only` ceiling. It derives no rule match, arbitration, or ActionType from forecast fields. | The existing rule-match, arbitration, risk, and approval gates run with one deliberate restriction: when Forseti derives an action Verdict from a forecast that doesn't declare exactly `mode: enforce`, it caps that Verdict at `shadow_only` after every other ceiling and records `source_mode` on it. ActionType-free and arbitration Verdicts for a forecast carry no `source_mode`. |
| Freyr `object.capacity-forecast` in arbitration | Odin still weighs the objectives, but Forseti builds no DecisionCase options, planning record, or kinetic proposal. The settled Verdict names no ActionType and records the arbitration outcome as evidence. Every outcome still marks the correlation unresolved, as the governed path does without a DecisionCase, so a later observed signal on it is held from automatic execution: Thor's durable correlation claim refuses the gated Verdict in process and after a restart or gate eviction, and Thor drops it only when it runs without a durable store. | The existing DecisionCase, arbitration, kinetic-proposal, and human-review path runs. |
| T1 reuse of a learned pattern | The control loop writes `control_loop.t1_reuse_advisory` and stops before it builds an Action, so no execution authorization, risk gate, approval request, simulation, or dispatch runs. | The existing verification, risk gate, approval, and dispatch path runs. |

Thor ignores an ActionType-free Verdict with this reason in every profile, so no ActionRun,
approval, rollback, or executor call follows. For an advisory arbitration Verdict, Thor also
writes a terminal non-action correlation claim to its ActionRun store. Recovery never loads the
claim, but the existing correlation check refuses every later Verdict on that correlation, as it
refuses reuse of the ActionRun that the governed path records. The predicate reads no selection; Forseti emits the
reason only without the add-on. Deterministic judgment of observed signals is unchanged in both
profiles. The forecast `mode` cap is the one restriction the boundary adds to the selected
profile; it keeps an undeclared or shadow forecast shadow-first instead of trusting a missing
mode.

### Configurable and observable seams

| Seam | Contract |
|------|----------|
| `consumer_group_prefix` | Isolates consumer groups by environment. |
| `disabled_agents` | Removes optional agents from binding and subscription; Saga and Vidar cannot be disabled. |
| `governed_execution_selected` | Carries `RuntimeProductSelection.governed_execution` from the composed control loop to Forseti. The default keeps learned and predicted input advisory. |
| `saga` | Supplies append-only durable audit for enforce operation. |
| `thor_state_store` | Rehydrates non-terminal ActionRuns, preserves resource locks after restart, and holds advisory arbitration correlations with terminal non-action claims. |
| `vidar_state_store` | Persists rollback claims, owner leases, fencing revisions, and terminal receipts. |
| `var_state_store` | Persists approval decisions, final payloads, and publication checkpoints. |
| `forseti_state_store` | Persists judgment ceilings, arbitration context, cross-vertical candidate deadlines, and completion markers. Required for enforce composition. |
| `bragi_state_store` | Persists conversation, handoff, and turn outboxes so session recovery preserves arrival order and republishes pending conversational records. |
| `odin_state_store` | Persists arbitration decision fences and replays the original decision for a redelivered request. |
| `proposal_rate_limit_state_store` | Persists proposal budget windows and atomic reservations across replicas. |
| `ordered_poison_halt_state_store` | Optionally persists ordered-consumer poison halts. Production leaves it unbound until an operator clear surface exists. |
| `heimdall_state_store` | Persists observation windows, alert budgets, relay outboxes, and effect-observation replay fences. |
| `njord_state_store` | Persists cost sample fences, stale-sample guards, and advisory baselines. |
| `freyr_state_store` | Persists capacity sample fences, smoothing state, forecast outboxes, and cost evidence used by capacity graduation. |
| `muninn_state_store` | Backs Muninn projections, Saga issue state, and Norns handoff-learning recovery. |
| `payload_validator` | Rejects malformed publications at the provider boundary. |
| Consumer restart bounds | Apply exponential backoff and a finite restart cap without cancelling siblings. |
| `health()` | Reports bridge metrics, agent and consumer state, unavailable agents, continuity, and effective enforcement. |
| Shadow observer | Measures would-be decisions without consuming records from authoritative subscribers. |
| `ShadowDivergenceLedger` | Joins shadow and authoritative decisions by correlation id for promotion evidence. |
| `heimdall_action_observation_hook` | Restores exact terminal ActionRun artifacts and records only independently verified effect observations. |
| Heartbeat | Emits the bounded health snapshot at the configured cadence. |

### Event-bus invariants

- Topic ownership and partition keys come from the shared topic registry. Mutation topics require a
  non-empty resource key, and an invalid key fails closed before publication.
- Every owned-topic publication must carry non-empty `correlation_id` and `idempotency_key` at the
  publish boundary. Mutation topics also require `resource_id`. The in-memory bus and production
  bridge fail closed for unsafe mutation gaps and record shared-envelope gaps for other owned
  topics.
- Published envelopes carry producer, schema, correlation, and idempotency metadata. Consumer-side
  ownership checks dead-letter an impostor publisher before handler delivery.
- Distinct handlers of one agent on one topic fan out through distinct deterministic consumer
  groups; a single handler preserves its existing group id. Ordered poison halts all sibling
  consumers for the topic. Invalid owned records are dead-lettered once per broker record with the
  failing consumer identity.
- Runtime composition may opt into per-agent consumer mode, in which one physical consumer per agent
  group reads the broker stream and routes logical `object.*` topics locally. The default keeps one
  consumer per `(topic, agent)` pair, and both modes apply the same owner, envelope, poison, and
  retry checks before handler delivery.
- Each consumer closes its subscription inside its own task, so the broker adapter releases the
  consumer group during shutdown rather than during interpreter finalization.
- Handler retries and per-topic timeouts are bounded. Handlers can mark short cooperative
  cancellation-safe critical sections, so a wedged handler still times out while a durable commit
  window can finish.
- Observer callbacks and dead-letter writes are bounded. Ordered mutation streams halt when a dead
  letter cannot be written, so a later effect cannot overtake a failed earlier effect.
- DLQ redrive is an explicit operator action. DLQ write failure is counted and isolated from healthy
  consumers, except for ordered consumers where the halt preserves stream order.
- DLQ redrive is batch-bounded and preserves owner, schema, envelope, and partition validation on
  every record. A redrive batch that reaches its cap leaves the rest parked with observable backlog
  evidence instead of looping until empty.
- Proposal budgets reserve capacity, publish the proposal, and then commit the reservation. The
  durable limiter uses atomic CAS reservations across replicas and releases the reservation on
  failure or cancellation.
- `InMemoryBus` follows the same envelope, partition, timeout, and failure-isolation contract as the
  production bridge where local tests need parity. Options cover payload validation, bounded
  handler retries, duplicate-delivery simulation, and ordered poison halt for mutation topics.
- Remaining local-bus gaps are intentional: delivery stays sequential and in-process, with no
  concurrency across topics and no broker-level partition rebalancing.
- Local and test bus retention is finite. Old accepted envelopes, dead letters, and abandoned
  consumer-group state expire under explicit bounds; this keeps parity tests deterministic without
  pretending the local bus is a production broker.
- `LocalEventBus` keeps committed offsets across subscription restarts. Only explicit
  `reset_offsets()` replays committed records, so restart recovery and replay tests remain
  distinguishable.
- Agent publication uses the `PantheonBus` protocol, so runtime composition can replace delivery
  adapters without changing role or authority contracts.

### Rate-limit, health, and bounded backlogs

Runtime rate-limit enforcement uses a sliding window, not a fixed bucket, so boundary bursts do not
double the effective rate. Excess proposals enter a bounded queue; overflow is dropped with a
`rate_limit_exceeded` audit entry for Saga and Norns to learn why the agent burst. Loki chaos
proposals, Norns rule candidates, and Njord cost anomalies bypass that process-local queue: each
agent keeps them as durable pending proposals, so a rate-limited proposal of those kinds is retried
from durable state rather than lost on restart.

Health and KPI snapshots distinguish measured values from unavailable evidence. Missing,
stale, incomplete, or degraded samples render `value: null` with an evidence state and degradation
facts; promotion gates treat that as failure, not as zero or success. Coverage claims are
measured-only: workflow 7 reports degradation facts for unavailable or stale measurements rather
than extrapolating from synthetic traces. Freyr capacity freshness follows the same rule: a gap in
fresh utilization evidence blocks automatic graduation and records the freshness gap instead of
reusing an old sample. Saga audit digests use strict canonical JSON over finite JSON-native values;
non-JSON values, NaN, Infinity, or process-specific renderings are held rather than hashed.

## Governance and rollback

The authoritative cross-wave rules are maintained in the repository instructions:

- Documentation and bilingual updates: [Coding Conventions](../../../.github/instructions/coding-conventions.instructions.md) and [Language Policy](../../../.github/instructions/language.instructions.md).
- Fixed agent roles and permissions: [Agent Pantheon Instructions](../../../.github/instructions/agent-pantheon.instructions.md).
- Fork customization: [Customer-Agnostic Scope](../../../.github/instructions/generic-scope.instructions.md).

Each bounded wave remains independently reversible. A newly composed stage starts in shadow, and a
rollback restores the prior binding without granting authority or rewriting historical evidence.

## Related docs

| To learn about | Read |
|----------------|------|
| Fixed roles, topics, actions, and degradation | [Agent Pantheon](agent-pantheon.md) |
| Cross-agent workflow definitions | [Agent Workflows](agent-workflows.md) |
| Per-workflow rollout order and evidence | [Agent Workflow Shadow Rollout](agent-workflow-rollout.md) |
| Runtime source ownership | [Project Structure](../architecture/project-structure.md) |
| KPI measurement and promotion evidence | [Goals and Metrics](../architecture/goals-and-metrics.md) |
| Supported downstream bindings | [Downstream Fork Guide](../fork-and-sequencing/downstream-fork-guide.md) |
