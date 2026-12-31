// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Facts about the backups of FDAI's own database, and what people record about them:
//! `POST /api/v1/settings/restore-records`. Nothing here makes, restores or deletes a backup.

use super::part13_self_observation::now_ms;
use super::part14b_self_health_checks::Backup;
use super::settings_json_response;
use crate::db::{cell_i64, cell_str, DbHandle};
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::AppState;
use axum::{extract::State, http::{HeaderMap, StatusCode}, response::Response, routing::post, Json, Router};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::own_backup::{with, OwnBackup, Record, OWN_BACKUP_KEY, RESTORE_RECORDS_KEY};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const OWNER: MutationAuthPolicy = MutationAuthPolicy {
    require_credential_when_offline: true,
    require_signed_in_person: true,
    ..MutationAuthPolicy::owner_write()
};

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/api/v1/settings/restore-records", post(save))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    revision: i64,
    records: Vec<Record>,
}

pub(super) async fn read(db: &DbHandle) -> Option<Backup> {
    let row_of = |key: &str| format!("SELECT value::text FROM state_kv WHERE key = '{key}'");
    let facts = "SELECT (EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'azure_pg_admin'))::int::text, \
         EXTRACT(EPOCH FROM pg_postmaster_start_time())::bigint::text";
    // Only the administrator inside the installation may look at these files. Elsewhere the query fails.
    let files = "SELECT EXTRACT(EPOCH FROM (pg_stat_file(current_setting('data_directory') || '/PG_VERSION')).modification)::bigint::text, \
         (SELECT EXTRACT(EPOCH FROM f.modification)::bigint::text FROM pg_stat_file('/var/lib/postgresql/data/fdai-pre-update.dump', true) f WHERE f.size > 0)";
    let (azure, records) = (row_of(OWN_BACKUP_KEY), row_of(RESTORE_RECORDS_KEY));
    let (facts, azure, records) = tokio::join!(db.query_single_readonly(facts), db.query_single_readonly(&azure), db.query_single_readonly(&records));
    let (facts, records) = (facts.ok()?.rows, records.ok()?.rows);
    let row = facts.first()?;
    let time = |row: &[Option<String>], index: usize| cell_i64(row, index).and_then(|n| u64::try_from(n).ok());
    let managed = cell_i64(row, 0) == Some(1);
    let files = if managed { Vec::new() } else { db.query_single_readonly(files).await.map(|read| read.rows).unwrap_or_default() };
    let files = files.first().map(Vec::as_slice).unwrap_or_default();
    let saved: Saved = records.first().and_then(|row| serde_json::from_str(&cell_str(row, 0)).ok()).unwrap_or_default();
    Some(Backup {
        managed,
        azure: azure.ok()?.rows.first().and_then(|row| serde_json::from_str::<OwnBackup>(&cell_str(row, 0)).ok()),
        up_since: time(row, 1).unwrap_or(0),
        made_at: time(files, 0),
        update_copy_at: time(files, 1),
        records: saved.records,
    })
}

async fn save(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let refused = |code: StatusCode, error: &str| settings_json_response(code, json!({ "saved": false, "fail_closed": true, "error": error }));
    let now = now_ms() / 1_000;
    let mut record = match serde_json::from_value::<Record>(body) {
        Ok(record) => record,
        Err(_) => return refused(StatusCode::BAD_REQUEST, "invalid_request"),
    };
    if let Err(error) = record.check(now) {
        return refused(StatusCode::BAD_REQUEST, error);
    }
    let actor = match verify_mutation_actor(&headers, state.db.is_configured(), OWNER).await {
        Ok(actor) => actor,
        Err((status, error)) => return refused(status, error),
    };
    if !state.db.is_configured() {
        return refused(StatusCode::SERVICE_UNAVAILABLE, "postgres_unconfigured");
    }
    if !state.db.mutations_allowed() {
        return refused(StatusCode::FORBIDDEN, "db_writes_disabled");
    }
    record.by_name = actor.name.clone().unwrap_or_default();
    match add(&state.db, record, &actor.id, now).await {
        Ok(true) => settings_json_response(StatusCode::OK, json!({ "saved": true })),
        Ok(false) => refused(StatusCode::CONFLICT, "changed_meanwhile"),
        Err(()) => refused(StatusCode::SERVICE_UNAVAILABLE, "not_saved"),
    }
}

/// Adds the record to those that were read right before, together with its audit entry. `false` when
/// somebody else added one at the same moment.
async fn add(db: &DbHandle, record: Record, actor: &str, now: u64) -> Result<bool, ()> {
    let read = db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{RESTORE_RECORDS_KEY}'")).await.map_err(|_| ())?;
    let saved: Saved = match read.rows.first() {
        // A row that cannot be understood is not replaced.
        Some(row) => serde_json::from_str(&cell_str(row, 0)).map_err(|_| ())?,
        None => Saved::default(),
    };
    let next = saved.revision.saturating_add(1);
    let audit = json!({
        "schema_version": "1.0.0", "key": RESTORE_RECORDS_KEY, "actor": actor, "record": record,
        "action_kind": "settings.backup.record", "idempotency_key": format!("restore-record:{next}:{now}"), "recorded_epoch_s": now,
    });
    let value = json!(Saved { revision: next, records: with(saved.records, record) });
    let sql = format!(
        "WITH changed AS (INSERT INTO state_kv (key, value, updated_at) VALUES ('{RESTORE_RECORDS_KEY}', {}::jsonb, now()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now() \
             WHERE COALESCE((state_kv.value->>'revision')::bigint, 0) = {} RETURNING 1), \
         audit AS (INSERT INTO state_kv (key, value, updated_at) SELECT {}, {}::jsonb, now() FROM changed ON CONFLICT (key) DO NOTHING) \
         SELECT count(*) FROM changed",
        pg_quote_literal(&value.to_string()),
        saved.revision,
        pg_quote_literal(&format!("console-audit:settings.backup:{next}:{now}")),
        pg_quote_literal(&audit.to_string()),
    );
    db.save_change_record(&sql).await.map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_domain_core::own_backup::What;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn records_are_kept_with_an_audit_entry_and_read_with_the_facts() {
        let graph = crate::repos::test_graph::TestGraph::create("own_backup", &[], &[]).await;
        graph.run("DROP TABLE IF EXISTS state_kv; CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now());").await;
        let db = graph.writable();
        let now = now_ms() / 1_000;
        let empty = read(&db).await.expect("facts");
        assert!(!empty.managed && empty.azure.is_none() && empty.records.is_empty());
        assert!(empty.up_since > 0 && empty.made_at.is_some_and(|made| made <= now + 5) && empty.update_copy_at.is_none());
        let record = |what, at| Record { what, at, ok: true, minutes: None, by_name: "Lee".into() };
        assert_eq!(add(&db, record(What::Copy, now), "oid-1", now).await, Ok(true));
        assert_eq!(add(&db, record(What::Drill, now - 60), "oid-1", now).await, Ok(true));
        let azure = json!(OwnBackup { read_at: now, found: true, kept_days: 7, ..OwnBackup::default() });
        graph.run(&format!("INSERT INTO state_kv VALUES ('{OWN_BACKUP_KEY}', '{azure}')")).await;
        let found = read(&db).await.expect("facts");
        assert_eq!(found.records.iter().map(|one| one.what).collect::<Vec<_>>(), [What::Copy, What::Drill]);
        assert_eq!(found.azure.map(|azure| azure.kept_days), Some(7));
        let audited = db.query_single_readonly("SELECT count(*)::text FROM state_kv WHERE value->>'action_kind' = 'settings.backup.record'").await;
        assert_eq!(audited.map(|read| cell_str(&read.rows[0], 0)), Ok("2".to_string()));
    }
}
