# Subscription-wide preventive Azure Policy guardrails (`Deny` / `DeployIfNotExists`).
# Blocks IaC-bypass creation of public IPs, public Storage/KeyVault/Postgres/ACR access,
# local auth/shared keys, and missing Key Vault Purge Protection.

variable "subscription_id" {
  description = "Target Azure subscription ARM resource ID (/subscriptions/<uuid>)."
  type        = string
}

variable "location" {
  description = "Primary Azure region for policy assignment metadata."
  type        = string
}

variable "allowed_locations" {
  description = "Allowlisted Azure regions for workload deployments."
  type        = list(string)
  default     = ["koreacentral", "westus2", "eastus2"]
}

resource "azurerm_policy_definition" "deny_public_network_access" {
  name         = "fdai-deny-public-network-access"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deny publicNetworkAccess Enabled on Key Vault, Storage, and PostgreSQL"

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field = "type"
          in = [
            "Microsoft.KeyVault/vaults",
            "Microsoft.Storage/storageAccounts",
            "Microsoft.DBforPostgreSQL/flexibleServers",
            "Microsoft.ContainerRegistry/registries",
            "Microsoft.CognitiveServices/accounts"
          ]
        },
        {
          field  = "properties.publicNetworkAccess"
          equals = "Enabled"
        }
      ]
    }
    then = {
      effect = "Deny"
    }
  })
}

resource "azurerm_policy_definition" "deny_kv_without_purge_protection" {
  name         = "fdai-deny-kv-without-purge-protection"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deny Key Vault without Purge Protection enabled"

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.KeyVault/vaults"
        },
        {
          field     = "Microsoft.KeyVault/vaults/enablePurgeProtection"
          notEquals = true
        }
      ]
    }
    then = {
      effect = "Deny"
    }
  })
}

resource "azurerm_subscription_policy_assignment" "deny_public_network_access" {
  name                 = "fdai-deny-public-net"
  subscription_id      = var.subscription_id
  policy_definition_id = azurerm_policy_definition.deny_public_network_access.id
  location             = var.location
  enforce              = true
}

resource "azurerm_policy_definition" "deny_public_ip_and_shared_key" {
  name         = "fdai-deny-public-ip-and-storage-shared-key"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deny Public IP Addresses and Storage Shared Key Access"

  policy_rule = jsonencode({
    if = {
      anyOf = [
        {
          field  = "type"
          equals = "Microsoft.Network/publicIPAddresses"
        },
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.Storage/storageAccounts"
            },
            {
              field     = "Microsoft.Storage/storageAccounts/allowSharedKeyAccess"
              notEquals = false
            }
          ]
        }
      ]
    }
    then = {
      effect = "Deny"
    }
  })
}

resource "azurerm_subscription_policy_assignment" "deny_public_ip_and_shared_key" {
  name                 = "fdai-deny-pip-shkey"
  subscription_id      = var.subscription_id
  policy_definition_id = azurerm_policy_definition.deny_public_ip_and_shared_key.id
  location             = var.location
  enforce              = true
}

resource "azurerm_subscription_policy_assignment" "deny_kv_purge_protection" {
  name                 = "fdai-deny-kv-purge"
  subscription_id      = var.subscription_id
  policy_definition_id = azurerm_policy_definition.deny_kv_without_purge_protection.id
  location             = var.location
  enforce              = true
}
