// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which Azure operations matter for an investigation, and what must follow them.

use serde::{Deserialize, Serialize};

/// What an operation means for an investigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    SecretRead,
    SecretReplaced,
    AccessIssued,
    AccessEnded,
    RoleGranted,
    RoleRemoved,
    RoleDefinitionChanged,
    AiAccountCreated,
    RemoteCommand,
    CredentialAdded,
    CredentialRemoved,
    SubscriptionCanceled,
    AccessElevated,
    PolicyWeakened,
    QuotaChanged,
    ModelDeployed,
    PublishingAccess,
    AddressBlocked,
    ResourceDeleted,
    /// A service key was used; seen in the request log of the service.
    KeyUsed,
    /// A sign-in from a network that is new for a user with little history.
    UnfamiliarSignIn,
    /// Another detection proved that the identity is compromised.
    IdentityCompromised,
    /// Another detection suspects the identity.
    IdentitySuspected,
}

/// Endings of operations whose answer holds a secret. Azure has hundreds of such operations, and new
/// services follow the same names, so the ending decides instead of a list of services.
pub const SECRET_READ_SUFFIXES: &[&str] = &[
    "/listkeys/action",
    "/listsecrets/action",
    "/listconnectionstrings/action",
    "/listcredential/action",
    "/listcredentials/action",
    "/listadminkeys/action",
    "/listaccountsas/action",
    "/listservicesas/action",
    "/listsas/action",
    "/sharedkey/action",
    "/listsharedkey/action",
    "/sharedkeys/action",
    "/listpublishingcredentials/action",
    "/listpublishingcredentials",
    "/publishxml/action",
    "/listclusteradmincredential/action",
    "/listclusterusercredential/action",
    "/listclusterusercredentials/action",
];

/// Endings of operations that make the earlier secret worthless.
pub const SECRET_REPLACED_SUFFIXES: &[&str] = &[
    "/regeneratekey/action",
    "/regeneratekeys/action",
    "/regeneratecredential/action",
    "/regenerateadminkey/action",
    "/regeneratesharedkey/action",
    "/regenerateaccesskey/action",
    "/newpassword/action",
    "/rotateclustercertificates/action",
    "/resetvpnclientsharedkey/action",
];

const ACCESS_ISSUED: &[&str] = &["/begingetaccess/action", "/retrievesasuris/action"];
const ACCESS_ENDED: &[&str] = &["/endgetaccess/action"];
const REMOTE_COMMANDS: &[&str] = &[
    "/runcommand/action",
    "/runcommands/write",
    "/virtualmachines/extensions/write",
    "/virtualmachinescalesets/extensions/write",
    "/machines/extensions/write",
    "/containers/exec/action",
    "/containerapps/exec/action",
    "microsoft.serialconsole/serialports/connect/action",
];

/// Kinds of resources whose deletion ends an exposure.
const FOLLOWED_TYPES: &[&str] = &[
    "/storageaccounts/", "microsoft.cognitiveservices/accounts/", "/disks/", "/snapshots/", "/restorepoints/",
    "/connections/", "/iothubs/", "/provisioningservices/", "/namespaces/", "/managedclusters/", "/sites/",
    "/databaseaccounts/", "/redis/", "/registries/", "/virtualmachines/", "/searchservices/",
    "/subscriptions/resourcegroups/",
];

fn ends(op: &str, names: &[&str]) -> bool {
    names.iter().any(|n| op.ends_with(n))
}

/// `true` when a successful call returns a secret.
#[must_use]
pub fn is_secret_read(operation: &str) -> bool {
    ends(operation.trim().to_ascii_lowercase().as_str(), SECRET_READ_SUFFIXES)
}

/// Meaning of an Activity Log operation. `None`: nothing an investigation follows. Whether a policy
/// was weakened or an account is new depends on the request, so [`super::facts`] decides about those.
#[must_use]
pub fn classify_operation(operation: &str) -> Option<Act> {
    let op = operation.trim().to_ascii_lowercase();
    let op = op.as_str();
    let named = |name: &str| op.strip_suffix(name).is_some_and(|rest| rest.is_empty() || rest.ends_with('/'));
    if is_secret_read(op) {
        return Some(Act::SecretRead);
    }
    // Writing the shared key of a VPN connection replaces it.
    if ends(op, SECRET_REPLACED_SUFFIXES) || named("microsoft.network/connections/sharedkey/write")
        || op.ends_with("/vpnlinkconnections/sharedkeys/default/write")
    {
        return Some(Act::SecretReplaced);
    }
    if ends(op, ACCESS_ISSUED) {
        return Some(Act::AccessIssued);
    }
    if ends(op, ACCESS_ENDED) {
        return Some(Act::AccessEnded);
    }
    if ends(op, REMOTE_COMMANDS) {
        return Some(Act::RemoteCommand);
    }
    let exact: &[(&str, Act)] = &[
        ("microsoft.authorization/roleassignments/write", Act::RoleGranted),
        ("microsoft.authorization/roleassignments/delete", Act::RoleRemoved),
        ("microsoft.authorization/roledefinitions/write", Act::RoleDefinitionChanged),
        ("microsoft.authorization/elevateaccess/action", Act::AccessElevated),
        ("microsoft.authorization/policyassignments/write", Act::PolicyWeakened),
        ("microsoft.authorization/policyassignments/delete", Act::PolicyWeakened),
        ("microsoft.authorization/policydefinitions/write", Act::PolicyWeakened),
        ("microsoft.authorization/policydefinitions/versions/write", Act::PolicyWeakened),
        ("microsoft.authorization/policysetdefinitions/write", Act::PolicyWeakened),
        ("microsoft.authorization/policydefinitions/delete", Act::PolicyWeakened),
        ("microsoft.authorization/policysetdefinitions/delete", Act::PolicyWeakened),
        ("microsoft.authorization/policyexemptions/write", Act::PolicyWeakened),
        ("microsoft.cognitiveservices/accounts/write", Act::AiAccountCreated),
        ("microsoft.cognitiveservices/accounts/deployments/write", Act::ModelDeployed),
        ("microsoft.quota/quotas/write", Act::QuotaChanged),
        ("microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/write", Act::CredentialAdded),
        ("microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/delete", Act::CredentialRemoved),
        ("microsoft.subscription/cancel/action", Act::SubscriptionCanceled),
        ("microsoft.web/sites/basicpublishingcredentialspolicies/write", Act::PublishingAccess),
        ("microsoft.web/sites/slots/basicpublishingcredentialspolicies/write", Act::PublishingAccess),
        ("microsoft.network/networksecuritygroups/securityrules/write", Act::AddressBlocked),
    ];
    if let Some((_, act)) = exact.iter().find(|(name, _)| named(name)) {
        return Some(*act);
    }
    let kind = op.strip_suffix("delete")?;
    FOLLOWED_TYPES.iter().any(|t| kind.ends_with(t)).then_some(Act::ResourceDeleted)
}

/// How a secret is made worthless, and what Azure records about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// Two keys that are replaced one at a time. Listing returns both.
    TwoKeys,
    /// One secret.
    One,
    /// Azure writes no record that says that the secret was replaced.
    NotRecorded,
}

#[must_use]
pub fn replacement_of(read_operation: &str) -> Replacement {
    let op = read_operation.trim().to_ascii_lowercase();
    let has = |part: &str| op.contains(part);
    if has("/connections/sharedkey/") || has("/listsharedkey/") || has("publish") || has("microsoft.containerservice/managedclusters/") || has("/localusers/") {
        return Replacement::One;
    }
    const PAIRS: &[&str] = &[
        "microsoft.storage/storageaccounts/", "microsoft.cognitiveservices/accounts/listkeys", "microsoft.eventhub/",
        "microsoft.servicebus/", "microsoft.documentdb/databaseaccounts/", "microsoft.cache/", "microsoft.search/",
        "microsoft.containerregistry/registries/", "microsoft.maps/", "microsoft.batch/", "microsoft.signalrservice/",
        "microsoft.eventgrid/", "microsoft.relay/", "microsoft.notificationhubs/", "microsoft.operationalinsights/",
    ];
    if PAIRS.iter().any(|p| has(p)) {
        Replacement::TwoKeys
    } else {
        Replacement::NotRecorded
    }
}

/// `1` or `2` for the key that a replacement names, in the words of the different services.
#[must_use]
pub fn key_slot(name: &str) -> Option<u8> {
    match name.trim().to_ascii_lowercase().replace([' ', '_', '-'], "").as_str() {
        "key1" | "primary" | "primarykey" | "password" => Some(1),
        "key2" | "secondary" | "secondarykey" | "password2" => Some(2),
        _ => None,
    }
}

/// Resource whose secret, link, or life an operation is about, lowercase, without the part that only
/// names the call.
#[must_use]
pub fn subject_of(resource_id: &str) -> String {
    let id = resource_id.trim().trim_end_matches('/').to_ascii_lowercase();
    ["/sharedkey", "/sharedkeys/default", "/host/default", "/host"]
        .iter()
        .find_map(|tail| id.strip_suffix(tail))
        .map_or_else(|| id.clone(), String::from)
}
