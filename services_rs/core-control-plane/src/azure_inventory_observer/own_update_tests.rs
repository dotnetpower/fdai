// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database};
use super::super::delta_changes::persist_arg_delta_changes;
use super::super::tests::TestResult;
use super::*;
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;

const MINUTE: i64 = 60_000;
/// 2026-01-01T00:00:00Z
const T0: i64 = 1_767_225_600_000;
const SUB: &str = "00000000-0000-0000-0000-0000000000aa";
const INSTALLER: &str = "00000000-0000-0000-0000-0000000000a1";
const STRANGER: &str = "00000000-0000-0000-0000-0000000000e1";
const HOST: &str = "crexample.azurecr.io";
const NEWER: Proof = Proof::Release([0, 7, 15]);

fn installed_long_ago() -> Installed {
    Installed { by: INSTALLER.into(), group: format!("/subscriptions/{SUB}/resourcegroups/rg-fdai"), span_ms: 0..=1, database_since_ms: 0 }
}

fn id_of(group: &str, kind: &str, name: &str) -> String {
    format!("/subscriptions/{SUB}/resourceGroups/{group}/providers/Microsoft.App/{kind}/{name}")
}

fn digest(letter: &str) -> String {
    format!("sha256:{}", letter.repeat(64))
}

/// A change as Azure Resource Graph returns it.
fn change(kind: &str, id: &str, at: i64, correlation: &str, changes: Value) -> Value {
    json!({ "changeTime": format_iso_utc(at), "changeType": kind, "targetResourceId": id, "changedBy": "installer@example.com",
            "correlationId": correlation, "changesCount": changes.as_object().map_or(0, serde_json::Map::len), "changes": changes })
}

/// The records of one request in the Activity Log.
fn request(by: &str, operation: &str, id: &str, at: i64, correlation: &str) -> Vec<Value> {
    let is_create = operation.ends_with("/write") && !operation.starts_with("Microsoft.App/containerApps");
    [("Started", "", 0), ("Accepted", if is_create { "Created" } else { "Accepted" }, 1), ("Succeeded", "", 9)]
        .map(|(status, detail, second)| {
            json!({ "operationName": { "value": operation }, "status": { "value": status }, "subStatus": { "value": detail },
                    "eventTimestamp": format_iso_utc(at + second * 1_000), "resourceId": id, "correlationId": correlation,
                    "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": by } })
        })
        .to_vec()
}

fn image_change(before: &str, after: &str) -> Value {
    json!({
        "properties.latestRevisionName": { "previousValue": "a--1", "newValue": "a--2" },
        "properties.provisioningState": { "previousValue": "InProgress", "newValue": "Succeeded" },
        "properties.template.containers[0].image": { "previousValue": before, "newValue": after },
    })
}

fn new_core() -> String {
    format!("{HOST}/fdai-core-control-plane@{}", digest("b"))
}

/// The changes and the log of one update. It begins at `T0`.
struct Update {
    rows: Vec<Value>,
    log: Vec<Value>,
}

fn update() -> Update {
    let (pull, migrate, app) = (id_of("rg-fdai", "jobs", PULL_JOB), id_of("rg-fdai", "jobs", MIGRATION_JOB), id_of("rg-fdai", "containerApps", "fdai-ca-core"));
    let mut log = Vec::new();
    for (operation, id, minute, correlation) in [
        ("Microsoft.App/jobs/write", &pull, 0, "c-pull"),
        ("Microsoft.App/jobs/delete", &pull, 2, "c-pull-end"),
        ("Microsoft.App/jobs/write", &migrate, 3, "c-migrate"),
        ("Microsoft.App/jobs/delete", &migrate, 5, "c-migrate-end"),
        ("Microsoft.App/containerApps/write", &app, 6, "c-app"),
    ] {
        log.extend(request(INSTALLER, operation, id, T0 + minute * MINUTE, correlation));
    }
    let rows = vec![
        change("Delete", &pull, T0 + 12 * MINUTE, "c-pull-end", json!({})),
        change("Delete", &migrate, T0 + 6 * MINUTE, "c-migrate-end", json!({})),
        change("Update", &app, T0 + 7 * MINUTE, "c-app", image_change(&format!("{HOST}/fdai-core-control-plane:0.7.14"), &new_core())),
    ];
    Update { rows, log }
}

impl Update {
    /// `O` for a part of the update, `R` for a return to an older version, `W` for waiting, `-` for a change that is told, in the order of the rows.
    fn judged_at(&self, installed: &Installed, now: i64, new: Proof) -> String {
        let acts: Vec<Act> = self.log.iter().filter_map(Act::read).collect();
        let log = Log { acts: &acts, installed };
        let found = candidates(&self.rows, installed, "db-host");
        let of = |row: &Value| {
            let id = deterministic_arg_change_node_id(&parse_arg_delta_change_rows_bounded(std::slice::from_ref(row), "", 1).0[0]);
            match found.iter().find(|one| one.id == id).map(|one| log.judge(one, now, &|image| if image.2 == digest("a") { Proof::Release([0, 7, 14]) } else { new })) {
                Some(Verdict::Own(Work::Return { from, to, since })) => {
                    assert!(from > to && since == "c-app", "{from:?} {to:?} {since}");
                    'R'
                }
                Some(Verdict::Own(work)) => {
                    assert!(["c-pull", "c-migrate", INSTALLATION].contains(&work.key().as_str()), "{work:?}");
                    'O'
                }
                Some(Verdict::Wait) => 'W',
                _ => '-',
            }
        };
        self.rows.iter().map(of).collect()
    }

    fn judged(&self) -> String {
        self.judged_at(&installed_long_ago(), T0 + 60 * MINUTE, NEWER)
    }

    fn with_app(changes: Value) -> Self {
        let mut one = update();
        one.rows[2] = change("Update", &id_of("rg-fdai", "containerApps", "fdai-ca-core"), T0 + 7 * MINUTE, "c-app", changes);
        one
    }
}

#[test]
fn an_update_is_recognized_as_one() {
    assert_eq!(update().judged(), "OOO");
    // Azure can date a change by the tags that the update writes later.
    let mut late = update();
    late.rows[2]["correlationId"] = json!("c-tags");
    assert_eq!(late.judged(), "OOO");
    // The Console keeps the image of the Core in a setting.
    let mut both = image_change(&format!("{HOST}/fdai-console-v1@{}", digest("a")), &format!("{HOST}/fdai-console-v1@{}", digest("c")));
    both["properties.template.containers[0].env[20].value"] =
        json!({ "previousValue": format!("{HOST}/fdai-core-control-plane@{}", digest("a")), "newValue": new_core() });
    both["tags.fdai:baseline"] = json!({ "newValue": "x" });
    // An older app learns the name of the database.
    both["properties.template.containers[0].env[22].name"] = json!({ "previousValue": null, "newValue": "FDAI_DATABASE_HOST" });
    both["properties.template.containers[0].env[22].value"] = json!({ "previousValue": null, "newValue": "db-host" });
    for (part, value) in [("name", "FDAI_OTHER"), ("value", "db-of-somebody-else")] {
        let mut wrong = both.clone();
        wrong[format!("properties.template.containers[0].env[22].{part}")]["newValue"] = json!(value);
        assert_eq!(Update::with_app(wrong).judged(), "OO-", "{value}");
    }
    let mut replaced = both.clone();
    replaced["properties.template.containers[0].env[22].value"]["previousValue"] = json!("db-before");
    assert_eq!(Update::with_app(replaced).judged(), "OO-");
    assert_eq!(Update::with_app(both).judged(), "OOO");
}

#[test]
fn another_account_with_the_same_names_is_told() {
    for at in 0..5 {
        let mut one = update();
        for record in &mut one.log[at * 3..at * 3 + 3] {
            record["claims"] = json!({ "http://schemas.microsoft.com/identity/claims/objectidentifier": STRANGER });
        }
        let told = one.judged();
        // Who makes the job of an update also decides about the changes after it.
        let expected = ["-OO", "-OO", "O-O", "O-O", "OO-"][at];
        assert_eq!(told, expected, "request {at}");
    }
    // Somebody else changed the app or the job in between.
    for (kind, name, operation, expected) in [
        ("containerApps", "fdai-ca-core", "Microsoft.App/containerApps/write", "OO-"),
        ("jobs", PULL_JOB, "Microsoft.App/jobs/start/action", "-OO"),
        ("jobs", MIGRATION_JOB, "Microsoft.App/jobs/write", "O-O"),
    ] {
        let mut one = update();
        let minute = if name == MIGRATION_JOB { 4 } else { 1 };
        one.log.extend(request(STRANGER, operation, &id_of("rg-fdai", kind, name), T0 + minute * MINUTE, "c-other"));
        assert_eq!(one.judged(), expected, "{name}");
    }
}

#[test]
fn another_place_or_time_is_told() {
    let mut elsewhere = update();
    for row in &mut elsewhere.rows {
        row["targetResourceId"] = json!(row["targetResourceId"].as_str().expect("id").replace("rg-fdai", "rg-fdai-2"));
    }
    assert_eq!(elsewhere.judged(), "---");
    // The jobs were there for longer than an update takes, or they are not new.
    let mut old = update();
    for record in old.log.iter_mut().filter(|record| record["operationName"]["value"] == "Microsoft.App/jobs/write") {
        record["eventTimestamp"] = json!(format_iso_utc(T0 - LONGEST_UPDATE_MS));
    }
    assert_eq!(old.judged(), "---");
    let mut known = update();
    for record in &mut known.log {
        record["subStatus"] = json!({ "value": "OK" });
    }
    assert_eq!(known.judged(), "---");
    // An app that changes without an update.
    let mut alone = update();
    alone.log.drain(..12);
    assert_eq!(alone.judged(), "---");
}

#[test]
fn an_app_with_anything_but_a_signed_new_image_is_told() {
    let before = format!("{HOST}/fdai-core-control-plane@{}", digest("a"));
    assert_eq!(update().judged_at(&installed_long_ago(), T0 + 60 * MINUTE, Proof::Nothing), "OO-");
    for after in [
        format!("{HOST}/fdai-core-control-plane:0.7.14"),
        format!("{HOST}/other@{}", digest("b")),
        format!("other.azurecr.io/fdai-core-control-plane@{}", digest("b")),
    ] {
        assert_eq!(Update::with_app(image_change(&before, &after)).judged(), "OO-", "{after}");
    }
    let outside = format!("registry.example.com/fdai-core-control-plane@{}", digest("a"));
    assert_eq!(Update::with_app(image_change(&outside, &outside)).judged(), "OO-", "a token never goes to another host");
    for key in [
        "properties.configuration.ingress.external",
        "properties.template.containers[0].env[3].value",
        "properties.template.containers[0].command[0]",
        "properties.template.containers[0].env[3].name",
        "identity.type",
    ] {
        let mut more = image_change(&before, &new_core());
        more[key] = json!({ "previousValue": "a", "newValue": "b" });
        assert_eq!(Update::with_app(more).judged(), "OO-", "{key}");
    }
    let mut hidden = update();
    hidden.rows[2]["changesCount"] = json!(9);
    assert_eq!(hidden.judged(), "OO-", "Azure left changes out");
}

#[test]
fn a_late_log_is_waited_for_and_never_longer_than_ten_minutes() {
    let (installed, mut one) = (installed_long_ago(), update());
    let log = std::mem::take(&mut one.log);
    assert_eq!(one.judged_at(&installed, T0 + 13 * MINUTE, NEWER), "WWW");
    assert_eq!(one.judged_at(&installed, T0 + 18 * MINUTE, NEWER), "W--");
    assert_eq!(one.judged_at(&installed, T0 + 22 * MINUTE, NEWER), "---");
    // What is known already speaks against it.
    one.log = request(STRANGER, "Microsoft.App/jobs/delete", &id_of("rg-fdai", "jobs", PULL_JOB), T0 + 2 * MINUTE, "c-pull-end");
    assert_eq!(one.judged_at(&installed, T0 + 13 * MINUTE, Proof::Nothing), "-W-");
    one.log = log;
    assert_eq!(one.judged_at(&installed, T0 + 13 * MINUTE, Proof::Unknown), "OOW");
    assert_eq!(one.judged_at(&installed, T0 + 60 * MINUTE, Proof::Unknown), "OO-");
}

/// Azure as it answers for one resource. A read of the group would find a crowd that never ends.
fn azure<'a>(log: &'a [Value], failing: &'a [&'a str]) -> impl Fn(String) -> SourceFuture<'a, Value> + Send + Sync + 'a {
    move |path| {
        let asked = path.split_once("resourceUri%20eq%20%27").and_then(|(_, rest)| rest.split_once("%27")).map(|(id, _)| id.replace("%2F", "/"));
        Box::pin(async move {
            let Some(asked) = asked else { return Ok(json!({ "value": [], "nextLink": format!("{}{path}", crate::azure_log_observer::ARM_BASE_URL) })) };
            if failing.iter().any(|name| asked.ends_with(name)) {
                return Err(String::from("http 429: slow down"));
            }
            let is_there = |item: &&Value| item["resourceId"].as_str().is_some_and(|id| id.to_ascii_lowercase().starts_with(&asked));
            Ok(json!({ "value": log.iter().filter(is_there).collect::<Vec<_>>() }))
        })
    }
}

#[tokio::test]
async fn the_log_is_read_for_the_changed_resources_and_not_for_the_group() {
    let (installed, mut one) = (installed_long_ago(), update());
    let (web, busy) = (id_of("rg-fdai", "containerApps", "fdai-ca-web"), id_of("rg-fdai", "containerApps", "fdai-ca-core-2"));
    one.log.extend(request(STRANGER, "Microsoft.App/containerApps/write", &busy, T0 + 6 * MINUTE, "c-busy"));
    one.log.extend(request(STRANGER, "Microsoft.App/containerApps/authConfigs/write", &format!("{web}/authConfigs/current"), T0 + 6 * MINUTE, "c-auth"));
    one.rows.push(change("Update", &web, T0 + 7 * MINUTE, "c-web", json!({ "properties.x": { "newValue": "y" } })));
    let open = candidates(&one.rows, &installed, "db-host");
    let paths = resources_to_read(&open, &one.rows, &installed.group);
    let names: Vec<&str> = paths.iter().map(|path| name_of(path)).collect();
    assert_eq!(names, ["fdai-ca-core", "fdai-ca-web", MIGRATION_JOB, PULL_JOB]);
    let (acts, unread) = read_log(&azure(&one.log, &[]), &paths, (T0 - MINUTE, T0 + 60 * MINUTE)).await;
    assert!(unread.is_empty(), "{unread:?}");
    // The parts of a resource are read with it, and another one with a similar name is not.
    assert_eq!(acts.iter().filter(|act| act.by == STRANGER).map(|act| name_of(&act.path)).collect::<BTreeSet<_>>(), BTreeSet::from(["current"]));
    let log = Log { acts: &acts, installed: &installed };
    let verdict = |change: &Candidate| log.judge(change, T0 + 60 * MINUTE, &|image| if image.2 == digest("a") { Proof::Release([0, 7, 14]) } else { NEWER });
    assert!(open.iter().all(|change| verdict(change) == Verdict::Own(Work::Update(String::from("c-pull")))));
}

#[tokio::test]
async fn a_change_waits_for_an_unread_log_and_never_longer_than_fifteen_minutes() {
    let (installed, one) = (installed_long_ago(), update());
    let open = candidates(&one.rows, &installed, "db-host");
    let paths = resources_to_read(&open, &one.rows, &installed.group);
    // The changes are 12, 6 and 7 minutes after `T0`: the pull job, the migration job and the app.
    let of = |unread: &BTreeMap<String, String>, now: i64| {
        let mut updates = OwnUpdates::default();
        let mut found: Vec<(i64, char)> = open.iter().map(|change| {
            let is_readable = updates.is_readable(change, unread, &installed.group, now);
            (change.at_ms, if is_readable { 'R' } else if updates.waits(&change.id) { 'W' } else { '-' })
        }).collect();
        found.sort_unstable();
        found.into_iter().map(|(_, one)| one).collect::<String>()
    };
    let read = |failing: &'static [&'static str]| { let (log, paths) = (&one.log, &paths); async move { read_log(&azure(log, failing), paths, (T0, T0 + 60 * MINUTE)).await.1 } };
    let app = read(&["fdai-ca-core"]).await;
    assert_eq!(of(&app, T0 + 13 * MINUTE), "RWR", "one unread resource holds back nothing else");
    assert_eq!(of(&app, T0 + 22 * MINUTE), "R-R");
    let job = read(&[PULL_JOB]).await;
    assert_eq!(of(&job, T0 + 13 * MINUTE), "WWW", "the job dates the whole update");
    assert_eq!(of(&job, T0 + 21 * MINUTE + MINUTE / 2), "-WW");
    assert_eq!(of(&job, T0 + 27 * MINUTE), "---");
    assert!(LOG_IS_UNREAD_MS < super::super::change_window::OVERLAP_MS, "or a change that waits would be lost");
}

#[test]
fn a_deleted_job_with_another_name_waits_for_nothing() {
    let row = change("Delete", &id_of("rg-fdai", "jobs", "a-chosen-name"), T0, "c-end", json!({}));
    assert!(candidates(&[row], &installed_long_ago(), "db-host").is_empty());
}

#[test]
fn another_job_counts_only_while_fdai_is_installed() {
    let job = id_of("rg-fdai", "jobs", "a-chosen-name");
    let mut log = request(INSTALLER, "Microsoft.App/jobs/write", &job, T0, "c-own-job");
    log.extend(request(INSTALLER, "Microsoft.App/jobs/delete", &job, T0 + 5 * MINUTE, "c-end"));
    let one = Update { rows: vec![change("Delete", &job, T0 + 6 * MINUTE, "c-end", json!({}))], log };
    assert_eq!(one.judged(), "-");
    let new = Installed { span_ms: T0 - MINUTE..=T0 + 60 * MINUTE, database_since_ms: T0, ..installed_long_ago() };
    assert_eq!(one.judged_at(&new, T0 + 60 * MINUTE, NEWER), "O");
}

#[test]
fn an_installation_does_not_belong_to_an_update_of_the_fdai_before_it() {
    let store = format!("/subscriptions/{SUB}/resourceGroups/rg-fdai/providers/Microsoft.Storage/storageAccounts/stexample");
    let app = id_of("rg-fdai", "containerApps", "fdai-ca-core");
    let mut one = update();
    // The new FDAI has its database two hours after the update of the old one.
    let new = Installed { span_ms: T0..=T0 + 180 * MINUTE, database_since_ms: T0 + 120 * MINUTE, ..installed_long_ago() };
    let (stored, written) = (T0 + 100 * MINUTE, T0 + 125 * MINUTE);
    one.log.extend(request(INSTALLER, "Microsoft.Storage/storageAccounts/write", &store, stored, "c-store"));
    one.log.extend(request(INSTALLER, "Microsoft.App/containerApps/write", &app, written, "c-new"));
    // A new app looks like this some seconds after it was created.
    let started = json!({ "properties.provisioningState": { "previousValue": "InProgress", "newValue": "Succeeded" } });
    one.rows = vec![change("Create", &store, stored + MINUTE, "c-store", json!({})), change("Update", &app, written + MINUTE, "c-new", started)];
    let acts: Vec<Act> = one.log.iter().filter_map(Act::read).collect();
    let log = Log { acts: &acts, installed: &new };
    let works: Vec<Verdict> = candidates(&one.rows, &new, "db-host").iter().map(|found| log.judge(found, T0 + 240 * MINUTE, &|_| NEWER)).collect();
    assert_eq!(works, [Verdict::Other, Verdict::Own(Work::Installation)], "the start of the app raises no alert, so it needs no work");
}

#[test]
fn two_changes_that_are_stored_as_one_must_both_fit() {
    let mut one = update();
    let mut twin = one.rows[2].clone();
    twin["changes"]["properties.template.containers[0].command[0]"] = json!({ "newValue": "sh" });
    twin["changesCount"] = json!(4);
    one.rows.push(twin);
    assert_eq!(one.judged(), "OO--");
}

fn installing() -> Installed {
    Installed { span_ms: T0 - 120 * MINUTE..=T0 + 60 * MINUTE, database_since_ms: T0, ..installed_long_ago() }
}

/// The installation creates a store, connects it with an endpoint of its own, and removes its probe.
fn setup() -> Update {
    let own = |name: &str| format!("/subscriptions/{SUB}/resourceGroups/rg-fdai/providers/{name}");
    let (store, probe) = (own("Microsoft.Storage/storageAccounts/stexample"), own("Microsoft.ContainerInstance/containerGroups/ci-probe"));
    let mut log = request(INSTALLER, "Microsoft.Storage/storageAccounts/write", &store, T0, "c-store");
    log.extend(request(INSTALLER, "Microsoft.ContainerInstance/containerGroups/write", &probe, T0, "c-probe"));
    log.extend(request(INSTALLER, "Microsoft.ContainerInstance/containerGroups/delete", &probe, T0 + 5 * MINUTE, "c-probe-end"));
    // Azure connects the endpoint with an account of its own.
    log.extend(request("00000000-0000-0000-0000-0000000000f1", "Microsoft.Storage/storageAccounts/privateEndpointConnectionProxies/write", &store, T0 + MINUTE, "c-net"));
    let endpoint = own("Microsoft.Network/privateEndpoints/pep-file");
    let connected = json!({ "properties.privateEndpointConnections[0].properties.privateEndpoint.id": { "previousValue": null, "newValue": endpoint } });
    let rows = vec![
        change("Create", &store, T0 + MINUTE, "c-store", json!({})),
        change("Update", &store, T0 + 2 * MINUTE, "c-net", connected),
        change("Delete", &probe, T0 + 6 * MINUTE, "c-probe-end", json!({})),
    ];
    Update { rows, log }
}

#[test]
fn an_installation_is_recognized_and_only_while_it_runs() {
    let late = T0 + 90 * MINUTE;
    assert_eq!(setup().judged_at(&installing(), late, NEWER), "OOO");
    assert_eq!(setup().judged(), "---", "installed long ago");
    let ended = Installed { database_since_ms: T0 - 40 * MINUTE, ..installing() };
    assert_eq!(setup().judged_at(&ended, late, NEWER), "---");
    // The act of somebody else can show later, so nothing counts before ten minutes are over.
    assert_eq!(setup().judged_at(&installing(), T0 + 11 * MINUTE + MINUTE / 2, NEWER), "OWW");
    let silent = Update { log: Vec::new(), ..setup() };
    assert_eq!(silent.judged_at(&installing(), T0 + 5 * MINUTE, NEWER), "WWW");
    assert_eq!(silent.judged_at(&installing(), late, NEWER), "---");
}

#[test]
fn an_act_that_only_looks_like_an_installation_is_told() {
    let judged = |one: &Update| one.judged_at(&installing(), T0 + 90 * MINUTE, NEWER);
    // Somebody else touched the store, or a part of it.
    for (part, operation) in [("", "write"), ("", "listAccountSas/action"), ("/fileServices/default", "fileServices/write")] {
        let mut one = setup();
        let store = format!("{}{part}", one.rows[0]["targetResourceId"].as_str().expect("id"));
        one.log.extend(request(STRANGER, &format!("Microsoft.Storage/storageAccounts/{operation}"), &store, T0 + MINUTE, "c-other"));
        assert_eq!(judged(&one), "--O", "{operation}");
        assert_eq!(one.judged_at(&installing(), T0 + 3 * MINUTE, NEWER), "--W", "it is told at once");
    }
    // The probe was there before, or somebody else deleted it.
    let mut old = setup();
    old.log.iter_mut().for_each(|record| record["subStatus"] = json!({ "value": "OK" }));
    old.log.iter_mut().filter(|record| record["correlationId"] == "c-probe").for_each(|record| record["subStatus"] = json!({ "value": "Updated" }));
    assert_eq!(judged(&old), "OO-");
    let mut other = setup();
    other.rows[2]["correlationId"] = json!("c-other");
    assert_eq!(judged(&other), "OO-");
    // An endpoint of somebody else, a public address, an image, a weaker setting, or a change that Azure left out.
    let update = |changes: Value| {
        let mut one = setup();
        one.rows[1]["changesCount"] = json!(changes.as_object().map_or(0, serde_json::Map::len));
        one.rows[1]["changes"] = changes;
        judged(&one)
    };
    let new = |key: &str, value: &str| update(json!({ key: { "previousValue": "a", "newValue": value } }));
    let foreign = format!("/subscriptions/{SUB}/resourceGroups/rg-fdai-2/providers/Microsoft.Network/privateEndpoints/pep");
    assert_eq!(new("properties.privateEndpointConnections[1].properties.privateEndpoint.id", &foreign), "O-O");
    assert_eq!(new("properties.template.containers[0].image", "registry.example.com/x"), "O-O");
    assert_eq!(new("properties.publicNetworkAccess", "Enabled"), "O-O");
    assert_eq!(new("properties.minimumTlsVersion", "TLS1_2"), "OOO");
    let mut hidden = setup();
    hidden.rows[1]["changesCount"] = json!(9);
    assert_eq!(judged(&hidden), "O-O");
    // Kinds that an installation does not create.
    for kind in ["Microsoft.Network/publicIPAddresses", "Microsoft.Compute/virtualMachines", "Microsoft.Authorization/locks"] {
        let id = format!("/subscriptions/{SUB}/resourceGroups/rg-fdai/providers/{kind}/one");
        let log = [request(INSTALLER, &format!("{kind}/write"), &id, T0, "c-made"), request(INSTALLER, &format!("{kind}/delete"), &id, T0 + MINUTE, "c-end")].concat();
        let rows = vec![change("Create", &id, T0, "c-made", json!({})), change("Delete", &id, T0 + MINUTE, "c-end", json!({}))];
        assert_eq!(judged(&Update { rows, log }), "--", "{kind}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_update_is_one_low_alert_and_stays_in_the_history() {
    with_temp_database(|db| async move {
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let (one, installed) = (update(), installed_long_ago());
        let found = candidates(&one.rows, &installed, "db-host");
        let mut updates = OwnUpdates::default();
        for one in &found {
            let own = BTreeMap::from([(Work::Update(String::from("c-pull")), vec![one])]);
            updates.own.extend(record(&db.config, &installed, &own).await);
        }
        assert_eq!(updates.own.len(), 3);
        let held = change("Delete", &id_of("rg-fdai", "jobs", PULL_JOB), T0 + 20 * MINUTE, "c-new", json!({}));
        updates.held.insert(candidates(std::slice::from_ref(&held), &installed, "db-host")[0].id.clone());
        let mut rows = one.rows.clone();
        rows.push(held);
        let stored = persist_arg_delta_changes(&db.config, &rows, 1, &format_iso_utc(T0 + 21 * MINUTE), &updates).await;
        assert!(stored.complete);
        let nodes = "SELECT count(*)::text FROM ontology_resource WHERE object_type = 'Change'";
        let alerts = "SELECT string_agg(value->>'category' || '|' || (value->>'severity'), ',') FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        let cell = |rows: Vec<Vec<String>>| rows[0][0].clone();
        assert_eq!(cell(query(&db.config, nodes).await), "3", "the one that waits comes with the next read");
        assert_eq!(cell(query(&db.config, alerts).await), "fdai_installation_update|low");
        let listed = "SELECT value->>'observation' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
        let text = cell(query(&db.config, listed).await);
        let expected = "[items=delete:microsoft.app/jobs/caj-fdai-update-migrate,delete:microsoft.app/jobs/caj-fdai-update-pull,update:microsoft.app/containerapps/fdai-ca-core]";
        assert!(text.ends_with(expected), "a second read keeps what the first one listed: {text}");
        // Two apps that go back together share one high alert, also when they come with two reads.
        let back = Work::Return { from: [0, 7, 15], to: [0, 7, 14], since: String::from("c-back") };
        for name in ["fdai-ca-core", "fdai-ca-console"] {
            let row = change("Update", &id_of("rg-fdai", "containerApps", name), T0 + 30 * MINUTE, name, image_change(&core(":0.7.15"), &core(":0.7.14")));
            let found = candidates(&[row], &installed, "db-host");
            assert_eq!(record(&db.config, &installed, &BTreeMap::from([(back.clone(), vec![&found[0]])])).await.len(), 1);
        }
        let raised = "SELECT (value->>'severity') || '|' || (value->>'observation') FROM state_kv WHERE value->>'category' = 'fdai_installation_downgrade'";
        let raised = query(&db.config, raised).await;
        assert_eq!(raised.len(), 1);
        assert!(raised[0][0].starts_with("high|FDAI went back from version 0.7.15 to 0.7.14. ") && raised[0][0].contains("fdai-ca-console,update:"), "{raised:?}");
        TestResult::Ok(())
    })
    .await;
}

fn core(reference: &str) -> String {
    format!("{HOST}/fdai-core-control-plane{reference}")
}

#[test]
fn only_a_higher_version_is_an_update() {
    let late = T0 + 60 * MINUTE;
    let judged = |before: &str, new: Proof| Update::with_app(image_change(&core(before), &new_core())).judged_at(&installed_long_ago(), late, new);
    let release = |patch: u64| Proof::Release([0, 7, patch]);
    let known = format!("@{}", digest("a"));
    for before in [":0.7.14", known.as_str()] {
        assert_eq!(judged(before, release(15)), "OOO");
        assert_eq!(judged(before, release(14)), "OO-", "another build of the same version");
        assert_eq!(judged(before, release(9)), "OOR", "9 is lower than 14");
        assert_eq!(judged(before, Proof::Nothing), "OO-");
        assert_eq!(judged(before, Proof::Unknown), "OO-");
    }
    for before in [":latest", ":0.0.0-ci", ""] {
        assert_eq!(judged(before, release(15)), "OO-", "{before}: the version before is unknown");
    }
    // The version before cannot be read from the registry.
    let unread = format!("@{}", digest("d"));
    assert_eq!(judged(&unread, Proof::Nothing), "OO-");
    // One image that goes down decides, although another one goes up.
    let mut mixed = image_change(&core(":0.7.14"), &new_core());
    mixed["properties.template.containers[0].env[20].value"] = json!({ "previousValue": core(":0.7.18"), "newValue": new_core() });
    assert_eq!(Update::with_app(mixed).judged_at(&installed_long_ago(), late, NEWER), "OOR");
}

#[test]
fn a_return_to_an_older_version_needs_no_update_and_only_the_installer() {
    let (installed, late) = (installed_long_ago(), T0 + 60 * MINUTE);
    let older = Proof::Release([0, 7, 9]);
    // Without the jobs of an update, and to a digest or to the tag of the installation.
    for after in [new_core(), core(":0.7.9")] {
        let mut one = Update::with_app(image_change(&core(":0.7.14"), &after));
        one.log.drain(..12);
        assert_eq!(one.judged_at(&installed, late, older), "--R", "{after}");
        assert_eq!(one.judged_at(&installed, late, Proof::Nothing), "---", "{after}");
        let log = std::mem::take(&mut one.log);
        assert_eq!(one.judged_at(&installed, T0 + 9 * MINUTE, older), "WWW");
        assert_eq!(one.judged_at(&installed, late, older), "---");
        one.log = log.into_iter().map(|mut record| { record["claims"] = json!({}); record }).collect();
        assert_eq!(one.judged_at(&installed, T0 + 9 * MINUTE, older), "WW-", "somebody else is told at once");
    }
    // Another setting changed along.
    let mut more = image_change(&core(":0.7.14"), &new_core());
    more["properties.configuration.ingress.external"] = json!({ "previousValue": "False", "newValue": "True" });
    assert_eq!(Update::with_app(more).judged_at(&installed, late, older), "OO-");
    // A higher version by its tag is no update, because the tag can be moved.
    assert_eq!(Update::with_app(image_change(&core(":0.7.14"), &core(":0.7.15"))).judged(), "OO-");
}

#[test]
fn a_return_is_a_high_alert_with_both_versions() {
    let work = Work::Return { from: [0, 7, 24], to: [0, 7, 18], since: String::from("c-app") };
    let event = alert(&installed_long_ago(), &work, T0, &BTreeSet::from([String::from("update:microsoft.app/containerapps/ca-core")]));
    assert_eq!((event.alert_kind.as_str(), event.severity), ("fdai_installation_downgrade", AlertSeverity::High));
    assert!(event.summary.starts_with("FDAI went back from version 0.7.24 to 0.7.18. "), "{}", event.summary);
    assert!(event.summary.ends_with("[items=update:microsoft.app/containerapps/ca-core]"));
    assert!(!fdai_domain_core::alert_mute::can_be_muted(&event.alert_kind));
    let again = Work::Return { from: [0, 7, 24], to: [0, 7, 18], since: String::from("c-later") };
    assert_ne!(work.key(), again.key(), "the next return is told again");
}
