---
title: Operator Console - Incident Roster and Fix History
---

# Operator Console - Incident Roster and Fix History

> This page belongs to [operator-console.md](operator-console.md), section 13.5.

> **Current state (checked 2026-12-27):** The Rust Console lists incidents, opens their history, records
> what a person decides, and creates an incident from a form. The page describes only that. Search
> cursors, outcome cohorts, title provenance, phased milestones, and the RCA report of the Python version
> aren't built. The old text is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-incident-roster.md).

### 13.5 Incident roster and fix history

The Console has an **Incidents** page under Operations. A person can find an incident before knowing any
identifier, open it, and see what happened. Audit, Trace, and RCA show the same records in more detail.

| Console route | Purpose |
|---------------|---------|
| `GET /api/v1/operations/incidents` | The list, up to 500 records, with a search text and a subscription. |
| `POST /api/v1/operations/incidents` | Create an incident from the form. |
| `POST /api/v1/operations/incidents/intervention` | Store what a person decides about an incident. |
| `POST /api/v1/operations/incidents/hil-request` | Ask for a change that another person approves. |
| `POST /api/v1/operations/incidents/reprobe` | Read the current state of one incident again. |
| `POST /api/v1/operations/alerts/decision` | Decide about an open alert. |
| `GET /api/v1/evidence/audit`, `/trace`, `/rca` | The records behind one incident. |

The Operator service has its own `GET /incidents`. It returns the newest 100 incidents, or up to 200
with `limit`, and filters by status, severity, vertical, correlation id, and a search text.

**What counts as an incident.** Core opens an incident for a confirmed outage or a strong security
signal, or because a person promoted an alert
(`services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs`). A violated rule is a
finding, not an incident. Older incidents that rules opened are left out of the lists and counts, unless
somebody worked on them. A search still finds them.

**Alert decisions.** `promote` acknowledges an alert as an incident, and `expected` acknowledges it as
planned work. Core reads a promoted alert in its next pass and opens one incident. An alert that already
has an open incident gets no second one. Both decisions need a verified operator, a reason, and an open
alert. Neither changes a resource.

**Creating an incident.** The form needs a title, a severity, a subscription, a resource, an area, and a
summary. Chat can fill in the form, but only the person sends it. The Console asks the Operator service
first and writes to PostgreSQL only when that service has no such route and database writes are allowed. A
reply without a clear result, such as a lost connection, leaves the creation unconfirmed; the Console
doesn't write a second copy. The same key from the same person returns the first incident, and a request
without a key is always a new one. Creating an incident changes no resource and starts no action.

**Interventions.** An intervention needs the `Idempotency-Key` header on the Operator service. One
statement stores the request, its audit row, and, for a requested change, the approval request. A repeat
with the same key returns the first receipt. Another incident, person, or content under that key returns
`409`, an unknown incident `404`, an unknown kind `422`, and a missing database `503`. Nothing is stored
in these cases.

| Request | `dispatch_status` | Effect |
|---------|-------------------|--------|
| Close, change of state | `applied` | Every incident list shows the new state until the incident is opened or moved again. |
| Owner | `applied` | The Console shows the owner. |
| Guidance, time-limited exemption, escalation | `recorded` | The incident timeline shows the request. It changes nothing else. |
| Requested change (`hil_request`) | `awaiting_approval` | The request waits in the approval queue for 24 hours. The agents adopt it after another person approved it, never the person who asked. |
| Development exception | `no_consumer` | Nothing reads it yet, so `durably_queued` is `false` and the Console says that nothing changes. |

**Failed reads.** When PostgreSQL doesn't answer, the lists return `503` or `not-measured`, never an
empty list.

A `correlation_id` joins the records of one investigation. It doesn't prove that an incident exists. The
page changes no resource itself.

#### Selective Azure SRE Agent adoption

FDAI looked at Azure SRE Agent and took only ideas for showing incidents, not its way of acting. The
state in Rust is:

| Idea | State |
|------|-------|
| [Rich incident cards](https://learn.microsoft.com/azure/sre-agent/incident-platforms#rich-incident-cards) | Partly: title, summary, severity, state, resource, and agents. The source platform and the response plan are empty. |
| [Investigation threads and insights](https://learn.microsoft.com/azure/sre-agent/review-agent-insights) | Not built as milestones. The history lists the audit records. |
| [Response plans](https://learn.microsoft.com/azure/sre-agent/response-plan) | Not built. |
| [Incident value tracking](https://learn.microsoft.com/azure/sre-agent/track-incident-value) | Not built. The Operator reply has the fields, but it counts every resolved incident as solved by an agent, so don't use them. |

> FDAI doesn't adopt free Azure CLI writes, automatic response plans that act by default, or the idea
> that a permission is an approval. The seven safeguards and the separate roles for judging, approving,
> executing, observing, and auditing stay in force.

#### 13.5.1 RCA view (root-cause analysis)

`GET /api/v1/evidence/rca` accepts a `correlation_id` or a `case_id`. It shows the incident, state changes
recorded around it, and recent audit records
(`console_rs/src/repos/evidence/part3_browser_evidence.rs`). It always says that a connection in time isn't
a cause.

It would also list `rca.hypothesis` audit records, but no Rust code writes them, so new incidents have no
recorded hypothesis there. Core does keep causal hypotheses between resources in the ontology
(`services_rs/core-control-plane/src/temporal_causal_hypothesis_links.rs`), which is a separate store.

`rule-catalog/reports/incident-rca-dossier.yaml` describes a report for one incident. Nothing reads it; see
[Reporting subsystem](reporting-subsystem.md). An RCA result explains why something happened. It never
allows an action.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Incident list, creation, and interventions | implemented | `console_rs/src/domains/operations/part1_panel_ids.rs`; `console_rs/src/domains/operations/part2_operations_incident_interven.rs`; `console_rs/src/repos/operations/part1_parse_json_cell.rs` | |
| Opening and closing by evidence | implemented | `services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs`; `services_rs/core-control-plane/src/pantheon_control_loop/incident_recovery.rs` | |
| Operator incident list | in-progress | `crates/adapters/fdai-http-runtime/src/live_infra/incidents_query.rs` | Up to 200, with filters. No record says who resolved an incident, so a resolved one is counted as `integrity_excluded`. |
| RCA page | in-progress | `console_rs/src/repos/evidence/part3_browser_evidence.rs` | No code writes the hypotheses that it looks for. |
| Pages, milestones, title provenance, response plans | not-started | none | |
| Incident RCA report | not-started | `rule-catalog/reports/incident-rca-dossier.yaml` | Only the definition exists. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/operator-console-incident-roster.md).

### Remaining work

- [ ] Record who or what resolved an incident, so that the Operator list can count it.
- [ ] Decide which store holds the root-cause hypotheses, and let the RCA page read that one.
- [ ] Decide whether the list needs pages beyond 500 incidents.
