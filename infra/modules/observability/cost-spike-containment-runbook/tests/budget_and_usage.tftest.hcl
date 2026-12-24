# Offline mock plans for EX-06 budget ladder and usage spike alerts.
# Run: terraform -chdir=infra/modules/observability/cost-spike-containment-runbook test

mock_provider "azurerm" {}

variables {
  resource_group_name        = "rg-fdai-test"
  location                   = "koreacentral"
  subscription_id            = "/subscriptions/00000000-0000-0000-0000-000000000000"
  risk_gate_action_group_id  = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Insights/actionGroups/ag-riskgate"
  enable_subscription_budget = true
  budget_start_date          = "2026-01-01T00:00:00Z"
  monitored_aoai_resource_ids = {
    core = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.CognitiveServices/accounts/aoai-test"
  }
  monitored_vm_ids = {
    gpu = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-fdai-test/providers/Microsoft.Compute/virtualMachines/vm-gpu"
  }
}

run "budget_ladder_and_usage_alerts" {
  command = plan

  assert {
    condition = (
      toset([for n in azurerm_consumption_budget_subscription.monthly_guard[0].notification : "${n.threshold_type}:${n.threshold}"]) ==
      toset(["Forecasted:50", "Forecasted:80", "Forecasted:100", "Actual:100"])
    )
    error_message = "Budget must notify at 50/80/100% Forecasted plus 100% Actual."
  }

  assert {
    condition     = length(azurerm_consumption_budget_subscription.monthly_guard[0].notification) <= 5
    error_message = "Azure caps budgets at 5 notifications."
  }

  assert {
    condition = (
      length(azurerm_monitor_metric_alert.aoai_requests_dynamic_spike) == 1 &&
      length(azurerm_monitor_metric_alert.vm_cpu_dynamic_spike) == 1 &&
      length(azurerm_monitor_activity_log_alert.app_service_scale_out) == 1
    )
    error_message = "EX-06 AOAI request, VM CPU, and scale-out usage alerts must be provisioned."
  }

  assert {
    condition     = one(azurerm_monitor_metric_alert.vm_cpu_dynamic_spike["gpu"].dynamic_criteria[*].metric_name) == "Percentage CPU"
    error_message = "VM usage spike must use dynamic Percentage CPU."
  }
}

run "too_many_budget_thresholds_rejected" {
  command = plan

  variables {
    budget_forecast_thresholds = [10, 20, 50, 80, 100]
  }

  expect_failures = [var.budget_forecast_thresholds]
}
