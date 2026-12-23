output "alert_rule_ids" {
  description = "Map of mandatory Activity Log Alert keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_activity_log_alert.mandatory : k => v.id }
}

output "alert_rule_count" {
  description = "Total number of subscription-scoped mandatory Activity Log Alert rules provisioned."
  value       = length(azurerm_monitor_activity_log_alert.mandatory)
}
