// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks on PostgreSQL that the resources answer names every group and calls no plain app an AI agent.

use super::*;
use crate::repos::test_graph::TestGraph;

fn filter<'a>(resource_group: Option<&'a str>, status: &'a str) -> ResourceFilter<'a> {
    ResourceFilter {
        subscription: "all",
        resource_group,
        resource_type: "all",
        status,
        env: None,
        tag: None,
        search: None,
        lens: "resource",
        limit: Some(50),
        offset: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_map_names_every_group_and_an_undecided_profile_is_no_ai_agent() {
    let graph = TestGraph::create("resources", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text, value jsonb, updated_at timestamptz); \
             CREATE TABLE operational_state_transition_coverage (state_type text, complete boolean, \
               recorded_at timestamptz); \
             INSERT INTO ontology_resource (id, object_type, properties) \
               SELECT format('scope-1/resource-group/rg-%s/providers/x/app-%s', g, n), 'Resource', \
                 jsonb_build_object('type', 'compute.container-app', 'name', format('app-%s', n), \
                   'agent_profile', jsonb_build_object('confidence', CASE WHEN g = 1 AND n = 1 THEN 'high' ELSE 'abstain' END), \
                   'properties', jsonb_build_object('properties', jsonb_build_object('provisioningState', \
                     CASE WHEN g = 70 AND n = 1 THEN 'Failed' ELSE 'Succeeded' END))) \
               FROM generate_series(1, 70) g, generate_series(1, 2) n; \
             INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('scope-1/providers/role-1', 'Resource', '{\"type\": \"authorization.role-assignment\", \"properties\": {\"a\": 1}}')",
        )
        .await;
    let all = fetch_resources(&graph.db, &filter(None, "all"), None).await;
    let without_group = fetch_resources(&graph.db, &filter(Some("none."), "all"), None).await;
    let problems = fetch_resources(&graph.db, &filter(None, "problem"), None).await;
    graph.remove().await;

    let facets = &all["data"]["facets"];
    let bands = facets["bands"].as_array().unwrap_or_else(|| panic!("{all}"));
    assert_eq!(all["data"]["items"][0]["status"], "sre", "a problem is on the first page");
    assert_eq!(bands.len(), 71, "70 groups and the resources without one");
    assert_eq!(bands[0], json!({"name": "rg-70", "count": 2, "problems": 1}), "problems first");
    assert_eq!(bands[70], json!({"name": "", "count": 1, "problems": 0}));
    assert_eq!(facets["resource_groups"].as_array().map(Vec::len), Some(70));
    assert_eq!(facets["by_category"]["agent"], 1, "{facets}");
    assert_eq!(facets["by_category"]["aks"], 139, "{facets}");
    assert!(all["data"]["status_counts"]["delayed"].is_null(), "a delay is not recorded");

    assert_eq!(without_group["data"]["filtered_count"], 1, "{without_group}");
    let items = problems["data"]["items"].as_array().unwrap_or_else(|| panic!("{problems}"));
    assert_eq!(items.len(), 1, "{problems}");
    assert_eq!(items[0]["status"], "sre");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_machine_from_the_image_of_another_company_is_found_and_a_name_is_not_enough() {
    let graph = TestGraph::create("image_products", &[], &[]).await;
    graph
        .run(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('scope-1/vm/edge', 'Resource', '{\"type\": \"compute.vm\", \"properties\": {\"providerRef\": \"/subscriptions/S/providers/Microsoft.Compute/virtualMachines/edge\", \
                 \"properties\": {\"storageProfile\": {\"imageReference\": {\"publisher\": \"PaloAltoNetworks\"}}}}}'), \
               ('scope-1/vmss/edge', 'Resource', '{\"type\": \"compute.vm-scale-set\", \"properties\": {\"properties\": \
                 {\"virtualMachineProfile\": {\"storageProfile\": {\"imageReference\": {\"publisher\": \"fortinet\"}}}}}}'), \
               ('scope-1/vm/palo-alto', 'Resource', '{\"type\": \"compute.vm\", \"name\": \"palo-alto\", \"properties\": \
                 {\"properties\": {\"storageProfile\": {\"imageReference\": {\"publisher\": \"Canonical\"}}}}}')",
        )
        .await;
    let found = crate::icon_catalog::load_image_products(&graph.db).await;
    graph.remove().await;
    assert_eq!(
        found,
        [
            json!({ "id": "scope-1/vm/edge", "ref": "/subscriptions/S/providers/Microsoft.Compute/virtualMachines/edge", "product": "palo-alto" }),
            json!({ "id": "scope-1/vmss/edge", "ref": "", "product": "fortinet" }),
        ]
    );
    let shown = |id: &str| (resource_icon_of(id, "compute.vm", "", "Resource"), resource_kind_ko(id, "compute.vm"));
    assert_eq!(shown("scope-1/vm/edge"), ("/vendor-icons/kind-firewall.svg", String::from("가상 머신 · Palo Alto Networks")));
    assert_eq!(shown("scope-1/vm/palo-alto"), ("/azure-icons/virtual-machine.svg", String::from("가상 머신")));
}
