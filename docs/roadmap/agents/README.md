---
title: Agent Pantheon Supporting Appendices
---

# Agent Pantheon Supporting Appendices

This page holds details that would make the main agent documents too long: how security events reach people, what a
fork can change, and which shortcuts FDAI doesn't accept. Start with [Agent Pantheon](agent-pantheon.md) if you are
new to the agents.

## Implementation status

Each document keeps its own status. This table only shows where to look.

| Area | State | Status and evidence |
|------|-------|---------------------|
| The 15 agents and their event log | implemented | [Agent Pantheon implementation](agent-pantheon-implementation.md#implementation-status) |
| Security events and messages to people | implemented | `repeated_security_events` and its tests in [`agent_runtime/tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs) |
| Flows between the agents | implemented | [Agent Workflows](agent-workflows.md#implementation-status) |
| Real changes with evidence from operation | not-started | [Agent Workflow Shadow Rollout](agent-workflow-rollout.md#implementation-status) |
| Discussions between agents | partial | [Conversational Deliberation](conversational-deliberation.md#implementation-status) |
| Bounded task workers | not-started | [Bounded Task Workers](bounded-task-workers.md). A design only. No running service starts one |

## Security and privilege-escalation monitoring

The agents treat a refused access and a security finding as signals. They need no extra agent for that.

### Detection

1. Huginn marks a signal as a security signal when its kind, resource type, or source names a threat, an attack,
   security, Defender, or a refused access. Azure reports a refused access as an event.
2. Forseti publishes a `SecurityEvent` with the severity `high`, and judges the signal.
3. Saga records both.

A request that the FDAI console refuses because of a missing role doesn't become a security event of the agents.

### Correlation and severity

| Severity | When |
|----------|------|
| high | Every single security event |
| critical | Heimdall counts three events within one hour for the same person, or for the same resource when the person isn't known. It publishes the anomaly `repeated_security_events` |

Counters decide this. No model gives a score.

### Notification delivery

Bragi sends a message when Forseti finds no rule for a signal with the severity `high` or `critical`. The message uses
the same alert channels as every other alert, and it is information only. It starts no change.

### Alert deduplication and rate limits

- People get one message per hour for the same problem on the same resource.
- When the person who caused the events is known, they get one message per hour for that person and severity.
- Every further event raises a counter on that alert. The audit chain still has every event.

The agents have no other limit and send no daily summary.

### Legitimate escalation

The agents never give rights to a person or to a service. A person who needs more rights asks the administrator of
the tenant, and FDAI reads the new role at the next sign-in.

## Fork customization

A fork changes settings and data. It doesn't add, rename, or subclass an agent.

| What a fork may do | How |
|--------------------|-----|
| Choose the models | Model settings in the console or in the environment |
| Set limits | Runtime settings, budgets, and thresholds that an owner sets in the console |
| Add rules | Entries under `rule-catalog/catalog/` that match the schema |
| Choose where alerts go | Alert channels in the console |
| Keep an ActionType in shadow | Nothing to do. Every ActionType starts there |

The folders `rule-catalog/action-types-custom/` and `rule-catalog/action-types-overrides/` are reserved for a fork,
but no Rust service reads them yet. A new ActionType also needs a method in the isolated executor.

A fork may not:

- add, rename, or remove an agent;
- change who judges, approves, executes, records, or undoes; or
- publish a topic of another agent.

If a feature needs a new agent, open an upstream pull request that changes the design first.

## Anti-patterns

- **An agent calls another agent.** Agents work together through stored events only. A direct call can't be audited
  or repeated.
- **The chat changes something.** Chat may create a proposal, and Forseti judges it like any other.
- **The judge reports to the executor.** Forseti reports to Odin, so a verdict stays independent of Thor.
- **A model in the event path.** Huginn, Heimdall, Njord, Freyr, and Loki never wait for a model.
- **An alert without a key.** Every alert needs a key, so that a repeated problem doesn't page people again.
- **A change without an undo.** Every ActionType names its undo. A change that nobody can undo needs two people, except a restart, which needs one.

## LLM invocation surface across waves

The agents work without a model. Models help in these places only:

| Where | What the model does | What it can't do |
|-------|---------------------|------------------|
| Console chat | Understands the question and writes the answer | Approve or execute |
| Discussions between agents | Writes positions and a summary | Change a verdict |
| Signal without a rule or a similar case | Two different models choose an action | Lead to more than a shadow run |

### T2 quality gate

The answer of a model never leads straight to a change:

1. Two different models have to choose the same known action.
2. Forseti judges the proposal with the same limits as any other, and only in shadow.
3. A person decides about the shadow run.

If one step fails, the signal stays with people.

## How the agents were first built

This picture is a record of the first build, which was in Python. It is not a plan. The agents run in
Rust today, and [Agent Pantheon implementation](agent-pantheon-implementation.md) says what is built.

![Timeline shape, not commitments. The main stages are W0: Docs foundation, workflows + pantheon detail + ontology YAML, W1: Python scaffolding, agents package + registry + tests, W2: Governance, Saga + Mimir + Muninn + Norns, W3: Pipeline, Huginn + Heimdall + Forseti + Var + Vidar + Thor, W4: Interface, Bragi + Odin, W5: Specialists, Njord + Freyr + Loki, W6: Handoff + Security, Issue dedup + admin alerts, W7: Workflows, 13 workflows in shadow, W8: KPI + Promotion, evidence states + 15 drills + gated lifecycle.](../../diagrams/generated/fdai-agent-waves-01.en.svg)

## Not in scope

- **More agents.** The design fixes 15 agents. A new one needs a change of the design first.
- **Other clouds.** Azure is the only target.
- **Training of models.** [LLM strategy](../architecture/llm-strategy.md) covers this topic.

## Related docs

| To learn about | Read |
|----------------|------|
| Duties, topics, and limits of the agents | [Agent Pantheon](agent-pantheon.md) |
| What is built and what is open | [Agent Pantheon implementation](agent-pantheon-implementation.md) |
| The flows between the agents | [Agent Workflows](agent-workflows.md) |
| Seams for a fork | [Downstream fork guide](../fork-and-sequencing/downstream-fork-guide.md) |
