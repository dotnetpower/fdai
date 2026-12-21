//! Passive Read-Only Log Collection Checklist Renderer.
//!
//! Emits plain-text operator guidance listing missing log channels and hosts identified during
//! analysis. Intentionally contains no executable host-inspection or security-tool commands so the
//! standalone analyzer remains strictly a passive offline log reader.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use crate::model::OnPremAnalysisReport;

/// Render a passive, comment-only checklist of missing log channels identified in
/// [`OnPremAnalysisReport::missing_log_requests`].
#[must_use]
pub fn render_windows_collector_ps1(report: &OnPremAnalysisReport) -> String {
    let mut channels: BTreeSet<&str> = BTreeSet::new();
    let mut target_hosts: BTreeSet<&str> = BTreeSet::new();
    for req in &report.missing_log_requests {
        channels.insert(req.missing_log_type_en.as_str());
        for h in &req.target_hosts {
            target_hosts.insert(h.as_str());
        }
    }

    let mut out = String::with_capacity(1024);
    out.push_str("# FDAI On-Premises Log Analyzer - Missing Log Collection Checklist\r\n");
    out.push_str("# Mode: Passive checklist only (export logs via your organization's standard SIEM/EVTX pipeline)\r\n");
    out.push_str(&format!(
        "# Generated from Round #{} | Missing log requests: {}\r\n\r\n",
        report.analysis_round,
        report.missing_log_requests.len()
    ));

    if !target_hosts.is_empty() {
        out.push_str("# Target hosts:\r\n");
        for host in &target_hosts {
            out.push_str(&format!("#   - {host}\r\n"));
        }
        out.push_str("\r\n");
    }

    if report.missing_log_requests.is_empty() {
        out.push_str("# No additional log channels were requested for this analysis window.\r\n");
    } else {
        out.push_str("# Requested log channels:\r\n");
        for req in &report.missing_log_requests {
            out.push_str(&format!(
                "#   - [{}] {}: {}\r\n",
                req.priority, req.missing_log_type_en, req.forensic_purpose_en
            ));
        }
    }
    if !channels.is_empty() {
        out.push_str("\r\n# After exporting the requested log files into a folder, re-run:\r\n");
        out.push_str("#   fdai-log-win.exe analyze <logs_folder> --extra-input <additional_logs_folder>\r\n");
    }
    out
}

/// Render a passive, comment-only follow-up investigation checklist for hosts flagged in the report.
#[must_use]
pub fn render_windows_triage_ps1(report: &OnPremAnalysisReport) -> String {
    let mut hosts: BTreeSet<&str> = BTreeSet::new();
    for cp in &report.choke_points {
        if cp.entity_type.eq_ignore_ascii_case("Host") && !cp.entity.is_empty() {
            hosts.insert(cp.entity.as_str());
        }
    }
    for sl in &report.incident_storylines {
        if !sl.patient_zero_host.is_empty() {
            hosts.insert(sl.patient_zero_host.as_str());
        }
        for h in &sl.blast_radius_hosts {
            if !h.is_empty() {
                hosts.insert(h.as_str());
            }
        }
    }

    let mut out = String::with_capacity(1024);
    out.push_str("# FDAI On-Premises Log Analyzer - Follow-Up Log Review Checklist\r\n");
    out.push_str("# Mode: Passive checklist only (use approved enterprise administration tools for host review)\r\n");
    out.push_str(&format!(
        "# Source report verdict: {:?} | Priority hosts: {}\r\n\r\n",
        report.verdict,
        hosts.len()
    ));
    if hosts.is_empty() {
        out.push_str("# No priority hosts were flagged for follow-up review.\r\n");
    } else {
        out.push_str("# Priority hosts for corroborating log review:\r\n");
        for h in &hosts {
            out.push_str(&format!("#   - {h}\r\n"));
        }
    }
    out.push_str("\r\n# Recommended corroborating log sources:\r\n");
    out.push_str("#   1. Windows Security / System / TaskScheduler / Directory Service event logs\r\n");
    out.push_str("#   2. Entra ID Sign-in and Audit logs (JSON/CSV)\r\n");
    out.push_str("#   3. Exchange / IIS / Reverse-Proxy access logs\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::OnPremStreamingEngine;
    use crate::model::MissingLogRequest;

    #[test]
    fn passive_checklists_list_missing_channels_without_live_commands() {
        let mut report = OnPremStreamingEngine::new(None, None, 100).finalize(0);
        report.missing_log_requests.push(MissingLogRequest {
            priority: String::from("CRITICAL"),
            gap_id: String::from("GAP-TEST-1"),
            trigger_summary_en: String::from("Directory replication alert"),
            trigger_summary_ko: String::from("디렉터리 복제 경보"),
            missing_log_type_en: String::from("Security.evtx"),
            missing_log_type_ko: String::from("Security.evtx"),
            target_hosts: vec![String::from("DC01.corp.local")],
            expected_paths: vec![String::from("Security.evtx")],
            collection_command: String::from("Export via SIEM/Event Viewer"),
            forensic_purpose_en: String::from("Verify directory replication activity"),
            forensic_purpose_ko: String::from("디렉터리 복제 활동 확인"),
        });
        let collect = render_windows_collector_ps1(&report);
        assert!(collect.contains("DC01.corp.local"));
        assert!(collect.contains("Security.evtx"));
        let triage = render_windows_triage_ps1(&report);
        assert!(triage.contains("Passive checklist only"));
    }
}
