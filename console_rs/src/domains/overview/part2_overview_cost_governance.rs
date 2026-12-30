// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_overview_cost_governance` split from `overview`.

#[allow(unused_imports)]
use super::*;

const COST_FIELDS: &[&str] =
    &["observed_spend", "forecast_spend", "savings_candidates", "verified_savings"];
const SAVING_FIELDS: &[&str] = &["savings_candidates", "verified_savings"];
const LLM_COST_FIELDS: &[&str] =
    &["t0_share", "daily_estimated_cost", "prompt_cache_hit_rate", "token_series"];

pub(super) async fn api_overview_cost_governance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CostGovernanceQuery>,
) -> Response {
    let ui_surface = sanitize_cost_surface(query.surface.as_deref());
    let budget = sanitize_filter_token(query.budget.as_deref(), "all");
    let read = overview_repo::fetch_cost_governance(&state.db, ui_surface, &budget);
    let missing = |stored: &Value| -> &'static [&'static str] {
        match stored.pointer("/data/collector_available").and_then(Value::as_bool) {
            // Nobody estimates or settles savings yet, even when the costs are known.
            Some(true) => SAVING_FIELDS,
            _ => COST_FIELDS,
        }
    };
    database_envelope(&state, &headers, "cost-governance", read, missing, COST_FIELDS).await
}

pub(super) async fn api_overview_llm_cost(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LlmCostQuery>,
) -> Response {
    let read = overview_repo::fetch_llm_cost(&state.db, sanitize_llm_range(query.range.as_deref()));
    let missing = |_: &Value| -> &'static [&'static str] { &["prompt_cache_hit_rate"] };
    database_envelope(&state, &headers, "llm-cost", read, missing, LLM_COST_FIELDS).await
}
