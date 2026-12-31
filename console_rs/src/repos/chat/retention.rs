// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deletes old conversations, only while an operator has set a period. Without one nothing is deleted.

use super::*;

const SETTING: &str = "FDAI_CHAT_RETENTION_DAYS";
const EVERY: Duration = Duration::from_secs(60 * 60);
const FIRST_AFTER: Duration = Duration::from_secs(5 * 60);

/// The period that was set. A value outside the limits of the setting deletes nothing.
fn days_of(raw: &str) -> Option<u32> {
    raw.trim().parse().ok().filter(|days| (7..=3650).contains(days))
}

pub fn spawn_conversation_retention(db: DbHandle) {
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_AFTER).await;
        loop {
            let days = fdai_contracts::runtime_settings::var(SETTING).ok().as_deref().and_then(days_of);
            if let Some(days) = days.filter(|_| db.mutations_allowed() && crate::shared_work::is_mine()) {
                match delete_older_than(&db, days, "chat:").await {
                    Ok(0) => {}
                    Ok(deleted) => record(&db, days, deleted).await,
                    Err(reason) => eprintln!("[fdai-console] old conversations were not deleted: {reason}"),
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// `updated_at` moves with every question, so a conversation in use stays. `start` is `chat:` except in
/// tests.
async fn delete_older_than(db: &DbHandle, days: u32, start: &str) -> Result<i64, String> {
    let kinds = ["session", "question", "feedback", "number-review"]
        .map(|kind| format!("starts_with(key, {})", pg_quote_literal(&format!("{start}{kind}:"))))
        .join(" OR ");
    let sql = format!(
        "WITH gone AS (DELETE FROM state_kv WHERE ({kinds}) \
         AND updated_at < now() - interval '{days} days' RETURNING 1) SELECT count(*) FROM gone"
    );
    let table = db.change_shared_chat_state(&sql).await?;
    Ok(table.rows.first().and_then(|row| cell_i64(row, 0)).unwrap_or(0))
}

async fn record(db: &DbHandle, days: u32, deleted: i64) {
    let at = fdai_contracts::digest::now_unix_secs();
    let payload = json!({ "days": days, "deleted_records": deleted, "at": at }).to_string();
    let done = db
        .execute_audited_kv_mutation("chat:retention:last", &payload, "console-chat", "chat_retention_delete", &format!("chat-retention-{at}"))
        .await;
    if let Err(reason) = done {
        eprintln!("[fdai-console] {deleted} old chat records were deleted, but not written to the audit log: {reason}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_deleted_without_a_valid_period() {
        for raw in ["", "0", "6", "-30", "30 days", "4000"] {
            assert_eq!(days_of(raw), None, "{raw}");
        }
        assert_eq!(days_of(" 30 "), Some(30));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_old_conversations_go() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_retention", &[], &[]).await;
        graph
            .run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())")
            .await;
        let db = graph.writable();
        let start = format!("test-{}:", std::process::id());
        for (key, age) in [("session:old", 40), ("question:old", 40), ("number-review:old", 40), ("session:new", 3), ("memory:old", 40)] {
            let sql = format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, '{{}}'::jsonb, now() - interval '{age} days')",
                pg_quote_literal(&format!("{start}{key}"))
            );
            db.change_shared_chat_state(&sql).await.expect("row");
        }
        assert_eq!(delete_older_than(&db, 30, &start).await, Ok(3));
        let left = format!(
            "WITH gone AS (DELETE FROM state_kv WHERE starts_with(key, {}) RETURNING key) SELECT string_agg(key, ',' ORDER BY key) FROM gone",
            pg_quote_literal(&start)
        );
        let left = db.change_shared_chat_state(&left).await.expect("rest");
        drop(db);
        graph.remove().await;
        assert_eq!(cell_str(&left.rows[0], 0), format!("{start}memory:old,{start}session:new"));
    }
}
