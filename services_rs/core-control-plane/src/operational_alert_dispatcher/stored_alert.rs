// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What stays of a stored alert when the same finding is raised again.
//!
//! `told_at` is the time in seconds at which the alert became news: when it was stored, when it came back
//! after its end, or when its severity rose. The inbox of the Console compares it with what a person has
//! read. `peak` is the highest severity so far, so a severity that goes up and down is news only once.

pub(super) const NOW_SQL: &str = "floor(extract(epoch FROM NOW()))::bigint";

/// The higher the number, the worse.
macro_rules! rank {
    ($severity:expr) => {
        concat!("COALESCE(array_position(ARRAY['low', 'medium', 'high', 'critical'], lower(", $severity, ")), 0)")
    };
}
macro_rules! peak {
    () => {
        "COALESCE(state_kv.value->>'peak', state_kv.value->>'severity')"
    };
}
/// A higher severity than ever before in this alert.
macro_rules! rose {
    () => {
        concat!(rank!("EXCLUDED.value->>'severity'"), " > ", rank!(peak!()))
    };
}

/// The new value of a stored alert. A person who checked it did not see a higher severity, so the alert
/// opens again then. One that a person promoted stays checked, because its incident goes on.
pub(super) const KEPT_SQL: &str = concat!(
    "CASE \
         WHEN COALESCE(state_kv.value->>'state', 'open') = 'acknowledged' \
              AND ", rose!(), " AND state_kv.value->>'disposition' IS DISTINCT FROM 'promoted' THEN \
             EXCLUDED.value || jsonb_build_object('earlier_decision', jsonb_strip_nulls(jsonb_build_object( \
                 'by', state_kv.value->'acknowledged_by', 'at', state_kv.value->'acknowledged_at', \
                 'decision', state_kv.value->'disposition', 'reason', state_kv.value->'disposition_reason'))) \
         WHEN COALESCE(state_kv.value->>'state', 'open') = 'acknowledged' THEN \
             EXCLUDED.value \
             || jsonb_build_object( \
                 'state', 'acknowledged', \
                 'acknowledged_by', COALESCE(state_kv.value->'acknowledged_by', '\"operator\"'::jsonb), \
                 'acknowledged_at', COALESCE(state_kv.value->'acknowledged_at', to_jsonb(NOW()::text)) \
             ) \
             || jsonb_strip_nulls(jsonb_build_object( \
                 'disposition', state_kv.value->'disposition', \
                 'disposition_reason', state_kv.value->'disposition_reason', \
                 'disposition_class', state_kv.value->'disposition_class' \
             )) \
         WHEN COALESCE(state_kv.value->>'state', 'open') = 'open' THEN \
             EXCLUDED.value || (SELECT COALESCE(jsonb_object_agg(kept.key, kept.value), '{}') FROM jsonb_each(state_kv.value) kept \
                 WHERE kept.key IN ('earlier_decision', 'news_key', 'acknowledged_by', 'acknowledged_at', 'disposition', 'disposition_reason', 'disposition_class')) \
         ELSE EXCLUDED.value \
     END \
     || CASE WHEN COALESCE(state_kv.value->>'state', 'open') = 'resolved' \
          THEN jsonb_build_object('first_detected_at', EXCLUDED.value->'detected_at') \
          ELSE jsonb_build_object('first_detected_at', \
                 COALESCE(state_kv.value->'first_detected_at', state_kv.value->'detected_at', EXCLUDED.value->'detected_at')) \
            || CASE WHEN ", rose!(), " THEN jsonb_build_object('peak', EXCLUDED.value->'severity') \
               ELSE jsonb_build_object('peak', ", peak!(), ", \
                    'told_at', COALESCE(state_kv.value->'told_at', to_jsonb(floor(extract(epoch FROM state_kv.updated_at))::bigint))) END \
        END"
);

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::test_database::with_test_database;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_alert_is_news_again_when_it_comes_back_or_becomes_worse() {
        with_test_database(|db| async move {
            let raise = |severity: AlertSeverity| {
                build_operational_alert_persist_sql("one", &OperationalAlertEvent {
                    source: String::from("test"),
                    alert_kind: String::from("kind"),
                    severity,
                    subscription_id: String::from("s"),
                    resource_id: String::from("r"),
                    title: String::from("T"),
                    summary: String::from("S"),
                    recommended_guard: None,
                    evidence_digest: String::new(),
                    observed_at: format_utc_rfc3339_now(),
                })
            };
            // Whether the alert became news, its state, its highest severity, and who had checked it.
            let read = "SELECT ((value->>'told_at')::bigint > 100)::text || ' ' || (value->>'state') || ' ' || COALESCE(value->>'peak', '-') \
                || ' ' || COALESCE(value#>>'{earlier_decision,by}', '-') FROM state_kv WHERE key = 'runtime:operational-alert:one'";
            let set = |change: &str| format!("UPDATE state_kv SET value = value || '{change}' WHERE key = 'runtime:operational-alert:one'");
            let seen = r#"{"told_at": 100}"#;
            db.query(&raise(AlertSeverity::High)).await;
            assert_eq!(db.scalar(read).await, "true open - -");
            for (change, severity, expected) in [
                (seen, AlertSeverity::High, "false open high -"),
                (seen, AlertSeverity::Critical, "true open critical -"),
                (seen, AlertSeverity::High, "false open critical -"),
                (seen, AlertSeverity::Critical, "false open critical -"),
                (r#"{"told_at": 100, "state": "acknowledged", "acknowledged_by": "ann"}"#, AlertSeverity::Critical, "false acknowledged critical -"),
                (r#"{"told_at": 100, "peak": "high", "disposition": "promoted"}"#, AlertSeverity::Critical, "true acknowledged critical -"),
                (r#"{"told_at": 100, "peak": "high", "disposition": "noise"}"#, AlertSeverity::Critical, "true open critical ann"),
                (r#"{"told_at": 100, "state": "resolved"}"#, AlertSeverity::High, "true open - -"),
            ] {
                db.query(&set(change)).await;
                db.query(&raise(severity)).await;
                assert_eq!(db.scalar(read).await, expected, "after {change}");
            }
        })
        .await;
    }
}
