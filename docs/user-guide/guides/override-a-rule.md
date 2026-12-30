---
title: Turn off a rule or accept an exception
description: Choose between an exemption for one resource and turning a rule off, and check the result.
---

# Turn off a rule or accept an exception

Sometimes a rule is right in general but does not fit one resource, or you do not need the rule at all. FDAI has two
ways for this: an exemption for one resource, or a switch for the whole rule. This guide helps you choose.

## Choose the smallest step

| Situation | Use | Who can do it |
|-----------|-----|---------------|
| One resource cannot be fixed now | An exemption for that resource, for up to 90 days | Approver or Owner |
| The rule does not fit your environment at all | Turn the rule off | Owner |
| The same alert comes too often | Look at the alert first, in [Alerts and detection](../lite-console/alerts-and-detection.md) | Everybody can look |

Neither of them gives FDAI more rights. An exemption or a rule that is off never makes a change run without approval.

## Register an exemption

1. Open **Governance > Operating rules** and the **To fix** tab.
2. Select the problem, then **Request an exemption**.
3. Choose the resource and the period: 7, 30, or 90 days.
4. Write the reason, with at least 8 characters. Others will read it later.
5. Select **Register**.

The exemption applies to exactly one resource. You cannot register one for a whole subscription. When its time is
over, FDAI checks the resource again by itself. To end it earlier, open the exemption and select
**End the exemption**.

Some rules report attacks and take no exemption. The Console says so, and you can only turn the whole rule off.

## Turn a rule off

1. Open **Governance > Operating rules** and the **Detection rules** tab.
2. Find the rule and use its switch.
3. Check **Change log** to see that the change was recorded.

Findings of a rule that is off are hidden from the list. The list says how many are hidden, so they are not forgotten.
Rules marked **In Azure** are changed in Azure.

## Check the result

- The resource is gone from **To fix**, and other resources with the same problem are still there.
- The list of exemptions shows the right resource, reason, and end date.
- The [audit log](read-audit-log.md) shows who did it and when.

## When to change the rule instead

If you register the same exemption for many resources, the rule itself does not fit. Turn it off, or ask the people
who maintain the rule catalog to change it.

## Next steps

| To learn about | Read |
|----------------|------|
| The Operating rules screen, with pictures | [4. Operating rules and security checks](../lite-console/operating-rules.md) |
| How FDAI decides what needs approval | [Risk tiers](../concepts/risk-tiers.md) |
| How to see who changed a rule | [Read the audit log](read-audit-log.md) |
| The design of exemptions | [Exemption Workflow](../../runbooks/exemption-workflow.md) |
