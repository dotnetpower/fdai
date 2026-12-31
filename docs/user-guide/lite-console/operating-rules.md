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
5. Select **Check again**. FDAI reads the resources from Azure again and shows the result here after a few minutes.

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
| Mandatory monitoring | Alerts of the 50 controls you always need to watch, and the settings they need. |
| Standards | How well you meet each security and operations standard. |
| Vulnerabilities | The vulnerabilities found in your environment, by place. |
| Azure recommendations | What Azure itself recommends. |

## Check the mandatory monitoring

The **Mandatory monitoring** tab shows the 50 controls you always need to watch, grouped by area: accounts, keys,
apps, network, and AI and cost.

![Alerts and controls of the mandatory monitoring](images/rules-monitoring.en.webp)

1. Start with the **Newest alerts** and the red controls. The number next to a name counts alerts that nobody has
   checked yet.
2. Acknowledge the alert if it was your own work. If you do not know it, follow the steps to look into it.
3. Under **Settings that monitoring needs** at the bottom, select a row that says **Off** or **Needs setup**.
4. Read what changes, the needed role, and the cost, then select **Review and turn on**. You can take a setting
   back with **Undo**.

A Contributor or higher can turn on logs. Only an Owner can turn on budgets, policies, and Defender plans. The
person also needs the Azure role that the screen names. Without it, copy the request on the screen and send it to
the person in charge.

**Cannot check** means that there was not enough data to judge. It does not mean that you are safe.

## Turn a rule on or off

![Detection rules with their switches](images/rules-list.en.webp)

The numbers on the **Detection rules** tab count rules, not problems. Use the switch on the right to turn a rule
on or off. Only an Owner can do this, and each change is kept in the **Change log**. Rules that are managed in
Azure have no switch, so change them in Azure.

Do not turn off a rule only because it sends many alerts. It is safer to find out in
[Alert Quality](alerts-and-detection.md) why they repeat.

## Fix vulnerabilities

The **Vulnerabilities** tab of the operating rules draws where the vulnerabilities are and how many there are. One
tile is one vulnerability.

![Vulnerabilities drawn by place](images/rules-vuln.en.webp)

1. See at the top whether a vulnerability is used in real attacks.
2. Open **Do first** for each place. One fix often removes many vulnerabilities.
3. After the fix, check that the number went down in the next scan.

The public vulnerability lists arrive every 6 hours. Select **Update CVE list** to get them now, and change the
interval under **List settings**.

## See the exposure risk

**Operations > Vulnerability & Exposure Risk** shows each risk in detail.

![Vulnerabilities and exposure risk screen](images/vulnerabilities.en.webp)

This order helps you see the urgent ones first:

1. **Used in real attacks**: vulnerabilities known to be used by attackers. Fix these before anything else.
2. **Places open to the outside**: resources with public access turned on, or deployed code.
3. **Confirmed vulnerabilities**: start with the ones that are deployed.
4. **Exposure and settings**: places at risk because of a setting, not a vulnerability.

Turn on **Group** to collect the same problem in one row. The other tabs show the Entra ID analysis, the
Subscription Security Guard, and the Advisor security advice.

## See the baseline settings

**Operations > Baseline settings** shows whether each resource meets the rules.

![Check results of the baseline settings](images/baselines.en.webp)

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
| You fixed an item, but it is still listed | Select **Check again**. The answer says how many places still have the problem, or why FDAI could not check. |
| The switch does not move | You need the Owner role. |
| Many results are not judged | See in **Settings > Monitoring Scope** whether a log or a permission is missing. |

## Next steps

| To learn about | Read |
|----------------|------|
| Reducing repeated alerts | [Alerts and detection](alerts-and-detection.md) |
| Results by rule | [Resources, outcomes, and AI cost](resources-and-outcomes.md) |
