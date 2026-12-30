# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Section 3 #6 (fdai.mon.ex-06): Short-Term High-Cost Usage/Budget Alerting + Governed Containment Runbook.
#
# Safety contract (FDAI Constitution Principle 7):
# - Metric alerts and budget alerts NEVER invoke destructive resource mutations directly.
# - Signals route to FDAI RiskGate (`var.risk_gate_action_group_id`), which enforces Human approval
#   or Standing A3-E authorization + all seven safeguards before invoking this Automation Runbook.
# - The Automation Account uses Managed Identity only (local auth disabled, public network disabled)
#   with an opt-in least-privilege Custom RBAC Role (explicitly forbidding `*/delete`) and defaults to `DryRun = $true`.

locals {
  effective_budget_start_date = trimspace(var.budget_start_date) != "" ? trimspace(var.budget_start_date) : formatdate("YYYY-MM-01'T'00:00:00Z", plantimestamp())
  create_automation_dns_zone  = var.private_endpoint_subnet_id != "" && var.vnet_id != ""

  governed_containment_runbook_script = <<-PS1
    <#
      .SYNOPSIS
      FDAI EX-06 Governed Short-Term High-Cost Containment Runbook (PowerShell 7.2).
      Defaults to DryRun=$true, uses only built-in Az.Accounts Invoke-AzRestMethod (zero external Az module
      dependencies), and requires FDAI RiskGate two-phase audit and idempotency tokens (P4-06).
    #>
    param(
      [Parameter(Mandatory=$true)][string]$ProposalId,
      [Parameter(Mandatory=$true)][ValidateSet("stop_app_service","disable_aoai_public_access","scale_aoai_deployment_to_zero","disable_non_essential_workload")][string]$Action,
      [Parameter(Mandatory=$true)][string[]]$TargetResourceIds,
      [Parameter(Mandatory=$true)][string]$IdempotencyKey,
      [Parameter(Mandatory=$true)][string]$TwoPhaseAuditToken,
      [Parameter(Mandatory=$true)][string]$AuthorizationRef,
      [string]$DeploymentName = "",
      [int]$MinSafeCapacity = 1,
      [int]$MaxBlastRadius = 5,
      [bool]$DryRun = $true
    )

    $ErrorActionPreference = "Stop"
    if ($TargetResourceIds.Count -eq 0 -or $TargetResourceIds.Count -gt $MaxBlastRadius) {
      throw "Blast-radius safeguard rejected target count $($TargetResourceIds.Count) (max=$MaxBlastRadius)."
    }
    if ([string]::IsNullOrWhiteSpace($IdempotencyKey) -or [string]::IsNullOrWhiteSpace($TwoPhaseAuditToken)) {
      throw "Missing required FDAI idempotency or two-phase audit token."
    }
    if ($Action -eq "scale_aoai_deployment_to_zero") {
      if ([string]::IsNullOrWhiteSpace($DeploymentName)) {
        throw "Explicit DeploymentName parameter is required for scale_aoai_deployment_to_zero."
      }
      if ($MinSafeCapacity -lt 1) {
        throw "Azure Cognitive Services ARM requires deployment SKU capacity >= 1 (received $MinSafeCapacity). Use disable_aoai_public_access for full network cut-off."
      }
    }

    Connect-AzAccount -Identity | Out-Null

    function Assert-ArmSuccess {
      param($Response, [string]$Context)
      if ($null -eq $Response -or $Response.StatusCode -lt 200 -or $Response.StatusCode -ge 300) {
        throw "ARM request failed ($Context): status=$($Response.StatusCode) body=$($Response.Content)"
      }
    }

    $results = @()
    foreach ($rid in $TargetResourceIds) {
      $cleanRid = $rid.Trim().TrimEnd("/")
      if (-not $cleanRid.StartsWith("/subscriptions/", [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Invalid ARM resource ID: $cleanRid"
      }
      if ($DryRun) {
        $results += [pscustomobject]@{
          proposalId      = $ProposalId
          action          = $Action
          resourceId      = $cleanRid
          deploymentName  = $DeploymentName
          minSafeCapacity = $MinSafeCapacity
          dryRun          = $true
          status          = "dry_run_validated"
        }
        continue
      }

      switch ($Action) {
        "stop_app_service" {
          $resp = Invoke-AzRestMethod -Path "$cleanRid/stop?api-version=2023-12-01" -Method POST
          Assert-ArmSuccess -Response $resp -Context "stop_app_service:$cleanRid"
        }
        "disable_non_essential_workload" {
          if ($cleanRid -notmatch "(?i)/providers/Microsoft\.Web/sites/") {
            throw "disable_non_essential_workload currently supports Microsoft.Web/sites (and slots) only under least-privilege RBAC (got $cleanRid)."
          }
          $resp = Invoke-AzRestMethod -Path "$cleanRid/stop?api-version=2023-12-01" -Method POST
          Assert-ArmSuccess -Response $resp -Context "disable_non_essential_workload:$cleanRid"
        }
        "disable_aoai_public_access" {
          $payload = '{"properties":{"publicNetworkAccess":"Disabled"}}'
          $resp = Invoke-AzRestMethod -Path "$($cleanRid)?api-version=2024-10-01" -Method PATCH -Payload $payload
          Assert-ArmSuccess -Response $resp -Context "disable_aoai_public_access:$cleanRid"
        }
        "scale_aoai_deployment_to_zero" {
          $depPath = "$cleanRid/deployments/$($DeploymentName)?api-version=2024-10-01"
          $getResp = Invoke-AzRestMethod -Path $depPath -Method GET
          Assert-ArmSuccess -Response $getResp -Context "get_aoai_deployment:$depPath"
          $depObj = $getResp.Content | ConvertFrom-Json -Depth 10
          $preservedProps = @{}
          $readOnlyPropNames = @("provisioningState", "capabilities", "callRateLimit", "rateLimits", "currentCapacity")
          if ($null -ne $depObj.properties) {
            foreach ($prop in $depObj.properties.PSObject.Properties) {
              if ($readOnlyPropNames -notcontains $prop.Name) {
                $preservedProps[$prop.Name] = $prop.Value
              }
            }
          }
          $putBody = @{
            sku = @{
              name     = $depObj.sku.name
              capacity = $MinSafeCapacity
            }
            properties = $preservedProps
          } | ConvertTo-Json -Depth 10 -Compress
          $putResp = Invoke-AzRestMethod -Path $depPath -Method PUT -Payload $putBody
          Assert-ArmSuccess -Response $putResp -Context "scale_aoai_deployment:$depPath"
        }
      }

      $results += [pscustomobject]@{
        proposalId       = $ProposalId
        action           = $Action
        resourceId       = $cleanRid
        deploymentName   = $DeploymentName
        minSafeCapacity  = $MinSafeCapacity
        dryRun           = $false
        authorizationRef = $AuthorizationRef
        idempotencyKey   = $IdempotencyKey
        status           = "contained_pending_independent_verification"
      }
    }

    $results | ConvertTo-Json -Depth 4
  PS1
}

resource "azurerm_automation_account" "cost_guard" {
  name                          = "${var.name_prefix}-aa"
  location                      = var.location
  resource_group_name           = var.resource_group_name
  sku_name                      = "Basic"
  local_authentication_enabled  = false
  public_network_access_enabled = false

  identity {
    type = "SystemAssigned"
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_automation_runbook" "cost_containment" {
  name                    = "${var.name_prefix}-contain-runbook"
  location                = var.location
  resource_group_name     = var.resource_group_name
  automation_account_name = azurerm_automation_account.cost_guard.name
  log_verbose             = false
  log_progress            = true
  description             = "FDAI EX-06 governed high-cost containment runbook (DryRun default, RiskGate + 7 safeguards enforced)."
  runbook_type            = "PowerShell72"
  content                 = local.governed_containment_runbook_script

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

# P2-4: Least-privilege Custom RBAC Role for Automation Account MI (Stop WebApp + AOAI PublicAccess/Deployment only; Delete explicitly forbidden).
resource "azurerm_role_definition" "cost_containment_executor" {
  count       = var.enable_least_privilege_rbac ? 1 : 0
  name        = "FDAI Cost Spike Containment Executor (${var.name_prefix})"
  scope       = var.subscription_id
  description = "Least-privilege role for FDAI EX-06 governed runbook: allows stopping WebApps and disabling AOAI public access or scaling deployments; forbids all deletions."

  permissions {
    actions = [
      "Microsoft.Resources/subscriptions/resourceGroups/read",
      "Microsoft.Web/sites/read",
      "Microsoft.Web/sites/stop/action",
      "Microsoft.Web/sites/slots/read",
      "Microsoft.Web/sites/slots/stop/action",
      "Microsoft.CognitiveServices/accounts/read",
      "Microsoft.CognitiveServices/accounts/write",
      "Microsoft.CognitiveServices/accounts/deployments/read",
      "Microsoft.CognitiveServices/accounts/deployments/write",
    ]
    not_actions = [
      "*/delete",
    ]
  }

  assignable_scopes = [var.subscription_id]
}

resource "azurerm_role_assignment" "cost_containment_executor" {
  count              = var.enable_least_privilege_rbac ? 1 : 0
  scope              = var.subscription_id
  role_definition_id = azurerm_role_definition.cost_containment_executor[0].role_definition_resource_id
  principal_id       = azurerm_automation_account.cost_guard.identity[0].principal_id
  principal_type     = "ServicePrincipal"
}

# P2-4 / P3-05 / P4-06: Dedicated Private Endpoints + Private DNS Zone (`privatelink.azure-automation.net`)
# for closed-network Automation Account execution. Azure Automation allows only 1 subresource groupId per
# Private Endpoint, so Webhook and DSCAndHybridWorker MUST be provisioned as separate Private Endpoints.
resource "azurerm_private_dns_zone" "automation" {
  count               = local.create_automation_dns_zone ? 1 : 0
  name                = "privatelink.azure-automation.net"
  resource_group_name = var.resource_group_name

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })

  lifecycle {
    ignore_changes = [tags]
  }
}

resource "azurerm_private_dns_zone_virtual_network_link" "automation" {
  count                 = local.create_automation_dns_zone ? 1 : 0
  name                  = "${var.name_prefix}-aa-dns-link"
  resource_group_name   = var.resource_group_name
  private_dns_zone_name = azurerm_private_dns_zone.automation[0].name
  virtual_network_id    = var.vnet_id
  registration_enabled  = false

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })

  lifecycle {
    ignore_changes = [tags]
  }
}

resource "azurerm_private_endpoint" "automation_webhook" {
  count               = var.private_endpoint_subnet_id != "" ? 1 : 0
  name                = "${var.name_prefix}-aa-wh-pe"
  location            = var.location
  resource_group_name = var.resource_group_name
  subnet_id           = var.private_endpoint_subnet_id

  private_service_connection {
    name                           = "${var.name_prefix}-aa-wh-psc"
    private_connection_resource_id = azurerm_automation_account.cost_guard.id
    subresource_names              = ["Webhook"]
    is_manual_connection           = false
  }

  dynamic "private_dns_zone_group" {
    for_each = local.create_automation_dns_zone ? [1] : []
    content {
      name                 = "automation-dns-group"
      private_dns_zone_ids = [azurerm_private_dns_zone.automation[0].id]
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_private_endpoint" "automation_hybrid_worker" {
  count               = var.private_endpoint_subnet_id != "" && var.hybrid_worker_group_name != "" ? 1 : 0
  name                = "${var.name_prefix}-aa-hw-pe"
  location            = var.location
  resource_group_name = var.resource_group_name
  subnet_id           = var.private_endpoint_subnet_id

  private_service_connection {
    name                           = "${var.name_prefix}-aa-hw-psc"
    private_connection_resource_id = azurerm_automation_account.cost_guard.id
    subresource_names              = ["DSCAndHybridWorker"]
    is_manual_connection           = false
  }

  dynamic "private_dns_zone_group" {
    for_each = local.create_automation_dns_zone ? [1] : []
    content {
      name                 = "automation-hw-dns-group"
      private_dns_zone_ids = [azurerm_private_dns_zone.automation[0].id]
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

# P2-4: Optional Hybrid Runbook Worker Group for private-VNet execution.
resource "azurerm_automation_hybrid_runbook_worker_group" "private" {
  count                   = var.hybrid_worker_group_name != "" ? 1 : 0
  name                    = var.hybrid_worker_group_name
  resource_group_name     = var.resource_group_name
  automation_account_name = azurerm_automation_account.cost_guard.name
}

resource "azurerm_monitor_metric_alert" "aoai_short_term_cost_spike" {
  for_each = var.monitored_aoai_resource_ids

  name                = "${var.name_prefix}-aoai-surge-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-06: Short-term AOAI ProcessedPromptTokens surge exceeding threshold; routes to FDAI RiskGate for governed containment."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  auto_mitigate       = true

  criteria {
    metric_namespace = "Microsoft.CognitiveServices/accounts"
    metric_name      = "ProcessedPromptTokens"
    aggregation      = "Total"
    operator         = "GreaterThan"
    threshold        = var.aoai_token_spike_threshold_15m
  }

  action {
    action_group_id = var.risk_gate_action_group_id
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_monitor_metric_alert" "aoai_generated_tokens_spike" {
  for_each = var.monitored_aoai_resource_ids

  name                = "${var.name_prefix}-aoai-gen-surge-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-06: Short-term AOAI GeneratedTokens surge exceeding threshold; routes to FDAI RiskGate."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  auto_mitigate       = true

  criteria {
    metric_namespace = "Microsoft.CognitiveServices/accounts"
    metric_name      = "GeneratedTokens"
    aggregation      = "Total"
    operator         = "GreaterThan"
    threshold        = var.aoai_generated_token_spike_threshold_15m
  }

  action {
    action_group_id = var.risk_gate_action_group_id
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_monitor_metric_alert" "app_service_plan_cpu_spike" {
  for_each = var.monitored_app_service_plan_ids

  name                = "${var.name_prefix}-asp-cpu-surge-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-06: Short-term App Service Plan CPU spike (potential cryptomining or runaway autoscale cost); routes to FDAI RiskGate."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  auto_mitigate       = true

  criteria {
    metric_namespace = "Microsoft.Web/serverfarms"
    metric_name      = "CpuPercentage"
    aggregation      = "Average"
    operator         = "GreaterThan"
    threshold        = var.app_plan_cpu_spike_threshold_percent
  }

  action {
    action_group_id = var.risk_gate_action_group_id
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

# 4.5 real-time usage metric spikes (cost data lags by hours): dynamic AOAI request volume,
# optional VM CPU, and App Service autoscale scale-out. All route to FDAI RiskGate only.
resource "azurerm_monitor_metric_alert" "aoai_requests_dynamic_spike" {
  for_each = var.monitored_aoai_resource_ids

  name                = "${var.name_prefix}-aoai-req-surge-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-06: Dynamic-threshold short-term AOAI AzureOpenAIRequests surge; routes to FDAI RiskGate for governed containment."
  severity            = 2
  frequency           = "PT5M"
  window_size         = "PT15M"
  auto_mitigate       = true

  dynamic_criteria {
    metric_namespace         = "Microsoft.CognitiveServices/accounts"
    metric_name              = "AzureOpenAIRequests"
    aggregation              = "Total"
    operator                 = "GreaterThan"
    alert_sensitivity        = var.usage_spike_alert_sensitivity
    evaluation_total_count   = 4
    evaluation_failure_count = 3
  }

  action {
    action_group_id = var.risk_gate_action_group_id
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_monitor_metric_alert" "vm_cpu_dynamic_spike" {
  for_each = var.monitored_vm_ids

  name                = "${var.name_prefix}-vm-cpu-surge-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-06: Dynamic-threshold short-term VM Percentage CPU surge (cryptomining / runaway compute cost); routes to FDAI RiskGate."
  severity            = 2
  frequency           = "PT5M"
  window_size         = "PT15M"
  auto_mitigate       = true

  dynamic_criteria {
    metric_namespace         = "Microsoft.Compute/virtualMachines"
    metric_name              = "Percentage CPU"
    aggregation              = "Average"
    operator                 = "GreaterThan"
    alert_sensitivity        = var.usage_spike_alert_sensitivity
    evaluation_total_count   = 4
    evaluation_failure_count = 3
  }

  action {
    action_group_id = var.risk_gate_action_group_id
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

# App Service scale-out: Microsoft.Web/serverfarms exposes no instance-count platform metric, so
# scale-out is observed from the Autoscale Activity Log event (subscription-wide, one rule).
resource "azurerm_monitor_activity_log_alert" "app_service_scale_out" {
  count               = var.enable_app_service_scale_out_alert ? 1 : 0
  name                = "${var.name_prefix}-autoscale-scale-out"
  resource_group_name = var.resource_group_name
  location            = "global"
  scopes              = [var.subscription_id]
  description         = "FDAI EX-06: Autoscale scale-out (App Service Plan / VMSS instance count increase) detected; routes to FDAI RiskGate for cost review."

  criteria {
    category       = "Autoscale"
    operation_name = "Microsoft.Insights/AutoscaleSettings/Scaleup/Action"
  }

  action {
    action_group_id = var.risk_gate_action_group_id
    webhook_properties = {
      fdai_control_key = "ex-06"
      fdai_signal      = "autoscale_scale_out"
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_monitor_scheduled_query_rules_alert_v2" "log_analytics_ingestion_spike" {
  count                   = var.log_analytics_workspace_id != "" ? 1 : 0
  name                    = "${var.name_prefix}-la-ingestion-surge"
  resource_group_name     = var.resource_group_name
  location                = var.location
  evaluation_frequency    = "PT1H"
  window_duration         = "P1D"
  scopes                  = [var.log_analytics_workspace_id]
  severity                = 2
  display_name            = "FDAI EX-06: Log Analytics Daily Billable Ingestion Spike"
  description             = "Alerts when daily billable Log Analytics ingestion exceeds threshold (cost-spike guard)."
  enabled                 = true
  auto_mitigation_enabled = true
  skip_query_validation   = true

  criteria {
    query                   = <<-KQL
      Usage
      | where TimeGenerated > ago(24h)
      | where IsBillable == true
      | summarize BillableGB = sum(Quantity) / 1024.0
      | where BillableGB >= ${var.log_analytics_daily_gb_threshold}
    KQL
    time_aggregation_method = "Count"
    operator                = "GreaterThan"
    threshold               = 0

    failing_periods {
      minimum_failing_periods_to_trigger_alert = 1
      number_of_evaluation_periods             = 1
    }
  }

  action {
    action_groups = [var.risk_gate_action_group_id]
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-06"
  })
}

resource "azurerm_consumption_budget_subscription" "monthly_guard" {
  count           = var.enable_subscription_budget ? 1 : 0
  name            = "${var.name_prefix}-monthly-budget"
  subscription_id = var.subscription_id
  amount          = var.monthly_budget_amount
  time_grain      = "Monthly"

  time_period {
    start_date = local.effective_budget_start_date
  }

  lifecycle {
    ignore_changes = [time_period[0].start_date]
  }

  # 4.5 early-warning ladder: Forecasted thresholds (default 50/80/100) + one 100% Actual
  # notification (Azure caps a budget at 5 notifications; enforced by variable validation).
  dynamic "notification" {
    for_each = toset([for t in var.budget_forecast_thresholds : tostring(t)])
    content {
      enabled        = true
      threshold      = tonumber(notification.value)
      operator       = "GreaterThanOrEqualTo"
      threshold_type = "Forecasted"
      contact_emails = var.budget_contact_emails
      contact_groups = [var.risk_gate_action_group_id]
    }
  }

  notification {
    enabled        = true
    threshold      = 100
    operator       = "GreaterThanOrEqualTo"
    threshold_type = "Actual"
    contact_emails = var.budget_contact_emails
    contact_groups = [var.risk_gate_action_group_id]
  }
}
