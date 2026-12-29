//! Pure mappers + collection configuration for the Mandatory 35-Control observer live lanes.
//!
//! Converts bounded ARG rows, Log Analytics rows, Azure Monitor Metrics, ARM list responses and
//! Kudu metadata into `MandatoryEvaluationRequest` inputs. Zero I/O here (all reads go through
//! `MandatoryTelemetrySource`), so every mapper is unit-testable.
//! Secret hygiene: Activity Log request bodies are reduced IN KQL to whitelisted scalar fields
//! (`ACTIVITY_REQUEST_COLUMNS`: role definition, pricing tier, network ranges, soft-delete and WAF
//! state, VM size, retention, ...); full bodies and app-setting values never cross the wire into this process.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::entra_signin_detector::EntraSignInRecord;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring as engine;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    is_internet_open_sql_fw, ActivityLogCoverageState, ActivityLogSubscriptionCoverage,
    AoaiUsageWindowSample, AppDeploymentEvent, DefenderPlanPosture,
    EgressFlowSample, EntraCaPolicyAuditEvent, EntraDirectoryAuditEvent, EntraRiskEventSample, EntraSpAuditEvent,
    KeyVaultAccessSample, MandatoryArmEvent, SpSignInSample, TelemetryTableHealth,
};
use fdai_http_runtime::serde_json::Value;

use super::arg_and_kudu::{ArgSecuritySnapshot, ResourceCallerAttribution};

pub const DEFAULT_KUDU_LANE_SECS: u64 = 3_600;
pub const DEFAULT_MAX_METRIC_APPS: usize = 64;
pub const DEFAULT_MAX_WEEKLY_APPS: usize = 256;
pub const DEFAULT_MAX_KUDU_APPS: usize = 32;
pub const DEFAULT_MAX_SQL_FW_FALLBACK_SERVERS: usize = 32;
pub const DEFAULT_MAX_AOAI_METRIC_RESOURCES: usize = 32;
pub const DEFAULT_SOURCE_CALL_TIMEOUT_SECS: u64 = 45;
/// Maximum Log Analytics workspaces read in place (same cap as `azure_log_observer` discovery).
pub const MAX_MANDATORY_WORKSPACES: usize = 64;
/// Default workspaces per cross-workspace LA request (`FDAI_MANDATORY_LA_GROUP_SIZE`).
pub const DEFAULT_LA_GROUP_SIZE: usize = 10;
/// Hard upper bound for `FDAI_MANDATORY_LA_GROUP_SIZE`.
pub const MAX_LA_GROUP_SIZE: usize = 50;
/// Concurrent cross-workspace LA group requests per query.
pub const LA_GROUP_CONCURRENCY: usize = 4;
/// Concurrent ARM diagnostic-settings reads in the weekly coverage check.
pub const COVERAGE_ARM_CONCURRENCY: usize = 4;
/// Maximum subscriptions checked per weekly coverage run.
pub const MAX_COVERAGE_SUBSCRIPTIONS: usize = 512;

/// Live-collection configuration (subscriptions / workspaces resolved from existing env only).
#[derive(Clone, Debug, PartialEq, Eq, fdai_http_runtime::serde::Serialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct MandatoryCollectionConfig {
    pub subscriptions: Vec<String>,
    /// Log Analytics workspace customerIds read in place (deduplicated, validated, capped at 64).
    pub workspace_ids: Vec<String>,
    /// Workspaces per cross-workspace LA request (`1..=50`, default 10).
    pub la_group_size: usize,
    pub kudu_interval_secs: u64,
    pub max_metric_apps: usize,
    pub max_weekly_apps: usize,
    pub max_kudu_apps: usize,
    pub max_sql_fw_fallback_servers: usize,
    pub max_aoai_metric_resources: usize,
    pub source_call_timeout_secs: u64,
    /// Read each subscription's Activity Log from ARM (`FDAI_MANDATORY_ACTIVITY_LOG_DIRECT`, default on).
    pub activity_log_direct: bool,
}

impl Default for MandatoryCollectionConfig {
    fn default() -> Self {
        Self {
            subscriptions: Vec::new(),
            workspace_ids: Vec::new(),
            la_group_size: DEFAULT_LA_GROUP_SIZE,
            kudu_interval_secs: DEFAULT_KUDU_LANE_SECS,
            max_metric_apps: DEFAULT_MAX_METRIC_APPS,
            max_weekly_apps: DEFAULT_MAX_WEEKLY_APPS,
            max_kudu_apps: DEFAULT_MAX_KUDU_APPS,
            max_sql_fw_fallback_servers: DEFAULT_MAX_SQL_FW_FALLBACK_SERVERS,
            max_aoai_metric_resources: DEFAULT_MAX_AOAI_METRIC_RESOURCES,
            source_call_timeout_secs: DEFAULT_SOURCE_CALL_TIMEOUT_SECS,
            activity_log_direct: true,
        }
    }
}

pub(crate) fn is_valid_workspace_id(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 64
        && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Clamps `FDAI_MANDATORY_KUDU_INTERVAL_SECS` to `300..=604_800` (default 3600).
#[must_use]
pub fn clamp_kudu_interval_secs(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_KUDU_LANE_SECS)
        .clamp(300, 604_800)
}

/// Clamps `FDAI_MANDATORY_LA_GROUP_SIZE` to `1..=50` (default 10).
#[must_use]
pub fn clamp_la_group_size(raw: Option<&str>) -> usize {
    raw.and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_LA_GROUP_SIZE)
        .clamp(1, MAX_LA_GROUP_SIZE)
}

/// Workspace env keys in resolution order (all valid IDs of every key are unioned).
pub const WORKSPACE_ENV_KEYS: [&str; 4] = [
    "FDAI_MANDATORY_WORKSPACE_IDS",
    "FDAI_MANDATORY_WORKSPACE_ID",
    "FDAI_MONITOR_WORKSPACE_ID",
    "FDAI_MONITOR_WORKSPACE_IDS",
];

/// Appends valid, case-insensitively new workspace IDs from `candidates` to `out` (cap 64).
pub fn merge_workspace_ids<'a>(out: &mut Vec<String>, candidates: impl IntoIterator<Item = &'a str>) {
    for raw in candidates {
        if out.len() >= MAX_MANDATORY_WORKSPACES {
            return;
        }
        let ws = raw.trim();
        if is_valid_workspace_id(ws) && !out.iter().any(|w| w.eq_ignore_ascii_case(ws)) {
            out.push(ws.to_string());
        }
    }
}

/// Resolves the configured workspace set from `lookup(env_key)` over [`WORKSPACE_ENV_KEYS`]
/// (CSV / `;` / whitespace separated, deduplicated case-insensitively, validated, capped at 64).
#[must_use]
pub fn resolve_workspace_ids(lookup: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out = Vec::new();
    for key in WORKSPACE_ENV_KEYS {
        if let Some(raw) = lookup(key) {
            merge_workspace_ids(&mut out, raw.split([',', ';', ' ', '\t', '\n']));
        }
    }
    out
}

impl MandatoryCollectionConfig {
    /// Subscriptions: `FDAI_AZURE_SUBSCRIPTION_IDS` / `FDAI_AZURE_SUBSCRIPTION_ID` /
    /// `AZURE_SUBSCRIPTION_ID` / `FDAI_AZURE_READER_SUBSCRIPTION_ID` (same resolver as
    /// `azure_log_observer`). Workspaces: union of `FDAI_MANDATORY_WORKSPACE_IDS`,
    /// `FDAI_MANDATORY_WORKSPACE_ID`, `FDAI_MONITOR_WORKSPACE_ID`, `FDAI_MONITOR_WORKSPACE_IDS`
    /// (plus `azure_log_observer` discovery at runtime when PostgreSQL is configured).
    #[must_use]
    pub fn from_env() -> Self {
        let subscriptions = crate::azure_log_observer_telemetry::parse_all_configured_subscriptions();
        let workspace_ids = resolve_workspace_ids(|k| fdai_contracts::runtime_settings::var(k).ok());
        let kudu_interval_secs =
            clamp_kudu_interval_secs(fdai_contracts::runtime_settings::var("FDAI_MANDATORY_KUDU_INTERVAL_SECS").ok().as_deref());
        let la_group_size =
            clamp_la_group_size(fdai_contracts::runtime_settings::var("FDAI_MANDATORY_LA_GROUP_SIZE").ok().as_deref());
        Self {
            subscriptions,
            workspace_ids,
            la_group_size,
            kudu_interval_secs,
            activity_log_direct: !fdai_contracts::runtime_settings::var("FDAI_MANDATORY_ACTIVITY_LOG_DIRECT").is_ok_and(|v| {
                matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no")
            }),
            ..Self::default()
        }
    }
}

// ---------------------------------------------------------------------------------------------
// KQL (bounded windows, `take` caps; `isfuzzy` where optional tables may be absent)
// ---------------------------------------------------------------------------------------------

/// ARG: SQL servers (for the bounded ARM `firewallRules` fallback when ARG does not index rules).
pub const ARG_SQL_SERVERS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.sql/servers' \
| project id, subscriptionId";

/// ARG: App Service / slot host names + OS kind (Kudu SCM host resolution).
pub const ARG_WEB_SITES_HOSTS_KQL: &str = "\
Resources \
| where type in~ ('microsoft.web/sites', 'microsoft.web/sites/slots') \
| project id, name, type, subscriptionId, kind, \
    state = tostring(properties.state), \
    sku = tostring(properties.sku), \
    enabledHostNames = properties.enabledHostNames";

/// ARG: Defender for Cloud plan tiers (`ex-11`).
pub const ARG_DEFENDER_PRICINGS_KQL: &str = "\
securityresources \
| where type =~ 'microsoft.security/pricings' \
| project subscriptionId, name, tier = tostring(properties.pricingTier)";

/// LA: last 10 minutes of Activity Log (fast lane), request bodies reduced to whitelisted scalars.
/// Pre-filtered server-side to the operations the `al-*` / `ex-03` / `pq-02` rules consume
/// (`MANDATORY_ACTIVITY_LOG_OPERATIONS` / `_SUFFIXES`; a unit test asserts the lists match) so
/// cross-workspace reads over many subscriptions stay bounded. `EventDataId` dedupes events that
/// land in more than one workspace; `TenantId` is the source workspace customerId.
///
/// Azure keeps the request body on the record that opens an operation, so the final records are
/// joined to it. The opening record may be older than the ten minutes under evaluation.
pub const LA_AZURE_ACTIVITY_10M_KQL: &str = "\
let Opened = AzureActivity \
| where TimeGenerated > ago(1h) \
| where ActivityStatusValue startswith 'Start' or ActivityStatusValue startswith 'Accept' \
| extend OpenedBody = tostring(Properties_d.requestbody) \
| where isnotempty(OpenedBody) \
| summarize arg_max(TimeGenerated, OpenedBody) \
    by CorrelationId, OperationKey = tolower(OperationNameValue), ResourceKey = tolower(_ResourceId) \
| project-away TimeGenerated; \
AzureActivity \
| where TimeGenerated > ago(10m) \
| where ActivityStatusValue !in~ ('Start', 'Started', 'Accept', 'Accepted') \
| where OperationNameValue in~ (\
'microsoft.web/sites/publishxml/action', 'microsoft.web/sites/slots/publishxml/action', \
'microsoft.web/sites/listpublishingcredentials', 'microsoft.web/sites/slots/listpublishingcredentials', \
'microsoft.web/sites/listpublishingcredentials/action', 'microsoft.web/sites/slots/listpublishingcredentials/action', \
'microsoft.web/sites/config/list/action', 'microsoft.web/sites/slots/config/list/action', \
'microsoft.web/sites/config/appsettings/list/action', 'microsoft.web/sites/slots/config/appsettings/list/action', \
'microsoft.web/sites/host/listkeys/action', 'microsoft.web/sites/host/default/listkeys/action', \
'microsoft.web/sites/slots/host/listkeys/action', 'microsoft.web/sites/slots/host/default/listkeys/action', \
'microsoft.web/sites/start/action', 'microsoft.web/sites/slots/start/action', \
'microsoft.authorization/roleassignments/write', \
'microsoft.compute/virtualmachines/runcommand/action', 'microsoft.compute/virtualmachines/extensions/write', \
'microsoft.compute/virtualmachinescalesets/virtualmachines/runcommand/action', \
'microsoft.compute/virtualmachinescalesets/extensions/write', \
'microsoft.compute/virtualmachinescalesets/virtualmachines/extensions/write', \
'microsoft.hybridcompute/machines/extensions/write', \
'microsoft.cognitiveservices/accounts/write', \
'microsoft.web/sites/write', 'microsoft.web/sites/slots/write', \
'microsoft.network/networksecuritygroups/securityrules/write', 'microsoft.network/networksecuritygroups/write', \
'microsoft.network/publicipaddresses/write', 'microsoft.storage/storageaccounts/write', \
'microsoft.keyvault/vaults/write', 'microsoft.documentdb/databaseaccounts/write', 'microsoft.sql/servers/write', \
'microsoft.dbforpostgresql/flexibleservers/write', 'microsoft.dbformysql/flexibleservers/write', \
'microsoft.containerregistry/registries/write', 'microsoft.servicebus/namespaces/write', \
'microsoft.eventhub/namespaces/write', \
'microsoft.compute/virtualmachines/runcommands/write', 'microsoft.hybridcompute/machines/runcommands/write', \
'microsoft.compute/virtualmachinescalesets/virtualmachines/runcommands/write', \
'microsoft.authorization/elevateaccess/action', 'microsoft.authorization/roledefinitions/write', \
'microsoft.insights/diagnosticsettings/delete', 'microsoft.insights/diagnosticsettings/write', \
'microsoft.insights/activitylogalerts/delete', 'microsoft.insights/activitylogalerts/write', \
'microsoft.insights/scheduledqueryrules/delete', 'microsoft.insights/scheduledqueryrules/write', \
'microsoft.insights/actiongroups/delete', 'microsoft.insights/actiongroups/write', \
'microsoft.insights/metricalerts/delete', \
'microsoft.insights/metricalerts/write', \
'microsoft.alertsmanagement/actionrules/delete', \
'microsoft.alertsmanagement/actionrules/write', \
'microsoft.authorization/policyassignments/delete', 'microsoft.authorization/policyassignments/write', \
'microsoft.authorization/policyexemptions/write', \
'microsoft.authorization/locks/delete', 'microsoft.security/pricings/write', \
'microsoft.web/sites/basicpublishingcredentialspolicies/write', 'microsoft.web/sites/slots/basicpublishingcredentialspolicies/write', \
'microsoft.cognitiveservices/accounts/listkeys/action', 'microsoft.cognitiveservices/accounts/regeneratekey/action', \
'microsoft.cognitiveservices/accounts/deployments/write', \
'microsoft.storage/storageaccounts/listkeys/action', 'microsoft.storage/storageaccounts/listaccountsas/action', \
'microsoft.storage/storageaccounts/listservicesas/action', 'microsoft.storage/storageaccounts/regeneratekey/action', \
'microsoft.network/virtualnetworks/subnets/write', 'microsoft.network/virtualnetworks/write', \
'microsoft.compute/disks/begingetaccess/action', \
'microsoft.compute/snapshots/begingetaccess/action', \
'microsoft.compute/restorepointcollections/restorepoints/retrievesasuris/action', \
'microsoft.containerservice/managedclusters/listclusteradmincredential/action', \
'microsoft.containerservice/managedclusters/accessprofiles/listcredential/action', \
'microsoft.containerservice/managedclusters/runcommand/action', \
'microsoft.containerinstance/containergroups/containers/exec/action', \
'microsoft.recoveryservices/vaults/delete', \
'microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems/delete', \
'microsoft.dataprotection/backupvaults/delete', \
'microsoft.dataprotection/backupvaults/backupinstances/delete', \
'microsoft.recoveryservices/vaults/backupconfig/write', \
'microsoft.recoveryservices/vaults/write', \
'microsoft.dataprotection/backupvaults/write', \
'microsoft.keyvault/vaults/accesspolicies/write', \
'microsoft.keyvault/vaults/delete', \
'microsoft.keyvault/locations/deletedvaults/purge/action', \
'microsoft.keyvault/managedhsms/delete', \
'microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/write', \
'microsoft.managedservices/registrationassignments/write', \
'microsoft.managedservices/registrationdefinitions/write', \
'microsoft.automation/automationaccounts/runbooks/write', \
'microsoft.automation/automationaccounts/runbooks/publish/action', \
'microsoft.automation/automationaccounts/webhooks/write', \
'microsoft.resources/deploymentscripts/write', \
'microsoft.documentdb/databaseaccounts/listkeys/action', \
'microsoft.documentdb/databaseaccounts/regeneratekey/action', \
'microsoft.cache/redis/listkeys/action', \
'microsoft.servicebus/namespaces/authorizationrules/listkeys/action', \
'microsoft.eventhub/namespaces/authorizationrules/listkeys/action', \
'microsoft.containerregistry/registries/listcredentials/action', \
'microsoft.network/applicationgatewaywebapplicationfirewallpolicies/delete', \
'microsoft.network/frontdoorwebapplicationfirewallpolicies/delete', \
'microsoft.network/azurefirewalls/delete', \
'microsoft.network/firewallpolicies/delete', \
'microsoft.network/applicationgatewaywebapplicationfirewallpolicies/write', \
'microsoft.network/frontdoorwebapplicationfirewallpolicies/write', \
'microsoft.network/firewallpolicies/write', \
'microsoft.compute/virtualmachines/write', \
'microsoft.compute/virtualmachinescalesets/write', \
'microsoft.containerservice/managedclusters/agentpools/write', \
'microsoft.operationalinsights/workspaces/delete', \
'microsoft.operationalinsights/workspaces/purge/action', \
'microsoft.insights/datacollectionrules/delete', \
'microsoft.insights/datacollectionruleassociations/delete', \
'microsoft.operationalinsights/workspaces/write', \
'microsoft.operationalinsights/workspaces/tables/write') \
    or OperationNameValue endswith '/firewallrules/write' \
    or OperationNameValue endswith '/listkeys/action' \
    or OperationNameValue endswith '/regeneratekey/action' \
    or OperationNameValue endswith '/listaccountsas/action' \
    or OperationNameValue endswith '/listservicesas/action' \
    or OperationNameValue endswith '/listpublishingcredentials/action' \
    or OperationNameValue endswith '/delete' \
| extend OperationKey = tolower(OperationNameValue), ResourceKey = tolower(_ResourceId) \
| join kind=leftouter (Opened) on CorrelationId, OperationKey, ResourceKey \
| extend OwnBody = tostring(Properties_d.requestbody) \
| extend Req = parse_json(iff(isnotempty(OwnBody), OwnBody, OpenedBody)) \
| project TimeGenerated, EventDataId, TenantId, SubscriptionId, Caller, CallerIpAddress, OperationNameValue, \
    ResourceId = tostring(_ResourceId), ActivityStatusValue, \
    CallerOid = tostring(Claims_d['http://schemas.microsoft.com/identity/claims/objectidentifier']), \
    StatusCode = tostring(Properties_d.statusCode), \
    Location = tostring(Req.location), \
    RoleDefinitionId = tostring(Req.properties.roleDefinitionId), \
    PrincipalId = tostring(Req.properties.principalId), \
    PricingTier = tostring(Req.properties.pricingTier), \
    AllowBasicAuth = tostring(Req.properties.allow), \
    DeploymentModel = tostring(Req.properties.model.name), \
    DeploymentCapacity = tostring(Req.sku.capacity), \
    DeploymentSku = tostring(Req.sku.name), \
    PublicNetworkAccess = tostring(Req.properties.publicNetworkAccess), \
    NetworkAclDefaultAction = tostring(Req.properties.networkAcls.defaultAction), \
    AllowSharedKeyAccess = tostring(Req.properties.allowSharedKeyAccess), \
    NsgSourcePrefix = tostring(Req.properties.sourceAddressPrefix), \
    NsgSourcePrefixes = tostring(Req.properties.sourceAddressPrefixes), \
    NsgAccess = tostring(Req.properties.access), \
    NsgDirection = tostring(Req.properties.direction), \
    NsgSecurityRules = tostring(Req.properties.securityRules), \
    SqlFwStartIp = tostring(Req.properties.startIpAddress), \
    SqlFwEndIp = tostring(Req.properties.endIpAddress), \
    IsEnabledAfter = tostring(Req.properties.enabled), \
    DiagnosticLogs = tostring(Req.properties.logs), \
    HasRequestBody = iff(array_length(bag_keys(Req)) > 0, 'true', ''), \
    SoftDeleteState = coalesce(tostring(Req.properties.softDeleteFeatureState), \
        tostring(Req.properties.securitySettings.softDeleteSettings.softDeleteState), \
        tostring(Req.properties.securitySettings.softDeleteSettings.state)), \
    FederatedIssuer = tostring(Req.properties.issuer), \
    FederatedSubject = tostring(Req.properties.subject), \
    WafMode = tostring(Req.properties.policySettings.mode), \
    WafState = coalesce(tostring(Req.properties.policySettings.state), tostring(Req.properties.policySettings.enabledState)), \
    ThreatIntelMode = tostring(Req.properties.threatIntelMode), \
    VmSize = coalesce(tostring(Req.properties.hardwareProfile.vmSize), tostring(Req.properties.vmSize)), \
    RetentionInDays = tostring(Req.properties.retentionInDays), \
    AllowBlobPublicAccess = tostring(Req.properties.allowBlobPublicAccess), \
    AcrAdminEnabled = tostring(Req.properties.adminUserEnabled), \
    EnforcementMode = tostring(Req.properties.enforcementMode) \
| order by TimeGenerated asc \
| take 5000";

/// Request-body projection shared with the direct ARM reader: `(column, JSON pointer)` for every
/// body value [`LA_AZURE_ACTIVITY_10M_KQL`] projects (a unit test keeps the two equal). A column may
/// repeat when resource providers use different paths; real bodies carry only one of them.
pub const ACTIVITY_REQUEST_COLUMNS: [(&str, &str); 35] = [
    ("Location", "/location"),
    ("RoleDefinitionId", "/properties/roleDefinitionId"),
    ("PrincipalId", "/properties/principalId"),
    ("PricingTier", "/properties/pricingTier"),
    ("AllowBasicAuth", "/properties/allow"),
    ("DeploymentModel", "/properties/model/name"),
    ("DeploymentCapacity", "/sku/capacity"),
    ("DeploymentSku", "/sku/name"),
    ("PublicNetworkAccess", "/properties/publicNetworkAccess"),
    ("NetworkAclDefaultAction", "/properties/networkAcls/defaultAction"),
    ("AllowSharedKeyAccess", "/properties/allowSharedKeyAccess"),
    ("NsgSourcePrefix", "/properties/sourceAddressPrefix"),
    ("NsgSourcePrefixes", "/properties/sourceAddressPrefixes"),
    ("NsgAccess", "/properties/access"),
    ("NsgDirection", "/properties/direction"),
    ("NsgSecurityRules", "/properties/securityRules"),
    ("SqlFwStartIp", "/properties/startIpAddress"),
    ("SqlFwEndIp", "/properties/endIpAddress"),
    ("IsEnabledAfter", "/properties/enabled"),
    ("DiagnosticLogs", "/properties/logs"),
    ("SoftDeleteState", "/properties/softDeleteFeatureState"),
    ("SoftDeleteState", "/properties/securitySettings/softDeleteSettings/softDeleteState"),
    ("SoftDeleteState", "/properties/securitySettings/softDeleteSettings/state"),
    ("FederatedIssuer", "/properties/issuer"),
    ("FederatedSubject", "/properties/subject"),
    ("WafMode", "/properties/policySettings/mode"),
    ("WafState", "/properties/policySettings/state"),
    ("WafState", "/properties/policySettings/enabledState"),
    ("ThreatIntelMode", "/properties/threatIntelMode"),
    ("VmSize", "/properties/hardwareProfile/vmSize"),
    ("VmSize", "/properties/vmSize"),
    ("RetentionInDays", "/properties/retentionInDays"),
    ("AllowBlobPublicAccess", "/properties/allowBlobPublicAccess"),
    ("AcrAdminEnabled", "/properties/adminUserEnabled"),
    ("EnforcementMode", "/properties/enforcementMode"),
];

/// Projected column -> `MandatoryArmEvent.request_scalars` key.
const REQUEST_SCALAR_COLUMNS: [(&str, &str); 11] = [
    ("SoftDeleteState", engine::REQ_SOFT_DELETE_STATE),
    ("FederatedIssuer", engine::REQ_FEDERATED_ISSUER),
    ("FederatedSubject", engine::REQ_FEDERATED_SUBJECT),
    ("WafMode", engine::REQ_WAF_MODE),
    ("WafState", engine::REQ_WAF_STATE),
    ("ThreatIntelMode", engine::REQ_THREAT_INTEL_MODE),
    ("VmSize", engine::REQ_VM_SIZE),
    ("RetentionInDays", engine::REQ_RETENTION_IN_DAYS),
    ("AllowBlobPublicAccess", engine::REQ_ALLOW_BLOB_PUBLIC_ACCESS),
    ("AcrAdminEnabled", engine::REQ_ACR_ADMIN_ENABLED),
    ("EnforcementMode", engine::REQ_ENFORCEMENT_MODE),
];

/// Whitelisted request scalars of one projected row; an empty column stays absent so the engine
/// abstains instead of guessing.
fn request_scalars_from_row(r: &Value, operation: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = REQUEST_SCALAR_COLUMNS
        .iter()
        .map(|(column, key)| ((*key).to_string(), s(r, column).trim().to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    if s(r, "HasRequestBody") == "true" && engine::needs_request_body_marker(operation) {
        out.insert(String::from(engine::REQ_BODY_PRESENT), String::from("true"));
    }
    // Scale sets carry the VM size in `sku.name`; elsewhere `sku.name` means something different.
    if operation
        .trim()
        .eq_ignore_ascii_case("microsoft.compute/virtualmachinescalesets/write")
    {
        let sku = s(r, "DeploymentSku").trim().to_string();
        if !sku.is_empty() {
            out.entry(String::from(engine::REQ_VM_SIZE)).or_insert(sku);
        }
    }
    out
}

/// LA: cheap `AzureActivity` readability probe per workspace (weekly coverage lane).
pub const LA_AZURE_ACTIVITY_PROBE_KQL: &str = "\
AzureActivity \
| where TimeGenerated > ago(1h) \
| summarize Rows = count() by TenantId \
| take 100";

/// LA: App Service SCM/FTP publishing audit (pq-03 ① deployments).
pub const LA_APP_SERVICE_AUDIT_10M_KQL: &str = "\
AppServiceAuditLogs \
| where TimeGenerated > ago(10m) \
| project TimeGenerated, ResourceId = tostring(_ResourceId), User, UserAddress, Protocol, OperationName \
| take 2000";

/// LA: user sign-ins (`ex-01`, `ex-02`).
///
/// Token refreshes make non-interactive rows far more frequent, so only risky successes are read, the
/// newest per user, address, and risk level. Their authentication requirement is left out on purpose:
/// a refresh reports a single factor even when the session began with MFA. `Location` of that table
/// is the region of the emitting resource, so the country comes from `LocationDetails`.
pub const LA_SIGNIN_15M_KQL: &str = "\
union isfuzzy=true \
  (SigninLogs \
     | where TimeGenerated > ago(15m) \
     | project TimeGenerated, Id, UserPrincipalName, IPAddress, ResultType, ConditionalAccessStatus, \
         RiskState, RiskLevelDuringSignIn, RiskDetail, Location, UserAgent, ClientAppUsed, \
         AppDisplayName, AuthenticationRequirement, AppId, ResourceDisplayName), \
  (AADNonInteractiveUserSignInLogs \
     | where TimeGenerated > ago(15m) and ResultType == '0' \
         and (RiskLevelDuringSignIn in~ ('medium', 'high') or RiskState in~ ('atRisk', 'confirmedCompromised')) \
     | summarize arg_max(TimeGenerated, Id, ResultType, RiskState, RiskDetail, LocationDetails, AppDisplayName, AppId) \
         by UserPrincipalName, IPAddress, RiskLevelDuringSignIn \
     | project TimeGenerated, Id, UserPrincipalName, IPAddress, ResultType, \
         RiskState, RiskLevelDuringSignIn, RiskDetail, \
         Location = tostring(parse_json(tostring(LocationDetails)).countryOrRegion), AppDisplayName, AppId) \
| take 5000";

pub const LA_RISK_EVENTS_15M_KQL: &str = "\
AADUserRiskEvents \
| where TimeGenerated > ago(15m) \
| project TimeGenerated, UserPrincipalName, IpAddress, RiskEventType, RiskLevel, RiskState \
| take 5000";

pub const LA_SP_SIGNIN_15M_KQL: &str = "\
union isfuzzy=true \
  (AADServicePrincipalSignInLogs | extend IsMi = false), \
  (AADManagedIdentitySignInLogs | extend IsMi = true) \
| where TimeGenerated > ago(15m) \
| project TimeGenerated, ServicePrincipalId, IPAddress, ResourceDisplayName, IsMi \
| take 5000";

pub const LA_AUDIT_15M_KQL: &str = "\
AuditLogs \
| where TimeGenerated > ago(15m) \
| where OperationName has_any ('conditional access', 'service principal', 'application', 'consent', 'owner') \
    or OperationName contains 'member to role' or OperationName contains 'registered security info' \
    or OperationName contains 'updated security info' or OperationName contains 'domain authentication' \
    or OperationName contains 'federation settings' or OperationName contains 'cross-tenant' \
    or OperationName contains 'federated identity credential' or OperationName contains 'delegated permission grant' \
| extend IsDirectoryChange = OperationName contains 'member to role' or OperationName contains 'security info' \
| project TimeGenerated, OperationName, Result, \
    Actor = coalesce(tostring(InitiatedBy.user.userPrincipalName), tostring(InitiatedBy.app.displayName), tostring(InitiatedBy.app.servicePrincipalId)), \
    ActorIp = tostring(InitiatedBy.user.ipAddress), \
    TargetId = tostring(TargetResources[0].id), \
    TargetName = tostring(TargetResources[0].displayName), \
    ResultReason, Targets = iff(IsDirectoryChange, tostring(TargetResources), '') \
| take 5000";

/// LA: Key Vault reads (`ex-09`) from the shared `AzureDiagnostics` table and from the
/// resource-specific `AZKVAuditLogs`; a vault writes to one of them, as its diagnostic setting says.
pub const LA_KEYVAULT_15M_KQL: &str = "\
union isfuzzy=true \
  (AzureDiagnostics \
     | where TimeGenerated > ago(15m) and ResourceProvider == 'MICROSOFT.KEYVAULT' \
     | extend Upn = tostring(column_ifexists('identity_claim_upn_s', '')), \
         AppId = tostring(column_ifexists('identity_claim_appid_g', '')), \
         CallerOid = coalesce(tostring(column_ifexists('identity_claim_oid_g', '')), \
             tostring(column_ifexists('identity_claim_http_schemas_microsoft_com_identity_claims_objectidentifier_g', ''))), \
         CallerIp = tostring(column_ifexists('CallerIPAddress', '')) \
     | project TimeGenerated, _ResourceId, SubscriptionId, OperationName, Upn, AppId, CallerOid, CallerIp), \
  (AZKVAuditLogs \
     | where TimeGenerated > ago(15m) \
     | extend Claim = parse_json(tostring(Identity)).claim \
     | project TimeGenerated, _ResourceId, SubscriptionId = tostring(split(_ResourceId, '/')[2]), OperationName, \
         Upn = tostring(Claim['http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn']), \
         AppId = tostring(Claim.appid), \
         CallerOid = tostring(Claim['http://schemas.microsoft.com/identity/claims/objectidentifier']), \
         CallerIp = CallerIpAddress) \
| where OperationName in~ ('SecretGet', 'SecretList', 'SecretBackup', 'KeyGet', 'KeyList', 'KeyBackup', \
    'KeySign', 'KeyDecrypt', 'KeyUnwrap', 'CertificateGet', 'CertificateList') \
| extend Caller = coalesce(Upn, AppId, CallerOid) \
| summarize Reads = count(), LastTime = max(TimeGenerated) \
    by ResourceId = tostring(_ResourceId), SubscriptionId, Caller, CallerOid, CallerIp, OperationName \
| take 5000";

pub const LA_AOAI_15M_KQL: &str = "\
AzureDiagnostics \
| where TimeGenerated > ago(15m) and ResourceProvider == 'MICROSOFT.COGNITIVESERVICES' \
| where Category == 'RequestResponse' \
| extend Caller = coalesce(tostring(column_ifexists('identity_claim_oid_g', '')), \
    tostring(column_ifexists('identity_claim_appid_g', ''))) \
| summarize Requests = count(), E401 = countif(ResultSignature == '401'), \
    E429 = countif(ResultSignature == '429'), LastTime = max(TimeGenerated) \
    by ResourceId = tostring(_ResourceId), SubscriptionId, CallerIp = CallerIPAddress, Caller \
| take 5000";

/// Flow records reach the workspace up to an hour after the traffic, so they are picked by arrival.
/// Their internet addresses are in `DestPublicIps`; `DestIp` is blank for those flows.
pub const LA_EGRESS_15M_KQL: &str = "\
union isfuzzy=true \
  (AZFWApplicationRule | where TimeGenerated > ago(15m) | where Action =~ 'Allow' \
     | summarize LastTime = max(TimeGenerated) by Source = SourceIp, Destination = tostring(Fqdn), ResourceId = tostring(_ResourceId) \
     | extend Bytes = 0, Telemetry = 'azure_firewall'), \
  (AZFWNetworkRule | where TimeGenerated > ago(15m) | where Action =~ 'Allow' \
     | summarize LastTime = max(TimeGenerated) by Source = SourceIp, Destination = DestinationIp, ResourceId = tostring(_ResourceId) \
     | extend Bytes = 0, Telemetry = 'azure_firewall'), \
  (NTANetAnalytics | where TimeGenerated > ago(3h) and ingestion_time() > ago(15m) \
     | where FlowDirection =~ 'O' and FlowType in~ ('ExternalPublic', 'MaliciousFlow') \
     | extend P = split(TargetResourceId, '/') \
     | summarize Bytes = sum(BytesSrcToDest), LastTime = max(TimeGenerated) by Source = tostring(SrcIp), \
         Destination = coalesce(tostring(DestPublicIps), tostring(DestIp)), \
         ResourceId = iff(array_length(P) == 3 and TargetResourceType =~ 'VirtualNetwork', \
             strcat('/subscriptions/', P[0], '/resourceGroups/', P[1], '/providers/Microsoft.Network/virtualNetworks/', P[2]), \
             tostring(TargetResourceId)) \
     | extend Telemetry = 'vnet_flow_log') \
| take 5000";

pub const LA_APPSVC_HTTP_15M_KQL: &str = "\
AppServiceHTTPLogs \
| where TimeGenerated > ago(15m) \
| summarize Count = count() by ResourceId = tostring(_ResourceId) \
| take 5000";

/// Builds the 24h row-count health query for the policy's required tables (identifiers validated).
#[must_use]
pub fn build_table_health_24h_kql(tables: &[String]) -> Option<String> {
    let valid: Vec<&str> = tables
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty() && t.len() <= 64 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .collect();
    if valid.is_empty() {
        return None;
    }
    Some(format!(
        "union withsource=TableName isfuzzy=true {} | where TimeGenerated > ago(24h) | summarize Rows = count() by TableName",
        valid.join(", ")
    ))
}

/// Row cap a query can return: the trailing KQL `take N` bounded by the client-side cap.
/// `rows >= cap` for any single request means the result may be truncated.
#[must_use]
pub fn la_query_row_cap(kql: &str) -> usize {
    let lower = kql.to_ascii_lowercase();
    lower
        .rfind("| take ")
        .and_then(|i| {
            lower[i + 7..]
                .trim_start()
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse::<usize>().ok())
        })
        .unwrap_or(super::telemetry_source::MAX_LA_ROWS_PER_QUERY)
        .clamp(1, super::telemetry_source::MAX_LA_ROWS_PER_QUERY)
}

/// Controls whose evidence comes from a given LA source (truncation => those controls abstain).
#[must_use]
pub fn la_source_affected_controls(source: &str) -> &'static [&'static str] {
    match source {
        "la_azure_activity_10m" => engine::AZURE_ACTIVITY_DEPENDENT_CONTROLS,
        "la_app_service_audit_10m" => &["fdai.mon.pq-03"],
        "la_appsvc_http_15m" => &["fdai.mon.pq-01"],
        "la_signin_15m" => &["fdai.mon.ex-01", "fdai.mon.ex-02"],
        "la_risk_events_15m" => &["fdai.mon.ex-01"],
        "la_sp_signin_15m" => &["fdai.mon.ex-08"],
        "la_audit_15m" => &[
            "fdai.mon.ex-02", "fdai.mon.ex-07", "fdai.mon.ex-13", "fdai.mon.ex-14",
            "fdai.mon.ex-15",
        ],
        "la_keyvault_15m" => &["fdai.mon.ex-09"],
        "la_aoai_15m" => &["fdai.mon.ex-10"],
        "la_egress_15m" => &["fdai.mon.ex-04"],
        _ => &[],
    }
}

/// Deduplicates `AzureActivity` rows read from several workspaces (one subscription may route to
/// more than one): `EventDataId` first, else the rolling-ring identity
/// `(TimeGenerated, Caller, ResourceId, OperationNameValue)`. Returns `(rows, dropped)`.
#[must_use]
pub fn dedupe_activity_rows(rows: Vec<Value>) -> (Vec<Value>, usize) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    let mut dropped = 0_usize;
    for r in rows {
        let id = s(&r, "EventDataId").to_ascii_lowercase();
        let key = if id.is_empty() {
            format!(
                "ring|{}|{}|{}|{}",
                s(&r, "TimeGenerated"),
                s(&r, "Caller").to_ascii_lowercase(),
                lc_id(&s(&r, "ResourceId")),
                s(&r, "OperationNameValue").to_ascii_lowercase()
            )
        } else {
            format!("id|{id}")
        };
        if seen.insert(key) {
            out.push(r);
        } else {
            dropped += 1;
        }
    }
    (out, dropped)
}

// ---------------------------------------------------------------------------------------------
// Activity Log workspace coverage (weekly lane)
// ---------------------------------------------------------------------------------------------

/// ARG: Log Analytics workspace ARM id -> customerId (workspaces the identity can see).
pub const ARG_LOG_ANALYTICS_WORKSPACES_KQL: &str = "\
Resources \
| where type =~ 'microsoft.operationalinsights/workspaces' \
| project id, customerId = tostring(properties.customerId)";

/// ARM path for a subscription's diagnostic settings (`None` for an invalid subscription id).
#[must_use]
pub fn subscription_diagnostic_settings_path(subscription_id: &str) -> Option<String> {
    let sub = subscription_id.trim();
    (!sub.is_empty() && sub.len() <= 64 && sub.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| {
        format!("/subscriptions/{sub}/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview")
    })
}

/// Lowercased Log Analytics destination ARM ids from a subscription diagnostic-settings list
/// (settings without `workspaceId` — Event Hub / Storage only — or with every log disabled are
/// ignored).
#[must_use]
pub fn diagnostic_settings_la_workspaces(resp: &Value) -> Vec<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for setting in resp.get("value").and_then(Value::as_array).into_iter().flatten() {
        let props = setting.get("properties").unwrap_or(&Value::Null);
        let ws = props
            .get("workspaceId")
            .and_then(Value::as_str)
            .map(lc_id)
            .unwrap_or_default();
        if ws.is_empty() {
            continue;
        }
        let any_log_enabled = match props.get("logs").and_then(Value::as_array) {
            Some(logs) if !logs.is_empty() => logs
                .iter()
                .any(|l| l.get("enabled").and_then(Value::as_bool).unwrap_or(true)),
            _ => true,
        };
        if any_log_enabled {
            out.insert(ws);
        }
    }
    out.into_iter().collect()
}

/// ARG workspace rows -> `arm_id_lc -> customer_id_lc`.
#[must_use]
pub fn workspace_customer_id_map(rows: &[Value]) -> BTreeMap<String, String> {
    rows.iter()
        .filter_map(|r| {
            let id = lc_id(&s(r, "id"));
            let cid = s(r, "customerId").to_ascii_lowercase();
            (!id.is_empty() && is_valid_workspace_id(&cid)).then_some((id, cid))
        })
        .collect()
}

/// Classifies one subscription's Activity Log coverage.
///
/// - `diag`: diagnostic-settings list response, or the (sanitized) read error (fail closed =>
///   `unreadable`).
/// - `customer_ids`: ARG workspace ARM id -> customerId.
/// - `configured`: lowercased workspace customerIds FDAI reads; `readable`: the subset that
///   queried successfully.
#[must_use]
pub fn classify_activity_log_coverage(
    subscription_id: &str,
    diag: Result<&Value, &str>,
    customer_ids: &BTreeMap<String, String>,
    configured: &BTreeSet<String>,
    readable: &BTreeSet<String>,
) -> ActivityLogSubscriptionCoverage {
    let sub = subscription_id.trim().to_ascii_lowercase();
    let resp = match diag {
        Ok(v) => v,
        Err(_) => {
            return ActivityLogSubscriptionCoverage {
                subscription_id: sub,
                state: ActivityLogCoverageState::Unreadable,
                workspace_resource_ids: Vec::new(),
                detail: String::from("diagnostic_settings_read_failed"),
            };
        }
    };
    let workspaces = diagnostic_settings_la_workspaces(resp);
    if workspaces.is_empty() {
        return ActivityLogSubscriptionCoverage {
            subscription_id: sub,
            state: ActivityLogCoverageState::Unrouted,
            workspace_resource_ids: Vec::new(),
            detail: String::from("no_log_analytics_destination"),
        };
    }
    let mut detail = "workspace_not_visible";
    for ws in &workspaces {
        match customer_ids.get(ws) {
            Some(cid) if readable.contains(cid) => {
                return ActivityLogSubscriptionCoverage {
                    subscription_id: sub,
                    state: ActivityLogCoverageState::Covered,
                    workspace_resource_ids: workspaces,
                    detail: String::new(),
                };
            }
            Some(cid) if configured.contains(cid) => detail = "workspace_query_failed",
            Some(_) if detail != "workspace_query_failed" => detail = "workspace_not_configured",
            _ => {}
        }
    }
    ActivityLogSubscriptionCoverage {
        subscription_id: sub,
        state: ActivityLogCoverageState::Unreadable,
        workspace_resource_ids: workspaces,
        detail: String::from(detail),
    }
}

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

pub(crate) fn s(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(v)) => v.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn u(row: &Value, key: &str) -> u64 {
    match row.get(key) {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f.round() as u64))
            .unwrap_or(0),
        Some(Value::String(v)) => v.trim().parse::<f64>().map(|f| f.max(0.0).round() as u64).unwrap_or(0),
        _ => 0,
    }
}

fn opt_bool(row: &Value, key: &str) -> Option<bool> {
    match row.get(key) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(v)) => match v.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn ts(row: &Value, key: &str, fallback_ms: i64) -> i64 {
    crate::subscription_shield_collector::parse_iso8601_utc_ms(&s(row, key)).unwrap_or(fallback_ms)
}

/// Extracts the subscription GUID from an ARM resource ID.
#[must_use]
pub fn subscription_from_resource_id(resource_id: &str) -> String {
    let lower = resource_id.trim().to_ascii_lowercase();
    lower
        .strip_prefix("/subscriptions/")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("")
        .to_string()
}

fn lc_id(id: &str) -> String {
    id.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Formats UTC epoch-ms as `YYYY-MM-DDTHH:MM:SSZ` (Metrics `timespan`).
#[must_use]
pub fn format_iso_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        sod / 3_600,
        (sod % 3_600) / 60,
        sod % 60
    )
}

/// Last COMPLETE 15-minute window `[start, end)` before `now_ms`.
#[must_use]
pub fn last_complete_quarter_window(now_ms: i64) -> (i64, i64) {
    let q = super::baselines::QUARTER_HOUR_MS;
    let end = now_ms.div_euclid(q) * q;
    (end - q, end)
}

fn is_internet_open_prefix(prefix: &str) -> bool {
    matches!(
        prefix.trim().to_ascii_lowercase().as_str(),
        "*" | "any" | "internet" | "0.0.0.0/0" | "0.0.0.0" | "::/0"
    )
}

// ---------------------------------------------------------------------------------------------
// ARG rows -> ArgSecuritySnapshot (per subscription)
// ---------------------------------------------------------------------------------------------

/// Raw ARG result sets for one fast-lane generation.
#[derive(Clone, Debug, Default)]
pub struct ArgFastLaneRows {
    pub sites: Vec<Value>,
    pub basic_auth: Vec<Value>,
    pub subnets: Vec<Value>,
    pub nsg_and_fw: Vec<Value>,
    pub public_ips: Vec<Value>,
    pub paas_public: Vec<Value>,
    /// ARM `firewallRules` list fallback rows (`{id, subscriptionId, properties}`).
    pub sql_fw_fallback: Vec<Value>,
}

/// Builds one `ArgSecuritySnapshot` per configured subscription (subscriptions without rows get an
/// empty, but successfully observed, snapshot).
#[must_use]
pub fn build_arg_security_snapshots(
    subscriptions: &[String],
    rows: &ArgFastLaneRows,
) -> BTreeMap<String, ArgSecuritySnapshot> {
    let mut out: BTreeMap<String, ArgSecuritySnapshot> = subscriptions
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .map(|s| {
            (
                s.clone(),
                ArgSecuritySnapshot {
                    subscription_id: s,
                    ..ArgSecuritySnapshot::default()
                },
            )
        })
        .collect();
    let mut snap_for = |sub_raw: &str, id: &str| -> Option<String> {
        let mut sub = sub_raw.trim().to_ascii_lowercase();
        if sub.is_empty() {
            sub = subscription_from_resource_id(id);
        }
        if sub.is_empty() {
            return None;
        }
        out.entry(sub.clone()).or_insert_with(|| ArgSecuritySnapshot {
            subscription_id: sub.clone(),
            ..ArgSecuritySnapshot::default()
        });
        Some(sub)
    };
    let mut pending: Vec<(String, Box<dyn FnOnce(&mut ArgSecuritySnapshot)>)> = Vec::new();

    for r in &rows.sites {
        let id = s(r, "id");
        if id.is_empty() {
            continue;
        }
        let Some(sub) = snap_for(&s(r, "subscriptionId"), &id) else {
            continue;
        };
        let id_lc = lc_id(&id);
        let is_slot = s(r, "type").to_ascii_lowercase().contains("/slots");
        let stopped = s(r, "state").eq_ignore_ascii_case("stopped");
        let slot_name = id_lc.rsplit("/slots/").next().unwrap_or("").to_string();
        pending.push((
            sub,
            Box::new(move |snap: &mut ArgSecuritySnapshot| {
                if is_slot {
                    snap.slots.insert(id.clone(), slot_name);
                }
                if stopped {
                    snap.stopped_app_ids.insert(id_lc);
                }
            }),
        ));
    }

    let (scm, ftp) = super::arg_and_kudu::extract_basic_auth_map_from_arg_rows(&rows.basic_auth);
    for (parent, allow) in scm {
        let Some(sub) = snap_for("", &parent) else { continue };
        pending.push((sub, Box::new(move |snap| {
            snap.webapp_scm_basic_auth.insert(parent, allow);
        })));
    }
    for (parent, allow) in ftp {
        let Some(sub) = snap_for("", &parent) else { continue };
        pending.push((sub, Box::new(move |snap| {
            snap.webapp_ftp_basic_auth.insert(parent, allow);
        })));
    }

    for r in &rows.subnets {
        let vnet = s(r, "vnetId");
        let name = s(r, "subnetName");
        if vnet.is_empty() || name.is_empty() {
            continue;
        }
        let Some(sub) = snap_for(&s(r, "subscriptionId"), &vnet) else { continue };
        let key = format!("{}/subnets/{name}", vnet.trim_end_matches('/'));
        pending.push((sub, Box::new(move |snap| {
            snap.serverfarms_delegated_subnets.insert(key);
        })));
    }

    let fw_rows = rows.nsg_and_fw.iter().chain(rows.sql_fw_fallback.iter());
    for r in fw_rows {
        let id = s(r, "id");
        if id.is_empty() {
            continue;
        }
        let Some(sub) = snap_for(&s(r, "subscriptionId"), &id) else { continue };
        let ty = s(r, "type").to_ascii_lowercase();
        let props = r.get("properties").cloned().unwrap_or(Value::Null);
        if ty == "microsoft.network/networksecuritygroups" {
            let mut found = Vec::new();
            for rule in props
                .get("securityRules")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let rp = rule.get("properties").unwrap_or(rule);
                let allow = s(rp, "access").eq_ignore_ascii_case("allow");
                let inbound = s(rp, "direction").eq_ignore_ascii_case("inbound");
                if !allow || !inbound {
                    continue;
                }
                let single = s(rp, "sourceAddressPrefix");
                let plural: Vec<String> = rp
                    .get("sourceAddressPrefixes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let open = std::iter::once(single.clone())
                    .chain(plural)
                    .find(|p| is_internet_open_prefix(p));
                if let Some(prefix) = open {
                    let rule_id = {
                        let rid = s(rule, "id");
                        if rid.is_empty() {
                            format!("{}/securityRules/{}", id.trim_end_matches('/'), s(rule, "name"))
                        } else {
                            rid
                        }
                    };
                    found.push((rule_id, prefix));
                }
            }
            pending.push((sub, Box::new(move |snap| {
                for (k, v) in found {
                    snap.nsg_internet_allow_rules.insert(k, v);
                }
            })));
        } else if ty.ends_with("/firewallrules") {
            let start = s(&props, "startIpAddress");
            let end = s(&props, "endIpAddress");
            if is_internet_open_sql_fw(&start, &end) {
                pending.push((sub, Box::new(move |snap| {
                    snap.sql_open_firewall_rules.insert(id, (start, end));
                })));
            }
        }
    }

    for r in &rows.public_ips {
        let id = s(r, "id");
        if id.is_empty() {
            continue;
        }
        let Some(sub) = snap_for(&s(r, "subscriptionId"), &id) else { continue };
        pending.push((sub, Box::new(move |snap| {
            snap.public_ip_ids.insert(id);
        })));
    }
    for r in &rows.paas_public {
        let id = s(r, "id");
        if id.is_empty() {
            continue;
        }
        let Some(sub) = snap_for(&s(r, "subscriptionId"), &id) else { continue };
        let ty = s(r, "type").to_ascii_lowercase();
        pending.push((sub, Box::new(move |snap| {
            snap.paas_public_access_resources.insert(id, ty);
        })));
    }

    for (sub, apply) in pending {
        if let Some(snap) = out.get_mut(&sub) {
            apply(snap);
        }
    }
    out
}

/// Whether ARG returned zero `microsoft.sql/servers/firewallrules` rows (→ bounded ARM fallback).
#[must_use]
pub fn arg_missing_sql_firewall_rules(nsg_and_fw_rows: &[Value]) -> bool {
    !nsg_and_fw_rows
        .iter()
        .any(|r| s(r, "type").eq_ignore_ascii_case("microsoft.sql/servers/firewallrules"))
}

/// Maps an ARM `GET {server}/firewallRules` list response into ARG-shaped rows.
#[must_use]
pub fn arm_firewall_rules_to_rows(server_id: &str, resp: &Value) -> Vec<Value> {
    let sub = subscription_from_resource_id(server_id);
    resp.get("value")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|rule| {
            let id = s(rule, "id");
            (!id.is_empty()).then(|| {
                fdai_http_runtime::serde_json::json!({
                    "id": id,
                    "type": "microsoft.sql/servers/firewallrules",
                    "subscriptionId": sub,
                    "properties": rule.get("properties").cloned().unwrap_or(Value::Null),
                })
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Log Analytics rows -> engine samples
// ---------------------------------------------------------------------------------------------

/// `AzureActivity` rows -> `MandatoryArmEvent` (whitelisted scalar fields only).
#[must_use]
pub fn map_activity_rows_to_arm_events(rows: &[Value], now_ms: i64) -> Vec<MandatoryArmEvent> {
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let operation = s(r, "OperationNameValue");
        if operation.is_empty() {
            continue;
        }
        let resource_id = s(r, "ResourceId");
        let mut sub = s(r, "SubscriptionId").to_ascii_lowercase();
        if sub.is_empty() {
            sub = subscription_from_resource_id(&resource_id);
        }
        let role_def = s(r, "RoleDefinitionId");
        let nsg_prefixes: Vec<String> = fdai_http_runtime::serde_json::from_str::<Vec<String>>(
            &s(r, "NsgSourcePrefixes"),
        )
        .unwrap_or_default();
        let request_scalars = request_scalars_from_row(r, &operation);
        let json_column = |column: &str| {
            fdai_http_runtime::serde_json::from_str::<Value>(&s(r, column)).unwrap_or(Value::Null)
        };
        // A whole-group write carries its rules in one list instead of one rule at the top level.
        let (nsg_source_prefix, nsg_access, nsg_direction) =
            match engine::internet_open_nsg_source(&json_column("NsgSecurityRules")) {
                Some(source) => (source, String::from("Allow"), String::from("Inbound")),
                None => (s(r, "NsgSourcePrefix"), s(r, "NsgAccess"), s(r, "NsgDirection")),
            };
        let is_enabled_after = opt_bool(r, "IsEnabledAfter")
            .or_else(|| engine::diagnostic_logs_enabled(&json_column("DiagnosticLogs")));
        out.push(MandatoryArmEvent {
            request_scalars,
            timestamp_ms: ts(r, "TimeGenerated", now_ms),
            subscription_id: sub,
            caller: s(r, "Caller"),
            caller_object_id: s(r, "CallerOid"),
            caller_ip: s(r, "CallerIpAddress"),
            operation,
            resource_id,
            status: s(r, "ActivityStatusValue"),
            location: s(r, "Location"),
            role_definition: role_def
                .rsplit('/')
                .next()
                .unwrap_or(&role_def)
                .to_string(),
            target_principal_id: s(r, "PrincipalId"),
            is_new_resource: s(r, "StatusCode").eq_ignore_ascii_case("created"),
            pricing_tier: s(r, "PricingTier"),
            allow_basic_auth: opt_bool(r, "AllowBasicAuth"),
            deployment_model: s(r, "DeploymentModel"),
            deployment_capacity: s(r, "DeploymentCapacity").parse::<u64>().ok(),
            deployment_sku: s(r, "DeploymentSku"),
            nsg_source_prefix,
            nsg_source_prefixes: nsg_prefixes,
            nsg_access,
            nsg_direction,
            sql_fw_start_ip: s(r, "SqlFwStartIp"),
            sql_fw_end_ip: s(r, "SqlFwEndIp"),
            public_network_access: s(r, "PublicNetworkAccess"),
            network_acl_default_action: s(r, "NetworkAclDefaultAction"),
            allow_shared_key_access: opt_bool(r, "AllowSharedKeyAccess"),
            is_enabled_after,
            ..MandatoryArmEvent::default()
        });
    }
    out
}

/// Derives `resource_id_lc -> (caller, ip)` from the current Activity Log pull plus the rolling
/// ARM ring (newest event wins; current batch overrides history). Also attributes child keys
/// (e.g. `vnet/subnets/x`, `nsg/securityRules/y`) to the write that touched them.
#[must_use]
pub fn derive_caller_attributions(
    current: &[MandatoryArmEvent],
    ring: &[MandatoryArmEvent],
) -> BTreeMap<String, ResourceCallerAttribution> {
    let mut latest: BTreeMap<String, (i64, ResourceCallerAttribution)> = BTreeMap::new();
    for ev in ring.iter().chain(current.iter()) {
        let key = lc_id(&ev.resource_id);
        if key.is_empty() || ev.caller.trim().is_empty() {
            continue;
        }
        let attr = ResourceCallerAttribution {
            caller: ev.caller.trim().to_string(),
            caller_ip: ev.caller_ip.trim().to_string(),
        };
        match latest.get(&key) {
            Some((t, _)) if *t > ev.timestamp_ms => {}
            _ => {
                latest.insert(key, (ev.timestamp_ms, attr));
            }
        }
    }
    latest.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

/// `AppServiceAuditLogs` rows -> `AppDeploymentEvent`.
#[must_use]
pub fn map_app_service_audit_rows(rows: &[Value], now_ms: i64) -> Vec<AppDeploymentEvent> {
    rows.iter()
        .filter_map(|r| {
            let rid = s(r, "ResourceId");
            if rid.is_empty() {
                return None;
            }
            let proto = s(r, "Protocol").to_ascii_lowercase();
            let method = if proto.contains("ftp") {
                "ftp_deploy"
            } else if proto.contains("zip") || s(r, "OperationName").to_ascii_lowercase().contains("zip") {
                "zip_deploy"
            } else {
                "kudu_deploy"
            };
            Some(AppDeploymentEvent {
                subscription_id: subscription_from_resource_id(&rid),
                resource_id: rid,
                timestamp_ms: ts(r, "TimeGenerated", now_ms),
                caller: s(r, "User"),
                caller_ip: s(r, "UserAddress"),
                method: String::from(method),
            })
        })
        .collect()
}

#[must_use]
pub fn map_signin_rows(rows: &[Value], now_ms: i64) -> Vec<EntraSignInRecord> {
    rows.iter()
        .map(|r| EntraSignInRecord {
            timestamp_ms: ts(r, "TimeGenerated", now_ms),
            event_id: s(r, "Id"),
            user_principal_name: s(r, "UserPrincipalName"),
            ip_address: s(r, "IPAddress"),
            error_code: s(r, "ResultType").parse::<i64>().ok(),
            conditional_access_status: s(r, "ConditionalAccessStatus"),
            risk_state: s(r, "RiskState"),
            risk_level_during_signin: s(r, "RiskLevelDuringSignIn"),
            risk_detail: s(r, "RiskDetail"),
            country_or_region: s(r, "Location"),
            user_agent: s(r, "UserAgent"),
            client_app_used: s(r, "ClientAppUsed"),
            app_display_name: s(r, "AppDisplayName"),
            authentication_requirement: s(r, "AuthenticationRequirement"),
            app_id: s(r, "AppId"),
            resource_display_name: s(r, "ResourceDisplayName"),
            ..EntraSignInRecord::default()
        })
        .collect()
}

#[must_use]
pub fn map_risk_event_rows(rows: &[Value], now_ms: i64) -> Vec<EntraRiskEventSample> {
    rows.iter()
        .map(|r| EntraRiskEventSample {
            timestamp_ms: ts(r, "TimeGenerated", now_ms),
            user_principal_name: s(r, "UserPrincipalName"),
            ip_address: s(r, "IpAddress"),
            risk_event_type: s(r, "RiskEventType"),
            risk_level: s(r, "RiskLevel"),
            risk_state: s(r, "RiskState"),
        })
        .collect()
}

#[must_use]
pub fn map_sp_signin_rows(rows: &[Value], now_ms: i64) -> Vec<SpSignInSample> {
    rows.iter()
        .filter(|r| !s(r, "ServicePrincipalId").is_empty())
        .map(|r| SpSignInSample {
            timestamp_ms: ts(r, "TimeGenerated", now_ms),
            sp_id: s(r, "ServicePrincipalId"),
            source_ip: s(r, "IPAddress"),
            resource_name: s(r, "ResourceDisplayName"),
            baseline_sample_days: 0,
            is_managed_identity: opt_bool(r, "IsMi").unwrap_or(false),
        })
        .collect()
}

/// `AuditLogs` rows -> (CA policy events, SP credential/owner/consent events).
#[must_use]
pub fn map_audit_rows(
    rows: &[Value],
    now_ms: i64,
) -> (Vec<EntraCaPolicyAuditEvent>, Vec<EntraSpAuditEvent>) {
    let mut ca = Vec::new();
    let mut sp = Vec::new();
    for r in rows {
        let op = s(r, "OperationName");
        let op_lc = op.to_ascii_lowercase();
        let t = ts(r, "TimeGenerated", now_ms);
        if op_lc.contains("conditional access") {
            ca.push(EntraCaPolicyAuditEvent {
                timestamp_ms: t,
                actor: s(r, "Actor"),
                source_ip: s(r, "ActorIp"),
                policy_name: s(r, "TargetName"),
                operation: op,
                result_status: s(r, "Result"),
            });
        } else if SP_AUDIT_TERMS.iter().any(|t| op_lc.contains(t)) {
            sp.push(EntraSpAuditEvent {
                timestamp_ms: t,
                actor: s(r, "Actor"),
                source_ip: s(r, "ActorIp"),
                target_sp_id: s(r, "TargetId"),
                operation: op,
                result_status: s(r, "Result"),
            });
        }
    }
    (ca, sp)
}

/// `AuditLogs` operations that describe applications and service principals (`ex-07`).
const SP_AUDIT_TERMS: [&str; 6] = [
    "service principal",
    "application",
    "consent",
    "owner",
    "federated identity credential",
    "delegated permission grant",
];
/// `AuditLogs` operations that change directory roles, sign-in methods, or tenant trust.
const DIRECTORY_AUDIT_TERMS: [&str; 6] = [
    "member to role",
    "registered security info",
    "updated security info",
    "domain authentication",
    "federation settings",
    "cross-tenant",
];

/// `AuditLogs` rows for `ex-13`..`ex-15`.
#[must_use]
pub fn map_directory_audit_rows(rows: &[Value], now_ms: i64) -> Vec<EntraDirectoryAuditEvent> {
    rows.iter()
        .filter(|r| {
            let op = s(r, "OperationName").to_ascii_lowercase();
            DIRECTORY_AUDIT_TERMS.iter().any(|t| op.contains(t))
        })
        .map(|r| {
            let targets: Vec<Value> =
                fdai_http_runtime::serde_json::from_str(&s(r, "Targets")).unwrap_or_default();
            let is_role = |t: &&Value| s(t, "type").eq_ignore_ascii_case("role");
            // PIM records list the role first; the changed account is the first non-role target.
            let subject = targets.iter().find(|t| !is_role(t));
            let role_name = targets
                .iter()
                .filter_map(|t| t.get("modifiedProperties").and_then(Value::as_array))
                .flatten()
                .find(|p| s(p, "displayName").eq_ignore_ascii_case("Role.DisplayName"))
                .map(|p| s(p, "newValue"))
                .filter(|v| !v.trim_matches('"').is_empty())
                .or_else(|| targets.iter().find(is_role).map(|t| s(t, "displayName")))
                .unwrap_or_default();
            let subject_name = subject
                .map(|t| {
                    let upn = s(t, "userPrincipalName");
                    if upn.is_empty() { s(t, "displayName") } else { upn }
                })
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| s(r, "TargetName"));
            EntraDirectoryAuditEvent {
                timestamp_ms: ts(r, "TimeGenerated", now_ms),
                operation: s(r, "OperationName"),
                result: s(r, "Result"),
                result_reason: s(r, "ResultReason"),
                actor: s(r, "Actor"),
                actor_ip: s(r, "ActorIp"),
                target_id: subject.map(|t| s(t, "id")).filter(|v| !v.is_empty()).unwrap_or_else(|| s(r, "TargetId")),
                target_name: subject_name,
                role_name,
            }
        })
        .collect()
}

#[must_use]
pub fn map_keyvault_rows(rows: &[Value], now_ms: i64) -> Vec<KeyVaultAccessSample> {
    rows.iter()
        .filter(|r| !s(r, "ResourceId").is_empty())
        .map(|r| {
            let rid = s(r, "ResourceId");
            let mut sub = s(r, "SubscriptionId").to_ascii_lowercase();
            if sub.is_empty() {
                sub = subscription_from_resource_id(&rid);
            }
            KeyVaultAccessSample {
                timestamp_ms: ts(r, "LastTime", now_ms),
                vault_id: rid,
                subscription_id: sub,
                caller: s(r, "Caller"),
                caller_object_id: s(r, "CallerOid"),
                source_ip: s(r, "CallerIp"),
                secret_read_count: u(r, "Reads"),
                operation_name: s(r, "OperationName"),
                baseline_sample_days: None,
            }
        })
        .collect()
}

/// AOAI rows -> (per-resource usage samples with request/error totals, per-caller identity
/// samples with zero usage for new-IP / new-caller checks).
#[must_use]
pub fn map_aoai_rows(
    rows: &[Value],
    now_ms: i64,
) -> (Vec<AoaiUsageWindowSample>, Vec<AoaiUsageWindowSample>) {
    let mut per_resource: BTreeMap<String, AoaiUsageWindowSample> = BTreeMap::new();
    let mut per_caller = Vec::new();
    for r in rows {
        let rid = s(r, "ResourceId");
        if rid.is_empty() {
            continue;
        }
        let mut sub = s(r, "SubscriptionId").to_ascii_lowercase();
        if sub.is_empty() {
            sub = subscription_from_resource_id(&rid);
        }
        let t = ts(r, "LastTime", now_ms);
        let agg = per_resource.entry(lc_id(&rid)).or_insert_with(|| AoaiUsageWindowSample {
            timestamp_ms: t,
            resource_id: rid.clone(),
            subscription_id: sub.clone(),
            ..AoaiUsageWindowSample::default()
        });
        agg.timestamp_ms = agg.timestamp_ms.max(t);
        agg.total_requests = agg.total_requests.saturating_add(u(r, "Requests"));
        agg.http_401_count = agg.http_401_count.saturating_add(u(r, "E401"));
        agg.http_429_count = agg.http_429_count.saturating_add(u(r, "E429"));
        per_caller.push(AoaiUsageWindowSample {
            timestamp_ms: t,
            resource_id: rid,
            subscription_id: sub,
            caller_ip: s(r, "CallerIp"),
            caller_identity: s(r, "Caller"),
            ..AoaiUsageWindowSample::default()
        });
    }
    (per_resource.into_values().collect(), per_caller)
}

#[must_use]
pub fn map_egress_rows(rows: &[Value], now_ms: i64) -> Vec<EgressFlowSample> {
    rows.iter()
        .filter(|r| !s(r, "Destination").is_empty())
        .map(|r| {
            let rid = s(r, "ResourceId");
            let src = s(r, "Source");
            EgressFlowSample {
                timestamp_ms: ts(r, "LastTime", now_ms),
                source_resource_id: if src.is_empty() { rid.clone() } else { src },
                subscription_id: subscription_from_resource_id(&rid),
                destination: s(r, "Destination"),
                bytes_sent: u(r, "Bytes"),
                vnet_route_all_disabled: false,
                telemetry_source: s(r, "Telemetry"),
            }
        })
        .collect()
}

/// 24h table-health rows -> one entry per REQUIRED table (absent tables => 0 rows => silence).
#[must_use]
pub fn map_table_health_rows(required: &[String], rows: &[Value]) -> Vec<TelemetryTableHealth> {
    // Summed: each cross-workspace group returns its own per-table row.
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for r in rows {
        let c = counts.entry(s(r, "TableName").to_ascii_lowercase()).or_insert(0);
        *c = c.saturating_add(u(r, "Rows"));
    }
    required
        .iter()
        .map(|t| TelemetryTableHealth {
            table_name: t.clone(),
            subscription_id: String::new(),
            row_count_24h: counts.get(&t.to_ascii_lowercase()).copied().unwrap_or(0),
        })
        .collect()
}

#[must_use]
pub fn map_defender_rows(subscriptions: &[String], rows: &[Value]) -> Vec<DefenderPlanPosture> {
    let mut by_sub: BTreeMap<String, BTreeSet<String>> = subscriptions
        .iter()
        .map(|s| (s.trim().to_ascii_lowercase(), BTreeSet::new()))
        .collect();
    let mut seen_any = BTreeSet::new();
    for r in rows {
        let sub = s(r, "subscriptionId").to_ascii_lowercase();
        if sub.is_empty() {
            continue;
        }
        seen_any.insert(sub.clone());
        let entry = by_sub.entry(sub).or_default();
        if s(r, "tier").eq_ignore_ascii_case("standard") {
            entry.insert(s(r, "name"));
        }
    }
    by_sub
        .into_iter()
        .filter(|(sub, _)| seen_any.contains(sub))
        .map(|(subscription_id, plans)| DefenderPlanPosture {
            subscription_id,
            enabled_standard_plans: plans.into_iter().collect(),
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Metrics
// ---------------------------------------------------------------------------------------------

/// Builds the ARM-relative Azure Monitor Metrics GET path for a resource.
#[must_use]
pub fn build_metrics_path(resource_id: &str, metric_names: &str, start_ms: i64, end_ms: i64) -> String {
    format!(
        "{}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={}&aggregation=Total,Average&interval=PT15M&timespan={}/{}",
        resource_id.trim().trim_end_matches('/'),
        metric_names,
        format_iso_utc(start_ms),
        format_iso_utc(end_ms)
    )
}

/// Parses Metrics API response into `metric_name -> value` (sum of `total`, else last `average`).
#[must_use]
pub fn parse_metrics_totals(resp: &Value) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for m in resp.get("value").and_then(Value::as_array).into_iter().flatten() {
        let name = m
            .pointer("/name/value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let mut total = 0.0_f64;
        let mut any_total = false;
        let mut last_avg = None;
        for series in m.get("timeseries").and_then(Value::as_array).into_iter().flatten() {
            for point in series.get("data").and_then(Value::as_array).into_iter().flatten() {
                if let Some(t) = point.get("total").and_then(Value::as_f64) {
                    total += t;
                    any_total = true;
                }
                if let Some(a) = point.get("average").and_then(Value::as_f64) {
                    last_avg = Some(a);
                }
            }
        }
        let v = if any_total { total } else { last_avg.unwrap_or(0.0) };
        out.insert(name, v.max(0.0));
    }
    out
}

/// App Service inventory entry derived from ARG site rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppInventoryEntry {
    pub resource_id: String,
    pub subscription_id: String,
    pub is_slot: bool,
    pub is_stopped: bool,
    pub is_linux: bool,
    /// Flex Consumption function apps expose a different Azure Monitor metric set
    /// (no `Requests`/`BytesSent`/`CpuTime`/`AppConnections`), so the baseline lane must query
    /// function-execution counts instead.
    pub is_flex_consumption: bool,
    pub scm_host: String,
}

/// Metric names (`Requests,BytesSent` and `CpuTime,AppConnections`) for the two App Service
/// metric calls, or the function-execution counters (second call skipped) for Flex Consumption.
#[must_use]
pub fn app_metric_names(app: &AppInventoryEntry) -> (&'static str, Option<&'static str>) {
    if app.is_flex_consumption {
        ("OnDemandFunctionExecutionCount,AlwaysReadyFunctionExecutionCount", None)
    } else {
        ("Requests,BytesSent", Some("CpuTime,AppConnections"))
    }
}

/// Request-equivalent count from a parsed metric map (Flex: sum of function executions).
#[must_use]
pub fn app_requests_from_metrics(app: &AppInventoryEntry, m: &BTreeMap<String, f64>) -> u64 {
    let v = if app.is_flex_consumption {
        m.get("OnDemandFunctionExecutionCount").copied().unwrap_or(0.0)
            + m.get("AlwaysReadyFunctionExecutionCount").copied().unwrap_or(0.0)
    } else {
        m.get("Requests").copied().unwrap_or(0.0)
    };
    v.max(0.0).round() as u64
}

/// Builds App Service / slot inventory (with SCM host for Kudu) from `ARG_WEB_SITES_HOSTS_KQL` rows.
#[must_use]
pub fn build_app_inventory(rows: &[Value]) -> Vec<AppInventoryEntry> {
    let mut out = Vec::new();
    for r in rows {
        let id = s(r, "id");
        if id.is_empty() {
            continue;
        }
        let ty = s(r, "type").to_ascii_lowercase();
        if !ty.starts_with("microsoft.web/sites") {
            continue;
        }
        let kind = s(r, "kind").to_ascii_lowercase();
        let scm_host = r
            .get("enabledHostNames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|h| h.trim().to_ascii_lowercase())
            .find(|h| h.ends_with(".scm.azurewebsites.net"))
            .unwrap_or_default();
        let mut sub = s(r, "subscriptionId").to_ascii_lowercase();
        if sub.is_empty() {
            sub = subscription_from_resource_id(&id);
        }
        out.push(AppInventoryEntry {
            resource_id: id,
            subscription_id: sub,
            is_slot: ty.contains("/slots"),
            is_stopped: s(r, "state").eq_ignore_ascii_case("stopped"),
            is_linux: kind.contains("linux"),
            is_flex_consumption: s(r, "sku").eq_ignore_ascii_case("flexconsumption"),
            scm_host,
        });
    }
    out.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
    out.dedup_by(|a, b| a.resource_id.eq_ignore_ascii_case(&b.resource_id));
    out
}

/// Parses the `Count` per resource from `LA_APPSVC_HTTP_15M_KQL` rows.
#[must_use]
pub fn map_http_log_counts(rows: &[Value]) -> BTreeMap<String, u64> {
    rows.iter()
        .map(|r| (lc_id(&s(r, "ResourceId")), u(r, "Count")))
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// Kudu VFS listing entry -> metadata-only (`path`/`name`, `mtime`, `size`) row; never bodies.
#[must_use]
pub fn kudu_metadata_only(entries: &Value, prefix: &str) -> Vec<Value> {
    entries
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let name = e.get("name").and_then(Value::as_str)?.trim();
            if name.is_empty() {
                return None;
            }
            Some(fdai_http_runtime::serde_json::json!({
                "path": format!("{prefix}{name}"),
                "name": name,
                "mtime": e.get("mtime").cloned().unwrap_or(Value::Null),
                "size": e.get("size").cloned().unwrap_or(Value::Null),
            }))
        })
        .collect()
}
