---
title: Ontology Structural Model
---
# Ontology Structural Model

This document defines how FDAI represents exact resource types, taxonomic aggregation,
capabilities, directional relationships, typed paths, and bounded graph presentation. It keeps
classification useful to operators and agents without turning taxonomy into execution authority
or a second source of provider truth. Optional source admission fences reads without adding a writer.

> **Authority boundary:** Taxonomy, interfaces, link roles, and query paths define meaning only.
> They cannot observe external state, approve an action, select an executor, or raise autonomy.
> Governance review-class tokens colocated with catalog schemas remain change-control metadata,
> not ontology types or autonomy axes. `standing-authority-promotion` cannot change an ActionType
> mode or grant A3-E authority, and `operator-override-promotion` is the same kind of change-control metadata for one governed promotion request;
> an active single-operator production profile lets its named human meet installation governance
> review requirements with effective quorum one, while retaining required roles and authentication.
> This does not select repository review policy or change ontology authority. The Operator promotion-gate view is read-only registry metadata outside ontology identity and classification. [Observer setup projections](aks-outbound-connector-deployment-proposals.md#operator-delivery-contract) likewise reference an existing neutral cluster identity without creating Resource, ObjectType, LinkType or installation authority.
> Additive non-ontology Operator routes, including the code-security worker heartbeat, remain
> operational projections. Registering them in the shared route manifest creates no ontology type,
> relationship, query authority, or structural-model dependency.
>
> **Compatibility boundary:** Existing `Resource`, `ResourceType`, LinkType identities, stored link
> directions, and historical ontology releases remain valid. New structural surfaces are additive
> and start as read-only capabilities.
>
> Model selection may share a publisher only across distinct families; same-family pairs fail before invocation. Publisher, family, provider, API style, and synthesized routes remain deployment metadata, not ontology identity or authority. Model capability selection may qualify a catalog family by publisher. Resolver enrichment can append narrator or primary-pool candidates only while preserving the complete deployment record, including its binding policy and seal. These fields remain deployment metadata, not ontology identity, and cannot grant model invocation or execution authority. Provider kind and API style remain endpoint metadata under the same boundary.

Workflow authoring records remain outside ontology identity. Saved private drafts, bindings, and catalog-seeded Built-in definitions are Operator authoring records and projections; they cannot create a Resource, ObjectType, LinkType, or action authority.

Readable rule catalog list titles are presentation metadata from the matching rule detail,
not new ontology properties or identities. Canonical rule IDs and query contracts remain unchanged.
The Rules screen adds the count and sample names of matching resources to each rule. This enrichment creates no ontology type, link, or execution authority.

Causal metric joins retain the secured before/after topology views instead of treating any
topology change as proof of a dependency. An exact cause/effect pair needs one correctly directed,
verified path within one historical view and the evidence window. A metric comparison belongs
only to its exact effect identity, unit, and current interval. Missing paths, invalid relationship
evidence, failed correlation checks, and unevaluated competitors remain unresolved. These checks
add no declaration kind, inverse relationship, causal proof, or execution authority. The Operator
`GET /notifications/inbox` Console inbox projection is tracked state outside the ontology and adds no
ObjectType or LinkType.

An independently issued competitor assessment can resolve the competitor limitation only
when every named competitor is accounted for and refuted within the exact resource, metric,
topology/source-generation and time scope. Partial, supported, unknown, stale, mismatched or
unavailable assessments preserve unresolved status and evidence references. The query obtains
assessments only from its server-bound source, never from model-authored node arguments.
Adaptive observation history is digest-bound evidence metadata, not a new ontology declaration
or an authority edge. A converged recipe investigation remains association-level evidence until
the existing stronger causal-grade and independent intervention requirements are met.

Typed [GitHub source provenance](../../runbooks/knowledge-github-sources.md) likewise remains
repository-ledger metadata: repository ID, observed commit, README digest, observation time, and
credential reference do not create Resource, ObjectType, LinkType, or authority edges. A recorded
read-access observation is neither current provider health nor indexed evidence. Knowledge read
permission and independently approved scan permission remain separate from ontology meaning. The MSRC advisory crosswalk under [`rule-catalog/collected/msrc-csaf/`](../../../rule-catalog/collected/msrc-csaf) likewise maps product identifiers onto existing neutral ResourceTypes and creates no ontology declaration or execution authority. The Console evaluates it. The script that imported it was Python and has no Rust replacement, so the stored advisories don't update by themselves.

## Design at a glance

The WARA resource crosswalk now resolves all 80 source types through reviewed exact provider
identities, explicit canonical alternatives and a source-only subscription alias. Additional child
types have exact `contains` producers; a workload child cannot establish a full subscription scope.
Illustrated guidance uses separate presentation nodes and edges, not ontology instances or
observed relationships. A diagram never supplies resource existence, graph completeness or authority.
The [framework assessment read model](../rules-and-detection/framework-assessment.md#control-enablement-and-implementation-guidance)
also keeps severity-based enablement, source-bound prose, and diagram identities outside ontology
instance identity and relationship semantics. An inert action reference comes from an exact active
Rule projection, not a new `FrameworkControl -> ActionType` relationship; it never becomes a
dispatch, approval, promotion, or execution input.
Every added canonical type also has an explicit Console layer, role-family color and stable
abbreviation. These bindings preserve type meaning without changing relationships or provider scope.

![Design at a glance. The main stages are Resource, ResourceType, ResourceClass, Query, Exploratory traversal, Ordered typed path, LinkType, Forward and reverse roles, Semantic traits.](../../diagrams/generated/fdai-roadmap-architecture-ontology-structural-model-01.en.svg)

The model separates exact identity, aggregation, behavior, language, topology hints, query execution, and presentation. Each concern has one canonical representation and one bounded consumer contract.
Nearest-container lineage grouping is an aggregate over typed lineage rows emitted by a bounded
secured `contains` traversal from the named container roots. Equal-depth nearest roots are excluded
from every group and reported through `ambiguous_membership`, so grouped counts reconcile to the
members read.
Projection-source availability is qualified by `(source, scope_digest)`. This tuple is evidence metadata for one collection scope and does not replace Resource or link identity.
An optional recorded `serving` fact is presentation evidence for one exact data-plane target. It
does not add an ontology type, relationship, or authority edge and never replaces operational,
provisioning, or availability facts. Its source identity, telemetry authority, effective time, and
freshness metadata survive inventory-to-ontology projection in the shared state-fact envelope.
Model-serving source availability uses a separate additive metadata list. Upgraded instance readers
merge it with baseline sources, while older readers continue to consume only the baseline list.
Current instance-detail consumers require explicit runtime-call and PostgreSQL-role source states.
Omitting either state is an invalid projection, not evidence of availability or a measured zero.
Semantic problem frames may carry typed constraint slots for time windows, locations, lifecycle
states, grouping, relation paths, prior results, and ordinals. These slots are read-only planning
constraints: they do not create ontology identities, provider facts, or execution authority.
Additive identity fields use a fail-closed rollout boundary. A legacy Resource remains queryable,
but consumers cannot project a new exact identity until every field required by that identity is
present.
Bounded structural details keep producer and consumer maxima aligned. A consumer rejects an
oversized sequence rather than converting it into a complete-looking subset.
Reviewed producer and consumer key allowlists also stay aligned. A complete projection cannot
discard a collected field merely because a downstream decoder omitted its key.
Selector semantics distinguish an explicit typed match-all marker from missing or empty generic
data. Match-all relationship projection remains constrained by exact cluster, namespace, source
type, and reviewed mapping.
An AKS diagnostic receipt is typed evidence attached to the selected Resource read response. It does
not create another ObjectType or LinkType, and its content identity cannot replace the Resource UID
or relationship identity.
Every canonical ResourceType also has one explicit recorded-state disposition. Missing state is
never converted into a generic healthy value; a Resource Health answer orders non-healthy rows first and counts every row, with unrecorded or unresolved targets counted as such and never as healthy. A reviewed query group, such as alert rules, binds one generic operator word to every member type, and a health concept carries its reviewed description and terms so two blind choosers ground it identically. The shared Operator workflow adapter may expose an optional `rule.findings-summary` projection with server-recorded counts or explicit `evaluated: false`; that operational summary is not an ontology declaration, relationship, evidence admission, or authority source. The same adapter may attach server-owned scoped Rule coverage counts to a WAF control detail; those counts are an operational read model with the same limits.
Operator ontology projection and role selection now live with the focused operations family
adapter, while Rule, best-practice, CAF, MCSB, and WARA catalog rendering have separate pure
projection owners. The ownership split changes no declaration identity, relationship direction,
projection revision, evidence admission, or authority. The same manifest also carries the Owner-only
stewardship candidate list and activation routes; they read and queue ownership revisions, not
ontology instances, so they add no ObjectType, LinkType, or ontology relationship. The WARA `t0_rule` binding overlay is a catalog-schema evaluator binding, not an ontology relationship: it can't add a Rule-to-recommendation link or change mapping state. The `azure-mcsb` framework assessment catalog likewise adds reviewed Rule requirement roles, not ontology relationships; it doesn't change any MCSB crosswalk mapping state. The workflow adapter's join of MCSB shadow assessment state onto the MCSB catalog read is an operational read model with the same limits.
The catalog-owned objective binding projection uses the same exact-release object and directed
link validation as other catalog instances. A candidate binding names one validated objective
and one exact Rule version; its graph links cannot become an assessment or permission. Reviewed `rule-catalog/objective-effects/` records bind signed expected objective utilities to one exact Rule content digest and ActionType; replay loads them fail-closed, and they inform arbitration evidence only without selecting, approving, or executing an action.
The per-rule findings read validates the requested identity against the same revisioned Rule catalog. Without a connected findings provider it returns `evaluated: false` and no findings for a known rule; it never derives Resource identities or finding details from summary counts.
Rule revision identities are catalog artifacts, not ontology object identities or relationships.
The append-only registry binds one explicit `(rule_id, rule_version)` tuple to normalized Rule
content, the complete executable policy closure, and the pinned normalization/toolchain manifest.
Its content-addressed retained bytes support later activation-manifest verification, but the
registry cannot select membership, enforcement, promotion, approval, or execution authority.
Committed inventory invalidation markers coordinate browser rereads without becoming graph state.
Bulk state pages carry the marker watermark bound to their committed generation, and SSE resumes
from that cursor. Clients without a page-bound cursor receive the current marker instead of risking
a missed generation. Bulk Dashboard traversal and the Ontology Instances directory use markers as their primary signal and a five-minute visible-tab fallback while preserving the current server search.
Selected-instance revalidation retains its separate 15-second cadence. Explicit cursor repair uses a negotiated stream epoch: changed epochs require authenticated snapshot reread before acknowledgement, while legacy numeric-only clients receive unavailable. Epoch repair changes no ontology identity, recorded fact, source clock, or execution authority. Operations proposals may carry server-recorded roles for downstream Core reauthorization, but those roles are proposal evidence only and cannot alter ontology identity, AKS diagnostic evidence, graph projection, or execution authority.

[Bounded projection recovery](../interfaces/recorded-resource-state.md#bounded-automatic-recovery) distinguishes missing, pending, and release-mismatched generations without changing graph identity.
The existing inventory owner verifies replay through its atomic manifest and journal; diagnostic receipts remain on their existing path and neither read route gains a writer or restart authority.
A complete reconciliation always retains its fresh generation-specific snapshot receipt. If a
content-only graph digest matches a prior generation whose projection and Resource Event handoff
completed, replay may reference that prior journal generation instead of appending unchanged facts.
That optimization still advances operational-state transition coverage to the fresh snapshot
cutoff; it skips only duplicate topology and journal facts.
Generation and observation-only clocks do not enter this equivalence digest; resource values,
relationship semantics, verification posture, completeness, and conflicts do. Source-state receipts
remain on each fresh snapshot and do not duplicate Resource or Link journal facts. The current
projection still advances from the fresh observation, and any semantic graph change, incomplete
prior handoff, or missing prior journal requires a full new append.
The one-shot inventory coordinator owns its runtime-settings, ontology-status, collection-health,
change-accelerator, and private-cluster proposal stores. It closes them through its asynchronous
lifecycle with provider clients and event transport, so a completed or failed tick leaves no
database-pool worker behind.

ObjectSets follow the [bounded-query contract](operating-ontology-platform.md); truncation stays explicit.
Equality and membership preserve JSON structure and Boolean types; numeric comparisons use decimal JSON.
Key order is irrelevant; extra keys, array order and duplicate counts matter.
Containment tests substrings in strings, keys in objects, and exact members in arrays.
Stores enforce property equality before row limits; JSONB containment alone is insufficient.

The [structured cloud-document extension](../interfaces/cloud-resource-knowledge-structured-rag.md)
is under development. Body blocks, excerpt identities, and query bindings describe document provenance,
not new ObjectTypes, LinkTypes, resource identities, or observed topology. Retrieval terms cannot
manufacture classification or applicability.

## Structural concepts

| Concept | Responsibility | Does not do |
|---------|----------------|-------------|
| `ResourceType` | Exact cloud-provider-neutral resource subtype, such as `compute.vm`. | It does not inherit behavior from its identifier or category. |
| `ResourceClass` | Reviewed taxonomic aggregation, such as `NetworkEndpoint` or `DataService`. | It does not grant action eligibility or model capabilities. |
| `InterfaceType` | Shared property, link, and action contract across ObjectTypes. | It does not classify `Resource.type` values in this release. |
| `ResourceTypeQueryGroup` | Reviewed English and Korean aliases for one exact set of ResourceTypes. | It is not ontology identity or a transitive class. |
| `typical_parents` | Authoring hint for expected instance containment. | It is never interpreted as subtype inheritance. |

### ResourceType classification

Every observed `Resource` keeps exactly one reviewed `resource_classified_as` relationship to a
concrete `ResourceType` when the complete inventory generation and mapping digest support it.
Unmapped or unseeded types remain explicit coverage gaps. A name, identifier prefix, embedding,
provider category, or query alias never creates classification.
Broad category query aliases are independent from `ResourceClass` membership. A type may retain a
reviewed data-service class while remaining outside the `database` language group; `search-service`
therefore answers its exact type, not generic database queries.
The reviewed Azure mappings classify `Microsoft.Compute/images` as the storage-class member
`compute.image` and `Microsoft.Network/firewallPolicies` as the network-class member
`network.firewall-policy`. Both preserve exact provider identity without deriving state,
relationships, or authority.

### ResourceClass taxonomy

`ResourceClass` has one reviewed coverage spine plus small, domain-driven aggregation surfaces.
The coverage spine starts at `class.resource` and reaches every shipped neutral ResourceType
through seven broad classes. It does not copy the 3,405 raw Azure provider types into the semantic
ontology. Additional classes are added only when a named competency question needs to select at
least two concrete ResourceTypes under one operational concept.

The taxonomy uses two directed LinkTypes:

| LinkType | Direction | Meaning |
|----------|-----------|---------|
| `resource_type_member_of_class` | concrete `ResourceType` -> `ResourceClass` | The exact type belongs to the reviewed class. |
| `resource_class_specializes` | narrower `ResourceClass` -> broader `ResourceClass` | The narrower class is a true taxonomic specialization. |

Membership is many-to-many. Duplicate membership inside one class is rejected, while membership
across classes represents composition. The specialization graph is acyclic, has a maximum depth of
eight, and remains intentionally shallow. Combination classes created only to join two unrelated
capabilities are not accepted. The shipped root closure is checked against the complete neutral
ResourceType registry so a new semantic type cannot remain outside the coverage spine.

The first release keeps one taxonomic surface. It does not add a generic concept-scheme engine.
Capabilities such as `Operable` and `Observable` remain InterfaceType concerns. ResourceType-level
Interface bindings require a separate safety design because InterfaceType can be an ActionType
target. Code-security issues, issue summaries, repository registrations and their change
requests, and scan requests aren't ontology objects, so they never enter ontology queries.

## Relationship model

### Direct links

A direct link represents one binary semantic fact whose stable identity is `(from_id, link_type, to_id)`. It is appropriate when the relationship has no independent domain identity or lifecycle.

Direct link properties are limited to an empty mapping, the `mapping_id` of the reviewed mapping
that produced the link, or the standardized evidence envelope.
Observation time, mapping identity, verification receipts, completeness, conflicts, and evidence
references describe support for the link. They are not domain attributes of the relationship.

Examples include:

- `contains` for parent-to-child containment;
- `attached_to` for an attached resource and its anchor;
- `depends_on` for an existential prerequisite without independent contract data;
- `routes_to` version 2.0.0 for one verified directed forwarding reference; its many-to-many cardinality retains every observed destination without selecting one target from a provider-observed set;
- `runtime_calls` for one verified telemetry invocation from caller Resource to target Resource;
- `peered_with` as two independently supported directed records;
- `resource_classified_as` for exact reviewed classification.

### Relationship objects

A relationship is modeled as a domain-specific object only when the relationship is itself a
real entity. At least one of these conditions should apply:

- it has an authoritative identity independent from both endpoints;
- it can be created, revised, or closed without replacing either endpoint;
- multiple concurrent instances can connect the same endpoints;
- it has domain attributes such as role, allocation, priority, status, or effective interval;
- policy or an ActionType targets the relationship itself.

Provider verification metadata alone does not justify an object. FDAI reuses existing domain
objects such as observed role-assignment Resources instead of creating a generic `Relationship`
ObjectType or adding UUID identity to every direct link.

### Provider-observed topology

Provider topology enters the graph only through reviewed mappings and one complete inventory
generation. Azure nested resources use an explicitly declared immediate provider parent or
top-level provider root. The bounded ARM source collects AKS AgentPool children that Azure Resource
Graph does not expose as ordinary resources. The same source collects VM Scale Set VM and network
interface children, projects them through the existing `compute.vm` and `network.interface` types,
and retains exact VMSS-to-VM and NIC-to-VM/subnet mappings. Kubernetes API inventory adds
UID-grounded cluster, namespace, node, workload, Ingress, IngressClass, Endpoints, EndpointSlice,
ownership, selector, backend, and scheduling evidence before the same single writer promotes
resources and independently verified links atomically. A Kubernetes Node gains a
`kubernetes_backed_by` link to one VMSS VM only when `spec.providerID` resolves to the exact
provider reference of an observed VM instance. Names and identifier prefixes never substitute for
that identity bridge. The shared inventory enrichment builder resolves subscription-discovered cluster bindings for both scheduled deployment and opted-in local refreshes before this projection.

These producers do not infer topology from names alone. The Kubernetes source binds one exact
cluster Resource identity, keeps namespace and cluster scope checks, and records explicit
unavailability when the API endpoint, CA bundle, or mounted service-account token is not configured.
Catalog declarations remain meaning only and never grant observation or execution authority.
The PostgreSQL instance-store facade delegates pure row and inventory-manifest validation to its
records module so the persistence boundary remains below its enforced size limit without changing
transactions, stored direction, query behavior, or import compatibility.
Snapshot rows and immutable observation lifecycle rows may use bounded set-based PostgreSQL writes.
The writer retains one transaction, the active-generation fence, conflict behavior, and retained
content replay checks; batching changes database round trips, not graph or evidence semantics.

An instance presentation can attach a ResourceType-specific read-only detail object without
creating another ontology identity. For `llm-model-deployment`, the Operator projection binds that
object to the exact ResourceType and allows only model name, model version, deployment SKU, and
normalized TPM. Other ResourceTypes cannot carry it, and raw provider properties remain outside the
Console and conversational screen context.

Kubernetes runtime Resources can carry a separate allowlisted identity and diagnostic detail
object. The Operator validates stable UID and observation revision fields, and the Console renders
only that response. This detail object creates no new ontology identity, relationship, state axis,
diagnosis, or browser authority.

## LinkType semantics

Stored direction remains `from_type -> to_type`. A compatible LinkType revision can add these
reviewed semantic fields:

| Field | Purpose |
|-------|---------|
| `forward_role` | Human and agent-readable role when traversing stored direction. |
| `reverse_role` | Human and agent-readable role when traversing against stored direction. |
| `semantic_traits` | One or more composable meanings such as containment, dependency, attachment, connectivity, traffic, classification, authorization, or evidence. |

Role names are scoped to one LinkType and do not imply another stored edge. Traits express domain
meaning, not colors, layout lanes, or graph coordinates. Existing causal, temporal, transitive,
cardinality, and endpoint contracts remain independent. Each trait also fixes which stored end plays
which meaning-level role, such as the container at the `from` end of a containment link, so the
[Ontology Reasoning Compiler](../interfaces/ontology-reasoning-compiler.md) can select a query side
from a stated role; a LinkType whose stored direction contradicts that convention MUST NOT carry the
trait.

Every LinkType with a Resource endpoint now carries at least one reviewed trait, because a one-sense
relation otherwise reports each untraited LinkType as a completeness limitation. Records about a
Resource, such as changes, findings, observations, signals, and plans, carry `evidence` with the
record at the `from` end. A Kubernetes owner reference carries `dependency`, because Kubernetes calls
the owned object a dependent of its owner and stores it at the `from` end. Pod scheduling and
workload hosting carry `attachment`, Service selection and telemetry routing carry `traffic`, and a
Service's Endpoints carry `connectivity` like its EndpointSlice. A focused test keeps new Resource
LinkTypes from entering the catalog without a reviewed trait.

Provider relationship mappings also carry a reviewed cardinality. Candidate materialization MUST
match that catalog cardinality, LinkType, endpoint orientation, source property path, and source
schema identity before it can enter a versioned proposal generation; an omitted catalog value uses
only the reviewed LinkType default.

The first implementation applies the fields to `contains`, `attached_to`, `depends_on`,
`routes_to`, `runtime_calls`, `peered_with`, `resource_classified_as`, `resource_type_member_of_class`, and
`resource_class_specializes`. Other LinkTypes remain readable through their exact legacy
declarations until a competency-driven audit promotes them.

## Query algebra

The query contract separates open graph expansion from an ordered semantic path.

Verified query execution may expose bounded node lifecycle observations for presentation. Each
observation preserves the verified node kind, dependency position, status, and evidence references
without provider commands or execution authority. Missing delivery does not change the result; collection relations batch roots, preserve every reviewed LinkType side and partial reason, and population manifests use a bounded length-prefixed digest while all reads remain authority-free.
Coverage rows, traversal counts, and metric continuations are derived, no-authority query evidence.

Resource subtype operands come from the reviewed `Resource.type` value domain. Its request-term
groups may hold up to 192 groups so that each reviewed subtype can bind its own bilingual terms;
the terms ground stated operands only and never add an ObjectType or capability.

`Resource` 1.1.0 also declares the readable `location` property, which inventory projection lifts
from the adapter property bag. Its value domain is the reviewed provider-region vocabulary in
`rule-catalog/vocabulary/provider-regions.yaml`: every Azure physical region code plus `global`, each
with its display name. A stated region is grounded by closed choice against that complete list, and
the display names are context for the choosing model, never a lookup table.

A value domain may also mark its property as the reviewed lifecycle state of its ObjectType.
`Incident.status` is the first such domain: its values are the canonical Incident lifecycle states
that the Incident projection writes. A stated lifecycle state is grounded by closed choice over those
values and read only as an exact predicate on that ObjectType. `Process.status`,
`RecoveryPlan.status`, and `CausalHypothesis.status` follow the same rule, each pinned to the enum
its projection writes. Another ObjectType's `status` property has no reviewed lifecycle domain yet,
so a state stated on that type stays typed unsupported.

The query manifest also carries the reviewed Property semantics of
`rule-catalog/vocabulary/property-semantics.yaml`, each with one provider path per resource type,
bound by the manifest digest and offered only when the principal can read the Resource provider
bag. A `project` node over a Resource ObjectSet may name a field inside the provider bag only at a
reviewed Property path that the manifest offers. Any other provider field, nested or not, can't be
projected, and every other projected field still has to be a declared readable property.

Resource-state queries accept only catalog-declared state concepts and exact bounded resource
collections. A concrete state concept takes precedence over the generic observed-state sentinel.
Empty or incomplete results preserve row-count and source limitations and never prove that matching
resources do not exist outside the verified query scope. A secured ObjectSet read reports every
typed gap that lowers graph source completeness, joined with `+`: an unavailable, transitioning,
incomplete, or inconsistent projection; storage pressure; a pending correction, observation, or
relationship reconciliation; or incomplete relationships. For example, an unprojected observation
reports `inventory_observation_pending`. The generic `source_incomplete` code remains only the
fallback when the source supplies no typed reason. A code explains a gap and never grants
freshness, completeness, or authority.
A verifier-certified, topology-free Resource state read may cover pending updates of the requested
types only for Resources already present in that secured ObjectSet. A repeatable-read descriptor,
reviewed exact provider reads, a second secured materialization, and a durable answer-bound receipt
must all agree. The ObjectSet remains source-incomplete; only the terminal state function can treat
that exact answer as complete. Creations, deletions, relationship reads, unsupported types, changed
fences, unavailable providers, and exhausted skew budgets stay partial.

The additive `telemetry_recipe` query node accepts one content-addressed `TelemetryEvidenceNeed`.
Its verifier schema permits only a reviewed recipe id and version, exact resource and evidence
cutoff, fixed lookback profile, output schema digest, idempotency key, and query/cost ceilings. Raw
KQL, workspace ids, tables, endpoints, and caller filters are not expressible. Verification precedes
provider I/O, and execution returns only an authority-free completeness, route, row, latency, cost,
and opaque receipt projection under `server_operational_logs` evidence authority.

### Exploratory traversal

An exploratory traversal accepts an allowed LinkType set, one direction, maximum depth, object
limit, and edge limit. Every allowed LinkType may be followed at each depth, subject to its
transitivity contract. The result reports exact truncation reasons and never claims path order.

### Ordered typed path

An ordered typed path contains one or more steps. Each step declares:

- exact LinkType name;
- `outgoing` or `incoming` traversal direction;
- expected endpoint ObjectType;
- bounded repetition only for a LinkType declared transitive.

The verifier checks the complete endpoint chain before store I/O. Runtime executes one step at a
time against the current bounded frontier and validates the reached endpoint types. A tuple of
LinkType names is never interpreted as both an ordered path and an unordered traversal set.

Existing v1 relationship traversal remains compatible and supports one LinkType. Multi-LinkType
ordered paths use the additive typed-path contract and a new exact function or query-node identity.
Optional relationship-traversal `endpoint_predicates` filter only the reached endpoints after
traversal, so a transitive path through a filtered intermediate stays intact. The verifier checks
them like ObjectSet predicates, and a filtered result is re-read by exact identity for its own
output receipt; an incomplete filtered result carries no output marker. The `equals_ignore_case`
predicate compares provider names that are case-insensitive, such as resource groups, exactly apart
from case and never as a substring.

### Taxonomy closure

The query compiler resolves one `ResourceClass` to a bounded, deterministic set of concrete
ResourceType ids. The closure receipt pins:

- ontology release digest;
- requested ResourceClass id;
- ordered class and ResourceType ids;
- closure digest and truncation state.

The resulting Resource query uses exact `Resource.type` values. Runtime never expands a class from
natural-language terms, identifier prefixes, or provider fields.

## Completeness and presentation

Graph consumers preserve four independent limitation families:

| Family | Example |
|--------|---------|
| Source coverage | A referenced endpoint was not observed in the complete provider generation. |
| Query truncation | A depth, object, edge, or result bound was reached. |
| Access redaction | The principal cannot read an endpoint, property, or evidence field. |
| Presentation omission | The Console focus view intentionally hides bounded response items. |

An ObjectType detail preserves every property declared by its exact catalog version. Server-owned role and purpose filtering may remove properties and report that redaction, but no projection or Console view may discard a declared property or present an omitted property set as complete. Shipped ObjectTypes keep the normalized ontology key `id` even when a runtime store uses a domain-specific identifier name. Adding required semantic fields uses a new major declaration version and preserves the earlier release for replay. A lifecycle-free ObjectType detail carries the reviewed lifecycle classification and its rationale. The Console presents this metadata as a classification, not as an owner or authority; the classification grants neither.

### Relationship coverage accounting

Relationship coverage uses five independent measures. A single percentage cannot combine provider
support, one bounded query, source readiness, and browser presentation without creating a false
completeness claim.

| Measure | Complete result |
|---------|-----------------|
| Candidate accounting | Every discovered candidate is materialized, assigned a reviewed unavailable reason, or access-redacted. |
| Supported materialization | Every candidate inside the reviewed provider and evidence profile, excluding reviewed unavailable and redacted candidates, becomes one verified link. |
| Query completeness | The requested depth, object, edge, and result bounds are not reached. |
| Source readiness | Every evidence source required by the selected competency profile is available and current. |
| Presentation accounting | Every returned item is shown in the focus graph, retained in the full bounded Inspector, delegated to a purpose-specific surface such as IAM, access-redacted, or counted as a presentation omission. |

The candidate-accounting receipt keeps materialized, reviewed-unavailable, redacted, and
unclassified counts separate. An unclassified candidate or a sum that does not equal the discovered
candidate total makes the receipt incomplete. Supported materialization reaches 100% only for an
explicit provider, release, source, principal, scope, and competency profile. It never means every
possible relationship in an open cloud-provider schema.

Provider-native type coverage remains separate from relationship candidate accounting and ontology
classification. The active snapshot reports reconciled mapped and unmapped object counts and
bounded unknown provider type names. The Operator and Console validate and present that evidence,
but an unknown type remains `unclassified-resource`; the report cannot create a ResourceType,
classification link, catalog revision, or execution authority.

A bounded exploratory response reports returned Resource and link counts, the exact requested
limits, and per-reason truncation. When a bound is reached, the response stays incomplete and the
operator narrows the link types, depth, or root. Local Inspector paging covers only relationships
already returned by the server and is never presented as a server continuation. The Console reports
response, presentation, focus-graph, Inspector-only, purpose-delegated, redacted, and omitted counts
without overlapping those disposition buckets. Layout selection never changes the authoritative
response count.

The Console opens `/ontology` on the observed Resource instance workspace. Declaration, action
contract, semantic-model, and Catalog topology views remain available through one labeled
disclosure and retain their existing deep links. The declaration graph is loaded only after an
operator enters one of those reference views, so its latency or unavailability cannot block the
instance directory. This navigation and loading boundary changes no evidence, graph, query, or
execution authority.

The selected-instance view consumes a durable authenticated inventory-invalidation SSE stream and
revalidates its bounded response after each committed watermark. The stream ends when the Operator
begins graceful shutdown, even between polls, and the view resumes from its last event id. A
monotonic 15-second countdown drives fallback polling while SSE is unavailable. Focus, online, and
visible-state recovery trigger an immediate revalidation. Overlapping requests coalesce, refresh
failure preserves the last verified response, and stale data is never silently treated as current. Neither SSE nor polling is
provider observation. A Resource or relationship changes only after the inventory authority records
new evidence. Provider-reported states remain exact values and use text-bearing semantic badges;
color never becomes the only state signal.

Capacity is an observed Resource fact, not a count inferred from visible graph children. The
Operator projection exposes it only for reviewed scalable types: AKS AgentPool
`properties.count` is labeled as node count, and VM Scale Set `sku.capacity` is labeled as instance
count. Missing, negative, non-integral, or unsupported values remain absent. During a scale
operation, the value is the latest committed provider observation; it is neither desired capacity
nor proof that the same number of Kubernetes Nodes is Ready.

The governed catalog release covers only reviewed declarations and artifacts: Rule semantic pins,
the Cost Governance semantic profile, and Operator projections. The runtime release adds source-derived competency FunctionTypes and runtime plans.
It always equals the governed release plus function declarations, so consumers check that relationship instead of comparing their digests.
The governed typed-selection Function was part of the Python version and has no Rust code. Its rule stays valid for a future one: a model stage may only propose a selection, and deployment metadata is not ontology identity, qualification, promotion, or action authority.
Rule semantic projection accepts both OPA parse contracts used by supported binaries. A binary may
return the AST object directly or return JSON-encoded formatted Rego source. The second form is
parsed again through OPA's bounded `rego.parse_module` builtin, while the package metadata is read
from the formatted source's bounded `METADATA` block. Both paths produce the same typed package,
decision, property, and normalized semantic identity and grant no rule activation authority.

Operator projections preserve source generation, ontology release, query bounds, relationship
coverage, and exact limitation codes. The Console may build containment, dependency, connectivity,
authorization, classification, and evidence views from semantic traits. It also provides an
`All bounded relationships` inspection surface and reports its own omitted node and edge counts by
reason. A bounded multi-hop response is never described as one hop. For a selected VM, the Console
may summarize only ordered network paths whose stored edges and reviewed mapping evidence are
present in the response. A missing path remains unknown when relationship coverage is incomplete
or the required backend association is not modeled. Browser layout never changes completeness or
authority.

Impact traversal carries one evidence object per edge rather than assigning a blanket verification
value to the query. Configuration-observed and independently verified evidence remain distinct from
availability, and query completeness never repairs stale or incomplete relationship coverage.
`runtime_calls` retains caller-to-target stored direction and requires the exact active generation
and ontology release before the Console can present the bounded path.

The instance graph legend shows `contains`, `attached_to`, and `depends_on` by default. Operators
can expand the legend to inspect every relationship type in the bounded response. This presentation
choice does not remove links, change relationship counts, or narrow the Inspector.

The default instance presentation omits `authorization.role-assignment` Resources from selection,
the graph, relationship inspection, and conversational screen context. IAM projections retain the
underlying evidence. The instance directory applies this omission before it applies its bound, so
the bounded page counts only Resources an operator can select. A Resource Group remains selectable
as a bounded scope overview. For any
non-scope root, the graph shows only that root's immediate owning Resource Group and does not add
Resource Groups that belong only to indirect peers or branch nodes. Scope membership never proves
traffic or dependency.

The directory bound is a presentation limit, never a completeness claim. When the active generation
holds more Resources than the bound, the surface states the bound as its own notice and directs the
operator to narrow the search. Search runs against the authoritative directory rather than the
already-bounded page, so a Resource beyond the bound stays reachable. A query the recorded
identifiers cannot contain is refused as unmatchable instead of returning an empty result that would
read as an absent Resource, and no query is translated or rewritten before it reaches the directory.
A valid search with no matching Resource returns a complete empty page without issuing a contextual
selection capability because there is no object identity to bind.

A Resource type icon is presentation only. It never carries object identity, type authority, or
evidence. An unmapped type resolves to an explicit generic glyph instead of a lookalike, and a
glyph shared by two types groups them without asserting that they are the same object.

The converse also holds. A layered graph may draw one Resource more than once to keep every
relationship directed, so each repeated node states how many times that single Resource is drawn
rather than reading as separate objects. For a cluster root, the graph adds a bounded,
declared-workload-first sample of what each namespace holds, because a namespace drawn as a leaf
asserts an empty namespace it never observed. The Resource an operating scope manages on the
selected Resource's behalf is labeled as managed, so it does not read as a peer scope alongside the
scope that owns the selection.

Layout consumes the viewport it has rather than a fixed box, and fills rows before it adds a
column, so hop depth rather than row packing decides the width. Zoom stops at the scale of the
first render because a smaller scale only shrinks nodes and never adds a relationship. A layout
bound never doubles as a completeness bound: how much of a scope a root summarizes stays an
independent decision.
Direction-region backgrounds belong to the viewport surface rather than the bounded graph
geometry. When the rendered SVG is shorter than the viewport, those regions continue through the
complete scroll surface without moving nodes, edges, labels, or pan and zoom coordinates.
Supporting metadata follows the same graph-first hierarchy. The directory bound and current
refresh state stay in the search toolbar, while presentation coverage and graph-legend details
start collapsed behind native disclosures. Compact presentation never removes a limitation,
relationship meaning, evidence count, or recovery state.
Reviewed Resource glyphs resolve through static asset URLs without importing every glyph as a
runtime module. The graph requests only glyph files used by rendered nodes, and the generic glyph
remains explicit for an unmapped ResourceType.
When scaled graph geometry is shorter than its viewport, a presentation-only stage centers it
vertically while the direction regions continue through the full viewport. Taller geometry keeps
its ordinary scroll range. AKS end-to-end evidence starts collapsed as a native disclosure so the
graph remains primary, and operators can expand the stored-link status lanes when needed.

Containment leaves a Resource from its underside while attachment leaves from its side, and a
contained Resource follows its owner's order within a column. What a Resource is attached to is
drawn above it and what it contains is drawn below it, with a visible break between the two groups.
A layered layout can only guarantee that order for the selected Resource, so an owner that a deeper
level draws below its own child keeps the side port instead of claiming a hierarchy the placement
does not show. The port a line uses and the row a Resource occupies are reading aids only. Neither
creates, removes, reorients, or re-evidences a relationship.

A layered layout reaches its limit there: it can order one root above its children but cannot show a
hierarchy several levels deep without degenerating into an indented outline. Containment is
therefore drawn as nesting rather than as an edge, because a box drawn inside another box cannot
point the wrong way. The model computes box sizes bottom-up, gives each column its own width, and
reports per-owner how many children a bound left out, so a box that hides children never reads as a
complete owner. An owner keeps its own card inside its box, so nesting removes a line without
removing that Resource's status or evidence. Column count favours height over width, because width
is the axis the direction bands and the surrounding Resources already compete for. Nesting removes
the line for every containment relationship it absorbs; a measured cluster resolves 190 of 385
relationships that way. Ordering inside a box follows the same declared-workload-first rank the
layered layout uses, so a bound removes derived Resources before declared ones. A bound then takes
one Resource of every kind before a second of any, because ranking and truncating lets the most
numerous kind consume the whole bound: a namespace holding fourteen DaemonSets behind seven
Deployments would report only Deployments and read as though it holds nothing else. A count of what
was left out cannot repair a sample that misstates composition. Nesting is a reading
arrangement only. It never asserts containment the evidence did not report, never adds a Resource
the layout left out, and never places a Resource with no owning `contains` relationship inside a box
to make the drawing tidy.

One fact earns one encoding. Once a box states a Resource's distance by position, the drawing does
not also fade it, because a second encoding of the same fact costs legibility without adding meaning
and lands hardest on the Resources nesting exists to reveal. Emphasis by distance is kept where
position says nothing, which is outside every box.

A management scope becomes a box only when it is the selected Resource. Nesting begins at the
selected Resource and follows what it contains, so a scope that merely holds it stays an ordinary
relationship. The ontology already separates the two: `azure.resource-group-contains-resource` is a
distinct mapping from `kubernetes.namespace-contains-resource` and `azure.vnet-contains-subnet`, and
it accounts for 46 of 190 containment relationships in a measured subscription. Scope membership
states where a Resource is billed and administered rather than what it runs inside, and a box that
enclosed the selected Resource would make the subject of the view an occupant of its own context.
Selecting the scope reverses that: the question is then what the scope holds, and its membership is
the answer.

An absent state is reported as unreported rather than as unobserved. Most Kubernetes ResourceClasses
are inventoried without a projected state, so naming that absence an observation would assert a
check that never ran and imply the state is missing in the cluster. The same holds for a record
field a ResourceClass never carries, such as an Azure location on a Kubernetes workload. Reporting
absence is only truthful when it names the right absence.

When a relationship cannot be placed, the recovery has to satisfy the rule that rejected it. Some
relationships are drawn between levels and some, such as a scale set interface and the virtual
machine it serves, are drawn on the same level. A recovery that always added the missing occurrence
one level to the right could never satisfy the same-level rule, and the graph refused to draw rather
than draw a false direction.

A relationship a box carries is still a relationship the drawing shows. Counting only the lines made
the graph report less coverage than it presents once nesting removed them, which understates the
evidence an operator is looking at just as surely as overstating it would.

## Migration and rollout

1. Add the structural declarations, loaders, and validators without changing the visible query
   path.
2. Add ordered typed-path execution and taxonomy closure behind read-only exact-release functions.
3. Shadow-compare existing one-hop traversal, impact, network, and classification results.
4. Add LinkType roles and traits through compatible declaration revisions. Preserve every prior
   release for replay.
5. Expose limitation families and semantic views through additive Operator and Console contracts.
6. Promote only after focused competency, replay, bilingual, and no-authority checks pass.

A direction, endpoint, cardinality, or persisted-identity correction still requires a LinkType
major version or explicit graph migration. No rollout rewrites historical context snapshots.
The query vocabulary in `rule-catalog/vocabulary/inventory-query-language.yaml` includes Korean and
English security-issue and state-inspection terms. It changes no ontology identity or authority.

### Catalog synchronization

PostgreSQL holds projections of the repository catalogs, and Core keeps them equal to the release it
was shipped with. On every start,
[catalog_sync.rs](../../../services_rs/core-control-plane/src/catalog_sync.rs) builds all projections,
hashes the result, and compares it with the `catalog-sync:repository` row in `state_kv`:

- **Equal digest, matching rows:** nothing is written.
- **Different digest, unfinished run, or missing rows:** all projections, ontology types, workflow
  definitions, `Rule` nodes, and search documents are written again. Every write is an upsert or an
  atomic replacement, so an interrupted run is repaired by the next one.
- **No catalog files:** the run stops before it writes, so good projections are never emptied.

One PostgreSQL advisory lock allows one writer at a time. `Rule` nodes of removed rules are deleted
only when every curated rule file loaded. The Core that starts last decides the stored release, so a
rollback restores the older catalog. ObjectTypes and LinkTypes that left the catalog stay, because
stored rows can still refer to them.

Observed Resources and links are pinned to the synchronized release: the version comes from
`ontology_object_type` or `ontology_link_type`, never from rows written earlier. Each inventory cycle
compares observed links with stored ones and adds missing links or corrects a wrong LinkType version,
even when no resource changed. A failed link write marks the cycle `partial` with the reason
`inventory_links_incomplete`.

### Links between Azure resources

Two producers read the Azure properties of the deep inventory cycle. The fast cycle carries no
properties, so it writes only `contains` links.

- **Built-in extractor:** network, disk, identity, and hosting references that rule evaluation
  relies on, and the backends to which a load balancer or application gateway sends inbound traffic.
  It owns every pair of resources that it links.
- **Reviewed mappings:** `rule-catalog/vocabulary/provider-relationship-mappings/azure-arg-v1.yaml`
  adds the pairs that the extractor doesn't read, such as a role assignment and the managed
  identity or the resource with its own identity that holds it, a container app and its registry, or an environment variable that names a
  Key Vault. `contains` and Kubernetes mappings aren't read here.

A resource whose ID names a parent, such as a VM extension or a DNS zone link, starts its `contains`
link at that parent when the parent is observed or stored. Otherwise the resource group holds it. The
next deep cycle removes the link from the group after the parent is known.

A mapping can resolve a name, such as a sign-in server or a principal ID, instead of a resource ID.
It does so only within one complete generation and only when exactly one resource carries that
name. Environment values are compared in memory, and a link never carries one. A mapped link keeps the
`mapping_id` in its properties. It carries no verification receipt.

A stored resource keeps the names of its settings, but not every value. Values of environment variables
and app settings, passwords, keys, connection strings, and credentials in commands or addresses are
stored as `[hidden]`. The same applies to what the chat reads live from Azure. Observations that were
recorded before this rule keep their content, because the journal is append-only.

An environment variable can also name a database server or another app by its address, which gives a
`depends_on` link. A container app answers to its short name only inside its own environment, so the
short name counts only there, and only when the value has a scheme or a port or the variable is
called a host, address, or URL. An address that exists only in a secret isn't read, so that link
stays unknown. Front Door origins aren't in Resource Graph. They are read through Azure Resource
Manager and give `routes_to` links, and a disabled origin gives none.

A deep cycle also removes `attached_to`, `authorization_targets`, `depends_on`, `emits_to`,
`peered_with`, and `routes_to` links that the resources no longer show, and closes their history:

- **Complete generation:** the properties of both resources were read and neither shows the link.
- **Any deep cycle:** a changed resource removes its own extractor links. In an incomplete
  generation, mapped links are neither added nor removed.

A resource that is out of sight therefore keeps its links until inventory deletes the resource.

Each cycle also links every Resource to its ResourceType with `resource_classified_as`, so a rule
reaches the resources to which its type applies.

### Deleted resources

The fast ARM listing shows a deletion within one cycle. Azure Resource Graph can still return the
resource minutes later, so
[deletions.rs](../../../services_rs/core-control-plane/src/azure_inventory_observer/deletions.rs)
remembers each deletion for 30 minutes and ignores the late answer. Child resources and stored
findings are deleted with their resource.

When most resources of a scope disappear at once, the cause can be a lost permission. The guard then
keeps the rows, reports the cycle as `partial`, and deletes them only after 10 minutes in which the
identity could read the whole scope and the resources stayed away. A resource group that Azure
reports as not found counts as read, so a scan that is limited to groups continues without it.

### Rule evaluation and findings

A Rego policy receives the parameters of its catalog rule, so a changed threshold or tag name changes
the verdict without a policy change. A result that a policy can't decide counts as abstained, never
as compliant. An evaluation that read only part of the resources says so.

A finding closes when the latest evaluation finds the resource compliant. A finding from an attack
path or a code scan closes when a complete newer reading no longer shows it. A failed or partial
reading closes nothing.

### Causal evidence in the graph

The temporal causal worker compares five-minute telemetry of a resource and of its run-time
dependencies. Each pair with a conclusion becomes a `CausalHypothesis`. The measurement becomes an
`EvidenceArtifact` that points to it with `evidence_supports_hypothesis` or
`evidence_refutes_hypothesis`, and to the resource with `evidence_concerns_resource`. Each pass
replaces the previous results in one transaction, so a relation that is no longer found leaves the
graph. The result is a statistical hint. It opens no alert and starts no action.

### Direction of change impact

The change impact panel and the Assurance Twin of the console answer what a change can break. They
follow a stored link only in the direction in which a failure spreads:

| Link | A change of | Affects |
|------|-------------|---------|
| `contains` | the container | its content, never the reverse |
| `depends_on`, `attached_to`, `routes_to`, `emits_to`, `runtime_calls`, workload hosting | the `to` end | the `from` end, which uses it |
| `peered_with`, Kubernetes Service selection and endpoints | either end | the other end |
| `routes_to` of a load balancer, application gateway, or ingress | the `from` end as well | the destination it serves |
| `attached_to` of a private endpoint | the endpoint as well | the service behind it, not its subnet |
| `attached_to` of a role assignment | the assignment | the identity, not the reverse |

A shared registry, workspace, or subnet therefore doesn't connect the unrelated resources that use
it. Links that carry evidence, classification, or authorization scope don't spread impact. The rules
are in [impact_direction.rs](../../../crates/core/fdai-domain-core/src/impact_direction.rs) and
[blast_radius.rs](../../../console_rs/src/repos/governance/blast_radius.rs).

### Direction of attack paths

The subscription security view answers what an attacker can reach inside a subscription, and from one
subscription in another. It follows a stored link only in the direction that gives access:

| Link | Attack step |
|------|-------------|
| `attached_to` a public IP | from the IP to the resource. A NAT gateway gives no step, because it only sends. A load balancer or application gateway with a public address is an entry point itself; one with private addresses only is none |
| a VM and its network interface | from the interface to the VM |
| `routes_to` from a load balancer | to its backend |
| a workload and its managed identity | from the workload to the identity, only when the workload runs code. A gateway or a storage account uses its identity for its own service only |
| `attached_to` of a role assignment | from the identity, or the resource with its own identity, to the assignment |
| a role assignment and its scope | to each sensitive resource in the scope whose data or keys its permissions open. The right to assign roles leads to the scope itself |
| a key vault without role-based access | from each identity that an access policy lets read secrets or use keys, to the vault. Roles on the data of such a vault open nothing |
| a subnet, or `contains` from a resource group or subscription | none, because sharing one gives no access |
| `contains` from a container registry | none, because reaching a registry gives no control over its build tasks |
| any other link | from the resource that holds the reference to the resource it names |

A network security group that lets no internet address in ends the path before the interface. When its
rules aren't known, the path stays open. When neither the interface nor its subnet has a group, a Basic
address leaves the path open and a Standard address closes it, because Azure does the same. A role assignment whose permissions the inventory
hasn't read opens nothing, and an assignment that opens more than 10 resources names only 10 of them.
The view shows how many assignments each case has. An assignment on a management group or the tenant is
stored once in each subscription that inherits it, and covers that whole subscription. The rules are in
[shield_attack_steps.rs](../../../console_rs/src/repos/governance/shield_attack_steps.rs).

A path can also start at a service that accepts connections from any internet address. The stored
settings decide this for storage accounts, key vaults, AI services, container registries, Cosmos DB, AKS,
container apps, web apps, and function apps. A service counts as closed when it turns public network
access off, denies by default, or allows only listed addresses. A web app with a private endpoint is closed
too, unless it turns public access on itself. Open network access to a store is a high
finding, because a caller still has to sign in. Storage that also allows anonymous blobs is critical. The rules are in
[public_exposure.rs](../../../console_rs/src/repos/governance/public_exposure.rs).

A path into another subscription breaks the attack path rules in both. The right to assign roles in a scope
counts as access to every store in it.

The view can't tell these cases, because the inventory doesn't have the settings:

- The firewall rules of a database server are separate resources that aren't collected, so an enabled
  server is no entry point.
- Azure Resource Graph leaves out the access rules of web apps, so a limited app looks open.
- A resource whose settings exceed 64 KiB is stored without them, so a very large security group counts
  as unknown.

## Causal mechanism catalog

The reviewed catalog at `rule-catalog/vocabulary/causal-mechanisms.yaml` declares eight mechanisms: deployment, identity change, network rule change, quota exhaustion, scale-in, setting drift, TLS certificate expiry, and upstream dependency saturation. Each requires repeated samples, a reverse-direction check, and a confounder check, and names at least two refutation reads. A mechanism grades above association only when every named read is run or reported missing and none refutes it. Declaring a mechanism adds no ObjectType, no LinkType, and no authority.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/ontology-structural-model.md) |
| Declaration kinds, direction, state, and context | [Operating Ontology Metamodel](operating-ontology-metamodel.md) |
| Domain objects, relationships, identity, and time | [FDAI Operating Ontology](operating-ontology.md) |
| Interfaces, ObjectSets, functions, and exact releases | [Ontology Safety Infrastructure](operating-ontology-platform.md) |
| Continuous graph freshness and completeness | [Continuous Operational Instance Graph](continuous-operational-instance-graph.md) |
| Verified query coverage and cutover | [Ontology Query Coverage Implementation Plan](../interfaces/ontology-query-coverage-implementation-plan.md) |
| Shared Workflow validation contracts | [Process Automation](../decisioning/process-automation.md#71-shared-validation-owner-design) |
