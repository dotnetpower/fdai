---
title: Near-real-time detection paths
---

# Near-real-time detection paths

The control loop already reacts to Kafka-delivered events in sub-second
time; **sampled metrics** are where detection latency lives. This page
catalogs every push and pull path this repo ships so a fork picks the
combination that fits its cost and freshness envelope. Nothing here is
mandatory. Upstream declares an analyzer job and ships routed metric providers, but the root
Terraform stack has no runner for that job: `analyzer_tick_cron_expression` accepts only an empty
value.
Faster push paths remain opt-in through Terraform and composition seams.

> **Status (2026-12-29):** The Rust Core detects through the paths in [What runs today](#what-runs-today).
> `RoutedMetricProvider`, the diagnostic Event Hub consumer (`FDAI_DIAGNOSTIC_*`), the
> `detection.resource_availability` policy, the analyzer job with its receipts, the
> `alert_rule_authoring_cli`, and the `/webhook/azure-monitor` route aren't built in Rust. Where this page
> describes them, it describes the Python version and the design to rebuild.

## What runs today

| Path | How often or how fast | Where |
|------|-----------------------|-------|
| Azure Resource Graph changes and inventory | Every 30 s for changes and 60 s for the inventory by default (`FDAI_AZURE_FAST_OBSERVE_INTERVAL_SECS`, `FDAI_AZURE_INVENTORY_SYNC_INTERVAL_SECS`) | [`azure_inventory_observer`](../../../services_rs/core-control-plane/src/azure_inventory_observer/mod.rs) |
| Run state and failed deployments of resources | Every 15 s by default (`FDAI_AZURE_STATE_OBSERVE_INTERVAL_SECS`), one query for all subscriptions, and every 5 s for up to 3 minutes while a resource is changing. The Console shows a state that was not read for 3 minutes as late | [`state_watch.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/state_watch.rs) |
| Activity Log and Log Analytics signals | Every 60 s by default (`FDAI_LOG_OBSERVER_INTERVAL_SECS`), plus the publishing delay of Azure | [`azure_log_observer.rs`](../../../services_rs/core-control-plane/src/azure_log_observer.rs) |
| Mandatory security controls | Three lanes, the fastest every 5 minutes, and an optional Event Hub | [Mandatory security monitoring](mandatory-security-monitoring.md) |
| Push from Event Grid, Action Groups, pipelines, and OTLP metrics | On arrival, when a deployment connects a sender | [`realtime_event_ingress.rs`](../../../services_rs/core-control-plane/src/realtime_event_ingress.rs) |

Core keeps, for each subscription, the time up to which the change history was read and stored. The next
read starts 20 minutes before it, so a longer interval, a failed read, or a stop of Core leaves no gap.
Azure keeps this history for 14 days, and a longer stop loses what is older. A change raises an alert
only the first time it is read. A new installation starts with the last 20 minutes. The Activity
Log is read the same way, with an overlap of 30 minutes, and Azure keeps it for 90 days. The mandatory
controls read it on their own, from where they stopped.

When the Activity Log was not read for more than 20 minutes, more than three alerts that are then due do
not all get a message. The newest critical one of each kind and person does, up to ten. One message,
"events while FDAI was stopped", sums up the rest, and Live monitoring in the Console has each of them.
An outage that is already over is only in that message. After a very long stop the
reading takes several cycles, and each of them sends one such message about its part.

The first read after an update from a version without this state covers minutes that the older version
read as well. An alert about the same event is not sent again when every delivery receipt of it says that
the channel accepted it. An alert that only the alert records of the older version name comes again and says
that it may be a repeat, because those records don't show whether a message arrived. More than three of
them share one message.

An alert informs, and it never waits for an approval. The requests that wait for a person are on the
Approvals screen, and an agent or an operator makes each of them. Core keeps one record for each alert
under `operator-state:realtime-alert:`, for 30 days and up to 5,000 records. Older versions kept every
alert in the one record `operator-state:inbox:realtime-alerts`, which Core still reads but no longer
changes.
The [Console inbox](../interfaces/console-web-notifications.md#console-inbox) lists the records that no
stored alert stands for.

Core accepts pushes at these addresses. Every caller needs an Entra ID token: a Contributor, Approver, or
Owner, or for the two Azure addresses the identity in `FDAI_EVENTGRID_AAD_APP_ID` or
`FDAI_EVENTGRID_AAD_OBJECT_ID`.

- `/api/v1/ingress/azure-monitor-alert` takes the Common Alert Schema. Each alert rule, with the dimensions
  it splits on, has its own alert for each resource that it names. When Azure sends `Resolved`, that alert
  ends. An alert without a resource counts for its subscription.
- `/api/v1/ingress/azure-eventgrid` takes resource events. An attempt that failed or was cancelled changed
  nothing, so it raises no alert, but the agents still count it. A change that a mandatory control judges
  raises no second alert here.
- `/api/v1/ingress/events` and `/api/v1/ingress/otlp-metrics` take the events and metrics of your own
  senders. A batch of more than 256 events or 512 metrics is refused with HTTP 413 and nothing is stored.

An event that arrives again with the same ID counts once. No push grants a permission to act.
[`azure-eventgrid-50sub-onboarding.sh`](../../../deploy_rs/azure-eventgrid-50sub-onboarding.sh) connects
subscriptions; it changes Azure only with `--apply`. Delivery from real Azure isn't proven yet.

## Detected issue lifecycle and user delivery

Resource availability, host CPU, and Kubernetes lifecycle/status detectors remain read-only,
evidence-backed producers. A resource name, missing sample, stale snapshot, or operator utterance
cannot establish a fault, its cause, or recovery. Expected-state policy, maintenance intent, exact
resource/Pod identity, source scope, and observation time remain explicit. Routine healthy readings
are observations, not new Findings. New capabilities do not authorize remediation.

Published analyzer observations also maintain a derived current-Finding index keyed by logical
resource kind, Resource identity, and signal. Compare-and-set revisions reject stale or conflicting
updates. Current Findings are not evicted by the bounded historical receipt retention. Notification
versions change only for a new/reopened Finding, increased severity, or verified recovery; repeated
observations update freshness without creating a new alert. Missing or failed observations never
close a Finding, and recovery requires fresh positive evidence tied to a prior Finding.

Operator exposes a paginated, authenticated read projection using its existing Reader boundary.
Every retained row is accounted for through counts and continuation; a bound does not silently drop
active Findings. Console uses that projection for a foreground inbox and transient notices, and
the selected, verified browser receiver for background notifications. Browser bodies remain generic.
Clicks open the exact Finding in Detection readiness. Client receipts remain convenience-channel
evidence and never satisfy Core delivery or execution authority.

| Boundary review | Required revision |
|-----------------|-------------------|
| An ARG change could be mistaken for an outage | Hydrate the exact resource and evaluate declared expected state; keep unknown or planned state explicit |
| Pod deletion or a counter reset could be mistaken for a restart | Correlate immutable Pod UID, owner, termination/status, retained history, and recovery evidence |
| A tick or reconnect could produce repeated alerts | Retain a stable Finding identity and notification version, independent of publication-window identity |
| Retention or partial evidence could erase an active fault | Keep current state separate from bounded history; never infer recovery from absence |
| Frontend delivery could imply Incident or execution authority | Use a read-only Finding projection and closed evidence links; keep Incident promotion and actions unchanged |

These are implementation contracts, not live latency claims. Focused fixtures and local browser
checks do not establish that a deployment's Azure or Kubernetes observation bindings are available.

### Configure availability observations

Use the Owner-managed `detection.resource_availability` policy in Runtime Settings. It defaults
disabled until you declare logical Resource identities and their expected states. For example:

```json
{
  "enabled": true,
  "resource_types": ["compute.vm"],
  "max_age_seconds": 300,
  "resources": {
    "resource:example": {
      "resource_type": "compute.vm",
      "reference": "policy:expected-running",
      "expected_state": "running",
      "planned_stops": []
    }
  }
}
```

Replace the example identity with the installation's logical Resource identity, not an ARM ID.
Planned stops carry bounded `since`/`until` times and an opaque maintenance or change reference.
The same pure validator runs at the Operator boundary and in Core; updates retain the existing
Owner, revision, and audit checks. Unknown expectations, stale inventory, and unavailable sources
remain explicit rather than becoming outages or recovery.

VM and VMSS CPU join the default analyzer map. VMSS CPU is a parent aggregate, not an instance
diagnosis. A declared threshold policy is not an implicit promise of continuous high CPU for a
particular duration. Independent same-kind detectors retain their own results and errors, so a
missing CPU source cannot erase a positively observed availability Finding.

Availability-only Web App, Function, Container App, and Kubernetes node-pool targets join discovery
only for exact logical resources in the enabled policy. Inventory identity, scope, generation, and
state-evidence admission remain required. A missing Metrics or Logs source holds the metric detector,
not the inventory-backed availability detector. Existing explicitly configured metric targets retain
their admission behavior.

Automatic recovery is bound to the typed host CPU, resource availability, and six Pod status
assessors. Legacy generic threshold Findings, including AKS node CPU and MySQL CPU, remain active
without independently observed typed recovery; an empty metric response never closes them.

The Pod binding reuses the production Inventory Job configuration, its inventory reader DSN,
scoped Kubernetes authentication, relationship catalog, and lifecycle history. A tick shares one
immutable cluster/generation snapshot and history cursor across Pod targets; exact-UID Event reads
are coalesced, and failed requests are not retried as empty healthy observations. Canonical
`kubernetes.pod` targets do not require ARM metric aliases. Status Findings cover CrashLoopBackOff,
explicit OOM termination, abnormal termination, probe failure, failed phase, and unready state.
Exit code 137 alone does not establish OOM. A completed rollout is not an unexplained failure.
An already disappeared Pod cannot be reconstructed from current inventory alone, and distinct-UID
replacement and full recovery remain partial without the required independent history.

Freshly observed historical restarts or replacements remain Findings even when recovery is already
verified. Routine healthy samples create none. Recovery uses a separate publication identity, no
Incident candidate, and an exact prior-Finding revision fence before changing the current projection.
ARG changes remain freshness hints: hydrate current state before assessment, and include provider
publication delay, analyzer cadence, and the Console's 15-second polling interval in latency claims.

## Latency envelope at a glance

| Path | End-to-end latency | Wired by | Shape |
|------|-------------------|----------|-------|
| Event-driven Kafka (KubeEvents, Activity Log, forwarded diagnostics) | **Typically sub-second after Kafka receipt**; source emission and forwarding latency are separate | Consumer on when `FDAI_START_CONSUMER=1` | push |
| AKS Managed Prometheus (`RoutedMetricProvider` route #1) | **~15-60 s** | `FDAI_PROMETHEUS_ENDPOINT` | pull (tick) |
| Diagnostic Setting -> Event Hub -> Kafka | **~15-60 s** | [`modules/observability/diagnostic-eventhub-route`](../../../infra/modules/observability/diagnostic-eventhub-route/main.tf) | **push (stream)** |
| Metric Alert Rule -> Action Group -> Webhook | **~30-90 s** | [`modules/observability/metric-alert-rules`](../../../infra/modules/observability/metric-alert-rules/main.tf) | **push (webhook)** |
| Azure Monitor Metrics REST API (`RoutedMetricProvider` route #2) | **~1-3 min** | Auto-bound with `FDAI_MONITOR_WORKSPACE_ID` | pull (tick) |
| Azure Monitor Logs KQL (`RoutedMetricProvider` route #3) | **~2-5 min** | Auto-bound with `FDAI_MONITOR_WORKSPACE_ID` | pull (tick) |

The three `RoutedMetricProvider` routes are set up automatically by
[`wire_azure_container`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/composition/wire_azure.rs)
when their respective env vars are supplied - see
[`infra/README.md § Opt-in variables`](../../../infra/README.md#metric-analyzer-tick-and-prometheus).
When routes overlap on one provider-neutral metric name, an optional provider compatibility check
selects the first route that accepts the exact query target before dispatch. The Metrics API route
uses this boundary to serve VM `Percentage CPU` without taking the same metric from a route that
supports another resource type. A provider error never triggers fallback after dispatch.
The two push paths are Terraform modules the fork instantiates per
resource; nothing runs upstream unless explicitly wired.

## Push path #1 - Metric Alert Rule -> Webhook (~30-90 s)

![Push path #1 - Metric Alert Rule -> Webhook (~30-90 s). The main stages are Azure Resource, Azure Monitor Metrics store, Metric Alert Rule, Action Group webhook receiver, FDAI /webhook/azure-monitor, normalize_common_alert_schema, Event on ingest topic, trust-router + risk-gate.](../../diagrams/generated/fdai-roadmap-rules-and-detection-near-real-time-detection-paths-01.en.svg)

**When to pick this.** The fork has a small, well-known set of
alerts that map 1:1 to autonomy actions ("MySQL CPU over 90% for 5
min -> raise a change-safety incident"). Rule + threshold live in
Azure; every new alert is a Terraform edit but the FDAI side stays
static.

**Seams**

- [Normalizer](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/crates/contracts/fdai-contracts/src/migrated/azure_monitor.rs) -
  Common Alert Schema -> `Event`. Shared cross-service contract, unit tested
  against fired / resolved / malformed payloads.
- Webhook route (Python version; Core now serves `/api/v1/ingress/azure-monitor-alert`) -
  Starlette `POST /webhook/azure-monitor`. HMAC-SHA256 verification
  (constant-time compare), 256 KiB body cap, durable proposal outbox, and
  direct ingest-topic publication keyed by the normalized Resource id.
- [Terraform module](../../../infra/modules/observability/metric-alert-rules/main.tf) -
  reusable metric alert rule; a fork instantiates one per
  (resource, metric) pair.

**Deploy pattern**

```hcl
module "aks_cpu_alert" {
  source               = "../../modules/observability/metric-alert-rules"
  name                 = "alert-aks-cpu-over-80"
  resource_group_name  = var.resource_group_name
  scopes               = [module.aks.id]
  description          = "AKS node CPU sustained above 80 percent"
  severity             = 2
  metric_namespace     = "Microsoft.ContainerService/managedClusters"
  metric_name          = "node_cpu_usage_percentage"
  aggregation          = "Average"
  operator             = "GreaterThan"
  threshold            = 80
  action_group_ids     = [module.alert_action_group.id]
  tags                 = local.tags
}
```

For the Rust address, turn on Entra ID authentication in the webhook receiver of the Action Group and set
`FDAI_EVENTGRID_AAD_OBJECT_ID` to the identity that Azure then uses. A static token isn't accepted there.

## Push path #2 - Diagnostic Setting -> Event Hub -> Kafka (~15-60 s)

![Push path #2 - Diagnostic Setting -> Event Hub -> Kafka (~15-60 s). The main stages are Azure Resource, Diagnostic Setting, Azure Event Hub, FDAI Kafka consumer, normalize_diagnostic_records, Event on ingest topic, trust-router + risk-gate.](../../diagrams/generated/fdai-roadmap-rules-and-detection-near-real-time-detection-paths-02.en.svg)

**When to pick this.** The fork wants centralized threshold authority
inside FDAI, low latency for many metrics per resource, and does not
want the per-alert-rule Terraform churn of path #1. One Diagnostic
Setting per resource covers every native metric the resource emits;
the fork's whitelist in `DiagnosticNormalizerOptions.metric_whitelist`
picks which ones actually turn into events.

**Seams**

- [Normalizer](../../../crates/adapters/fdai-adapter-cloud/src/) -
  Diagnostic AllMetrics batch -> tuple of `Event`. Pure function,
  fail-closed on shape mismatch, silently skips whitelist misses so
  a firehose does not degrade the tick.
- [Terraform module](../../../infra/modules/observability/diagnostic-eventhub-route/main.tf) -
  attaches a Diagnostic Setting to a target resource and routes to
  the fork's Event Hub. Metric / log categories are opt-in.
- [Runtime bridge](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/azure/diagnostic_event_ingest.rs)
  creates a dedicated earliest-offset Kafka transport when
  `FDAI_DIAGNOSTIC_KAFKA_BOOTSTRAP_SERVERS`, `FDAI_DIAGNOSTIC_TOPIC`, and
  `FDAI_DIAGNOSTIC_METRIC_WHITELIST_JSON` are supplied together. Malformed matching records go to
  the source DLQ; non-whitelisted metrics are ignored; valid records publish to the ordinary ingest
  topic with no action authority.

## Pull baseline - analyzer job + `RoutedMetricProvider`

The provider routing is available to every fork (see
[observability-and-detection.md](observability-and-detection.md)).
The
[analyzer tick job](../../../infra/modules/compute/container-apps/analyzer_tick_job.tf)
is declared in Terraform, but its `python -m fdai.delivery.analyzer_tick_cli` runner was removed
and no FDAI image contains Python, so the job isn't a runnable baseline today; governed live
latency evidence remains open. The `MetricProvider`
composition routes among
([Prom > Metrics API > Logs](../architecture/csp-neutrality.md)).

`analyzer_tick_cron_expression` defaults to empty, and any other value is rejected at plan time.
The job design has an empty target list fall back to the durable inventory projection when the
deployment binds that database, and has the tick fail on an unreadable projection so the job
retries instead of narrowing its coverage silently.

Each finding also writes a bounded receipt to tracked state. The receipt keeps the resource,
observed event time, current state, evidence completeness, publication outcome, recovery state, and
opaque evidence references separate. It fixes both `cause_claim_supported` and
`execution_authority` to `false`. The authenticated Operator API groups receipts by idempotency key
and resource before the Console receives them, so the browser renders a server-authored current
assessment and retained history instead of inferring a lifecycle edge. Duplicate deliveries remain
visible as suppressed publication attempts, and incomplete, conflicting, and missed evidence remain
distinct states. A receipt identity is immutable; replay with different lifecycle evidence fails
instead of rewriting history. A finding that outlives one tick keeps its window-bucket identity, so
a later tick restating the same outcome is an idempotent no-op that retains the first observation
and leaves detection latency a detection measurement rather than the finding's age.

### Resource detection coverage

Every analyzer tick records a bounded, read-only coverage section for the five shipped resource
types: API gateway, Kubernetes cluster, LLM endpoint, MySQL server, and Application Gateway. Target
selection carries the canonical ontology `resource_type` alongside the analyzer kind, so the
projection never reverse-engineers a type from an implementation name. The receipt separates:

- inventory candidates, selected targets, successfully evaluated targets, and held candidates;
- evaluated targets with no finding from targets with one or more findings;
- analyzer errors and unsupported targets from exact finding-publication outcomes;
- each resource type's counts from the bounded per-selected-resource rows.

The algebra is strict: candidates equal selected plus held, selected equals the retained resource
rows, and global counts reconcile with the per-resource-type and per-resource rows. Finding
publication retains every existing state, including published, duplicate-suppressed, uncertain,
awaiting-reconciliation, and failed. A successful analyzer call with no finding means only
`evaluated_no_finding`; it never establishes resource health, detector readiness, recovery, or
permission to act. The coverage section fixes both cause-claim and execution authority to false.

Each held resource type also records why candidates were not selected, including stale, unusable,
or unverified state evidence, selection limits, and duplicate candidates. Selected resource rows
use bounded error codes instead of raw provider exception text. Publication and receipt failures
that cannot be joined to a selected resource remain explicit unattributed errors. Duplicate
inventory identities are selected at most once.

Version `1.3.0` analyzer-run receipts carry coverage schema `1.1.0`. The Operator boundary also
accepts coverage schema `1.0.0` and marks missing hold and error detail as
`legacy_unspecified`; analyzer-run receipts from before coverage was introduced remain
section-locally unavailable instead of being reconstructed from incomplete data. The newest
attempt and the latest successful analyzer run retain separate timestamps and counts. Retained
finding receipts are cross-run history unless their own immutable identity says otherwise, so the
Console does not attribute historical findings to the newest run.

### Kubernetes readiness extension

The six-dimension `DetectionReadinessSnapshot` remains a Kubernetes-specific authority-ceiling
extension: discovery, collector configuration, recent telemetry, detector binding, previous
pipeline continuity, and action governance. Heimdall reduces only a complete pass, Muninn preserves
the newest snapshot, Saga audits the transition, and Forseti can lower subsequent authority.
Missing, stale, unavailable, or unauthorized evidence never becomes ready, and even a complete
snapshot starts under `shadow`.

There is currently no production analyzer job to publish the six
`detection.readiness.observed` records. Until a reviewed mechanical producer is bound, this
extension is unavailable in live coverage rather than inferred from analyzer success. Existing
tests prove the reducer and agent choreography only. Kubernetes Pod restart, replacement, and
recovery history is another optional Kubernetes detail and remains separate from both generic
coverage and readiness.

## Composition rules

- **Every push normalizer emits a distinct `event_type`** so the
  trust router (and downstream dashboards) can filter unambiguously:
  `azure.metric_alert.fired`, `azure.metric_alert.resolved`,
  `azure.metric_sample`.
- **Every emitted event ships in `Mode.SHADOW` by default.** A first
  wire-up never auto-executes off a live push signal; promotion to
  `Mode.ENFORCE` is an explicit, separately reviewed change.
- **Idempotency keys are deterministic per source event.** The alert
  normalizer folds by `alertId + monitorCondition + firedDateTime`;
  the diagnostic normalizer folds by
  `resourceId + metricName + timeStamp`. Re-delivery from the
  Action Group or from Event Hubs at-least-once semantics never
  double-processes.
- **Correlation ids fold per series / per rule.** Every fire /
  resolved pair on one alert rule shares one correlation id
  (`azure_alert:<alertId>`); every sample of a
  `(resource, metric)` series shares one correlation id
  (`azure_metric_stream:<resource>:<metric>`). The trust router
  carries the grouping key; an incident-lifecycle consumer decides state transitions separately.

## Fork picking guide

| Fork profile | Recommended combination |
|--------------|-------------------------|
| First deploy, generic AKS | Pull baseline only (Prom + Metrics API + Logs). No push wiring. |
| Prod with a curated alert catalog | Pull baseline + push path #1 for the alerts the fork cares about. |
| Prod with heavy metric authority in FDAI | Pull baseline + push path #2 for the resources that matter most; keep push #1 out of the way. |
| Prod with strict cost cap on Event Hubs | Push path #1 only (bounded volume) + pull baseline. |

None of the combinations require an upstream core change, but they do require fork Terraform and
composition binding, and path #1 also requires an authentication bridge.
## What is NOT yet shipped

- **Everything that the status note at the top lists as not built in Rust.**

The managed authoring pipeline was shipped in Python, separately from the push transports. A deployment
lists reviewed static-threshold alerts under
[`rule-catalog/metric-alerts/`](../../../rule-catalog/metric-alerts/README.md), and the
`alert_rule_authoring_cli` generator materializes them into inputs for the path #1 Terraform
module. Each entry names a CSP-neutral metric from the reviewed Azure Monitor Metrics API template
catalog, a static comparison, and an Azure-supported window and frequency. The generator is
all-or-nothing: it refuses unknown metrics, dimension-filtered or deployment-scoped templates,
missing or conflicting resource types, and unsupported comparisons, and it writes nothing when any
entry is refused. The output carries a content digest, so the same catalog always yields identical
bytes. The upstream catalog ships no entries, and every materialized alert still reaches FDAI as a
shadow-mode Event with no detection, approval, or execution authority.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/near-real-time-detection-paths.md) |
