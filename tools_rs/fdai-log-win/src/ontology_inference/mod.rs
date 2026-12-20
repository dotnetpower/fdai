//! Ontology-Grounded Causal Inference Engine for `fdai-log-win`.
//!
//! Moves beyond isolated regex/signature hits by constructing a typed Security Operations
//! Ontology Graph (Entities + Time-Bounded Causal Relations + Effect Verification) across
//! Web/IIS, HTTPERR, Exchange, Windows Security/Sysmon, Active Directory, GeoIP, and
//! Behavioral signals to systematically minimize:
//! 1. **False Positives (오탐)** — Semantic refutation of deflected HTTP 3xx/4xx probes,
//!    operational availability/queue faults (`HTTPERR`/5xx spikes), built-in service account
//!    baselines, and isolated low-risk noise.
//! 2. **False Negatives (미탐)** — Cross-layer causal synthesis (`ONTO-FN-001`..`009`) plus
//!    6-pillar telemetry completeness scoring so evidence blind spots are transparently closed.
//! 3. **Over-Alerting (과탐)** — Causal Union-Find episode stitching across shared external IPs
//!    and verified compromised identities, collapsing noisy bursts into root-cause episodes with
//!    composite 0..100 risk scores and dependency-ordered `P0 -> P1 -> P2 -> P3` playbooks.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub(crate) mod cross_layer;
pub(crate) mod graph;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::{
    AdOperationalStats, BehavioralAnomalyRow, BreachVerdict, FileCoverageEntry, ForensicFinding,
    GeoAnomalyRow, HttpErrStats, KillChainMatch, LogDomain, MissingLogRequest, Severity,
    WebOperationalStats, is_private_or_loopback_ip,
};
use crate::rules_catalog::lookup_rule;
use crate::time_util::unix_ms_to_offset_iso;

use cross_layer::{
    assess_pre_ransomware_stages, build_priority_remediations, evaluate_telemetry_pillars,
    is_tier0_infra_account, synthesize_cross_layer_inferences,
};
use graph::{
    build_ontology_graph, build_stage_metrics, clean_token, infer_asset_kind,
    is_builtin_or_machine_account, is_confirmed_execution_or_effect, is_deflected_http_finding,
    is_high_risk_attack_mitre, is_operational_availability_rule, stage_bucket_key,
};

const MAX_EPISODES: usize = 20;
const CAUSAL_STITCH_WINDOW_MS: i64 = 72 * 60 * 60 * 1000;

/// Canonical ontology node class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OntologyNodeKind {
    ExternalActor,
    InternalClient,
    Identity,
    WebSurface,
    ServerAsset,
    DomainController,
    ExchangeServer,
    ImpactOrEvasion,
}

impl OntologyNodeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExternalActor => "external_actor",
            Self::InternalClient => "internal_client",
            Self::Identity => "identity",
            Self::WebSurface => "web_surface",
            Self::ServerAsset => "server_asset",
            Self::DomainController => "domain_controller",
            Self::ExchangeServer => "exchange_server",
            Self::ImpactOrEvasion => "impact_or_evasion",
        }
    }

    #[must_use]
    pub const fn layer_index(self) -> usize {
        match self {
            Self::ExternalActor | Self::InternalClient => 0,
            Self::WebSurface | Self::Identity => 1,
            Self::ServerAsset | Self::ExchangeServer | Self::DomainController => 2,
            Self::ImpactOrEvasion => 3,
        }
    }
}

/// Epistemic certainty state of a causal episode after ontology verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpistemicStatus {
    OperationalOrBenign,
    DeflectedProbe,
    SuspectedCompromise,
    /// Retained for prior reports; the offline analyzer has no independent confirmation source.
    ConfirmedIntrusion,
}

impl EpistemicStatus {
    #[must_use]
    pub const fn filter_key(self) -> &'static str {
        match self {
            Self::ConfirmedIntrusion => "confirmed",
            Self::SuspectedCompromise => "suspected",
            Self::DeflectedProbe => "deflected",
            Self::OperationalOrBenign => "noise",
        }
    }

    #[must_use]
    pub const fn label_ko(self) -> &'static str {
        match self {
            Self::ConfirmedIntrusion => "즉시 대응 필요 (침해 확인)",
            Self::SuspectedCompromise => "정밀 점검 필요 (의심 징후)",
            Self::DeflectedProbe => "방어 성공 · 차단됨 (영향 없음)",
            Self::OperationalOrBenign => "일반 운영 오류 · 정상 활동",
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::ConfirmedIntrusion => "Immediate Action (Confirmed Intrusion)",
            Self::SuspectedCompromise => "Needs Investigation (Suspicious)",
            Self::DeflectedProbe => "Blocked / Deflected (No Impact)",
            Self::OperationalOrBenign => "Operational / Routine Activity",
        }
    }
}

/// Typed entity node in the reconstructed ontology graph.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OntologyNode {
    pub id: String,
    pub kind: OntologyNodeKind,
    pub label: String,
    pub raw_token: String,
    /// `"IP"` | `"USER"` | `"HOST"` | `"URI"` | `"CONCEPT"` for consistent PII masking.
    pub mask_kind: String,
    pub risk_score: u32,
    pub hit_count: u64,
    pub role_note_ko: String,
    pub role_note_en: String,
}

/// Directed causal edge between two ontology nodes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OntologyEdge {
    pub from_id: String,
    pub to_id: String,
    pub relation: String,
    pub label_ko: String,
    pub label_en: String,
    pub hit_count: u64,
    pub severity: Severity,
    pub effect_verified: bool,
}

/// Deduplicated causal attack episode collapsing noisy repetitive alerts into one root-cause unit.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OntologyEpisode {
    pub episode_id: String,
    pub epistemic_status: EpistemicStatus,
    pub severity: Severity,
    pub risk_score: u32,
    pub title_ko: String,
    pub title_en: String,
    pub pivot_token: String,
    /// `"IP"` | `"USER"` | `"HOST"` | `"CONCEPT"`
    pub pivot_mask_kind: String,
    pub first_seen_display: String,
    pub last_seen_display: String,
    pub raw_alert_count: u64,
    pub affected_hosts: Vec<String>,
    pub involved_actors: Vec<String>,
    pub source_ips: Vec<String>,
    pub mitre_stages: Vec<String>,
    pub rule_ids: Vec<String>,
    pub causal_chain_ko: String,
    pub causal_chain_en: String,
    pub verification_rationale_ko: String,
    pub verification_rationale_en: String,
    pub recommended_first_step_ko: String,
    pub recommended_first_step_en: String,
    #[serde(default)]
    pub sample_evidence: Vec<crate::model::SampleEvidence>,
}

/// Cross-layer false-negative recovery inference synthesized by ontology reasoning.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrossLayerInference {
    pub inference_id: String,
    pub severity: Severity,
    pub confidence: String,
    pub title_ko: String,
    pub title_en: String,
    pub pivot: String,
    pub pivot_mask_kind: String,
    pub evidence_layers: Vec<String>,
    pub reasoning_ko: String,
    pub reasoning_en: String,
    pub recommended_action_ko: String,
    pub recommended_action_en: String,
}

/// Record explaining why a noisy or deflected alert cluster was refuted/downgraded as FP/noise.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RefutationRecord {
    pub refutation_id: String,
    pub category: String,
    pub raw_alert_count: u64,
    pub subject: String,
    pub subject_mask_kind: String,
    pub reason_ko: String,
    pub reason_en: String,
}

/// Dependency-ordered incident response playbook item (`P0` -> `P1` -> `P2` -> `P3`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemediationPriorityItem {
    pub order: usize,
    /// `"P0"` | `"P1"` | `"P2"` | `"P3"`
    pub priority: String,
    pub sla_ko: String,
    pub sla_en: String,
    pub category_ko: String,
    pub category_en: String,
    pub title_ko: String,
    pub title_en: String,
    pub why_now_ko: String,
    pub why_now_en: String,
    pub target_scope: String,
    pub target_mask_kind: String,
    pub concrete_steps_ko: Vec<String>,
    pub concrete_steps_en: Vec<String>,
    pub verification_check_ko: String,
    pub verification_check_en: String,
}

/// Stage-level summary for Kill-Chain / MITRE heatmap visualization.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KillChainStageMetric {
    pub stage_key: String,
    pub label_ko: String,
    pub label_en: String,
    pub hit_count: u64,
    pub confirmed_count: u64,
    pub max_severity: Option<Severity>,
}

/// Visibility status of one canonical on-premises telemetry pillar (eliminating silent FN blind spots).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TelemetryPillarStatus {
    pub pillar_key: String,
    pub label_ko: String,
    pub label_en: String,
    /// `"observed"` | `"partial"` | `"missing"`
    pub status: String,
    pub observed_files: usize,
    pub observed_events: u64,
    pub note_ko: String,
    pub note_en: String,
}

/// Full ontology-grounded inference report attached to [`crate::model::OnPremAnalysisReport`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OntologyInferenceReport {
    pub overall_risk_score: u32,
    pub calibrated_verdict: Option<BreachVerdict>,
    pub raw_alerts_evaluated: u64,
    pub deduplicated_episode_count: usize,
    pub confirmed_intrusion_episodes: usize,
    pub suspected_compromise_episodes: usize,
    pub deflected_probe_episodes: usize,
    pub operational_noise_episodes: usize,
    pub over_alert_reduction_pct: f64,
    pub fp_refuted_alerts: u64,
    pub fn_recovered_inferences: usize,
    pub evidence_blind_spots: usize,
    #[serde(default)]
    pub telemetry_completeness_pct: u32,
    #[serde(default)]
    pub telemetry_pillars: Vec<TelemetryPillarStatus>,
    #[serde(default)]
    pub pre_ransomware_stages: Vec<String>,
    pub quality_summary_ko: String,
    pub quality_summary_en: String,
    pub stage_metrics: Vec<KillChainStageMetric>,
    pub nodes: Vec<OntologyNode>,
    pub edges: Vec<OntologyEdge>,
    pub episodes: Vec<OntologyEpisode>,
    pub cross_layer_inferences: Vec<CrossLayerInference>,
    pub refutations: Vec<RefutationRecord>,
    pub priority_remediations: Vec<RemediationPriorityItem>,
}

/// Inputs required by [`run_ontology_inference`].
pub struct OntologyInput<'a> {
    pub findings: &'a [ForensicFinding],
    pub kill_chains: &'a [KillChainMatch],
    pub geo_anomalies: &'a [GeoAnomalyRow],
    pub behavioral_anomalies: &'a [BehavioralAnomalyRow],
    pub missing_log_requests: &'a [MissingLogRequest],
    pub file_coverage: &'a [FileCoverageEntry],
    pub detected_log_gaps: &'a [String],
    pub ad_stats: &'a AdOperationalStats,
    pub web_stats: &'a WebOperationalStats,
    pub httperr_stats: &'a HttpErrStats,
    pub anti_forensics_detected: bool,
    pub tz_offset_min: i32,
    pub base_verdict: BreachVerdict,
}

struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let p = self.parent[x];
            self.parent[x] = self.parent[p];
            x = p;
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent[rb] = ra;
            } else {
                self.parent[ra] = rb;
            }
        }
    }
}

struct RawCluster<'a> {
    pivot_token: String,
    pivot_mask_kind: String,
    pivot_priority: u8,
    items: Vec<&'a ForensicFinding>,
    min_ts: Option<i64>,
    max_ts: Option<i64>,
}

fn time_windows_overlap(
    a: (Option<i64>, Option<i64>),
    b: (Option<i64>, Option<i64>),
    pad_ms: i64,
) -> bool {
    match (a.0, a.1, b.0, b.1) {
        (Some(a_min), Some(a_max), Some(b_min), Some(b_max)) => {
            a_min.saturating_sub(pad_ms) <= b_max && b_min.saturating_sub(pad_ms) <= a_max
        }
        // Unknown time never justifies merging two groups into one campaign.
        _ => false,
    }
}

/// Stitch causally related pivot groups via Union-Find when they share a verified non-builtin
/// identity or non-private attacker IP within a bounded 72h temporal window.
fn stitch_causal_clusters<'a>(findings: &'a [ForensicFinding]) -> Vec<RawCluster<'a>> {
    let mut initial_map: BTreeMap<String, RawCluster<'a>> = BTreeMap::new();
    for f in findings {
        let (key, token, mask_kind, prio) = select_causal_pivot(f);
        let entry = initial_map.entry(key).or_insert_with(|| RawCluster {
            pivot_token: token,
            pivot_mask_kind: mask_kind,
            pivot_priority: prio,
            items: Vec::new(),
            min_ts: None,
            max_ts: None,
        });
        if f.timestamp_ms > 0 {
            entry.min_ts = Some(entry.min_ts.map_or(f.timestamp_ms, |m| m.min(f.timestamp_ms)));
            entry.max_ts = Some(entry.max_ts.map_or(f.timestamp_ms, |m| m.max(f.timestamp_ms)));
        }
        entry.items.push(f);
    }

    let mut groups: Vec<RawCluster<'a>> = initial_map.into_values().collect();
    if groups.len() <= 1 {
        return groups;
    }

    let mut dsu = DisjointSet::new(groups.len());
    let mut actor_to_groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut ext_ip_to_groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    for (idx, g) in groups.iter().enumerate() {
        for f in &g.items {
            if let Some(actor) = clean_token(&f.actor) {
                if !is_builtin_or_machine_account(actor) {
                    actor_to_groups
                        .entry(actor.to_ascii_lowercase())
                        .or_default()
                        .push(idx);
                }
            }
            if let Some(ip) = clean_token(&f.source_ip) {
                if !is_private_or_loopback_ip(ip) {
                    ext_ip_to_groups
                        .entry(ip.to_ascii_lowercase())
                        .or_default()
                        .push(idx);
                }
            }
        }
    }

    for indices in actor_to_groups.values().chain(ext_ip_to_groups.values()) {
        let mut members: Vec<usize> = indices.clone();
        members.sort_unstable();
        members.dedup();
        members.truncate(256);
        if members.len() < 2 {
            continue;
        }
        // Every pair must be temporally close; chaining through one anchor group would let a
        // shared NAT address or service account glue unrelated incidents together.
        for (pos, &a) in members.iter().enumerate() {
            for &b in &members[pos + 1..] {
                if time_windows_overlap(
                    (groups[a].min_ts, groups[a].max_ts),
                    (groups[b].min_ts, groups[b].max_ts),
                    CAUSAL_STITCH_WINDOW_MS,
                ) {
                    dsu.union(a, b);
                }
            }
        }
    }

    let mut merged: BTreeMap<usize, RawCluster<'a>> = BTreeMap::new();
    for (idx, mut g) in groups.drain(..).enumerate() {
        let root = dsu.find(idx);
        merged
            .entry(root)
            .and_modify(|acc| {
                // Keep highest-priority causal pivot (External IP > Compromised User > Internal IP > Host)
                if g.pivot_priority < acc.pivot_priority {
                    acc.pivot_token = g.pivot_token.clone();
                    acc.pivot_mask_kind = g.pivot_mask_kind.clone();
                    acc.pivot_priority = g.pivot_priority;
                }
                if let Some(mn) = g.min_ts {
                    acc.min_ts = Some(acc.min_ts.map_or(mn, |m| m.min(mn)));
                }
                if let Some(mx) = g.max_ts {
                    acc.max_ts = Some(acc.max_ts.map_or(mx, |m| m.max(mx)));
                }
                acc.items.append(&mut g.items);
            })
            .or_insert(g);
    }

    merged.into_values().collect()
}

/// Run ontology-grounded causal inference over all parsed findings and operational telemetry.
#[must_use]
pub fn run_ontology_inference(input: &OntologyInput<'_>) -> OntologyInferenceReport {
    let dc_hosts: BTreeSet<String> = input
        .ad_stats
        .inferred_dc_hosts
        .iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();

    // 1. Cross-Layer False-Negative (FN) Synthesis (ONTO-FN-001..009)
    let cross_layer_inferences = synthesize_cross_layer_inferences(input, &dc_hosts);

    // 2. Telemetry 6-Pillar Completeness & Blind-Spot Assessment
    let (telemetry_pillars, telemetry_completeness_pct) = evaluate_telemetry_pillars(input);

    // 3. Causal Union-Find Episode Stitching
    let stitched_clusters = stitch_causal_clusters(input.findings);

    let kc_pivots: BTreeSet<String> = input
        .kill_chains
        .iter()
        .map(|k| k.pivot_value.trim().to_ascii_lowercase())
        .collect();
    let fn_pivots: BTreeSet<String> = cross_layer_inferences
        .iter()
        .filter(|x| x.severity == Severity::Critical)
        .map(|x| x.pivot.trim().to_ascii_lowercase())
        .collect();

    let mut episodes: Vec<OntologyEpisode> = Vec::new();
    let mut refutations: Vec<RefutationRecord> = Vec::new();
    let mut fp_refuted_alerts = 0u64;
    let mut urgent_review = false;

    for mut cluster in stitched_clusters {
        cluster.items.sort_by_key(|f| f.timestamp_ms);
        let raw_count = cluster.items.len() as u64;
        let pivot_token = cluster.pivot_token;
        let pivot_mask_kind = cluster.pivot_mask_kind;

        let mut hosts: BTreeSet<String> = BTreeSet::new();
        let mut actors: BTreeSet<String> = BTreeSet::new();
        let mut ips: BTreeSet<String> = BTreeSet::new();
        let mut rules: BTreeSet<String> = BTreeSet::new();
        let mut stages: BTreeSet<String> = BTreeSet::new();
        let mut domains: BTreeSet<LogDomain> = BTreeSet::new();
        let mut max_sev = Severity::Low;
        let mut min_ts: Option<i64> = None;
        let mut max_ts: Option<i64> = None;
        let mut deflected_cnt = 0u64;
        let mut operational_cnt = 0u64;
        let mut verified_exec_cnt = 0u64;
        let mut touches_tier0 = false;
        let mut has_high_risk_mitre = false;
        let mut has_external_ip = false;

        for f in &cluster.items {
            if f.severity > max_sev {
                max_sev = f.severity;
            }
            if f.timestamp_ms > 0 {
                min_ts = Some(min_ts.map_or(f.timestamp_ms, |m| m.min(f.timestamp_ms)));
                max_ts = Some(max_ts.map_or(f.timestamp_ms, |m| m.max(f.timestamp_ms)));
            }
            domains.insert(f.domain);
            rules.insert(f.rule_id.clone());
            stages.insert(stage_bucket_key(&f.rule_id, &f.mitre_id).to_string());
            if is_high_risk_attack_mitre(&f.mitre_id) {
                has_high_risk_mitre = true;
            }
            if let Some(h) = clean_token(&f.host) {
                hosts.insert(h.to_string());
                let kind = infer_asset_kind(
                    h,
                    &dc_hosts,
                    &domains,
                    graph::is_dc_specific_rule(&f.rule_id),
                );
                if matches!(
                    kind,
                    OntologyNodeKind::DomainController | OntologyNodeKind::ExchangeServer
                ) {
                    touches_tier0 = true;
                }
            }
            if let Some(a) = clean_token(&f.actor) {
                actors.insert(a.to_string());
            }
            if let Some(ip) = clean_token(&f.source_ip) {
                ips.insert(ip.to_string());
                if !is_private_or_loopback_ip(ip) {
                    has_external_ip = true;
                }
            }
            if is_deflected_http_finding(f) {
                deflected_cnt += 1;
            }
            if is_operational_availability_rule(&f.rule_id) {
                operational_cnt += 1;
            }
            if is_confirmed_execution_or_effect(f) {
                verified_exec_cnt += 1;
            }
        }

        let pivot_l = pivot_token.to_ascii_lowercase();
        let has_killchain = kc_pivots.contains(&pivot_l)
            || actors.iter().any(|a| kc_pivots.contains(&a.to_ascii_lowercase()))
            || ips.iter().any(|ip| kc_pivots.contains(&ip.to_ascii_lowercase()));
        let has_fn_escalation = fn_pivots.contains(&pivot_l)
            || actors.iter().any(|a| fn_pivots.contains(&a.to_ascii_lowercase()))
            || ips.iter().any(|ip| fn_pivots.contains(&ip.to_ascii_lowercase()));

        let all_deflected = deflected_cnt == raw_count && !has_killchain && !has_fn_escalation;
        let all_operational = operational_cnt == raw_count && !has_killchain && !has_fn_escalation;
        let all_builtin_actors = !actors.is_empty()
            && actors.iter().all(|a| is_builtin_or_machine_account(a))
            && max_sev <= Severity::Medium
            && !has_high_risk_mitre
            && !has_external_ip
            && !has_killchain
            && !has_fn_escalation;
        let internal_recon_only = !has_external_ip
            && verified_exec_cnt == 0
            && stages.len() == 1
            && stages.contains("recon")
            && max_sev <= Severity::Medium
            && !has_killchain
            && !has_fn_escalation;
        let only_low = max_sev == Severity::Low && !has_killchain && !has_fn_escalation;

        // Epistemic classification with 4 explicit semantic FP refutation rules
        let (epistemic_status, eff_sev, rationale_ko, rationale_en) = if all_deflected {
            fp_refuted_alerts = fp_refuted_alerts.saturating_add(raw_count);
            refutations.push(RefutationRecord {
                refutation_id: format!("CLS-{:03}", refutations.len() + 1),
                category: String::from("deflected_external_probe"),
                raw_alert_count: raw_count,
                subject: pivot_token.clone(),
                subject_mask_kind: pivot_mask_kind.clone(),
                reason_ko: format!(
                    "모든 요청({raw_count}건)이 HTTP 3xx/4xx로 리다이렉트·차단되었으며, 동일 출발지의 2xx 정상 실행·내부 인증·권한 상승 기록이 없어 실제 피해 없음으로 분류했습니다."
                ),
                reason_en: format!(
                    "All {raw_count} request(s) received HTTP 3xx/4xx responses with no 2xx execution, logon, or privilege-escalation activity; classified as blocked with no impact."
                ),
            });
            (
                EpistemicStatus::DeflectedProbe,
                if max_sev >= Severity::Medium {
                    Severity::Medium
                } else {
                    Severity::Low
                },
                format!(
                    "외부 공격 시도 {raw_count}건이 모두 HTTP 3xx/4xx로 차단·리다이렉트되어 실제 서버 실행 영향이 확인되지 않았습니다."
                ),
                format!(
                    "All {raw_count} external attempt(s) were blocked or redirected (HTTP 3xx/4xx) with no verified server execution."
                ),
            )
        } else if all_operational {
            fp_refuted_alerts = fp_refuted_alerts.saturating_add(raw_count);
            refutations.push(RefutationRecord {
                refutation_id: format!("CLS-{:03}", refutations.len() + 1),
                category: String::from("isolated_operational_availability"),
                raw_alert_count: raw_count,
                subject: pivot_token.clone(),
                subject_mask_kind: pivot_mask_kind.clone(),
                reason_ko: format!(
                    "관측된 {raw_count}건 모두 HTTPERR 큐 초과·연결 중단·5xx 가용성 오류이며 악성 페이로드·실행·인증 탈취 정황이 없어 일반 운영 이슈로 분류했습니다."
                ),
                reason_en: format!(
                    "All {raw_count} event(s) are operational HTTPERR/availability errors without attack payloads or credential theft; separated from intrusion incidents."
                ),
            });
            (
                EpistemicStatus::OperationalOrBenign,
                Severity::Low,
                String::from("서비스 가용성·연결 오류(HTTPERR/5xx) 성격의 일반 운영 신호로 보안 침해 항목에서 분리했습니다."),
                String::from("Operational availability/queue error separated from security intrusion incidents."),
            )
        } else if all_builtin_actors {
            fp_refuted_alerts = fp_refuted_alerts.saturating_add(raw_count);
            refutations.push(RefutationRecord {
                refutation_id: format!("CLS-{:03}", refutations.len() + 1),
                category: String::from("benign_builtin_service_baseline"),
                raw_alert_count: raw_count,
                subject: pivot_token.clone(),
                subject_mask_kind: pivot_mask_kind.clone(),
                reason_ko: format!(
                    "Windows/AD 내장 서비스·컴퓨터 계정({raw_count}건)의 단독 활동이며 자격 증명 탈취·로그 삭제·외부 IP 연관성이 없어 정상 운영 활동으로 분류했습니다."
                ),
                reason_en: format!(
                    "Isolated activity ({raw_count} events) by a built-in OS/AD service or machine account with no credential theft, log clearing, or external IP links."
                ),
            });
            (
                EpistemicStatus::OperationalOrBenign,
                Severity::Low,
                String::from("OS/AD 내장 서비스·머신 계정의 정상 운영 활동으로 분류했습니다."),
                String::from("Classified as routine built-in OS/AD service activity."),
            )
        } else if internal_recon_only || only_low {
            fp_refuted_alerts = fp_refuted_alerts.saturating_add(raw_count);
            refutations.push(RefutationRecord {
                refutation_id: format!("CLS-{:03}", refutations.len() + 1),
                category: if internal_recon_only {
                    String::from("internal_recon_or_healthcheck")
                } else {
                    String::from("isolated_low_noise")
                },
                raw_alert_count: raw_count,
                subject: pivot_token.clone(),
                subject_mask_kind: pivot_mask_kind.clone(),
                reason_ko: format!(
                    "실행·권한 상승·내부 확산 정황이 없는 단독 저위험/내부 점검 신호({raw_count}건)로 보안 침해 항목에서 분리했습니다."
                ),
                reason_en: format!(
                    "Isolated low-risk or internal diagnostic signal ({raw_count} events) with no execution, privilege escalation, or lateral movement."
                ),
            });
            (
                EpistemicStatus::OperationalOrBenign,
                Severity::Low,
                String::from("단일 저위험/내부 점검 신호로 다단계 공격이나 권한 상승 정황이 관측되지 않았습니다."),
                String::from("Isolated low-severity or internal recon signal without multi-stage or escalation corroboration."),
            )
        } else if has_fn_escalation
            || (verified_exec_cnt > 0
                && (max_sev == Severity::Critical
                    || stages.len() >= 2
                    || (touches_tier0 && domains.len() >= 2)))

        {
            urgent_review = true;
            (
                EpistemicStatus::SuspectedCompromise,
                if has_fn_escalation || max_sev == Severity::Critical || has_killchain || touches_tier0 {
                    Severity::Critical
                } else {
                    Severity::High
                },
                format!(
                    "실행·권한 효과 신호({verified_exec_cnt}건) 또는 교차 계층의 고위험 근거가 있습니다({}개 단계, 호스트 {}대). 원본 증거로 실제 침해 여부를 확인하세요.",
                    stages.len(),
                    hosts.len().max(1)
                ),
                format!(
                    "Execution/effect indicators ({verified_exec_cnt} hits) or high-risk cross-layer evidence warrant urgent review ({} stage(s), {} host(s)). Verify the actual incident against original evidence.",
                    stages.len(),
                    hosts.len().max(1)
                ),
            )
        } else {
            (
                EpistemicStatus::SuspectedCompromise,
                max_sev.max(Severity::Medium),
                format!(
                    "의심 징후 {raw_count}건이 관측됐습니다. 원본 로그와 추가 호스트·보안 로그를 대조해 관련성 및 실제 영향 여부를 확인하세요."
                ),
                format!(
                    "{raw_count} suspicious hit(s) observed. Compare original logs and corroborating host/security telemetry to verify relationships and impact."
                ),
            )
        };

        let risk_score = compute_episode_risk_score(
            epistemic_status,
            eff_sev,
            verified_exec_cnt,
            stages.len(),
            hosts.len(),
            touches_tier0,
            input.anti_forensics_detected,
        );

        let top_rule = rules.iter().next().cloned().unwrap_or_default();
        let top_spec = lookup_rule(&top_rule);
        let first_disp = min_ts
            .map(|t| unix_ms_to_offset_iso(t, input.tz_offset_min))
            .unwrap_or_else(|| String::from("unknown"));
        let last_disp = max_ts
            .map(|t| unix_ms_to_offset_iso(t, input.tz_offset_min))
            .unwrap_or_else(|| String::from("unknown"));

        let host_summary = if hosts.is_empty() {
            String::from("대상 서버")
        } else {
            hosts.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        };
        let chain_ko = format!(
            "{pivot_token} → {host_summary} ({raw_count}건 → 1개 인과 에피소드, {}개 단계)",
            stages.len()
        );
        let chain_en = format!(
            "{pivot_token} -> {host_summary} ({raw_count} raw hits -> 1 episode, {} stage(s))",
            stages.len()
        );
        let is_tier0_pivot = is_tier0_infra_account(&pivot_token, &dc_hosts);
        let (first_step_ko, first_step_en) = match epistemic_status {
            EpistemicStatus::ConfirmedIntrusion if is_tier0_pivot => (
                format!(
                    "[핵심 인프라 보호 주의] `{pivot_token}`은 DC/Exchange/시스템 계정으로 즉시 차단·비활성화 시 전사 장애가 발생합니다. 먼저 {host_summary}의 실행 프로세스·위임·백업 작업을 검증하고, 침해 확정 시 네트워크 세그먼트 격리 및 안전 암호 순환 절차를 수행하세요."
                ),
                format!(
                    "[Tier-0 Infra Guard] Do NOT blindly disable `{pivot_token}` (DC/Exchange/system account — causes outage). First verify active processes/delegation/backup jobs on {host_summary}, then apply segmented containment and safe credential rotation if compromise is confirmed."
                ),
            ),
            EpistemicStatus::ConfirmedIntrusion => (
                format!("즉시 {host_summary} 격리 점검 및 {pivot_token} 차단·계정 세션 무효화 후 포렌식 증거 보전"),
                format!("Immediately isolate/inspect {host_summary}, block {pivot_token}, revoke sessions, and preserve evidence"),
            ),
            EpistemicStatus::SuspectedCompromise if is_tier0_pivot => (
                format!(
                    "[핵심 인프라 검증] `{pivot_token}`을 비활성화하지 말고 {host_summary}의 원본 이벤트(프로세스명·AccessMask·GUID)·예약 작업·백업 이력과 대조하여 정상 운영 여부를 확인하세요."
                ),
                format!(
                    "[Tier-0 Verification] Keep `{pivot_token}` enabled while verifying raw ProcessName/AccessMask/GUID and scheduled/backup tasks on {host_summary}."
                ),
            ),
            EpistemicStatus::SuspectedCompromise => (
                format!("{host_summary}의 원본 이벤트/프로세스·방화벽 로그를 교차 확인하여 실제 실행 여부 판별"),
                format!("Corroborate against raw process/security/firewall logs on {host_summary} to confirm impact"),
            ),
            EpistemicStatus::DeflectedProbe => (
                format!("WAF/방화벽에서 반복 스캔 IP({pivot_token}) 차단 정책 확인 및 동일 URI에 대한 200 OK 응답 부재 재확인"),
                format!("Confirm WAF/firewall rate-limiting for {pivot_token} and verify no 200 OK responses occurred on probed paths"),
            ),
            EpistemicStatus::OperationalOrBenign => (
                String::from("정기 운영 패턴 또는 서비스 가용성 이슈 여부 확인 후 필요 시 Allowlist에 등록"),
                String::from("Verify scheduled operational/availability pattern and add to allowlist if authorized"),
            ),
        };

        // Capture up to 5 diverse raw-field evidence samples (prioritizing highest severity first)
        let mut ep_samples: Vec<crate::model::SampleEvidence> = Vec::new();
        let mut sorted_items: Vec<&ForensicFinding> = cluster.items.to_vec();
        sorted_items.sort_by_key(|a| std::cmp::Reverse(a.severity));
        for item in sorted_items {
            if ep_samples.len() >= 5 {
                break;
            }
            if let Some(se) = &item.sample_evidence {
                let dup = ep_samples.iter().any(|prev| {
                    prev.event_id == se.event_id
                        && prev.host == se.host
                        && prev.actor == se.actor
                        && prev.target_object == se.target_object
                        && prev.access_mask == se.access_mask
                        && prev.guid == se.guid
                        && prev.status_code == se.status_code
                });
                if !dup || ep_samples.is_empty() {
                    ep_samples.push(se.clone());
                }
            }
        }

        episodes.push(OntologyEpisode {
            episode_id: String::new(),
            epistemic_status,
            severity: eff_sev,
            risk_score,
            title_ko: format!("{} ({})", top_spec.title_ko, pivot_token),
            title_en: format!("{} ({})", top_spec.title_en, pivot_token),
            pivot_token,
            pivot_mask_kind,
            first_seen_display: first_disp,
            last_seen_display: last_disp,
            raw_alert_count: raw_count,
            affected_hosts: hosts.into_iter().collect(),
            involved_actors: actors.into_iter().collect(),
            source_ips: ips.into_iter().collect(),
            mitre_stages: stages.into_iter().collect(),
            rule_ids: rules.into_iter().collect(),
            causal_chain_ko: chain_ko,
            causal_chain_en: chain_en,
            verification_rationale_ko: rationale_ko,
            verification_rationale_en: rationale_en,
            recommended_first_step_ko: first_step_ko,
            recommended_first_step_en: first_step_en,
            sample_evidence: ep_samples,
        });
    }

    // Canonical host display names (prefer FQDN over NetBIOS shortname). Cross-layer episodes only
    // ever list hosts, actors, and IPs that tie to their own pivot, never unrelated global ones.
    let mut global_host_display: BTreeMap<String, String> = BTreeMap::new();
    for f in input.findings {
        if f.severity >= Severity::High && !is_deflected_http_finding(f) {
            if let Some(h) = clean_token(&f.host) {
                let c = graph::canonical_host_key(h);
                global_host_display
                    .entry(c)
                    .and_modify(|cur| {
                        if h.len() > cur.len() {
                            *cur = h.to_string();
                        }
                    })
                    .or_insert_with(|| h.to_string());
            }
        }
    }
    // Add episodes for cross-layer inferences that had no raw finding group yet
    for inf in &cross_layer_inferences {
        let already = episodes
            .iter()
            .any(|e| e.pivot_token.eq_ignore_ascii_case(&inf.pivot));
        if !already {
            // Collect hosts/timestamps from findings matching this inference's evidence layers.
            let layer_set: BTreeSet<&str> =
                inf.evidence_layers.iter().map(String::as_str).collect();
            let mut inf_hosts: BTreeMap<String, String> = BTreeMap::new();
            let mut inf_actors: BTreeSet<String> = BTreeSet::new();
            let mut inf_ips: BTreeSet<String> = BTreeSet::new();
            let mut inf_min_ts: Option<i64> = None;
            let mut inf_max_ts: Option<i64> = None;
            let mut inf_hits: u64 = 0;
            let mut inf_samples: Vec<crate::model::SampleEvidence> = Vec::new();
            for f in input.findings {
                let st = graph::stage_bucket_key(&f.rule_id, &f.mitre_id);
                if layer_set.contains(st)
                    && !is_deflected_http_finding(f)
                    && graph::finding_ties_to_pivot(f, &inf.pivot)
                {
                    if inf_samples.len() < 5 {
                        if let Some(se) = &f.sample_evidence {
                            inf_samples.push(se.clone());
                        }
                    }
                    inf_hits = inf_hits.saturating_add(1);
                    if let Some(h) = clean_token(&f.host) {
                        let c = graph::canonical_host_key(h);
                        let disp = global_host_display
                            .get(&c)
                            .cloned()
                            .unwrap_or_else(|| h.to_string());
                        inf_hosts.insert(c, disp);
                    }
                    if let Some(a) = clean_token(&f.actor) {
                        if !is_builtin_or_machine_account(a) {
                            inf_actors.insert(a.to_string());
                        }
                    }
                    if let Some(ip) = clean_token(&f.source_ip) {
                        inf_ips.insert(ip.to_string());
                    }
                    if f.timestamp_ms > 0 {
                        inf_min_ts = Some(inf_min_ts.map_or(f.timestamp_ms, |m| m.min(f.timestamp_ms)));
                        inf_max_ts = Some(inf_max_ts.map_or(f.timestamp_ms, |m| m.max(f.timestamp_ms)));
                    }
                }
            }
            let affected_hosts: Vec<String> = inf_hosts.into_values().take(6).collect();
            let involved_actors: Vec<String> = inf_actors.into_iter().take(6).collect();
            let source_ips: Vec<String> = inf_ips.into_iter().take(6).collect();
            let first_disp = inf_min_ts
                .map(|ts| unix_ms_to_offset_iso(ts, input.tz_offset_min))
                .unwrap_or_else(|| String::from("-"));
            let last_disp = inf_max_ts
                .map(|ts| unix_ms_to_offset_iso(ts, input.tz_offset_min))
                .unwrap_or_else(|| String::from("-"));
            let dedup_stages: Vec<String> = inf
                .evidence_layers
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let critical = inf.severity == Severity::Critical;
            urgent_review |= critical;

            episodes.push(OntologyEpisode {
                episode_id: String::new(),
                epistemic_status: EpistemicStatus::SuspectedCompromise,
                severity: inf.severity,
                risk_score: if critical { 88 } else { 62 },
                title_ko: inf.title_ko.clone(),
                title_en: inf.title_en.clone(),
                pivot_token: inf.pivot.clone(),
                pivot_mask_kind: inf.pivot_mask_kind.clone(),
                first_seen_display: first_disp,
                last_seen_display: last_disp,
                raw_alert_count: inf_hits,
                affected_hosts,
                involved_actors,
                source_ips,
                mitre_stages: dedup_stages,
                rule_ids: vec![inf.inference_id.clone()],
                causal_chain_ko: inf.reasoning_ko.clone(),
                causal_chain_en: inf.reasoning_en.clone(),
                verification_rationale_ko: String::from(
                    "서로 다른 로그 계층(웹·호스트·AD)에서 포착된 연관 신호를 종합 분석해 다단계 침해 위험으로 식별했습니다.",
                ),
                verification_rationale_en: String::from(
                    "Identified by correlating related signals across separate web, host, and Active Directory log layers.",
                ),
                recommended_first_step_ko: inf.recommended_action_ko.clone(),
                recommended_first_step_en: inf.recommended_action_en.clone(),
                sample_evidence: inf_samples,
            });
        }
    }

    episodes.sort_by(|a, b| {
        b.epistemic_status
            .cmp(&a.epistemic_status)
            .then_with(|| b.risk_score.cmp(&a.risk_score))
            .then_with(|| b.raw_alert_count.cmp(&a.raw_alert_count))
            .then_with(|| a.pivot_token.cmp(&b.pivot_token))
    });
    episodes.truncate(MAX_EPISODES);
    for (idx, ep) in episodes.iter_mut().enumerate() {
        ep.episode_id = format!("EP-{:02}", idx + 1);
    }

    let confirmed_cnt = episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::ConfirmedIntrusion)
        .count();
    let suspected_cnt = episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::SuspectedCompromise)
        .count();
    let deflected_cnt = episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::DeflectedProbe)
        .count();
    let noise_cnt = episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::OperationalOrBenign)
        .count();

    let raw_total = input.findings.len() as u64;
    let over_alert_reduction_pct = if raw_total == 0 {
        0.0
    } else {
        let ep_n = (episodes.len() as u64).min(raw_total);
        ((raw_total.saturating_sub(ep_n)) as f64 / raw_total as f64) * 100.0
    };

    // 4. Construct Ontology Graph (Nodes + Directed Causal Edges)
    let (nodes, edges) = build_ontology_graph(input, &dc_hosts, &episodes);

    // 5. Build 8-stage Kill-Chain Heatmap Metrics
    let stage_metrics = build_stage_metrics(input.findings);

    // 6. Overall Risk Score (0..100) & Calibrated Verdict
    let max_ep_risk = episodes.iter().map(|e| e.risk_score).max().unwrap_or(0);
    let overall_risk_score = if urgent_review {
        max_ep_risk
            .max(if input.anti_forensics_detected { 95 } else { 80 })
            .min(100)
    } else if suspected_cnt > 0 {
        max_ep_risk.clamp(45, 79)
    } else if deflected_cnt > 0 {
        max_ep_risk.clamp(15, 35)
    } else if !input.findings.is_empty() {
        max_ep_risk.min(20)
    } else {
        0
    };

    let calibrated_verdict = Some(calibrate_verdict(
        input.base_verdict,
        urgent_review,
        suspected_cnt,
        deflected_cnt,
        &cross_layer_inferences,
        input.anti_forensics_detected,
    ));

    // 7. Dependency-Ordered Actionable Remediation Plan (P0 -> P1 -> P2 -> P3)
    let priority_remediations = build_priority_remediations(
        input,
        &episodes,
        &cross_layer_inferences,
        confirmed_cnt,
        deflected_cnt,
    );

    let evidence_blind_spots = input
        .missing_log_requests
        .len()
        .saturating_add(input.detected_log_gaps.len());

    let quality_summary_ko = format!(
        "탐지 이벤트 {raw_total}건을 {}개 검토 항목으로 묶었습니다 (독립 확인 {confirmed_cnt}건 · 침해 의심 {suspected_cnt}건 · 차단·무영향 {deflected_cnt}건 · 일반 운영 {noise_cnt}건 · 로그 점검 범위 {telemetry_completeness_pct}%).",
        episodes.len(),
    );
    let quality_summary_en = format!(
        "Grouped {raw_total} detection event(s) into {} review episodes ({confirmed_cnt} independently confirmed, {suspected_cnt} suspected, {deflected_cnt} blocked with no impact, {noise_cnt} operational; {telemetry_completeness_pct}% log coverage).",
        episodes.len(),
    );

    let pre_ransomware_stages: Vec<String> = assess_pre_ransomware_stages(input.findings)
        .into_iter()
        .map(|(k, ko, en, rules)| format!("{k}|{ko}|{en}|{}", rules.join(",")))
        .collect();

    OntologyInferenceReport {
        overall_risk_score,
        calibrated_verdict,
        raw_alerts_evaluated: raw_total,
        deduplicated_episode_count: episodes.len(),
        confirmed_intrusion_episodes: confirmed_cnt,
        suspected_compromise_episodes: suspected_cnt,
        deflected_probe_episodes: deflected_cnt,
        operational_noise_episodes: noise_cnt,
        over_alert_reduction_pct,
        fp_refuted_alerts,
        fn_recovered_inferences: cross_layer_inferences.len(),
        evidence_blind_spots,
        telemetry_completeness_pct,
        telemetry_pillars,
        pre_ransomware_stages,
        quality_summary_ko,
        quality_summary_en,
        stage_metrics,
        nodes,
        edges,
        episodes,
        cross_layer_inferences,
        refutations,
        priority_remediations,
    }
}

fn select_causal_pivot(f: &ForensicFinding) -> (String, String, String, u8) {
    if let Some(ip) = clean_token(&f.source_ip) {
        if !is_private_or_loopback_ip(ip) {
            return (format!("ip:{ip}"), ip.to_string(), String::from("IP"), 0);
        }
    }
    if let Some(actor) = clean_token(&f.actor) {
        return (
            format!("user:{}", actor.to_ascii_lowercase()),
            actor.to_string(),
            String::from("USER"),
            1,
        );
    }
    if let Some(ip) = clean_token(&f.source_ip) {
        return (format!("ip:{ip}"), ip.to_string(), String::from("IP"), 2);
    }
    let host = clean_token(&f.host).unwrap_or("unknown-host");
    (
        format!("host:{}", host.to_ascii_lowercase()),
        host.to_string(),
        String::from("HOST"),
        3,
    )
}

fn compute_episode_risk_score(
    status: EpistemicStatus,
    sev: Severity,
    verified_exec_cnt: u64,
    stage_count: usize,
    host_count: usize,
    touches_tier0: bool,
    anti_forensics: bool,
) -> u32 {
    match status {
        EpistemicStatus::OperationalOrBenign => 10,
        EpistemicStatus::DeflectedProbe => {
            let base = if sev >= Severity::Medium { 24 } else { 15 };
            (base + (stage_count.min(2) as u32 * 4)).min(35)
        }
        EpistemicStatus::SuspectedCompromise => {
            let base = match sev {
                Severity::Critical => 70,
                Severity::High => 58,
                Severity::Medium => 44,
                Severity::Low => 28,
            };
            let bonus = (stage_count.min(3) as u32 * 5)
                + if touches_tier0 { 10 } else { 0 }
                + if host_count >= 2 { 6 } else { 0 };
            (base + bonus).min(84)
        }
        EpistemicStatus::ConfirmedIntrusion => {
            let exec_score = if verified_exec_cnt > 0 { 35 } else { 22 };
            let asset_score = if touches_tier0 { 20 } else { 12 };
            let depth_score = (stage_count.min(4) as u32) * 5;
            let blast_score = ((host_count.clamp(1, 5) as u32) * 3).min(15);
            let anti_score = if anti_forensics { 10 } else { 0 };
            let sev_floor = if sev == Severity::Critical { 82 } else { 68 };
            (exec_score + asset_score + depth_score + blast_score + anti_score)
                .max(sev_floor)
                .min(100)
        }
    }
}

fn calibrate_verdict(
    base: BreachVerdict,
    urgent_review: bool,
    suspected_cnt: usize,
    deflected_cnt: usize,
    cross_layer: &[CrossLayerInference],
    anti_forensics: bool,
) -> BreachVerdict {
    if urgent_review || cross_layer.iter().any(|c| c.severity == Severity::Critical) {
        return BreachVerdict::LikelyCompromised;
    }
    // A log clear or audit-policy change is serious but is not by itself proof of compromise.
    if anti_forensics {
        return base.max_risk(BreachVerdict::HighRiskIndicators).min_unconfirmed_risk();
    }
    if suspected_cnt > 0 || cross_layer.iter().any(|c| c.severity == Severity::High) {
        return match base {
            BreachVerdict::LikelyCompromised => BreachVerdict::HighRiskIndicators,
            other => other.max_risk(BreachVerdict::HighRiskIndicators),
        };
    }
    if deflected_cnt > 0 {
        return BreachVerdict::SuspiciousActivity;
    }
    BreachVerdict::NoMajorIndicators
}

trait VerdictRank {
    fn max_risk(self, other: Self) -> Self;
    fn min_unconfirmed_risk(self) -> Self;
}

impl VerdictRank for BreachVerdict {
    fn min_unconfirmed_risk(self) -> Self {
        if self == Self::LikelyCompromised { Self::HighRiskIndicators } else { self }
    }
    fn max_risk(self, other: Self) -> Self {
        let rank = |v: BreachVerdict| match v {
            BreachVerdict::NoMajorIndicators => 0,
            BreachVerdict::InsufficientEvidence => 1,
            BreachVerdict::SuspiciousActivity => 1,
            BreachVerdict::HighRiskIndicators => 2,
            BreachVerdict::LikelyCompromised => 3,
        };
        if rank(self) >= rank(other) {
            self
        } else {
            other
        }
    }
}

#[cfg(test)]
mod hardening_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ontology_isolated_anti_forensics_needs_independent_confirmation() {
        assert_eq!(calibrate_verdict(BreachVerdict::LikelyCompromised, false, 1, 0, &[], true), BreachVerdict::HighRiskIndicators);
        assert_eq!(calibrate_verdict(BreachVerdict::HighRiskIndicators, true, 1, 0, &[], true), BreachVerdict::LikelyCompromised);
        assert_eq!(calibrate_verdict(BreachVerdict::HighRiskIndicators, false, 1, 0, &[], false), BreachVerdict::HighRiskIndicators);
    }
    use crate::model::AdAccessPatternRow;

    struct SampleSpec<'a> {
        ts: i64,
        sev: Severity,
        domain: LogDomain,
        rule_id: &'a str,
        mitre_id: &'a str,
        host: &'a str,
        actor: &'a str,
        source_ip: &'a str,
        outcome: &'a str,
    }

    fn sample_finding(s: SampleSpec<'_>) -> ForensicFinding {
        ForensicFinding {
            timestamp_ms: s.ts,
            timestamp_utc: String::from("2026-12-15T01:00:00Z"),
            severity: s.sev,
            domain: s.domain,
            rule_id: s.rule_id.to_string(),
            mitre_id: s.mitre_id.to_string(),
            mitre_tactic: String::from("Initial Access"),
            host: s.host.to_string(),
            event_or_status: String::from("Event"),
            actor: s.actor.to_string(),
            target_account: String::new(),
            source_ip: s.source_ip.to_string(),
            source_host: String::new(),
            proxy_ip: String::new(),
            method: String::new(),
            outcome: s.outcome.to_string(),
            target: String::from("/"),
            evidence_summary_en: String::new(),
            evidence_summary_ko: String::new(),
            source_file: String::from("sample.log"),
            source_pointer: String::from("line 1"),
            sample_evidence: None,
        }
    }

    #[test]
    fn deflected_http_probes_are_refuted_and_never_declared_compromised() {
        let findings: Vec<ForensicFinding> = (0..8)
            .map(|i| {
                let mut f = sample_finding(SampleSpec {
                    ts: 1_765_800_000_000 + i * 1000,
                    sev: Severity::Medium,
                    domain: LogDomain::IisW3c,
                    rule_id: "OWASP-CRS-942100",
                    mitre_id: "T1190",
                    host: "198.51.100.20",
                    actor: "",
                    source_ip: "203.0.113.40",
                    outcome: "Redirected / Unconfirmed (HTTP 302)",
                });
                f.event_or_status = String::from("HTTP 302");
                f.target = String::from("/catalog/Default.aspx?itemId=10'");
                f
            })
            .collect();
        let ad = AdOperationalStats::default();
        let web = WebOperationalStats::default();
        let err = HttpErrStats::default();
        let onto = run_ontology_inference(&OntologyInput {
            findings: &findings,
            kill_chains: &[],
            geo_anomalies: &[],
            behavioral_anomalies: &[],
            missing_log_requests: &[],
            file_coverage: &[],
            detected_log_gaps: &[],
            ad_stats: &ad,
            web_stats: &web,
            httperr_stats: &err,
            anti_forensics_detected: false,
            tz_offset_min: 540,
            base_verdict: BreachVerdict::SuspiciousActivity,
        });

        assert_eq!(onto.confirmed_intrusion_episodes, 0);
        assert_eq!(onto.deflected_probe_episodes, 1);
        assert_eq!(onto.fp_refuted_alerts, 8);
        assert!(onto.over_alert_reduction_pct > 80.0);
        assert_eq!(onto.calibrated_verdict, Some(BreachVerdict::SuspiciousActivity));
        assert!(onto.priority_remediations.iter().any(|p| p.priority == "P2"));
    }

    #[test]
    fn probe_followed_by_http_success_warrants_urgent_verification() {
        let mut f1 = sample_finding(SampleSpec {
            ts: 1_765_800_000_000,
            sev: Severity::Medium,
            domain: LogDomain::IisW3c,
            rule_id: "OWASP-CRS-942100",
            mitre_id: "T1190",
            host: "WEB-01",
            actor: "",
            source_ip: "203.0.113.99",
            outcome: "Redirected / Unconfirmed (HTTP 302)",
        });
        f1.event_or_status = String::from("HTTP 302");
        let mut f2 = sample_finding(SampleSpec {
            ts: 1_765_800_060_000,
            sev: Severity::High,
            domain: LogDomain::IisW3c,
            rule_id: "EXCH-WEBSHELL-004",
            mitre_id: "T1505.003",
            host: "WEB-01",
            actor: "",
            source_ip: "203.0.113.99",
            outcome: "Success (HTTP 200)",
        });
        f2.event_or_status = String::from("HTTP 200");
        let findings = vec![f1, f2];
        let ad = AdOperationalStats::default();
        let web = WebOperationalStats::default();
        let err = HttpErrStats::default();
        let onto = run_ontology_inference(&OntologyInput {
            findings: &findings,
            kill_chains: &[],
            geo_anomalies: &[],
            behavioral_anomalies: &[],
            missing_log_requests: &[],
            file_coverage: &[],
            detected_log_gaps: &[],
            ad_stats: &ad,
            web_stats: &web,
            httperr_stats: &err,
            anti_forensics_detected: false,
            tz_offset_min: 540,
            base_verdict: BreachVerdict::HighRiskIndicators,
        });

        assert!(onto.cross_layer_inferences.iter().any(|c| c.inference_id == "CHAIN-001"));
        assert_eq!(onto.confirmed_intrusion_episodes, 0);
        assert_eq!(onto.calibrated_verdict, Some(BreachVerdict::LikelyCompromised));
        assert!(onto.priority_remediations.iter().all(|p| p.priority != "P0"));
        assert!(onto.priority_remediations.iter().any(|p| {
            p.priority == "P1" && p.sla_en == "Urgent Verification (Within 15 min)"
        }));
    }

    #[test]
    fn union_find_stitches_external_ip_and_internal_lateral_actor_into_one_campaign() {
        let findings = vec![
            sample_finding(SampleSpec {
                ts: 1_765_800_000_000,
                sev: Severity::High,
                domain: LogDomain::ExchangeServer,
                rule_id: "EXCH-PROXY-001",
                mitre_id: "T1190",
                host: "EXCH-01",
                actor: "svc_backup",
                source_ip: "198.51.100.77",
                outcome: "Success (HTTP 200)",
            }),
            sample_finding(SampleSpec {
                ts: 1_765_800_120_000,
                sev: Severity::Critical,
                domain: LogDomain::ActiveDirectory,
                rule_id: "AD-DCSYNC-001",
                mitre_id: "T1003.006",
                host: "DC-01",
                actor: "svc_backup",
                source_ip: "10.0.1.25",
                outcome: "Success",
            }),
        ];
        let ad = AdOperationalStats::default();
        let web = WebOperationalStats::default();
        let err = HttpErrStats::default();
        let onto = run_ontology_inference(&OntologyInput {
            findings: &findings,
            kill_chains: &[],
            geo_anomalies: &[],
            behavioral_anomalies: &[],
            missing_log_requests: &[],
            file_coverage: &[],
            detected_log_gaps: &[],
            ad_stats: &ad,
            web_stats: &web,
            httperr_stats: &err,
            anti_forensics_detected: false,
            tz_offset_min: 540,
            base_verdict: BreachVerdict::LikelyCompromised,
        });

        let stitched = onto.episodes.iter().find(|e| e.pivot_token == "198.51.100.77");
        assert!(
            stitched.is_some(),
            "stitched episode should retain highest-priority external IP pivot"
        );
        if let Some(stitched) = stitched {
            assert_eq!(stitched.raw_alert_count, 2);
            assert!(stitched.affected_hosts.iter().any(|h| h == "EXCH-01"));
            assert!(stitched.affected_hosts.iter().any(|h| h == "DC-01"));
            assert_eq!(stitched.epistemic_status, EpistemicStatus::SuspectedCompromise);
        }
        assert_eq!(onto.calibrated_verdict, Some(BreachVerdict::LikelyCompromised));
    }

    #[test]
    fn httperr_operational_5xx_is_refuted_as_noise_and_password_spray_is_recovered() {
        let mut op_err = sample_finding(SampleSpec {
            ts: 1_765_800_000_000,
            sev: Severity::Medium,
            domain: LogDomain::HttpErr,
            rule_id: "HTTPERR-QUEUE-001",
            mitre_id: "T1499",
            host: "WEB-01",
            actor: "",
            source_ip: "10.0.0.15",
            outcome: "Server Error (HTTP 503)",
        });
        op_err.event_or_status = String::from("HTTP 503");

        let mut ad = AdOperationalStats::default();
        for acct in ["alice", "bob", "charlie"] {
            ad.dc_access_matrix.push(AdAccessPatternRow {
                source_ip: String::from("203.0.113.55"),
                actor: acct.to_string(),
                target_server: String::from("DC-01"),
                is_dc_target: true,
                success_count: 0,
                failure_count: 2,
                privileged_4672_count: 0,
                ..AdAccessPatternRow::default()
            });
        }
        let web = WebOperationalStats::default();
        let err = HttpErrStats::default();
        let onto = run_ontology_inference(&OntologyInput {
            findings: &[op_err],
            kill_chains: &[],
            geo_anomalies: &[],
            behavioral_anomalies: &[],
            missing_log_requests: &[],
            file_coverage: &[],
            detected_log_gaps: &[],
            ad_stats: &ad,
            web_stats: &web,
            httperr_stats: &err,
            anti_forensics_detected: false,
            tz_offset_min: 540,
            base_verdict: BreachVerdict::NoMajorIndicators,
        });

        assert!(onto.refutations.iter().any(|r| r.category == "isolated_operational_availability"));
        assert!(onto.cross_layer_inferences.iter().any(|c| c.inference_id == "CHAIN-009"));
        assert_eq!(onto.telemetry_pillars.len(), 6);
    }
}
