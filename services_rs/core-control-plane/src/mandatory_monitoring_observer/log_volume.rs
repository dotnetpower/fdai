// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells when the billed logs of a day grow far beyond the days before. Nothing is switched off:
//! a detection may need the logs, so a person decides.

use std::collections::BTreeMap;

use fdai_http_runtime::serde_json::Value;

use super::collectors::s;
use super::{MandatoryMonitoringObserverState, MandatoryTelemetrySource};
use crate::operational_alert_dispatcher::{
    dispatch_conditional_alert, resolve_open_alerts, AlertSeverity, OperationalAlertEvent,
};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

/// `Usage` counts what Azure bills and holds no content of a log.
pub(crate) const LA_LOG_VOLUME_KQL: &str = "\
Usage \
| where TimeGenerated >= startofday(ago(8d)) and TimeGenerated < startofday(now()) and IsBillable \
| summarize Gb = sum(Quantity) / 1000 by Table = DataType, Day = startofday(TimeGenerated)";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const SOURCE: &str = "log_volume";
pub(crate) const ALERT_KIND: &str = "log_volume_growth";
/// The last hours of a day reach `Usage` late.
const SETTLE_MS: i64 = 3 * 60 * 60 * 1000;
const MIN_DAYS_BEFORE: usize = 3;
const MIN_GROWTH_GB: f64 = 1.0;
/// List price of a GB in US dollars, rounded.
const USD_PER_GB: f64 = 3.0;

#[derive(Debug, PartialEq)]
struct Growth {
    usual_gb: f64,
    now_gb: f64,
    /// Tables with the largest increase, and the increase in GB.
    tables: Vec<(String, f64)>,
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => 0.0,
        n if n % 2 == 1 => values[middle],
        _ => (values[middle - 1] + values[middle]) / 2.0,
    }
}

/// Compares the last whole day with the median of the days before. `Err` when there are too few.
fn judge(rows: &[Value], last_day: i64) -> Result<Option<Growth>, &'static str> {
    let mut tables: BTreeMap<String, BTreeMap<i64, f64>> = BTreeMap::new();
    let mut days: BTreeMap<i64, f64> = BTreeMap::new();
    for row in rows {
        let Some(day) = parse_iso8601_utc_ms(&s(row, "Day")).map(|ms| ms.div_euclid(DAY_MS)) else { continue };
        let gb = row["Gb"].as_f64().unwrap_or(0.0);
        *tables.entry(s(row, "Table")).or_default().entry(day).or_default() += gb;
        *days.entry(day).or_default() += gb;
    }
    let before: Vec<i64> = days.keys().copied().filter(|day| *day < last_day).collect();
    if before.len() < MIN_DAYS_BEFORE {
        return Err("too_few_days");
    }
    let usual = |of: &BTreeMap<i64, f64>| median(before.iter().map(|day| of.get(day).copied().unwrap_or(0.0)).collect());
    let last = |of: &BTreeMap<i64, f64>| of.get(&last_day).copied().unwrap_or(0.0);
    let (usual_gb, now_gb) = (usual(&days), last(&days));
    if now_gb < 2.0 * usual_gb || now_gb - usual_gb < MIN_GROWTH_GB {
        return Ok(None);
    }
    let mut grown: Vec<(String, f64)> = tables.into_iter().map(|(table, of)| (table, last(&of) - usual(&of))).collect();
    grown.sort_by(|a, b| b.1.total_cmp(&a.1));
    grown.retain(|(_, gb)| *gb > 0.0);
    grown.truncate(3);
    Ok(Some(Growth { usual_gb, now_gb, tables: grown }))
}

impl MandatoryMonitoringObserverState {
    /// Runs once for each day. The detections do not depend on it.
    pub(crate) async fn watch_log_volume(&self, src: &dyn MandatoryTelemetrySource, now_ms: i64) {
        use std::sync::atomic::Ordering::Relaxed;
        let last_day = (now_ms - SETTLE_MS).div_euclid(DAY_MS) - 1;
        if self.log_volume_day.load(Relaxed) >= last_day {
            return;
        }
        let workspaces = self.effective_workspace_ids().await;
        if workspaces.is_empty() {
            return;
        }
        // The next cycle tries again when a workspace did not answer.
        let Ok(read) = src.query_log_analytics_multi(&workspaces, LA_LOG_VOLUME_KQL, "P9D").await else { return };
        if !read.failed_workspaces.is_empty() {
            return;
        }
        let growth = judge(&read.rows, last_day);
        let mut client = self.persistence.checkout_client().await;
        match growth {
            Ok(Some(growth)) => {
                dispatch_conditional_alert(client.as_mut(), alert(&growth, last_day), "").await;
            }
            Ok(None) => {
                if let Some(client) = client.as_mut() {
                    // When this fails, the next day ends the alert.
                    let _ = resolve_open_alerts(client, SOURCE, ALERT_KIND, |_, _| true).await;
                }
            }
            Err(_) => {}
        }
        self.log_volume_day.store(last_day, Relaxed);
    }
}

fn alert(growth: &Growth, day: i64) -> OperationalAlertEvent {
    let tables: Vec<String> = growth.tables.iter().map(|(table, gb)| format!("{table} +{gb:.1}GB")).collect();
    let more_usd = (growth.now_gb - growth.usual_gb) * 30.0 * USD_PER_GB;
    OperationalAlertEvent {
        source: String::from(SOURCE),
        alert_kind: String::from(ALERT_KIND),
        severity: AlertSeverity::Medium,
        subscription_id: String::new(),
        resource_id: String::from("log-analytics/billed-volume"),
        title: format!("Billed logs grew from {:.1} GB to {:.1} GB a day", growth.usual_gb, growth.now_gb),
        summary: format!(
            "하루 로그 양이 평소 {:.1}GB에서 {:.1}GB로 늘었습니다. 이 양이 계속되면 한 달에 약 {more_usd:.0}달러가 더 나옵니다. 많이 늘어난 표: {}",
            growth.usual_gb,
            growth.now_gb,
            tables.join(", ")
        ),
        recommended_guard: None,
        evidence_digest: format!("log-volume:{day}"),
        observed_at: fdai_http_runtime::format_utc_rfc3339_now(),
    }
}

#[cfg(test)]
mod tests {
    use fdai_http_runtime::serde_json::json;

    use super::*;

    fn rows(table: &str, by_day: &[f64]) -> Vec<Value> {
        let day = |i: usize| super::super::collectors::format_iso_utc(i as i64 * DAY_MS);
        by_day.iter().enumerate().map(|(i, gb)| json!({"Table": table, "Day": day(i), "Gb": gb})).collect()
    }

    #[test]
    fn only_a_large_growth_beyond_the_usual_day_is_told() {
        let quiet = rows("AppTraces", &[5.0, 5.2, 4.8, 5.1, 9.0]);
        assert_eq!(judge(&quiet, 4), Ok(None), "less than twice the usual");
        assert_eq!(judge(&rows("AppTraces", &[0.01, 0.01, 0.01, 0.9]), 3), Ok(None), "too small to matter");
        assert!(judge(&rows("AppTraces", &[1.0, 1.0, 50.0]), 2).is_err(), "too few days");
        // One loud day before does not hide the next one.
        assert!(judge(&rows("AppTraces", &[5.0, 5.0, 40.0, 5.0, 40.0]), 4).unwrap().is_some());

        // A new kind of log counts from its first day.
        let mut new = rows("AppTraces", &[5.0, 5.0, 5.0, 5.0]);
        new.push(json!({"Table": "NTANetAnalytics", "Day": "1970-01-04T00:00:00Z", "Gb": 7.5}));
        let growth = judge(&new, 3).unwrap().unwrap();
        assert_eq!((growth.usual_gb, growth.now_gb), (5.0, 12.5));
        assert_eq!(growth.tables, [(String::from("NTANetAnalytics"), 7.5)]);
        assert!(alert(&growth, 3).summary.contains("약 675달러"));
    }
}
