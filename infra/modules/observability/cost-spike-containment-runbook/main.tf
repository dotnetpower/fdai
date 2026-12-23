# Section 3 #6 (fdai.mon.ex-06): Short-Term High-Cost Usage/Budget Alerting + Governed Containment Runbook.
#
# Safety contract (FDAI Constitution Principle 7):
# - Metric alerts and budget alerts NEVER invoke destructive resource mutations directly.
# - Signals route to FDAI RiskGate (`var.risk_gate_action_group_id`), which enforces Human approval
#   or Standing A3-E authorization + all seven safeguards before invoking this Automation Runbook.
# - The Automation Account uses Managed Identity only (local auth disabled, public network disabled)
#   and the PowerShell 7.2 runbook defaults to `DryRun = $true`.

locals {
  governed_containment_runbook_script = <<-PS1
    <#
      .SYNOPSIS
      FDAI EX-06 Governed Short-Term High-Cost Containment Runbook.
      Defaults to DryRun=$true and requires FDAI RiskGate two-phase audit and idempotency tokens.
    #>
    param(
      [Parameter(Mandatory=$true)][string]$ProposalId,
      [Parameter(Mandatory=$true)][ValidateSet("stop_app_service","disable_aoai_public_access","scale_aoai_deployment_to_zero")][string]$Action,
      [Parameter(Mandatory=$true)][string[]]$TargetResourceIds,
      [Parameter(Mandatory=$true)][string]$IdempotencyKey,
      [Parameter(Mandatory=$true)][string]$TwoPhaseAuditToken,
      [Parameter(Mandatory=$true)][string]$AuthorizationRef,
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

    Connect-AzAccount -Identity | Out-Null

    $results = @()
    foreach ($rid in $TargetResourceIds) {
      if ($DryRun) {
        $results += [pscustomobject]@{
          proposalId = $ProposalId
          action     = $Action
          resourceId = $rid
          dryRun     = $true
          status     = "dry_run_validated"
        }
        continue
      }

      switch ($Action) {
        "stop_app_service" {
          $res = Get-AzResource -ResourceId $rid
          Stop-AzWebApp -ResourceGroupName $res.ResourceGroupName -Name $res.Name | Out-Null
        }
        "disable_aoai_public_access" {
          $res = Get-AzResource -ResourceId $rid
          Update-AzCognitiveServicesAccount -ResourceGroupName $res.ResourceGroupName -Name $res.Name -PublicNetworkAccess Disabled | Out-Null
        }
        "scale_aoai_deployment_to_zero" {
          throw "Explicit deployment-name parameter required via FDAI executor binding."
        }
      }

      $results += [pscustomobject]@{
        proposalId       = $ProposalId
        action           = $Action
        resourceId       = $rid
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

resource "azurerm_consumption_budget_subscription" "monthly_guard" {
  count           = var.enable_subscription_budget ? 1 : 0
  name            = "${var.name_prefix}-monthly-budget"
  subscription_id = var.subscription_id
  amount          = var.monthly_budget_amount
  time_grain      = "Monthly"

  time_period {
    start_date = var.budget_start_date
  }

  notification {
    enabled        = true
    threshold      = 80
    operator       = "GreaterThanOrEqualTo"
    threshold_type = "Forecasted"
    contact_emails = var.budget_contact_emails
    contact_groups = [var.risk_gate_action_group_id]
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
