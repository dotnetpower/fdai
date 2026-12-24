# Offline mock plans for the security critical / medium Action Groups.
# Run: terraform -chdir=infra/modules/observability/monitoring test

mock_provider "azapi" {
  mock_resource "azapi_resource" {
    defaults = {
      id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-intake"
    }
  }
}

mock_provider "azurerm" {
  mock_resource "azurerm_monitor_action_group" {
    defaults = {
      id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-mock"
    }
  }
}

variables {
  workload                   = "fdai"
  resource_group_name        = "rg-fdai-test"
  location                   = "koreacentral"
  log_analytics_workspace_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.OperationalInsights/workspaces/law-test"
  alert_webhook_url          = "https://fdai.example.invalid/api/v1/mandatory-monitoring/webhook/azure-alert"
  teams_webhook_url          = "https://teams.example.invalid/workflow"
}

run "medium_group_teams_and_webhook_no_logic_app" {
  command = plan

  assert {
    condition     = length(azurerm_monitor_action_group.security_medium.webhook_receiver) == 2 && length(azurerm_monitor_action_group.security_medium.sms_receiver) == 0
    error_message = "security_medium must carry FDAI webhook + Teams receivers and no SMS."
  }

  assert {
    condition     = alltrue([for w in azurerm_monitor_action_group.security_medium.webhook_receiver : w.use_common_alert_schema])
    error_message = "security_medium receivers must use the common alert schema."
  }

  assert {
    condition     = length(azurerm_monitor_action_group.security_medium.logic_app_receiver) == 0 && length(azurerm_monitor_action_group.security_critical.logic_app_receiver) == 0
    error_message = "Logic App receivers stay off by default."
  }
}

run "logic_app_receiver_opt_in" {
  command = plan

  variables {
    security_logic_app_resource_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Logic/workflows/la-teams"
    security_logic_app_callback_url = "https://logic.example.invalid/workflows/x/triggers/manual/paths/invoke"
  }

  assert {
    condition     = length(azurerm_monitor_action_group.security_medium.logic_app_receiver) == 1 && length(azurerm_monitor_action_group.security_critical.logic_app_receiver) == 1
    error_message = "Logic App receiver must attach to both security Action Groups when configured."
  }
}

run "webhook_only_intake_is_unchanged" {
  command = apply

  assert {
    condition = (
      length(azurerm_monitor_action_group.fdai_webhook_only) == 1 &&
      length(azapi_resource.fdai_event_hub_intake) == 0 &&
      output.fdai_webhook_action_group_id == azurerm_monitor_action_group.fdai_webhook_only[0].id &&
      output.event_hub_intake_action_group_id == null &&
      output.alert_intake_modes == tolist(["webhook"])
    )
    error_message = "A webhook-only deployment must keep its filter group and gain nothing else."
  }
}

run "unverified_event_hub_never_replaces_the_notifying_group" {
  command = apply

  variables {
    alert_webhook_url = ""
    resource_group_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test"
    mandatory_alert_event_hub = {
      namespace_name  = "evhns-fdai-test-ops"
      event_hub_name  = "mandatory-alerts"
      subscription_id = "00000000-0000-0000-0000-000000000000"
    }
  }

  assert {
    condition = (
      azapi_resource.fdai_event_hub_intake[0].identity[0].type == "SystemAssigned" &&
      one(azapi_resource.fdai_event_hub_intake[0].body.properties.eventHubReceivers).managedIdentity == "SystemAssigned" &&
      one(azapi_resource.fdai_event_hub_intake[0].body.properties.eventHubReceivers).useCommonAlertSchema &&
      length(azapi_resource.fdai_event_hub_intake[0].body.properties.groupShortName) <= 12
    )
    error_message = "The intake group must sign in with its own identity and send the common alert schema."
  }

  assert {
    condition = (
      output.fdai_webhook_action_group_id == azurerm_monitor_action_group.primary.id &&
      !output.fdai_webhook_only_configured &&
      output.event_hub_intake_action_group_id == azapi_resource.fdai_event_hub_intake[0].id &&
      output.alert_intake_modes == tolist(["event_hub"])
    )
    error_message = "Until delivery is verified, contextual alerts must still reach the primary Action Group."
  }
}

run "verified_event_hub_filters_contextual_alerts" {
  command = apply

  variables {
    alert_webhook_url                  = ""
    mandatory_alert_event_hub_verified = true
    resource_group_id                  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test"
    mandatory_alert_event_hub = {
      namespace_name  = "evhns-fdai-test-ops"
      event_hub_name  = "mandatory-alerts"
      subscription_id = "00000000-0000-0000-0000-000000000000"
    }
  }

  assert {
    condition = (
      output.fdai_webhook_action_group_id == azapi_resource.fdai_event_hub_intake[0].id &&
      output.fdai_webhook_only_configured
    )
    error_message = "After verification contextual alerts go through FDAI."
  }
}

run "webhook_and_event_hub_work_side_by_side" {
  command = apply

  variables {
    resource_group_id = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test"
    mandatory_alert_event_hub = {
      namespace_name  = "evhns-fdai-test-ops"
      event_hub_name  = "mandatory-alerts"
      subscription_id = "00000000-0000-0000-0000-000000000000"
    }
  }

  assert {
    condition = (
      output.fdai_webhook_action_group_id == azurerm_monitor_action_group.fdai_webhook_only[0].id &&
      output.alert_intake_modes == tolist(["event_hub", "webhook"])
    )
    error_message = "Both intakes must be attachable at once."
  }
}

run "no_intake_falls_back_to_the_primary_group" {
  command = apply

  variables {
    alert_webhook_url = ""
  }

  assert {
    condition = (
      length(azurerm_monitor_action_group.fdai_webhook_only) == 0 &&
      output.fdai_webhook_action_group_id == azurerm_monitor_action_group.primary.id &&
      !output.fdai_webhook_only_configured &&
      length(output.alert_intake_modes) == 0
    )
    error_message = "With no intake, contextual alerts must fall back to the primary Action Group."
  }
}
