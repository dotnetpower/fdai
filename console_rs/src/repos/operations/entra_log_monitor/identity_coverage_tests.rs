// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the analysis of the Entra ID log screen over invented attacks and normal work.

use super::*;
use serde_json;

#[path = "../../../../../crates/core/fdai-domain-core/src/subscription_security_shield/identity_attack_scenarios.rs"]
mod scenarios;
use scenarios::{Event, Table, NOW_MS};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Graph,
    Workspace,
    Both,
}

fn screen(events: &[Event], from: Source) -> Value {
    let mut sorted: Vec<&Event> = events.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.at_ms));
    let graph = |audit: bool| -> Vec<Value> {
        let rows = sorted.iter().filter(|e| (e.table == Table::Audit) == audit);
        if from == Source::Workspace { Vec::new() } else { rows.map(|e| e.row.clone()).collect() }
    };
    let workspace = if from == Source::Graph {
        Vec::new()
    } else {
        // What the workspace answers: the columns of the query and nothing else.
        let query = workspace_query("7d");
        sorted.iter().map(|e| {
            let row = scenarios::to_log_analytics(e);
            Value::Object(row.as_object().unwrap().iter()
                .filter(|(k, _)| query.contains(&format!(" {k}=")) || *k == "TimeGenerated")
                .map(|(k, v)| (k.clone(), if v.is_null() { json!("") } else { v.clone() })).collect())
        }).collect()
    };
    let now_ms = events.iter().map(|e| e.at_ms).max().unwrap_or(NOW_MS) + 60_000;
    let meta = AnalysisEnvelopeMeta {
        window: "7d", measurement_state: "measured", reason: "ok", signins_status: "measured",
        audits_status: "measured", la_status: "measured", now_ms,
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, b"unit-test-ephemeral-salt-2026");
    let identity = IdentityContext::from_graph(
        &[
            json!({"id": "office", "isTrusted": true, "ipRanges": [{"cidrAddress": "192.0.2.0/26"}]}),
            json!({"id": "bad", "ipRanges": [{"cidrAddress": "203.0.113.66/32"}]}),
        ],
        &[json!({"state": "enabled", "grantControls": {"builtInControls": ["block"]}, "conditions": {
            "users": {"includeUsers": ["All"]}, "applications": {"includeApplications": ["All"]}, "locations": {"includeLocations": ["bad"]}}})],
    );
    analyze_entra_payloads(&graph(false), &graph(true), &workspace, &meta, &key, &identity)
}

fn kinds(snap: &Value) -> BTreeSet<String> {
    snap["recent_signals"].as_array().into_iter().flatten()
        .map(|s| format!("{}:{}", s["category"].as_str().unwrap_or(""), s["severity"].as_str().unwrap_or(""))).collect()
}

/// What each step has to be called on the screen.
const EXPECTED: [(&str, &str); 46] = [
    ("01", "script_ua_anomaly:high"), ("02", "cross_tenant_ropc_bypass:critical"), ("03", "account_cluster:high"),
    ("04", "proxy_pool_takeover:critical"), ("05", "sensitive_token:high"), ("06", "sp_secret_replay:critical"),
    ("07", "sp_new_source:high"), ("08", "sp_secret_replay:critical"), ("09", "password_spray:critical"),
    ("10", "lockout_dos:high"), ("11", "password_spray:high"), ("12", "attacker_address_return:high"),
    ("13", "blocked_address_signin:critical"), ("14", "privileged_role_change:critical"), ("15", "mass_user_delete:critical"),
    ("16", "admin_off_network:high"), ("17", "mass_app_mutation:high"), ("17b", "mass_account_enable:high"),
    ("17c", "mfa_removal_burst:critical"), ("18", "risk_dismissal_burst:critical"), ("18b", "early_risk_dismissal:high"),
    ("19", "contained_account_enabled:critical"), ("20", "return_after_response:critical"), ("21", "ca_policy_change:critical"),
    ("22", "legacy_auth:high"), ("23", "impossible_travel:critical"), ("24", "mfa_bypass_suspect:critical"),
    ("25", "device_code_flow:high"), ("26", "high_risk_signin:critical"), ("27", "legacy_auth:high"),
    ("28", "app_credential_change:high"), ("28b", "short_lived_secret:critical"), ("29", "consent_grant_change:high"),
    ("30", "owner_then_secret:high"), ("31", "ca_policy_change:critical"), ("32", "persistence_after_signin:critical"),
    ("33", "account_compromised_confirmed:critical"), ("N1", "persistence_after_signin:critical"),
    ("N2", "persistence_after_signin:critical"), ("N3", "persistence_after_signin:critical"),
    ("N4", "persistence_after_signin:critical"), ("N5", "persistence_after_signin:critical"),
    ("N6", "domain_federation_change:critical"), ("N7", "auth_policy_change:high"),
    ("N8", "persistence_after_signin:critical"), ("N9", "return_after_response:critical"),
];

const SOURCES: [Source; 3] = [Source::Graph, Source::Workspace, Source::Both];

/// Nothing on the screen may name a person, an address or an application.
fn assert_no_names(id: &str, events: &[Event], snap: &Value) {
    let text = snap.to_string();
    for e in events {
        // An application that makes changes is named only inside the record of the change.
        let app = e.row.pointer("/initiatedBy/app/displayName").and_then(Value::as_str).unwrap_or("").trim();
        assert!(app.is_empty() || !text.contains(app), "{id}: the application that made a change is on the screen");
        for k in ["userPrincipalName", "ipAddress", "appDisplayName", "servicePrincipalName"] {
            let name = e.row.get(k).and_then(Value::as_str).unwrap_or("").trim();
            assert!(name.is_empty() || !text.contains(&format!("{name} ")) && !text.contains(&format!("`{name}`")) && !(name.contains('@') && text.contains(name)), "{id}: `{k}` is on the screen: {}", text.match_indices(name).map(|(i, _)| text[..i + name.len()].chars().rev().take(160).collect::<Vec<_>>().into_iter().rev().collect::<String>()).next().unwrap_or_default());
        }
    }
}

#[test]
fn every_kind_of_step_is_named_on_the_screen() {
    let all: Vec<_> = scenarios::attacks().into_iter().chain(scenarios::neighbouring_steps()).collect();
    assert_eq!(all.len(), EXPECTED.len());
    for s in all {
        let short = s.id.split(' ').next().unwrap();
        let (_, want) = EXPECTED.iter().find(|(id, _)| *id == short).unwrap();
        for from in SOURCES {
            let snap = screen(&s.events, from);
            assert!(kinds(&snap).contains(*want), "{} {from:?}: {want} missing in {:?}", s.id, kinds(&snap));
            assert_no_names(s.id, &s.events, &snap);
        }
    }
}

#[test]
fn normal_work_is_at_most_something_to_confirm() {
    for s in scenarios::normal_work() {
        for from in SOURCES {
            let snap = screen(&s.events, from);
            let loud: Vec<_> = kinds(&snap).into_iter().filter(|k| k.ends_with(":critical") || k.ends_with(":high")).collect();
            assert!(loud.is_empty(), "{} {from:?}: {loud:?}", s.id);
            assert_no_names(s.id, &s.events, &snap);
        }
    }
}

#[test]
fn a_whole_attack_is_one_story_told_in_order() {
    let events = scenarios::whole_attack();
    for from in SOURCES {
        let snap = screen(&events, from);
        assert_no_names("whole attack", &events, &snap);
        let stories: Vec<&Value> = snap["recent_signals"].as_array().unwrap().iter().filter(|s| s["category"] == "account_attack").collect();
        assert_eq!(stories.len(), 1, "{from:?}");
        let ko = stories[0]["summary_ko"].as_str().unwrap();
        let at: Vec<usize> = ["잘못된 암호를 넣은 계정 수", "MFA나 정책이 막음", "MFA 없이 암호만으로 로그인", "앱에 비밀값 추가",
            "앱이 처음 보는 주소에서 로그인", "관리자 역할 부여", "사용자 위험 표시 해제", "계정이나 앱 삭제"]
            .iter().map(|w| ko.find(w).unwrap_or_else(|| panic!("{from:?}: `{w}` missing in {ko}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{from:?}: {ko}");
    }
}

#[test]
fn records_that_come_twice_count_once() {
    let events = scenarios::whole_attack();
    let count = |from| screen(&events, from)["summary"]["signins_evaluated"].as_u64().unwrap();
    assert_eq!(count(Source::Graph), count(Source::Both));
}

#[test]
fn the_workspace_query_brings_every_table_into_the_same_shape() {
    let q = workspace_query("7d").replace("'Mozilla/5.0 ('", "''");
    for table in ["SigninLogs", "AADNonInteractiveUserSignInLogs", "AADServicePrincipalSignInLogs", "AADManagedIdentitySignInLogs", "AuditLogs"] {
        assert!(q.contains(&format!("({table} | where")) && q.contains(&format!("Type='{table}'")));
    }
    assert_eq!(q.matches('(').count(), q.matches(')').count());
    assert_eq!(q.matches("extend Unusual").count(), q.matches("project-away Unusual").count());
}
