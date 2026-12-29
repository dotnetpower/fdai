---
title: "4. Operating rules and security checks"
description: See which settings and vulnerabilities to fix first, and how to fix them.
---

# 4. Operating rules and security checks

FDAI compares your Azure settings with rules and tells you what to fix. The Operating Rules screen shows what
to fix first. The vulnerability and baseline screens show the check results behind it.

## See what to fix

1. Open **Governance > Operating Rules**. The **To fix** tab opens first.
2. Select the first item in the red **Critical** group.
3. Read **What to do** and **Be careful**. Settings that cannot be undone are named there.
4. Fix the listed **Resources** in Azure.
5. Select **Check again** to confirm the result.

![One item to fix, opened](images/rules-item.en.webp)

You can view the list **By problem**, **By resource**, or as **Attack paths**. An attack path shows how someone
outside could reach important data, step by step.

If there is a reason why you cannot fix it now, select **Request an exemption**. The reason is kept on record.

![Items to fix, ordered by severity](images/rules-todo.en.webp)

## The other tabs

| Tab | Content |
|-----|---------|
| To answer | Questions that a person has to answer because they cannot be checked automatically. They are not problems that were found. |
| Detection rules | All rules that FDAI uses for its checks. |
| Mandatory monitoring | Whether the 50 controls you always need to watch are ready. |
| Standards | How well you meet each security and operations standard. |
| Vulnerabilities | The lists published by Microsoft, CISA, and NVIDIA, with a deadline for each item. |
| Azure recommendations | What Azure itself recommends. |

## Turn a rule on or off

![Detection rules with their switches](images/rules-list.en.webp)

The numbers on the **Detection rules** tab count rules, not problems. Use the switch on the right to turn a rule
on or off. Only an Owner can do this, and each change is kept in the **Change log**. Rules that are managed in
Azure have no switch, so change them in Azure.

Do not turn off a rule only because it sends many alerts. It is safer to find out in
[Alert Quality](alerts-and-detection.md) why they repeat.

## See vulnerabilities and exposure

**Operations > Vulnerability & Exposure Risk** shows the risks in detail.

![Vulnerabilities and exposure risk screen](images/vulnerabilities.en.webp)

This order helps you see the urgent ones first:

1. **Used in real attacks**: vulnerabilities known to be used by attackers. Fix these before anything else.
2. **Reachable from the internet**: places that can be reached directly from outside.
3. **Places open to the outside**: resources with public access turned on.
4. **Confirmed vulnerabilities**: start with the ones that are deployed.

Turn on **Group** to collect the same problem in one row. The other tabs show the Entra ID analysis, the
Subscription Security Guard, and the Advisor security advice.

## See the configuration baselines

**Operations > Configuration Baselines** shows whether each resource meets the rules.

![Check results of the configuration baselines](images/baselines.en.webp)

| Verdict | Meaning |
|---------|---------|
| Security violations | Access, encryption, or permission settings differ from the rule. |
| Operations violations | Tags, logs, or backup settings differ from the rule. |
| Not judged | There was not enough information. It does not mean that the setting is correct. |
| Compliant | The setting meets the rule. |

## Common problems

| Situation | What to check |
|-----------|---------------|
| Thousands of rules look like too much | Look only at the **To fix** tab. The number of rules is not the number of tasks. |
| You fixed an item, but it is still listed | Select **Check again** and wait for the next check. |
| The switch does not move | You need the Owner role. |
| Many results are not judged | See in **Settings > Monitoring Scope** whether a log or a permission is missing. |

## Next steps

| To learn about | Read |
|----------------|------|
| Reducing repeated alerts | [Alerts and detection](alerts-and-detection.md) |
| Results by rule | [Resources, outcomes, and AI cost](resources-and-outcomes.md) |
