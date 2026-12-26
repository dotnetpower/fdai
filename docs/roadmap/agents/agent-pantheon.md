---
title: Agent Pantheon
---
# Agent Pantheon
FDAI's fixed organization of 15 named agents owns the cloud-operations runtime. Agents observe, judge, plan, approve, execute, verify, recover, audit, and learn through owner-checked events whose envelopes and authority-bearing payloads are schema-validated. The operating ontology supports them with typed meaning and bounded context; it is not the runtime actor, decision authority, or executor. The pantheon is defined once upstream - forks configure it but never add or rename agents.

> **Scope:** the pantheon is customer-agnostic. Every agent name, object type, and action referenced below is generic. Per-customer bindings live in a fork ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **Implementation focus:** Azure is the only implemented target; the agents exchange events through PostgreSQL, as [How the agents run](#how-the-agents-run) describes ([FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)).

Consumers of this document:

- The event-driven core reads the agent and topic ownership tables in §4 and §6 to wire schema-validated pub/sub.
- The Operator Console ([operator-console.md](../interfaces/operator-console.md)) reads §6.3 and §6.5 to route natural-language questions to the correct primary agent with per-user context.
- The rule-catalog and executor ([action-ontology.md](../decisioning/action-ontology.md), [execution-model.md](../decisioning/execution-model.md)) read §7 to bind each ActionType to its initiator, judge, approver, executor, and auditor.
- Forks read §10 to see which seams are open (topic subscriptions, config
  overrides) and which are locked (no new agents, no rename).

## How the agents run

The 15 agents run inside the Core service. They start with the service and work on events, without a
request from a person or a schedule outside the service.

- **Store first.** An agent publishes by adding a row to `agent_event` in the FDAI database, in the same
  transaction as its own state. One `agent_event_delivery` row exists for each agent that subscribes.
- **Deliver in the process.** Core wakes the subscribers itself. The agents don't use a message broker such as
  Event Hubs. Only signals from outside, such as Event Grid events and Azure Monitor alerts, use external
  services, and they enter through Huginn.
- **Finish after the work.** A delivery is done only when the handler commits. After a crash, another replica
  continues. A failing delivery is retried with growing delays for about half an hour and then set aside, and an
  operator can send it again. After 8 failed attempts, Heimdall reports the agent as degraded.
- **Keep the order.** Events of one resource reach one agent in order. Other resources don't wait.
- **One writer.** Core refuses to store an event when the agent doesn't own the topic.
- **Shadow first.** Every action type starts in shadow, where nothing changes in Azure. An approved shadow run
  ends as `recorded`. An owner turns on real changes for one action type. Core accepts that only after the action
  type has the shadow days, samples, and accuracy that its catalog entry asks for.

The registry is `SPECS` in [`fdai-agents`](../../../crates/core/fdai-agents/src/spec.rs), the runtime is
[`agent_runtime`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs), and its tests run the agents
against a real PostgreSQL. [Agent workflows](agent-workflows.md#implementation-status) lists what works end to end.

> **Reading the rest of this document.** The roles, ownership, safety rules, and topic tables below apply to the
> Rust runtime. Many mechanics below, such as `EventBus` adapters, mixins, `StateStore` journals, and `.py` files,
> were written for the Python runtime that FDAI removed. Where they differ from this section, this section is right.

Heimdall sensing recovery persists subject records and an ordered active-membership manifest instead of copying every unchanged subject into each global snapshot.
Repeated exactly equal records reuse acknowledged durable state after checking for another writer; legacy snapshot recovery remains available.
This storage optimization changes no AgentSpec, topic ownership, authority, approval, event identity, detection threshold, or required audit behavior.

The manifest binds each active subject's canonical digest. New checkpoints persist immutable content-addressed subject/node versions and a separate bounded bucket manifest before atomically replacing the root pointer.
An interrupted write restores the previous acknowledged checkpoint, never a mixture of current mutable locations.
Every referenced version passes hash, membership, rank, identity and byte-bound checks; missing or changed versions require repair.
Legacy checkpoints keep strict verification. An explicit offline planner accepts only complete known leaf/branch graphs with interruption write-order evidence, validates every subject reference, and produces immutable index records without altering input.
Applying a plan requires a stopped writer, preserved originals, exact-source fencing and two-phase audit; ordinary rehydration never repairs or ignores corruption automatically.
Independent immutable node/subject reads allow at most eight in-flight storage calls; every integrity check completes before event consumption.
Pending resource/pass identities use JSON-safe pairs rather than PostgreSQL-incompatible NUL characters. This is not a multi-key transaction or an automatic orphan-record deletion policy. Retained immutable versions and manifests can increase allocated storage even when serialized root/bucket write bytes fall; cleanup remains separately qualified.

Active references use 64 fixed hash buckets with durable insertion ranks. Oversized leaves use radix-16 subpages (`bucket_node_format=radix16-v1`); leaf, branch and large-value fragment writes stay below 5,000 JSON bytes while unpaged v2 buckets remain readable. Stop older writers before paged-node cutover; code rollback alone is insufficient. Updating or evicting a subject changes its bucket path rather than shifting every subsequent page.
The root contains a bucket commitment and next ordinal, not every subject digest. Recovery checks the subject,
bucket and root commitments before restoring the original active order. Flat manifests remain readable.
Acknowledged entries reuse unchanged metadata; mutable changes are isolated until root commit rather than deeply copying the entire cache on every checkpoint. Comparing the in-memory active reference set is still O(N); a compact root does not make the complete persistence path constant-cost.

Saga's PostgreSQL recovery checkpoint uses a compact versioned head rather than rewriting the last 512 audit envelopes on every append.
The existing atomic checkpoint/audit CAS remains the commit boundary. A bounded optional `StateStoreAuditChainWindowReader` restores the verified
recent window from the immutable canonical audit rows; an up-to-date in-memory mirror avoids
reading that window on every append. Older stores retain the existing journal format.

The compact head is not sufficient historical evidence by itself. Missing, truncated, divergent or corrupted canonical rows hold recovery; no cached-head fallback or audit sampling is added.
All writers need the compact-head reader before cutover. The critique boundary is write
amplification, not relaxed chain verification: restart, independent replicas, paired CAS and
payload/hash integrity retain their existing observable behavior.

Compact encoding keeps the existing 512 KiB budget for the complete recent metadata window.
Canonical Saga headers are generated beside the immutable audit JSON, so recovery reads bounded
headers rather than arbitrary historical payloads. Storage readiness is negotiated: schemas
without that header projection retain the v2 writer, and a v3 head requires the projection.
Header/hash recovery is distinct from the existing full physical audit-chain verification.
The critique includes large payloads and oversized metadata, not only small-event throughput.
The additive projection migration has explicit lock/statement deadlines; a large installation that cannot fit those deadlines needs a reviewed migration window rather than relaxed controls.

## 1. Design principles

The pantheon is a thin re-framing of the existing FDAI control loop into named organizational roles. It does not change the safety envelope in [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md); it makes the roles legible and auditable.

- **Deterministic-first, LLM-capable.** Every agent can call an LLM through its own bindings, but the hot path routes almost everything at T0 (rule/table lookup) or T1 (similarity).
  LLM calls are a capability, not a default, and remain reserved for narrow, declared uses (§8).
- **Agent-driven, ontology-constrained.** Agents own every state transition. The ontology validates target identity, relationships, evidence freshness, allowed actions, and expected effects; graph results never judge, approve, execute, or raise authority.
- **Closed-loop operation.** Every accepted signal follows accountable ownership through observe, understand, decide, plan, authorize, execute, verify, recover, and learn. Broker acceptance or an API success is not an operational outcome; independent observation closes the loop.
  Operational attribution grants no execution authority: audit and activity records preserve the mechanical `actor`, name the accountable Pantheon role in `owner_agent`, and use `producer_principal` only for an authenticated event-bus publisher. A projection can expose those identities but cannot infer ownership, authorship, or authority from a service name, and attribution changes do not alter ActionRun identity or idempotency.
- **Autonomy before escalation.** Missing evidence triggers bounded reacquisition, alternate-source checks, deterministic reevaluation, smaller safe plans, no-op, or rollback before human review.
  The observation-first default runs sensing, inventory, telemetry, replay, learning, prediction, and advisory audit while Var, Thor, Vidar, and Saga retain their fixed roles without approval, rollback, or privileged executor bindings. Var requests a person only after the governed-execution add-on and its authority are independently available.
- **Two-port model.** Every agent exposes typed pub/sub for authority-bearing machine traffic and a read-only conversational presentation port for operators and bounded peer deliberation (§6).
- **Single-writer, multi-reader topics.** Each object type has exactly one publishing owner agent; anyone may subscribe (§6.1).
- **Cost optimization ingress preserves single ownership.** An optional package can send an
  authority-free candidate through Huginn-owned Event ingress, but it cannot name an agent
  principal. Njord validates activation and lineage, persists retry state, and remains the sole
  `object.cost-anomaly` publisher before Forseti and optional Odin processing.
- **Judge is not the executor.** Forseti judges and Var carries authorized non-expired approval. Thor rechecks the authority ceiling, Saga receipt, stable idempotency reservation, and owner-fenced distributed resource claim before execution; restart ambiguity stays `execution_unknown`.
  When a deployment selects the single-operator production approval profile, Forseti, Var, and
  Thor carry the same digest-verified profile revision that Core selected from Mimir's active
  approval policy-administration pointer, or from the bootstrap environment fallback before any
  approval revision is active. Var records both the original quorum and the effective quorum of
  one, while Thor remains only the executor and cannot be the approver. In-flight ActionRuns and
  approval tickets keep their pinned revision even after Mimir activates a newer one. This adds no
  agent, topic, or role authority.
  Policy revision activation uses the same fixed roles: Mimir publishes typed
  `object.policy-activation-request` events for relaxing multi-operator revisions, Var records the
  quorum approval, and Mimir moves the activation pointer only after that typed approval event.
  Mimir also writes an append-only activation-history row for the activated revision and digest;
  Var and HIL replay require that row before a stored approval-profile revision can reduce quorum.
  Core composes Mimir's policy-administration port only when the selected product profile includes
  `policy-administration`; otherwise Mimir does not subscribe to Operator policy-revision requests.
- **Pantheon fixed upstream.** The 15-agent set, org chart, and role assignments are locked. Forks customize configured seams (§10), never add, remove, or rename agents.
- **Repository layout preserves the boundary.** Named agents live in [`services/core-control-plane/src/fdai/agents/`](https://github.com/dotnetpower/fdai/tree/92f450e5a9aa276093335c798f5a5079013e84ec/services/core-control-plane/src/fdai/agents); shared runtime machinery stays in private `_framework`. External callers import only `fdai.agents`, as the layout test enforces. Runtime composition uses explicitly exported callback types from the owning agent module; exporting a type grants no topic, observation, approval, or execution authority. Heimdall's action-observation relay and Thor's durable `ActionRun` codec, verdict validation, audit-gated execution phase, replay/publication lifecycle, effect closure, and read-only conversation projection use focused private helpers. Thor remains their only privileged caller and the sole `ActionRun` publisher; the helpers own no `AgentSpec`, topic, judgment, approval, audit, recovery, or execution authority. Durable replay rejects prospective lineage without its exact kinetic proposal.
Composition and scenario replay import `ActionSemanticsCatalog` from `fdai.agents` to bind
catalog-backed reversibility. The export grants no authority and preserves the conservative
approval quorum when no catalog is bound. Frozen replay inputs and digest pins remain immutable. Bragi's post-turn review publisher still owns only the typed `object.post-turn-review` envelope; Norns remains the learner that evaluates and routes inert drafts.
## 2. Organization chart

Thor (operations) and Forseti (judgment) report to Odin. Four governance staff have independent dotted reporting lines to Odin.
Domain specialists and sensing agents sit under Forseti, so evidence feeds judgment rather than execution.

![2. Organization chart. The main stages are Odin / (Master Planner), Thor / (Responder), Forseti / (Judge), Mimir / (Rule Steward), Muninn / (Memory), Saga / (Auditor), Norns / (Learner), Vidar / (Recovery), Bragi / (Narrator), Var / (Approver), Huginn / (Event Collector), Heimdall / (Observer).](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-01.en.svg)

## 3. Runtime relationship diagram

The org chart shows reporting lines; this diagram shows data flow. Sensing and specialists feed Forseti; action Verdicts feed Thor for Var, Vidar, or execution handling only when governed execution is explicitly selected. The observation-first default keeps those Verdicts advisory and grants no mutation authority. Thor ignores document-ingestion, exact-diff document-intent, assignment-review, and observation-only architecture-review Verdicts; Odin excludes them from action portfolios, and Saga retains their audit evidence. Actionless shadow Human-review Verdicts for a rule mismatch or unavailable anomaly action remain on the Verdict stream for Odin and Saga, but Thor ignores them so they create no `ActionRun` or resource claim.
Var and Saga preserve stable document HIL idempotency, and Saga persists gated and terminal audit.
Cloud-reference packages require independent Var authorization even with a valid signature.
The explicit requester-policy lane lets Var verify exact previously reviewed human authority from
the separately configured read-only document source; Saga records that distinct basis and Muninn
still owns indexing. No agent, topic owner, self-approval exception or Thor action is added.
See [Cloud resource knowledge](../interfaces/cloud-resource-knowledge-lifecycle.md).
Workflow requests preserve bounded `workflow_action` lineage, including a positive attempt number, through Huginn, Forseti, and Thor. Thor preserves an action identifier only when the Verdict supplies one, never invents it from correlation, and uses an authority-free `_framework` helper for bounded ActionRun lineage validation.
A delivery-owned producer stores an optional argument-bound kinetic proposal for one complete operational plan. Forseti resolves it through an injected source and preserves the same Verdict-to-ActionRun path after strict validation. Lineage and proposals provide attribution and evidence only, never change quorum, mode, judgment, approval, or execution authority. Norns proposes to Mimir; Odin arbitrates conflicts before judgment.
Var approval, Vidar recovery, Saga handoff, Norns learning, and Bragi handoff and post-turn review publications also preserve durable idempotency and restart state through the [Agent Pantheon implementation plan](agent-pantheon-implementation.md#durable-authority-and-replay).

Thor's private dispatch helper records first dispatch-entry metadata through its existing durable
store, after any bound resource lock and claim validation, before executor I/O. It does not save
the same ActionRun state twice or replace Saga's audit. Shadow runs write no observation; recording
failure, changed identity or lost authority blocks executor I/O. The immutable observation is not
effect verification or complete action history. AgentSpec, topics and lifecycle ownership stay
unchanged; see [prediction source boundaries](../rules-and-detection/prediction-learning-and-case-history.md#forecast-evidence-admission).
An observation or admission failure before executor I/O publishes a denied ActionRun, not an
executed failure that Vidar would compensate. Actual executor failures retain their existing
recovery path; cancellation and ambiguous dispatch retain their existing handling.
The shared ActionRun cache compares stable values by exact type, including nested boolean,
integer, float and signed-zero distinctions. Changed identity-bearing live or returned cached
values rebuild the projection without changing canonical identity bytes or adding warm-path
hashes/deep copies.

Registered `AnomalyActionSource` bindings resolve exact Heimdall signals into current, inert
action candidates for Forseti. Incoming action arguments and human-initiator claims are replaced,
not trusted. Missing, expired, conflicting, or failed lookups yield empty-action shadow decisions
with no rule fallback. The decision retains the evidence reference and requires human approval;
registration grants no package activation, risk exemption, promotion, or execution authority.
Before publishing a registered action decision, Forseti invokes its source's optional
`AnomalyActionPreparer` to retain the original Action. Missing or failed preparation lowers the
decision to shadow; successful preparation supplies the original Action ID and can only lower
mode or increase quorum. A read-only durable approval reader checks Var's exact ActionRun-bound
record and current independent human eligibility without calling Var or creating a decision.

Var's pending ticket data lives beside its durable decision records in private `var_decisions`.
The public `PendingHilTicket` and `PendingShadowReview` imports remain available from Var with
unchanged fields, defaults, and mutability; no approval policy or publishing owner moves.

Ontology instance indexing uses the separate `ontology_context_index` event family on existing
topics. Muninn owns `ContextIndex` preparation and pointer transitions, Heimdall subscribes to
`object.context-index` for independent validation, and Saga subscribes for intent and terminal
audit before publishing its seals. The runtime verifies each phase, publishing owner, topic, and
content identity and excludes these events from ordinary judgment and learning. Missing mechanical
bindings or durable Saga audit fail closed. This transport wiring grants no index, package,
promotion, or execution authority. Mechanical workers now connect secured source/vector preparation,
independent current-source validation, audited pointer admission, terminal sealing, and current-graph
candidate reads. Immutable phase outcomes support bounded owner-local publication recovery without
re-embedding. Invalidation, retained rollback, and retirement use the same independent validation and
Saga-sealed transitions. Generation-local reclamation follows retirement fencing and preserves audit
and command history. Production bootstrap and governed quality remain separate work.

- **Assignment review:** [Assignment commands](../interfaces/human-agent-assignment-implementation-plan.md#commands-events-and-actions) use Huginn ingress, Forseti validation, independent Var review, Saga seals, and Muninn case materialization on existing topics. Operator projections are not authority. Legacy IAM notices remain shadow-only; fresh removal review and independent IAM removal still precede a review-only old-duty PR. Forseti's receipt handling remains in its private assignment mixin.
- **Incident guidance:** After Core durably applies `operator_guidance`, the request re-enters through Huginn as `incident.operator_guidance.v1` with `incident_correlation: none` and `execution_authority: false`. Saga accepts only that event type from its declared `object.event` subscription and appends accountable audit. Forseti recognizes the same normalized event but does not judge it, so guidance cannot create a Verdict, HIL request, or ActionRun.
- **Membership execution:** The separately typed path now retains the full original Action and exact case, role-map, and promotion sources before Var parks the original human-approval slots. Muninn preparation is CAS `r -> r+1`, never an edit to approved `expected_revision=r`. Core constructs no mutation identity; Thor dispatches through the isolated dedicated identity, current exact source/allowlist checks, seven safeguards, and operation-independent membership lock. Current kill/health and principal-to-ActionType approval policy are rechecked. One durable intent precedes the attempt and acknowledgement follows; unknown attempts are not automatically retried.
- **Effect and recovery:** Independent Heimdall observation, Forseti judgment, Saga sealing, and shared release closure precede Muninn effect recording. Vidar proposes and finishes a fresh, separately approved inverse; Thor dispatches it only with original owned-mutation evidence, current demand, and the same target generation. The case remains degraded/supersedable; old approval or role authority is never copied. New ActionTypes still default to shadow, and local authority cutover is prohibited.
- **Knowledge:** Huginn -> Forseti -> Saga -> Muninn StateSnapshot -> Saga -> Norns -> Mimir -> Saga remains the owner chain. Current Core goal/reviewer/admission/retrieval bindings feed independent source checks and owner-local CAS; Norns retains consensus/publication gates while compiling private Rule/ontology candidates. Mimir admits sources before content and recompiles without a model, retires monotonically, and scrubs only under exact current `legal_hold: false`. Unknown policy or outage never erases. Explicit digest conflicts still go to Odin; packages, reviews, scheduler labels, and merges grant no IAM, catalog, graph, or execution authority.
- **Durable authority and replay:** The implemented owner contracts preserve actual T0/T1/T2 authority, exact T2 target/rule/citation binding, and distinct canonical cross-check model identities. Var retains audited immutable-principal decision CAS and final outbox recovery. Vidar uses one stable effect-bearing field allowlist for executor input and digest, excluding regenerated delivery metadata, with owner-token leases, revision fencing, and validated terminal receipts; live claims fail retryably, verified lease expiry yields `execution_unknown`, and success requires a bounded non-empty `rollback_ref` before Thor releases its claim.
  Saga retains mutation -> audit -> required publication -> completion checkpoints. Norns retains pending operation -> durable fingerprint count -> candidate publication or deterministic hold, with bounded pending-only recovery and continuation after a blocked head. Enforce requires explicit `thor_state_store`, `vidar_state_store`, and `var_state_store`; a missing owned binding cannot fall back to process-local authority. Saga's two documented Low-severity checkpoint and issue-operation identity limitations remain open in the focused implementation plan.
- **Source completion and delivery boundary:** Handover source is implemented, with 20 recorded execution-hardening rounds (EX-01 through EX-20), [12 final integrated source rounds (FI-01 through FI-12)](../../internals/handover-lifecycle-hardening-20260914.md#final-integrated-critique-after-remaining-source-implementation), and [10 additional merge-specific rounds (MI-01 through MI-10)](../../internals/handover-lifecycle-hardening-20260914.md#final-merge-specific-integrated-critique). These are distinct earlier checkpoints, not new evidence for the second merge; their no-unresolved-confirmed-Medium/High conclusion is bounded to the reviewed source. The second local main merge succeeded and was published as `c8edd2769` in [PR #1014](https://github.com/dotnetpower/fdai/pull/1014), but [CI run 34921323157, attempt 1](https://github.com/dotnetpower/fdai/actions/runs/34921323157/attempts/1) failed. Huginn's local repair separates variable names for two typed notices to fix mypy without changing roles or topics. Focused source repairs are implemented locally; delivery repair remains in progress under [#946](https://github.com/dotnetpower/fdai/issues/946), and the latest published head remains `c8edd2769`. The [ledger](../../roadmap-implementation/agents/agent-pantheon.md) keeps reviewed translation refresh, generation, repair hooks/PR update, exact-head protected CI/merge, and UI/assistive/live/deployment/promotion evidence separate and pending.

![3. Runtime relationship diagram. The main stages are Huginn, Heimdall, Forseti, Mimir, Muninn, Njord, Freyr, Loki, Thor, Vidar, Var, Saga.](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-02.en.svg)

### 3.1 Multi-objective arbitration

**Constitutional eligibility comes first.** Forseti owns the arbitration request and Odin ranks
only constitutionally eligible soft-objective tradeoffs. Normalization, precedence, weighted
scoring, human-approval margins, planning receipts, and temporal policy are owned by
[Operational Planning](../decisioning/operational-planning.md#multi-objective-arbitration). A conflict is a fact about objectives, not about wording: when a domain specialist attaches the ActionType its own deterministic runtime produced together with the signed objective effects it expects and the lineage both were read from, Forseti raises an arbitration only when two domains hold opposite-signed utilities on one and the same governed objective, and the canonical lineage of each contributing replay travels into the decision case and the terminal verdict.
Once Forseti raises that arbitration, it doesn't also run generic judgment for the same event. The
arbitration decision or the bounded unavailable-owner closure is the event's only terminal verdict.
For the initial three verticals, Loki, Heimdall, and Njord retain distinct candidate identities on
`object.resilience-score`, `object.drift`, and `object.cost-anomaly`. Forseti joins one
owner-authenticated candidate from each vertical for the same resource and cutoff. Odin emits one
decision with a `win`, `defer`, or `hil` disposition per candidate, Saga audits that decision, and
only Thor can turn the winning verdict into an `ActionRun`.
`ArbitrationRequest` payloads preserve `source_correlations`, `domain_observed_at`, and
`domain_source_freshness` for each contributing domain. Forseti counts stale signals outside their
freshness window and does not join them into the arbitration request, so Odin ranks only current
per-domain evidence.
Candidate correlation, idempotency, resource, and ActionType identifiers are bounded, nonblank, and
free of surrounding whitespace at ingress. The shared observation cutoff must include a timezone.
A Huginn-owned normalized `specialist.resilience_score` Event must also carry a finite score from
0 through 1 plus complete expected effects and evidence references. Loki applies the same candidate
contract that Forseti consumes, publishes only after validation, and retains a bounded read-only
score projection. Its cutoff uses Huginn-validated `occurred_at`, falling back only to trusted
`ingested_at`; raw timestamp attributes cannot substitute. A malformed or forged Event produces no score. The ActionType remains an A0
candidate and grants Loki no judgment, approval, or execution authority.

### 3.2 Discovery-loop learners (Norns)

Norns remains the sole writer of inert `RuleCandidate` proposals. Its three-perspective consensus, balanced cohort limits, pending queue, Mimir review, and catalog activation boundary are owned by
[Operational Learning Ontology](../rules-and-detection/operational-learning-ontology.md#norns-consensus-and-catalog-boundary). The private `norns_deployment_learning.py` helper holds only bounded scenario-gap and preflight-blocker aggregation state; Norns still creates and publishes every candidate through its consensus and rate-limit boundary. Caller-supplied recurring preflight manual blockers become scope-deduplicated inert `preflight-toggle-gap` candidates and never create a toggle or change deployment authority. Reproduced Rule-retrieval failures enter as Huginn-owned events. Heimdall independently validates the exact failure and publishes `object.retrieval-validation`; Saga audits that evidence and Muninn materializes it as `object.context-index`. Norns strictly rejects raw text, unverified failures, non-retrieval causes, and targets without an exact Rule version; it durably records the remaining challenger before using the same consensus and `object.rule-candidate` path. For adaptive causal investigation, Muninn supplies bounded transport-safe active/challenger comparisons through `object.context-index`; Norns validates the producer and balanced improvement/control evidence, compiles an inert shadow-only `revision`, and sends it to the same Mimir queue without changing a running selector. A missing durable sink backpressures the event instead of dropping it. Production runtime also injects a default-off ceiling at this final publication boundary: a closed gate preserves the bounded pending queue and consensus evidence, while an open gate grants no catalog, promotion, approval, or execution authority and still leads to Mimir plus a reviewed catalog-as-code pull request.

Norns rechecks its bound discovery publication ceiling after source and budget awaits, between
queued candidates, and after a Pattern acknowledgement before sending its paired candidate.
Expired activation evidence or withdrawn Settings cannot reopen the cached gate. A held send
preserves the bounded pending queue and returns reserved budget; acknowledged Pattern bookkeeping
remains idempotent. This does not retract broker-accepted messages or change any agent's authority.

Operational cohorts follow the pinned-release, complete, fresh, conflict-free and nonduplicate case
[review contract](../rules-and-detection/operational-learning-ontology.md); Mimir rechecks it independently.
Muninn partitions scope, purpose, mechanism, ActionType, release, scenario, and source, uses bounded
CAS and frozen snapshots in a deletion-fenced projection store, with no process-local case-body cache.
The same source deletion pass derives both possible legacy cohort partitions, removes the matching
case body, retains a bounded content-free fence, verifies readback, and blocks replay after restart;
legal holds still win. Historical suffixed rows are also source-fenced. Bound production Norns
rechecks every cohort case through current case history before compilation, so ordinary broker
redelivery and explicit DLQ redrive cannot recreate a deleted Pattern or candidate. It repeats
that admission before flushing a queued operational candidate and drops the paired Pattern envelope
after source deletion starts. Physical broker retention and pinned-runtime recovery evidence remain separate.
The current-case admission logic stays in the private `_framework/norns_case_history.py` helper;
`Norns` remains the flat Pantheon member and its `AgentSpec`, ownership, and topics are unchanged.
Norns journals each throttled operational candidate with its exact Pattern envelope before
acknowledgement. Startup restores a bounded batch, rechecks current cases, and resumes the stable
Pattern-then-candidate publication; publication, source invalidation, or consensus hold leaves only
digest lineage. Shared overflow stays pending and does not block startup.
Muninn validates body/envelope versions, recompiles current scoped cases and artifacts, and retains Saga snapshots; reads reject tampering/deletion.
Mimir journals each exact pending operational review in the existing durable `StateStore` before
publication. Startup recompiles and rechecks current cases before an idempotent retry; successful
publication or source invalidation replaces the pending payload with digest-only lineage.
Fresh broker input is compiled before current-source admission so malformed candidate evidence
retains its deterministic rejection reason. Restart recovery checks the current source first so
source deletion scrubs retained references even when the candidate no longer compiles.
Neither agent gains promotion/execution authority. Reviewed replay alone promotes; the runtime-bound test-context reader can only lower Forseti's ceiling.

Shadow dwell is the loop's last inert bar. Norns retains shadow-mode audit outcomes as per-target dwell observations - shadow results still never dilute its real rollback-rate learner - and attaches the resulting self-verifying evidence to the candidate it publishes. Mimir re-derives the verdict from that wire evidence and refuses promotion for a candidate with missing, inconsistent, target-mismatched, or under-threshold dwell; the zero policy-escape allowance is not configurable. This grants no authority to either agent: the catalog still changes only through a merged catalog-as-code pull request. See [Autonomous Rule Discovery](../rules-and-detection/rule-catalog-autonomous-discovery.md#shadow-dwell-evidence-upstream-implementation).

Saga now stamps each terminal shadow audit with a stable observation id and policy-escape flag. Var
queues that exact record for a distinct human reviewer and publishes the result on its existing
`object.approval` topic. Saga republishes the reviewed audit entry, and Norns upgrades the retained
sample by id. Replays and repeated reviews do not increase sample counts, and the review path cannot
change the original policy-escape fact.

## 4. Agent catalog

> **Machine-readable source of truth**: `SPECS` in
> [`crates/core/fdai-agents/src/spec.rs`](../../../crates/core/fdai-agents/src/spec.rs).
> The table below describes those entries for people. The test
> [`documents.rs`](../../../crates/core/fdai-agents/tests/documents.rs) compares the names, layers, owned
> object types, and topics in both languages with the registry.

Layer: `1` = domain specialist, `2` = pipeline (sensing / judgment /
operations / interface), `3` = governance staff.

| Name | Role | Layer | Owns object types | Primary behavior | LLM in hot-path? |
|------|------|-------|-------------------|-----------------------|-------------------|
| Odin | Master Planner | 3 | ArbitrationDecision, PortfolioReview | arbitrate_domain_conflict | no |
| Thor | Responder | 2 | ActionRun | dispatches one `ActionRun` per governed action, records lifecycle state, and owns no ActionType directly - see §7.1 | no |
| Forseti | Judge | 2 | Verdict, SecurityEvent, ArbitrationRequest, ProspectiveLineage | produces verdicts and exact pre-execution prospective lineage; grounded RCA remains a core causal-hypothesis projection, not another bus topic; no executor role | yes (T2 abstain only) |
| Huginn | Event Collector / Real-time Resource Discovery | 2 | Event, Change | ingest_event, normalize_change; verifies signed operator-request receipts and publishes inert schema-cluster evidence off path | no |
| Heimdall | Observer | 2 | Anomaly, Drift, Forecast, ForecastOutcome, RetrievalValidation, EvidenceConflict, RecoveryEffectObservation, AgentHealth | detect_anomaly, detect_drift, forecast, close_forecast_outcome, publish_evidence_conflict_revision, observe_terminal_action_effect, relay_recovery_effect_observation, validate_retrieval_failure, validate_rule_generation, notify_admin_privilege_violation | no |
| Vidar | Recovery | 2 | Rollback | perform_rollback; accepts or holds DR failover contracts and records rollback rehearsal receipts | no |
| Var | Approver | 2 | Approval | approve_action, reject_action; verify signed global kill-switch commands and lower the shared autonomy ceiling | no |
| Bragi | Narrator | 2 | Conversation, Turn, HandoffEscalation, PostTurnReview | translate_intent; records shadow-only intent-training evidence with reviewed activation required | yes (translator only) |
| Saga | Auditor | 3 | AuditEntry, Issue | append_audit (normalize missing trace), escalate_to_github_issue; issue auto-close waits for Mimir promotion evidence and a clean 24 h recurrence window | no |
| Mimir | Rule Steward | 3 | Rule, Policy, PolicyActivationRequest, RuleGenerationBuildRequest, RuleGenerationBuildResult | promote_rule, revoke_rule, build_rule_generation; polls rule sources and records regression-backed promotion and deprecation evidence | no |
| Muninn | Memory | 3 | StateSnapshot, ContextIndex | index_state, snapshot_state, seal_case_history | no |
| Norns | Learner | 3 | RuleCandidate, Pattern | propose_rule_candidate, analyze_case_history; emits inert quiet-window close_issue eligibility without mutating issues | yes (off-path batch only) |
| Njord | Cost | 1 | CostAnomaly | propose_cost_action; retains the separate `Budget` graph lifecycle | no |
| Freyr | Capacity | 1 | CapacityForecast, CapacityGraduationRecommendation | forecasts capacity from bounded samples and emits shadow/HIL scale proposals through Forseti | no |
| Loki | Chaos | 1 | ChaosExperiment, ResilienceScore | schedules always-HIL chaos proposals or visible holds and generates inert adversarial scenario candidates off path | no |

Heimdall remains accountable for deterministic forecast episode evaluation and closure; private `heimdall_forecast.py` and `heimdall_alert_window.py` own calculation and bounded episode/alert-window bookkeeping.
Heimdall also publishes review-required drift for inert review packages through injected projectors, with a shadow ceiling and no authority: provider-schema drift and code-security reviews (`heimdall_code_security.py`, see [Code Security Findings](../operations/code-security-findings.md#agent-ownership-and-authority)). Forseti judges that drift to a human-approval decision; neither path adds a topic or object type.
Heimdall is the accountable agent for source-code security vulnerability observation. Scanners, the local folder scan, and the Console scan-request worker are mechanical workers that hand Heimdall a strict review package; they add no agent, topic, or object type. Heimdall's `read_drift_status` conversation tool reads the recorded reviews back from the state store, so a code-security question is answered from the newest review per repository without paths, code, or scanner text.
After an authoritative repeated-event anomaly, the optional `incident_candidate_hook` sends normalized resource, event type, correlation, worst severity, reason code, and all burst evidence keys to composition-owned `IncidentLifecycleWorkflow`.
Before a threshold anomaly, an injected bounded read-only `operational_evidence_hook` may attach provider evidence, such as a hold-only Kubernetes capacity finding, but cannot decide, approve, or execute. Provider failure becomes structured unavailable evidence and never suppresses the anomaly.
One correlation episode inside the rate window produces one anomaly at its worst severity. Global/per-resource caps prevent cross-resource eviction; routine heartbeats, healthy probes, and within-threshold observations create neither findings nor Incidents.
For distributed-trace discontinuities, Huginn normalizes only bounded detector, topology, hop, trace-fragment, evidence-reference, and window fields. Heimdall accepts registered continuity reasons, retains the evidence on the anomaly, and uses the observed reason rather than a generic repeat reason on the Incident candidate.
Unknown fields, including action-like input, are dropped; this handoff selects no ActionType and grants no judgment, approval, or execution authority. Heimdall writes no Incident and publishes no new object type.
Only explicit `incident_correlation=correlate` candidates with correlation, evidence, enabled auto-open, and sufficient severity reach the workflow; others remain anomalies. The workflow rechecks evidence before `IncidentRegistry` writes the audited record.
Hook failure increments a behavior counter and retains the bounded window for retry; accepted and policy-held outcomes have separate counters. Production composition rehydrates the registry and binds the enabled hook; Operator never impersonates Heimdall.

Huginn owns real-time resource discovery and normalized `Change` records. Azure create/update/delete signals enter canonical Event Hubs Kafka ingress and become normalized, deduplicated, correlated `Event` records. Durable deduplication uses an exact-capacity journal split across at most 64 deterministic shards; startup migrates and compacts the legacy single-row journal through revision CAS without changing leases, retry payloads, or the event bus's at-least-once acceptance/checkpoint boundary. Routine claim creation and publication are authority-free delivery checkpoints and do not duplicate each event in the audit chain; lease recovery and legacy migration remain audited. IaC plans, release requests, and provider activity with authoritative event time also produce `object.change`; Muninn retains immutable content-addressed revisions for decision context.

Raw request identity excludes only the top-level `ingested_at` receipt clock that Huginn
overwrites. Source event times, nested payload timestamps, scope, content, and authority fields
still participate in collision checks, including within one running process. Pending retries
retain their original normalized receipt time. An old digest upgrades through audited revision
CAS only after an exact original request matches it; a changed legacy request stays held.

Huginn maintenance separately redrives at most eight already-admitted inventory outbox claims.
It reacquires their leases and uses the retained normalized payload, digest, original clocks,
and per-topic publication markers, without reconstructing raw input. Only inventory observation
families with Huginn ownership and `incident_correlation: none` qualify. Missing projection or
bus bindings hold recovery; operator requests, approvals and execution traffic are excluded.
Completion follows actual typed publication and remains safe to retry after interruption.
The causal `object.event` carries the same normalized Change evidence, avoiding cross-topic arrival-order dependencies. Before ordinary rule judgment, Forseti performs bounded planned-change impact analysis and retains the assessment in Verdict and DecisionCase evidence. Missing, stale, failed, or review-required assessment forces human approval.
Observed changes remain context only; runtime supplies no graph-freshness authority to auto-clear planned changes. Freshness requires an explicit string source, timestamp, and integer maximum age; malformed values, including boolean ages, fail closed to human approval.
Ordinary Verdicts and arbitration DecisionCases use the same typed freshness evidence, so arbitration cannot recover authority removed by the context ceiling. This projection grants no action authority.
Azure parsing, point enrichment, and durable inventory projection stay injected delivery responsibilities; Huginn imports no Azure SDK and writes no inventory database. Scheduled Inventory sync repairs missed signals with complete ARG/ARM snapshots. Stale/degraded inventory remains unavailable; Heimdall publishes findings, never acquires resources or starts reconciliation.
Huginn health reports whether its discovery projection is bound and marks delivery-owned cursor, backpressure, and source-health signals as `not_observed` until a deployment supplies those observations. It never reports their absence as healthy evidence.

The 15 agents cover SRE, ARB, and FinOps through composition. Non-agent observation consumers may retain replay/health evidence from owned topics, but never join the pantheon, publish owned objects, judge, approve, or execute (§6, §6.4, §7.6).
Forseti's observation-mode ARB failure record preserves the complete Change digest even when context/evidence collection fails. Core runtime supplies the loop only from a complete injected context/evidence pair, persists the idempotency and projection boundary in the deployment StateStore, and downgrades an interrupted projection to an explicit hold after restart. The hold stays replayable and gains no approval or execution authority from unknown dependencies.

### 4.1 Per-agent task inventory

Every agent performs four task categories: **R**ecurring (scheduled), **E**vent (typed-port messages), **M**eta (own health and improvement), and **X**-agent ([named workflows](agent-workflows.md)).

| Agent | R (recurring) | E (event) | M (meta) | X-agent |
|-------|---------------|-----------|----------|---------|
| Odin | weekly portfolio review, priority-policy tuning | arbitrate_domain_conflict on Forseti signal | portfolio outcome score self-audit | 7 (Agent health), tie-break for 2 (Predictive scale) |
| Thor | execution-path health check, retry-strategy cache warmup | verdict dispatch, rollback trigger, rate-limit enforce | high-risk and obligation-only pre-flight simulation receipts before executor I/O | 1 (Cost-aware remediation), 2 (Predictive scale), 11 (Readiness), 12 (Scheduled Python) |
| Forseti | rule-cache refresh, verdict coherence self-test, bounded shadow baseline evaluation of the newest promoted inventory generation against the active Rule set ([design](../rules-and-detection/framework-rule-evidence.md#baseline-trigger)) | judge event (T0/T1/T2), emit domain_conflict, emit SecurityEvent | novelty drift detection; retained judgment what-if replay with inert disagreement evidence and bounded cost annotations | 1, 2, 5 (Security escalation), 8 (Judgment coherence), 11, 12 |
| Huginn | source health check, discovery cursor/backpressure check, dedup window maintenance | normalize + dedup + correlate + publish Events and normalized Changes, including signed operator requests | adaptive schema learning publishes inert schema-cluster evidence off path | feeds every workflow |
| Heimdall | anomaly baseline update, forecast refresh, discovery freshness/coverage probe, T2 proposer health receipt reduction, external-actor list refresh, agent-health probe | anomaly detect, drift detect, terminal proposer exhaustion correlate, discovery degradation correlate, SecurityEvent correlate, notify_admin | multi-signal cross-correlation | 1, 2, 3 (DR drill), 5, 7 (Agent health), 9 (Rollback rehearsal) |
| Vidar | rollback-path validation, DR readiness score, recovery-time SLI | perform_rollback; accept or hold DR failover contracts with recovery-time outcome | shadow rollback rehearsal receipts through injected dry-run-only ports | 3, 9 |
| Var | approval SLA monitor, approver availability tracking | present HIL card, enforce quorum, timeout / escalation | approval provenance record | 4 (Override -> Discovery), 5, 11, 12 |
| Bragi | expired-session cleanup, UserPreference index refresh | NL routing, multi-agent aggregation, NL rendering | shadow-only intent-training loop with audited evidence and reviewed activation boundary | 7, 10 (Retrospective what-if), 12 |
| Saga | audit-chain integrity self-check, issue-close scan gated by Mimir promotion evidence, fingerprint index compaction | append AuditEntry, escalate_to_github_issue, replay for reconstruction | audit chain tamper detection | every workflow (audit) |
| Mimir | rule-source polling, regression suite, deprecation cycle through injected read-only ports | promote / revoke rule, cache-invalidation broadcast | freshness-score, stale-rule detection, issue-close promotion evidence | 4, 6 (Handoff -> Capability), 8, 11 |
| Muninn | snapshot rotation, RAG index rebuild, cache eviction, case-history retention | context fetch for Forseti, immutable Change revision storage, state query for Bragi, retention tick apply | trending-query pre-warm, ontology cross-check | supports every judgment-touching workflow |
| Norns | hourly batch audit analysis, streaming pattern extraction | pattern signal, RuleCandidate publish, inert quiet-window close_issue eligibility on `object.rule-candidate` | model performance drift detection | 4, 6, 8 (Judgment coherence), 10 |
| Njord | cost ingestion (daily), budget monitor, cost forecasting | bounded cost sample -> anomaly; restore accepted retained complete USD baselines at startup without republishing historical findings; budget breach alert; cost-advisor query | RI / SP optimization proposals | 1, 2 |
| Freyr | recurring utilization sampling through injected read-only sampler plus capacity forecasting and sizing analysis | bounded utilization sample -> forecast; capacity advisor query; governed advisory-to-verdict path emits shadow/HIL proposals | multi-dimensional capacity (CPU + IOPS + net + mem) | 2, 3 |
| Loki | deterministic recurring chaos scheduling plus resilience-score refresh | bounded schedule trigger -> always-HIL experiment proposal or visible hold; bounded normalized score Event -> validated cross-vertical candidate; blast-radius calc | off-path adversarial scenario generation is bounded, regression-gated, audited, inert, and unbound by default | 3, 9 |

Bragi's off-path training builds candidates only from targeted corrections, with disjoint
holdout input digests and exactly one baseline-preserving evaluation per case. Mimir forwards
issue-close regression evidence only after promotion and completed observation, rejecting future
timestamps and pre-promotion runs. Neither check binds missing evidence producers or grants
activation or issue-close authority.

Bragi training run, publication and stage identities bind the complete content snapshot, including
consent references, candidate lineage, evaluation results and reviewed-promotion inputs. Exact
replay reuses the identity; changed snapshots retain separate audited stages within the existing
retention window and never replace runtime routing.
Evaluator inputs are isolated copies. Changes to either revision are rejected before storage or
publication, and retained evaluator references cannot rewrite the returned candidate.

Standard runtime composition can bind one reviewed off-path training batch through
`FDAI_BRAGI_INTENT_TRAINING_EVIDENCE_PATH` and
`FDAI_BRAGI_INTENT_TRAINING_EVIDENCE_SHA256`. The bounded regular file must match
`FDAI_SOURCE_REVISION` and carries a consent-filtered digest-only corpus, complete externally
produced evaluation results, distinct evaluator and reviewer principal digests, and one reviewed
promotion input. When configured, startup invokes Bragi's existing training path once and emits
only retained `shadow_ready` evidence. Missing configuration remains unbound; partial, stale,
changed, non-independent, incomplete, or type-substituted input fails startup. The adapter does
not run a model, establish semantic quality, alter runtime routing, activate a candidate, or widen
Bragi's translator-only role.

Standard runtime composition can bind Mimir's promotion, regression, and deprecation ports to one
deployment-reviewed immutable evidence file. `FDAI_MIMIR_MAINTENANCE_EVIDENCE_PATH` names an
absolute bounded regular file, `FDAI_MIMIR_MAINTENANCE_EVIDENCE_SHA256` pins its exact bytes, and
its source revision must equal `FDAI_SOURCE_REVISION`. The closed manifest binds every promotion
to one matching completed regression and carries one review reference across the snapshot. Missing
configuration stays unbound; partial, stale, changed, oversized, duplicate-key, or type-substituted
input fails startup. This adapter consumes reviewed results. It does not perform the independent
review, run a regression suite, promote or deprecate a Rule, or grant issue-close authority.

Loki's off-path generator and frozen regression corpus can likewise bind to one reviewed immutable
file. `FDAI_LOKI_SCENARIO_EVIDENCE_PATH` and
`FDAI_LOKI_SCENARIO_EVIDENCE_SHA256` pin a bounded regular file whose source revision must equal
`FDAI_SOURCE_REVISION`. The closed snapshot rejects duplicate schedule, scenario, evidence, and
coverage identities and accepts only ActionTypes in the active catalog. Generation still runs only
through an explicit off-path invocation with the exact reviewed design reference. The binding does
not schedule a run, request approval, execute Chaos, verify recovery, or change Loki's advisory role.

Saga's retained audit outbox compares canonical JSON digests before publication. Reusing a key
with changed JSON types, including nested integer-to-boolean or integer-to-float substitutions,
is rejected without publishing or changing the retained row. Exact payload replay remains valid
in pending, claimed and published states. This integrity repair does not establish full replica
audit-chain acceptance or remote GitHub App operation identity.
Retention applies atomically only to published tombstones, preserving the newest 1,024 completed
identities. Older pending or claimed audits are never evicted by newer completed publications.

Saga's inner audit chain uses a closed, content-hashed schema-v2 journal at the existing
verified-head key. Every append verifies the shared revision and atomically commits the next
head with its audit row through StateStore CAS-with-audit, rather than trusting an instance-local
head. A local queue admits at most 256 waiting appends under a separate 30-second wait;
eight attempts and a two-second active-work deadline then bound retries. An atomic
CAS-with-audit admitted before the deadline runs to an unambiguous commit or rollback instead of
being cancelled during transaction cleanup. Failure or cancellation never exposes an uncommitted
mirror entry. The journal retains at most 512 digest-only entries within
512 KiB and a verified prefix anchor. Local correlation lookup covers that retained window only;
full-history verification is explicitly unavailable after the prefix leaves the local projection.

Transient append backpressure retains the authenticated original message in Saga's durable
recovery inbox before broker acknowledgment. Startup and maintenance recover oldest pending or
expired-lease messages in bounded pages under revision-fenced 120-second leases and a 30-second
cycle budget. Only completed recovery tombstones may be compacted; pending input is never evicted.
Chain-integrity errors remain blocking, and no audit seal precedes a successful append. Document
source reconciliation may redeliver an identical sealed decision, preserving all worker effect
claims and human-approval gates. See
[document recovery](../interfaces/document-ingestion-agent-ownership.md#backpressure-and-gated-state-recovery).
These local mechanics do not establish deployed steady-state throughput.

Legacy migration requires all old Saga writers to be stopped first; an already running old
writer with a cached head cannot be fenced by this new reader. The optional StateStore audit
reader must prove complete oldest-first history of at most 512 of the chain's own audit records, and validate contiguous Saga entries, payload digests and any old checkpoint. Every component writes the same audit table, so a reader that offers a chain-only read filters in the database before its limit; other components' rows never count toward the bound. A fresh runtime therefore starts its chain no matter how many unrelated audit rows exist, while a reader without that filter keeps the stricter total-row bound.
Missing readers, truncated or forked history and inconsistent checkpoints hold without rewriting
audit evidence. Longer legacy histories require a separately reviewed migration, not an invented
head. New replicas share committed revisions after migration; mixed-version rolling writes and
deployed migration acceptance are not established by local checks.

The explicit [audit recovery procedure](../../runbooks/pantheon-audit-recovery.md) verifies up to
50,000 Saga records and 64 MiB of source JSON under a 30-second deadline. The existing legacy
checkpoint selects the sole chain and its unique descendants; all other independently rooted
histories remain in the audit log. Corruption, missing ancestry, selected-chain forks, and plan
drift block recovery. A digest-pinned application locks the checkpoint and shared audit append
in normal order, then atomically records the v2 checkpoint and an attributed migration receipt.
It neither resets evidence nor replays authority-bearing messages.

Standard Core keeps the StateStore issue adapter by default. An explicit
`FDAI_SAGA_GITHUB_ISSUES_ENABLED` selection can instead compose Saga with a GitHub App adapter
after exact single-repository readback and least-privilege `issues: write` plus `metadata: read`
projection. The adapter preserves the existing global operation-to-fingerprint/content binding,
serializes each fingerprint through a shared StateStore lease, writes digest-only hidden remote
markers, and independently reads back GitHub-assigned issue and comment identities. A failed
post-effect read retries by marker and cannot create a second issue. Static tokens, incomplete App
credentials, changed operation content, ambiguous generations, or mismatched repository scope fail
closed. Saga remains the Issue and audit owner; the adapter grants no merge, promotion, approval,
or execution authority. Actual GitHub App installation, network, replica restart and remote
acceptance evidence remain deployment-owned.

Forseti what-if comparisons preserve the original recorded ActionType, including a no-rule
abstention, and its recorded judgment-table digest. Current rules never fill the original action
or replace its source digest. With Forseti's existing StateStore bound, a closed, content-hashed
512-record CAS window preserves the limited v1 comparison inputs across restart and replicas.
Storage failure or corruption holds comparison without changing the original judgment.
Comparison delivery also uses the existing StateStore: the first payload is pinned to the request,
alternate-table digest and sample bound. Completed requests are suppressed across restart and
replicas within a closed 512-record/512 KiB window. Only completed records may be compacted;
pending results recover at startup and on maintenance. A broker-acceptance/checkpoint crash can
redeliver identical bytes and key under the existing at-least-once contract. Full-context replay
and deployed provider acceptance remain separate work.

Standard bootstrap can additionally bind one deployment-reviewed historical archive through
`FDAI_FORSETI_REPLAY_EVIDENCE_PATH` and `FDAI_FORSETI_REPLAY_EVIDENCE_SHA256`. The bounded regular
file must match `FDAI_SOURCE_REVISION`, declare one complete finite time window, carry an exact
review reference and evidence manifest, and contain at most 4,096 oldest-first comparison inputs.
An explicit what-if request selects the exact archive reference; an unavailable or different
archive holds instead of falling back to the recent 512-record window. The emitted inert Verdict
pins the archive digest, revision, review, time bounds and evidence references. This read-only
binding does not create historical evidence, certify that a deployment supplied a complete
archive, change Forseti's judge role, or establish database or broker acceptance.

Thor holds an explicit empty target declaration instead of falling back to another resource.
A single declared target uses the legacy single-action path only when it exactly matches
`resource_id`; a missing or conflicting resource is held without executor calls.

### 4.2 Per-agent KPI (success and degradation signals)

Standard bootstrap accepts an explicit `FDAI_LOKI_SCHEDULE_JSON` declaration for Loki's existing
recurring proposal port. The loader preserves the timezone-aware anchor and supplied evidence
references, rejects incomplete or unknown fields and unregistered/non-Chaos actions, and never
supplies a synthetic schedule. The declaration grants no approval, verified recovery, promotion,
or Chaos execution authority; the existing always-HIL and shadow boundaries remain unchanged.

Every agent reports these metrics to the [measurement pipeline](../architecture/goals-and-metrics.md) on every health snapshot for deterministic shadow -> enforce promotion evaluation.
Insufficient outcome evidence produces `value: null` plus an explicit evidence state; promotion gates treat it as failure, never zero.

| Agent | Success KPI | Degradation KPI (early warning) |
|-------|-------------|--------------------------------|
| Odin | cross-vertical conflict resolution time, portfolio target attainment | tie-break recurrence rate |
| Thor | execution success rate, execution latency p99 | rollback trigger rate, race failures |
| Forseti | verdict accuracy vs post-hoc override, T2 escalation rate (target < 10%) | mixed-model disagreement rate, grounding-missing rate |
| Huginn | event processing latency p99, discovery delivery latency p99, dedup accuracy | schema-match failure rate, discovery cursor lag |
| Heimdall | anomaly precision + recall, forecast MAPE, discovery coverage detection, T2 proposer recovery detection | false-positive rate, missed critical, stale inventory detection delay, proposer exhaustion-to-HIL delay |
| Vidar | rollback success rate, MTTR | rollback-path validation failure |
| Var | HIL SLA compliance, quorum compliance | expiry rate, repeated escalations |
| Bragi | routing accuracy (post-audit), session satisfaction | handoff rate (target < 5%) |
| Saga | audit chain integrity, replay success | audit-gap detection |
| Mimir | rule freshness score, promotion pass rate | shadow-fail rate, stale-rule ratio |
| Muninn | context fetch p99, cache hit rate | cache-miss recomputation time |
| Norns | rule candidate adoption rate, pattern validity | false-pattern rate |
| Njord | cost forecast MAPE, savings realized | budget-breach miss |
| Freyr | capacity forecast error, over / under provisioning | scale race, throttle events |
| Loki | experiment blast-radius adherence, resilience improvement delta | unplanned side-effects, experiment failure |

**System-level KPI** (Odin portfolio report):

- **Autonomy ratio** - auto vs HIL vs deny distribution (goal: auto up,
  deny down).
- **Handoff conversion rate** - issue -> RuleCandidate -> promoted.
- **Cross-vertical action ratio** - single vs multi-vertical actions.
- **Discovery velocity** - new rule / capability promotion rate (weekly).

### 4.3 Per-agent degradation policy

When an agent itself fails or degrades, these are the declared safe
behaviors. Anti-pattern §11 forbids collapsing these to nothing.
At startup, Huginn restores retained published and terminal deduplication keys in their existing
order with one bounded sort and insertion-ordered movement. Recovery remains idempotent and does
not block the event loop with repeated minimum selection or list removal.

| Agent failed | Impact | Safe degradation |
|--------------|--------|------------------|
| **Saga** | audit unavailable | **HARD FAIL**: no new mutation permitted; whole system demoted to shadow |
| **Vidar** | rollback unavailable | Thor refuses new auto executions; all new actions demoted to shadow |
| **Forseti** | judgment stopped | Huginn / Heimdall keep publishing (the event log keeps the events); no verdict fallback (judgment cannot proceed without judge); operator alert |
| **Odin** | cross-vertical arbitration missing | Forseti applies Odin's shipped degradation policy and closes the arbitration it raised as a terminal HIL verdict with no ActionType, no initiator, no winning domain, and no action authority, so an unowned arbitration never hangs open and no second arbiter is appointed (human arbitrates). If Forseti cannot publish the arbitration request, the fallback verdict still carries the original request for Saga audit, and Thor treats `arbitration_owner_unavailable` as non-action. |
| **Thor** | execution stopped | verdicts queued; verdict TTL expiry drops stale ones (re-judge on republish) |
| **Huginn** | ingestion stopped | Webhooks answer with an error, so the sender repeats the signal; collectors read again from the last stored position (idempotent) |
| **Heimdall** | detection/effect observation stopped | reads, deny, and shadow judgment continue; new state changes needing Heimdall observation are blocked, existing outcomes remain pending, RBAC deny stays audited |
| **Var** | HIL blocked | HIL queue preserved; timeout auto-extended; admin alert; only actions already eligible as A1/A2 without approval continue; HIL and A3-E cannot execute |
| **Bragi** | conversation blocked | operator falls back to console read-only view + direct audit query |
| **Mimir** | rule updates stopped | cached rules continue; Forseti raises stale-rule warning; new rule updates deferred |
| **Muninn** | context unavailable | reads, deny, and shadow judgment continue; context-dependent state changes are blocked as unknown and "context unavailable" is audited |
| **Norns** | learning stopped | no immediate impact (off-path); long-term discovery velocity drops - warning raised |
| **Njord / Freyr / Loki** | domain advice missing | Forseti demotes that domain's actions to HIL |

Common rules:

- **Slow provider and executor awaits are bounded**. A stuck audit recorder, architecture reviewer,
  rollback executor, specialist provider, or handler hook ends in a visible fail-closed outcome such
  as `execution_unknown`, a hold, or human-in-the-loop (HIL) review instead of relying on bridge
  cancellation as the only safety path. Thor reports same-resource contention promptly from its
  durable resource claim instead of waiting behind a slow execution for that resource.
- **Saga and Vidar are hard dependencies** for mutation: terminal consumer or health failure forces sticky shadow until restart. Noncritical terminal consumers degrade only their agent; siblings continue and health records exact agent/topic state instead of a false live heartbeat. The unified concurrency test pins all 15 consumer identities and non-stealing same-topic fan-out.
- **Any judge / executor / auditor triad missing** demotes new mutation to
  shadow.
- **Noncritical sensing degradation** may preserve read, deny, queue, and shadow paths only.
  Vidar remains a mutation hard dependency; Var independently controls HIL and A3-E eligibility.
- **Var unavailable holds approvals visibly.** HIL routes only when Var can act. If Var is
  unavailable, the terminal hold is `hil_held_approver_unavailable`; actionless no-rule HIL
  verdicts close as non-executing triage outcomes rather than creating an unapprovable ticket.
- Every degradation surfaces in Odin's portfolio report (workflow 7). Degradation mechanisms that
  were not independently observed are reported as `not_observed`, not as healthy or failed.

### 4.4 Task tier classification (LLM policy per task)

Not every predictive or adaptive task needs an LLM. These §4.1 task tiers prevent silent promotion to T2.

| Task | Correct tier | Why |
|------|--------------|-----|
| Heimdall forecast | T1 (ARIMA / smoothing) | statistical is enough, reproducible |
| Norns streaming pattern | T1 (clustering) | live signal needs deterministic ranking |
| Norns batch summary | T2 (off-path only) | LLM ok for weekly report, never hot-path |
| Bragi semantic translation | bounded T1 structured judgment, optional T2 retry, then handoff | schema validation and exact capability projection remain authoritative |
| Mimir rule draft | T2 (off-path, human-reviewed) | novel rule OK to LLM; sign-off is human |
| Forseti verdict coherence | T0 (SQL) + T1 (embedding) | past verdicts are structured audit log |
| Var assisted decision | T0 (linked similar cases) + T2 (summary, off-path) | card carries summary; humans decide |
| Huginn schema learning | T1 (batch clustering) + T2 for promotion | real-time normalization stays T0 |
| Loki adversarial | T1/T2 off-path only | bounded off-path design, regression, and audit contract are implemented with no default binding; execution remains deterministic and HIL-gated |

The declared LLM invocation boundaries remain Bragi translation, Forseti T2 abstention, and Norns off-path batches; adding another hot-path LLM invocation violates this policy.

## 5. Ontology integration

`Agent` is a first-class ontology type in `/ontology/graph`, making the org chart and data ownership queryable alongside other types.

```yaml
object_type: Agent
properties:
  name: string                     # "Odin", "Thor", ...
  layer: enum                      # domain | pipeline | governance
  reports_to: Agent?               # org chart edge
  owns: [ObjectType]               # bus single-writer; publishes derives from it
  executes: [ActionType]           # references action-ontology.md
  initiates: [ActionType]          # can propose (see §7.1)
  subscribes: [Topic]              # typed-port subscriptions
  publishes: [Topic]               # typed-port publications
  question_domains: [string]       # NL query categories (§6.3)
  owns_code_paths: [glob]          # RAG scope for self-introspection (§8)
  llm_bindings: [ModelId]          # models this agent may invoke
  rate_limits:
    proposals_per_minute: int
    proposals_per_hour: int
```

An `object_type` may declare a `lifecycle` block whose `owner` names exactly one `Agent` allowed to create/close its graph instances. This semantic-write registry is separate from §4's event-bus `owns` registry for publishing `object.<type>`.
A type may belong to either, both, or neither registry; absent `lifecycle` adds no second write authority. See [Operating ontology - Agent ownership](../architecture/operating-ontology.md#agent-ownership) for the current list and interpretation rules.

## 6. Communication contract

The agents exchange events through the event log in PostgreSQL ([How the agents run](#how-the-agents-run)). Heimdall emits Drift only after one readiness pass has all six dimensions; Muninn accepts only a strictly newer snapshot. [Alert noise governance](../operations/alert-noise-governance.md) authenticates requests in Huginn before deduplication. Instance-local framework mixins retain Heimdall/Forseti callbacks on `object.event`/`object.drift` and Thor `object.action-run`; roles, topics, independent proof and authority boundaries do not change.
Huginn stamps ingestion time from its own timezone-aware UTC clock and never trusts a producer timestamp for that boundary. A repeated-event episode counts each non-empty Event `idempotency_key` at most once and uses a validated source event time no later than trusted ingestion when present, so at-least-once delivery, delayed replay, or a future timestamp cannot manipulate Heimdall's threshold. A duplicate may retry a threshold whose publication or lifecycle handoff has not completed, without adding another count. Each anomaly publication has one bounded key per episode and severity, so that retry remains idempotent downstream. One accepted episode emits no same-severity candidate until a quiet repeat window resets it; the next episode receives a distinct opaque identity so a closed Incident does not absorb a recurrence.
A best-effort `AgentHandlerObserver` reports handler lifecycle without changing delivery, judgment, or execution. Local composition publishes to SSE; deployed composition publishes `started`, `completed`, and `failed` onto the shared stage topic for Operator API relay. Observation covers only the 15 registered agents; internal framework principals that subscribe through the same bridge project no agent activity and their delivery is unaffected. One such principal is `recovery-effect-observer`, a dedicated consumer group that carries the versioned `workflow.recovery.effect_observed.v1` observation to the workflow recovery intake. It owns no object type and publishes nothing. An external observation is not self-delivering: Huginn normalizes the raw signal onto `object.event`, and Heimdall - the terminal effect observer - proves Huginn produced it, relays the bounded declared fields onto the `object.recovery-effect-observation` topic it owns, and lets this consumer group read only that topic. The relay keeps the evidence on an observer-owned path the sole privileged executor can never publish to, and the intake re-authenticates the `producer_principal` the bus stamped before persisting anything. Heimdall's relay proves provenance and shape only; it verifies no effect and grants no authority.
### 6.1 Typed port

One topic per object type, named `object.<type>`. Every message carries `correlation_id`, `idempotency_key`, and `producer_principal`; Thor uses `correlation_id:state` for retry-safe transitions.
The bus stamps authenticated `producer_principal` and integer `envelope_schema_version` while preserving a payload's `schema_version`; mutations require non-empty `correlation_id`, `resource_id`, and `idempotency_key`. Operational audit rows written outside that authenticated bus path preserve the mechanical `actor` and record the accountable Pantheon member separately as `owner_agent`; they never synthesize `producer_principal`. Saga's durable chain mirror records `actor: Saga` and keeps the authenticated source publisher in `principal` without changing the audited payload or its digest.
Saga serializes each provider-backed append through a shared revision and atomic head-plus-audit commit. Its bounded local mirror becomes visible only after that commit, so terminal observation cannot outrun persisted audit evidence.

#### Bounded no-op decision aggregation

Saga may aggregate only an authenticated Forseti `object.verdict` with `reason: no_rule_match`,
`risk_verdict: hil`, an empty `action_type`, `resolved_autonomy_ceiling: shadow_only`, a non-empty
string `resource_id` and `correlation_id`, and no `action_id`. The subject digest is SHA-256 of
the exact UTF-8 bytes of `resource_id`. The source digest uses the audit chain's strict canonical
JSON SHA-256 after removing `resource_id`, `correlation_id`, and `idempotency_key`; the group
digest is `_digest({"schema_version":"1.0.0","subject_digest":subject_digest,"source_digest":source_digest})`,
using that same canonical JSON SHA-256. Different verdict content or subjects therefore remains in
a separate aggregate. This versioned normalization keeps aggregate identity stable when source
correlation values change.

One durable pending-ledger row contains its schema version and revision plus at most 64 aggregate
records keyed by `group_digest`. Each record contains `subject_digest`, `source_digest`, `count`,
and Saga-received UTC `first_seen_at` / `last_seen_at` values. `count` measures authenticated Saga
deliveries, including redeliveries, rather than distinct source verdicts. Saga does not deduplicate
`idempotency_key` before processing, so a same-key redelivery counts as another delivery, matching
the current per-delivery audit behavior. If the Saga clock moves backward, `last_seen_at` retains
the greatest timestamp observed so far while the delivery count still increases. Each delivery
updates the ledger with compare-and-set; a restart reloads its durable count and does not count the
staged delivery again. This ledger is staging, not a chain entry. The aggregation path requires the
optional `StateStorePairAuditWriter` capability as well as ordinary state CAS; adapters without it
keep appending each message individually.

Health reports `audit_completeness.status` as `complete` only when audit is durable, the aggregate
ledger snapshot is readable, and the pending aggregate group, audit inbox, and audit outbox counts
are all zero; otherwise it reports `incomplete`. It exposes
`pending_verdict_aggregates` (the number of groups) and `pending_verdict_aggregate_revision` from
the latest successfully read or committed snapshot, and `pending_verdict_aggregate_readable`
indicates whether that health check read the ledger successfully. A failed read or a missing
initial snapshot reports `incomplete`; a previous complete snapshot cannot mask a failed refresh.
This is a per-instance snapshot, not a real-time global claim. The chain-verification KPI continues
to describe only the sealed chain prefix.

Before Saga appends another record for a subject with pending aggregates, it seals that subject's
groups, up to 64. If earlier groups remain or sealing cannot commit, Saga defers that record through
the existing audit inbox rather than appending it out of order. When a new group arrives at the
64-record limit, Saga first seals the oldest group, ordered by `first_seen_at` then `group_digest`;
if that seal cannot commit, it defers the incoming verdict through the same inbox. Each
maintenance tick seals at most 64 pending groups before verifying the chain. Remaining groups keep
completeness `incomplete`, with no sealing-time guarantee implied. A staging or sealing failure uses
the existing audit inbox, so a message is not treated as audited before durable state commits.
Saga also revision-fences a subject's audit append with the pending ledger. A concurrent aggregate
delivery invalidates the append attempt, so Saga seals the new group before retrying the record.
This completeness signal does not grant or change action authority.

The sealed payload contains `schema_version: 1.0.0`, `aggregate_type: forseti.no_rule_match`,
`subject_digest`, `source_digest`, `count`, `first_seen_at`, and `last_seen_at`; it contains no raw
resource or correlation identifier. Sealing atomically revision-checks the pending ledger and audit
checkpoint, removes exactly one group from the ledger while retaining the ledger row, advances the
checkpoint, and appends that payload as one audit entry. The state pair and audit entry commit
together; a revision conflict changes neither state row and appends no audit entry. Only one
concurrent sealer can commit; a loser reloads both state rows and does not append a duplicate. A
restart resumes any unsealed group.

Every non-matching verdict and every other typed record remains an individual audit entry,
including state changes and action lifecycle records. An aggregate is one replay unit for a
repeated no-op decision, with its exact count and observation interval; it cannot execute an
action. Its `correlation_id` is the synthetic `aggregate:<group_digest>:<chain_seq>` value. Replay
does not reconstruct each original correlation id or delivery, and the aggregate payload does not
retain raw resource or correlation identifiers. The correlation index contains the aggregate only
under its synthetic id; `entries_for_correlation` and `replay_for_correlation` do not find it by
any source correlation id. The read-only Saga correlation view can therefore omit these aggregated
no-op verdicts. This loss of per-delivery correlation lookup is explicit and applies only to
eligible actionless no-op verdicts; issue deduplication remains based on individually audited
`object.issue` records, and action, state-transition, and other audit records retain their original
correlation lookup. Chain verification checks the sealed aggregate payload digest and chain links;
pending aggregates remain explicitly outside that verified prefix.
Owned-topic producer checks cannot be disabled, and unknown `object.*` subscriptions fail registration. Ordered mutation consumers stop after parking poison so later mutations cannot pass it.
Dead-letter writes retry with bounded backoff before consumer restart. Operator redrive repeats owner, envelope, and schema checks and re-parks only the original payload.
Every authority-bearing consumer re-authenticates the registry owner for the input topic before it
acts. A missing or non-owner producer is blocked before state changes and counted as a rejected
delivery, even when the bridge already checked ownership. The live bridge and redrive path apply
the same owner, envelope, and payload validation, and runtime composition binds the authority
payload validator by default so malformed `object.verdict`, `object.approval`, `object.action-run`,
`object.rollback`, `object.issue`, `object.audit-entry`, `object.rule`, `object.policy`, and
`object.policy-activation-request` records do not reach handlers.
The bridge binds each validated wire `correlation_id` only for that delivery's telemetry scope.
Inventory observation Events pass a versioned, bounded transport validator before Huginn accepts
their structured resource payload; rejection diagnostics retain only a safe reason code, field, and
payload digest.
Consumer modes, multi-handler consumer groups, and shutdown follow the
[event-bus invariants](agent-pantheon-implementation.md#event-bus-invariants); startup recovery and
Loki proposal evidence checks are runtime mechanics in the same implementation plan.

| Topic | Publisher | Subscribers |
|-------|-----------|-------------|
| object.arbitration-decision | Odin | Forseti, Saga |
| object.portfolio-review | Odin | Bragi, Saga |
| object.action-run | Thor | Heimdall, Vidar, Var, Saga, Loki |
| object.verdict | Forseti | Odin, Thor, Bragi, Saga |
| object.security-event | Forseti | Heimdall, Saga |
| object.arbitration-request | Forseti | Odin, Saga |
| object.prospective-lineage | Forseti | Saga |
| object.event | Huginn | Forseti, Heimdall, Saga, Njord, Freyr, Loki |
| object.change | Huginn | Forseti, Heimdall |
| object.anomaly | Heimdall | Forseti, Saga |
| object.drift | Heimdall | Forseti, Saga |
| object.forecast | Heimdall | Forseti, Saga |
| object.forecast-outcome | Heimdall | Saga |
| object.retrieval-validation | Heimdall | Saga, Mimir |
| object.evidence-conflict | Heimdall | Forseti, Saga |
| object.recovery-effect-observation | Heimdall | Thor, Saga |
| object.agent-health | Heimdall | Odin, Bragi, Saga |
| object.rollback | Vidar | Thor, Forseti, Saga |
| object.approval | Var | Thor, Saga, Mimir, Norns |
| object.conversation | Bragi | Muninn |
| object.turn | Bragi | Muninn |
| object.handoff-escalation | Bragi | Saga |
| object.post-turn-review | Bragi | Norns |
| object.audit-entry | Saga | Muninn, Norns |
| object.issue | Saga | Bragi, Saga, Mimir |
| object.rule | Mimir | Forseti, Bragi, Saga |
| object.policy | Mimir | Saga |
| object.policy-activation-request | Mimir | Var, Saga |
| object.rule-generation-build-request | Mimir | Mimir |
| object.rule-generation-build-result | Mimir | Heimdall |
| object.state-snapshot | Muninn | Saga |
| object.context-index | Muninn | Forseti, Saga, Norns |
| object.rule-candidate | Norns | Saga, Mimir |
| object.pattern | Norns | Saga |
| object.cost-anomaly | Njord | Forseti, Saga, Freyr |
| object.capacity-forecast | Freyr | Forseti, Saga |
| object.capacity-graduation-recommendation | Freyr | Forseti, Saga |
| object.chaos-experiment | Loki | Forseti, Saga |
| object.resilience-score | Loki | Forseti, Saga |

Order: events with the same `correlation_id` or the same resource reach an agent in the order in which they were
published. The kill switch isn't a topic. Core reads it before every change.

### 6.2 Conversational port

All 15 agents, including Bragi, expose a request-response interface by canonical name or domain
routing. Questions cap at 2,000 characters and each session retains 100 monotonic turns. Bragi
checks the character cap, requester roster, and correlation bounds before any model-backed semantic
step. Unknown A2A requester or target names are rejected, nested A2A rounds are refused, and only
the correlation trace crosses ports. Primary and contributor responses receive the same validated
operator locale while using bounded timeouts plus the same owner, size, and sensitivity
normalization.

Each `AgentSpec` requires a unique immutable, versioned `ConversationCharter`: bounded server-owned system instructions with role-specific prohibitions, an exact generated role contract for reporting, ownership, topics, action bindings, model policy, hard-dependency status, and proposal budgets, a role directive that states the mechanics of the agent's own decision, English/Korean query examples, and read tools with purpose and owned-fact scopes. Semantic parity tests pin all 15 role boundaries. The runtime overwrites caller policy, projects each tool onto its distinct fact scope, and attributes the version plus separate prompt and full-charter SHA-256 digests without exposing instructions. Each agent grounds answers in owned state; typed policy remains the authority. Deterministic shared renderers receive only each agent's normalized owned facts and exact evidence reference, preserve established status vocabulary, and grant no ownership or authority. The charter prompt is the composition floor, not the whole prompt. Every turn composes its effective prompt from that baseline plus the situational layers the turn selects (peer versus operator audience, deliberation phase and tier, tool scope, operator locale, evidence gap, command intent). Composition is additive and deterministic, so a situation can tighten the charter but never loosen it, and a recorded turn replays exactly. The turn context selects layers only; it never supplies prompt text, so a forged context cannot inject instructions. Responses carry the layer manifest, situation key, and composed prompt digest - never the text. See [conversational-deliberation.md](conversational-deliberation.md).

Bragi obtains one schema-validated semantic judgment per bounded turn. `draft_only` actions re-enter the typed pipeline with the operator as initiator; chat never executes.
Read tools use model-backed semantic planning and exact canonical tool-id ownership checks. Unbound, failed, or timed-out model and embedding calls return unavailable or held-for-review status, never a phrase-dictionary fallback. Owned-state narrowing matches complete canonical identifiers, including internal `.`, `_`, or `-`, never a shorter prefix of an identifier in the bounded question.
A Forseti read tool exposes the reviewed adaptive telemetry recipe ids and catalog digest. It never
accepts KQL, a workspace, a table, an endpoint, a lookback, or a filter and carries
`query_execution_authority: false`. Recipe execution remains a typed Heimdall observation behind
the verified adaptive Process gateway; Saga retains the Process evidence. The tool cannot query a
provider or turn a conversational choice into work.
A single exact `question_domains` identifier also disambiguates the schema-validated semantic route to its owner without contributor fan-out; multiple or prefix-only identifiers remain with semantic scoring.
`PantheonRuntime.introspect` supports attributed read-only peer projections and digest-only Bragi Turns; bounded presentation discussion is specified in [conversational-deliberation.md](conversational-deliberation.md).

`AgentConversationToolRegistry` binds every declared id to one owner, rejects invalid calls, bounds time
and data, and holds errors or sensitive output without values. Tool results expose only `agent`, `evidence_refs`, and declared fact keys, with no undeclared `_ref` exception. Every declared fact key is produced with an owned value or explicit absence, so missing facts never masquerade as omitted scope. Direct and tool-routed results without durable refs receive the same content-addressed `agent-state` ref over normalized, JSON-native, finite facts, never an `agent-spec` runtime claim. Evidence refs and Turn digests use canonical JSON; non-JSON values, NaN, Infinity, and process-specific string representations are held instead of hashed or displayed. Unbound projections state unavailable instead of exposing unrelated facts. Health reports tool availability and counters. Calls use only the conversational port, so actions cannot reach an executor or cloud SDK. Each completed Bragi turn also emits a content-free diagnostic fragment with prompt, route, evidence, verification, and T1/T2 digests; the off-path evaluator binds campaign expectations and independent semantic reviews before scoring it.

### 6.3 NL query orchestration

Bragi is the router, not the answerer. English, Korean, and mixed-language turns use the same
structured judgment boundary without adding a topic, agent identity, or execution authority.
Meaning never comes from raw question text: raw text supplies only source spans that the structured
semantic judgment validates. Character, requester, and correlation bounds are checked before model
calls, and semantic judgment or embedding timeouts produce unavailable or held-for-review outcomes
instead of lexical fallback:

1. **Current-screen authority.** Screen-supplied facts/records keep data questions at Bragi T0, with specialist delegation and semantic web classification off. Missing requested fields produce explicit absence, never model-memory fallback.
2. **Canonical glossary lookup.** Direct shared ontology/control-loop definitions, including `ActionType` with a Korean particle (`ActionType이`), use grounded glossary evidence before agent scoring, never delegation based merely on a shared word stem.
3. **Structured semantic judgment.** Bounded T1 returns canonical intent, targets, requested facets, confidence, ambiguity, discourse mode, and action posture. Core validates source spans, capability identities, confidence, and no-authority fields; only exact `question_domains`, owned ObjectTypes, agent names, and tool ids are projected. A single exact `question_domains` identifier routes directly to its owner without contributor fan-out. Agent ownership scoring uses canonical primary and secondary intents plus exact owned ObjectType targets. Requested facets remain answer-shape constraints and cannot manufacture question-domain ownership.
4. **Bounded T2 retry.** Unavailable, malformed, ambiguous, or low-confidence T1 output may retry once through configured T2. Terminal failure asks one clarification or reports unavailable, never lexical matching.
5. **Handoff.** If both tiers abstain or no exact capability remains, emit `HandoffEscalation` (§6.4) and file a GitHub issue rather than guess.

After participant selection, explicit deliberation adds one bounded T1 position/critique round. Bragi compares fixed high-signal facts for the same identity; conflict-free or uncomparable claims finish at T1. Only verified structured conflict permits one budgeted T2 synthesis, never synthesizer availability or prose differences.
The current turn's schema-validated route reuses its primary and contributors instead of embedding-based reinterpretation. Deliberation removes the primary and duplicate peers from contributors and supplements an empty peer set without replacing the verified primary or changing ownership, judgment, approval, or execution authority.
The fixed T2 assurance census retains its declared `t1_semantic` selection path for comparability with the installed census contract. Every T2 synthesis names exact model identity and family separately from its metering key.

Winner selection is scored, not first-match, when several agents match:

```
score = domain_specificity + ownership_bonus
```

Deterministic tie-break: total score > pantheon precedence (governance > pipeline > domain) > canonical name. The winner is `primary_agent`, runners-up are `contributors`, and every decision is recorded in `Turn.score_breakdown`.

#### 6.3.1 Shadow answer planning

Command Deck can use the same deterministic scores for up to two read-only contributors in a presentation-only `AnswerPlanningRound`, separate from Bragi's terminal multi-agent aggregation and Quality Gate Debate.
Phase C measures typed contributions without injecting them into narrator context or terminal answers.

- **Bragi** owns the final answer plan and remains the displayed narrator.
- **Contributors** expose owned facts and evidence refs after owner, JSON, size, and sensitivity checks.
  Same-identity state/status/verdict/mode/health/outcome conflicts abstain and hand off; contributors never recurse, judge, approve, or execute.
- **Norns** never participates synchronously; after the turn it may analyze opted-in aggregate metadata off-path.
- **Odin** is excluded from routine collection; later Phase E may consult it only for genuine cross-domain conflict, without execution authority.
- **Saga** handles only audit, history, issue, or handoff questions, not universal answer review or verification.
- **Forseti, Var, and Thor** retain judgment, approval, and execution boundaries; answer style never changes authority.

Limits are two contributors, one round, `1200 ms`, and `800` estimated added tokens, with no nesting. Contributor failure leaves a primary-only answer plus bounded metadata, never sends a supported read-only answer to HIL.
Command Deck uses public `PantheonRuntime` conversation methods. Delivery adapters neither inspect the runtime agent map nor call conversational handlers directly; Bragi routes every contribution.

### 6.4 Handoff escalation protocol

An agent unable to answer through owned data, T0, or T1 abstains to Bragi rather than guessing through T2. Bragi alone publishes `HandoffEscalation`; Saga creates the GitHub issue through `escalate_to_github_issue`.
Without EventBus, Bragi records `handoff_status: transport_unavailable` and increments its behavior counter, never reports an unmaterialized escalation as successful.
Conversation-assurance census handoffs use the same reporting-line boundary: a gap is routed to a
distinct peer on the owner's line, never to the executor as an authority shortcut. Var remains the
approver and refuses to speak for Thor, so a diagnostic handoff cannot combine approval and
execution identity.
Saga authenticates the owner of each audited topic before appending to its chain or materializing a
handoff. Handoff issue bodies include only allowlisted, size-bounded context fields; unlisted values
are omitted or summarized so secrets, raw prompts, and customer identifiers are not copied into the
issue tracker.

Deduplication uses a SHA-256 `problem_fingerprint` over the canonical failure tuple:

```
fingerprint = sha256(
    intent_category + resource_type + normalized_selector
  + failed_primary_agent + failure_reason_code
)
```

The failed primary agent is the agent selected for the turn, not Bragi as translator. Bragi reports
the handoff as requested after transport acceptance and does not report materialization until Saga
creates or updates the issue. Saga keeps a local `fingerprint -> github_issue_number` index in
Muninn. Legacy handoff fallbacks that cannot use the typed issue adapter still deduplicate by the
same problem fingerprint before creating or commenting on an issue.

- **First occurrence** creates the issue with label `fdai:fp:<hash>`.
- **Repeat occurrence** comments on the same issue with new `correlation_id` and context; the body retains `first_seen`, `last_seen`, and `occurrence_count`, and comments record each recurrence.
- **Auto-close** is inactive until Mimir publishes promotion evidence that includes the resolved
  `problem_fingerprint`, the promotion PR, and `clean_regression_started_at`. When that evidence
  exists, Saga may close the issue only after 24 hours have elapsed with no fingerprint recurrence
  after `clean_regression_started_at`, verified from the fingerprint index `last_seen` and
  `occurrence_count`; otherwise Saga leaves the issue open and records the blocked eligibility.
  Manual close remains allowed. Saga health exposes
  `issue_auto_close: awaiting_promotion_evidence_producer` until the Mimir producer exists.

Fingerprint labels are hashes only, never customer identifiers; detailed values stay in the fork's issue tracker.

### 6.5 Conversation state and per-user context

Bragi owns `Conversation`, `Turn`, `UserPreference`, and `PostTurnReview`.
State is partitioned by `user_id`:

- **Session.** `Conversation` starts at the first turn and ends after 30 inactive minutes on Bragi's injected clock. Each turn is appended immutably as a `Turn`; `object.turn` carries only body references, SHA-256 digests, routing metadata, and correlation trace, never raw questions/answers. Session identifiers are published only as scoped digests.
- **Multi-turn context.** Bragi gives the semantic boundary and the primary agent the last N turns as a digest-only `prior_turns_ref`, scoped to the requesting `user_id`. Raw prior bodies never cross that boundary.
- **Memory projection.** Muninn consumes `Conversation`, `Turn`, and `UserPreference` only as
  digest-bearing, content-free projections. It retains scoped metadata for retrieval and refuses
  raw conversation bodies.
- **RBAC.** Muninn compares one canonical principal-scope digest and refuses unscoped or cross-user reads with an empty result; Saga records attempts to read another user's conversation.
- **Learner boundary.** Norns receives metadata by default (`UserPreference.share_with_learner: false`); raw post-turn bodies require a matching `share_with_learner` opt-in before pattern extraction. Batch trajectory intake accepts reviewed aggregates only, never raw turn/trajectory bodies. Completed consent-filtered exchanges use `object.post-turn-review`, never a second `object.turn` shape.
- **Post-turn body consent.** Norns accepts raw post-turn operator and assistant bodies and explicit correction text only when a
  Bragi-issued `body_consent` marker and sensitivity clearance are present on the `object.post-turn-review`.
  Bragi removes unconsented corrections before checkpointing, and Norns includes corrections in
  the combined 64 KiB UTF-8 body budget. Legacy outbox rows without matching recorded consent stay
  held. Without both consent and clearance, Norns records no raw text.
- **Recurrent-query metadata.** Core's typed completed-plan receipt reaches Norns through the
  existing consent-gated Operator/Bragi path. Norns owns distinct-principal CAS counting and the
  inert `console.recurrent_query` RuleCandidate input; current discovery and Mimir gates still apply.
- **Retention.** Active conversations: 30 days, then 60 days cold storage, then deletion at 90 days. Aggregated anonymized metrics survive in Saga's audit stream.

## 7. Ontology actions

Every substrate mutation or tool invocation uses one [cataloged ActionType](../decisioning/action-ontology.md). Typed publications (arbitration, findings, candidates, audit entries, handoffs, notifications) retain single-writer topic contracts and never masquerade as catalog actions.

### 7.1 Global action role binding

Action lifecycle roles are global single-writer bindings, not repeated `ActionType` fields:

```yaml
judge: Forseti
approver: Var
executor: Thor
auditor: Saga
rollback_owner: Vidar
```

`SPECS`, topic ownership, and runtime producer checks enforce every action's roles; ActionTypes cannot redeclare them, and unknown role fields fail schema validation.
Initiator eligibility combines `trigger_kind` and scenario restrictions with AgentSpec capabilities or server-owned operator ingress. Roles keep one source of truth; ActionType owns operation, safety, and execution-path semantics.

### 7.2 Lifecycle state machine

Each `ActionRun` transition below is one pub/sub event published only by its state-owner agent.

```
proposed  (initiator agent)
  -> verdicted    (Forseti: auto | hil | deny)
    -> deny_dropped     (terminal; Saga records)
    -> hil_pending      (Var: approved | rejected | approval expires)
      -> rejected       (terminal; Saga records)
      -> approved
  -> executing          (Thor)
    -> execution_unknown (Thor: ambiguous dispatch or restart; recovery required)
    -> effect_pending   (Thor: executor accepted; awaiting Heimdall effect verification)
      -> succeeded      (terminal after verified effect and audit)
    -> succeeded        (shadow only: no executor call; terminal after audit)
    -> failed
      -> rolled_back    (Vidar; terminal after audit)
      -> rollback_failed (Vidar/Thor: terminal after failed rollback audit)
      -> rollback_refused (Vidar: rollback not attempted; durable precondition missing)
```

After executor acceptance, Thor records `effect_pending`; operational success requires an exact
Heimdall recovery or effect observation. Shadow runs do not call an executor and close as shadow
success without independent effect verification. Vidar publishes `rollback_refused` when rollback
is not attempted because required durable rollback preconditions are unavailable.

Terminal `ActionRun` publications are audited by Saga after Thor publishes the terminal event;
enforce-mode executor I/O additionally requires Thor's pre-execution Saga audit receipt when
configured. Shadow terminal success is non-mutating and closes through Saga's post-publication
`object.audit-entry` path. Audit replay is judge-only: Saga reconstructs past decisions, never
re-executes. `approval_expires_at` is a timestamp on `ActionRun`; expiry is represented by a
rejected run with expiry evidence rather than a separate `expired` state. `auto` is a verdict/risk
vocabulary, not an `ActionRun` state. Multi-target rollup and target-attempt details are additive
batch metadata under §7.4; they do not add lifecycle states. Resource-hold, correlation-reuse,
risk-vocabulary, quorum, and missing-correlation cases become visible non-executing rejections or
no-ops, as specified in the
[implementation plan](agent-pantheon-implementation.md#parameter-validation-idempotency-and-safeguards).

### 7.3 Parameter validation and idempotency

Three validation checks, all deterministic:

1. **At propose.** Initiator asserts `argument_schema` conformance; the registry rejects malformed proposals.
2. **At verdict.** Forseti repeats schema and policy checks and marks whether the dry-run safeguard cites an upstream what-if or dry-run receipt; failure lowers the verdict to `deny` or `hil`.
3. **At execute.** Verdict, `ActionRun`, Approval, and audit preserve unchanged parameters; for wire-delivered high-risk or obligation-only runs, Thor records or reuses a fresh exact-identity pre-flight simulation receipt before audit intent and executor I/O.

The implemented lifecycle-stable identity is `action_run_identity()`, derived from the stable
publication payload. `idempotency_key` remains the executor no-op key for same-action
republishing. Same-key republishing is an executor no-op, with the duplicate audited. The runtime
mechanics for correlation reuse, parameter bounds, safeguard transport, and rule-cache freshness are
specified in the [implementation plan](agent-pantheon-implementation.md#parameter-validation-idempotency-and-safeguards).

### 7.4 Impact scope and batch semantics

A multi-target Verdict with an explicit bounded target list creates one rollup `ActionRun` using
`target-set:<digest>` plus one independent per-target `ActionRun`. Each target keeps its own
resource lock, idempotency key, safeguards, pre-flight/audit/executor/effect path, and Vidar
rollback. The rollup records typed counts, failed and rolled-back target digests, terminal rules,
and the durable bounded target list; unknown or over-limit sets hold visibly and create no attempts.

### 7.5 Rollback contracts and irreversibility

Every ActionType, including irreversible actions, declares a live `rollback_contract`: `pr_revert`, `scripted`, `pitr`, `snapshot_restore`, or `state_forward_only`. Examples:

| ActionType | rollback_contract | irreversible |
|------------|-------------------|--------------|
| `remediate.tag-add` | `pr_revert` | false |
| `remediate.rotate-secret` | `snapshot_restore` | false |
| `tool.run-chaos-experiment` | `scripted` | false |

An `irreversible: true` action normally requires HIL, at least two distinct approvers, and no self-approval. Forseti attaches `quorum_required: 2`; Var enforces it. The only exception is an explicitly injected full-authority development profile with one currently authenticated Owner and exact action safeguards. Var records original and effective quorum without inventing another person; Thor and Vidar revalidate the same profile, confirmation, action identity, distinct executor, expiry, durable audit, lock, idempotency, and observer before execution or rollback. Roles and topics stay fixed, and profile-scoped promotion never establishes production readiness.
For `ops.failover-primary`, Thor durably waits in `approved` for Vidar to accept the exact
`dr_failover_contract` before pre-flight, audit intent, or executor I/O. A held contract or timeout
denies the run visibly and restart resumes the same wait.
The runtime mechanics for quorum derivation, approval readback, autonomy ceilings, arbitration
verdicts, and `execution_unknown` closure are specified in the
[implementation plan](agent-pantheon-implementation.md#rollback-quorum-and-recovery-decisions).

### 7.6 Handoff as typed delivery

Handoff is not a `governance.*` ActionType; that category is reserved for reviewed catalog-as-code changes using `pr_native`. Bragi alone publishes bounded `object.handoff-escalation`; Saga consumes it, deduplicates fingerprints, materializes `object.issue`, and appends audit evidence.
The runtime preserves external issue mutation, publication-before-completion, and Norns learning replay through the durable contracts in the [Agent Pantheon implementation plan](agent-pantheon-implementation.md#durable-authority-and-replay).
The live issue tracker remains an injected delivery adapter, preserving typed ownership and audit boundaries in local and deployed runtimes.

### 7.7 Conversational port MUST-NOT-Bypass rule

The conversational port is read-only by default. `allow_action_proposal` and `materialize_handoff`
are explicit opt-ins for trusted operator entry points. The port can start an action only when that
opt-in is present, but it never executes one on its own. When an operator says "restart vm-1" or the
Korean equivalent to Bragi, Bragi translates the intent into an `ActionProposal` whose
`initiator_principal` is the operator (not Bragi) and hands it to the typed pipeline. Forseti, Var,
and Thor run their normal steps. Bragi only renders progress back to the operator. Any
implementation that lets Bragi call an executor directly is a defect.

Action re-entry fails closed unless the caller supplies an action-capable role and the semantic
route binds the target required by the ActionType. Missing or read-only roles stop before proposal
construction, and unbound targets hold as clarification rather than entering the pipeline. Proposal
sinks report accepted, deduplicated, or unavailable outcomes separately. The exact proposal sink,
operator RBAC, signed operator-request receipt checks, raw-ingress bounds, and lineage propagation are specified in
the [Agent Pantheon implementation plan](agent-pantheon-implementation.md#conversational-action-re-entry).

### 7.8 Fork override boundaries

A file, Rego, config, or runtime overlay may only tighten an existing ActionType: lower autonomy, strengthen preconditions/stop conditions or promotion gates, or reduce blast radius. Every overlay is downgrade-only and audited.
Shadow-to-enforce promotion requires a separate governed ActionType and reviewed PR after its promotion gate passes.

Role bindings (`executor`, `judge`, `approver`, `auditor`, `initiators`) and rollback contracts stay fixed. New ActionTypes belong under `rule-catalog/action-types-custom/`, not overlays. See [action-ontology.md § 7](../decisioning/action-ontology.md#7-fork-override-seams) for authoritative precedence and channels.

### 7.9 Rate limits per agent

Each agent declares `rate_limits`, defaulting to `20 proposals/minute` and `100 proposals/hour`.
Runtime enforcement uses bounded queues and emits `rate_limit_exceeded` audit evidence when overflow
occurs; the sliding-window and backlog mechanics are specified in the
[implementation plan](agent-pantheon-implementation.md#rate-limit-health-and-bounded-backlogs). Forks may configure the numbers.

## 8. LLM policy per agent

LLM invocation is a capability, not a default: all agents can use their bindings, but few do so on the hot path.

| Agent | Hot-path LLM? | Off-path LLM? | Conversational port |
|-------|--------------|---------------|---------------------|
| Odin | no | no | yes (localized, digest-verified introspection separates policy from observed state, keeps actions on the typed pipeline, and keeps prompts private) |
| Thor | no | no | yes (localized, digest-verified and cited run state plus sole-executor boundaries) |
| Forseti | yes (T2 abstain only) | no | yes (localized, digest-verified and cited judge state plus non-execution boundaries) |
| Huginn | no | no | yes (localized, digest-verified and cited ingress state plus deterministic no-LLM boundaries) |
| Heimdall | no | no | yes (localized, digest-verified and cited observer state plus deterministic no-LLM boundaries) |
| Vidar | no | no | yes (localized, digest-verified and cited recovery state plus hard-dependency fail-closed boundaries) |
| Var | no | no | yes (localized, digest-verified and cited HIL state plus current-human, default no-self-approval, exact development-profile, and public contract-model boundaries) |
| Bragi | yes (translator and diagnostic presenter only) | yes (intent-training evaluator, shadow-only) | yes (localized, digest-verified and cited translator-only routing state) |
| Saga | no | no | yes (localized, digest-verified and cited audit state plus append-only hard-dependency boundaries) |
| Mimir | no | no | yes (localized, digest-verified and cited rule state plus quality/shadow/reviewed-PR boundaries) |
| Muninn | no | no | yes (localized, digest-verified and cited temporal memory state plus freshness/authority boundaries) |
| Norns | no | yes (batch discovery) | yes (localized, digest-verified and cited pattern state plus off-path/inert-promotion boundaries) |
| Njord | no | no | yes (localized, digest-verified and cited scope-safe advisory state plus non-execution boundaries) |
| Freyr | no | no | yes (localized, digest-verified and cited resource-safe advisory state plus non-execution boundaries) |
| Loki | no | yes (adversarial generator, no default binding) | yes (localized, digest-verified and cited target-safe chaos state plus HIL/recovery boundaries) |

Every conversational port can render deterministic introspection from immutable `AgentSpec` and owned facts.
Operator conversation entry points carry the validated locale through `PantheonRuntime` and Bragi into each turn's prompt situation, falling back to English when absent or invalid.
Locale changes presentation only and cannot change an agent role, typed decision, or authority. An optional LLM narrator with RAG over `owns_code_paths` may present the same facts, never change typed decisions or the execution path.

## 9. Security and privilege-escalation monitoring

The detailed security-monitoring contract is maintained in the
[pantheon supporting appendices](README.md#security-and-privilege-escalation-monitoring).

### 9.1 Detection

See [Detection](README.md#detection).

### 9.2 Correlation and severity

See [Correlation and severity](README.md#correlation-and-severity).

### 9.3 Notification delivery

See [Notification delivery](README.md#notification-delivery).

### 9.4 Alert deduplication and rate limits

See [Alert deduplication and rate limits](README.md#alert-deduplication-and-rate-limits).

### 9.5 Legitimate escalation

See [Legitimate escalation](README.md#legitimate-escalation).

## 10. Fork customization

The allowed seams and locked role bindings are maintained in
[Fork customization](README.md#fork-customization).

## 11. Anti-patterns

The prohibited shortcuts are maintained in
[Anti-patterns](README.md#anti-patterns).

## Next steps

| To learn about | Read |
|----------------|------|
| The ActionType schema and existing action inventory | [action-ontology.md](../decisioning/action-ontology.md) |
| The unified RiskGate, executor paths, and audit block | [execution-model.md](../decisioning/execution-model.md) |
| The conversational surface that hosts Bragi | [operator-console.md](../interfaces/operator-console.md) |
| RBAC roles referenced by §9 | [user-rbac-and-identity.md](../interfaces/user-rbac-and-identity.md) |
| ChatOps channel routing referenced by §9.3 | [channels-and-notifications.md](../interfaces/channels-and-notifications.md) |
| How rules and policies feed Forseti | [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md), [rule-governance.md](../rules-and-detection/rule-governance.md) |
| Fork boundaries and DI seams | [downstream-fork-guide.md](../fork-and-sequencing/downstream-fork-guide.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/agents/agent-pantheon.md) |
