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
  description = "Opt-in toggle to provision a subscription-level consumption budget alert (50%/80%/100% forecasted)."
  type        = bool
  default     = false
}

variable "monthly_budget_amount" {
  description = "Monthly budget threshold amount in subscription billing currency."
  type        = number
  default     = 1000
}

variable "budget_start_date" {
  description = "First day of the month (YYYY-MM-01T00:00:00Z) for the consumption budget time period."
  type        = string
  default     = "2026-01-01T00:00:00Z"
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

variable "aoai_token_spike_threshold_15m" {
  description = "15-minute ProcessedPromptTokens ceiling that fires an immediate high-cost usage signal to FDAI RiskGate."
  type        = number
  default     = 500000
}

variable "tags" {
  description = "Resource tags."
  type        = map(string)
  default     = {}
}
