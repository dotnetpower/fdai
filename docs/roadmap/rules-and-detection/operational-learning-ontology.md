---
title: Operational Learning Ontology
---
# Operational Learning Ontology

This design turns benchmark treatments and real incident outcomes into reusable FDAI operating
knowledge. It uses case history for immutable evidence, the ontology for meaning, and the existing
rule and action catalogs for governed reuse instead of creating a benchmark-only knowledge path.

> **Authority boundary:** A benchmark pass is evidence, not permission. In the default
> observation-first profile, every learned pattern and prediction remains advisory and no
> promotion registry can enter enforcement. The governed-execution add-on may review a candidate,
> but selection alone cannot activate a rule, promote an `ActionType`, or raise autonomy.
> #343 therefore retains advisory calibration, replay, drift, cohort, and guard evidence only;
> promotion, managed effects, and rollback remain optional governed-execution scope.
> Without the add-on, forecasts, Freyr capacity arbitration, and T1 reuse of a learned pattern
> also propose no action, and Thor durably holds a settled arbitration's correlation so a later
> observed signal on it is not executed automatically, even after a restart; the
> [learned and predicted output boundary](../agents/agent-pantheon-implementation.md#learned-and-predicted-output-boundary)
> owns that gate.
>
> **Semantic authority:** [FDAI Operating Ontology](../architecture/operating-ontology.md) owns the
> shared service, objective, decision, and effect model. This document owns evidence-to-pattern learning.
>
> **Scope:** Benchmark names, customer resource names, raw logs, and model prose never become
> reusable identifiers. The reusable unit is a generic failure mechanism supported by redacted,
> content-addressed evidence.
>
> **Status (2026-12-27):** Rust has a simpler loop, and the parts below that name failure fingerprints, cohorts,
> benchmark intake, and qualification venues describe the Python version or the target. Today Muninn closes each
> case, Norns proposes a change from repeated outcomes, Mimir checks it, and a person activates it
> ([`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs), [`learn.rs`](../../../crates/core/fdai-agents/src/learn.rs)).

## Design at a glance

FDAI learns in two layers. An **operational case** is an immutable record of what was observed,
decided, attempted, verified, and rolled back. A **promoted operating pattern** is the existing
catalog relationship `Rule -> remediates -> ActionType`, accepted only after cohort analysis,
replay, shadow comparison, and the ordinary promotion gate.

![Design at a glance. The main stages are Benchmark or live incident, Saga audit evidence, Muninn operational case revision, Deterministic failure fingerprint, Norns cohort analysis, Inert RuleCandidate, Mimir replay and shadow gate, Rule catalog, ActionType catalog, T1 similarity reuse with current checks, Risk, approval, execution, and audit.](../../diagrams/generated/fdai-roadmap-rules-and-detection-operational-learning-ontology-01.en.svg)

When active, an evaluation adapter is only an evidence source. It emits the same canonical case
inputs as a production incident, then leaves the normal agent-owned learning path to decide whether
the case contributes to a candidate. The current evaluation host integration is dormant, so no
adapter supplies case-history intake today. The conversational corpus under `eval/golden-dataset/`
is regression input, not an operational case or learning authority.

The O1 compiler accepts only canonical identifiers, SHA-256 digests, booleans, and bounded counts
declared by each receipt schema. It rejects unknown fields, inconsistent action or outcome facts,
raw resource identities, benchmark names, prompts, secrets, and free-form payload authority.

## Knowledge units

### Operational case

An operational case is a `CaseHistoryRevision` with `kind: incident` or `kind: action`. It does
not require a new ontology object in the first implementation wave. Its source records contain
bounded structured facts:

- **Observation**: normalized signal codes, resource type, topology roles, evidence digests, and
  event-time cutoff.
- **Diagnosis**: deterministic finding references, grounded RCA citations, failure mechanism, and
  ambiguity or abstention reason.
- **Decision**: selected `ActionType`, rejected alternatives, verifier result, risk decision, and
  approval reference.
- **Execution**: target digest, preconditions, dry-run receipt, idempotency key, affected
  resources, and terminal receipt.
- **Effect**: expected and observed postconditions, SLO recovery, recurrence window, rollback
  result, and external validation when available.

Successful and failed treatments are both retained. A safe refusal, failed postcondition, or
successful rollback is negative evidence that prevents FDAI from repeating an unsafe action.
A success counts as reusable only when the response receipt explicitly records verified enforcement
and `rollback_succeeded: false`; missing rollback state remains insufficient evidence.

`EligibleOperationalOutcome` is the only composition contract that labels an outcome eligible for
this learning path. It binds one immutable FDAI revision and scenario set to the exact source
identity digest, event-time cutoff, Action receipt, independently observed effect receipt, Saga
audit receipt, completeness flag, synthetic status, and conflict set. Incomplete, stale,
conflicting, future-dated, or synthetic evidence labeled as live is rejected before a case event is
published.

### Failure fingerprint

The fingerprint identifies a failure class independently of the benchmark and proposed remedy. It
is SHA-256 over canonical JSON containing only:

```json
{
  "schema_version": "1.0.0",
  "resource_type": "kubernetes.service",
  "failure_mechanism": "selector_target_mismatch",
  "symptom_codes": ["endpoint_owner_mismatch", "request_route_failure"],
  "topology_roles": ["client", "service", "selected_workload"],
  "ownership_shape": ["service_selects_workload"]
}
```

Arrays are sorted and deduplicated before hashing. Resource ids, namespace names, benchmark ids,
timestamps, free-form explanations, and action names are excluded. Two environments with the same
mechanism and graph shape can therefore join one cohort without leaking either environment.

### Rule candidate

Norns compiles a cohort into the existing `RuleCandidate` object. Candidate evidence includes:

- case ids, revisions, and manifest digests;
- failure fingerprint and supported resource types;
- success, no-op, refusal, rollback, and recurrence counts;
- the proposed signal predicates and causal graph requirements;
- the proposed existing or new `ActionType` reference;
- at most 100 immutable cases, 64 digest refs per case, and 256 aggregate digest refs;
- confidence bounds, known exclusions, and unresolved conflicts.

Each candidate also carries the pinned FDAI revision, scenario-set version, and one review record
per immutable case. Norns checks completeness, freshness, source classification, conflicts, and
duplicate revisions before publication. Mimir independently parses the same records and rejects a
missing, stale, conflicting, synthetic-live, duplicate, release-mismatched, or digest-substituted
candidate before compiling the inert review package.

Typed learning handlers are serialized per Norns instance. The pending proposal queue is bounded at
5,000 entries; saturation first retries a drain and then backpressures the transport without changing
the new signal's learner state. Runtime composition can replace the deterministic
`OperatingPatternCompiler` through its constructor seam.

One successful benchmark case cannot produce a promotable candidate. The initial gate requires at
least one successful treatment, one negative or control case, deterministic replay, and no policy
escape. Action promotion still uses the stricter sample and observation requirements declared by
the `ActionType`.

### Promoted operating pattern

A promoted pattern uses existing catalog objects and links:

- `Rule -> triggered_by -> SignalType` selects relevant observations.
- `Rule -> applies_to -> ResourceType` narrows compatible targets.
- `Rule -> remediates -> ActionType` names the governed response.
- `ActionType` supplies preconditions, stop conditions, blast radius, rollback, tier ceilings, and
  the shadow promotion gate.

No separate benchmark rule format or learned-action executor is introduced. If an implementation
cannot express a required query with these links, it must first add a failing ontology query test.
Only then may a focused `ObjectType` or `LinkType` extension be proposed.

Publishing a candidate or draft review package grants no authority. Observation-first deployments
retain review, replay, calibration, prediction-outcome, and drift evidence without constructing an
enforcing registry. Only an explicitly selected and otherwise authorized governed-execution
add-on can ask an independent reviewer to approve the exact candidate, package, deterministic
replay digests, FDAI revision, scenario set, and O7 evidence digest. Restart revalidates the same
attribution; a duplicate is a no-op, and rollback or demotion returns the registry to shadow.

### Pattern is one layer, not two

Exact reviewed-replay preparation now binds candidate, package, both replay results, immutable
case revisions, scope and purpose inside the O7 subject. Independent batch and review admissions
are distinct. The admitted batch is independently evaluated against the current ActionType, and
all supplied receipt metrics must match. Source availability is checked after I/O against current
authoritative metadata, with proof expiry bounded by source deletion deadlines. Legacy measurement
and enforcement records remain readable and demotable; renewing an admission never changes the
immutable measured subject. Unbound production proof providers keep this path unavailable.

Default-off baseline-library T1 eligibility comparison records the baseline and a bounded challenger without
changing actual selection. This is not qualified retained Pattern-to-T1 enrollment, a new executor,
or evidence of improved operational recovery.

An optional retained-pattern source now supplies a separate read-through comparison after the
baseline finishes. It uses the existing principal-authorized `OperatingPatternQuery`, current
positive-case lineage, a registered-action resolver and independently supplied current measured
statistics. It never derives a success probability from the Pattern's positive/negative counts.
Missing request, action parameters/schema, statistics, current source or admission holds the
candidate. A one-positive/one-negative cohort remains a draft, not operational proof.

The source writes neither a baseline index nor copied case bodies/vectors. Every query and final
cohort recheck use the current retained projection, so source deletion or replacement cannot leave
a durable shadow copy eligible after restart. The same total T1 deadline and global denials remain
authoritative. Optional host DI and comparison enablement are required; default-off adds no source
I/O. The existing audit stores only bounded digest/count summaries with false execution, promotion
and operational-proof flags. Focused stored-admission fixtures verify wiring, not live qualification.

Sequential rereads do not make those independent sources coherent. Final eligibility therefore
requires an exact whole-tuple `DecisionEvidenceAdmission` from `RetainedPatternFinalQualifier`
(`retained-pattern-final-qualification`) covering source versions, statistics, read authorization,
action/context and current-reuse admission through acceptance (`PostgresCoherentPatternFinalQualifier`
binds this in the isolated validation database). Missing qualification holds the comparison.

### Local closed-owner qualification

`LocalPostgresPatternBackend` provides an explicit isolated-LOCAL validation composition, not a
runtime bootstrap. Its owner keeps artifacts, case metadata/projections, measurements, permissions,
current policy/reuse facts, registered actions and independently retained read/reuse admissions
in the same owning PostgreSQL `state_kv` store. This is not a copy of external production sources.

The leased qualifier locks only the exact dependency rows with `FOR SHARE`, recomputes the tuple
under that transaction, and keeps the source-owner protection through positive comparison
construction. Normal source UPDATE/DELETE operations block until lease release. Admission and
source expiry bound acceptance; cancellation, deadline, lease-exit failure and released-lease
reuse withhold the result. No new permission, successful observation or final proof is fabricated.

The backend requires explicit LOCAL venue, a numeric loopback address and the isolated validation
database port. Runtime-database and deployed targets are rejected. It uses existing tables and
source-owned retention without a new product schema or ledger. Independent observed facts and
valid read/reuse admissions must be populated before optional host DI can compare a candidate.
External IdP, Inventory, Blob and production coherence remain unqualified by this local backend.

### Original authorization and evaluation limits

An effect correction can replace an observation, including withdrawing it as unknown, but cannot
change the original `decision` or `execution_mode`. The complete revision-chain reader rejects
such substitutions before rebuild, current-source qualification or frozen-prediction scoring.
No-effect workflow terminals also retain the original authorization independently of their
unscorable effect label. Neither permission nor refusal is an observed recovery or technical failure.

The standard [`control_loop.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/runtime/control_loop.py) binds the baseline Pattern library and current-reuse
verifier, not a retained-Pattern source or coherent external qualifier. Operator authentication
receipts, registered catalog actions, inventory facts, independently admitted evidence and case
artifacts have existing owners, but their existence is not a deployed whole-tuple binding.
Do not copy those facts into the LOCAL owner and describe that copy as protection of their sources.
The [follow-up source map and hardening evidence](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/internals/operational-learning-hardening-20261017.md#authorization-provenance-follow-up)
records the verified connections and remaining gaps.

The pure frozen-prediction evaluator reports scalar absolute error, interval coverage and
independent-key exclusions. [`qualification_evaluation.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/services/core-control-plane/src/fdai/core/operational_learning/qualification_evaluation.py) pins
`QualificationVenueSelection` and `PredeclaredLearningEvaluationGates` to SLO and safety-budget
revisions, deduplicates retries/replays and shared incident/common-cause groups across baseline and
challenger arms, qualifies frozen predictor/observer provenance while preserving `unknown` outcomes,
and reports recovery, recurrence, rollback/side effects, abstention/coverage, calibration, sample
counts, and 95% Wilson intervals separately. Unexecuted candidates have no outcome; without
propensity/overlap evidence, `policy_effect_claimed` stays `False`. Changing a subsequent shadow
prediction proves consumption, not better recovery.

`PANTHEON_SPECS` once assigned Norns a `PatternObservation` while the catalog named the same record
`Pattern`. The two names described one inert compiled cohort record, not a raw observation and a
reviewed generalization, because no code performs the review that a second layer would require. The
spec, the topic, and every table now use `Pattern`.

- [`OperatingPatternCompiler.compile()`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/operational_learning/patterns.rs)
  applies mechanical predicates only: one shared failure fingerprint, resource type, and action
  type, at least one reusable and one negative sealed case, no repeated immutable case reference,
  and bounded evidence. Nothing reviews or generalizes its `OperatingPatternCandidate` output.
- Review happens later, at Mimir, on a `Rule`. Calling a pattern record reviewed asserts a step
  that no code performs.
- Scoped candidates retain `case_scope` across Norns publication, and the catalog digest binds
  both access scope and purpose. Mimir rechecks each current source revision before acceptance
  and package publication; source loss, correction, or cross-scope substitution blocks review.
- Norns publishes the inert record identity on `object.pattern` through the same consensus and
  rate-limited candidate queue, while `to_rule_candidate_mapping()` still carries the candidate
  to Mimir on `object.rule-candidate`.
- Muninn consumes `object.pattern`, recompiles the pattern from its scope-, purpose-, action-,
  release-, scenario-, and source-partitioned durable cohort, verifies current sealed case artifacts,
  and persists the immutable pattern. Reads repeat case revision and artifact checks; a removed
  artifact or substituted candidate makes the record ineligible. Saga audits the retention snapshot.
  This closes inert publication and retention, not rule promotion or a new ontology relationship.

Derived records now use the source-deletion-fenced case projection store. Muninn's retention tick
removes copied cohort, snapshot, pattern, and emission bodies before final source tombstoning;
concurrent writes revalidate source eligibility after CAS contention. See the
[completion and deletion contract](prediction-learning-and-case-history.md#completion-design)
for layout bounds and remaining legacy, broker, and downstream deletion requirements.

Deletion and review age are evaluated at the reading agent's clock. Tests of these paths therefore
give Muninn, Norns, Mimir, and the catalog compiler one fixed clock inside the fixture cases'
retention and review windows, so no test result depends on the date the tests run.

This is why `learned_as` (`ObservedOutcome -> Pattern`) has no producible endpoint pair. A cohort
cites sealed cases as `case-history:<case_id>:<revision>:<manifest_digest>` and never receives an
`ObservedOutcome` identity, so the edge could only be fabricated. If it is ever declared it stays a
reviewed learning projection and MUST NOT create a path from a learned record to an active catalog
entry or threshold; promotion remains the authority of the independently reviewed registry.

### Why Forecast and Pattern are declared

Both types were banded on the console before the catalog declared them, so the availability filter
dropped them without a signal. Both are declared now because each already has a fixed-pantheon
owner and a producing mechanism: Heimdall produces `Forecast` in
[`forecast.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/detection/forecast.rs), and Norns
produces `Pattern` in `OperatingPatternCompiler`. Deleting them from the bands would have hidden
implemented behavior instead of correcting an overclaim. Neither declaration adds a link type,
projection, instance path, or authority, and `predicts_breach_of` and `learned_as` stay undeclared
because neither endpoint pair is producible.

### Retired relationship plans

Two relationships that earlier revisions of the
[relationship contract](../architecture/operating-ontology.md#relationship-contract) listed as
contract rows are retired, not declared. Their ObjectTypes remain available for semantic queries,
but FDAI does not keep an active plan to create these links.

| Relationship | Intended endpoints | Retirement decision |
|--------------|--------------------|---------------------|
| `predicts_breach_of` | Forecast -> Objective | Retired because `ForecastFinding` carries no objective identity and `Objective` is a conceptual union. A writer would have to invent the target endpoint. |
| `learned_as` | ObservedOutcome -> Pattern | Retired because a cohort cites sealed case-history revisions and never receives an `ObservedOutcome` identity. A writer would have to invent the source endpoint. |

Both names stay absent from the active LinkType catalog. Reintroducing either plan requires a new
reviewed design with authoritative endpoint producers, an exact release policy, and a competency
question. It is not residual work for the current learning runtime.

## Agent ownership

| Agent | Responsibility |
|-------|----------------|
| Huginn | Normalize benchmark and production observations into the same event vocabulary. |
| Heimdall | Gather bounded evidence and close expected-versus-observed effects. |
| Saga | Append decisions, attempts, postconditions, and rollback evidence. |
| Muninn | Seal access-scoped operational case revisions and index their metadata. |
| Norns | Build balanced cohorts and emit inert `RuleCandidate` objects. |
| Mimir | Replay candidates, compare active and challenger behavior in shadow, and govern promotion or demotion. |
| Forseti | Judge the current case and any candidate response through the normal quality and policy gates. |
| Var | Record independent human approval when the resolved ceiling requires it. |
| Thor | Execute only a currently eligible promoted action. |
| Vidar | Apply the declared rollback and publish its observed outcome. |

All collaboration uses typed event-bus topics. Case materialization and learning stay off the hot
path: a delayed learner cannot block detection, mitigation, rollback, or unrelated incidents.
If the case-history materializer is missing, Muninn reports degraded forecast-learning state
instead of silently stopping the chain. Muninn's operational outbox recovers pending rows at
startup before it accepts new materialization work, so retryable forecast outcomes keep their
lineage until case-history intake resumes.

## Intake from benchmarks

An evaluation result is eligible for case-history intake only when it carries:

1. stable scenario and attempt identity digests;
2. bounded agent-visible evidence captured before the decision;
3. grounded diagnosis and cited rule or evidence references;
4. the proposed action and verifier/risk/approval decisions;
5. a dry-run or explicit no-mutation receipt;
6. observed postconditions and external validation;
7. rollback evidence when mutation or convergence failed.

The adapter maps these fields to ordinary case source records. Hidden oracle text, judge expected
answers, benchmark implementation details, and raw credentials are rejected. A benchmark score is
stored as external validation, never as the root-cause label or promotion decision.

## Operational target absorption

A benchmark pass and an FDAI capability are separate states. FDAI records these states explicitly:

- **`benchmark_passed`** means the external diagnosis and mitigation checks accepted one attempt.
- **`operationalized`** means normal FDAI agents can collect the evidence and propose or execute the
  governed action without importing the benchmark package or starting an evaluation session.
- **`azure_validated`** means the same operational path passed a non-production drill against the
  applicable Azure resource, including its provider identity, postcondition, rollback, and audit
  receipts.

A passed treatment may enter case history as evidence, but it cannot count as a reusable treatment,
candidate success, or FDAI capability until it is operationalized. Because Azure is the implemented
provider, completion also requires `azure_validated`. Each operational case records the target
profile, canonical resource types, evidence capability ids, action type ids, owning agents,
operational provider references, proof references, and any unsupported surface.

| Target profile | Required operational proof |
|----------------|----------------------------|
| Kubernetes | The normal Heimdall and ControlLoop path uses the same bounded Kubernetes API evidence and governed action adapters. A non-production AKS drill proves the complete diagnosis, approval, dry-run, mutation, postcondition, rollback, audit, and restart-replay path. |
| AKS-integrated Kubernetes | The Kubernetes proof above is combined with relevant Azure management-plane evidence for node pools, scale sets, networking, identity, load balancing, storage, or control-plane health. Azure Resource Graph supplies topology, Activity Log supplies change evidence, and Azure Monitor or managed Prometheus supplies telemetry as applicable. |
| Azure resource | The failure fingerprint uses a canonical `ResourceType`; the injected `Inventory` provider supplies topology; Azure Monitor, Activity Log, policy, cost, or service-health adapters supply current evidence; and a governed Azure action provider supplies dry-run, execution, postcondition, and rollback receipts. |

An unavailable Azure adapter is recorded as an unsupported surface. It never becomes an implicit
success, a synthetic fixture presented as live evidence, or a reason to add benchmark-only logic.
Portable Kubernetes behavior remains cloud-provider-neutral in the core, while AKS and other Azure
bindings stay in delivery and composition.

## Runtime reuse

T1 retrieves prior cases by deterministic filters before similarity ranking:

1. match resource type, failure mechanism, and required topology roles;
2. reject stale evidence, censored outcomes, unresolved rollbacks, and policy escapes;
3. rank the remaining case cards by symptom and graph similarity;
4. reconstruct the candidate `ActionType` reference, not historical raw parameters;
5. gather current evidence and re-evaluate every precondition, target identity, blast radius, and
   policy decision;
6. hold for review when the current graph differs or evidence is insufficient.

The current-reuse admission binds the full event, exact parameters, action signature, rule, and
immutable case. The Azure adapter requests that independent admission from the configured provider;
Core checks it against the decision clock after I/O, not the historical observation clock. Expiry is
exclusive. A five-second default total deadline covers embedding, retrieval, and verification;
timeout holds for review, while caller cancellation propagates without a completed decision.

Historical success raises retrieval relevance only. It never bypasses the verifier, risk gate,
human approval, dry-run, resource lock, idempotency, postcondition, rollback, or audit path.

## Delivery plan

| Wave | Change | Exit criteria |
|------|--------|---------------|
| O0 - Contract fixtures | Implemented: canonical operational-case and failure-fingerprint models plus fixtures. | Two differently named environments produce the same fingerprint; mechanism or topology changes produce a different fingerprint. |
| O1 - Case projection | Implemented: immutable input, allowlisted receipt compilation, projection, artifact-first writer intake, generic metadata persistence, and revision backfill. | Canonical digest, redaction, byte ceiling, duplicate delivery, negative-outcome, StateStore, PostgreSQL, and legacy forecast compatibility tests pass. No adapter writes a rule or action catalog. |
| O2 - Cohort compiler | Implemented: Huginn carries strict operational-case events; Muninn seals and stores bounded fingerprint cohorts; Norns emits existing inert `RuleCandidate` mappings through consensus and rate limits. | Differently named cases with one fingerprint join; another mechanism does not; success-only and raw `ResponseOutcome` evidence are held; balanced evidence emits once with immutable revision citations. |
| O3 - Catalog compilation | Implemented through an optional protected AKS one-shot: frozen cases enter Huginn, Muninn seals them, Norns emits the inert candidate, Mimir compiles and publishes one content-addressed draft review, and Saga seals the event chain. The private GitHub App publisher independently reads the exact open draft, labels, head commit and review document, base, merge and auto-merge state. | Failed or conflicting receipts quarantine the candidate. Concurrent retry publishes once, unresolved capacity backpressures without eviction, and no review package grants activation, merge, promotion, or managed-resource mutation authority. |
| O4 - T1 reuse | Core and persistence implemented: T1 stores immutable operational-case context, accepts an injected current-evidence verifier, and rechecks failure fingerprint, resource type, topology role, graph, owner, preconditions, identity, blast radius, policy, dry-run, idempotency, and rollback state. Signatures bind canonical parameters plus the full case context. Concrete Kubernetes and Azure collectors are O5/O6 bindings. | Missing verifier or evidence, stale or changed context, and any failed safety check always holds for review without mutation. Azure evaluates bounded cache age against the evaluation clock while allowing a recent cache observed just before event ingestion. Legacy incident patterns retain their existing behavior. |
| O5 - AKS delivery | Implemented and live-validated in non-production: existing Kubernetes and Azure read seams feed current reuse, temporal causality, and Dynamic requests. A one-pod invalid-image fault used server dry-run, an isolated namespace, and a 45-second observation window. | Kubernetes reported `ErrImagePull` and `ImagePullBackOff`; Azure Monitor reported the pod `Pending`; Log Analytics retained pull-failure and terminating evidence; Activity Log retained cluster lifecycle. Namespace deletion completed rollback and the one-node cluster returned to `Stopped` / `Succeeded`. Production remained unavailable. |
| O6 - Azure resource absorption | Implemented: strict promoted-inventory snapshots plus configured Azure metrics provide generic current-reuse, causal, and Dynamic evidence bindings for Kubernetes and non-Kubernetes resource types. | A read-only non-production Container App drill observed one healthy active revision, one replica, zero restarts, and unchanged pre/post state with no administrative write. Unit evidence proves policy/precondition/dry-run fail-closed behavior, ontology projection, bounded queries, and deterministic restart replay without benchmark imports. |
| O7 - Promotion measurement | Core implemented: immutable FDAI revision, ActionType digest, scenario case, authoritative measurement unit, latest correction, and the exact threshold-policy digest join frozen benchmark and live-shadow cohorts. Corrections cannot change cohort, case, observation time, or causal lineage. The audited idempotent runner measures separate Wilson 95% cohort bounds, distinct live days, executed-action rollback and complete recurrence windows, zero escapes, verified causal receipts, and Dynamic review rate. A closed causal receipt is eligible only with confirmed closure. Deployment binds the evidence source and receipt/unit verifiers. | Raw scalar metrics cannot promote. The content-addressed promotion decision digest composes the evidence and policy digests; review, receipt storage, direct promotion requests, durable enforcement, and restart readback all bind that identity. Changing a threshold requires a new reviewed receipt. Failed evaluation audit does not suppress a later successful receipt, repeated receipts preserve the original promotion time, and persisted enforcement is reverified after restart. A separate review is eligible only when every per-action gate passes. Current drills prove bindings but not the required action-specific days and confidence sample size, so promotion remains held. |

O0 through O4 are cloud-provider-neutral. O5 and O6 supply Azure evidence bindings without
changing the learned pattern or control-loop authority model.

The deployed O3 trigger remains evidence-only. It accepts a reviewed private GitHub App profile,
rejects static tokens and in-memory transport or audit, and publishes frozen operational cases
through the same typed agent topics used by the running Pantheon. The managed host starts the
suspended template only after application and inventory closure, retains a content-addressed claim,
and records success only after durable Saga chain verification plus independent draft-PR readback.
Generated Rule IDs retain the `learned.operational.` namespace with a 24-hex suffix so the exact
`rule:<id>` label fits GitHub's 50-character bound; any exact rule or action label above that bound fails closed.

## Initial implementation slice

The O0 through O2 batches implemented these foundations in Python. They aren't in Rust:

1. `OperationalCaseProjection` and `FailureFingerprint` are pure immutable models;
2. canonical identifiers, sorted and deduplicated graph descriptors, and schema version form the
  only fingerprint input;
3. sealed case revision identity and evidence references form the immutable learning projection;
4. tests prove environment-name and input-order independence plus mechanism and topology
   sensitivity;
5. strict receipt schemas compile bounded standard facts into immutable `CaseSourceRecord` values;
6. `CaseHistoryMaterializer` seals action and incident cases with duplicate-delivery idempotency,
   append-only source continuity, retention, legal hold, and negative outcomes preserved.
7. Huginn can carry the bounded strict input as `case_history.operational_case.v1`; unknown fields
  or invalid producers are held closed by Muninn.
8. Huginn and Muninn use the failure fingerprint as the event and context correlation partition;
  Muninn stores at most 100 immutable cases per fingerprint and publishes case identity, revision,
  manifest digest, classification, and digest evidence on `object.context-index`.
9. Norns requires one fingerprint and ActionType plus verified success and negative/control
  evidence, deduplicates by pattern digest, and emits only an inert mapping through consensus and
  proposal rate limits. Raw `ResponseOutcome` telemetry cannot create a candidate.

## Norns consensus and catalog boundary

Norns closes the Saga-to-learning loop without mutating a catalog or threshold. Every output is an
inert `RuleCandidate` that requires three deterministic internal perspectives before publication:

| Perspective | Bounded check |
|-------------|---------------|
| Urd | Historical evidence is grounded. |
| Verdandi | The current candidate contract and Norns ownership are valid. |
| Skuld | The proposal does not raise autonomy or enter enforcement. |

These perspectives are not agents or bus principals. Norns remains the sole writer. `3/3`
agreement emits one bounded `norns_consensus`; disagreement retains an aggregate hold without
free-form reasoning. Deterministic candidate sources include repeated fingerprints, rollback-rate
adjustment, overrides or approval rejections, retirement, and optional scenario gaps.
They also include independently reproduced semantic retrieval gaps with an exact versioned target
Rule. Those candidates are persisted before publication and carry no promotion authority.

Trajectory intake accepts reviewed aggregates only. Muninn seals strict operational cases and
publishes bounded failure-fingerprint cohorts. Norns rejects cohorts over 100 cases before
materialization and requires one fingerprint, one ActionType, balanced success and negative
evidence, immutable revisions, and stable correlation and idempotency keys. It emits only into its
bounded 5,000-entry pending queue. Mimir serializes review, quarantines failed receipts, applies
backpressure, and compacts after idempotent PR publication. Reviewed catalog PR and reload remain
the only activation path; Saga seals review outcomes from Mimir-owned `object.rule` events.

## Verification matrix

| Concern | Required proof |
|---------|----------------|
| Generalization | Same mechanism and graph shape across synthetic environments produce one fingerprint. |
| Non-leakage | Customer ids, benchmark ids, raw logs, prompts, and expected answers cannot enter fingerprint or case metadata. |
| Completeness | Every mutable attempt records preconditions, dry-run, terminal receipt, postconditions, and rollback state. |
| Negative learning | Failed, refused, rolled-back, and recurrence cases reduce or block candidate eligibility. |
| Agent ownership | Only Muninn seals cases, Norns proposes candidates, Mimir governs catalog growth, and Thor executes. |
| Determinism | Input order does not change canonical bytes or fingerprint; evidence mutation does. |
| Safety | Historical reuse cannot bypass current verifier, policy, risk, approval, lock, idempotency, or rollback checks. |
| Benchmark parity | Evaluation adapters emit standard case inputs and contain no candidate compiler or learned executor. |
| Deployment parity | Local drills and AKS use the same projection, fingerprint, candidate, and action contracts. |
| AKS parity | Every Kubernetes treatment passes the same end-to-end path on non-production AKS; integrated faults include both Kubernetes API and Azure management-plane evidence. |
| Azure absorption | Every non-Kubernetes treatment names a canonical resource type, Azure evidence provider, agent owner, governed action provider or explicit no-mutation outcome, and non-production proof. |
| Coverage honesty | Missing provider coverage remains an explicit unsupported surface and cannot satisfy `operationalized` or `azure_validated`. |

## O7 evidence deployment contract

The O7 job consumes reviewed evidence; it does not collect or manufacture live observations. A
deployment packages the digest-only JSON files in its pinned runtime image or exposes them through
a protected read-only mount. The configured evidence root is absolute inside the container, while
the manifest and every batch path are relative and remain inside that root. Symlinks, non-regular
files, path escapes, oversized files, digest mismatches, unknown fields, and unverified causal or
measurement-unit references fail closed.

The manifest uses `schema_version: 1.0.0` and contains exactly these fields:

- `batches`: one entry per ActionType with `action_type_name`, relative `path`, and the expected
  canonical `content_digest`;
- `causal_receipt_digests`: the complete allowlist of causal receipt SHA-256 digests; and
- `unit_evidence_refs`: a mapping from canonical measurement-unit id to its exact evidence digest
  set.

Each batch binds the full FDAI revision, scenario-set version, ActionType name, version, and digest,
seal time, and bounded records. A record carries a canonical scenario case, cohort, observation
time, execution and rollback facts, recurrence-window state, causal receipt, Dynamic review state,
and unique evidence digests. Corrections can raise `audit_sequence` only for the same measurement
unit and cannot change cohort, case, observation time, or causal lineage.

Terraform creates the Container Apps Job only when
`operational_promotion_measurement_enabled=true`. The deployment also supplies a full immutable
`operational_promotion_measurement_revision`, an absolute
`operational_promotion_evidence_root`, and a relative `operational_promotion_manifest`. The job
reuses the existing managed identity and Key Vault-backed StateStore DSN. It measures and stores
receipts only; it has no catalog, promotion-registry, or executor authority.
## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/operational-learning-ontology.md) |
| Shared service, objective, decision, and effect semantics | [FDAI Operating Ontology](../architecture/operating-ontology.md) |
| Immutable case revisions and governed analysis | [Prediction learning and case history](prediction-learning-and-case-history.md) |
| Action safety and promotion fields | [Action ontology](../decisioning/action-ontology.md) |
| External harness authority boundaries | [Benchmark adapters](../interfaces/benchmark-adapters.md) |
| Rule candidate and promotion governance | [Rule governance](rule-governance.md) |
| Reviewed trajectory intake | [Governed trajectory datasets](../interfaces/governed-trajectory-datasets.md) |
