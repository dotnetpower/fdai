// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests for the resource that the ontology opens with.
#![allow(clippy::expect_used, clippy::panic)]

use super::exemptions_and_gates_p1::fetch_arch_direct_links;
use super::ontology_graph::ontology_hubs_sql;
use super::*;
use crate::repos::test_graph::TestGraph;

const RESOURCES: &[&str] = &[
    "role1 authorization.role-definition",
    "ra1 authorization.role-assignment",
    "app1 compute.container-app",
    "app2 compute.container-app",
    "acr container-registry",
    "rg resource-group",
    "change1 arm.resourcechange.update",
];

const LINKS: &[&str] = &[
    "ra1 authorization_targets role1",
    "app1 authorization_targets role1",
    "app2 authorization_targets role1",
    "app2 depends_on acr",
    "rg contains app2",
    // Changes describe what happened, not what app1 depends on.
    "change1 change_targets_resource app1",
    "change1 affects_scope app1",
    "acr cost_observation_targets_resource app1",
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_ontology_opens_with_a_connected_workload_and_never_with_a_role() {
    let graph = TestGraph::create("start", RESOURCES, LINKS).await;
    let root = graph.db.query_single_readonly(&ontology_hubs_sql(1, 1, true)).await;
    let hubs = graph.db.query_single_readonly(&ontology_hubs_sql(10, 8, false)).await;
    let direct = fetch_arch_direct_links(&graph.db, &["scope-1/app2".to_string()]).await;
    graph.remove().await;

    assert_eq!(cell_str(&root.expect("root").rows[0], 0), "scope-1/app2");
    let hubs = hubs.expect("hubs");
    let names: Vec<String> = hubs.rows.iter().map(|r| cell_str(r, 1)).collect();
    assert!(!names.iter().any(|n| n == "role1" || n == "ra1"), "{names:?}");
    assert_eq!(names.last().map(String::as_str), Some("rg"), "groups come last: {names:?}");
    let app1 = hubs.rows.iter().find(|r| cell_str(r, 1) == "app1").expect("app1");
    assert_eq!(cell_i64(app1, 4), Some(0), "records are not connections");

    let direct = direct.expect("links");
    let mut lines: Vec<String> = direct["scope-1/app2"]
        .iter()
        .map(|l| format!("{} {} {}", l["direction"], l["link_type"], l["name"]).replace('"', ""))
        .collect();
    lines.sort();
    assert_eq!(lines, ["in contains rg", "out depends_on acr"]);
}
