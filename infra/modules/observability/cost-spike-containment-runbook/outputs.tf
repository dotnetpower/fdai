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
