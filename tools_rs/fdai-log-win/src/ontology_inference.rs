//! Ontology-Grounded Causal Inference Engine for `fdai-log-win`.
//!
//! Moves beyond isolated regex/signature hits by constructing a typed Security Operations
//! Ontology Graph (Entities + Time-Bounded Causal Relations + Effect Verification) across
//! Web/IIS, HTTPERR, Exchange, Windows Security/Sysmon, Active Directory, GeoIP, and
//! Behavioral signals to systematically minimize:
//! 1. **False Positives (오탐)** — Semantic refutation of deflected HTTP 3xx/4xx probes,
//!    same-subnet internal service/SOAP calls, and uncorroborated operational noise.
//! 2. **False Negatives (미탐)** — Cross-layer causal synthesis recovering low-and-slow
//!    credential spray -> logon -> privilege escalation chains, probe-to-200-OK escalations,
//!    multi-host lateral spread, anti-forensics + weak-signal combinations, and stealth C2.
//! 3. **Over-Alerting (과탐)** — Causal Attack Episode clustering that collapses repetitive
//!    scanner bursts into deduplicated episodes with composite 0..100 risk scores and
//!    dependency-ordered P0..P3 remediation playbooks.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::detectors::killchain::killchain_stage_for_rule;
use crate::model::{
    AdOperationalStats, BehavioralAnomalyRow, BreachVerdict, FileCoverageEntry, ForensicFinding,
    GeoAnomalyRow, HttpErrStats, KillChainMatch, LogDomain, MissingLogRequest, Severity,
    WebOperationalStats, is_private_or_loopback_ip,
};
use crate::rules_catalog::lookup_rule;
use crate::time_util::unix_ms_to_offset_iso;

const MAX_GRAPH_NODES: usize = 36;
const MAX_GRAPH_EDGES: usize = 64;
const MAX_EPISODES: usize = 20;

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
    ConfirmedIntrusion,
}

impl EpistemicStatus {
    #[must_use]
    pub const fn label_ko(self) -> &'static str {
        match self {
            Self::ConfirmedIntrusion => "확정 침해 징후 (효과 검증됨)",
            Self::SuspectedCompromise => "침해 의심 (교차 검증 필요)",
            Self::DeflectedProbe => "차단/리다이렉트된 외부 시도 (무영향)",
            Self::OperationalOrBenign => "운영 노이즈 / 정상 패턴",
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::ConfirmedIntrusion => "Confirmed Intrusion (Effect Verified)",
            Self::SuspectedCompromise => "Suspected Compromise (Verify)",
            Self::DeflectedProbe => "Deflected External Probe (No Impact)",
            Self::OperationalOrBenign => "Operational / Benign Pattern",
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
    /// `"PROBED_BLOCKED"` | `"EXPLOITED"` | `"AUTHENTICATED"` | `"ESCALATED"` | `"LATERAL"` | `"IMPAIRED_LOG"`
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

fn clean_token(s: &str) -> Option<&str> {
    let t = s.trim();
    if t.is_empty() || t == "-" || t == "*" {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "unknown" | "n/a" | "none" | "null" | "anonymous logon" | "localhost" | "127.0.0.1" | "::1"
    ) {
        return None;
    }
    Some(t)
}

fn infer_asset_kind(host: &str, dc_hosts: &BTreeSet<String>, domains: &BTreeSet<LogDomain>) -> OntologyNodeKind {
    let lower = host.to_ascii_lowercase();
    if dc_hosts.contains(&lower)
        || lower.starts_with("dc")
        || lower.contains("-dc")
        || lower.contains("ad-dc")
        || domains.contains(&LogDomain::ActiveDirectory)
    {
        return OntologyNodeKind::DomainController;
    }
    if lower.contains("exch")
        || lower.contains("mail")
        || lower.contains("owa")
        || domains.contains(&LogDomain::ExchangeServer)
    {
        return OntologyNodeKind::ExchangeServer;
    }
    OntologyNodeKind::ServerAsset
}

fn is_deflected_http_finding(f: &ForensicFinding) -> bool {
    let is_web_domain = matches!(f.domain, LogDomain::IisW3c | LogDomain::HttpErr);
    if !is_web_domain {
        return false;
    }
    let outcome_l = f.outcome.to_ascii_lowercase();
    let status_l = f.event_or_status.to_ascii_lowercase();
    if outcome_l.contains("redirected")
        || outcome_l.contains("blocked")
        || outcome_l.contains("denied")
        || outcome_l.contains("not found")
    {
        return true;
    }
    if let Some(code) = status_l
        .strip_prefix("http ")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse::<u16>().ok())
    {
        return (300..500).contains(&code);
    }
    false
}

fn is_confirmed_execution_or_effect(f: &ForensicFinding) -> bool {
    if is_deflected_http_finding(f) {
        return false;
    }
    let outcome_l = f.outcome.to_ascii_lowercase();
    if outcome_l.contains("success (http 2") || outcome_l.contains("server error (http 5") {
        return true;
    }
    // Strong non-web forensic execution, credential theft, persistence, or anti-forensics indicators
    matches!(
        f.domain,
        LogDomain::WindowsEvent
            | LogDomain::ActiveDirectory
            | LogDomain::ExchangeServer
            | LogDomain::LinuxSystem
            | LogDomain::DatabaseAudit
            | LogDomain::VirtualizationBackup
    ) && f.severity >= Severity::High
}

fn stage_bucket_key(rule_id: &str, mitre_id: &str) -> &'static str {
    let (_ord, st, _) = killchain_stage_for_rule(rule_id);
    if !st.is_empty() && st != "Other" {
        let low = st.to_ascii_lowercase();
        if low.contains("recon") || low.contains("discovery") {
            return "recon";
        }
        if low.contains("initial") || low.contains("exploit") || low.contains("access") {
            return "initial_access";
        }
        if low.contains("exec") || low.contains("webshell") {
            return "execution";
        }
        if low.contains("persist") {
            return "persistence";
        }
        if low.contains("priv") || low.contains("cred") {
            return "priv_cred";
        }
        if low.contains("lateral") {
            return "lateral";
        }
        if low.contains("evasion") || low.contains("anti") {
            return "evasion";
        }
        if low.contains("exfil") || low.contains("impact") || low.contains("c2") {
            return "exfil_impact";
        }
    }
    let m = mitre_id.to_ascii_uppercase();
    if m.starts_with("T159") || m.starts_with("T1046") || m.starts_with("T1087") {
        "recon"
    } else if m.starts_with("T1190") || m.starts_with("T1110") || m.starts_with("T1078") {
        "initial_access"
    } else if m.starts_with("T1059") || m.starts_with("T1505") {
        "execution"
    } else if m.starts_with("T1053") || m.starts_with("T1543") || m.starts_with("T1547") {
        "persistence"
    } else if m.starts_with("T1003") || m.starts_with("T1558") || m.starts_with("T1484") || m.starts_with("T1649") {
        "priv_cred"
    } else if m.starts_with("T1021") || m.starts_with("T1550") {
        "lateral"
    } else if m.starts_with("T1070") || m.starts_with("T1562") {
        "evasion"
    } else {
        "exfil_impact"
    }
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

    // 1. Cross-Layer False-Negative (FN) Synthesis
    let cross_layer_inferences = synthesize_cross_layer_inferences(input, &dc_hosts);

    // 2. Group raw findings by causal pivot (External IP > Compromised Account > Internal IP > Host)
    let mut pivot_groups: BTreeMap<String, (String, String, Vec<&ForensicFinding>)> = BTreeMap::new();
    for f in input.findings {
        let (key, token, mask_kind) = select_causal_pivot(f);
        pivot_groups
            .entry(key)
            .or_insert_with(|| (token, mask_kind, Vec::new()))
            .2
            .push(f);
    }

    let kc_pivots: BTreeSet<String> = input
        .kill_chains
        .iter()
        .map(|k| k.pivot_value.trim().to_ascii_lowercase())
        .collect();
    let fn_pivots: BTreeSet<String> = cross_layer_inferences
        .iter()
        .map(|x| x.pivot.trim().to_ascii_lowercase())
        .collect();

    let mut episodes: Vec<OntologyEpisode> = Vec::new();
    let mut refutations: Vec<RefutationRecord> = Vec::new();
    let mut fp_refuted_alerts = 0u64;

    for (_key, (pivot_token, pivot_mask_kind, mut items)) in pivot_groups {
        items.sort_by_key(|f| f.timestamp_ms);
        let raw_count = items.len() as u64;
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
        let mut verified_exec_cnt = 0u64;
        let mut touches_tier0 = false;

        for f in &items {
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
            if let Some(h) = clean_token(&f.host) {
                hosts.insert(h.to_string());
                let kind = infer_asset_kind(h, &dc_hosts, &domains);
                if matches!(kind, OntologyNodeKind::DomainController | OntologyNodeKind::ExchangeServer) {
                    touches_tier0 = true;
                }
            }
            if let Some(a) = clean_token(&f.actor) {
                actors.insert(a.to_string());
            }
            if let Some(ip) = clean_token(&f.source_ip) {
                ips.insert(ip.to_string());
            }
            if is_deflected_http_finding(f) {
                deflected_cnt += 1;
            }
            if is_confirmed_execution_or_effect(f) {
                verified_exec_cnt += 1;
            }
        }

        let pivot_l = pivot_token.to_ascii_lowercase();
        let has_killchain = kc_pivots.contains(&pivot_l);
        let has_fn_escalation = fn_pivots.contains(&pivot_l);
        let all_deflected = deflected_cnt == raw_count && !has_killchain && !has_fn_escalation;
        let only_low = max_sev == Severity::Low && !has_killchain && !has_fn_escalation;

        // Epistemic classification via ontology rules
        let (epistemic_status, eff_sev, rationale_ko, rationale_en) = if all_deflected {
            fp_refuted_alerts = fp_refuted_alerts.saturating_add(raw_count);
            refutations.push(RefutationRecord {
                refutation_id: format!("REF-{:03}", refutations.len() + 1),
                category: String::from("deflected_external_probe"),
                raw_alert_count: raw_count,
                subject: pivot_token.clone(),
                subject_mask_kind: pivot_mask_kind.clone(),
                reason_ko: format!(
                    "모든 요청({raw_count}건)이 HTTP 3xx/4xx로 리다이렉트·차단되었으며, 동일 출발지의 2xx 실행 성공·내부 인증·권한 상승 인과 간선이 없어 침해 확정에서 제외했습니다."
                ),
                reason_en: format!(
                    "All {raw_count} hit(s) received HTTP 3xx/4xx responses with zero corroborating 2xx execution, logon, or privilege-escalation edges; downgraded from compromise to deflected probe."
                ),
            });
            (
                EpistemicStatus::DeflectedProbe,
                if max_sev >= Severity::Medium { Severity::Medium } else { Severity::Low },
                format!(
                    "외부 공격 시도 {raw_count}건이 모두 HTTP 3xx/4xx로 차단·리다이렉트되어 실제 실행 효과가 확인되지 않았습니다 (오탐·과탐 억제 적용)."
                ),
                format!(
                    "All {raw_count} external attempt(s) were deflected with HTTP 3xx/4xx and show no execution or internal pivot effect."
                ),
            )
        } else if only_low {
            fp_refuted_alerts = fp_refuted_alerts.saturating_add(raw_count);
            (
                EpistemicStatus::OperationalOrBenign,
                Severity::Low,
                String::from("단일 저위험 신호로 다단계 연쇄나 권한 상승 인과 관계가 관측되지 않았습니다."),
                String::from("Isolated low-severity signal without multi-stage or privilege-escalation corroboration."),
            )
        } else if has_killchain
            || has_fn_escalation
            || (verified_exec_cnt > 0 && (max_sev == Severity::Critical || stages.len() >= 2 || touches_tier0))
            || (input.anti_forensics_detected && max_sev >= Severity::High)
        {
            (
                EpistemicStatus::ConfirmedIntrusion,
                if max_sev == Severity::Critical || has_killchain || touches_tier0 {
                    Severity::Critical
                } else {
                    Severity::High
                },
                format!(
                    "실행/권한 효과({verified_exec_cnt}건) 또는 다단계 킬체인·교차 계층 인과 관계({}개 단계, 대상 호스트 {}대)가 확인되어 즉시 대응이 필요한 침해 징후로 판정했습니다.",
                    stages.len(),
                    hosts.len().max(1)
                ),
                format!(
                    "Verified execution/effect ({verified_exec_cnt} hits) or multi-stage cross-layer causality ({} stage(s), {} host(s)) confirms high-priority intrusion risk.",
                    stages.len(),
                    hosts.len().max(1)
                ),
            )
        } else {
            (
                EpistemicStatus::SuspectedCompromise,
                max_sev.max(Severity::Medium),
                format!(
                    "{raw_count}건의 의심 징후가 관측되었으나 단일 로그 계층 기반이므로 원본 로그 및 추가 호스트/보안 로그 교차 검증이 필요합니다."
                ),
                format!(
                    "{raw_count} suspicious hit(s) observed in a single log layer; cross-check against raw logs and corroborating host/security telemetry."
                ),
            )
        };

        // Composite 0..100 risk score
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
            "{pivot_token} → {host_summary} ({}건 → 1개 인과 에피소드, {}개 단계)",
            raw_count,
            stages.len()
        );
        let chain_en = format!(
            "{pivot_token} -> {host_summary} ({raw_count} raw hits -> 1 episode, {} stage(s))",
            stages.len()
        );
        let (first_step_ko, first_step_en) = match epistemic_status {
            EpistemicStatus::ConfirmedIntrusion => (
                format!("즉시 {host_summary} 격리 점검 및 {pivot_token} 차단·계정 세션 무효화 후 포렌식 증거 보전"),
                format!("Immediately isolate/inspect {host_summary}, block {pivot_token}, revoke sessions, and preserve evidence"),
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
                String::from("정기 운영 패턴 여부 확인 후 필요 시 Allowlist에 등록"),
                String::from("Verify scheduled operational pattern and add to allowlist if authorized"),
            ),
        };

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
        });
    }

    // Add episodes for cross-layer FN inferences that had no raw finding group yet
    for inf in &cross_layer_inferences {
        let already = episodes
            .iter()
            .any(|e| e.pivot_token.eq_ignore_ascii_case(&inf.pivot));
        if !already {
            episodes.push(OntologyEpisode {
                episode_id: String::new(),
                epistemic_status: EpistemicStatus::ConfirmedIntrusion,
                severity: inf.severity,
                risk_score: if inf.severity == Severity::Critical { 92 } else { 78 },
                title_ko: inf.title_ko.clone(),
                title_en: inf.title_en.clone(),
                pivot_token: inf.pivot.clone(),
                pivot_mask_kind: inf.pivot_mask_kind.clone(),
                first_seen_display: String::from("cross-layer"),
                last_seen_display: String::from("cross-layer"),
                raw_alert_count: 1,
                affected_hosts: Vec::new(),
                involved_actors: Vec::new(),
                source_ips: Vec::new(),
                mitre_stages: inf.evidence_layers.clone(),
                rule_ids: vec![inf.inference_id.clone()],
                causal_chain_ko: inf.reasoning_ko.clone(),
                causal_chain_en: inf.reasoning_en.clone(),
                verification_rationale_ko: String::from("단일 규칙 임계치 미만 신호를 다중 로그 온톨로지 교차 추론으로 미탐 복구했습니다."),
                verification_rationale_en: String::from("Recovered potential false negative by synthesizing sub-threshold signals across multiple log layers."),
                recommended_first_step_ko: inf.recommended_action_ko.clone(),
                recommended_first_step_en: inf.recommended_action_en.clone(),
            });
        }
    }

    // Sort episodes by risk_score desc, epistemic status desc, raw_alert_count desc
    episodes.sort_by(|a, b| {
        b.risk_score
            .cmp(&a.risk_score)
            .then_with(|| b.epistemic_status.cmp(&a.epistemic_status))
            .then_with(|| b.raw_alert_count.cmp(&a.raw_alert_count))
    });
    episodes.truncate(MAX_EPISODES);
    for (idx, ep) in episodes.iter_mut().enumerate() {
        ep.episode_id = format!("EP-{:03}", idx + 1);
    }

    // 3. Build Ontology Graph (Nodes + Causal Edges) for SVG Visualization & Inspection
    let (nodes, edges) = build_ontology_graph(input, &dc_hosts, &episodes);

    // 4. Build Kill-Chain Stage Metrics
    let stage_metrics = build_stage_metrics(input.findings);

    // 5. Compute Overall Risk Score & Epistemic Quality Metrics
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

    let overall_risk_score = episodes
        .first()
        .map(|e| e.risk_score)
        .unwrap_or_else(|| if input.anti_forensics_detected { 85 } else { 0 });

    let raw_total = input.findings.len() as u64;
    let over_alert_reduction_pct = if raw_total > 0 && episodes.len() < raw_total as usize {
        ((raw_total as f64 - episodes.len() as f64) * 100.0) / (raw_total as f64)
    } else {
        0.0
    };

    let calibrated_verdict = Some(calibrate_verdict(
        input.base_verdict,
        confirmed_cnt,
        suspected_cnt,
        deflected_cnt,
        &cross_layer_inferences,
        input.anti_forensics_detected,
    ));

    // 6. Build Dependency-Ordered Remediation Playbook (P0 -> P1 -> P2 -> P3)
    let priority_remediations = build_priority_remediations(
        input,
        &episodes,
        &cross_layer_inferences,
        confirmed_cnt,
        deflected_cnt,
    );

    let evidence_blind_spots = input.missing_log_requests.len() + input.detected_log_gaps.len();
    let quality_summary_ko = format!(
        "원본 경보 {}건을 온톨로지 인과 그래프({}개 엔티티 · {}개 관계)로 분석해 {}개 공격 에피소드로 압축(과탐 {:.1}% 억제)했습니다. 차단·무영향 오탐 {}건을 분리했고, 교차 계층 미탐 추론 {}건을 검증했습니다. (증거 공백/추가 로그 요청 {}건)",
        raw_total,
        nodes.len(),
        edges.len(),
        episodes.len(),
        over_alert_reduction_pct,
        fp_refuted_alerts,
        cross_layer_inferences.len(),
        evidence_blind_spots
    );
    let quality_summary_en = format!(
        "Evaluated {} raw alert(s) across an ontology graph ({} entities, {} causal edges), collapsing them into {} episode(s) ({:.1}% over-alert reduction), refuting {} deflected/noise hit(s), and synthesizing {} cross-layer FN inference(s) ({} evidence gap(s)).",
        raw_total,
        nodes.len(),
        edges.len(),
        episodes.len(),
        over_alert_reduction_pct,
        fp_refuted_alerts,
        cross_layer_inferences.len(),
        evidence_blind_spots
    );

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

fn select_causal_pivot(f: &ForensicFinding) -> (String, String, String) {
    if let Some(ip) = clean_token(&f.source_ip) {
        if !is_private_or_loopback_ip(ip) {
            return (format!("ip:{ip}"), ip.to_string(), String::from("IP"));
        }
    }
    if let Some(actor) = clean_token(&f.actor) {
        return (
            format!("user:{}", actor.to_ascii_lowercase()),
            actor.to_string(),
            String::from("USER"),
        );
    }
    if let Some(ip) = clean_token(&f.source_ip) {
        return (format!("ip:{ip}"), ip.to_string(), String::from("IP"));
    }
    let host = clean_token(&f.host).unwrap_or("unknown-host");
    (
        format!("host:{}", host.to_ascii_lowercase()),
        host.to_string(),
        String::from("HOST"),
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
            // Deflected external probes stay capped in low-moderate watch band (18..35)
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
    confirmed_cnt: usize,
    suspected_cnt: usize,
    deflected_cnt: usize,
    cross_layer: &[CrossLayerInference],
    anti_forensics: bool,
) -> BreachVerdict {
    if confirmed_cnt > 0
        || anti_forensics
        || cross_layer.iter().any(|c| c.severity == Severity::Critical)
    {
        return BreachVerdict::LikelyCompromised;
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
}

impl VerdictRank for BreachVerdict {
    fn max_risk(self, other: Self) -> Self {
        let rank = |v: BreachVerdict| match v {
            BreachVerdict::NoMajorIndicators => 0,
            BreachVerdict::SuspiciousActivity => 1,
            BreachVerdict::HighRiskIndicators => 2,
            BreachVerdict::LikelyCompromised => 3,
        };
        if rank(self) >= rank(other) { self } else { other }
    }
}

/// Synthesize cross-layer false-negative recovery inferences that isolated single rules miss.
fn synthesize_cross_layer_inferences(
    input: &OntologyInput<'_>,
    dc_hosts: &BTreeSet<String>,
) -> Vec<CrossLayerInference> {
    let mut out = Vec::new();

    // ONTO-FN-001: Probe-to-Breach Escalation (same External IP had 3xx/4xx probe AND 2xx/5xx or AD/Host hit)
    let mut ip_deflected: BTreeSet<String> = BTreeSet::new();
    let mut ip_confirmed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in input.findings {
        let Some(ip) = clean_token(&f.source_ip) else { continue };
        if is_private_or_loopback_ip(ip) {
            continue;
        }
        if is_deflected_http_finding(f) {
            ip_deflected.insert(ip.to_string());
        } else if is_confirmed_execution_or_effect(f) {
            ip_confirmed
                .entry(ip.to_string())
                .or_default()
                .push(f.rule_id.clone());
        }
    }
    for (ip, rules) in ip_confirmed {
        if ip_deflected.contains(&ip) {
            out.push(CrossLayerInference {
                inference_id: String::from("ONTO-FN-001"),
                severity: Severity::Critical,
                confidence: String::from("HIGH"),
                title_ko: format!("외부 스캔 후 실제 실행/성공 전환 연쇄 ({ip})"),
                title_en: format!("Probe-to-Execution Escalation Chain ({ip})"),
                pivot: ip.clone(),
                pivot_mask_kind: String::from("IP"),
                evidence_layers: vec![String::from("recon"), String::from("execution")],
                reasoning_ko: format!(
                    "동일 외부 IP({ip})가 차단/리다이렉트(3xx/4xx) 스캔을 수행한 뒤 2xx 실행 또는 내부 보안 경보({})로 전환되었습니다. 단순 스캐너가 아닌 실제 침투 성공 가능성이 높습니다.",
                    rules.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                ),
                reasoning_en: format!(
                    "External IP {ip} transitioned from deflected HTTP 3xx/4xx probes into verified execution/host hits ({}), indicating active exploitation rather than benign scanning.",
                    rules.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                ),
                recommended_action_ko: format!("경계 방화벽/WAF에서 {ip} 즉시 차단 및 해당 시간대 웹·프로세스·세션 전수 점검"),
                recommended_action_en: format!("Block {ip} at perimeter/WAF immediately and inspect web/process/session telemetry in that window"),
            });
        }
    }

    // ONTO-FN-002: Low-and-Slow AD Spray -> Auth Success -> Privilege / DC Access
    for row in &input.ad_stats.dc_access_matrix {
        if row.failure_count >= 3
            && row.success_count >= 1
            && (row.privileged_4672_count >= 1 || row.is_dc_target)
        {
            let pivot = clean_token(&row.actor)
                .or_else(|| clean_token(&row.source_ip))
                .unwrap_or("unknown");
            let mask_kind = if clean_token(&row.actor).is_some() { "USER" } else { "IP" };
            out.push(CrossLayerInference {
                inference_id: String::from("ONTO-FN-002"),
                severity: Severity::Critical,
                confidence: String::from("HIGH"),
                title_ko: format!("저빈도 로그인 실패 후 권한/DC 접속 성공 ({pivot} → {})", row.target_server),
                title_en: format!("Low-and-Slow Auth Failure to Privileged/DC Logon ({pivot} -> {})", row.target_server),
                pivot: pivot.to_string(),
                pivot_mask_kind: String::from(mask_kind),
                evidence_layers: vec![String::from("initial_access"), String::from("priv_cred")],
                reasoning_ko: format!(
                    "계정 `{}`(출발지 `{}`)가 `{}`에 {}회 로그인 실패 후 {}회 성공했으며, 특권 부여(4672) {}회·DC 대상={} 조건이 결합되어 저빈도 자격증명 침투가 의심됩니다.",
                    row.actor, row.source_ip, row.target_server, row.failure_count, row.success_count, row.privileged_4672_count, row.is_dc_target
                ),
                reasoning_en: format!(
                    "Account `{}` from `{}` recorded {} failure(s) followed by {} success(es) on `{}` (4672={}, DC={}), signaling a low-and-slow credential compromise.",
                    row.actor, row.source_ip, row.failure_count, row.success_count, row.target_server, row.privileged_4672_count, row.is_dc_target
                ),
                recommended_action_ko: format!("계정 `{}` 즉시 암호 재설정·Kerberos TGT 무효화 및 출발지 `{}` 원격 접속 경위 확인", row.actor, row.source_ip),
                recommended_action_en: format!("Reset password and revoke Kerberos TGT for `{}` immediately; verify logon origin `{}`", row.actor, row.source_ip),
            });
            if out.len() >= 8 {
                break;
            }
        }
    }

    // ONTO-FN-003: Multi-Host Lateral Blast Radius (same actor touching >= 2 servers including DC/Exchange)
    let mut actor_hosts: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in input.findings {
        if f.severity < Severity::Medium || is_deflected_http_finding(f) {
            continue;
        }
        if let (Some(a), Some(h)) = (clean_token(&f.actor), clean_token(&f.host)) {
            actor_hosts
                .entry(a.to_string())
                .or_default()
                .insert(h.to_string());
        }
    }
    for (actor, hosts) in actor_hosts {
        let touches_tier0 = hosts
            .iter()
            .any(|h| dc_hosts.contains(&h.to_ascii_lowercase()) || h.to_ascii_lowercase().contains("dc") || h.to_ascii_lowercase().contains("exch"));
        if hosts.len() >= 2 && touches_tier0 {
            let host_list = hosts.iter().take(4).cloned().collect::<Vec<_>>().join(" → ");
            out.push(CrossLayerInference {
                inference_id: String::from("ONTO-FN-003"),
                severity: Severity::Critical,
                confidence: String::from("HIGH"),
                title_ko: format!("핵심 서버(DC/Exchange) 포함 다중 호스트 횡적 확산 ({actor})"),
                title_en: format!("Multi-Host Lateral Spread Touching Tier-0 Assets ({actor})"),
                pivot: actor.clone(),
                pivot_mask_kind: String::from("USER"),
                evidence_layers: vec![String::from("lateral"), String::from("priv_cred")],
                reasoning_ko: format!(
                    "계정 `{actor}`가 핵심 자산(DC/Exchange)을 포함한 {}개 호스트({host_list})에서 연속 경보를 발생시켜 횡적 이동 및 권한 확대 위험이 높습니다.",
                    hosts.len()
                ),
                reasoning_en: format!(
                    "Account `{actor}` triggered correlated alerts across {} hosts including Tier-0 assets ({host_list}), signaling active lateral movement.",
                    hosts.len()
                ),
                recommended_action_ko: format!("계정 `{actor}` 즉시 비활성화, 연관 호스트({host_list}) 원격 세션 강제 종료 및 지속성(서비스/예약작업) 점검"),
                recommended_action_en: format!("Disable `{actor}`, terminate active sessions on ({host_list}), and inspect services/scheduled tasks"),
            });
        }
    }

    // ONTO-FN-004: Anti-Forensics + Weak Signal Elevation
    if input.anti_forensics_detected
        && (!input.findings.is_empty()
            || !input.behavioral_anomalies.is_empty()
            || !input.geo_anomalies.is_empty())
    {
        out.push(CrossLayerInference {
            inference_id: String::from("ONTO-FN-004"),
            severity: Severity::Critical,
            confidence: String::from("HIGH"),
            title_ko: String::from("감사 로그 삭제·약화(안티포렌식)와 이상 징후 동반 탐지"),
            title_en: String::from("Anti-Forensics Log Tampering Combined with Anomalies"),
            pivot: String::from("AuditLog-Integrity"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![String::from("evasion"), String::from("execution")],
            reasoning_ko: String::from(
                "이벤트 로그 삭제(1102/104) 또는 감사 정책 변경(4719) 흔적이 다른 이상 징후와 함께 발견되었습니다. 로컬 로그가 이미 소실되어 침해 흔적이 과소 집계되었을(미탐) 가능성이 매우 높습니다."
            ),
            reasoning_en: String::from(
                "Audit log clearing (1102/104) or policy tampering (4719) co-occurred with other anomalies; local evidence is likely truncated and requires out-of-band SIEM/DC/Firewall correlation."
            ),
            recommended_action_ko: String::from("대상 서버 즉시 네트워크 격리, 중앙 SIEM·방화벽·AD DC 원본 로그 확보 및 메모리/디스크 포렌식 착수"),
            recommended_action_en: String::from("Isolate host immediately, collect central SIEM/Firewall/DC logs, and initiate memory/disk forensics"),
        });
    }

    // ONTO-FN-005: Cross-Domain Web-to-Host/AD Pivot
    let has_web_exec = input.findings.iter().any(|f| {
        matches!(f.domain, LogDomain::IisW3c | LogDomain::ExchangeServer)
            && !is_deflected_http_finding(f)
            && f.severity >= Severity::High
    });
    let has_host_ad = input.findings.iter().any(|f| {
        matches!(f.domain, LogDomain::WindowsEvent | LogDomain::ActiveDirectory)
            && f.severity >= Severity::High
    });
    if has_web_exec && has_host_ad {
        out.push(CrossLayerInference {
            inference_id: String::from("ONTO-FN-005"),
            severity: Severity::Critical,
            confidence: String::from("HIGH"),
            title_ko: String::from("웹/Exchange 침투에서 내부 Windows·AD 계층으로 이어지는 교차 연쇄"),
            title_en: String::from("Cross-Domain Pivot from Web/Exchange to Windows/AD Layer"),
            pivot: String::from("Web-to-AD-Chain"),
            pivot_mask_kind: String::from("CONCEPT"),
            evidence_layers: vec![String::from("initial_access"), String::from("execution"), String::from("lateral")],
            reasoning_ko: String::from(
                "외부 노출 웹/Exchange 계층의 고위험 침투 징후와 내부 Windows/Sysmon/AD 계층의 고위험 실행·권한 징후가 동일 분석 범위에서 함께 관측되었습니다."
            ),
            reasoning_en: String::from(
                "High-severity Web/Exchange exploitation findings co-occur with Windows/Sysmon/AD execution/privilege alerts in the same investigation window."
            ),
            recommended_action_ko: String::from("DMZ 웹/Exchange 서버와 내부 AD DC 간 통신 차단 점검, 웹쉘 경로 삭제 및 영향 계정 자격증명 전면 교체"),
            recommended_action_en: String::from("Audit DMZ Web/Exchange-to-DC traffic, purge webshells, and rotate impacted credentials"),
        });
    }

    // ONTO-FN-006: Stealth C2 / Beaconing or Impossible Travel + Corroborating Hit
    if (!input.behavioral_anomalies.is_empty() || !input.geo_anomalies.is_empty())
        && input.findings.iter().any(|f| !is_deflected_http_finding(f))
    {
        let pivot = input
            .behavioral_anomalies
            .first()
            .map(|b| b.actor_or_host.clone())
            .or_else(|| input.geo_anomalies.first().map(|g| g.ip.clone()))
            .unwrap_or_else(|| String::from("Stealth-C2"));
        out.push(CrossLayerInference {
            inference_id: String::from("ONTO-FN-006"),
            severity: Severity::High,
            confidence: String::from("MEDIUM"),
            title_ko: format!("행위 이상(비코닝/엔트로피) 또는 불가능한 지리 이동 동반 탐지 ({pivot})"),
            title_en: format!("Stealth Behavioral / Impossible Travel Correlation ({pivot})"),
            pivot,
            pivot_mask_kind: String::from("HOST"),
            evidence_layers: vec![String::from("exfil_impact")],
            reasoning_ko: format!(
                "비시그니처 행위 이상 {}건 · GeoIP 이상 {}건이 보안 경보와 함께 관측되어 은밀한 C2 통신 또는 데이터 유출 가능성을 점검해야 합니다.",
                input.behavioral_anomalies.len(),
                input.geo_anomalies.len()
            ),
            reasoning_en: format!(
                "{} behavioral anomaly(ies) and {} GeoIP anomaly(ies) co-occurred with security alerts, warranting C2/exfiltration inspection.",
                input.behavioral_anomalies.len(),
                input.geo_anomalies.len()
            ),
            recommended_action_ko: String::from("아웃바운드 방화벽·프록시·DNS 로그에서 주기적 통신(Beaconing) 대상 도메인/IP 차단 여부 확인"),
            recommended_action_en: String::from("Inspect outbound firewall/proxy/DNS logs for periodic C2 destinations and block unauthorized egress"),
        });
    }

    out
}

/// Construct a bounded, clean Ontology Graph (Nodes + Causal Edges) for SVG visualization.
fn build_ontology_graph(
    input: &OntologyInput<'_>,
    dc_hosts: &BTreeSet<String>,
    episodes: &[OntologyEpisode],
) -> (Vec<OntologyNode>, Vec<OntologyEdge>) {
    let mut nodes_map: BTreeMap<String, OntologyNode> = BTreeMap::new();
    let mut edges_map: BTreeMap<(String, String, String), OntologyEdge> = BTreeMap::new();

    let mut host_domains: BTreeMap<String, BTreeSet<LogDomain>> = BTreeMap::new();
    for f in input.findings {
        if let Some(h) = clean_token(&f.host) {
            host_domains
                .entry(h.to_ascii_lowercase())
                .or_default()
                .insert(f.domain);
        }
    }

    let upsert_node = |map: &mut BTreeMap<String, OntologyNode>,
                       id: String,
                       kind: OntologyNodeKind,
                       label: String,
                       raw_token: String,
                       mask_kind: &str,
                       risk: u32,
                       role_ko: &str,
                       role_en: &str| {
        let e = map.entry(id.clone()).or_insert_with(|| OntologyNode {
            id,
            kind,
            label,
            raw_token,
            mask_kind: mask_kind.to_string(),
            risk_score: risk,
            hit_count: 0,
            role_note_ko: role_ko.to_string(),
            role_note_en: role_en.to_string(),
        });
        e.hit_count = e.hit_count.saturating_add(1);
        e.risk_score = e.risk_score.max(risk);
    };

    let upsert_edge = |map: &mut BTreeMap<(String, String, String), OntologyEdge>,
                       from_id: String,
                       to_id: String,
                       relation: &str,
                       label_ko: &str,
                       label_en: &str,
                       sev: Severity,
                       verified: bool| {
        let key = (from_id.clone(), to_id.clone(), relation.to_string());
        let e = map.entry(key).or_insert_with(|| OntologyEdge {
            from_id,
            to_id,
            relation: relation.to_string(),
            label_ko: label_ko.to_string(),
            label_en: label_en.to_string(),
            hit_count: 0,
            severity: sev,
            effect_verified: verified,
        });
        e.hit_count = e.hit_count.saturating_add(1);
        if sev > e.severity {
            e.severity = sev;
        }
        e.effect_verified |= verified;
    };

    for f in input.findings.iter().take(400) {
        let deflected = is_deflected_http_finding(f);
        let verified = is_confirmed_execution_or_effect(f);
        let risk = match (f.severity, deflected) {
            (_, true) => 28,
            (Severity::Critical, false) => 95,
            (Severity::High, false) => 78,
            (Severity::Medium, false) => 52,
            (Severity::Low, false) => 20,
        };

        let src_node_id = if let Some(ip) = clean_token(&f.source_ip) {
            let is_priv = is_private_or_loopback_ip(ip);
            let id = format!("ip:{ip}");
            upsert_node(
                &mut nodes_map,
                id.clone(),
                if is_priv {
                    OntologyNodeKind::InternalClient
                } else {
                    OntologyNodeKind::ExternalActor
                },
                ip.to_string(),
                ip.to_string(),
                "IP",
                risk,
                if is_priv { "내부 출발지 IP" } else { "외부 공인 IP" },
                if is_priv { "Internal Source IP" } else { "External Actor IP" },
            );
            Some(id)
        } else {
            None
        };

        let mid_node_id = if let Some(actor) = clean_token(&f.actor) {
            let id = format!("user:{}", actor.to_ascii_lowercase());
            upsert_node(
                &mut nodes_map,
                id.clone(),
                OntologyNodeKind::Identity,
                actor.to_string(),
                actor.to_string(),
                "USER",
                risk,
                "관측된 계정",
                "Observed Identity",
            );
            Some(id)
        } else if matches!(f.domain, LogDomain::IisW3c | LogDomain::HttpErr) {
            let uri_short = f.target.split('?').next().unwrap_or("/").trim();
            let uri_clean = if uri_short.is_empty() || uri_short == "-" {
                "/web"
            } else {
                uri_short
            };
            let id = format!("web:{}", uri_clean.to_ascii_lowercase());
            upsert_node(
                &mut nodes_map,
                id.clone(),
                OntologyNodeKind::WebSurface,
                uri_clean.to_string(),
                uri_clean.to_string(),
                "URI",
                risk,
                if deflected { "차단/리다이렉트된 웹 경로" } else { "웹 접근 경로" },
                if deflected { "Deflected Web Endpoint" } else { "Web Endpoint" },
            );
            Some(id)
        } else {
            None
        };

        let host_label = clean_token(&f.host).unwrap_or("target-server");
        let host_id = format!("host:{}", host_label.to_ascii_lowercase());
        let doms = host_domains
            .get(&host_label.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default();
        let host_kind = infer_asset_kind(host_label, dc_hosts, &doms);
        let (role_ko, role_en) = match host_kind {
            OntologyNodeKind::DomainController => ("AD 도메인 컨트롤러", "AD Domain Controller"),
            OntologyNodeKind::ExchangeServer => ("Exchange 메일 서버", "Exchange Server"),
            _ => ("대상 운영 서버", "Target Server"),
        };
        upsert_node(
            &mut nodes_map,
            host_id.clone(),
            host_kind,
            host_label.to_string(),
            host_label.to_string(),
            "HOST",
            risk,
            role_ko,
            role_en,
        );

        let (rel, lbl_ko, lbl_en) = if deflected {
            ("PROBED_BLOCKED", "스캔 차단(3xx/4xx)", "Blocked Probe")
        } else if f.mitre_id.starts_with("T1070") || f.mitre_id.starts_with("T1562") {
            ("IMPAIRED_LOG", "로그 삭제/은폐", "Audit Tampering")
        } else if f.mitre_id.starts_with("T1021") || f.mitre_id.starts_with("T1550") {
            ("LATERAL", "횡적 이동", "Lateral Move")
        } else if f.mitre_id.starts_with("T1003") || f.mitre_id.starts_with("T1558") || f.mitre_id.starts_with("T1484") {
            ("ESCALATED", "자격증명/권한상승", "Priv/Cred Abuse")
        } else if verified {
            ("EXPLOITED", "실행/침투 확인", "Verified Exec")
        } else {
            ("AUTHENTICATED", "의심 접근", "Suspicious Access")
        };

        match (src_node_id, mid_node_id) {
            (Some(src), Some(mid)) => {
                upsert_edge(&mut edges_map, src, mid.clone(), rel, lbl_ko, lbl_en, f.severity, verified);
                upsert_edge(&mut edges_map, mid, host_id.clone(), rel, lbl_ko, lbl_en, f.severity, verified);
            }
            (Some(src), None) => {
                upsert_edge(&mut edges_map, src, host_id.clone(), rel, lbl_ko, lbl_en, f.severity, verified);
            }
            (None, Some(mid)) => {
                upsert_edge(&mut edges_map, mid, host_id.clone(), rel, lbl_ko, lbl_en, f.severity, verified);
            }
            (None, None) => {}
        }

        if f.mitre_id.starts_with("T1070") || f.mitre_id.starts_with("T1562") {
            let imp_id = String::from("impact:audit-tampering");
            upsert_node(
                &mut nodes_map,
                imp_id.clone(),
                OntologyNodeKind::ImpactOrEvasion,
                String::from("감사 로그 삭제/약화"),
                String::from("AuditLog-Tampering"),
                "CONCEPT",
                98,
                "안티포렌식 영향",
                "Anti-Forensics Impact",
            );
            upsert_edge(&mut edges_map, host_id, imp_id, "IMPAIRED_LOG", "로그 은폐", "Log Clear", Severity::Critical, true);
        }
    }

    // Ensure clean / zero-finding runs still render an informative posture node for the SVG diagram
    if nodes_map.is_empty() && !input.file_coverage.is_empty() {
        upsert_node(
            &mut nodes_map,
            String::from("host:analyzed-scope"),
            OntologyNodeKind::ServerAsset,
            format!("분석 대상 ({}개 파일)", input.file_coverage.len()),
            String::from("analyzed-scope"),
            "CONCEPT",
            0,
            "정상 운영 범위",
            "Clean Analyzed Scope",
        );
    }

    // Keep top-risk nodes & edges within visualization cap
    let mut nodes: Vec<OntologyNode> = nodes_map.into_values().collect();
    nodes.sort_by(|a, b| {
        b.risk_score
            .cmp(&a.risk_score)
            .then_with(|| b.hit_count.cmp(&a.hit_count))
            .then_with(|| a.id.cmp(&b.id))
    });
    nodes.truncate(MAX_GRAPH_NODES);
    let kept_ids: BTreeSet<String> = nodes.iter().map(|n| n.id.clone()).collect();

    let mut edges: Vec<OntologyEdge> = edges_map
        .into_values()
        .filter(|e| kept_ids.contains(&e.from_id) && kept_ids.contains(&e.to_id))
        .collect();
    edges.sort_by(|a, b| {
        b.effect_verified
            .cmp(&a.effect_verified)
            .then_with(|| b.severity.cmp(&a.severity))
            .then_with(|| b.hit_count.cmp(&a.hit_count))
    });
    edges.truncate(MAX_GRAPH_EDGES);
    let _ = episodes;
    (nodes, edges)
}

fn build_stage_metrics(findings: &[ForensicFinding]) -> Vec<KillChainStageMetric> {
    let stages: [(&str, &str, &str); 8] = [
        ("recon", "정찰 · 스캔", "Reconnaissance"),
        ("initial_access", "초기 침투", "Initial Access"),
        ("execution", "실행 · 웹쉘", "Execution"),
        ("persistence", "지속성 확보", "Persistence"),
        ("priv_cred", "권한 · 자격증명", "Priv & Creds"),
        ("lateral", "횡적 이동", "Lateral Movement"),
        ("evasion", "방어 회피 · 삭제", "Defense Evasion"),
        ("exfil_impact", "C2 · 유출 · 영향", "C2 / Exfil / Impact"),
    ];
    let mut metrics: Vec<KillChainStageMetric> = stages
        .iter()
        .map(|(k, ko, en)| KillChainStageMetric {
            stage_key: (*k).to_string(),
            label_ko: (*ko).to_string(),
            label_en: (*en).to_string(),
            hit_count: 0,
            confirmed_count: 0,
            max_severity: None,
        })
        .collect();

    for f in findings {
        let key = stage_bucket_key(&f.rule_id, &f.mitre_id);
        if let Some(m) = metrics.iter_mut().find(|x| x.stage_key == key) {
            m.hit_count = m.hit_count.saturating_add(1);
            if !is_deflected_http_finding(f) {
                m.confirmed_count = m.confirmed_count.saturating_add(1);
            }
            m.max_severity = Some(m.max_severity.map_or(f.severity, |cur| cur.max(f.severity)));
        }
    }
    metrics
}

/// Build dependency-ordered, responder-friendly P0..P3 remediation roadmap.
fn build_priority_remediations(
    input: &OntologyInput<'_>,
    episodes: &[OntologyEpisode],
    cross_layer: &[CrossLayerInference],
    confirmed_cnt: usize,
    deflected_cnt: usize,
) -> Vec<RemediationPriorityItem> {
    let mut plan: Vec<RemediationPriorityItem> = Vec::new();
    let mut order = 1usize;

    // P0: Confirmed Intrusion Containment (Host isolation, IP block, Credential revocation)
    for ep in episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::ConfirmedIntrusion)
        .take(4)
    {
        let scope = if !ep.affected_hosts.is_empty() {
            ep.affected_hosts.join(", ")
        } else {
            ep.pivot_token.clone()
        };
        let mask_kind = if !ep.affected_hosts.is_empty() {
            String::from("HOST")
        } else {
            ep.pivot_mask_kind.clone()
        };
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P0"),
            sla_ko: String::from("즉시 조치 (15분 이내)"),
            sla_en: String::from("Immediate (Within 15 min)"),
            category_ko: String::from("확정 침해 격리 · 차단"),
            category_en: String::from("Confirmed Intrusion Containment"),
            title_ko: format!("[{}] {}", ep.episode_id, ep.title_ko),
            title_en: format!("[{}] {}", ep.episode_id, ep.title_en),
            why_now_ko: ep.verification_rationale_ko.clone(),
            why_now_en: ep.verification_rationale_en.clone(),
            target_scope: scope,
            target_mask_kind: mask_kind,
            concrete_steps_ko: vec![
                ep.recommended_first_step_ko.clone(),
                String::from("조치 전 메모리 덤프 및 원본 이벤트(.evtx)·웹로그 사본을 읽기전용으로 별도 보전"),
                String::from("연관 계정 암호 재설정·활성 세션 강제 종료 및 방화벽/EDR 차단 규칙 즉시 적용"),
            ],
            concrete_steps_en: vec![
                ep.recommended_first_step_en.clone(),
                String::from("Preserve volatile memory and read-only copies of raw .evtx / web logs before remediation"),
                String::from("Reset impacted credentials, revoke active sessions, and apply firewall/EDR containment blocks"),
            ],
            verification_check_ko: String::from("격리·차단 후 30분간 동일 피벗(IP/계정)의 신규 인증·웹 실행 이벤트 0건 확인"),
            verification_check_en: String::from("Verify zero new auth/execution events from this pivot for 30 minutes post-containment"),
        });
        order += 1;
    }

    // P0: Anti-forensics specific emergency action
    if input.anti_forensics_detected {
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P0"),
            sla_ko: String::from("즉시 조치 (15분 이내)"),
            sla_en: String::from("Immediate (Within 15 min)"),
            category_ko: String::from("증거 보전 · 감사 정책 복구"),
            category_en: String::from("Evidence Preservation & Audit Recovery"),
            title_ko: String::from("삭제된 로컬 로그 대체 증거(SIEM·DC·방화벽) 즉시 확보"),
            title_en: String::from("Acquire Out-of-Band SIEM / DC / Firewall Evidence Immediately"),
            why_now_ko: String::from("이벤트 로그 삭제(1102/104) 또는 감사 정책 약화(4719)가 탐지되어 로컬 증거만으로는 침해 범위를 단정할 수 없습니다."),
            why_now_en: String::from("Event log clearing (1102/104) or audit tampering (4719) means local logs are incomplete."),
            target_scope: String::from("SIEM / AD DC / Perimeter Firewall"),
            target_mask_kind: String::from("CONCEPT"),
            concrete_steps_ko: vec![
                String::from("로테이션으로 덮어쓰기 전에 중앙 SIEM·AD DC·방화벽/WAF 원본 로그를 즉시 추출"),
                String::from("대상 서버 감사 정책(`auditpol /get /category:*`) 점검 및 강제 복구"),
            ],
            concrete_steps_en: vec![
                String::from("Export central SIEM, AD DC, and Firewall/WAF logs before log rotation overwrites them"),
                String::from("Audit and restore host logging policy via `auditpol /get /category:*`"),
            ],
            verification_check_ko: String::from("추가 확보한 로그를 `fdai-log-win`에 병합 재분석하여 공백 구간 해소 확인"),
            verification_check_en: String::from("Re-run `fdai-log-win` with the newly collected logs to close the evidence gap"),
        });
        order += 1;
    }

    // P1: Cross-layer FN recovery / Suspected Compromise verification & Missing Log Collection
    for ep in episodes
        .iter()
        .filter(|e| e.epistemic_status == EpistemicStatus::SuspectedCompromise)
        .take(3)
    {
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P1"),
            sla_ko: String::from("긴급 검증 (1시간 이내)"),
            sla_en: String::from("Urgent Verification (Within 1 hr)"),
            category_ko: String::from("침해 의심 정밀 대조"),
            category_en: String::from("Suspected Compromise Verification"),
            title_ko: format!("[{}] {}", ep.episode_id, ep.title_ko),
            title_en: format!("[{}] {}", ep.episode_id, ep.title_en),
            why_now_ko: ep.verification_rationale_ko.clone(),
            why_now_en: ep.verification_rationale_en.clone(),
            target_scope: ep.pivot_token.clone(),
            target_mask_kind: ep.pivot_mask_kind.clone(),
            concrete_steps_ko: vec![
                ep.recommended_first_step_ko.clone(),
                String::from("해당 시각 전후 15분의 Windows Security/Sysmon·PowerShell 로그와 교차 대조"),
            ],
            concrete_steps_en: vec![
                ep.recommended_first_step_en.clone(),
                String::from("Cross-check +/-15 min Windows Security/Sysmon/PowerShell telemetry around the event"),
            ],
            verification_check_ko: String::from("정상 업무 행위 여부 확인 후, 비인가 행위 확인 시 즉시 P0 격리 절차로 승격"),
            verification_check_en: String::from("Confirm authorization; escalate immediately to P0 containment if unauthorized"),
        });
        order += 1;
    }

    if !input.missing_log_requests.is_empty() {
        let top_missing: Vec<String> = input
            .missing_log_requests
            .iter()
            .take(3)
            .map(|r| format!("{} ({})", r.missing_log_type_ko, r.target_hosts.join(", ")))
            .collect();
        let top_missing_en: Vec<String> = input
            .missing_log_requests
            .iter()
            .take(3)
            .map(|r| format!("{} ({})", r.missing_log_type_en, r.target_hosts.join(", ")))
            .collect();
        plan.push(RemediationPriorityItem {
            order,
            priority: if confirmed_cnt > 0 { String::from("P1") } else { String::from("P2") },
            sla_ko: if confirmed_cnt > 0 {
                String::from("긴급 수집 (1시간 이내)")
            } else {
                String::from("교차 검증 (24시간 이내)")
            },
            sla_en: if confirmed_cnt > 0 {
                String::from("Urgent Collection (Within 1 hr)")
            } else {
                String::from("Corroboration (Within 24 hr)")
            },
            category_ko: String::from("증거 공백 해소 (미탐 방지)"),
            category_en: String::from("Close Evidence Blind Spots (Anti-FN)"),
            title_ko: format!("교차 검증용 누락 로그 {}건 추가 수집 및 통합 재분석", input.missing_log_requests.len()),
            title_en: format!("Collect {} Missing Corroborating Log Source(s) & Re-Analyze", input.missing_log_requests.len()),
            why_now_ko: String::from("현재 제출된 로그만으로는 웹→호스트→AD 간 연쇄 실행 여부를 100% 단정할 수 없어 미탐 방지를 위해 추가 로그가 필요합니다."),
            why_now_en: String::from("Supplied logs alone cannot rule out downstream host/AD execution; collect missing telemetry to eliminate blind spots."),
            target_scope: format!("{}개 누락 로그 유형", input.missing_log_requests.len()),
            target_mask_kind: String::from("CONCEPT"),
            concrete_steps_ko: top_missing,
            concrete_steps_en: top_missing_en,
            verification_check_ko: String::from("`fdai-log-win`의 `[C]` 수집 스크립트 실행 후 기존 로그와 병합 재분석 완료"),
            verification_check_en: String::from("Run the read-only `[C]` collector script and re-run unified analysis"),
        });
        order += 1;
    }

    // P2: Hardening for Deflected External Probes (WAF / Input validation / Rate-limit)
    if deflected_cnt > 0 {
        let probe_ips: Vec<String> = episodes
            .iter()
            .filter(|e| e.epistemic_status == EpistemicStatus::DeflectedProbe)
            .take(5)
            .map(|e| e.pivot_token.clone())
            .collect();
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P2"),
            sla_ko: String::from("방어 강화 (24시간 이내)"),
            sla_en: String::from("Hardening (Within 24 hr)"),
            category_ko: String::from("외부 공격 시도 예방 · WAF 보강"),
            category_en: String::from("External Probe Prevention & WAF Hardening"),
            title_ko: format!("차단/리다이렉트된 외부 공격 시도({deflected_cnt}개 IP/에피소드) 선제 방어 보강"),
            title_en: format!("Harden Perimeter Against {deflected_cnt} Deflected External Probe Episode(s)"),
            why_now_ko: String::from("이번 로그에서는 HTTP 3xx/4xx로 방어되어 실제 침해로 이어지지 않았으나, 동일 파라미터/경로에 대한 반복 공격에 대비해 WAF 규칙과 입력값 검증을 보강해야 합니다."),
            why_now_en: String::from("Although deflected with HTTP 3xx/4xx in this window, repeated SQLi/path probes warrant WAF and parameterized-query hardening."),
            target_scope: probe_ips.join(", "),
            target_mask_kind: String::from("IP"),
            concrete_steps_ko: vec![
                String::from("WAF/IPS에서 SQLi·경로탐색 시그니처 차단 모드 및 동일 IP 자동 속도제한(Rate-Limit) 활성화"),
                String::from("공격 시도가 집중된 웹 엔드포인트의 SQL 파라미터 바인딩(Prepared Statement) 적용 여부 코드 점검"),
                String::from("IIS W3C 로깅 필드에 `cs(Referer)`, `X-Forwarded-For`를 포함해 향후 포렌식 가시성 확보"),
            ],
            concrete_steps_en: vec![
                String::from("Enable WAF SQLi/traversal blocking and automated per-IP rate-limiting"),
                String::from("Audit targeted endpoints to confirm strict parameterized queries (Prepared Statements)"),
                String::from("Enable `cs(Referer)` and `X-Forwarded-For` fields in IIS W3C logging for full visibility"),
            ],
            verification_check_ko: String::from("WAF 차단 로그 확인 및 48시간 내 동일 경로 200 OK 이상 응답 부재 확인"),
            verification_check_en: String::from("Confirm WAF block telemetry and zero anomalous 200 OK responses over 48 hours"),
        });
        order += 1;
    }

    // P3: Baseline hygiene / clean posture verification
    if plan.is_empty() || (confirmed_cnt == 0 && cross_layer.is_empty()) {
        plan.push(RemediationPriorityItem {
            order,
            priority: String::from("P3"),
            sla_ko: String::from("상시 관리 (정기 점검)"),
            sla_en: String::from("Routine Hygiene (Scheduled)"),
            category_ko: String::from("가시성 유지 · 정기 점검"),
            category_en: String::from("Continuous Visibility & Baseline"),
            title_ko: String::from("정상 운영 상태 확인 및 로그 보존·로테이션 정책 점검"),
            title_en: String::from("Confirm Clean Baseline & Audit Log Retention Policies"),
            why_now_ko: String::from("현재 분석 범위에서 확정된 침해 징후는 관측되지 않았습니다. 향후 사고 시 즉각 대응할 수 있도록 핵심 감사 로그 보존을 유지하세요."),
            why_now_en: String::from("No confirmed intrusion was detected in the analyzed scope; maintain audit logging coverage for future readiness."),
            target_scope: format!("분석 대상 {}개 파일", input.file_coverage.len()),
            target_mask_kind: String::from("CONCEPT"),
            concrete_steps_ko: vec![
                String::from("Windows Security / Sysmon / PowerShell ScriptBlock(4104) 및 IIS 확장 필드 로깅 활성 상태 유지"),
                String::from("정기적으로 중앙 로그 수집기 동기화 및 시간(NTP) 오차 점검"),
            ],
            concrete_steps_en: vec![
                String::from("Keep Windows Security, Sysmon, PowerShell 4104, and extended IIS fields enabled"),
                String::from("Periodically verify central log forwarding and NTP clock synchronization"),
            ],
            verification_check_ko: String::from("다음 정기 점검 주기에서 로그 공백 0건 확인"),
            verification_check_en: String::from("Confirm zero log-coverage gaps in the next scheduled check"),
        });
    }

    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deflected_http_probes_are_refuted_and_never_declared_confirmed_intrusion() {
        let mut findings = Vec::new();
        for i in 0..8 {
            findings.push(ForensicFinding {
                timestamp_ms: 1_765_800_000_000 + i * 1000,
                timestamp_utc: String::from("2026-12-15T01:00:00Z"),
                severity: Severity::Medium,
                domain: LogDomain::IisW3c,
                rule_id: String::from("OWASP-CRS-942100"),
                mitre_id: String::from("T1190"),
                mitre_tactic: String::from("Initial Access"),
                host: String::from("198.51.100.20"),
                event_or_status: String::from("HTTP 302"),
                actor: String::new(),
                target_account: String::new(),
                source_ip: String::from("203.0.113.40"),
                source_host: String::new(),
                proxy_ip: String::new(),
                method: String::from("IIS GET"),
                outcome: String::from("Redirected / Unconfirmed (HTTP 302)"),
                target: String::from("/catalog/Default.aspx?itemId=10'"),
                evidence_summary_en: String::from("SQLi probe redirected"),
                evidence_summary_ko: String::from("SQLi 시도 리다이렉트"),
                source_file: String::from("u_ex.log"),
                source_pointer: format!("line {}", i + 1),
            });
        }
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
    fn probe_to_200_execution_is_recovered_as_critical_fn_inference() {
        let findings = vec![
            ForensicFinding {
                timestamp_ms: 1_765_800_000_000,
                timestamp_utc: String::from("2026-12-15T01:00:00Z"),
                severity: Severity::Medium,
                domain: LogDomain::IisW3c,
                rule_id: String::from("OWASP-CRS-942100"),
                mitre_id: String::from("T1190"),
                mitre_tactic: String::from("Initial Access"),
                host: String::from("WEB-01"),
                event_or_status: String::from("HTTP 302"),
                actor: String::new(),
                target_account: String::new(),
                source_ip: String::from("203.0.113.99"),
                source_host: String::new(),
                proxy_ip: String::new(),
                method: String::from("IIS GET"),
                outcome: String::from("Redirected / Unconfirmed (HTTP 302)"),
                target: String::from("/search.aspx?id=1'"),
                evidence_summary_en: String::new(),
                evidence_summary_ko: String::new(),
                source_file: String::from("u_ex.log"),
                source_pointer: String::from("line 1"),
            },
            ForensicFinding {
                timestamp_ms: 1_765_800_060_000,
                timestamp_utc: String::from("2026-12-15T01:01:00Z"),
                severity: Severity::High,
                domain: LogDomain::IisW3c,
                rule_id: String::from("EXCH-WEBSHELL-004"),
                mitre_id: String::from("T1505.003"),
                mitre_tactic: String::from("Persistence"),
                host: String::from("WEB-01"),
                event_or_status: String::from("HTTP 200"),
                actor: String::new(),
                target_account: String::new(),
                source_ip: String::from("203.0.113.99"),
                source_host: String::new(),
                proxy_ip: String::new(),
                method: String::from("IIS POST"),
                outcome: String::from("Success (HTTP 200)"),
                target: String::from("/uploads/shell.aspx"),
                evidence_summary_en: String::new(),
                evidence_summary_ko: String::new(),
                source_file: String::from("u_ex.log"),
                source_pointer: String::from("line 2"),
            },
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
            base_verdict: BreachVerdict::HighRiskIndicators,
        });

        assert!(onto.cross_layer_inferences.iter().any(|c| c.inference_id == "ONTO-FN-001"));
        assert_eq!(onto.confirmed_intrusion_episodes, 1);
        assert_eq!(onto.calibrated_verdict, Some(BreachVerdict::LikelyCompromised));
        assert!(onto.priority_remediations.iter().any(|p| p.priority == "P0"));
    }
}
