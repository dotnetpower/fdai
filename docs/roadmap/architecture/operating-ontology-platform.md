---
title: FDAI Ontology Safety Infrastructure
---
# FDAI Ontology Safety Infrastructure

This document covers the technical layer below the [FDAI Operating Ontology](operating-ontology.md): how types are
declared, checked, and stored, and which rules keep a stored fact from becoming a permission.

> **Current state (checked 2026-12-27):** the Rust version checks the declarations, gives them a digest, and stores
> them with the resources in PostgreSQL. Most of the layer above them was Python and isn't built: secured object
> sets, typed functions that can be called, mutation plans, generated SDKs, trajectories, and the workbench. That
> design is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/operating-ontology-platform.md).

## Declaration workbench product boundary

**Not built** as an own page. The Console shows the types and their links as a graph (`/ontology/graph`) and the real
resources (`/ontology/instances`). Changes to a type are pull requests; the Console can't edit them.

## Operational competency gates

The seven questions below were tests for the workbench. The list of tests and its checker are
gone.

| Question | Answered today by |
|----------|-------------------|
| What is this type, and how is it connected? | The type graph in the Console |
| Which types depend on it? | Not answered |
| Which resources can a change reach? | The blast radius view and Thor's check before a change |
| Is the evidence current and complete? | The time of the observation and the state of the observer |
| Which actions fit this type? | The action type catalog |
| What changed between two releases? | Git |

## Catalog-owned instance projection

At start, Core writes the declarations to PostgreSQL when their digest changed (`ontology_catalog_sync.rs`,
`catalog_sync.rs`). It also writes resource types and classes as nodes, so a rule can be followed to the resources it
applies to (`catalog_types.rs`). The files in Git stay the source. A failed write is repaired by running it again.

## Pod telemetry path runtime

**Not built.** Kubernetes objects and links such as `kubernetes_selects` are stored, but no code follows the path
from a service to a measurement and judges each step.

## Design at a glance

Three things stay apart: what a type means, what was observed, and what may be done. A stored link or a prediction can
make a decision stricter. It never approves or starts a change.

## Exact type identity

All declarations together form a release with a SHA-256 digest (`build_ontology_release` in
`crates/core/fdai-domain-core/src/ontology_catalog.rs`). Stored links name the version of their type. A check whether
an old record still fits a newer release isn't built.

## Proof-carrying semantic interpretation

**Not built.** A question in chat isn't turned into a verified plan. See
[Ontology Query Coverage Implementation Plan](../interfaces/ontology-query-coverage-implementation-plan.md).

## Semantic interfaces and object sets

Interfaces such as `Operable` or `Recoverable` are declared in `rule-catalog/vocabulary/interface-types/` and checked
when the catalog loads. No code selects resources by an interface. The Console and Core read resources with SQL.

## Semantic actions and mutation plans

An action type is described in [ActionType Contract](llm-strategy.md#actiontype-contract). A separate plan with an own
digest isn't built. Before a change, the isolated executor checks the approved request and the present state of the
resource itself.

## Typed ontology functions

`rule-catalog/vocabulary/function-types/` declares functions, and the catalog check validates them. Nothing calls
them by their declaration.

## Authority-aware writeback and projection

| Kind of record | Who writes it |
|----------------|---------------|
| Rules, action types, vocabulary | A reviewed pull request; Core copies them to PostgreSQL |
| Resources and links | Only the observer |
| Decisions, approvals, results | The agents, through the event log in PostgreSQL |
| Forecasts and causes | The worker for causes; they are hints |

A successful answer from Azure doesn't prove an effect. Heimdall observes the resource again, and only Heimdall can
write this observation (`effect_observation_gateway.rs`). Without it, a change counts as not confirmed.

## Dynamic state and graph effects

A small simulator compares possible actions on a copy of the values (`assurance_twin_core.rs`). Its results carry
`execution_authority = false`. Stored trajectories, invariants over a whole run, and learned effect models aren't
built. See [Assurance Twin](../operations/assurance-twin.md).

## Query, security, and SDK surfaces

The Console checks the role of the person before it shows a page. Rules for single properties and generated Python or
TypeScript SDKs aren't built.

## Operational state transitions

Changes of resources are kept in `inventory_observation_journal`, and the history of links in
`ontology_topology_bitemporal`. A function that answers "from which state to which state" for a time range isn't built.

## Delivery sequence

Before more is built, decide which of the missing parts has a user. The order of the former design was: exact
versions, object sets, plans, functions, writeback, SDKs, and trajectories.

## Verification matrix

| Concern | What must be shown |
|---------|--------------------|
| Authority | A stored fact or a prediction can't permit a change |
| Catalog | A wrong declaration stops the catalog from loading |
| Repeatability | The same files give the same digest |
| Effect | A change is confirmed only by a later observation |
| Missing data | A missing link or value never counts as "none" |

## Decision functions

The declared functions `decision.blast_radius`, `decision.change_risk`, and `decision.cost_of_delay` have **no code in
Rust**. The gates in two workflow files that name them don't run, because no workflow engine exists. Forseti uses the
risk table instead ([Risk Classification](../decisioning/risk-classification.md)).

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/operating-ontology-platform.md) |
| Declaration kinds and runtime State/Context boundaries | [Operating Ontology Metamodel](operating-ontology-metamodel.md) |
| Existing semantic and authority model | [FDAI Operating Ontology](operating-ontology.md) |
| Existing ActionType safety contract | [Action Ontology](../decisioning/action-ontology.md) |
| Runtime execution authority | [Execution Model](../decisioning/execution-model.md) |
| Repository and dependency boundaries | [Project Structure](project-structure.md) |
