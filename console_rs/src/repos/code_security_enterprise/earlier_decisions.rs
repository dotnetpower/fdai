// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Decisions about image issues from before the image was a part of their identity.
//!
//! Such a decision names only the package, version and CVE. It continues for an image only when the
//! stored scans prove that no other image had the issue at that time. Otherwise the issue is open
//! again, and the screen shows what was decided before.

use super::*;
use std::sync::{Mutex, PoisonError};

/// The one image a decision was about, or `None` when there were several or no scan shows it. The
/// scans before a decision never change, so each decision is looked up once.
static IMAGE_OF_DECISION: Mutex<BTreeMap<String, Option<String>>> = Mutex::new(BTreeMap::new());

/// Finds for every issue whether an earlier decision continues. Returns the earlier issue IDs that
/// have a decision, and tells for each whether it still counts.
pub(super) async fn apply(
    db: &DbHandle,
    issues: &mut [Value],
    decisions: &mut BTreeMap<String, Value>,
) -> BTreeMap<String, bool> {
    let earlier_id = |issue: &Value| issue["earlier_issue_id"].as_str().map(String::from);
    let asked: BTreeMap<String, String> = issues
        .iter()
        .filter_map(earlier_id)
        .filter_map(|id| Some((decisions.get(&id)?["adjudication_id"].as_str()?.to_string(), id)))
        .collect();
    if asked.is_empty() {
        return BTreeMap::new();
    }
    let images = images_of(db, asked.keys()).await;
    let mut counts = BTreeMap::new();
    for issue in issues.iter_mut() {
        let Some(earlier) = earlier_id(issue) else { continue };
        let Some(decision) = decisions.get(&earlier).cloned() else { continue };
        if decision["decision"] == "open" && decision["expired"] != true {
            continue;
        }
        let own = issue["issue_id"].as_str().unwrap_or("").to_string();
        let image = decision["adjudication_id"].as_str().and_then(|id| images.get(id)).and_then(Option::as_deref);
        let same = image.is_some_and(|image| issue["image_target"] == image);
        // Only the request itself can be approved, and that one still names the earlier issue.
        let continues = same && decision["decision"] != "risk_acceptance_requested";
        let newer = decisions.get(&own).is_none_or(|own| own["created_at"].as_str() < decision["created_at"].as_str());
        let counts_here = continues && newer;
        *counts.entry(earlier).or_insert(false) |= counts_here;
        if !newer {
            continue;
        }
        let mut shown = decision.clone();
        shown["continues"] = json!(counts_here);
        shown["about_this_image"] = json!(same);
        issue["earlier_decision"] = shown;
        if counts_here {
            decisions.insert(own, decision);
        }
    }
    counts
}

async fn images_of(db: &DbHandle, decisions: impl Iterator<Item = &String>) -> BTreeMap<String, Option<String>> {
    let wanted: Vec<&String> = decisions.collect();
    let mut known = IMAGE_OF_DECISION.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let ask: Vec<String> = wanted.iter().filter(|id| !known.contains_key(**id)).map(|id| pg_quote_literal(id)).collect();
    if ask.is_empty() {
        return known;
    }
    let sql = format!(
        "WITH decision AS (SELECT adjudication_id, issue_id, created_at FROM code_security_adjudication \
             WHERE adjudication_id IN ({})), \
           found AS (SELECT issue->>'issue_id' AS issue_id, r.coverage_receipt->>'image_target' AS image, \
               MIN(r.started_at) AS since \
             FROM code_security_scan_run r, jsonb_array_elements(r.issues_json) issue \
             WHERE r.started_at <= (SELECT MAX(created_at) FROM decision) \
               AND issue->>'issue_id' IN (SELECT issue_id FROM decision) GROUP BY 1, 2) \
         SELECT d.adjudication_id, COUNT(*), COALESCE(MIN(f.image), '') FROM decision d \
           JOIN found f ON f.issue_id = d.issue_id AND f.since <= d.created_at GROUP BY 1",
        ask.join(", ")
    );
    // When the scans cannot be read, every issue stays open and the next reading asks again.
    let Ok(result) = db.query_single_readonly(&sql).await else { return known };
    let one: BTreeMap<String, String> = result
        .rows
        .iter()
        .filter(|row| cell_i64(row, 1) == Some(1) && !cell_str(row, 2).is_empty())
        .map(|row| (cell_str(row, 0), cell_str(row, 2)))
        .collect();
    for id in wanted {
        known.entry(id.clone()).or_insert_with(|| one.get(id).cloned());
    }
    IMAGE_OF_DECISION.lock().unwrap_or_else(PoisonError::into_inner).extend(known.clone());
    known
}

#[cfg(test)]
#[path = "earlier_decisions_tests.rs"]
mod tests;
