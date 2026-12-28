---
title: Operator-Initiated SRE and Architecture Review
---

# Operator-Initiated SRE and Architecture Review

An operator can start an incident, record what happens on it, and request a change. FDAI runs that change
only after another person approves it. This document describes that path in the Rust code. It also describes
the Architecture Review Board (ARB): what checks its evidence today, and which part is a design.

> **Scope:** The Console stores requests and the agents in Core act on them. The Console is no second
> judgment path, and only the isolated executor changes a customer resource for an incident.
>
> **Safety boundary:** A person's request never promotes an action type. Real changes stay off until an Owner
> turns them on for that action type, and each one needs the approval of another person.
>
> **Not built:** FDAI has no workflow runner. An ARB review therefore can't start, wait, or resume as a
> process. The parts of this document that need a runner say so.

## Design at a glance

FDAI gives each unit of work a correlation ID. It creates an incident only for strong evidence, or when a
person asks for one. Discovery, monitoring, and scheduled work keep their correlation ID and never appear in
the list of incidents. The diagram shows this target flow.

![Design at a glance. The main stages are Operator request, Problem response?, Correlation ID and optional Process ID, Incident registry, Typed ActionProposal, Trust and risk gates, Judge, journal, and audit, Promoted executor adapter, Approval then resume, Stage stream.](../../diagrams/generated/fdai-roadmap-operations-operator-initiated-sre-and-arb-01.en.svg)

| Step in the diagram | Present state |
|---------------------|---------------|
| Operator request | A form on the incident page or under a chat answer. Chat prepares the form and sends nothing by itself. |
| Incident registry | Incidents in PostgreSQL, from strong evidence or from a person |
| Trust and risk gates | Forseti reads the [action catalog](../../../rule-catalog/action-types/) and the [risk table](../../../rule-catalog/risk-classification.yaml) |
| Approval then resume | Var asks a person, and Thor continues after the approval |
| Executor adapter | The [isolated executor](../../../services_rs/isolated-executor/src/executor_gateway.rs) |
| Optional process ID | Not built, because no workflow runner exists |

## Identity model

An incident ID is not a job ID. Routine work stays traceable without it.

| Identifier | Required for | Contract |
|------------|--------------|----------|
| `event_id` | Every event | Identifies one immutable event and prevents a second effect |
| `correlation_id` | Every logical unit of work | Joins events, audit entries, chat turns, and approvals |
| `incident_id` | A problem with strong evidence, or a request of a person | Groups what belongs to one problem |
| Incident number | Every new incident | A readable number for people. The ID stays the reference for links and audit. |

**When FDAI opens an incident by itself**: only for one of these signs. The code is in
[`incident_promotion.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs).

- An outage that Azure Service Health or Resource Health reports. A virtual machine that somebody asked
  Azure to stop doesn't count, unless it stays down after a requested start.
- A Defender alert of high severity, or a Defender signal on a resource with a known weakness.
- The use of a decoy, which nobody has a reason to touch.
- Several steps of one attack.

**Everything else**: a rule violation is a finding, and other signs wait for a person. A Contributor can
promote an alert to an incident or mark it as expected work.

## Operator-initiated SRE flow

1. **Open the incident.** A Contributor enters a title, a severity, and a target in the Console. The Console
   stores the incident with its origin `human-manual` and an audit entry. A repeated request doesn't create a
   second one.
2. **Record the work.** The operator adds guidance, takes ownership, changes the triage state, escalates,
   or closes the incident. The Console stores each step before it answers.
3. **Request a change.** The operator chooses an action for the resource. Core refuses an action that the
   executor can't carry out, so nobody approves something that can't happen. An open request waits 24 hours.
4. **Ask another person.** Var shows the request in the approval queue of the Console. An Approver or Owner
   decides and gives a reason. The person who asked can't approve, and silence never approves.
5. **Carry it out.** Thor follows the mode of the action type. In shadow it records what would happen. For a
   real change it checks the safeguards, makes a dry run, and calls the executor.
6. **Check the effect.** Heimdall reads the new value from Azure. Without the expected effect, Vidar starts
   the undo. A service incident ends only after a change that worked.

The code for these steps is in
[`incident_interventions.rs`](../../../crates/adapters/fdai-http-runtime/src/incident_interventions.rs) and
[the agent modules](../../../services_rs/core-control-plane/src/agent_runtime/agents/mod.rs).

**What doesn't start any work**:

- Guidance and an escalation are entries on the timeline of the incident. They notify nobody.
- A development exception is stored and answered with `no_consumer`. No agent and no rule reads it.
- The reprobe button reads the stored incident again. It starts no new check.

### Progress contract

An operator follows one request in these places. All of them read stored records, so a reload shows the same
state.

| Question | Where |
|----------|-------|
| What is the state of the incident? | The incident page under **Operations** |
| Who has to decide? | **Operations** > **Approval requests** |
| What did the agents do? | The agent activity and the audit log, filtered by the correlation ID |
| Did the change work? | The run on the approval, with the observed effect or the reason for the undo |

## ARB lifecycle and health

ARB health has three independent dimensions. One green or red sign would hide the difference between a broken
file and evidence that is still missing.

| Dimension | Healthy state | Present detection |
|-----------|---------------|-------------------|
| Contract structure | The manifest has every required key and every evidence path exists | `fdai-deployment-cli check-arb-readiness` |
| Production readiness | Design approved, production ready, and no open critical or high blocker | The same command with `--require-production-ready` |
| Runtime process | A review is running, waits for a named approval, or ended with an outcome | Not built. No runner exists. |

The [review manifest](../../../config/architecture-review.yaml) says that production approval is blocked and
lists open critical blockers. That is a normal state, not a fault. No CI job runs the command, so a person
runs it before a review.

Example:

```bash
cargo run --offline -q -p fdai-deployment-cli --bin fdai-deployment-cli -- check-arb-readiness
```

### Manual start

A person runs the review outside FDAI and records the decision in the manifest.
The [workflow declaration](../../../rule-catalog/workflows/architecture-review.yaml) describes the steps that
a runner has to follow: domain reviews, evidence, design approval, the production gate, and the decision.
FDAI reads the declaration and shows it. No route starts it.

## Shadow and enforcement model

The mode belongs to the action type, not to the person or to a workflow.

| Mode of the action type | What a requested change does |
|-------------------------|------------------------------|
| Shadow, the default | The agents judge, ask, and record. Nothing changes in Azure. |
| Enforce, turned on by an Owner | After the approval of another person, the executor changes the resource, and the agents check the effect |

- **No shortcut.** An approval of an ARB review never turns on an action type.
- **Stop conditions.** The emergency stop, a read-only policy, or unhealthy agents keep a real change back.
- **For a later runner.** A workflow that runs for real may only record its own waits and decisions. Each change
  in it has to pass the same gates as any other change.

## Local and deployed parity

A local installation runs the same Core, Console, and executor, with the same catalogs, roles, and gates.
Only credentials and connections differ.

- **No sample data.** A source that isn't connected shows as not measured.
- **Same limits.** Local use doesn't allow a real change by itself. The action type, the approval, and the
  permissions of the executor decide.

## Failure handling

- An unknown action, or an action without an executor, is refused before anyone is asked.
- When PostgreSQL isn't available, a request fails with an error. Nothing is answered as stored that isn't.
- An approval that nobody gives expires. The request then ends without a change.
- A change with an unknown outcome is shown as unverified, never as successful.
- A production review that isn't ready blocks the production decision. The service stays healthy.

## Related docs

| To learn about | Read |
|----------------|------|
| What is built and what is open | [Implementation ledger](../../roadmap-implementation/operations/operator-initiated-sre-and-arb.md) |
| Incident correlation and detection | [Observability and Detection](../rules-and-detection/observability-and-detection.md) |
| The flows of the agents | [Agent Workflows](../agents/agent-workflows.md) |
| Chat and its limits | [Operator Console](../interfaces/operator-console.md) |
| Design of the workflow runner | [Process Automation](../decisioning/process-automation.md) |
| ARB evidence contract | [Architecture Review Board Packet](../architecture/architecture-review-board.md) |
| From shadow to enforce | [Shadow Then Enforce](../../user-guide/concepts/shadow-then-enforce.md) |
