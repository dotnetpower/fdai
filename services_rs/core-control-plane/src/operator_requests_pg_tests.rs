//! Checks the shared operator API on a real database: what a person asks for on an incident is
//! stored before the answer and takes effect, and a list never hides a failed read.
#![allow(clippy::expect_used, clippy::panic)]

use crate::agent_runtime::AgentRuntime;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::hyper::{Method, Request};
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::http_body_util::BodyExt as _;
use fdai_http_runtime::pg_adapter::PgWireClient;
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{
    axum, build_axum_router_with_store_and_infra, AuthMode, CompatRouter, LiveInfraHandle,
    LocalAzureCliProfile, OperatorAuthenticator, OperatorPrincipal, OperatorPrincipalKind,
    OperatorRole, RuntimeStateStore, ServerRuntimeConfig,
};
use std::collections::BTreeSet;
use std::time::Duration;

const TOKEN: &str = "test-session-token-0123456789abcdef0123456789";
const PERSON: &str = "person-1";
const VM: &str = "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1";

/// The API of one service process. A second one stands for a restart.
struct Api {
    base: String,
}

impl Api {
    async fn start(infra: LiveInfraHandle, person: &str) -> Self {
        Self::start_as(infra, person, OperatorRole::Contributor, "contributor").await
    }

    async fn start_as(infra: LiveInfraHandle, person: &str, role: OperatorRole, name: &str) -> Self {
        let auth = OperatorAuthenticator::new(AuthMode::LocalAzureCli {
            profile: LocalAzureCliProfile {
                oid: person.to_string(),
                username: String::from("operator@example.com"),
                name: None,
                roles: vec![String::from(name)],
                source: String::from("azure-cli"),
            },
            principal: OperatorPrincipal {
                subject_id: person.to_string(),
                roles: BTreeSet::from([role]),
                principal_kind: OperatorPrincipalKind::Human,
                groups: BTreeSet::new(),
            },
            session_token: String::from(TOKEN),
        });
        let config = ServerRuntimeConfig {
            service_id: String::from("operator-service"),
            host: String::from("127.0.0.1"),
            port: 0,
            static_dir: None,
            cors_allow_origins: Vec::new(),
            entitlement_notice: String::from("not-activated"),
            console_runtime_config_json: None,
        };
        let store = RuntimeStateStore::open(None);
        let app = build_axum_router_with_store_and_infra(config, CompatRouter::new(), auth, store, infra);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        tokio::spawn(async move {
            let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
            axum::serve(listener, app).await.expect("serve");
        });
        Self { base }
    }

    async fn on(db: &TestDatabase, person: &str) -> Self {
        Self::start(LiveInfraHandle::from_dsn(&db.dsn).expect("infra"), person).await
    }

    async fn send(&self, method: Method, path: &str, key: Option<&str>, body: String) -> (u16, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {TOKEN}"))
            .header("content-type", "application/json");
        if let Some(key) = key {
            request = request.header("idempotency-key", key);
        }
        let answer = Client::builder(TokioExecutor::new())
            .build_http::<String>()
            .request(request.body(body).expect("request"))
            .await
            .expect("answer");
        let status = answer.status().as_u16();
        let bytes = answer.into_body().collect().await.expect("body").to_bytes();
        (status, serde_json::from_slice(&bytes).expect("JSON"))
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.send(Method::GET, path, None, String::new()).await
    }

    async fn intervene(&self, incident: &str, key: Option<&str>, body: Value) -> (u16, Value) {
        let path = format!("/incidents/{incident}/interventions");
        self.send(Method::POST, &path, key, body.to_string()).await
    }
}

async fn detected_incident(db: &TestDatabase, correlation_id: &str) {
    db.query(&format!(
        "INSERT INTO operator_incident_projection (correlation_id, valid_from_seq, last_seq, \
           projected_state, projected_vertical, projected_severity, search_document, \
           group_history_count, has_incident_activity, has_canonical_incident, \
           canonical_incident_id, history) \
         VALUES ('{correlation_id}', 1, 1, 'open', 'sre', 'high', '', 1, true, true, \
           'id-{correlation_id}', \
           '[{{\"action_kind\": \"incident.opened\"}}]')"
    ))
    .await;
}

/// Gives every new connection the rights of the operator service, and not those of the owner.
async fn as_operator_service(db: &TestDatabase) {
    let name = db.scalar("SELECT current_database()").await;
    db.query(&format!("ALTER DATABASE {name} SET role = 'fdai_operator'")).await;
}

async fn stored(db: &TestDatabase) -> String {
    db.scalar(
        "SELECT count(*) FILTER (WHERE key LIKE 'console\\_v1:operations:intervention:%') || ' ' \
           || count(*) FILTER (WHERE key LIKE 'console-audit:operations.incident.intervention:%') \
         FROM state_kv",
    )
    .await
}

/// Records what a person answered, like the console does.
async fn decide(db: &TestDatabase, id: &str, person: &str, decision: &str) {
    db.query(&format!(
        "INSERT INTO state_kv (key, value) VALUES ('console_v1:operations:hil_decision:{id}', \
         '{{\"decision\": \"{decision}\", \"reason\": \"checked\", \"actor\": \"{person}\"}}')"
    ))
    .await;
}

/// The first answer of a query that is not empty, or an empty text after 40 seconds.
async fn until(db: &TestDatabase, sql: &str) -> String {
    for _ in 0..200 {
        let seen = db.scalar(sql).await;
        if !seen.is_empty() {
            return seen;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    String::new()
}

fn state_of<'a>(incidents: &'a Value, correlation_id: &str) -> &'a Value {
    let items = incidents["items"].as_array().expect("items");
    let item = items.iter().find(|item| item["correlation_id"] == correlation_id);
    &item.expect("incident")["status"]
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_intervention_is_stored_once_and_takes_effect_after_a_restart() {
    with_test_database(|db| async move {
        detected_incident(&db, "corr-1").await;
        detected_incident(&db, "corr-2").await;
        as_operator_service(&db).await;
        let close = json!({"action": "close", "reason": "It's handled by hand"});
        let api = Api::on(&db, PERSON).await;

        let (status, answer) = api.intervene("corr-1", None, close.clone()).await;
        assert_eq!(status, 400, "{answer}");
        assert_eq!(stored(&db).await, "0 0");

        let (status, first) = api.intervene("corr-1", Some("key-1"), close.clone()).await;
        assert_eq!(status, 202, "{first}");
        assert_eq!(first["dispatch_status"], "applied");
        assert_eq!(first["durably_queued"], true);
        assert_eq!(first["idempotent_replay"], false);
        assert_eq!(stored(&db).await, "1 1");

        // Another process knows the request, and answers a repeat with the first receipt.
        let restarted = Api::on(&db, PERSON).await;
        let (status, again) = restarted.intervene("corr-1", Some("key-1"), close.clone()).await;
        assert_eq!(status, 202, "{again}");
        assert_eq!(again["idempotent_replay"], true);
        assert_eq!(
            (&again["request_id"], &again["accepted_at"]),
            (&first["request_id"], &first["accepted_at"])
        );
        let other = json!({"action": "guidance", "reason": "It's handled by hand"});
        assert_eq!(restarted.intervene("corr-1", Some("key-1"), other).await.0, 409);
        assert_eq!(restarted.intervene("corr-2", Some("key-1"), close.clone()).await.0, 409);
        let person_2 = Api::on(&db, "person-2").await;
        assert_eq!(person_2.intervene("corr-1", Some("key-1"), close).await.0, 409);
        assert_eq!(stored(&db).await, "1 1");

        let (status, incidents) = restarted.get("/incidents").await;
        assert_eq!(status, 200, "{incidents}");
        assert_eq!(state_of(&incidents, "corr-1"), "resolved");
        assert_eq!(state_of(&incidents, "corr-2"), "open");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_incident_list_applies_its_filters_and_credits_no_one_for_a_resolved_incident() {
    with_test_database(|db| async move {
        for id in ["corr-1", "corr-2", "corr-3"] {
            detected_incident(&db, id).await;
        }
        db.query(
            "UPDATE operator_incident_projection SET projected_state = 'mitigated', \
               projected_severity = 'low', search_document = 'disk 100% full', \
               history = '[{\"action_kind\": \"incident.opened\", \"created_at\": \"2026-12-01T00:00:00Z\"}, \
                 {\"action_kind\": \"incident.mitigated\", \"created_at\": \"2026-12-02T00:00:00Z\"}]' \
             WHERE correlation_id = 'corr-2'",
        )
        .await;
        let api = Api::on(&db, PERSON).await;
        let found = |list: &Value| -> Vec<String> {
            let items = list["items"].as_array().expect("items");
            let mut ids: Vec<String> =
                items.iter().map(|i| i["correlation_id"].as_str().expect("id").to_string()).collect();
            ids.sort();
            ids
        };
        for (query, expected) in [
            ("", vec!["corr-1", "corr-2", "corr-3"]),
            ("?q=corr-3", vec!["corr-3"]),
            ("?q=100%25%20full", vec!["corr-2"]),
            ("?q=%25", vec!["corr-2"]),
            ("?status=resolved", vec!["corr-2"]),
            ("?status=open&severity=HIGH", vec!["corr-1", "corr-3"]),
            ("?severity=low&vertical=sre", vec!["corr-2"]),
            ("?correlation_id=corr", vec![]),
            ("?q=%27%20OR%201%3D1%20--", vec![]),
        ] {
            let (status, list) = api.get(&format!("/incidents{query}")).await;
            assert_eq!(status, 200, "{query}: {list}");
            assert_eq!(found(&list), expected, "{query}");
        }

        let (_, list) = api.get("/incidents").await;
        let cohorts = &list["metrics"]["cohorts"];
        assert_eq!((&cohorts["agent_mitigated"], &cohorts["pending"]), (&json!(0), &json!(2)));
        assert_eq!(list["metrics"]["drilldown"]["integrity_excluded"], json!(["corr-2"]));
        let item = |id: &str| {
            let items = list["items"].as_array().expect("items");
            items.iter().find(|i| i["correlation_id"] == id).expect("incident").clone()
        };
        assert_eq!(item("corr-2")["opened_at"], "2026-12-01T00:00:00Z");
        assert_eq!(item("corr-2")["last_updated_at"], "2026-12-02T00:00:00Z");
        assert_eq!(item("corr-1")["opened_at"], "", "no time was recorded");

        let (_, first) = api.get("/incidents?limit=1").await;
        assert_eq!(found(&first).len(), 1);
        assert_eq!(first["metrics"]["matched_total"], 3);
        assert_eq!(first["metrics"]["truncated"], true);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn two_requests_with_one_key_at_the_same_time_are_stored_once() {
    with_test_database(|db| async move {
        detected_incident(&db, "corr-1").await;
        let api = Api::on(&db, PERSON).await;
        let body = json!({"action": "guidance", "reason": "watch the disk"});
        let send = || api.intervene("corr-1", Some("key-1"), body.clone());
        let answers = tokio::join!(send(), send(), send(), send());
        let answers = [answers.0, answers.1, answers.2, answers.3];
        assert!(answers.iter().all(|(status, _)| *status == 202), "{answers:?}");
        let replays = answers.iter().filter(|(_, body)| body["idempotent_replay"] == true);
        assert_eq!(replays.count(), 3, "{answers:?}");
        assert_eq!(stored(&db).await, "1 1");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn an_answer_never_claims_what_did_not_happen() {
    with_test_database(|db| async move {
        detected_incident(&db, "corr-1").await;
        let api = Api::on(&db, PERSON).await;
        let note = |action: &str| json!({"action": action, "reason": "please look at this"});

        let (status, answer) = api.intervene("corr-1", Some("a"), note("dev_exception")).await;
        assert_eq!(status, 202, "{answer}");
        assert_eq!(answer["dispatch_status"], "no_consumer");
        assert_eq!(answer["durably_queued"], false);
        let (status, answer) = api.intervene("corr-9", Some("b"), note("guidance")).await;
        assert_eq!((status, &answer["recorded"]), (404, &json!(false)), "{answer}");
        assert_eq!(api.intervene("corr-1", Some("c"), note("restart-everything")).await.0, 422);
        assert_eq!(stored(&db).await, "1 1");

        // An incident that a person opened by hand is an incident too.
        db.query("INSERT INTO state_kv (key, value) VALUES ('console_v1:operations:incident:INC-7', '{}')")
            .await;
        assert_eq!(api.intervene("INC-7", Some("d"), note("guidance")).await.0, 202);

        let without = Api::start(LiveInfraHandle::without_backends(), PERSON).await;
        let (status, answer) = without.intervene("corr-1", Some("e"), note("guidance")).await;
        assert_eq!((status, &answer["recorded"]), (503, &json!(false)), "{answer}");
        assert_eq!(answer["reason"], "intervention_store_unavailable");
        for path in ["/hil-queue", "/agents/activity", "/browser-evidence", "/incidents"] {
            let (status, answer) = without.get(path).await;
            assert_eq!((status, answer.get("items")), (503, None), "{path}: {answer}");
        }

        db.query("ALTER TABLE state_kv RENAME TO state_kv_gone").await;
        db.query("ALTER TABLE agent_event RENAME TO agent_event_gone").await;
        db.query("ALTER VIEW operator_browser_evidence_metadata RENAME TO metadata_gone").await;
        assert_eq!(api.intervene("corr-1", Some("f"), note("guidance")).await.0, 503);
        for path in ["/hil-queue", "/agents/activity", "/browser-evidence", "/kpi"] {
            assert_eq!(api.get(path).await.0, 503, "{path}");
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_requested_change_waits_for_another_person_and_then_reaches_the_agents() {
    with_test_database(|db| async move {
        let api = Api::on(&db, PERSON).await;
        let request = |resource: &str| {
            json!({
                "action": "hil_request", "reason": "The VM is down", "action_type": "ops.start-vm",
                "target_resource_ref": resource, "title": "Start the VM", "severity": "high",
                "stop_condition": "The VM fails its health check", "blast_radius": "One VM",
            })
        };
        // Nobody can start a disk, so nobody is asked to approve that.
        for (key, resource) in [("storage", VM.replace("virtualmachines", "disks")), ("no-path", String::from("vm-1"))] {
            let (status, answer) = api.intervene("corr-1", Some(key), request(&resource)).await;
            assert_eq!((status, &answer["reason"]), (400, &json!("action_not_executable")), "{answer}");
        }
        let own_vm = VM.replace("vm-1", "vm-own");
        let mut ids = Vec::new();
        for (key, resource) in [("own", own_vm.as_str()), ("other", VM)] {
            let (status, answer) = api.intervene("corr-1", Some(key), request(resource)).await;
            assert_eq!(status, 202, "{answer}");
            assert_eq!(answer["dispatch_status"], "awaiting_approval");
            ids.push(answer["approval_id"].as_str().expect("approval id").to_string());
        }
        let (_, again) = api.intervene("corr-1", Some("own"), request(&own_vm)).await;
        assert_eq!(again["approval_id"], ids[0].as_str());

        let (status, queue) = api.get("/hil-queue").await;
        assert_eq!(status, 200, "{queue}");
        assert_eq!(queue["total"], 2);
        let (_, found) = api.get("/hil-queue?q=vm-1").await;
        let item = &found["items"][0];
        assert_eq!((&found["total"], &item["approval_id"]), (&json!(1), &json!(ids[1])), "{found}");
        assert_eq!(item["submitter_oid"], PERSON);
        assert_eq!(item["target_resource_ref"], VM);
        assert_eq!(item["stop_condition"], "The VM fails its health check");
        assert!(item["ttl_expires_at"].as_str().is_some_and(|at| at.ends_with('Z')), "{item}");

        // The person who asked approves the first request, and another person the second.
        decide(&db, &ids[0], PERSON, "approve").await;
        decide(&db, &ids[1], "person-2", "approve").await;
        assert_eq!(api.get("/hil-queue").await.1["total"], 0, "Var reads both answers first");
        AgentRuntime::new(&db.dsn).expect("runtime").spawn();
        let noted = |id: &str| {
            format!("SELECT COALESCE(value->'approval_context'->>'note', '') FROM state_kv \
                     WHERE key = 'hil_park:{id}'")
        };
        // A severe change needs two people, and nobody approves what they asked for.
        let own = until(&db, &noted(&ids[0])).await;
        assert_eq!(own, "Another person than the one who asked must approve.");
        let one_of_two = until(&db, &noted(&ids[1])).await;
        assert_eq!(one_of_two, "1 of 2 people approved. Another person must approve.");
        assert_eq!(api.get("/hil-queue").await.1["total"], 2, "both wait for a person again");

        decide(&db, &ids[0], "person-2", "reject").await;
        decide(&db, &ids[1], "person-3", "approve").await;
        let decision = |resource: &str| {
            format!(
                "SELECT COALESCE((SELECT payload->>'decision' || ' ' || (payload->>'reason') \
                 FROM agent_event WHERE topic = 'object.approval' \
                 AND payload->>'resource_ref' = '{resource}' LIMIT 1), '')"
            )
        };
        assert_eq!(until(&db, &decision(&own_vm)).await, "rejected checked");
        assert_eq!(until(&db, &decision(VM)).await, "approved checked");

        let (status, activity) = api.get("/agents/activity?agent=var&correlation_id=corr-1").await;
        assert_eq!(status, 200, "{activity}");
        let items = activity["items"].as_array().expect("items");
        assert!(items.iter().any(|item| item["topic"] == "object.approval"), "{activity}");
        assert!(items.iter().all(|item| item["publisher"] == "Var"), "{activity}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_lists_show_real_rows_without_decided_requests_and_payloads() {
    with_test_database(|db| async move {
        db.query(
            "INSERT INTO state_kv (key, value) VALUES \
               ('hil_park:open', '{\"approval_id\": \"open\", \"status\": \"pending\"}'), \
               ('hil_park:bare', '{}'), \
               ('hil_park:late', '{\"status\": \"pending\", \
                  \"approval_context\": {\"expires_at\": \"2020-01-01T00:00:00Z\"}}'), \
               ('hil_park:closed', '{\"status\": \"rejected\"}'), \
               ('hil_park:decided', '{\"status\": \"pending\"}'), \
               ('console_v1:operations:hil_decision:decided', '{\"decision\": \"approve\"}')",
        )
        .await;
        db.query(
            "INSERT INTO agent_event (event_id, topic, publisher, correlation_id, idempotency_key, \
               ordering_key, payload) \
             SELECT gen_random_uuid(), 'object.verdict', CASE WHEN n % 2 = 0 THEN 'Forseti' ELSE 'Var' END, \
               'corr-' || n, 'key-' || n, 'corr-' || n, jsonb_build_object('state', 'judged', 'detail', 'do-not-show') \
             FROM generate_series(1, 6) n",
        )
        .await;
        as_operator_service(&db).await;
        let api = Api::on(&db, PERSON).await;

        let (status, queue) = api.get("/hil-queue?limit=1").await;
        assert_eq!(status, 200, "{queue}");
        assert_eq!((&queue["total"], queue["items"].as_array().map(Vec::len)), (&json!(2), Some(1)));
        assert_eq!(api.get("/kpi").await.1["hil_pending"], 2);

        let (status, activity) = api.get("/agents/activity?agent=forseti&limit=2").await;
        assert_eq!(status, 200, "{activity}");
        let items = activity["items"].as_array().expect("items");
        let shown: Vec<_> = items.iter().map(|item| &item["correlation_id"]).collect();
        assert_eq!(shown, ["corr-6", "corr-4"], "newest first, one agent, at most two");
        assert_eq!(items[0]["state"], "judged");
        assert!(!activity.to_string().contains("do-not-show"));

        // Nothing captures pages, so there is no list to show.
        let (status, evidence) = api.get("/browser-evidence").await;
        assert_eq!(status, 404, "{evidence}");
        assert_eq!(evidence["measurement_status"], "not-measured");
        let _ = PgWireClient::close_pooled(&db.cfg).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_rule_change_touches_one_rule_and_a_failed_save_is_no_success() {
    with_test_database(|db| async move {
        let rows = "INSERT INTO state_kv (key, value) VALUES \
            ('operator-state:governance:rule-activations', '{\"activations\": {\"rule-b\": \
              {\"rule_id\": \"rule-b\", \"enabled\": false, \"mode\": \"Disabled\", \
               \"severity\": \"low\", \"mandatory_active\": false, \"updated_at\": \"\", \
               \"updated_by\": \"x\", \"reason\": \"\"}}}'), \
            ('operator-state:governance:rule-activation:rule-a', '{\"enabled\": true}')";
        db.query(rows).await;
        let infra = LiveInfraHandle::from_dsn(&db.dsn).expect("infra");
        let api = Api::start_as(infra, PERSON, OperatorRole::Owner, "owner").await;
        let off = json!({"enabled": false, "severity": "medium", "reason": "It's noisy"}).to_string();
        let turn_off = || api.send(Method::PATCH, "/rules/rule-a/activation", None, off.clone());
        let shown = |answer: Value, rule: &str| answer["activations"][rule]["enabled"].clone();

        let (status, answer) = turn_off().await;
        assert_eq!((status, &answer["status"]), (200, &json!("applied")), "{answer}");
        let (_, list) = api.get("/rules/activations").await;
        assert_eq!(shown(list.clone(), "rule-a"), false, "the console's own row does not win");
        assert_eq!(shown(list, "rule-b"), false, "the other rule stays as it was");

        // The console changes the rule later. An old value in memory does not hide that.
        db.query("UPDATE state_kv SET value = value || '{\"enabled\": true, \"mode\": \"Shadow\"}', \
             updated_at = now() WHERE key LIKE '%:rule-activation:rule-a'")
            .await;
        assert_eq!(shown(api.get("/rules/activations").await.1, "rule-a"), true);

        db.query("ALTER TABLE state_kv ADD CONSTRAINT refuse \
             CHECK (key NOT LIKE '%:rule-activation:%') NOT VALID")
            .await;
        let (status, answer) = turn_off().await;
        assert_eq!(status, 503, "{answer}");
        assert_eq!(answer["error"]["code"], "rule_activation_not_saved");
        assert_eq!(shown(api.get("/rules/activations").await.1, "rule-a"), true);
    })
    .await;
}
