output "scheduled_query_rule_ids" {
  description = "Map of mandatory Scheduled Query Rule keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory : k => v.id }
}

output "aoai_dynamic_metric_alert_ids" {
  description = "Map of AOAI dynamic-threshold metric alert keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_metric_alert.aoai_dynamic_tokens : k => v.id }
}

output "aoai_auth_throttle_metric_alert_ids" {
  description = "Map of AOAI dynamic-threshold HTTP 401/429 AzureOpenAIRequests metric alert keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_metric_alert.aoai_dynamic_auth_throttle_errors : k => v.id }
}
