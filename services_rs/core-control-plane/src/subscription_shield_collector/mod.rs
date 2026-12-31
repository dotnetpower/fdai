// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keyless Live Azure Subscription Security Collector (`Huginn`/`Heimdall` -> Subscription Shield).
//!
//! Queries Azure Resource Graph, Azure RBAC Role Assignments, and Azure Activity Log using
//! `fdai_http_runtime::KeylessAzureAdapter` (Managed Identity / Workload Identity OIDC / Azure CLI;
//! zero static keys) and parses raw ARM JSON into `AzureSubscriptionTelemetryBundle`.
//! Strictly read-only observation: never mutates any Azure resource.
#![deny(clippy::all)]

use crate::subscription_shield_gateway::{
    AzureNsgExposureRecord, AzureResourceGraphRecord, AzureRoleBindingRecord,
    AzureSubscriptionTelemetryBundle,
};
use fdai_contracts::azure_resource_hot_causal::{
    AzureReadOnlyProbeKind, AzureReadOnlyProbeOutcomeContract, AzureReadOnlyProbePlanContract,
};
use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const AZURE_ARM_BASE_URL: &str = "https://management.azure.com";
pub const AZURE_ARM_RESOURCE_SCOPE: &str = "https://management.azure.com/";
const MAX_ARM_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const ARM_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Canonical Azure Resource Graph KQL query collecting every security-relevant resource,
/// NSG exposure, policy assignment, Defender plan, and CanNotDelete lock across a subscription.
pub const SUBSCRIPTION_DEFENSE_KQL: &str = concat!(
    "Resources ",
    "| where type in~ (",
    "'microsoft.keyvault/vaults',",
    "'microsoft.dbforpostgresql/flexibleservers',",
    "'microsoft.dbformysql/flexibleservers',",
    "'microsoft.sql/servers',",
    "'microsoft.sql/managedinstances',",
    "'microsoft.azurearcdata/sqlserverinstances',",
    "'microsoft.documentdb/databaseaccounts',",
    "'microsoft.kusto/clusters',",
    "'microsoft.cache/redis',",
    "'microsoft.cache/redisenterprise',",
    "'microsoft.storage/storageaccounts',",
    "'microsoft.compute/disks',",
    "'microsoft.compute/snapshots',",
    "'microsoft.compute/restorepointcollections',",
    "'microsoft.containerservice/managedclusters',",
    "'microsoft.containerservice/managedclusters/agentpools',",
    "'microsoft.containerregistry/registries',",
    "'microsoft.cognitiveservices/accounts',",
    "'microsoft.cognitiveservices/accounts/deployments',",
    "'microsoft.machinelearningservices/workspaces/computes',",
    "'microsoft.compute/virtualmachines',",
    "'microsoft.app/containerapps',",
    "'microsoft.web/sites',",
    "'microsoft.apimanagement/service',",
    "'microsoft.network/networksecuritygroups',",
    "'microsoft.network/applicationsecuritygroups',",
    "'microsoft.network/applicationgateways',",
    "'microsoft.network/azurefirewalls',",
    "'microsoft.network/firewallpolicies',",
    "'microsoft.network/frontdoorwebapplicationfirewallpolicies',",
    "'microsoft.network/applicationgatewaywebapplicationfirewallpolicies',",
    "'microsoft.network/bastionhosts',",
    "'microsoft.network/vpngateways',",
    "'microsoft.network/virtualnetworkgateways',",
    "'microsoft.network/virtualhubs',",
    "'microsoft.network/privateendpoints',",
    "'microsoft.network/dnszones',",
    "'microsoft.network/routetables',",
    "'microsoft.operationalinsights/workspaces',",
    "'microsoft.insights/components',",
    "'microsoft.managedidentity/userassignedidentities',",
    "'microsoft.compute/virtualmachinescalesets',",
    "'microsoft.logic/workflows',",
    "'microsoft.automation/automationaccounts',",
    "'microsoft.datafactory/factories',",
    "'microsoft.network/natgateways',",
    "'microsoft.network/virtualnetworks',",
    "'microsoft.saas/resources',",
    "'microsoft.authorization/policyexemptions',",
    "'microsoft.machinelearningservices/workspaces',",
    "'microsoft.search/searchservices',",
    "'microsoft.servicebus/namespaces',",
    "'microsoft.eventhub/namespaces',",
    "'microsoft.eventgrid/namespaces',",
    "'microsoft.batch/batchaccounts',",
    "'microsoft.batch/batchaccounts/pools',",
    "'microsoft.databricks/workspaces',",
    "'microsoft.synapse/workspaces',",
    "'microsoft.app/managedenvironments',",
    "'microsoft.network/privatednszones',",
    "'microsoft.eventgrid/topics',",
    "'microsoft.eventgrid/systemtopics',",
    "'microsoft.dataprotection/backupvaults',",
    "'microsoft.recoveryservices/vaults',",
    "'microsoft.cdn/profiles',",
    "'microsoft.network/frontdoors',",
    "'microsoft.network/publicipaddresses',",
    "'microsoft.web/sites/slots',",
    "'microsoft.network/loadbalancers',",
    "'microsoft.codesigning/codesigningaccounts',",
    "'microsoft.purview/accounts',",
    "'microsoft.fabric/capacities',",
    "'microsoft.awsconnector/s3buckets',",
    "'microsoft.awsconnector/s3bucketpolicies',",
    "'microsoft.hybridconnectivity/publiccloudconnectors',",
    "'microsoft.devices/iothubs',",
    "'microsoft.devices/provisioningservices',",
    "'microsoft.digitaltwins/digitaltwinsinstances',",
    "'microsoft.signalrservice/signalr',",
    "'microsoft.maps/accounts',",
    "'microsoft.deviceupdate/accounts',",
    "'microsoft.videoindexer/accounts',",
    "'microsoft.appconfiguration/configurationstores',",
    "'microsoft.app/jobs',",
    "'microsoft.web/staticsites',",
    "'microsoft.communication/communicationservices',",
    "'microsoft.streamanalytics/streamingjobs',",
    "'microsoft.web/connections'",
    ") ",
    "| project id, type, name, location, sku, plan, resourceGroup, properties, identity, tags"
);

/// Canonical ARG query against `AuthorizationResources` for RBAC role assignments & custom role definitions.
pub const SUBSCRIPTION_AUTHORIZATION_KQL: &str = concat!(
    "AuthorizationResources ",
    "| where type in~ ('microsoft.authorization/roleassignments','microsoft.authorization/roledefinitions') ",
    "| project id, type, name, subscriptionId, resourceGroup, properties"
);

/// Canonical ARG query against `securityresources` for Defender for Cloud assessments & CVE/TVM sub-assessments.
pub const DEFENDER_ASSESSMENTS_KQL: &str = concat!(
    "securityresources ",
    "| where type in~ ('microsoft.security/assessments','microsoft.security/assessments/subassessments') ",
    "| where tostring(properties.status.code) =~ 'Unhealthy' ",
    "| project id, type, name, subscriptionId, resourceGroup, properties"
);

/// Canonical ARG query against `policyresources` for Azure Policy non-compliant states.
pub const POLICY_NONCOMPLIANT_KQL: &str = concat!(
    "policyresources ",
    "| where type =~ 'microsoft.policyinsights/policystates' ",
    "| where tostring(properties.complianceState) =~ 'NonCompliant' ",
    "| project id, type, name, subscriptionId, resourceGroup, properties"
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedResourceGraph {
    pub resources: Vec<AzureResourceGraphRecord>,
    pub nsg_exposures: Vec<AzureNsgExposureRecord>,
    pub azure_policy_guardrail_enabled: bool,
    pub defender_for_cloud_enabled: bool,
}


mod telemetry_parsers;
mod arm_probes;
mod arg_uami_pool;
mod open_world_delta;
mod open_world_tier2_fanout;
mod ransomware_delta_signals;
mod agentic_multi_surface;
mod live_extended_bridge;
mod activity_log_reads;
mod own_acts;
mod read_windows;
pub(crate) use read_windows::is_partial;
#[cfg(test)]
mod tests;

pub use telemetry_parsers::*;
pub use arm_probes::*;
pub use arg_uami_pool::*;
pub use open_world_delta::*;
pub use open_world_tier2_fanout::collect_live_arg_pool_changes_open_world_with_targets;
pub use ransomware_delta_signals::*;
pub use agentic_multi_surface::*;
pub use live_extended_bridge::*;
