// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::repos::test_graph::TestGraph;

const KIM: &str = "11111111-2222-3333-4444-555555555555";
const LEE: &str = "lee@example.com";
const TABLES: &str = "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now()); \
    CREATE TABLE audit_log (seq bigserial PRIMARY KEY, actor text, action_kind text, entry jsonb, created_at timestamptz NOT NULL DEFAULT now()); \
    CREATE TABLE code_security_adjudication (adjudication_id text, actor_oid text, decision text, issue_id text, rationale text, created_at timestamptz DEFAULT now()); \
    CREATE TABLE code_security_remediation_pack (pack_id text, actor_oid text, group_id text, created_at timestamptz DEFAULT now()); \
    CREATE TABLE code_security_scan_run (run_id text, actor_oid text, repo_id text, trigger_kind text, started_at timestamptz DEFAULT now())";

async fn put(graph: &TestGraph, key: &str, value: Value) {
    graph.run(&format!("INSERT INTO state_kv (key, value) VALUES ({}, {}::jsonb)", pg_quote_literal(key), pg_quote_literal(&value.to_string()))).await;
}

/// The record that the Console keeps with each change, `ago` seconds old.
async fn noted(graph: &TestGraph, kind: &str, once: &str, about: &str, actor: &str, ago: i64) {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - ago;
    put(graph, &format!("console-audit:{kind}:{once}"), json!({"key": about, "actor": actor, "action_kind": kind, "idempotency_key": once, "recorded_epoch_s": at})).await;
}

fn asked(q: &str) -> Asked {
    Asked { q: q.to_string(), limit: 50, ..Asked::default() }
}

fn titles(read: &Value) -> Vec<String> {
    read["rows"].as_array().unwrap().iter().map(|row| row["title"]["ko"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_cursor_is_only_a_time_and_a_hash() {
    let id = "0123456789abcdef0123456789abcdef";
    assert_eq!(parse_cursor(&format!("12~{id}")), Some((12, id.to_string())));
    for bad in ["", "12", "x~0123456789abcdef0123456789abcdef", "12~short", "12~0123456789abcdef0123456789abcde'"] {
        assert_eq!(parse_cursor(bad), None, "{bad}");
    }
}

/// Run it with `scripts/automation/with-local-test-database.sh`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a disposable PostgreSQL server"]
async fn every_act_of_a_person_is_listed_once_in_plain_words_and_without_a_secret() {
    let graph = TestGraph::create("person_actions", &[], &[]).await;
    graph.run(TABLES).await;
    let db = graph.writable();

    // Three alerts in one go, and one of an hour before.
    for (n, ago) in [(1, 30), (2, 20), (3, 10), (4, 3600)] {
        put(&graph, &format!("runtime:operational-alert:a{n}"), json!({"vector": format!("CPU alert {n}"), "category": if n == 2 { "backup_job_failure" } else { "" }, "resource": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm1"})).await;
        noted(&graph, "operations.alert.acknowledge", &format!("ack{n}"), &format!("runtime:operational-alert:a{n}"), KIM, ago).await;
    }
    // A secret setting. Only its name may show, and one act of the integration screen leaves two records.
    put(&graph, "settings:env:FDAI_SLACK_OPS_WEBHOOK_URL", json!({"value": "top-secret-value"})).await;
    noted(&graph, "settings.integrations.webhooks.upsert", "hook1", "settings:integrations:webhooks:v1", LEE, 300).await;
    noted(&graph, "settings.environment.set", "hook1:FDAI_SLACK_OPS_WEBHOOK_URL", "settings:env:FDAI_SLACK_OPS_WEBHOOK_URL", LEE, 300).await;
    // FDAI itself, the chat and a view are not acts of a person.
    noted(&graph, "operations.alert.resolve", "auto", "runtime:operational-alert:a1", "fdai-core", 5).await;
    noted(&graph, "chat_session", "c", "chat:1", KIM, 5).await;
    noted(&graph, "resources_view_choice", "v", "view", KIM, 5).await;
    // An approval has a record here and an entry in the audit log.
    put(&graph, "console_v1:operations:hil_decision:h1", json!({"decision": "approve", "approval_id": "h1", "reason": "password=Sup3rS3cretValue!"})).await;
    put(&graph, "hil_park:h1", json!({"action_type": "remediate.enable-https", "action": {"target_resource_ref": "/subscriptions/s/x/st1"}})).await;
    noted(&graph, "operations.hil.decision", "console_v1:operations:hil_decision:h1", "console_v1:operations:hil_decision:h1", LEE, 200).await;
    graph.run(&format!(
        "INSERT INTO audit_log (actor, action_kind, entry) VALUES \
         ('Var', 'hil.approved', '{{\"approver\": \"{LEE}\", \"approval_id\": \"h1\"}}'), \
         ('Var', 'hil.approved', '{{\"approver\": \"{LEE}\", \"approval_id\": \"h2\", \"action_type\": \"remediate.enable-https\"}}'), \
         ('{LEE}', 'governance.changes_stopped', '{{\"scope\": \"all\", \"reason\": \"maintenance\"}}'), \
         ('Thor', 'executor.applied', '{{}}')"
    )).await;
    // A setting change with a copy in the audit log is read there, and one without a copy is read here.
    let change = |name: &str| json!({"kind": "ai_model", "name": name, "actor_id": KIM, "actor_name": "김운영", "at_ms": 1_767_000_000_000_i64, "registered": true});
    let mut copied = change("model-a");
    copied["audit_seq"] = json!(9);
    put(&graph, &format!("{MONITORING_CHANGE_KEY_PREFIX}1"), copied).await;
    put(&graph, &format!("{MONITORING_CHANGE_KEY_PREFIX}2"), change("model-b")).await;
    graph.run(&format!("INSERT INTO audit_log (actor, action_kind, entry) VALUES ('{KIM}', 'governance.monitoring_setting_changed', {}::jsonb)", pg_quote_literal(&change("model-a").to_string()))).await;
    graph.run(&format!("INSERT INTO code_security_scan_run VALUES ('r1', '{KIM}', 'repo', 'manual'), ('r2', 'scheduler', 'repo', 'schedule')")).await;

    let all = fetch_person_actions(&db, &asked("")).await.unwrap();
    // 4 alerts, the channel, two approvals, the stop, two settings, the scan.
    assert_eq!(all["total"], 11, "{all:#}");
    assert_eq!(all["areas"], json!({"alerts": 4, "settings": 3, "approvals": 2, "agents": 1, "security": 1}));
    let rows = all["rows"].as_array().unwrap();
    let ack: Vec<&Value> = rows.iter().filter(|r| r["kind"] == "operations.alert.acknowledge").collect();
    assert_eq!(ack.iter().map(|r| r["count"].as_i64().unwrap()).collect::<Vec<_>>(), [3, 1], "one go is one row");
    assert_eq!(ack[0]["acts"][0]["what"]["ko"], "CPU alert 3");
    assert_eq!(ack[0]["acts"][1]["what"], json!({"ko": "백업 작업 실패", "en": "Backup job failure"}));
    let text = all.to_string();
    assert!(!text.contains("top-secret-value") && !text.contains("Sup3rS3cretValue"), "{text}");
    let approved = rows.iter().find(|r| r["kind"] == "operations.hil.decision").unwrap();
    assert_eq!((approved["title"]["ko"].as_str(), approved["is_chained"].as_bool(), approved["acts"][0]["reason_hidden"].as_bool()), (Some("조치 승인"), Some(false), Some(true)));
    let stopped = rows.iter().find(|r| r["kind"] == "governance.changes_stopped").unwrap();
    assert_eq!((stopped["is_chained"].as_bool(), stopped["acts"][0]["seq"].as_i64()), (Some(true), Some(3)));
    assert_eq!(all["people"].as_array().unwrap().len(), 2);

    // By the words of the label, by a target, by an account behind a name, by area and by person.
    assert_eq!(titles(&fetch_person_actions(&db, &asked("알림 확인")).await.unwrap()).len(), 2);
    assert_eq!(fetch_person_actions(&db, &asked("cpu alert 4")).await.unwrap()["total"], 1);
    assert_eq!(fetch_person_actions(&db, &asked("백업 작업")).await.unwrap()["total"], 1, "the name of the alert, not its code");
    let two = Asked { person: format!("{KIM},{LEE}"), ..asked("") };
    assert_eq!(fetch_person_actions(&db, &two).await.unwrap()["total"], 11);
    let by_name = Asked { accounts: vec![LEE.to_string()], ..asked("이관리") };
    assert_eq!(fetch_person_actions(&db, &by_name).await.unwrap()["total"], 4);
    assert_eq!(fetch_person_actions(&db, &asked("김운영")).await.unwrap()["total"], 2);
    let mine = Asked { area: String::from("settings"), person: KIM.to_uppercase(), ..asked("") };
    assert_eq!(fetch_person_actions(&db, &mine).await.unwrap()["total"], 2);
    let today = Asked { hours: Some(24), ..asked("") };
    assert_eq!(fetch_person_actions(&db, &today).await.unwrap()["total"], 11);

    // Page by page nothing is lost and nothing comes twice, and the export has one row for each act.
    for (each, wanted) in [(false, rows.len()), (true, 11)] {
        let (mut seen, mut before) = (Vec::new(), None);
        loop {
            let page = fetch_person_actions(&db, &Asked { limit: 2, before, each, ..asked("") }).await.unwrap();
            seen.extend(page["rows"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()));
            let Some(next) = page["next"].as_str() else { break };
            before = parse_cursor(next);
        }
        let count = seen.len();
        seen.sort();
        seen.dedup();
        assert_eq!((count, seen.len()), (wanted, wanted), "each: {each}");
    }

    // A second change under the same key keeps the first record, and a repeat at once is one act.
    let body = "{\"a\": 1}";
    db.execute_audited_kv_mutation("operator-state:x", body, KIM, "settings.general.patch", "same").await.unwrap();
    db.execute_audited_kv_mutation("operator-state:x", body, KIM, "settings.general.patch", "same").await.unwrap();
    let general = |read: Value| read["areas"]["settings"].as_i64();
    assert_eq!(general(fetch_person_actions(&db, &asked("일반 설정")).await.unwrap()), Some(1));
    graph.run("UPDATE state_kv SET value = value || jsonb_build_object('recorded_epoch_s', (value->>'recorded_epoch_s')::bigint - 600) WHERE key = 'console-audit:settings.general.patch:same'").await;
    db.execute_audited_kv_mutation("operator-state:x", body, LEE, "settings.general.patch", "same").await.unwrap();
    let both = fetch_person_actions(&db, &asked("일반 설정")).await.unwrap();
    assert_eq!((general(both.clone()), both["people"].as_array().unwrap().len()), (Some(2), 2));

    db.note_person_action(LEE, "agents.events_redriven", "").await;
    db.note_person_action(LEE, "agents.events_redriven", "").await;
    assert_eq!(fetch_person_actions(&db, &asked("실패한 작업")).await.unwrap()["total"], 2);
    graph.remove().await;
}
