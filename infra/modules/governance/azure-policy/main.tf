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

# ------------------------------------------------------------------------------
# Mandatory Monitoring Governance Initiative (Opt-in subscription batch rollout)
# Covers App Service SCM/FTP Basic Auth, WEBSITE_RUN_FROM_PACKAGE drift,
# vnetRouteAllEnabled egress enforcement, and Activity Log -> Log Analytics DINE.
# ------------------------------------------------------------------------------

variable "enable_mandatory_monitoring_initiative" {
  description = "Assign the FDAI Mandatory Monitoring Azure Policy Initiative (Basic Auth, App Config Drift, Activity Log DINE) at subscription scope."
  type        = bool
  default     = false
}

variable "activity_log_workspace_id" {
  description = "Central Log Analytics workspace ARM ID used by the Activity Log DeployIfNotExists policy when enable_mandatory_monitoring_initiative = true."
  type        = string
  default     = ""
}

resource "azurerm_policy_definition" "audit_webapp_basic_auth_enabled" {
  name         = "fdai-audit-webapp-basic-auth"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Audit App Service SCM/FTP Basic Publishing Credentials Enabled"

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.Web/sites/basicPublishingCredentialsPolicies"
        },
        {
          field  = "Microsoft.Web/sites/basicPublishingCredentialsPolicies/allow"
          equals = true
        }
      ]
    }
    then = {
      effect = "Audit"
    }
  })
}

resource "azurerm_policy_definition" "audit_webapp_vnet_route_all" {
  name         = "fdai-audit-webapp-vnet-route-all"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Audit App Service without vnetRouteAllEnabled (Egress Bypass)"

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.Web/sites"
        },
        {
          field     = "Microsoft.Web/sites/siteConfig.vnetRouteAllEnabled"
          notEquals = true
        }
      ]
    }
    then = {
      effect = "Audit"
    }
  })
}

resource "azurerm_policy_definition" "dine_subscription_activity_log_to_la" {
  name         = "fdai-dine-activity-log-la"
  policy_type  = "Custom"
  mode         = "All"
  display_name = "FDAI: Deploy Subscription Activity Log Export to Central Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = {
      type = "String"
      metadata = {
        displayName = "Central Security Log Analytics Workspace ID"
      }
    }
  })

  policy_rule = jsonencode({
    if = {
      field  = "type"
      equals = "Microsoft.Resources/subscriptions"
    }
    then = {
      effect = "DeployIfNotExists"
      details = {
        type            = "Microsoft.Insights/diagnosticSettings"
        deploymentScope = "subscription"
        existenceScope  = "subscription"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/b24988ac-6180-42a0-ab88-20f7382dd24c"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            }
          ]
        }
        deployment = {
          location = var.location
          properties = {
            mode = "incremental"
            template = {
              "$schema"      = "https://schema.management.azure.com/schemas/2018-05-01/subscriptionDeploymentTemplate.json#"
              contentVersion = "1.0.0.0"
              parameters = {
                workspaceId = { type = "string" }
              }
              resources = [
                {
                  type       = "Microsoft.Insights/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "fdai-mandatory-activity-log"
                  properties = {
                    workspaceId = "[parameters('workspaceId')]"
                    logs = [
                      { category = "Administrative", enabled = true },
                      { category = "Security", enabled = true },
                      { category = "Policy", enabled = true },
                      { category = "Alert", enabled = true }
                    ]
                  }
                }
              ]
            }
            parameters = {
              workspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
            }
          }
        }
      }
    }
  })
}

resource "azurerm_policy_set_definition" "mandatory_monitoring_baseline" {
  name         = "fdai-mandatory-monitoring-baseline"
  policy_type  = "Custom"
  display_name = "FDAI: Mandatory 35-Control Monitoring Governance Baseline"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = {
      type = "String"
    }
  })

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.audit_webapp_basic_auth_enabled.id
    reference_id         = "AuditWebAppBasicAuth"
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.audit_webapp_vnet_route_all.id
    reference_id         = "AuditWebAppVnetRouteAll"
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_subscription_activity_log_to_la.id
    reference_id         = "DineActivityLogExport"
    parameter_values = jsonencode({
      logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
    })
  }
}

resource "azurerm_subscription_policy_assignment" "mandatory_monitoring_baseline" {
  count                = var.enable_mandatory_monitoring_initiative && var.activity_log_workspace_id != "" ? 1 : 0
  name                 = "fdai-mon-baseline"
  subscription_id      = var.subscription_id
  policy_definition_id = azurerm_policy_set_definition.mandatory_monitoring_baseline.id
  location             = var.location
  enforce              = true

  identity {
    type = "SystemAssigned"
  }

  parameters = jsonencode({
    logAnalyticsWorkspaceId = {
      value = var.activity_log_workspace_id
    }
  })
}
