---
title: CSP-Neutrality Contracts
---
# CSP-Neutrality Contracts

This document covers which open formats and protocols FDAI prefers at its border to a cloud, so that another cloud
could be added without a rewrite. [Azure is the only target today](../../../.github/copilot-instructions.md#fdai-core-principles-must).

> **Current state (checked 2026-12-27):** the Rust version keeps the idea only in part. The rules, the resource types,
> and the decision code don't name a cloud, but Core contains the Azure readers itself and has no interchangeable
> provider layer. Adding another cloud means writing code, not only settings. The longer design with a provider
> interface per concern is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/csp-neutrality.md).

## Principle

Use one open format for each concern, and keep what is special to a cloud at the edge. Code that decides
(`crates/core/`) contains no network calls. Code that talks to Azure is in `crates/adapters/` and in the observer
modules of `services_rs/core-control-plane/src/`.

| # | Contract | Format | In the Rust version |
|---|----------|--------|---------------------|
| 1 | Event bus | Kafka protocol | Used for alerts from Azure Monitor. Agents use PostgreSQL. |
| 2 | Runtime | OCI images | Container Apps and AKS |
| 3 | Secret | Environment variables | Yes. Key Vault is also called directly for saved settings. |
| 4 | Workload identity | OIDC tokens | Managed identities, no stored keys |
| 5 | Inventory | Own record format | Read from Azure Resource Graph and Azure Resource Manager |
| 6 to 8 | Metrics, logs, traces | None | Core reads Azure Monitor and Log Analytics directly |

## 1. Event Bus Contract - Kafka Wire Protocol

`crates/adapters/fdai-adapter-kafka` is an own small Kafka client. It signs in with an Entra token and needs no
cloud library, so any broker with the Kafka protocol and this kind of sign-in could take the place of Event Hubs.

Only one path uses it: Azure Monitor writes alerts to an event hub, and Core reads them from there
(`mandatory_monitoring_observer/alert_intake.rs`), because Core can't be called from the internet.

- **Delivery:** the position is stored after a batch was handled. An alert can arrive twice, and the second one is
  recognized by its id.
- **Token:** the token is sent only to a host of Event Hubs.
- **Agents:** the events between agents are rows in PostgreSQL (`agent_runtime/store.rs`), not Kafka messages. One
  transaction stores the result of an agent and marks its event as done. An event that keeps failing is kept, and
  people are told.

**Don't** use the native Event Hubs or Service Bus libraries, and don't add Dapr.

## 2. Runtime Contract - OCI Image + Knative-Compatible Manifest

Every service is an OCI image. Terraform starts the images in Azure Container Apps or in AKS
(`infra/runtimes/aks/`). There is no common manifest from which both are made.

- Services answer `/healthz` and `/readyz`.
- Nothing depends on Dapr or on rules of one special web proxy.
- An image is named by its digest in production.

## 3. Secret Contract - Environment / K8s Secret

A service reads a secret from an environment variable. Container Apps fills it from Key Vault, and AKS from a
Kubernetes secret. The name of the variable is the same everywhere.

There is one exception: settings that somebody saves in the Console go through
`crates/adapters/fdai-adapter-cloud/src/key_vault.rs`, which calls Key Vault with the managed identity.

**Don't** commit secrets, not even encrypted ones, and never fall back to a built-in value when a secret is missing.

## 4. Workload Identity Contract - OIDC Token

Each service has its own managed identity and gets short-lived tokens for one receiver. FDAI stores no cloud keys.
The identity that approves is never the one that changes resources
([Security and Identity](security-and-identity.md#execution-identity)).

On another cloud, the same role would belong to IAM roles for service accounts, workload identity federation, or
SPIFFE.

## 5. Inventory Contract - Resource Graph

The inventory is the list of resources and the links between them. Core writes both into PostgreSQL as
`ontology_resource` and `ontology_link`.

- **Neutral records:** a resource has a type from the FDAI vocabulary, and links have names such as `contains`. The
  Azure id is kept only as a property.
- **Reading:** Core reads Azure Resource Graph in pages of 1,000 rows, then resource changes and the activity log
  between two full reads. It waits as long as Azure asks when the limit is reached.
- **Incomplete reads:** when a page is missing or an answer is cut off, nothing is deleted.
- **Vendor text:** tags and names are data and never instructions.
- **Missing cloud layer:** the queries are in `azure_inventory_observer/`. There is no second reader for another cloud.

The Console reads the stored records, never Azure.
See [Network Topology Visualization](../interfaces/network-topology-visualization.md) and
[Continuous Operational Instance Graph](continuous-operational-instance-graph.md).

### Azure inventory under restricted NSG egress

The network paths and the order of the fallback are in
[Restricted-network Azure inventory](azure-inventory-network-paths.md).

## 6. Metric Query Contract - CSP-Neutral Sample Iterator

**Not built.** Core reads Azure metrics and Log Analytics directly. Two rules of the design still apply: no samples is
a valid answer, and an incomplete result never leads to an automatic change.

## 7. Log Query Contract - Structured Log Records

**Not built.** Log queries are KQL texts in the Azure observers.

## 8. Trace Query Contract - Distributed-Trace Spans

**Not built.** The design was one format for a request that passes several services.

## Azure-Phase Realization (Summary)

The table under [Principle](#principle) shows what is used on Azure today.

## Approved Alternative Azure Implementations

| Concern | Used today | Possible later, needs work |
|---------|------------|----------------------------|
| Event bus | Event Hubs through Kafka | Another Kafka broker |
| Runtime | Container Apps or AKS | |
| Database | Azure Database for PostgreSQL | None; the code uses PostgreSQL locks and SQL |
| Secrets | Key Vault | |
| Inventory | Resource Graph, then Azure Resource Manager | Defender for Cloud inventory |

## Non-Azure Path (Additive)

Another cloud needs, in this order: a way to sign in without keys, a reader that writes the same resources and links,
a mapping of its types to the FDAI vocabulary, an executor for its changes, and Terraform files. It starts by watching
only. There is no date for this.

## Anti-Patterns (concise)

- One interface over several native queue services. Their behavior differs too much; use the Kafka protocol.
- Dapr as a layer for portability.
- Event Hubs through its native library.
- Cloud calls in the code that decides.
- A stored key where a managed identity works.

## Related Docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/csp-neutrality.md) |
| The concrete stack that realizes these contracts | [tech-stack.md](tech-stack.md) |
| The Azure resource inventory rendered from the contracts | [deploy-and-onboard.md#azure-resource-inventory-minimum-set](../deployment/deploy-and-onboard.md#azure-resource-inventory-minimum-set) |
| The identity model and secret handling in depth | [security-and-identity.md](security-and-identity.md) |
| The DI seams that expose each contract to the composition root | [project-structure-dependency-injection.md#injectable-seams](project-structure-dependency-injection.md#injectable-seams) |
