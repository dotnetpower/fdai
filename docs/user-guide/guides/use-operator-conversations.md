---
title: Ask FDAI in conversation
description: Learn how an answer is made, how to read an incomplete one, and what happens when you ask for a change.
---

# Ask FDAI in conversation

You can ask FDAI about your environment in your own words. This guide shows how an answer is made, how to read one that
is incomplete, and what happens when you ask for a change.

For the buttons of the screen with pictures, see [AI chat](../lite-console/ai-chat.md) in the Lite console manual.

> **The chat changes nothing by itself.** It can prepare a request for you. You send it, and a change still needs an
> approval.

## How an answer is made

1. FDAI works out what you want to know, about what, and for which period. One question can have several parts.
2. It looks up the stored records for each part.
3. If the records do not hold the answer, it reads Azure live. You see what it is reading.
4. It writes the answer and checks it against what was found.

## Read an incomplete answer

An answer can be complete for one part and open for another. Read each part for itself.

| You see | What it means |
|---------|---------------|
| **Answered from records** | The answer rests on real records |
| **Sources** | The records that were used. Open them to check |
| **Verified** | The answer passed the comparison with the records |
| A sentence about what could not be read | That part is open. It does not mean that all is well |

Text that appears while the answer is being written can still change. Quote the finished answer only.

## Ask for a change

If you ask FDAI to do something, the answer contains a form with the values that you named. Nothing is sent until you
press its button.

| You ask for | What the form does |
|-------------|--------------------|
| A restart or another change | Sends an approval request. Another person approves it. In Lite, the answer shows the steps to do it yourself |
| An incident | Registers it and starts the investigation. No resource changes |
| A regular report | Schedules a report by mail. This needs the Approver role |
| Something to remember | Keeps it for your own next questions only |
| A support case with Microsoft | Opens a draft. Nothing goes to Microsoft before you confirm |

The server checks your role when you press the button, so a different wording never gives you more rights.

## Ask better questions

- **Name the resource and the period.** "Why was the shop slow yesterday between 14:00 and 15:00?" works better than
  "Why is it slow?"
- **Ask related things together.** For example, ask for the cause and the cost in one question.
- **Ask from the screen.** **Ask about this view** and **Ask in chat** pass on what you are looking at.
- **Choose an agent with `@`** if you want the view of one agent.

## Next steps

| To learn about | Read |
|----------------|------|
| The chat screen, with pictures | [8. AI chat](../lite-console/ai-chat.md) |
| Questions about one resource | [Investigate an Azure resource](investigate-azure-resources.md) |
| What happens to a request | [Approve a change](approve-change.md) |
| Why FDAI holds back instead of guessing | [Agent-driven automation](../concepts/ontology-driven-automation.md) |
| The design of the conversation | [Hierarchical conversation planning](../../roadmap/interfaces/hierarchical-conversation-planning.md) |
