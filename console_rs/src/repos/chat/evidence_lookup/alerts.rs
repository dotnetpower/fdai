// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts that monitoring raised. An alert is no incident and no rule finding, so it has its own source.

use super::operations::brief;
use super::*;
use crate::domains::chat::question_labels::alert_category_names;
use crate::repos::operations::{open_works, OpenWorks};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const KIND: &str = "COALESCE(NULLIF(a.value->>'category', ''), a.value->>'alert_kind', '')";
const HANDLED: &str = "lower(COALESCE(a.value->>'state', '')) IN ('acknowledged', 'resolved')";
const TARGET: &str = "COALESCE(NULLIF(a.value->>'resource_ref', ''), a.value->>'resource', '')";
/// When the alert was seen last. The field is text, so another format counts as unknown.
const SEEN: &str = "(CASE WHEN a.value->>'detected_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN (a.value->>'detected_at')::timestamptz END)";
/// When the alert was seen first. One that was seen only once has no field for it.
const FIRST_SEEN: &str = "COALESCE(CASE WHEN a.value->>'first_detected_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN (a.value->>'first_detected_at')::timestamptz END, \
     CASE WHEN a.value->>'detected_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN (a.value->>'detected_at')::timestamptz END)";
/// The observers write who caused an event into the observation as `actor=…`.
const ACTOR: &str = "substring(a.value->>'observation' FROM '[[; ]actor=([^;\\]]+)')";

/// One act that breaks several mandatory controls is one alert, which names the others.
const ALSO: &str = "string_to_array(substring(a.value->>'observation' FROM 'also_controls=([a-z0-9,-]+)'), ',')";

pub(super) const KINDS_SQL: &str = "SELECT COALESCE(NULLIF(value->>'category', ''), value->>'alert_kind', '') \
     FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
     UNION SELECT 'fdai.mon.' || unnest(string_to_array(substring(value->>'observation' FROM 'also_controls=([a-z0-9,-]+)'), ',')) \
     FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' ORDER BY 1";

/// `id (Korean name / English name)`, as the screens show it.
pub(super) fn labelled_kind(kind: &str) -> String {
    match alert_category_names(kind) {
        (ko, en) if ko == kind && en == kind => kind.to_string(),
        (ko, en) if ko == en => format!("{kind} ({ko})"),
        (ko, en) => format!("{kind} ({ko} / {en})"),
    }
}

fn counted(rows: &[Vec<Option<String>>]) -> String {
    rows.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join("; ")
}

/// Open alerts pile up, so their number alone does not say whether anything happened today.
fn age_line(rows: &[Vec<Option<String>>]) -> Option<String> {
    let of = |age: &str| {
        let rows: Vec<Vec<Option<String>>> = rows.iter().filter(|r| cell_str(r, 0) == age).map(|r| r[1..].to_vec()).collect();
        (rows.iter().filter_map(|r| cell_i64(r, 1)).sum::<i64>(), counted(&rows))
    };
    let part = |(count, by_severity): (i64, String)| if count == 0 { String::from("0") } else { format!("{count} ({by_severity})") };
    let (new, again, old, unknown) = (of("new"), of("again"), of("old"), of("unknown"));
    if new.0 + again.0 + old.0 + unknown.0 == 0 {
        return None;
    }
    let mut line = format!(
        "Complete count of the open ones by age: first seen in the last 24 hours: {}; left from before: {}, of which {} were seen again in the last 24 hours and {} were not",
        part(new), again.0 + old.0, part(again), part(old)
    );
    if unknown.0 > 0 {
        line.push_str(&format!("; without a time: {}", unknown.0));
    }
    line.push_str(". Give both numbers whenever you give the number of open alerts");
    Some(line)
}

/// Pieces of work that are described one by one. The rest is counted.
const LISTED_WORKS: usize = 12;

/// The open alerts by the work that caused them, as the alert screen groups them. `asked` holds the keys
/// of the alerts that the question is about.
fn work_lines(read: &OpenWorks, asked: &HashSet<String>) -> Vec<String> {
    let of = |alert: usize, key: &str| read.alerts[alert][key].as_str().unwrap_or("");
    let mut works: Vec<(&Value, Vec<usize>)> = read
        .works
        .iter()
        .map(|work| {
            let alerts = work["alerts"].as_array().into_iter().flatten().filter_map(|n| usize::try_from(n.as_u64()?).ok());
            (work, alerts.filter(|&n| read.keys.get(n).is_some_and(|key| asked.contains(key))).collect::<Vec<usize>>())
        })
        .filter(|(_, alerts)| !alerts.is_empty())
        .collect();
    works.sort_by_key(|(_, alerts)| std::cmp::Reverse(alerts.len()));
    let first_of = |alerts: &[usize]| alerts.iter().filter(|&&n| read.alerts[n]["look_first"] == true).count();
    let all: usize = works.iter().map(|(_, alerts)| alerts.len()).sum();
    if all == 0 {
        return Vec::new();
    }
    let by = |who: &str| works.iter().filter(|(work, _)| work["by"] == who).count();
    let mut lines = vec![format!(
        "Open alerts by the work that caused them, the same groups as on the alert screen [Alerts](/operations/alert-quality): {all} alerts in {} groups, {} of them to look at first. By whom: {} groups of persons, {} of service accounts, {} of problems that the system found without an account. \
         What one account did without a pause of more than 2 hours is one piece of work. When the question asks for the alerts by work, answer with these groups in this order, and not with the counts by kind",
        works.len(), first_of(&works.iter().flat_map(|(_, alerts)| alerts.clone()).collect::<Vec<_>>()), by("person"), by("service"), by("system")
    )];
    if read.more {
        lines.push(String::from("More alerts are open than were read, so these groups are not complete"));
    }
    for (work, alerts) in works.iter().take(LISTED_WORKS) {
        let account = work["account"].as_str().unwrap_or("");
        let who = match work["by"].as_str() {
            Some("person") => format!("work of the person {account}"),
            Some("service") if work["account_named"] == true => format!("work of the service account {account}"),
            Some("service") => format!("work of a service account without a known name (ID starts with {account})"),
            _ => format!("no account recorded: {}", alert_category_names(work["category"].as_str().unwrap_or("")).0),
        };
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        alerts.iter().for_each(|&n| *kinds.entry(of(n, "category")).or_default() += 1);
        let mut kinds: Vec<(&str, usize)> = kinds.into_iter().collect();
        kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let mut named: Vec<String> = kinds.iter().take(4).map(|(kind, count)| format!("{} {count}", alert_category_names(kind).0)).collect();
        if kinds.len() > 4 {
            named.push(format!("{} other kinds {}", kinds.len() - 4, kinds[4..].iter().map(|(_, count)| count).sum::<usize>()));
        }
        let when = |n: usize| {
            let at = ["first_detected_at", "detected_at", "updated_at"].iter().map(|key| of(n, key)).find(|at| !at.is_empty());
            format_iso_utc_to_kst(at.unwrap_or(""))
        };
        let groups: BTreeSet<String> = alerts.iter().filter_map(|&n| group_of(of(n, "resource"))).collect();
        let places = match groups.len() {
            0 => String::from("in no resource group"),
            1..=3 => format!("resource groups: {}", groups.into_iter().collect::<Vec<_>>().join(", ")),
            many => format!("{many} resource groups"),
        };
        let first = first_of(alerts);
        lines.push(format!(
            "- {} alerts | {who} | {} to {} | {} | {places} | look first: {first}, ordinary: {}",
            alerts.len(), when(alerts[0]), when(alerts[alerts.len() - 1]), named.join("; "), alerts.len() - first
        ));
    }
    if works.len() > LISTED_WORKS {
        let rest: usize = works[LISTED_WORKS..].iter().map(|(_, alerts)| alerts.len()).sum();
        lines.push(format!("{} smaller groups with {rest} alerts together are not listed here. The alert screen shows them all", works.len() - LISTED_WORKS));
    }
    lines
}

fn group_of(id: &str) -> Option<String> {
    let parts: Vec<&str> = id.split('/').collect();
    let at = parts.iter().position(|part| ["resourcegroups", "resource-groups", "resource-group", "resourcegroup"].contains(&part.to_ascii_lowercase().as_str()))?;
    parts.get(at + 1).filter(|name| !name.is_empty()).map(|name| name.to_ascii_lowercase())
}

pub(super) async fn alerts(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let closed = lookup.states.iter().any(|s| s == "closed");
    let open = lookup.states.iter().any(|s| s == "open");
    let state = match (open, closed) {
        (true, false) => "open ",
        (false, true) => "closed ",
        _ => "",
    };
    let mut parts: Vec<String> = lookup.kinds.iter().map(|kind| format!("kind {}", labelled_kind(kind))).collect();
    parts.extend(lookup.names.iter().cloned());
    parts.extend(target_filter_text(lookup));
    if !lookup.actor.is_empty() {
        parts.push(format!("caused by {}", lookup.actor));
    }
    let scope = if parts.is_empty() { String::from("the whole estate") } else { parts.join(", ") };
    let mut result = LookupResult::new(lookup, format!("{state}monitoring alerts of {scope} | {}", period_text(lookup)));

    let mut condition = String::from("a.key LIKE 'runtime:operational-alert:%'");
    if open != closed {
        condition.push_str(&format!(" AND {}({HANDLED})", if open { "NOT " } else { "" }));
    }
    condition.push_str(&period_sql(lookup, SEEN));
    if !lookup.kinds.is_empty() {
        let kinds = sql_list(&lookup.kinds);
        condition.push_str(&format!(
            " AND (lower({KIND}) IN ({kinds}) OR EXISTS (SELECT 1 FROM unnest({ALSO}) c WHERE 'fdai.mon.' || c IN ({kinds})))"
        ));
    }
    condition.push_str(&target_filter(lookup, TARGET));
    if !lookup.actor.is_empty() {
        condition.push_str(&format!(" AND {ACTOR} ILIKE {}", quote_like_contains(&lookup.actor)));
    }
    if !lookup.names.is_empty() {
        let (names, note) = name_condition(db, lookup, &format!("state_kv a WHERE {condition}"), "a.value::text").await;
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        let none = !lookup.kinds.is_empty()
            // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
            && db.query_single_readonly(&format!("SELECT EXISTS (SELECT 1 FROM state_kv a WHERE {condition} AND {names})")).await
                .is_ok_and(|r| r.rows.first().is_some_and(|row| cell_str(row, 0).starts_with('f')));
        if none {
            // Each screen words a kind in its own way, so the name of the kind is no target.
            result.lines.push(format!(
                "No alert of this kind has the text {}. What follows is every alert of the kind. When that text is a name of the kind itself, these are the alerts that are meant. When it names a target, say that this target has none.",
                lookup.names.join(", ")
            ));
        } else {
            condition.push_str(&format!(" AND {names}"));
            result.lines.extend(note);
        }
    }
    let group = group_sql(TARGET);
    // The open ones come first: they are what a person still has to look at.
    // fdai-ignore: fdai.rust.sql-format-string reason=every inserted value is a quoted literal or constant text
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
    let sqls = [
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        format!("SELECT CASE WHEN {HANDLED} THEN 'closed' ELSE 'open' END || ', severity ' || COALESCE(NULLIF(a.value->>'severity', ''), 'not set'), count(*) \
                 FROM state_kv a WHERE {condition} GROUP BY 1 ORDER BY 2 DESC, 1"),
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        format!("SELECT {KIND}, count(*) FILTER (WHERE NOT ({HANDLED})), count(*) FILTER (WHERE {HANDLED}) \
                 FROM state_kv a WHERE {condition} GROUP BY 1 ORDER BY 2 DESC, 3 DESC, 1"),
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        format!("SELECT {ACTOR}, count(*) FROM state_kv a WHERE {condition} AND {ACTOR} IS NOT NULL GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 10"),
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        format!("SELECT COALESCE({group}, '(target in no resource group)'), count(*) FROM state_kv a WHERE {condition} GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 15"),
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        format!("SELECT COALESCE(a.value->>'id', ''), {KIND}, COALESCE(a.value->>'severity', ''), COALESCE(a.value->>'state', 'open'), {TARGET}, \
                 COALESCE(a.value->>'first_detected_at', ''), COALESCE(a.value->>'detected_at', ''), COALESCE(a.value->>'occurrences', ''), \
                 COALESCE(a.value->>'observation', ''), COALESCE(a.value->>'disposition_reason', ''), count(*) OVER () \
                 FROM state_kv a WHERE {condition} \
                 ORDER BY ({HANDLED}), CASE a.value->>'severity' WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, \
                 {SEEN} DESC NULLS LAST, 1 LIMIT {LISTED_ROWS}"),
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        format!("SELECT CASE WHEN {FIRST_SEEN} IS NULL THEN 'unknown' WHEN {FIRST_SEEN} >= now() - interval '24 hours' THEN 'new' \
                 WHEN {SEEN} >= now() - interval '24 hours' THEN 'again' ELSE 'old' END, COALESCE(NULLIF(a.value->>'severity', ''), 'not set'), count(*) \
                 FROM state_kv a WHERE {condition} AND NOT ({HANDLED}) GROUP BY 1, 2 ORDER BY 3 DESC, 1, 2"),
    ];
    let refs: Vec<&str> = sqls.iter().map(String::as_str).collect();
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
    let keys = format!("SELECT a.key FROM state_kv a WHERE {condition} AND NOT ({HANDLED})");
    let by_work = async {
        if lookup.group_by != "work" || closed && !open {
            return Vec::new();
        }
        // The same names as on the alert screen.
        let names = |ids: Vec<(String, String)>| async move { crate::directory_search::names_of(crate::trust_easy_auth_from_env(), &ids).await };
        let (works, asked) = tokio::join!(open_works(db, names), db.query_single_readonly(&keys));
        match (works, asked) {
            (Ok(works), Ok(asked)) => work_lines(&works, &asked.rows.iter().map(|row| cell_str(row, 0)).collect()),
            _ => vec![String::from("The groups by work could not be read now. Say so, and that the alert screen shows them: [Alerts](/operations/alert-quality)")],
        }
    };
    let (read, by_work) = tokio::join!(db.query_many_readonly(&refs), by_work);
    let Ok(read) = read else {
        return result.failed();
    };
    let rows = &read[4].rows;
    result.total = Some(rows_total(rows, 10));
    note_record_start(db, lookup, &mut result, "SELECT min(created_at) FROM audit_log", "FDAI").await;
    if result.before_records {
        return result;
    }
    if rows.is_empty() {
        result.lines.push(String::from("No alert matches. This is a measured zero, not proof that everything is safe."));
        return result;
    }
    result.lines.extend(by_work);
    // The model adds up parts wrongly, so the number that people ask for most is given as one.
    let sum = |column: usize| read[1].rows.iter().filter_map(|r| cell_i64(r, column)).sum::<i64>();
    // A lookup of one state read nothing of the other one, so no zero may stand for it.
    result.lines.push(match (open, closed) {
        (true, false) => format!("Complete count: {} open. Closed alerts were not counted", sum(1)),
        (false, true) => format!("Complete count: {} closed. Open alerts were not counted", sum(2)),
        _ => format!("Complete count by state: {} open, {} closed", sum(1), sum(2)),
    });
    let by_state = |n_open: i64, n_closed: i64| match (open, closed) {
        (true, false) => format!("{n_open} open"),
        (false, true) => format!("{n_closed} closed"),
        _ => format!("{n_open} open, {n_closed} closed"),
    };
    result.lines.push(format!("Complete count by state and severity: {}", counted(&read[0].rows)));
    let of_state = |state: &str| -> Vec<(String, i64)> {
        read[0].rows.iter().filter_map(|r| {
            let severity = cell_str(r, 0).strip_prefix(state)?.strip_prefix(", severity ")?.to_string();
            Some((severity, cell_i64(r, 1).unwrap_or(0)))
        }).collect()
    };
    let (open_ones, closed_ones) = (of_state("open"), of_state("closed"));
    result.totals.extend(severity_totals(("열림: ", "open: "), &open_ones));
    result.totals.extend(severity_totals(("닫힘: ", "closed: "), &closed_ones));
    if open == closed {
        let both: Vec<(String, i64)> = open_ones.into_iter().chain(closed_ones).collect();
        result.lines.extend(severity_totals(("", "Complete count by severity, open and closed together: "), &both).map(|(_, line)| line));
    }
    // A lookup of a period already says how old its alerts are.
    if period_sql(lookup, SEEN).is_empty() {
        result.lines.extend(age_line(&read[5].rows));
    }
    result.lines.push(format!(
        "Complete count by kind: {}",
        read[1].rows.iter().map(|r| format!("{}: {}", labelled_kind(&cell_str(r, 0)), by_state(cell_i64(r, 1).unwrap_or(0), cell_i64(r, 2).unwrap_or(0)))).collect::<Vec<_>>().join("; ")
    ));
    if !read[2].rows.is_empty() {
        result.lines.push(format!("Who caused them, where that is recorded (most first, at most 10): {}", counted(&read[2].rows)));
    }
    if !read[3].rows.is_empty() {
        result.lines.push(format!("By resource group (most first, at most 15): {}", counted(&read[3].rows)));
    }
    for r in rows {
        let target = cell_str(r, 4);
        let (first, last) = (cell_str(r, 5), cell_str(r, 6));
        let mut line = format!(
            "- {} | {} | severity {} | {} | {} | last seen {}",
            cell_str(r, 0), alert_category_names(&cell_str(r, 1)).0, cell_str(r, 2), cell_str(r, 3), short_target(&target), format_iso_utc_to_kst(&last)
        );
        if !first.is_empty() && first != last {
            line.push_str(&format!(" | first seen {}", format_iso_utc_to_kst(&first)));
        }
        if cell_str(r, 7).parse::<i64>().is_ok_and(|n| n > 1) {
            line.push_str(&format!(" | seen {} times", cell_str(r, 7)));
        }
        line.push_str(&format!(" | {}", brief(&cell_str(r, 8), 240)));
        if !cell_str(r, 9).is_empty() {
            line.push_str(&format!(" | closed because {}", brief(&cell_str(r, 9), 120)));
        }
        result.lines.push(line);
        for id in [&cell_str(r, 0), &cell_str(r, 1), target.rsplit('/').next().unwrap_or("")] {
            result.identifier(id);
        }
        if last > result.observed_at {
            result.observed_at = last;
        }
    }
    result.listed = rows.len();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_offered_with_the_name_that_the_screen_shows() {
        assert_eq!(labelled_kind("agent_issue"), "agent_issue (에이전트 문제 / Agent issue)");
        assert_eq!(labelled_kind("vendor_kind"), "vendor_kind");
    }

    /// What the operator reads on a screen has to be enough to find the record.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_alert_is_found_by_its_kind_and_an_audit_record_by_its_number() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_alerts", &["vm-a compute.vm"], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 CREATE TABLE agent_event (emitted_at timestamptz); \
                 CREATE TABLE audit_log (seq bigint, correlation_id text, actor text, action_kind text, mode text, \
                   entry jsonb, created_at timestamptz DEFAULT now()); \
                 CREATE TABLE operator_incident_projection (valid_to_seq bigint, has_canonical_incident boolean, canonical_opened_at text); \
                 INSERT INTO audit_log VALUES (145, 'signal-1', 'Huginn', 'agent.event', 'shadow', '{\"reason\":\"cpu 93\"}'), \
                   (146, 'signal-2', 'Var', 'hil.requested', 'shadow', '{\"size\":145}'); \
                 INSERT INTO state_kv (key, value) SELECT 'runtime:operational-alert:' || n, jsonb_build_object('id', 'ALT-' || n, \
                   'category', CASE WHEN n < 4 THEN 'mass_delete' ELSE 'agent_issue' END, 'severity', 'high', \
                   'state', CASE WHEN n = 3 THEN 'resolved' ELSE 'open' END, 'detected_at', '2026-12-01T00:00:0' || n || 'Z', \
                   'observation', 'deleted 9 [actor=person-' || (n % 2) || '; caller=x' || CASE WHEN n = 5 THEN '; also_controls=pq-02,al-08' ELSE '' END || ']', \
                   'resource', '/subscriptions/s/resourceGroups/rg-' || n || '/providers/x/y/vm-' || n) FROM generate_series(1, 5) n",
            )
            .await;
        let db = graph.db.clone();
        let ask = |source: &str, names: &[&str], kinds: &[&str], actor: &str| EvidenceLookup {
            source: source.to_string(),
            names: names.iter().map(|n| n.to_string()).collect(),
            kinds: kinds.iter().map(|n| n.to_string()).collect(),
            actor: actor.to_string(),
            ..EvidenceLookup::default()
        };
        let read = run_evidence_lookups(
            &db,
            &[ask("alert", &[], &["mass_delete"], ""), ask("alert", &["vm-5"], &[], ""), ask("alert", &["many deletions"], &["mass_delete"], ""), ask("alert", &[], &[], "person-0"),
                ask("audit", &["#145"], &[], ""), ask("audit", &["signal-1"], &[], ""), ask("audit", &["signal-2…"], &[], "")],
        )
        .await;
        assert_eq!(read.iter().map(|r| r.total).collect::<Vec<_>>(), [Some(3), Some(1), Some(3), Some(2), Some(1), Some(1), Some(1)], "{read:?}");
        assert!(read[0].lines.iter().any(|l| l.contains("2 open, 1 closed")), "{:?}", read[0].lines);
        assert!(read[0].lines.iter().any(|l| l == "Complete count by state: 2 open, 1 closed"), "{:?}", read[0].lines);
        assert!(read[0].lines.iter().any(|l| l.contains("person-1 2")), "{:?}", read[0].lines);
        assert!(read[0].lines.iter().any(|l| l.contains("rg-3 1")), "{:?}", read[0].lines);
        assert!(read[4].lines.iter().any(|l| l.contains("signal-1") && l.contains("cpu 93")), "{:?}", read[4].lines);
        let joined = run_evidence_lookups(&db, &[ask("alert", &[], &["fdai.mon.al-08"], "")]).await;
        assert_eq!(joined[0].total, Some(1), "{joined:?}");
        let by_work = |kinds: &[&str]| EvidenceLookup { group_by: String::from("work"), ..ask("alert", &[], kinds, "") };
        let works = run_evidence_lookups(&db, &[by_work(&[]), by_work(&["mass_delete"]), ask("alert", &[], &[], "")]).await;
        let of = |n: usize| works[n].lines.iter().filter(|l| l.starts_with("- ") && l.contains("work of")).cloned().collect::<Vec<_>>();
        assert!(works[0].lines.iter().any(|l| l.contains("4 alerts in 2 groups")), "{:?}", works[0].lines);
        assert!(of(0).len() == 2 && of(0).iter().all(|l| l.starts_with("- 2 alerts")) && of(0).iter().any(|l| l.contains("rg-1, rg-5")), "{:?}", of(0));
        assert!(of(1).len() == 2 && of(1).iter().all(|l| l.starts_with("- 1 alerts")), "only the asked kind counts: {:?}", of(1));
        assert!(of(2).is_empty(), "nobody asked for the work");
        let open_only = EvidenceLookup { states: vec![String::from("open")], ..ask("alert", &[], &["mass_delete"], "") };
        let open_only = &run_evidence_lookups(&db, &[open_only]).await[0].lines;
        assert!(open_only.iter().any(|l| l.starts_with("Complete count: 2 open.")), "{open_only:?}");
        assert!(!open_only.iter().any(|l| l.contains("0 closed")), "a state that was not read is no zero: {open_only:?}");
        graph
            .run(
                "INSERT INTO state_kv (key, value) SELECT 'runtime:operational-alert:age-' || n, jsonb_build_object('id', 'AGE-' || n, 'category', 'aged', \
                   'severity', CASE WHEN n < 3 THEN 'critical' ELSE 'low' END, 'state', CASE WHEN n = 5 THEN 'resolved' ELSE 'open' END, \
                   'first_detected_at', CASE WHEN n = 2 THEN '2026-12-01T00:00:00Z' ELSE '' END, \
                   'detected_at', CASE WHEN n = 4 THEN '' ELSE to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END) FROM generate_series(1, 5) n",
            )
            .await;
        let aged = &run_evidence_lookups(&db, &[EvidenceLookup { states: vec![String::from("open")], ..ask("alert", &[], &["aged"], "") }]).await[0].lines;
        let age = aged.iter().find(|l| l.starts_with("Complete count of the open ones by age")).expect("age");
        assert!(age.contains("first seen in the last 24 hours: 2 (critical 1; low 1); left from before: 1, of which 1 (critical 1) were seen again"), "{age}");
        assert!(age.contains("and 0 were not; without a time: 1."), "{age}");
        let kinds = db.query_single_readonly(KINDS_SQL).await.expect("kinds");
        assert_eq!(kinds.rows.iter().map(|r| cell_str(r, 0)).collect::<Vec<_>>(), ["aged", "agent_issue", "fdai.mon.al-08", "fdai.mon.pq-02", "mass_delete"]);
        drop(db);
        graph.remove().await;
    }
}
