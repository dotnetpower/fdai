//! Evidence-integrity panel: shows whether the supplied logs are intact and complete enough for
//! an absence of findings to mean anything.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use super::svg_charts::escape_xml;
use crate::integrity::{EvidenceIntegrityReport, EvidenceSufficiency};
use crate::model::Severity;

const MAX_ROWS: usize = 40;

fn level_pill(level: EvidenceSufficiency) -> &'static str {
    match level {
        EvidenceSufficiency::Sufficient => "pill pill-ok",
        EvidenceSufficiency::Degraded => "pill pill-med",
        EvidenceSufficiency::Insufficient => "pill pill-crit",
    }
}

fn severity_pill(severity: Severity) -> &'static str {
    match severity {
        Severity::Critical => "pill pill-crit",
        Severity::High => "pill pill-high",
        Severity::Medium => "pill pill-med",
        _ => "pill pill-ok",
    }
}

pub(super) fn render(integrity: &EvidenceIntegrityReport, loc: WorkbookLocale) -> String {
    let mut html = format!(
        r##"    <div class="panel" id="evidence-integrity">
      <div style="display:flex;justify-content:space-between;align-items:baseline;margin-bottom:10px;gap:12px;flex-wrap:wrap;">
        <h3 class="panel-title" style="margin:0;">{}</h3>
        <span class="{}"><span class="dot"></span>{}</span>
      </div>
      <p class="chapter-desc">{}</p>
"##,
        escape_xml(loc.pick("Evidence Integrity & Sufficiency", "증거 무결성 및 충분성")),
        level_pill(integrity.level),
        escape_xml(loc.pick(integrity.level.label_en(), integrity.level.label_ko())),
        escape_xml(loc.pick(&integrity.summary_en, &integrity.summary_ko)),
    );
    if integrity.issues.is_empty() {
        html.push_str("    </div>\n");
        return html;
    }
    html.push_str(&format!(
        "      <table class=\"tbl\">\n        <thead><tr><th>ID</th><th>{}</th><th>{}</th><th>{}</th></tr></thead>\n        <tbody>\n",
        escape_xml(loc.pick("Severity", "심각도")),
        escape_xml(loc.pick("Scope", "대상")),
        escape_xml(loc.pick("Detail", "내용")),
    ));
    for issue in integrity.issues.iter().take(MAX_ROWS) {
        let scope = if issue.host.is_empty() {
            String::from("-")
        } else {
            format!("{} / {}", issue.host, issue.channel)
        };
        html.push_str(&format!(
            "          <tr><td>{}</td><td><span class=\"{}\">{}</span></td><td>{}</td><td>{}</td></tr>\n",
            escape_xml(&issue.issue_id),
            severity_pill(issue.severity),
            escape_xml(&format!("{:?}", issue.severity)),
            escape_xml(&scope),
            escape_xml(loc.pick(&issue.detail_en, &issue.detail_ko)),
        ));
    }
    html.push_str("        </tbody>\n      </table>\n    </div>\n");
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrity::IntegrityIssue;

    fn report_with(
        level: EvidenceSufficiency,
        issues: Vec<IntegrityIssue>,
    ) -> EvidenceIntegrityReport {
        EvidenceIntegrityReport {
            level,
            issues,
            summary_en: String::from("x <b>"),
            ..EvidenceIntegrityReport::default()
        }
    }

    #[test]
    fn panel_escapes_text_and_lists_issues() {
        let issue = IntegrityIssue {
            issue_id: String::from("INT-SEQ-GAP"),
            severity: Severity::High,
            host: String::from("srv1"),
            channel: String::from("security"),
            source: String::new(),
            count: 3,
            first_ts_ms: None,
            last_ts_ms: None,
            detail_ko: String::new(),
            detail_en: String::from("<script>"),
        };
        let html = render(
            &report_with(EvidenceSufficiency::Insufficient, vec![issue]),
            WorkbookLocale::En,
        );
        assert!(html.contains("evidence-integrity") && html.contains("INT-SEQ-GAP"));
        assert!(
            html.contains("pill-crit") && !html.contains("<script>") && !html.contains("x <b>")
        );
    }
}
