# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

output "alert_rule_ids" {
  description = "Map of mandatory Activity Log Alert keys to ARM resource IDs."
  value       = { for k, v in azapi_resource.mandatory : k => v.id }
}

output "alert_rule_count" {
  description = "Total number of subscription-scoped mandatory Activity Log Alert rules provisioned."
  value       = length(azapi_resource.mandatory)
}

output "action_group_routes" {
  description = "Map of mandatory Activity Log Alert keys to their routing class (critical | webhook | medium)."
  value       = local.mandatory_activity_log_routes
}

output "dine_baseline" {
  description = "Single-source rule set (control, operations, priority, routing class) and digest consumed by the Azure Policy DeployIfNotExists Activity Log Alert definition so subscription-wide rollout never drifts from this module."
  value = {
    rules       = local.dine_rules
    digest      = local.rules_digest
    name_prefix = var.name_prefix
  }
}
