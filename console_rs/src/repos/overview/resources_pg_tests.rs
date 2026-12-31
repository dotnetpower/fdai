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
        with_parts: false,
        limit: Some(50),
        offset: None,
    }
}

/// Every read of the resources replaces the known image products of this process.
static PRODUCTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_map_names_every_group_and_an_undecided_profile_is_no_ai_agent() {
    let _products = PRODUCTS.lock().await;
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
               ('scope-1/providers/role-1', 'Resource', '{\"type\": \"authorization.role-assignment\", \"properties\": {\"a\": 1}}'), \
               ('scope-1/domain', 'Resource', '{\"type\": \"network.registered-domain\", \"properties\": {\"a\": 1}}'), \
               ('scope-1/resource-group/rg-1/providers/x/net/subnets/app', 'Resource', '{\"type\": \"network.subnet\", \"name\": \"app\"}'), \
               ('scope-1/resource-group/rg-2/providers/x/net/subnets/broken', 'Resource', '{\"type\": \"network.subnet\", \"name\": \"broken\", \
                 \"properties\": {\"properties\": {\"provisioningState\": \"Failed\"}}}')",
        )
        .await;
    let all = fetch_resources(&graph.db, &filter(None, "all"), None).await;
    let without_group = fetch_resources(&graph.db, &filter(Some("none."), "all"), None).await;
    let problems = fetch_resources(&graph.db, &filter(None, "problem"), None).await;
    let unfolded = fetch_resources(&graph.db, &ResourceFilter { with_parts: true, ..filter(None, "all") }, None).await;
    let map = fetch_resource_map(&graph.db, &filter(None, "all"), None).await;
    let unfolded_map = fetch_resource_map(&graph.db, &ResourceFilter { with_parts: true, ..filter(None, "all") }, None).await;
    graph.remove().await;

    let facets = &all["data"]["facets"];
    let bands = facets["bands"].as_array().unwrap_or_else(|| panic!("{all}"));
    assert_eq!(all["data"]["items"][0]["status"], "sre", "a problem is on the first page");
    assert_eq!(bands.len(), 71, "70 groups and the resources without one");
    assert_eq!(bands[0], json!({"name": "rg-2", "count": 3, "problems": 1, "scopes": ["scope-1"]}), "a part counts when it is broken");
    assert_eq!(bands[1], json!({"name": "rg-70", "count": 2, "problems": 1, "scopes": ["scope-1"]}), "problems first");
    assert_eq!(bands[70], json!({"name": "", "count": 1, "problems": 0, "scopes": ["scope-1"]}));
    assert_eq!(facets["resource_groups"].as_array().map(Vec::len), Some(70));
    assert_eq!(facets["by_category"]["agent"], 1, "{facets}");
    assert_eq!(facets["by_category"]["aks"], 139, "{facets}");
    assert!(all["data"]["status_counts"]["delayed"].is_null(), "a delay is not recorded");

    assert_eq!(without_group["data"]["filtered_count"], 1, "{without_group}");
    let items = problems["data"]["items"].as_array().unwrap_or_else(|| panic!("{problems}"));
    assert_eq!(items.len(), 2, "{problems}");

    // An access right is no resource, and the parts of others wait until someone asks for them.
    let sizes = |answer: &Value| (answer["data"]["total_count"].as_u64(), answer["data"]["filtered_count"].as_u64(), answer["data"]["status_counts"]["all"].as_u64());
    assert_eq!(sizes(&all), (Some(142), Some(142), Some(142)), "{all}");
    assert_eq!(sizes(&unfolded), (Some(143), Some(143), Some(143)), "{unfolded}");
    assert_eq!((&facets["parts"], &unfolded["data"]["facets"]["parts"]), (&json!(1), &json!(1)));
    assert_eq!((map["data"]["total"].as_u64(), unfolded_map["data"]["total"].as_u64()), (Some(142), Some(143)));
    assert_eq!(items[0]["status"], "sre");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_machine_from_the_image_of_another_company_is_found_and_a_name_is_not_enough() {
    let _products = PRODUCTS.lock().await;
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

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
#[allow(clippy::expect_used)]
async fn the_map_holds_every_resource_once_and_marks_the_matching_ones() {
    let _products = PRODUCTS.lock().await;
    let graph = TestGraph::create("resource_map", &[], &[]).await;
    graph
        .run(
            "INSERT INTO ontology_resource (id, object_type, properties) \
               SELECT format('scope-%s/resource-group/RG-%s/providers/x/app-%s', g % 2, g, n), 'Resource', \
                 jsonb_build_object('type', 'compute.vm', 'name', CASE WHEN n = 1 THEN format('app-%s', n) ELSE 'Shop' END, \
                   'properties', jsonb_build_object('properties', jsonb_build_object('provisioningState', \
                     CASE WHEN g = 7 AND n = 1 THEN 'Failed' ELSE 'Succeeded' END))) \
               FROM generate_series(1, 100) g, generate_series(1, 3) n; \
             INSERT INTO ontology_resource (id, object_type, properties) VALUES ('scope-1/rule', 'Rule', '{}')",
        )
        .await;
    let all = fetch_resource_map(&graph.db, &filter(None, "all"), None).await;
    // Without this word the endpoint answers "not measured" instead of the map.
    assert_eq!(all["measurement_status"], "measured");
    let map = &all["data"];
    let version = map["version"].as_str().expect("a version");
    let problems = fetch_resource_map(&graph.db, &filter(None, "problem"), Some(version)).await;
    assert_eq!(problems["measurement_status"], "measured");
    let searched = fetch_resource_map(&graph.db, &ResourceFilter { search: Some("rg-7"), ..filter(None, "all") }, None).await;
    let one_scope = fetch_resource_map(&graph.db, &ResourceFilter { subscription: "scope-0", ..filter(None, "all") }, None).await;
    let listed = fetch_resources(&graph.db, &ResourceFilter { search: Some("rg-7"), ..filter(None, "all") }, None).await;
    graph.run("UPDATE ontology_resource SET revision = revision + 1 WHERE id LIKE '%RG-7/%app-1'").await;
    let changed = fetch_resource_map(&graph.db, &filter(None, "all"), Some(version)).await;
    graph.remove().await;

    let ids = |answer: &Value| -> Vec<String> {
        let data = &answer["data"];
        let leaf = data["leaf"].as_array().unwrap_or_else(|| panic!("{answer}"));
        leaf.iter()
            .zip(data["kind"].as_array().into_iter().flatten())
            .map(|(leaf, kind)| {
                let kind = kind.as_u64().and_then(|k| usize::try_from(k).ok()).expect("a position");
                format!("{}{}", data["kinds"][kind][0].as_str().expect("a path"), leaf.as_str().expect("a name"))
            })
            .collect()
    };
    assert_eq!((map["total"].as_u64(), ids(&all).len()), (Some(300), 300));
    assert_eq!((map["complete"].as_bool(), map["kinds"].as_array().map(Vec::len)), (Some(true), Some(100)));
    assert_eq!(map["names"].as_object().map(serde_json::Map::len), Some(200), "only the names that differ from the ID");
    assert!(map["shown"].is_null(), "nothing is filtered");

    assert_eq!(problems["data"]["unchanged"], true, "{problems}");
    let hit = problems["data"]["shown"].as_array().expect("positions");
    assert_eq!(hit.len(), 1);
    let at = hit[0].as_u64().and_then(|n| usize::try_from(n).ok()).expect("a position");
    assert_eq!(ids(&all)[at], "scope-1/resource-group/RG-7/providers/x/app-1");

    assert_eq!(searched["data"]["shown"].as_array().map(|v| v.len() as u64), listed["data"]["filtered_count"].as_u64());
    assert_eq!(one_scope["data"]["total"], 150);
    assert_eq!(changed["data"]["unchanged"], false, "a new revision is a new version");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn every_person_gets_their_own_last_view_back() {
    let _products = PRODUCTS.lock().await;
    let graph = TestGraph::create("resource_view", &[], &[]).await;
    graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz)").await;
    let db = graph.writable();
    let before = load_resource_view(&db, "a").await;
    for (owner, view) in [("a", "2d"), ("b", "classic"), ("a", "3d")] {
        assert_eq!(save_resource_view(&db, owner, view).await, Ok(()));
    }
    let after = (load_resource_view(&db, "a").await, load_resource_view(&db, "b").await, load_resource_view(&db, "").await);
    graph.remove().await;
    assert_eq!(before, Ok(Value::Null));
    assert_eq!(after, (Ok(json!("3d")), Ok(json!("classic")), Ok(Value::Null)));
}
