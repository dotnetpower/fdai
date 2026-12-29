---
title: "10. Settings"
description: Set the scope, people, alerts, and AI models, and check the health of the system.
---

# 10. Settings

Select the gear at the bottom left to open the settings. After a new installation, go through Monitoring Scope,
Users & IAM, Integrations, AI Models, and System Diagnostics in this order.

## Change your display: General

![General settings](images/settings-general.en.webp)

Change the theme, language, time zone, refresh interval, text size, and contrast. Display settings are saved
only in this browser. Settings for AI answers are saved in your account and follow you to other computers.

## Choose the subscriptions: Monitoring Scope

![Monitoring Scope settings](images/settings-scope.en.webp)

1. Select **Edit scope**.
2. Choose whole subscriptions, or only the resource groups you need.
3. To include new subscriptions too, turn on the option that monitors all subscriptions automatically.
4. Save, then check under **Collection readiness** that the items say **Collecting**.

Saving a scope grants no Azure access and changes no resource. The screen lists missing permissions
separately. For every step, see [Set the monitoring scope](../guides/set-monitoring-scope.md).

## Give roles: Users & IAM

![Users and IAM settings](images/settings-users.en.webp)

| Task | Reader | Contributor | Approver | Owner |
|------|--------|-------------|----------|-------|
| See all screens and history | Yes | Yes | Yes | Yes |
| Make drafts and change requests | No | Yes | Yes | Yes |
| Approve and stop in an emergency | No | No | Yes | Yes |
| Manage access and policies | No | No | No | Yes |

- Select **Give a role** to add a person.
- Review requests on the **Access requests** tab. Nobody can approve their own request.
- Use **Assign an owner** to choose who gets the alerts of an agent.

![What each role can do](images/settings-roles.en.webp)

## Receive alerts: Integrations

![State of the connections](images/settings-integrations.en.webp)

1. See on the **Connections** tab what is connected.
2. Connect a channel on the **Teams and Slack** tab and send a test message.
3. Connect the sender account on the **Mail** tab.
4. For each severity, choose whether mail goes out at once, as a digest, or not at all.
5. If an alert does not arrive, look for the reason under **Sent alerts**.

In Slack you receive alerts and can ask questions. Teams only receives alerts.

![Mail settings](images/settings-mail.en.webp)

Teams and Slack get critical and high alerts whatever you choose for mail. For mail, **Sign in with the sender account** is the simplest way. Choose **Microsoft Graph app** if mail should not
depend on a person's sign-in. It needs the approval of a Microsoft 365 administrator.

## Choose the AI models

![AI Models settings](images/settings-models.en.webp)

1. Select **Measure speed now** to measure how fast each model answers.
2. Choose a model under **Chat replies**. **Automatic** is right for most teams. It is used from your next question.
3. Choose the analysis model and the checking model under **Deep analysis and its check**. Only registered models
   are used in analyses. If a chosen model is not used yet, the screen says why.

A deep analysis counts only when a model of another provider agrees. Without a checking model, the card shows
**Not ready**.

Without a model, chat answers with a fixed text only. Use one of these two ways:

- Open **Create new models in Azure** and select **Plan one chat model**. Check the plan, then select **Approve and
  create**. If chat has no model yet, it uses the new one at once.
- Open **Register a model you already created**, then choose a model in Azure and its use. The Console calls the
  model once to check it, then registers it.

If a permission is missing, the screen shows the command that an Azure administrator runs. The role applies after
a few minutes.

## Check the health: System Diagnostics

![System Diagnostics](images/settings-diagnostics.en.webp)

Select **Run diagnostics now** to check the services and the database. A service without an address shows
**Not checked**. That is not a failure.

The **Outside connections** tab lists the outside addresses that FDAI needs. If one is blocked, give the address
and the port to your network team as shown.

![Outside connections](images/settings-outbound.en.webp)

The **Operation log** tab explains service errors in plain words. Only an Owner can see it.

![Operation log](images/settings-log.en.webp)

## See the installation

These two screens are mainly for the person who installs FDAI.

- **Environment & Collectors**: shows whether the collectors work, and the installed version.
- **Deployment · Onboarding**: shows which installation steps are done. You can only look here.

![Environment and collectors](images/settings-collectors.en.webp)

![Deployment and onboarding](images/settings-setup.en.webp)

## Common problems

| Situation | What to check |
|-----------|---------------|
| You cannot save | Check your role. Only an Owner changes access and policies. |
| No alert arrives in Teams | Read the reason on the Connections tab. The Teams workflow may be turned off. |
| Collection readiness says **Partial** | Read the text in that row and connect the missing permission or log in Azure. |

## Next steps

| To learn about | Read |
|----------------|------|
| The start of the manual | [Lite console manual](README.md) |
| The monitoring scope in detail | [Set the monitoring scope](../guides/set-monitoring-scope.md) |
