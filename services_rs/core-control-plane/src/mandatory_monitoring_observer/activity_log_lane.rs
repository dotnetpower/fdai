// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Fast-lane wiring for direct Activity Log reads: which subscriptions to read, how the result
//! changes coverage, and which control results are still current for readiness.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{atomic::{AtomicI64, Ordering}, Mutex, PoisonError};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    REQ_INSTALLER_APP_ID, REQ_INSTALLER_RESOURCE, REQ_REPLACED_BEFORE_READ,
    ActivityLogCoverageReport, ActivityLogCoverageState, ActivityLogDirectReadStatus,
    ActivityLogSubscriptionCoverage, MandatoryArmEvent, MandatoryEvaluationStatus,
    MandatoryMonitoringReport, AZURE_ACTIVITY_DEPENDENT_CONTROLS,
};

use crate::azure_inventory_observer::parse_saved_azure_scope_specs;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};

use super::activity_log_direct::{DirectActivityRead, DirectReadState, DirectReadTarget};
use super::collectors::{s, LA_AZURE_ACTIVITY_SUBSCRIPTIONS_KQL, MAX_COVERAGE_SUBSCRIPTIONS};
use super::lanes::LaneRun;
use super::telemetry_source::MandatoryTelemetrySource;
use super::{arm_event_key, current_unix_ms, MandatoryMonitoringObserverState};

const SCOPE_TTL_MS: i64 = 5 * 60 * 1_000;
const SAVED_SCOPE_SQL: &str =
    "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1";

/// One saved subscription with its optional resource-group narrowing.
pub(crate) type SavedScope = (String, Option<Vec<String>>);

/// Outcome of the latest direct read. `read_at_ms` is wall-clock time, used only for staleness.
#[derive(Clone, Debug, Default)]
pub(crate) struct DirectReadRecord {
    pub status: ActivityLogDirectReadStatus,
    pub subscriptions: BTreeMap<String, DirectReadState>,
    pub(super) read_at_ms: i64,
}

/// `Err` means "unknown", which is not the same as an empty scope.
async fn load_saved_scopes(pg: &PgConnectionConfig) -> Result<Vec<SavedScope>, String> {
    let q = PgWireClient::query_once(pg, SAVED_SCOPE_SQL).await.map_err(|_| String::from("saved_scope_unavailable"))?;
    let raw = q.rows.first().and_then(|r| r.first()).and_then(|v| v.as_deref()).unwrap_or("");
    Ok(parse_saved_azure_scope_specs(raw)
        .into_iter()
        .map(|s| (s.subscription_id, s.resource_groups))
        .collect())
}

/// Last result per control with the time it was produced.
pub(crate) type ControlResults = BTreeMap<String, (MandatoryEvaluationStatus, i64)>;

/// Merges environment subscriptions with the scope saved in Settings. A resource-group scope keeps
/// its narrowing; a subscription named by both keeps the narrower one.
#[must_use]
pub(crate) fn merge_scopes(
    configured: &[String],
    saved: &[SavedScope],
    env_groups: impl Fn(&str) -> Result<Option<Vec<String>>, String>,
) -> Vec<DirectReadTarget> {
    let mut out: Vec<DirectReadTarget> = Vec::new();
    let names = configured.iter().chain(saved.iter().map(|(s, _)| s));
    for sub in names {
        let id = sub.trim().to_ascii_lowercase();
        if id.is_empty() || out.iter().any(|t| t.subscription_id == id) {
            continue;
        }
        let saved_groups = saved
            .iter()
            .find(|(s, _)| s.trim().eq_ignore_ascii_case(&id))
            .and_then(|(_, g)| g.clone())
            .filter(|g| !g.is_empty());
        let resource_groups = match env_groups(&id) {
            Ok(Some(g)) => Some(g),
            Ok(None) => saved_groups,
            // An unusable restriction must not widen to the whole subscription.
            Err(_) => Some(vec![String::from("invalid scope")]),
        };
        out.push(DirectReadTarget { subscription_id: id, resource_groups });
    }
    out.truncate(MAX_COVERAGE_SUBSCRIPTIONS);
    out
}

/// Applies one direct read to the routing coverage. Reading a subscription completely covers it no
/// matter where its log is routed; a subscription known to nobody is never assumed covered.
#[must_use]
pub(crate) fn overlay_direct_coverage(
    stored: Option<&ActivityLogCoverageReport>,
    read: &BTreeMap<String, DirectReadState>,
    now_ms: i64,
) -> Option<ActivityLogCoverageReport> {
    if read.is_empty() {
        return stored.cloned();
    }
    let mut out = stored.cloned().unwrap_or(ActivityLogCoverageReport {
        evaluated_at_ms: now_ms,
        subscriptions: Vec::new(),
    });
    for (sub, state) in read {
        let known = out.subscriptions.iter_mut().find(|s| s.subscription_id.eq_ignore_ascii_case(sub));
        match (known, state) {
            (Some(entry), DirectReadState::Complete) => {
                if entry.state != ActivityLogCoverageState::Covered {
                    entry.state = ActivityLogCoverageState::CoveredDirect;
                    entry.detail.clear();
                }
            }
            (Some(entry), DirectReadState::Routed) => {
                entry.state = ActivityLogCoverageState::Covered;
                entry.detail.clear();
            }
            (Some(entry), DirectReadState::Scoped) if entry.state != ActivityLogCoverageState::Covered => {
                entry.state = ActivityLogCoverageState::ScopedDirect;
                entry.detail = String::from("resource_group_scope_only");
            }
            (Some(_), _) => {}
            (None, state) => {
                let (state, detail) = match state {
                    DirectReadState::Complete => (ActivityLogCoverageState::CoveredDirect, ""),
                    DirectReadState::Routed => (ActivityLogCoverageState::Covered, ""),
                    DirectReadState::Scoped => (ActivityLogCoverageState::ScopedDirect, "resource_group_scope_only"),
                    DirectReadState::Truncated => (ActivityLogCoverageState::Unreadable, "page_limit_reached"),
                    DirectReadState::Failed(_) => (ActivityLogCoverageState::Unreadable, "direct_read_failed"),
                };
                out.subscriptions.push(ActivityLogSubscriptionCoverage {
                    subscription_id: sub.clone(),
                    state,
                    workspace_resource_ids: Vec::new(),
                    detail: String::from(detail),
                });
            }
        }
    }
    Some(out)
}

/// The same event can come from ARM and from Log Analytics; counting it twice would fake repetition.
pub(crate) fn dedupe_arm_events(events: &mut Vec<MandatoryArmEvent>) {
    let mut seen = BTreeSet::new();
    events.retain(|e| seen.insert(arm_event_key(e)));
}

impl MandatoryMonitoringObserverState {
    /// Every subscription in the monitored scope: environment plus Settings > monitoring scope.
    pub(crate) async fn monitored_scopes(&self, now_ms: i64) -> Vec<DirectReadTarget> {
        let cached = self.saved_scopes.read().await.clone();
        let saved = match self.persistence.pg_config() {
            Some(pg) if cached.0 == 0 || now_ms.saturating_sub(cached.0) >= SCOPE_TTL_MS => {
                match load_saved_scopes(pg).await {
                    Ok(saved) => {
                        *self.saved_scopes.write().await = (now_ms, saved.clone());
                        saved
                    }
                    // Keep the last known scope: a database blip must not shrink monitoring.
                    Err(_) => cached.1,
                }
            }
            _ => cached.1,
        };
        merge_scopes(
            &self.collection.subscriptions,
            &saved,
            crate::azure_log_observer::parse_authorized_rg_scopes_for_subscription,
        )
    }

    /// Subscriptions the subscription-wide lanes may query: the environment list plus saved
    /// whole-subscription scopes. Saved resource-group scopes are read only where narrowing works.
    pub(crate) async fn monitored_subscriptions(&self, now_ms: i64) -> Vec<String> {
        let mut out = self.collection.subscriptions.clone();
        for t in self.monitored_scopes(now_ms).await {
            if t.resource_groups.is_none() && !out.iter().any(|s| s.eq_ignore_ascii_case(&t.subscription_id)) {
                out.push(t.subscription_id);
            }
        }
        out
    }

    /// Finds the subscriptions that were read for some resource groups only, while the workspace
    /// receives their whole log.
    pub(crate) async fn mark_routed(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun, read: &mut DirectActivityRead) {
        if !read.subscriptions.values().any(|s| *s == DirectReadState::Scoped) {
            return;
        }
        let workspaces = self.effective_workspace_ids().await;
        if workspaces.is_empty() {
            return;
        }
        let rows = self
            .la_multi(run, src, &workspaces, "la_azure_activity_subscriptions", LA_AZURE_ACTIVITY_SUBSCRIPTIONS_KQL, "P1D")
            .await
            .unwrap_or_default();
        for id in rows.iter().map(|r| s(r, "SubscriptionId").to_ascii_lowercase()) {
            if let Some(state) = read.subscriptions.get_mut(&id).filter(|s| **s == DirectReadState::Scoped) {
                *state = DirectReadState::Routed;
            }
        }
    }

    pub(crate) async fn record_direct_read(&self, read: &DirectActivityRead, now_ms: i64) {
        remember_judged_subscriptions(&read.subscriptions, current_unix_ms());
        let count = |wanted: DirectReadState| read.subscriptions.values().filter(|s| **s == wanted).count();
        let ok = read.complete_count() + count(DirectReadState::Routed);
        let mut guard = self.activity_log_direct.write().await;
        let prev_success = guard.as_ref().and_then(|r| r.status.last_success_ms);
        *guard = Some(DirectReadRecord {
            status: ActivityLogDirectReadStatus {
                subscriptions_total: read.subscriptions.len(),
                subscriptions_ok: ok,
                subscriptions_scoped: count(DirectReadState::Scoped),
                last_success_ms: if read.all_read() { Some(now_ms) } else { prev_success },
                last_error: read.first_error(),
            },
            subscriptions: read.subscriptions.clone(),
            read_at_ms: current_unix_ms(),
        });
    }

    /// The latest direct read, unless it is too old to describe the current state.
    pub(crate) async fn current_direct_read(&self) -> Option<DirectReadRecord> {
        let max_age = i64::try_from(self.config.fast_lane_interval_secs.saturating_mul(3_000)).unwrap_or(i64::MAX);
        let record = self.activity_log_direct.read().await.clone()?;
        (current_unix_ms().saturating_sub(record.read_at_ms) <= max_age).then_some(record)
    }

    /// Routing coverage from the weekly lane combined with the latest direct read.
    pub(crate) async fn effective_coverage(
        &self,
        stored: Option<ActivityLogCoverageReport>,
        now_ms: i64,
    ) -> Option<ActivityLogCoverageReport> {
        match self.current_direct_read().await {
            Some(r) => overlay_direct_coverage(stored.as_ref(), &r.subscriptions, now_ms),
            None => stored,
        }
    }

    /// Remembers each control's own result: every lane evaluates only what it collected, so a lane
    /// without Activity Log evidence must not erase what the fast lane just established.
    pub(crate) async fn remember_control_results(&self, report: &MandatoryMonitoringReport) {
        let now_ms = current_unix_ms();
        let mut results = self.control_results.write().await;
        for (id, status) in &report.control_statuses {
            if *status != MandatoryEvaluationStatus::Unobserved {
                results.insert(id.clone(), (*status, now_ms));
            }
        }
    }

    /// The last report with every control's latest result that is still current (two intervals of
    /// the lane that produces it). Older results fall back to `Unobserved`.
    pub(crate) async fn current_report(&self) -> Option<MandatoryMonitoringReport> {
        let now_ms = current_unix_ms();
        let mut report = self.last_report.read().await.clone()?;
        let results = self.control_results.read().await;
        for (id, status) in &mut report.control_statuses {
            let lane_secs = if AZURE_ACTIVITY_DEPENDENT_CONTROLS.contains(&id.as_str()) {
                self.config.fast_lane_interval_secs
            } else if id == "fdai.mon.pq-03" {
                self.config.weekly_drift_interval_secs.max(self.collection.kudu_interval_secs)
            } else {
                self.config.baseline_lane_interval_secs
            };
            let max_age = i64::try_from(lane_secs.saturating_mul(2_000)).unwrap_or(i64::MAX);
            *status = results
                .get(id)
                .filter(|(_, at)| now_ms.saturating_sub(*at) <= max_age)
                .map_or(MandatoryEvaluationStatus::Unobserved, |(s, _)| *s);
        }
        report.unobserved_count = report
            .control_statuses
            .values()
            .filter(|&&s| s == MandatoryEvaluationStatus::Unobserved)
            .count();
        Some(report)
    }
}

#[cfg(test)]
#[path = "activity_log_lane_tests.rs"]
mod tests;

/// A read this recent covers every event the log observer still sees (it looks back 30 minutes).
const JUDGED_MAX_AGE_MS: i64 = 20 * 60 * 1_000;
/// After a start the first direct read needs a moment. The log observer sees the same events again later.
const JUDGED_START_GRACE_MS: i64 = 10 * 60 * 1_000;

/// Subscription -> wall-clock time of the last direct read whose events the controls judged.
static JUDGED_SUBSCRIPTIONS: Mutex<BTreeMap<String, i64>> = Mutex::new(BTreeMap::new());
/// Zero while the controls do not judge the Activity Log.
static JUDGING_SINCE_MS: AtomicI64 = AtomicI64::new(0);

fn remember_judged_subscriptions(read: &BTreeMap<String, DirectReadState>, wall_ms: i64) {
    let mut judged = JUDGED_SUBSCRIPTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    for (sub, state) in read {
        if matches!(state, DirectReadState::Complete | DirectReadState::Scoped | DirectReadState::Routed) {
            judged.insert(sub.trim().to_ascii_lowercase(), wall_ms);
        }
    }
}

/// Starts the grace period. Called when the process starts, and again when the lanes start, because the
/// saved state can take a while to read.
pub(crate) fn start_judging_activity(wall_ms: i64) {
    JUDGING_SINCE_MS.store(wall_ms, Ordering::Relaxed);
}

/// `true` while the mandatory controls judge the Activity Log of `subscription_id`. When their reads
/// stop, the answer turns `false` and the operation signatures raise alerts again.
#[must_use]
pub(crate) fn controls_judge_subscription(subscription_id: &str) -> bool {
    let judged_at = JUDGED_SUBSCRIPTIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&subscription_id.trim().to_ascii_lowercase())
        .copied();
    let since = Some(JUDGING_SINCE_MS.load(Ordering::Relaxed)).filter(|&at| at > 0);
    is_judged_at(judged_at, since, current_unix_ms())
}

fn is_judged_at(judged_at_ms: Option<i64>, since_ms: Option<i64>, now_ms: i64) -> bool {
    match judged_at_ms {
        Some(at) => now_ms.saturating_sub(at) <= JUDGED_MAX_AGE_MS,
        None => since_ms.is_some_and(|since| now_ms.saturating_sub(since) <= JUDGED_START_GRACE_MS),
    }
}

/// `true` when the event carries any value of the request, so a rule could judge it.
pub(crate) fn has_request_details(ev: &MandatoryArmEvent) -> bool {
    // Neither says what was set. The installer is the whole answer only for an extension.
    let is_no_detail = |key: &str| {
        key == REQ_REPLACED_BEFORE_READ
            || (matches!(key, REQ_INSTALLER_APP_ID | REQ_INSTALLER_RESOURCE)
                && !ev.operation.to_ascii_lowercase().contains("/extensions/"))
    };
    ev.request_scalars.keys().any(|key| !is_no_detail(key))
        || [
            &ev.location,
            &ev.role_definition,
            &ev.pricing_tier,
            &ev.deployment_model,
            &ev.deployment_sku,
            &ev.nsg_source_prefix,
            &ev.nsg_access,
            &ev.sql_fw_start_ip,
            &ev.public_network_access,
            &ev.network_acl_default_action,
        ]
        .iter()
        .any(|v| !v.trim().is_empty())
        || !ev.nsg_source_prefixes.is_empty()
        || ev.deployment_capacity.is_some()
        || ev.allow_basic_auth.is_some()
        || ev.allow_shared_key_access.is_some()
        || ev.is_enabled_after.is_some()
}
