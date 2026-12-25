//! Attack paths and posture of every observed subscription, from the stored ontology graph.

use super::shield_attack_steps::AttackFacts;
use super::*;
use fdai_contracts::subscription_security::{
    AttackPathSeverity, SecurityEdge, SubscriptionSecuritySnapshot,
};
use fdai_contracts::vuln_proof_contract::TraversalBudget;
use fdai_domain_core::subscription_security_shield::{
    evaluate_subscription_defense_within, SHADOW_AUTONOMY_MODE,
};
use fdai_http_runtime::pg_adapter::PgQueryResult;

/// Resources and links read for one evaluation. An environment beyond these is marked truncated.
const MAX_SHIELD_NODES: usize = 20_000;
const MAX_SHIELD_LINKS: usize = 100_000;
/// Attack path search inside one subscription.
const SHIELD_PATH_BUDGET: TraversalBudget = TraversalBudget::new(6, 100_000, 2_000);
const MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS: u64 = 86_400 * 30;

/// Evaluates live PostgreSQL `ontology_resource` + `ontology_link` snapshots directly through
/// `fdai_domain_core::subscription_security_shield::evaluate_subscription_defense`.
/// Honestly returns `not-measured` whenever PostgreSQL is unconfigured, unreachable, or has 0 resources,
/// and when the links cannot be read, because a graph without links has no attack path.
pub async fn fetch_live_subscription_shield_projection(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return not_measured("postgres_unconfigured");
    }

    // Resources with a link other than containment come first, because only they can be on a path.
    let res_sql = format!("SELECT id, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', properties->>'resource_type', object_type), \
         COALESCE(properties::text, '{{}}'), \
         COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
         ORDER BY id IN (SELECT unnest(ARRAY[from_id, to_id]) FROM ontology_link \
                         WHERE link_type <> 'contains') DESC, \
                  updated_at DESC, id LIMIT {MAX_SHIELD_NODES}");
    let link_sql = format!(
        "SELECT from_id, to_id, link_type FROM ontology_link \
         WHERE from_id IN (SELECT id FROM ontology_resource WHERE object_type = 'Resource') \
           AND to_id IN (SELECT id FROM ontology_resource WHERE object_type = 'Resource') \
         ORDER BY link_type = 'contains', from_id, link_type, to_id LIMIT {MAX_SHIELD_LINKS}"
    );
    let saved_scope_sql = crate::db::EFFECTIVE_AZURE_SCOPE_SELECT;

    let (res_q, link_q, saved_scope_q) = tokio::join!(
        db.query_single_readonly(&res_sql),
        db.query_single_readonly(&link_sql),
        db.query_single_readonly(saved_scope_sql),
    );
    let (Ok(res_rows), Ok(link_rows)) = (res_q, link_q) else {
        return not_measured("postgres_unreachable");
    };
    if res_rows.rows.is_empty() {
        return not_measured("no_ontology_resources_observed");
    }
    let configured_subs = saved_scope_q
        .ok()
        .and_then(|q| q.rows.first().map(|r| cell_str(r, 0)))
        .map(|raw| super::cross_subscription_graph::parse_saved_scope_sub_uuids(&raw))
        .unwrap_or_default();
    // A large graph takes long enough to hold up other requests on this thread.
    let project =
        tokio::task::spawn_blocking(move || project_shield(&res_rows, &link_rows, &configured_subs));
    match project.await {
        Ok(projection) => projection,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

fn not_measured(reason: &str) -> Value {
    json!({
        "measurement_status": "not-measured",
        "reason": reason,
        "subscriptions": [],
        "choke_points": [],
        "alerts": [],
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
        "execution_authority": false
    })
}

fn project_shield(
    res_rows: &PgQueryResult,
    link_rows: &PgQueryResult,
    configured_subs: &[String],
) -> Value {
    let graph_truncated =
        res_rows.rows.len() >= MAX_SHIELD_NODES || link_rows.rows.len() >= MAX_SHIELD_LINKS;
    let now_secs = now_unix_secs();
    let mut latest_ts_secs: u64 = 0;
    let mut by_sub: BTreeMap<String, SubscriptionSecuritySnapshot> = BTreeMap::new();
    let mut node_to_sub: HashMap<String, String> = HashMap::with_capacity(res_rows.rows.len());
    let mut graph_nodes: HashMap<String, super::cross_subscription_graph::CrossSubNodeMeta> =
        HashMap::with_capacity(res_rows.rows.len());
    let mut sub_display_names: HashMap<String, String> = HashMap::new();
    let mut unattributed_resources: usize = 0;
    let mut facts = AttackFacts::default();

    for row in &res_rows.rows {
        let id = cell_str(row, 0);
        if id.is_empty() {
            continue;
        }
        let name = cell_str(row, 1);
        let res_type = cell_str(row, 2);
        let props_raw = cell_str(row, 3);
        let updated_secs = cell_i64(row, 4).unwrap_or(0).max(0) as u64;
        if updated_secs > latest_ts_secs {
            latest_ts_secs = updated_secs;
        }
        let props: Value = serde_json::from_str(&props_raw).unwrap_or_else(|_| json!({}));
        let sub_id = extract_subscription_scope_from_id(&id, &props);
        if crate::repos::overview::is_unattributed_subscription_key(&sub_id) {
            unattributed_resources += 1;
            continue;
        }
        if (res_type.eq_ignore_ascii_case("subscription")
            || res_type.to_ascii_lowercase().ends_with("/subscriptions"))
            && !name.is_empty()
            && name != id
        {
            sub_display_names.insert(sub_id.clone(), name.clone());
        }
        let rg = extract_resource_group_from_id(&id, &props);
        let mut node = map_ontology_resource_to_security_node(&id, &name, &res_type, &rg, &props);
        facts.observe(&mut node, &props);
        let obs_ms = (updated_secs as i64).saturating_mul(1000);
        let snap = by_sub.entry(sub_id.clone()).or_insert_with(|| {
            let mut s = SubscriptionSecuritySnapshot::new(sub_id.clone(), obs_ms);
            s.max_freshness_seconds = MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS;
            s
        });
        if obs_ms > snap.observed_at_ms {
            snap.observed_at_ms = obs_ms;
        }
        snap.nodes.push(node);
        let (is_entry, is_crown_jewel) = super::cross_subscription_graph::classify_cross_sub_node_roles(&res_type, &name);
        graph_nodes.insert(id.clone(), super::cross_subscription_graph::CrossSubNodeMeta {
            id: id.clone(), name, resource_type: res_type, subscription_id: sub_id.clone(), is_entry, is_crown_jewel,
        });
        node_to_sub.insert(id, sub_id);
    }

    let mut total_links_used: usize = 0;
    let mut all_edges: Vec<super::cross_subscription_graph::CrossSubEdge> = Vec::new();
    for row in &link_rows.rows {
        let from_id = cell_str(row, 0);
        let to_id = cell_str(row, 1);
        let link_type = cell_str(row, 2);
        if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
            continue;
        }
        if node_to_sub.contains_key(&from_id) && node_to_sub.contains_key(&to_id) {
            total_links_used += 1;
            all_edges.push(super::cross_subscription_graph::CrossSubEdge {
                from_id,
                to_id,
                link_type,
            });
        }
    }
    let attack = facts.steps(&all_edges);
    for step in attack.steps {
        let sub_id = node_to_sub.get(&step.from);
        if sub_id != node_to_sub.get(&step.to) {
            continue;
        }
        if let Some(snap) = sub_id.and_then(|id| by_sub.get_mut(id)) {
            snap.edges.push(SecurityEdge {
                from: step.from,
                to: step.to,
                relation: step.relation,
                detail: step.detail,
                port: None,
                privilege_level: String::new(),
            });
        }
    }
    let cross_report = super::cross_subscription_graph::evaluate_cross_subscription_attack_graph(
        &graph_nodes,
        &all_edges,
        &sub_display_names,
    );

    let mut subscriptions_out = Vec::with_capacity(by_sub.len());
    let mut observed_freshness = Vec::with_capacity(by_sub.len());
    let mut choke_points_out = Vec::new();
    let mut alerts_out = cross_report.alerts;
    let mut total_resources: usize = 0;
    let mut any_paths_truncated = false;

    for (_sub_id, mut snap) in by_sub {
        let obs_secs = (snap.observed_at_ms.max(0) as u64) / 1000;
        snap.freshness_seconds = if obs_secs > 0 {
            now_secs.saturating_sub(obs_secs)
        } else {
            0
        };
        total_resources += snap.nodes.len();
        let sub_name = sub_display_names.get(&snap.subscription_id).cloned();
        observed_freshness.push(super::cross_subscription_graph::ObservedSubFreshness {
            subscription_id: snap.subscription_id.clone(), subscription_name: sub_name.clone(),
            resource_count: snap.nodes.len(), freshness_seconds: snap.freshness_seconds,
        });
        let (assessment, paths_truncated) =
            evaluate_subscription_defense_within(&snap, SHIELD_PATH_BUDGET);
        any_paths_truncated |= paths_truncated;
        let crit_cnt = assessment.attack_paths.iter().filter(|f| f.severity == AttackPathSeverity::Critical).count();
        subscriptions_out.push(json!({
            "subscription_id": assessment.subscription_id, "subscription_name": sub_name,
            "observed_at_ms": assessment.observed_at_ms, "freshness_seconds": snap.freshness_seconds,
            "evaluated_resources": assessment.evaluated_resources, "evaluated_edges": assessment.evaluated_edges,
            "attack_path_count": assessment.attack_paths.len(), "critical_count": crit_cnt,
            "choke_point_count": assessment.choke_points.len(), "defense_score_100": assessment.defense_score_100,
            "posture_grade": assessment.posture_grade, "stale_evidence_abstained": assessment.stale_evidence_abstained
        }));
        for cp in assessment.choke_points {
            choke_points_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "choke_point": cp
            }));
        }
        for alert in assessment.notifications {
            alerts_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "alert": alert
            }));
        }
    }
    let freshness_report =
        super::cross_subscription_graph::evaluate_subscription_freshness_blindspots(
            configured_subs,
            &observed_freshness,
            super::cross_subscription_graph::STALE_SUBSCRIPTION_THRESHOLD_SECS,
        );
    alerts_out.extend(freshness_report.alerts);

    choke_points_out.sort_by(|a, b| {
        let ca = a
            .pointer("/choke_point/critical_paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cb = b
            .pointer("/choke_point/critical_paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let pa = a
            .pointer("/choke_point/paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let pb = b
            .pointer("/choke_point/paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cb.cmp(&ca).then_with(|| pb.cmp(&pa))
    });

    let freshness_seconds = if latest_ts_secs > 0 {
        now_secs.saturating_sub(latest_ts_secs)
    } else {
        0
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-ontology-shield",
        "observed_at_ms": (latest_ts_secs as i64).saturating_mul(1000),
        "freshness_seconds": freshness_seconds,
        "freshness_bound_seconds": MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS,
        "total_resources": total_resources,
        "unattributed_resource_count": unattributed_resources,
        "total_links": total_links_used,
        "truncated": graph_truncated || any_paths_truncated,
        "unread_role_count": attack.unread_roles,
        "shortened_role_count": attack.shortened_roles,
        "subscription_count": subscriptions_out.len(),
        "subscriptions": subscriptions_out,
        "cross_subscription_link_count": cross_report.total_links,
        "cross_subscription_links": cross_report.cross_subscription_links,
        "cross_subscription_path_count": cross_report.total_paths,
        "cross_subscription_paths": cross_report.cross_subscription_paths,
        "cross_subscription_choke_points": cross_report.cross_subscription_choke_points,
        "subscription_freshness": freshness_report.subscription_freshness,
        "stale_subscription_count": freshness_report.stale_count,
        "missing_subscription_count": freshness_report.missing_count,
        "choke_points": choke_points_out,
        "alerts": alerts_out,
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
        "execution_authority": false
    })
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_public_vm_whose_identity_reads_a_store_is_an_attack_path() {
        let graph = TestGraph::create(
            "shield_vm",
            &["ip network.public-ip", "nic network.interface", "vm compute.vm", "id managed-identity",
              "0001 authorization.role-assignment", "0002 authorization.role-assignment", "st object-storage"],
            &["nic attached_to ip", "vm attached_to nic", "vm depends_on id", "0001 attached_to id", "0002 attached_to id"],
        )
        .await;
        // The stored form of a role assignment. The permissions of the second one are not read yet.
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', \
                   jsonb_build_object('properties', jsonb_build_object('scope', '/subscriptions/s', \
                     'fdaiObservedSettings', CASE WHEN id = 'scope-1/0001' THEN jsonb_build_object( \
                       'role_name', 'Storage Blob Data Reader', 'role_actions', '[]'::jsonb, 'role_data_actions', \
                       '[\"Microsoft.Storage/storageAccounts/blobServices/containers/blobs/read\"]'::jsonb) END))) \
                 WHERE properties->>'type' = 'authorization.role-assignment'",
            )
            .await;
        let shield = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.remove().await;

        assert_eq!(shield["unread_role_count"], json!(1));
        let alerts = shield["alerts"].to_string();
        assert!(alerts.contains("ip -> nic -> vm -> id -> Storage Blob Data Reader -> st"), "{alerts}");
        assert_eq!(shield["choke_points"][0]["choke_point"]["resource_name"], json!("nic"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_large_inventory_does_not_hide_attack_paths() {
        let graph = TestGraph::create(
            "shield",
            &["gw network.application-gateway", "app compute.container-app", "kv1 secret-store"],
            &["gw routes_to app", "app depends_on kv1"],
        )
        .await;
        // A vault in another subscription, and newer resources and links than those on the paths.
        // The long properties of the vault must not cost it the purge protection it proves.
        graph
            .run(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('scope-2/kv2', 'Resource', \
                   jsonb_build_object('name', 'kv2', 'type', 'secret-store', 'properties', jsonb_build_object( \
                     'properties', jsonb_build_object('enablePurgeProtection', false, 'note', repeat('x', 20000))))); \
                 INSERT INTO ontology_link VALUES ('scope-1/app', 'depends_on', 'scope-2/kv2'); \
                 INSERT INTO ontology_resource (id, object_type, properties, updated_at) \
                   SELECT 'scope-1/new' || i, 'Resource', '{\"type\": \"compute.vm\"}', now() + interval '1 hour' \
                   FROM generate_series(1, 7000) i; \
                 INSERT INTO ontology_link SELECT 'scope-1/new' || i, 'depends_on', 'scope-1/new' || i + 1 \
                   FROM generate_series(1, 6990) i; \
                 INSERT INTO ontology_link SELECT 'scope-1/gone', 'depends_on', 'scope-1/new' || i \
                   FROM generate_series(1, 10) i",
            )
            .await;
        let shield = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.run("DROP TABLE ontology_link").await;
        let without_links = fetch_live_subscription_shield_projection(&graph.db).await;
        graph.remove().await;

        assert_eq!(shield["measurement_status"], json!("measured"));
        assert_eq!(shield["truncated"], json!(false));
        assert_eq!(shield["total_resources"], json!(7004));
        assert_eq!(shield["total_links"], json!(6993));
        assert_eq!(shield["cross_subscription_path_count"], json!(1));
        let route: Vec<_> = shield["cross_subscription_paths"][0]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|node| node["name"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(route, ["gw", "app", "kv2"]);
        let alerts = shield["alerts"].to_string();
        assert!(alerts.contains("kv1"), "path inside the subscription: {alerts}");
        let choke_points = shield["choke_points"].to_string();
        assert!(choke_points.contains("scope-2/kv2"), "missing purge protection: {choke_points}");
        assert_eq!(without_links["measurement_status"], json!("not-measured"));
    }
}
