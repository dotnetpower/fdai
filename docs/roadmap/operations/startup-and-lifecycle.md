---
title: Startup and Lifecycle
---
# Startup and Lifecycle

How FDAI **starts from cold and reaches steady state** on a freshly provisioned Azure
subscription. Answers: when does the system "start"? What is in the catalog on day zero?
When does the autonomous discovery loop begin? How is the shadow → enforce lifecycle
sequenced?

Complements [deploy-and-onboard.md](../deployment/deploy-and-onboard.md) (which handles provisioning) and
[operating-and-verification.md](operating-and-verification.md) (which handles ongoing
observation). Design invariants come from
[architecture.instructions.md](../../../.github/instructions/architecture.instructions.md).

Azure focus: non-Azure providers are TBD (see
[FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)).
Timeline suggestions below are directional, not hard rules; **the gates are hard**.

> **Implementation status**: The current reference Terraform deploys one `core` container with
> `min_replicas = 1` and no KEDA scaling rule. Protected deployment runs the model resolver and a
> proposal-only weekly lifecycle reconciler. The collector job has a configurable deployment
> schedule, and discovery activation is a fail-closed runtime decision. The Human approval callback
> bootstrap is implemented with deterministic local evidence; governed deployment evidence remains
> separate.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Startup readiness orchestration | implemented | [`runtime/readiness.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/readiness.rs), [`runtime/bootstrap_incidents.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/bootstrap_incidents.rs), [`core/readiness/coordinator.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/readiness/coordinator.rs), and focused readiness tests | The coordinator derives one evidence lifetime and refresh lead from the full-pass and per-probe budgets. Runtime refresh is bounded, closes processing at exact expiry, and supplies Thor's live fail-closed authority ceiling. PostgreSQL state rehydration remains process-critical, while durable A2 notification replay remains isolated. |
| T2 cross-check startup proof reuse | validated | [`delivery/startup_model_probe.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/startup_model_probe.rs), [`t2_startup_proof_evidence.py`](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/deployment/azure/t2_startup_proof_evidence.py), focused startup-proof tests, and protected run `34716676916` | The exact deployed process sampled its one candidate twice and reused that proof 17 times with zero additional T2 invocations. The schema-valid, self-digested receipt retains token and cost totals without prompts, deployment names, endpoints, tenant values, or customer data. The overall readiness decision remained `degraded` and the receipt grants no execution authority. |
| Collector scheduling and governed discovery activation | in-progress | [`rule_watcher_job.tf`](../../../infra/modules/compute/container-apps/rule_watcher_job.tf), [`rule_collector_job_cli.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/rule_collector_job_cli.rs), [`core/readiness/discovery_activation.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/core/fdai-domain-core/src/migrated/readiness/discovery_activation.rs), [`runtime/discovery_activation.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/discovery_activation.rs), and focused collector, activation, Norns, runtime, and infrastructure tests | The root Terraform stack has no runner for the collector Job, so `rule_watcher_cron_expression` accepts only an empty value. The Job design uses the non-effect inventory identity and records only validated provenance receipts. Runtime composition closes Norns publication until policy and every current prerequisite pass. |
| Human approval bootstrap | implemented | `fdai_operator_service/families/iam/hil_callback*.py`; `scripts/operations/run-hil-bootstrap-canary.py`; focused Operator callback, PostgreSQL, Kafka, workflow, governance, and canary tests | Teams callbacks require an API-audience Entra token issued to the configured approval bot, a mapped actor, and the configured group-connected team/channel audience. Slack A1 can operate independently with its workspace and Entra map. Signed time anchors `decided_at`; exact retries preserve first audit timestamps; workflow approvals require bounded expiry; and Operator closes delivery only after broker acceptance. |
| Bootstrap and lifecycle automation | in-progress | [`llm_resolver_cli.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/llm_resolver_cli.rs), `.github/workflows/deploy-dev.yml`, `.github/workflows/model-lifecycle-reconcile.yml`, and focused lifecycle tests | Protected model resolution, proposal-only reconciliation, collector scheduling, governed discovery activation, and the local Human approval bootstrap are implemented. Governed runtime receipts remain separate. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-12 | validated | Retained governed deployed-runtime evidence for process-local T2 startup-proof reuse. One candidate used two initial samples, reached 17 reuses with fresh first and latest expiry observations, and emitted zero additional invocations after sampling. The overall readiness decision remained `degraded`, and the receipt grants no execution authority. | Source `e6b1628d39b66d2f375a817116e079a64919529a`; required CI `34715732135`; supply chain `34716025192`; protected plan/apply `34716244950`/`34716402920`; evidence workflow `34716676916`; artifact `t2-startup-proof-evidence-e6b1628d39b66d2f375a817116e079a64919529a`; evidence digest `sha256:2b0810f6d8327f342b2d83ea22aefdb8c75fc912f77ff856807ced5a1f3697aa`. | Record the final focused and documentation validation in issue #90, then close only that issue's completed scope. Other lifecycle runtime receipts remain independently open below. |
| 2026-09-12 | implemented | Required distinct first and latest reuse expiry observations, bounded each PostgreSQL evidence query, and reverified the same healthy Core revision, source, image, and replica after capture before retaining the receipt. | `current change`; focused startup probe, evidence builder, protected workflow, CI contract, Ruff, and strict mypy checks. | Publish the hardened revision, run the protected live evidence workflow, and retain its schema-valid receipt before closing issue #90. |
| 2026-09-12 | implemented | Added process-bound identity and timing to successful T2 startup proofs, plus a protected read-only workflow that requires one healthy Core revision and replica before joining the latest readiness report to durable invocation and cost meters. | `current change`; `t2-startup-proof-evidence.yml`, its closed JSON Schema, and focused startup probe, evidence builder, workflow, Ruff, and strict mypy checks. | Run the workflow against a fresh pinned Core revision, retain its sanitized receipt, and record final repository validation before closing issue #90. |
| 2026-09-06 | implemented | Closed guarded processing before the minimum refresh delay when the refresh loop observes already-expired evidence, and made the expiry test wait for the guarded operation explicitly. | `current change`; focused readiness tests and the changed-range regression gate. | Retain deployed degraded-shadow expiry evidence separately. |
| 2026-08-13 | implemented | Reused each successful T2 cross-check startup proof for later process-local readiness refreshes instead of resampling every five minutes. Failed and concurrent attempts remain retry-safe. | Current change in `startup_model_probe.py` and `test_startup_probe.py`; focused startup probe tests: `18 passed`. | Capture governed deployed-runtime metering evidence and complete the broader lifecycle workflows below. |
| 2026-08-19 | implemented | Ran deterministic live model resolution before protected Terraform planning, sealed its exact manifests and digests through apply, and added a weekly provider-failure-abstaining draft-PR reconciler. | `current change`; focused lifecycle, protected-plan verifier, Operator narrator, Terraform, and CI security contracts. | Retain a governed reconciler run and complete the independent collector and Human approval workflows. |
| 2026-08-19 | implemented | Scheduled the verified collector through a configurable Container Apps Job and bound a default-off discovery activation reducer to Norns' inert candidate publication boundary. Missing, stale, failed, duplicate, or unavailable evidence closes the gate with sanitized reason codes; policy disablement never changes the catalog. | `current change`; focused readiness activation, collector Job/CLI, runtime settings, collection/watcher, Norns, bootstrap, and infrastructure checks. | Retain governed collector and activation-transition receipts; complete the independent Human approval workflow. |
| 2026-08-25 | implemented | Split PostgreSQL state reachability from full audit-chain verification after a growing deployed chain exceeded the bounded startup probe. State access and audit append still block process readiness; an incomplete chain proof forces `autonomous-action` to `shadow`, while a confirmed mismatch blocks readiness. | `current change`; startup probe, reducer, runtime composition, and focused readiness tests: `43 passed`; Ruff and bilingual documentation checks passed. | Retain a healthy deployed Core receipt with the large audit chain and prove one durable metering write before model capacity changes. |
| 2026-08-25 | implemented | Moved durable A2 incident notification replay out of the readiness-critical bootstrap sequence after two protected revisions stalled behind an unavailable notification route. Incident state still rehydrates before readiness; the isolated worker preserves sent checkpoints, retries transient delivery failures, and cannot grant authority. | Failed protected apply `32833058288`; `current change`; focused bootstrap tests passed 59 cases and strict mypy passed. | Build and deploy the exact repaired Core image, then retain healthy startup, replay, and peer-isolation evidence. |
| 2026-08-25 | implemented | Added a five-minute process-local cooldown after an incomplete full audit-chain proof. A timeout or cancellation now lowers autonomous authority without immediately starting another historical scan; a confirmed mismatch remains blocking and a later bounded retry can still recover. | Failed protected apply `32846624686`; PostgreSQL CPU stayed between 98.5 and 100 percent during the readiness window; `current change`; focused startup probe tests. | Deploy the bounded retry behavior and retain a healthy or degraded-shadow Core receipt before metering validation. |
| 2026-08-25 | implemented | Started periodic readiness refresh before the earliest evidence expiry and extended coordinator-generated failure evidence through the current and next bounded pass. A refresh that reaches the original expiry still closes guarded processing, so availability improves without accepting stale evidence or raising authority. | Failed protected apply `32846624686`; deployed report showed `degraded`, `postgres.state=passed`, and an expired audit timeout while the replica remained live; `current change`; focused coordinator and runtime timing tests. | Deploy the exact repaired Core image and retain a healthy or degraded-shadow revision plus peer-isolation evidence. |
| 2026-08-25 | implemented | Unified built-in probe and coordinator-failure lifetimes under the startup budget, added a minimum refresh delay and bounded transient retry, and made expiry transitions visible through sanitized probe ids. Thor now reads the live ceiling before a new automatic dispatch and again after Human approval, so a degraded or stale report cannot retain enforcement from startup. | `current change`; focused readiness, probe, Thor durable, and bootstrap checks passed 94 cases; strict mypy, Ruff, Pantheon layout, and agent import gates passed. | Deploy the exact repaired Core image and retain degraded-shadow dispatch, expiry recovery, and peer-isolation evidence. |
| 2026-08-31 | implemented | Completed the local Human approval bootstrap. Operator uses separate Teams team/channel slots, validates Teams SSO OBO and independently configured Slack authority, binds decisions to original context and signed time, preserves first audit timestamps, recovers proposal-first persistence, and publishes from a durable outbox before marking broker delivery. Workflow approval slots now carry bounded callback context and reject missing timeouts. | `current change`; focused callback, PostgreSQL IAM, Kafka, composition, workflow, governance, and canary checks; `uv run python scripts/operations/run-hil-bootstrap-canary.py` returns Teams accepted, Slack rejected, timeout fail-closed, six audit phases, zero retained records, and zero live network calls. | Retain a governed deployed Teams callback, broker-acceptance receipt, and trusted governance-App receipt before claiming runtime validation. |
| 2026-08-31 | implemented | Closed the human approval delivery loop. A Teams card click now reaches an Operator Bot activity receiver that verifies the Bot Framework service token, the configured tenant, team, and channel, and a delegated OBO actor token before the shared decision service runs. Operator additionally owns a lease-fenced replay worker in its application lifecycle, so a broker failure or a crash after the durable outbox write is redriven without an HTTP callback retry, and delivery is marked only after broker acceptance. Core routes workflow approval slots to the quorum owner instead of the resume coordinator. | `current change`; focused Operator IAM, Teams receiver, outbox replay, PostgreSQL, composition, Core chatops, and cross-service routing checks; `uv run python scripts/operations/run-hil-bootstrap-canary.py` returns `mode=local_dry_run_no_network`, `live_teams_proof=false`, and zero live network calls. | Retain a governed deployed Teams callback receipt and a broker-acceptance receipt before claiming runtime validation. |

### Remaining work

- [x] Complete the deterministic local Human approval bootstrap with focused callback, authority,
   timeout, duplicate, audit, governance, and canary checks.
- [x] Compose a repository-owned Teams Bot activity receiver and a lease-fenced decision outbox
   replay worker so a card click and a failed broker publication both complete without operator
   intervention.
- [ ] Retain one governed deployed Teams callback and one trusted governance-App blocked-then-cleared
   receipt on a pinned revision before changing the Human approval row to `validated`. The local
   canary is an explicit no-network dry run and cannot substitute for that receipt.
- [x] Run the protected `t2-startup-proof-evidence.yml` workflow against a fresh pinned Core
   revision. Run `34716676916` retained a schema-valid, self-digested receipt for source
   `e6b1628d39b66d2f375a817116e079a64919529a`: one candidate used two initial samples, reached
   17 process-local reuses, and recorded zero additional T2 calls after sampling.
- [ ] Retain a deployed Core readiness report showing that the existing large audit chain produces
   a healthy or degraded-shadow revision without granting enforcement, then independently verify
   one durable metering write before changing provisioned model capacity.

## Cold Start (scale-to-zero specifics)

The current core engine runs as **one Container App with one `core` container**. The trust router,
executor, and audit writer run in the same Python process; there is no localhost sidecar IPC. The
day-zero `min_replicas` default is 1 and there is no Event Hubs lag KEDA rule. A fork can use
scale-to-zero only after adding a lag-based scaling rule and lowering `min_replicas` to 0. Current
startup therefore means:

1. The Container App revision starts the `core` replica and keeps at least one replica running.
2. The core process loads configuration and composes the state, audit, event-bus adapter, and rule
   catalog.
3. The HTTP startup and readiness probes verify `/ready` before the replica becomes traffic-ready.
4. The consumer processes events through the in-process `event-ingest → correlation → trust-router
   → tier → risk-gate → audit` path.

The following rules apply to future deployments that enable scale-to-zero:

- **Cold-start metric**: the first event on a cold path MAY exceed the T0 latency budget while
  the replica warms. This latency MUST be recorded as a separate **cold-start metric** so the
  T0 warm latency percentile is not polluted. Cold vs warm are reported side by side in the
  KPI dashboard ([goals-and-metrics.md](../architecture/goals-and-metrics.md)).
- **Cold-start deadline**: exceeding a configured deadline degrades the event to HIL, never
  to an ungated auto-action ([architecture.instructions.md](../../../.github/instructions/architecture.instructions.md)).
- **Cold-start ordering**: cold-started replicas MUST respect the per-resource ordering /
  idempotency guarantees; a replica coming up cannot violate the "same event twice = one
  effect" invariant.
- **Future sidecar readiness gating**: if a sidecar topology is introduced, the primary container
   should not accept events until every sidecar is ready. This does not apply to the current
   single-container topology.

**TBD**: the concrete cold-start deadline and the exact cold-start-metric name / definition.

## Startup Environment Preflight

Before `/ready` opens, the runtime should evaluate a dependency-specific startup preflight, separate from provisioning-focused deployment preflight and active post-deploy smoke tests.

> **Implementation status**: The headless runtime now assembles one deterministic
> `StartupReadinessReport` before it starts the Pantheon or event consumers. The standard probe
> inventory covers loaded config/catalog/policy, secret injection, workload identity, state,
> audit, kill-switch, Kafka round trip, embeddings, and every bound T2 cross-check candidate.
> Forks register enabled optional destinations through the same injected probe seam.

### Phases and decisions

| Phase | Checks | Mutation policy |
|-------|--------|-----------------|
| Static load | release manifest, config hash, catalog version, model bindings, migration expectation | no network and no mutation |
| Required reachability | identity token, private DNS, TLS, PostgreSQL, Kafka, catalog and policy engine | bounded and read-only |
| Capability warm-up | each enabled model, embedding, search, notification, and telemetry adapter | minimal requests with explicit cost limits |
| Active smoke | Kafka probe-topic round trip, database probe transaction, canary, Human approval dry run | dedicated synthetic scope only |

The Kafka round trip uses the dedicated `runtime.startup.probe` entity in the operational Event
Hubs namespace. The core identity has topic-scoped Data Owner authority only on that entity, and
runtime composition routes readiness through the operational bus. Probe traffic therefore does
not consume capacity in the full primary namespace or mix with governed event topics.

The report uses three decisions. `blocked` keeps `/ready` closed. `degraded` may open observation or read-only
work but lowers the unavailable capability's authority. `ready` means all required checks passed without a
lower authority ceiling. Results record the check id, dependency or capability, required/optional class,
decision, latency, evidence time, sanitized failure class, and next retry.

### Required probe inventory

| Area | Startup evidence |
|------|------------------|
| Release and config | image digest, release version, config hash, catalog version, `resolved-models.json` schema and freshness |
| Host trust | clock skew within the configured token/TLS tolerance, certificate chain and expiry, proxy and custom CA configuration |
| Identity and secrets | audience-scoped token acquisition, required role observation, native secret/reference injection |
| State and policy | PostgreSQL connect and state read, audit append, full audit hash-chain verification, kill-switch read, catalog load, OPA compile |
| Event path | Kafka DNS/TCP/TLS/auth, required topics, consumer groups, DLQs, and Diagnostic Settings forwarder state |
| Model capabilities | deployment readiness, auth, quota headroom, feature flags, mixed-publisher invariant, verifier and grounding availability |
| Optional adapters | web search, notifications, Human approval channels, OTLP export, and any fork-registered provider |

There is no single `internet_available` decision. Each enabled destination is checked through DNS,
TCP, TLS, authentication, and one bounded protocol operation. Package and image registries remain
build-time evidence. Private endpoints are tested from the runtime subnet.

### Model latency and recovery

Each model candidate receives at least two bounded samples when its startup proof is actively
collected. After a T2 cross-check candidate succeeds, later readiness refreshes in the same runtime
process reuse that structured-output proof and issue fresh report timestamps without another model
request. Failed or partial T2 proofs are not cached and remain retryable. Streaming records time to
first token (TTFT), total latency, output-token rate, sample count, and sanitized failure class.
Embeddings prove latency and vector shape; structured-output and tool-calling candidates prove those
features. Probes use minimal prompts and capped output, avoid unrelated tool charges, and discard
error text.

Each successful T2 cross-check proof also records an opaque process-local proof id, its sampling
window, the first and latest reuse observation and expiry times, and a cumulative reuse count. The protected
`t2-startup-proof-evidence.yml` workflow runs on the VNet-integrated deployment runner, requires one
healthy revision and replica bound to the requested source revision, and joins those sanitized
fields with bounded, read-only PostgreSQL invocation, token, and cost queries. Before retaining the
receipt, the workflow verifies that the same revision, source, image, and replica remain current. The receipt hashes the runtime
revision, replica, model binding, and observer identity instead of exposing deployment identifiers,
prompts, endpoints, tenant values, or customer data. This observation grants no execution authority.

The narrator target remains TTFT p95 within 2.5 seconds
([operator-console-view-snapshot.md](../interfaces/operator-console-view-snapshot.md)). Startup
samples do not claim a percentile before the minimum sample count. A target miss is `degraded`; no valid first
token before the deadline is unavailable. T2 still requires mixed-model and verifier gates, and a deadline
miss lowers the case to Human approval.

Evidence expires after a budget-owned lifetime: at least five minutes, otherwise twice the maximum
full-pass duration plus one probe timeout. Refresh starts one full-pass-plus-probe budget before the
earliest expiry, leaving one probe timeout of freshness after a maximum-duration pass. Already-due
work closes processing before the minimum one-second refresh delay avoids a hot loop; transient
failure retries within 15 seconds. At the original expiry, processing emits one sanitized warning containing only expired
probe ids until a complete report replaces the evidence. Successful T2 cross-check, audit
durability, and full-chain proofs receive fresh evidence times without repeating their operation.
An incomplete full-chain proof waits five minutes before another scan to avoid saturating
PostgreSQL. A confirmed mismatch remains blocking; recovery never raises deployment authority.

### Failure and authority rules

- **Process-critical**: invalid config, token/secret failure, PostgreSQL state access failure, audit append failure, a confirmed audit hash-chain mismatch, policy compile failure, or required Kafka failure keeps `/ready` closed.
- **Authority-critical**: an incomplete full audit hash-chain verification, an unreadable kill-switch, missing T2 verification, or unavailable approval forces shadow or Human approval. Core remains available for observation and recovery, but it never enables an unverified automatic action.
- **Optional capability**: narrator, search, notification, or telemetry failure is `degraded` with a deterministic fallback or disabled state, never healthy.
- **Probe safety**: checks are bounded, safe to retry, sanitized, and read-only except on dedicated synthetic resources. A partial required probe produces `blocked`, never `ready`.

### Shipped runtime boundary

The provider-neutral contracts and reducer live under `core/readiness`. Probe implementations
live under `delivery`, while `runtime/readiness.py` composes four ordered phases. A phase runs with
bounded concurrency, but the next phase does not start until the current phase completes. The
coordinator enforces per-probe and phase deadlines, retries, a total startup cost limit, and at
least two samples for each enabled model candidate.
Each probe attempt receives a synthetic correlation id derived from its probe id and deadline.
The coordinator restores the caller's prior correlation context after the attempt, which keeps
model warm-up cost attributable without presenting probe evidence as an operator event.

The runtime persists only sanitized evidence in `runtime:startup-readiness:latest`. A decision
change appends an audit record and publishes a JSON-Schema-validated
`readiness_transition` event. Provider error text, credentials, endpoint values, deployment names,
and customer identifiers are not part of the report or transition payload.

`/live` reports process liveness independently. `/ready` returns `503` for `blocked`; guarded tasks
remain stopped. A `degraded` report may open `/ready`, but unavailable audit-chain proof lowers
`autonomous-action` to `shadow`. Thor reads that live ceiling before automatic dispatch and after
Human approval, before executor I/O. Missing, stale, blocked, or failed refresh therefore forces
shadow instead of retaining startup enforcement. Periodic refresh stops guarded tasks when a
process-critical dependency blocks and restarts them after recovery without promoting authority.

You can tune the bounded runner with `FDAI_STARTUP_MAX_CONCURRENCY`,
`FDAI_STARTUP_KAFKA_SETTLE_SECONDS`, `FDAI_STARTUP_PROBE_TIMEOUT_SECONDS`,
`FDAI_STARTUP_PHASE_TIMEOUT_SECONDS`,
`FDAI_STARTUP_PROBE_RETRIES`, `FDAI_STARTUP_COST_LIMIT_USD`,
`FDAI_STARTUP_MODEL_SAMPLE_COUNT`, and `FDAI_STARTUP_REFRESH_SECONDS`. Enabled optional adapters
should register a `StartupProbeSpec` and `StartupProbe`; they should not add a blanket connectivity
flag. The Azure reference profile allows 12 seconds for the Event Hubs consumer-group join,
30 seconds per probe, and 75 seconds per phase so both default attempts have bounded completion
headroom. These are deployment defaults, not changes to the provider-neutral runtime defaults.

### Continuous monitored-target readiness

The root Terraform stack currently has no runner for the analyzer Container Apps Job, so no
scheduled analyzer runs and `analyzer_tick_cron_expression` accepts only an empty value. The
readiness design has the tick read explicit targets when configured and otherwise supported
resources from durable inventory. For each
AKS target it publishes six sanitized `detection.readiness.observed` records through the normal raw
event topic. Huginn, Heimdall, Muninn, Forseti, and Saga then own normalization, reduction, durable
snapshot, authority ceiling, and audit respectively. The console reads the Muninn snapshot; it does
not probe Azure or recalculate the decision.

Missing telemetry or a missing
previous pipeline snapshot produces `partial`, never `ready`. Even a complete snapshot stays under
the readiness workflow's initial `shadow` ceiling and cannot promote an action.

### Live validation evidence

On 2026-09-12, protected workflow run `34716676916` observed the deployed Core source
`e6b1628d39b66d2f375a817116e079a64919529a` and digest-pinned image with one active revision and
one replica before and after capture. The candidate `model.cross-check.0.0` used two metered
initial invocations, then reused the same process-local proof 17 times with distinct first and
latest observation and expiry times. It recorded `additional_invocation_count=0`, 198 prompt
tokens, 46 completion tokens, 244 total tokens, and `0.707500000000 USD`. The closed-schema
artifact has evidence digest `sha256:2b0810f6d8327f342b2d83ea22aefdb8c75fc912f77ff856807ced5a1f3697aa`.
It contains hashes instead of deployment identities and contains no prompts, endpoints, tenant
values, secrets, or customer data. The runtime decision was `degraded`, so this evidence validates
proof reuse and metering without claiming healthy readiness or execution authority.

On 2026-07-23, a VNet-integrated self-hosted runner performed bounded checks against the existing
development dependencies. Terraform added private endpoints and linked private DNS for the two
Event Hubs shards and the existing public-mode PostgreSQL server without replacing data resources;
Event Hubs public access was disabled. A final exact target plan reported no changes. From the
runner VNet, PostgreSQL, Event Hubs, and the configured model endpoint all resolved only to private
addresses and accepted TCP. Event Hubs and the model endpoint completed ordinary TLS, and
PostgreSQL completed its protocol-aware TLS handshake. A minimal managed-identity model operation
returned `401`, so the probe correctly classified the model path as degraded instead of recording
healthy capability evidence. A controlled refused destination reduced to `blocked` with a
sanitized `ConnectionRefusedError` class. Temporary validation access was removed, runner
artifacts were deleted, and the database and runner were returned to their prior
stopped/deallocated states after the check.

## Initial Rule Catalog State

The upstream repo ships **no customer-specific rules**. On day zero of a fork's deployment
the catalog is populated from two sources - in order:

1. **Bootstrap seed set** (fork responsibility) - an initial catalog snapshot, pinned by
   `content_hash` and version, that the fork commits to its own catalog-as-code repo.
2. **Autonomous collectors** (upstream) - after the first successful collector run, upstream
   sources are ingested at their configured cadence per
   [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md).

Upstream currently ships `rule-catalog/catalog/`, generic profiles, source manifests, and
`tools/seed_p1_manifest.yaml`. A fork can use them without customer-specific values or add its own
overlay or seed. The root Terraform variable `rule_watcher_cron_expression` currently accepts only
an empty value because no runner is available, so the root stack schedules no collector. The
collector contract has the job
run the watcher with verification and record a durable success receipt only after parser/schema
validation and exact provenance validation pass. The receipt includes the resolved revision,
content hash, license, redistribution mode, verified rule count, and verification time. A fetched
snapshot without that receipt is not a successful collection and remains due for retry.

Rules that apply to the day-zero catalog:

- Every rule MUST default to **`effect: audit` (shadow)** regardless of severity. There is no
  way to ship a rule that starts in enforce; a rule that would land in enforce on day zero
  fails the promotion gate ([rule-governance.md](../rules-and-detection/rule-governance.md)).
- Every rule MUST carry grounded **`provenance`** (source URL + resolved revision + content
  hash + license + `redistribution` flag), including seed rules. A rule without provenance
  fails schema validation.
- **No LLM-generated candidate** enters the catalog before the autonomous discovery loop has
  been enabled and its quality gate is available.

**TBD**: which sources ship in the day-zero seed set and their exact rule ids - this is the
same open item as Phase 1's "initial target set enumerated per source"
([phase-1-rule-catalog-t0.md](../phases/phase-1-rule-catalog-t0.md)).

## Event Source Bootstrap

Before any event can be judged, ingress must be attached to Azure signals:

1. **Diagnostic Settings** - on the target subscription and each in-scope resource group,
   enable Diagnostic Settings that forward Activity Log (and any resource-specific logs) into
   an **Event Hubs Kafka topic** - this is the CSP-neutral event bus contract
   ([csp-neutrality.md § Event bus contract](../architecture/csp-neutrality.md#1-event-bus-contract---kafka-wire-protocol)).
2. **Kafka topics + consumer groups** - create the day-zero topics on the Event Hubs
   namespace (`fdai.change.events`, `fdai.dr.events`, `fdai.finops.events`, and their `<topic>.dlq`
   siblings) and register the consumer group for `event-ingest`.
3. **Idempotency prime** - the event-ingest layer stamps an **idempotency key** on every
   incoming event on first receipt so a replay is a no-op end to end.
4. **DLQ verified reachable** - dead-letter destinations (Kafka `<topic>.dlq`) are exercised
   (poison-pill probe) before enforce is enabled anywhere.

Concrete event types and filter expressions are **TBD** and captured in
[deploy-and-onboard.md#event-source-subscription](../deployment/deploy-and-onboard.md#event-source-subscription).

## Model Provisioning Bootstrap

Before T2 can run, the capability→deployment mapping must be resolved. The resolver CLI and schema
are implemented, but `deploy-dev.yml` does not currently run the resolver before `terraform apply`.
CI materializes the `RESOLVED_MODELS_JSON` repository variable as `resolved-models.json`, and the
runtime and Operator API load a configured filesystem path:

1. **Resolver runs from `rule-catalog/llm-registry.yaml`** - reads preferences per
   capability, queries the Azure OpenAI / Foundry catalog for the target region, and
   provisions one deployment per capability with its `capacity_tpm` cap.
2. **Mixed-model invariant verified** - `t2.reasoner.primary.publisher` MUST differ from
   `t2.reasoner.secondary.publisher`, or the bootstrap aborts (no silent same-vendor
   fallback). Fork's `llm.mixed_model_mode` (`azure-foundry` / `external` / `hil-only`)
   selects the strategy.
3. **Provide `resolved-models.json` as a protected deployment artifact** - records capability →
   `{deployment, family, version, publisher}`. Terraform does not currently store this manifest
   as a Key Vault secret; a configured path or CI variable is the deployment boundary.
4. **Weekly reconciler follows as a deferred increment** - until W-I in
   [dev-and-deploy-parity.md](../deployment/dev-and-deploy-parity.md) lands, model changes are
   reviewed through an explicit registry PR. The reconciler will watch for newer families and
   deprecation notices and open draft PRs; it will never auto-swap the live mapping.

Full design: [llm-strategy.md § Model Provisioning and Lifecycle](../architecture/llm-strategy.md#model-provisioning-and-lifecycle).

## Shadow-First Rollout Recipe

Every new deployment lands in **shadow-only mode** for its entire footprint. Promotion is
per-action, per-rule, per-domain - never a global flip. Suggested milestones (all timelines
are **directional**; the gates are hard):

| Milestone | Focus | Gate to advance |
|-----------|-------|-----------------|
| **D+0 → D+7** | verify the loop runs end-to-end in shadow: events land → tier decides → audit records | zero silent drops, zero unauthenticated actions, canary green |
| **D+7 → D+14** | measure per-rule shadow accuracy + false-positive rate; identify low-risk promotion candidates | shadow sample size and accuracy threshold per [goals-and-metrics.md](../architecture/goals-and-metrics.md) |
| **D+14 → D+30** | promote a small first batch of low-risk rules to `remediate` (PR-only), HIL for anything ambiguous | zero policy-violation escapes in the shadow window |
| **D+30 →** | continuous promotion cycle, one rule at a time, each per the enforce-promotion approval gate | regression suite green, measured accuracy stable |

Rules that apply throughout:

- Any regression **auto-demotes** the promoted rule back to shadow - demotion never requires
  the promotion approver, so degradation to safety is always fast
  ([rule-governance.md](../rules-and-detection/rule-governance.md#effects-mode)).
- Enforce promotion requires a **separate approval** from the operator who proposed it
  ([security-and-identity.md](../architecture/security-and-identity.md)).
- The kill-switch is verified reachable before D+7 ends.

## Human Approval Role Bootstrap

> **Current boundary**: The Operator callback verifies Teams SSO OBO and Slack browser tokens through
> the API-audience Entra verifier, re-resolves current Approver authority, derives the Teams audience
> from the separately configured group-connected team and channel, preserves BreakGlass separation, and writes two-phase
> audit records. The local canary is deterministic and makes no provider call. Tenant values,
> Conditional Access, provider credentials, and governed runtime receipts remain deployment inputs.

Before any enforce-mode rule can be promoted, the approver group MUST be provisioned. If no
approver exists, high-risk findings queue and alert via the fallback channel; **they never
auto-execute**. The Entra group model is defined in
[user-rbac-and-identity.md](../interfaces/user-rbac-and-identity.md).

Steps (fork responsibility):

1. Create the Teams **group-connected team** backed by `aw-approvers` for HIL A1 traffic
   and digests; membership then follows the Entra group automatically
   ([channels-and-notifications.md#51-audience-derivation-channel-as-audience](../interfaces/channels-and-notifications.md#51-audience-derivation-channel-as-audience)).
2. Provision the five Entra security groups (`aw-readers`, `aw-contributors`, `aw-approvers`,
   `aw-owners`, `aw-break-glass`) and inject their objectIds into the config slots
   ([user-rbac-and-identity.md#42-security-groups-slots](../interfaces/user-rbac-and-identity.md#42-security-groups-slots)).
3. Apply Conditional Access to `aw-approvers`/`aw-owners`: phishing-resistant MFA required,
   legacy auth blocked; add compliant-device on `aw-owners`
   ([user-rbac-and-identity.md#43-conditional-access](../interfaces/user-rbac-and-identity.md#43-conditional-access)).
4. Populate `aw-approvers` with at least the number of members needed to sustain the
   **quorum-2** rule for enforce promotions, exemptions, and overrides
   ([user-rbac-and-identity.md#51-codeowners-single-approver-group-path-based-reviewer-count](../interfaces/user-rbac-and-identity.md#51-target-codeowners-single-approver-group-path-based-reviewer-count)).
5. Supply the same `FDAI_TEAMS_APPROVAL_TEAM_ID` and `FDAI_TEAMS_APPROVAL_CHANNEL_ID` to Core and
   Operator, plus `FDAI_TEAMS_APPROVAL_ACTIVITY_URL` to Core and the channel principal maps. The
   five Entra group ids remain role slots only.
   Teams accepts only an API-audience OBO token issued to the configured bot, mapped to the callback
   actor, and bound to that team/channel audience. The executor receives only the resulting typed
   decision after Operator's durable outbox receives broker acceptance.
6. **Provision the Slack workspace** (P1 A1 channel): install the FDAI Slack app,
   grant `chat:write`, populate the mandatory Slack userId ↔ Entra OID mapping store; the
   Slack adapter refuses A1 traffic until the mapping is non-empty
   ([channels-and-notifications.md#7-channel-specific-notes](../interfaces/channels-and-notifications.md#7-channel-specific-notes)).
7. Commit A1 primary/fallback changes in `config/notifications-matrix.yaml` with the same review
   rigor as overrides. Governance CI requires two distinct authorized reviewers and rejects an
   approval from the proposer, a co-author, or a committer.
8. Supply the Teams Bot receiver inputs so a card click can complete: `FDAI_TEAMS_TENANT_ID`,
   `FDAI_TEAMS_ALLOWED_SERVICE_URLS_JSON`, and `FDAI_TEAMS_JWKS_URL`, and register the Operator
   route `POST /hil/teams-activity` as the bot messaging endpoint. Teams A1 stays
   closed until every input is present.
9. Run `uv run python scripts/operations/run-hil-bootstrap-canary.py`. The bounded local canary
   drives the composed Teams activity receiver, the signed internal callback, the shared decision
   service, the durable outbox, and the lease-fenced replay worker with in-process fakes. It
   reports `mode=local_dry_run_no_network` and `live_teams_proof=false`; it is a composition dry
   run, not a live Teams, Entra, or broker proof.

## Autonomous Discovery Loop Kickoff

The [autonomous rule discovery loop](../rules-and-detection/rule-catalog-collection.md#autonomous-rule-discovery) is
**disabled on day zero**. `discovery.enabled` is an audited runtime policy setting whose default is
`false`; `discovery.shadow_decision_threshold` is the configured minimum decision count. Enabling
the preference does not activate the loop by itself. The pure activation reducer keeps it disabled
until all of the following current evidence is present:

1. The running Pantheon has observed at least **`N` shadow decisions**, giving the observe stage a
   real baseline. `N` is configurable; **TBD** - recommended in the low thousands. A process
   restart resets this conservative counter and therefore closes the gate until the threshold is
   observed again.
2. At least one collector has run to success (proves the wire-up + provenance).
3. The mixed-model cross-check target and the deterministic verifier are healthy.
4. Post-deploy smoke tests are green
   ([operating-and-verification.md](operating-and-verification.md#post-deploy-smoke-test-contract)).

The reducer records one byte-stable report containing the decision, configured threshold, evidence
times, and sanitized reason codes. Missing, expired, or failed evidence produces a specific reason
code and cannot partially activate the loop. The runtime keeps the latest report locally, while the
coordinator persists and audits semantic transitions only when the decision, reason set, or
configured threshold changes. Replay and restart therefore do not duplicate activation records.

The runtime injects this decision only at Norns' `RuleCandidate` publication boundary. Norns may
continue accumulating bounded off-path patterns while disabled, but it cannot publish a candidate
to Mimir until the gate is enabled. A candidate remains inert after publication until the existing
quality, approval, regression, and shadow-first promotion gates accept it. Neither activation nor
policy disablement edits, promotes, or removes any catalog entry.

Disabling the loop is a **policy toggle**, not a code change. The next evaluation closes the
publication gate, while recurring override signals continue to accumulate for a later enable.

## Lifecycle States

Every artifact progresses through defined, auditable states. Transitions are the only way to
move between them; each transition is versioned and audited.

- **Rule / rule-set** - `draft → audit(shadow) ⇄ enforce(deny/remediate) → deprecated`, with
  `disabled` reachable from any active state
  ([rule-governance.md#lifecycle-and-versioning](../rules-and-detection/rule-governance.md#lifecycle-and-versioning)).
- **Assignment** - bound to a scope, an `effect`, and an `enforcement` flag. Effects
  transition under the promotion gate; regressions auto-demote.
- **Exemption** - `active → expired` (time-boxed; no auto-renew)
  ([rule-governance.md#exemptions](../rules-and-detection/rule-governance.md#exemptions)).
- **Override** - `active → removed`; may be long-lived (no forced expiry), scope MUST be
  resource-group-equivalent or narrower
  ([rule-governance.md#overrides](../rules-and-detection/rule-governance.md#overrides)).
- **Action** - `proposed → risk-gated → executed | rejected → rolled-back (if applicable)`.
  Every state carries the idempotency key so a replay is a no-op.

## Open Decisions

- [ ] Cold-start deadline value and the exact cold-start-metric name.
- [ ] Day-zero seed rule set (which sources, which rule ids) - cross-linked to Phase 1.
- [ ] Discovery-loop kickoff threshold `N` (shadow-decision count) and its regression-safety
      rationale.
- [ ] Kafka topic layout + Diagnostic-Settings forwarder filter shape and per-source rate caps.
- [ ] Bootstrap runbook: the exact command sequence for a fork to reach D+0 (owned by
      [operating-and-verification.md](operating-and-verification.md#runbook-set)).
- [x] Dry-run HIL procedure: `scripts/operations/run-hil-bootstrap-canary.py` drives the composed
      Teams activity receiver, signed internal callback, shared decision service, durable outbox,
      and lease-fenced replay worker over bounded synthetic payloads, and reports the terminal
      outcomes, audit count, zero-retention teardown, and its own `local_dry_run_no_network` mode.
