// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Applies the exemptions that people approved in the Console.
//!
//! The Console sends each exemption to Core once, and Core may not answer at that moment. The Console
//! also stores it in `state_kv`, so the ledger follows the stored records. A revoked record stays stored
//! as a tombstone, and an exemption with an unreadable record is not applied.
#![deny(clippy::all)]

use super::{GovernanceExemptionSyncRequest, SubscriptionShieldGatewayState};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json;
use std::time::Duration;

const KEY_PREFIX: &str = "operator-state:governance:exemption:";
const INTERVAL: Duration = Duration::from_secs(30);

/// Keeps the ledger equal to the stored exemptions, the guard to the stored switches, and mandatory
/// monitoring to the saved settings and the registered normal work, while Core runs.
pub fn spawn_saved_exemptions_sync(state: SubscriptionShieldGatewayState, dsn: String) {
    tokio::spawn(async move {
        loop {
            if let Err(error) = crate::rule_switches::refresh(&dsn).await {
                eprintln!("[subscription-shield] rule switches not read: {error}");
            }
            if let Err(error) = crate::monitoring_settings::refresh(&dsn).await {
                eprintln!("[subscription-shield] monitoring settings not read: {error}");
            }
            if let Err(error) = crate::normal_work::refresh(&dsn).await {
                eprintln!("[subscription-shield] normal work not read: {error}");
            }
            if let Err(error) = crate::setting_changes::record(&dsn).await {
                eprintln!("[subscription-shield] setting changes not in the audit log yet: {error}");
            }
            if let Err(error) = state.apply_saved_exemptions(&dsn).await {
                eprintln!("[subscription-shield] saved exemptions not read: {error}");
            }
            tokio::time::sleep(INTERVAL).await;
        }
    });
}

impl SubscriptionShieldGatewayState {
    async fn apply_saved_exemptions(&self, dsn: &str) -> Result<(), String> {
        let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
        let mut client = PgWireClient::checkout_pooled(&config).await?;
        let sql = format!(
            "SELECT substr(key, length('{KEY_PREFIX}') + 1), value::text FROM state_kv \
             WHERE starts_with(key, '{KEY_PREFIX}') ORDER BY updated_at"
        );
        let rows = client.simple_query(&sql).await?.rows;
        PgWireClient::checkin_pooled(&config, client).await;
        for row in rows {
            let [Some(id), Some(record)] = row.as_slice() else { continue };
            // The ledger checks each record again: no locked rule, no wildcard, and an end in time.
            let applied = serde_json::from_str::<GovernanceExemptionSyncRequest>(record)
                .is_ok_and(|request| self.sync_governance_exemptions(request).is_ok());
            if !applied {
                let _ = self.revoke_governance_exemption(id);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;
    use fdai_http_runtime::serde_json::json;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_approved_exemption_holds_until_it_is_revoked_or_ends() {
        with_test_database(|db| async move {
            let now = i64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .expect("clock")
                    .as_millis(),
            )
            .expect("time");
            let record = |id: &str, rule: &str, signature: &str, ends: i64| {
                json!({ "schema_version": "1.0.0", "subscription_id": "sub-example-01", "rule_id": rule,
                    "exemption": { "exemption_id": id, "signature_id": signature, "target_node_id": format!("node-{id}"),
                        "expires_at_ms": ends, "approved_by": "approver-1", "rationale": "accepted for the test" } })
            };
            let save = |id: &str, value: String| {
                let sql = format!(
                    "INSERT INTO state_kv (key, value) VALUES ('{KEY_PREFIX}{id}', '{value}') \
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
                );
                let db = &db;
                async move { db.query(&sql).await }
            };
            let day = 86_400_000;
            save("a", record("a", "sub-shield.ap-04", "AP-04", now + day).to_string()).await;
            save("b", record("b", "sub-shield.ap-04", "AP-04", now + day).to_string()).await;
            save("ended", record("ended", "sub-shield.ap-04", "AP-04", now - day).to_string()).await;
            save("locked", record("locked", "sub-shield.ap-13", "AP-13", now + day).to_string()).await;
            let state = SubscriptionShieldGatewayState::new(None);
            let held = |state: &SubscriptionShieldGatewayState| {
                let ledger = state.ledger.read().expect("ledger");
                let mut ids: Vec<String> =
                    ledger.exemptions.values().flatten().map(|item| item.exemption_id.clone()).collect();
                ids.sort();
                ids
            };
            for _ in 0..2 {
                state.apply_saved_exemptions(&db.dsn).await.expect("read");
                assert_eq!(held(&state), ["a", "b"]);
            }
            save("a", json!({ "schema_version": "1.0.0", "exemption_id": "a", "status": "revoked" }).to_string()).await;
            save("b", record("b", "sub-shield.ap-04", "AP-04", now - 1).to_string()).await;
            state.apply_saved_exemptions(&db.dsn).await.expect("read");
            assert!(held(&state).is_empty());
        })
        .await;
    }
}
