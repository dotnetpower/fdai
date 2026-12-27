---
title: Subscription Genesis Assurance
---
# Subscription Genesis Assurance

This document lists what must be true before you can trust a new FDAI installation, and says which of these points
FDAI checks today.

> **Current state (checked 2026-12-27):** most of the checks described here before belonged to a Python installer with
> signed plans, claims, and receipts. It is gone, and so are its tests, among them the 109 rounds of hardening before
> the first sign-in. The records and the design are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/subscription-genesis-assurance.md). The
> present installer is described in [Subscription Genesis Provisioning](subscription-genesis-provisioning.md).

## Design at a glance

| Question | Checked today | Not built |
|----------|---------------|-----------|
| Is it the right subscription? | The script shows the subscription and all names, and asks before it creates resources | An approval that names the exact plan |
| Are the images genuine? | The signature of the Release and the digest of each image, when you use the Release Hub | A signed offline kit |
| Did each stage work? | The script reads the state in Azure and reports each stage as done, skipped, or repaired | Signed receipts and a second observer |
| Is the database ready? | The digest of the applied migrations | A check with the rights of each service |
| Can Core read all subscriptions? | The first discovery and the settings show each subscription | A lasting proof that the first scan was complete |
| Does it cost what you expect? | Nothing before the installation | A cost limit |

## Secrets and local files

- The database password is generated on the machine that runs the script and goes to Key Vault. It doesn't appear as an
  argument of an Azure command.
- The script keeps the installation credential and the Trial receipt in `~/.fdai/native-installations/`. Nobody else
  should read this folder.
- If the script can't read the present database password, it stops instead of making a new one. A new password would cut
  off running services.

## Authority and concurrency

- The rights of the person who runs the script are the limit. FDAI gets no Owner role on a subscription.
- The installer turns no change on. An Owner gives the executor its rights later, for a named scope.
- Don't run two installations into the same resource group at the same time. The script has no lock that prevents it.

## Network

- The script takes a free address range from a reviewed list, or you name one with `--vnet-cidr`.
  Azure Container Apps and AKS reserve `172.30.0.0/16` and `172.31.0.0/16`, so the list doesn't contain them.
- `scripts/deployment/azure/check-network-egress.sh` checks the settings for outbound
  traffic of a private network. It changes nothing.
- With `--network-mode full-private`, run the script on a machine that reaches the private addresses.

## Database and catalogs

Core and the script load only what the release contains. Every action type starts in shadow mode. See
[Database and semantic bootstrap](subscription-genesis-provisioning.md#database-and-semantic-bootstrap).

## Inventory

- The Azure count of the start and the number of resources that Core read can differ, because resources change.
- A subscription that can't be read stays unknown. It never counts as empty.
- Core removes a resource from the graph only after a read that says it is gone.
  [Continuous Operational Instance Graph](../architecture/continuous-operational-instance-graph.md) has the details.

## What to test yourself

- Install once with `--dry-run`, then for real, then run the same command again. The last run should skip everything.
- Break the connection during the installation and run it again.
- Restore a backup of the database.
- Remove the installation and check that nothing is left, including the application in Microsoft Entra ID.

Use a subscription for tests. Never use the environment of a customer.

## Related docs

| To learn about | Read |
|----------------|------|
| Zero-to-ready stage order | [Subscription Genesis Provisioning](subscription-genesis-provisioning.md) |
| Host and transport profiles | [Provisioning Execution Profiles](provisioning-execution-profiles.md) |
| Required network paths | [Network Connectivity Matrix](network-connectivity-matrix.md) |
| Recovery requirements | [Control-Plane Disaster Recovery](control-plane-disaster-recovery.md) |
| Security authority | [Security and Identity](../architecture/security-and-identity.md) |
