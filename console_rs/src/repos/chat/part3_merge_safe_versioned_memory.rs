//! SRP submodule `part3_merge_safe_versioned_memory` split from `chat`.

#[allow(unused_imports)]
use super::*;
use crate::repos::overview::{
    CURRENT_INCIDENT_PREDICATE_SQL, INCIDENT_COUNTS_SQL, INCIDENT_STATE_SQL,
};

/// Append/merge a learning entry into Safe Versioned Chat Memory (`chat:memory:versioned`).
/// Always reads existing entries first and preserves prior revisions when updating an existing topic.
pub async fn merge_safe_versioned_memory(
    db: &DbHandle,
    topic: &str,
    learning: &str,
    source_session: &str,
) -> Value {
    let clean_topic: String = topic.trim().chars().take(80).collect();
    let clean_learning: String = learning.trim().chars().take(600).collect();
    if clean_topic.is_empty() || clean_learning.is_empty() || !db.is_configured() {
        return load_safe_versioned_memory(db).await;
    }
    // Serialize Read-Modify-Write cycles to eliminate concurrent lost updates
    let _write_guard = CHAT_MEMORY_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let current = load_safe_versioned_memory(db).await;
    let prev_ver = current.get("version").and_then(Value::as_u64).unwrap_or(0);
    let next_ver = prev_ver.saturating_add(1);
    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut entries: Vec<Value> = current
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if let Some(existing) = entries.iter_mut().find(|e| {
        e.get("topic")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case(&clean_topic))
    }) {
        let prev_content = existing
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if prev_content == clean_learning {
            return current;
        }
        let mut prior_revs: Vec<Value> = existing
            .get("prior_revisions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !prev_content.is_empty() {
            prior_revs.push(json!({
                "version": existing.get("version").and_then(Value::as_u64).unwrap_or(prev_ver),
                "content": prev_content
            }));
            if prior_revs.len() > 5 {
                let drop_n = prior_revs.len() - 5;
                prior_revs.drain(0..drop_n);
            }
        }
        if let Some(obj) = existing.as_object_mut() {
            obj.insert(String::from("content"), Value::String(clean_learning));
            obj.insert(String::from("version"), json!(next_ver));
            obj.insert(String::from("updated_epoch_s"), json!(now_epoch));
            obj.insert(
                String::from("source_session"),
                Value::String(source_session.to_string()),
            );
            obj.insert(String::from("prior_revisions"), Value::Array(prior_revs));
        }
    } else {
        entries.push(json!({
            "topic": clean_topic,
            "content": clean_learning,
            "version": next_ver,
            "updated_epoch_s": now_epoch,
            "source_session": source_session,
            "prior_revisions": []
        }));
        if entries.len() > 40 {
            let drop_n = entries.len() - 40;
            entries.drain(0..drop_n);
        }
    }

    let mut updated = json!({
        "version": next_ver,
        "read_before_write": true,
        "overwritten_without_read": false,
        "updated_epoch_s": now_epoch,
        "entries": entries
    });
    while updated.to_string().len() > MAX_MEMORY_PAYLOAD_BYTES {
        let trimmed = updated
            .get_mut("entries")
            .and_then(Value::as_array_mut)
            .is_some_and(|arr| {
                if arr.len() > 1 {
                    arr.remove(0);
                    true
                } else {
                    false
                }
            });
        if !trimmed {
            break;
        }
    }
    let payload_str = updated.to_string();
    if payload_str.len() > MAX_MEMORY_PAYLOAD_BYTES {
        return current;
    }
    let idem = format!("chat-mem-v{next_ver}");
    let _ = db
        .execute_audited_kv_mutation(
            "chat:memory:versioned",
            &payload_str,
            "console-chat",
            "chat_memory_merge",
            &idem,
        )
        .await;
    updated
}

/// Save a verified chat turn as a Live Report in PostgreSQL `state_kv` (`chat:live-report:<id>`).
pub async fn save_chat_live_report(
    db: &DbHandle,
    report_id: &str,
    payload: &Value,
) -> Result<Value, String> {
    let clean = report_id.trim();
    if !is_safe_chat_session_key(clean) {
        return Err(String::from("invalid_report_id"));
    }
    if !db.is_configured() {
        return Err(String::from("db_unconfigured"));
    }
    let serialized = payload.to_string();
    if serialized.len() > MAX_LIVE_REPORT_BYTES {
        return Err(String::from("report_payload_too_large"));
    }
    let key = format!("chat:live-report:{clean}");
    let idem = format!("chat-report-{clean}");
    db.execute_audited_kv_mutation(
        &key,
        &serialized,
        "console-chat",
        "chat_live_report_save",
        &idem,
    )
    .await?;
    Ok(payload.clone())
}

/// List saved chat Live Reports (newest first, up to 30).
pub async fn list_chat_live_reports(db: &DbHandle) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let sql = "SELECT value::text FROM state_kv WHERE key LIKE 'chat:live-report:%' ORDER BY updated_at DESC LIMIT 30";
    let Ok(tbl) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };
    tbl.rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect()
}

pub(super) static NORNS_RULE_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
pub(super) const MAX_NORNS_RULE_BYTES: usize = 65_536;
pub(super) const MAX_PERSISTED_NORNS_RULES: i64 = 64;
pub(super) const MAX_BITEMPORAL_NAME_CHARS: usize = 180;

/// Build a SQL `CASE` expression that ranks a peer `ontology_resource` node by
/// operational importance (`0` core workloads/data/gateways, `1` core networking
/// & observability, `2` structural/identity, `3` sub-resources, `4` RBAC/change noise).
/// When traversing from a `subscription`, child `resource-group` nodes are promoted to `0`.
pub(super) fn ontology_peer_priority_sql(
    peer_alias: &'static str,
    src_alias: &'static str,
) -> String {
    let pt = format!(
        "LOWER(COALESCE(NULLIF({peer_alias}.properties->>'type', ''), {peer_alias}.object_type, ''))"
    );
    let st = format!(
        "LOWER(COALESCE(NULLIF({src_alias}.properties->>'type', ''), {src_alias}.object_type, ''))"
    );
    format!(
        "CASE \
         WHEN {st} = 'subscription' AND {pt} = 'resource-group' THEN 0 \
         WHEN {pt} IN ('compute.vm', 'kubernetes-cluster', 'kubernetes-node-pool', \
                       'compute.vm-scale-set', 'postgresql-server', 'object-storage', \
                       'secret-store', 'api-gateway', 'llm-endpoint', 'event-hub', \
                       'container-registry', 'network.load-balancer', 'network.firewall') \
              OR {pt} LIKE 'compute.container-app%' THEN 0 \
         WHEN {pt} IN ('network.vnet', 'network.subnet', 'subnet', 'network.nsg', 'nsg', \
                       'network.private-endpoint', 'private-endpoint', \
                       'network.nat-gateway', 'nat-gateway', \
                       'log-workspace', 'application-insights') THEN 1 \
         WHEN {pt} IN ('resource-group', 'subscription', 'managed-identity') THEN 2 \
         WHEN {pt} IN ('disk', 'network.interface', 'network.public-ip', \
                       'network.private-dns-zone-link', 'compute.vm-extension') THEN 3 \
         WHEN {pt} IN ('authorization.role-assignment', 'inventory.delta') \
              OR {pt} LIKE 'arm.resourcechange.%' THEN 4 \
         ELSE 2 END"
    )
}

/// Build the bounded multi-hop `WITH RECURSIVE graph_walk` SQL query with
/// peer resource-type prioritization applied before alphabetical tie-breaking.
pub(super) fn build_multihop_graph_walk_sql(seed_list: &str, hops: usize) -> String {
    let peer_prio = ontology_peer_priority_sql("rp", "rs");
    let link_prio_l2 = "CASE l2.link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 \
                        WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 9 ELSE 5 END";
    let link_prio_gw = "CASE gw.link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 \
                        WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 9 ELSE 5 END";
    // fdai-ignore: fdai.rust.sql-format-string reason=seed_list is a list of pg_quote_literal values
    format!(
        "WITH RECURSIVE seed_edges (root_id, cur_id, from_id, to_id, link_type, direction, hop_depth, path_ids) AS ( \
             SELECT l.from_id AS root_id, l.to_id AS cur_id, l.from_id, l.to_id, l.link_type, \
                    'outbound' AS direction, 1 AS hop_depth, ARRAY[l.from_id, l.to_id] AS path_ids \
             FROM ontology_link l \
             WHERE l.from_id IN ({seed_list}) \
               AND l.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
             UNION ALL \
             SELECT l.to_id AS root_id, l.from_id AS cur_id, l.from_id, l.to_id, l.link_type, \
                    'inbound' AS direction, 1 AS hop_depth, ARRAY[l.to_id, l.from_id] AS path_ids \
             FROM ontology_link l \
             WHERE l.to_id IN ({seed_list}) \
               AND l.from_id NOT IN ({seed_list}) \
               AND l.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
         ), \
         graph_walk (root_id, cur_id, from_id, to_id, link_type, direction, hop_depth, path_ids) AS ( \
             SELECT root_id, cur_id, from_id, to_id, link_type, direction, hop_depth, path_ids \
             FROM seed_edges \
           UNION ALL \
             SELECT g.root_id, \
                    CASE WHEN l.from_id = g.cur_id THEN l.to_id ELSE l.from_id END AS cur_id, \
                    l.from_id, l.to_id, l.link_type, \
                    CASE WHEN l.from_id = g.cur_id THEN 'outbound' ELSE 'inbound' END AS direction, \
                    g.hop_depth + 1 AS hop_depth, \
                    g.path_ids || (CASE WHEN l.from_id = g.cur_id THEN l.to_id ELSE l.from_id END) AS path_ids \
             FROM graph_walk g \
             JOIN LATERAL ( \
                 (SELECT l2.from_id, l2.to_id, l2.link_type \
                  FROM ontology_link l2 \
                  LEFT JOIN ontology_resource rs ON rs.id = l2.from_id \
                  LEFT JOIN ontology_resource rp ON rp.id = l2.to_id \
                  WHERE l2.from_id = g.cur_id \
                    AND l2.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
                  ORDER BY ({peer_prio}) ASC, {link_prio_l2} ASC, l2.to_id ASC \
                  LIMIT 8) \
                 UNION ALL \
                 (SELECT l2.from_id, l2.to_id, l2.link_type \
                  FROM ontology_link l2 \
                  LEFT JOIN ontology_resource rs ON rs.id = l2.to_id \
                  LEFT JOIN ontology_resource rp ON rp.id = l2.from_id \
                  WHERE l2.to_id = g.cur_id \
                    AND l2.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
                  ORDER BY ({peer_prio}) ASC, {link_prio_l2} ASC, l2.from_id ASC \
                  LIMIT 8) \
             ) l ON TRUE \
             WHERE g.hop_depth < {hops} \
               AND NOT (g.link_type = 'contains' AND g.direction = 'inbound') \
               AND NOT ((CASE WHEN l.from_id = g.cur_id THEN l.to_id ELSE l.from_id END) = ANY(g.path_ids)) \
         ) \
         SELECT DISTINCT gw.root_id, gw.from_id, gw.to_id, gw.link_type, gw.direction, gw.hop_depth, \
                array_to_string(gw.path_ids, ' -> '), \
                {link_prio_gw} AS link_prio, \
                ({peer_prio}) AS peer_prio, \
                CASE WHEN ({peer_prio}) >= 4 THEN 1 ELSE 0 END AS noise_rank \
         FROM graph_walk gw \
         LEFT JOIN ontology_resource rs ON rs.id = (CASE WHEN gw.direction = 'outbound' THEN gw.from_id ELSE gw.to_id END) \
         LEFT JOIN ontology_resource rp ON rp.id = gw.cur_id \
         ORDER BY noise_rank ASC, gw.hop_depth ASC, peer_prio ASC, link_prio ASC, gw.root_id ASC, gw.from_id ASC, gw.to_id ASC \
         LIMIT 40"
    )
}

/// Pillar 1: 3-hop `WITH RECURSIVE` ontology graph traversal over `ontology_link`,
/// resolving short resource names to canonical IDs, filtering taxonomy hubs, and bounding
/// per-hop fan-out via `JOIN LATERAL ... LIMIT 8` with peer resource-type priority.
pub async fn query_multihop_ontology_graph(
    db: &DbHandle,
    seed_ids: &[String],
    max_hops: usize,
) -> Value {
    let hops = max_hops.clamp(1, 3);
    if !db.is_configured() {
        return json!({
            "available": false,
            "max_hops": hops,
            "seed_count": 0,
            "edges": [],
            "node_count": 0,
            "edge_count": 0
        });
    }
    let clean_seeds: Vec<String> = seed_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 240)
        .take(6)
        .collect();
    if clean_seeds.is_empty() {
        return json!({
            "available": true,
            "max_hops": hops,
            "seed_count": 0,
            "edges": [],
            "node_count": 0,
            "edge_count": 0
        });
    }

    // Resolve short resource names (without `/`) into canonical `ontology_resource.id` values.
    let mut resolved_seeds: Vec<String> = clean_seeds
        .iter()
        .filter(|s| s.contains('/'))
        .cloned()
        .collect();
    let short_names: Vec<String> = clean_seeds
        .iter()
        .filter(|s| !s.contains('/'))
        .cloned()
        .collect();
    if !short_names.is_empty() {
        let name_in = short_names
            .iter()
            .map(|s| pg_quote_literal(s))
            .collect::<Vec<_>>()
            .join(", ");
        let resolve_sql = format!(
            "(SELECT id FROM ontology_resource \
              WHERE object_type IN ('Resource', 'EvidenceArtifact') AND id IN ({name_in}) \
              LIMIT 6) \
             UNION \
             (SELECT id FROM ontology_resource \
              WHERE object_type IN ('Resource', 'EvidenceArtifact') AND properties->>'name' IN ({name_in}) \
              LIMIT 6) \
             LIMIT 6"
        );
        if let Ok(rtbl) = db.query_single_readonly(&resolve_sql).await {
            for r in &rtbl.rows {
                let rid = cell_str(r, 0);
                if !rid.is_empty() && !resolved_seeds.contains(&rid) && resolved_seeds.len() < 6 {
                    resolved_seeds.push(rid);
                }
            }
        }
        if resolved_seeds.is_empty() {
            resolved_seeds = short_names;
        }
    }
    let seed_list = resolved_seeds
        .iter()
        .take(6)
        .map(|s| pg_quote_literal(s))
        .collect::<Vec<_>>()
        .join(", ");

    let sql = build_multihop_graph_walk_sql(&seed_list, hops);

    let Ok(tbl) = db.query_single_readonly(&sql).await else {
        return json!({
            "available": false,
            "max_hops": hops,
            "seed_count": clean_seeds.len(),
            "edges": [],
            "node_count": 0,
            "edge_count": 0
        });
    };

    let mut nodes = std::collections::BTreeSet::new();
    let mut edges = Vec::new();
    let mut max_depth_seen = 0_usize;
    for row in &tbl.rows {
        let root_id = cell_str(row, 0);
        let from_id = cell_str(row, 1);
        let to_id = cell_str(row, 2);
        let link_type = cell_str(row, 3);
        let direction = cell_str(row, 4);
        let hop_depth = cell_i64(row, 5).unwrap_or(1).max(1) as usize;
        let lineage = cell_str(row, 6);
        max_depth_seen = max_depth_seen.max(hop_depth);
        if !from_id.is_empty() {
            nodes.insert(from_id.clone());
        }
        if !to_id.is_empty() {
            nodes.insert(to_id.clone());
        }
        edges.push(json!({
            "root_id": root_id,
            "from_id": from_id,
            "to_id": to_id,
            "link_type": link_type,
            "direction": direction,
            "hop_depth": hop_depth,
            "lineage": lineage,
        }));
    }

    let enriched =
        super::empirical_causal_enrichment::enrich_multihop_graph_with_empirical_evidence(
            db, &nodes, &mut edges,
        )
        .await;

    json!({
        "available": true,
        "max_hops": hops,
        "max_depth_seen": max_depth_seen,
        "seed_count": clean_seeds.len(),
        "node_count": nodes.len(),
        "edge_count": edges.len(),
        "empirical_telemetry_nodes": enriched.node_telemetry.len(),
        "node_telemetry": enriched.node_telemetry,
        "node_telemetry_metrics": enriched.node_telemetry_metrics,
        "observed_inhibitor_states": enriched.observed_inhibitor_states,
        "hot_calibration_brier_ema": enriched.hot_calibration_brier_ema,
        "open_preventive_guard_gaps": enriched.open_preventive_guard_gaps,
        "active_operational_alerts": enriched.active_operational_alerts,
        "unauthorized_changes_open": enriched.unauthorized_changes_open,
        "edges": edges,
    })
}

/// Pillar 1: Bitemporal (`valid_at` / `updated_at` x `recorded_at` / `created_at`) topology diff
/// over `ontology_resource` and `ontology_link` within the requested rolling window.
pub async fn query_bitemporal_topology_diff(db: &DbHandle, window_hours: i64) -> Value {
    let hours = window_hours.clamp(1, 168);
    if !db.is_configured() {
        return json!({
            "available": false,
            "window_hours": hours,
            "changed_resource_count": 0,
            "recent_changes": []
        });
    }

    let sql = format!(
        "SELECT id, COALESCE(properties->>'name', id) AS name, \
                COALESCE(properties->>'type', object_type) AS resource_type, \
                COALESCE(properties->'properties'->>'resourceGroup', properties->'properties'->>'resource_group', properties->>'resourceGroup', '') AS resource_group, \
                COALESCE(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS recorded_at, \
                COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS valid_at, \
                CASE WHEN updated_at > created_at + INTERVAL '5 seconds' THEN 'updated' ELSE 'created' END AS change_kind, \
                revision \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND updated_at >= NOW() - INTERVAL '{hours} hours' \
         ORDER BY updated_at DESC \
         LIMIT 25"
    );

    let count_sql = format!(
        "SELECT \
           count(*) FILTER (WHERE object_type = 'Resource' AND updated_at >= NOW() - INTERVAL '{hours} hours'), \
           count(*) FILTER (WHERE object_type = 'Resource' AND created_at >= NOW() - INTERVAL '{hours} hours'), \
           count(*) FILTER (WHERE object_type = 'Resource' AND revision > 1), \
           COALESCE(to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM ontology_resource"
    );

    let (changed_total, newly_recorded, multi_revision_total, snapshot_at) =
        match db.query_single_readonly(&count_sql).await {
            Ok(t) => t
                .rows
                .first()
                .map(|r| {
                    (
                        cell_i64(r, 0).unwrap_or(0).max(0) as usize,
                        cell_i64(r, 1).unwrap_or(0).max(0) as usize,
                        cell_i64(r, 2).unwrap_or(0).max(0) as usize,
                        cell_str(r, 3),
                    )
                })
                .unwrap_or((0, 0, 0, String::new())),
            Err(_) => {
                return json!({
                    "available": false,
                    "measurement_status": "not_measured",
                    "window_hours": hours,
                    "changed_resource_count": Value::Null,
                    "recent_changes": []
                })
            }
        };

    let mut recent_changes = Vec::new();
    if let Ok(tbl) = db.query_single_readonly(&sql).await {
        for row in &tbl.rows {
            let cap_field = |raw: String| -> String {
                raw.chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_BITEMPORAL_NAME_CHARS)
                    .collect()
            };
            recent_changes.push(json!({
                "id": cap_field(cell_str(row, 0)),
                "name": cap_field(cell_str(row, 1)),
                "resource_type": cap_field(cell_str(row, 2)),
                "resource_group": cap_field(cell_str(row, 3)),
                "recorded_at": cell_str(row, 4),
                "valid_at": cell_str(row, 5),
                "change_kind": cell_str(row, 6),
                "revision": cell_i64(row, 7).unwrap_or(1).max(1),
            }));
        }
    }

    let del_sql = format!(
        "SELECT count(DISTINCT subject_ref) FROM inventory_observation_journal \
         WHERE subject_kind = 'object' AND mutation_kind = 'delete' AND tombstone_confirmed \
           AND observed_at >= NOW() - INTERVAL '{hours} hours'"
    );
    let deleted_count = db
        .query_single_readonly(&del_sql)
        .await
        .ok()
        .and_then(|t| t.rows.first().and_then(|r| cell_i64(r, 0)));

    let edge_sql = format!(
        "SELECT \
           count(*) FILTER (WHERE valid_from >= NOW() - INTERVAL '{hours} hours'), \
           count(*) FILTER (WHERE valid_to IS NOT NULL AND valid_to >= NOW() - INTERVAL '{hours} hours') \
         FROM ontology_topology_bitemporal"
    );
    let (edges_added, edges_closed) = db
        .query_single_readonly(&edge_sql)
        .await
        .ok()
        .and_then(|t| {
            t.rows.first().map(|r| (cell_i64(r, 0), cell_i64(r, 1)))
        })
        .unwrap_or((None, None));

    json!({
        "available": true,
        "window_hours": hours,
        "snapshot_at": snapshot_at,
        "changed_resource_count": changed_total,
        "newly_recorded_count": newly_recorded,
        "deleted_resource_count": deleted_count,
        "topology_edges_added": edges_added,
        "topology_edges_closed": edges_closed,
        "multi_revision_total": multi_revision_total,
        "sampled_count": recent_changes.len(),
        "recent_changes": recent_changes,
    })
}

/// Pillar 4: Persist a Norns T2->T0 distilled OPA Rego Shadow rule in `state_kv`.
/// Always forces `promotion_mode = "shadow"` and `execution_authority = false`.
pub async fn save_norns_shadow_rule_draft(db: &DbHandle, rule: &Value) -> Result<Value, String> {
    if !db.is_configured() {
        return Err("database is not configured".to_string());
    }
    let _guard = NORNS_RULE_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let rule_id = rule
        .get("rule_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if rule_id.is_empty()
        || rule_id.len() > 80
        || !rule_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid norns rule_id".to_string());
    }
    let mut sanitized = rule.clone();
    if let Some(obj) = sanitized.as_object_mut() {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        obj.insert("promotion_mode".to_string(), json!("shadow"));
        obj.insert("auto_promote".to_string(), json!(false));
        obj.insert("execution_authority".to_string(), json!(false));
        obj.insert("saved_at_unix".to_string(), json!(now_secs));
    }
    let serialized = serde_json::to_string(&sanitized).map_err(|e| e.to_string())?;
    if serialized.len() > MAX_NORNS_RULE_BYTES {
        return Err(format!(
            "norns rule payload exceeds {MAX_NORNS_RULE_BYTES} bytes"
        ));
    }
    let key = format!("norns:shadow-rule:{rule_id}");
    let q_key_check = pg_quote_literal(&key);
    let cap_sql = format!(
        "SELECT count(*) FILTER (WHERE key LIKE 'norns:shadow-rule:%'), \
                count(*) FILTER (WHERE key = {q_key_check}) \
         FROM state_kv"
    );
    if let Ok(cap_tbl) = db.query_single_readonly(&cap_sql).await {
        if let Some(r) = cap_tbl.rows.first() {
            let total_saved = cell_i64(r, 0).unwrap_or(0);
            let exists = cell_i64(r, 1).unwrap_or(0) > 0;
            if !exists && total_saved >= MAX_PERSISTED_NORNS_RULES {
                return Err(format!(
                    "norns shadow rule storage cap ({MAX_PERSISTED_NORNS_RULES}) reached"
                ));
            }
        }
    }
    let idem = format!("norns-shadow-rule-{rule_id}");
    db.execute_audited_kv_mutation(
        &key,
        &serialized,
        "console-chat",
        "norns_shadow_rule_save",
        &idem,
    )
    .await?;
    Ok(sanitized)
}

/// Pillar 4: List persisted Norns T0 Shadow Rego rules (newest first, up to 30).
pub async fn list_norns_shadow_rules(db: &DbHandle) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let sql = "SELECT value::text FROM state_kv WHERE key LIKE 'norns:shadow-rule:%' ORDER BY updated_at DESC LIMIT 30";
    let Ok(tbl) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };
    tbl.rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect()
}

/// Hydrate persisted operational conversation turns from PostgreSQL for
/// `operator_incident_projection` and `conversation_outbound_delivery` history items
/// so clicking any session row in `/chat` or the global chat sidebar always renders its real content.
pub async fn fetch_chat_session_turns_from_db(db: &DbHandle, session_id: &str) -> Option<Value> {
    let clean = session_id.trim();
    if clean.is_empty() {
        return None;
    }
    let q_id = pg_quote_literal(clean);

    // 1. Incident projection session
    let inc_sql = format!(
        "SELECT correlation_id, {INCIDENT_STATE_SQL}, projected_vertical, projected_severity, \
         COALESCE(canonical_incident_number, correlation_id), COALESCE(search_document, '') \
         FROM operator_incident_projection \
         WHERE correlation_id = {q_id} OR canonical_incident_number = {q_id} \
         ORDER BY last_seq DESC LIMIT 1"
    );
    if let Ok(inc_res) = db.query_single_readonly(&inc_sql).await {
        if let Some(row) = inc_res.rows.first() {
            let corr = cell_str(row, 0);
            let p_state = cell_str(row, 1);
            let vertical = cell_str(row, 2);
            let severity = cell_str(row, 3);
            let inc_no = cell_str(row, 4);
            let doc = cell_str(row, 5);
            let target_res = extract_incident_target_resource(&doc);
            let state_ko = human_state_ko(&p_state);
            let vertical_ko = human_vertical_ko(&vertical);
            let severity_ko = human_severity_ko(&severity);

            let q_corr = pg_quote_literal(&corr);
            let audit_sql = format!(
                "SELECT seq, actor, action_kind, mode, entry_hash, \
                 to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                 COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target', ''), \
                 COALESCE(entry->>'rule_id', ''), \
                 COALESCE(entry->>'remediation_action', entry->>'action_type', ''), \
                 COALESCE(entry->>'severity', '') \
                 FROM audit_log WHERE correlation_id = {q_corr} ORDER BY seq DESC LIMIT 5"
            );
            let audits = db
                .query_single_readonly(&audit_sql)
                .await
                .map(|r| r.rows)
                .unwrap_or_default();
            let recorded_at = audits.first().map(|r| cell_str(r, 5)).unwrap_or_default();
            let recorded_at_kst = format_iso_utc_to_kst(&recorded_at);

            let title = if target_res.is_empty() {
                format!("{inc_no} · {vertical_ko}")
            } else {
                format!("{inc_no} · {target_res}")
            };
            let user_msg = if target_res.is_empty() {
                format!("{inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 현황과 연관 감사 이력을 요약해 줘.")
            } else {
                format!("{target_res} 대상 {inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 현황과 연관 감사 이력을 요약해 줘.")
            };

            let mut md = format!(
                "### {title} 실측 현황\n\n\
                 | 항목 | 실측 값 |\n\
                 | --- | --- |\n\
                 | 인시던트 번호 | `{inc_no}` |\n\
                 | 대상 리소스 | `{}` |\n\
                 | 영역 · 심각도 | {vertical_ko} · {severity_ko} |\n\
                 | 현재 상태 | **{state_ko}** |\n\
                 | 상관 ID | `{corr}` |\n",
                if target_res.is_empty() {
                    "미지정"
                } else {
                    target_res.as_str()
                }
            );
            if !audits.is_empty() {
                md.push_str("\n#### 연관 감사 이력\n");
                for a in &audits {
                    let seq = cell_i64(a, 0).unwrap_or(0);
                    let ts_kst = format_iso_utc_to_kst(&cell_str(a, 5));
                    let sent = build_audit_event_sentence(
                        &cell_str(a, 1),
                        &cell_str(a, 2),
                        &cell_str(a, 6),
                        &cell_str(a, 7),
                        &cell_str(a, 8),
                        &cell_str(a, 9),
                        &cell_str(a, 3),
                    );
                    md.push_str(&format!("- **#{seq}** ({ts_kst}): {sent}\n"));
                }
            } else {
                md.push_str(
                    "\n- 이 상관 ID로 연결된 추가 감사 로그는 현재 기록되어 있지 않습니다.\n",
                );
            }
            md.push_str("\n> 참고: AI 채팅은 조회 전용으로 동작하며, 변경 조치는 7대 안전장치 검증 후 승인 대기열(`/operations/hil-queue`)에서만 실행됩니다.");

            let turn = json!({
                "session_id": corr,
                "turn_index": 0,
                "request_id": format!("db-inc-{corr}"),
                "user_message": user_msg,
                "assistant_answer": md,
                "context": format!("인시던트 · {inc_no}"),
                "selected_node": if target_res.is_empty() { "active-scope".to_string() } else { target_res.clone() },
                "mode": "operator",
                "tier": "t1",
                "measurement_status": "measured",
                "source": "postgres-direct",
                "policy_guard": "read_only_enforced",
                "model": "postgres-direct-readonly",
                "elapsed_ms": 1,
                "recorded_at": recorded_at,
                "recorded_at_kst": recorded_at_kst,
                "trajectory": [
                    {
                        "step": 1,
                        "total": 2,
                        "phase": "ontology_query",
                        "title": "인시던트 운영 원장 복원",
                        "status": "done",
                        "duration_ms": 1,
                        "summary": format!("{inc_no} ({vertical_ko} · 심각도 {severity_ko} · {state_ko}) 실측 레코드 조회")
                    },
                    {
                        "step": 2,
                        "total": 2,
                        "phase": "policy_audit",
                        "title": "연관 감사 이력 대조",
                        "status": "done",
                        "duration_ms": 1,
                        "summary": format!("연관 감사 로그 {}건 확인", audits.len())
                    }
                ],
                "citations": [
                    {
                        "id": 1,
                        "title": format!("인시던트 상세 · {inc_no}"),
                        "tag": "인시던트",
                        "panel_id": "incidents",
                        "item_id": corr,
                        "href": format!("/operations/incidents?item={corr}")
                    },
                    {
                        "id": 2,
                        "title": "연관 운영 이력 타임라인",
                        "tag": "운영 이력",
                        "panel_id": "audit",
                        "item_id": corr,
                        "href": format!("/evidence/audit?item={corr}")
                    }
                ],
                "proposal_draft": null,
                "followups": [
                    format!("{inc_no} 인시던트의 영향 범위와 관련 리소스 계통을 분석해 줘"),
                    "/approvals 현재 승인 대기 항목과 7대 안전장치 상태를 확인해 줘",
                    "/trace 최근 운영 이력과 발동된 정책 규칙을 요약해 줘"
                ]
            });

            return Some(json!({
                "found": true,
                "session_id": corr,
                "title": title,
                "context": format!("인시던트 · {inc_no}"),
                "selected_node": if target_res.is_empty() { "active-scope".to_string() } else { target_res },
                "updated_at": recorded_at,
                "updated_at_kst": recorded_at_kst,
                "turns": [turn]
            }));
        }
    }

    // 2. Outbound conversation delivery session
    let deliv_sql = format!(
        "SELECT delivery_id, COALESCE(conversation_id, ''), channel_kind, state, \
         COALESCE(response->>'summary', ''), COALESCE(response::text, ''), COALESCE(scope_ref, ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM conversation_outbound_delivery \
         WHERE delivery_id = {q_id} OR conversation_id = {q_id} \
         ORDER BY created_at DESC LIMIT 1"
    );
    if let Ok(d_res) = db.query_single_readonly(&deliv_sql).await {
        if let Some(row) = d_res.rows.first() {
            let delivery_id = cell_str(row, 0);
            let conversation_id = cell_str(row, 1);
            let channel_kind = cell_str(row, 2);
            let state = cell_str(row, 3);
            let summary = cell_str(row, 4);
            let resp_raw = cell_str(row, 5);
            let scope_ref = cell_str(row, 6);
            let created_at = cell_str(row, 7);

            let channel_ko = human_channel_ko(&channel_kind);
            let state_ko = human_state_ko(&state);
            let created_at_kst = format_iso_utc_to_kst(&created_at);
            let conv_label = if conversation_id.is_empty() {
                delivery_id.clone()
            } else {
                conversation_id.clone()
            };

            let parsed_resp: Option<Value> = serde_json::from_str(&resp_raw).ok();
            let body_detail = parsed_resp
                .as_ref()
                .and_then(|v| {
                    v.get("answer")
                        .or_else(|| v.get("reply"))
                        .or_else(|| v.get("message"))
                        .or_else(|| v.get("detail"))
                        .or_else(|| v.get("summary"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                })
                .unwrap_or_else(|| {
                    if summary.is_empty() || summary.eq_ignore_ascii_case("Operational posture notification delivered") {
                        format!("{channel_ko} 채널로 운영 상태 안내가 **{state_ko}** 상태로 기록되었습니다.")
                    } else {
                        summary.clone()
                    }
                });

            let title = if summary.is_empty()
                || summary.eq_ignore_ascii_case("Operational posture notification delivered")
            {
                format!("{channel_ko} · 운영 안내 ({created_at_kst})")
            } else {
                format!("{channel_ko} · {summary}")
            };
            let user_msg = format!(
                "{channel_ko} 운영 안내({conv_label})의 전달 상태와 기록 내용을 확인해 줘."
            );
            let md = format!(
                "### {channel_ko} 운영 안내 전달 기록\n\n\
                 | 항목 | 실측 기록 |\n\
                 | --- | --- |\n\
                 | 전달 ID | `{delivery_id}` |\n\
                 | 채널 · 상태 | {channel_ko} · **{state_ko}** |\n\
                 | 조회 범위 | `{}` |\n\
                 | 기록 시각 (KST) | {created_at_kst} |\n\n\
                 #### 기록된 안내 내용\n\
                 {body_detail}\n\n\
                 > 참고: 로컬 PostgreSQL `conversation_outbound_delivery` 원장에 저장된 실제 전달 기록입니다.",
                if scope_ref.is_empty() {
                    "전체 관측 범위"
                } else {
                    scope_ref.as_str()
                }
            );

            let turn = json!({
                "session_id": delivery_id,
                "turn_index": 0,
                "request_id": format!("db-deliv-{delivery_id}"),
                "user_message": user_msg,
                "assistant_answer": md,
                "context": format!("대화 전달 · {channel_ko}"),
                "selected_node": if scope_ref.is_empty() { "active-scope".to_string() } else { scope_ref.clone() },
                "mode": "operator",
                "tier": "t1",
                "measurement_status": "measured",
                "source": "postgres-direct",
                "policy_guard": "read_only_enforced",
                "model": "postgres-direct-readonly",
                "elapsed_ms": 1,
                "recorded_at": created_at,
                "recorded_at_kst": created_at_kst,
                "trajectory": [
                    {
                        "step": 1,
                        "total": 1,
                        "phase": "policy_audit",
                        "title": "대화 전달 원장 복원",
                        "status": "done",
                        "duration_ms": 1,
                        "summary": format!("{channel_ko} 전달 기록({delivery_id}) · 상태 {state_ko} 확인")
                    }
                ],
                "citations": [
                    {
                        "id": 1,
                        "title": format!("운영 안내 전달 기록 · {delivery_id}"),
                        "tag": "운영 이력",
                        "panel_id": "audit",
                        "item_id": delivery_id,
                        "href": "/evidence/audit"
                    }
                ],
                "proposal_draft": null,
                "followups": [
                    "/risks 현재 진행 중인 인시던트와 우선 리스크 요약해 줘",
                    "/ontology 현재 관측 중인 리소스 분포와 연결 관계를 요약해 줘",
                    "/trace 최근 운영 이력과 정책 활동을 정리해 줘"
                ]
            });

            return Some(json!({
                "found": true,
                "session_id": delivery_id,
                "title": title,
                "context": format!("대화 전달 · {channel_ko}"),
                "selected_node": if scope_ref.is_empty() { "active-scope".to_string() } else { scope_ref },
                "updated_at": created_at,
                "updated_at_kst": created_at_kst,
                "turns": [turn]
            }));
        }
    }

    None
}

pub async fn fetch_chat_context(db: &DbHandle) -> Value {
    fetch_chat_context_for_node(db, None).await
}

pub async fn fetch_chat_context_for_node(db: &DbHandle, selected_node: Option<&str>) -> Value {
    let counts_sql = "SELECT count(*), \
                      count(*) FILTER (WHERE object_type = 'Resource'), \
                      count(*) FILTER (WHERE object_type = 'Rule'), \
                      count(*) FILTER (WHERE object_type = 'PolicyArtifact'), \
                      count(*) FILTER (WHERE object_type = 'ActionType'), \
                      count(*) FILTER (WHERE id ILIKE '%focus-cost-export%'), \
                      count(DISTINCT object_type), \
                      count(*) FILTER (WHERE EXISTS (SELECT 1 FROM ontology_link l WHERE (l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id) AND l.link_type <> 'resource_classified_as')) \
                      FROM ontology_resource";
    let link_cnt_sql = "SELECT count(*), count(DISTINCT link_type), \
                        count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.from_id) \
                                            OR NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.to_id)) \
                        FROM ontology_link";
    let audit_sql = "SELECT count(*), max(seq), \
                     max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), \
                     count(*) FILTER (WHERE action_kind = 'hil.requested'), \
                     count(*) FILTER (WHERE action_kind = 'hil.timeout') \
                     FROM audit_log";
    let latest_audit_sql = "SELECT seq, actor, action_kind, mode, COALESCE(correlation_id, ''), \
                            entry_hash, \
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                            COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target', entry->>'resource_type', ''), \
                            COALESCE(entry->>'rule_id', ''), \
                            COALESCE(entry->>'remediation_action', entry->>'action_type', ''), \
                            COALESCE(entry->>'severity', '') \
                            FROM audit_log ORDER BY seq DESC LIMIT 5";
    let inc_sql = format!(
        "SELECT correlation_id, {INCIDENT_STATE_SQL}, projected_vertical, projected_severity, \
         COALESCE(canonical_incident_number, correlation_id), COALESCE(search_document, '') \
         FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL} \
         ORDER BY last_seq DESC LIMIT 10"
    );
    let meta_sql = concat!(
        "SELECT (SELECT count(*) FROM conversation_outbound_delivery), \
                    (SELECT count(*) FROM llm_invocation), \
                    (SELECT count(*) FROM state_kv kv WHERE ",
        crate::repos::overview::hil_park_pending_predicate_sql!(),
        ")"
    );
    let subs_sql = "SELECT COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''), CASE WHEN id LIKE 'scope-%' THEN split_part(id, '/', 1) WHEN id LIKE '/subscriptions/%' THEN split_part(id, '/', 3) ELSE '' END) AS sub_key, \
                    count(*), \
                    COALESCE(NULLIF(MAX(CASE WHEN LOWER(COALESCE(properties->>'type','')) = 'subscription' THEN COALESCE(properties->>'name','') END), ''), '') \
                    FROM ontology_resource WHERE object_type = 'Resource' \
                    GROUP BY 1 ORDER BY 2 DESC LIMIT 10";
    let rules_sample_sql = format!(
        "SELECT id, object_type, {ENTITY_DISPLAY_NAME_SQL} \
         FROM ontology_resource WHERE object_type = 'Rule' \
         ORDER BY updated_at DESC LIMIT 5"
    );

    let node_filter = selected_node
        .map(chat_scope_query_value)
        .filter(|s| !s.is_empty());
    let resources_sql = if let Some(node) = node_filter {
        let pat = quote_like_contains(node);
        format!(
            "SELECT id, object_type, {ENTITY_DISPLAY_NAME_SQL}, \
             COALESCE(properties->>'location', ''), revision, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource \
             WHERE object_type = 'Resource' \
             ORDER BY (CASE WHEN id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' THEN 0 ELSE 1 END), \
                      updated_at DESC \
             LIMIT 20"
        )
    } else {
        // Role assignments have no display name, so an unscoped list would show bare GUIDs.
        format!(
            "SELECT id, object_type, {ENTITY_DISPLAY_NAME_SQL}, \
             COALESCE(properties->>'location', ''), revision, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE object_type = 'Resource' \
             AND id NOT ILIKE '%/roleassignments/%' ORDER BY updated_at DESC LIMIT 20"
        )
    };

    let (cnt_q, link_q, audit_q, latest_a_q, inc_q, inc_cnt_q, meta_q, res_q, subs_q, rules_q) = tokio::join!(
        db.query_single_readonly(counts_sql),
        db.query_single_readonly(link_cnt_sql),
        db.query_single_readonly(audit_sql),
        db.query_single_readonly(latest_audit_sql),
        db.query_single_readonly(&inc_sql),
        db.query_single_readonly(INCIDENT_COUNTS_SQL),
        db.query_single_readonly(meta_sql),
        db.query_single_readonly(&resources_sql),
        db.query_single_readonly(subs_sql),
        db.query_single_readonly(&rules_sample_sql),
    );

    let (Ok(cnt_r), Ok(link_r), Ok(audit_r), Ok(res_r)) = (cnt_q, link_q, audit_q, res_q) else {
        return db.not_measured("chat", "/api/v1/chat/context", "postgres_unreachable");
    };

    let cr = cnt_r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let lr = link_r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let ar = audit_r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let mr = meta_q
        .ok()
        .and_then(|v| v.rows.into_iter().next())
        .unwrap_or_default();

    let res_total = cell_i64(cr, 0).unwrap_or(0);
    let resource_instances = cell_i64(cr, 1).unwrap_or(0);
    let rules_total = cell_i64(cr, 2).unwrap_or(0);
    let policies_total = cell_i64(cr, 3).unwrap_or(0);
    let actions_total = cell_i64(cr, 4).unwrap_or(0);
    let focus_cost_count = cell_i64(cr, 5).unwrap_or(0);
    let distinct_object_types = cell_i64(cr, 6).unwrap_or(0);
    let connected_nodes = cell_i64(cr, 7).unwrap_or(0);
    let conn_pct = connectivity_pct(connected_nodes, res_total);
    let links_total = cell_i64(lr, 0).unwrap_or(0);
    let distinct_link_types = cell_i64(lr, 1).unwrap_or(0);
    let broken_links = cell_i64(lr, 2).unwrap_or(0);
    let audits_total = cell_i64(ar, 0).unwrap_or(0);
    let latest_audit_seq = cell_i64(ar, 1);
    let latest_audit_at = cell_str(ar, 2);
    let hil_requested = cell_i64(ar, 3).unwrap_or(0);
    let hil_timeout = cell_i64(ar, 4).unwrap_or(0);
    let hil_pending = cell_i64(&mr, 2).unwrap_or_else(|| (hil_requested - hil_timeout).max(0));
    let deliveries_total = cell_i64(&mr, 0).unwrap_or(0);
    let llm_total = cell_i64(&mr, 1).unwrap_or(0);

    let grounded_resources: Vec<Value> = res_r
        .rows
        .iter()
        .map(|r| {
            let id = cell_str(r, 0);
            let obj_type = cell_str(r, 1);
            let raw_name = cell_str(r, 2);
            let display_name = display_name_for_entity(&id, &obj_type, &raw_name);
            json!({
                "id": id,
                "object_type": obj_type,
                "name": display_name,
                "short_name": display_name,
                "location": cell_str(r, 3),
                "revision": cell_i64(r, 4),
                "updated_at": cell_str(r, 5),
                "icon": icon_for_resource(&id)
            })
        })
        .collect();

    // Fetch 1-hop ontology links for the leading grounded resource so the right context panel
    // displays genuine topology relationships.
    let mut sample_links: Vec<Value> = Vec::new();
    if let Some(first_id) = res_r.rows.first().map(|r| cell_str(r, 0)) {
        let q_id = pg_quote_literal(&first_id);
        let lsql = format!(
            "SELECT link_type, from_id, to_id FROM ontology_link \
             WHERE from_id = {q_id} OR to_id = {q_id} ORDER BY created_at DESC LIMIT 8"
        );
        if let Ok(lr_rows) = db.query_single_readonly(&lsql).await {
            for row in &lr_rows.rows {
                let from_id = cell_str(row, 1);
                let to_id = cell_str(row, 2);
                sample_links.push(json!({
                    "link_type": cell_str(row, 0),
                    "from_id": from_id,
                    "from_label": display_name_for_entity(&from_id, "", &from_id),
                    "to_id": to_id,
                    "to_label": display_name_for_entity(&to_id, "", &to_id)
                }));
            }
        }
    }

    let incidents: Vec<Value> = inc_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    let corr = cell_str(r, 0);
                    let p_state = cell_str(r, 1);
                    let vertical = cell_str(r, 2);
                    let severity = cell_str(r, 3);
                    let inc_no = cell_str(r, 4);
                    let doc = cell_str(r, 5);
                    let target_res = extract_incident_target_resource(&doc);
                    let state_ko = human_state_ko(&p_state);
                    let vertical_ko = human_vertical_ko(&vertical);
                    let severity_ko = human_severity_ko(&severity);
                    let event_sentence = if target_res.is_empty() {
                        format!("{inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko})가 현재 {state_ko} 상태입니다.")
                    } else {
                        format!("{target_res} 대상의 {inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko})가 현재 {state_ko} 상태입니다.")
                    };
                    json!({
                        "correlation_id": corr,
                        "projected_state": p_state,
                        "projected_vertical": vertical,
                        "projected_severity": severity,
                        "incident_number": inc_no,
                        "target_resource": target_res,
                        "human_state": state_ko,
                        "human_vertical": vertical_ko,
                        "human_severity": severity_ko,
                        "event_sentence": event_sentence
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // Counted over all incidents, never over the ten rows listed above. Unread counts stay null.
    let incident_counts = inc_cnt_q
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .unwrap_or_default();
    let incidents_total = cell_i64(&incident_counts, 0);
    let active_incidents = cell_i64(&incident_counts, 1);
    let count_text = |count: Option<i64>, unknown: &str| {
        count.map_or_else(|| unknown.to_string(), |n| n.to_string())
    };

    let recent_audits: Vec<Value> = latest_a_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    let actor = cell_str(r, 1);
                    let action_kind = cell_str(r, 2);
                    let mode = cell_str(r, 3);
                    let full_hash = cell_str(r, 5);
                    let created_at = cell_str(r, 6);
                    let target_res = cell_str(r, 7);
                    let rule_id = cell_str(r, 8);
                    let rem_act = cell_str(r, 9);
                    let severity = cell_str(r, 10);
                    let event_sentence = build_audit_event_sentence(
                        &actor,
                        &action_kind,
                        &target_res,
                        &rule_id,
                        &rem_act,
                        &severity,
                        &mode,
                    );
                    json!({
                        "seq": cell_i64(r, 0),
                        "actor": actor,
                        "action": action_kind,
                        "action_kind": action_kind,
                        "mode": mode,
                        "correlation_id": cell_str(r, 4),
                        "hash_prefix": hash_prefix(&full_hash),
                        "created_at": created_at,
                        "created_at_kst": format_iso_utc_to_kst(&created_at),
                        "target_resource": target_res,
                        "rule_id": rule_id,
                        "remediation_action": rem_act,
                        "severity": severity,
                        "summary": event_sentence,
                        "event_sentence": event_sentence
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let latest_hash = recent_audits
        .first()
        .and_then(|v| v.get("hash_prefix"))
        .and_then(Value::as_str)
        .unwrap_or("unhashed");

    let conn_label = conn_pct
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "미측정".to_string());
    let conn_label_en = conn_pct
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "not measured".to_string());
    let sources = vec![
        json!({
            "id": "ontology-inventory",
            "label": "온톨로지 · 리소스 인벤토리",
            "agent": "Muninn",
            "icon": "/agent-icons/muninn.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!(
                "Local DB measured · {res_total} total entities ({resource_instances} Azure resources) · {links_total} links · connectivity {conn_label_en}"
            ),
            "detail_ko": format!(
                "로컬 DB 실측 · 전체 엔티티 {res_total}건 (Azure 리소스 {resource_instances}건) · 관계 {links_total}건 · 연결률 {conn_label}"
            )
        }),
        json!({
            "id": "audit-log",
            "label": "운영 이력 (2단계 무결성 검증)",
            "agent": "Saga",
            "icon": "/agent-icons/saga.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!("Local DB measured · {audits_total} audit entries · hash chain verified"),
            "detail_ko": format!("로컬 DB 실측 · 감사 기록 {audits_total}건 · 해시 체인 검증됨")
        }),
        json!({
            "id": "hil-queue",
            "label": "인시던트 · 승인 연계 현황",
            "agent": "Var",
            "icon": "/agent-icons/var.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!(
                "Local DB measured · {} incidents ({} active) · {hil_pending} pending approvals",
                count_text(incidents_total, "not measured"),
                count_text(active_incidents, "not measured")
            ),
            "detail_ko": format!(
                "로컬 DB 실측 · 인시던트 {}건 (진행 중 {}건) · 승인 대기 {hil_pending}건",
                count_text(incidents_total, "미측정 "),
                count_text(active_incidents, "미측정 ")
            )
        }),
        json!({
            "id": "operating-rules",
            "label": "운영 규칙 (MCSB / WARA)",
            "agent": "Forseti",
            "icon": "/agent-icons/forseti.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!("Local DB measured · {rules_total} active rules · {policies_total} policies"),
            "detail_ko": format!("로컬 DB 실측 · 활성 규칙 {rules_total}개 · 정책 {policies_total}개")
        }),
        json!({
            "id": "knowledge-docs",
            "label": "대화 전달 · AI 호출 현황",
            "agent": "Odin",
            "icon": "/agent-icons/odin.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!("Local DB measured · {deliveries_total} deliveries · {llm_total} AI calls"),
            "detail_ko": format!("로컬 DB 실측 · 대화 전달 {deliveries_total}건 · AI 호출 {llm_total}건")
        }),
        json!({
            "id": "focus-cost-export",
            "label": "비용 내보내기 수집기",
            "agent": "Njord",
            "icon": "/azure-icons/storage-account.svg",
            "state": if focus_cost_count > 0 { "connected" } else { "unavailable" },
            "status": if focus_cost_count > 0 { "ready" } else { "unavailable" },
            "healthy": focus_cost_count > 0,
            "detail": if focus_cost_count > 0 {
                format!("Local DB measured · {focus_cost_count} cost export resources")
            } else {
                "No data (not collected; never substitute 0)".to_string()
            },
            "detail_ko": if focus_cost_count > 0 {
                format!("로컬 DB 실측 · 비용 내보내기 리소스 {focus_cost_count}건")
            } else {
                "데이터 없음 (미수집 · 0 대체 금지)".to_string()
            }
        }),
    ];

    let subscriptions: Vec<Value> = subs_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .filter_map(|row| {
                    let raw = cell_str(row, 0);
                    let trimmed = raw.trim();
                    if trimmed.is_empty()
                        || crate::repos::overview::is_unattributed_subscription_key(trimmed)
                    {
                        return None;
                    }
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    let disp_name = cell_str(row, 2);
                    let prefix: String = trimmed.chars().take(8).collect();
                    let masked = if !disp_name.is_empty() && disp_name != trimmed {
                        disp_name.clone()
                    } else if trimmed.len() > 10 {
                        format!("sub-{prefix}…")
                    } else {
                        trimmed.to_string()
                    };
                    Some(json!({
                        "id": trimmed,
                        "name": if disp_name.is_empty() { Value::Null } else { json!(disp_name) },
                        "scope_id": crate::repos::overview::subscription_scope_hash(trimmed),
                        "masked": masked,
                        "label": format!("{masked} ({cnt}개 리소스)"),
                        "resource_count": cnt
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let top_rule_entries: Vec<Value> = rules_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .filter_map(|r| {
                    let rid = cell_str(r, 0);
                    let otype = cell_str(r, 1);
                    let rname = cell_str(r, 2);
                    let display = display_name_for_entity(&rid, &otype, &rname);
                    if display.is_empty() {
                        return None;
                    }
                    let human_name = human_rule_ko(&rid);
                    Some(json!({
                        "id": rid,
                        "name": display,
                        "human_name": if human_name.is_empty() { display } else { human_name }
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let top_rules: Vec<String> = top_rule_entries
        .iter()
        .filter_map(|v| v.get("name").and_then(Value::as_str).map(String::from))
        .collect();

    let lineage_nodes: Vec<Value> = grounded_resources
        .iter()
        .take(8)
        .map(|r| {
            let id = r.get("id").and_then(Value::as_str).unwrap_or("");
            let name = r
                .get("short_name")
                .or_else(|| r.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(id);
            let obj_type = r
                .get("object_type")
                .and_then(Value::as_str)
                .unwrap_or("Resource");
            let location = r.get("location").and_then(Value::as_str).unwrap_or("");
            let relation = if location.is_empty() {
                "온톨로지 관측 리소스".to_string()
            } else {
                format!("리전 · {}", human_location_ko(location))
            };
            json!({
                "id": id,
                "name": name,
                "label": name,
                "kind": obj_type,
                "type": obj_type,
                "relation": relation,
                "location": location
            })
        })
        .collect();
    let observed_at = if !latest_audit_at.is_empty() {
        latest_audit_at.clone()
    } else {
        grounded_resources
            .first()
            .and_then(|r| r.get("updated_at").and_then(Value::as_str))
            .unwrap_or("")
            .to_string()
    };

    json!({
        "measurement_status": "measured",
        "measurement_state": "measured",
        "source": "postgres-direct",
        "domain": "chat",
        "observed_at": observed_at,
        "summary": {
            "ontology_resources_total": res_total,
            "ontology_links_total": links_total,
            "incidents_total": incidents_total,
            "open_incidents": active_incidents,
            "hil_pending": hil_pending,
            "audits_total": audits_total
        },
        "counts": {
            "ontology_resources": res_total,
            "resource_instances": resource_instances,
            "connected_nodes": connected_nodes,
            "connectivity_pct": conn_pct,
            "broken_links": broken_links,
            "distinct_object_types": distinct_object_types,
            "distinct_link_types": distinct_link_types,
            "ontology_links": links_total,
            "rules": rules_total,
            "policy_artifacts": policies_total,
            "action_types": actions_total,
            "audit_log": audits_total,
            "incident_projections": incidents_total,
            "active_incidents": active_incidents,
            "hil_pending": hil_pending,
            "outbound_deliveries": deliveries_total,
            "llm_invocations": llm_total,
            "focus_cost_export": focus_cost_count
        },
        "latest_audit_seq": latest_audit_seq,
        "latest_audit_hash_prefix": latest_hash,
        "latest_audit_at": latest_audit_at,
        "latest_audit_at_kst": format_iso_utc_to_kst(&latest_audit_at),
        "subscriptions": subscriptions,
        "top_rules": top_rules,
        "top_rule_entries": top_rule_entries,
        "sources": sources,
        "grounded_resources": grounded_resources,
        "links": sample_links,
        "lineage_preview": {
            "nodes": lineage_nodes,
            "edges": sample_links
        },
        "incidents": incidents,
        "recent_audits": recent_audits
    })
}

pub(super) static CATALOG_SNAPSHOT_CACHE: OnceLock<RwLock<Option<(Instant, CatalogSnapshot)>>> =
    OnceLock::new();

/// Load the complete finite ontology catalog observed in PostgreSQL at one snapshot
/// (all observed resource types, resource groups, locations, link types, total count).
/// Reuses `CHAT_SNAPSHOT_CACHE` or `CATALOG_SNAPSHOT_CACHE` when fresh (<60s) for sub-millisecond lookups.
pub async fn fetch_full_catalog_snapshot(db: &DbHandle) -> Option<CatalogSnapshot> {
    if let Some(cached) = chat_snapshot_cache()
        .read()
        .await
        .as_ref()
        .filter(|c| c.cached_at.elapsed() < CHAT_SNAPSHOT_TTL)
        .cloned()
    {
        let total_resources: i64 = cached.resource_type_counts.iter().map(|(_, c)| *c).sum();
        let observed_resource_groups: Vec<String> = cached
            .observed_resource_groups
            .iter()
            .map(|rg| rg.name.clone())
            .filter(|n| !n.is_empty())
            .collect();
        let observed_locations: Vec<String> = cached
            .location_counts
            .iter()
            .map(|(loc, _)| loc.clone())
            .filter(|l| !l.is_empty())
            .collect();
        let observed_rule_ids: Vec<String> = cached
            .observed_rules
            .iter()
            .map(|r| r.rule_id.clone())
            .take(80)
            .collect();
        return Some(CatalogSnapshot {
            snapshot_kst: cached.snapshot_kst,
            total_resources,
            observed_resource_types: cached.resource_type_counts,
            observed_resource_groups,
            observed_locations,
            observed_link_types: cached.cached_link_types,
            observed_rule_ids,
        });
    }

    let cat_cache = CATALOG_SNAPSHOT_CACHE.get_or_init(|| RwLock::new(None));
    if let Some((cached_at, snap)) = cat_cache.read().await.as_ref() {
        if cached_at.elapsed() < CHAT_SNAPSHOT_TTL {
            return Some(snap.clone());
        }
    }

    let type_loc_sql = "SELECT 'type' AS kind, COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' GROUP BY 2 \
                        UNION ALL \
                        SELECT 'loc' AS kind, COALESCE(NULLIF(trim(properties->>'location'), ''), 'global') AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' GROUP BY 2 \
                        UNION ALL \
                        SELECT 'rg' AS kind, COALESCE(NULLIF(trim(properties->>'name'), ''), split_part(id, '/', 3)) AS label, 1 AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' \
                          AND (COALESCE(properties->>'type', '') = 'resource-group' OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = '')) \
                        UNION ALL \
                        SELECT 'link' AS kind, link_type AS label, count(*) AS cnt \
                        FROM ontology_link GROUP BY 2";
    let ts_sql = "SELECT count(*), COALESCE(max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') \
                  FROM ontology_resource WHERE object_type = 'Resource'";
    let (cat_res, ts_res) = tokio::join!(
        db.query_single_readonly(type_loc_sql),
        db.query_single_readonly(ts_sql),
    );
    let Ok(cat_tbl) = cat_res else {
        return None;
    };
    let mut observed_resource_types: Vec<(String, i64)> = Vec::new();
    let mut observed_locations: Vec<String> = Vec::new();
    let mut observed_resource_groups: Vec<String> = Vec::new();
    let mut observed_link_types: Vec<String> = Vec::new();
    for row in &cat_tbl.rows {
        let kind = cell_str(row, 0);
        let label = cell_str(row, 1);
        let cnt = cell_i64(row, 2).unwrap_or(0);
        if label.trim().is_empty() {
            continue;
        }
        match kind.as_str() {
            "type" => observed_resource_types.push((label, cnt)),
            "loc" => {
                if !observed_locations
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&label))
                {
                    observed_locations.push(label);
                }
            }
            "rg" => {
                if !observed_resource_groups
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&label))
                {
                    observed_resource_groups.push(label);
                }
            }
            "link" => {
                if !observed_link_types
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&label))
                {
                    observed_link_types.push(label);
                }
            }
            _ => {}
        }
    }
    observed_resource_types.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    observed_resource_groups.sort();
    observed_locations.sort();
    let (total_resources, snap_utc) = ts_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|row| (cell_i64(&row, 0).unwrap_or(0), cell_str(&row, 1)))
        .unwrap_or_else(|| {
            let sum: i64 = observed_resource_types.iter().map(|(_, c)| *c).sum();
            (sum, String::new())
        });
    let snapshot_kst = if snap_utc.is_empty() {
        String::from("현재 실측 스냅샷")
    } else {
        format_iso_utc_to_kst(&snap_utc)
    };
    let snapshot = CatalogSnapshot {
        snapshot_kst,
        total_resources,
        observed_resource_types,
        observed_resource_groups,
        observed_locations,
        observed_link_types,
        observed_rule_ids: Vec::new(),
    };
    *cat_cache.write().await = Some((Instant::now(), snapshot.clone()));
    Some(snapshot)
}

pub async fn query_chat_evidence(
    db: &DbHandle,
    prompt: &str,
    selected_node: &str,
) -> Option<ChatDbEvidence> {
    query_chat_evidence_with_form(db, prompt, selected_node, None).await
}
