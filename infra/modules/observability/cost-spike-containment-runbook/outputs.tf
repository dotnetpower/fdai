# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "automation_account_id" {
  description = "Governed cost-spike Automation Account ARM resource ID."
  value       = azurerm_automation_account.cost_guard.id
}

output "automation_account_principal_id" {
  description = "System-assigned Managed Identity principal ID for least-privilege RBAC binding."
  value       = azurerm_automation_account.cost_guard.identity[0].principal_id
}

output "containment_runbook_id" {
  description = "Governed PowerShell 7.2 containment runbook ARM resource ID."
  value       = azurerm_automation_runbook.cost_containment.id
}

output "least_privilege_role_definition_id" {
  description = "Least-privilege Custom RBAC Role resource ID when enable_least_privilege_rbac = true."
  value       = try(azurerm_role_definition.cost_containment_executor[0].role_definition_resource_id, "")
}

output "short_term_spike_alert_ids" {
  description = "Map of short-term AOAI token surge metric alert IDs."
  value       = { for k, v in azurerm_monitor_metric_alert.aoai_short_term_cost_spike : k => v.id }
}

output "usage_spike_alert_ids" {
  description = "Map of EX-06 dynamic usage spike alert IDs (AOAI requests, VM CPU) and the optional autoscale scale-out alert."
  value = merge(
    { for k, v in azurerm_monitor_metric_alert.aoai_requests_dynamic_spike : "aoai-requests-${k}" => v.id },
    { for k, v in azurerm_monitor_metric_alert.vm_cpu_dynamic_spike : "vm-cpu-${k}" => v.id },
    { for a in azurerm_monitor_activity_log_alert.app_service_scale_out : "autoscale-scale-out" => a.id },
  )
}
