//! Multi-Surface Agentic Intrusion Telemetry Detectors & Live Read-Only Collectors.
//!
//! SRP submodules:
//! - `time_and_decode`: RFC3339/ISO-8601 UTC ms parser, 2-pass URL percent-decoder, obfuscated
//!   IMDS IP detector, ASCII token boundary matcher, Log Analytics table normalizer, SSRF allowlists.
//! - `l7_and_deception`: L7 Web/WAF/App Service/IIS, Kudu SCM, Deception Canary/Honeytoken,
//!   multi-vector exploitation, IP-rotated bursts, and 4xx enumeration detectors.
//! - `entra_and_xdr`: Entra ID/Graph (nested `auditLogs/directoryAudits`, password spray,
//!   Global Admin self-assignment), Defender XDR/EDR/Identity/Cloud (webshell, incremental short-lived
//!   webshell bursts, RAT/C2, DB log webshell/dump, Kerberoasting/DCSync), and dataplane PII cadence.
//! - `live_collect`: Live read-only Microsoft Graph + Log Analytics collectors with
//!   `MultiSurfaceCollectReceipt` epistemic coverage tracking (never conflating blind spots with clean).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub const AZURE_GRAPH_BASE_URL: &str = "https://graph.microsoft.com";
pub const AZURE_GRAPH_RESOURCE_SCOPE: &str = "https://graph.microsoft.com/.default";
pub const AZURE_LOG_ANALYTICS_BASE_URL: &str = "https://api.loganalytics.io";
pub const AZURE_LOG_ANALYTICS_RESOURCE_SCOPE: &str = "https://api.loganalytics.io/.default";
pub const MAX_MULTI_SURFACE_SIGNALS: usize = 2_048;
pub const MAX_TRACKED_ACTORS_PER_BATCH: usize = 2_048;
pub const L7_DENIED_BURST_THRESHOLD: usize = 20;
pub const ENTRA_SPRAY_FAILURE_THRESHOLD: usize = 15;
pub const GRAPH_RECON_BURST_THRESHOLD: usize = 15;
pub const MAX_GRAPH_SIGNIN_PAGES: usize = 10;

/// KQL query for L7 Web Application Firewall, Application Gateway, App Service HTTP, and IIS logs.
pub const L7_WAF_AND_APP_HTTP_DETECTION_KQL: &str = concat!(
    "union isfuzzy=true AGWFirewallLogs, AzureDiagnostics, AppServiceHTTPLogs, W3CIISLog ",
    "| where TimeGenerated > ago(30m) ",
    "| project TimeGenerated, clientIp=coalesce(column_ifexists('ClientIp', ''), column_ifexists('clientIP_s', ''), column_ifexists('CIp', ''), column_ifexists('cIP', '')), ",
    "userAgent=coalesce(column_ifexists('UserAgent', ''), column_ifexists('userAgent_s', ''), column_ifexists('CsUserAgent', '')), ",
    "requestUri=coalesce(column_ifexists('RequestUri', ''), column_ifexists('requestUri_s', ''), column_ifexists('CsUriStem', '')), ",
    "host=coalesce(column_ifexists('Host', ''), column_ifexists('CsHost', ''), ''), ",
    "statusCode=toint(coalesce(column_ifexists('HttpStatus', 0), column_ifexists('httpStatus_d', 0), column_ifexists('ScStatus', 0))), ",
    "ruleMatch=coalesce(column_ifexists('Message', ''), column_ifexists('RuleId', ''), column_ifexists('ruleId_s', ''), ''), ",
    "resourceId=coalesce(column_ifexists('_ResourceId', ''), column_ifexists('ResourceId', ''), 'l7-web-surface') ",
    "| order by TimeGenerated desc | take 5000"
);

/// KQL query for Entra SigninLogs (interactive + non-interactive + SP + MI), AuditLogs,
/// OfficeActivity (M365 UAL), and Microsoft Graph Activity Logs.
pub const ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL: &str = concat!(
    "union isfuzzy=true SigninLogs, AADNonInteractiveUserSignInLogs, AADServicePrincipalSignInLogs, AADManagedIdentitySignInLogs, AuditLogs, OfficeActivity, MicrosoftGraphActivityLogs ",
    "| where TimeGenerated > ago(45m) ",
    "| project TimeGenerated, ",
    "SourceTable=coalesce(column_ifexists('Type', ''), ''), ",
    "userPrincipalName=coalesce(column_ifexists('UserPrincipalName', ''), column_ifexists('ServicePrincipalName', ''), column_ifexists('UserId', ''), column_ifexists('AppId', ''), ''), ",
    "initiatedBy=column_ifexists('InitiatedBy', dynamic(null)), ",
    "ipAddress=coalesce(column_ifexists('IPAddress', ''), column_ifexists('ClientIP', ''), ''), ",
    "activityDisplayName=coalesce(column_ifexists('OperationName', ''), column_ifexists('ActivityDisplayName', ''), column_ifexists('Operation', ''), ''), ",
    "requestUri=coalesce(column_ifexists('RequestUri', ''), ''), ",
    "userAgent=coalesce(column_ifexists('UserAgent', ''), ''), ",
    "riskState=coalesce(column_ifexists('RiskState', ''), ''), ",
    "riskLevelDuringSignIn=coalesce(column_ifexists('RiskLevelDuringSignIn', ''), column_ifexists('RiskLevelAggregated', ''), ''), ",
    "riskEventTypes_v2=coalesce(tostring(column_ifexists('RiskEventTypes_V2', '')), tostring(column_ifexists('RiskDetail', '')), ''), ",
    "ResultType=toint(coalesce(column_ifexists('ResultType', 0), 0)), ",
    "Location=coalesce(column_ifexists('Location', ''), ''), ",
    "LocationDetails=column_ifexists('LocationDetails', dynamic(null)), ",
    "DeviceDetail=column_ifexists('DeviceDetail', dynamic(null)), ",
    "authenticationProtocol=coalesce(column_ifexists('AuthenticationProtocol', ''), ''), ",
    "authenticationRequirement=coalesce(column_ifexists('AuthenticationRequirement', ''), ''), ",
    "conditionalAccessStatus=coalesce(column_ifexists('ConditionalAccessStatus', ''), ''), ",
    "clientAppUsed=coalesce(column_ifexists('ClientAppUsed', ''), ''), ",
    "appDisplayName=coalesce(column_ifexists('AppDisplayName', ''), ''), ",
    "appId=coalesce(column_ifexists('AppId', ''), ''), ",
    "servicePrincipalId=coalesce(column_ifexists('ServicePrincipalId', ''), ''), ",
    "servicePrincipalCredentialKeyId=coalesce(column_ifexists('ServicePrincipalCredentialKeyId', ''), ''), ",
    "servicePrincipalCredentialThumbprint=coalesce(column_ifexists('ServicePrincipalCredentialThumbprint', ''), ''), ",
    "managedIdentityType=coalesce(column_ifexists('ManagedIdentityType', ''), ''), ",
    "federatedCredentialId=coalesce(column_ifexists('FederatedCredentialId', ''), ''), ",
    "resourceDisplayName=coalesce(column_ifexists('ResourceDisplayName', ''), ''), ",
    "resourceTenantId=coalesce(column_ifexists('ResourceTenantId', ''), ''), ",
    "homeTenantId=coalesce(column_ifexists('HomeTenantId', ''), ''), ",
    "crossTenantAccessType=coalesce(column_ifexists('CrossTenantAccessType', ''), ''), ",
    "id=coalesce(column_ifexists('Id', ''), ''), ",
    "result=coalesce(column_ifexists('Result', ''), iff(toint(column_ifexists('ResultType', 0)) != 0, 'Failure', 'Success')), ",
    "targetRole=coalesce(tostring(column_ifexists('TargetResources', '')), ''), ",
    "TargetResources=column_ifexists('TargetResources', dynamic(null)) ",
    "| order by TimeGenerated desc ",
    "| limit 2000"
);

/// Server-side pre-aggregated KQL for high-volume Entra SigninLogs tenants (>1,000 events/45m),
/// preserving IP-fanout Password Spray, valid-password MFA prompts (50074/50076/50079),
/// and revoked SP secret (7000215) visibility across interactive, non-interactive, and SP sign-ins.
pub const ENTRA_SIGNIN_AGGREGATE_DETECTION_KQL: &str = concat!(
    "let _base = union isfuzzy=true SigninLogs, AADNonInteractiveUserSignInLogs, AADServicePrincipalSignInLogs | where TimeGenerated > ago(45m); ",
    "let _by_ip = _base | summarize ",
    "TimeGenerated=max(TimeGenerated), ",
    "distinctFailedUsers=dcountif(coalesce(UserPrincipalName, ServicePrincipalName, AppId), tostring(ResultType) in ('50126','50053','50034','50055','50056','50057','50144')), ",
    "credFailCount=countif(tostring(ResultType) in ('50126','50053','50034','50055','50056','50057','50144')), ",
    "lockoutCount=countif(tostring(ResultType) == '50053'), ",
    "mfaChallengeCount=countif(tostring(ResultType) in ('50074','50076','50079')), ",
    "revokedSecretCount=countif(tostring(ResultType) in ('7000215','7000216')), ",
    "distinctSuccessUsers=dcountif(coalesce(UserPrincipalName, ServicePrincipalName, AppId), tostring(ResultType) == '0') ",
    "by ipAddress=IPAddress ",
    "| where distinctFailedUsers >= 5 or mfaChallengeCount >= 3 or revokedSecretCount >= 2 or lockoutCount >= 5 ",
    "| top 450 by distinctFailedUsers desc; ",
    "let _tenant_wave = _base | summarize ",
    "TimeGenerated=max(TimeGenerated), ",
    "distinctFailedUsers=dcountif(UserPrincipalName, tostring(ResultType) in ('50126','50053','50034','50055','50056','50057','50144')), ",
    "distinctSourceIps=dcountif(IPAddress, tostring(ResultType) in ('50126','50053')), ",
    "credFailCount=countif(tostring(ResultType) in ('50126','50053')), ",
    "lockoutCount=countif(tostring(ResultType) == '50053'), ",
    "mfaChallengeCount=countif(tostring(ResultType) in ('50074','50076','50079')), ",
    "revokedSecretCount=countif(tostring(ResultType) in ('7000215','7000216')), ",
    "distinctSuccessUsers=tolong(0) ",
    "| extend ipAddress='tenant-distributed-spray-wave' ",
    "| where (distinctSourceIps >= 4 and distinctFailedUsers >= 6) or lockoutCount >= 25; ",
    "union _by_ip, _tenant_wave"
);

/// KQL query for Microsoft Defender XDR / Endpoint / Identity / Cloud security alerts and host events.
pub const DEFENDER_XDR_AGENTIC_DETECTION_KQL: &str = concat!(
    "union isfuzzy=true SecurityAlert, DeviceProcessEvents, DeviceNetworkEvents, DeviceFileEvents ",
    "| where TimeGenerated > ago(30m) ",
    "| project TimeGenerated, alertName=coalesce(column_ifexists('AlertName', ''), column_ifexists('ActionType', ''), ''), ",
    "description=coalesce(column_ifexists('Description', ''), column_ifexists('ProcessCommandLine', ''), column_ifexists('RemoteUrl', ''), ''), ",
    "parentProcess=coalesce(column_ifexists('InitiatingProcessFileName', ''), ''), ",
    "processName=coalesce(column_ifexists('FileName', ''), ''), ",
    "folderPath=coalesce(column_ifexists('FolderPath', ''), ''), ",
    "actor=coalesce(column_ifexists('AccountName', ''), column_ifexists('CompromisedEntity', ''), column_ifexists('DeviceName', ''), 'unknown-host'), ",
    "resourceId=coalesce(column_ifexists('_ResourceId', ''), column_ifexists('DeviceId', ''), 'defender-xdr') ",
    "| order by TimeGenerated desc | take 5000"
);

/// KQL query for Dataplane PII/Secret bulk access velocity across Storage, Key Vault, DB, and APIM.
pub const DATAPLANE_PII_HARVEST_KQL: &str = concat!(
    "union isfuzzy=true StorageBlobLogs, AuditEvent, AzureDiagnostics, ApiManagementGatewayLogs ",
    "| where TimeGenerated > ago(30m) ",
    "| project TimeGenerated, actor=coalesce(column_ifexists('CallerIpAddress', ''), column_ifexists('identity_claim_upn_s', ''), column_ifexists('Identity', ''), 'unknown-dataplane-actor'), ",
    "resourceId=coalesce(column_ifexists('_ResourceId', ''), column_ifexists('ResourceId', ''), 'dataplane-store'), ",
    "operation=coalesce(column_ifexists('OperationName', ''), column_ifexists('operation_Name', ''), ''), ",
    "exportedRecords=tolong(coalesce(column_ifexists('ResponseBodySize', 0), column_ifexists('RowCount', 0), 1)) ",
    "| order by TimeGenerated desc | take 5000"
);

mod ddos_detector;
mod entra_and_xdr;
mod l7_and_deception;
mod live_collect;
mod time_and_decode;
#[cfg(test)]
mod tests;

pub use ddos_detector::{
    evaluate_ddos_monitor_metrics, parse_azure_ddos_protection_logs,
    parse_l7_http_flood_aggregates, DdosMonitorMetricSample, DDOS_PROTECTION_LOG_ANALYTICS_KQL,
    L7_HTTP_FLOOD_AGGREGATE_KQL,
};
pub use entra_and_xdr::{
    extract_ai_agent_telemetry_deltas, extract_dataplane_pii_harvest_signals,
    merge_ai_agent_telemetry_deltas, parse_ai_agent_discovery_telemetry_logs,
    parse_ai_llm_and_mcp_logs, parse_defender_xdr_and_edr_alerts,
    parse_entra_and_graph_agentic_logs, parse_entra_signin_csv_logs,
    parse_k8s_and_supply_chain_logs, parse_m365_audit_csv_logs,
};
pub use l7_and_deception::parse_l7_web_and_waf_logs;
pub use live_collect::{
    collect_multi_surface_telemetry_live, collect_multi_surface_telemetry_live_detailed,
    collect_multi_surface_telemetry_live_with_receipt, MultiSurfaceCollectReceipt,
    MultiSurfaceLivePayload, SurfaceObservationStatus,
};
pub use live_collect::{
    collect_multi_surface_telemetry_live_for_workspaces,
    extract_log_analytics_workspace_ids_from_arg,
};
pub use time_and_decode::{
    contains_ascii_token, contains_obfuscated_imds_target, decode_url_bounded_2pass,
    is_safe_graph_next_link, is_valid_log_analytics_workspace_id, normalize_l7_evasion_payload,
    normalize_telemetry_rows, parse_iso8601_utc_ms, validate_graph_base_url,
    validate_log_analytics_base_url,
};
