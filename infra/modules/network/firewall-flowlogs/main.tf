# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Hub-Spoke Azure Firewall Premium (IDPS Deny + Threat Intel Deny + DNS Proxy) & VNet Flow Logs.

variable "name" {
  description = "Azure Firewall resource name."
  type        = string
}

variable "location" {
  description = "Azure region."
  type        = string
}

variable "resource_group_name" {
  description = "Resource group name."
  type        = string
}

variable "firewall_subnet_id" {
  description = "Subnet ID named AzureFirewallSubnet."
  type        = string
}

variable "network_watcher_name" {
  description = "Azure Network Watcher name in the target region."
  type        = string
}

variable "network_watcher_rg" {
  description = "Network Watcher resource group name."
  type        = string
}

variable "target_vnet_id" {
  description = "Target VNet resource ID monitored by VNet Flow Logs."
  type        = string
}

variable "flow_log_storage_account_id" {
  description = "Storage Account ID receiving VNet Flow Logs."
  type        = string
}

variable "log_analytics_workspace_id" {
  description = "Log Analytics workspace resource ID for Traffic Analytics."
  type        = string
}

variable "log_analytics_workspace_guid" {
  description = "Log Analytics workspace GUID for Traffic Analytics."
  type        = string
}

variable "tags" {
  description = "Resource tags."
  type        = map(string)
  default     = {}
}

resource "azurerm_public_ip" "firewall" {
  name                = "pip-${var.name}"
  location            = var.location
  resource_group_name = var.resource_group_name
  allocation_method   = "Static"
  sku                 = "Standard"
  tags                = var.tags
}

resource "azurerm_firewall_policy" "premium" {
  name                     = "afwp-${var.name}"
  resource_group_name      = var.resource_group_name
  location                 = var.location
  sku                      = "Premium"
  threat_intelligence_mode = "Deny"

  dns {
    proxy_enabled = true
  }

  intrusion_detection {
    mode = "Deny"
  }

  tags = var.tags
}

resource "azurerm_firewall" "hub" {
  name                = var.name
  location            = var.location
  resource_group_name = var.resource_group_name
  sku_name            = "AZFW_VNet"
  sku_tier            = "Premium"
  firewall_policy_id  = azurerm_firewall_policy.premium.id

  ip_configuration {
    name                 = "configuration"
    subnet_id            = var.firewall_subnet_id
    public_ip_address_id = azurerm_public_ip.firewall.id
  }

  tags = var.tags
}

resource "azurerm_network_watcher_flow_log" "vnet" {
  name                 = "fl-${var.name}"
  network_watcher_name = var.network_watcher_name
  resource_group_name  = var.network_watcher_rg
  target_resource_id   = var.target_vnet_id
  storage_account_id   = var.flow_log_storage_account_id
  enabled              = true
  version              = 2

  retention_policy {
    enabled = true
    days    = 30
  }

  traffic_analytics {
    enabled               = true
    workspace_id          = var.log_analytics_workspace_guid
    workspace_region      = var.location
    workspace_resource_id = var.log_analytics_workspace_id
    interval_in_minutes   = 10
  }

  tags = var.tags
}
