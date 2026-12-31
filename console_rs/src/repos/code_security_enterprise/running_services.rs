// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Every service that runs, what is known about its software, and which services use one vulnerable package.
//!
//! A service that nobody could read never looks safe: it stays in the list with the reason. The packages
//! come from the newest comparison of each image, machine and web app, without the limit of the issue lists.

use super::running_images::{ImageRef, RunningImages};
use super::running_software::RESOURCE;
use super::*;
use fdai_domain_core::code_security_rules::{is_vulnerability_id, VULNERABILITY_ID_STARTS};
use std::collections::HashSet;

/// A list that a person let read once describes the machine of that day.
const OLD_AFTER_S: i64 = 30 * 86_400;
const MAX_HITS: usize = 5_000;
/// Package lists that one search opens to say where a package lies.
const MAX_OPENED: usize = 200;

const MACHINES_SQL: &str = "SELECT id, COALESCE(NULLIF(properties->>'name', ''), id), COALESCE(properties->>'type', ''), \
        lower(COALESCE(properties #>> '{properties,state}', '')), lower(COALESCE(properties #>> '{properties,kind}', '')), \
        lower(COALESCE(properties #>> '{properties,properties,orchestrationMode}', '')), COALESCE(properties #>> '{properties,sku,capacity}', '') \
     FROM ontology_resource WHERE object_type = 'Resource' \
       AND id ~* '/providers/microsoft\\.(compute/virtualmachines|compute/virtualmachinescalesets|web/sites)/[^/]+$' ORDER BY id LIMIT 20000";
/// The newest comparison of every target: what it left open, and where the image was built.
const RESULTS_SQL: &str = "SELECT DISTINCT ON (coverage_receipt->>'image_target') coverage_receipt->>'image_target', run_id, \
        jsonb_build_object('image_target', '', 'analyzer_coverage_limits', coverage_receipt->'analyzer_coverage_limits', \
          'osv_db', coverage_receipt->'osv_db')::text, COALESCE(coverage_receipt->'source_labels', '{}')::text, \
        to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), sbom_count \
     FROM code_security_scan_run WHERE COALESCE(coverage_receipt->>'image_target', '') <> '' \
     ORDER BY coverage_receipt->>'image_target', started_at DESC";
/// A service of AKS itself, which the customer does not build.
const SYSTEM_NAMESPACES: [&str; 3] = ["kube-system", "gatekeeper-system", "calico-system"];

struct Outcome {
    run_id: String,
    receipt: Value,
    source: Value,
    at: String,
    packages: i64,
}

/// One thing that holds software: an image, or the machine or web app itself.
#[derive(Clone, Default)]
struct Part {
    target: String,
    /// Runs only until the others start.
    start_only: bool,
}

struct Service {
    id: String,
    name: String,
    kind: String,
    namespace: String,
    parts: Vec<Part>,
    /// Why nothing about it can be known at all.
    reason: &'static str,
    /// A machine that is off runs nothing.
    off: bool,
    /// An administrator can let it be read.
    by_approval: bool,
    /// The running instances of a scale set. Each is read on its own, and `parts` holds their common list.
    instances: Vec<String>,
}

/// The limits of the analyzer that leave a part of the software open, as the words of the screen.
fn open_reason(code: &str) -> Option<&'static str> {
    Some(match code {
        "image.program_unread" | "image.program_too_large" => "program_unread",
        "image.package_name_refused" => "names_refused",
        "image.config_unread" | "image.missing_layer_blob" | "image.oci_manifest_invalid" | "image.registry_layer_fetch_failed"
        | "image.registry_manifest_fetch_failed" | "image.layer_decompress_blocked" | "image.layers_left_out" | "image.tar_truncated"
        | "image.tar_entries_capped" | "image.content_capped" | "machine.part_unread" => "part_unread",
        "machine.containers_inside" => "containers_inside",
        "machine.jars_by_name" => "jars_by_name",
        "machine.names_from_defender" => "names_from_defender",
        "machine.platform_image" | "machine.platform_runtime" => "platform_runtime",
        "machine.windows_updates" => "windows_updates",
        "machine.windows_list_old" => "windows_list_old",
        "machine.data_disks_unread" => "data_disks_unread",
        "machine.kernel_unlisted" => "kernel_unlisted",
        "machine.programs_uncompared" => "programs_uncompared",
        _ => return None,
    })
}

/// What one comparison left open.
fn open_reasons(receipt: &Value, lists: &[String]) -> BTreeSet<String> {
    let of_lists = super::unchecked_images::gaps(receipt, lists);
    let mut found: BTreeSet<String> = of_lists.iter().filter_map(|gap| gap["reason"].as_str()).map(str::to_owned).collect();
    let limits = receipt["analyzer_coverage_limits"].as_array().into_iter().flatten();
    found.extend(limits.filter_map(|l| open_reason(l.pointer("/descriptor/id")?.as_str()?)).map(str::to_owned));
    found
}

/// Where the build says that the source of an image is. The labels come from the image, so only a web address
/// and a commit pass.
fn source_of(labels: &Value) -> Value {
    let first = |names: &[&str]| names.iter().find_map(|name| labels[*name].as_str()).unwrap_or("").trim().to_owned();
    let address = first(&["org.opencontainers.image.source", "org.label-schema.vcs-url", "org.opencontainers.image.url", "com.azure.dev.image.build.repository.uri"]);
    let address = address.trim_end_matches(".git").to_owned();
    let commit = first(&["org.opencontainers.image.revision", "org.label-schema.vcs-ref", "com.azure.dev.image.build.sourceversion"]);
    let commit = if (7..=64).contains(&commit.len()) && commit.bytes().all(|b| b.is_ascii_hexdigit()) { commit.to_ascii_lowercase() } else { String::new() };
    let plain = address.len() <= 300 && address.starts_with("https://") && !address.contains(['"', '<', '>', ' ', '@']);
    if !plain && commit.is_empty() {
        return Value::Null;
    }
    json!({ "repository": if plain { address.as_str() } else { "" }, "commit": commit })
}

/// `checked`, `partly` or `unchecked`, with every reason. A list that is missing for one image of three
/// leaves the service partly checked.
fn judge(service: &Service, known: &HashMap<String, Value>, results: &HashMap<String, Outcome>, lists: &[String], now_s: i64) -> (&'static str, BTreeSet<String>) {
    if !service.reason.is_empty() {
        return ("unchecked", BTreeSet::from([service.reason.to_owned()]));
    }
    let (mut read, mut open) = (0, BTreeSet::new());
    let old = |state: &Value| now_s - state["read_s"].as_i64().unwrap_or(now_s) > OLD_AFTER_S;
    if !service.instances.is_empty() {
        let state = |target: &String| known.get(target).unwrap_or(&Value::Null);
        let (seen, unseen): (Vec<_>, Vec<_>) = service.instances.iter().map(state).partition(|state| state["read"] == true);
        let failures = unseen.iter().filter_map(|state| state["failure"].as_str()).filter(|failure| !failure.is_empty()).map(str::to_owned);
        open.extend(failures);
        if seen.is_empty() {
            if open.is_empty() {
                open.insert(String::from("needs_approval"));
            }
            return ("unchecked", open);
        }
        if !unseen.is_empty() {
            open.insert(String::from("instances_unread"));
        }
        if seen.iter().any(|state| !state["failure"].as_str().unwrap_or("").is_empty()) {
            open.insert(String::from("newest_unread"));
        }
        if seen.iter().any(|state| old(state)) {
            open.insert(String::from("old"));
        }
    }
    for part in &service.parts {
        let state = known.get(&part.target).unwrap_or(&Value::Null);
        let failure = state["failure"].as_str().unwrap_or("");
        let Some(result) = results.get(&part.target) else {
            open.insert(if !failure.is_empty() { failure } else if service.by_approval && state.is_null() { "needs_approval" } else if state["read"] == true { "not_compared" } else { "waiting" }.to_owned());
            continue;
        };
        read += 1;
        open.extend(open_reasons(&result.receipt, lists));
        // A program without any list of its parts, such as most in C or Rust.
        if result.packages == 0 {
            open.insert(String::from("nothing_known"));
        }
        if !failure.is_empty() {
            open.insert(String::from("newest_unread"));
        }
        if service.by_approval && old(state) {
            open.insert(String::from("old"));
        }
    }
    match (read, open.is_empty()) {
        (0, _) => ("unchecked", open),
        (_, true) => ("checked", open),
        _ => ("partly", open),
    }
}

/// The machine itself, and else what Defender for Cloud knows about it.
fn machine_part(id: &str, results: &HashMap<String, Outcome>) -> Part {
    let own = format!("{RESOURCE}{}", id.to_ascii_lowercase());
    let of_defender = format!("{own}{}", super::defender_software::MARK);
    let target = if !results.contains_key(&own) && results.contains_key(&of_defender) { of_defender } else { own };
    Part { target, start_only: false }
}

fn services(running: &RunningImages, machines: &[Vec<Option<String>>], sets: &super::scale_sets::Sets, results: &HashMap<String, Outcome>) -> Vec<Service> {
    let mut found: Vec<Service> = running
        .runners
        .iter()
        // `DOTNETCORE|8.0` of a web app is a runtime and no image.
        .filter(|runner| !runner.images.is_empty() || !runner.starters.is_empty())
        .map(|runner| {
            let part = |image: &ImageRef, start_only: bool| Part { target: image.target(), start_only };
            Service {
                id: runner.id.clone(),
                name: runner.name.clone(),
                kind: runner.resource_type.clone(),
                namespace: runner.namespace.clone(),
                parts: runner.images.iter().map(|i| part(i, false)).chain(runner.starters.iter().map(|i| part(i, true))).collect(),
                reason: "",
                off: false,
                by_approval: false,
                instances: Vec::new(),
            }
        })
        .collect();
    let with_image: HashSet<String> = found.iter().map(|service| service.id.clone()).collect();
    for row in machines {
        let (id, state, web) = (cell_str(row, 0), cell_str(row, 3), cell_str(row, 4));
        if with_image.contains(&id) {
            continue;
        }
        let set = id.contains("/virtualmachinescalesets/");
        // The machines of a flexible set are machines of their own.
        if set && cell_str(row, 5) == "flexible" {
            continue;
        }
        let listed = sets.get(&id).filter(|_| set);
        let instances: Vec<String> = listed.into_iter().flatten().filter(|(_, runs)| **runs).map(|(n, _)| format!("{RESOURCE}{id}/virtualmachines/{n}")).collect();
        let on = if !set { state.is_empty() || state.ends_with("running") } else if listed.is_some() { !instances.is_empty() } else { cell_str(row, 6) != "0" };
        found.push(Service {
            parts: vec![machine_part(&id, results)],
            // Its image could not be named, so nobody knows what it runs.
            reason: if set && on && instances.is_empty() { "scale_set" } else if web.contains("container") { "image_unknown" } else { "" },
            off: !on,
            by_approval: true,
            instances,
            name: cell_str(row, 1),
            kind: cell_str(row, 2),
            namespace: String::new(),
            id,
        });
    }
    found
}

struct World {
    services: Vec<Service>,
    known: HashMap<String, Value>,
    results: HashMap<String, Outcome>,
    lists: Vec<String>,
    lists_state: Value,
    unread_clusters: Vec<String>,
    subscriptions: Value,
}

async fn load(db: &DbHandle) -> Option<World> {
    let (running, machines, sets, results, known, subscriptions, state, last) = tokio::join!(
        super::running_images::load(db),
        db.query_single_readonly(MACHINES_SQL),
        super::scale_sets::load(db),
        db.query_single_readonly(RESULTS_SQL),
        super::running_software::states(db),
        crate::repos::overview::fetch_subscription_names(db),
        super::one_worker::shared(db),
        super::list_renewal::last_download(db),
    );
    let (machines, results) = (machines.ok()?.rows, results.ok()?.rows);
    if !running.read {
        return None;
    }
    let results = results
        .iter()
        .map(|row| {
            let outcome = Outcome { run_id: cell_str(row, 1), receipt: parse_json_cell(row, 2), source: source_of(&parse_json_cell(row, 3)), at: cell_str(row, 4), packages: cell_i64(row, 5).unwrap_or(0) };
            (cell_str(row, 0), outcome)
        })
        .collect();
    let lists_state = &state["lists"];
    // Why the lists are not complete: `running`, or the reason of the last download.
    let problem = super::list_renewal::list_problem(&last);
    Some(World {
        services: services(&running, &machines, &sets, &results),
        known,
        results,
        lists: lists_state["ecosystems"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
        lists_state: json!({ "status": lists_state["status"], "stale": lists_state["stale"], "age_days": lists_state["age_days"], "running": state["running"] == true, "problem": problem }),
        unread_clusters: running.unread_clusters,
        subscriptions,
    })
}

/// The words for a service that waits for a list: it comes by itself, or its address is blocked.
fn waits_for(reason: &str, lists: &Value) -> Option<&'static str> {
    if !matches!(reason, "list_missing" | "no_list" | "not_compared") {
        return None;
    }
    if lists["running"] == true {
        Some("lists_coming")
    } else if lists["problem"] == "addresses_unreachable" {
        Some("lists_blocked")
    } else {
        None
    }
}

impl World {
    /// The state of a service and its reasons. What only a missing list leaves open comes first, because the
    /// number of vulnerabilities says nothing until then.
    fn judge(&self, service: &Service, now_s: i64) -> (&'static str, Vec<String>) {
        let (state, reasons) = judge(service, &self.known, &self.results, &self.lists, now_s);
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for reason in reasons {
            let word = waits_for(&reason, &self.lists_state).unwrap_or(&reason).to_owned();
            let list = matches!(word.as_str(), "lists_coming" | "lists_blocked" | "list_missing" | "no_list" | "not_compared");
            let into = if list { &mut first } else { &mut rest };
            if !into.contains(&word) {
                into.push(word);
            }
        }
        // Without its list, nobody can say that the kernel is too old for it.
        let known = first.is_empty();
        first.extend(rest.into_iter().filter(|reason| known || !matches!(reason.as_str(), "kernel_unlisted" | "nothing_known")));
        (state, first)
    }

    fn subscription(&self, id: &str) -> String {
        let scope = id.split('/').next().unwrap_or("");
        let known = self.subscriptions["subscriptions"].as_array().into_iter().flatten().find(|s| s["scope"] == scope);
        known.and_then(|s| s["name"].as_str().or(s["id"].as_str())).unwrap_or("").to_owned()
    }

    fn head(&self, service: &Service) -> Value {
        json!({
            "id": service.id, "name": service.name, "type": service.kind, "namespace": service.namespace,
            "subscription": self.subscription(&service.id), "group": service.id.split("/resource-group/").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or(""),
            "cluster": service.id.split("/managedclusters/").nth(1).filter(|rest| rest.contains("/kubernetes/")).and_then(|rest| rest.split('/').next()),
            "of_platform": SYSTEM_NAMESPACES.contains(&service.namespace.as_str()) || service.id.contains("/resource-group/mc_"), "off": service.off,
        })
    }

    fn part(&self, part: &Part) -> Value {
        let state = self.known.get(&part.target).unwrap_or(&Value::Null);
        let result = self.results.get(&part.target);
        json!({
            "target": part.target, "image": part.target.strip_prefix("registry://"), "start_only": part.start_only,
            "read_at": state["read_at"], "compared_at": result.map(|r| r.at.as_str()), "failure": state["failure"], "origin": state["origin"],
            "source": result.map_or(Value::Null, |r| r.source.clone()),
        })
    }
}

/// The resource ID that Azure knows, from the one of the inventory.
fn azure_id(subscriptions: &Value, id: &str) -> Option<String> {
    let (scope, rest) = id.split_once('/')?;
    let subscription = subscriptions["subscriptions"].as_array()?.iter().find(|s| s["scope"] == scope)?["id"].as_str()?;
    Some(format!("/subscriptions/{subscription}/{}", rest.replacen("resource-group/", "resourceGroups/", 1)))
}

/// The key of the approval page for one machine or web app.
fn approval_key(world: &World, service: &Service) -> Value {
    // A machine that is off is read from a copy of its disks. An app or a set that is off cannot be read.
    if !service.by_approval || (service.off && !service.id.contains("/virtualmachines/")) {
        return Value::Null;
    }
    let Some(path) = azure_id(&world.subscriptions, &service.id) else { return Value::Null };
    let path = path.to_ascii_lowercase();
    json!(fdai_contracts::digest::sha256_hex_raw(path.as_bytes())[..16])
}

/// Temporary resources of a disk copy that nobody has seen deleted, some time after the reading began.
async fn copies_left(db: &DbHandle, now_s: i64) -> Value {
    let found = db.query_single_readonly("SELECT (value->'copies')::text FROM state_kv WHERE key = 'settings:logs:software'").await;
    let copies = found.ok().and_then(|found| found.rows.first().map(|row| parse_json_cell(row, 0))).unwrap_or_default();
    let late = copies.as_object().into_iter().flatten().filter(|(_, copy)| now_s - copy["at_ms"].as_i64().unwrap_or(0) / 1000 > 45 * 60);
    json!(late
        .map(|(key, copy)| {
            let key = key.trim_end_matches("+disk");
            json!({ "key": key, "name": copy["name"], "subscription": copy["subscription"], "group": format!("rg-fdai-read-{key}") })
        })
        .collect::<Vec<_>>())
}

/// Every running service with its state, the unchecked ones first.
pub async fn fetch_running_services(db: &DbHandle) -> Value {
    let Some(world) = load(db).await else {
        return json!({ "measurement_status": "not-measured", "reason": "inventory_not_read" });
    };
    let names = VULNERABILITY_ID_STARTS.join("|");
    let counts = db
        .query_single_readonly(&format!(
            "SELECT run_id, count(*), count(*) FILTER (WHERE vulnerability_ids <> '[]'), \
                (SELECT count(DISTINCT v) FROM code_security_sbom_component d, jsonb_array_elements_text(d.vulnerability_ids) v WHERE d.run_id = c.run_id AND v ~* '^({names})') \
             FROM code_security_sbom_component c WHERE run_id IN (SELECT DISTINCT ON (coverage_receipt->>'image_target') run_id FROM code_security_scan_run \
               WHERE COALESCE(coverage_receipt->>'image_target', '') <> '' ORDER BY coverage_receipt->>'image_target', started_at DESC) GROUP BY run_id",
        ))
        .await;
    let counts: HashMap<String, (i64, i64)> = counts
        .map(|found| found.rows.iter().map(|row| (cell_str(row, 0), (cell_i64(row, 1).unwrap_or(0), cell_i64(row, 3).unwrap_or(0)))).collect())
        .unwrap_or_default();
    let now = now_epoch_s();
    let mut rows: Vec<(usize, Value)> = world
        .services
        .iter()
        .map(|service| {
            let (state, reasons) = world.judge(service, now);
            let mut row = world.head(service);
            let of = |part: &Part| world.results.get(&part.target).and_then(|r| counts.get(&r.run_id)).copied().unwrap_or((0, 0));
            row["state"] = json!(state);
            row["reasons"] = json!(reasons);
            row["packages"] = json!(service.parts.iter().map(|p| of(p).0).sum::<i64>());
            // The same vulnerability in two containers of one service counts once at most as often as in the fuller one.
            row["vulnerabilities"] = json!(service.parts.iter().map(|p| of(p).1).max().unwrap_or(0));
            row["parts"] = json!(service.parts.iter().map(|p| world.part(p)).collect::<Vec<_>>());
            row["approval"] = approval_key(&world, service);
            row["instances"] = json!(service.instances.iter().map(|target| {
                let state = world.known.get(target).unwrap_or(&Value::Null);
                json!({ "number": target.rsplit('/').next(), "read_at": state["read_at"], "failure": state["failure"] })
            }).collect::<Vec<_>>());
            let order = match state { "unchecked" => 0, "partly" => 1, _ => 2 };
            (order + usize::from(service.off) * 3, row)
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1["name"].as_str().cmp(&b.1["name"].as_str())));
    json!({
        "measurement_status": "measured", "services": rows.into_iter().map(|(_, row)| row).collect::<Vec<_>>(),
        "unread_clusters": world.unread_clusters, "lists": world.lists_state, "copies_left": copies_left(db, now).await,
    })
}

/// What a person looks for: an ID of a vulnerability, or words of a package name with the start of a version.
#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    advisory: String,
    words: Vec<String>,
    version: String,
}

fn wanted(text: &str) -> Option<Wanted> {
    let text: String = text.trim().chars().filter(|c| !c.is_control()).take(120).collect();
    let upper = text.to_ascii_uppercase();
    if is_vulnerability_id(&upper) && !text.contains(char::is_whitespace) {
        return Some(Wanted { advisory: upper, words: Vec::new(), version: String::new() });
    }
    let mut found = Wanted { advisory: String::new(), words: Vec::new(), version: String::new() };
    for word in text.split([' ', '@', '=', ',']).filter(|word| !word.is_empty()) {
        let number = word.trim_start_matches(['v', 'V']);
        let plain: String = word.to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        if number.starts_with(|c: char| c.is_ascii_digit()) && !found.words.is_empty() {
            found.version = number.chars().filter(|c| c.is_ascii_alphanumeric() || ".-+:~_".contains(*c)).collect();
        } else if !plain.is_empty() {
            // `.NET` names the runtime. As a part of a name it would fit almost every package of it.
            found.words.push(if matches!(plain.as_str(), "net" | "dotnet") { String::from("microsoftnetcoreappruntime") } else { plain });
        }
    }
    (found.words.iter().map(String::len).sum::<usize>() >= 2).then_some(found)
}

fn condition(wanted: &Wanted) -> String {
    if !wanted.advisory.is_empty() {
        return format!("c.vulnerability_ids @> {}::jsonb", pg_quote_literal(&json!([wanted.advisory]).to_string()));
    }
    let plain = "regexp_replace(lower(c.name), '[^a-z0-9]', '', 'g')";
    let mut all: Vec<String> = wanted.words.iter().map(|word| format!("strpos({plain}, {}) > 0", pg_quote_literal(word))).collect();
    if !wanted.version.is_empty() {
        // 8.0.1 is not 8.0.10, but 8.0 is every 8.0.x.
        let version = pg_quote_literal(&wanted.version);
        all.push(format!("(c.version = {version} OR (starts_with(c.version, {version}) AND substr(c.version, length({version}) + 1, 1) !~ '[0-9]'))"));
    }
    all.join(" AND ")
}

/// Where a package lies in a stored list, and the services of the machine that use it.
fn places_in(contents: &str, packages: &mut [Value]) {
    let contents: Value = serde_json::from_str(contents).unwrap_or_default();
    let listed: Vec<&Value> = contents["systems"].as_array().into_iter().flatten().flat_map(|s| s["packages"].as_array().into_iter().flatten()).collect();
    let machine = contents["source_kind"] == "machine";
    for package in packages {
        let same: Vec<&&Value> = listed.iter().filter(|p| p["name"] == package["name"] && p["version"] == package["version"]).collect();
        let paths: BTreeSet<&str> = same.iter().filter_map(|p| p["path"].as_str()).collect();
        let used: BTreeSet<&str> = same.iter().filter(|_| machine).flat_map(|p| p["proof"].as_array().into_iter().flatten()).filter_map(Value::as_str).collect();
        package["used"] = json!(same.iter().any(|p| p["used"].as_str().is_some_and(|used| !used.is_empty() && used != "installed_unused")));
        package["paths"] = json!(paths.into_iter().take(5).collect::<Vec<_>>());
        package["programs"] = json!(used.into_iter().take(20).collect::<Vec<_>>());
    }
}

/// The registries whose running images could not be read because a permission is missing, as Azure resource IDs.
/// A registry that the inventory does not know has no sure place, so it is left out.
pub async fn registries_without_permission(db: &DbHandle) -> Vec<String> {
    let found = db.query_single_readonly(
        "SELECT DISTINCT r.id FROM code_security_software_inventory i JOIN ontology_resource r ON r.object_type = 'Resource' \
           AND lower(r.id) LIKE '%/providers/microsoft.containerregistry/registries/' || split_part(split_part(substr(lower(i.target), 12), '.azurecr.io/', 1), '-', 1) \
         WHERE i.failure = 'no_permission' AND i.target LIKE 'registry://%.azurecr.io/%' AND i.last_running_at > NOW() - interval '2 days' ORDER BY r.id LIMIT 200",
    );
    let (found, subscriptions) = tokio::join!(found, crate::repos::overview::fetch_subscription_names(db));
    let rows = found.map(|found| found.rows).unwrap_or_default();
    rows.iter().filter_map(|row| azure_id(&subscriptions, &cell_str(row, 0))).collect()
}

/// The words of a question that can name a package. In a Korean sentence every Latin word can be one. In an
/// English sentence only what somebody uses or runs, because `which` and `file` are packages too.
fn package_words(question: &str) -> Vec<String> {
    const BEFORE: [&str; 14] = ["use", "uses", "using", "used", "run", "runs", "contain", "contains", "containing", "include", "includes", "install", "installed", "with"];
    let korean = question.chars().any(|c| ('가'..='힣').contains(&c));
    let words: Vec<String> = question
        .split(|c: char| !(c.is_ascii_alphanumeric() || "-_.+".contains(c)))
        .map(|word| word.trim_matches(['-', '_', '.']).to_ascii_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let mut found: Vec<String> = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let asked = korean || at > 0 && BEFORE.contains(&words[at - 1].as_str());
        if asked && (3..=60).contains(&word.len()) && word.starts_with(|c: char| c.is_ascii_alphabetic()) && !word.starts_with("cve-") && !found.contains(word) {
            found.push(word.clone());
        }
    }
    found.truncate(10);
    found
}

/// The packages that a question names and that FDAI has seen in a list of software, spelled as asked.
pub async fn packages_in_question(db: &DbHandle, question: &str) -> Vec<String> {
    let words = package_words(question);
    if words.is_empty() {
        return words;
    }
    let list = words.iter().map(|word| pg_quote_literal(word)).collect::<Vec<_>>().join(",");
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal
    let sql = format!("SELECT DISTINCT lower(name) FROM code_security_sbom_component WHERE lower(name) IN ({list})");
    let known: HashSet<String> = db.query_single_readonly(&sql).await.map(|found| found.rows).unwrap_or_default().iter().map(|row| cell_str(row, 0)).collect();
    words.into_iter().filter(|word| known.contains(word)).collect()
}

/// The running services that use a package or have a vulnerability, and how much was not checked.
pub async fn find_running_services(db: &DbHandle, text: &str) -> Value {
    let Some(wanted) = wanted(text) else {
        return json!({ "measurement_status": "not-measured", "reason": "nothing_to_find" });
    };
    let Some(world) = load(db).await else {
        return json!({ "measurement_status": "not-measured", "reason": "inventory_not_read" });
    };
    let target_of: HashMap<&str, &str> = world.results.iter().map(|(target, r)| (r.run_id.as_str(), target.as_str())).collect();
    let running: HashSet<&str> = world.services.iter().flat_map(|s| &s.parts).map(|part| part.target.as_str()).collect();
    let runs: Vec<String> = target_of.iter().filter(|(_, target)| running.contains(*target)).map(|(run, _)| pg_quote_literal(run)).collect();
    // The fixed version stands only in the list of issues.
    let sql = format!(
        "SELECT c.run_id, c.name, c.version, c.ecosystem, c.vulnerability_ids::text, (SELECT max(i->>'fixed_version') FROM code_security_scan_run r, \
            jsonb_array_elements(CASE jsonb_typeof(r.issues_json) WHEN 'array' THEN r.issues_json ELSE '[]' END) i WHERE r.run_id = c.run_id AND {advisory} <> '' \
            AND i->'advisory_ids' ? {advisory} AND i->>'package_name' = c.name) \
         FROM code_security_sbom_component c WHERE c.run_id IN ({runs}) AND {condition} ORDER BY c.run_id, c.name, c.version LIMIT {limit}",
        advisory = pg_quote_literal(&wanted.advisory),
        runs = if runs.is_empty() { String::from("''") } else { runs.join(",") },
        condition = condition(&wanted),
        limit = MAX_HITS + 1,
    );
    let Ok(rows) = db.query_single_readonly(&sql).await else {
        return json!({ "measurement_status": "not-measured", "reason": "packages_not_read" });
    };
    let cut = rows.rows.len() > MAX_HITS;
    let mut packages: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for row in rows.rows.iter().take(MAX_HITS) {
        let Some(target) = target_of.get(cell_str(row, 0).as_str()) else { continue };
        let found = json!({
            "name": cell_str(row, 1), "version": cell_str(row, 2), "ecosystem": cell_str(row, 3),
            "vulnerabilities": parse_json_cell(row, 4), "fixed": cell_str(row, 5), "found_by": "fdai",
        });
        packages.entry((*target).to_owned()).or_default().push(found);
    }
    if !packages.is_empty() {
        let targets: Vec<String> = packages.keys().take(MAX_OPENED).map(|target| pg_quote_literal(target)).collect();
        let sql = format!("SELECT target, contents FROM code_security_software_inventory WHERE target IN ({})", targets.join(","));
        for row in db.query_single_readonly(&sql).await.map(|found| found.rows).unwrap_or_default() {
            if let Some(found) = packages.get_mut(&cell_str(&row, 0)) {
                places_in(&cell_str(&row, 1), found);
            }
        }
    }
    let by_defender = if wanted.advisory.is_empty() { Defender::default() } else { of_defender(db, &wanted.advisory).await };
    let now = now_epoch_s();
    let (mut hits, mut unchecked, mut partly) = (Vec::new(), Vec::new(), 0);
    for service in &world.services {
        let mut parts = Vec::new();
        for part in &service.parts {
            let mut found = packages.get(&part.target).cloned().unwrap_or_default();
            let image = part.target.strip_prefix("registry://").and_then(ImageRef::parse);
            if let Some(more) = image.and_then(|image| by_defender.images.iter().find(|(other, _)| other.is_same(&image))).filter(|_| found.is_empty()) {
                found.push(more.1.clone());
            }
            if !found.is_empty() {
                let mut row = world.part(part);
                row["packages"] = json!(found);
                parts.push(row);
            }
        }
        if parts.is_empty() && by_defender.resources.contains(&service.id) {
            parts.push(json!({ "target": "", "packages": [{ "name": "", "version": "", "vulnerabilities": [wanted.advisory], "found_by": "defender" }] }));
        }
        let (state, reasons) = world.judge(service, now);
        let mut row = world.head(service);
        row["state"] = json!(state);
        row["reasons"] = json!(reasons);
        if !parts.is_empty() {
            row["parts"] = json!(parts);
            hits.push(row);
        } else if state == "unchecked" && !service.off {
            row["approval"] = approval_key(&world, service);
            unchecked.push(row);
        } else if state == "partly" && !service.off {
            partly += 1;
        }
    }
    // What the customer builds comes before the parts of the platform.
    hits.sort_by_key(|row| (row["off"] == true, row["of_platform"] == true, row["name"].as_str().unwrap_or("").to_owned()));
    json!({
        "measurement_status": "measured", "find": text.trim(), "advisory": wanted.advisory, "services": hits, "cut": cut,
        "unchecked": unchecked, "partly": partly, "checked": world.services.iter().filter(|s| !s.off).count(),
        "unread_clusters": world.unread_clusters, "lists": world.lists_state,
    })
}

/// What Defender for Cloud reports for one vulnerability: the resources, and the images of a registry.
#[derive(Default)]
struct Defender {
    resources: HashSet<String>,
    images: Vec<(ImageRef, Value)>,
}

async fn of_defender(db: &DbHandle, advisory: &str) -> Defender {
    let id = pg_quote_literal(&json!([advisory]).to_string());
    let resources = format!("SELECT DISTINCT resource_ref FROM ontology_finding WHERE state = 'open' AND rule_id LIKE 'defender.cve.%' AND details->'cve_ids' @> {id}::jsonb LIMIT 5000");
    let images = format!(
        "SELECT i->>'image', i->>'package', i->>'version', i->>'fixed' FROM state_kv, jsonb_array_elements(value->'found') i \
         WHERE key = 'runtime:cloud-registry-images:v1' AND i->>'cve' = {} LIMIT 5000",
        pg_quote_literal(advisory)
    );
    let (resources, images) = tokio::join!(db.query_single_readonly(&resources), db.query_single_readonly(&images));
    let image = |row: &Vec<Option<String>>| {
        let found = json!({ "name": cell_str(row, 1), "version": cell_str(row, 2), "fixed": cell_str(row, 3), "vulnerabilities": [advisory], "found_by": "defender" });
        Some((ImageRef::parse(&cell_str(row, 0))?, found))
    };
    Defender {
        resources: resources.map(|found| found.rows.iter().map(|row| cell_str(row, 0)).collect()).unwrap_or_default(),
        images: images.map(|found| found.rows.iter().filter_map(image).collect()).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_names_a_package_only_where_one_can_stand() {
        assert_eq!(package_words("실행 중인 서비스 중 openssl을 쓰는 곳은 어디야?"), ["openssl"]);
        assert_eq!(package_words("CVE-2026-1234 취약점이 있는 서비스는?"), Vec::<String>::new());
        assert_eq!(package_words("Which running services use OpenSSL?"), ["openssl"]);
        // `which` and `patch` are packages too, and nobody asks for them here.
        assert_eq!(package_words("Which services have a patch available?"), Vec::<String>::new());
    }

    fn receipt(codes: &[&str]) -> Value {
        json!({ "analyzer_coverage_limits": codes.iter().map(|c| json!({ "descriptor": { "id": c }, "message": { "text": "" } })).collect::<Vec<_>>(), "osv_db": { "total_advisories": 9 } })
    }

    fn outcome(codes: &[&str]) -> Outcome {
        Outcome { run_id: String::from("r"), receipt: receipt(codes), source: Value::Null, at: String::new(), packages: 3 }
    }

    fn vm(target: &str) -> Service {
        Service {
            id: String::from("s/vm"), name: String::from("vm"), kind: String::from("compute.vm"), namespace: String::new(),
            parts: vec![Part { target: target.to_owned(), start_only: false }], reason: "", off: false, by_approval: true, instances: Vec::new(),
        }
    }

    #[test]
    fn a_service_is_only_checked_when_nothing_was_left_open() {
        let states = |known: &[(&str, Value)]| known.iter().map(|(t, v)| ((*t).to_owned(), v.clone())).collect::<HashMap<_, _>>();
        let lists = [String::from("Debian")];
        let of = |service: &Service, known: &HashMap<String, Value>, result: Option<Outcome>| {
            let results: HashMap<String, Outcome> = result.into_iter().map(|r| (service.parts[0].target.clone(), r)).collect();
            let (state, reasons) = judge(service, known, &results, &lists, 1_800_000_000);
            (state, reasons.into_iter().collect::<Vec<_>>().join(","))
        };
        let row = |state: &'static str, reasons: &str| (state, reasons.to_owned());
        let service = vm("resource://s/vm");
        assert_eq!(of(&service, &states(&[]), None), row("unchecked", "needs_approval"));
        assert_eq!(of(&service, &states(&[("resource://s/vm", json!({ "failure": "vm_stopped" }))]), None), row("unchecked", "vm_stopped"));
        let read = states(&[("resource://s/vm", json!({ "read": true, "failure": "", "read_s": 1_799_990_000 }))]);
        assert_eq!(of(&service, &read, Some(outcome(&[]))), row("checked", ""));
        assert_eq!(of(&service, &read, Some(Outcome { packages: 0, ..outcome(&[]) })), row("partly", "nothing_known"));
        assert_eq!(of(&service, &read, Some(outcome(&["machine.windows_updates", "image.index"]))), row("partly", "windows_updates"));
        let long_ago = states(&[("resource://s/vm", json!({ "read": true, "failure": "", "read_s": 1_790_000_000 }))]);
        assert_eq!(of(&service, &long_ago, Some(outcome(&[]))), row("partly", "old"));
        let image = Service { by_approval: false, ..vm("registry://reg.example/a:1") };
        assert_eq!(of(&image, &states(&[]), None), row("unchecked", "waiting"));
        assert_eq!(of(&Service { reason: "scale_set", ..vm("x") }, &read, None), row("unchecked", "scale_set"));
    }

    #[test]
    fn a_missing_list_says_whether_it_comes_by_itself() {
        let of = |reason, running: bool, problem| waits_for(reason, &json!({ "running": running, "problem": problem }));
        assert_eq!(of("list_missing", true, ""), Some("lists_coming"));
        assert_eq!(of("not_compared", false, "addresses_unreachable"), Some("lists_blocked"));
        assert_eq!(of("no_list", false, "osv_db_refresh_timeout"), None);
        assert_eq!(of("old", true, ""), None);
    }

    #[test]
    fn a_scale_set_is_checked_only_when_every_running_instance_was_read() {
        let set = Service { instances: vec![String::from("resource://s/set/virtualmachines/0"), String::from("resource://s/set/virtualmachines/1")], ..vm("resource://s/set") };
        let ok = || json!({ "read": true, "failure": "", "read_s": 1_799_990_000 });
        let of = |known: &[(&str, Value)], result: bool| {
            let known: HashMap<_, _> = known.iter().map(|(t, v)| ((*t).to_owned(), v.clone())).collect();
            let results = result.then(|| (String::from("resource://s/set"), outcome(&[]))).into_iter().collect();
            let (state, reasons) = judge(&set, &known, &results, &[], 1_800_000_000);
            (state, reasons.into_iter().collect::<Vec<_>>().join(","))
        };
        let (zero, one) = ("resource://s/set/virtualmachines/0", "resource://s/set/virtualmachines/1");
        assert_eq!(of(&[], false), ("unchecked", String::from("needs_approval")));
        assert_eq!(of(&[(zero, json!({ "failure": "vm_agent" }))], false), ("unchecked", String::from("vm_agent")));
        assert_eq!(of(&[(zero, ok())], true), ("partly", String::from("instances_unread")));
        assert_eq!(of(&[(zero, ok()), (one, json!({ "failure": "vm_busy" }))], true), ("partly", String::from("instances_unread,vm_busy")));
        assert_eq!(of(&[(zero, ok()), (one, ok())], true), ("checked", String::new()));
    }

    #[test]
    fn a_scale_set_shows_its_running_instances_and_a_flexible_one_is_left_to_its_machines() {
        let row = |id: &str, mode: &str, capacity: &str| [id, "set", "compute.vm-scale-set", "succeeded", "", mode, capacity].iter().map(|v| Some((*v).to_owned())).collect::<Vec<_>>();
        let (a, b, c, d) = ("s/virtualmachinescalesets/a", "s/virtualmachinescalesets/b", "s/virtualmachinescalesets/c", "s/virtualmachinescalesets/d");
        let sets = super::super::scale_sets::Sets::from([
            (a.to_owned(), BTreeMap::from([(String::from("0"), true), (String::from("1"), false)])),
            (b.to_owned(), BTreeMap::from([(String::from("0"), false)])),
        ]);
        let rows = [row(a, "uniform", "2"), row(b, "uniform", "1"), row(c, "uniform", "3"), row(d, "uniform", "0"), row("s/virtualmachinescalesets/e", "flexible", "2")];
        let found = services(&RunningImages::default(), &rows, &sets, &HashMap::new());
        let of: Vec<_> = found.iter().map(|s| (s.id.as_str(), s.instances.len(), s.off, s.reason)).collect();
        assert_eq!(of, [(a, 1, false, ""), (b, 0, true, ""), (c, 0, false, "scale_set"), (d, 0, true, "")]);
    }

    #[test]
    fn a_search_names_a_vulnerability_or_a_package_with_its_version() {
        let of = |text: &str| wanted(text).map(|w| (w.advisory, w.words.join(" "), w.version));
        let row = |a: &str, b: &str, c: &str| Some((a.to_owned(), b.to_owned(), c.to_owned()));
        assert_eq!(of(" cve-2025-55315 "), row("CVE-2025-55315", "", ""));
        assert_eq!(of("ASP.NET Core 8.0.1"), row("", "aspnet core", "8.0.1"));
        assert_eq!(of(".NET 8"), row("", "microsoftnetcoreappruntime", "8"));
        assert_eq!(of("openssl@3.0.2-0ubuntu1"), row("", "openssl", "3.0.2-0ubuntu1"));
        assert_eq!(of("a"), None);
        assert_eq!(of(""), None);
        assert!(condition(&wanted("x' OR 1=1 --").unwrap()).contains("'x'"));
    }

    #[test]
    fn only_a_web_address_and_a_commit_come_from_the_labels_of_an_image() {
        let labels = json!({ "org.opencontainers.image.source": "https://git.example/shop/web.git", "org.opencontainers.image.revision": "ABCDEF1234567890" });
        assert_eq!(source_of(&labels), json!({ "repository": "https://git.example/shop/web", "commit": "abcdef1234567890" }));
        assert_eq!(source_of(&json!({ "org.opencontainers.image.source": "javascript:alert(1)", "org.opencontainers.image.revision": "main" })), Value::Null);
    }

    #[test]
    fn a_package_of_a_machine_names_its_path_and_programs() {
        let contents = json!({ "source_kind": "machine", "systems": [{ "packages": [
            { "name": "a", "version": "1", "path": "/opt/a", "used": "entrypoint_reachable", "proof": ["shop.service"] }] }] });
        let mut found = [json!({ "name": "a", "version": "1" })];
        places_in(&contents.to_string(), &mut found);
        assert_eq!(found[0], json!({ "name": "a", "version": "1", "used": true, "paths": ["/opt/a"], "programs": ["shop.service"] }));
    }
}
