---
title: Ontology Query Coverage Implementation Plan
---
# Ontology Query Coverage Implementation Plan

This plan covers how a question in everyday words reaches the ontology, that is, the typed records of
resources, relations, and changes, without fixed keywords deciding the meaning.

> **Current state (checked 2026-12-27):** The Python program that this plan delivered was removed on
> 2026-12-08: the semantic problem frame, the query plan and its verifier, the query manifest, the semantic
> index, and the typed instance selection. The Rust chat solves the same problem in a smaller way: a model
> picks from fixed lists of sources, and code reads them with fixed statements. The full Python plan, with
> its reviews and measurements, is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-query-coverage-implementation-plan.md).
>
> **Authority boundary:** A model's reading of a question is a proposal. It only selects what to read and
> gives no right to change anything.

## Design at a glance

![Design at a glance. The main stages are Operator turn, SemanticProblemFrame candidate, Active ontology release, Principal-scoped query manifest, Deterministic verifier, Verified OntologyQueryPlan, Bounded task DAG, Authoritative evidence and receipts, Verified answer or explicit limitation.](../../diagrams/generated/fdai-roadmap-interfaces-ontology-query-coverage-implementation-plan-01.en.svg)

The picture shows the removed design. The Rust chat works like this:

1. The model gets the question, 17 sources with a short description, and the full lists of resource types,
   resource groups, and metrics.
2. It proposes at most four lookups. Each names a source, names or types, a period, and a grouping.
3. Code drops every value that isn't in the lists and says which filter it dropped
   (`crates/core/fdai-domain-core/src/conversation_grounding/evidence_plan.rs`).
4. Fixed read statements run in PostgreSQL (`console_rs/src/repos/chat/evidence_lookup/`).
5. The answer is checked against the records that were read.

## Verified baseline and gaps

| Area | Rust today | Gap |
|------|------------|-----|
| Meaning of a question | One plan by a model. Without a plan, fixed word rules choose the records. | The word rules are the thing this plan wanted to remove. |
| Catalog | Core loads the object, link, function, and action types, checks them, and stores a release with a digest (`services_rs/core-control-plane/src/ontology_catalog_sync.rs`). | A question isn't tied to a release. |
| Query list for each person | Not built. Every person with access to the chat gets the same sources. | A list by role and purpose. |
| Relations | Links from Azure and Kubernetes. The chat can show what a failure reaches and how two resources are connected. | Any other path through several kinds of link. |
| Combining results | Lists, counts, groups, and a cost or metric over time. | Set operations and several dependent steps. |
| History of relations | Core stores when a link was seen and when it ended. | The chat can't ask how things were connected at an earlier time. |
| Metrics | The model picks from the metrics that were recorded. | A reviewed meaning for each metric. |
| Search by meaning | Not built for resources. | - |
| Coverage check | Not built. | A test over all declared types. |

## Ownership and service boundaries

| Responsibility | Owner in Rust |
|----------------|---------------|
| Reading the question, and the records | Console |
| Proposing the lookups, and writing and checking the answer | Operator service |
| Loading the catalog, inventory, links, metrics, and changes | Core |
| Changing anything | Never part of a question |

## Target contracts

These contracts are a design. They have no Rust code.

### Semantic problem frame

A typed description of what is asked: the kind of question, the subject, the measure, the period, the form of the
answer, and what is still unclear. It has no query text and no claim about a real resource.

### Ontology query plan

A small graph of allowed steps: select objects, follow a reviewed link, combine sets, group, and compare periods.
Each step states its limits. A plan can't contain query text or a change.

### Composite read-only instance paths

An answer about a path between real resources needs evidence for each link of the path. A declared type of link
shows what is possible. It never proves that a real link exists.

## Work packages

| ID | Goal | State in Rust |
|----|------|---------------|
| OQ-00, OQ-01 | Baseline and shared contracts | Not built |
| OQ-02 | Query list from the exact release | Partly: the release is stored, but no question uses it |
| OQ-03 | Checked plans and an executor | Replaced by the fixed lookups |
| OQ-04, OQ-05 | Model proposal, several goals, and an evidence record | Partly: one plan with up to four lookups |
| OQ-06 | Search by meaning | Not built |
| OQ-07 | Azure topology | Built: peering, routes, private endpoints, containment, and dependencies |
| OQ-08 | History of relations | Partly: stored, not available to a question |
| OQ-09 | Metrics and causes | Partly: Core compares metric series in time; its result is a hint, not a cause |
| OQ-10 | Removal of keyword routing | Not done: word rules remain as the way out |
| OQ-11 | Coverage gate | Not built |
| OQ-12 | [Reasoning compiler](ontology-reasoning-compiler.md) | See its own document |

## Parallel lanes and merge points

The order of the packages matters only when somebody decides to continue: contracts first, then the query list and
plans, and the removal of keyword rules last.

## Competency scenarios

These two questions show what a complete solution has to do.

### Request volume increased since last week

Find the measure, compare two equal periods, find the services and what changed around them, and rank possible
causes. When "requests" could mean several measures, ask back.

### Storage writes stopped after a network change

Start from the storage account, find who writes to it, compare the network path before and after the change, and
check the other causes such as name resolution, firewall, and credentials. A missing link today never proves that no
path existed before.

## Migration, rollout, and rollback

- New behavior first runs beside the old one and doesn't change the answer.
- Turning it off leads to an honest "can't answer", not to guessing by keywords.
- Old ways are removed only after a measured comparison.

## Verification and measures

| Measure | Goal |
|---------|------|
| Claims without a record behind them | 0 |
| Changes carried out from a question | 0 |
| Wrong resource or old version of a record | 0 |
| Questions that end with an answer, a question back, or a clear refusal | 100% |
| Declared types that can be asked for, or say why not | 100% |
| Correct answers | Measured by language and topic |

No Rust gate measures these goals together. The claim check covers the first one for each single answer.

### Bounded retrieval diagnostics

**Not built in the Rust version.** The diagnostic for search by meaning was Python. What it recorded is described in
[Ontology retrieval diagnostics](../../runbooks/ontology-retrieval-diagnostics.md).

### Runtime typed instance selection

**Not built in the Rust version.** The idea was that two independent readings of a question must select the same
resources before the selection counts. It ran only in shadow and never changed an answer. The setting
`FDAI_ONTOLOGY_TYPED_SELECTION_SHADOW` has no reader in Rust. The recorded result, with its protocols and
limits, is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/ontology-query-coverage-implementation-plan.md#runtime-typed-instance-selection).

Rules to keep for a future version:

- A model's selection never counts as membership. The database confirms each resource with a new access check.
- An empty result isn't proof that nothing exists.
- A scope that is too large for the model is refused, never cut without a note.
- Moving from shadow to real answers needs measured evidence and the approval of a person.

## Decision functions and causal mechanisms

The catalog declares causal mechanisms (`rule-catalog/vocabulary/causal-mechanisms.yaml`) and function types.
A declaration doesn't make a function callable. No question calls them in Rust.

## Remaining work

- [ ] Decide whether to extend the fixed lookups or to rebuild a general query plan in Rust.
- [ ] Let a question ask how resources were connected at an earlier time.
- [ ] Measure how often the word rules still choose the records, then remove them.
- [ ] Limit the sources by role.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/ontology-query-coverage-implementation-plan.md) |
| Randomized Console evidence and the current release blocker | [Ontology Query Randomized Assurance](ontology-query-randomized-assurance.md) |
| Target question planning and coverage contract | [Hierarchical Conversation Planning](hierarchical-conversation-planning.md) |
| Exact releases, ObjectSets, and typed functions | [FDAI Ontology Safety Infrastructure](../architecture/operating-ontology-platform.md) |
| Operating objects, relationships, identity, and time | [FDAI Operating Ontology](../architecture/operating-ontology.md) |
| Rule-specific semantic generations | [Rule Semantic Retrieval](../rules-and-detection/rule-semantic-retrieval.md) |
| Causal hypothesis evidence and closure | [Causal Incident Graph](../rules-and-detection/causal-incident-graph.md) |
| Console and narrator authority | [FDAI Console Conversations](operator-console.md) |
| Question logical form and deterministic reasoning compilation | [Ontology Reasoning Compiler](ontology-reasoning-compiler.md) |
