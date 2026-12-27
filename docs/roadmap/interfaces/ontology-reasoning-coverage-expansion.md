---
title: Ontology Reasoning Coverage Expansion and Current-Path Convergence
---
# Ontology Reasoning Coverage Expansion and Current-Path Convergence

This document lists twelve kinds of question that a complete ontology question compiler should answer, and says what
the Rust chat does for each one today.

> **Current state (checked 2026-12-27):** **The compiler isn't built.** The twelve packages were designed, and partly
> written, for the Python version. That code is gone, including its shadow mode, receipts, and continuations. Chat now
> uses the [typed evidence plan](hierarchical-conversation-planning.md#typed-evidence-plan-in-the-released-console-chat).
> The original contracts and test results are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-reasoning-coverage-expansion.md).

## Design at a glance

One rule holds for every package: a restriction in the question that FDAI can't apply must be visible in the answer. It
must never disappear and make the answer wider.

## Current-path convergence

### E1 Typed constraint slots

- **Goal:** A restriction such as a region or an incident state gets its own field, and a value that FDAI doesn't know stops the answer.
- **Today:** The plan has fields for types, groups, states, metrics, and time. A value outside the lists is reported as unmatched. There is no field for a region.

### E2 Operand provenance through binding receipts

- **Goal:** Every name in a query comes from the question, an earlier turn, or a recorded lookup, so a model can't invent one.
- **Today:** Types, groups, metrics, and action types are checked against the lists. A resource name is searched in the inventory, and a name without a match is reported.

### E3 Relations on the current path

- **Goal:** A question about the relations of one resource becomes a query with a checked direction.
- **Today:** Fixed code walks the recorded links from a resource. It answers what depends on it, what it depends on, and how two resources are connected.

### E4 Standalone questions in long conversations

- **Goal:** A question that stands alone gets the same answer late in a long conversation as in a new one.
- **Today:** The planner receives the recent turns. No test compares a new conversation with a long one.

### E5 Turn budget reservation

- **Goal:** Every stage reserves its share of the budget before it starts.
- **Today:** A turn has one shared budget, checked before each call. Stages have no share of their own. See [Shared turn limits](hierarchical-conversation-planning.md#shared-turn-limits).

## Coverage expansion

### E6 Grouping by container kind

- **Goal:** A count per resource group follows the real containment, not a part of a name.
- **Today:** A lookup can count by resource group, type, or state. It uses the group that is stored with the resource.

### E7 Single-target health, state history, and lifecycle domains

- **Goal:** Health and state history of one resource, and the life cycle of incidents and other records.
- **Today:** Chat reads health, recorded changes, and incidents. It has no statement about how complete the history is.

### E8 Causal change points and evidence grades

- **Goal:** An answer to "why" lists the moment of change, every operation around it, and a grade of evidence.
- **Today:** The claim check refuses a cause that is stated as certain without a recorded cause. No answer has a grade of evidence.

### E9 Remaining operators and relation senses

- **Goal:** Ranking, comparison of two periods, versions, and more kinds of relation, each with its own checked query.
- **Today:** There is no typed operation for any of them. The model compares the numbers that were read, and the claim check looks at the result.

### E10 Collection state and health lists

- **Goal:** The state of every member of a list, with a reason for each member whose state is unknown.
- **Today:** A resource list shows the stored state. It gives no reason for a missing state.

### E11 Metric filters and ranking over a collection

- **Goal:** A filter or an order by a metric over a whole list, for example the machines above 90% CPU.
- **Today:** **Not built** as an exact operation. A metric lookup reads named resources, types, or groups.

### E12 Relations anchored on a collection

- **Goal:** Relations that start from a list instead of one resource.
- **Today:** A lookup can connect one named resource with every resource of a type. Other forms aren't built.

## Safety and authority

No package may change anything in Azure, give a role, or approve an action. A question that asks for a change becomes a
form that a person sends.

## Decisions requiring approval

- Build the compiler in Rust, or extend the present plan one field at a time. Nobody has decided this.
- If the plan grows, the first candidates are a region field (E1), a typed comparison of two periods (E9), and a metric
  filter over a list (E11).

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/ontology-reasoning-coverage-expansion.md) |
| The compiler, its checks, and the delivery rounds | [Ontology Reasoning Compiler](ontology-reasoning-compiler.md) |
| Handles and continuations | [Result Handles and Continuations](ontology-reasoning-result-handles.md) |
| Production shadow, verified answers, and promotion | [Promotion Program](ontology-reasoning-promotion-program.md) |
| Coverage lanes and closure tests | [Ontology Reasoning Coverage](ontology-reasoning-coverage.md) |
