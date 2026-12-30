// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Activity Log multi-workspace coverage overlay (read-in-place, never copy).
//!
//! Customers route subscription Activity Logs to several existing Log Analytics workspaces. The
//! live collector reads them in place; any subscription whose Activity Log does not land in a
//! workspace FDAI can read is a coverage gap. A gap must never look `Compliant`: the evaluation
//! report gains ONE abstained carrier finding per non-covered subscription (never one per
//! control) and readiness marks the Activity Log dependent controls `ActiveWithCaveats`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{
    MandatoryControlFinding, MandatoryEvaluationStatus, MandatoryMonitoringReport,
    MandatoryPriority,
};

/// Readiness advisory code raised when any configured subscription is not covered.
pub const ACTIVITY_LOG_COVERAGE_GAP_ADVISORY: &str = "activity_log_coverage_gap";
/// Readiness advisory category for telemetry coverage gaps.
pub const TELEMETRY_COVERAGE_CATEGORY: &str = "telemetry_coverage";
/// Abstain reason: the subscription routes Activity Log to a workspace FDAI cannot read.
pub const ABSTAIN_ACTIVITY_LOG_WORKSPACE_UNREADABLE: &str = "activity_log_workspace_unreadable";
/// Abstain reason: the subscription has no Log Analytics Activity Log destination.
pub const ABSTAIN_ACTIVITY_LOG_NOT_ROUTED: &str = "activity_log_not_routed";
/// Abstain reason: only the operations of the chosen resource groups are seen.
pub const ABSTAIN_ACTIVITY_LOG_SCOPED: &str = "activity_log_resource_groups_only";
/// Abstain reason: a Log Analytics query hit its row cap, so absence of findings is unproven.
pub const ABSTAIN_LA_RESULT_TRUNCATED: &str = "la_result_truncated";
/// Actor recorded on coverage carrier findings (exempt from current-batch ARM filtering).
pub const ACTIVITY_LOG_COVERAGE_ACTOR: &str = "activity-log-coverage-monitor";
/// Control carrying the single per-subscription coverage abstention.
pub const ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL: &str = "fdai.mon.al-01";
/// Controls whose evidence depends on subscription Activity Log coverage.
pub const ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS: &[&str] = &[
    "fdai.mon.al-01",
    "fdai.mon.al-02",
    "fdai.mon.al-03",
    "fdai.mon.al-04",
    "fdai.mon.al-05",
    "fdai.mon.al-06",
    "fdai.mon.al-07",
    "fdai.mon.al-08",
    "fdai.mon.al-09",
    "fdai.mon.al-10",
    "fdai.mon.al-11",
    "fdai.mon.al-12",
    "fdai.mon.al-13",
    "fdai.mon.al-14",
    "fdai.mon.al-15",
    "fdai.mon.al-16",
    "fdai.mon.al-17",
    "fdai.mon.al-18",
    "fdai.mon.al-19",
    "fdai.mon.al-20",
    "fdai.mon.al-21",
    "fdai.mon.al-22",
    "fdai.mon.al-23",
    "fdai.mon.al-24",
    "fdai.mon.al-25",
    "fdai.mon.al-26",
    "fdai.mon.al-27",
    "fdai.mon.al-28",
    "fdai.mon.al-29",
    "fdai.mon.al-30",
    "fdai.mon.al-31",
    "fdai.mon.al-32",
    "fdai.mon.pq-02",
    "fdai.mon.pq-03",
    "fdai.mon.ex-12",
];
/// Controls that lose their evidence when no Activity Log source works (a silent `AzureActivity`
/// table, or a truncated Activity Log read) and no direct ARM read replaces it. `al-01` is first
/// because it carries lane-level abstentions.
#[rustfmt::skip]
pub const AZURE_ACTIVITY_DEPENDENT_CONTROLS: &[&str] = &[
    "fdai.mon.al-01", "fdai.mon.al-02", "fdai.mon.al-03", "fdai.mon.al-04", "fdai.mon.al-05",
    "fdai.mon.al-06", "fdai.mon.al-07", "fdai.mon.al-08", "fdai.mon.al-09", "fdai.mon.al-10",
    "fdai.mon.al-11", "fdai.mon.al-12", "fdai.mon.al-13", "fdai.mon.al-14", "fdai.mon.al-15",
    "fdai.mon.al-16", "fdai.mon.al-17", "fdai.mon.al-18", "fdai.mon.al-19", "fdai.mon.al-20",
    "fdai.mon.al-21", "fdai.mon.al-22", "fdai.mon.al-23", "fdai.mon.al-24", "fdai.mon.al-25",
    "fdai.mon.al-26", "fdai.mon.al-27", "fdai.mon.al-28", "fdai.mon.al-29", "fdai.mon.al-30",
    "fdai.mon.al-31", "fdai.mon.al-32",
    "fdai.mon.pq-02", "fdai.mon.ex-03", "fdai.mon.ex-05", "fdai.mon.ex-12",
];

/// Coverage classification of one subscription's Activity Log.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ActivityLogCoverageState {
    /// Routes to a workspace in FDAI's configured set that queried successfully.
    #[default]
    Covered,
    /// Read directly from the ARM management Activity Log API this cycle (no workspace needed).
    CoveredDirect,
    /// Read directly, but only for the resource groups that FDAI may see.
    ScopedDirect,
    /// Routes to a workspace outside the configured set, invisible, or failing to query (or the
    /// diagnostic settings themselves could not be read — fail closed).
    Unreadable,
    /// No Log Analytics destination (none, or Event Hub / Storage only).
    Unrouted,
}

impl ActivityLogCoverageState {
    /// `true` when FDAI has this subscription's Activity Log evidence, by workspace or direct read.
    #[must_use]
    pub const fn is_covered(self) -> bool {
        matches!(self, Self::Covered | Self::CoveredDirect)
    }

    /// Abstain reason for a non-covered state (`None` when covered).
    #[must_use]
    pub const fn abstain_reason(self) -> Option<&'static str> {
        match self {
            Self::Covered | Self::CoveredDirect => None,
            Self::ScopedDirect => Some(ABSTAIN_ACTIVITY_LOG_SCOPED),
            Self::Unreadable => Some(ABSTAIN_ACTIVITY_LOG_WORKSPACE_UNREADABLE),
            Self::Unrouted => Some(ABSTAIN_ACTIVITY_LOG_NOT_ROUTED),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Covered => "covered",
            Self::CoveredDirect => "covered_direct",
            Self::ScopedDirect => "scoped_direct",
            Self::Unreadable => "unreadable",
            Self::Unrouted => "unrouted",
        }
    }
}

/// One subscription's coverage outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivityLogSubscriptionCoverage {
    pub subscription_id: String,
    pub state: ActivityLogCoverageState,
    /// Lowercased ARM resource IDs of Log Analytics destinations from diagnostic settings.
    pub workspace_resource_ids: Vec<String>,
    /// Short machine detail (`workspace_query_failed`, `workspace_not_configured`, ...).
    pub detail: String,
}

/// Coverage snapshot for every configured subscription.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivityLogCoverageReport {
    pub evaluated_at_ms: i64,
    pub subscriptions: Vec<ActivityLogSubscriptionCoverage>,
}

impl ActivityLogCoverageReport {
    #[must_use]
    pub fn count(&self, state: ActivityLogCoverageState) -> usize {
        self.subscriptions
            .iter()
            .filter(|s| s.state == state)
            .count()
    }

    /// Non-covered subscriptions in deterministic order.
    pub fn non_covered(&self) -> impl Iterator<Item = &ActivityLogSubscriptionCoverage> {
        self.subscriptions.iter().filter(|s| !s.state.is_covered())
    }

    #[must_use]
    pub fn has_gap(&self) -> bool {
        self.non_covered().next().is_some()
    }

    /// Workspace ARM IDs referenced by unreadable subscriptions (remediation targets).
    #[must_use]
    pub fn unreadable_workspaces(&self) -> BTreeSet<String> {
        self.subscriptions
            .iter()
            .filter(|s| s.state == ActivityLogCoverageState::Unreadable)
            .flat_map(|s| s.workspace_resource_ids.iter().cloned())
            .collect()
    }
}

fn coverage_finding(
    entry: &ActivityLogSubscriptionCoverage,
    now_ms: i64,
    reason: &str,
) -> MandatoryControlFinding {
    let priority = MandatoryPriority::Medium;
    let (title_en, title_ko) = match entry.state {
        ActivityLogCoverageState::Unrouted => (
            String::from("Activity Log of this subscription is not routed to any Log Analytics workspace; Activity Log controls abstain"),
            String::from("이 구독의 Activity Log가 어떤 Log Analytics 작업 영역으로도 전송되지 않아 Activity Log 기반 관제를 판단 보류합니다."),
        ),
        ActivityLogCoverageState::ScopedDirect => (
            String::from("Only the operations of the chosen resource groups are seen; changes on the whole subscription are not judged"),
            String::from("고른 리소스 그룹의 작업만 보여, 구독 전체에 대한 변경은 판단을 보류합니다."),
        ),
        _ => (
            String::from("Activity Log of this subscription lands in a Log Analytics workspace FDAI cannot read; Activity Log controls abstain"),
            String::from("이 구독의 Activity Log가 FDAI가 읽을 수 없는 Log Analytics 작업 영역에 저장되어 Activity Log 기반 관제를 판단 보류합니다."),
        ),
    };
    let mut evidence = vec![
        format!("abstain_reason={reason}"),
        format!("coverage_state={}", entry.state.as_str()),
        format!(
            "affected_controls={}",
            ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS.join(",")
        ),
    ];
    if !entry.detail.trim().is_empty() {
        evidence.push(format!("detail={}", entry.detail.trim()));
    }
    if !entry.workspace_resource_ids.is_empty() {
        evidence.push(format!(
            "workspaces={}",
            entry.workspace_resource_ids.join(",")
        ));
    }
    MandatoryControlFinding {
        control_id: String::from(ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL),
        priority,
        severity: priority.to_attack_path_severity(),
        channel: priority.default_channel(),
        direct_azure_alert_sms: false,
        status: MandatoryEvaluationStatus::Abstained,
        actor: String::from(ACTIVITY_LOG_COVERAGE_ACTOR),
        source_ip: String::new(),
        target_resource: format!("/subscriptions/{}", entry.subscription_id.trim()),
        subscription_id: entry.subscription_id.trim().to_string(),
        event_time_ms: now_ms,
        title_en,
        title_ko,
        evidence,
        governance_proposal_hint: None,
    }
}

/// Overlays the coverage snapshot onto an evaluation report: exactly ONE abstained carrier finding
/// (`fdai.mon.al-01`) per non-covered subscription, carrier status never left `Compliant`.
/// Idempotent (re-applying never duplicates) and never downgrades a `Violated` status.
pub fn apply_activity_log_coverage(
    report: &mut MandatoryMonitoringReport,
    coverage: &ActivityLogCoverageReport,
) {
    let already: BTreeSet<String> = report
        .findings
        .iter()
        .filter(|f| f.actor == ACTIVITY_LOG_COVERAGE_ACTOR)
        .map(|f| f.subscription_id.to_ascii_lowercase())
        .collect();
    let mut added = false;
    for entry in coverage.non_covered() {
        let Some(reason) = entry.state.abstain_reason() else {
            continue;
        };
        if already.contains(&entry.subscription_id.trim().to_ascii_lowercase()) {
            continue;
        }
        report
            .findings
            .push(coverage_finding(entry, report.evaluated_at_ms, reason));
        added = true;
    }
    if !added {
        return;
    }
    let status = report
        .control_statuses
        .entry(String::from(ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL))
        .or_insert(MandatoryEvaluationStatus::Unobserved);
    if matches!(
        *status,
        MandatoryEvaluationStatus::Compliant | MandatoryEvaluationStatus::Unobserved
    ) {
        *status = MandatoryEvaluationStatus::Abstained;
    }
    report.abstained_count = report
        .findings
        .iter()
        .filter(|f| f.status == MandatoryEvaluationStatus::Abstained)
        .count();
    report.unobserved_count = report
        .control_statuses
        .values()
        .filter(|&&s| s == MandatoryEvaluationStatus::Unobserved)
        .count();
}
