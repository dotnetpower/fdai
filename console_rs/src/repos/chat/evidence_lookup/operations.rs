// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What FDAI and its operators did: incidents, approvals, decisions and discussions.

use super::*;
use crate::repos::overview::{
    hil_park_pending_predicate_sql, CURRENT_INCIDENT_PREDICATE_SQL, INCIDENT_STATE_SQL, REAL_INCIDENT_SQL,
};

/// First words of a text field.
pub(super) fn brief(raw: &str, cap: usize) -> String {
    let one_line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= cap {
        one_line
    } else {
        format!("{}…", one_line.chars().take(cap).collect::<String>())
    }
}

/// When an incident was opened. The column is text.
const OPENED_SQL: &str = "(CASE WHEN canonical_opened_at ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN canonical_opened_at::timestamptz END)";

/// The resource that an incident is about.
const INCIDENT_TARGET_SQL: &str = "COALESCE((SELECT max(COALESCE(h->'entry'->>'target_ref', h->'entry'->>'resource_ref', h->'entry'->>'resource_id')) \
     FROM jsonb_array_elements(CASE jsonb_typeof(history) WHEN 'array' THEN history ELSE '[]' END) h), '')";

/// The resource that an audit record is about.
const AUDIT_TARGET_SQL: &str = "COALESCE(entry->>'target_resource_ref', entry->>'resource_ref', entry->>'resource_id', '')";

/// "Open" on every screen means not resolved, whatever step the incident is at, so the sum is given
/// instead of leaving it to the model to add the states up.
fn open_and_ended(states: &[(String, i64)]) -> String {
    let (ended, open): (Vec<_>, Vec<_>) = states.iter().partition(|(state, _)| matches!(state.as_str(), "resolved" | "closed"));
    let sum = |rows: &[&(String, i64)]| rows.iter().map(|(_, n)| n).sum::<i64>();
    format!(
        "Open incidents (every state except resolved and closed, so also triaged or in progress): {}. Resolved or closed: {}.",
        sum(&open),
        sum(&ended)
    )
}

/// What is open now, next to a list that holds only what was opened in one period.
fn open_whenever(open: &[String]) -> String {
    format!(
        "OPEN RIGHT NOW: {}, whenever they were opened{}{}. This is the number for how many incidents are open. All other counts here are only about incidents that were opened in this period.",
        open.len(),
        if open.is_empty() { "" } else { ": " },
        open.iter().take(10).cloned().collect::<Vec<_>>().join("; "),
    )
}

pub(super) async fn incidents(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let named = !lookup.names.is_empty();
    let mut what = if named { format!("incident {}", lookup.names.join(", ")) } else { String::from("incidents") };
    if !lookup.states.is_empty() {
        what.push_str(&format!(" in state {}", lookup.states.join(", ")));
    }
    let of_targets = target_filter_text(lookup);
    if !of_targets.is_empty() {
        what.push_str(&format!(" about {}", of_targets.join(", ")));
    }
    let mut result = LookupResult::new(lookup, format!("{what} | {}", period_text(lookup)));
    let targets = target_filter(lookup, INCIDENT_TARGET_SQL);
    let list = sql_list(&lookup.names);
    let mut name_note = None;
    let by_number = format!(
        "(lower(canonical_incident_number) IN ({list}) OR lower(canonical_incident_id) IN ({list}) \
          OR lower(correlation_id) IN ({list}))"
    );
    let mut condition = if named {
        // The name may also be the resource that the incident is about.
        let from = format!("operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL}");
        let (names, note) = name_condition(db, lookup, &from, "search_document").await;
        name_note = note;
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
        format!("valid_to_seq IS NULL AND has_canonical_incident AND {REAL_INCIDENT_SQL} AND ({by_number} OR ({CURRENT_INCIDENT_PREDICATE_SQL} AND {names}))")
    } else {
        CURRENT_INCIDENT_PREDICATE_SQL.to_string()
    };
    let closed = lookup.states.iter().any(|s| s == "closed");
    let open = lookup.states.iter().any(|s| s == "open");
    if !named && closed != open {
        condition.push_str(&format!(
            " AND {INCIDENT_STATE_SQL} {} ('resolved', 'closed')",
            if closed { "IN" } else { "NOT IN" }
        ));
    }
    if !named {
        condition.push_str(&period_sql(lookup, OPENED_SQL));
        condition.push_str(&targets);
    }
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT canonical_incident_number, {INCIDENT_STATE_SQL}, COALESCE(projected_severity, ''), \
         COALESCE(projected_vertical, ''), COALESCE(canonical_opened_at, ''), correlation_id, history::text, \
         count(*) OVER (), ({CURRENT_INCIDENT_PREDICATE_SQL}) FROM operator_incident_projection \
         WHERE {condition} ORDER BY canonical_opened_at DESC NULLS LAST, 1 LIMIT 40"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let groups = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the text is constant
        "SELECT {INCIDENT_STATE_SQL}, COALESCE(NULLIF(projected_severity, ''), 'not set'), count(*) \
         FROM operator_incident_projection WHERE {condition} GROUP BY 1, 2 ORDER BY 3 DESC, 1, 2"
    );
    // Rule violations without a service impact are no incidents, but their numbers were given out once.
    let moved = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT count(*) FROM operator_incident_projection WHERE valid_to_seq IS NULL AND has_canonical_incident \
         AND {REAL_INCIDENT_SQL} AND NOT ({CURRENT_INCIDENT_PREDICATE_SQL}){}{targets}",
        period_sql(lookup, OPENED_SQL)
    );
    // "0 open" of the last day was read as "nothing is open", although older incidents still were.
    let open_now = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the text is constant
        "SELECT canonical_incident_number, COALESCE(NULLIF(projected_severity, ''), 'not set'), COALESCE(canonical_opened_at, '') \
         FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL} \
         AND {INCIDENT_STATE_SQL} NOT IN ('resolved', 'closed'){targets} ORDER BY 3 DESC, 1 LIMIT 1000"
    );
    let Ok(read) = db.query_many_readonly(&[&sql, &groups, &moved, &open_now]).await else {
        return result.failed();
    };
    let rows = &read[0].rows;
    result.total = Some(rows_total(rows, 7));
    let of_a_period = !named && !period_sql(lookup, OPENED_SQL).is_empty();
    result.listed = rows.len();
    if !named {
        note_record_start(db, lookup, &mut result, FIRST_RECORD_SQL, "FDAI").await;
        if result.before_records {
            return result;
        }
    }
    let moved = read[2].rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    if !named && moved > 0 {
        result.lines.push(format!(
            "Not counted here: {moved} earlier incidents of this period that were moved to rule findings, because they are rule violations without a service impact. Name this number when the question asks how many incidents there were."
        ));
    }
    if of_a_period {
        for row in read[3].rows.iter().take(10) {
            result.identifier(&cell_str(row, 0));
        }
        let open: Vec<String> =
            read[3].rows.iter().map(|r| format!("{} severity {} opened {}", cell_str(r, 0), cell_str(r, 1), format_iso_utc_to_kst(&cell_str(r, 2)))).collect();
        result.lines.push(open_whenever(&open));
    }
    if rows.is_empty() {
        result.lines.push(String::from(if named {
            "No incident has this number and no incident names this resource."
        } else {
            "No incident matches. This is a measured zero."
        }));
        return result;
    }
    // An incident that was found by its number needs no word about names.
    let numbered = rows.iter().any(|r| lookup.names.iter().any(|n| [0, 5].iter().any(|i| cell_str(r, *i).eq_ignore_ascii_case(n))));
    result.lines.extend(name_note.filter(|_| !numbered));
    // Of a period, "open: 0" stood next to the older ones that are open, and won.
    let of_this_period = if of_a_period { "Of those that were opened in this period: " } else { "" };
    result.lines.push(of_this_period.to_string() + &open_and_ended(&read[1].rows.iter().map(|r| (cell_str(r, 0), cell_i64(r, 2).unwrap_or(0))).collect::<Vec<_>>()));
    result.lines.push(format!(
        "Complete count by state and severity: {}",
        read[1].rows.iter().map(|r| format!("{} {} {}", cell_str(r, 0), cell_str(r, 1), cell_i64(r, 2).unwrap_or(0))).collect::<Vec<_>>().join("; ")
    ));
    let detailed = rows.len() <= 2;
    for r in rows {
        let history: Vec<Value> = serde_json::from_str(&cell_str(r, 6)).unwrap_or_default();
        let title = history
            .iter()
            .find_map(|h| h.pointer("/entry/title").and_then(Value::as_str).filter(|t| !t.is_empty()))
            .unwrap_or("no title recorded");
        let real = cell_str(r, 8).starts_with('t');
        result.lines.push(format!(
            "- {} | state {} | severity {} | area {} | opened {} | {}{}",
            cell_str(r, 0), cell_str(r, 1), cell_str(r, 2), cell_str(r, 3),
            format_iso_utc_to_kst(&cell_str(r, 4)), brief(title, 160),
            if real { "" } else { " | NOT counted as an incident now: it was reclassified as a rule finding" }
        ));
        for x in [cell_str(r, 0), cell_str(r, 5)] {
            result.identifier(&x);
        }
        let last = history.iter().filter_map(|h| h.get("created_at").and_then(Value::as_str)).max().unwrap_or("");
        if last > result.observed_at.as_str() {
            result.observed_at = last.to_string();
        }
        if !detailed {
            continue;
        }
        result.lines.push(format!("  Timeline ({} records):", history.len()));
        for h in history.iter().take(30) {
            let text = |key: &str| h.pointer(&format!("/entry/{key}")).and_then(Value::as_str).unwrap_or("");
            let mut parts: Vec<String> = Vec::new();
            for key in ["title", "summary", "reason", "outcome", "rule_id", "cause", "root_cause", "resource_ref"] {
                let value = text(key);
                if !value.is_empty() && !parts.iter().any(|p| p.ends_with(value)) {
                    parts.push(format!("{key}={}", brief(value, 240)));
                }
                if matches!(key, "rule_id" | "resource_ref") {
                    result.identifier(value);
                }
            }
            result.lines.push(format!(
                "    {} | {} | {} | {}",
                format_iso_utc_to_kst(h.get("created_at").and_then(Value::as_str).unwrap_or("")),
                h.get("actor").and_then(Value::as_str).unwrap_or("actor not recorded"),
                h.get("action_kind").and_then(Value::as_str).unwrap_or(""),
                parts.join("; ")
            ));
        }
        if history.len() > 30 {
            result.lines.push(format!("    ({} later records are not listed)", history.len() - 30));
        }
        if !history.iter().any(|h| h.pointer("/entry/root_cause").or(h.pointer("/entry/cause")).is_some()) {
            result.lines.push(String::from("  No confirmed cause is recorded for this incident. Say so."));
        } else {
            result.cause_recorded = true;
        }
        let similar = format!(
            // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
            "SELECT canonical_incident_number, {INCIDENT_STATE_SQL}, COALESCE(canonical_opened_at, ''), \
             COALESCE((SELECT h->'entry'->>'outcome' FROM jsonb_array_elements(history) h \
                       WHERE COALESCE(h->'entry'->>'outcome', '') <> '' ORDER BY h->>'created_at' DESC LIMIT 1), ''), \
             similarity(search_document, (SELECT search_document FROM operator_incident_projection \
                WHERE valid_to_seq IS NULL AND correlation_id = {id} LIMIT 1)) \
             FROM operator_incident_projection WHERE valid_to_seq IS NULL AND has_canonical_incident \
             AND {REAL_INCIDENT_SQL} AND correlation_id <> {id} ORDER BY 5 DESC NULLS LAST, 1 LIMIT 3",
            id = pg_quote_literal(&cell_str(r, 5))
        );
        if let Ok(read) = db.query_single_readonly(&similar).await {
            let near: Vec<String> = read
                .rows
                .iter()
                .filter(|r| cell_str(r, 4).parse::<f64>().is_ok_and(|s| s >= 0.5))
                .map(|r| {
                    let outcome = cell_str(r, 3);
                    format!("{} ({}, opened {}, outcome {})", cell_str(r, 0), cell_str(r, 1),
                        format_iso_utc_to_kst(&cell_str(r, 2)), if outcome.is_empty() { "not recorded" } else { &outcome })
                })
                .collect();
            for r in &read.rows {
                result.identifier(&cell_str(r, 0));
            }
            result.lines.push(if near.is_empty() {
                String::from("  No similar earlier incident is recorded.")
            } else {
                format!("  Incidents with similar text (not proof of the same cause): {}", near.join("; "))
            });
        }
    }
    result
}

/// What became of a change that a person asked for, in words that claim no more than the records.
fn fate(status: &str, decision: &str, decided_by: &str, run: &str) -> String {
    let known = match run {
        "" => "",
        "planned" => "FDAI checks the change and its dry run before anybody has to decide. Nothing was changed yet",
        "awaiting_approval" => "checked with a dry run, and waits for a person to approve it. Nothing was changed yet",
        "recommended" => "left as a recommendation for a person to carry out, because this edition has no approvals or FDAI cannot make this change itself. Nothing was changed",
        "held" | "queued" if status == "pending" => "waits, because a check before the approval is not done yet. Nothing was changed yet",
        "held" | "queued" => "approved, and waits for its turn. Nothing was changed yet",
        "executing" => "Azure works on it now",
        "executed" => "carried out, and FDAI still checks the effect",
        "succeeded" => "done, and FDAI saw the effect",
        // The reason says what is open. The change itself can be seen while nothing measures the health.
        "unverified" => "carried out, but not everything could be checked afterwards",
        "recorded" => "approved, but only recorded. Nothing was changed, because the action type is in shadow mode or no executor is connected",
        "rejected" => "rejected. Nothing was changed",
        "expired" => "expired. Nothing was changed",
        "superseded" => "withdrawn. Nothing was changed",
        "rolling_back" => "FDAI is undoing it now",
        "rolled_back" => "undone. The resource has its earlier value again",
        "failed" => "failed",
        other => return format!("state {other}"),
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let who = if decided_by.is_empty() { "a person" } else { decided_by };
    match (status, decision) {
        ("pending", "") => String::from("registered, and waits for another person to approve it. Nothing was changed yet"),
        (_, "approve" | "approved") => format!("approved by {who}. No result is recorded yet"),
        (_, "") => format!("closed as {status}. No run is recorded"),
        _ => format!("{decision} by {who}. Nothing was changed"),
    }
}

/// What a code means for a person, and what they can do. The code alone says nothing to them.
fn reason_in_words(code: &str) -> Option<&'static str> {
    Some(match code {
        "undo_not_tested" => "FDAI has never undone this kind of change, so it has to test the undo once. \
            For that, a resource that may be used for the test needs the tag fdai-drill=allowed (for an app, its cluster). \
            FDAI then puts the test on the list of approval requests, and a person approves it. FDAI checks the result of the test itself, and then this request goes on by itself",
        "another_change_works_on_it" => "another change works on the same resource. The request goes on when that has ended",
        "a_change_that_went_wrong_is_not_handled_yet" => "an earlier change of the same kind went wrong, and FDAI has not yet returned this action to observe only. \
            This change does not start before that. When nothing changes within 30 minutes, a person opens Automation review (자동화 적용 심사) \
            and presses Try again (다시 시도) at the events that could not be processed. FDAI then returns the action, and this change ends without starting",
        "the_action_type_went_back_to_shadow_mode" => "the action only observes again, so the change did not start",
        "executor_not_available" => "the service that carries out changes cannot be reached. The request goes on when it can",
        "the_executor_needs_an_update" => "the service that carries out changes is older than the rest of FDAI and needs an update",
        "installation_not_activated" => "FDAI is not activated here, so it carries out no change",
        "nothing_measured_the_health_after_the_change" => "FDAI saw in Azure that the change is complete. \
            Only the health of the resource after it is not known, because nothing measures it. Say both",
        _ => return None,
    })
}

/// A change as the approval screen calls it, in both languages. The code stays out of the answer.
fn change_name(action: &str) -> String {
    match crate::domains::chat::action_name(action) {
        (ko, en) if ko != en => format!("{ko} ({en})"),
        _ if action.is_empty() => String::from("a change without a name"),
        _ => crate::repos::evidence::humanize_remediation_action_ko(action),
    }
}

fn rule_in_words(rule: &str) -> String {
    if rule.is_empty() { String::from("no rule recorded") } else { crate::repos::evidence::humanize_rule_id_ko(rule) }
}

/// Who owns each agent. A record with the empty account of a new installation is no owner.
fn owner_lines(handover: &Value) -> Vec<String> {
    let Some(agents) = handover["map"]["agents"].as_array().filter(|a| !a.is_empty()) else {
        return vec![String::from("Who owns the agents could not be read. This does not mean that nobody does.")];
    };
    let (mut owned, mut nobody, mut none_needed) = (Vec::new(), Vec::new(), Vec::new());
    for agent in agents {
        let name = agent["name"].as_str().unwrap_or("");
        let people: Vec<String> = agent["stewards"].as_array().map_or(&[][..], Vec::as_slice).iter()
            .filter_map(|s| {
                let who = s["display_name"].as_str().or_else(|| s["id"].as_str()).unwrap_or("");
                let empty = who.is_empty() || who.chars().all(|c| c == '0' || c == '-');
                (!empty).then(|| format!("{who}{}", if s["duty"] == "backup" { " (backup)" } else { "" }))
            })
            .collect();
        if !people.is_empty() {
            owned.push(format!("{name}: {}", people.join(", ")));
        } else if agent["autonomous"] == true {
            none_needed.push(name);
        } else {
            nobody.push(name);
        }
    }
    let list = |of: &[&str]| if of.is_empty() { String::from("none") } else { of.join(", ") };
    vec![
        format!("Agents with an owner ({}): {}", owned.len(), if owned.is_empty() { String::from("none") } else { owned.join("; ") }),
        format!("Agents WITHOUT an owner ({}): {}", nobody.len(), list(&nobody)),
        format!("Agents that need no owner ({}): {}", none_needed.len(), list(&none_needed)),
        String::from("Owners are set on the screen of people and access (사용자와 권한), under the owners of the agents."),
    ]
}

pub(super) async fn approvals(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let of_targets = target_filter_text(lookup);
    let mut result = LookupResult::new(lookup, format!("approval requests{} | {}",
        if of_targets.is_empty() { String::new() } else { format!(" for {}", of_targets.join(", ")) }, period_text(lookup)));
    let mut filter = period_sql(lookup, "updated_at");
    filter.push_str(&target_filter(lookup, "COALESCE(value->'action'->>'target_resource_ref', '')"));
    // People also call a change by a name of their own, and no record has that name.
    let (any_name, mut named) = (filter.clone(), String::from("TRUE"));
    if !lookup.names.is_empty() {
        // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every inserted value is a quoted literal, a number or constant text
        let from = format!("state_kv WHERE (key LIKE 'hil\\_park:%' OR key LIKE 'console\\_v1:operations:hil\\_decision:%'){filter}");
        let (names, note) = name_condition(db, lookup, &from, "value::text").await;
        filter.push_str(&format!(" AND {names}"));
        named = names;
        result.lines.extend(note);
    }
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let pending = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT COALESCE(value->>'action_type', ''), COALESCE(value->>'rule_id', ''), COALESCE(value->>'severity', ''), \
         COALESCE(value->'action'->>'target_resource_ref', ''), COALESCE(value->>'submitter_oid', ''), \
         COALESCE(value->'approval_context'->>'expires_at', ''), COALESCE(value->'action'->>'mode', ''), \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), COALESCE(value->>'approval_id', ''), \
         count(*) OVER (), COALESCE(value->'approval_context'->>'summary', '') FROM state_kv kv WHERE {}{filter} \
         ORDER BY CASE value->>'severity' WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, 1, updated_at DESC LIMIT 60",
        hil_park_pending_predicate_sql!()
    );
    let all_waiting = format!("SELECT count(*) FROM state_kv kv WHERE {}", hil_park_pending_predicate_sql!());
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let decided = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT key, COALESCE(value->>'decision', value->>'status', ''), \
         COALESCE(value->>'actor', value->>'decided_by', value->>'approver', ''), COALESCE(value->>'reason', value->>'justification', ''), \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), COALESCE(value->>'action_type', ''), \
         COALESCE(value->'action'->>'target_resource_ref', ''), count(*) OVER () FROM state_kv \
         WHERE (key LIKE 'console\\_v1:operations:hil\\_decision:%' \
                OR (key LIKE 'hil\\_park:%' AND value->>'status' <> 'pending')){filter} ORDER BY updated_at DESC LIMIT 20"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let asked = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT COALESCE(NULLIF(park.value->>'parked_at', ''), to_char(park.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), COALESCE(park.value->>'action_type', ''), \
         COALESCE(park.value->'action'->>'target_resource_ref', ''), COALESCE(park.value->>'submitter_oid', ''), \
         COALESCE(park.value->>'status', ''), COALESCE(said.value->>'decision', ''), COALESCE(said.value->>'actor', ''), \
         COALESCE(run.value->>'state', ''), COALESCE(CASE WHEN run.value->>'state' = 'held' THEN run.value->>'hold_reason' ELSE run.value->>'reason' END, ''), \
         COALESCE(to_char(run.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
         COALESCE(to_char(said.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
         COALESCE(said.value->>'own_request', ''), park.named \
         FROM (SELECT key, value, updated_at, {named} AS named FROM state_kv WHERE key LIKE 'hil\\_park:%' \
                 AND value->'approval_context'->>'origin' = 'incident-action-launchpad'{any_name} \
               ORDER BY 4 DESC, updated_at DESC LIMIT 5) park \
         LEFT JOIN state_kv said ON said.key = 'console_v1:operations:hil_decision:' || (park.value->>'approval_id') \
         LEFT JOIN LATERAL (SELECT value, updated_at FROM agent_state WHERE agent = 'Thor' AND key LIKE 'run:%' \
               AND value->>'correlation_id' = park.value->>'correlation_id' ORDER BY updated_at DESC LIMIT 1) run ON TRUE \
         ORDER BY park.updated_at DESC"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let outcomes = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT COALESCE(value->>'decision', value->>'status', 'not recorded'), count(*) FROM state_kv \
         WHERE (key LIKE 'console\\_v1:operations:hil\\_decision:%' \
                OR (key LIKE 'hil\\_park:%' AND value->>'status' <> 'pending')){filter} GROUP BY 1 ORDER BY 2 DESC, 1"
    );
    let lined_up = crate::repos::operations::lined_up_sql();
    let Ok(read) = db.query_many_readonly(&[&pending, &decided, &all_waiting, &asked, &outcomes, &lined_up]).await else {
        return result.failed();
    };
    let waiting = &read[0].rows;
    result.total = Some(rows_total(waiting, 9));
    result.listed = waiting.len();
    if rows_total(&read[1].rows, 7) == 0 {
        note_record_start(db, lookup, &mut result, FIRST_RECORD_SQL, "FDAI").await;
        if result.before_records {
            return result;
        }
    }
    result.lines.push(if lookup.names.is_empty() && of_targets.is_empty() {
        format!("Waiting for a person now: {}", rows_total(waiting, 9))
    } else {
        format!(
            "Requests for {}: {} waiting now. All requests together: {} waiting now.",
            lookup.names.iter().chain(&of_targets).cloned().collect::<Vec<_>>().join(", "), rows_total(waiting, 9), read[2].rows.first().map_or_else(String::new, |r| cell_str(r, 0))
        )
    });
    let lined_up = rows_total(&read[5].rows, 0);
    if lined_up > 0 {
        result.lines.push(format!(
            "Besides these, {lined_up} more changes of all kinds wait in line, and nobody has been asked about them yet, because FDAI keeps only 20 questions \
             open at once. The screens call the first number 승인 대기 (Waits for approval) and this one 요청 순서 대기 (Not asked yet). Give both numbers \
             with these names when the question is how many wait."
        ));
    }
    for (i, r) in waiting.iter().enumerate() {
        let target = cell_str(r, 3);
        result.lines.push(format!(
            "  {}. {}{} | reason: {} | severity {} | {} | proposed by {} | mode {} | expires {} KST",
            i + 1, change_name(&cell_str(r, 0)),
            match cell_str(r, 10) { x if x.is_empty() => x, x => format!(" | what changes: {}", brief(&x, 240)) },
            rule_in_words(&cell_str(r, 1)), cell_str(r, 2), short_target(&target), cell_str(r, 4),
            cell_str(r, 6), format_iso_utc_to_kst(&cell_str(r, 5)).trim_end_matches(" KST")
        ));
        for x in [&cell_str(r, 0), &cell_str(r, 1), &cell_str(r, 8), target.rsplit('/').next().unwrap_or("")] {
            result.identifier(x);
        }
        let at = cell_str(r, 7);
        if at > result.observed_at {
            result.observed_at = at;
        }
    }
    let mut asked: Vec<_> = read[3].rows.iter().collect();
    if asked.iter().any(|r| cell_str(r, 12).starts_with('t')) {
        asked.retain(|r| cell_str(r, 12).starts_with('t'));
    } else if !asked.is_empty() {
        result.lines.push(format!("No request has the name {}. The question may mean one of these, so answer about the one that fits:", lookup.names.join(", ")));
    }
    if !asked.is_empty() {
        result.lines.push(String::from("Changes that a person asked for in the chat or from an incident, newest first, each with what became of it:"));
    }
    for r in asked {
        let target = cell_str(r, 2);
        let run_at = cell_str(r, 9);
        result.lines.push(format!(
            "  - asked {} | {} | {} | by {}{} | {}{}{}",
            format_iso_utc_to_kst(&cell_str(r, 0)), change_name(&cell_str(r, 1)), short_target(&target), cell_str(r, 3),
            match cell_str(r, 10) { x if x.is_empty() => x, x => format!(
                " | decision {} by {}{} at {}", cell_str(r, 5), cell_str(r, 6),
                if cell_str(r, 11) == "true" { ", the same person who asked" } else { "" }, format_iso_utc_to_kst(&x)
            ) },
            fate(&cell_str(r, 4), &cell_str(r, 5), &cell_str(r, 6), &cell_str(r, 7)),
            match cell_str(r, 8) { x if x.is_empty() => x, x => format!(" | reason {}", reason_in_words(&x).map_or_else(|| brief(&x, 160), String::from)) },
            if run_at.is_empty() { run_at } else { format!(" | since {}", format_iso_utc_to_kst(&run_at)) }
        ));
        for x in [&cell_str(r, 1), target.rsplit('/').next().unwrap_or("")] {
            result.identifier(x);
        }
    }
    let done = &read[1].rows;
    result.lines.push(format!(
        "Earlier requests that no longer wait: {}{}{}",
        rows_total(done, 7),
        if read[4].rows.is_empty() { String::new() } else {
            format!(" (complete count by outcome: {})", read[4].rows.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join(", "))
        },
        if rows_total(done, 7) > 20 { ". The newest 20:" } else { "" }
    ));
    for r in done {
        let who = cell_str(r, 2);
        result.lines.push(format!(
            "  - {} | {} | {} | by {} | {}{}",
            format_iso_utc_to_kst(&cell_str(r, 4)), cell_str(r, 1), change_name(&cell_str(r, 5)),
            if who.is_empty() { "no person recorded" } else { &who }, short_target(&cell_str(r, 6)),
            match cell_str(r, 3) { x if x.is_empty() => x, x => format!(" | reason {}", brief(&x, 160)) }
        ));
        result.identifier(&cell_str(r, 5));
    }
    result
}

pub(super) async fn audit(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut lookup = lookup.clone();
    if lookup.last_minutes == 0 && lookup.since.is_empty() && lookup.names.is_empty() {
        lookup.last_minutes = 24 * 60;
    }
    let lookup = &lookup;
    let mut result = LookupResult::new(
        lookup,
        format!("what FDAI did{}{} | {}", if lookup.actor.is_empty() { String::new() } else { format!(", actor {}", lookup.actor) },
            target_filter_text(lookup).iter().map(|t| format!(", about {t}")).collect::<String>(), period_text(lookup)),
    );
    // The screens name one record as `#145711` and one course of events by its trace number.
    // A screen cuts a long trace number and ends it with `…`.
    let cut: String = lookup.names.iter().filter_map(|n| n.strip_suffix('…').or_else(|| n.strip_suffix("...")))
        .filter(|n| n.chars().count() >= 8)
        .map(|n| format!(" OR starts_with(lower(correlation_id), lower({}))", pg_quote_literal(n)))
        .collect();
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=values are parsed numbers and quoted literals
    let exact = format!(
        "(seq IN ({}) OR lower(correlation_id) IN ({list}) OR lower(entry->>'correlation_id') IN ({list}){cut})",
        lookup.names.iter().filter_map(|n| n.trim_start_matches('#').parse::<i64>().ok()).chain([-1]).map(|n| n.to_string()).collect::<Vec<_>>().join(", "),
        list = sql_list(&lookup.names),
    );
    // fdai-ignore: fdai.rust.sql-format-string reason=values are numbers and quoted literals
    let is_exact = !lookup.names.is_empty()
        // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=values are parsed numbers and quoted literals
        && db.query_single_readonly(&format!("SELECT EXISTS (SELECT 1 FROM audit_log WHERE {exact})")).await
            .is_ok_and(|r| r.rows.first().is_some_and(|row| cell_str(row, 0).starts_with('t')));
    // Rule evaluations and measurements run all day and are no acts.
    let mut condition = format!(
        "action_kind NOT LIKE 'measurement.%' AND action_kind NOT LIKE 'control\\_loop.%' AND action_kind <> 'agent.event'{}",
        period_sql(lookup, "created_at")
    );
    if is_exact {
        condition = exact;
    } else if !lookup.actor.is_empty() {
        condition.push_str(&format!(
            " AND regexp_replace(lower(actor), '^.*\\.', '') = regexp_replace(lower({}), '^.*\\.', '')",
            pg_quote_literal(&lookup.actor)
        ));
    }
    if !is_exact {
        condition.push_str(&target_filter(lookup, AUDIT_TARGET_SQL));
    }
    if !lookup.names.is_empty() && !is_exact {
        let from = format!("audit_log WHERE {condition}");
        let (names, note) = name_condition(db, lookup, &from, "concat_ws(' ', correlation_id, entry::text)").await;
        condition.push_str(&format!(" AND {names}"));
        result.lines.extend(note);
    }
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let groups = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT regexp_replace(actor, '^fdai\\.pantheon\\.', ''), action_kind, mode, count(*), \
         to_char(max(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), sum(count(*)) OVER ()::bigint, count(*) OVER () \
         FROM audit_log WHERE {condition} GROUP BY 1, 2, 3 ORDER BY 4 DESC, 1, 2 LIMIT 60"
    );
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
    let rows = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), actor, action_kind, mode, \
         COALESCE(entry->>'title', entry->>'summary', entry->>'reason', ''), \
         COALESCE(entry->>'target_resource_ref', entry->>'resource_ref', entry->>'resource_id', ''), \
         COALESCE(entry->>'rule_id', ''), seq, COALESCE(correlation_id, entry->>'correlation_id', ''), \
         left((entry - '{{actor,action_kind,mode,event_id,correlation_id,idempotency_key,entry_hash,prev_hash,payload_digest}}'::text[])::text, 1200) \
         FROM audit_log WHERE {condition} ORDER BY created_at DESC, seq DESC LIMIT 30"
    );
    let Ok(read) = db.query_many_readonly(&[&groups, &rows]).await else {
        return result.failed();
    };
    result.total = Some(rows_total(&read[0].rows, 5));
    result.listed = read[1].rows.len();
    // The agents began to record later than the rest of FDAI.
    let (first, record) = match agent_named(&lookup.actor) {
        Some(agent) => (
            // fdai-ignore: fdai.rust.sql-format-string reason=the name is one of the fixed agent names
            format!(
                "SELECT least((SELECT min(emitted_at) FROM agent_event), (SELECT min(created_at) FROM audit_log \
                 WHERE regexp_replace(lower(actor), '^.*\\.', '') = {}))",
                pg_quote_literal(&agent.to_ascii_lowercase())
            ),
            agent,
        ),
        None => (FIRST_RECORD_SQL.to_string(), "FDAI"),
    };
    note_record_start(db, lookup, &mut result, &first, record).await;
    if result.before_records {
        return result;
    }
    result.lines.push(String::from("Mode shadow means that FDAI only recorded what it would do and changed nothing."));
    for r in &read[0].rows {
        result.lines.push(format!("  {} | {} | mode {} | {} times | last {}", cell_str(r, 0), cell_str(r, 1), cell_str(r, 2),
            cell_i64(r, 3).unwrap_or(0), format_iso_utc_to_kst(&cell_str(r, 4))));
        result.identifier(&cell_str(r, 0));
        result.identifier(&cell_str(r, 1));
    }
    let kinds = rows_total(&read[0].rows, 6);
    if kinds > 60 {
        result.lines.push(format!("{} further kinds of records are not listed here. Say so when all of them are asked for.", kinds - 60));
    }
    result.lines.push(String::from("Newest records:"));
    for r in &read[1].rows {
        let target = cell_str(r, 5);
        result.lines.push(format!("  - #{} | {} | {} | {} | {} | {} | {}", cell_str(r, 7), format_iso_utc_to_kst(&cell_str(r, 0)), cell_str(r, 1), cell_str(r, 2),
            cell_str(r, 6), short_target(&target), brief(&cell_str(r, 4), 180)));
        if is_exact && read[1].rows.len() <= 5 {
            result.lines.push(format!("    trace number {} | everything recorded: {}", cell_str(r, 8), cell_str(r, 9)));
        }
        for x in [&cell_str(r, 6), &cell_str(r, 7), &cell_str(r, 8), target.rsplit('/').next().unwrap_or("")] {
            result.identifier(x);
        }
    }
    result.observed_at = read[1].rows.first().map(|r| cell_str(r, 0)).unwrap_or_default();
    result
}

pub(super) async fn deliberations(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut result = LookupResult::new(lookup, format!("discussions between the agents{} | {}", if lookup.actor.is_empty() { String::new() } else { format!(" with {}", lookup.actor) }, period_text(lookup)));
    let mut condition = format!("true{}", period_sql(lookup, "s.created_at"));
    let words: Vec<&String> = lookup.names.iter().chain((!lookup.text.is_empty()).then_some(&lookup.text)).collect();
    if !words.is_empty() {
        condition.push_str(&format!(
            " AND ({})",
            words.iter().map(|w| format!("concat_ws(' ', s.id, s.title_ko, s.title_en, s.summary_ko, s.summary_en, s.scope_ref) ILIKE {}", quote_like_contains(w))).collect::<Vec<_>>().join(" OR ")
        ));
    }
    if !lookup.actor.is_empty() {
        condition.push_str(&format!(" AND s.participants::text ILIKE {}", quote_like_contains(&lookup.actor)));
    }
    let sessions = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT s.id, s.title_ko, s.summary_ko, s.status, s.consensus_state, s.participants::text, s.category, \
         to_char(s.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), count(*) OVER () \
         FROM agent_deliberation_session s WHERE {condition} ORDER BY s.created_at DESC LIMIT 15"
    );
    let conclusions = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT s.consensus_state, count(*), to_char((SELECT min(created_at) FROM agent_deliberation_session) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM agent_deliberation_session s WHERE {condition} GROUP BY 1 ORDER BY 2 DESC, 1"
    );
    let Ok(mut both) = db.query_many_readonly(&[&sessions, &conclusions]).await else {
        return result.failed();
    };
    let (Some(conclusions), Some(read)) = (both.pop(), both.pop()) else {
        return result.failed();
    };
    result.total = Some(rows_total(&read.rows, 8));
    result.listed = read.rows.len();
    note_record_start(db, lookup, &mut result, "SELECT min(created_at) FROM agent_deliberation_session", "discussions between the agents").await;
    if result.before_records {
        return result;
    }
    if read.rows.is_empty() && !words.is_empty() {
        // The searched words may not be in a title. The newest sessions are then the honest answer.
        let wide = EvidenceLookup { names: Vec::new(), text: String::new(), ..lookup.clone() };
        let mut all = Box::pin(deliberations(db, &wide)).await;
        all.lines.insert(0, String::from("No discussion contains the searched words. These are the newest ones:"));
        return all;
    }
    if let Some(first) = conclusions.rows.first() {
        result.lines.push(format!(
            "Complete count of discussions by conclusion: {}. The first recorded discussion is from {}: nothing is known about earlier ones.",
            conclusions.rows.iter().map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect::<Vec<_>>().join(", "),
            format_iso_utc_to_kst(&cell_str(first, 2))
        ));
    }
    for r in &read.rows {
        let people: Vec<String> = serde_json::from_str(&cell_str(r, 5)).unwrap_or_default();
        result.lines.push(format!("- {} | {} | {} | status {} | conclusion {} | participants {} | {}", cell_str(r, 0),
            format_iso_utc_to_kst(&cell_str(r, 7)), brief(&cell_str(r, 1), 140), cell_str(r, 3), cell_str(r, 4), people.join(", "), brief(&cell_str(r, 2), 300)));
        result.identifier(&cell_str(r, 0));
        for p in &people {
            result.identifier(p);
        }
    }
    let newest: Vec<String> = read.rows.iter().take(2).map(|r| pg_quote_literal(&cell_str(r, 0))).collect();
    result.observed_at = read.rows.first().map(|r| cell_str(r, 7)).unwrap_or_default();
    if !newest.is_empty() {
        let turns = format!(
            // fdai-ignore: fdai.rust.sql-format-string reason=the ids come from the table and are quoted
            "SELECT session_id, turn_index, speaker_agent, turn_kind, body_ko FROM agent_deliberation_turn \
             WHERE session_id IN ({}) ORDER BY session_id, turn_index LIMIT 24",
            newest.join(", ")
        );
        if let Ok(read) = db.query_single_readonly(&turns).await {
            result.lines.push(String::from("Turns of the newest two (who said what):"));
            for r in &read.rows {
                result.lines.push(format!("  - {} #{} {} ({}): {}", cell_str(r, 0), cell_str(r, 1), cell_str(r, 2), cell_str(r, 3), brief(&cell_str(r, 4), 260)));
            }
        }
    }
    result
}

pub(super) async fn agents(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut result = LookupResult::new(lookup, "state of the FDAI agents");
    let of_runtime = db.query_single_readonly(
            "SELECT agent, to_char(last_seen_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             COALESCE(to_char(last_event_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), events_handled, \
             COALESCE(last_error, ''), COALESCE(to_char(last_error_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
             last_seen_at > now() - interval '10 minutes' FROM agent_runtime ORDER BY agent",
        );
    let (read, handover) = tokio::join!(of_runtime, crate::repos::agents::fetch_handover_stewardship(db));
    let Ok(read) = read else {
        return result.failed();
    };
    result.total = Some(i64::try_from(read.rows.len()).unwrap_or(0));
    result.listed = read.rows.len();
    let alive = read.rows.iter().filter(|r| cell_str(r, 6).starts_with('t')).count();
    let errors = read.rows.iter().filter(|r| !cell_str(r, 4).is_empty()).count();
    result.lines.push(format!(
        "{alive} of {} agents reported within the last 10 minutes. {errors} have a recorded last error.",
        read.rows.len()
    ));
    for r in &read.rows {
        let error = cell_str(r, 4);
        let last_event = cell_str(r, 2);
        result.lines.push(format!(
            "- {} | last seen {} | last event {} | {} events{}",
            cell_str(r, 0), format_iso_utc_to_kst(&cell_str(r, 1)),
            if last_event.is_empty() { String::from("none yet") } else { format_iso_utc_to_kst(&last_event) },
            cell_i64(r, 3).unwrap_or(0),
            if error.is_empty() { String::new() } else { format!(" | last error {} at {}", brief(&error, 200), format_iso_utc_to_kst(&cell_str(r, 5))) }
        ));
        result.identifier(&cell_str(r, 0));
        let at = cell_str(r, 1);
        if at > result.observed_at {
            result.observed_at = at;
        }
    }
    result.lines.extend(owner_lines(&handover));
    result
}

#[cfg(test)]
mod tests {
    use super::{open_and_ended, open_whenever};

    #[test]
    fn a_change_and_its_rule_are_named_without_their_codes() {
        assert_eq!(super::change_name("remediate.set-tls-policy"), "HTTPS와 TLS 보안 연결만 허용 (Allow only secure HTTPS and TLS connections)");
        assert!(!super::change_name("remediate.rotate-secret").contains("remediate."));
        assert_eq!(super::rule_in_words("compute.vm.environment-tag.required"), "가상 머신 필수 environment 태그 기준");
    }

    #[test]
    fn an_agent_with_the_empty_account_has_no_owner() {
        let lines = super::owner_lines(&serde_json::json!({"map": {"agents": [
            {"name": "Odin", "autonomous": false, "stewards": [{"duty": "primary", "id": "Kim"}, {"duty": "backup", "id": "Lee"}]},
            {"name": "Thor", "autonomous": false, "stewards": [{"id": "00000000-0000-0000-0000-000000000000"}]},
            {"name": "Loki", "autonomous": true, "stewards": []},
        ]}}));
        assert_eq!(lines[0], "Agents with an owner (1): Odin: Kim, Lee (backup)");
        assert_eq!(lines[1], "Agents WITHOUT an owner (1): Thor");
        assert_eq!(lines[2], "Agents that need no owner (1): Loki");
        assert!(super::owner_lines(&serde_json::json!({}))[0].contains("could not be read"));
    }

    #[test]
    fn a_change_that_waits_says_what_a_person_can_do() {
        let undo = super::reason_in_words("undo_not_tested").unwrap_or_default();
        assert!(undo.contains("fdai-drill=allowed") && undo.contains("a person approves it"), "{undo}");
        let health = super::reason_in_words("nothing_measured_the_health_after_the_change").unwrap_or_default();
        assert!(health.contains("the change is complete"), "{health}");
        assert!(super::reason_in_words("a reason that a person wrote").is_none());
    }

    #[test]
    fn a_requested_change_is_called_done_only_when_its_effect_was_seen() {
        assert!(super::fate("pending", "", "", "").starts_with("registered, and waits for another person"));
        assert!(super::fate("approved", "approve", "lee", "").contains("No result is recorded yet"));
        assert!(super::fate("pending", "reject", "lee", "").ends_with("Nothing was changed"));
        assert!(super::fate("approved", "approve", "lee", "recorded").contains("Nothing was changed"));
        assert!(super::fate("approved", "approve", "lee", "succeeded").starts_with("done"));
        assert!(!super::fate("approved", "approve", "lee", "unverified").contains("done"));
    }

    #[test]
    fn an_incident_in_progress_counts_as_open() {
        let states = [("open", 3), ("in_progress", 1), ("resolved", 2), ("closed", 5)].map(|(s, n)| (String::from(s), n));
        let line = open_and_ended(&states);
        assert!(line.contains("in progress): 4.") && line.ends_with("closed: 7."), "{line}");
    }

    #[test]
    fn a_period_never_hides_what_is_still_open() {
        let line = open_whenever(&[String::from("INC-1 severity high opened x"), String::from("INC-2 severity low opened y")]);
        assert!(line.starts_with("OPEN RIGHT NOW: 2, whenever they were opened: INC-1 severity high") && line.contains("only about incidents"), "{line}");
        assert!(open_whenever(&[]).starts_with("OPEN RIGHT NOW: 0, whenever they were opened."));
    }
}
