output "action_group_id" {
  value       = azurerm_monitor_action_group.primary.id
  description = "Action group all standard/medium alerts fire to (Teams + Email + Webhook)."
}

output "security_critical_action_group_id" {
  value       = azurerm_monitor_action_group.security_critical.id
  description = "Dedicated High-priority security Action Group (Teams + SMS + FDAI Webhook, Section 3 #5)."
}

output "security_medium_action_group_id" {
  value       = azurerm_monitor_action_group.security_medium.id
  description = "Dedicated Medium-priority security Action Group (Teams + FDAI Webhook, optional Logic App; no SMS)."
}

output "fdai_webhook_action_group_id" {
  value       = try(azurerm_monitor_action_group.fdai_webhook_only[0].id, azurerm_monitor_action_group.primary.id)
  description = "Webhook-only Action Group for contextual High Activity Log filtering when alert_webhook_url is set; falls back to primary."
}

output "fdai_webhook_only_configured" {
  value       = nonsensitive(var.alert_webhook_url != "")
  description = "True when a dedicated FDAI webhook-only filter Action Group is active."
}

output "alert_names" {
  value = sort(concat(
    [for alert in azurerm_monitor_metric_alert.this : alert.name],
    [azurerm_monitor_scheduled_query_rules_alert_v2.consumer_lag.name],
  ))
  description = "Provisioned metric alert names."
}
