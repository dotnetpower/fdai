//! SRP submodule `models_and_ledger` of `subscription_shield_gateway`.

#[allow(unused_imports)]
use super::*;


pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";
pub const MAX_SHIELD_BODY_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TRACKED_SUBSCRIPTIONS: usize = 256;
pub const MAX_DISPATCH_RECEIPTS: usize = 512;
pub const MAX_COOLDOWNS_PER_SUBSCRIPTION: usize = 1_024;
pub const MAX_BUNDLE_RESOURCES: usize = 2_000;
pub const MAX_EXEMPTIONS_PER_SUBSCRIPTION: usize = 256;
pub const MAX_CANDIDATE_RULES: usize = 256;
pub const MAX_PROBE_OUTCOMES_PER_SUBSCRIPTION: usize = 256;
pub const MAX_PROBE_DETAIL_BYTES: usize = 512;
pub const MAX_GUARD_KEY_BYTES: usize = 160;
pub const MAX_EXEMPTION_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;

pub(super) const EMBEDDED_ATTACK_PATH_CATALOG_JSON: &str =
    include_str!("../../../../config/subscription-security-attack-paths.json");
pub(super) const EMBEDDED_GOVERNANCE_SECURITY_RULES_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/rules.json");

#[derive(Clone, Debug)]
pub(super) struct EmbeddedSecurityRulePolicy {
    pub(super) rule_id: String,
    pub(super) signature_id: String,
    pub(super) locked_mandatory: bool,
    pub(super) exemption_allowed: bool,
}

pub(super) fn embedded_security_rule_policies() -> &'static [EmbeddedSecurityRulePolicy] {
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

pub(super) fn find_embedded_security_rule_policy(rule_or_sig: &str) -> Option<&'static EmbeddedSecurityRulePolicy> {
    let key = rule_or_sig.trim();
    if key.is_empty() {
        return None;
    }
    embedded_security_rule_policies().iter().find(|p| {
        p.rule_id.eq_ignore_ascii_case(key) || p.signature_id.eq_ignore_ascii_case(key)
    })
}

pub(super) fn is_safe_governance_token(raw: &str) -> bool {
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

/// Preserved observation context from the latest `predict` call so `verify-probes`
/// never erases `guard_states`, `telemetry_pairs`, or `observer_*` blindspot telemetry (`AZHC-RT-01`).
#[derive(Clone, Debug)]
pub(super) struct StoredHotCausalContext {
    pub(super) guard_states: BTreeMap<String, Option<bool>>,
    pub(super) telemetry_pairs: Vec<AzureSecurityCausalPairInput>,
    pub(super) observer_elapsed_seconds: f64,
    pub(super) observer_covered_seconds: f64,
    pub(super) observer_poll_interval_seconds: f64,
    pub(super) observer_has_error: bool,
    pub(super) observer_lineage_valid: bool,
    pub(super) historical_residuals: Vec<f64>,
}

pub(super) const MIN_LIVE_PROBE_COOLDOWN_MS: i64 = 30_000;

pub(super) struct ShieldLedger {
    pub(super) assessments: BTreeMap<String, SubscriptionDefenseAssessment>,
    pub(super) snapshots: BTreeMap<String, SubscriptionSecuritySnapshot>,
    pub(super) cooldowns: BTreeMap<String, BTreeMap<String, i64>>,
    pub(super) active_incident_states:
        BTreeMap<String, BTreeMap<String, fdai_contracts::subscription_security::ActiveIncidentAlertState>>,
    pub(super) rolling_provisioning:
        BTreeMap<String, VecDeque<super::invariant_alert_bridge::RollingProvisionEvent>>,
    pub(super) breakout_states:
        BTreeMap<String, super::agentic_breakout_ledger::AgenticBreakoutState>,
    pub(super) receipts: VecDeque<NotificationDispatchReceipt>,
    pub(super) exemptions: BTreeMap<String, Vec<SecurityExemption>>,
    pub(super) candidates: BTreeMap<String, GovernanceCandidateRecord>,
    pub(super) hot_causal_reports: BTreeMap<String, AzureResourceHotCausalReportContract>,
    pub(super) hot_causal_contexts: BTreeMap<String, StoredHotCausalContext>,
    pub(super) hot_probe_outcomes: BTreeMap<String, Vec<AzureReadOnlyProbeOutcomeContract>>,
    pub(super) hot_probe_last_run_ms: BTreeMap<String, i64>,
    pub(super) hot_calibration: HotDomainCalibrationState,
    pub(super) hot_negative_ledger: NegativeConformanceLedger,
    pub(super) next_hot_ticket_id: u64,
}

impl Default for ShieldLedger {
    fn default() -> Self {
        Self {
            assessments: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            cooldowns: BTreeMap::new(),
            active_incident_states: BTreeMap::new(),
            rolling_provisioning: BTreeMap::new(),
            breakout_states: BTreeMap::new(),
            receipts: VecDeque::new(),
            exemptions: BTreeMap::new(),
            candidates: BTreeMap::new(),
            hot_causal_reports: BTreeMap::new(),
            hot_causal_contexts: BTreeMap::new(),
            hot_probe_outcomes: BTreeMap::new(),
            hot_probe_last_run_ms: BTreeMap::new(),
            hot_calibration: HotDomainCalibrationState::new(AZURE_HOT_CAUSAL_DOMAIN_SLUG),
            hot_negative_ledger: NegativeConformanceLedger::default(),
            next_hot_ticket_id: 1,
        }
    }
}

impl ShieldLedger {
    /// Atomically reserves a disjoint block of HOT pre-registration ticket IDs before an async
    /// autonomous cycle so concurrent requests can never collide on `next_hot_ticket_id` (`AZHC-W2-01`).
    pub(super) fn reserve_hot_ticket_block(&mut self, count: u64) -> u64 {
        let start = self.next_hot_ticket_id.max(1);
        self.next_hot_ticket_id = start.saturating_add(count.max(1)).max(1);
        start
    }

    /// Monotonically merges an async worker's HOT calibration & negative-conformance delta back into
    /// the live ledger without clobbering concurrent cycles (`AZHC-W2-01`).
    pub(super) fn merge_hot_cycle_ledger_monotonic(
        &mut self,
        worker_cal: HotDomainCalibrationState,
        worker_neg: NegativeConformanceLedger,
        worker_next_tid: u64,
    ) {
        self.next_hot_ticket_id = self.next_hot_ticket_id.max(worker_next_tid).max(1);
        for tid in worker_cal.consumed_ticket_ids {
            if !self.hot_calibration.consumed_ticket_ids.contains(&tid) {
                if self.hot_calibration.consumed_ticket_ids.len() >= 128 {
                    let _ = self.hot_calibration.consumed_ticket_ids.pop_front();
                }
                self.hot_calibration.consumed_ticket_ids.push_back(tid);
            }
        }
        for ticket in worker_cal.inflight_tickets {
            if !self.hot_calibration.consumed_ticket_ids.contains(&ticket.ticket_id)
                && !self
                    .hot_calibration
                    .inflight_tickets
                    .iter()
                    .any(|t| t.ticket_id == ticket.ticket_id)
            {
                if self.hot_calibration.inflight_tickets.len() >= 16 {
                    let _ = self.hot_calibration.inflight_tickets.remove(0);
                }
                self.hot_calibration.inflight_tickets.push(ticket);
            }
        }
        self.hot_calibration.total_settlements = self
            .hot_calibration
            .total_settlements
            .max(worker_cal.total_settlements);
        self.hot_calibration.total_hot_vetoes = self
            .hot_calibration
            .total_hot_vetoes
            .max(worker_cal.total_hot_vetoes);
        if worker_cal.rolling_brier_ema.is_finite() {
            self.hot_calibration.rolling_brier_ema = worker_cal.rolling_brier_ema;
        }
        if worker_cal.last_calibration_drift.is_finite() {
            self.hot_calibration.last_calibration_drift = worker_cal.last_calibration_drift;
        }
        self.hot_negative_ledger.merge_monotonic(&worker_neg);
    }

    /// Persists a HOT × Causality report & optional snapshot under strict `MAX_TRACKED_SUBSCRIPTIONS`
    /// eviction across `hot_causal_reports`, `snapshots`, `hot_causal_contexts`, and `hot_probe_outcomes` (`AZHC-W2-02`).
    pub(super) fn persist_hot_cycle_report_bounded(
        &mut self,
        sub_id: &str,
        report: AzureResourceHotCausalReportContract,
        snapshot: Option<SubscriptionSecuritySnapshot>,
    ) {
        if self.hot_causal_reports.len() >= MAX_TRACKED_SUBSCRIPTIONS
            && !self.hot_causal_reports.contains_key(sub_id)
        {
            if let Some(oldest) = self.hot_causal_reports.keys().next().cloned() {
                self.hot_causal_reports.remove(&oldest);
                self.hot_causal_contexts.remove(&oldest);
                self.hot_probe_outcomes.remove(&oldest);
                self.hot_probe_last_run_ms.remove(&oldest);
            }
        }
        self.hot_causal_reports.insert(sub_id.to_string(), report);
        if let Some(snap) = snapshot {
            if self.snapshots.len() >= MAX_TRACKED_SUBSCRIPTIONS
                && !self.snapshots.contains_key(sub_id)
            {
                if let Some(oldest) = self.snapshots.keys().next().cloned() {
                    self.snapshots.remove(&oldest);
                }
            }
            self.snapshots.insert(sub_id.to_string(), snap);
        }
    }

    /// Enforces a minimum 30-second per-subscription cooldown before launching live ARM probes (`AZHC-W2-09`).
    pub(super) fn check_and_stamp_live_probe_cooldown(&mut self, sub_id: &str, now_ms: i64) -> bool {
        if let Some(&last_ms) = self.hot_probe_last_run_ms.get(sub_id) {
            if now_ms.saturating_sub(last_ms) < MIN_LIVE_PROBE_COOLDOWN_MS {
                return false;
            }
        }
        if self.hot_probe_last_run_ms.len() >= MAX_TRACKED_SUBSCRIPTIONS
            && !self.hot_probe_last_run_ms.contains_key(sub_id)
        {
            if let Some(oldest) = self.hot_probe_last_run_ms.keys().next().cloned() {
                self.hot_probe_last_run_ms.remove(&oldest);
            }
        }
        self.hot_probe_last_run_ms.insert(sub_id.to_string(), now_ms);
        true
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WireTelemetryPoint {
    pub valid_at_ms: i64,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WireMetricTimeSeries {
    pub concept: String,
    pub points: Vec<WireTelemetryPoint>,
}

impl WireMetricTimeSeries {
    pub(super) fn into_domain(self) -> MetricTimeSeries {
        MetricTimeSeries {
            concept: self.concept,
            points: self
                .points
                .into_iter()
                .take(512)
                .map(|p| TelemetryPoint {
                    valid_at_ms: p.valid_at_ms,
                    value: p.value,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WireCausalPairInput {
    pub cause_series: WireMetricTimeSeries,
    pub effect_series: WireMetricTimeSeries,
    #[serde(default)]
    pub confounders: Vec<WireMetricTimeSeries>,
    #[serde(default)]
    pub target_resource_id: Option<String>,
    #[serde(default = "default_skew_ms")]
    pub max_skew_ms: i64,
    #[serde(default = "default_max_lag")]
    pub max_lag: usize,
}

pub(super) const fn default_skew_ms() -> i64 {
    5_000
}

pub(super) const fn default_max_lag() -> usize {
    3
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AzureHotCausalPredictRequest {
    pub snapshot: SubscriptionSecuritySnapshot,
    #[serde(default)]
    pub guard_states: BTreeMap<String, Option<bool>>,
    #[serde(default)]
    pub telemetry_pairs: Vec<WireCausalPairInput>,
    #[serde(default)]
    pub probe_outcomes: Vec<AzureReadOnlyProbeOutcomeContract>,
    #[serde(default = "default_observer_window")]
    pub observer_elapsed_seconds: f64,
    #[serde(default = "default_observer_window")]
    pub observer_covered_seconds: f64,
    #[serde(default = "default_poll_interval")]
    pub observer_poll_interval_seconds: f64,
    #[serde(default)]
    pub observer_has_error: bool,
    #[serde(default = "default_true")]
    pub observer_lineage_valid: bool,
    #[serde(default)]
    pub historical_residuals: Vec<f64>,
    #[serde(default)]
    pub pre_register_ticket: bool,
}

pub(super) const fn default_observer_window() -> f64 {
    3600.0
}

pub(super) const fn default_poll_interval() -> f64 {
    60.0
}

pub(super) const fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AzureHotCausalVerifyProbesRequest {
    pub subscription_id: String,
    pub probe_outcomes: Vec<AzureReadOnlyProbeOutcomeContract>,
    #[serde(default)]
    pub pre_registered_ticket_id: Option<u64>,
    #[serde(default)]
    pub replay_true_positives: Option<usize>,
    #[serde(default)]
    pub replay_false_positives: Option<usize>,
    #[serde(default)]
    pub replay_total_benign: Option<usize>,
    #[serde(default)]
    pub episode_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AzureHotCausalSettleRequest {
    pub ticket_id: u64,
    pub subscription_id: String,
    pub pre_registered_conf: f64,
    pub before_risk: f64,
    pub after_risk: f64,
    pub external_probe_verified: bool,
    #[serde(default)]
    pub collateral_regression: bool,
    #[serde(default)]
    pub pattern_signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GovernanceExemptionSyncRequest {
    pub subscription_id: String,
    pub rule_id: Option<String>,
    pub exemption: SecurityExemption,
    #[serde(skip_deserializing)]
    pub now_ms: Option<i64>,
}

pub(super) fn is_valid_var_approval_id(raw: &str) -> bool {
    let s = raw.trim();
    is_safe_governance_token(s)
        && s.len() >= 6
        && s.len() <= 64
        && (s.starts_with("VAR-") || s.starts_with("APR-"))
}

pub(super) fn is_wildcard_target(raw: &str) -> bool {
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
    pub(super) ledger: Arc<RwLock<ShieldLedger>>,
    pub(super) operator_control_token: Arc<Option<String>>,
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

    pub(super) fn verify_operator_token(&self, headers: &HeaderMap) -> Result<(), (StatusCode, &'static str)> {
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

pub(super) fn is_valid_subscription_id(sub_id: &str) -> bool {
    !sub_id.is_empty()
        && sub_id.len() <= 128
        && !sub_id.contains("..")
        && sub_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub(super) fn json_no_store(status: StatusCode, body: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::X_FRAME_OPTIONS, "DENY"),
            (header::REFERRER_POLICY, "no-referrer"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; frame-ancestors 'none'",
            ),
        ],
        Json(body),
    )
        .into_response()
}

pub(super) fn classify_node_kind(resource_type: &str, name: &str) -> SecurityNodeKind {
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
    } else if rt.contains("compute/snapshots")
        || rt.contains("compute/images")
        || rt.contains("compute/galleries")
        || rt.contains("compute/restorepoint")
    {
        SecurityNodeKind::DiskSnapshot
    } else if rt.contains("compute/disks") {
        SecurityNodeKind::ManagedDisk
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

pub(super) fn prop_bool(props: &Value, pointer: &str) -> Option<bool> {
    props.pointer(pointer).and_then(Value::as_bool)
}

pub(super) fn prop_str<'a>(props: &'a Value, pointer: &str) -> Option<&'a str> {
    props.pointer(pointer).and_then(Value::as_str)
}

pub(super) fn prop_f64(props: &Value, pointer: &str) -> Option<f64> {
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
            SecurityNodeKind::ManagedDisk | SecurityNodeKind::DiskSnapshot => {
                node.is_crown_jewel = true;
                let net_policy = prop_str(&rec.properties, "/networkAccessPolicy").unwrap_or("");
                let pna = prop_str(&rec.properties, "/publicNetworkAccess").unwrap_or("");
                let auth_mode = prop_str(&rec.properties, "/dataAccessAuthMode").unwrap_or("");
                let disk_state = prop_str(&rec.properties, "/diskState").unwrap_or("");
                let enc_type = prop_str(&rec.properties, "/encryption/type").unwrap_or("");
                let gallery_sharing =
                    prop_str(&rec.properties, "/sharingProfile/permission").unwrap_or("");
                // Azure runtime defaults omitted `networkAccessPolicy` to `AllowAll` unless PNA is explicitly Disabled (`DS-RT-03`)
                let implicit_allow_all =
                    net_policy.is_empty() && !pna.eq_ignore_ascii_case("Disabled");
                let public_gallery = gallery_sharing.eq_ignore_ascii_case("Community")
                    || gallery_sharing.eq_ignore_ascii_case("Groups");
                let exposed_net = net_policy.eq_ignore_ascii_case("AllowAll")
                    || implicit_allow_all
                    || pna.eq_ignore_ascii_case("Enabled")
                    || public_gallery;
                node.public_network_access_enabled = exposed_net;
                node.is_internet_exposed = exposed_net;
                node.local_auth_enabled = !auth_mode.eq_ignore_ascii_case("AzureActiveDirectory");
                if !disk_state.is_empty() {
                    node.tags
                        .insert(String::from("disk_state"), disk_state.to_ascii_lowercase());
                }
                if enc_type.eq_ignore_ascii_case("EncryptionAtRestWithPlatformKey") {
                    node.tags
                        .insert(String::from("disk_encryption"), String::from("platform_key_only"));
                }
                let sub_low = bundle.subscription_id.trim().to_ascii_lowercase();
                if let Some(src_rid) = prop_str(&rec.properties, "/creationData/sourceResourceId") {
                    let rlow = src_rid.to_ascii_lowercase();
                    if let Some(rest) = rlow.split("/subscriptions/").nth(1) {
                        let src_sub = rest.split('/').next().unwrap_or("");
                        if !src_sub.is_empty() && src_sub != sub_low {
                            node.tags.insert(
                                String::from("cross_subscription_source"),
                                String::from("true"),
                            );
                        }
                    }
                }
                if exposed_net {
                    snap.edges.push(SecurityEdge {
                        from: String::from("external:internet"),
                        to: rec.id.clone(),
                        relation: SecurityRelation::ExposesToInternet,
                        detail: format!(
                            "Managed Disk/Snapshot networkAccessPolicy={net_policy}, publicNetworkAccess={pna}"
                        ),
                        port: Some(443),
                        privilege_level: String::from("disk-sas"),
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

pub(super) fn route_channels(route_name: &str) -> Vec<String> {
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

pub(super) fn evaluate_and_record(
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
        if let Some(prev_inc) = guard.active_incident_states.get(&snapshot.subscription_id) {
            for (k, st) in prev_inc {
                snapshot
                    .active_incident_states
                    .entry(k.clone())
                    .or_insert_with(|| st.clone());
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

    if let Ok(mut guard) = state.ledger.write() {
        let roll_q = guard
            .rolling_provisioning
            .entry(snapshot.subscription_id.clone())
            .or_default();
        snapshot.rolling_provisioning_velocity =
            super::invariant_alert_bridge::update_and_summarize_rolling_provisioning(
                roll_q,
                &snapshot,
            );
        let brk_st = guard
            .breakout_states
            .entry(snapshot.subscription_id.clone())
            .or_default();
        snapshot.breakout_horizon =
            super::agentic_breakout_ledger::update_and_summarize_breakout_horizon(
                brk_st,
                &snapshot,
            );
    }

    let mut assessment = evaluate_subscription_defense(&snapshot);
    let invariant_dsl = SecurityInvariantDsl::default();
    let invariant_records = evaluate_security_invariants(&invariant_dsl, &snapshot);
    let invariant_violations_count = invariant_records.iter().filter(|r| r.violated).count();
    let inv_alerts = super::invariant_alert_bridge::build_invariant_and_discovery_notifications(
        &snapshot,
        &invariant_records,
        &[],
        &[],
    );
    assessment.notifications.extend(inv_alerts);
    let prov_alerts =
        super::agentic_breakout_ledger::evaluate_snapshot_provenance_runtime_alerts(&snapshot);
    assessment.notifications.extend(prov_alerts);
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
                guard.active_incident_states.remove(&oldest_key);
                guard.rolling_provisioning.remove(&oldest_key);
                guard.breakout_states.remove(&oldest_key);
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
        let primary_actor = snapshot
            .activity_signals
            .iter()
            .max_by_key(|s| s.anomaly_score_x100)
            .map(|s| s.actor_id.as_str())
            .unwrap_or("");
        let inc_map = guard
            .active_incident_states
            .entry(snapshot.subscription_id.clone())
            .or_default();
        super::invariant_alert_bridge::record_active_incident_states(
            inc_map,
            &assessment.notifications,
            snapshot.observed_at_ms,
            primary_actor,
            MAX_COOLDOWNS_PER_SUBSCRIPTION,
        );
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

pub(super) async fn handle_catalog(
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

pub(super) async fn handle_evaluate(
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

pub(super) async fn handle_project_azure(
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

pub(super) async fn handle_get_assessment(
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

pub(super) async fn handle_summary(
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

pub(super) async fn handle_collect_live(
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
            let resp = match evaluate_and_record(&state, snap.clone(), None) {
                Ok(r) => r,
                Err(msg) => {
                    return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
                }
            };
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            let (mut cal, mut neg, mut next_tid, live_probes_allowed) = match state.ledger.write() {
                Ok(mut g) => {
                    let allowed = g.check_and_stamp_live_probe_cooldown(&subscription_id, now_ms);
                    let start_tid = g.reserve_hot_ticket_block(4);
                    (
                        g.hot_calibration.clone(),
                        g.hot_negative_ledger.clone(),
                        start_tid,
                        allowed,
                    )
                }
                Err(_) => {
                    return json_no_store(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": "shield ledger lock poisoned" }),
                    );
                }
            };
            let cycle_req =
                crate::azure_hot_causal_agent_orchestrator::AutonomousHotCausalCycleRequest {
                    snapshot: snap,
                    guard_states: BTreeMap::new(),
                    telemetry_pairs: Vec::new(),
                    seed_probe_outcomes: Vec::new(),
                    observer_elapsed_seconds: 3600.0,
                    observer_covered_seconds: 3600.0,
                    observer_poll_interval_seconds: 60.0,
                    observer_has_error: false,
                    observer_lineage_valid: true,
                    historical_residuals: Vec::new(),
                    execute_live_probes: live_probes_allowed,
                    arm_base_override: None,
                    allow_loopback_arm: false,
                    operator_base_url: std::env::var("FDAI_OPERATOR_URL").ok(),
                    operator_sync_token: state.operator_control_token.as_ref().clone(),
                    replay_backtest: None,
                };
            let cycle = crate::azure_hot_causal_agent_orchestrator::run_autonomous_hot_causal_protection_cycle(
                cycle_req,
                &mut cal,
                &mut neg,
                &mut next_tid,
            )
            .await;
            if !cycle.invariants_hold() {
                return json_no_store(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "autonomous_cycle_constitutional_invariant_violation" }),
                );
            }
            if let Ok(mut guard) = state.ledger.write() {
                guard.merge_hot_cycle_ledger_monotonic(cal, neg, next_tid);
                guard.persist_hot_cycle_report_bounded(
                    &subscription_id,
                    cycle.final_report.clone(),
                    None,
                );
                if let Some(ref cand) = cycle.synthesized_candidate {
                    if guard.candidates.len() < MAX_CANDIDATE_RULES
                        || guard.candidates.contains_key(&cand.candidate_id)
                    {
                        guard
                            .candidates
                            .insert(cand.candidate_id.clone(), cand.clone());
                    }
                }
            }
            json_no_store(
                StatusCode::OK,
                json!({
                    "shield": resp,
                    "hot_causal_cycle": cycle
                }),
            )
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

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct AutonomousCycleHttpRequest {
    pub snapshot: SubscriptionSecuritySnapshot,
    #[serde(default)]
    pub guard_states: BTreeMap<String, Option<bool>>,
    #[serde(default)]
    pub telemetry_pairs: Vec<WireCausalPairInput>,
    #[serde(default)]
    pub seed_probe_outcomes: Vec<AzureReadOnlyProbeOutcomeContract>,
    #[serde(default)]
    pub execute_live_probes: bool,
    #[serde(default)]
    pub replay_backtest:
        Option<crate::azure_hot_causal_agent_orchestrator::AutonomousReplayBacktestInput>,
}

/// Fail-closed input validator for `/hot-causal/autonomous-cycle` (`AZHC-W2-08`).
pub(super) fn validate_autonomous_cycle_request(
    req: &AutonomousCycleHttpRequest,
) -> Result<(), (StatusCode, &'static str)> {
    if !is_valid_subscription_id(&req.snapshot.subscription_id) {
        return Err((StatusCode::BAD_REQUEST, "invalid subscription_id"));
    }
    if req.snapshot.nodes.len() > MAX_BUNDLE_RESOURCES
        || req.guard_states.len() > 1_024
        || req.telemetry_pairs.len() > 24
        || req.seed_probe_outcomes.len() > MAX_PROBE_OUTCOMES_PER_SUBSCRIPTION
    {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "autonomous cycle payload exceeds bounded limits",
        ));
    }
    for key in req.guard_states.keys() {
        if key.trim().is_empty() || key.len() > 160 {
            return Err((StatusCode::BAD_REQUEST, "invalid guard_states key"));
        }
    }
    for pair in &req.telemetry_pairs {
        if pair.max_skew_ms <= 0
            || pair.cause_series.points.len() > 512
            || pair.effect_series.points.len() > 512
            || pair.confounders.len() > 8
        {
            return Err((
                StatusCode::BAD_REQUEST,
                "invalid telemetry_pairs bounds or max_skew_ms",
            ));
        }
        let all_finite = pair
            .cause_series
            .points
            .iter()
            .chain(pair.effect_series.points.iter())
            .chain(pair.confounders.iter().flat_map(|c| c.points.iter()))
            .all(|p| p.value.is_finite());
        if !all_finite {
            return Err((
                StatusCode::BAD_REQUEST,
                "non-finite telemetry value rejected",
            ));
        }
    }
    for probe in &req.seed_probe_outcomes {
        if probe.detail.len() > 512 || probe.target_resource_id.len() > 512 {
            return Err((StatusCode::BAD_REQUEST, "seed_probe_outcomes field too long"));
        }
    }
    if let Some(ref bt) = req.replay_backtest {
        let ep = bt.episode_id.trim();
        if ep.is_empty()
            || ep.len() > 128
            || ep.contains("..")
            || !ep
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err((StatusCode::BAD_REQUEST, "invalid replay_backtest episode_id"));
        }
    }
    Ok(())
}

pub(super) async fn handle_hot_causal_autonomous_cycle(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<AutonomousCycleHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if let Err((status, msg)) = validate_autonomous_cycle_request(&req) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let pairs: Vec<AzureSecurityCausalPairInput> = req
        .telemetry_pairs
        .into_iter()
        .take(24)
        .map(|p| AzureSecurityCausalPairInput {
            cause_series: p.cause_series.into_domain(),
            effect_series: p.effect_series.into_domain(),
            confounders: p
                .confounders
                .into_iter()
                .take(8)
                .map(WireMetricTimeSeries::into_domain)
                .collect(),
            target_resource_id: p.target_resource_id,
            max_skew_ms: p.max_skew_ms.max(1_000),
            max_lag: p.max_lag.clamp(1, 6),
        })
        .collect();
    let sub_id = req.snapshot.subscription_id.clone();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let (mut cal, mut neg, mut next_tid) = match state.ledger.write() {
        Ok(mut g) => {
            if req.execute_live_probes && !g.check_and_stamp_live_probe_cooldown(&sub_id, now_ms) {
                return json_no_store(
                    StatusCode::TOO_MANY_REQUESTS,
                    json!({
                        "error": "live_probe_cooldown_active",
                        "min_cooldown_ms": MIN_LIVE_PROBE_COOLDOWN_MS
                    }),
                );
            }
            let start_tid = g.reserve_hot_ticket_block(4);
            (
                g.hot_calibration.clone(),
                g.hot_negative_ledger.clone(),
                start_tid,
            )
        }
        Err(_) => {
            return json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "shield ledger lock poisoned" }),
            );
        }
    };
    let cycle_req = crate::azure_hot_causal_agent_orchestrator::AutonomousHotCausalCycleRequest {
        snapshot: req.snapshot.clone(),
        guard_states: req.guard_states,
        telemetry_pairs: pairs,
        seed_probe_outcomes: req.seed_probe_outcomes,
        observer_elapsed_seconds: 3600.0,
        observer_covered_seconds: 3600.0,
        observer_poll_interval_seconds: 60.0,
        observer_has_error: false,
        observer_lineage_valid: true,
        historical_residuals: Vec::new(),
        execute_live_probes: req.execute_live_probes,
        arm_base_override: None,
        allow_loopback_arm: false,
        operator_base_url: std::env::var("FDAI_OPERATOR_URL").ok(),
        operator_sync_token: state.operator_control_token.as_ref().clone(),
        replay_backtest: req.replay_backtest,
    };
    let cycle = crate::azure_hot_causal_agent_orchestrator::run_autonomous_hot_causal_protection_cycle(
        cycle_req,
        &mut cal,
        &mut neg,
        &mut next_tid,
    )
    .await;
    if !cycle.invariants_hold() {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "autonomous_cycle_constitutional_invariant_violation" }),
        );
    }
    if let Ok(mut guard) = state.ledger.write() {
        guard.merge_hot_cycle_ledger_monotonic(cal, neg, next_tid);
        guard.persist_hot_cycle_report_bounded(
            &sub_id,
            cycle.final_report.clone(),
            Some(req.snapshot),
        );
        if let Some(ref cand) = cycle.synthesized_candidate {
            if guard.candidates.len() < MAX_CANDIDATE_RULES
                || guard.candidates.contains_key(&cand.candidate_id)
            {
                guard
                    .candidates
                    .insert(cand.candidate_id.clone(), cand.clone());
            }
        }
    }
    json_no_store(StatusCode::OK, json!(cycle))
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct AdversarialEvalHttpRequest {
    pub subscription_id: String,
    #[serde(default)]
    pub external_findings:
        Vec<fdai_contracts::azure_resource_hot_causal::ExternalAdversarialFindingInput>,
}

/// Closed-Loop Purple Team evaluation endpoint (`ADV-EVAL-10`):
/// executes the Pure-Rust 6-tool-family adversarial & chaos suite (Garak, PyRIT, evil-mcp,
/// DeepTeam Compliance, Stratus Azure Cloud, Chaos Mesh/Azure Chaos) and ingests external
/// CI/CD findings (Promptfoo/PyRIT/Garak/Stratus/PentestGPT) to feed bypassed patterns into
/// Shadow `Norns -> Mimir -> Var` candidate synthesis (`execution_authority = false`).
pub(super) async fn handle_hot_causal_adversarial_eval(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<AdversarialEvalHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&req.subscription_id) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id" }),
        );
    }
    if req.external_findings.len() > 128 {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "external_findings exceeds 128 bound" }),
        );
    }
    if req.external_findings.iter().any(|f| {
        f.case_id.len() > 128 || f.target_resource_id.len() > 512 || f.detail.len() > 1024
    }) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "external_finding_field_too_long" }),
        );
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let (report, research_proof_suite) =
        fdai_domain_core::azure_resource_hot_causal_shield::run_adversarial_tool_suite_matrix_with_research_proofs(
            &req.subscription_id,
            now_ms,
            &req.external_findings,
        );
    if !report.invariants_hold() || !research_proof_suite.all_invariants_hold {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "adversarial_eval_constitutional_invariant_violation" }),
        );
    }
    let mut synthesized_ids: Vec<String> = Vec::new();
    if let Ok(mut guard) = state.ledger.write() {
        for f in req.external_findings.iter().filter(|x| x.bypassed_defense).take(4) {
            let safe_ep: String = f
                .case_id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .take(64)
                .collect();
            if safe_ep.is_empty() {
                continue;
            }
            let cand = crate::ai_mcp_and_rule_evolution::synthesize_unknown_vuln_rule_candidate(
                &safe_ep,
                &["adversarial_eval", "purple_team_feedback"],
                &req.subscription_id,
                12,
                0,
                200,
            );
            if let Ok(rec) = crate::ai_mcp_and_rule_evolution::register_candidate_for_governance_workbench(
                &cand,
                &safe_ep,
                &req.subscription_id,
                now_ms.max(1),
            ) {
                if guard.candidates.len() < MAX_CANDIDATE_RULES
                    || guard.candidates.contains_key(&rec.candidate_id)
                {
                    synthesized_ids.push(rec.candidate_id.clone());
                    guard.candidates.insert(rec.candidate_id.clone(), rec);
                }
            }
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "evaluation": report,
            "research_proof_suite": {
                "total_checks": research_proof_suite.total_checks,
                "passed_checks": research_proof_suite.passed_checks,
                "fail_closed_verified": research_proof_suite.fail_closed_verified,
                "all_invariants_hold": research_proof_suite.all_invariants_hold,
                "passed_all": research_proof_suite.passed_all(),
            },
            "candidates_synthesized": synthesized_ids,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true
        }),
    )
}

#[derive(serde::Deserialize)]
pub(super) struct McpAuditRequest {
    pub(super) tool_name: String,
    pub(super) description: String,
    pub(super) json_schema: String,
    pub(super) previous_approved_sha256: Option<String>,
    pub(super) oauth_auth_url: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct TaintTurnInput {
    #[serde(default)]
    pub(super) untrusted_external: bool,
    pub(super) text: String,
}

#[derive(serde::Deserialize)]
pub(super) struct TaintCheckRequest {
    #[serde(default)]
    pub(super) untrusted_external: bool,
    #[serde(default)]
    pub(super) input_text: String,
    #[serde(default)]
    pub(super) candidate_output: String,
    #[serde(default)]
    pub(super) turns: Vec<TaintTurnInput>,
    #[serde(default)]
    pub(super) subscription_id: Option<String>,
    #[serde(default)]
    pub(super) actor_id: Option<String>,
    #[serde(default)]
    pub(super) accessed_sensitive_resource: Option<String>,
}

pub(super) async fn handle_eventgrid_delta(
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

pub(super) const MAX_TAINT_TEXT_BYTES: usize = 65_536;
pub(super) const MAX_TAINT_TURNS: usize = 32;

pub(super) async fn handle_mcp_audit(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<McpAuditRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if req.tool_name.len() > 512
        || req.description.len() > MAX_TAINT_TEXT_BYTES
        || req.json_schema.len() > MAX_TAINT_TEXT_BYTES
    {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "mcp_audit_payload_too_large" }),
        );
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
