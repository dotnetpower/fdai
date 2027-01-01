// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Makes each change of a list on real Azure resources and undoes it, through the same checks as in
//! production. Another identity (the Azure CLI) reads every value, so the executor never confirms its
//! own work.
//!
//! `FDAI_VALIDATION_ACTIONS` names a JSON file with the cases, and `FDAI_VALIDATION_RESULTS` the file
//! that gets one line for each. The executor signs in through `IDENTITY_ENDPOINT`, as in Container Apps.

use super::*;
use fdai_agents::change::dated;
use std::process::Command;

const WAIT: Duration = Duration::from_secs(10);
const LONGEST: u64 = 2_700;
/// Azure needs longer for some of these changes than the catalog allows for the usual one.
const TIME_BOX: u64 = 1_800;

/// Azure gives a new mark to everything that it writes, also when the content is the old one again.
fn without_marks(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("etag");
            fields.values_mut().for_each(without_marks);
        }
        Value::Array(all) => all.iter_mut().for_each(without_marks),
        _ => {}
    }
}

/// The value at each place of a case, as the Azure CLI reads it.
fn observe(case: &Value) -> Value {
    let places = case["observe"].as_array().expect("observe");
    Value::from(places.iter().map(|place| {
        // What runs inside a cluster is not in the answers of Azure.
        if let Some(command) = place["command"].as_array() {
            let mut words = command.iter().filter_map(Value::as_str);
            let answer = Command::new(words.next().expect("command")).args(words).output().expect("command");
            return json!(String::from_utf8_lossy(&answer.stdout).trim());
        }
        let url = format!("https://management.azure.com{}", place["url"].as_str().expect("url"));
        let answer = Command::new("az").args(["rest", "--method", "get", "--url", &url]).output().expect("az");
        let text = String::from_utf8_lossy(&answer.stderr).to_string();
        let mut found: Value = fdai_http_runtime::serde_json::from_slice(&answer.stdout).unwrap_or_else(|_| {
            // Something that a change creates is not there before it.
            json!({"missing": text.contains("NotFound") || text.contains("404"), "error": text.chars().take(200).collect::<String>()})
        });
        without_marks(&mut found);
        match place["pointer"].as_str() {
            // Azure shows "nothing" in several ways, for example as no tags and as an empty list of tags.
            Some(pointer) => found
                .pointer(pointer)
                .filter(|value| *value != &json!({}) && *value != &json!([]) && *value != &json!("None"))
                .cloned()
                .unwrap_or(Value::Null),
            None if found["missing"] == true => Value::Null,
            None => json!("exists"),
        }
    }).collect::<Vec<_>>())
}

/// Repeats a request until its answer ends. Returns the last answer.
async fn until_done(lab: &Lab, path: &str, body: &Value, done: impl Fn(&Value) -> bool) -> (u16, Value) {
    let started = now_unix_secs();
    loop {
        let (status, answer) = lab.call(path, body.clone()).await;
        // Azure answers some requests with "busy", and the executor says that nothing is known yet.
        let waits = matches!(status, 202 | 503) || (status == 200 && !done(&answer));
        if !waits || now_unix_secs() - started > LONGEST {
            return (status, answer);
        }
        tokio::time::sleep(WAIT).await;
    }
}

/// Waits until the independent reading is as wanted. Azure shows some changes a moment later.
async fn observed(case: &Value, fits: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..12 {
        let seen = observe(case);
        if fits(&seen) {
            return seen;
        }
        tokio::time::sleep(WAIT).await;
    }
    observe(case)
}

async fn prove(case: &Value) -> Value {
    let logical = |arm: &str| {
        let arm = arm.to_ascii_lowercase();
        let (subscription, path) = arm.strip_prefix("/subscriptions/").and_then(|rest| rest.split_once('/')).expect("an Azure id");
        let digest = sha256_hex_raw(subscription.as_bytes());
        let target = format!("scope-{}/{}", &digest[..16], path.replacen("resourcegroups/", "resource-group/", 1));
        (subscription.to_string(), target)
    };
    let (subscription, target) = logical(case["target"].as_str().expect("target"));
    let action = case["action"].as_str().expect("action");
    let mut parameters = dated(action, &case["parameters"], i64::try_from(now_unix_secs()).expect("clock"));
    if let Some(servers) = case["servers"].as_array() {
        parameters["servers"] = servers.iter().filter_map(Value::as_str).map(|id| json!(logical(id).1)).collect();
    }
    if let Some(workspace) = case["workspace"].as_str() {
        parameters["workspace"] = json!(logical(workspace).1);
    }

    let mut entry = catalog_entry(action);
    for stop in entry["stop_conditions"].as_array_mut().expect("stop conditions") {
        if stop["kind"] == "time_box_exceeded_seconds" {
            stop["seconds"] = json!(TIME_BOX);
        }
    }
    let mut values = BTreeMap::from([
        (format!("subscription:{}", fdai_agents::workload::home(&target)), json!(subscription)),
        (format!("{MODE_KEY_PREFIX}{action}"), json!({"mode": "enforce"})),
        (format!("action-type:{action}"), entry.clone()),
    ]);
    if action == "tool.run-python-on-vm" {
        let (reference, task) = python_task();
        values.insert(format!("task:{reference}"), task);
        parameters["artifact_ref"] = json!(reference);
        parameters["target_resource_ref"] = json!(target);
    }
    let mut lab = Lab::with(Store::Memory(Mutex::new(Memory { values }))).await;
    lab.state.azure = Arc::new(Azure::new());
    lab.state.entitlement_fixture =
        Some(ProjectionDecision::AllowedUntil(Instant::now() + Duration::from_secs(4 * LONGEST)));
    let planned = change::plan(action, &target, &parameters);
    let forward_only = matches!(&planned, Ok(Some(change)) if change.is_forward_only());
    let mut result = json!({"name": case["name"], "action": action, "kind": change::azure_type(&target),
        "parameters": parameters, "forward_only": forward_only});
    if let Ok(Some(change)) = &planned {
        result["operations"] = json!(fdai_agents::permission::operations(change, &target));
    }
    if let Some(command) = case["prepare"].as_array() {
        let mut words = command.iter().filter_map(Value::as_str);
        let answer = Command::new(words.next().expect("command")).args(words).output().expect("prepare");
        assert!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stderr));
    }
    let before = observe(case);
    result["before"] = before.clone();
    let mut request = json!({
        "logical_target": target, "action_type": action, "parameters": parameters,
        "stop_condition": StopCondition::from_catalog(&entry).expect("condition").to_value(),
        "rollback_plan": if forward_only { "state_forward_only" } else { "snapshot_restore" },
        "affected_resources": 1, "blast_radius_limit": 1,
    });
    let (status, dry_run) = lab.call("dry-run", request.clone()).await;
    result["dry_run"] = json!({"status": status, "answer": dry_run});
    if status != 200 || dry_run["passed"] != true {
        result["outcome"] = json!("dry_run_refused");
        result["untouched"] = json!(observe(case) == before);
        return result;
    }
    lab.undo_was_seen(action, &target, &parameters).await;
    for (field, value) in [
        ("approval_id", json!("approval-1")), ("approver_id", json!(APPROVER)),
        ("executor_id", json!("thor-example")), ("rollback_tested", json!(!forward_only)),
        ("dry_run_id", dry_run["dry_run_id"].clone()), ("dry_run_digest", dry_run["dry_run_digest"].clone()),
        ("idempotency_key", json!("run-1")),
    ] {
        request[field] = value;
    }
    lab.approve_as(&request, json!({})).await;

    if case["stopped"] == true {
        lab.set(KILL_SWITCH_KEY, json!({"stopped": true}));
    }
    let started = now_unix_secs();
    let (status, done) = until_done(&lab, "execute", &request, |answer| answer["status"] != DISPATCHING).await;
    result["change"] = json!({"status": status, "state": done["status"], "seconds": now_unix_secs() - started,
        "error": done["error"], "message": done["message"], "provider_error": done["provider_error"]});
    if status != 200 || done["provider_effect_applied"] != true {
        result["outcome"] = json!("not_changed");
        result["untouched"] = json!(observe(case) == before);
        return result;
    }
    let after = observed(case, |seen| *seen != before).await;
    result["after"] = after.clone();
    result["seen_by_another_identity"] = json!(after != before);
    if forward_only {
        result["outcome"] = json!(if after == before { "changed_but_not_seen" } else { "proven_without_undo" });
        return result;
    }

    let started = now_unix_secs();
    let order = lab.order_rollback(&done).await;
    let (status, undone) = until_done(&lab, "rollback", &order, |answer| !answer["rolled_back_at_s"].is_null()).await;
    result["undo"] = json!({"status": status, "state": undone["status"], "seconds": now_unix_secs() - started,
        "error": undone["error"], "message": undone["message"], "provider_error": undone["provider_error"]});
    let restored = observed(case, |seen| *seen == before).await;
    result["restored"] = restored.clone();
    let proven = status == 200 && undone["status"] == "rolled_back" && restored == before && after != before;
    result["outcome"] = json!(if proven { "proven" } else { "undo_not_proven" });
    result
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "changes real Azure resources: needs FDAI_VALIDATION_ACTIONS"]
async fn every_change_of_the_list_works_and_comes_back() {
    // CI runs every ignored test with a database only.
    let Ok(file) = std::env::var("FDAI_VALIDATION_ACTIONS") else { return };
    let results = std::env::var("FDAI_VALIDATION_RESULTS").expect("FDAI_VALIDATION_RESULTS");
    let cases: Vec<Value> =
        fdai_http_runtime::serde_json::from_str(&std::fs::read_to_string(file).expect("cases")).expect("cases");
    let mut failed = Vec::new();
    for case in &cases {
        let result = prove(case).await;
        let wanted = case["outcome"].as_str().unwrap_or("proven");
        if result["outcome"] != wanted {
            failed.push(format!("{}: {}", case["name"], result["outcome"]));
        }
        use std::io::Write as _;
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(&results).expect("results");
        writeln!(log, "{result}").expect("results");
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
