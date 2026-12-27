---
title: Ontology-Grounded FinOps Package Architecture
---

# Ontology-Grounded FinOps Package Architecture

This document defines the independently built `fdai-cost-governance` distribution while preserving FDAI's operating ontology and fixed 15-agent ownership of autonomous operation. Packaging transfers replaceable domain code and assets, not control-plane or Core authority. Catalog-validated ObjectType authority/freshness metadata grants no Cost Governance activation, observation, recommendation, publication, or action authority.

> **Scope:** This design owns package boundaries, the ontology profile, agent responsibility,
> atomic registration, compatibility, and rollback. Delivery waves and acceptance evidence belong
> to the [FinOps Package Delivery Plan](../fork-and-sequencing/finops-package-delivery-plan.md).
> Detailed ontology traversal, all 15 agent responsibilities, and autonomous recovery belong to
> [FinOps Autonomous Operations](finops-autonomous-operations.md).
> Subscription analysis, service-family sizing profiles, and the Cost Governance workspace belong
> to [FinOps Resource Efficiency and SKU Decisions](finops-resource-efficiency.md).
>
> **Status (2026-12-27):** Design only. The package that this document describes was built in Python
> and removed on 2026-12-08. In Rust, [`extensions_rs/cost-governance/`](../../../extensions_rs/cost-governance)
> is a placeholder with a service descriptor and an empty router. No code installs, enables, or loads
> a package. Base FDAI has its own cost functions: Core reads daily costs from Azure Cost Management
> ([`cost_collection.rs`](../../../services_rs/core-control-plane/src/cost_collection.rs)), Njord
> reports cost anomalies, and Core estimates the monthly cost of a change from public list prices
> ([`cost.rs`](../../../crates/core/fdai-agents/src/cost.rs)).

## Design at a glance

FDAI packages Cost Governance as one exact-release vertical profile: reviewed code, declarative
assets, ontology references, bounded query profiles, and provider requirements installed into an
image. The profile lets agents share the same resource identity, service topology, objectives,
evidence cutoff, candidate options, expected effects, and outcome settlement. A new
`VerticalPackageBundle` validates that complete profile before returning an immutable runtime
candidate.

The ontology constrains meaning but grants no authority. The 15 agents remain the active control
plane, and every state transition stays on their schema-checked event topics. Most cases should
close autonomously through deterministic evidence recovery, option filtering, execution,
independent observation, and learning. Human approval remains for policy-mandated actions,
irreversible effects, unresolved ambiguity, or risk outside standing authorization.

## Current baseline

| Area | Current evidence | Packaging implication |
|------|------------------|-----------------------|
| FinOps guardrails | The Python guardrails were removed | Pure domain logic belongs in the package and needs neither the control loop nor the agents. |
| Shared image inputs | Root `Cargo.lock`, service-owned and benchmark Dockerfiles, and focused service-image and OPA pin parity checks | A generic evidence asset copied by both Core image profiles, including the reviewed provider-schema catalog, selects both profiles for PR packaging checks without adding a dependency, activation path, or ownership to `fdai-cost-governance`. Shared lock changes select all affected images; candidate publication builds only explicitly selected images. The parity check keeps reviewed OPA transitive-module overrides aligned across image profiles. The reviewed `golang.org/x/crypto` override is `v0.57.0`, and each Docker build asserts that exact module version before publication. Core bootstrap import validation runs only after the runtime image contains its required config and rule-catalog assets. Both supported Core image profiles pin and check the Git client and reviewed bootstrap catalog required by the provider-schema evidence Job. Those runtime prerequisites remain Core-owned and do not become Cost Governance package inputs. |
| Cost estimation | [`cost.rs`](../../../crates/core/fdai-agents/src/cost.rs) computes the monthly cost of a change from public list prices | The estimate stays in Core; a package can provide a more exact estimator. |
| Cost screens | The Console reads the stored cost records directly | Access authority stays outside the optional package. |
| Cost anomaly advice | Njord compares cost samples with a baseline and publishes `object.cost-anomaly` | Njord owns only `CostAnomaly`, not `Budget`. Its fixed role stays in Core, while replaceable detection logic moves behind a typed binding. |
| Capacity graduation advice | Freyr combines complete capacity evidence with current Njord cost evidence through a versioned provider-neutral policy | Graduation remains a shadow recommendation judged by Forseti. It cannot dispatch a topology change without a separately reviewed ActionType. |
| Operating ontology | `CostObjective`, service and workload topology, decision lineage, and exact-release query infrastructure | The package must bind existing kernel declarations and package-owned profiles to one ontology release instead of creating parallel FinOps models. |
| Agent organization | `PANTHEON_SPECS` fixes all 15 identities, owned objects, and topics | The package supplies behavior to existing owners and cannot add an agent, repoint ownership, or create direct calls. |
| Catalog assets | Cost-category rules under `rule-catalog/catalog/` and `cost-aware-remediation.yaml` | The migration must preserve stable ids and decide whether each generic asset stays in the base catalog or moves into the package. CI serializes schema-mutating lifecycle tests and a forward service migration restores the root-owned T2 lookup index. Non-cost Rules, such as the `network.nsg.*` exposure Rules, stay in the base catalog and aren't package assets. |
| Vertical registration | `VerticalRegistry` validates inert, shadow-first descriptors | Registration is a useful prerequisite, but it is not a package loader or runtime orchestrator. |
| Extension lifecycle | `CapabilityBundle`, `ExtensionPackage`, and `ExtensionManager` support disabled-first capability activation | Trust and digest checks can be reused, but the capability contract is intentionally too narrow for a complete operational vertical. |

## Architecture decisions

### Treat the ontology profile as the package contract

The package does not introduce a second cost object model. Its semantic profile references the
active ontology release and uses the existing operational spine:

- `BusinessService -> Workload -> Resource` identifies impact scope through reviewed links.
- `service_has_cost_objective`, `service_has_service_objective`,
  `service_has_recovery_objective`, and `service_has_architecture_constraint` bind the target to
  intent that is effective at the decision cutoff.
- `DecisionCase -> ActionOption -> ExpectedEffect -> ActionRun -> ObservedOutcome` preserves the
  considered alternatives, predicted effect, selected execution, and independently observed
  result.
- Typed state facts distinguish observed, derived, desired, and execution lanes. Effective time,
  freshness, completeness, conflicts, provenance, and source authority remain replay inputs.

Package-owned query profiles select bounded ObjectSets and evidence functions. They return an
immutable context snapshot pinned to the exact release, profile version, principal, purpose, and
cutoff. Missing service mapping, stale topology, conflicting objectives, incomplete evidence, or
an unverified link can only lower autonomy. The graph never becomes a coordination store, policy
engine, approval record, or execution surface.

For a reviewed ontology release change, use the [release-derived pin generator](https://github.com/dotnetpower/fdai/blob/68d2b06b9568f35a92428a00fd1daf81e3261053/_archive/python/scripts/catalog/refresh-release-derived-pins.py) under the [check-by-default, review-gated write workflow](../rules-and-detection/rule-semantic-retrieval.md#source-only-release-refresh).
Preserve the reviewed declaration set while rebinding every semantic-profile declaration to its exact active ref. Refresh the exact release and canonical profile digest, packaged profile-byte SHA-256, asset manifest reference, and W6 source inventory's `package_manifest_sha256` together with all 16 F1-F8 fixture references. Re-evaluate the unchanged expected outcomes for eight positive and eight negative cases; retain the deliberately foreign release in the F6 mixed-release negative case.
This source-only refresh does not qualify W7 live evidence or change enablement, data access, mode, or promotion. Earlier live receipts remain bound to their original release. Adding alert ActionTypes or `governance.promote-typed-selection-read`, or moving alert actions to provider-neutral version `1.1.0`, follows this same source-only refresh and cannot activate Cost Governance. A `routes_to@2.0.0` LinkType cardinality change follows it too and grants no package authority. So does a reviewed LinkType semantic trait, such as the `evidence` trait on `sizing_recommendation_targets_resource`, or a new readable ObjectType property, such as `Resource.location`: each changes the active release digest but neither the package's declaration set nor any expected F1-F8 outcome.

### Keep agents active and ownership fixed

The package is useful only when its behavior enters the existing typed choreography. It can provide
detectors, guards, estimators, query profiles, and catalog assets, but the accountable pantheon
agent creates every owned event. Agents communicate through the event bus and immutable context,
not direct calls or shared mutable workflow state.

Autonomous handling follows a bounded recovery order before requesting human review: reacquire a
fresh ontology context, consult an independent evidence source, remove unsafe options, reduce the
target or impact scope, retry a safe-to-retry deterministic step, choose no action, or initiate
rollback. None of these steps may raise the authority ceiling. Var enters only after those paths
cannot resolve the case or when policy requires approval.

### Use an independent image-delivered distribution

The target distribution is `fdai-cost-governance` with
workspace path `extensions_rs/cost-governance/`. The design builds it as its own
wheel and source distribution, like `fdai-code-assurance`.
Its image target retains `service="core-control-plane"`: this adds a distribution profile, not an
independent runtime service, regardless of which other service candidates are registered.

The wheel is included through a reviewed image build or downstream composition. Runtime activation
does not download or import arbitrary code from an uploaded archive. The trusted-artifact record
binds provenance, version, compatibility, and digest to code already approved for that image.

The platform root owns the optional collector and analyzer Jobs directly rather than placing them
inside the shared compute module. Their deployment resolves the existing Container Apps
environment and inventory identity through read-only data sources. This keeps a package-only
Terraform target from inheriting unrelated scheduler, network, database, or runtime dependencies.
The provider-schema Job follows the same root-owned isolation pattern and remains a Core evidence
Job outside the Cost Governance target and activation state. Its protected request explicitly
binds whichever supported image profile the independently deployed Core currently uses, so the Job
and Core use one attested image without making the shared prerequisites package-owned.
The independently owned Core service receives the same distribution image through its ordinary
service plan and apply boundary; neither deployment activates the package.

### Keep CapabilityBundle narrow

`CapabilityBundle` continues to register operator-facing metadata, reasoning tools, and references
to existing `ActionType` or `Workflow` targets. FinOps deterministic guards are not T2 reasoning
tools, and provider bindings such as `CostEstimator` are not tool providers.

Expanding `CapabilityBundle` to carry those objects would mix discovery with domain assembly and
would make a capability activation look like a new execution path. A vertical package therefore
uses a separate contract and may include one ordinary `CapabilityBundle` as a child.

### Keep authority in Core

The package produces evidence, candidates, deterministic guard decisions, and cost estimates. It
cannot approve, dispatch, execute, verify its own effect, promote itself, or write terminal audit.
The fixed pantheon continues to own every transition described in
[FinOps Autonomous Operations](finops-autonomous-operations.md). Package activation cannot alter
an `AgentSpec`, topic owner, or action lifecycle binding.

### Register one atomic vertical candidate

The composition root validates a complete `VerticalPackageBundle` before changing the active
runtime. Validation covers identity, duplicate ids, asset digests, cross-references, provider
requirements, host compatibility, and shadow-first mode. A failure returns the original immutable
runtime and exposes a bounded startup or activation diagnostic.

No partial state is visible. In particular, FDAI does not activate rules without their referenced
`ActionType`, expose a capability without its target, or bind a cost estimator without the package
descriptor that declares it.

### Separate availability, enablement, and authority

Cost Governance uses three independent axes:

| Axis | Meaning | Initial state |
|------|---------|---------------|
| `available` | The reviewed wheel, compatible manifest, assets, and required provider bindings are present. | Derived at startup. |
| `enabled` | An operator selected the package for this deployment. | `false` after installation. |
| `mode` | Individual rules and actions are observation-only or eligible for enforcement. | `shadow` for every new action. |

Enabling the package cannot promote an action. Promotion remains per-`ActionType`, evidence-based,
and reversible through the authoritative promotion registry.
The shared Operator promotion-gate projection joins each catalog row to that registry for display;
an absent durable row renders `shadow` and does not change package availability or enablement.

## Target package layout

| Path | Responsibility |
|------|----------------|
| `extensions_rs/cost-governance/Cargo.toml` | Independent `fdai-cost-governance` distribution and Core dependency. |
| `extensions_rs/cost-governance/src/` | Bundle builder, candidates, guards, anomaly logic, semantic profile, and provider adapters. |
| `extensions_rs/cost-governance/assets/` | Digest-bound manifest, query profiles, rules, ActionTypes, workflows, and policies. |
| `tests/` | Asset, bundle, ontology compatibility, guard, candidate, and estimator contracts. |

`resources/manifest.json` records stable ids, package-relative paths, content digests, and schema
versions. Package code loads resources through package-resource APIs rather than repository-relative
paths, so the wheel and source checkout behave the same way.
The semantic profile pins the active ontology release digest. Adding a Core ActionType, such as
`governance.override-promote-action-type`, therefore refreshes that digest, the manifest entry, and
the F1-F8 fixture identities through the official generators without changing any package asset.

## Ownership boundary

| Stays in Core | Moves to the package | Remains deployment-owned |
|---------------|----------------------|--------------------------|
| Fixed agent roles and event ownership | FinOps candidate and guard models | Package enabled state |
| `VerticalRegistry` and package contracts | Rolling-baseline cost anomaly implementation | Provider credentials and endpoints |
| `CostEstimator` and other provider Protocols | Concrete pricing estimator adapters | Tenant scope and resource mappings |
| Rule, policy, ActionType, and Workflow schemas | Package-owned generic catalog assets | Budget values and organization policy |
| Control loop, risk gate, approval, executor, recovery, audit | Asset loader and bundle builder | Per-action promotion state |
| Trusted artifact verification | Read-only Cost Governance projections | Network and identity bindings |

Generic rules that are useful without the optional package can remain in the base catalog. Assets
that require package code or provider bindings move into the wheel. The delivery plan requires an
explicit inventory and one owner for every existing cost asset; duplicate ownership is not allowed.

## Dependency direction

![Dependency direction. The main stages are Deployment composition, fdai-cost-governance, fdai-core-control-plane, fdai-service-contracts, Event bus, Isolated Executor.](../../diagrams/generated/fdai-roadmap-architecture-finops-package-architecture-01.en.svg)

Core never uses the package crate directly. The installed distribution registers its deterministic
advisory factory through a package-neutral provider seam.
Bootstrap requires exactly one callable implementation of the typed advisory port. This direction
keeps the base FDAI image usable when the optional package is absent.

The shared service-contract export, Operator composition root, and Console message catalogs remain
multi-capability host seams. Adding an independent capability such as Azure Monitor ingestion or
background-task projection does not register Cost Governance behavior. Cost Governance activates only from
its reviewed package manifest, exact bundle, provider requirements, and deployment gate.
[Alert noise governance](../operations/alert-noise-governance.md) likewise uses separate scoped
requests, preference contracts, and a signed result bridge in this host. Its shadow-first bindings cannot
activate Cost Governance, grant cost-data access, publish Njord-owned records, or promote the package.
The shared static catalog guard can register another route-local English catalog without adding
Cost Governance behavior or activating the optional package.
The Browser evidence v2 read route and its route-local catalog are likewise host-owned. They do
not import package providers or change Cost Governance routes, data, activation, or authority.
The same host authenticator may pass a bounded verified username to the IAM display projection.
That display-only value does not enter Cost Governance identity, activation, disclosure, or
package authority.
The aggregate Operator route assembly may decorate the stewardship read with ownership identity
evidence. Every Cost Governance operation passes through that decorator unchanged.
Ownership-only catalog labels and shell scroll recovery do not change Cost Governance routes,
activation, disclosure, or package authority.
The Operator semantic stream fallback also remains a host seam: it preserves
`ConversationAssuranceReader` before the raw PostgreSQL adapter without changing Cost Governance
availability, enablement, or package ownership.
The shared ontology invalidation stream similarly admits `Last-Event-ID` only for authenticated
read replay. It registers no Cost Governance route and widens no package data access.
The shared analyzer coverage, operational-activity snapshot, and Impact Scope relationship-evidence
bindings are also host capabilities. Their routes, replay cursors, and source-state readers neither
activate the optional package nor enter its data, review, promotion, or execution authority.
The service-owned incident email preview remains another shared Operator host seam. It reads
packaged synthetic notification HTML only; it registers no Cost Governance route, does not enable
the optional package, and exposes no package data or authority.
Initial PostgreSQL credential bootstrap is also platform-owned; the package cannot generate,
read, expose, or rotate that credential.
Core Pantheon bootstrap reads the persisted package activation through the package-neutral store.
When the reviewed distribution is installed and enabled, composition binds its deterministic
advisory provider to Njord before the existing event-bus subscriptions start. It also restores at
most 1,000 retained, complete USD observations for the active ontology release in chronological
order. This restart hydration rebuilds the provider baseline and Njord's conversational evidence
without republishing historical findings. A missing package, disabled activation, or provider
mismatch keeps the binding disabled or blocks inconsistent startup; it never creates a direct agent
call or changes action authority.
The shared Pantheon conversation entry point forwards the validated operator locale into Njord's
per-turn prompt composition. Locale affects presentation only; it cannot activate the package or
change advisory facts or action authority.
Broad Njord responses expose scope counts only. A scope identity appears in facts or prose only
when the authenticated question names that exact scope.
Broad Freyr responses likewise expose resource counts only. A resource identity appears in facts
or prose only when the authenticated question names that exact resource.
Only authoritative USD observations enter the `amount_usd` specialist ingress. Other source
currencies remain available to disclosure-filtered analytics but do not enter Njord advisory
baselines without an authoritative conversion.
The root test harness can import the independent deployment CLI from its source path, but the CLI
remains outside the uv workspace and does not become part of Cost Governance package composition.

## Target package contracts

The contracts below are accepted design targets and do not exist in source yet. W2 in the delivery
plan owns their implementation and focused validation. `VerticalDescriptor` remains the small
identity and enablement record; ontology and asset fields belong only to the separate package
manifest.

### VerticalPackageManifest

The manifest extends trusted extension identity without duplicating execution policy.

| Field | Contract |
|-------|----------|
| `extension` | Existing `ExtensionManifest` with package id, version, archive digest, source, and host range. |
| `vertical_id` | Stable `cost-governance` identity matching the `VerticalDescriptor`. |
| `asset_manifest_sha256` | Digest of the canonical package-resource manifest. |
| `ontology_release_range` | Compatible host ontology release range; activation resolves one exact release digest. |
| `semantic_profile_sha256` | Digest of query profiles and exact declaration or function references used by the package. |
| `required_provider_bindings` | Stable Protocol binding names that must be supplied before activation. |
| `capability_ids` | Exact ids in the nested `CapabilityBundle`; must match the extension manifest. |

### VerticalPackageBundle

The immutable bundle contains only reviewed, startup-validatable objects:

- one shadow-first `VerticalDescriptor`;
- one `VerticalPackageManifest`;
- one semantic profile resolved against an exact active ontology release;
- parsed and schema-validated rules, policies, `ActionType` records, and workflows;
- deterministic candidate and guard provider registrations;
- declared provider requirements, not credentials;
- an optional nested `CapabilityBundle` for discovery and existing target references.

The bundle does not contain an executor, approval implementation, role remapping, mutable state, or
live secrets.

### Activation pipeline

1. The image composition imports the reviewed package code.
2. The trusted-artifact installer verifies publisher trust, archive digest, and host compatibility.
3. The package loader verifies its resource manifest and parses every declarative asset.
4. The vertical runtime validates ids, schemas, cross-references, duplicate ownership, and required
   provider bindings.
5. The extension is recorded as disabled.
6. An authorized enable request rebuilds a candidate runtime from the immutable base and enabled
   packages.
7. The candidate runtime is published atomically only when every validation succeeds.
8. Rules and actions remain in shadow mode until their separate promotion evidence passes.

Settings exposes the installed package's availability, enablement, version, and bounded failure
reasons even while the workspace is disabled. An Owner can change only `enabled` through an
exact-revision database function. The function updates the manager-derived activation row and
appends a retained lifecycle receipt in one transaction. It cannot install an absent package, make
an unavailable package available, grant cost-data access, or promote an action.
After authentication and cost-data access succeed, `GET /cost-governance/availability` returns
HTTP 200 with typed availability and enablement state even when the package is unavailable.
Data-bearing Cost Governance surfaces remain HTTP 404 until package activation is valid.
The shared Console transport treats only an explicitly classified source-gate failure as an
unavailable projection. A generic `503` remains an operational error and cannot be used to imply
that Cost Governance is merely unconfigured.
The client coalesces concurrent manifest reads and reuses a successful result for at most 15
seconds. The next source-gated read revalidates expired provenance, so an Operator Service restart
or configuration recovery cannot pin Cost Governance to an earlier unavailable state.
Route-owned decoders load only after their owning read begins, so unrelated Audit, agent-activity, Insights, and Reporting decoders do not enter the initial Cost Governance Console path.
The Cost Governance decoder accepts the complete versioned `CostReadinessReason` vocabulary,
renders each known reason through the English and Korean catalogs, and keeps an unknown reason as a
visible contract error instead of hiding degraded evidence.
Aggregate disclosure can retain a nonzero resource-candidate evidence count while the candidate
surface remains unavailable. The Console must show service-summary mode and the typed reason
without rendering candidate rows or provider identities.
The package exposes one bounded analytics command to the local coordinator and deployed scheduled job. It reuses the validated Cost Management Query path instead of the slow Usage Details list API. One UTC clock governs credential admission, every provider request deadline, and the recorded collection time; production uses current UTC while deterministic tests and replay may inject a fixed clock without changing the deadline. Its durable run receipt and read projection report freshness and per-source readiness. A current partial run, or a failed refresh with a retained current snapshot, emits a degraded-ready loop event while unavailable facets and the failed attempt remain explicit; a missing or stale snapshot remains unready. Operator HTTP surface selection compares exact canonical enum values and never interprets natural language. Neither path enables the package, creates a case, or grants approval, execution, or promotion authority.
The explicit Sample path selects separate `synthetic-preview` records for cost, `optimization_case`, and `outcome` screens. These records exercise presentation only; they do not prove effect settlement or change package activation, cost-data access, or Live source state. The Console may sum complete `effect_verified` Sample amounts and compare them with Sample recommendation savings, but it keeps intermediate settlement, SLO regression, and unit-economics values unavailable. A Live projection containing only retained cost observations may expose its disclosed cost basis and record count on later-stage screens; those values remain observation evidence and cannot become a case, recommendation, saving, or settlement.
Entry-bundle measurements bind to the exact Console and upstream revisions. A rebase or integration
that changes those inputs requires a fresh measurement before the size evidence is reused.

Install, upgrade, and rollback use a separate protected workflow on the private deployment runner.
The workflow verifies protected `main`, required CI, the exact release source, the signed image
digest, and the deployed Cost Governance jobs before it calls the lifecycle function. It rebuilds
the exact release wheel in lockfile-frozen mode through the pinned package toolchain. An unsupported
build invocation, lock drift, or ambiguous wheel output fails before Azure authentication or
lifecycle state mutation. Every
successful receipt includes a canonical digest of all request inputs. Reusing a request id with a
different operation, artifact, source revision, runtime configuration, actor, desired enablement,
or expected revision is an idempotency conflict. An exact retry returns the original receipt rather
than relabeling the current activation state.

The scheduled observation export reads the development platform database, which subscription
governance stops outside working hours. Before it resolves the active pin, the export opens the same
bounded database power window as drift detection: it claims and starts a Stopped server, waits until
Ready, and stops it again only when its own claim records that it started it. A shared concurrency
group keeps drift detection and the export from stopping the server under each other.

The export retains a source batch only when its bounded window, clipped to the active release's
effective time, contains retained and unpurged cost disclosure audit coverage and at least one
complete shadow action lineage of risk decision, intent, terminal audit, and outcome. Otherwise it
reports no complete observations, skips source attestation, upload, and import, and still attests a
review-only result whose targets stay blocked. It never synthesizes an episode, so an empty window
cannot advance the sample count.

Independent promotion reviews use a separate Core-owned append-only store and protected workflow.
The workflow verifies the final attested campaign result, recomputes readiness with the exact
active package release, and re-reads the active pin before it records one target. Every review
binds the common campaign artifact digest, the target-specific report digest, authenticated
reviewer identity, decision, rationale, evidence references, and review time. The record fixes
approval, execution, and promotion authority to `false`; it cannot change package enablement or an
`ActionType` or `Workflow` mode.
The authenticated reviewer must differ, case-insensitively, from both the original and rerun actors
of the attested campaign workflow. An exact request replay is idempotent only while the stored
payload and every normalized column remain identical. Server-generated review and retention
timestamps are not request inputs; a replay with the same retention duration returns the original
timestamped receipt.

## Autonomous runtime handoff

The package emits only typed inputs to the existing agent choreography. An allowed package guard
means that a candidate may continue, not that it is authorized. Static rule cost remains
authoritative when declared; estimator failure, stale data, or an ungrounded SKU produces unknown
cost and cannot increase authority. The complete ontology traversal, agent sequence, bounded
recovery order, effect settlement, and learning loop are defined in
[FinOps Autonomous Operations](finops-autonomous-operations.md). The shared `ResponseOutcome` contract separates original authorization from effect verification. W0 fixtures use `abstain` for unknown permission; unverified effects cannot manufacture permission or technical-failure learning labels.

Cost and capacity specialists consume only Huginn-validated timing and identity. They prefer
`occurred_at`, then trusted `ingested_at`, and treat the event-envelope `resource_id` as
authoritative; an attribute copy is accepted only when it matches the envelope. Conflicting
resource identities are rejected with visible behavior evidence. Njord fails closed when no
activation reader is bound, Freyr attaches Njord cost evidence to capacity recommendations only
when it is fresh and correlated to the graduation scope, and each specialist reports its ingress
state and rejection counters in health.

## Compatibility and rollback

The migration uses an overlap period rather than a flag-day import change:

- Core keeps its own cost functions while package consumers move to the package.
- A parity test evaluates the same frozen candidates through both implementations and requires
  identical decisions and reasons before cutover.
- Stable rule, workflow, event, and `ActionType` ids do not change when their files move.
- Disabling the package removes its registrations by rebuilding from the immutable base runtime.
- An incompatible package remains installed but disabled; it does not fall back to a second active
  implementation.
- Rollback selects the previous reviewed package version and rebuilds the runtime. It does not
  replay prior actions.

The Core compatibility facade can be removed only after all production compositions use the new
namespace, N-1 compatibility passes, and rollback evidence proves the previous package version can
be restored without changing audit or event contracts.

Rule-catalog snapshot storage and draft-review delivery remain shared Core platform services. Their
opt-in storage account and rule-watcher settings do not enter the Cost Governance package manifest,
activation state, provider binding, or promotion authority.

## Failure behavior

| Failure | Required result |
|---------|-----------------|
| Wheel absent or incompatible | Package unavailable; base FDAI starts without Cost Governance registrations. |
| Asset digest or schema mismatch | Activation blocked; current runtime unchanged. |
| Missing provider binding | Package unavailable with a bounded reason; no partial rules loaded. |
| Ontology release or semantic-profile mismatch | Activation blocked; no query profile or asset is published. |
| Duplicate rule, action, workflow, capability, or vertical id | Activation blocked before publication. |
| Lifecycle release guard cannot evaluate | The transaction rolls back; the activation revision and current pin stay unchanged, and no success receipt is created. |
| Azure Cost Management returns `429` | Retry the read once only when the provider supplies a valid retry delay that fits the request deadline; otherwise fail before storing observations. |
| Cost row contains a numeric zero | Preserve zero as a valid measured fact; only an absent, `null`, or blank required field is missing. |
| Provider service-label casing differs from the deployment allowlist | Strip and case-fold the provider label before matching it to the canonical allowlist; a genuinely unknown service still fails before any cursor write. |
| Cost observation stale or incomplete | Detector holds the result or emits explicit unknown evidence. |
| Estimator timeout or unsupported SKU | Cost remains unknown and cannot raise authority. |
| Package disabled during work | New candidates stop; accepted work follows the existing idempotent lifecycle to a terminal audit result. |
| Effect cannot be independently observed | Operational success remains unverified and follows the existing hold or recovery path. |

## Non-goals

- Adding, removing, or renaming an agent.
- Letting a package replace Forseti, Var, Thor, Heimdall, Vidar, Saga, or Odin.
- Downloading and executing arbitrary wheel code at runtime.
- Moving tenant budgets, credentials, endpoints, or promotion state into source control.
- Treating package enablement as permission to enforce actions.
- Implementing non-Azure provider adapters before a separately approved scope exists.

## Related docs

| To learn about | Read |
|----------------|------|
| Subscription analysis and resource-efficiency package behavior | [FinOps Resource Efficiency and SKU Decisions](finops-resource-efficiency.md) |
| Delivery sequence and exit evidence | [FinOps Package Delivery Plan](../fork-and-sequencing/finops-package-delivery-plan.md) |
| Ontology and 15-agent autonomous operation | [FinOps Autonomous Operations](finops-autonomous-operations.md) |
| Implementation state for this design | [FinOps Package Architecture implementation ledger](../../roadmap-implementation/architecture/finops-package-architecture.md) |
| Existing extension trust and capability lifecycle | [Capability Bundle Lifecycle](capability-bundle-lifecycle.md) |
| Current vertical onboarding seam | [Scope Expansion](../fork-and-sequencing/scope-expansion.md#38-vertical-registry-new-domain-onboarding-seam) |
| Cost authority input | [Execution Model](../decisioning/execution-model.md) |
| Fixed agent ownership | [Agent Pantheon](../agents/agent-pantheon.md) |
| Cost image and package pin drift handling | [Developer Workflow Assurance](../deployment/developer-workflow-assurance.md) |
