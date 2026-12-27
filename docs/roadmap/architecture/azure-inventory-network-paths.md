---
title: Restricted-network Azure inventory
---
# Restricted-network Azure inventory

This document covers what the Azure inventory needs from the network, and what happens when a network rule, a route,
DNS, or a missing right keeps it from reading Azure. The records themselves are in the
[Inventory contract](csp-neutrality.md#5-inventory-contract---resource-graph).

## Design at a glance

A blocked read never looks like an empty subscription. FDAI keeps the last inventory, names the reason of the
failure, and lets actions that depend on the relations between resources wait.

## Implementation status

### Implementation scope

Checked against the Rust code on 2026-12-27.

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Reading Azure and the second way through Azure Resource Manager | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/` | Two of the seven ways in the ladder below are built. |
| Failure reasons | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/outcome.rs` | Only the source, the kind, and the HTTP status are stored. |
| Protection of the last inventory | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/tombstone_guard.rs` | A sudden drop of resources deletes nothing. |
| Actions wait for a fresh inventory | implemented | `services_rs/core-control-plane/src/agent_runtime/agents/safeguards.rs` | The limit is 15 minutes unless the action type sets another one. |
| Network rules of the subnets | implemented | `infra/modules/network/main.tf`; `infra/bootstrap/main.tf` | No Rust test checks them. |
| Certification of the fallback in a sandbox | not-started | `infra/inventory-network-certification/` | The Terraform files exist. The campaign program was Python and is gone. |

### Implementation history

The dated history, including the sandbox runs of the removed Python version, is in the
[implementation ledger](../../roadmap-implementation/architecture/azure-inventory-network-paths.md).

### Remaining work

- [ ] Prove the change from Resource Graph to Azure Resource Manager and back in a restricted network.
- [ ] Decide whether the sandbox gets a Rust program or its Terraform files are removed.

## Isolated certification sandbox

**Not built in the Rust version.** `infra/inventory-network-certification/` describes a separate network, a private
database, and a private store for the result. It touches no part of an existing installation. The program that would
run inside it doesn't exist any more. The earlier plan and its runs are in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/azure-inventory-network-paths.md).

## Required network paths

Test from the subnet and with the identity that Core uses, not from a laptop.

| Purpose | Path | Notes |
|---|---|---|
| Azure Resource Graph and Azure Resource Manager | HTTPS `:443` to the management endpoint: through the service tag `AzureResourceManager`, a firewall, a proxy with a short allow list, or Private Link for resource management | A private endpoint of a data service doesn't help here. |
| Objects in an AKS cluster | HTTPS `:443` to the API of the cluster, or an observer inside the cluster that calls Core | See [AKS Outbound Connector](aks-outbound-connector.md). |
| Sign-in | The identity endpoint of the platform, for example through `AzurePlatformIMDS` | Don't add a secret or open the internet for this. |
| DNS | The DNS of Azure or your own resolver | A name that resolves doesn't prove that the path works. |
| Storing the result | The private path to PostgreSQL | The inventory never goes through a public Console address. |

When two networks share a gateway, create the peering on the side of the gateway first, and check that both sides are
connected.

Terraform adds a network security group to the subnets of virtual machines. The subnets of the gateway, the private
DNS resolver, private endpoints, Container Apps, and PostgreSQL follow the rules of the Azure service that uses them.

## Ordered fallback ladder

| Order | Way | In the Rust version |
|-------|-----|---------------------|
| 1 | Azure Resource Graph from Core | Built |
| 2 | Resource Graph from another job with a network path | Not built |
| 3 | Resource Graph through Private Link | A matter of the network; no own code |
| 4 | Lists from Azure Resource Manager | Built. Core uses them when Resource Graph is forbidden or not registered, and also between two full reads. |
| 5 | Another approved inventory, such as Defender for Cloud | Not built |
| 6 | Changes only | Resource Graph changes and the activity log are read, but they don't replace a full read |
| 7 | A Terraform or deployment export as an expected state | Not built |

The results of two ways are never mixed to fill gaps silently. The lists of Azure Resource Manager contain resources
without most of their relations, so the inventory reports what is missing.

The id of each resource starts with a hash of its subscription. Equal names in two subscriptions stay apart, and the
subscription id isn't visible.

## Failure and freshness policy

- **Named reasons:** for example `forbidden`, `throttled`, `timeout`, `transport`, `provider_not_registered`, and
  `page_cap`. An answer without rows is never used as an error.
- **Sudden drops:** Azure returns fewer rows without an error when a right expires. When nothing is left of a scope,
  or at least half of five or more resources would disappear, FDAI deletes nothing and checks its rights first.
- **Actions wait:** Thor doesn't start a change while the inventory is too old.
- **Separate identities:** the identity that reads isn't the one that changes resources.

Example: a network rule blocks Azure Resource Manager. Every read ends with `transport` or `timeout`. The Console
shows the old inventory with its time, and changes wait until a read succeeds.

## Related docs

| To learn about | Read |
|----------------|------|
| Provider-neutral inventory records and generation rules | [CSP-Neutrality Contracts](csp-neutrality.md#5-inventory-contract---resource-graph) |
| Deployment connectivity checks | [Network Connectivity Matrix](../deployment/network-connectivity-matrix.md) |
| Protected deployment preflight | [Deployment Preflight](../deployment/deployment-preflight.md) |
