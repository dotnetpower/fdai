---
title: Set the monitoring scope
description: Choose which Azure subscriptions and resource groups FDAI observes, step by step in the operator console.
---

# Set the monitoring scope

The monitoring scope tells FDAI which Azure subscriptions and resource groups to observe. Set it
first: the scope decides where FDAI reads inventory, activity logs, and other signals.

This guide walks through the scope screen in the operator console. The screenshots use example
names, and your screen can differ slightly by release.

> **Saving a scope changes only what FDAI observes.** It doesn't grant an Azure role, and it doesn't
> change any Azure resource.

## Before you start

- **Console access**: sign in to `https://<your-console-host>/` with your Microsoft account.
- **Azure read access**: the identity that FDAI runs as needs at least the `Reader` role on each
  subscription you want to observe. Installation and updates grant it where they are permitted to
  ([Observe every subscription](../azure-console-deployment.md#observe-every-subscription)). Your
  own Azure role doesn't matter here.
- **Live data**: select **Live** at the top of the console, not **Sample**.

## Open the scope screen

Select the gear icon at the bottom left, then select **Monitoring Scope**. The **Azure scope** card
shows whether a scope is connected and what it covers. Select **Show details** to list each
subscription.

![The Monitoring Scope screen. The Azure scope card shows Connected, one whole subscription, and the Edit scope button.](images/console-monitoring-scope/scope-overview.en.png)

To change the scope, select **Edit scope**. If no scope is connected yet, the same button reads
**Set scope**. A three-step dialog opens.

## Step 1: Select subscriptions

Select every subscription you want FDAI to observe, then select **Next**. Use the search box to
find a subscription by name or ID.

![Step 1 of the scope dialog. One subscription is selected, with its role and an Enabled status, and Observe all subscriptions automatically is on.](images/console-monitoring-scope/step1-subscriptions.en.png)

| Column | What it tells you |
|--------|-------------------|
| Role | One role that FDAI's identity holds on the whole subscription. If it holds several, only one is shown. A role on a single resource isn't shown |
| Status | **Enabled** means you can select the subscription. **Permission needed** means FDAI can't read it yet. **Unavailable** comes with the reason |

If FDAI's identity holds a role only on some resource groups, that role is shown and
**Resource group only** appears under the subscription name. You can still select the subscription,
but FDAI can observe only those groups, so choose **Specific resource groups** in step 2.

To cover everything, select **Observe all subscriptions automatically** below the list. FDAI then
also observes the subscriptions you didn't select, including ones created later, as soon as its
identity can read them. This can take a few minutes. Subscriptions you select and narrow to resource
groups in step 2 keep that limit.

## Step 2: Set the scope for each subscription

For each subscription, choose how much of it FDAI observes, then select **Next**.

![Step 2 of the scope dialog. Specific resource groups is chosen and two of the listed groups are selected.](images/console-monitoring-scope/step2-scope.en.png)

| Choice | What it covers | Choose it when |
|--------|----------------|----------------|
| **Whole subscription** | Every resource group, including ones created later | You want complete monitoring. Start here if you're not sure |
| **Specific resource groups** | Only the groups you select. New groups aren't added automatically | You're allowed to observe only part of a subscription |

> **Specific resource groups narrows what FDAI can detect.** Some important changes, such as a role
> assignment on the subscription itself, happen outside any resource group. With this choice, FDAI
> treats its direct activity log reading for that subscription as partial.

## Step 3: Review and save

Check the subscriptions and resource groups in the list. Select **Back** to fix something, or
**Save scope** to apply it. Nothing is saved until you select **Save scope**.

![Step 3 of the scope dialog. The review lists one subscription with two resource groups above the Save scope button.](images/console-monitoring-scope/step3-review.en.png)

After you save, the **Azure scope** card shows the new scope. Collection isn't instant, so allow
several minutes before you expect new resources and signals to appear.

## Remove the scope

**Disconnect** on the **Azure scope** card clears the saved subscriptions and resource groups. The
console asks you to confirm first. Azure roles and resources stay as they are.

## If something looks wrong

| What you see | What to do |
|--------------|------------|
| A subscription isn't in the list | Check that FDAI's identity has at least `Reader` on it, then open the dialog again |
| **Permission needed** next to a subscription | Ask an Azure administrator to grant FDAI's identity `Reader` on that subscription, or on the management group to include later subscriptions too |
| **Resource group only** under a subscription name | To observe the whole subscription, ask an Azure administrator to grant FDAI's identity `Reader` on the subscription. Otherwise, select only the resource groups it can read |
| **Role not measured** in the **Role** column | FDAI couldn't check the role this time. It doesn't mean that no role is assigned. Open the dialog again later |
| **Unavailable** next to a subscription | Read the reason under its name. It's usually a disabled subscription |
| **Next** is unavailable in step 2 | Select at least one resource group, or switch to **Whole subscription** |

## Next steps

| To learn about | Read |
|----------------|------|
| Whether signals arrive and what is monitored | [Check what FDAI monitors](check-monitored-items.md) |
| What each console area shows | [Work in the operator console](use-console-operations.md) |
| How to ask a bounded question about a resource | [Investigate an Azure resource](investigate-azure-resources.md) |
