# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Microsoft Defender for Cloud (CNAPP) subscription-wide threat protection plans & alert export.
# Mandatory 5 core plans (Section 3 #11): AppServices, Arm, StorageAccounts, KeyVaults, AI.
# AppServices and AI carry per-instance / usage-based pricing and are opt-in via explicit
# cost-review toggles (`enable_defender_appservices_plan`, `enable_defender_ai_plan`).

variable "plans" {
  description = "Base Defender for Cloud Standard plans to enforce across the subscription."
  type        = set(string)
  default = [
    "Arm",
    "CloudPosture",
    "Containers",
    "Dns",
    "KeyVaults",
    "OpenSourceRelationalDatabases",
    "StorageAccounts",
    "VirtualMachines",
  ]
}

variable "plan_subplans" {
  description = "Optional Defender for Cloud subplans by resource_type (e.g., StorageAccounts -> DefenderForStorageV2, Arm -> PerSubscription, P5-09)."
  type        = map(string)
  default = {
    StorageAccounts = "DefenderForStorageV2"
    Arm             = "PerSubscription"
  }
}

variable "enable_defender_appservices_plan" {
  description = "Enable Defender for App Service (AppServices Standard plan). Verify instance-based monthly cost before enabling."
  type        = bool
  default     = false
}

variable "enable_defender_ai_plan" {
  description = "Enable Defender for AI Services (AI Standard plan). Verify AI consumption/token pricing before enabling."
  type        = bool
  default     = false
}

variable "enable_defender_alert_export" {
  description = "Opt-in Continuous Export of High/Medium Defender for Cloud SecurityAlerts to Log Analytics (for Teams/SMS routing)."
  type        = bool
  default     = false
}

variable "subscription_id" {
  description = "Target subscription ARM ID (/subscriptions/<uuid>) for Continuous Export scope when enable_defender_alert_export = true."
  type        = string
  default     = ""
}

variable "resource_group_name" {
  description = "Resource group hosting the Continuous Export automation rule when enable_defender_alert_export = true."
  type        = string
  default     = ""
}

variable "location" {
  description = "Azure region for the Continuous Export automation rule."
  type        = string
  default     = "koreacentral"
}

variable "log_analytics_workspace_id" {
  description = "Destination Log Analytics workspace ARM ID for Defender Continuous Export."
  type        = string
  default     = ""
}

variable "tags" {
  description = "Resource tags."
  type        = map(string)
  default     = {}
}

locals {
  effective_plans = toset(concat(
    tolist(var.plans),
    var.enable_defender_appservices_plan ? ["AppServices"] : [],
    var.enable_defender_ai_plan ? ["AI"] : [],
  ))
}

resource "azurerm_security_center_subscription_pricing" "plans" {
  for_each      = local.effective_plans
  tier          = "Standard"
  resource_type = each.value
  subplan       = lookup(var.plan_subplans, each.value, null)
}

# P2-5: Continuous Export of High/Medium Defender alerts into Log Analytics so Scheduled Queries / Logic Apps route to Teams + SMS.
resource "azurerm_security_center_automation" "defender_alerts_export" {
  count               = var.enable_defender_alert_export && var.subscription_id != "" && var.resource_group_name != "" && var.log_analytics_workspace_id != "" ? 1 : 0
  name                = "fdai-defender-alerts-continuous-export"
  location            = var.location
  resource_group_name = var.resource_group_name
  scopes              = [var.subscription_id]
  enabled             = true
  description         = "FDAI EX-11: Continuous export of High and Medium Microsoft Defender for Cloud alerts to Log Analytics."

  action {
    type        = "loganalytics"
    resource_id = var.log_analytics_workspace_id
  }

  source {
    event_source = "Alerts"
    # Separate rule_set blocks evaluate with logical OR (High OR Medium).
    # Putting both rules inside a single rule_set evaluates as logical AND (always false).
    rule_set {
      rule {
        property_path  = "Severity"
        operator       = "Equals"
        expected_value = "High"
        property_type  = "String"
      }
    }
    rule_set {
      rule {
        property_path  = "Severity"
        operator       = "Equals"
        expected_value = "Medium"
        property_type  = "String"
      }
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-11"
  })
}

output "enabled_standard_plans" {
  description = "Defender for Cloud Standard plans enabled on this subscription."
  value       = sort(tolist(local.effective_plans))
}

output "pending_cost_review_mandatory_plans" {
  description = "Mandatory Section 3 #11 Defender plans awaiting explicit cost review opt-in."
  value = compact([
    var.enable_defender_appservices_plan ? "" : "AppServices",
    var.enable_defender_ai_plan ? "" : "AI",
  ])
}

output "defender_alert_export_id" {
  description = "Continuous Export automation ID when enabled, else empty string."
  value       = try(azurerm_security_center_automation.defender_alerts_export[0].id, "")
}
