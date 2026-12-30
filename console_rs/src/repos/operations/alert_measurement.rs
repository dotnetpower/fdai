// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How useful the alerts of the last seven days were, counted from the stored alerts themselves.
//!
//! The figures say how often the same alert came again, how many alerts ended without a person, how
//! many nobody answered, and what people decided. A share that no person's decision supports is
//! null, never zero. Alerts that were closed together have a figure of their own, because nobody
//! looked at them one by one.

use super::*;

/// Days that the measurement covers.
const WINDOW_DAYS: i64 = 7;
/// An alert that ends without a person within this many minutes reported a short disturbance.
const SHORT_MINUTES: i64 = 10;

/// One row per alert kind. "The same alert" has the same kind, resource and title. A time that is
/// no timestamp counts as the time of the last write, so one bad record cannot stop the reading.
/// A person's decision on one alert always names a disposition, so a stored reason without one means
/// that the alert was closed together with others.
fn measurement_sql() -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=only integer constants are inserted
    format!(
        "WITH alert AS (SELECT \
           COALESCE(NULLIF(value->>'category', ''), value->>'alert_kind', '') AS kind, \
           COALESCE(value->>'resource', '') AS resource, COALESCE(value->>'vector', '') AS title, \
           lower(COALESCE(value->>'state', 'open')) AS state, \
           COALESCE(value->>'acknowledged_by', '') <> '' AS by_person, \
           lower(COALESCE(value->>'state', '')) = 'resolved' AND COALESCE(value->>'disposition', '') = '' \
             AND COALESCE(value->>'disposition_reason', '') <> '' AS closed_together, \
           COALESCE(value->>'disposition', '') AS decision, \
           CASE WHEN COALESCE(value->>'first_detected_at', value->>'detected_at', '') ~ '{ISO_TIME}' \
             THEN COALESCE(value->>'first_detected_at', value->>'detected_at')::timestamptz \
             ELSE updated_at END AS raised_at, \
           CASE WHEN COALESCE(value->>'resolved_at', '') ~ '{ISO_TIME}' \
             THEN (value->>'resolved_at')::timestamptz END AS ended_at \
           FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
             AND value->>'synthetic' IS DISTINCT FROM 'true') \
         SELECT kind, count(*), count(DISTINCT (resource, title)), count(DISTINCT title), \
           count(*) FILTER (WHERE state NOT IN ('acknowledged', 'resolved')), \
           count(*) FILTER (WHERE state NOT IN ('acknowledged', 'resolved') \
             AND raised_at < now() - interval '1 day'), \
           count(*) FILTER (WHERE state = 'resolved' AND NOT by_person AND NOT closed_together), \
           count(*) FILTER (WHERE state = 'resolved' AND NOT by_person AND NOT closed_together \
             AND ended_at - raised_at <= interval '{SHORT_MINUTES} minutes'), \
           count(*) FILTER (WHERE by_person AND NOT closed_together), \
           count(*) FILTER (WHERE decision = 'promoted'), \
           count(*) FILTER (WHERE decision = 'expected_work'), \
           count(*) FILTER (WHERE closed_together) \
         FROM alert WHERE raised_at >= now() - interval '{WINDOW_DAYS} days' \
         GROUP BY kind ORDER BY 2 DESC, 1"
    )
}

const ISO_TIME: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}";

/// Counts of one alert kind, or of all kinds together.
#[derive(Clone, Copy, Default)]
struct Figures {
    raised: i64,
    distinct: i64,
    titles: i64,
    open: i64,
    open_over_a_day: i64,
    ended_alone: i64,
    ended_alone_shortly: i64,
    answered: i64,
    promoted: i64,
    expected: i64,
    closed_together: i64,
}

impl Figures {
    fn add(&mut self, other: &Self) {
        self.raised += other.raised;
        self.distinct += other.distinct;
        self.titles += other.titles;
        self.open += other.open;
        self.open_over_a_day += other.open_over_a_day;
        self.ended_alone += other.ended_alone;
        self.ended_alone_shortly += other.ended_alone_shortly;
        self.answered += other.answered;
        self.promoted += other.promoted;
        self.expected += other.expected;
        self.closed_together += other.closed_together;
    }

    fn json(&self) -> Value {
        let share = |part: i64, whole: i64| {
            (whole > 0).then(|| (part as f64 / whole as f64 * 1000.0).round() / 10.0)
        };
        let repeated = self.raised - self.distinct;
        let judged = self.promoted + self.expected;
        json!({
            "raised": self.raised,
            "titles": self.titles,
            "repeated": repeated,
            "repeated_pct": share(repeated, self.raised),
            "open": self.open,
            "open_over_a_day": self.open_over_a_day,
            "ended_alone": self.ended_alone,
            "ended_alone_shortly": self.ended_alone_shortly,
            "answered": self.answered,
            "answered_pct": share(self.answered, self.raised - self.closed_together),
            "closed_together": self.closed_together,
            "judged": judged,
            "judged_real": self.promoted,
            "judged_expected": self.expected,
            "expected_pct": share(self.expected, judged)
        })
    }
}

/// The measurement, or null when the alerts could not be read.
pub(super) async fn measure_alert_quality(db: &DbHandle) -> Value {
    let Ok(read) = db.query_single_readonly(&measurement_sql()).await else {
        return Value::Null;
    };
    let mut total = Figures::default();
    let mut kinds: Vec<Value> = Vec::with_capacity(read.rows.len());
    for row in &read.rows {
        let n = |column| cell_i64(row, column).unwrap_or(0);
        let figures = Figures {
            raised: n(1),
            distinct: n(2),
            titles: n(3),
            open: n(4),
            open_over_a_day: n(5),
            ended_alone: n(6),
            ended_alone_shortly: n(7),
            answered: n(8),
            promoted: n(9),
            expected: n(10),
            closed_together: n(11),
        };
        total.add(&figures);
        let mut kind = figures.json();
        kind["category"] = json!(cell_str(row, 0));
        kinds.push(kind);
    }
    json!({
        "window_days": WINDOW_DAYS,
        "short_minutes": SHORT_MINUTES,
        "total": total.json(),
        "kinds": kinds
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn a_share_without_a_basis_is_null() {
        let none = Figures::default().json();
        assert!(none["repeated_pct"].is_null() && none["expected_pct"].is_null());
        let unjudged = Figures { raised: 4, distinct: 1, answered: 1, ..Figures::default() }.json();
        assert_eq!((&unjudged["repeated"], &unjudged["repeated_pct"]), (&json!(3), &json!(75.0)));
        assert!(unjudged["expected_pct"].is_null());
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_figures_count_repeats_ends_and_decisions() {
        let graph = TestGraph::create("alert_measurement", &[], &[]).await;
        let unread = measure_alert_quality(&graph.db).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 CREATE FUNCTION at(age interval) RETURNS text LANGUAGE sql AS \
                   $$ SELECT to_char((now() - age) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') $$; \
                 INSERT INTO state_kv (key, value) SELECT 'runtime:operational-alert:' || id, v FROM (VALUES \
                   ('a1', jsonb_build_object('category', 'cpu', 'resource', 'vm1', 'vector', 'T', 'state', 'open', 'detected_at', at('2 days'))), \
                   ('a2', jsonb_build_object('category', 'cpu', 'resource', 'vm1', 'vector', 'T', 'state', 'resolved', 'detected_at', at('60 minutes'), 'resolved_at', at('55 minutes'))), \
                   ('a3', jsonb_build_object('category', 'cpu', 'resource', 'vm1', 'vector', 'T', 'state', 'resolved', 'detected_at', at('5 hours'), 'resolved_at', at('1 hour'))), \
                   ('a4', jsonb_build_object('category', 'cpu', 'resource', 'vm2', 'vector', 'T', 'detected_at', 'unreadable')), \
                   ('a5', jsonb_build_object('category', 'cpu', 'resource', 'vm3', 'vector', 'T', 'state', 'open', 'detected_at', at('8 days'))), \
                   ('a6', jsonb_build_object('category', 'cpu', 'resource', 'vm4', 'vector', 'T', 'state', 'open', 'detected_at', at('1 hour'), 'synthetic', true)), \
                   ('b1', jsonb_build_object('category', 'act', 'resource', 'vm1', 'vector', 'T', 'state', 'acknowledged', 'detected_at', at('1 hour'), 'acknowledged_by', 'op', 'disposition', 'expected_work')), \
                   ('b2', jsonb_build_object('category', 'act', 'resource', 'vm2', 'vector', 'U', 'state', 'resolved', 'detected_at', at('1 hour'), 'acknowledged_by', 'op', 'disposition', 'promoted')), \
                   ('c1', jsonb_build_object('category', 'old', 'resource', 'vm9', 'vector', 'V', 'state', 'resolved', 'detected_at', at('1 hour'), 'resolved_at', at('55 minutes'), 'acknowledged_by', 'op', 'disposition_reason', 'its cause is gone')) \
                 ) rows(id, v)",
            )
            .await;
        let measured = measure_alert_quality(&graph.db).await;
        graph.remove().await;

        assert!(unread.is_null());
        let cpu = &measured["kinds"][0];
        assert_eq!((&cpu["category"], &cpu["raised"]), (&json!("cpu"), &json!(4)));
        assert_eq!((&cpu["repeated"], &cpu["titles"]), (&json!(2), &json!(1)));
        assert_eq!((&cpu["open"], &cpu["open_over_a_day"]), (&json!(2), &json!(1)));
        assert_eq!((&cpu["ended_alone"], &cpu["ended_alone_shortly"]), (&json!(2), &json!(1)));
        assert!(cpu["expected_pct"].is_null());
        let act = &measured["kinds"][1];
        assert_eq!((&act["repeated"], &act["ended_alone"]), (&json!(0), &json!(0)));
        assert_eq!((&act["answered"], &act["judged"], &act["expected_pct"]), (&json!(2), &json!(2), &json!(50.0)));
        let old = &measured["kinds"][2];
        assert_eq!((&old["closed_together"], &old["answered"], &old["ended_alone"], &old["judged"]), (&json!(1), &json!(0), &json!(0), &json!(0)));
        assert!(old["answered_pct"].is_null() && old["expected_pct"].is_null());
        let total = &measured["total"];
        assert_eq!((&total["raised"], &total["closed_together"], &total["answered_pct"]), (&json!(7), &json!(1), &json!(33.3)));
    }
}
