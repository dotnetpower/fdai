// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Result of the last successful Dry Run.
//!
//! A Dry Run uses up its review, and the live plan that follows is a new review. The record tells
//! the operator whether the plan on screen is the one that the Dry Run checked.

use super::resume::{plan_from_review, RetainedExecutionPlan};
use super::*;
use crate::hub_bootstrap_egress::{parse_plan_checks, NetworkCheck};

#[derive(Clone, Debug)]
pub(super) struct DryRunRecord {
    fingerprint: String,
    finished_at: String,
    /// What the run could not measure, such as Azure Policy without the permission to read it.
    notes: Vec<String>,
    /// What Azure said about the planned resources.
    checks: Vec<NetworkCheck>,
}

/// Identifies the deployed result of a plan. The review, the Hub language, the run mode and the
/// installation report do not change it.
fn fingerprint(plan: &RetainedExecutionPlan) -> Option<String> {
    let same = RetainedExecutionPlan {
        request_id: String::new(),
        review_id: String::new(),
        default_lang: String::new(),
        live_apply_requested: false,
        installation_report: None,
        ..plan.clone()
    };
    serde_json::to_string(&same).ok()
}

impl DryRunRecord {
    pub(super) fn of(plan: &RetainedExecutionPlan, notes: Vec<String>, log: &str) -> Option<Self> {
        Some(Self {
            fingerprint: fingerprint(plan)?,
            finished_at: format_unix_rfc3339(now_unix_secs()),
            notes,
            checks: parse_plan_checks(log),
        })
    }
}

/// Plan on screen: the open review, or the plan of the Dry Run that just finished.
pub(super) fn plan_on_screen(s: &BootstrapSessionState, hub: &LifecycleHubState) -> Option<RetainedExecutionPlan> {
    s.review.as_ref().map(|r| plan_from_review(s, hub, r, false)).or_else(|| {
        let dry_run = s.execution.as_ref().is_some_and(|e| e.dry_run && e.status == "succeeded");
        s.retained_plan.clone().filter(|_| dry_run)
    })
}

/// `dry_run` object of the status payload.
pub(super) fn status_json(s: &BootstrapSessionState, plan: Option<&RetainedExecutionPlan>) -> Value {
    s.dry_run.as_ref().map_or(Value::Null, |record| {
        json!({
            "finished_at": record.finished_at,
            "matches_plan": plan.and_then(fingerprint).as_ref() == Some(&record.fingerprint),
            "notes": record.notes,
            "checks": record.checks.iter().map(NetworkCheck::to_check_row).collect::<Vec<_>>(),
        })
    })
}

/// Findings of the plan check that stopped the last run. Passed items are left out.
pub(super) fn stopped_checks_json(s: &BootstrapSessionState) -> Vec<Value> {
    let failed = s.execution.as_ref().filter(|e| e.status == "failed");
    let checks = failed.map(|e| parse_plan_checks(&e.log_tail)).unwrap_or_default();
    // Without a refusal the run went on, and stopped later for another reason.
    if !checks.iter().any(|c| c.status == "fail") {
        return Vec::new();
    }
    checks.iter().filter(|c| c.status != "pass").map(NetworkCheck::to_check_row).collect()
}
