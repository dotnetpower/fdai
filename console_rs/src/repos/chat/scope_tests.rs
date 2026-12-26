use super::part3_merge_safe_versioned_memory::{
    build_multihop_graph_walk_sql, ontology_peer_priority_sql,
};
use super::{chat_scope_query_value, extract_query_keywords, is_resource_group_prompt};

#[test]
fn resource_group_scope_prefix_is_not_a_postgres_search_keyword() {
    for scope in ["rg-example", "rg:rg-example", " RG:rg-example "] {
        assert_eq!(chat_scope_query_value(scope), "rg-example");
        assert_eq!(extract_query_keywords("", scope), vec!["rg-example"]);
    }
}

#[test]
fn a_plain_english_question_leaves_no_resource_keyword() {
    let keywords = |q: &str| extract_query_keywords(q, "active-scope");
    assert!(keywords("How many incidents are open right now?").is_empty());
    assert_eq!(keywords("Do we have any cosmos accounts?"), ["cosmos", "accounts"]);
}

#[test]
fn sentinel_scope_values_are_not_extracted_as_postgres_keywords() {
    for scope in ["active-scope", "all", "global", "command-deck-chat", ""] {
        assert!(
            extract_query_keywords("리소스그룹 목록", scope).is_empty(),
            "sentinel scope {scope:?} must not become a SQL keyword"
        );
    }
}

#[test]
fn resource_group_prompt_classifier_matches_korean_and_english_queries() {
    for positive in [
        "리소스그룹 목록",
        "리소스 그룹 목록 알려줘",
        "FDAI 리소스그룹 몇 개야?",
        "list resource groups",
        "Show all resource-group inventory",
        "RG 목록 보여줘",
    ] {
        assert!(
            is_resource_group_prompt(positive),
            "expected resource group prompt: {positive}"
        );
    }
    for negative in [
        "현재 인시던트 요약해 줘",
        "merge conflict 해결 방법",
        "target cluster cpu usage",
        "안녕",
    ] {
        assert!(
            !is_resource_group_prompt(negative),
            "unexpected resource group prompt match: {negative}"
        );
    }
}

#[test]
fn other_scope_identifiers_are_preserved() {
    for scope in [
        "subscription-example",
        "/subscriptions/example/resourceGroups/rg-example",
        "구독",
    ] {
        assert_eq!(chat_scope_query_value(scope), scope);
    }
    assert_eq!(chat_scope_query_value("RG: "), "");
}

#[test]
fn multihop_graph_walk_sql_prioritizes_peer_resource_types_before_id_sort() {
    let prio = ontology_peer_priority_sql("rp", "rs");
    for expected in [
        "= 'subscription' AND",
        "= 'resource-group' THEN 0",
        "'compute.vm'",
        "'kubernetes-cluster'",
        "'postgresql-server'",
        "LIKE 'compute.container-app%' THEN 0",
        "'network.vnet'",
        "'log-workspace'",
        "'application-insights') THEN 1",
        "'managed-identity') THEN 2",
        "'disk'",
        "'network.interface'",
        "'compute.vm-extension') THEN 3",
        "'authorization.role-assignment'",
        "'inventory.delta'",
        "LIKE 'arm.resourcechange.%' THEN 4",
    ] {
        assert!(
            prio.contains(expected),
            "peer priority SQL missing expected tier clause: {expected}"
        );
    }

    let sql = build_multihop_graph_walk_sql("'scope-example'", 2);
    let out_pos = sql
        .find("LEFT JOIN ontology_resource rp ON rp.id = l2.to_id")
        .expect("outbound lateral join must join peer ontology_resource");
    let out_to_id = sql[out_pos..]
        .find("l2.to_id ASC")
        .expect("outbound lateral must retain l2.to_id tie-breaker");
    let out_prio = sql[out_pos..]
        .find("LIKE 'compute.container-app%' THEN 0")
        .expect("outbound lateral must include peer priority");
    assert!(
        out_prio < out_to_id,
        "outbound peer priority must precede l2.to_id ASC"
    );

    let in_pos = sql
        .find("LEFT JOIN ontology_resource rp ON rp.id = l2.from_id")
        .expect("inbound lateral join must join peer ontology_resource");
    let in_from_id = sql[in_pos..]
        .find("l2.from_id ASC")
        .expect("inbound lateral must retain l2.from_id tie-breaker");
    let in_prio = sql[in_pos..]
        .find("LIKE 'compute.container-app%' THEN 0")
        .expect("inbound lateral must include peer priority");
    assert!(
        in_prio < in_from_id,
        "inbound peer priority must precede l2.from_id ASC"
    );

    assert!(
        sql.contains("ORDER BY noise_rank ASC, gw.hop_depth ASC, peer_prio ASC, link_prio ASC, gw.root_id ASC, gw.from_id ASC, gw.to_id ASC")
            && sql.contains("LIMIT 40"),
        "final SELECT must prioritize non-noise and peer_prio before alphabetical IDs"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_change_summary_counts_deletions_and_admits_a_failed_read() {
    use super::query_bitemporal_topology_diff as summary;
    let graph = crate::repos::test_graph::TestGraph::create("changes", &["a compute.vm"], &[]).await;
    let failed = summary(&graph.db, 24).await;
    graph
        .run(
            "ALTER TABLE ontology_resource ADD created_at timestamptz DEFAULT now(); \
             CREATE TABLE inventory_observation_journal (subject_ref text, subject_kind text, \
               mutation_kind text, tombstone_confirmed boolean, observed_at timestamptz DEFAULT now()); \
             INSERT INTO inventory_observation_journal VALUES \
               ('b', 'object', 'delete', true), ('b', 'object', 'delete', true), \
               ('c', 'object', 'delete', false), ('d', 'object', 'upsert', false), \
               ('e', 'relationship', 'delete', true)",
        )
        .await;
    let read = summary(&graph.db, 24).await;
    graph.remove().await;
    assert_eq!((&failed["available"], failed["changed_resource_count"].is_null()), (&false.into(), true));
    assert_eq!(read["changed_resource_count"], 1);
    assert_eq!(read["deleted_resource_count"], 1);
    // This table has no `valid_from` here, so the relations could not be read.
    assert!(read["topology_edges_added"].is_null());
}
