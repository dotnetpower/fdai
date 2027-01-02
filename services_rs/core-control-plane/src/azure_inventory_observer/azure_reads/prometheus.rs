// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One PromQL query in an Azure Monitor workspace, which keeps the managed Prometheus metrics of AKS clusters.

use super::*;
use crate::azure_log_observer::{http_json_request, AzureLogObserverState, CachedToken, PROMETHEUS_SCOPE};
use std::sync::OnceLock;

const LINES: usize = 30;
const NAMES: usize = 150;
/// About so many values of one line, which a chart still shows.
const POINTS: i64 = 120;

/// The step of a period, in minutes that people read well.
fn step_for(hours: i64) -> i64 {
    let fits = (hours * 60 / POINTS).max(1);
    [1, 2, 5, 10, 15, 30, 60, 120, 240, 360].into_iter().find(|step| *step >= fits).unwrap_or(720)
}

/// The labels of one line without its own name: what tells it from the others.
fn label_of(metric: &Value) -> String {
    let labels: Vec<String> = metric.as_object().into_iter().flatten()
        .filter(|(key, _)| !matches!(key.as_str(), "__name__" | "microsoft.resourceid" | "microsoft.subscriptionid" | "microsoft.resourcegroupname"))
        .filter_map(|(key, value)| Some(format!("{key}={}", value.as_str()?))).collect();
    if labels.is_empty() { String::from("all together") } else { labels.join(", ").chars().take(160).collect() }
}

/// Lines of `query_range`. A value that is no number, such as a share of nothing, is left out.
fn series_of(answer: &Value, query: &str, step: i64) -> Vec<Series> {
    let named: String = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let rows = answer["data"]["result"].as_array().into_iter().flatten();
    rows.map(|row| Series {
        step: format!("PT{step}M"),
        resource: label_of(&row["metric"]),
        metric: row["metric"]["__name__"].as_str().map_or_else(|| named.clone(), String::from),
        unit: String::from("value"),
        points: row["values"].as_array().into_iter().flatten().filter_map(|point| {
            let at = u64::try_from(point[0].as_f64()? as i64).ok()?;
            let value: f64 = point[1].as_str()?.parse().ok().filter(|n: &f64| n.is_finite())?;
            Some((format_utc_rfc3339(at).get(..16)?.to_string(), value))
        }).collect(),
        ..Series::default()
    }).collect()
}

impl Reader<'_> {
    /// The workspaces that hold the metrics of the target: itself, or those that an AKS cluster writes to.
    async fn metric_stores(&self, target: &str) -> Result<Vec<String>, String> {
        let ids = self.real_ids(&[target]).await;
        let of_kind = |kind: &str| ids.iter().filter(|id| id.to_ascii_lowercase().contains(kind)).cloned().collect::<Vec<_>>();
        let own = of_kind("/microsoft.monitor/accounts/");
        if !own.is_empty() {
            return Ok(own);
        }
        let clusters = of_kind("/microsoft.containerservice/managedclusters/");
        let [cluster] = clusters.as_slice() else {
            return Err(format!("{target} is neither one Azure Monitor workspace nor one AKS cluster"));
        };
        let cluster = cluster.replace('\'', "");
        let rows = self.fixed(&format!(
            "insightsresources | where type =~ 'microsoft.insights/datacollectionruleassociations' and id startswith '{cluster}/' | project rule = tolower(tostring(properties.dataCollectionRuleId)) \
             | join kind=inner (resources | where type =~ 'microsoft.insights/datacollectionrules' | mv-expand store = properties.destinations.monitoringAccounts | project rule = tolower(id), store = tostring(store.accountResourceId)) on rule \
             | where isnotempty(store) | distinct store"
        )).await?;
        let stores: Vec<String> = rows.iter().filter_map(|row| row["store"].as_str().map(String::from)).collect();
        if stores.is_empty() { Err(format!("{} sends no metrics to a managed Prometheus that FDAI can see. Use cluster or query for it", last_part(&cluster))) } else { Ok(stores) }
    }

    async fn ask_prometheus(&self, origin: &str, path: &str) -> Result<Value, String> {
        static TOKEN: OnceLock<RwLock<Option<CachedToken>>> = OnceLock::new();
        let token = AzureLogObserverState::acquire_cached_token(TOKEN.get_or_init(|| RwLock::new(None)), PROMETHEUS_SCOPE, false).await.map_err(|_| String::from("Azure gave no access to the Prometheus metrics"))?;
        http_json_request(Method::GET, &format!("{origin}{path}"), &token, None).await
    }

    pub(super) async fn prometheus(&self, read: &Value) -> Result<Found, String> {
        let target = read["target"].as_str().unwrap_or("");
        let stores = self.metric_stores(target).await?;
        let [store] = stores.as_slice() else {
            return Err(format!("several Azure Monitor workspaces fit, so give one of them as target: {}", stores.iter().map(|id| last_part(id)).collect::<Vec<_>>().join(", ")));
        };
        checked_read(&json!({"kind": "query", "target": store}), self.scope)?;
        let own = self.get(&format!("{store}?api-version=2023-04-03")).await?;
        let origin = own["properties"]["metrics"]["prometheusQueryEndpoint"].as_str().unwrap_or("").trim_end_matches('/').to_string();
        if origin.is_empty() {
            return Err(format!("{} has no address for queries", last_part(store)));
        }
        let (query, contains) = (read["query"].as_str().unwrap_or(""), read["contains"].as_str().unwrap_or("").to_ascii_lowercase());
        let refused = |why: String| {
            if why.starts_with("http 403") || why.starts_with("http 401") {
                crate::denied_reads::note_metrics_of(store, self.token);
                return format!("the reader identity of FDAI may not read the metrics in {}. It needs the role {} there", last_part(store), crate::denied_reads::OF_METRICS);
            }
            why
        };
        let mut found = Found::default();
        if query.is_empty() {
            let names = self.ask_prometheus(&origin, "/api/v1/label/__name__/values").await.map_err(refused)?;
            let all: Vec<&str> = names["data"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|name| name.to_ascii_lowercase().contains(&contains)).collect();
            found.total = all.len();
            found.lines.push(format!("{} metrics in {}{}", all.len(), last_part(store), if contains.is_empty() { String::new() } else { format!(" with {contains} in the name") }));
            found.lines.extend(all.iter().take(NAMES).map(ToString::to_string));
            if all.len() > NAMES {
                found.notes.push(format!("only {NAMES} names are shown. Use \"contains\" to see others"));
            }
            return Ok(found);
        }
        let hours = read["hours"].as_i64().unwrap_or(24);
        let ((from, to), step) = (period(hours), step_for(hours));
        let path = format!("/api/v1/query_range?query={}&start={}&end={}&step={step}m", in_url(query), in_url(&from), in_url(&to));
        let answer = self.ask_prometheus(&origin, &path).await.map_err(refused)?;
        let mut series = series_of(&answer, query, step);
        series.retain(|one| !one.points.is_empty());
        series.sort_by(|a, b| a.metric.cmp(&b.metric).then(b.rank("Average").total_cmp(&a.rank("Average"))));
        found.total = series.len();
        found.series = charts(&series, "Average");
        found.lines.push(format!("{} lines from {}, {from} to {to}, one value for each {step} minutes, ranked by their mean", series.len(), last_part(store)));
        found.lines.extend(series.iter().take(LINES).enumerate().map(|(at, one)| one.line("Average", at < MAX_SERIES)));
        if series.is_empty() {
            found.notes.push(String::from("no metric fits. The name or a label can be wrong, or nothing sends it. Without \"query\" and with \"contains\" the names are listed"));
        }
        if series.len() > LINES {
            found.notes.push(format!("{} lines with a lower mean are not shown, so sum or rank in the query", series.len() - LINES));
        }
        if let Some(said) = answer["warnings"].as_array().and_then(|all| all.first()).and_then(Value::as_str) {
            found.notes.push(said.chars().take(200).collect());
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_its_labels_and_only_real_numbers() {
        let answer = json!({"data": {"result": [
            {"metric": {"namespace": "shop", "pod": "web-1", "microsoft.resourceid": "/x"}, "values": [[1_767_225_600, "0.5"], [1_767_225_900, "NaN"], [1_767_226_200.0, "1.5"]]},
            {"metric": {}, "values": [[1_767_225_600, "+Inf"]]},
        ]}});
        let series = series_of(&answer, "sum(rate(x[5m]))  by\n(pod)", 5);
        assert_eq!((series[0].resource.as_str(), series[0].metric.as_str()), ("namespace=shop, pod=web-1", "sum(rate(x[5m])) by (pod)"));
        assert_eq!(series[0].points, [(String::from("2026-01-01T00:00"), 0.5), (String::from("2026-01-01T00:10"), 1.5)]);
        assert_eq!((series[1].resource.as_str(), series[1].points.len()), ("all together", 0));
    }

    #[test]
    fn a_long_period_gets_longer_steps() {
        assert_eq!([step_for(1), step_for(6), step_for(24), step_for(168), step_for(720)], [1, 5, 15, 120, 360]);
    }
}
