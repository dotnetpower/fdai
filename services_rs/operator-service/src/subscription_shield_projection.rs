// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-Only Operator Projection Gateway for Subscription-Wide Security Shield (`operator-service`).
//!
//! Serves Console (`console-inbox`, Governance Choke Point cards) and ChatOps (`Bragi`)
//! with strict read-only projection semantics and honest `not-measured` fallback whenever
//! no subscription assessment has been synced yet. Never claims execution authority.
#![deny(clippy::all)]

use fdai_contracts::azure_resource_hot_causal::AzureResourceHotCausalReportContract;
use fdai_contracts::subscription_security::{
    AttackPathSeverity, ChokePointRecommendation, SecurityAlertNotification,
    SubscriptionDefenseAssessment,
};
use fdai_domain_core::subscription_security_shield::SHADOW_AUTONOMY_MODE;
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";
pub const MAX_PROJECTION_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PROJECTED_SUBSCRIPTIONS: usize = 256;
pub const MAX_INTERNAL_INBOX_ALERTS: usize = 256;
pub const MAX_ALERT_DISPOSITIONS: usize = 512;
pub const MIN_ALERT_SNOOZE_SECS: u64 = 60;
pub const MAX_ALERT_SNOOZE_SECS: u64 = 86_400;
pub const RULE_OUTCOMES_STATE_KV_KEY: &str =
    "operator-state:security:subscription-shield:rule-outcomes";
static CHECKPOINT_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct AlertDisposition {
    pub status: String,
    pub actor: String,
    pub updated_at_unix: u64,
    #[serde(default)]
    pub snoozed_until_unix: Option<u64>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
struct ProjectionStore {
    #[serde(default)]
    assessments: BTreeMap<String, SubscriptionDefenseAssessment>,
    #[serde(default)]
    hot_causal_reports: BTreeMap<String, AzureResourceHotCausalReportContract>,
    #[serde(default)]
    multi_surface_coverages: BTreeMap<String, Value>,
    #[serde(default)]
    ontology_causal_hot_summaries: BTreeMap<String, Value>,
    #[serde(default)]
    threat_intel_dynamic_rules: Option<Value>,
    #[serde(default)]
    internal_alerts: Vec<(String, SecurityAlertNotification)>,
    #[serde(default)]
    alert_dispositions: BTreeMap<String, AlertDisposition>,
}

fn disposition_store_key(scope: &str, dedup_key: &str) -> String {
    format!("{}::{}", scope.trim(), dedup_key.trim())
}

/// Fail-closed constitutional safety floor check: locked telemetry/audit/intrusion floor alerts
/// may be acknowledged or resolved once verified, but MUST NEVER be silently snoozed/muted.
#[must_use]
pub fn is_locked_constitutional_alert_key(dedup_key: &str) -> bool {
    let lower = dedup_key.trim().to_ascii_lowercase();
    lower.contains("inv:silent:")
        || lower.contains("silent-alert-")
        || lower.contains("inv:inv-04")
        || lower.contains("inv:inv-10")
        || lower.contains("sub-shield.ap-13")
        || lower.contains(":ap-13")
        || lower.starts_with("ap-13")
        || lower.contains("sub-shield.ap-25")
        || lower.contains(":ap-25")
        || lower.starts_with("ap-25")
        || lower.contains("sub-shield.ap-30")
        || lower.contains(":ap-30")
        || lower.starts_with("ap-30")
        || lower.contains("pg_direct_access")
        || lower.contains("unauthorized_pg_access")
}

#[derive(Clone, Default)]
pub struct SubscriptionShieldProjectionState {
    store: Arc<RwLock<ProjectionStore>>,
    sync_token: Arc<Option<String>>,
    slack_notifier: Option<crate::slack_bidirectional_gateway::SlackBidirectionalState>,
    checkpoint_path: Arc<Option<PathBuf>>,
    pg_dsn: Arc<Option<String>>,
}

impl SubscriptionShieldProjectionState {
    #[must_use]
    pub fn from_env() -> Self {
        let token = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty());
        let mut state = Self::new(token);
        if let Some(cp) = std::env::var("FDAI_OPERATOR_PROJECTION_CHECKPOINT_PATH")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            state = state.with_checkpoint_path(PathBuf::from(cp));
        }
        if let Some(dsn) = std::env::var("FDAI_STATE_STORE_DSN")
            .ok()
            .or_else(|| std::env::var("FDAI_DATABASE_URL").ok())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            state.pg_dsn = Arc::new(Some(dsn));
        }
        state
    }

    #[must_use]
    pub fn new(sync_token: Option<String>) -> Self {
        Self {
            store: Arc::new(RwLock::new(ProjectionStore::default())),
            sync_token: Arc::new(sync_token),
            slack_notifier: None,
            checkpoint_path: Arc::new(None),
            pg_dsn: Arc::new(None),
        }
    }

    #[must_use]
    pub fn with_checkpoint_path(mut self, path: PathBuf) -> Self {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(mut restored) =
                fdai_http_runtime::serde_json::from_str::<ProjectionStore>(&raw)
            {
                if restored.internal_alerts.len() > MAX_INTERNAL_INBOX_ALERTS {
                    let excess = restored.internal_alerts.len() - MAX_INTERNAL_INBOX_ALERTS;
                    restored.internal_alerts.drain(..excess);
                }
                if let Ok(mut guard) = self.store.write() {
                    *guard = restored;
                }
            }
        }
        self.checkpoint_path = Arc::new(Some(path));
        self
    }

    #[must_use]
    pub fn with_slack_notifier(
        mut self,
        slack: crate::slack_bidirectional_gateway::SlackBidirectionalState,
    ) -> Self {
        self.slack_notifier = Some(slack);
        self
    }

    /// Atomically persists the read-only projection snapshot (`tmp -> sync_all -> rename`)
    /// so Console Overview, Choke Points, Inbox Alerts, and Rule Outcomes survive restarts.
    /// Must only be called AFTER releasing any write lock on `self.store`.
    pub fn persist_checkpoint_if_configured(&self) {
        let Some(ref path) = *self.checkpoint_path else {
            return;
        };
        let snapshot = match self.store.read() {
            Ok(g) => g.clone(),
            Err(_) => return,
        };
        let Ok(payload) = fdai_http_runtime::serde_json::to_vec(&snapshot) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let seq = CHECKPOINT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".{}.tmp.{}.{seq}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("operator-projection"),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        let open_res = {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                opts.mode(0o600);
            }
            opts.open(&tmp_path)
        };
        if let Ok(mut file) = open_res {
            if file.write_all(&payload).is_ok() && file.sync_all().is_ok() {
                let _ = std::fs::rename(&tmp_path, path);
            } else {
                let _ = std::fs::remove_file(&tmp_path);
            }
        }
    }

    /// Builds a bounded canonical `SecurityAlertNotification` from an internal alert payload.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn build_internal_inbox_alert(
        source: &str,
        scope: &str,
        dedup_key: &str,
        severity: AttackPathSeverity,
        title: &str,
        body: &str,
        action: &str,
        requires_hil_approval: bool,
    ) -> (String, SecurityAlertNotification) {
        let cap = |s: &str, max_chars: usize| -> String { s.trim().chars().take(max_chars).collect() };
        let clean_source = cap(source, 64);
        let clean_scope = cap(scope, 128);
        let clean_dedup = cap(dedup_key, 256);
        let clean_title = cap(title, 256);
        let clean_body = cap(body, 2048);
        let clean_action = cap(action, 128);
        (
            clean_scope,
            SecurityAlertNotification {
                alert_id: format!("internal-{clean_source}-{clean_dedup}"),
                route_name: clean_source,
                trust_tier: String::from("a2_operational_alert"),
                severity,
                dedup_key: clean_dedup,
                suppressed_by_cooldown: false,
                suppressed_by_exemption: false,
                held_by_change_window: false,
                should_deliver_now: true,
                requires_hil_approval,
                autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
                title_en: clean_title.clone(),
                title_ko: clean_title,
                body_en: clean_body.clone(),
                body_ko: clean_body,
                attack_path_ids: Vec::new(),
                top_choke_points: Vec::new(),
                proposed_action_types: vec![clean_action],
                evidence_digest_fnv1a: 0,
            },
        )
    }

    /// Records actionable Critical/High alerts from `/internal/integrations/slack/alerts/dispatch`
    /// so Console Inbox surfaces non-Shield detectors (Forseti OPA, ARM Delta, PG Guard, Hot-CVE)
    /// even when Slack delivery is unconfigured.
    pub fn record_internal_alerts(
        &self,
        alerts: Vec<(String, SecurityAlertNotification)>,
    ) {
        if alerts.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.store.write() {
            for (scope, alert) in alerts {
                guard
                    .internal_alerts
                    .retain(|(s, a)| !(s == &scope && a.dedup_key == alert.dedup_key));
                guard.internal_alerts.push((scope, alert));
                if guard.internal_alerts.len() > MAX_INTERNAL_INBOX_ALERTS {
                    let excess = guard.internal_alerts.len() - MAX_INTERNAL_INBOX_ALERTS;
                    guard.internal_alerts.drain(..excess);
                }
            }
        }
        self.persist_checkpoint_if_configured();
    }

    /// Best-effort bounded (2s) async persistence of `rule-outcomes` into PostgreSQL `state_kv`
    /// so Console's direct-PG fallback (`operator-state:security:subscription-shield:rule-outcomes`)
    /// always reflects live evaluated shield rule outcomes.
    fn spawn_rule_outcomes_pg_persist_if_configured(&self) {
        let Some(ref dsn) = *self.pg_dsn else {
            return;
        };
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let payload = match self.store.read() {
            Ok(g) => build_rule_outcomes_payload(&g.assessments),
            Err(_) => return,
        };
        let dsn_owned = dsn.clone();
        tokio::spawn(async move {
            let Ok(pg_cfg) = PgConnectionConfig::from_dsn(&dsn_owned) else {
                return;
            };
            let sql = format!(
                "INSERT INTO state_kv (key, value, updated_at) \
                 VALUES ({}, {}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                pg_quote_literal(RULE_OUTCOMES_STATE_KV_KEY),
                pg_quote_literal(&payload.to_string()),
            );
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                PgWireClient::query_once(&pg_cfg, &sql),
            )
            .await;
        });
    }

    fn verify_sync_token(&self, headers: &HeaderMap) -> Result<(), (StatusCode, &'static str)> {
        let Some(expected) = self.sync_token.as_deref() else {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "projection sync token not configured (fail-closed)",
            ));
        };
        let Some(provided) = headers
            .get(HEADER_OPERATOR_TOKEN)
            .and_then(|v| v.to_str().ok())
        else {
            return Err((StatusCode::UNAUTHORIZED, "missing sync token"));
        };
        if !constant_time_eq_str(provided, expected) {
            return Err((StatusCode::FORBIDDEN, "invalid sync token"));
        }
        Ok(())
    }

    /// Red-team hardened (`RT-SEC-02`): fail-closed authentication for read-only projection routes.
    /// Accepts either (a) constant-time matched `x-fdai-operator-token`, or (b) a real verified
    /// `Authorization: Bearer` identity validated by `OperatorAuthenticator` (Reader+).
    /// Arbitrary unverified Bearer strings are strictly rejected fail-closed.
    async fn verify_read_or_sync_auth(
        &self,
        headers: &HeaderMap,
    ) -> Result<(), (StatusCode, &'static str)> {
        if let Some(expected) = self.sync_token.as_deref() {
            if let Some(provided) = headers
                .get(HEADER_OPERATOR_TOKEN)
                .and_then(|v| v.to_str().ok())
            {
                if constant_time_eq_str(provided, expected) {
                    return Ok(());
                }
                return Err((StatusCode::FORBIDDEN, "invalid operator control token"));
            }
        }
        if let Some(auth_hdr) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            let Ok(auth) = fdai_http_runtime::OperatorAuthenticator::from_env_for_request().await else {
                return Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    "operator authenticator not configured (fail-closed)",
                ));
            };
            return match auth
                .require_any(Some(auth_hdr), fdai_http_runtime::READER_ROLES.as_slice())
                .await
            {
                Ok(_) => Ok(()),
                Err(fdai_http_runtime::AuthError::Unauthenticated(_)) => Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid or unverified bearer authorization token",
                )),
                Err(fdai_http_runtime::AuthError::Forbidden(_)) => Err((
                    StatusCode::FORBIDDEN,
                    "insufficient role to read subscription security projections",
                )),
            };
        }
        if self.sync_token.is_some() {
            return Err((
                StatusCode::UNAUTHORIZED,
                "authentication required to read subscription security projections",
            ));
        }
        Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "operator projection auth not configured (fail-closed)",
        ))
    }

    /// Fail-closed mutation authentication (`Contributor`/`Approver`/`Owner` or matched control token).
    /// Returns `Ok(Some(verified_subject_id))` for verified Bearer identities so handlers bind `actor`
    /// from the cryptographic token rather than trusting client JSON, or `Ok(None)` for matched
    /// internal `x-fdai-operator-token` callers. `Reader`-only tokens are rejected with `403`.
    pub(crate) async fn verify_mutation_or_sync_auth(
        &self,
        headers: &HeaderMap,
    ) -> Result<Option<String>, (StatusCode, &'static str)> {
        let auth = fdai_http_runtime::OperatorAuthenticator::from_env_for_request().await.ok();
        self.verify_mutation_or_sync_auth_with_authenticator(headers, auth.as_ref())
            .await
    }

    pub(crate) async fn verify_mutation_or_sync_auth_with_authenticator(
        &self,
        headers: &HeaderMap,
        authenticator: Option<&fdai_http_runtime::OperatorAuthenticator>,
    ) -> Result<Option<String>, (StatusCode, &'static str)> {
        if let Some(expected) = self.sync_token.as_deref() {
            if let Some(provided) = headers
                .get(HEADER_OPERATOR_TOKEN)
                .and_then(|v| v.to_str().ok())
            {
                if constant_time_eq_str(provided, expected) {
                    return Ok(None);
                }
                return Err((StatusCode::FORBIDDEN, "invalid operator control token"));
            }
        }
        if let Some(auth_hdr) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            let Some(auth) = authenticator else {
                return Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    "operator authenticator not configured (fail-closed)",
                ));
            };
            return match auth
                .require_any(
                    Some(auth_hdr),
                    fdai_http_runtime::CONTRIBUTOR_ROLES.as_slice(),
                )
                .await
            {
                Ok(verified) => Ok(Some(verified.principal.subject_id)),
                Err(fdai_http_runtime::AuthError::Unauthenticated(_)) => Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid or unverified bearer authorization token",
                )),
                Err(fdai_http_runtime::AuthError::Forbidden(_)) => Err((
                    StatusCode::FORBIDDEN,
                    "insufficient_operator_role",
                )),
            };
        }
        if self.sync_token.is_some() {
            return Err((
                StatusCode::UNAUTHORIZED,
                "authentication required to mutate inbox alert dispositions",
            ));
        }
        Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "operator projection auth not configured (fail-closed)",
        ))
    }

    pub fn upsert_projection(
        &self,
        assessment: SubscriptionDefenseAssessment,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(&assessment.subscription_id) {
            return Err("invalid subscription_id");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.assessments.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard.assessments.contains_key(&assessment.subscription_id)
        {
            if let Some(oldest) = guard.assessments.keys().next().cloned() {
                guard.assessments.remove(&oldest);
                guard.multi_surface_coverages.remove(&oldest);
                guard.ontology_causal_hot_summaries.remove(&oldest);
            }
        }
        let active_keys: BTreeSet<String> = assessment
            .notifications
            .iter()
            .map(|n| n.dedup_key.clone())
            .collect();
        let sub_id = assessment.subscription_id.clone();
        guard.internal_alerts.retain(|(scope, alert)| {
            if scope != &sub_id {
                return true;
            }
            let is_shield_sourced = alert.dedup_key.starts_with("inv:")
                || alert.dedup_key.starts_with("ap-")
                || alert.dedup_key.starts_with("AP-")
                || alert.dedup_key.starts_with(&format!("{sub_id}:"));
            if !is_shield_sourced {
                return true;
            }
            let bare = alert
                .dedup_key
                .strip_prefix(&format!("{sub_id}:"))
                .unwrap_or(alert.dedup_key.as_str());
            active_keys.contains(alert.dedup_key.as_str()) || active_keys.contains(bare)
        });
        guard.assessments.insert(sub_id, assessment);
        Ok(())
    }

    /// Applies an operator alert lifecycle action (`ack`, `snooze`, `resolve`, `reopen`) with
    /// fail-closed constitutional floor protection and atomic checkpoint persistence.
    pub fn apply_alert_disposition(
        &self,
        scope: &str,
        dedup_key: &str,
        action: &str,
        actor: &str,
        reason: &str,
        snooze_secs: Option<u64>,
        now_unix: u64,
    ) -> Result<Value, (StatusCode, Value)> {
        let scope_t: String = scope.trim().chars().take(128).collect();
        let key_t: String = dedup_key.trim().chars().take(256).collect();
        if scope_t.is_empty() || key_t.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_alert_identifier",
                    "message": "Both subscription_id/scope and dedup_key are required."
                }),
            ));
        }
        let act = action.trim().to_ascii_lowercase();
        let actor_t: String = if actor.trim().is_empty() {
            String::from("operator-authenticated")
        } else {
            actor.trim().chars().take(128).collect()
        };
        let reason_t: String = reason.trim().chars().take(512).collect();
        let store_key = disposition_store_key(&scope_t, &key_t);

        let disp = match act.as_str() {
            "ack" | "acknowledge" => Some(AlertDisposition {
                status: String::from("acknowledged"),
                actor: actor_t,
                updated_at_unix: now_unix,
                snoozed_until_unix: None,
                reason: reason_t,
            }),
            "snooze" | "mute" => {
                if is_locked_constitutional_alert_key(&key_t) {
                    return Err((
                        StatusCode::CONFLICT,
                        json!({
                            "error": "locked_constitutional_floor_cannot_be_snoozed",
                            "message": "Constitutional safety floor and sensor-loss alerts cannot be snoozed; acknowledge or remediate instead.",
                            "subscription_id": scope_t,
                            "dedup_key": key_t,
                            "execution_authority": false
                        }),
                    ));
                }
                let ttl = snooze_secs
                    .unwrap_or(3_600)
                    .clamp(MIN_ALERT_SNOOZE_SECS, MAX_ALERT_SNOOZE_SECS);
                Some(AlertDisposition {
                    status: String::from("snoozed"),
                    actor: actor_t,
                    updated_at_unix: now_unix,
                    snoozed_until_unix: Some(now_unix.saturating_add(ttl)),
                    reason: reason_t,
                })
            }
            "resolve" | "close" => Some(AlertDisposition {
                status: String::from("resolved"),
                actor: actor_t,
                updated_at_unix: now_unix,
                snoozed_until_unix: None,
                reason: reason_t,
            }),
            "reopen" | "clear" => None,
            _ => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "unsupported_alert_action",
                        "message": "Supported actions are ack, snooze, resolve, and reopen."
                    }),
                ));
            }
        };

        {
            let Ok(mut guard) = self.store.write() else {
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "projection store lock poisoned" }),
                ));
            };
            if let Some(ref d) = disp {
                if guard.alert_dispositions.len() >= MAX_ALERT_DISPOSITIONS
                    && !guard.alert_dispositions.contains_key(&store_key)
                {
                    if let Some(oldest) = guard
                        .alert_dispositions
                        .iter()
                        .min_by_key(|(_, v)| v.updated_at_unix)
                        .map(|(k, _)| k.clone())
                    {
                        guard.alert_dispositions.remove(&oldest);
                    }
                }
                guard.alert_dispositions.insert(store_key, d.clone());
            } else {
                guard.alert_dispositions.remove(&store_key);
            }
        }
        self.persist_checkpoint_if_configured();
        Ok(json!({
            "ok": true,
            "subscription_id": scope_t,
            "dedup_key": key_t,
            "action": act,
            "disposition": disp,
            "execution_authority": false
        }))
    }

    /// Auto-clears matching stale internal inbox alerts when Core delivers a `[RESOLVED]` recovery
    /// signal, keeping `/inbox-alerts` free of ghost Critical alerts after remediation.
    pub fn auto_resolve_internal_alert(&self, scope: &str, resolved_dedup_key: &str) -> usize {
        let scope_t = scope.trim();
        let stripped_suffix = resolved_dedup_key
            .trim()
            .strip_suffix(":resolved")
            .unwrap_or(resolved_dedup_key.trim());
        let bare = stripped_suffix
            .strip_prefix(&format!("{scope_t}:"))
            .unwrap_or(stripped_suffix);
        if bare.is_empty() {
            return 0;
        }
        let removed = {
            let Ok(mut guard) = self.store.write() else {
                return 0;
            };
            let before = guard.internal_alerts.len();
            guard.internal_alerts.retain(|(sc, n)| {
                if sc != scope_t {
                    return true;
                }
                let n_bare = n
                    .dedup_key
                    .strip_prefix(&format!("{scope_t}:"))
                    .unwrap_or(n.dedup_key.as_str());
                n.dedup_key != stripped_suffix && n_bare != bare
            });
            guard
                .alert_dispositions
                .remove(&disposition_store_key(scope_t, stripped_suffix));
            guard
                .alert_dispositions
                .remove(&disposition_store_key(scope_t, bare));
            before.saturating_sub(guard.internal_alerts.len())
        };
        if removed > 0 {
            self.persist_checkpoint_if_configured();
        }
        removed
    }

    pub fn upsert_multi_surface_coverage(
        &self,
        subscription_id: &str,
        coverage: Value,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(subscription_id) {
            return Err("invalid subscription_id");
        }
        if !coverage.is_object() {
            return Err("multi_surface_coverage must be a JSON object");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.multi_surface_coverages.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard.multi_surface_coverages.contains_key(subscription_id)
        {
            if let Some(oldest) = guard.multi_surface_coverages.keys().next().cloned() {
                guard.multi_surface_coverages.remove(&oldest);
            }
        }
        guard
            .multi_surface_coverages
            .insert(subscription_id.to_string(), coverage);
        Ok(())
    }

    pub fn upsert_ontology_causal_hot(
        &self,
        subscription_id: &str,
        summary: Value,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(subscription_id) {
            return Err("invalid subscription_id");
        }
        if !summary.is_object() {
            return Err("ontology_causal_hot must be a JSON object");
        }
        if summary.get("execution_authority").and_then(Value::as_bool) != Some(false)
            || summary
                .get("phenomenal_consciousness_proven")
                .and_then(Value::as_bool)
                != Some(false)
        {
            return Err("ontology_causal_hot constitutional invariants violated");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.ontology_causal_hot_summaries.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard
                .ontology_causal_hot_summaries
                .contains_key(subscription_id)
        {
            if let Some(oldest) = guard.ontology_causal_hot_summaries.keys().next().cloned() {
                guard.ontology_causal_hot_summaries.remove(&oldest);
            }
        }
        guard
            .ontology_causal_hot_summaries
            .insert(subscription_id.to_string(), summary);
        Ok(())
    }

    pub fn upsert_hot_causal_report(
        &self,
        report: AzureResourceHotCausalReportContract,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(&report.subscription_id) {
            return Err("invalid subscription_id");
        }
        if !report.invariants_hold() {
            return Err("hot_causal_constitutional_invariants_violated");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.hot_causal_reports.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard.hot_causal_reports.contains_key(&report.subscription_id)
        {
            if let Some(oldest) = guard.hot_causal_reports.keys().next().cloned() {
                guard.hot_causal_reports.remove(&oldest);
            }
        }
        guard
            .hot_causal_reports
            .insert(report.subscription_id.clone(), report);
        Ok(())
    }
}

fn is_valid_sub_id(sub_id: &str) -> bool {
    !sub_id.is_empty()
        && sub_id.len() <= 128
        && !sub_id.contains("..")
        && sub_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn json_no_store(status: StatusCode, payload: Value) -> Response {
    fdai_http_runtime::json_no_store(status, payload)
}

async fn handle_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(assessment): Json<SubscriptionDefenseAssessment>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let sub_id = assessment.subscription_id.clone();
    let alerts_snapshot = assessment.notifications.clone();
    match state.upsert_projection(assessment) {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            state.spawn_rule_outcomes_pg_persist_if_configured();
            let (alerts_queued_for_slack, alerts_suppressed_or_unconfigured) = state
                .slack_notifier
                .as_ref()
                .map_or((0, alerts_snapshot.len()), |slack| {
                    slack.dispatch_security_alerts(&sub_id, &alerts_snapshot)
                });
            json_no_store(
                StatusCode::OK,
                json!({
                    "status": "synced",
                    "read_only_projection": true,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                    "alerts_queued_for_slack": alerts_queued_for_slack,
                    "alerts_suppressed_or_unconfigured": alerts_suppressed_or_unconfigured
                }),
            )
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_overview(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    let ontology_hot_observed = guard.ontology_causal_hot_summaries.len();
    let hot_ignited_subs = guard
        .ontology_causal_hot_summaries
        .values()
        .filter(|s| s.get("hot_awareness_ignited").and_then(Value::as_bool).unwrap_or(false))
        .count();
    let total_distilled_entities: u64 = guard
        .ontology_causal_hot_summaries
        .values()
        .filter_map(|s| s.get("entities_count").and_then(Value::as_u64))
        .sum();
    if guard.assessments.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "reason": "no subscription security assessments synced yet",
                "subscriptions": [],
                "ontology_hot_observed_subscriptions": ontology_hot_observed,
                "hot_ignited_subscriptions": hot_ignited_subs,
                "total_distilled_ontology_entities": total_distilled_entities,
                "ontology_causal_hot_summaries": guard.ontology_causal_hot_summaries,
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
                "requires_hil_approval": true
            }),
        );
    }
    let subscriptions: Vec<Value> = guard
        .assessments
        .values()
        .map(|a| {
            let cov = guard.multi_surface_coverages.get(&a.subscription_id);
            let ont_hot = guard.ontology_causal_hot_summaries.get(&a.subscription_id);
            json!({
                "subscription_id": a.subscription_id,
                "observed_at_ms": a.observed_at_ms,
                "evaluated_resources": a.evaluated_resources,
                "attack_path_count": a.attack_paths.len(),
                "critical_count": a.attack_paths.iter().filter(|f| f.severity == AttackPathSeverity::Critical).count(),
                "choke_point_count": a.choke_points.len(),
                "defense_score_100": a.defense_score_100,
                "posture_grade": a.posture_grade,
                "stale_evidence_abstained": a.stale_evidence_abstained,
                "multi_surface_coverage": cov,
                "ontology_causal_hot": ont_hot,
            })
        })
        .collect();
    let multi_surface_observed = guard.multi_surface_coverages.len();
    let complete_multi_surface = guard
        .multi_surface_coverages
        .values()
        .filter(|c| c.get("complete_coverage").and_then(Value::as_bool).unwrap_or(false))
        .count();
    let subscriptions_with_blind_spots = guard
        .multi_surface_coverages
        .values()
        .filter(|c| {
            c.get("blind_spots")
                .and_then(Value::as_array)
                .is_some_and(|arr| !arr.is_empty())
        })
        .count();
    let blind_spot_count: usize = guard
        .multi_surface_coverages
        .values()
        .map(|c| {
            c.get("blind_spots")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "subscription_count": subscriptions.len(),
            "multi_surface_observed_subscriptions": multi_surface_observed,
            "complete_multi_surface_subscriptions": complete_multi_surface,
            "subscriptions_with_blind_spots": subscriptions_with_blind_spots,
            "blind_spot_count": blind_spot_count,
            "ontology_hot_observed_subscriptions": ontology_hot_observed,
            "hot_ignited_subscriptions": hot_ignited_subs,
            "total_distilled_ontology_entities": total_distilled_entities,
            "subscriptions": subscriptions,
            "threat_signature_catalog": fdai_domain_core::subscription_security_shield::threat_catalog_summary_json(),
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true
        }),
    )
}

async fn handle_subscription_detail(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_sub_id(&subscription_id) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid subscription_id" }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    let coverage = guard.multi_surface_coverages.get(&subscription_id);
    let ont_hot = guard.ontology_causal_hot_summaries.get(&subscription_id);
    match guard.assessments.get(&subscription_id) {
        Some(a) => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "measured",
                "assessment": a,
                "multi_surface_coverage": coverage,
                "ontology_causal_hot": ont_hot,
            }),
        ),
        None => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "subscription_id": subscription_id,
                "multi_surface_coverage": coverage,
                "ontology_causal_hot": ont_hot,
            }),
        ),
    }
}

async fn handle_choke_points(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.assessments.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "choke_points": []
            }),
        );
    }
    let mut all: Vec<(&str, &ChokePointRecommendation)> = Vec::new();
    for (sub_id, a) in &guard.assessments {
        for cp in &a.choke_points {
            all.push((sub_id.as_str(), cp));
        }
    }
    all.sort_by(|(_, a), (_, b)| {
        b.critical_paths_severed
            .cmp(&a.critical_paths_severed)
            .then_with(|| b.paths_severed.cmp(&a.paths_severed))
    });
    let items: Vec<Value> = all
        .into_iter()
        .take(50)
        .map(|(sub_id, cp)| {
            json!({
                "subscription_id": sub_id,
                "choke_point": cp,
                "requires_hil_approval": true,
                "autonomy_mode": SHADOW_AUTONOMY_MODE
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "count": items.len(),
            "choke_points": items
        }),
    )
}

async fn handle_inbox_alerts(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.assessments.is_empty() && guard.internal_alerts.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "alerts": []
            }),
        );
    }
    let now_unix = fdai_contracts::digest::now_unix_secs();
    let mut suppressed_by_disposition: usize = 0;
    let mut seen_keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut alerts: Vec<(&str, &SecurityAlertNotification, Option<&AlertDisposition>)> = Vec::new();
    for (sub_id, a) in &guard.assessments {
        for n in &a.notifications {
            if n.should_deliver_now
                && seen_keys.insert((sub_id.clone(), n.dedup_key.clone()))
            {
                let disp = guard
                    .alert_dispositions
                    .get(&disposition_store_key(sub_id, &n.dedup_key));
                if let Some(d) = disp {
                    if d.status == "resolved"
                        || (d.status == "snoozed"
                            && d.snoozed_until_unix.is_some_and(|until| until > now_unix))
                    {
                        suppressed_by_disposition = suppressed_by_disposition.saturating_add(1);
                        continue;
                    }
                }
                alerts.push((sub_id.as_str(), n, disp));
            }
        }
    }
    for (scope, n) in guard.internal_alerts.iter().rev() {
        if n.should_deliver_now && seen_keys.insert((scope.clone(), n.dedup_key.clone())) {
            let disp = guard
                .alert_dispositions
                .get(&disposition_store_key(scope, &n.dedup_key));
            if let Some(d) = disp {
                if d.status == "resolved"
                    || (d.status == "snoozed"
                        && d.snoozed_until_unix.is_some_and(|until| until > now_unix))
                {
                    suppressed_by_disposition = suppressed_by_disposition.saturating_add(1);
                    continue;
                }
            }
            alerts.push((scope.as_str(), n, disp));
        }
    }
    alerts.sort_by_key(|(_, a, _)| a.severity);
    let items: Vec<Value> = alerts
        .into_iter()
        .take(100)
        .map(|(sub_id, n, disp)| {
            json!({
                "subscription_id": sub_id,
                "alert": n,
                "disposition": disp
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "count": items.len(),
            "suppressed_by_disposition_count": suppressed_by_disposition,
            "alerts": items
        }),
    )
}

async fn handle_inbox_alert_action(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    let verified_subject = match state.verify_mutation_or_sync_auth(&headers).await {
        Ok(sub) => sub,
        Err((status, msg)) => return json_no_store(status, json!({ "error": msg })),
    };
    let scope = req
        .get("subscription_id")
        .or_else(|| req.get("scope"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let dedup_key = req
        .get("dedup_key")
        .and_then(Value::as_str)
        .unwrap_or("");
    let action = req.get("action").and_then(Value::as_str).unwrap_or("");
    let reason = req.get("reason").and_then(Value::as_str).unwrap_or("");
    let actor = verified_subject.as_deref().unwrap_or_else(|| {
        req.get("actor")
            .and_then(Value::as_str)
            .unwrap_or("operator-authenticated")
    });
    let snooze_secs = req.get("snooze_secs").and_then(Value::as_u64);
    let now_unix = fdai_contracts::digest::now_unix_secs();
    match state.apply_alert_disposition(scope, dedup_key, action, actor, reason, snooze_secs, now_unix) {
        Ok(payload) => json_no_store(StatusCode::OK, payload),
        Err((status, payload)) => json_no_store(status, payload),
    }
}

#[must_use]
pub fn build_rule_outcomes_payload(
    assessments: &BTreeMap<String, SubscriptionDefenseAssessment>,
) -> Value {
    if assessments.is_empty() {
        return json!({
            "measurement_status": "not-measured",
            "evaluated": false,
            "outcomes_by_signature": {},
            "subscription_count": 0
        });
    }

    let mut total_resources: usize = 0;
    let mut fresh_resources: usize = 0;
    let mut abstained_resources: usize = 0;
    let mut clean_subscription_count: usize = 0;
    let mut latest_observed_at_ms: i64 = 0;
    let mut any_stale = false;
    let mut violated_by_sig: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();

    for assessment in assessments.values() {
        total_resources = total_resources.saturating_add(assessment.evaluated_resources);
        if assessment.observed_at_ms > latest_observed_at_ms {
            latest_observed_at_ms = assessment.observed_at_ms;
        }
        if assessment.stale_evidence_abstained {
            any_stale = true;
            abstained_resources = abstained_resources.saturating_add(assessment.evaluated_resources);
            continue;
        }
        fresh_resources = fresh_resources.saturating_add(assessment.evaluated_resources);
        if assessment.attack_paths.is_empty() {
            clean_subscription_count = clean_subscription_count.saturating_add(1);
        }
        for finding in &assessment.attack_paths {
            let entry = violated_by_sig
                .entry(finding.signature_id.clone())
                .or_insert_with(|| (0, Vec::new()));
            entry.0 = entry.0.saturating_add(1);
            if entry.1.len() < 5 {
                let sample = finding
                    .hop_node_ids
                    .last()
                    .cloned()
                    .unwrap_or_else(|| finding.finding_id.clone());
                if !entry.1.contains(&sample) {
                    entry.1.push(sample);
                }
            }
        }
    }

    let mut outcomes_by_signature = fdai_http_runtime::serde_json::Map::new();
    for (sig_id, (violated, samples)) in violated_by_sig {
        outcomes_by_signature.insert(
            sig_id,
            json!({
                "evaluated": true,
                "violated": violated,
                // An assessment names what breaks a rule, not which resources the rule looked at,
                // so the rest of the subscription is not counted as compliant.
                "compliant": 0,
                "abstained": 0,
                "total_evaluated": violated,
                "sample_violated_resources": samples,
                "observed_at_ms": latest_observed_at_ms
            }),
        );
    }

    json!({
        "measurement_status": "measured",
        "evaluated": true,
        "subscription_count": assessments.len(),
        "clean_subscription_count": clean_subscription_count,
        "total_evaluated_resources": total_resources,
        "fresh_evaluated_resources": fresh_resources,
        "abstained_resources": abstained_resources,
        "stale_evidence_abstained": any_stale,
        "observed_at_ms": latest_observed_at_ms,
        "outcomes_by_signature": outcomes_by_signature
    })
}

async fn handle_rule_outcomes(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    json_no_store(StatusCode::OK, build_rule_outcomes_payload(&guard.assessments))
}

async fn handle_hot_causal_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(report): Json<AzureResourceHotCausalReportContract>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    match state.upsert_hot_causal_report(report) {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            json_no_store(
                StatusCode::OK,
                json!({
                    "status": "synced",
                    "read_only_projection": true,
                    "execution_authority": false,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE
                }),
            )
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_hot_causal_overview(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.hot_causal_reports.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "reason": "no HOT x Causality Azure subscription reports synced yet",
                "reports": [],
                "execution_authority": false,
                "self_reward": 0.0,
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
                "requires_hil_approval": true
            }),
        );
    }
    let reports: Vec<&AzureResourceHotCausalReportContract> =
        guard.hot_causal_reports.values().collect();
    let total_predictions: usize = reports.iter().map(|r| r.predictions.len()).sum();
    let total_probes_planned: usize = reports.iter().map(|r| r.probe_plans.len()).sum();
    let total_probe_confirmed: usize = reports.iter().map(|r| r.probe_confirmed_count).sum();
    let total_probe_falsified: usize = reports.iter().map(|r| r.probe_falsified_count).sum();
    let total_pii_exfiltration_findings: usize = reports
        .iter()
        .map(|r| r.pii_exfiltration_findings_count)
        .sum();
    let pii_exfiltration_patterns_total: usize = reports
        .iter()
        .map(|r| r.pii_exfiltration_patterns_total)
        .max()
        .unwrap_or(56);
    let pii_exfiltration_covered_count: usize = reports
        .iter()
        .map(|r| r.pii_exfiltration_covered_count)
        .max()
        .unwrap_or(56);
    let avg_coverage_pct = if reports.is_empty() {
        0.0
    } else {
        reports
            .iter()
            .map(|r| r.predicted_coverage_ratio_pct)
            .sum::<f64>()
            / (reports.len() as f64)
    };
    // Hardened (`AZHC-RT-10`): return compact per-subscription summary to avoid Response Amplification DoS
    let compact_subscriptions: Vec<Value> = reports
        .iter()
        .map(|r| {
            json!({
                "subscription_id": r.subscription_id,
                "as_of_ms": r.as_of_ms,
                "epistemic_empty_status": r.epistemic_empty_status,
                "evaluated_resources_count": r.evaluated_resources_count,
                "predictions_count": r.predictions.len(),
                "probe_plans_count": r.probe_plans.len(),
                "probe_confirmed_count": r.probe_confirmed_count,
                "probe_falsified_count": r.probe_falsified_count,
                "pii_exfiltration_findings_count": r.pii_exfiltration_findings_count,
                "predicted_coverage_ratio_pct": r.predicted_coverage_ratio_pct,
                "rolling_brier_ema": r.rolling_brier_ema,
                "receipt_digest": r.receipt_digest
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "subscription_count": reports.len(),
            "total_predictions": total_predictions,
            "total_probes_planned": total_probes_planned,
            "total_probe_confirmed": total_probe_confirmed,
            "total_probe_falsified": total_probe_falsified,
            "total_pii_exfiltration_findings": total_pii_exfiltration_findings,
            "pii_exfiltration_patterns_total": pii_exfiltration_patterns_total,
            "pii_exfiltration_covered_count": pii_exfiltration_covered_count,
            "average_predicted_coverage_pct": avg_coverage_pct,
            "subscriptions": compact_subscriptions,
            "execution_authority": false,
            "self_reward": 0.0,
            "phenomenal_consciousness_proven": false,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true
        }),
    )
}

async fn handle_hot_causal_subscription_detail(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_sub_id(&subscription_id) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id" }),
        );
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    match guard.hot_causal_reports.get(&subscription_id) {
        Some(report) => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "measured",
                "report": report,
                "execution_authority": false,
                "self_reward": 0.0
            }),
        ),
        None => json_no_store(
            StatusCode::NOT_FOUND,
            json!({
                "measurement_status": "not-measured",
                "error": "hot_causal_report_not_found_for_subscription"
            }),
        ),
    }
}

async fn handle_threat_intel_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Some(rules_arr) = payload.get("rules").and_then(Value::as_array) else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "threat_intel sync payload requires rules array" }),
        );
    };
    if rules_arr.len() > 64 {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "threat_intel dynamic rules exceed max ceiling 64" }),
        );
    }
    let all_have_pattern_id = rules_arr.iter().all(|item| {
        item.get("pattern_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty() && s.len() <= 128)
    });
    if !all_have_pattern_id {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "each threat_intel rule entry must have non-empty pattern_id" }),
        );
    }
    let Ok(mut guard) = state.store.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    let rule_count = rules_arr.len();
    guard.threat_intel_dynamic_rules = Some(payload);
    drop(guard);
    state.persist_checkpoint_if_configured();
    json_no_store(
        StatusCode::OK,
        json!({
            "status": "synced",
            "rule_count": rule_count,
            "read_only_projection": true,
            "autonomy_mode": SHADOW_AUTONOMY_MODE
        }),
    )
}

async fn handle_threat_intel_dynamic_rules(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    match guard.threat_intel_dynamic_rules.as_ref() {
        Some(snapshot) => {
            let rules = snapshot
                .get("rules")
                .cloned()
                .unwrap_or_else(|| json!([]));
            let active_hot_cves = snapshot
                .get("active_hot_cves")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let count = rules.as_array().map_or(0, Vec::len);
            json_no_store(
                StatusCode::OK,
                json!({
                    "measurement_status": "measured",
                    "count": count,
                    "rules": rules,
                    "active_hot_cves": active_hot_cves,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                    "requires_hil_approval": true
                }),
            )
        }
        None => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "reason": "no threat-intel dynamic rules synced yet",
                "count": 0,
                "rules": [],
                "active_hot_cves": {},
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
                "requires_hil_approval": true
            }),
        ),
    }
}

async fn handle_multi_surface_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Some(sub_id) = payload
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_sub_id(s))
    else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid or missing subscription_id" }),
        );
    };
    let Some(cov) = payload.get("multi_surface_coverage").cloned() else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing multi_surface_coverage object" }),
        );
    };
    match state.upsert_multi_surface_coverage(sub_id, cov) {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            json_no_store(
                StatusCode::OK,
                json!({
                    "status": "synced",
                    "subscription_id": sub_id,
                    "read_only_projection": true,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                }),
            )
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_ontology_hot_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Some(sub_id) = payload
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_sub_id(s))
    else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid or missing subscription_id" }),
        );
    };
    let Some(ont_hot) = payload.get("ontology_causal_hot").cloned() else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing ontology_causal_hot object" }),
        );
    };
    match state.upsert_ontology_causal_hot(sub_id, ont_hot) {
        Ok(()) => {
            state.persist_checkpoint_if_configured();
            json_no_store(
                StatusCode::OK,
                json!({
                    "status": "synced",
                    "subscription_id": sub_id,
                    "read_only_projection": true,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                }),
            )
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

pub fn build_subscription_shield_projection_routes(
    state: SubscriptionShieldProjectionState,
) -> Router {
    Router::new()
        .route(
            "/api/v1/operator/security/subscription-shield/overview",
            get(handle_overview),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/subscriptions/{subscription_id}",
            get(handle_subscription_detail),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/choke-points",
            get(handle_choke_points),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/inbox-alerts",
            get(handle_inbox_alerts),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/inbox-alerts/action",
            post(handle_inbox_alert_action),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/rule-outcomes",
            get(handle_rule_outcomes),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/hot-causal",
            get(handle_hot_causal_overview),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/hot-causal/{subscription_id}",
            get(handle_hot_causal_subscription_detail),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/hot-causal/sync",
            post(handle_hot_causal_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/sync",
            post(handle_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/multi-surface/sync",
            post(handle_multi_surface_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/ontology-hot/sync",
            post(handle_ontology_hot_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/threat-intel/sync",
            post(handle_threat_intel_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules",
            get(handle_threat_intel_dynamic_rules),
        )
        .layer(DefaultBodyLimit::max(MAX_PROJECTION_BODY_BYTES))
        .with_state(state)
}

#[cfg(test)]
#[path = "subscription_shield_projection_tests.rs"]
mod tests;
