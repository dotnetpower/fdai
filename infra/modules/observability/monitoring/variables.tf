# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

variable "workload" {
  type = string
}

variable "resource_group_name" {
  type = string
}

variable "location" {
  description = "Azure region for resource-group-scoped Monitor alert rules."
  type        = string

  validation {
    condition     = trimspace(var.location) != ""
    error_message = "location must not be empty."
  }
}

variable "log_analytics_workspace_id" {
  description = "Log Analytics workspace the diagnostic settings stream to."
  type        = string
}

variable "action_group_name" {
  type    = string
  default = "ag-fdai-alerts"
}

variable "action_group_short_name" {
  description = "<= 12 chars, shown in SMS/email."
  type        = string
  default     = "fdai"
}

variable "alert_email" {
  description = "Email that receives alerts. Empty = no email receiver."
  type        = string
  default     = ""
}

variable "alert_webhook_url" {
  description = "Webhook (FDAI ingress / Slack / PagerDuty) for alerts. May carry ?code= secret query param; marked sensitive. Empty = none."
  type        = string
  default     = ""
  sensitive   = true
}

variable "alert_webhook_aad_object_id" {
  description = "Optional Entra ID application/service-principal Object ID for Azure Monitor Action Group aad_auth on FDAI webhooks."
  type        = string
  default     = ""
}

variable "alert_webhook_aad_identifier_uri" {
  description = "Optional Entra ID application identifier URI (audience) for Action Group aad_auth."
  type        = string
  default     = ""
}

variable "alert_webhook_aad_tenant_id" {
  description = "Optional Entra ID tenant GUID for Action Group aad_auth."
  type        = string
  default     = ""
}

variable "mandatory_alert_event_hub" {
  description = "Event Hub that receives mandatory alerts (common alert schema) through its own Action Group. Core reads it over the Kafka endpoint, so no inbound webhook is needed. Null = no Event Hub intake."
  type = object({
    namespace_name  = string
    event_hub_name  = string
    subscription_id = string
  })
  default = null
}

variable "mandatory_alert_event_hub_verified" {
  description = "Set true only after a test alert was seen arriving through the Event Hub. Contextual High alerts then go to FDAI for filtering instead of the primary Action Group."
  type        = bool
  default     = false
}

variable "resource_group_id" {
  description = "Resource ID of resource_group_name; required for the Event Hub intake Action Group."
  type        = string
  default     = null

  validation {
    condition     = var.mandatory_alert_event_hub == null || var.resource_group_id != null
    error_message = "resource_group_id is required when mandatory_alert_event_hub is set."
  }
}

variable "teams_webhook_url" {
  description = "Microsoft Teams Workflows / Adaptive Card webhook URL for real-time security alerting (Section 3 #5). Empty = none."
  type        = string
  default     = ""
  sensitive   = true
}

variable "security_sms_receivers" {
  description = "SMS receivers for High-priority security alerts (Section 3 #5). Kept empty by default; provide externally via tfvars/Key Vault."
  type = list(object({
    name         = string
    country_code = string
    phone_number = string
  }))
  default   = []
  sensitive = true
}

variable "security_logic_app_resource_id" {
  description = "Optional Logic App ARM resource ID attached as logic_app_receiver on the security critical and medium Action Groups. Null = none; must be set together with security_logic_app_callback_url."
  type        = string
  default     = null
}

variable "security_logic_app_callback_url" {
  description = "Optional Logic App HTTP trigger callback URL (carries a SAS signature; sensitive) for the security Action Group logic_app_receiver. Null = none."
  type        = string
  default     = null
  sensitive   = true

  validation {
    condition     = (var.security_logic_app_callback_url == null) == (var.security_logic_app_resource_id == null)
    error_message = "security_logic_app_resource_id and security_logic_app_callback_url must be set together (or both left null)."
  }
}

# Resource ids to monitor. Empty string skips that resource's alerts.
variable "postgres_id" {
  type    = string
  default = ""
}

variable "key_vault_id" {
  type    = string
  default = ""
}

variable "event_hub_namespace_id" {
  type    = string
  default = ""
}

variable "container_app_id" {
  type    = string
  default = ""
}

# Tunable thresholds.
variable "postgres_cpu_threshold" {
  type    = number
  default = 80
}

variable "postgres_connection_threshold" {
  type    = number
  default = 80
}

variable "container_app_restart_threshold" {
  type    = number
  default = 5
}

variable "event_bus_consumer_lag_threshold" {
  description = "Per-partition ingress lag that triggers the consumer-stall alert."
  type        = number
  default     = 100

  validation {
    condition = (
      var.event_bus_consumer_lag_threshold >= 1 &&
      var.event_bus_consumer_lag_threshold <= 1000000
    )
    error_message = "event_bus_consumer_lag_threshold must be between 1 and 1000000."
  }
}

variable "tags" {
  type    = map(string)
  default = {}
}
