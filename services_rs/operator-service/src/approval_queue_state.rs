// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells the Core whether this edition has the approval queue.
//!
//! Only the Operator service and the Console get the edition. The agents run in the Core, so they
//! read this row: without the queue they recommend an action instead of asking for an approval that
//! nobody could give.

use fdai_http_runtime::approval_queue_state_sql;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use std::time::Duration;

const FIRST_REST: Duration = Duration::from_secs(5);
const LONGEST_REST: Duration = Duration::from_secs(300);

async fn write(dsn: &str, available: bool) -> Result<(), String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("dsn_invalid"))?;
    let sql = approval_queue_state_sql(available);
    match tokio::time::timeout(Duration::from_secs(10), PgWireClient::query_once(&config, &sql)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(_)) => Err(String::from("write_failed")),
        Err(_) => Err(String::from("timeout")),
    }
}

/// Writes the row in the background, again and again until the database took it.
pub(crate) fn publish(available: bool) {
    let dsn = ["FDAI_STATE_STORE_DSN", "FDAI_DATABASE_URL"]
        .iter()
        .find_map(|name| std::env::var(name).ok().map(|dsn| dsn.trim().to_string()).filter(|dsn| !dsn.is_empty()));
    let (Some(dsn), Ok(runtime)) = (dsn, tokio::runtime::Handle::try_current()) else {
        return;
    };
    runtime.spawn(async move {
        let mut rest = FIRST_REST;
        while let Err(error) = write(&dsn, available).await {
            eprintln!("[operator] The approval queue of this edition is not written yet: {error}");
            tokio::time::sleep(rest).await;
            rest = (rest * 2).min(LONGEST_REST);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_row_follows_the_edition() {
        let dsn = std::env::var("FDAI_VALIDATION_DATABASE_URL").expect("test database");
        let config = PgConnectionConfig::from_dsn(&dsn).expect("dsn");
        let query = |sql: &'static str| PgWireClient::query_once(&config, sql);
        query("CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz)")
            .await
            .expect("table");
        for (available, stored) in [(false, "false"), (true, "true"), (true, "true")] {
            write(&dsn, available).await.expect("written");
            let found = query("SELECT value->>'available' FROM state_kv WHERE key = 'edition:approval_queue'")
                .await
                .expect("read");
            assert_eq!(found.rows[0][0].as_deref(), Some(stored));
        }
    }
}
