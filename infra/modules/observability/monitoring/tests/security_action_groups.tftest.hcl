# Offline mock plans for the security critical / medium Action Groups.
# Run: terraform -chdir=infra/modules/observability/monitoring test

mock_provider "azurerm" {}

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
