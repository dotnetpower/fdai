//! SRP submodule `models_and_ledger` of `subscription_shield_gateway`.

#[allow(unused_imports)]
use super::*;
use crate::azure_inventory_observer::{
    observer_window, AzureInventoryObserverState, InventoryObserverSnapshot, ObserverWindow,
};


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
    #[serde(default)]
    pub ontology_causal_hot: Option<super::ontology_causal_hot_bridge::SubscriptionOntologyCausalHotSummary>,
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
pub(super) use super::shield_http_handlers::{MAX_TAINT_TEXT_BYTES, MAX_TAINT_TURNS};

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
    pub(super) novelty_states:
        BTreeMap<String, super::shield_persistence_and_discovery::SubscriptionNoveltyState>,
    pub(super) sensor_heartbeats: BTreeMap<
        String,
        BTreeMap<String, super::shield_persistence_and_discovery::TrackedSensorHeartbeat>,
    >,
    pub(super) dynamic_rules: super::dynamic_rules_runtime::DynamicThreatRuleRegistry,
    pub(super) multi_surface_coverages:
        BTreeMap<String, crate::subscription_shield_collector::MultiSurfaceCollectReceipt>,
    pub(super) receipts: VecDeque<NotificationDispatchReceipt>,
    pub(super) exemptions: BTreeMap<String, Vec<SecurityExemption>>,
    pub(super) candidates: BTreeMap<String, GovernanceCandidateRecord>,
    pub(super) hot_causal_reports: BTreeMap<String, AzureResourceHotCausalReportContract>,
    pub(super) ontology_causal_hot_summaries:
        BTreeMap<String, super::ontology_causal_hot_bridge::SubscriptionOntologyCausalHotSummary>,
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
            novelty_states: BTreeMap::new(),
            sensor_heartbeats: BTreeMap::new(),
            dynamic_rules: super::dynamic_rules_runtime::DynamicThreatRuleRegistry::default(),
            multi_surface_coverages: BTreeMap::new(),
            receipts: VecDeque::new(),
            exemptions: BTreeMap::new(),
            candidates: BTreeMap::new(),
            hot_causal_reports: BTreeMap::new(),
            ontology_causal_hot_summaries: BTreeMap::new(),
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

/// The signed-in person who sends this is the approver, so the request cannot name one.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateRulePromoteRequest {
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
    pub(super) checkpoint_path: Arc<Option<std::path::PathBuf>>,
    pub(super) operator_sync_base_url: Arc<Option<String>>,
    /// The inventory observer whose measured coverage qualifies a prediction.
    pub(super) observer: Option<Arc<tokio::sync::RwLock<InventoryObserverSnapshot>>>,
}

impl SubscriptionShieldGatewayState {
    #[must_use]
    pub fn watching(mut self, observer: &AzureInventoryObserverState) -> Self {
        self.observer = Some(Arc::clone(&observer.snapshot));
        self
    }

    /// What the observer covered. Without an observer nothing was watched.
    pub(super) async fn observer_window(&self) -> ObserverWindow {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        match &self.observer {
            Some(observer) => observer_window(&*observer.read().await, now_ms),
            None => ObserverWindow {
                elapsed_secs: 0.0,
                covered_secs: 0.0,
                poll_secs: 60.0,
                has_error: false,
                lineage_valid: true,
            },
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        let token = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty());
        let cp_path = std::env::var("FDAI_SHIELD_CHECKPOINT_PATH")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from);
        let op_url = std::env::var("FDAI_OPERATOR_PROJECTION_BASE_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_owned())
            .filter(|v| v.starts_with("http://") || v.starts_with("https://"));
        let mut state = match cp_path {
            Some(path) => Self::new_with_checkpoint_path(token, path),
            None => Self::new(token),
        };
        if let Some(url) = op_url {
            state = state.with_operator_sync_base_url(url);
        }
        state
    }

    #[must_use]
    pub fn new(operator_control_token: Option<String>) -> Self {
        Self {
            ledger: Arc::new(RwLock::new(ShieldLedger::default())),
            operator_control_token: Arc::new(operator_control_token),
            checkpoint_path: Arc::new(None),
            operator_sync_base_url: Arc::new(None),
            observer: None,
        }
    }

    /// Creates gateway state bound to a durable atomic checkpoint path and fail-safely loads
    /// any previously persisted checkpoint on startup.
    #[must_use]
    pub fn new_with_checkpoint_path(
        operator_control_token: Option<String>,
        path: std::path::PathBuf,
    ) -> Self {
        let state = Self {
            ledger: Arc::new(RwLock::new(ShieldLedger::default())),
            operator_control_token: Arc::new(operator_control_token),
            checkpoint_path: Arc::new(Some(path.clone())),
            operator_sync_base_url: Arc::new(None),
            observer: None,
        };
        let _ = state.load_ledger_checkpoint_fail_safe(&path);
        state
    }

    /// Configures the Operator Projection base URL for automatic Core -> Operator threat-intel sync.
    #[must_use]
    pub fn with_operator_sync_base_url(mut self, base_url: String) -> Self {
        let trimmed = base_url.trim().trim_end_matches('/').to_owned();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            self.operator_sync_base_url = Arc::new(Some(trimmed));
        }
        self
    }

    /// Bridges raw Azure Event Grid push payloads from `/api/v1/ingress/azure-eventgrid`
    /// directly into the Subscription Shield & Invariant evaluation pipeline (`execution_authority = false`).
    pub fn evaluate_eventgrid_webhook_payload(&self, body: &Value) -> usize {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let items: Vec<Value> = match body {
            Value::Array(arr) => arr.clone(),
            Value::Object(_) => vec![body.clone()],
            _ => return 0,
        };
        let mut by_sub: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for ev in items {
            let subj = ev.get("subject").and_then(Value::as_str).unwrap_or("");
            let sub = fdai_domain_core::subscription_security_shield::extract_subscription_from_arm_id(subj);
            if is_valid_subscription_id(&sub) {
                by_sub.entry(sub).or_default().push(ev);
            }
        }
        let mut evaluated_count = 0_usize;
        for (sub_id, sub_events) in by_sub {
            let sigs = crate::subscription_shield_collector::parse_eventgrid_delta(
                &Value::Array(sub_events),
                now_ms,
            );
            if sigs.is_empty() {
                continue;
            }
            let bounded: Vec<SecurityActivitySignal> =
                sigs.into_iter().take(MAX_BUNDLE_RESOURCES).collect();
            let (snap, _) = hydrate_delta_snapshot_from_ledger(self, &sub_id, now_ms, bounded);
            if evaluate_and_record(self, snap, None).is_ok() {
                evaluated_count += 1;
            }
        }
        if evaluated_count > 0 {
            self.persist_checkpoint_if_configured();
        }
        evaluated_count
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
    fdai_http_runtime::json_no_store(status, body)
}

pub(super) fn classify_node_kind(resource_type: &str, name: &str) -> SecurityNodeKind {
    let rt = resource_type.to_ascii_lowercase();
    let nl = name.to_ascii_lowercase();
    if rt.contains("keyvault/vaults")
        || rt.contains("codesigning/codesigningaccounts")
        || rt.contains("purview/accounts")
    {
        SecurityNodeKind::KeyVault
    } else if rt.contains("dbforpostgresql")
        || rt.contains("dbformysql")
        || rt.contains("sql/servers")
        || rt.contains("sql/managedinstances")
        || rt.contains("azurearcdata/sqlserverinstances")
        || rt.contains("documentdb")
        || rt.contains("kusto/clusters")
        || rt.contains("cache/redis")
    {
        SecurityNodeKind::Database
    } else if rt.contains("storage/storageaccounts")
        || rt.contains("awsconnector/s3buckets")
        || rt.contains("awsconnector/s3bucketpolicies")
        || rt.contains("recoveryservices/vaults")
        || rt.contains("dataprotection/backupvaults")
    {
        SecurityNodeKind::StorageAccount
    } else if rt.contains("containerservice/managedclusters") {
        SecurityNodeKind::ContainerCluster
    } else if rt.contains("containerregistry/registries") {
        SecurityNodeKind::ContainerRegistry
    } else if rt.contains("cognitiveservices/accounts")
        || rt.contains("machinelearningservices")
        || rt.contains("search/searchservices")
        || rt.contains("fabric/capacities")
    {
        SecurityNodeKind::AiEndpoint
    } else if rt.contains("managedidentity/userassignedidentities") {
        SecurityNodeKind::ManagedIdentity
    } else if rt.contains("networksecuritygroups")
        || rt.contains("applicationsecuritygroups")
        || rt.contains("azurefirewalls")
        || rt.contains("firewallpolicies")
        || rt.contains("webapplicationfirewallpolicies")
    {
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
    } else if rt.contains("virtualmachines")
        || rt.contains("containerapps")
        || rt.contains("managedenvironments")
        || rt.contains("web/sites")
        || rt.contains("logic/workflows")
        || rt.contains("automation/automationaccounts")
        || rt.contains("datafactory/factories")
    {
        SecurityNodeKind::ComputeWorkload
    } else if rt.contains("publicipaddresses")
        || rt.contains("apimanagement")
        || rt.contains("frontdoor")
        || rt.contains("applicationgateways")
        || rt.contains("loadbalancers")
        || rt.contains("cdn/profiles")
        || rt.contains("eventgrid/")
        || rt.contains("servicebus/")
        || rt.contains("eventhub/")
    {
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
        let mut node = SecurityNode::unassessed_default(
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
                    || rt_low.contains("recoveryservices/vaults")
                    || rt_low.contains("dataprotection/backupvaults")
                    || rec
                        .tags
                        .get("fdai:data-class")
                        .is_some_and(|v| v.eq_ignore_ascii_case("evidence"));
                node.is_crown_jewel = node.is_evidence_store
                    || name_low.contains("state")
                    || name_low.contains("prod");
                if rt_low.contains("awsconnector/s3") {
                    let block_public = prop_bool(&rec.properties, "/publicAccessBlockConfiguration/blockPublicAcls")
                        .unwrap_or(false);
                    let props_str = rec.properties.to_string();
                    let wildcard_principal = props_str.contains("\"Principal\":\"*\"")
                        || props_str.contains("\"Principal\": \"*\"");
                    node.public_network_access_enabled = !block_public || wildcard_principal;
                    node.is_internet_exposed = node.public_network_access_enabled;
                } else {
                    node.local_auth_enabled =
                        prop_bool(&rec.properties, "/allowSharedKeyAccess").unwrap_or(false);
                    node.worm_locked =
                        prop_bool(&rec.properties, "/immutableStorageWithVersioning/locked")
                            .or_else(|| {
                                prop_str(&rec.properties, "/securitySettings/immutabilitySettings/state")
                                    .map(|s| s.eq_ignore_ascii_case("Locked"))
                            })
                            .unwrap_or(!node.is_evidence_store);
                }
            }
            SecurityNodeKind::NetworkSecurityGroup => {
                if rt_low.contains("webapplicationfirewallpolicies") {
                    let mode = prop_str(&rec.properties, "/policySettings/mode").unwrap_or("");
                    let state = prop_str(&rec.properties, "/policySettings/enabledState").unwrap_or("Enabled");
                    if mode.eq_ignore_ascii_case("Detection") || state.eq_ignore_ascii_case("Disabled") {
                        node.public_network_access_enabled = true;
                        node.tags.insert(String::from("waf_mode"), mode.to_ascii_lowercase());
                    }
                }
            }
            SecurityNodeKind::ContainerRegistry => {
                node.local_auth_enabled =
                    prop_bool(&rec.properties, "/adminUserEnabled").unwrap_or(false);
            }
            SecurityNodeKind::AiEndpoint => {
                // Azure Cognitive Services / AOAI defaults: omitted `disableLocalAuth` means
                // API-key local auth is ENABLED, and omitted `publicNetworkAccess` means Enabled.
                node.local_auth_enabled =
                    !prop_bool(&rec.properties, "/disableLocalAuth").unwrap_or(false);
                let pna_raw = prop_str(&rec.properties, "/publicNetworkAccess");
                let net_default_allow = prop_str(&rec.properties, "/networkAcls/defaultAction")
                    .is_some_and(|s| s.eq_ignore_ascii_case("Allow"));
                if pna_raw.is_none() || net_default_allow {
                    node.public_network_access_enabled = true;
                }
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

/// Records which channels `config/notifications-matrix.yaml` names for each due alert. Nothing is sent
/// here, so without a channel report (`available_channels`) no channel counts as delivered.
/// If a report says that every configured channel is unavailable, `hil_escalated` is set.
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
            None => Vec::new(),
        };
        let hil_escalated = available_channels.is_some() && delivered.is_empty();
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

    let switched_off = crate::rule_switches::switched_off();
    snapshot.switched_off_signatures.extend(switched_off.iter().cloned());

    // Findings about accounts have alerts of their own; the general rules see them only when the same
    // account also acted outside the directory.
    let judged_in_general = beyond_accounts(&snapshot.activity_signals);
    let all_signals = std::mem::replace(&mut snapshot.activity_signals, judged_in_general);

    let mut novelty_obs = Vec::new();
    let mut sensor_hbs = Vec::new();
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
        let nov_st = guard
            .novelty_states
            .entry(snapshot.subscription_id.clone())
            .or_default();
        novelty_obs = super::shield_persistence_and_discovery::evaluate_and_learn_novelty_observations(
            nov_st,
            &snapshot,
        );
        let hb_map = guard
            .sensor_heartbeats
            .entry(snapshot.subscription_id.clone())
            .or_default();
        sensor_hbs = super::shield_persistence_and_discovery::update_and_collect_sensor_heartbeats(
            hb_map,
            &snapshot,
        );
        if guard.dynamic_rules.has_active_hot_cve(snapshot.observed_at_ms) {
            snapshot.breakout_horizon.hot_cve_window_active = true;
        }
    }

    let judged_in_general = std::mem::replace(&mut snapshot.activity_signals, all_signals);
    let mut assessment = evaluate_subscription_defense(&snapshot);
    let all_signals = std::mem::replace(&mut snapshot.activity_signals, judged_in_general);
    let invariant_dsl = SecurityInvariantDsl::default();
    let mut invariant_records = evaluate_security_invariants(&invariant_dsl, &snapshot);
    invariant_records.retain(|record| !switched_off.contains(&record.invariant_id));
    let invariant_violations_count = invariant_records.iter().filter(|r| r.violated).count();
    let inv_alerts = super::invariant_alert_bridge::build_invariant_and_discovery_notifications(
        &snapshot,
        &invariant_records,
        &novelty_obs,
        &sensor_hbs,
    );
    assessment.notifications.extend(inv_alerts);
    let prov_alerts =
        super::agentic_breakout_ledger::evaluate_snapshot_provenance_runtime_alerts(&snapshot);
    assessment.notifications.extend(prov_alerts);
    let cadence_alerts =
        super::agentic_breakout_ledger::evaluate_snapshot_auto_cadence_alerts(&snapshot);
    assessment.notifications.extend(cadence_alerts);
    if let Ok(mut guard) = state.ledger.write() {
        let dyn_alerts = guard.dynamic_rules.evaluate_against_snapshot(&snapshot);
        assessment.notifications.extend(dyn_alerts);
    }
    snapshot.activity_signals = all_signals;
    assessment.notifications.retain(|alert| {
        !crate::rule_switches::raised_by_switched_off_rule(&alert.title_en, &switched_off)
    });
    let counterfactual_blast_nodes =
        simulate_counterfactual_compromise(&snapshot, &BTreeMap::new()).len();
    let receipts = dispatch_security_notifications(
        &snapshot.subscription_id,
        snapshot.observed_at_ms,
        &assessment.notifications,
        available_channels,
    );
    let hil_escalated_count = receipts.iter().filter(|r| r.hil_escalated).count();
    let delivered_count = receipts.iter().filter(|r| !r.delivered_channels.is_empty()).count();

    let mut resolved_signals = Vec::new();
    if let Ok(mut guard) = state.ledger.write() {
        if guard.assessments.len() >= MAX_TRACKED_SUBSCRIPTIONS
            && !guard.assessments.contains_key(&snapshot.subscription_id)
        {
            if let Some(oldest_key) = guard.assessments.keys().next().cloned() {
                guard.assessments.remove(&oldest_key);
                guard.snapshots.remove(&oldest_key);
                guard.multi_surface_coverages.remove(&oldest_key);
                guard.cooldowns.remove(&oldest_key);
                guard.active_incident_states.remove(&oldest_key);
                guard.rolling_provisioning.remove(&oldest_key);
                guard.breakout_states.remove(&oldest_key);
                guard.novelty_states.remove(&oldest_key);
                guard.sensor_heartbeats.remove(&oldest_key);
                guard.ontology_causal_hot_summaries.remove(&oldest_key);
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
        if !snapshot.nodes.is_empty()
            || !snapshot.edges.is_empty()
            || !snapshot.activity_signals.is_empty()
        {
            resolved_signals = super::invariant_alert_bridge::reconcile_resolved_incidents(
                inc_map,
                &assessment.notifications,
                &snapshot.subscription_id,
            );
        }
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
        if !snapshot.nodes.is_empty() || !snapshot.edges.is_empty() {
            if guard.snapshots.len() >= MAX_TRACKED_SUBSCRIPTIONS
                && !guard.snapshots.contains_key(&snapshot.subscription_id)
            {
                if let Some(oldest_snap) = guard.snapshots.keys().next().cloned() {
                    guard.snapshots.remove(&oldest_snap);
                }
            }
            guard
                .snapshots
                .insert(snapshot.subscription_id.clone(), snapshot.clone());
        }
        guard
            .assessments
            .insert(snapshot.subscription_id.clone(), assessment.clone());
    }

    let ontology_causal_hot = if let Ok(mut guard) = state.ledger.write() {
        let h2_seq = guard.reserve_hot_ticket_block(1);
        let ShieldLedger {
            ref mut hot_calibration,
            ref hot_negative_ledger,
            ref mut hot_causal_reports,
            ref mut ontology_causal_hot_summaries,
            ..
        } = *guard;
        let (summary, maybe_hot_report) =
            super::ontology_causal_hot_bridge::evaluate_snapshot_ontology_causal_and_hot(
                &snapshot,
                &invariant_records,
                hot_calibration,
                hot_negative_ledger,
                h2_seq,
            );
        if let Some(hot_rep) = maybe_hot_report {
            if hot_causal_reports.len() >= MAX_TRACKED_SUBSCRIPTIONS
                && !hot_causal_reports.contains_key(&snapshot.subscription_id)
            {
                if let Some(oldest) = hot_causal_reports.keys().next().cloned() {
                    hot_causal_reports.remove(&oldest);
                }
            }
            hot_causal_reports.insert(snapshot.subscription_id.clone(), hot_rep);
        }
        ontology_causal_hot_summaries.insert(snapshot.subscription_id.clone(), summary.clone());
        Some(summary)
    } else {
        None
    };

    let realtime_signals: Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> = assessment
        .notifications
        .iter()
        .filter(|n| n.should_deliver_now)
        .map(|n| {
            let sev = match n.severity {
                AttackPathSeverity::Critical => "critical",
                AttackPathSeverity::High => "high",
                AttackPathSeverity::Medium => "medium",
                AttackPathSeverity::Low => "low",
            };
            crate::realtime_admin_alert_bridge::AdminAlertSignal {
                // Every subscription reports the same tenant; its account alerts share one key.
                dedup_key: if n.dedup_key.starts_with(ACCOUNT_ALERT_KEY_PREFIX) {
                    n.dedup_key.clone()
                } else {
                    format!("{}:{}", snapshot.subscription_id, n.dedup_key)
                },
                source: String::from("subscription_shield"),
                severity: String::from(sev),
                scope: snapshot.subscription_id.clone(),
                title: n.title_en.clone(),
                body: n.body_en.clone(),
                recommended_action: if n.proposed_action_types.is_empty() {
                    String::from("inspect_and_contain")
                } else {
                    n.proposed_action_types.join(", ")
                },
                requires_hil_approval: n.requires_hil_approval,
            }
        })
        .collect();
    if !resolved_signals.is_empty() {
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&resolved_signals);
    }
    super::decoy_alerts::raise(&snapshot.subscription_id, &snapshot.activity_signals);
    if !realtime_signals.is_empty() {
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&realtime_signals);
    }

    Ok(ShieldEvaluationResponse {
        assessment,
        dispatch_receipts: receipts,
        hil_escalated_count,
        delivered_count,
        invariant_violations_count,
        counterfactual_blast_nodes,
        ontology_causal_hot,
    })
}

/// Hydrates a delta or multi-surface ingestion snapshot with the subscription's last known
/// inventory topology (`nodes`, `edges`, region/off-hours/change-window policies) so real-time
/// signal bursts fuse with existing attack-path graphs instead of overwriting them.
pub(super) fn hydrate_delta_snapshot_from_ledger(
    state: &SubscriptionShieldGatewayState,
    subscription_id: &str,
    observed_at_ms: i64,
    activity_signals: Vec<SecurityActivitySignal>,
) -> (SubscriptionSecuritySnapshot, bool) {
    let mut snap = SubscriptionSecuritySnapshot::new(subscription_id, observed_at_ms);
    let mut hydrated = false;
    if let Ok(guard) = state.ledger.read() {
        if let Some(prev) = guard.snapshots.get(subscription_id) {
            snap.nodes = prev.nodes.clone();
            snap.edges = prev.edges.clone();
            snap.allowed_regions = prev.allowed_regions.clone();
            snap.hourly_cost_velocity_limit_cents = prev.hourly_cost_velocity_limit_cents;
            snap.off_hours_policy = prev.off_hours_policy.clone();
            snap.active_change_window = prev.active_change_window.clone();
            hydrated = !snap.nodes.is_empty() || !snap.edges.is_empty();
        }
    }
    snap.activity_signals = activity_signals;
    (snap, hydrated)
}

/// Records the latest per-subscription epistemic multi-surface coverage receipt into `ShieldLedger`
/// with strict `MAX_TRACKED_SUBSCRIPTIONS` bounding so `GET /summary` and `GET /assessments/{id}`
/// always expose real-time blind spots across restarts.
pub(super) fn record_multi_surface_coverage(
    state: &SubscriptionShieldGatewayState,
    subscription_id: &str,
    receipt: crate::subscription_shield_collector::MultiSurfaceCollectReceipt,
) {
    if !is_valid_subscription_id(subscription_id) {
        return;
    }
    if let Ok(mut guard) = state.ledger.write() {
        if guard.multi_surface_coverages.len() >= MAX_TRACKED_SUBSCRIPTIONS
            && !guard.multi_surface_coverages.contains_key(subscription_id)
        {
            if let Some(oldest) = guard.multi_surface_coverages.keys().next().cloned() {
                guard.multi_surface_coverages.remove(&oldest);
            }
        }
        guard
            .multi_surface_coverages
            .insert(subscription_id.to_string(), receipt);
    }
}

#[cfg(test)]
mod ledger_hydration_and_eviction_tests {
    use super::*;

    #[test]
    fn hydrate_delta_snapshot_preserves_inventory_and_policies_and_handles_unknown_sub_safely() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-ledger")));
        let sub_id = "00000000-0000-0000-0000-000000000404";
        let now = 1_760_000_000_000_i64;

        let (empty_snap, was_hydrated) =
            hydrate_delta_snapshot_from_ledger(&state, sub_id, now, Vec::new());
        assert!(!was_hydrated);
        assert!(empty_snap.nodes.is_empty());

        let mut seed = SubscriptionSecuritySnapshot::new(sub_id, now);
        seed.allowed_regions = vec![String::from("eastus"), String::from("koreacentral")];
        seed.off_hours_policy.enabled = true;
        seed.nodes.push(SecurityNode::hardened_default(
            "kv-ledger-01",
            SecurityNodeKind::KeyVault,
            "microsoft.keyvault/vaults",
            "rg-prod",
            "kv-ledger-01",
        ));
        evaluate_and_record(&state, seed, None).expect("seed evaluate");

        let (hydrated, ok) =
            hydrate_delta_snapshot_from_ledger(&state, sub_id, now + 5_000, Vec::new());
        assert!(ok);
        assert_eq!(hydrated.nodes.len(), 1);
        assert_eq!(hydrated.allowed_regions, vec!["eastus", "koreacentral"]);
        assert!(hydrated.off_hours_policy.enabled);
    }

    #[test]
    fn ledger_eviction_keeps_assessments_and_snapshots_strictly_bounded() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-evict")));
        let now = 1_760_000_000_000_i64;
        for i in 0..=(MAX_TRACKED_SUBSCRIPTIONS + 2) {
            let sub = format!("sub-evict-{i:04}");
            let mut snap = SubscriptionSecuritySnapshot::new(&sub, now + i as i64);
            snap.nodes.push(SecurityNode::hardened_default(
                format!("kv-{i}"),
                SecurityNodeKind::KeyVault,
                "microsoft.keyvault/vaults",
                "rg-evict",
                format!("kv-{i}"),
            ));
            evaluate_and_record(&state, snap, None).expect("eval");
        }
        let guard = state.ledger.read().expect("ledger read");
        assert!(guard.assessments.len() <= MAX_TRACKED_SUBSCRIPTIONS);
        assert!(guard.snapshots.len() <= MAX_TRACKED_SUBSCRIPTIONS);
    }
}

