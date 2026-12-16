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
        "- **{}**: CRITICAL={}, HIGH={}, MEDIUM={}, LOW={} | Kill-Chains={}\n\n",
        loc.pick("Alerts", "탐지 집계"),
        report.critical_count,
        report.high_count,
        report.medium_count,
        report.low_count,
        report.kill_chains.len()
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
        out.push_str(&format!("- **{}**: {}\n", loc.pick("FP Check", "오탐 확인"), spec.fp_check(loc)));
        out.push_str(&format!("- **{}**: {}\n\n", loc.pick("Remediation", "즉시 조치"), spec.remediation(loc)));
    }
    out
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

/// Render compact terminal summary printed after `analyze` completes.
#[must_use]
pub fn render_terminal_summary(report: &OnPremAnalysisReport, loc: WorkbookLocale) -> String {
    let mut out = String::new();
    out.push_str("========================================================================\n");
    out.push_str(&format!(
        "  FDAI On-Premises DFIR Analyzer (fdai-log-win v{})\n",
        report.tool_version
    ));
    out.push_str("========================================================================\n");
    out.push_str(&format!(
        "  {}: {}\n",
        loc.pick("Verdict", "종합 판정"),
        report.verdict.label(loc)
    ));
    out.push_str(&format!(
        "  {}: {} files | {} events ({}ms)\n",
        loc.pick("Scanned", "스캔 범위"),
        report.files_scanned,
        report.in_window_events,
        report.elapsed_ms
    ));
    out.push_str(&format!(
        "  {}: CRITICAL={} | HIGH={} | MEDIUM={} | LOW={} | Kill-Chains={}\n",
        loc.pick("Alerts ", "탐지 현황"),
        report.critical_count,
        report.high_count,
        report.medium_count,
        report.low_count,
        report.kill_chains.len()
    ));
    if report.web_stats.total_requests > 0 {
        out.push_str(&format!(
            "  {}: {} reqs | {} IPs | 4xx={} | 5xx={} | Avg {:.1}ms (Max {}ms)\n",
            loc.pick("IIS/Web", "IIS/웹 "),
            report.web_stats.total_requests,
            report.web_stats.unique_client_ips,
            report.web_stats.total_4xx,
            report.web_stats.total_5xx,
            report.web_stats.avg_time_taken_ms,
            report.web_stats.max_time_taken_ms
        ));
    }
    if report.httperr_stats.total_errors > 0 {
        out.push_str(&format!(
            "  {}: {} errors | AppPoolDrops={} | MalformedProbes={} | SlowTimers={}\n",
            loc.pick("HTTPERR", "HTTPERR"),
            report.httperr_stats.total_errors,
            report.httperr_stats.app_pool_drop_count,
            report.httperr_stats.malformed_probe_count,
            report.httperr_stats.slow_timer_count
        ));
    }
    if report.ad_stats.total_logon_success > 0 || report.ad_stats.total_logon_failure > 0 {
        out.push_str(&format!(
            "  {}: OK={} | Fail={} | 4672={} | KRB(AES={}, RC4={}) | NTLM(v2={}, v1={})\n",
            loc.pick("AD/Auth", "AD/인증"),
            report.ad_stats.total_logon_success,
            report.ad_stats.total_logon_failure,
            report.ad_stats.total_privileged_4672,
            report.ad_stats.kerberos_aes_count,
            report.ad_stats.kerberos_rc4_count,
            report.ad_stats.ntlm_v2_count,
            report.ad_stats.ntlm_v1_count
        ));
    }
    if report.anti_forensics_detected {
        out.push_str(&format!(
            "  [!] {}\n",
            loc.pick(
                "ANTI-FORENSICS ALERT: Event log clearing or audit tampering detected!",
                "안티포렌식 경보: 이벤트 로그 삭제 또는 감사 정책 약화가 탐지되었습니다!"
            )
        ));
    }
    if !report.rule_summaries.is_empty() {
        out.push_str("------------------------------------------------------------------------\n");
        for rs in report.rule_summaries.iter().take(10) {
            let spec = lookup_rule(&rs.rule_id);
            let sev = rs.severity.unwrap_or(spec.severity).as_str().to_ascii_uppercase();
            out.push_str(&format!(
                "  [{sev:<8}] {:<24} {:>5}x  {}\n",
                rs.rule_id,
                rs.count,
                spec.title(loc)
            ));
        }
    }
    out.push_str("========================================================================\n");
    out
}
