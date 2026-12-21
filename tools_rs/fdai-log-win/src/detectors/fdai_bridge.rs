//! Full Zero-Loss Bridge to FDAI Core Security Engines (`fdai-domain-core`):
//! 1. All 241 `threat_signature_engine` deterministic rules (zero keyword pre-filter, multi-match,
//!    multi-field assembly, Base64/UTF-16LE/Gzip deobfuscated 2nd-pass scan, surface routing,
//!    individual Rule ID + MITRE + bilingual explanation preservation) (`GAP-107`..`GAP-110`, `GAP-115`)
//! 2. `offline_geoip` + `haversine_km` Impossible Travel & external geo profiling (`GAP-111`)
//! 3. `unknown_vuln_discovery`: First-Seen 5-Tuple novelty, per-host Silent Disappearance,
//!    Multi-Layer Weak-Signal correlation, and Off-Hours privileged guard (`GAP-112`)
//! 4. Choke Point containment prioritizer (`GAP-120`)
//! 5. Complete Inspection Checklist enumerating EVERY check executed (241 FDAI signatures +
//!    on-prem rules + behavioral engines) with exact hit/clean/not-provided status.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::OffHoursWindowPolicy;
use fdai_domain_core::subscription_security_shield::entra_signin_detector::haversine_km;
use fdai_domain_core::subscription_security_shield::offline_geoip::{
    resolve_ip_offline, IpNetworkClass,
};
use fdai_domain_core::indicator_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::indicator_digest::contains_any_digest;
use fdai_domain_core::subscription_security_shield::threat_signature_engine::{
    all_rule_banks, evaluate_threat_text, ThreatRuleSpec, ThreatSurface,
};
use fdai_domain_core::unknown_vuln_discovery::{
    correlate_multilayer_weak_signals, detect_silent_disappearance, evaluate_first_seen_novelty,
    is_off_hours_local, ActivityFiveTuple, SensorHeartbeatObservation, WeakSignalEvent,
};

use crate::detectors::active_directory::make_finding;
use crate::model::{
    is_private_or_loopback_ip, BehavioralAnomalyRow, ChokePointItem, ForensicFinding,
    GeoAnomalyRow, InspectionCheckRow, KillChainMatch, LogDomain, OnPremEvent, RuleHitSummary,
    Severity,
};
use crate::parsers_multi_os::decode_obfuscated_payloads;
use crate::rules_catalog::all_onprem_rules;

const MAX_GEO_OBSERVATIONS_PER_ACTOR: usize = 32;
const MAX_TRACKED_ACTORS: usize = 4_096;
const MAX_WEAK_SIGNALS: usize = 4_096;
const MAX_BASELINE_TUPLES: usize = 16_384;

/// Map an on-premises [`LogDomain`] to the most accurate FDAI [`ThreatSurface`].
#[must_use]
pub fn threat_surface_for_domain(domain: LogDomain) -> ThreatSurface {
    match domain {
        LogDomain::IisW3c | LogDomain::ExchangeServer | LogDomain::HttpErr => {
            ThreatSurface::L7WafHttp
        }
        LogDomain::ContainerCiCd => ThreatSurface::KubernetesSupplyChain,
        LogDomain::ActiveDirectory
        | LogDomain::WindowsEvent
        | LogDomain::LinuxSystem
        | LogDomain::DatabaseAudit
        | LogDomain::VirtualizationBackup => ThreatSurface::EndpointEdrXdr,
        LogDomain::EdgeNetworkVpn | LogDomain::GenericOnPrem => ThreatSurface::Any,
    }
}

/// Assemble a unified multi-field candidate string from every relevant field of [`OnPremEvent`]
/// so OWASP/KEV/Sigma/ADCS/K8s/DB/OT/AI rules never miss headers, queries, services, or targets (`GAP-109`).
#[must_use]
pub fn assemble_signature_candidate(ev: &OnPremEvent) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(12);
    if !ev.http_method.is_empty() {
        parts.push(&ev.http_method);
    }
    if !ev.http_uri.is_empty() {
        parts.push(&ev.http_uri);
    }
    if !ev.http_query.is_empty() {
        parts.push(&ev.http_query);
    }
    if !ev.user_agent.is_empty() {
        parts.push(&ev.user_agent);
    }
    if !ev.command_line.is_empty() {
        parts.push(&ev.command_line);
    }
    if !ev.process_name.is_empty() {
        parts.push(&ev.process_name);
    }
    if !ev.target_object.is_empty() {
        parts.push(&ev.target_object);
    }
    for key in ["ServiceName", "ImagePath", "referer", "cookie", "ScriptBlockText", "ObjectName"] {
        if let Some(v) = ev.field_ci(key) {
            if !v.is_empty() {
                parts.push(v);
            }
        }
    }
    if !ev.raw_excerpt.is_empty() && parts.iter().map(|s| s.len()).sum::<usize>() < 2048 {
        parts.push(&ev.raw_excerpt);
    }
    parts.join(" ")
}

/// Whether an event text names a cloud or federated identity provider.
fn has_cloud_identity_context(candidate: &str) -> bool {
    let low = candidate.to_ascii_lowercase();
    [
        "entra",
        "azure",
        "microsoft.graph",
        "graph.microsoft",
        "directoryaudit",
        "signinlogs",
        "cloudtrail",
        "amazonaws",
        "googleapis",
        "gserviceaccount",
        "o365",
        "office 365",
        "okta",
        "oauth",
        "ad fs",
        "adfs",
        "service principal",
    ]
    .iter()
    .any(|marker| low.contains(marker))
}

/// Evaluate ALL 241 FDAI `threat_signature_engine` rules without keyword pre-filter, without
/// `emitted.is_empty()` short-circuit, and without single-match truncation (`GAP-107`..`GAP-110`, `GAP-115`).
pub fn evaluate_fdai_signatures_full(
    ev: &OnPremEvent,
    domain: LogDomain,
    out: &mut Vec<ForensicFinding>,
) {
    if crate::detectors::win110_coverage::is_detection_signature_artifact(ev) {
        return;
    }
    let candidate = assemble_signature_candidate(ev);
    if candidate.len() < 8 {
        return;
    }

    // Also decode obfuscated PowerShell Base64 / UTF-16LE / Gzip payloads for 2nd-pass scan (`GAP-115`),
    // guarded by a fast byte scan to avoid allocating on every benign non-encoded line.
    let decoded_blobs = if candidate.len() >= 28 && has_base64_candidate_run(&candidate) {
        decode_obfuscated_payloads(&candidate)
    } else {
        Vec::new()
    };

    let surface = threat_surface_for_domain(domain);
    let mut emitted_rule_ids: BTreeSet<&'static str> = BTreeSet::new();
    // Sysmon file writes and deletes cannot establish a browser credential store read.
    let file_operation = ev.is_sysmon_file_operation();
    let source_supports = |rule_id: &str| !file_operation || rule_id != "SIGMA-EDR-STEALER-018";

    // Single-pass zero-loss evaluation across ALL 241 FDAI rules (`ThreatSurface::Any` covers
    // both primary `surface` and secondary surfaces in one normalization pass instead of two).
    let raw_hits = evaluate_threat_text(ThreatSurface::Any, &candidate);
    let mut hits = Vec::with_capacity(raw_hits.len());
    for m in raw_hits {
        // Avoid L7 HTTP-only rules firing on generic non-HTTP Windows prose unless HTTP context exists
        if surface != ThreatSurface::L7WafHttp
            && m.rule.surface == ThreatSurface::L7WafHttp
            && ev.http_uri.is_empty()
            && !candidate.contains("http://")
            && !candidate.contains("https://")
            && !candidate.contains("/ecp/")
            && !candidate.contains("/owa/")
            && !candidate.contains("/_layouts/")
        {
            continue;
        }
        // Cloud-identity rules match control-plane verbs such as `AddKey`, which Windows
        // components also log; require evidence of a cloud identity plane in the event itself.
        if m.rule.surface == ThreatSurface::CloudIam
            && surface != ThreatSurface::CloudIam
            && !has_cloud_identity_context(&candidate)
        {
            continue;
        }
        hits.push(m);
    }

    // Scan Base64 / UTF-16LE / Gzip decoded payloads through ThreatSurface::Any!
    let mut decoded_hit_count = 0usize;
    for blob in &decoded_blobs {
        for m in evaluate_threat_text(ThreatSurface::Any, blob) {
            if source_supports(m.rule.id) && emitted_rule_ids.insert(m.rule.id) {
                decoded_hit_count += 1;
                out.push(threat_match_to_finding(
                    ev,
                    domain,
                    m.rule,
                    &m.matched_excerpt,
                    Some(blob),
                ));
            }
        }
    }

    for m in hits {
        if source_supports(m.rule.id) && emitted_rule_ids.insert(m.rule.id) {
            out.push(threat_match_to_finding(
                ev,
                domain,
                m.rule,
                &m.matched_excerpt,
                None,
            ));
        }
    }

    // Emit dedicated finding if obfuscated Base64 decoded into suspicious command/URL even without rule hit
    if decoded_hit_count == 0 {
        for blob in &decoded_blobs {
            let low = blob.to_ascii_lowercase();
            if low.contains("http://")
                || low.contains("https://")
                || low.contains("downloadstring")
                || low.contains("iex")
                || low.contains("invoke-expression")
                || contains_any_digest(
                    &low,
                    &[
                        indicator_digest!("mimikatz"),
                        indicator_digest!("amsiutils"),
                        indicator_digest!("virtualalloc"),
                    ],
                )
                || low.contains("net.sockets.tcpclient")
            {
                out.push(make_finding(
                    ev,
                    "WIN-PS-DECODED-001",
                    domain,
                    Severity::Critical,
                    String::from("Decoded Base64 PowerShell Payload"),
                    truncate_snippet(blob, 180),
                    format!(
                        "Automatically decoded Base64/UTF-16LE PowerShell payload reveals malicious stage: {}",
                        truncate_snippet(blob, 220)
                    ),
                    format!(
                        "Base64/UTF-16LE 난독화 페이로드를 자동 복호화한 결과 악성 실행 코드/C2 호출이 확인되었습니다: {}",
                        truncate_snippet(blob, 220)
                    ),
                ));
                break;
            }
        }
    }
}

fn threat_match_to_finding(
    ev: &OnPremEvent,
    domain: LogDomain,
    rule: &'static ThreatRuleSpec,
    matched_excerpt: &str,
    decoded_blob: Option<&str>,
) -> ForensicFinding {
    let base_sev = match rule.severity.as_str() {
        "critical" => Severity::Critical,
        "high" => Severity::High,
        _ => Severity::Medium,
    };
    let is_web_domain = matches!(
        domain,
        LogDomain::IisW3c | LogDomain::ExchangeServer | LogDomain::HttpErr
    );
    let (sev, status_note_en, status_note_ko) = match (is_web_domain && decoded_blob.is_none(), ev.http_status) {
        (true, Some(st)) if (300..400).contains(&st) => {
            let adjusted = match base_sev {
                Severity::Critical => Severity::Medium,
                Severity::High | Severity::Medium | Severity::Low => Severity::Low,
            };
            (
                adjusted,
                format!(" [HTTP {st} redirect — unconfirmed external probe]"),
                format!(" [HTTP {st} 리다이렉트 응답 — 침투 성공 미확인 외부 시도]"),
            )
        }
        (true, Some(st)) if (400..500).contains(&st) => (
            Severity::Low,
            format!(" [HTTP {st} blocked/not-found — deflected external scan]"),
            format!(" [HTTP {st} 차단/미존재 — 방어된 외부 스캔 시도]"),
        ),
        _ => (base_sev, String::new(), String::new()),
    };
    let (en_msg, ko_msg) = if let Some(blob) = decoded_blob {
        (
            format!(
                "[FDAI {} | {}] {} matched inside decoded Base64 payload: {}",
                rule.framework.as_str(),
                rule.standard_ref,
                rule.title,
                truncate_snippet(blob, 180)
            ),
            format!(
                "[FDAI 표준 시그니처 {} | {}] 난독화 복호화 페이로드에서 '{}' 탐지 (MITRE {}): {}",
                rule.framework.as_str(),
                rule.standard_ref,
                rule.title,
                rule.mitre,
                truncate_snippet(blob, 180)
            ),
        )
    } else {
        (
            format!(
                "[FDAI {} | {}] {} matched (MITRE {}){status_note_en}: {}",
                rule.framework.as_str(),
                rule.standard_ref,
                rule.title,
                rule.mitre,
                truncate_snippet(matched_excerpt, 180)
            ),
            format!(
                "[FDAI 표준 시그니처 {} | {}] '{}' 공격 패턴 탐지 (MITRE {}){status_note_ko}: {}",
                rule.framework.as_str(),
                rule.standard_ref,
                rule.title,
                rule.mitre,
                truncate_snippet(matched_excerpt, 180)
            ),
        )
    };

    let mut f = make_finding(
        ev,
        rule.id,
        domain,
        sev,
        format!("FDAI:{} ({})", rule.framework.as_str(), rule.standard_ref),
        if !ev.target_object.is_empty() {
            ev.target_object.clone()
        } else if !ev.http_uri.is_empty() {
            ev.http_uri.clone()
        } else {
            rule.title.to_string()
        },
        en_msg,
        ko_msg,
    );
    f.mitre_id = rule.mitre.to_string();
    f
}

// =============================================================================
// FDAI Core Behavioral Bridge: GeoIP, Impossible Travel, First-Seen, Silence, Weak Signals
// =============================================================================

#[derive(Clone)]
struct ActorGeoPoint {
    ts_ms: i64,
    ip: String,
    country_code: String,
    country_name: String,
    rir: String,
    lat: f64,
    lon: f64,
}

/// Streaming accumulator wiring `offline_geoip` and `unknown_vuln_discovery` modules.
pub struct FdaiBehavioralBridge {
    tz_offset_min: i32,
    actor_geo_points: BTreeMap<String, Vec<ActorGeoPoint>>,
    host_last_seen_ms: BTreeMap<String, (String, i64)>,
    global_max_ts_ms: i64,
    global_min_ts_ms: i64,
    baseline_tuples: BTreeSet<ActivityFiveTuple>,
    novel_tuples_emitted: BTreeSet<ActivityFiveTuple>,
    weak_signals: Vec<WeakSignalEvent>,
    behavioral_anomalies: Vec<BehavioralAnomalyRow>,
    off_hours_privileged_count: u64,
    events_ingested: u64,
}

impl FdaiBehavioralBridge {
    #[must_use]
    pub fn new(tz_offset_min: i32) -> Self {
        Self {
            tz_offset_min,
            actor_geo_points: BTreeMap::new(),
            host_last_seen_ms: BTreeMap::new(),
            global_max_ts_ms: 0,
            global_min_ts_ms: i64::MAX,
            baseline_tuples: BTreeSet::new(),
            novel_tuples_emitted: BTreeSet::new(),
            weak_signals: Vec::new(),
            behavioral_anomalies: Vec::new(),
            off_hours_privileged_count: 0,
            events_ingested: 0,
        }
    }

    pub fn observe_event(&mut self, ev: &OnPremEvent, domain: LogDomain, findings_on_ev: &[ForensicFinding]) {
        self.events_ingested = self.events_ingested.saturating_add(1);

        if ev.timestamp_ms > 0 {
            if ev.timestamp_ms > self.global_max_ts_ms {
                self.global_max_ts_ms = ev.timestamp_ms;
            }
            if ev.timestamp_ms < self.global_min_ts_ms {
                self.global_min_ts_ms = ev.timestamp_ms;
            }
            if !ev.computer.trim().is_empty() && self.host_last_seen_ms.len() < 4_096 {
                let host = ev.computer.trim().to_string();
                let entry = self
                    .host_last_seen_ms
                    .entry(host)
                    .or_insert_with(|| (domain.as_str().to_string(), ev.timestamp_ms));
                if ev.timestamp_ms > entry.1 {
                    entry.1 = ev.timestamp_ms;
                }
            }
        }

        // 1) Offline GeoIP observation for public external IPs (`GAP-111`)
        let actor = ev.effective_actor();
        if !ev.source_ip.is_empty()
            && !is_private_or_loopback_ip(&ev.source_ip)
            && !actor.is_empty()
            && ev.timestamp_ms > 0
            && self.actor_geo_points.len() < MAX_TRACKED_ACTORS
        {
            let geo = resolve_ip_offline(&ev.source_ip);
            if geo.network_class == IpNetworkClass::PublicInternet {
                if let (Some(cc), Some(cn), Some(lat), Some(lon)) =
                    (geo.country_code, geo.country_name, geo.lat, geo.lon)
                {
                    let pts = self
                        .actor_geo_points
                        .entry(actor.to_ascii_lowercase())
                        .or_default();
                    if pts.len() < MAX_GEO_OBSERVATIONS_PER_ACTOR {
                        pts.push(ActorGeoPoint {
                            ts_ms: ev.timestamp_ms,
                            ip: ev.source_ip.clone(),
                            country_code: cc,
                            country_name: cn,
                            rir: geo.rir.unwrap_or_default(),
                            lat,
                            lon,
                        });
                    }
                }
            }
        }

        // 2) First-Seen 5-Tuple novelty (`unknown_vuln_discovery::evaluate_first_seen_novelty`)
        let is_sensitive = matches!(
            ev.event_id,
            Some(4672 | 4662 | 4728 | 4732 | 4756 | 7045 | 4698 | 1102)
        ) || !findings_on_ev.is_empty();

        if !actor.is_empty()
            && !ev.computer.is_empty()
            && (is_sensitive || self.baseline_tuples.len() < MAX_BASELINE_TUPLES)
        {
            let geo_tag = if ev.source_ip.is_empty() || is_private_or_loopback_ip(&ev.source_ip) {
                String::from("internal")
            } else {
                resolve_ip_offline(&ev.source_ip)
                    .country_code
                    .unwrap_or_else(|| String::from("public"))
            };
            if is_sensitive && geo_tag == "internal" && self.baseline_tuples.len() >= MAX_BASELINE_TUPLES {
                // Fast-path: baseline full and internal geo won't trigger external novelty alert.
            } else {
                let action = if let Some(eid) = ev.event_id {
                    format!("eid:{eid}")
                } else if !ev.http_method.is_empty() {
                    format!("http:{}", ev.http_method)
                } else {
                    domain.as_str().to_string()
                };
                let tuple = ActivityFiveTuple {
                    actor_id: actor.to_ascii_lowercase(),
                    action: action.clone(),
                    resource_group: ev.computer.to_ascii_lowercase(),
                    asn: geo_tag.clone(),
                    user_agent: if !ev.user_agent.is_empty() {
                        truncate_snippet(&ev.user_agent, 40)
                    } else {
                        truncate_snippet(&ev.process_name, 40)
                    },
                };

                if self.events_ingested > 20 && is_sensitive && geo_tag != "internal" {
                    let eval = evaluate_first_seen_novelty(&tuple, &self.baseline_tuples);
                    if eval.is_first_seen
                        && self.novel_tuples_emitted.len() < 64
                        && self.novel_tuples_emitted.insert(tuple.clone())
                    {
                        self.behavioral_anomalies.push(BehavioralAnomalyRow {
                            kind: String::from("first_seen_5tuple"),
                            engine_source: String::from("FDAI unknown_vuln_discovery"),
                            actor_or_host: actor.to_string(),
                            target: ev.computer.clone(),
                            risk_score: u32::from(eval.novelty_risk_score),
                            severity: Some(Severity::Medium),
                            detail_en: format!(
                                "First-seen 5-tuple sensitive activity: actor=`{actor}` action=`{action}` host=`{}` geo=`{geo_tag}` (novelty_score={}).",
                                ev.computer, eval.novelty_risk_score
                            ),
                            detail_ko: format!(
                                "기준선(Baseline)에 없던 최초 관측 5-Tuple 민감 행위: 계정=`{actor}`, 행위=`{action}`, 호스트=`{}`, 지역=`{geo_tag}` (신규성 점수={}).",
                                ev.computer, eval.novelty_risk_score
                            ),
                        });
                    }
                }
                if self.baseline_tuples.len() < MAX_BASELINE_TUPLES {
                    self.baseline_tuples.insert(tuple);
                }
            }
        }

        // 3) Off-Hours Privileged Guard (`unknown_vuln_discovery::is_off_hours_local`)
        // Exclude machine (`HOST$`) and built-in OS accounts from human off-hours alerts.
        let actor_short = actor.rsplit('\\').next().unwrap_or(actor).to_ascii_lowercase();
        let is_machine_or_builtin = actor_short.ends_with('$')
            || crate::stats::ad_stats::is_windows_builtin_identity(&actor_short);
        if ev.timestamp_ms > 0 && !findings_on_ev.is_empty() && !is_machine_or_builtin {
            let policy = OffHoursWindowPolicy {
                enabled: true,
                start_hour: 0,
                end_hour: 6,
                utc_offset_minutes: self.tz_offset_min as i16,
            };
            if is_off_hours_local(ev.timestamp_ms, &policy)
                && findings_on_ev.iter().any(|f| f.severity >= Severity::High)
            {
                self.off_hours_privileged_count = self.off_hours_privileged_count.saturating_add(1);
                if self.off_hours_privileged_count <= 24 {
                    self.behavioral_anomalies.push(BehavioralAnomalyRow {
                        kind: String::from("off_hours_privileged"),
                        engine_source: String::from("FDAI unknown_vuln_discovery"),
                        actor_or_host: if actor.is_empty() {
                            ev.computer.clone()
                        } else {
                            actor.to_string()
                        },
                        target: ev.computer.clone(),
                        risk_score: 70,
                        severity: Some(Severity::High),
                        detail_en: format!(
                            "High/Critical security alert triggered during local off-hours (00:00-06:00) for `{}` on `{}`.",
                            actor, ev.computer
                        ),
                        detail_ko: format!(
                            "현지 심야 시간대(00:00~06:00)에 고위험 보안 행위가 관측되었습니다 (계정=`{}`, 서버=`{}`). 비인가 야간 침해 여부를 즉시 확인하세요.",
                            actor, ev.computer
                        ),
                    });
                }
            }
        }

        // 4) Feed WeakSignalEvent for cross-layer weak-signal correlation (`PLAN-004`)
        if self.weak_signals.len() < MAX_WEAK_SIGNALS && !findings_on_ev.is_empty() {
            let actor_key = if !actor.is_empty() {
                actor.to_string()
            } else if !ev.source_ip.is_empty() {
                ev.source_ip.clone()
            } else {
                ev.computer.clone()
            };
            if !actor_key.is_empty() {
                let top_sev = findings_on_ev
                    .iter()
                    .map(|f| f.severity)
                    .max()
                    .unwrap_or(Severity::Low);
                let risk_pts: u16 = match top_sev {
                    Severity::Critical => 90,
                    Severity::High => 60,
                    Severity::Medium => 35,
                    Severity::Low => 20,
                };
                self.weak_signals.push(WeakSignalEvent {
                    layer: domain.as_str().to_string(),
                    actor_id: actor_key,
                    target_id: ev.computer.clone(),
                    event_time_ms: ev.timestamp_ms.max(1),
                    risk_points: risk_pts,
                    description: findings_on_ev[0].rule_id.clone(),
                });
            }
        }
    }

    /// Run end-of-stream FDAI GeoIP Impossible Travel, Silent Disappearance, and Multi-Layer Weak Signals.
    #[must_use]
    pub fn finalize(
        mut self,
        beacon_anomalies: Vec<BehavioralAnomalyRow>,
    ) -> (Vec<GeoAnomalyRow>, Vec<BehavioralAnomalyRow>) {
        let mut geo_anomalies = Vec::new();

        // A) Impossible Travel (`offline_geoip` + `haversine_km`)
        for (actor, pts) in &self.actor_geo_points {
            let mut sorted = pts.clone();
            sorted.sort_by_key(|p| p.ts_ms);
            let mut seen_pair: BTreeSet<(String, String)> = BTreeSet::new();
            for win in sorted.windows(2) {
                let a = &win[0];
                let b = &win[1];
                if a.country_code == b.country_code || a.ip == b.ip {
                    continue;
                }
                let dt_ms = (b.ts_ms - a.ts_ms).max(0);
                if dt_ms == 0 || dt_ms > 24 * 3600 * 1000 {
                    continue;
                }
                let dist_km = haversine_km(a.lat, a.lon, b.lat, b.lon);
                let dt_hours = dt_ms as f64 / 3_600_000.0;
                let speed_kmh = if dt_hours > 0.001 {
                    dist_km / dt_hours
                } else {
                    dist_km * 1000.0
                };
                if dist_km >= 500.0 && speed_kmh >= 900.0 {
                    let key = (a.country_code.clone(), b.country_code.clone());
                    if seen_pair.insert(key) {
                        geo_anomalies.push(GeoAnomalyRow {
                            ip: format!("{} -> {}", a.ip, b.ip),
                            country_code: format!("{} -> {}", a.country_code, b.country_code),
                            country_name: format!("{} -> {}", a.country_name, b.country_name),
                            rir: format!("{} / {}", a.rir, b.rir),
                            network_class: String::from("public_internet"),
                            actor: actor.clone(),
                            anomaly_type: String::from("impossible_travel"),
                            distance_km: dist_km,
                            delta_minutes: dt_ms as f64 / 60_000.0,
                            severity: Some(Severity::Critical),
                            detail_en: format!(
                                "Impossible travel for `{actor}`: {} ({}) -> {} ({}) = {dist_km:.0} km in {:.1} min ({speed_kmh:.0} km/h).",
                                a.ip, a.country_code, b.ip, b.country_code, dt_ms as f64 / 60_000.0
                            ),
                            detail_ko: format!(
                                "`{actor}` 계정의 불가능한 지리 이동(Impossible Travel) 탐지: {}({}) → {}({}), 거리 {dist_km:.0}km / {:.1}분 소요 ({speed_kmh:.0}km/h). 계정 탈취 또는 VPN/프록시 공유 세션 악용 가능성이 매우 높습니다.",
                                a.ip, a.country_code, b.ip, b.country_code, dt_ms as f64 / 60_000.0
                            ),
                        });
                    }
                }
            }
        }

        // B) Per-Host Silent Disappearance (`unknown_vuln_discovery::detect_silent_disappearance`)
        // Trigger only when logs span >= 12 hours and >= 2 hosts exist, so single-host short captures don't false-positive.
        if self.host_last_seen_ms.len() >= 2
            && self.global_max_ts_ms > self.global_min_ts_ms
            && (self.global_max_ts_ms - self.global_min_ts_ms) >= 12 * 3600 * 1000
        {
            let max_silence_ms = 6 * 3600 * 1000; // 6 hours silent while peer servers kept logging
            let observations: Vec<SensorHeartbeatObservation> = self
                .host_last_seen_ms
                .iter()
                .map(|(host, (kind, last_ms))| SensorHeartbeatObservation {
                    sensor_id: host.clone(),
                    sensor_kind: kind.clone(),
                    last_seen_ms: *last_ms,
                    max_silence_ms,
                    expected_active: true,
                })
                .collect();
            for sf in detect_silent_disappearance(&observations, self.global_max_ts_ms) {
                let silent_hrs = sf.silent_duration_ms as f64 / 3_600_000.0;
                self.behavioral_anomalies.push(BehavioralAnomalyRow {
                    kind: String::from("silent_disappearance"),
                    engine_source: String::from("FDAI unknown_vuln_discovery"),
                    actor_or_host: sf.sensor_id.clone(),
                    target: sf.sensor_kind.clone(),
                    risk_score: 85,
                    severity: Some(Severity::High),
                    detail_en: format!(
                        "Host `{}` ({}) stopped emitting logs for {silent_hrs:.1}h while peer servers continued logging (possible log tampering, BYOVD, or agent kill).",
                        sf.sensor_id, sf.sensor_kind
                    ),
                    detail_ko: format!(
                        "서버 `{}`({})의 로그가 다른 서버 대비 {silent_hrs:.1}시간 동안 침묵 중단되었습니다. 에이전트 강제 종료(BYOVD)·로그 삭제·수집 장애 여부를 점검하세요. ({})",
                        sf.sensor_id, sf.sensor_kind, sf.reason_ko
                    ),
                });
            }
        }

        // C) Multi-Layer Weak-Signal Correlation (`unknown_vuln_discovery::correlate_multilayer_weak_signals`)
        let verdicts = correlate_multilayer_weak_signals(&self.weak_signals, 4 * 3600 * 1000, 90);
        for v in verdicts.into_iter().filter(|v| v.escalated) {
            self.behavioral_anomalies.push(BehavioralAnomalyRow {
                kind: String::from("weak_signal_chain"),
                engine_source: String::from("FDAI unknown_vuln_discovery"),
                actor_or_host: v.actor_id.clone(),
                target: format!("{} layers", v.distinct_layers),
                risk_score: u32::from(v.cumulative_risk),
                severity: Some(Severity::High),
                detail_en: format!(
                    "Multi-layer weak-signal escalation for `{}` across {} telemetry layers (cumulative_risk={}).",
                    v.actor_id, v.distinct_layers, v.cumulative_risk
                ),
                detail_ko: format!(
                    "주체 `{}` 에서 {}개 이종 로그 계층에 걸친 약한 이상 신호가 연쇄 결합되었습니다 (누적 위험도={}): {}",
                    v.actor_id, v.distinct_layers, v.cumulative_risk, v.summary_ko
                ),
            });
        }

        self.behavioral_anomalies.extend(beacon_anomalies);
        self.behavioral_anomalies
            .sort_by_key(|a| std::cmp::Reverse(a.risk_score));
        self.behavioral_anomalies.truncate(128);

        (geo_anomalies, self.behavioral_anomalies)
    }
}

// =============================================================================
// Choke Point Containment Prioritizer (`GAP-120`)
// =============================================================================

/// Compute top Choke Points (Accounts, Hosts, Source IPs) whose immediate isolation breaks the
/// largest number of Critical/High findings and Kill-Chain stages.
#[must_use]
pub fn compute_choke_points(
    findings: &[ForensicFinding],
    kill_chains: &[KillChainMatch],
) -> Vec<ChokePointItem> {
    #[derive(Default)]
    struct Acc {
        total: u64,
        critical: u64,
        high: u64,
        stages: BTreeSet<u8>,
    }
    let mut map: BTreeMap<(String, String), Acc> = BTreeMap::new();
    for f in findings {
        if f.severity < Severity::Medium {
            continue;
        }
        let stage = crate::detectors::killchain::killchain_stage_for_rule(&f.rule_id).0;
        let entities = [
            ("Account", f.actor.as_str()),
            ("Host", f.host.as_str()),
            ("Source IP", f.source_ip.as_str()),
        ];
        for (etype, val) in entities {
            let v = val.trim();
            if v.is_empty() || v == "-" || v.eq_ignore_ascii_case("unknown") {
                continue;
            }
            let e = map.entry((etype.to_string(), v.to_string())).or_default();
            e.total += 1;
            if f.severity == Severity::Critical {
                e.critical += 1;
            } else if f.severity == Severity::High {
                e.high += 1;
            }
            if stage > 0 {
                e.stages.insert(stage);
            }
        }
    }

    let kc_actors: BTreeSet<String> = kill_chains
        .iter()
        .map(|k| k.pivot_value.to_ascii_lowercase())
        .collect();

    let mut items: Vec<ChokePointItem> = map
        .into_iter()
        .map(|((etype, entity), acc)| {
            let kc_bonus = if kc_actors.contains(&entity.to_ascii_lowercase()) {
                300u64
            } else {
                0
            };
            let score = acc.critical * 120 + acc.high * 45 + acc.total * 5 + (acc.stages.len() as u64) * 80 + kc_bonus;
            let (act_en, act_ko) = match etype.as_str() {
                "Account" => (
                    format!("Disable account `{entity}`, revoke Kerberos TGT/sessions, and reset password twice if privileged."),
                    format!("계정 `{entity}` 즉시 비활성화 · Kerberos TGT/세션 회수 · 고권한 계정이면 암호 2회 변경 및 위임/ACL 회수"),
                ),
                "Source IP" => (
                    format!("Block `{entity}` at perimeter firewall/WAF/internal ACL and hunt all hosts contacted by it."),
                    format!("IP `{entity}` 방화벽/WAF/내부 ACL 즉시 차단 및 해당 IP와 통신한 모든 내부 서버 횡적이동 점검"),
                ),
                _ => (
                    format!("Network-isolate host `{entity}`, preserve volatile memory/EVTX, and audit local admin/services/tasks."),
                    format!("서버 `{entity}` 네트워크 격리 · 메모리/EVTX 증거 보전 · 서비스/예약작업/로컬관리자 백도어 제거"),
                ),
            };
            ChokePointItem {
                rank: 0,
                entity_type: etype,
                entity,
                total_findings: acc.total,
                critical_findings: acc.critical,
                linked_stages: acc.stages.len(),
                impact_score: score,
                priority_action_en: act_en,
                priority_action_ko: act_ko,
            }
        })
        .collect();

    items.sort_by(|a, b| {
        b.impact_score
            .cmp(&a.impact_score)
            .then_with(|| b.critical_findings.cmp(&a.critical_findings))
    });
    items.truncate(20);
    for (idx, item) in items.iter_mut().enumerate() {
        item.rank = idx + 1;
    }
    items
}

// =============================================================================
// Complete Inspection Checklist Builder (EVERY Check Executed, Zero Black-Box)
// =============================================================================

/// Build the exhaustive audit checklist showing EVERY check executed across:
/// 1. All on-premises rules in `RULES_CATALOG` (AD, Windows, Exchange, HTTPERR, Linux, DB, Edge/VPN, Infra, IoC)
/// 2. All 241 FDAI `threat_signature_engine` authoritative rules (OWASP/KEV/Sigma/ADCS/K8s/Cloud/OT/AI)
/// 3. All FDAI non-signature behavioral engines (GeoIP/Impossible Travel, First-Seen, Log Silence,
///    Weak Signals, Off-Hours, DNS Entropy/C2 Beaconing, Base64 Deobfuscation, NAT Proxy Gate, Choke Point)
#[must_use]
pub fn build_inspection_checklist(
    domain_counts: &BTreeMap<String, u64>,
    rule_summaries: &[RuleHitSummary],
    geo_anomalies: &[GeoAnomalyRow],
    behavioral_anomalies: &[BehavioralAnomalyRow],
    missing_log_requests_count: u64,
    storylines_count: u64,
    total_events: u64,
) -> Vec<InspectionCheckRow> {
    let hit_map: BTreeMap<&str, u64> = rule_summaries
        .iter()
        .map(|r| (r.rule_id.as_str(), r.count))
        .collect();

    let has_domain = |d: LogDomain| domain_counts.get(d.as_str()).copied().unwrap_or(0) > 0;
    let has_any_events = total_events > 0;
    let has_web = has_domain(LogDomain::IisW3c)
        || has_domain(LogDomain::ExchangeServer)
        || has_domain(LogDomain::HttpErr);
    let has_win_or_ad = has_domain(LogDomain::ActiveDirectory) || has_domain(LogDomain::WindowsEvent);

    let mut rows: Vec<InspectionCheckRow> = Vec::with_capacity(380);

    // 1) All On-Premises Rules Catalog entries (core + extended)
    for meta in all_onprem_rules() {
        let hits = hit_map.get(meta.id).copied().unwrap_or(0);
        let applicable = match meta.domain {
            LogDomain::ActiveDirectory => has_domain(LogDomain::ActiveDirectory) || has_domain(LogDomain::WindowsEvent),
            LogDomain::WindowsEvent => has_win_or_ad,
            LogDomain::ExchangeServer => has_domain(LogDomain::ExchangeServer) || has_domain(LogDomain::IisW3c),
            LogDomain::IisW3c => has_web,
            LogDomain::HttpErr => has_domain(LogDomain::HttpErr),
            LogDomain::LinuxSystem => has_domain(LogDomain::LinuxSystem),
            LogDomain::DatabaseAudit => has_domain(LogDomain::DatabaseAudit) || has_win_or_ad,
            LogDomain::EdgeNetworkVpn => has_domain(LogDomain::EdgeNetworkVpn) || has_web,
            LogDomain::VirtualizationBackup => has_domain(LogDomain::VirtualizationBackup) || has_win_or_ad || has_domain(LogDomain::LinuxSystem),
            LogDomain::ContainerCiCd => has_domain(LogDomain::ContainerCiCd) || has_domain(LogDomain::LinuxSystem),
            LogDomain::GenericOnPrem => has_any_events,
        };
        let status = if hits > 0 {
            "detected"
        } else if applicable {
            "clean"
        } else {
            "log_not_provided"
        };
        rows.push(InspectionCheckRow {
            check_id: meta.id.to_string(),
            source: String::from("OnPrem-DFIR-Rule"),
            domain: meta.domain.as_str().to_string(),
            title_en: meta.title_en.to_string(),
            title_ko: meta.title_ko.to_string(),
            mitre_or_ref: meta.mitre_id.to_string(),
            severity: meta.severity.as_str().to_string(),
            status: status.to_string(),
            hit_count: hits,
            explanation_en: meta.what_en.to_string(),
            explanation_ko: meta.what_ko.to_string(),
        });
    }

    // 2) All 241 FDAI `threat_signature_engine` authoritative rules
    for bank in all_rule_banks() {
        for r in bank {
            let hits = hit_map.get(r.id).copied().unwrap_or(0);
            let applicable = match r.surface {
                ThreatSurface::L7WafHttp | ThreatSurface::DdosVolumetric => has_web || has_domain(LogDomain::EdgeNetworkVpn),
                ThreatSurface::KubernetesSupplyChain => has_domain(LogDomain::ContainerCiCd) || has_domain(LogDomain::LinuxSystem),
                ThreatSurface::EndpointEdrXdr => has_win_or_ad || has_domain(LogDomain::LinuxSystem) || has_domain(LogDomain::DatabaseAudit) || has_domain(LogDomain::VirtualizationBackup),
                ThreatSurface::CloudIam | ThreatSurface::AiLlmMcp | ThreatSurface::Any => has_any_events,
            };
            let status = if hits > 0 {
                "detected"
            } else if applicable {
                "clean"
            } else {
                "log_not_provided"
            };
            rows.push(InspectionCheckRow {
                check_id: r.id.to_string(),
                source: format!("FDAI-{}", r.framework.as_str()),
                domain: r.surface.as_str().to_string(),
                title_en: r.title.to_string(),
                title_ko: format!("[{}] {}", r.standard_ref, r.title),
                mitre_or_ref: format!("{} ({})", r.mitre, r.standard_ref),
                severity: r.severity.as_str().to_string(),
                status: status.to_string(),
                hit_count: hits,
                explanation_en: format!("Evaluated via FDAI Threat Signature Engine ({} / {}).", r.framework.as_str(), r.standard_ref),
                explanation_ko: format!("FDAI 공용 위협 시그니처 엔진({} · {})으로 이중 URL 디코딩·정규화 후 전수 검사 수행.", r.framework.as_str(), r.standard_ref),
            });
        }
    }

    // 3) FDAI Behavioral / Non-Signature Engines (9 checks)
    let count_kind = |k: &str| {
        behavioral_anomalies
            .iter()
            .filter(|b| b.kind == k)
            .count() as u64
    };
    let engine_checks: [(&str, &str, &str, &str, u64, &str, &str); 11] = [
        (
            "ENG-GEOIP-TRAVEL",
            "Offline GeoIP & Impossible Travel",
            "오프라인 GeoIP 국가 분류 & 불가능한 이동(Impossible Travel)",
            "T1078",
            geo_anomalies.len() as u64,
            "Checks public IP RIR/country classification and >900 km/h cross-country travel per account.",
            "외부 공인 IP의 국가/대륙을 오프라인 분류하고, 동일 계정의 물리적 이동 불가능(900km/h 초과) 로그인을 탐지합니다.",
        ),
        (
            "ENG-FIRST-SEEN-5TUPLE",
            "First-Seen 5-Tuple Behavioral Novelty",
            "기준선 외 최초 관측 5-Tuple 이상 행위 탐지",
            "Zero-Day/LotL",
            count_kind("first_seen_5tuple"),
            "Detects previously unseen (actor, action, host, geo, UA/process) sensitive tuples.",
            "기준선에 없던 계정·행위·서버·지역·도구 조합의 민감 행위를 시그니처 없이 탐지합니다.",
        ),
        (
            "ENG-SILENT-DISAPPEAR",
            "Per-Host Security Log Silence / Disappearance",
            "서버별 보안 로그 침묵·중단 탐지 (BYOVD/로그 삭제)",
            "T1562.008",
            count_kind("silent_disappearance"),
            "Flags hosts whose logs went silent >=6h while peer servers continued logging.",
            "동료 서버는 계속 로그를 남기는데 특정 서버만 6시간 이상 로그가 중단된 침묵 이상을 탐지합니다.",
        ),
        (
            "ENG-WEAK-SIGNAL-CHAIN",
            "Multi-Layer Weak-Signal Chain Escalation",
            "다계층 약한 이상 신호 연쇄 결합 추론",
            "Kill-Chain",
            count_kind("weak_signal_chain"),
            "Escalates actors triggering weak signals across >=2 distinct telemetry layers within 4h.",
            "단독으로는 낮아 보이지만 4시간 내 2개 이상 이종 로그 계층에서 결합된 은밀한 침해를 승격 탐지합니다.",
        ),
        (
            "ENG-OFF-HOURS-PRIV",
            "Local Off-Hours Privileged Activity Guard",
            "현지 심야 시간대(00~06시) 고위험 행위 가중 감시",
            "T1078",
            count_kind("off_hours_privileged"),
            "Flags High/Critical findings occurring during local 00:00-06:00 off-hours.",
            "설정된 표준시 기준 심야(00:00~06:00)에 발생한 고위험 침해 행위를 별도 식별합니다.",
        ),
        (
            "ENG-C2-BEACON-ENTROPY",
            "C2 Low-Jitter Beaconing & DNS Tunneling Entropy",
            "C2 주기적 저지터 비커닝 & DNS 터널링 엔트로피 분석",
            "T1071.004",
            count_kind("c2_beaconing") + hit_map.get("NET-DNS-TUNNEL-001").copied().unwrap_or(0),
            "Measures Shannon entropy on DNS labels and interval jitter CV<=15% on outbound contacts.",
            "DNS 서브도메인 Shannon 엔트로피와 외부 통신 주기의 표준편차/지터(<=15%)를 통계 분석합니다.",
        ),
        (
            "ENG-BASE64-DEOBFUSCATE",
            "PowerShell Base64 / UTF-16LE / Gzip Auto-Deobfuscation",
            "PowerShell Base64·UTF-16LE·Gzip 자동 복호화 2차 재스캔",
            "T1027",
            hit_map.get("WIN-PS-DECODED-001").copied().unwrap_or(0),
            "Decodes obfuscated Base64/UTF-16LE/Gzip command payloads and re-scans all 241 signatures.",
            "난독화된 Base64/UTF-16LE/Gzip 명령을 자동 복호화하여 241개 시그니처로 2차 재탐지합니다.",
        ),
        (
            "ENG-CHOKE-CUSTODY",
            "Attack-Path Choke Point & SHA-256 Chain-of-Custody",
            "최소 차단 병목(Choke Point) 산출 & 증거 SHA-256 무결성",
            "Forensics",
            0,
            "Computes SHA-256 digest per input file and ranks top entities whose isolation halts spread.",
            "입력 로그 파일별 SHA-256 해시를 기록하고, 즉시 격리 시 확산을 가장 크게 막는 핵심 계정/호스트/IP를 도출합니다.",
        ),
        (
            "ENG-CORROBORATION-GAP",
            "Evidence-Gap Corroboration & Missing Log Inference",
            "증거 공백 교차 검증 & 누락 추가 로그 자동 추론 (12개 시나리오)",
            "DFIR-Corroboration",
            missing_log_requests_count,
            "Cross-checks detected threats against supplied log channels and requests missing target-host/OS/DC/Firewall logs.",
            "탐지된 침해 징후와 입력된 로그 채널을 교차 대조하여 부족한 연관 서버·OS·DC·방화벽 로그 수집을 자동 요청합니다.",
        ),
        (
            "ENG-STORYLINE-RECON",
            "Multi-Host Incident Storyline & Actionable IoC Extraction",
            "다중 호스트 공격 스토리라인 자동 재구성 & 차단용 IoC 추출",
            "Kill-Chain",
            storylines_count,
            "Clusters correlated alerts by attacker pivot into Patient Zero, Dwell Time, attack path chains, and containment IoCs.",
            "공격자 피벗 단위로 최초 침투 서버·체류 시간·공격 경로(A->B->C)를 스토리라인으로 재구성하고 즉시 차단 IoC를 추출합니다.",
        ),
        (
            "ENG-WIN-FW-PSHIST",
            "Windows Firewall (pfirewall.log), PSReadLine History & Netstat Triage",
            "Windows 방화벽(pfirewall)·PowerShell 히스토리·Netstat 아티팩트 분석",
            "T1059.001 / T1046",
            hit_map.get("NET-SUSPICIOUS-C2-PORT-003").copied().unwrap_or(0),
            "Parses Windows Defender Firewall logs, ConsoleHost_history.txt, and netstat snapshots for C2 ports and command history.",
            "Windows 방화벽 로그(pfirewall.log), PowerShell 명령 히스토리, netstat 스냅샷에서 리버스셸 포트와 침해 명령을 탐지합니다.",
        ),
    ];

    for (id, en, ko, mitre, hits, exp_en, exp_ko) in engine_checks {
        let status = if hits > 0 {
            "detected"
        } else if has_any_events {
            "clean"
        } else {
            "log_not_provided"
        };
        rows.push(InspectionCheckRow {
            check_id: id.to_string(),
            source: String::from("FDAI-Behavioral-Engine"),
            domain: String::from("cross_domain"),
            title_en: en.to_string(),
            title_ko: ko.to_string(),
            mitre_or_ref: mitre.to_string(),
            severity: String::from("high"),
            status: status.to_string(),
            hit_count: hits,
            explanation_en: exp_en.to_string(),
            explanation_ko: exp_ko.to_string(),
        });
    }

    // Sort: Detected first (by hit_count desc), then Clean, then Log-Not-Provided
    rows.sort_by(|a, b| {
        let rank = |s: &str| match s {
            "detected" => 0u8,
            "clean" => 1u8,
            _ => 2u8,
        };
        rank(&a.status)
            .cmp(&rank(&b.status))
            .then_with(|| b.hit_count.cmp(&a.hit_count))
            .then_with(|| a.check_id.cmp(&b.check_id))
    });
    rows
}

fn has_base64_candidate_run(s: &str) -> bool {
    let mut run = 0usize;
    let mut has_upper = false;
    let mut has_lower = false;
    let mut has_digit = false;
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=' {
            run += 1;
            has_upper |= b.is_ascii_uppercase();
            has_lower |= b.is_ascii_lowercase();
            has_digit |= b.is_ascii_digit();
            if run >= 28 && has_upper && has_lower && (has_digit || b == b'=') {
                return true;
            }
        } else {
            run = 0;
            has_upper = false;
            has_lower = false;
            has_digit = false;
        }
    }
    false
}

fn truncate_snippet(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}
