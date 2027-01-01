// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the settings of one resource were before and after each change.
//!
//! The collector already keeps the complete resource each time it finds a change, so the history is
//! the difference between those reads and needs no table of its own.

use super::lineage_records::{masked, names_a_secret};
use super::*;
use std::collections::BTreeMap;

/// The newest complete reads that one answer compares.
const MAX_READS: usize = 400;
const MAX_VALUES_PER_CHANGE: usize = 40;
const MAX_VALUE_CHARS: usize = 300;

/// Values that Azure or the collector writes by itself. They are no setting of a person.
const NO_SETTING: &[&str] = &[
    "etag", "provisioningstate", "resourceguid", "_raw_props_sha256", "providertype", "lastmodifiedat",
    "lastmodifiedtime", "latestrevisionname", "latestreadyrevisionname", "latestrevisionfqdn", "runningstatus",
    "systemdata", "createdat", "updatedat", "timecreated", "instanceview", "agent_profile_digest",
    "fdaiobservedsettings", "lastupdatedtime", "lastupdatedon", "changedtime", "createdtime", "uniqueid",
    "numberofrecordsets", "outboundipaddresses",
];
/// Azure leaves these out while a virtual machine is off, so without a value nothing was removed.
const LEFT_OUT_WHILE_OFF: &[&str] = &[".diskSizeGB", ".managedDisk.storageAccountType", ".managedDisk.id"];
/// The parts of a resource that hold its settings. `state` and `status` beside them only repeat the
/// progress of a deployment.
const PARTS: &[&str] = &["sku", "tags", "identity", "zones", "kind", "location", "properties"];

type Values = BTreeMap<String, Value>;

fn flatten(value: &Value, path: &str, into: &mut Values) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, value) in map {
                if NO_SETTING.contains(&key.to_ascii_lowercase().as_str()) {
                    continue;
                }
                let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                flatten(value, &path, into);
            }
        }
        // A list of named parts is compared by name, so a new first entry does not shift all others.
        Value::Array(list) if !list.is_empty() && list.iter().all(|item| item.get("name").is_some_and(Value::is_string)) => {
            for item in list {
                let name = item["name"].as_str().unwrap_or_default();
                let mut item = item.clone();
                // The ID of a part only repeats its name.
                if let Some(map) = item.as_object_mut() {
                    map.retain(|key, _| key != "id" && key != "name");
                    if map.contains_key("value") && names_a_secret(name) {
                        map.insert(String::from("value"), json!("[REDACTED]"));
                    }
                    if map.is_empty() {
                        map.insert(String::from("name"), json!(name));
                    }
                }
                flatten(&item, &format!("{path}[{name}]"), into);
            }
        }
        // Without names, the order of a list says nothing.
        Value::Array(list) => {
            let mut list = list.clone();
            list.sort_by_key(ToString::to_string);
            into.insert(path.to_string(), Value::Array(list));
        }
        other => {
            into.insert(path.to_string(), other.clone());
        }
    }
}

fn settings(read: &Value) -> Values {
    let mut values = Values::new();
    let read = masked(read.clone());
    let read = if read["properties"]["properties"].is_object() { &read["properties"] } else { &read };
    for part in PARTS {
        flatten(&read[*part], part, &mut values);
    }
    values.retain(|_, value| !is_empty(value));
    values
}

/// Azure leaves out a value or returns it empty, and both mean that it is not set.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// Azure returns the same ID or type in different cases.
fn same(a: &Value, b: &Value) -> bool {
    a == b || a.to_string().eq_ignore_ascii_case(&b.to_string())
}

/// A short part of a large value, so that one certificate does not fill the answer.
fn short(value: &Value) -> Value {
    let text = value.as_str().map_or_else(|| value.to_string(), String::from);
    if text.chars().count() <= MAX_VALUE_CHARS {
        return value.clone();
    }
    json!(format!("{}...", text.chars().take(MAX_VALUE_CHARS).collect::<String>()))
}

/// A named part that came or went as a whole is one line instead of one for each of its values.
fn whole_parts(list: Vec<Value>, before: &Values, after: &Values) -> Vec<Value> {
    let mut found: Vec<Value> = Vec::new();
    for change in list {
        let path = change["path"].as_str().unwrap_or_default();
        let part = path.find(']').map(|end| &path[..=end]);
        let holds = |values: &Values, part: &str| values.keys().any(|key| key.starts_with(part));
        let what = part.and_then(|part| match (holds(before, part), holds(after, part)) {
            (false, true) => Some((part, "added")),
            (true, false) => Some((part, "removed")),
            _ => None,
        });
        let Some((part, what)) = what else {
            found.push(change);
            continue;
        };
        if !found.iter().any(|known| known["path"] == part) {
            found.push(json!({ "path": part, "part": what, "from": null, "to": null }));
        }
    }
    found
}

/// One complete read: its number, its time and the resource.
type Read = (i64, String, Value);

/// The changes between `reads` (the oldest first), the newest first.
fn changes(reads: &[Read]) -> Vec<Value> {
    let all: Vec<Values> = reads.iter().map(|read| settings(&read.2)).collect();
    let Some(last) = all.last() else { return Vec::new() };
    // Two readers of the same resource return different parts of it. A value is only gone when no later
    // read has it, and only new when no earlier read had it.
    let mut known = all.first().cloned().unwrap_or_default();
    let mut found = Vec::new();
    for (at, values) in all.iter().enumerate().skip(1) {
        // The first read with the details tells what the resource is and not what somebody changed.
        if known.len() * 2 < values.len() {
            known = values.clone();
            continue;
        }
        let before = known.clone();
        let mut list: Vec<Value> = Vec::new();
        for (path, value) in values {
            match known.get(path) {
                Some(before) if same(before, value) => {}
                old => list.push(json!({ "path": path, "from": old.map(short), "to": short(value) })),
            }
        }
        let gone: Vec<String> = known
            .keys()
            .filter(|path| !values.contains_key(*path) && !last.contains_key(*path))
            .filter(|path| !LEFT_OUT_WHILE_OFF.iter().any(|end| path.ends_with(end)))
            .filter(|path| all[at..].iter().all(|later| !later.contains_key(*path)))
            .cloned()
            .collect();
        for path in gone {
            let old = known.remove(&path);
            list.push(json!({ "path": path, "from": old.as_ref().map(short), "to": null }));
        }
        known.extend(values.clone());
        let mut list = whole_parts(list, &before, &known);
        if list.is_empty() {
            continue;
        }
        let count = list.len();
        list.truncate(MAX_VALUES_PER_CHANGE);
        found.push(json!({ "number": reads[at].0, "seen_at": reads[at].1, "count": count, "values": list }));
    }
    found.reverse();
    found
}

/// The changed settings of one resource, the newest first, with the values before and after.
pub(crate) async fn fetch_setting_history(db: &DbHandle, resource: &str, limit: usize) -> Result<Value, String> {
    // One resource has its own index, so the planner must not walk the table by its number.
    let sql = format!(
        "SELECT watermark, to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), properties \
         FROM inventory_observation_journal WHERE subject_kind = 'object' AND subject_ref = {} \
           AND properties_complete AND mutation_kind = 'upsert' ORDER BY watermark + 0 DESC LIMIT {MAX_READS}",
        pg_quote_literal(resource)
    );
    let mut reads: Vec<Read> = db
        .query_single_readonly(&sql)
        .await?
        .rows
        .iter()
        .filter_map(|row| Some((cell_i64(row, 0)?, cell_str(row, 1), serde_json::from_str(&cell_str(row, 2)).ok()?)))
        .collect();
    reads.reverse();
    let mut items = changes(&reads);
    let total = items.len();
    items.truncate(limit);
    Ok(json!({
        "measurement_status": "measured",
        "total": total,
        "items": items,
        "kept_since": reads.first().map(|read| read.1.clone()),
        "reads": reads.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(number: i64, resource: Value) -> Read {
        (number, format!("2026-01-01T00:0{number}:00Z"), json!({ "properties": resource }))
    }

    #[test]
    fn only_a_changed_setting_is_listed_with_both_values() {
        let found = changes(&[
            read(1, json!({"sku": {"name": "S1"}, "properties": {"etag": "a", "minimumTlsVersion": "1.0", "subnetId": "/A/b"}})),
            read(2, json!({"sku": {"name": "S1"}, "properties": {"etag": "b", "minimumTlsVersion": "1.0", "subnetId": "/a/B"}})),
            read(3, json!({"sku": {"name": "S2"}, "properties": {"etag": "c", "minimumTlsVersion": "1.2", "subnetId": "/a/b"}})),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["seen_at"], "2026-01-01T00:03:00Z");
        assert_eq!(
            found[0]["values"],
            json!([
                {"path": "properties.minimumTlsVersion", "from": "1.0", "to": "1.2"},
                {"path": "sku.name", "from": "S1", "to": "S2"}
            ])
        );
    }

    #[test]
    fn a_value_that_one_reader_leaves_out_is_no_change() {
        let full = json!({"tags": {"owner": "a"}, "properties": {"publicNetworkAccess": "Enabled"}});
        let part = json!({"properties": {"publicNetworkAccess": "Enabled"}});
        assert!(changes(&[read(1, full.clone()), read(2, part.clone()), read(3, full.clone())]).is_empty());
        let removed = changes(&[read(1, full), read(2, part.clone()), read(3, part)]);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0]["values"], json!([{"path": "tags.owner", "from": "a", "to": null}]));
    }

    #[test]
    fn named_parts_are_compared_by_name_and_secrets_stay_hidden() {
        let with = |env: Value| json!({"properties": {"containers": [{"name": "app", "env": env}]}});
        let found = changes(&[
            read(1, with(json!([{"name": "MODE", "value": "a"}, {"name": "DB_PASSWORD", "value": "one"}]))),
            read(2, with(json!([{"name": "NEW", "value": "x"}, {"name": "DB_PASSWORD", "value": "two"}, {"name": "MODE", "value": "b"}]))),
        ]);
        assert_eq!(
            found[0]["values"],
            json!([
                {"path": "properties.containers[app].env[MODE].value", "from": "a", "to": "b"},
                {"path": "properties.containers[app].env[NEW].value", "from": null, "to": "x"}
            ])
        );
        assert!(!serde_json::to_string(&found).expect("text").contains("two"));
    }

    #[test]
    fn a_part_that_came_or_went_is_one_line() {
        let with = |peers: Value| json!({"location": "here", "properties": {"space": "10.0.0.0/8", "mode": "a", "peers": peers}});
        let (one, two) = (json!({"name": "one", "up": true, "sync": "x"}), json!({"name": "two", "up": true, "sync": "x"}));
        let found = changes(&[read(1, with(json!([one]))), read(2, with(json!([one, two]))), read(3, with(json!([two])))]);
        assert_eq!(found[0]["values"], json!([{"path": "properties.peers[one]", "part": "removed", "from": null, "to": null}]));
        assert_eq!(found[1]["values"], json!([{"path": "properties.peers[two]", "part": "added", "from": null, "to": null}]));
    }

    #[test]
    fn a_first_read_with_details_and_a_stopped_machine_are_no_change() {
        let on = json!({"properties": {"size": "S", "mode": "a", "zone": "1", "osDisk": {"diskSizeGB": 256}}});
        let off = json!({"properties": {"size": "S", "mode": "a", "zone": "1", "osDisk": {}}});
        assert!(changes(&[read(1, json!({"sku": {"name": "S"}})), read(2, on), read(3, off)]).is_empty());
    }
}
