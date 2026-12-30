// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the threat feeds of the settings on their interval, and records the result for the Console.
//!
//! No address is asked unless both the addresses and the interval are set. The settings are read before
//! each run, so a change in the Console needs no restart. A person can also ask for a run now.
#![deny(clippy::all)]

use super::threat_intel_cycle::{run_threat_intel_cycle, ThreatFeedEndpointSpec, ThreatIntelCycleSummary};
use super::SubscriptionShieldGatewayState;
use fdai_contracts::runtime_settings;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::time::Duration;

/// Read by the Console: the last run, the CVEs that the feeds report now, and its request for a run.
const STATUS_KEY: &str = "runtime:threat-feeds:latest:v1";
const HOT_CVES_KEY: &str = "runtime:threat-intel-hot-cves:v1";
const REQUEST_KEY: &str = "operator-state:vulnerability-data:threat-feeds:request";
const TICK: Duration = Duration::from_secs(30);
const SHORTEST_INTERVAL_S: i64 = 300;
const MOST_FEEDS: usize = 12;

fn now_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn feeds_of(addresses: &str) -> Vec<ThreatFeedEndpointSpec> {
    addresses
        .split([',', '\n'])
        .map(str::trim)
        .filter(|address| address.starts_with("https://"))
        .take(MOST_FEEDS)
        .map(|address| ThreatFeedEndpointSpec { url: address.to_string(), domain_override: None, tier_override: None })
        .collect()
}

/// A run is due when the interval has passed or a person asked after the last run.
fn is_due(interval_s: Option<i64>, last_run_s: i64, asked_s: i64, now_s: i64) -> bool {
    asked_s > last_run_s || interval_s.is_some_and(|interval| now_s - last_run_s >= interval)
}

fn status_of(summary: &ThreatIntelCycleSummary, at_s: i64, received_before_s: i64) -> Value {
    let status = match (summary.feeds_succeeded, summary.feeds_failed) {
        (0, _) => "failed",
        (_, 0) => "succeeded",
        _ => "partial",
    };
    json!({
        "status": status,
        "at_unix": at_s,
        "received_unix": if summary.feeds_succeeded > 0 { at_s } else { received_before_s },
        "feeds": summary.feeds_requested,
        "failed_hosts": summary.failed_hosts,
        "items_observed": summary.quarantined_items,
        "exploited_cves": summary.fast_path_hot_cves_registered,
    })
}

async fn query(dsn: &str, sql: &str) -> Result<Vec<Vec<Option<String>>>, String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
    let mut client = PgWireClient::checkout_pooled(&config).await?;
    let rows = client.simple_query(sql).await?.rows;
    PgWireClient::checkin_pooled(&config, client).await;
    Ok(rows)
}

async fn read(dsn: &str, key: &str) -> Result<Value, String> {
    let rows = query(dsn, &format!("SELECT value::text FROM state_kv WHERE key = '{key}'")).await?;
    let text = rows.first().and_then(|row| row.first().cloned().flatten());
    Ok(text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Value::Null))
}

async fn write(dsn: &str, key: &str, value: &Value) -> Result<(), String> {
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{key}', {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        pg_quote_literal(&value.to_string())
    );
    query(dsn, &sql).await.map(|_| ())
}

async fn run_when_due(state: &SubscriptionShieldGatewayState, dsn: &str) -> Result<(), String> {
    let setting = |name: &str| runtime_settings::var(name).unwrap_or_default();
    let feeds = feeds_of(&setting("FDAI_THREAT_INTEL_FEED_URLS"));
    let switched_off = matches!(setting("FDAI_THREAT_INTEL_SYNC").trim().to_ascii_lowercase().as_str(), "0" | "false");
    let interval = setting("FDAI_THREAT_INTEL_POLL_SECS")
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|seconds| !switched_off && *seconds >= SHORTEST_INTERVAL_S);
    let mut last = read(dsn, STATUS_KEY).await?;
    if feeds.is_empty() || fdai_contracts::outbound_addresses::public_downloads_off() {
        // Feeds that nobody reads any more are not a job that fails.
        if !last.is_null() && last["status"] != "disabled" {
            last["status"] = json!("disabled");
            write(dsn, STATUS_KEY, &last).await?;
        }
        return Ok(());
    }
    let asked = read(dsn, REQUEST_KEY).await?["at_unix"].as_i64().unwrap_or(0);
    let now = now_s();
    if !is_due(interval, last["at_unix"].as_i64().unwrap_or(0), asked, now) {
        return Ok(());
    }
    let summary = run_threat_intel_cycle(state, &feeds, false).await;
    // The CVE list first: when the status is there, the list belongs to it.
    let hot_cves = state.ledger.read().map(|ledger| json!(ledger.dynamic_rules.hot_cve_expiries_ms)).ok();
    if let Some(hot_cves) = hot_cves {
        write(dsn, HOT_CVES_KEY, &json!({ "active_hot_cves": hot_cves })).await?;
    }
    let mut status = status_of(&summary, now.max(asked), last["received_unix"].as_i64().unwrap_or(0));
    status["poll_interval_secs"] = json!(interval.unwrap_or(0));
    write(dsn, STATUS_KEY, &status).await
}

/// Checks every half minute whether a run is due, while Core runs.
pub fn spawn_threat_feed_schedule(state: SubscriptionShieldGatewayState) {
    let Ok(dsn) = std::env::var("FDAI_DATABASE_URL") else { return };
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        loop {
            if let Err(error) = run_when_due(&state, &dsn).await {
                eprintln!("[threat-feeds] result not stored: {error}");
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_needs_an_interval_or_a_newer_request() {
        assert!(!is_due(None, 0, 0, 10_000), "without an interval nothing runs by itself");
        assert!(is_due(Some(3_600), 1_000, 0, 4_600));
        assert!(!is_due(Some(3_600), 1_000, 0, 4_599));
        assert!(is_due(None, 1_000, 1_001, 1_002));
        assert!(!is_due(None, 1_001, 1_001, 1_002), "one request gives one run");
    }

    #[test]
    fn a_run_without_an_answer_keeps_the_time_of_the_last_data() {
        let failed = ThreatIntelCycleSummary { feeds_requested: 1, feeds_failed: 1, failed_hosts: vec![String::from("feeds.example.com")], ..Default::default() };
        let status = status_of(&failed, 900, 300);
        assert_eq!((status["status"].as_str(), status["received_unix"].as_i64()), (Some("failed"), Some(300)));
        assert_eq!(status["failed_hosts"][0], "feeds.example.com");
        let partly = ThreatIntelCycleSummary { feeds_succeeded: 1, feeds_failed: 1, ..Default::default() };
        assert_eq!(status_of(&partly, 900, 300)["status"], "partial");
        assert_eq!(status_of(&partly, 900, 300)["received_unix"], 900);
    }

    #[test]
    fn only_secure_addresses_are_read() {
        let feeds = feeds_of("https://a.example.com/x, http://b.example.com,\nhttps://c.example.com/y");
        assert_eq!(feeds.iter().map(|f| f.url.as_str()).collect::<Vec<_>>(), ["https://a.example.com/x", "https://c.example.com/y"]);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_result_is_stored_for_the_console() {
        crate::test_database::with_test_database(|db| async move {
            assert!(read(&db.dsn, STATUS_KEY).await.expect("read").is_null());
            write(&db.dsn, STATUS_KEY, &json!({ "status": "failed", "note": "it's" })).await.expect("write");
            write(&db.dsn, STATUS_KEY, &json!({ "status": "succeeded" })).await.expect("write again");
            assert_eq!(read(&db.dsn, STATUS_KEY).await.expect("read")["status"], "succeeded");
        })
        .await;
    }
}
