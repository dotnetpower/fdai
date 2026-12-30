# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "name_prefix" {
  description = "Naming prefix for the governed cost-spike containment Automation Account, Runbook, and alerts."
  type        = string
  default     = "fdai-cost-guard"
}

variable "resource_group_name" {
  description = "Resource group hosting the Automation Account and short-term usage metric alerts."
  type        = string
}

variable "location" {
  description = "Azure region for the Automation Account."
  type        = string
}

variable "subscription_id" {
  description = "Target Azure subscription ARM resource ID (/subscriptions/<uuid>)."
  type        = string
}

variable "risk_gate_action_group_id" {
  description = "Action Group ID forwarding usage/budget spike alerts into FDAI RiskGate (never directly bypassing human/A3-E approval)."
  type        = string
}

variable "enable_subscription_budget" {
  description = "Opt-in toggle to provision a subscription-level consumption budget alert (budget_forecast_thresholds Forecasted, default 50/80/100%, plus 100% Actual)."
  type        = bool
  default     = false
}

variable "monthly_budget_amount" {
  description = "Monthly budget threshold amount in subscription billing currency."
  type        = number
  default     = 1000
}

variable "budget_start_date" {
  description = "Optional first day of the month (YYYY-MM-01T00:00:00Z) for the consumption budget; leave empty to default to the active deployment month."
  type        = string
  default     = ""
}

variable "budget_forecast_thresholds" {
  description = "Forecasted budget notification thresholds (percent of monthly_budget_amount). A 100% Actual notification is always added; Azure allows at most 5 notifications per budget."
  type        = list(number)
  default     = [50, 80, 100]

  validation {
    condition = (
      length(var.budget_forecast_thresholds) >= 1 &&
      length(distinct(var.budget_forecast_thresholds)) == length(var.budget_forecast_thresholds) &&
      length(var.budget_forecast_thresholds) <= 4 &&
      alltrue([for t in var.budget_forecast_thresholds : t > 0 && t <= 1000])
    )
    error_message = "budget_forecast_thresholds must hold 1-4 distinct percentages in (0, 1000] (plus the fixed 100% Actual notification, Azure caps budgets at 5 notifications)."
  }
}

variable "budget_contact_emails" {
  description = "Optional contact emails for budget notifications."
  type        = list(string)
  default     = []
}

variable "monitored_aoai_resource_ids" {
  description = "Map of logical key -> AOAI account ARM ID for 5-minute short-term token surge alerting."
  type        = map(string)
  default     = {}
}

variable "monitored_app_service_plan_ids" {
  description = "Optional map of logical key -> App Service Plan ARM ID for CPU/instance cost-spike alerting."
  type        = map(string)
  default     = {}
}

variable "monitored_vm_ids" {
  description = "Optional map of logical key -> Virtual Machine ARM ID for dynamic-threshold Percentage CPU cost-spike alerting."
  type        = map(string)
  default     = {}
}

variable "usage_spike_alert_sensitivity" {
  description = "Dynamic-threshold sensitivity (Low | Medium | High) for EX-06 AOAI request and VM CPU usage spike alerts."
  type        = string
  default     = "Medium"

  validation {
    condition     = contains(["Low", "Medium", "High"], var.usage_spike_alert_sensitivity)
    error_message = "usage_spike_alert_sensitivity must be Low, Medium, or High."
  }
}

variable "enable_app_service_scale_out_alert" {
  description = "Provision one subscription-scoped Autoscale scale-out Activity Log alert (App Service Plan instance count increase) routed to FDAI RiskGate. Counts against the 100 Activity Log Alert per-subscription quota."
  type        = bool
  default     = true
}

variable "log_analytics_workspace_id" {
  description = "Optional Log Analytics workspace ARM ID for daily billable ingestion spike alerting."
  type        = string
  default     = ""
}

variable "log_analytics_daily_gb_threshold" {
  description = "Daily billable Log Analytics ingestion ceiling (GB) before firing an EX-06 cost-spike signal."
  type        = number
  default     = 20
}

variable "aoai_token_spike_threshold_15m" {
  description = "15-minute ProcessedPromptTokens ceiling that fires an immediate high-cost usage signal to FDAI RiskGate."
  type        = number
  default     = 500000
}

variable "aoai_generated_token_spike_threshold_15m" {
  description = "15-minute GeneratedTokens ceiling that fires an immediate high-cost usage signal to FDAI RiskGate."
  type        = number
  default     = 250000
}

variable "app_plan_cpu_spike_threshold_percent" {
  description = "15-minute App Service Plan average CPU percentage ceiling for short-term compute spike alerting."
  type        = number
  default     = 85
}

variable "enable_least_privilege_rbac" {
  description = "Opt-in toggle to provision a least-privilege Custom RBAC Role (App Service Stop + AOAI Public Access/Deployment scale only; Delete forbidden) and assign it to the Automation Account MI."
  type        = bool
  default     = false
}

variable "private_endpoint_subnet_id" {
  description = "Optional subnet ID to attach Private Endpoints (Webhook / DSCAndHybridWorker) to the Automation Account when public_network_access_enabled = false."
  type        = string
  default     = ""
}

variable "vnet_id" {
  description = "Optional VNet ARM ID linked to privatelink.azure-automation.net Private DNS Zone when private_endpoint_subnet_id is set."
  type        = string
  default     = ""
}

variable "hybrid_worker_group_name" {
  description = "Optional Hybrid Runbook Worker Group name for private-network execution."
  type        = string
  default     = ""
}

variable "tags" {
  description = "Resource tags."
  type        = map(string)
  default     = {}
}
