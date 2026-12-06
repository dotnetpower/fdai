//! Typed contracts for FDAI Subscription-Wide Security Attack-Path Reasoning and Alerting.
//!
//! Covers ontology graph snapshots of every Azure resource in a subscription,
//! deterministic multi-hop attack-path findings, choke-point recommendations,
//! and shadow-mode HIL-gated security alert notifications.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SUBSCRIPTION_SECURITY_SCHEMA_VERSION: &str = "1.0.0";
pub const DEFAULT_MAX_FRESHNESS_SECONDS: u64 = 900;
pub const DEFAULT_ALERT_COOLDOWN_SECONDS: u64 = 3600;
pub const DEFAULT_CORRELATION_WINDOW_MS: i64 = 300_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityNodeKind {
    Internet,
    PublicEndpoint,
    ComputeWorkload,
    ContainerCluster,
    ManagedIdentity,
    HumanPrincipal,
    RoleAssignment,
    KeyVault,
    Database,
    StorageAccount,
    ContainerRegistry,
    AiEndpoint,
    NetworkSecurityGroup,
    SubscriptionControlPlane,
    RunnerHost,
    ManagedDisk,
    DiskSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityNode {
    pub node_id: String,
    pub kind: SecurityNodeKind,
    pub resource_type: String,
    pub resource_group: String,
    pub name: String,
    pub is_internet_exposed: bool,
    pub is_azure_cloud_exposed: bool,
    pub is_crown_jewel: bool,
    pub is_evidence_store: bool,
    pub public_network_access_enabled: bool,
    pub local_auth_enabled: bool,
    pub purge_protection_enabled: bool,
    pub resource_lock_can_not_delete: bool,
    pub worm_locked: bool,
    pub trusted_launch_enabled: bool,
    pub defender_enabled: bool,
    pub azure_policy_guardrail_enabled: bool,
    pub daily_log_quota_capped: bool,
    pub tags: BTreeMap<String, String>,
}

impl SecurityNode {
    #[must_use]
    pub fn hardened_default(
        node_id: impl Into<String>,
        kind: SecurityNodeKind,
        resource_type: impl Into<String>,
        resource_group: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            node_id: node_id.into(),
            kind,
            resource_type: resource_type.into(),
            resource_group: resource_group.into(),
            name: name.into(),
            is_internet_exposed: false,
            is_azure_cloud_exposed: false,
            is_crown_jewel: false,
            is_evidence_store: false,
            public_network_access_enabled: false,
            local_auth_enabled: false,
            purge_protection_enabled: true,
            resource_lock_can_not_delete: true,
            worm_locked: true,
            trusted_launch_enabled: true,
            defender_enabled: true,
            azure_policy_guardrail_enabled: true,
            daily_log_quota_capped: false,
            tags: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityRelation {
    ExposesToInternet,
    ExposesToAzureCloud,
    CanRouteTo,
    HasIdentity,
    HasRoleOn,
    CanReadSecret,
    CanWriteData,
    CanMutateRbac,
    CanDeleteOrPurge,
    CanDisableGuardrail,
    UnrestrictedEgressToInternet,
    SharesHostWith,
    ModifiedBy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityEdge {
    pub from: String,
    pub to: String,
    pub relation: SecurityRelation,
    pub detail: String,
    pub port: Option<u16>,
    pub privilege_level: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivitySignalKind {
    PublicAccessEnabled,
    ResourceLockDeleted,
    PolicyAssignmentDeleted,
    RbacEscalation,
    KeyVaultMassSecretRead,
    LogQuotaExhausted,
    UnsignedImageDeployed,
    CanaryHoneytokenTouched,
    AnomalousOutboundExfiltration,
    SuspiciousPromptInjectionAttempt,
    DiskSnapshotCreated,
    DiskSnapshotSasExported,
    DiskImageOrGalleryExported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityActivitySignal {
    pub signal_id: String,
    pub event_time_ms: i64,
    pub actor_id: String,
    pub target_node_id: String,
    pub kind: ActivitySignalKind,
    /// Anomaly score scaled by 100 (e.g., 350 = z-score 3.50) to keep deterministic integer math.
    pub anomaly_score_x100: u32,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityExemption {
    pub exemption_id: String,
    pub signature_id: String,
    pub target_node_id: String,
    pub expires_at_ms: i64,
    pub approved_by: String,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveChangeWindow {
    pub window_id: String,
    pub scoped_resource_groups: Vec<String>,
    pub starts_at_ms: i64,
    pub ends_at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionSecuritySnapshot {
    pub schema_version: String,
    pub subscription_id: String,
    pub observed_at_ms: i64,
    pub freshness_seconds: u64,
    pub max_freshness_seconds: u64,
    pub alert_cooldown_seconds: u64,
    pub correlation_window_ms: i64,
    pub nodes: Vec<SecurityNode>,
    pub edges: Vec<SecurityEdge>,
    pub activity_signals: Vec<SecurityActivitySignal>,
    pub exemptions: Vec<SecurityExemption>,
    pub active_change_window: Option<ActiveChangeWindow>,
    /// Map of dedup_key -> last_emitted_at_ms for deterministic alert cooldown suppression.
    pub recent_alert_timestamps_ms: BTreeMap<String, i64>,
}

impl SubscriptionSecuritySnapshot {
    #[must_use]
    pub fn new(subscription_id: impl Into<String>, observed_at_ms: i64) -> Self {
        Self {
            schema_version: String::from(SUBSCRIPTION_SECURITY_SCHEMA_VERSION),
            subscription_id: subscription_id.into(),
            observed_at_ms,
            freshness_seconds: 0,
            max_freshness_seconds: DEFAULT_MAX_FRESHNESS_SECONDS,
            alert_cooldown_seconds: DEFAULT_ALERT_COOLDOWN_SECONDS,
            correlation_window_ms: DEFAULT_CORRELATION_WINDOW_MS,
            nodes: Vec::new(),
            edges: Vec::new(),
            activity_signals: Vec::new(),
            exemptions: Vec::new(),
            active_change_window: None,
            recent_alert_timestamps_ms: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttackPathSeverity {
    Critical,
    High,
    Medium,
    Low,
}

impl AttackPathSeverity {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Critical => "CRITICAL",
            Self::High => "HIGH",
            Self::Medium => "MEDIUM",
            Self::Low => "LOW",
        }
    }

    #[must_use]
    pub const fn base_penalty(self) -> u32 {
        match self {
            Self::Critical => 20,
            Self::High => 10,
            Self::Medium => 5,
            Self::Low => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackPathFinding {
    pub finding_id: String,
    pub signature_id: String,
    pub severity: AttackPathSeverity,
    /// Deterministic confidence in basis points (0..=10000).
    pub confidence_bps: u16,
    pub is_active_attack_chain: bool,
    pub is_canary_tripwire: bool,
    pub entry_node_id: String,
    pub target_crown_jewel_id: String,
    pub hop_node_ids: Vec<String>,
    pub hop_relations: Vec<SecurityRelation>,
    pub mitre_techniques: Vec<String>,
    pub blast_radius_score: u16,
    pub choke_point_node_id: String,
    pub recommended_action_type: String,
    pub requires_hil_approval: bool,
    pub autonomy_mode: String,
    pub summary_en: String,
    pub summary_ko: String,
    pub evidence_digest_fnv1a: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChokePointRecommendation {
    pub node_id: String,
    pub resource_name: String,
    pub resource_group: String,
    pub paths_severed: usize,
    pub critical_paths_severed: usize,
    pub recommended_action_type: String,
    pub rationale_en: String,
    pub rationale_ko: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityAlertNotification {
    pub alert_id: String,
    pub route_name: String,
    pub trust_tier: String,
    pub severity: AttackPathSeverity,
    pub dedup_key: String,
    pub suppressed_by_cooldown: bool,
    pub suppressed_by_exemption: bool,
    pub held_by_change_window: bool,
    pub should_deliver_now: bool,
    pub requires_hil_approval: bool,
    pub autonomy_mode: String,
    pub title_en: String,
    pub title_ko: String,
    pub body_en: String,
    pub body_ko: String,
    pub attack_path_ids: Vec<String>,
    pub top_choke_points: Vec<String>,
    pub proposed_action_types: Vec<String>,
    pub evidence_digest_fnv1a: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionDefenseAssessment {
    pub schema_version: String,
    pub subscription_id: String,
    pub observed_at_ms: i64,
    pub evaluated_resources: usize,
    pub evaluated_edges: usize,
    pub evaluated_signals: usize,
    pub attack_paths: Vec<AttackPathFinding>,
    pub choke_points: Vec<ChokePointRecommendation>,
    pub notifications: Vec<SecurityAlertNotification>,
    pub defense_score_100: u8,
    pub posture_grade: String,
    pub stale_evidence_abstained: bool,
    pub abstention_reason: Option<String>,
}
