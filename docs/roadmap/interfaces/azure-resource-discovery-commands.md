---
title: Azure Resource Discovery Command Coverage
---

# Azure Resource Discovery Command Coverage

This document says how FDAI finds Azure resources, how it limits each read, and what a feature that shows the
operator a matching Azure command would need.

> **Current state (checked 2026-12-27):** Discovery works, and it doesn't use commands. Core reads Azure Resource
> Graph and stores the result, and the Console answers questions from that stored inventory. The command feature is
> **not built**: no Rust code has a discovery intent, a query plan, or a command explanation, and FDAI shows no
> Azure CLI or KQL command to an operator. The Python version of it was removed. Its long design notes and
> measurements are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/azure-resource-discovery-commands.md).

## Design at a glance

| Step | Today |
|------|-------|
| Find | [`azure_inventory_observer`](../../../services_rs/core-control-plane/src/azure_inventory_observer) reads Azure Resource Graph with a read-only identity |
| Name | Each Azure type gets a neutral type from the catalog, or keeps its Azure name |
| Store | Core writes the resources and their links to PostgreSQL |
| Ask | Console chat and pages read PostgreSQL, not Azure |

## What the observer reads

- Subscriptions and resource groups, from `ResourceContainers`.
- Resources, from `Resources`. This includes subnets, which Azure nests inside a virtual network.
- Role assignments, from `AuthorizationResources`.
- Some settings directly from Azure Resource Manager, such as diagnostic settings and role assignments that are
  inherited from a management group.

It doesn't list Microsoft Entra users or applications as resources, and it doesn't read what is inside a service, such
as a blob or the value of a secret. Azure can also hold a type that Resource Graph doesn't index. Such a resource is absent
from FDAI, and FDAI doesn't know that it is absent.

## Limits of one read

- A Resource Graph page holds 1,000 rows, and one query reads at most 128 pages.
- One request covers at most 1,000 subscriptions.
- If Azure says that a result is cut off but gives no way to continue, the read fails. FDAI never treats a part as the
  whole.
- A response has a size limit. A larger body is an error.
- "No match" is a true answer only when the read finished.

### Normalized-record allocation preflight

**Not built as designed.** The design wanted FDAI to compute the size of the stored records before it allocates memory
for them. Rust limits the size of the HTTP response and the number of pages, and has no separate check for the
converted records.

### Durable provider-read admission design review (#2329)

**Not built.** The design wanted every process to share one budget for Azure reads, stored in the database, so that a
restart or a second process can't exceed it.

#### Scoped correction: configured authentication selector continuity

The design tied each reserved read to the identity that was configured when the read was planned. No Rust code
reserves a read, so nothing uses this rule.

#### Shared admission and cooldown

Today each process obeys Azure by itself. When Azure answers with status 429, the observer waits as long as Azure asks
and tries again a fixed number of times. Another process doesn't learn about that wait.

## Ontology and provider mapping

FDAI keeps two facts about a resource: the neutral type that rules use, such as `compute.vm`, and the Azure type that
was seen. The list of neutral types is
[`resource-types.yaml`](../../../rule-catalog/vocabulary/resource-types.yaml).

An Azure type that isn't in the list isn't lost. The resource keeps its Azure type in lower case as its type. Rules
for neutral types don't apply to it until somebody adds the type to the list.

## The command feature, if it is built

These rules stay valid for a later implementation:

- **A person or a model never supplies a command.** The question becomes a typed request with a result kind, a scope,
  and filters. Reviewed code turns it into KQL, a REST path, or command arguments.
- **A shown command is an explanation.** It isn't proof that FDAI ran it. When FDAI used another way to read, it says
  so.
- **A shown command holds no secrets.** It uses placeholders such as `<subscription-id>` and never shows a token, a
  tenant id, or an error from Azure.
- **Every answer names its limits:** which scopes were read, which were skipped, and why.
- **Drift never changes FDAI by itself.** A new command version or a new Azure type becomes a proposal for a person.

Example: an operator asks for the resource groups whose name contains `fdai`. Today the chat reads the stored
inventory and lists them. With the command feature, it could add a Resource Graph query that gives the same list.

## Decisions

- **The inventory answers questions.** A chat question doesn't start a read in Azure.
- **Azure types and neutral types are separate.** A resource is found before its type is mapped.
- **No free query.** An operator can't send KQL, a URL, or a command through FDAI.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/azure-resource-discovery-commands.md) |
| Read-investigation execution and evidence | [Azure Read Investigations](azure-read-investigations.md) |
| ChatOps tools and narrator boundaries | [Operator Console](operator-console.md) |
| Shared semantic resource meaning | [Operating Ontology](../architecture/operating-ontology.md) |
| Reader and executor identity separation | [Security and Identity](../architecture/security-and-identity.md) |
