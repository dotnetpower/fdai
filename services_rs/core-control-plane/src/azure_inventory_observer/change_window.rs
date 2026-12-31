// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! From when the change history of Azure is read.
//!
//! Every subscription keeps the time from which its next read starts. The time moves only after all
//! changes before it are stored, so neither a long collection interval, nor a failed read, nor a stop
//! of the service leaves a period that nobody read. The periods overlap, because Azure can show a
//! change late. A change that is already stored is not reported again.
use super::*;
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

pub(super) const WINDOW_KEY: &str = "runtime:azure-inventory:change-window:v1";
/// How far every read reaches back before the previous one.
pub(super) const OVERLAP_MS: i64 = 20 * 60 * 1_000;
/// Azure keeps the change history for 14 days.
const AZURE_KEEPS_MS: i64 = 14 * 24 * 60 * 60 * 1_000;
/// Azure Resource Graph answers for this many subscriptions at once.
const SUBSCRIPTIONS_PER_QUERY: usize = 1_000;

/// The changes from `from_ms`, oldest first. When not everything fits into one read, the rows are a
/// closed period and the next read goes on after it.
#[must_use]
pub fn resource_changes_kql(from_ms: i64) -> String {
    format!(
        "resourcechanges \
         | extend changeTime = todatetime(properties.changeAttributes.timestamp), \
         targetResourceId = tostring(properties.targetResourceId), \
         changeType = tostring(properties.changeType), \
         changedBy = tostring(properties.changeAttributes.changedBy), \
         changedByType = tostring(properties.changeAttributes.changedByType), \
         clientType = tostring(properties.changeAttributes.clientType), \
         correlationId = tostring(properties.changeAttributes.correlationId), \
         changesCount = toint(properties.changeAttributes.changesCount), \
         changes = properties.changes \
         | where changeTime >= datetime({}) \
         | project id, changeTime, targetResourceId, changeType, changedBy, changedByType, clientType, correlationId, changesCount, changes, subscriptionId, resourceGroup \
         | order by changeTime asc, id asc",
        format_iso_utc(from_ms)
    )
}

/// One part of the subscriptions and what was read for them.
pub(super) struct ReadChanges {
    subscriptions: Vec<String>,
    from_ms: i64,
    started_ms: i64,
    pub(super) page: ArgQueryPageResult,
}

fn scope_of(subscription: &str) -> String {
    scope_prefix_for_subscription(subscription)
}

/// The start of the next read. `handled_to` is the time of the last change that was stored when the
/// read did not reach the end of the history.
fn next_start(from_ms: i64, started_ms: i64, handled_to: Option<i64>) -> i64 {
    let settled = started_ms - OVERLAP_MS;
    handled_to.map_or(settled, |to| to.min(settled)).max(from_ms)
}

/// The start for each subscription. One without a start gets one that is stored at once, so that a
/// first read that fails does not move it. An installation that was updated goes on where the version
/// before it stopped.
async fn starts(
    client: &mut PgWireClient,
    subscriptions: &[String],
    now_ms: i64,
) -> Result<BTreeMap<String, i64>, String> {
    let rows = client
        .simple_query(&format!(
            "SELECT key, CASE WHEN key = {key} THEN value::text \
               ELSE value->'lanes'->'arg_deep'->>'completed_epoch_ms' END \
             FROM state_kv WHERE key IN ({key}, {status})",
            key = pg_quote_literal(WINDOW_KEY),
            status = pg_quote_literal(OBSERVER_STATUS_KV_KEY)
        ))
        .await?
        .rows;
    let cell = |wanted: &str| {
        rows.iter()
            .find(|row| row.first().and_then(Option::as_deref) == Some(wanted))
            .and_then(|row| row.get(1).cloned().flatten())
    };
    let stored = cell(WINDOW_KEY).and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    let before = if stored.is_none() {
        cell(OBSERVER_STATUS_KV_KEY).and_then(|raw| raw.parse::<i64>().ok())
    } else {
        None
    };
    let first = before.map_or(now_ms, |at| at.min(now_ms)) - OVERLAP_MS;
    let mut added = serde_json::Map::new();
    let starts = subscriptions
        .iter()
        .map(|subscription| {
            let scope = scope_of(subscription);
            let start = stored.as_ref().and_then(|value| value[&scope].as_i64()).unwrap_or_else(|| {
                added.insert(scope.clone(), json!(first));
                first
            });
            (scope, start)
        })
        .collect();
    if !added.is_empty() {
        store(client, &Value::Object(added)).await?;
    }
    Ok(starts)
}

async fn store(client: &mut PgWireClient, starts: &Value) -> Result<(), String> {
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = state_kv.value || EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(WINDOW_KEY),
            pg_quote_literal(&starts.to_string())
        ))
        .await
        .map(|_| ())
}

impl AzureInventoryObserverState {
    /// Reads the changes since the last complete read. An error belongs to one part, and that part is
    /// read again from the same time.
    pub(super) async fn read_changes(
        &self,
        arm_base: &str,
        token: &str,
        subscriptions: &[String],
    ) -> (Vec<ReadChanges>, Vec<String>) {
        let started_ms = current_unix_ms();
        let known = async {
            let dsn = self.config.database_url.as_deref().ok_or("FDAI_DATABASE_URL is not configured")?;
            let pg_cfg = PgConnectionConfig::from_dsn(dsn)?;
            let mut client = PgWireClient::checkout_pooled(&pg_cfg).await?;
            let known = starts(&mut client, subscriptions, started_ms).await;
            PgWireClient::checkin_pooled(&pg_cfg, client).await;
            known
        }
        .await;
        let known = match known {
            Ok(known) => known,
            Err(err) => return (Vec::new(), vec![format!("the last read time is unknown: {err}")]),
        };
        let mut parts = Vec::new();
        let mut errors = Vec::new();
        for part in subscriptions.chunks(SUBSCRIPTIONS_PER_QUERY) {
            let oldest = part.iter().filter_map(|id| known.get(&scope_of(id))).min().copied();
            let kept_since = started_ms - AZURE_KEEPS_MS;
            let mut from_ms = oldest.unwrap_or(started_ms - OVERLAP_MS);
            if from_ms < kept_since {
                eprintln!(
                    "[azure-inventory-observer] changes before {} are no longer kept by Azure; not read since {}",
                    format_iso_utc(kept_since),
                    format_iso_utc(from_ms)
                );
                from_ms = kept_since;
            }
            match self.query_with_renewal(arm_base, token, part, &resource_changes_kql(from_ms)).await {
                Ok(page) => parts.push(ReadChanges { subscriptions: part.to_vec(), from_ms, started_ms, page }),
                Err(err) => errors.push(err),
            }
        }
        (parts, errors)
    }
}

/// Stores the changes of one part and moves its start. Returns the resources that changed.
pub(super) async fn store_changes(
    pg_cfg: &PgConnectionConfig,
    read: &ReadChanges,
    cycle_seq: u64,
    now_iso: &str,
    own: &super::own_update::OwnUpdates,
) -> Vec<String> {
    let stored = super::delta_changes::persist_arg_delta_changes(pg_cfg, &read.page.rows, cycle_seq, now_iso, own).await;
    if !stored.complete {
        return stored.changed_ids;
    }
    let handled_to = if read.page.complete && stored.rows_taken == read.page.rows.len() {
        None
    } else {
        let last = read.page.rows[..stored.rows_taken].iter().rev().find_map(|row| {
            row["changeTime"].as_str().and_then(parse_iso8601_utc_ms)
        });
        Some(last.unwrap_or(read.from_ms))
    };
    let next = next_start(read.from_ms, read.started_ms, handled_to);
    let starts: serde_json::Map<String, Value> =
        read.subscriptions.iter().map(|id| (scope_of(id), json!(next))).collect();
    let moved = async {
        let mut client = PgWireClient::checkout_pooled(pg_cfg).await?;
        let moved = store(&mut client, &Value::Object(starts)).await;
        PgWireClient::checkin_pooled(pg_cfg, client).await;
        moved
    }
    .await;
    if let Err(err) = moved {
        eprintln!("[azure-inventory-observer] the last read time of changes not stored: {err}");
    }
    stored.changed_ids
}

#[cfg(test)]
mod tests {
    use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
    use super::super::delta_changes::{build_admin_alerts_from_arg_deltas, parse_arg_delta_change_rows};
    use super::*;

    const MINUTE: i64 = 60_000;

    #[test]
    fn the_next_read_starts_before_the_end_of_this_one_and_never_skips() {
        let (from, started) = (0, 600 * MINUTE);
        assert_eq!(next_start(from, started, None), 580 * MINUTE);
        assert_eq!(next_start(from, started, Some(90 * MINUTE)), 90 * MINUTE, "goes on after the last change");
        assert_eq!(next_start(from, started, Some(599 * MINUTE)), 580 * MINUTE, "late changes still count");
        assert_eq!(next_start(50 * MINUTE, 60 * MINUTE, None), 50 * MINUTE, "never moves back");
    }

    #[test]
    fn the_query_names_its_start_and_is_read_from_the_oldest_change() {
        let kql = resource_changes_kql(1_798_580_902_115);
        assert!(kql.contains("changeTime >= datetime(2026-12-29T"), "{kql}");
        assert!(kql.contains("properties.changes") && kql.contains("changedBy") && !kql.contains("ago("));
        assert!(kql.ends_with("order by changeTime asc, id asc"));
    }

    #[test]
    fn a_change_that_is_known_raises_nothing_and_another_one_of_the_same_resource_does() {
        let row = |time: &str, property: &str| {
            json!({ "targetResourceId": "/subscriptions/s-0000000000/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg",
                    "changeType": "Update", "changeTime": time, "changes": { property: { "newValue": "x" } } })
        };
        let rows = [row("2026-12-26T10:00:00Z", "properties.securityRules"), row("2026-12-26T10:03:00Z", "properties.defaultSecurityRules")];
        let parsed = parse_arg_delta_change_rows(&rows, "2026-12-26T10:05:00Z");
        let all = build_admin_alerts_from_arg_deltas(&parsed, |_| true, &ActiveMutes::default());
        assert_eq!(all.len(), 2);
        assert_ne!(all[0].dedup_key, all[1].dedup_key, "the bridge would hold the second one back");
        let new = build_admin_alerts_from_arg_deltas(&parsed, |ch| ch.change_time_iso.contains("10:03"), &ActiveMutes::default());
        assert_eq!(new.len(), 1);
        assert!(new[0].korean.as_ref().is_some_and(|(_, body)| body.contains("2026-12-26 10:03")));
        assert!(build_admin_alerts_from_arg_deltas(&parsed, |_| false, &ActiveMutes::default()).is_empty());
    }

    #[test]
    fn known_deletions_count_towards_a_burst_and_a_long_period_is_no_burst() {
        let rows = |step: u32| -> Vec<Value> {
            (0..5).map(|i| json!({ "changeType": "Delete", "changeTime": format!("2026-12-26T{:02}:0{i}:00Z", 5 + i * step),
                "targetResourceId": format!("/subscriptions/s-0000000000/resourceGroups/rg/providers/Microsoft.Compute/disks/d{i}") })).collect()
        };
        let quick = parse_arg_delta_change_rows(&rows(0), "2026-12-26T10:05:00Z");
        let alerts = build_admin_alerts_from_arg_deltas(&quick, |ch| ch.neutral_resource_id.ends_with("d4"), &ActiveMutes::default());
        assert_eq!(alerts.len(), 1);
        assert!(alerts[0].title.contains("in a short time"));
        assert!(build_admin_alerts_from_arg_deltas(&quick, |_| false, &ActiveMutes::default()).is_empty());
        let slow = parse_arg_delta_change_rows(&rows(1), "2026-12-26T10:05:00Z");
        let alerts = build_admin_alerts_from_arg_deltas(&slow, |_| true, &ActiveMutes::default());
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].korean.as_ref().map(|(title, _)| title.as_str()), Some("리소스 5개가 삭제됐습니다"));
    }
}

#[cfg(test)]
#[path = "change_window_pg_tests.rs"]
mod pg_tests;
