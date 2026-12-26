---
title: Operator Console - Incident Roster and Fix History
---

# Operator Console - Incident Roster and Fix History

> Focused owner document extracted from [operator-console.md](operator-console.md) section 13.5.

### 13.5 Incident roster and fix history

The thin SPA exposes a first-class **Now > Incidents** panel. It is the
roster-first entry point for incident response: an operator can find active or
resolved incidents before knowing a correlation id, select one, and inspect
its remediation history. The existing Audit and Trace panels remain the
record-level and end-to-end drill-down surfaces.

Bounded semantic context reserves its budget from the latest turn backwards, then restores
chronological order. A long earlier answer cannot evict the latest server-bound Incident identity
or the operator's latest correction. Context never grants read or action authority.

The API contract is:

| Route | Purpose |
|-------|---------|
| `GET /incidents?status=active|resolved|all&limit=<n>&cursor=<opaque>` | Return incident summaries newest activity first. |
| `POST /incidents/{correlation_id}/interventions` | Queue one authenticated, exact-state Incident intervention without managed-resource execution authority. |
| `GET /audit?correlation_id=<id>&limit=<n>&cursor=<opaque>` | Return the selected incident's append-only history. |
| `GET /audit/{correlation_id}/trace` | Reconstruct ordered correlated audit activity and any recorded pipeline stages. |
| `POST /chat/stream` | Produce a typed incident draft from natural language without creating a record; the Console shows it as a draft for review, never as an unsupported or failed answer. |
| `POST /chat/action/confirm` | Revalidate and durably queue one typed Incident creation request. |

The roster and every incident count leave out Incidents that rule violations opened, unless an operator
worked on them. A link or a search by identifier still opens such a record. `POST
/api/v1/operations/alerts/decision` on the Console records what a person decides about an open alert:
`promote` acknowledges the alert as an Incident, and `expected` acknowledges it as planned work. Core
reads a promoted alert in its next pass and opens one Incident through the audit chain. An alert that
already has an open Incident gets no second one. Both decisions need a verified operator, a reason, and an open alert;
neither changes a managed resource.

The roster query stays read-only. The authenticated detail panel can submit a bounded intervention
request, but it can never execute against a managed resource. The server exposes a non-reversible
`target_ref` only when the canonical `incident.open` record contains exactly one `resource:`
correlation key, even after that opening row leaves the bounded display history. A missing,
malformed, oversized, or ambiguous resource key keeps the intervention unavailable. The Operator
API re-resolves the exact lifecycle state before durable acceptance, and Core independently
recomputes the same target digest from its canonical Incident before it applies the request.
The Operator lifecycle owns a retry-safe intervention outbox worker, and readiness stays false if that worker stops.
Its allowlisted logical request topic is multiplexed through the physical transport and registered in the Core runtime topic set.
Core reads and writes registered logical topics only through that primary multiplexed transport; the isolated auxiliary transport never carries them.
A cross-service test requires every topic the Operator multiplexes to be registered in that set, except topics that dedicated Jobs publish on their own transport.
Core supervises the canonical consumer with its Incident registry; HTTP acceptance isn't terminal while publication or application is pending.
After HTTP `202`, the Console boundedly revalidates the selected audit history until the matching
`incident.intervention-applied` record appears. It then refreshes the roster and timeline without a
page reload while preserving queued and applied as distinct states. For `operator_guidance`, Core
re-enters the applied request through Huginn as `incident.operator_guidance.v1` only after durable
completion. The event keeps `incident_correlation: none` and `execution_authority: false`; Saga
accepts only that event type from `object.event` for accountable audit, and Forseti defers it so the
guidance cannot create an ActionRun or HIL request. Stable request-derived idempotency makes
redelivery safe if agent ingress fails after Core commits the application.

Incident creation uses a semantic draft plus typed confirmation and never adds a creation button
to the roster panel. The request is a control-plane record operation, not a managed-resource
ActionType, so it does not require shadow-to-enforce promotion and never invokes Thor.

For a recognized incident-open request, the route behaves as follows:

1. Semantic judgment requires a complete `incident_create` intent with one severity and one target,
   then returns an authority-free draft with a 10-minute expiry. No Incident exists at this point.
2. Confirm sends only `action_type`, arguments, `session_id`, and the draft idempotency key.
   Operator reloads the principal-owned source projection and rejects a stale or modified draft.
3. Operator returns HTTP `202` after durable acceptance and publishes a versioned
   `IncidentCreationRequest` on the dedicated logical topic. Core validates it and opens or reuses
   exactly one audited Incident. The `/incidents` projection, not the HTTP response, proves
   completion.

The pending proposal is bounded by a 200-character `session_id` and idempotency key. Oversized
values are rejected rather than truncated, preventing distinct identifiers from collapsing to the
same confirmation. Production stores the proposal in PostgreSQL and consumes it atomically, so
confirmation can land on another replica. The persisted draft contains the semantic input digest,
not the raw operator text.
Core derives Incident identity from both the target and the immutable source request. Redelivery of
one confirmation reuses the same Incident, while a later confirmed request for the same resource
can open a distinct incident episode.

The Rust incident list returns `not-measured` with HTTP `503` if PostgreSQL cannot supply the
projection; it does not substitute an empty list. When the Console's direct creation proxy uses
an Operator endpoint, it accepts a successful receipt only with a valid Incident ID and an explicit
creation response or persisted replay. A transport failure, HTTP `202`, or an incomplete success
body leaves creation unconfirmed. The Console never retries those responses as a separate database
write.

When the Console direct database path receives no `idempotency_key`, it treats each
request as a new creation, even if requests arrive in the same millisecond. To retry
an unchanged request without creating another Incident, supply and reuse the same
key for the same authenticated operator.

Missing values return `incident_details_required`; cancellation returns
`incident_creation_cancelled`. An unrelated action command continues through
the existing Bragi-to-Huginn typed proposal path. An allowlisted agent uses the
same built-in workflow with member-event evidence and a reason, but does not
impersonate an operator or bypass the incident registry.

The same authenticated route accepts only exact lifecycle command grammar;
it does not guess from free-form status prose:

- `transition incident <uuid> to <state>` or
  `incident <uuid> 상태 <state>으로 변경`
- `assign incident <uuid> to <oid>` or
  `incident <uuid> 담당자 <oid> 지정`

Both require a nonblank conversation `session_id`, Contributor capability, and
the registry's persisted expected-state check. Illegal edges, unknown ids, and
cross-replica conflicts return `incident_lifecycle_rejected` without changing
the canonical incident.

`correlation_id` is the investigation key used to join evidence; it does not by
itself prove that an Incident lifecycle record exists. The Incident roster, attention stream, and
outcome cohorts admit a correlation only after a canonical `incident.open` audit entry exists.
Audit, Trace, and RCA continue to expose operational correlations that have not entered the Incident
lifecycle directly from their bounded evidence readers; those correlations do not consume temporal
Incident projection rows. The temporal projection retains a durable canonical Incident id, display number, opening
time, latest lifecycle state, and optional ticket id independently from its 100-row presentation
history, so an old opening row cannot make a real Incident lose its identity.

The Rust canonical Incident consumer stores its checkpoint in PostgreSQL for each broker stream,
topic, and partition. On first startup it starts at the current end of the stream, as before. On
restart it uses the stored checkpoint and advances only after Saga has recorded the canonical
event or the current projection proves that a competing open is already covered. If storage is
unavailable or the checkpoint is outside Kafka retention, it does not skip ahead. The checkpoint
does not grant authority or change how other event types are consumed.

The projection can attach a row without a top-level correlation only when its `event_id` equals an
already-known correlation, or when an explicit incident lifecycle link resolves to exactly one
correlation. Ambiguous rows stay unattached; the read model never invents an association from a
resource name. For a pending HIL item, the projection may read its server-owned park record to
recover rule severity and category; it does not rewrite the append-only audit row. Canonical
lifecycle state is authoritative. A denied, abstained, or failed remediation does not by itself
claim that the underlying Incident is resolved.
Local Operator API audit fixtures carry explicit sample provenance and stay visible
in Audit, Trace, and Agent activity. They are excluded from the operational
Incident roster, so a normal or within-threshold monitoring sample cannot look
like an opened Incident.

Each incident summary includes `involved_agents`, derived server-side from the
recorded `producer_principal`, canonical action owner, and stage ownership. The
Agents surface hydrates this durable incident snapshot first, then applies
newer `/agents/stream` stage deltas. This keeps a newly opened tab consistent
with Incidents while preserving live stage transitions.

The summary title also remains server-owned. The projection uses an explicit recorded `title`,
`summary`, or rule id first. When those fields are absent, it builds a bounded subject from the
recorded `signal:` and `resource:` correlation keys. An Azure resource id contributes only its
resource type and final resource name, so the roster can show a subject such as
`storage-example: Resource inventory changed` without exposing the complete path.
When no correlation key was recorded either, the projection composes a `recorded_subject` from the
recorded operational target and reason, reading each entry and then its audit-envelope `payload`, so
a governed abstention reads as `checkout: No response rule matches`. Only an
incident with no recorded subject evidence at all falls back to its event id; the browser does not
invent a replacement title.

Machine-derived titles also carry optional `title_presentation` metadata derived from the same
recorded fields. Its closed template kind, short subject, subject kind, canonical signal or reason,
English fallback label, and sanitized technical reference let the Console render an
operator-readable title in the active locale without parsing the raw title or claiming a cause that
was not recorded. Recorded titles and summaries remain verbatim. The roster keeps the technical
reference and Incident number as supporting identifiers, while the detail view uses the
operator-readable title as its accessible heading.

When the roster shows that identifier fallback, it shows the `correlation_id`, which is the same
identifier that the Audit, Trace, RCA, and dossier links resolve. A server-owned `incident_id`
remains visible in the detail evidence list rather than in the roster, so the identifier an operator
copies from the roster always resolves.

#### Selective Azure SRE Agent adoption

FDAI adopts the operator-facing strengths documented for Azure SRE Agent without adopting its execution model:

| Observed practice | FDAI adaptation | Preserved boundary |
|-------------------|-----------------|--------------------|
| [Rich incident cards](https://learn.microsoft.com/azure/sre-agent/incident-platforms#rich-incident-cards) | Show an operator-readable title, description, source platform and id, severity, source status and time, response-plan reference, and source-detail link only after a server-owned trust marker. Add `title_source`; mark identifier fallback as `Title unavailable` instead of presenting a GUID as the subject. | Canonical lifecycle state stays separate from source-platform status, and every displayed field remains recorded evidence. |
| [Investigation threads and session insights](https://learn.microsoft.com/azure/sre-agent/review-agent-insights) | Project bounded `initial`, `progress`, `issue`, `success`, and `resolved` milestones with evidence references, explicit gaps, evaluation, and an inert learning candidate. | A conversation transcript is not evidence; independent effect verification, not self-evaluation, closes recovery or promotes learning. |
| [Response plans](https://learn.microsoft.com/azure/sre-agent/response-plan) | Preview historical matches before activation, pin the plan revision, expose enabled state, and merge repeated alerts under an explicit cooldown and deduplication key. | A plan routes investigation only; typed `ActionType`, risk, approval, executor, rollback, and audit gates still decide every state change. |
| [Incident value tracking](https://learn.microsoft.com/azure/sre-agent/track-incident-value) | Measure agent-mitigated, agent-assisted, human-mitigated, pending, and time-to-mitigate cohorts with exact windows, denominators, and incident drill-down. | No aggregate claims success without authoritative terminal state and independently verified outcome evidence. |

> FDAI does not adopt arbitrary Azure CLI writes, default autonomous response plans, or permission-as-authority behavior from Azure SRE Agent run modes. The seven safeguards and separated judge, approver, executor, observer, and auditor roles remain authoritative.

Missing correlations remain missing. The projection treats empty values and historical `None` or
`null` string sentinels as absent, so unrelated audit-only rows cannot form a synthetic Incident.
A correlation group is admitted to temporal Incident storage only after the canonical lifecycle
records `incident.open` with a nonblank Incident id. Generic audit traffic, including platform
housekeeping, remains available to Audit, Trace, RCA, and Agent activity without creating an
Incident projection row or entering the roster and outcome denominator.

The cohort panel discloses its own bound. The projection reports `matched_total`, the number of
incidents the snapshot matched before the 500-incident measurement bound, so the panel can state
`500 of 1557 matched` and how many matched incidents it did not measure. `matched_total` is null when
the caller could not observe it, and the panel then reports only the measured count instead of
inferring a remainder. The observed range is labelled as the activity range of that bounded sample,
not as a chosen measurement window. A median time to mitigate with no independently verified outcome
renders as unavailable with that reason rather than as an empty value.

The roster returns summaries only. It does not embed every audit row, and the
cursor bounds each server-side page. Selection performs a separate filtered
GET for history. Every route is Reader-gated and returns `405` for mutating
verbs. The panel provides links to Audit and Trace but no execute, approve, or
rollback button; those operations remain in remediation PRs and ChatOps.

Incident creation, each legal state change, and requested roster summaries are
eligible for A2 operational notification. Replayed opens and same-state
transitions do not notify twice. Lifecycle messages contain the incident id,
severity, and normalized state, but omit free-form reason text and resource
correlation keys. A roster notification is bounded to 20 ids and links back to
the complete `/incidents` view. Event-specific `audit_id` values keep channel
idempotency from suppressing later transitions. Durable sent checkpoints and
startup replay retry any notice missed by a crash. Before delivery, replicas
compete for an atomic claim token with a bounded lease; only one sends, and
only that token can mark the notice sent or release it after failure.
Unresolved channels fall back to the HIL escalation sink.

Incident alert subscription follows the channel-as-audience contract in
[channels-and-notifications.md](channels-and-notifications.md): membership in
the configured A2 operations channel determines who continuously receives
open, transition, roster, and SLA-breach notices. The console does not create
per-user direct-message subscriptions. Assignment and external ticket linkage
remain authenticated write-direction chat/tool operations and appear as audit
history; the read-only roster surfaces the linked `ticket_id`.

The Incident current-situation projection keeps A2 operational notification delivery separate
from A1 human-approval delivery. A latest failed `notification.route` or
`notification.escalation` record can establish alert-delivery failure. A recorded
`hil.request.dispatch_unavailable` or `hil.request.dispatch_failed` establishes only that the
parked approval request was not delivered through an approval channel; it does not imply that the
A2 operations channel is unavailable. The Console keeps human input required, links to Approvals
and Settings > Integrations, and treats the audit event as historical delivery evidence rather
than current adapter health. Current sanitized integration readiness remains owned by the runtime
Settings projection.

The roster accepts optional bounded `q`, canonical `vertical`, and `severity` filters, and the audit
route applies `mode`, `tier`, `action`, `outcome`, `vertical`, and bounded
`window=<n>d` filters on the server before cursor pagination. An analytical
deep link therefore searches the complete filtered result set rather than
filtering only the first browser page. `severity` accepts `critical`, `high`, `medium`, `low`, and
`unknown`; the projection buckets `sev1` through `sev4` onto those canonical values and never
filters in the browser. The console exposes both as select controls with an explicit any-value
option and a clear action, so a filter that arrived through a deep link can be removed without
editing the URL. Search splits a normalized query into literal whitespace tokens and requires every
token to occur in the bounded recorded evidence that can form a displayed subject: correlation and
event identifiers, title, summary, rule references, correlation keys, resource id or type, reason,
stage, and their audit-envelope payload equivalents. It does not apply SQL wildcard semantics or
search arbitrary payload fields. Search, status, vertical, and severity are part of the cursor
identity and the same-snapshot outcome cohort, so changing any filter invalidates a stale cursor and
cannot mix page or metric populations.

Overview audit KPIs aggregate the newest 500 audit rows in both the in-memory
and Postgres read models. `GET /kpi` returns that immutable sample as
`audit_sample` with inclusive `from_seq` and `through_seq` bounds, `row_count`,
and `limit`. Every Overview link to Audit carries those bounds, and `GET
/audit` applies `from_seq` and `through_seq` before dimension filters and
cursor pagination. Operators can therefore enumerate the same append-only
sample that produced the displayed count or ratio even after newer rows
arrive. `hil_pending` remains a separate current queue projection and is not
part of the audit sample. Tier keys and tier filtering use lowercase canonical
values (`t0`, `t1`, `t2`).

The SPA renders the incident roster as a semantic list of selection buttons.
The selected button exposes `aria-pressed`, and every button points to the
incident detail region with `aria-controls`. Unknown top-level URLs are replaced with canonical
`/overview`, so one visible screen cannot create multiple conversation caches
under typo paths.

Explicit child-view and entity identifiers fail closed. When a URL names an
unknown workflow, ObjectType, LinkType, ActionType, agent, audit entry,
architecture view or resource, incident correlation, promotion reason, IAM
tab, or live event, the console preserves the requested value and renders an
unavailable or waiting state with valid recovery links. It never substitutes
the first row, default workflow, default view, or another entity's evidence.
Only a URL with no explicit identifier can select the documented default.
ActionType directory filters are canonical URL state (`q`, `category`,
`trigger`, and `execution`) and remain intact when an operator selects an
action, so refresh, back navigation, and shared links reproduce the same list.
Blast-radius query drafts write `target`, `depth`, and `links` to the URL
without running the simulation; `links=none` preserves an explicitly empty
selection until the operator chooses a valid traversal set.
Opaque entity identifiers also remain byte-for-byte stable across canonical
URL replacement and nested drilldowns. In particular, Process ids are encoded
but never lowercased or slugified, and a workflow step link preserves its
catalog ownership group. Manual RCA and Trace lookups first write the submitted
correlation id to the canonical URL; editing the input invalidates any earlier
response so evidence cannot appear under a different identifier.

Write-direction forms keep one idempotency key for one unchanged operator
intent. A transport failure or lost response therefore retries the same key;
changing the target, parameters, or justification rotates it, and a confirmed
success retires it. Daily briefing subscription creation derives a stable
principal-scoped subscription identity from that key and returns the existing
record for an identical retry. Access requests, IAM role requests, and governed
Python runs use the same rule. Batch document upload locks collection, purpose,
storage mode, consent, and selected files until completion, and stops issuing
new requests after the route unmounts.

Canonical source mutations and derivative ontology projections have separate
success boundaries. A committed workflow definition or binding returns the
source-store result even when its immediate ontology projection fails. The
PostgreSQL source transaction enqueues the corresponding projection recovery
record, so a retry never misreports a committed create as a conflict or a
committed delete as not found.

Agent runtime state also requires observed evidence. Before an agent state frame or durable incident
projection attributes work, Agents, Agent Activity, and Pantheon render it `unobserved`, not `idle`
or ready. The fixed runtime-binding map doesn't prove consumer health. A headless Pantheon publishes
health-derived `agent.runtime-state` heartbeats, and the Operator API marks only live, non-error agents
`idle` or `watching`. Deployment schedule status stays unavailable until a scheduler supplies it.

The Capabilities route is an inert catalog projection with `source=static-catalog` and
`execution_eligibility=false`; entries describe side-effect classes, roles, and default modes.
Catalog presence doesn't prove provider binding, runtime health, or execution permission. The
Skills route projects installed skill and governed bundle metadata, ordered members, compatibility,
eligibility, references, and bounded diagnostics from `GET /skills`, with no lifecycle or mutation control.
Bragi uses the same Reader-gated disclosure; content reads recheck trust and budgets, while execution decisions stay with composition, RBAC, verification, and the risk gate.
Approved source evidence is available through GET routes under `/api/v1/skill-sources`, but the
current SPA Skills route reads `/skills` and does not yet consume those routes. A future read-only
source view can browse, search, inspect quarantine, and check disabled update candidates. Candidate
approval and source revocation remain separate authenticated POST routes for Approver and Owner
automation. The Skills panel provides no lifecycle control. See
[skill-source-management.md](skill-source-management.md).

Operational read surfaces render provenance from their payload instead of
static claims. Scheduler Runs shows its ledger `source` and `durable` flag; LLM
Cost shows `latest_occurred_at`; Settings Models shows the generated snapshot
filename and `as_of`. Missing fields render unavailable or fail contract
decoding. The browser doesn't infer durability, freshness, or provider health
from a route name, environment mode, or configured default.

Exact entity lookups filter on the server before page limits. Incident
correlation links, Audit entry links, and Approval searches therefore resolve
beyond the first roster page instead of reporting a false absence. Approval
search remains unavailable to count-only roles so filtered totals cannot leak
hidden queue content. An exact Incident result joins the visible roster only when its analytical
snapshot matches the current roster snapshot; a concurrent snapshot change stays unavailable
instead of mixing evidence revisions. Independent sources are isolated: an optional principal
workflow projection cannot hide the built-in workflow catalog, and an unused
analytics source cannot replace another hub with an error screen. Report render
and PDF failures stay local to the selected operation and do not remove the
catalog or variable editor; late downloads are discarded after route changes.

Diagnostics distinguishes process liveness from an authenticated KPI read
path. A successful `/healthz` response never claims that operational data is
healthy. Likewise, last-observed agent frames remain visible as history, but
Engaged, Watching, and Idle are current counts only while the agent stream is
open. Canvas visualizations provide an equivalent keyboard and screen-reader
resource selector, and composite tab widgets move DOM focus together with
roving selection.

Time-bound and aggregate evidence remains conservative while a route stays
open. Approval and Operator Memory rows cross their recorded TTL boundary
without requiring a reload; Architecture continuously advances snapshot age
while retaining the server's snapshot freshness verdict. A missing tier
measurement is unavailable, not measured zero. Scope eligibility counts only
`included` entries. A multi-datasource report has a known aggregate evidence
time only when every source supplies one, and then uses the oldest source time.
Mixed-currency LLM cost groups are labelled non-additive and never displayed as
a single-currency total.
Scope groups explicit monitoring and action entries under each recorded
subscription; it doesn't derive inherited authority, and every level links to Architecture.

The Process list follows the same rule with `source`, nullable `synthetic`, and
nullable `durable`. The local seeded runtime reports
`synthetic-dev/true/false`; production reports `postgres/false/true`. Process
status, journals, and dynamic views remain server-owned, but a current render
doesn't erase how the underlying snapshot was produced or stored.

The selected incident detail keeps the summary and evidence layers separate. It shows alert
lifecycle, agent work state, pending user input, server-owned incident and ticket ids, disposition,
verdict, vertical, mode, timestamps, and history count before the remediation timeline. One compact
response-routing section orders recorded severity, involved agents, the governed human-ownership
mapping, and autonomy mode. Missing values render unavailable; the browser doesn't infer impact,
people, ownership, or recovery. The detail links to the correlation-scoped **Incident RCA Dossier**
in History > Reports.

The remediation history presents each audit row as a plain-language event. It uses recorded
`summary`, `detail`, or `reason` text first, then a recorded tiered verdict, then a deterministic
template for known lifecycle, notification, human approval, and audit event kinds. A tiered verdict
reads its own `<tier>_outcome`, `<tier>_reason`, and `<tier>_cause` fields for `rca`, `t1`, and `t2`,
so an abstained hypothesis reads as `Root-cause analysis recorded abstained: T2 reasoner abstained.`
instead of restating the action kind. Known acronyms survive humanization, and a server value with
no catalog entry renders as a humanized token rather than its catalog key. The responsible agent
comes from a recorded `producer_principal`, Pantheon actor, or the canonical stage-owner mapping. A
non-agent runtime is labelled as a responsible service instead of being attributed to an agent. Each
row retains the exact machine `action_kind` as secondary text and shows at most five recorded facts.
Raw entry JSON is omitted from Incidents; the correlation-scoped Audit link remains the complete
record surface.

The current-situation block adds the newest recorded reason that a governed response abstained,
denied, or failed, taken from an entry whose verdict or action kind records that stop. The console
quotes that blocker; it does not translate a reason code into a remediation instruction, and it
renders no blocker line when no stopped entry recorded a reason. Accountable agents render as a link
only when the projection recorded at least one agent, so a placeholder is never a navigation target.

Overview keeps every required analytical section visible when autonomy
measurement is absent or malformed. It renders an explicit unavailable state
instead of removing the section or inferring zero. When evidence is present,
the success surface includes cost per resolved event, mixed-model
disagreement, verifier failure, shadow divergence, the measurement window,
sample size, confidence, and the named source. **History > Reports** renders
the declarative reporting catalog and its server-owned widget evidence.
Synthetic measurement can illustrate the analytical shape, but it cannot
decide operational health, increase the attention count, or create failed-guard
drilldowns. Overview and Control Assurance treat synthetic guards as unknown
for operational posture while continuing to label their source, window, sample
size, confidence, and source timestamp. A zero-event vertical renders its
resolution rate as unavailable instead of inferring 0%. Overview loads the
required audit KPI and independent optional cost, promotion, and autonomy
projections concurrently; only the documented unavailable statuses degrade an
optional projection. Analytical tab and comparison links preserve the current
query. Failed guards and T2 leading indicators add canonical `guard` and
`indicator` filters, and an unknown filter value renders unavailable instead of
selecting another row.

Contract rules (enforced by `console/src/routes/view-contract.test.ts`):

- **Every publishing route MUST declare `purpose` and `glossary`**, composed
  from the shared catalog `console/src/deck/glossary.ts` so a term means the
  same thing on every screen. A route that publishes a snapshot without them
  fails the build - an under-described screen can never land silently.
- **Causal fields stay in `records`.** `detail`, `summary`, `reason`, `tier`,
  and `outcome` are NOT projected away, so "why did this start" is answered by
  quoting the recorded audit narrative (and the ordered hand-off chain) instead
  of shrugging.
- The narrator resolves questions with a **screen-agnostic** chain (causal ->
  glossary / value-chip -> route enhancer -> generic record search); a new
  screen becomes explainable by declaring its vocabulary, not by adding code.
  The offline deterministic answerer (`console/src/deck/answerer.ts`) and the
  server narrator (`chat.py`) both ground term and cause answers in the same
  `purpose`/`glossary`.
- The CLI REPL and live cockpit send the same self-describing snapshot to the
  server narrator through `POST /chat`. The CLI contains no model client,
  intent router, cloud credential flow, or console-tool implementation.

#### 13.5.1 RCA view (root-cause analysis)

The read-only SPA exposes a first-class **History > RCA** panel. Given an
incident `correlation_id` (typically deep-linked from the Incidents roster,
`#/rca?correlation=<id>`), it renders the tiered, grounded root-cause
hypotheses the control loop already appends to the audit ledger, plus the
linked response plan. It is the "why did this happen, and what was the plan"
surface that pairs with the Incidents roster (13.5).

The API contract is one GET route:

| Route | Purpose |
|-------|---------|
| `GET /rca?correlation=<id>` | Return the per-incident RCA view for one correlation id. |

The route returns `404` when the correlation has no audit rows. It never turns
an unknown correlation into a normal empty RCA dossier, because that would
present missing evidence as a completed analysis.

The projection composes existing audit data; it introduces no new source of
truth. The control loop writes each hypothesis as a shadow `rca.hypothesis`
audit entry (see
[observability-and-detection.md](../rules-and-detection/observability-and-detection.md)
section 4). The panel reads the correlated audit rows and projects:

- **Root-cause hypotheses**, newest first, each with its `RcaTier`
  (`t0` direct / `t1` correlation / `t2` reasoning), confidence, cause text,
  reason, shadow-vs-enforce mode, and grounded `citations`
  (`rule` / `event` / `telemetry` / `incident` / `change` / `scenario` /
  `knowledge`).
- **Grounding state.** An ungrounded / abstained hypothesis
  (`outcome == "abstained"`, `grounded == false`) is surfaced explicitly as
  "insufficient grounding -> HIL", never as a confident cause.
- **Response plan** composed from the same correlated audit stream: the
  verdict (`auto` / `hil` / `deny` / `abstain`), the delivered action kind,
  its mode, and the rollback reference.
- **Structured T1 causal chain.** A T1 hypothesis can carry
  `causal_chain` with root/failure event ids, ambiguity, and ordered hops.
  Each hop preserves cause/effect event and resource refs, lead seconds,
  relationship, and confidence. Malformed or absent chain data renders
  unavailable instead of being partially reconstructed in the browser.

The reporting catalog includes `incident-rca-dossier`. Its required `correlation_id` variable scopes hypothesis, citation, causal-hop, response, and chronology widgets to one incident. Optional PDF delivery is owned by the independent Operator Service, arranges only the redacted server-owned report envelope, keeps unrecorded sections unavailable, performs no new RCA, and remains absent without the `pdf-report` extra.

An RCA hypothesis answers "why", never "execute": execution eligibility stays
with the risk gate + verifier. The route is Reader-gated, returns `405` for
mutating verbs, and provides links into Audit and Trace but no execute /
approve / rollback button. The projection is a pure function
(`services_rs/operator-service/src/`) covered by
`services_rs/operator-service/tests/`.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Incident lifecycle, roster projection, and Console views | implemented | `services/core-control-plane/src/fdai/core/incident/`; `services/core-control-plane/tests/core/incident/`; `console/src/routes/incidents.tsx`; focused Console incident tests | Incident state, correlation, lifecycle, roster, attention, bounded presentation, and separate A1 approval-delivery and A2 alert-delivery states have focused coverage. |
| Console Incident creation | implemented | `fdai_service_contracts.incident_creation`; `semantic_incident_creation.py`; `incident_creation_confirmation.py`; `incident_creation_consumer.py`; focused cross-service tests | A verified draft is revalidated against its principal-owned source, durably queued, and consumed by the Core Incident lifecycle. The path has no managed-resource execution or promotion dependency. |
| Server-backed roster discovery | implemented | `fdai_service_contracts.operator.IncidentQuery`; `fdai_operator_service.postgres_sql.INCIDENT_PAGE_SQL`; `console/src/api-operations-client.ts`; `console/src/routes/incidents.tsx`; focused Operator and Console tests | Search matches bounded recorded subject evidence before pagination, metrics use the same snapshot and filters, and cursors bind the normalized search with status, vertical, and severity. |
| Projection-first PostgreSQL roster reads | implemented | `operator_incident_projection`; `INCIDENT_PAGE_SQL`; Core and Operator service migrations; focused Operator and migration checks | The audit trigger retains temporal correlation versions with at most 100 recent rows plus durable canonical Incident identity. Reads admit only versions with `incident.open`, select the exact as-of versions, apply filters and `LIMIT`, then expand only selected histories. |
| Operator-readable identity and phased investigation | implemented | `incident_projection.py`; `projection_logic.py`; `postgres.py`; `incidents.tsx`; `incidents.detail-sections.tsx`; `incidents.milestones.ts`; focused Operator tests (`31 passed`), Console tests (`66 passed`), typecheck, strict mypy, Ruff, Pylance, and catalog parity | Title provenance, trusted source context, plan preview, bounded evidence milestones, and independently verified outcome cohorts are implemented without execution authority. |
| Intervention refresh and accountable agent handoff | validated | `console/src/routes/incidents.tsx`; `console/src/routes/incidents.intervention.tsx`; `fdai_core_service/incident_intervention_consumer.py`; `fdai/agents/saga.py`; `docs/baselines/incident-intervention-assurance-2026-09-15.json`; focused Console E2E and Core agent-routing tests | HTTP acceptance remains queued until the matching applied audit appears. Applied guidance re-enters through Huginn, reaches Saga audit, and cannot produce an ActionRun or execution authority. |
| RCA contracts, projection, and read-only route | implemented | `services/core-control-plane/src/fdai/core/rca/`; `services/core-control-plane/tests/core/rca/`; `services/operator-service/src/fdai_operator_service/rca_projection.py`; `services/operator-service/tests/test_operator_service_composition.py`; `console/src/routes/rca.test.ts` | The route distinguishes unknown correlations, projects recorded hypotheses and response evidence, and exposes no action authority. |
| RCA report catalog and datasource | implemented | `rule-catalog/reports/incident-rca-dossier.yaml`; `services/core-control-plane/src/fdai/core/reporting/datasources/audit_rca.py`; reporting tests | The declarative dossier and bounded audit projection exist. |
| RCA PDF format and download control | implemented | `fdai_operator_service/reporting/pdf_format.py`; Operator report routes; Console Reports control; focused PDF and route tests | The opt-in adapter renders only the existing redacted report envelope and remains absent without the package extra. |
| Governed authenticated runtime evidence | validated | `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; Console Incident, RCA, and Reports views; Operator read routes | Authenticated Browser Entra binds eight audit records and milestones, two cited hypotheses, the report envelope, a 38809-byte PDF, and no-RCA unavailable behavior to one validated source and workspace digest without execution authority. |
### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-28 | implemented | Stopped a noncanonical projection growth source. When the Kafka startup probe shared the governed ingest topic, each rejected probe appended an audit row whose correlation was `unknown`. Under the pre-canonical trigger, every such row created a new 16 KB temporal version. Composition now rejects that probe topic, and the dev runtime moved its probe to the operational topic. | `current change`; `runtime/readiness.py`; `tests/runtime/test_readiness.py`; [#1557](https://github.com/dotnetpower/fdai/issues/1557) runtime readback | Deploy the canonical projection migration so noncanonical correlations never create versions. |
| 2026-08-14 | in-progress | Adopted the implementation ledger and corrected the RCA PDF claim to target status; earlier provenance was not reconstructed. | `current change`; current incident, RCA, reporting, Operator, and Console evidence listed in the scope table. | Implement optional PDF delivery and retain governed roster-to-RCA runtime evidence. |
| 2026-08-14 | in-progress | Compared current Microsoft Learn guidance for Azure SRE Agent and accepted only its rich incident identity, phased investigation, response-plan preview, and evidence-backed outcome analytics patterns. | `current change`; [selective adoption contract](#selective-azure-sre-agent-adoption) and current Operator/Console paths in the scope table. | Implement and validate the four bounded operator-facing gaps without widening FDAI execution authority. |
| 2026-08-14 | implemented | Added server-owned title provenance, trusted source and pinned-plan context, bounded audit milestones, and same-snapshot outcome cohorts with exact drill-down while preserving FDAI authority boundaries. | `current change`; `incident_projection.py`, `incidents.detail-sections.tsx`, and task-owned Operator, service-contract, Console, catalog, and focused test paths; Operator `31 passed`, Console `66 passed`, typecheck, strict mypy, Ruff, Pylance, and catalog parity passed; 15 critique rounds left only Low findings. | Retain governed runtime evidence separately. |
| 2026-08-14 | implemented | Added optional PDF delivery for the existing Incident RCA dossier without creating another analysis or execution path. | `current change`; service-local PDF encoder, package extra, GET-only route, Console control, and pagination, escaping, source-digest, unavailable-section, no-analysis, and no-network regression checks. | Retain one exact-revision authenticated roster-to-RCA-to-report receipt. |
| 2026-08-14 | implemented | Aligned the Console RCA decoder with the server-owned newest-first hypothesis projection found by authenticated Browser assurance. | `current change`; `api-operations.ts`, `api.test.ts`, and 13 focused decoder tests. | Rerun and retain the authenticated roster-to-RCA-to-report receipt. |
| 2026-08-15 | validated | Retained the authenticated Incident roster-to-RCA-to-report/PDF receipt with unavailable source, plan, and no-RCA behavior preserved. | `current change`; `docs/baselines/incident-rca-report-assurance-2026-08-15.json`; source `014974045e70e35c26e489fa238345cf70bc3ca3` has a central validation receipt. | No remaining work for the bounded Incident SRE hardening and RCA PDF delivery slice. |
| 2026-08-15 | in-progress | Derived a `recorded_subject` title from the recorded operational target and reason, including the audit-envelope `payload`, and made the roster identifier fallback show the correlation id that every incident link resolves. | `current change`; `incident_projection.py`, `incidents.tsx`, `types.ts`, `api-operations.ts` and their focused tests; Operator `33 passed`, Console `29 passed`, Ruff, Ruff format, and strict mypy passed; replaying the projection over the local corpus of 1,562 correlation groups moved `identifier_fallback` from 1,007 (64.5%) to 5 (0.32%), and the 5 remaining groups are non-operational `read:sha256:*` reads. | Exclude non-operational correlation groups, derive milestone and next-step text from recorded RCA and T1 fields, correct the cohort window and truncation disclosure, add roster search and filter controls, preserve acronyms, and record a title on the opening audit entry. |
| 2026-08-15 | in-progress | Described RCA and tier evaluations from their recorded outcome, reason, and cause, surfaced the newest recorded blocker beside the phase next step, preserved acronyms, stopped linking a placeholder as accountable agents, and stopped rendering an unmapped catalog key. | `current change`; `incidents.timeline.ts`, `incidents.overview.ts`, `incidents.tsx`, `incident-clarity.css`, both message catalogs, and their focused tests; Console `37 passed`, catalog usage `3 passed`, typecheck, and translation freshness passed. | Exclude non-operational correlation groups, correct the cohort window and truncation disclosure, add roster search and filter controls, and record a title on the opening audit entry. |
| 2026-08-15 | in-progress | Excluded correlation groups whose every row is platform housekeeping, added a `matched_total` measurement disclosure, relabelled the observed range, and made an unmeasurable time to mitigate state its reason. | `current change`; `postgres_sql.py`, `postgres.py`, `incident_projection.py`, `api-operations.ts`, `types.ts`, `incidents.detail-sections.tsx`, both message catalogs, and their focused tests; Operator `286 passed, 1 skipped`, Console `53 passed`, typecheck, Ruff, Ruff format, and strict mypy passed; the updated page SQL run against the local corpus selected 1,557 of 1,562 groups and excluded exactly the 5 housekeeping groups. | Add roster search and filter controls, and record a title on the opening audit entry. |
| 2026-08-15 | in-progress | Added a server-side `severity` filter bound to the cursor and exposed vertical and severity as clearable roster controls. | `current change`; `operator.py`, `routes.py`, `postgres_sql.py`, `postgres.py`, `api-operations-client.ts`, `incidents.tsx`, `incident-clarity.css`, both message catalogs, and focused tests; Operator and contracts `383 passed, 1 skipped`, Console `55 passed`; the filter run against the local corpus returned 380 low, 19 critical, and 1,004 unknown of 1,557 groups. | Record a title on the opening audit entry; free-text roster search stays unavailable until a materialized subject makes a server-side filter truthful. |
| 2026-08-15 | implemented | Closed the incident subject and outcome-analytics slice after measuring that the remaining `identifier_fallback` share is 5 of 1,562 groups and that every recorded incident resolves to `correlation_subject`. | `current change`; final replay over the local corpus reports `recorded_subject` 1,001, `rule_id` 551, `correlation_subject` 5, and `identifier_fallback` 5; the 5 fallbacks are non-operational `read:sha256:*` reads already excluded from the roster. | Free-text roster search remains deliberately unavailable until a materialized subject exists. |
| 2026-08-17 | implemented | Mapped recorded incident lifecycle state onto the three statuses the roster contract admits and named `incident_lifecycle` as its source, so a `triaging` or `mitigated` incident no longer makes the Console reject the whole page. | `current change`; `incident_projection.py`; five-state focused projection test; Operator `358 passed, 1 skipped`; reverting the mapping fails that test on every canonical state. | Confirm the repaired roster renders on the authenticated local Console. |
| 2026-08-17 | validated | Confirmed on the authenticated local Console that Incidents loads again. The page renders the outcome cohorts over 500 of 1,573 matched incidents instead of the whole-page decoder rejection a `triaging` or `mitigated` state used to cause. | `current change`; authenticated Browser Entra session at `/incidents` against the local Operator API running commit `61e826092`; the recorded corpus contains `triaging` and `mitigated` lifecycle states that previously failed the page. | No remaining work for the roster lifecycle-state contract. |
| 2026-08-17 | implemented | Added server-backed Incident roster search over the bounded recorded evidence that composes displayed subjects, with exact filter identity across pagination and same-snapshot analytics. | `current change`; shared query contract, Operator route and PostgreSQL projection, Console client and route, message catalogs, and focused Operator and Console tests. | No remaining implementation work for issue #120; authenticated browser assurance remains part of the broader Console campaign. |
| 2026-08-19 | implemented | Replaced the full-history Incident grouping query with an audit-triggered temporal projection. The page query fixes the audit snapshot, selects one version per correlation, applies status/search/vertical/severity filters and the requested page bound, and only then expands each selected version's bounded history. | `current change`; [Issue #169](https://github.com/dotnetpower/fdai/issues/169); local PostgreSQL proof preserved an `open` second page through a concurrent `resolved` update while the current page reported `resolved`; Operator PostgreSQL and service-migration suites passed 117 cases. | Apply the two service migrations through the protected workflow and retain a deployed `GET /incidents` latency check. |
| 2026-08-20 | implemented | Bounded initial projection setup to one migration-snapshot version per distinct correlation instead of replaying every historical audit row. Subsequent audit inserts still close and append temporal versions through the trigger. | `current change`; `20260819_core_incident_projection.py`; focused service-migration regression check; protected run `32353562581` exposed the unbounded historical replay before Terraform apply. | Apply the corrected Core migration through the protected workflow and retain a deployed `GET /incidents` latency check. |
| 2026-08-20 | implemented | Replaced the remaining per-correlation initializer with one set-based snapshot aggregation. Event and incident anchors, normalized correlation, lifecycle state, search evidence, platform exclusion, and the newest 100 history rows are now derived in one grouped statement, while subsequent inserts retain the same temporal trigger path. | `current change`; `20260819_core_incident_projection.py`; focused migration contract; disposable PostgreSQL applied 50,000 audit rows across 10,000 correlations in 1.207 seconds and preserved the subsequent temporal transition; protected run `32357855293` proved that repeated whole-audit scans still exceeded the 20-minute migration deadline. | Apply the set-based Core migration through the protected workflow and retain a deployed `GET /incidents` latency check. |
| 2026-08-25 | implemented | Restricted the Incident roster, attention stream, and outcome denominator to correlations with canonical `incident.open` evidence while keeping audit-only operational correlations in Audit, Trace, and RCA. Durable identity and lifecycle fields no longer depend on the bounded 100-row presentation history. | `current change`; canonical Core projection migration, Operator query and summary projection, focused unit and disposable-PostgreSQL integration tests. | Apply the Core migration before rolling out the Operator reader, then retain an authenticated local roster observation. |
| 2026-08-25 | implemented | Separated recorded A1 approval-request delivery failures from A2 operational-alert routing in the Incident current-situation projection. The Console now preserves required human input, names unavailable approval delivery accurately, and links to the parked approval queue and sanitized integration readiness. | `current change`; [Issue #274](https://github.com/dotnetpower/fdai/issues/274); `incidents.overview.ts`, `incidents.tsx`, both Console catalogs, and focused Incident tests. | Configure a deployment-owned A1 channel secret when external approval-card delivery is required; an absent secret remains an explicit unavailable integration rather than an A2 alert failure. |
| 2026-09-15 | implemented | Added bounded post-acceptance revalidation so an applied operator comment appears without reloading, and routed applied `operator_guidance` through Huginn to Saga's accountable audit path without creating an ActionRun. | `current change`; Incident Console route, intervention dialog, bilingual catalogs, service contract, Core consumer/runtime binding, Saga/Forseti routing, and focused tests; Console typecheck, 29 unit tests, 8 desktop E2E tests, 10 focused Core intervention and agent-routing tests, strict mypy, and Ruff passed. | Retain live local evidence that one newly submitted guidance request produces both the applied audit row and the Saga agent audit row. |
| 2026-09-15 | validated | Replayed one existing applied guidance request through the refreshed local transport and retained content-free evidence linking Core application to Saga's accountable audit without an ActionRun. | `current change`; `docs/baselines/incident-intervention-assurance-2026-09-15.json`; managed local stack reported 11/11 ready, the matching applied audit count was 1, the Saga `object.event` audit count was 1, and the matching ActionRun count was 0. | No remaining work for post-intervention refresh or accountable guidance routing. |
| 2026-09-16 | implemented | Restored the Console's semantic Incident creation flow after the independent Operator route migration left confirmation at HTTP `404`. The new path revalidates the expiring source draft, uses a dedicated versioned request topic, and opens the Incident through the existing Core lifecycle without Thor. | [Issue #1125](https://github.com/dotnetpower/fdai/issues/1125); `current change`; focused contract, semantic planning/projection, Operator route/outbox, Core consumer, and Console confirmation checks. | Retain an authenticated standard-port observation from confirmation through the resulting `incident.open` projection. |

### Remaining work

- [x] Add a bounded `title_source` contract and focused projection, decoder, and render tests that prefer recorded title, summary, rule, signal, and sanitized resource subjects, while labeling identifier fallback as unavailable.
- [x] Project source-platform identity, description, status, timestamp, source link, pinned response-plan revision, historical-match preview, and cooldown/deduplication evidence without replacing canonical lifecycle state.
- [x] Render ordered investigation milestones with exact evidence references, unavailable gaps, evaluation receipts, and inert learning candidates; prove transcript text cannot create evidence, close recovery, or promote learning.
- [x] Publish agent-mitigated, assisted, human-mitigated, pending, and time-to-mitigate cohorts with exact source, window, denominator, terminal-state rules, independent outcome verification, and incident drill-down.
- [x] Retain one authenticated roster-to-RCA receipt that binds the incident, correlation, hypothesis, citations, response plan, audit rows, and unavailable behavior to one source revision.
- [x] Implement and focused-test an optional PDF `FormatEncoder` and GET-only download path that render only the existing report envelope and remain absent when the extra is unavailable.
- [x] Add PDF pagination, escaping, source-digest, unavailable-section, no-new-analysis, and no-network regression checks without documenting a fixed reference page count.
- [x] Derive a bounded `recorded_subject` from the recorded operational target and reason, reading the audit-envelope `payload`, and show the correlation id as the roster identifier fallback.
- [x] Exclude non-operational correlation groups (`background-task.*`, `iam.executor-grant-*`, `read:sha256:*`) from the roster and from the cohort denominator.
- [x] Confirmed that a separate recorded `title` on the opening audit entry is unnecessary. `open_audit_entry` already records `correlation_keys`, and every `incident.open` group in the local corpus resolves to `correlation_subject`, so adding a title field would duplicate an existing subject rather than close a gap.
- [x] Derive investigation milestone and recommended-next-step text from recorded RCA and T1 fields instead of a generic template when those fields exist.
- [x] Label the cohort observed range truthfully, disclose the bound and the excluded remainder, and render an unusable time-to-mitigate measurement as unavailable with a reason.
- [x] Add server-backed roster search plus severity and vertical filter controls, including clearing a set filter from the UI. Search evaluates only the bounded recorded fields that can compose the displayed subject and runs before pagination with the same snapshot and cursor identity.
- [x] Preserve acronyms through subject humanization and prevent a dynamic i18n key with no catalog entry from rendering a raw key string.
- [x] Confirm the repaired Incident roster renders on the authenticated local Console.
- [x] Admit only canonical `incident.open` lifecycles to the Incident roster and outcome denominator while retaining non-Incident correlations in Audit, Trace, and RCA.
- [x] Retain local evidence that an `operator_guidance` comment appears without reload and produces a Saga audit row without an ActionRun. `docs/baselines/incident-intervention-assurance-2026-09-15.json` links the content-free request and correlation references to the applied audit and Saga audit observations.
- [x] Restore semantic Incident creation through a principal-bound expiring draft, HTTP `202`
  durable acceptance, a dedicated versioned request, and the Core Incident lifecycle without
  enabling an ActionType or invoking Thor ([Issue #1125](https://github.com/dotnetpower/fdai/issues/1125)).
