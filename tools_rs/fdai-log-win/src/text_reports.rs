//! Safe cross-platform (Windows & Linux) report writers for Excel (`.xlsx`), Markdown,
//! RFC-4180 CSV timeline, and JSON summary output.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs;
use std::path::Path;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::model::OnPremAnalysisReport;
use crate::rules_catalog::lookup_rule;
use crate::xlsx_report::{render_onprem_xlsx_bytes, XlsxReportOptions};

/// Write bytes safely to disk on both Windows and Linux.
///
/// Unlike bare `fs::rename` on Windows (which fails with `AlreadyExists` when overwriting an
/// existing file), this writes to a sibling temporary file, verifies symlink safety, and replaces
/// the destination cleanly.
pub fn write_bytes_safe(out_path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(out_path) {
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to overwrite symlink output path `{}`",
                out_path.display()
            ));
        }
    }
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create output directory `{}`: {e}",
                parent.display()
            )
        })?;
    }

    let file_name = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("report");
    let pid = std::process::id();
    let tmp_path = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".{file_name}.{pid}.tmp"));

    if let Err(e) = fs::write(&tmp_path, bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to write temporary output `{}`: {e}",
            tmp_path.display()
        ));
    }

    // Windows `fs::rename` cannot atomically replace an existing file; remove first when present.
    #[cfg(windows)]
    if out_path.exists() {
        let _ = fs::remove_file(out_path);
    }

    if let Err(e) = fs::rename(&tmp_path, out_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to finalize output `{}`: {e}",
            out_path.display()
        ));
    }
    Ok(())
}

/// Write the executive DFIR Excel (`.xlsx`) workbook to `out_path` and return `(bytes, sha256, sheet_count)`.
pub fn write_onprem_xlsx_report(
    report: &OnPremAnalysisReport,
    opts: &XlsxReportOptions,
    out_path: &Path,
) -> Result<(usize, String, usize), String> {
    let (_, bytes, sha, sheets) = write_onprem_xlsx_report_resilient(report, opts, out_path)?;
    Ok((bytes, sha, sheets))
}

/// Fault-tolerant Excel writer that automatically falls back to `_1.xlsx`, `_2.xlsx`, ... when the
/// target `.xlsx` path is locked (e.g., already open in Microsoft Excel on Windows).
pub fn write_onprem_xlsx_report_resilient(
    report: &OnPremAnalysisReport,
    opts: &XlsxReportOptions,
    out_path: &Path,
) -> Result<(std::path::PathBuf, usize, String, usize), String> {
    let rendered = render_onprem_xlsx_bytes(report, opts)?;
    if write_bytes_safe(out_path, &rendered.bytes).is_ok() {
        return Ok((
            out_path.to_path_buf(),
            rendered.bytes.len(),
            rendered.sha256,
            rendered.sheet_names.len(),
        ));
    }
    let stem = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("fdai-log-win-report");
    let ext = out_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("xlsx");
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    for attempt in 1..=20 {
        let alt = parent.join(format!("{stem}_{attempt}.{ext}"));
        if write_bytes_safe(&alt, &rendered.bytes).is_ok() {
            return Ok((
                alt,
                rendered.bytes.len(),
                rendered.sha256,
                rendered.sheet_names.len(),
            ));
        }
    }
    Err(format!(
        "failed to save Excel report to `{}` (file may be locked or directory is read-only)",
        out_path.display()
    ))
}

/// Render a readable Markdown DFIR report with bilingual explanations.
#[must_use]
pub fn render_markdown_report(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> String {
    let mut out = String::with_capacity(8192);
    out.push_str(&format!(
        "# {}\n\n",
        loc.pick(
            "FDAI On-Premises Intrusion Analysis Report (Windows / AD / Exchange)",
            "FDAI 온프레미스 침해사고 로그 분석 보고서 (Windows / AD / Exchange)"
        )
    ));
    out.push_str(&format!("- **{}**: {}\n", loc.pick("Verdict", "종합 판정"), report.verdict.label(loc)));
    out.push_str(&format!(
        "- **{}**: {} — {}\n",
        loc.pick("Evidence integrity", "증거 무결성"),
        loc.pick(report.evidence_integrity.level.label_en(), report.evidence_integrity.level.label_ko()),
        loc.pick(&report.evidence_integrity.summary_en, &report.evidence_integrity.summary_ko)
    ));
    for issue in report.evidence_integrity.issues.iter().take(10) {
        out.push_str(&format!(
            "  - `{}` [{}] {}\n",
            issue.issue_id,
            issue.severity.as_str(),
            loc.pick(&issue.detail_en, &issue.detail_ko)
        ));
    }
    out.push_str(&format!("- **{}**: {}\n", loc.pick("Generated (UTC)", "생성 시각 (UTC)"), report.generated_at_utc));
    out.push_str(&format!(
        "- **{}**: {} {} / {} {}\n",
        loc.pick("Coverage", "분석 범위"),
        report.files_scanned,
        loc.pick("files", "개 파일"),
        report.in_window_events,
        loc.pick("events", "건 이벤트")
    ));
    out.push_str(&format!(
        "- **{}**: CRITICAL={}, HIGH={}, MEDIUM={}, LOW={} | Kill-Chains={}\n",
        loc.pick("Alerts", "탐지 집계"),
        report.critical_count,
        report.high_count,
        report.medium_count,
        report.low_count,
        report.kill_chains.len()
    ));
    let sd = &report.invariant_defense;
    out.push_str(&format!(
        "- **{}**: Confirmed={}, Abstained(Max-EIG)={}, RefutedBenign={}, Compression={:.2}x, TwinInvariants={}, InvariantsHold={}\n",
        loc.pick("Invariant Defense", "불변식 기반 통합 판정"),
        sd.confirmed_attack_count,
        sd.abstained_probe_count,
        sd.refuted_benign_count,
        sd.over_alert_compression_ratio,
        sd.twin_invariants.len(),
        sd.invariants_hold()
    ));
    if report.duplicate_files_skipped > 0 || report.duplicate_events_skipped > 0 {
        out.push_str(&format!(
            "- **{}**: {} {} / {} {}\n",
            loc.pick("Deduplication", "자동 중복 제거"),
            report.duplicate_files_skipped,
            loc.pick("duplicate file/archive member(s) skipped", "개 중복 파일·압축 멤버 제외"),
            report.duplicate_events_skipped,
            loc.pick("overlapping EVTX record(s) skipped", "건 중복 EVTX 레코드 제외"),
        ));
    }
    if !report.ontology_inference.pre_ransomware_stages.is_empty() {
        out.push_str(&format!(
            "- **{}**: {}/6 {}\n",
            loc.pick("Pre-Ransomware Stages Observed", "랜섬웨어 전조 킬체인 관측"),
            report.ontology_inference.pre_ransomware_stages.len(),
            loc.pick("stage(s) active — run --emit-triage-script for read-only live host check", "개 단계 관측 — --emit-triage-script로 읽기전용 현장 조사 권장"),
        ));
    }
    out.push_str(&format!(
        "- **{}**: {}\n\n",
        loc.pick("Reference Notice", "참고용 안내"),
        loc.pick(crate::cli_ui::DISCLAIMER_EN, crate::cli_ui::DISCLAIMER_KO)
    ));

    if !report.kill_chains.is_empty() {
        out.push_str(&format!("## {}\n\n", loc.pick("Correlated Kill-Chains", "다단계 킬체인 상관분석")));
        for kc in &report.kill_chains {
            let narr = match loc {
                WorkbookLocale::Ko => &kc.narrative_ko,
                WorkbookLocale::En => &kc.narrative_en,
            };
            let act = match loc {
                WorkbookLocale::Ko => &kc.recommended_action_ko,
                WorkbookLocale::En => &kc.recommended_action_en,
            };
            out.push_str(&format!(
                "- **[{} / {}]** `{}` ({}): {}\n  - {}: {}\n",
                kc.chain_id,
                kc.severity.label(loc),
                kc.pivot_value,
                kc.pivot_type,
                narr,
                loc.pick("Action", "즉시 조치"),
                act
            ));
        }
        out.push('\n');
    }

    out.push_str(&format!("## {}\n\n", loc.pick("Findings & Explanations", "탐지 항목 및 해설")));
    for rs in &report.rule_summaries {
        let spec = lookup_rule(&rs.rule_id);
        out.push_str(&format!(
            "### [{}] {} ({}x, {})\n",
            rs.rule_id,
            spec.title(loc),
            rs.count,
            spec.mitre_id
        ));
        out.push_str(&format!("- **{}**: {}\n", loc.pick("What happened", "공격 해설"), spec.what(loc)));
        out.push_str(&format!("- **{}**: {}\n", loc.pick("Impact", "위험 영향"), spec.impact(loc)));
        out.push_str(&format!("- **{}**: {}\n", loc.pick("Legitimate Activity Check", "정상 작업 구분 기준"), spec.fp_check(loc)));
        out.push_str(&format!("- **{}**: {}\n\n", loc.pick("Remediation", "즉시 조치"), spec.remediation(loc)));
    }

    if !report.incident_storylines.is_empty() {
        out.push_str(&format!(
            "## {}\n\n",
            loc.pick("Reconstructed Incident Storylines", "공격 스토리라인 자동 재구성")
        ));
        for st in report.incident_storylines.iter().take(10) {
            let narr = match loc {
                WorkbookLocale::Ko => &st.narrative_ko,
                WorkbookLocale::En => &st.narrative_en,
            };
            out.push_str(&format!(
                "- **{}** [{} / {}] `{}` (Dwell {:.1}h): {}\n",
                st.incident_id,
                st.confidence,
                st.severity.as_str().to_ascii_uppercase(),
                st.attack_path_chain,
                st.dwell_time_hours,
                narr
            ));
        }
        out.push('\n');
    }

    if !report.missing_log_requests.is_empty() {
        out.push_str(&format!(
            "## {}\n\n",
            loc.pick(
                "Missing Corroborating Log Requests",
                "교차 검증에 필요한 추가 로그 요청"
            )
        ));
        for req in &report.missing_log_requests {
            let missing_lbl = match loc {
                WorkbookLocale::Ko => &req.missing_log_type_ko,
                WorkbookLocale::En => &req.missing_log_type_en,
            };
            let trigger_lbl = match loc {
                WorkbookLocale::Ko => &req.trigger_summary_ko,
                WorkbookLocale::En => &req.trigger_summary_en,
            };
            out.push_str(&format!(
                "- **[{}] `{}`** — {}\n  - Targets: `{}`\n  - Reason: {}\n  - Collect: `{}`\n",
                req.priority,
                req.gap_id,
                missing_lbl,
                req.target_hosts.join(", "),
                trigger_lbl,
                req.collection_command
            ));
        }
        out.push('\n');
    }
    out
}

/// Render RFC-4180 CSV of extracted actionable IoCs for Firewall / AD / EDR ingestion.
#[must_use]
pub fn render_ioc_csv(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> String {
    let mut csv = String::from(
        "ioc_type,value,severity,hit_count,first_seen_utc,last_seen_utc,related_rules,related_hosts,recommended_action\r\n",
    );
    for ioc in &report.extracted_iocs {
        let action = match loc {
            WorkbookLocale::Ko => &ioc.recommended_action_ko,
            WorkbookLocale::En => &ioc.recommended_action_en,
        };
        let row = [
            escape_csv_cell(&ioc.ioc_type),
            escape_csv_cell(&ioc.value),
            escape_csv_cell(ioc.severity.as_str()),
            ioc.hit_count.to_string(),
            escape_csv_cell(&ioc.first_seen_utc),
            escape_csv_cell(&ioc.last_seen_utc),
            escape_csv_cell(&ioc.related_rules.join("; ")),
            escape_csv_cell(&ioc.related_hosts.join("; ")),
            escape_csv_cell(action),
        ];
        csv.push_str(&row.join(","));
        csv.push_str("\r\n");
    }
    csv
}

/// Render RFC-4180 CSV forensic timeline.
#[must_use]
pub fn render_csv_timeline(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> String {
    let mut out = String::from(
        "timestamp_utc,severity,domain,rule_id,mitre_id,host,event_or_status,actor,source_ip,target,explanation,source_file,source_pointer\r\n",
    );
    for f in &report.findings {
        let expl = match loc {
            WorkbookLocale::Ko => &f.evidence_summary_ko,
            WorkbookLocale::En => &f.evidence_summary_en,
        };
        let cells = [
            f.timestamp_utc.as_str(),
            f.severity.as_str(),
            f.domain.as_str(),
            f.rule_id.as_str(),
            f.mitre_id.as_str(),
            f.host.as_str(),
            f.event_or_status.as_str(),
            f.actor.as_str(),
            f.source_ip.as_str(),
            f.target.as_str(),
            expl.as_str(),
            f.source_file.as_str(),
            f.source_pointer.as_str(),
        ];
        for (i, c) in cells.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&escape_csv_cell(c));
        }
        out.push_str("\r\n");
    }
    out
}

fn escape_csv_cell(s: &str) -> String {
    // Neutralize leading Excel formula characters in CSV too.
    let safe = if matches!(s.chars().next(), Some('=' | '+' | '-' | '@')) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if safe.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// Render compact plain-text terminal summary printed after `analyze` completes.
#[must_use]
pub fn render_terminal_summary(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> String {
    render_terminal_summary_styled(report, loc, false)
}

/// Render executive terminal summary with optional ANSI color & rounded borders.
#[must_use]
pub fn render_terminal_summary_styled(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
    color: bool,
) -> String {
    use crate::cli_ui::{
        display_width, format_u64_commas, Palette, DISCLAIMER_SHORT_EN, DISCLAIMER_SHORT_KO,
    };

    const INNER: usize = 76;
    let ui = Palette::new(color);
    let mut out = String::new();
    out.push('\n');
    out.push_str(&ui.box_top(INNER));
    out.push('\n');

    let header_left = format!(
        "  {}",
        ui.title(loc.pick("FDAI On-Premises Analysis Summary", "FDAI 보안 로그 분석 결과 요약"))
    );
    let header_right = format!(
        "{}  ",
        ui.version(&format!("v{} · Round #{}", report.tool_version, report.analysis_round.max(1)))
    );
    let gap = INNER.saturating_sub(display_width(&header_left) + display_width(&header_right));
    out.push_str(&ui.box_row(INNER, &format!("{header_left}{}{header_right}", " ".repeat(gap))));
    out.push('\n');
    out.push_str(&ui.box_divider(INNER));
    out.push('\n');

    let verdict_line = format!(
        "  {}  {}",
        ui.muted(loc.pick("Verdict :", "종합 판정:")),
        ui.badge_verdict(report.verdict, loc)
    );
    out.push_str(&ui.box_row(INNER, &verdict_line));
    out.push('\n');

    if report.evidence_integrity.level != crate::integrity::EvidenceSufficiency::Sufficient {
        let integrity_line = format!(
            "  {}  {}",
            ui.muted(loc.pick("Evidence:", "증거 상태:")),
            loc.pick(
                report.evidence_integrity.level.label_en(),
                report.evidence_integrity.level.label_ko()
            )
        );
        out.push_str(&ui.box_row(INNER, &integrity_line));
        out.push('\n');
    }
    let scan_line = format!(
        "  {}  {} {} · {} {} {}",
        ui.muted(loc.pick("Scanned :", "스캔 범위:")),
        ui.bold(&format_u64_commas(report.files_scanned as u64)),
        loc.pick("files", "개 파일"),
        ui.bold(&format_u64_commas(report.in_window_events)),
        loc.pick("events", "건 이벤트"),
        ui.muted(&format!("({:.2}s)", report.elapsed_ms as f64 / 1000.0))
    );
    out.push_str(&ui.box_row(INNER, &scan_line));
    out.push('\n');

    let crit_txt = if report.critical_count > 0 {
        ui.crit(&format!("CRITICAL {}", report.critical_count))
    } else {
        ui.muted("CRITICAL 0")
    };
    let high_txt = if report.high_count > 0 {
        ui.high(&format!("HIGH {}", report.high_count))
    } else {
        ui.muted("HIGH 0")
    };
    let med_txt = if report.medium_count > 0 {
        ui.med(&format!("MEDIUM {}", report.medium_count))
    } else {
        ui.muted("MEDIUM 0")
    };
    let low_txt = if report.low_count > 0 {
        ui.low(&format!("LOW {}", report.low_count))
    } else {
        ui.muted("LOW 0")
    };
    let kc_txt = if !report.kill_chains.is_empty() {
        ui.crit(&format!("Kill-Chains {}", report.kill_chains.len()))
    } else {
        ui.muted("Kill-Chains 0")
    };
    let alerts_line = format!(
        "  {}  {crit_txt} · {high_txt} · {med_txt} · {low_txt} · {kc_txt}",
        ui.muted(loc.pick("Alerts  :", "탐지 현황:"))
    );
    out.push_str(&ui.box_row(INNER, &alerts_line));
    out.push('\n');

    let onto = &report.ontology_inference;
    let onto_line = format!(
        "  {}  {} {}/100 · {} {} · {} {}%",
        ui.muted(loc.pick("Summary :", "연관 분석:")),
        loc.pick("Risk", "위험도"),
        ui.bold(&onto.overall_risk_score.to_string()),
        onto.deduplicated_episode_count,
        loc.pick("incident(s)", "건 사건"),
        loc.pick("Coverage", "로그점검"),
        onto.telemetry_completeness_pct,
    );
    out.push_str(&ui.box_row(INNER, &onto_line));
    out.push('\n');

    if report.critical_count == 0 && report.high_count == 0 && report.medium_count > 0 {
        let ctx_line = format!(
            "  {}",
            ui.notice(loc.pick(
                "ⓘ Note: Probe-level activity only (redirected/blocked web probes).",
                "ⓘ 참고: 치명/고위험 징후 없음 — 외부 스캔·리다이렉트 시도 위주입니다."
            ))
        );
        out.push_str(&ui.box_row(INNER, &ctx_line));
        out.push('\n');
    }

    if report.web_stats.total_requests > 0 {
        let web_line = match loc {
            WorkbookLocale::Ko => format!(
                "  {}  요청 {}건 · 고유 IP {}개 · 4xx {}건 · 5xx {}건 · 평균 {:.0}ms",
                ui.muted("IIS/웹   :"),
                format_u64_commas(report.web_stats.total_requests),
                format_u64_commas(report.web_stats.unique_client_ips),
                format_u64_commas(report.web_stats.total_4xx),
                format_u64_commas(report.web_stats.total_5xx),
                report.web_stats.avg_time_taken_ms,
            ),
            WorkbookLocale::En => format!(
                "  {}  {} reqs · {} IPs · 4xx={} · 5xx={} · Avg {:.0}ms",
                ui.muted("IIS/Web :"),
                format_u64_commas(report.web_stats.total_requests),
                format_u64_commas(report.web_stats.unique_client_ips),
                format_u64_commas(report.web_stats.total_4xx),
                format_u64_commas(report.web_stats.total_5xx),
                report.web_stats.avg_time_taken_ms,
            ),
        };
        out.push_str(&ui.box_row(INNER, &web_line));
        out.push('\n');
    }
    if report.httperr_stats.total_errors > 0 {
        let err_line = match loc {
            WorkbookLocale::Ko => format!(
                "  {}  오류 {}건 · 앱풀중단 {}건 · 비정상요청 {}건 · 지연 {}건",
                ui.muted("HTTPERR  :"),
                format_u64_commas(report.httperr_stats.total_errors),
                report.httperr_stats.app_pool_drop_count,
                report.httperr_stats.malformed_probe_count,
                report.httperr_stats.slow_timer_count
            ),
            WorkbookLocale::En => format!(
                "  {}  {} errors · AppPoolDrops={} · Malformed={} · Slow={}",
                ui.muted("HTTPERR :"),
                format_u64_commas(report.httperr_stats.total_errors),
                report.httperr_stats.app_pool_drop_count,
                report.httperr_stats.malformed_probe_count,
                report.httperr_stats.slow_timer_count
            ),
        };
        out.push_str(&ui.box_row(INNER, &err_line));
        out.push('\n');
    }
    if report.ad_stats.total_logon_success > 0 || report.ad_stats.total_logon_failure > 0 {
        let ad_line = format!(
            "  {}  OK={} · Fail={} · 4672={} · KRB(AES={},RC4={}) · NTLM(v2={},v1={})",
            ui.muted(loc.pick("AD/Auth :", "AD/인증  :")),
            report.ad_stats.total_logon_success,
            report.ad_stats.total_logon_failure,
            report.ad_stats.total_privileged_4672,
            report.ad_stats.kerberos_aes_count,
            report.ad_stats.kerberos_rc4_count,
            report.ad_stats.ntlm_v2_count,
            report.ad_stats.ntlm_v1_count
        );
        out.push_str(&ui.box_row(INNER, &ad_line));
        out.push('\n');
    }
    if report.anti_forensics_detected {
        out.push_str(&ui.box_row(
            INNER,
            &format!(
                "  {}",
                ui.crit(loc.pick(
                    "! ANTI-FORENSICS ALERT: Log clearing or audit tampering detected!",
                    "! 안티포렌식 경보: 로그 삭제 또는 감사 정책 약화가 탐지되었습니다!"
                ))
            ),
        ));
        out.push('\n');
    }
    out.push_str(&ui.box_bottom(INNER));
    out.push('\n');

    if !report.rule_summaries.is_empty() {
        out.push_str(&format!(
            "\n  {}\n",
            ui.step(loc.pick("▸ Top Triggered Rules", "▸ 주요 탐지 규칙"))
        ));
        for rs in report.rule_summaries.iter().take(10) {
            let spec = lookup_rule(&rs.rule_id);
            let sev = rs.severity.unwrap_or(spec.severity);
            out.push_str(&format!(
                "    [{}] {:<24} {:>5}x  {}\n",
                ui.severity_tag(sev),
                ui.accent(&rs.rule_id),
                rs.count,
                spec.title(loc)
            ));
        }
    }
    if !report.incident_storylines.is_empty() {
        out.push_str(&format!(
            "\n  {}\n",
            ui.step(&format!(
                "▸ {} ({})",
                loc.pick("Incident Storylines", "공격 스토리라인 요약"),
                report.incident_storylines.len()
            ))
        ));
        for st in report.incident_storylines.iter().take(4) {
            out.push_str(&format!(
                "    • {} [{} / {}] {} {}\n",
                ui.bold(&st.incident_id),
                st.confidence,
                ui.severity_tag(st.severity).trim(),
                st.attack_path_chain,
                ui.muted(&format!("({}건, 체류 {:.1}h)", st.finding_count, st.dwell_time_hours))
            ));
        }
    }
    if !report.extracted_iocs.is_empty() {
        out.push_str(&format!(
            "\n  {}  {} {}\n",
            ui.step(loc.pick("▸ Extracted IoCs:", "▸ 추출된 참고 IoC:")),
            ui.bold(&report.extracted_iocs.len().to_string()),
            ui.muted(&format!(
                "({} IP / {} Account / {} URI / {} Host)",
                report.extracted_iocs.iter().filter(|i| i.ioc_type == "IP").count(),
                report.extracted_iocs.iter().filter(|i| i.ioc_type == "ACCOUNT").count(),
                report.extracted_iocs.iter().filter(|i| i.ioc_type == "URI_OR_WEBSHELL").count(),
                report.extracted_iocs.iter().filter(|i| i.ioc_type == "HOST").count(),
            ))
        ));
    }
    if !report.missing_log_requests.is_empty() {
        out.push_str(&format!(
            "\n  {}\n",
            ui.notice(&format!(
                "▸ {} ({})",
                loc.pick(
                    "ADDITIONAL LOGS REQUESTED FOR CORROBORATION",
                    "교차 검증에 필요한 추가 로그 요청 (부족한 증거)"
                ),
                report.missing_log_requests.len()
            ))
        ));
        for (idx, req) in report.missing_log_requests.iter().take(6).enumerate() {
            let missing_lbl = match loc {
                WorkbookLocale::Ko => &req.missing_log_type_ko,
                WorkbookLocale::En => &req.missing_log_type_en,
            };
            let trigger_lbl = match loc {
                WorkbookLocale::Ko => &req.trigger_summary_ko,
                WorkbookLocale::En => &req.trigger_summary_en,
            };
            let prio = if req.priority == "CRITICAL" {
                ui.crit(&req.priority)
            } else {
                ui.high(&req.priority)
            };
            out.push_str(&format!(
                "    {}. [{}] {} -> {}\n",
                idx + 1,
                prio,
                ui.accent(&req.target_hosts.join(", ")),
                ui.bold(missing_lbl)
            ));
            out.push_str(&format!("       {} {trigger_lbl}\n", ui.muted("근거:")));
            out.push_str(&format!("       {} {}\n", ui.muted("수집:"), req.collection_command));
        }
    }
    out.push_str(&format!(
        "\n  {} {}\n",
        ui.notice("ⓘ"),
        ui.muted(loc.pick(DISCLAIMER_SHORT_EN, DISCLAIMER_SHORT_KO))
    ));
    out
}
