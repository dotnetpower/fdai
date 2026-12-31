// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Answers the people who ask in the Console to check an operating rule again.
//!
//! The regular check judges the stored inventory, and some settings in it are up to an hour old. An
//! answer therefore reads the affected resources from Azure first and judges the rules afterwards. When
//! Azure or the rules could not be read, the answer says so and names no result.

use super::*;
use crate::azure_inventory_observer::AzureInventoryObserverState;
use std::future::Future;

/// Written by the Console: the newest request of each rule.
const REQUEST_KEY_PREFIX: &str = "operator-state:governance:rule-verify-request:";
/// Read by the Console: the newest answer of each rule. Core never writes a request.
const ANSWER_KEY_PREFIX: &str = "operator-state:governance:rule-verify-answer:";
/// Requests that one read of Azure answers.
const MOST_REQUESTS: usize = 200;
const TICK: Duration = Duration::from_secs(4);
const AFTER_A_FAILURE: Duration = Duration::from_secs(60);
/// The guard judges these from its own live data, so the policy check has no result for them.
const LIVE_GUARD_PREFIX: &str = "sub-shield.";

struct Request {
    rule_id: String,
    requested_at: String,
}

/// The requests that have no answer yet. A newer request of the same rule needs a new answer.
async fn open_requests(client: &mut PgWireClient) -> Result<Vec<Request>, String> {
    let sql = format!(
        "SELECT r.value->>'rule_id', r.value->>'requested_at' FROM state_kv r \
         LEFT JOIN state_kv a ON a.key = {} || (r.value->>'rule_id') \
         WHERE r.key LIKE {} AND r.value->>'requested_at' IS DISTINCT FROM a.value->>'requested_at' \
         ORDER BY 2 LIMIT {MOST_REQUESTS}",
        pg_quote_literal(ANSWER_KEY_PREFIX),
        pg_quote_literal(&format!("{REQUEST_KEY_PREFIX}%"))
    );
    let rows = client.simple_query(&sql).await?.rows;
    let request = |row: Vec<Option<String>>| {
        let mut cells = row.into_iter();
        Some(Request { rule_id: cells.next()??, requested_at: cells.next()?? })
    };
    Ok(rows.into_iter().filter_map(request).collect())
}

/// The resources on which one of the rules has an open finding now.
async fn affected_resources(client: &mut PgWireClient, requests: &[Request]) -> Result<Vec<String>, String> {
    let rules: Vec<String> = requests.iter().map(|r| pg_quote_literal(&r.rule_id)).collect();
    let sql = format!(
        "SELECT DISTINCT regexp_replace(resource_ref, '^resource:', '') FROM ontology_finding \
         WHERE lower(state) = 'open' AND regexp_replace(rule_id, '^rule:', '') IN ({})",
        rules.join(", ")
    );
    let rows = client.simple_query(&sql).await?.rows;
    Ok(rows.into_iter().filter_map(|row| row.into_iter().next()?).collect())
}

/// What the check that started at `since` said about one rule: violated, compliant, without a verdict.
async fn result_of(client: &mut PgWireClient, rule_id: &str, since: &str) -> Result<[i64; 3], String> {
    let sql = format!(
        "SELECT (SELECT count(DISTINCT resource_ref) FROM ontology_finding \
                 WHERE lower(state) = 'open' AND regexp_replace(rule_id, '^rule:', '') = {rule}), \
                count(*) FILTER (WHERE value->>'outcome' = 'compliant'), \
                count(*) FILTER (WHERE value->>'outcome' = 'abstained') \
         FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
           AND value->>'rule_ref' = {rule} AND value->>'evaluated_at' >= {since}",
        rule = pg_quote_literal(rule_id),
        since = pg_quote_literal(since)
    );
    let rows = client.simple_query(&sql).await?.rows;
    let row = rows.first().ok_or_else(|| String::from("the result has no row"))?;
    let count = |i: usize| row.get(i).cloned().flatten().and_then(|n| n.parse().ok());
    match (count(0), count(1), count(2)) {
        (Some(violated), Some(compliant), Some(undecided)) => Ok([violated, compliant, undecided]),
        _ => Err(String::from("the result is not a number")),
    }
}

/// Answers every open request with one read of Azure and one check. `read_again` returns how many of the
/// given resources kept an older setting because Azure gave no new answer for it.
async fn answer_requests<R, C>(
    dsn: &str,
    read_again: impl Fn(Vec<String>) -> R,
    check: impl Fn() -> C,
) -> Result<usize, String>
where
    R: Future<Output = Result<usize, String>>,
    C: Future<Output = Result<(), String>>,
{
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
    let mut client = PgWireClient::checkout_pooled(&config).await?;
    let requests = open_requests(&mut client).await?;
    if requests.is_empty() {
        PgWireClient::checkin_pooled(&config, client).await;
        return Ok(0);
    }
    let affected = affected_resources(&mut client, &requests).await?;
    // The read and the check take a while, so the connection goes back meanwhile.
    PgWireClient::checkin_pooled(&config, client).await;

    let read = read_again(affected).await;
    let since = format_utc_rfc3339_now();
    let judged_here = requests.iter().any(|r| !r.rule_id.starts_with(LIVE_GUARD_PREFIX));
    let checked = match &read {
        Ok(_) if judged_here => check().await,
        _ => Ok(()),
    };

    let mut client = PgWireClient::checkout_pooled(&config).await?;
    for request in &requests {
        let outcome = match (&read, &checked) {
            (Err(error), _) => {
                eprintln!("[rule-recheck] Azure was not read: {error}");
                json!({ "state": "not_checked", "reason": "azure_not_read" })
            }
            (Ok(_), _) if request.rule_id.starts_with(LIVE_GUARD_PREFIX) => json!({ "state": "read_again" }),
            (Ok(_), Err(error)) => {
                eprintln!("[rule-recheck] the rules were not checked: {error}");
                json!({ "state": "not_checked", "reason": "rules_not_checked" })
            }
            (Ok(unread), Ok(())) => match result_of(&mut client, &request.rule_id, &since).await? {
                // Turned off, or no resource of its kind: nothing was judged.
                [0, 0, 0] => json!({ "state": "not_checked", "reason": "nothing_to_judge" }),
                [violated, compliant, undecided] => json!({
                    "state": "checked", "violated": violated, "compliant": compliant,
                    "undecided": undecided, "settings_not_read": unread,
                }),
            },
        };
        let mut answer = json!({
            "rule_id": request.rule_id,
            "requested_at": request.requested_at,
            "answered_at": format_utc_rfc3339_now(),
            "answered_by": PANTHEON_EVALUATOR_IDENTITY,
        });
        if let (Some(answer), Value::Object(outcome)) = (answer.as_object_mut(), outcome) {
            answer.extend(outcome);
        }
        upsert_state_kv(&mut client, &format!("{ANSWER_KEY_PREFIX}{}", request.rule_id), &answer).await?;
    }
    PgWireClient::checkin_pooled(&config, client).await;
    Ok(requests.len())
}

impl PantheonControlLoopState {
    /// Starts the task that answers the requests. It does nothing without a database.
    pub fn spawn_rule_recheck(&self, inventory: AzureInventoryObserverState) {
        let (true, Some(dsn)) = (self.config.enabled, self.config.database_url.clone()) else {
            return;
        };
        let state = self.clone();
        crate::keep_running::keep_running("rule-recheck", move || {
            let (state, inventory, dsn) = (state.clone(), inventory.clone(), dsn.clone());
            async move {
                loop {
                    tokio::time::sleep(TICK).await;
                    let read = |resources: Vec<String>| {
                        let inventory = inventory.clone();
                        async move { inventory.read_again(&resources).await }
                    };
                    let answered = answer_requests(&dsn, read, || state.run_forseti_t0_pass(None)).await;
                    if let Err(error) = answered {
                        eprintln!("[rule-recheck] requests stay open: {error}");
                        tokio::time::sleep(AFTER_A_FAILURE).await;
                    }
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "rule_recheck_tests.rs"]
mod tests;
