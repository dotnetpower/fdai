---
title: Outcome Assurance
---
# Outcome Assurance

Outcome Assurance is one read-only view that answers three questions about FDAI itself: is it ready, did its work
help the goals of a service, and did it stay inside the rules.

> **Current state (checked 2026-12-27):** The view isn't built in the Rust version, and nothing asks
> for it. Some of the facts that
> it needs exist, as the next section shows. The Python reducer and its ledger are in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/outcome-assurance.md).
>
> **Scope:** Cloud operations only. No people management, training, CRM, or company portfolio.

## Design at a glance

1. **Operational readiness:** Can FDAI observe, decide, undo, record, and measure for this service?
2. **Objective alignment:** Which goal did an action protect, and did the measured result move that goal?
3. **Control assurance:** Did the action stay inside policy, approval, undo, and promotion?

![Design at a glance. The main stages are BusinessService and Workload, Operational Objective, DecisionCase and ExpectedEffect, ActionRun, ObservedOutcome, Measured outcome, Readiness evidence, Outcome Assurance projection, Guard and promotion evidence, Read-only console.](../../diagrams/generated/fdai-roadmap-architecture-outcome-assurance-01.en.svg)

The picture shows the design.

## What exists today

| Fact | Rust code |
|------|-----------|
| Service objectives and their use of the error budget | `services_rs/core-control-plane/src/agent_runtime/agents/objectives.rs` |
| Response times compared with the slowest accepted one | `services_rs/core-control-plane/src/agent_runtime/agents/response_times.rs` |
| Time that an incident lasts, compared with the accepted recovery time | `services_rs/core-control-plane/src/agent_runtime/agents/recovery_times.rs` |
| Age of the newest backup compared with the accepted age | `services_rs/core-control-plane/src/agent_runtime/agents/recovery_points.rs` |
| Whether the agents see enough of a resource, and whether each agent works as usual | `services_rs/core-control-plane/src/agent_runtime/agents/readiness.rs` |
| What an action type has shown so far | `crates/core/fdai-agents/src/promotion.rs` |
| Independent check of the effect of an action | `services_rs/core-control-plane/src/agent_runtime/agents/heimdall.rs` |
| Weekly review of the work of the agents | `services_rs/core-control-plane/src/agent_runtime/agents/review.rs` |

No code joins these facts for one service and one period.

## Projection contract

The view is worked out for one scope, one period, and one of the areas Resilience, Change Safety, and Cost
Governance. It holds references and numbers. It never becomes the source of a fact.

### Evidence states

| Question | States | Rule |
|----------|--------|------|
| Readiness | `unknown`, `blocked`, `observed`, `ready` | `ready` needs fresh evidence for every required check |
| Link to a goal | `unattributed`, `partial`, `attributed` | Counted over all finished events |
| Result | `not_connected`, `insufficient_sample`, `measured`, `regressed` | Measurement first |
| Control | `unknown`, `blocked`, `attention`, `healthy` | One action against the policy is `blocked` |

The four states are shown separately. One average would hide a blocker. Old evidence becomes `unknown`.

### Objective attribution

An event counts for a goal only when the whole chain is recorded:

```text
event -> decision -> goal -> action -> run -> observed result -> measurement
```

An event with a missing link stays in the total as "not linked". The name of an action type never decides the goal.

## Operator API and console

The planned route is `GET /kpi/outcome-assurance`, with a scope, an area, and a period. It only reads. The Console
already has the pages: Overview, Operating outcomes, and Control assurance. Each number should link to the record that
it comes from. A missing number says which source is missing.

## Measurement and decision rules

- Both periods use the same set of cases.
- Each number has a unit, the number of cases, its range, and its time.
- A good result never makes up for a broken rule.
- Actions against the policy stay at zero.
- Example data never counts as measured.
- The view ranks nothing and changes no decision.

A claim that a workflow brought a benefit follows
[Ontology Value Realization](ontology-value-realization.md), which isn't built either.

## Delivery sequence

| Step | Content |
|------|---------|
| OA0 | The contract above |
| OA1 | Join the existing facts for one service |
| OA2 | The read route and the links in the Console |
| OA3 | One trial for Change Safety: lead time and human work before and after |
| OA4 | Resilience and Cost Governance, each after its own evidence exists |

All steps are open in the Rust version. The trial is complete when at least 95% of the events are linked to a goal,
both periods share the same cases, and the rate of failed and undone changes isn't higher than before.

## Non-goals

- Skills, training, or productivity of employees.
- Customer satisfaction, revenue, or product use.
- New agents or a second way to decide.
- One score for everything.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/outcome-assurance.md) |
| KPI authority and baseline rules | [goals-and-metrics.md](goals-and-metrics.md) |
| Existing objective and outcome model | [operating-ontology.md](operating-ontology.md) |
| Action safety and promotion contract | [action-ontology.md](../decisioning/action-ontology.md) |
| Dev-to-ops readiness evidence | [operational-readiness.md](../operations/operational-readiness.md) |
| Read-only console boundaries | [operator-console.md](../interfaces/operator-console.md) |
