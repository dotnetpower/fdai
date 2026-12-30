// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Resource groups that are marked as production in the inventory.
//!
//! Only a tag counts. A name proves nothing, and a group without a tag stays unknown, so an alert never
//! calls it production. A group stays in the list after its deletion, because that is when it matters.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use fdai_http_runtime::pg_adapter::PgWireClient;

use super::*;

const REFRESH_MS: i64 = 10 * 60 * 1_000;
const MAX_GROUPS: usize = 20_000;

const SQL: &str = "SELECT lower(id) FROM ontology_resource, \
    LATERAL jsonb_each_text(CASE WHEN jsonb_typeof(properties #> '{properties,tags}') = 'object' \
        THEN properties #> '{properties,tags}' ELSE '{}'::jsonb END) tag \
    WHERE properties->>'type' = 'resource-group' \
      AND lower(tag.key) IN ('fdai:env', 'env', 'environment') \
      AND lower(tag.value) IN ('prod', 'prd', 'production') \
    LIMIT 20000;";

async fn load(client: &mut PgWireClient) -> Option<BTreeSet<String>> {
    let answer = client.simple_query(SQL).await.ok()?;
    Some(answer.rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect())
}

impl MandatoryMonitoringObserverState {
    /// Reads the list again after ten minutes. Without a database the last one stays.
    pub(super) async fn refresh_production_groups(&self, now_ms: i64) {
        let due = self.production_read_ms.load(std::sync::atomic::Ordering::Relaxed).saturating_add(REFRESH_MS);
        if now_ms < due || !self.persistence.is_pg_configured() {
            return;
        }
        let Some(mut client) = self.persistence.checkout_client().await else {
            return;
        };
        let Some(groups) = load(&mut client).await else {
            return;
        };
        self.production_read_ms.store(now_ms, std::sync::atomic::Ordering::Relaxed);
        let mut log = self.dispatch_log.lock().await;
        if log.production.len() > MAX_GROUPS {
            log.production.clear();
        }
        log.production.extend(groups);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_a_production_tag_makes_a_group_production() {
        with_test_database(|db| async move {
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            for (id, tags) in [
                ("scope-a/resource-group/shop", json!({"Environment": "Production"})),
                ("scope-a/resource-group/rg-prod", json!({})),
                ("scope-a/resource-group/lab", json!({"env": "dev"})),
                ("scope-a/resource-group/odd", json!("prod")),
            ] {
                let properties = json!({"id": id, "type": "resource-group", "properties": {"tags": tags}});
                db.scalar(&format!(
                    "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', 'Resource', '{properties}') RETURNING id"
                ))
                .await;
            }
            assert_eq!(load(&mut client).await.expect("groups"), BTreeSet::from([String::from("scope-a/resource-group/shop")]));
        })
        .await;
    }
}
