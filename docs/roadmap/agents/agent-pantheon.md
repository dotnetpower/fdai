---
title: Agent Pantheon
---
# Agent Pantheon

FDAI has a fixed team of 15 agents. They observe, judge, ask, change, check, restore, record, and learn, and
they work together through events. This document says what each agent does, what it may not do, and how the
events flow. The team is defined upstream, and a fork never adds or renames an agent.

> **Scope:** the pantheon is customer-agnostic. Every agent name, object type, and action referenced below is generic. Per-customer bindings live in a fork ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
>
> **Implementation focus:** Azure is the only implemented target; the agents exchange events through PostgreSQL, as [How the agents run](#how-the-agents-run) describes ([FDAI Core Principles](../../../.github/copilot-instructions.md#fdai-core-principles-must)).

## How the agents run

The 15 agents run inside the Core service. They start with the service and work on events, without a
request from a person or a schedule outside the service.

- **Store first.** An agent publishes by adding a row to `agent_event` in the FDAI database, in the same
  transaction as its own state. One `agent_event_delivery` row exists for each agent that subscribes.
- **Deliver in the process.** Core wakes the subscribers itself. The agents don't use a message broker such as
  Event Hubs. Only signals from outside, such as Event Grid events and Azure Monitor alerts, use external
  services, and they enter through Huginn.
- **Finish after the work.** A delivery is done only when the handler commits. After a crash, another replica
  continues. A failing delivery is retried with growing delays for about half an hour and then set aside, and an
  operator can send it again. After 8 failed attempts, Heimdall reports the agent as degraded.
- **Keep the order.** Events of one resource reach one agent in order. Other resources don't wait.
- **One writer.** Core refuses to store an event when the agent doesn't own the topic.
- **Shadow first.** Every action type starts in shadow, where nothing changes in Azure. An approved shadow run
  ends as `recorded`. An owner turns on real changes for one action type. Core accepts that only after the action
  type has the shadow days, samples, and accuracy that its catalog entry asks for.

The registry is `SPECS` in [`fdai-agents`](../../../crates/core/fdai-agents/src/spec.rs), the runtime is
[`agent_runtime`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs), and its tests run the agents
against a real PostgreSQL. [Agent workflows](agent-workflows.md#implementation-status) lists what works end to end.

## 1. Design principles

The 15 agents are the FDAI control loop with names and clear duties. They work inside the safety rules
of [architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) and never
around them.

- **Rules first.** Rules and measurements decide. A model only helps with a case that no rule covers,
  and its answer always goes to a person (§8).
- **Facts support, agents decide.** The operating ontology describes resources, relationships, and
  evidence. It never judges, approves, or executes.
- **The loop closes with a measurement.** An accepted call to Azure is not a result. Heimdall reads the
  new value back before a change counts as done.
- **One writer for each topic.** Exactly one agent publishes an object type. Any agent may subscribe
  (§6.1).
- **The judge is not the executor.** Forseti judges, Var collects the approvals, Thor starts the change,
  Vidar restores, and Saga records. None of them takes over the duty of another.
- **Missing evidence means a person.** An agent that can't judge says so. It never guesses and never
  drops an event.
- **The set is fixed.** A fork sets the limits in §10. It never adds, removes, or renames an agent.

## 2. Organization chart

Thor (operations) and Forseti (judgment) report to Odin. The four governance agents report to Odin
independently. The domain specialists and the sensing agents belong to Forseti, so that evidence feeds
judgment and not execution.

![2. Organization chart. The main stages are Odin / (Master Planner), Thor / (Responder), Forseti / (Judge), Mimir / (Rule Steward), Muninn / (Memory), Saga / (Auditor), Norns / (Learner), Vidar / (Recovery), Bragi / (Narrator), Var / (Approver), Huginn / (Event Collector), Heimdall / (Observer).](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-01.en.svg)

## 3. Runtime relationship diagram

The arrows are events on topics. No agent calls another agent.

![3. Runtime relationship diagram. The main stages are Huginn, Heimdall, Forseti, Mimir, Muninn, Njord, Freyr, Loki, Thor, Vidar, Var, Saga.](../../diagrams/generated/fdai-roadmap-agents-agent-pantheon-02.en.svg)

A finding or a signal takes this way through the agents:

1. **See.** Huginn stores what comes from outside, and the policy check stores findings. Heimdall, Njord,
   and Freyr find unusual behavior, cost, and capacity.
2. **Judge.** Forseti compares it with the rules, the learned changes, and the evidence, and publishes one
   verdict: `auto`, `hil`, `deny`, or `abstain`. Two opposed proposals for one resource go to Odin.
3. **Ask.** Var asks people when a person has to decide.
4. **Prepare.** Vidar records how to restore the resource before anything changes.
5. **Change.** Before a real change, Thor checks the safeguards and asks the isolated executor for a dry run.
   Only then does Var ask a person, who sees the result. Thor repeats the dry run right before the change. In
   shadow, only a dry run happens. Azure may accept a request and give up on it later. The executor then keeps
   the reason and sends the request again once a minute, until the time limit of the action ends the run as failed
   with that reason.
6. **Check.** Heimdall reads the resource again. Vidar restores it when the effect is missing or when the
   resource gets worse.
7. **Remember.** Saga records every event, and Muninn closes the case.
8. **Learn.** Norns finds a pattern in the closed cases, Mimir checks it, and a person activates it. The
   next judgment follows it.

### 3.1 Multi-objective arbitration

Two proposals can want opposite things for one resource within 24 hours, for example more instances and a
smaller size. Forseti then asks Odin.

- The goals have a fixed order: security, reliability, capacity, cost. The more important goal wins.
- Equal goals need a person. So does a winner whose finding is more than one severity step weaker than
  the other one.
- The proposal that loses is withdrawn, and Saga records the reason.
- If a person approves one of two opposed changes, the other question is withdrawn.

Odin has no weights to tune. The fixed order is easy to explain, and a person can still decide otherwise.

### 3.2 Discovery-loop learners (Norns)

Norns learns only from closed cases, settled forecasts, and answers of people. It proposes, and never changes a rule.

| Proposal | Evidence that it needs | Effect after a person activates it |
|----------|------------------------|-------------------------------------|
| `require_approval` | At least 2 failures, and 20 percent of the cases failed | A person decides every time |
| `stop_proposing` | At least 5 refusals, and 80 percent of the answers were refusals | The action is no longer proposed |
| `allow_auto` | At least 20 cases that people decided, without a failure or a refusal | Nobody is asked in shadow |
| `new_rule` | 5 signals of one kind that nobody could solve | Mimir drafts a rule for an owner |

- **`allow_auto` is narrow.** In shadow, nobody is asked. Every real change still needs a person. The first
  failed run withdraws the permission.
- **Limits.** Mimir refuses to relax a rule with critical or high severity.
- **Forecasts.** After 5 settled forecasts of one kind, Norns proposes `require_approval` for that kind when at
  least 2 of them, and 20 percent, were wrong. A forecast never gains freedom this way. A limit that was not reached
  after a change by FDAI on the same resource does not count, because the change can be the reason. With fewer than 5,
  nothing is proposed, and the weekly review says that they are too few.
- **After a refusal.** Norns waits until it has twice the evidence.
- **A way back.** An owner can withdraw every learned rule in the console, and Forseti then judges the open
  findings again.

## 4. Agent catalog

> **Machine-readable source of truth**: `SPECS` in
> [`crates/core/fdai-agents/src/spec.rs`](../../../crates/core/fdai-agents/src/spec.rs). The test
> [`documents.rs`](../../../crates/core/fdai-agents/tests/documents.rs) compares the names, layers, owned
> object types, and topics in both languages with it.

Layer: `1` = domain specialist, `2` = pipeline (sensing, judgment, operations, interface), `3` = governance.

| Name | Role | Layer | Owned object types | Main duty | Model in the event path? |
|------|------|-------|--------------------|-----------|--------------------------|
| Odin | Master planner | 3 | ArbitrationDecision, PortfolioReview | Decides between opposed proposals and reviews the week | no |
| Thor | Responder | 2 | ActionRun | The only agent that starts a change | no |
| Forseti | Judge | 2 | Verdict, SecurityEvent, ArbitrationRequest, ProspectiveLineage | Judges findings and signals, and never executes | no |
| Huginn | Event collector | 2 | Event, Change | Receives signals, readings, cost, and due times | no |
| Heimdall | Observer | 2 | Anomaly, Drift, Forecast, ForecastOutcome, RetrievalValidation, EvidenceConflict, RecoveryEffectObservation, AgentHealth | Finds unusual behavior, checks the effect of changes, and watches the agents | no |
| Vidar | Recovery | 2 | Rollback | Prepares and requests the undo of a change | no |
| Var | Approver | 2 | Approval | Asks people and enforces who may answer | no |
| Bragi | Narrator | 2 | Conversation, Turn, HandoffEscalation, PostTurnReview | Tells people what they need to know | no |
| Saga | Auditor | 3 | AuditEntry, Issue | Writes the audit chain and opens issues | no |
| Mimir | Rule steward | 3 | Rule, Policy, PolicyActivationRequest, RuleGenerationBuildRequest, RuleGenerationBuildResult | Checks proposed rules and asks people to activate them | no |
| Muninn | Memory | 3 | StateSnapshot, ContextIndex | Closes cases and removes old data | no |
| Norns | Learner | 3 | RuleCandidate, Pattern | Finds patterns in cases and proposes changes | no |
| Njord | Cost | 1 | CostAnomaly | Finds unusual cost, prices changes, and watches budgets | no |
| Freyr | Capacity | 1 | CapacityForecast, CapacityGraduationRecommendation | Forecasts when a resource is full and finds idle ones | no |
| Loki | Chaos | 1 | ChaosExperiment, ResilienceScore | Scores resilience and proposes drills | no |

### 4.1 Per-agent task inventory

The lists say what each agent does on an event and what it does by itself as time passes.

#### Odin

- **On events.** Decides an arbitration request. Remembers which agents are unhealthy.
- **By itself.** Once a week, publishes `object.portfolio-review`: verdicts for each goal, changes, median time
  to restore, median time until people answer, forecasts, conflicts that people must decide, the three weakest
  resources, rules that stay quiet for more than 90 days, and unhealthy agents.

#### Thor

- **On events.** Turns a verdict or an approval into one `ActionRun`, and follows it to its end (§7.2).
- **By itself.** Continues runs that wait, for example for a lock, an executor, or the end of an emergency stop.

#### Forseti

- **On events.** Judges signals, forecasts, cost peaks, and drills. Remembers rules, readiness, and disputed
  evidence.
- **By itself.** Judges up to 50 new findings on each tick. A finding that fails five times goes to a person.
  Tests its own judgments once a day.
- **What is already known.** Adds two facts to a problem before the judgment. For an unusual metric or a forecast, it
  adds up to three causes that the comparison of the telemetry found within the last day. For a finding, it adds
  the changes of FDAI that already fixed the same rule on the same resource, because something put the old setting back.
  The agents discuss the causes, and a person reads both in the question for an approval. Neither changes the
  judgment: a cause is a hint from the order in time, and no proof.
- **Extra review.** Reviews a scope before another team takes it over.

#### Huginn

- **On signals.** Stores a signal before it confirms it. Every signal becomes an `object.change`. A symptom, a
  security signal, and a handover also become an `object.event`.
- **No duplicates.** Ignores a repeated id of the same sender. Without an id, equal symptoms within 30 seconds
  count as one.
- **By itself.** Publishes each finished hour of each metric, the newest day of each cost series, handover tags,
  and the due times of Python tasks. It reads raw metrics too, so a missing hourly job stops nothing.

#### Heimdall

- **On events.** Reports a symptom, an unusual reading, many changes in one hour, and repeated security events.
- **After a change.** Reads the resource until the new value is there, at most 45 minutes. It watches the
  resource for 10 minutes after a change that can disturb it, and it also reports whether metrics show the health.
- **After an undo.** Reports whether a later inventory shows the old value again. This is the evidence that this kind
  of undo works.
- **By itself.** Checks the agents, the resource check, and whether each resource is visible enough to change.
  Settles its own forecasts as correct, wrong, or prevented by a change of FDAI. Every 15 minutes, compares request errors and availability with the
  objective of an owner, and reports a service that uses its allowed errors too fast or used them up. It does the same
  for a backup that is older than the owner accepts.

#### Vidar

- **Before a change.** Records what an undo would restore. If nothing can restore it, a person must decide.
- **After a change.** Requests the undo when the effect is missing, when the resource gets worse, or when a drill
  ends.

#### Var

- **On events.** Puts a question to people, the most severe first and at most 20 at a time. Severe questions and
  problems that happen now pass a full list (§7.2). A request from the incident page is accepted only for an action
  that the executor can perform on that resource, and with valid parameters.
- **Rules for answers.** A person who asked for a change can't approve it, and one person counts once. One refusal
  ends the question.
- **By itself.** Ends questions that nobody answered (§7.2).

#### Bragi

- **On events.** Sends an alert for unsolved severe signals, new severe findings, unhealthy agents, issues, new
  learned rules, and the weekly review. Repeats become one message with a counter.
- **By itself.** Reports that a console conversation took place, without a copy of what people wrote.

#### Saga

- **On events.** Adds every event to an audit chain in which each entry holds the hash of the one before. Hourly
  readings are not audited.
- **Issues.** Opens an issue in FDAI for a failed undo, a failed or unproven run, a rollback, and an expired
  approval. People read issues through the alert channels.
- **By itself.** Checks the chain again, part by part. A changed entry becomes a critical issue.
  It also remembers the first and the last entry of a check, and how many entries come before the ones it compares.
  Removed entries at either end therefore become an issue once too. The first check only remembers the start, and
  somebody who can also change the memory of the agent in the database can hide a removal.

#### Mimir

- **On events.** Checks the evidence of a proposal, judges earlier verdicts again with it, and asks a person to
  activate it. Drafts a rule for signals that nobody could solve.
- **Withdrawal.** Turns off a learned permission after the first failed run. Returns an action to observe only at the
  first sign that one of its real changes went wrong. This goes before the decision of an owner, who can turn it on again.

#### Muninn

- **On events.** Closes a case after its last audit entry and publishes it for Norns and Forseti. A case is
  kept for 400 days.
- **By itself.** Publishes a snapshot of the state every hour. Removes a case 30 days after its end. Removes events after 30 days,
  events whose original is in the audit log or the ontology after 7 days, and readings after 2 days, and only when every subscriber is done with them.

#### Norns

- **On events.** Counts results and answers for each rule and action, and proposes a change when the evidence is
  enough (§3.2). It also counts settled forecasts and repeated problems in conversations.

#### Njord

- **On events.** Reports a daily cost that is far from its own history and that matters for its scope. Adds the
  monthly price to a proposed change of size or count.
- **By itself.** Compares the month with the budget of an owner every 6 hours. It uses the public price list of
  Azure and keeps a price for 7 days.

#### Freyr

- **On events.** Warns when a value reaches 90 percent within 72 hours. Proposes a smaller size for a resource
  that was idle for two days while the cost of its scope rose.

#### Loki

- **On events.** Scores the resilience of a resource from 0 to 100 from its runs and incidents.
- **By itself.** Proposes one drill a week and one real undo a month. When a change waits for the evidence that its
  undo works, Loki proposes that test too. A person decides each of them, and a real one runs only on a resource
  with the tag `fdai-drill: allowed`.

### 4.2 Per-agent KPI (success and degradation signals)

FDAI measures these values today:

| What | Where it comes from | Who uses it |
|------|---------------------|-------------|
| Delay and retries of each agent, compared with its last 72 hours | Delivery rows of the event log | Heimdall reports a slower agent |
| Share of verdicts that people confirmed, for each rule and ActionType | Closed cases | The promotion gate, the calibration of Forseti |
| Correct and wrong forecasts | Settled forecasts of Heimdall | Norns, the weekly review |
| Median time to restore, and until people answer | Runs and approvals | The weekly review |
| Verdicts that differ when they are judged again | Daily self test of Forseti | Norns, Mimir, and people |

#### System-level KPI

A target for each agent doesn't exist yet. It needs a baseline from an operating environment, and none has
produced one. [Goals and metrics](../architecture/goals-and-metrics.md) holds the targets of the whole system.

### 4.3 Per-agent degradation policy

An agent is *stopped* when nobody has seen it for two minutes, *degraded* when one of its events failed eight
times, and *slower than usual* when its delay or its retries grow far beyond its own history.

| Agent | What happens while it doesn't work |
|-------|------------------------------------|
| Thor, Forseti, Heimdall, Vidar, Saga | No new change starts. Waiting runs show `agent_not_healthy` and continue after the recovery. |
| Var | Questions stay open, and nothing runs without an answer. |
| Huginn | Senders repeat their signals. Readings and cost are read later. |
| Bragi | Messages wait in the event log and leave later. |
| Odin | Opposed proposals wait. |
| Muninn, Norns, Mimir | Learning waits. Judgments use the rules that are active now. |
| Njord, Freyr, Loki | Their warnings and drills come later. Approval requests show no price. |

Common rules:

- An event of a stopped agent stays in the log, so the agent loses nothing.
- Thor, Vidar, and Saga stop at a failed event of a resource until an operator sends it again. Their next step
  would otherwise build on an unknown state.
- People hear about a problem once. The recovery is recorded and shown in the console, without a message.

### 4.4 Task tier classification (LLM policy per task)

| Tier | What it uses | What it may lead to |
|------|--------------|---------------------|
| T0 | A rule, a threshold, or a table | Any route that the ActionType allows |
| T1 | At least two similar cases of the same resource type that ended well, and none that failed | A question to a person at most |
| T2 | The conclusion of a discussion between the agents (§8) | A shadow run that a person decides. Never a real change |

Forseti tries the tiers in this order and only for signals. A finding always comes from a rule, so it is T0.

## 5. Ontology integration

`Agent` is an object type of the operating ontology, so the organization chart and the ownership can be queried
next to other types. Its schema is
[`Agent.yaml`](../../../rule-catalog/vocabulary/object-types/Agent.yaml).

Two registries exist, and they answer different questions:

- **Event ownership.** `owns` in `SPECS` says which agent publishes `object.<type>`.
- **Graph ownership.** The `lifecycle` block of an object type names the one agent that may create and close its
  instances in the graph.

A type can be in one, both, or none of them. [Operating ontology - Agent ownership](../architecture/operating-ontology.md#agent-ownership)
has the current list.

## 6. Communication contract

Agents work with each other through events (§6.1). People talk with FDAI through the console (§6.2). A
conversation never becomes an approval or a change by itself (§7.7).

### 6.1 Typed port

An event has a topic, a payload, a correlation id, and an idempotency key. A second event with the same key is
ignored. An event can also name a resource, and then the events of that resource stay in order.

The code refuses an event when the agent doesn't own the topic. An event that would be more than 40 steps away
from its first cause is refused too, so a loop between agents ends.

| Topic | Publisher | Subscribers |
|-------|-----------|-------------|
| object.arbitration-decision | Odin | Forseti, Saga |
| object.portfolio-review | Odin | Bragi, Saga |
| object.action-run | Thor | Heimdall, Vidar, Var, Saga, Mimir, Loki |
| object.verdict | Forseti | Odin, Thor, Bragi, Saga |
| object.security-event | Forseti | Heimdall, Saga |
| object.arbitration-request | Forseti | Odin, Saga |
| object.prospective-lineage | Forseti | Saga |
| object.event | Huginn | Forseti, Heimdall, Saga, Njord, Freyr, Loki |
| object.change | Huginn | Forseti, Heimdall |
| object.anomaly | Heimdall | Forseti, Saga |
| object.drift | Heimdall | Forseti, Saga |
| object.forecast | Heimdall | Forseti, Saga |
| object.forecast-outcome | Heimdall | Saga, Norns |
| object.retrieval-validation | Heimdall | Saga, Mimir |
| object.evidence-conflict | Heimdall | Forseti, Saga |
| object.recovery-effect-observation | Heimdall | Thor, Saga |
| object.agent-health | Heimdall | Odin, Bragi, Saga |
| object.rollback | Vidar | Thor, Forseti, Saga |
| object.approval | Var | Thor, Saga, Mimir, Norns |
| object.conversation | Bragi | Muninn |
| object.turn | Bragi | Muninn |
| object.handoff-escalation | Bragi | Saga |
| object.post-turn-review | Bragi | Norns |
| object.audit-entry | Saga | Muninn, Norns |
| object.issue | Saga | Bragi, Saga, Mimir |
| object.rule | Mimir | Forseti, Bragi, Saga |
| object.policy | Mimir | Saga |
| object.policy-activation-request | Mimir | Var, Saga |
| object.rule-generation-build-request | Mimir | Mimir |
| object.rule-generation-build-result | Mimir | Heimdall |
| object.state-snapshot | Muninn | Saga |
| object.context-index | Muninn | Forseti, Saga, Norns |
| object.rule-candidate | Norns | Saga, Mimir |
| object.pattern | Norns | Saga |
| object.cost-anomaly | Njord | Forseti, Saga, Freyr |
| object.capacity-forecast | Freyr | Forseti, Saga |
| object.capacity-graduation-recommendation | Freyr | Forseti, Saga |
| object.chaos-experiment | Loki | Forseti, Saga |
| object.resilience-score | Loki | Forseti, Saga |

`object.event` carries kinds such as `signal.symptom`, `signal.security`, `signal.handover`, `signal.schedule`,
and hourly readings. A new kind needs no new topic.

### 6.2 Conversational port

The console chat answers questions with read-only tools. It isn't part of the event path, and no agent waits for
it. [Narrator routing and latency](../interfaces/narrator-routing-and-latency.md) describes it.

Bragi publishes `object.conversation`, `object.turn`, and `object.post-turn-review` after a conversation. They
hold counts and references, and never the words of a person.

### 6.3 NL query orchestration

The chat chooses its tools from the question. The names of the agents appear in the answer as the owners of the
facts, for example Saga for the audit log. This doesn't start the agent. The same holds when a person names an
agent with `@`: the chat reads the events of that agent, and Bragi writes the answer
([how it works](../interfaces/operator-console-runtime-model.md#411-cross-process-agent-introspection)).

#### 6.3.1 Shadow answer planning

The Rust runtime has no separate shadow planner for answers. It was part of the removed Python runtime.

### 6.4 Handoff escalation protocol

A problem that the agents can't solve goes to a person:

1. Forseti publishes a verdict with the route `abstain` and the reason.
2. For critical and high severity, Bragi stores an alert for the console and the configured channels. It publishes `object.handoff-escalation`, and
   Saga records it.
3. The same problem within an hour raises the counter of the alert.
4. After five unsolved signals of one kind, Norns proposes a rule, and Mimir drafts it.
5. When an owner uses the draft, Bragi closes the earlier alerts about it.

A signal with medium or low severity is recorded and counted, but it sends no alert.

FDAI doesn't create GitHub issues for a handoff. Issues stay in FDAI, because customer details don't belong in the
tracker of the product. A person can open one from the alert.

### 6.5 Conversation state and per-user context

The Operator service stores conversations for each signed-in person. The agents don't read the text. Bragi doesn't
learn preferences of a person, because a preference must never change a judgment.

## 7. Ontology actions

An ActionType describes a change: its parameters, its undo, its limits, and the evidence that it needs before an
owner turns it on. [action-ontology.md](../decisioning/action-ontology.md) defines the schema.

### 7.1 Global action role binding

The roles are the same for every ActionType:

```yaml
judge: Forseti
approver: Var
executor: Thor
auditor: Saga
rollback_owner: Vidar
```

An ActionType can't change them, and a role field in a catalog entry fails the schema check.

### 7.2 Lifecycle state machine

One `ActionRun` goes through these states:

| State | Meaning |
|-------|---------|
| `planned` | Thor accepted the verdict |
| `awaiting_approval` | Var asks people |
| `recommended` | Nobody is asked, because the edition has no approval queue or the Executor cannot make this change on this resource (`by_hand`). The change stays a recommendation until the problem is gone, a newer verdict replaces it, or the edition and the Executor allow the question. Waiting questions are sorted again when the edition or the abilities of the Executor change |
| `queued`, `held` | The run waits for its turn, a lock, the executor, a healthy agent, the end of an emergency stop, a fresh resource graph, the evidence that its undo works, or the return of its action to observe only after another change went wrong |
| `executing`, `executed` | The executor works, or it finished and Heimdall checks the effect |
| `succeeded` | Heimdall saw the new value, and the metrics after the change look as usual. A change of a tag needs no metrics |
| `effect_missing`, `stopped`, `drill_observed` | Vidar has to restore the resource |
| `rolling_back`, `rolled_back`, `rollback_failed` | The undo runs, is done, or failed |
| `replaced_by_another_change` | Somebody else changed the value, so FDAI leaves it alone |
| `recorded` | A shadow run ended without a change |
| `unverified`, `failed` | Nobody can measure the effect or the health after it, or the change failed |
| `rejected`, `expired`, `superseded` | A person refused, the time ended, or the reason is gone |

**Time limits.** A question waits for 72 hours, or for the shorter time that an owner sets on the runtime settings
page (1 to 72 hours). An approval is valid for 24 hours until the change starts. After that, the run ends as
`expired`.

**Who has to approve.** In shadow, the route decides whether a person is asked. A real change always needs a person,
even when the route is `auto`. A change that nobody can undo needs two different people, and a restart needs one.

**Stopping everything.** The emergency stop in the console holds every change. So does a runtime policy that an owner
sets to read-only. Thor checks both before a change, and the isolated executor checks them again. An undo may still run.

**Seal of Core.** Every service of an installation reaches the same database, so the name of a publisher in
`agent_event` proves nothing by itself. Core seals each approval and each observation of an effect with the token that
only Core and the isolated executor share. The executor changes a resource only when the seal of the approval fits the
stored event, and the same holds for the proof that an earlier undo worked. An approval from before this rule has no
seal and must be given again. An order to undo a change needs no seal, because it can only bring back the value that
the executor recorded. The seal doesn't protect the decision of a person before Core reads it: the Console stores that
decision in the shared database. Separate database accounts for each service are still missing.

**Stop condition.** The ActionType in the catalog declares it, and both Core and the executor read it there. FDAI
evaluates these kinds:

| Kind in `stop_conditions` | Who measures it |
|---------------------------|-----------------|
| `provider_api_error_streak` | The executor counts failed calls to Azure in a row |
| `time_box_exceeded_seconds` | The executor measures how long Azure works on the change. For a drill, it is the length of the drill |
| `dependent_resource_degraded` | Heimdall looks for a high or critical anomaly on a resource that depends on the target |
| `target_resource_degraded` | Heimdall looks for one on the target. FDAI adds this kind to every change |

When one of them is met, Vidar restores the old value. The approval request names the declared kinds that nothing
measures, such as an error rate. If nothing measures any of them, a real change is refused. The executor refuses a
condition that it doesn't know or that differs from the catalog.

**Stop condition of a drill.** Heimdall checks it on every tick, and the undo starts at once. A drill disturbs its
target on purpose, so one high anomaly on the target is the expected result and doesn't end the drill. These results
end it:

- a critical anomaly on the target;
- two different high anomalies on the target; or
- a high or critical anomaly on a resource that depends on the target.

**Unknown health.** The new value and the health are two separate facts. Without a metric after the change, Heimdall
reports the health as `unknown`. The run then ends as `unverified` and not as `succeeded`, also after a drill. It is
no reason for an undo.

### 7.3 Parameter validation and idempotency

- The parameters of a proposal must match the ActionType. The approval request shows the exact values, and the
  executor receives the same ones.
- The executor makes a dry run before a person is asked. It reads the current value and refuses a change that
  doesn't fit. The approval request shows the current and the new value.
- The same order holds for a change that a person asked for in the chat or from an incident. Var hands it to Thor at
  once, and the Console offers the approval only after the checks, so one approval is enough. A change that waits
  for a tested undo says so in the request.
- The approval counts only for this dry run. If the value changes before the start, or between the last check and the
  write, FDAI changes nothing and asks again with the new values. The answer to the earlier question doesn't count.
- The executor stores every refusal in its audit table, also when Core never receives the answer.
- Every call of a run uses one key. After a timeout, Thor asks for the state of the same run and doesn't start a
  second change.

### 7.4 Impact scope and batch semantics

One run changes one resource. Thor takes a lock for the resource, so two runs never change it at the same time.
Batches don't exist. Many findings become many runs, and each has its own approval, undo, and audit trail.

Before a real change, Thor counts the affected resources with the links of the ontology:

- `graph_derived` in the catalog follows the declared links up to `traversal_depth`. The target and the resources that
  depend on it must be at most `max_affected_resources`.
- The static bucket `resource` limits the change to its target. The bucket `resource_group`, which drills use, also
  allows dependent resources in the same resource group, at most 50. A change that may affect a whole subscription is
  refused.
- The run waits while the inventory is older than the limit of the ActionType, or than 15 minutes without one. It
  fails when the graph doesn't contain the target.

The executor compares the limit with the catalog and refuses a request without a count.

### 7.5 Rollback contracts and irreversibility

- `rollback_contract` says how to restore the old value. The value itself comes from the dry run.
- A real change starts only when an undo of the same kind worked in the last 90 days. The kind is the resource type,
  the setting, and the direction. Tags are one kind for all resource types. The evidence is an event of Heimdall: it saw
  the new value, and after the undo it saw the old one. The executor looks for the newest
  such event, so a later undo that Heimdall didn't see overrides an earlier success. A failed undo also removes the
  evidence in Core.
- Without this evidence, the run waits as `held` with the reason `undo_not_tested`, for at most 30 days. Loki proposes
  the same kind of change on a resource with the tag `fdai-drill: allowed`. Only this test may run without evidence.
  The approval request says so, and the approval accepts it. The executor reads the tag from Azure before it starts.
- If no resource has the tag, or no such resource needs this kind of change, the run can't start. An owner then adds the
  tag to a resource that may be disturbed.
- An app inside an AKS cluster is a target of its own: the id of the cluster, its namespace, and its Deployment. A person
  can ask to restart it or to change its replica count. Namespaces of Kubernetes and Azure stay out of reach. The
  executor enters only a cluster with Entra sign-in, and it needs the role of
  [`aks-app-rbac`](../../../infra/modules/aks-app-rbac). A restart writes the time of the request into the app, so the
  same request never restarts it twice. A replica change is refused while an autoscaler decides the count. Its undo test
  runs on the waiting app itself, when its cluster has the tag. Heimdall looks into the cluster with the reader identity
  of Core.
- Vidar marks a run without an undo as `unavailable`, and `auto` becomes `hil`.
- An irreversible ActionType needs two approvers. A restart needs one.
- Before an undo, the executor compares the current value with the one that FDAI wrote. A newer value of somebody
  else stays.

### 7.6 Handoff as typed delivery

A handoff is an event (§6.4). It carries the cause and the resource, and Saga records it like any other event.

### 7.7 Conversational port MUST-NOT-Bypass rule

A conversation, a discussion, or a tool of the chat MUST NOT start a change, approve one, or activate a rule. A
person who wants an action asks for it in the console, for example from an incident. The request then takes the same
way through Var, Thor, Heimdall, Vidar, and Saga.

### 7.8 Fork override boundaries

A fork can make limits stricter and choose approvers. It can't change the roles in §7.1, remove an undo, or lower
the evidence that a real change needs. [Fork customization](README.md#fork-customization) has the details.

### 7.9 Rate limits per agent

No agent has a limit of events per minute. These limits protect people and the system instead:

- 20 open questions at a time, up to 30 for high severity, and up to 40 for critical severity, a planned change, or a
  problem that happens now; and 50 judged findings on each tick;
- one run for each resource at a time;
- one drill a week, one real undo a month, one test a week for each kind of undo that a change waits for, and one
  discussion for each kind of signal a week; and
- one message with a counter for repeats.

## 8. LLM policy per agent

No agent calls a model while it handles an event. Models work beside the event path, and the agents use only the
result.

| Use of a model | Who owns the result | What limits it |
|----------------|---------------------|----------------|
| Console chat | Bragi | Read-only tools |
| Discussion between agents ([conversational-deliberation.md](conversational-deliberation.md)) | Odin moderates | Read-only tools, a limited number of turns, and a token budget |
| Action for a signal without a rule | Forseti | Two different models must choose the same known action. The result is a shadow run that a person decides |

FDAI works without a model. Then a signal without a rule and without similar cases goes straight to a person.

## 9. Security and privilege-escalation monitoring

The [supporting appendices](README.md#security-and-privilege-escalation-monitoring) describe how security events
reach people.

### 9.1 Detection

See [Detection](README.md#detection).

### 9.2 Correlation and severity

See [Correlation and severity](README.md#correlation-and-severity).

### 9.3 Notification delivery

See [Notification delivery](README.md#notification-delivery).

### 9.4 Alert deduplication and rate limits

See [Alert deduplication and rate limits](README.md#alert-deduplication-and-rate-limits).

### 9.5 Legitimate escalation

See [Legitimate escalation](README.md#legitimate-escalation).

## 10. Fork customization

See [Fork customization](README.md#fork-customization) for what a fork can change and what stays locked.

## 11. Anti-patterns

See [Anti-patterns](README.md#anti-patterns) for shortcuts that FDAI doesn't accept.

## Next steps

| To learn about | Read |
|----------------|------|
| What works end to end | [agent-workflows.md](agent-workflows.md) |
| What is built and what is open | [agent-pantheon-implementation.md](agent-pantheon-implementation.md) |
| The ActionType schema and the actions | [action-ontology.md](../decisioning/action-ontology.md) |
| Risk and executor paths | [execution-model.md](../decisioning/execution-model.md) |
| The console | [operator-console.md](../interfaces/operator-console.md) |
| Roles of people | [user-rbac-and-identity.md](../interfaces/user-rbac-and-identity.md) |
| Alert channels | [channels-and-notifications.md](../interfaces/channels-and-notifications.md) |
| How rules reach Forseti | [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md), [rule-governance.md](../rules-and-detection/rule-governance.md) |
| Limits of a fork | [downstream-fork-guide.md](../fork-and-sequencing/downstream-fork-guide.md) |
| Earlier delivery records | [Implementation ledger](../../roadmap-implementation/agents/agent-pantheon.md) |
