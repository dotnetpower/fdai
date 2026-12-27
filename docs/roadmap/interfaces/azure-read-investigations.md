---
title: Azure Read Investigations
---

# Azure Read Investigations

This document covers how a question about Azure is answered: which facts FDAI collects, how old they can be, and
what a bounded investigation that reads Azure for one question would need.

> **Current state (checked 2026-12-27):** The investigation service isn't built in the Rust version. No Rust
> code accepts a read investigation, plans one, or stores one. FDAI answers from the records that Core
> collects all the time. The removed Python investigation, with its Azure MCP reader and its detached
> tasks, is described in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/azure-read-investigations.md).

## Design at a glance

![Design at a glance. The main stages are Operator, Bragi conversation, Read investigation planner, Heimdall investigation, Durable background task, Attenuated read-tool gateway, Resource Graph or inventory, Activity Log, Resource Health, Guest or Monitor logs, Normalized evidence.](../../diagrams/generated/fdai-roadmap-interfaces-azure-read-investigations-01.en.svg)

The picture shows the design of the investigation service.

## How a question about Azure is answered today

1. Core reads Azure again and again with its own identity and stores what it saw, with the time.
2. The chat picks up to four lookups and reads those records. See
   [Ontology query coverage](ontology-query-coverage-implementation-plan.md).
3. The answer names the record and its time.

| Question | Records | Collected by |
|----------|---------|--------------|
| What state is it in? How is it set? | Inventory of resources and their settings, including network rules and peerings | `services_rs/core-control-plane/src/azure_inventory_observer/` |
| Who changed or stopped it? | Activity log and resource changes | `services_rs/core-control-plane/src/azure_log_observer.rs` |
| Is Azure itself the cause? | Resource health and service health | `services_rs/core-control-plane/src/observation_campaign_resource_health.rs`, `services_rs/core-control-plane/src/observation_campaign_service_health.rs` |
| Which errors are in the logs? | Error rate of each log table, and failed Azure operations. Single log lines aren't kept. | `services_rs/core-control-plane/src/azure_log_observer.rs` |
| What did FDAI do itself? | Audit log | The agents |

When the model gives no plan, the chat uses fixed word rules. In that case, and only on a computer or container
with a signed-in Azure CLI, it can also run two fixed reads: the list of unhealthy resources, and the list of
AKS clusters (`console_rs/src/repos/chat/part2_format_iso_utc_to_kst.rs`). Neither the person nor the model can
write the query.

## Ownership and boundaries

| Part | Does | Doesn't do |
|------|------|------------|
| Core | Reads Azure and stores the facts | Answer a question |
| Console | Reads the stored facts for a question | Use the identity of the executor |
| Operator service | Writes and checks the answer | Read Azure for it |
| Isolated executor | Changes a resource after an approval | Read Azure for a question |

## Evidence rules

These rules apply to today's records, and to an investigation if it is built:

- **Allowed isn't reachable:** A network rule that allows a port doesn't prove that the port can be reached.
- **No record isn't "nobody":** An activity log without a stop doesn't prove that nobody stopped the machine.
  Logs arrive late, are deleted after a time, and don't show a shutdown from inside the machine.
- **Time isn't cause:** A change shortly before an incident is a hint.
- **Missing isn't zero:** A source that can't be read is named as unavailable.
- **Text from Azure is data:** It is never an instruction.

## The investigation service (design, not built)

The stored facts can be a few minutes old, and some facts aren't collected at all, for example the shutdown log
inside a machine. An investigation would read Azure for one question.

### Request and plan

A model proposes the kind of question and the resource. Code checks both. The seven kinds are:

- `resource_state` - the present state of a resource
- `change_attribution` - who carried out an operation
- `resource_change_history` - the recent changes of one resource
- `platform_health` - what Azure says about its own availability
- `guest_shutdown` - a shutdown from inside the machine
- `network_security` - the network rules and where they apply
- `network_peering` - the state of the peerings of a network

A name with no match ends with "not found". A name with several matches leads to a question back, before any other
read. The resource can't be changed later in the plan. The kinds are listed in
`rule-catalog/vocabulary/investigation-intents.yaml`, which no Rust code reads.

### Reads

Each read is fixed by the server: a fixed query, a time limit, a size limit, and a read-only identity. The model never
writes a command, a query, a subscription id, or an address. An MCP server for Azure could be one more way to
read, but only for reads on the allow list.

### Execution modes

| Mode | When | Behavior |
|------|------|----------|
| Direct | Up to 20 seconds | One answer |
| Streamed | 20 to 30 seconds | Shows the steps |
| Detached | Longer | Runs as a [background task](background-task-sessions.md) and reports when it is done |

The limits are starting values, not measurements.

### Identity, authorization, and audit

The reader has its own identity with read access to the configured scope. It never has the executor's identity. The
audit entry holds the person, the kind of question, the scope, the time, and the result, but no raw Azure answer.

### Failure behavior

- **No access:** say so. Don't try with another identity.
- **Azure limits the requests:** wait as long as Azure says, within the time limit.
- **Part of the evidence is missing:** give what is known and name what is missing.
- **The program stops:** mark the investigation as unknown. Don't start it again by itself.

## Leftovers of the removed version

- Terraform still creates the topic `operator.read-investigation.requests` and sets
  `FDAI_READ_INVESTIGATION_REQUEST_TOPIC`. No Rust service reads it.
- Database tables for investigations were created by an old migration. No Rust service uses them.

## Remaining work

- [ ] Decide whether a live read for one question is needed beside the stored facts.
- [ ] If yes, start with the shutdown log of a machine, because nothing collects it today.
- [ ] If no, remove the topic, the settings, and the intent list.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/azure-read-investigations.md) |
| Operator tools and chat tiers | [Operator Console](operator-console.md) |
| Detached investigation lifecycle | [Durable Background Task Sessions](background-task-sessions.md) |
| Isolated tool attenuation | [Bounded Task Workers](../agents/bounded-task-workers.md) |
| Azure inventory boundary | [Cloud Provider Neutrality](../architecture/csp-neutrality.md) |
| Workload identity separation and live release evidence | [Security and Identity](../architecture/security-and-identity.md), [Operating and verification](../operations/operating-and-verification.md#azure-read-investigation-release-evidence) |
