// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
/// Rows read from one answer; more than one query returns.
pub const MAX_TELEMETRY_ROWS: usize = 10_000;
pub const MAX_TRACKED_ACTORS_PER_BATCH: usize = 2_048;
pub const L7_DENIED_BURST_THRESHOLD: usize = 20;
pub const ENTRA_SPRAY_FAILURE_THRESHOLD: usize = 15;
pub const GRAPH_RECON_BURST_THRESHOLD: usize = 15;
pub const MAX_GRAPH_SIGNIN_PAGES: usize = 10;

/// KQL query for L7 Web Application Firewall, Application Gateway, App Service HTTP, and IIS logs.
///
/// Each table is brought into one shape first, because they name the same things differently. The query part
/// of an address belongs to it: that is where most attacks are. If the answer has to be cut, ordinary
/// successful page views go first (`Unusual` 0).
pub const L7_WAF_AND_APP_HTTP_DETECTION_KQL: &str = concat!(
    "union isfuzzy=true ",
    "(AGWFirewallLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, clientIp=tostring(column_ifexists('ClientIp', '')), userAgent=tostring(column_ifexists('UserAgent', '')), requestUri=tostring(column_ifexists('RequestUri', '')), host=tostring(column_ifexists('Hostname', '')), statusCode=toint(''), ruleMatch=case(isnotempty(tostring(column_ifexists('Message', ''))), tostring(column_ifexists('Message', '')), tostring(column_ifexists('RuleId', ''))), resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', '')))), ",
    "(AGWAccessLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, clientIp=tostring(column_ifexists('ClientIp', '')), userAgent=tostring(column_ifexists('UserAgent', '')), requestUri=strcat(tostring(column_ifexists('RequestUri', '')), iff(tostring(column_ifexists('RequestQuery', '')) in ('', '-'), '', strcat('?', trim_start(@'\\?', tostring(column_ifexists('RequestQuery', '')))))), host=tostring(column_ifexists('Host', '')), statusCode=toint(todouble(tostring(column_ifexists('HttpStatus', '')))), ruleMatch='', resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', '')))), ",
    "(AzureDiagnostics | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | where Category in~ ('ApplicationGatewayAccessLog', 'ApplicationGatewayFirewallLog', 'FrontDoorAccessLog', 'FrontDoorWebApplicationFirewallLog') | project TimeGenerated, clientIp=case(isnotempty(tostring(column_ifexists('clientIP_s', ''))), tostring(column_ifexists('clientIP_s', '')), tostring(column_ifexists('clientIp_s', ''))), userAgent=tostring(column_ifexists('userAgent_s', '')), requestUri=strcat(tostring(column_ifexists('requestUri_s', '')), iff(tostring(column_ifexists('requestQuery_s', '')) in ('', '-'), '', strcat('?', trim_start(@'\\?', tostring(column_ifexists('requestQuery_s', '')))))), host=case(isnotempty(tostring(column_ifexists('host_s', ''))), tostring(column_ifexists('host_s', '')), tostring(column_ifexists('hostname_s', ''))), statusCode=toint(todouble(case(isnotempty(tostring(column_ifexists('httpStatus_d', ''))), tostring(column_ifexists('httpStatus_d', '')), tostring(column_ifexists('httpStatusCode_s', ''))))), ruleMatch=case(isnotempty(tostring(column_ifexists('Message', ''))), tostring(column_ifexists('Message', '')), isnotempty(tostring(column_ifexists('ruleName_s', ''))), tostring(column_ifexists('ruleName_s', '')), tostring(column_ifexists('ruleId_s', ''))), resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', '')))), ",
    "(AppServiceHTTPLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, clientIp=tostring(column_ifexists('CIp', '')), userAgent=tostring(column_ifexists('UserAgent', '')), requestUri=strcat(tostring(column_ifexists('CsUriStem', '')), iff(tostring(column_ifexists('CsUriQuery', '')) in ('', '-'), '', strcat('?', trim_start(@'\\?', tostring(column_ifexists('CsUriQuery', '')))))), host=tostring(column_ifexists('CsHost', '')), statusCode=toint(todouble(tostring(column_ifexists('ScStatus', '')))), ruleMatch='', resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', '')))), ",
    "(W3CIISLog | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, clientIp=tostring(column_ifexists('cIP', '')), userAgent=tostring(column_ifexists('csUserAgent', '')), requestUri=strcat(tostring(column_ifexists('csUriStem', '')), iff(tostring(column_ifexists('csUriQuery', '')) in ('', '-'), '', strcat('?', trim_start(@'\\?', tostring(column_ifexists('csUriQuery', '')))))), host=tostring(column_ifexists('csHost', '')), statusCode=toint(todouble(tostring(column_ifexists('scStatus', '')))), ruleMatch='', resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', '')))) ",
    "| extend Unusual=toint(isnotempty(ruleMatch) or statusCode >= 400 or not(userAgent startswith 'Mozilla/') ",
    "or requestUri matches regex @'(?i)(%[0-9a-f]{2}|[<{$;|`]|\\.\\./|\\.(php|jsp|asp|env|git|map)|/(upload|swagger|openapi|api/(command|vfs|zipdeploy|wardeploy)|debugconsole)|canary|honeytoken|select|union|sleep|169\\.254)') ",
    "| order by Unusual desc, TimeGenerated desc | take 5000"
);

/// The rows of one Entra ID table, every column as text. The tables disagree about types (a location is an
/// object in one and a text in the other, a result code a text here and a number there), and a union of
/// different types renames or empties the columns, so each table is brought into the same shape first.
///
/// Rows are chosen by the time they arrived. Microsoft may deliver an event hours after it happened.
macro_rules! entra_rows {
    ($table:literal, $since:literal, $($keep:tt)+) => {
        concat!(
            "(", $table, " | where ", $since, " ",
            "| project TimeGenerated, SourceTable='", $table, "', ",
            "id=coalesce(tostring(column_ifexists('Id', '')), tostring(column_ifexists('RequestId', ''))), ",
            "userPrincipalName=case(isnotempty(tostring(column_ifexists('UserPrincipalName', ''))), tostring(column_ifexists('UserPrincipalName', '')), isnotempty(tostring(column_ifexists('ServicePrincipalName', ''))), tostring(column_ifexists('ServicePrincipalName', '')), tostring(column_ifexists('UserId', ''))), ",
            "initiatedBy=tostring(column_ifexists('InitiatedBy', '')), ",
            "ipAddress=case(isnotempty(tostring(column_ifexists('IPAddress', ''))), tostring(column_ifexists('IPAddress', '')), tostring(column_ifexists('ClientIP', ''))), ",
            "activityDisplayName=case(isnotempty(tostring(column_ifexists('OperationName', ''))), tostring(column_ifexists('OperationName', '')), tostring(column_ifexists('Operation', ''))), ",
            "requestUri=tostring(column_ifexists('RequestUri', '')), ",
            "userAgent=tostring(column_ifexists('UserAgent', '')), ",
            "riskState=tostring(column_ifexists('RiskState', '')), ",
            "riskLevelDuringSignIn=tostring(column_ifexists('RiskLevelDuringSignIn', '')), ",
            "riskEventTypes_v2=tostring(column_ifexists('RiskEventTypes_V2', '')), ",
            "ResultType=tostring(column_ifexists('ResultType', '')), ",
            "Location=tostring(column_ifexists('Location', '')), ",
            "LocationDetails=tostring(column_ifexists('LocationDetails', '')), ",
            "DeviceDetail=tostring(column_ifexists('DeviceDetail', '')), ",
            "authenticationProtocol=tostring(column_ifexists('AuthenticationProtocol', '')), ",
            "authenticationRequirement=tostring(column_ifexists('AuthenticationRequirement', '')), ",
            "conditionalAccessStatus=tostring(column_ifexists('ConditionalAccessStatus', '')), ",
            "clientAppUsed=tostring(column_ifexists('ClientAppUsed', '')), ",
            "appDisplayName=tostring(column_ifexists('AppDisplayName', '')), ",
            "appId=tostring(column_ifexists('AppId', '')), ",
            "servicePrincipalId=tostring(column_ifexists('ServicePrincipalId', '')), ",
            "servicePrincipalName=tostring(column_ifexists('ServicePrincipalName', '')), ",
            "servicePrincipalCredentialKeyId=tostring(column_ifexists('ServicePrincipalCredentialKeyId', '')), ",
            "servicePrincipalCredentialThumbprint=tostring(column_ifexists('ServicePrincipalCredentialThumbprint', '')), ",
            "managedIdentityType=tostring(column_ifexists('ManagedIdentityType', '')), ",
            "federatedCredentialId=tostring(column_ifexists('FederatedCredentialId', '')), ",
            "resourceDisplayName=tostring(column_ifexists('ResourceDisplayName', '')), ",
            "resourceTenantId=tostring(column_ifexists('ResourceTenantId', '')), ",
            "homeTenantId=tostring(column_ifexists('HomeTenantId', '')), ",
            "crossTenantAccessType=tostring(column_ifexists('CrossTenantAccessType', '')), ",
            "result=case(isnotempty(tostring(column_ifexists('Result', ''))), tostring(column_ifexists('Result', '')), tostring(column_ifexists('ResultStatus', ''))), ",
            "TargetResources=tostring(column_ifexists('TargetResources', '')), ",
            "AdditionalDetails=tostring(column_ifexists('AdditionalDetails', '')), ",
            "loggedByService=tostring(column_ifexists('LoggedByService', '')) ",
            $($keep)+, ")"
        )
    };
}

/// Of the many sign-ins of a large tenant the unusual ones come first when the answer has to be cut, and of
/// those the ones that worked: a flood of wrong passwords must not hide the one that was right.
macro_rules! unusual_first {
    ($rows:literal) => {
        concat!(
            "| extend Unusual=iff(ResultType == '0', 2, 1) * toint(ResultType != '0' or authenticationProtocol in~ ('ropc', 'deviceCode') or riskState =~ 'atRisk' ",
            "or not(userAgent startswith 'Mozilla/5.0 (') or clientAppUsed !in~ ('Browser', 'Mobile Apps and Desktop clients')) ",
            "| order by Unusual desc, TimeGenerated desc | take ", $rows, " | project-away Unusual"
        )
    };
}

/// Entra ID sign-ins of people, applications and managed identities, directory changes, Office activity
/// and Microsoft Graph calls that arrived in the window.
pub const ENTRA_AND_GRAPH_LOG_ANALYTICS_KQL: &str = concat!(
    "union isfuzzy=true ",
    entra_rows!("SigninLogs", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", unusual_first!("1500")), ", ",
    entra_rows!("AADNonInteractiveUserSignInLogs", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", unusual_first!("1500")), ", ",
    entra_rows!("AADServicePrincipalSignInLogs", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", "| top 1500 by TimeGenerated desc"), ", ",
    entra_rows!("AADManagedIdentitySignInLogs", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", "| top 300 by TimeGenerated desc"), ", ",
    entra_rows!("AuditLogs", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", "| top 2000 by TimeGenerated desc"), ", ",
    entra_rows!("OfficeActivity", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", "| top 700 by TimeGenerated desc"), ", ",
    entra_rows!("MicrosoftGraphActivityLogs", "TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__", "| top 500 by TimeGenerated desc"), " ",
    "| order by TimeGenerated desc"
);

/// The last seven days, asked once after a start: directory changes and unusual sign-ins as they are, and
/// one ordinary sign-in a day for each account and address, which is enough to know what is usual.
pub const ENTRA_LOOK_BACK_KQL: &str = concat!(
    "union isfuzzy=true ",
    entra_rows!("SigninLogs", "TimeGenerated > ago(7d)", "| extend Day=bin(TimeGenerated, 1d), Kind=strcat(ResultType, '|', authenticationProtocol) | summarize arg_max(TimeGenerated, *) by userPrincipalName, ipAddress, Day, Kind | project-away Day, Kind | top 3000 by TimeGenerated desc"), ", ",
    entra_rows!("AADNonInteractiveUserSignInLogs", "TimeGenerated > ago(7d)", "| extend Day=bin(TimeGenerated, 1d), Kind=strcat(ResultType, '|', authenticationProtocol) | summarize arg_max(TimeGenerated, *) by userPrincipalName, ipAddress, Day, Kind | project-away Day, Kind | top 1500 by TimeGenerated desc"), ", ",
    entra_rows!("AADServicePrincipalSignInLogs", "TimeGenerated > ago(7d)", "| extend Day=bin(TimeGenerated, 1d) | summarize arg_max(TimeGenerated, *) by servicePrincipalId, ipAddress, servicePrincipalCredentialKeyId, ResultType, Day | project-away Day | top 1500 by TimeGenerated desc"), ", ",
    entra_rows!("AuditLogs", "TimeGenerated > ago(7d)", "| where not(activityDisplayName startswith 'Update user' or activityDisplayName startswith 'Update device') | top 2000 by TimeGenerated desc"), " ",
    "| order by TimeGenerated desc"
);

/// Password attacks counted in the workspace, for tenants whose sign-ins do not fit in one answer.
///
/// An address counts as an attacker's only by accounts that never got in from it. People who mistype their
/// password and an office behind one address do not.
pub const ENTRA_SIGNIN_AGGREGATE_DETECTION_KQL: &str = concat!(
    "let _bad = dynamic(['50126','50053','50034','50055','50056','50057','50144']); ",
    "let _base = union isfuzzy=true ",
    "(SigninLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, Who=tolower(tostring(column_ifexists('UserPrincipalName', ''))), IPAddress=tostring(column_ifexists('IPAddress', '')), Code=tostring(column_ifexists('ResultType', ''))), ",
    "(AADNonInteractiveUserSignInLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, Who=tolower(tostring(column_ifexists('UserPrincipalName', ''))), IPAddress=tostring(column_ifexists('IPAddress', '')), Code=tostring(column_ifexists('ResultType', ''))), ",
    "(AADServicePrincipalSignInLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, Who=tolower(tostring(column_ifexists('ServicePrincipalId', ''))), IPAddress=tostring(column_ifexists('IPAddress', '')), Code=tostring(column_ifexists('ResultType', ''))); ",
    "let _by_ip = _base | summarize ",
    "TimeGenerated=max(TimeGenerated), ",
    "distinctFailedUsers=dcountif(Who, Code in (_bad)), ",
    "credFailCount=countif(Code in (_bad)), ",
    "lockoutCount=countif(Code == '50053'), ",
    "mfaChallengeCount=dcountif(Who, Code in ('50074','50076','50079')), ",
    "revokedSecretCount=countif(Code in ('7000215','7000216')), ",
    "distinctSuccessUsers=dcountif(Who, Code == '0'), ",
    "_failed=make_set_if(Who, Code in (_bad), 1000), _ok=make_set_if(Who, Code == '0', 1000) ",
    "by ipAddress=IPAddress ",
    "| extend compromisedUsers=array_length(set_intersect(_failed, _ok)) | project-away _failed, _ok ",
    "| where distinctFailedUsers >= 5 or (mfaChallengeCount >= 3 and distinctSuccessUsers == 0) or revokedSecretCount >= 2 ",
    "| top 450 by distinctFailedUsers desc; ",
    "let _got_in = _base | where Code == '0' | distinct Who, IPAddress; ",
    "let _tenant_wave = _base | where Code in (_bad) | join kind=leftanti _got_in on Who, IPAddress | summarize ",
    "TimeGenerated=max(TimeGenerated), ",
    "distinctFailedUsers=dcount(Who), ",
    "distinctSourceIps=dcount(IPAddress), ",
    "credFailCount=count(), ",
    "lockoutCount=countif(Code == '50053'), ",
    "mfaChallengeCount=tolong(0), revokedSecretCount=tolong(0), distinctSuccessUsers=tolong(0), compromisedUsers=tolong(0) ",
    "| extend ipAddress='tenant-distributed-spray-wave' ",
    "| where distinctSourceIps >= 10 and distinctFailedUsers >= 20; ",
    "union _by_ip, _tenant_wave"
);

/// KQL query for Microsoft Defender XDR / Endpoint / Identity / Cloud security alerts and host events.
pub const DEFENDER_XDR_AGENTIC_DETECTION_KQL: &str = concat!(
    "union isfuzzy=true (datatable(TimeGenerated:datetime)[]), SecurityAlert, DeviceProcessEvents, DeviceNetworkEvents, DeviceFileEvents ",
    "| where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ ",
    "| project TimeGenerated, alertName=case(isnotempty(tostring(column_ifexists('AlertName', ''))), tostring(column_ifexists('AlertName', '')), tostring(column_ifexists('ActionType', ''))), ",
    "description=case(isnotempty(tostring(column_ifexists('Description', ''))), tostring(column_ifexists('Description', '')), isnotempty(tostring(column_ifexists('ProcessCommandLine', ''))), tostring(column_ifexists('ProcessCommandLine', '')), tostring(column_ifexists('RemoteUrl', ''))), ",
    "parentProcess=tostring(column_ifexists('InitiatingProcessFileName', '')), processName=tostring(column_ifexists('FileName', '')), folderPath=tostring(column_ifexists('FolderPath', '')), ",
    "actor=case(isnotempty(tostring(column_ifexists('AccountName', ''))), tostring(column_ifexists('AccountName', '')), isnotempty(tostring(column_ifexists('CompromisedEntity', ''))), tostring(column_ifexists('CompromisedEntity', '')), tostring(column_ifexists('DeviceName', ''))), ",
    "resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('DeviceId', ''))) ",
    "| order by isnotempty(alertName) desc, TimeGenerated desc | take 5000"
);

/// KQL query for Dataplane PII/Secret bulk access velocity across Storage, Key Vault, and APIM.
///
/// Counted in the workspace, one row per caller and store, so that no busy store pushes out another one.
/// A record is one distinct blob, secret, or address that was read; the same item read again is no harvest.
pub const DATAPLANE_PII_HARVEST_KQL: &str = concat!(
    "union isfuzzy=true ",
    "(StorageBlobLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | where OperationName in~ ('GetBlob', 'CopyBlob', 'QueryBlobContents') and StatusCode startswith '2' | project TimeGenerated, actor=CallerIpAddress, resourceId=_ResourceId, item=ObjectKey), ",
    "(AZKVAuditLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | where OperationName in~ ('SecretGet', 'KeyDecrypt', 'KeyUnwrap', 'SecretBackup', 'KeyBackup', 'CertificateGet') and HttpStatusCode < 300 | project TimeGenerated, actor=CallerIpAddress, resourceId=_ResourceId, item=Id), ",
    "(AzureDiagnostics | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | where Category =~ 'AuditEvent' and OperationName in~ ('SecretGet', 'KeyDecrypt', 'KeyUnwrap', 'SecretBackup', 'KeyBackup', 'CertificateGet') and toint(todouble(tostring(column_ifexists('httpStatusCode_d', '')))) < 300 | project TimeGenerated, actor=CallerIPAddress, resourceId=tostring(column_ifexists('_ResourceId', '')), item=case(isnotempty(tostring(column_ifexists('id_s', ''))), tostring(column_ifexists('id_s', '')), tostring(column_ifexists('requestUri_s', '')))), ",
    "(ApiManagementGatewayLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | where ResponseCode < 300 and Method =~ 'GET' | project TimeGenerated, actor=CallerIpAddress, resourceId=_ResourceId, item=Url) ",
    "| order by actor asc, resourceId asc, TimeGenerated asc ",
    "| extend Gap=iff(prev(actor) == actor and prev(resourceId) == resourceId, (TimeGenerated - prev(TimeGenerated)) / 1ms, real(null)) ",
    "| summarize TimeGenerated=max(TimeGenerated), requests=count(), exportedRecords=dcount(item), meanGapMs=avg(Gap), jitterMs=stdevp(Gap) by actor, resourceId ",
    "| where exportedRecords >= 50 | order by exportedRecords desc | take 2000"
);

mod ddos_detector;
mod entra_and_xdr;
mod l7_and_deception;
mod identity_watch;
mod live_collect;
mod time_and_decode;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod identity_coverage_tests;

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
