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

## Find what is not detected and turn it on

**Operations > Detection Readiness** shows how many of the 50 mandatory controls detect now, what the others
miss, and the button that turns on what they need. The alerts themselves are in the
[mandatory monitoring](operating-rules.md#check-the-mandatory-monitoring) tab of the operating rules.

1. Under **Turn on to detect**, read what is **Not seen** and select **Cost and roles** if you want to know
   more first.
2. Select **Turn on**. A setup window shows what changes, and nothing changes before you confirm there. If
   your account may not change it, **How to turn it on** shows the steps and a text for the administrator.
3. The status changes by itself when records arrive. There is no button to press.
4. Under **More exact**, register your normal work and addresses. These controls detect already, but they
   also report normal work until you do.

**Detection by threat** shows the same result for 15 typical threats.

![Detection status by threat](images/detection.en.webp)

**Not detected** does not mean that there is no threat. It means that the needed records do not arrive, so
FDAI cannot tell. Select a threat to see which controls look for it.

![Detail panel of one threat](images/detection-detail.en.webp)

## Common problems

| Situation | What to check |
|-----------|---------------|
| The number of alerts to check does not go down | Find the most frequent kind under **By kind** and fix its cause first. |
| Almost every threat is not detected | This is normal right after an installation. Connect the sign-in logs and the activity log first. |
| A threat is **Not monitored** | No mandatory control looks for this threat. It is not a fault of your settings. |

## Next steps

| To learn about | Read |
|----------------|------|
| Receiving alerts in Teams or by mail | [Settings](settings.md) |
| Handling an alert that became an incident | [Respond to incidents](incidents.md) |
