// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How large the database was, once an hour, so that its growth is measured and not guessed.

use fdai_adapter_postgres::{PgConnectionConfig, PgWireClient};
use std::time::Duration;

pub(crate) const KEY: &str = "runtime:database-size:v1";
const TRY_EVERY: Duration = Duration::from_secs(600);
const FIRST_TRY_AFTER: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(20);

/// Adds one `[epoch seconds, bytes]`. Several Consoles and a restart still give one value an hour,
/// and values older than 14 days go.
fn sample_sql() -> String {
    format!(
        "INSERT INTO state_kv (key, value, updated_at) \
         SELECT '{KEY}', jsonb_build_array(jsonb_build_array(EXTRACT(EPOCH FROM NOW())::bigint, pg_database_size(current_database()))), NOW() \
         WHERE NOT EXISTS (SELECT 1 FROM state_kv WHERE key = '{KEY}' AND updated_at > NOW() - INTERVAL '55 minutes') \
         ON CONFLICT (key) DO UPDATE SET updated_at = NOW(), value = ( \
             SELECT jsonb_agg(sample ORDER BY (sample->>0)::bigint) \
             FROM jsonb_array_elements(state_kv.value || EXCLUDED.value) sample \
             WHERE (sample->>0)::bigint > EXTRACT(EPOCH FROM NOW() - INTERVAL '14 days')) \
         WHERE state_kv.updated_at <= NOW() - INTERVAL '55 minutes'"
    )
}

pub(crate) fn spawn(database: PgConnectionConfig) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        tokio::spawn(async move {
            let sql = sample_sql();
            tokio::time::sleep(FIRST_TRY_AFTER).await;
            loop {
                // A failed try is no event of its own: the health check reports the database itself.
                let _ = tokio::time::timeout(TIMEOUT, PgWireClient::query_once(&database, &sql)).await;
                tokio::time::sleep(TRY_EVERY).await;
            }
        });
    });
}

/// Bytes that the database grows in a day. `None` until six hours are measured.
pub(crate) fn growth_per_day(samples: &[(u64, u64)]) -> Option<u64> {
    const SHORTEST: u64 = 6 * 3_600;
    let last = samples.last()?;
    // The last three days tell what happens now; an older clean-up would hide it.
    let first = samples.iter().find(|s| last.0.saturating_sub(s.0) <= 3 * 86_400)?;
    let seconds = last.0.saturating_sub(first.0);
    (seconds >= SHORTEST).then(|| {
        let grown = u128::from(last.1.saturating_sub(first.1)) * 86_400 / u128::from(seconds);
        u64::try_from(grown).unwrap_or(u64::MAX)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_needs_six_hours_and_looks_at_the_last_three_days() {
        assert_eq!(growth_per_day(&[]), None);
        assert_eq!(growth_per_day(&[(0, 10), (3_600, 20)]), None);
        assert_eq!(growth_per_day(&[(0, 1_000), (43_200, 1_500)]), Some(1_000));
        assert_eq!(growth_per_day(&[(0, 9_000), (400_000, 1_000), (486_400, 1_200)]), Some(200));
        assert_eq!(growth_per_day(&[(0, 2_000), (86_400, 1_000)]), Some(0));
    }
}
