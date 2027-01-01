// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What happened over time: changes, metrics, log errors and health.

use super::*;
use crate::repos::governance::setting_history::fetch_setting_history;

fn target_condition(column: &str, found: &[Target], lookup: &EvidenceLookup) -> String {
    let mut out = String::new();
    if !lookup.names.is_empty() {
        // A deleted resource is no longer in the inventory, but its history still ends with its name.
        let mut parts: Vec<String> = found
            .iter()
            .map(|t| {
                let id = pg_quote_literal(&t.id);
                format!("({column} = {id} OR starts_with({column}, {id} || '/'))")
            })
            .collect();
        if parts.is_empty() {
            parts.push(format!(
                "regexp_replace(lower({column}), '^.*/', '') IN ({})",
                sql_list(&lookup.names)
            ));
        }
        out.push_str(&format!(" AND ({})", parts.join(" OR ")));
    }
    if !lookup.resource_groups.is_empty() {
        out.push_str(&format!(
            " AND lower(split_part({column}, '/', 3)) IN ({})",
            sql_list(&lookup.resource_groups)
        ));
    }
    out.push_str(&subscription_sql(lookup, column));
    // The exact name decides, as for a resource. A type next to it is only how the model read it.
    if lookup.names.is_empty() {
        out.push_str(&type_condition(lookup, column, true));
    }
    out
}

fn target_text(lookup: &EvidenceLookup) -> String {
    let mut parts = lookup.names.clone();
    let filter = EvidenceLookup {
        types: if parts.is_empty() { lookup.types.clone() } else { Vec::new() },
        excluded_types: if parts.is_empty() { lookup.excluded_types.clone() } else { Vec::new() },
        ..lookup.place()
    };
    parts.extend(target_filter_text(&filter));
    if parts.is_empty() { String::from("the whole estate") } else { parts.join(", ") }
}

fn uuid_like(raw: &str) -> bool {
    raw.len() == 36 && raw.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Readable names of the identities that appear in change records.
async fn identity_names(db: &DbHandle) -> Vec<(String, String)> {
    db.query_single_readonly(
        "SELECT COALESCE(properties->'properties'->'properties'->>'principalId', \
                         properties->'properties'->'identity'->>'principalId'), \
                COALESCE(NULLIF(properties->>'name', ''), id) FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties->>'type' <> 'authorization.role-assignment' \
         AND COALESCE(properties->'properties'->'properties'->>'principalId', \
                      properties->'properties'->'identity'->>'principalId') IS NOT NULL",
    )
    .await
    .map(|r| r.rows.iter().map(|row| (cell_str(row, 0), cell_str(row, 1))).collect())
    .unwrap_or_default()
}

/// Leaves out acts that stand twice in the journal, because two versions of the collector wrote them.
/// `rows` is the FROM and WHERE of the acts, which are `j`.
async fn only_once(db: &DbHandle, rows: &str) -> String {
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the caller quoted every value
        "SELECT unnest((array_agg(j.watermark ORDER BY j.watermark))[2:]) {rows} \
         GROUP BY j.subject_ref, lower(j.operation), j.operation_status, j.effective_at HAVING count(*) > 1"
    );
    let twice: Vec<String> = match db.query_single_readonly(&sql).await {
        Ok(read) => read.rows.iter().filter_map(|row| cell_i64(row, 0)).map(|n| n.to_string()).collect(),
        Err(_) => Vec::new(),
    };
    if twice.is_empty() { String::new() } else { format!(" AND j.watermark <> ALL ('{{{}}}'::bigint[])", twice.join(",")) }
}

pub(super) async fn changes(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    // An agent has no identity in Azure, so its name is no caller that could be searched.
    let agent = agent_named(&lookup.actor);
    let everyone = EvidenceLookup { actor: String::new(), ..lookup.clone() };
    let lookup = if agent.is_some() { &everyone } else { lookup };
    let by = if lookup.actor.is_empty() { String::new() } else { format!(" | only those made by {}", lookup.actor) };
    let mut result = LookupResult::new(
        lookup,
        format!("changes of {} | {}{by}", target_text(lookup), period_text(lookup)),
    );
    if let Some(agent) = agent {
        result.lines.push(format!(
            "These changes are of EVERYONE who works in Azure. {agent} has no identity of its own in Azure, so they don't show whether FDAI made one: the records of {agent} do."
        ));
    }
    let (found, identities) = tokio::join!(estate::targets(db, lookup), identity_names(db));
    if found.len() > 1 {
        result.lines.push(format!("The name stands for {} resources.", found.len()));
    }
    let actor = |column: &str| {
        if lookup.actor.is_empty() {
            return String::new();
        }
        let wanted = lookup.actor.to_ascii_lowercase();
        let ids: Vec<String> = identities
            .iter()
            .filter(|(_, name)| name.eq_ignore_ascii_case(&wanted))
            .map(|(id, _)| id.clone())
            .chain([wanted.clone()])
            .collect();
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the column is fixed text and the ids are quoted literals
        format!(" AND lower({column}) IN ({})", sql_list(&ids))
    };
    // One row per finished operation: a start and its result are the same act.
    let activity = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "FROM inventory_observation_journal j WHERE j.source_identity = 'fdai.delivery.azure_log_observer' \
         AND j.subject_kind = 'object' AND COALESCE(j.operation, '') <> '' \
         AND COALESCE(j.operation_status, '') NOT IN ('Started', 'Accepted', '') \
         AND lower(j.operation) !~ '(^azure\\.|/read$|^microsoft\\.advisor/|^microsoft\\.resourcehealth/|/audit(ifnotexists)?/action$|/listsecrets/action$|/getauthtoken/action$)'{}{}{}",
        target_condition("j.subject_ref", &found, lookup),
        period_sql(lookup, "j.effective_at"),
        actor("j.properties->>'caller'"),
    );
    let activity = format!("{activity}{}", only_once(db, &activity).await);
    let recorded = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "FROM ontology_resource c WHERE c.object_type = 'Change' AND COALESCE(c.properties->>'change_type', '') <> '' \
         AND c.properties->>'effective_at' ~ '^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}T'{}{}{}",
        target_condition("c.properties->>'target_resource_id'", &found, lookup),
        period_sql(lookup, "(c.properties->>'effective_at')::timestamptz"),
        actor("c.properties->>'changed_by'"),
    );
    let iso = "'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";
    let span = if lookup.since.is_empty() { lookup.last_minutes } else { 2 * 1440 };
    let (slot, slot_text) = if (1..=1440).contains(&span) { ("hour", "MM-DD HH24:00") } else { ("day", "MM-DD") };
    let done = "j.operation_status = 'Succeeded'";
    let sqls = [
        // The same act on the same target is one line, so a retry loop does not hide the other acts.
        // Each kind has its share of the lines: many deletions would else hide who created something.
        format!("SELECT * FROM (SELECT to_char(max(j.effective_at) AT TIME ZONE 'UTC', {iso}), j.operation, j.operation_status, \
                 COALESCE(j.properties->>'caller', ''), j.subject_ref, sum(count(*)) OVER ()::bigint, count(*), \
                 to_char(min(j.effective_at) AT TIME ZONE 'UTC', {iso}), count(*) OVER (), \
                 to_json((array_agg(COALESCE(j.properties->>'event_timestamp', to_char(j.effective_at AT TIME ZONE 'UTC', {iso})) ORDER BY j.effective_at DESC))[1:10])::text, \
                 row_number() OVER (PARTITION BY CASE WHEN lower(j.operation) ~ '/delete$' THEN 1 WHEN lower(j.operation) ~ '/write$' THEN 2 ELSE 3 END ORDER BY max(j.effective_at) DESC) AS place {activity} \
                 GROUP BY 2, 3, 4, 5) a ORDER BY place, 1 DESC LIMIT 40"),
        format!("SELECT COALESCE(NULLIF(j.properties->>'caller', ''), '(not recorded)'), count(*), \
                 count(DISTINCT j.subject_ref), to_char(max(j.effective_at) AT TIME ZONE 'UTC', {iso}), \
                 count(*) FILTER (WHERE {done} AND lower(j.operation) ~ '/write$'), count(*) FILTER (WHERE {done} AND lower(j.operation) ~ '/delete$'), \
                 count(*) FILTER (WHERE {done} AND lower(j.operation) !~ '/(write|delete)$'), count(*) FILTER (WHERE NOT ({done})) \
                 {activity} GROUP BY 1 ORDER BY 2 DESC"),
        format!("SELECT c.properties->>'effective_at', c.properties->>'change_type', \
                 COALESCE(c.properties->>'changed_by', ''), c.properties->>'target_resource_id', \
                 COALESCE((SELECT string_agg(x, ', ') FROM (SELECT jsonb_array_elements_text( \
                   CASE WHEN jsonb_typeof(c.properties->'changed_properties') = 'array' \
                        THEN c.properties->'changed_properties' ELSE '[]'::jsonb END) AS x LIMIT 6) p), ''), \
                 count(*) OVER () {recorded} ORDER BY 1 DESC LIMIT 40"),
        format!("SELECT c.properties->>'change_type', count(*), count(DISTINCT c.properties->>'target_resource_id') \
                 {recorded} GROUP BY 1 ORDER BY 2 DESC"),
        format!("SELECT to_char(date_trunc('{slot}', (c.properties->>'effective_at')::timestamptz AT TIME ZONE 'Asia/Seoul'), '{slot_text}'), \
                 count(*) FILTER (WHERE c.properties->>'change_type' = 'create'), \
                 count(*) FILTER (WHERE c.properties->>'change_type' = 'update'), \
                 count(*) FILTER (WHERE c.properties->>'change_type' = 'delete') {recorded} GROUP BY 1 ORDER BY min((c.properties->>'effective_at')::timestamptz) LIMIT 120"),
        format!("SELECT x.id, sum(x.n)::bigint, max(x.at), count(*) OVER () FROM ( \
                 SELECT j.subject_ref AS id, count(*) AS n, to_char(max(j.effective_at) AT TIME ZONE 'UTC', {iso}) AS at {activity} GROUP BY 1 \
                 UNION ALL SELECT c.properties->>'target_resource_id', count(*), max(c.properties->>'effective_at') {recorded} GROUP BY 1) x \
                 GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 40"),
        String::from("SELECT to_char(min(effective_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                 to_char(max(effective_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM inventory_observation_journal WHERE source_identity = 'fdai.delivery.azure_log_observer'"),
        // Azure spells the same operation in more than one way.
        format!("SELECT lower(j.operation), j.operation_status, count(*), count(DISTINCT j.subject_ref), count(*) OVER () \
                 {activity} GROUP BY 1, 2 ORDER BY 3 DESC, 1, 2 LIMIT 40"),
        format!("SELECT CASE WHEN lower(j.operation) ~ '/delete$' THEN 'deletions' WHEN lower(j.operation) ~ '/write$' THEN 'creations or updates' \
                 ELSE 'other actions, such as a start or a restart' END, j.operation_status, count(*), count(DISTINCT j.subject_ref) \
                 {activity} GROUP BY 1, 2 ORDER BY 1, 3 DESC, 2"),
        // The operations of one deletion are more than the groups that are gone.
        format!("SELECT lower(j.subject_ref), to_char(max(j.effective_at) AT TIME ZONE 'UTC', {iso}), count(*) OVER () {activity} \
                 AND {done} AND lower(j.operation) = 'microsoft.resources/subscriptions/resourcegroups/delete' GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 100"),
        // "How many a day" was answered with "not known" for one kind of act, such as a role assignment.
        // Acts on access rights come first: they are few, and people ask for them.
        format!("SELECT op, sum(n)::bigint, string_agg(day || ' ' || n || CASE WHEN bad > 0 THEN ' (' || bad || ' without success)' ELSE '' END, ', ' ORDER BY first), \
                 count(*) OVER () FROM (SELECT lower(j.operation) AS op, to_char(j.effective_at AT TIME ZONE 'Asia/Seoul', 'MM-DD') AS day, min(j.effective_at) AS first, \
                 count(*) AS n, count(*) FILTER (WHERE NOT ({done})) AS bad {activity} GROUP BY 1, 2) d \
                 GROUP BY op ORDER BY (op LIKE 'microsoft.authorization/%') DESC, 2 DESC, 1 LIMIT 25"),
    ];
    let refs: Vec<&str> = sqls.iter().map(String::as_str).collect();
    let Ok(read) = db.query_many_readonly(&refs).await else {
        return result.failed();
    };
    let who = |caller: &str| -> String {
        identities
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(caller))
            .map_or_else(|| if uuid_like(caller) { format!("identity {caller} (its name is not in the inventory)") } else { caller.to_string() }, |(id, name)| format!("{name} (identity {id})"))
    };
    let (callers, changes, kinds) = (&read[1].rows, &read[2].rows, &read[3].rows);
    let mut acts = read[0].rows.clone();
    acts.sort_by_key(|r| std::cmp::Reverse(cell_str(r, 0)));
    let acts = &acts;
    let (act_total, change_total) = (rows_total(acts, 5), rows_total(changes, 5));
    result.total = Some(act_total + change_total);
    result.listed = changes.len()
        + acts.iter().map(|r| usize::try_from(cell_i64(r, 6).unwrap_or(0)).unwrap_or(0)).sum::<usize>();
    let first = "SELECT least((SELECT min(effective_at) FROM inventory_observation_journal WHERE source_identity = 'fdai.delivery.azure_log_observer'), \
                 (SELECT min((properties->>'effective_at')::timestamptz) FROM ontology_resource WHERE object_type = 'Change' \
                  AND properties->>'effective_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T'))";
    note_record_start(db, lookup, &mut result, first, "changes in Azure").await;
    if result.before_records {
        return result;
    }
    if let Some(row) = read.get(6).and_then(|r| r.rows.first()) {
        result.observed_at = cell_str(row, 1);
        result.lines.push(format!(
            "The activity log is collected from {} to {}. Nothing is known about earlier changes.",
            format_iso_utc_to_kst(&cell_str(row, 0)),
            format_iso_utc_to_kst(&cell_str(row, 1))
        ));
    }
    result.lines.extend(two_kinds_of_changes(act_total, change_total));
    let touched = &read[5].rows;
    // The parts of a resource, such as the peerings of a network, count as changed resources of their own,
    // so the resources that the question named come first.
    let compared: Vec<String> = if found.is_empty() {
        touched.iter().map(|r| cell_str(r, 0)).collect()
    } else {
        found.iter().map(|target| target.id.clone()).collect()
    };
    if compared.len() <= MAX_COMPARED_RESOURCES {
        for resource in &compared {
            result.lines.extend(values_before_and_after(db, resource).await);
        }
    }
    if read[4].rows.len() > 1 {
        let n = |r: &[Option<String>], i: usize| cell_i64(r, i).unwrap_or(0);
        result.change_buckets = read[4]
            .rows
            .iter()
            .map(|r| ChangeBucket { label: cell_str(r, 0), created: n(r, 1), updated: n(r, 2), deleted: n(r, 3) })
            .collect();
        // The chart beside the answer shows these numbers, so the answer has to know them.
        result.lines.push(format!(
            "Changes recorded by Azure Resource Graph per {slot} in Korean time, as total (resources created, resources with changed settings, resources deleted): {}",
            result.change_buckets.iter().map(|b| format!("{} {} ({}, {}, {})", b.label, b.created + b.updated + b.deleted, b.created, b.updated, b.deleted)).collect::<Vec<_>>().join("; ")
        ));
        result.period_en = period_text(lookup).replace(" (Korean time, both days included)", "");
        result.period_ko = match (lookup.since.as_str(), lookup.until.as_str(), lookup.last_minutes) {
            ("", "", 0) => String::from("전체 기간"),
            ("", "", m) if m % 1440 == 0 => format!("최근 {}일", m / 1440),
            ("", "", m) if m % 60 == 0 => format!("최근 {}시간", m / 60),
            ("", "", m) => format!("최근 {m}분"),
            (since, until, _) => format!("{since} ~ {until}"),
        };
    }
    if touched.len() > 1 {
        result.lines.push(format!(
            "Different resources with a change: {} (most changes first{}): {}",
            rows_total(touched, 3),
            match rows_total(touched, 3) - 40 { n if n > 0 => format!(", first 40, {n} more are not listed"), _ => String::new() },
            touched
                .iter()
                .map(|r| format!("{} {} times, last {}", short_target(&cell_str(r, 0)), cell_i64(r, 1).unwrap_or(0), format_iso_utc_to_kst(&cell_str(r, 2))))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    result.lines.push(format!(
        "Operations in the Azure activity log: {act_total}, which are {} different acts (same act, target, result and caller){}",
        rows_total(acts, 8),
        if rows_total(acts, 8) > 40 { ". Below stand 40 of them, the newest deletions, the newest creations or updates and the newest other actions" } else { ". Newest first" }
    ));
    // "How many were deleted" was counted from the listed acts, which are only the newest ones.
    let operations = &read[7].rows;
    if operations.len() > 1 {
        result.lines.push(format!(
            "  Complete count by what was done and its result: {}",
            read[8].rows.iter().map(|r| format!("{} {} {} times on {} resources", cell_str(r, 0), cell_str(r, 1),
                cell_i64(r, 2).unwrap_or(0), cell_i64(r, 3).unwrap_or(0))).collect::<Vec<_>>().join("; ")
        ));
        let more = rows_total(operations, 4) - 40;
        result.lines.push(format!(
            "  Count by operation and result ({}): {}",
            if more > 0 { format!("the 40 most frequent, {more} more are not listed") } else { String::from("complete") },
            operations.iter().map(|r| format!("{} {} {} times on {} resources", cell_str(r, 0), cell_str(r, 1),
                cell_i64(r, 2).unwrap_or(0), cell_i64(r, 3).unwrap_or(0))).collect::<Vec<_>>().join("; ")
        ));
    }
    result.lines.extend(acts_per_day(&read[10].rows));
    for r in operations {
        result.identifier(&cell_str(r, 0));
    }
    let groups = &read[9].rows;
    if !groups.is_empty() {
        let all = rows_total(groups, 2);
        let names: Vec<String> = groups.iter().map(|r| cell_str(r, 0).rsplit('/').next().unwrap_or("").to_string()).collect();
        result.lines.push(format!(
            "  Deleted resource groups: {all} different groups{}, newest first: {}. This is the number of deleted resource groups. The counts above are operations on all kinds of resources.",
            if all > 100 { ", the first 100" } else { " (complete)" }, names.join(", ")
        ));
        names.iter().for_each(|name| result.identifier(name));
    }
    if lookup.actor.contains('@') && act_total == 0 {
        result.lines.push(format!(
            "  The activity log is stored without the emails of people, so it cannot show which acts {} did. This is not zero: say so. A question about one resource can name who changed it.",
            lookup.actor
        ));
    }
    let of_caller = |r: &[Option<String>]| {
        let n = |i: usize| cell_i64(r, i).unwrap_or(0);
        format!("{} {} operations on {} resources ({} created or updated, {} deleted, {} other actions, {} without success), last {}", who(&cell_str(r, 0)),
            n(1), n(2), n(4), n(5), n(6), n(7), format_iso_utc_to_kst(&cell_str(r, 3)))
    };
    if let Some(r) = callers.iter().find(|r| cell_str(r, 0) == HIDDEN_PERSON) {
        (result.unnamed.summary, result.unnamed.total) = (of_caller(r), cell_i64(r, 1).unwrap_or(0));
    }
    if !callers.is_empty() {
        result.lines.push(format!(
            "  By caller ({}):",
            if callers.len() > 15 { format!("the first 15, {} more are not listed", callers.len() - 15) } else { String::from("complete") }
        ));
        result.lines.extend(callers.iter().take(15).map(|r| format!("    * {}", of_caller(r))));
    }
    for r in acts {
        let caller = cell_str(r, 3);
        let is_hidden = caller == HIDDEN_PERSON;
        let caller = if caller.is_empty() { String::from("caller not recorded") } else { who(&caller) };
        let line = format!(
            "  - {} | {} | {} | by {caller} | {}{}",
            format_iso_utc_to_kst(&cell_str(r, 0)), cell_str(r, 1), cell_str(r, 2), short_target(&cell_str(r, 4)),
            match cell_i64(r, 6).unwrap_or(1) {
                1 => String::new(),
                n => format!(" | {n} times since {}", format_iso_utc_to_kst(&cell_str(r, 7))),
            }
        );
        if is_hidden {
            result.unnamed.listed.push(UnnamedAct {
                line: line.clone(),
                target: cell_str(r, 4),
                operation: cell_str(r, 1),
                at: serde_json::from_str::<Vec<Option<String>>>(&cell_str(r, 9)).unwrap_or_default().into_iter().flatten().collect(),
                times: cell_i64(r, 6).unwrap_or(1),
            });
        }
        result.lines.push(line);
    }
    result.lines.push(format!(
        "Changed settings found by Azure Resource Graph: {change_total}{}",
        if kinds.is_empty() { String::new() } else {
            format!(" ({})", kinds.iter().map(|r| format!("{} {} on {} resources", cell_str(r, 0),
                cell_i64(r, 1).unwrap_or(0), cell_i64(r, 2).unwrap_or(0))).collect::<Vec<_>>().join(", "))
        }
    ));
    for r in changes {
        let by = cell_str(r, 2);
        result.lines.push(format!(
            "  - {} | {} | {}{}{}",
            format_iso_utc_to_kst(&cell_str(r, 0)), cell_str(r, 1), short_target(&cell_str(r, 3)),
            if by.is_empty() { String::from(" | by unknown") } else { format!(" | by {}", who(&by)) },
            match cell_str(r, 4) { p if p.is_empty() => p, p => format!(" | {p}") }
        ));
    }
    for r in acts {
        for x in [cell_str(r, 1), cell_str(r, 3), cell_str(r, 4).rsplit('/').next().unwrap_or("").to_string()] {
            result.identifier(&x);
        }
    }
    for r in changes {
        for x in [cell_str(r, 2), cell_str(r, 3).rsplit('/').next().unwrap_or("").to_string()] {
            result.identifier(&x);
        }
    }
    for r in callers {
        let caller = cell_str(r, 0);
        if let Some((_, name)) = identities.iter().find(|(id, _)| id.eq_ignore_ascii_case(&caller)) {
            result.identifier(name);
        }
        result.identifier(&caller);
    }
    result
}

const MAX_COMPARED_RESOURCES: usize = 3;
const MAX_COMPARED_CHANGES: usize = 15;

/// The old and the new values of the changed settings. Azure names only the changed property, so "what
/// was it before" was answered with "not known" although the complete reads hold both values.
async fn values_before_and_after(db: &DbHandle, resource: &str) -> Vec<String> {
    let read = fetch_setting_history(db, resource, MAX_COMPARED_CHANGES).await;
    let Ok(history) = read else {
        return vec![format!("Values before and after the changes of {} could not be read.", short_target(resource))];
    };
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let items = list(&history["items"]);
    if items.is_empty() {
        return Vec::new();
    }
    let text = |value: &Value| match value {
        Value::Null => String::from("(not set)"),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let time = |value: &Value| format_iso_utc_to_kst(value.as_str().unwrap_or_default());
    let mut lines = vec![format!(
        "Values before and after, {}: {} changes of settings since {}, newest first{}. The time is when FDAI read the new value, up to some minutes after the change.",
        short_target(resource),
        history["total"],
        time(&history["kept_since"]),
        if history["total"].as_u64() > Some(items.len() as u64) { format!(", only the first {} are listed", items.len()) } else { String::new() }
    )];
    for item in &items {
        let values: Vec<String> = list(&item["values"])
            .iter()
            .take(8)
            .map(|v| match v["part"].as_str() {
                Some(what) => format!("{} {what}", v["path"].as_str().unwrap_or_default()),
                None => format!("{} from {} to {}", v["path"].as_str().unwrap_or_default(), text(&v["from"]), text(&v["to"])),
            })
            .collect();
        let more = item["count"].as_u64().unwrap_or(0).saturating_sub(values.len() as u64);
        let more = if more > 0 { format!("; and {more} more values") } else { String::new() };
        lines.push(format!("  - {} | {}{more}", time(&item["seen_at"]), values.join("; ")));
    }
    lines
}

/// The total of the changes adds two sources that can both know the same change. Without this line, answers
/// gave the sum as the number of operations in the activity log.
fn two_kinds_of_changes(acts: i64, settings: i64) -> Option<String> {
    (acts > 0 && settings > 0).then(|| {
        format!(
            "The total {} is NOT a number of changes. It adds two kinds of records: {acts} operations in the Azure activity log and \
             {settings} changed settings found by Azure Resource Graph. One change can stand in both. To say how many changes there were, \
             give both counts, each with its source, and never the sum.",
            acts + settings
        )
    })
}

/// How often each operation was done on each day of Korea. One day alone is already told by the counts before it.
fn acts_per_day(rows: &[Vec<Option<String>>]) -> Option<String> {
    if !rows.iter().any(|r| cell_str(r, 2).contains(", ")) {
        return None;
    }
    let more = rows_total(rows, 3) - 25;
    Some(format!(
        "  Count by operation and day in Korean time (complete for the operations listed; a day that is not named had none{}): {}",
        if more > 0 { format!("; {more} further operations are not listed") } else { String::new() },
        rows.iter().map(|r| format!("{}: {}", cell_str(r, 0), cell_str(r, 2))).collect::<Vec<_>>().join("; ")
    ))
}

/// Values as people read them.
fn readable(metric: &str, value: f64) -> String {
    let m = metric.to_ascii_lowercase();
    if m.contains("bytes") {
        format!("{:.2} GiB", value / 1_073_741_824.0)
    } else if m.contains("percent") || m == "percentage_cpu" || m.contains("availability") {
        format!("{value:.1}%")
    } else if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.3}")
    }
}

/// Slope per hour and the last value of the fitted line, by least squares.
fn trend(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    if points.len() < 6 {
        return None;
    }
    let n = points.len() as f64;
    let (sx, sy) = points.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let (mx, my) = (sx / n, sy / n);
    let (sxy, sxx) = points
        .iter()
        .fold((0.0, 0.0), |a, p| (a.0 + (p.0 - mx) * (p.1 - my), a.1 + (p.0 - mx).powi(2)));
    if sxx <= 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let last = points.iter().map(|p| p.0).fold(f64::MIN, f64::max);
    Some((slope, my + slope * (last - mx)))
}

pub(super) async fn metrics(db: &DbHandle, lookup: &EvidenceLookup, ahead: bool) -> LookupResult {
    let default_hours = if ahead { 14 * 24 } else { 24 };
    let mut lookup = lookup.clone();
    if lookup.last_minutes == 0 && lookup.since.is_empty() {
        lookup.last_minutes = default_hours * 60;
    } else if ahead && lookup.last_minutes > 0 {
        // The period of a forecast question is the future. The past that carries it must be longer.
        lookup.last_minutes = lookup.last_minutes.max(default_hours * 60);
    }
    let lookup = &lookup;
    let mut result = LookupResult::new(
        lookup,
        format!("{} of {} | {}", if lookup.metrics.is_empty() { String::from("metrics") } else { lookup.metrics.join(", ") },
            target_text(lookup), period_text(lookup)),
    );
    let found = estate::targets(db, lookup).await;
    let mut condition = target_condition("s.resource_id", &found, &EvidenceLookup { types: Vec::new(), excluded_types: Vec::new(), ..lookup.clone() });
    if !lookup.types.is_empty() {
        condition.push_str(&format!(" AND lower(s.resource_type) IN ({})", sql_list(&lookup.types)));
    }
    if !lookup.excluded_types.is_empty() {
        condition.push_str(&format!(" AND lower(s.resource_type) NOT IN ({})", sql_list(&lookup.excluded_types)));
    }
    let wanted = if lookup.metrics.is_empty() {
        String::from(
            " AND s.metric_or_change_concept NOT LIKE 'activity\\_%' AND s.metric_or_change_concept NOT LIKE 'arm\\_change%' \
              AND s.metric_or_change_concept NOT LIKE 'domain\\_%' AND s.metric_or_change_concept NOT LIKE 'cost\\_%' \
              AND s.metric_or_change_concept NOT LIKE 'log\\_%' AND s.metric_or_change_concept <> 'resource_health_availability'",
        )
    } else {
        format!(" AND lower(s.metric_or_change_concept) IN ({})", sql_list(&lookup.metrics))
    };
    // Minute points for one day, hourly averages for longer.
    let short = lookup.since.is_empty() && lookup.last_minutes <= 26 * 60;
    let slot = if !short { "1 hour" } else if lookup.last_minutes <= 180 { "5 minutes" } else { "30 minutes" };
    let (table, time, value, weight) = if short {
        ("azure_telemetry_series", "s.valid_at", "s.value", "1")
    } else {
        ("azure_telemetry_rollup_hourly", "s.bucket_hour", "s.avg_val", "s.sample_count")
    };
    let (low, high) = if short { ("s.value", "s.value") } else { ("s.min_val", "s.max_val") };
    let base = format!("FROM {table} s WHERE true{condition}{}", period_sql(lookup, time));
    let summary = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT s.resource_id, s.metric_or_change_concept, sum({weight})::bigint, min({low}), \
         sum({value} * {weight}) / NULLIF(sum({weight}), 0), max({high}), \
         to_char(min({time}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         to_char(max({time}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), count(*) OVER () \
         {base}{wanted} GROUP BY 1, 2 ORDER BY 5 DESC NULLS LAST, 1, 2 LIMIT 30"
    );
    let points = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT s.resource_id, s.metric_or_change_concept, \
         to_char(date_bin('{slot}', {time}, 'epoch'::timestamptz) AT TIME ZONE 'Asia/Seoul', 'MM-DD HH24:MI'), \
         sum({value} * {weight}) / NULLIF(sum({weight}), 0), \
         extract(epoch FROM date_bin('{slot}', {time}, 'epoch'::timestamptz)) / 3600 \
         {base}{wanted} GROUP BY 1, 2, 3, 5 ORDER BY 1, 2, 5 LIMIT 4000"
    );
    let newest = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT s.metric_or_change_concept, to_char(max(s.bucket_hour) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM azure_telemetry_rollup_hourly s WHERE true{condition} \
         AND s.metric_or_change_concept NOT LIKE 'activity\\_%' AND s.metric_or_change_concept NOT LIKE 'arm\\_change%' \
         AND s.metric_or_change_concept NOT LIKE 'domain\\_%' GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 40"
    );
    let (summary, points, newest) = tokio::join!(
        db.query_single_readonly(&summary),
        db.query_single_readonly(&points),
        db.query_single_readonly(&newest)
    );
    let (Ok(summary), Ok(points)) = (summary, points) else {
        return result.failed();
    };
    result.total = Some(rows_total(&summary.rows, 8));
    result.listed = summary.rows.len();
    if summary.rows.is_empty() {
        let known = newest.map(|r| r.rows).unwrap_or_default();
        result.lines.push(if known.is_empty() {
            String::from("No metric was ever collected for this target. Say that it is not measured. This is not zero.")
        } else {
            format!(
                "Nothing was measured in this period. Newest measurement (Korean time) of each collected metric: {}.",
                known.iter().map(|r| format!("{} {}", cell_str(r, 0), format_iso_utc_to_kst(&cell_str(r, 1)))).collect::<Vec<_>>().join("; ")
            )
        });
        let unknown = if found.is_empty() && !lookup.names.is_empty() {
            estate::resources(db, &EvidenceLookup { source: String::from("resource"), names: lookup.names.clone(), ..EvidenceLookup::default() }).await.lines
        } else if found.len() == 1 {
            // A stopped machine has no CPU values, and the state says so.
            estate::resources(db, &EvidenceLookup { source: String::from("resource"), names: lookup.names.clone(), ..lookup.place() })
                .await.lines.into_iter().take(1).collect()
        } else {
            Vec::new()
        };
        result.lines.extend(unknown);
        for r in &known {
            result.identifier(&cell_str(r, 0));
        }
        return result;
    }
    for r in &summary.rows {
        let (id, metric) = (cell_str(r, 0), cell_str(r, 1));
        let num = |i: usize| cell_str(r, i).parse::<f64>().ok();
        let show = |v: Option<f64>| v.map_or_else(|| String::from("-"), |v| readable(&metric, v));
        let at = cell_str(r, 7);
        result.lines.push(format!(
            "- {} | {metric} | {} samples from {} to {} | min {} avg {} max {}",
            short_target(&id), cell_i64(r, 2).unwrap_or(0), format_iso_utc_to_kst(&cell_str(r, 6)),
            format_iso_utc_to_kst(&at), show(num(3)), show(num(4)), show(num(5))
        ));
        result.identifier(id.rsplit('/').next().unwrap_or(&id));
        result.identifier(&metric);
        if at > result.observed_at {
            result.observed_at = at;
        }
        let own: Vec<(String, f64, f64)> = points
            .rows
            .iter()
            .filter(|p| cell_str(p, 0) == id && cell_str(p, 1) == metric)
            .filter_map(|p| Some((cell_str(p, 2), cell_str(p, 3).parse().ok()?, cell_str(p, 4).parse().ok()?)))
            .collect();
        if result.series.len() < 6 && own.len() > 1 {
            let step = own.len().div_ceil(12);
            result.lines.push(format!(
                "  Average per {slot}{} (Korean time): {}",
                if step > 1 { format!(", every {step}th slot") } else { String::new() },
                own.iter().step_by(step).map(|(t, v, _)| format!("{t} {}", readable(&metric, *v))).collect::<Vec<_>>().join(", ")
            ));
            if ahead {
                let line: Vec<(f64, f64)> = own.iter().map(|(_, v, h)| (*h, *v)).collect();
                result.lines.push(match trend(&line) {
                    Some((slope, last)) => format!(
                        "  Straight-line trend of {} hourly averages: {} per day, fitted value now {}. In 7 days {} if nothing changes. This is an extrapolation, not a measurement.",
                        line.len(), readable(&metric, slope * 24.0), readable(&metric, last), readable(&metric, last + slope * 168.0)
                    ),
                    None => String::from("  Too few measurements for a trend."),
                });
            }
            result.series.push(LookupSeries {
                resource: short_target(&id),
                metric: metric.clone(),
                points: own.into_iter().map(|(t, v, _)| (t, v)).collect(),
                ..LookupSeries::default()
            });
        }
    }
    result
}

const FIRST_ACTIVITY_SQL: &str = "SELECT min(effective_at) FROM inventory_observation_journal WHERE source_identity = 'fdai.delivery.azure_log_observer'";

pub(super) async fn logs(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut lookup = lookup.clone();
    if lookup.last_minutes == 0 && lookup.since.is_empty() {
        lookup.last_minutes = 24 * 60;
    }
    let lookup = &lookup;
    let mut result = LookupResult::new(lookup, format!("log error rates and failed operations of {} | {}", target_text(lookup), period_text(lookup)));
    let found = estate::targets(db, lookup).await;
    let failed = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "FROM inventory_observation_journal j \
         WHERE j.source_identity = 'fdai.delivery.azure_log_observer' AND j.operation_status = 'Failed'{}{}",
        target_condition("j.subject_ref", &found, lookup),
        period_sql(lookup, "j.effective_at"),
    );
    let failed = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT lower(j.operation), count(*), to_char(max(j.effective_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         max(j.subject_ref), sum(count(*)) OVER ()::bigint {failed}{} GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 40",
        only_once(db, &failed).await
    );
    let rates = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT replace(s.metric_or_change_concept, 'log_error_rate_', ''), count(*), avg(s.value), max(s.value), \
         to_char(max(s.valid_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM azure_telemetry_series s \
         WHERE s.metric_or_change_concept LIKE 'log\\_error\\_rate\\_%'{} GROUP BY 1 ORDER BY 4 DESC, 1",
        period_sql(lookup, "s.valid_at"),
    );
    let newest = "SELECT to_char(max(bucket_hour) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM azure_telemetry_rollup_hourly WHERE metric_or_change_concept LIKE 'log\\_error\\_rate\\_%'";
    let Ok(read) = db.query_many_readonly(&[&failed, &rates, newest]).await else {
        return result.failed();
    };
    let failures = &read[0].rows;
    result.total = Some(rows_total(failures, 4));
    if read[1].rows.is_empty() {
        note_record_start(db, lookup, &mut result, FIRST_ACTIVITY_SQL, "failed operations in Azure").await;
        if result.before_records {
            return result;
        }
    }
    result.lines.push(format!("Failed Azure operations in the activity log: {}", rows_total(failures, 4)));
    for r in failures {
        result.listed += usize::try_from(cell_i64(r, 1).unwrap_or(0)).unwrap_or(0);
        result.lines.push(format!("  - {} | {} times | last {} | for example {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0),
            format_iso_utc_to_kst(&cell_str(r, 2)), short_target(&cell_str(r, 3))));
        result.identifier(&cell_str(r, 0));
        result.identifier(cell_str(r, 3).rsplit('/').next().unwrap_or(""));
        let at = cell_str(r, 2);
        if at > result.observed_at { result.observed_at = at; }
    }
    if read[1].rows.is_empty() {
        let last = read[2].rows.first().map(|r| cell_str(r, 0)).unwrap_or_default();
        result.lines.push(if last.is_empty() {
            String::from("Error rates of the log tables were never measured.")
        } else {
            format!("Error rates of the log tables were not measured in this period. Last measurement: {}.", format_iso_utc_to_kst(&last))
        });
    }
    for r in &read[1].rows {
        let pct = |i: usize| cell_str(r, i).parse::<f64>().map_or_else(|_| String::from("-"), |v| format!("{:.1}%", v * 100.0));
        result.lines.push(format!("  - log table {}: error share avg {} max {} in {} measurements, last {}", cell_str(r, 0), pct(2), pct(3),
            cell_i64(r, 1).unwrap_or(0), format_iso_utc_to_kst(&cell_str(r, 4))));
        result.identifier(&cell_str(r, 0));
    }
    result
}

/// Start and end of the period in UTC for reading log lines: the last day unless the plan says
/// otherwise, and at most seven days, because the query has to answer within seconds.
pub async fn log_line_period(db: &DbHandle, lookup: &EvidenceLookup) -> Option<(String, String)> {
    let (from, to) = period(lookup);
    let to = format!("LEAST(now(), {})", to.unwrap_or_else(|| String::from("now()")));
    let from = from.unwrap_or_else(|| format!("{to} - interval '1 day'"));
    let utc = |at: &str| format!("to_char({at} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')");
    let sql = format!("SELECT {}, {}", utc(&format!("GREATEST({from}, {to} - interval '7 days')")), utc(&to));
    let read = db.query_single_readonly(&sql).await.ok()?;
    let row = read.rows.first()?;
    Some((cell_str(row, 0), cell_str(row, 1)))
}

pub(super) async fn health(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut result = LookupResult::new(lookup, format!("health of {}", target_text(lookup)));
    let found = estate::targets(db, lookup).await;
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT resource_id, value, at, count(*) OVER () FROM (SELECT DISTINCT ON (s.resource_id) s.resource_id, s.value, \
         to_char(s.valid_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at FROM azure_telemetry_series s \
         WHERE s.metric_or_change_concept = 'resource_health_availability' AND s.valid_at > now() - interval '24 hours'{} \
         ORDER BY s.resource_id, s.valid_at DESC, s.id DESC) x WHERE value < 100 ORDER BY 2, 1 LIMIT 80",
        target_condition("s.resource_id", &found, lookup),
    );
    let events = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT properties->>'name', COALESCE(properties->>'status', ''), COALESCE(properties->>'event_type', ''), \
         COALESCE(properties->>'impact_start_time', ''), COALESCE(properties->>'last_update_time', '') \
         FROM ontology_resource WHERE object_type = 'ServiceHealthEvent'{} ORDER BY 5 DESC LIMIT 20",
        subscription_sql(lookup, "id"),
    );
    let Ok(read) = db.query_many_readonly(&[&sql, &events]).await else {
        return result.failed();
    };
    let rows = &read[0].rows;
    result.total = Some(rows_total(rows, 3));
    result.listed = rows.len();
    result.lines.push(format!(
        "Resources that Azure reported as not fully available in the last 24 hours, newest value each: {}. A stopped machine is reported as unavailable too, so compare with its state. A resource that is not listed had no such report.",
        rows_total(rows, 3)
    ));
    for r in rows {
        let id = cell_str(r, 0);
        let value = cell_str(r, 1).parse::<f64>().unwrap_or(0.0);
        result.lines.push(format!("  - {} | {} | {}", short_target(&id),
            if value <= 0.0 { "unavailable" } else { "degraded or unknown" }, format_iso_utc_to_kst(&cell_str(r, 2))));
        result.identifier(id.rsplit('/').next().unwrap_or(&id));
        let at = cell_str(r, 2);
        if at > result.observed_at { result.observed_at = at; }
    }
    result.lines.push(format!("Azure service health events: {}", read[1].rows.len()));
    for r in &read[1].rows {
        result.lines.push(format!("  - {} | {} | {} | since {} | updated {}", cell_str(r, 0), cell_str(r, 1), cell_str(r, 2),
            format_iso_utc_to_kst(&cell_str(r, 3)), format_iso_utc_to_kst(&cell_str(r, 4))));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_total_of_two_kinds_says_what_it_adds() {
        let line = two_kinds_of_changes(4750, 2891).expect("a line");
        assert!(line.contains("total 7641 is NOT") && line.contains("4750 operations") && line.contains("2891 changed settings"), "{line}");
        assert_eq!((two_kinds_of_changes(5, 0), two_kinds_of_changes(0, 5)), (None, None));
    }

    #[test]
    fn acts_of_several_days_are_counted_by_day() {
        let row = |op: &str, days: &str| vec![Some(op.to_string()), Some(String::from("5")), Some(days.to_string()), Some(String::from("27"))];
        assert_eq!(acts_per_day(&[row("a/write", "12-31 5")]), None);
        let told = acts_per_day(&[row("a/write", "12-30 2, 12-31 3 (1 without success)")]).unwrap();
        assert!(told.contains("a/write: 12-30 2, 12-31 3 (1 without success)") && told.contains("2 further operations"), "{told}");
    }

    #[test]
    fn a_trend_needs_points_and_follows_them() {
        assert_eq!(trend(&[(0.0, 1.0), (1.0, 2.0)]), None);
        let line: Vec<(f64, f64)> = (0..10).map(|i| (f64::from(i), 2.0 * f64::from(i) + 1.0)).collect();
        let (slope, last) = trend(&line).expect("trend");
        assert!((slope - 2.0).abs() < 1e-9 && (last - 19.0).abs() < 1e-9);
    }

    #[test]
    fn a_deleted_resource_is_still_found_by_the_end_of_its_path() {
        let lookup = EvidenceLookup { names: vec![String::from("Gone-01")], ..EvidenceLookup::default() };
        assert!(target_condition("x", &[], &lookup).contains("IN ('gone-01')"));
        let found = [Target { id: String::from("scope/a"), name: String::from("a") }];
        assert!(target_condition("x", &found, &lookup).contains("starts_with(x, 'scope/a' || '/')"));
    }

    #[test]
    fn values_have_their_unit() {
        assert_eq!(readable("available_memory_bytes", 2_147_483_648.0), "2.00 GiB");
        assert_eq!(readable("percentage_cpu", 12.345), "12.3%");
        assert_eq!(readable("requests", 7.0), "7");
    }
}
