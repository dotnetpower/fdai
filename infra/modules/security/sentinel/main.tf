# Dedicated Microsoft Sentinel (SIEM/SOAR) onboarding on an uncapped security Log Analytics workspace.
# Prevents MITRE T1562.008 Audit Blinding caused by low daily ingestion caps.

variable "name" {
  description = "Security-dedicated Log Analytics workspace name."
  type        = string
}

variable "location" {
  description = "Azure region."
  type        = string
}

variable "resource_group_name" {
  description = "Enclosing resource group name."
  type        = string
}

variable "retention_in_days" {
  description = "Security audit log retention in days (minimum 90 for production forensics)."
  type        = number
  default     = 90
}

variable "tags" {
  description = "Resource tags."
  type        = map(string)
  default     = {}
}

resource "azurerm_log_analytics_workspace" "security" {
  name                = var.name
  location            = var.location
  resource_group_name = var.resource_group_name
  sku                 = "PerGB2018"
  retention_in_days   = var.retention_in_days
  daily_quota_gb      = -1
  tags                = var.tags
}

resource "azurerm_sentinel_log_analytics_workspace_onboarding" "primary" {
  workspace_id                 = azurerm_log_analytics_workspace.security.id
  customer_managed_key_enabled = false
}

resource "azurerm_sentinel_alert_rule_scheduled" "canary_tripwire" {
  name                       = "fdai-canary-honeytoken-tripwire"
  log_analytics_workspace_id = azurerm_log_analytics_workspace.security.id
  display_name               = "FDAI P0: Canary Honeytoken Secret Accessed"
  severity                   = "High"
  query                      = <<-KQL
    AzureDiagnostics
    | where ResourceProvider == "MICROSOFT.KEYVAULT"
    | where OperationName in ("SecretGet", "SecretList")
    | where id_s has "canary-decoy"
  KQL
  query_frequency            = "PT5M"
  query_period               = "PT5M"
  trigger_operator           = "GreaterThan"
  trigger_threshold          = 0
  depends_on                 = [azurerm_sentinel_log_analytics_workspace_onboarding.primary]
}
