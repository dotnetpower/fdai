---
title: Work in the Console
description: Find the right screen of the FDAI Console, see what each edition adds, and learn which buttons change something.
---

# Work in the Console

The Console shows what FDAI found, what it plans to do, and why. This page helps you find the right screen and
tells you which buttons only look and which ones change something.

For pictures and steps, use the [Lite console manual](../lite-console/README.md). Every edition has the screens it
describes.

## Find the right menu

| Menu | Open it when |
|------|--------------|
| Overview | You want to know if there is something to do now, or how things are going |
| Operations | You handle incidents, vulnerabilities, alerts, approvals, or running work |
| Agents | You want to see which agent does what, and who receives its alerts |
| Governance & Knowledge | You work with rules, the resource map, change policies, or documents |
| Evidence | You need the cause, the steps, or the record of something that happened |
| Settings (the gear) | You set the scope, people, alerts, or AI models |
| AI Chat | You want to ask a question in your own words |

If you know the name of a screen or a resource, press `Ctrl+K` (`Cmd+K` on a Mac) and type it.

## What each edition adds

An installation shows only the screens of its edition. If this site describes a screen that you do not see, your
edition does not include it.

| Edition | Main screens it adds |
|---------|----------------------|
| Lite | Monitoring, incidents, rules, alerts, agents, audit log, chat, and settings |
| Standard | Approvals, change management and the change calendar, automation, ontology, system map, and reports |
| Enterprise | Cost governance, code security, code repositories, and operating documents |

## What a button can change

FDAI does not change Azure by itself just because a screen is open. Look for these three kinds of buttons:

| Kind | Examples | What happens |
|------|----------|--------------|
| Record | Write a note, name an owner, acknowledge an alert | Only the records of FDAI change |
| Request and approval | Request a change, approve, reject | FDAI checks the request again. An approved change runs under a separate account, not in your browser |
| Azure setting | Receive logs, set a budget, turn on a Defender plan, create an AI model | The screen shows the change and its cost first. It is applied after you confirm, and only if your role allows it |

An unanswered approval is never treated as a yes. For the approval steps, see [Approve a change](approve-change.md).

## What each role can do

| Task | Reader | Contributor | Approver | Owner |
|------|--------|-------------|----------|-------|
| See screens and history | Yes | Yes | Yes | Yes |
| Make drafts and change requests | No | Yes | Yes | Yes |
| Approve and stop in an emergency | No | No | Yes | Yes |
| Manage access and policies | No | No | No | Yes |

The server checks the role with every request. Hiding a button is only a convenience.

## Read a screen correctly

- **Look at the time first.** A quiet list can mean that all is well, or that no new data arrived.
- **Not measured is not zero.** FDAI shows a missing value as missing and never fills it with a sample.
- **Cannot check is not safe.** It means that FDAI did not have enough data to judge.
- **Open the bell for notices.** Reading a notice does not approve anything.

## Next steps

| To learn about | Read |
|----------------|------|
| Every Lite screen, with pictures | [Lite console manual](../lite-console/README.md) |
| Acting on work that waits for you | [Approve a change](approve-change.md) |
| Choosing the subscriptions to watch | [Set the monitoring scope](set-monitoring-scope.md) |
| Who is responsible for each agent | [Agent ownership](../concepts/ownership-and-handover.md) |
| The technical contract of the Console | [Console operations](../../roadmap/interfaces/console-operations.md) |
