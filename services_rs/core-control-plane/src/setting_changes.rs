// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Puts the changes that people made to monitoring in the Console into the audit log.
//!
//! The Console saves a change together with one row about it. Only Core writes to the hash chain, so it
//! appends each row here once and stores the number of the entry with the row.
#![deny(clippy::all)]

use crate::pantheon_control_loop::{append_chained_audit_entry, new_audit_event_id};
use fdai_http_runtime::monitoring_settings::{AZURE_CHANGE_KEY_PREFIX, MONITORING_CHANGE_KEY_PREFIX};
use fdai_http_runtime::normal_work::NORMAL_WORK_CHANGE_KEY_PREFIX;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};

/// Enough for one round. The rest follows in the next one.
const MAX_ROWS: usize = 100;

/// Appends every change that the audit log does not hold yet, all of them or none.
pub(crate) async fn record(dsn: &str) -> Result<usize, String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
    let mut client = PgWireClient::checkout_pooled(&config).await?;
    client.simple_query("BEGIN").await?;
    // A connection that failed is dropped with its transaction and does not return to the pool.
    let count = append_new(&mut client).await?;
    client.simple_query("COMMIT").await?;
    PgWireClient::checkin_pooled(&config, client).await;
    Ok(count)
}

async fn append_new(client: &mut PgWireClient) -> Result<usize, String> {
    // The text comes from jsonb, so the stored entry reads back as the text that was hashed.
    let sql = format!(
        "SELECT key, COALESCE(NULLIF(value->>'actor_name', ''), value->>'actor_id'), kind, \
                (value || jsonb_build_object('action_kind', kind, 'target', \
                    COALESCE(NULLIF(COALESCE(value->>'principal', value->>'name'), ''), value->>'kind')))::text \
         FROM (SELECT key, value, CASE WHEN starts_with(key, '{NORMAL_WORK_CHANGE_KEY_PREFIX}') \
                   THEN 'governance.normal_work_changed' \
                   WHEN starts_with(key, '{AZURE_CHANGE_KEY_PREFIX}') THEN 'governance.azure_setting_changed' ELSE 'governance.monitoring_setting_changed' END AS kind \
               FROM state_kv WHERE (starts_with(key, '{MONITORING_CHANGE_KEY_PREFIX}') OR starts_with(key, '{NORMAL_WORK_CHANGE_KEY_PREFIX}') \
                 OR starts_with(key, '{AZURE_CHANGE_KEY_PREFIX}')) \
                 AND value->'audit_seq' IS NULL ORDER BY key LIMIT {MAX_ROWS} FOR UPDATE SKIP LOCKED) AS change \
         ORDER BY key"
    );
    let rows = client.simple_query(&sql).await?.rows;
    for row in &rows {
        let [Some(key), actor, Some(kind), Some(entry)] = row.as_slice() else {
            return Err(String::from("a change row cannot be read"));
        };
        let actor = actor.as_deref().unwrap_or("unknown");
        let (seq, _) = append_chained_audit_entry(client, &new_audit_event_id(), key, actor, kind, "enforce", entry).await?;
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the inserted values are a number and a quoted literal
        let sql = format!(
            "UPDATE state_kv SET value = value || jsonb_build_object('audit_seq', {seq}) WHERE key = {}",
            pg_quote_literal(key)
        );
        client.simple_query(&sql).await?;
    }
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::test_database::with_test_database;
    use fdai_http_runtime::monitoring_settings::{azure_setting_change_sql, save_monitoring_settings_sql, MonitoringSetting, SettingKind};
    use fdai_http_runtime::normal_work::{save_normal_work_sql, NormalWork, WorkKind};
    use fdai_http_runtime::rule_switch::SwitchedBy;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn each_change_reaches_the_audit_log_once() {
        with_test_database(|db| async move {
            let by = SwitchedBy { id: "account-1", name: Some("a@example.com") };
            let limit = MonitoringSetting::new(SettingKind::MassDelete, "", Some(30)).expect("setting");
            db.query(&save_monitoring_settings_sql("limits", &[limit], true, by)).await;
            db.query(&save_monitoring_settings_sql("egress", &[], true, by)).await;
            let budget = fdai_http_runtime::serde_json::json!({ "phase": "applied", "actor_id": "account-1", "actor_name": "a@example.com" });
            db.query(&azure_setting_change_sql("budget", &budget)).await;
            let work = NormalWork::new(WorkKind::Deploy, "11111111-2222-3333-4444-555555555555");
            db.query(&save_normal_work_sql(&[work], true, SwitchedBy { id: "account-1", name: None })).await;
            assert_eq!(record(&db.dsn).await, Ok(4));
            assert_eq!(record(&db.dsn).await, Ok(0));
            let log = "SELECT action_kind, actor, entry->>'target', length(entry_hash) FROM audit_log ORDER BY action_kind, 3";
            assert_eq!(db.query(log).await, [
                ["governance.azure_setting_changed", "a@example.com", "budget", "64"],
                ["governance.monitoring_setting_changed", "a@example.com", "egress", "64"],
                ["governance.monitoring_setting_changed", "a@example.com", "mass_delete", "64"],
                ["governance.normal_work_changed", "account-1", "11111111-2222-3333-4444-555555555555", "64"],
            ]);
        })
        .await;
    }
}
