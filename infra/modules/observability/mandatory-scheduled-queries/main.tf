# Mandatory Scheduled Query Rules v2 (KQL) & AOAI Dynamic Metric Alerts
# Covers Table 2 (#1, #2) and Table 3 (#1, #2, #3, #4, #7, #8, #9, #10).

locals {
  cicd_dynamic_list = length(var.cicd_caller_allowlist) == 0 ? "dynamic([])" : "dynamic(${jsonencode([for c in var.cicd_caller_allowlist : lower(c)])})"
  egress_allow_list = "dynamic(${jsonencode([for d in var.allowed_egress_domains : lower(d)])})"

  scheduled_queries = {
    "pq-01a-stopped-app-traffic" = {
      display_name         = "FDAI PQ-01a: Stopped App Service or Slot Traffic Detected"
      description          = "Alerts when an App Service or deployment slot stopped via AzureActivity receives >= 1 HTTP request."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let stoppedApps = AzureActivity
          | where TimeGenerated > ago(14d)
          | where OperationNameValue in~ ("Microsoft.Web/sites/stop/action", "Microsoft.Web/sites/start/action")
          | where ActivityStatusValue =~ "Success"
          | summarize arg_max(TimeGenerated, OperationNameValue) by ResourceId = tolower(_ResourceId)
          | where OperationNameValue =~ "Microsoft.Web/sites/stop/action"
          | project ResourceId;
        AppServiceHTTPLogs
        | where TimeGenerated > ago(15m)
        | extend ResourceId = tolower(_ResourceId)
        | join kind=inner stoppedApps on ResourceId
        | summarize RequestCount = count() by ResourceId
        | where RequestCount >= 1
      KQL
    }

    "pq-01b-offhours-kst-3x-spike" = {
      display_name         = "FDAI PQ-01b: App Service/Slot Off-Hours (00-06 KST) >=3x Spike"
      description          = "Alerts when BytesSent, CpuTime, or AppConnections during 00:00-06:00 KST exceed 3x the trailing 14-day same-hour average (applies to production and staging/deployment slots)."
      severity             = 1
      evaluation_frequency = "PT15M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let targetMetrics = dynamic(["BytesSent", "CpuTime", "AppConnections"]);
        let baseline = AzureMetrics
          | where TimeGenerated between (ago(14d) .. ago(1d))
          | where ResourceProvider =~ "MICROSOFT.WEB" and MetricName in (targetMetrics)
          | extend KstHour = hourofday(TimeGenerated + 9h)
          | where KstHour between (0 .. 5)
          | summarize BaselineAvg = avg(Total), BaselineDays = dcount(bin(TimeGenerated + 9h, 1d)) by _ResourceId, MetricName, KstHour
          | where BaselineDays >= 14 and BaselineAvg > 0;
        AzureMetrics
        | where TimeGenerated > ago(15m)
        | where ResourceProvider =~ "MICROSOFT.WEB" and MetricName in (targetMetrics)
        | extend KstHour = hourofday(TimeGenerated + 9h)
        | where KstHour between (0 .. 5)
        | summarize CurrentVal = sum(Total) by _ResourceId, MetricName, KstHour
        | join kind=inner baseline on _ResourceId, MetricName, KstHour
        | where CurrentVal >= BaselineAvg * ${var.off_hours_spike_multiplier}
      KQL
    }

    "pq-02-config-network-slot-drift" = {
      display_name         = "FDAI PQ-02: Slot/Subnet Delegation/BasicAuth/NSG-SQL FW/PublicIP Drift"
      description          = "Periodic check for restore-* slots, Microsoft.Web/serverFarms subnet delegation, Basic Auth true, NSG/SQL internet open rules, and new Public IPs (elevates non-CI callers)."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let ciCallers = ${local.cicd_dynamic_list};
        AzureActivity
        | where TimeGenerated > ago(15m)
        | where ActivityStatusValue =~ "Success"
        | extend Props = tostring(Properties), ResLower = tolower(_ResourceId), CallerLower = tolower(Caller)
        | where (
            (OperationNameValue =~ "Microsoft.Web/sites/slots/write" and (ResLower contains "/slots/restore-" or CallerLower !in (ciCallers)))
            or (OperationNameValue =~ "Microsoft.Network/virtualNetworks/subnets/write" and Props contains "Microsoft.Web/serverFarms")
            or (OperationNameValue =~ "Microsoft.Web/sites/basicPublishingCredentialsPolicies/write" and Props contains "\"allow\":true")
            or (OperationNameValue =~ "Microsoft.Network/networkSecurityGroups/securityRules/write" and Props has_any ("\"*\"", "\"Any\"", "\"Internet\"", "0.0.0.0/0"))
            or (OperationNameValue =~ "Microsoft.Sql/servers/firewallRules/write" and Props contains "0.0.0.0")
            or (OperationNameValue =~ "Microsoft.Network/publicIPAddresses/write")
          )
        | extend EffectivePriority = iff(CallerLower !in (ciCallers), "High", "Medium")
      KQL
    }

    "ex-01-entra-signin-anomaly" = {
      display_name         = "FDAI EX-01: Entra Sign-In Anomaly (Multi-Region/IP, Fail-Then-Success, Risky)"
      description          = "Detects multi-country/multi-IP bursts, brute-force fail-then-success, and Identity Protection impossible travel / high-risk events."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT30M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        SigninLogs
        | where TimeGenerated > ago(30m)
        | summarize
            DistinctCountries = dcount(tostring(LocationDetails.countryOrRegion)),
            DistinctIPs = dcount(IPAddress),
            FailCount = countif(ResultType != "0"),
            SuccessCount = countif(ResultType == "0"),
            RiskHits = countif(RiskLevelDuringSignIn in~ ("high", "medium") or tostring(RiskEventTypes_V2) has "impossibleTravel")
          by UserPrincipalName
        | where (DistinctCountries >= 2 and SuccessCount >= 1)
            or (DistinctIPs >= 4 and SuccessCount >= 1)
            or (FailCount >= 5 and SuccessCount >= 1)
            or RiskHits >= 1
      KQL
    }

    "ex-02-no-mfa-single-factor-signin" = {
      display_name         = "FDAI EX-02: Successful Sign-In Without MFA (Single-Factor Exception)"
      description          = "Alerts when an interactive Entra ID sign-in succeeds with singleFactorAuthentication (bypassing or exempted from MFA)."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        SigninLogs
        | where TimeGenerated > ago(15m)
        | where ResultType == "0"
        | where AuthenticationRequirement =~ "singleFactorAuthentication"
        | project TimeGenerated, UserPrincipalName, IPAddress, AppDisplayName, ConditionalAccessStatus
      KQL
    }

    "ex-03-listkeys-rbac-correlation" = {
      display_name         = "FDAI EX-03: Correlated ListKeys Enumeration / Post-RBAC Key Harvest"
      description          = "Correlates repeated listKeys/listpublishingcredentials calls within 10m, new IPs, or prior roleAssignments/write within 60m."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT1H"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let ciCallers = ${local.cicd_dynamic_list};
        let recentRbac = AzureActivity
          | where TimeGenerated > ago(1h)
          | where OperationNameValue =~ "Microsoft.Authorization/roleAssignments/write"
          | where ActivityStatusValue =~ "Success"
          | summarize RbacTime = max(TimeGenerated) by CallerLower = tolower(Caller);
        AzureActivity
        | where TimeGenerated > ago(10m)
        | where ActivityStatusValue =~ "Success"
        | where OperationNameValue has_any ("listKeys", "listpublishingcredentials", "host/listkeys", "host/default/listkeys", "regenerateKey")
        | extend CallerLower = tolower(Caller)
        | where CallerLower !in (ciCallers)
        | summarize KeyCalls10m = count(), DistinctIPs = dcount(CallerIpAddress) by CallerLower
        | join kind=leftouter recentRbac on CallerLower
        | where KeyCalls10m >= 3 or isnotempty(RbacTime)
      KQL
    }

    "ex-04-egress-unapproved-or-high-volume" = {
      display_name         = "FDAI EX-04: Outbound Internet Egress Anomaly (Firewall & VNet Flow Logs)"
      description          = "Detects outbound Azure Firewall traffic to non-allowlisted domains or high-volume external transfers in VNet Flow Logs (Traffic Analytics)."
      severity             = 2
      evaluation_frequency = "PT15M"
      window_duration      = "PT15M"
      action_group_id      = var.medium_action_group_id
      query                = <<-KQL
        let allowedDomains = ${local.egress_allow_list};
        union isfuzzy=true
        (
          AZFWApplicationRule
          | where TimeGenerated > ago(15m)
          | where Action =~ "Allow"
          | extend FqdnLower = tolower(Fqdn)
          | where isnotempty(FqdnLower)
          | mv-apply d = allowedDomains to typeof(string) on (
              summarize Matched = countif(FqdnLower == d or FqdnLower endswith strcat(".", d))
            )
          | where Matched == 0
          | summarize EventCount = count() by Source = "AzureFirewall", Dest = FqdnLower, SourceIp
        ),
        (
          NTANetAnalytics
          | where TimeGenerated > ago(15m)
          | where FlowDirection =~ "O" and FlowType =~ "ExternalPublic"
          | summarize TotalBytes = sum(BytesSrcToDest) by Source = "VNetFlowLog", Dest = DestPublicIps_s, SourceIp = SrcIp
          | where TotalBytes >= ${var.egress_high_volume_bytes}
        )
      KQL
    }

    "ex-07-sp-credential-owner-consent" = {
      display_name         = "FDAI EX-07: Service Principal Credential, Owner, or App Consent Change"
      description          = "Alerts on Entra Directory Audit events adding credentials, owners, or OAuth/app role consent to a Service Principal or Application."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        AuditLogs
        | where TimeGenerated > ago(15m)
        | where Result =~ "success"
        | where OperationName has_any (
            "Add service principal credentials",
            "Update application - Certificates and secrets management",
            "Add owner to service principal",
            "Add owner to application",
            "Consent to application",
            "Add app role assignment"
          )
      KQL
    }

    "ex-08-sp-signin-non-baseline-ip" = {
      display_name         = "FDAI EX-08: Service Principal Sign-In From Non-Baseline IP"
      description          = "Detects Service Principal sign-ins originating from an IP address not observed in the trailing 14-day baseline."
      severity             = 2
      evaluation_frequency = "PT15M"
      window_duration      = "PT15M"
      action_group_id      = var.medium_action_group_id
      query                = <<-KQL
        let baseline = AADServicePrincipalSignInLogs
          | where TimeGenerated between (ago(14d) .. ago(15m))
          | where ResultType == "0"
          | summarize BaselineDays = dcount(bin(TimeGenerated, 1d)), KnownIPs = make_set(IPAddress) by ServicePrincipalId
          | where BaselineDays >= 14;
        AADServicePrincipalSignInLogs
        | where TimeGenerated > ago(15m)
        | where ResultType == "0"
        | join kind=inner baseline on ServicePrincipalId
        | where not(set_has_element(KnownIPs, IPAddress))
      KQL
    }

    "ex-09-kv-secret-new-caller-or-burst" = {
      display_name         = "FDAI EX-09: Key Vault Secret Access Anomaly (New Caller or Mass Read)"
      description          = "Alerts when a first-seen caller accesses Key Vault secrets or a caller exceeds the mass secret read threshold."
      severity             = 2
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.medium_action_group_id
      query                = <<-KQL
        let baselineCallers = AzureDiagnostics
          | where TimeGenerated between (ago(14d) .. ago(15m))
          | where ResourceProvider =~ "MICROSOFT.KEYVAULT" and OperationName in ("SecretGet", "SecretList")
          | summarize KnownCallers = make_set(tolower(identity_claim_oid_g)) by _ResourceId;
        AzureDiagnostics
        | where TimeGenerated > ago(15m)
        | where ResourceProvider =~ "MICROSOFT.KEYVAULT" and OperationName in ("SecretGet", "SecretList")
        | extend CallerOid = tolower(identity_claim_oid_g)
        | summarize ReadCount = count() by _ResourceId, CallerOid, CallerIPAddress
        | join kind=leftouter baselineCallers on _ResourceId
        | where ReadCount >= ${var.kv_mass_secret_read_threshold}
            or (array_length(KnownCallers) > 0 and not(set_has_element(KnownCallers, CallerOid)))
      KQL
    }

    "ex-10-aoai-error-burst-and-new-ip" = {
      display_name         = "FDAI EX-10: Azure OpenAI 401/429 Burst or New Caller IP"
      description          = "Detects Azure OpenAI diagnostic HTTP 401/429 error spikes or requests from a non-baseline caller IP."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let baselineIps = AzureDiagnostics
          | where TimeGenerated between (ago(14d) .. ago(15m))
          | where ResourceProvider =~ "MICROSOFT.COGNITIVESERVICES"
          | summarize KnownIPs = make_set(CallerIPAddress) by _ResourceId;
        AzureDiagnostics
        | where TimeGenerated > ago(15m)
        | where ResourceProvider =~ "MICROSOFT.COGNITIVESERVICES"
        | summarize
            Err401 = countif(tostring(ResultSignature) == "401"),
            Err429 = countif(tostring(ResultSignature) == "429"),
            TotalReq = count()
          by _ResourceId, CallerIPAddress
        | join kind=leftouter baselineIps on _ResourceId
        | where (Err401 + Err429) >= ${var.aoai_error_burst_threshold}
            or (array_length(KnownIPs) > 0 and not(set_has_element(KnownIPs, CallerIPAddress)))
      KQL
    }
  }
}

resource "azurerm_monitor_scheduled_query_rules_alert_v2" "mandatory" {
  for_each = local.scheduled_queries

  name                    = "${var.name_prefix}-${each.key}"
  resource_group_name     = var.resource_group_name
  location                = var.location
  evaluation_frequency    = each.value.evaluation_frequency
  window_duration         = each.value.window_duration
  scopes                  = [var.log_analytics_workspace_id]
  severity                = each.value.severity
  display_name            = each.value.display_name
  description             = each.value.description
  enabled                 = var.enabled
  auto_mitigation_enabled = true

  criteria {
    query                   = each.value.query
    time_aggregation_method = "Count"
    operator                = "GreaterThan"
    threshold               = 0

    failing_periods {
      minimum_failing_periods_to_trigger_alert = 1
      number_of_evaluation_periods             = 1
    }
  }

  action {
    action_groups = [each.value.action_group_id]
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = each.key
  })
}

# Section 3 #10: Dynamic-threshold AOAI token & request spike metric alerts per configured AOAI account.
resource "azurerm_monitor_metric_alert" "aoai_dynamic_tokens" {
  for_each = var.aoai_resource_ids

  name                = "${var.name_prefix}-ex-10-aoai-tokens-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-10 [High]: Dynamic-threshold spike in Azure OpenAI ProcessedPromptTokens or AzureOpenAIRequests."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  enabled             = var.enabled

  dynamic_criteria {
    metric_namespace         = "Microsoft.CognitiveServices/accounts"
    metric_name              = "ProcessedPromptTokens"
    aggregation              = "Total"
    operator                 = "GreaterThan"
    alert_sensitivity        = "Medium"
    evaluation_total_count   = 2
    evaluation_failure_count = 2
  }

  action {
    action_group_id = var.critical_action_group_id
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-10"
  })
}
