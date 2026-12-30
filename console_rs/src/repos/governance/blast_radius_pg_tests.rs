// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL integration tests for the direction in which impact spreads.
#![allow(clippy::expect_used, clippy::panic)]

use super::*;
use crate::repos::test_graph::TestGraph;

/// `name@hop` of everything that a change of `target` affects.
async fn affected(db: &DbHandle, target: &str) -> String {
    let result = fetch_blast_radius(db, Some(&format!("scope-1/{target}")), Some(3)).await;
    assert_eq!(result["measurement_status"], "measured", "{result}");
    assert_eq!(result["target"], target);
    let mut names: Vec<String> = result["affected_resources"]
        .as_array()
        .expect("list")
        .iter()
        .map(|r| format!("{}@{}", r["name"].as_str().unwrap_or(""), r["hop"]))
        .collect();
    assert_eq!(result["total_affected"], names.len());
    names.sort();
    names.join(" ")
}

const WORKLOAD: &[&str] = &[
    "rg resource-group",
    "app1 compute.container-app",
    "app2 compute.container-app",
    "acr container-registry",
    "law log-workspace",
    "id1 managed-identity",
    "ra1 authorization.role-assignment",
    "kv secret-store",
    "pe network.private-endpoint",
    "snet network.subnet",
    "nsg network.nsg",
    "nic network.nic",
    "vm compute.vm",
    "agw network.application-gateway",
];

const WORKLOAD_LINKS: &[&str] = &[
    "rg contains app1",
    "rg contains acr",
    "app1 depends_on acr",
    "app2 depends_on acr",
    "app1 emits_to law",
    "app2 emits_to law",
    "app1 depends_on id1",
    "app1 depends_on kv",
    "ra1 attached_to id1",
    "ra1 authorization_targets kv",
    "ra1 authorization_targets rg",
    "pe attached_to kv",
    "pe attached_to snet",
    "snet attached_to nsg",
    "nic attached_to snet",
    "nic attached_to vm",
    "vm attached_to nic",
    "agw routes_to app2",
    "agw attached_to snet",
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn impact_spreads_only_to_what_a_change_can_break() {
    let graph = TestGraph::create("spread", WORKLOAD, WORKLOAD_LINKS).await;
    let mut seen = Vec::new();
    for target in ["app1", "app2", "acr", "law", "id1", "ra1", "kv", "pe", "nsg", "vm", "rg"] {
        seen.push(format!("{target}: {}", affected(&graph.db, target).await));
    }
    let default = fetch_blast_radius(&graph.db, None, Some(1)).await;
    let twin = crate::repos::labs::fetch_twin_target_blast_radius(&graph.db, "ACR").await;
    let unknown = crate::repos::labs::fetch_twin_target_blast_radius(&graph.db, "ac").await;
    graph.remove().await;

    assert_eq!(
        seen,
        [
            // A workload does not affect the shared services that it uses, nor their other users.
            "app1: ",
            "app2: agw@1",
            "acr: agw@2 app1@1 app2@1",
            "law: agw@2 app1@1 app2@1",
            "id1: app1@1",
            // The permissions of the identity change, not the vault that they open.
            "ra1: app1@2 id1@1",
            "kv: app1@1 pe@1",
            "pe: app1@2 kv@1",
            "nsg: agw@2 app2@3 kv@3 nic@2 pe@2 snet@1 vm@3",
            "vm: nic@1",
            "rg: acr@1 app1@1 app2@2 agw@3",
        ]
        .map(|line| {
            let (target, list) = line.split_once(": ").expect("target");
            let mut names: Vec<&str> = list.split(' ').collect();
            names.sort_unstable();
            format!("{target}: {}", names.join(" "))
        })
    );
    // Without a target, the resource with the most direct effects is shown.
    assert_eq!(default["target"], "snet");
    assert_eq!(default["hop_1"], 3);
    assert_eq!(default["candidates"][0]["degree"], 3);

    let twin = twin.expect("twin target");
    assert_eq!((twin.direct_links, twin.total_affected), (2, 3));
    let nodes: Vec<_> = twin.two_hop_nodes.iter().map(|n| (n.label.as_str(), n.hop)).collect();
    assert_eq!(nodes, [("app1", 1), ("app2", 1), ("agw", 2)]);
    assert!(unknown.is_none(), "a partial name is no target");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn records_about_a_resource_do_not_connect_unrelated_resources() {
    let graph = TestGraph::create(
        "records",
        &["a compute.vm", "b compute.vm", "incident incident", "v1 network.vnet", "v2 network.vnet"],
        &[
            "incident incident_affects_resource a",
            "incident incident_affects_resource b",
            "v1 peered_with v2",
        ],
    )
    .await;
    let seen = [affected(&graph.db, "a").await, affected(&graph.db, "v1").await, affected(&graph.db, "v2").await];
    graph.remove().await;
    assert_eq!(seen, ["", "v2@1", "v1@1"]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn every_affected_subscription_counts_although_the_list_is_a_sample() {
    let graph = TestGraph::create("many_affected", &["acr container-registry"], &[]).await;
    graph
        .run(
            "INSERT INTO ontology_resource SELECT id, 'Resource', '{\"type\": \"compute.vm\"}' FROM ( \
               SELECT 'scope-1/a' || i AS id FROM generate_series(1, 60) i \
               UNION ALL SELECT 'scope-2/z') r; \
             INSERT INTO ontology_link SELECT id, 'depends_on', 'scope-1/acr' FROM ontology_resource \
               WHERE id <> 'scope-1/acr'",
        )
        .await;
    let impact = fetch_blast_radius(&graph.db, Some("scope-1/acr"), Some(3)).await;
    let whole = fetch_blast_radius_list(&graph.db, Some("scope-1/acr"), Some(3), true).await;
    graph.remove().await;
    assert_eq!(whole["affected_resources"].as_array().expect("whole list").len(), 61);
    assert_eq!(whole["affected_resources_truncated"], false);
    assert_eq!(impact["total_affected"], 61);
    assert_eq!(impact["affected_resources"].as_array().expect("list").len(), 45);
    assert_eq!(impact["affected_resources_truncated"], true);
    assert_eq!(impact["affected_subscriptions"], json!(["scope-1", "scope-2"]));
    assert_eq!(impact["affected_subscription_breakdown"][0]["count"], 60);
    assert_eq!(impact["cross_subscription_impact"], true);
}
