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

> **Status (2026-12-27):** Partly built in Rust, and simpler than this design. The
> [Rust readiness check](#shipped-runtime-boundary) measures four things and shows them in the Console; it
> doesn't open or close event processing. No scheduled job collects rules or proposes model changes, the
> discovery switch and the Teams approval callback aren't built, and the protected deployment workflows
> are gone. The [implementation ledger](../../roadmap-implementation/operations/startup-and-lifecycle.md)
> keeps the history of the Python version.

## Cold Start (scale-to-zero specifics)

The current core engine runs as **one container for Core**, with the isolated executor and the Operator API
as separate services. The Terraform default keeps at least one replica running, and there is no scaling
rule for event lag. A fork can use scale-to-zero only after adding a lag-based scaling rule and lowering
`min_replicas` to 0. Current startup therefore means:

1. The Container App revision starts the Core replica and keeps at least one replica running.
2. Core loads its configuration, synchronizes the rule catalog, and connects to PostgreSQL.
3. The agents read the PostgreSQL event log and judge each event, and Saga writes the audit log.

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

> **Status:** The phases, probe inventory, model samples, and authority rules below are the target. The
> [last part of this section](#shipped-runtime-boundary) describes what Rust checks.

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

[`startup_readiness.rs`](../../../services_rs/core-control-plane/src/startup_readiness.rs) runs four checks
when Core starts and every 60 seconds:

| Check | What it proves |
|-------|----------------|
| `agent-events.store` | The event log that the agents share can be read and written |
| `catalog.load` | Two runtime tables can be read |
| `identity.token` | The sign-in configuration is valid |
| `audit.chain` | The newest 200 audit records are linked; their contents aren't hashed again |

The result is `ready`, `partial`, or `degraded`. Core saves it in `runtime:startup-readiness:latest`, and the
Console shows it. It doesn't stop event processing or lower an agent's authority. The model checks, the
Kafka round trip, the cost limit, and the `FDAI_STARTUP_*` settings that Terraform still passes aren't used
by Rust code.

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

Both checks used the Python version. The 2026-09-12 check of the model startup proof is in the
[implementation ledger](../../roadmap-implementation/operations/startup-and-lifecycle.md).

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

Before any event can be judged, ingress must be attached to Azure signals. In Rust, Core reads the Activity
Log, metrics, and logs from Azure itself, so it works without the forwarding below, which remains the
target:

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

Before T2 can run, the capability→deployment mapping must be resolved. An operator does this in the Console
settings, which create a deployment and save `resolved-models.json`; the services load that file from the
path in `LLM_RESOLVED_MODELS_PATH`. No workflow resolves models during a deployment. The steps below are
the target:

1. **Resolver runs from `rule-catalog/llm-registry.yaml`** - reads preferences per
   capability, queries the Azure OpenAI / Foundry catalog for the target region, and
   provisions one deployment per capability with its `capacity_tpm` cap.
2. **Mixed-model invariant verified** - `t2.reasoner.primary.publisher` MUST differ from
   `t2.reasoner.secondary.publisher`, or the bootstrap aborts (no silent same-vendor
   fallback). Fork's `llm.mixed_model_mode` (`azure-foundry` / `external` / `hil-only`)
   selects the strategy.
3. **Provide `resolved-models.json` as a protected deployment artifact** - records capability →
   `{deployment, family, version, publisher}`. Terraform does not currently store this manifest
   as a Key Vault secret; the configured path is the deployment boundary.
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

> **Current boundary**: People approve in the Console. The Teams callback of the Python version isn't
> built: the Operator route `/hil/teams-activity` exists, but it only returns a fixed answer and records
> nothing.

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
5. For approvals in Teams (target), supply the same team id and channel id to Core and Operator. The
   five Entra group ids remain role slots only. Teams must accept only an API-audience OBO token issued to
   the configured bot, mapped to the callback actor, and bound to that team/channel audience.
6. **Provision the Slack workspace** (P1 A1 channel): install the FDAI Slack app,
   grant `chat:write`, populate the mandatory Slack userId ↔ Entra OID mapping store; the
   Slack adapter refuses A1 traffic until the mapping is non-empty
   ([channels-and-notifications.md#7-channel-specific-notes](../interfaces/channels-and-notifications.md#7-channel-specific-notes)).
7. Rehearse the approval once with a test event before you promote the first action. The earlier local
   rehearsal script was Python and is gone.

## Autonomous Discovery Loop Kickoff

The [autonomous rule discovery loop](../rules-and-detection/rule-catalog-collection.md#autonomous-rule-discovery) is
**off until a person decides** in Rust: Norns drafts a rule only from the evidence of closed cases, and the
draft waits until a person writes its check and its action
([`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs)). The switch
described here isn't built. In the target, `discovery.enabled` is an audited runtime policy setting whose
default is `false`, and the loop stays disabled until all of the following current evidence is present:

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
- [ ] Dry-run HIL procedure. The earlier script was Python and is gone.
