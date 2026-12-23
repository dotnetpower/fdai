variable "subscription_id" {
  description = "Target Azure subscription ARM resource ID (/subscriptions/<uuid>)."
  type        = string
}

variable "resource_group_name" {
  description = "Resource group hosting the subscription-scoped Activity Log Alert rules."
  type        = string
}

variable "location" {
  description = "Azure region for alert rule resource metadata (Activity Log Alerts are global)."
  type        = string
  default     = "global"
}

variable "name_prefix" {
  description = "Naming prefix for Activity Log Alert resources."
  type        = string
  default     = "fdai-mon"
}

variable "critical_action_group_id" {
  description = "Action Group ID for High-priority Teams + SMS + FDAI Webhook notifications."
  type        = string
}

variable "medium_action_group_id" {
  description = "Action Group ID for Medium-priority Teams + FDAI Webhook notifications."
  type        = string
}

variable "fdai_webhook_action_group_id" {
  description = "Action Group ID forwarding contextual alerts to FDAI ingress for allowlist/KST/baseline filtering before SMS dispatch."
  type        = string
}

variable "direct_sms_for_contextual_high" {
  description = "If true, also route contextual High-priority alerts (#1,#2,#4,#6,#8,#10,#19,#20) directly to critical_action_group_id (SMS). Defaults to false to avoid CI/CD SMS noise."
  type        = bool
  default     = false
}

variable "enabled" {
  description = "Master toggle to enable or disable all 21 mandatory Activity Log Alert rules."
  type        = bool
  default     = true
}

variable "tags" {
  description = "Resource tags applied to all alert rules."
  type        = map(string)
  default     = {}
}
