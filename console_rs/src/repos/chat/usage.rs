// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the conversations of the last days used and how each question ended. It only reads the question
//! records, the votes and the model calls that exist already.

use super::*;
use fdai_domain_core::llm_guardrails::ModelPricingCatalog;
use std::collections::BTreeMap;

pub(crate) const DAYS: u32 = 30;
const MOST_QUESTIONS: usize = 5000;
/// Prefix of the conversation that a regular check or a background investigation writes to.
const ORIGINS: [(&str, &str); 2] = [("check-", "check"), ("investigation-", "investigation")];

#[derive(Debug, Clone, Default)]
pub(crate) struct AskedQuestion {
    pub(crate) session: String,
    pub(crate) title: Option<String>,
    pub(crate) asked_at: String,
    pub(crate) text: String,
    pub(crate) is_answered: bool,
    pub(crate) is_checked: bool,
    /// The records were shown in place of an answer that did not fit them.
    pub(crate) is_replaced: bool,
    /// Something was read and every part of it was empty.
    pub(crate) is_empty: bool,
    pub(crate) up: i64,
    pub(crate) down: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Used {
    pub(crate) calls: i64,
    pub(crate) input: i64,
    pub(crate) output: i64,
    /// Estimated from the list prices. Calls of a model without a known price are in `unpriced`.
    pub(crate) cost_usd: f64,
    pub(crate) unpriced: i64,
}

impl Used {
    pub(crate) fn add(&mut self, other: &Used) {
        self.calls += other.calls;
        self.input += other.input;
        self.output += other.output;
        self.cost_usd += other.cost_usd;
        self.unpriced += other.unpriced;
    }
}

/// Who started a conversation: a person, a regular check or a background investigation.
pub(crate) fn origin_of(session: &str) -> &'static str {
    ORIGINS.iter().find(|(start, _)| session.starts_with(start)).map_or("person", |(_, origin)| *origin)
}

/// The estimated price of a call, or `None` for a model whose price is not known.
pub(crate) fn known_cost_usd(model: &str, input: u64, output: u64) -> Option<f64> {
    let rates = ModelPricingCatalog::resolve_rates(model, None);
    let part = |tokens: u64, rate: u64| tokens as f64 * rate as f64 / 1e9;
    (!rates.unpriced_model_warning).then(|| part(input, rates.input_microusd_per_1k) + part(output, rates.output_microusd_per_1k))
}

/// The people whose questions the viewer may see. A record of the local Console carries a name of its own.
fn owner_clause(viewer: &crate::access_gate::PrivateDataViewer) -> String {
    viewer.owner_condition("replace(COALESCE(value->>'asked_by', ''), 'local-console', '')")
}

/// The oldest first.
pub(crate) async fn questions(db: &DbHandle, viewer: &crate::access_gate::PrivateDataViewer) -> Result<Vec<AskedQuestion>, String> {
    let sql = format!(
        "WITH q AS (SELECT value v, value->>'request_id' id, value->>'session_id' session, \
             CASE jsonb_typeof(value->'read') WHEN 'array' THEN value->'read' ELSE '[]' END read \
           FROM state_kv WHERE starts_with(key, 'chat:question:') AND updated_at > now() - interval '{DAYS} days' AND {} \
           ORDER BY updated_at DESC LIMIT {MOST_QUESTIONS}), \
         votes AS (SELECT value->>'request_id' id, count(*) FILTER (WHERE value->>'vote' = 'up') up, count(*) FILTER (WHERE value->>'vote' = 'down') down \
           FROM state_kv WHERE starts_with(key, 'chat:feedback:') GROUP BY 1) \
         SELECT q.session, \
           CASE WHEN s.value->>'deleted' = 'true' THEN '' ELSE COALESCE(s.value->>'title', '') END, \
           v->>'asked_at', left(v->>'question', 300), v->>'answered', \
           (v->>'verification' IN ('v_claim_passed', 'v_claim_retried_passed'))::text, \
           COALESCE(v->'measured'->>'replaced_by_records', 'false'), \
           COALESCE((SELECT bool_and(r->>'total' = '0') FROM jsonb_array_elements(read) r WHERE r->>'source' <> 'screen'), false)::text, \
           COALESCE(up, 0), COALESCE(down, 0) \
         FROM q LEFT JOIN votes USING (id) LEFT JOIN state_kv s ON s.key = 'chat:session:' || q.session \
         ORDER BY v->>'asked_at'",
        owner_clause(viewer)
    );
    let table = db.query_single_readonly(&sql).await?;
    let is = |row: &_, at: usize| cell_str(row, at).starts_with('t');
    Ok(table
        .rows
        .iter()
        .map(|row| AskedQuestion {
            session: cell_str(row, 0),
            title: Some(cell_str(row, 1)).filter(|title| !title.is_empty()),
            asked_at: cell_str(row, 2),
            text: cell_str(row, 3),
            is_answered: is(row, 4),
            is_checked: is(row, 5),
            is_replaced: is(row, 6),
            is_empty: is(row, 7),
            up: cell_i64(row, 8).unwrap_or(0),
            down: cell_i64(row, 9).unwrap_or(0),
        })
        .collect())
}

/// The model calls of each conversation. A call carries the id of its question, and the comparison of two
/// runs of a check the id of the conversation.
pub(crate) async fn used(db: &DbHandle, viewer: &crate::access_gate::PrivateDataViewer) -> Result<BTreeMap<String, Used>, String> {
    let sql = format!(
        "WITH q AS (SELECT value->>'request_id' id, value->>'session_id' session FROM state_kv \
           WHERE starts_with(key, 'chat:question:') AND updated_at > now() - interval '{DAYS} days' AND {} \
           ORDER BY updated_at DESC LIMIT {MOST_QUESTIONS}), \
         call AS (SELECT id, session FROM q UNION SELECT DISTINCT session, session FROM q) \
         SELECT session, model_key, count(*), COALESCE(sum(prompt_tokens), 0), COALESCE(sum(completion_tokens), 0) \
         FROM call JOIN llm_invocation ON correlation_id = id \
         WHERE usage_scope = 'operator_chat' AND occurred_at > now() - interval '{DAYS} days' GROUP BY 1, 2",
        owner_clause(viewer)
    );
    let table = db.query_single_readonly(&sql).await?;
    let mut all: BTreeMap<String, Used> = BTreeMap::new();
    for row in &table.rows {
        let number = |at: usize| cell_i64(row, at).unwrap_or(0).max(0);
        let (calls, input, output) = (number(2), number(3), number(4));
        let cost = known_cost_usd(&cell_str(row, 1), input.unsigned_abs(), output.unsigned_abs());
        all.entry(cell_str(row, 0)).or_default().add(&Used {
            calls,
            input,
            output,
            cost_usd: cost.unwrap_or(0.0),
            unpriced: if cost.is_none() { calls } else { 0 },
        });
    }
    Ok(all)
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod tests;
