//! Bounded-memory streaming evaluators for M365 Unified Audit Logs & Cross-Plane Kill-Chain Correlation.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde_json::Value;

use super::extended_bridge::{
    build_cross_plane_remediation_checklist, classify_arm_high_risk_operation,
    correlate_cross_plane_ir_gaps, merge_sp_secret_tracking,
    promote_cross_plane_and_extended_forensics, synthesize_extended_runtime_events,
};
use super::m365_extended_rules::{
    is_credential_add_op, is_credential_remove_op, is_fic_operation, M365ExtendedAuditState,
    M365ExtendedEvent,
};
use super::sp_secret_and_advanced::SpSecretTrackingEntry;
use super::{
    push_forensic_stratified, push_signal_stratified, retain_top_actor_hits, ForensicEvidenceItem,
    StreamingEntraReport, StreamingWindowBudget,
};
use crate::subscription_security_shield::cross_plane_correlator::{
    evaluate_cross_plane_correlation, extract_subscription_from_arm_id, AoaiDiagnosticRecord,
    ArmActivityRecord, ContainmentWatchEntry, MgRbacAssignmentRecord, AI_SPRAWL_MIN_ACCOUNTS,
    AI_SPRAWL_MIN_SUBSCRIPTIONS,
};
use crate::subscription_security_shield::entra_signin_detector::parse_iso8601_utc_ms;
use crate::subscription_security_shield::extended_threats::{
    evaluate_extended_148_threats, extended_findings_to_activity_signals,
    promote_extended_findings_to_bitemporal_edges, ExtendedTelemetryBundle,
};
use crate::subscription_security_shield::m365_audit_detector::{
    EphemeralSecretWindow, M365AuditDetectionSummary, M365AuditRecord,
    FILE_DOWNLOAD_BURST_THRESHOLD, FILE_DOWNLOAD_CRITICAL_THRESHOLD,
    MACRO_BLOCK_BURST_THRESHOLD, MAIL_ACCESS_EVENT_BURST_THRESHOLD,
    MAIL_ACCESS_ITEM_BURST_THRESHOLD, MAIL_ACCESS_ITEM_CRITICAL_THRESHOLD,
    MASS_DELETE_BURST_THRESHOLD, SENSITIVITY_OPEN_BURST_THRESHOLD,
    UAL_CRED_FAIL_IP_SPRAY_THRESHOLD, UAL_CRED_FAIL_USER_THRESHOLD,
};
use crate::subscription_security_shield::security_ontology_distiller::{
    distill_security_events_to_ontology, SecurityConfounderContext,
};

#[derive(Clone, Debug, Default)]
struct StreamUalActorState {
    last_seen_ms: i64,
    last_access_seq: u64,
    mail_access_events: usize,
    mail_items_accessed: usize,
    file_downloads: usize,
    delete_events: usize,
    macro_blocks: usize,
    sensitivity_opens: usize,
    cred_fails: usize,
    is_anomalous: bool,
    emitted_mail_harvest: bool,
    emitted_file_exfil: bool,
    emitted_mass_delete: bool,
    emitted_macro: bool,
    emitted_sensitivity: bool,
    emitted_cred_fail: bool,
    secret_adds: Vec<(i64, String, String)>,
    secret_deletes: Vec<(i64, String)>,
}

#[derive(Clone, Debug, Default)]
struct StreamUalIpState {
    last_seen_ms: i64,
    last_access_seq: u64,
    failed_users: BTreeSet<String>,
    total_fails: u64,
    sample_file: String,
    sample_line: u64,
}

/// Result of streaming evaluation over arbitrarily large M365 / Purview Unified Audit Logs.
#[derive(Clone, Debug, Default)]
pub struct StreamingM365Report {
    pub summary: M365AuditDetectionSummary,
    pub ephemeral_secret_windows: Vec<EphemeralSecretWindow>,
    pub signals: Vec<SecurityActivitySignal>,
    pub forensic_items: Vec<ForensicEvidenceItem>,
    pub category_totals: BTreeMap<String, u64>,
    pub actor_hit_totals: BTreeMap<String, u64>,
    pub total_rows_seen: u64,
    pub in_window_rows: u64,
    pub evicted_actors: u64,
    pub suspicious_actors: BTreeSet<String>,
    pub suspicious_ips: BTreeSet<String>,
    pub dismissed_risk_targets: BTreeMap<String, (i64, String)>,
    pub disabled_accounts: BTreeMap<String, (i64, String)>,
    pub enabled_accounts: BTreeMap<String, (i64, String, bool)>,
    pub remediated_password_or_session: BTreeMap<String, i64>,
    pub retained_suspicious_records: Vec<M365AuditRecord>,
    pub sp_secret_audit_entries: Vec<SpSecretTrackingEntry>,
}

/// Bounded-memory streaming detector for Microsoft 365 / Purview Unified Audit Logs.
pub struct StreamingM365AuditEvaluator {
    budget: StreamingWindowBudget,
    summary: M365AuditDetectionSummary,
    workloads: BTreeSet<String>,
    ephemeral_secret_windows: Vec<EphemeralSecretWindow>,
    ext_audit: M365ExtendedAuditState,
    corp_nat_ips: BTreeSet<String>,
    seen_event_ids: BTreeSet<String>,
    seen_event_order: VecDeque<String>,
    dismissal_ts_by_actor: BTreeMap<String, VecDeque<i64>>,
    emitted_dismissal_burst: BTreeSet<String>,
    delete_user_ts_by_actor: BTreeMap<String, VecDeque<i64>>,
    emitted_delete_user_burst: BTreeSet<String>,
    restore_user_ts_by_actor: BTreeMap<String, VecDeque<i64>>,
    emitted_restore_user_burst: BTreeSet<String>,
    app_mut_by_actor: BTreeMap<String, VecDeque<(i64, String)>>,
    emitted_app_mut_burst: BTreeSet<String>,
    dismissed_risk_targets: BTreeMap<String, (i64, String)>,
    disabled_accounts: BTreeMap<String, (i64, String)>,
    enabled_accounts: BTreeMap<String, (i64, String, bool)>,
    remediated_password_or_session: BTreeMap<String, i64>,
    signals: Vec<SecurityActivitySignal>,
    forensic_items: Vec<ForensicEvidenceItem>,
    category_totals: BTreeMap<String, u64>,
    actor_hit_totals: BTreeMap<String, u64>,
    actors: BTreeMap<String, StreamUalActorState>,
    ips: BTreeMap<String, StreamUalIpState>,
    suspicious_actors: BTreeSet<String>,
    suspicious_ips: BTreeSet<String>,
    retained_suspicious_records: Vec<M365AuditRecord>,
    total_rows_seen: u64,
    in_window_rows: u64,
    evicted_actors: u64,
    max_ts_ms: i64,
    access_seq: u64,
    signal_seq: u64,
}

fn is_ual_login_noise(logon_err: &str) -> bool {
    let low = logon_err.trim().to_ascii_lowercase();
    low.contains("interrupted")
        || low.contains("mfa")
        || low.contains("consent")
        || low.contains("expired")
        || low.contains("fresh")
        || low.contains("deviceauth")
        || low.contains("keepmesignedin")
        || low.contains("sso")
}

impl StreamingM365AuditEvaluator {
    #[must_use]
    pub fn new(budget: StreamingWindowBudget) -> Self {
        Self {
            budget,
            summary: M365AuditDetectionSummary::default(),
            workloads: BTreeSet::new(),
            ephemeral_secret_windows: Vec::new(),
            ext_audit: M365ExtendedAuditState::default(),
            corp_nat_ips: BTreeSet::new(),
            seen_event_ids: BTreeSet::new(),
            seen_event_order: VecDeque::new(),
            dismissal_ts_by_actor: BTreeMap::new(),
            emitted_dismissal_burst: BTreeSet::new(),
            delete_user_ts_by_actor: BTreeMap::new(),
            emitted_delete_user_burst: BTreeSet::new(),
            restore_user_ts_by_actor: BTreeMap::new(),
            emitted_restore_user_burst: BTreeSet::new(),
            app_mut_by_actor: BTreeMap::new(),
            emitted_app_mut_burst: BTreeSet::new(),
            dismissed_risk_targets: BTreeMap::new(),
            disabled_accounts: BTreeMap::new(),
            enabled_accounts: BTreeMap::new(),
            remediated_password_or_session: BTreeMap::new(),
            signals: Vec::new(),
            forensic_items: Vec::new(),
            category_totals: BTreeMap::new(),
            actor_hit_totals: BTreeMap::new(),
            actors: BTreeMap::new(),
            ips: BTreeMap::new(),
            suspicious_actors: BTreeSet::new(),
            suspicious_ips: BTreeSet::new(),
            retained_suspicious_records: Vec::new(),
            total_rows_seen: 0,
            in_window_rows: 0,
            evicted_actors: 0,
            max_ts_ms: i64::MIN,
            access_seq: 0,
            signal_seq: 0,
        }
    }

    fn record_category_and_actor(&mut self, category: &str, actor: &str) {
        *self
            .category_totals
            .entry(category.to_string())
            .or_insert(0) += 1;
        if !actor.trim().is_empty() && actor != "unknown-actor" {
            let cap = self.budget.max_tracked_actors.max(256);
            if self.actor_hit_totals.contains_key(actor) || self.actor_hit_totals.len() < cap {
                *self
                    .actor_hit_totals
                    .entry(actor.to_string())
                    .or_insert(0) += 1;
            }
        }
    }

    fn next_sig_id(&mut self, prefix: &str) -> String {
        self.signal_seq = self.signal_seq.saturating_add(1);
        format!("{prefix}-{:06}", self.signal_seq)
    }

    fn push_signal(&mut self, sig: SecurityActivitySignal) {
        push_signal_stratified(&mut self.signals, self.budget.max_signals, sig);
    }

    fn push_forensic(&mut self, item: ForensicEvidenceItem) {
        self.record_category_and_actor(&item.category, &item.actor);
        push_forensic_stratified(&mut self.forensic_items, self.budget.max_forensic_items, item);
    }

    fn emit_extended_events(
        &mut self,
        events: Vec<M365ExtendedEvent>,
        actor_key: &str,
        ip_key: &str,
        rec: &M365AuditRecord,
        source_file: &str,
        source_line: u64,
    ) -> bool {
        let mut any = false;
        for ev in events {
            any = true;
            let sid = self.next_sig_id(ev.sig_prefix);
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: ev.timestamp_ms,
                actor_id: actor_key.to_string(),
                target_node_id: ev.target.clone(),
                kind: ev.kind,
                anomaly_score_x100: ev.score_x100,
                detail: ev.detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: ev.timestamp_ms,
                plane: String::from("m365_audit"),
                category: String::from(ev.category),
                severity: String::from(ev.severity),
                score_x100: ev.score_x100,
                actor: actor_key.to_string(),
                ip_address: ip_key.to_string(),
                country: String::new(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.workload.clone(),
                target_resource: ev.target,
                source_file: source_file.to_string(),
                source_line,
                detail: ev.detail,
            });
        }
        any
    }

    fn evict_actors_if_needed(&mut self) {
        if self.actors.len() <= self.budget.max_tracked_actors {
            return;
        }
        let drop_n = self
            .actors
            .len()
            .saturating_sub((self.budget.max_tracked_actors * 7) / 8);
        let mut cands: Vec<(bool, u64, String)> = self
            .actors
            .iter()
            .map(|(k, st)| (st.is_anomalous, st.last_access_seq, k.clone()))
            .collect();
        cands.sort_by_key(|(anom, seq, _)| (*anom, *seq));
        for (_, _, k) in cands.into_iter().take(drop_n) {
            if self.actors.remove(&k).is_some() {
                self.evicted_actors = self.evicted_actors.saturating_add(1);
            }
        }
    }

    fn evict_ips_if_needed(&mut self) {
        if self.ips.len() <= self.budget.max_tracked_ips {
            return;
        }
        let drop_n = self
            .ips
            .len()
            .saturating_sub((self.budget.max_tracked_ips * 7) / 8);
        let mut cands: Vec<(usize, u64, String)> = self
            .ips
            .iter()
            .map(|(k, st)| (st.failed_users.len(), st.last_access_seq, k.clone()))
            .collect();
        cands.sort_by_key(|(fu, seq, _)| (*fu, *seq));
        for (_, _, k) in cands.into_iter().take(drop_n) {
            let _ = self.ips.remove(&k);
        }
    }

    /// Configures known corporate NAT egress IPs to flag off-NAT administrative audit actions.
    pub fn set_corp_nat_ips(&mut self, ips: BTreeSet<String>) {
        self.corp_nat_ips = ips;
    }

    fn is_duplicate_event_id(&mut self, event_id: &str) -> bool {
        let eid = event_id.trim();
        if eid.is_empty() {
            return false;
        }
        if self.seen_event_ids.contains(eid) {
            return true;
        }
        if self.seen_event_order.len() >= 65_536 {
            if let Some(oldest) = self.seen_event_order.pop_front() {
                let _ = self.seen_event_ids.remove(&oldest);
            }
        }
        let owned = eid.to_string();
        self.seen_event_ids.insert(owned.clone());
        self.seen_event_order.push_back(owned);
        false
    }

    /// Stream one normalized M365 Unified Audit Log / Entra AuditLogs record into the evaluator.
    pub fn push_record(&mut self, rec: &M365AuditRecord, source_file: &str, source_line: u64) {
        if self.is_duplicate_event_id(&rec.event_id) {
            self.summary.duplicate_rows_skipped =
                self.summary.duplicate_rows_skipped.saturating_add(1);
            return;
        }
        self.total_rows_seen = self.total_rows_seen.saturating_add(1);
        if rec.timestamp_ms > self.max_ts_ms {
            self.max_ts_ms = rec.timestamp_ms;
        }
        let in_window = self.budget.in_report_window(rec.timestamp_ms);
        if in_window {
            self.in_window_rows = self.in_window_rows.saturating_add(1);
            self.summary.records_evaluated = self.summary.records_evaluated.saturating_add(1);
            if !rec.workload.trim().is_empty() && self.workloads.len() < 256 {
                self.workloads.insert(rec.workload.trim().to_string());
            }
        }

        let actor_key = if rec.actor.trim().is_empty() {
            String::from("unknown-actor")
        } else {
            rec.actor.trim().to_ascii_lowercase()
        };
        let op_low =
            crate::subscription_security_shield::account_creation_burst::normalize_entra_operation_name(
                &rec.operation,
            );
        let ip_key = rec.client_ip.trim().to_string();
        let target_norm = if !rec.target_user_or_object.trim().is_empty() {
            rec.target_user_or_object.trim().to_ascii_lowercase()
        } else {
            rec.target_hint.trim().to_ascii_lowercase()
        };
        let mut suspicious = false;

        // Track IR lifecycle actions for cross-plane correlation (C12 / C13)
        if !target_norm.is_empty() {
            let mods_l = rec.modified_properties_summary.to_ascii_lowercase();
            if op_low == "dismissuser"
                || op_low.contains("dismiss user")
                || op_low.contains("confirm user safe")
            {
                if self.dismissed_risk_targets.len() < 4_096 {
                    self.dismissed_risk_targets
                        .insert(target_norm.clone(), (rec.timestamp_ms, actor_key.clone()));
                }
            } else if op_low == "disable account" {
                if self.disabled_accounts.len() < 4_096 {
                    self.disabled_accounts
                        .insert(target_norm.clone(), (rec.timestamp_ms, actor_key.clone()));
                }
            } else if op_low == "enable account" {
                if self.enabled_accounts.len() < 4_096 {
                    self.enabled_accounts.insert(
                        target_norm.clone(),
                        (rec.timestamp_ms, actor_key.clone(), rec.initiator_is_sync_service),
                    );
                }
            } else if op_low.contains("change user password")
                || op_low.contains("reset user password")
                || op_low.contains("update passwordprofile")
                || mods_l.contains("passwordprofile")
                || mods_l.contains("stsrefreshtokenvalidfrom")
                || op_low.contains("revoke")
            {
                let entry = self
                    .remediated_password_or_session
                    .entry(target_norm.clone())
                    .or_insert(rec.timestamp_ms);
                if rec.timestamp_ms > *entry {
                    *entry = rec.timestamp_ms;
                }
            }
        }

        let mods_low = rec.modified_properties_summary.to_ascii_lowercase();
        let mut ext_events: Vec<M365ExtendedEvent> = Vec::new();
        let is_cred_remove = is_credential_remove_op(rec, &op_low);
        let is_cred_add = is_credential_add_op(&op_low, &mods_low);
        if is_cred_add && !is_cred_remove {
            let is_temp_name = self.ext_audit.record_credential_add(
                rec,
                &actor_key,
                &op_low,
                &mods_low,
                in_window,
                &mut ext_events,
            );
            if in_window {
                suspicious = true;
                self.summary.entra_persistence_events =
                    self.summary.entra_persistence_events.saturating_add(1);
                if is_temp_name {
                    self.summary.suspicious_secret_naming_events =
                        self.summary.suspicious_secret_naming_events.saturating_add(1);
                }
                let is_fic = is_fic_operation(&op_low, &mods_low);
                let sid = self.next_sig_id(if is_fic { "ual-oidc-fic" } else { "ual-entra-cred" });
                let detail = format!(
                    "Entra credential persistence op={} app={} key_id={} secret={}",
                    rec.operation, rec.target_app_id, rec.secret_key_id, rec.secret_display_name
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: if rec.target_app_id.is_empty() {
                        rec.target_hint.clone()
                    } else {
                        rec.target_app_id.clone()
                    },
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 940,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from(if is_fic {
                        "entra_oidc_fic_tampering"
                    } else {
                        "entra_app_secret_persistence"
                    }),
                    severity: String::from("critical"),
                    score_x100: 940,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            let mut ep_match: Option<(String, i64, i64, String)> = None;
            {
                let st = self.actors.entry(actor_key.clone()).or_default();
                st.is_anomalous = true;
                if let Some(del_pos) = st.secret_deletes.iter().position(|(del_ts, app)| {
                    (app == &rec.target_app_id || app.is_empty() || rec.target_app_id.is_empty())
                        && *del_ts >= rec.timestamp_ms
                        && (*del_ts - rec.timestamp_ms) <= 24 * 3_600 * 1_000
                }) {
                    let (del_ts, del_app) = st.secret_deletes.remove(del_pos);
                    let resolved_app = if rec.target_app_id.is_empty() {
                        del_app
                    } else {
                        rec.target_app_id.clone()
                    };
                    if in_window || self.budget.in_report_window(del_ts) {
                        ep_match = Some((
                            resolved_app,
                            rec.timestamp_ms,
                            del_ts,
                            rec.secret_display_name.clone(),
                        ));
                    }
                } else if st.secret_adds.len() < 32 {
                    st.secret_adds.push((
                        rec.timestamp_ms,
                        rec.target_app_id.clone(),
                        rec.secret_display_name.clone(),
                    ));
                }
            }
            if let Some((resolved_app, from_ms, to_ms, sec_name)) = ep_match {
                suspicious = true;
                self.summary.ephemeral_app_secret_chains =
                    self.summary.ephemeral_app_secret_chains.saturating_add(1);
                if self.ephemeral_secret_windows.len() < 256 {
                    self.ephemeral_secret_windows.push(EphemeralSecretWindow {
                        actor: actor_key.clone(),
                        target_app_id: resolved_app.clone(),
                        secret_display_name: sec_name.clone(),
                        valid_from_ms: from_ms,
                        valid_to_ms: to_ms,
                        lifetime_secs: (to_ms - from_ms) / 1_000,
                    });
                }
                self.ext_audit.record_ephemeral_chain(
                    &resolved_app,
                    rec,
                    from_ms,
                    to_ms,
                    &sec_name,
                    &mut ext_events,
                );
            }
        } else if is_cred_remove {
            self.ext_audit.record_credential_removal(rec);
            let mut ep_match: Option<(String, i64, i64, String)> = None;
            {
                let st = self.actors.entry(actor_key.clone()).or_default();
                if let Some(pos) = st.secret_adds.iter().position(|(ts, app, _)| {
                    (app == &rec.target_app_id || app.is_empty() || rec.target_app_id.is_empty())
                        && rec.timestamp_ms >= *ts
                        && (rec.timestamp_ms - *ts) <= 24 * 3_600 * 1_000
                }) {
                    let (add_ts, app_id, sec_name) = st.secret_adds.remove(pos);
                    if in_window {
                        ep_match = Some((app_id, add_ts, rec.timestamp_ms, sec_name));
                    }
                } else if st.secret_deletes.len() < 32 {
                    st.is_anomalous = true;
                    st.secret_deletes
                        .push((rec.timestamp_ms, rec.target_app_id.clone()));
                }
            }
            if let Some((app_id, add_ts, rem_ts, sec_name)) = ep_match {
                suspicious = true;
                self.summary.ephemeral_app_secret_chains =
                    self.summary.ephemeral_app_secret_chains.saturating_add(1);
                if self.ephemeral_secret_windows.len() < 256 {
                    self.ephemeral_secret_windows.push(EphemeralSecretWindow {
                        actor: actor_key.clone(),
                        target_app_id: app_id.clone(),
                        secret_display_name: sec_name.clone(),
                        valid_from_ms: add_ts,
                        valid_to_ms: rem_ts,
                        lifetime_secs: (rem_ts - add_ts) / 1_000,
                    });
                }
                self.ext_audit.record_ephemeral_chain(
                    &app_id,
                    rec,
                    add_ts,
                    rem_ts,
                    &sec_name,
                    &mut ext_events,
                );
            }
        }

        if in_window {
            if op_low.contains("consent to application")
                || op_low.contains("add delegated permission grant")
                || op_low.contains("add service principal")
            {
                suspicious = true;
                self.summary.oauth_consent_and_grant_events =
                    self.summary.oauth_consent_and_grant_events.saturating_add(1);
                let sid = self.next_sig_id("ual-oauth");
                let detail =
                    format!("OAuth consent/grant op={} target={}", rec.operation, rec.target_hint);
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 850,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("oauth_consent_and_grants"),
                    severity: String::from("high"),
                    score_x100: 850,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("add member to role")
                || op_low.contains("add eligible member to role")
                || op_low.contains("add-rolegroupmember")
            {
                suspicious = true;
                self.summary.role_escalation_events =
                    self.summary.role_escalation_events.saturating_add(1);
                let sid = self.next_sig_id("ual-role-esc");
                let detail = format!(
                    "Privileged role escalation op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 920,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("privileged_role_escalation"),
                    severity: String::from("critical"),
                    score_x100: 920,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if rec.has_forwarding_or_hide_rule
                || op_low == "new-inboxrule"
                || op_low == "set-inboxrule"
                || op_low == "new-transportrule"
            {
                suspicious = true;
                self.summary.inbox_or_forwarding_rule_events =
                    self.summary.inbox_or_forwarding_rule_events.saturating_add(1);
                let sid = self.next_sig_id("ual-bec-rule");
                let detail = format!(
                    "Exchange BEC inbox/forwarding rule op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                    anomaly_score_x100: 910,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("exchange_bec_inbox_rule"),
                    severity: String::from("critical"),
                    score_x100: 910,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("conditional access policy")
                && (op_low.contains("add")
                    || op_low.contains("update")
                    || op_low.contains("delete")
                    || op_low.contains("disable"))
            {
                suspicious = true;
                let sid = self.next_sig_id("ual-ca-policy");
                let detail = format!(
                    "Entra Conditional Access policy tampered op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                    anomaly_score_x100: 930,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("entra_ca_policy_tampering"),
                    severity: String::from("critical"),
                    score_x100: 930,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("cross-tenant")
                || op_low.contains("crosstenant")
                || op_low.contains("multitenantorg")
                || op_low.contains("multi-tenant organization")
                || op_low.contains("b2b direct")
            {
                suspicious = true;
                self.summary.cross_tenant_policy_changes =
                    self.summary.cross_tenant_policy_changes.saturating_add(1);
                let sid = self.next_sig_id("entra-cross-tenant-policy");
                let detail = format!(
                    "Entra Cross-Tenant / MultiTenantOrg setting modified op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                    anomaly_score_x100: 935,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("entra_cross_tenant_policy_tampering"),
                    severity: String::from("critical"),
                    score_x100: 935,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if (op_low.contains("add member to role") || op_low.contains("create role assignment"))
                && !op_low.contains("eligible")
                && (op_low.contains("permanent") || op_low == "add member to role")
            {
                suspicious = true;
                self.summary.pim_permanent_role_grants =
                    self.summary.pim_permanent_role_grants.saturating_add(1);
                let sid = self.next_sig_id("entra-pim-permanent-role");
                let detail = format!(
                    "Entra PIM permanent (standing active) role grant op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 935,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("entra_pim_permanent_role_grant"),
                    severity: String::from("critical"),
                    score_x100: 935,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("deleted security info")
                || op_low.contains("delete platform credential")
                || op_low.contains("delete passwordless")
                || op_low.contains("delete authentication method")
                || op_low.contains("disable strong authentication")
                || op_low.contains("admin registered security info")
            {
                suspicious = true;
                self.summary.mfa_method_deletions =
                    self.summary.mfa_method_deletions.saturating_add(1);
                let sid = self.next_sig_id("ual-mfa-tamper");
                let detail = format!(
                    "Entra MFA / security info mutated op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 910,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("entra_mfa_method_tampering"),
                    severity: String::from("critical"),
                    score_x100: 910,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            // Risk dismissal burst (DismissUser >=10 in 30m)
            if op_low == "dismissuser"
                || op_low.contains("dismiss user")
                || op_low.contains("confirm user safe")
            {
                self.summary.risk_dismissal_events =
                    self.summary.risk_dismissal_events.saturating_add(1);
                let q = self.dismissal_ts_by_actor.entry(actor_key.clone()).or_default();
                q.push_back(rec.timestamp_ms);
                while q.len() > 64 {
                    let _ = q.pop_front();
                }
                let recent = q
                    .iter()
                    .filter(|&&t| (rec.timestamp_ms - t).abs() <= 30 * 60 * 1_000)
                    .count();
                if recent >= 10 && self.emitted_dismissal_burst.insert(actor_key.clone()) {
                    suspicious = true;
                    self.summary.risk_dismissal_bursts =
                        self.summary.risk_dismissal_bursts.saturating_add(1);
                    let sid = self.next_sig_id("entra-risk-dismissal-burst");
                    let detail = format!(
                        "Mass Identity Protection risk dismissal (DismissUser): {recent} users dismissed within 30m by `{actor_key}`"
                    );
                    self.push_signal(SecurityActivitySignal {
                        signal_id: sid,
                        event_time_ms: rec.timestamp_ms,
                        actor_id: actor_key.clone(),
                        target_node_id: String::from("entra:identity-protection"),
                        kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                        anomaly_score_x100: 950,
                        detail: detail.clone(),
                    });
                    self.push_forensic(ForensicEvidenceItem {
                        timestamp_ms: rec.timestamp_ms,
                        plane: String::from("m365_audit"),
                        category: String::from("entra_risk_dismissal_burst"),
                        severity: String::from("critical"),
                        score_x100: 950,
                        actor: actor_key.clone(),
                        ip_address: ip_key.clone(),
                        country: String::new(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.workload.clone(),
                        target_resource: rec.target_hint.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail,
                    });
                }
            }
            // Non-sync mass user delete / restore / app-state mutation bursts (C09/C10/C11)
            if !rec.initiator_is_sync_service {
                if op_low == "delete user" {
                    let q = self.delete_user_ts_by_actor.entry(actor_key.clone()).or_default();
                    q.push_back(rec.timestamp_ms);
                    while q.len() > 64 {
                        let _ = q.pop_front();
                    }
                    let recent = q
                        .iter()
                        .filter(|&&t| (rec.timestamp_ms - t).abs() <= 15 * 60 * 1_000)
                        .count();
                    if recent >= 20 && self.emitted_delete_user_burst.insert(actor_key.clone()) {
                        suspicious = true;
                        self.summary.mass_user_delete_bursts =
                            self.summary.mass_user_delete_bursts.saturating_add(1);
                        let sid = self.next_sig_id("entra-mass-user-delete");
                        let detail = format!(
                            "Mass Entra user deletion burst (non-sync): {recent} users deleted within 15m by `{actor_key}`"
                        );
                        self.push_signal(SecurityActivitySignal {
                            signal_id: sid,
                            event_time_ms: rec.timestamp_ms,
                            actor_id: actor_key.clone(),
                            target_node_id: String::from("entra:users"),
                            kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                            anomaly_score_x100: 945,
                            detail: detail.clone(),
                        });
                        self.push_forensic(ForensicEvidenceItem {
                            timestamp_ms: rec.timestamp_ms,
                            plane: String::from("m365_audit"),
                            category: String::from("entra_mass_user_delete_burst"),
                            severity: String::from("critical"),
                            score_x100: 945,
                            actor: actor_key.clone(),
                            ip_address: ip_key.clone(),
                            country: String::new(),
                            user_agent: rec.user_agent.clone(),
                            app_or_workload: rec.workload.clone(),
                            target_resource: rec.target_hint.clone(),
                            source_file: source_file.to_string(),
                            source_line,
                            detail,
                        });
                    }
                } else if op_low == "restore user" {
                    let q = self.restore_user_ts_by_actor.entry(actor_key.clone()).or_default();
                    q.push_back(rec.timestamp_ms);
                    while q.len() > 64 {
                        let _ = q.pop_front();
                    }
                    let recent = q
                        .iter()
                        .filter(|&&t| (rec.timestamp_ms - t).abs() <= 15 * 60 * 1_000)
                        .count();
                    if recent >= 20 && self.emitted_restore_user_burst.insert(actor_key.clone()) {
                        suspicious = true;
                        self.summary.mass_user_restore_bursts =
                            self.summary.mass_user_restore_bursts.saturating_add(1);
                        let sid = self.next_sig_id("entra-mass-user-restore");
                        let detail = format!(
                            "Mass Entra user restoration burst (non-sync): {recent} users restored within 15m by `{actor_key}`"
                        );
                        self.push_signal(SecurityActivitySignal {
                            signal_id: sid,
                            event_time_ms: rec.timestamp_ms,
                            actor_id: actor_key.clone(),
                            target_node_id: String::from("entra:users"),
                            kind: ActivitySignalKind::RbacEscalation,
                            anomaly_score_x100: 870,
                            detail: detail.clone(),
                        });
                        self.push_forensic(ForensicEvidenceItem {
                            timestamp_ms: rec.timestamp_ms,
                            plane: String::from("m365_audit"),
                            category: String::from("entra_mass_user_restore_burst"),
                            severity: String::from("high"),
                            score_x100: 870,
                            actor: actor_key.clone(),
                            ip_address: ip_key.clone(),
                            country: String::new(),
                            user_agent: rec.user_agent.clone(),
                            app_or_workload: rec.workload.clone(),
                            target_resource: rec.target_hint.clone(),
                            source_file: source_file.to_string(),
                            source_line,
                            detail,
                        });
                    }
                } else if op_low == "update application" || op_low == "update service principal" {
                    let app_t = if !rec.target_app_id.trim().is_empty() {
                        rec.target_app_id.trim().to_ascii_lowercase()
                    } else {
                        target_norm.clone()
                    };
                    if !app_t.is_empty() {
                        let q = self.app_mut_by_actor.entry(actor_key.clone()).or_default();
                        q.push_back((rec.timestamp_ms, app_t));
                        while q.len() > 64 {
                            let _ = q.pop_front();
                        }
                        let app_cnt = q
                            .iter()
                            .filter(|(t, _)| (rec.timestamp_ms - *t).abs() <= 60 * 60 * 1_000)
                            .map(|(_, a)| a.as_str())
                            .collect::<BTreeSet<&str>>()
                            .len();
                        if app_cnt >= 10 && self.emitted_app_mut_burst.insert(actor_key.clone()) {
                            suspicious = true;
                            self.summary.mass_app_mutation_bursts =
                                self.summary.mass_app_mutation_bursts.saturating_add(1);
                            let sid = self.next_sig_id("entra-mass-app-mutation");
                            let detail = format!(
                                "Mass Entra Application/SP mutation burst: {app_cnt} distinct apps/SPs modified within 60m by `{actor_key}`"
                            );
                            self.push_signal(SecurityActivitySignal {
                                signal_id: sid,
                                event_time_ms: rec.timestamp_ms,
                                actor_id: actor_key.clone(),
                                target_node_id: String::from("entra:applications"),
                                kind: ActivitySignalKind::StealthPersistenceMutated,
                                anomaly_score_x100: 880,
                                detail: detail.clone(),
                            });
                            self.push_forensic(ForensicEvidenceItem {
                                timestamp_ms: rec.timestamp_ms,
                                plane: String::from("m365_audit"),
                                category: String::from("entra_mass_app_mutation_burst"),
                                severity: String::from("high"),
                                score_x100: 880,
                                actor: actor_key.clone(),
                                ip_address: ip_key.clone(),
                                country: String::new(),
                                user_agent: rec.user_agent.clone(),
                                app_or_workload: rec.workload.clone(),
                                target_resource: rec.target_hint.clone(),
                                source_file: source_file.to_string(),
                                source_line,
                                detail,
                            });
                        }
                    }
                }
                // Off-NAT external IP high-risk admin action (when corporate NAT baseline configured)
                if suspicious
                    && !self.corp_nat_ips.is_empty()
                    && !ip_key.is_empty()
                    && !self.corp_nat_ips.contains(&ip_key)
                {
                    self.summary.off_nat_admin_events =
                        self.summary.off_nat_admin_events.saturating_add(1);
                    let sid = self.next_sig_id("entra-off-nat-admin");
                    let detail = format!(
                        "High-risk Entra admin operation performed outside corporate NAT (`{}` from external IP `{ip_key}`)",
                        rec.operation
                    );
                    self.push_signal(SecurityActivitySignal {
                        signal_id: sid,
                        event_time_ms: rec.timestamp_ms,
                        actor_id: actor_key.clone(),
                        target_node_id: rec.target_hint.clone(),
                        kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                        anomaly_score_x100: 855,
                        detail: detail.clone(),
                    });
                    self.push_forensic(ForensicEvidenceItem {
                        timestamp_ms: rec.timestamp_ms,
                        plane: String::from("m365_audit"),
                        category: String::from("entra_off_nat_admin_activity"),
                        severity: String::from("high"),
                        score_x100: 855,
                        actor: actor_key.clone(),
                        ip_address: ip_key.clone(),
                        country: String::new(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.workload.clone(),
                        target_resource: rec.target_hint.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail,
                    });
                }
            }
            if op_low.contains("federation settings on domain")
                || op_low.contains("set domain authentication")
                || op_low.contains("add unverified domain")
            {
                suspicious = true;
                let sid = self.next_sig_id("ual-fed-backdoor");
                let detail = format!(
                    "Entra domain federation / trust modified op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 950,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("entra_federation_backdoor"),
                    severity: String::from("critical"),
                    score_x100: 950,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("add owner to application")
                || op_low.contains("add owner to service principal")
            {
                suspicious = true;
                self.ext_audit.record_owner_add(rec, &actor_key, &mut ext_events);
                let sid = self.next_sig_id("ual-app-owner");
                let detail = format!(
                    "Entra application / SP owner added op={} target={}",
                    rec.operation, rec.target_hint
                );
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 860,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("entra_app_owner_hijack"),
                    severity: String::from("high"),
                    score_x100: 860,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("dlprulematch") {
                suspicious = true;
                self.summary.dlp_rule_match_events =
                    self.summary.dlp_rule_match_events.saturating_add(1);
                let sid = self.next_sig_id("ual-dlp");
                let detail = format!("Purview DLP match target={}", rec.target_hint);
                self.push_signal(SecurityActivitySignal {
                    signal_id: sid,
                    event_time_ms: rec.timestamp_ms,
                    actor_id: actor_key.clone(),
                    target_node_id: rec.target_hint.clone(),
                    kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                    anomaly_score_x100: 840,
                    detail: detail.clone(),
                });
                self.push_forensic(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("m365_audit"),
                    category: String::from("dlp_rule_match"),
                    severity: String::from("high"),
                    score_x100: 840,
                    actor: actor_key.clone(),
                    ip_address: ip_key.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.workload.clone(),
                    target_resource: rec.target_hint.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail,
                });
            }
            if op_low.contains("anonymouslinkcreated")
                || op_low.contains("companylinkcreated")
                || op_low.contains("sharinginvitationcreated")
            {
                self.summary.external_sharing_events =
                    self.summary.external_sharing_events.saturating_add(1);
            }
            if op_low.contains("highestriskvbablocked") {
                suspicious = true;
                self.summary.highest_risk_vba_events =
                    self.summary.highest_risk_vba_events.saturating_add(1);
                self.summary.macro_or_addin_blocked_events =
                    self.summary.macro_or_addin_blocked_events.saturating_add(1);
            } else if op_low.contains("xlmblocked")
                || op_low.contains("hkcuaddinblocked")
                || op_low.contains("fileblocked")
            {
                self.summary.macro_or_addin_blocked_events =
                    self.summary.macro_or_addin_blocked_events.saturating_add(1);
            }
            if op_low == "harddelete" || op_low == "purge" {
                self.summary.hard_delete_events = self.summary.hard_delete_events.saturating_add(1);
            }
            M365ExtendedAuditState::collect_directory_and_sharing_events(
                rec,
                &op_low,
                &mods_low,
                &mut ext_events,
            );
        }
        if !ext_events.is_empty()
            && self.emit_extended_events(ext_events, &actor_key, &ip_key, rec, source_file, source_line)
        {
            suspicious = true;
        }

        let mut emit_mail_harvest = false;
        let mut emit_file_exfil = false;
        let mut emit_mass_delete = false;
        let mut emit_macro = false;
        let mut emit_sensitivity = false;
        let mut emit_cred_fail = false;

        if in_window {
            let st = self.actors.entry(actor_key.clone()).or_default();
            if rec.timestamp_ms > st.last_seen_ms {
                st.last_seen_ms = rec.timestamp_ms;
            }
            if suspicious {
                st.is_anomalous = true;
            }
            if op_low == "mailitemsaccessed" {
                let items = rec.mail_items_count.max(1);
                st.mail_access_events = st.mail_access_events.saturating_add(1);
                st.mail_items_accessed = st.mail_items_accessed.saturating_add(items);
                self.summary.total_mail_items_accessed =
                    self.summary.total_mail_items_accessed.saturating_add(items);
                if !st.emitted_mail_harvest
                    && (st.mail_access_events >= MAIL_ACCESS_EVENT_BURST_THRESHOLD
                        || st.mail_items_accessed >= MAIL_ACCESS_ITEM_BURST_THRESHOLD)
                {
                    st.emitted_mail_harvest = true;
                    st.is_anomalous = true;
                    emit_mail_harvest = true;
                }
            }
            if op_low == "filedownloaded" || op_low == "filesyncdownloadedfull" {
                st.file_downloads = st.file_downloads.saturating_add(1);
                self.summary.total_files_downloaded =
                    self.summary.total_files_downloaded.saturating_add(1);
                if !st.emitted_file_exfil && st.file_downloads >= FILE_DOWNLOAD_BURST_THRESHOLD {
                    st.emitted_file_exfil = true;
                    st.is_anomalous = true;
                    emit_file_exfil = true;
                }
            }
            if op_low == "harddelete"
                || op_low == "purge"
                || op_low == "filedeleted"
                || op_low == "softdelete"
            {
                st.delete_events = st.delete_events.saturating_add(1);
                if !st.emitted_mass_delete && st.delete_events >= MASS_DELETE_BURST_THRESHOLD {
                    st.emitted_mass_delete = true;
                    st.is_anomalous = true;
                    emit_mass_delete = true;
                }
            }
            if op_low.contains("vbablocked")
                || op_low.contains("xlmblocked")
                || op_low.contains("addinblocked")
            {
                st.macro_blocks = st.macro_blocks.saturating_add(1);
                if !st.emitted_macro && st.macro_blocks >= MACRO_BLOCK_BURST_THRESHOLD {
                    st.emitted_macro = true;
                    st.is_anomalous = true;
                    emit_macro = true;
                }
            }
            if op_low.contains("sensitivitylabel") {
                st.sensitivity_opens = st.sensitivity_opens.saturating_add(1);
                self.summary.sensitivity_label_open_events =
                    self.summary.sensitivity_label_open_events.saturating_add(1);
                if !st.emitted_sensitivity
                    && st.sensitivity_opens >= SENSITIVITY_OPEN_BURST_THRESHOLD
                {
                    st.emitted_sensitivity = true;
                    st.is_anomalous = true;
                    emit_sensitivity = true;
                }
            }
            if op_low == "userloginfailed" {
                if is_ual_login_noise(&rec.logon_error) {
                    self.summary.login_failed_noise_suppressed =
                        self.summary.login_failed_noise_suppressed.saturating_add(1);
                } else {
                    self.summary.login_failed_credential_events =
                        self.summary.login_failed_credential_events.saturating_add(1);
                    st.cred_fails = st.cred_fails.saturating_add(1);
                    if !st.emitted_cred_fail && st.cred_fails >= UAL_CRED_FAIL_USER_THRESHOLD {
                        st.emitted_cred_fail = true;
                        st.is_anomalous = true;
                        emit_cred_fail = true;
                    }
                    if !ip_key.is_empty() {
                        let ip_st = self.ips.entry(ip_key.clone()).or_default();
                        if rec.timestamp_ms > ip_st.last_seen_ms {
                            ip_st.last_seen_ms = rec.timestamp_ms;
                        }
                        ip_st.total_fails = ip_st.total_fails.saturating_add(1);
                        if ip_st.failed_users.len() < 1_024 {
                            ip_st.failed_users.insert(actor_key.clone());
                        }
                        if ip_st.sample_file.is_empty() {
                            ip_st.sample_file = source_file.to_string();
                            ip_st.sample_line = source_line;
                        }
                    }
                }
            }
        }

        if emit_mail_harvest {
            suspicious = true;
            self.summary.mass_mail_harvest_users =
                self.summary.mass_mail_harvest_users.saturating_add(1);
            let items = self.actors.get(&actor_key).map_or(0, |s| s.mail_items_accessed);
            let score = if items >= MAIL_ACCESS_ITEM_CRITICAL_THRESHOLD { 940 } else { 860 };
            let sid = self.next_sig_id("ual-mail-harvest");
            let detail = format!("Mass MailItemsAccessed harvest ({items} items accessed)");
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: String::from("exchange:mailbox"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: score,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("m365_audit"),
                category: String::from("exchange_mass_mail_harvest"),
                severity: String::from(if score >= 900 { "critical" } else { "high" }),
                score_x100: score,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: String::new(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.workload.clone(),
                target_resource: String::from("exchange:mailbox"),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if emit_file_exfil {
            suspicious = true;
            self.summary.mass_file_download_users =
                self.summary.mass_file_download_users.saturating_add(1);
            let dl = self.actors.get(&actor_key).map_or(0, |s| s.file_downloads);
            let score = if dl >= FILE_DOWNLOAD_CRITICAL_THRESHOLD { 930 } else { 840 };
            let sid = self.next_sig_id("ual-file-exfil");
            let detail = format!("Bulk SharePoint/OneDrive FileDownloaded ({dl} files)");
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: String::from("sharepoint:files"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: score,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("m365_audit"),
                category: String::from("sharepoint_bulk_file_download"),
                severity: String::from(if score >= 900 { "critical" } else { "high" }),
                score_x100: score,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: String::new(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.workload.clone(),
                target_resource: rec.target_hint.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        if emit_mass_delete {
            suspicious = true;
            self.summary.mass_delete_users = self.summary.mass_delete_users.saturating_add(1);
            let sid = self.next_sig_id("ual-mass-delete");
            let detail = String::from("Bulk deletion / HardDelete burst (>=100 delete events)");
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: rec.timestamp_ms,
                actor_id: actor_key.clone(),
                target_node_id: rec.workload.clone(),
                kind: ActivitySignalKind::BackupOrRecoveryNeutralized,
                anomaly_score_x100: 880,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: rec.timestamp_ms,
                plane: String::from("m365_audit"),
                category: String::from("bulk_or_hard_delete"),
                severity: String::from("high"),
                score_x100: 880,
                actor: actor_key.clone(),
                ip_address: ip_key.clone(),
                country: String::new(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.workload.clone(),
                target_resource: rec.target_hint.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail,
            });
        }
        let mut burst_events: Vec<M365ExtendedEvent> = Vec::new();
        if emit_macro {
            burst_events.push(M365ExtendedEvent {
                category: "office_macro_block_burst",
                sig_prefix: "ual-macro",
                severity: "high",
                score_x100: 790,
                kind: ActivitySignalKind::DeniedProbeAttempt,
                timestamp_ms: rec.timestamp_ms,
                target: rec.workload.clone(),
                detail: String::from("Office macro/add-in block burst (>=10)"),
            });
        }
        if emit_sensitivity {
            burst_events.push(M365ExtendedEvent {
                category: "sensitivity_label_access_burst",
                sig_prefix: "ual-sensitivity",
                severity: "medium",
                score_x100: 780,
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                timestamp_ms: rec.timestamp_ms,
                target: rec.workload.clone(),
                detail: String::from("Sensitivity-labeled file access burst (>=10)"),
            });
        }
        if emit_cred_fail {
            burst_events.push(M365ExtendedEvent {
                category: "m365_sts_credential_fail_burst",
                sig_prefix: "ual-cred-fail",
                severity: "high",
                score_x100: 800,
                kind: ActivitySignalKind::DeniedProbeAttempt,
                timestamp_ms: rec.timestamp_ms,
                target: String::from("m365:sts"),
                detail: String::from("M365 STS credential failure burst (>=10)"),
            });
        }
        if !burst_events.is_empty()
            && self.emit_extended_events(burst_events, &actor_key, &ip_key, rec, source_file, source_line)
        {
            suspicious = true;
        }

        if suspicious {
            if self.suspicious_actors.len() < 4_096 {
                self.suspicious_actors.insert(actor_key.clone());
            }
            if !ip_key.is_empty() && self.suspicious_ips.len() < 4_096 {
                self.suspicious_ips.insert(ip_key.clone());
            }
            if self.retained_suspicious_records.len() < 4_096 {
                self.retained_suspicious_records.push(rec.clone());
            }
        }

        self.access_seq = self.access_seq.saturating_add(1);
        let cur_seq = self.access_seq;
        if let Some(st) = self.actors.get_mut(&actor_key) {
            st.last_access_seq = cur_seq;
        }
        if !ip_key.is_empty() {
            if let Some(ip_st) = self.ips.get_mut(&ip_key) {
                ip_st.last_access_seq = cur_seq;
            }
        }

        if self.total_rows_seen.is_multiple_of(4_096) {
            self.evict_actors_if_needed();
            self.evict_ips_if_needed();
        }
    }

    #[must_use]
    pub fn finish(mut self) -> StreamingM365Report {
        self.summary.distinct_workloads = self.workloads.len();
        let ip_hits: Vec<(String, StreamUalIpState)> = self
            .ips
            .iter()
            .filter(|(_, st)| st.failed_users.len() >= UAL_CRED_FAIL_IP_SPRAY_THRESHOLD)
            .map(|(k, st)| (k.clone(), st.clone()))
            .collect();
        for (ip, st) in ip_hits {
            if self.suspicious_ips.len() < 4_096 {
                self.suspicious_ips.insert(ip.clone());
            }
            let sid = self.next_sig_id("ual-ip-spray");
            let detail = format!(
                "M365 STS IP-fanout spray: {} distinct users ({} fails)",
                st.failed_users.len(),
                st.total_fails
            );
            self.push_signal(SecurityActivitySignal {
                signal_id: sid,
                event_time_ms: st.last_seen_ms,
                actor_id: format!("ip:{ip}"),
                target_node_id: String::from("m365:sts"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 840,
                detail: detail.clone(),
            });
            self.push_forensic(ForensicEvidenceItem {
                timestamp_ms: st.last_seen_ms,
                plane: String::from("m365_audit"),
                category: String::from("sts_credential_attack"),
                severity: String::from("high"),
                score_x100: 840,
                actor: format!("{} distinct users", st.failed_users.len()),
                ip_address: ip,
                country: String::new(),
                user_agent: String::new(),
                app_or_workload: String::from("AzureActiveDirectory"),
                target_resource: String::from("m365:sts"),
                source_file: st.sample_file,
                source_line: st.sample_line,
                detail,
            });
        }

        retain_top_actor_hits(&mut self.actor_hit_totals, 256);

        let sp_secret_audit_entries = self.ext_audit.into_sp_audit_entries();

        StreamingM365Report {
            summary: self.summary,
            ephemeral_secret_windows: self.ephemeral_secret_windows,
            signals: self.signals,
            forensic_items: self.forensic_items,
            category_totals: self.category_totals,
            actor_hit_totals: self.actor_hit_totals,
            total_rows_seen: self.total_rows_seen,
            in_window_rows: self.in_window_rows,
            evicted_actors: self.evicted_actors,
            suspicious_actors: self.suspicious_actors,
            suspicious_ips: self.suspicious_ips,
            dismissed_risk_targets: self.dismissed_risk_targets,
            disabled_accounts: self.disabled_accounts,
            enabled_accounts: self.enabled_accounts,
            remediated_password_or_session: self.remediated_password_or_session,
            retained_suspicious_records: self.retained_suspicious_records,
            sp_secret_audit_entries,
        }
    }
}

/// Parse a single ARM Activity Log JSON object without batch row caps.
#[must_use]
pub fn parse_arm_activity_record_from_value(row: &Value, default_ts_ms: i64) -> ArmActivityRecord {
    let ts = row
        .get("eventTimestampMs")
        .and_then(Value::as_i64)
        .or_else(|| {
            row.get("eventTimestamp")
                .or_else(|| row.get("TimeGenerated"))
                .or_else(|| row.get("time"))
                .and_then(Value::as_str)
                .and_then(parse_iso8601_utc_ms)
        })
        .unwrap_or(default_ts_ms);
    let resource_id = row
        .get("resourceId")
        .or_else(|| row.get("_ResourceId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let sub = row
        .get("subscriptionId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_subscription_from_arm_id(&resource_id));
    let operation = row
        .get("operationName")
        .and_then(|v| v.as_str().or_else(|| v.get("value").and_then(Value::as_str)))
        .or_else(|| row.get("OperationNameValue").and_then(Value::as_str))
        .unwrap_or("")
        .to_ascii_lowercase();
    let caller = row
        .get("caller")
        .or_else(|| row.get("Caller"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let caller_ip = row
        .get("callerIpAddress")
        .or_else(|| row.get("CallerIpAddress"))
        .or_else(|| row.pointer("/httpRequest/clientIpAddress"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let user_agent = row
        .get("userAgent")
        .or_else(|| row.pointer("/httpRequest/userAgent"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let status = row
        .get("status")
        .and_then(|v| v.as_str().or_else(|| v.get("value").and_then(Value::as_str)))
        .or_else(|| row.get("ActivityStatusValue").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();

    ArmActivityRecord {
        timestamp_ms: ts,
        subscription_id: sub,
        caller,
        caller_ip,
        user_agent,
        operation,
        resource_id,
        status,
    }
}

/// Unified streaming cross-plane correlation report (`Entra + M365 + ARM`).
#[derive(Clone, Debug, Default)]
pub struct StreamingCrossPlaneReport {
    pub arm_rows_seen: u64,
    pub distinct_subscriptions: usize,
    pub ai_accounts_created: usize,
    pub ai_deployments_created: usize,
    pub ai_listkeys_calls: usize,
    pub cross_sub_ai_sprawl_actors: usize,
    pub shared_ip_bridges: usize,
    pub shared_actor_bridges: usize,
    pub ap16_killchain_detected: bool,
    pub extended_148_findings_count: usize,
    pub bitemporal_edges_count: usize,
    pub signals: Vec<SecurityActivitySignal>,
    pub forensic_timeline: Vec<ForensicEvidenceItem>,
    pub category_totals: BTreeMap<String, u64>,
    pub actor_hit_totals: BTreeMap<String, (u64, u8)>,
    pub sp_secret_tracking: Vec<SpSecretTrackingEntry>,
    pub remediation_checklist: Vec<String>,
}

/// Cross-plane streaming aggregator correlating Entra Sign-in, M365 UAL, and ARM Activity logs.
pub struct StreamingCrossPlaneAggregator {
    budget: StreamingWindowBudget,
    arm_rows_seen: u64,
    subscriptions: BTreeSet<String>,
    ai_accounts_created: usize,
    ai_deployments_created: usize,
    ai_listkeys_calls: usize,
    caller_ai_subs: BTreeMap<String, BTreeSet<String>>,
    caller_ai_accounts: BTreeMap<String, usize>,
    arm_actors: BTreeSet<String>,
    arm_ips: BTreeSet<String>,
    retained_arm_records: Vec<ArmActivityRecord>,
    retained_aoai_records: Vec<AoaiDiagnosticRecord>,
    retained_mg_rbac_records: Vec<MgRbacAssignmentRecord>,
    containment_watches: Vec<ContainmentWatchEntry>,
    arm_forensic_items: Vec<ForensicEvidenceItem>,
}

impl StreamingCrossPlaneAggregator {
    #[must_use]
    pub fn new(budget: StreamingWindowBudget) -> Self {
        Self {
            budget,
            arm_rows_seen: 0,
            subscriptions: BTreeSet::new(),
            ai_accounts_created: 0,
            ai_deployments_created: 0,
            ai_listkeys_calls: 0,
            caller_ai_subs: BTreeMap::new(),
            caller_ai_accounts: BTreeMap::new(),
            arm_actors: BTreeSet::new(),
            arm_ips: BTreeSet::new(),
            retained_arm_records: Vec::new(),
            retained_aoai_records: Vec::new(),
            retained_mg_rbac_records: Vec::new(),
            containment_watches: Vec::new(),
            arm_forensic_items: Vec::new(),
        }
    }

    pub fn push_aoai_diagnostic_record(&mut self, rec: AoaiDiagnosticRecord) {
        if self.budget.in_report_window(rec.timestamp_ms) && self.retained_aoai_records.len() < 4_096
        {
            self.retained_aoai_records.push(rec);
        }
    }

    pub fn push_mg_rbac_record(&mut self, rec: MgRbacAssignmentRecord) {
        if self.retained_mg_rbac_records.len() < 2_048 {
            self.retained_mg_rbac_records.push(rec);
        }
    }

    pub fn push_containment_watch(&mut self, watch: ContainmentWatchEntry) {
        if self.containment_watches.len() < 512 {
            self.containment_watches.push(watch);
        }
    }

    pub fn push_arm_record(
        &mut self,
        rec: &ArmActivityRecord,
        source_file: &str,
        source_line: u64,
    ) {
        if !self.budget.in_report_window(rec.timestamp_ms) {
            return;
        }
        self.arm_rows_seen = self.arm_rows_seen.saturating_add(1);
        if !rec.subscription_id.is_empty() && self.subscriptions.len() < 4_096 {
            self.subscriptions.insert(rec.subscription_id.clone());
        }
        let op_low = rec.operation.to_ascii_lowercase();
        let is_ai_acct = op_low.contains("cognitiveservices/accounts/write");
        let is_ai_dep = op_low.contains("cognitiveservices/accounts/deployments/write");
        let is_listkeys = op_low.contains("cognitiveservices/accounts/listkeys")
            || op_low.contains("storageaccounts/listkeys");

        if is_ai_acct {
            self.ai_accounts_created = self.ai_accounts_created.saturating_add(1);
            if !rec.caller.is_empty() && self.caller_ai_subs.len() < 4_096 {
                self.caller_ai_subs
                    .entry(rec.caller.clone())
                    .or_default()
                    .insert(rec.subscription_id.clone());
                *self.caller_ai_accounts.entry(rec.caller.clone()).or_insert(0) += 1;
            }
        }
        if is_ai_dep {
            self.ai_deployments_created = self.ai_deployments_created.saturating_add(1);
        }
        if is_listkeys {
            self.ai_listkeys_calls = self.ai_listkeys_calls.saturating_add(1);
        }

        if let Some((cat, sev, score)) = classify_arm_high_risk_operation(&op_low) {
            if !rec.caller.is_empty() && self.arm_actors.len() < 4_096 {
                self.arm_actors.insert(rec.caller.clone());
            }
            if !rec.caller_ip.is_empty() && self.arm_ips.len() < 4_096 {
                self.arm_ips.insert(rec.caller_ip.clone());
            }
            if self.retained_arm_records.len() < 4_096 {
                self.retained_arm_records.push(rec.clone());
            }
            if self.arm_forensic_items.len() < self.budget.max_forensic_items {
                self.arm_forensic_items.push(ForensicEvidenceItem {
                    timestamp_ms: rec.timestamp_ms,
                    plane: String::from("arm_activity"),
                    category: String::from(cat),
                    severity: String::from(sev),
                    score_x100: score,
                    actor: rec.caller.clone(),
                    ip_address: rec.caller_ip.clone(),
                    country: String::new(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: String::from("Azure ARM"),
                    target_resource: rec.resource_id.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!("ARM op={} status={}", rec.operation, rec.status),
                });
            }
        }
    }

    #[must_use]
    pub fn correlate(
        self,
        entra: Option<&StreamingEntraReport>,
        m365: Option<&StreamingM365Report>,
        now_ms: i64,
    ) -> StreamingCrossPlaneReport {
        let entra_recs = entra.map(|e| e.retained_suspicious_records.as_slice()).unwrap_or(&[]);
        let m365_recs = m365.map(|m| m.retained_suspicious_records.as_slice()).unwrap_or(&[]);
        let sec_wins = m365
            .map(|m| m.ephemeral_secret_windows.as_slice())
            .unwrap_or(&[]);

        let corr = evaluate_cross_plane_correlation(
            entra_recs,
            sec_wins,
            &self.retained_arm_records,
            &self.retained_aoai_records,
            &self.retained_mg_rbac_records,
            &self.containment_watches,
            now_ms,
        );
        let ontology = distill_security_events_to_ontology(
            entra_recs,
            sec_wins,
            &self.retained_arm_records,
            &self.retained_mg_rbac_records,
            &corr,
            &SecurityConfounderContext::default(),
            now_ms,
        );
        let runtime_events =
            synthesize_extended_runtime_events(entra_recs, m365_recs, &self.retained_arm_records);
        let ext_bundle = ExtendedTelemetryBundle {
            now_ms,
            entra_signins: entra_recs.to_vec(),
            m365_audits: m365_recs.to_vec(),
            arm_activities: self.retained_arm_records.clone(),
            aoai_diagnostics: self.retained_aoai_records.clone(),
            mg_rbac_assignments: self.retained_mg_rbac_records.clone(),
            containment_watches: self.containment_watches.clone(),
            runtime_events,
            ..Default::default()
        };
        let ext_report = evaluate_extended_148_threats(&ext_bundle);
        let ext_edges = promote_extended_findings_to_bitemporal_edges(&ext_report, now_ms);
        let ext_signals = extended_findings_to_activity_signals(&ext_report);

        let mut ip_planes: BTreeMap<String, u8> = BTreeMap::new();
        let mut actor_planes: BTreeMap<String, u8> = BTreeMap::new();
        if let Some(e) = entra {
            for ip in &e.suspicious_ips {
                *ip_planes.entry(ip.clone()).or_insert(0) |= 0b001;
            }
            for a in &e.suspicious_actors {
                *actor_planes.entry(a.clone()).or_insert(0) |= 0b001;
            }
        }
        if let Some(m) = m365 {
            for ip in &m.suspicious_ips {
                *ip_planes.entry(ip.clone()).or_insert(0) |= 0b010;
            }
            for a in &m.suspicious_actors {
                *actor_planes.entry(a.clone()).or_insert(0) |= 0b010;
            }
        }
        for ip in &self.arm_ips {
            *ip_planes.entry(ip.clone()).or_insert(0) |= 0b100;
        }
        for a in &self.arm_actors {
            *actor_planes.entry(a.clone()).or_insert(0) |= 0b100;
        }

        let shared_ip_bridges = ip_planes
            .values()
            .filter(|&&mask| mask.count_ones() >= 2)
            .count()
            .max(corr.shared_ip_cross_plane_bridges);
        let shared_actor_bridges = actor_planes
            .values()
            .filter(|&&mask| mask.count_ones() >= 2)
            .count();

        let sprawl_actors = self
            .caller_ai_subs
            .iter()
            .filter(|(caller, subs)| {
                subs.len() >= AI_SPRAWL_MIN_SUBSCRIPTIONS
                    || self.caller_ai_accounts.get(*caller).copied().unwrap_or(0)
                        >= AI_SPRAWL_MIN_ACCOUNTS
            })
            .count()
            .max(corr.cross_sub_ai_sprawl_actors);

        let mut category_totals: BTreeMap<String, u64> = BTreeMap::new();
        let mut actor_hit_totals: BTreeMap<String, (u64, u8)> = BTreeMap::new();
        if let Some(e) = entra {
            for (cat, &cnt) in &e.category_totals {
                *category_totals.entry(cat.clone()).or_insert(0) += cnt;
            }
            for (actor, &cnt) in &e.actor_hit_totals {
                let entry = actor_hit_totals.entry(actor.clone()).or_insert((0, 0));
                entry.0 = entry.0.saturating_add(cnt);
                entry.1 |= 0b001;
            }
        }
        if let Some(m) = m365 {
            for (cat, &cnt) in &m.category_totals {
                *category_totals.entry(cat.clone()).or_insert(0) += cnt;
            }
            for (actor, &cnt) in &m.actor_hit_totals {
                let entry = actor_hit_totals.entry(actor.clone()).or_insert((0, 0));
                entry.0 = entry.0.saturating_add(cnt);
                entry.1 |= 0b010;
            }
        }
        for item in &self.arm_forensic_items {
            *category_totals.entry(item.category.clone()).or_insert(0) += 1;
            if !item.actor.trim().is_empty() && item.actor != "unknown-actor" {
                let entry = actor_hit_totals
                    .entry(item.actor.trim().to_ascii_lowercase())
                    .or_insert((0, 0));
                entry.0 = entry.0.saturating_add(1);
                entry.1 |= 0b100;
            }
        }

        // Stratified merge across Entra + M365 + ARM so high-severity & minority-category items
        // are never starved out before chronological sorting.
        let mut timeline: Vec<ForensicEvidenceItem> = Vec::new();
        let cap = self.budget.max_forensic_items;
        if let Some(e) = entra {
            for item in &e.forensic_items {
                push_forensic_stratified(&mut timeline, cap, item.clone());
            }
        }
        if let Some(m) = m365 {
            for item in &m.forensic_items {
                push_forensic_stratified(&mut timeline, cap, item.clone());
            }
        }
        for item in self.arm_forensic_items {
            push_forensic_stratified(&mut timeline, cap, item);
        }
        promote_cross_plane_and_extended_forensics(
            &corr.signals,
            &ext_report,
            cap,
            &mut timeline,
            &mut category_totals,
            &mut actor_hit_totals,
        );
        timeline.sort_by_key(|item| item.timestamp_ms);

        let mut signals = corr.signals;
        for sig in ext_signals {
            push_signal_stratified(&mut signals, self.budget.max_signals, sig);
        }

        // Cross-Plane IR gap & defense evasion correlation (C12 / C13)
        let (ir_gap_unremediated_count, ir_dismissed_compromised_count, ir_sync_reenable_count) =
            correlate_cross_plane_ir_gaps(
                entra,
                m365,
                self.budget.max_signals,
                cap,
                &mut signals,
                &mut timeline,
                &mut category_totals,
            );
        timeline.sort_by_key(|item| item.timestamp_ms);

        let sp_secret_tracking = merge_sp_secret_tracking(
            entra.map(|e| e.sp_secret_tracking.as_slice()).unwrap_or(&[]),
            m365.map(|m| m.sp_secret_audit_entries.as_slice()).unwrap_or(&[]),
        );

        let checklist = build_cross_plane_remediation_checklist(
            entra,
            m365,
            ir_dismissed_compromised_count,
            ir_sync_reenable_count,
            ir_gap_unremediated_count,
            corr.ap16_killchain_detected,
            sprawl_actors,
            self.ai_listkeys_calls,
        );

        StreamingCrossPlaneReport {
            arm_rows_seen: self.arm_rows_seen,
            distinct_subscriptions: self.subscriptions.len(),
            ai_accounts_created: self.ai_accounts_created,
            ai_deployments_created: self.ai_deployments_created,
            ai_listkeys_calls: self.ai_listkeys_calls,
            cross_sub_ai_sprawl_actors: sprawl_actors,
            shared_ip_bridges,
            shared_actor_bridges,
            ap16_killchain_detected: corr.ap16_killchain_detected
                || (shared_actor_bridges > 0 && (self.ai_listkeys_calls > 0 || sprawl_actors > 0)),
            extended_148_findings_count: ext_report.findings.len(),
            bitemporal_edges_count: ontology.bitemporal_edges.len() + ext_edges.len(),
            signals,
            forensic_timeline: timeline,
            category_totals,
            actor_hit_totals,
            sp_secret_tracking,
            remediation_checklist: checklist,
        }
    }
}
