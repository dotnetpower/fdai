# Subscription-wide Mandatory Activity Log Alerts (Table 1: 21 controls / 56 hardened ARM operations).
#
# Routing contract (approved design + Wave 2 bypass closures):
# - Unconditional High-priority (#7/extensions/VMSS, #12, #14/defense-evasion, #15/exemptions, #17, #18/slots):
#   direct Teams + SMS (critical_action_group_id)
# - Contextual High-priority (#1/slots, #2/slots, #4/slots, #6, #8, #10/NSG/SQL/PG/MySQL/PIP, #19, #20):
#   FDAI webhook filter first (optionally direct Teams + SMS when var.direct_sms_for_contextual_high = true)
# - Medium-priority (#3/slots, #5/slots, #9/slots, #11/Arc, #13, #16, #21/SAS/regenerateKey):
#   medium_action_group_id (Teams + FDAI webhook)
# - var.native_unfiltered_al17_al18_to_critical = false demotes the unfiltered native #17/#18 alerts to
#   medium (noise cut); the filtered KQL rules (pricingTier == Free / allow == true) still page critical.

locals {
  mandatory_activity_log_rules = {
    "al-01-publishxml" = {
      operation   = "Microsoft.Web/sites/publishxml/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-01 [High]: App Service publish profile downloaded (verify non-CI/CD caller)."
    }
    "al-01b-slots-publishxml" = {
      operation   = "Microsoft.Web/sites/slots/publishxml/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-01b [High]: App Service deployment slot publish profile downloaded."
    }
    "al-02-listpublishingcredentials" = {
      operation   = "Microsoft.Web/sites/listpublishingcredentials/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-02 [High]: App Service publishing credentials listed (verify allowed caller)."
    }
    "al-02b-slots-listpublishingcredentials" = {
      operation   = "Microsoft.Web/sites/slots/listpublishingcredentials/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-02b [High]: App Service deployment slot publishing credentials listed."
    }
    "al-03-config-list" = {
      operation   = "Microsoft.Web/sites/config/list/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-03 [Medium]: App Service configuration/settings listed."
    }
    "al-03b-slots-config-list" = {
      operation   = "Microsoft.Web/sites/slots/config/list/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-03b [Medium]: App Service deployment slot configuration/settings listed."
    }
    "al-03c-config-appsettings-list" = {
      operation   = "Microsoft.Web/sites/config/appsettings/list/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-03c [Medium]: App Service application settings (secrets/connection strings) listed."
    }
    "al-03d-slots-config-appsettings-list" = {
      operation   = "Microsoft.Web/sites/slots/config/appsettings/list/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-03d [Medium]: App Service deployment slot application settings listed."
    }
    "al-04-func-host-listkeys" = {
      operation   = "Microsoft.Web/sites/host/listkeys/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-04 [High]: Azure Functions host keys listed."
    }
    "al-04b-func-host-default-listkeys" = {
      operation   = "Microsoft.Web/sites/host/default/listkeys/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-04b [High]: Azure Functions default host keys listed."
    }
    "al-04c-slots-func-host-listkeys" = {
      operation   = "Microsoft.Web/sites/slots/host/listkeys/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-04c [High]: Azure Functions deployment slot host keys listed."
    }
    "al-04d-slots-func-host-default-listkeys" = {
      operation   = "Microsoft.Web/sites/slots/host/default/listkeys/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-04d [High]: Azure Functions deployment slot default host keys listed."
    }
    "al-05-sites-start" = {
      operation   = "Microsoft.Web/sites/start/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-05 [Medium]: App Service started (evaluate Stopped state & 00:00-06:00 KST)."
    }
    "al-05b-slots-start" = {
      operation   = "Microsoft.Web/sites/slots/start/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-05b [Medium]: App Service deployment slot started."
    }
    "al-06-role-assignments-write" = {
      operation   = "Microsoft.Authorization/roleAssignments/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-06 [High]: RBAC role assignment created/updated (privileged roles or off-hours/non-allowed caller)."
    }
    "al-07-vm-runcommand-action" = {
      operation   = "Microsoft.Compute/virtualMachines/runCommand/action"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-07 [High/Immediate]: VM Run Command executed."
    }
    "al-07b-vm-extensions-write" = {
      operation   = "Microsoft.Compute/virtualMachines/extensions/write"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-07b [High/Immediate]: VM Extension (e.g. CustomScriptExtension) written."
    }
    "al-07c-vmss-runcommand-action" = {
      operation   = "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/runCommand/action"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-07c [High/Immediate]: VMSS instance Run Command executed."
    }
    "al-08-aoai-account-write" = {
      operation   = "Microsoft.CognitiveServices/accounts/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-08 [High]: Cognitive Services / Azure OpenAI account created or updated."
    }
    "al-09a-sites-write" = {
      operation   = "Microsoft.Web/sites/write"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-09a [Medium]: App Service created or modified."
    }
    "al-09b-sites-slots-write" = {
      operation   = "Microsoft.Web/sites/slots/write"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-09b [Medium]: App Service deployment slot created or modified (check restore-*)."
    }
    "al-10a-nsg-rule-write" = {
      operation   = "Microsoft.Network/networkSecurityGroups/securityRules/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10a [High]: NSG security rule written (check Any/Internet/0.0.0.0/0)."
    }
    "al-10b-sql-firewall-write" = {
      operation   = "Microsoft.Sql/servers/firewallRules/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10b [High]: Azure SQL firewall rule written (check wide internet ranges)."
    }
    "al-10c-pg-firewall-write" = {
      operation   = "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10c [High]: PostgreSQL flexible server firewall rule written."
    }
    "al-10d-public-ip-write" = {
      operation   = "Microsoft.Network/publicIPAddresses/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10d [High]: Public IP address created or modified."
    }
    "al-10e-nsg-write" = {
      operation   = "Microsoft.Network/networkSecurityGroups/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10e [High]: Full NSG resource written/overwritten."
    }
    "al-10f-mysql-firewall-write" = {
      operation   = "Microsoft.DBforMySQL/flexibleServers/firewallRules/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10f [High]: MySQL flexible server firewall rule written."
    }
    "al-10g-storage-public-access-write" = {
      operation   = "Microsoft.Storage/storageAccounts/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10g/AL-21e [High]: Storage account written (FDAI webhook checks publicNetworkAccess=Enabled, networkAcls=Allow, or allowSharedKeyAccess=true)."
    }
    "al-10h-keyvault-public-access-write" = {
      operation   = "Microsoft.KeyVault/vaults/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10h [High]: Key Vault written (FDAI webhook checks publicNetworkAccess=Enabled or networkAcls=Allow)."
    }
    "al-10i-cosmos-public-access-write" = {
      operation   = "Microsoft.DocumentDB/databaseAccounts/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10i [High]: Cosmos DB account written (FDAI webhook checks publicNetworkAccess=Enabled)."
    }
    "al-10j-sql-server-public-access-write" = {
      operation   = "Microsoft.Sql/servers/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10j [High]: Azure SQL server written (FDAI webhook checks publicNetworkAccess=Enabled)."
    }
    "al-10k-pg-server-public-access-write" = {
      operation   = "Microsoft.DBforPostgreSQL/flexibleServers/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10k [High]: PostgreSQL flexible server written (FDAI webhook checks publicNetworkAccess=Enabled)."
    }
    "al-10l-mysql-server-public-access-write" = {
      operation   = "Microsoft.DBforMySQL/flexibleServers/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-10l [High]: MySQL flexible server written (FDAI webhook checks publicNetworkAccess=Enabled)."
    }
    "al-11-vm-runcommands-write" = {
      operation   = "Microsoft.Compute/virtualMachines/runCommands/write"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-11 [Medium/Immediate]: VM Run Command resource created."
    }
    "al-11b-arc-runcommands-write" = {
      operation   = "Microsoft.HybridCompute/machines/runCommands/write"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-11b [Medium/Immediate]: Azure Arc machine Run Command resource created."
    }
    "al-12-elevate-access" = {
      operation   = "Microsoft.Authorization/elevateAccess/action"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-12 [High/Immediate]: Global Admin root elevateAccess invoked."
    }
    "al-13-role-definitions-write" = {
      operation   = "Microsoft.Authorization/roleDefinitions/write"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-13 [Medium/Immediate]: Custom RBAC role definition created or modified."
    }
    "al-14-diagnostic-settings-delete" = {
      operation   = "Microsoft.Insights/diagnosticSettings/delete"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-14 [High/Immediate]: Diagnostic settings deleted (defense evasion attempt)."
    }
    "al-14b-diagnostic-settings-write" = {
      operation   = "Microsoft.Insights/diagnosticSettings/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-14b [High]: Diagnostic settings modified/disabled (FDAI webhook filters benign CI/CD reconcile)."
    }
    "al-14c-activity-log-alerts-delete" = {
      operation   = "Microsoft.Insights/activityLogAlerts/delete"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-14c [High/Immediate]: Activity Log Alert rule deleted (defense evasion)."
    }
    "al-14d-activity-log-alerts-write" = {
      operation   = "Microsoft.Insights/activityLogAlerts/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-14d [High]: Activity Log Alert rule modified/disabled (FDAI webhook filters benign CI/CD reconcile)."
    }
    "al-14e-scheduled-query-rules-delete" = {
      operation   = "Microsoft.Insights/scheduledQueryRules/delete"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-14e [High/Immediate]: Scheduled Query Rule deleted (defense evasion)."
    }
    "al-14f-scheduled-query-rules-write" = {
      operation   = "Microsoft.Insights/scheduledQueryRules/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-14f [High]: Scheduled Query Rule modified/disabled (FDAI webhook filters benign CI/CD reconcile)."
    }
    "al-14g-action-groups-delete" = {
      operation   = "Microsoft.Insights/actionGroups/delete"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-14g [High/Immediate]: Action Group deleted (alert channel blinding)."
    }
    "al-14h-action-groups-write" = {
      operation   = "Microsoft.Insights/actionGroups/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-14h [High]: Action Group modified (FDAI webhook filters benign CI/CD reconcile)."
    }
    "al-15-policy-assignments-delete" = {
      operation   = "Microsoft.Authorization/policyAssignments/delete"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-15 [High/Immediate]: Azure Policy assignment deleted."
    }
    "al-15b-policy-exemptions-write" = {
      operation   = "Microsoft.Authorization/policyExemptions/write"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-15b [High/Immediate]: Azure Policy exemption created (guardrail bypass)."
    }
    "al-16-locks-delete" = {
      operation   = "Microsoft.Authorization/locks/delete"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-16 [Medium/Immediate]: Azure resource lock deleted."
    }
    "al-17-defender-pricings-write" = {
      operation   = "Microsoft.Security/pricings/write"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-17 [High/Immediate]: Defender for Cloud pricing tier changed (check Free downgrade)."
    }
    "al-18-basic-publishing-creds-write" = {
      operation   = "Microsoft.Web/sites/basicPublishingCredentialsPolicies/write"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-18 [High/Immediate]: App Service SCM/FTP Basic Auth policy modified (check allow=true)."
    }
    "al-18b-slots-basic-publishing-creds-write" = {
      operation   = "Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies/write"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-18b [High/Immediate]: App Service slot SCM/FTP Basic Auth policy modified."
    }
    "al-19a-aoai-listkeys" = {
      operation   = "Microsoft.CognitiveServices/accounts/listKeys/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-19a [High]: Azure OpenAI / Cognitive Services keys listed."
    }
    "al-19b-aoai-regeneratekey" = {
      operation   = "Microsoft.CognitiveServices/accounts/regenerateKey/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-19b [High]: Azure OpenAI / Cognitive Services key regenerated."
    }
    "al-20-aoai-deployments-write" = {
      operation   = "Microsoft.CognitiveServices/accounts/deployments/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-20 [High]: Azure OpenAI model deployment created/modified (check model & capacity)."
    }
    "al-21-storage-listkeys" = {
      operation   = "Microsoft.Storage/storageAccounts/listKeys/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-21 [Medium]: Storage account keys listed."
    }
    "al-21b-storage-list-account-sas" = {
      operation   = "Microsoft.Storage/storageAccounts/listAccountSas/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-21b [Medium]: Storage account SAS token generated."
    }
    "al-21c-storage-list-service-sas" = {
      operation   = "Microsoft.Storage/storageAccounts/listServiceSas/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-21c [Medium]: Storage service SAS token generated."
    }
    "al-21d-storage-regenerate-key" = {
      operation   = "Microsoft.Storage/storageAccounts/regenerateKey/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-21d [Medium]: Storage account access key regenerated."
    }
  }
}

locals {
  # AL-17 / AL-18 native alerts cannot filter on requestbody (pricingTier == "Free" / allow == true),
  # so every Defender pricing or Basic Auth policy write pages them. Operators may demote these
  # unfiltered native alerts to the medium Action Group while the dedicated filtered KQL rules in
  # mandatory-scheduled-queries (al-17-defender-free-downgrade / al-18-basic-auth-allow-true) keep paging critical.
  unfiltered_native_critical_keys = toset([
    "al-17-defender-pricings-write",
    "al-18-basic-publishing-creds-write",
    "al-18b-slots-basic-publishing-creds-write",
  ])

  # Single routing source of truth: "critical" | "webhook" | "medium". Re-used by the
  # Azure Policy DeployIfNotExists template (dine_baseline output) so both paths never drift.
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
      operation   = v.operation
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

resource "azurerm_monitor_activity_log_alert" "mandatory" {
  for_each = local.mandatory_activity_log_rules

  name                = "${var.name_prefix}-${each.key}"
  resource_group_name = var.resource_group_name
  location            = var.location
  scopes              = [var.subscription_id]
  description         = each.value.description
  enabled             = var.enabled

  criteria {
    category       = "Administrative"
    operation_name = each.value.operation
    status         = "Succeeded"
  }

  action {
    action_group_id = local.action_group_by_route[local.mandatory_activity_log_routes[each.key]]
    webhook_properties = {
      fdai_control_key = each.key
      fdai_priority    = each.value.priority
      fdai_direct_sms  = tostring(each.value.direct_sms)
      fdai_route       = local.mandatory_activity_log_routes[each.key]
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = each.key
    fdai_priority             = each.value.priority
    fdai_rules_digest         = local.rules_digest
  })
}
