// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Bounded expiry transitions and terminal-record retention for operator-owned tables.

use crate::{pg_quote_literal, PgConnectionConfig, PgQueryResult, PgWireClient};

pub const DEFAULT_RETENTION_BATCH_LIMIT: usize = 50_000;
pub const DEFAULT_PURGE_AFTER_DAYS: u32 = 90;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetentionSweepReceipt {
    pub blueprints_expired: i64,
    pub deliveries_purged: i64,
    pub anchors_expired: i64,
    pub anchors_purged: i64,
    pub inventory_observations_purged: i64,
}

#[must_use]
pub fn build_retention_sweep_sql(batch_limit: usize, purge_after_days: u32) -> String {
    let batch = batch_limit.clamp(1, DEFAULT_RETENTION_BATCH_LIMIT);
    let purge_days = purge_after_days.clamp(1, 3_650);
    format!(
        "WITH \
         blueprints_expired AS ( \
             UPDATE public.automation_blueprint_candidate SET state = 'expired' \
             WHERE candidate_id IN ( \
                 SELECT candidate_id FROM public.automation_blueprint_candidate \
                 WHERE state IN ('draft', 'accepted', 'rejected') AND expires_at < NOW() \
                 ORDER BY expires_at, candidate_id LIMIT {batch} \
             ) RETURNING 1 \
         ), \
         deliveries_purged AS ( \
             DELETE FROM public.conversation_outbound_delivery \
             WHERE delivery_id IN ( \
                 SELECT delivery_id FROM public.conversation_outbound_delivery \
                 WHERE state IN ('delivered', 'ambiguous', 'abandoned') \
                   AND retention_until < NOW() \
                 ORDER BY retention_until, delivery_id LIMIT {batch} \
             ) RETURNING 1 \
         ), \
         anchors_expired AS ( \
             UPDATE public.scheduled_conversation_anchor SET state = 'expired' \
             WHERE anchor_id IN ( \
                 SELECT anchor_id FROM public.scheduled_conversation_anchor \
                 WHERE state = 'active' AND expires_at < NOW() \
                 ORDER BY expires_at, anchor_id LIMIT {batch} \
             ) RETURNING 1 \
         ), \
         anchors_purged AS ( \
             DELETE FROM public.scheduled_conversation_anchor \
             WHERE anchor_id IN ( \
                 SELECT anchor_id FROM public.scheduled_conversation_anchor \
                 WHERE state = 'expired' \
                   AND expires_at < NOW() - INTERVAL '{purge_days} days' \
                 ORDER BY expires_at, anchor_id LIMIT {batch} \
             ) RETURNING 1 \
         ) \
         SELECT \
             (SELECT count(*) FROM blueprints_expired), \
             (SELECT count(*) FROM deliveries_purged), \
             (SELECT count(*) FROM anchors_expired), \
             (SELECT count(*) FROM anchors_purged), \
             0::bigint"
    )
}

#[must_use]
pub fn build_inventory_purge_candidates_sql(batch_limit: usize) -> String {
    let batch = batch_limit.clamp(1, DEFAULT_RETENTION_BATCH_LIMIT);
    format!(
        "SELECT partition.partition_id \
         FROM public.inventory_observation_partition AS partition \
         JOIN public.operational_retention_policy AS policy \
           ON policy.policy_digest = partition.retention_policy_digest \
         WHERE partition.state = 'purge_eligible' \
           AND policy.deletion_method = 'partition_purge' \
         ORDER BY partition.interval_end, partition.partition_id \
         LIMIT {batch}"
    )
}

fn row_i64(result: &PgQueryResult, index: usize) -> i64 {
    result
        .rows
        .first()
        .and_then(|row| row.get(index))
        .and_then(|value| value.as_deref())
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(0)
}

#[must_use]
pub fn parse_retention_sweep_receipt(result: &PgQueryResult) -> RetentionSweepReceipt {
    RetentionSweepReceipt {
        blueprints_expired: row_i64(result, 0),
        deliveries_purged: row_i64(result, 1),
        anchors_expired: row_i64(result, 2),
        anchors_purged: row_i64(result, 3),
        inventory_observations_purged: row_i64(result, 4),
    }
}

pub async fn run_retention_sweep(
    cfg: &PgConnectionConfig,
    batch_limit: usize,
    purge_after_days: u32,
) -> Result<RetentionSweepReceipt, String> {
    let mut client = PgWireClient::connect(cfg).await?;
    let mut receipt: Result<RetentionSweepReceipt, String> = async {
        client.simple_query("BEGIN").await?;
        let result = client
            .simple_query(&build_retention_sweep_sql(batch_limit, purge_after_days))
            .await?;
        client.simple_query("COMMIT").await?;
        Ok(parse_retention_sweep_receipt(&result))
    }
    .await;
    if receipt.is_err() {
        let _ = client.simple_query("ROLLBACK").await;
        let _ = client.terminate().await;
        return receipt;
    }

    let inventory_result = async {
        client.simple_query("BEGIN").await?;
        let candidates = client
            .simple_query(&build_inventory_purge_candidates_sql(batch_limit))
            .await?;
        let mut purged = 0_i64;
        for row in candidates.rows {
            let Some(partition_id) = row.first().and_then(|value| value.as_deref()) else {
                continue;
            };
            client
                .simple_query("SAVEPOINT retention_partition_purge")
                .await?;
            let sql = format!(
                "SELECT fdai_purge_observation_partition({})",
                pg_quote_literal(partition_id)
            );
            match client.simple_query(&sql).await {
                Ok(result) => {
                    purged = purged.saturating_add(row_i64(&result, 0));
                    client
                        .simple_query("RELEASE SAVEPOINT retention_partition_purge")
                        .await?;
                }
                Err(_) => {
                    client
                        .simple_query(
                            "ROLLBACK TO SAVEPOINT retention_partition_purge; RELEASE SAVEPOINT retention_partition_purge",
                        )
                        .await?;
                }
            }
        }
        client.simple_query("COMMIT").await?;
        Ok::<i64, String>(purged)
    }
    .await;
    let purged = match inventory_result {
        Ok(purged) => purged,
        Err(err) => {
            let _ = client.simple_query("ROLLBACK").await;
            let _ = client.terminate().await;
            return Err(err);
        }
    };
    if let Ok(current) = receipt.as_mut() {
        current.inventory_observations_purged = purged;
    }
    let _ = client.terminate().await;
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_sql_is_bounded_and_terminal_only() {
        let sql = build_retention_sweep_sql(500, 90);
        assert!(sql.contains("LIMIT 500"));
        assert!(sql.contains("retention_until < NOW()"));
        assert!(sql.contains("state IN ('delivered', 'ambiguous', 'abandoned')"));
        assert!(sql.contains("expires_at < NOW() - INTERVAL '90 days'"));
        assert!(!sql.contains("TRUNCATE"));
        assert!(!sql.contains("audit_log"));
        let candidates = build_inventory_purge_candidates_sql(500);
        assert!(candidates.contains("policy.deletion_method = 'partition_purge'"));
        assert!(candidates.contains("LIMIT 500"));
    }

    #[test]
    fn receipt_parser_maps_ordered_counts() {
        let result = PgQueryResult {
            columns: Vec::new(),
            rows: vec![vec![
                Some("1".to_string()),
                Some("2".to_string()),
                Some("3".to_string()),
                Some("4".to_string()),
                Some("5".to_string()),
            ]],
            command_tag: String::new(),
        };
        assert_eq!(
            parse_retention_sweep_receipt(&result),
            RetentionSweepReceipt {
                blueprints_expired: 1,
                deliveries_purged: 2,
                anchors_expired: 3,
                anchors_purged: 4,
                inventory_observations_purged: 5,
            }
        );
    }
}
