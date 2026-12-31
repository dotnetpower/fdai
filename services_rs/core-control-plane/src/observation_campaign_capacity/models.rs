// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How close the deployed AI models are to their limits, and the requests that they refused.
//!
//! A deployment has a limit of tokens and of requests in a minute. The highest five minutes of the last
//! hour are compared with it. Azure counts the longest possible answer against the limit, so requests can
//! be refused earlier. That is why refused requests are counted as well. A deployment with reserved
//! throughput has no such limit, and only its refused requests are told.

use super::{last_part, metric, points, Measure, Use, MODEL, OWN_MODEL};
use crate::observation_campaign_collectors::{arm_get_paginated_values_bounded, ARM_BASE_URL};
use crate::observation_campaign_expiry::text;
use fdai_http_runtime::serde_json::Value;
use std::collections::BTreeMap;

pub(super) const QUERY: &str = "resources | where type =~ 'microsoft.cognitiveservices/accounts' \
    | project id, type, resourceGroup, host = tolower(tostring(properties.customSubDomainName))";
const MINUTES_OF_A_POINT: f64 = 5.0;

/// The first part of the address of the AI account that FDAI itself uses.
pub(super) fn own_host() -> Option<String> {
    ["AZURE_OPENAI_ENDPOINT", "FDAI_LLM_ENDPOINT"].iter().find_map(|name| host_of(&fdai_contracts::runtime_settings::var(name).ok()?))
}

fn host_of(endpoint: &str) -> Option<String> {
    let host = endpoint.trim().split_once("://")?.1.split(['.', '/', ':']).next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

pub(super) async fn read(id: &str, is_own: bool, token: &str) -> Result<Vec<Use>, String> {
    let url = format!("{ARM_BASE_URL}{id}/deployments?api-version=2024-10-01");
    let (deployments, is_cut) = arm_get_paginated_values_bounded(&url, token).await?;
    if is_cut {
        return Err(String::from("the list of deployments was cut"));
    }
    if deployments.is_empty() {
        return Ok(Vec::new());
    }
    let (requests, tokens) = tokio::join!(
        metric(id, "ModelRequests", "Total", "ModelDeploymentName eq '*' and StatusCode eq '*'", token),
        metric(id, "TotalTokens", "Total", "ModelDeploymentName eq '*'", token),
    );
    Ok(uses(id, is_own, &deployments, &requests?, &tokens?))
}

/// Each deployment with the sums of its series, by status and by time.
fn sums(answer: &Value, name: &str) -> BTreeMap<String, Vec<(String, String, f64)>> {
    let mut found: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for ((series, at), total) in points(answer, name, "total") {
        let of = |key: &str| series.split(',').find_map(|part| part.strip_prefix(key)).unwrap_or_default().to_string();
        found.entry(of("modeldeploymentname=").to_ascii_lowercase()).or_default().push((of("statuscode="), at, total));
    }
    found
}

/// The most of one kind that was used in a minute, over five minutes.
fn highest(values: &[(String, String, f64)]) -> f64 {
    let mut times: BTreeMap<&str, f64> = BTreeMap::new();
    for (_, at, total) in values {
        *times.entry(at).or_default() += total;
    }
    times.into_values().fold(0.0, f64::max) / MINUTES_OF_A_POINT
}

fn uses(id: &str, is_own: bool, deployments: &[Value], requests: &Value, tokens: &Value) -> Vec<Use> {
    let (requests, tokens) = (sums(requests, "ModelRequests"), sums(tokens, "TotalTokens"));
    let none = Vec::new();
    let mut found = Vec::new();
    for deployment in deployments {
        let name = text(deployment, "name");
        let key = name.to_ascii_lowercase();
        let (asked, spent) = (requests.get(&key).unwrap_or(&none), tokens.get(&key).unwrap_or(&none));
        let of = |measure| Use {
            holder: id.to_string(),
            what: if is_own { OWN_MODEL } else { MODEL },
            name: name.clone(),
            place: last_part(id).to_string(),
            measure,
        };
        let limit = |kind: &str| {
            let limits = deployment["properties"]["rateLimits"].as_array().into_iter().flatten();
            let per_minute = |one: &Value| {
                let seconds = one["renewalPeriod"].as_f64().filter(|seconds| *seconds > 0.0)?;
                Some(one["count"].as_f64()? * 60.0 / seconds)
            };
            limits.filter(|one| text(one, "key").eq_ignore_ascii_case(kind)).find_map(per_minute).filter(|limit| *limit > 0.0)
        };
        let answered: Vec<_> = asked.iter().filter(|(status, ..)| status != "429").cloned().collect();
        let shares = [("tokens", "token", highest(spent)), ("requests", "request", highest(&answered))];
        let shares = shares.into_iter().filter_map(|(unit, kind, used)| Some((unit, used, limit(kind)?)));
        if let Some((unit, used, limit)) = shares.max_by(|a, b| (a.1 / a.2).total_cmp(&(b.1 / b.2))) {
            found.push(of(Measure::Rate { used, limit, unit }));
        }
        let all: f64 = asked.iter().map(|(.., total)| total).sum();
        let refused = all - answered.iter().map(|(.., total)| total).sum::<f64>();
        found.push(of(Measure::Refused { count: refused, of: all }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    const ACCOUNT: &str = "/subscriptions/sub-a/resourceGroups/rg-a/providers/Microsoft.CognitiveServices/accounts/ai-a";

    fn series(metric: &str, name: &str, status: &str, values: [f64; 2]) -> Value {
        json!({"name": {"value": metric}, "timeseries": [{
            "metadatavalues": [{"name": {"value": "modeldeploymentname"}, "value": name}, {"name": {"value": "statuscode"}, "value": status}],
            "data": [{"timeStamp": "a", "total": values[0]}, {"timeStamp": "b", "total": values[1]}, {"timeStamp": "c"}]}]})
    }

    #[test]
    fn the_nearest_limit_and_refused_requests_of_each_deployment_are_told() {
        let deployment = |name: &str, requests: f64, tokens: f64| json!({"name": name, "properties": {"rateLimits": [
            {"key": "request", "renewalPeriod": 10, "count": requests}, {"key": "token", "renewalPeriod": 60, "count": tokens}]}});
        let reserved = json!({"name": "reserved", "properties": {}});
        let requests = json!({"value": [
            series("ModelRequests", "Chat", "200", [100.0, 450.0]), series("ModelRequests", "Chat", "429", [0.0, 150.0]),
            series("ModelRequests", "reserved", "429", [3.0, 4.0]),
        ]});
        let tokens = json!({"value": [series("TotalTokens", "Chat", "", [1_000.0, 9_000.0])]});
        let found = uses(ACCOUNT, true, &[deployment("chat", 20.0, 2_000.0), reserved, deployment("idle", 1.0, 1_000.0)], &requests, &tokens);
        let told: Vec<_> = found.iter().map(|one| (one.name.as_str(), one.what, one.measure)).collect();
        assert_eq!(told, [
            ("chat", OWN_MODEL, Measure::Rate { used: 1_800.0, limit: 2_000.0, unit: "tokens" }),
            ("chat", OWN_MODEL, Measure::Refused { count: 150.0, of: 700.0 }),
            ("reserved", OWN_MODEL, Measure::Refused { count: 7.0, of: 7.0 }),
            ("idle", OWN_MODEL, Measure::Rate { used: 0.0, limit: 6.0, unit: "requests" }),
            ("idle", OWN_MODEL, Measure::Refused { count: 0.0, of: 0.0 }),
        ]);
    }

    #[test]
    fn the_account_of_fdai_is_known_by_its_address() {
        assert_eq!(host_of("https://AI-a.openai.azure.com/"), Some("ai-a".into()));
        assert_eq!(host_of("https://ai-a.cognitiveservices.azure.com:443/openai"), Some("ai-a".into()));
        assert_eq!(host_of("ai-a"), None);
    }
}
