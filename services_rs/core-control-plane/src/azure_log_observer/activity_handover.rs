// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the version before an update already raised.
//!
//! The first read after an update covers minutes that the older version read as well, and that version
//! kept no list of its alerts. Its records name the event, so they show the same alert for certain. Only
//! a receipt of a channel shows that people got it. Without one the alert is sent again and says so.

use super::activity_alerts::key_of;
use super::activity_window::Windows;
use super::ActivityLogEventItem;
use crate::alert_hil_thor_bridge::REALTIME_ALERT_INBOX_KV_KEY;
use crate::azure_log_observer_telemetry::ALERT_SOURCE;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
struct Records {
    /// Events whose alert a channel accepted.
    delivered: HashSet<String>,
    /// The scope and the event of an alert in the inbox, with its key there. The inbox does not say
    /// whether a message arrived.
    in_inbox: HashMap<(String, String), String>,
}

/// Marks what needs no second alert. A failure leaves everything to be sent.
pub(super) async fn recognize(dsn: &str, windows: &mut Windows, events: &[ActivityLogEventItem]) {
    let shared: Vec<&ActivityLogEventItem> = events
        .iter()
        .filter(|event| event.raises_alerts())
        .filter(|event| windows.by_scope.get(&event.scope_ref).is_some_and(|window| window.follows_older))
        .collect();
    if shared.is_empty() {
        return;
    }
    let records = async {
        let pg_cfg = PgConnectionConfig::from_dsn(dsn)?;
        let mut client = PgWireClient::checkout_pooled(&pg_cfg).await?;
        let records = load(&mut client).await;
        PgWireClient::checkin_pooled(&pg_cfg, client).await;
        records
    }
    .await;
    let records = match records {
        Ok(records) => records,
        Err(err) => {
            eprintln!("[azure-log-observer] the alerts of the version before the update are unknown: {err}");
            return;
        }
    };
    for event in shared {
        let key = key_of(event);
        if records.delivered.contains(&event.event_id) {
            if let Some(window) = windows.by_scope.get_mut(&event.scope_ref) {
                window.alerted.insert(key, window.read_to);
            }
        } else if let Some(inbox_key) = records.in_inbox.get(&(event.scope_ref.clone(), event.event_id.clone())) {
            windows.maybe_told.insert(key, inbox_key.clone());
        }
    }
}

async fn load(client: &mut PgWireClient) -> Result<Records, String> {
    let source = pg_quote_literal(ALERT_SOURCE);
    // The record of an alert names its last event, and a receipt of that message is not older. One
    // channel that failed is enough to send the alert again.
    let delivered = client
        .simple_query(&format!(
            "SELECT alert.value->>'evidence_digest' FROM state_kv alert \
             JOIN state_kv receipt ON receipt.key LIKE 'runtime:alert-delivery:%' \
              AND receipt.value->>'alert_id' = alert.value->>'alert_id' AND receipt.updated_at >= alert.updated_at \
             WHERE alert.key LIKE 'runtime:operational-alert:%' AND alert.value->>'source_table' = {source} \
             GROUP BY alert.key, alert.value->>'evidence_digest' \
             HAVING bool_and(coalesce(receipt.value->>'state', '') IN ('accepted', 'delivered'))"
        ))
        .await?
        .rows
        .into_iter()
        .filter_map(|row| row.into_iter().next().flatten())
        .collect();
    let in_inbox = client
        .simple_query(&format!(
            "SELECT item->>'scope', substring(item->>'body' from '\\(event=([^()]+)\\)$'), item->>'dedup_key' \
             FROM state_kv, jsonb_array_elements(value->'items') item \
             WHERE key = {} AND item->>'source' = {source}",
            pg_quote_literal(REALTIME_ALERT_INBOX_KV_KEY)
        ))
        .await?
        .rows
        .into_iter()
        .filter_map(|row| {
            let mut cells = row.into_iter();
            let mut next = || cells.next().flatten();
            Some(((next()?, next()?), next()?))
        })
        .collect();
    Ok(Records { delivered, in_inbox })
}
