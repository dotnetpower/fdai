// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use std::time::{Duration, Instant};

pub(super) const TYPED_MUTATION_CAPABILITY: &str = "operations.typed-mutation";

// Keep the same freshness window as the Operator's projection reader. Core
// publishes `none` with a NULL deadline only for an independently verified grant.
const FRESH_TYPED_MUTATION: &str = "
    SELECT floor(extract(epoch FROM (
        least(observed_at + interval '5 minutes',
              coalesce(trial_expires_at, observed_at + interval '5 minutes'))
        - statement_timestamp())) * 1000)::bigint::text
    FROM licensing_entitlement_state
    WHERE singleton AND notice = 'none'
      AND observed_at <= statement_timestamp()
      AND observed_at > statement_timestamp() - interval '5 minutes'
      AND (trial_expires_at IS NULL OR
           (isfinite(trial_expires_at) AND trial_expires_at > statement_timestamp()))";

#[derive(Clone, Copy)]
pub(super) enum ProjectionDecision {
    AllowedUntil(Instant),
    Withheld,
    Unavailable,
}

impl ProjectionDecision {
    pub(super) fn denial(self) -> Option<&'static str> {
        match self {
            Self::AllowedUntil(deadline) if Instant::now() < deadline => None,
            Self::AllowedUntil(_) | Self::Withheld => Some("typed_mutation_entitlement_required"),
            Self::Unavailable => Some("typed_mutation_entitlement_unavailable"),
        }
    }

    fn from_remaining_millis(started_at: Instant, value: &str) -> Self {
        match value.parse::<u64>() {
            Ok(0) => Self::Withheld,
            // Count time from before the query, so I/O cannot extend a database deadline.
            Ok(ms @ 1..=300_000) => Self::AllowedUntil(started_at + Duration::from_millis(ms)),
            _ => Self::Unavailable,
        }
    }
}

pub(super) async fn read(database: Option<&PgConnectionConfig>) -> ProjectionDecision {
    let Some(database) = database else {
        return ProjectionDecision::Unavailable;
    };
    let started_at = Instant::now();
    let Ok(Ok(result)) = tokio::time::timeout(
        Duration::from_secs(2),
        PgWireClient::query_once(database, FRESH_TYPED_MUTATION),
    )
    .await
    else {
        return ProjectionDecision::Unavailable;
    };
    match result.rows.as_slice() {
        [] => ProjectionDecision::Withheld,
        [row] => match row.as_slice() {
            [Some(value)] => ProjectionDecision::from_remaining_millis(started_at, value),
            _ => ProjectionDecision::Unavailable,
        },
        _ => ProjectionDecision::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_query_time_cannot_extend_projected_entitlement() {
        let started_at = Instant::now() - Duration::from_secs(2);
        assert_eq!(
            ProjectionDecision::from_remaining_millis(started_at, "1000").denial(),
            Some("typed_mutation_entitlement_required")
        );
        assert_eq!(
            ProjectionDecision::from_remaining_millis(started_at, "300000").denial(),
            None
        );
        assert_eq!(
            ProjectionDecision::from_remaining_millis(started_at, "300001").denial(),
            Some("typed_mutation_entitlement_unavailable")
        );
    }
}
