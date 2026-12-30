// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps observer enrollments and stream positions in `state_kv`.
//!
//! Every request loads the enrollment and the cluster's stream position in one transaction, runs
//! the same admission code as an in-memory gateway, and saves the result. The cluster lock makes
//! requests for one cluster wait for each other on every replica, and the shared row lock on the
//! enrollment makes a revocation wait for the requests that already passed it.

use super::{
    is_valid_cluster_ref, ConnectorGatewayState, EnrollmentRecord, GatewayLedger, LifecycleCoverageSegment,
    LifecycleEventCursor, SnapshotPosition,
};
use fdai_contracts::aks_outbound_connector::InventorySnapshotSubmission;
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;

pub(super) type Refusal = (StatusCode, &'static str);

const ENROLLMENT_PREFIX: &str = "aks-connector:enrollment:v1:";
const STREAM_PREFIX: &str = "aks-connector:stream:v1:";
/// The newest accepted snapshot of each cluster. The inventory observer stores its objects.
pub(crate) const SNAPSHOT_PREFIX: &str = "aks-connector:snapshot:v1:";
const ENROLLMENT_LOCK: &str = "aks-connector:enrollments";
const UNAVAILABLE: Refusal = (StatusCode::SERVICE_UNAVAILABLE, "connector storage unavailable");

/// What the gateway remembers about one cluster between two requests.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct StreamRecord {
    cursor: Option<LifecycleEventCursor>,
    accepted_observations: usize,
    coverage_gaps: VecDeque<LifecycleCoverageSegment>,
    snapshot: Option<SnapshotPosition>,
    threat_rule_hits: VecDeque<String>,
}

impl StreamRecord {
    fn put_into(self, ledger: &mut GatewayLedger, cluster_ref: &str) {
        let cluster = String::from(cluster_ref);
        if let Some(cursor) = self.cursor {
            ledger.cursors.insert(cluster.clone(), cursor);
        }
        if let Some(snapshot) = self.snapshot {
            ledger.snapshots.insert(cluster.clone(), snapshot);
        }
        ledger.accepted_observations.insert(cluster.clone(), self.accepted_observations);
        ledger.coverage_gaps.insert(cluster.clone(), self.coverage_gaps);
        ledger.threat_rule_hits.insert(cluster, self.threat_rule_hits);
    }

    fn taken_from(ledger: &mut GatewayLedger, cluster_ref: &str) -> Self {
        Self {
            cursor: ledger.cursors.remove(cluster_ref),
            accepted_observations: ledger.accepted_observations.remove(cluster_ref).unwrap_or(0),
            coverage_gaps: ledger.coverage_gaps.remove(cluster_ref).unwrap_or_default(),
            snapshot: ledger.snapshots.remove(cluster_ref),
            threat_rule_hits: ledger.threat_rule_hits.remove(cluster_ref).unwrap_or_default(),
        }
    }
}

pub(super) fn database_from_env() -> Option<Arc<PgConnectionConfig>> {
    let dsn = ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())?;
    match PgConnectionConfig::from_dsn(&dsn) {
        Ok(config) => Some(Arc::new(config)),
        Err(_) => {
            eprintln!("[aks-connector] the database address is not valid, so no observer can be enrolled");
            None
        }
    }
}

/// Runs `work` in a transaction and commits only when it succeeds. An outer error is a storage
/// failure, and its connection is not used again.
macro_rules! in_transaction {
    ($pg:expr, |$client:ident| $work:expr) => {{
        let stored: Result<_, String> = async {
            let mut connection = PgWireClient::checkout_pooled($pg).await?;
            connection.simple_query("BEGIN; SET LOCAL lock_timeout = '5s'").await?;
            let outcome = {
                let $client = &mut connection;
                $work
            };
            connection.simple_query(if outcome.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
            PgWireClient::checkin_pooled($pg, connection).await;
            Ok(outcome)
        }
        .await;
        stored.unwrap_or_else(|error| {
            eprintln!("[aks-connector] storage failed: {error}");
            Err(UNAVAILABLE)
        })
    }};
}

async fn lock(client: &mut PgWireClient, name: &str) -> Result<(), String> {
    client
        .simple_query(&format!(
            "SELECT pg_advisory_xact_lock(hashtextextended({}, 0))",
            pg_quote_literal(name)
        ))
        .await
        .map(|_| ())
}

fn decode<T: serde::de::DeserializeOwned>(raw: Option<&str>) -> Result<Option<T>, String> {
    raw.map(|text| serde_json::from_str(text).map_err(|_| String::from("stored_record_invalid")))
        .transpose()
}

async fn read<T: serde::de::DeserializeOwned>(
    client: &mut PgWireClient,
    key: &str,
    locking: &str,
) -> Result<Option<T>, String> {
    let rows = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {} {locking}",
            pg_quote_literal(key)
        ))
        .await?
        .rows;
    decode(rows.first().and_then(|row| row.first()).and_then(Option::as_deref))
}

async fn write<T: Serialize>(client: &mut PgWireClient, key: &str, value: &T) -> Result<(), String> {
    let document = serde_json::to_string(value).map_err(|_| String::from("record_not_serializable"))?;
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(key),
            pg_quote_literal(&document)
        ))
        .await
        .map(|_| ())
}

/// The rows whose key starts with `prefix`, without the prefix.
async fn read_all<T: serde::de::DeserializeOwned>(
    client: &mut PgWireClient,
    prefix: &str,
) -> Result<Vec<(String, T)>, String> {
    let prefix_sql = pg_quote_literal(prefix);
    let rows = client
        .simple_query(&format!(
            "SELECT substr(key, length({prefix_sql}) + 1), value::text FROM state_kv \
             WHERE starts_with(key, {prefix_sql}) ORDER BY key"
        ))
        .await?
        .rows;
    rows.iter()
        .map(|row| {
            let name = row.first().and_then(Option::as_deref).unwrap_or_default();
            let value = decode(row.get(1).and_then(Option::as_deref))?;
            Ok((String::from(name), value.ok_or_else(|| String::from("stored_record_invalid"))?))
        })
        .collect()
}

impl ConnectorGatewayState {
    /// Runs `work` against the stored state of one principal and one cluster. A `snapshot` that
    /// `work` accepts as a new one is stored in the same transaction.
    pub(super) async fn on_cluster<T: Send>(
        &self,
        principal_ref: &str,
        cluster_ref: &str,
        snapshot: Option<&InventorySnapshotSubmission>,
        work: impl FnOnce(&Self) -> Result<T, Refusal> + Send,
    ) -> Result<T, Refusal> {
        let Some(pg) = self.database.as_deref() else {
            return work(self);
        };
        if !is_valid_cluster_ref(cluster_ref) {
            return Err((StatusCode::BAD_REQUEST, "invalid cluster_ref"));
        }
        let stream_key = format!("{STREAM_PREFIX}{cluster_ref}");
        in_transaction!(pg, |client| {
            lock(client, &stream_key).await?;
            let before = read::<StreamRecord>(client, &stream_key, "").await?.unwrap_or_default();
            let enrollment = read::<EnrollmentRecord>(
                client,
                &format!("{ENROLLMENT_PREFIX}{principal_ref}"),
                "FOR SHARE",
            )
            .await?;
            let stored = Self::default();
            {
                let mut ledger = stored.ledger.write().map_err(|_| String::from("ledger_poisoned"))?;
                before.clone().put_into(&mut ledger, cluster_ref);
                if let Some(record) = enrollment {
                    ledger.enrollments.insert(String::from(principal_ref), record);
                }
            }
            let outcome = work(&stored);
            if outcome.is_ok() {
                let after = {
                    let mut ledger = stored.ledger.write().map_err(|_| String::from("ledger_poisoned"))?;
                    StreamRecord::taken_from(&mut ledger, cluster_ref)
                };
                if after != before {
                    write(client, &stream_key, &after).await?;
                    if let Some(accepted) = snapshot.filter(|_| after.snapshot != before.snapshot) {
                        write(client, &format!("{SNAPSHOT_PREFIX}{cluster_ref}"), accepted).await?;
                    }
                }
            }
            outcome
        })
    }

    /// Changes one enrollment. The change and its audit entry are committed together.
    pub(super) async fn change_enrollment(
        &self,
        work: impl FnOnce(&Self) -> Result<EnrollmentRecord, Refusal> + Send,
    ) -> Result<EnrollmentRecord, Refusal> {
        let Some(pg) = self.database.as_deref() else {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "enrolling an observer needs a database"));
        };
        in_transaction!(pg, |client| {
            lock(client, ENROLLMENT_LOCK).await?;
            let stored = Self::default();
            let records = read_all::<EnrollmentRecord>(client, ENROLLMENT_PREFIX).await?;
            stored
                .ledger
                .write()
                .map_err(|_| String::from("ledger_poisoned"))?
                .enrollments
                .extend(records.clone());
            let outcome = work(&stored);
            if let Ok(record) = &outcome {
                let name = &record.enrollment.principal_ref;
                let unchanged = records.iter().any(|(existing, before)| existing == name && before == record);
                if !unchanged {
                    write(client, &format!("{ENROLLMENT_PREFIX}{name}"), record).await?;
                    crate::pantheon_control_loop::append_chained_audit_entry(
                        client,
                        &crate::pantheon_control_loop::new_audit_event_id(),
                        &format!("aks-connector:{}", record.enrollment.cluster_ref),
                        &record.changed_by,
                        &format!("aks_connector.enrollment.{}", record.change.as_str()),
                        "enforce",
                        &json!({ "enrollment": record.enrollment, "reason": record.reason }).to_string(),
                    )
                    .await?;
                }
            }
            outcome
        })
    }

    /// Every enrollment with the state of its cluster's stream.
    pub(super) async fn list_enrollments(&self) -> Result<Vec<(EnrollmentRecord, Value)>, Refusal> {
        let Some(pg) = self.database.as_deref() else {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "enrolling an observer needs a database"));
        };
        in_transaction!(pg, |client| {
            let enrollments = read_all::<EnrollmentRecord>(client, ENROLLMENT_PREFIX).await?;
            let records = read_all::<StreamRecord>(client, STREAM_PREFIX).await?;
            let streams = Self::default();
            {
                let mut ledger = streams.ledger.write().map_err(|_| String::from("ledger_poisoned"))?;
                for (cluster_ref, stream) in records {
                    stream.put_into(&mut ledger, &cluster_ref);
                }
            }
            Ok(enrollments
                .into_iter()
                .map(|(_, record)| {
                    let status = streams.cluster_status(&record.enrollment.cluster_ref);
                    (record, status)
                })
                .collect::<Vec<_>>())
        })
    }
}
