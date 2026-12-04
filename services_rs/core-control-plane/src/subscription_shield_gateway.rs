//! Pure-Rust Subscription-Wide Security Shield Gateway (`core-control-plane`).
//!
//! Bridges live Azure Resource Graph + RBAC + NSG + Activity Log telemetry (`Huginn`/`Heimdall`)
//! into `fdai_domain_core::subscription_security_shield::evaluate_subscription_defense`,
//! dispatches shadow-mode HIL-gated notifications via the `notifications-matrix.yaml` contract
//! with `on_all_fail = hil_escalate`, and enforces fail-closed constant-time operator auth.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::ai_mcp_and_rule_evolution::{
    register_candidate_for_governance_workbench, synthesize_unknown_vuln_rule_candidate,
    GovernanceCandidateRecord,
};
use fdai_contracts::subscription_security::{
    AttackPathSeverity, SecurityActivitySignal, SecurityAlertNotification, SecurityEdge,
    SecurityExemption, SecurityNode, SecurityNodeKind, SecurityRelation,
    SubscriptionDefenseAssessment, SubscriptionSecuritySnapshot,
};
use fdai_domain_core::subscription_security_shield::{
    evaluate_security_invariants, evaluate_subscription_defense, simulate_counterfactual_compromise,
    SecurityInvariantDsl, ROUTE_ATTACK_PATH_ALERT, ROUTE_POSTURE_DIGEST_DAILY,
    SHADOW_AUTONOMY_MODE, TRUST_TIER_A2_OPERATIONAL_ALERT, TRUST_TIER_A4_DIGEST,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, RwLock};

pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";
pub const MAX_SHIELD_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TRACKED_SUBSCRIPTIONS: usize = 256;
pub const MAX_DISPATCH_RECEIPTS: usize = 512;
pub const MAX_COOLDOWNS_PER_SUBSCRIPTION: usize = 1_024;
pub const MAX_BUNDLE_RESOURCES: usize = 2_000;
pub const MAX_EXEMPTIONS_PER_SUBSCRIPTION: usize = 256;
pub const MAX_CANDIDATE_RULES: usize = 256;
pub const MAX_EXEMPTION_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;

const EMBEDDED_ATTACK_PATH_CATALOG_JSON: &str =
    include_str!("../../../config/subscription-security-attack-paths.json");
const EMBEDDED_GOVERNANCE_SECURITY_RULES_JSON: &str =
    include_str!("../../../rule-catalog/subscription-security/rules.json");

#[derive(Clone, Debug)]
struct EmbeddedSecurityRulePolicy {
    rule_id: String,
    signature_id: String,
    locked_mandatory: bool,
    exemption_allowed: bool,
}

fn embedded_security_rule_policies() -> &'static [EmbeddedSecurityRulePolicy] {
    static CACHE: std::sync::OnceLock<Vec<EmbeddedSecurityRulePolicy>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let Ok(doc) = fdai_http_runtime::serde_json::from_str::<Value>(
            EMBEDDED_GOVERNANCE_SECURITY_RULES_JSON,
        ) else {
            return Vec::new();
        };
        let Some(items) = doc.get("rules").and_then(Value::as_array) else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| {
                let rule_id = item.get("id").and_then(Value::as_str)?.trim().to_string();
                let signature_id = item
                    .get("signature_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let locked_mandatory = item
                    .get("locked_mandatory")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let exemption_allowed = item
                    .get("exemption_allowed")
                    .and_then(Value::as_bool)
                    .unwrap_or(!locked_mandatory);
                Some(EmbeddedSecurityRulePolicy {
                    rule_id,
                    signature_id,
                    locked_mandatory,
                    exemption_allowed,
                })
            })
            .collect()
    })
}

fn find_embedded_security_rule_policy(rule_or_sig: &str) -> Option<&'static EmbeddedSecurityRulePolicy> {
    let key = rule_or_sig.trim();
    if key.is_empty() {
        return None;
    }
    embedded_security_rule_policies().iter().find(|p| {
        p.rule_id.eq_ignore_ascii_case(key) || p.signature_id.eq_ignore_ascii_case(key)
    })
}

fn is_safe_governance_token(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 160
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@' | '/'))
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotificationDispatchReceipt {
    pub receipt_id: String,
    pub alert_id: String,
    pub subscription_id: String,
    pub route_name: String,
    pub trust_tier: String,
    pub severity: AttackPathSeverity,
    pub attempted_channels: Vec<String>,
    pub delivered_channels: Vec<String>,
    pub hil_escalated: bool,
    pub requires_hil_approval: bool,
    pub autonomy_mode: String,
    pub dispatched_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AzureResourceGraphRecord {
    pub id: String,
    pub resource_type: String,
    pub name: String,
    pub resource_group: String,
    #[serde(default)]
    pub properties: Value,
    #[serde(default)]
    pub identity: Value,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
    #[serde(default)]
    pub has_can_not_delete_lock: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AzureRoleBindingRecord {
    pub principal_id: String,
    pub role_definition_name: String,
    pub scope: String,
    #[serde(default)]
    pub has_abac_condition: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AzureNsgExposureRecord {
    pub nsg_id: String,
    pub target_resource_id: String,
    pub source_address_prefix: String,
    pub destination_port: Option<u16>,
    pub direction: String,
    pub access: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AzureSubscriptionTelemetryBundle {
    pub subscription_id: String,
    pub observed_at_ms: i64,
    #[serde(default)]
    pub freshness_seconds: u64,
    #[serde(default)]
    pub azure_policy_guardrail_enabled: bool,
    #[serde(default)]
    pub defender_for_cloud_enabled: bool,
    #[serde(default)]
    pub resources: Vec<AzureResourceGraphRecord>,
    #[serde(default)]
    pub role_bindings: Vec<AzureRoleBindingRecord>,
    #[serde(default)]
    pub nsg_exposures: Vec<AzureNsgExposureRecord>,
    #[serde(default)]
    pub activity_signals: Vec<SecurityActivitySignal>,
    /// Optional simulated healthy channels for deterministic routing / fail-toward-safety tests.
    #[serde(default)]
    pub available_channels: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShieldEvaluationResponse {
    pub assessment: SubscriptionDefenseAssessment,
    pub dispatch_receipts: Vec<NotificationDispatchReceipt>,
    pub hil_escalated_count: usize,
    pub delivered_count: usize,
    pub invariant_violations_count: usize,
    pub counterfactual_blast_nodes: usize,
}

#[derive(Default)]
struct ShieldLedger {
    assessments: BTreeMap<String, SubscriptionDefenseAssessment>,
    cooldowns: BTreeMap<String, BTreeMap<String, i64>>,
    receipts: VecDeque<NotificationDispatchReceipt>,
    exemptions: BTreeMap<String, Vec<SecurityExemption>>,
    candidates: BTreeMap<String, GovernanceCandidateRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GovernanceExemptionSyncRequest {
    pub subscription_id: String,
    pub rule_id: Option<String>,
    pub exemption: SecurityExemption,
    #[serde(skip_deserializing)]
    pub now_ms: Option<i64>,
}

fn is_valid_var_approval_id(raw: &str) -> bool {
    let s = raw.trim();
    is_safe_governance_token(s)
        && s.len() >= 6
        && s.len() <= 64
        && (s.starts_with("VAR-") || s.starts_with("APR-"))
}

fn is_wildcard_target(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    s.is_empty()
        || s == "*"
        || s == "all"
        || s == "%"
        || s.contains('*')
        || s.contains('%')
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CandidateRuleRegisterRequest {
    pub episode_id: String,
    pub observed_layers: Vec<String>,
    pub invariant_id: String,
    pub replay_true_positives: usize,
    pub replay_false_positives: usize,
    pub replay_total_benign: usize,
    #[serde(skip_deserializing)]
    pub created_at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CandidateRulePromoteRequest {
    pub approved_by: String,
    pub var_approval_id: String,
    pub target_mode: String,
    #[serde(default)]
    pub shadow_verified: bool,
    #[serde(skip_deserializing)]
    pub promoted_at_ms: Option<i64>,
}

/// Thread-safe Pure-Rust gateway state for Subscription-Wide Security Shield.
#[derive(Clone, Default)]
pub struct SubscriptionShieldGatewayState {
    ledger: Arc<RwLock<ShieldLedger>>,
    operator_control_token: Arc<Option<String>>,
}

impl SubscriptionShieldGatewayState {
    #[must_use]
    pub fn from_env() -> Self {
        let token = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty());
        Self::new(token)
    }

    #[must_use]
    pub fn new(operator_control_token: Option<String>) -> Self {
        Self {
            ledger: Arc::new(RwLock::new(ShieldLedger::default())),
            operator_control_token: Arc::new(operator_control_token),
        }
    }

    fn verify_operator_token(&self, headers: &HeaderMap) -> Result<(), (StatusCode, &'static str)> {
        let Some(expected) = self.operator_control_token.as_deref() else {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "operator control token not configured (fail-closed)",
            ));
        };
        let Some(provided) = headers
            .get(HEADER_OPERATOR_TOKEN)
            .and_then(|v| v.to_str().ok())
        else {
            return Err((StatusCode::UNAUTHORIZED, "missing operator control token"));
        };
        if !constant_time_eq_str(provided, expected) {
            return Err((StatusCode::FORBIDDEN, "invalid operator control token"));
        }
        Ok(())
    }
}

fn is_valid_subscription_id(sub_id: &str) -> bool {
    !sub_id.is_empty()
        && sub_id.len() <= 128
        && !sub_id.contains("..")
        && sub_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn json_no_store(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Json(body),
    )
        .into_response()
}

fn classify_node_kind(resource_type: &str, name: &str) -> SecurityNodeKind {
    let rt = resource_type.to_ascii_lowercase();
    let nl = name.to_ascii_lowercase();
    if rt.contains("keyvault/vaults") {
        SecurityNodeKind::KeyVault
    } else if rt.contains("dbforpostgresql") || rt.contains("sql/servers") || rt.contains("documentdb") {
        SecurityNodeKind::Database
    } else if rt.contains("storage/storageaccounts") {
        SecurityNodeKind::StorageAccount
    } else if rt.contains("containerservice/managedclusters") {
        SecurityNodeKind::ContainerCluster
    } else if rt.contains("containerregistry/registries") {
        SecurityNodeKind::ContainerRegistry
    } else if rt.contains("cognitiveservices/accounts") || rt.contains("machinelearningservices") {
        SecurityNodeKind::AiEndpoint
    } else if rt.contains("managedidentity/userassignedidentities") {
        SecurityNodeKind::ManagedIdentity
    } else if rt.contains("networksecuritygroups") {
        SecurityNodeKind::NetworkSecurityGroup
    } else if rt.contains("virtualmachines") && nl.contains("runner") {
        SecurityNodeKind::RunnerHost
    } else if rt.contains("virtualmachines") || rt.contains("containerapps") || rt.contains("web/sites") {
        SecurityNodeKind::ComputeWorkload
    } else if rt.contains("publicipaddresses") || rt.contains("apimanagement") || rt.contains("frontdoor") {
        SecurityNodeKind::PublicEndpoint
    } else {
        SecurityNodeKind::ComputeWorkload
    }
}

fn prop_bool(props: &Value, pointer: &str) -> Option<bool> {
    props.pointer(pointer).and_then(Value::as_bool)
}

fn prop_str<'a>(props: &'a Value, pointer: &str) -> Option<&'a str> {
    props.pointer(pointer).and_then(Value::as_str)
}

fn prop_f64(props: &Value, pointer: &str) -> Option<f64> {
    props.pointer(pointer).and_then(Value::as_f64)
}

/// Project raw Azure Resource Graph + RBAC + NSG + Activity Log records into a typed
/// `SubscriptionSecuritySnapshot` covering every resource in the subscription.
#[must_use]
pub fn project_azure_inventory_to_snapshot(
    bundle: &AzureSubscriptionTelemetryBundle,
) -> SubscriptionSecuritySnapshot {
    let mut snap =
        SubscriptionSecuritySnapshot::new(&bundle.subscription_id, bundle.observed_at_ms);
    snap.freshness_seconds = bundle.freshness_seconds;
    snap.activity_signals = bundle.activity_signals.clone();

    // Canonical virtual Internet + Subscription Control Plane nodes
    let mut internet = SecurityNode::hardened_default(
        "external:internet",
        SecurityNodeKind::Internet,
        "external.internet",
        "external",
        "Internet",
    );
    internet.is_internet_exposed = true;
    snap.nodes.push(internet);

    let sub_cp_id = format!("/subscriptions/{}", bundle.subscription_id);
    let mut sub_cp = SecurityNode::hardened_default(
        sub_cp_id.clone(),
        SecurityNodeKind::SubscriptionControlPlane,
        "Microsoft.Subscription/controlPlane",
        "subscription",
        bundle.subscription_id.clone(),
    );
    sub_cp.is_crown_jewel = true;
    sub_cp.defender_enabled = bundle.defender_for_cloud_enabled;
    sub_cp.azure_policy_guardrail_enabled = bundle.azure_policy_guardrail_enabled;
    snap.nodes.push(sub_cp);

    let mut known_node_ids: BTreeMap<String, SecurityNodeKind> = BTreeMap::new();
    known_node_ids.insert(String::from("external:internet"), SecurityNodeKind::Internet);
    known_node_ids.insert(sub_cp_id.clone(), SecurityNodeKind::SubscriptionControlPlane);

    for rec in &bundle.resources {
        let kind = classify_node_kind(&rec.resource_type, &rec.name);
        let rt_low = rec.resource_type.to_ascii_lowercase();
        let mut node = SecurityNode::hardened_default(
            rec.id.clone(),
            kind,
            rec.resource_type.clone(),
            rec.resource_group.clone(),
            rec.name.clone(),
        );
        node.tags = rec.tags.clone();
        node.resource_lock_can_not_delete = rec.has_can_not_delete_lock;
        node.defender_enabled = bundle.defender_for_cloud_enabled;
        node.azure_policy_guardrail_enabled = bundle.azure_policy_guardrail_enabled;

        let pna_enabled = prop_str(&rec.properties, "/publicNetworkAccess")
            .is_some_and(|v| v.eq_ignore_ascii_case("Enabled"))
            || prop_bool(&rec.properties, "/publicNetworkAccessEnabled").unwrap_or(false);
        node.public_network_access_enabled = pna_enabled;

        match kind {
            SecurityNodeKind::KeyVault => {
                node.is_crown_jewel = true;
                node.purge_protection_enabled =
                    prop_bool(&rec.properties, "/enablePurgeProtection").unwrap_or(false);
                node.local_auth_enabled =
                    !prop_bool(&rec.properties, "/enableRbacAuthorization").unwrap_or(true);
            }
            SecurityNodeKind::Database => {
                node.is_crown_jewel = true;
                node.local_auth_enabled =
                    prop_str(&rec.properties, "/authConfig/passwordAuth")
                        .is_some_and(|v| v.eq_ignore_ascii_case("Enabled"))
                        || prop_bool(&rec.properties, "/passwordAuthEnabled").unwrap_or(false);
            }
            SecurityNodeKind::StorageAccount => {
                let name_low = rec.name.to_ascii_lowercase();
                node.is_evidence_store = name_low.contains("evidence")
                    || name_low.contains("audit")
                    || name_low.contains("history")
                    || name_low.contains("tfstate")
                    || rec
                        .tags
                        .get("fdai:data-class")
                        .is_some_and(|v| v.eq_ignore_ascii_case("evidence"));
                node.is_crown_jewel = node.is_evidence_store
                    || name_low.contains("state")
                    || name_low.contains("prod");
                node.local_auth_enabled =
                    prop_bool(&rec.properties, "/allowSharedKeyAccess").unwrap_or(false);
                node.worm_locked =
                    prop_bool(&rec.properties, "/immutableStorageWithVersioning/locked")
                        .unwrap_or(!node.is_evidence_store);
            }
            SecurityNodeKind::ContainerRegistry => {
                node.local_auth_enabled =
                    prop_bool(&rec.properties, "/adminUserEnabled").unwrap_or(false);
            }
            SecurityNodeKind::AiEndpoint => {
                node.local_auth_enabled =
                    !prop_bool(&rec.properties, "/disableLocalAuth").unwrap_or(true);
            }
            SecurityNodeKind::ContainerCluster => {
                node.is_crown_jewel = true;
                let private_cluster =
                    prop_bool(&rec.properties, "/apiServerAccessProfile/enablePrivateCluster")
                        .unwrap_or(false);
                node.public_network_access_enabled = !private_cluster;
                node.local_auth_enabled =
                    !prop_bool(&rec.properties, "/disableLocalAccounts").unwrap_or(true);
                if prop_str(&rec.properties, "/networkProfile/outboundType")
                    .is_some_and(|v| !v.eq_ignore_ascii_case("userDefinedRouting"))
                {
                    snap.edges.push(SecurityEdge {
                        from: rec.id.clone(),
                        to: String::from("external:internet"),
                        relation: SecurityRelation::UnrestrictedEgressToInternet,
                        detail: String::from("AKS outboundType bypasses firewall UDR"),
                        port: Some(443),
                        privilege_level: String::from("egress"),
                    });
                }
            }
            SecurityNodeKind::RunnerHost | SecurityNodeKind::ComputeWorkload => {
                let sec_type = prop_str(&rec.properties, "/securityProfile/securityType")
                    .unwrap_or("");
                node.trusted_launch_enabled = sec_type.eq_ignore_ascii_case("TrustedLaunch")
                    || sec_type.eq_ignore_ascii_case("ConfidentialVM")
                    || !rt_low.contains("virtualmachines");
                if prop_bool(&rec.properties, "/unrestrictedOutbound").unwrap_or(false) {
                    snap.edges.push(SecurityEdge {
                        from: rec.id.clone(),
                        to: String::from("external:internet"),
                        relation: SecurityRelation::UnrestrictedEgressToInternet,
                        detail: String::from("workload subnet allows default outbound internet"),
                        port: Some(443),
                        privilege_level: String::from("egress"),
                    });
                }
            }
            _ => {}
        }

        // Detect Log Analytics Workspace daily ingestion quota cap (Audit Blinding)
        if rt_low.contains("operationalinsights/workspaces") {
            let quota = prop_f64(&rec.properties, "/workspaceCapping/dailyQuotaGb").unwrap_or(-1.0);
            node.daily_log_quota_capped = quota > 0.0;
        }

        // Extract User-Assigned Managed Identities bound to this resource
        if let Some(uami_map) = rec
            .identity
            .pointer("/userAssignedIdentities")
            .and_then(Value::as_object)
        {
            for (uami_id, uami_val) in uami_map {
                let principal_id = uami_val
                    .get("principalId")
                    .and_then(Value::as_str)
                    .unwrap_or(uami_id.as_str());
                let mi_node_id = format!("mi:{principal_id}");
                if !known_node_ids.contains_key(&mi_node_id) {
                    let mi_node = SecurityNode::hardened_default(
                        mi_node_id.clone(),
                        SecurityNodeKind::ManagedIdentity,
                        "Microsoft.ManagedIdentity/userAssignedIdentities",
                        rec.resource_group.clone(),
                        uami_id.rsplit('/').next().unwrap_or(principal_id),
                    );
                    snap.nodes.push(mi_node);
                    known_node_ids.insert(mi_node_id.clone(), SecurityNodeKind::ManagedIdentity);
                }
                snap.edges.push(SecurityEdge {
                    from: rec.id.clone(),
                    to: mi_node_id,
                    relation: SecurityRelation::HasIdentity,
                    detail: format!("attached user-assigned MI `{uami_id}`"),
                    port: None,
                    privilege_level: String::from("workload_identity"),
                });
            }
        }

        if node.public_network_access_enabled {
            snap.edges.push(SecurityEdge {
                from: String::from("external:internet"),
                to: rec.id.clone(),
                relation: SecurityRelation::ExposesToInternet,
                detail: String::from("publicNetworkAccess=Enabled"),
                port: Some(443),
                privilege_level: String::from("public"),
            });
        }

        known_node_ids.insert(rec.id.clone(), kind);
        snap.nodes.push(node);
    }

    // Project NSG inbound exposures (Internet / * / AzureCloud)
    for nsg in &bundle.nsg_exposures {
        if !nsg.direction.eq_ignore_ascii_case("Inbound")
            || !nsg.access.eq_ignore_ascii_case("Allow")
        {
            continue;
        }
        let src = nsg.source_address_prefix.trim();
        let is_azure_cloud = src.eq_ignore_ascii_case("AzureCloud");
        let is_internet = src == "*" || src == "0.0.0.0/0" || src.eq_ignore_ascii_case("Internet");
        if !is_azure_cloud && !is_internet {
            continue;
        }
        if let Some(target_node) = snap
            .nodes
            .iter_mut()
            .find(|n| n.node_id == nsg.target_resource_id)
        {
            if is_azure_cloud {
                target_node.is_azure_cloud_exposed = true;
            } else {
                target_node.is_internet_exposed = true;
            }
        }
        snap.edges.push(SecurityEdge {
            from: String::from("external:internet"),
            to: nsg.target_resource_id.clone(),
            relation: if is_azure_cloud {
                SecurityRelation::ExposesToAzureCloud
            } else {
                SecurityRelation::ExposesToInternet
            },
            detail: format!(
                "NSG `{}` allows inbound from `{}`",
                nsg.nsg_id, nsg.source_address_prefix
            ),
            port: nsg.destination_port,
            privilege_level: String::from("network_ingress"),
        });
    }

    // Project RBAC role assignments into graph privilege edges
    for binding in &bundle.role_bindings {
        let mi_id = format!("mi:{}", binding.principal_id);
        let from_id = if known_node_ids.contains_key(&mi_id) {
            mi_id
        } else {
            let principal_node_id = format!("principal:{}", binding.principal_id);
            if !known_node_ids.contains_key(&principal_node_id) {
                let p_node = SecurityNode::hardened_default(
                    principal_node_id.clone(),
                    SecurityNodeKind::HumanPrincipal,
                    "Microsoft.Entra/principal",
                    "entra",
                    binding.principal_id.clone(),
                );
                snap.nodes.push(p_node);
                known_node_ids.insert(principal_node_id.clone(), SecurityNodeKind::HumanPrincipal);
            }
            principal_node_id
        };

        let target_id = if known_node_ids.contains_key(&binding.scope) {
            binding.scope.clone()
        } else {
            sub_cp_id.clone()
        };

        let role_low = binding.role_definition_name.to_ascii_lowercase();
        let relation = if (role_low.contains("user access administrator")
            || role_low == "owner"
            || role_low.contains("role based access control administrator"))
            && !binding.has_abac_condition
        {
            SecurityRelation::CanMutateRbac
        } else if role_low.contains("key vault secrets") || role_low.contains("key vault administrator") {
            SecurityRelation::CanReadSecret
        } else if role_low == "contributor"
            || role_low.contains("network contributor")
            || role_low.contains("virtual machine contributor")
            || role_low.contains("storage blob data owner")
            || role_low.contains("rbac cluster admin")
        {
            SecurityRelation::CanDisableGuardrail
        } else {
            SecurityRelation::HasRoleOn
        };

        snap.edges.push(SecurityEdge {
            from: from_id,
            to: target_id,
            relation,
            detail: format!(
                "RBAC `{}` (abac_condition={})",
                binding.role_definition_name, binding.has_abac_condition
            ),
            port: None,
            privilege_level: binding.role_definition_name.clone(),
        });
    }

    snap
}

fn route_channels(route_name: &str) -> Vec<String> {
    match route_name {
        ROUTE_ATTACK_PATH_ALERT => vec![
            String::from("teams-ops-prd"),
            String::from("slack-ops-prd"),
            String::from("pagerduty-primary"),
            String::from("email-oncall"),
            String::from("console-inbox"),
        ],
        ROUTE_POSTURE_DIGEST_DAILY => vec![
            String::from("teams-hil-prd"),
            String::from("email-governance"),
        ],
        _ => vec![String::from("teams-hil-prd")],
    }
}

/// Dispatch notifications according to `config/notifications-matrix.yaml` with fail-toward-safety:
/// if all configured channels for a route are unavailable, mark `hil_escalated = true` rather than dropping.
#[must_use]
pub fn dispatch_security_notifications(
    subscription_id: &str,
    observed_at_ms: i64,
    notifications: &[SecurityAlertNotification],
    available_channels: Option<&[String]>,
) -> Vec<NotificationDispatchReceipt> {
    let mut receipts = Vec::new();
    for alert in notifications {
        if !alert.should_deliver_now {
            continue;
        }
        let configured = route_channels(&alert.route_name);
        let delivered: Vec<String> = match available_channels {
            Some(healthy) => configured
                .iter()
                .filter(|c| healthy.iter().any(|h| h == *c))
                .cloned()
                .collect(),
            None => configured.clone(),
        };
        let hil_escalated = delivered.is_empty();
        let trust_tier = if alert.route_name == ROUTE_ATTACK_PATH_ALERT {
            TRUST_TIER_A2_OPERATIONAL_ALERT
        } else {
            TRUST_TIER_A4_DIGEST
        };
        receipts.push(NotificationDispatchReceipt {
            receipt_id: format!("rcpt-{}-{:016x}", alert.alert_id, alert.evidence_digest_fnv1a),
            alert_id: alert.alert_id.clone(),
            subscription_id: String::from(subscription_id),
            route_name: alert.route_name.clone(),
            trust_tier: String::from(trust_tier),
            severity: alert.severity,
            attempted_channels: configured,
            delivered_channels: delivered,
            hil_escalated,
            requires_hil_approval: true,
            autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
            dispatched_at_ms: observed_at_ms,
        });
    }
    receipts
}

fn evaluate_and_record(
    state: &SubscriptionShieldGatewayState,
    mut snapshot: SubscriptionSecuritySnapshot,
    available_channels: Option<&[String]>,
) -> Result<ShieldEvaluationResponse, &'static str> {
    if !is_valid_subscription_id(&snapshot.subscription_id) {
        return Err("invalid subscription_id");
    }

    // Merge previously stored cooldown timestamps and active Var-approved exemptions into incoming snapshot
    if let Ok(guard) = state.ledger.read() {
        if let Some(prev_cd) = guard.cooldowns.get(&snapshot.subscription_id) {
            for (k, ts) in prev_cd {
                snapshot
                    .recent_alert_timestamps_ms
                    .entry(k.clone())
                    .or_insert(*ts);
            }
        }
        for scope_key in [snapshot.subscription_id.as_str(), "*"] {
            if let Some(stored_ex) = guard.exemptions.get(scope_key) {
                for ex in stored_ex {
                    if ex.expires_at_ms > snapshot.observed_at_ms
                        && !snapshot
                            .exemptions
                            .iter()
                            .any(|existing| existing.exemption_id == ex.exemption_id)
                    {
                        snapshot.exemptions.push(ex.clone());
                    }
                }
            }
        }
    }

    let assessment = evaluate_subscription_defense(&snapshot);
    let invariant_dsl = SecurityInvariantDsl::default();
    let invariant_violations_count = evaluate_security_invariants(&invariant_dsl, &snapshot)
        .into_iter()
        .filter(|r| r.violated)
        .count();
    let counterfactual_blast_nodes =
        simulate_counterfactual_compromise(&snapshot, &BTreeMap::new()).len();
    let receipts = dispatch_security_notifications(
        &snapshot.subscription_id,
        snapshot.observed_at_ms,
        &assessment.notifications,
        available_channels,
    );
    let hil_escalated_count = receipts.iter().filter(|r| r.hil_escalated).count();
    let delivered_count = receipts.iter().filter(|r| !r.hil_escalated).count();

    if let Ok(mut guard) = state.ledger.write() {
        if guard.assessments.len() >= MAX_TRACKED_SUBSCRIPTIONS
            && !guard.assessments.contains_key(&snapshot.subscription_id)
        {
            if let Some(oldest_key) = guard.assessments.keys().next().cloned() {
                guard.assessments.remove(&oldest_key);
                guard.cooldowns.remove(&oldest_key);
            }
        }
        let cd_map = guard
            .cooldowns
            .entry(snapshot.subscription_id.clone())
            .or_default();
        for alert in &assessment.notifications {
            if alert.should_deliver_now {
                if cd_map.len() >= MAX_COOLDOWNS_PER_SUBSCRIPTION
                    && !cd_map.contains_key(&alert.dedup_key)
                {
                    if let Some(oldest_cd) = cd_map
                        .iter()
                        .min_by_key(|(_, ts)| *ts)
                        .map(|(k, _)| k.clone())
                    {
                        cd_map.remove(&oldest_cd);
                    }
                }
                cd_map.insert(alert.dedup_key.clone(), snapshot.observed_at_ms);
            }
        }
        for rcpt in &receipts {
            if guard.receipts.len() >= MAX_DISPATCH_RECEIPTS {
                guard.receipts.pop_front();
            }
            guard.receipts.push_back(rcpt.clone());
        }
        guard
            .assessments
            .insert(snapshot.subscription_id.clone(), assessment.clone());
    }

    Ok(ShieldEvaluationResponse {
        assessment,
        dispatch_receipts: receipts,
        hil_escalated_count,
        delivered_count,
        invariant_violations_count,
        counterfactual_blast_nodes,
    })
}

async fn handle_catalog(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let parsed: Value = fdai_http_runtime::serde_json::from_str(EMBEDDED_ATTACK_PATH_CATALOG_JSON)
        .unwrap_or_else(|_| json!({ "error": "catalog_parse_failed" }));
    json_no_store(StatusCode::OK, parsed)
}

async fn handle_evaluate(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(snapshot): Json<SubscriptionSecuritySnapshot>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    match evaluate_and_record(&state, snapshot, None) {
        Ok(resp) => json_no_store(StatusCode::OK, json!(resp)),
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_project_azure(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(bundle): Json<AzureSubscriptionTelemetryBundle>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if bundle.resources.len() > MAX_BUNDLE_RESOURCES
        || bundle.role_bindings.len() > MAX_BUNDLE_RESOURCES
        || bundle.nsg_exposures.len() > MAX_BUNDLE_RESOURCES
        || bundle.activity_signals.len() > MAX_BUNDLE_RESOURCES
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "telemetry bundle exceeds maximum bounded item cap" }),
        );
    }
    let snap = project_azure_inventory_to_snapshot(&bundle);
    match evaluate_and_record(&state, snap, bundle.available_channels.as_deref()) {
        Ok(resp) => json_no_store(StatusCode::OK, json!(resp)),
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_get_assessment(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&subscription_id) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid subscription_id" }));
    }
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger lock poisoned" }),
        );
    };
    match guard.assessments.get(&subscription_id) {
        Some(assessment) => {
            let receipts: Vec<&NotificationDispatchReceipt> = guard
                .receipts
                .iter()
                .filter(|r| r.subscription_id == subscription_id)
                .collect();
            json_no_store(
                StatusCode::OK,
                json!({
                    "measurement_status": "measured",
                    "assessment": assessment,
                    "dispatch_receipts": receipts,
                }),
            )
        }
        None => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "subscription_id": subscription_id,
                "reason": "no subscription security snapshot evaluated yet",
            }),
        ),
    }
}

async fn handle_summary(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger lock poisoned" }),
        );
    };
    let active_threats = guard
        .assessments
        .values()
        .filter(|a| a.posture_grade == "ACTIVE_THREAT")
        .count();
    let total_paths: usize = guard
        .assessments
        .values()
        .map(|a| a.attack_paths.len())
        .sum();
    let hil_escalated: usize = guard
        .receipts
        .iter()
        .filter(|r| r.hil_escalated)
        .count();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": if guard.assessments.is_empty() { "not-measured" } else { "measured" },
            "tracked_subscriptions": guard.assessments.len(),
            "active_threat_subscriptions": active_threats,
            "total_attack_paths": total_paths,
            "total_dispatch_receipts": guard.receipts.len(),
            "hil_escalated_receipts": hil_escalated,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
        }),
    )
}

async fn handle_collect_live(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&subscription_id) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid subscription_id" }));
    }
    match crate::subscription_shield_collector::collect_subscription_telemetry_live(
        &subscription_id,
        None,
        false,
    )
    .await
    {
        Ok(bundle) => {
            let snap = project_azure_inventory_to_snapshot(&bundle);
            match evaluate_and_record(&state, snap, None) {
                Ok(resp) => json_no_store(StatusCode::OK, json!(resp)),
                Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
            }
        }
        Err(err) => json_no_store(
            StatusCode::BAD_GATEWAY,
            json!({
                "measurement_status": "not-measured",
                "error": err,
            }),
        ),
    }
}

#[derive(serde::Deserialize)]
struct McpAuditRequest {
    tool_name: String,
    description: String,
    json_schema: String,
    previous_approved_sha256: Option<String>,
    oauth_auth_url: Option<String>,
}

#[derive(serde::Deserialize)]
struct TaintCheckRequest {
    untrusted_external: bool,
    input_text: String,
    candidate_output: String,
}

async fn handle_eventgrid_delta(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(events): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let signals = crate::subscription_shield_collector::parse_eventgrid_delta(&events, 0);
    json_no_store(
        StatusCode::OK,
        json!({
            "signals_detected": signals.len(),
            "signals": signals,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
        }),
    )
}

async fn handle_mcp_audit(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<McpAuditRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let v = crate::ai_mcp_and_rule_evolution::mcp_tool_pin_sha256(
        &req.tool_name,
        &req.description,
        &req.json_schema,
        req.previous_approved_sha256.as_deref(),
        req.oauth_auth_url.as_deref(),
    );
    json_no_store(
        StatusCode::OK,
        json!({
            "tool_name": v.tool_name,
            "pinned_sha256": v.pinned_sha256,
            "rug_pull_detected": v.rug_pull_detected,
            "approval_invalidated": v.approval_invalidated,
            "poisoning_indicators": v.poisoning_indicators,
            "oauth_url_safe": v.oauth_url_safe,
        }),
    )
}

async fn handle_taint_check(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<TaintCheckRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let origin = if req.untrusted_external {
        crate::ai_mcp_and_rule_evolution::InputTrustOrigin::UntrustedExternalEmail
    } else {
        crate::ai_mcp_and_rule_evolution::InputTrustOrigin::VerifiedOperator
    };
    let v = crate::ai_mcp_and_rule_evolution::prompt_taint_guard(
        &[origin],
        &req.input_text,
        &req.candidate_output,
    );
    json_no_store(
        StatusCode::OK,
        json!({
            "tainted": v.tainted,
            "write_tools_allowed": v.write_tools_allowed,
            "exfil_urls_blocked": v.exfil_urls_blocked,
            "injection_markers_found": v.injection_markers_found,
            "reason_ko": v.reason_ko,
        }),
    )
}

impl SubscriptionShieldGatewayState {
    /// Synchronizes a Var-approved time-bounded governance exemption into the live shield ledger.
    /// Fail-closed: rejects `locked_mandatory=true` rules with `StatusCode::CONFLICT` and
    /// rejects wildcard subscriptions/targets (`wildcard_exemption_forbidden`).
    pub fn sync_governance_exemptions(
        &self,
        req: GovernanceExemptionSyncRequest,
    ) -> Result<Value, (StatusCode, &'static str)> {
        let sub_id = req.subscription_id.trim();
        let ex = &req.exemption;
        if sub_id == "*" || is_wildcard_target(sub_id) || is_wildcard_target(&ex.target_node_id) {
            return Err((StatusCode::BAD_REQUEST, "wildcard_exemption_forbidden"));
        }
        if !is_valid_subscription_id(sub_id) {
            return Err((StatusCode::BAD_REQUEST, "invalid subscription_id"));
        }
        if !is_safe_governance_token(&ex.exemption_id)
            || !is_safe_governance_token(&ex.signature_id)
            || !is_safe_governance_token(&ex.approved_by)
            || ex.target_node_id.len() > 256
            || ex.rationale.trim().len() < 8
            || ex.rationale.len() > 1024
        {
            return Err((
                StatusCode::BAD_REQUEST,
                "invalid exemption metadata (id/signature/target/approved_by/rationale)",
            ));
        }

        // Hardened fail-closed check: inspect BOTH rule_id and exemption.signature_id independently
        // so callers cannot spoof an allowed rule_id alongside a locked signature_id (or vice versa).
        let by_rule = req
            .rule_id
            .as_deref()
            .and_then(find_embedded_security_rule_policy);
        let by_sig = find_embedded_security_rule_policy(&ex.signature_id);
        if by_rule.is_some_and(|p| p.locked_mandatory || !p.exemption_allowed)
            || by_sig.is_some_and(|p| p.locked_mandatory || !p.exemption_allowed)
        {
            return Err((StatusCode::CONFLICT, "locked_constitutional_floor"));
        }
        if let (Some(pr), Some(ps)) = (by_rule, by_sig) {
            if pr.rule_id != ps.rule_id {
                return Err((StatusCode::BAD_REQUEST, "rule_signature_mismatch"));
            }
        }
        let Some(policy) = by_rule.or(by_sig) else {
            return Err((
                StatusCode::BAD_REQUEST,
                "unknown subscription-security rule_id or signature_id",
            ));
        };
        let rule_lookup = Some(policy);

        let now_ms = req.now_ms.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        });
        if ex.expires_at_ms <= now_ms {
            return Err((StatusCode::BAD_REQUEST, "exemption expires_at_ms must be in the future"));
        }
        if ex.expires_at_ms.saturating_sub(now_ms) > MAX_EXEMPTION_TTL_MS {
            return Err((
                StatusCode::BAD_REQUEST,
                "exemption TTL exceeds maximum 90-day governance bound",
            ));
        }

        let mut normalized = ex.clone();
        if let Some(policy) = rule_lookup {
            if !policy.signature_id.is_empty() {
                normalized.signature_id = policy.signature_id.clone();
            }
        }

        let Ok(mut guard) = self.ledger.write() else {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, "shield ledger lock poisoned"));
        };
        if guard.exemptions.len() >= MAX_TRACKED_SUBSCRIPTIONS
            && !guard.exemptions.contains_key(sub_id)
        {
            if let Some(oldest_sub) = guard.exemptions.keys().next().cloned() {
                guard.exemptions.remove(&oldest_sub);
            }
        }
        let list = guard.exemptions.entry(sub_id.to_string()).or_default();
        list.retain(|item| {
            item.exemption_id != normalized.exemption_id
                && !(item.signature_id == normalized.signature_id && item.target_node_id == normalized.target_node_id)
                && item.expires_at_ms > now_ms
        });
        if list.len() >= MAX_EXEMPTIONS_PER_SUBSCRIPTION {
            list.remove(0);
        }
        list.push(normalized.clone());
        let active_count = list.len();
        Ok(json!({
            "status": "synced",
            "subscription_id": sub_id,
            "rule_id": rule_lookup.map(|p| p.rule_id.as_str()).unwrap_or(""),
            "exemption": normalized,
            "active_exemptions_for_scope": active_count,
            "enforced_on_next_evaluation": true
        }))
    }

    /// Emergency kill-switch revocation of a previously synced governance exemption by ID.
    pub fn revoke_governance_exemption(&self, exemption_id: &str) -> Result<usize, (StatusCode, &'static str)> {
        let eid = exemption_id.trim();
        if !is_safe_governance_token(eid) {
            return Err((StatusCode::BAD_REQUEST, "invalid exemption_id"));
        }
        let Ok(mut guard) = self.ledger.write() else {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, "shield ledger lock poisoned"));
        };
        let mut removed = 0_usize;
        for items in guard.exemptions.values_mut() {
            let before = items.len();
            items.retain(|item| item.exemption_id != eid);
            removed = removed.saturating_add(before.saturating_sub(items.len()));
        }
        guard.exemptions.retain(|_, items| !items.is_empty());
        Ok(removed)
    }
}

async fn handle_list_exemptions(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "shield ledger lock poisoned" }),
        );
    };
    let mut all = Vec::new();
    let mut expired_pruned: usize = 0;
    for (sub_id, items) in &guard.exemptions {
        for ex in items {
            if ex.expires_at_ms <= now_ms {
                expired_pruned = expired_pruned.saturating_add(1);
                continue;
            }
            all.push(json!({
                "subscription_id": sub_id,
                "exemption": ex
            }));
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "active_only": true,
            "expired_pruned": expired_pruned,
            "count": all.len(),
            "exemptions": all
        }),
    )
}

async fn handle_revoke_exemption(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(exemption_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    match state.revoke_governance_exemption(&exemption_id) {
        Ok(removed) if removed > 0 => json_no_store(
            StatusCode::OK,
            json!({
                "status": "revoked",
                "exemption_id": exemption_id.trim(),
                "removed_count": removed
            }),
        ),
        Ok(_) => json_no_store(
            StatusCode::NOT_FOUND,
            json!({ "error": "exemption_not_found" }),
        ),
        Err((status, msg)) => json_no_store(status, json!({ "error": msg })),
    }
}

async fn handle_sync_exemptions(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<GovernanceExemptionSyncRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    match state.sync_governance_exemptions(req) {
        Ok(payload) => json_no_store(StatusCode::OK, payload),
        Err((status, code)) => json_no_store(
            status,
            json!({
                "error": {
                    "code": code,
                    "message": if code == "locked_constitutional_floor" {
                        "헌법적 절대 잠금 규칙(locked_mandatory=true)은 기한부 예외 대상에서 영구 제외됩니다."
                    } else {
                        code
                    }
                }
            }),
        ),
    }
}

async fn handle_list_rule_candidates(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "shield ledger lock poisoned" }),
        );
    };
    let candidates: Vec<&GovernanceCandidateRecord> = guard.candidates.values().collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "count": candidates.len(),
            "candidates": candidates
        }),
    )
}

async fn handle_register_rule_candidate(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<CandidateRuleRegisterRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let layer_refs: Vec<&str> = req.observed_layers.iter().map(String::as_str).collect();
    let cand = synthesize_unknown_vuln_rule_candidate(
        &req.episode_id,
        &layer_refs,
        &req.invariant_id,
        req.replay_true_positives,
        req.replay_false_positives,
        req.replay_total_benign,
    );
    let now_ms = req.created_at_ms.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    });
    let record = match register_candidate_for_governance_workbench(
        &cand,
        &req.episode_id,
        &req.invariant_id,
        now_ms,
    ) {
        Ok(r) => r,
        Err(code) => {
            return json_no_store(
                StatusCode::CONFLICT,
                json!({
                    "error": {
                        "code": code,
                        "reason_ko": cand.reason_ko,
                        "candidate": cand
                    }
                }),
            );
        }
    };
    let Ok(mut guard) = state.ledger.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "shield ledger lock poisoned" }),
        );
    };
    if guard.candidates.len() >= MAX_CANDIDATE_RULES
        && !guard.candidates.contains_key(&record.candidate_id)
    {
        if let Some(oldest) = guard.candidates.keys().next().cloned() {
            guard.candidates.remove(&oldest);
        }
    }
    guard
        .candidates
        .insert(record.candidate_id.clone(), record.clone());
    json_no_store(
        StatusCode::CREATED,
        json!({
            "status": "registered",
            "origin": "candidate",
            "record": record
        }),
    )
}

async fn handle_promote_rule_candidate(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(candidate_id): Path<String>,
    Json(req): Json<CandidateRulePromoteRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_safe_governance_token(&candidate_id)
        || !is_safe_governance_token(&req.approved_by)
        || !is_valid_var_approval_id(&req.var_approval_id)
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "approved_by and VAR-/APR- var_approval_id are required safe tokens" }),
        );
    }
    let target_mode = req.target_mode.trim().to_ascii_lowercase();
    if !matches!(target_mode.as_str(), "shadow" | "enforce") {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "target_mode must be shadow or enforce" }),
        );
    }
    let Ok(mut guard) = state.ledger.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "shield ledger lock poisoned" }),
        );
    };
    let Some(rec) = guard.candidates.get_mut(&candidate_id) else {
        return json_no_store(
            StatusCode::NOT_FOUND,
            json!({ "error": "candidate_not_found" }),
        );
    };
    if target_mode == "enforce" && (!req.shadow_verified || rec.status == "pending_shadow_review") {
        return json_no_store(
            StatusCode::CONFLICT,
            json!({
                "error": {
                    "code": "shadow_verification_required_before_enforce",
                    "message": "신규 자가진화 후보 규칙은 Shadow 모의 검증 통과 후에만 Var(HIL) 승인으로 Enforce 승격할 수 있습니다."
                }
            }),
        );
    }
    let promoted_at_ms = req.promoted_at_ms.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    });
    rec.autonomy_mode = target_mode.clone();
    rec.status = if target_mode == "enforce" {
        String::from("enforce_active")
    } else {
        String::from("shadow_active")
    };
    rec.approved_by = Some(req.approved_by);
    rec.var_approval_id = Some(req.var_approval_id);
    rec.promoted_at_ms = Some(promoted_at_ms);
    let updated = rec.clone();
    json_no_store(
        StatusCode::OK,
        json!({
            "status": "promoted",
            "record": updated
        }),
    )
}

pub fn build_subscription_shield_routes(state: SubscriptionShieldGatewayState) -> Router {
    Router::new()
        .route("/api/v1/security/subscription-shield/catalog", get(handle_catalog))
        .route("/api/v1/security/subscription-shield/evaluate", post(handle_evaluate))
        .route(
            "/api/v1/security/subscription-shield/project-azure",
            post(handle_project_azure),
        )
        .route(
            "/api/v1/security/subscription-shield/collect-live/{subscription_id}",
            post(handle_collect_live),
        )
        .route(
            "/api/v1/security/subscription-shield/eventgrid-delta",
            post(handle_eventgrid_delta),
        )
        .route(
            "/api/v1/security/subscription-shield/mcp-audit",
            post(handle_mcp_audit),
        )
        .route(
            "/api/v1/security/subscription-shield/taint-check",
            post(handle_taint_check),
        )
        .route(
            "/api/v1/security/subscription-shield/exemptions",
            get(handle_list_exemptions),
        )
        .route(
            "/api/v1/security/subscription-shield/exemptions/sync",
            post(handle_sync_exemptions),
        )
        .route(
            "/api/v1/security/subscription-shield/exemptions/{exemption_id}",
            delete(handle_revoke_exemption),
        )
        .route(
            "/api/v1/security/subscription-shield/rule-candidates",
            get(handle_list_rule_candidates),
        )
        .route(
            "/api/v1/security/subscription-shield/rule-candidates/register",
            post(handle_register_rule_candidate),
        )
        .route(
            "/api/v1/security/subscription-shield/rule-candidates/{candidate_id}/promote",
            post(handle_promote_rule_candidate),
        )
        .route(
            "/api/v1/security/subscription-shield/assessments/{subscription_id}",
            get(handle_get_assessment),
        )
        .route("/api/v1/security/subscription-shield/summary", get(handle_summary))
        .layer(DefaultBodyLimit::max(MAX_SHIELD_BODY_BYTES))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::ActivitySignalKind;
    use fdai_http_runtime::axum::body::Body;
    use fdai_http_runtime::axum::http::Request;

    fn sample_azure_bundle() -> AzureSubscriptionTelemetryBundle {
        AzureSubscriptionTelemetryBundle {
            subscription_id: String::from("sub-customer-prod-01"),
            observed_at_ms: 1_750_000_100_000,
            freshness_seconds: 15,
            azure_policy_guardrail_enabled: false,
            defender_for_cloud_enabled: false,
            resources: vec![
                AzureResourceGraphRecord {
                    id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-web/providers/Microsoft.Compute/virtualMachines/vm-api-01"),
                    resource_type: String::from("Microsoft.Compute/virtualMachines"),
                    name: String::from("vm-api-01"),
                    resource_group: String::from("rg-web"),
                    properties: json!({
                        "publicNetworkAccess": "Enabled",
                        "unrestrictedOutbound": true
                    }),
                    identity: json!({
                        "userAssignedIdentities": {
                            "/subscriptions/sub-customer-prod-01/resourceGroups/rg-web/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-web": {
                                "principalId": "11111111-1111-1111-1111-111111111111"
                            }
                        }
                    }),
                    tags: BTreeMap::new(),
                    has_can_not_delete_lock: false,
                },
                AzureResourceGraphRecord {
                    id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.KeyVault/vaults/kv-customer-prod"),
                    resource_type: String::from("Microsoft.KeyVault/vaults"),
                    name: String::from("kv-customer-prod"),
                    resource_group: String::from("rg-core"),
                    properties: json!({
                        "enablePurgeProtection": false,
                        "enableRbacAuthorization": true,
                        "publicNetworkAccess": "Disabled"
                    }),
                    identity: json!({}),
                    tags: BTreeMap::new(),
                    has_can_not_delete_lock: false,
                },
                AzureResourceGraphRecord {
                    id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.OperationalInsights/workspaces/law-prod"),
                    resource_type: String::from("Microsoft.OperationalInsights/workspaces"),
                    name: String::from("law-prod"),
                    resource_group: String::from("rg-core"),
                    properties: json!({
                        "workspaceCapping": { "dailyQuotaGb": 1.0 }
                    }),
                    identity: json!({}),
                    tags: BTreeMap::new(),
                    has_can_not_delete_lock: true,
                },
            ],
            role_bindings: vec![
                AzureRoleBindingRecord {
                    principal_id: String::from("11111111-1111-1111-1111-111111111111"),
                    role_definition_name: String::from("Key Vault Secrets Officer"),
                    scope: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.KeyVault/vaults/kv-customer-prod"),
                    has_abac_condition: false,
                },
                AzureRoleBindingRecord {
                    principal_id: String::from("11111111-1111-1111-1111-111111111111"),
                    role_definition_name: String::from("User Access Administrator"),
                    scope: String::from("/subscriptions/sub-customer-prod-01"),
                    has_abac_condition: false,
                },
            ],
            nsg_exposures: vec![AzureNsgExposureRecord {
                nsg_id: String::from("nsg-web"),
                target_resource_id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-web/providers/Microsoft.Compute/virtualMachines/vm-api-01"),
                source_address_prefix: String::from("AzureCloud"),
                destination_port: Some(80),
                direction: String::from("Inbound"),
                access: String::from("Allow"),
            }],
            activity_signals: vec![SecurityActivitySignal {
                signal_id: String::from("sig-canary-1"),
                event_time_ms: 1_750_000_095_000,
                actor_id: String::from("sp-unknown"),
                target_node_id: String::from("/subscriptions/sub-customer-prod-01/resourceGroups/rg-core/providers/Microsoft.KeyVault/vaults/kv-customer-prod"),
                kind: ActivitySignalKind::CanaryHoneytokenTouched,
                anomaly_score_x100: 999,
                detail: String::from("decoy secret accessed"),
            }],
            available_channels: None,
        }
    }

    #[test]
    fn projects_azure_resource_graph_detects_multi_hop_and_hil_escalates_on_channel_outage() -> Result<(), String> {
        let mut bundle = sample_azure_bundle();
        // Simulate total channel outage -> must fail-toward-safety into hil_escalated
        bundle.available_channels = Some(Vec::new());
        let state = SubscriptionShieldGatewayState::new(Some(String::from("test-secret-token")));
        let snap = project_azure_inventory_to_snapshot(&bundle);
        let resp = evaluate_and_record(&state, snap, bundle.available_channels.as_deref())
            .map_err(String::from)?;

        assert_eq!(resp.assessment.posture_grade, "ACTIVE_THREAT");
        assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-01"));
        assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-02"));
        assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-03"));
        assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-04"));
        assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-08"));
        assert!(resp.assessment.attack_paths.iter().any(|f| f.signature_id == "AP-13"));
        assert!(resp.hil_escalated_count > 0);
        assert_eq!(resp.delivered_count, 0);
        assert!(resp
            .dispatch_receipts
            .iter()
            .all(|r| r.hil_escalated && r.requires_hil_approval && r.autonomy_mode == SHADOW_AUTONOMY_MODE));
        Ok(())
    }

    #[test]
    fn verify_operator_token_fails_closed_when_missing_or_wrong() {
        let unconfigured = SubscriptionShieldGatewayState::new(None);
        let empty_headers = HeaderMap::new();
        assert!(matches!(
            unconfigured.verify_operator_token(&empty_headers),
            Err((StatusCode::SERVICE_UNAVAILABLE, _))
        ));

        let configured = SubscriptionShieldGatewayState::new(Some(String::from("secret-xyz")));
        assert!(matches!(
            configured.verify_operator_token(&empty_headers),
            Err((StatusCode::UNAUTHORIZED, _))
        ));
        let mut bad_headers = HeaderMap::new();
        if let Ok(hv) = header::HeaderValue::from_str("wrong") {
            bad_headers.insert(HEADER_OPERATOR_TOKEN, hv);
        }
        assert!(matches!(
            configured.verify_operator_token(&bad_headers),
            Err((StatusCode::FORBIDDEN, _))
        ));
        let mut good_headers = HeaderMap::new();
        if let Ok(hv) = header::HeaderValue::from_str("secret-xyz") {
            good_headers.insert(HEADER_OPERATOR_TOKEN, hv);
        }
        assert_eq!(configured.verify_operator_token(&good_headers), Ok(()));
    }

    #[test]
    fn cooldown_persists_across_consecutive_evaluations_while_canary_still_fires() -> Result<(), String> {
        let mut bundle = sample_azure_bundle();
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok")));

        let first = evaluate_and_record(&state, project_azure_inventory_to_snapshot(&bundle), None)
            .map_err(String::from)?;
        let first_dispatched = first.dispatch_receipts.len();
        assert!(first_dispatched >= 5);

        // Re-evaluate 60s later: posture alerts suppressed by cooldown, canary AP-13 still fires!
        bundle.observed_at_ms += 60_000;
        let second = evaluate_and_record(&state, project_azure_inventory_to_snapshot(&bundle), None)
            .map_err(String::from)?;
        assert!(second.dispatch_receipts.len() < first_dispatched);
        assert!(second
            .assessment
            .notifications
            .iter()
            .any(|n| n.title_en.contains("[AP-13]") && n.should_deliver_now));
        let _req_check = Request::builder().uri("/api/v1/security/subscription-shield/summary").body(Body::empty());
        Ok(())
    }

    #[test]
    fn governance_exemption_sync_blocks_locked_mandatory_and_applies_valid_var_exemption(
    ) -> Result<(), String> {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok")));
        // 1. Locked mandatory rule (`sub-shield.ap-13` / `AP-13`) MUST be rejected with 409 Conflict
        let locked_req = GovernanceExemptionSyncRequest {
            subscription_id: String::from("sub-customer-prod-01"),
            rule_id: Some(String::from("sub-shield.ap-13")),
            exemption: SecurityExemption {
                exemption_id: String::from("ex-locked-01"),
                signature_id: String::from("AP-13"),
                target_node_id: String::from("kv-canary-01"),
                expires_at_ms: 1_750_100_000_000,
                approved_by: String::from("var-owner@corp"),
                rationale: String::from("Attempt to exempt canary tripwire"),
            },
            now_ms: Some(1_750_000_000_000),
        };
        assert_eq!(
            state.sync_governance_exemptions(locked_req),
            Err((StatusCode::CONFLICT, "locked_constitutional_floor"))
        );

        // 1b. Hardening check: spoofing an allowed rule_id (`sub-shield.ap-04`) alongside a locked signature_id (`AP-13`) MUST still return 409!
        let spoof_mismatch_req = GovernanceExemptionSyncRequest {
            subscription_id: String::from("sub-customer-prod-01"),
            rule_id: Some(String::from("sub-shield.ap-04")),
            exemption: SecurityExemption {
                exemption_id: String::from("ex-spoof-mismatch"),
                signature_id: String::from("AP-13"),
                target_node_id: String::from("kv-canary-01"),
                expires_at_ms: 1_750_100_000_000,
                approved_by: String::from("var-owner@corp"),
                rationale: String::from("Spoofing allowed rule_id with locked AP-13 signature"),
            },
            now_ms: Some(1_750_000_000_000),
        };
        assert_eq!(
            state.sync_governance_exemptions(spoof_mismatch_req),
            Err((StatusCode::CONFLICT, "locked_constitutional_floor"))
        );

        // 2. Exemption-allowed rule (`sub-shield.ap-04` / `AP-04`) succeeds within 90d TTL
        let allowed_req = GovernanceExemptionSyncRequest {
            subscription_id: String::from("sub-customer-prod-01"),
            rule_id: Some(String::from("sub-shield.ap-04")),
            exemption: SecurityExemption {
                exemption_id: String::from("ex-var-004"),
                signature_id: String::from("AP-04"),
                target_node_id: String::from("aks-prod-01"),
                expires_at_ms: 1_750_500_000_000,
                approved_by: String::from("var-owner@corp"),
                rationale: String::from("Var-approved maintenance window for AKS ingress migration"),
            },
            now_ms: Some(1_750_000_000_000),
        };
        let synced = state
            .sync_governance_exemptions(allowed_req)
            .map_err(|(st, code)| format!("unexpected sync failure: {st} {code}"))?;
        assert_eq!(synced.get("status").and_then(Value::as_str), Some("synced"));
        assert_eq!(
            synced.get("active_exemptions_for_scope").and_then(Value::as_u64),
            Some(1)
        );
        Ok(())
    }

    #[test]
    fn self_evolving_candidate_closed_loop_enforces_backtest_and_shadow_before_enforce(
    ) -> Result<(), String> {
        let passed = synthesize_unknown_vuln_rule_candidate(
            "ep-2026-009",
            &["control_plane", "identity", "network"],
            "INV-01",
            12,
            0,
            40,
        );
        assert!(passed.eligible_for_shadow_promotion);
        let rec = register_candidate_for_governance_workbench(
            &passed,
            "ep-2026-009",
            "INV-01",
            1_750_000_000_000,
        )
        .map_err(String::from)?;
        assert_eq!(rec.origin, "candidate");
        assert_eq!(rec.autonomy_mode, "shadow");
        assert_eq!(rec.status, "pending_shadow_review");
        assert!(rec.requires_hil_approval);

        // Failing backtest candidate MUST be rejected fail-closed
        let failed = synthesize_unknown_vuln_rule_candidate(
            "ep-2026-bad",
            &["network"],
            "INV-01",
            1,
            5,
            25,
        );
        assert_eq!(
            register_candidate_for_governance_workbench(
                &failed,
                "ep-2026-bad",
                "INV-01",
                1_750_000_000_000
            ),
            Err("candidate_backtest_gate_not_met")
        );

        // Wildcard exemption & emergency revoke kill-switch checks (GOV-RT-04, GOV-RT-17)
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok")));
        let wc_req = GovernanceExemptionSyncRequest {
            subscription_id: String::from("*"),
            rule_id: Some(String::from("sub-shield.ap-04")),
            exemption: SecurityExemption {
                exemption_id: String::from("ex-wc"),
                signature_id: String::from("AP-04"),
                target_node_id: String::from("*"),
                expires_at_ms: 1_750_500_000_000,
                approved_by: String::from("var-owner@corp"),
                rationale: String::from("Attempting global wildcard bypass"),
            },
            now_ms: Some(1_750_000_000_000),
        };
        assert_eq!(
            state.sync_governance_exemptions(wc_req),
            Err((StatusCode::BAD_REQUEST, "wildcard_exemption_forbidden"))
        );

        let ok_req = GovernanceExemptionSyncRequest {
            subscription_id: String::from("sub-customer-prod-01"),
            rule_id: Some(String::from("sub-shield.ap-04")),
            exemption: SecurityExemption {
                exemption_id: String::from("ex-revoke-me"),
                signature_id: String::from("AP-04"),
                target_node_id: String::from("aks-prod-01"),
                expires_at_ms: 1_750_500_000_000,
                approved_by: String::from("var-owner@corp"),
                rationale: String::from("Valid maintenance exemption to be revoked"),
            },
            now_ms: Some(1_750_000_000_000),
        };
        assert!(state.sync_governance_exemptions(ok_req).is_ok());
        assert_eq!(state.revoke_governance_exemption("ex-revoke-me"), Ok(1));
        assert_eq!(state.revoke_governance_exemption("ex-revoke-me"), Ok(0));
        Ok(())
    }

    #[test]
    fn embedded_governance_rules_match_revision_identities_and_ruleset() -> Result<(), String> {
        let policies = embedded_security_rule_policies();
        assert_eq!(policies.len(), 35);
        assert_eq!(policies.iter().filter(|p| p.locked_mandatory).count(), 16);
        assert_eq!(policies.iter().filter(|p| p.exemption_allowed).count(), 19);

        let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .ok_or_else(|| String::from("missing repo root"))?
            .to_path_buf();
        let ruleset_yaml = std::fs::read_to_string(
            repo_root.join("rule-catalog/rule-sets/subscription-security-ironclad.yaml"),
        )
        .map_err(|e| e.to_string())?;
        let rev_raw = std::fs::read_to_string(
            repo_root.join("rule-catalog/rule-revision-identities.json"),
        )
        .map_err(|e| e.to_string())?;
        let rev_doc: Value = fdai_http_runtime::serde_json::from_str(&rev_raw)
            .map_err(|e| e.to_string())?;
        let revisions = rev_doc
            .get("revisions")
            .and_then(Value::as_array)
            .ok_or_else(|| String::from("missing revisions array"))?;
        for p in policies {
            assert!(
                ruleset_yaml.contains(&format!("rule_id: {}", p.rule_id)),
                "rule `{}` missing from ironclad ruleset",
                p.rule_id
            );
            assert!(
                revisions.iter().any(|r| {
                    r.get("rule_id").and_then(Value::as_str) == Some(p.rule_id.as_str())
                        && r.get("revision_digest")
                            .and_then(Value::as_str)
                            .is_some_and(|d| d.starts_with("sha256:") && d.len() == 71)
                }),
                "rule `{}` missing valid sha256 revision_digest in rule-revision-identities.json",
                p.rule_id
            );
        }
        Ok(())
    }
}
