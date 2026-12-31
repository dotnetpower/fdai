---
title: "2. Daily check"
description: Use the dashboard and live monitoring to see in a few minutes what needs your attention.
---

# 2. Daily check

Two screens are enough to start the day. The dashboard shows the whole state, and live monitoring shows
what just happened.

## Every morning

1. Open **Overview > Dashboard**.
2. Open the items under **Needs attention now** from the top. They are in order of urgency.
3. See if **Mandatory monitoring**, **Security signs**, or **Rule violations** changed a lot since yesterday.
4. Skim what just happened in **Operations > Live Monitoring**.
5. If something needs work, continue with [Respond to incidents](incidents.md).

## Read the dashboard

![Dashboard with the detail panel of an incident](images/dashboard-detail.en.webp)

| Item | Meaning |
|------|---------|
| Needs attention now | One list of mandatory monitoring, incidents, critical alerts, and critical rule violations. Choose a kind with the tabs, and select an item to see what happened and what to do. |
| Mandatory monitoring | How many of the 50 controls you always need to watch are fine. It also counts those with a problem and those without enough data. |
| Security signs | The number of alerts to check that are about security. |
| Rule violations | The number of results that did not meet a rule in the latest check. **Policy escapes**, the decisions that went outside what the policy allows, are counted here too. |
| Observed Resources | The number of Azure resources that FDAI watches. |
| Well-Architected score | Scores for reliability, operations, security, performance, and cost. The list below shows the improvements that raise them most. |

In **Activity and risk over time**, one point is one record. The higher the point, the more severe it is.
You can choose a period from 15 minutes to 30 days. **Pause** stops new points. When there are many records,
only the latest 2,000 are drawn as points, and the bars below count the rest.

## Read live monitoring

![Activity and the latest events in live monitoring](images/live.en.webp)

- **Activity**: one bar is 15 minutes. A red diamond marks the time an incident opened. Choose 24 hours or 7 days.
- **What just happened**: tabs for incidents, signals, resource changes, and automated checks.
- **Collection status**: tells you if data arrives on time.

If a bar is suddenly high, look at the **Resource Changes** tab for the same time first. A deployment is
often the reason.

## Look back at past changes

**Operations > Change history** shows which days FDAI recorded changes for and which days have no record, for
example from before the installation. In **Fill the missing time**, choose the last week, month, or 3 months to
read that time from the Azure Activity Log. Azure keeps it for 90 days.

- Filled records open no alert and no incident. Changes worth a look are listed for review on the same screen.
- Filling 3 months of a busy subscription can take an hour or longer. You can leave the screen, and stop at any time.
- Select a change to see who made it, when, and whether it succeeded.

## Common problems

| Situation | What to check |
|-----------|---------------|
| The left part of the chart is empty | Only the latest 2,000 records are drawn as points. Choose a shorter period to see more detail. |
| There is no incident but many rule violations | These are settings to fix, not urgent incidents. Work through them in [Operating rules](operating-rules.md). |
| No new record arrives | Check that the chart is not paused, then open **Settings > System Diagnostics**. |

## Next steps

| To learn about | Read |
|----------------|------|
| Handling an incident | [Respond to incidents](incidents.md) |
| Reducing rule violations | [Operating rules and security checks](operating-rules.md) |
