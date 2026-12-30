// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Typed contracts for FDAI Subscription-Wide Security Attack-Path Reasoning and Alerting.
//!
//! Covers ontology graph snapshots of every Azure resource in a subscription,
//! deterministic multi-hop attack-path findings, choke-point recommendations,
//! and shadow-mode HIL-gated security alert notifications.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
    EntraApplication,
    ServicePrincipal,
    EphemeralCredential,
    OAuthConsentGrant,
    ConditionalAccessPolicy,
    ManagementGroup,
    PolicyAssignment,
    AiModelDeployment,
    SessionFingerprint,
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
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub sku_tier: String,
    #[serde(default)]
    pub estimated_hourly_cost_cents: u64,
    #[serde(default)]
    pub tenant_id: String,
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
            location: String::new(),
            sku_tier: String::new(),
            estimated_hourly_cost_cents: 0,
            tenant_id: String::new(),
            tags: BTreeMap::new(),
        }
    }

    /// Fail-safe default for live discovered Azure resources before posture attributes are
    /// positively verified from telemetry. Never assumes purge protection, CanNotDelete locks,
    /// WORM immutability, Trusted Launch, Defender, or Azure Policy are enabled without evidence.
    #[must_use]
    pub fn unassessed_default(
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
            purge_protection_enabled: false,
            resource_lock_can_not_delete: false,
            worm_locked: false,
            trusted_launch_enabled: false,
            defender_enabled: false,
            azure_policy_guardrail_enabled: false,
            daily_log_quota_capped: false,
            location: String::new(),
            sku_tier: String::new(),
            estimated_hourly_cost_cents: 0,
            tenant_id: String::new(),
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
    AuthenticatesViaLegacyRopc,
    MintsEphemeralCredential,
    UsesSurvivingTokenAfterRevoke,
    ProvisionsAiResource,
    ExtractsAiApiKey,
    GrantsOAuthConsent,
    BypassesPolicyViaMgRbac,
    LacksDataplaneDiagnosticSink,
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
    UnapprovedAiResourceCreated,
    UnauthorizedModelDeploymentBurst,
    AiEndpointUsageSpike,
    HighCostResourceProvisioned,
    DataPlaneConsumptionSurge,
    RareRegionDeployment,
    StealthPersistenceMutated,
    PolicyExemptionOrBypassRegistered,
    QuotaIncreaseRequested,
    GuardrailOrResourceDeleted,
    AutonomousAgentRecursionBurst,
    OffHoursMassProvisioningBurst,
    DeniedProbeAttempt,
    BackupOrRecoveryNeutralized,
    CloudCmkOrCryptoTampered,
    MassDataWriteOrEncryptBurst,
    PolymorphicExecutionDrift,
    AgenticPiiHarvestCadence,
    TaintedIndirectExfilAttempt,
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

pub const DEFAULT_HOURLY_COST_VELOCITY_LIMIT_CENTS: u64 = 50_000;
pub const DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS: u64 = 180;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveIncidentAlertState {
    pub last_emitted_at_ms: i64,
    pub last_severity: AttackPathSeverity,
    pub last_blast_radius: u16,
    #[serde(default)]
    pub known_actors: Vec<String>,
    #[serde(default)]
    pub coalesced_count: u32,
}

/// Optional local off-hours profile (e.g. local 00:00..06:00) used to tighten provisioning
/// velocity bounds during unattended overnight hours without hardcoding any tenant timezone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffHoursWindowPolicy {
    #[serde(default)]
    pub enabled: bool,
    /// Offset from UTC in minutes (e.g., `+540` for UTC+9, `-300` for UTC-5).
    #[serde(default)]
    pub utc_offset_minutes: i16,
    /// Inclusive local start hour (`0..=23`, default `0`).
    #[serde(default)]
    pub start_hour: u8,
    /// Exclusive local end hour (`0..=23`, default `6`).
    #[serde(default = "default_off_hours_end_hour")]
    pub end_hour: u8,
}

const fn default_off_hours_end_hour() -> u8 {
    6
}

impl Default for OffHoursWindowPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            utc_offset_minutes: 0,
            start_hour: 0,
            end_hour: default_off_hours_end_hour(),
        }
    }
}

/// Subscription-wide 1-hour rolling provisioning velocity summary populated by the gateway ledger
/// to catch multi-wave, slow-drip, and multi-actor account-sprawl / quota-splitting bursts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollingProvisioningVelocity {
    #[serde(default)]
    pub ai_account_creates_1h: usize,
    #[serde(default)]
    pub ai_deployment_creates_1h: usize,
    #[serde(default)]
    pub distinct_ai_accounts_1h: usize,
    #[serde(default)]
    pub aggregate_ai_capacity_1h: u64,
    #[serde(default)]
    pub off_hours_creates_1h: usize,
}

/// Long-horizon (24h) breakout, 5-stage Agentic ransomware kill-chain, polymorphic hash-churn,
/// and 2-hop indirect prompt injection summary populated deterministically by the gateway ledger.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakoutHorizonSummary {
    #[serde(default)]
    pub denied_probes_24h: usize,
    #[serde(default)]
    pub max_actor_denied_probes_24h: usize,
    #[serde(default)]
    pub denied_burst_10m: usize,
    #[serde(default)]
    pub post_denial_breakout_succeeded: bool,
    #[serde(default)]
    pub breakout_elapsed_ms: i64,
    #[serde(default)]
    pub hot_cve_window_active: bool,
    #[serde(default)]
    pub distinct_killchain_stages_30m: usize,
    #[serde(default)]
    pub polymorphic_hash_churn_count: usize,
    #[serde(default)]
    pub tainted_two_hop_exfil_detected: bool,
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
    #[serde(default)]
    pub allowed_regions: Vec<String>,
    #[serde(default)]
    pub hourly_cost_velocity_limit_cents: u64,
    #[serde(default)]
    pub active_incident_coalesce_seconds: u64,
    #[serde(default)]
    pub active_incident_states: BTreeMap<String, ActiveIncidentAlertState>,
    #[serde(default)]
    pub off_hours_policy: OffHoursWindowPolicy,
    #[serde(default)]
    pub rolling_provisioning_velocity: RollingProvisioningVelocity,
    #[serde(default)]
    pub breakout_horizon: BreakoutHorizonSummary,
    /// Signatures of the rules that people turned off. They find nothing.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub switched_off_signatures: BTreeSet<String>,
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
            allowed_regions: Vec::new(),
            hourly_cost_velocity_limit_cents: DEFAULT_HOURLY_COST_VELOCITY_LIMIT_CENTS,
            active_incident_coalesce_seconds: 0,
            active_incident_states: BTreeMap::new(),
            off_hours_policy: OffHoursWindowPolicy::default(),
            rolling_provisioning_velocity: RollingProvisioningVelocity::default(),
            breakout_horizon: BreakoutHorizonSummary::default(),
            switched_off_signatures: BTreeSet::new(),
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

/// Hard ceiling for Hub-subscription UAMI pool sharding Azure Resource Graph (ARG) queries.
/// Azure ARG enforces 15 requests / 5 seconds per identity (3 req/s); 20 UAMIs yield up to
/// ~56..60 req/s (<66 req/s safe tenant envelope) at 1,000 resources/req (~50k changes in 5s..60s).
pub const MAX_ARG_UAMI_POOL_SIZE: usize = 20;
pub const SAFE_ARG_REQUESTS_PER_5S_PER_UAMI: u32 = 14;
pub const MAX_ARG_RESOURCES_PER_REQUEST: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArgUamiIdentitySpec {
    pub name: String,
    pub client_id: String,
    pub hub_subscription_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArgUamiPoolConfig {
    pub hub_subscription_id: String,
    pub identities: Vec<ArgUamiIdentitySpec>,
    pub target_subscriptions: Vec<String>,
    pub delta_poll_interval_secs: u64,
    pub max_requests_per_5s_per_uami: u32,
}

impl ArgUamiPoolConfig {
    /// Fail-closed validation enforcing `1..=20` Hub UAMIs, unique client IDs, non-empty targets,
    /// and safe per-identity quota pacing (`<= 14 req / 5s`).
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.hub_subscription_id.trim().is_empty() {
            return Err("hub_subscription_id must not be empty");
        }
        if self.identities.is_empty() || self.identities.len() > MAX_ARG_UAMI_POOL_SIZE {
            return Err("arg uami pool size must be within 1..=20");
        }
        if self.target_subscriptions.is_empty() {
            return Err("target_subscriptions must not be empty");
        }
        if self.delta_poll_interval_secs == 0 || self.delta_poll_interval_secs > 300 {
            return Err("delta_poll_interval_secs must be within 1..=300");
        }
        if self.max_requests_per_5s_per_uami == 0
            || self.max_requests_per_5s_per_uami > SAFE_ARG_REQUESTS_PER_5S_PER_UAMI
        {
            return Err("max_requests_per_5s_per_uami must be within 1..=14");
        }
        let mut seen = std::collections::BTreeSet::new();
        for id in &self.identities {
            if id.client_id.trim().is_empty() || id.name.trim().is_empty() {
                return Err("uami name and client_id must not be empty");
            }
            if !seen.insert(id.client_id.trim().to_ascii_lowercase()) {
                return Err("duplicate uami client_id rejected");
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn estimated_max_resources_per_5s(&self) -> usize {
        self.identities
            .len()
            .saturating_mul(self.max_requests_per_5s_per_uami as usize)
            .saturating_mul(MAX_ARG_RESOURCES_PER_REQUEST)
    }
}


