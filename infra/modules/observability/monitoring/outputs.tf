# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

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
  value = (
    local.webhook_intake_configured ? azurerm_monitor_action_group.fdai_webhook_only[0].id :
    local.event_hub_intake_configured && var.mandatory_alert_event_hub_verified ? azapi_resource.fdai_event_hub_intake[0].id :
    azurerm_monitor_action_group.primary.id
  )
  description = "Action Group for contextual High Activity Log alerts: the FDAI webhook group, or the Event Hub intake once its delivery is verified; otherwise primary, so a person is always notified."
}

output "fdai_webhook_only_configured" {
  value       = local.webhook_intake_configured || (local.event_hub_intake_configured && var.mandatory_alert_event_hub_verified)
  description = "True when contextual High alerts go to FDAI for filtering instead of straight to the primary Action Group."
}

output "event_hub_intake_action_group_id" {
  value       = one(azapi_resource.fdai_event_hub_intake[*].id)
  description = "Action Group that publishes to the FDAI alert Event Hub; attach it in addition to a notifying group. Null when the intake is off."
}

output "event_hub_intake_principal_id" {
  value       = try(azapi_resource.fdai_event_hub_intake[0].identity[0].principal_id, null)
  description = "Identity of the Event Hub intake Action Group; needs Azure Event Hubs Data Sender on the hub."
}

output "alert_intake_modes" {
  value = compact([
    local.event_hub_intake_configured ? "event_hub" : "",
    local.webhook_intake_configured ? "webhook" : "",
  ])
  description = "FDAI alert intakes attached to the security Action Groups: event_hub, webhook, both, or none."
}

output "alert_names" {
  value = sort(concat(
    [for alert in azurerm_monitor_metric_alert.this : alert.name],
    [azurerm_monitor_scheduled_query_rules_alert_v2.consumer_lag.name],
  ))
  description = "Provisioned metric alert names."
}
