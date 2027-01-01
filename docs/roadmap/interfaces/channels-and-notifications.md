---
title: Channels and Notifications
---
# Channels and Notifications

This document says how FDAI reaches people outside its pages: which channels exist, what each may carry,
and which rules a channel has to follow.

> **Current state (checked 2026-12-30):** Core sends alerts to Slack, to Microsoft Teams, to Telegram, to a
> general webhook, and by e-mail. A person can chat with FDAI in Slack and Telegram. People approve in the Console only. A Teams
> bot, approvals in a messenger, paging services, SMS, the Direct Line channel, sender pairing, and
> routing from a configuration file aren't built. The removed Python design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/channels-and-notifications.md).

> Every channel id, group name, and address here is a placeholder. A deployment gives its own values
> through configuration ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

Related documents: [Multi-channel delivery](multi-channel-notification-delivery.md),
[Console web notifications](console-web-notifications.md), and [Console conversations](operator-console.md).

## 1. Design principles

1. **Purpose first.** A message belongs to one of four categories. The category decides which channels may
   carry it.
2. **Trust.** A channel that can't prove who the person is may carry information, never a decision.
3. **Safe side.** When no channel works, nothing runs by itself. The alert stays visible in the Console.
4. **The sender hides sensitive values.** No secret, password, personal data, or raw customer content
   leaves in a message.

## 2. Where channels sit in the architecture

![2. Where Channels Sit in the Architecture. The main stages are risk-gate, channel-router, observability, digest-writer, Channel interface, teams adapter, slack adapter, email adapter, webhook adapter, pager adapter, fdai-api.](../../diagrams/generated/fdai-channels-and-notifications-01.en.svg)

The picture shows the design. The Rust code has these senders:

| Sender | File | Sends |
|--------|------|-------|
| Operational alerts | `services_rs/core-control-plane/src/operational_alert_dispatcher.rs` | Alerts of the observers to Slack, Teams, Telegram, a webhook, and e-mail |
| Urgent alerts | `services_rs/core-control-plane/src/realtime_admin_alert_bridge.rs` | Security alerts to configured addresses, and to Slack through the Operator service |
| Slack | `services_rs/operator-service/src/slack_bidirectional_gateway.rs` | Chat answers and alerts through the Slack bot |
| Telegram questions | `services_rs/operator-service/src/telegram_gateway.rs` | Reads the messages to the Telegram bot and answers in the connected private chat |
| Reports | `console_rs/` | Scheduled report e-mail |

A send never gives permission to change anything.

## 3. Categories (A1-A4)

These names are categories of messages. They aren't the autonomy levels of the constitution.

| Category | Direction | Examples | Rust state |
|----------|-----------|----------|------------|
| **A1 - Approval by a person** | both ways | Approving a risky action | Console only |
| **A2 - Operational alert** | out | Outage, risky change, failed backup | Built |
| **A3 - Chat** | both ways | A question about a resource | Slack only, see [Console conversations](operator-console.md) |
| **A4 - Digest** | out | E-mail digest of open alerts, scheduled report | E-mail only |

**Category boundaries (MUST)**

- An A2 or A4 message has no approval button and no link that carries out a change. A link opens a Console
  page.
- An approval needs a verified person and one exact request. A link in a mail never approves.
- A chat request that changes something becomes a form in the Console, never a direct change.

### 3.1 A3 command role gating

**Not built.** The `/aw` commands with a role for each command don't exist. Slack has one command, `/fdai`,
that asks a question.

## 4. Trust levels (matrix)

| Channel | How the person or sender is proved | May carry | Rust state |
|---------|------------------------------------|-----------|------------|
| **Console** | Microsoft Entra sign-in and role | A1, A2, A3 | Built |
| **Slack** | Slack signature, and a map from Slack users to FDAI people | A2, A3; A1 only by design | A2 and A3 built |
| **Teams** | Same tenant sign-in | A2, A4; A1 and A3 only by design | A2 built |
| **Telegram** | A link with a one-time code, opened from the settings screen | A2, A3, never A1 | Built |
| **E-mail** | none | A2, A4, never A1 | Built |
| **General webhook** | none | A2 | Built, without a signature |
| **Paging service, SMS, Direct Line** | - | A2 | Not built |

An approval never moves to a channel with less trust when its own channel fails.

### 4.1 Sender pairing trust bootstrap

**Not built.** Pairing a new sender with a code, storing it, and linking accounts of two channels aren't in
the Rust code. A deployment lists the allowed Slack users in `FDAI_SLACK_PRINCIPAL_MAP_JSON`. An unknown
user is refused.

### 4.2 Rich thread and delivery behavior

Slack answers use the thread of the question, and the answer replaces one progress message. The Teams alert
is an Adaptive Card.

One module, `alert_mail/chat.rs` in the shared cloud adapter, puts an alert into plain words: what happened,
the few facts that help, what to do, and the technical record. Telegram, Slack, and Teams draw the same content:

| Channel | Alert | Answer to a question |
|---------|-------|----------------------|
| **Telegram** | Rich message with a table, or the basic format | Headings, lists, and tables, with up to two buttons |
| **Slack** | Blocks with fields and a button | Text, and the first table as a table block |
| **Teams** | Adaptive Card with facts, a button, and a foldable record | None |

- **When a channel refuses a layout**, the same message goes out in a simpler form, down to plain text.
- **Telegram format** (`FDAI_TELEGRAM_FORMAT`): `auto` sends rich messages to a private chat and the basic
  format to a group, because an old app can't show a rich message and Telegram reports no error.
- **Where the Console opens** (`FDAI_ALERT_CONSOLE_REACH`): `auto` looks at the network mode of the
  installation and at the address. When the Console opens only inside the company network, the message brings
  the details itself. In a connected private Telegram chat, a button sends them as a reply. Without an address
  that others can open, the message has no link, and its technical record says where to register one.
- **Subscription**: a message names the subscription when the installation watches more than one.
- **Several alerts in one message**: alerts of one Azure check that begin together become a table with the
  resource and what matters for that check, such as the open ports. The first five are always visible and the
  rest unfolds. A resource group that all items share stands above the table, else below each name. The basic Telegram format and Slack show a list instead. Items that don't fit are counted.

### 4.3 Durable reply delivery and adapter controls

- Each send of an operational alert leaves a delivery record with the state `accepted` or `failed`. The
  state `accepted` means that the service took the message, not that a person read it.
- A security alert or an instant e-mail that never left is kept and tried again later. Other failed sends
  aren't repeated.
- Durable replies for chat are described in
  [Durable conversation delivery](durable-conversation-delivery.md).

### 4.4 Browser system notifications

[Console web notifications](console-web-notifications.md) owns this part.

## 5. Channel interfaces (contracts)

There is no shared interface for channels. The operational sender builds a list of targets and posts to each
one. It follows these rules:

- Only `https` addresses are accepted, and addresses inside the private network are refused.
- The same alert isn't sent again within five minutes, unless its severity rises.
- At most three alerts of one kind and six in total go out in one minute. Critical alerts have the same limits
  for themselves, so less urgent alerts never hold them up.
- When several messages wait, the most urgent one goes first.
- A channel that keeps failing is paused for a few minutes.
- Slack, Teams, Telegram, and the webhook receive only high and critical alerts. The e-mail settings decide about
  e-mail.

### 5.1 Audience derivation (channel-as-audience)

A channel is an audience. FDAI doesn't keep a list of people for it. Membership is managed where the channel
lives, for example in the Teams team or the mail group.

**Not built.** Mentioning the owner of an item, and writing directly to everybody with a role.

### 5.2 Proactive stakeholder briefing (A4 synthesis)

**Not built** as a separate briefing. The Console has five reports and can send them on a schedule; see
[Reporting](reporting-subsystem.md).

## 6. Routing policy (config-driven)

**Design.** [`config/notifications-matrix.yaml`](../../../config/notifications-matrix.yaml) lists a route for
each kind of message, with its trust level, its channels, and what happens when all fail. No Rust service
reads this file. The subscription check has the route names written in its code
(`services_rs/core-control-plane/src/subscription_shield_gateway/models_and_ledger.rs`). It records these
channels as delivered without sending anything, so its records aren't proof of a delivery.

In Rust a channel is on when its address is configured:

| Setting | Channel |
|---------|---------|
| `FDAI_SLACK_OPS_WEBHOOK_URL`, `FDAI_SLACK_WEBHOOK_URL` | Slack |
| `FDAI_TEAMS_OPS_ENDPOINT`, `FDAI_TEAMS_WEBHOOK_URL` | Teams |
| `FDAI_TELEGRAM_BOT_TOKEN` and `FDAI_TELEGRAM_CHAT_ID`, both needed | Telegram |
| `FDAI_ALERT_WEBHOOK_URL` | General webhook |
| See [7.2](#72-report-and-alert-email-go-through-microsoft-365) | E-mail |

An Owner can set the Slack, Teams, and Telegram connections in the Console under Settings > Integrations. All configured
channels get the alert; there is no first choice and no fallback.

**Choosing a connection.** The Console first shows what one-way and two-way can do, and only then the steps:

| Channel | One-way (alerts only) | Two-way (questions too) |
|---------|-----------------------|--------------------------|
| **Teams** | A Workflows address of a channel | The Console chat as a Teams app ([7.1.1](#711-the-console-chat-inside-teams)). FDAI can't be asked inside a channel. |
| **Slack** | An incoming webhook | A bot that connects outward through Socket Mode |
| **Telegram** | A bot in a group | A bot in the private chat of one person |

- **Network.** Below the choice stand only the addresses of that way, in both directions, with a text to copy for the
  network team. The Console can test an exact address. For a pattern such as `*.api.powerplatform.com`, it tests
  the server of the entered address, and only when the pattern covers it.
- **Test.** Saving a Teams address sends a test card. Teams answers before the workflow has run, so the Console asks
  whether the card is visible. A failed test is recorded with its cause, such as a blocked server, a wrong address, or
  a workflow that is off.
- **Later failures.** When alerts of a configured channel fail, its settings show the cause and what to do.

**Approval requests.** When a real change starts to wait for a person, the configured alert channels get one message
with a link to the request. When a quarter of its time is left and nobody has decided, they get one more. A practice
question in shadow mode sends nothing, and silence still changes nothing. The code is in
[`approval_notices.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher/approval_notices.rs).

**Unanswered critical alerts.** When nobody has answered a critical alert for an hour, the channels get a reminder.
One message names everything that waits, at least six hours lie between two reminders, and each alert is named at most
twice: after one hour, and eight hours later. Acknowledging, deciding, muting, or the end of the alert is an answer.
Alerts from before the update that brought this are left out. The code is in
[`unanswered_alerts.rs`](../../../services_rs/core-control-plane/src/operational_alert_dispatcher/unanswered_alerts.rs).

**On call.** An Approver or an Owner can say in the Console, under Alert quality > On call, who takes care of alerts:
an order of people, a turn of a day or a week, and stand-ins for a period. The reminder above then names the person on
call in every channel and also goes to this person by mail, even when alert mail is off. Without a mail connection the
channels only name the person. Without a schedule nothing changes. Every turn changes after exactly one or seven days,
so in a time zone with daylight saving time the hour moves. The schedule gives no permission. The rules are in
[`on_call.rs`](../../../crates/core/fdai-domain-core/src/on_call.rs).

**Not built.** Approval load plans, quiet hours, grouping, and a check at startup that each route has a channel.

## 7. Channel-specific notes

> **Current Rust runtime (2026-12-27):** People approve in FDAI Console only. Slack and Teams record no
> decision. A signed click on an approval button in Slack gets the answer "decide in the Console".

| Channel | Notes |
|---------|-------|
| **Teams** | One way, through a Teams Workflows address. |
| **Telegram** | Through the Bot API at `api.telegram.org`. The Operator asks for new messages, so no inbound address is needed. Only the connected private chat gets answers, and they only read data. A group gets alerts only, because anybody can join it. Telegram allows one reader for each bot; with two Operator replicas one waits while the other reads. The bot token is part of the request address, so the address never enters a log, a record, or a message. A token saved on a developer computer answers questions and sends test messages, but no alerts. |
| **Slack** | Alerts through a webhook or the bot. Buttons can acknowledge or snooze an alert, only for a mapped user. |
| **E-mail** | Send only, through Microsoft 365 or an HTTPS relay ([7.2](#72-report-and-alert-email-go-through-microsoft-365)). Never an approval link. |
| **General webhook** | JSON with the alert, its severity, and a Console link. The receiver can't check who sent it, because the message isn't signed. |

### 7.1 Teams readiness is reported per category

> **Current Rust runtime:** Teams is one-way. The Rust Console connects a Workflows webhook for alerts, and
> Core sends to it. The Operator service has no Teams bot, so nobody can write to FDAI in a channel, and the
> Console doesn't create an Azure Bot or report approvals on Teams as ready. The chat of the Console can open
> inside Teams ([7.1.1](#711-the-console-chat-inside-teams)).

**Design.** Approvals and chat on Teams each need their own readiness line. A half-configured approval path
counts as not available, never as a weaker one.

#### 7.1.1 The Console chat inside Teams

A personal tab shows the chat page of the Console inside Teams, so tables and charts look the same. The switch
`FDAI_CONSOLE_TEAMS_TAB` is off by default. An Owner turns it on in **Settings > Integrations > Teams**.

- **Framing.** While the switch is on, `/teams` and `/chat` name `teams.microsoft.com`, `*.teams.microsoft.com`,
  and `*.cloud.microsoft` in `frame-ancestors`. Every other page, and every other site, stays refused.
- **Sign-in.** `/teams` opens before the sign-in and holds no data. It opens the normal Microsoft sign-in of the
  Console in a window, because that page can't open inside a frame. No new app registration, permission, or
  consent is needed. Roles are checked as in the browser. The account has to belong to the organization of the
  Console, also when Teams uses an account of another one. An InPrivate window blocks the cookie of a page inside
  another site, so the chat then opens in a window of its own.
- **Language.** A language chosen in Teams comes first, then a Korean browser, then the language of Teams. One
  button on the start page and above the chat changes it.
- **Links.** A link to another Console page opens a new window. Approvals stay in the Console.
- **App file.** The Console makes the app package with its own address. The app ID depends only on that address,
  so a later upload updates the same app. The name and the description come in English and Korean.

**Steps for an administrator:**

1. Turn on the switch and download the app file. The Console needs an `https` address with a trusted certificate.
2. In the Teams admin center, open **Teams apps > Manage apps**, select **Upload new app**, and choose the file.
3. To put FDAI in everyone's menu, add it to the pinned apps in **Setup policies**.

**A Console with a private address.** The person has to be on the company network or VPN. Teams in a browser is
a public page, and Edge and Chrome can stop a public page from opening a private address in a frame. With Edge 146
or later, an administrator then enables `LocalNetworkAccessPermissionsPolicyDefaultEnabled` and lists
`https://teams.microsoft.com` and `https://teams.cloud.microsoft` in `LocalNetworkAccessAllowedForUrls`
([Microsoft Edge guidance](https://learn.microsoft.com/deployedge/ms-edge-local-network-access)). Until then,
**Open in browser** above the tab opens the chat in a window. The Teams desktop app isn't expected to need the
policies.

**Tested on 2027-01-02:** Teams in Edge 159 with a Console on a private address behind a firewall. The app upload,
the sign-in in the tab, and a question with its answer worked without the two policies, in an InPrivate window
that was allowed to use the cookie of the Console. A normal window and the Teams desktop app are still untested.

An installation made before this function gets the open `/teams` path with its next Console update.

### 7.2 Report and alert email go through Microsoft 365

Azure Communication Services (ACS) Email retires on 2028-09-30, and new use has been limited since
2026-10-23. Scheduled report email from the Console and operational alert email from Core therefore
use one Microsoft 365 mailbox. An Owner picks one of two ways under Settings > Integrations:

| Way | Set up by | Depends on |
|-----|-----------|------------|
| Sign in with the sender account | One sign-in from the mail card, through an Azure Logic App | That account's sign-in |
| Microsoft Graph app (advanced) | An administrator approval and an Exchange command | The app and its mailbox permission |

Only one way is in use at a time. A confirmed sender account goes before Microsoft Graph, and saving a
Graph connection ends the use of the sender account. When the way in use fails, the mail fails. FDAI
does not send it through the other one.

- **Report order**: the way in use, then an existing ACS resource, then SMTP. Settings that are present
  but not valid fail the delivery instead of moving it to another transport.
- **ACS**: the Console can connect an existing ACS Email resource. It no longer creates one.
- **Graph settings**: Settings > Integrations stores the sender address, the Microsoft 365 tenant ID,
  and the application ID in `state_kv`. Only an Owner can save or remove them. `FDAI_GRAPH_MAIL_SENDER`,
  `FDAI_GRAPH_MAIL_TENANT_ID`, and `FDAI_GRAPH_MAIL_CLIENT_ID` apply when nothing is saved.
- **Graph in the same tenant**: leave the tenant and application IDs empty. The Console's managed identity calls
  Graph itself.
- **Graph in a different tenant**: a managed identity cannot get a token for another tenant. The Console's
  user-assigned managed identity signs in as a multitenant app that is registered in the Azure tenant
  with a federated identity credential and added to the Microsoft 365 tenant. No client secret or
  certificate exists. The [setup steps](#set-up-microsoft-graph-in-a-different-tenant) are below.
- **Graph permission**: grant `Application Mail.Send` with Exchange role-based access control (RBAC),
  scoped to the sender mailbox. Do not also grant `Mail.Send` in Entra ID, because that grant covers
  every mailbox in the tenant.

#### Sign in with the sender account

The installer and the updater create two resources named `logic-fdai-mail` in the resource group: an
Outlook connection and a Logic App that sends through it.

- **Sign-in**: **Sign in at Microsoft** opens Microsoft's page for the connection. Azure keeps the
  sign-in, and FDAI never receives it. The sender account needs an Exchange Online mailbox but no
  administrator role. An Owner then confirms the account that the card shows. Mail through an account
  that nobody confirmed is not used.
- **Red warning**: when the sender account belongs to a different organization from Azure, Microsoft
  shows a red warning before the last step. The card explains it before the sign-in. Allow it only for a
  sign-in that you started from the card yourself.
- **Who can call the Logic App**: only the managed identities of the Console and Core. Its shared access
  key is turned off. The Console can manage that one connection and no other resource
  (`Logic App Contributor` on the connection). Core has no Azure role for it.
- **No repeats, no contents**: a send is tried once, and the run history hides the mail contents.
- **Network**: the Logic App uses the Consumption plan and has a public address under
  `logic.azure.com`. An installation that limits outbound traffic must allow `*.logic.azure.com`.
- **Limits**: a changed or blocked account, or a Conditional Access policy, can end the sign-in. The
  card then asks for a new one. The connection accepts 300 calls in 60 seconds.
- **Settings**: the Console receives `FDAI_MAIL_LOGIC_APP_URL` and `FDAI_MAIL_CONNECTION_ID`, and Core
  receives `FDAI_MAIL_LOGIC_APP_URL`. The address contains no key.
- **Leave it out**: pass `--no-mail-logic-app` to the installer or `--skip-mail-logic-app` to the
  updater. An update never writes to an existing connection, so the sign-in survives updates.

This way is available only in the public Azure cloud.

#### Set up Microsoft Graph in a different tenant

For the Microsoft Graph app, the mail card shows three steps with their state. The Console never holds an administrator sign-in.

1. **App**: the installer and the updater create the app registration, trust the managed identities of
   the Console and Core, and pass its ID to the Console as `FDAI_GRAPH_MAIL_APP_ID`. The app starts
   without a permission. An update lists this in its plan. When the account may not register apps, the
   run continues and the card shows the commands. To leave the app out, pass `--no-m365-mail-app` to
   the installer or `--skip-m365-mail-app` to the updater.
2. **Administrator approval**: **Get administrator approval** opens Microsoft's admin consent page for
   the sender's tenant. Microsoft returns to `/setup/mail-approval`, which opens without a Console
   sign-in, shows nothing, and forwards only the result, the tenant ID, and the `state` value to the
   card. Microsoft also adds `scope` to the address. Easy Auth on Container Apps would copy that value
   into a new Console sign-in, which then fails, so the installer and the updater exclude this one path
   from Easy Auth. The card itself still needs a sign-in, and accepts the answer only when the `state`
   value matches the request from the same browser tab. Microsoft's page asks
   for the delegated permission `User.Read`, because Microsoft needs at least one permission to ask
   for. It gives FDAI no access to mail. The tenant ID only fills in the form. The sign-in check proves
   the connection.
3. **Mailbox permission**: after the sign-in works, the card shows an Exchange Online PowerShell
   command with every ID filled in. An Exchange administrator runs it once. The Microsoft Graph API for
   Exchange role assignments is in beta, and its documentation does not cover the service principal
   that Exchange needs first, so FDAI does not use it.

The steps stay visible until a test mail is accepted.

#### Alert email from Core

Alert email from Core follows these rules:

- **Relay first**: when `FDAI_EMAIL_WEBHOOK_URL` is set in the Core deployment, Core keeps sending
  through that relay. Remove the variable to move alert email to Microsoft 365.
- **Recipients**: `FDAI_ALERT_EMAIL_TO`, or else the custom alert email from Settings > Integrations.
  Without a recipient, Core sends no email.
- **Levels**: under Settings > Integrations an operator chooses for each severity whether an alert leaves
  at once, in a digest, or not at all. Until someone chooses, critical alerts leave at once, high alerts
  leave in an hourly digest, and medium and low alerts stay in the Console. The choice covers email only.
- **Digest**: one mail every hour, 4 hours, or day with the open alerts found since the last one. The same
  problem on many resources is one entry. An alert is new again when its severity rises
  or when it comes back. Without anything to say Core sends nothing. Several Core replicas send one digest,
  and a digest that never left is tried again.
- **Problems that stay**: a problem is told when it begins, when it becomes worse, and when it comes back.
  While it only stays, no channel gets another message. Once a day the digest lists the problems that were
  told before and are still there, each with the time it was found first. This list also comes when every
  alert leaves at once. Teams, Slack, Telegram, and webhooks get one message with the number of critical and
  high problems, up to five kinds of them, and a link to the Console. Core stores what it counted in
  `runtime:standing-summary:v1`. The link opens exactly these problems on Operations > Alert quality > Still
  open, with their state of now, and the findings of the subscription checks among them. An Azure Policy
  without a known name and a managed identity without a known name are said to be unknown, never shown as an ID.
- **Titles of Azure**: Azure names its policies and recommendations in English. Korean messages use the titles of
  the Console, from `title_words.json`, and keep the English title when the Console has none.
- **Hour of the daily summary**: one setting on Settings > Integrations holds for mail and chat, 09:00 KST
  by default, or off. When nothing is left, nothing is sent.
- **Same way as the Console**: Core uses the way that is in use on the mail card.
- **Identity for Graph**: Core signs in with its own managed identity. When it differs from the Console's, add a
  second federated identity credential to the app. In the same-tenant setup, also grant the Exchange
  permission to Core's identity.
- **Retry**: a queued security alert is sent again only when it never left Core, such as after a
  temporary sign-in failure, or when Microsoft answered 429. An unanswered request is recorded as
  ambiguous and is not repeated.
- **Settings outage**: when the settings store does not answer, Core uses the last settings it read.
- **One template**: `alert_mail.rs` in the shared cloud adapter renders the mail for Core and the preview
  for Settings > Integrations. It loads nothing from outside and escapes every value.
  The mail names the check that reported the problem, shows the host that the button opens, and says
  that FDAI never asks for a password or an approval by mail. A relay receives the
  same mail as `body_html` next to `body_text`.
- **Language**: an operator picks Korean or English above the preview. Times are Korea time in a Korean mail
  and UTC in an English one.
- **Console link**: Core uses `FDAI_CONSOLE_PUBLIC_URL`, then `FDAI_CONSOLE_ORIGIN`, then the address the
  Console had when an operator last saved the alert email settings. Without any of them the mail has no
  button, and the preview offers to save the address.

#### Check, save, and test

**Check and save** signs in once from the Console and once from Core with the entered values, and sends
nothing. The connection is saved only when the Console can sign in. A failed check names the cause, and
an Owner can still save despite it. **Check again** repeats the check for the saved connection. The
Console checks the operator's role first and then calls Core with the shared control token
(`FDAI_OPERATOR_CONTROL_TOKEN`). Exchange RBAC grants do not appear in the token, so the check reports
the mailbox permission as not confirmed. **Send test mail** sends one real message from the
Console through the saved settings and records the result. The card shows "Connected" only while the
last test mail through the current settings was accepted. Acceptance is not proof of delivery.

A Console that runs on a workstation has no managed identity, so the check fails there and says so.
Attachments over 3 MB in total are refused before sending.

## 8. Fallback and kill-switch interaction

- The emergency stop halts automatic execution. It doesn't stop alerts.
- When every channel fails, the alert is still in the database and visible in the Console.

**Not built.** An alert about a channel that stopped working, sent through another channel.

## 9. Fork vs upstream split

| Item | In this repository | Set by the deployment |
|------|--------------------|-----------------------|
| Slack, Teams, Telegram, webhook, and e-mail senders | Yes | Addresses and credentials |
| Slack chat | Yes | The Slack app and the map of users |
| Telegram chat | Yes | The bot token and the connected chat |
| Approval in the Console | Yes | The people with the Approver role |
| E-mail through Microsoft 365 or a relay ([7.2](#72-report-and-alert-email-go-through-microsoft-365)) | Yes | Mailbox and recipients |
| Paging, SMS, Direct Line, and approvals in Slack or Teams | No | - |

## 10. Open decisions

- [ ] Whether the routing file gets a reader in Core or is removed.
- [ ] Whether the general webhook needs a signature.
- [ ] Whether an approval in Teams or Slack is still wanted, and how it proves the person's identity.

## 11. Localization (L2)

- An operator picks Korean or English for the alert e-mail in the Console.
- Slack, Teams, and Telegram alerts use the language of the alert e-mail. A check that has only an English text
  keeps it, below a Korean frame.
- Ids, severities, and resource names stay the same in every language.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/channels-and-notifications.md) |
