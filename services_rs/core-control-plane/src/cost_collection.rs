// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What Azure Cost Management says about each finished day, and how Core stores it.
//!
//! The answer of Azure has one row for each day and service, or for each day, resource and service.
//! `cost_observation` keeps every amount that Azure ever reported. `cost_observation_current` names
//! the latest amount of each day, because Azure corrects a day for some time.

use crate::observation_campaign_collectors::{arm_request_json, sha256_hex, utc_date_days_ago_iso};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::BTreeMap;

/// Long enough for a trend, and for the whole month of a budget.
const HISTORY_DAYS: u64 = 35;
/// Azure needs about two days until the cost of a day is complete.
pub(crate) const COMPLETE_AFTER_DAYS: u64 = 2;
const MAX_PAGES: usize = 20;
const MAX_RESOURCE_GROUPS: usize = 64;
const ARM: &str = "https://management.azure.com";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CostRow {
    /// `YYYY-MM-DD` in UTC.
    pub day: String,
    pub service: String,
    pub resource_arm_id: String,
    pub currency: String,
    pub amount: f64,
}

/// The costs of one subscription, or of its allowed resource groups.
#[derive(Clone, Debug, Default)]
pub(crate) struct ScopeCosts {
    pub subscription_id: String,
    /// One row for each day, service and currency.
    pub services: Vec<CostRow>,
    /// One row for each resource and currency, of the newest complete day.
    pub resources: Vec<CostRow>,
}

/// The newest day whose cost is complete.
pub(crate) fn newest_complete_day() -> String {
    utc_date_days_ago_iso(COMPLETE_AFTER_DAYS)[..10].to_string()
}

fn query(from: &str, to: &str, dimensions: &[&str]) -> String {
    let grouping: Vec<Value> =
        dimensions.iter().map(|name| json!({"type": "Dimension", "name": name})).collect();
    json!({
        "type": "ActualCost",
        "timeframe": "Custom",
        "timePeriod": {"from": from, "to": to},
        "dataset": {
            "granularity": "Daily",
            "aggregation": {"totalCost": {"name": "Cost", "function": "Sum"}},
            "grouping": grouping,
        }
    })
    .to_string()
}

/// Reads the costs, or fails as a whole: a part of the rows would look like a drop of the cost.
pub(crate) async fn read(
    subscription: &str,
    resource_groups: Option<&[String]>,
    token: &str,
) -> Result<ScopeCosts, String> {
    let groups = resource_groups.unwrap_or_default();
    if groups.len() > MAX_RESOURCE_GROUPS {
        return Err(String::from("too_many_resource_groups_for_cost"));
    }
    let base = format!("{ARM}/subscriptions/{subscription}");
    let scopes: Vec<String> = if groups.is_empty() {
        vec![base]
    } else {
        groups.iter().map(|group| format!("{base}/resourceGroups/{group}")).collect()
    };
    let day = newest_complete_day();
    let history = query(
        &utc_date_days_ago_iso(HISTORY_DAYS),
        &utc_date_days_ago_iso(1).replace("T00:00:00Z", "T23:59:59Z"),
        &["ServiceName"],
    );
    let newest = query(
        &format!("{day}T00:00:00Z"),
        &format!("{day}T23:59:59Z"),
        &["ResourceId", "ServiceName"],
    );
    let (mut services, mut resources) = (Vec::new(), Vec::new());
    for scope in &scopes {
        services.extend(read_pages(scope, token, &history).await?);
        resources.extend(read_pages(scope, token, &newest).await?);
    }
    Ok(ScopeCosts {
        subscription_id: subscription.to_string(),
        services: by_service(services),
        resources: by_resource(resources),
    })
}

async fn read_pages(scope: &str, token: &str, body: &str) -> Result<Vec<CostRow>, String> {
    let mut url =
        format!("{scope}/providers/Microsoft.CostManagement/query?api-version=2023-11-01");
    let mut rows = Vec::new();
    for _ in 0..MAX_PAGES {
        let answer = arm_request_json(Method::POST, &url, token, Some(body.to_string())).await?;
        rows.extend(parse(&answer)?);
        let properties = &answer["properties"];
        let has_more = properties["nextLink"].as_str().is_some_and(|link| !link.trim().is_empty());
        if !has_more {
            return Ok(rows);
        }
        url = crate::azure_log_observer_telemetry::extract_safe_arm_next_link(properties, ARM)
            .ok_or("cost_next_page_not_readable")?;
    }
    Err(String::from("cost_answer_has_too_many_pages"))
}

/// Reads the rows by the names of their columns. The order of the columns is not fixed.
fn parse(answer: &Value) -> Result<Vec<CostRow>, String> {
    let list = |name: &str| answer["properties"][name].as_array();
    let columns = list("columns").ok_or("cost_answer_without_columns")?;
    let place = |name: &str| {
        columns.iter().position(|column| {
            column["name"].as_str().is_some_and(|text| text.eq_ignore_ascii_case(name))
        })
    };
    let (Some(cost), Some(date), Some(currency)) =
        (place("Cost"), place("UsageDate"), place("Currency"))
    else {
        return Err(String::from("cost_answer_without_expected_columns"));
    };
    let (service, resource) = (place("ServiceName"), place("ResourceId"));
    let rows = list("rows").ok_or("cost_answer_without_rows")?;
    rows.iter()
        .map(|row| {
            let text = |index: Option<usize>| {
                index.and_then(|index| row[index].as_str()).unwrap_or("").trim().to_string()
            };
            let service = text(service);
            Ok(CostRow {
                day: day_of(&row[date]).ok_or("cost_row_without_day")?,
                service: if service.is_empty() { String::from("Azure") } else { service },
                resource_arm_id: text(resource),
                currency: Some(text(Some(currency)).to_ascii_uppercase())
                    .filter(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()))
                    .ok_or("cost_row_without_currency")?,
                amount: row[cost]
                    .as_f64()
                    .filter(|amount| amount.is_finite())
                    .ok_or("cost_row_without_amount")?,
            })
        })
        .collect::<Result<_, &str>>()
        .map_err(String::from)
}

/// Azure sends the day as the number `20261224`, or as text that starts with `2026-12-24`.
fn day_of(value: &Value) -> Option<String> {
    let digits: String = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.chars().filter(char::is_ascii_digit).take(8).collect(),
        _ => return None,
    };
    (digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..]))
}

fn by_service(rows: Vec<CostRow>) -> Vec<CostRow> {
    let mut sums: BTreeMap<(String, String, String), f64> = BTreeMap::new();
    for row in rows {
        *sums.entry((row.day, row.service, row.currency)).or_default() += row.amount;
    }
    // A credit can make a sum negative. The cost of that day is then zero.
    sums.into_iter()
        .map(|((day, service, currency), amount)| CostRow {
            day,
            service,
            resource_arm_id: String::new(),
            currency,
            amount: amount.max(0.0),
        })
        .collect()
}

/// The most expensive resource first.
fn by_resource(rows: Vec<CostRow>) -> Vec<CostRow> {
    let mut sums: BTreeMap<(String, String), CostRow> = BTreeMap::new();
    for row in rows.into_iter().filter(|row| !row.resource_arm_id.is_empty()) {
        let key = (row.resource_arm_id.to_ascii_lowercase(), row.currency.clone());
        match sums.get_mut(&key) {
            Some(sum) => {
                sum.amount += row.amount;
                if !sum.service.split(", ").any(|name| name == row.service) {
                    sum.service = format!("{}, {}", sum.service, row.service);
                }
            }
            None => {
                sums.insert(key, row);
            }
        }
    }
    let mut sums: Vec<CostRow> = sums.into_values().filter(|row| row.amount > 0.0).collect();
    sums.sort_by(|a, b| b.amount.total_cmp(&a.amount));
    sums
}

/// The total of one day, when the scope pays in US dollars only.
pub(crate) fn total_usd(costs: &ScopeCosts, day: &str) -> Option<f64> {
    let rows: Vec<&CostRow> = costs.services.iter().filter(|row| row.day == day).collect();
    (!rows.is_empty() && rows.iter().all(|row| row.currency == "USD"))
        .then(|| rows.iter().map(|row| row.amount).sum())
}

/// Stores every new or corrected amount. An amount that did not change adds nothing.
pub(crate) fn store_sql(scope: &str, rows: &[CostRow]) -> String {
    let records: Vec<Value> = rows
        .iter()
        .map(|row| {
            let service: String = row.service.chars().take(250).collect();
            let amount = format!("{:.6}", row.amount);
            let id = sha256_hex(
                format!("{scope}|{service}|{}|{}|{amount}", row.currency, row.day).as_bytes(),
            );
            json!({"id": format!("costobs:{id}"), "evidence": format!("sha256:{id}"),
                "service": service, "currency": row.currency, "day": row.day, "amount": amount})
        })
        .collect();
    let release = pg_quote_literal(&format!(
        "sha256:{}",
        sha256_hex(b"fdai_cost_governance:live-collector-v1")
    ));
    let (scope, records) =
        (pg_quote_literal(scope), pg_quote_literal(&Value::Array(records).to_string()));
    format!(
        "INSERT INTO vertical_package_activation ( \
             package_id, vertical_id, available, enabled, previously_enabled, availability_reasons, \
             package_version, image_digest, asset_manifest_digest, semantic_profile_digest, revision, \
             effective_at, ontology_release_id, ontology_release_digest, source_authority, updated_at \
         ) VALUES ( \
             'fdai_cost_governance', 'cost_governance', TRUE, TRUE, TRUE, '[]'::jsonb, \
             '1.0.0', {release}, {release}, {release}, 1, NOW(), 'ontology-live-v1', {release}, \
             'fdai.delivery.observation_campaign_collectors', NOW() \
         ) ON CONFLICT (package_id) DO NOTHING; \
         INSERT INTO cost_collection_cursor ( \
             package_id, scope_id, revision, analysis_revision, coverage_through_at, \
             retention_floor_at, updated_at \
         ) VALUES ( \
             'fdai_cost_governance', {scope}, 1, 0, NOW(), NOW() - INTERVAL '30 days', NOW() \
         ) ON CONFLICT (package_id, scope_id) DO UPDATE SET \
             revision = cost_collection_cursor.revision + 1, \
             coverage_through_at = GREATEST(cost_collection_cursor.coverage_through_at, NOW()), \
             updated_at = NOW(); \
         WITH reported AS ( \
             SELECT * FROM jsonb_to_recordset({records}::jsonb) AS r( \
                 id TEXT, evidence TEXT, service TEXT, currency TEXT, day DATE, amount NUMERIC) \
             WHERE day < (NOW() AT TIME ZONE 'UTC')::date \
         ), changed AS ( \
             SELECT r.* FROM reported r \
             LEFT JOIN cost_observation_current c ON c.package_id = 'fdai_cost_governance' \
                 AND c.scope_id = {scope} AND c.service_id = r.service \
                 AND c.currency = r.currency AND c.event_day = r.day \
             WHERE c.observation_id IS DISTINCT FROM r.id \
         ), kept AS ( \
             INSERT INTO cost_observation ( \
                 observation_id, package_id, scope_id, service_id, amount, currency, \
                 event_start_at, event_end_at, observed_at, recorded_at, \
                 source_authority, source_uri, completeness, \
                 ontology_release_id, ontology_release_digest, evidence_digest, retention_until \
             ) SELECT id, 'fdai_cost_governance', {scope}, service, amount, currency, \
                 day::timestamp AT TIME ZONE 'UTC', (day + 1)::timestamp AT TIME ZONE 'UTC', \
                 NOW(), NOW(), 'fdai.delivery.observation_campaign_collectors', \
                 'azure://cost-management/daily-by-service', 1.0000, \
                 'ontology-live-v1', {release}, evidence, NOW() + INTERVAL '90 days' \
             FROM changed ON CONFLICT (observation_id) DO NOTHING \
         ) \
         INSERT INTO cost_observation_current ( \
             package_id, scope_id, service_id, currency, event_day, observation_id, recorded_at \
         ) SELECT 'fdai_cost_governance', {scope}, service, currency, day, id, NOW() FROM changed \
         ON CONFLICT (package_id, scope_id, service_id, currency, event_day) DO UPDATE SET \
             observation_id = EXCLUDED.observation_id, recorded_at = EXCLUDED.recorded_at"
    )
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn answer(rows: Value) -> Value {
        json!({"properties": {"rows": rows, "columns": [{"name": "Cost"}, {"name": "UsageDate"},
            {"name": "ResourceId"}, {"name": "ServiceName"}, {"name": "Currency"}]}})
    }

    #[test]
    fn each_day_and_service_has_its_own_sum_in_its_own_currency() {
        let rows = parse(&answer(json!([
            [1.5, 20261223, "/s/a", "Storage", "KRW"], [2.0, 20261223, "/s/b", "Storage", "KRW"],
            [4.0, 20261224, "/s/a", "Storage", "KRW"], [-3.0, 20261224, "", "Bandwidth", "KRW"],
        ])))
        .expect("rows");
        let services = by_service(rows);
        let found: Vec<_> =
            services.iter().map(|r| (r.day.as_str(), r.service.as_str(), r.amount)).collect();
        assert_eq!(
            found,
            [("2026-12-23", "Storage", 3.5), ("2026-12-24", "Bandwidth", 0.0),
             ("2026-12-24", "Storage", 4.0)]
        );
        let costs = ScopeCosts { services, ..ScopeCosts::default() };
        assert_eq!(total_usd(&costs, "2026-12-24"), None, "won are not dollars");
    }

    #[test]
    fn a_resource_with_two_services_is_one_row_and_the_most_expensive_comes_first() {
        let rows = parse(&answer(json!([
            [1.0, 20261224, "/s/A", "Storage", "USD"], [2.5, "2026-12-24T00:00:00", "/s/a", "Bandwidth", "USD"],
            [3.0, 20261224, "/s/b", "Storage", "USD"], [9.0, 20261224, "", "Tax", "USD"],
        ])))
        .expect("rows");
        let found: Vec<_> = by_resource(rows).into_iter().map(|r| (r.service, r.amount)).collect();
        assert_eq!(found, [(String::from("Storage, Bandwidth"), 3.5), (String::from("Storage"), 3.0)]);
    }

    #[test]
    fn a_row_that_cannot_be_read_fails_the_whole_answer() {
        for row in [json!([1.0, "x", "", "S", "USD"]), json!([null, 20261224, "", "S", "USD"]),
            json!([1.0, 20261224, "", "S", ""])]
        {
            assert!(parse(&answer(json!([row]))).is_err());
        }
        assert!(parse(&json!({"properties": {"rows": []}})).is_err());
    }
}
