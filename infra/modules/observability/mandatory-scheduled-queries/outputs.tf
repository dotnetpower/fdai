# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "scheduled_query_rule_ids" {
  description = "Map of mandatory Scheduled Query Rule keys to ARM resource IDs. Primary keys are the rule key; additional workspaces use <workspace_key>/<rule_key>."
  value       = { for k, v in azurerm_monitor_scheduled_query_rules_alert_v2.mandatory : k => v.id }
}

output "scheduled_query_rule_count_per_workspace" {
  description = "Number of mandatory Scheduled Query Rules created for each workspace (primary and every additional workspace)."
  value       = length(local.scheduled_queries)
}

output "scheduled_query_workspace_count" {
  description = "Number of Log Analytics workspaces carrying a mandatory rule set (primary + additional)."
  value       = 1 + length(var.log_analytics_workspaces)
}

output "aoai_dynamic_metric_alert_ids" {
  description = "Map of AOAI dynamic-threshold metric alert keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_metric_alert.aoai_dynamic_tokens : k => v.id }
}

output "aoai_auth_throttle_metric_alert_ids" {
  description = "Map of AOAI dynamic-threshold HTTP 401/429 AzureOpenAIRequests metric alert keys to ARM resource IDs."
  value       = { for k, v in azurerm_monitor_metric_alert.aoai_dynamic_auth_throttle_errors : k => v.id }
}
