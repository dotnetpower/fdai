// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Bounded-Memory Streaming Advanced Entra ID & Service Principal Secret Detectors (SRP submodule).
//!
//! Covers A1..A9 and E1..E2 in O(1) bounded memory with reverse-chronological order invariance:
//! - A1: Service Principal multi-IP replay (60s window, >=3 distinct IPs per SP/KeyId)
//! - A2: SP revoked/expired/invalid-cert/unregistered-app retries (7000215, 7000222, 700027/7000274/7000218, 700016)
//! - A3: Script/CLI User-Agent forensic emission on human sign-ins
//! - A4: Delayed MFA challenge (50076/50079) -> 24h single-factor bypass chain
//! - A5: Cognitive Services / Azure OpenAI token audience acquisition
//! - A6: Same-IP batch re-login bursts (5m, >=3 distinct users, excluding corporate NAT proxies)
//! - A7: Parallel-client same-second bursts (<=1,000ms, >=2 distinct clients)
//! - A8: Distributed IP-rotated password spray waves (60m, >=4 IPs x >=6 users)
//! - SP KeyId / Thumbprint / Federated / MI lifecycle tracking (`SpSecretTrackingEntry`)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::ActivitySignalKind;
use serde::{Deserialize, Serialize};

use super::super::entra_advanced_detectors::{
    attack_ua_family, is_ca_not_applied, is_cognitive_services_audience, is_cross_tenant_signin,
    is_device_code_protocol, is_ropc_protocol, is_script_tool_user_agent,
    is_sensitive_sp_resource, is_single_factor_auth, BATCH_RELOGIN_MIN_USERS,
    BATCH_RELOGIN_WINDOW_MS, DISTRIBUTED_SPRAY_MIN_IPS, DISTRIBUTED_SPRAY_MIN_USERS,
    DISTRIBUTED_SPRAY_WINDOW_MS, LOCKOUT_DOS_MIN_EVENTS, LOCKOUT_DOS_MIN_USERS,
    MFA_CROSS_COUNTRY_WINDOW_MS, MFA_TO_ROPC_BYPASS_WINDOW_MS, PARALLEL_CLIENT_WINDOW_MS,
    PROXY_POOL_TAKEOVER_MIN_IPS, REVOKED_SECRET_RETRY_WINDOW_MS, SP_BASELINE_MIN_DAYS,
    SP_CROSS_SWEEP_MIN_APPS, SP_CROSS_SWEEP_WINDOW_MS, SP_MULTI_IP_REPLAY_MIN_IPS,
    SP_MULTI_IP_REPLAY_WINDOW_MS,
};
use super::super::entra_signin_detector::{
    EntraSignInDetectionSummary, EntraSignInErrorClass, EntraSignInRecord,
    NAT_PROXY_MIN_SUCCESS_USERS, NAT_PROXY_SUCCESS_TO_FAIL_RATIO,
};

const MAX_TRACKED_SP_ENTRIES: usize = 4_096;
const MAX_SP_DISTINCT_IPS: usize = 32;
const MAX_ONLINE_SPRAY_BUCKETS: usize = 512;
const MAX_PER_BUCKET_CARDINALITY: usize = 4_096;
const MAX_PER_ACTOR_SAMPLES: u16 = 12;

/// Unified Service Principal / Application credential tracking entry across Sign-in and Audit logs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpSecretTrackingEntry {
    pub sp_id: String,
    pub sp_name: String,
    pub key_id: String,
    pub thumbprint: String,
    pub credential_kind: String,
    pub added_by: String,
    pub added_at_ms: Option<i64>,
    pub removed_at_ms: Option<i64>,
    pub secret_display_name: String,
    pub sign_in_success_count: u64,
    pub invalid_secret_7000215_count: u64,
    pub expired_secret_7000222_count: u64,
    pub invalid_cert_count: u64,
    pub distinct_ips: Vec<String>,
    pub distinct_ip_count: usize,
    pub multi_ip_replay_detected: bool,
    #[serde(default)]
    pub key_reuse_detected: bool,
    #[serde(default)]
    pub anomalous_script_hits: u64,
    #[serde(default)]
    pub baseline_ip_count: usize,
    pub ephemeral_detected: bool,
    pub owner_to_cred_detected: bool,
    pub risk_tier: String,
}

impl SpSecretTrackingEntry {
    /// Recomputes deterministic risk tier from observed credential lifecycle & sign-in telemetry.
    pub fn recompute_risk_tier(&mut self) {
        self.distinct_ip_count = self.distinct_ip_count.max(self.distinct_ips.len());
        self.risk_tier = if self.multi_ip_replay_detected
            || self.key_reuse_detected
            || self.ephemeral_detected
            || self.owner_to_cred_detected
            || self.invalid_secret_7000215_count >= 3
        {
            String::from("critical")
        } else if self.invalid_secret_7000215_count > 0
            || self.invalid_cert_count > 0
            || self.anomalous_script_hits > 0
            || self.expired_secret_7000222_count >= 3
            || self.distinct_ip_count >= SP_MULTI_IP_REPLAY_MIN_IPS
        {
            String::from("high")
        } else if self.expired_secret_7000222_count > 0 || self.added_at_ms.is_some() {
            String::from("medium")
        } else {
            String::from("info")
        };
    }
}

/// Structured forensic/signal event returned from advanced streaming state for evaluator emission.
#[derive(Clone, Debug)]
pub(super) struct AdvancedEntraEvent {
    pub category: &'static str,
    pub sig_prefix: &'static str,
    pub severity: &'static str,
    pub score_x100: u32,
    pub kind: ActivitySignalKind,
    pub timestamp_ms: i64,
    pub actor: String,
    pub ip_address: String,
    pub country: String,
    pub user_agent: String,
    pub app_or_workload: String,
    pub target_resource: String,
    pub source_file: String,
    pub source_line: u64,
    pub detail: String,
    pub emit_sample: bool,
}

#[derive(Clone, Debug, Default)]
struct SpRuntimeState {
    entry: SpSecretTrackingEntry,
    success_ips: VecDeque<(i64, String)>,
    ip_days: BTreeMap<String, BTreeSet<i64>>,
    ip_hits: BTreeMap<String, u64>,
    success_ip_set: BTreeSet<String>,
    revoked_ts: VecDeque<i64>,
    sample_emits: u16,
    emitted_multi_ip: bool,
    emitted_key_reuse: bool,
    last_access_seq: u64,
}

#[derive(Clone, Debug, Default)]
struct ActorAdvancedState {
    mfa_challenge_ts: VecDeque<i64>,
    home_block_ts: VecDeque<i64>,
    mfa_geo_challenges: VecDeque<(i64, String, String)>,
    sf_success_ts: VecDeque<i64>,
    client_events: VecDeque<(i64, String)>,
    proxy_pool_ips: BTreeSet<String>,
    proxy_pool_countries: BTreeSet<String>,
    proxy_pool_hits: u64,
    valid_pwd_spray_ips: BTreeSet<String>,
    valid_pwd_spray_hits: u64,
    valid_pwd_spray_last_ts: i64,
    device_code_fails: u32,
    script_ua_samples: u16,
    cog_token_samples: u16,
    emitted_mfa_to_sf: bool,
    emitted_parallel_client: bool,
    emitted_xtenant_ropc: bool,
    emitted_device_code_success: bool,
    emitted_device_code_burst: bool,
    emitted_proxy_pool: bool,
    emitted_mfa_xcountry: bool,
    last_access_seq: u64,
}

#[derive(Clone, Debug, Default)]
struct OnlineSprayBucket {
    ips: BTreeSet<String>,
    users: BTreeSet<String>,
    lockout_users: BTreeSet<String>,
    lockout_ips: BTreeSet<String>,
    total_fails: u64,
    lockout_50053_fails: u64,
    latest_ts: i64,
    sample_ip: String,
}

#[derive(Clone, Debug, Default)]
struct IpBatchState {
    human_successes: VecDeque<(i64, String, bool)>,
    sample_file: String,
    sample_line: u64,
    sample_country: String,
    sample_ua: String,
    last_access_seq: u64,
}

#[derive(Clone, Debug)]
struct StreamingSpScriptCandidate {
    ts: i64,
    sp_id: String,
    sp_name: String,
    ip: String,
    country: String,
    resource: String,
    fam: &'static str,
    succeeded: bool,
    sfile: String,
    sline: u64,
}

/// Bounded-memory state machine for A1..A9 streaming Entra detectors & SP KeyId tracking.
#[derive(Clone, Debug, Default)]
pub(super) struct StreamingAdvancedEntraState {
    sp_states: BTreeMap<String, SpRuntimeState>,
    sp_ip_days_global: BTreeMap<(String, String), BTreeSet<i64>>,
    sp_sweep_windows: BTreeMap<&'static str, VecDeque<(i64, String, String)>>,
    sp_sweep_emitted: BTreeSet<&'static str>,
    sp_script_ip_apps: BTreeMap<String, (BTreeSet<String>, i64)>,
    sp_script_candidates: Vec<StreamingSpScriptCandidate>,
    actor_states: BTreeMap<String, ActorAdvancedState>,
    ip_batches: BTreeMap<String, IpBatchState>,
    spray_buckets: BTreeMap<i64, OnlineSprayBucket>,
}

fn infer_credential_kind(rec: &EntraSignInRecord, err_class: EntraSignInErrorClass) -> &'static str {
    if !rec.managed_identity_type.trim().is_empty() {
        "managed_identity"
    } else if !rec.federated_credential_id.trim().is_empty() {
        "federated"
    } else if !rec.sp_credential_thumbprint.trim().is_empty()
        || err_class == EntraSignInErrorClass::InvalidClientCertificate
    {
        "certificate"
    } else if !rec.sp_credential_key_id.trim().is_empty()
        || matches!(
            err_class,
            EntraSignInErrorClass::InvalidClientSecret | EntraSignInErrorClass::ExpiredClientSecret
        )
    {
        "secret"
    } else {
        "unknown"
    }
}

fn is_service_principal_context(
    rec: &EntraSignInRecord,
    actor_key: &str,
    err_class: EntraSignInErrorClass,
) -> bool {
    let is_human_upn = actor_key.contains('@');
    !is_human_upn
        || !rec.service_principal_id.trim().is_empty()
        || !rec.service_principal_name.trim().is_empty()
        || !rec.sp_credential_key_id.trim().is_empty()
        || !rec.sp_credential_thumbprint.trim().is_empty()
        || !rec.federated_credential_id.trim().is_empty()
        || !rec.managed_identity_type.trim().is_empty()
        || matches!(
            err_class,
            EntraSignInErrorClass::InvalidClientSecret
                | EntraSignInErrorClass::ExpiredClientSecret
                | EntraSignInErrorClass::InvalidClientCertificate
                | EntraSignInErrorClass::UnregisteredAppOrSp
        )
}

impl StreamingAdvancedEntraState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe(
        &mut self,
        rec: &EntraSignInRecord,
        err_class: EntraSignInErrorClass,
        actor_key: &str,
        ip_key: &str,
        country: &str,
        source_file: &str,
        source_line: u64,
        in_window: bool,
        cur_access_seq: u64,
        max_actors: usize,
        max_ips: usize,
        summary: &mut EntraSignInDetectionSummary,
        events: &mut Vec<AdvancedEntraEvent>,
    ) {
        let is_human_upn = actor_key.contains('@');
        let is_success = err_class == EntraSignInErrorClass::Success;

        // 1. Service Principal Secret / Certificate / OIDC FIC / MI tracking & A1/A2
        if is_service_principal_context(rec, actor_key, err_class) {
            self.observe_service_principal(
                rec,
                err_class,
                actor_key,
                ip_key,
                country,
                source_file,
                source_line,
                in_window,
                cur_access_seq,
                summary,
                events,
            );
        }

        // 2b. Cross-Tenant ROPC / Single-Factor CA `notApplied` bypass
        let ua_family = attack_ua_family(rec);
        if in_window
            && is_human_upn
            && is_success
            && is_cross_tenant_signin(rec)
            && is_ca_not_applied(rec)
            && (is_ropc_protocol(rec) || is_single_factor_auth(rec))
        {
            let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
            let prior_home_block = ast
                .home_block_ts
                .iter()
                .any(|&b| (rec.timestamp_ms - b).abs() <= MFA_TO_ROPC_BYPASS_WINDOW_MS);
            if !ast.emitted_xtenant_ropc {
                ast.emitted_xtenant_ropc = true;
                summary.cross_tenant_ropc_bypasses =
                    summary.cross_tenant_ropc_bypasses.saturating_add(1);
                let score = if prior_home_block || ua_family.is_some() { 975 } else { 945 };
                events.push(AdvancedEntraEvent {
                    category: "cross_tenant_ropc_ca_bypass",
                    sig_prefix: "entra-xtenant-ropc-bypass",
                    severity: "critical",
                    score_x100: score,
                    kind: ActivitySignalKind::RbacEscalation,
                    timestamp_ms: rec.timestamp_ms,
                    actor: actor_key.to_string(),
                    ip_address: ip_key.to_string(),
                    country: country.to_string(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.app_display_name.clone(),
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!(
                        "Cross-Tenant ROPC/CA notApplied bypass into resource_tenant=`{}` (ca=`{}`, ua_family={ua_family:?}, prior_home_block={prior_home_block})",
                        rec.resource_tenant_id, rec.conditional_access_status
                    ),
                    emit_sample: true,
                });
            }
        }

        // 2c. Device Code Flow authentication (`deviceCode` / `deviceCodeFlow`)
        if in_window && is_device_code_protocol(rec) {
            let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
            if is_success && !ast.emitted_device_code_success {
                ast.emitted_device_code_success = true;
                summary.device_code_flow_events = summary.device_code_flow_events.saturating_add(1);
                events.push(AdvancedEntraEvent {
                    category: "device_code_flow_auth",
                    sig_prefix: "entra-device-code",
                    severity: "high",
                    score_x100: 890,
                    kind: ActivitySignalKind::RbacEscalation,
                    timestamp_ms: rec.timestamp_ms,
                    actor: actor_key.to_string(),
                    ip_address: ip_key.to_string(),
                    country: country.to_string(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: rec.app_display_name.clone(),
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!(
                        "Device Code Flow sign-in SUCCEEDED (proto=`{}`, app=`{}`)",
                        rec.authentication_protocol, rec.app_display_name
                    ),
                    emit_sample: true,
                });
            } else if !is_success {
                ast.device_code_fails = ast.device_code_fails.saturating_add(1);
                if ast.device_code_fails >= 3 && !ast.emitted_device_code_burst {
                    ast.emitted_device_code_burst = true;
                    summary.device_code_flow_events =
                        summary.device_code_flow_events.saturating_add(1);
                    events.push(AdvancedEntraEvent {
                        category: "device_code_flow_auth",
                        sig_prefix: "entra-device-code-burst",
                        severity: "medium",
                        score_x100: 760,
                        kind: ActivitySignalKind::DeniedProbeAttempt,
                        timestamp_ms: rec.timestamp_ms,
                        actor: actor_key.to_string(),
                        ip_address: ip_key.to_string(),
                        country: country.to_string(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.app_display_name.clone(),
                        target_resource: rec.resource_display_name.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail: format!(
                            "Repeated Device Code Flow attempts ({} blocked/failed)",
                            ast.device_code_fails
                        ),
                        emit_sample: true,
                    });
                }
            }
        }

        // 2. A3: Script/CLI User-Agent forensic emission on human sign-in
        if in_window
            && is_human_upn
            && (is_success || err_class == EntraSignInErrorClass::MfaChallengeRequired)
            && is_script_tool_user_agent(&rec.user_agent)
        {
            summary.script_ua_anomalies = summary.script_ua_anomalies.saturating_add(1);
            let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
            let emit_sample = ast.script_ua_samples < MAX_PER_ACTOR_SAMPLES;
            if emit_sample {
                ast.script_ua_samples = ast.script_ua_samples.saturating_add(1);
            }
            let (sev, score, kind) = if is_success {
                ("medium", 740, ActivitySignalKind::StealthPersistenceMutated)
            } else {
                ("low", 620, ActivitySignalKind::DeniedProbeAttempt)
            };
            events.push(AdvancedEntraEvent {
                category: "script_ua_anomaly",
                sig_prefix: "entra-script-ua",
                severity: sev,
                score_x100: score,
                kind,
                timestamp_ms: rec.timestamp_ms,
                actor: actor_key.to_string(),
                ip_address: ip_key.to_string(),
                country: country.to_string(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail: format!(
                    "Script/CLI User-Agent `{}` on human sign-in (err_class={err_class:?})",
                    rec.user_agent
                ),
                emit_sample,
            });
        }

        // 3. A5: Cognitive Services / Azure OpenAI token audience acquisition
        if in_window
            && is_success
            && is_cognitive_services_audience(rec)
            && (is_script_tool_user_agent(&rec.user_agent)
                || is_ropc_protocol(rec)
                || !is_human_upn)
        {
            summary.cognitive_token_events = summary.cognitive_token_events.saturating_add(1);
            let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
            let emit_sample = ast.cog_token_samples < MAX_PER_ACTOR_SAMPLES;
            if emit_sample {
                ast.cog_token_samples = ast.cog_token_samples.saturating_add(1);
            }
            events.push(AdvancedEntraEvent {
                category: "cognitive_services_token",
                sig_prefix: "entra-cog-token",
                severity: "high",
                score_x100: 830,
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                timestamp_ms: rec.timestamp_ms,
                actor: actor_key.to_string(),
                ip_address: ip_key.to_string(),
                country: country.to_string(),
                user_agent: rec.user_agent.clone(),
                app_or_workload: rec.app_display_name.clone(),
                target_resource: rec.resource_display_name.clone(),
                source_file: source_file.to_string(),
                source_line,
                detail: format!(
                    "Cognitive Services / AI audience token issued (resource=`{}`, proto=`{}`)",
                    rec.resource_display_name, rec.authentication_protocol
                ),
                emit_sample,
            });
        }

        // 4. A4 (MFA challenge -> 24h single-factor bypass) & A7 (parallel client <=1s burst)
        if is_human_upn {
            if matches!(
                err_class,
                EntraSignInErrorClass::MfaChallengeRequired
                    | EntraSignInErrorClass::ConditionalAccessBlocked
                    | EntraSignInErrorClass::MfaDenied
            ) && ua_family.is_some()
                && in_window
            {
                let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                if !ip_key.is_empty() && ast.valid_pwd_spray_ips.len() < 64 {
                    ast.valid_pwd_spray_ips.insert(ip_key.to_string());
                }
                ast.valid_pwd_spray_hits = ast.valid_pwd_spray_hits.saturating_add(1);
                ast.valid_pwd_spray_last_ts = ast.valid_pwd_spray_last_ts.max(rec.timestamp_ms);
            }
            if matches!(
                err_class,
                EntraSignInErrorClass::MfaChallengeRequired
                    | EntraSignInErrorClass::ConditionalAccessBlocked
            ) && !is_cross_tenant_signin(rec)
            {
                let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                ast.home_block_ts.push_back(rec.timestamp_ms);
                while ast.home_block_ts.len() > 16 {
                    let _ = ast.home_block_ts.pop_front();
                }
            }
            if err_class == EntraSignInErrorClass::MfaChallengeRequired {
                let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                ast.mfa_challenge_ts.push_back(rec.timestamp_ms);
                while ast.mfa_challenge_ts.len() > 16 {
                    let _ = ast.mfa_challenge_ts.pop_front();
                }
                if !country.trim().is_empty() {
                    ast.mfa_geo_challenges.push_back((
                        rec.timestamp_ms,
                        country.trim().to_ascii_uppercase(),
                        rec.device_id.trim().to_ascii_lowercase(),
                    ));
                    while ast.mfa_geo_challenges.len() > 16 {
                        let _ = ast.mfa_geo_challenges.pop_front();
                    }
                }
                if !ast.emitted_mfa_to_sf
                    && ast.sf_success_ts.iter().any(|&sf_ts| {
                        sf_ts >= rec.timestamp_ms
                            && (sf_ts - rec.timestamp_ms) <= MFA_TO_ROPC_BYPASS_WINDOW_MS
                    })
                {
                    ast.emitted_mfa_to_sf = true;
                    summary.mfa_block_to_sf_bypass_events =
                        summary.mfa_block_to_sf_bypass_events.saturating_add(1);
                    events.push(AdvancedEntraEvent {
                        category: "mfa_block_to_sf_bypass",
                        sig_prefix: "entra-mfa-block-sf",
                        severity: "critical",
                        score_x100: 940,
                        kind: ActivitySignalKind::RbacEscalation,
                        timestamp_ms: rec.timestamp_ms,
                        actor: actor_key.to_string(),
                        ip_address: ip_key.to_string(),
                        country: country.to_string(),
                        user_agent: rec.user_agent.clone(),
                        app_or_workload: rec.app_display_name.clone(),
                        target_resource: rec.resource_display_name.clone(),
                        source_file: source_file.to_string(),
                        source_line,
                        detail: String::from(
                            "MFA challenge (50076/50079) followed by single-factor sign-in bypass within 24h",
                        ),
                        emit_sample: true,
                    });
                }
            } else if is_success {
                if is_single_factor_auth(rec) {
                    let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                    ast.sf_success_ts.push_back(rec.timestamp_ms);
                    while ast.sf_success_ts.len() > 16 {
                        let _ = ast.sf_success_ts.pop_front();
                    }
                    if in_window
                        && !ast.emitted_mfa_to_sf
                        && ast.mfa_challenge_ts.iter().any(|&b_ts| {
                            rec.timestamp_ms >= b_ts
                                && (rec.timestamp_ms - b_ts) <= MFA_TO_ROPC_BYPASS_WINDOW_MS
                        })
                    {
                        ast.emitted_mfa_to_sf = true;
                        summary.mfa_block_to_sf_bypass_events =
                            summary.mfa_block_to_sf_bypass_events.saturating_add(1);
                        events.push(AdvancedEntraEvent {
                            category: "mfa_block_to_sf_bypass",
                            sig_prefix: "entra-mfa-block-sf",
                            severity: "critical",
                            score_x100: 940,
                            kind: ActivitySignalKind::RbacEscalation,
                            timestamp_ms: rec.timestamp_ms,
                            actor: actor_key.to_string(),
                            ip_address: ip_key.to_string(),
                            country: country.to_string(),
                            user_agent: rec.user_agent.clone(),
                            app_or_workload: rec.app_display_name.clone(),
                            target_resource: rec.resource_display_name.clone(),
                            source_file: source_file.to_string(),
                            source_line,
                            detail: format!(
                                "MFA challenge (50076/50079) followed by single-factor sign-in bypass within 24h (app=`{}`)",
                                rec.app_display_name
                            ),
                            emit_sample: true,
                        });
                    }
                }

                // A7: Parallel client same-second burst (order-invariant <= 1,000ms)
                let client_tag = if !rec.app_display_name.trim().is_empty() {
                    rec.app_display_name.trim().to_ascii_lowercase()
                } else {
                    rec.client_app_used.trim().to_ascii_lowercase()
                };
                if !client_tag.is_empty() {
                    let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                    let peer = ast.client_events.iter().find(|(ts, c)| {
                        c != &client_tag
                            && (rec.timestamp_ms - *ts).abs() <= PARALLEL_CLIENT_WINDOW_MS
                    });
                    if in_window && !ast.emitted_parallel_client {
                        if let Some((_, other_client)) = peer {
                            let other = other_client.clone();
                            ast.emitted_parallel_client = true;
                            summary.parallel_client_bursts =
                                summary.parallel_client_bursts.saturating_add(1);
                            events.push(AdvancedEntraEvent {
                                category: "parallel_client_burst",
                                sig_prefix: "entra-parallel-client",
                                severity: "high",
                                score_x100: 840,
                                kind: ActivitySignalKind::StealthPersistenceMutated,
                                timestamp_ms: rec.timestamp_ms,
                                actor: actor_key.to_string(),
                                ip_address: ip_key.to_string(),
                                country: country.to_string(),
                                user_agent: rec.user_agent.clone(),
                                app_or_workload: rec.app_display_name.clone(),
                                target_resource: rec.resource_display_name.clone(),
                                source_file: source_file.to_string(),
                                source_line,
                                detail: format!(
                                    "Parallel-client same-second sign-in burst (<=1s): `{client_tag}` + `{other}`"
                                ),
                                emit_sample: true,
                            });
                        }
                    }
                    ast.client_events.push_back((rec.timestamp_ms, client_tag));
                    while ast.client_events.len() > 16 {
                        let _ = ast.client_events.pop_front();
                    }
                }

                // A6 staging: same-IP human successes for batch re-login check in finish()
                if in_window && !ip_key.is_empty() {
                    let managed = rec.is_managed == Some(true) || rec.is_compliant == Some(true);
                    let ipb = self.ip_batch_entry(ip_key, cur_access_seq, max_ips);
                    if ipb.sample_file.is_empty() {
                        ipb.sample_file = source_file.to_string();
                        ipb.sample_line = source_line;
                        ipb.sample_country = country.to_string();
                        ipb.sample_ua = rec.user_agent.clone();
                    }
                    ipb.human_successes
                        .push_back((rec.timestamp_ms, actor_key.to_string(), managed));
                    while ipb.human_successes.len() > 48 {
                        let _ = ipb.human_successes.pop_front();
                    }
                    // MFA challenge -> 3h cross-country & cross-device success check
                    if !managed && !country.trim().is_empty() {
                        let c_now = country.trim().to_ascii_uppercase();
                        let d_now = rec.device_id.trim().to_ascii_lowercase();
                        let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                        if !ast.emitted_mfa_xcountry {
                            if let Some((c_ts, c_prev, _)) = ast.mfa_geo_challenges.iter().find(
                                |(c_ts, c_prev, d_prev)| {
                                    let dt = rec.timestamp_ms - *c_ts;
                                    (0..=MFA_CROSS_COUNTRY_WINDOW_MS).contains(&dt)
                                        && *c_prev != c_now
                                        && (d_prev.is_empty() || d_now.is_empty() || *d_prev != d_now)
                                },
                            ) {
                                let prev_country = c_prev.clone();
                                let dt_min = (rec.timestamp_ms - *c_ts) / 60_000;
                                ast.emitted_mfa_xcountry = true;
                                summary.mfa_cross_country_jumps =
                                    summary.mfa_cross_country_jumps.saturating_add(1);
                                events.push(AdvancedEntraEvent {
                                    category: "mfa_cross_country_device_jump",
                                    sig_prefix: "entra-mfa-xcountry-jump",
                                    severity: "high",
                                    score_x100: 880,
                                    kind: ActivitySignalKind::RbacEscalation,
                                    timestamp_ms: rec.timestamp_ms,
                                    actor: actor_key.to_string(),
                                    ip_address: ip_key.to_string(),
                                    country: c_now.clone(),
                                    user_agent: rec.user_agent.clone(),
                                    app_or_workload: rec.app_display_name.clone(),
                                    target_resource: rec.resource_display_name.clone(),
                                    source_file: source_file.to_string(),
                                    source_line,
                                    detail: format!(
                                        "MFA bypass suspect: MFA challenge in `{prev_country}` followed {dt_min}m later by unmanaged sign-in from `{c_now}`"
                                    ),
                                    emit_sample: true,
                                });
                            }
                        }
                    }
                    // Proxy-pool staging (evaluated in finalize() after NAT filtering)
                    if ua_family.is_some() || is_ropc_protocol(rec) {
                        let ast = self.actor_entry(actor_key, cur_access_seq, max_actors);
                        if ast.proxy_pool_ips.len() < 128 {
                            ast.proxy_pool_ips.insert(ip_key.to_string());
                        }
                        if !country.trim().is_empty() && ast.proxy_pool_countries.len() < 32 {
                            ast.proxy_pool_countries.insert(country.trim().to_ascii_uppercase());
                        }
                        ast.proxy_pool_hits = ast.proxy_pool_hits.saturating_add(1);
                    }
                }
            } else if err_class == EntraSignInErrorClass::CredentialOrLockout
                && in_window
                && !ip_key.is_empty()
            {
                // A8 online 60m bucket aggregation (O(hours) memory, never evicts older spray waves)
                let bucket_id = rec.timestamp_ms.div_euclid(DISTRIBUTED_SPRAY_WINDOW_MS);
                if self.spray_buckets.len() >= MAX_ONLINE_SPRAY_BUCKETS
                    && !self.spray_buckets.contains_key(&bucket_id)
                {
                    if let Some(&oldest) = self.spray_buckets.keys().next() {
                        let _ = self.spray_buckets.remove(&oldest);
                    }
                }
                let b = self.spray_buckets.entry(bucket_id).or_default();
                if b.ips.len() < MAX_PER_BUCKET_CARDINALITY {
                    b.ips.insert(ip_key.to_string());
                }
                if b.users.len() < MAX_PER_BUCKET_CARDINALITY {
                    b.users.insert(actor_key.to_string());
                }
                b.total_fails = b.total_fails.saturating_add(1);
                if rec.error_code == Some(50053) {
                    b.lockout_50053_fails = b.lockout_50053_fails.saturating_add(1);
                    if b.lockout_users.len() < MAX_PER_BUCKET_CARDINALITY {
                        b.lockout_users.insert(actor_key.to_string());
                    }
                    if b.lockout_ips.len() < MAX_PER_BUCKET_CARDINALITY {
                        b.lockout_ips.insert(ip_key.to_string());
                    }
                }
                if rec.timestamp_ms > b.latest_ts {
                    b.latest_ts = rec.timestamp_ms;
                }
                if b.sample_ip.is_empty() {
                    b.sample_ip = ip_key.to_string();
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn observe_service_principal(
        &mut self,
        rec: &EntraSignInRecord,
        err_class: EntraSignInErrorClass,
        actor_key: &str,
        ip_key: &str,
        country: &str,
        source_file: &str,
        source_line: u64,
        in_window: bool,
        cur_access_seq: u64,
        summary: &mut EntraSignInDetectionSummary,
        events: &mut Vec<AdvancedEntraEvent>,
    ) {
        let sp_id = if !rec.service_principal_id.trim().is_empty() {
            rec.service_principal_id.trim().to_ascii_lowercase()
        } else if !rec.app_id.trim().is_empty() {
            rec.app_id.trim().to_ascii_lowercase()
        } else {
            actor_key.to_string()
        };
        let sp_name = if !rec.service_principal_name.trim().is_empty() {
            rec.service_principal_name.trim().to_string()
        } else if !rec.app_display_name.trim().is_empty() {
            rec.app_display_name.trim().to_string()
        } else {
            sp_id.clone()
        };
        let key_id = if !rec.sp_credential_key_id.trim().is_empty() {
            rec.sp_credential_key_id.trim().to_ascii_lowercase()
        } else if !rec.federated_credential_id.trim().is_empty() {
            rec.federated_credential_id.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
        let thumbprint = rec.sp_credential_thumbprint.trim().to_ascii_lowercase();
        let cred_kind = infer_credential_kind(rec, err_class);
        let state_key = format!(
            "{sp_id}|{}",
            if !key_id.is_empty() {
                key_id.as_str()
            } else if !thumbprint.is_empty() {
                thumbprint.as_str()
            } else {
                cred_kind
            }
        );

        let day_bucket = rec.timestamp_ms.div_euclid(86_400_000);
        if !ip_key.is_empty() {
            if self.sp_ip_days_global.len() < 16_384
                || self.sp_ip_days_global.contains_key(&(sp_id.clone(), ip_key.to_string()))
            {
                let dset = self
                    .sp_ip_days_global
                    .entry((sp_id.clone(), ip_key.to_string()))
                    .or_default();
                if dset.len() < 32 {
                    dset.insert(day_bucket);
                }
            }
            if let Some(fam) = attack_ua_family(rec) {
                if in_window {
                    let win = self.sp_sweep_windows.entry(fam).or_default();
                    win.push_back((rec.timestamp_ms, sp_id.clone(), ip_key.to_string()));
                    while win.len() > 256 {
                        let _ = win.pop_front();
                    }
                    if !self.sp_sweep_emitted.contains(fam) {
                        let mut distinct_sps: BTreeSet<&str> = BTreeSet::new();
                        for (t, sp, _) in win.iter() {
                            if (rec.timestamp_ms - *t).abs() <= SP_CROSS_SWEEP_WINDOW_MS {
                                distinct_sps.insert(sp.as_str());
                            }
                        }
                        if distinct_sps.len() >= SP_CROSS_SWEEP_MIN_APPS {
                            self.sp_sweep_emitted.insert(fam);
                            summary.sp_cross_sweep_events =
                                summary.sp_cross_sweep_events.saturating_add(1);
                            summary.sp_secret_replay_events =
                                summary.sp_secret_replay_events.saturating_add(1);
                            events.push(AdvancedEntraEvent {
                                category: "sp_cross_sweep",
                                sig_prefix: "entra-sp-cross-sweep",
                                severity: "critical",
                                score_x100: 950,
                                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                                timestamp_ms: rec.timestamp_ms,
                                actor: format!("sp-sweep:{fam}"),
                                ip_address: ip_key.to_string(),
                                country: country.to_string(),
                                user_agent: rec.user_agent.clone(),
                                app_or_workload: sp_name.clone(),
                                target_resource: rec.resource_display_name.clone(),
                                source_file: source_file.to_string(),
                                source_line,
                                detail: format!(
                                    "Cross-SP secret replay sweep (R3): UA `{fam}` targeted {} distinct SPs within 60s",
                                    distinct_sps.len()
                                ),
                                emit_sample: true,
                            });
                        }
                    }
                    if self.sp_script_ip_apps.len() < 8_192
                        || self.sp_script_ip_apps.contains_key(ip_key)
                    {
                        let e = self
                            .sp_script_ip_apps
                            .entry(ip_key.to_string())
                            .or_insert_with(|| (BTreeSet::new(), rec.timestamp_ms));
                        if e.0.len() < 32 {
                            e.0.insert(sp_id.clone());
                        }
                        e.1 = e.1.max(rec.timestamp_ms);
                    }
                    let secret_err = matches!(
                        err_class,
                        EntraSignInErrorClass::InvalidClientSecret
                            | EntraSignInErrorClass::ExpiredClientSecret
                    );
                    if (secret_err
                        || (err_class == EntraSignInErrorClass::Success
                            && is_sensitive_sp_resource(rec))
                        || fam == "CURL")
                        && self.sp_script_candidates.len() < 2_048
                    {
                        self.sp_script_candidates.push(StreamingSpScriptCandidate {
                            ts: rec.timestamp_ms,
                            sp_id: sp_id.clone(),
                            sp_name: sp_name.clone(),
                            ip: ip_key.to_string(),
                            country: country.to_string(),
                            resource: rec.resource_display_name.clone(),
                            fam,
                            succeeded: err_class == EntraSignInErrorClass::Success,
                            sfile: source_file.to_string(),
                            sline: source_line,
                        });
                    }
                }
            }
        }

        let st = self.sp_entry(&state_key, cur_access_seq);
        if !ip_key.is_empty() {
            if st.ip_days.len() < 256 || st.ip_days.contains_key(ip_key) {
                let dset = st.ip_days.entry(ip_key.to_string()).or_default();
                if dset.len() < 32 {
                    dset.insert(day_bucket);
                }
            }
            if st.ip_hits.len() < 256 || st.ip_hits.contains_key(ip_key) {
                *st.ip_hits.entry(ip_key.to_string()).or_insert(0) += 1;
            }
            if err_class == EntraSignInErrorClass::Success && st.success_ip_set.len() < 256 {
                st.success_ip_set.insert(ip_key.to_string());
            }
        }
        if st.entry.sp_id.is_empty() {
            st.entry.sp_id = sp_id.clone();
        }
        if st.entry.sp_name.is_empty() || st.entry.sp_name == st.entry.sp_id {
            st.entry.sp_name = sp_name.clone();
        }
        if st.entry.key_id.is_empty() && !key_id.is_empty() {
            st.entry.key_id = key_id.clone();
        }
        if st.entry.thumbprint.is_empty() && !thumbprint.is_empty() {
            st.entry.thumbprint = thumbprint.clone();
        }
        if st.entry.credential_kind.is_empty() || st.entry.credential_kind == "unknown" {
            st.entry.credential_kind = cred_kind.to_string();
        }
        if !ip_key.is_empty() && !st.entry.distinct_ips.iter().any(|x| x == ip_key) {
            if st.entry.distinct_ips.len() < MAX_SP_DISTINCT_IPS {
                st.entry.distinct_ips.push(ip_key.to_string());
            }
            st.entry.distinct_ip_count = st.entry.distinct_ip_count.saturating_add(1);
        }

        match err_class {
            EntraSignInErrorClass::Success => {
                if in_window {
                    st.entry.sign_in_success_count =
                        st.entry.sign_in_success_count.saturating_add(1);
                }
                if !ip_key.is_empty() {
                    st.success_ips
                        .push_back((rec.timestamp_ms, ip_key.to_string()));
                    while st.success_ips.len() > 64 {
                        let _ = st.success_ips.pop_front();
                    }
                    // A1: order-invariant 60s window >= 3 distinct IPs
                    let mut win_ips: BTreeSet<&str> = BTreeSet::new();
                    for (ts, ip) in &st.success_ips {
                        if (rec.timestamp_ms - *ts).abs() <= SP_MULTI_IP_REPLAY_WINDOW_MS {
                            win_ips.insert(ip.as_str());
                        }
                    }
                    if in_window
                        && !st.emitted_multi_ip
                        && win_ips.len() >= SP_MULTI_IP_REPLAY_MIN_IPS
                    {
                        st.emitted_multi_ip = true;
                        st.entry.multi_ip_replay_detected = true;
                        summary.sp_secret_replay_events =
                            summary.sp_secret_replay_events.saturating_add(1);
                        let distinct_cnt = win_ips.len();
                        let kid_tag = if key_id.is_empty() { "none" } else { key_id.as_str() };
                        events.push(AdvancedEntraEvent {
                            category: "sp_multi_ip_replay",
                            sig_prefix: "entra-sp-multi-ip-replay",
                            severity: "critical",
                            score_x100: 960,
                            kind: ActivitySignalKind::StealthPersistenceMutated,
                            timestamp_ms: rec.timestamp_ms,
                            actor: sp_id.clone(),
                            ip_address: ip_key.to_string(),
                            country: country.to_string(),
                            user_agent: rec.user_agent.clone(),
                            app_or_workload: sp_name,
                            target_resource: rec.resource_display_name.clone(),
                            source_file: source_file.to_string(),
                            source_line,
                            detail: format!(
                                "Service Principal multi-IP credential replay: {distinct_cnt} distinct IPs within 60s (sp={sp_id}, key_id={kid_tag}, kind={cred_kind})"
                            ),
                            emit_sample: true,
                        });
                    }
                }
            }
            EntraSignInErrorClass::InvalidClientSecret if in_window => {
                st.entry.invalid_secret_7000215_count =
                    st.entry.invalid_secret_7000215_count.saturating_add(1);
                st.revoked_ts.push_back(rec.timestamp_ms);
                while st.revoked_ts.len() > 32 {
                    let _ = st.revoked_ts.pop_front();
                }
                let recent_retries = st
                    .revoked_ts
                    .iter()
                    .filter(|&&t| (rec.timestamp_ms - t).abs() <= REVOKED_SECRET_RETRY_WINDOW_MS)
                    .count();
                let emit_sample = st.sample_emits < MAX_PER_ACTOR_SAMPLES || recent_retries == 3;
                if emit_sample {
                    st.sample_emits = st.sample_emits.saturating_add(1);
                }
                let (sev, score) = if recent_retries >= 3 {
                    ("critical", 940)
                } else {
                    ("high", 890)
                };
                let kid_tag = if key_id.is_empty() { "none" } else { key_id.as_str() };
                events.push(AdvancedEntraEvent {
                    category: "sp_revoked_secret_retry",
                    sig_prefix: "entra-sp-revoked-secret",
                    severity: sev,
                    score_x100: score,
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    timestamp_ms: rec.timestamp_ms,
                    actor: sp_id.clone(),
                    ip_address: ip_key.to_string(),
                    country: country.to_string(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: sp_name,
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!(
                        "Invalid/revoked SP client secret (AADSTS7000215): retries_10m={recent_retries}, sp={sp_id}, key_id={kid_tag}"
                    ),
                    emit_sample,
                });
            }
            EntraSignInErrorClass::ExpiredClientSecret if in_window => {
                st.entry.expired_secret_7000222_count =
                    st.entry.expired_secret_7000222_count.saturating_add(1);
                let emit_sample = st.sample_emits < MAX_PER_ACTOR_SAMPLES;
                if emit_sample {
                    st.sample_emits = st.sample_emits.saturating_add(1);
                }
                let (sev, score) = if st.entry.expired_secret_7000222_count >= 5 {
                    ("high", 840)
                } else {
                    ("medium", 720)
                };
                let kid_tag = if key_id.is_empty() { "none" } else { key_id.as_str() };
                events.push(AdvancedEntraEvent {
                    category: "sp_expired_secret_retry",
                    sig_prefix: "entra-sp-expired-secret",
                    severity: sev,
                    score_x100: score,
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    timestamp_ms: rec.timestamp_ms,
                    actor: sp_id.clone(),
                    ip_address: ip_key.to_string(),
                    country: country.to_string(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: sp_name,
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!(
                        "Expired SP client secret retry (AADSTS7000222): sp={sp_id}, key_id={kid_tag}, count={}",
                        st.entry.expired_secret_7000222_count
                    ),
                    emit_sample,
                });
            }
            EntraSignInErrorClass::InvalidClientCertificate if in_window => {
                st.entry.invalid_cert_count = st.entry.invalid_cert_count.saturating_add(1);
                let emit_sample = st.sample_emits < MAX_PER_ACTOR_SAMPLES;
                if emit_sample {
                    st.sample_emits = st.sample_emits.saturating_add(1);
                }
                let code = rec.error_code.unwrap_or(700027);
                let tp_tag = if thumbprint.is_empty() {
                    "none"
                } else {
                    thumbprint.as_str()
                };
                events.push(AdvancedEntraEvent {
                    category: "sp_invalid_cert_retry",
                    sig_prefix: "entra-sp-invalid-cert",
                    severity: "high",
                    score_x100: 870,
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    timestamp_ms: rec.timestamp_ms,
                    actor: sp_id.clone(),
                    ip_address: ip_key.to_string(),
                    country: country.to_string(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: sp_name,
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!(
                        "Invalid SP client certificate/assertion (AADSTS{code}): sp={sp_id}, thumbprint={tp_tag}"
                    ),
                    emit_sample,
                });
            }
            EntraSignInErrorClass::UnregisteredAppOrSp if in_window => {
                let emit_sample = st.sample_emits < MAX_PER_ACTOR_SAMPLES;
                if emit_sample {
                    st.sample_emits = st.sample_emits.saturating_add(1);
                }
                events.push(AdvancedEntraEvent {
                    category: "sp_unregistered_app_probe",
                    sig_prefix: "entra-sp-unreg-app",
                    severity: "medium",
                    score_x100: 700,
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    timestamp_ms: rec.timestamp_ms,
                    actor: sp_id.clone(),
                    ip_address: ip_key.to_string(),
                    country: country.to_string(),
                    user_agent: rec.user_agent.clone(),
                    app_or_workload: sp_name,
                    target_resource: rec.resource_display_name.clone(),
                    source_file: source_file.to_string(),
                    source_line,
                    detail: format!(
                        "Unregistered Application / Service Principal probe (AADSTS700016): sp={sp_id}"
                    ),
                    emit_sample,
                });
            }
            _ => {}
        }
    }

    /// Finalizes A6 (batch re-login bursts) and A8 (distributed IP-rotated spray waves)
    /// and returns sorted SP secret tracking entries.
    pub(super) fn finalize(
        &mut self,
        ip_success_and_fail_counts: &BTreeMap<String, (usize, usize)>,
        summary: &mut EntraSignInDetectionSummary,
    ) -> (Vec<AdvancedEntraEvent>, Vec<SpSecretTrackingEntry>) {
        let mut events = Vec::new();
        let mut corp_nat_ips: BTreeSet<String> = BTreeSet::new();
        for (ip, &(succ_users, fail_users)) in ip_success_and_fail_counts {
            if succ_users >= NAT_PROXY_MIN_SUCCESS_USERS
                && succ_users >= fail_users.saturating_mul(NAT_PROXY_SUCCESS_TO_FAIL_RATIO)
            {
                corp_nat_ips.insert(ip.clone());
            }
        }

        // A6: Same-IP batch re-login burst (5m, >=3 distinct human users, non-NAT)
        for (ip, st) in &self.ip_batches {
            if corp_nat_ips.contains(ip) || st.human_successes.len() < BATCH_RELOGIN_MIN_USERS {
                continue;
            }
            let mut sorted: Vec<(i64, &str, bool)> = st
                .human_successes
                .iter()
                .map(|(ts, u, m)| (*ts, u.as_str(), *m))
                .collect();
            sorted.sort_by_key(|(ts, _, _)| *ts);
            let mut best_users = 0_usize;
            let mut best_ts = 0_i64;
            let mut best_first_user = String::new();
            let mut has_unmanaged = false;
            for i in 0..sorted.len() {
                let start_ts = sorted[i].0;
                let mut distinct: BTreeSet<&str> = BTreeSet::new();
                let mut unmanaged_in_win = false;
                for &(ts, u, managed) in &sorted[i..] {
                    if ts - start_ts > BATCH_RELOGIN_WINDOW_MS {
                        break;
                    }
                    distinct.insert(u);
                    if !managed {
                        unmanaged_in_win = true;
                    }
                }
                if distinct.len() > best_users {
                    best_users = distinct.len();
                    best_ts = start_ts;
                    best_first_user = sorted[i].1.to_string();
                    has_unmanaged = unmanaged_in_win;
                }
            }
            if best_users >= BATCH_RELOGIN_MIN_USERS && has_unmanaged {
                summary.batch_relogin_ips = summary.batch_relogin_ips.saturating_add(1);
                events.push(AdvancedEntraEvent {
                    category: "batch_relogin_burst",
                    sig_prefix: "entra-batch-relogin",
                    severity: "high",
                    score_x100: 850,
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    timestamp_ms: best_ts,
                    actor: best_first_user,
                    ip_address: ip.clone(),
                    country: st.sample_country.clone(),
                    user_agent: st.sample_ua.clone(),
                    app_or_workload: String::from("Entra ID Sign-in"),
                    target_resource: String::from("tenant-identity"),
                    source_file: st.sample_file.clone(),
                    source_line: st.sample_line,
                    detail: format!(
                        "Same-IP batch re-login burst: {best_users} distinct human users within 5m from non-NAT IP"
                    ),
                    emit_sample: true,
                });
            }
        }

        // A8: Distributed IP-rotated password spray waves & 50053 Lockout DoS waves (online buckets)
        for bucket in self.spray_buckets.values() {
            let ext_ips: Vec<&String> = bucket
                .ips
                .iter()
                .filter(|ip| !corp_nat_ips.contains(*ip))
                .collect();
            if ext_ips.len() >= DISTRIBUTED_SPRAY_MIN_IPS
                && bucket.users.len() >= DISTRIBUTED_SPRAY_MIN_USERS
            {
                summary.distributed_spray_waves = summary.distributed_spray_waves.saturating_add(1);
                let first_user = bucket.users.iter().next().map(String::as_str).unwrap_or("multi-user");
                events.push(AdvancedEntraEvent {
                    category: "distributed_spray_wave",
                    sig_prefix: "entra-distributed-spray-wave",
                    severity: "critical",
                    score_x100: 930,
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    timestamp_ms: bucket.latest_ts,
                    actor: first_user.to_string(),
                    ip_address: ext_ips
                        .first()
                        .map(|s| (*s).clone())
                        .unwrap_or_else(|| bucket.sample_ip.clone()),
                    country: String::new(),
                    user_agent: String::new(),
                    app_or_workload: String::from("Entra ID Sign-in"),
                    target_resource: String::from("tenant-identity"),
                    source_file: String::new(),
                    source_line: 0,
                    detail: format!(
                        "Distributed IP-rotated password spray wave: {} credential failures across {} distinct non-NAT IPs targeting {} distinct users within 60m",
                        bucket.total_fails,
                        ext_ips.len(),
                        bucket.users.len()
                    ),
                    emit_sample: true,
                });
            }
            let ext_lock_ips = bucket
                .lockout_ips
                .iter()
                .filter(|ip| !corp_nat_ips.contains(*ip))
                .count();
            if ext_lock_ips > 0
                && (bucket.lockout_users.len() >= LOCKOUT_DOS_MIN_USERS
                    || bucket.lockout_50053_fails >= LOCKOUT_DOS_MIN_EVENTS as u64)
            {
                summary.lockout_dos_waves = summary.lockout_dos_waves.saturating_add(1);
                events.push(AdvancedEntraEvent {
                    category: "lockout_dos_wave",
                    sig_prefix: "entra-lockout-dos",
                    severity: "high",
                    score_x100: 880,
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    timestamp_ms: bucket.latest_ts,
                    actor: format!("lockout-dos:{}-users", bucket.lockout_users.len()),
                    ip_address: bucket.sample_ip.clone(),
                    country: String::new(),
                    user_agent: String::new(),
                    app_or_workload: String::from("Entra ID Smart Lockout"),
                    target_resource: String::from("tenant-availability"),
                    source_file: String::new(),
                    source_line: 0,
                    detail: format!(
                        "Account Lockout DoS wave (AADSTS50053): {} lockouts affecting {} distinct users from {} non-NAT IPs within 60m",
                        bucket.lockout_50053_fails,
                        bucket.lockout_users.len(),
                        ext_lock_ips
                    ),
                    emit_sample: true,
                });
            }
        }

        // Finalize proxy-pool account takeovers & distributed-spray valid-password (T3/T4) actors
        for (actor, ast) in &mut self.actor_states {
            let ext_proxy_ips = ast
                .proxy_pool_ips
                .iter()
                .filter(|ip| !corp_nat_ips.contains(*ip))
                .count();
            if !ast.emitted_proxy_pool && ext_proxy_ips >= PROXY_POOL_TAKEOVER_MIN_IPS {
                ast.emitted_proxy_pool = true;
                summary.proxy_pool_takeovers = summary.proxy_pool_takeovers.saturating_add(1);
                let sample_ip = ast
                    .proxy_pool_ips
                    .iter()
                    .find(|ip| !corp_nat_ips.contains(*ip))
                    .cloned()
                    .unwrap_or_default();
                let ts = ast
                    .sf_success_ts
                    .back()
                    .copied()
                    .unwrap_or(0);
                events.push(AdvancedEntraEvent {
                    category: "proxy_pool_account_takeover",
                    sig_prefix: "entra-proxy-pool-takeover",
                    severity: "critical",
                    score_x100: if ast.proxy_pool_countries.len() >= 2 { 965 } else { 940 },
                    kind: ActivitySignalKind::RbacEscalation,
                    timestamp_ms: ts,
                    actor: actor.clone(),
                    ip_address: sample_ip,
                    country: ast.proxy_pool_countries.iter().next().cloned().unwrap_or_default(),
                    user_agent: String::new(),
                    app_or_workload: String::from("Entra ID Sign-in"),
                    target_resource: String::from("tenant-identity"),
                    source_file: String::new(),
                    source_line: 0,
                    detail: format!(
                        "Residential proxy-pool takeover: `{actor}` succeeded {} times via script/ROPC across {ext_proxy_ips} external IPs ({} countries)",
                        ast.proxy_pool_hits,
                        ast.proxy_pool_countries.len().max(1)
                    ),
                    emit_sample: true,
                });
            }
            let ext_vp_ips = ast
                .valid_pwd_spray_ips
                .iter()
                .filter(|ip| !corp_nat_ips.contains(*ip))
                .count();
            if ext_vp_ips >= 2 || ast.valid_pwd_spray_hits >= 2 {
                let tier = if ext_vp_ips >= 2 && ast.valid_pwd_spray_hits >= 2 {
                    "T3"
                } else {
                    "T4"
                };
                events.push(AdvancedEntraEvent {
                    category: "distributed_spray_valid_password",
                    sig_prefix: "entra-distributed-spray-valid-pwd",
                    severity: if tier == "T3" { "high" } else { "medium" },
                    score_x100: if tier == "T3" { 870 } else { 790 },
                    kind: ActivitySignalKind::RbacEscalation,
                    timestamp_ms: ast.valid_pwd_spray_last_ts,
                    actor: actor.clone(),
                    ip_address: ast
                        .valid_pwd_spray_ips
                        .iter()
                        .find(|ip| !corp_nat_ips.contains(*ip))
                        .cloned()
                        .unwrap_or_default(),
                    country: String::new(),
                    user_agent: String::new(),
                    app_or_workload: String::from("Entra ID Sign-in"),
                    target_resource: String::from("tenant-identity"),
                    source_file: String::new(),
                    source_line: 0,
                    detail: format!(
                        "Valid password ({tier}) matched under attack UA but paused at MFA/CA: {} hits across {} non-NAT IP(s)",
                        ast.valid_pwd_spray_hits,
                        ext_vp_ips.max(1)
                    ),
                    emit_sample: true,
                });
            }
        }

        // Finalize SP Same-KeyId Reuse (baseline >=3d IP + novel external IP)
        for st in self.sp_states.values_mut() {
            let mut baseline_cnt = 0_usize;
            let mut novel_external = Vec::new();
            for ip in &st.success_ip_set {
                let days = self
                    .sp_ip_days_global
                    .get(&(st.entry.sp_id.clone(), ip.clone()))
                    .map_or(0, BTreeSet::len);
                if days >= SP_BASELINE_MIN_DAYS || corp_nat_ips.contains(ip) {
                    baseline_cnt += 1;
                } else {
                    novel_external.push(ip.clone());
                }
            }
            st.entry.baseline_ip_count = baseline_cnt;
            if !st.entry.key_id.is_empty()
                && baseline_cnt > 0
                && !novel_external.is_empty()
                && !st.emitted_key_reuse
            {
                st.emitted_key_reuse = true;
                st.entry.key_reuse_detected = true;
                summary.sp_key_reuse_compromises =
                    summary.sp_key_reuse_compromises.saturating_add(1);
                summary.sp_secret_replay_events =
                    summary.sp_secret_replay_events.saturating_add(1);
                let ts = st.success_ips.back().map_or(0, |(t, _)| *t);
                events.push(AdvancedEntraEvent {
                    category: "sp_key_reuse_compromise",
                    sig_prefix: "entra-sp-key-reuse",
                    severity: "critical",
                    score_x100: 975,
                    kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                    timestamp_ms: ts,
                    actor: st.entry.sp_id.clone(),
                    ip_address: novel_external.first().cloned().unwrap_or_default(),
                    country: String::new(),
                    user_agent: String::new(),
                    app_or_workload: st.entry.sp_name.clone(),
                    target_resource: format!("key_id:{}", st.entry.key_id),
                    source_file: String::new(),
                    source_line: 0,
                    detail: format!(
                        "CONFIRMED SP SECRET REUSE: sp=`{}` key_id=`{}` succeeded from both {baseline_cnt} baseline IP(s) and {} novel external IP(s)",
                        st.entry.sp_id,
                        st.entry.key_id,
                        novel_external.len()
                    ),
                    emit_sample: true,
                });
            }
        }

        // Finalize SP low-rate anomalous script access (R2/R4) & multi-SP external IP (R5)
        let mut dedup_r4: BTreeSet<(String, String)> = BTreeSet::new();
        for cand in std::mem::take(&mut self.sp_script_candidates) {
            let StreamingSpScriptCandidate {
                ts,
                sp_id,
                sp_name,
                ip,
                country,
                resource,
                fam,
                succeeded,
                sfile,
                sline,
            } = cand;
            if corp_nat_ips.contains(&ip) {
                continue;
            }
            let days = self
                .sp_ip_days_global
                .get(&(sp_id.clone(), ip.clone()))
                .map_or(0, BTreeSet::len);
            if days >= SP_BASELINE_MIN_DAYS {
                continue;
            }
            if dedup_r4.insert((sp_id.clone(), ip.clone())) {
                summary.sp_anomalous_script_events =
                    summary.sp_anomalous_script_events.saturating_add(1);
                for st in self.sp_states.values_mut() {
                    if st.entry.sp_id == sp_id {
                        st.entry.anomalous_script_hits =
                            st.entry.anomalous_script_hits.saturating_add(1);
                    }
                }
                events.push(AdvancedEntraEvent {
                    category: "sp_anomalous_script_access",
                    sig_prefix: "entra-sp-script-access",
                    severity: if succeeded { "high" } else { "medium" },
                    score_x100: if succeeded { 910 } else { 820 },
                    kind: if succeeded {
                        ActivitySignalKind::AnomalousOutboundExfiltration
                    } else {
                        ActivitySignalKind::DeniedProbeAttempt
                    },
                    timestamp_ms: ts,
                    actor: sp_id,
                    ip_address: ip,
                    country,
                    user_agent: fam.to_string(),
                    app_or_workload: sp_name,
                    target_resource: resource,
                    source_file: sfile,
                    source_line: sline,
                    detail: format!(
                        "Anomalous SP script access ({fam}, R2/R4): non-baseline IP accessed sensitive resource / triggered secret error (succeeded={succeeded})"
                    ),
                    emit_sample: true,
                });
            }
        }
        for (ip, (apps, last_ts)) in &self.sp_script_ip_apps {
            if corp_nat_ips.contains(ip) || apps.len() < 2 {
                continue;
            }
            let non_baseline = apps
                .iter()
                .filter(|sp| {
                    self.sp_ip_days_global
                        .get(&((*sp).clone(), ip.clone()))
                        .map_or(0, BTreeSet::len)
                        < SP_BASELINE_MIN_DAYS
                })
                .count();
            if non_baseline >= 2 {
                summary.sp_anomalous_script_events =
                    summary.sp_anomalous_script_events.saturating_add(1);
                events.push(AdvancedEntraEvent {
                    category: "sp_multi_app_external_ip",
                    sig_prefix: "entra-sp-multi-app-ip",
                    severity: "high",
                    score_x100: 890,
                    kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                    timestamp_ms: *last_ts,
                    actor: format!("ip:{ip}"),
                    ip_address: ip.clone(),
                    country: String::new(),
                    user_agent: String::new(),
                    app_or_workload: String::from("Entra Service Principals"),
                    target_resource: format!("{non_baseline} distinct SPs"),
                    source_file: String::new(),
                    source_line: 0,
                    detail: format!(
                        "Non-baseline external IP `{ip}` accessed {non_baseline} distinct Service Principals with script UA (R5)"
                    ),
                    emit_sample: true,
                });
            }
        }

        // Export SP Secret tracking entries sorted by risk severity + total activity
        let mut sp_entries: Vec<SpSecretTrackingEntry> = self
            .sp_states
            .values()
            .map(|st| {
                let mut e = st.entry.clone();
                e.recompute_risk_tier();
                e
            })
            .collect();
        sp_entries.sort_by(|a, b| {
            let rank = |tier: &str| match tier {
                "critical" => 0_u8,
                "high" => 1,
                "medium" => 2,
                _ => 3,
            };
            rank(&a.risk_tier)
                .cmp(&rank(&b.risk_tier))
                .then_with(|| {
                    (b.invalid_secret_7000215_count
                        + b.expired_secret_7000222_count
                        + b.invalid_cert_count
                        + b.sign_in_success_count)
                        .cmp(
                            &(a.invalid_secret_7000215_count
                                + a.expired_secret_7000222_count
                                + a.invalid_cert_count
                                + a.sign_in_success_count),
                        )
                })
                .then_with(|| a.sp_id.cmp(&b.sp_id))
        });
        sp_entries.truncate(256);

        (events, sp_entries)
    }

    fn sp_entry(&mut self, key: &str, seq: u64) -> &mut SpRuntimeState {
        if !self.sp_states.contains_key(key) && self.sp_states.len() >= MAX_TRACKED_SP_ENTRIES {
            if let Some(evict_key) = self
                .sp_states
                .iter()
                .min_by_key(|(_, st)| (st.entry.multi_ip_replay_detected, st.last_access_seq))
                .map(|(k, _)| k.clone())
            {
                let _ = self.sp_states.remove(&evict_key);
            }
        }
        let st = self.sp_states.entry(key.to_string()).or_default();
        st.last_access_seq = seq;
        st
    }

    fn actor_entry(&mut self, key: &str, seq: u64, max_actors: usize) -> &mut ActorAdvancedState {
        let cap = max_actors.clamp(256, 32_768);
        if !self.actor_states.contains_key(key) && self.actor_states.len() >= cap {
            if let Some(evict_key) = self
                .actor_states
                .iter()
                .min_by_key(|(_, st)| (st.emitted_mfa_to_sf || st.emitted_parallel_client, st.last_access_seq))
                .map(|(k, _)| k.clone())
            {
                let _ = self.actor_states.remove(&evict_key);
            }
        }
        let st = self.actor_states.entry(key.to_string()).or_default();
        st.last_access_seq = seq;
        st
    }

    fn ip_batch_entry(&mut self, key: &str, seq: u64, max_ips: usize) -> &mut IpBatchState {
        let cap = max_ips.clamp(256, 32_768);
        if !self.ip_batches.contains_key(key) && self.ip_batches.len() >= cap {
            if let Some(evict_key) = self
                .ip_batches
                .iter()
                .min_by_key(|(_, st)| st.last_access_seq)
                .map(|(k, _)| k.clone())
            {
                let _ = self.ip_batches.remove(&evict_key);
            }
        }
        let st = self.ip_batches.entry(key.to_string()).or_default();
        st.last_access_seq = seq;
        st
    }
}
