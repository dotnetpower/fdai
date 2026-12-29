//! Fast-lane wiring for direct Activity Log reads: which subscriptions to read, how the result
//! changes coverage, and which control results are still current for readiness.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock, PoisonError};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    ActivityLogCoverageReport, ActivityLogCoverageState, ActivityLogDirectReadStatus,
    ActivityLogSubscriptionCoverage, MandatoryArmEvent, MandatoryEvaluationStatus,
    MandatoryMonitoringReport, AZURE_ACTIVITY_DEPENDENT_CONTROLS, REQ_READ_FROM_RESOURCE,
};

use crate::azure_inventory_observer::parse_saved_azure_scope_specs;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::Value;
use futures_util::stream::{self, StreamExt as _};

use super::activity_log_direct::{DirectActivityRead, DirectReadState, DirectReadTarget};
use super::collectors::MAX_COVERAGE_SUBSCRIPTIONS;
use super::lanes::{bounded, LaneRun, ARM_CONCURRENCY};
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
    read_at_ms: i64,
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
            (Some(_), _) => {}
            (None, state) => {
                let (state, detail) = match state {
                    DirectReadState::Complete => (ActivityLogCoverageState::CoveredDirect, ""),
                    DirectReadState::Scoped => (ActivityLogCoverageState::Unreadable, "resource_group_scope_only"),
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

    pub(crate) async fn record_direct_read(&self, read: &DirectActivityRead, now_ms: i64) {
        remember_judged_subscriptions(&read.subscriptions, current_unix_ms());
        let mut guard = self.activity_log_direct.write().await;
        let prev_success = guard.as_ref().and_then(|r| r.status.last_success_ms);
        *guard = Some(DirectReadRecord {
            status: ActivityLogDirectReadStatus {
                subscriptions_total: read.subscriptions.len(),
                subscriptions_ok: read.complete_count(),
                // The next window starts from here, so one unread subscription keeps the old value.
                last_success_ms: if read.all_complete() { Some(now_ms) } else { prev_success },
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
static JUDGING_SINCE_MS: OnceLock<i64> = OnceLock::new();

fn remember_judged_subscriptions(read: &BTreeMap<String, DirectReadState>, wall_ms: i64) {
    let mut judged = JUDGED_SUBSCRIPTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    for (sub, state) in read {
        if matches!(state, DirectReadState::Complete | DirectReadState::Scoped) {
            judged.insert(sub.trim().to_ascii_lowercase(), wall_ms);
        }
    }
}

/// Starts the grace period; called when the lanes of this process start.
pub(crate) fn start_judging_activity(wall_ms: i64) {
    let _ = JUDGING_SINCE_MS.set(wall_ms);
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
    is_judged_at(judged_at, JUDGING_SINCE_MS.get().copied(), current_unix_ms())
}

fn is_judged_at(judged_at_ms: Option<i64>, since_ms: Option<i64>, now_ms: i64) -> bool {
    match judged_at_ms {
        Some(at) => now_ms.saturating_sub(at) <= JUDGED_MAX_AGE_MS,
        None => since_ms.is_some_and(|since| now_ms.saturating_sub(since) <= JUDGED_START_GRACE_MS),
    }
}

/// `true` when the event carries any value of the request, so a rule could judge it.
pub(crate) fn has_request_details(ev: &MandatoryArmEvent) -> bool {
    !ev.request_scalars.is_empty()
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

const AI_ACCOUNT_WRITE: &str = "microsoft.cognitiveservices/accounts/write";
const AI_DEPLOYMENT_WRITE: &str = "microsoft.cognitiveservices/accounts/deployments/write";
const AI_API_VERSION: &str = "2023-05-01";
/// Resources read per cycle; what is left stays unjudged and is retried while the event is recent.
const MAX_AI_SETTING_READS: usize = 20;

/// Azure records AI account and model deployment writes without a request body.
fn needs_ai_settings(ev: &MandatoryArmEvent) -> bool {
    let op = ev.operation.trim();
    let succeeded = ["success", "succeeded"].iter().any(|s| ev.status.trim().eq_ignore_ascii_case(s));
    succeeded
        && !has_request_details(ev)
        && (op.eq_ignore_ascii_case(AI_ACCOUNT_WRITE) || op.eq_ignore_ascii_case(AI_DEPLOYMENT_WRITE))
}

fn apply_ai_settings(ev: &mut MandatoryArmEvent, resource: &Value) {
    let text = |pointer: &str| resource.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim().to_string();
    if ev.operation.trim().eq_ignore_ascii_case(AI_ACCOUNT_WRITE) {
        ev.location = text("/location");
    } else {
        ev.deployment_model = text("/properties/model/name");
        ev.deployment_sku = text("/sku/name");
        ev.deployment_capacity = resource.pointer("/sku/capacity").and_then(Value::as_u64);
    }
    if has_request_details(ev) {
        ev.request_scalars.insert(String::from(REQ_READ_FROM_RESOURCE), String::from("true"));
    }
}

impl MandatoryMonitoringObserverState {
    /// Reads the current region, model, and capacity from the written AI resource itself. A failed
    /// read leaves the event unchanged, so its rule abstains.
    pub(crate) async fn read_missing_ai_settings(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &LaneRun,
        events: &mut [MandatoryArmEvent],
    ) {
        if !events.iter().any(needs_ai_settings) {
            return;
        }
        let judged: BTreeSet<_> = self
            .rolling_arm_events
            .read()
            .await
            .iter()
            .filter(|ev| has_request_details(ev))
            .map(arm_event_key)
            .collect();
        let ids: BTreeSet<String> = events
            .iter()
            .filter(|ev| needs_ai_settings(ev) && !judged.contains(&arm_event_key(ev)))
            .map(|ev| ev.resource_id.trim().trim_end_matches('/').to_ascii_lowercase())
            .filter(|id| id.starts_with("/subscriptions/"))
            .take(MAX_AI_SETTING_READS)
            .collect();
        let per_call = run.per_call;
        let read: BTreeMap<String, Value> = stream::iter(ids)
            .map(|id| async move {
                let path = format!("{id}?api-version={AI_API_VERSION}");
                let answer = bounded(per_call, src.arm_get(&path)).await;
                answer.ok().map(|resource| (id, resource))
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .filter_map(|r| async move { r })
            .collect()
            .await;
        for ev in events.iter_mut().filter(|ev| needs_ai_settings(ev)) {
            if let Some(resource) = read.get(&ev.resource_id.trim().trim_end_matches('/').to_ascii_lowercase()) {
                apply_ai_settings(ev, resource);
            }
        }
    }
}
