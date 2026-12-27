---
title: FDAI Operating Ontology Metamodel
---
# FDAI Operating Ontology Metamodel

This document defines how FDAI separates operational meaning from versioned declarations and runtime
evidence. It explains Object, Relationship, State, Context, and Action without turning each of them
into a new kind of declaration.

> **Decision:** Object, Relationship, State, Context, and Action are five operational lenses. The
> declaration kinds of a release are Object, Link, Interface, Function, and Action. State and Context
> describe runtime evidence, so they aren't declaration kinds.
>
> **Authority boundary:** A state or a context can preserve or lower autonomy. It can't assert external
> truth, approve an action, or become shared mutable state between agents.

## Design at a glance

![Design at a glance. The main stages are Object, Relationship, State, Context, Action, ObjectType, LinkType, InterfaceType, FunctionType, ActionType, Object and Link instances, Observed and derived facts.](../../diagrams/generated/fdai-roadmap-architecture-operating-ontology-metamodel-01.en.svg)

The groups answer different questions. Lenses explain the domain to an operator. Declarations define
exact, content-addressed contracts. Runtime records carry values, evidence, and decisions under those
contracts.

> **Status:** Declarations, the release, observed objects and links, and action runs exist in Rust. The
> immutable context snapshot, `MutationPlan`, and `KineticSafetyReceipt` in the diagram are design
> targets without Rust code. [What runs today](#what-runs-today) has the details.

## Five operational lenses

| Lens | Question | Representation |
|------|----------|----------------|
| Object | What exists? | An ObjectType declaration and a row in `ontology_resource`. |
| Relationship | How are objects connected? | A LinkType declaration and a row in `ontology_link`. |
| State | What was observed, derived, desired, or executed? | Typed records that keep the source and the time of each fact. |
| Context | Which evidence was used for this decision? | The evidence that a verdict cites. An immutable snapshot is the design target. |
| Action | What change may be proposed, and under which safeguards? | An ActionType declaration, a verdict, an approval, and an action run. |

A new declaration kind is justified only when it needs its own compatibility rules, exact references,
and catalog lifecycle that the existing kinds can't express.

## Canonical declaration plane

Declarations are files in
[`rule-catalog/vocabulary/`](../../../rule-catalog/vocabulary) and
[`rule-catalog/action-types/`](../../../rule-catalog/action-types).

| Kind | Contract |
|------|----------|
| Object | Shape, key, properties, access scope, and provenance. |
| Link | Endpoint types, cardinality, roles, and causal and temporal meaning. |
| Interface | A shared capability, such as `Operable`, `Observable`, `Ownable`, or `Recoverable`, and the ObjectTypes that implement it. |
| Function | A bounded query, derivation, or validation with input, limits, and required role. |
| Action | Operation, rollback contract, default mode, and safety limits. |

[`ontology_catalog.rs`](../../../crates/core/fdai-domain-core/src/ontology_catalog.rs) validates names,
versions, references, cardinality, interface implementations, function limits, and provenance hashes.
It refuses a function that claims execution authority. One error refuses the whole catalog.

A valid catalog becomes an `OntologyRelease`: a sorted list of declarations with a digest for each one
and one digest for the release.
[`ontology_catalog_sync.rs`](../../../services_rs/core-control-plane/src/ontology_catalog_sync.rs)
writes the release and its types to PostgreSQL in one transaction. Observed objects and links store the
type version and the release digest under which they were written.

## Relationship direction contract

A LinkType is directed. `from_type -> to_type` is the declared direction, and `from_id -> to_id` is the
same direction on a stored link. A separate `direction` field could contradict the endpoints, so the
metamodel has none.

| Dimension | Contract |
|-----------|----------|
| Stored direction | Read every link from `from` to `to`. Cardinality follows that order. |
| Meaning | The name, the description, and the two role names define source and target. Reversing them is a breaking change. |
| Traversal | A query chooses outgoing, incoming, or both. It never rewrites the link. |
| Impact | A failure can reach the `from` end, the `to` end, or both, depending on the LinkType. |
| Causality | `is_causal` marks a candidate cause and effect. It doesn't prove causality. |
| Time order | `temporal_order` sorts targets by `order_by_property`. It doesn't assert causality. |
| Symmetry | One link never implies its reverse. A symmetric relationship needs two observed links. |

The main Resource links are:

| LinkType | Direction | Meaning |
|----------|-----------|---------|
| `contains` | parent -> child | A resource group contains a VM, and a virtual network contains a subnet. |
| `attached_to` | attached resource -> anchor | A network interface or a disk is attached to a VM. |
| `depends_on` | dependent -> prerequisite | A resource depends on the managed identity it uses. |
| `routes_to` | forwarding resource -> destination | A gateway routes to its backend. |
| `resource_classified_as` | observed resource -> ResourceType | Classification follows a reviewed mapping, never a name or an embedding. |

[`impact_direction.rs`](../../../crates/core/fdai-domain-core/src/impact_direction.rs) lists the
LinkTypes whose target affects only the source. For example, a failed identity affects the resource that
depends on it, and that resource doesn't affect the identity.

### From provider data to a link

The field that holds a reference doesn't decide the direction. A VM lists its network interfaces, but
the stored link is network interface -> VM. A reviewed mapping therefore names the source property, the
allowed target types, the LinkType, and the orientation.

- **`contains`** follows from the resource id.
- **Built-in extraction** in `part3_topology_links.rs` reads the common network, disk, and identity
  references. It owns every pair that it links.
- **Reviewed mappings** in
  [`azure-arg-v1.yaml`](../../../rule-catalog/vocabulary/provider-relationship-mappings/azure-arg-v1.yaml)
  add the rest.
  [`mapped_links.rs`](../../../services_rs/core-control-plane/src/azure_inventory_observer/mapped_links.rs)
  reads the Azure Resource Graph entries.
- **Names** such as a login server become a link only when exactly one resource in the same complete
  read carries that name.
- **Every cycle compares** the observed links with the stored ones, repairs a missing or wrongly pinned
  link, and removes a link that the resources no longer show.

A missing endpoint or an ambiguous reference produces no link.

> **Current limit:** The mapping file also declares Kubernetes links for scheduling, ownership, and
> service selection. No Rust code reads them. The observer stores Kubernetes objects with `contains`
> links only.

### Changing a direction

A change of direction or cardinality that alters stored links needs a new major version of the LinkType
or an explicit graph migration. It never edits past evidence in place. Before such a change, compare the
old and the new graph, record the differences in impact, and have a different person review them. The
comparison tool of this step isn't built in Rust, so the comparison is a manual step today.

## State model

FDAI separates state by authority instead of storing one mutable `state` value.

| Lane | Examples | Representation |
|------|----------|----------------|
| Observed | Power state, provisioning result, metric sample. | Provider read with its time, written by an observer. |
| Derived | Anomaly, forecast, risk. | Agent event with the evidence it used. |
| Desired | Objective, budget, reviewed configuration. | Policy, catalog, or saved setting. |
| Execution | Planned, approved, executed, rolled back. | Action run, executor record, and audit entry. |

Four rules apply to every fact:

- **Source and time are kept.** A fact without a source or with a stale time can't raise autonomy.
- **An action's own result isn't an observation.** The executor reports that a request was accepted.
  Heimdall observes the effect separately.
- **Telemetry doesn't rewrite objects.** Metric samples stay in `azure_telemetry_series` and are rolled
  up by age.
- **Late evidence adds a record.** It never rewrites what an earlier decision used.

Topology history is kept in `ontology_topology_bitemporal`. Each row has the time when the link was valid
and the time when it was recorded, so a query can use a cutoff without seeing later data. The current
tables `ontology_resource` and `ontology_link` don't have this history.

## Context model

Context has two forms in the design:

1. **Query profile:** a reviewed, versioned read pattern that names the objects, links, history,
   freshness rules, and limits.
2. **Context snapshot:** one immutable record of what that profile returned at a cutoff, with
   conflicts, gaps, and truncation.

Neither form exists in Rust. Today a verdict cites its evidence directly, and Forseti publishes a
prospective lineage with the predicted outcome. Muninn publishes an hourly system snapshot and an index
of closed cases. Those records count things and close cases. They aren't the decision context described
here.

When the snapshot is built, an agent never edits it. An agent that needs newer evidence asks for a new
snapshot, so the snapshot stays an input and not a channel between agents.

## Operational intent flow

![Operational intent flow. The main stages are Natural language, Candidate interpretation, Verified semantic plan, Query FunctionType, ObjectSet and evidence functions, Context snapshot, Policy input when needed, Decision pipeline.](../../diagrams/generated/fdai-roadmap-architecture-operating-ontology-metamodel-02.en.svg)

The diagram shows the target. Its main rule already holds: a model, an embedding, or a word match only
proposes a meaning, and code checks the proposal against closed lists before any read.

Today the console chat covers the first steps with an evidence plan. The model chooses from a fixed list
of record sources, code validates every value, and fixed read-only statements read the records. A plan
has no execution authority. [Continuous Question Space](../interfaces/continuous-question-space.md)
describes it.

Query FunctionTypes are part of the release, but no service runs them. The registry in
`ontology_catalog.rs` has no caller.

Rego policies evaluate rules over a bounded, typed input. They don't search the ontology or call a
provider.

## Ownership

Each fact has one owner. The registry in
[`spec.rs`](../../../crates/core/fdai-agents/src/spec.rs) names one owning agent for each topic.

| Artifact | Owner |
|----------|-------|
| External signals and changes | Huginn. The inventory observer writes objects and links. |
| Anomalies, drift, forecasts, and observed effects | Heimdall |
| Cost and capacity facts | Njord and Freyr |
| Chaos experiments and resilience scores | Loki |
| Verdicts and prospective lineage | Forseti |
| Arbitration between goals | Odin |
| Approvals | Var |
| Action runs | Thor |
| Rollback | Vidar |
| Audit entries | Saga |
| Rules and policies | Mimir |
| Closed cases and system snapshots | Muninn |
| Conversation | Bragi, without decision or execution rights. |

An observer or a projector writes on behalf of an owner and never becomes a hidden agent.

## Rejected designs

- A generic mutable `State` object that mixes observed, desired, derived, and execution values.
- A mutable `Context` cache that agents share.
- A state value that raises autonomy or grants permission.
- Observed state that is updated from a command result.
- Telemetry copied into the instance graph without limits.
- Example questions stored as objects of a deployment.
- A `STATE` or `CONTEXT` declaration kind before a concrete need shows that the existing kinds can't
  express the contract.

## What runs today

| Part | State in Rust |
|------|---------------|
| Declarations, validation, release, and synchronization | Built. |
| Interfaces and their implementations | Built. They are validated and part of the release. |
| Azure objects, links, and link repair | Built. |
| Topology history with a cutoff | Built for links. |
| Kubernetes objects | Built with `contains` links only. |
| Query FunctionType runtime and object sets | Not built. |
| Query profile and context snapshot | Not built. |
| Content-addressed safety receipt before an action | Not built. The executor stores the dry run with a digest and binds the approval to it. |
| Graph comparison for a direction change | Not built. |
| Provider schema accounting | The files in [`provider-schema-catalog/`](../../../provider-schema-catalog) remain. Their generators were removed with Python, so they can't be renewed. |

## Verification checklist

Ask these questions before you change a declaration, a mapping, or a state record:

- Does every declaration that affects interpretation contribute to the release digest?
- Does every LinkType define one source-to-target meaning that fits its cardinality, and does a test
  cover the reversed case?
- Does every mapping name its source property, its target types, and its orientation?
- Does a missing or ambiguous endpoint produce no link?
- Does every state fact identify its source, time, and owner?
- Can the runtime tell external observation, derived interpretation, desired intent, and execution
  progress apart?
- Can a missing or truncated path only preserve or lower autonomy?
- Does every proposed meaning stay without authority until code verifies it?
- Does every action still pass judgment, risk, approval, execution, recovery, and audit?
- Does an effect count only through an independent observation?

The test in `ontology_catalog_sync.rs` loads and validates the complete shipped catalog.

## Related docs

| To learn about | Read |
|----------------|------|
| The operating ontology and its use | [FDAI Operating Ontology](operating-ontology.md) |
| Structure and naming of declarations | [Ontology Structural Model](ontology-structural-model.md) |
| Chat questions over recorded evidence | [Continuous Question Space](../interfaces/continuous-question-space.md) |
| Constitutional authority | [FDAI Constitution](fdai-constitution.md) |
| Action safeguards | [Action Ontology](../decisioning/action-ontology.md) |
| Agent ownership | [Agent Pantheon](../agents/agent-pantheon.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/operating-ontology-metamodel.md) |
