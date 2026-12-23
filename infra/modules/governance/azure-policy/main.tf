# Subscription-wide preventive Azure Policy guardrails (`Deny` / `Audit` / `DeployIfNotExists`).
# Blocks IaC-bypass creation of public IPs, public Storage/KeyVault/Postgres/ACR access,
# local auth/shared keys, and missing Key Vault Purge Protection.
# Mandatory Monitoring Initiative (Wave 3/4): Resource Diagnostic Settings DINE policies
# (Subscription Activity Log, App Service, App Service Slots, Key Vault, AOAI) + Audit/Deny preventive toggles.

variable "subscription_id" {
  description = "Target Azure subscription ARM resource ID (/subscriptions/<uuid>)."
  type        = string
}

variable "location" {
  description = "Primary Azure region for policy assignment metadata."
  type        = string
}

variable "allowed_locations" {
  description = "Allowlisted Azure regions for workload and AI deployments."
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
# Covers App Service SCM/FTP Basic Auth (sites & slots), vnetRouteAllEnabled,
# unapproved AI regions, SQL 0.0.0.0..255.255.255.255 firewall (Audit/Deny toggle),
# and Resource Diagnostic Settings DINE policies (Activity Log, App Service, KV, AOAI).
# ------------------------------------------------------------------------------

variable "enable_mandatory_monitoring_initiative" {
  description = "Assign the FDAI Mandatory Monitoring Azure Policy Initiative at subscription scope."
  type        = bool
  default     = false
}

variable "mandatory_policy_enforcement_mode" {
  description = "Effect for preventive Mandatory Monitoring policies (Basic Auth, SQL open FW, unapproved AI region): Audit (safe default) or Deny (preventive enforcement)."
  type        = string
  default     = "Audit"

  validation {
    condition     = contains(["Audit", "Deny"], var.mandatory_policy_enforcement_mode)
    error_message = "mandatory_policy_enforcement_mode must be 'Audit' or 'Deny'."
  }
}

variable "activity_log_workspace_id" {
  description = "Central Log Analytics workspace ARM ID used by the Activity Log and Resource Diagnostic DINE policies."
  type        = string
  default     = ""
}

variable "assign_dine_remediation_roles" {
  description = "Grant Monitoring Contributor and Log Analytics Contributor at subscription scope to the Mandatory Monitoring Policy Assignment Managed Identity so DINE diagnostic policies can remediate (BUG-09)."
  type        = bool
  default     = true
}

resource "azurerm_policy_definition" "audit_webapp_basic_auth_enabled" {
  name         = "fdai-audit-webapp-basic-auth"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Audit/Deny App Service & Slot SCM/FTP Basic Publishing Credentials Enabled"

  parameters = jsonencode({
    effect = {
      type          = "String"
      allowedValues = ["Audit", "Deny"]
      defaultValue  = "Audit"
    }
  })

  policy_rule = jsonencode({
    if = {
      anyOf = [
        {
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
        },
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies"
            },
            {
              field  = "Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies/allow"
              equals = true
            }
          ]
        }
      ]
    }
    then = {
      effect = "[parameters('effect')]"
    }
  })
}

resource "azurerm_policy_definition" "audit_webapp_vnet_route_all" {
  name         = "fdai-audit-webapp-vnet-route-all"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Audit/Deny App Service & Slot without vnetRouteAllEnabled (Egress Bypass)"

  parameters = jsonencode({
    effect = {
      type          = "String"
      allowedValues = ["Audit", "Deny"]
      defaultValue  = "Audit"
    }
  })

  policy_rule = jsonencode({
    if = {
      anyOf = [
        {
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
        },
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.Web/sites/slots"
            },
            {
              field     = "Microsoft.Web/sites/slots/siteConfig.vnetRouteAllEnabled"
              notEquals = true
            }
          ]
        }
      ]
    }
    then = {
      effect = "[parameters('effect')]"
    }
  })
}

resource "azurerm_policy_definition" "guard_unapproved_ai_region" {
  name         = "fdai-guard-unapproved-ai-region"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Audit/Deny Cognitive Services & Azure OpenAI Outside Approved Regions"

  parameters = jsonencode({
    effect = {
      type          = "String"
      allowedValues = ["Audit", "Deny"]
      defaultValue  = "Audit"
    }
    allowedLocations = {
      type = "Array"
    }
  })

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.CognitiveServices/accounts"
        },
        {
          field = "location"
          notIn = "[parameters('allowedLocations')]"
        }
      ]
    }
    then = {
      effect = "[parameters('effect')]"
    }
  })
}

resource "azurerm_policy_definition" "guard_sql_open_firewall" {
  name         = "fdai-guard-sql-open-firewall"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Audit/Deny Azure SQL, PostgreSQL & MySQL Internet-Wide Firewall Rule (0.0.0.0..255.255.255.255)"

  parameters = jsonencode({
    effect = {
      type          = "String"
      allowedValues = ["Audit", "Deny"]
      defaultValue  = "Audit"
    }
  })

  policy_rule = jsonencode({
    if = {
      anyOf = [
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.Sql/servers/firewallRules"
            },
            {
              field  = "Microsoft.Sql/servers/firewallRules/startIpAddress"
              equals = "0.0.0.0"
            },
            {
              field = "Microsoft.Sql/servers/firewallRules/endIpAddress"
              in    = ["0.0.0.0", "255.255.255.255"]
            }
          ]
        },
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules"
            },
            {
              field  = "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules/startIpAddress"
              equals = "0.0.0.0"
            },
            {
              field = "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules/endIpAddress"
              in    = ["0.0.0.0", "255.255.255.255"]
            }
          ]
        },
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.DBforMySQL/flexibleServers/firewallRules"
            },
            {
              field  = "Microsoft.DBforMySQL/flexibleServers/firewallRules/startIpAddress"
              equals = "0.0.0.0"
            },
            {
              field = "Microsoft.DBforMySQL/flexibleServers/firewallRules/endIpAddress"
              in    = ["0.0.0.0", "255.255.255.255"]
            }
          ]
        }
      ]
    }
    then = {
      effect = "[parameters('effect')]"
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
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa",
          "/providers/microsoft.authorization/roleDefinitions/92aaf0da-9dab-42b6-94a3-d43ce8d16293"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            },
            {
              count = {
                field = "Microsoft.Insights/diagnosticSettings/logs[*]"
                where = {
                  field  = "Microsoft.Insights/diagnosticSettings/logs[*].enabled"
                  equals = true
                }
              }
              greater = 0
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

# P2-1 / P4-05: Resource Diagnostic Settings DINE policies so PQ-01/03 & EX-09/10 KQL never suffer telemetry silence.
# Exclude Function Apps (`functionapp`) and Logic Apps Standard (`workflowapp`) from App Service HTTP/Audit/Platform
# categories because ARM rejects unsupported log categories with BadRequest; Function Apps use a dedicated DINE policy below.
resource "azurerm_policy_definition" "dine_app_service_diagnostics" {
  name         = "fdai-dine-appservice-diag-la"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deploy App Service Diagnostic Settings (HTTP/Audit/Platform Logs & Metrics) to Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = { type = "String" }
  })

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.Web/sites"
        },
        {
          field       = "kind"
          notContains = "functionapp"
        },
        {
          field       = "kind"
          notContains = "workflowapp"
        }
      ]
    }
    then = {
      effect = "DeployIfNotExists"
      details = {
        type = "Microsoft.Insights/diagnosticSettings"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa",
          "/providers/microsoft.authorization/roleDefinitions/92aaf0da-9dab-42b6-94a3-d43ce8d16293"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            },
            {
              count = {
                field = "Microsoft.Insights/diagnosticSettings/logs[*]"
                where = {
                  field  = "Microsoft.Insights/diagnosticSettings/logs[*].enabled"
                  equals = true
                }
              }
              greater = 0
            }
          ]
        }
        deployment = {
          properties = {
            mode = "incremental"
            template = {
              "$schema"      = "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#"
              contentVersion = "1.0.0.0"
              parameters = {
                resourceName = { type = "string" }
                workspaceId  = { type = "string" }
              }
              resources = [
                {
                  type       = "Microsoft.Web/sites/providers/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "[concat(parameters('resourceName'), '/Microsoft.Insights/fdai-mandatory-diag')]"
                  properties = {
                    workspaceId = "[parameters('workspaceId')]"
                    logs = [
                      { category = "AppServiceHTTPLogs", enabled = true },
                      { category = "AppServiceAuditLogs", enabled = true },
                      { category = "AppServicePlatformLogs", enabled = true }
                    ]
                    metrics = [
                      { category = "AllMetrics", enabled = true }
                    ]
                  }
                }
              ]
            }
            parameters = {
              resourceName = { value = "[field('name')]" }
              workspaceId  = { value = "[parameters('logAnalyticsWorkspaceId')]" }
            }
          }
        }
      }
    }
  })
}

resource "azurerm_policy_definition" "dine_app_service_slot_diagnostics" {
  name         = "fdai-dine-appservice-slot-diag-la"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deploy App Service Slot Diagnostic Settings (HTTP/Audit/Platform Logs & Metrics) to Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = { type = "String" }
  })

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.Web/sites/slots"
        },
        {
          field       = "kind"
          notContains = "functionapp"
        },
        {
          field       = "kind"
          notContains = "workflowapp"
        }
      ]
    }
    then = {
      effect = "DeployIfNotExists"
      details = {
        type = "Microsoft.Insights/diagnosticSettings"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa",
          "/providers/microsoft.authorization/roleDefinitions/92aaf0da-9dab-42b6-94a3-d43ce8d16293"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            },
            {
              count = {
                field = "Microsoft.Insights/diagnosticSettings/logs[*]"
                where = {
                  field  = "Microsoft.Insights/diagnosticSettings/logs[*].enabled"
                  equals = true
                }
              }
              greater = 0
            }
          ]
        }
        deployment = {
          properties = {
            mode = "incremental"
            template = {
              "$schema"      = "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#"
              contentVersion = "1.0.0.0"
              parameters = {
                resourceName = { type = "string" }
                workspaceId  = { type = "string" }
              }
              resources = [
                {
                  type       = "Microsoft.Web/sites/slots/providers/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "[concat(parameters('resourceName'), '/Microsoft.Insights/fdai-mandatory-diag')]"
                  properties = {
                    workspaceId = "[parameters('workspaceId')]"
                    logs = [
                      { category = "AppServiceHTTPLogs", enabled = true },
                      { category = "AppServiceAuditLogs", enabled = true },
                      { category = "AppServicePlatformLogs", enabled = true }
                    ]
                    metrics = [
                      { category = "AllMetrics", enabled = true }
                    ]
                  }
                }
              ]
            }
            parameters = {
              resourceName = { value = "[field('name')]" }
              workspaceId  = { value = "[parameters('logAnalyticsWorkspaceId')]" }
            }
          }
        }
      }
    }
  })
}

resource "azurerm_policy_definition" "dine_function_app_diagnostics" {
  name         = "fdai-dine-functionapp-diag-la"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deploy Function App Diagnostic Settings (FunctionAppLogs/AuthLogs & Metrics) to Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = { type = "String" }
  })

  policy_rule = jsonencode({
    if = {
      allOf = [
        {
          field  = "type"
          equals = "Microsoft.Web/sites"
        },
        {
          field    = "kind"
          contains = "functionapp"
        }
      ]
    }
    then = {
      effect = "DeployIfNotExists"
      details = {
        type = "Microsoft.Insights/diagnosticSettings"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa",
          "/providers/microsoft.authorization/roleDefinitions/92aaf0da-9dab-42b6-94a3-d43ce8d16293"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            },
            {
              count = {
                field = "Microsoft.Insights/diagnosticSettings/logs[*]"
                where = {
                  field  = "Microsoft.Insights/diagnosticSettings/logs[*].enabled"
                  equals = true
                }
              }
              greater = 0
            }
          ]
        }
        deployment = {
          properties = {
            mode = "incremental"
            template = {
              "$schema"      = "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#"
              contentVersion = "1.0.0.0"
              parameters = {
                resourceName = { type = "string" }
                workspaceId  = { type = "string" }
              }
              resources = [
                {
                  type       = "Microsoft.Web/sites/providers/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "[concat(parameters('resourceName'), '/Microsoft.Insights/fdai-mandatory-diag')]"
                  properties = {
                    workspaceId = "[parameters('workspaceId')]"
                    logs = [
                      { category = "FunctionAppLogs", enabled = true },
                      { category = "AppServiceAuthenticationLogs", enabled = true }
                    ]
                    metrics = [
                      { category = "AllMetrics", enabled = true }
                    ]
                  }
                }
              ]
            }
            parameters = {
              resourceName = { value = "[field('name')]" }
              workspaceId  = { value = "[parameters('logAnalyticsWorkspaceId')]" }
            }
          }
        }
      }
    }
  })
}

resource "azurerm_policy_definition" "dine_key_vault_diagnostics" {
  name         = "fdai-dine-keyvault-diag-la"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deploy Key Vault Diagnostic Settings (AuditEvent & AllMetrics) to Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = { type = "String" }
  })

  policy_rule = jsonencode({
    if = {
      field  = "type"
      equals = "Microsoft.KeyVault/vaults"
    }
    then = {
      effect = "DeployIfNotExists"
      details = {
        type = "Microsoft.Insights/diagnosticSettings"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa",
          "/providers/microsoft.authorization/roleDefinitions/92aaf0da-9dab-42b6-94a3-d43ce8d16293"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            },
            {
              count = {
                field = "Microsoft.Insights/diagnosticSettings/logs[*]"
                where = {
                  field  = "Microsoft.Insights/diagnosticSettings/logs[*].enabled"
                  equals = true
                }
              }
              greater = 0
            }
          ]
        }
        deployment = {
          properties = {
            mode = "incremental"
            template = {
              "$schema"      = "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#"
              contentVersion = "1.0.0.0"
              parameters = {
                resourceName = { type = "string" }
                workspaceId  = { type = "string" }
              }
              resources = [
                {
                  type       = "Microsoft.KeyVault/vaults/providers/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "[concat(parameters('resourceName'), '/Microsoft.Insights/fdai-mandatory-diag')]"
                  properties = {
                    workspaceId = "[parameters('workspaceId')]"
                    logs = [
                      { category = "AuditEvent", enabled = true }
                    ]
                    metrics = [
                      { category = "AllMetrics", enabled = true }
                    ]
                  }
                }
              ]
            }
            parameters = {
              resourceName = { value = "[field('name')]" }
              workspaceId  = { value = "[parameters('logAnalyticsWorkspaceId')]" }
            }
          }
        }
      }
    }
  })
}

resource "azurerm_policy_definition" "dine_aoai_diagnostics" {
  name         = "fdai-dine-aoai-diag-la"
  policy_type  = "Custom"
  mode         = "Indexed"
  display_name = "FDAI: Deploy Cognitive Services / AOAI Diagnostic Settings (Audit/RequestResponse/AllMetrics) to Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = { type = "String" }
  })

  policy_rule = jsonencode({
    if = {
      field  = "type"
      equals = "Microsoft.CognitiveServices/accounts"
    }
    then = {
      effect = "DeployIfNotExists"
      details = {
        type = "Microsoft.Insights/diagnosticSettings"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa",
          "/providers/microsoft.authorization/roleDefinitions/92aaf0da-9dab-42b6-94a3-d43ce8d16293"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "Microsoft.Insights/diagnosticSettings/workspaceId"
              equals = "[parameters('logAnalyticsWorkspaceId')]"
            },
            {
              count = {
                field = "Microsoft.Insights/diagnosticSettings/logs[*]"
                where = {
                  field  = "Microsoft.Insights/diagnosticSettings/logs[*].enabled"
                  equals = true
                }
              }
              greater = 0
            }
          ]
        }
        deployment = {
          properties = {
            mode = "incremental"
            template = {
              "$schema"      = "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#"
              contentVersion = "1.0.0.0"
              parameters = {
                resourceName = { type = "string" }
                workspaceId  = { type = "string" }
              }
              resources = [
                {
                  type       = "Microsoft.CognitiveServices/accounts/providers/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "[concat(parameters('resourceName'), '/Microsoft.Insights/fdai-mandatory-diag')]"
                  properties = {
                    workspaceId = "[parameters('workspaceId')]"
                    logs = [
                      { category = "Audit", enabled = true },
                      { category = "RequestResponse", enabled = true }
                    ]
                    metrics = [
                      { category = "AllMetrics", enabled = true }
                    ]
                  }
                }
              ]
            }
            parameters = {
              resourceName = { value = "[field('name')]" }
              workspaceId  = { value = "[parameters('logAnalyticsWorkspaceId')]" }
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
    enforcementEffect = {
      type          = "String"
      allowedValues = ["Audit", "Deny"]
      defaultValue  = "Audit"
    }
    allowedLocations = {
      type = "Array"
    }
  })

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.audit_webapp_basic_auth_enabled.id
    reference_id         = "GuardWebAppBasicAuth"
    parameter_values = jsonencode({
      effect = { value = "[parameters('enforcementEffect')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.audit_webapp_vnet_route_all.id
    reference_id         = "GuardWebAppVnetRouteAll"
    parameter_values = jsonencode({
      effect = { value = "[parameters('enforcementEffect')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.guard_unapproved_ai_region.id
    reference_id         = "GuardUnapprovedAiRegion"
    parameter_values = jsonencode({
      effect           = { value = "[parameters('enforcementEffect')]" }
      allowedLocations = { value = "[parameters('allowedLocations')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.guard_sql_open_firewall.id
    reference_id         = "GuardSqlOpenFirewall"
    parameter_values = jsonencode({
      effect = { value = "[parameters('enforcementEffect')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_subscription_activity_log_to_la.id
    reference_id         = "DineActivityLogExport"
    parameter_values = jsonencode({
      logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_app_service_diagnostics.id
    reference_id         = "DineAppServiceDiagnostics"
    parameter_values = jsonencode({
      logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_app_service_slot_diagnostics.id
    reference_id         = "DineAppServiceSlotDiagnostics"
    parameter_values = jsonencode({
      logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_function_app_diagnostics.id
    reference_id         = "DineFunctionAppDiagnostics"
    parameter_values = jsonencode({
      logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_key_vault_diagnostics.id
    reference_id         = "DineKeyVaultDiagnostics"
    parameter_values = jsonencode({
      logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" }
    })
  }

  policy_definition_reference {
    policy_definition_id = azurerm_policy_definition.dine_aoai_diagnostics.id
    reference_id         = "DineAoaiDiagnostics"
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
    enforcementEffect = {
      value = var.mandatory_policy_enforcement_mode
    }
    allowedLocations = {
      value = var.allowed_locations
    }
  })
}

# BUG-09 fix: Grant required remediation RBAC roles to the DINE Policy Assignment SystemAssigned MI
# so Subscription Activity Log & App Service/Key Vault/AOAI Diagnostic Settings DINE policies do not
# fail with AuthorizationFailed.
resource "azurerm_role_assignment" "mandatory_policy_monitoring_contributor" {
  count                = var.enable_mandatory_monitoring_initiative && var.activity_log_workspace_id != "" && var.assign_dine_remediation_roles ? 1 : 0
  scope                = var.subscription_id
  role_definition_name = "Monitoring Contributor"
  principal_id         = azurerm_subscription_policy_assignment.mandatory_monitoring_baseline[0].identity[0].principal_id
  principal_type       = "ServicePrincipal"
}

resource "azurerm_role_assignment" "mandatory_policy_log_analytics_contributor" {
  count                = var.enable_mandatory_monitoring_initiative && var.activity_log_workspace_id != "" && var.assign_dine_remediation_roles ? 1 : 0
  scope                = var.subscription_id
  role_definition_name = "Log Analytics Contributor"
  principal_id         = azurerm_subscription_policy_assignment.mandatory_monitoring_baseline[0].identity[0].principal_id
  principal_type       = "ServicePrincipal"
}
