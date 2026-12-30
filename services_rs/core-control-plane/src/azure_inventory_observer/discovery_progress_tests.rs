// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::super::cycle_lock::pg_tests::with_temp_database;
use super::super::tests::{loopback_observer, mock_arm, TestResult};
use super::*;
use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;

const SUB_A: &str = "00000000-0000-0000-0000-00000000000a";
const SUB_B: &str = "00000000-0000-0000-0000-00000000000b";
const SUB_C: &str = "00000000-0000-0000-0000-00000000000c";

fn named(id: &str, name: &str) -> Value {
    json!({ "subscriptionId": id, "name": name })
}

fn counted(id: &str, group: &str, found: usize) -> Value {
    json!({ "subscriptionId": id, "resourceGroup": group, "found": found })
}

fn resource(id: &str, group: &str, kind: &str, name: &str) -> Value {
    json!({
        "id": format!("/subscriptions/{id}/resourceGroups/{group}/providers/{kind}/{name}"),
        "type": kind, "name": name, "location": "example-region",
    })
}

fn vm(name: &str) -> Value {
    resource(SUB_A, "rg-app", "Microsoft.Compute/virtualMachines", name)
}

fn denied() -> ObserverFailure {
    ObserverFailure::classify("ARM HTTP 403 Forbidden: AuthorizationFailed")
}

/// A discovery that knows subscriptions A (3 resources) and B (1), and that C needs permission.
fn prepared() -> DiscoveryProgress {
    let progress = DiscoveryProgress::default();
    progress.expect_rule_check();
    progress.begin(true);
    progress.prepared(
        &[SUB_A.into(), SUB_B.into()],
        &[named(SUB_A, "example-a"), named(SUB_B, SUB_B)],
        &[named(SUB_C, "example-c")],
        Some(&[counted(SUB_A, "rg-app", 2), counted(SUB_A, "rg-data", 1), counted(SUB_B, "rg-b", 1)]),
        &BTreeMap::new(),
    );
    progress
}

fn read_all(progress: &DiscoveryProgress) {
    progress.subscription_started(SUB_A);
    progress.resources_found(SUB_A, &[vm("vm-1"), vm("vm-2")]);
    progress.subscription_ended(SUB_A, None);
    progress.subscription_started(SUB_B);
    progress.subscription_ended(SUB_B, None);
    progress.lane_finished(SyncLane::ArmFast);
}

#[test]
fn an_installation_that_finished_a_scan_shows_nothing() {
    let progress = DiscoveryProgress::default();
    assert_eq!(progress.board(), json!({ "state": "unknown" }));
    progress.begin(false);
    progress.begin(true);
    progress.lane_finished(SyncLane::ArmFast);
    assert_eq!(progress.board(), json!({ "state": "none" }));
    assert!(progress.detail(SUB_A, None, 0).is_none());
}

#[test]
fn names_sizes_and_missing_permission_are_known_before_the_listing() {
    let board = prepared().board();
    assert_eq!((&board["state"], &board["stage"]), (&json!("running"), &json!("resources")));
    assert_eq!(board["expected"], 4);
    let subs = &board["subscriptions"];
    assert_eq!((&subs[0]["name"], &subs[0]["expected"]), (&json!("example-a"), &json!(3)));
    // An ID in place of a name is not a name.
    assert_eq!((&subs[1]["name"], &subs[1]["status"]), (&Value::Null, &json!("waiting")));
    assert_eq!((&subs[2]["name"], &subs[2]["status"]), (&json!("example-c"), &json!("denied")));
}

#[test]
fn sizes_stay_unknown_when_azure_gave_no_count() {
    let progress = DiscoveryProgress::default();
    progress.begin(true);
    progress.prepared(&[SUB_A.into()], &[], &[], None, &BTreeMap::new());
    progress.subscription_started(SUB_A);
    progress.resources_found(SUB_A, &[vm("vm-1")]);
    let board = progress.board();
    assert_eq!((&board["expected"], &board["subscriptions"][0]["expected"]), (&Value::Null, &Value::Null));
    assert_eq!(board["subscriptions"][0]["found"], 1);
}

#[test]
fn a_scan_limited_to_groups_expects_only_those_groups() {
    let progress = DiscoveryProgress::default();
    progress.begin(true);
    progress.prepared(
        &[SUB_A.into()],
        &[],
        &[],
        Some(&[counted(SUB_A, "RG-App", 2), counted(SUB_A, "rg-other", 9)]),
        &BTreeMap::from([(SUB_A.to_string(), vec![String::from("rg-app")])]),
    );
    assert_eq!(progress.board()["expected"], 2);
}

#[test]
fn resources_appear_page_by_page_with_group_type_and_category() {
    let progress = prepared();
    progress.subscription_started(SUB_A);
    progress.groups_found(SUB_A, &[json!({ "name": "RG-App" })]);
    progress.resources_found(SUB_A, &[vm("vm-1")]);
    let first = progress.detail(SUB_A, None, 0).expect("detail");
    assert_eq!(first["items"], json!([[0, 0, "compute.vm", "vm-1", "example-region"]]));
    assert_eq!(first["groups"][0], json!({ "name": "RG-App", "found": 1, "expected": 2 }));

    progress.resources_found(
        SUB_A,
        &[resource(SUB_A, "rg-data", "Microsoft.Storage/storageAccounts", "st1")],
    );
    let next = progress.detail(SUB_A, Some(0), 1).expect("detail");
    assert_eq!((&next["after"], &next["items"][0][3]), (&json!(1), &json!("st1")));
    let sub = &progress.board()["subscriptions"][0];
    assert_eq!((&sub["status"], &sub["categories"]), (&json!("scanning"), &json!([1, 0, 1, 0, 0])));
}

#[test]
fn a_repeated_reading_does_not_count_twice_and_a_finished_one_is_kept() {
    let progress = prepared();
    progress.subscription_started(SUB_A);
    progress.resources_found(SUB_A, &[vm("vm-1"), vm("vm-2")]);
    progress.subscription_started(SUB_A);
    progress.resources_found(SUB_A, &[vm("vm-1")]);
    // A reader that holds two resources of the first reading starts again.
    let detail = progress.detail(SUB_A, Some(0), 2).expect("detail");
    assert_eq!((&detail["reading"], &detail["after"], &detail["found"]), (&json!(1), &json!(0), &json!(1)));

    progress.subscription_ended(SUB_A, None);
    progress.subscription_started(SUB_A);
    progress.resources_found(SUB_A, &[vm("vm-9")]);
    let sub = &progress.board()["subscriptions"][0];
    // The listing replaces the size that Resource Graph gave before.
    assert_eq!((&sub["found"], &sub["expected"]), (&json!(1), &json!(1)));
}

#[test]
fn a_subscription_without_permission_joins_once_it_can_be_read() {
    let progress = prepared();
    progress.subscription_started(SUB_C);
    progress.subscription_ended(SUB_C, Some(denied()));
    let sub = progress.board()["subscriptions"][2].clone();
    assert_eq!((&sub["status"], &sub["reason"]), (&json!("denied"), &json!("arm_forbidden")));

    progress.subscription_started(SUB_C);
    assert_eq!(progress.board()["subscriptions"][2]["status"], "denied");
    progress.resources_found(SUB_C, &[resource(SUB_C, "rg", "Microsoft.Network/virtualNetworks", "v")]);
    progress.subscription_ended(SUB_C, None);
    let sub = progress.board()["subscriptions"][2].clone();
    assert_eq!((&sub["status"], &sub["found"], &sub["reason"]), (&json!("done"), &json!(1), &Value::Null));
}

#[test]
fn the_share_only_grows_until_the_rule_check_ends_the_discovery() {
    let progress = prepared();
    let mut last = 0.0;
    let mut grows = |progress: &DiscoveryProgress, stage: &str| {
        let board = progress.board();
        assert_eq!(board["stage"], stage);
        assert!(board["stage_share"].as_f64().is_some_and(|share| (0.0..=1.0).contains(&share)));
        let share = board["share"].as_f64().expect("share");
        assert!(share >= last && share <= 1.0, "{stage}: {last} -> {share}");
        last = share;
    };
    grows(&progress, "resources");
    assert!(!progress.rule_check_due() && !progress.rule_check_started(), "no relations yet");
    read_all(&progress);
    grows(&progress, "relations");
    for step in RelationStep::ALL {
        progress.relation_step(step);
        progress.relation_rows_read(1, Some(4));
        grows(&progress, "relations");
    }
    let scope = scope_prefix_for_subscription(SUB_A);
    let link = ProjectedLink {
        from_id: scope.clone(),
        from_type: String::from("subscription"),
        link_type: String::from("contains"),
        to_id: format!("{scope}/resource-group/rg-app"),
        to_type: String::from("resource-group"),
    };
    progress.relations_found([&link].into_iter());
    progress.lane_finished(SyncLane::ArgDeep);
    grows(&progress, "rules");
    assert_eq!(progress.board()["relations"]["found"], 1);
    assert_eq!(progress.detail(SUB_A, None, 0).expect("detail")["links"], json!({ "contains": 1 }));

    assert!(progress.rule_check_due());
    assert!(progress.rule_check_started());
    assert!(!progress.rule_check_due(), "one check is enough");
    progress.rule_check_ended(Some(3));
    grows(&progress, "done");
    let board = progress.board();
    assert_eq!((&board["state"], &board["share"]), (&json!("complete"), &json!(1.0)));
    assert_eq!(board["rules"], json!({ "state": "done", "resources_checked": 3 }));
}

#[test]
fn a_failure_is_shown_until_the_same_part_succeeds() {
    let progress = DiscoveryProgress::default();
    progress.begin(true);
    let nothing = ObserverFailure::classify("no enabled Azure subscriptions discovered");
    progress.lane_failed(SyncLane::ArmFast, nothing);
    let board = progress.board();
    assert_eq!((&board["stage"], &board["problem"]), (&json!("checking"), &json!("arm_no_subscriptions")));
    assert!(progress.needs_preparation());

    let progress = prepared();
    read_all(&progress);
    progress.lane_failed(SyncLane::ArgDeep, denied());
    assert_eq!(progress.board()["problem"], "arm_forbidden");
    // The next listing works, but the relations are still missing.
    progress.lane_finished(SyncLane::ArmFast);
    assert_eq!(progress.board()["problem"], "arm_forbidden");
    progress.relation_step(RelationStep::Groups);
    assert_eq!(progress.board()["problem"], Value::Null);
}

#[test]
fn a_missing_or_late_rule_check_does_not_hold_the_result_back() {
    let progress = DiscoveryProgress::default();
    progress.begin(true);
    progress.prepared(&[SUB_A.into()], &[], &[], None, &BTreeMap::new());
    read_all(&progress);
    progress.lane_finished(SyncLane::ArgDeep);
    let board = progress.board();
    assert_eq!((&board["state"], &board["rules"]["state"]), (&json!("complete"), &json!("off")));

    let progress = prepared();
    read_all(&progress);
    progress.lane_finished(SyncLane::ArgDeep);
    progress.update(|run, now_ms| run.stage_started_ms = now_ms - RULE_CHECK_WAIT_MS - 1);
    let board = progress.board();
    assert_eq!((&board["state"], &board["rules"]["state"]), (&json!("complete"), &json!("waiting")));

    progress.update(|run, now_ms| run.finished_ms = Some(now_ms - KEEP_FINISHED_MS));
    assert_eq!(progress.board(), json!({ "state": "none" }));
}

/// Azure with one readable subscription. The names, sizes and relations come from other APIs.
async fn azure() -> TestResult<String> {
    mock_arm(|path| {
        let path = path.to_ascii_lowercase();
        let group = "/subscriptions/sub-test/resourceGroups/rg-app";
        let account = json!({
            "id": format!("{group}/providers/Microsoft.Storage/storageAccounts/st1"), "name": "st1",
            "type": "microsoft.storage/storageaccounts", "location": "example-region",
            "subscriptionId": "sub-test", "resourceGroup": "rg-app",
        });
        let body = if path.contains("resourcegraph") {
            json!({ "data": [], "totalRecords": 0, "resultTruncated": "false" })
        } else if path.ends_with("/resources") {
            json!({ "value": [account] })
        } else {
            json!({ "value": [] })
        };
        (200, body.to_string())
    })
    .await
}

#[tokio::test]
async fn a_database_that_does_not_answer_leaves_the_question_open() -> TestResult {
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await?.local_addr()?;
    let dsn = format!("postgres://test@{closed}/test?sslmode=disable");
    let observer = loopback_observer(azure().await?, dsn).await?;
    observer.decide_first_discovery().await;
    assert!(observer.discovery.is_undecided());
    assert_eq!(observer.discovery_progress().board(), json!({ "state": "unknown" }));
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn only_the_first_discovery_of_an_installation_is_shown() {
    with_temp_database(|db| async move {
        let arm = azure().await?;
        synchronize(&resolve_repo_root(), &db.config, false).await?;
        let first = db.observer(&arm).await;
        first.run_fast_sync_once().await?;
        let board = first.discovery_progress().board();
        assert_eq!((&board["stage"], &board["problem"]), (&json!("relations"), &Value::Null));
        assert_eq!(board["subscriptions"][0]["found"], 1);

        // A process that starts again before the deep scan still shows the first discovery.
        let restarted = db.observer(&arm).await;
        restarted.run_fast_sync_once().await?;
        assert_eq!(restarted.discovery_progress().board()["stage"], "relations");
        restarted.run_sync_once().await?;
        assert_eq!(restarted.discovery_progress().board()["state"], "complete");

        let later = db.observer(&arm).await;
        later.run_fast_sync_once().await?;
        assert_eq!(later.discovery_progress().board(), json!({ "state": "none" }));
        Ok(())
    })
    .await;
}
