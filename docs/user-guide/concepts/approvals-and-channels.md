---
title: Approvals and channels
description: See where alerts and approval requests arrive, and why a message can never approve a change.
sidebar:
  order: 7
---

# Approvals and channels

FDAI brings two kinds of messages to people: alerts that inform you, and requests that need your decision. This page
explains where each of them arrives, and why a message can never be used as an approval.

## Where messages arrive

| Channel | Alerts | Questions to FDAI | Approvals |
|---------|--------|-------------------|-----------|
| Console | Yes | Yes | **Yes** |
| Teams | Yes | No | No |
| Slack | Yes | Yes | No |
| Telegram | Yes | Yes, in your own chat only | No |
| Mail | Yes, by severity | No | No |

You set up the channels in **Settings > External integrations**. For the steps, see
[Settings](../lite-console/settings.md) in the Lite console manual.

## Why approvals stay in the Console

An approval has to prove who gave it. In the Console you are signed in with your Microsoft account, and the server
checks your role with each request. A forwarded or leaked message proves nothing, so FDAI accepts no approval from it.

## What happens to an approval request

![FDAI stops a change that needs a person and stores exactly what it wants to do. The request appears in the Console, where a signed-in approver or owner decides. After an approval, FDAI checks the stored change, the time, and the approval again. Only then does a separate account run the change, and FDAI checks the result. A rejection, a passed deadline, or a failed check changes nothing. Every outcome is kept in the audit log.](../../diagrams/generated/fdai-approvals-and-channels-01.en.svg)

1. FDAI stops the change and stores exactly what it wants to do.
2. The request appears in **Operations > Approval requests**.
3. An approver or an owner checks and decides it.
4. FDAI checks the stored change, the time, and the approval again.
5. A separate account runs the approved change, and FDAI checks the result.

The person who asked for a change cannot approve it. The only exception is a restart, when an owner has allowed that
in the runtime policies. The Console never holds the account that makes the change.

## When nobody answers

Each request has a deadline. When it passes, the request is rejected and nothing changes. The filter
**Ends within 15 min** on the approval screen shows what is urgent. If the change is still needed, ask for it again.

During a freeze period, only an owner can approve a change that takes effect.

## Who receives alerts

A channel message goes to everybody in the connected Teams channel, Slack channel, or Telegram chat, so choose a
channel that only the right people can read. Mail goes to the addresses that you enter. You can also name a person for
each agent, who then receives the alerts of that agent.

## Next steps

| To learn about | Read |
|----------------|------|
| Checking and deciding a request | [Approve a change](../guides/approve-change.md) |
| Connecting Teams, Slack, Telegram, or mail | [10. Settings](../lite-console/settings.md) |
| How FDAI decides what needs approval | [Risk tiers](risk-tiers.md) |
| Which agent does what | [Agents and self-healing](agents-and-self-healing.md) |
| The design of channels, including planned ones | [Channels and Notifications](../../roadmap/interfaces/channels-and-notifications.md) |
