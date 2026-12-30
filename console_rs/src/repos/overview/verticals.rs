// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Results of each area. The rule results are the rows of the operating outcomes, so the two pages
//! always agree.

use super::*;

/// Records of finished work without a verdict on a resource.
const NON_VERDICT_RULES: [&str; 2] = ["llm-cost:t0-deterministic-bypass", "cost-governance:analytics-run"];

/// Area that a domain of the operating outcomes belongs to.
fn vertical_of(domain: &str) -> &'static str {
    match domain {
        "sec" | "cfg" => "change-safety",
        "cost" => "cost-governance",
        _ => "resilience",
    }
}

#[derive(Default)]
struct Area {
    rules: Vec<Value>,
    evaluated: i64,
    violated: i64,
    compliant: i64,
    abstained: i64,
    /// Total, open now and new in the period. `None` when the incidents could not be read.
    incidents: Option<(i64, i64, i64)>,
}

impl Area {
    fn add_rule(&mut self, rule: &Value) {
        let count = |key: &str| rule[key].as_i64().unwrap_or(0);
        self.violated += count("violated");
        self.compliant += count("compliant");
        self.abstained += count("abstained");
        self.evaluated += count("violated") + count("compliant") + count("abstained");
        self.rules.push(rule.clone());
    }

    fn to_value(&self) -> Value {
        json!({
            "observed_events": self.evaluated,
            "compliant_or_auto": self.compliant,
            "auto_rate_pct": decided_pass_pct(self.compliant, self.violated),
            "violated_rules": self.violated,
            "abstained": self.abstained,
            "rule_count": self.rules.len(),
            "open_risks": self.incidents.map(|i| i.1),
            "incidents_total": self.incidents.map(|i| i.0),
            "incidents_new": self.incidents.map(|i| i.2),
            "verified_savings": Value::Null,
            "rules": self.rules,
        })
    }
}

pub async fn fetch_verticals(db: &DbHandle, period: &str, scope: &str) -> Value {
    let in_scope = if scope == "all" { String::new() } else { format!(" AND {}", incident_scope_sql(scope)) };
    let q_iv = pg_quote_literal(period_interval_sql(period));
    let incidents_sql = format!(
        "SELECT COALESCE(projected_vertical, ''), count(*), \
           count(*) FILTER (WHERE {INCIDENT_STATE_SQL} NOT IN ('resolved', 'closed')), \
           count(*) FILTER (WHERE NULLIF(canonical_opened_at, '')::timestamptz >= now() - CAST({q_iv} AS interval)) \
         FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL}{in_scope} \
         GROUP BY 1 LIMIT 50"
    );
    // The incidents themselves come from the Operator, which does not know the scope.
    let incident_ids_sql = format!(
        "SELECT canonical_incident_id FROM operator_incident_projection \
         WHERE {CURRENT_INCIDENT_PREDICATE_SQL}{in_scope} AND {INCIDENT_STATE_SQL} NOT IN ('resolved', 'closed') LIMIT 5000"
    );
    let (outcomes, incidents, incident_ids, cost) = tokio::join!(
        fetch_outcomes(db, period, "auto-resolution", scope),
        db.query_single_readonly(&incidents_sql),
        db.query_single_readonly(&incident_ids_sql),
        fetch_cost_governance(db, "overview", scope),
    );
    if outcomes["measurement_status"] != "measured" {
        return db.not_measured("overview", "/api/v1/overview/verticals", "postgres_unreachable");
    }

    let mut areas: BTreeMap<&str, Area> = ["resilience", "change-safety", "cost-governance", "unattributed"]
        .into_iter()
        .map(|key| (key, Area { incidents: incidents.is_ok().then_some((0, 0, 0)), ..Area::default() }))
        .collect();
    let mut checked_at = "";
    for rule in outcomes["data"]["rule_outcomes"].as_array().into_iter().flatten() {
        if NON_VERDICT_RULES.contains(&rule["id"].as_str().unwrap_or_default()) {
            continue;
        }
        checked_at = checked_at.max(rule["evaluated_at"].as_str().unwrap_or_default());
        let key = vertical_of(rule["domain"].as_str().unwrap_or_default());
        if let Some(area) = areas.get_mut(key) {
            area.add_rule(rule);
        }
    }
    for row in incidents.map(|read| read.rows).unwrap_or_default() {
        let key = match cell_str(&row, 0).to_ascii_lowercase().replace('_', "-").as_str() {
            "resilience" => "resilience",
            "change-safety" => "change-safety",
            "cost-governance" => "cost-governance",
            _ => "unattributed",
        };
        if let Some(sum) = areas.get_mut(key).and_then(|area| area.incidents.as_mut()) {
            sum.0 += cell_i64(&row, 1).unwrap_or(0);
            sum.1 += cell_i64(&row, 2).unwrap_or(0);
            sum.2 += cell_i64(&row, 3).unwrap_or(0);
        }
    }

    let cost = &cost["data"];
    let area = |key: &str, more: Value| {
        let mut value = areas[key].to_value();
        if let (Some(value), Value::Object(more)) = (value.as_object_mut(), more) {
            value.extend(more);
        }
        value
    };
    let resilience = area("resilience", json!({
        "title": "운영 안정성", "title_en": "Reliability", "domains": ["sre"], "link": "/operations/incidents",
    }));
    let change_safety = area("change-safety", json!({
        "title": "보안 · 변경 안전", "title_en": "Security and change safety", "domains": ["sec", "cfg"],
        "link": "/governance/rules",
    }));
    let cost_governance = area("cost-governance", json!({
        "title": "비용 관리", "title_en": "Cost", "domains": ["cost"], "link": "/overview/cost-governance",
        "cost": {
            "currency": cost["spend"]["currency"], "month": cost["spend"]["month"],
            "month_expected": cost["spend"]["month_expected"], "settled_until": cost["spend"]["settled_until"],
            "anomalies": cost["anomalies"]["places"],
        },
    }));
    let checks = |key: &str| areas[key].evaluated;
    let attributed = checks("resilience") + checks("change-safety") + checks("cost-governance");
    let unattributed = areas["unattributed"].incidents;
    let known_incidents = unattributed.map(|_| {
        areas.values().filter_map(|area| area.incidents).map(|i| i.0).sum::<i64>()
    });

    let data = json!({
        "filters": { "period": period, "subscription": scope },
        "open_incident_ids": incident_ids.map(|read| read.rows.iter().map(|row| cell_str(row, 0)).collect::<Vec<_>>()).ok(),
        "axes": ["resilience", "change-safety", "cost-governance"],
        "event_count": outcomes["data"]["event_count"],
        "baseline_evaluations_total": attributed,
        "checked_at": (!checked_at.is_empty()).then_some(checked_at),
        "attributed_events": attributed,
        // Every rule belongs to an area. An incident can come without one.
        "unattributed_events": unattributed.map(|i| i.0),
        "unattributed_open": unattributed.map(|i| i.1),
        "incidents_total": known_incidents,
        "verticals": {
            "resilience": resilience,
            "change-safety": change_safety,
            "cost-governance": cost_governance,
        },
        "unattributed_policy": {
            "separated": true,
            "zero_substitution_forbidden": true,
            "zero_events_is_not_zero_percent": true
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "data": data
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_without_a_decision_has_no_share() {
        let mut area = Area::default();
        area.add_rule(&json!({"violated": 0, "compliant": 0, "abstained": 4, "violated_resources": []}));
        let value = area.to_value();
        assert!(value["auto_rate_pct"].is_null(), "{value}");
        assert_eq!(value["observed_events"], 4, "{value}");
        assert!(value["open_risks"].is_null(), "unread incidents are not zero: {value}");
    }
}
