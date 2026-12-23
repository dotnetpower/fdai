# Subscription-wide Mandatory Activity Log Alerts (Table 1: 21 items / 28 ARM operations).
#
# Routing contract (approved design):
# - Unconditional High-priority (#7, #12, #14, #15, #17, #18): direct Teams + SMS (critical_action_group_id)
# - Contextual High-priority (#1, #2, #4, #6, #8, #10, #19, #20): FDAI webhook filter first
#   (optionally direct Teams + SMS when var.direct_sms_for_contextual_high = true)
# - Medium-priority (#3, #5, #9, #11, #13, #16, #21): medium_action_group_id (Teams + FDAI webhook)

locals {
  mandatory_activity_log_rules = {
    "al-01-publishxml" = {
      operation   = "Microsoft.Web/sites/publishxml/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-01 [High]: App Service publish profile downloaded (verify non-CI/CD caller)."
    }
    "al-02-listpublishingcredentials" = {
      operation   = "Microsoft.Web/sites/listpublishingcredentials/action"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-02 [High]: App Service publishing credentials listed (verify allowed caller)."
    }
    "al-03-config-list" = {
      operation   = "Microsoft.Web/sites/config/list/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-03 [Medium]: App Service configuration/settings listed."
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
    "al-05-sites-start" = {
      operation   = "Microsoft.Web/sites/start/action"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-05 [Medium]: App Service started (evaluate Stopped state & 00:00-06:00 KST)."
    }
    "al-06-role-assignments-write" = {
      operation   = "Microsoft.Authorization/roleAssignments/write"
      priority    = "high"
      direct_sms  = false
      description = "FDAI AL-06 [High]: RBAC role assignment created/updated (Owner/Contributor or off-hours/non-allowed caller)."
    }
    "al-07-vm-runcommand-action" = {
      operation   = "Microsoft.Compute/virtualMachines/runCommand/action"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-07 [High/Immediate]: VM Run Command executed."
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
      description = "FDAI AL-10b [High]: Azure SQL firewall rule written (check 0.0.0.0/0..255.255.255.255)."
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
    "al-11-vm-runcommands-write" = {
      operation   = "Microsoft.Compute/virtualMachines/runCommands/write"
      priority    = "medium"
      direct_sms  = false
      description = "FDAI AL-11 [Medium/Immediate]: VM Run Command resource created."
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
    "al-15-policy-assignments-delete" = {
      operation   = "Microsoft.Authorization/policyAssignments/delete"
      priority    = "high"
      direct_sms  = true
      description = "FDAI AL-15 [High/Immediate]: Azure Policy assignment deleted."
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
  }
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
    action_group_id = (
      each.value.priority == "high"
      ? (each.value.direct_sms || var.direct_sms_for_contextual_high
        ? var.critical_action_group_id
      : var.fdai_webhook_action_group_id)
      : var.medium_action_group_id
    )
    webhook_properties = {
      fdai_control_key = each.key
      fdai_priority    = each.value.priority
      fdai_direct_sms  = tostring(each.value.direct_sms)
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = each.key
    fdai_priority             = each.value.priority
  })
}
