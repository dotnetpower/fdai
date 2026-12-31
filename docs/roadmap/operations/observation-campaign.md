---
title: Permission-Aware Observation Campaign
---

# Permission-Aware Observation Campaign

This document defines how FDAI continuously checks every registered observation source that its
read identity can access. Inventory, control-plane activity, health, metrics, logs, network
configuration, cost, and recovery evidence share one bounded campaign contract without giving an
agent or the Console managed-resource execution authority.

> **Scope:** A campaign reads only server-registered sources, scopes, tables, metrics, and query
> templates. Having a broad cloud role does not authorize arbitrary log discovery or unbounded
> queries.
>
> **Runtime parity:** Full-stack local and deployment run the same source catalog, due decisions,
> concurrency, cursor, normalization, and activity contracts. Local PostgreSQL replaces the
> service-owned PostgreSQL endpoint. Credential acquisition remains a profile-bound adapter and
> does not change campaign behavior.
## Design at a glance

The campaign is a mechanical, read-only coverage worker. A scheduler wakes it, the registry selects
sources that are due, provider adapters execute bounded coverage queries, and the runner stores the
current result before publishing an operational activity summary. It does not republish raw records,
create findings, or replace source-native ingest and analyzers. Agents consume semantic evidence
from those existing typed paths; they do not call providers or start campaign jobs directly.

![Design at a glance. The main stages are Scheduled wake, Source registry and due gate, Permission and readiness probe, Bounded provider adapters, Persistent source results and cursors, Agent Activity summary, Saga audit evidence, Source-native typed ingest and analyzers, Accountable agents.](../../diagrams/generated/fdai-roadmap-operations-observation-campaign-01.en.svg)

## Source catalog

The registry contains every observation family FDAI knows how to normalize. A deployment may
narrow scope or leave an optional source unconfigured. It cannot silently drop a registered source
from coverage reporting.

| Domain | Default collection | Accountable agent | Provider examples |
|--------|--------------------|-------------------|-------------------|
| `inventory` | Campaign design: wake every minute; reconcile when the six-hour gate is due or an observed change remains unreconciled above its floor. The deployed root-stack inventory Job instead runs a full scan every five minutes by default, with no due check | Huginn | Azure Resource Graph with ARM fallback |
| `activity-log` | Continuous push plus cursor-based recovery pull | Huginn | Event Grid, Event Hubs, Azure Activity Log REST |
| `resource-health` | Event-driven when available plus bounded periodic sweep | Heimdall | Resource Health, ARG `HealthResources` |
| `service-health` | Event-driven when available plus bounded periodic sweep | Heimdall | Service Health events of every type, with lifecycle status |
| `metrics` | One-minute analyzer tick with source freshness | Heimdall or Freyr | Prometheus, Azure Monitor Metrics, Log Analytics metrics |
| `logs` | Cursor or time-window query over approved tables | Heimdall | Log Analytics KQL, platform diagnostic logs |
| `guest-logs` | Incident-triggered and bounded periodic coverage check | Heimdall | Windows shutdown events, Linux syslog |
| `network-config` | Change-driven plus complete reconciliation | Heimdall | NSG rules, VNet peering, route configuration |
| `cost` | Alert-driven plus daily reconciliation | Njord | Cost Management, budgets, Advisor cost recommendations |
| `recovery` | Event-driven plus scheduled readiness probe | Vidar | Backup vault state, restore rehearsal, replication lag |

Adding a source family requires a reviewed registry entry, an accountable agent, a provider-neutral
result normalizer, a bounded query policy, focused tests, and an update to both language versions
of this document. Runtime permissions alone never create a source entry.

## Campaign contracts

### Source registration

The version 1 source registration includes:

- a stable source id and observation domain;
- one accountable Pantheon agent and one mechanical producer;
- whether the source is required;
- wake interval, lookback, and timeout;
- maximum targets, result rows, and response bytes; and
- one implementation-owned query or promoted-state adapter selected by source id.

Provider code owns immutable query templates, permission interpretation, cursor behavior, and
redaction. Adding executable query text or provider endpoints to the catalog is not supported.

### Source result

One due source attempt persists as `started` and then `completed`, `degraded`, or `failed`.
`unavailable` is a freshness result, source-specific coverage explains why, and a not-due source
returns its prior result with `skipped=true` only in the process summary. The durable current state
records revision, source id, domain, campaign id, status, coverage, freshness, evidence count,
duration, bounded reason codes, timestamps, and an optional bounded cursor. It excludes resource
ids, subscription ids, principal ids, endpoints, raw queries, raw provider payloads, and log bodies.

`unavailable` is an expected evidence state for missing configuration, authorization, retention,
or provider capability. `failed` is reserved for an unexpected contract, persistence, or provider
failure. An empty successful result means the approved query completed and found no matching
records; it never means that an unqueried source is healthy.

### Service Health event lifecycle

The `service-health` source reads every event type in a 30-day window and keeps one lifecycle
record per tracking id and hashed subscription scope. It reads the tracking id, event type, status,
title, event level, impact start time, last update time, and the affected services and regions, each
bounded in length. It never stores the free-text body.

| Observation | Result |
|-------------|--------|
| New `Active` event | Opened and alerted |
| Still `Active` | Updated without another message |
| `Active` in another subscription | Added to the same alert; sent again only when the alert was already acknowledged |
| Explicit `Resolved` status | Resolved through the alert resolve path when no subscription is affected anymore |
| `Active` after `Resolved` | Reopened and alerted |
| Event absent from the read | Unchanged; absence never resolves |
| Failed or truncated read | Unchanged; recorded as a source gap |

| Event type | Alert kind | Severity |
|------------|------------|----------|
| `ServiceIssue` | `service_health_outage` | Critical |
| `SecurityAdvisory` | `service_health_security_advisory` | High |
| `PlannedMaintenance` | `service_health_planned_maintenance` | Low |
| `HealthAdvisory` | `service_health_advisory` | Low |
| `Billing` | `service_health_billing_notice` | Low |
| Any other value | `service_health_unclassified` | Low |

Low alerts are recorded for the Console without webhook or email dispatch. Only active
`ServiceIssue` events count as degraded items, and one outage counts once however many subscriptions
it affects. An alert resolves with its event, also after an operator acknowledged it.

One event is one alert for every subscription it affects. After each cycle Core compares the active
events of all scopes with the open alerts, and merges alerts that an earlier version raised per
subscription without sending a message. The alert names the affected subscriptions, services, and
regions.

The affected resources come from one Azure Resource Graph query over `servicehealthresources` per
cycle. The alert keeps a short list of resource IDs and the full count, and nothing else about them.
It never infers a resource from a service or region:

| Answer | What the alert says |
|--------|---------------------|
| Resources named | The resources and their count; those outside the allowed resource groups are only counted |
| No resource named | Azure names no resource for this event |
| No resource named for a security advisory | Azure names no resource, or the identity lacks the role that Azure requires for security advisory details |
| Failed or partial query | The earlier answer stays; without one, the resources could not be read |

State is stored in `state_kv` under `observation-campaign:service-health:<scope>`, so resolution also
works after a restart. It holds at most 256 events per scope and drops the oldest resolved entries
first. A listing that exceeds the page limit, or whose next link cannot be followed, reports
`partial_degraded`. An unparseable event, a full state map, or a failed state, ontology, or alert
resolution write also degrades the source with a bounded reason code. Ontology writes need the
`ServiceHealthEvent` and `affects_scope` types registered by migration `0012`, and a resource already
recorded for the subscription scope.

The Console Advisor screen and chat read this state without changing it. They report no active
events only when every tracked scope has a complete read within the source freshness budget, and
otherwise label the view as out of date, partly missing, or not measured. The state row decides
status and completeness; the `ServiceHealthEvent` ontology row only adds the title and times.

### Resource and backup alerts

A lasting problem has one alert per affected thing, so two problems never hide each other. The stored
alert decides whether people hear about it, so neither time nor a restart of Core repeats a message.

| Observation | Alert |
|-------------|-------|
| Resource `Unavailable` or `Degraded` | One alert per resource |
| Last finished backup or restore job of an item failed | One alert per protected item and operation |
| Recovery Services vault in the `Failed` provisioning state | One alert per vault |
| Certificate, secret, or key that ends soon or has ended | One alert per certificate, secret, or key |
| Quota, subnet, or outbound ports almost used up, or outbound connections that fail | One alert per quota, subnet, or gateway |
| Inbound NSG rule that opens port 22, 1433, 3389, 5432, or 6379 to the internet | One alert per rule |

A message is sent when a problem begins, begins again after it ended, or gets more severe, when a job
fails again after an operator acknowledged the earlier failure, and when an NSG rule opens a further
port. Otherwise the alert is updated without a message. It ends when Azure reports the resource as
available, a later job of the item succeeds, or a complete read no longer lists the failure or the open
rule. An unknown state, an unread vault, stale NSG rules, and an incomplete list end nothing.
Azure stops listing the state of a deleted resource. Its alert ends when Azure reported the deletion of
exactly this resource and the inventory no longer holds it. A missing resource alone ends nothing.

Alerts of the same kind and severity that begin in the same cycle share one message per subscription,
which lists each of them. The message leaves in that cycle and never waits for further alerts. Chat apps
get as many lines as fit and the count of the rest, and the Console keeps every record.

An NSG rule counts as open when its source is any address, also in a list or a port range. A port that an
earlier rule denies to everybody is not reported. Azure Resource Health moves the time of the last change with every read, so that time
is not used to recognize a new problem.

Core reads end dates every 6 hours and never a value. It covers uploaded and imported certificates of App
Service and Container Apps, the certificates of API Management host names, and the secrets, keys, and
certificates in every key vault. An alert begins when 30 days are left, gets more severe when 7 days are
left, and reports the end itself. For a short life, it begins when a sixth of that life is left. An
automatic renewal happens earlier, so an alert also means that a renewal failed. The alert ends when the
new date is read. What ended more than 30 days ago starts no alert. Not covered: secrets of applications in
Microsoft Entra ID, certificates inside a machine or a container, certificates uploaded to an Application
Gateway, and the keys of a vault that accepts only private connections, because Azure refuses that list.

Core reads the compute, network, and storage quotas of a subscription and the addresses of its subnets every hour,
and the outbound (SNAT) ports of NAT gateways, Standard load balancers, and Azure Firewall every 15 minutes. An
alert begins at 85 percent, gets more severe at 95 percent, and ends below 75 percent, so a value that moves around
the limit does not begin it again. A quota is often requested exactly as large as needed, so it never gets more than
a medium alert. More than 50 failed outbound connections in an hour also raise an alert. Quotas below 5, subnets
with fewer than 8 addresses, and subnets with 256 or more free addresses raise none. Not covered: subnets whose
addresses Azure does not count, such as those of Container Apps and gateways.

For App Service apps from the Standard tier up, Core asks the "SNAT Port Exhaustion" check of Azure every 15 minutes,
because Azure Monitor has no metric for it. The same limit of 50 failed connections applies. Azure counts about 15
minutes late. Ports that are all in use raise no alert without failures, because App Service gives an instance more
when it can. Not covered: apps in the Free, Shared, Basic, Consumption, and Flex Consumption plans, where Azure does not
offer the check.

Core also compares every deployed AI model with its limit of tokens and requests a minute every 15 minutes, using the
highest five minutes of the last hour and the same percentages. Azure counts the longest possible answer against the
limit and can refuse requests earlier, so refused requests raise an alert as well: 20 or more in an hour that are at
least 1 percent of all. The model account that FDAI itself uses is always read, also outside the chosen resource
groups, and its alerts are more severe, because the chat and the judgement of FDAI stop without it. A deployment with
reserved throughput has no such limit, so only its refused requests are reported. Not covered: a model account of FDAI
in a subscription that FDAI does not monitor, and the regional allocation of model quota, which is normally full.

## Permission and coverage model

The campaign evaluates configuration, authorization, reachability, retention, and freshness
separately. Each registered source reports one of these coverage outcomes:

| Outcome | Meaning |
|---------|---------|
| `ready` | The source is configured, authorized, reachable, and within its freshness budget. |
| `partial` | Some approved scopes or partitions completed while others did not. |
| `unauthorized` | The read identity lacks a required permission for an approved scope. |
| `unconfigured` | A required endpoint, workspace, diagnostic setting, or provider binding is absent. |
| `unreachable` | Transport or provider readiness failed inside the bounded attempt. |
| `retention-gap` | The requested window exceeds authoritative source retention. |
| `stale` | The latest complete result is older than the registered freshness ceiling. |

The runner continues independent sources after an expected denial or failure. The aggregate is
`completed` only when every required source is `ready`; otherwise it is `partial`. One-shot mode
returns success only for `completed`, while loop mode records the partial result and keeps running.
No missing source becomes a zero count, healthy state, or permission inference. The promoted-inventory probe classifies an explicitly unavailable source before requiring measured counters; ready coverage requires explicit valid freshness and boolean truncation metadata.

## Collection policy

- **Source-native push first:** Event Grid, Diagnostic Settings, and native alerts continue through
  their typed ingest paths. The campaign reports their configured pull or promoted-state coverage.
- **Cursor recovery:** Pull readers close gaps with persisted source cursors and commit a cursor
  only after the terminal result is durable. Activity Log recovery requests timestamp-only closed
  windows, checkpoints only a fully read window, and immediately continues an explicit
  `source_catchup` state without accelerating unrelated failures.
- **Provider cooldown:** Persist the latest `Retry-After` or Cost Management retry deadline in UTC, including valid hints beside malformed companion headers. Neither restart nor catch-up can retry before it, and a short hint never shortens the registered interval. Malformed retry state blocks that source explicitly.
- **Complete reconciliation:** The authoritative inventory CLI performs the full ARG/ARM promotion
  through the same due gate in local and deployment. The campaign observes that promoted graph;
  configuration, cost, and recovery probes execute their own bounded registered reads.
- **Server-owned queries:** Periodic KQL, metrics, Activity Log, and provider requests come only
  from reviewed templates. Models and browsers cannot supply executable query text.
- **Bounded fan-out:** The runner executes at most four provider calls concurrently and applies
  source-specific target, row, byte, time, and cost limits.
- **No authority gain:** A campaign summary cannot approve, execute, or raise autonomy. Each
  capability continues to lower confidence or autonomy from its own source-native evidence gate.
- **No in-process retry sleep:** A throttled or failed source records its terminal coverage and is
  retried by the next due wake. This keeps one source from extending the campaign deadline.

## Runtime parity

Local and deployed profiles use the same campaign package and serialized source catalog. They make
the same due decisions from durable state and emit the same normalized results and operational
activities.

| Binding | Full-stack local | Deployment |
|---------|------------------|------------|
| State and cursor store | Loopback PostgreSQL | Service-owned PostgreSQL |
| Azure credential | Current approved local read credential adapter | Dedicated read-only Managed Identity |
| Event transport | Local Redpanda Kafka wire | Event Hubs Kafka wire |
| Scheduler | Local job runner | No root-stack runner for the campaign Job; the Core service runs its own observation loop, not claimed equivalent |
| Source catalog and behavior | Same | Same |

Changing execution venue must not change source membership, intervals, limits, fallback order,
reason codes, freshness, cursor, normalization, or Agent Activity semantics. A source that
is unavailable in one venue stays visible as unavailable rather than disappearing from the
campaign.

## Agent ownership

- **Huginn:** Owns external signal ingress, inventory, and Activity Log normalization. Campaign
  summaries make that accountability visible but do not impersonate a running agent.
- **Heimdall:** Owns source coverage, freshness, health, metrics, logs, network observations, and
  deterministic correlation through source-native paths.
- **Njord:** Owns cost and budget observations.
- **Freyr:** Owns capacity observations derived from approved metric sources.
- **Vidar:** Owns recovery readiness and rollback-path observations.
- **Saga:** Audits campaign and source-result evidence without becoming the provider reader.
- **Forseti:** Judges findings only after evidence reaches the typed control loop. It never runs a
  collection campaign.

The scheduler, runner, adapters, persistence store, and Operator projection are mechanical
components. They carry no judgment, approval, or execution authority.

## Agent Activity presentation

Every source attempt publishes a bounded `agent.operational-activity` summary after its durable
transition. Schema `1.3.0` separates stable `activity_instance_id` from transition idempotency and
adds only privacy-bounded presentation facts: a registered summary key, safe scope class, optional
target count, typed result count and unit, result state, source cutoff, and optional start and
completion times. `result_state` distinguishes a measured zero from a result that was not recorded
or could not be obtained. An empty reason-code list remains the correct successful state and is not
rendered as missing evidence. Raw log lines, cloud identifiers, query text, identities, and
provider errors remain outside the shared activity stream.
Resource-aware handler lifecycle rows use the separate `agent.state` stream contract. They may
retain one bounded logical Resource reference and display name for the exact event being processed,
but they do not add target identity to this campaign's aggregate `agent.operational-activity`
records or reinterpret a source coverage count as resource evidence.
The durable source state and transition audit keep
`actor: fdai.delivery.observation_campaign` as mechanical provenance and copy the source catalog's
accountable Pantheon member into `owner_agent`. This ownership metadata grants no publishing,
approval, or execution authority.
Each transition also records `record_kind: source_observation`, the campaign correlation, source
target, source status as its outcome, `shadow` mode, and a revision-bound idempotency key. These
fields let the read-only Audit workspace present source evidence without treating the transition as
an action dispatch, rollback, or managed-resource effect observation.
An ownerless legacy state is reusable only when its original built-in source id has one fixed
owner. A custom or reassigned source is collected again before reuse; a removed ambiguous row is
withheld from Agent Activity instead of being assigned by domain.

Failed terminal and started projections set `evidence_count` to zero and leave `result_count`
absent even when source rows contain partial counts. Pre-terminal or pre-failure work is not
completed evidence. A `started` input may omit terminal-only count and reason fields; the Operator
normalizes those omissions without relaxing terminal validation.

The Operator loads the durable current state into unsequenced Live SSE snapshots. Subsequent
operational activity uses cursor-bearing deltas on the same physical Live stream, while agent state
remains on `/agents/stream`. Snapshot and delta delivery share `activity_instance_id`, so lifecycle
transitions update one current card without a history GET. Agent Activity requests the bounded
retained history only when the operator explicitly opens that route.
Passive scheduler wakes that skip every source do not appear as new work rows and preserve the last
coverage result instead of inventing a healthy state.

The shared `agent.operational-activity` contract (schema `1.2.0`) also declares one kind outside this
campaign: `assurance-twin.posture`, reserved for a computed Assurance Twin posture report or ambient
change review ([assurance-twin.md](assurance-twin.md#module-placement)). It never uses
`observation_domain` and is never produced by `observation-campaign-job`, so it does not enter the
per-domain source-coverage check above. The Console activity decoder accepts schema `1.2.0` and
rejects the `assurance-twin` producer on any other kind. No shipped component publishes this kind
today: the Assurance Twin recorder that builds it is unbound because no trusted producer computes
twin findings yet, so the campaign stream carries no `assurance-twin.posture` rows.

## Failure behavior

- A source denial produces `unavailable/unauthorized` and does not stop unrelated sources.
- A provider `429` records `degraded/source_throttled` without sleeping or extending the campaign
  budget; the next due wake retries it.
- A malformed result fails that source and cannot enter normalized evidence.
- A process loss leaves the claimed run recoverable from durable state; restart never assumes the
  provider operation completed.
- A stale or partial required source remains explicit for operators and source-native evidence
  gates; the campaign summary itself is not a risk or approval decision.
- Persistence failure prevents cursor advancement and activity publication for that transition.
- Broker failure cannot roll back durable source truth; the next snapshot hydration restores it.

## Validation and release gates

Implementation is complete only when focused tests prove:

1. all registered due sources are attempted exactly once per idempotency key;
2. source failures remain isolated and produce an aggregate partial result;
3. cursors advance only after durable terminal persistence;
4. local and deployed compositions use the same catalog digest and runner behavior;
5. unauthorized and unconfigured sources remain visible and never become healthy or empty;
6. row, byte, target, concurrency, lookback, and time limits are enforced;
7. activity records contain no raw evidence, cloud identifiers, identities, or authority;
8. snapshot-first and live Agent Activity delivery deduplicate by activity id; and
9. a governed local run and a governed deployed run cover the same registered source set.

Promotion to `validated` requires both runtime artifacts. Unit, integration, and browser tests prove
implementation but do not substitute for deployed source reachability evidence.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/operations/observation-campaign.md) |
| Bounded operator investigations | [Azure Read Investigations](../interfaces/azure-read-investigations.md) |
| Detection and finding creation | [Observability and Detection](../rules-and-detection/observability-and-detection.md) |
| Provider-neutral read contracts | [CSP Neutrality](../architecture/csp-neutrality.md) |
| Local and deployed execution parity | [Runtime Parity](../deployment/dev-and-deploy-parity.md) |
| Azure identities and Diagnostic Settings | [Deploy and Onboard](../deployment/deploy-and-onboard.md) |
