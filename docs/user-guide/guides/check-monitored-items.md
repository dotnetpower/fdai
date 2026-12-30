---
title: Check what FDAI monitors
description: Confirm that signals are being collected, see the 50 mandatory monitoring items, and find out which ones work right now.
---

# Check what FDAI monitors

After you [set the monitoring scope](set-monitoring-scope.md), check three things in order: whether
FDAI can collect signals, what it watches for, and which items work right now. A listed item isn't
necessarily a working one, so don't stop at the list.

The screenshots come from a test environment. Your counts and states will differ, and the layout
can change slightly by release.

## Step 1: Check collection readiness

Select the gear icon, then **Monitoring Scope**, and scroll to the readiness card below
**Azure scope**. It shows nine kinds of signal, each with the Azure role or permission it needs.

![The collection readiness card. Eight of nine areas are Healthy and Log Analytics is Not measured.](images/console-monitored-items/collection-readiness.en.png)

| Area | Needed for |
|------|------------|
| Inventory (ARM / Resource Graph) | The list of your Azure resources |
| RBAC role assignments | Who has access to what |
| Azure Policy | Policy compliance |
| Defender for Cloud | Security assessments |
| Activity Log | Changes made to Azure resources |
| Log Analytics | Sign-in, app, and resource logs |
| Azure Monitor metrics | Usage and performance |
| Cost Management | Spending |
| Entra ID and private AKS | Directory events and private clusters |

- **Healthy**: FDAI is collecting this signal.
- **Not measured**: FDAI hasn't observed a result yet. It doesn't mean everything is fine.
- **Any other state**: read the reason under the area name. When a copy button appears, it copies an
  Azure CLI command for your Azure administrator to review, fill in, and run.

## Step 2: See the monitored items

Select the shield icon (**Governance**), open **Operating rules**, then select the
**Mandatory monitoring** tab. These are the Azure security events that FDAI always watches for:
**35 core** and **15 extended** items.

![The Mandatory monitoring tab. The settings to complete come first, then the list with a name, a condition, and a current state for each item.](images/console-monitored-items/monitored-items.en.png)

**Set these up first** lists the settings that affect the most items. Below it, filter the items by
state, area, group, or priority, or search by ID or name. Select an item to see its details.

![Details of item AL-03: when it alerts, its state now, and what is missing.](images/console-monitored-items/item-detail.en.png)

| Detail | What it tells you |
|--------|-------------------|
| It alerts when | When FDAI reports the event |
| State now | Whether the item works, and what to change if it doesn't |
| What must be in place | Settings in Azure that the item depends on |
| Details | The Azure operations, logs, attack techniques, and ID of the item |

> **`[shadow]` doesn't mean the alert is a test.** Every item starts in observe-only mode so you can
> review false positives first. Treat the event itself as real until you've checked it.

### What the states mean

| State | Meaning | What to do |
|-------|---------|------------|
| **Running** | FDAI is evaluating the item and found nothing | Nothing |
| **Problem found** | FDAI found something that breaks the rule | Open the item and fix it |
| **Needs setup** | A required setting, such as an allowlist, is empty | Ask your FDAI administrator to fill it in |
| **Not running** | A required log had no rows in the last 24 hours, or the item is turned off by policy | Read the reason in the details |
| **Not enough data** | FDAI hasn't collected a result yet or is still learning what's normal | Check step 1, then wait for the next check |
| **Unknown** | The monitoring service didn't answer | Try again later. It doesn't mean everything is fine |

## Step 3: Check what works right now

On the **Mandatory monitoring** tab, select **Detection readiness**. The
**Mandatory monitoring readiness** card shows how many items work and what is stopping the rest.

![The readiness card. 10 of 35 core and 12 of 15 extended controls work, followed by the causes that stop the most items.](images/console-monitored-items/working-state.en.png)

1. Compare the working count with the total for core and extended items.
2. Work through **What is stopping the rest** from the top. Causes that stop the most items come
   first, so one fix often restores several items.
3. Follow the fix shown under each cause. Select an ID to open that item's details.
4. After a fix, wait for new data to arrive, then select **Refresh**.

Example: `No logs arrived in the last 24 hours: AuditLogs` stops 6 items in the screenshot. An
administrator adds one diagnostic setting in Microsoft Entra ID, and those items can start working
once logs arrive.

## Fix the most common causes

| Cause | Fix | Who does it |
|-------|-----|-------------|
| No deployment identities listed | Add your deployment pipeline identities to `cicd_principals` | FDAI administrator |
| No approved key readers listed | Add the people and automation allowed to read keys to `allowed_key_callers` | FDAI administrator |
| No logs arrived: `AuditLogs` or `SigninLogs` | Export Microsoft Entra ID logs to your Log Analytics workspace | Entra administrator |
| No logs arrived: another table | Turn on diagnostic settings for that resource type. If you don't use the service, no logs is expected | Azure administrator |

The allowlists are part of FDAI's monitoring policy, which your administrator sets for the
deployment, not in the console. For the format, see
[Mandatory security monitoring](../../roadmap/rules-and-detection/mandatory-security-monitoring.md).

## The 50 monitored items

IDs that start with `AL` mostly come from the Azure activity log, `PQ` items are periodic checks,
and `EX` items cover everything else. The names here are shortened, so use the ID to find an item in
the console.

### Identity, sign-in, and permissions

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| AL-06 | Azure role assignment | High |
| AL-12 | Root privilege elevation (elevateAccess) | High |
| AL-13 | Custom role definition change | Medium |
| AL-26 | Federated credential added to a managed identity | High |
| AL-27 | Subscription management delegated to another tenant (Lighthouse) | High |
| EX-01 | Entra sign-in anomaly | High |
| EX-02 | Successful single-factor sign-in without MFA | High |
| EX-07 | Service principal credential, owner, or consent change | High |
| EX-08 | Service principal sign-in from an unusual IP | Medium |
| EX-13 | Entra privileged directory role assigned | High |
| EX-14 | MFA method or Temporary Access Pass registered by an admin | High |
| EX-15 | Domain federation or cross-tenant trust changed | High |

### Keys, credentials, and secrets

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| AL-01 | Publish profile download | High |
| AL-02 | Publishing credentials lookup | High |
| AL-03 | App configuration and settings list | Medium |
| AL-04 | Function host keys lookup | High |
| AL-19 | Azure OpenAI key lookup or regeneration | High |
| AL-21 | Storage account keys lookup | Medium |
| AL-23 | AKS admin credential or remote container command | High |
| AL-25 | Key Vault access policy change, delete, or purge | High |
| AL-29 | Data store, messaging, registry, VPN, or IoT key lookup | Medium |
| EX-03 | Key lookup soon after a role assignment | High |
| EX-09 | Key Vault secret access anomaly | Medium |

### Remote execution and app changes

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| AL-05 | App Service start action | Medium |
| AL-07 | VM Run Command execution | High |
| AL-09 | New App Service or deployment slot creation | Medium |
| AL-11 | VM Run Command resource creation | Medium |
| AL-18 | App Service SCM/FTP Basic Auth enabled | High |
| AL-28 | Automation runbook, webhook, or deployment script change | Medium |
| PQ-01 | A stopped app still gets traffic or uses CPU, or an app spikes overnight | High |
| PQ-03 | App files or settings changed outside the deployment pipeline | High |

### Network exposure and data leaving Azure

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| AL-10 | Network exposure change | High |
| AL-22 | Disk or snapshot export link issued | High |
| AL-30 | WAF or firewall policy weakened or deleted | High |
| EX-04 | Unusual outbound internet traffic | Medium |
| PQ-02 | Periodic check for new slots, firewall and NSG changes, public IPs, and Basic Auth | High |

### Protection weakened or resources deleted

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| AL-14 | Diagnostic settings deletion | High |
| AL-15 | Policy assignment deletion | High |
| AL-16 | Resource lock deletion | Medium |
| AL-17 | Defender for Cloud plan downgraded to Free | High |
| AL-24 | Backup deleted or backup protection weakened | High |
| AL-32 | Log store deleted, purged, or shortened | High |
| EX-11 | Required Defender for Cloud plans are on | High |
| EX-12 | Mass resource deletion in a short window | High |

### AI usage and cost

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| AL-08 | New Azure OpenAI or Cognitive Services account | High |
| AL-20 | Unapproved Azure OpenAI model deployment | High |
| AL-31 | Unapproved GPU or high-cost compute | High |
| EX-06 | Short-term cost spike alert and containment | Medium |
| EX-10 | Azure OpenAI usage, error, and new IP anomaly | High |

### Alert delivery

| ID | What FDAI watches for | Priority |
|----|-----------------------|----------|
| EX-05 | Real-time alerts for high-priority operations | High |
## Next steps

| To learn about | Read |
|----------------|------|
| How to change which subscriptions are observed | [Set the monitoring scope](set-monitoring-scope.md) |
| What each console area shows | [Work in the operator console](use-console-operations.md) |
| How to trace a decision from start to finish | [Read the audit log](read-audit-log.md) |
