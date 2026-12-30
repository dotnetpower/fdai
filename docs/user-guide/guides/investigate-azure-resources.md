---
title: Investigate an Azure resource
description: Find the facts about a resource in the Console and let the chat read Azure for you.
---

# Investigate an Azure resource

When a resource looks wrong, you first need facts: its state, who changed it, and whether Azure itself had a problem.
This guide shows where to look in the Console and what the chat can read from Azure for you.

> **Reading only:** An investigation never changes Azure. FDAI reads with an account that is separate from the one
> that makes approved changes.

## Start with the records

1. Press `Ctrl+K` (`Cmd+K` on a Mac) and type the name of the resource.
2. Open it. The panel shows its subscription, its state, and what is connected to it.
3. Select **Ask in chat** to continue with a question about this resource.

## Ask in the chat

The chat reads the stored records first. If they do not hold the answer, FDAI looks into Azure step by step and shows
what it is reading. This can take a few minutes.

| You want to know | Example |
|------------------|---------|
| Settings and state | Is public access turned on for this storage account? |
| Who changed it | Who stopped vm-example-01 yesterday? |
| Metrics | When was the CPU of this database highest this week? |
| Logs | Which errors did this app write in the last hour? |
| Rights | Who has the Owner role in this subscription? |
| Azure health | Did Azure have a problem in this region last night? |
| Cost | Which service got more expensive this month? |
| Expiry | Which certificates end within 30 days? |
| Kubernetes | Why does this pod keep restarting? |

Name the resource and the period. If several resources have the same name, add the resource group.

## Read the answer correctly

- **Time.** The answer says when a value was observed. An answer about five minutes ago is only about five minutes ago.
- **Could not be read.** This is not a sign that all is well. The account may lack a role, or the log is not
  collected.
- **A part of a list.** When a list is cut, the answer says so. Ask for a shorter period or one resource group.
- **Settings are not traffic.** An open port in the rules does not prove that somebody can connect.

## What FDAI can and cannot read

FDAI reads only the subscriptions in the [monitoring scope](set-monitoring-scope.md) and only what its reader account
may see. If an answer names a missing role or log, an administrator can add it. An owner finds the
missing roles in **Settings > System Diagnostics**.

## Next steps

| To learn about | Read |
|----------------|------|
| The Resources screen, with pictures | [6. Resources, outcomes, and AI cost](../lite-console/resources-and-outcomes.md) |
| Better questions and what an answer contains | [Ask FDAI in conversation](use-operator-conversations.md) |
| From facts to a cause | [Root-cause analysis](../sre/root-cause-analysis.md) |
| Investigation as part of incident work | [Triage and investigation](../sre/triage-and-investigation.md) |
| The design of Azure reads | [Azure read investigations](../../roadmap/interfaces/azure-read-investigations.md) |
