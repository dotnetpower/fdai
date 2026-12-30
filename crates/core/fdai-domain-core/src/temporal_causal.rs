// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-I/O Temporal-Ontology Causal Inference, Azure Change Risk Prediction,
//! Two-Layer Root Cause Analysis, and Horizontal Preventive Gap Abduction Kernel.
//!
//! Enforces strict `as_of` evidence cutoffs (no future-sample leakage), a regular time grid,
//! differencing of drifting series, lagged Granger tests with a corrected p-value in both
//! directions, control of the confounders that the graph names, Pearl d-separation role
//! classification, hierarchical `is_a` x 3-valued `unless` change-risk prediction, and honest
//! abstention when evidence is insufficient.

use crate::causal_ontology::{CausalGraph, UnlessVerdict};
use crate::granger::{active_values, difference, lagged_effect, normal_scores, wanders, LaggedEffect, Series};
use std::collections::{BTreeMap, BTreeSet};

/// Highest chance of a result without any relation, over all tests of one evaluation.
const MAX_FALSE_POSITIVE: f64 = 0.01;
/// Least share of the unexplained variance that counts as an effect.
const MIN_GAIN: f64 = 0.05;
/// Difference between the directions that is needed to tell cause from effect.
const MIN_DIRECTION_LEAD: f64 = 0.05;
/// Values that differ from the usual one. Fewer cannot tell an effect from a coincidence.
const MIN_ACTIVE_VALUES: usize = 15;
const MAX_GRID_STEPS: i64 = 2_016;
const DAY_MS: f64 = 86_400_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CausalEvidenceGrade {
    #[default]
    InsufficientEvidence,
    AssociationOnly,
    Confounded,
    TemporalGrangerSupported,
    QuasiExperimental,
    InterventionalVerified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThirdVariableRole {
    Confounder,
    Mediator,
    Collider,
    Neutral,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum AzureFailureClass {
    #[default]
    ComputeLivenessFailure,
    CapacityExhaustionFailure,
    CredentialOrCertExpiryFailure,
    ObservabilityBlindspot,
    ControlPlaneDriftFailure,
}

impl AzureFailureClass {
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ComputeLivenessFailure => "compute_liveness_failure",
            Self::CapacityExhaustionFailure => "capacity_exhaustion_failure",
            Self::CredentialOrCertExpiryFailure => "credential_or_cert_expiry_failure",
            Self::ObservabilityBlindspot => "observability_blindspot",
            Self::ControlPlaneDriftFailure => "control_plane_drift_failure",
        }
    }

    #[must_use]
    pub const fn required_preventive_guard(self) -> &'static str {
        match self {
            Self::ComputeLivenessFailure => "azure_health_probe_and_availability_alert",
            Self::CapacityExhaustionFailure => "azure_capacity_watermark_and_autoscale_guard",
            Self::CredentialOrCertExpiryFailure => "azure_keyvault_expiry_countdown_alert",
            Self::ObservabilityBlindspot => "azure_diagnostic_settings_and_telemetry_watchdog",
            Self::ControlPlaneDriftFailure => "azure_policy_change_gate_and_drift_alert",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TelemetryPoint {
    pub valid_at_ms: i64,
    pub value: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetricTimeSeries {
    pub concept: String,
    pub points: Vec<TelemetryPoint>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemporalCausalVerdict {
    pub cause_concept: String,
    pub effect_concept: String,
    pub evidence_cutoff_ms: i64,
    pub aligned_samples: usize,
    /// Length of one lag step.
    pub step_ms: i64,
    pub optimal_lag_steps: usize,
    /// Chance of the observed lead without any relation, corrected for the tested lags.
    pub p_value: f64,
    pub forward_granger_r2_gain: f64,
    pub reverse_granger_r2_gain: f64,
    pub partial_corr_controlled: f64,
    pub differencing_applied: bool,
    pub confounder_blocked: bool,
    pub unmeasured_confounders: Vec<String>,
    pub grade: CausalEvidenceGrade,
    pub reason_code: String,
}

impl TemporalCausalVerdict {
    /// Seconds between the cause and the effect.
    #[must_use]
    pub fn lag_seconds(&self) -> i64 {
        i64::try_from(self.optimal_lag_steps).unwrap_or(0).saturating_mul(self.step_ms) / 1_000
    }

    /// Whether the confounders that the graph names were measured and did not explain the lead.
    #[must_use]
    pub fn confounders_controlled(&self) -> bool {
        self.grade == CausalEvidenceGrade::TemporalGrangerSupported
    }

    /// Keeps a finding only when it is still unlikely among `tests` tested pairs. With enough pairs,
    /// one of them always seems related.
    pub fn hold_among(&mut self, tests: usize) {
        let held = self.grade != CausalEvidenceGrade::InsufficientEvidence;
        if held && self.p_value * tests.max(1) as f64 > MAX_FALSE_POSITIVE {
            self.grade = CausalEvidenceGrade::InsufficientEvidence;
            self.confounder_blocked = false;
            self.reason_code = String::from("not_significant_among_all_tested_pairs");
        }
    }

    /// Keeps a cause only when the effect rises with it. Both series must measure stress, so a
    /// mechanism cannot make the effect fall.
    pub fn require_same_direction(&mut self) {
        if self.grade == CausalEvidenceGrade::TemporalGrangerSupported && self.partial_corr_controlled < 0.0 {
            self.grade = CausalEvidenceGrade::AssociationOnly;
            self.reason_code = String::from("effect_falls_when_cause_rises");
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AzureChangeRiskPrediction {
    pub resource_id: String,
    pub change_concept: String,
    pub failure_class: AzureFailureClass,
    pub expected_downstream_impact: BTreeMap<String, f64>,
    pub peak_risk_score: f64,
    pub inhibited_edges: usize,
    pub uncertain_edges: usize,
    pub missing_recommended_guard: Option<String>,
    pub requires_review: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TwoLayerIncidentRca {
    pub resource_id: String,
    pub symptom_concept: String,
    pub physical_root_cause: String,
    pub failure_class: AzureFailureClass,
    pub granger_r2_gain: f64,
    pub do_impact_score: f64,
    pub mttd_ms: u64,
    pub mttd_budget_ms: u64,
    pub blindspot_detected: bool,
    pub why_missed_code: String,
    pub recommended_guard: String,
    pub abstained: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AzureResourceInventoryItem {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub failure_class: AzureFailureClass,
    pub active_guards: Vec<String>,
    /// Guards whose setting was read and is off. A guard in neither list is unknown.
    pub missing_guards: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreventiveGuardGap {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub failure_class: AzureFailureClass,
    pub missing_guard: String,
    pub reason: String,
}

/// Reject log lines, URLs, file paths, control characters, and overly long strings from
/// entering canonical causal ontology concept identifiers.
#[must_use]
pub fn is_polluted_causal_identifier(label: &str) -> bool {
    let tr = label.trim();
    if tr.is_empty() || tr.len() > 128 {
        return true;
    }
    let low = tr.to_ascii_lowercase();
    low.contains("http://")
        || low.contains("https://")
        || low.contains("://")
        || low.contains("/tmp/")
        || low.contains("/var/")
        || low.contains("/home/")
        || low.contains("mb)")
        || low.contains("mib")
        || tr.chars().any(|c| c.is_control() || matches!(c, ';' | '\'' | '"' | '\\' | ' '))
}

/// Classify an Azure change or failure concept into its upper `AzureFailureClass`.
#[must_use]
pub fn classify_azure_failure_class(concept: &str) -> AzureFailureClass {
    let low = concept.trim().to_ascii_lowercase();
    if low.contains("disk")
        || low.contains("oom")
        || low.contains("mem")
        || low.contains("cpu")
        || low.contains("quota")
        || low.contains("sku")
        || low.contains("pool")
        || low.contains("capacity")
    {
        AzureFailureClass::CapacityExhaustionFailure
    } else if low.contains("tls")
        || low.contains("cert")
        || low.contains("keyvault")
        || low.contains("secret")
        || low.contains("token")
        || low.contains("expir")
    {
        AzureFailureClass::CredentialOrCertExpiryFailure
    } else if low.contains("diagnostic")
        || low.contains("alert")
        || low.contains("probe")
        || low.contains("telemetry")
        || low.contains("blindspot")
        || low.contains("watchdog")
    {
        AzureFailureClass::ObservabilityBlindspot
    } else if low.contains("nsg")
        || low.contains("rbac")
        || low.contains("firewall")
        || low.contains("policy")
        || low.contains("drift")
        || low.contains("rollout")
        || low.contains("route")
    {
        AzureFailureClass::ControlPlaneDriftFailure
    } else {
        AzureFailureClass::ComputeLivenessFailure
    }
}

/// Build the baseline Azure upper failure & change-impact causal ontology graph.
#[must_use]
pub fn build_azure_failure_ontology_graph() -> CausalGraph {
    let mut g = CausalGraph::default();
    let probe_guard = AzureFailureClass::ComputeLivenessFailure.required_preventive_guard();
    let cap_guard = AzureFailureClass::CapacityExhaustionFailure.required_preventive_guard();
    let exp_guard = AzureFailureClass::CredentialOrCertExpiryFailure.required_preventive_guard();
    let obs_guard = AzureFailureClass::ObservabilityBlindspot.required_preventive_guard();
    let drift_guard = AzureFailureClass::ControlPlaneDriftFailure.required_preventive_guard();

    // Concrete Azure changes & faults -> upper failure classes & downstream service impact
    g.add_edge("vm_power_off", "compute_liveness_failure", 0.95, &[]);
    g.add_edge("aks_node_not_ready", "compute_liveness_failure", 0.90, &[]);
    g.add_edge("compute_liveness_failure", "http_5xx_or_zero", 0.92, &[probe_guard]);
    g.add_edge("http_5xx_or_zero", "service_outage", 0.95, &[probe_guard]);

    g.add_edge("sku_downscale", "capacity_exhaustion_failure", 0.85, &[cap_guard]);
    g.add_edge("disk_full", "capacity_exhaustion_failure", 0.90, &[cap_guard]);
    g.add_edge("oom_memory_pressure", "capacity_exhaustion_failure", 0.88, &[cap_guard]);
    g.add_edge("capacity_exhaustion_failure", "p99_latency_ms", 0.85, &[cap_guard]);
    g.add_edge("capacity_exhaustion_failure", "service_outage", 0.80, &[cap_guard]);

    g.add_edge("keyvault_secret_expiry", "credential_or_cert_expiry_failure", 0.92, &[exp_guard]);
    g.add_edge("tls_cert_expiring", "credential_or_cert_expiry_failure", 0.90, &[exp_guard]);
    g.add_edge("credential_or_cert_expiry_failure", "auth_failure_rate", 0.90, &[exp_guard]);
    g.add_edge("auth_failure_rate", "service_outage", 0.85, &[exp_guard]);

    g.add_edge("nsg_rule_change", "control_plane_drift_failure", 0.88, &[drift_guard]);
    g.add_edge("rbac_assignment_change", "control_plane_drift_failure", 0.85, &[drift_guard]);
    g.add_edge("firewall_rule_change", "control_plane_drift_failure", 0.88, &[drift_guard]);
    g.add_edge("control_plane_drift_failure", "connection_failures", 0.85, &[drift_guard]);
    g.add_edge("connection_failures", "service_outage", 0.82, &[drift_guard]);

    // Names of the concepts that telemetry is mapped to.
    g.add_edge("traffic_load_surge", "cpu_saturation", 0.80, &[cap_guard]);
    g.add_edge("traffic_load_surge", "memory_pressure", 0.70, &[cap_guard]);
    g.add_edge("traffic_load_surge", "cost_anomaly_spike", 0.60, &[]);
    g.add_edge("cpu_saturation", "capacity_exhaustion_failure", 0.85, &[cap_guard]);
    g.add_edge("memory_pressure", "capacity_exhaustion_failure", 0.85, &[cap_guard]);
    g.add_edge("capacity_exhaustion_failure", "latency_degradation", 0.85, &[cap_guard]);
    g.add_edge("capacity_exhaustion_failure", "error_rate_spike", 0.75, &[cap_guard]);
    g.add_edge("config_change_event", "control_plane_drift_failure", 0.80, &[drift_guard]);
    g.add_edge("config_change_event", "availability_drop", 0.60, &[drift_guard]);
    g.add_edge("control_plane_drift_failure", "error_rate_spike", 0.80, &[drift_guard]);
    g.add_edge("control_plane_drift_failure", "latency_degradation", 0.60, &[drift_guard]);
    g.add_edge("compute_liveness_failure", "availability_drop", 0.90, &[probe_guard]);
    g.add_edge("availability_drop", "error_rate_spike", 0.80, &[probe_guard]);

    g.add_edge("diagnostic_settings_disabled", "observability_blindspot", 0.95, &[obs_guard]);
    g.add_edge("alert_rule_disabled", "observability_blindspot", 0.90, &[obs_guard]);
    g.add_edge("observability_blindspot", "unattended_outage_duration", 0.95, &[obs_guard]);
    g.add_edge("service_outage", "unattended_outage_duration", 0.85, &[probe_guard]);
    g
}

/// Classify a third variable's Pearl d-separation role for `(cause, effect)` in `graph`.
#[must_use]
pub fn classify_third_variable_role(
    graph: &CausalGraph,
    cause: &str,
    effect: &str,
    candidate: &str,
) -> ThirdVariableRole {
    if candidate == cause || candidate == effect {
        return ThirdVariableRole::Neutral;
    }
    let backdoor = graph.find_backdoor_adjustment_set(cause, effect);
    if backdoor.iter().any(|b| b == candidate) {
        return ThirdVariableRole::Confounder;
    }
    let desc_cause = graph.descendants(cause);
    let anc_effect = graph.ancestors(effect);
    if desc_cause.contains(candidate) && anc_effect.contains(candidate) {
        return ThirdVariableRole::Mediator;
    }
    let desc_effect = graph.descendants(effect);
    if desc_cause.contains(candidate) && desc_effect.contains(candidate) {
        return ThirdVariableRole::Collider;
    }
    ThirdVariableRole::Neutral
}

/// Usual distance between two neighboring points.
fn cadence_ms(points: &[TelemetryPoint]) -> i64 {
    let mut times: Vec<i64> = points.iter().map(|p| p.valid_at_ms).collect();
    times.sort_unstable();
    times.dedup();
    let mut gaps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_unstable();
    gaps.get(gaps.len() / 2).copied().unwrap_or(0)
}

/// Mean value of each time step. `None` marks a step without a value.
fn on_grid(points: &[TelemetryPoint], first_step: i64, steps: usize, step_ms: i64) -> Series {
    let mut sums = vec![(0.0_f64, 0_u32); steps];
    for point in points {
        let index = usize::try_from(point.valid_at_ms.div_euclid(step_ms) - first_step).ok();
        if let Some(sum) = index.and_then(|index| sums.get_mut(index)) {
            *sum = (sum.0 + point.value, sum.1 + 1);
        }
    }
    sums.into_iter().map(|(sum, count)| (count > 0).then(|| sum / f64::from(count))).collect()
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// Tests whether `cause_series` leads `effect_series`, using only values up to `evidence_cutoff_ms`.
///
/// `min_step_ms` is the shortest time step to compare. Series that are measured less often use their
/// own cadence. A `TemporalGrangerSupported` verdict needs a significant lead in this direction, a
/// path from cause to effect in `graph`, and control of every confounder that `graph` names. It is
/// evidence of precedence, not proof of a cause: a common cause that the graph does not know, such as
/// a schedule that both follow, stays possible.
#[must_use]
pub fn infer_temporal_causal_verdict(
    cause_series: &MetricTimeSeries,
    effect_series: &MetricTimeSeries,
    observed_confounders: &[MetricTimeSeries],
    graph: &CausalGraph,
    evidence_cutoff_ms: i64,
    min_step_ms: i64,
    max_lag: usize,
) -> TemporalCausalVerdict {
    let (cause, effect) = (&cause_series.concept, &effect_series.concept);
    let mut verdict = TemporalCausalVerdict {
        cause_concept: cause.clone(),
        effect_concept: effect.clone(),
        evidence_cutoff_ms,
        p_value: 1.0,
        ..Default::default()
    };
    if is_polluted_causal_identifier(cause) || is_polluted_causal_identifier(effect) {
        verdict.reason_code = String::from("polluted_concept_identifier_rejected");
        return verdict;
    }

    let known = |series: &MetricTimeSeries| -> Vec<TelemetryPoint> {
        let usable = |p: &&TelemetryPoint| p.valid_at_ms <= evidence_cutoff_ms && p.value.is_finite();
        series.points.iter().filter(usable).copied().collect()
    };
    let (cause_points, effect_points) = (known(cause_series), known(effect_series));
    let step_ms = min_step_ms.max(1_000).max(cadence_ms(&cause_points)).max(cadence_ms(&effect_points));
    verdict.step_ms = step_ms;
    let steps_of = |points: &[TelemetryPoint]| {
        let steps = || points.iter().map(|p| p.valid_at_ms.div_euclid(step_ms));
        Some((steps().min()?, steps().max()?))
    };
    let (Some((cause_first, cause_last)), Some((effect_first, effect_last))) =
        (steps_of(&cause_points), steps_of(&effect_points))
    else {
        verdict.reason_code = String::from("insufficient_as_of_samples");
        return verdict;
    };
    let last = cause_last.min(effect_last);
    let first = cause_first.max(effect_first).max(last - MAX_GRID_STEPS + 1);
    let steps = usize::try_from(last - first + 1).unwrap_or(0);
    let grid = |points: &[TelemetryPoint]| on_grid(points, first, steps, step_ms);
    let (mut xs, mut ys) = (grid(&cause_points), grid(&effect_points));
    let both = |other: &Series| ys.iter().zip(other).filter(|(y, o)| y.is_some() && o.is_some()).count();
    verdict.aligned_samples = both(&xs);

    let mut controls: Vec<Series> = Vec::new();
    for name in graph.find_backdoor_adjustment_set(cause, effect) {
        let measured = observed_confounders
            .iter()
            .filter(|series| series.concept == name)
            .map(|series| grid(&known(series)))
            // A control with gaps would leave too few moments to compare.
            .find(|control| both(control) * 10 >= verdict.aligned_samples * 9);
        match measured {
            Some(control) => controls.push(control),
            None => verdict.unmeasured_confounders.push(name),
        }
    }

    if active_values(&xs) == 0 || active_values(&ys) == 0 {
        verdict.reason_code = String::from("zero_variance_constant_signal");
        return verdict;
    }
    if active_values(&xs).min(active_values(&ys)) < MIN_ACTIVE_VALUES {
        verdict.reason_code = String::from("insufficient_as_of_samples");
        return verdict;
    }
    if wanders(&xs) || wanders(&ys) {
        xs = difference(&xs);
        ys = difference(&ys);
        controls = controls.iter().map(|control| difference(control)).collect();
        verdict.differencing_applied = true;
    }
    let (Some(xs), Some(ys)) = (normal_scores(&xs), normal_scores(&ys)) else {
        verdict.reason_code = String::from("zero_variance_after_differencing");
        return verdict;
    };
    // A constant control explains nothing.
    let controls: Vec<Series> = controls.iter().filter_map(|control| normal_scores(control)).collect();

    let day = DAY_MS / step_ms as f64;
    let Some(forward) = lagged_effect(&xs, &ys, &controls, max_lag, day) else {
        verdict.reason_code = String::from("insufficient_as_of_samples");
        return verdict;
    };
    let reverse = lagged_effect(&ys, &xs, &controls, max_lag, day).filter(|r| r.p_value <= 0.05);
    let reverse_gain = reverse.map_or(0.0, |r| r.gain);
    let direction = if forward.opposite { -1.0 } else { 1.0 };
    verdict.optimal_lag_steps = forward.lag;
    verdict.p_value = forward.p_value;
    verdict.forward_granger_r2_gain = round4(forward.gain);
    verdict.reverse_granger_r2_gain = round4(reverse_gain);
    verdict.partial_corr_controlled = round4(direction * forward.gain.sqrt());

    let found = |e: &LaggedEffect| e.p_value <= MAX_FALSE_POSITIVE && e.gain >= MIN_GAIN;
    let (grade, reason) = if !found(&forward) {
        let uncontrolled = if controls.is_empty() { None } else { lagged_effect(&xs, &ys, &[], max_lag, day) };
        if let Some(uncontrolled) = uncontrolled.filter(found) {
            verdict.confounder_blocked = true;
            verdict.p_value = uncontrolled.p_value;
            (CausalEvidenceGrade::Confounded, "spurious_association_collapsed_after_confounder_control")
        } else if let Some(reverse) = reverse.filter(found) {
            verdict.p_value = reverse.p_value;
            (CausalEvidenceGrade::AssociationOnly, "reverse_or_symmetric_association_only")
        } else {
            (CausalEvidenceGrade::InsufficientEvidence, "no_significant_lagged_causal_signal")
        }
    } else if forward.gain <= reverse_gain + MIN_DIRECTION_LEAD {
        (CausalEvidenceGrade::AssociationOnly, "reverse_or_symmetric_association_only")
    } else if !verdict.unmeasured_confounders.is_empty() {
        (CausalEvidenceGrade::AssociationOnly, "unmeasured_backdoor_confounders_present")
    } else if !graph.descendants(cause).contains(effect) {
        (CausalEvidenceGrade::AssociationOnly, "no_known_mechanism")
    } else {
        (CausalEvidenceGrade::TemporalGrangerSupported, "directional_lagged_granger_verified")
    };
    verdict.grade = grade;
    verdict.reason_code = String::from(reason);
    verdict
}

/// Rung 2: Predict downstream operational risk of a proposed or detected Azure resource change
/// via `do(change_concept)` graph surgery honoring 3-valued `unless` mitigation guards.
#[must_use]
pub fn predict_azure_change_risk(
    resource_id: &str,
    change_concept: &str,
    change_intensity: f64,
    active_guards: &BTreeMap<String, Option<bool>>,
    graph: &CausalGraph,
) -> AzureChangeRiskPrediction {
    let failure_class = classify_azure_failure_class(change_concept);
    let required_guard = failure_class.required_preventive_guard();
    let guard_state = active_guards.get(required_guard).copied().flatten();
    let missing_recommended_guard = if guard_state == Some(true) {
        None
    } else {
        Some(required_guard.to_string())
    };
    let safe_intensity = if change_intensity.is_finite() {
        change_intensity.clamp(0.0, 10.0)
    } else {
        1.0
    };
    let exogenous = BTreeMap::new();
    match graph.do_intervention(change_concept, safe_intensity, Some("service_outage"), &exogenous, active_guards) {
        Ok(receipt) => {
            let mut downstream = BTreeMap::new();
            let mut peak = 0.0_f64;
            for (k, v) in receipt.post_intervention_values {
                if k != change_concept && v.abs() > 1e-6 {
                    let rounded = (v * 10_000.0).round() / 10_000.0;
                    peak = peak.max(rounded.abs());
                    downstream.insert(k, rounded);
                }
            }
            let requires_review = peak >= 0.50
                || receipt.uncertain_edges > 0
                || missing_recommended_guard.is_some();
            AzureChangeRiskPrediction {
                resource_id: resource_id.to_string(),
                change_concept: change_concept.to_string(),
                failure_class,
                expected_downstream_impact: downstream,
                peak_risk_score: (peak * 10_000.0).round() / 10_000.0,
                inhibited_edges: receipt.inhibited_edges,
                uncertain_edges: receipt.uncertain_edges,
                missing_recommended_guard,
                requires_review,
            }
        }
        Err(_) => AzureChangeRiskPrediction {
            resource_id: resource_id.to_string(),
            change_concept: change_concept.to_string(),
            failure_class,
            missing_recommended_guard,
            requires_review: true,
            ..Default::default()
        },
    }
}

/// Two-Layer Incident RCA: Layer 1 (Physical/Change root cause with honest abstention) +
/// Layer 2 (Observability blindspot & missing preventive guard analysis). Every series measures stress,
/// so more of the cause must bring more of the symptom.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn diagnose_azure_incident_two_layer(
    resource_id: &str,
    symptom_series: &MetricTimeSeries,
    candidate_causes: &[MetricTimeSeries],
    graph: &CausalGraph,
    evidence_cutoff_ms: i64,
    t_fail_ms: u64,
    t_detect_ms: u64,
    mttd_budget_ms: u64,
    active_guards: &BTreeMap<String, Option<bool>>,
) -> TwoLayerIncidentRca {
    let mut best_cause = String::from("abstain_insufficient_causal_evidence");
    let mut best_gain = 0.0_f64;
    let mut best_do = 0.0_f64;
    let mut best_score = 0.0_f64;
    let mut found = false;

    for (idx, cand) in candidate_causes.iter().enumerate() {
        let backdoor = graph.find_backdoor_adjustment_set(&cand.concept, &symptom_series.concept);
        let sibling_confs: Vec<MetricTimeSeries> = candidate_causes
            .iter()
            .enumerate()
            .filter(|(j, s)| *j != idx && backdoor.iter().any(|b| b == &s.concept))
            .map(|(_, s)| s.clone())
            .collect();
        let mut verdict = infer_temporal_causal_verdict(
            cand,
            symptom_series,
            &sibling_confs,
            graph,
            evidence_cutoff_ms,
            300_000,
            3,
        );
        verdict.hold_among(candidate_causes.len());
        verdict.require_same_direction();
        let pred = predict_azure_change_risk(resource_id, &cand.concept, 1.0, active_guards, graph);
        let impact = pred
            .expected_downstream_impact
            .get(&symptom_series.concept)
            .or_else(|| pred.expected_downstream_impact.get("service_outage"))
            .copied()
            .unwrap_or(0.0)
            .abs();
        let supported = verdict.grade == CausalEvidenceGrade::TemporalGrangerSupported;
        let score = verdict.forward_granger_r2_gain + 0.35 * impact;
        if supported && score > best_score {
            best_score = score;
            best_cause = cand.concept.clone();
            best_gain = verdict.forward_granger_r2_gain;
            best_do = impact;
            found = true;
        }
    }

    let failure_class = if found {
        classify_azure_failure_class(&best_cause)
    } else {
        classify_azure_failure_class(&symptom_series.concept)
    };
    let required_guard = failure_class.required_preventive_guard();
    let guard = active_guards.get(required_guard).copied().flatten();
    let mttd_ms = t_detect_ms.saturating_sub(t_fail_ms);
    let blindspot_detected = mttd_ms > mttd_budget_ms || guard == Some(false);
    let why_missed_code = if guard == Some(false) {
        format!("missing_preventive_guard:{required_guard}")
    } else if mttd_ms > mttd_budget_ms {
        String::from("mttd_budget_exceeded")
    } else if guard.is_none() {
        format!("preventive_guard_not_measured:{required_guard}")
    } else {
        String::from("within_mttd_budget")
    };

    TwoLayerIncidentRca {
        resource_id: resource_id.to_string(),
        symptom_concept: symptom_series.concept.clone(),
        physical_root_cause: best_cause,
        failure_class,
        granger_r2_gain: best_gain,
        do_impact_score: best_do,
        mttd_ms,
        mttd_budget_ms,
        blindspot_detected,
        why_missed_code,
        recommended_guard: required_guard.to_string(),
        abstained: !found,
    }
}

/// Horizontally abduce preventive guard gaps across all Azure inventory resources sharing
/// the same upper `AzureFailureClass` (proactive pre-incident risk prediction). A guard that nobody
/// could read is not a gap.
#[must_use]
pub fn abduce_horizontal_preventive_gaps(
    target_class: AzureFailureClass,
    inventory: &[AzureResourceInventoryItem],
) -> Vec<PreventiveGuardGap> {
    let required = target_class.required_preventive_guard();
    let mut gaps = Vec::new();
    for item in inventory {
        if item.failure_class != target_class {
            continue;
        }
        let has = |guards: &[String]| guards.iter().any(|g| g.eq_ignore_ascii_case(required));
        if has(&item.missing_guards) && !has(&item.active_guards) {
            gaps.push(PreventiveGuardGap {
                subscription_id: item.subscription_id.clone(),
                resource_id: item.resource_id.clone(),
                resource_type: item.resource_type.clone(),
                failure_class: target_class,
                missing_guard: required.to_string(),
                reason: format!(
                    "resource has failure_class={} and its settings show that guard {} is off",
                    target_class.slug(),
                    required
                ),
            });
        }
    }
    gaps
}

/// Evaluate an edge's `unless` inhibitors while surfacing `Unknown` explicitly.
#[must_use]
pub fn guard_verdict_for_class(
    failure_class: AzureFailureClass,
    active_guards: &BTreeMap<String, Option<bool>>,
) -> UnlessVerdict {
    match active_guards.get(failure_class.required_preventive_guard()) {
        Some(Some(true)) => UnlessVerdict::Inhibit,
        Some(None) => UnlessVerdict::Unknown,
        _ => UnlessVerdict::Allow,
    }
}

/// Deterministic natural-experiment / recovery-reversal evidence grade bridge:
/// bridges `TemporalGrangerSupported` -> `QuasiExperimental` (canary / regional isolation)
/// or `InterventionalVerified` (controlled reversal / bounded chaos confirmation with >= 2 independent lineages).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterventionEvidenceInput {
    pub independent_lineage_keys: Vec<String>,
    pub controlled_reversal_observed: bool,
    pub canary_or_isolation_cohort_matched: bool,
    pub shadow_or_unapproved_run: bool,
    pub competing_hypotheses_unresolved: bool,
}

#[must_use]
pub fn deduplicate_independent_lineages(keys: &[String]) -> usize {
    let uniq: BTreeSet<String> = keys
        .iter()
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| !k.is_empty())
        .collect();
    uniq.len()
}

#[must_use]
pub fn promote_causal_evidence_grade(
    base: CausalEvidenceGrade,
    input: &InterventionEvidenceInput,
) -> CausalEvidenceGrade {
    if input.shadow_or_unapproved_run
        || matches!(
            base,
            CausalEvidenceGrade::InsufficientEvidence | CausalEvidenceGrade::Confounded
        )
    {
        return base;
    }
    let indep_count = deduplicate_independent_lineages(&input.independent_lineage_keys);
    if input.controlled_reversal_observed
        && !input.competing_hypotheses_unresolved
        && indep_count >= 2
    {
        CausalEvidenceGrade::InterventionalVerified
    } else if input.canary_or_isolation_cohort_matched
        && base == CausalEvidenceGrade::TemporalGrangerSupported
        && indep_count >= 1
    {
        CausalEvidenceGrade::QuasiExperimental
    } else {
        base
    }
}

/// Entity-level bitemporal version chain that preserves the latest `valid_at_ms` head
/// even when late-arriving historical observations arrive with a newer `ingested_at_ms`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BitemporalEntityVersion {
    pub valid_at_ms: i64,
    pub ingested_at_ms: i64,
    pub state_digest: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BitemporalEntityChain {
    pub entity_id: String,
    pub versions: Vec<BitemporalEntityVersion>,
}

impl BitemporalEntityChain {
    #[must_use]
    pub fn new(entity_id: impl Into<String>) -> Self {
        Self {
            entity_id: entity_id.into(),
            versions: Vec::new(),
        }
    }

    /// Append an observation without allowing a late-arriving older `valid_at_ms` event to
    /// overwrite the current valid head; returns `true` if the event was late-arriving.
    pub fn record(&mut self, ver: BitemporalEntityVersion) -> bool {
        let prev_max_valid = self.versions.iter().map(|v| v.valid_at_ms).max();
        let is_late = prev_max_valid.is_some_and(|max_v| ver.valid_at_ms < max_v);
        self.versions.push(ver);
        self.versions
            .sort_by_key(|v| (v.valid_at_ms, v.ingested_at_ms));
        is_late
    }

    #[must_use]
    pub fn latest_valid_head(&self) -> Option<&BitemporalEntityVersion> {
        self.versions.last()
    }

    #[must_use]
    pub fn state_as_of(&self, as_of_ingested_ms: i64, effective_valid_ms: i64) -> Option<&BitemporalEntityVersion> {
        self.versions
            .iter()
            .filter(|v| v.ingested_at_ms <= as_of_ingested_ms && v.valid_at_ms <= effective_valid_ms)
            .max_by_key(|v| (v.valid_at_ms, v.ingested_at_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_series(concept: &str, vals: &[f64]) -> MetricTimeSeries {
        MetricTimeSeries {
            concept: concept.to_string(),
            points: vals
                .iter()
                .enumerate()
                .map(|(i, &v)| TelemetryPoint {
                    valid_at_ms: 1_700_000_000_000 + (i as i64) * 60_000,
                    value: v,
                })
                .collect(),
        }
    }

    /// Repeatable random numbers.
    struct Noise(u64);

    impl Noise {
        fn uniform(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (((z ^ (z >> 31)) >> 11) as f64 + 0.5) / (1_u64 << 53) as f64
        }

        fn normal(&mut self) -> f64 {
            (-2.0 * self.uniform().ln()).sqrt() * (std::f64::consts::TAU * self.uniform()).cos()
        }

        /// A value that keeps `memory` of the last one, 0 for noise and 1 for a random walk.
        fn series(&mut self, n: usize, memory: f64) -> Vec<f64> {
            let mut value = 0.0;
            (0..n).map(|_| { value = memory * value + self.normal(); value }).collect()
        }

        fn events(&mut self, n: usize) -> Vec<f64> {
            (0..n).map(|_| f64::from(u8::from(self.uniform() < 0.15))).collect()
        }

        fn load(&mut self, n: usize) -> Vec<f64> {
            let day = |t: usize| (t as f64 / 144.0 * std::f64::consts::TAU).sin() * 2.0;
            self.series(n, 0.3).into_iter().enumerate().map(|(t, v)| v + day(t)).collect()
        }
    }

    #[test]
    fn unrelated_series_are_rarely_called_related() {
        const RUNS: usize = 300;
        let mut graph = CausalGraph::default();
        graph.add_edge("cause", "effect", 0.8, &[]);
        graph.add_edge("common", "cause", 0.8, &[]);
        graph.add_edge("common", "effect", 0.8, &[]);
        let kinds: [(&str, fn(&mut Noise, usize) -> Vec<f64>); 6] = [
            ("noise", |r, n| r.series(n, 0.0)),
            ("slow noise", |r, n| r.series(n, 0.8)),
            ("random walk", |r, n| r.series(n, 1.0)),
            ("extreme values", |r, n| r.series(n, 0.5).into_iter().map(|v| v.powi(3)).collect()),
            ("events", |r, n| r.events(n)),
            ("same daily rhythm", |r, n| r.load(n)),
        ];
        let mut wrong_among_forty = 0;
        for (index, (kind, draw)) in kinds.into_iter().enumerate() {
            let mut noise = Noise(index as u64);
            let (mut related, mut caused) = (0, 0);
            for _ in 0..RUNS {
                let [cause, effect, common] = ["cause", "effect", "common"].map(|name| mk_series(name, &draw(&mut noise, 120)));
                let mut verdict = infer_temporal_causal_verdict(
                    &cause, &effect, &[common], &graph, i64::MAX, 60_000, 3,
                );
                related += usize::from(verdict.grade != CausalEvidenceGrade::InsufficientEvidence);
                caused += usize::from(verdict.grade == CausalEvidenceGrade::TemporalGrangerSupported);
                verdict.hold_among(40);
                wrong_among_forty += usize::from(verdict.grade != CausalEvidenceGrade::InsufficientEvidence);
            }
            // Over 3,000 runs of each kind, 1.9 % were called a cause and 4.2 % related in any way.
            assert!(caused * 100 <= RUNS * 4, "{kind}: {caused} of {RUNS} called a cause");
            assert!(related * 100 <= RUNS * 7, "{kind}: {related} of {RUNS} called related");
        }
        // 1,800 pairs are 45 groups of 40: at most one group in twenty may contain a mistake.
        assert!(wrong_among_forty <= 2, "{wrong_among_forty}");
    }

    #[test]
    fn a_lead_needs_a_known_mechanism_and_survives_gaps() {
        let mut noise = Noise(3);
        let x = noise.series(140, 0.4);
        let y: Vec<f64> = (0..140).map(|t| if t == 0 { 0.0 } else { x[t - 1] - 0.4 * noise.normal() }).collect();
        let mut cause = mk_series("x", &x);
        // Two hours without a measurement do not join the values around them.
        cause.points.drain(50..70);
        let infer = |graph: &CausalGraph| {
            infer_temporal_causal_verdict(&cause, &mk_series("y", &y), &[], graph, i64::MAX, 60_000, 3)
        };
        let unknown = infer(&CausalGraph::default());
        assert_eq!((unknown.grade, unknown.reason_code.as_str()), (CausalEvidenceGrade::AssociationOnly, "no_known_mechanism"));
        let mut graph = CausalGraph::default();
        graph.add_edge("x", "y", 0.8, &[]);
        let known = infer(&graph);
        assert_eq!(known.grade, CausalEvidenceGrade::TemporalGrangerSupported);
        assert_eq!((known.optimal_lag_steps, known.lag_seconds()), (1, 60));
        assert!(known.partial_corr_controlled > 0.5);
    }

    #[test]
    fn scenarios_16_temporal_causal_and_azure_risk_invariants() {
        let g = build_azure_failure_ontology_graph();
        let cutoff = 1_700_000_000_000 + 120 * 60_000;

        // 1. Forward lagged causality (X_{t-1} -> Y_t)
        let mut x_vals = Vec::new();
        let mut y_vals = Vec::new();
        let mut noise = Noise(7);
        for t in 0..60_usize {
            let x = 2.0 * noise.normal();
            let y = if t == 0 { 0.0 } else { 1.6 * x_vals[t - 1] + 0.5 * noise.normal() };
            x_vals.push(x);
            y_vals.push(y);
        }
        let v_fwd = infer_temporal_causal_verdict(
            &mk_series("nsg_rule_change", &x_vals),
            &mk_series("connection_failures", &y_vals),
            &[],
            &g,
            cutoff,
            60_000,
            3,
        );
        assert_eq!(v_fwd.grade, CausalEvidenceGrade::TemporalGrangerSupported);
        assert!(v_fwd.forward_granger_r2_gain > 0.50);

        // 2. Reverse causality rejected (Y -> X must not claim X -> Y)
        let v_rev = infer_temporal_causal_verdict(
            &mk_series("connection_failures", &y_vals),
            &mk_series("nsg_rule_change", &x_vals),
            &[],
            &g,
            cutoff,
            60_000,
            3,
        );
        assert_ne!(v_rev.grade, CausalEvidenceGrade::TemporalGrangerSupported);

        // 3. Common confounder Z -> X, Z -> Y blocked when controlled
        let mut cg = CausalGraph::default();
        cg.add_edge("traffic_surge", "app_cpu", 0.9, &[]);
        cg.add_edge("traffic_surge", "db_latency", 0.9, &[]);
        let mut z_v = Vec::new();
        let mut cx_v = Vec::new();
        let mut cy_v = Vec::new();
        for t in 0..100_usize {
            z_v.push(3.0 * noise.normal());
            cx_v.push(if t == 0 { 0.0 } else { 0.9 * z_v[t - 1] + noise.normal() });
            cy_v.push(if t < 2 { 0.0 } else { 0.95 * z_v[t - 2] + noise.normal() });
        }
        // Without a measurement of the common cause, the lead proves nothing.
        cg.add_edge("app_cpu", "db_latency", 0.5, &[]);
        let unmeasured = infer_temporal_causal_verdict(
            &mk_series("app_cpu", &cx_v),
            &mk_series("db_latency", &cy_v),
            &[],
            &cg,
            cutoff,
            60_000,
            3,
        );
        assert_eq!(unmeasured.grade, CausalEvidenceGrade::AssociationOnly);
        assert_eq!(unmeasured.unmeasured_confounders, ["traffic_surge"]);
        let v_conf = infer_temporal_causal_verdict(
            &mk_series("app_cpu", &cx_v),
            &mk_series("db_latency", &cy_v),
            &[mk_series("traffic_surge", &z_v)],
            &cg,
            cutoff,
            60_000,
            3,
        );
        assert!(v_conf.confounder_blocked);
        assert_eq!(v_conf.grade, CausalEvidenceGrade::Confounded);
        // The same at the longest lag: the common cause shows in X at once or a step later, and in Y
        // three steps after X.
        for reach in [0, 1] {
            let (mut early, mut late) = (Vec::new(), Vec::new());
            for t in 0..100_usize {
                early.push(if t < reach { 0.0 } else { z_v[t - reach] + 0.1 * noise.normal() });
                late.push(if t < reach + 3 { 0.0 } else { z_v[t - reach - 3] + 0.5 * noise.normal() });
            }
            let verdict = infer_temporal_causal_verdict(
                &mk_series("app_cpu", &early),
                &mk_series("db_latency", &late),
                &[mk_series("traffic_surge", &z_v)],
                &cg,
                cutoff,
                60_000,
                3,
            );
            assert_eq!(verdict.grade, CausalEvidenceGrade::Confounded, "{reach}");
        }

        // 4, 5, 6. Pearl d-separation roles: Confounder, Mediator, Collider, and Z -> X -> Y instrument
        let mut dg = CausalGraph::default();
        dg.add_edge("instrument_z", "treatment_x", 0.8, &[]);
        dg.add_edge("treatment_x", "mediator_m", 0.8, &[]);
        dg.add_edge("mediator_m", "outcome_y", 0.8, &[]);
        dg.add_edge("treatment_x", "collider_c", 0.7, &[]);
        dg.add_edge("outcome_y", "collider_c", 0.7, &[]);
        dg.add_edge("true_confounder", "treatment_x", 0.6, &[]);
        dg.add_edge("true_confounder", "outcome_y", 0.6, &[]);
        assert_eq!(
            dg.find_backdoor_adjustment_set("treatment_x", "outcome_y"),
            vec![String::from("true_confounder")]
        );
        assert_eq!(
            classify_third_variable_role(&dg, "treatment_x", "outcome_y", "true_confounder"),
            ThirdVariableRole::Confounder
        );
        assert_eq!(
            classify_third_variable_role(&dg, "treatment_x", "outcome_y", "mediator_m"),
            ThirdVariableRole::Mediator
        );
        assert_eq!(
            classify_third_variable_role(&dg, "treatment_x", "outcome_y", "collider_c"),
            ThirdVariableRole::Collider
        );
        assert_eq!(
            classify_third_variable_role(&dg, "treatment_x", "outcome_y", "instrument_z"),
            ThirdVariableRole::Neutral
        );

        // 7. Non-stationary unit-root spurious trend blocked via first-differencing
        let trend_x: Vec<f64> = (0..60).map(|t| (t as f64) * 2.5 + noise.normal()).collect();
        let trend_y: Vec<f64> = (0..60).map(|t| (t as f64) * 4.0 + noise.normal()).collect();
        let v_trend = infer_temporal_causal_verdict(
            &mk_series("trend_a", &trend_x),
            &mk_series("trend_b", &trend_y),
            &[],
            &g,
            cutoff,
            60_000,
            3,
        );
        assert!(v_trend.differencing_applied);
        assert_ne!(v_trend.grade, CausalEvidenceGrade::TemporalGrangerSupported);

        // 8. MAD outlier defense preserves genuine signal despite single huge spike
        let mut spike_x = x_vals.clone();
        spike_x[15] = 9999.0;
        let v_mad = infer_temporal_causal_verdict(
            &mk_series("nsg_rule_change", &spike_x),
            &mk_series("connection_failures", &y_vals),
            &[],
            &g,
            cutoff,
            60_000,
            3,
        );
        assert_eq!(v_mad.grade, CausalEvidenceGrade::TemporalGrangerSupported);

        // 9. Constant zero-variance signal honestly abstains
        let flat = vec![1.0; 24];
        let v_flat = infer_temporal_causal_verdict(
            &mk_series("const_metric", &flat),
            &mk_series("connection_failures", &y_vals[..24]),
            &[],
            &g,
            cutoff,
            60_000,
            3,
        );
        assert_eq!(v_flat.grade, CausalEvidenceGrade::InsufficientEvidence);

        // 10. Future samples past `as_of` cutoff are strictly excluded
        let early_cutoff = 1_700_000_000_000 + 3 * 60_000;
        let v_cut = infer_temporal_causal_verdict(
            &mk_series("nsg_rule_change", &x_vals),
            &mk_series("connection_failures", &y_vals),
            &[],
            &g,
            early_cutoff,
            60_000,
            3,
        );
        assert_eq!(v_cut.aligned_samples, 4);
        assert_eq!(v_cut.grade, CausalEvidenceGrade::InsufficientEvidence);

        // 11. Nonlinear quadratic lagged causality (Y_t = X_{t-1}^2)
        let nl_x: Vec<f64> = (0..100).map(|_| noise.normal()).collect();
        let mut nl_y = vec![0.0; 100];
        for t in 1..100 {
            nl_y[t] = nl_x[t - 1] * nl_x[t - 1] + 0.05 * noise.normal();
        }
        let v_nl = infer_temporal_causal_verdict(
            &mk_series("sku_downscale", &nl_x),
            &mk_series("p99_latency_ms", &nl_y),
            &[],
            &g,
            cutoff,
            60_000,
            3,
        );
        assert_eq!(v_nl.grade, CausalEvidenceGrade::TemporalGrangerSupported);

        // 12. Rung 2 `do(Azure Change)` + 3-valued `unless` (Allow vs Inhibit vs Unknown)
        let no_guards = BTreeMap::new();
        let pred_unprotected = predict_azure_change_risk("sub/rg/vm-01", "vm_power_off", 1.0, &no_guards, &g);
        assert!(pred_unprotected.peak_risk_score > 0.70);
        assert!(pred_unprotected.requires_review);

        let mut protected = BTreeMap::new();
        protected.insert(
            AzureFailureClass::ComputeLivenessFailure.required_preventive_guard().to_string(),
            Some(true),
        );
        let pred_protected = predict_azure_change_risk("sub/rg/vm-01", "vm_power_off", 1.0, &protected, &g);
        assert!(pred_protected.inhibited_edges > 0);
        assert!(pred_protected.missing_recommended_guard.is_none());

        let mut unknown_guards = BTreeMap::new();
        unknown_guards.insert(
            AzureFailureClass::ComputeLivenessFailure.required_preventive_guard().to_string(),
            None,
        );
        let pred_unknown = predict_azure_change_risk("sub/rg/vm-01", "vm_power_off", 1.0, &unknown_guards, &g);
        assert!(pred_unknown.uncertain_edges > 0);
        assert!(pred_unknown.requires_review);

        // 13 & 14. Two-layer RCA detects physical cause + blindspot, and abstains on insufficient evidence
        // The diagnosis compares five-minute steps.
        let five_minutes = |concept: &str, vals: &[f64]| {
            let mut series = mk_series(concept, vals);
            for (step, point) in series.points.iter_mut().enumerate() {
                point.valid_at_ms = 1_700_000_100_000 + step as i64 * 300_000;
            }
            series
        };
        let rca = diagnose_azure_incident_two_layer(
            "sub/rg/vnet-01",
            &five_minutes("connection_failures", &y_vals),
            &[five_minutes("nsg_rule_change", &x_vals)],
            &g,
            i64::MAX,
            0,
            900_000,
            300_000,
            &no_guards,
        );
        assert!(!rca.abstained);
        assert_eq!(rca.physical_root_cause, "nsg_rule_change");
        assert!(rca.blindspot_detected);
        assert_eq!(
            rca.recommended_guard,
            AzureFailureClass::ControlPlaneDriftFailure.required_preventive_guard()
        );

        // No information about the guard is not the same as a missing guard.
        assert!(rca.why_missed_code.starts_with("mttd_budget_exceeded"));

        // A symptom that goes away when the candidate rises was not caused by it.
        let eased: Vec<f64> = y_vals.iter().map(|y| 100.0 - y).collect();
        let rca = diagnose_azure_incident_two_layer(
            "sub/rg/vnet-01",
            &five_minutes("connection_failures", &eased),
            &[five_minutes("nsg_rule_change", &x_vals)],
            &g,
            i64::MAX,
            0,
            900_000,
            300_000,
            &no_guards,
        );
        assert!(rca.abstained, "{rca:?}");

        let rca_abstain = diagnose_azure_incident_two_layer(
            "sub/rg/vnet-01",
            &mk_series("connection_failures", &[1.0]),
            &[mk_series("nsg_rule_change", &[1.0])],
            &g,
            cutoff,
            0,
            100_000,
            300_000,
            &no_guards,
        );
        assert!(rca_abstain.abstained);
        assert_eq!(rca_abstain.physical_root_cause, "abstain_insufficient_causal_evidence");

        // 15. Horizontal preventive gap abduction across same upper failure class
        let inv = vec![
            AzureResourceInventoryItem {
                subscription_id: String::from("sub-prod"),
                resource_id: String::from("/subscriptions/sub-prod/rg-a/vm-1"),
                resource_type: String::from("Microsoft.Compute/virtualMachines"),
                failure_class: AzureFailureClass::ComputeLivenessFailure,
                active_guards: vec![String::from("azure_health_probe_and_availability_alert")],
                missing_guards: vec![],
            },
            AzureResourceInventoryItem {
                subscription_id: String::from("sub-prod"),
                resource_id: String::from("/subscriptions/sub-prod/rg-b/vm-2"),
                resource_type: String::from("Microsoft.Compute/virtualMachines"),
                failure_class: AzureFailureClass::ComputeLivenessFailure,
                active_guards: vec![],
                missing_guards: vec![String::from("azure_health_probe_and_availability_alert")],
            },
            // Nobody knows whether this one has the guard.
            AzureResourceInventoryItem {
                subscription_id: String::from("sub-prod"),
                resource_id: String::from("/subscriptions/sub-prod/rg-b/vm-3"),
                resource_type: String::from("Microsoft.Compute/virtualMachines"),
                failure_class: AzureFailureClass::ComputeLivenessFailure,
                active_guards: vec![],
                missing_guards: vec![],
            },
        ];
        let gaps = abduce_horizontal_preventive_gaps(AzureFailureClass::ComputeLivenessFailure, &inv);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].resource_id, "/subscriptions/sub-prod/rg-b/vm-2");

        // 16. Polluted identifier guard
        assert!(is_polluted_causal_identifier("https://portal.azure.com/foo"));
        assert!(is_polluted_causal_identifier("/tmp/dump.json"));
        assert!(is_polluted_causal_identifier("worker.service (anon=1200mb)"));
        assert!(!is_polluted_causal_identifier("nsg_rule_change"));

        // 17. Evidence grade promotion bridge & independent-lineage echo-chamber deduplication
        let dup_input = InterventionEvidenceInput {
            independent_lineage_keys: vec![String::from("arg-snap-1"), String::from("arg-snap-1")],
            controlled_reversal_observed: true,
            canary_or_isolation_cohort_matched: true,
            shadow_or_unapproved_run: false,
            competing_hypotheses_unresolved: false,
        };
        assert_eq!(deduplicate_independent_lineages(&dup_input.independent_lineage_keys), 1);
        assert_eq!(
            promote_causal_evidence_grade(CausalEvidenceGrade::TemporalGrangerSupported, &dup_input),
            CausalEvidenceGrade::QuasiExperimental
        );
        let indep_input = InterventionEvidenceInput {
            independent_lineage_keys: vec![String::from("arg-snap-1"), String::from("monitor-metric-2")],
            controlled_reversal_observed: true,
            canary_or_isolation_cohort_matched: true,
            shadow_or_unapproved_run: false,
            competing_hypotheses_unresolved: false,
        };
        assert_eq!(
            promote_causal_evidence_grade(CausalEvidenceGrade::TemporalGrangerSupported, &indep_input),
            CausalEvidenceGrade::InterventionalVerified
        );

        // 18. Bitemporal entity chain protects latest valid head from late-arriving historical events
        let mut chain = BitemporalEntityChain::new("/subscriptions/sub-1/rg/vm-1");
        assert!(!chain.record(BitemporalEntityVersion {
            valid_at_ms: 2_000,
            ingested_at_ms: 2_100,
            state_digest: String::from("sha256:head_new"),
            status: String::from("running"),
        }));
        assert!(chain.record(BitemporalEntityVersion {
            valid_at_ms: 1_000,
            ingested_at_ms: 2_500,
            state_digest: String::from("sha256:late_old"),
            status: String::from("provisioning"),
        }));
        assert_eq!(
            chain.latest_valid_head().map(|v| v.status.as_str()),
            Some("running")
        );
        assert_eq!(
            chain.state_as_of(2_600, 1_500).map(|v| v.status.as_str()),
            Some("provisioning")
        );
    }
}
