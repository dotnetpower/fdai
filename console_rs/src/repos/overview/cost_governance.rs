// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What Azure costs, taken from the days that the cost collector stored per service.

use super::*;
use fdai_agents::cost::month_end;

/// Joins every stored amount that is still valid. Other rows of `cost_observation` come from an
/// earlier collector that put a part of a month on one day, so they are never added up.
const COSTS_SQL: &str =
    "cost_observation_current c JOIN cost_observation o USING (observation_id)";

/// The newest day whose amount no longer changes. Azure still adds to the newest two days.
const SETTLED_DAY_SQL: &str = "(SELECT least((now() AT TIME ZONE 'UTC')::date - 2, max(event_day)) \
     FROM cost_observation_current)";

const SERVICES_SENT: usize = 200;
const ANOMALIES_SENT: usize = 200;

fn rounded(value: f64) -> f64 {
    (value * 1e4).round() / 1e4
}

fn amount(row: &[Option<String>], index: usize) -> f64 {
    rounded(cell_f64(row, index).unwrap_or(0.0))
}

/// Amounts of one row that carries total, month, last seven days and the seven days before.
fn amounts(row: &[Option<String>], from: usize) -> Value {
    json!({
        "amount": amount(row, from),
        "month": amount(row, from + 1),
        "last_7_days": amount(row, from + 2),
        "previous_7_days": amount(row, from + 3),
    })
}

fn with(mut base: Value, more: Value) -> Value {
    if let (Some(base), Value::Object(more)) = (base.as_object_mut(), more) {
        base.extend(more);
    }
    base
}

/// Budgets that an owner set, by scope and currency.
fn budgets(rows: &[Vec<Option<String>>]) -> HashMap<(String, String), f64> {
    rows.iter()
        .filter_map(|row| {
            let key = cell_str(row, 0);
            let (scope, currency) = key.strip_prefix("agents:budget:")?.split_once('|')?;
            Some(((scope.to_string(), currency.to_string()), cell_f64(row, 1)?))
        })
        .collect()
}

pub async fn fetch_cost_governance(db: &DbHandle, surface: &str, budget: &str) -> Value {
    let picked = budget.trim();
    let all = picked.is_empty() || picked.eq_ignore_ascii_case("all");
    // The select sends the stored scope. Older links carry the subscription ID.
    let scope = if all { String::new() } else { subscription_scope_hash(picked) };
    let q_scope = pg_quote_literal(&scope);
    let (cost_where, entry_where, resource_where) = if all {
        (String::from("true"), String::from("true"), String::from("true"))
    } else {
        (
            format!("c.scope_id IN ({q_scope}, {})", pg_quote_literal(picked)),
            format!("entry->>'scope' = {q_scope}"),
            format!("starts_with(id, {q_scope})"),
        )
    };
    let month_part = format!(
        "sum(a) FILTER (WHERE event_day >= date_trunc('month', {SETTLED_DAY_SQL})::date AND event_day <= {SETTLED_DAY_SQL}), \
         sum(a) FILTER (WHERE event_day > {SETTLED_DAY_SQL} - 7 AND event_day <= {SETTLED_DAY_SQL}), \
         sum(a) FILTER (WHERE event_day > {SETTLED_DAY_SQL} - 14 AND event_day <= {SETTLED_DAY_SQL} - 7)"
    );

    let currency_sql = format!(
        "SELECT c.currency, sum(o.amount), count(*), min(c.event_day)::text, max(c.event_day)::text, \
           count(DISTINCT c.event_day), {SETTLED_DAY_SQL}::text, \
           extract(day FROM {SETTLED_DAY_SQL})::int, \
           extract(day FROM date_trunc('month', {SETTLED_DAY_SQL}) + interval '1 month - 1 day')::int, \
           to_char(max(c.recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM {COSTS_SQL} WHERE {cost_where} GROUP BY 1 ORDER BY 3 DESC, 1 LIMIT 8"
    );
    let days_sql = format!(
        "SELECT c.currency, c.event_day::text, sum(o.amount), c.event_day > {SETTLED_DAY_SQL} \
         FROM {COSTS_SQL} WHERE {cost_where} GROUP BY 1, 2, c.event_day ORDER BY c.event_day LIMIT 800"
    );
    let services_sql = format!(
        "SELECT service_id, currency, sum(a), {month_part}, \
           json_object_agg(event_day::text, round(a, 4))::text, count(*) OVER (PARTITION BY currency) \
         FROM (SELECT c.service_id, c.currency, c.event_day, sum(o.amount) AS a \
               FROM {COSTS_SQL} WHERE {cost_where} GROUP BY 1, 2, 3) AS day \
         GROUP BY 1, 2 ORDER BY 3 DESC, 1 LIMIT {SERVICES_SENT}"
    );
    let scopes_sql = format!(
        "SELECT scope_id, currency, sum(a), {month_part}, count(DISTINCT service_id) \
         FROM (SELECT c.scope_id, c.service_id, c.currency, c.event_day, o.amount AS a FROM {COSTS_SQL}) AS day \
         GROUP BY 1, 2 ORDER BY 3 DESC, 1 LIMIT 200"
    );
    let matrix_sql = format!(
        "SELECT scope_id, service_id, currency, sum(a), {month_part} \
         FROM (SELECT c.scope_id, c.service_id, c.currency, c.event_day, o.amount AS a \
               FROM {COSTS_SQL} WHERE {cost_where}) AS day \
         GROUP BY 1, 2, 3 ORDER BY 4 DESC, 1, 2 LIMIT 1000"
    );
    let anomalies_sql = format!(
        "SELECT entry::text, count(*) OVER () FROM audit_log \
         WHERE action_kind = 'agent.cost-anomaly' AND created_at >= now() - interval '30 days' \
         AND {entry_where} ORDER BY seq DESC LIMIT {ANOMALIES_SENT}"
    );
    let idle_sql = format!(
        "SELECT value->>'resource_ref', COALESCE(value->>'resource_type', ''), COALESCE(value->>'concept', ''), \
           COALESCE((SELECT r.properties->>'name' FROM ontology_resource r WHERE r.id = value->>'resource_ref'), ''), \
           count(*) OVER () \
         FROM (SELECT value, value->>'resource_ref' AS id FROM agent_state \
               WHERE agent = 'Freyr' AND key LIKE 'idle:%') AS idle \
         WHERE {resource_where} ORDER BY 1 LIMIT 200"
    );
    // A run keeps one record for each step, so the newest record tells where it stands.
    let cases_sql = format!(
        "SELECT DISTINCT ON (entry->>'run_id') entry->>'run_id', COALESCE(entry->>'action_type', ''), \
           COALESCE(entry->>'state', ''), COALESCE(entry->>'resource_ref', ''), \
           COALESCE(entry->>'resource_name', ''), COALESCE(entry->>'reason', ''), \
           to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
           COALESCE(entry->>'correlation_id', '') \
         FROM (SELECT entry, seq, created_at, entry->>'resource_ref' AS id FROM audit_log \
               WHERE action_kind LIKE 'agent.action\\_run.%' AND entry->>'goal' = 'cost' \
               AND created_at >= now() - interval '30 days') AS step \
         WHERE {resource_where} ORDER BY entry->>'run_id', seq DESC LIMIT 200"
    );
    let counted = super::resource_kinds::COUNTED_SQL;
    let groups_sql = format!(
        "SELECT max(rg), count(*), count(*) OVER () \
         FROM (SELECT {RESOURCE_GROUP_EXPR_SQL} AS rg FROM ontology_resource \
               WHERE {counted} AND {resource_where}) AS g \
         WHERE rg <> '' GROUP BY lower(rg) ORDER BY 2 DESC, 1 LIMIT 500"
    );
    let receipts_sql = "SELECT run_id, package_id, scope_id, venue, status, observation_count, \
           trend_point_count, budget_count, recommendation_count, utilization_count, \
           COALESCE(failure_reason, ''), \
           to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), count(*) OVER () \
         FROM cost_governance_analytics_run_receipt ORDER BY recorded_at DESC LIMIT 200";
    let settled_sql = "SELECT count(*), count(*) FILTER (WHERE terminal), \
           count(*) FILTER (WHERE rollback_request_id IS NOT NULL) FROM cost_governance_settlement";
    let names_sql = "SELECT id, COALESCE(properties->>'name', '') FROM ontology_resource \
         WHERE object_type = 'Resource' AND lower(properties->>'type') = 'subscription' LIMIT 1000";
    let state_sql = "SELECT key, value->>'monthly', value->>'status', value->>'observed_at' FROM state_kv \
         WHERE key LIKE 'agents:budget:%' OR key = 'observation-campaign:source:cost' LIMIT 1000";

    let money_queries: [&str; 5] =
        [&currency_sql, &days_sql, &services_sql, &scopes_sql, &matrix_sql];
    let (money, anomalies, idle, cases, groups, receipts, settled, names, state, llm) = tokio::join!(
        db.query_many_readonly(&money_queries),
        db.query_single_readonly(&anomalies_sql),
        db.query_single_readonly(&idle_sql),
        db.query_single_readonly(&cases_sql),
        db.query_single_readonly(&groups_sql),
        db.query_single_readonly(receipts_sql),
        db.query_single_readonly(settled_sql),
        db.query_single_readonly(names_sql),
        db.query_single_readonly(state_sql),
        fetch_llm_cost(db, "30d"),
    );
    let Ok(money) = money else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/cost-governance",
            "postgres_unreachable",
        );
    };

    let names: HashMap<String, String> = names
        .map(|read| read.rows.iter().map(|r| (cell_str(r, 0), cell_str(r, 1))).collect())
        .unwrap_or_default();
    let name_of = |scope: &str| names.get(scope).filter(|n| !n.is_empty()).cloned();
    let state = state.map(|read| read.rows).unwrap_or_default();
    let budgets = budgets(&state);
    let collector = state.iter().find(|row| cell_str(row, 0).starts_with("observation-campaign:"));

    // Amounts in different currencies cannot be added. The one with the most records leads.
    let lead = money[0].rows.first();
    let currency = lead.map(|row| cell_str(row, 0)).unwrap_or_default();
    let (day_of_month, days_in_month) = lead
        .map(|row| (cell_i64(row, 7).unwrap_or(0), cell_i64(row, 8).unwrap_or(0)))
        .unwrap_or_default();
    let expected = |spent: f64, days: i64| {
        month_end(spent, u32::try_from(days).unwrap_or(0), u32::try_from(days_in_month).unwrap_or(0))
            .map(rounded)
    };
    let rows_of = |index: usize, column: usize| {
        let currency = currency.clone();
        money[index].rows.iter().filter(move |row| cell_str(row, column) == currency)
    };

    let scopes: Vec<Value> = rows_of(3, 1)
        .map(|row| {
            let id = cell_str(row, 0);
            let budget = budgets.get(&(id.clone(), currency.clone())).copied();
            with(
                amounts(row, 2),
                json!({
                    "name": name_of(&id), "service_count": cell_i64(row, 6).unwrap_or(0),
                    "expected": expected(amount(row, 3), day_of_month), "budget": budget, "id": id,
                }),
            )
        })
        .collect();
    let in_view: Vec<&Value> =
        scopes.iter().filter(|s| all || s["id"] == scope.as_str() || s["id"] == picked).collect();
    let sum = |key: &str| rounded(in_view.iter().filter_map(|s| s[key].as_f64()).sum());
    let month_spent = sum("month");
    let has_costs = lead.is_some();

    let spend = lead.map(|row| {
        json!({
            "currency": currency,
            "total": amount(row, 1),
            "from": cell_str(row, 3),
            "to": cell_str(row, 4),
            "day_count": cell_i64(row, 5).unwrap_or(0),
            "settled_until": cell_str(row, 6),
            "month": month_spent,
            "month_expected": expected(month_spent, day_of_month),
            "month_days": day_of_month,
            "days_in_month": days_in_month,
            "last_7_days": sum("last_7_days"),
            "previous_7_days": sum("previous_7_days"),
            "daily": rows_of(1, 0).map(|r| json!({
                "day": cell_str(r, 1), "amount": amount(r, 2), "incomplete": cell_bool(r, 3).unwrap_or(false),
            })).collect::<Vec<_>>(),
            "service_count": rows_of(2, 1).next().and_then(|r| cell_i64(r, 7)).unwrap_or(0),
            "services": rows_of(2, 1).map(|r| with(amounts(r, 2), json!({
                "name": cell_str(r, 0),
                "daily": serde_json::from_str::<Value>(&cell_str(r, 6)).unwrap_or(Value::Null),
            }))).collect::<Vec<_>>(),
            "scopes": in_view,
            "by_scope_and_service": rows_of(4, 2).map(|r| with(amounts(r, 3), json!({
                "scope": cell_str(r, 0), "service": cell_str(r, 1),
            }))).collect::<Vec<_>>(),
            "other_currencies": money[0].rows.iter().skip(1).map(|r| json!({
                "currency": cell_str(r, 0), "total": amount(r, 1),
            })).collect::<Vec<_>>(),
        })
    });

    // `None` means that the query failed, so nobody can say how many there are.
    let anomalies = anomalies.ok().map(|read| {
        let items: Vec<Value> = read
            .rows
            .iter()
            .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
            .map(|entry| {
                let scope = entry["scope"].as_str().unwrap_or_default().to_string();
                let mut item = json!({"scope_name": name_of(&scope)});
                for key in [
                    "event_id", "kind", "state", "day", "month", "scope", "service", "amount",
                    "expected_amount", "budget", "currency", "direction", "severity", "reason", "alert_min", "below_alert_min",
                    "recorded_at", "correlation_id",
                ] {
                    item[key] = entry[key].clone();
                }
                item
            })
            .collect();
        // A service that rises on several days is one thing to look at.
        let places: std::collections::HashSet<[&str; 5]> = items
            .iter()
            .map(|item| ["scope", "service", "kind", "month", "state"].map(|key| match key {
                "month" | "state" if item["kind"] != "budget" => "",
                _ => item[key].as_str().unwrap_or_default(),
            }))
            .collect();
        json!({
            "total": read.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0),
            "places": places.len(), "items": items,
        })
    });
    let idle = idle.ok().map(|read| {
        json!({
            "total": read.rows.first().and_then(|r| cell_i64(r, 4)).unwrap_or(0),
            "items": read.rows.iter().map(|r| json!({
                "id": cell_str(r, 0), "type": cell_str(r, 1), "measure": cell_str(r, 2), "name": cell_str(r, 3),
            })).collect::<Vec<_>>(),
        })
    });
    let cases = cases.ok().map(|read| {
        read.rows
            .iter()
            .map(|r| {
                json!({
                    "run_id": cell_str(r, 0), "action_type": cell_str(r, 1), "state": cell_str(r, 2),
                    "resource_ref": cell_str(r, 3), "resource_name": cell_str(r, 4),
                    "reason": cell_str(r, 5), "recorded_at": cell_str(r, 6),
                    "correlation_id": cell_str(r, 7),
                })
            })
            .collect::<Vec<_>>()
    });
    let settled = settled.ok().and_then(|read| read.rows.into_iter().next()).map(|r| {
        json!({
            "records": cell_i64(&r, 0).unwrap_or(0),
            "finished": cell_i64(&r, 1).unwrap_or(0),
            "rolled_back": cell_i64(&r, 2).unwrap_or(0),
        })
    });

    let receipt_rows = receipts.map(|read| read.rows).unwrap_or_default();
    let receipts: Vec<Value> = receipt_rows
        .iter()
        .map(|row| {
            let raw = cell_str(row, 2);
            let scope = subscription_scope_hash(raw.rsplit('/').next().unwrap_or(&raw));
            json!({
                "run_id": cell_str(row, 0),
                "package_id": cell_str(row, 1),
                "scope_label": name_of(&scope).unwrap_or(raw),
                "venue": cell_str(row, 3),
                "status": cell_str(row, 4),
                "observation_count": cell_i64(row, 5).unwrap_or(0),
                "trend_point_count": cell_i64(row, 6).unwrap_or(0),
                "budget_count": cell_i64(row, 7).unwrap_or(0),
                "recommendation_count": cell_i64(row, 8).unwrap_or(0),
                "utilization_count": cell_i64(row, 9).unwrap_or(0),
                "failure_reason": cell_str(row, 10),
                "recorded_at": cell_str(row, 11)
            })
        })
        .collect();

    // A subscription without a stored amount stays in the list, because its cost is not known.
    let mut options = vec![json!({"id": "all", "has_cost": has_costs})];
    options.extend(scopes.iter().map(|s| json!({"id": s["id"], "name": s["name"], "has_cost": true})));
    let known: Vec<String> =
        scopes.iter().filter_map(|s| s["id"].as_str().map(String::from)).collect();
    let mut without: Vec<(&String, &String)> = names
        .iter()
        .filter(|(id, _)| !known.contains(id) && !is_unattributed_subscription_key(id))
        .collect();
    without.sort_by_key(|(_, name)| name.to_lowercase());
    options.extend(without.iter().map(|(id, name)| json!({"id": id, "name": name, "has_cost": false})));

    let collector_status = collector.map(|row| cell_str(row, 2)).unwrap_or_default();
    let llm = &llm["data"];

    let data = json!({
        "filters": {
            "surface": surface,
            "budget": if all { "all" } else { scope.as_str() }
        },
        "collector_available": has_costs,
        "availability": {
            "available": has_costs,
            "latest_status": collector_status,
            "last_checked_at": collector.map(|row| cell_str(row, 3)),
            "latest_recorded_at": lead.map(|row| cell_str(row, 9)),
            "source_label_ko": source_label_ko("focus-cost-export"),
            "reason": if has_costs { Value::Null } else { json!("no_cost_stored") }
        },
        "spend": spend,
        "anomalies": anomalies,
        "idle": idle,
        "cases": cases,
        "settlements": settled,
        "budget_count": budgets.len(),
        "summary": {
            "observation_count": lead.and_then(|row| cell_i64(row, 2)),
            "observed_spend": has_costs.then_some(month_spent),
            "forecast_spend": expected(month_spent, day_of_month),
            "currency": has_costs.then_some(currency.as_str()),
            // Nobody estimates or settles savings yet, so both stay unknown and never read zero.
            "savings_candidates": Value::Null,
            "verified_savings": Value::Null
        },
        "llm_cross_reference": {
            "invocations": llm["model_invocations"],
            "priced_invocations": llm["priced_invocations"],
            "total_tokens": llm["total_tokens"],
            "cost_usd": llm["total_cost_usd"],
            "range": "30d"
        },
        "budget_options": options,
        "inventory_groups": groups.map(|read| read.rows).unwrap_or_default().iter().map(|row| json!({
            "group": cell_str(row, 0), "resource_count": cell_i64(row, 1).unwrap_or(0), "group_count": cell_i64(row, 2).unwrap_or(0),
        })).collect::<Vec<_>>(),
        "receipts": receipts,
        "receipt_count": receipt_rows.first().and_then(|row| cell_i64(row, 12)).unwrap_or(0),
        "uncollected_policy": {
            "zero_substitution_forbidden": true,
            "recovery_route": "/settings/integrations"
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "data": data
    })
}
