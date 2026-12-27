---
title: Console Operations
---

# Console Operations

This document covers the Operations area of the FDAI Console: what operators see there, what they can ask for, and
who decides and carries out a request.

> **Current state (checked 2026-12-27):** The Console is a Rust program (`console_rs/`). It shows the panels
> below, records decisions on approvals, and accepts requests for an incident. The combined task view and the
> resume, cancel, and retry of processes aren't built. The long page descriptions belong to the older web client in
> `console/`, which the Rust services don't serve. They are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/console-operations.md).
>
> **Product boundary:** There is one product, the FDAI Console. Operations is a group of pages in it. The
> Console never holds the identity of the executor and never changes a managed resource.

## Design at a glance

![Design at a glance. The main stages are FDAI Console - Operations, Domain projections, Operator API request routes, Typed event bus, Owning agents, Quality and risk gates, Var approval, Thor execution, Saga audit.](../../diagrams/generated/fdai-roadmap-interfaces-console-operations-01.en.svg)

The Console reads the records that the agents and collectors store. A person can ask for something or decide on a
request. The agents then judge, carry out, check, and record it.

## Architectural decision

| Part | Does | Authority |
|------|------|-----------|
| Console page | Shows records and forms | None |
| Read functions (`console_rs/src/repos/operations/`) | Read PostgreSQL for one panel | Read only |
| Request routes (`console_rs/src/domains/operations/`) | Check the person and the form, then store the request once with an audit entry | Accept a request; never carry it out |
| Agents | Judge, wait for approval, execute, check, and record | As described in [Agent Pantheon](../agents/agent-pantheon.md) |

A Console that may not write to the database sends a request to the Operator service instead.

## Product vocabulary

| Word | Meaning |
|------|---------|
| Incident | A problem that is tracked until it is closed |
| Approval | A decision that a person has to make before an action |
| Process | One run of a workflow |
| Request | What a person asks for; it isn't a decision and not an action |
| Audit entry | The lasting record of what happened |

There is no general "work item". Each kind of record keeps its own rules and its own owner.

## Existing records

The panel list is in `console_rs/src/domains/operations/part1_panel_ids.rs`.

| Panel | Main records |
|-------|--------------|
| `live` | Live activity |
| `incidents` | `operator_incident_projection`, and the incidents and entries that people added |
| `hil-queue` | Requests that wait for a decision |
| `alert-quality`, `detection-readiness` | Alerts and what is being watched |
| `code-security`, `vulnerability-risk` | Code scans and known weaknesses |
| `configuration-baselines` | Checks against a baseline |
| `gpu` | GPU machines and their drivers |
| `workflow-apps`, `processes` | `workflow_definition`, `process_runtime`, `process_event` |
| `scheduler-runs` | `scheduled_task`, `schedule_dispatch_run` |
| `background-tasks` | `operator_background_task_projection`, inventory runs |
| `change-requests`, `change-calendar` | `change_request`, `change_window` (`console_rs/src/domains/changes.rs`) |

A panel with an empty record shows that nothing was measured. It doesn't show zero as a result.

No Rust service writes `process_runtime`, `process_event`, `schedule_dispatch_run`,
`operator_background_task_projection`, `change_request`, or `change_window`. In a new installation, the parts of the
panels that read them stay empty.

### Operations task view

**Not built in the Rust version.** The design was one list of approvals, processes, reviews, and access requests. Each
row would name the record it comes from, and an action would always go to that record's own route. The list would
never become an owner of the records.

## Operational requests

| Request | Route | What happens |
|---------|-------|--------------|
| Create an incident | `POST /api/v1/operations/incidents` | Stored with an audit entry |
| Add guidance, a status, an owner, an exemption, an escalation, or close | `POST /api/v1/operations/incidents/intervention` | Stored on the incident; the answer says when nothing acts on the entry |
| Ask for an action | `POST /api/v1/operations/incidents/hil-request` | An approval request is created |
| Decide on an approval | `POST /api/v1/operations/hil-queue/decision` | Stored once; the agents continue |
| Decide on an alert | `POST /api/v1/operations/alerts/decision` | Stored |

**Not built:** resume, cancel, or retry of a process, and one shared receipt format for all requests.

### Request checks

- A request from another website is refused.
- A request that changes the database needs a verified person.
- A reason has 5 to 2,000 characters.
- A request can carry a key, so that a repeat doesn't store it twice.
- The parameters of an action come from the last judgment of Forseti for this action and resource, not from the
  browser (`console_rs/src/repos/operations/requested_actions.rs`).
- Values that aren't known, such as the way back or the affected resources, stay empty for the approver to see.

### Approval decisions

- The person needs the Approver or Owner role.
- Nobody can approve a request of their own.
- The first decision counts. A second one is refused.
- Silence is a refusal.
- The decision doesn't execute anything. Var and Thor continue from the record.

Slack and other channels only point to the Console. See [Channels and Notifications](channels-and-notifications.md).

### Requests from the chat

The chat never acts. An order in the chat becomes a filled form or a link to the page where a person can send it. See
[Operator Console](operator-console.md).

## Agent and execution authority

- Forseti judges, Var holds the approval, Thor executes, Vidar undoes, and Saga records.
- The Console and the Operator service have no identity that can change a resource.
- A page shows what it was told. It never works out a permission by itself.

## Settings and component presentation boundary

The [Console settings and component presentation reference](../../reference/console-settings-presentation.md) defines
shared controls and the look of components.

## Remaining work

- [ ] Decide whether the combined task view is still wanted.
- [ ] Connect or remove the panels whose records nobody writes.
- [ ] Decide which process actions a person needs, and add a request for each to the process's own rules.

## Rejected alternatives

- **A separate operations app:** suggests a second product.
- **A general work item:** creates a second owner for each record.
- **A general request:** hides the different checks of each kind.
- **A Console that directs the agents:** the agents react to events; nobody directs them from a page.
- **Permissions worked out in the browser:** an old page could then grant a right.
- **A Console with the identity of the executor:** the person who asks and the program that acts must stay apart.
- **Direct changes to the ontology:** skip risk, approval, undo, and audit.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/console-operations.md) |
| Conversational translation and channel tools | [Operator Console](operator-console.md) |
| Human roles and operation capabilities | [User RBAC and Entra Identity](user-rbac-and-identity.md) |
| Exact ontology releases and object sets | [Operating Ontology Platform](../architecture/operating-ontology-platform.md) |
| ActionType safety and execution ceilings | [Action Ontology](../decisioning/action-ontology.md) and [Execution Model](../decisioning/execution-model.md) |
| Fixed pantheon ownership | [Agent Pantheon](../agents/agent-pantheon.md) |
| Operational-readiness handover | [Operational Readiness](../operations/operational-readiness.md) |
| Human assignment delivery | [Human-Agent Assignment Implementation Plan](human-agent-assignment-implementation-plan.md) |
