---
title: Subscription Genesis Provisioning
---
# Subscription Genesis Provisioning

This document describes how FDAI gets from an Azure subscription without FDAI to a working installation, and how you
see that the first scan of your resources is complete.

> **Current state (checked 2026-12-27):** the installation is one script. The multi-stage run described here before,
> with a managed host in Azure, a Terraform plan and an approval for each stage, a signed ledger of the run, and the
> commands `fdaictl provision inspect`, `fdaictl provision init`, and `fdaictl onboard`, was Python and is gone.
> `scripts/deployment/azure/genesis-up.sh` still exists but can't run, because it starts a removed program. The design
> is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/subscription-genesis-provisioning.md).

## Design at a glance

```text
az login -> fdai-up.sh or the Lifecycle Hub -> deploy-console-azure.sh
  -> providers -> images -> identities -> database -> Entra application -> runtime -> migrations -> checks
  -> Core loads the catalogs and reads Azure for the first time -> the Console shows the progress
```

- Start with the [Deploy quickstart](../../user-guide/deploy-quickstart.md), or with the
  [Lifecycle Hub](../../user-guide/lifecycle-hub-get-started.md) for a guided setup or a private network.
- [Runtime Deployment Profiles](runtime-deployment-profiles.md) lists the choices and the settings.
- The script asks once before it creates resources. It doesn't ask for each stage.

## New and partly set up subscriptions

- The script registers the resource providers that it needs. Your account needs the right to do so.
- It reads what exists. A complete part is skipped, a damaged part is repaired, and a part that can't be changed in
  place stops the run with an explanation. It never deletes a database to make room.
- `--dry-run` shows the plan and the names first.
- To use an existing PostgreSQL server, name it with `--pg-server` and `--pg-rg`.

**Not built:** a signed list of everything that must exist, adoption of foreign resources, and a cost limit before the
installation.

## Database and semantic bootstrap

1. The script applies the SQL files in `migrations/` in the order of `migrations/0000_execution_order.json`. A tag on the
   server or resource group keeps the digest of the files that were applied.
2. When Core starts, it loads rules, action types, workflows, and the ontology from its image into the database. The
   catalog in the repository stays the source.
3. All action types start in shadow mode. The installation turns no change on.

**Not built:** a marker that lets services start only after a full check of database and catalogs, and a check with the
identities of the running services.

## Models

The installation uses an Azure OpenAI account that already has a chat model. If the subscription has none, it creates an
account and one chat model by default (`--ai-model auto`). `--ai-model existing` never creates one. The installer picks a
model that the region offers and that has free quota. In a private mode the new account has a Private Endpoint and no
public access. A failure here doesn't stop the installation. AI chat stays off until a rerun or an update succeeds.

An update runs the same check. If no app has a model, it connects or creates one after approval, and it never changes an
existing model. A failure doesn't stop the update, which reports the cause.

Models are managed later in the Console
([Model Capability Lifecycle](../architecture/model-capability-lifecycle.md)). FDAI doesn't measure whether the quota is
enough for your load.

## Initial inventory progress

Core starts to read Azure as soon as it runs. The Console opens a screen for this first discovery:

- It shows the stages checking, resources, relations, and rules, and then done. For each subscription it shows how many
  resources were found.
- Azure Resource Graph gives the number of resources first. So the total is a count of Azure at that time and can change
  while Core reads.
- Core keeps the progress in memory. After a restart of Core, or a day after the end, the screen has nothing to show.
  An installation that already finished its first scan doesn't show it again.
- If Core can't answer, the screen doesn't open.

The Console reads the progress from `/api/v1/settings/first-discovery`. The code is
`services_rs/core-control-plane/src/azure_inventory_observer/discovery_progress.rs`. "Done" means that the first scan and
the first check of the rules ended. A subscription that FDAI has no right to read stays unknown.

A private AKS cluster isn't read from outside, and FDAI doesn't propose an observer for it by itself. Set it up in the
Console as described in [AKS Outbound Connector](../architecture/aks-outbound-connector.md).

**Not built:** a lasting record of the first scan and a separate program that confirms it.

## Failure, rollback, and resume

Run the same command again after a failure. [Deployment Recovery](../../runbooks/deployment-recovery.md) helps when that
isn't enough. The script has no automatic rollback of a first installation. To remove a test installation, use
`fdaictl teardown azure`; it deletes the whole resource group.

## Acceptance

Before you rely on a new installation, check these points yourself:

- the Console opens, and people sign in with the right roles;
- the first discovery is done, and every expected subscription has a number;
- alerts reach a person;
- a backup of the database can be restored.

## Related docs

| To learn about | Read |
|----------------|------|
| Concrete Azure resources and bootstrap order | [Deploy and Onboard](deploy-and-onboard.md) |
| CLI installation and low-level commands | [Installable Deployment CLI](installable-deployment-cli.md) |
| Host, transport, and access choices | [Provisioning Execution Profiles](provisioning-execution-profiles.md) |
| Deployment feasibility checks | [Deployment Preflight](deployment-preflight.md) |
| Model capability selection | [LLM Strategy](../architecture/llm-strategy.md) |
| Continuous inventory semantics | [Continuous Operational Instance Graph](../architecture/continuous-operational-instance-graph.md) |
| Cross-stage safety and completeness gates | [Subscription Genesis Assurance](subscription-genesis-assurance.md) |
