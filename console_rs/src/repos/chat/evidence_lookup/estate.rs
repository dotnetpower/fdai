// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Azure resources and what they depend on.

use super::properties::{asked_settings, setting_lines};
use super::*;
use std::collections::HashMap;
use crate::repos::{governance::access_rights, overview::{connected_subscriptions, state_reads::{SettingsReads, StateReads}}, resource_kinds};

/// Resources shown with every setting. More matches are listed one line each.
const DETAILED: usize = 3;

/// Resources whose settings are read to count their values. A larger estate gets no such count.
const COUNTED_SETTINGS: usize = 5_000;

/// How many resources have which value of a setting.
fn setting_counts(resources: &[Value], name: &str) -> String {
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for resource in resources {
        let value = asked_settings(resource, &[name.to_string()])
            .first()
            .and_then(|s| s.split_once('=').map(|(_, value)| value.to_string()))
            .unwrap_or_else(|| String::from("not recorded"));
        *counts.entry(value).or_default() += 1;
    }
    let mut counts: Vec<(String, usize)> = counts.into_iter().collect();
    if counts.len() > 15 {
        let recorded = resources.len() - counts.iter().find(|(v, _)| v == "not recorded").map_or(0, |(_, n)| *n);
        return format!("Values of {name}: recorded for {recorded} of {}, with too many different values for a count of each.", resources.len());
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let counts: Vec<String> = counts.iter().map(|(value, n)| format!("{} {n}", value.chars().take(80).collect::<String>())).collect();
    format!("Complete count by {name}, over all {} resources and not only the listed ones: {}", resources.len(), counts.join("; "))
}

const STATE_SQL: &str = "COALESCE(NULLIF(r.properties->'properties'->>'state', ''), \
     NULLIF(r.properties->'properties'->>'status', ''), \
     r.properties->'properties'->'properties'->>'provisioningState', '')";
pub(super) const NAME_SQL: &str = "COALESCE(NULLIF(r.properties->>'name', ''), r.id)";
pub(super) const OBSERVED_SQL: &str = "to_char(r.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

const RUNNING: &str = "running|ready|started|online";
const STOPPED: &str = "stopped|deallocated|paused|offline";

/// Said for a state that was not read from Azure lately. It would sound like the present otherwise.
fn late_note(reads: &StateReads, id: &str) -> &'static str {
    if reads.is_late(id) {
        " (collection is LATE for this subscription: the state can have changed since. Say so, and never say that it runs or is stopped now)"
    } else {
        ""
    }
}

/// How many resources with an asked setting are listed out of a longer list.
const NAMED_HOLDERS: usize = 80;

/// Settings that do not come with the resource itself.
const HOURLY: [&str; 9] = [
    "backup_enabled", "expiry_next", "expiry_never_count", "diagnostic_settings", "blob_soft_delete_enabled", "blob_versioning_enabled",
    "tde_enabled", "audit_enabled", "age_days",
];

/// Settings older than this can have changed without a trace here.
pub(super) const SETTINGS_LATE_SECS: i64 = 15 * 60;

/// The subscriptions that a count stands for when the question names no resource. One that FDAI could never
/// read has no row, so the rows alone do not show that it is missing.
async fn subscriptions_in_scope(db: &DbHandle, lookup: &EvidenceLookup) -> Vec<PlanSubscription> {
    if !lookup.names.is_empty() || !lookup.resource_groups.is_empty() {
        return Vec::new();
    }
    if !lookup.subscriptions.is_empty() {
        return lookup.subscriptions.clone();
    }
    subscriptions_of(&Value::Array(connected_subscriptions(db).await.unwrap_or_default()))
}

/// Notes how old the records of `scopes` are, the subscriptions of every counted row, and of those the question
/// is about. A record that holds all that was asked is settled only when all of it is known to be fresh.
pub(super) async fn mark_age(db: &DbHandle, result: &mut LookupResult, whole: bool, scopes: &[String], asked: &[PlanSubscription]) {
    let all: BTreeSet<&str> = scopes.iter().map(String::as_str).chain(asked.iter().map(|one| one.scope.as_str())).collect();
    if all.is_empty() {
        return;
    }
    let (reads, states) = tokio::join!(SettingsReads::load(db), StateReads::load(db));
    let never: Vec<&str> = asked.iter().filter(|one| reads.never_read(&one.scope)).map(|one| one.name.as_str()).collect();
    if !never.is_empty() {
        result.lines.push(format!(
            "FDAI has not read these subscriptions completely so far, so what lies there is missing in the numbers and lists above: {}. Say so.", never.join(", ")
        ));
        never.iter().for_each(|name| result.identifier(name));
    }
    let age = reads.age(all.iter().copied());
    result.is_late |= age.is_some_and(|secs| secs > SETTINGS_LATE_SECS) || all.iter().any(|scope| states.is_late(scope));
    result.all_read = age.is_some() && !result.is_late;
    result.settled = whole && result.all_read;
}

/// The resource that a name is, not a child whose path contains it.
pub(super) fn name_match_sql(names: &[String]) -> String {
    let list = sql_list(names);
    format!(
        "(lower(r.properties->>'name') IN ({list}) OR lower(r.id) IN ({list}) \
          OR regexp_replace(lower(r.id), '^.*/', '') IN ({list}))"
    )
}

/// The type, group and state conditions of the lookup, starting with ` AND`, or empty.
pub(super) fn filter_sql(lookup: &EvidenceLookup) -> String {
    let mut out = String::new();
    if !lookup.types.is_empty() {
        out.push_str(&format!(" AND lower(r.properties->>'type') IN ({})", sql_list(&lookup.types)));
    }
    if !lookup.excluded_types.is_empty() {
        out.push_str(&format!(
            " AND lower(COALESCE(r.properties->>'type', '')) NOT IN ({})",
            sql_list(&lookup.excluded_types)
        ));
    }
    if !lookup.resource_groups.is_empty() {
        out.push_str(&format!(
            " AND lower(split_part(r.id, '/', 3)) IN ({})",
            sql_list(&lookup.resource_groups)
        ));
    }
    out.push_str(&subscription_sql(lookup, "r.id"));
    let states: Vec<&str> = lookup
        .states
        .iter()
        .filter_map(|s| match s.as_str() {
            "running" => Some(RUNNING),
            "stopped" => Some(STOPPED),
            "failed" => Some("failed|degraded|unhealthy|error|disconnected"),
            _ => None,
        })
        .collect();
    if !states.is_empty() {
        out.push_str(&format!(" AND lower({STATE_SQL}) ~ '{}'", states.join("|")));
    }
    out
}

/// The asked types that never record whether something runs, with their counts, and whether another
/// asked type does. A network rule or an address is only "created", so asking for the running ones
/// finds none, and that zero says nothing about how many exist. `None` when the read failed.
async fn types_without_run_state(db: &DbHandle, lookup: &EvidenceLookup) -> Option<(Vec<(String, i64)>, bool)> {
    let all = filter_sql(&EvidenceLookup { states: Vec::new(), ..lookup.clone() });
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT lower(r.properties->>'type'), count(*), count(*) FILTER (WHERE lower({STATE_SQL}) ~ '{RUNNING}|{STOPPED}') \
         FROM ontology_resource r WHERE r.object_type = 'Resource'{all} GROUP BY 1 ORDER BY 2 DESC, 1"
    );
    let read = db.query_single_readonly(&sql).await.ok()?;
    let (without, with): (Vec<_>, Vec<_>) = read.rows.iter().partition(|r| cell_i64(r, 2) == Some(0));
    Some((without.iter().map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0))).collect(), !with.is_empty()))
}

/// Existing resources for the names of a lookup.
pub(super) async fn targets(db: &DbHandle, lookup: &EvidenceLookup) -> Vec<Target> {
    if lookup.names.is_empty() {
        return Vec::new();
    }
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT r.id, {NAME_SQL} FROM ontology_resource r WHERE r.object_type = 'Resource' AND {}{} \
         ORDER BY r.id LIMIT 40",
        name_match_sql(&lookup.names),
        filter_sql(&lookup.place()),
    );
    db.query_single_readonly(&sql)
        .await
        .map(|r| r.rows.iter().map(|row| Target { id: cell_str(row, 0), name: cell_str(row, 1) }).collect())
        .unwrap_or_default()
}

/// The named resources that were deleted or do not run. Without this a deleted application has "no errors".
/// `None` when all of them run, when none is known, or when the records could not be read.
pub(super) async fn gone_or_stopped(db: &DbHandle, lookups: &[EvidenceLookup]) -> Option<LookupResult> {
    let mut names: Vec<String> = lookups.iter().flat_map(|l| &l.names).map(|n| n.to_ascii_lowercase()).collect();
    names.sort();
    names.dedup();
    names.truncate(10);
    if names.is_empty() {
        return None;
    }
    let list = sql_list(&names);
    let known = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT regexp_replace(lower(r.id), '^.*/', ''), lower({NAME_SQL}), lower({STATE_SQL}), {OBSERVED_SQL}, split_part(r.id, '/', 3), r.id \
         FROM ontology_resource r WHERE r.object_type = 'Resource' AND {} ORDER BY r.id LIMIT 40",
        name_match_sql(&names)
    );
    let target = "regexp_replace(lower(COALESCE(c.properties->>'target_resource_id', '')), '^.*/', '')";
    let deleted = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT DISTINCT ON (1) {target}, COALESCE(c.properties->>'effective_at', ''), COALESCE(c.properties->>'changed_by', '') \
         FROM ontology_resource c WHERE c.object_type = 'Change' AND COALESCE(c.properties->>'change_type', '') <> '' \
         AND c.properties->>'change_type' = 'delete' AND {target} IN ({list}) ORDER BY 1, 2 DESC"
    );
    let statements = [known.as_str(), deleted.as_str()];
    let (read, reads) = tokio::join!(db.query_many_readonly(&statements), StateReads::load(db));
    let read = read.ok()?;
    let mut result = LookupResult::new(
        &EvidenceLookup { source: String::from("resource"), ..EvidenceLookup::default() },
        String::from("whether the named resources still exist and run"),
    );
    let stopped = |state: &str| STOPPED.split('|').any(|word| state.contains(word));
    for r in read[0].rows.iter().filter(|r| stopped(&cell_str(r, 2))) {
        result.lines.push(format!(
            "- {} (resource group {}) does NOT run: its state is {}{}. It opens no connection, answers no request and writes no logs until it is started. When the question is whether it works or reaches something, or about its errors, say this first.",
            cell_str(r, 1), cell_str(r, 4), cell_str(r, 2), late_note(&reads, &cell_str(r, 5))
        ));
        result.identifier(&cell_str(r, 1));
        let checked = reads.checked_at(&cell_str(r, 5)).map_or_else(|| cell_str(r, 3), String::from);
        result.observed_at = result.observed_at.max(checked);
    }
    let exists = |name: &str| read[0].rows.iter().any(|r| cell_str(r, 0) == name || cell_str(r, 1) == name);
    for r in read[1].rows.iter().filter(|r| !exists(&cell_str(r, 0))) {
        let who = cell_str(r, 2);
        result.lines.push(format!(
            "- {} was DELETED at {}{} and is no longer in the inventory. Say this first. That there are no logs, errors or values after that time does not mean that it is healthy. Records from before describe a resource that is gone.",
            cell_str(r, 0), format_iso_utc_to_kst(&cell_str(r, 1)), if who.is_empty() { String::new() } else { format!(" by {who}") }
        ));
        result.identifier(&cell_str(r, 0));
        result.identifier(&who);
        result.observed_at = result.observed_at.max(cell_str(r, 1));
    }
    result.listed = result.lines.len();
    result.total = i64::try_from(result.listed).ok().filter(|n| *n > 0);
    result.total.is_some().then_some(result)
}

/// Names of the inventory that are spelled like `name`, best first.
async fn similar_names(db: &DbHandle, name: &str) -> Vec<String> {
    let literal = pg_quote_literal(&name.to_ascii_lowercase());
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the name is a quoted literal
        "SELECT n, max(similarity(n, {literal})) FROM (SELECT lower(r.properties->>'name') AS n \
         FROM ontology_resource r WHERE {}) s \
         WHERE similarity(n, {literal}) > 0.45 GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 5",
        resource_kinds::of("r", resource_kinds::WITH_PARTS_SQL)
    );
    db.query_single_readonly(&sql)
        .await
        .map(|r| r.rows.iter().map(|row| cell_str(row, 0)).collect())
        .unwrap_or_default()
}

/// Every access right as one phrase, by the ID of its row.
async fn rights_by_id(db: &DbHandle) -> HashMap<String, String> {
    let read = access_rights::fetch_rights_with_names(db).await.unwrap_or_default();
    let items = read["items"].as_array().cloned().unwrap_or_default();
    items.iter().map(|r| (r["id"].as_str().unwrap_or_default().to_string(), access_rights::phrase(r))).collect()
}

/// The access rights behind an ID: of one role assignment, or of the principal that has them. `None`
/// when no name of the lookup is such an ID.
async fn rights_of_id(db: &DbHandle, lookup: &EvidenceLookup) -> Option<LookupResult> {
    let ids: Vec<&str> = lookup.names.iter().map(|n| n.rsplit('/').next().unwrap_or(n)).filter(|n| crate::account_profile::is_uuid(n)).collect();
    if ids.is_empty() {
        return None;
    }
    let read = access_rights::fetch_rights_with_names(db).await.ok()?;
    let found: Vec<&Value> = read["items"].as_array()?.iter().filter(|r| ids.iter().any(|id| access_rights::is_of(r, id))).collect();
    let mut result = LookupResult::new(lookup, format!("access rights behind the ID {}", ids.join(", ")));
    if found.is_empty() {
        return None;
    }
    result.lines.push(String::from(
        "This ID is no resource. It belongs to access rights (role assignments). Answer who has which role where, with the name first and the ID only as a detail.",
    ));
    for (i, r) in found.iter().enumerate().take(LISTED_ROWS) {
        result.lines.push(format!("{}. {}", i + 1, access_rights::phrase(r)));
        for key in ["who", "role", "principal_id"] {
            result.identifier(r[key].as_str().unwrap_or_default());
        }
        result.resource_ids.push(r["id"].as_str().unwrap_or_default().to_string());
    }
    for id in ids {
        result.identifier(id);
    }
    result.total = i64::try_from(found.len()).ok();
    result.listed = result.resource_ids.len();
    Some(result)
}

pub(super) async fn resources(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    if let Some(rights) = rights_of_id(db, lookup).await {
        return rights;
    }
    let asks_run_state = lookup.states.iter().any(|s| matches!(s.as_str(), "running" | "stopped"));
    if asks_run_state && lookup.names.is_empty() && !lookup.types.is_empty() {
        let Some((without, others_have_it)) = types_without_run_state(db, lookup).await else {
            return LookupResult::new(lookup, format!("of type {}", lookup.types.join(", "))).failed();
        };
        if !without.is_empty() {
            let named = without.iter().map(|(kind, n)| format!("{kind} {n}")).collect::<Vec<_>>().join("; ");
            let (mut result, note) = if others_have_it {
                (matching_resources(db, lookup).await, "They are NOT in the total. Name them with their own counts.")
            } else {
                let all = EvidenceLookup { states: Vec::new(), ..lookup.clone() };
                (matching_resources(db, &all).await, "So the total below counts ALL of them. Give this total.")
            };
            if result.total.is_some() {
                result.lines.insert(0, format!(
                    "No running or stopped state is recorded for these types: {named}. {note} Never say that none of them is running, stopped or in use: that is not measured, and it is not zero."
                ));
                for (kind, _) in &without {
                    result.identifier(kind);
                }
            }
            return result;
        }
    }
    matching_resources(db, lookup).await
}

/// From where a container app can be reached. Its own setting does not tell: "external" means outside of its
/// environment, and an environment can be closed to the Internet.
fn way_in(app: &Value, environment: Option<&Value>) -> String {
    let ingress = &app["properties"]["configuration"]["ingress"];
    if !ingress.is_object() {
        return String::from("reachable from nowhere: it has no ingress");
    }
    if ingress["external"] != true {
        return String::from("reachable only from apps of its own environment");
    }
    let allowed = if ingress["ipSecurityRestrictions"].as_array().is_some_and(|all| !all.is_empty()) { ", and its list of IP rules limits who" } else { "" };
    let Some(environment) = environment.map(|e| &e["properties"]).filter(|e| e.is_object()) else {
        return String::from("its ingress is external, but whether its environment is open to the Internet is not recorded: say that this is unknown");
    };
    if environment["vnetConfiguration"]["internal"] == true {
        return format!("NOT reachable from the Internet: its environment is internal, so external=true means only from its virtual network and networks connected to it{allowed}");
    }
    if environment["publicNetworkAccess"].as_str().is_some_and(|access| access.eq_ignore_ascii_case("disabled")) {
        return format!("NOT reachable from the Internet: public access of its environment is off, only private endpoints reach it{allowed}");
    }
    format!("reachable from the Internet by its settings{allowed}")
}

async fn ways_in(db: &DbHandle, rows: &[Vec<Option<String>>]) -> HashMap<String, String> {
    let apps: Vec<String> = rows.iter().filter(|r| cell_str(r, 2) == "compute.container-app").map(|r| pg_quote_literal(&cell_str(r, 0))).collect();
    if apps.is_empty() {
        return HashMap::new();
    }
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT r.id, (r.properties->'properties')::text, (SELECT (e.properties->'properties')::text FROM ontology_link l \
         JOIN ontology_resource e ON e.id = l.to_id AND e.properties->>'type' = 'compute.container-app-environment' \
         WHERE l.from_id = r.id LIMIT 1) FROM ontology_resource r WHERE r.id IN ({})",
        apps.join(", ")
    );
    let read = |row: &[Option<String>], at: usize| serde_json::from_str::<Value>(&cell_str(row, at)).ok();
    db.query_single_readonly(&sql).await.map(|r| r.rows.iter().filter_map(|row| Some((cell_str(row, 0), way_in(&read(row, 1)?, read(row, 2).as_ref())))).collect()).unwrap_or_default()
}

async fn matching_resources(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut what = Vec::new();
    if !lookup.names.is_empty() {
        what.push(format!("named {}", lookup.names.join(", ")));
    }
    if !lookup.types.is_empty() {
        what.push(format!("of type {}", lookup.types.join(", ")));
    }
    if !lookup.excluded_types.is_empty() {
        what.push(format!("without type {}", lookup.excluded_types.join(", ")));
    }
    if !lookup.resource_groups.is_empty() {
        what.push(format!("in resource group {}", lookup.resource_groups.join(", ")));
    }
    if !lookup.subscriptions.is_empty() {
        what.push(format!("in subscription {}", lookup.subscriptions.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if !lookup.states.is_empty() {
        what.push(format!("in state {}", lookup.states.join(", ")));
    }
    let what = if what.is_empty() { String::from("all Azure resources") } else { what.join(" ") };
    let mut result = LookupResult::new(lookup, what);

    // A type or state next to a name is the model's reading of it. The exact name decides.
    let condition = if lookup.names.is_empty() {
        format!("true{}", filter_sql(lookup))
    } else {
        format!(
            "{}{}",
            name_match_sql(&lookup.names),
            filter_sql(&lookup.place())
        )
    };
    // Without a name or a type, the number is the one of the screens: no access right, and no part of
    // another resource unless it has a problem. An asked type is counted whole.
    let everything = lookup.names.is_empty() && lookup.types.is_empty();
    let whole = condition.clone();
    let condition = if everything {
        format!("{condition} AND {}", resource_kinds::of("r", resource_kinds::COUNTED_SQL))
    } else {
        condition
    };
    let after = lookup.after;
    let rows_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT r.id, {NAME_SQL}, COALESCE(r.properties->>'type', ''), \
         COALESCE(r.properties->>'location', ''), split_part(r.id, '/', 3), {STATE_SQL}, \
         {OBSERVED_SQL}, count(*) OVER () FROM ontology_resource r \
         WHERE r.object_type = 'Resource' AND {condition} ORDER BY 3, 2, 1 LIMIT {LISTED_ROWS} OFFSET {after}"
    );
    let groups_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT COALESCE(r.properties->>'type', '(no type)'), lower({STATE_SQL}), count(*) \
         FROM ontology_resource r WHERE r.object_type = 'Resource' AND {condition} \
         GROUP BY 1, 2 ORDER BY 3 DESC, 1"
    );
    let by_group_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT CASE WHEN split_part(r.id, '/', 2) = 'resource-group' THEN split_part(r.id, '/', 3) \
         ELSE '(no resource group)' END, count(*) FROM ontology_resource r \
         WHERE r.object_type = 'Resource' AND {condition} GROUP BY 1 ORDER BY 2 DESC, 1"
    );
    let left_out_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT count(*) FILTER (WHERE {right}), count(*) FILTER (WHERE NOT {right}) FROM ontology_resource r \
         WHERE {everything} AND r.object_type = 'Resource' AND {whole} AND NOT {counted}",
        right = resource_kinds::of("r", resource_kinds::RIGHT_SQL),
        counted = resource_kinds::of("r", resource_kinds::COUNTED_SQL)
    );
    let scopes_sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
        "SELECT DISTINCT split_part(r.id, '/', 1) FROM ontology_resource r WHERE r.object_type = 'Resource' AND {condition}"
    );
    let Ok(read) = db.query_many_readonly(&[&rows_sql, &groups_sql, &by_group_sql, &left_out_sql, &scopes_sql]).await else {
        return result.failed();
    };
    let left_out = |i: usize| read.get(3).and_then(|r| r.rows.first()).and_then(|r| cell_i64(r, i)).unwrap_or(0);
    let (rights, parts) = (left_out(0), left_out(1));
    let rows = read.first().map(|r| r.rows.clone()).unwrap_or_default();
    // A long list shows only a part of the counted rows, and another part can be older.
    let scopes: Vec<String> = read.get(4).map(|r| r.rows.iter().map(|row| cell_str(row, 0)).collect()).unwrap_or_default();
    let asked = subscriptions_in_scope(db, lookup).await;
    // The groups are never cut or skipped, so their sum is the total also past the end of the list.
    let total: i64 = read.get(1).map_or(0, |r| r.rows.iter().filter_map(|g| cell_i64(g, 2)).sum());
    result.total = Some(total);
    result.listed = rows.len();
    result.skipped = after;
    if after > 0 && rows.is_empty() && total > 0 {
        return result;
    }
    if rows.is_empty() {
        for name in &lookup.names {
            let similar = similar_names(db, name).await;
            if similar.is_empty() {
                result.lines.push(format!(
                    "- No resource in the current inventory has the name {name}, and no name is spelled like it."
                ));
            } else {
                result.lines.push(format!(
                    "- No resource has the exact name {name}. Names spelled like it: {}. Say that you did not find the exact name and name the closest one. Do not present it as the asked resource without saying so.",
                    similar.join(", ")
                ));
                let near = EvidenceLookup { names: similar[..1].to_vec(), ..lookup.clone() };
                let close = Box::pin(resources(db, &near)).await;
                result.lines.push(format!("  Closest name {}:", similar[0]));
                result.lines.extend(close.lines);
                for id in &close.identifiers {
                    result.identifier(id);
                }
                result.observed_at = close.observed_at;
                result.resource_ids = close.resource_ids;
            }
            for s in &similar {
                result.identifier(s);
            }
            result.identifier(name);
        }
        mark_age(db, &mut result, false, &scopes, &asked).await;
        return result;
    }
    let same_name = !lookup.names.is_empty() && {
        let mut names: Vec<String> = rows.iter().map(|r| cell_str(r, 1).to_ascii_lowercase()).collect();
        names.sort();
        let all = names.len();
        names.dedup();
        names.len() < all
    };
    if same_name {
        result.lines.push(format!(
            "SEVERAL RESOURCES SHARE THIS NAME ({total}). Say so first, show each with its resource group, and ask which one is meant if the answer differs between them. Never pick one silently."
        ));
    }
    if rights + parts > 0 {
        result.lines.push(format!(
            "Not in the total, as on the screens: {parts} parts of other resources (such as subnets and private DNS links) and {rights} access rights (role assignments). They are no resources of their own. Say this only when the question is about them or about why two numbers differ."
        ));
    }
    if total > 3 {
        let kinds = read.get(1).map(|r| r.rows.clone()).unwrap_or_default();
        result.lines.push(format!(
            "Complete count by type and state: {}",
            kinds
                .iter()
                .map(|r| {
                    let state = cell_str(r, 1).replace("powerstate/", "");
                    let state = if state.is_empty() { String::from("no state recorded") } else { state };
                    format!("{} [{state}] {}", cell_str(r, 0), cell_i64(r, 2).unwrap_or(0))
                })
                .collect::<Vec<_>>()
                .join("; ")
        ));
        let groups = read.get(2).map(|r| r.rows.clone()).unwrap_or_default();
        result.lines.push(format!(
            "Complete count by resource group: {}",
            groups
                .iter()
                .map(|r| format!("{} {}", cell_str(r, 0), cell_i64(r, 1).unwrap_or(0)))
                .collect::<Vec<_>>()
                .join("; ")
        ));
        for r in &groups {
            result.identifier(&cell_str(r, 0));
        }
        // One type is split by state, several types by type, unless the question names the split.
        let by_state = kinds.iter().map(|r| cell_str(r, 0)).collect::<BTreeSet<_>>().len() == 1;
        let bars = if lookup.group_by == "group" { &groups } else { &kinds };
        let count_at = if lookup.group_by == "group" { 1 } else { 2 };
        for r in bars {
            let label = if lookup.group_by != "group" && (by_state || lookup.group_by == "state") {
                match cell_str(r, 1).replace("powerstate/", "") { s if s.is_empty() => String::from("-"), s => s }
            } else {
                cell_str(r, 0)
            };
            let n = cell_i64(r, count_at).unwrap_or(0);
            match result.groups.iter_mut().find(|(known, _)| *known == label) {
                Some(entry) => entry.1 += n,
                None => result.groups.push((label, n)),
            }
        }
        result.groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for r in &kinds {
            result.identifier(&cell_str(r, 0));
        }
    }
    let mut held = std::collections::BTreeMap::new();
    let (mut hourly, mut holders_listed) = (false, false);
    let mut counted = total <= i64::try_from(rows.len()).unwrap_or(0);
    if !lookup.settings.is_empty() {
        let sql = format!(
            // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
            "SELECT r.id, r.properties::text FROM ontology_resource r WHERE r.id IN ({})",
            rows.iter().map(|r| pg_quote_literal(&cell_str(r, 0))).collect::<Vec<_>>().join(", ")
        );
        let Ok(read) = db.query_single_readonly(&sql).await else { return result.failed() };
        for row in &read.rows {
            let all: Value = serde_json::from_str(&cell_str(row, 1)).unwrap_or(Value::Null);
            held.insert(cell_str(row, 0), asked_settings(&all, &lookup.settings));
        }
        result.settings_unheld = held.values().all(Vec::is_empty);
        result.lines.push(format!(
            "Settings that were read for each resource: {}. \"not recorded\" means that FDAI did not collect it there, never that it is off or on.",
            lookup.settings.join(", ")
        ));
        // Azure keeps them apart from the resource, so the collector reads them less often.
        hourly = lookup.settings.iter().any(|name| HOURLY.contains(&name.as_str())) && held.values().any(|values| !values.is_empty());
        if hourly {
            result.lines.push(format!("Of these settings, {} are read about once an hour. They can be up to some hours older than the time of the check: say so when it matters.", HOURLY.join(", ")));
        }
        let asks = |name: &str| lookup.settings.iter().any(|one| one == name);
        if asks("backup_enabled") {
            result.lines.push(String::from("backup_enabled=false means: no backup in the subscriptions that FDAI reads. A vault in another place is not seen, so say it in these words."));
        }
        if asks("expiry_next") {
            result.lines.push(String::from("expiry_next holds dates only. FDAI does not store the names of secrets, so which secret ends on a date is read in Azure."));
        }
        if total > i64::try_from(rows.len()).unwrap_or(0) {
            // Counting a setting in the listed part would give a number that is too small.
            let sql = format!(
                // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
                "SELECT r.properties::text, r.id, {NAME_SQL}, COALESCE(r.properties->>'type', '') FROM ontology_resource r \
                 WHERE r.object_type = 'Resource' AND {condition} ORDER BY 4, 3, 2 LIMIT {COUNTED_SETTINGS}"
            );
            let Ok(read) = db.query_single_readonly(&sql).await else { return result.failed() };
            counted = i64::try_from(read.rows.len()).unwrap_or(0) == total;
            if counted {
                let all: Vec<Value> = read.rows.iter().map(|r| serde_json::from_str(&cell_str(r, 0)).unwrap_or(Value::Null)).collect();
                result.lines.extend(lookup.settings.iter().map(|name| setting_counts(&all, name)));
                // The first rows of a long list often are of types that have no such setting.
                let holders: Vec<(usize, Vec<String>)> = all.iter().map(|one| asked_settings(one, &lookup.settings)).enumerate().filter(|(_, values)| !values.is_empty()).collect();
                result.settings_unheld = holders.is_empty();
                if (1..=NAMED_HOLDERS).contains(&holders.len()) {
                    result.lines.push(format!("The {} of them that hold such a setting, complete. The others hold none of it, so nothing is known about them:", holders.len()));
                    for (at, values) in &holders {
                        let (id, name, kind) = (cell_str(&read.rows[*at], 1), cell_str(&read.rows[*at], 2), cell_str(&read.rows[*at], 3));
                        result.lines.push(format!("- {} | {kind} | {}", short_target(&id), values.join(", ")));
                        result.identifier(&name);
                    }
                    (result.listed, holders_listed) = (holders.len(), true);
                }
            }
        }
    }
    // An access right has only an ID as its name, so it is listed as who may do what where.
    let who = if rows.iter().any(|r| resource_kinds::is_right_type(&cell_str(r, 2))) {
        rights_by_id(db).await
    } else {
        HashMap::new()
    };
    // A row is written only when the resource changes, so its own time is no time of a check.
    let reads = StateReads::load(db).await;
    let mut oldest_check = String::new();
    let of_rows: Vec<(String, String)> = rows.iter().map(|r| (cell_str(r, 0), cell_str(r, 2))).collect();
    // Who uses something is no part of a question about everything.
    let of_rows = if everything { Vec::new() } else { of_rows };
    let (ways, used) = tokio::join!(ways_in(db, &rows), usage::of(db, &condition, &of_rows, !lookup.names.is_empty()));
    let used = used.unwrap_or_default();
    result.links_hold = used.is_whole;
    result.lines.extend(used.lines);
    // The way in and the users often are the answer, also when a setting was asked by a wrong name.
    result.settings_unheld &= !rows.iter().all(|r| ways.contains_key(&cell_str(r, 0)) || used.of.contains_key(&cell_str(r, 0)));
    for (i, r) in rows.iter().enumerate() {
        let (id, name, kind, place, group, state, at) = (
            cell_str(r, 0), cell_str(r, 1), cell_str(r, 2), cell_str(r, 3),
            cell_str(r, 4), cell_str(r, 5), cell_str(r, 6),
        );
        let name = who.get(&id).cloned().unwrap_or(name);
        let state = if state.is_empty() { String::from("not recorded") } else { state.replace("PowerState/", "") };
        let checked = reads.checked_at(&id).unwrap_or_default();
        result.is_late |= reads.is_late(&id);
        if !checked.is_empty() && (oldest_check.is_empty() || checked < oldest_check.as_str()) {
            oldest_check = checked.to_string();
        }
        let observed = match (rows.len() <= 12, checked.is_empty()) {
            (false, _) => String::new(),
            (true, true) => format!(" | observed {}", format_iso_utc_to_kst(&at)),
            (true, false) => format!(
                " | state last checked {} | last change seen {}",
                format_iso_utc_to_kst(checked), format_iso_utc_to_kst(&at)
            ),
        };
        let line = format!(
            "{}. {name} | {kind} | resource group {} | {place} | state {state}{}{}{}{observed}",
            after + 1 + i64::try_from(i).unwrap_or(0),
            if group.is_empty() { "-" } else { &group },
            late_note(&reads, &id),
            match held.get(&id) {
                None => String::new(),
                Some(values) if values.is_empty() => String::from(" | settings not recorded"),
                Some(values) => format!(" | {}", values.join(", ")),
            },
            ways.get(&id).or_else(|| used.of.get(&id)).map(|said| format!(" | {said}")).unwrap_or_default(),
        );
        result.lines.extend((!holders_listed).then_some(line));
        for x in [&name, &kind, &group, &id] {
            result.identifier(x);
        }
        if at > result.observed_at {
            result.observed_at = at;
        }
        result.resource_ids.push(id);
    }
    if !oldest_check.is_empty() {
        result.observed_at = oldest_check;
    }
    // The names of a private endpoint stand in a zone that is a resource of its own. Without a type or name,
    // other kinds can have the setting under another name.
    let elsewhere = everything || rows.iter().any(|r| cell_str(r, 2) == "network.private-endpoint");
    let whole = counted && result.links_hold && !hourly && !elsewhere && !held.is_empty() && held.values().all(|values| values.len() == lookup.settings.len());
    mark_age(db, &mut result, whole, &scopes, &asked).await;
    if !lookup.names.is_empty() && rows.len() <= DETAILED {
        let sql = format!(
            // fdai-ignore: fdai.rust.sql-format-string reason=values are quoted literals
            "SELECT r.id, r.properties::text FROM ontology_resource r WHERE r.id IN ({}) ORDER BY 1",
            result.resource_ids.iter().map(|x| pg_quote_literal(x)).collect::<Vec<_>>().join(", ")
        );
        if let Ok(read) = db.query_single_readonly(&sql).await {
            for row in &read.rows {
                let settings: Value = serde_json::from_str(&cell_str(row, 1)).unwrap_or(Value::Null);
                result.lines.push(format!("Settings of {}:", short_target(&cell_str(row, 0))));
                result.lines.extend(setting_lines(&settings));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn an_external_app_in_an_internal_environment_is_closed_to_the_internet() {
        let app = |ingress: Value| serde_json::json!({"properties": {"configuration": {"ingress": ingress}}});
        let environment = |properties: Value| serde_json::json!({"properties": properties});
        let external = app(serde_json::json!({"external": true}));
        let internal = environment(serde_json::json!({"vnetConfiguration": {"internal": true}}));
        assert!(way_in(&external, Some(&internal)).starts_with("NOT reachable from the Internet"));
        assert!(way_in(&external, Some(&environment(serde_json::json!({"publicNetworkAccess": "Disabled"})))).starts_with("NOT reachable"));
        assert!(way_in(&external, Some(&environment(serde_json::json!({"publicNetworkAccess": "Enabled"})))).starts_with("reachable from the Internet"));
        assert!(way_in(&external, None).contains("unknown"));
        assert!(way_in(&app(serde_json::json!({"external": false})), Some(&internal)).contains("only from apps"));
        assert!(way_in(&app(Value::Null), None).contains("no ingress"));
        let limited = app(serde_json::json!({"external": true, "ipSecurityRestrictions": [{"action": "Allow"}]}));
        assert!(way_in(&limited, Some(&environment(serde_json::json!({})))).contains("IP rules"));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_way_in_comes_from_the_environment_of_the_app() {
        let graph = TestGraph::create("chat_way_in", &["web compute.container-app", "env compute.container-app-environment"], &["web depends_on env"]).await;
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', jsonb_build_object('properties', \
                   CASE id WHEN 'scope-1/web' THEN '{\"configuration\": {\"ingress\": {\"external\": true}}}'::jsonb \
                     ELSE '{\"vnetConfiguration\": {\"internal\": true}}'::jsonb END))",
            )
            .await;
        for lookup in [EvidenceLookup { names: vec![String::from("web")], ..EvidenceLookup::default() }, EvidenceLookup { types: vec![String::from("compute.container-app")], ..EvidenceLookup::default() }] {
            let found = resources(&graph.db, &EvidenceLookup { source: String::from("resource"), ..lookup }).await;
            assert!(found.lines.iter().any(|line| line.contains("NOT reachable from the Internet")), "{:?}", found.lines);
        }
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_type_without_a_run_state_is_never_counted_as_zero_running() {
        let graph = TestGraph::create(
            "chat_run_state",
            &["ip-a network.public-ip", "ip-b network.public-ip", "vm-a compute.vm", "vm-b compute.vm", "db-a postgresql-server"],
            &[],
        )
        .await;
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', \
                   CASE id WHEN 'scope-1/vm-a' THEN '{\"state\": \"PowerState/running\"}'::jsonb \
                     WHEN 'scope-1/vm-b' THEN '{\"state\": \"PowerState/deallocated\"}'::jsonb \
                     WHEN 'scope-1/db-a' THEN '{\"state\": \"Stopped\"}'::jsonb \
                     ELSE '{\"properties\": {\"provisioningState\": \"Succeeded\"}}'::jsonb END)",
            )
            .await;
        let read = |types: &[&str], state: &str| {
            let lookup = EvidenceLookup {
                source: String::from("resource"),
                types: types.iter().map(ToString::to_string).collect(),
                states: vec![state.to_string()],
                ..EvidenceLookup::default()
            };
            let db = graph.db.clone();
            async move { resources(&db, &lookup).await }
        };
        let addresses = read(&["network.public-ip"], "running").await;
        let stopped_addresses = read(&["network.public-ip"], "stopped").await;
        let machines = read(&["compute.vm"], "running").await;
        let databases = read(&["postgresql-server"], "running").await;
        let mixed = read(&["compute.vm", "network.public-ip"], "running").await;
        let failed_addresses = read(&["network.public-ip"], "failed").await;
        graph.remove().await;

        for all in [&addresses, &stopped_addresses] {
            assert_eq!((all.total, all.listed), (Some(2), 2));
            assert!(all.lines[0].contains("network.public-ip 2. So the total below counts ALL"), "{}", all.lines[0]);
            assert!(!all.what.contains("in state"), "{}", all.what);
        }
        let has_note = |r: &LookupResult| r.lines.iter().any(|l| l.contains("No running or stopped state"));
        assert_eq!((machines.total, has_note(&machines)), (Some(1), false));
        // Every database is stopped, so "none is running" is measured and stays a zero.
        assert_eq!((databases.total, has_note(&databases)), (Some(0), false));
        assert_eq!(mixed.total, Some(1));
        assert!(mixed.lines[0].contains("network.public-ip 2. They are NOT in the total"), "{}", mixed.lines[0]);
        // Whether the creation failed is recorded for every type.
        assert_eq!((failed_addresses.total, has_note(&failed_addresses)), (Some(0), false));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_deleted_or_stopped_resource_is_told_before_its_records() {
        let graph = TestGraph::create("chat_gone", &["vm-on compute.vm", "vm-off compute.vm", "vm-again compute.vm"], &[]).await;
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', jsonb_build_object('state', \
                   CASE id WHEN 'scope-1/vm-off' THEN 'Stopped' ELSE 'Running' END)); \
                 INSERT INTO ontology_resource (id, object_type, properties) SELECT 'change:' || n, 'Change', jsonb_build_object( \
                   'change_type', kind, 'target_resource_id', 'scope-1/' || target, 'changed_by', 'person-a', 'effective_at', at) \
                   FROM (VALUES (1, 'delete', 'VM-gone', '2026-12-29T07:44:10.262Z'), (2, 'delete', 'vm-gone', '2026-12-01T00:00:00Z'), \
                     (3, 'update', 'vm-changed', '2026-12-02T00:00:00Z'), (4, 'delete', 'vm-again', '2026-12-02T00:00:00Z')) v (n, kind, target, at)",
            )
            .await;
        let of = |names: &[&str]| vec![EvidenceLookup { source: String::from("log"), names: names.iter().map(ToString::to_string).collect(), ..EvidenceLookup::default() }];
        let told = gone_or_stopped(&graph.db, &of(&["vm-gone", "vm-off", "vm-on", "vm-again", "vm-changed"])).await;
        let nothing = gone_or_stopped(&graph.db, &of(&["vm-on", "vm-again", "vm-unknown"])).await;
        graph.remove().await;

        let told = told.expect("two of them");
        assert_eq!((told.total, told.lines.len()), (Some(2), 2), "{:#?}", told.lines);
        assert!(told.lines[0].contains("vm-off") && told.lines[0].contains("does NOT run: its state is stopped"), "{}", told.lines[0]);
        assert!(told.lines[1].contains("vm-gone was DELETED at 2026년 12월 29일 16:44:10 KST by person-a"), "{}", told.lines[1]);
        assert!(nothing.is_none());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_last_check_is_told_and_a_late_state_is_not_the_present() {
        let graph = TestGraph::create("chat_checked", &["vm-off compute.vm"], &[]).await;
        let set = |minutes: u32| format!(
            "UPDATE ontology_resource SET updated_at = '2026-12-01T00:00:00Z', properties = properties || '{{\"properties\": {{\"state\": \"Stopped\"}}}}'; \
             CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb); DELETE FROM state_kv; \
             INSERT INTO state_kv SELECT 'inventory-observer:state-read', jsonb_build_object('scopes_read', \
               jsonb_build_object('scope-1', (extract(epoch FROM now() - interval '{minutes} minutes') * 1000)::bigint))"
        );
        let lookup = EvidenceLookup { source: String::from("resource"), names: vec![String::from("vm-off")], ..EvidenceLookup::default() };
        let mut seen = Vec::new();
        for minutes in [0, 10] {
            graph.run(&set(minutes)).await;
            let gone = gone_or_stopped(&graph.db, std::slice::from_ref(&lookup)).await.expect("it is stopped");
            seen.push((resources(&graph.db, &lookup).await, gone));
        }
        graph.remove().await;

        for (listed, gone) in &seen {
            assert!(listed.observed_at > String::from("2026-12-02") && gone.observed_at > String::from("2026-12-02"), "the change is older than the check");
            assert!(listed.lines.iter().any(|l| l.contains("state last checked") && l.contains("last change seen 2026년 12월 1일")), "{:#?}", listed.lines);
        }
        let late = |r: &LookupResult| r.lines.iter().any(|l| l.contains("collection is LATE"));
        assert!(!late(&seen[0].0) && !late(&seen[0].1), "{:#?}", seen[0].0.lines);
        assert!(late(&seen[1].0) && late(&seen[1].1), "{:#?}", seen[1].0.lines);
    }
}
