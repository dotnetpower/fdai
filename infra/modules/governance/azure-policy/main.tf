# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Subscription-wide preventive Azure Policy guardrails (`Deny` / `Audit` / `DeployIfNotExists`).
# Blocks IaC-bypass creation of public IPs, public Storage/KeyVault/Postgres/ACR access,
# local auth/shared keys, and missing Key Vault Purge Protection.
# Mandatory Monitoring Initiative (Wave 3/4): Resource Diagnostic Settings DINE policies
# (Subscription Activity Log -> Log Analytics / optional Event Hub, App Service, App Service Slots, Key Vault, AOAI),
# the mandatory Activity Log Alert DINE (single-sourced from mandatory-activity-log-alerts), NSG internet-inbound
# Audit/Deny, and Audit/Deny preventive toggles. Optional Management Group rollout (var.management_group_id).
#
# The hard-Deny guardrails below (public IP / Storage shared key, publicNetworkAccess, Key Vault purge protection)
# are assigned with enforce = var.enforce_hard_deny_guardrails. The default (true) preserves the existing preventive
# Deny behavior; operators may explicitly opt out to DoNotEnforce (compliance-only) when they prefer to observe AL-10
# exposure changes instead of blocking them. The default never weakens an existing security control.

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

variable "enforce_hard_deny_guardrails" {
  description = "Enforce the hard-Deny guardrail assignments (public IPs + Storage shared key, publicNetworkAccess Enabled, Key Vault without purge protection). Default true keeps the existing preventive Deny; set false to explicitly opt out to DoNotEnforce (compliance reporting only)."
  type        = bool
  default     = true
}

variable "management_group_id" {
  description = "Optional Management Group ARM ID (/providers/Microsoft.Management/managementGroups/<name>) for initiative rollout across every descendant subscription. Null (default) keeps the subscription-scoped assignment. When set, the initiative and its member definitions are created at the Management Group."
  type        = string
  default     = null

  validation {
    condition     = var.management_group_id == null || startswith(coalesce(var.management_group_id, "-"), "/providers/Microsoft.Management/managementGroups/")
    error_message = "management_group_id must be null or a /providers/Microsoft.Management/managementGroups/<name> ARM ID."
  }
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
  enforce              = var.enforce_hard_deny_guardrails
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
  enforce              = var.enforce_hard_deny_guardrails
}

resource "azurerm_subscription_policy_assignment" "deny_kv_purge_protection" {
  name                 = "fdai-deny-kv-purge"
  subscription_id      = var.subscription_id
  policy_definition_id = azurerm_policy_definition.deny_kv_without_purge_protection.id
  location             = var.location
  enforce              = var.enforce_hard_deny_guardrails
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

variable "activity_log_event_hub_authorization_rule_id" {
  description = "Optional Event Hub namespace authorization rule ARM ID added as a second Activity Log export destination by the DINE policy (SIEM/central streaming). Empty = Log Analytics only. The remediation identity additionally needs listkeys on this rule."
  type        = string
  default     = ""
}

variable "activity_log_event_hub_name" {
  description = "Optional Event Hub name for the Activity Log DINE export; applied only when non-empty (empty lets Azure create insights-activity-logs)."
  type        = string
  default     = ""
}

variable "nsg_open_inbound_policy_effect" {
  description = "Effect for the NSG internet-inbound Allow guardrail (securityRules child resources and inline NSG securityRules[*] with source * / Any / Internet / 0.0.0.0/0): Audit (default), Deny, or Disabled."
  type        = string
  default     = "Audit"

  validation {
    condition     = contains(["Audit", "Deny", "Disabled"], var.nsg_open_inbound_policy_effect)
    error_message = "nsg_open_inbound_policy_effect must be Audit, Deny, or Disabled."
  }
}

variable "enable_activity_log_alerts_dine" {
  description = "Include the DeployIfNotExists policy that deploys the single-sourced mandatory Activity Log Alert set into every subscription in scope. Requires mandatory_activity_log_baseline, mandatory_alert_action_group_ids, and mandatory_alert_resource_group_name."
  type        = bool
  default     = false
}

variable "mandatory_activity_log_baseline" {
  description = "Single-source Activity Log Alert rule set from module mandatory-activity-log-alerts output `dine_baseline` ({ rules = map(control_id, operations, priority, direct_sms, description, route), digest, name_prefix }). Required when enable_activity_log_alerts_dine = true."
  type = object({
    rules = map(object({
      control_id  = string
      operations  = list(string)
      priority    = string
      direct_sms  = bool
      description = string
      route       = string
    }))
    digest      = string
    name_prefix = string
  })
  default = null

  validation {
    condition     = !var.enable_activity_log_alerts_dine || var.mandatory_activity_log_baseline != null
    error_message = "mandatory_activity_log_baseline (module mandatory-activity-log-alerts output dine_baseline) is required when enable_activity_log_alerts_dine = true."
  }

  validation {
    condition     = try(alltrue([for r in values(var.mandatory_activity_log_baseline.rules) : length(r.operations) > 0]), true)
    error_message = "Every mandatory_activity_log_baseline rule must list at least one operation."
  }
}

variable "mandatory_alert_action_group_ids" {
  description = "Action Group ARM IDs injected into the Activity Log Alert DINE template by routing class (critical = Teams+SMS+FDAI webhook, medium = Teams+FDAI webhook, webhook = FDAI filter intake only). Required when enable_activity_log_alerts_dine = true."
  type = object({
    critical = string
    medium   = string
    webhook  = string
  })
  default = null

  validation {
    condition     = !var.enable_activity_log_alerts_dine || var.mandatory_alert_action_group_ids != null
    error_message = "mandatory_alert_action_group_ids is required when enable_activity_log_alerts_dine = true."
  }
}

variable "mandatory_alert_resource_group_name" {
  description = "Existing resource group name (same name in every target subscription) that receives DINE-deployed Activity Log Alerts. Required when enable_activity_log_alerts_dine = true."
  type        = string
  default     = ""

  validation {
    condition     = !var.enable_activity_log_alerts_dine || trimspace(var.mandatory_alert_resource_group_name) != ""
    error_message = "mandatory_alert_resource_group_name is required when enable_activity_log_alerts_dine = true."
  }
}

variable "activity_log_alerts_dine_effect" {
  description = "Effect for the Activity Log Alert DINE policy: DeployIfNotExists (default), AuditIfNotExists, or Disabled."
  type        = string
  default     = "DeployIfNotExists"

  validation {
    condition     = contains(["DeployIfNotExists", "AuditIfNotExists", "Disabled"], var.activity_log_alerts_dine_effect)
    error_message = "activity_log_alerts_dine_effect must be DeployIfNotExists, AuditIfNotExists, or Disabled."
  }
}

locals {
  initiative_assigned = var.enable_mandatory_monitoring_initiative && var.activity_log_workspace_id != ""
  assign_at_mg        = var.management_group_id != null

  dine_alerts_enabled = var.enable_activity_log_alerts_dine

  # Routing class (computed once in mandatory-activity-log-alerts) -> ARM template parameter.
  dine_route_parameter = {
    critical = "criticalActionGroupId"
    medium   = "mediumActionGroupId"
    webhook  = "webhookActionGroupId"
  }

  dine_alert_rules  = local.dine_alerts_enabled ? var.mandatory_activity_log_baseline.rules : {}
  dine_rules_digest = local.dine_alerts_enabled ? var.mandatory_activity_log_baseline.digest : ""

  dine_alert_resources = [
    for k in sort(keys(local.dine_alert_rules)) : {
      type       = "Microsoft.Insights/activityLogAlerts"
      apiVersion = "2020-10-01"
      name       = "[concat(parameters('alertNamePrefix'), '-${k}')]"
      location   = "global"
      tags = {
        fdai_mandatory_monitoring = "true"
        fdai_control_id           = local.dine_alert_rules[k].control_id
        fdai_control_key          = k
        fdai_priority             = local.dine_alert_rules[k].priority
        fdai_rules_digest         = local.dine_rules_digest
      }
      properties = {
        enabled     = true
        description = local.dine_alert_rules[k].description
        scopes      = ["[subscription().id]"]
        condition = {
          allOf = [
            { field = "category", equals = "Administrative" },
            { field = "status", equals = "Succeeded" },
            # Same shape as mandatory-activity-log-alerts: leaf for one operation, anyOf for several.
            {
              for attr, value in {
                field  = "operationName"
                equals = local.dine_alert_rules[k].operations[0]
                anyOf  = [for op in local.dine_alert_rules[k].operations : { field = "operationName", equals = op }]
              } : attr => value if(length(local.dine_alert_rules[k].operations) > 1) == (attr == "anyOf")
            },
          ]
        }
        actions = {
          actionGroups = [
            {
              actionGroupId = "[parameters('${local.dine_route_parameter[local.dine_alert_rules[k].route]}')]"
              webhookProperties = {
                fdai_control_id  = local.dine_alert_rules[k].control_id
                fdai_control_key = k
                fdai_priority    = local.dine_alert_rules[k].priority
                fdai_direct_sms  = tostring(local.dine_alert_rules[k].direct_sms)
                fdai_route       = local.dine_alert_rules[k].route
              }
            }
          ]
        }
      }
    }
  ]
}

resource "azurerm_policy_definition" "audit_webapp_basic_auth_enabled" {
  name                = "fdai-audit-webapp-basic-auth"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Audit/Deny App Service & Slot SCM/FTP Basic Publishing Credentials Enabled"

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
  name                = "fdai-audit-webapp-vnet-route-all"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Audit/Deny App Service & Slot without vnetRouteAllEnabled (Egress Bypass)"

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
  name                = "fdai-guard-unapproved-ai-region"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Audit/Deny Cognitive Services & Azure OpenAI Outside Approved Regions"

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
  name                = "fdai-guard-sql-open-firewall"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Audit/Deny Azure SQL, PostgreSQL & MySQL Internet-Wide Firewall Rule (0.0.0.0..255.255.255.255)"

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
  name                = "fdai-dine-activity-log-la"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "All"
  display_name        = "FDAI: Deploy Subscription Activity Log Export to Central Log Analytics"

  parameters = jsonencode({
    logAnalyticsWorkspaceId = {
      type = "String"
      metadata = {
        displayName = "Central Security Log Analytics Workspace ID"
      }
    }
    eventHubAuthorizationRuleId = {
      type         = "String"
      defaultValue = ""
      metadata = {
        displayName = "Optional Event Hub authorization rule ID (empty = Log Analytics only)"
      }
    }
    eventHubName = {
      type         = "String"
      defaultValue = ""
      metadata = {
        displayName = "Optional Event Hub name (applied only when non-empty)"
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
                workspaceId                 = { type = "string" }
                eventHubAuthorizationRuleId = { type = "string", defaultValue = "" }
                eventHubName                = { type = "string", defaultValue = "" }
              }
              resources = [
                {
                  type       = "Microsoft.Insights/diagnosticSettings"
                  apiVersion = "2021-05-01-preview"
                  name       = "fdai-mandatory-activity-log"
                  properties = {
                    workspaceId                 = "[parameters('workspaceId')]"
                    eventHubAuthorizationRuleId = "[if(empty(parameters('eventHubAuthorizationRuleId')), null(), parameters('eventHubAuthorizationRuleId'))]"
                    eventHubName                = "[if(empty(parameters('eventHubName')), null(), parameters('eventHubName'))]"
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
              workspaceId                 = { value = "[parameters('logAnalyticsWorkspaceId')]" }
              eventHubAuthorizationRuleId = { value = "[parameters('eventHubAuthorizationRuleId')]" }
              eventHubName                = { value = "[parameters('eventHubName')]" }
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
  name                = "fdai-dine-appservice-diag-la"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Deploy App Service Diagnostic Settings (HTTP/Audit/Platform Logs & Metrics) to Log Analytics"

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
  name                = "fdai-dine-appservice-slot-diag-la"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Deploy App Service Slot Diagnostic Settings (HTTP/Audit/Platform Logs & Metrics) to Log Analytics"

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
  name                = "fdai-dine-functionapp-diag-la"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Deploy Function App Diagnostic Settings (FunctionAppLogs/AuthLogs & Metrics) to Log Analytics"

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
  name                = "fdai-dine-keyvault-diag-la"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Deploy Key Vault Diagnostic Settings (AuditEvent & AllMetrics) to Log Analytics"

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
  name                = "fdai-dine-aoai-diag-la"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "Indexed"
  display_name        = "FDAI: Deploy Cognitive Services / AOAI Diagnostic Settings (Audit/RequestResponse/AllMetrics) to Log Analytics"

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

# AL-10 / PQ-02 4: NSG inbound Allow from * / Any / Internet / 0.0.0.0/0 (child securityRules and inline securityRules[*]).
resource "azurerm_policy_definition" "guard_nsg_internet_inbound" {
  name                = "fdai-guard-nsg-internet-inbound"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "All"
  display_name        = "FDAI: Audit/Deny NSG Inbound Allow Rules from Any/Internet/0.0.0.0/0"

  parameters = jsonencode({
    effect = {
      type          = "String"
      allowedValues = ["Audit", "Deny", "Disabled"]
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
              equals = "Microsoft.Network/networkSecurityGroups/securityRules"
            },
            {
              field  = "Microsoft.Network/networkSecurityGroups/securityRules/access"
              equals = "Allow"
            },
            {
              field  = "Microsoft.Network/networkSecurityGroups/securityRules/direction"
              equals = "Inbound"
            },
            {
              anyOf = [
                {
                  field = "Microsoft.Network/networkSecurityGroups/securityRules/sourceAddressPrefix"
                  in    = local.nsg_internet_sources
                },
                {
                  count = {
                    field = "Microsoft.Network/networkSecurityGroups/securityRules/sourceAddressPrefixes[*]"
                    where = {
                      field = "Microsoft.Network/networkSecurityGroups/securityRules/sourceAddressPrefixes[*]"
                      in    = local.nsg_internet_sources
                    }
                  }
                  greater = 0
                }
              ]
            }
          ]
        },
        {
          allOf = [
            {
              field  = "type"
              equals = "Microsoft.Network/networkSecurityGroups"
            },
            {
              count = {
                field = "Microsoft.Network/networkSecurityGroups/securityRules[*]"
                where = {
                  allOf = [
                    {
                      field  = "Microsoft.Network/networkSecurityGroups/securityRules[*].access"
                      equals = "Allow"
                    },
                    {
                      field  = "Microsoft.Network/networkSecurityGroups/securityRules[*].direction"
                      equals = "Inbound"
                    },
                    {
                      anyOf = [
                        {
                          field = "Microsoft.Network/networkSecurityGroups/securityRules[*].sourceAddressPrefix"
                          in    = local.nsg_internet_sources
                        },
                        {
                          count = {
                            field = "Microsoft.Network/networkSecurityGroups/securityRules[*].sourceAddressPrefixes[*]"
                            where = {
                              field = "Microsoft.Network/networkSecurityGroups/securityRules[*].sourceAddressPrefixes[*]"
                              in    = local.nsg_internet_sources
                            }
                          }
                          greater = 0
                        }
                      ]
                    }
                  ]
                }
              }
              greater = 0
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

# Table 1: subscription-wide DeployIfNotExists of the mandatory Activity Log Alert set.
# Operation groups, al-NN-<class> keys/naming and priority routing come verbatim from module
# mandatory-activity-log-alerts (var.mandatory_activity_log_baseline) - never edit them here.
# Terraform-managed alerts carry the same fdai_rules_digest tag, so the home subscription is compliant
# (no duplicates) and a rule/routing change re-triggers remediation everywhere else. Remediation only
# adds or updates rules: after a rule key changes, delete rules that carry an older digest by hand.
resource "azurerm_policy_definition" "dine_mandatory_activity_log_alerts" {
  count               = local.dine_alerts_enabled ? 1 : 0
  name                = "fdai-dine-mandatory-activity-log-alerts"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  mode                = "All"
  display_name        = "FDAI: Deploy Mandatory Activity Log Alerts to Every Subscription"
  description         = "Deploys the FDAI mandatory Activity Log Alert set (${length(local.dine_alert_rules)} rules, digest ${local.dine_rules_digest}) into an existing resource group of each subscription. Remediation identity requires Monitoring Contributor."

  parameters = jsonencode({
    effect = {
      type          = "String"
      allowedValues = ["DeployIfNotExists", "AuditIfNotExists", "Disabled"]
      defaultValue  = "DeployIfNotExists"
    }
    criticalActionGroupId = {
      type     = "String"
      metadata = { displayName = "Critical Action Group ID (Teams + SMS + FDAI webhook)" }
    }
    mediumActionGroupId = {
      type     = "String"
      metadata = { displayName = "Medium Action Group ID (Teams + FDAI webhook)" }
    }
    webhookActionGroupId = {
      type     = "String"
      metadata = { displayName = "FDAI filter Action Group ID (Event Hub and/or webhook intake)" }
    }
    alertResourceGroupName = {
      type     = "String"
      metadata = { displayName = "Existing resource group receiving the Activity Log Alerts" }
    }
    alertNamePrefix = {
      type         = "String"
      defaultValue = local.dine_alerts_enabled ? var.mandatory_activity_log_baseline.name_prefix : "fdai-mon"
    }
  })

  policy_rule = jsonencode({
    if = {
      field  = "type"
      equals = "Microsoft.Resources/subscriptions"
    }
    then = {
      effect = "[parameters('effect')]"
      details = {
        type            = "Microsoft.Insights/activityLogAlerts"
        existenceScope  = "subscription"
        deploymentScope = "subscription"
        roleDefinitionIds = [
          "/providers/microsoft.authorization/roleDefinitions/749f88d5-cbae-40b8-bcfc-e573ddc772fa"
        ]
        existenceCondition = {
          allOf = [
            {
              field  = "tags['fdai_mandatory_monitoring']"
              equals = "true"
            },
            {
              field  = "tags['fdai_rules_digest']"
              equals = local.dine_rules_digest
            },
            {
              field  = "Microsoft.Insights/activityLogAlerts/enabled"
              equals = "true"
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
                criticalActionGroupId  = { type = "string" }
                mediumActionGroupId    = { type = "string" }
                webhookActionGroupId   = { type = "string" }
                alertResourceGroupName = { type = "string" }
                alertNamePrefix        = { type = "string" }
              }
              resources = [
                {
                  type          = "Microsoft.Resources/deployments"
                  apiVersion    = "2022-09-01"
                  name          = "fdai-mandatory-activity-log-alerts"
                  resourceGroup = "[parameters('alertResourceGroupName')]"
                  properties = {
                    mode = "Incremental"
                    template = {
                      "$schema"      = "https://schema.management.azure.com/schemas/2019-04-01/deploymentTemplate.json#"
                      contentVersion = "1.0.0.0"
                      resources      = local.dine_alert_resources
                    }
                  }
                }
              ]
            }
            parameters = {
              criticalActionGroupId  = { value = "[parameters('criticalActionGroupId')]" }
              mediumActionGroupId    = { value = "[parameters('mediumActionGroupId')]" }
              webhookActionGroupId   = { value = "[parameters('webhookActionGroupId')]" }
              alertResourceGroupName = { value = "[parameters('alertResourceGroupName')]" }
              alertNamePrefix        = { value = "[parameters('alertNamePrefix')]" }
            }
          }
        }
      }
    }
  })
}

locals {
  nsg_internet_sources = ["*", "Any", "Internet", "0.0.0.0/0", "::/0"]

  initiative_parameters = merge(
    {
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
      nsgInternetInboundEffect = {
        type          = "String"
        allowedValues = ["Audit", "Deny", "Disabled"]
        defaultValue  = "Audit"
      }
      eventHubAuthorizationRuleId = {
        type         = "String"
        defaultValue = ""
      }
      eventHubName = {
        type         = "String"
        defaultValue = ""
      }
    },
    [for _ in(local.dine_alerts_enabled ? [1] : []) : {
      activityLogAlertsEffect = {
        type          = "String"
        allowedValues = ["DeployIfNotExists", "AuditIfNotExists", "Disabled"]
        defaultValue  = "DeployIfNotExists"
      }
      criticalActionGroupId  = { type = "String" }
      mediumActionGroupId    = { type = "String" }
      webhookActionGroupId   = { type = "String" }
      alertResourceGroupName = { type = "String" }
    }]...

  )

  initiative_assignment_parameters = jsonencode(merge(
    {
      logAnalyticsWorkspaceId     = { value = var.activity_log_workspace_id }
      enforcementEffect           = { value = var.mandatory_policy_enforcement_mode }
      allowedLocations            = { value = var.allowed_locations }
      nsgInternetInboundEffect    = { value = var.nsg_open_inbound_policy_effect }
      eventHubAuthorizationRuleId = { value = var.activity_log_event_hub_authorization_rule_id }
      eventHubName                = { value = var.activity_log_event_hub_name }
    },
    [for _ in(local.dine_alerts_enabled ? [1] : []) : {
      activityLogAlertsEffect = { value = var.activity_log_alerts_dine_effect }
      criticalActionGroupId   = { value = var.mandatory_alert_action_group_ids.critical }
      mediumActionGroupId     = { value = var.mandatory_alert_action_group_ids.medium }
      webhookActionGroupId    = { value = var.mandatory_alert_action_group_ids.webhook }
      alertResourceGroupName  = { value = var.mandatory_alert_resource_group_name }
    }]...

  ))
}

locals {
  # Initiative member references (shared by the subscription- and Management-Group-scoped set definitions).
  initiative_references = concat(
    [
      {
        id     = azurerm_policy_definition.audit_webapp_basic_auth_enabled.id
        ref    = "GuardWebAppBasicAuth"
        params = { effect = { value = "[parameters('enforcementEffect')]" } }
      },
      {
        id     = azurerm_policy_definition.audit_webapp_vnet_route_all.id
        ref    = "GuardWebAppVnetRouteAll"
        params = { effect = { value = "[parameters('enforcementEffect')]" } }
      },
      {
        id  = azurerm_policy_definition.guard_unapproved_ai_region.id
        ref = "GuardUnapprovedAiRegion"
        params = {
          effect           = { value = "[parameters('enforcementEffect')]" }
          allowedLocations = { value = "[parameters('allowedLocations')]" }
        }
      },
      {
        id     = azurerm_policy_definition.guard_sql_open_firewall.id
        ref    = "GuardSqlOpenFirewall"
        params = { effect = { value = "[parameters('enforcementEffect')]" } }
      },
      {
        id  = azurerm_policy_definition.dine_subscription_activity_log_to_la.id
        ref = "DineActivityLogExport"
        params = {
          logAnalyticsWorkspaceId     = { value = "[parameters('logAnalyticsWorkspaceId')]" }
          eventHubAuthorizationRuleId = { value = "[parameters('eventHubAuthorizationRuleId')]" }
          eventHubName                = { value = "[parameters('eventHubName')]" }
        }
      },
      {
        id     = azurerm_policy_definition.dine_app_service_diagnostics.id
        ref    = "DineAppServiceDiagnostics"
        params = { logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" } }
      },
      {
        id     = azurerm_policy_definition.dine_app_service_slot_diagnostics.id
        ref    = "DineAppServiceSlotDiagnostics"
        params = { logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" } }
      },
      {
        id     = azurerm_policy_definition.dine_function_app_diagnostics.id
        ref    = "DineFunctionAppDiagnostics"
        params = { logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" } }
      },
      {
        id     = azurerm_policy_definition.dine_key_vault_diagnostics.id
        ref    = "DineKeyVaultDiagnostics"
        params = { logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" } }
      },
      {
        id     = azurerm_policy_definition.dine_aoai_diagnostics.id
        ref    = "DineAoaiDiagnostics"
        params = { logAnalyticsWorkspaceId = { value = "[parameters('logAnalyticsWorkspaceId')]" } }
      },
      {
        id     = azurerm_policy_definition.guard_nsg_internet_inbound.id
        ref    = "GuardNsgInternetInbound"
        params = { effect = { value = "[parameters('nsgInternetInboundEffect')]" } }
      },
    ],
    [for d in azurerm_policy_definition.dine_mandatory_activity_log_alerts : {
      id  = d.id
      ref = "DineMandatoryActivityLogAlerts"
      params = {
        effect                 = { value = "[parameters('activityLogAlertsEffect')]" }
        criticalActionGroupId  = { value = "[parameters('criticalActionGroupId')]" }
        mediumActionGroupId    = { value = "[parameters('mediumActionGroupId')]" }
        webhookActionGroupId   = { value = "[parameters('webhookActionGroupId')]" }
        alertResourceGroupName = { value = "[parameters('alertResourceGroupName')]" }
      }
    }],
  )

  initiative_reference_ids = [for r in local.initiative_references : r.ref]
}

resource "azurerm_policy_set_definition" "mandatory_monitoring_baseline" {
  count        = local.assign_at_mg ? 0 : 1
  name         = "fdai-mandatory-monitoring-baseline"
  policy_type  = "Custom"
  display_name = "FDAI: Mandatory 35-Control Monitoring Governance Baseline"
  parameters   = jsonencode(local.initiative_parameters)

  dynamic "policy_definition_reference" {
    for_each = local.initiative_references
    content {
      policy_definition_id = policy_definition_reference.value.id
      reference_id         = policy_definition_reference.value.ref
      parameter_values     = jsonencode(policy_definition_reference.value.params)
    }
  }
}

# Preserve the pre-existing (count-less) subscription initiative address on upgrade.
moved {
  from = azurerm_policy_set_definition.mandatory_monitoring_baseline
  to   = azurerm_policy_set_definition.mandatory_monitoring_baseline[0]
}

resource "azurerm_management_group_policy_set_definition" "mandatory_monitoring_baseline" {
  count               = local.assign_at_mg ? 1 : 0
  name                = "fdai-mandatory-monitoring-baseline"
  policy_type         = "Custom"
  management_group_id = var.management_group_id
  display_name        = "FDAI: Mandatory 35-Control Monitoring Governance Baseline"
  parameters          = jsonencode(local.initiative_parameters)

  dynamic "policy_definition_reference" {
    for_each = local.initiative_references
    content {
      policy_definition_id = policy_definition_reference.value.id
      reference_id         = policy_definition_reference.value.ref
      parameter_values     = jsonencode(policy_definition_reference.value.params)
    }
  }
}

locals {
  initiative_id = local.assign_at_mg ? (
    one(azurerm_management_group_policy_set_definition.mandatory_monitoring_baseline[*].id)
  ) : one(azurerm_policy_set_definition.mandatory_monitoring_baseline[*].id)
}

resource "azurerm_subscription_policy_assignment" "mandatory_monitoring_baseline" {
  count                = local.initiative_assigned && !local.assign_at_mg ? 1 : 0
  name                 = "fdai-mon-baseline"
  subscription_id      = var.subscription_id
  policy_definition_id = local.initiative_id
  location             = var.location
  enforce              = true

  identity {
    type = "SystemAssigned"
  }

  parameters = local.initiative_assignment_parameters
}

# Optional Management Group rollout: one assignment covers every existing and future descendant subscription.
resource "azurerm_management_group_policy_assignment" "mandatory_monitoring_baseline" {
  count                = local.initiative_assigned && local.assign_at_mg ? 1 : 0
  name                 = "fdai-mon-baseline"
  management_group_id  = var.management_group_id
  policy_definition_id = local.initiative_id
  location             = var.location
  enforce              = true

  identity {
    type = "SystemAssigned"
  }

  parameters = local.initiative_assignment_parameters
}

locals {
  remediation_scope = local.assign_at_mg ? var.management_group_id : var.subscription_id
  remediation_principal_id = local.assign_at_mg ? (
    try(azurerm_management_group_policy_assignment.mandatory_monitoring_baseline[0].identity[0].principal_id, null)
    ) : (
    try(azurerm_subscription_policy_assignment.mandatory_monitoring_baseline[0].identity[0].principal_id, null)
  )
}

# BUG-09 fix: Grant required remediation RBAC roles to the DINE Policy Assignment SystemAssigned MI
# so Subscription Activity Log, Activity Log Alert, and App Service/Key Vault/AOAI Diagnostic Settings
# DINE policies do not fail with AuthorizationFailed (scope follows the subscription or Management Group assignment).
resource "azurerm_role_assignment" "mandatory_policy_monitoring_contributor" {
  count                = local.initiative_assigned && var.assign_dine_remediation_roles ? 1 : 0
  scope                = local.remediation_scope
  role_definition_name = "Monitoring Contributor"
  principal_id         = local.remediation_principal_id
  principal_type       = "ServicePrincipal"
}

resource "azurerm_role_assignment" "mandatory_policy_log_analytics_contributor" {
  count                = local.initiative_assigned && var.assign_dine_remediation_roles ? 1 : 0
  scope                = local.remediation_scope
  role_definition_name = "Log Analytics Contributor"
  principal_id         = local.remediation_principal_id
  principal_type       = "ServicePrincipal"
}

output "mandatory_monitoring_initiative_id" {
  description = "Mandatory Monitoring Policy Initiative (set definition) ID."
  value       = local.initiative_id
}

output "mandatory_monitoring_assignment_id" {
  description = "Subscription or Management Group assignment ID of the Mandatory Monitoring initiative (empty when not assigned)."
  value = try(
    azurerm_management_group_policy_assignment.mandatory_monitoring_baseline[0].id,
    azurerm_subscription_policy_assignment.mandatory_monitoring_baseline[0].id,
    "",
  )
}

output "mandatory_monitoring_initiative_reference_ids" {
  description = "Policy definition reference IDs included in the Mandatory Monitoring initiative."
  value       = local.initiative_reference_ids
}

output "dine_activity_log_alerts_enabled" {
  description = "True when the single-sourced Activity Log Alert DINE policy is part of the initiative."
  value       = local.dine_alerts_enabled
}
