// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Every resource of the selected scope in one short answer, for the map that shows all of them at
//! once. A resource is a few numbers here; its full record is read when somebody opens it.

use super::state_reads::StateReads;
use super::{
    build_resource_where_sql, effective_resource_state_sql, extract_rg_from_arm_id, part2_dashboard::provisioning_display,
    part2_dashboard::resource_status_display, resource_icon_of, subscription_scope_hash, ResourceFilter,
    RESOURCE_GROUP_EXPR_SQL,
};
use crate::db::{cell_i64, cell_str, DbHandle};
use serde_json::{json, Value};
use std::collections::HashMap;

/// More than this and the map says that it does not show everything.
const MOST_RESOURCES: usize = 200_000;

fn scope_where_sql(filter: &ResourceFilter<'_>) -> String {
    let scope = build_resource_where_sql(&ResourceFilter {
        subscription: filter.subscription,
        resource_group: None,
        resource_type: "all",
        status: "all",
        env: None,
        tag: None,
        search: None,
        ..filter.clone()
    });
    let kind = filter.kind_sql();
    if scope.is_empty() {
        format!("WHERE {kind}")
    } else {
        format!("{scope} AND {kind}")
    }
}

/// The filters apart from the scope as one condition. Empty when nothing is filtered.
fn match_sql(filter: &ResourceFilter<'_>) -> String {
    let sql = build_resource_where_sql(&ResourceFilter { subscription: "all", ..filter.clone() });
    sql.strip_prefix("WHERE ").map(String::from).unwrap_or_default()
}

/// One row: how many resources there are, their last change, the sum of their revisions, and the
/// positions of those that fit the filters. One statement, so the positions belong to that version.
fn summary_sql(scope_where: &str, matches: &str) -> String {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the parts are constant text and the predicate of build_resource_where_sql, which quotes every request value
    let (position, hit, shown) = if matches.is_empty() {
        ("0", "false", "NULL")
    } else {
        (
            "row_number() OVER (ORDER BY id COLLATE \"C\") - 1",
            matches,
            "string_agg(n::text, ',' ORDER BY n) FILTER (WHERE hit)",
        )
    };
    // fdai-ignore: fdai-ql/rust-sqli-format reason=both predicates come from build_resource_where_sql, which quotes every request value
    format!(
        "SELECT count(*), COALESCE(max(changed), 0), COALESCE(sum(revision), 0), {shown} FROM ( \
           SELECT {position} AS n, (extract(epoch FROM updated_at) * 1000000)::bigint AS changed, \
             COALESCE(revision, 0) AS revision, ({hit}) AS hit \
           FROM ontology_resource {scope_where}) r"
    )
}

fn list_sql(scope_where: &str) -> String {
    let state = effective_resource_state_sql();
    let limit = MOST_RESOURCES + 1;
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the predicate comes from build_resource_where_sql, which quotes every request value
    format!(
        "SELECT id, COALESCE(properties->>'name', properties->>'title', ''), \
           COALESCE(properties->>'type', object_type), \
           COALESCE(properties->'properties'->>'providerType', properties->>'provider_type', object_type), \
           COALESCE(properties->'properties'->>'subscriptionId', ''), {RESOURCE_GROUP_EXPR_SQL}, {state}, \
           COALESCE(revision, 0), (extract(epoch FROM updated_at) * 1000000)::bigint \
         FROM ontology_resource {scope_where} ORDER BY id COLLATE \"C\" LIMIT {limit}"
    )
}

/// The position of `key` in `list`, which gets it when it is new.
fn place_of<K: std::hash::Hash + Eq + Clone>(seen: &mut HashMap<K, usize>, list: &mut Vec<K>, key: K) -> usize {
    *seen.entry(key.clone()).or_insert_with(|| {
        list.push(key);
        list.len() - 1
    })
}

#[derive(Default)]
struct Listed {
    /// Start of the ID, subscription, resource group, type, icon. Resources of one type in one group share it.
    kinds: Vec<(String, String, String, String, &'static str)>,
    states: Vec<(&'static str, String)>,
    kind: Vec<usize>,
    state: Vec<usize>,
    leaf: Vec<String>,
    /// Only the names that differ from the end of the ID.
    names: serde_json::Map<String, Value>,
    changed: i64,
    revisions: i64,
}

fn listed(rows: &[Vec<Option<String>>], reads: &StateReads) -> Listed {
    let mut out = Listed::default();
    let (mut kinds_seen, mut states_seen) = (HashMap::new(), HashMap::new());
    for row in rows {
        let id = cell_str(row, 0);
        let (name, rtype, provider_type) = (cell_str(row, 1), cell_str(row, 2), cell_str(row, 3));
        let (head, leaf) = id.rfind('/').map_or(("", id.as_str()), |at| id.split_at(at + 1));
        let first = id.split('/').next().unwrap_or("");
        let subscription_id = cell_str(row, 4);
        let subscription = if first.starts_with("scope-") {
            first.to_ascii_lowercase()
        } else if subscription_id.is_empty() {
            String::new()
        } else {
            subscription_scope_hash(&subscription_id)
        };
        let mut group = cell_str(row, 5);
        if group.is_empty() {
            group = extract_rg_from_arm_id(&id).unwrap_or_default();
        }
        let raw_state = cell_str(row, 6);
        let status = resource_status_display("Resource", &rtype, &raw_state, reads.is_late(&id)).0;
        let icon = resource_icon_of(&id, &rtype, &provider_type, "Resource");
        if !name.is_empty() && name != leaf {
            out.names.insert(out.leaf.len().to_string(), json!(name));
        }
        out.kind.push(place_of(&mut kinds_seen, &mut out.kinds, (head.to_string(), subscription, group, rtype, icon)));
        out.state.push(place_of(&mut states_seen, &mut out.states, (status, provisioning_display(status, &raw_state))));
        out.leaf.push(leaf.to_string());
        out.revisions += cell_i64(row, 7).unwrap_or(0);
        out.changed = out.changed.max(cell_i64(row, 8).unwrap_or(0));
    }
    out
}

fn version_of(count: i64, changed: i64, revisions: i64, late: &str) -> String {
    if late.is_empty() {
        format!("{count}.{changed}.{revisions}")
    } else {
        format!("{count}.{changed}.{revisions}.{late}")
    }
}

/// `known` is the version that the browser already holds. It then gets only the positions that fit
/// the filters.
pub async fn fetch_resource_map(db: &DbHandle, filter: &ResourceFilter<'_>, known: Option<&str>) -> Value {
    crate::icon_catalog::refresh_image_products(db).await;
    let scope_where = scope_where_sql(filter);
    let matches = match_sql(filter);
    let summary = summary_sql(&scope_where, &matches);
    let list = list_sql(&scope_where);
    let reads = StateReads::load(db).await;
    let late = reads.late_scopes();
    let mut answer = None;
    // An inventory run can change the list between the two statements; the positions would then
    // point at the wrong resources, so both are read again.
    for _ in 0..3 {
        let Ok(result) = db.query_single_readonly(&summary).await else { break };
        let Some(row) = result.rows.first() else { break };
        let count = cell_i64(row, 0).unwrap_or(0);
        let version = version_of(count, cell_i64(row, 1).unwrap_or(0), cell_i64(row, 2).unwrap_or(0), &late);
        let shown = if matches.is_empty() {
            Value::Null
        } else {
            cell_str(row, 3).split(',').filter_map(|n| n.parse::<usize>().ok()).filter(|n| *n < MOST_RESOURCES).collect()
        };
        if known == Some(version.as_str()) {
            return json!({
                "measurement_status": "measured",
                "data": { "version": version, "unchanged": true, "shown": shown },
            });
        }
        let Ok(result) = db.query_single_readonly(&list).await else { break };
        let complete = result.rows.len() <= MOST_RESOURCES;
        let read = listed(&result.rows[..result.rows.len().min(MOST_RESOURCES)], &reads);
        let same = !complete || version_of(read.leaf.len() as i64, read.changed, read.revisions, &late) == version;
        answer = Some(json!({ "measurement_status": "measured", "data": {
            "version": version,
            "unchanged": false,
            "total": count,
            "complete": complete,
            "kinds": read.kinds,
            "states": read.states,
            "kind": read.kind,
            "state": read.state,
            "leaf": read.leaf,
            "names": read.names,
            "shown": shown,
        }}));
        if same {
            break;
        }
        answer = None;
    }
    answer.unwrap_or_else(|| db.not_measured("overview", "/api/v1/overview/resources/map", "postgres_unreachable"))
}

/// The views of the resources screen.
pub const RESOURCE_VIEWS: [&str; 3] = ["classic", "2d", "3d"];

/// One record per person. The key of a console without sign-in has no owner.
fn view_key(owner: &str) -> String {
    format!("console:resources-view:owner:{owner}")
}

/// The view that this person chose last, or `null`.
pub async fn load_resource_view(db: &DbHandle, owner: &str) -> Result<Value, String> {
    let key = fdai_adapter_postgres::pg_quote_literal(&view_key(owner));
    let sql = format!("SELECT value->>'view' FROM state_kv WHERE key = {key}");
    let read = db.query_single_readonly(&sql).await?;
    let view = read.rows.first().map(|row| cell_str(row, 0)).unwrap_or_default();
    Ok(RESOURCE_VIEWS.iter().find(|known| **known == view).map_or(Value::Null, |known| json!(known)))
}

pub async fn save_resource_view(db: &DbHandle, owner: &str, view: &str) -> Result<(), String> {
    let key = view_key(owner);
    let actor = if owner.is_empty() { "local-console" } else { owner };
    // The idempotency key names the record, so clicking through the views keeps one audit record per person.
    db.execute_audited_kv_mutation(&key, &json!({ "view": view }).to_string(), actor, "resources_view_choice", &key)
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: [&str; 9]) -> Vec<Option<String>> {
        cells.iter().map(|cell| Some((*cell).to_string())).collect()
    }

    #[test]
    fn resources_of_one_type_in_one_group_share_everything_but_the_name() {
        let vm = "scope-1/resource-group/rg-a/providers/microsoft.compute/virtualmachines/";
        let read = listed(&[
            row([&format!("{vm}vm-1"), "vm-1", "compute.vm", "", "", "rg-a", "running", "2", "10"]),
            row([&format!("{vm}vm-2"), "Shop", "compute.vm", "", "", "rg-a", "failed", "3", "30"]),
        ], &StateReads::default());
        assert_eq!(read.kinds.len(), 1);
        assert_eq!(read.kinds[0].0, vm);
        assert_eq!((read.kinds[0].1.as_str(), read.kinds[0].2.as_str()), ("scope-1", "rg-a"));
        assert_eq!(read.leaf, ["vm-1", "vm-2"]);
        assert_eq!(Value::Object(read.names), json!({ "1": "Shop" }));
        assert_eq!(read.states, [("live", String::from("실행 중")), ("sre", String::from("마지막 작업 실패"))]);
        assert_eq!(version_of(2, read.changed, read.revisions, ""), "2.30.5");
    }

    #[test]
    fn a_resource_without_a_path_still_has_a_subscription() {
        let id = "00000000-0000-0000-0000-000000000001";
        let read = listed(&[
            row(["scope-9", "Payments", "subscription", "", "", "", "", "1", "1"]),
            row(["vm-1", "", "compute.vm", "", id, "", "", "1", "1"]),
        ], &StateReads::default());
        assert_eq!(read.kinds[0].1, "scope-9");
        assert_eq!(read.kinds[1].1, subscription_scope_hash(id));
        assert_eq!(read.leaf, ["scope-9", "vm-1"]);
    }

    #[test]
    fn positions_are_counted_only_when_something_is_filtered() {
        assert!(!summary_sql("WHERE x", "").contains("row_number"));
        assert!(summary_sql("WHERE x", "id = 'a'").contains("row_number"));
    }
}
