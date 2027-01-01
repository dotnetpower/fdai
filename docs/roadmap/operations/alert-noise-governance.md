---
title: Alert Noise Governance
description: Diagnose organization-wide alert overload and propose approval-bound notification changes without weakening detection.
---
# Alert Noise Governance

This capability assesses unnecessary alerts across people, teams, roles, and channels in shadow mode.
It separates advice from approval-bound Azure changes; interruption and response claims require independent evidence.

> **Implementation boundary:** Shadow-first implementation; operational adoption remains gated.
> Four catalog actions and opt-in runtime mechanics exist, but this checkpoint claims no provider
> notification test, Azure mutation, promotion, publication, or completed rollout. Reading a report,
> accepting advice, and enabling a preference never authorize a change.
> The requirements below remain the target contract; current limits and the implementation ledger
> distinguish implemented mechanics from missing operational evidence.
>
> **Owner boundary:** This document owns organization-level alert-noise assessment and its bounded
> change proposal. [Channels and notifications](../interfaces/channels-and-notifications.md) still
> owns FDAI outbound routing; [Action Ontology](../decisioning/action-ontology.md) owns execution
> contracts. Azure is the initial provider; shared contracts remain provider-neutral.

## Design at a glance

Start with a read-only report of which rules notify which audiences and why. Compare a no-change
baseline with one proposed routing, scheduling, or evaluation change, obtain approval from people
authorized for the entire impact scope, and verify the result through an independent observer.
Frequent notifications are a symptom, not proof of a false positive.

**Example:** In a synthetic organization of 500 people and 20 teams, a subscription-role email
receiver and a shared mailing list may reach overlapping audiences. FDAI would explain the overlap,
propose an already configured service on-call destination for non-protected alerts, preserve the
critical route, and request approval. Counts remain estimates until delivery evidence supports them.

## 1. Scope and boundaries

| Plane | What can be optimized | What it cannot prove or change |
|-------|-----------------------|--------------------------------|
| Detection | Duplicate conditions, flapping, threshold and evaluation-window candidates | A quieter detector is not automatically a better detector. |
| Azure delivery | Alert Rule bindings, Action Group notification receivers, bounded Alert Processing Rule schedules | Internal FDAI deduplication does not stop Azure email or SMS. |
| FDAI delivery | Existing channel routes, incident grouping, and A4 summaries | Channel acceptance does not prove each member received or read a message. |
| Personal preference | Explain existing browser opt-in and provider-hosted unsubscribe controls | One user's preference cannot modify a shared Azure rule or compulsory on-call coverage. |

- **In scope:** Same-tenant authorized assessment across subscriptions, team/role audience overlap,
  actionable guidance, explicit change approval, bounded rollout, verification, and recovery.
- **Out of scope:** Cross-tenant mutation, mailbox-content collection, changing Azure RBAC or Entra
  membership to silence mail, detector deletion, blanket disablement, and autonomous learning-based
  suppression. New Azure resources are provisioned through infrastructure as code (IaC), not a
  conversation-created resource or an inline workflow action.
- **Protected traffic:** Azure Sev0/Sev1, security/compliance, service-health, recovery, telemetry-loss,
  required approvals, and policy-designated service-level objective (SLO) alerts cannot be suppressed,
  delayed, downgraded, or moved to digest by this capability. Unknown classification is protected.
- **Incident boundary:** An active incident blocks tuning of its dependent detector or route. An
  unrelated incident does not block an independently bounded assessment. Storm response stays with
  the existing incident workflow; reduced volume is not incident resolution.

## 2. Evidence and audience model

Reuse the [operating ontology](../architecture/operating-ontology.md): `Resource` for alert rules
and action groups, `Observation` for measured delivery, `Finding` for overload, `Ownership` and
`ChangeWindow` for operating intent, and `DecisionCase`, `ActionOption`, `ExpectedEffect`, `Change`,
`Process`, `ActionRun`, and `ObservedOutcome` for the change lifecycle. A correlation key never
creates an Incident by itself.

Existing `routes_to` links describe resource routing, not human authorization. The implemented
audience and assessment records are versioned, schema-validated private evidence attached to that
spine, not mutable authority objects or inventory truth. Register any missing resource, property,
or link declaration with an owner and provenance; a private `ProcessingRule` is not that registration.

| Evidence record | Required content and interpretation |
|-----------------|-------------------------------------|
| Configuration snapshot | Native rule kind, exact scope, enabled state, raw and mapped severity, condition, evaluation semantics, referenced groups/processing rules, source revision, IaC ownership, and reverse dependencies |
| Audience snapshot | Recipient binding kind, scoped pseudonymous principal or group reference, role/ownership revision, primary/backup duty, membership completeness, and authorized disclosure class |
| Delivery observation | Source alert identity, fired/resolved episode, rule revision, destination, attempt/acceptance/delivery/acknowledgement states, event time, and receipt reference |
| Assessment | Fixed observation window, evidence cutoff, query/policy versions, coverage, unavailable sources, no-change baseline, overlap bounds, and per-service/team findings |
| Change proposal | One treatment axis, exact before/after diff, target and dependency revisions, affected audiences, protected paths, expected range, expiry, rollback reference, and immutable digest |

Every record carries source identity, effective/event/recorded time, freshness, completeness,
provenance and synthetic status. Workflow dispatch refs preserve numeric UUID prefixes and their
full bounded identity, unlike audience refs. Late evidence creates a new revision.
Provider throttling, unsupported history, failed paging, and missing directory permission remain
`unknown` or `partial`; they never become zero notifications or an empty audience.
Incomplete effective routing also lowers the whole report to partial, not just its finding.

### Collection and privacy

- **Read separation:** An injected read-only provider collects authorized Azure configuration and
  alert history. A separately authorized directory resolver supplies bounded membership evidence;
  Azure read access does not imply Microsoft Graph access. No permission is granted during assessment.
- **Audience kinds:** Distinguish direct recipient, distribution list, subscription-role receiver,
  team channel, and on-call schedule. Azure role membership is a recipient mechanism, not proof of
  service ownership, FDAI role, or approval eligibility. External or unresolved expansion stays unknown.
- **Identity:** Deduplicate only verified identity links within the same tenant and purpose. Use
  opaque or keyed pseudonymous references, not enumerable email hashes. Keep addresses and provider
  identifiers in governed private stores; exclude them, message bodies, and secret-bearing webhook
  configuration from model prompts, audit payloads, examples, and repository artifacts.
- **Minimal disclosure:** Reports show aggregated audience counts by authorized service/team.
  Detailed membership needs separate scope permission. Small cohorts follow deployment redaction
  policy. Finite retention, legal holds, deletion, and access audits follow existing data governance.
- **No assumed receipt:** A mailing list's membership count is potential reach, not observed
  deliveries. Cross-channel deduplication requires proven identity linkage; unknown intersections
  produce lower/upper bounds. Delivery failure and Azure rate limiting are not successful reductions.

### Current evidence implementation

The bounded Azure reader collects metric, log, and activity alert configuration, Action Groups,
processing rules, and a 24-hour alert-instance history. Native evidence remains partial without
directory expansion, current service ownership, incident and delivery evidence, all reverse
dependencies, and historical rule revisions. Today's rule revision cannot label a historical alert.
`AdmittedAlertEvidenceSource` can supplement the exact native snapshot only through independently
admitted, current, scope- and source-bound records; it cannot replace a failed native read or change
known configuration. The factory supplies readers, not those independently produced receipts.

Private alert records use a dedicated canonical codec capped at 8 MiB, 250000 JSON nodes and
32 levels. It hashes every byte, preserves prior small-record digests, and does not widen the
ontology query's 64 KiB ceiling. Reports and bus results retain their smaller transport limits.

## 3. Deterministic diagnosis and recommendation

Use T0 (deterministic rules) over the frozen evidence before T1 (lightweight similarity reuse).
T2 (grounded LLM reasoning) is optional for residual ambiguity and retains the existing mixed-model,
verifier, risk, and approval boundaries. Bragi explains typed results; text never selects a write
target, invents a receiver, or grants permission. Ambiguous user scope requires clarification.

| Observed symptom | Evidence needed | First recommendation |
|------------------|-----------------|----------------------|
| Overlapping recipient paths | Verified binding/identity intersections and source episodes | Remove one unnecessary notification path, preserving required coverage |
| Broad subscription-role email | Actual native recipient semantics plus service ownership | Bind an existing service audience; do not remove anyone's Azure role |
| Frequent fired/resolved transitions | Native stateful/stateless behavior and metric history | Compare debounce/evaluation candidates; do not relabel every recurrence a duplicate |
| Expected maintenance notifications | Approved window, exact resources, complete effective routing | Consider a finite notification window only after protected/automation checks |
| Low-value informational updates | Reviewed classification, delivery deadline, existing FDAI ingest | Offer an A4 summary through existing FDAI routes, not an Azure-native digest claim |
| Stale or unowned destination | Current owner and primary/backup delivery evidence | Repair ownership first; hold removal until the replacement is proven |

Use existing `alert.storm` and `alert.flapping` recipes as signals, not write authority. Every
recommendation cites its evidence, unknowns, rejected options, expected benefit range, and manual
guidance. The [alert-tuning runbook](../../runbooks/alert-tuning.md) supplies the single-axis
baseline/treatment procedure. No-action and hold-for-review are valid first-class results.

## 4. Azure-specific correctness boundary

Public Microsoft Learn behavior was reviewed on 2026-09-14. The provider adapter needs a pinned
API/version capability profile and conformance evidence before any write becomes available.

| Azure mechanism | Consequence for this design |
|-----------------|-----------------------------|
| Action Groups can be shared by multiple alert rules | Compute reverse references and audience reach, not just the edited resource count. Unknown or out-of-scope dependents block mutation. |
| Action Groups contain notifications and automated actions | Preserve webhook, Event Hub, Function, Logic App, Runbook, and incident integration behavior. Never treat an entire group as email-only. |
| Alert Processing Rule suppression removes all action groups on matched fired alerts | It is not a per-person mute and can interrupt automation or FDAI ingress. Block suppression if any required action or evidence path depends on those calls. |
| Suppression takes precedence over adding groups | An overlapping add-group rule cannot preserve a critical lane. Evaluate all effective rules, filters, scopes, and schedules together. |
| Suppressed alerts remain queryable and are not resent when the window ends | Retain source evidence and independently reconcile the interval; recovery does not recreate missed pages or undo time spent uninformed. |
| Processing changes can take up to 30 minutes to take effect | Declare propagation and observation bounds. Do not promise immediate storm relief or assume API acceptance means activation. |
| Processing rules do not affect Azure Service Health alerts | Report this unsupported mechanism explicitly; do not imply universal Azure suppression. |
| ARM-role email and channel membership follow provider-specific rules | Record supported subscription-role semantics and propagation; do not flatten inherited, eligible, nested, or unresolved roles into invented recipients. |

Sources: [Alert processing rules](https://learn.microsoft.com/en-us/azure/azure-monitor/alerts/alerts-processing-rules)
and [Action groups](https://learn.microsoft.com/en-us/azure/azure-monitor/alerts/action-groups).
Notification tests may contact people or invoke actions. They are explicitly approved side effects,
never part of a read-only assessment or a harmless substitute for dry-run.

## 5. Approval and mutation boundary

| Request | Required authority |
|---------|--------------------|
| Read a report or simulate | Current scoped read permission; no executor identity |
| Explain a personal preference | Authenticated subject's existing preference contract; no shared configuration write |
| Prepare a shared change | Authorized requester plus verified ownership; produces an inert proposal only |
| Approve shared routing, suppression, or evaluation change | Independent human approval for the exact plan and all affected services, through Var |
| Execute or recover | Thor's scoped executor, current risk decision, promotion, safeguards, and approval-bound recovery contract |

For the initial shared-change release, require two distinct authorized human approvals: the
accountable service-owner lane and an Owner-level change-authority lane. The requester and executor
cannot fill either approval slot. A job title, Azure email role, chat acknowledgement, or group
membership alone grants none of these rights. Missing owner/backup coverage holds the proposal.
Every affected service needs an authorized owner decision; one approver can represent several
services only with verified scope. Splitting a shared group into smaller requests cannot evade quorum.
Inside the full-authority development profile's dedicated test scope, one authenticated Owner fills
both lanes, as the constitution allows, and the audit keeps the original two-lane requirement.
Shared and production scopes keep the two-human quorum.

The isolated dev provider-qualification prerequisite is outside this Var quorum. One operator uses
Terraform locally to create or update only the dedicated pilot rule and Action Group, with one
operator-controlled direct test recipient and no shared or automation receiver. The operator
confirms each local baseline, treatment, recovery, and cleanup plan. Those confirmations and
Terraform records are deployment controls only; they never become FDAI approval, execution
authority, writer exclusion, effect evidence, or promotion evidence. Any shared or production
alert change remains inside the normal two-human runtime quorum.

Approval pins the plan digest, policy and workflow versions, target revisions, full dependency and
audience snapshot, change window, expiry, and rollback envelope. A material change or revocation
invalidates approval. Just-in-time revalidation occurs at dispatch, not only when the card is sent.
No response, approval timeout, and capacity pressure produce no-op or escalation, never consent.
Standing authorization (`autonomy.a3_e`) is out of scope for this capability's initial release.
Admission requires the declared propagation, execution, observation, and recovery deadlines to fit
their authorization intervals. Recovery is separately bound in the approved plan; an expired or
revoked forward approval never becomes blanket recovery permission.

### Registered actions and current delivery limits

The four `ActionType` declarations use `default_mode: shadow`, state-forward recovery and
`execution_path: direct_api`.
Their only argument is the retained forward plan's 64-character lowercase `plan_digest`, never caller-selected fields.
Registration is not promotion: current Var quorum, risk, source fencing, safeguards and independent proofs gate dispatch.
The runtime-support manifest records no provider mutation binding. An alert-specific unavailable
route prevents the generic direct-API fallback from receiving these actions, so every attempted
provider mutation, in shadow or enforce mode, remains an audited hold until an explicit adapter is
implemented and reviewed. Other direct-API actions keep their unwired-executor rejection.
T2 remains `shadow_only` under current policy.

| Registered ActionType | Implemented bounded change | Delivery boundary |
|---------------------|----------------|------------------|
| `ops.update-alert-routing` | Replace one existing Action Group binding on one non-protected metric or scheduled-query rule | Provider-neutral plan only; no receiver rewrite, resource creation, or provider adapter |
| `ops.set-alert-notification-window` | Enable one existing inert suppression rule for one exact rule and a finite UTC interval | Complete effective-rule, protected-path, independent-collection, absolute-expiry, and provider-readback evidence required |
| `ops.tune-alert-evaluation` | Change one simple metric threshold, window, or frequency | Threshold uses same buckets; temporal replay requires uniform samples and paired recall/latency guards |
| `ops.restore-alert-configuration` | Restore the retained plan's pinned baseline only when the provider revision still matches the forward result | Separately current recovery authority; no overwrite of a newer revision |

The retained plan identifies the exact observed target, single treatment axis, dependencies,
baseline, recovery envelope, and provider revision without naming a deployment tool. Group
references must resolve to real observed Action Groups. Configuration ownership metadata can
describe provenance, but it never grants execution authority. Independently admitted writer
exclusion and provider revision checks remain required before any future adapter may dispatch.

Resource creation, replacement, mixed notification/automation edits, subscription-wide suppression,
unbounded recurring windows, and auto-approval are blocked. A new group or processing rule is a
separate operator-local deployment prerequisite. Existing shared groups spanning the allowed impact boundary
remain guidance-only until redesigned. Provider permissions never expand to make a proposal runnable.

## 6. Agent and persistence ownership

Use the fixed pantheon and [operational-planning](../decisioning/operational-planning.md) spine.
No alert-optimization agent, alternate workflow engine, shared mutable coordinator, or provider call
from the Console is added.

| Responsibility | Accountable agent and boundary |
|----------------|--------------------------------|
| Collection and normalization | Huginn owns normalized Events; delivery adapters are mechanical readers |
| Overload evidence and independent outcome | Heimdall owns observation findings and effect verification, independently of Thor |
| Context, eligible proposals, final decision | Forseti owns the bounded DecisionCase and safety decision; Odin ranks only eligible tradeoffs |
| Declaration review | Mimir validates exact rule, action, workflow, and ontology releases |
| Human approval | Var owns action-bound approval evidence |
| Apply and recovery | Thor alone dispatches provider mutations; Vidar owns recovery planning through that same path |
| Evidence and audit | Muninn materializes owned read models; Saga records append-only intents and terminal outcomes |
| Explanation and learning | Bragi renders scope-bound advice; Norns proposes inert improvements for Mimir review |

Forseti is accountable for the assessment's decision progression. The existing single-writer
Process runtime journals owner-issued typed events with compare-and-set revisions; it is a relay,
not a new decision maker. Muninn and Operator projections never advance a Process. Authority-bearing
handoffs use schema-validated pub/sub with producer ownership, predecessor identity, deadlines,
idempotency, and independent retry/backpressure. Missing required evidence closes as held.

Record assessment phases as child events, not replacements for canonical Process statuses:
`evidence_frozen`, `assessment_ready`, `proposal_ready`, `approval_pending`, `dispatch_recorded`,
`effect_observing`, and `outcome_recorded`. Rejection, expiry, conflict, cancellation, or failed
verification stops forward dispatch. Recovery uses the existing compensation and automation-hold
contracts; an interrupted attempt cannot be retried as an unrelated fresh plan.

Core owns decisions, Operator owns request outboxes/projections, and Executor owns dispatch state.
Services exchange typed events, not each other's tables. Signed command/result/readiness codecs
preserve exact models and bounds; unavailable old peers never authorize downgrade or readiness.
Both consumers precede activation; rollback preserves accepted work. Unreleased 1.0.0 plan and
result records are authenticated only by a read-only archived decoder, then retired explicitly:
the Core outbox retires them by exact key with an audit record, a retained plan holds as
`legacy_contract_retired`, and Operator history shows the request as `unconfirmed`. They are never
executed, re-planned, or republished as current, and every pre-1.1.0 worker stops before
activation. Observer artifacts remain
private. Local/deployed contracts and gates match, without local privileged identity or a new
service/browser executor. Deterministic assessment adds no live-model dependency.

The opt-in runtime reuses the existing Workflow coordinator, Process store, Var approval path,
promotion registry, and safeguard lifecycle. It retains the exact plan, workflow,
target, mode, and correlation across resume; a shadow Process is not promoted by replay.
`bind_alert_effect_runtime` connects Heimdall/Forseti callbacks and bounded retained-dispatch
reconciliation to canonical dispatch, closure, and outcome stores. Independent effect admission and
separate Workflow outcome admission remain required; factory construction produces neither.
See the [operator runbook](../../runbooks/alert-noise-governance.md) for configuration and prerequisites.

Operator reserves the authenticated terminal result with insert-if-absent before updating any
report or plan projection. A conflicting result cannot change a projection. After an interruption,
only replay of that exact retained result may finish its idempotent projection writes.
PostgreSQL claims use parameterized namespaces, exclusive row leases and exact worker fencing. Alert record and Workflow-promotion decisions are registered in the shared admission inventory with source-bound, fail-closed guards.
The alert authority readback also requires the operational-promotion threshold-policy digest that
was reviewed with the evidence. A threshold change therefore moves the alert path back to shadow
until a matching reviewed receipt exists.
The planning handler rechecks the request deadline and current scope after dependency I/O and
before artifact or Workflow handoffs; terminal recording uses the current clock, not intake time.

## 7. Bounded rollout and recovery

The [constitutional seven safeguards](../architecture/fdai-constitution.md#article-7-autonomous-action-safeguards)
apply to every state change. The implementation checks the following required proofs; their
independent production and operational validation are not established by this checkpoint.

| Safeguard | Required proof |
|-----------|----------------|
| Stop condition | Protected-path loss, stale context, new dependency, active dependent incident, identity/policy change, telemetry loss, or deadline stops forward work |
| Tested rollback | Pinned prior fields and provider revision, authorized recovery operation, expected recovery duration, and independently observed restore |
| Impact limit | Explicit resource/rule/audience/dependency manifest; one resource-group-equivalent boundary per execution unit |
| Successful dry-run | Exact provider-shape validation and field diff, complete effective-routing simulation, positive/negative scenarios, and unchanged protected paths |
| Logical-target lock | Stable keys for changed objects and shared routing dependencies; provider-native revision checks where supported |
| Stable idempotency | Same plan, target revision, effect, and window reuse one dispatch identity across retries/restart |
| Two-phase audit | Saga intent before dispatch, then authoritative applied/held/failed/recovered outcome with all receipt references |

If a provider does not enforce conditional updates, a process-local lock and read-then-write check
are insufficient. That write stays unavailable until a governed exclusive-writer mechanism proves
no competing portal, IaC, or automation writer can change the target. Unknown writer ownership holds.
The same protection covers critical routing dependencies through commit. An advisory reverse-edge
snapshot or a lock that ignores other writers cannot protect against a newly attached alert rule.
Inside the development profile's dedicated test scope, where FDAI owns every target, the held
logical-target lock plus a provider revision re-read before the write is enough for the first
implementation. The governed exclusive-writer mechanism is a hardening condition before any shared
or production target ([#1589](https://github.com/dotnetpower/fdai/issues/1589)).

Compare frozen baseline and treatment first. Pilot one existing non-protected rule and service;
advance to the next independently approved unit only after its predecessor's outcome closes.
Prove the replacement route and primary/backup reachability before removing the original. Any
notification test requires its own approved side-effect scope. Temporary dual delivery is explicit
transition cost, not a reduction; an unavailable replacement blocks cutover.
Each temporary window has a provider-enforced absolute end, explicit time zone and daylight-saving
interpretation, maximum duration, and post-expiry verification. A cleanup job is not the expiry
mechanism. Recurring business-hours suppression stays outside the first release.

Cancellation prevents new effects but does not undo applied fields. Recover in reverse dependency
order, preserving unrelated concurrent edits. An ambiguous acknowledgement requires independent
reconciliation before any resend or restore. Unverified recovery records `recovery_incomplete`,
keeps the durable automation hold, and pages through an unaffected channel. A kill switch blocks
new optimization without disabling already authorized recovery.

## 8. Measurement and operator experience

Keep source episodes, notification attempts, confirmed deliveries and human acknowledgements separate.
Report duplicates and interruptions per authorized service/team and time window. Potential reach and
modeled savings are estimates, not per-user deliveries; empty, censored or unavailable samples are not zero.

Evaluation changes need underlying telemetry plus independently labeled positive, negative, and
missed-incident cases. Threshold replay uses the same buckets; window/frequency replay uses complete
uniform metric samples, an exact shared cadence anchor, warm-up at least the larger window, and
independent actionable onset labels. Compare detection across identical scenario intervals, require
fewer false positives, no lost or delayed positive case, and no worse maximum detection latency.
Uneven/missing samples, early detection in a labeled positive case, incompatible native values and unsupported
rule kinds hold. A receipt binds the replay method and latency guard; a same-bucket receipt cannot
admit a window change. These are detector scenarios, not provider delivery or promotion evidence.
The admitted reader accepts exactly one comparison, threshold cohort, or temporal cohort bound to
the evidence and treatment digests; replay uses the fixed independent verification time. Repeated
reads never refresh validity. A future provider adapter must render documented native duration
values and reject equivalent-looking values that its provider schema does not support.
Fired-only history cannot reveal missed incidents. Traffic/membership shifts remain confounders;
missing acknowledgement never labels an alert unnecessary or proves a causal improvement.

Success requires independent configuration readback, continued source-event collection, the
expected delivery behavior, preserved protected-response deadlines, and the declared observation
window. API success or fewer messages alone is insufficient. No eligible events makes effectiveness
unscorable; do not leave temporary suppression active to wait for a better sample. Baseline recall,
missed incidents, SLO burn, escalation latency, delivery failures, and rollback completeness are
guard metrics. Stop and recover on a protected-path regression, even if volume improved.

The implemented **Operations > Alert quality** surface is Live-only and uses server-discovered
authorized scopes, source-backed rule/service/team/audience filters, and inert single-axis forms.
It separates observed counts from unknowns, observation bounds from evidence cutoff/expiry, and
named treatment values from retained baseline references. Detailed request reads use the original
Operator acceptance and exact signed terminal, never a newer report as proof of completion. An
expired request without a result stays unconfirmed. Exact request-key reconciliation permits a new
deliberate request, never automatic resend. Signed proposal details bind the full rollback baseline,
replay metrics and canonical Process link; the Process journal owns current approval/outcome state.
Team/kind facets use source facts; period selection requests new evidence, never clipped totals.
Missing facets stay unknown; modeled benefits still require independent evidence.
A report action submits a typed request, never an ARM call or approval. The Settings API and UI
separate prerequisites, enabled preference, and authority, with scoped human Owner revision checks.
Dedicated Operator request composition binds projections, durable preferences, history and one supervised bridge; unavailable Settings is not a saved switch.
The shared root owns lifecycle/readiness, never feature policy. Neither enabling nor accepting a request promotes an action.
Alert and test-context bridges keep distinct logical topics and independent readiness; either failed worker closes readiness. Core migration branches join through additive no-op markers, never rewritten ancestors or changed grants.

Guidance and optimization notifications are themselves bounded: one deduplicated case per policy,
scope, and observation window, material updates in the same case, and normal summaries via A4.
Required approvals and urgent safety escalations bypass optional digest preferences. Never create
one proposal or approval card for each of hundreds of recipients. Per-audience interruption budgets
can prioritize advice or aggregate optional FDAI messages, never silently drop protected traffic.

### Muting FDAI messages for a while

The alert screen groups open alerts by the work that caused them, and a person can mute the messages of
one piece of work for a while. This stops FDAI's own messages only. Detection, the stored alert, incidents,
and every Azure alert rule stay as they are.

| Rule | Behavior |
|------|----------|
| Who | The acts of one recorded account, or one kind of finding that has no account. The same act by another account is told. |
| Where | Resource groups that this account used in the last seven days, or names that start with a test prefix that covers at least three of them. A group tagged as production is always told, and its work shows that reason instead of the button. |
| How long | Three hours, until 09:00, or seven days at most. Critical alerts stay muted for at most 24 hours in total; a longer mute leaves them out. |
| Never muted | Kinds that report an act of an intruder or an outage of now, kinds that nobody has classified yet, questions to a person, and changes that lower the protection or the monitoring. |
| Uncertain | When a mute, the account, or the production tags cannot be read, the message is sent. |
| Preview | Before saving, the screen counts from the records of the last seven days what the mute would have kept back and what would still have been told. |
| Start and end | Every channel gets one message at the start and one at the end. A risk that began during the mute and is still open is told again. |

The list of kinds is in `crates/core/fdai-domain-core/src/alert_mute.rs`. The Console checks a request against
it, and Core checks each message again before it sends it. A mute is one `runtime:alert-mute:<id>` record in
`state_kv`, with an audit record for its start and its early end, so it survives a restart. It is removed 90 days
after its end. An older Core ignores these records and sends every message; the screen says so when Core has
not confirmed a mute.

#### The exception of an incident

A person can accept the problem of one incident for 1 to 365 days. From then on FDAI doesn't send alerts about it.
The exception uses the same records, checks, and messages as a mute, with these differences:

| Rule | Behavior |
|------|----------|
| What | The same alert again: the same kind, resource, title, and account as the alerts of this incident. |
| Still sent | The same problem with a higher severity, every other problem of the resource, critical alerts, kinds that must be told, and resources in a group tagged as production. |
| Changing numbers | Some titles contain a measured value. When that value changes, the title differs and the alert is sent. |
| Not backward | Exceptions that were recorded before this behavior existed remain records only. |
| End | The incident and the list of muted alerts show the end and offer to end it earlier. A new exception for the same incident replaces the earlier one. |
| Messages | Exceptions that start or end together share one message. The message at the end names the problems that are still open. |

When the exception can't mute anything, the screen says why. The code is in `incident_exceptions.rs` of the Console
and `alert_exceptions.rs` of Core. A Core from before this change sends every alert.

#### What a mute changed, and what could help next

The alert screen compares each mute with the seven days before it: alerts a day inside its range, alerts a day
outside it, the messages kept back, and how many of those became an incident. The result reads "better" only when
the alerts got fewer and none became an incident. It reads "too early to tell" below 20 alerts on either side or
with less than one day of records before the mute. When incidents cannot be read, the screen says so instead of
showing zero.

The comparison is counted from the alert, mute and audit records that already exist, each time the screen opens.
FDAI stores no totals and no record of who opened which screen.

| Suggestion | Condition |
|------------|-----------|
| Turn on again | A muted alert became an incident. A person cannot hide this one. |
| Mute test work | One account caused at least 50 mutable alerts on two or more of the last seven days in places with the same test prefix. After two quick ends within 30 days, the suggestion covers only the places of that work. |
| Mute a kind | One kind was only checked at least five times on three or more of the last 30 days, and none became an incident. |

The screen shows one suggestion at a time and only after 14 days of records, except for "turn on again". A
suggestion opens the filled-in form with its preview, and nothing changes before a person saves it. "Do not
suggest" hides it for 30 days as a `runtime:alert-suggestion:<id>` record that holds only the end time; the audit
record holds who did it.

### Roles that the installation gave

An installation gives about thirty roles to the accounts of FDAI, and each role assignment is a critical alert.
Core turns them into one low alert, `fdai_installation_roles`, without a message. A role assignment joins it only
when the Activity Log proves all of this:

| Check | What must hold |
|-------|----------------|
| Who asked | The account that ran the installation, by its object ID, from two hours before to one hour after the first database step. |
| Who got it | One of the accounts of FDAI, with a role from a fixed list for that account. No role in the list can give roles. |
| Where | The resource group of FDAI or a resource in it. Roles that only read may also be given on a watched subscription or resource group. |
| What Azure recorded | One request without a condition, one success within a minute, and nothing else for this assignment ID. |

The installer names the accounts in the `FDAI_INSTALLATION_ACCOUNTS` setting of the Core container. Without the
setting, or when a record is missing, unreadable, or different, the critical alert stays. A confirmed assignment
never covers a later one. The operations history keeps every assignment. The rule is in
`services_rs/core-control-plane/src/azure_log_observer/install_roles.rs`.

#### Strong roles from Terraform

An installation from Terraform gives strong roles that no fixed list can judge, such as the administrator of its own
AKS cluster or the owner of the data in its own storage account. Terraform chooses the ID of each role assignment and
keeps it in its state. The `installation_role_proofs` outputs of `infra`, `infra/bootstrap`, and
`infra/runtimes/aks/cluster` hold a digest of the assignment ID, the account, and the role. The input of the same name
in `infra/services/core-control-plane` takes all three lists together. The quickstart passes the list of `infra` by
itself; the other two need to be added to the input.

Core accepts four roles this way: Azure Kubernetes Service RBAC Cluster Admin, Storage Blob Data Owner, Key Vault
Secrets Officer, and Cognitive Services Contributor. The Activity Log must hold exactly one request for this
assignment ID, and the request must give the same digest. The same role for the same account under another ID stays
critical, and so does an assignment that Azure refused at first or that somebody deleted. Contributor, Owner, and the
two roles that can give roles are never accepted. A role that a later Terraform run adds is reported until Core gets
the new list. The rule is in `install_state_roles.rs` in the same folder.

### Other acts of the installation

An installation also creates the AI account, deploys the models, connects its network, and reads one key of its log
workspace. The installer notes each act in `FDAI_INSTALLATION_ACTS` with its time range and its target. Core puts
an act into one low alert, `fdai_installation_acts`, only when the Activity Log holds exactly one start and one
success with the same correlation ID, by the installer, inside the noted time, and on the noted target at a place of
FDAI. A failed, repeated, or later act stays critical.

The required monitoring controls `al-06`, `al-08`, `al-20`, and `ex-03` prove the same acts for themselves before
they write a low alert. The low alert can't be muted. The rules are in `install_acts.rs` in the same folder and in
`mandatory_monitoring_observer/own_installation.rs`. If an installation stops and a second run finishes it, the acts
of the first run have no note and stay critical.

Three more kinds of acts need no note. Core reads the proof from the Activity Log alone (`install_steps.rs`):

| Act | Joins only when |
|-----|-----------------|
| Setting up the key vault, the storage account, the database server, or a network security group | The installer wrote it in the resource group of FDAI, from two hours before to 30 minutes after the first database step, and nobody else wrote it in that time. |
| Reading the settings of an FDAI app during the installation | The installer wrote the same app from the same address up to ten minutes before. |
| Reading the settings of an FDAI app during an update | The installer created one of the two jobs of an update as a new job, from the same address, at most ten minutes later or before the last step of the update. |

What a write sets is still judged. A setting that lowers protection and a rule that opens a port keep their own alerts.
An update reads the settings some minutes before its first job. A reading by the installer therefore waits up to 15
minutes for that job, also across a restart of Core. Without the job it is told as always, and so is every reading
after an installation or an update. A person who holds the account of the installer, works from its address, and
starts such a job at that time gets a low alert for these readings. The low alert still names their number.

### Protection that Microsoft Defender for Cloud turns on

When the plan for AI is on, Microsoft Defender for Cloud turns on the protection of each new AI account by itself.
The Activity Log doesn't say whether such a write turned the protection on or off. It is no threat only when all of
this holds (`defender_protection.rs`):

- The request came from the application of Microsoft for this task. An application ID is unique in Microsoft Entra ID,
  and the tenant of Microsoft owns this one. It signed in with a certificate, not with a password.
- Azure says that the setting is on, that it holds nothing else, and that this application wrote it last, at the time
  of the request.

A write by anybody else, a setting that is off or can't be read, and a write that a later one replaced are told as always.

### Resources that an installation or an update changes

An installation creates and connects about twenty resources, and an update creates two jobs, deletes them, and gives
the apps new images. Core turns these changes into one low alert, `fdai_installation_changes`, for the installation
and one, `fdai_installation_update`, for each update. Both list the changed resources, send no message, and can't be
muted. A change joins only when all of this holds:

| Check | Installation | Update |
|-------|--------------|--------|
| Where | A resource in the resource group of FDAI, of a kind that an installation creates. A role, a lock, a policy, a public address, or a virtual machine never counts. | A job or an app in the resource group of FDAI. |
| Who | The Activity Log shows only the installer, by its object ID, on the resource since the installation began. | The same, since the first job of the update. |
| When | From two hours before to 30 minutes after the first database step. | At most three hours after the installer created the first job of the update. The job must be newer than the database, so the jobs of an older FDAI in the same group don't count. |
| What | Nothing that lowers protection, no endpoint of somebody else, and no other image. | Only new images of the same repository, named by digest, each with the signature of an FDAI release and a higher version than the image before. |
| Deletions | The installer created the resource as a new one in the same installation. | The installer created the job as a new one for this update. |

The Activity Log is late, so a change that fits can wait up to ten minutes. After that, the alert is sent as always.
Core reads the log for the changed resources and everything below them, not for the whole resource group. Thousands of
other acts in the same group therefore don't turn an update into a critical alert. When the log of a changed resource
can't be read, the change waits up to fifteen minutes, and then the alert is sent as always.

The version is the label of the image, which the signature covers. When the installer puts an older signed version
back, Core raises one high alert, `fdai_installation_downgrade`, that names both versions and sends a message. This
includes going back after an update. The two images must pass the same signature check. When a version is unknown, as
for images before 0.7.14 that are named by digest, the change is told as always.

A tag that can't be proven, any other setting, an unsigned image, or another account is
always told. The installer writes no note for this, because a note by the same account would prove no more than the
log. A person who holds the account of the installer can still get a low alert for a job with one of the two names,
created and deleted by that account. The rules are in
`services_rs/core-control-plane/src/azure_inventory_observer/own_setup.rs` and `own_update.rs`.

The attack chains of the subscription shield leave out the roles and acts that Core has proven one by one. Their
resource findings, such as a key vault without purge protection, stay, and they now name the resource with the gap. A
failed request counts as a refused attempt unless Azure names another reason, such as a wrong value or a name conflict.

### Another FDAI in a watched subscription

Installing another FDAI in a subscription that this FDAI watches gives about thirty roles within minutes. The signed
images of FDAI are public, so an installation doesn't prove that your organization runs it. The acts therefore share
one alert, which stays critical because each act alone would be. It names the account, the resource group, the rights
that were given, and the other acts. It can't be muted.

An act joins this alert only when the Activity Log shows all of this (`other_installation.rs`):

- One account created the resource group as a new one, at most three hours before.
- The same account created the identities of the Console, the Operator, and Core in it before the act.
- The same account did the act inside the group: a role that an installation needs, given to an application, or setting
  up the AI account, the network connection, the key vault, the storage account, the database, a network security
  group, or the app settings.

An Owner can confirm that the organization runs the installation. For 30 days, the same acts of this account in this
resource group are then low alerts without a message. The Owner can take the confirmation back at any time, and the
alert becomes critical again. The operation history records both.

These acts keep their own critical alerts, also after a confirmation:

- An act outside the group, or a role for the whole subscription
- A role that an installation doesn't need, or a role for a person
- An act by another account
- Resources moved into the group, and every act after the first 80

Known limits:

- An installation in an existing group, or in a group that another account created, keeps separate alerts.
- Acts before the three identities exist keep separate alerts. The network security groups and the AI account often
  come first.
- The Activity Log doesn't say which app receives a role. The new group and the list of roles limit what it can reach.

### Installations that were updated

An update fills in `FDAI_INSTALLATION_ACCOUNTS` when it is missing. The installer is the account that created the
oldest role assignment of Core. The update accepts it only when FDAI knows the account already: a maintainer of the
installation or the account that runs the update. Otherwise the setting stays empty.

Core then reads the Activity Log of the installation once more. Azure keeps it for 90 days. Core adds the role name
as `fdai_installed` to each open role alert that passes all checks above. It changes no severity and no state, and
deletes nothing. The Console shows these alerts as one group that a person can acknowledge with one click. Alerts
without proof stay in the group of the account that caused them, under "Look first". After a review, a person can
acknowledge that group at once in its details. Old alerts of the acts and of `al-06` get no note.

## 9. Delivery sequence and exit evidence

These are dependency-ordered exit conditions, not completion claims or rollout dates. The
[implementation ledger](../../roadmap-implementation/operations/alert-noise-governance.md) separates
implemented mechanics from the baseline checkpoint, remaining hardening, and operational evidence.

Delivery is implementation-first. The first completion implements every package's mechanics, the
provider adapter, and the dev pilot inside the full-authority development profile. These are
hardening conditions before promotion or production use, not implementation prerequisites:
independently admitted evidence producers, the timed pilot's independent evidence, governed writer
fencing, authenticated accessibility, production promotion thresholds, the scale fixture, the full
negative-case matrix, and the coverage floor. [#1589](https://github.com/dotnetpower/fdai/issues/1589)
tracks them.

| Package | Observable exit condition |
|---------|---------------------------|
| ANG-1: evidence and semantics | Versioned provider/audience contracts, ownership, complete/partial/denied behavior, privacy checks, and exact ontology mappings pass focused tests without writes |
| ANG-2: assessment and guidance | Deterministic overload/overlap report, no-action option, manual guidance, and scoped bilingual projections pass on frozen synthetic organization cases |
| ANG-3: approval-bound routing | Exact-plan quorum, revocation, shared-group impact, dry-run, duplicate/reorder/restart, conditional write, independent closure, and recovery pass for one existing rule |
| ANG-4: finite suppression | Protected/automation exclusion, effective-rule precedence, independent collection, propagation, expiry/time-zone behavior, and restart-safe recovery pass |
| ANG-5: evaluation tuning and promotion | Native rule-kind semantics and held-out recall/latency gates pass; separately authorized provider tests and a timed pilot retain independent evidence before promotion |

The dev-only provider-qualification prerequisite is a separate default-disabled Terraform module
used only by an operator as a local deployment tool.
It observes only the existing FDAI Core Container App replica count and accepts one protected test
email. It creates one dedicated Action Group and one severity-3 `Replicas` metric alert and cannot
be combined with broad monitoring. It doesn't read application data, credentials, connection
strings, or Key Vault content, and it doesn't change the Core app. Its baseline threshold is `0`;
treatment changes only that threshold to `2`; recovery restores `0`; cleanup deletes the pair. A
plan-scope verifier rejects any other resource or field change. This prerequisite does not bypass
local operator confirmation or independent effect and cleanup verification. Its Terraform plan,
digest, and apply receipt are deployment records only. FDAI does not admit them as Var approval,
runtime execution authority, writer exclusion, effect success, or promotion evidence. Before
cleanup, an independent provider read must confirm that no other rule references the dedicated
Action Group; missing or conflicting reverse-reference evidence holds deletion.

The scale fixture covers at least 500 synthetic principals, 20 teams, overlapping direct/group/role
bindings, and 10000 alert events, including skew toward one service. Versioned policy bounds pages,
membership expansion depth, graph edges, candidates, bytes, concurrency, provider cost, total/stage
time, and no-progress time. Hitting a bound preserves partial evidence and holds affected changes;
it never silently truncates an approval scope. Fair per-scope queues isolate a noisy tenant or team.

Required negative cases include unauthorized group expansion, wrong-tenant identity, unresolved
mailing-list overlap, protected alerts mislabeled informational, missing backup, shared-group changes
outside scope, removal of FDAI ingress, overlapping suppression/add rules, API success without
effect, expired approval, unsafe provider concurrency, late receipts, failed rollback, and telemetry
loss mistaken for improvement. Runtime evidence stays separate from synthetic mechanical checks.
The local code hardening for [#1589](https://github.com/dotnetpower/fdai/issues/1589) now covers
the production two-human quorum, the development-profile one-Owner exception, the non-conditional
provider writer hold, the scale fixture, and the full negative-case matrix. Live operational
producers, the timed development pilot, authenticated accessibility, and production promotion
thresholds remain separate evidence requirements before production readiness.

## 10. Design review decisions

The design critique tightened these boundaries. This records design reasoning, not human approval,
provider conformance, or a passing executable test.

| Rejected shortcut | Revised decision |
|-------------------|------------------|
| Count alerts and mute the busiest rule | Separate episodes, deliveries, and people; protect recall and response deadlines before optimizing volume. |
| Suppress email while keeping another group on the same alert | Azure suppression removes all groups; preserve an independently unaffected collection and safety path or hold. |
| Let one recipient approve a shared change | Cover every affected service, retain independent quorum, and never infer authority from Azure recipient roles. |
| Treat local Terraform confirmation as FDAI approval | Keep local pilot deployment under one operator's local confirmation, but admit none of its plan or apply records as Var approval, runtime authority, effect success, or promotion evidence. |
| Accept readback or rollback as proof nobody missed an alert | Verify delivery and recovery independently; keep any missed interval as evidence that restoration cannot erase. |
| Use a local lock or a later cleanup task | Require effective writer fencing and provider-enforced finite windows, including dependency and restart cases. |
| Compare aggregate recall or maximum latency only | Keep paired case outcomes; one improved case cannot compensate for another lost or delayed positive. |

## Related docs

| To learn about | Read |
|----------------|------|
| Implementation status and remaining work | [Implementation ledger](../../roadmap-implementation/operations/alert-noise-governance.md) |
| Existing detection and correlation | [Observability and detection](../rules-and-detection/observability-and-detection.md) |
| FDAI channel audiences and delivery | [Channels and notifications](../interfaces/channels-and-notifications.md) |
| Azure-native event ingress | [Near-real-time detection paths](../rules-and-detection/near-real-time-detection-paths.md) |
| Configuration, request handling, and governed recovery | [Alert noise governance runbook](../../runbooks/alert-noise-governance.md) |
| Measured single-axis tuning | [Alert tuning runbook](../../runbooks/alert-tuning.md) |
| Typed planning and execution | [Operational planning](../decisioning/operational-planning.md), [Action Ontology](../decisioning/action-ontology.md) |
