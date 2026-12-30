// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Streaming `inspect` and `analyze` orchestration engine for `fdai-log`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use fdai_domain_core::subscription_security_shield::cross_plane_correlator::ArmActivityRecord;
use fdai_domain_core::subscription_security_shield::entra_advanced_detectors::{
    is_ai_application_surface, is_ropc_protocol, is_single_factor_auth,
};
use fdai_domain_core::subscription_security_shield::entra_signin_detector::{
    classify_entra_error_code, parse_entra_signin_record_from_json,
    parse_rfc4180_csv_row, parse_risk_event_tokens_str, EntraSignInErrorClass, EntraSignInRecord,
};
use fdai_domain_core::subscription_security_shield::m365_audit_detector::{
    parse_m365_audit_record_from_json, M365AuditRecord,
};
use fdai_domain_core::subscription_security_shield::threat_signature_engine::{
    evaluate_threat_text, ThreatSurface,
};
use fdai_domain_core::subscription_security_shield::{
    parse_aoai_diagnostic_record_from_value, parse_arm_activity_record_from_value,
    parse_mg_rbac_record_from_value, EntraStreamingWatchlists, ForensicEvidenceItem,
    StreamingCrossPlaneAggregator, StreamingEntraSignInEvaluator, StreamingM365AuditEvaluator,
    StreamingWindowBudget,
};
use serde_json::Value;

use crate::index_cache::{
    compute_fingerprint, default_sidecar_index_path, load_valid_sidecar_index, save_sidecar_index,
    EntryTimeSpan, LogInspectionIndex, SourceFileFingerprint,
};
use crate::reader::{
    detect_plane_from_csv_headers, detect_plane_from_json_value, expand_input_paths,
    read_line_lossy, visit_path_streams, CustomColumnMap, DetectedLogPlane, StreamProgress,
    MAX_SINGLE_LINE_BYTES,
};
use crate::report::{
    build_pseudonymized_top_actors_from_totals, build_sp_secret_tracking_rows, CustomLogSummary,
    FullAnalysisBundle, ZeroPiiCliLogSummary, CLI_SUMMARY_SCHEMA_VERSION,
};

fn entra_daily_anomaly_hint(rec: &EntraSignInRecord) -> Option<&'static str> {
    let risk_state = rec.risk_state.trim();
    let risk_level = rec.risk_level_during_signin.trim();
    if risk_state.eq_ignore_ascii_case("atrisk")
        || risk_state.eq_ignore_ascii_case("confirmedcompromised")
        || risk_level.eq_ignore_ascii_case("high")
        || risk_level.eq_ignore_ascii_case("medium")
        || !rec.risk_event_types.is_empty()
    {
        return Some("high_risk_signin");
    }
    let err_class = match rec.error_code {
        Some(c) => classify_entra_error_code(c),
        None if rec.explicit_failure => EntraSignInErrorClass::OtherFailure,
        None => EntraSignInErrorClass::Success,
    };
    match err_class {
        EntraSignInErrorClass::Success => {
            if is_ropc_protocol(rec) {
                Some("ropc_bypass")
            } else if is_single_factor_auth(rec) && is_ai_application_surface(rec) {
                Some("mfa_less_ai_app")
            } else {
                None
            }
        }
        EntraSignInErrorClass::CredentialOrLockout => Some("cred_fail"),
        EntraSignInErrorClass::MfaDenied => Some("mfa_denied"),
        EntraSignInErrorClass::InvalidClientSecret => Some("invalid_client_secret"),
        EntraSignInErrorClass::ExpiredClientSecret => Some("expired_client_secret"),
        EntraSignInErrorClass::InvalidClientCertificate => Some("invalid_client_cert"),
        EntraSignInErrorClass::UnregisteredAppOrSp => Some("unregistered_app_probe"),
        EntraSignInErrorClass::ConditionalAccessBlocked => Some("ca_blocked"),
        EntraSignInErrorClass::MfaChallengeRequired
        | EntraSignInErrorClass::BenignDeviceOrSessionNoise
        | EntraSignInErrorClass::OtherFailure => None,
    }
}

fn m365_daily_anomaly_hint(rec: &M365AuditRecord) -> Option<&'static str> {
    let op = rec.operation.trim().to_ascii_lowercase();
    let mods = rec.modified_properties_summary.to_ascii_lowercase();
    if op.contains("federated identity credential") || mods.contains("federatedidentitycredential") {
        Some("oidc_fic")
    } else if op.contains("named location") || mods.contains("namedlocation") {
        Some("named_location")
    } else if op.contains("temporary access pass") || mods.contains("temporaryaccesspass") {
        Some("tap_issued")
    } else if ((op.contains("update application") || op.contains("update service principal"))
        && (op.contains("certificate") || op.contains("secret")))
        || op.contains("add service principal credentials")
        || op.contains("add app role assignment")
    {
        Some("entra_app_secret_persistence")
    } else if op.contains("consent to application")
        || op.contains("add oauth2permissiongrant")
        || op.contains("add delegated permission grant")
    {
        Some("oauth_consent_and_grants")
    } else if op.contains("add member to role")
        || op.contains("add eligible member to role")
        || op.contains("add-rolegroupmember")
    {
        Some("privileged_role_escalation")
    } else if op.contains("conditional access policy")
        && (op.contains("update") || op.contains("delete") || op.contains("disable"))
    {
        Some("entra_ca_policy_tampering")
    } else if op.contains("deleted security info")
        || op.contains("disable strong authentication")
        || op.contains("admin registered security info")
    {
        Some("entra_mfa_method_tampering")
    } else if op.contains("federation settings on domain")
        || op.contains("set domain authentication")
        || op.contains("add unverified domain")
    {
        Some("entra_federation_backdoor")
    } else if op.contains("add owner to application")
        || op.contains("add owner to service principal")
    {
        Some("entra_app_owner_hijack")
    } else if rec.has_forwarding_or_hide_rule
        || op == "new-inboxrule"
        || op == "set-inboxrule"
        || op == "new-transportrule"
    {
        Some("exchange_bec_inbox_rule")
    } else if op.contains("dlprulematch") {
        Some("dlp_rule_match")
    } else {
        None
    }
}
use crate::time_util::{
    extract_fast_timestamp_ms, parse_flexible_timestamp_ms, unix_ms_to_iso_utc, MS_PER_HOUR,
};

#[derive(Clone, Debug)]
pub struct InspectOptions {
    pub inputs: Vec<PathBuf>,
    pub hourly: bool,
    pub no_cache: bool,
    pub quiet: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AnalyzeOptions {
    pub inputs: Vec<PathBuf>,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub buffer_hours: u32,
    pub max_actors: usize,
    pub max_ips: usize,
    pub local_ioc_detail: bool,
    pub no_cache: bool,
    pub quiet: bool,
    pub custom_cols: CustomColumnMap,
    pub watchlists: EntraStreamingWatchlists,
}

/// Parses an offline IOC / blocked-IP CSV or newline-delimited list into `EntraStreamingWatchlists`.
pub fn load_watchlists_from_files(
    ioc_file: Option<&Path>,
    blocked_ip_file: Option<&Path>,
    corp_nat_ips: &[String],
) -> Result<EntraStreamingWatchlists, String> {
    let mut wl = EntraStreamingWatchlists::default();
    for ip in corp_nat_ips {
        for part in ip.split(',') {
            let t = part.trim();
            if !t.is_empty() {
                wl.corp_nat_ips.insert(t.to_string());
            }
        }
    }
    if let Some(p) = ioc_file {
        let content = std::fs::read_to_string(p)
            .map_err(|e| format!("failed to read --ioc-file `{}`: {e}", p.display()))?;
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let first = line
                .split([',', '\t', ';'])
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"');
            let low = first.to_ascii_lowercase();
            if low.is_empty() || matches!(low.as_str(), "ip" | "indicator" | "ioc" | "value" | "actor" | "app_id") {
                continue;
            }
            if first.parse::<std::net::IpAddr>().is_ok() {
                wl.prior_ioc_ips.insert(first.to_string());
            } else if first.contains('@') {
                wl.prior_ioc_actors.insert(low);
            } else {
                wl.prior_ioc_apps.insert(low);
            }
        }
    }
    if let Some(p) = blocked_ip_file {
        let content = std::fs::read_to_string(p)
            .map_err(|e| format!("failed to read --blocked-ip-file `{}`: {e}", p.display()))?;
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let first = line
                .split([',', '\t', ';'])
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"');
            if first.parse::<std::net::IpAddr>().is_ok() {
                wl.blocked_location_ips.insert(first.to_string());
            }
        }
    }
    Ok(wl)
}

struct AnalyzeContext {
    now_ms: i64,
    prewarm_from_ms: Option<i64>,
    to_ms: Option<i64>,
    custom_cols: CustomColumnMap,
    entra_eval: StreamingEntraSignInEvaluator,
    m365_eval: StreamingM365AuditEvaluator,
    cross_agg: StreamingCrossPlaneAggregator,
    custom_summary: CustomLogSummary,
    custom_forensic: Vec<ForensicEvidenceItem>,
    daily_index: LogInspectionIndex,
    planes_seen: BTreeSet<String>,
    total_rows_seen: u64,
    skipped_out_of_window: u64,
    malformed_rows: u64,
    saw_entra: bool,
    saw_m365: bool,
}

struct CustomRowFields<'a> {
    ts: i64,
    actor: String,
    ip: String,
    severity_hint: String,
    entry_id: &'a str,
    line_no: u64,
}

impl AnalyzeContext {
    fn in_prewarm_bounds(&self, ts_ms: i64) -> bool {
        if let Some(min_ms) = self.prewarm_from_ms {
            if ts_ms < min_ms {
                return false;
            }
        }
        if let Some(max_ms) = self.to_ms {
            if ts_ms > max_ms {
                return false;
            }
        }
        true
    }

    fn process_json_record(&mut self, plane: DetectedLogPlane, v: &Value, entry_id: &str, line_no: u64) {
        self.planes_seen.insert(plane.as_str().to_string());
        match plane {
            DetectedLogPlane::EntraSignIn => {
                let rec = parse_entra_signin_record_from_json(v, self.now_ms);
                if !self.in_prewarm_bounds(rec.timestamp_ms) {
                    self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
                    return;
                }
                self.saw_entra = true;
                let is_noise = rec.error_code.is_some_and(|c| {
                    classify_entra_error_code(c) == EntraSignInErrorClass::BenignDeviceOrSessionNoise
                });
                let hint = entra_daily_anomaly_hint(&rec);
                self.daily_index.record_observation(
                    Some(rec.timestamp_ms),
                    "entra_signin",
                    is_noise,
                    hint,
                    false,
                );
                self.check_structured_threat_signatures(
                    "entra_signin",
                    rec.timestamp_ms,
                    &rec.user_principal_name,
                    &rec.ip_address,
                    &rec.resource_display_name,
                    &[&rec.user_agent, &rec.app_display_name, &rec.resource_display_name],
                    entry_id,
                    line_no,
                );
                self.entra_eval.push_record(&rec, entry_id, line_no);
            }
            DetectedLogPlane::M365Audit => {
                let rec = parse_m365_audit_record_from_json(v, self.now_ms);
                if !self.in_prewarm_bounds(rec.timestamp_ms) {
                    self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
                    return;
                }
                self.saw_m365 = true;
                let hint = m365_daily_anomaly_hint(&rec);
                self.daily_index
                    .record_observation(Some(rec.timestamp_ms), "m365_audit", false, hint, false);
                self.check_structured_threat_signatures(
                    "m365_audit",
                    rec.timestamp_ms,
                    &rec.actor,
                    &rec.client_ip,
                    &rec.target_hint,
                    &[
                        &rec.user_agent,
                        &rec.target_hint,
                        &rec.modified_properties_summary,
                        &rec.secret_display_name,
                    ],
                    entry_id,
                    line_no,
                );
                self.m365_eval.push_record(&rec, entry_id, line_no);
            }
            DetectedLogPlane::ArmActivity => {
                if let Some(aoai) = parse_aoai_diagnostic_record_from_value(v, self.now_ms) {
                    self.cross_agg.push_aoai_diagnostic_record(aoai);
                }
                if let Some(mg) = parse_mg_rbac_record_from_value(v) {
                    self.cross_agg.push_mg_rbac_record(mg);
                }
                let rec = parse_arm_activity_record_from_value(v, self.now_ms);
                if !self.in_prewarm_bounds(rec.timestamp_ms) {
                    self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
                    return;
                }
                self.daily_index
                    .record_observation(Some(rec.timestamp_ms), "arm_activity", false, None, false);
                self.check_structured_threat_signatures(
                    "arm_activity",
                    rec.timestamp_ms,
                    &rec.caller,
                    &rec.caller_ip,
                    &rec.resource_id,
                    &[&rec.user_agent, &rec.operation, &rec.resource_id],
                    entry_id,
                    line_no,
                );
                self.cross_agg.push_arm_record(&rec, entry_id, line_no);
            }
            DetectedLogPlane::CustomLog => {
                if let Some(aoai) = parse_aoai_diagnostic_record_from_value(v, self.now_ms) {
                    self.cross_agg.push_aoai_diagnostic_record(aoai);
                }
                if let Some(mg) = parse_mg_rbac_record_from_value(v) {
                    self.cross_agg.push_mg_rbac_record(mg);
                }
                let raw = v.to_string();
                let ts = self
                    .custom_cols
                    .ts_col
                    .as_deref()
                    .and_then(|c| v.get(c).and_then(Value::as_str))
                    .and_then(parse_flexible_timestamp_ms)
                    .or_else(|| extract_fast_timestamp_ms(&raw))
                    .unwrap_or(self.now_ms);
                if !self.in_prewarm_bounds(ts) {
                    self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
                    return;
                }
                let actor = self
                    .custom_cols
                    .actor_col
                    .as_deref()
                    .and_then(|c| v.get(c).and_then(Value::as_str))
                    .unwrap_or("")
                    .to_string();
                let ip = self
                    .custom_cols
                    .ip_col
                    .as_deref()
                    .and_then(|c| v.get(c).and_then(Value::as_str))
                    .unwrap_or("")
                    .to_string();
                let severity_hint = self
                    .custom_cols
                    .severity_col
                    .as_deref()
                    .and_then(|c| v.get(c).and_then(Value::as_str))
                    .unwrap_or("")
                    .to_string();
                self.record_custom_finding(
                    &raw,
                    CustomRowFields {
                        ts,
                        actor,
                        ip,
                        severity_hint,
                        entry_id,
                        line_no,
                    },
                );
            }
        }
    }

    fn process_json_value_or_envelope(
        &mut self,
        v: &Value,
        entry_id: &str,
        line_no: u64,
    ) {
        for key in ["records", "value", "signInLogs", "rows"] {
            if let Some(arr) = v.get(key).and_then(Value::as_array) {
                for item in arr {
                    let pl = detect_plane_from_json_value(item);
                    self.process_json_record(pl, item, entry_id, line_no);
                }
                return;
            }
        }
        let pl = detect_plane_from_json_value(v);
        self.process_json_record(pl, v, entry_id, line_no);
    }

    /// F1: Ultra-fast pre-filtered `threat_signature_engine` evaluation on structured JSON fields.
    /// Keeps 10M+ normal rows at ~0ns overhead while catching embedded exploit/injection payloads.
    #[allow(clippy::too_many_arguments)]
    fn check_structured_threat_signatures(
        &mut self,
        plane: &str,
        ts: i64,
        actor: &str,
        ip: &str,
        target: &str,
        fields: &[&str],
        entry_id: &str,
        line_no: u64,
    ) {
        if self.custom_forensic.len() >= 2_048 {
            return;
        }
        for &raw in fields {
            if raw.len() < 12 || !looks_like_embedded_threat_payload(raw) {
                continue;
            }
            let hits = evaluate_threat_text(ThreatSurface::Any, raw);
            if let Some(first) = hits.first() {
                *self
                    .custom_summary
                    .threat_rule_hits
                    .entry(String::from("structured_threat_signature"))
                    .or_insert(0) += 1;
                let detail = format!(
                    "Structured threat signature [{}] matched on {plane}: {}",
                    first.rule.id, first.rule.title
                );
                self.custom_forensic.push(ForensicEvidenceItem {
                    timestamp_ms: ts,
                    plane: plane.to_string(),
                    category: String::from("structured_threat_signature"),
                    severity: first.rule.severity.as_str().to_string(),
                    score_x100: first.rule.severity.score_x100(),
                    actor: actor.to_string(),
                    ip_address: ip.to_string(),
                    country: String::new(),
                    user_agent: String::new(),
                    app_or_workload: format!("ThreatSig:{}", first.rule.id),
                    target_resource: target.to_string(),
                    source_file: entry_id.to_string(),
                    source_line: line_no,
                    detail,
                });
                break;
            }
        }
    }

    fn process_custom_line(
        &mut self,
        raw: &str,
        csv: Option<(&[String], &[String])>,
        entry_id: &str,
        line_no: u64,
    ) {
        let col_get = |name: Option<&str>| -> String {
            let (Some(n), Some((hdrs, cells))) = (name, csv) else {
                return String::new();
            };
            hdrs.iter()
                .position(|h| h.trim().eq_ignore_ascii_case(n))
                .and_then(|i| cells.get(i))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let ts_col_val = col_get(self.custom_cols.ts_col.as_deref());
        let ts = parse_flexible_timestamp_ms(&ts_col_val)
            .or_else(|| extract_fast_timestamp_ms(raw))
            .unwrap_or(self.now_ms);
        if !self.in_prewarm_bounds(ts) {
            self.skipped_out_of_window = self.skipped_out_of_window.saturating_add(1);
            return;
        }
        let actor = col_get(self.custom_cols.actor_col.as_deref());
        let ip = col_get(self.custom_cols.ip_col.as_deref());
        let severity_hint = col_get(self.custom_cols.severity_col.as_deref());
        self.record_custom_finding(
            raw,
            CustomRowFields {
                ts,
                actor,
                ip,
                severity_hint,
                entry_id,
                line_no,
            },
        );
    }

    fn record_custom_finding(&mut self, raw: &str, fields: CustomRowFields<'_>) {
        self.custom_summary.rows_evaluated = self.custom_summary.rows_evaluated.saturating_add(1);
        let low = raw.to_ascii_lowercase();
        let sev_low = fields.severity_hint.trim().to_ascii_lowercase();
        let is_err = sev_low.contains("err")
            || sev_low.contains("crit")
            || sev_low.contains("fatal")
            || sev_low.contains("high")
            || low.contains("error")
            || low.contains("critical")
            || low.contains("fatal");
        let is_warn = !is_err
            && (sev_low.contains("warn") || sev_low.contains("med") || low.contains("warn"));
        if is_err {
            self.custom_summary.error_rows = self.custom_summary.error_rows.saturating_add(1);
        }
        if is_warn {
            self.custom_summary.warning_rows = self.custom_summary.warning_rows.saturating_add(1);
        }
        let hits = evaluate_threat_text(ThreatSurface::Any, raw);
        let hint = if !hits.is_empty() {
            self.custom_summary.threat_matched_rows =
                self.custom_summary.threat_matched_rows.saturating_add(1);
            for h in &hits {
                *self
                    .custom_summary
                    .threat_rule_hits
                    .entry(h.rule.id.to_string())
                    .or_insert(0) += 1;
                if self.custom_forensic.len() < 512 {
                    self.custom_forensic.push(ForensicEvidenceItem {
                        timestamp_ms: fields.ts,
                        plane: String::from("custom_log"),
                        category: format!("sig:{}", h.rule.id),
                        severity: h.rule.severity.as_str().to_string(),
                        score_x100: h.rule.severity.score_x100(),
                        actor: fields.actor.clone(),
                        ip_address: fields.ip.clone(),
                        country: String::new(),
                        user_agent: String::new(),
                        app_or_workload: String::from("custom_log"),
                        target_resource: String::new(),
                        source_file: fields.entry_id.to_string(),
                        source_line: fields.line_no,
                        detail: format!("Matched threat rule {} ({})", h.rule.id, h.rule.title),
                    });
                }
            }
            Some("threat_signature")
        } else if is_err {
            Some("error_log")
        } else {
            None
        };
        self.daily_index
            .record_observation(Some(fields.ts), "custom_log", false, hint, false);
    }
}

fn looks_like_embedded_threat_payload(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    low.contains("${")
        || low.contains("jndi:")
        || low.contains("../")
        || low.contains("..\\")
        || low.contains("<script")
        || low.contains("union select")
        || low.contains("' or '1'='1")
        || low.contains("sqlmap")
        || low.contains("nikto")
        || low.contains("nuclei")
        || low.contains("mimikatz")
        || low.contains("rubeus")
        || low.contains("bloodhound")
        || low.contains("aadinternals")
        || low.contains("roadrecon")
        || low.contains("ignore previous")
        || low.contains("cmd.exe")
        || low.contains("/bin/sh")
        || low.contains("encodedcommand")
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn quick_line_anomaly_hint(line: &str) -> (bool, Option<&'static str>) {
    let low = line.to_ascii_lowercase();
    if low.contains("50155") || low.contains("70044") || low.contains("50074") {
        return (true, None);
    }
    if low.contains("atrisk")
        || low.contains("maliciousipaddress")
        || low.contains("leakedcredentials")
        || low.contains("passwordspray")
    {
        return (false, Some("high_risk_signin"));
    }
    if low.contains("500121") {
        return (false, Some("mfa_denied"));
    }
    if low.contains("50126") || low.contains("50053") || low.contains("invalidusernameorpassword") {
        return (false, Some("credential_failure"));
    }
    if low.contains("new-inboxrule")
        || low.contains("set-inboxrule")
        || low.contains("certificates and secrets")
        || low.contains("add member to role")
        || low.contains("listkeys")
        || low.contains("diagnosticsettings/delete")
    {
        return (false, Some("privileged_or_persistence"));
    }
    if low.contains("harddelete") || low.contains("dlprulematch") || low.contains("highestriskvba") {
        return (false, Some("exfil_or_destruction"));
    }
    (false, None)
}

/// 1-pass streaming `inspect`: discovers dates, hourly buckets, noise vs anomaly spike dates,
/// and caches per-entry time spans into `.fdai-idx.json`.
pub fn run_inspect(opts: &InspectOptions) -> Result<LogInspectionIndex, String> {
    let files = expand_input_paths(&opts.inputs)?;
    let fingerprints: Vec<SourceFileFingerprint> = files
        .iter()
        .filter(|p| p.as_os_str() != "-")
        .filter_map(|p| compute_fingerprint(p))
        .collect();

    let cache_path = opts
        .inputs
        .first()
        .filter(|p| p.as_os_str() != "-")
        .map(|p| default_sidecar_index_path(p));

    if !opts.no_cache && !opts.hourly {
        if let Some(ref cp) = cache_path {
            if let Some(cached) = load_valid_sidecar_index(cp, &fingerprints) {
                return Ok(cached);
            }
        }
    }

    let mut index = LogInspectionIndex::new(fingerprints, now_unix_ms());
    let mut progress = StreamProgress::new(opts.quiet);

    for path in &files {
        visit_path_streams(path, |entry_id, logical_name, reader| {
            inspect_single_stream(
                entry_id,
                logical_name,
                reader,
                opts.hourly,
                &mut index,
                &mut progress,
            )
        })?;
    }

    if !opts.no_cache {
        if let Some(ref cp) = cache_path {
            let _ = save_sidecar_index(cp, &index);
        }
    }
    Ok(index)
}

/// Constant-RAM streaming JSON object extractor over top-level JSON arrays (`[ {...}, ... ]`)
/// or Azure diagnostic envelope arrays (`{ "records": [ {...}, ... ] }`, `"value"`, `"signInLogs"`).
/// Never loads the whole file into memory; caps any individual JSON element at `MAX_SINGLE_LINE_BYTES`.
fn visit_streaming_json_objects<F>(
    initial_chunk: &str,
    reader: &mut dyn BufRead,
    mut on_object: F,
) -> Result<u64, String>
where
    F: FnMut(u64, &str),
{
    let mut in_array = false;
    let mut obj_depth: usize = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut current: Vec<u8> = Vec::with_capacity(4096);
    let mut record_idx = 0_u64;
    let mut bytes_scanned = 0_u64;
    let mut saw_initial = false;
    let mut buf = [0u8; 64 * 1024];

    loop {
        let slice: &[u8] = if !saw_initial {
            saw_initial = true;
            initial_chunk.as_bytes()
        } else {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("streaming json read error: {e}"))?;
            if n == 0 {
                break;
            }
            bytes_scanned = bytes_scanned.saturating_add(n as u64);
            &buf[..n]
        };

        for &b in slice {
            if obj_depth == 0 {
                if !in_array {
                    if b == b'[' {
                        in_array = true;
                    }
                    continue;
                }
                if b == b'{' {
                    obj_depth = 1;
                    in_string = false;
                    escaped = false;
                    current.clear();
                    current.push(b);
                } else if b == b']' {
                    in_array = false;
                }
                continue;
            }

            if current.len() < MAX_SINGLE_LINE_BYTES {
                current.push(b);
            }
            if in_string {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    in_string = false;
                }
                continue;
            }
            match b {
                b'"' => in_string = true,
                b'{' => obj_depth = obj_depth.saturating_add(1),
                b'}' => {
                    obj_depth = obj_depth.saturating_sub(1);
                    if obj_depth == 0 {
                        record_idx = record_idx.saturating_add(1);
                        let obj_text = String::from_utf8_lossy(&current);
                        on_object(record_idx, &obj_text);
                        current.clear();
                    }
                }
                _ => {}
            }
        }
    }
    Ok(bytes_scanned)
}

fn is_multiline_json_envelope_start(trimmed: &str) -> bool {
    if !trimmed.starts_with('{') {
        return false;
    }
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        return false;
    }
    trimmed.contains("\"records\"")
        || trimmed.contains("\"value\"")
        || trimmed.contains("\"signInLogs\"")
        || trimmed == "{"
}

fn inspect_single_stream(
    entry_id: &str,
    logical_name: &str,
    reader: &mut dyn BufRead,
    track_hourly: bool,
    index: &mut LogInspectionIndex,
    progress: &mut StreamProgress,
) -> Result<(), String> {
    let mut raw_buf: Vec<u8> = Vec::with_capacity(8192);
    let mut line = String::new();
    let mut span = EntryTimeSpan {
        entry_id: entry_id.to_string(),
        plane: String::from("custom_log"),
        min_ts_ms: None,
        max_ts_ms: None,
        total_rows: 0,
    };
    let mut plane = DetectedLogPlane::CustomLog;
    let mut header_checked = false;
    let is_tsv = logical_name.ends_with(".tsv");

    loop {
        let n = read_line_lossy(reader, &mut raw_buf, &mut line)?;
        if n == 0 {
            break;
        }
        index.total_bytes_scanned = index.total_bytes_scanned.saturating_add(n as u64);
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }

        if !header_checked {
            header_checked = true;
            if trimmed.starts_with('[') || is_multiline_json_envelope_start(trimmed) {
                let mut plane_detected = false;
                let extra_bytes = visit_streaming_json_objects(trimmed, reader, |_, obj_text| {
                    if !plane_detected {
                        if let Ok(v) = serde_json::from_str::<Value>(obj_text) {
                            plane = detect_plane_from_json_value(&v);
                            span.plane = plane.as_str().to_string();
                            plane_detected = true;
                        }
                    }
                    let ts = extract_fast_timestamp_ms(obj_text);
                    let (is_noise, hint) = quick_line_anomaly_hint(obj_text);
                    if let Some(t) = ts {
                        span.min_ts_ms = Some(span.min_ts_ms.map_or(t, |m| m.min(t)));
                        span.max_ts_ms = Some(span.max_ts_ms.map_or(t, |m| m.max(t)));
                    }
                    span.total_rows = span.total_rows.saturating_add(1);
                    index.record_observation(ts, plane.as_str(), is_noise, hint, track_hourly);
                    progress.tick(1, obj_text.len() as u64, entry_id);
                })?;
                index.total_bytes_scanned = index.total_bytes_scanned.saturating_add(extra_bytes);
                break;
            } else if trimmed.starts_with('{') {
                if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                    let probe = v
                        .get("records")
                        .or_else(|| v.get("value"))
                        .or_else(|| v.get("signInLogs"))
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                        .unwrap_or(&v);
                    plane = detect_plane_from_json_value(probe);
                    span.plane = plane.as_str().to_string();
                }
            } else {
                let delim = if is_tsv || (!trimmed.contains(',') && trimmed.contains('\t')) {
                    '\t'
                } else {
                    ','
                };
                let headers = split_delimited_line(trimmed, delim);
                if headers.len() >= 2 {
                    plane = detect_plane_from_csv_headers(&headers);
                    span.plane = plane.as_str().to_string();
                    continue;
                }
            }
        }

        let ts = extract_fast_timestamp_ms(trimmed);
        if let Some(t) = ts {
            span.min_ts_ms = Some(span.min_ts_ms.map_or(t, |m| m.min(t)));
            span.max_ts_ms = Some(span.max_ts_ms.map_or(t, |m| m.max(t)));
        }
        span.total_rows = span.total_rows.saturating_add(1);
        let (is_noise, hint) = quick_line_anomaly_hint(trimmed);
        index.record_observation(ts, plane.as_str(), is_noise, hint, track_hourly);
        progress.tick(1, n as u64, entry_id);
    }

    index.entries.push(span);
    Ok(())
}

fn split_delimited_line(line: &str, delim: char) -> Vec<String> {
    if delim == ',' {
        parse_rfc4180_csv_row(line)
    } else {
        line.split(delim).map(|s| s.trim().to_string()).collect()
    }
}

fn csv_row_to_entra(headers: &[String], row: &[String], default_ts: i64) -> EntraSignInRecord {
    let find = |cands: &[&str]| -> Option<usize> {
        for (i, h) in headers.iter().enumerate() {
            let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
            if cands.iter().any(|c| *c == low) {
                return Some(i);
            }
        }
        None
    };
    let get = |idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let ts_str = get(find(&["createddatetime", "timegenerated", "date (utc)", "timestamp"]));
    let ts = parse_flexible_timestamp_ms(&ts_str).unwrap_or(default_ts);
    let err_str = get(find(&["status.errorcode", "resulttype", "sign-in error code", "errorcode"]));
    let error_code = err_str.parse::<i64>().ok();
    let loc_str = get(find(&["locationdetails"]));
    let loc_val = if loc_str.starts_with('{') {
        serde_json::from_str::<Value>(&loc_str).ok()
    } else {
        None
    };
    let dev_str = get(find(&["devicedetail"]));
    let dev_val = if dev_str.starts_with('{') {
        serde_json::from_str::<Value>(&dev_str).ok()
    } else {
        None
    };
    let lat = get(find(&["location.geocoordinates.latitude", "latitude"]))
        .parse::<f64>()
        .ok()
        .or_else(|| {
            loc_val
                .as_ref()
                .and_then(|v| v.pointer("/geoCoordinates/latitude"))
                .and_then(Value::as_f64)
        });
    let lon = get(find(&["location.geocoordinates.longitude", "longitude"]))
        .parse::<f64>()
        .ok()
        .or_else(|| {
            loc_val
                .as_ref()
                .and_then(|v| v.pointer("/geoCoordinates/longitude"))
                .and_then(Value::as_f64)
        });
    let risk_tokens = parse_risk_event_tokens_str(&get(find(&[
        "riskeventtypes_v2",
        "riskeventtypes",
    ])));
    let sp_name = get(find(&["serviceprincipalname"]));
    let sp_id = get(find(&["serviceprincipalid"]));
    let app_id = {
        let a = get(find(&["appid", "application id"]));
        if a.is_empty() { sp_id.clone() } else { a }
    };
    let upn = {
        let u = get(find(&["userprincipalname", "user", "username"]));
        if u.is_empty() { sp_name.clone() } else { u }
    };
    let country = {
        let c = get(find(&["location.countryorregion", "country", "location"]));
        if !c.is_empty() {
            c
        } else {
            loc_val
                .as_ref()
                .and_then(|v| v.get("countryOrRegion").and_then(Value::as_str))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        }
    };
    let device_id = {
        let d = get(find(&["devicedetail.deviceid", "deviceid"]));
        if !d.is_empty() {
            d
        } else {
            dev_val
                .as_ref()
                .and_then(|v| v.get("deviceId").and_then(Value::as_str))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        }
    };
    let is_managed = dev_val
        .as_ref()
        .and_then(|v| v.get("isManaged"))
        .and_then(Value::as_bool);
    let is_compliant = dev_val
        .as_ref()
        .and_then(|v| v.get("isCompliant"))
        .and_then(Value::as_bool);
    let ca_pol_str = get(find(&["conditionalaccesspolicies", "appliedconditionalaccesspolicies"]));
    let applied_ca_policies_count = if ca_pol_str.starts_with('[') {
        serde_json::from_str::<Value>(&ca_pol_str)
            .ok()
            .and_then(|v| v.as_array().map(Vec::len))
    } else {
        None
    };

    EntraSignInRecord {
        timestamp_ms: ts,
        event_id: get(find(&["id", "uniquetokenidentifier"])),
        user_principal_name: upn,
        ip_address: get(find(&["ipaddress", "ip address", "calleripaddress"])),
        error_code,
        explicit_failure: error_code.is_some_and(|c| c != 0),
        conditional_access_status: get(find(&["conditionalaccessstatus"])),
        risk_state: get(find(&["riskstate"])),
        risk_level_during_signin: get(find(&["risklevelduringsignin", "risklevel"])),
        risk_detail: get(find(&["riskdetail"])),
        risk_event_types: risk_tokens,
        country_or_region: country,
        latitude: lat,
        longitude: lon,
        user_agent: get(find(&["useragent"])),
        client_app_used: get(find(&["clientappused"])),
        app_display_name: get(find(&["appdisplayname", "application"])),
        is_managed,
        is_compliant,
        authentication_protocol: get(find(&["authenticationprotocol"])),
        authentication_requirement: get(find(&["authenticationrequirement"])),
        app_id,
        resource_display_name: get(find(&["resourcedisplayname", "resource"])),
        sp_credential_key_id: get(find(&["serviceprincipalcredentialkeyid", "credentialkeyid"])),
        sp_credential_thumbprint: get(find(&[
            "serviceprincipalcredentialthumbprint",
            "thumbprint",
        ])),
        managed_identity_type: get(find(&["managedidentitytype"])),
        federated_credential_id: get(find(&["federatedcredentialid"])),
        service_principal_id: sp_id,
        service_principal_name: sp_name,
        resource_tenant_id: get(find(&["resourcetenantid"])),
        home_tenant_id: get(find(&["hometenantid"])),
        cross_tenant_access_type: get(find(&["crosstenantaccesstype"])).to_ascii_lowercase(),
        device_id,
        applied_ca_policies_count,
        context_only: false,
    }
}

fn csv_row_to_m365(headers: &[String], row: &[String], default_ts: i64) -> M365AuditRecord {
    let find = |cands: &[&str]| -> Option<usize> {
        for (i, h) in headers.iter().enumerate() {
            let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
            if cands.iter().any(|c| *c == low) {
                return Some(i);
            }
        }
        None
    };
    let get = |idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let audit_json_str = get(find(&["auditdata"]));
    if let Ok(val) = serde_json::from_str::<Value>(&audit_json_str) {
        let mut rec = parse_m365_audit_record_from_json(&val, default_ts);
        if rec.actor.is_empty() {
            rec.actor = get(find(&["userids", "userid", "계정"]));
        }
        if rec.operation.is_empty() {
            rec.operation = get(find(&["operations", "operation", "작업"]));
        }
        if rec.workload.is_empty() {
            rec.workload = get(find(&["workload", "서비스"]));
        }
        return rec;
    }
    // Azure Log Analytics `AuditLogs` CSV format (`OperationName`, `InitiatedBy`, `TargetResources`, `AdditionalDetails`)
    if find(&["operationname", "initiatedby", "targetresources", "loggedbyservice"]).is_some() {
        let mut map = serde_json::Map::new();
        for (i, h) in headers.iter().enumerate() {
            let key = h.trim().trim_start_matches('\u{feff}');
            if let Some(val) = row.get(i) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    map.insert(key.to_string(), Value::String(trimmed.to_string()));
                }
            }
        }
        return parse_m365_audit_record_from_json(&Value::Object(map), default_ts);
    }
    let ts_str = get(find(&["creationdate", "creationtime", "timegenerated", "시각(utc)", "timestamp"]));
    let ts = parse_flexible_timestamp_ms(&ts_str).unwrap_or(default_ts);
    let op = get(find(&["operations", "operation", "operationname", "작업"]));
    M365AuditRecord {
        timestamp_ms: ts,
        event_id: get(find(&["id", "recordid"])),
        actor: get(find(&["userids", "userid", "계정"])),
        operation: op.clone(),
        workload: get(find(&["workload", "loggedbyservice", "서비스"])),
        record_type: get(find(&["recordtype", "aadoperationtype", "레코드유형"])),
        result_status: get(find(&["resultstatus", "result", "결과"])),
        client_ip: get(find(&["clientip", "ip", "ipaddress"])),
        target_hint: get(find(&["objectid", "target"])),
        has_forwarding_or_hide_rule: op.to_ascii_lowercase().contains("inboxrule"),
        ..Default::default()
    }
}

fn csv_row_to_arm(headers: &[String], row: &[String], default_ts: i64) -> ArmActivityRecord {
    let find = |cands: &[&str]| -> Option<usize> {
        for (i, h) in headers.iter().enumerate() {
            let low = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
            if cands.iter().any(|c| *c == low) {
                return Some(i);
            }
        }
        None
    };
    let get = |idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let ts_str = get(find(&["eventtimestamp", "timegenerated", "timestamp", "time"]));
    let timestamp_ms = parse_flexible_timestamp_ms(&ts_str).unwrap_or(default_ts);
    let resource_id = get(find(&["resourceid", "_resourceid"]));
    let mut subscription_id = get(find(&["subscriptionid"]));
    if subscription_id.is_empty() {
        let low_res = resource_id.to_ascii_lowercase();
        if let Some(pos) = low_res.find("/subscriptions/") {
            let after = &resource_id[pos + "/subscriptions/".len()..];
            subscription_id = after.split('/').next().unwrap_or("").to_string();
        }
    }
    ArmActivityRecord {
        timestamp_ms,
        subscription_id,
        caller: get(find(&["caller", "callerupn", "user"])),
        caller_ip: get(find(&["calleripaddress", "callerip", "ipaddress"])),
        user_agent: get(find(&["useragent"])),
        operation: get(find(&["operationname", "operationnamevalue"])).to_ascii_lowercase(),
        resource_id,
        status: get(find(&["status", "activitystatusvalue", "resulttype"])),
        ..ArmActivityRecord::default()
    }
}

/// Full bounded-memory streaming analysis across one or more files/directories/archives.
pub fn run_analyze(opts: &AnalyzeOptions) -> Result<FullAnalysisBundle, String> {
    let started = Instant::now();
    let now_ms = now_unix_ms();
    let files = expand_input_paths(&opts.inputs)?;
    let fingerprints: Vec<SourceFileFingerprint> = files
        .iter()
        .filter(|p| p.as_os_str() != "-")
        .filter_map(|p| compute_fingerprint(p))
        .collect();

    let cached_index = if !opts.no_cache {
        opts.inputs
            .first()
            .filter(|p| p.as_os_str() != "-")
            .map(|p| default_sidecar_index_path(p))
            .and_then(|cp| load_valid_sidecar_index(&cp, &fingerprints))
    } else {
        None
    };

    let buffer_ms = i64::from(opts.buffer_hours) * MS_PER_HOUR;
    let prewarm_from_ms = opts.from_ms.map(|f| f.saturating_sub(buffer_ms));

    let budget = StreamingWindowBudget {
        max_tracked_actors: opts.max_actors.max(256),
        max_tracked_ips: opts.max_ips.max(256),
        max_signals: 4_096,
        max_forensic_items: 2_048,
        eviction_horizon_ms: i64::from(opts.buffer_hours.max(24)) * MS_PER_HOUR,
        report_from_ms: opts.from_ms,
        report_to_ms: opts.to_ms,
    };

    let mut entra_eval = StreamingEntraSignInEvaluator::new(budget.clone());
    entra_eval.set_watchlists(opts.watchlists.clone());
    let mut m365_eval = StreamingM365AuditEvaluator::new(budget.clone());
    m365_eval.set_watchlists(&opts.watchlists);

    let mut ctx = AnalyzeContext {
        now_ms,
        prewarm_from_ms,
        to_ms: opts.to_ms,
        custom_cols: opts.custom_cols.clone(),
        entra_eval,
        m365_eval,
        cross_agg: StreamingCrossPlaneAggregator::new(budget),
        custom_summary: CustomLogSummary::default(),
        custom_forensic: Vec::new(),
        daily_index: LogInspectionIndex::new(Vec::new(), now_ms),
        planes_seen: BTreeSet::new(),
        total_rows_seen: 0,
        skipped_out_of_window: 0,
        malformed_rows: 0,
        saw_entra: false,
        saw_m365: false,
    };
    let mut progress = StreamProgress::new(opts.quiet);

    for path in &files {
        visit_path_streams(path, |entry_id, logical_name, reader| {
            if let Some(ref idx) = cached_index {
                if idx.entry_can_be_skipped(entry_id, prewarm_from_ms, opts.to_ms) {
                    return Ok(());
                }
            }
            let mut raw_buf: Vec<u8> = Vec::with_capacity(8192);
            let mut line = String::new();
            let mut line_no = 0_u64;
            let mut csv_headers: Option<Vec<String>> = None;
            let mut csv_delim = ',';
            let mut plane = DetectedLogPlane::CustomLog;
            let mut initialized = false;
            let is_tsv = logical_name.ends_with(".tsv");

            loop {
                let n = read_line_lossy(reader, &mut raw_buf, &mut line)?;
                if n == 0 {
                    break;
                }
                let trimmed = line.trim().trim_start_matches('\u{feff}');
                if trimmed.is_empty() {
                    continue;
                }
                line_no = line_no.saturating_add(1);

                if !initialized {
                    initialized = true;
                    if trimmed.starts_with('[') || is_multiline_json_envelope_start(trimmed) {
                        let _ = visit_streaming_json_objects(trimmed, reader, |rec_idx, obj_text| {
                            ctx.total_rows_seen = ctx.total_rows_seen.saturating_add(1);
                            progress.tick(1, obj_text.len() as u64, entry_id);
                            if ctx.prewarm_from_ms.is_some() || ctx.to_ms.is_some() {
                                if let Some(fast_ts) = extract_fast_timestamp_ms(obj_text) {
                                    if !ctx.in_prewarm_bounds(fast_ts) {
                                        ctx.skipped_out_of_window =
                                            ctx.skipped_out_of_window.saturating_add(1);
                                        return;
                                    }
                                }
                            }
                            match serde_json::from_str::<Value>(obj_text) {
                                Ok(v) => ctx.process_json_value_or_envelope(&v, entry_id, rec_idx),
                                Err(_) => {
                                    ctx.malformed_rows = ctx.malformed_rows.saturating_add(1);
                                }
                            }
                        })?;
                        break;
                    } else if !trimmed.starts_with('{') {
                        csv_delim = if is_tsv || (!trimmed.contains(',') && trimmed.contains('\t')) {
                            '\t'
                        } else {
                            ','
                        };
                        let hdrs = split_delimited_line(trimmed, csv_delim);
                        if hdrs.len() >= 2 {
                            plane = detect_plane_from_csv_headers(&hdrs);
                            ctx.planes_seen.insert(plane.as_str().to_string());
                            csv_headers = Some(hdrs);
                            continue;
                        }
                    }
                }

                ctx.total_rows_seen = ctx.total_rows_seen.saturating_add(1);
                progress.tick(1, n as u64, entry_id);

                if ctx.prewarm_from_ms.is_some() || ctx.to_ms.is_some() {
                    if let Some(fast_ts) = extract_fast_timestamp_ms(trimmed) {
                        if !ctx.in_prewarm_bounds(fast_ts) {
                            ctx.skipped_out_of_window = ctx.skipped_out_of_window.saturating_add(1);
                            continue;
                        }
                    }
                }

                if trimmed.starts_with('{') {
                    match serde_json::from_str::<Value>(trimmed) {
                        Ok(v) => ctx.process_json_value_or_envelope(&v, entry_id, line_no),
                        Err(_) => {
                            ctx.malformed_rows = ctx.malformed_rows.saturating_add(1);
                        }
                    }
                } else if let Some(ref hdrs) = csv_headers {
                    let cells = split_delimited_line(trimmed, csv_delim);
                    match plane {
                        DetectedLogPlane::EntraSignIn => {
                            ctx.saw_entra = true;
                            let rec = csv_row_to_entra(hdrs, &cells, ctx.now_ms);
                            if !ctx.in_prewarm_bounds(rec.timestamp_ms) {
                                ctx.skipped_out_of_window =
                                    ctx.skipped_out_of_window.saturating_add(1);
                                continue;
                            }
                            let is_noise = rec.error_code.is_some_and(|c| {
                                classify_entra_error_code(c)
                                    == EntraSignInErrorClass::BenignDeviceOrSessionNoise
                            });
                            let hint = entra_daily_anomaly_hint(&rec);
                            ctx.daily_index.record_observation(
                                Some(rec.timestamp_ms),
                                "entra_signin",
                                is_noise,
                                hint,
                                false,
                            );
                            ctx.entra_eval.push_record(&rec, entry_id, line_no);
                        }
                        DetectedLogPlane::M365Audit => {
                            ctx.saw_m365 = true;
                            let rec = csv_row_to_m365(hdrs, &cells, ctx.now_ms);
                            if !ctx.in_prewarm_bounds(rec.timestamp_ms) {
                                ctx.skipped_out_of_window =
                                    ctx.skipped_out_of_window.saturating_add(1);
                                continue;
                            }
                            let hint = m365_daily_anomaly_hint(&rec);
                            ctx.daily_index.record_observation(
                                Some(rec.timestamp_ms),
                                "m365_audit",
                                false,
                                hint,
                                false,
                            );
                            ctx.m365_eval.push_record(&rec, entry_id, line_no);
                        }
                        DetectedLogPlane::ArmActivity => {
                            let rec = csv_row_to_arm(hdrs, &cells, ctx.now_ms);
                            if !ctx.in_prewarm_bounds(rec.timestamp_ms) {
                                ctx.skipped_out_of_window =
                                    ctx.skipped_out_of_window.saturating_add(1);
                                continue;
                            }
                            ctx.daily_index.record_observation(
                                Some(rec.timestamp_ms),
                                "arm_activity",
                                false,
                                None,
                                false,
                            );
                            ctx.cross_agg.push_arm_record(&rec, entry_id, line_no);
                        }
                        DetectedLogPlane::CustomLog => {
                            ctx.process_custom_line(trimmed, Some((hdrs, &cells)), entry_id, line_no);
                        }
                    }
                } else {
                    ctx.planes_seen.insert(String::from("custom_log"));
                    ctx.process_custom_line(trimmed, None, entry_id, line_no);
                }
            }
            Ok(())
        })?;
    }

    let entra_report = if ctx.saw_entra {
        Some(ctx.entra_eval.finish())
    } else {
        None
    };
    let m365_report = if ctx.saw_m365 {
        Some(ctx.m365_eval.finish())
    } else {
        None
    };
    let cross_report = ctx
        .cross_agg
        .correlate(entra_report.as_ref(), m365_report.as_ref(), now_ms);

    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    for (cat, &cnt) in &cross_report.category_totals {
        if cnt > 0 {
            let add = usize::try_from(cnt).unwrap_or(usize::MAX);
            let slot = category_counts.entry(cat.clone()).or_insert(0);
            *slot = slot.saturating_add(add);
        }
    }
    for (rule_id, &cnt) in &ctx.custom_summary.threat_rule_hits {
        if cnt > 0 {
            let add = usize::try_from(cnt).unwrap_or(usize::MAX);
            let key = if rule_id == "structured_threat_signature" {
                rule_id.clone()
            } else {
                format!("sig:{rule_id}")
            };
            let slot = category_counts.entry(key).or_insert(0);
            *slot = slot.saturating_add(add);
        }
    }
    let mut max_score = 0_u32;
    for item in cross_report
        .forensic_timeline
        .iter()
        .chain(ctx.custom_forensic.iter())
    {
        max_score = max_score.max(item.score_x100);
        if cross_report.category_totals.is_empty() && ctx.custom_summary.threat_rule_hits.is_empty()
        {
            *category_counts.entry(item.category.clone()).or_insert(0) += 1;
        }
    }

    let mut entra_metrics = BTreeMap::new();
    if let Some(ref e) = entra_report {
        let s = &e.summary;
        entra_metrics.insert(String::from("records_evaluated"), s.records_evaluated as u64);
        entra_metrics.insert(String::from("success_count"), s.success_count as u64);
        entra_metrics.insert(
            String::from("credential_failure_count"),
            s.credential_failure_count as u64,
        );
        entra_metrics.insert(
            String::from("benign_noise_suppressed"),
            s.benign_noise_suppressed as u64,
        );
        entra_metrics.insert(String::from("high_risk_events"), s.high_risk_events as u64);
        entra_metrics.insert(
            String::from("high_risk_compromises"),
            s.high_risk_compromises as u64,
        );
        entra_metrics.insert(String::from("spray_ips_detected"), s.spray_ips_detected as u64);
        entra_metrics.insert(
            String::from("spray_ips_compromised"),
            s.spray_ips_compromised as u64,
        );
        entra_metrics.insert(
            String::from("nat_proxy_dampened_ips"),
            s.nat_proxy_dampened_ips as u64,
        );
        entra_metrics.insert(
            String::from("impossible_travel_users"),
            s.impossible_travel_users as u64,
        );
        entra_metrics.insert(String::from("mfa_fatigue_users"), s.mfa_fatigue_users as u64);
        entra_metrics.insert(
            String::from("post_denial_breakout_users"),
            s.post_denial_breakout_users as u64,
        );
        entra_metrics.insert(String::from("ropc_bypass_events"), s.ropc_bypass_events as u64);
        entra_metrics.insert(
            String::from("mfa_less_ai_app_events"),
            s.mfa_less_ai_app_events as u64,
        );
        entra_metrics.insert(
            String::from("invalid_client_secret_count"),
            s.invalid_client_secret_count as u64,
        );
        entra_metrics.insert(
            String::from("expired_client_secret_count"),
            s.expired_client_secret_count as u64,
        );
        entra_metrics.insert(
            String::from("invalid_client_cert_count"),
            s.invalid_client_cert_count as u64,
        );
        entra_metrics.insert(
            String::from("unregistered_app_probe_count"),
            s.unregistered_app_probe_count as u64,
        );
        entra_metrics.insert(
            String::from("sp_secret_replay_events"),
            s.sp_secret_replay_events as u64,
        );
        entra_metrics.insert(
            String::from("script_ua_anomalies"),
            s.script_ua_anomalies as u64,
        );
        entra_metrics.insert(
            String::from("mfa_block_to_sf_bypass_events"),
            s.mfa_block_to_sf_bypass_events as u64,
        );
        entra_metrics.insert(
            String::from("cognitive_token_events"),
            s.cognitive_token_events as u64,
        );
        entra_metrics.insert(String::from("batch_relogin_ips"), s.batch_relogin_ips as u64);
        entra_metrics.insert(
            String::from("parallel_client_bursts"),
            s.parallel_client_bursts as u64,
        );
        entra_metrics.insert(
            String::from("distributed_spray_waves"),
            s.distributed_spray_waves as u64,
        );
        entra_metrics.insert(
            String::from("mfa_fatigue_compromises"),
            s.mfa_fatigue_compromises as u64,
        );
        entra_metrics.insert(
            String::from("cross_tenant_ropc_bypasses"),
            s.cross_tenant_ropc_bypasses as u64,
        );
        entra_metrics.insert(
            String::from("device_code_flow_events"),
            s.device_code_flow_events as u64,
        );
        entra_metrics.insert(String::from("lockout_dos_waves"), s.lockout_dos_waves as u64);
        entra_metrics.insert(
            String::from("proxy_pool_takeovers"),
            s.proxy_pool_takeovers as u64,
        );
        entra_metrics.insert(
            String::from("mfa_cross_country_jumps"),
            s.mfa_cross_country_jumps as u64,
        );
        entra_metrics.insert(
            String::from("sp_key_reuse_compromises"),
            s.sp_key_reuse_compromises as u64,
        );
        entra_metrics.insert(
            String::from("sp_cross_sweep_events"),
            s.sp_cross_sweep_events as u64,
        );
        entra_metrics.insert(
            String::from("sp_anomalous_script_events"),
            s.sp_anomalous_script_events as u64,
        );
        entra_metrics.insert(String::from("prior_ioc_hits"), s.prior_ioc_hits as u64);
        entra_metrics.insert(
            String::from("blocked_location_bypasses"),
            s.blocked_location_bypasses as u64,
        );
        entra_metrics.insert(
            String::from("dismissed_risk_compromises"),
            s.dismissed_risk_compromises as u64,
        );
        entra_metrics.insert(
            String::from("duplicate_rows_skipped"),
            s.duplicate_rows_skipped as u64,
        );
        entra_metrics.insert(
            String::from("sp_secret_tracked_count"),
            cross_report.sp_secret_tracking.len() as u64,
        );
        entra_metrics.insert(String::from("evicted_actors"), e.evicted_actors);
    }

    let mut m365_metrics = BTreeMap::new();
    if let Some(ref m) = m365_report {
        let s = &m.summary;
        m365_metrics.insert(String::from("records_evaluated"), s.records_evaluated as u64);
        m365_metrics.insert(String::from("distinct_workloads"), s.distinct_workloads as u64);
        m365_metrics.insert(
            String::from("entra_persistence_events"),
            s.entra_persistence_events as u64,
        );
        m365_metrics.insert(
            String::from("oauth_consent_and_grant_events"),
            s.oauth_consent_and_grant_events as u64,
        );
        m365_metrics.insert(
            String::from("role_escalation_events"),
            s.role_escalation_events as u64,
        );
        m365_metrics.insert(
            String::from("inbox_or_forwarding_rule_events"),
            s.inbox_or_forwarding_rule_events as u64,
        );
        m365_metrics.insert(
            String::from("mass_mail_harvest_users"),
            s.mass_mail_harvest_users as u64,
        );
        m365_metrics.insert(
            String::from("mass_file_download_users"),
            s.mass_file_download_users as u64,
        );
        m365_metrics.insert(String::from("hard_delete_events"), s.hard_delete_events as u64);
        m365_metrics.insert(
            String::from("dlp_rule_match_events"),
            s.dlp_rule_match_events as u64,
        );
        m365_metrics.insert(
            String::from("ephemeral_app_secret_chains"),
            s.ephemeral_app_secret_chains as u64,
        );
        m365_metrics.insert(
            String::from("risk_dismissal_events"),
            s.risk_dismissal_events as u64,
        );
        m365_metrics.insert(
            String::from("risk_dismissal_bursts"),
            s.risk_dismissal_bursts as u64,
        );
        m365_metrics.insert(
            String::from("mass_user_delete_bursts"),
            s.mass_user_delete_bursts as u64,
        );
        m365_metrics.insert(
            String::from("mass_user_restore_bursts"),
            s.mass_user_restore_bursts as u64,
        );
        m365_metrics.insert(
            String::from("pim_permanent_role_grants"),
            s.pim_permanent_role_grants as u64,
        );
        m365_metrics.insert(
            String::from("cross_tenant_policy_changes"),
            s.cross_tenant_policy_changes as u64,
        );
        m365_metrics.insert(
            String::from("mass_app_mutation_bursts"),
            s.mass_app_mutation_bursts as u64,
        );
        m365_metrics.insert(
            String::from("off_nat_admin_events"),
            s.off_nat_admin_events as u64,
        );
        m365_metrics.insert(
            String::from("mfa_method_deletions"),
            s.mfa_method_deletions as u64,
        );
        m365_metrics.insert(
            String::from("account_compromised_confirmations"),
            s.account_compromised_confirmations as u64,
        );
        m365_metrics.insert(
            String::from("duplicate_rows_skipped"),
            s.duplicate_rows_skipped as u64,
        );
        m365_metrics.insert(
            String::from("suspicious_secret_naming_events"),
            s.suspicious_secret_naming_events as u64,
        );
        m365_metrics.insert(
            String::from("external_sharing_events"),
            s.external_sharing_events as u64,
        );
        m365_metrics.insert(
            String::from("highest_risk_vba_events"),
            s.highest_risk_vba_events as u64,
        );
    }

    let mut arm_metrics = BTreeMap::new();
    if cross_report.arm_rows_seen > 0 {
        arm_metrics.insert(String::from("arm_rows_seen"), cross_report.arm_rows_seen);
        arm_metrics.insert(
            String::from("distinct_subscriptions"),
            cross_report.distinct_subscriptions as u64,
        );
        arm_metrics.insert(
            String::from("ai_accounts_created"),
            cross_report.ai_accounts_created as u64,
        );
        arm_metrics.insert(
            String::from("ai_deployments_created"),
            cross_report.ai_deployments_created as u64,
        );
        arm_metrics.insert(
            String::from("ai_listkeys_calls"),
            cross_report.ai_listkeys_calls as u64,
        );
        arm_metrics.insert(
            String::from("cross_sub_ai_sprawl_actors"),
            cross_report.cross_sub_ai_sprawl_actors as u64,
        );
    }

    let retained_signals = entra_report.as_ref().map_or(0, |e| e.signals.len())
        + m365_report.as_ref().map_or(0, |m| m.signals.len())
        + cross_report.signals.len()
        + ctx.custom_forensic.len();
    let total_category_hits: usize = category_counts
        .values()
        .copied()
        .fold(0usize, usize::saturating_add);
    let signals_emitted = total_category_hits.max(retained_signals);

    let in_window_rows = entra_report.as_ref().map_or(0, |e| e.in_window_rows)
        + m365_report.as_ref().map_or(0, |m| m.in_window_rows)
        + cross_report.arm_rows_seen
        + ctx.custom_summary.rows_evaluated;
    let prewarm_rows = entra_report.as_ref().map_or(0, |e| e.prewarm_rows);

    let top_actors = build_pseudonymized_top_actors_from_totals(
        &cross_report.actor_hit_totals,
        &cross_report.forensic_timeline,
        now_ms,
        ctx.total_rows_seen,
    );
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);

    let summary = ZeroPiiCliLogSummary {
        schema: String::from(CLI_SUMMARY_SCHEMA_VERSION),
        generated_at_utc: unix_ms_to_iso_utc(now_ms),
        tool_version: String::from(env!("CARGO_PKG_VERSION")),
        privacy_boundary: String::from("zero_pii_local_cli_summary"),
        raw_file_persisted: false,
        from_utc: opts.from_ms.map(unix_ms_to_iso_utc),
        to_utc: opts.to_ms.map(unix_ms_to_iso_utc),
        buffer_hours: opts.buffer_hours,
        files_scanned: files.len(),
        total_rows_seen: ctx.total_rows_seen,
        in_window_rows,
        prewarm_rows,
        skipped_out_of_window_rows: ctx.skipped_out_of_window,
        malformed_rows: ctx.malformed_rows,
        elapsed_ms,
        planes_detected: ctx.planes_seen.into_iter().collect(),
        signals_emitted,
        max_score_x100: max_score,
        category_counts,
        daily_summary: ctx.daily_index.daily_buckets,
        entra_metrics,
        m365_metrics,
        arm_metrics,
        custom_summary: if ctx.custom_summary.rows_evaluated > 0 {
            Some(ctx.custom_summary)
        } else {
            None
        },
        ap16_killchain_detected: cross_report.ap16_killchain_detected,
        shared_ip_bridges: cross_report.shared_ip_bridges,
        shared_actor_bridges: cross_report.shared_actor_bridges,
        extended_148_findings_count: cross_report.extended_148_findings_count,
        bitemporal_edges_count: cross_report.bitemporal_edges_count,
        top_pseudonymized_actors: top_actors,
        sp_secret_tracking: build_sp_secret_tracking_rows(
            &cross_report.sp_secret_tracking,
            now_ms,
            ctx.total_rows_seen,
            opts.local_ioc_detail,
        ),
        remediation_checklist: cross_report.remediation_checklist.clone(),
    };

    Ok(FullAnalysisBundle {
        summary,
        entra: entra_report,
        m365: m365_report,
        cross_plane: cross_report,
        custom_forensic: ctx.custom_forensic,
        local_ioc_detail: opts.local_ioc_detail,
        pseudonym_seed_ms: now_ms,
    })
}
