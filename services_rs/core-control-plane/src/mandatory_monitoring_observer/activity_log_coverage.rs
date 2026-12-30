// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1
//! Which subscriptions send their Activity Log to a workspace that FDAI reads: the weekly check of
//! all, and the recheck of those that were not covered.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;
use std::time::Duration;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    ActivityLogCoverageReport, ActivityLogCoverageState, ActivityLogSubscriptionCoverage,
};
use fdai_http_runtime::serde_json::Value;
use futures_util::stream::{self, StreamExt as _};
use tokio::time::Instant;

use super::collectors::{
    classify_activity_log_coverage, subscription_diagnostic_settings_path, workspace_customer_id_map,
    ARG_LOG_ANALYTICS_WORKSPACES_KQL, COVERAGE_ARM_CONCURRENCY, LA_AZURE_ACTIVITY_PROBE_KQL,
    MAX_COVERAGE_SUBSCRIPTIONS,
};
use super::lanes::{bounded, sanitize_error, LaneRun};
use super::persistence::ACTIVITY_LOG_COVERAGE_BLOB_KEY;
use super::telemetry_source::MandatoryTelemetrySource;
use super::{current_unix_ms, CoverageStateBlob, MandatoryMonitoringObserverState};

/// Source key of the `AzureActivity` readability probe.
pub const LA_SOURCE_ACTIVITY_PROBE: &str = "la_azure_activity_probe";
/// Time for reading the routing again of subscriptions that were not covered.
const COVERAGE_RECHECK_BUDGET: Duration = Duration::from_secs(120);

/// Stable digest of the non-covered subscription set (`None` when fully covered).
#[must_use]
pub fn coverage_gap_digest(report: &ActivityLogCoverageReport) -> Option<String> {
    let mut lines: Vec<String> = report
        .non_covered()
        .map(|s| {
            format!(
                "{}|{}|{}",
                s.subscription_id.trim().to_ascii_lowercase(),
                s.state.as_str(),
                s.detail
            )
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    lines.sort();
    lines.dedup();
    let hash = fdai_http_runtime::ring::digest::digest(
        &fdai_http_runtime::ring::digest::SHA256,
        lines.join("\n").as_bytes(),
    );
    let mut hex = String::with_capacity(64);
    for b in hash.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Some(hex)
}

impl MandatoryMonitoringObserverState {
    /// Weekly coverage check: workspace readability probe + ARG workspace map + bounded ARM
    /// diagnostic-settings reads, classified per subscription (`covered` / `unreadable` /
    /// `unrouted`). Stores, persists, and alerts (Console-only) when the non-covered set changes.
    pub(crate) async fn run_activity_log_coverage(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        subs: &[String],
        now_ms: i64,
    ) -> Option<ActivityLogCoverageReport> {
        self.check_activity_log_coverage(src, run, subs, subs, Vec::new(), now_ms).await
    }

    /// Reads the routing again of every subscription that was not covered or is new, so a corrected
    /// setting counts within one baseline interval and not at the next weekly check. Covered
    /// subscriptions cost nothing here.
    pub(crate) async fn recheck_activity_log_gaps(&self, src: &dyn MandatoryTelemetrySource, now_ms: i64) {
        let subs = self.monitored_subscriptions(current_unix_ms()).await;
        let mut keep = self.coverage.read().await.report.clone().map(|r| r.subscriptions).unwrap_or_default();
        keep.retain(|s| subs.iter().any(|id| id.trim().eq_ignore_ascii_case(&s.subscription_id)));
        let due: Vec<String> = subs
            .iter()
            .filter(|id| {
                !keep.iter().any(|s| {
                    s.state == ActivityLogCoverageState::Covered && id.trim().eq_ignore_ascii_case(&s.subscription_id)
                })
            })
            .cloned()
            .collect();
        if due.is_empty() {
            return;
        }
        let mut run = LaneRun::new(COVERAGE_RECHECK_BUDGET, Duration::from_secs(self.collection.source_call_timeout_secs.clamp(5, 120)));
        self.check_activity_log_coverage(src, &mut run, &subs, &due, keep, now_ms).await;
    }

    /// Reads the settings of `targets` and joins the answers with `keep`, the entries known before.
    async fn check_activity_log_coverage(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        subs: &[String],
        targets: &[String],
        keep: Vec<ActivityLogSubscriptionCoverage>,
        now_ms: i64,
    ) -> Option<ActivityLogCoverageReport> {
        let workspaces = self.effective_workspace_ids().await;
        let configured: BTreeSet<String> = workspaces.iter().map(|w| w.to_ascii_lowercase()).collect();
        let mut readable: BTreeSet<String> = BTreeSet::new();
        if workspaces.is_empty() {
            run.need("workspace_id");
        } else if self
            .la_multi(run, src, &workspaces, LA_SOURCE_ACTIVITY_PROBE, LA_AZURE_ACTIVITY_PROBE_KQL, "PT1H")
            .await
            .is_some()
        {
            let failed: BTreeSet<String> = self
                .workspace_failures
                .read()
                .await
                .get(LA_SOURCE_ACTIVITY_PROBE)
                .map(|f| f.keys().map(|w| w.to_ascii_lowercase()).collect())
                .unwrap_or_default();
            readable = configured.difference(&failed).cloned().collect();
        }
        let customer_ids = run
            .call(
                "arg_log_analytics_workspaces",
                src.query_resource_graph(subs, ARG_LOG_ANALYTICS_WORKSPACES_KQL),
            )
            .await
            .map(|rows| workspace_customer_id_map(&rows))
            .unwrap_or_default();

        let per_call = run.per_call;
        let deadline = run.deadline;
        let targets: Vec<String> = targets.iter().take(MAX_COVERAGE_SUBSCRIPTIONS).cloned().collect();
        let results: Vec<(String, Result<Value, String>)> = stream::iter(targets)
            .map(|sub| async move {
                if Instant::now() >= deadline {
                    return (sub, Err(String::from("lane_deadline_exceeded")));
                }
                let r = match subscription_diagnostic_settings_path(&sub) {
                    Some(path) => bounded(per_call, src.arm_get(&path)).await,
                    None => Err(String::from("invalid_subscription_id")),
                };
                (sub, r)
            })
            .buffered(COVERAGE_ARM_CONCURRENCY)
            .collect()
            .await;
        let checked = results.len();
        let mut entries = keep;
        let mut diag_errors = 0_usize;
        for (sub, r) in results {
            if let Err(e) = &r {
                diag_errors += 1;
                run.errors
                    .insert(String::from("arm_diagnostic_settings"), sanitize_error(e));
                // A recheck that got no answer keeps what is known, so one slow read raises no alert.
                if entries.iter().any(|s| s.subscription_id.eq_ignore_ascii_case(&sub)) {
                    continue;
                }
            }
            entries.retain(|s| !s.subscription_id.eq_ignore_ascii_case(&sub));
            let diag = r.as_ref().map_err(String::as_str);
            entries.push(classify_activity_log_coverage(&sub, diag, &customer_ids, &configured, &readable));
        }
        entries.sort_by(|a, b| a.subscription_id.cmp(&b.subscription_id));
        if diag_errors < checked {
            run.ok.insert(String::from("arm_diagnostic_settings"));
        }
        let report = ActivityLogCoverageReport {
            evaluated_at_ms: now_ms,
            subscriptions: entries,
        };
        self.store_activity_log_coverage(report.clone(), now_ms).await;
        Some(report)
    }

    /// Stores + persists the coverage snapshot; dispatches ONE Console-only (`Medium`) alert when
    /// the non-covered set changes (idempotent across restarts via the persisted digest).
    pub(crate) async fn store_activity_log_coverage(&self, report: ActivityLogCoverageReport, now_ms: i64) {
        // Store the routing facts as they are, but alert only on what nobody can read: a
        // subscription read directly from ARM is not a gap.
        let gaps = self.effective_coverage(Some(report.clone()), now_ms).await.unwrap_or_else(|| report.clone());
        let digest = coverage_gap_digest(&gaps);
        let previous = self.coverage.read().await.alerted_digest.clone();
        // Gaps that were reported before and are partly closed now are progress, not news.
        let before = match self.coverage.read().await.report.clone() {
            Some(r) => self.effective_coverage(Some(r), now_ms).await,
            None => None,
        };
        let only_fewer = before.is_some_and(|b| {
            previous.is_some()
                && coverage_gap_digest(&b) == previous
                && gaps.non_covered().all(|g| b.non_covered().any(|o| o == g))
        });
        let should_alert = digest.is_some() && digest != previous && !only_fewer;
        // The gap counts as reported only when the Console has the alert; otherwise the next check
        // reports it again.
        let alerted_digest = match &digest {
            Some(hex) if should_alert && !self.dispatch_coverage_alert(&gaps, hex).await => previous,
            _ => digest.clone(),
        };
        let blob = CoverageStateBlob { report: Some(report), alerted_digest };
        *self.coverage.write().await = blob.clone();
        if let Ok(v) = fdai_http_runtime::serde_json::to_value(&blob) {
            self.save_blob(ACTIVITY_LOG_COVERAGE_BLOB_KEY, &v, now_ms).await;
        }
    }

    async fn dispatch_coverage_alert(&self, report: &ActivityLogCoverageReport, digest_hex: &str) -> bool {
        use crate::operational_alert_dispatcher::{dispatch_security_alert, AlertSeverity, OperationalAlertEvent};
        let unreadable = report.count(ActivityLogCoverageState::Unreadable);
        let unrouted = report.count(ActivityLogCoverageState::Unrouted);
        let subs: Vec<&str> = report
            .non_covered()
            .take(10)
            .map(|s| s.subscription_id.as_str())
            .collect();
        let event = OperationalAlertEvent {
            source: String::from("mandatory_monitoring_observer"),
            alert_kind: String::from("fdai.mon.activity_log_coverage_gap"),
            // Medium = Console only (never paged / webhooked): a coverage gap is an
            // operational configuration issue, not a security violation.
            severity: AlertSeverity::Medium,
            subscription_id: String::new(),
            resource_id: String::from("mandatory-monitoring/activity-log-coverage"),
            title: format!(
                "Activity Log coverage gap: {unreadable} unreadable, {unrouted} unrouted subscription(s)"
            ),
            summary: format!(
                "Activity Log 수집 범위 공백: 읽을 수 없는 작업 영역 {unreadable}개 구독, Log Analytics 미전송 {unrouted}개 구독 [{}]",
                subs.join(", ")
            ),
            recommended_guard: Some(String::from(
                "Grant Log Analytics Reader on the destination workspace and add it to FDAI_MANDATORY_WORKSPACE_IDS, or add a subscription diagnostic setting to an existing central workspace.",
            )),
            evidence_digest: format!("sha256:{digest_hex}"),
            observed_at: fdai_http_runtime::format_utc_rfc3339_now(),
        };
        let mut pg_client = self.persistence.checkout_client().await;
        let stored = dispatch_security_alert(pg_client.as_mut(), event, "").await.is_ok();
        let mut m = self.lane_metrics.write().await;
        m.activity_log_coverage_alerts_emitted = m.activity_log_coverage_alerts_emitted.saturating_add(1);
        stored
    }
}
