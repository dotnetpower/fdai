---
title: Approve a change
description: Read an approval request, check its safeguards, and decide in the Console.
---

# Approve a change

When a change needs a person, FDAI stops and waits for a decision. You decide in the Console. This guide shows what a
request contains, what to check, and what happens after your decision.

The approval screen belongs to the Standard and Enterprise editions. Lite does not change resources, so it has no
approval requests.

## Find the requests

Open **Operations > Approval requests**. The list has two kinds of requests:

| Kind | What an approval does |
|------|------------------------|
| **Takes effect** | The approved action can really run |
| **Practice** | FDAI records your answer to improve its judgment. No resource changes |

Requests that take effect come first. The filter **Ends within 15 min** shows what is urgent.
Teams, Slack, and Telegram bring alerts and cannot carry an approval.

## Check before you approve

Select a request and read it in this order:

1. **Resource and action.** Is it the right resource, and is this what you want?
2. **Why it was asked.** Which problem does it solve?
3. **What each decision does.** Compare the result of an approval with doing nothing.
4. **Safeguards.** Look for the way back, the stop condition, the reach, and the dry run. **Not recorded** means that
   FDAI does not have it, so ask before you approve.
5. **Freeze.** During a freeze period only an owner can approve, and the change then runs at once.

If something is unclear, reject the request or ask about it in the chat. You can always ask for it again.

## Decide

1. Write a reason if you want. It is optional.
2. Select **Approve** or **Reject**.
3. Confirm the resource and the effect once more.

| Decision | What happens |
|----------|--------------|
| Approve | FDAI checks the request again and runs it under a separate account, not in your browser |
| Reject | The request ends and nothing changes |
| No answer | The request is rejected when its time is over. Silence is never an approval |

You need the Approver or Owner role. You cannot approve a request that you made yourself. The only exception is a
restart, when an owner has allowed that in the runtime policies.

## Check the result

Open **Trace** in the request. It shows the run and the result check. The approval alone does not mean that the change
worked. The [audit log](read-audit-log.md) keeps who decided, when, and why.

## Next steps

| To learn about | Read |
|----------------|------|
| Why this change needs approval | [Risk tiers](../concepts/risk-tiers.md) |
| How approvals and alerts reach you | [Approvals and channels](../concepts/approvals-and-channels.md) |
| What happened after your decision | [Read the audit log](read-audit-log.md) |
| A rule that keeps creating requests you reject | [Turn off a rule or accept an exception](override-a-rule.md) |
