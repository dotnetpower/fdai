output "alert_rule_ids" {
  description = "Map of mandatory Activity Log Alert keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_activity_log_alert.mandatory : k => v.id }
}

output "alert_rule_count" {
  description = "Total number of subscription-scoped mandatory Activity Log Alert rules provisioned."
  value       = length(azurerm_monitor_activity_log_alert.mandatory)
}

output "action_group_routes" {
  description = "Map of mandatory Activity Log Alert keys to their routing class (critical | webhook | medium)."
  value       = local.mandatory_activity_log_routes
}

output "dine_baseline" {
  description = "Single-source rule set (operation, priority, routing class) and digest consumed by the Azure Policy DeployIfNotExists Activity Log Alert definition so subscription-wide rollout never drifts from this module."
  value = {
    rules       = local.dine_rules
    digest      = local.rules_digest
    name_prefix = var.name_prefix
  }
}
