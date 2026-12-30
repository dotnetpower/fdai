---
title: Continuous Operational Instance Graph
---
# Continuous Operational Instance Graph

This document covers how FDAI keeps its picture of the cloud current: which resources exist, how they are connected,
and how old that knowledge is.

> **Current state (checked 2026-12-27):** the Rust version keeps one current graph in PostgreSQL and updates it in
> place. It has no generations that are prepared, sealed, and swapped, no archive, and no second live read for a
> question. That larger design belonged to the Python version and is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/continuous-operational-instance-graph.md).

## Design at a glance

The observer in Core reads Azure without a pause between long scans: a quick list of resources, a deeper read with
the relations, and the changes in between. It is the only writer of the inventory. The Console and the agents read
the stored graph and never ask Azure for it.

## Non-negotiable invariants

- **Observed facts only:** a question, a model answer, or the success of a change never creates a resource. Only an
  observation does.
- **One writer:** the observer writes the inventory. One cycle runs at a time, also when Core has several copies.
- **Nothing missing by mistake:** an incomplete read never deletes a resource. See
  [Failure and freshness policy](azure-inventory-network-paths.md#failure-and-freshness-policy).
- **Reading isn't changing:** the observer only reads. Changes go through approval and the isolated executor.
- **Time is visible:** a stored resource keeps the time of its observation. Thor waits when the graph is too old.

## Continuous collection contract

### Source strategy

| Source | What it gives |
|--------|---------------|
| Azure Resource Manager lists | A quick look every 30 seconds by default, without most relations |
| Azure Resource Graph | Subscriptions, resource groups, resources, role assignments, and the settings that relations come from |
| Resource changes in Resource Graph | What was created, changed, or deleted, with its time |
| Activity Log, Log Analytics, and metrics | Events and measurements (`azure_log_observer.rs`, `telemetry_series_collector.rs`) |
| An observer in an AKS cluster | Kubernetes objects of clusters that Core can't reach |
| Extra reads through Azure Resource Manager | Settings that Resource Graph leaves out, such as diagnostic settings, the age of secrets, and the origins of Front Door |

A relation is stored only when a property of a resource names the other resource and the reviewed mapping in the
catalog knows this property (`mapped_links.rs`). A missing link therefore doesn't prove that two resources aren't
connected.

### Private-safe change acceleration

Core asks for changes itself, so it needs no public address. Each change becomes a `Change` record and goes to
Huginn, who passes it to the other agents. Resource Graph answers minutes late, so a change isn't visible at once.

### Bounded persistence

Core compares each resource with the stored one and writes only differences. Links that the resources no longer show
are removed by the same comparison. A Resource Graph query stops after 128 pages of 1,000 rows by default
(`FDAI_ARG_MAX_PAGES`); the read then counts as incomplete.

### Staged publication successor

**Not built.** The design prepared a complete new graph beside the active one and switched over in one step. In Rust,
one cycle writes its changes in one database transaction, so a reader sees the state before or after a cycle.

### Load-aware scheduling

The observer uses fixed intervals that an operator can set, with limits for the shortest and the longest value. When
Azure answers that too much was asked, it waits for the time that Azure names. A scheduler that weighs load and cost
isn't built.

### Convergence and deletion

A resource that a complete read no longer contains is removed. Two things protect against mistakes:

- A sudden large drop removes nothing until the rights were checked again (`tombstone_guard.rs`).
- A deletion is remembered, so a late answer from Resource Graph doesn't bring the resource back (`deletions.rs`).

## Retention, rollup, and archive

### Storage tiers

These limits are defaults and apply to measurements and closed links (`telemetry_series_collector.rs`):

| Tier | Content | Kept for |
|------|---------|----------|
| Hot | Every measurement | 7 days |
| Warm | One row for each hour | 90 days |
| Cold | Older summaries | 365 days |

Links that ended stay for 30 days in the hot tier.

### Bounded observation history

`inventory_observation_journal` gets a row for each new or changed resource and for events of the Activity Log. The
Console uses it for the live view. No Rust code removes old rows from it.

### Snapshot membership and bounded journal writes

**Not built.** There are no stored snapshots of the whole graph, so it can't be shown as it was on an earlier day.
Only links have a history (`ontology_topology_bitemporal`).

### Retention policy and partition lifecycle

**Not built.** Tables have no time partitions, and no registry of retention rules exists.

### Capacity and failure behavior

Only the compaction of measurements limits the growth. Core doesn't measure how full PostgreSQL is.

### Operational closure gates

**Not built.** They would show that a replay gives the same graph and that growth stays limited.

### Rollup rules

A warm row keeps the count and the sums that belong to one hour, one resource, and one measurement. A missing hour
stays missing and never becomes zero.

### Archive and purge

There is no archive. Compaction deletes the detailed rows in the same step that writes their summary.

## Graph-first query and live enrichment

The graph is always used first. When something is missing or old, the answer says so. The design with five outcomes
(`use_graph`, `refresh_then_query`, and so on) isn't built.

### Pending same-type changes (implemented, local opt-in)

**Not built in Rust.** The Python version could read the current state of a few changed resources while it answered a
question.

#### Skew-bounded re-materialization (revision)

**Not built in Rust.** It belonged to the same function.

#### Implemented boundaries

None in Rust. The setting `FDAI_SEMANTIC_PENDING_STATE_LIVE_READ` has no effect.

## Source-to-store implementation audit

The record of the Python version is in
[Continuous Operational Instance Graph Evidence](continuous-operational-instance-graph-evidence.md).

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/continuous-operational-instance-graph.md) |
| Ontology authority and state lanes | [FDAI Operating Ontology](operating-ontology.md) |
| Runtime topology and service boundaries | [Project Structure](project-structure.md) |
| Semantic query planning | [Ontology Query Coverage Implementation Plan](../interfaces/ontology-query-coverage-implementation-plan.md) |
| Continuous semantic validation | [Continuous Semantic Assurance](../interfaces/continuous-semantic-assurance.md) |
| Observation and detection delivery | [Observability and Detection](../rules-and-detection/observability-and-detection.md) |
