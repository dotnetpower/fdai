---
title: Project Structure Dependency Injection
---
# Project Structure Dependency Injection

FDAI keeps provider details and customer choices out of its core crates. This document lists the
places where a deployment or a fork can replace something, what stands there today, and which seams
are designed but have no Rust code.

> **A seam grants no authority.** Replacing an adapter, a setting, or a catalog file never gives a
> component the right to approve, execute, or promote a change.

## Design at a glance

| Seam | Selected by | Used at runtime today |
|------|-------------|-----------------------|
| Trait | Rust code that composes the service | Partly. See [Shared port traits](#shared-port-traits) and [Traits inside a service](#traits-inside-a-service). |
| State object | Settings and environment variables | Yes, in every service. |
| Catalog and policy file | The files in the release | Yes. |
| Infrastructure variable | Terraform input | Yes. |
| Extension crate | Cargo dependency | No. |

## Customization via Dependency Injection

There is no shared container object and no plug-in loader. Each service composes its concrete objects
in its own `main.rs`, usually through a constructor named `from_env`. Three rules apply:

- **Core crates stay pure.** `fdai-agents` and `fdai-domain-core` receive data and return decisions. The
  service around them does the I/O.
- **A missing dependency is visible.** A constructor returns nothing, or a state that reports
  `unavailable`. It never returns a fake result.
- **A new provider is a new adapter crate or module.** It doesn't add a condition to a core crate.

### Injectable Seams

#### Shared port traits

[`fdai-ports`](../../../crates/ports/fdai-ports) declares six provider-neutral traits:

| Trait | Contract | Implementation |
|-------|----------|----------------|
| `TransactionalOutboxPort` | Stage one event for each idempotency key. | `CasOutboxAdapter` in `fdai-adapter-postgres` |
| `EventBusConsumerPort` | Commit an offset only after the outbox write. | `ManualCommitKafkaAdapter` in `fdai-adapter-kafka` |
| `KeylessCloudPort` | Report whether the cloud adapter uses a managed identity. | `KeylessAzureAdapter` in `fdai-adapter-cloud` |
| `TemporalCausalStorePort` | Build topology and telemetry queries with an evidence cutoff. | `PgTemporalCausalAdapter` in `fdai-adapter-postgres` |
| `DeploymentGatePort` | Publish a gate decision to a deployment pipeline. | None |
| `ItsmChangeBridgePort` | Exchange change requests and reviews with a service desk. | None |

> **Current limit:** No service calls these traits. Services use the concrete adapter types, so a
> second provider needs a code change in the service that uses the adapter.

`change_bridges.rs` also holds the rules that a future bridge must follow. An external approval can't
override a denied risk class (`A4`) and can't replace a missing safeguard.

#### Traits inside a service

These traits have a runtime implementation and a test implementation, so the behavior behind them is
tested without a network:

| Trait | Where | Runtime implementation |
|-------|-------|------------------------|
| `Executor` | [`agent_runtime/mod.rs`](../../../services_rs/core-control-plane/src/agent_runtime/mod.rs) | HTTP call to `isolated-executor` for dry runs, changes, and rollbacks. |
| `Prices` | The same file | HTTP call to the public Azure price list. |
| `MandatoryTelemetrySource` | [`telemetry_source.rs`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/telemetry_source.rs) | Azure telemetry reads of the monitoring observer. |
| `AlertSession` | [`alert_intake.rs`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/alert_intake.rs) | Kafka session that receives alerts. |
| `WorkloadExecutor` | [`executor.rs`](../../../lifecycle_rs/agent/src/executor.rs) in the lifecycle agent | Kubernetes API, `kubectl`, or Azure Container Apps. |
| `AzureTokenProvider` | [`azure_auth.rs`](../../../lifecycle_rs/agent/src/azure_auth.rs) in the lifecycle agent | Managed identity. |

Other traits, mostly under `migrated/` in the services, have no implementation and change nothing.

#### Settings, catalogs, and infrastructure

| What to change | Where | Notes |
|----------------|-------|-------|
| Endpoints, channels, and limits | [`runtime-settings-catalog.json`](../../../config/runtime-settings-catalog.json) | Saved in the console or set by the deployment. See the [configuration model](project-structure.md#configuration-model). |
| Rules, action types, and workflows | [`rule-catalog/`](../../../rule-catalog) | Core reads the tree at `FDAI_REPO_ROOT` and synchronizes it at startup. |
| Ontology declarations | [`rule-catalog/vocabulary/`](../../../rule-catalog/vocabulary) | `FDAI_RULE_CATALOG_DIR` can name another catalog. An invalid catalog is refused as a whole. |
| Risk table | [`risk-classification.yaml`](../../../rule-catalog/risk-classification.yaml) | Compiled into the core service, so a change needs a new build. |
| Policies | [`policies/`](../../../policies) | `FDAI_POLICIES_DIR` and `FDAI_OPA_BIN` select the files and the OPA binary. |
| Azure link mappings | [`azure-arg-v1.yaml`](../../../rule-catalog/vocabulary/provider-relationship-mappings/azure-arg-v1.yaml) | Compiled into the inventory observer. |
| Runtime and database | [`infra/variables.tf`](../../../infra/variables.tf) | `compute_kind` is `container_apps` or `aks`. `state_store_kind` is `postgres_flex`, or `postgres_aks` with AKS. `event_bus_kind` has one value today. |

Some files look like seams but aren't read by any Rust code. The `-custom` and `-overrides` directories
under `rule-catalog/` are such files, and so is
[`notifications-matrix.yaml`](../../../config/notifications-matrix.yaml). The security notification
routes are fixed in the core service.

#### Entitlement

Core reads the installation entitlement, checks its signature against the built-in issuer key, and
publishes the result. The executor reads that result again before a typed change and accepts it for at
most five minutes. A missing, expired, or unreadable entitlement withholds the change. See
[Capability Licensing](../fork-and-sequencing/capability-licensing.md).

### Capability Bundles

A capability bundle is a design for shipping an optional capability with its rules, tools, and screens
as one unit. It isn't built in Rust: no code loads, verifies, or enables a bundle at runtime.

Today the four crates in [`extensions_rs/`](../../../extensions_rs) are placeholders. Each one exposes a
service descriptor and an empty router, and no other crate uses them.
[Capability Bundle Lifecycle](capability-bundle-lifecycle.md) owns the design.

## Seams that are designed but not built

The earlier Python implementation had more seams. Python was removed on 2026-12-08, and these seams have
no Rust code. Don't rely on them until a Rust implementation and its tests exist.

| Seam | What exists instead |
|------|---------------------|
| Provider interfaces for secrets, metrics, logs, traces, inventory, and workload identity | Concrete Azure code in `fdai-adapter-cloud` and in the core observers. The contracts are in [CSP Neutrality](csp-neutrality.md). |
| Injected state store and event bus | PostgreSQL, the agent event log, and the Kafka adapter, used directly. |
| Browser evidence capture | A read route over stored metadata. Nothing captures new evidence. |
| Typed external RPC registry | Nothing. |
| Sandbox profiles and execution backends | Nothing. Python tasks run only through `isolated-executor`. |
| Context selection policy and trajectory datasets | Nothing. |
| Self-health exporter sources | Startup readiness and the agent health events of Heimdall. |
| Full-authority development profile | Nothing. A local service has no wider authority. |

When one of these seams is built, it follows the rules above and gets a row in
[Injectable Seams](#injectable-seams) in the same change.

## Related docs

| To learn about | Read |
|----------------|------|
| Parent design | [Project Structure](project-structure.md) |
| Provider-neutral contracts | [CSP Neutrality](csp-neutrality.md) |
| What a downstream fork may change | [Downstream Fork Guide](../fork-and-sequencing/downstream-fork-guide.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/project-structure-dependency-injection.md) |
