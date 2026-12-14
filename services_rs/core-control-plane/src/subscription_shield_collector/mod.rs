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
    "'microsoft.sql/servers',",
    "'microsoft.documentdb/databaseaccounts',",
    "'microsoft.storage/storageaccounts',",
    "'microsoft.containerservice/managedclusters',",
    "'microsoft.containerregistry/registries',",
    "'microsoft.cognitiveservices/accounts',",
    "'microsoft.cognitiveservices/accounts/deployments',",
    "'microsoft.compute/virtualmachines',",
    "'microsoft.app/containerapps',",
    "'microsoft.web/sites',",
    "'microsoft.network/networksecuritygroups',",
    "'microsoft.operationalinsights/workspaces',",
    "'microsoft.managedidentity/userassignedidentities',",
    "'microsoft.compute/virtualmachinescalesets',",
    "'microsoft.logic/workflows',",
    "'microsoft.automation/automationaccounts',",
    "'microsoft.network/natgateways',",
    "'microsoft.network/virtualnetworks',",
    "'microsoft.saas/resources',",
    "'microsoft.authorization/policyexemptions',",
    "'microsoft.authorization/roledefinitions',",
    "'microsoft.machinelearningservices/workspaces',",
    "'microsoft.batch/batchaccounts/pools',",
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
    "'microsoft.network/loadbalancers'",
    ") ",
    "| project id, type, name, location, sku, plan, resourceGroup, properties, identity, tags ",
    "| limit 1000"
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
#[cfg(test)]
mod tests;

pub use telemetry_parsers::*;
pub use arm_probes::*;
pub use arg_uami_pool::*;
pub use open_world_delta::*;
pub use ransomware_delta_signals::*;
pub use agentic_multi_surface::*;
pub use live_extended_bridge::*;
