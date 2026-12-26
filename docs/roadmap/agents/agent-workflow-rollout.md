---
title: Agent Workflow Shadow Rollout
---
# Agent Workflow Shadow Rollout

This document says how a flow between agents goes from shadow to real changes. All 13 flows start in shadow, and an
owner turns on one ActionType at a time.

## Implementation status

### Implementation scope

| Area | State | Evidence |
|------|-------|----------|
| All 13 flows in shadow | implemented | [Agent Workflows](agent-workflows.md#implementation-status) names the test of each flow |
| Promotion of an ActionType by an owner | implemented | [`promotion.rs`](../../../crates/core/fdai-agents/src/promotion.rs) and [`controls.rs`](../../../console_rs/src/domains/agents/controls.rs) |
| Measured shadow days, samples, and accuracy | not-started | No operating environment has collected them |
| Promotion with that evidence | not-started | Real changes ran only in test installations |

### Remaining work

- [ ] Collect shadow days, samples, and accuracy in an operating environment.
- [ ] Record a starting value for each measure before a promotion.
- [ ] Rebuild `config/workflow-promotion-verdicts.json`. It still points to tests of the removed Python runtime, so it
  proves nothing about the Rust agents.

## Workflow order

A flow doesn't need its own switch. The mode belongs to the ActionType, so every flow that uses an ActionType changes
with it. Start with a change that is easy to undo:

1. A tag, which is the smallest change with an undo.
2. Settings of one resource, such as the TLS version.
3. Changes of size, after an undo rehearsal.
4. Drills and failovers, which a person requests.

The retrospective what-if always stays in shadow, because it only calculates.

## Per-workflow exit gate

Core refuses the promotion until the first condition is true. After the promotion, a change still waits until the last
one is true. The owner checks the others before the promotion:

- **Evidence.** The shadow days, the number of samples, and the accuracy in the catalog are reached. The console shows
  the values.
- **Test.** Every flow that uses the ActionType has a test that runs through the event log.
- **No escape.** No shadow run would have broken a policy.
- **Undo.** The undo of the same kind of change has worked in this installation in the last 90 days, and a later
  inventory showed the old value ([Rollback contracts](agent-pantheon.md#75-rollback-contracts-and-irreversibility)).

A promotion doesn't remove the question to people. Every real change still needs an approval.

## Dependencies and anti-scope

- A new release doesn't promote anything by itself.
- Test results don't count as shadow days.
- An owner can return an ActionType to shadow at any time. A run that waits for its approval then ends.

## Ontology-gated catalog workflows

Two workflows of the catalog, `blast-radius-gated-service-restart` and `change-risk-gated-scale-in`, check the
topology before they ask for an approval. They aren't among the 13 flows of the agents, and they stay in shadow. See
[process automation](../decisioning/process-automation.md).

## Related docs

| To learn about | Read |
|----------------|------|
| The flows and the agents in them | [Agent Workflows](agent-workflows.md) |
| What is built and what is open | [Agent Pantheon implementation](agent-pantheon-implementation.md) |
| Measures and limits for a promotion | [Goals and metrics](../architecture/goals-and-metrics.md) |
