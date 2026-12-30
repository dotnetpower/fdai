// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL tests for risk acceptance by two people and for fixes a rescan verifies.
#![allow(clippy::expect_used)]

use super::*;
use crate::repos::test_graph::TestGraph;

const TABLES: &str = "\
    CREATE TABLE code_security_adjudication (adjudication_id text PRIMARY KEY, issue_id text NOT NULL, \
      repo_id text NOT NULL DEFAULT '', decision text NOT NULL, rationale text NOT NULL DEFAULT '', \
      actor_oid text NOT NULL, approver_oid text NOT NULL DEFAULT '', assignee text NOT NULL DEFAULT '', \
      expires_at timestamptz, requires_rescan_verification boolean NOT NULL DEFAULT FALSE, \
      audit_digest text NOT NULL DEFAULT '', created_at timestamptz NOT NULL DEFAULT clock_timestamp()); \
    CREATE TABLE code_security_scan_run (run_id text PRIMARY KEY, repo_id text NOT NULL, \
      issues_json jsonb NOT NULL DEFAULT '[]', started_at timestamptz NOT NULL DEFAULT now())";

fn risk_request(actor: &str) -> AdjudicateIssueRequest {
    AdjudicateIssueRequest {
        decision: "accepted_risk".into(),
        rationale: "blocked by the firewall".into(),
        actor_oid: Some(actor.into()),
        request_id: None,
        assignee: None,
        repo_id: Some("fdai".into()),
        expires_in_days: Some(30),
    }
}

async fn latest(graph: &TestGraph, issue: &str) -> (String, bool) {
    let rows = graph
        .db
        .query_single_readonly(&format!(
            "SELECT decision, {RISK_APPROVED_SQL} FROM code_security_adjudication a \
             WHERE issue_id = '{issue}' ORDER BY created_at DESC LIMIT 1"
        ))
        .await
        .expect("decision")
        .rows;
    (cell_str(&rows[0], 0), cell_str(&rows[0], 1) == "t")
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_risk_is_accepted_only_after_a_second_person_approves() {
    let graph = TestGraph::create("risk_two_people", &[], &[]).await;
    graph.run(TABLES).await;
    let db = graph.writable();
    let asked = record_adjudication(&db, "CS-1", &risk_request("ann")).await.expect("request");
    let request_id = asked["adjudication_id"].as_str().expect("id").to_string();
    let waiting = latest(&graph, "CS-1").await;
    let own = approve_accepted_risk(&db, "CS-1", &request_id, "Ann").await;
    let stale = approve_accepted_risk(&db, "CS-1", "adj-other", "bob").await;
    let approved = approve_accepted_risk(&db, "CS-1", &request_id, "bob").await;
    let after = latest(&graph, "CS-1").await;
    let again = approve_accepted_risk(&db, "CS-1", &request_id, "cho").await;

    let token = record_adjudication(&db, "CS-2", &risk_request("service:ops")).await.expect("token");
    let token_id = token["adjudication_id"].as_str().expect("id").to_string();
    let by_token = approve_accepted_risk(&db, "CS-2", &token_id, "bob").await;
    // An older version stored the name typed on the page as the approver.
    graph
        .run(
            "INSERT INTO code_security_adjudication \
               (adjudication_id, issue_id, decision, actor_oid, approver_oid, expires_at) \
             VALUES ('adj-old', 'CS-3', 'accepted_risk', 'ann', 'security-reviewer', now() + interval '9 days')",
        )
        .await;
    let typed = latest(&graph, "CS-3").await;
    graph.remove().await;

    assert_eq!(asked["awaiting_second_approver"], true);
    assert_eq!(waiting, (String::from("accepted_risk"), false));
    assert_eq!(own.expect_err("own request"), "approver_must_differ_from_actor");
    assert_eq!(stale.expect_err("other request"), "risk_acceptance_request_not_open");
    assert_eq!(approved.expect("approval")["approved_by"], "bob");
    assert_eq!(after, (String::from("accepted_risk"), true));
    assert_eq!(again.expect_err("already approved"), "risk_acceptance_request_not_open");
    assert_eq!(by_token.expect_err("token request"), "requester_must_be_signed_in_person");
    assert_eq!(typed, (String::from("accepted_risk"), false));
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_rescan_verifies_only_fixes_of_issues_the_same_scan_found_before() {
    let graph = TestGraph::create("rescan_verify", &[], &[]).await;
    graph
        .run(&format!(
            "{TABLES}; \
             INSERT INTO code_security_scan_run (run_id, repo_id, issues_json) VALUES \
               ('scan-fdai-1', 'fdai', '[{{\"issue_id\": \"SRC-1\"}}, {{\"issue_id\": \"SRC-2\"}}]'), \
               ('imgscan-fdai-1', 'fdai', '[{{\"issue_id\": \"IMG-1\"}}]'), \
               ('scan-fdai-2', 'fdai', '[{{\"issue_id\": \"SRC-2\"}}]'); \
             INSERT INTO code_security_adjudication (adjudication_id, issue_id, repo_id, decision, actor_oid) \
               SELECT 'adj-' || id, id, 'fdai', 'fix_claimed', 'ann' \
               FROM unnest(ARRAY['SRC-1', 'SRC-2', 'IMG-1', 'CI-1']) id"
        ))
        .await;
    let db = graph.writable();
    let current = BTreeSet::from([String::from("SRC-2")]);
    let promoted = promote_rescan_verified_claims(&db, "fdai", "scan-fdai-2", &current).await;
    let verified = graph
        .db
        .query_single_readonly(
            "SELECT string_agg(issue_id, ',') FROM code_security_adjudication WHERE decision = 'verified_fixed'",
        )
        .await
        .expect("verified")
        .rows;
    graph.remove().await;

    assert_eq!(promoted, 1);
    assert_eq!(cell_str(&verified[0], 0), "SRC-1");
}
