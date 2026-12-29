---
title: Agent Pantheon Implementation Plan
---

# Agent Pantheon Implementation Plan

This document says what is built for the 15 agents, what proves it, and what is still open. The duties of the
agents are in [Agent Pantheon](agent-pantheon.md), and the flows between them are in
[Agent Workflows](agent-workflows.md).

> **Scope:** the plan is customer-agnostic, and Azure is the only target. A fork sets limits and channels. It
> never renames an agent, changes a role, or skips shadow.

## Implementation status

### Implementation scope

The agents run in Rust inside the Core service. The tests named here run against a real PostgreSQL, with an
imitation of the executor and of Azure.

| Area | State | Evidence |
|------|-------|----------|
| Registry, topics, and pure decisions | implemented | [`fdai-agents`](../../../crates/core/fdai-agents/src/spec.rs) and its tests |
| Durable event log, retry, order, and two replicas | implemented | [`agent_runtime/store.rs`](../../../services_rs/core-control-plane/src/agent_runtime/store.rs); [`tests.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests.rs) |
| Finding, verdict, approval, change, observed effect, undo, and case | implemented | [`agents/`](../../../services_rs/core-control-plane/src/agent_runtime/agents/mod.rs); the same tests |
| Safeguards of a real change: stop condition, impact, tested undo, approval of the dry run, and health | implemented | [`safeguard.rs`](../../../crates/core/fdai-agents/src/safeguard.rs), [`safeguards.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/safeguards.rs), and the [executor](../../../services_rs/isolated-executor/src/executor_gateway.rs); [`tests/safeguards.rs`](../../../services_rs/core-control-plane/src/agent_runtime/tests/safeguards.rs) and the tests of the executor. None of it ran in Azure |
| Signals without a rule: similar cases and a discussion | implemented | [`similar.rs`](../../../crates/core/fdai-agents/src/similar.rs); [`part6_unsolved_signals.rs`](../../../services_rs/core-control-plane/src/pantheon_deliberation/part6_unsolved_signals.rs) |
| Learning from cases, activated and withdrawn by a person | implemented | [`learning.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/learning.rs); the same tests |
| Weekly review, monthly budgets, drills, and undo rehearsals | implemented | [`review.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/review.rs), [`cost.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/cost.rs), [`domain.rs`](../../../services_rs/core-control-plane/src/agent_runtime/agents/domain.rs) |
| Daily cost from Azure | partial | [`cost_collection.rs`](../../../services_rs/core-control-plane/src/cost_collection.rs). The query was checked against Azure. The collector hasn't run in a deployed Core |
| Console controls: emergency stop, real changes, budgets, learned rules, drafts, and Python tasks | implemented | [`controls.rs`](../../../console_rs/src/domains/agents/controls.rs) and the browser checks |
| Real change in Azure | partial | The [isolated executor](../../../services_rs/isolated-executor/src/executor_gateway.rs) performs 16 ActionTypes. [Agent Workflows](agent-workflows.md#implementation-status) lists which ones ran in Azure |
| Deployed installation | partial | Temporary installations on Container Apps and on AKS ran the agents on 2026-12-25 and 2026-12-26. The parts of 2026-12-26 haven't been deployed |
| Promotion with evidence from operation | not-started | No environment has collected the shadow days and samples |

### Implementation history

| Date | State | Change |
|------|-------|--------|
| 2026-12-26 | implemented | Replaced declared safeguards with checked ones: stop conditions from the catalog, also during a drill, affected resources from the ontology, an undo that was seen to work, an approval that is bound to the dry run, stored refusals of the executor, and a digest of the real safeguards. A change without metrics ends as `unverified` |
| 2026-12-26 | implemented | Added similar cases, discussions for unsolved signals, the weekly review, budgets, daily cost, raw metrics, the withdrawal of learned rules, and the undo rehearsal for a change of size |
| 2026-12-26 | implemented | Built executors for eight more rules, and ran a requested drill to its end on AKS |
| 2026-12-25 | implemented | Built the executors, the undo, the console controls, and flow 12, and ran changes in Azure |
| 2026-12-25 | implemented | Replaced the Python runtime with 15 Rust agents on a PostgreSQL event log |

The [implementation ledger](../../roadmap-implementation/agents/agent-pantheon.md) keeps older records. They
describe the removed Python runtime and prove nothing about the Rust agents.

### Remaining work

- [ ] Deploy the parts of 2026-12-26 and check them: raw metrics, daily cost, budgets, the weekly review, and
  discussions of unsolved signals.
- [ ] Run the executors that have only been tested without Azure once in Azure, and restore each change.
- [ ] Run a real change in Azure with the checked safeguards, from the test of the undo to the evidence.
- [ ] Measure the declared stop conditions that nothing evaluates yet, such as `error_rate_above` and
  `latency_p99_above_ms`.
- [ ] Run a discussion of an unsolved signal with real models. The tests put the conclusion into the database.
- [ ] Settle the limits of the isolated executor:
  - Azure doesn't document `If-Match` for network security groups, so two writers at the same moment aren't
    excluded.
  - The undo of SQL database encryption can take longer than the executor waits.
  - Public access of a key vault and a SQL server needs more roles than the default.
- [ ] Give each service its own database account. An installation uses one administrator account for all of them, so
  the executor needs the seal of Core on an approval, and the decision of a person isn't protected before Core reads it.
- [ ] Collect shadow days, samples, and accuracy in an operating environment, and then promote one ActionType.
- [ ] Measure a baseline for each agent, and then set targets.

These parts are out of scope on purpose: signals from GitHub pull requests, GitHub issues for handoffs, rules
that Mimir downloads by itself, weights for Odin, and preferences of a person. The reasons are in
[Agent Workflows](agent-workflows.md) and in sections 3.1, 6.4, and 6.5 of [Agent Pantheon](agent-pantheon.md).
Mimir reads the catalog of the release, because a new source of rules needs a review.

## Design at a glance

| Part | Where | What it does |
|------|-------|--------------|
| Registry and pure decisions | `crates/core/fdai-agents` | Agents, topics, judgment, arbitration, learning, and change plans, without I/O |
| Event log and handlers | `services_rs/core-control-plane/src/agent_runtime` | Stores and delivers events, and runs the 15 agents |
| Discussions | `services_rs/core-control-plane/src/pantheon_deliberation` | Lets agents discuss a topic with models, read-only |
| Isolated executor | `services_rs/isolated-executor` | The only service that changes Azure |
| Console | `console_rs/src/domains/agents` | Roster, activity, approvals, and controls |

## 11. Wave 7 - Cross-agent workflows in shadow

All 13 flows are connected and start in shadow. [Agent Workflows](agent-workflows.md) describes them, and
[Agent Workflow Shadow Rollout](agent-workflow-rollout.md) says what each one needs before a real change.

## Runtime composition contract

Core starts the agents with its other services when a database is configured. Every replica of Core runs the same
workers, and the database decides which one gets an event.

### Durable authority and replay

- **One transaction.** The state of an agent, the events that it publishes, and the end of the delivery commit
  together. After a crash, none of them happened, and another worker starts again.
- **No second effect.** Every event has an idempotency key, and a repeated key is ignored. Calls to the executor
  use one key for each run, so a repeated call continues the same change.
- **Order for each resource.** One agent handles the events of one resource one after another.
- **Failure.** A delivery is tried 14 times over about half an hour and then set aside. An operator can send it
  again from the console. For Thor, Vidar, and Saga, later events of the same resource wait until then.
- **Approvals.** A decision belongs to one request, one mode, and one set of values. An approval from shadow
  never permits a real change.

#### Bounded shared state

- Agents keep their memory in `agent_state`, under their own name. No agent writes the memory of another one.
- Muninn removes events after 30 days, and readings after 2 days. Receipts of the audit log and changes of the
  inventory leave after 7 days, because the audit log and the ontology keep the originals. An event leaves
  only when every subscriber is done with it. The audit chain stays.
- A closed case is kept for 400 days. Muninn deletes it 30 days later, unless it has a legal hold.
- Settings that people change, such as the emergency stop, the mode of an ActionType, budgets, and the runtime
  policy, are in `state_kv`. Agents only read them.

### Learned and predicted output boundary

A forecast, a learned pattern, a similar case, and the answer of a model are advice. They can start a proposal, but
they never carry more authority than a rule:

| Source | What it can lead to |
|--------|---------------------|
| Forecast of Heimdall or Freyr | A proposal that Forseti judges like any other |
| Learned `allow_auto` | No question in shadow. A real change still needs a person |
| Learned `require_approval` or `stop_proposing` | A stricter verdict |
| Similar solved cases (T1) | A question to a person at most |
| Conclusion of a discussion (T2) | A shadow run that a person decides |

- **Real changes.** The mode of the ActionType, the approval of a person, the emergency stop, the health of the
  agents, and a dry run decide. No learned value replaces one of them.
- **Settlement.** Every forecast of Heimdall is settled as correct or wrong, and Norns learns from it. Nobody settles
  the capacity forecasts of Freyr yet. In the same way, every verdict is compared with what people and
  measurements said later.
- **Activation.** Only a person activates a learned rule, and an owner can withdraw it.

## Governance and rollback

- A new behavior of an agent starts in shadow and needs a test in `agent_runtime/tests.rs`.
- [agent-pantheon.instructions.md](../../../.github/instructions/agent-pantheon.instructions.md) holds the rules for a
  change of the agents. Tests compare its table and [Agent Pantheon](agent-pantheon.md) with the code.
- An owner stops all changes with the emergency stop, or returns one ActionType to shadow. A run that waits for its
  approval then can't change anything.

## Related docs

| To learn about | Read |
|----------------|------|
| Duties, topics, and limits of the agents | [Agent Pantheon](agent-pantheon.md) |
| The flows and their tests | [Agent Workflows](agent-workflows.md) |
| Gates before a real change | [Agent Workflow Shadow Rollout](agent-workflow-rollout.md) |
| Discussions between agents | [Conversational Deliberation](conversational-deliberation.md) |
| How an outcome becomes evidence | [Operational Learning Ontology](../rules-and-detection/operational-learning-ontology.md) |
| Older records | [Implementation ledger](../../roadmap-implementation/agents/agent-pantheon.md) |
