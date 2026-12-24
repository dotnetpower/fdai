# Offline mock plans for the Mandatory Monitoring Azure Policy initiative.
# Run: terraform -chdir=infra/modules/governance/azure-policy test

mock_provider "azurerm" {}

variables {
  subscription_id                        = "/subscriptions/00000000-0000-0000-0000-000000000000"
  location                               = "koreacentral"
  enable_mandatory_monitoring_initiative = true
  activity_log_workspace_id              = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.OperationalInsights/workspaces/law-test"
  enable_activity_log_alerts_dine        = true
  mandatory_alert_resource_group_name    = "rg-fdai-test"
  mandatory_alert_action_group_ids = {
    critical = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-critical"
    medium   = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-medium"
    webhook  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-webhook"
  }
  mandatory_activity_log_baseline = {
    digest      = "0123456789abcdef"
    name_prefix = "al-fdai-test"
    rules = {
      "al-07-immediate" = {
        control_id  = "fdai.mon.al-07"
        operations  = ["Microsoft.Compute/virtualMachines/runCommand/action", "Microsoft.Compute/virtualMachines/extensions/write"]
        priority    = "high"
        direct_sms  = true
        description = "FDAI AL-07 test"
        route       = "critical"
      }
      "al-01-contextual" = {
        control_id  = "fdai.mon.al-01"
        operations  = ["Microsoft.Web/sites/publishxml/action", "Microsoft.Web/sites/slots/publishxml/action"]
        priority    = "high"
        direct_sms  = false
        description = "FDAI AL-01 test"
        route       = "webhook"
      }
      "al-16-standard" = {
        control_id  = "fdai.mon.al-16"
        operations  = ["Microsoft.Authorization/locks/delete"]
        priority    = "medium"
        direct_sms  = false
        description = "FDAI AL-16 test"
        route       = "medium"
      }
    }
  }
}

run "dine_alerts_and_nsg_guardrail_in_initiative" {
  command = plan

  assert {
    condition     = contains(output.mandatory_monitoring_initiative_reference_ids, "DineMandatoryActivityLogAlerts") && contains(output.mandatory_monitoring_initiative_reference_ids, "GuardNsgInternetInbound")
    error_message = "Initiative must include the Activity Log Alert DINE and the NSG internet-inbound guardrail."
  }

  assert {
    condition = (
      jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.existenceScope == "subscription" &&
      jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deploymentScope == "subscription" &&
      jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.type == "Microsoft.Insights/activityLogAlerts"
    )
    error_message = "Activity Log Alert DINE must use subscription existence/deployment scope."
  }

  assert {
    condition = (
      length(jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deployment.properties.template.resources[0].properties.template.resources) == 3 &&
      alltrue([
        for r in jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deployment.properties.template.resources[0].properties.template.resources :
        r.type == "Microsoft.Insights/activityLogAlerts" && r.tags.fdai_rules_digest == "0123456789abcdef"
      ])
    )
    error_message = "DINE template must deploy every single-sourced rule as an activityLogAlert carrying the rules digest."
  }

  assert {
    condition = (
      [for r in jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deployment.properties.template.resources[0].properties.template.resources : r.properties.actions.actionGroups[0].actionGroupId if r.tags.fdai_control_key == "al-07-immediate"][0] == "[parameters('criticalActionGroupId')]" &&
      [for r in jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deployment.properties.template.resources[0].properties.template.resources : r.properties.actions.actionGroups[0].actionGroupId if r.tags.fdai_control_key == "al-01-contextual"][0] == "[parameters('webhookActionGroupId')]" &&
      [for r in jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deployment.properties.template.resources[0].properties.template.resources : r.properties.actions.actionGroups[0].actionGroupId if r.tags.fdai_control_key == "al-16-standard"][0] == "[parameters('mediumActionGroupId')]"
    )
    error_message = "DINE template must apply the same critical/webhook/medium priority routing as the alerts module."
  }

  assert {
    condition = alltrue([
      for r in jsondecode(azurerm_policy_definition.dine_mandatory_activity_log_alerts[0].policy_rule).then.details.deployment.properties.template.resources[0].properties.template.resources :
      tolist(concat(
        [for c in r.properties.condition.allOf : c.equals if try(c.field, "") == "operationName"],
        flatten([for c in r.properties.condition.allOf : [for o in try(c.anyOf, []) : o.equals]]),
      )) == tolist(var.mandatory_activity_log_baseline.rules[r.tags.fdai_control_key].operations)
    ])
    error_message = "DINE template must combine every operation of a rule (leaf for one, anyOf for several)."
  }

  assert {
    condition = (
      strcontains(azurerm_policy_definition.guard_nsg_internet_inbound.policy_rule, "Microsoft.Network/networkSecurityGroups/securityRules/sourceAddressPrefixes[*]") &&
      strcontains(azurerm_policy_definition.guard_nsg_internet_inbound.policy_rule, "Microsoft.Network/networkSecurityGroups/securityRules[*].sourceAddressPrefix") &&
      strcontains(azurerm_policy_definition.guard_nsg_internet_inbound.policy_rule, "Microsoft.Network/networkSecurityGroups/securityRules[*].sourceAddressPrefixes[*]") &&
      jsondecode(azurerm_policy_definition.guard_nsg_internet_inbound.parameters).effect.defaultValue == "Audit"
    )
    error_message = "NSG guardrail must cover child and inline securityRules (prefix and prefixes) with Audit default."
  }

  assert {
    condition     = jsondecode(azurerm_subscription_policy_assignment.mandatory_monitoring_baseline[0].parameters).nsgInternetInboundEffect.value == "Audit"
    error_message = "NSG guardrail effect must default to Audit."
  }

  assert {
    condition = (
      contains(keys(jsondecode(azurerm_policy_definition.dine_subscription_activity_log_to_la.parameters)), "eventHubAuthorizationRuleId") &&
      jsondecode(azurerm_policy_definition.dine_subscription_activity_log_to_la.parameters).eventHubName.defaultValue == ""
    )
    error_message = "Activity Log DINE must expose optional Event Hub destination parameters defaulting to empty."
  }

  assert {
    condition = (
      azurerm_subscription_policy_assignment.deny_public_ip_and_shared_key.enforce &&
      azurerm_subscription_policy_assignment.deny_public_network_access.enforce &&
      azurerm_subscription_policy_assignment.deny_kv_purge_protection.enforce
    )
    error_message = "Hard-Deny guardrails must stay enforced by default (enforce_hard_deny_guardrails = true); defaults never weaken a security control."
  }

  assert {
    condition     = length(azurerm_management_group_policy_assignment.mandatory_monitoring_baseline) == 0 && length(azurerm_subscription_policy_assignment.mandatory_monitoring_baseline) == 1
    error_message = "Without management_group_id the initiative stays subscription-assigned."
  }
}

run "hard_deny_opt_out" {
  command = plan

  variables {
    enforce_hard_deny_guardrails = false
  }

  assert {
    condition     = !azurerm_subscription_policy_assignment.deny_public_ip_and_shared_key.enforce && !azurerm_subscription_policy_assignment.deny_kv_purge_protection.enforce
    error_message = "enforce_hard_deny_guardrails = false must assign the hard-Deny guardrails in DoNotEnforce mode."
  }
}

run "management_group_rollout" {
  command = plan

  variables {
    management_group_id = "/providers/Microsoft.Management/managementGroups/mg-fdai-test"
  }

  assert {
    condition     = length(azurerm_management_group_policy_assignment.mandatory_monitoring_baseline) == 1 && length(azurerm_subscription_policy_assignment.mandatory_monitoring_baseline) == 0
    error_message = "management_group_id must move the initiative assignment to the Management Group."
  }

  assert {
    condition     = length(azurerm_management_group_policy_set_definition.mandatory_monitoring_baseline) == 1 && length(azurerm_policy_set_definition.mandatory_monitoring_baseline) == 0
    error_message = "management_group_id must create the initiative at the Management Group."
  }

  assert {
    condition = (
      azurerm_role_assignment.mandatory_policy_monitoring_contributor[0].scope == var.management_group_id &&
      azurerm_role_assignment.mandatory_policy_monitoring_contributor[0].role_definition_name == "Monitoring Contributor"
    )
    error_message = "Remediation Monitoring Contributor must be granted at the Management Group scope."
  }
}

run "no_dine_without_baseline" {
  command = plan

  variables {
    enable_activity_log_alerts_dine = false
    mandatory_activity_log_baseline = null
  }

  assert {
    condition     = length(azurerm_policy_definition.dine_mandatory_activity_log_alerts) == 0 && !contains(output.mandatory_monitoring_initiative_reference_ids, "DineMandatoryActivityLogAlerts")
    error_message = "Activity Log Alert DINE must be omitted when no single-source baseline is wired."
  }
}

run "dine_requires_baseline" {
  command = plan

  variables {
    mandatory_activity_log_baseline = null
  }

  expect_failures = [var.mandatory_activity_log_baseline]
}
