---
title: Existing Container Apps Service Update
---
# Existing Container Apps Service Update

This document covers updating one service of an existing installation on Azure Container Apps.

> **Current state (checked 2026-12-27):** The tool that this document described, with a separate attest, plan,
> approve, and apply step for the Operator service, was Python and was removed. No Rust command replaces it one to
> one. An installation is now updated through the Lifecycle Hub. The earlier procedure is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/deployment/existing-container-apps-service-update.md).

## How an update works today

Two ways exist:

| Way | When | Code |
|-----|------|------|
| Update from the Hub | The Hub can reach the Azure subscription | `lifecycle_rs/hub/src/hub_azure_update.rs` finds the installation, locks it, and runs `update-console-azure.sh`. A dry run is available. |
| Lifecycle Agent | The installation asks the Hub for work | `lifecycle_rs/agent/src/reconciler.rs` gets a signed plan and checks it before it does anything. |

An update from the Hub records the state it leaves (`scripts/deployment/azure/lib/manual-changes.sh`): tags on the
resource group for Container Apps, a ConfigMap for AKS. The next update compares the installation with this record,
shows each change made by hand with its decision (keep, replace, restore, or stop), and ends before the first change
when a missing network part would make it fail. Each run from the web page leaves a report and a full log beside the
Hub state (`lifecycle_rs/hub/src/hub_azure_update_report.rs`).

A dry run from the web page also tries what the update will need (`--check-pull`,
`scripts/deployment/azure/lib/pull-check.sh`). A temporary job with the network and the identity of the apps pulls
the running Console image and opens the sign-in and management addresses several times, and it is deleted afterwards.
The result is `ok`, `unstable`, `failed`, or `not_checked`, and `not_checked` is never shown as passed. The dry run
also reads the power state of the firewall that the default route names, and a stopped firewall ends the update before
the first change. A live update lets Azure validate all new images before the database stage, so an image that can't be
reached never leaves a changed database behind.

The Lifecycle Agent changes a Container App in this order (`lifecycle_rs/agent/src/aca_executor.rs`):

1. It accepts only the apps on its own list and only images named by digest.
2. It records the present state and checks the planned change without making it.
3. It updates Core, then the Operator service, then the Console. Secrets, ingress, domains, sign-in, and scale stay
   as they are.
4. It reads the result from Azure, and checks the health and the sign-in of each app.
5. When a check fails, it goes back in the reverse order and checks the health again.

For the user's view, see [Hub-Managed Lifecycle](hub-managed-lifecycle.md).

## Platform prerequisite

`infra/operator-platform-prerequisite` is a small Terraform root for older development installations. It adds the
random key for pseudonyms in Cost Governance, its Key Vault secret, and the right of the Operator service to read it.
The Python coordinator that ran it is gone, and no Rust command runs it.

## Rules to keep

These rules of the earlier design still hold for any new update path:

- A person approves the exact plan. A changed plan needs a new approval.
- The person who approves and the identity that applies are different.
- A finished command isn't proof. Read the new image and its health from Azure.
- When the result is unknown, find out what happened first. Don't apply again.

## Related docs

| To learn about | Read |
|----------------|------|
| Runtime selection and state ownership | [Runtime Deployment Profiles](runtime-deployment-profiles.md) |
| Private-host deployment rules | [Provisioning Execution Profiles](provisioning-execution-profiles.md) |
| Implementation progress | [Existing Container Apps service update implementation](../../roadmap-implementation/deployment/existing-container-apps-service-update.md) |
