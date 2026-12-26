---
title: Incident Management
description: Learn how FDAI creates, owns, transitions, measures, and closes a first-class incident.
---

# Incident Management

An incident is the durable operating record that connects correlated signals,
ownership, investigation, response, recovery, and postmortem evidence. FDAI
uses an explicit lifecycle instead of treating an incident as a label attached
to an alert.

## Before an incident: Detected issues

FDAI keeps detected issues separate from incidents so routine observations and isolated anomalies
do not create operational emergencies. The canonical sequence is:

![Incident lifecycle. Raw observations become detected issues, candidates, and an incident that moves through open, triaging, mitigated, resolved, and closed while notifications retry separately from lifecycle truth.](../../diagrams/generated/fdai-sre-incident-lifecycle-01.en.svg)

A `Finding` is one normalized, evidence-backed detected issue. `Findings` is the collection or
Console page label. The 15 agents can create detected issues within their accountable domains, but
a `Finding` has no Incident lifecycle by itself. Correlation can submit an Incident candidate, and
a manual workflow can submit an Incident proposal. Only the incident lifecycle module can accept
either request and create the durable Incident record.

Agent Activity can record who created or updated a `Finding` and when. It is supporting provenance,
not the detected-issue roster: it does not own detected-issue severity, deduplication, correlation,
or promotion.

### Findings, signs, and incidents

The dashboard shows three classes, because a violated rule is not an outage:

| Class | What it is | What you do |
|-------|------------|-------------|
| Finding | A violated rule or a vulnerability, with no evidence of harm. A known exploited CVE is still a finding, with a higher priority. | Fix the setting, or request approval to fix it from the finding. |
| Sign | Activity or a signal that might matter, such as a new role assignment or a CPU spike. Nobody confirmed harm. | Open the alert, then select **Promote to incident** or **Mark as planned work**. |
| Incident | Service impact, or evidence of a compromise. | Respond through the incident lifecycle. |

FDAI opens an incident without a person only for strong evidence:

- Azure reports a service outage or an unplanned resource outage.
- Defender for Cloud raises a security **alert** with High severity or above. Its recommendations stay findings.
- Someone uses a decoy credential or address.
- One actor gains privilege, deletes logs, and reads keys within one hour.
- Defender for Cloud raises a weaker security alert on a resource with a known vulnerability.

When you promote a sign, the incident appears in the list within a few minutes. An alert that already
has an open incident offers a link to it instead of the two buttons.

Repetition alone never opens an incident. Alerts for signs are sent as before; only the class differs.
Incidents that earlier versions opened from violated rules close with the reason **Reclassified as a
finding**. Their history stays, and the finding stays open until the rule is met. An incident that a
person already worked on stays an incident.

## Incident lifecycle

```text
open -> triaging -> mitigated -> resolved -> closed
```

Transitions are validated by a state machine and written idempotently. A stale
expected state raises a conflict instead of overwriting a newer operator or
automation decision.

| State | Operator meaning |
|-------|------------------|
| `open` | Correlated evidence created an incident record |
| `triaging` | Ownership and evidence gathering are active |
| `mitigated` | Immediate impact is contained, but recovery is not complete |
| `resolved` | Service recovery is verified |
| `closed` | Follow-up and required post-incident work are complete |

The incident module is the single lifecycle writer. Verticals and operators
may propose a transition, but they cannot append one directly. A transition is
deduplicated by incident, target state, and actor. The persistence layer locks
the incident, checks the expected state, and appends the transition to the
global audit chain as one operation. A losing writer reloads the canonical
projection instead of guessing which state won.

The supported reopen path is `resolved -> triaging`. Severity changes are
allowed only on that edge, so replay cannot silently rewrite the severity of an
active incident.

## What the record carries

The incident stores a stable ID, correlation keys, severity, status, source,
owner, timestamps, member references, mitigation summary, and postmortem
reference. Audit entries preserve opens, membership changes, assignments, and
transitions.

Missing ownership, impact, or recovery evidence is shown as unavailable. The
console does not infer those values from display text.

Use the record as the handoff boundary between shifts. A new responder should
be able to answer three questions from it before opening another tool:

- **What is affected?** Scope, members, severity, and owner.
- **What changed?** Timeline, correlation keys, and recent transitions.
- **What remains unproven?** Unavailable evidence, missing recovery checks, or
  follow-up work that prevents closure.

## Create and assign safely

Manual creation requires a contributor-level operator and confirmation of the
proposed severity and correlation keys. Automated correlation derives a stable
incident anchor so repeated delivery opens or updates the same incident.

Assignment changes are audited and notification delivery is durable. A failed
notification does not roll back the lifecycle record, and retry claims prevent
duplicate delivery from becoming duplicate state transitions.

## Separate lifecycle truth from delivery truth

An incident transition and its notification have related but separate outcomes.
The transition is authoritative after its audit append succeeds. Notification
delivery uses a stable audit ID, a single-claimer lease, and a sent checkpoint.
Startup replay retries rows without a checkpoint.

| Lifecycle result | Delivery result | Operator interpretation |
|------------------|-----------------|-------------------------|
| Applied | Sent | State and notice are current |
| Applied | Pending or failed | State is current; delivery needs retry or escalation |
| Duplicate | Already sent | Replay produced no new state or message |
| Conflict | Not sent | Reload the incident and reconsider the requested transition |

## Work from the incident list

The console's incident list is where most shifts start. Each row carries the incident id, its status
straight from the lifecycle state machine rather than inferred, severity, the correlation keys that
grouped it, when it opened and last moved, which agents were involved, the vertical, whether it ran
in observation or enforcement, and the recorded outcome. Newest activity sorts first, and you can
filter by status and vertical.

From a row you can reach the evidence: the incident detail with its response routing and recorded
disposition, the plain-language history of what happened, and from there the full audit rows and the
reconstructed trace for that correlation id.

The list is read-only. There is no transition button on it, because an incident transition is a
typed, confirmed request rather than a click on a projection.

One habit worth keeping: the list is a snapshot, and a quiet list can mean a quiet estate or a
projection that hasn't caught up. Timestamps are exact rather than relative for that reason, and
audit views state the row range they sampled. If the newest activity looks old, refresh before you
conclude that nothing is happening.

## Triage, mitigate, and resolve

1. Confirm membership, scope, severity, and current owner.
2. Move to `triaging` and start a bounded investigation.
3. Route a mitigation proposal through the typed pipeline and required approval.
4. Mark `mitigated` only when impact containment has evidence.
5. Mark `resolved` only after service recovery is verified.
6. Close after required follow-up, postmortem, and ownership actions are recorded.

## SLA and storm handling

Severity-based acknowledge and resolution targets can be evaluated from the
transition stream. Event storms remain bounded by deterministic incident IDs,
deduplication, and explicit fix steps; they do not create unlimited
parallel mutations.

SLA targets are deployment policy, not hardcoded assumptions. The monitor stays
disabled until every severity has configured acknowledgment and resolution
budgets. When enabled, it derives deadlines from ordered transition records and
emits a stable operational notice once per breach. Resolved and closed incidents
do not continue alerting.

During a storm, deterministic sequencing orders proposed fixes by
severity, then impact scope, then stable ID. A configured concurrency cap splits
them into waves and can raise the approval bar while the storm is active. The
storm coordinator advises the safety check; it does not execute or hold authority.

## Next steps

| To learn about | Read |
|----------------|------|
| How evidence is gathered | [Triage and investigation](triage-and-investigation.md) |
| How cause is represented | [Root-cause analysis](root-cause-analysis.md) |
| How mitigations remain governed | [Response plans and mitigation](response-plans-and-mitigation.md) |
| How the final record is reviewed | [Postmortems and learning](postmortems-and-learning.md) |
