//! Data-driven v4 Excel sheets:
//! - `추가로그_요청` (`Missing_Log_Requests`): concrete corroboration requests when evidence gaps exist.
//! - `공격_스토리라인` (`Incident_Storyline`): reconstructed multi-host incident timelines & attack paths.
//! - `추출_IoC_차단목록` (`Extracted_IoCs`): deduplicated containment IoCs for Firewall / AD / EDR.
//!
//! Strictly conditional: the workbook builder includes each sheet ONLY when it has >= 1 row.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};

use crate::glossary::{
    ordered_glossary_entries, summarize_affected_servers, summarize_analyzed_logs,
    ServerStatusLevel,
};
use crate::model::{OnPremAnalysisReport, Severity};
use crate::rules_catalog::lookup_rule_display;
use crate::xlsx_report::sheets_audit::sanitize_excel_text;
use crate::xlsx_report::{col, Masker};

/// Conditional Sheet: Missing Corroborating Log Requests (included only when evidence gaps exist).
pub(crate) fn build_missing_log_requests_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let crit_cnt = report
        .missing_log_requests
        .iter()
        .filter(|r| r.priority == "CRITICAL")
        .count();

    let rows: Vec<Vec<CellValue>> = report
        .missing_log_requests
        .iter()
        .map(|req| {
            let trigger = match loc {
                WorkbookLocale::Ko => &req.trigger_summary_ko,
                WorkbookLocale::En => &req.trigger_summary_en,
            };
            let missing_type = match loc {
                WorkbookLocale::Ko => &req.missing_log_type_ko,
                WorkbookLocale::En => &req.missing_log_type_en,
            };
            let purpose = match loc {
                WorkbookLocale::Ko => &req.forensic_purpose_ko,
                WorkbookLocale::En => &req.forensic_purpose_en,
            };
            let hosts_joined = req
                .target_hosts
                .iter()
                .map(|h| {
                    if h.starts_with('(') {
                        h.clone()
                    } else {
                        masker.mask_host(h)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let paths_joined = req.expected_paths.join(" | ");

            vec![
                CellValue::text(req.priority.clone()),
                CellValue::text(sanitize_excel_text(&req.gap_id, 48)),
                CellValue::text(sanitize_excel_text(missing_type, 240)),
                CellValue::text(sanitize_excel_text(&hosts_joined, 220)),
                CellValue::text(sanitize_excel_text(trigger, 420)),
                CellValue::text(sanitize_excel_text(purpose, 420)),
                CellValue::text(sanitize_excel_text(&paths_joined, 420)),
                CellValue::text(sanitize_excel_text(&req.collection_command, 420)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("missing_log_requests"),
        name: loc
            .pick("Missing_Log_Requests", "추가로그_요청")
            .to_string(),
        title: loc
            .pick(
                "Additional Log Collection Requests (Corroboration & Blind-Spot Closure)",
                "추가 수집이 필요한 교차 검증 로그 요청 (증거 공백 해소 가이드)",
            )
            .to_string(),
        description: format!(
            "{} | {}: {} ({} CRITICAL)",
            loc.pick(
                "Collect the listed logs read-only and re-run fdai-log-win to merge & confirm full attack scope",
                "아래 로그를 읽기전용으로 추가 확보해 fdai-log-win에 함께 넣으면 기존 로그와 통합 재분석되어 침해 전모가 확정됩니다",
            ),
            loc.pick("Requests", "요청 건수"),
            report.missing_log_requests.len(),
            crit_cnt
        ),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Priority", "우선순위"), ColumnKind::StatusBadge, 12.0, 16.0, false, ColumnTotal::Count),
            col(loc.pick("Gap ID", "공백 ID"), ColumnKind::Text, 24.0, 30.0, false, ColumnTotal::None),
            col(loc.pick("Required Additional Logs", "필요한 추가 로그"), ColumnKind::Text, 30.0, 46.0, true, ColumnTotal::None),
            col(loc.pick("Target Server(s)", "수집 대상 서버"), ColumnKind::Text, 24.0, 36.0, true, ColumnTotal::None),
            col(loc.pick("Why Needed (Trigger)", "요청 근거 (탐지된 이상)"), ColumnKind::Text, 36.0, 56.0, true, ColumnTotal::None),
            col(loc.pick("What This Confirms", "확보 시 확인 가능한 사항"), ColumnKind::Text, 36.0, 54.0, true, ColumnTotal::None),
            col(loc.pick("Default Log Path(s)", "기본 로그 경로"), ColumnKind::Text, 34.0, 52.0, true, ColumnTotal::None),
            col(loc.pick("Read-Only Collection Command", "읽기전용 수집 명령어"), ColumnKind::Text, 38.0, 62.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Conditional Sheet: Reconstructed Multi-Host Incident Storylines (only when incidents exist).
pub(crate) fn build_incident_storyline_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .incident_storylines
        .iter()
        .map(|st| {
            let masked_hosts = st
                .blast_radius_hosts
                .iter()
                .map(|h| masker.mask_host(h))
                .collect::<Vec<_>>()
                .join(", ");
            let masked_actors = st
                .involved_actors
                .iter()
                .map(|a| masker.mask_account(a))
                .collect::<Vec<_>>()
                .join(", ");
            let masked_ips = st
                .involved_ips
                .iter()
                .map(|ip| masker.mask_ip(ip))
                .collect::<Vec<_>>()
                .join(", ");
            let masked_chain = st
                .attack_path_chain
                .split(" -> ")
                .map(|node| {
                    if node.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ':') {
                        masker.mask_ip(node)
                    } else {
                        masker.mask_host(node)
                    }
                })
                .collect::<Vec<_>>()
                .join(" -> ");
            let narrative = match loc {
                WorkbookLocale::Ko => &st.narrative_ko,
                WorkbookLocale::En => &st.narrative_en,
            };
            let conf_label = match (loc, st.confidence.as_str()) {
                (WorkbookLocale::Ko, "CONFIRMED") => "확실 (CONFIRMED)",
                (WorkbookLocale::Ko, "LIKELY") => "높음 (LIKELY)",
                (WorkbookLocale::Ko, _) => "의심 (SUSPECTED)",
                (WorkbookLocale::En, other) => other,
            };

            vec![
                CellValue::text(st.incident_id.clone()),
                CellValue::text(conf_label),
                CellValue::text(st.severity.label(loc)),
                CellValue::text(sanitize_excel_text(&masked_chain, 220)),
                CellValue::text(sanitize_excel_text(&masker.mask_host(&st.patient_zero_host), 80)),
                CellValue::text(sanitize_excel_text(&st.patient_zero_time_utc, 40)),
                CellValue::text(sanitize_excel_text(&st.last_activity_utc, 40)),
                CellValue::Float(st.dwell_time_hours),
                CellValue::Integer(st.finding_count as i64),
                CellValue::text(sanitize_excel_text(&masked_hosts, 220)),
                CellValue::text(sanitize_excel_text(&masked_actors, 220)),
                CellValue::text(sanitize_excel_text(&masked_ips, 180)),
                CellValue::text(sanitize_excel_text(&st.stages_observed.join(" -> "), 220)),
                CellValue::text(sanitize_excel_text(narrative, 600)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("incident_storylines"),
        name: loc
            .pick("Incident_Storyline", "공격_스토리라인")
            .to_string(),
        title: loc
            .pick(
                "Reconstructed Multi-Host Incident Storylines (Patient Zero, Path & Dwell Time)",
                "다중 서버 공격 스토리라인 자동 재구성 (최초 침투 · 확산 경로 · 체류 시간)",
            )
            .to_string(),
        description: loc
            .pick(
                "Chronological attack narratives clustered by attacker IP/account pivot across all supplied logs",
                "수집된 전체 로그에서 공격자 IP·계정 피벗 기준으로 최초 침투부터 측면 이동·영향 단계까지 사건 흐름을 재구성한 요약입니다",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Incident ID", "사건 ID"), ColumnKind::Text, 12.0, 16.0, false, ColumnTotal::Count),
            col(loc.pick("Confidence", "확신도"), ColumnKind::StatusBadge, 16.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Max Severity", "최고 심각도"), ColumnKind::StatusBadge, 14.0, 18.0, false, ColumnTotal::None),
            col(loc.pick("Attack Path Chain", "공격 확산 경로"), ColumnKind::Text, 30.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("Patient Zero Host", "최초 침투 추정 서버"), ColumnKind::Text, 20.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("First Seen", "최초 관측 시각"), ColumnKind::Text, 22.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Last Seen", "최종 관측 시각"), ColumnKind::Text, 22.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Dwell (Hours)", "체류 시간(h)"), ColumnKind::Decimal, 13.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Alerts", "연관 경보 수"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("Blast Radius Hosts", "영향 서버 목록"), ColumnKind::Text, 24.0, 38.0, true, ColumnTotal::None),
            col(loc.pick("Involved Accounts", "연루 계정"), ColumnKind::Text, 24.0, 36.0, true, ColumnTotal::None),
            col(loc.pick("Involved IPs", "연루 IP"), ColumnKind::Text, 22.0, 32.0, true, ColumnTotal::None),
            col(loc.pick("Kill-Chain Stages", "관측 공격 단계"), ColumnKind::Text, 28.0, 44.0, true, ColumnTotal::None),
            col(loc.pick("Incident Narrative", "사건 전모 요약"), ColumnKind::Text, 46.0, 68.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Conditional Sheet: Actionable Extracted IoCs for Firewall / AD / EDR Containment.
pub(crate) fn build_extracted_iocs_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .extracted_iocs
        .iter()
        .map(|ioc| {
            let masked_val = match ioc.ioc_type.as_str() {
                "IP" => masker.mask_ip(&ioc.value),
                "ACCOUNT" => masker.mask_account(&ioc.value),
                "HOST" => masker.mask_host(&ioc.value),
                _ => ioc.value.clone(),
            };
            let masked_hosts = ioc
                .related_hosts
                .iter()
                .map(|h| masker.mask_host(h))
                .collect::<Vec<_>>()
                .join(", ");
            let action = match loc {
                WorkbookLocale::Ko => &ioc.recommended_action_ko,
                WorkbookLocale::En => &ioc.recommended_action_en,
            };
            let sev_str = match ioc.severity {
                Severity::Critical => loc.pick("CRITICAL", "긴급 (CRITICAL)"),
                Severity::High => loc.pick("HIGH", "높음 (HIGH)"),
                Severity::Medium => loc.pick("MEDIUM", "보통 (MEDIUM)"),
                Severity::Low => loc.pick("LOW", "낮음 (LOW)"),
            };
            vec![
                CellValue::text(ioc.ioc_type.clone()),
                CellValue::text(sanitize_excel_text(&masked_val, 220)),
                CellValue::text(sev_str),
                CellValue::Integer(ioc.hit_count as i64),
                CellValue::text(sanitize_excel_text(&ioc.first_seen_utc, 40)),
                CellValue::text(sanitize_excel_text(&ioc.last_seen_utc, 40)),
                CellValue::text(sanitize_excel_text(&ioc.related_rules.join(", "), 200)),
                CellValue::text(sanitize_excel_text(&masked_hosts, 180)),
                CellValue::text(sanitize_excel_text(action, 360)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("extracted_iocs"),
        name: loc
            .pick("Extracted_IoCs", "추출_IoC_차단목록")
            .to_string(),
        title: loc
            .pick(
                "Actionable Indicators of Compromise (Firewall / AD / EDR Containment List)",
                "즉시 차단 · 조사 대상 IoC 목록 (방화벽 · AD · EDR 입력용)",
            )
            .to_string(),
        description: loc
            .pick(
                "Deduplicated malicious IPs, compromised accounts, webshell URIs, C2 domains, and affected hosts ranked by severity",
                "탐지된 악성 IP, 침해 의심 계정, 웹쉘 URI, C2 도메인 및 피해 서버를 중복 제거해 위험도 순으로 정리한 차단/격리 목록입니다",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col(loc.pick("IoC Type", "IoC 유형"), ColumnKind::StatusBadge, 16.0, 22.0, false, ColumnTotal::Count),
            col(loc.pick("Indicator Value", "침해 지표 값"), ColumnKind::Text, 28.0, 44.0, true, ColumnTotal::None),
            col(loc.pick("Severity", "위험도"), ColumnKind::StatusBadge, 15.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Hits", "탐지 횟수"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("First Seen", "최초 관측"), ColumnKind::Text, 22.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Last Seen", "최종 관측"), ColumnKind::Text, 22.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Trigger Rules", "근거 규칙"), ColumnKind::Text, 26.0, 42.0, true, ColumnTotal::None),
            col(loc.pick("Observed Hosts", "관측 서버"), ColumnKind::Text, 22.0, 34.0, true, ColumnTotal::None),
            col(loc.pick("Immediate Containment Action", "권장 즉시 조치"), ColumnKind::Text, 38.0, 58.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Top Executive Sheet: Server-by-server security status, key problems, and immediate action.
pub(crate) fn build_server_overview_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> Option<DetailSheetSpec> {
    let srv_rows = summarize_affected_servers(report, masker, loc);
    if srv_rows.is_empty() {
        return None;
    }
    let log_groups = summarize_analyzed_logs(report, loc);
    let log_summary = if log_groups.is_empty() {
        format!("{} files", report.files_scanned)
    } else {
        log_groups
            .iter()
            .take(5)
            .map(|g| format!("{} {}개", g.label, g.file_count))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let urgent_cnt = srv_rows
        .iter()
        .filter(|s| matches!(s.status, ServerStatusLevel::Critical | ServerStatusLevel::High))
        .count();

    let rows: Vec<Vec<CellValue>> = srv_rows
        .iter()
        .map(|s| {
            vec![
                CellValue::text(sanitize_excel_text(&s.host_display, 80)),
                CellValue::text(s.status.label(loc)),
                CellValue::Integer(s.risk_score as i64),
                CellValue::Integer(s.critical_hits as i64),
                CellValue::Integer(s.high_hits as i64),
                CellValue::Integer(s.medium_hits as i64),
                CellValue::text(sanitize_excel_text(&s.issue_summary, 420)),
                CellValue::text(sanitize_excel_text(&s.top_patterns, 280)),
                CellValue::text(sanitize_excel_text(&s.first_action, 400)),
            ]
        })
        .collect();

    Some(DetailSheetSpec {
        id: String::from("server_overview"),
        name: loc
            .pick("01_Server_Summary", "01_서버별_문제요약")
            .to_string(),
        title: loc
            .pick(
                "Server-by-Server Security Status & Key Problems",
                "분석 대상 서버별 보안 상태 및 핵심 문제 요약",
            )
            .to_string(),
        description: match loc {
            WorkbookLocale::Ko => format!(
                "분석 로그: {log_summary} (총 {}대 서버 중 {}대 조치·점검 필요)",
                srv_rows.len(),
                urgent_cnt
            ),
            WorkbookLocale::En => format!(
                "Analyzed logs: {log_summary} ({} of {} server(s) require action or investigation)",
                urgent_cnt,
                srv_rows.len()
            ),
        },
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Server / Host", "서버명 (호스트)"), ColumnKind::Text, 22.0, 32.0, false, ColumnTotal::Count),
            col(loc.pick("Status", "진단 상태"), ColumnKind::StatusBadge, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Risk (0-100)", "위험도"), ColumnKind::Integer, 12.0, 14.0, false, ColumnTotal::None),
            col(loc.pick("CRITICAL", "긴급"), ColumnKind::Integer, 10.0, 12.0, false, ColumnTotal::Sum),
            col(loc.pick("HIGH", "높음"), ColumnKind::Integer, 10.0, 12.0, false, ColumnTotal::Sum),
            col(loc.pick("MEDIUM", "보통"), ColumnKind::Integer, 10.0, 12.0, false, ColumnTotal::Sum),
            col(loc.pick("Key Problem Summary", "확인된 핵심 문제"), ColumnKind::Text, 42.0, 62.0, true, ColumnTotal::None),
            col(loc.pick("Detected Attack Patterns", "주요 탐지 공격 패턴"), ColumnKind::Text, 30.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("Recommended First Action", "최우선 권장 조치"), ColumnKind::Text, 40.0, 60.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    })
}

/// Conditional Sheet: Invariant Defense 4-State Proof-Carrying Verdicts & Min-Cut Containment.
pub(crate) fn build_invariant_defense_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let sd = &report.invariant_defense;
    let mut rows: Vec<Vec<CellValue>> = sd
        .consolidated_incidents
        .iter()
        .map(|inc| {
            let cut_summary = inc.containment_plan.as_ref().map_or_else(
                || String::from("-"),
                |p| {
                    let edges: Vec<String> = p
                        .cuts
                        .iter()
                        .map(|c| format!("{}->{} ({})", c.source_node, c.target_node, c.action_kind))
                        .collect();
                    format!(
                        "[dinic={}] {} (residual_paths={})",
                        p.is_global_dinic_min_cut,
                        edges.join(" | "),
                        p.residual_attack_paths_after
                    )
                },
            );
            let nar = match loc {
                WorkbookLocale::Ko => &inc.narrative_ko,
                WorkbookLocale::En => &inc.narrative_en,
            };
            vec![
                CellValue::text(sanitize_excel_text(&inc.incident_id, 40)),
                CellValue::text(String::from(inc.decision.epistemic_code())),
                CellValue::text(sanitize_excel_text(&masker.mask_account(&inc.root_cause_pivot), 80)),
                CellValue::text(sanitize_excel_text(&masker.mask_host(&inc.patient_zero_entity), 80)),
                CellValue::Integer(inc.proof_witnesses.len() as i64),
                CellValue::Integer(inc.merged_raw_signal_count as i64),
                CellValue::text(sanitize_excel_text(&cut_summary, 280)),
                CellValue::text(sanitize_excel_text(nar, 420)),
            ]
        })
        .collect();

    for bs in &sd.blind_spots {
        let rat = match loc {
            WorkbookLocale::Ko => &bs.rationale_ko,
            WorkbookLocale::En => &bs.rationale_en,
        };
        rows.push(vec![
            CellValue::text(sanitize_excel_text(&bs.blind_spot_id, 40)),
            CellValue::text(String::from("OBSERVABILITY_BLIND_SPOT")),
            CellValue::text(String::from("-")),
            CellValue::text(sanitize_excel_text(&masker.mask_host(&bs.scope_entity), 80)),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::text(sanitize_excel_text(&bs.recommended_observer_or_canary, 280)),
            CellValue::text(sanitize_excel_text(rat, 420)),
        ]);
    }

    DetailSheetSpec {
        id: String::from("invariant_defense"),
        name: loc.pick("Invariant_Verdict", "불변식판정").to_string(),
        title: loc
            .pick(
                "Invariant Defense — Proof-Carrying 4-State Verdicts & Min-Cut Containment",
                "불변식 기반 정밀 탐지 — 증명서 기반 4상태 판정 및 최소 차단 경로",
            )
            .to_string(),
        description: format!(
            "PROVEN_VIOLATION={} · EPISTEMIC_INCONCLUSIVE={} · PROVEN_BENIGN={} · BLIND_SPOT={} · W1={:.2} · Canaries={} · FormalInvariants={}",
            sd.confirmed_attack_count,
            sd.abstained_probe_count,
            sd.refuted_benign_count,
            sd.blind_spot_count,
            sd.topology_betti.exact_wasserstein_1_distance,
            sd.stackelberg_canaries.len(),
            sd.formal_invariants_hold
        ),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Incident ID", "인시던트 ID"), ColumnKind::Text, 18.0, 24.0, false, ColumnTotal::Count),
            col(loc.pick("4-State Verdict", "4상태 판정"), ColumnKind::StatusBadge, 24.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Root-Cause Pivot", "근본원인 피벗"), ColumnKind::Text, 22.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("Patient Zero", "최초 감염 지점"), ColumnKind::Text, 22.0, 30.0, false, ColumnTotal::None),
            col(loc.pick("Proof Witnesses", "증명서 수"), ColumnKind::Integer, 12.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Merged Signals", "병합 원시신호"), ColumnKind::Integer, 12.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Min-Cut Plan", "최소 차단 계획"), ColumnKind::Text, 38.0, 56.0, true, ColumnTotal::None),
            col(loc.pick("Proof-Carrying Summary", "증명 요약"), ColumnKind::Text, 46.0, 68.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Conditional Sheet: Correlated Security Incidents & Response Guide.
pub(crate) fn build_ontology_inference_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .ontology_inference
        .episodes
        .iter()
        .map(|ep| {
            let masked_pivot = match ep.pivot_mask_kind.as_str() {
                "IP" => masker.mask_ip(&ep.pivot_token),
                "USER" => masker.mask_account(&ep.pivot_token),
                "HOST" => masker.mask_host(&ep.pivot_token),
                _ => ep.pivot_token.clone(),
            };
            let masked_hosts = ep
                .affected_hosts
                .iter()
                .map(|h| masker.mask_host(h))
                .collect::<Vec<_>>()
                .join(", ");
            let status_lbl = match loc {
                WorkbookLocale::Ko => ep.epistemic_status.label_ko(),
                WorkbookLocale::En => ep.epistemic_status.label_en(),
            };
            let pattern_summary = ep
                .rule_ids
                .iter()
                .take(3)
                .map(|rid| {
                    let (t_en, t_ko, _, _, _) = lookup_rule_display(rid);
                    format!("[{rid}] {}", loc.pick(&t_en, &t_ko))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let rationale = loc.pick(&ep.verification_rationale_en, &ep.verification_rationale_ko);
            let action = loc.pick(&ep.recommended_first_step_en, &ep.recommended_first_step_ko);
            vec![
                CellValue::text(ep.episode_id.clone()),
                CellValue::text(status_lbl),
                CellValue::Integer(ep.risk_score as i64),
                CellValue::text(ep.severity.as_str().to_ascii_uppercase()),
                CellValue::text(sanitize_excel_text(&masked_pivot, 120)),
                CellValue::text(sanitize_excel_text(&masked_hosts, 180)),
                CellValue::Integer(ep.raw_alert_count as i64),
                CellValue::text(sanitize_excel_text(&pattern_summary, 320)),
                CellValue::text(sanitize_excel_text(rationale, 400)),
                CellValue::text(sanitize_excel_text(action, 400)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("ontology_inference"),
        name: loc
            .pick("Correlated_Incidents", "연관사건_분석")
            .to_string(),
        title: loc
            .pick(
                "Correlated Security Incidents & Response Guide",
                "연관 보안 사건 분석 및 대응 가이드",
            )
            .to_string(),
        description: loc
            .pick(
                &report.ontology_inference.quality_summary_en,
                &report.ontology_inference.quality_summary_ko,
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col(loc.pick("Incident ID", "사건 ID"), ColumnKind::StatusBadge, 13.0, 16.0, false, ColumnTotal::Count),
            col(loc.pick("Assessment Status", "진단 상태"), ColumnKind::StatusBadge, 24.0, 32.0, true, ColumnTotal::None),
            col(loc.pick("Risk (0-100)", "위험도"), ColumnKind::Integer, 10.0, 13.0, false, ColumnTotal::None),
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 12.0, 15.0, false, ColumnTotal::None),
            col(loc.pick("Key Subject", "핵심 행위 주체"), ColumnKind::Text, 22.0, 32.0, true, ColumnTotal::None),
            col(loc.pick("Affected Servers", "영향 서버"), ColumnKind::Text, 22.0, 34.0, true, ColumnTotal::None),
            col(loc.pick("Matched Events", "연관 이벤트"), ColumnKind::Integer, 12.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Detected Attack Patterns", "주요 탐지 공격 패턴"), ColumnKind::Text, 32.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("Assessment Details", "분석 판정 근거"), ColumnKind::Text, 40.0, 58.0, true, ColumnTotal::None),
            col(loc.pick("Recommended First Action", "최우선 권장 조치"), ColumnKind::Text, 40.0, 58.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Always-Included Reference Sheet: Plain-Language Security Terms, Attack Patterns & Key Event IDs.
pub(crate) fn build_security_glossary_sheet(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let entries = ordered_glossary_entries(report);
    let rows: Vec<Vec<CellValue>> = entries
        .into_iter()
        .map(|(entry, is_detected)| {
            let rel_badge = if is_detected {
                loc.pick("DETECTED IN RUN", "이번 분석 탐지")
            } else {
                loc.pick("REFERENCE", "기본 해설")
            };
            vec![
                CellValue::text(loc.pick(entry.category_en, entry.category_ko)),
                CellValue::text(rel_badge),
                CellValue::text(loc.pick(entry.term_en, entry.term_ko)),
                CellValue::text(sanitize_excel_text(loc.pick(entry.summary_en, entry.summary_ko), 500)),
                CellValue::text(sanitize_excel_text(loc.pick(entry.risk_en, entry.risk_ko), 400)),
                CellValue::text(sanitize_excel_text(loc.pick(entry.action_en, entry.action_ko), 420)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("security_glossary"),
        name: loc
            .pick("Security_Glossary", "보안용어_패턴해설")
            .to_string(),
        title: loc
            .pick(
                "Security Terms, Attack Patterns & Key Windows Event ID Reference",
                "주요 보안 용어 · 공격 패턴 · 핵심 Windows 이벤트 ID 상세 해설",
            )
            .to_string(),
        description: loc
            .pick(
                "Plain-language explanations of report terms, attack patterns, and key Windows Event IDs. Patterns observed in this run appear near the top.",
                "보고서에 등장하는 보안 전문 용어, 온프레미스 공격 기법, 핵심 이벤트 ID의 의미와 확인 방법을 쉽게 정리했습니다. 이번 분석에서 탐지된 항목이 상단에 표시됩니다.",
            )
            .to_string(),
        category: SheetCategory::Inventory,
        columns: vec![
            col(loc.pick("Category", "분류"), ColumnKind::Text, 18.0, 24.0, false, ColumnTotal::Count),
            col(loc.pick("Relevance", "분석 연관"), ColumnKind::StatusBadge, 16.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Term / Attack Pattern", "용어 · 공격 패턴"), ColumnKind::Text, 28.0, 42.0, true, ColumnTotal::None),
            col(loc.pick("Plain-Language Explanation", "상세 설명 (무엇인가)"), ColumnKind::Text, 44.0, 64.0, true, ColumnTotal::None),
            col(loc.pick("Risk & Impact", "위험성 및 영향"), ColumnKind::Text, 36.0, 54.0, true, ColumnTotal::None),
            col(loc.pick("Verification & Response", "확인 및 대응 방법"), ColumnKind::Text, 38.0, 56.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}
