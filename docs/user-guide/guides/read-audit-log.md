---
title: Read the audit log
description: Learn what one audit record tells you and how to follow a symptom back to its cause.
---

# Read the audit log

The audit log keeps everything that FDAI saw, decided, and did. Nothing in it can be changed later. This guide shows
what one record tells you and how to get from a symptom to its cause.

For the buttons of the screen with pictures, see
[Audit log](../lite-console/audit-log.md) in the Lite console manual.

## What a record tells you

Open **Evidence > Audit log** and select a record. The panel shows these items first:

| Item | What it tells you |
|------|-------------------|
| Recorded by, or Person in the record | Which agent wrote the record, or which person made the decision |
| Rule | The rule that was applied |
| Severity | How serious the event was |
| Resource changed | Whether a resource was really changed |
| How FDAI may act | Whether FDAI only watched or was allowed to act |
| Record check | Whether the record is the same as when it was stored |

When the record belongs to a change, it also shows the plan, the run, the result check, and the close. The folded
part at the bottom holds the correlation ID, the rule ID, the approval ID, and the check value (SHA-256).

## Follow a symptom to its cause

1. Search the audit log for the name of the resource, and set the period to the time of the problem.
2. Open the newest record that fits.
3. Look at **Related records**. They belong to the same event, also when another agent wrote them.
4. Select **Show all steps** to open the execution trace. It shows detection, decision, approval, run, and result
   in order.
5. For an incident, select **Open root cause**. It separates what the records prove from what is only a clue.

A change that somebody made outside FDAI appears only when FDAI receives the activity log of that subscription. If
nothing is there, check the [monitoring scope](set-monitoring-scope.md) first.

## Read the result correctly

| What the record says | Was a resource changed? | What to check |
|----------------------|-------------------------|---------------|
| Completed | Yes | The result check and the way back |
| Rejected, or expired | No | Who rejected it, or when the time was over |
| Blocked | No | The rule or the missing safeguard that stopped it |
| Watched only | No | What FDAI would have proposed |
| Undone | It was changed and then restored | What is still different |

If a record that you expect is missing, do not read that as a success. Extend the period first, then tell your
administrator.

## What is not in the audit log

The audit log holds decisions and who made them. It never holds passwords, tokens, or the contents of your data. For
log lines and metrics, open the resource or ask in the [chat](use-operator-conversations.md).

## Next steps

| To learn about | Read |
|----------------|------|
| The Audit log screen, with pictures | [9. Audit log](../lite-console/audit-log.md) |
| The decisions that write approval records | [Approve a change](approve-change.md) |
| Why some records only watch | [Observe, then enable changes](../concepts/shadow-then-enforce.md) |
| A rule that keeps reporting something you accept | [Turn off a rule or accept an exception](override-a-rule.md) |
| Storage and retention | [Observability and Detection](../../roadmap/rules-and-detection/observability-and-detection.md) |
