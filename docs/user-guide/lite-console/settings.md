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
separately. When FDAI loses a role that it had, the bell at the top tells you, and **Open the missing permissions** leads
to the place where you can give it back. For every step, see [Set the monitoring scope](../guides/set-monitoring-scope.md).

## Connect the rest: Get FDAI ready

**Get FDAI ready** is the second tab of the monitoring scope and has its own entry in the settings menu. It shows
one card each for the subscriptions, logs, alerts, operations documents, and code repository.

1. Open a card that says **Not connected** or **Partly**. Logs and alerts are the two to do first.
2. Look at **Accounts and permissions**. It names the managed identity, its subscription and roles, or what the
   connection uses instead, such as a webhook address. A missing permission shows **Give it** and doesn't stop the setup.
3. Connect in the card. Logs open a setup window that asks for your own Azure sign-in.
4. Select a check question. The chat answers with the data that it read.

Only a Console Owner can connect. Others can copy a message for the Owner. **Initial setup check** below the cards
lists the state of the installation.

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

The **Deployment accounts** tab shows the Azure accounts of FDAI itself. **What FDAI can do in each subscription** says for
each one whether reading resources, logs and cost works, and whether approved changes can be carried out. Select
**Give** where a permission is missing.

**More than needed** lists permissions that can go. Among them are permissions to change something that nobody used for 90
days. FDAI finds them in the change history, so fill the last 90 days there first. Azure keeps no record of reads, so
FDAI never calls a read permission unused.

## Receive alerts: Integrations

![State of the connections](images/settings-integrations.en.webp)

1. See on the **Connections** tab what is connected.
2. Connect Teams, Slack, or Telegram on the **Messenger** tab and send a test message.
3. Connect the sender account on the **Mail** tab.
4. For each severity, choose whether mail goes out at once, as a digest, or not at all.
5. If an alert does not arrive, look for the reason under **Sent alerts**.

In Slack and Telegram you receive alerts and can ask questions. Teams only receives alerts. Approvals are given in the console.

To connect Telegram:

1. In Telegram, send `/newbot` to **@BotFather**, and paste the bot token it returns.
2. Select **My chat** or **A group**, and press **Start** in Telegram. The screen connects by itself, and the first message arrives in Telegram.
3. If you connected your own chat, send a question there.

Questions work only in the connected private chat. Anybody can join a group, so a group gets alerts only. The firewall must allow `api.telegram.org`.

![Mail settings](images/settings-mail.en.webp)

Teams, Slack, and Telegram get critical and high alerts whatever you choose for mail. For mail, **Sign in with the sender account** is the simplest way. Choose **Microsoft Graph app** if mail should not
depend on a person's sign-in. It needs the approval of a Microsoft 365 administrator.

### Connect PagerDuty, ServiceNow, and Azure Monitor

If your team already works in PagerDuty or ServiceNow, connect it under **Incident response tools** on the **Messenger** tab. Critical and high alerts then go there as well. Everything here is optional, and only an FDAI installed in Azure sends alerts.

| Place | What goes there | What comes back |
|-------|-----------------|-----------------|
| PagerDuty | An incident for each alert. It is acknowledged and resolved together with the alert in FDAI. | With a read key: who took it, and that it was acknowledged or resolved. |
| ServiceNow | An incident for each alert, and a work note when the problem is over. FDAI never closes the incident. | The assigned person and the work notes. |
| State of Azure alerts | An alert of Azure Monitor that was acknowledged or ended in FDAI gets the same state in the Azure portal. | An alert that was acknowledged in the Azure portal is also acknowledged in FDAI. |

PagerDuty and ServiceNow get the title and text of the alert, the resource name, and the address of your Console. Azure only gets the state.

1. Open **PagerDuty** or **ServiceNow**, and follow the steps there to get the key or the account.
2. Select **Save and check**. Only new alerts are sent.
3. For **State of Azure alerts**, select **Turn on**. FDAI needs a right that changes only the state of alerts. When the right is missing, the same place shows the commands that an administrator of the subscription runs once. A subscription without the right does not hold up the alerts of the others.

The detail of an alert shows the person, the number, and the last work note under **In your other tools**. When someone acknowledges an alert over there, the audit log records it.

The firewall must allow the host names of the service you connect. Select **Incident response tools** on the **Connections** tab to see them under **Addresses to open in the firewall**.

### Connect outside tools

On the **Outside tools** tab an Owner can connect a tool server that speaks the Model Context Protocol (MCP), such as GitHub. The chat then reads from it when a question needs it. This is optional: FDAI works the same without it.

1. Select **Microsoft Learn** to let the chat look up the public Azure documentation. It needs no token, and this one click connects it. Then the steps below are done for you.
   For **Datadog**, **Dynatrace**, or **Jira · Confluence**, FDAI fills in the address after you choose the region or enter the environment, and shows how to make a token that only reads.
   Otherwise select **GitHub** or **Another tool server**, and enter the address and a token that may only read. For GitHub, a button opens the GitHub form for a new token with read permissions already chosen.
2. Select **Save and check**. FDAI reads the list of tools and nothing else.
3. Pick the tools you want, and turn the connection on. It stays off until you do.

The chat uses only tools that the server marks as read only. Other tools stand under **Tools that write**, for example to
create a GitHub issue or a Jira ticket. The chat never uses those by itself. They become a form under **Post to another
service** below an answer: a person checks the text and presses the button, it runs once, and the audit log records who
sent it. Tools that the server marks as able to delete or overwrite can't be picked. When the server
does not say it, a note stands beside the tool. For GitHub, turn on **Also allow
creating issues** while you connect it. The token then also needs the right to write issues. When a picked tool changes later, FDAI stops counting it until you look at it and pick it again.

FDAI checks each connection that is on every 30 minutes. When a server cannot be reached three times in a row, no longer
accepts the token, or changed a picked tool, Owners see it in the inbox behind the bell. The line leaves by itself when
the connection works again.

Each picked tool is either **Use at once** or **Ask first**. With **Ask first**, the chat shows the person what it would
send and waits for a yes. A tool that is not picked is never used.

Before you turn a connection on, know this:

- **Who can read**: everybody who uses the chat reads with the token entered here. Use a token that sees only what all of them may see.
- **What is sent**: names of resources and repositories, periods, and a few search words. IP addresses, mail addresses, subscription IDs, logs, and secrets are never sent. The answer shows what was sent.
- **What is recorded**: each call goes to the audit log with the person, the tool, and the values sent.

For GitHub, the firewall must allow `api.githubcopilot.com`. For Microsoft Learn it must allow `learn.microsoft.com`, for Datadog, Dynatrace, and Jira or Confluence the host name in **Server address**.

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

### See where chat falls short

**Ratings of chat answers** counts the **Helpful** and **Needs improvement** ratings of the last 30 days by kind of
question. The kinds that fell short most come first. Select a row to see why, and the setting to check. The card
shows totals only, never a question or who rated it. Only an Owner sees it, and a rating never changes a setting,
a rule, or an alert.

## Check the health: System Diagnostics

![System Diagnostics](images/settings-diagnostics.en.webp)

The **Health check** tab checks FDAI itself: its services, the database, the collection of every subscription,
permissions, alerts, and the version. Problems come first. Select a row to see the reason and what to do.
**Not checked** means that no result could be read, not that everything is fine. Only an Owner can see this tab.

The **Services** tab lists each service. Select **Run diagnostics now** to check them again.

The **Outside connections** tab lists the outside addresses that FDAI needs. If one is blocked, give the address
and the port to your network team as shown.

![Outside connections](images/settings-outbound.en.webp)

The **Operation log** tab explains service errors in plain words. Only an Owner can see it.

![Operation log](images/settings-log.en.webp)

### Check the backups

**Backup and restore** shows whether the data of FDAI can be brought back. With Azure Database for PostgreSQL,
Azure makes the backups, and you see how far back they reach. A database inside the installation has no
automatic backup. Store a copy outside the installation every month and record it under **Add a record**. Record
a restore that you tried there too. The restore drill on the update page of the Lifecycle Hub tries it for you
and tells you the minutes to record.

### Hand over a diagnostic file

1. Select **Get the diagnostic file** and the period.
2. Look through the text. It is exactly what you download.
3. Select **Download the file** and give it to the person who helps you.

FDAI doesn't send the file anywhere. It holds the health check, errors, warnings, changed settings, and the size
of the database. Passwords and tokens are removed. Names of subscriptions, resources, people, and addresses are
replaced with aliases such as `sub#1a2b3c4d`. Search for an alias at the end of the same panel to see its real
name. Each download is in the audit history.

### Read the status code

A status code such as `H1-0.7.5-2-N21.D13-VC` tells the state in a few characters. You can read it out on the phone.
An update sends it to the Release Hub with its request for the release list, unless
[the installation report](../azure-console-deployment.md#report-the-installation-to-the-release-hub) is off.

| Part | Meaning |
|------|---------|
| `H1` | Format of the code |
| `0.7.5` | FDAI version, or `0` when it isn't recorded |
| `2` | Overall state: `0` healthy, `1` attention, `2` problem |
| `N21.D13` | What was found, most important first. `OK` means nothing. `U3` means that three checks had no result |
| `VC` | Check characters that show a copying mistake |

| Area | Codes |
|------|-------|
| Services | `S11` a service restarts often<br>`S12` a service answers slowly<br>`S21` the core control service does not answer<br>`S22` another service does not answer |
| Database | `D11` slow answers<br>`D12` many connections in use<br>`D13` growing fast<br>`D14` long queries or locks<br>`D21` cannot be reached<br>`D22` almost no connection left<br>`D23` became read-only |
| Backup and restore | `B11` no new backup is made<br>`B12` the last restore drill failed<br>`B13` no automatic backup and no recent stored one |
| Azure collection | `C11` some subscriptions are late<br>`C12` some subscriptions were not read yet<br>`C21` collection stopped for every subscription |
| Regular jobs | `J11` some jobs are late or failed<br>`J21` most jobs stopped |
| Permissions | `P11` some permissions are missing<br>`P21` no permission to read resources |
| Mandatory monitoring data | `M11` some items have no data<br>`M12` most items have no data |
| AI model | `A11` recent calls failed |
| Alert delivery | `N11` some alerts were not sent<br>`N21` an alert channel stopped |
| Outside connections | `X11` some addresses are blocked |
| Version and database changes | `V11` some database changes are not applied |
| Agent work queue | `E11` work is waiting<br>`E12` some work was set aside |
| Service errors | `R11` errors still come<br>`R12` a crash happened |

### When the Console doesn't open

Run this command in Azure Cloud Shell, in a copy of the FDAI repository:

```bash
bash scripts/deployment/azure/collect-diagnostics.sh --resource-group <resource-group>
```

It takes less than a minute and only reads. It writes one text file with the state of the containers, their latest
errors, and the state of the database. Names are replaced with aliases, and nothing is sent. To read the container
logs, your account needs the Contributor role on the resource group.

## See the installation

These two screens are mainly for the person who installs FDAI.

- **Environment & Collectors**: shows whether the collectors work, and the installed version. On the
  **Vulnerability data** tab you choose how often the public vulnerability lists and the package list arrive.
  **Download now** gets them at once.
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
