---
title: "6. Resources, outcomes, and AI cost"
description: Check the state of your Azure resources, how well rules are met, and what AI models cost.
---

# 6. Resources, outcomes, and AI cost

The Overview menu has three more screens besides the dashboard. They show the state of your resources, the
operating outcomes, and the AI model cost, and they are useful for a weekly review or a report.

## Check the resources

1. Open **Overview > Resource Inventory**.
2. Start with **Resources to check now**.
3. Select a resource to see its state and the reason.
4. If it says **Last operation failed**, look up the reason in the activity log of the Azure portal.

![Resource Inventory screen](images/resources.en.webp)

There are three views: **Group map**, **Hexagon map**, and **List**. A map is good for an overview, and the list
is good for finding a name. You can also filter by state and type.

**State not provided** is not a problem. Azure does not report a state for that type of resource.

## Check the outcomes

**Overview > Operating Outcomes** shows in numbers how well the rules are met. Choose 1, 7, 30, or 90 days.

![Operating Outcomes screen](images/outcomes.en.webp)

| Card | Meaning |
|------|---------|
| Violations to check | The number of results that do not meet a rule. |
| Approval requests | Requests that were judged to need approval by a person. |
| Rules met | The share of checks that met the rule. |
| Rules that act | The number of rules that act by themselves. Lite only watches, so 0 is normal. |

Select a rule with a low percentage in the table to see which resources do not meet it. Rules that you can fix
in one go, such as tags, raise the percentage fastest.

## Check the AI model cost

**Overview > AI Model Cost** shows how often AI was called and what it cost.

![AI Model Cost screen](images/llm-cost.en.webp)

- **AI calls**: the number of calls and tokens. A token is the unit in which AI counts text.
- **Estimated cost**: calculated from price records. Without a price record it shows **Price unknown**.
- **Handled without AI**: the share of work that rules settled alone. The higher it is, the lower the cost.
- **Reused from cache**: the share of text that was reused instead of being charged in full again.

For a report, use **Export CSV** or **Copy Summary**. See Azure Cost Management for the amount you are really
charged.

## Common problems

| Situation | What to check |
|-----------|---------------|
| A deleted resource is still listed | It disappears after the next collection. Select **Refresh** and look at the update time. |
| A resource is missing | See if its subscription or group is in **Settings > Monitoring Scope**. |
| The cost shows Price unknown | The usage is counted correctly. Only the amount is missing, because the model has no price record. |

## Next steps

| To learn about | Read |
|----------------|------|
| Fixing violations | [Operating rules and security checks](operating-rules.md) |
| Changing the model | [Settings](settings.md) |
