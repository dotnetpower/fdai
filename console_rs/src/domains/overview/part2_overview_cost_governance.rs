//! SRP submodule `part2_overview_cost_governance` split from `overview`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_overview_cost_governance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CostGovernanceQuery>,
) -> Response {
    let auth = auth_header(&headers);
    let (ui_surface, upstream_surface) = sanitize_cost_surface(query.surface.as_deref());
    let budget = sanitize_filter_token(query.budget.as_deref(), "all");
    let surface_path = format!("/cost-governance/{upstream_surface}");

    let (availability, surface_out, finops) = tokio::join!(
        state
            .upstream
            .get_json("/cost-governance/availability", auth),
        state.upstream.get_json(&surface_path, auth),
        state.upstream.get_json("/finops", auth),
    );

    let sources = [
        ("/cost-governance/availability", &availability),
        (surface_path.as_str(), &surface_out),
        ("/finops", &finops),
    ];

    if !sources.iter().any(|(_, o)| is_measured(o)) {
        if should_fallback_to_db(&state, &sources) {
            let db_val = overview_repo::fetch_cost_governance(&state.db, ui_surface, &budget).await;
            let uncollected: &[&str] = if db_val
                .pointer("/data/collector_available")
                .and_then(Value::as_bool)
                == Some(true)
            {
                &[]
            } else {
                &[
                    "observed_spend",
                    "forecast_spend",
                    "savings_candidates",
                    "verified_savings",
                ]
            };
            return build_db_envelope(
                &state,
                "cost-governance",
                "/api/v4/overview/cost-governance",
                &sources,
                db_val,
                uncollected,
                &[
                    "observed_spend",
                    "forecast_spend",
                    "savings_candidates",
                    "verified_savings",
                ],
            );
        }
        return build_envelope(
            &state,
            "cost-governance",
            "/api/v4/overview/cost-governance",
            &sources,
            None,
            &[
                "observed_spend",
                "forecast_spend",
                "savings_candidates",
                "verified_savings",
            ],
        );
    }

    let mut missing = Vec::new();
    if !is_measured(&availability) {
        missing.push("availability");
    }
    if !is_measured(&surface_out) {
        missing.push(ui_surface);
    }
    let collector_available = availability
        .payload
        .as_ref()
        .and_then(|v| v.get("available").and_then(Value::as_bool));
    if collector_available == Some(false) {
        missing.push("focus_cost_export");
        if !is_measured(&surface_out) && !is_measured(&finops) {
            if should_enrich_with_db(&state, &sources) {
                let db_val =
                    overview_repo::fetch_cost_governance(&state.db, ui_surface, &budget).await;
                let uncollected: &[&str] = if db_val
                    .pointer("/data/collector_available")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    &[]
                } else {
                    &[
                        "observed_spend",
                        "forecast_spend",
                        "savings_candidates",
                        "verified_savings",
                    ]
                };
                return build_enriched_envelope(
                    &state,
                    "cost-governance",
                    "/api/v4/overview/cost-governance",
                    &sources,
                    json!({
                        "filters": { "surface": ui_surface, "budget": &budget },
                        "collector_available": false,
                        "availability": availability.payload.clone().unwrap_or(Value::Null),
                        "uncollected_policy": {
                            "zero_substitution_forbidden": true,
                            "recovery_route": "/settings/integrations",
                        },
                    }),
                    db_val,
                    uncollected,
                    &missing,
                );
            }
            return build_envelope(
                &state,
                "cost-governance",
                "/api/v4/overview/cost-governance",
                &sources,
                None,
                &missing,
            );
        }
    }

    let payload = json!({
        "filters": {
            "surface": ui_surface,
            "budget": &budget,
        },
        "collector_available": collector_available,
        "availability": availability.payload.clone().unwrap_or(Value::Null),
        "surface_data": surface_out.payload.clone().unwrap_or(Value::Null),
        "finops": finops.payload.clone().unwrap_or(Value::Null),
        "uncollected_policy": {
            "zero_substitution_forbidden": true,
            "recovery_route": "/settings/integrations",
        },
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = overview_repo::fetch_cost_governance(&state.db, ui_surface, &budget).await;
        let uncollected: &[&str] = if collector_available == Some(true)
            || db_val
                .pointer("/data/collector_available")
                .and_then(Value::as_bool)
                == Some(true)
        {
            &[]
        } else {
            &[
                "observed_spend",
                "forecast_spend",
                "savings_candidates",
                "verified_savings",
            ]
        };
        return build_enriched_envelope(
            &state,
            "cost-governance",
            "/api/v4/overview/cost-governance",
            &sources,
            payload,
            db_val,
            uncollected,
            &missing,
        );
    }

    build_envelope(
        &state,
        "cost-governance",
        "/api/v4/overview/cost-governance",
        &sources,
        Some(payload),
        &missing,
    )
}

pub(super) async fn api_overview_llm_cost(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LlmCostQuery>,
) -> Response {
    let auth = auth_header(&headers);
    let range = sanitize_llm_range(query.range.as_deref());
    let upstream_path = format!("/kpi/llm-cost?range={range}");
    let llm_out = state.upstream.get_json(&upstream_path, auth).await;

    let sources = [(upstream_path.as_str(), &llm_out)];

    if !is_measured(&llm_out) {
        if should_fallback_to_db(&state, &sources) {
            let db_val = overview_repo::fetch_llm_cost(&state.db, range).await;
            return build_db_envelope(
                &state,
                "llm-cost",
                "/api/v4/overview/llm-cost",
                &sources,
                db_val,
                &["prompt_cache_hit_rate"],
                &[
                    "t0_share",
                    "daily_estimated_cost",
                    "prompt_cache_hit_rate",
                    "token_series",
                ],
            );
        }
        return build_envelope(
            &state,
            "llm-cost",
            "/api/v4/overview/llm-cost",
            &sources,
            None,
            &[
                "t0_share",
                "daily_estimated_cost",
                "prompt_cache_hit_rate",
                "token_series",
            ],
        );
    }

    let metering_source = llm_out
        .payload
        .as_ref()
        .and_then(|v| v.get("source").and_then(Value::as_str))
        .unwrap_or("unknown");
    let is_synthetic = metering_source.eq_ignore_ascii_case("synthetic-dev");

    let payload = json!({
        "filters": {
            "range": range,
        },
        "metering_source": metering_source,
        "is_synthetic": is_synthetic,
        "internal_unit_prices_disclosed": false,
        "csv_formula_injection_guarded": true,
        "metering": llm_out.payload.clone().unwrap_or(Value::Null),
    });

    if should_enrich_with_db(&state, &sources) {
        let db_val = overview_repo::fetch_llm_cost(&state.db, range).await;
        return build_enriched_envelope(
            &state,
            "llm-cost",
            "/api/v4/overview/llm-cost",
            &sources,
            payload,
            db_val,
            &["prompt_cache_hit_rate"],
            &[],
        );
    }

    build_envelope(
        &state,
        "llm-cost",
        "/api/v4/overview/llm-cost",
        &sources,
        Some(payload),
        &[],
    )
}
