---
title: "5. Alerts and detection"
description: Clear the alerts that piled up and find the threats that cannot be detected yet.
---

# 5. Alerts and detection

With too many alerts, you can miss the important one. Clear them on the Alert Quality screen, and use the
Detection Readiness screen to find the threats you cannot see yet.

## Clear the alerts

1. Open **Operations > Alert & Detection Quality**.
2. Turn on **Group** to collect the same alerts in one row.
3. Open the critical rows first and read them.
4. Mark an alert as **Acknowledged** while you work on it, and as **Resolved** when it is done.

![Alerts, grouped](images/alerts.en.webp)

| Card | Meaning |
|------|---------|
| Alerts to check | Alerts that nobody has handled yet. They cover all topics, not only security. |
| Handled alerts | Alerts that were acknowledged or resolved. |
| Kinds with repeated alerts | Kinds of alerts that came more than once in the last 7 days. |
| Analyzer signals | Signals from the configuration checks. |

The **By kind** tab shows which alerts come most often. Fix the cause of the most frequent kind first, and the
total goes down quickly. **Alerts of deleted resources** lists the alerts of resources that no longer exist.

## Find threats that are not detected

**Operations > Detection Readiness** shows whether 15 typical threats can be detected now.

![Detection status by threat](images/detection.en.webp)

**Not detected** does not mean that there is no threat. It means that the needed records do not arrive, so
FDAI cannot tell.

1. Select a threat that is **Not detected**.
2. Read which logs it needs.
3. Connect those logs. You can turn on many of them under **Settings that monitoring needs** in the
   [mandatory monitoring](operating-rules.md#check-the-mandatory-monitoring).
4. The status changes by itself when records arrive. There is no button to press.

![Detail panel of one threat](images/detection-detail.en.webp)

From the detail panel you can go to the Mandatory monitoring tab of the operating rules.

## Common problems

| Situation | What to check |
|-----------|---------------|
| The number of alerts to check does not go down | Find the most frequent kind under **By kind** and fix its cause first. |
| Almost every threat is not detected | This is normal right after an installation. Connect the sign-in logs and the activity log first. |
| It says **No resources in scope** | The monitoring scope has no resource that this threat applies to. |

## Next steps

| To learn about | Read |
|----------------|------|
| Receiving alerts in Teams or by mail | [Settings](settings.md) |
| Handling an alert that became an incident | [Respond to incidents](incidents.md) |
