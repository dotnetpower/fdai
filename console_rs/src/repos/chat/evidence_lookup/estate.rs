//! Azure resources and what they depend on.

use super::properties::setting_lines;
use super::*;

/// Resources shown with every setting. More matches are listed one line each.
const DETAILED: usize = 3;

const STATE_SQL: &str = "COALESCE(NULLIF(r.properties->'properties'->>'state', ''), \
     NULLIF(r.properties->'properties'->>'status', ''), \
     r.properties->'properties'->'properties'->>'provisioningState', '')";
const NAME_SQL: &str = "COALESCE(NULLIF(r.properties->>'name', ''), r.id)";
const OBSERVED_SQL: &str = "to_char(r.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

/// The resource that a name is, not a child whose path contains it.
fn name_match_sql(names: &[String]) -> String {
    let list = sql_list(names);
    format!(
        "(lower(r.properties->>'name') IN ({list}) OR lower(r.id) IN ({list}) \
          OR regexp_replace(lower(r.id), '^.*/', '') IN ({list}))"
    )
}

/// The type, group and state conditions of the lookup, starting with ` AND`, or empty.
fn filter_sql(lookup: &EvidenceLookup) -> String {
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
    let states: Vec<&str> = lookup
        .states
        .iter()
        .filter_map(|s| match s.as_str() {
            "running" => Some("running|ready|started|online"),
            "stopped" => Some("stopped|deallocated|paused|offline"),
            "failed" => Some("failed|degraded|unhealthy|error|disconnected"),
            _ => None,
        })
        .collect();
    if !states.is_empty() {
        out.push_str(&format!(" AND lower({STATE_SQL}) ~ '{}'", states.join("|")));
    }
    out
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
        filter_sql(&EvidenceLookup { resource_groups: lookup.resource_groups.clone(), ..EvidenceLookup::default() }),
    );
    db.query_single_readonly(&sql)
        .await
        .map(|r| r.rows.iter().map(|row| Target { id: cell_str(row, 0), name: cell_str(row, 1) }).collect())
        .unwrap_or_default()
}

/// Names of the inventory that are spelled like `name`, best first.
async fn similar_names(db: &DbHandle, name: &str) -> Vec<String> {
    let literal = pg_quote_literal(&name.to_ascii_lowercase());
    let sql = format!(
        // fdai-ignore: fdai.rust.sql-format-string reason=the name is a quoted literal
        "SELECT n, max(similarity(n, {literal})) FROM (SELECT lower(r.properties->>'name') AS n \
         FROM ontology_resource r WHERE r.object_type = 'Resource') s \
         WHERE similarity(n, {literal}) > 0.45 GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 5"
    );
    db.query_single_readonly(&sql)
        .await
        .map(|r| r.rows.iter().map(|row| cell_str(row, 0)).collect())
        .unwrap_or_default()
}

pub(super) async fn resources(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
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
            filter_sql(&EvidenceLookup {
                resource_groups: lookup.resource_groups.clone(),
                ..EvidenceLookup::default()
            })
        )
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
    let Ok(read) = db.query_many_readonly(&[&rows_sql, &groups_sql, &by_group_sql]).await else {
        return result.failed();
    };
    let rows = read.first().map(|r| r.rows.clone()).unwrap_or_default();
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
    for (i, r) in rows.iter().enumerate() {
        let (id, name, kind, place, group, state, at) = (
            cell_str(r, 0), cell_str(r, 1), cell_str(r, 2), cell_str(r, 3),
            cell_str(r, 4), cell_str(r, 5), cell_str(r, 6),
        );
        let state = if state.is_empty() { String::from("not recorded") } else { state.replace("PowerState/", "") };
        let observed = if rows.len() <= 12 {
            format!(" | observed {}", format_iso_utc_to_kst(&at))
        } else {
            String::new()
        };
        result.lines.push(format!(
            "{}. {name} | {kind} | resource group {} | {place} | state {state}{observed}",
            after + 1 + i64::try_from(i).unwrap_or(0),
            if group.is_empty() { "-" } else { &group },
        ));
        for x in [&name, &kind, &group, &id] {
            result.identifier(x);
        }
        if at > result.observed_at {
            result.observed_at = at;
        }
        result.resource_ids.push(id);
    }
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
