---
title: Operating and Verification
---
# Operating and Verification

This guide shows how to tell whether FDAI itself is alive and behaves correctly, from the first deployment on.
What FDAI detects in your Azure environment is a different topic, described in
[Observability and Detection](../rules-and-detection/observability-and-detection.md).

> **Scope:** the health signals of FDAI, the checks after a deployment, alerts, audit, and runbooks.
> [Deploy and Onboard](../deployment/deploy-and-onboard.md) covers the installation, and
> [Startup and Lifecycle](startup-and-lifecycle.md) covers the start of the services.

**What to remember**: `/healthz` and `/readyz` say that a process answers. Neither proves that agents work,
that PostgreSQL is reachable, or that a change would succeed. Use the agent page and the audit chain for that.

## Self-Health Signals

| Signal | Source today | What it tells you |
|--------|--------------|-------------------|
| Process answers | `/healthz` and `/readyz` of each service | The process runs. Both answer `200` also without a database. |
| Startup checks | Core, at the start and every 60 seconds | Whether the event log, two runtime tables, the sign-in settings, and the newest audit links are good |
| Agent state | Heimdall, from the event log in PostgreSQL | An agent with failed events is *degraded* |
| Delay and retries per agent | Core, hourly, against the last 72 hours of the same agent | An agent that got slower or repeats its work |
| Failed events | The event log, retried 14 times in about 30 minutes | Work that no agent could finish. An operator can start it again. |
| Emergency stop | One stored value that every change reads first | Whether real changes are blocked |
| Synthetic check | A scheduled job every 15 minutes | Whether all agents are active |
| Coverage per resource | Core, for discovery, telemetry, rules, and actions | Which resources FDAI can't watch |

**Not measured today**: the rate of undone changes, the pass rate of learned rules, the cost of a cold start, and
the rate of disagreement between models. No container sends traces or metrics to a collector.

### Local source bindings

Core runs four startup checks. The code is in
[`startup_readiness.rs`](../../../services_rs/core-control-plane/src/startup_readiness.rs).

| Check | Passes when |
|-------|-------------|
| `agent-events.store` | Core can write to and read from the event log in PostgreSQL |
| `catalog.load` | Two tables that Core needs can be read. It doesn't count the loaded rules. |
| `identity.token` | The sign-in settings are complete. It requests no token. |
| `audit.chain` | The newest 200 audit entries link to each other. Their contents aren't checked again. |

- **Result.** `ready` when all pass, `degraded` when one fails, and `partial` when one couldn't be measured. Core
  stores the result in PostgreSQL under `runtime:startup-readiness:latest`.
- **Effect.** The result informs people. It stops no service and no agent. Changes have their own checks: the
  emergency stop, the approval, and the safeguards of Thor.

### Remaining source boundaries

- An answer about one process says nothing about its replicas or about another service.
- A signal that has no source is shown as not measured. FDAI never fills it with a sample value.
- The cost job reports only how old the newest cost record is. Core loads the costs.

### Independently witnessed AKS result

The Python version read the result of the synthetic check from the Kubernetes API with a second identity.
The Rust version doesn't. On AKS, read the job with `kubectl`, as section
[Synthetic Canary Event](#synthetic-canary-event) says.

### Mixed-model comparison observations

FDAI doesn't measure how often two models disagree. The answers of models never approve a change, so this number
isn't a safety signal today. It becomes necessary when a model takes part in a decision.

## Synthetic Canary Event

The present job is a check of the agents, not an event that runs through the pipeline.

- **What it does.** The job asks Core for the list of agents and fails unless every agent is active. The code is in
  [`scheduled_jobs.rs`](../../../services_rs/core-control-plane/src/scheduled_jobs.rs).
- **Where it runs.** [`expand-enterprise-topology.sh`](../../../scripts/deployment/azure/expand-enterprise-topology.sh)
  creates `caj-fdai-canary` on Azure Container Apps or the CronJob `fdai-canary` on AKS. Other installations have none.
- **What is missing.** No alert is sent when the job fails, and nobody notices when it stops running.

**Target**: an event with a fixed shape enters like a real one, goes through triage, judgment, and audit, and
ends without an action. FDAI alerts when its audit entry is missing after an agreed time. A second system watches
that the check itself still runs.

## Post-Deploy Smoke Test Contract

The scripts that install and update FDAI check these things:

1. **The image runs.** The new revision is healthy and receives the traffic.
2. **The Console answers** on `/healthz` and `/readyz`. On AKS, the other services answer on `/healthz` too.
3. **Sign-in is enforced.** A request without a sign-in gets the redirect to Entra.
4. **An update that fails goes back.** The updater restores the earlier image of each component.

A private installation has no public address, so there the script checks the revision and skips the web request.
The updater is [`update-console-azure.sh`](../../../scripts/deployment/azure/update-console-azure.sh).

**Target**: the parts below aren't automated. Do them by hand after a release that changes how agents work.

- Turn the emergency stop on, see that a change is refused, and turn it off.
- Request one harmless change in shadow, and approve it as a second person.
- Compare the judgment of known cases with the result of the last release.

## Alert Routing

Core sends an alert when the state of a finding or an incident changes. It groups repeats for five minutes.

| Way | Use |
|-----|-----|
| Console | Every alert, stored in PostgreSQL |
| Webhook and Slack | Messages over HTTPS |
| Teams | Messages through a webhook that an Owner sets up |
| Mail with Microsoft 365 | At once, once a day, or off, for each severity |

- **Ownership.** An Owner chooses the ways and the receivers in the Console. FDAI has no on-call schedule.
- **Failure of FDAI itself.** An installation needs an Azure Monitor alert on the container or cluster. A stopped
  Core can't report itself.
- **Target.** Every health signal has a threshold, an owner, a second way, and a recorded test message.

[Channels and Notifications](../interfaces/channels-and-notifications.md) owns the details.

## Audit Investigation Flow

Start with a correlation ID from the Console, a message, or an Azure tag, and follow it to the result.

![Audit Investigation Flow. The main stages are Audit id or correlation id, Event lookup, Tier decision plus confidence, Cited rules and their versions, Risk-gate decision auto or HIL, Approver identity when HIL, Action outcome plus idempotency key, Rollback reference when applicable.](../../diagrams/generated/fdai-operating-and-verification-01.en.svg)

1. Open **Evidence** in the Console and filter the audit entries by the correlation ID.
2. Read which rule or sign led to the finding, and what Forseti decided.
3. Read who approved, with which reason, and when.
4. Read the change, the observed effect, and the way back if the change was undone.

The audit entries form a chain of hashes. Core checks the newest 200 links every minute. A break makes the startup
result `degraded`. [Audit recovery](../../runbooks/pantheon-audit-recovery.md) describes what to do.

## Runbook Set

| Situation | Runbook |
|-----------|---------|
| An incident is open | [Triage](../../runbooks/incident-triage.md) and [mitigation and rollback](../../runbooks/incident-mitigation-and-rollback.md) |
| A deployment failed | [Deployment recovery](../../runbooks/deployment-recovery.md) |
| Core or its region is down | [Control-plane failover](../../runbooks/control-plane-failover.md) |
| The database needs a drill or repair | [Database drill](../../runbooks/db-dr-drill.md) and [PostgreSQL in the cluster](../../runbooks/in-cluster-postgres-operations.md) |
| A service objective burns its budget | [SLO burn](../../runbooks/slo-burn-response.md) |
| Too many alerts | [Alert tuning](../../runbooks/alert-tuning.md) |
| A chaos exercise is planned | [Chaos game day](../../runbooks/chaos-game-day.md) |
| A rule needs an exemption | [Exemption workflow](../../runbooks/exemption-workflow.md) |

**No runbook yet**: failed events, a test of the emergency stop, and emergency access. The first two are
buttons of the agent page.

A runbook says what must be true first, the exact steps, how to check the result, how to go back, and what the
audit records. Real names of resources stay in the private runbooks of a fork. No CI check proves that
every action type has a runbook.

## Version and Configuration Exposure

| Question | Where to look |
|----------|---------------|
| Which release runs? | Image tag of each container app or deployment in Azure |
| Does the running Core match the plan? | `fdaictl verify-active-core-revision` |
| Which settings are active? | **Settings** in the Console, with the source of each value |
| Which action types may change resources? | The controls of the agent page |
| Is the emergency stop on? | The same page |

**Target**: one page that shows the image digest, the version of the catalog, and the active exceptions together.

## Pre-Launch Verification (performance + integration)

No tool in the repository creates load or compares the delay of a release with a budget. Before the first real
change in an environment, a person confirms:

- Discovery found the expected number of resources in every subscription.
- The agent page shows no failed events after one day.
- The what-if control of the agent page gives the expected judgment for known cases.
- One change in shadow, one approval, and one undo worked with a harmless resource.
- The restore of the database was tried, as the database runbook describes.

**Target**: a repeatable replay of known cases, and a load test with an agreed limit for the slowest 5 percent.

## Azure read-investigation release evidence

These live checks ran against Azure in 2026, before the move to Rust. They changed no resource. They show what the
design can do, but they don't prove the present code.

| Case | Kind of check | Result at that time |
|------|---------------|---------------------|
| Who made a change | Live | Passed for people and for services |
| Resource Health | Live | Passed |
| Scope without permission | Live | Passed, reported as unavailable |
| Name that isn't unique | Live | Passed, returned the candidates |
| Shutdown inside a VM | Live and contract | Incomplete. No matching log record was available. |
| Azure limits the requests | Contract only | Passed with synthetic answers |
| Logs are too old | Contract only | Passed |

The checks need to run again with the Rust services before a release can cite them.

## Post-Launch Stabilization Window

Watch FDAI closely in the first days of a new installation. Nothing starts or ends this window for you.

- **Keep shadow.** Leave every action type in shadow until its evidence is good. Core shows the evidence and asks
  for 100 judged cases, no wrong judgment, and 30 days by default.
- **Read daily.** Look at failed events, degraded agents, and the alerts that people marked as expected work.
- **Use the weekly review.** Odin sums up what the agents did and what stayed open.
- **Then relax.** End the window when a week passed without a surprise.

## Open Decisions

- [ ] How long a synthetic event may take before FDAI alerts, and which second system watches the check.
- [ ] Whether `/readyz` should fail without a database, and what the platform should then do.
- [ ] Which team owns each health alert, and which second way it uses.
- [ ] Which release changes require the manual checks after a deployment.

## Related docs

| To learn about | Read |
|----------------|------|
| What is built and what is open | [Implementation ledger](../../roadmap-implementation/operations/operating-and-verification.md) |
| How the services start | [Startup and Lifecycle](startup-and-lifecycle.md) |
| The work of the 15 agents | [Agent Workflows](../agents/agent-workflows.md) |
| What counts as success | [Goals and Metrics](../architecture/goals-and-metrics.md) |
| Assessment of each function | [Functional Readiness](../../user-guide/concepts/functional-readiness.md) |
