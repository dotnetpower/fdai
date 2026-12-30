# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Subscription-wide Mandatory Activity Log Alerts: one rule per control and routing class.
#
# Azure allows 100 Activity Log Alert rules per subscription and the limit cannot be raised, so the
# operations of a control are combined with anyOf instead of one rule per operation.
# azurerm_monitor_activity_log_alert accepts a single operation_name, so the rules use azapi, which
# (unlike a template deployment) still detects drift such as a disabled rule on every plan.
#
# Rule keys are <control>-<class>. The class is a property of the operations, so toggles below change
# the target Action Group in place and never the resource address:
# - immediate: unconditional High -> critical Action Group (Teams + SMS).
# - contextual: High that FDAI must filter first by caller, time, or request body -> FDAI filter
#   Action Group (also direct SMS when var.direct_sms_for_contextual_high = true).
# - standard: Medium -> medium Action Group (Teams + FDAI intake).
#
# var.native_unfiltered_al17_al18_to_critical = false demotes the unfiltered native al-17/al-18 rules to
# medium (noise cut); the filtered KQL rules (pricingTier == Free / allow == true) still page critical.
#
# al-31 (high-volume compute writes) and ex-12..ex-15 have no native rule: FDAI polling and the
# scheduled queries cover them.
#
# Azure rejects a whole rule when it does not know one of its operation names, so every name here is one
# that Azure accepts. al-02 has no native rule for that reason: the Activity Log records the read as
# Microsoft.Web/sites/ListPublishingCredentials, and alert rules refuse that name. FDAI polling and the
# scheduled queries cover it.

locals {
  mandatory_activity_log_rules = {
    "al-01-contextual" = {
      control_id  = "fdai.mon.al-01"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-01 [High]: App Service or slot publish profile downloaded (verify non-CI/CD caller)."
      operations = [
        "Microsoft.Web/sites/publishxml/action",
        "Microsoft.Web/sites/slots/publishxml/action",
      ]
    }
    "al-03-standard" = {
      control_id  = "fdai.mon.al-03"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-03 [Medium]: App Service or slot configuration or application settings listed."
      operations = [
        "Microsoft.Web/sites/config/list/action",
        "Microsoft.Web/sites/slots/config/list/action",
      ]
    }
    "al-04-contextual" = {
      control_id  = "fdai.mon.al-04"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-04 [High]: Azure Functions host keys listed."
      operations = [
        "Microsoft.Web/sites/host/listkeys/action",
        "Microsoft.Web/sites/slots/host/listkeys/action",
      ]
    }
    "al-05-standard" = {
      control_id  = "fdai.mon.al-05"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-05 [Medium]: App Service or slot started (evaluate Stopped state and 00:00-06:00 KST)."
      operations = [
        "Microsoft.Web/sites/start/action",
        "Microsoft.Web/sites/slots/start/action",
      ]
    }
    "al-06-contextual" = {
      control_id  = "fdai.mon.al-06"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-06 [High]: RBAC role assignment created or updated (privileged roles or off-hours/non-allowed caller)."
      operations = [
        "Microsoft.Authorization/roleAssignments/write",
      ]
    }
    "al-07-immediate" = {
      control_id  = "fdai.mon.al-07"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-07 [High/Immediate]: VM or VMSS Run Command executed, or a VM, VMSS, or Azure Arc extension written, or a serial console opened."
      operations = [
        "Microsoft.Compute/virtualMachines/runCommand/action",
        "Microsoft.Compute/virtualMachines/extensions/write",
        "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/runCommand/action",
        "Microsoft.Compute/virtualMachineScaleSets/extensions/write",
        "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/extensions/write",
        "Microsoft.HybridCompute/machines/extensions/write",
        "Microsoft.SerialConsole/serialPorts/connect/action",
      ]
    }
    "al-08-contextual" = {
      control_id  = "fdai.mon.al-08"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-08 [High]: Cognitive Services / Azure OpenAI account created or updated."
      operations = [
        "Microsoft.CognitiveServices/accounts/write",
      ]
    }
    "al-09-standard" = {
      control_id  = "fdai.mon.al-09"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-09 [Medium]: App Service or slot created or modified (check restore-*)."
      operations = [
        "Microsoft.Web/sites/write",
        "Microsoft.Web/sites/slots/write",
      ]
    }
    "al-10-contextual" = {
      control_id  = "fdai.mon.al-10"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10 [High]: Network exposure changed: NSG, database firewall, public IP, or PaaS public access (FDAI checks the request body)."
      operations = [
        "Microsoft.Network/networkSecurityGroups/securityRules/write",
        "Microsoft.Sql/servers/firewallRules/write",
        "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules/write",
        "Microsoft.Network/publicIPAddresses/write",
        "Microsoft.Network/networkSecurityGroups/write",
        "Microsoft.DBforMySQL/flexibleServers/firewallRules/write",
        "Microsoft.Storage/storageAccounts/write",
        "Microsoft.KeyVault/vaults/write",
        "Microsoft.DocumentDB/databaseAccounts/write",
        "Microsoft.Sql/servers/write",
        "Microsoft.DBforPostgreSQL/flexibleServers/write",
        "Microsoft.DBforMySQL/flexibleServers/write",
        "Microsoft.ContainerRegistry/registries/write",
        "Microsoft.ServiceBus/namespaces/write",
        "Microsoft.EventHub/namespaces/write",
      ]
    }
    "al-11-standard" = {
      control_id  = "fdai.mon.al-11"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-11 [Medium]: VM, VMSS instance, or Azure Arc Run Command resource created."
      operations = [
        "Microsoft.Compute/virtualMachines/runCommands/write",
        "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/runCommands/write",
        "Microsoft.HybridCompute/machines/runCommands/write",
      ]
    }
    "al-12-immediate" = {
      control_id  = "fdai.mon.al-12"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-12 [High/Immediate]: Global Admin root elevateAccess invoked."
      operations = [
        "Microsoft.Authorization/elevateAccess/action",
      ]
    }
    "al-13-standard" = {
      control_id  = "fdai.mon.al-13"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-13 [Medium]: Custom RBAC role definition created or modified."
      operations = [
        "Microsoft.Authorization/roleDefinitions/write",
      ]
    }
    "al-14-immediate" = {
      control_id  = "fdai.mon.al-14"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-14 [High/Immediate]: Diagnostic setting, alert rule, alert processing rule, or Action Group deleted (defense evasion)."
      operations = [
        "Microsoft.Insights/diagnosticSettings/delete",
        "Microsoft.Insights/activityLogAlerts/delete",
        "Microsoft.Insights/scheduledQueryRules/delete",
        "Microsoft.Insights/actionGroups/delete",
        "Microsoft.Insights/metricAlerts/delete",
        "Microsoft.AlertsManagement/actionRules/delete",
      ]
    }
    "al-14-contextual" = {
      control_id  = "fdai.mon.al-14"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-14 [High]: Diagnostic setting, alert rule, alert processing rule, or Action Group modified (FDAI filters benign CI/CD reconcile)."
      operations = [
        "Microsoft.Insights/diagnosticSettings/write",
        "Microsoft.Insights/activityLogAlerts/write",
        "Microsoft.Insights/scheduledQueryRules/write",
        "Microsoft.Insights/actionGroups/write",
        "Microsoft.Insights/metricAlerts/write",
        "Microsoft.AlertsManagement/actionRules/write",
      ]
    }
    "al-15-immediate" = {
      control_id  = "fdai.mon.al-15"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-15 [High/Immediate]: Azure Policy assignment deleted or exemption created (guardrail bypass)."
      operations = [
        "Microsoft.Authorization/policyAssignments/delete",
        "Microsoft.Authorization/policyExemptions/write",
      ]
    }
    "al-15-contextual" = {
      control_id  = "fdai.mon.al-15"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-15 [High]: Azure Policy assignment created or modified (FDAI checks enforcementMode and the caller)."
      operations = [
        "Microsoft.Authorization/policyAssignments/write",
      ]
    }
    "al-16-standard" = {
      control_id  = "fdai.mon.al-16"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-16 [Medium]: Azure resource lock deleted."
      operations = [
        "Microsoft.Authorization/locks/delete",
      ]
    }
    "al-17-immediate" = {
      control_id  = "fdai.mon.al-17"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-17 [High/Immediate]: Defender for Cloud pricing tier changed (check Free downgrade)."
      operations = [
        "Microsoft.Security/pricings/write",
      ]
    }
    "al-18-immediate" = {
      control_id  = "fdai.mon.al-18"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-18 [High/Immediate]: App Service or slot SCM/FTP Basic Auth policy modified (check allow=true)."
      operations = [
        "Microsoft.Web/sites/basicPublishingCredentialsPolicies/write",
        "Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies/write",
      ]
    }
    "al-19-contextual" = {
      control_id  = "fdai.mon.al-19"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-19 [High]: Azure OpenAI / Cognitive Services keys listed or regenerated."
      operations = [
        "Microsoft.CognitiveServices/accounts/listKeys/action",
        "Microsoft.CognitiveServices/accounts/regenerateKey/action",
      ]
    }
    "al-20-contextual" = {
      control_id  = "fdai.mon.al-20"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-20 [High]: Azure OpenAI model deployment created or modified (check model and capacity)."
      operations = [
        "Microsoft.CognitiveServices/accounts/deployments/write",
      ]
    }
    "al-21-standard" = {
      control_id  = "fdai.mon.al-21"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-21 [Medium]: Storage account keys listed or regenerated, or a SAS token generated."
      operations = [
        "Microsoft.Storage/storageAccounts/listKeys/action",
        "Microsoft.Storage/storageAccounts/listAccountSas/action",
        "Microsoft.Storage/storageAccounts/listServiceSas/action",
        "Microsoft.Storage/storageAccounts/regenerateKey/action",
      ]
    }
    "al-22-contextual" = {
      control_id  = "fdai.mon.al-22"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-22 [High]: Disk, snapshot, or restore point export link issued (verify allowed caller)."
      operations = [
        "Microsoft.Compute/disks/beginGetAccess/action",
        "Microsoft.Compute/snapshots/beginGetAccess/action",
        "Microsoft.Compute/restorePointCollections/restorePoints/retrieveSasUris/action",
        "Microsoft.Compute/restorePointCollections/restorePoints/diskRestorePoints/beginGetAccess/action",
        "Microsoft.Compute/virtualMachineScaleSets/disks/beginGetAccess/action",
      ]
    }
    "al-23-contextual" = {
      control_id  = "fdai.mon.al-23"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-23 [High]: AKS admin credential read or remote container command run (verify CI/CD caller)."
      operations = [
        "Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action",
        "Microsoft.ContainerService/managedClusters/accessProfiles/listCredential/action",
        "Microsoft.ContainerService/managedClusters/runCommand/action",
        "Microsoft.ContainerInstance/containerGroups/containers/exec/action",
        "Microsoft.App/containerApps/exec/action",
      ]
    }
    "al-24-immediate" = {
      control_id  = "fdai.mon.al-24"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-24 [High/Immediate]: Backup vault or backup item deleted."
      operations = [
        "Microsoft.RecoveryServices/vaults/delete",
        "Microsoft.RecoveryServices/vaults/backupFabrics/protectionContainers/protectedItems/delete",
        "Microsoft.DataProtection/backupVaults/delete",
        "Microsoft.DataProtection/backupVaults/backupInstances/delete",
      ]
    }
    "al-24-contextual" = {
      control_id  = "fdai.mon.al-24"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-24 [High]: Backup vault or backup configuration modified (FDAI checks the soft-delete state)."
      operations = [
        "Microsoft.RecoveryServices/vaults/backupconfig/write",
        "Microsoft.RecoveryServices/vaults/write",
        "Microsoft.DataProtection/backupVaults/write",
      ]
    }
    "al-25-immediate" = {
      control_id  = "fdai.mon.al-25"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-25 [High/Immediate]: Key Vault or managed HSM deleted, or a deleted vault purged."
      operations = [
        "Microsoft.KeyVault/vaults/delete",
        "Microsoft.KeyVault/locations/deletedVaults/purge/action",
        "Microsoft.KeyVault/managedHSMs/delete",
      ]
    }
    "al-25-contextual" = {
      control_id  = "fdai.mon.al-25"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-25 [High]: Key Vault access policy changed (verify CI/CD caller)."
      operations = [
        "Microsoft.KeyVault/vaults/accessPolicies/write",
      ]
    }
    "al-26-contextual" = {
      control_id  = "fdai.mon.al-26"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-26 [High]: Federated credential added to a managed identity (verify CI/CD caller)."
      operations = [
        "Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/write",
      ]
    }
    "al-27-immediate" = {
      control_id  = "fdai.mon.al-27"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-27 [High/Immediate]: Subscription management delegated to another tenant (Azure Lighthouse)."
      operations = [
        "Microsoft.ManagedServices/registrationAssignments/write",
        "Microsoft.ManagedServices/registrationDefinitions/write",
      ]
    }
    "al-28-standard" = {
      control_id  = "fdai.mon.al-28"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-28 [Medium]: Automation runbook, webhook, or deployment script changed."
      operations = [
        "Microsoft.Automation/automationAccounts/runbooks/write",
        "Microsoft.Automation/automationAccounts/runbooks/publish/action",
        "Microsoft.Automation/automationAccounts/webhooks/write",
        "Microsoft.Resources/deploymentScripts/write",
      ]
    }
    "al-29-standard" = {
      control_id  = "fdai.mon.al-29"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-29 [Medium]: Data store, messaging, registry, VPN, or IoT keys listed or regenerated."
      operations = [
        "Microsoft.DocumentDB/databaseAccounts/listKeys/action",
        "Microsoft.DocumentDB/databaseAccounts/regenerateKey/action",
        "Microsoft.Cache/redis/listKeys/action",
        "Microsoft.ServiceBus/namespaces/authorizationRules/listKeys/action",
        "Microsoft.EventHub/namespaces/authorizationRules/listKeys/action",
        "Microsoft.ContainerRegistry/registries/listCredentials/action",
        "Microsoft.Network/connections/sharedKey/action",
        "Microsoft.Network/vpnGateways/vpnConnections/vpnLinkConnections/sharedKeys/default/listSharedKey/action",
        "Microsoft.Devices/iotHubs/listkeys/action",
        "Microsoft.Devices/iotHubs/iotHubKeys/listkeys/action",
        "Microsoft.Devices/provisioningServices/listkeys/action",
        "Microsoft.Devices/provisioningServices/keys/listkeys/action",
      ]
    }
    "al-30-immediate" = {
      control_id  = "fdai.mon.al-30"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-30 [High/Immediate]: WAF policy, Azure Firewall, or firewall policy deleted."
      operations = [
        "Microsoft.Network/applicationGatewayWebApplicationFirewallPolicies/delete",
        "Microsoft.Network/frontDoorWebApplicationFirewallPolicies/delete",
        "Microsoft.Network/azureFirewalls/delete",
        "Microsoft.Network/firewallPolicies/delete",
      ]
    }
    "al-30-contextual" = {
      control_id  = "fdai.mon.al-30"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-30 [High]: WAF or firewall policy modified (FDAI checks mode, state, and threat intelligence)."
      operations = [
        "Microsoft.Network/applicationGatewayWebApplicationFirewallPolicies/write",
        "Microsoft.Network/frontDoorWebApplicationFirewallPolicies/write",
        "Microsoft.Network/firewallPolicies/write",
      ]
    }
    "al-32-immediate" = {
      control_id  = "fdai.mon.al-32"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-32 [High/Immediate]: Log store deleted or purged, or a data collection rule or association deleted."
      operations = [
        "Microsoft.OperationalInsights/workspaces/delete",
        "Microsoft.OperationalInsights/workspaces/purge/action",
        "Microsoft.Insights/dataCollectionRules/delete",
        "Microsoft.Insights/dataCollectionRuleAssociations/delete",
      ]
    }
    "al-32-contextual" = {
      control_id  = "fdai.mon.al-32"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-32 [High]: Log Analytics workspace or table modified (FDAI checks the retention period)."
      operations = [
        "Microsoft.OperationalInsights/workspaces/write",
        "Microsoft.OperationalInsights/workspaces/tables/write",
      ]
    }
  }
}

locals {
  # AL-17 / AL-18 native alerts cannot filter on requestbody (pricingTier == "Free" / allow == true),
  # so every Defender pricing or Basic Auth policy write pages them. Operators may demote these
  # unfiltered native alerts to the medium Action Group while the dedicated filtered KQL rules in
  # mandatory-scheduled-queries (al-17-defender-free-downgrade / al-18-basic-auth-allow-true) keep paging critical.
  unfiltered_native_critical_keys = toset(["al-17-immediate", "al-18-immediate"])

  # Single routing source of truth: "critical" | "webhook" | "medium". Re-used by the
  # Azure Policy DeployIfNotExists template (dine_baseline output) so both paths never drift.
  # "webhook" is the FDAI filter group, whichever intake (Event Hub, webhook, or both) it carries.
  demote_unfiltered_native = !var.native_unfiltered_al17_al18_to_critical
  high_route_by_direct_sms = {
    "true"  = "critical"
    "false" = var.direct_sms_for_contextual_high ? "critical" : "webhook"
  }
  mandatory_activity_log_routes = {
    for k, v in local.mandatory_activity_log_rules : k => (
      v.priority != "high" || (local.demote_unfiltered_native && contains(local.unfiltered_native_critical_keys, k)) ? "medium" : local.high_route_by_direct_sms[tostring(v.direct_sms)]
    )
  }

  action_group_by_route = {
    critical = var.critical_action_group_id
    webhook  = var.fdai_webhook_action_group_id
    medium   = var.medium_action_group_id
  }

  dine_rules = {
    for k, v in local.mandatory_activity_log_rules : k => {
      control_id  = v.control_id
      operations  = v.operations
      priority    = v.priority
      direct_sms  = v.direct_sms
      description = v.description
      route       = local.mandatory_activity_log_routes[k]
    }
  }

  # Digest tag lets the Azure Policy DINE existence check recognise Terraform-managed alerts
  # (no duplicate deployment) and redeploy when the rule set or routing changes.
  rules_digest = substr(sha256(jsonencode(local.dine_rules)), 0, 16)
}

resource "azapi_resource" "mandatory" {
  for_each = local.mandatory_activity_log_rules

  type      = "Microsoft.Insights/activityLogAlerts@2020-10-01"
  parent_id = "${var.subscription_id}/resourceGroups/${var.resource_group_name}"
  name      = "${var.name_prefix}-${each.key}"
  location  = var.location

  body = {
    properties = {
      enabled     = var.enabled
      description = each.value.description
      scopes      = [var.subscription_id]
      condition = {
        allOf = [
          { field = "category", equals = "Administrative" },
          { field = "status", equals = "Succeeded" },
          # One operation is a plain leaf condition; several operations are combined with anyOf.
          {
            for attr, value in {
              field  = "operationName"
              equals = each.value.operations[0]
              anyOf  = [for op in each.value.operations : { field = "operationName", equals = op }]
            } : attr => value if(length(each.value.operations) > 1) == (attr == "anyOf")
          },
        ]
      }
      actions = {
        actionGroups = [
          for id in distinct(concat(
            [local.action_group_by_route[local.mandatory_activity_log_routes[each.key]]],
            var.additional_action_group_ids,
            )) : {
            actionGroupId = id
            webhookProperties = {
              fdai_control_id  = each.value.control_id
              fdai_control_key = each.key
              fdai_priority    = each.value.priority
              fdai_direct_sms  = tostring(each.value.direct_sms)
              fdai_route       = local.mandatory_activity_log_routes[each.key]
            }
          }
        ]
      }
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_id           = each.value.control_id
    fdai_control_key          = each.key
    fdai_priority             = each.value.priority
    fdai_rules_digest         = local.rules_digest
  })
}
