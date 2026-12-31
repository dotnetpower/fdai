// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Critical alerts about roles from before FDAI could tell its own roles from others.
//!
//! An installation that was updated keeps them. The Activity Log still has the same proof as on the first
//! day, for 90 days. It is read once more for the time of the installation, and an open alert gets a note
//! when `install_roles` proves its role. The note is all that changes: the alert keeps its severity and
//! stays open until a person checks it. A newer act on the same role replaces the alert and its note.

use super::activity_window::{now_ms, read_target, scope_of, AZURE_KEEPS_MS, READ_LIMIT, REQUEST_LIMIT};
use super::install_roles::{InstallRecord, Installation, Own, WRITE};
use super::{neutralize_arm_resource_id, sha256_hex, AzureLogObserverState};
use crate::mandatory_monitoring_observer::activity_log_direct::{read_events_between, ReadPage};
use crate::mandatory_monitoring_observer::telemetry_source::SourceFuture;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const CHECKED_KEY: &str = "runtime:installation-roles-checked";
const TRY_AGAIN: Duration = Duration::from_secs(30 * 60);
const DAY_MS: i64 = 24 * 60 * 60_000;

/// When to look next. `None` inside means that everything is done.
pub(super) struct Check(Mutex<Option<Instant>>);

impl Default for Check {
    fn default() -> Self {
        Self(Mutex::new(Some(Instant::now())))
    }
}

/// An open alert about a role.
struct Open {
    key: String,
    resource: String,
    detected_at: String,
}

impl AzureLogObserverState {
    pub(super) async fn check_earlier_roles(&self, dsn: &str, config: &PgConnectionConfig) {
        let is_due = {
            let mut next = self.earlier_roles.0.lock().unwrap_or_else(PoisonError::into_inner);
            let is_due = next.is_some_and(|at| at <= Instant::now());
            if is_due {
                *next = Some(Instant::now() + TRY_AGAIN);
            }
            is_due
        };
        if !is_due {
            return;
        }
        let Some(installation) = Installation::load(config).await else { return };
        let get = |path: String| -> SourceFuture<'_, Value> { Box::pin(async move { self.get_activity_path(&path).await }) };
        match self.note_earlier_roles(&get, dsn, config, &installation).await {
            Ok(true) => *self.earlier_roles.0.lock().unwrap_or_else(PoisonError::into_inner) = None,
            Ok(false) => {}
            Err(err) => eprintln!("[azure-log-observer] the roles of the installation were not checked again: {err}"),
        }
    }

    /// `false` while FDAI is still being installed.
    pub(super) async fn note_earlier_roles(
        &self,
        get: &ReadPage<'_>,
        dsn: &str,
        config: &PgConnectionConfig,
        installation: &Installation,
    ) -> Result<bool, String> {
        let span = installation.span_ms();
        if now_ms() <= *span.end() {
            return Ok(false);
        }
        let mut client = PgWireClient::checkout_pooled(config).await?;
        let digest = sha256_hex(format!("{installation:?}").as_bytes());
        let open = open_alerts(&mut client, &digest).await;
        PgWireClient::checkin_pooled(config, client).await;
        let Some(open) = open? else { return Ok(true) };
        // Azure no longer has the first records of that time a day later.
        let is_kept = now_ms() - span.start() < AZURE_KEEPS_MS - DAY_MS;
        let mut notes = Vec::new();
        if is_kept && !open.is_empty() {
            let roles = self.roles_of_that_time(get, dsn, installation).await?;
            notes.extend(open.iter().filter_map(|alert| {
                let role = roles.get(&(alert.resource.clone(), parse_iso8601_utc_ms(&alert.detected_at)?))?;
                Some(note_sql(alert, role))
            }));
        }
        let mut client = PgWireClient::checkout_pooled(config).await?;
        notes.push(format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(CHECKED_KEY),
            pg_quote_literal(&json!({ "digest": digest, "noted": notes.len() }).to_string())
        ));
        let mut stored = Ok(());
        for sql in &notes {
            stored = client.simple_query(sql).await.map(|_| ());
            if stored.is_err() {
                break;
            }
        }
        PgWireClient::checkin_pooled(config, client).await;
        stored.map(|()| true)
    }

    /// The proven roles by their alert: the resource as an alert names it, and the time.
    async fn roles_of_that_time(
        &self,
        get: &ReadPage<'_>,
        dsn: &str,
        installation: &Installation,
    ) -> Result<HashMap<(String, i64), &'static str>, String> {
        let deadline = tokio::time::Instant::now() + READ_LIMIT;
        let saved_groups = crate::azure_log_observer_telemetry::load_saved_scope_rg_map_from_pg(dsn).await;
        let span = installation.span_ms();
        let mut roles = HashMap::new();
        for id in self.activity_log_subscriptions(dsn).await {
            let target = read_target(&id, &saved_groups)?;
            // Two parts of a read share the events at their border.
            let mut records: BTreeMap<String, InstallRecord> = BTreeMap::new();
            let mut keep = |event: &Value| {
                let event_id = event.get("eventDataId").and_then(Value::as_str).unwrap_or_default().to_string();
                records.extend(InstallRecord::read(event).map(|record| (event_id, *record)));
            };
            read_events_between(get, &target, (*span.start(), *span.end()), REQUEST_LIMIT, deadline, &mut keep).await?;
            let mut records: Vec<&InstallRecord> = records.values().collect();
            records.sort_by_key(|record| record.at_ms);
            for done in installation.confirm(&records) {
                if let Own::Role(name) = done.own {
                    roles.insert((neutralize_arm_resource_id(&done.path, &scope_of(&id)), done.done_ms()), name);
                }
            }
        }
        Ok(roles)
    }
}

/// Open alerts about new roles without a note. `None` when this installation was checked before.
async fn open_alerts(client: &mut PgWireClient, digest: &str) -> Result<Option<Vec<Open>>, String> {
    let checked = client
        .simple_query(&format!(
            "SELECT 1 FROM state_kv WHERE key = {} AND value->>'digest' = {}",
            pg_quote_literal(CHECKED_KEY),
            pg_quote_literal(digest)
        ))
        .await?;
    if !checked.rows.is_empty() {
        return Ok(None);
    }
    let kind = WRITE.trim_end_matches("write");
    let rows = client
        .simple_query(&format!(
            "SELECT key, value->>'resource', value->>'detected_at' FROM state_kv \
             WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'activity_threat_hit' \
             AND COALESCE(value->>'state', 'open') = 'open' AND NOT value ? 'fdai_installed' \
             AND lower(value->>'resource') LIKE {}",
            pg_quote_literal(&format!("%/{kind}%"))
        ))
        .await?
        .rows;
    let open = rows.into_iter().filter_map(|row| {
        let mut row = row.into_iter();
        Some(Open { key: row.next()??, resource: row.next()??, detected_at: row.next()?? })
    });
    Ok(Some(open.collect()))
}

/// The time makes sure that a newer act on the same role gets no note.
fn note_sql(alert: &Open, role: &str) -> String {
    format!(
        "UPDATE state_kv SET value = value || {}::jsonb WHERE key = {} AND value->>'detected_at' = {} \
         AND COALESCE(value->>'state', 'open') = 'open'",
        pg_quote_literal(&json!({ "fdai_installed": role }).to_string()),
        pg_quote_literal(&alert.key),
        pg_quote_literal(&alert.detected_at)
    )
}

#[cfg(test)]
#[path = "install_roles_again_pg_tests.rs"]
mod tests;
