# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "resource_group_name" {
  description = "Resource group hosting the Scheduled Query Rules and AOAI dynamic metric alerts."
  type        = string
}

variable "location" {
  description = "Azure region for Scheduled Query Rules."
  type        = string
}

variable "log_analytics_workspace_id" {
  description = "Primary (FDAI) Log Analytics workspace ARM resource ID. Its rule set keeps the original resource addresses (mandatory[\"<rule>\"]) and names (<name_prefix>-<rule>)."
  type        = string
}

variable "log_analytics_workspaces" {
  description = <<-EOT
    Additional existing Log Analytics workspaces (lowercase slug key -> ARM resource ID) that
    already receive customer Activity Log / diagnostics. Every mandatory Scheduled Query Rule is
    created once per workspace (address mandatory["<key>/<rule>"], name <name_prefix>-<key>-<rule>)
    so the data is read in place, never copied. The primary workspace stays on
    log_analytics_workspace_id; the key "primary" is reserved.
  EOT
  type        = map(string)
  default     = {}

  validation {
    condition     = length(var.log_analytics_workspaces) <= 64
    error_message = "log_analytics_workspaces supports at most 64 additional workspaces (22 rules x 65 workspaces stays far below the 5,000 log search alert rules per subscription limit)."
  }

  validation {
    condition = alltrue([
      for k in keys(var.log_analytics_workspaces) : can(regex("^[a-z0-9][a-z0-9-]{0,23}$", k)) && k != "primary"
    ])
    error_message = "log_analytics_workspaces keys must be lowercase slugs (^[a-z0-9][a-z0-9-]{0,23}$) and must not be the reserved key \"primary\"."
  }

  validation {
    condition = alltrue([
      for id in values(var.log_analytics_workspaces) :
      can(regex("(?i)^/subscriptions/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/resourceGroups/[^/]+/providers/Microsoft\\.OperationalInsights/workspaces/[^/]+$", id))
    ])
    error_message = "log_analytics_workspaces values must be Log Analytics workspace ARM resource IDs."
  }

  validation {
    condition     = length(distinct([for id in values(var.log_analytics_workspaces) : lower(id)])) == length(var.log_analytics_workspaces)
    error_message = "log_analytics_workspaces must not list the same workspace twice."
  }
}

variable "critical_action_group_id" {
  description = "Action Group ID for High-priority alerts (Teams + SMS + FDAI Webhook)."
  type        = string
}

variable "additional_action_group_ids" {
  description = "Action Groups attached to every rule next to its notifying group (for example the FDAI Event Hub intake)."
  type        = list(string)
  default     = []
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

variable "allowed_key_callers" {
  description = "Approved callers that may read keys and credentials, excluded from the ex-03 volume and new-IP conditions (never from the post-RBAC one)."
  type        = list(string)
  default     = []
}

variable "allowed_observer_principals" {
  description = "FDAI observer identities, excluded from ex-03 like allowed_key_callers."
  type        = list(string)
  default     = []
}

variable "approved_slot_names" {
  description = "Approved non-restore deployment slot names, excluded from the pq-02 slot condition."
  type        = list(string)
  default     = []
}

variable "allowed_kv_caller_oids" {
  description = "Approved Key Vault service/platform caller OIDs excluded from ex-09 new-caller alerts (still subject to mass-read)."
  type        = list(string)
  default     = []
}

variable "known_stopped_app_resource_ids" {
  description = "Optional ARG-synced list of long-stopped App Service / slot ARM resource IDs (>90d stopped) included in PQ-01a."
  type        = list(string)
  default     = []
}

variable "allowed_egress_domains" {
  description = "Outbound addresses that ex-04 leaves alone; a name also covers its subdomains. The Microsoft platform hosts are added automatically."
  type        = list(string)
  default     = []
}

variable "allowed_egress_cidrs" {
  description = "Approved outbound IPv4 CIDRs for VNet Flow Log (NTANetAnalytics) external destination filtering."
  type        = list(string)
  default     = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]
}

variable "azure_internal_ip_cidrs" {
  description = "Internal RFC1918 / Azure private IPv4 CIDRs excluded from EX-08 new-SP external warmup alerts."
  type        = list(string)
  default     = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]
}

variable "off_hours_spike_multiplier" {
  description = "Initial dynamic multiplier for 00:00-06:00 KST App Service BytesSent/CpuTime/AppConnections vs 14d same-hour 15m bucket average."
  type        = number
  default     = 3.0
}

variable "off_hours_bytes_sent_floor" {
  description = "Absolute 15-minute BytesSent floor (bytes) for zero-baseline off-hours surge detection (default 10 MiB)."
  type        = number
  default     = 10485760
}

variable "off_hours_cpu_time_floor_secs" {
  description = "Absolute 15-minute CpuTime floor (seconds) for zero-baseline off-hours surge detection."
  type        = number
  default     = 30
}

variable "off_hours_connections_floor" {
  description = "Absolute 15-minute AppConnections floor for zero-baseline off-hours surge detection."
  type        = number
  default     = 20
}

variable "egress_high_volume_bytes" {
  description = "Outbound byte threshold per 15-minute window for VNet Flow Log and NAT Gateway large-transfer alerting."
  type        = number
  default     = 524288000 # 500 MiB
}

variable "kv_mass_secret_read_threshold" {
  description = "Key Vault secret/key/cert read count threshold per 15-minute window."
  type        = number
  default     = 25
}

variable "aoai_error_burst_threshold" {
  description = "Combined HTTP 401/429 error burst threshold per 15-minute window for AOAI diagnostics."
  type        = number
  default     = 20
}

variable "failed_recon_threshold_10m" {
  description = "Threshold for repeated Failed/Denied high-risk ARM reconnaissance attempts within 10 minutes."
  type        = number
  default     = 3
}

variable "mass_delete_threshold_10m" {
  description = "Distinct resources one caller may delete within a rolling 10 minutes before EX-12 alerts."
  type        = number
  default     = 20

  validation {
    condition     = var.mass_delete_threshold_10m >= 2 && var.mass_delete_threshold_10m <= 1000 && floor(var.mass_delete_threshold_10m) == var.mass_delete_threshold_10m
    error_message = "mass_delete_threshold_10m must be a whole number between 2 and 1000."
  }
}

variable "break_glass_upns" {
  description = "Designated Break-Glass emergency UPNs monitored with highest priority in EX-02."
  type        = list(string)
  default     = []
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
