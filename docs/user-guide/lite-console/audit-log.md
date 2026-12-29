---
title: "9. Audit log"
description: Find and export the records that FDAI keeps, and check that they were not changed.
---

# 9. Audit log

The audit log keeps everything that FDAI saw and decided. Use it when you have to explain what happened and
when, or hand in evidence.

## Find a record

1. Open **Evidence & Audit > Audit Log**.
2. Choose the period first: today, the last 7 days, or the last 30 days.
3. Search by resource name, text, or tracking ID.
4. If needed, filter by agent and severity too.

![Audit log list](images/audit.en.webp)

| Card | Meaning |
|------|---------|
| All records | The number of all stored records. |
| Approval · Blocked | Approval requests and risk checks. |
| Action · Undo | Planned actions and prepared ways to undo them. In Lite, no resource was really changed. |
| Record check | Whether a record was changed after it was stored. |

Turn on **Group repeats** to collect the same records in one row.

## Look at one record

Select a record to see who decided what, and by which rule.

![Detail panel of one record](images/audit-detail.en.webp)

- **Details**: the agent that recorded it, the rule, the severity, and whether a resource was changed.
- **Related records**: other records of the same event.
- **Show all steps**: opens the Execution Trace screen.

## Export evidence

1. Set the period and the filters so that only the records you need remain.
2. Create a file with **Export**, or select **Print**.
3. If you need only one record, use **Copy and save** in its detail panel.

An exported file contains resource names. Check it before you send it outside your company.

## Common problems

| Situation | What to check |
|-----------|---------------|
| You cannot find a record | Choose a longer period and reset the filters. |
| There are too many records | Most of them are checks. Narrow them down to **Approval · Blocked** or **Action · Undo**. |
| The record check reports a problem | Do not delete or edit any record. Tell your administrator at once. |

## Next steps

| To learn about | Read |
|----------------|------|
| Following the steps of one event | [Respond to incidents](incidents.md) |
| Asking about a record | [AI chat](ai-chat.md) |
