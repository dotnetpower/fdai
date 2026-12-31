// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The instances of a virtual machine scale set.
//!
//! Every instance is read on its own, because an update can reach one and not the other. The set gets one
//! list with everything that any of its instances holds, so that a vulnerability and the decision about it
//! stay with the set when instances come and go.

use super::running_software::{answer, compare_one, lists_now, store_resource, write, Known, RESOURCE};
use super::*;
use std::collections::HashSet;

const SETS_SQL: &str = "SELECT value->'sets' FROM state_kv WHERE key = 'runtime:scale-set-instances:v1'";
const MARK: &str = "/virtualmachines/";
/// An instance that was read now may be missing in the inventory for as long.
const NEW_FOR_S: i64 = 2 * 3_600;

/// The set and the number of an instance, or `None` when `id` is none.
pub(super) fn instance_of(id: &str) -> Option<(&str, &str)> {
    let (set, number) = id.rsplit_once(MARK)?;
    (set.contains("/virtualmachinescalesets/") && is_number(number)).then_some((set, number))
}

pub(crate) fn is_number(text: &str) -> bool {
    !text.is_empty() && text.len() <= 9 && text.bytes().all(|b| b.is_ascii_digit())
}

/// `{set: {instance: runs}}` as Core collected it.
pub(super) type Sets = HashMap<String, BTreeMap<String, bool>>;

pub(super) async fn load(db: &DbHandle) -> Sets {
    let Ok(rows) = db.query_single_readonly(SETS_SQL).await else { return Sets::new() };
    rows.rows.first().and_then(|row| serde_json::from_value(parse_json_cell(row, 0)).ok()).unwrap_or_default()
}

struct Read {
    number: String,
    target: String,
    read_s: i64,
}

/// The instances whose list still says something about their set. Azure removed the others.
async fn read_instances(db: &DbHandle, sets: &Sets) -> BTreeMap<String, Vec<Read>> {
    let sql = format!(
        "SELECT target, EXTRACT(EPOCH FROM read_at)::bigint FROM code_security_software_inventory WHERE contents <> '' \
         AND target LIKE '{RESOURCE}%/virtualmachinescalesets/%{MARK}%' ORDER BY target"
    );
    let mut found: BTreeMap<String, Vec<Read>> = BTreeMap::new();
    for row in db.query_single_readonly(&sql).await.map(|found| found.rows).unwrap_or_default() {
        let (target, read_s) = (cell_str(&row, 0), cell_i64(&row, 1).unwrap_or(0));
        let Some((set, number)) = target.strip_prefix(RESOURCE).and_then(instance_of).map(|(s, n)| (s, n.to_owned())) else { continue };
        let of = found.entry(set.to_owned()).or_default();
        if sets.get(set).is_none_or(|now| now.contains_key(&number)) || now_epoch_s() - read_s < NEW_FOR_S {
            of.push(Read { number, target, read_s });
        }
    }
    found
}

/// Changes when an instance was read again, came or went.
fn signature(read: &[Read]) -> String {
    let parts: Vec<String> = read.iter().map(|r| format!("{}:{}", r.number, r.read_s)).collect();
    format!("instances:{}", fdai_contracts::digest::sha256_hex_raw(parts.join(",").as_bytes()))
}

/// Adds the list of one instance to the list of its set. Instances with the same system share one entry.
fn add(all: &mut Value, mut one: Value, seen: &mut HashSet<String>) {
    if all.is_null() {
        let systems = one["systems"].take();
        *all = one;
        all["systems"] = json!([]);
        one = json!({ "systems": systems });
    }
    for limit in one["coverage_limits"].as_array_mut().map(std::mem::take).unwrap_or_default() {
        if let Some(limits) = all["coverage_limits"].as_array_mut().filter(|limits| !limits.contains(&limit)) {
            limits.push(limit);
        }
    }
    for mut system in one["systems"].as_array_mut().map(std::mem::take).unwrap_or_default() {
        let Some(systems) = all["systems"].as_array_mut() else { return };
        let packages = system["packages"].as_array_mut().map(std::mem::take).unwrap_or_default();
        let services = system["services"].as_array_mut().map(std::mem::take).unwrap_or_default();
        let same = |other: &Value| other["platform"] == system["platform"] && other["distro"] == system["distro"];
        let at = systems.iter().position(same).unwrap_or(systems.len());
        if at == systems.len() {
            system["packages"] = json!([]);
            system["services"] = json!([]);
            systems.push(system);
        }
        for package in packages {
            let key = format!("{at}\n{}\n{}\n{}\n{}", package["ecosystem"], package["name"], package["version"], package["path"]);
            if seen.insert(key) {
                systems[at]["packages"].as_array_mut().map(|list| list.push(package));
            }
        }
        for service in services {
            if seen.insert(format!("{at}\n{service}")) {
                systems[at]["services"].as_array_mut().map(|list| list.push(service));
            }
        }
    }
}

/// Makes the list of a set new when its instances changed, and compares it with the lists of today.
async fn renew(db: &DbHandle, repo_root: &Path, set: &str, read: &[Read]) -> Result<Value, String> {
    let mut all = Value::Null;
    let mut seen = HashSet::new();
    for one in read {
        let sql = format!("SELECT contents FROM code_security_software_inventory WHERE target = {}", pg_quote_literal(&one.target));
        let rows = db.query_single_readonly(&sql).await?.rows;
        // Without one of them the list would hide what only that one holds.
        let contents = rows.first().map(|row| parse_json_cell(row, 0)).filter(|c| c["systems"].is_array()).ok_or("an instance list is not readable")?;
        add(&mut all, contents, &mut seen);
    }
    let digest = signature(read);
    all["digest"] = json!(digest);
    let packages = all["systems"].as_array().into_iter().flatten().filter_map(|s| s["packages"].as_array()).map(Vec::len).sum::<usize>();
    store_resource(db, set, "in_guest", Ok(&all.to_string())).await?;
    let lists = lists_now();
    let of = Known::of_resource(set, digest);
    let compared = if lists.is_empty() { None } else { compare_one(db, repo_root, &of, &lists).await };
    Ok(answer(packages, compared.as_ref()))
}

/// The list of one set, after its instances were read.
pub(crate) async fn finish(db: &DbHandle, repo_root: &Path, set: &str) -> Result<Value, String> {
    let set = set.to_ascii_lowercase();
    let read = read_instances(db, &load(db).await).await.remove(&set).filter(|read| !read.is_empty());
    renew(db, repo_root, &set, &read.ok_or("no instance was read")?).await
}

/// Keeps the instances that exist, and makes the list of each set new whose instances changed.
pub(super) async fn take(db: &DbHandle, repo_root: &Path) {
    let sets = load(db).await;
    let alive: Vec<String> = sets.iter().flat_map(|(set, of)| of.keys().map(move |n| pg_quote_literal(&format!("{RESOURCE}{set}{MARK}{n}")))).collect();
    for part in alive.chunks(1_000) {
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal
        let sql = format!(
            "UPDATE code_security_software_inventory SET last_running_at = NOW() WHERE last_running_at < NOW() - INTERVAL '1 hour' AND target IN ({});",
            part.join(", ")
        );
        write(db, &sql).await;
    }
    let all = read_instances(db, &sets).await;
    if all.is_empty() {
        return;
    }
    let known = db.query_single_readonly("SELECT target, digest FROM code_security_software_inventory WHERE target LIKE 'resource://%/virtualmachinescalesets/%'").await;
    let Ok(known) = known else { return };
    let known: HashMap<String, String> = known.rows.iter().map(|row| (cell_str(row, 0), cell_str(row, 1))).collect();
    for (set, read) in &all {
        let target = format!("{RESOURCE}{set}");
        if read.is_empty() {
            // Every instance that was read is gone, so the list describes nothing that runs.
            let target = pg_quote_literal(&target);
            if write(db, &format!("DELETE FROM code_security_scan_run WHERE trigger_kind = 'schedule' AND coverage_receipt->>'image_target' = {target};")).await {
                write(db, &format!("DELETE FROM code_security_software_inventory WHERE target = {target};")).await;
            }
        } else if known.get(&target).is_none_or(|digest| *digest != signature(read)) {
            if let Err(reason) = renew(db, repo_root, set, read).await {
                eprintln!("running software: the list of a scale set was not renewed: {}", reason.replace(['\r', '\n'], " "));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_is_told_from_a_machine_and_from_its_set() {
        let set = "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachinescalesets/set-1";
        assert_eq!(instance_of(&format!("{set}/virtualmachines/12")), Some((set, "12")));
        assert_eq!(instance_of(set), None);
        assert_eq!(instance_of(&format!("{set}/virtualmachines/x")), None);
        assert_eq!(instance_of("scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/12"), None);
    }

    #[test]
    fn the_list_of_a_set_holds_what_any_instance_holds_and_nothing_twice() {
        let list = |version: &str, release: &str, limit: &str| json!({
            "schema_version": 1, "source_kind": "machine", "coverage_limits": [{ "code": limit, "detail": "" }],
            "systems": [{ "platform": "linux", "distro": { "version": release }, "services": [{ "name": "shop.service" }], "packages": [
                { "ecosystem": "Debian", "name": "openssl", "version": version, "path": "a" },
                { "ecosystem": "Debian", "name": "curl", "version": "8", "path": "a" }] }] });
        let (mut all, mut seen) = (Value::Null, HashSet::new());
        for one in [list("1", "22.04", "x"), list("2", "22.04", "x"), list("1", "22.04", "y"), list("1", "24.04", "y")] {
            add(&mut all, one, &mut seen);
        }
        let versions = |at: usize| all["systems"][at]["packages"].as_array().unwrap().iter().map(|p| format!("{}{}", p["name"].as_str().unwrap(), p["version"].as_str().unwrap())).collect::<Vec<_>>();
        assert_eq!(versions(0), ["openssl1", "curl8", "openssl2"]);
        assert_eq!(versions(1), ["openssl1", "curl8"]);
        assert_eq!(all["systems"].as_array().unwrap().len(), 2);
        assert_eq!(all["systems"][0]["services"].as_array().unwrap().len(), 1);
        assert_eq!(all["coverage_limits"].as_array().unwrap().len(), 2);
        assert_eq!((&all["schema_version"], &all["source_kind"]), (&json!(1), &json!("machine")));
    }
}
