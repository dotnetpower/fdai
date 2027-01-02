// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use fdai_agents::{python_task, revision};
use crate::store::Memory;
use fdai_http_runtime::axum::response::IntoResponse as _;
use fdai_agents::promotion::{
    KILL_SWITCH_KEY, KILL_SWITCH_ON, MODE_KEY_PREFIX, READ_ONLY_POLICY, RUNTIME_POLICY_KEY,
};
use fdai_agents::safeguard::UNDO_VERIFIED;
use fdai_http_runtime::event_seal;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

mod live_proof;
mod sizes_and_rules;

const SUBSCRIPTION: &str = "00000000-0000-0000-0000-000000000001";
const APPROVER: &str = "approver@example.com";

/// Answers like Azure Resource Manager for one resource.
#[derive(Default)]
struct FakeAzure {
    tags: Mutex<BTreeMap<String, String>>,
    /// The resource, or its blob service.
    resource: Mutex<Value>,
    /// What the resource looks like when the accepted work is finished.
    unfinished: Mutex<Option<Value>>,
    /// The next change is applied, but its answer is lost.
    lose_answer: AtomicU64,
    /// This many reads of the tags fail after the first change.
    broken: AtomicU64,
    refuse: AtomicU64,
    /// So many changes are turned away, because Azure is still busy with an earlier one.
    busy: AtomicU64,
    changes: AtomicU64,
    /// A command on the machine, as Azure stores it.
    command: Mutex<Option<Value>>,
    /// Somebody else changes the resource between our read and our write.
    interfere: Mutex<Option<Value>>,
    /// How the accepted work goes on. Until it ends, the resource keeps its value. Without it, the
    /// answer names no such work.
    work: Mutex<Option<Value>>,
    /// Roles and deny assignments by list name. A list that is not here is refused.
    access: Mutex<Value>,
    /// The deployment stack beside a virtual network.
    stack: Mutex<Option<Value>>,
}

impl FakeAzure {
    /// Whether the resource of this test is a virtual network with a web server.
    fn stack_lab(&self) -> bool {
        self.resource.lock().expect("resource")["web_subnet"].is_string()
    }
}

async fn tags_answer(State(azure): State<Arc<FakeAzure>>, body: String) -> Answer {
    // For a resource group without any tag, Azure leaves out the whole field.
    let tags = |azure: &FakeAzure| {
        let known = azure.tags.lock().expect("tags");
        json!({"properties": if known.is_empty() { json!({}) } else { json!({"tags": *known}) }})
    };
    if body.is_empty() {
        let changed = azure.changes.load(Ordering::SeqCst) > 0;
        let next = |left: u64| (changed && left > 0).then(|| left - 1);
        if azure.broken.try_update(Ordering::SeqCst, Ordering::SeqCst, next).is_ok() {
            return (StatusCode::BAD_GATEWAY, Json(Value::Null));
        }
        return (StatusCode::OK, Json(tags(&azure)));
    }
    if azure.refuse.load(Ordering::SeqCst) > 0 {
        let message = "The client 'x' with object id 'y' does not have authorization to perform action 'Microsoft.Resources/tags/write' over scope '/subscriptions/z' or the scope is invalid.";
        return (StatusCode::FORBIDDEN, Json(json!({"error": {"code": "AuthorizationFailed", "message": message}})));
    }
    azure.changes.fetch_add(1, Ordering::SeqCst);
    let body: Value = fdai_http_runtime::serde_json::from_str(&body).expect("body");
    for (name, value) in body["properties"]["tags"].as_object().expect("tags") {
        let mut stored = azure.tags.lock().expect("tags");
        match body["operation"].as_str() {
            Some("Merge") => {
                stored.insert(name.clone(), value.as_str().expect("value").to_string());
            }
            Some("Delete") => {
                stored.remove(name);
            }
            other => panic!("unexpected operation {other:?}"),
        }
    }
    if azure.lose_answer.swap(0, Ordering::SeqCst) > 0 {
        return (StatusCode::BAD_GATEWAY, Json(Value::Null));
    }
    (StatusCode::OK, Json(tags(&azure)))
}

/// Replaces the given fields and keeps the others, like a PATCH request.
fn merge(stored: &mut Value, new: &Value) {
    match new.as_object() {
        Some(fields) => fields.iter().for_each(|(name, value)| merge(&mut stored[name], value)),
        None => *stored = new.clone(),
    }
}

/// Answers like the interface of an AKS cluster with one app.
fn cluster_answer(
    azure: &FakeAzure,
    method: &fdai_http_runtime::axum::http::Method,
    path: &str,
    headers: &fdai_http_runtime::axum::http::HeaderMap,
    body: &str,
) -> Answer {
    let mut stored = azure.resource.lock().expect("resource");
    match (method.as_str(), path) {
        ("GET", "/apis/autoscaling/v2/namespaces/shop/horizontalpodautoscalers") => {
            return (StatusCode::OK, Json(json!({"items": stored["autoscalers"].as_array().cloned().unwrap_or_default()})));
        }
        ("GET", "/apis/apps/v1/namespaces/shop/deployments/web") => {}
        ("PATCH", "/apis/apps/v1/namespaces/shop/deployments/web") => {
            assert_eq!(headers["content-type"], "application/merge-patch+json");
            azure.changes.fetch_add(1, Ordering::SeqCst);
            merge(&mut stored["app"], &fdai_http_runtime::serde_json::from_str(body).expect("body"));
            let next = stored["app"]["metadata"]["generation"].as_i64().unwrap_or(0) + 1;
            stored["app"]["metadata"]["generation"] = json!(next);
        }
        other => panic!("unexpected request {other:?}"),
    }
    (StatusCode::OK, Json(stored["app"].clone()))
}

/// A new template becomes a new revision, which serves as soon as it runs.
fn deploy_revision(stored: &mut Value, suffix: &str) {
    let name = format!("vm-1--{suffix}");
    let template = stored["properties"]["template"].clone();
    let starts = template["containers"][0]["image"] != stored["does_not_start"];
    let made = format!("2026-12-29T00:00:{:02}Z", stored["revisions"].as_array().map_or(0, Vec::len));
    let one = json!({"name": name, "properties": {"active": true, "createdTime": made, "template": template,
        "provisioningState": if starts { "Provisioned" } else { "Failed" }}});
    stored["revisions"].as_array_mut().expect("revisions").push(one);
    stored["properties"]["latestRevisionName"] = json!(name);
    if starts {
        stored["properties"]["latestReadyRevisionName"] = json!(name);
    }
}

async fn azure_answer(
    State(azure): State<Arc<FakeAzure>>,
    method: fdai_http_runtime::axum::http::Method,
    uri: fdai_http_runtime::axum::http::Uri,
    headers: fdai_http_runtime::axum::http::HeaderMap,
    body: String,
) -> Answer {
    if method == "POST" && !headers.contains_key("content-length") {
        return (StatusCode::LENGTH_REQUIRED, Json(Value::Null));
    }
    if uri.path().starts_with("/apis/") {
        return cluster_answer(&azure, &method, uri.path(), &headers, &body);
    }
    assert!(uri.query().is_some_and(|query| query.starts_with("api-version=20")), "{uri}");
    if uri.path().contains("/Microsoft.Authorization/") {
        assert_eq!(method, "GET", "reading the own permissions changes nothing");
        let known = azure.access.lock().expect("access");
        let list = uri.path().rsplit('/').next().unwrap_or("");
        return match &known[list] {
            Value::Null => (StatusCode::FORBIDDEN, Json(json!({"error": {"code": "AuthorizationFailed"}}))),
            found => (StatusCode::OK, Json(found.clone())),
        };
    }
    if uri.path().ends_with("/tags/default") {
        return tags_answer(State(azure), body).await;
    }
    if uri.path().contains("/runCommands/") {
        let mut command = azure.command.lock().expect("command");
        return match method.as_str() {
            "PUT" => {
                azure.changes.fetch_add(1, Ordering::SeqCst);
                let mut started: Value = fdai_http_runtime::serde_json::from_str(&body).expect("body");
                started["properties"]["instanceView"] = json!({"executionState": "Running"});
                *command = Some(started);
                (StatusCode::CREATED, Json(Value::Null))
            }
            "DELETE" => {
                *command = None;
                (StatusCode::ACCEPTED, Json(Value::Null))
            }
            _ => match &*command {
                Some(known) => (StatusCode::OK, Json(known.clone())),
                None => (StatusCode::NOT_FOUND, Json(json!({"error": {"code": "ResourceNotFound"}}))),
            },
        };
    }
    if uri.path().contains("/deploymentStacks/") {
        let mut stack = azure.stack.lock().expect("stack");
        if method == "GET" {
            return match &*stack {
                Some(known) => (StatusCode::OK, Json(known.clone())),
                None => (StatusCode::NOT_FOUND, Json(json!({"error": {"code": "DeploymentStackNotFound"}}))),
            };
        }
        azure.changes.fetch_add(1, Ordering::SeqCst);
        if method == "DELETE" {
            assert!(uri.query().is_some_and(|query| query.contains("unmanageAction.Resources=delete")));
            stack.as_mut().expect("stack")["properties"]["provisioningState"] = json!("deletingResources");
        } else {
            let mut sent: Value = fdai_http_runtime::serde_json::from_str(&body).expect("body");
            sent["properties"]["provisioningState"] = json!("deploying");
            *stack = Some(sent);
        }
        return (StatusCode::ACCEPTED, Json(Value::Null));
    }
    if uri.path().ends_with("/virtualmachines/vm-1") && method == "GET" && azure.stack_lab() {
        let card = format!("/subscriptions/{SUBSCRIPTION}/resourceGroups/rg-app/providers/Microsoft.Network/networkInterfaces/nic-1");
        return (StatusCode::OK, Json(json!({"properties": {"networkProfile": {"networkInterfaces": [{"id": card}]}}})));
    }
    if uri.path().ends_with("/networkInterfaces/nic-1") {
        let stored = azure.resource.lock().expect("resource");
        return (StatusCode::OK, Json(json!({"properties": {"ipConfigurations": [
            {"properties": {"privateIPAddress": "10.0.0.4", "subnet": {"id": stored["web_subnet"]}}},
        ]}})));
    }
    let mut stored = azure.resource.lock().expect("resource");
    if uri.path().ends_with("/listClusterUserCredential") {
        return (StatusCode::OK, Json(json!({"kubeconfigs": []})));
    }
    // The replicas of a container app are below its revisions.
    if let (Some((_, below)), Some(known)) = (uri.path().split_once("/revisions"), stored["revisions"].as_array()) {
        assert_eq!(method, "GET", "a revision is never changed");
        return match below.strip_prefix('/') {
            None => (StatusCode::OK, Json(json!({"value": known}))),
            Some(name) => match known.iter().find(|one| one["name"] == name) {
                Some(one) => (StatusCode::OK, Json(one.clone())),
                None => (StatusCode::NOT_FOUND, Json(json!({"error": {"code": "RevisionNotFound"}}))),
            },
        };
    }
    if let Some((_, below)) = uri.path().split_once("/revisions") {
        let stopped = || json!({"name": "app--1", "properties": {"active": false}});
        return match below {
            "" => (StatusCode::OK, Json(json!({"value": [stopped(), {"name": "app--2", "properties": {"active": true}}]}))),
            "/app--2/replicas" => (StatusCode::OK, Json(stored["replicas"].clone())),
            "/app--2/restart" => {
                assert_eq!(method, "POST");
                azure.changes.fetch_add(1, Ordering::SeqCst);
                *stored = replica("2999-01-01T00:00:00Z");
                (StatusCode::OK, Json(json!("restarted")))
            }
            other => panic!("unexpected path {other}"),
        };
    }
    if method == "GET" {
        return (StatusCode::OK, Json(stored.clone()));
    }
    if azure.busy.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1)).is_ok() {
        return (StatusCode::CONFLICT, Json(json!({"error": {"code": "ServerIsBusy"}})));
    }
    if let Some(newer) = azure.interfere.lock().expect("interfere").take() {
        *stored = newer;
    }
    let tag = headers.get("if-match").and_then(|tag| tag.to_str().ok());
    if tag.is_some_and(|tag| stored["etag"] != tag) {
        let error = json!({"error": {"code": "PreconditionFailed"}});
        return (StatusCode::PRECONDITION_FAILED, Json(error));
    }
    azure.changes.fetch_add(1, Ordering::SeqCst);
    let body: Value = fdai_http_runtime::serde_json::from_str(&body).unwrap_or(Value::Null);
    let power = |state: &str| json!({"statuses": [{"code": format!("PowerState/{state}")}]});
    let zones = stored["properties"].clone();
    let (now, later) = match uri.path().rsplit('/').next() {
        Some("start") => (power("starting"), power("running")),
        Some("deallocate") => (power("deallocating"), power("deallocated")),
        // A machine or an app looks the same after its restart.
        Some("restart") if !uri.path().contains("flexibleservers") => {
            return (StatusCode::ACCEPTED, Json(Value::Null));
        }
        Some("restart") => {
            assert_eq!(body, json!({"restartWithFailover": true, "failoverMode": "PlannedFailover"}));
            let old = &zones["highAvailability"]["standbyAvailabilityZone"];
            (server("FailingOver", &zones["availabilityZone"], old), server("Healthy", old, &zones["availabilityZone"]))
        }
        _ if method == "PUT" => (body.clone(), body),
        _ => {
            merge(&mut stored, &body);
            if let (Some(suffix), true) = (body["properties"]["template"]["revisionSuffix"].as_str(), stored["revisions"].is_array()) {
                deploy_revision(&mut stored, suffix);
            }
            return (StatusCode::OK, Json(stored.clone()));
        }
    };
    let instant = method == "PUT";
    *stored = now;
    drop(stored);
    if !instant {
        *azure.unfinished.lock().expect("unfinished") = Some(later);
    }
    (StatusCode::ACCEPTED, Json(Value::Null))
}

/// Names the accepted work in the header of the answer, and tells how it goes on.
async fn azure_with_work(
    state: State<Arc<FakeAzure>>,
    method: fdai_http_runtime::axum::http::Method,
    uri: fdai_http_runtime::axum::http::Uri,
    headers: fdai_http_runtime::axum::http::HeaderMap,
    body: String,
) -> fdai_http_runtime::axum::response::Response {
    let work = state.work.lock().expect("work").clone();
    let host = headers.get("host").and_then(|host| host.to_str().ok()).unwrap_or("").to_string();
    if let (Some(work), true) = (&work, uri.path().ends_with("/work-1")) {
        return Json(work.clone()).into_response();
    }
    let read = method == "GET";
    let azure = Arc::clone(&state.0);
    let before = azure.resource.lock().expect("resource").clone();
    let mut answer = azure_answer(state, method, uri, headers, body).await.into_response();
    if !read && work.is_some() {
        *azure.resource.lock().expect("resource") = before;
        let address = format!("http://{host}/subscriptions/{SUBSCRIPTION}/work-1?api-version=2021-11-01");
        answer.headers_mut().insert("azure-asyncoperation", address.parse().expect("header"));
    }
    answer
}

fn replica(started: &str) -> Value {
    json!({"replicas": {"value": [{"properties": {"createdTime": started, "runningState": "Running"}}]}})
}

fn server(state: &str, primary: &Value, standby: &Value) -> Value {
    json!({"properties": {"availabilityZone": primary, "highAvailability": {
        "mode": "ZoneRedundant", "state": state, "standbyAvailabilityZone": standby,
    }}})
}

struct Lab {
    state: IsolatedExecutorState,
    azure: Arc<FakeAzure>,
}

const STORAGE: &str = "microsoft.storage/storageaccounts";
const VM: &str = "microsoft.compute/virtualmachines";
const SCALE_SET: &str = "microsoft.compute/virtualmachinescalesets";
const APP_PLAN: &str = "microsoft.web/serverfarms";
const POSTGRES: &str = "microsoft.dbforpostgresql/flexibleservers";
const SQL_DATABASE: &str = "microsoft.sql/servers/sql-1/databases";
const NSG: &str = "microsoft.network/networksecuritygroups";
const APP: &str = "microsoft.app/containerapps";
const WEB_APP: &str = "microsoft.web/sites";
const CLUSTER: &str = "microsoft.containerservice/managedclusters";
const PUBLIC: &[&str] = &[
    "microsoft.sql/servers", "microsoft.cache/redis", "microsoft.documentdb/databaseaccounts",
    "microsoft.containerregistry/registries",
];
const WAF_POLICY: &str = "microsoft.network/applicationgatewaywebapplicationfirewallpolicies";
const NETWORK: &str = "microsoft.network/virtualnetworks";
const KINDS: &[&str] = &[WAF_POLICY, NETWORK, STORAGE, SCALE_SET, APP_PLAN, POSTGRES, SQL_DATABASE, NSG, APP, WEB_APP, CLUSTER];

fn resource(kind: &str) -> String {
    let digest = sha256_hex_raw(SUBSCRIPTION.as_bytes());
    format!("scope-{}/resource-group/rg-app/providers/{kind}/vm-1", &digest[..16])
}

fn target() -> String {
    resource(VM)
}

fn parameters() -> Value {
    json!({"tag_name": "environment", "tag_value": "unassigned"})
}

/// What the catalog declares, with the numbers that the shipped catalog uses.
fn catalog_entry(action: &str) -> Value {
    let task = action == python_task::ACTION;
    let bucket = if action == DRILL { "resource_group" } else { "resource" };
    json!({
        "name": action, "blast_radius": {"computation": "static_enum", "static_bucket": bucket},
        "stop_conditions": [{"kind": "provider_api_error_streak", "count": 3},
            {"kind": "time_box_exceeded_seconds", "seconds": if task { 86_400 } else { 900 }}],
    })
}

fn stop_condition(action: &str) -> Value {
    StopCondition::from_catalog(&catalog_entry(action)).expect("condition").to_value()
}

fn undo_proof(action: &str, target: &str, parameters: &Value) -> Option<Value> {
    let kind = change::plan(action, target, parameters).ok()??.undo_kind(target)?;
    Some(json!({"outcome": UNDO_VERIFIED, "undo_kind": kind}))
}

const OBSERVATION: &str = "object.recovery-effect-observation";

impl Lab {
    async fn with(store: Store) -> Self {
        let azure = Arc::new(FakeAzure::default());
        let listener = fdai_http_runtime::tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let app = Router::new().fallback(azure_with_work).with_state(Arc::clone(&azure));
        tokio::spawn(async move {
            fdai_http_runtime::axum::serve(listener, app).await.expect("serve");
        });
        let state = IsolatedExecutorState {
            store: Arc::new(store),
            azure: Arc::new(Azure::at(format!("http://{address}"))),
            denied: Arc::default(),
            entitlement_fixture: Some(ProjectionDecision::AllowedUntil(
                Instant::now() + Duration::from_secs(60),
            )),
        };
        Self { state, azure }
    }

    async fn new() -> Self {
        let memory = Memory {
            values: [target()].into_iter()
                .chain(KINDS.iter().chain(PUBLIC).map(|kind| resource(kind)))
                .map(|id| (format!("subscription:{id}"), json!(SUBSCRIPTION)))
                .chain(EXECUTABLE_ACTIONS.iter().map(|action| {
                    (format!("{MODE_KEY_PREFIX}{action}"), json!({"mode": "enforce"}))
                }))
                .chain(EXECUTABLE_ACTIONS.iter().map(|action| {
                    (format!("action-type:{action}"), catalog_entry(action))
                }))
                .collect(),
        };
        Self::with(Store::Memory(Mutex::new(memory))).await
    }

    /// Records what an agent published, like the event log does.
    async fn published(&self, publisher: &str, topic: &str, payload: Value) {
        match &*self.state.store {
            Store::Memory(memory) => {
                let key = format!("event:{publisher}:{topic}");
                let mut memory = memory.lock().expect("memory");
                let events = memory.values.entry(key).or_insert_with(|| json!([]));
                events.as_array_mut().expect("events").push(payload);
            }
            Store::Database(cfg) => {
                let sql = format!(
                    "INSERT INTO agent_event (topic, publisher, correlation_id, idempotency_key, \
                     ordering_key, payload, seal) VALUES ('{topic}', '{publisher}', 'test', \
                     gen_random_uuid()::text, 'test', {}::jsonb, '{}')",
                    fdai_http_runtime::pg_adapter::pg_quote_literal(&payload.to_string()),
                    event_seal::seal(topic, publisher, &payload).expect("seal")
                );
                fdai_http_runtime::pg_adapter::PgWireClient::query_once(cfg, &sql).await.expect("event");
            }
            Store::Unavailable => {}
        }
    }

    /// Publishes a decision about the change that this request's dry run showed.
    async fn approve_as(&self, request: &Value, more: Value) {
        let id = request["dry_run_id"].as_str().expect("dry run");
        let dry_run = self.state.store.dry_run(id).await.expect("store").expect("dry run");
        let mut approval = json!({
            "approval_id": "approval-1", "approver": APPROVER, "decision": "approved",
            "resource_ref": request["logical_target"], "action_type": request["action_type"],
            "parameters": request["parameters"], "dry_run_evidence": dry_run["evidence_digest"],
        });
        merge(&mut approval, &more);
        self.published("Var", "object.approval", approval).await;
    }

    /// Somebody saw the undo of this kind of change work.
    async fn undo_was_seen(&self, action: &str, target: &str, parameters: &Value) {
        if let Some(proof) = undo_proof(action, target, parameters) {
            self.published("Heimdall", OBSERVATION, proof).await;
        }
    }

    /// The dry run of the tag change, its approval, and the matching request.
    async fn approved_tag(&self) -> Value {
        self.undo_was_seen("remediate.tag-add", &target(), &parameters()).await;
        let request = self.tag_request().await;
        self.approve_as(&request, json!({})).await;
        request
    }

    fn refusals(&self) -> Vec<Value> {
        let Store::Memory(memory) = &*self.state.store else { panic!("memory store") };
        let memory = memory.lock().expect("memory");
        let kept = memory.values.iter().filter(|(key, _)| key.starts_with("refusal:"));
        kept.map(|(_, record)| record.clone()).collect()
    }

    async fn call(&self, path: &str, body: Value) -> (u16, Value) {
        let (state, body) = (State(self.state.clone()), Json(body));
        let (status, Json(answer)) = match path {
            "dry-run" => post_dry_run(state, body).await,
            "execute" => post_execute(state, body).await,
            "rollback" => post_rollback(state, body).await,
            _ => post_verify_effect(state, body).await,
        };
        (status.as_u16(), answer)
    }

    /// Makes a dry run and returns the matching execution request.
    async fn prepared(&self, action: &str, target: &str, key: &str) -> Value {
        self.prepared_with(action, target, key, parameters()).await
    }

    /// Approves one change of a resource that looks like `now`, and returns its request.
    async fn approved(&self, action: &str, kind: &str, parameters: Value, now: Value) -> Value {
        *self.azure.resource.lock().expect("resource") = now;
        self.undo_was_seen(action, &resource(kind), &parameters).await;
        let request = self.prepared_with(action, &resource(kind), "run-1", parameters).await;
        self.approve_as(&request, json!({})).await;
        request
    }

    /// What an operator set, like the console does.
    fn set(&self, key: &str, value: Value) {
        if let Store::Memory(memory) = &*self.state.store {
            memory.lock().expect("memory").values.insert(String::from(key), value);
        }
    }

    /// Changes the stored execution, for example to let time pass.
    fn edit_execution(&self, field: &str, value: Value) {
        let Store::Memory(memory) = &*self.state.store else { panic!("memory store") };
        let mut memory = memory.lock().expect("memory");
        let known = memory.values.values_mut().find(|value| value["dispatched_at_s"].is_u64());
        known.expect("execution")[field] = value;
    }

    fn finish_work(&self) {
        let later = self.azure.unfinished.lock().expect("unfinished").take().expect("open work");
        *self.azure.resource.lock().expect("resource") = later;
    }

    fn shown(&self) -> Value {
        self.azure.resource.lock().expect("resource").clone()
    }

    async fn order_rollback(&self, execution: &Value) -> Value {
        let order = json!({"execution_id": execution["execution_id"], "state": "requested"});
        self.published("Vidar", "object.rollback", order.clone()).await;
        order
    }

    async fn prepared_with(&self, action: &str, target: &str, key: &str, parameters: Value) -> Value {
        let mut request = json!({
            "logical_target": target, "action_type": action, "stop_condition": stop_condition(action),
            "rollback_plan": "snapshot_restore", "affected_resources": 1, "blast_radius_limit": 1,
            "parameters": parameters,
        });
        let (status, dry_run) = self.call("dry-run", request.clone()).await;
        assert_eq!(status, 200, "{dry_run}");
        for (field, value) in [
            ("approval_id", json!("approval-1")),
            ("approver_id", json!(APPROVER)),
            ("executor_id", json!("thor-example")),
            ("rollback_tested", json!(true)),
            ("dry_run_id", dry_run["dry_run_id"].clone()),
            ("dry_run_digest", dry_run["dry_run_digest"].clone()),
            ("idempotency_key", json!(key)),
        ] {
            request[field] = value;
        }
        request
    }

    async fn tag_request(&self) -> Value {
        self.prepared("remediate.tag-add", &target(), "run-1").await
    }

    fn tag(&self) -> Option<String> {
        self.azure.tags.lock().expect("tags").get("environment").cloned()
    }
}

/// The complete life of one change: approve, apply, verify, and in the other branch undo.
async fn changes_and_restores(lab: Lab) {
    let request = lab.tag_request().await;
    assert_eq!(lab.tag(), None, "a dry run changes nothing");

    // The caller's word for an approval is not enough.
    let (status, denied) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &denied["error"]), (403, &json!("approval_not_recorded")));
    lab.approve_as(&request, json!({})).await;
    let (status, denied) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &denied["error"]), (403, &json!(UNDO_NOT_TESTED)));
    lab.undo_was_seen("remediate.tag-add", &target(), &parameters()).await;

    // Azure applies the change and its answer gets lost. The same request finds the change.
    lab.azure.lose_answer.store(1, Ordering::SeqCst);
    let (status, unknown) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &unknown["error"]), (502, &json!("provider_state_unknown")));
    let (status, done) = lab.call("execute", request.clone()).await;
    assert_eq!(status, 200, "{done}");
    assert_eq!(done["provider_effect_applied"], true);
    assert_eq!(done["status"], AWAITING_VERIFICATION);
    assert_eq!(done["effect_verified"], false);
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1, "applied once");
    assert_eq!(lab.tag().as_deref(), Some("unassigned"));

    // Another key does not turn one approval into a second change.
    let mut again = request.clone();
    again["idempotency_key"] = json!("run-2");
    let (_, replayed) = lab.call("execute", again).await;
    assert_eq!(replayed["replayed"], true);
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);

    // The target stays locked while nobody has verified the effect.
    let (status, locked) = {
        let other = lab.prepared("azure.vm.readback_check", &target(), "other").await;
        lab.call("execute", other).await
    };
    assert_eq!((status, &locked["error"]), (409, &json!("logical_target_locked")));

    // Nobody can verify or undo by saying so.
    let id = done["execution_id"].clone();
    let verified = json!({"execution_id": id, "outcome": "verified", "observer_instance_id": "x"});
    let (status, denied) = lab.call("verify-effect", verified).await;
    assert_eq!((status, &denied["error"]), (403, &json!("observation_not_recorded")));
    let order = json!({"execution_id": id, "requester_id": "x"});
    let (status, denied) = lab.call("rollback", order.clone()).await;
    assert_eq!((status, &denied["error"]), (403, &json!("rollback_not_recorded")));

    let requested = json!({"execution_id": id, "state": "requested"});
    lab.published("Vidar", "object.rollback", requested).await;
    let (status, restored) = lab.call("rollback", order.clone()).await;
    assert_eq!(status, 200, "{restored}");
    assert_eq!(restored["status"], "rolled_back");
    assert_eq!(lab.tag(), None);
    let (_, repeated) = lab.call("rollback", order).await;
    assert_eq!(repeated["rolled_back_at_s"], restored["rolled_back_at_s"]);
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 2);

    // The restored target is free again.
    let other = lab.prepared("azure.vm.readback_check", &target(), "other-2").await;
    assert_eq!(lab.call("execute", other).await.0, 200);
}

#[tokio::test]
async fn an_approved_change_is_applied_once_and_can_be_undone() {
    changes_and_restores(Lab::new().await).await;
}

fn python_task() -> (String, Value) {
    let task = json!({"task_id": "gpu.check", "version": "1.0.0", "entrypoint": "main.py",
        "files": {"main.py": "print('hi')"}, "timeout_seconds": 60});
    let parsed: PythonTask = fdai_http_runtime::serde_json::from_value(task.clone()).expect("task");
    (parsed.reference(&sha256_hex_raw(parsed.canonical().as_bytes())), task)
}

#[tokio::test]
async fn a_stored_task_runs_once_and_its_result_ends_the_execution() {
    let ready = json!({"location": "koreacentral", "properties": {
        "storageProfile": {"osDisk": {"osType": "Linux"}}, "instanceView": {
            "statuses": [{"code": "PowerState/running"}],
            "vmAgent": {"statuses": [{"code": "ProvisioningState/succeeded"}]}}}});
    let (reference, task) = python_task();
    let run = json!({"artifact_ref": reference, "target_resource_ref": target(),
        "run_id": "run-12345678", "reason": "nightly check of the driver"});
    let store = |lab: &Lab, task: &Value| match &*lab.state.store {
        Store::Memory(memory) => {
            let key = format!("task:{reference}");
            memory.lock().expect("memory").values.insert(key, task.clone());
        }
        _ => panic!("memory store"),
    };
    for (exit_code, status) in [(0, AWAITING_VERIFICATION), (3, "task_failed")] {
        let lab = Lab::new().await;
        store(&lab, &task);
        let mut request =
            lab.approved("tool.run-python-on-vm", VM, run.clone(), ready.clone()).await;
        request["rollback_tested"] = json!(false);
        let (refused, answer) = lab.call("execute", request.clone()).await;
        assert_eq!((refused, &answer["error"]), (403, &json!("untested_rollback_plan")));
        // Only the catalog's own contract for this action needs no undo.
        let mut plan = request.clone();
        plan["rollback_plan"] = json!("state_forward_only");
        let (_, dry_run) = lab.call("dry-run", plan.clone()).await;
        plan["dry_run_id"] = dry_run["dry_run_id"].clone();
        plan["dry_run_digest"] = dry_run["dry_run_digest"].clone();
        lab.approve_as(&plan, json!({})).await;
        for _ in 0..2 {
            assert_eq!(lab.call("execute", plan.clone()).await.0, 202, "the task still runs");
        }
        assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1, "started once");
        {
            let mut command = lab.azure.command.lock().expect("command");
            let command = command.as_mut().expect("command");
            assert_eq!(command["properties"]["timeoutInSeconds"], 120);
            let script = command["properties"]["source"]["script"].as_str().expect("script");
            assert!(script.contains("cHJpbnQoJ2hpJyk=") && !script.contains("print("));
            command["properties"]["instanceView"] =
                json!({"executionState": "Succeeded", "exitCode": exit_code, "output": "done"});
        }
        let (code, done) = lab.call("execute", plan).await;
        assert_eq!((code, &done["status"]), (200, &json!(status)));
        assert_eq!(done["report"]["exit_code"], exit_code);
        assert!(lab.azure.command.lock().expect("command").is_none(), "nothing stays behind");
        let locked = exit_code == 0;
        let other = lab.prepared("azure.vm.readback_check", &target(), "other").await;
        assert_eq!(lab.call("execute", other).await.0, if locked { 409 } else { 200 });
    }

    // A changed content no longer has the approved hash.
    let lab = Lab::new().await;
    let mut changed = task.clone();
    changed["files"]["main.py"] = json!("import os");
    store(&lab, &changed);
    *lab.azure.resource.lock().expect("resource") = ready;
    let request = json!({"logical_target": target(), "action_type": "tool.run-python-on-vm",
        "stop_condition": stop_condition(python_task::ACTION), "rollback_plan": "state_forward_only", "affected_resources": 1,
        "blast_radius_limit": 1, "parameters": run});
    let (status, answer) = lab.call("dry-run", request.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!("task_not_stored_or_changed")));
    store(&lab, &task);
    lab.azure.resource.lock().expect("resource")["properties"]["storageProfile"] = Value::Null;
    let (status, answer) = lab.call("dry-run", request).await;
    assert_eq!((status, &answer["message"]), (403, &json!("the_machine_is_not_linux")));
}

fn restart_of(kind: &str, parameters: &Value) -> Value {
    let action = "ops.restart-service";
    json!({
        "logical_target": resource(kind), "action_type": action, "stop_condition": stop_condition(action),
        "rollback_plan": "state_forward_only", "affected_resources": 1, "blast_radius_limit": 1,
        "parameters": parameters,
    })
}

/// Adds what a person approved after the dry run.
fn order(plan: &mut Value, dry_run: &Value) {
    for (field, value) in [
        ("approval_id", json!("approval-1")), ("approver_id", json!(APPROVER)),
        ("executor_id", json!("thor-example")), ("rollback_tested", json!(false)),
        ("dry_run_id", dry_run["dry_run_id"].clone()), ("dry_run_digest", dry_run["dry_run_digest"].clone()),
        ("idempotency_key", json!("run-1")),
    ] {
        plan[field] = value;
    }
}

/// A restart needs no tested undo, because nothing can undo it. It runs once, also when the caller asks
/// again, and it is over when every replica is newer than the request.
#[tokio::test]
async fn a_restart_replaces_the_old_replicas_once() {
    let lab = Lab::new().await;
    *lab.azure.resource.lock().expect("resource") = replica("2026-12-28T00:00:00Z");
    let asked = json!({"requested_at_s": 1_798_500_000});
    let mut plan = restart_of(APP, &asked);
    let (status, dry_run) = lab.call("dry-run", plan.clone()).await;
    assert_eq!((status, &dry_run["passed"]), (200, &json!(true)), "{dry_run}");
    assert_eq!(dry_run["expected_change"]["value_after"], "restarted");
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0, "a dry run changes nothing");
    order(&mut plan, &dry_run);
    let (status, denied) = lab.call("execute", plan.clone()).await;
    assert_eq!((status, &denied["error"]), (403, &json!("approval_not_recorded")));
    lab.approve_as(&plan, json!({})).await;
    for _ in 0..2 {
        let (status, done) = lab.call("execute", plan.clone()).await;
        assert_eq!((status, &done["provider_effect_applied"]), (200, &json!(true)), "{done}");
        assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);
    }
    // Whoever restarts it first, a second request has nothing left to do.
    let (_, again) = lab.call("dry-run", plan).await;
    assert_eq!(again["expected_change"]["would_change"], false);
}

fn app_of(namespace: &str) -> String {
    format!("{}/namespaces/{namespace}/deployments/web", resource(CLUSTER))
}

/// A cluster with one app of three copies, which the cluster has worked through.
fn cluster(status: Value) -> Value {
    json!({"properties": {"aadProfile": {"managed": true}},
        "app": {"metadata": {"generation": 1}, "spec": {"replicas": 3}, "status": status}})
}

fn all_run(generation: i64, copies: i64) -> Value {
    json!({"observedGeneration": generation, "replicas": copies, "updatedReplicas": copies, "availableReplicas": copies})
}

impl Lab {
    fn cluster_reports(&self, status: Value) {
        self.azure.resource.lock().expect("resource")["app"]["status"] = status;
    }
}

/// The app notes the time of the request, so a lost answer or a second call never restarts it again. It is
/// over only when every copy is a new one and runs.
#[tokio::test]
async fn an_app_in_a_cluster_is_restarted_once_and_done_when_the_new_copies_run() {
    let lab = Lab::new().await;
    *lab.azure.resource.lock().expect("resource") = cluster(all_run(1, 3));
    let mut plan = restart_of(CLUSTER, &json!({"requested_at_s": 1_798_500_000}));
    plan["logical_target"] = json!(app_of("shop"));
    let (status, dry_run) = lab.call("dry-run", plan.clone()).await;
    assert_eq!((status, &dry_run["expected_change"]["value_after"]), (200, &json!("restarted")), "{dry_run}");
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0, "a dry run changes nothing");
    order(&mut plan, &dry_run);
    lab.approve_as(&plan, json!({})).await;
    for _ in 0..2 {
        let (status, running) = lab.call("execute", plan.clone()).await;
        assert_eq!((status, &running["provider_effect_applied"]), (202, &json!(false)), "{running}");
    }
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);
    let note = &lab.shown()["app"]["spec"]["template"]["metadata"]["annotations"];
    assert_eq!(note, &json!({"fdai.io/restarted-for-request-at": "1798500000"}));

    lab.cluster_reports(all_run(2, 3));
    let (_, done) = lab.call("execute", plan.clone()).await;
    assert_eq!(done["provider_effect_applied"], true, "{done}");
    let (_, again) = lab.call("dry-run", plan).await;
    assert_eq!(again["expected_change"]["would_change"], false);
}

#[tokio::test]
async fn the_copies_of_an_app_change_and_come_back() {
    let lab = Lab::new().await;
    let asked = json!({"replica_count": 5});
    let target = app_of("shop");
    *lab.azure.resource.lock().expect("resource") = cluster(all_run(1, 3));
    lab.undo_was_seen("ops.scale-out", &target, &asked).await;
    let request = lab.prepared_with("ops.scale-out", &target, "run-1", asked).await;
    lab.approve_as(&request, json!({})).await;
    let (_, first) = lab.call("execute", request.clone()).await;
    assert_eq!(first["provider_effect_applied"], false, "the cluster has not seen it yet: {first}");
    lab.cluster_reports(all_run(2, 5));
    let (_, done) = lab.call("execute", request).await;
    assert_eq!((&done["provider_effect_applied"], &lab.shown()["app"]["spec"]["replicas"]), (&json!(true), &json!(5)), "{done}");

    let undo = lab.order_rollback(&done).await;
    lab.call("rollback", undo.clone()).await;
    lab.cluster_reports(all_run(3, 3));
    let (_, undone) = lab.call("rollback", undo).await;
    assert_eq!((&undone["status"], &lab.shown()["app"]["spec"]["replicas"]), (&json!("rolled_back"), &json!(3)), "{undone}");
}

#[tokio::test]
async fn a_cluster_says_why_its_app_stays_as_it_is() {
    let lab = Lab::new().await;
    let ask = |space: &str| {
        let mut plan = restart_of(CLUSTER, &Value::Null);
        for (field, value) in [("logical_target", json!(app_of(space))), ("action_type", json!("ops.scale-out")),
            ("stop_condition", stop_condition("ops.scale-out")), ("rollback_plan", json!("snapshot_restore"))] {
            plan[field] = value;
        }
        plan
    };
    let mut shown = cluster(all_run(1, 3));
    shown["autoscalers"] = json!([{"metadata": {"name": "web-hpa"}, "spec": {"scaleTargetRef": {"kind": "Deployment", "name": "web"}}}]);
    *lab.azure.resource.lock().expect("resource") = shown.clone();
    let (_, scaled) = lab.call("dry-run", ask("shop")).await;
    assert_eq!((&scaled["passed"], &scaled["error"]), (&json!(false), &json!("an_autoscaler_decides_the_replica_count")));

    // Its access file would hold the password of an administrator.
    shown["properties"] = json!({});
    *lab.azure.resource.lock().expect("resource") = shown;
    let (status, refused) = lab.call("dry-run", ask("shop")).await;
    assert_eq!((status, &refused["message"]), (403, &json!("the_cluster_has_no_entra_sign_in")), "{refused}");
    // Nothing is known about how to change the parts of the cluster itself.
    let (_, protected) = lab.call("dry-run", ask("kube-system")).await;
    assert_eq!(protected["expected_change"], Value::Null, "{protected}");
}

/// The role for apps in clusters holds exactly what the changes need, and no secret.
#[test]
fn the_role_for_apps_in_clusters_allows_these_changes_and_nothing_else() {
    let role = include_str!("../../../../infra/modules/aks-app-rbac/main.tf");
    let listed: std::collections::BTreeSet<String> = role
        .lines()
        .filter_map(|line| line.trim().strip_prefix("\"Microsoft.")?.strip_suffix("\","))
        .map(|operation| format!("microsoft.{}", operation.to_ascii_lowercase()))
        .collect();
    let mut needed = std::collections::BTreeSet::new();
    for action in ["ops.restart-service", "ops.scale-out", "ops.scale-in", fdai_agents::app_version::ROLLBACK] {
        let change = change::plan(action, &app_of("shop"), &json!({"requested_at_s": 1, "revision": "web-1a"})).expect("plan").expect("change");
        needed.extend(fdai_agents::permission::operations(&change, &app_of("shop")));
    }
    assert_eq!(listed, needed);
    assert!(role.contains(fdai_agents::permission::AKS_APP_ROLE));
}

/// A machine looks the same before and after its restart, so the end comes from Azure's own result.
#[tokio::test]
async fn a_machine_is_restarted_once_and_done_when_azure_says_so() {
    for (result, wanted) in [("Succeeded", 200), ("Failed", 202)] {
        let lab = Lab::new().await;
        let running = json!({"statuses": [{"code": "PowerState/running"}]});
        *lab.azure.resource.lock().expect("resource") = running;
        let mut plan = restart_of(VM, &json!({"requested_at_s": 1_798_500_000}));
        let (status, dry_run) = lab.call("dry-run", plan.clone()).await;
        assert_eq!((status, &dry_run["expected_change"]["value_after"]), (200, &json!("restarted")), "{dry_run}");
        order(&mut plan, &dry_run);
        lab.approve_as(&plan, json!({})).await;
        *lab.azure.work.lock().expect("work") = Some(json!({"status": "InProgress"}));
        for _ in 0..2 {
            assert_eq!(lab.call("execute", plan.clone()).await.0, 202, "Azure still works on it");
        }
        *lab.azure.work.lock().expect("work") = Some(json!({"status": result}));
        let (status, done) = lab.call("execute", plan.clone()).await;
        assert_eq!((status, done["provider_effect_applied"] == true), (wanted, wanted == 200), "{done}");
        assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1, "{result}: never sent twice");
    }
}

#[tokio::test]
async fn a_web_app_restarts_at_once_and_only_while_it_runs() {
    let lab = Lab::new().await;
    let mut plan = restart_of(WEB_APP, &json!({"requested_at_s": 1_798_500_000}));
    *lab.azure.resource.lock().expect("resource") = json!({"properties": {"state": "Stopped"}});
    let (_, refused) = lab.call("dry-run", plan.clone()).await;
    assert!(refused.to_string().contains("only_something_that_runs_can_restart"), "{refused}");
    *lab.azure.resource.lock().expect("resource") = json!({"properties": {"state": "Running"}});
    let (_, dry_run) = lab.call("dry-run", plan.clone()).await;
    order(&mut plan, &dry_run);
    lab.approve_as(&plan, json!({})).await;
    for _ in 0..2 {
        let (status, done) = lab.call("execute", plan.clone()).await;
        assert_eq!((status, &done["provider_effect_applied"]), (200, &json!(true)), "{done}");
        assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn a_container_app_gets_one_more_replica_and_back() {
    let lab = Lab::new().await;
    let now = json!({"properties": {"provisioningState": "Succeeded", "template": {"revisionSuffix": "first", "scale": {"minReplicas": 1, "maxReplicas": 1}}}});
    let request = lab.approved("ops.scale-out", APP, json!({}), now.clone()).await;
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["provider_effect_applied"]), (200, &json!(true)), "{done}");
    assert_eq!(lab.shown()["properties"]["template"]["scale"], json!({"minReplicas": 2, "maxReplicas": 2}));
    assert!(lab.shown()["properties"]["template"]["revisionSuffix"].is_null(), "the name of a revision is taken");
    let order = lab.order_rollback(&done).await;
    let (_, undone) = lab.call("rollback", order).await;
    assert_eq!(undone["status"], "rolled_back", "{undone}");
    assert_eq!(lab.shown()["properties"]["template"]["scale"], now["properties"]["template"]["scale"]);
}

/// An app whose revision `b` serves after `a`.
fn app_with_revisions(mode: &str) -> Value {
    let one = |name: &str, day: u32| json!({"name": format!("vm-1--{name}"), "properties": {
        "active": true, "createdTime": format!("2026-12-{day}T00:00:00Z"), "provisioningState": "Provisioned",
        "template": {"containers": [{"name": "web", "image": name}]},
    }});
    json!({"revisions": [one("a", 10), one("b", 11)], "properties": {
        "provisioningState": "Succeeded", "latestRevisionName": "vm-1--b", "latestReadyRevisionName": "vm-1--b",
        "configuration": {"activeRevisionsMode": mode, "ingress": {"traffic": [{"latestRevision": true, "weight": 100}]}},
        "template": {"containers": [{"name": "web", "image": "b"}], "volumes": [{"name": "new"}]},
    }})
}

#[tokio::test]
async fn a_container_app_returns_to_the_settings_of_an_earlier_revision_and_back() {
    let lab = Lab::new().await;
    let wanted = json!({"revision": "vm-1--a"});
    let request = lab.approved(revision::ROLLBACK, APP, wanted.clone(), app_with_revisions("Single")).await;
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["provider_effect_applied"]), (200, &json!(true)), "{done}");
    let now = lab.shown()["properties"].clone();
    assert_eq!((&now["template"]["containers"][0]["image"], &now["template"]["volumes"]), (&json!("a"), &Value::Null));
    let copy = now["latestReadyRevisionName"].as_str().expect("copy").to_string();
    assert_eq!(revision::version_of(&copy), revision::version_of("vm-1--a"), "{copy}");
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1);
    // The inventory shows the same, and Heimdall reads it there.
    let change = change::plan(revision::ROLLBACK, &resource(APP), &wanted).expect("plan").expect("change");
    let seen = change.observed(&lab.shown()).expect("observed");
    assert!(Change::shows(&seen, &done["value_after"]), "{seen}");

    let order = lab.order_rollback(&done).await;
    let (_, undone) = lab.call("rollback", order).await;
    assert_eq!(undone["status"], "rolled_back", "{undone}");
    assert_eq!(lab.shown()["properties"]["template"]["containers"][0]["image"], "b");
    assert!(Change::shows(&change.observed(&lab.shown()).expect("observed"), &change.restored(&done["value_before"])));
}

#[tokio::test]
async fn a_revision_that_does_not_start_is_undone_and_an_unknown_one_is_refused() {
    let lab = Lab::new().await;
    let mut app = app_with_revisions("Single");
    app["does_not_start"] = json!("a");
    let request = lab.approved(revision::ROLLBACK, APP, json!({"revision": "vm-1--a"}), app).await;
    let (_, stopped) = lab.call("execute", request.clone()).await;
    assert_eq!((&stopped["status"], &stopped["provider_effect_applied"]), (&json!(AWAITING_VERIFICATION), &json!(true)), "{stopped}");
    assert!(stopped["stopped_by"].is_string(), "{stopped}");
    assert_eq!(lab.shown()["properties"]["latestReadyRevisionName"], "vm-1--b", "the newer one kept serving");
    let order = lab.order_rollback(&stopped).await;
    let (_, undone) = lab.call("rollback", order).await;
    assert_eq!(undone["status"], "rolled_back", "{undone}");
    let now = lab.shown()["properties"].clone();
    assert_eq!((&now["template"]["containers"][0]["image"], &now["latestRevisionName"]), (&json!("b"), &now["latestReadyRevisionName"]));

    for (name, code) in [("vm-1--gone", "the_revision_is_gone_or_never_worked"), ("api--a", "revision_missing_or_invalid")] {
        let mut plan = request.clone();
        plan["parameters"] = json!({"revision": name});
        let (_, answer) = lab.call("dry-run", plan).await;
        assert!(answer.to_string().contains(code), "{answer}");
    }
}

#[tokio::test]
async fn an_app_with_several_revisions_only_moves_its_requests() {
    let lab = Lab::new().await;
    let request = lab.approved(revision::ROLLBACK, APP, json!({"revision": "vm-1--a"}), app_with_revisions("Multiple")).await;
    let (_, done) = lab.call("execute", request).await;
    assert_eq!(done["provider_effect_applied"], true, "{done}");
    let traffic = |lab: &Lab| lab.shown()["properties"]["configuration"]["ingress"]["traffic"].clone();
    assert_eq!(traffic(&lab), json!([{"revisionName": "vm-1--a", "weight": 100}]));
    assert_eq!(lab.shown()["revisions"].as_array().map(Vec::len), Some(2), "no copy is made");
    let order = lab.order_rollback(&done).await;
    let (_, undone) = lab.call("rollback", order).await;
    assert_eq!(undone["status"], "rolled_back", "{undone}");
    assert_eq!(traffic(&lab), json!([{"latestRevision": true, "weight": 100}]));
}

/// The seal token belongs to the whole process, and one of these tests changes it at its end. Only
/// one of them may run at a time, or the other one no longer accepts its own seals.
static SEAL_TOKEN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
#[ignore = "needs FDAI_VALIDATION_DATABASE_URL"]
async fn the_same_holds_with_the_real_database() {
    let _one_token = SEAL_TOKEN.lock().await;
    crate::test_database::with_test_database(|db| async move {
        db.query(&format!(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{}', 'Resource', \
             '{{\"properties\": {{\"subscriptionId\": \"{SUBSCRIPTION}\"}}}}')",
            target()
        ))
        .await;
        let (reference, task) = python_task();
        db.query(&format!(
            "INSERT INTO python_task_artifact (artifact_ref, task_id, version, artifact_hash, \
             manifest, created_by) VALUES ('{reference}', 'gpu.check', '1.0.0', '{}', {}::jsonb, 'x')",
            &reference[reference.len() - 64..],
            fdai_http_runtime::pg_adapter::pg_quote_literal(&task.to_string())
        ))
        .await;
        db.query(&format!(
            "INSERT INTO state_kv (key, value) VALUES \
             ('{MODE_KEY_PREFIX}remediate.tag-add', '{{\"mode\": \"enforce\"}}'), \
             ('{}', '{}')",
            fdai_agents::promotion::ACTION_TYPES_KEY,
            json!({"action_types": [catalog_entry("remediate.tag-add")]})
        ))
        .await;
        // Every new connection has only the rights of the executor's role. The test itself also
        // publishes events, like the agents do.
        let name = &db.cfg.database;
        db.query("GRANT INSERT ON agent_event TO fdai_executor").await;
        db.query("GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO fdai_executor").await;
        db.query(&format!("ALTER DATABASE {name} SET role = 'fdai_executor'")).await;
        std::env::set_var("FDAI_EXECUTOR_DISPATCH_TOKEN", "a-token-that-only-two-services-have");
        let store = Store::Database(db.cfg.clone());
        assert!(store.python_task(&reference).await.expect("readable").is_some());
        changes_and_restores(Lab::with(Store::Database(db.cfg.clone())).await).await;
        assert!(store.undo_was_seen("tag", 60).await.expect("readable"));
        db.query("INSERT INTO agent_event (topic, publisher, correlation_id, idempotency_key, \
            ordering_key, payload) VALUES ('object.recovery-effect-observation', 'Heimdall', 'test', \
            'later', 'test', '{\"outcome\": \"undo_not_observed\", \"undo_kind\": \"tag\"}')").await;
        assert!(!store.undo_was_seen("tag", 60).await.expect("readable"), "the newest one counts");
        let steps = db.scalar("SELECT count(*) FROM executor_audit_closure \
            WHERE record->>'kind' IS DISTINCT FROM 'refusal'").await;
        assert_eq!(steps, "6", "value read, no answer, applied, undo started, undone, and the other execution");
        let refused = db.query("SELECT record->>'operation', record->>'error', record->>'logical_target' \
            FROM executor_audit_closure WHERE record->>'kind' = 'refusal' ORDER BY recorded_at").await;
        let refused: Vec<_> = refused.iter().map(|row| (row[0].as_str(), row[1].as_str())).collect();
        assert_eq!(refused, [("execute", "approval_not_recorded"), ("execute", UNDO_NOT_TESTED),
            ("execute", "logical_target_locked"), ("verify-effect", "observation_not_recorded"),
            ("rollback", "rollback_not_recorded")]);
        assert_eq!(db.scalar("SELECT count(*) FROM executor_audit_intent").await, "2");
        let locks = "SELECT count(*) FROM state_kv WHERE key LIKE 'isolated-executor:lock:%'";
        assert_eq!(db.scalar(locks).await, "0");
    })
    .await;
}

#[tokio::test]
#[ignore = "needs FDAI_VALIDATION_DATABASE_URL"]
async fn only_events_that_core_sealed_let_a_change_happen() {
    let _one_token = SEAL_TOKEN.lock().await;
    crate::test_database::with_test_database(|db| async move {
        const APPROVAL: &str = "object.approval";
        const TOKEN: &str = "FDAI_EXECUTOR_DISPATCH_TOKEN";
        std::env::set_var(TOKEN, "a-token-that-only-two-services-have");
        let store = Store::Database(db.cfg.clone());
        let add = |topic: &'static str, publisher: &'static str, payload: Value, seal: Option<String>| {
            let seal = seal.map_or_else(|| String::from("NULL"), |seal| format!("'{seal}'"));
            let sql = format!("INSERT INTO agent_event (topic, publisher, correlation_id, \
                idempotency_key, ordering_key, payload, seal) VALUES ('{topic}', '{publisher}', 'c', \
                gen_random_uuid()::text, 'o', '{payload}'::jsonb, {seal})");
            let db = &db;
            async move { db.query(&sql).await }
        };
        let approval = json!({"approval_id": "a-1", "decision": "approved", "limit": 1.0});
        let approved = |id: &str| {
            let (facts, store) = (json!({"approval_id": id, "decision": "approved"}), &store);
            async move { store.agent_published("Var", APPROVAL, &facts, Some(600)).await.expect("read") }
        };

        // A row that some other service with the same database wrote.
        add(APPROVAL, "Var", approval.clone(), None).await;
        assert!(!approved("a-1").await);
        // The seal of another decision, and of the same words from another agent.
        let other = json!({"approval_id": "a-0", "decision": "approved", "limit": 1.0});
        add(APPROVAL, "Var", approval.clone(), event_seal::seal(APPROVAL, "Var", &other)).await;
        add(APPROVAL, "Var", approval.clone(), event_seal::seal(APPROVAL, "Thor", &approval)).await;
        assert!(!approved("a-1").await);
        add(APPROVAL, "Var", approval.clone(), event_seal::seal(APPROVAL, "Var", &approval)).await;
        assert!(approved("a-1").await, "the seal also fits after the database stored the payload");

        // An undo that nobody saw does not count, and the newest row decides.
        let seen = json!({"undo_kind": "tag", "outcome": "undo_verified"});
        let undo = || async { store.undo_was_seen("tag", 600).await.expect("read") };
        add(OBSERVATION, "Heimdall", seen.clone(), None).await;
        assert!(!undo().await);
        let seal = event_seal::seal(OBSERVATION, "Heimdall", &seen);
        add(OBSERVATION, "Heimdall", seen.clone(), seal).await;
        assert!(undo().await);

        // Undoing a change stays possible for a row without a seal.
        add("object.rollback", "Vidar", json!({"execution_id": "e-1"}), None).await;
        let order = json!({"execution_id": "e-1"});
        assert!(store.agent_published("Vidar", "object.rollback", &order, None).await.expect("read"));

        // Another token means another Core.
        std::env::set_var(TOKEN, "another-token-of-another-installation");
        assert!(!approved("a-1").await && !undo().await);
    })
    .await;
}

#[tokio::test]
async fn a_verified_effect_closes_the_execution() {
    let lab = Lab::new().await;
    let (_, done) = lab.call("execute", lab.approved_tag().await).await;
    let id = done["execution_id"].clone();
    let observation = json!({"execution_id": id, "outcome": "verified"});
    lab.published("Heimdall", "object.recovery-effect-observation", observation.clone()).await;
    let (status, closed) = lab.call("verify-effect", observation).await;
    assert_eq!((status, &closed["effect_verified"]), (200, &json!(true)));
    let other = lab.prepared("azure.vm.readback_check", &target(), "other").await;
    assert_eq!(lab.call("execute", other).await.0, 200, "the target is free");
}

#[tokio::test]
async fn an_existing_value_is_never_overwritten_or_removed() {
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    let set = |value: &str| {
        lab.azure.tags.lock().expect("tags").insert(String::from("Environment"), value.to_string());
    };
    set("production");
    let (status, answer) = lab.call("execute", request).await;
    assert_eq!((status, &answer["status"]), (200, &json!("no_change_needed")));
    assert_eq!(answer["provider_effect_applied"], false);
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);

    // After our change, a person sets another value. The rollback keeps it.
    let lab = Lab::new().await;
    let (_, done) = lab.call("execute", lab.approved_tag().await).await;
    lab.azure.tags.lock().expect("tags").insert(String::from("environment"), String::from("production"));
    let order = json!({"execution_id": done["execution_id"], "state": "requested"});
    lab.published("Vidar", "object.rollback", order.clone()).await;
    let (status, kept) = lab.call("rollback", order).await;
    assert_eq!((status, &kept["status"]), (200, &json!("replaced_by_another_change")));
    assert_eq!(lab.tag().as_deref(), Some("production"));
}

#[tokio::test]
async fn a_refusal_by_azure_is_final_and_frees_the_target() {
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    lab.azure.refuse.store(1, Ordering::SeqCst);
    for _ in 0..2 {
        let (status, answer) = lab.call("execute", request.clone()).await;
        assert_eq!((status, &answer["error"]), (403, &json!("provider_refused")));
        assert_eq!(answer["message"], "azure_403:AuthorizationFailed:Microsoft.Resources/tags/write:Tag Contributor");
    }
    let other = lab.prepared("azure.vm.readback_check", &target(), "other").await;
    assert_eq!(lab.call("execute", other).await.0, 200);
}

#[tokio::test]
async fn it_says_what_it_may_do_and_never_takes_a_part_for_the_whole() {
    let lab = Lab::new().await;
    let ask = |body: Value| post_permissions(State(lab.state.clone()), Json(body));
    let (status, _) = ask(json!({"logical_target": target()})).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "Azure refused the reading");
    let role = json!({"actions": ["Microsoft.Compute/*"], "notActions": []});
    *lab.azure.access.lock().expect("access") = json!({"permissions": {"value": [role]}});
    let (status, Json(answer)) = ask(json!({"logical_target": target()})).await;
    assert_eq!((status, &answer["permissions"], &answer["deny_assignments"]), (StatusCode::OK, &json!([role]), &Value::Null));
    *lab.azure.access.lock().expect("access") = json!({"permissions": {"value": [role], "nextLink": "more"}});
    assert_eq!(ask(json!({"logical_target": target()})).await.0, StatusCode::BAD_GATEWAY);
    let unknown = ask(json!({"logical_target": "scope-0/resource-group/other"})).await;
    assert_eq!(unknown.1["error"], "target_not_in_inventory");
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_operator_stops_every_change_but_no_rollback() {
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    let mode_key = format!("{MODE_KEY_PREFIX}remediate.tag-add");
    for (key, off, on, reason) in [
        (KILL_SWITCH_KEY, json!({"stopped": true}), json!({"stopped": false}), KILL_SWITCH_ON),
        (RUNTIME_POLICY_KEY, json!({"changes": {"autonomy_profile": "strict-readonly"}}), json!({}), READ_ONLY_POLICY),
        (&mode_key, json!({"mode": "shadow"}), json!({"mode": "enforce"}), "action_type_is_in_shadow_mode"),
    ] {
        lab.set(key, off);
        let (status, answer) = lab.call("execute", request.clone()).await;
        assert_eq!((status, &answer["error"]), (403, &json!(reason)));
        lab.set(key, on);
    }
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
    let (status, done) = lab.call("execute", request).await;
    assert_eq!(status, 200, "nothing was used up: {done}");
    lab.set(KILL_SWITCH_KEY, json!({"stopped": true}));
    let order = lab.order_rollback(&done).await;
    assert_eq!(lab.call("rollback", order).await.1["status"], "rolled_back");
}

#[tokio::test]
async fn a_rollback_that_azure_refuses_ends_and_frees_the_target() {
    let lab = Lab::new().await;
    let (_, done) = lab.call("execute", lab.approved_tag().await).await;
    lab.azure.refuse.store(1, Ordering::SeqCst);
    let order = lab.order_rollback(&done).await;
    for _ in 0..2 {
        let (status, answer) = lab.call("rollback", order.clone()).await;
        assert_eq!((status, &answer["error"]), (409, &json!(RESTORE_FAILED)), "{answer}");
        assert_eq!(answer["message"], "azure_403:AuthorizationFailed:Microsoft.Resources/tags/write:Tag Contributor");
    }
    assert_eq!(lab.tag().as_deref(), Some("unassigned"));
    let other = lab.prepared("azure.vm.readback_check", &target(), "other").await;
    assert_eq!(lab.call("execute", other).await.0, 200, "the target is free");
}

#[tokio::test]
async fn safeguards_refuse_an_incomplete_or_changed_request() {
    let lab = Lab::new().await;
    let valid = lab.approved_tag().await;
    for (name, value, error) in [
        ("approval_id", Value::Null, "missing_approval_id"),
        ("approver_id", Value::Null, "missing_approver_id"),
        ("approver_id", json!("THOR-example"), "identity_separation_violated"),
        ("approver_id", json!("other@example.com"), "approval_not_recorded"),
        ("stop_condition", Value::Null, "missing_stop_condition"),
        ("stop_condition", json!("a_high_anomaly_after_the_change"), "unknown_stop_condition"),
        ("rollback_plan", Value::Null, "missing_rollback_plan"),
        ("rollback_tested", json!(false), "untested_rollback_plan"),
        ("affected_resources", json!(5), "blast_radius_exceeded"),
        ("affected_resources", Value::Null, "missing_affected_resources"),
        ("blast_radius_limit", Value::Null, "missing_blast_radius_limit"),
        ("blast_radius_limit", json!(50), "blast_radius_limit_differs_from_the_catalog"),
        ("blast_radius_limit", json!(0), "blast_radius_exceeded"),
        ("dry_run_id", json!("dr-other"), "dry_run_not_found"),
        ("parameters", json!({"tag_name": "a", "tag_value": "b"}), "dry_run_mismatch"),
        ("action_type", json!("azure.subscription.delete_all"), "provider_commit_fence_ineligible"),
        ("action_type", json!("remediate.revoke-entra-sessions"), "provider_commit_fence_ineligible"),
        ("idempotency_key", Value::Null, "missing_idempotency_key"),
    ] {
        let mut request = valid.clone();
        request[name] = value;
        let (status, answer) = lab.call("execute", request).await;
        assert!(matches!(status, 400 | 403), "{name}: {status}");
        assert_eq!(answer["error"], error, "{name}");
    }
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
    assert_eq!(lab.state.denied.load(Ordering::SeqCst), 18);
    // Every refusal stays in the audit, also after a restart, and the same one only once a day.
    let count = |lab: &Lab| lab.refusals().len();
    assert_eq!(count(&lab), 18);
    let mut repeated = valid.clone();
    repeated["rollback_tested"] = json!(false);
    assert_eq!(lab.call("execute", repeated).await.0, 403);
    assert_eq!(count(&lab), 18);
    let found = lab.refusals().into_iter().find(|it| it["error"] == "untested_rollback_plan");
    let found = found.expect("recorded");
    assert_eq!((&found["operation"], &found["approval_id"]), (&json!("execute"), &json!("approval-1")));
    assert_eq!(found["logical_target"], target());

    let elsewhere = json!({
        "logical_target": "scope-0000000000000000/resource-group/rg-x", "action_type": "remediate.tag-add",
        "stop_condition": stop_condition("remediate.tag-add"), "rollback_plan": "r",
        "affected_resources": 1, "blast_radius_limit": 1, "parameters": parameters(),
    });
    assert_eq!(lab.call("dry-run", elsewhere).await.1["error"], "target_not_in_inventory");
}

#[tokio::test]
async fn dispatch_requires_current_core_entitlement_without_blocking_dry_run() {
    let mut lab = Lab::new().await;
    let request = lab.approved_tag().await;
    let readback = lab.prepared("AZURE.VM.READBACK_CHECK", "example-group/example-vm", "readback").await;
    for (decision, reason) in [
        (ProjectionDecision::Unavailable, "typed_mutation_entitlement_unavailable"),
        (ProjectionDecision::Withheld, "typed_mutation_entitlement_required"),
        (ProjectionDecision::AllowedUntil(Instant::now()), "typed_mutation_entitlement_required"),
    ] {
        lab.state.entitlement_fixture = Some(decision);
        let (status, denial) = lab.call("execute", request.clone()).await;
        assert_eq!((status, &denial["error"]), (403, &json!(reason)));
        assert_eq!(denial["required_capability"], "operations.typed-mutation");
    }
    let (status, answer) = lab.call("execute", readback).await;
    assert_eq!(status, 200);
    assert_eq!(answer["execution_mode"], "shadow_bounded_readback");
    assert_eq!(answer["provider_effect_applied"], false);
}

#[tokio::test]
async fn an_action_without_an_adapter_is_recorded_and_never_verified() {
    let lab = Lab::new().await;
    let request = lab.prepared("azure.vm.readback_check", "rg-prod/app-01", "key-1").await;
    let (status, first) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &first["status"]), (200, &json!(RECORDED_WITHOUT_EFFECT)));
    let (_, second) = lab.call("execute", request.clone()).await;
    assert_eq!(second["replayed"], true);
    assert_eq!(second["execution_id"], first["execution_id"]);
    let mut conflicting = request;
    conflicting["approval_id"] = json!("approval-2");
    let (status, answer) = lab.call("execute", conflicting).await;
    assert_eq!((status, &answer["error"]), (409, &json!("idempotency_conflict")));
    let claim = json!({"execution_id": first["execution_id"], "outcome": "verified"});
    let (status, answer) = lab.call("verify-effect", claim).await;
    assert_eq!((status, &answer["error"]), (409, &json!("no_provider_effect_to_verify")));
    // Nothing changed, so nothing keeps the target locked.
    let next = lab.prepared("azure.vm.readback_check", "rg-prod/app-01", "key-2").await;
    assert_eq!(lab.call("execute", next).await.0, 200);
}

#[tokio::test]
async fn a_standing_authorization_starts_nothing() {
    let lab = Lab::new().await;
    let mut request = lab.prepared("azure.vm.readback_check", "rg-prod/app-01", "a").await;
    request["autonomy_class"] = json!("Autonomy.A3_E");
    request["standing_envelope_expires_at_s"] = json!(now_unix_secs() + 3600);
    request["distinct_approvers"] = json!(2);
    request["precedent_or_drill_verified"] = json!(true);
    let (status, answer) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!("standing_authorization_not_supported")));
    request["autonomy_class"] = Value::Null;
    assert_eq!(lab.call("execute", request).await.0, 200);
}

#[tokio::test]
async fn without_the_store_nothing_is_accepted() {
    let mut lab = Lab::new().await;
    let request = lab.prepared("azure.vm.readback_check", "rg-prod/app-01", "key-1").await;
    lab.state.store = Arc::new(Store::Unavailable);
    let (status, answer) = lab.call("execute", request).await;
    assert_eq!((status, &answer["error"]), (503, &json!("execution_store_unavailable")));
}

#[tokio::test]
async fn the_limits_come_from_the_catalog_and_not_from_the_caller() {
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    let entry = "action-type:remediate.tag-add";
    let weaker = json!({"name": "remediate.tag-add",
        "stop_conditions": [{"kind": "time_box_exceeded_seconds", "seconds": 86_400}]});
    let mut changed = request.clone();
    changed["stop_condition"] = StopCondition::from_catalog(&weaker).expect("condition").to_value();
    let (status, answer) = lab.call("execute", changed).await;
    assert_eq!((status, &answer["error"]), (403, &json!("stop_condition_differs_from_the_catalog")));
    // Core is older than this service, so its stored catalog does not have the limits yet.
    for (stored, error) in [
        (json!({"name": "remediate.tag-add"}), "the_catalog_declares_no_stop_condition"),
        (json!({"stop_conditions": [{"kind": "error_rate_above", "threshold": 0.1}]}),
            "no_declared_stop_condition_can_be_evaluated"),
    ] {
        lab.set(entry, stored);
        for path in ["dry-run", "execute"] {
            let (status, answer) = lab.call(path, request.clone()).await;
            assert_eq!((status, &answer["error"]), (403, &json!(error)), "{path}");
        }
    }
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_approval_counts_only_for_the_value_that_the_person_saw() {
    let plan = |count: i64| json!({"sku": {"name": "S1", "capacity": count}, "properties": {}});
    let lab = Lab::new().await;
    let old = lab.approved("ops.scale-out", APP_PLAN, Value::Null, plan(2)).await;
    // Somebody scales between the dry run and the execution.
    *lab.azure.resource.lock().expect("resource") = plan(5);
    for _ in 0..2 {
        let (status, answer) = lab.call("execute", old.clone()).await;
        assert_eq!((status, &answer["message"]), (403, &json!(VALUE_CHANGED)));
    }
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
    // A new dry run shows the new value, but the old approval does not cover it.
    let mut fresh = lab.prepared_with("ops.scale-out", &resource(APP_PLAN), "run-2", Value::Null).await;
    fresh["approval_id"] = json!("approval-2");
    let (status, answer) = lab.call("execute", fresh.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!("approval_not_recorded")));
    lab.approve_as(&fresh, json!({"approval_id": "approval-2"})).await;
    let (status, answer) = lab.call("execute", fresh).await;
    assert_eq!((status, &answer["value_after"]), (200, &json!(6)), "{answer}");
}

#[tokio::test]
async fn an_untested_undo_runs_only_as_an_accepted_rehearsal_on_a_released_resource() {
    let lab = Lab::new().await;
    let mut request = lab.tag_request().await;
    request["rollback_tested"] = json!(false);
    request["rehearsal"] = json!(true);
    lab.approve_as(&request, json!({})).await;
    let (status, answer) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!("drill_not_allowed_on_this_resource")));
    lab.azure.tags.lock().expect("tags").insert("fdai-drill".into(), "allowed".into());
    let (status, answer) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!("approval_not_recorded")),
        "the person did not accept an untested undo");
    // Saying that the undo was tested does not make it so.
    let mut claimed = request.clone();
    claimed["rollback_tested"] = json!(true);
    let (status, answer) = lab.call("execute", claimed).await;
    assert_eq!((status, &answer["error"]), (403, &json!(UNDO_NOT_TESTED)));
    // Neither does an observed undo of another kind of change.
    lab.undo_was_seen("ops.scale-out", &resource(APP_PLAN), &Value::Null).await;
    lab.approve_as(&request, json!({"accepts_untested_undo": true})).await;
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["status"]), (200, &json!(AWAITING_VERIFICATION)), "{done}");
}

#[tokio::test]
async fn provider_errors_in_a_row_stop_the_change() {
    // Azure takes the change and then stops answering, so the change must be undone.
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    lab.azure.lose_answer.store(1, Ordering::SeqCst);
    lab.azure.broken.store(2, Ordering::SeqCst);
    let mut answers = Vec::new();
    for _ in 0..3 {
        answers.push(lab.call("execute", request.clone()).await);
    }
    assert_eq!((answers[0].0, answers[1].0), (502, 502));
    let (status, stopped) = answers.remove(2);
    assert_eq!((status, &stopped["status"]), (200, &json!(AWAITING_VERIFICATION)), "{stopped}");
    assert_eq!(stopped["stopped_by"], "provider_api_error_streak: 3 failed calls in a row");
    let order = lab.order_rollback(&stopped).await;
    assert_eq!(lab.call("rollback", order).await.1["status"], "rolled_back");
    assert_eq!(lab.tag(), None);
}

#[tokio::test]
async fn the_time_box_also_ends_while_azure_does_not_answer() {
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    lab.azure.lose_answer.store(1, Ordering::SeqCst);
    let (status, _) = lab.call("execute", request.clone()).await;
    assert_eq!(status, 502);
    // This action type counts no errors, and Azure has worked on the change for too long.
    let id = format!("exec-{}", &sha256_hex_raw(b"approval:approval-1")[..32]);
    let mut record = lab.state.store.execution(&id).await.expect("store").expect("execution");
    record["stop_condition"]["any_of"] =
        json!([{"kind": "target_resource_degraded"}, {"kind": "time_box_exceeded_seconds", "seconds": 60}]);
    record["dispatched_at_s"] = json!(now_unix_secs() - 30);
    lab.set(&format!("isolated-executor:exec:{id}"), record.clone());
    lab.azure.broken.store(2, Ordering::SeqCst);
    assert_eq!(lab.call("execute", request.clone()).await.0, 502, "there is still time");
    record["dispatched_at_s"] = json!(now_unix_secs() - 90);
    lab.set(&format!("isolated-executor:exec:{id}"), record);
    let (status, stopped) = lab.call("execute", request).await;
    assert_eq!((status, &stopped["status"]), (200, &json!(AWAITING_VERIFICATION)), "{stopped}");
    assert_eq!(stopped["stopped_by"], "time_box_exceeded_seconds: no result after 60 seconds");
}

#[tokio::test]
async fn a_later_failed_undo_overrides_an_earlier_success() {
    let lab = Lab::new().await;
    let request = lab.approved_tag().await;
    let failed = json!({"outcome": "undo_not_observed", "undo_kind": "tag"});
    lab.published("Heimdall", OBSERVATION, failed).await;
    let (status, answer) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!(UNDO_NOT_TESTED)));
    lab.undo_was_seen("remediate.tag-add", &target(), &parameters()).await;
    assert_eq!(lab.call("execute", request).await.0, 200);
}

#[tokio::test]
async fn an_execution_of_the_older_version_ends_without_weaker_checks() {
    let old = |lab: &Lab, dispatched: Value| {
        let request = json!({
            "logical_target": target(), "action_type": "remediate.tag-add",
            "stop_condition": "a_high_anomaly", "rollback_plan": "snapshot_restore",
            "affected_resources": 1, "blast_radius_limit": 1, "parameters": parameters(),
            "approval_id": "approval-1", "approver_id": APPROVER, "executor_id": "thor-example",
            "rollback_tested": true, "dry_run_id": "dr-1", "dry_run_digest": "x", "idempotency_key": "k",
        });
        // How the older version named a request and its execution.
        let plan = sha256_hex_raw(json!([target(), "remediate.tag-add", 1, 1, "a_high_anomaly",
            "snapshot_restore", parameters()]).to_string().as_bytes());
        let digest = sha256_hex_raw(
            json!(["approval-1", APPROVER, "thor-example", plan]).to_string().as_bytes());
        let id = format!("exec-{}", &sha256_hex_raw(b"approval:approval-1")[..32]);
        let scope = arm_scope(&target(), SUBSCRIPTION).expect("scope");
        lab.set(&format!("isolated-executor:exec:{id}"), json!({
            "execution_id": id, "revision": 1, "request_digest": digest, "executor_id": "thor-example",
            "logical_target": target(), "action_type": "remediate.tag-add",
            "stop_condition": "a_high_anomaly", "rollback_plan": "snapshot_restore",
            "change": {"scope": scope, "parameters": parameters()}, "status": DISPATCHING,
            "value_before_read": !dispatched.is_null(), "value_before": null,
            "value_after": "unassigned", "dispatched_at_s": dispatched, "steps": [],
            "provider_effect_applied": false,
        }));
        request
    };
    // Nothing was sent to Azure yet, and nobody checked the undo or the impact.
    let lab = Lab::new().await;
    let request = old(&lab, Value::Null);
    let (status, answer) = lab.call("execute", request).await;
    assert_eq!((status, &answer["message"]), (403, &json!("unknown_stop_condition")));
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
    // Azure already has this one, so it only ends.
    let lab = Lab::new().await;
    let request = old(&lab, json!(now_unix_secs()));
    lab.azure.tags.lock().expect("tags").insert("environment".into(), "unassigned".into());
    let (status, answer) = lab.call("execute", request).await;
    assert_eq!((status, &answer["status"]), (200, &json!(AWAITING_VERIFICATION)), "{answer}");
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
}

/// Applies a change and undoes it. Returns what Azure showed after each of the two.
async fn there_and_back(action: &str, kind: &str, parameters: Value, now: Value) -> (Value, Value) {
    let lab = Lab::new().await;
    let request = lab.approved(action, kind, parameters, now).await;
    let (mut status, mut done) = lab.call("execute", request.clone()).await;
    if status == 202 {
        let changes = lab.azure.changes.load(Ordering::SeqCst);
        assert_eq!((done["status"].as_str(), changes), (Some(DISPATCHING), 1));
        lab.finish_work();
        (status, done) = lab.call("execute", request).await;
        assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 1, "{action} is sent once");
    }
    assert_eq!((status, &done["status"]), (200, &json!(AWAITING_VERIFICATION)), "{done}");
    let changed = lab.shown();
    let order = lab.order_rollback(&done).await;
    let (mut status, mut undone) = lab.call("rollback", order.clone()).await;
    if status == 202 {
        assert_eq!(undone["status"], RESTORING);
        lab.finish_work();
        (status, undone) = lab.call("rollback", order).await;
    }
    assert_eq!((status, &undone["status"]), (200, &json!("rolled_back")), "{undone}");
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 2);
    (changed, lab.shown())
}

#[tokio::test]
async fn every_kind_of_change_runs_once_and_restores_the_earlier_value() {
    let tls = json!({"https_only": true});
    let account = json!({"properties": {"supportsHttpsTrafficOnly": false, "other": 1}});
    let (changed, restored) =
        there_and_back("remediate.set-tls-policy", STORAGE, tls, account.clone()).await;
    assert_eq!(changed["properties"], json!({"supportsHttpsTrafficOnly": true, "other": 1}));
    assert_eq!(restored, account);

    let blobs = json!({"properties": {"cors": {}, "deleteRetentionPolicy": {"enabled": false}}});
    let keep = json!({"retention_days": 14});
    let (changed, restored) =
        there_and_back("remediate.enable-backup-protection", STORAGE, keep, blobs.clone()).await;
    assert_eq!(changed["properties"]["deleteRetentionPolicy"], json!({"enabled": true, "days": 14}));
    assert_eq!(changed["properties"]["cors"], json!({}), "the other settings stay");
    assert_eq!(restored, blobs);

    for kind in [SCALE_SET, APP_PLAN] {
        let plan = json!({"sku": {"name": "S1", "capacity": 2}, "properties": {}});
        let (changed, restored) =
            there_and_back("ops.scale-out", kind, Value::Null, plan.clone()).await;
        assert_eq!(changed["sku"], json!({"name": "S1", "capacity": 3}));
        assert_eq!(restored, plan);
    }

    let power = |state: &str| json!({"statuses": [{"code": format!("PowerState/{state}")}]});
    let (changed, restored) =
        there_and_back("ops.start-vm", VM, Value::Null, power("deallocated")).await;
    assert_eq!((changed, restored), (power("running"), power("deallocated")));

    let first = server("Healthy", &json!("1"), &json!("2"));
    let (changed, restored) =
        there_and_back("ops.failover-primary", POSTGRES, Value::Null, first.clone()).await;
    assert_eq!((changed, restored), (server("Healthy", &json!("2"), &json!("1")), first));
}

#[tokio::test]
async fn an_account_with_an_nfs_share_keeps_working_without_https() {
    let lab = Lab::new().await;
    let action = "remediate.set-tls-policy";
    let share = |protocol: &str| json!([{"properties": {"enabledProtocols": protocol}}]);
    for (kind, shares, nfs_blobs, refused) in [
        ("FileStorage", share("NFS"), false, true), ("FileStorage", share("SMB"), false, false),
        ("StorageV2", json!([]), true, true), ("StorageV2", json!([]), false, false),
    ] {
        *lab.azure.resource.lock().expect("resource") = json!({"kind": kind, "value": shares,
            "properties": {"supportsHttpsTrafficOnly": false, "isNfsV3Enabled": nfs_blobs}});
        let (status, answer) = lab.call("dry-run", json!({
            "logical_target": resource(STORAGE), "action_type": action, "stop_condition": stop_condition(action),
            "rollback_plan": "snapshot_restore", "affected_resources": 1, "blast_radius_limit": 1,
            "parameters": {"https_only": true},
        })).await;
        assert_eq!((status, &answer["passed"]), (200, &json!(!refused)), "{kind}: {answer}");
        assert_eq!(answer["error"], if refused { json!("an_nfs_share_needs_this_setting") } else { Value::Null });
    }
}

#[tokio::test]
async fn a_public_endpoint_closes_and_opens_again_only_beside_a_private_one() {
    let close = "remediate.restrict-network-access";
    let connections = |status: &str| {
        json!([{"properties": {"privateLinkServiceConnectionState": {"status": status}}}])
    };
    let service = |access: &str, status: &str| {
        json!({"properties": {"publicNetworkAccess": access, "minimalTlsVersion": "1.2",
            "privateEndpointConnections": connections(status)}})
    };
    for kind in PUBLIC.iter().copied().chain([STORAGE]) {
        let open = service("Enabled", "Approved");
        let (changed, restored) = there_and_back(close, kind, Value::Null, open.clone()).await;
        assert_eq!(changed, service("Disabled", "Approved"), "{kind}");
        assert_eq!(restored, open, "{kind}");
    }
    let server = |access: &str| {
        json!({"properties": {"network": {"publicNetworkAccess": access},
            "privateEndpointConnections": connections("Approved")}})
    };
    let (changed, restored) =
        there_and_back(close, POSTGRES, Value::Null, server("Enabled")).await;
    assert_eq!((changed, restored), (server("Disabled"), server("Enabled")));

    // Without a private endpoint nobody could connect any more.
    let lab = Lab::new().await;
    *lab.azure.resource.lock().expect("resource") = service("Enabled", "Pending");
    let request = json!({
        "logical_target": resource(STORAGE), "action_type": close, "stop_condition": stop_condition(close),
        "rollback_plan": "snapshot_restore", "affected_resources": 1, "blast_radius_limit": 1,
    });
    let (_, answer) = lab.call("dry-run", request).await;
    assert_eq!((&answer["passed"], &answer["error"]), (&json!(false), &json!("no_approved_private_endpoint")));
}

#[tokio::test]
async fn encryption_and_an_identity_turn_on_and_off() {
    let transport = |value: &str| {
        json!({"properties": {"value": value, "source": "user-override"}})
    };
    let (changed, restored) = there_and_back(
        "remediate.enable-encryption",
        POSTGRES,
        json!({"in_transit": true}),
        transport("off"),
    )
    .await;
    assert_eq!((changed, restored), (transport("on"), transport("off")));

    let database = |state: &str| json!({"properties": {"state": state}});
    let (changed, restored) =
        there_and_back("remediate.enable-tde", SQL_DATABASE, Value::Null, database("Disabled")).await;
    assert_eq!((changed, restored), (database("Enabled"), database("Disabled")));

    let machine = json!({"properties": {"provisioningState": "Succeeded"}});
    let (changed, restored) =
        there_and_back("remediate.assign-identity", VM, Value::Null, machine.clone()).await;
    assert_eq!(changed["identity"], json!({"type": "SystemAssigned"}));
    assert_eq!(restored["identity"], json!({"type": "None"}));
    assert_eq!(restored["properties"], machine["properties"]);
}

/// A group with one rule that opens SSH, one that opens every port, and two harmless ones.
/// Azure accepts the encryption of a database and gives up on it while a backup is open.
#[tokio::test]
async fn work_that_azure_gives_up_is_sent_again_later_and_its_reason_is_kept() {
    let off = json!({"properties": {"state": "Disabled"}});
    let lab = Lab::new().await;
    let request = lab.approved("remediate.enable-tde", SQL_DATABASE, json!({}), off).await;
    *lab.azure.work.lock().expect("work") = Some(json!({"status": "InProgress"}));
    let sent = || lab.azure.changes.load(Ordering::SeqCst);

    lab.call("execute", request.clone()).await;
    lab.call("execute", request.clone()).await;
    assert_eq!(sent(), 1, "Azure still works on the first request");

    let error = json!({"code": "45199", "message": "Please wait for the log backup to complete."});
    *lab.azure.work.lock().expect("work") = Some(json!({"status": "Failed", "error": error}));
    lab.call("execute", request.clone()).await;
    assert_eq!(sent(), 1, "the next request waits a moment");
    lab.edit_execution("sent_at_s", json!(1));
    lab.call("execute", request.clone()).await;
    assert_eq!(sent(), 2);

    // Whatever Azure said about an earlier attempt, a change that worked keeps no error.
    *lab.azure.resource.lock().expect("resource") = json!({"properties": {"state": "Enabled"}});
    let (_, done) = lab.call("execute", request.clone()).await;
    assert_eq!((&done["provider_effect_applied"], &done["provider_error"]), (&json!(true), &Value::Null));
}

#[tokio::test]
async fn work_that_never_succeeds_ends_with_the_reason_of_azure() {
    let off = json!({"properties": {"state": "Disabled"}});
    let lab = Lab::new().await;
    let request = lab.approved("remediate.enable-tde", SQL_DATABASE, json!({}), off).await;
    let error = json!({"code": "NeedsLogBackup", "message": "Please wait for the log backup to complete."});
    *lab.azure.work.lock().expect("work") = Some(json!({"status": "Failed", "error": error}));
    let sent = || lab.azure.changes.load(Ordering::SeqCst);
    lab.call("execute", request.clone()).await;
    lab.edit_execution("dispatched_at_s", json!(1));
    let (status, _) = lab.call("execute", request.clone()).await;
    assert_eq!(status, 202, "the last request went out a moment ago");
    lab.edit_execution("sent_at_s", json!(1));
    let (status, answer) = lab.call("execute", request).await;
    assert_eq!((status, &answer["error"]), (403, &json!("provider_refused")), "{answer}");
    assert_eq!(answer["message"], "azure_work_failed:NeedsLogBackup: Please wait for the log backup to complete.");
    assert_eq!(sent(), 1, "nothing goes out after the time is over");
    assert!(is_final("azure_work_failed:ProvisioningDisabled: not here") && !is_final("azure_work_failed:45199: wait"));
}

/// A database server reports that it is healthy a little before it takes the next failover.
#[tokio::test]
async fn a_failover_that_azure_gave_up_on_goes_out_again_also_as_the_undo() {
    let busy = || Some(json!({"status": "Failed", "error": {"code": "ServerBusy", "message": "Try again later."}}));
    let healthy = server("Healthy", &json!("1"), &json!("2"));
    let lab = Lab::new().await;
    let sent = || lab.azure.changes.load(Ordering::SeqCst);
    let request = lab.approved("ops.failover-primary", POSTGRES, Value::Null, healthy.clone()).await;
    *lab.azure.work.lock().expect("work") = busy();
    assert_eq!(lab.call("execute", request.clone()).await.0, 202);
    assert_eq!((lab.call("execute", request.clone()).await.0, sent()), (202, 1), "it went out a moment ago");
    lab.edit_execution("sent_at_s", json!(1));
    lab.call("execute", request.clone()).await;
    assert_eq!(sent(), 2);

    // Azure takes it now, and is busy again when the undo arrives.
    lab.edit_execution("work", Value::Null);
    let changed = server("Healthy", &json!("2"), &json!("1"));
    *lab.azure.resource.lock().expect("resource") = changed.clone();
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["status"]), (200, &json!(AWAITING_VERIFICATION)), "{done}");
    let order = lab.order_rollback(&done).await;
    lab.call("rollback", order.clone()).await;
    lab.call("rollback", order.clone()).await;
    assert_eq!(sent(), 3);
    lab.edit_execution("sent_at_s", json!(1));
    *lab.azure.resource.lock().expect("resource") = changed;
    lab.call("rollback", order.clone()).await;
    assert_eq!(sent(), 4);
    *lab.azure.resource.lock().expect("resource") = healthy;
    assert_eq!(lab.call("rollback", order).await.1["status"], "rolled_back");
}

fn security_group() -> Value {
    let rule = |name: &str, access: &str, source: &str, ports: &str| {
        json!({"name": name, "properties": {
            "direction": "Inbound", "access": access, "protocol": "Tcp", "priority": 100,
            "sourceAddressPrefix": source, "sourceAddressPrefixes": [],
            "destinationPortRange": ports, "destinationPortRanges": [],
        }})
    };
    json!({"etag": "one", "properties": {"provisioningState": "Succeeded", "securityRules": [
        rule("ssh", "Allow", "*", "22"), rule("all", "Allow", "Internet", "*"),
        rule("web", "Allow", "*", "443"), rule("deny", "Deny", "*", "*"),
    ]}})
}

#[tokio::test]
async fn an_open_port_closes_and_every_other_rule_stays() {
    let close = "remediate.restrict-network-access";
    let before = security_group();
    let (changed, restored) =
        there_and_back(close, NSG, json!({"blocked_port": 22}), before.clone()).await;
    let rules = &changed["properties"]["securityRules"];
    assert_eq!(rules[0]["properties"]["sourceAddressPrefix"], "VirtualNetwork");
    assert_eq!(rules[1]["properties"]["destinationPortRange"], Value::Null);
    assert_eq!(rules[1]["properties"]["destinationPortRanges"], json!(["0-21", "23-65535"]));
    for other in [2, 3] {
        assert_eq!(rules[other], before["properties"]["securityRules"][other]);
    }
    assert_eq!(restored, before);
}

#[tokio::test]
async fn a_rule_that_somebody_else_changes_is_never_overwritten() {
    let close = "remediate.restrict-network-access";
    let parameters = json!({"blocked_port": 22});
    let port = "/properties/securityRules/0/properties/destinationPortRange";
    let lab = Lab::new().await;
    let request = lab.approved(close, NSG, parameters.clone(), security_group()).await;
    // A new rule arrives between our read and our write. Azure refuses, and we read again.
    let mut newer = security_group();
    newer["etag"] = json!("two");
    let added = json!({"name": "added", "properties": {"access": "Deny"}});
    newer["properties"]["securityRules"].as_array_mut().expect("rules").push(added.clone());
    *lab.azure.interfere.lock().expect("interfere") = Some(newer);
    let (status, answer) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &answer["error"]), (502, &json!("provider_state_unknown")));
    assert_eq!(lab.azure.changes.load(Ordering::SeqCst), 0);
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["status"]), (200, &json!(AWAITING_VERIFICATION)), "{done}");
    assert_eq!(lab.shown()["properties"]["securityRules"][4], added);

    // Afterwards a person moves SSH to another port. The rollback keeps all of their work.
    *lab.azure.resource.lock().expect("resource").pointer_mut(port).expect("rule") = json!("2222");
    let theirs = lab.shown();
    let order = lab.order_rollback(&done).await;
    let (status, kept) = lab.call("rollback", order).await;
    assert_eq!((status, &kept["status"]), (200, &json!("replaced_by_another_change")));
    assert_eq!(lab.shown(), theirs);

    // Nothing opens the port, so there is nothing to change.
    let lab = Lab::new().await;
    let safe = json!({"properties": {"securityRules": []}});
    let request = lab.approved(close, NSG, parameters, safe.clone()).await;
    let (status, answer) = lab.call("execute", request).await;
    assert_eq!((status, &answer["status"]), (200, &json!("no_change_needed")));
    assert_eq!(lab.shown(), safe);
}

#[tokio::test]
async fn a_resource_that_cannot_take_the_change_fails_the_dry_run() {
    let lab = Lab::new().await;
    *lab.azure.resource.lock().expect("resource") = json!({"sku": {"capacity": 1}});
    let mut request = json!({
        "logical_target": resource(SCALE_SET), "action_type": "ops.scale-in", "stop_condition": stop_condition("ops.scale-in"),
        "rollback_plan": "snapshot_restore", "affected_resources": 1, "blast_radius_limit": 1,
    });
    let (_, answer) = lab.call("dry-run", request.clone()).await;
    assert_eq!(answer["passed"], false);
    assert_eq!(answer["error"], "the_last_instance_must_stay");
    // No change is known for this combination, so it is only recorded.
    request["logical_target"] = json!(resource(STORAGE));
    let (_, answer) = lab.call("dry-run", request).await;
    assert_eq!((&answer["passed"], &answer["simulated"]), (&json!(true), &json!(false)));
}

#[tokio::test]
async fn a_drill_runs_only_where_the_owner_allows_it() {
    let lab = Lab::new().await;
    *lab.azure.resource.lock().expect("resource") = json!({"sku": {"capacity": 3}});
    let request = json!({
        "logical_target": resource(SCALE_SET), "action_type": DRILL, "stop_condition": stop_condition(DRILL),
        "rollback_plan": "snapshot_restore", "affected_resources": 1, "blast_radius_limit": 1,
    });
    let (status, answer) = lab.call("dry-run", request.clone()).await;
    assert_eq!((status, &answer["error"]), (403, &json!("drill_not_allowed_on_this_resource")));
    lab.azure.tags.lock().expect("tags").insert("fdai-drill".into(), "allowed".into());
    let (_, answer) = lab.call("dry-run", request).await;
    assert_eq!(answer["expected_change"]["value_after"], 2);
}

#[test]
fn the_operator_may_make_the_changes_of_the_curated_rules_and_nothing_wider() {
    let catalog = fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog();
    let groups = catalog.map(|catalog| catalog.groups).unwrap_or_default();
    let allows = |action: &str| {
        groups.iter().any(|group| group.id == "operator" && group.actions.iter().any(|a| a == action))
    };
    for action in [
        "Microsoft.Network/networkSecurityGroups/write",
        // The other rules of the group travel along and can name application security groups.
        "Microsoft.Network/applicationSecurityGroups/joinNetworkSecurityRule/action",
        "Microsoft.Sql/servers/databases/transparentDataEncryption/write",
        "Microsoft.DBforPostgreSQL/flexibleServers/configurations/write",
        "Microsoft.Storage/storageAccounts/blobServices/write",
        "Microsoft.Cache/redis/write",
        "Microsoft.DocumentDB/databaseAccounts/write",
        "Microsoft.ContainerRegistry/registries/write",
    ] {
        assert!(allows(action), "{action}");
    }
    // These two also open vault access policies and reset the SQL administrator, so an owner
    // grants them only where FDAI may close such an endpoint.
    for action in ["Microsoft.KeyVault/vaults/write", "Microsoft.Sql/servers/write"] {
        assert!(!allows(action), "{action}");
    }
}

#[tokio::test]
async fn a_published_firewall_rule_is_added_and_taken_away_again() {
    let mine = json!({"name": "mine", "priority": 9, "action": "Block", "ruleType": "MatchRule", "matchConditions": []});
    let policy = json!({"etag": "one", "location": "koreacentral", "properties": {
        "provisioningState": "Succeeded", "customRules": [mine],
        "policySettings": {"state": "Enabled", "mode": "Prevention"},
        "managedRules": {"managedRuleSets": [{"ruleSetType": "OWASP", "ruleSetVersion": "3.2"}]},
    }});
    let parameters = json!({"cves": ["CVE-2026-142748", "CVE-2026-105519"], "effect": "block"});
    let (changed, restored) =
        there_and_back("remediate.add-waf-rule", WAF_POLICY, parameters, policy.clone()).await;
    let rules = changed["properties"]["customRules"].as_array().expect("rules");
    let known: Vec<_> = rules.iter().map(|rule| (rule["name"].as_str(), rule["priority"].as_u64(), rule["action"].as_str())).collect();
    assert_eq!(known, [
        (Some("mine"), Some(9), Some("Block")),
        (Some("CVE2026105519"), Some(10), Some("Block")),
        // The published priority 9 is taken.
        (Some("CVE2026142748"), Some(100), Some("Block")),
    ]);
    assert_eq!(rules[2]["matchConditions"].as_array().map(Vec::len), Some(5));
    assert_eq!(restored, policy);
}

fn web_network() -> Value {
    let path = arm_scope(&resource(NETWORK), SUBSCRIPTION).expect("scope");
    json!({"location": "koreacentral", "web_subnet": format!("{path}/subnets/web"), "properties": {
        "provisioningState": "Succeeded", "addressSpace": {"addressPrefixes": ["10.0.0.0/16"]},
        "subnets": [{"name": "web", "properties": {"addressPrefix": "10.0.0.0/24"}}],
    }})
}

fn gateway_parameters() -> Value {
    json!({"cves": ["CVE-2026-105519"], "effect": "log", "servers": [resource(VM)]})
}

impl Lab {
    /// Azure ends the deployment in this state, with or without the gateway in its subnet.
    fn end_deployment(&self, state: &str, attached: bool) {
        let mut stack = self.azure.stack.lock().expect("stack");
        let fields = &mut stack.as_mut().expect("stack")["properties"];
        fields["provisioningState"] = json!(state);
        if state == "failed" {
            fields["error"] = json!({"code": "DeploymentStackDeploymentFailed", "details": [{"message": "A policy forbids public addresses."}]});
        }
        let mut network = self.azure.resource.lock().expect("resource");
        network["properties"]["subnets"].as_array_mut().expect("subnets").push(json!({"name": "snet-fdai-waf", "properties": {
            "addressPrefix": "10.0.1.0/24", "applicationGatewayIPConfigurations": if attached { json!([{"id": "x"}]) } else { json!([]) },
        }}));
    }

    async fn takes_the_gateway_away(&self, done: &Value) {
        let order = self.order_rollback(done).await;
        let (status, undone) = self.call("rollback", order.clone()).await;
        assert_eq!((status, &undone["status"]), (202, &json!(RESTORING)), "{undone}");
        *self.azure.stack.lock().expect("stack") = None;
        *self.azure.resource.lock().expect("resource") = web_network();
        let (status, undone) = self.call("rollback", order).await;
        assert_eq!((status, &undone["status"]), (200, &json!("rolled_back")), "{undone}");
        assert_eq!(self.azure.changes.load(Ordering::SeqCst), 2, "one deployment and one removal");
    }
}

#[tokio::test]
async fn a_gateway_is_deployed_in_one_piece_and_removed_in_one_piece() {
    let lab = Lab::new().await;
    let request = lab.approved("ops.deploy-waf-gateway", NETWORK, gateway_parameters(), web_network()).await;
    let (status, answer) = lab.call("execute", request.clone()).await;
    assert_eq!((status, &answer["status"]), (202, &json!(DISPATCHING)), "{answer}");
    let sent = lab.azure.stack.lock().expect("stack").clone().expect("stack");
    let text = sent["properties"]["template"]["resources"].to_string();
    assert!(text.contains("\"10.0.1.0/24\"") && text.contains("\"ipAddress\":\"10.0.0.4\""), "{text}");
    // Azure still works, so nothing is sent a second time.
    assert_eq!(lab.call("execute", request.clone()).await.0, 202);
    lab.end_deployment("succeeded", true);
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["status"]), (200, &json!(AWAITING_VERIFICATION)), "{done}");
    assert!(done["stopped_by"].is_null());
    lab.takes_the_gateway_away(&done).await;
}

#[tokio::test]
async fn a_deployment_that_breaks_off_names_the_reason_and_leaves_nothing_behind() {
    let lab = Lab::new().await;
    let request = lab.approved("ops.deploy-waf-gateway", NETWORK, gateway_parameters(), web_network()).await;
    lab.call("execute", request.clone()).await;
    lab.end_deployment("failed", false);
    let (status, done) = lab.call("execute", request).await;
    assert_eq!((status, &done["status"]), (200, &json!(AWAITING_VERIFICATION)), "{done}");
    assert_eq!(done["stopped_by"], "azure_deployment_failed:DeploymentStackDeploymentFailed: A policy forbids public addresses.");
    lab.takes_the_gateway_away(&done).await;
}

#[tokio::test]
async fn a_gateway_needs_servers_of_its_own_network() {
    let lab = Lab::new().await;
    let mut network = web_network();
    network["web_subnet"] = json!("/subscriptions/x/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/other/subnets/web");
    *lab.azure.resource.lock().expect("resource") = network;
    let action = "ops.deploy-waf-gateway";
    let (status, answer) = lab.call("dry-run", json!({
        "logical_target": resource(NETWORK), "action_type": action, "stop_condition": stop_condition(action),
        "rollback_plan": "snapshot_restore", "affected_resources": 1, "blast_radius_limit": 1,
        "parameters": gateway_parameters(),
    })).await;
    assert!(status >= 400 && answer.to_string().contains("a_server_is_not_in_this_virtual_network"), "{status} {answer}");
}
