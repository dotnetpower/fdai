//! Executive & DFIR Analyst Excel (`.xlsx`) workbook builder for `fdai-log-win`.
//!
//! Produces a multi-worksheet, styled, formula-injection-safe `.xlsx` report using
//! `fdai-contracts::xlsx_workbook::WorkbookSpec` and `fdai-xlsx-export::render_xlsx_bytes`:
//! - Tab 0: Executive Breach Summary (Verdict, 8 KPI Cards, Highlights, Native Charts, TOC)
//! - Sheet 1: Findings & Plain-Language Explanations (What, Impact, False-Positive Check, Remediation)
//! - Sheet 2: Multi-Stage Kill-Chain Correlation
//! - Sheet 3: Chronological Forensic Timeline (with EventRecordID / Line pointers)
//! - Sheet 4: Suspect Hosts Risk Ranking
//! - Sheet 5: Suspect Accounts & Source IPs (Public vs Private tagging)
//! - Sheet 6: Prioritized Incident Response Remediation Plan
//! - Sheet 7: Daily Trend & Log Coverage / File Inventory
//! - Sheet 8: DFIR Glossary & Windows Event ID / Exchange Exploit Reference Guide
#![forbid(unsafe_code)]
#![deny(clippy::all)]

mod sheets_audit;
mod sheets_forensic;
mod sheets_integrity;
mod sheets_v4;
mod sheets_web;

use std::collections::BTreeSet;

use fdai_contracts::xlsx_workbook::{
    CellValue, ChartKind, ChartSeriesSpec, ChartSpec, ColumnKind, ColumnSpec, ColumnTotal,
    DetailSheetSpec, HighlightItem, KpiCardSpec, KpiValueSource, MeasurementState, SheetCategory,
    SummarySpec, Tone, ValueFormat, WorkbookLocale, WorkbookMeta, WorkbookSpec,
    XLSX_WORKBOOK_SPEC_SCHEMA_VERSION,
};
use fdai_xlsx_export::{render_xlsx_bytes, RenderedWorkbook};
use ring::hmac;

use crate::model::{
    BreachVerdict, ForensicFinding, MaskScope, OnPremAnalysisReport, Severity,
};
use crate::rules_catalog::{lookup_rule, lookup_rule_display};
use crate::time_util::unix_ms_to_iso_utc;

/// Options controlling Excel report localization and granular PII masking.
#[derive(Clone, Debug)]
pub struct XlsxReportOptions {
    pub locale: WorkbookLocale,
    /// Granular IP / account pseudonymization scope (`None`, `All`, `IpOnly`, `AccountOnly`).
    pub mask_scope: MaskScope,
    pub max_timeline_rows: usize,
    pub scope_label: Option<String>,
}

impl Default for XlsxReportOptions {
    fn default() -> Self {
        Self {
            locale: WorkbookLocale::Ko,
            mask_scope: MaskScope::None,
            max_timeline_rows: 5_000,
            scope_label: None,
        }
    }
}

pub(crate) struct Masker {
    scope: MaskScope,
    key: hmac::Key,
}

impl Masker {
    pub(crate) fn new(scope: MaskScope, seed_rows: u64) -> Self {
        let mut key_bytes = [0u8; 32];
        let pid = std::process::id().to_le_bytes();
        let rc = seed_rows.to_le_bytes();
        for i in 0..8 {
            key_bytes[i] = pid[i % 4] ^ 0x5a;
            key_bytes[8 + i] = rc[i] ^ 0xa5;
            key_bytes[16 + i] = rc[7 - i].wrapping_add(i as u8 * 17);
            key_bytes[24 + i] = pid[3 - (i % 4)] ^ rc[i];
        }
        Self {
            scope,
            key: hmac::Key::new(hmac::HMAC_SHA256, &key_bytes),
        }
    }

    pub(crate) fn mask_token(&self, prefix: &str, raw: &str) -> String {
        let clean = raw.trim();
        if clean.is_empty() || clean == "-" {
            return String::from("-");
        }
        let should_mask = match prefix {
            "IP" => self.scope.mask_ips(),
            "USER" => self.scope.mask_accounts(),
            "HOST" => self.scope == MaskScope::All,
            _ => self.scope.is_active(),
        };
        if !should_mask {
            return clean.to_string();
        }
        let tag = hmac::sign(&self.key, clean.to_ascii_lowercase().as_bytes());
        let bytes = tag.as_ref();
        format!(
            "{prefix}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]
        )
    }

    pub(crate) fn mask_ip(&self, raw: &str) -> String {
        self.mask_token("IP", raw)
    }

    pub(crate) fn mask_account(&self, raw: &str) -> String {
        self.mask_token("USER", raw)
    }

    pub(crate) fn mask_host(&self, raw: &str) -> String {
        self.mask_token("HOST", raw)
    }

    /// Redact any known IP / account / host substrings embedded inside free-text narratives.
    pub(crate) fn redact_text(
        &self,
        raw: &str,
        known_ips: &[String],
        known_accounts: &[String],
        known_hosts: &[String],
    ) -> String {
        if !self.scope.is_active() || raw.is_empty() {
            return raw.to_string();
        }
        let mut out = raw.to_string();
        if self.scope.mask_ips() {
            for ip in known_ips {
                let t = ip.trim();
                if t.len() >= 7 && out.contains(t) {
                    out = out.replace(t, &self.mask_ip(t));
                }
            }
        }
        if self.scope.mask_accounts() {
            for acc in known_accounts {
                let t = acc.trim();
                if t.len() >= 3 && out.contains(t) {
                    out = out.replace(t, &self.mask_account(t));
                }
            }
        }
        if self.scope == MaskScope::All {
            for h in known_hosts {
                let t = h.trim();
                if t.len() >= 3 && out.contains(t) {
                    out = out.replace(t, &self.mask_host(t));
                }
            }
        }
        out
    }

    fn mask_list(&self, prefix: &str, items: &BTreeSet<String>, cap: usize) -> String {
        if items.is_empty() {
            return String::from("-");
        }
        items
            .iter()
            .take(cap)
            .map(|s| self.mask_token(prefix, s))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Build a validated [`WorkbookSpec`] from an [`OnPremAnalysisReport`].
pub fn build_onprem_xlsx_spec(
    report: &OnPremAnalysisReport,
    opts: &XlsxReportOptions,
) -> Result<WorkbookSpec, String> {
    let loc = opts.locale;
    let masker = Masker::new(opts.mask_scope, report.total_events_seen);

    // Build strictly data-driven worksheets: ZERO meaningless empty sheets!
    // Always include the Full Security Inspection Checklist (`검사_체크리스트`) and
    // Evidence Chain-of-Custody (`증거_파일현황`), plus only those domain/forensic sheets
    // that actually contain observed data or detections.
    let mut sheets: Vec<DetailSheetSpec> = Vec::new();

    // Put the server-by-server problem overview right at the front for immediate readability.
    if let Some(srv_sheet) = sheets_v4::build_server_overview_sheet(report, &masker, loc) {
        sheets.push(srv_sheet);
    }
    if sheets_integrity::has_integrity_content(report) {
        sheets.push(sheets_integrity::build_evidence_integrity_sheet(
            report, &masker, loc,
        ));
    }
    if !report.invariant_defense.consolidated_incidents.is_empty()
        || !report.invariant_defense.blind_spots.is_empty()
    {
        sheets.push(sheets_v4::build_invariant_defense_sheet(
            report, &masker, loc,
        ));
    }
    if !report.incident_storylines.is_empty() {
        sheets.push(sheets_v4::build_incident_storyline_sheet(
            report, &masker, loc,
        ));
    }
    if !report.missing_log_requests.is_empty() {
        sheets.push(sheets_v4::build_missing_log_requests_sheet(
            report, &masker, loc,
        ));
    }
    if !report.extracted_iocs.is_empty() {
        sheets.push(sheets_v4::build_extracted_iocs_sheet(
            report, &masker, loc,
        ));
    }
    if !report.ontology_inference.episodes.is_empty() {
        sheets.push(sheets_v4::build_ontology_inference_sheet(
            report, &masker, loc,
        ));
    }
    if !report.attack_attributions.is_empty() {
        sheets.push(sheets_forensic::build_attack_attribution_sheet(
            report,
            &masker,
            opts.max_timeline_rows,
            loc,
        ));
    }
    if !report.rule_summaries.is_empty() {
        sheets.push(build_findings_guide_sheet(report, &masker, loc));
    }
    if !report.kill_chains.is_empty() {
        sheets.push(build_killchain_sheet(report, &masker, loc));
    }
    if !report.choke_points.is_empty() {
        sheets.push(sheets_audit::build_choke_points_sheet(report, &masker, loc));
    }
    if !report.geo_anomalies.is_empty() || !report.behavioral_anomalies.is_empty() {
        sheets.push(sheets_audit::build_geo_and_behavioral_sheet(
            report, &masker, loc,
        ));
    }

    let has_cred_theft = report.ad_stats.cred_funnel_enum_spray > 0
        || report.ad_stats.cred_funnel_dump_dpapi > 0
        || report.ad_stats.cred_funnel_ticket_pth_relay > 0
        || report.ad_stats.cred_funnel_dc_takeover > 0
        || report.rule_summaries.iter().any(|r| {
            matches!(
                r.rule_id.as_str(),
                "AD-DCSYNC-001"
                    | "AD-KERBEROAST-002"
                    | "AD-ASREPROAST-003"
                    | "AD-CRED-DUMP-010"
                    | "AD-DPAPI-017"
                    | "AD-CREDMGR-018"
                    | "AD-SHADOWCOPY-019"
                    | "AD-GOLDEN-TICKET-020"
                    | "AD-GMSA-DUMP-026"
                    | "AD-LAPS-HARVEST-027"
                    | "AD-ADFS-GOLDEN-SAML-028"
                    | "AD-HYBRID-ENTRA-029"
            )
        });
    if has_cred_theft {
        sheets.push(sheets_forensic::build_credential_theft_sheet(report, loc));
    }

    let has_ad_activity = !report.ad_stats.dc_access_matrix.is_empty()
        || report.ad_stats.total_logon_success > 0
        || report.ad_stats.total_logon_failure > 0;
    if has_ad_activity {
        sheets.push(sheets_forensic::build_ad_dc_access_sheet(
            report, &masker, loc,
        ));
    }

    if !report.host_profiles.is_empty() {
        sheets.push(build_host_risk_sheet(report, &masker, loc));
    }
    if !report.actor_profiles.is_empty() || !report.ip_profiles.is_empty() {
        sheets.push(build_actors_and_ips_sheet(report, &masker, loc));
    }

    // IIS / Web operational health sheets — included ONLY when web traffic exists!
    if report.web_stats.total_requests > 0 {
        sheets.push(sheets_web::build_iis_traffic_sheet(report, &masker, loc));
        if report.web_stats.total_4xx > 0
            || report.web_stats.total_5xx > 0
            || report.web_stats.total_auth_failures > 0
        {
            sheets.push(sheets_web::build_iis_errors_sheet(report, loc));
        }
        if !report.web_stats.top_single_slow_requests.is_empty()
            || !report.web_stats.top_large_downloads.is_empty()
            || !report.web_stats.top_large_uploads.is_empty()
        {
            sheets.push(sheets_web::build_iis_latency_exfil_sheet(
                report, &masker, loc,
            ));
        }
    }
    if report.httperr_stats.total_errors > 0 {
        sheets.push(sheets_web::build_httperr_sheet(report, &masker, loc));
    }

    if !report.rule_summaries.is_empty() {
        sheets.push(build_remediation_plan_sheet(report, loc));
    }
    if !report.findings.is_empty() {
        sheets.push(build_timeline_sheet(
            report,
            &masker,
            opts.max_timeline_rows,
            loc,
        ));
    }
    if !report.daily_buckets.is_empty() {
        sheets.push(build_daily_trend_sheet(report, loc));
    }

    // Always-included transparent audit & glossary sheets:
    // 1) Full Security Inspection Checklist (every rule/engine evaluated & its result)
    // 2) Security Terms & Attack Pattern Plain-Language Reference Guide
    // 3) Evidence Chain-of-Custody (SHA-256) & Safe Recovery / Skip Log
    sheets.push(sheets_audit::build_inspection_checklist_sheet(report, loc));
    sheets.push(sheets_v4::build_security_glossary_sheet(report, loc));
    sheets.push(sheets_audit::build_evidence_custody_sheet(report, loc));

    // Normalize detail worksheet tab names with clean sequential 2-digit numbers (`01_`, `02_`, ...)
    // in actual display order so workbooks never show duplicate (`01_`/`01_`) or out-of-order tabs.
    for (idx, sheet) in sheets.iter_mut().enumerate() {
        let bare = strip_leading_tab_number(&sheet.name);
        let prefix = format!("{:02}_", idx + 1);
        let max_bare = 31_usize.saturating_sub(prefix.chars().count());
        let trimmed: String = bare.chars().take(max_bare).collect();
        sheet.name = format!("{prefix}{trimmed}");
    }

    // Reconcile KPI/highlight target_sheet_id links against actually included sheets so
    // `WorkbookSpec::validate` never fails when an optional domain sheet is cleanly omitted.
    let present_ids: BTreeSet<String> = sheets.iter().map(|s| s.id.clone()).collect();
    let mut kpi_cards = build_kpi_cards(report, loc);
    for card in &mut kpi_cards {
        if let Some(ref tid) = card.target_sheet_id {
            if !present_ids.contains(tid) {
                card.target_sheet_id = Some(String::from("inspection_checklist"));
            }
        }
    }
    let mut highlights = build_highlights(report, &masker, loc);
    for hl in &mut highlights {
        if let Some(ref tid) = hl.target_sheet_id {
            if !present_ids.contains(tid) {
                hl.target_sheet_id = Some(String::from("inspection_checklist"));
            }
        }
    }
    let charts = build_charts(report, loc);
    let narrative = build_executive_narrative(report, &masker, opts.mask_scope.is_active(), loc);

    let window_str = match (report.from_utc.as_deref(), report.to_utc.as_deref()) {
        (Some(f), Some(t)) => format!("{f} .. {t} ({})", report.tz_label),
        (Some(f), None) => format!("{f} .. latest ({})", report.tz_label),
        (None, Some(t)) => format!("earliest .. {t} ({})", report.tz_label),
        (None, None) => format!(
            "{} ({})",
            loc.pick("All observed timestamps", "수집 로그 전체 기간"),
            report.tz_label
        ),
    };

    let scope_str = opts.scope_label.clone().unwrap_or_else(|| {
        format!(
            "{} | {}: {}",
            loc.pick(
                "On-Premises Windows / AD / Exchange / IIS / HTTPERR DFIR",
                "온프레미스 Windows · AD · Exchange · IIS · HTTPERR 통합 분석",
            ),
            loc.pick("Masking", "마스킹"),
            opts.mask_scope.label(loc)
        )
    });

    let spec = WorkbookSpec {
        schema_version: String::from(XLSX_WORKBOOK_SPEC_SCHEMA_VERSION),
        meta: WorkbookMeta {
            title: loc
                .pick(
                    "FDAI On-Premises Intrusion Analysis Report (Windows / AD / Exchange)",
                    "FDAI 온프레미스 침해사고 로그 분석 보고서 (Windows / AD / Exchange)",
                )
                .to_string(),
            subtitle: format!(
                "{} | {}",
                report.verdict.label(loc),
                loc.pick(
                    "Offline Intrusion & Log Analyzer (fdai-log-win)",
                    "오프라인 침해사고 로그 분석기 (fdai-log-win)"
                )
            ),
            organization: String::from("FDAI Security Forensics"),
            locale: loc,
            window: window_str,
            scope: scope_str,
            generated_at: report.generated_at_utc.clone(),
            measurement_state: MeasurementState::Measured,
            report_id: Some(format!("fdai-log-win-{}", report.tool_version)),
            source_digest: None,
        },
        summary: SummarySpec {
            sheet_name: Some(loc.pick("00_Summary", "00_침해분석요약").to_string()),
            executive_narrative: narrative,
            kpi_cards,
            highlights,
            charts,
            include_toc: true,
        },
        sheets,
    };

    spec.validate()
        .map_err(|e| format!("failed to validate generated Excel workbook spec: {e}"))?;
    Ok(spec)
}

/// Render an [`OnPremAnalysisReport`] directly into in-memory `.xlsx` bytes.
pub fn render_onprem_xlsx_bytes(
    report: &OnPremAnalysisReport,
    opts: &XlsxReportOptions,
) -> Result<RenderedWorkbook, String> {
    let spec = build_onprem_xlsx_spec(report, opts)?;
    render_xlsx_bytes(&spec).map_err(|e| format!("failed to render Excel workbook: {e}"))
}

fn build_executive_narrative(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    mask_pii: bool,
    loc: WorkbookLocale,
) -> String {
    let verdict_txt = report.verdict.label(loc);
    let public_ips = report.ip_profiles.iter().filter(|i| !i.is_private).count();
    let log_groups = crate::glossary::summarize_analyzed_logs(report, loc);
    let srv_rows = crate::glossary::summarize_affected_servers(report, masker, loc);
    let log_breakdown_ko = if log_groups.is_empty() {
        format!("총 {}개 파일", report.files_scanned)
    } else {
        log_groups
            .iter()
            .take(4)
            .map(|g| format!("{} {}개", g.label, g.file_count))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let log_breakdown_en = if log_groups.is_empty() {
        format!("{} file(s)", report.files_scanned)
    } else {
        log_groups
            .iter()
            .take(4)
            .map(|g| format!("{} ({})", g.label, g.file_count))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let affected_srvs: Vec<String> = srv_rows
        .iter()
        .filter(|s| {
            matches!(
                s.status,
                crate::glossary::ServerStatusLevel::Critical
                    | crate::glossary::ServerStatusLevel::High
            )
        })
        .take(5)
        .map(|s| format!("{}({})", s.host_display, s.status.label(loc)))
        .collect();
    let srv_sentence_ko = if affected_srvs.is_empty() {
        if srv_rows.is_empty() {
            String::from("분석 범위에서 침해 징후가 확인된 서버는 없습니다.")
        } else {
            format!(
                "분석한 총 {}대 서버에서 즉시 대응이 필요한 침해 징후는 확인되지 않았습니다.",
                srv_rows.len()
            )
        }
    } else {
        format!(
            "문제 확인 서버: {} (상세 내용은 '01_서버별_문제요약' 시트 참고).",
            affected_srvs.join(", ")
        )
    };
    let srv_sentence_en = if affected_srvs.is_empty() {
        String::from("No servers showed confirmed compromise indicators in this scope.")
    } else {
        format!(
            "Affected servers: {} (see '01_Server_Summary' for details).",
            affected_srvs.join(", ")
        )
    };
    let gap_note = if report.anti_forensics_detected {
        loc.pick(
            " WARNING: Anti-forensics log clearing or audit policy tampering (Event 1102/104/4719) was detected; correlate with central SIEM/DC/firewall logs immediately.",
            " [경고] 보안 로그 삭제 또는 감사 정책 약화(Event 1102/104/4719) 흔적이 발견되었습니다. 로컬 로그가 불완전할 수 있으므로 방화벽/DC/SIEM 로그를 즉시 함께 확보하세요.",
        )
    } else if !report.detected_log_gaps.is_empty() {
        loc.pick(
            " Note: Multi-day log coverage gaps were detected; verify log rotation or missing host exports.",
            " [참고] 수집된 로그에 일자 공백 구간이 존재합니다. 로그 로테이션 또는 누락된 서버 로그가 있는지 확인하세요.",
        )
    } else {
        ""
    };
    let privacy_note = if mask_pii {
        loc.pick(
            " (Sanitized mode: hostnames, accounts, and IPs are pseudonymized.)",
            " (가명화 모드: 호스트명, 계정, IP가 외부 공유용으로 익명 처리되었습니다.)",
        )
    } else {
        loc.pick(
            " (Offline IR mode: raw IOCs including hostnames, accounts, IPs, and command lines are shown for immediate containment.)",
            " (현장 대응 모드: 즉시 격리·조치를 위해 실제 호스트명, 계정, IP, 명령어 및 EventRecordID가 포함되어 있습니다.)",
        )
    };

    let missing_note = if !report.missing_log_requests.is_empty() {
        let crit_req = report
            .missing_log_requests
            .iter()
            .filter(|r| r.priority == "CRITICAL")
            .count();
        match loc {
            WorkbookLocale::Ko => format!(
                " [추가 로그 요청] 교차 검증에 필요한 추가 로그 {}건(긴급 {}건)이 누락되었습니다 — '추가로그_요청' 시트의 수집 명령어로 확보 후 기존 로그와 함께 재분석하세요.",
                report.missing_log_requests.len(),
                crit_req
            ),
            WorkbookLocale::En => format!(
                " [Additional Logs Requested] {} corroborating log gap(s) ({} CRITICAL) detected — see 'Missing_Log_Requests' for read-only collection commands and re-run unified analysis.",
                report.missing_log_requests.len(),
                crit_req
            ),
        }
    } else {
        String::new()
    };

    match loc {
        WorkbookLocale::Ko => format!(
            "[종합 판정: {verdict_txt}] (분석 회차 #{}) 분석 로그: {log_breakdown_ko} (총 {}개 파일 · {}건 이벤트). {srv_sentence_ko} 탐지 집계: 긴급(CRITICAL) {}건, 높음(HIGH) {}건, 보통(MEDIUM) {}건 · 연쇄 공격 {}건 · 차단 참고 IoC {}건 · 의심 계정 {}개 · 의심 IP {}개(외부 공인 IP {}개).{missing_note}{gap_note}{privacy_note} [참고용 안내] {}",
            report.analysis_round.max(1),
            report.files_scanned,
            report.in_window_events,
            report.critical_count,
            report.high_count,
            report.medium_count,
            report.kill_chains.len(),
            report.extracted_iocs.len(),
            report.actor_profiles.len(),
            report.ip_profiles.len(),
            public_ips,
            crate::cli_ui::DISCLAIMER_KO,
        ),
        WorkbookLocale::En => format!(
            "[Overall Verdict: {verdict_txt}] (Round #{}) Analyzed logs: {log_breakdown_en} ({} files, {} events). {srv_sentence_en} Findings: {} CRITICAL, {} HIGH, {} MEDIUM; {} kill-chain(s), {} containment IoC(s), {} account(s), {} source IP(s) ({} public).{missing_note}{gap_note}{privacy_note} [Reference Notice] {}",
            report.analysis_round.max(1),
            report.files_scanned,
            report.in_window_events,
            report.critical_count,
            report.high_count,
            report.medium_count,
            report.kill_chains.len(),
            report.extracted_iocs.len(),
            report.actor_profiles.len(),
            report.ip_profiles.len(),
            public_ips,
            crate::cli_ui::DISCLAIMER_EN,
        ),
    }
}

fn build_kpi_cards(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> Vec<KpiCardSpec> {
    let verdict_tone = match report.verdict {
        BreachVerdict::LikelyCompromised => Tone::Critical,
        BreachVerdict::HighRiskIndicators => Tone::Warning,
        BreachVerdict::SuspiciousActivity => Tone::Info,
        BreachVerdict::NoMajorIndicators => Tone::Positive,
        BreachVerdict::InsufficientEvidence => Tone::Warning,
    };
    let verdict_short = match report.verdict {
        BreachVerdict::LikelyCompromised => loc.pick("LIKELY BREACH", "침해 의심 높음"),
        BreachVerdict::HighRiskIndicators => loc.pick("HIGH RISK", "고위험 징후"),
        BreachVerdict::SuspiciousActivity => loc.pick("SUSPICIOUS", "주의/점검 필요"),
        BreachVerdict::NoMajorIndicators => loc.pick("NO MAJOR INDICATORS", "주요 징후 없음"),
        BreachVerdict::InsufficientEvidence => loc.pick("INSUFFICIENT EVIDENCE", "증거 불충분"),
    };

    vec![
        KpiCardSpec {
            label: loc.pick("Breach Verdict", "종합 침해 판정").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::text(verdict_short),
            },
            format: ValueFormat::Text,
            delta_note: format!("{} rules triggered", report.rule_summaries.len()),
            tone: verdict_tone,
            target_sheet_id: Some(String::from("findings_guide")),
        },
        KpiCardSpec {
            label: loc.pick("CRITICAL Alerts", "치명적 (CRITICAL)").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(report.critical_count as i64),
            },
            format: ValueFormat::Integer,
            delta_note: loc.pick("Immediate containment", "즉시 격리/대응 대상").to_string(),
            tone: if report.critical_count > 0 { Tone::Critical } else { Tone::Positive },
            target_sheet_id: Some(String::from("findings_guide")),
        },
        KpiCardSpec {
            label: loc.pick("HIGH Alerts", "높음 (HIGH)").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(report.high_count as i64),
            },
            format: ValueFormat::Integer,
            delta_note: format!("MEDIUM: {}", report.medium_count),
            tone: if report.high_count > 0 { Tone::Warning } else { Tone::Positive },
            target_sheet_id: Some(String::from("findings_guide")),
        },
        KpiCardSpec {
            label: loc.pick("Kill-Chains", "연쇄 킬체인").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(report.kill_chains.len() as i64),
            },
            format: ValueFormat::Integer,
            delta_note: loc.pick("Multi-stage correlated", "2단계 이상 연쇄 공격").to_string(),
            tone: if !report.kill_chains.is_empty() { Tone::Critical } else { Tone::Neutral },
            target_sheet_id: Some(String::from("kill_chains")),
        },
        KpiCardSpec {
            label: loc.pick("Suspect Hosts", "침해 의심 호스트").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(report.host_profiles.len() as i64),
            },
            format: ValueFormat::Integer,
            delta_note: loc.pick("Ranked by risk score", "위험 점수 순위").to_string(),
            tone: if !report.host_profiles.is_empty() { Tone::Warning } else { Tone::Neutral },
            target_sheet_id: Some(String::from("suspect_hosts")),
        },
        KpiCardSpec {
            label: loc.pick("Suspect Accounts / IPs", "의심 계정 / IP").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::text(format!(
                    "{} / {}",
                    report.actor_profiles.len(),
                    report.ip_profiles.len()
                )),
            },
            format: ValueFormat::Text,
            delta_note: format!(
                "{} {}",
                report.ip_profiles.iter().filter(|i| !i.is_private).count(),
                loc.pick("public IPs", "외부 공인 IP")
            ),
            tone: if !report.actor_profiles.is_empty() || !report.ip_profiles.is_empty() {
                Tone::Warning
            } else {
                Tone::Neutral
            },
            target_sheet_id: Some(String::from("suspect_actors_ips")),
        },
        KpiCardSpec {
            label: loc.pick("Events Analyzed", "분석 이벤트 수").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::Integer(report.in_window_events as i64),
            },
            format: ValueFormat::Integer,
            delta_note: format!(
                "{} {} ({}ms)",
                report.files_scanned,
                loc.pick("files", "개 파일"),
                report.elapsed_ms
            ),
            tone: Tone::Info,
            target_sheet_id: Some(String::from("daily_trend")),
        },
        KpiCardSpec {
            label: loc.pick("Log Tamper / Gaps", "로그 삭제 / 공백").to_string(),
            value: KpiValueSource::Static {
                value: CellValue::text(if report.anti_forensics_detected {
                    loc.pick("TAMPERED", "삭제 탐지됨")
                } else if !report.detected_log_gaps.is_empty() {
                    loc.pick("GAPS FOUND", "공백 구간 있음")
                } else {
                    loc.pick("INTACT", "이상 없음")
                }),
            },
            format: ValueFormat::Text,
            delta_note: format!("{} {}", report.detected_log_gaps.len(), loc.pick("notices", "건 주의")),
            tone: if report.anti_forensics_detected {
                Tone::Critical
            } else if !report.detected_log_gaps.is_empty() {
                Tone::Warning
            } else {
                Tone::Positive
            },
            target_sheet_id: Some(String::from("file_coverage")),
        },
    ]
}

fn build_highlights(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> Vec<HighlightItem> {
    let mut items: Vec<HighlightItem> = Vec::new();

    // Put affected server summaries right at the top of Executive Highlights!
    for srv in crate::glossary::summarize_affected_servers(report, masker, loc)
        .into_iter()
        .filter(|s| {
            matches!(
                s.status,
                crate::glossary::ServerStatusLevel::Critical
                    | crate::glossary::ServerStatusLevel::High
            )
        })
        .take(3)
    {
        let tone = match srv.status {
            crate::glossary::ServerStatusLevel::Critical => Tone::Critical,
            _ => Tone::Warning,
        };
        items.push(HighlightItem {
            severity: tone,
            category: loc.pick("Affected Server", "문제 서버 요약").to_string(),
            headline: format!(
                "{} — {} ({}/100)",
                srv.host_display,
                srv.status.label(loc),
                srv.risk_score
            ),
            detail: srv.issue_summary,
            recommended_action: srv.first_action,
            target_sheet_id: Some(String::from("server_overview")),
        });
    }

    for kc in report.kill_chains.iter().take(3) {
        let pivot_disp = masker.mask_token(&kc.pivot_type, &kc.pivot_value);
        items.push(HighlightItem {
            severity: if kc.severity == Severity::Critical { Tone::Critical } else { Tone::Warning },
            category: loc.pick("Kill-Chain", "연쇄 킬체인").to_string(),
            headline: format!(
                "[{}] {} ({} {})",
                kc.chain_id,
                pivot_disp,
                kc.stages.len(),
                loc.pick("stages", "단계 공격")
            ),
            detail: match loc {
                WorkbookLocale::Ko => kc.narrative_ko.clone(),
                WorkbookLocale::En => kc.narrative_en.clone(),
            },
            recommended_action: match loc {
                WorkbookLocale::Ko => kc.recommended_action_ko.clone(),
                WorkbookLocale::En => kc.recommended_action_en.clone(),
            },
            target_sheet_id: Some(String::from("kill_chains")),
        });
    }

    for rs in report.rule_summaries.iter().take(6) {
        if items.len() >= 8 {
            break;
        }
        let spec = lookup_rule(&rs.rule_id);
        let (disp_en, disp_ko, disp_mitre, disp_what_en, disp_what_ko) =
            lookup_rule_display(&rs.rule_id);
        let sev = rs.severity.unwrap_or(spec.severity);
        let tone = match sev {
            Severity::Critical => Tone::Critical,
            Severity::High => Tone::Warning,
            _ => Tone::Info,
        };
        let title = match loc {
            WorkbookLocale::Ko => disp_ko,
            WorkbookLocale::En => disp_en,
        };
        let what = match loc {
            WorkbookLocale::Ko => disp_what_ko,
            WorkbookLocale::En => disp_what_en,
        };
        items.push(HighlightItem {
            severity: tone,
            category: disp_mitre,
            headline: format!("[{}] {} ({}x)", rs.rule_id, title, rs.count),
            detail: format!("{} {}", what, spec.impact(loc)),
            recommended_action: spec.remediation(loc).to_string(),
            target_sheet_id: Some(String::from("findings_guide")),
        });
    }

    if items.is_empty() {
        items.push(HighlightItem {
            severity: Tone::Positive,
            category: loc.pick("Baseline", "점검 결과").to_string(),
            headline: loc
                .pick(
                    "No high-confidence intrusion signatures detected in scanned logs",
                    "스캔한 로그에서 고위험 침해 시그니처가 탐지되지 않았습니다",
                )
                .to_string(),
            detail: loc
                .pick(
                    "All evaluated Windows Event, Active Directory, Exchange, and IIS logs completed cleanly without matching breach rules.",
                    "분석한 Windows 이벤트, AD, Exchange, IIS 로그에서 주요 침해 규칙과 일치하는 이벤트가 발견되지 않았습니다.",
                )
                .to_string(),
            recommended_action: loc
                .pick(
                    "Confirm that Security.evtx, PowerShell Operational, Sysmon, IIS W3C, and Exchange HttpProxy/Cmdlet logs covering the full incident timeframe were included.",
                    "사고 기간 전체의 Security.evtx, PowerShell Operational, Sysmon, IIS W3C, Exchange HttpProxy/Cmdlet 로그가 빠짐없이 포함되었는지 '07_스캔파일현황' 시트에서 확인하세요.",
                )
                .to_string(),
            target_sheet_id: Some(String::from("file_coverage")),
        });
    }

    items
}

fn build_charts(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> Vec<ChartSpec> {
    let mut charts: Vec<ChartSpec> = Vec::new();

    // Chart 1: Alerts by Severity
    charts.push(ChartSpec {
        title: loc.pick("Alerts by Severity", "심각도별 침해 탐지 건수").to_string(),
        subtitle: Some(loc.pick("Total rule hits across all logs", "전체 로그 기준 심각도 분포").to_string()),
        kind: ChartKind::Column,
        categories: vec![
            String::from("CRITICAL"),
            String::from("HIGH"),
            String::from("MEDIUM"),
            String::from("LOW"),
        ],
        series: vec![ChartSeriesSpec {
            name: loc.pick("Findings", "탐지 건수").to_string(),
            values: vec![
                report.critical_count as f64,
                report.high_count as f64,
                report.medium_count as f64,
                report.low_count as f64,
            ],
            color_hex: Some(String::from("C0392B")),
        }],
        value_format: ValueFormat::Integer,
        show_data_labels: true,
    });

    // Chart 2: Top Triggered Rules (if any)
    if !report.rule_summaries.is_empty() {
        let top: Vec<_> = report.rule_summaries.iter().take(8).collect();
        charts.push(ChartSpec {
            title: loc.pick("Top Triggered Intrusion Rules", "상위 탐지 규칙 분포").to_string(),
            subtitle: Some(loc.pick("Most frequently matched rules", "빈도 상위 침해 규칙").to_string()),
            kind: ChartKind::Bar,
            categories: top.iter().map(|r| r.rule_id.clone()).collect(),
            series: vec![ChartSeriesSpec {
                name: loc.pick("Hits", "탐지 건수").to_string(),
                values: top.iter().map(|r| r.count as f64).collect(),
                color_hex: Some(String::from("D35400")),
            }],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    // Chart 3: Log Volume by Domain
    if !report.domain_event_counts.is_empty() {
        let cats: Vec<String> = report.domain_event_counts.keys().cloned().collect();
        let vals: Vec<f64> = report.domain_event_counts.values().map(|&v| v as f64).collect();
        charts.push(ChartSpec {
            title: loc.pick("Scanned Events by Domain", "도메인별 분석 로그 건수").to_string(),
            subtitle: Some(loc.pick("Coverage across AD / Exchange / IIS / Windows", "AD / Exchange / IIS / Windows 로그 커버리지").to_string()),
            kind: ChartKind::Doughnut,
            categories: cats,
            series: vec![ChartSeriesSpec {
                name: loc.pick("Events", "이벤트 수").to_string(),
                values: vals,
                color_hex: None,
            }],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    // Chart 4: Daily Intrusion Trend
    let dated: Vec<_> = report
        .daily_buckets
        .iter()
        .filter(|d| d.date_utc != "unknown")
        .take(31)
        .collect();
    if !dated.is_empty() {
        charts.push(ChartSpec {
            title: loc.pick("Daily Critical & High Alert Trend", "일자별 침해 경보 추이").to_string(),
            subtitle: Some(loc.pick("UTC date buckets", "UTC 일자별 CRITICAL / HIGH 추이").to_string()),
            kind: ChartKind::Line,
            categories: dated.iter().map(|d| d.date_utc.clone()).collect(),
            series: vec![
                ChartSeriesSpec {
                    name: String::from("CRITICAL"),
                    values: dated.iter().map(|d| d.critical_findings as f64).collect(),
                    color_hex: Some(String::from("C0392B")),
                },
                ChartSeriesSpec {
                    name: String::from("HIGH"),
                    values: dated.iter().map(|d| d.high_findings as f64).collect(),
                    color_hex: Some(String::from("E67E22")),
                },
            ],
            value_format: ValueFormat::Integer,
            show_data_labels: true,
        });
    }

    charts
}

fn format_sample_evidence_cell(
    samples: &[crate::model::SampleEvidence],
    masker: &Masker,
) -> String {
    if samples.is_empty() {
        return String::from("-");
    }
    let mut lines = Vec::with_capacity(samples.len().min(3));
    for s in samples.iter().take(3) {
        let mut parts: Vec<String> = Vec::new();
        if !s.timestamp_utc.is_empty() && s.timestamp_utc != "unknown" {
            parts.push(s.timestamp_utc.clone());
        }
        if let Some(eid) = s.event_id {
            parts.push(format!("EID={eid}"));
        }
        if !s.channel.is_empty() {
            parts.push(format!("Ch={}", s.channel));
        }
        if !s.host.is_empty() {
            parts.push(format!("Host={}", masker.mask_host(&s.host)));
        }
        if !s.actor.is_empty() {
            parts.push(format!("Actor={}", masker.mask_account(&s.actor)));
        }
        if !s.source_ip.is_empty() {
            parts.push(format!("IP={}", masker.mask_ip(&s.source_ip)));
        }
        if !s.process_name.is_empty() {
            parts.push(format!("Proc={}", s.process_name));
        }
        if !s.target_object.is_empty() {
            parts.push(format!("Target={}", s.target_object));
        }
        if !s.access_mask.is_empty() {
            parts.push(format!("Access={}", s.access_mask));
        }
        if !s.guid.is_empty() {
            parts.push(format!("GUID={}", s.guid));
        }
        if !s.status_code.is_empty() {
            parts.push(format!("Status={}", s.status_code));
        }
        lines.push(parts.join(" | "));
    }
    lines.join("\n")
}

/// Sheet 1: Plain-language Findings & Explanations (the most valuable sheet for understanding results!).
fn build_findings_guide_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    for rs in &report.rule_summaries {
        let spec = lookup_rule(&rs.rule_id);
        let (disp_en, disp_ko, disp_mitre, disp_what_en, disp_what_ko) =
            lookup_rule_display(&rs.rule_id);
        let sev = rs.severity.unwrap_or(spec.severity);
        let dom = rs.domain.unwrap_or(spec.domain);
        let span = format_ts_span(rs.first_seen_ms, rs.last_seen_ms);
        let ioc_summary = format!(
            "Hosts: {} | Actors: {} | IPs: {}",
            masker.mask_list("HOST", &rs.sample_hosts, 5),
            masker.mask_list("USER", &rs.sample_actors, 5),
            masker.mask_list("IP", &rs.sample_ips, 5),
        );
        let evidence_cell = format_sample_evidence_cell(&rs.sample_evidence, masker);
        rows.push(vec![
            CellValue::text(sev.label(loc)),
            CellValue::text(&rs.rule_id),
            CellValue::text(dom.label(loc)),
            CellValue::text(loc.pick(&disp_en, &disp_ko)),
            CellValue::text(format!("{disp_mitre} ({})", spec.mitre_tactic)),
            CellValue::Integer(rs.count as i64),
            CellValue::text(span),
            CellValue::text(ioc_summary),
            CellValue::text(evidence_cell),
            CellValue::text(loc.pick(&disp_what_en, &disp_what_ko)),
            CellValue::text(spec.impact(loc)),
            CellValue::text(spec.fp_check(loc)),
            CellValue::text(spec.remediation(loc)),
        ]);
    }
    if rows.is_empty() {
        rows.push(vec![
            CellValue::text(loc.pick("CLEAN", "정상")),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text(loc.pick("No intrusion rules matched", "탐지된 침해 규칙 없음")),
            CellValue::text("-"),
            CellValue::Integer(0),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text(loc.pick("No breach indicators observed in analyzed events.", "분석된 이벤트에서 침해 의심 패턴이 발견되지 않았습니다.")),
            CellValue::text("-"),
            CellValue::text(loc.pick("Verify full log retention and missing channels.", "로그 보관 기간 및 누락 채널 여부를 확인하세요.")),
            CellValue::text(loc.pick("Maintain continuous audit logging (4688, 4104, Sysmon, IIS).", "보안 감사(4688, PowerShell 4104, Sysmon, IIS)가 활성화되어 있는지 점검하세요.")),
        ]);
    }

    DetailSheetSpec {
        id: String::from("findings_guide"),
        name: loc.pick("01_Findings_Guide", "01_탐지해설").to_string(),
        title: loc
            .pick(
                "Detected Attack Patterns — Plain-Language Guide & Remediation",
                "탐지된 공격 패턴 상세 해설 · 정상 구분 기준 · 즉시 조치 가이드",
            )
            .to_string(),
        description: loc
            .pick(
                "Each detected pattern is explained in plain language: what the attack does, why it is dangerous, how to distinguish legitimate activity, and exact containment steps.",
                "탐지된 모든 공격 패턴에 대해 '무슨 공격인지 / 왜 위험한지 / 정상 작업과 어떻게 구분하는지 / 지금 당장 무엇을 조치해야 하는지'를 알기 쉽게 설명합니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 14.0, 20.0, false, ColumnTotal::Count),
            col(loc.pick("Rule ID", "규칙 ID"), ColumnKind::Text, 20.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Domain", "영역"), ColumnKind::Text, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Attack Pattern", "탐지 공격 패턴"), ColumnKind::Text, 30.0, 44.0, true, ColumnTotal::None),
            col(loc.pick("MITRE ATT&CK", "MITRE ATT&CK"), ColumnKind::Text, 20.0, 30.0, true, ColumnTotal::None),
            col(loc.pick("Hit Count", "탐지 건수"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Observed Window (UTC)", "발생 기간 (UTC)"), ColumnKind::Text, 22.0, 34.0, true, ColumnTotal::None),
            col(loc.pick("Key IOCs (Hosts / Accounts / IPs)", "주요 식별 IOC (서버 / 계정 / IP)"), ColumnKind::Text, 30.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("Representative Raw Sample Evidence (3-5s Check)", "대표 원본 증거 발췌 (정탐/오탐 즉시 검증)"), ColumnKind::Text, 42.0, 66.0, true, ColumnTotal::None),
            col(loc.pick("What Happened (Explanation)", "무슨 공격/행위인가 (상세 설명)"), ColumnKind::Text, 40.0, 58.0, true, ColumnTotal::None),
            col(loc.pick("Security Impact", "왜 위험한가 (위험 영향)"), ColumnKind::Text, 34.0, 50.0, true, ColumnTotal::None),
            col(loc.pick("Legitimate Activity Check", "정상 작업 구분 기준"), ColumnKind::Text, 32.0, 48.0, true, ColumnTotal::None),
            col(loc.pick("Immediate Remediation", "권장 즉시 조치"), ColumnKind::Text, 40.0, 60.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Sheet 2: Multi-stage Kill-Chain Correlation.
fn build_killchain_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    for kc in &report.kill_chains {
        let domains = kc
            .domains
            .iter()
            .map(|d| d.label(loc))
            .collect::<Vec<_>>()
            .join(", ");
        rows.push(vec![
            CellValue::text(&kc.chain_id),
            CellValue::text(kc.severity.label(loc)),
            CellValue::text(&kc.pivot_type),
            CellValue::text(masker.mask_token(&kc.pivot_type, &kc.pivot_value)),
            CellValue::text(format_ts_span(kc.start_ms, kc.end_ms)),
            CellValue::Integer(kc.stages.len() as i64),
            CellValue::Integer(kc.finding_count as i64),
            CellValue::text(kc.stages.join(" -> ")),
            CellValue::text(domains),
            CellValue::text(kc.matched_rule_ids.join(", ")),
            CellValue::text(match loc {
                WorkbookLocale::Ko => &kc.narrative_ko,
                WorkbookLocale::En => &kc.narrative_en,
            }),
            CellValue::text(match loc {
                WorkbookLocale::Ko => &kc.recommended_action_ko,
                WorkbookLocale::En => &kc.recommended_action_en,
            }),
        ]);
    }
    if rows.is_empty() {
        rows.push(vec![
            CellValue::text("-"),
            CellValue::text(loc.pick("INFO", "참고")),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::Integer(0),
            CellValue::Integer(0),
            CellValue::text(loc.pick("No multi-stage kill-chain correlated", "2단계 이상 연쇄 킬체인 미탐지")),
            CellValue::text("-"),
            CellValue::text("-"),
            CellValue::text(loc.pick(
                "No single IP, account, or host triggered >=2 distinct attack stages across the analyzed logs.",
                "동일 IP, 계정, 호스트를 중심으로 2단계 이상의 서로 다른 공격 단계가 연결된 패턴은 발견되지 않았습니다.",
            )),
            CellValue::text(loc.pick(
                "Still review individual Critical/High alerts in 01_Findings_Guide.",
                "단독 CRITICAL/HIGH 경보가 있는 경우 '01_탐지해설' 시트를 별도로 점검하세요.",
            )),
        ]);
    }

    DetailSheetSpec {
        id: String::from("kill_chains"),
        name: loc.pick("02_Kill_Chains", "02_킬체인상관분석").to_string(),
        title: loc
            .pick(
                "Correlated Multi-Stage Intrusion Kill-Chains",
                "다단계 침해 킬체인 상관분석 (연쇄 공격 시나리오)",
            )
            .to_string(),
        description: loc
            .pick(
                "Automatically links related alerts across Exchange, IIS, Windows Events, and Active Directory sharing the same attacker IP, account, or compromised host.",
                "동일한 공격자 IP, 탈취 계정, 또는 감염 호스트를 축으로 Exchange/IIS -> Windows 프로세스/지속성 -> AD 권한 상승/DCSync/로그 삭제까지 연쇄 공격을 자동 연결합니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Chain ID", "체인 ID"), ColumnKind::Text, 11.0, 14.0, false, ColumnTotal::Count),
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 14.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Pivot Type", "연결 축"), ColumnKind::Text, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Pivot Entity", "식별 값"), ColumnKind::Text, 18.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Time Span (UTC)", "공격 진행 기간 (UTC)"), ColumnKind::Text, 24.0, 36.0, true, ColumnTotal::None),
            col(loc.pick("Stages", "단계 수"), ColumnKind::Integer, 10.0, 12.0, false, ColumnTotal::None),
            col(loc.pick("Alerts", "연관 경보"), ColumnKind::Integer, 10.0, 12.0, false, ColumnTotal::Sum),
            col(loc.pick("Attack Progression", "공격 단계 흐름"), ColumnKind::Text, 34.0, 52.0, true, ColumnTotal::None),
            col(loc.pick("Domains", "관련 도메인"), ColumnKind::Text, 20.0, 30.0, true, ColumnTotal::None),
            col(loc.pick("Matched Rules", "매칭 규칙 ID"), ColumnKind::Text, 24.0, 36.0, true, ColumnTotal::None),
            col(loc.pick("Kill-Chain Narrative", "킬체인 종합 해설"), ColumnKind::Text, 40.0, 60.0, true, ColumnTotal::None),
            col(loc.pick("Containment Action", "즉시 격리 및 차단 조치"), ColumnKind::Text, 38.0, 56.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Sheet 3: Complete Chronological Forensic Timeline.
fn build_timeline_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    max_rows: usize,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .findings
        .iter()
        .take(max_rows.max(1))
        .map(|f: &ForensicFinding| {
            let spec = lookup_rule(&f.rule_id);
            let why = match loc {
                WorkbookLocale::Ko => f.evidence_summary_ko.as_str(),
                WorkbookLocale::En => f.evidence_summary_en.as_str(),
            };
            vec![
                CellValue::text(&f.timestamp_utc),
                CellValue::text(f.severity.label(loc)),
                CellValue::text(f.domain.label(loc)),
                CellValue::text(&f.rule_id),
                CellValue::text(spec.title(loc)),
                CellValue::text(&f.mitre_id),
                CellValue::text(masker.mask_token("HOST", &f.host)),
                CellValue::text(&f.event_or_status),
                CellValue::text(masker.mask_token("USER", &f.actor)),
                CellValue::text(masker.mask_token("IP", &f.source_ip)),
                CellValue::text(&f.target),
                CellValue::text(why),
                CellValue::text(&f.source_file),
                CellValue::text(&f.source_pointer),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("forensic_timeline"),
        name: loc.pick("06_Timeline", "06_포렌식타임라인").to_string(),
        title: loc
            .pick(
                "Chronological Forensic Intrusion Timeline",
                "시간순 침해 포렌식 타임라인 (원본 로그 포인터 포함)",
            )
            .to_string(),
        description: loc
            .pick(
                "Every detected forensic event sorted chronologically in UTC with exact source file and EventRecordID / line number for court-ready verification.",
                "탐지된 모든 침해 의심 이벤트를 UTC 시간순으로 정렬하고, 원본 파일명과 EventRecordID/행 번호 포인터를 함께 기록했습니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Timestamp (UTC)", "발생 시각 (UTC)"), ColumnKind::DateTime, 20.0, 24.0, false, ColumnTotal::Count),
            col(loc.pick("Severity", "심각도"), ColumnKind::StatusBadge, 14.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Domain", "도메인"), ColumnKind::Text, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Rule ID", "규칙 ID"), ColumnKind::Text, 20.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Detection", "탐지명"), ColumnKind::Text, 26.0, 38.0, true, ColumnTotal::None),
            col(loc.pick("MITRE", "MITRE"), ColumnKind::Text, 12.0, 16.0, false, ColumnTotal::None),
            col(loc.pick("Host", "호스트"), ColumnKind::Text, 16.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("EventID / HTTP", "EventID / HTTP"), ColumnKind::Text, 16.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Actor / Account", "행위자 (계정)"), ColumnKind::Text, 18.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Source IP", "출발지 IP"), ColumnKind::Text, 15.0, 20.0, false, ColumnTotal::None),
            col(loc.pick("Target / Process / URI", "대상 (프로세스/URL/객체)"), ColumnKind::Text, 24.0, 42.0, true, ColumnTotal::None),
            col(loc.pick("Detailed Explanation (Why Flagged)", "탐지 근거 상세 해설"), ColumnKind::Text, 42.0, 64.0, true, ColumnTotal::None),
            col(loc.pick("Source File", "원본 로그 파일"), ColumnKind::Text, 24.0, 42.0, true, ColumnTotal::None),
            col(loc.pick("Pointer", "위치 (RecordID/행)"), ColumnKind::Text, 16.0, 24.0, false, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Sheet 4: Suspect Hosts Risk Profiles.
fn build_host_risk_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .host_profiles
        .iter()
        .map(|h| {
            let status = if h.critical_hits > 0 {
                loc.pick("CRITICAL - ISOLATE", "치명 - 즉시 격리 검토")
            } else if h.high_hits > 0 {
                loc.pick("HIGH - INVESTIGATE", "높음 - 긴급 조사")
            } else {
                loc.pick("MEDIUM - REVIEW", "보통 - 점검 필요")
            };
            vec![
                CellValue::text(masker.mask_token("HOST", &h.host)),
                CellValue::text(status),
                CellValue::Integer(h.risk_score as i64),
                CellValue::Integer(h.critical_hits as i64),
                CellValue::Integer(h.high_hits as i64),
                CellValue::Integer(h.medium_hits as i64),
                CellValue::Integer(h.total_events as i64),
                CellValue::text(h.domains.iter().cloned().collect::<Vec<_>>().join(", ")),
                CellValue::text(h.rule_ids.iter().cloned().collect::<Vec<_>>().join(", ")),
                CellValue::text(masker.mask_list("USER", &h.actors, 8)),
                CellValue::text(masker.mask_list("IP", &h.source_ips, 8)),
                CellValue::text(format_ts_span(h.first_seen_ms, h.last_seen_ms)),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("suspect_hosts"),
        name: loc.pick("07_Suspect_Hosts", "07_의심호스트위험도").to_string(),
        title: loc
            .pick("Suspect Host Risk Ranking", "침해 의심 호스트별 위험도 순위")
            .to_string(),
        description: loc
            .pick(
                "Hosts ranked by cumulative intrusion risk score (CRITICAL=100, HIGH=50, MEDIUM=20) to prioritize server isolation and forensic imaging.",
                "누적 침해 위험 점수(CRITICAL=100, HIGH=50, MEDIUM=20) 순으로 서버를 정렬하여 격리 및 정밀 포렌식 우선순위를 제시합니다.",
            )
            .to_string(),
        category: SheetCategory::Operations,
        columns: vec![
            col(loc.pick("Hostname", "호스트명"), ColumnKind::Text, 20.0, 32.0, false, ColumnTotal::Count),
            col(loc.pick("Action Priority", "대응 우선순위"), ColumnKind::StatusBadge, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Risk Score", "위험 점수"), ColumnKind::DataBar, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("CRITICAL", "CRITICAL"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("HIGH", "HIGH"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("MEDIUM", "MEDIUM"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Total Events", "전체 이벤트"), ColumnKind::Integer, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("Domains", "탐지 도메인"), ColumnKind::Text, 20.0, 30.0, true, ColumnTotal::None),
            col(loc.pick("Triggered Rules", "매칭 규칙"), ColumnKind::Text, 26.0, 40.0, true, ColumnTotal::None),
            col(loc.pick("Involved Accounts", "관련 계정"), ColumnKind::Text, 24.0, 38.0, true, ColumnTotal::None),
            col(loc.pick("Involved IPs", "관련 IP"), ColumnKind::Text, 20.0, 34.0, true, ColumnTotal::None),
            col(loc.pick("Time Window (UTC)", "활동 기간 (UTC)"), ColumnKind::Text, 22.0, 34.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Sheet 5: Suspect Accounts & Source IPs.
fn build_actors_and_ips_sheet(
    report: &OnPremAnalysisReport,
    masker: &Masker,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    for a in &report.actor_profiles {
        rows.push(vec![
            CellValue::text(loc.pick("Account", "계정")),
            CellValue::text(masker.mask_token("USER", &a.actor)),
            CellValue::text(loc.pick("AD / Local User", "AD / 로컬 계정")),
            CellValue::Integer(a.risk_score as i64),
            CellValue::Integer(a.finding_count as i64),
            CellValue::Integer(a.critical_hits as i64),
            CellValue::Integer(a.high_hits as i64),
            CellValue::text(masker.mask_list("HOST", &a.hosts, 8)),
            CellValue::text(masker.mask_list("IP", &a.source_ips, 8)),
            CellValue::text(a.rule_ids.iter().cloned().collect::<Vec<_>>().join(", ")),
            CellValue::text(format_ts_span(a.first_seen_ms, a.last_seen_ms)),
        ]);
    }
    for ip in &report.ip_profiles {
        let scope = if ip.is_private {
            loc.pick("Internal / Private IP", "내부 사설 IP (횡적 이동 확인)")
        } else {
            loc.pick("External Public IP", "외부 공인 IP (방화벽 차단 검토)")
        };
        rows.push(vec![
            CellValue::text(loc.pick("Source IP", "출발지 IP")),
            CellValue::text(masker.mask_token("IP", &ip.ip)),
            CellValue::text(scope),
            CellValue::Integer(ip.risk_score as i64),
            CellValue::Integer(ip.finding_count as i64),
            CellValue::Integer(ip.critical_hits as i64),
            CellValue::Integer(ip.high_hits as i64),
            CellValue::text(masker.mask_list("HOST", &ip.hosts, 8)),
            CellValue::text(masker.mask_list("USER", &ip.actors, 8)),
            CellValue::text(ip.rule_ids.iter().cloned().collect::<Vec<_>>().join(", ")),
            CellValue::text(format_ts_span(ip.first_seen_ms, ip.last_seen_ms)),
        ]);
    }

    DetailSheetSpec {
        id: String::from("suspect_actors_ips"),
        name: loc.pick("08_Accounts_IPs", "08_의심계정및IP").to_string(),
        title: loc
            .pick(
                "Suspect Accounts & Source IP Profiles",
                "의심 계정 및 출발지 IP 위험 프로파일",
            )
            .to_string(),
        description: loc
            .pick(
                "Lists compromised/abused accounts for immediate password reset/disable and attacker source IPs (distinguishing external public IPs from internal lateral-movement pivots).",
                "암호 초기화·비활성화가 필요한 의심 계정과 방화벽 차단·내부 확산 추적이 필요한 출발지 IP(외부 공인 vs 내부 사설 구분)를 정리했습니다.",
            )
            .to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(loc.pick("Entity Type", "구분"), ColumnKind::StatusBadge, 14.0, 18.0, false, ColumnTotal::Count),
            col(loc.pick("Account / IP", "계정 / IP"), ColumnKind::Text, 22.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("Classification", "분류 및 확인 포인트"), ColumnKind::Text, 22.0, 32.0, false, ColumnTotal::None),
            col(loc.pick("Risk Score", "위험 점수"), ColumnKind::DataBar, 12.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("Total Hits", "총 탐지"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("CRITICAL", "CRITICAL"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("HIGH", "HIGH"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Affected Hosts", "접촉 호스트"), ColumnKind::Text, 24.0, 36.0, true, ColumnTotal::None),
            col(loc.pick("Related IPs / Accounts", "연관 IP / 계정"), ColumnKind::Text, 24.0, 36.0, true, ColumnTotal::None),
            col(loc.pick("Triggered Rules", "매칭 규칙"), ColumnKind::Text, 26.0, 40.0, true, ColumnTotal::None),
            col(loc.pick("Time Window (UTC)", "활동 기간 (UTC)"), ColumnKind::Text, 22.0, 34.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Sheet 6: Prioritized Incident Response Remediation Plan.
fn build_remediation_plan_sheet(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();
    let mut step = 0i64;

    if report.anti_forensics_detected {
        step += 1;
        rows.push(vec![
            CellValue::Integer(step),
            CellValue::text(loc.pick("P0 - IMMEDIATE", "P0 - 최우선 (즉시)")),
            CellValue::text(loc.pick("Evidence Preservation", "증거 보전")),
            CellValue::text("WIN-LOG-CLEAR-001"),
            CellValue::text(loc.pick(
                "Local event log clearing detected. Capture volatile memory, Volume Shadow Copies, central SIEM, firewall, and DC/Exchange logs onto read-only forensic storage before remediation alters state.",
                "로컬 이벤트 로그 삭제가 탐지되었습니다. 서버 재부팅/조치 전에 메모리 덤프, 볼륨 섀도 복사본(VSS), 중앙 SIEM, 방화벽, DC/Exchange 로그를 읽기 전용 매체에 즉시 보전하세요.",
            )),
            CellValue::text(loc.pick(
                "Verify SHA-256 hashes of collected evidence bundles.",
                "수집된 증거 파일의 SHA-256 해시를 기록해 무결성을 확보하세요.",
            )),
        ]);
    }

    for rs in &report.rule_summaries {
        step += 1;
        let spec = lookup_rule(&rs.rule_id);
        let sev = rs.severity.unwrap_or(spec.severity);
        let prio = match sev {
            Severity::Critical => loc.pick("P0 - IMMEDIATE", "P0 - 즉시 격리/조치"),
            Severity::High => loc.pick("P1 - URGENT (24h)", "P1 - 긴급 (24시간 내)"),
            _ => loc.pick("P2 - HARDENING", "P2 - 점검/강화"),
        };
        rows.push(vec![
            CellValue::Integer(step),
            CellValue::text(prio),
            CellValue::text(spec.mitre_tactic),
            CellValue::text(&rs.rule_id),
            CellValue::text(spec.remediation(loc)),
            CellValue::text(spec.fp_check(loc)),
        ]);
    }

    if rows.is_empty() {
        rows.push(vec![
            CellValue::Integer(1),
            CellValue::text(loc.pick("P3 - HYGIENE", "P3 - 예방 점검")),
            CellValue::text(loc.pick("Telemetry Coverage", "로깅 커버리지")),
            CellValue::text("-"),
            CellValue::text(loc.pick(
                "No active intrusion alerts detected. Ensure Process Command-Line auditing (4688), PowerShell ScriptBlock Logging (4104), Sysmon, AD DS Access (4662/5136), and Exchange HttpProxy/Cmdlet logs are enabled.",
                "침해 경보가 없습니다. 향후 신속 대응을 위해 프로세스 명령줄 감사(4688), PowerShell ScriptBlock(4104), Sysmon, AD 4662/5136, Exchange HttpProxy/Cmdlet 로깅 활성화를 유지하세요.",
            )),
            CellValue::text(loc.pick("Audit GPO Advanced Audit Policy & Exchange logging retention.", "GPO 고급 감사 정책 및 Exchange 로그 보관 주기를 정기 점검하세요.")),
        ]);
    }

    DetailSheetSpec {
        id: String::from("remediation_plan"),
        name: loc.pick("13_Remediation_Plan", "13_즉시조치계획").to_string(),
        title: loc
            .pick(
                "Prioritized Incident Response & Remediation Checklist",
                "우선순위별 침해사고 즉시 대응 및 복구 조치표",
            )
            .to_string(),
        description: loc
            .pick(
                "Actionable containment, eradication, and verification checklist generated directly from the findings in this investigation.",
                "이번 분석에서 실제 탐지된 항목을 바탕으로 즉시 실행해야 할 격리·제거·복구 체크리스트를 우선순위순으로 정리했습니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col(loc.pick("#", "순번"), ColumnKind::Integer, 6.0, 8.0, false, ColumnTotal::Count),
            col(loc.pick("Priority", "우선순위"), ColumnKind::StatusBadge, 18.0, 24.0, false, ColumnTotal::None),
            col(loc.pick("Phase / Tactic", "단계 / 전술"), ColumnKind::Text, 20.0, 28.0, false, ColumnTotal::None),
            col(loc.pick("Related Rule", "관련 규칙"), ColumnKind::Text, 20.0, 26.0, false, ColumnTotal::None),
            col(loc.pick("Actionable Remediation Steps", "구체적 조치 절차"), ColumnKind::Text, 48.0, 68.0, true, ColumnTotal::None),
            col(loc.pick("Verification & Legitimate Check", "검증 및 정상 작업 구분 기준"), ColumnKind::Text, 38.0, 54.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}

/// Sheet 7: Daily Trend & Domain Distribution.
fn build_daily_trend_sheet(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = report
        .daily_buckets
        .iter()
        .map(|d| {
            let mut top_rules: Vec<(&String, &u64)> = d.top_rules.iter().collect();
            top_rules.sort_by(|a, b| b.1.cmp(a.1));
            let top_str = if top_rules.is_empty() {
                String::from("-")
            } else {
                top_rules
                    .into_iter()
                    .take(5)
                    .map(|(k, v)| format!("{k} ({v})"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            vec![
                CellValue::text(&d.date_utc),
                CellValue::Integer(d.total_events as i64),
                CellValue::Integer(d.ad_events as i64),
                CellValue::Integer(d.exchange_events as i64),
                CellValue::Integer(d.iis_events as i64),
                CellValue::Integer(d.windows_events as i64),
                CellValue::Integer(d.critical_findings as i64),
                CellValue::Integer(d.high_findings as i64),
                CellValue::Integer(d.medium_findings as i64),
                CellValue::text(top_str),
            ]
        })
        .collect();

    DetailSheetSpec {
        id: String::from("daily_trend"),
        name: loc.pick("14_Daily_Trend", "14_일자별추이").to_string(),
        title: loc
            .pick("Daily Event Volume & Intrusion Spike Trend", "일자별 로그 수집량 및 침해 경보 추이")
            .to_string(),
        description: loc
            .pick(
                "Shows daily event coverage across AD, Exchange, IIS, and Windows alongside Critical/High spikes to pinpoint exact breach dates.",
                "일자별 AD/Exchange/IIS/Windows 로그 건수와 침해 경보 급증 시점을 한눈에 비교해 최초 침투일과 확산일을 특정할 수 있습니다.",
            )
            .to_string(),
        category: SheetCategory::Operations,
        columns: vec![
            col(loc.pick("Date (UTC)", "일자 (UTC)"), ColumnKind::Text, 14.0, 18.0, false, ColumnTotal::Count),
            col(loc.pick("Total Events", "전체 이벤트"), ColumnKind::Integer, 13.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("AD Events", "AD 로그"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Exchange", "Exchange"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("IIS W3C", "IIS W3C"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Windows Event", "Windows 이벤트"), ColumnKind::Integer, 14.0, 16.0, false, ColumnTotal::Sum),
            col(loc.pick("CRITICAL", "CRITICAL"), ColumnKind::Integer, 11.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("HIGH", "HIGH"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("MEDIUM", "MEDIUM"), ColumnKind::Integer, 10.0, 14.0, false, ColumnTotal::Sum),
            col(loc.pick("Top Triggered Rules", "해당 일자 주요 탐지 규칙"), ColumnKind::Text, 32.0, 52.0, true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

fn strip_leading_tab_number(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b'_'
    {
        &name[3..]
    } else {
        name
    }
}

pub(crate) fn col(
    header: &str,
    kind: ColumnKind,
    min_width: f64,
    max_width: f64,
    wrap_text: bool,
    total: ColumnTotal,
) -> ColumnSpec {
    ColumnSpec {
        header: header.to_string(),
        kind,
        min_width: Some(min_width),
        max_width: Some(max_width),
        wrap_text,
        total,
    }
}

fn format_ts_span(start_ms: i64, end_ms: i64) -> String {
    match (start_ms > 0, end_ms > 0) {
        (true, true) if start_ms == end_ms => unix_ms_to_iso_utc(start_ms),
        (true, true) => format!("{} ~ {}", unix_ms_to_iso_utc(start_ms), unix_ms_to_iso_utc(end_ms)),
        (true, false) => unix_ms_to_iso_utc(start_ms),
        (false, true) => unix_ms_to_iso_utc(end_ms),
        (false, false) => String::from("-"),
    }
}
