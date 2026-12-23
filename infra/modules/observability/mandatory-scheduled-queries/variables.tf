variable "resource_group_name" {
  description = "Resource group hosting the Scheduled Query Rules and AOAI dynamic metric alerts."
  type        = string
}

variable "location" {
  description = "Azure region for Scheduled Query Rules."
  type        = string
}

variable "log_analytics_workspace_id" {
  description = "Central security Log Analytics workspace ARM resource ID."
  type        = string
}

variable "critical_action_group_id" {
  description = "Action Group ID for High-priority alerts (Teams + SMS + FDAI Webhook)."
  type        = string
}

variable "medium_action_group_id" {
  description = "Action Group ID for Medium-priority alerts (Teams + FDAI Webhook)."
  type        = string
}

variable "name_prefix" {
  description = "Naming prefix for alert rules."
  type        = string
  default     = "fdai-mon"
}

variable "cicd_caller_allowlist" {
  description = "Approved CI/CD deployment service principal callers excluded from non-CI drift alerts."
  type        = list(string)
  default     = []
}

variable "allowed_egress_domains" {
  description = "Approved outbound FQDN suffixes for Azure Firewall egress checks."
  type        = list(string)
  default     = ["azure.com", "microsoft.com", "windows.net"]
}

variable "off_hours_spike_multiplier" {
  description = "Initial dynamic multiplier for 00:00-06:00 KST App Service BytesSent/CpuTime/AppConnections vs 14d same-hour average."
  type        = number
  default     = 3.0
}

variable "egress_high_volume_bytes" {
  description = "Outbound byte threshold per 15-minute window for VNet Flow Log large-transfer alerting."
  type        = number
  default     = 524288000 # 500 MiB
}

variable "kv_mass_secret_read_threshold" {
  description = "Key Vault secret read count threshold per 15-minute window."
  type        = number
  default     = 25
}

variable "aoai_error_burst_threshold" {
  description = "Combined HTTP 401/429 error burst threshold per 15-minute window for AOAI diagnostics."
  type        = number
  default     = 20
}

variable "aoai_resource_ids" {
  description = "Optional map of logical key -> Azure OpenAI account ARM IDs for dynamic-threshold metric alerts (Section 3 #10)."
  type        = map(string)
  default     = {}
}

variable "enabled" {
  description = "Master toggle to enable or disable all scheduled query rules."
  type        = bool
  default     = true
}

variable "tags" {
  description = "Resource tags applied to all alert rules."
  type        = map(string)
  default     = {}
}
