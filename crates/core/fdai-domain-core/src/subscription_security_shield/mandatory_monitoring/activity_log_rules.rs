// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Section 1 (`fdai.mon.al-01`..`al-21`) Activity Log evaluators & Section 3 #3 (`ex-03`)
//! correlated List-Key + prior RBAC Role Assignment (1-hop & 2-hop) detector.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::super::cross_plane_correlator::{
    extract_subscription_from_arm_id, ArmActivityRecord,
};
use super::managed_extensions::is_smart_detection_group;
use super::extended_control_rules::{
    extended_failed_recon_control_id, is_canceled_status, is_unchanged_write, push_unproven_abstention, request_scalar, UnprovenWrites,
    REQ_ALLOW_BLOB_PUBLIC_ACCESS, REQ_BODY_PRESENT, REQ_ENFORCEMENT_MODE, REQ_POLICY_EFFECT, REQ_READ_FROM_RESOURCE,
    REQ_ALSO_CHANGED_BY, REQ_REPLACED_BEFORE_READ,
};
use super::{
    contains_ci, is_kst_business_hours, is_kst_off_hours, is_new_ip_for_actor, lookup_ci_u64,
    MandatoryControlFinding, MandatoryEvaluationStatus, MandatoryMonitoringPolicy,
    MandatoryPriority, ONE_HOUR_MS, TEN_MINUTES_MS,
};

/// Built-in Azure Owner role definition GUID.
pub const OWNER_ROLE_DEF_GUID: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
/// Built-in Azure Contributor role definition GUID.
pub const CONTRIBUTOR_ROLE_DEF_GUID: &str = "b24988ac-6180-42a0-ab88-20f7382dd24c";
/// Built-in Azure User Access Administrator role definition GUID.
pub const USER_ACCESS_ADMIN_ROLE_DEF_GUID: &str = "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9";
/// Built-in Azure Role Based Access Control Administrator role definition GUID.
pub const RBAC_ADMIN_ROLE_DEF_GUID: &str = "f58310d9-a9f6-439a-9e8d-f62e7b41a168";
/// Built-in Azure Key Vault Administrator role definition GUID.
pub const KEY_VAULT_ADMIN_ROLE_DEF_GUID: &str = "00482a5a-887f-4fb3-b363-3b7fe8e74483";
/// Built-in Azure Cognitive Services OpenAI Contributor role definition GUID.
pub const AOAI_CONTRIBUTOR_ROLE_DEF_GUID: &str = "a001fd3d-188f-4b5d-821b-7da978bf7442";
/// Built-in Azure Website Contributor role definition GUID.
pub const WEBSITE_CONTRIBUTOR_ROLE_DEF_GUID: &str = "de139f84-1756-47ae-9be6-808fbbe84772";
/// Built-in Storage Account Key Operator Service Role GUID.
pub const STORAGE_KEY_OPERATOR_ROLE_DEF_GUID: &str = "81a9662b-bebf-436f-a333-f67b29880f12";

/// Built-in roles whose assignment `al-06` reports: ID and name. They may change everything, secrets, keys and
/// certificates, or the rights and identities of others. A custom role is reported by `al-13` when it is made.
const PRIVILEGED_ROLES: &[(&str, &str)] = &[
    (OWNER_ROLE_DEF_GUID, "Owner"),
    (CONTRIBUTOR_ROLE_DEF_GUID, "Contributor"),
    (USER_ACCESS_ADMIN_ROLE_DEF_GUID, "User Access Administrator"),
    (RBAC_ADMIN_ROLE_DEF_GUID, "Role Based Access Control Administrator"),
    (KEY_VAULT_ADMIN_ROLE_DEF_GUID, "Key Vault Administrator"),
    (AOAI_CONTRIBUTOR_ROLE_DEF_GUID, "Cognitive Services OpenAI Contributor"),
    (WEBSITE_CONTRIBUTOR_ROLE_DEF_GUID, "Website Contributor"),
    (STORAGE_KEY_OPERATOR_ROLE_DEF_GUID, "Storage Account Key Operator Service Role"),
    // Secrets, keys and certificates, also by the access policies of a vault or by new account keys.
    ("b86a8fe4-44ce-4948-aee5-eccb2c155cd7", "Key Vault Secrets Officer"),
    ("a4417e6f-fecd-4de8-b567-7b0420556985", "Key Vault Certificates Officer"),
    ("14b46e9e-c2b7-41b4-b07b-48a6ebf60603", "Key Vault Crypto Officer"),
    ("f25e0fa2-a7c8-4377-a976-54943a77a395", "Key Vault Contributor"),
    ("18500a29-7fe2-46b2-a342-b16a415e101d", "Managed HSM contributor"),
    ("44f0a1a8-6fea-4b35-980a-8ff50c487c97", "Operator Nexus Key Vault Writer Service Role (Preview)"),
    ("b78c5d69-af96-48a3-bf8d-a8b4d589de94", "Azure AI Administrator"),
    ("7859c0b0-0bb9-4994-bd12-cd529af7d646", "Azure Migrate Decide and Plan Expert"),
    ("17d1049b-9a84-46fb-8f53-869881c3d3ab", "Storage Account Contributor"),
    ("4f8fab4f-1852-4a58-a46a-8eaf358af14a", "Avere Contributor"),
    ("25fbc0a9-bd7c-42a3-aa1a-3b75d497ee68", "Cognitive Services Contributor"),
    ("14f26b53-9d80-4924-8141-f664426a48f6", "Cognitive Services Security Integration Admin"),
    // Rights and identities: they give roles, sign-in to an identity, or administrator rights inside a service.
    ("8b54135c-b56d-4d72-a534-26097cfdc8d8", "Key Vault Data Access Administrator"),
    ("e40ec5ca-96e0-45a2-b4ff-59039f2c2b59", "Managed Identity Contributor"),
    ("7e559ce2-48d7-4b27-9128-fa1b247f1308", "Managed Identity Federated Identity Credential Contributor"),
    ("ef318e2a-8334-4a05-9e4a-295a196c6a6e", "Azure Red Hat OpenShift Federated Credential"),
    ("b7e6dc6d-f1e8-4753-8033-0f276bb0955b", "Storage Blob Data Owner"),
    ("b1ff04bb-8a4e-4dc4-8eb5-8693973ce19b", "Azure Kubernetes Service RBAC Cluster Admin"),
    ("3498e952-d568-435e-9b2c-8d77e338d7f7", "Azure Kubernetes Service RBAC Admin"),
    ("0ab0b1a8-8aac-4efd-b8c2-3ee1fb270be8", "Azure Kubernetes Service Cluster Admin Role"),
    ("ed7f3fbd-7b88-4dd4-9017-9adb7ce333f8", "Azure Kubernetes Service Contributor Role"),
    ("92b92042-07d9-4307-87f7-36a593fc5850", "Azure File Sync Administrator"),
    ("bda0d508-adf1-4af0-9c28-88919fc3ae06", "Azure Stack HCI Administrator"),
    ("fd8ea4d5-6509-4db0-bada-356ab233b4fa", "Azure Migrate Owner"),
    ("fd8ea4d5-6509-4db0-bada-356ab233b4fb", "Azure Local Migrate Owner"),
    ("1cfa4eac-9a23-481c-a793-bfb6958e836b", "Azure Migrate Execute Expert"),
    ("1cfa4eac-9a23-481c-a793-bfb6958e836c", "Azure Local Migrate Execute Expert"),
    ("c914561b-1575-4601-af9c-a1356bf59818", "Azure Resilience Management Drills Administrator"),
    ("5a2ec2f1-2375-4950-9906-59ec1d979249", "Azure Resilience Management Drills Assets Administrator"),
    ("e4c7f620-39b8-4688-bba2-70dd82ef367b", "Azure Resilience Management Drills Target Resource Administrator"),
    ("a2b7cc47-30ec-462f-a2f4-9ac6e1c266af", "Azure Resilience Management Goals Administrator"),
];

/// Known built-in roles that may change none of that: ID and name.
const ORDINARY_ROLES: &[(&str, &str)] = &[
    ("acdd72a7-3385-48ef-bd42-f606fba81ae7", "Reader"),
    ("43d0d8ad-25c7-4714-9337-8ba259a9fe05", "Monitoring Reader"),
    ("73c42c96-874c-492b-b04d-ab87d138a893", "Log Analytics Reader"),
    ("72fafb9e-0641-4937-9268-a91bfd8191a3", "Cost Management Reader"),
    ("7f951dda-4ed3-4680-a7ca-43fe172d538d", "AcrPull"),
    ("4633458b-17de-408a-b874-0445c86b69e6", "Key Vault Secrets User"),
    ("5e0bd9bd-7b93-4f28-af87-19fc36ad61bd", "Cognitive Services OpenAI User"),
];

/// Name of a role that a person can read. A role that is not listed here keeps the last part of its ID.
#[must_use]
pub fn role_label(role_definition: &str) -> String {
    let id = role_definition.trim().trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let known = PRIVILEGED_ROLES.iter().chain(ORDINARY_ROLES).find(|(guid, _)| guid.eq_ignore_ascii_case(id));
    known.map_or(id, |(_, name)| name).to_string()
}

/// IDs of the known roles whose assignment `al-06` does not report under this policy. An unknown role is
/// never part of it.
#[must_use]
pub fn roles_without_admin_rights(policy: &MandatoryMonitoringPolicy) -> Vec<&'static str> {
    if policy.al06_alert_non_privileged_unallowlisted {
        return Vec::new();
    }
    ORDINARY_ROLES
        .iter()
        .filter(|(id, name)| !is_privileged_role(id, policy) && !is_privileged_role(name, policy))
        .map(|(id, _)| *id)
        .collect()
}

/// Exact (lowercase) Activity Log `OperationNameValue`s consumed by the `al-*` rules, `ex-03`, and
/// the `pq-02` caller-attribution join. The live collector pre-filters `AzureActivity` server-side
/// to this list (plus [`MANDATORY_ACTIVITY_LOG_OPERATION_SUFFIXES`]) so multi-workspace reads stay
/// bounded; `is_mandatory_activity_log_operation` mirrors the same KQL semantics (`in~` / `endswith`).
pub const MANDATORY_ACTIVITY_LOG_OPERATIONS: &[&str] = &[
    // al-01
    "microsoft.web/sites/publishxml/action",
    "microsoft.web/sites/slots/publishxml/action",
    // al-02: Azure writes the read to the Activity Log without `/action`, a caller, or an IP address.
    "microsoft.web/sites/listpublishingcredentials",
    "microsoft.web/sites/slots/listpublishingcredentials",
    "microsoft.web/sites/listpublishingcredentials/action",
    "microsoft.web/sites/slots/listpublishingcredentials/action",
    // al-03
    "microsoft.web/sites/config/list/action",
    "microsoft.web/sites/slots/config/list/action",
    "microsoft.web/sites/config/appsettings/list/action",
    "microsoft.web/sites/slots/config/appsettings/list/action",
    // al-04
    "microsoft.web/sites/host/listkeys/action",
    "microsoft.web/sites/host/default/listkeys/action",
    "microsoft.web/sites/slots/host/listkeys/action",
    "microsoft.web/sites/slots/host/default/listkeys/action",
    // al-05
    "microsoft.web/sites/start/action",
    "microsoft.web/sites/slots/start/action",
    // al-06 / ex-03 prior RBAC
    "microsoft.authorization/roleassignments/write",
    // al-07
    "microsoft.compute/virtualmachines/runcommand/action",
    "microsoft.compute/virtualmachines/extensions/write",
    "microsoft.compute/virtualmachinescalesets/virtualmachines/runcommand/action",
    "microsoft.compute/virtualmachinescalesets/extensions/write",
    "microsoft.compute/virtualmachinescalesets/virtualmachines/extensions/write",
    "microsoft.hybridcompute/machines/extensions/write",
    "microsoft.serialconsole/serialports/connect/action",
    // al-08 / al-10 (PaaS)
    "microsoft.cognitiveservices/accounts/write",
    // al-09
    "microsoft.web/sites/write",
    "microsoft.web/sites/slots/write",
    // al-10
    "microsoft.network/networksecuritygroups/securityrules/write",
    "microsoft.network/networksecuritygroups/write",
    "microsoft.network/publicipaddresses/write",
    "microsoft.storage/storageaccounts/write",
    "microsoft.keyvault/vaults/write",
    "microsoft.documentdb/databaseaccounts/write",
    "microsoft.sql/servers/write",
    "microsoft.dbforpostgresql/flexibleservers/write",
    "microsoft.dbformysql/flexibleservers/write",
    "microsoft.containerregistry/registries/write",
    "microsoft.servicebus/namespaces/write",
    "microsoft.eventhub/namespaces/write",
    // al-11
    "microsoft.compute/virtualmachines/runcommands/write",
    "microsoft.compute/virtualmachinescalesets/virtualmachines/runcommands/write",
    "microsoft.hybridcompute/machines/runcommands/write",
    // al-12
    "microsoft.authorization/elevateaccess/action",
    // al-13
    "microsoft.authorization/roledefinitions/write",
    // al-14
    "microsoft.insights/diagnosticsettings/delete",
    "microsoft.insights/diagnosticsettings/write",
    "microsoft.insights/activitylogalerts/delete",
    "microsoft.insights/activitylogalerts/write",
    "microsoft.insights/scheduledqueryrules/delete",
    "microsoft.insights/scheduledqueryrules/write",
    "microsoft.insights/actiongroups/delete",
    "microsoft.insights/actiongroups/write",
    "microsoft.insights/metricalerts/delete",
    "microsoft.insights/metricalerts/write",
    "microsoft.alertsmanagement/actionrules/delete",
    "microsoft.alertsmanagement/actionrules/write",
    // al-15
    "microsoft.authorization/policyassignments/delete",
    "microsoft.authorization/policyassignments/write",
    "microsoft.authorization/policyexemptions/write",
    "microsoft.authorization/policydefinitions/write",
    "microsoft.authorization/policydefinitions/versions/write",
    "microsoft.authorization/policysetdefinitions/write",
    // al-16
    "microsoft.authorization/locks/delete",
    // al-17
    "microsoft.security/pricings/write",
    "microsoft.security/defenderforstoragesettings/write",
    // al-18
    "microsoft.web/sites/basicpublishingcredentialspolicies/write",
    "microsoft.web/sites/slots/basicpublishingcredentialspolicies/write",
    // al-19
    "microsoft.cognitiveservices/accounts/listkeys/action",
    "microsoft.cognitiveservices/accounts/regeneratekey/action",
    // al-20
    "microsoft.cognitiveservices/accounts/deployments/write",
    "microsoft.quota/quotas/write",
    // al-21
    "microsoft.storage/storageaccounts/listkeys/action",
    "microsoft.storage/storageaccounts/listaccountsas/action",
    "microsoft.storage/storageaccounts/listservicesas/action",
    "microsoft.storage/storageaccounts/regeneratekey/action",
    // pq-02 caller attribution (subnet delegation drift)
    "microsoft.network/virtualnetworks/subnets/write",
    "microsoft.network/virtualnetworks/write",
    // al-22
    "microsoft.compute/disks/begingetaccess/action",
    "microsoft.compute/snapshots/begingetaccess/action",
    "microsoft.compute/restorepointcollections/restorepoints/retrievesasuris/action",
    "microsoft.compute/virtualmachinescalesets/disks/begingetaccess/action",
    "microsoft.compute/restorepointcollections/restorepoints/diskrestorepoints/begingetaccess/action",
    // al-23
    "microsoft.containerservice/managedclusters/listclusteradmincredential/action",
    "microsoft.containerservice/managedclusters/accessprofiles/listcredential/action",
    "microsoft.containerservice/managedclusters/runcommand/action",
    "microsoft.containerinstance/containergroups/containers/exec/action",
    "microsoft.app/containerapps/exec/action",
    // al-24
    "microsoft.recoveryservices/vaults/delete",
    "microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems/delete",
    "microsoft.dataprotection/backupvaults/delete",
    "microsoft.dataprotection/backupvaults/backupinstances/delete",
    "microsoft.recoveryservices/vaults/backupconfig/write",
    "microsoft.recoveryservices/vaults/write",
    "microsoft.dataprotection/backupvaults/write",
    // al-25
    "microsoft.keyvault/vaults/accesspolicies/write",
    "microsoft.keyvault/vaults/delete",
    "microsoft.keyvault/locations/deletedvaults/purge/action",
    "microsoft.keyvault/managedhsms/delete",
    // al-26
    "microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/write",
    // al-27
    "microsoft.managedservices/registrationassignments/write",
    "microsoft.managedservices/registrationdefinitions/write",
    // al-28
    "microsoft.automation/automationaccounts/runbooks/write",
    "microsoft.automation/automationaccounts/runbooks/publish/action",
    "microsoft.automation/automationaccounts/webhooks/write",
    "microsoft.resources/deploymentscripts/write",
    // al-29
    "microsoft.documentdb/databaseaccounts/listkeys/action",
    "microsoft.documentdb/databaseaccounts/regeneratekey/action",
    "microsoft.cache/redis/listkeys/action",
    "microsoft.servicebus/namespaces/authorizationrules/listkeys/action",
    "microsoft.eventhub/namespaces/authorizationrules/listkeys/action",
    "microsoft.containerregistry/registries/listcredentials/action",
    "microsoft.network/connections/sharedkey/action",
    "microsoft.network/vpngateways/vpnconnections/vpnlinkconnections/sharedkeys/default/listsharedkey/action",
    "microsoft.devices/iothubs/listkeys/action",
    "microsoft.devices/iothubs/iothubkeys/listkeys/action",
    "microsoft.devices/provisioningservices/listkeys/action",
    "microsoft.devices/provisioningservices/keys/listkeys/action",
    // al-30
    "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/delete",
    "microsoft.network/frontdoorwebapplicationfirewallpolicies/delete",
    "microsoft.network/azurefirewalls/delete",
    "microsoft.network/firewallpolicies/delete",
    "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/write",
    "microsoft.network/frontdoorwebapplicationfirewallpolicies/write",
    "microsoft.network/firewallpolicies/write",
    // al-31
    "microsoft.compute/virtualmachines/write",
    "microsoft.compute/virtualmachinescalesets/write",
    "microsoft.containerservice/managedclusters/agentpools/write",
    // al-32
    "microsoft.operationalinsights/workspaces/delete",
    "microsoft.operationalinsights/workspaces/purge/action",
    "microsoft.insights/datacollectionrules/delete",
    "microsoft.insights/datacollectionruleassociations/delete",
    "microsoft.operationalinsights/workspaces/write",
    "microsoft.operationalinsights/workspaces/tables/write",
    // Who changed the way to the internet (al-30)
    "microsoft.network/routetables/write",
    "microsoft.network/routetables/routes/write",
    // Machines on the way to the internet (al-30)
    "microsoft.network/networkvirtualappliances/delete",
    "paloaltonetworks.cloudngfw/firewalls/delete",
    "microsoft.compute/virtualmachines/delete",
    "microsoft.compute/virtualmachinescalesets/delete",
    "microsoft.network/loadbalancers/delete",
    // ex-12: the whole subscription
    "microsoft.subscription/cancel/action",
    // What ended an exposure (breach investigation)
    "microsoft.network/connections/sharedkey/write",
    "microsoft.network/vpngateways/vpnconnections/vpnlinkconnections/sharedkeys/default/write",
    "microsoft.containerservice/managedclusters/rotateclustercertificates/action",
    "microsoft.web/sites/newpassword/action",
    "microsoft.web/sites/slots/newpassword/action",
];

/// Lowercase `OperationNameValue` suffixes consumed generically (`al-10` DB firewall rules on any
/// SQL/PostgreSQL/MySQL provider, `ex-03` key/SAS enumeration on any provider, the end of an exposure, `ex-12` deletion of
/// any resource type).
pub const MANDATORY_ACTIVITY_LOG_OPERATION_SUFFIXES: &[&str] = &[
    "/firewallrules/write",
    "/listkeys/action",
    "/regeneratekey/action",
    "/listaccountsas/action",
    "/listservicesas/action",
    "/listpublishingcredentials/action",
    "/regeneratekeys/action",
    "/regeneratecredential/action",
    "/regeneratesharedkey/action",
    "/listsecrets/action",
    "/listconnectionstrings/action",
    "/listcredential/action",
    "/listcredentials/action",
    "/listadminkeys/action",
    // al-17: the protection of one database, server, or account
    "/advancedthreatprotectionsettings/write",
    "/securityalertpolicies/write",
    "/listsas/action",
    "/sharedkeys/action",
    "/listclusterusercredential/action",
    "/begingetaccess/action",
    "/endgetaccess/action",
    "/delete",
];

/// `true` when `operation` passes the server-side `AzureActivity` pre-filter (`in~` exact list or a
/// case-insensitive `endswith` suffix), i.e. the live collector will deliver it to the rules.
#[must_use]
pub fn is_mandatory_activity_log_operation(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    !op.is_empty()
        && (MANDATORY_ACTIVITY_LOG_OPERATIONS.contains(&op.as_str())
            || MANDATORY_ACTIVITY_LOG_OPERATION_SUFFIXES
                .iter()
                .any(|s| op.ends_with(s)))
}

/// Operations that the rules read only to name the caller of a drift finding, without judging them.
const ATTRIBUTION_ONLY_OPERATIONS: &[&str] = &[
    "microsoft.network/virtualnetworks/write",
    "microsoft.network/virtualnetworks/subnets/write",
    "microsoft.network/routetables/write",
    "microsoft.network/routetables/routes/write",
    // Judged only for machines known to be a firewall.
    "microsoft.compute/virtualmachines/delete",
    "microsoft.compute/virtualmachinescalesets/delete",
    "microsoft.network/loadbalancers/delete",
    // They end an exposure; the breach investigation follows them.
    "microsoft.network/connections/sharedkey/write",
    "microsoft.network/vpngateways/vpnconnections/vpnlinkconnections/sharedkeys/default/write",
    "microsoft.containerservice/managedclusters/rotateclustercertificates/action",
    "microsoft.web/sites/newpassword/action",
    "microsoft.web/sites/slots/newpassword/action",
];

/// `true` when a control judges `operation` itself, from its request, caller and time. A detector that
/// knows only the operation name must not raise a second alert for the same act.
#[must_use]
pub fn is_judged_activity_operation(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    MANDATORY_ACTIVITY_LOG_OPERATIONS.contains(&op.as_str()) && !ATTRIBUTION_ONLY_OPERATIONS.contains(&op.as_str())
}

/// `true` when an Activity Log record says that something happened. Azure writes several records for
/// one operation; the ones that open it, and a refused or cancelled request, changed nothing.
#[must_use]
pub fn activity_took_effect(status: &str) -> bool {
    !(is_non_terminal_status(status) || is_failed_status(status) || is_canceled_status(status))
}

/// Why a network write abstains: the Activity Log record came without its request body.
const REASON_NO_REQUEST_BODY: &str = "request_body_missing";

/// Minimum IPv4 range span (`/8` = 16,777,216 addresses) treated as overly broad internet exposure.
const WIDE_IPV4_EXPOSURE_SPAN: u64 = 16_777_216;

/// Enriched ARM Activity Log event carrying contextual attributes needed by the `al-*` rules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryArmEvent {
    pub timestamp_ms: i64,
    pub subscription_id: String,
    pub caller: String,
    /// Optional Entra Object ID (GUID) of the caller for 2-hop RBAC->listKeys correlation on human UPNs.
    #[serde(default)]
    pub caller_object_id: String,
    pub caller_ip: String,
    pub operation: String,
    pub resource_id: String,
    pub status: String,
    /// Optional resource region (for `al-08` AOAI/Cognitive creation).
    #[serde(default)]
    pub location: String,
    /// Optional role definition GUID or role name (for `al-06`).
    #[serde(default)]
    pub role_definition: String,
    /// Optional target principal ID receiving a role assignment (for 2-hop `ex-03` correlation).
    #[serde(default)]
    pub target_principal_id: String,
    /// Optional prior App Service state such as `Stopped` (for `al-05`).
    #[serde(default)]
    pub site_state_before: String,
    /// True when the write created a brand-new resource (for `al-09`, `al-10`).
    #[serde(default)]
    pub is_new_resource: bool,
    /// Optional Defender pricing tier written by `pricings/write` (for `al-17`).
    #[serde(default)]
    pub pricing_tier: String,
    /// Optional `allow` boolean written by `basicPublishingCredentialsPolicies/write` (for `al-18`).
    #[serde(default)]
    pub allow_basic_auth: Option<bool>,
    /// Optional AOAI model name written by `deployments/write` (for `al-20`).
    #[serde(default)]
    pub deployment_model: String,
    /// Optional AOAI deployment capacity (TPM/PTU) (for `al-20`).
    #[serde(default)]
    pub deployment_capacity: Option<u64>,
    /// Optional AOAI deployment SKU name (`Standard`, `GlobalStandard`, `ProvisionedManaged`, ...) (for `al-20`).
    #[serde(default)]
    pub deployment_sku: String,
    /// Optional NSG singular source address prefix (`*`, `Any`, `Internet`, `0.0.0.0/0`).
    #[serde(default)]
    pub nsg_source_prefix: String,
    /// Optional NSG plural `sourceAddressPrefixes` list (closes plural-field bypass).
    #[serde(default)]
    pub nsg_source_prefixes: Vec<String>,
    /// Optional NSG access (`Allow` / `Deny`).
    #[serde(default)]
    pub nsg_access: String,
    /// Optional NSG direction (`Inbound` / `Outbound`; Outbound is excluded from inbound exposure).
    #[serde(default)]
    pub nsg_direction: String,
    /// Optional SQL/Postgres/MySQL firewall start/end IPv4 range.
    #[serde(default)]
    pub sql_fw_start_ip: String,
    #[serde(default)]
    pub sql_fw_end_ip: String,
    /// Optional PaaS `publicNetworkAccess` value (`Enabled` / `Disabled`) for `al-10`.
    #[serde(default)]
    pub public_network_access: String,
    /// Optional PaaS `networkAcls.defaultAction` value (`Allow` / `Deny`) for `al-10`.
    #[serde(default)]
    pub network_acl_default_action: String,
    /// Optional Storage `allowSharedKeyAccess` boolean for `al-21`.
    #[serde(default)]
    pub allow_shared_key_access: Option<bool>,
    /// Optional `enabled` boolean after alert/diagnostic write (for `al-14` defense evasion).
    #[serde(default)]
    pub is_enabled_after: Option<bool>,
    /// Whitelisted request-body scalars keyed by the `REQ_*` constants (`al-10`, `al-24`, `al-26`,
    /// `al-30`..`al-32`). A key is absent when the Activity Log record did not carry the value.
    #[serde(default)]
    pub request_scalars: BTreeMap<String, String>,
    /// Azure's ID of the whole operation, kept for deletions only (`ex-12`). Services that clean up for a
    /// person's deletion carry the ID of that deletion.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub correlation_id: String,
}

impl From<&ArmActivityRecord> for MandatoryArmEvent {
    fn from(r: &ArmActivityRecord) -> Self {
        Self {
            timestamp_ms: r.timestamp_ms,
            subscription_id: r.subscription_id.clone(),
            caller: r.caller.clone(),
            caller_ip: r.caller_ip.clone(),
            operation: r.operation.clone(),
            resource_id: r.resource_id.clone(),
            status: r.status.clone(),
            location: r.location.clone(),
            role_definition: r.role_definition_id.clone(),
            site_state_before: r.site_state_before.clone(),
            is_new_resource: r.is_new_resource,
            pricing_tier: r.pricing_tier.clone(),
            allow_basic_auth: r.allow_basic_auth,
            deployment_model: r.deployment_model.clone(),
            deployment_capacity: r.deployment_capacity,
            deployment_sku: r.deployment_sku.clone(),
            ..Self::default()
        }
    }
}

/// Weighted combination of the three contextual key-lookup signals used by `al-04` / `al-19`
/// (non-allowlisted caller, new source IP, 10-minute repetition).
///
/// Returns `None` when no signal fired. A single weak signal from an allowlisted caller (only a
/// new IP, or only repetition) is reported at `Medium`; a non-allowlisted caller or two or more
/// co-occurring signals escalate to `High`.
fn weighted_key_lookup_priority(
    non_allowed: bool,
    new_ip: bool,
    repeated: bool,
) -> Option<(MandatoryPriority, u8)> {
    let score = u8::from(non_allowed) + u8::from(new_ip) + u8::from(repeated);
    if score == 0 {
        return None;
    }
    let priority = if non_allowed || score >= 2 {
        MandatoryPriority::High
    } else {
        MandatoryPriority::Medium
    };
    Some((priority, score))
}

/// `true` when an Activity Log record says that the request was refused or ended with an error.
#[must_use]
pub fn is_failed_activity(status: &str) -> bool {
    is_failed_status(status)
}

pub(super) fn is_failed_status(status: &str) -> bool {
    let s = status.trim().to_ascii_lowercase();
    s == "failed" || s == "failure" || s == "denied" || s == "forbidden" || s == "unauthorized"
}

/// Azure Activity Log emits intermediate lifecycle records (`Started` -> `Accepted` -> `Succeeded`)
/// for async ARM operations. Skipping non-terminal records prevents triple-counting a single call
/// as a `count_10m >= 3` repetition burst (BUG-05).
pub(super) fn is_non_terminal_status(status: &str) -> bool {
    let s = status.trim().to_ascii_lowercase();
    matches!(
        s.as_str(),
        "start" | "started" | "accept" | "accepted" | "inprogress" | "in_progress" | "running" | "submitted"
    )
}

pub(super) fn resolve_sub(ev: &MandatoryArmEvent) -> String {
    if !ev.subscription_id.trim().is_empty() {
        ev.subscription_id.trim().to_string()
    } else {
        extract_subscription_from_arm_id(&ev.resource_id)
    }
}

/// `al-15` for a policy assignment write. A mode other than `Default` stops the guardrail from
/// blocking, so it alerts for every caller. A write that keeps `Default`, or whose mode is not in the
/// record, is a Medium review unless CI/CD made it. CI/CD with an unknown mode abstains.
fn push_policy_assignment_write(
    out: &mut Vec<MandatoryControlFinding>,
    ev: &MandatoryArmEvent,
    is_ci: bool,
) {
    let mode = request_scalar(ev, REQ_ENFORCEMENT_MODE);
    // An existing assignment that no longer blocks is weaker; a new one that only reports is not.
    let effect = request_scalar(ev, REQ_POLICY_EFFECT)
        .filter(|e| ["audit", "auditifnotexists", "disabled"].iter().any(|w| e.eq_ignore_ascii_case(w)))
        .filter(|_| !ev.is_new_resource);
    let enforced = mode.is_some_and(|m| m.eq_ignore_ascii_case("default")) && effect.is_none();
    if enforced && is_ci {
        return;
    }
    let weakened = effect.is_some() || mode.is_some() && !enforced;
    let shown = mode.unwrap_or("unknown");
    push_violation(
        out,
        "fdai.mon.al-15",
        if weakened { MandatoryPriority::High } else { MandatoryPriority::Medium },
        weakened,
        ev,
        format!("Azure Policy assignment created or changed (enforcementMode={shown})"),
        format!("정책 할당이 생성되거나 변경되었습니다 (enforcementMode={shown})."),
        vec![
            format!("op={}", ev.operation),
            format!("{REQ_ENFORCEMENT_MODE}={shown}"),
            format!("{REQ_POLICY_EFFECT}={}", effect.unwrap_or("not_weakened")),
            format!("is_ci={is_ci}"),
        ],
    );
    if mode.is_none() && effect.is_none() && is_ci {
        if let Some(f) = out.last_mut() {
            f.status = MandatoryEvaluationStatus::Abstained;
            f.severity = AttackPathSeverity::Low;
            f.evidence.push(format!("abstain_reason=request_scalar_missing:{REQ_ENFORCEMENT_MODE}"));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_violation(
    out: &mut Vec<MandatoryControlFinding>,
    control_id: &str,
    priority: MandatoryPriority,
    direct_sms: bool,
    ev: &MandatoryArmEvent,
    title_en: String,
    title_ko: String,
    mut evidence: Vec<String>,
) {
    if let Some(other) = request_scalar(ev, REQ_ALSO_CHANGED_BY) {
        evidence.push(format!("{REQ_ALSO_CHANGED_BY}={other}"));
    }
    out.push(MandatoryControlFinding {
        control_id: control_id.to_string(),
        priority,
        severity: priority.to_attack_path_severity(),
        channel: priority.default_channel(),
        direct_azure_alert_sms: direct_sms,
        status: MandatoryEvaluationStatus::Violated,
        actor: ev.caller.clone(),
        source_ip: ev.caller_ip.clone(),
        target_resource: ev.resource_id.clone(),
        subscription_id: resolve_sub(ev),
        event_time_ms: ev.timestamp_ms,
        title_en,
        title_ko,
        evidence,
        governance_proposal_hint: None,
    });
}

/// Parses a dotted IPv4 string into its big-endian `u32` representation.
pub(crate) fn parse_ipv4_u32(ip: &str) -> Option<u32> {
    let mut parts = ip.trim().split('.');
    let a = parts.next()?.parse::<u8>().ok()?;
    let b = parts.next()?.parse::<u8>().ok()?;
    let c = parts.next()?.parse::<u8>().ok()?;
    let d = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(u32::from_be_bytes([a, b, c, d]))
}

/// Returns `true` when `ip` falls inside IPv4 `cidr` (e.g. `10.0.0.0/8` or exact IP `203.0.113.5`).
#[must_use]
pub fn ipv4_in_cidr(ip: &str, cidr: &str) -> bool {
    let Some(ip_val) = parse_ipv4_u32(ip) else {
        return false;
    };
    let c = cidr.trim();
    if let Some((net_str, prefix_str)) = c.split_once('/') {
        let Some(net_val) = parse_ipv4_u32(net_str) else {
            return false;
        };
        let Ok(prefix) = prefix_str.trim().parse::<u32>() else {
            return false;
        };
        if prefix > 32 {
            return false;
        }
        if prefix == 0 {
            return true;
        }
        let mask = u32::MAX << (32 - prefix);
        (ip_val & mask) == (net_val & mask)
    } else {
        parse_ipv4_u32(c) == Some(ip_val)
    }
}

fn is_private_or_reserved_ipv4(ip_val: u32) -> bool {
    let first = (ip_val >> 24) as u8;
    let second = ((ip_val >> 16) & 0xFF) as u8;
    first == 10
        || first == 127
        || (first == 100 && (64..=127).contains(&second))
        || (first == 172 && (16..=31).contains(&second))
        || (first == 192 && second == 168)
}

/// Whether a source prefix opens a rule to (almost) the whole internet.
#[must_use]
pub fn is_internet_open_nsg_prefix(prefix: &str) -> bool {
    let p = prefix.trim().to_ascii_lowercase();
    if matches!(
        p.as_str(),
        "*" | "any" | "internet" | "0.0.0.0/0" | "0.0.0.0" | "::/0"
    ) {
        return true;
    }
    if let Some((net, bits_str)) = p.split_once('/') {
        if let Some(net_val) = parse_ipv4_u32(net) {
            if let Ok(bits) = bits_str.parse::<u8>() {
                // Exclude RFC1918/loopback/CGNAT private CIDRs (e.g. 10.0.0.0/8) while catching
                // internet-wide bypasses like 0.0.0.0/1, 128.0.0.0/1, or public <= /8 blocks (BUG-06).
                if bits == 0 {
                    return true;
                }
                if bits <= 8 && !is_private_or_reserved_ipv4(net_val) {
                    return true;
                }
            }
        }
    }
    false
}

/// First internet-wide source of one NSG rule, when the rule allows inbound traffic. An omitted
/// direction or access counts as inbound and allowed.
fn internet_open_rule_source<'a>(
    direction: &str,
    access: &str,
    mut sources: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let access = access.trim();
    if direction.trim().eq_ignore_ascii_case("outbound")
        || !(access.is_empty() || access.eq_ignore_ascii_case("allow"))
    {
        return None;
    }
    sources
        .find(|p| is_internet_open_nsg_prefix(p))
        .map(|p| p.trim().to_string())
}

fn is_internet_open_nsg_event(ev: &MandatoryArmEvent) -> Option<String> {
    let sources = std::iter::once(ev.nsg_source_prefix.as_str())
        .chain(ev.nsg_source_prefixes.iter().map(String::as_str));
    internet_open_rule_source(&ev.nsg_direction, &ev.nsg_access, sources)
}

/// Internet-wide source of the first inbound allow rule in `properties.securityRules` of a
/// `networkSecurityGroups/write` request body. The whole group is written at once, so its rules never
/// appear as `securityRules/write` events.
#[must_use]
pub fn internet_open_nsg_source(security_rules: &Value) -> Option<String> {
    security_rules.as_array()?.iter().find_map(|rule| {
        let p = rule.get("properties").unwrap_or(rule);
        let text = |key: &str| p.get(key).and_then(Value::as_str).unwrap_or("");
        let plural = p.get("sourceAddressPrefixes").and_then(Value::as_array);
        let sources = std::iter::once(text("sourceAddressPrefix"))
            .chain(plural.into_iter().flatten().filter_map(Value::as_str));
        internet_open_rule_source(text("direction"), text("access"), sources)
    })
}

/// Whether a `diagnosticSettings/write` keeps logging on, from `properties.logs`. `None` when the
/// body has no log list. Turning off every audit category counts as disabled even when other
/// categories stay on, because the audit trail is what a defense evasion removes.
#[must_use]
pub fn diagnostic_logs_enabled(logs: &Value) -> Option<bool> {
    let logs = logs.as_array()?;
    let is_audit = |entry: &Value| {
        ["category", "categoryGroup"].iter().any(|key| {
            let name = entry
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            name.contains("audit")
                || matches!(name.as_str(), "alllogs" | "administrative" | "security" | "policy")
        })
    };
    let is_on = |entry: &Value| entry.get("enabled").and_then(Value::as_bool) == Some(true);
    let audit_listed = logs.iter().any(is_audit);
    Some(logs.iter().any(|e| is_on(e) && (!audit_listed || is_audit(e))))
}

/// `true` when the Activity Log record carried its request body, so an absent field means the caller
/// did not set it rather than that Azure left the body out.
fn has_request_body(ev: &MandatoryArmEvent) -> bool {
    if request_scalar(ev, REQ_READ_FROM_RESOURCE).is_some() || request_scalar(ev, REQ_REPLACED_BEFORE_READ).is_some() {
        return false;
    }
    request_scalar(ev, REQ_BODY_PRESENT).is_some()
        || !ev.request_scalars.is_empty()
        || ev.allow_shared_key_access.is_some()
        || !ev.location.trim().is_empty()
}

/// Detects internet-open SQL/PostgreSQL/MySQL firewall rules, including `0.0.0.0..0.0.0.0`
/// (Allow Azure Services), `0.0.0.0..255.255.255.255`, and wide bypass ranges such as
/// `0.0.0.1..255.255.255.254` (any IPv4 range covering >= `/8` = 16,777,216 addresses).
#[must_use]
pub fn is_internet_open_sql_fw(start_ip: &str, end_ip: &str) -> bool {
    let s = start_ip.trim();
    let e = end_ip.trim();
    if s.is_empty() && e.is_empty() {
        return false;
    }
    // 0.0.0.0 - 0.0.0.0 (Allow Azure services) or 0.0.0.0 with omitted end
    if s == "0.0.0.0" && (e == "255.255.255.255" || e == "0.0.0.0" || e.is_empty()) {
        return true;
    }
    if let (Some(start_u32), Some(end_u32)) = (parse_ipv4_u32(s), parse_ipv4_u32(e)) {
        if end_u32 >= start_u32 {
            let span = u64::from(end_u32) - u64::from(start_u32) + 1;
            return span >= WIDE_IPV4_EXPOSURE_SPAN;
        }
    }
    false
}

fn extract_slot_name(resource_id: &str) -> Option<&str> {
    let lower = resource_id.to_ascii_lowercase();
    let marker = "/slots/";
    let idx = lower.find(marker)?;
    let tail = &resource_id[idx + marker.len()..];
    let name = tail.split('/').next().unwrap_or("").trim();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn is_privileged_role(role_def: &str, policy: &MandatoryMonitoringPolicy) -> bool {
    let r = role_def.trim().to_ascii_lowercase();
    if r.is_empty() {
        return false;
    }
    if PRIVILEGED_ROLES.iter().any(|(id, name)| r.contains(id) || r.eq_ignore_ascii_case(name))
        || r.contains("소유자")
        || r.contains("기여자")
    {
        return true;
    }
    policy.extra_privileged_role_definitions.iter().any(|extra| {
        let e = extra.trim().to_ascii_lowercase();
        !e.is_empty() && (r == e || r.contains(&e))
    })
}

fn count_events_in_window(timestamps: &[i64], ts: i64, window_ms: i64) -> usize {
    timestamps
        .iter()
        .filter(|&&t| t <= ts && ts.saturating_sub(t) <= window_ms)
        .count()
}

fn is_publishxml_op(op: &str) -> bool {
    op.contains("microsoft.web/sites/publishxml/action")
        || op.contains("microsoft.web/sites/slots/publishxml/action")
}

fn is_list_pub_creds_op(op: &str) -> bool {
    op.contains("microsoft.web/sites/listpublishingcredentials")
        || op.contains("microsoft.web/sites/slots/listpublishingcredentials")
}

fn is_config_list_op(op: &str) -> bool {
    op.contains("microsoft.web/sites/config/list/action")
        || op.contains("microsoft.web/sites/slots/config/list/action")
        || op.contains("microsoft.web/sites/config/appsettings/list/action")
        || op.contains("microsoft.web/sites/slots/config/appsettings/list/action")
}

fn is_func_listkeys_op(op: &str) -> bool {
    op.contains("microsoft.web/sites/host/listkeys/action")
        || op.contains("microsoft.web/sites/host/default/listkeys/action")
        || op.contains("microsoft.web/sites/slots/host/listkeys/action")
        || op.contains("microsoft.web/sites/slots/host/default/listkeys/action")
        || (op.starts_with("microsoft.web/sites/") && op.contains("/functions/") && crate::subscription_security_shield::breach_investigation::operations::is_secret_read(op))
}

fn is_site_start_op(op: &str) -> bool {
    op.contains("microsoft.web/sites/start/action")
        || op.contains("microsoft.web/sites/slots/start/action")
}

fn is_basic_auth_policy_op(op: &str) -> bool {
    op.contains("microsoft.web/sites/basicpublishingcredentialspolicies/write")
        || op.contains("microsoft.web/sites/slots/basicpublishingcredentialspolicies/write")
}

fn is_storage_key_or_sas_op(op: &str) -> bool {
    op.contains("microsoft.storage/storageaccounts/listkeys")
        || op.contains("microsoft.storage/storageaccounts/listaccountsas")
        || op.contains("microsoft.storage/storageaccounts/listservicesas")
        || op.contains("microsoft.storage/storageaccounts/regeneratekey")
}

pub(super) fn is_defense_evasion_monitor_op(op: &str) -> bool {
    op.contains("microsoft.insights/diagnosticsettings/delete")
        || op.contains("microsoft.insights/diagnosticsettings/write")
        || op.contains("microsoft.insights/activitylogalerts/delete")
        || op.contains("microsoft.insights/activitylogalerts/write")
        || op.contains("microsoft.insights/scheduledqueryrules/delete")
        || op.contains("microsoft.insights/scheduledqueryrules/write")
        || op.contains("microsoft.insights/actiongroups/delete")
        || op.contains("microsoft.insights/actiongroups/write")
        || op.contains("microsoft.insights/metricalerts/delete")
        || op.contains("microsoft.insights/metricalerts/write")
        || op.contains("microsoft.alertsmanagement/actionrules/delete")
        || is_alert_processing_rule_write(op)
}

/// Alert processing rules (`actionRules`) can mute notifications while they are enabled, so
/// `enabled=true` never proves that monitoring stays on.
fn is_alert_processing_rule_write(op: &str) -> bool {
    op.contains("microsoft.alertsmanagement/actionrules/write")
}

/// VM, VMSS (model and instance), and Azure Arc extension writes (`al-07`).
#[must_use]
pub fn is_vm_extension_write(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    let op = op.as_str();
    op.contains("microsoft.compute/virtualmachines/extensions/write")
        || op.contains("microsoft.compute/virtualmachinescalesets/extensions/write")
        || op.contains("microsoft.compute/virtualmachinescalesets/virtualmachines/extensions/write")
        || op.contains("microsoft.hybridcompute/machines/extensions/write")
}

fn is_paas_public_network_resource_write(op: &str) -> bool {
    op.contains("microsoft.storage/storageaccounts/write")
        || op.contains("microsoft.keyvault/vaults/write")
        || op.contains("microsoft.cognitiveservices/accounts/write")
        || op.contains("microsoft.documentdb/databaseaccounts/write")
        || op.contains("microsoft.sql/servers/write")
        || op.contains("microsoft.dbforpostgresql/flexibleservers/write")
        || op.contains("microsoft.dbformysql/flexibleservers/write")
        || op.contains("microsoft.containerregistry/registries/write")
        || op.contains("microsoft.servicebus/namespaces/write")
        || op.contains("microsoft.eventhub/namespaces/write")
}

/// Writes whose `al-10` verdict depends on whether the record carried a request body at all.
#[must_use]
pub fn needs_request_body_marker(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    let op = op.as_str();
    op.contains("networksecuritygroups/securityrules/write")
        || op.contains("networksecuritygroups/write")
        || op.contains("firewallrules/write")
        || is_paas_public_network_resource_write(op)
}

/// Any operation that returns or rotates an account-level secret, on any provider (`ex-03`).
fn is_key_enumeration_op(op: &str) -> bool {
    op.contains("listkeys")
        || op.contains("listpublishingcredentials")
        || op.contains("listaccountsas")
        || op.contains("listservicesas")
        || op.contains("regeneratekey")
        || op.contains("microsoft.containerregistry/registries/listcredentials/action")
        || (crate::subscription_security_shield::breach_investigation::operations::is_secret_read(op) && !is_everyday_secret_read(op))
}

/// Tools ask for these many times a day, and they alone open little, so without other signs only the
/// breach investigation follows them. A publish profile has a control of its own (`al-01`).
fn is_everyday_secret_read(op: &str) -> bool {
    op.contains("/listclusterusercredential") || is_publishxml_op(op) || op.contains("microsoft.operationalinsights/workspaces/")
}

/// Control credited with repeated failed or denied calls of `operation`, or `None` when failures of
/// that operation are not counted. Alert rules that group failures by operation use the same mapping.
#[must_use]
pub fn failed_recon_control_id(operation: &str) -> Option<&'static str> {
    let op = operation.trim().to_ascii_lowercase();
    let op = op.as_str();
    // Extended operations first: `managedclusters/runcommand` must not fall into the VM bucket.
    if let Some(cid) = extended_failed_recon_control_id(op) {
        return Some(cid);
    }
    if is_publishxml_op(op) {
        Some("fdai.mon.al-01")
    } else if is_list_pub_creds_op(op) {
        Some("fdai.mon.al-02")
    } else if is_config_list_op(op) {
        Some("fdai.mon.al-03")
    } else if is_func_listkeys_op(op) {
        Some("fdai.mon.al-04")
    } else if op.contains("runcommand") || op.contains("microsoft.serialconsole/serialports/connect/action") || is_vm_extension_write(op) {
        Some("fdai.mon.al-07")
    } else if op.contains("microsoft.authorization/elevateaccess/action") {
        Some("fdai.mon.al-12")
    } else if is_defense_evasion_monitor_op(op) {
        Some("fdai.mon.al-14")
    } else if op.contains("microsoft.cognitiveservices/accounts/listkeys")
        || op.contains("microsoft.cognitiveservices/accounts/regeneratekey")
    {
        Some("fdai.mon.al-19")
    } else if is_storage_key_or_sas_op(op) {
        Some("fdai.mon.al-21")
    } else if is_key_enumeration_op(op) {
        Some("fdai.mon.al-29")
    } else {
        None
    }
}

/// Evaluates Section 1 (`al-01`..`al-21`) and Section 3 #3 (`ex-03`).
pub fn evaluate_mandatory_activity_log_rules(
    events: &[MandatoryArmEvent],
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    // Pre-index rolling timestamps for 10m repetition, 60m prior RBAC (1-hop & 2-hop),
    // and repeated Failed/Denied reconnaissance attempts.
    let mut config_list_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut func_listkeys_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut aoai_keys_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut any_listkeys_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut rbac_write_by_actor_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut rbac_write_by_target_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut failed_recon_ts: BTreeMap<(String, &'static str), Vec<i64>> = BTreeMap::new();

    for ev in events {
        let op = ev.operation.trim().to_ascii_lowercase();
        let actor_key = ev.caller.trim().to_ascii_lowercase();
        if is_non_terminal_status(&ev.status) {
            continue;
        }
        if is_failed_status(&ev.status) {
            if let Some(cid) = failed_recon_control_id(&op) {
                failed_recon_ts
                    .entry((actor_key, cid))
                    .or_default()
                    .push(ev.timestamp_ms);
            }
            continue;
        }
        // Events without a caller are not one actor, so they never count as repeated calls.
        if is_config_list_op(&op) && !actor_key.is_empty() {
            config_list_ts
                .entry(actor_key.clone())
                .or_default()
                .push(ev.timestamp_ms);
        }
        if is_func_listkeys_op(&op) && !actor_key.is_empty() {
            func_listkeys_ts
                .entry(actor_key.clone())
                .or_default()
                .push(ev.timestamp_ms);
        }
        if (op.contains("microsoft.cognitiveservices/accounts/listkeys")
            || op.contains("microsoft.cognitiveservices/accounts/regeneratekey"))
            && !actor_key.is_empty()
        {
            aoai_keys_ts
                .entry(actor_key.clone())
                .or_default()
                .push(ev.timestamp_ms);
        }
        if is_key_enumeration_op(&op) && !actor_key.is_empty() {
            any_listkeys_ts
                .entry(actor_key.clone())
                .or_default()
                .push(ev.timestamp_ms);
        }
        if op.contains("microsoft.authorization/roleassignments/write") {
            rbac_write_by_actor_ts
                .entry(actor_key)
                .or_default()
                .push(ev.timestamp_ms);
            let target_key = ev.target_principal_id.trim().to_ascii_lowercase();
            if !target_key.is_empty() {
                rbac_write_by_target_ts
                    .entry(target_key)
                    .or_default()
                    .push(ev.timestamp_ms);
            }
        }
    }

    // Track already-emitted failed-recon clusters so bursts emit one alert per (actor, control).
    let mut emitted_failed_recon: BTreeSet<(String, &'static str)> = BTreeSet::new();
    // Writes the record does not describe well enough to judge, one abstention per control.
    let mut unproven: BTreeMap<&'static str, UnprovenWrites<'_>> = BTreeMap::new();

    for ev in events {
        let op = ev.operation.trim().to_ascii_lowercase();
        let actor_key = ev.caller.trim().to_ascii_lowercase();
        if is_non_terminal_status(&ev.status) {
            continue;
        }

        // P1-3: Detect repeated Failed/Denied reconnaissance attempts on high-risk operations.
        if is_failed_status(&ev.status) {
            if let Some(cid) = failed_recon_control_id(&op) {
                let cluster_key = (actor_key.clone(), cid);
                if !emitted_failed_recon.contains(&cluster_key) {
                    let count_10m = failed_recon_ts
                        .get(&cluster_key)
                        .map_or(0, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
                    if count_10m >= policy.failed_recon_threshold_10m {
                        emitted_failed_recon.insert(cluster_key);
                        push_violation(
                            out,
                            cid,
                            MandatoryPriority::Medium,
                            false,
                            ev,
                            format!(
                                "Repeated Failed/Denied high-risk reconnaissance on `{}` ({count_10m}x in 10m)",
                                ev.operation
                            ),
                            format!(
                                "고위험 작업(`{}`)에 대한 실패·거부(Failed/Denied) 반복 정찰 시도가 탐지되었습니다 (10분 내 {count_10m}회).",
                                ev.operation
                            ),
                            vec![
                                format!("op={}", ev.operation),
                                format!("status={}", ev.status),
                                format!("recon_failed_attempts_10m={count_10m}"),
                            ],
                        );
                    }
                }
            }
            continue;
        }
        if is_unchanged_write(ev) {
            continue;
        }

        let is_ci = contains_ci(&policy.cicd_principals, &ev.caller);
        let is_observer = contains_ci(&policy.allowed_observer_principals, &ev.caller);
        let is_allowed_key =
            is_ci || is_observer || contains_ci(&policy.allowed_key_callers, &ev.caller);
        let new_ip = is_new_ip_for_actor(policy, &ev.caller, &ev.caller_ip);

        // AL-01: sites/publishxml & sites/slots/publishxml (non-CI/CD caller)
        if is_publishxml_op(&op) && !is_ci {
            push_violation(
                out,
                "fdai.mon.al-01",
                MandatoryPriority::High,
                false,
                ev,
                String::from("App Service/slot publish profile downloaded by non-CI/CD principal"),
                String::from("배포 파이프라인 외 호출자가 App Service·슬롯 게시 프로필(publishxml)을 다운로드했습니다."),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // AL-02: sites/listpublishingcredentials & slots (non-allowed caller)
        if is_list_pub_creds_op(&op) && !is_allowed_key {
            let (reason_en, reason_ko) = if actor_key.is_empty() {
                (
                    "App Service/slot publishing credentials listed; Azure did not record the caller",
                    "게시 자격 증명(listpublishingcredentials)이 조회되었습니다. Azure가 호출자를 기록하지 않았습니다.",
                )
            } else {
                (
                    "App Service/slot publishing credentials listed by non-allowed caller",
                    "허용 호출자 외 주체가 게시 자격 증명(listpublishingcredentials)을 조회했습니다.",
                )
            };
            push_violation(
                out,
                "fdai.mon.al-02",
                MandatoryPriority::High,
                false,
                ev,
                String::from(reason_en),
                String::from(reason_ko),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // AL-03: sites/config/list & slots & appsettings/list (non-allowed caller or repeated calls)
        // Exempt allowlisted security observers (e.g. weekly PQ-03 appsettings scanner) when calling from a known IP.
        if is_config_list_op(&op) {
            let count_10m = config_list_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            let benign_observer_scan = is_observer && !new_ip;
            if !benign_observer_scan && (!is_allowed_key || repeated) {
                push_violation(
                    out,
                    "fdai.mon.al-03",
                    MandatoryPriority::Medium,
                    false,
                    ev,
                    format!(
                        "App Service/slot config/settings listed (non_allowed={}, count_10m={count_10m})",
                        !is_allowed_key
                    ),
                    format!(
                        "앱·슬롯 구성·설정 조회(config/list) 탐지 (비허용호출자={}, 10분내호출={count_10m}회).",
                        !is_allowed_key
                    ),
                    vec![
                        format!("op={}", ev.operation),
                        format!("count_10m={count_10m}"),
                        format!("non_allowed={}", !is_allowed_key),
                    ],
                );
            }
        }

        // AL-04: Function host/listkeys & slots (non-allowed, new IP, 10m repeat)
        if is_func_listkeys_op(&op) {
            let count_10m = func_listkeys_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            if let Some((priority, score)) =
                weighted_key_lookup_priority(!is_allowed_key, new_ip, repeated)
            {
                push_violation(
                    out,
                    "fdai.mon.al-04",
                    priority,
                    false,
                    ev,
                    format!(
                        "Function/slot host keys listed (non_allowed={}, new_ip={new_ip}, count_10m={count_10m}, signal_score={score})",
                        !is_allowed_key
                    ),
                    format!(
                        "Function·슬롯 호스트 키 조회 탐지 (비허용={}, 새IP={new_ip}, 10분내={count_10m}회, 가중점수={score}).",
                        !is_allowed_key
                    ),
                    vec![
                        format!("op={}", ev.operation),
                        format!("non_allowed={}", !is_allowed_key),
                        format!("new_ip={new_ip}"),
                        format!("count_10m={count_10m}"),
                        format!("signal_score={score}"),
                    ],
                );
            }
        }

        // AL-05: sites/start & slots/start (Stopped app start or off-hours 00~06 KST)
        if is_site_start_op(&op) {
            let was_stopped = ev.site_state_before.trim().eq_ignore_ascii_case("stopped");
            let off_hours = is_kst_off_hours(ev.timestamp_ms, policy);
            if was_stopped || off_hours {
                push_violation(
                    out,
                    "fdai.mon.al-05",
                    MandatoryPriority::Medium,
                    false,
                    ev,
                    format!(
                        "App Service/slot started (was_stopped={was_stopped}, kst_off_hours={off_hours})"
                    ),
                    format!(
                        "앱·슬롯 시작(sites/start) 탐지 (Stopped앱={was_stopped}, 심야00~06KST={off_hours})."
                    ),
                    vec![
                        format!("op={}", ev.operation),
                        format!("site_state_before={}", ev.site_state_before),
                        format!("kst_off_hours={off_hours}"),
                    ],
                );
            }
        }

        // AL-06: roleAssignments/write (Privileged roles or outside allowed caller business hours)
        if op.contains("microsoft.authorization/roleassignments/write") {
            // Design 2.1 #6: Owner/Contributor-class role (RoleDefinitionId) written by a caller
            // outside the allowlist OR outside KST business hours. An allowlisted caller during
            // business hours is the approved change path and does not alert. Non-privileged
            // assignments only alert when `al06_alert_non_privileged_unallowlisted` is set.
            let privileged = is_privileged_role(&ev.role_definition, policy);
            // Only the explicit RBAC allowlist counts: a generic CI/CD principal granting
            // Owner is itself a high-risk pattern (pipeline compromise) and stays alertable.
            let allowlisted_caller = contains_ci(&policy.allowed_rbac_callers, &ev.caller);
            let business_hours = is_kst_business_hours(ev.timestamp_ms, policy);
            let allowed_rbac = allowlisted_caller && business_hours;
            let fire_priority = if privileged && !allowed_rbac {
                Some(MandatoryPriority::High)
            } else if !privileged
                && !allowlisted_caller
                && policy.al06_alert_non_privileged_unallowlisted
            {
                Some(MandatoryPriority::Medium)
            } else {
                None
            };
            if let Some(priority) = fire_priority {
                let role = role_label(&ev.role_definition);
                let (why_en, why_ko) = if allowlisted_caller {
                    ("outside business hours", "업무 시간 외")
                } else {
                    ("the caller is not on the approved list", "승인 목록에 없는 사용자")
                };
                push_violation(
                    out,
                    "fdai.mon.al-06",
                    priority,
                    false,
                    ev,
                    format!("Azure role assigned: {role} ({why_en})"),
                    format!("Azure 역할 부여: {role} ({why_ko})"),
                    vec![
                        format!("role={role}"),
                        format!("role_definition={}", ev.role_definition),
                        format!("target_principal={}", ev.target_principal_id),
                        format!("privileged_role={privileged}"),
                        format!("allowlisted_caller={allowlisted_caller}"),
                        format!("kst_business_hours={business_hours}"),
                        format!("allowed_business_caller={allowed_rbac}"),
                    ],
                );
            } else if !allowed_rbac && ev.role_definition.trim().is_empty() {
                // The granted role is unknown, so this may be an Owner assignment.
                unproven
                    .entry("fdai.mon.al-06")
                    .or_default()
                    .record(ev, "request_scalar_missing:role_definition_id");
            }
        }

        // AL-07: VM/VMSS Run Command and VM/VMSS/Arc extensions such as CSE (Immediate High)
        if op.contains("microsoft.compute/virtualmachines/runcommand/action")
            || op.contains("microsoft.compute/virtualmachinescalesets/virtualmachines/runcommand/action")
            || op.contains("microsoft.serialconsole/serialports/connect/action")
            || (is_vm_extension_write(&op) && !super::managed_extensions::is_managed_extension_install(ev))
        {
            push_violation(
                out,
                "fdai.mon.al-07",
                MandatoryPriority::High,
                true,
                ev,
                format!("VM/VMSS/Arc remote execution or extension write (`{}`)", ev.operation),
                format!("VM·VMSS·Azure Arc 원격 실행 또는 확장 설치(`{}`)가 발생 즉시 탐지되었습니다.", ev.operation),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-08: Microsoft.CognitiveServices/accounts/write (Unapproved subscription or region)
        if op.contains("microsoft.cognitiveservices/accounts/write") {
            let sub = resolve_sub(ev);
            let sub_ok = !policy.approved_ai_subscriptions.is_empty()
                && contains_ci(&policy.approved_ai_subscriptions, &sub);
            let loc_empty = ev.location.trim().is_empty();
            // An update that does not name its region says nothing about where the account is. Avoid FP on
            // routine CI/CD metadata updates to existing approved accounts; other callers abstain.
            let update_missing_loc = loc_empty && !ev.is_new_resource && sub_ok;
            let region_ok = (update_missing_loc && is_ci)
                || (!policy.approved_ai_regions.is_empty()
                    && !loc_empty
                    && contains_ci(&policy.approved_ai_regions, &ev.location));
            if update_missing_loc && !is_ci {
                unproven
                    .entry("fdai.mon.al-08")
                    .or_default()
                    .record(ev, "request_scalar_missing:location");
            } else if !sub_ok || !region_ok {
                let (did_en, did_ko) = if ev.is_new_resource {
                    ("New AOAI/Cognitive Services account", "신규 AOAI·Cognitive Services 계정이 생성")
                } else {
                    ("AOAI/Cognitive Services account created or updated", "AOAI·Cognitive Services 계정이 생성·변경")
                };
                push_violation(
                    out,
                    "fdai.mon.al-08",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!(
                        "{did_en} in unapproved subscription/region (sub_ok={sub_ok}, region_ok={region_ok})"
                    ),
                    format!(
                        "미승인 구독·리전에 {did_ko}되었습니다 (구독승인={sub_ok}, 리전승인={region_ok})."
                    ),
                    vec![format!("sub={sub}"), format!("location={}", ev.location)],
                );
            }
        }

        // AL-09: Microsoft.Web/sites/write, sites/slots/write (New creation, restore-* slot)
        if op.contains("microsoft.web/sites/slots/write") || op.contains("microsoft.web/sites/write") {
            let slot_name = extract_slot_name(&ev.resource_id).unwrap_or("");
            let is_restore_slot = slot_name.to_ascii_lowercase().starts_with("restore-");
            let is_unapproved_new_slot = ev.is_new_resource
                && !slot_name.is_empty()
                && !is_restore_slot
                && !policy.approved_slot_names.is_empty()
                && !contains_ci(&policy.approved_slot_names, slot_name);
            if ev.is_new_resource || is_restore_slot {
                push_violation(
                    out,
                    "fdai.mon.al-09",
                    if (is_restore_slot || is_unapproved_new_slot) && !is_ci {
                        MandatoryPriority::High
                    } else {
                        MandatoryPriority::Medium
                    },
                    false,
                    ev,
                    format!(
                        "New App Service or deployment slot created (is_new={}, slot={slot_name})",
                        ev.is_new_resource
                    ),
                    format!(
                        "신규 App Service 또는 배포 슬롯 생성 탐지 (신규={}, 슬롯={slot_name}).",
                        ev.is_new_resource
                    ),
                    vec![
                        format!("slot={slot_name}"),
                        format!("is_restore_slot={is_restore_slot}"),
                        format!("is_unapproved_new_slot={is_unapproved_new_slot}"),
                    ],
                );
            }
        }

        // AL-10: Network exposure change (NSG rules/overwrite, SQL/PG/MySQL FW, PIP, PaaS publicNetworkAccess)
        if op.contains("networksecuritygroups/securityrules/write")
            || op.contains("networksecuritygroups/write")
        {
            if let Some(matched_prefix) = is_internet_open_nsg_event(ev) {
                push_violation(
                    out,
                    "fdai.mon.al-10",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("Inbound internet-exposed NSG allow rule written (source={matched_prefix})"),
                    format!("인터넷 허용 NSG 인바운드 규칙이 추가·변경되었습니다 (source={matched_prefix})."),
                    vec![
                        format!("source={matched_prefix}"),
                        format!("access={}", ev.nsg_access),
                        format!("direction={}", ev.nsg_direction),
                    ],
                );
            } else if ev.nsg_source_prefix.trim().is_empty()
                && ev.nsg_source_prefixes.is_empty()
                && ev.nsg_access.trim().is_empty()
                && ev.nsg_direction.trim().is_empty()
                && !has_request_body(ev)
            {
                unproven.entry("fdai.mon.al-10").or_default().record(ev, REASON_NO_REQUEST_BODY);
            }
        } else if op.contains("firewallrules/write") {
            if is_internet_open_sql_fw(&ev.sql_fw_start_ip, &ev.sql_fw_end_ip) {
                push_violation(
                    out,
                    "fdai.mon.al-10",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!(
                        "Internet-exposed DB firewall rule written ({}..{})",
                        ev.sql_fw_start_ip, ev.sql_fw_end_ip
                    ),
                    format!(
                        "인터넷 허용 DB 방화벽 규칙이 추가되었습니다 ({}..{}).",
                        ev.sql_fw_start_ip, ev.sql_fw_end_ip
                    ),
                    vec![
                        format!("op={}", ev.operation),
                        format!("range={}..{}", ev.sql_fw_start_ip, ev.sql_fw_end_ip),
                    ],
                );
            } else if ev.sql_fw_start_ip.trim().is_empty()
                && ev.sql_fw_end_ip.trim().is_empty()
                && !has_request_body(ev)
            {
                unproven.entry("fdai.mon.al-10").or_default().record(ev, REASON_NO_REQUEST_BODY);
            }
        } else if op.contains("microsoft.network/publicipaddresses/write") {
            // Avoid FP on routine CI/CD tag updates to an existing Public IP; always alert on new PIP or non-CI caller.
            if ev.is_new_resource || !is_ci {
                // An update of an address that already existed opens nothing new.
                let (priority, title_en, title_ko) = if ev.is_new_resource {
                    (MandatoryPriority::High, "Public IP address created", "신규 Public IP가 생성되었습니다.")
                } else {
                    (
                        MandatoryPriority::Medium,
                        "Existing public IP address changed by a caller that is not an approved pipeline",
                        "이미 있던 Public IP를 승인된 배포 계정이 아닌 호출자가 변경했습니다.",
                    )
                };
                push_violation(
                    out,
                    "fdai.mon.al-10",
                    priority,
                    false,
                    ev,
                    String::from(title_en),
                    String::from(title_ko),
                    vec![
                        format!("op={}", ev.operation),
                        format!("is_new={}", ev.is_new_resource),
                    ],
                );
            }
        } else if is_paas_public_network_resource_write(&op) {
            let pub_enabled = ev.public_network_access.trim().eq_ignore_ascii_case("enabled");
            let acl_allow = ev
                .network_acl_default_action
                .trim()
                .eq_ignore_ascii_case("allow");
            let blob_public = op.contains("microsoft.storage/storageaccounts/write")
                && request_scalar(ev, REQ_ALLOW_BLOB_PUBLIC_ACCESS)
                    .is_some_and(|v| v.eq_ignore_ascii_case("true"));
            // Without any public access the other two settings open nothing.
            let pub_closed = ["disabled", "securedbyperimeter"]
                .iter()
                .any(|v| ev.public_network_access.trim().eq_ignore_ascii_case(v));
            if !pub_closed && (pub_enabled || acl_allow || blob_public) {
                // The current state of an older resource does not say when it was opened.
                let (did_en, did_ko) =
                    if request_scalar(ev, REQ_READ_FROM_RESOURCE).is_some() && !ev.is_new_resource {
                        ("PaaS resource changed while open to public networks", "공용 네트워크에 열려 있는 PaaS 리소스가 변경되었습니다")
                    } else {
                        ("PaaS public exposure enabled", "PaaS 퍼블릭 노출이 활성화되었습니다")
                    };
                push_violation(
                    out,
                    "fdai.mon.al-10",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!(
                        "{did_en} (publicNetworkAccess={}, defaultAction={}, allowBlobPublicAccess={blob_public})",
                        ev.public_network_access, ev.network_acl_default_action
                    ),
                    format!(
                        "{did_ko} (publicNetworkAccess={}, defaultAction={}, allowBlobPublicAccess={blob_public}).",
                        ev.public_network_access, ev.network_acl_default_action
                    ),
                    vec![
                        format!("op={}", ev.operation),
                        format!("public_network_access={}", ev.public_network_access),
                        format!("network_acl_default_action={}", ev.network_acl_default_action),
                        format!("allow_blob_public_access={blob_public}"),
                    ],
                );
            } else if ev.public_network_access.trim().is_empty()
                && ev.network_acl_default_action.trim().is_empty()
                && !has_request_body(ev)
            {
                unproven.entry("fdai.mon.al-10").or_default().record(ev, REASON_NO_REQUEST_BODY);
            }
        }

        // AL-11: VM, VMSS instance & Azure Arc Run Command resource creation (Immediate)
        if op.contains("microsoft.compute/virtualmachines/runcommands/write")
            || op.contains("microsoft.compute/virtualmachinescalesets/virtualmachines/runcommands/write")
            || op.contains("microsoft.hybridcompute/machines/runcommands/write")
        {
            push_violation(
                out,
                "fdai.mon.al-11",
                MandatoryPriority::Medium,
                false,
                ev,
                format!("VM/VMSS/Arc Run Command resource created (`{}`)", ev.operation),
                format!("VM·VMSS·Azure Arc Run Command 리소스 생성(`{}`)이 발생 즉시 탐지되었습니다.", ev.operation),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-12: Microsoft.Authorization/elevateAccess/action (Immediate)
        if op.contains("microsoft.authorization/elevateaccess/action") {
            push_violation(
                out,
                "fdai.mon.al-12",
                MandatoryPriority::High,
                true,
                ev,
                String::from("Global Admin root privilege elevation (elevateAccess) invoked"),
                String::from("권한 상승(elevateAccess/action)이 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-13: Microsoft.Authorization/roleDefinitions/write (Immediate)
        if op.contains("microsoft.authorization/roledefinitions/write") {
            push_violation(
                out,
                "fdai.mon.al-13",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("Custom RBAC role definition created or modified"),
                String::from("사용자 지정 역할 변경(roleDefinitions/write)이 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-14: Defense evasion — diagnosticSettings, activityLogAlerts, scheduledQueryRules, metricAlerts,
        // actionGroups, and alert processing rules delete/tamper
        if is_defense_evasion_monitor_op(&op) {
            let is_delete = op.ends_with("/delete");
            let disabled = ev.is_enabled_after == Some(false);
            // Benign CI/CD write that keeps monitoring enabled does not trigger FP; any delete, disable, or non-CI write alerts immediately.
            // An enabled alert processing rule may suppress alerts, so its writes always alert.
            let benign_ci_reconcile = !is_delete
                && is_ci
                && ev.is_enabled_after == Some(true)
                && !is_alert_processing_rule_write(&op);
            // Monitoring that is on after the write was not removed. Someone may still have weakened it,
            // so it is reported, but not as an urgent attempt to avoid detection.
            let stays_on =
                !is_delete && ev.is_enabled_after == Some(true) && !is_alert_processing_rule_write(&op);
            // Azure Policy adds its diagnostic setting to every new resource under the name it was given.
            let added_by_policy = stays_on
                && !ev.caller.contains('@')
                && ev.resource_id.to_ascii_lowercase().contains("/diagnosticsettings/setbypolicy");
            let made_by_azure = stays_on && is_smart_detection_group(ev);
            if !benign_ci_reconcile && !added_by_policy && !made_by_azure {
                let (priority, title_en, title_ko) = if stays_on {
                    (
                        MandatoryPriority::Medium,
                        format!("Monitoring/diagnostic setting created or changed, still enabled (`{}`)", ev.operation),
                        format!("진단 설정·알람·Action Group이 생성·변경되었습니다. 켜진 상태입니다 (`{}`).", ev.operation),
                    )
                } else {
                    (
                        MandatoryPriority::High,
                        format!(
                            "Monitoring/diagnostic defense evasion detected (`{}`, disabled={disabled})",
                            ev.operation
                        ),
                        format!(
                            "진단 설정·알람·Action Group 삭제 또는 변조(`{}`) — 탐지 회피 시도가 발생 즉시 탐지되었습니다.",
                            ev.operation
                        ),
                    )
                };
                push_violation(
                    out,
                    "fdai.mon.al-14",
                    priority,
                    !stays_on,
                    ev,
                    title_en,
                    title_ko,
                    vec![
                        format!("op={}", ev.operation),
                        format!("is_delete={is_delete}"),
                        format!("is_enabled_after={:?}", ev.is_enabled_after),
                    ],
                );
            }
        }

        // AL-15: Policy assignment deletion & policy exemption creation (Immediate defense evasion)
        if op.contains("microsoft.authorization/policyassignments/delete")
            || op.contains("microsoft.authorization/policyexemptions/write")
        {
            push_violation(
                out,
                "fdai.mon.al-15",
                MandatoryPriority::High,
                true,
                ev,
                format!("Azure Policy guardrail removed or exempted (`{}`)", ev.operation),
                format!("정책 할당 삭제 또는 정책 예외 추가(`{}`)가 발생 즉시 탐지되었습니다.", ev.operation),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-15: Policy assignment write
        if op.contains("microsoft.authorization/policyassignments/write") {
            push_policy_assignment_write(out, ev, is_ci);
        }

        // AL-15: the policy itself. Assignments that use it change with it.
        if (op.contains("microsoft.authorization/policydefinitions/") || op.contains("microsoft.authorization/policysetdefinitions/"))
            && (op.ends_with("/write") || op.ends_with("/delete"))
            && !ev.is_new_resource
            && !is_ci
        {
            push_violation(
                out,
                "fdai.mon.al-15",
                MandatoryPriority::Medium,
                false,
                ev,
                format!("Azure Policy definition changed (`{}`)", ev.operation),
                format!("정책 정의가 바뀌었습니다(`{}`). 이 정의를 쓰는 할당도 함께 바뀝니다.", ev.operation),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // AL-20: a higher quota is how stolen access becomes a large bill.
        if op.contains("microsoft.quota/quotas/write") && !is_ci {
            push_violation(
                out,
                "fdai.mon.al-20",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("Quota change requested by a non-CI/CD caller"),
                String::from("배포 파이프라인 외 호출자가 할당량 변경을 요청했습니다."),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // AL-16: Microsoft.Authorization/locks/delete (Immediate)
        if op.contains("microsoft.authorization/locks/delete") {
            push_violation(
                out,
                "fdai.mon.al-16",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("Azure resource lock deleted"),
                String::from("리소스 잠금 삭제(locks/delete)가 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-17: Microsoft.Security/pricings/write (Free tier downgrade)
        let is_pricing_write = op.contains("microsoft.security/pricings/write");
        if is_pricing_write && ev.pricing_tier.trim().is_empty() {
            // The plan may just as well have been turned on.
            unproven
                .entry("fdai.mon.al-17")
                .or_default()
                .record(ev, "request_scalar_missing:pricing_tier");
        } else if is_pricing_write && ev.pricing_tier.trim().eq_ignore_ascii_case("free") {
            // Azure does not record the request, so the tier before the first observed change is unknown.
            let (before_en, before_ko) = if request_scalar(ev, REQ_READ_FROM_RESOURCE).is_some() {
                (" (the tier before it is not recorded)", " (변경 전 티어는 Azure 기록에 없습니다)")
            } else {
                ("", "")
            };
            push_violation(
                out,
                "fdai.mon.al-17",
                MandatoryPriority::High,
                true,
                ev,
                format!("Defender for Cloud plan is `{}` after a change{before_en}", ev.pricing_tier),
                format!("Defender for Cloud 플랜 설정이 변경된 뒤 `{}` 티어입니다{before_ko}.", ev.pricing_tier),
                vec![format!("pricing_tier={}", ev.pricing_tier)],
            );
        }

        // AL-18: sites & slots basicPublishingCredentialsPolicies/write (allow=true)
        if is_basic_auth_policy_op(&op) && ev.allow_basic_auth.is_none() {
            unproven
                .entry("fdai.mon.al-18")
                .or_default()
                .record(ev, "request_scalar_missing:allow");
        } else if is_basic_auth_policy_op(&op) && ev.allow_basic_auth == Some(true) {
            push_violation(
                out,
                "fdai.mon.al-18",
                MandatoryPriority::High,
                true,
                ev,
                String::from("App Service/slot SCM/FTP Basic Auth switched to allow=true"),
                String::from("App Service·슬롯 SCM·FTP Basic Auth가 allow=true로 전환되었습니다."),
                vec![
                    format!("op={}", ev.operation),
                    format!("allow={:?}", ev.allow_basic_auth),
                ],
            );
        }

        // AL-19: Microsoft.CognitiveServices/accounts/listKeys & regenerateKey/action
        if op.contains("microsoft.cognitiveservices/accounts/listkeys")
            || op.contains("microsoft.cognitiveservices/accounts/regeneratekey")
        {
            let count_10m = aoai_keys_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            if let Some((priority, score)) =
                weighted_key_lookup_priority(!is_allowed_key, new_ip, repeated)
            {
                push_violation(
                    out,
                    "fdai.mon.al-19",
                    priority,
                    false,
                    ev,
                    format!(
                        "AOAI key listed/regenerated (non_allowed={}, new_ip={new_ip}, count_10m={count_10m}, signal_score={score})",
                        !is_allowed_key
                    ),
                    format!(
                        "AOAI 키 조회·재발급 탐지 (비허용={}, 새IP={new_ip}, 10분내={count_10m}회, 가중점수={score}).",
                        !is_allowed_key
                    ),
                    vec![
                        format!("op={}", ev.operation),
                        format!("non_allowed={}", !is_allowed_key),
                        format!("new_ip={new_ip}"),
                        format!("count_10m={count_10m}"),
                        format!("signal_score={score}"),
                    ],
                );
            }
        }

        // AL-20: Microsoft.CognitiveServices/accounts/deployments/write (unapproved model/capacity)
        if op.contains("microsoft.cognitiveservices/accounts/deployments/write") {
            let model_lc = ev.deployment_model.trim().to_ascii_lowercase();
            // Missing capacity/SKU evidence is never treated as approved (fail-closed, like al-17/al-18).
            let cap_opt = ev.deployment_capacity;
            let cap = cap_opt.unwrap_or(0);
            let sku = ev.deployment_sku.trim();
            let model_ok = !model_lc.is_empty()
                && lookup_ci_u64(&policy.approved_aoai_model_max_capacity, &model_lc).is_some();
            let capacity_ok = match (
                cap_opt,
                lookup_ci_u64(&policy.approved_aoai_model_max_capacity, &model_lc),
            ) {
                (Some(c), Some(max_cap)) => c <= max_cap,
                _ => false,
            };
            let sku_ok = policy.approved_aoai_skus.is_empty()
                || (!sku.is_empty() && contains_ci(&policy.approved_aoai_skus, sku));
            let approved = model_ok && capacity_ok && sku_ok;
            if model_lc.is_empty() && cap_opt.is_none() && sku.is_empty() {
                // Nothing is known about the deployment. A partly known one still counts as unapproved.
                unproven
                    .entry("fdai.mon.al-20")
                    .or_default()
                    .record(ev, "request_scalar_missing:deployment");
            } else if !approved {
                push_violation(
                    out,
                    "fdai.mon.al-20",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!(
                        "Unapproved AOAI model or capacity deployed (model=`{}`, capacity={cap})",
                        ev.deployment_model
                    ),
                    format!(
                        "승인 없는 AOAI 모델·용량 배포가 탐지되었습니다 (모델=`{}`, 용량={cap}).",
                        ev.deployment_model
                    ),
                    vec![
                        format!("model={}", ev.deployment_model),
                        format!("capacity={cap}"),
                        format!("capacity_present={}", cap_opt.is_some()),
                        format!("sku={sku}"),
                        format!("model_ok={model_ok}"),
                        format!("capacity_ok={capacity_ok}"),
                        format!("sku_ok={sku_ok}"),
                    ],
                );
            }
        }

        // AL-21: Storage listKeys, listAccountSas, listServiceSas, regenerateKey, & allowSharedKeyAccess=true
        if is_storage_key_or_sas_op(&op) && !is_allowed_key {
            push_violation(
                out,
                "fdai.mon.al-21",
                MandatoryPriority::Medium,
                false,
                ev,
                format!("Storage account key/SAS operation (`{}`) by non-allowed caller", ev.operation),
                format!("허용 호출자 외 주체가 Storage 계정 키·SAS 작업(`{}`)을 수행했습니다.", ev.operation),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        } else if op.contains("microsoft.storage/storageaccounts/write")
            && ev.allow_shared_key_access == Some(true)
        {
            push_violation(
                out,
                "fdai.mon.al-21",
                MandatoryPriority::High,
                false,
                ev,
                String::from("Storage account allowSharedKeyAccess switched to true"),
                String::from("Storage 계정의 공유 키 액세스(allowSharedKeyAccess)가 true로 전환되었습니다."),
                vec![
                    format!("op={}", ev.operation),
                    String::from("allow_shared_key_access=true"),
                ],
            );
        }

        // EX-03: Correlated listKeys/SAS lookup (non-allowed, new IP, 10m repeat, 1-hop OR 2-hop prior RBAC within 60m)
        if is_key_enumeration_op(&op) {
            let count_10m = any_listkeys_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            let prior_rbac_self = rbac_write_by_actor_ts
                .get(&actor_key)
                .is_some_and(|v| count_events_in_window(v, ev.timestamp_ms, ONE_HOUR_MS) > 0);
            let caller_oid_key = ev.caller_object_id.trim().to_ascii_lowercase();
            let prior_rbac_2hop = rbac_write_by_target_ts
                .get(&actor_key)
                .is_some_and(|v| count_events_in_window(v, ev.timestamp_ms, ONE_HOUR_MS) > 0)
                || (!caller_oid_key.is_empty()
                    && rbac_write_by_target_ts
                        .get(&caller_oid_key)
                        .is_some_and(|v| count_events_in_window(v, ev.timestamp_ms, ONE_HOUR_MS) > 0));
            let prior_rbac = prior_rbac_self || prior_rbac_2hop;
            if prior_rbac || (!is_allowed_key && (new_ip || repeated)) {
                push_violation(
                    out,
                    "fdai.mon.ex-03",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!(
                        "Correlated high-risk key enumeration (prior_rbac={prior_rbac}, two_hop={prior_rbac_2hop}, new_ip={new_ip}, count_10m={count_10m})"
                    ),
                    format!(
                        "상관 List key 조회 이상 탐지 (직전역할할당={prior_rbac}, 2-hop={prior_rbac_2hop}, 새IP={new_ip}, 10분내반복={count_10m}회)."
                    ),
                    vec![
                        format!("prior_rbac_60m={prior_rbac}"),
                        format!("prior_rbac_2hop={prior_rbac_2hop}"),
                        format!("new_ip={new_ip}"),
                        format!("count_10m={count_10m}"),
                    ],
                );
            }
        }
    }

    for (control_id, writes) in unproven {
        push_unproven_abstention(control_id, &writes, out);
    }
}
