// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The current decision about each issue: false positive, accepted risk, fixed, or open.
//!
//! The code security screen, the reports and every count read it from here, so all show the same number.

use super::*;

pub(super) fn decisions_sql() -> String {
    format!(
        "SELECT DISTINCT ON (issue_id) adjudication_id, issue_id, repo_id, decision, \
                rationale, actor_oid, approver_oid, assignee, \
                COALESCE(EXTRACT(EPOCH FROM expires_at)::bigint, 0), \
                COALESCE(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                requires_rescan_verification, audit_digest, \
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                {RISK_APPROVED_SQL} \
         FROM code_security_adjudication a \
         ORDER BY issue_id, created_at DESC LIMIT 500"
    )
}

/// Reads the rows of [`decisions_sql`]. An accepted risk is open again after its last day, and waits
/// for a second person before that person approved it.
pub(super) fn current(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    let now_s = now_epoch_s();
    rows.iter()
        .map(|r| {
            let mut decision = cell_str(r, 3);
            let exp_epoch = cell_i64(r, 8).unwrap_or(0);
            let (mut expired, mut expires_soon) = (false, false);
            if decision == "accepted_risk" && exp_epoch > 0 {
                if exp_epoch <= now_s {
                    expired = true;
                    decision = String::from("open");
                } else if exp_epoch - now_s <= 7 * 86_400 {
                    expires_soon = true;
                }
            }
            let approved = cell_str(r, 13) == "t";
            if decision == "accepted_risk" && !approved {
                decision = String::from("risk_acceptance_requested");
            }
            json!({
                "adjudication_id": cell_str(r, 0),
                "issue_id": cell_str(r, 1),
                "repo_id": cell_str(r, 2),
                "decision": decision,
                "rationale": cell_str(r, 4),
                "actor_oid": cell_str(r, 5),
                "approver_oid": if approved { cell_str(r, 6) } else { String::new() },
                "assignee": cell_str(r, 7),
                "expires_at": cell_str(r, 9),
                "expired": expired,
                "expires_soon": expires_soon,
                "requires_rescan_verification": cell_str(r, 10) == "t",
                "audit_digest": cell_str(r, 11),
                "created_at": cell_str(r, 12)
            })
        })
        .collect()
}

pub(super) fn by_issue(decisions: &[Value]) -> BTreeMap<String, Value> {
    decisions.iter().map(|d| (d["issue_id"].as_str().unwrap_or("").to_string(), d.clone())).collect()
}

/// Gives every issue its `triage_state` and `adjudication`, as the code security screen shows them.
/// Returns `false` when the decisions could not be read; every issue then stays open.
pub(crate) async fn add_decisions(db: &DbHandle, issues: &mut [Value]) -> bool {
    let Ok(read) = db.query_single_readonly(&decisions_sql()).await else { return false };
    let mut decisions = by_issue(&current(&read.rows));
    super::earlier_decisions::apply(db, issues, &mut decisions).await;
    for issue in issues {
        let decision = issue["issue_id"].as_str().and_then(|id| decisions.get(id)).cloned();
        let Some(map) = issue.as_object_mut() else { continue };
        let state = decision.as_ref().map_or(json!("open"), |d| d["decision"].clone());
        map.insert(String::from("triage_state"), state);
        if let Some(decision) = decision {
            map.insert(String::from("adjudication"), decision);
        }
    }
    true
}

/// Nobody has to act on such an issue now. The code security screen uses the same three states.
pub(crate) fn is_settled(issue: &Value) -> bool {
    matches!(issue["triage_state"].as_str(), Some("verified_fixed" | "false_positive" | "accepted_risk"))
}
