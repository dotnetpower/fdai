---
title: Observability and Detection
---
# Observability and Detection

This document describes how FDAI notices that something is wrong: unusual values, a value that grows toward a limit, a violated
rule, and an outage. It also says when a problem becomes an incident.

> **Current state (checked 2026-12-27):** Detection runs in Rust, in Core. The modules, contracts, and jobs that this document
> named earlier were Python. Gone with them are the frozen configuration baseline, the 50 insight recipes, the check of a trace
> across services, the seasonal and combined detectors, and the forecast ledger with its promotion gate. Their design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/rules-and-detection/observability-and-detection.md).

## Design Stance (deterministic-first, not ML-first)

- **Simple statistics first.** Detection compares numbers and rules. No language model decides whether a value is unusual.
- **A finding isn't an action.** It goes to Forseti, and a change needs the risk check, an approval when required, and the seven
  safeguards.
- **Missing data isn't good news.** With too little history, or without a needed property, the check gives no answer.
- **A rule violation, an advisory, or a vulnerability is a finding, never an incident by itself.** Nothing has failed yet.

### When a problem becomes an incident

Core opens an incident without a person only from recorded evidence of impact or compromise
([`incident_promotion.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/incident_promotion.rs)):

| Evidence | Kind of incident |
|----------|------------------|
| Azure reports that a service or a resource is down, unplanned | Service |
| A Defender for Cloud alert of high severity or above | Security |
| Somebody used a decoy | Security |
| One actor goes through several attack stages within one hour | Security |
| A weaker Defender alert on a resource with an open security finding of high or critical severity | Security |

Every other alert is a sign. A person can make it an incident in the Console, or mark it as planned work. Incidents that earlier
versions opened for a violated rule are closed with `reclassified_as_finding`, unless an operator worked on them.

How an incident ends:

- **An outage that Azure reported** ends when Azure reports recovery.
- **A service incident that a person opened from another alert** ends after a real change that Thor carried out and whose effect
  Heimdall observed. The change must belong to the incident. A dry run, a drill, a change without a seen effect, or a new
  sighting after the change keeps it open.
- **A security incident** ends only by a person.

### Baseline evaluation

Every two minutes, and after a change, Core checks the recorded resources against the active rules
([`part2_forseti_evaluate_with_opa.rs`](../../../services_rs/core-control-plane/src/pantheon_control_loop/part2_forseti_evaluate_with_opa.rs)). Each pair of a
resource and a rule ends as compliant, violated, or undecided. A check whose property isn't recorded is undecided.

The results and their totals are stored in `state_kv` under `baseline-evaluation:`. The totals also say whether the environment was
too large for one pass. There is no separate, signed proof that every pair was covered, so read the numbers as counts of what was
checked.

### Configuration drift

Drift has two simple meanings in Rust:

- **Many changes:** the tenth configuration change of one resource within an hour raises a drift event.
- **A broken rule:** the Console page **Configuration Baselines** lists open violations.

**Not built:** a frozen copy of a reviewed environment, and a comparison with it. The rules are the only description of the
wanted state.

## 1. Event Correlation

Huginn turns signals into events, once each ([`huginn.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/huginn.rs)).

- A signal with the id of its sender counts once, however often it arrives. Without an id, equal symptoms within half a minute
  count as one.
- An event keeps its correlation id through every later step, so one page can show the whole case.
- Heimdall reports the same symptom on the same resource once an hour, and a lasting unusual value once a day.
- Resources that fail together in one subscription are one incident. Defender alerts for the same resource are one incident.

Grouping says that events belong together. It doesn't say why. There is no grouping by similarity of text, and no measured rate
of how much noise is removed.

## 2. Anomaly Detection

Once an hour, Heimdall gets the last finished hour of every metric with the 72 hours before it
([`heimdall.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/heimdall.rs), [`detect.rs`](../../../crates/core/fdai-agents/src/detect.rs)).

| Step | Rule |
|------|------|
| History | At least 12 earlier hours. With fewer, there is no result |
| Usual value | The median, so one old peak doesn't hide a new one |
| Unusual | At least 4 times the usual spread, and at least 30% away. For availability, 0.05% is enough. When more than half of the hours have the same value, the spread comes from the other hours, so a value that occurs now and then is usual |
| Bad | Only the bad direction counts: more errors, delay, waiting work, dead letters, or restarts, and less availability. A percentage of use counts from 60% |

A change in traffic alone is never reported. The reason in the event names the value and the usual value.

Other detectors:

- **Log errors and critical metrics:** the log and metric collector raises an alert when at least 15% and at least five of the log
  records of a resource are errors, or when a platform metric reaches a critical level. The agents get exactly these problems, with
  the measured values as the reason. While the alert of the collector is open, Bragi doesn't tell people a second time.
- **Repeated security events:** three within one hour for one person or resource.
- **Cost:** Njord compares the daily cost of a service in the same way.
- **Drills:** an anomaly on a resource that FDAI disturbs in a drill has the severity low.
- **Mandatory security checks:** a separate observer reads Azure logs and configurations every 5 minutes, every 15 minutes, and
  every week ([`mandatory_monitoring_observer`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs)).

A limit of this method: it doesn't know the day of the week. A peak on every Monday can look unusual, because the history has only
three days.

### Operational insight recipe catalog

[`rule-catalog/operational-insights/catalog.yaml`](../../../rule-catalog/operational-insights/catalog.yaml) describes 50 conditions,
such as low disk space or a certificate that ends soon. **No program reads this file.** It is a list of ideas.

### Distributed trace continuity

**Not built.** FDAI doesn't check whether a trace continues across all services.

### When an alert ends

An alert ends when its subject is over, not when somebody has read it:

- **A finding:** when the finding is closed, or when it went away together with its resource. The same problem later is a new
  finding with a new alert.
- **An agent:** when the agent works again or has another state.
- **A log error burst or a critical metric:** when the measured value is normal again.
- **An unavailable resource:** when Azure Resource Health reports it as available. The alert has the severity low when Azure says
  that a person or automation stopped the resource, and high for every other cause.
- **A deleted resource:** its alerts about a critical metric or missing availability end after a day outside the inventory.
- **An alert that the agents need help with a signal:** when another record proves that the signal is over. Azure reported the
  deletion of the resource, the collector that measured the signal ended its own alert about the resource, or the cost of the
  service is usual again. The alert keeps this reason. Without such a proof it stays open. While it is open, the same problem
  is not told again.
- **An alert that a resource is open to the internet** (`al-10`, `al-11`, `al-18`, `pq-02`): a day after the alert at the
  earliest, when Azure reported the deletion of the resource after the alert and the inventory no longer holds it. When only a
  rule of the resource was removed, the alert stays for a person. So does an alert that also tells about another act.
- **An alert of an activity signature about a new role:** when the inventory shows that the role is a known one without
  administrator rights. An unknown or custom role stays for a person, and so does a role that `al-06` reports.

An alert that a person promoted to an incident stays, because the incident ends on its own evidence. Alerts about a single moment,
such as an operation in the Azure Activity Log, have no later state and stay open until a person handles them.

### Attacks on accounts

FDAI reads the sign-ins of people, applications and managed identities, the directory changes and the risk events of Microsoft
Entra ID. It judges each record, and it also compares it with the seven days before and with the changes around it.

| What is found | Examples |
|---|---|
| Entry | Guessed passwords, also spread over many addresses; password-only sign-ins by scripts, old mail protocols or through another tenant; device codes; a sign-in from an address that a policy blocks |
| Stolen application access | A secret tried in several applications, or used from a new address |
| A way back in | A sign-in method, app secret, consent, guest, account or device added after a suspicious sign-in; a new owner who adds a secret; a changed domain federation |
| Privilege and covering up | A standing administrator role; weaker sign-in policies; a user risk dismissed before the password was reset; sign-in methods of many users removed |
| Return | A sign-in in the attacker's way after the password was reset, the sessions were ended or the account was blocked |

Three rules keep the alerts few:

- **One attack, one incident:** steps that share an account, an address or an application are joined and told in the order in
  which they happened. The incident alert is critical and comes again only when the attack grew.
- **One alert for each account and rule in 24 hours:** guessing that reaches many accounts counts as one attack on the tenant,
  with one alert in six hours.
- **Daily work stays quiet:** refused changes, role activations for a limited time, the directory synchronization, a password reset
  by the help desk and automation that comes from the same address every day raise no alert.

The alerts belong to the rule `AP-12`, so its switch turns them off. FDAI can only judge what it can read:

| Source | Needed for | Prerequisite |
|---|---|---|
| Sign-in and directory logs | Every rule above | Entra ID P1 and `AuditLog.Read.All`, or diagnostic settings that send the logs to the workspace |
| Non-interactive and service principal sign-ins | Stolen application access, scripts, return with an old session | The same; both log categories must be switched on |
| Risk events and risk state | Signs that only Microsoft can see, such as leaked passwords | Entra ID P2, `IdentityRiskEvent.Read.All` for the events and `IdentityRiskyUser.Read.All` for the state |
| Named locations and Conditional Access policies | Changes from outside the company network, sign-ins from blocked addresses | `Policy.Read.All`, and trusted locations defined in Entra ID |
| Microsoft 365 audit log | Mailbox rules and mailbox access | The Microsoft 365 connector of the workspace |

## 3. Predictive / Forecasting

A forecast is a straight line through the hourly values. It counts only when the line explains at least 60% of the variation and
the value rises.

| Agent | What it forecasts | How far |
|-------|-------------------|---------|
| Freyr | A resource reaches 90% of its processor, memory, disk, or connections | 72 hours |
| Heimdall | Errors or delays reach twice their average | 24 hours |

A forecast changes nothing. It is an event that Forseti judges.

### Forecast validation and outcome closure

Heimdall checks its own forecasts. It stores the limit and the time. When the value reaches the limit in time, the forecast was
right. When the time passes, plus two hours, it was wrong. It publishes the result, and Norns learns from it:

- Norns judges a kind of forecast after at least five results.
- A kind that is often wrong can only lose trust. FDAI then asks a person before it acts on that kind.

When FDAI changed the resource after the forecast and the limit wasn't reached, the result is `prevented`. It counts neither as
right nor as wrong. FDAI doesn't know this for a change by a person, so such a forecast counts as wrong. Precision, recall, and
lead time aren't measured. For the separate forecasts of the simulation, see
[Assurance Twin](../operations/assurance-twin.md#scalar-feedback-reliability).

## 4. Root-Cause Analysis

[Root-Cause Analysis](root-cause-analysis.md) describes it. Today a worker shows the most likely cause of the largest symptom. Its
result is a statistical hint.

## Plugging Into the Control Loop

```text
Azure activity, metrics, cost, health, Defender
  -> Huginn: one event per signal
  -> Heimdall, Freyr, Njord: unusual values and forecasts
  -> Forseti: verdict from rules, similar cases, and discussion
  -> Var: asks a person when needed
  -> Thor: the isolated executor makes the change
  -> Heimdall: did the effect appear?
  -> Saga: audit log
```

The agents exchange events through PostgreSQL. No detector has its own way to change something. See
[Agent Pantheon](../agents/agent-pantheon.md).

## AIOps Alignment

| Common AIOps feature | FDAI |
|----------------------|------|
| Alerts and incidents | Yes, with strict evidence for an incident |
| Unusual values | Yes, with a method that can be explained |
| Forecasts | Yes, simple trends |
| Cause of a problem | A hint, not a verdict |
| Machine learning as the main engine | No. Rules and statistics come first |
| A model that recommends and executes | No. A change needs the risk check |

## Configuration and Safety

The limits in this document are fixed in the code. A rule can be turned off or changed in the Console, but the numbers for unusual
values and forecasts can't. The settings for incidents by repetition, such as a number of repeats, are gone, because a repetition
doesn't open an incident any more.

Text from logs and alerts is data. It can't give an instruction to an agent.

### Runtime delivery status

Everything here runs inside Core as background work. The separate analyzer job, its receipts, and the commands that read evidence
for incidents and forecasts are gone, and the Terraform for that job starts nothing that exists. Heimdall reports
`detection_readiness` when the resource check stops: the state is `stale` when the last check is older than 15 minutes, or older
than three intervals.

## Resolved Decisions

| Decision | Value today |
|----------|-------------|
| Method for unusual values | Median and spread, no season |
| Forecast | Straight line, 72 hours for capacity and 24 hours for errors and delay |
| History before a result | 12 hours |
| Results before a forecast is judged | 5 |
| Trial phase of a detector | None. A detector is active from the release that contains it, but its events alone change nothing |
| Planned work | Only a drill lowers the severity. FDAI knows no other maintenance window for an unusual value |

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/observability-and-detection.md) |
