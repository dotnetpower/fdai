// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Code and image issues as the code security screen lists them, for every other screen and report.

use super::part2_derive_package_from_code_con::collect_state_code_issues;
use super::*;
use crate::repos::code_security_enterprise::is_settled;

/// Newest code scans that are kept as state entries. A long issue list is cut there.
pub(super) const CODE_ISSUES_SQL: &str = "SELECT key, value::text, \
     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
     FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
     AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 10";

/// SARIF reports of the same scans, which hold the issues that the state entry leaves out.
pub(super) const CODE_ISSUE_ARTIFACTS_SQL: &str = "SELECT key, value::jsonb->>'sarif', \
     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
     FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%:artifacts%' \
     ORDER BY updated_at DESC LIMIT 10";

/// Number of open code issues on the code security screen. False positives, accepted risks and verified
/// fixes do not count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CodeIssueCounts {
    /// At least one scan result exists, so a total of 0 means "no issue found".
    pub scanned: bool,
    pub total: i64,
    pub critical_high: i64,
}

impl CodeIssueCounts {
    pub(crate) fn of(issues: &[Value], scanned: bool) -> Self {
        let severe = |issue: &&Value| {
            matches!(
                issue.get("severity").and_then(Value::as_str),
                Some("critical" | "high")
            )
        };
        Self {
            scanned,
            total: issues.iter().filter(|issue| !is_settled(issue)).count() as i64,
            critical_high: issues.iter().filter(|issue| !is_settled(issue)).filter(severe).count() as i64,
        }
    }
}

/// Code issues as the code security screen lists them, and whether a scan result exists. `None` when
/// the scans could not be read.
pub(crate) async fn fetch_code_issues(db: &DbHandle) -> Option<(Vec<Value>, bool)> {
    fetch_decided_code_issues(db).await.map(|(issues, scanned, _)| (issues, scanned))
}

/// The last value is `false` when the decisions could not be read, and every issue then counts as open.
async fn fetch_decided_code_issues(db: &DbHandle) -> Option<(Vec<Value>, bool, bool)> {
    let (cs, art, runs) = tokio::join!(
        db.query_single_readonly(CODE_ISSUES_SQL),
        db.query_single_readonly(CODE_ISSUE_ARTIFACTS_SQL),
        db.query_single_readonly(crate::repos::code_security_enterprise::SCAN_RUNS_SQL),
    );
    let (cs, runs) = (cs.ok()?.rows, runs.ok()?.rows);
    let scanned = !cs.is_empty() || !runs.is_empty();
    let mut issues = collect_state_code_issues(&cs, art.ok().map(|r| r.rows).as_deref());
    crate::repos::code_security_enterprise::merge_latest_scan_run_issues(
        &mut issues,
        &runs,
        &[],
    );
    let decided = crate::repos::code_security_enterprise::add_decisions(db, &mut issues).await;
    Some((issues, scanned, decided))
}

/// Issues that [`fetch_code_issues`] does not return.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LeftOutCodeIssues {
    /// Images and repositories whose newest check was not read.
    pub places: i64,
    /// Issues of those checks.
    pub findings: i64,
    /// Issues that a check found but did not store, because its list was too long.
    pub not_stored: i64,
    /// The decisions could not be read, so false positives and accepted risks count as open.
    pub decisions_unread: bool,
}

/// [`fetch_code_issues`] together with what it leaves out. `None` when either could not be read.
pub(crate) async fn fetch_code_issue_report(db: &DbHandle) -> Option<(Vec<Value>, LeftOutCodeIssues)> {
    let (issues, left_out) = tokio::join!(
        fetch_decided_code_issues(db),
        db.query_single_readonly(crate::repos::code_security_enterprise::LEFT_OUT_SQL),
    );
    let rows = left_out.ok()?.rows;
    let count = |column| cell_i64(rows.first()?, column);
    let (issues, _, decided) = issues?;
    let left_out = LeftOutCodeIssues { places: count(0)?, findings: count(1)?, not_stored: count(2)?, decisions_unread: !decided };
    Some((issues, left_out))
}

/// Counts of [`fetch_code_issues`], so that a summary on another screen shows the same number.
pub(crate) async fn fetch_code_issue_counts(db: &DbHandle) -> Option<CodeIssueCounts> {
    let (issues, scanned) = fetch_code_issues(db).await?;
    Some(CodeIssueCounts::of(&issues, scanned))
}
