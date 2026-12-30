# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# Mandatory Scheduled Query Rules v2 (KQL) & AOAI Dynamic Metric Alerts
# Hardened Waves 1-3: covers Table 1 (Failed Recon, filtered AL-12/AL-17/AL-18), Table 2 (#1, #2 split by CI/CD caller, #3a),
# Table 3 (#1, #2, #3, #4, #7, #8, #9, #10 incl. 401/429 dynamic metric alert), and the extended ex-12..ex-15.

locals {
  # Same allowlist as the engine: CI/CD, approved key readers, and the FDAI observer identity.
  key_callers              = distinct([for c in concat(var.cicd_caller_allowlist, var.allowed_key_callers, var.allowed_observer_principals) : lower(c)])
  cicd_dynamic_list        = length(var.cicd_caller_allowlist) == 0 ? "dynamic([])" : "dynamic(${jsonencode([for c in var.cicd_caller_allowlist : lower(c)])})"
  approved_slot_list       = length(var.approved_slot_names) == 0 ? "dynamic([])" : "dynamic(${jsonencode([for s in var.approved_slot_names : lower(s)])})"
  key_caller_list          = length(local.key_callers) == 0 ? "dynamic([])" : "dynamic(${jsonencode(local.key_callers)})"
  kv_allow_oid_list        = length(var.allowed_kv_caller_oids) == 0 ? "dynamic([])" : "dynamic(${jsonencode([for c in var.allowed_kv_caller_oids : lower(c)])})"
  known_stopped_apps_list  = length(var.known_stopped_app_resource_ids) == 0 ? "dynamic([])" : "dynamic(${jsonencode([for r in var.known_stopped_app_resource_ids : lower(r)])})"
  egress_allow_list        = "dynamic(${jsonencode(distinct(concat([for d in var.allowed_egress_domains : lower(d)], local.microsoft_platform_hosts)))})"
  egress_cidr_allow_list   = "dynamic(${jsonencode(var.allowed_egress_cidrs)})"
  azure_internal_cidr_list = "dynamic(${jsonencode(var.azure_internal_ip_cidrs)})"
  break_glass_dynamic_list = length(var.break_glass_upns) == 0 ? "dynamic([])" : "dynamic(${jsonencode([for u in var.break_glass_upns : lower(u)])})"

  # Microsoft services that every Azure workload calls and where no customer can keep data (ex-04).
  # Same list as MICROSOFT_PLATFORM_HOSTS in the engine; a test there compares both.
  microsoft_platform_hosts = [
    "login.microsoftonline.com",
    "login.microsoft.com",
    "login.windows.net",
    "sts.windows.net",
    "management.azure.com",
    "mcr.microsoft.com",
    "prices.azure.com",
    "learn.microsoft.com",
    "api.msrc.microsoft.com",
    "packages.microsoft.com",
    "packages.aks.azure.com",
    "identity.azure.net",
    "api.loganalytics.io",
    "prod.warm.ingest.monitor.core.windows.net",
    "gcs.prod.monitoring.core.windows.net",
  ]

  # Entra directory roles whose assignment is always worth a page (ex-13). AuditLogs may still show
  # Global Administrator under its legacy name, Company Administrator.
  privileged_directory_role_list = "dynamic(${jsonencode([
    "Global Administrator",
    "Company Administrator",
    "Privileged Role Administrator",
    "Privileged Authentication Administrator",
    "Security Administrator",
    "Application Administrator",
    "Cloud Application Administrator",
    "Conditional Access Administrator",
    "Authentication Administrator",
    "Hybrid Identity Administrator",
    "User Administrator",
    "Exchange Administrator",
    "SharePoint Administrator",
    "Intune Administrator",
    "Partner Tier2 Support",
  ])})"

  # PQ-02 shared drift predicate; routing is split by caller (non-CI/CD -> critical, CI/CD -> medium).
  pq02_base_query = <<-KQL
    let ciCallers = ${local.cicd_dynamic_list};
    let approvedSlots = ${local.approved_slot_list};
    let publicCidr = @"^([0-9]+\.){3}[0-9]+/[0-8]$";
    let privateCidr = @"^(10\.|127\.|172\.(1[6-9]|2[0-9]|3[01])\.|192\.168\.|100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.)";
    AzureActivity
    | where TimeGenerated > ago(15m)
    | where ActivityStatusValue in~ ("Success", "Succeeded")
    | extend Props = tostring(Properties), ResLower = tolower(_ResourceId), CallerLower = tolower(Caller)
    | extend ReqBody = parse_json(tostring(parse_json(Properties).requestbody))
    | extend BasicAuthAllow = tobool(ReqBody.properties.allow)
    | extend NsgDir = tolower(tostring(ReqBody.properties.direction))
    | extend NsgAccess = tolower(tostring(ReqBody.properties.access))
    | extend NsgSrc = tolower(tostring(ReqBody.properties.sourceAddressPrefix))
    | extend NsgSrcList = tolower(tostring(ReqBody.properties.sourceAddressPrefixes))
    | extend FwStart = tostring(ReqBody.properties.startIpAddress), FwEnd = tostring(ReqBody.properties.endIpAddress)
    | extend FwSpan = iif(isnotempty(parse_ipv4(FwStart)) and isnotempty(parse_ipv4(FwEnd)), tolong(parse_ipv4(FwEnd)) - tolong(parse_ipv4(FwStart)), tolong(-1))
    | extend NsgWidePublicCidr = (NsgSrc matches regex publicCidr and not(NsgSrc matches regex privateCidr))
    | extend NsgRules = iff(OperationNameValue =~ "Microsoft.Network/networkSecurityGroups/write" and array_length(ReqBody.properties.securityRules) > 0, ReqBody.properties.securityRules, dynamic([{}]))
    | mv-apply Rule = NsgRules on (
        extend RuleSrc = tolower(tostring(Rule.properties.sourceAddressPrefix)), RuleSrcList = tolower(tostring(Rule.properties.sourceAddressPrefixes))
        | summarize NsgOpenRules = countif(
            tostring(Rule.properties.direction) =~ "Inbound" and tostring(Rule.properties.access) =~ "Allow"
            and (RuleSrc in ("*", "any", "internet", "0.0.0.0/0", "::/0") or (RuleSrc matches regex publicCidr and not(RuleSrc matches regex privateCidr))
              or RuleSrcList contains "\"*\"" or RuleSrcList has_any ("any", "internet", "0.0.0.0/0", "::/0", "0.0.0.0/1", "128.0.0.0/1")))
      )
    | extend PaasPublicAccess = tolower(tostring(ReqBody.properties.publicNetworkAccess))
    | extend PaasAclDefault = tolower(tostring(ReqBody.properties.networkAcls.defaultAction))
    | extend StorageSharedKey = tobool(ReqBody.properties.allowSharedKeyAccess)
    | where (
        (OperationNameValue =~ "Microsoft.Web/sites/slots/write" and (ResLower contains "/slots/restore-" or (CallerLower !in (ciCallers) and tolower(tostring(split(_ResourceId, "/")[-1])) !in (approvedSlots))))
        or (OperationNameValue in~ ("Microsoft.Network/virtualNetworks/subnets/write", "Microsoft.Network/virtualNetworks/write") and Props contains "Microsoft.Web/serverFarms")
        or (OperationNameValue in~ ("Microsoft.Web/sites/basicPublishingCredentialsPolicies/write", "Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies/write") and (BasicAuthAllow == true or (isnull(BasicAuthAllow) and not(Props contains "allow" and Props contains "false"))))
        or (OperationNameValue in~ ("Microsoft.Network/networkSecurityGroups/securityRules/write", "Microsoft.Network/networkSecurityGroups/write") and NsgDir != "outbound" and (NsgAccess == "" or NsgAccess == "allow") and (NsgSrc in ("*", "any", "internet", "0.0.0.0/0", "::/0") or NsgWidePublicCidr or NsgSrcList has_any ("*", "any", "internet", "0.0.0.0/0", "::/0", "0.0.0.0/1", "128.0.0.0/1") or NsgSrcList contains "\"*\"" or (isnull(ReqBody.properties) and Props has_any ("Internet", "0.0.0.0/0", "::/0"))))
        or NsgOpenRules > 0
        or (OperationNameValue in~ ("Microsoft.Sql/servers/firewallRules/write", "Microsoft.DBforPostgreSQL/flexibleServers/firewallRules/write", "Microsoft.DBforMySQL/flexibleServers/firewallRules/write") and (FwStart == "0.0.0.0" or FwEnd startswith "255.255.255." or FwSpan >= 16777215 or (isempty(FwStart) and (Props contains "0.0.0.0" or Props contains "255.255.255."))))
        or (OperationNameValue =~ "Microsoft.Network/publicIPAddresses/write" and (ActivitySubstatusValue =~ "Created" or CallerLower !in (ciCallers)))
        or (OperationNameValue in~ ("Microsoft.Storage/storageAccounts/write", "Microsoft.KeyVault/vaults/write", "Microsoft.CognitiveServices/accounts/write", "Microsoft.DocumentDB/databaseAccounts/write", "Microsoft.Sql/servers/write", "Microsoft.DBforPostgreSQL/flexibleServers/write", "Microsoft.DBforMySQL/flexibleServers/write", "Microsoft.ContainerRegistry/registries/write", "Microsoft.ServiceBus/namespaces/write", "Microsoft.EventHub/namespaces/write") and (PaasPublicAccess == "enabled" or PaasAclDefault == "allow" or StorageSharedKey == true))
      )
    | extend EffectivePriority = iff(CallerLower !in (ciCallers), "High", "Medium")
  KQL

  scheduled_queries = {
    "pq-01a-stopped-app-traffic" = {
      display_name              = "FDAI PQ-01a: Stopped App Service or Slot Traffic/CPU Detected"
      description               = "Alerts when a Stopped App Service or slot (tracked via 48h AzureActivity within P2D limit or ARG stopped inventory for >48h stopped apps) receives >= 1 request or CPU execution."
      severity                  = 1
      evaluation_frequency      = "PT5M"
      window_duration           = "PT15M"
      query_time_range_override = "P2D"
      action_group_id           = var.critical_action_group_id
      query                     = <<-KQL
        let argStoppedApps = print ResourceId = ${local.known_stopped_apps_list} | mv-expand ResourceId to typeof(string) | where isnotempty(ResourceId);
        let latestLifecycle = AzureActivity
          | where TimeGenerated > ago(48h)
          | where OperationNameValue in~ (
              "Microsoft.Web/sites/stop/action",
              "Microsoft.Web/sites/start/action",
              "Microsoft.Web/sites/slots/stop/action",
              "Microsoft.Web/sites/slots/start/action"
            )
          | where ActivityStatusValue in~ ("Success", "Succeeded")
          | summarize arg_max(TimeGenerated, OperationNameValue) by ResourceId = tolower(_ResourceId);
        let activityStoppedApps = latestLifecycle | where OperationNameValue endswith "/stop/action" | project ResourceId;
        let activityStartedApps = latestLifecycle | where OperationNameValue endswith "/start/action" | project ResourceId;
        let activeArgStoppedApps = argStoppedApps | join kind=leftanti activityStartedApps on ResourceId;
        let stoppedApps = union activityStoppedApps, activeArgStoppedApps | distinct ResourceId;
        union isfuzzy=true
        (
          AppServiceHTTPLogs
          | where TimeGenerated > ago(15m)
          | extend ResourceId = tolower(_ResourceId)
          | join kind=inner stoppedApps on ResourceId
          | summarize ActivityVal = count() by ResourceId, Signal = "AppServiceHTTPLogs"
          | where ActivityVal >= 1
        ),
        (
          AzureMetrics
          | where TimeGenerated > ago(15m)
          | where ResourceProvider =~ "MICROSOFT.WEB" and MetricName in ("Requests", "CpuTime")
          | extend ResourceId = tolower(_ResourceId)
          | join kind=inner stoppedApps on ResourceId
          | summarize ActivityVal = sum(coalesce(Total, Average, 0.0)) by ResourceId, Signal = MetricName
          | where ActivityVal >= 1
        )
      KQL
    }

    "pq-01b-offhours-kst-3x-spike" = {
      display_name              = "FDAI PQ-01b: App Service/Slot Off-Hours (00-06 KST) >=3x or Floor Surge"
      description               = "Compares 15m-normalized BytesSent, CpuTime, and AppConnections during 00:00-06:00 KST against trailing 48h same-hour baseline (Azure Monitor P2D limit; full 14d baseline runs in FDAI observer/Sentinel), zero-baseline floor, and 5x warmup safety floor."
      severity                  = 1
      evaluation_frequency      = "PT15M"
      window_duration           = "PT15M"
      query_time_range_override = "P2D"
      action_group_id           = var.critical_action_group_id
      query                     = <<-KQL
        let targetMetrics = dynamic(["BytesSent", "CpuTime", "AppConnections"]);
        let appAge = AzureMetrics
          | where TimeGenerated between (ago(48h) .. ago(1h))
          | where ResourceProvider =~ "MICROSOFT.WEB"
          | summarize AppHours = dcount(bin(TimeGenerated, 1h)) by _ResourceId;
        let baseline = AzureMetrics
          | where TimeGenerated between (ago(48h) .. ago(1h))
          | where ResourceProvider =~ "MICROSOFT.WEB" and MetricName in (targetMetrics)
          | extend KstTime = TimeGenerated + 9h
          | extend KstHour = hourofday(KstTime)
          | where KstHour between (0 .. 5)
          | extend MetricVal = iff(MetricName == "AppConnections", coalesce(Average, Total, 0.0), coalesce(Total, Average, 0.0))
          | summarize SumVal = sum(MetricVal), AvgVal = avg(MetricVal) by _ResourceId, MetricName, KstHour, Bucket15m = bin(KstTime, 15m)
          | extend BucketVal = iff(MetricName == "AppConnections", AvgVal, SumVal)
          | summarize BaselineAvg15m = avg(BucketVal), BaselineSamples = count() by _ResourceId, MetricName, KstHour;
        AzureMetrics
        | where TimeGenerated > ago(15m)
        | where ResourceProvider =~ "MICROSOFT.WEB" and MetricName in (targetMetrics)
        | extend KstTime = TimeGenerated + 9h
        | extend KstHour = hourofday(KstTime)
        | where KstHour between (0 .. 5)
        | extend MetricVal = iff(MetricName == "AppConnections", coalesce(Average, Total, 0.0), coalesce(Total, Average, 0.0))
        | summarize SumVal = sum(MetricVal), AvgVal = avg(MetricVal) by _ResourceId, MetricName, KstHour
        | extend Current15m = iff(MetricName == "AppConnections", AvgVal, SumVal)
        | join kind=leftouter baseline on _ResourceId, MetricName, KstHour
        | join kind=leftouter appAge on _ResourceId
        | extend ZeroFloor = case(
            MetricName == "BytesSent", toreal(${var.off_hours_bytes_sent_floor}),
            MetricName == "CpuTime", toreal(${var.off_hours_cpu_time_floor_secs}),
            MetricName == "AppConnections", toreal(${var.off_hours_connections_floor}),
            0.0
          )
        | extend MinSignal = case(
            MetricName == "BytesSent", 1024.0,
            MetricName == "CpuTime", 1.0,
            MetricName == "AppConnections", 5.0,
            1.0
          )
        | where (coalesce(BaselineSamples, 0) >= 1 and coalesce(BaselineAvg15m, 0.0) > 0.0 and Current15m >= MinSignal and Current15m >= BaselineAvg15m * ${var.off_hours_spike_multiplier})
            or (coalesce(AppHours, 0) >= 12 and coalesce(BaselineAvg15m, 0.0) == 0.0 and Current15m >= ZeroFloor)
            or (coalesce(AppHours, 0) < 12 and ZeroFloor > 0.0 and Current15m >= ZeroFloor * 5.0)
      KQL
    }

    "pq-02-config-network-slot-drift" = {
      display_name         = "FDAI PQ-02: Non-CI/CD Slot/Subnet Delegation/BasicAuth/NSG-DB FW/PublicIP Drift"
      description          = "Periodic check (non-CI/CD callers, pages critical) for restore-* slots, Microsoft.Web/serverFarms subnet delegation (including parent VNet inline writes), Basic Auth true (sites & slots), inbound NSG/SQL/PG/MySQL internet open rules, and new Public IPs."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = "${local.pq02_base_query}| where CallerLower !in (ciCallers)"
    }

    "pq-02b-cicd-config-network-slot-drift" = {
      display_name         = "FDAI PQ-02b: CI/CD-Caller Slot/Subnet Delegation/BasicAuth/NSG-DB FW/PublicIP Drift"
      description          = "Same PQ-02 drift predicate for allowlisted CI/CD callers; routed to the medium Action Group (Teams + FDAI webhook) for review without SMS paging."
      severity             = 2
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.medium_action_group_id
      query                = "${local.pq02_base_query}| where CallerLower in (ciCallers)"
    }

    "al-17-defender-free-downgrade" = {
      display_name         = "FDAI AL-17: Defender for Cloud Plan Downgraded to Free (filtered)"
      description          = "Filtered KQL companion to the native AL-17 alert: pages critical only when Microsoft.Security/pricings/write sets pricingTier == Free."
      severity             = 0
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        AzureActivity
        | where TimeGenerated > ago(15m)
        | where ActivityStatusValue in~ ("Success", "Succeeded")
        | where OperationNameValue =~ "MICROSOFT.SECURITY/PRICINGS/WRITE"
        | extend ReqBody = parse_json(tostring(parse_json(Properties).requestbody))
        | extend PricingTier = tostring(ReqBody.properties.pricingTier)
        | where PricingTier =~ "Free"
        | project TimeGenerated, Caller, CallerIpAddress, ResourceId = tolower(_ResourceId), Plan = tostring(split(_ResourceId, "/")[-1]), PricingTier
      KQL
    }

    "al-18-basic-auth-allow-true" = {
      display_name         = "FDAI AL-18: App Service SCM/FTP Basic Auth Enabled (filtered)"
      description          = "Filtered KQL companion to the native AL-18 alert: pages critical only when basicPublishingCredentialsPolicies/write (sites or slots) sets allow == true, regardless of caller."
      severity             = 0
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        AzureActivity
        | where TimeGenerated > ago(15m)
        | where ActivityStatusValue in~ ("Success", "Succeeded")
        | where OperationNameValue in~ ("Microsoft.Web/sites/basicPublishingCredentialsPolicies/write", "Microsoft.Web/sites/slots/basicPublishingCredentialsPolicies/write")
        | extend ReqBody = parse_json(tostring(parse_json(Properties).requestbody))
        | extend BasicAuthAllow = tobool(ReqBody.properties.allow)
        | where BasicAuthAllow == true
        | project TimeGenerated, Caller, CallerIpAddress, ResourceId = tolower(_ResourceId), BasicAuthAllow
      KQL
    }

    "pq-03a-non-cicd-app-deploy" = {
      display_name         = "FDAI PQ-03a: Non-CI/CD App Service Deployment (ZipDeploy/Kudu/FTP/VFS)"
      description          = "Alerts when a non-CI/CD caller deploys code via AppServiceAuditLogs (OneDeploy/ZipDeploy/Kudu/FTP/WebDeploy) or ARM extension/sourcecontrol writes."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let ciCallers = ${local.cicd_dynamic_list};
        union isfuzzy=true
        (
          AppServiceAuditLogs
          | where TimeGenerated > ago(15m)
          | where Protocol in~ ("OneDeploy", "ZipDeploy", "Kudu", "FTP", "WebDeploy")
          | extend CallerLower = tolower(User)
          | where CallerLower !in (ciCallers)
          | project TimeGenerated, ResourceId = tolower(_ResourceId), Caller = CallerLower, Method = Protocol
        ),
        (
          AzureActivity
          | where TimeGenerated > ago(15m)
          | where ActivityStatusValue in~ ("Success", "Succeeded")
          | where OperationNameValue in~ (
              "Microsoft.Web/sites/extensions/write",
              "Microsoft.Web/sites/sourcecontrols/write"
            )
          | extend CallerLower = tolower(Caller)
          | where CallerLower !in (ciCallers)
          | project TimeGenerated, ResourceId = tolower(_ResourceId), Caller = CallerLower, Method = OperationNameValue
        )
      KQL
    }

    "al-12-elevate-access-audit" = {
      display_name         = "FDAI AL-12: Global Admin Root Privilege Elevation (elevateAccess / Entra AuditLogs)"
      description          = "Detects tenant-root Microsoft.Authorization/elevateAccess/action via Entra Directory AuditLogs (which is logged at root / rather than subscription Activity Log) and AzureActivity (P4-08)."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        union isfuzzy=true
        (
          AuditLogs
          | where TimeGenerated > ago(15m)
          | where Result =~ "success"
          | where OperationName in~ ("ElevateAccess", "Assigns the caller to User Access Administrator role")
              or OperationName has "ElevateAccess"
          | project TimeGenerated, Source = "EntraAuditLogs", Actor = coalesce(tostring(InitiatedBy.user.userPrincipalName), tostring(InitiatedBy.app.displayName), "unknown"), OperationName
        ),
        (
          AzureActivity
          | where TimeGenerated > ago(15m)
          | where ActivityStatusValue in~ ("Success", "Succeeded")
          | where OperationNameValue =~ "Microsoft.Authorization/elevateAccess/action"
          | project TimeGenerated, Source = "AzureActivity", Actor = Caller, OperationName = OperationNameValue
        )
      KQL
    }

    "al-recon-failed-high-risk" = {
      display_name         = "FDAI AL-Recon: Repeated Failed/Denied High-Risk ARM Reconnaissance"
      description          = "Detects >=3 Failed or Denied calls within 10m to high-risk key/credential/app-settings/RunCommand/elevateAccess/diagnostic operations."
      severity             = 2
      evaluation_frequency = "PT5M"
      window_duration      = "PT10M"
      action_group_id      = var.medium_action_group_id
      query                = <<-KQL
        AzureActivity
        | where TimeGenerated > ago(10m)
        | where ActivityStatusValue in~ ("Failed", "Failure", "Denied")
        | where OperationNameValue has_any (
            "publishxml",
            "listpublishingcredentials",
            "host/listkeys",
            "host/default/listkeys",
            "config/list",
            "runCommand",
            "elevateAccess",
            "diagnosticSettings",
            "listKeys",
            "regenerateKey",
            "listAccountSas",
            "listServiceSas"
          )
        | summarize FailedAttempts = count(), DistinctResources = dcount(_ResourceId) by CallerLower = tolower(Caller), OperationNameValue, CallerIpAddress
        | where FailedAttempts >= ${var.failed_recon_threshold_10m}
      KQL
    }

    "ex-01-entra-signin-anomaly" = {
      display_name         = "FDAI EX-01: Entra Sign-In Anomaly (Interactive/Non-Interactive & Identity Protection P2)"
      description          = "Detects multi-country/multi-IP bursts, brute-force fail-then-success (filtering benign MFA/device prompts), and active Identity Protection risk events."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT30M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let benignCodes = dynamic(["0", "50155", "70044", "50140", "50074", "50076", "50079", "50125"]);
        union isfuzzy=true
        (
          SigninLogs
          | where TimeGenerated > ago(30m)
          | where isnotempty(UserPrincipalName)
          | summarize
              DistinctCountries = dcountif(tostring(parse_json(tostring(LocationDetails)).countryOrRegion), isnotempty(tostring(parse_json(tostring(LocationDetails)).countryOrRegion))),
              DistinctIPs = dcountif(IPAddress, isnotempty(IPAddress)),
              FailCount = countif(ResultType !in (benignCodes)),
              SuccessCount = countif(ResultType == "0"),
              RiskHits = countif(RiskLevelDuringSignIn in~ ("high", "medium") or tostring(RiskEventTypes_V2) has_any ("impossibleTravel", "unfamiliarFeatures", "leakedCredentials", "anonymousIPAddress"))
            by UserPrincipalName
          | where (DistinctCountries >= 2 and SuccessCount >= 1)
              or (DistinctIPs >= 4 and SuccessCount >= 1)
              or (FailCount >= 5 and SuccessCount >= 1)
              or RiskHits >= 1
          | project Actor = UserPrincipalName, Signal = "InteractiveSignInAnomaly", DistinctCountries, DistinctIPs, FailCount, RiskHits
        ),
        (
          AADNonInteractiveUserSignInLogs
          | where TimeGenerated > ago(30m)
          | where isnotempty(UserPrincipalName)
          | summarize
              DistinctCountries = dcountif(tostring(parse_json(tostring(LocationDetails)).countryOrRegion), isnotempty(tostring(parse_json(tostring(LocationDetails)).countryOrRegion))),
              DistinctIPs = dcountif(IPAddress, isnotempty(IPAddress)),
              FailCount = countif(ResultType !in (benignCodes)),
              SuccessCount = countif(ResultType == "0"),
              RiskHits = countif(RiskLevelDuringSignIn in~ ("high", "medium") or tostring(RiskEventTypes_V2) has_any ("impossibleTravel", "unfamiliarFeatures", "leakedCredentials", "anonymousIPAddress"))
            by UserPrincipalName
          | where (DistinctCountries >= 2 and SuccessCount >= 1)
              or (DistinctIPs >= 6 and SuccessCount >= 1)
              or RiskHits >= 1
          | project Actor = UserPrincipalName, Signal = "NonInteractiveSignInAnomaly", DistinctCountries, DistinctIPs, FailCount, RiskHits
        ),
        (
          AADUserRiskEvents
          | where TimeGenerated > ago(30m)
          | where RiskState !in~ ("dismissed", "remediated")
          | where RiskLevel in~ ("high", "medium") or RiskEventType in~ ("impossibleTravel", "unfamiliarFeatures", "leakedCredentials", "anonymousIPAddress", "maliciousIPAddress")
          | project Actor = UserPrincipalName, Signal = strcat("IdentityProtection:", RiskEventType), DistinctCountries = 0, DistinctIPs = 1, FailCount = 0, RiskHits = 1
        )
      KQL
    }

    "ex-02-no-mfa-single-factor-signin" = {
      display_name         = "FDAI EX-02: Single-Factor Sign-In Without MFA, Break-Glass Login, or CA Tamper"
      description          = "Alerts on successful interactive single-factor sign-ins, any emergency Break-Glass sign-in attempt, and Conditional Access policy modifications/deletions."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let breakGlass = ${local.break_glass_dynamic_list};
        union isfuzzy=true
        (
          SigninLogs
          | where TimeGenerated > ago(15m)
          | where isnotempty(UserPrincipalName)
          | extend UpnLower = tolower(UserPrincipalName)
          | where UpnLower in (breakGlass)
              or (ResultType == "0" and AuthenticationRequirement =~ "singleFactorAuthentication" and AppDisplayName !in~ ("Windows Sign In", "Microsoft Authentication Broker", "Device Registration Service"))
          | extend AlertKind = case(UpnLower !in (breakGlass), "SingleFactorWithoutMFA", ResultType == "0", "BreakGlassLogin", "BreakGlassFailedAttempt")
          | project TimeGenerated, Actor = UserPrincipalName, IPAddress, Target = AppDisplayName, AlertKind
        ),
        (
          AuditLogs
          | where TimeGenerated > ago(15m)
          | where Result =~ "success"
          | where OperationName has_any ("Update conditional access policy", "Delete conditional access policy")
          | project TimeGenerated, Actor = coalesce(tostring(InitiatedBy.user.userPrincipalName), tostring(InitiatedBy.app.displayName), "unknown"), IPAddress = coalesce(tostring(InitiatedBy.user.ipAddress), tostring(InitiatedBy.app.ipAddress), ""), Target = tostring(TargetResources[0].displayName), AlertKind = OperationName
        )
      KQL
    }

    "ex-03-listkeys-rbac-correlation" = {
      display_name              = "FDAI EX-03: Correlated ListKeys Enumeration / 1-Hop & 2-Hop Post-RBAC Key Harvest / New IP"
      description               = "Correlates repeated listKeys/SAS calls within 10m, trailing 48h new caller IPs (Azure Monitor P2D limit; 14d runs in FDAI observer), or prior roleAssignments/write (1-hop caller OR 2-hop target principal) within 60m."
      severity                  = 1
      evaluation_frequency      = "PT5M"
      window_duration           = "PT1H"
      query_time_range_override = "P2D"
      action_group_id           = var.critical_action_group_id
      query                     = <<-KQL
        let keyCallers = ${local.key_caller_list};
        let baselineIps = AzureActivity
          | where TimeGenerated between (ago(48h) .. ago(10m))
          | where ActivityStatusValue in~ ("Success", "Succeeded") and isnotempty(CallerIpAddress)
          | summarize KnownIPs = make_set(CallerIpAddress) by CallerLower = tolower(Caller);
        let recentRbacRaw = AzureActivity
          | where TimeGenerated > ago(1h)
          | where OperationNameValue =~ "Microsoft.Authorization/roleAssignments/write"
          | where ActivityStatusValue in~ ("Success", "Succeeded")
          | extend ReqBody = parse_json(tostring(parse_json(Properties).requestbody))
          | extend TargetPrincipal = tolower(tostring(ReqBody.properties.principalId)), CallerLower = tolower(Caller);
        let recentRbacPrincipals = union
          (recentRbacRaw | project PrincipalKey = CallerLower, RbacTime = TimeGenerated, Hop = "1-hop"),
          (recentRbacRaw | where isnotempty(TargetPrincipal) | project PrincipalKey = TargetPrincipal, RbacTime = TimeGenerated, Hop = "2-hop")
          | summarize RbacTime = max(RbacTime), Hops = make_set(Hop) by PrincipalKey;
        AzureActivity
        | where TimeGenerated > ago(10m)
        | where ActivityStatusValue in~ ("Success", "Succeeded")
        | where OperationNameValue has_any ("listKeys", "listpublishingcredentials", "host/listkeys", "host/default/listkeys", "regenerateKey", "listAccountSas", "listServiceSas")
        | extend CallerLower = tolower(Caller), CallerOid = tolower(tostring(parse_json(Claims)["http://schemas.microsoft.com/identity/claims/objectidentifier"]))
        | summarize KeyCalls10m = count(), ObservedIPs = make_set(CallerIpAddress), AnyOid = any(CallerOid) by CallerLower
        | join kind=leftouter recentRbacPrincipals on $left.CallerLower == $right.PrincipalKey
        | join kind=leftouter (recentRbacPrincipals | project OidKey = PrincipalKey, RbacTimeOid = RbacTime) on $left.AnyOid == $right.OidKey
        | join kind=leftouter baselineIps on CallerLower
        | extend SafeObservedIPs = iff(array_length(ObservedIPs) == 0, dynamic([""]), ObservedIPs)
        | mv-apply ip = SafeObservedIPs to typeof(string) on (
            summarize NewIpCount = countif(isnotempty(ip) and array_length(KnownIPs) > 0 and not(set_has_element(KnownIPs, ip)))
          )
        | where isnotempty(RbacTime) or isnotempty(RbacTimeOid) or (CallerLower !in (keyCallers) and AnyOid !in (keyCallers) and (KeyCalls10m >= 3 or NewIpCount >= 1))
      KQL
    }

    "ex-04-egress-unapproved-or-high-volume" = {
      display_name         = "FDAI EX-04: Outbound Internet Egress Anomaly (Firewall, VNet Flow Logs, DNS & NAT)"
      description          = "Detects outbound Azure Firewall/DNS traffic to non-allowlisted domains, non-allowlisted external IPs in pipe-split NTANetAnalytics, and high-volume external transfers."
      severity             = 2
      evaluation_frequency = "PT15M"
      window_duration      = "PT15M"
      action_group_id      = var.medium_action_group_id
      query                = <<-KQL
        let allowedDomains = ${local.egress_allow_list};
        let safeAllowedDomains = iff(array_length(allowedDomains) == 0, dynamic([""]), allowedDomains);
        let allowedCidrs = ${local.egress_cidr_allow_list};
        union isfuzzy=true
        (
          AZFWApplicationRule
          | where TimeGenerated > ago(15m)
          | where Action =~ "Allow"
          | extend FqdnLower = tolower(Fqdn)
          | where isnotempty(FqdnLower)
          | mv-apply d = safeAllowedDomains to typeof(string) on (
              summarize Matched = countif(isnotempty(d) and (FqdnLower == d or FqdnLower endswith strcat(".", d)))
            )
          | where Matched == 0
          | summarize EventCount = count(), TotalBytes = tolong(0) by Source = "AzureFirewall", Dest = FqdnLower, SourceIp
        ),
        (
          AZFWDnsQuery
          | where TimeGenerated > ago(15m)
          | extend FqdnLower = tolower(trim_end(".", QueryName))
          | where isnotempty(FqdnLower)
          | mv-apply d = safeAllowedDomains to typeof(string) on (
              summarize Matched = countif(isnotempty(d) and (FqdnLower == d or FqdnLower endswith strcat(".", d)))
            )
          | where Matched == 0
          | summarize EventCount = count(), TotalBytes = tolong(0) by Source = "AzureFirewallDNS", Dest = FqdnLower, SourceIp
          | where EventCount >= 10
        ),
        (
          AzureDiagnostics
          | where TimeGenerated > ago(15m)
          | where Category in~ ("AzureFirewallApplicationRule", "AzureFirewallDnsProxy")
          | extend MsgText = tostring(column_ifexists("msg_s", ""))
          | where MsgText has "Allow" or Category =~ "AzureFirewallDnsProxy"
          | extend FqdnLower = tolower(coalesce(extract(@"to\s+([a-zA-Z0-9\.\-]+):", 1, MsgText), extract(@"Request:\s+([a-zA-Z0-9\.\-]+)\.", 1, MsgText)))
          | where isnotempty(FqdnLower)
          | mv-apply d = safeAllowedDomains to typeof(string) on (
              summarize Matched = countif(isnotempty(d) and (FqdnLower == d or FqdnLower endswith strcat(".", d)))
            )
          | where Matched == 0
          | summarize EventCount = count(), TotalBytes = tolong(0) by Source = "AzureFirewallLegacyDiag", Dest = FqdnLower, SourceIp = ""
        ),
        (
          NTANetAnalytics
          | where TimeGenerated > ago(15m)
          | where FlowDirection =~ "O" and FlowType in~ ("ExternalPublic", "MaliciousFlow")
          | extend RawDest = coalesce(tostring(column_ifexists("DestPublicIps", "")), tostring(column_ifexists("DestPublicIps_s", "")), tostring(column_ifexists("DestIp", "")))
          | mv-expand RawEntry = split(RawDest, " ") to typeof(string)
          | extend DestIp = tostring(split(trim(" ", RawEntry), "|")[0])
          | where isnotempty(DestIp) and isnotempty(parse_ipv4(DestIp))
          | extend IsAllowedIp = ipv4_is_in_any_range(DestIp, allowedCidrs)
          | summarize EventCount = count(), TotalBytes = sum(BytesSrcToDest) by Source = "VNetFlowLog", Dest = DestIp, SourceIp = SrcIp, IsAllowedIp
          | where not(IsAllowedIp) or TotalBytes >= ${var.egress_high_volume_bytes}
        ),
        (
          AzureMetrics
          | where TimeGenerated > ago(15m)
          | where ResourceProvider =~ "MICROSOFT.NETWORK" and MetricName =~ "ByteCount" and tolower(_ResourceId) contains "/natgateways/"
          | summarize EventCount = count(), TotalBytes = tolong(sum(Total)) by Source = "NatGateway", Dest = _ResourceId, SourceIp = ""
          | where TotalBytes >= ${var.egress_high_volume_bytes}
        )
      KQL
    }

    "ex-07-sp-credential-owner-consent" = {
      display_name         = "FDAI EX-07: Service Principal Credential, OIDC Federation, Owner, or Consent Change"
      description          = "Alerts on Entra Directory Audit events adding credentials, Federated Identity Credentials (OIDC), owners, delegated permission grants, or app consent."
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
            "Certificates and secrets management",
            "Add federated identity credential",
            "Update federated identity credential",
            "Add owner to service principal",
            "Add owner to application",
            "Consent to application",
            "Add delegated permission grant",
            "Add app role assignment"
          )
        | where not(OperationName has "Add app role assignment" and (OperationName has "to user" or OperationName has "to group"))
        // The same record is written for every new application, also without any key.
        | where not(OperationName has "Certificates and secrets management" and tostring(TargetResources) has "KeyDescription" and tostring(TargetResources) !contains "KeyIdentifier")
      KQL
    }

    "ex-08-sp-signin-non-baseline-ip" = {
      display_name              = "FDAI EX-08: Service Principal & Managed Identity Sign-In From Non-Baseline IP"
      description               = "Detects Service Principal or Managed Identity sign-ins from IPs absent from the trailing 48h baseline (Azure Monitor P2D limit; 14d baseline runs in FDAI observer/Sentinel), plus new non-MI SP sign-ins from external IPv4/IPv6 addresses."
      severity                  = 2
      evaluation_frequency      = "PT15M"
      window_duration           = "PT15M"
      query_time_range_override = "P2D"
      action_group_id           = var.medium_action_group_id
      query                     = <<-KQL
        let internalCidrs = ${local.azure_internal_cidr_list};
        let allSpLogs = union isfuzzy=true
          (AADServicePrincipalSignInLogs | extend IsMI = false),
          (AADManagedIdentitySignInLogs | extend IsMI = true)
          | extend IsFederated = isnotempty(tostring(column_ifexists("FederatedCredentialId", "")));
        let baseline = allSpLogs
          | where TimeGenerated between (ago(48h) .. ago(15m))
          | where ResultType == "0" and isnotempty(IPAddress)
          | summarize BaselineHits = count(), KnownIPs = make_set(IPAddress) by ServicePrincipalId;
        allSpLogs
        | where TimeGenerated > ago(15m)
        | where ResultType == "0" and isnotempty(IPAddress)
        | join kind=leftouter baseline on ServicePrincipalId
        | extend IpLower = tolower(IPAddress)
        | extend IsExternalWarmupIp = (isnotempty(parse_ipv4(IPAddress)) and not(ipv4_is_in_any_range(IPAddress, internalCidrs)))
            or (isempty(parse_ipv4(IPAddress)) and IpLower != "::1" and not(IpLower startswith "fc") and not(IpLower startswith "fd") and not(IpLower startswith "fe80:"))
        | where (coalesce(BaselineHits, 0) >= 1 and not(set_has_element(KnownIPs, IPAddress))
                and not(IsFederated and array_length(KnownIPs) >= 5))
            or (coalesce(BaselineHits, 0) == 0 and not(IsMI) and not(IsFederated) and IsExternalWarmupIp)
      KQL
    }

    "ex-09-kv-secret-new-caller-or-burst" = {
      display_name              = "FDAI EX-09: Key Vault Secret/Key/Cert Access Anomaly (New Caller or Mass Read)"
      description               = "Alerts when a first-seen caller (vs 48h baseline within Azure Monitor P2D limit; 14d runs in FDAI observer) accesses Key Vault secrets/keys/certificates/backups or exceeds the mass read threshold."
      severity                  = 2
      evaluation_frequency      = "PT5M"
      window_duration           = "PT15M"
      query_time_range_override = "P2D"
      action_group_id           = var.medium_action_group_id
      query                     = <<-KQL
        let allowedKvOids = ${local.kv_allow_oid_list};
        let kvOps = dynamic(["SecretGet", "SecretList", "KeySign", "KeyDecrypt", "KeyGet", "KeyList", "CertificateGet", "CertificateList", "SecretBackup", "KeyBackup"]);
        let kvReads = union isfuzzy=true
          (AzureDiagnostics
            | where TimeGenerated > ago(48h)
            | where ResourceProvider =~ "MICROSOFT.KEYVAULT" and OperationName in (kvOps)
            | extend OidV2 = tostring(column_ifexists("identity_claim_oid_g", "")),
                     OidV1 = tostring(column_ifexists("identity_claim_http_schemas_microsoft_com_identity_claims_objectidentifier_g", "")),
                     AppId = tostring(column_ifexists("identity_claim_appid_g", "")),
                     Upn = tostring(column_ifexists("identity_claim_upn_s", "")),
                     CallerIp = tostring(column_ifexists("CallerIPAddress", ""))
            | project TimeGenerated, _ResourceId, OperationName, CallerIp, CallerOid = tolower(coalesce(OidV2, OidV1, AppId, Upn, CallerIp))),
          (AZKVAuditLogs
            | where TimeGenerated > ago(48h)
            | where OperationName in (kvOps)
            | extend Claim = parse_json(tostring(Identity)).claim, CallerIp = CallerIpAddress
            | extend OidV2 = coalesce(tostring(Claim.oid), tostring(Claim["http://schemas.microsoft.com/identity/claims/objectidentifier"])),
                     AppId = tostring(Claim.appid),
                     Upn = coalesce(tostring(Claim.upn), tostring(Claim["http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn"]))
            | project TimeGenerated, _ResourceId, OperationName, CallerIp, CallerOid = tolower(coalesce(OidV2, AppId, Upn, CallerIp)));
        let baselineCallers = kvReads
          | where TimeGenerated < ago(15m)
          | where isnotempty(CallerOid)
          | summarize KnownCallers = make_set(CallerOid) by _ResourceId;
        kvReads
        | where TimeGenerated > ago(15m)
        | where isnotempty(CallerOid)
        | summarize ReadCount = count(), Operations = make_set(OperationName) by _ResourceId, CallerOid, CallerIp
        | join kind=leftouter baselineCallers on _ResourceId
        | where ReadCount >= ${var.kv_mass_secret_read_threshold}
            or (CallerOid !in (allowedKvOids) and array_length(KnownCallers) > 0 and not(set_has_element(KnownCallers, CallerOid)))
      KQL
    }

    "ex-10-aoai-error-burst-and-new-ip" = {
      display_name              = "FDAI EX-10: Azure OpenAI 401/429 Burst, New Caller IP, or New PE Identity"
      description               = "Detects Azure OpenAI diagnostic HTTP 401/429 error spikes or requests from a non-baseline caller IP or caller OID (48h Azure Monitor P2D limit; 14d runs in FDAI observer)."
      severity                  = 1
      evaluation_frequency      = "PT5M"
      window_duration           = "PT15M"
      query_time_range_override = "P2D"
      action_group_id           = var.critical_action_group_id
      query                     = <<-KQL
        let baseline = AzureDiagnostics
          | where TimeGenerated between (ago(48h) .. ago(15m))
          | where ResourceProvider =~ "MICROSOFT.COGNITIVESERVICES"
          | extend CallerIp = tostring(column_ifexists("CallerIPAddress", "")),
                   OidV2 = tostring(column_ifexists("identity_claim_oid_g", "")),
                   OidV1 = tostring(column_ifexists("identity_claim_http_schemas_microsoft_com_identity_claims_objectidentifier_g", ""))
          | extend CallerOid = tolower(coalesce(tostring(parse_json(tostring(column_ifexists("properties_s", ""))).objectId), OidV2, OidV1))
          | summarize
              KnownIPs = make_set_if(CallerIp, isnotempty(CallerIp)),
              KnownOids = make_set_if(CallerOid, isnotempty(CallerOid))
            by _ResourceId;
        AzureDiagnostics
        | where TimeGenerated > ago(15m)
        | where ResourceProvider =~ "MICROSOFT.COGNITIVESERVICES"
        | extend CallerIp = tostring(column_ifexists("CallerIPAddress", "")),
                 OidV2 = tostring(column_ifexists("identity_claim_oid_g", "")),
                 OidV1 = tostring(column_ifexists("identity_claim_http_schemas_microsoft_com_identity_claims_objectidentifier_g", "")),
                 ResSig = tostring(column_ifexists("ResultSignature", "")),
                 ResType = tostring(column_ifexists("ResultType", ""))
        | extend CallerOid = tolower(coalesce(tostring(parse_json(tostring(column_ifexists("properties_s", ""))).objectId), OidV2, OidV1))
        | summarize
            Err401 = countif(ResSig == "401" or ResType == "401"),
            Err429 = countif(ResSig == "429" or ResType == "429"),
            TotalReq = count()
          by _ResourceId, CallerIp, CallerOid
        | join kind=leftouter baseline on _ResourceId
        | where (Err401 + Err429) >= ${var.aoai_error_burst_threshold}
            or (CallerIp !in ("", "0.0.0.0", "::") and array_length(KnownIPs) > 0 and not(set_has_element(KnownIPs, CallerIp)))
            or (isnotempty(CallerOid) and array_length(KnownOids) > 0 and not(set_has_element(KnownOids, CallerOid)))
      KQL
    }

    "ex-11-defender-high-medium-alerts" = {
      display_name         = "FDAI EX-11: Microsoft Defender for Cloud High/Medium Security Alerts"
      description          = "Routes High and Medium Microsoft Defender for Cloud SecurityAlert records (exported via Continuous Export) to real-time Teams + SMS channels (BUG-11)."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        // SecurityAlert only exists once Defender Continuous Export (or Sentinel) has written to the
        // workspace; the empty typed datatable keeps the rule compilable (SEM0100) until then.
        union isfuzzy=true
          SecurityAlert,
          (datatable(TimeGenerated:datetime, AlertName:string, AlertSeverity:string, Status:string, ProviderName:string, CompromisedEntity:string)[])
        | where TimeGenerated > ago(15m)
        | where AlertSeverity in~ ("High", "Medium")
        | where Status !in~ ("Dismissed", "Resolved")
        | summarize AlertCount = count(), LatestTime = max(TimeGenerated) by AlertName, AlertSeverity, ProviderName, CompromisedEntity
      KQL
    }

    # ex-12: every delete counts in each of the ten 1-minute window starts that cover it, so a burst
    # is found wherever it starts. PT30M tolerates late AzureActivity ingestion.
    "ex-12-mass-resource-deletion" = {
      display_name         = "FDAI EX-12: Mass Resource Deletion by One Caller"
      description          = "Alerts when one caller successfully deletes ${var.mass_delete_threshold_10m} or more distinct resources within a rolling 10 minutes."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT30M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        AzureActivity
        | where TimeGenerated > ago(30m)
        | where OperationNameValue endswith "/delete"
        | where ActivityStatusValue in~ ("Success", "Succeeded")
        | extend CallerLower = tolower(Caller), ResLower = tolower(_ResourceId)
        | where isnotempty(CallerLower) and isnotempty(ResLower)
        | extend EventMinute = bin(TimeGenerated, 1m)
        | mv-expand WindowStart = range(EventMinute - 9m, EventMinute, 1m) to typeof(datetime)
        | summarize DeletedResources = make_set(ResLower, 1000) by CallerLower, WindowStart
        | extend DeletedCount = array_length(DeletedResources)
        | where DeletedCount >= ${var.mass_delete_threshold_10m}
        | summarize MaxDeleted10m = max(DeletedCount), FirstWindow = min(WindowStart) by CallerLower
      KQL
    }

    # ex-13: an assignment whose record names no role is left to the FDAI observer (abstained there).
    "ex-13-entra-privileged-role-assigned" = {
      display_name         = "FDAI EX-13: Entra Privileged Directory Role Assigned"
      description          = "Alerts on Entra AuditLogs records that assign (active, eligible, or scoped) a privileged directory role. PIM activations and requests are excluded."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        let privilegedRoles = ${local.privileged_directory_role_list};
        AuditLogs
        | where TimeGenerated > ago(15m)
        | where Result =~ "success"
        | where OperationName contains "add member to role"
            or OperationName contains "add eligible member to role"
            or OperationName contains "add scoped member to role"
        | where OperationName !contains "remove" and OperationName !contains "requested" and OperationName !contains "PIM activation"
        | where tostring(TargetResources) has_any (privilegedRoles)
      KQL
    }

    # ex-14: self-service "User registered security info" never matches.
    "ex-14-admin-registered-mfa-or-tap" = {
      display_name         = "FDAI EX-14: MFA Method or Temporary Access Pass Registered by an Admin"
      description          = "Alerts when an administrator registers or updates security info for another account, or issues a Temporary Access Pass."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        AuditLogs
        | where TimeGenerated > ago(15m)
        | where Result =~ "success"
        | where OperationName contains "admin registered security info" or OperationName contains "admin updated security info"
        | extend ActorId = tolower(coalesce(tostring(InitiatedBy.user.id), tostring(InitiatedBy.app.servicePrincipalId), tostring(InitiatedBy.app.appId)))
        | extend TargetId = tolower(tostring(TargetResources[0].id))
        | where ResultReason contains "temporary access pass"
            or (isnotempty(ActorId) and isnotempty(TargetId) and ActorId != TargetId)
      KQL
    }

    "ex-15-federation-or-cross-tenant-trust" = {
      display_name         = "FDAI EX-15: Domain Federation or Cross-Tenant Trust Changed"
      description          = "Alerts on successful Entra changes to domain authentication, domain federation, cross-tenant access, or cross-tenant synchronization."
      severity             = 1
      evaluation_frequency = "PT5M"
      window_duration      = "PT15M"
      action_group_id      = var.critical_action_group_id
      query                = <<-KQL
        AuditLogs
        | where TimeGenerated > ago(15m)
        | where Result =~ "success"
        | where OperationName contains "set domain authentication"
            or OperationName contains "set federation settings on domain"
            or OperationName contains "cross-tenant access setting"
            or OperationName contains "cross-tenant access policy"
            or OperationName contains "cross-tenant synchronization"
      KQL
    }
  }
}

# Multi-workspace coverage: one full rule set per Log Analytics workspace (read in place).
#
# Verified Azure limits (https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits,
# https://learn.microsoft.com/azure/azure-monitor/logs/cross-workspace-query, checked 2026-12):
#   - Log search alert rules: 5,000 active rules per subscription; 1,000 active rules per resource.
#   - Log alert rule properties: combined size <= 64 KB; query results <= 20 MB.
#   - Cross-resource query: <= 100 workspaces per query; workspace() references must be explicit
#     (not parameterized) and are access-validated at rule creation time.
# One cross-workspace rule would page nothing when any single workspace becomes unreadable, grows the
# already-large KQL toward the 64 KB property limit, and shares the 20 MB result ceiling. Per-workspace
# rule sets isolate failures and keep each query unchanged: 22 x (1 + 64) = 1,430 rules worst case,
# well below 5,000 per subscription and 1,000 per workspace.
#
# The primary workspace keeps the original for_each keys (rule key only), so existing deployments
# keep their resource addresses and names; no moved block is needed and nothing is recreated.
# Additional workspaces use "<workspace_key>/<rule_key>" keys.
locals {
  primary_rule_instances = {
    for rule_key, rule in local.scheduled_queries : rule_key => {
      rule_key      = rule_key
      workspace_key = "primary"
      workspace_id  = var.log_analytics_workspace_id
      name          = "${var.name_prefix}-${rule_key}"
      display_name  = rule.display_name
    }
  }

  additional_rule_instances = {
    for pair in setproduct(sort(keys(var.log_analytics_workspaces)), sort(keys(local.scheduled_queries))) :
    "${pair[0]}/${pair[1]}" => {
      rule_key      = pair[1]
      workspace_key = pair[0]
      workspace_id  = var.log_analytics_workspaces[pair[0]]
      name          = "${var.name_prefix}-${pair[0]}-${pair[1]}"
      display_name  = "${local.scheduled_queries[pair[1]].display_name} [${pair[0]}]"
    }
  }

  scheduled_rule_instances = merge(local.primary_rule_instances, local.additional_rule_instances)
}

# A stateful rule stays silent until its alert resolves. Without a split, a second person's action on
# another resource in that time pages nobody. Each rule therefore splits by who, what, and detail:
# every new combination is its own alert, and only a repeat of the same combination is coalesced.
# "-" marks a column that does not apply. FDAI reads these names from the webhook payload.
locals {
  split_none          = "\"-\""
  audit_log_actor     = "tolower(coalesce(tostring(InitiatedBy.user.userPrincipalName), tostring(InitiatedBy.app.displayName), tostring(InitiatedBy.app.servicePrincipalId)))"
  audit_log_target    = "tolower(coalesce(tostring(TargetResources[0].userPrincipalName), tostring(TargetResources[0].displayName), tostring(TargetResources[0].id)))"
  audit_log_detail    = "tolower(OperationName)"
  alert_split_columns = ["FdaiActor", "FdaiTarget", "FdaiDetail"]
  alert_split_by_rule = {
    "pq-01a-stopped-app-traffic"             = { actor = local.split_none, target = "ResourceId", detail = local.split_none }
    "pq-01b-offhours-kst-3x-spike"           = { actor = local.split_none, target = "tolower(_ResourceId)", detail = local.split_none }
    "pq-02-config-network-slot-drift"        = { actor = "CallerLower", target = "ResLower", detail = "tolower(OperationNameValue)" }
    "pq-02b-cicd-config-network-slot-drift"  = { actor = "CallerLower", target = "ResLower", detail = "tolower(OperationNameValue)" }
    "al-17-defender-free-downgrade"          = { actor = "tolower(Caller)", target = "ResourceId", detail = local.split_none }
    "al-18-basic-auth-allow-true"            = { actor = "tolower(Caller)", target = "ResourceId", detail = local.split_none }
    "pq-03a-non-cicd-app-deploy"             = { actor = "Caller", target = "ResourceId", detail = local.split_none }
    "al-12-elevate-access-audit"             = { actor = "tolower(Actor)", target = local.split_none, detail = local.split_none }
    "al-recon-failed-high-risk"              = { actor = "CallerLower", target = local.split_none, detail = "tolower(OperationNameValue)" }
    "ex-01-entra-signin-anomaly"             = { actor = "tolower(Actor)", target = local.split_none, detail = "Signal" }
    "ex-02-no-mfa-single-factor-signin"      = { actor = "tolower(Actor)", target = "Target", detail = "AlertKind" }
    "ex-03-listkeys-rbac-correlation"        = { actor = "CallerLower", target = local.split_none, detail = local.split_none }
    "ex-04-egress-unapproved-or-high-volume" = { actor = "SourceIp", target = "iff(Source == \"NatGateway\", tolower(Dest), Source)", detail = local.split_none }
    "ex-07-sp-credential-owner-consent"      = { actor = local.audit_log_actor, target = local.audit_log_target, detail = local.audit_log_detail }
    "ex-08-sp-signin-non-baseline-ip"        = { actor = "ServicePrincipalId", target = local.split_none, detail = "IpLower" }
    "ex-09-kv-secret-new-caller-or-burst"    = { actor = "CallerOid", target = "tolower(_ResourceId)", detail = local.split_none }
    "ex-10-aoai-error-burst-and-new-ip"      = { actor = "coalesce(CallerOid, CallerIp)", target = "tolower(_ResourceId)", detail = "CallerIp" }
    "ex-11-defender-high-medium-alerts"      = { actor = local.split_none, target = "CompromisedEntity", detail = "AlertName" }
    "ex-12-mass-resource-deletion"           = { actor = "CallerLower", target = local.split_none, detail = local.split_none }
    "ex-13-entra-privileged-role-assigned"   = { actor = local.audit_log_actor, target = local.audit_log_target, detail = local.audit_log_detail }
    "ex-14-admin-registered-mfa-or-tap"      = { actor = "ActorId", target = "TargetId", detail = local.audit_log_detail }
    "ex-15-federation-or-cross-tenant-trust" = { actor = local.audit_log_actor, target = local.audit_log_target, detail = local.audit_log_detail }
  }

  split_queries = {
    for rule_key, rule in local.scheduled_queries : rule_key => join("\n", [
      trimspace(rule.query),
      "| extend FdaiActor = tostring(${local.alert_split_by_rule[rule_key].actor}), FdaiTarget = tostring(${local.alert_split_by_rule[rule_key].target}), FdaiDetail = tostring(${local.alert_split_by_rule[rule_key].detail})",
      "| extend FdaiActor = iff(isempty(FdaiActor), \"-\", FdaiActor), FdaiTarget = iff(isempty(FdaiTarget), \"-\", FdaiTarget), FdaiDetail = iff(isempty(FdaiDetail), \"-\", FdaiDetail)",
    ])
  }
}

resource "azurerm_monitor_scheduled_query_rules_alert_v2" "mandatory" {
  for_each = local.scheduled_rule_instances

  name                      = each.value.name
  resource_group_name       = var.resource_group_name
  location                  = var.location
  evaluation_frequency      = local.scheduled_queries[each.value.rule_key].evaluation_frequency
  window_duration           = local.scheduled_queries[each.value.rule_key].window_duration
  query_time_range_override = try(local.scheduled_queries[each.value.rule_key].query_time_range_override, null)
  scopes                    = [each.value.workspace_id]
  severity                  = local.scheduled_queries[each.value.rule_key].severity
  display_name              = each.value.display_name
  description               = local.scheduled_queries[each.value.rule_key].description
  enabled                   = var.enabled
  auto_mitigation_enabled   = true
  skip_query_validation     = true

  criteria {
    query                   = local.split_queries[each.value.rule_key]
    time_aggregation_method = "Count"
    operator                = "GreaterThan"
    threshold               = 0

    dynamic "dimension" {
      for_each = local.alert_split_columns
      content {
        name     = dimension.value
        operator = "Include"
        values   = ["*"]
      }
    }

    failing_periods {
      minimum_failing_periods_to_trigger_alert = 1
      number_of_evaluation_periods             = 1
    }
  }

  action {
    action_groups = distinct(concat([local.scheduled_queries[each.value.rule_key].action_group_id], var.additional_action_group_ids))
  }

  # Primary tags stay byte-identical to the single-workspace layout; only additional
  # workspaces gain the fdai_workspace_key tag.
  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = each.value.rule_key
    }, each.value.workspace_key == "primary" ? {} : {
    fdai_workspace_key = each.value.workspace_key
  })
}

# Section 3 #10: Dynamic-threshold AOAI ProcessedPromptTokens, GeneratedTokens, and AzureOpenAIRequests metric alerts.
resource "azurerm_monitor_metric_alert" "aoai_dynamic_tokens" {
  for_each = var.aoai_resource_ids

  name                = "${var.name_prefix}-ex-10-aoai-tokens-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-10 [High]: Dynamic-threshold spike in Azure OpenAI ProcessedPromptTokens."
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

  dynamic "action" {
    for_each = var.additional_action_group_ids
    content {
      action_group_id = action.value
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-10"
  })
}

resource "azurerm_monitor_metric_alert" "aoai_dynamic_generated_tokens" {
  for_each = var.aoai_resource_ids

  name                = "${var.name_prefix}-ex-10-aoai-gen-tokens-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-10 [High]: Dynamic-threshold spike in Azure OpenAI GeneratedTokens."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  enabled             = var.enabled

  dynamic_criteria {
    metric_namespace         = "Microsoft.CognitiveServices/accounts"
    metric_name              = "GeneratedTokens"
    aggregation              = "Total"
    operator                 = "GreaterThan"
    alert_sensitivity        = "Medium"
    evaluation_total_count   = 2
    evaluation_failure_count = 2
  }

  action {
    action_group_id = var.critical_action_group_id
  }

  dynamic "action" {
    for_each = var.additional_action_group_ids
    content {
      action_group_id = action.value
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-10"
  })
}

resource "azurerm_monitor_metric_alert" "aoai_dynamic_requests" {
  for_each = var.aoai_resource_ids

  name                = "${var.name_prefix}-ex-10-aoai-requests-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-10 [High]: Dynamic-threshold spike in Azure OpenAI AzureOpenAIRequests."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  enabled             = var.enabled

  dynamic_criteria {
    metric_namespace         = "Microsoft.CognitiveServices/accounts"
    metric_name              = "AzureOpenAIRequests"
    aggregation              = "Total"
    operator                 = "GreaterThan"
    alert_sensitivity        = "Medium"
    evaluation_total_count   = 2
    evaluation_failure_count = 2
  }

  action {
    action_group_id = var.critical_action_group_id
  }

  dynamic "action" {
    for_each = var.additional_action_group_ids
    content {
      action_group_id = action.value
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-10"
  })
}

# EX-10: Dynamic-threshold AzureOpenAIRequests filtered to HTTP 401 (auth failure / key abuse) and 429 (quota exhaustion).
resource "azurerm_monitor_metric_alert" "aoai_dynamic_auth_throttle_errors" {
  for_each = var.aoai_resource_ids

  name                = "${var.name_prefix}-ex-10-aoai-401-429-${each.key}"
  resource_group_name = var.resource_group_name
  scopes              = [each.value]
  description         = "FDAI EX-10 [High]: Dynamic-threshold spike in Azure OpenAI AzureOpenAIRequests with StatusCode 401 or 429."
  severity            = 1
  frequency           = "PT5M"
  window_size         = "PT15M"
  enabled             = var.enabled

  dynamic_criteria {
    metric_namespace         = "Microsoft.CognitiveServices/accounts"
    metric_name              = "AzureOpenAIRequests"
    aggregation              = "Total"
    operator                 = "GreaterThan"
    alert_sensitivity        = "Medium"
    evaluation_total_count   = 2
    evaluation_failure_count = 2

    dimension {
      name     = "StatusCode"
      operator = "Include"
      values   = ["401", "429"]
    }
  }

  action {
    action_group_id = var.critical_action_group_id
  }

  dynamic "action" {
    for_each = var.additional_action_group_ids
    content {
      action_group_id = action.value
    }
  }

  tags = merge(var.tags, {
    fdai_mandatory_monitoring = "true"
    fdai_control_key          = "ex-10"
  })
}
