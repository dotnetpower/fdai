// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What one FDAI agent recorded and received, from the event log of the agents.

use super::operations::brief;
use super::*;

/// What each of the 15 agents answers for. An operator who asks one agent also learns whose work the
/// question belongs to.
pub const AGENT_DUTIES: [(&str, &str); 15] = [
    ("Odin", "decides between opposed proposals and reviews the week"),
    ("Thor", "the only agent that starts a change, and only an approved one"),
    ("Forseti", "judges findings and signals by rules and risk, and never executes"),
    ("Huginn", "receives changes, signals, readings and cost"),
    ("Heimdall", "finds unusual behavior and changed settings, checks the effect of changes, watches the agents"),
    ("Vidar", "prepares and requests the undo of a change"),
    ("Var", "asks people for approval and enforces who may answer"),
    ("Bragi", "tells people what they need to know: alerts and this chat"),
    ("Saga", "writes the audit chain and opens issues"),
    ("Mimir", "checks proposed rules and asks people to activate them"),
    ("Muninn", "keeps state snapshots and closed cases"),
    ("Norns", "finds patterns in closed cases and proposes rules"),
    ("Njord", "finds unusual cost and watches budgets"),
    ("Freyr", "forecasts when a resource is full and finds idle ones"),
    ("Loki", "scores resilience and proposes drills"),
];

/// Without a period in the question, this many minutes are read.
const DEFAULT_MINUTES: i64 = 7 * 24 * 60;

/// The agent with exactly this name. `@Thor` and `fdai.pantheon.thor` are the same agent.
#[must_use]
pub fn agent_named(raw: &str) -> Option<&'static str> {
    let raw = raw.trim().trim_start_matches('@');
    let name = raw.rsplit('.').next().unwrap_or(raw);
    AGENT_DUTIES.iter().map(|(agent, _)| *agent).find(|agent| agent.eq_ignore_ascii_case(name))
}

/// The one agent that an `agent` lookup is about. Without one, it is about all of them.
pub(super) fn agent_of(lookup: &EvidenceLookup) -> Option<&'static str> {
    agent_named(&lookup.actor).or_else(|| match lookup.names.as_slice() {
        [one] => agent_named(one),
        _ => None,
    })
}

/// What the record of an event says about how it ended, and the words for it.
const OUTCOMES: [(&str, &str); 6] =
    [("state", "state"), ("decision", "decision"), ("route", "route"), ("mode", "mode"), ("severity", "severity"), ("change_kind", "change kind")];

/// How an event ended, in one text.
const OUTCOME_SQL: &str = "concat_ws(', ', 'state ' || (payload->>'state'), 'decision ' || (payload->>'decision'), \
    'route ' || (payload->>'route'), 'mode ' || (payload->>'mode'), 'severity ' || (payload->>'severity'), payload->>'change_kind')";

/// Measured values and short names of an event. No field that can hold a person.
const FACTS_SQL: &str = "(SELECT string_agg(k || '=' || (payload->>k), ', ' ORDER BY k) FROM jsonb_object_keys(payload) k \
    WHERE jsonb_typeof(payload->k) IN ('number', 'boolean') \
       OR (jsonb_typeof(payload->k) = 'string' AND k IN ('agent', 'service', 'outcome', 'symptom', 'hypothesis', 'day', 'currency', 'concept', 'about')))";

const UTC_SQL: &str = "AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";

pub(super) async fn records(db: &DbHandle, lookup: &EvidenceLookup, agent: &'static str) -> LookupResult {
    let mut lookup = lookup.clone();
    lookup.names.retain(|n| agent_named(n) != Some(agent));
    let no_period = lookup.last_minutes == 0 && lookup.since.is_empty() && lookup.until.is_empty();
    if no_period {
        lookup.last_minutes = DEFAULT_MINUTES;
    }
    let lookup = &lookup;
    let duty = AGENT_DUTIES.iter().find(|(name, _)| *name == agent).map_or("", |(_, duty)| duty);
    let mut result = LookupResult::new(
        lookup,
        format!(
            "what the FDAI agent {agent} recorded | {agent} {duty}{} | {}",
            if lookup.names.is_empty() { String::new() } else { format!(" | about {}", lookup.names.join(", ")) },
            period_text(lookup)
        ),
    );
    result.agent = agent;
    result.identifier(agent);
    let literal = pg_quote_literal(agent);
    let mut condition = format!("publisher = {literal}{}", period_sql(lookup, "emitted_at"));
    let mut name_note = None;
    // Resources with a longer name are other resources. Their events are named, and not counted.
    let mut others = String::from("SELECT NULL, NULL, NULL WHERE false");
    if !lookup.names.is_empty() {
        let text = "concat_ws(' ', correlation_id, payload::text)";
        let (names, note) = name_condition(db, lookup, &format!("agent_event WHERE {condition}"), text).await;
        if note.is_none() {
            // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
            others = format!(
                // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
                "SELECT split_part(payload->>'resource_ref', '/', -1), count(*), count(*) OVER () FROM agent_event \
                 WHERE {condition} AND {} AND NOT {names} GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 10",
                partial_names_sql("payload->>'resource_ref'", &lookup.names)
            );
        }
        condition.push_str(&format!(" AND {names}"));
        name_note = note;
    }
    let outcomes = OUTCOMES.map(|(key, _)| format!("COALESCE(payload->>'{key}', '')")).join(", ");
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let kinds = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT replace(topic, 'object.', ''), count(*), to_char(max(emitted_at) {UTC_SQL}), {outcomes} \
         FROM agent_event WHERE {condition} GROUP BY 1, 4, 5, 6, 7, 8, 9 ORDER BY 1, 2 DESC, 4, 5, 6, 7, 8, 9"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let actions = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT payload->>'action_type', count(*), count(DISTINCT payload->>'run_id') FROM agent_event \
         WHERE {condition} AND COALESCE(payload->>'action_type', '') <> '' GROUP BY 1 ORDER BY 3 DESC, 2 DESC, 1"
    );
    // One run writes an event for each step, so the events are not the number of runs.
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let runs = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT state, count(*), sum(count(*)) OVER ()::bigint FROM (SELECT DISTINCT ON (payload->>'run_id') \
         COALESCE(payload->>'state', payload->>'decision', payload->>'run_state', 'not recorded') AS state \
         FROM agent_event WHERE {condition} AND payload->>'run_id' IS NOT NULL ORDER BY payload->>'run_id', seq DESC) r \
         GROUP BY 1 ORDER BY 2 DESC, 1"
    );
    // A few of each kind, so that a frequent kind doesn't hide the others.
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let newest = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT to_char(emitted_at {UTC_SQL}), replace(topic, 'object.', ''), {OUTCOME_SQL}, \
         COALESCE(payload->>'action_type', ''), COALESCE(payload->>'resource_ref', payload->>'target_resource_ref', ''), \
         COALESCE(payload->>'rule_id', ''), \
         COALESCE(payload->>'reason', payload->>'title', ''), COALESCE({FACTS_SQL}, '') \
         FROM (SELECT *, row_number() OVER (PARTITION BY topic ORDER BY seq DESC) AS nth FROM agent_event WHERE {condition}) e \
         WHERE nth <= 10 ORDER BY seq DESC LIMIT 20"
    );
    let received = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT replace(e.topic, 'object.', ''), count(*), count(*) FILTER (WHERE d.state = 'dead'), \
         sum(count(*)) OVER ()::bigint FROM agent_event_delivery d JOIN agent_event e ON e.seq = d.seq \
         WHERE d.agent = {literal}{} GROUP BY 1 ORDER BY 2 DESC, 1",
        period_sql(lookup, "e.emitted_at")
    );
    let state = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT to_char(r.last_seen_at {UTC_SQL}), r.last_seen_at > now() - interval '10 minutes', COALESCE(r.last_error, ''), \
         COALESCE(to_char(r.last_error_at {UTC_SQL}), ''), {} \
         FROM (SELECT min(emitted_at) AS first FROM agent_event) l LEFT JOIN agent_runtime r ON r.agent = {literal}",
        record_start_sql(lookup, "l.first"),
    );
    let Ok(read) = db.query_many_readonly(&[&kinds, &actions, &runs, &newest, &received, &state, &others]).await else {
        return result.failed();
    };
    let [kinds, actions, runs, newest, received, state, others] = [0, 1, 2, 3, 4, 5, 6].map(|i| &read[i].rows);
    let said = |i: usize| state.first().map(|r| cell_str(r, i)).unwrap_or_default();
    let log_start = format_iso_utc_to_kst(&said(4));

    if said(5).starts_with('t') {
        result.before_records = true;
        result.observed_at = said(0);
        result.lines.push(format!(
            "The record of the agents starts at {log_start}, after this period. What {agent} did in it is UNKNOWN. Answer that it is unknown because nothing was recorded yet. Never say that {agent} did nothing or that there were 0."
        ));
        return result;
    }
    if kinds.is_empty() && !lookup.names.is_empty() {
        // The records without the name are the honest answer, and they say that the name is missing.
        let wide = EvidenceLookup { names: Vec::new(), ..lookup.clone() };
        let mut all = Box::pin(records(db, &wide, agent)).await;
        all.lines.insert(0, format!("NO record of {agent} in this period names {}. Say so. These are its other records:", lookup.names.join(", ")));
        return all;
    }
    if no_period {
        result.lines.push(String::from(
            "No period was found in the question, so the counts are for the last 7 days. If the question does name one, such as yesterday, these are NOT its counts: say for which days they are."
        ));
    }
    // Every count below covers all events. Only the examples are a part.
    let total: i64 = kinds.iter().filter_map(|r| cell_i64(r, 1)).sum();
    result.total = Some(total);
    result.listed = usize::try_from(total).unwrap_or(0);
    result.observed_at = newest.first().map_or_else(|| said(0), |r| cell_str(r, 0));
    if said(6).starts_with('t') {
        result.lines.push(format!(
            "The record of the agents starts at {log_start}. Every count here is SINCE THEN and not for the whole period. What happened earlier is unknown, not zero: say both in the sentence with the count."
        ));
    }
    // Core removes these copies earlier than the other events (`delete_expired` in its event store).
    if let Some(note) = match agent {
        "Saga" => Some("Receipts (audit-entry) stay here for 7 days, and the audit log keeps them all. For an earlier time their count here is unknown, not zero."),
        "Huginn" => Some("Inventory changes (change.delta) stay here for 7 days and metric samples for 2 days. For an earlier time their count here is unknown, not zero."),
        _ => None,
    } {
        result.lines.push(String::from(note));
    }
    result.lines.extend(name_note);
    if !others.is_empty() {
        result.lines.push(format!(
            "NOT counted, because these are other resources with a longer name: {}{}.",
            others.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join(", "),
            match rows_total(others, 2) - 10 { n if n > 0 => format!(" and {n} more"), _ => String::new() }
        ));
    }
    result.lines.push(if said(0).is_empty() {
        format!("{agent} never reported a state here.")
    } else {
        format!(
            "{agent} {} (last seen {}). {}",
            if said(1).starts_with('t') { "is running" } else { "has NOT reported within the last 10 minutes" },
            format_iso_utc_to_kst(&said(0)),
            if said(2).is_empty() { String::from("No error is recorded.") } else { format!("Last error {}: {}.", format_iso_utc_to_kst(&said(3)), brief(&said(2), 200)) },
        )
    });
    if agent == "Odin" {
        result.lines.push(String::from(
            "What Odin decided between the agents is no event. It stands in the records of the discussions, so a count here is no answer to how often Odin decided: give the count of the discussions."
        ));
    }
    if kinds.is_empty() {
        result.lines.push(format!("{agent} recorded nothing itself in this period."));
    } else {
        result.lines.push(String::from("Mode shadow means that FDAI only recorded what it would do and changed nothing."));
        let lines = kind_lines(kinds);
        result.lines.push(format!(
            "ALL {} kinds of events that {agent} wrote, with exact counts. Each kind is something else: never add the counts of two kinds, and answer a question about one kind only with its line.",
            lines.len()
        ));
        result.lines.extend(lines);
    }
    if !runs.is_empty() {
        result.lines.push(format!(
            "One run writes several events, so count the work in runs: these events belong to {} runs. The newest recorded step of each run: {}.",
            rows_total(runs, 2),
            runs.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join(", ")
        ));
    }
    if !actions.is_empty() {
        result.lines.push(format!("ALL {} kinds of work (action types) in these events, with exact counts. A question about the kinds of work or actions is answered with ALL of these lines:", actions.len()));
        for r in actions {
            let (action, events, runs) = (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0), cell_i64(r, 2).unwrap_or(0));
            result.lines.push(if runs > 0 { format!("- {action}: {runs} runs ({events} events)") } else { format!("- {action}: {events} events") });
            result.identifier(&action);
        }
    }
    if !received.is_empty() {
        let dead: i64 = received.iter().filter_map(|r| cell_i64(r, 2)).sum();
        result.lines.push(format!(
            "ALL {} kinds of events that {agent} received from other agents in this period, {} events: {}. {}",
            received.len(),
            rows_total(received, 3),
            received.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join(", "),
            if dead == 0 { String::from("None of them failed for good.") } else { format!("{dead} of them failed for good.") }
        ));
    }
    if !newest.is_empty() {
        result.lines.push(String::from("Examples, the newest of each kind (time | kind | outcome | action | target | rule | reason | other recorded values, which are no reasons). Never count these lines, and never say how many of them there are:"));
        for r in newest {
            let (action, target, rule) = (cell_str(r, 3), cell_str(r, 4), cell_str(r, 5));
            result.lines.push(format!("- {} | {}", format_iso_utc_to_kst(&cell_str(r, 0)), joined(&[
                &cell_str(r, 1), &cell_str(r, 2), &action, &short_target(&target), &rule,
                &brief(&short_reason(&cell_str(r, 6)), 160), &brief(&cell_str(r, 7), 160),
            ])));
            for x in [&action, &rule, target.rsplit('/').next().unwrap_or("")] {
                result.identifier(x);
            }
        }
    }
    result
}

/// One line for each kind of event: its total, how the total splits, and every combination when it splits
/// in more than one way. `rows` is `(kind, count, newest, one column for each of OUTCOMES)`, by kind.
fn kind_lines(rows: &[Vec<Option<String>>]) -> Vec<String> {
    rows.chunk_by(|a, b| a[0] == b[0])
        .map(|rows| {
            let count = |r: &[Option<String>]| cell_i64(r, 1).unwrap_or(0);
            let mut splits: Vec<String> = Vec::new();
            for (i, (_, word)) in OUTCOMES.iter().enumerate() {
                let mut values: Vec<(String, i64)> = Vec::new();
                for r in rows {
                    let value = cell_str(r, 3 + i);
                    match values.iter_mut().find(|(v, _)| *v == value) {
                        Some((_, n)) => *n += count(r),
                        None => values.push((value, count(r))),
                    }
                }
                if values.iter().any(|(v, _)| !v.is_empty()) {
                    values.sort_by_key(|(_, n)| -n);
                    splits.push(format!("{word}: {}", values.iter().map(|(v, n)| format!("{} {n}", if v.is_empty() { "(none)" } else { v })).collect::<Vec<_>>().join(", ")));
                }
            }
            let newest = rows.iter().map(|r| cell_str(r, 2)).max().unwrap_or_default();
            let mut line = format!("- {}: {} events, last {}", cell_str(&rows[0], 0), rows.iter().map(|r| count(r)).sum::<i64>(), format_iso_utc_to_kst(&newest));
            for split in &splits {
                line.push_str(&format!(" | {split}"));
            }
            if rows.len() > 1 && splits.len() > 1 {
                let together = rows
                    .iter()
                    .map(|r| format!("{} {}", (3..3 + OUTCOMES.len()).map(|i| cell_str(r, i)).filter(|v| !v.is_empty()).collect::<Vec<_>>().join("+"), count(r)))
                    .collect::<Vec<_>>();
                line.push_str(&format!(" | together: {}", together.join(", ")));
            }
            line
        })
        .collect()
}

fn joined(parts: &[&str]) -> String {
    parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" | ")
}

/// A resource id inside a sentence, as its name.
fn short_reason(reason: &str) -> String {
    reason.split_whitespace().map(|word| if word.starts_with("scope-") { short_target(word) } else { word.to_string() }).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    fn lookup(actor: &str, names: &[&str]) -> EvidenceLookup {
        EvidenceLookup {
            source: String::from("agent"),
            actor: actor.to_string(),
            names: names.iter().map(ToString::to_string).collect(),
            ..EvidenceLookup::default()
        }
    }

    #[test]
    fn an_agent_is_found_by_its_exact_name_only() {
        assert_eq!(agent_of(&lookup("fdai.pantheon.thor", &[])), Some("Thor"));
        assert_eq!(agent_of(&lookup("", &["@Var"])), Some("Var"));
        assert_eq!(agent_of(&lookup("", &[])), None);
        assert_eq!(agent_of(&lookup("", &["Thor", "Var"])), None, "two agents are no single one");
        assert_eq!(agent_named("variable"), None);
    }

    #[test]
    fn the_duties_name_the_agents_of_the_console() {
        let mut duties: Vec<&str> = AGENT_DUTIES.iter().map(|(name, _)| *name).collect();
        let mut agents: Vec<&str> = crate::domains::agents::PANTHEON_CATALOG.iter().map(|a| a.name).collect();
        duties.sort_unstable();
        agents.sort_unstable();
        assert_eq!(duties, agents);
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_record_of_an_agent_counts_runs_once_and_admits_what_is_missing() {
        let graph = TestGraph::create("chat_agent_log", &["vm-a compute.vm"], &[]).await;
        graph
            .run(
                "CREATE TABLE agent_event (seq BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, topic TEXT, publisher TEXT, \
                   correlation_id TEXT DEFAULT '', payload JSONB, emitted_at TIMESTAMPTZ DEFAULT now()); \
                 CREATE TABLE agent_event_delivery (agent TEXT, seq BIGINT, state TEXT); \
                 CREATE TABLE agent_runtime (agent TEXT, last_seen_at TIMESTAMPTZ, last_error TEXT, last_error_at TIMESTAMPTZ); \
                 INSERT INTO agent_event (topic, publisher, payload) VALUES \
                   ('object.action-run', 'Thor', '{\"run_id\": \"r1\", \"state\": \"planned\", \"mode\": \"shadow\", \"action_type\": \"ops.a\", \"resource_ref\": \"scope-1/vm-a\"}'), \
                   ('object.action-run', 'Thor', '{\"run_id\": \"r1\", \"state\": \"awaiting_approval\", \"mode\": \"shadow\", \"action_type\": \"ops.a\", \"resource_ref\": \"scope-1/vm-a\", \"approver\": \"someone\"}'), \
                   ('object.action-run', 'Thor', '{\"run_id\": \"r2\", \"state\": \"planned\", \"mode\": \"shadow\", \"action_type\": \"ops.a\", \"resource_ref\": \"scope-1/vm-b\"}'), \
                   ('object.action-run', 'Thor', '{\"run_id\": \"r3\", \"state\": \"planned\", \"mode\": \"shadow\", \"action_type\": \"ops.b\", \"resource_ref\": \"scope-1/vm-b_osdisk\"}'), \
                   ('object.cost-anomaly', 'Njord', '{\"amount\": 2.5}'), \
                   ('object.anomaly', 'Heimdall', '{\"severity\": \"high\"}'); \
                 INSERT INTO agent_event (topic, publisher, payload) SELECT 'object.drift', 'Heimdall', '{\"severity\": \"low\"}' FROM generate_series(1, 40); \
                 INSERT INTO agent_event_delivery VALUES ('Odin', 1, 'done'), ('Odin', 2, 'done'); \
                 INSERT INTO agent_runtime VALUES ('Thor', now(), NULL, NULL), ('Odin', now() - interval '1 hour', NULL, NULL);",
            )
            .await;
        let read = |actor: &'static str, names: &'static [&'static str]| {
            let db = graph.db.clone();
            async move { records(&db, &lookup(actor, names), actor).await }
        };
        let thor = read("Thor", &[]).await;
        let named = read("Thor", &["vm-b"]).await;
        let missing = read("Thor", &["vm-z"]).await;
        let part = read("Thor", &["vm"]).await;
        let long_ago = EvidenceLookup { since: String::from("2020-01-01"), until: String::from("2020-01-31"), ..lookup("Thor", &[]) };
        let before = records(&graph.db, &long_ago, "Thor").await;
        let since_then = EvidenceLookup { since: String::from("2020-01-01"), ..lookup("Odin", &[]) };
        let partly = records(&graph.db, &since_then, "Odin").await;
        let odin = read("Odin", &[]).await;
        let heimdall = read("Heimdall", &[]).await;
        graph.remove().await;

        let text = thor.evidence(9_000);
        assert_eq!((thor.total, thor.agent), (Some(4), "Thor"), "{text}");
        assert!(text.contains("belong to 3 runs") && text.contains("planned 2, awaiting_approval 1"), "{text}");
        assert!(text.contains("- ops.a: 2 runs (3 events)") && text.contains("total=4 (complete)"), "{text}");
        assert!(!text.contains("someone") && !text.contains("2.5"), "no person and no record of another agent: {text}");
        assert_eq!(named.total, Some(1), "vm-b_osdisk is another resource: {:?}", named.lines);
        assert!(named.lines.iter().any(|l| l.starts_with("NOT counted") && l.contains("vm-b_osdisk 1")), "{:?}", named.lines);
        assert!(part.lines.iter().any(|l| l.starts_with("No record has the exact name vm")), "{:?}", part.lines);
        assert!(before.total.is_none() && before.before_records && before.lines[0].contains("UNKNOWN"), "{:?}", before.lines);
        assert!(partly.total == Some(0) && partly.lines[0].contains("not zero"), "{:?}", partly.lines);
        assert!(missing.lines[0].contains("NO record of Thor in this period names vm-z"), "{:?}", missing.lines);
        let text = heimdall.evidence(9_000);
        assert!(text.contains("- drift: 40 events") && text.contains("severity: low 40"), "{text}");
        assert!(text.contains("- anomaly: 1 events") && text.contains("severity: high 1"), "{text}");
        assert_eq!(text.matches("| anomaly").count(), 1, "40 newer events of another kind don't hide it: {text}");
        let text = odin.evidence(9_000);
        assert_eq!(odin.total, Some(0));
        assert!(text.contains("recorded nothing itself") && text.contains("received from other agents in this period, 2 events: action-run 2"), "{text}");
        assert!(text.contains("has NOT reported"), "{text}");
    }
}
