// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Outbound connections of App Service apps that fail because no port is left.
//!
//! Azure Monitor has no metric for this. The check "SNAT Port Exhaustion" of App Service counts the
//! connections of each instance, about 15 minutes late. It works from the Standard tier up. A full set of
//! ports alone is not told, because App Service gives an instance more ports when it can.

use super::{after, last_part, Measure, Use, APP};
use crate::observation_campaign_collectors::{arm_request_json, ARM_BASE_URL};
use fdai_contracts::digest::now_unix_secs_i64;
use fdai_http_runtime::format_utc_rfc3339;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::Value;

pub(super) const QUERY: &str = "resources | where type =~ 'microsoft.web/sites' and properties.state =~ 'Running' \
    and tostring(properties.sku) !in~ ('', 'Free', 'Shared', 'Basic', 'Dynamic', 'FlexConsumption') \
    | project id, type, resourceGroup";
/// An hour, and the time that the counts are late.
const WINDOW: i64 = 75 * 60;

pub(super) async fn read(id: &str, token: &str) -> Result<Vec<Use>, String> {
    let now = now_unix_secs_i64();
    let at = |secs: i64| format_utc_rfc3339(secs.max(0).unsigned_abs()).replace(':', "%3A");
    let url = format!(
        "{ARM_BASE_URL}{id}/detectors/SNAT_Port_Exhaustion?api-version=2023-12-01&startTime={}&endTime={}",
        at(now - WINDOW),
        at(now)
    );
    let failed = failed_connections(&arm_request_json(Method::GET, &url, token, None).await?)?;
    Ok(vec![Use {
        holder: id.to_string(),
        what: APP,
        name: last_part(id).to_string(),
        place: after(id, "resourceGroups").to_string(),
        measure: Measure::Failed(failed),
    }])
}

/// The rows look like `["2026-12-31T13:10:00Z", "Failed(<instance>)", 83]`. An app without connections has none.
fn failed_connections(answer: &Value) -> Result<f64, String> {
    let tables = answer["properties"]["dataset"].as_array().ok_or("the check of App Service answered without data")?;
    let rows = tables.iter().flat_map(|one| one["table"]["rows"].as_array().into_iter().flatten());
    let count = |row: &Value| row[1].as_str().filter(|name| name.starts_with("Failed(")).and_then(|_| row[2].as_f64());
    Ok(rows.filter_map(count).sum())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    /// The shape that Azure answered for an app that ran out of ports.
    #[test]
    fn only_failed_connections_of_every_instance_are_counted() {
        let table = |rows: Value| json!({"table": {"rows": rows}});
        let answer = json!({"properties": {"dataset": [
            table(json!([["Critical", "Failed SNAT connections detected.", "Description", "<markdown>text</markdown>", "False", "[]"]])),
            table(json!([["worker-1"]])), table(json!([])),
            table(json!([["2026-12-31T13:10:00Z", "worker-1(TCP_Allocated)", 256], ["2026-12-31T13:10:00Z", "worker-1(TCP_Used)", 256]])),
            table(json!([["2026-12-31T13:10:00Z", "Failed(worker-1)", 83], ["2026-12-31T13:10:00Z", "Pending(worker-1)", 85], ["2026-12-31T13:15:00Z", "Failed(worker-2)", 4]])),
            table(json!([["2026-12-31T13:10:00Z", "Successful(worker-1)", 322]])),
        ]}});
        assert_eq!(failed_connections(&answer), Ok(87.0));
        let idle = json!({"properties": {"dataset": [table(json!([["Info", "No SNAT data found for the selected time range.", "", "", "False", "null"]]))]}});
        assert_eq!(failed_connections(&idle), Ok(0.0));
        assert!(failed_connections(&json!({"error": {}})).is_err());
    }
}
