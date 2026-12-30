# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Azure Front Door Premium + Managed WAF (OWASP DRS 2.1 + Bot Manager) edge protection.
# Replaces AzureCloud -> TCP 80 plaintext ingress with Private Link Origin + Edge WAF.

variable "name" {
  description = "Front Door Premium profile name."
  type        = string
}

variable "resource_group_name" {
  description = "Resource group name."
  type        = string
}

variable "tags" {
  description = "Resource tags."
  type        = map(string)
  default     = {}
}

resource "azurerm_cdn_frontdoor_profile" "edge" {
  name                = var.name
  resource_group_name = var.resource_group_name
  sku_name            = "Premium_AzureFrontDoor"
  tags                = var.tags
}

resource "azurerm_cdn_frontdoor_firewall_policy" "waf" {
  name                = replace("waf${var.name}", "-", "")
  resource_group_name = var.resource_group_name
  sku_name            = azurerm_cdn_frontdoor_profile.edge.sku_name
  enabled             = true
  mode                = "Prevention"

  managed_rule {
    type    = "Microsoft_DefaultRuleSet"
    version = "2.1"
    action  = "Block"
  }

  managed_rule {
    type    = "Microsoft_BotManagerRuleSet"
    version = "1.0"
    action  = "Block"
  }

  tags = var.tags
}
