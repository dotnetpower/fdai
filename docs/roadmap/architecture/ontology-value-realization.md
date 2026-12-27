---
title: Ontology Value Realization
---
# Ontology Value Realization

This document describes how FDAI could show that its knowledge about resources, relations, and causes brings a measured
benefit, and what is missing for that.

> **Current state (checked 2026-12-27):** The phases VR0 to VR4 were delivered in Python and removed with it. The Rust
> version has no value claim, no workflow engine, no gate that reads an ontology function, and no decision queue. The
> module names and the earlier delivery are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/ontology-value-realization.md).
>
> **Authority boundary:** A result of the ontology can hold an action back. It never allows one.

## Design at a glance

FDAI already knows the resources, their relations, and their history, and it checks the effect of its actions. The
step from there to "this saved so many minutes" or "this saved so much money" needs a comparison between two periods
that somebody else than the acting program measured. This document keeps the rules for that comparison.

## Assessment

| Area | In the Rust version | Missing |
|------|---------------------|---------|
| Ontology | Core loads and checks the types of the catalog and stores a release. Resources and links carry their time. | - |
| Decision functions | Three are declared: `decision.blast_radius`, `decision.change_risk`, and `decision.cost_of_delay`. | No code computes them. |
| Reach of a change | Core reads from the links which resources a change can reach (`crates/adapters/fdai-adapter-postgres/src/impact_graph_pg.rs`). | - |
| Causes | Core compares series of measurements and stores possible causes (`services_rs/core-control-plane/src/temporal_causal_worker.rs`). | The declared causal mechanisms aren't used. |
| Workflows | 17 files in the catalog. Two name an `ontology-function:` gate. | Nothing runs a workflow. |
| Actions | Forseti judges, and Thor carries out the action types that have code in `crates/core/fdai-agents/src/change.rs`. | The other action types stay proposals. |
| Effect | An independent read checks the effect of each action. | - |
| Value | Azure Cost Management costs and the cost of a change are stored. | No comparison between two periods. |

FDAI should claim no business value until such a comparison exists.

## Decisions

1. **Units, not revenue.** A claim is a time, an amount of money in one currency, or a count.
2. **Same conditions.** Both periods use the same set of cases. The second period is measured after it has ended.
3. **Careful number.** Report the cautious end of the 95% range, not the middle.
4. **Independent evidence.** What the executor says about itself never counts. One action against the policy cancels
   the claim.
5. **Test data proves nothing about value.** It can only prove that the code works.
6. **One process at a time.** Change nothing by default until the evidence exists.

## Phases

All phases are open in the Rust version.

| Phase | Goal |
|-------|------|
| VR0 | Record a value claim and settle it from two measured periods |
| VR1 | Compute the declared decision functions and let them hold an action back |
| VR2 | Measure how often the found cause was right, on cases that weren't used for tuning |
| VR3 | Settle one claim each for resilience, change safety, and cost |
| VR4 | Show an operator the open decisions in order of what waiting costs |

## Use-case onboarding playbook

This is the intended order once VR0 exists:

1. **Connect the data:** inventory, services, changes, and recovery plans.
2. **State the claim:** what should improve, in which unit, over which period, and with how many cases at least.
3. **Measure the period before.**
4. **Run without changing anything** and review what FDAI would have done.
5. **Turn on one process**, measure the period after, and settle the claim.

## Success measures

| Measure | Rust today | Goal |
|---------|------------|------|
| Workflows that use a decision function | 0 | 2 or more |
| Computed decision functions | 0 | 3 |
| Correct causes on held-back cases | Not measured | Reported with its range |
| Settled value claims | 0 | One for each area |
| Actions against the policy | Not measured here | 0 |

## Non-goals

- Revenue, customer, or product analytics.
- One score for value or maturity.
- A right to act from an ontology result or a value claim.
- Customer data or prices of a customer in this repository.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/ontology-value-realization.md) |
| Outcome projection and non-goals | [outcome-assurance.md](outcome-assurance.md) |
| Ontology layers and authority | [operating-ontology.md](operating-ontology.md) |
| Workflow delivery waves | [customer-workflow-automation-plan.md](../decisioning/customer-workflow-automation-plan.md) |
| Workflow and control loop | [workflow-control-loop-integration.md](../decisioning/workflow-control-loop-integration.md) |
| Business scenario | [aks-commerce-business-scenario.md](../operations/aks-commerce-business-scenario.md) |
