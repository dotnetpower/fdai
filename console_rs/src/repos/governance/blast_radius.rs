//! Governance blast-radius graph query and meta-node filtering.

#[allow(unused_imports)]
use super::*;

const BLAST_NON_RESOURCE_OBJECT_TYPES_SQL: &str = "'ResourceType','ResourceClass','Property','Change','CausalHypothesis','CostObservation','BenchmarkValidation','DiagnosticMechanism','FrameworkControl','PolicyArtifact','Rule','Framework','ControlObjective','RuleObjectiveBinding','SignalType','ActionType','ReviewCase','ReviewCheck','EvidenceArtifact','AuditEvent','Conversation','ConversationTurn'";

/// Links whose `from` end refers to, runs on, or sends to the `to` end. A change of the `to` end
/// affects the `from` end, and not the reverse: a workload does not affect the registry it uses.
const IMPACT_TO_HOLDER: &[&str] = &[
    "attached_to",
    "calls_llm",
    "depends_on",
    "emits_to",
    "kubernetes_backed_by",
    "kubernetes_hosted_on",
    "kubernetes_owned_by",
    "kubernetes_scheduled_on",
    "routes_to",
    "runtime_calls",
    "workload_depends_on",
    "workload_runs_on",
];

/// Whether a change of the `to` end of the link affects its `from` end only.
pub(crate) fn impact_runs_to_holder(link_type: &str) -> bool {
    IMPACT_TO_HOLDER.iter().any(|k| link_type.trim().eq_ignore_ascii_case(k))
}

/// Links whose two ends affect each other.
const IMPACT_BOTH_WAYS: &[&str] = &[
    "kubernetes_exposes_endpoint_slice",
    "kubernetes_exposes_endpoints",
    "kubernetes_selects",
    "peered_with",
];

/// Resources through which others are reached, so their change also affects what they route to.
const TRAFFIC_FRONT_TYPES: &[&str] = &[
    "kubernetes.endpoint-slice",
    "kubernetes.ingress",
    "network.application-gateway",
    "network.load-balancer",
];

/// `WITH` items that end in `directed_edges(src_id, dst_id, link_type)`: a change of `src_id`
/// directly affects `dst_id`.
///
/// `contains` leads from the container to its content only, because a change must not climb to a
/// scope and fan out into unrelated siblings. Link types that carry evidence, classification, or
/// authorization scope are left out: they say nothing about what a change breaks.
fn impact_edges_sql() -> String {
    let list = |names: &[&str]| format!("'{}'", names.join("','"));
    let (to_holder, both) = (list(IMPACT_TO_HOLDER), list(IMPACT_BOTH_WAYS));
    let fronts = list(TRAFFIC_FRONT_TYPES);
    let node_type = |alias: &str| {
        format!(
            "lower(COALESCE({alias}.properties->>'type', {alias}.properties->>'resource_type', {alias}.object_type))"
        )
    };
    let (from_type, to_type) = (node_type("rf"), node_type("rt"));
    // A role assignment carries the permissions of the identity it is attached to.
    let grants = "link_type = 'attached_to' AND from_type = 'authorization.role-assignment'";
    format!(
        "valid_links AS ( \
            SELECT l.from_id, l.to_id, lower(l.link_type) AS link_type, \
                   {from_type} AS from_type, {to_type} AS to_type \
            FROM ontology_link l \
            JOIN ontology_resource rf ON rf.id = l.from_id \
            JOIN ontology_resource rt ON rt.id = l.to_id \
            WHERE lower(l.link_type) IN ('contains', {to_holder}, {both}) \
              AND rf.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND rt.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(rf.properties->>'type', rf.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(rt.properties->>'type', rt.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
         ), \
         directed_edges AS ( \
            SELECT from_id AS src_id, to_id AS dst_id, link_type \
            FROM valid_links \
            WHERE link_type IN ('contains', {both}) \
               OR ({grants}) \
               OR (link_type = 'routes_to' AND from_type IN ({fronts})) \
               OR (link_type = 'attached_to' AND from_type = 'network.private-endpoint' \
                   AND to_type NOT LIKE 'network.%') \
            UNION ALL \
            SELECT to_id AS src_id, from_id AS dst_id, link_type \
            FROM valid_links \
            WHERE link_type IN ({to_holder}, {both}) AND NOT ({grants}) \
         )"
    )
}

pub(super) fn is_blast_radius_meta_node(
    object_type: &str,
    resource_type: &str,
    link_type: &str,
) -> bool {
    let ot = object_type.trim();
    let rt = resource_type.trim();
    let lt = link_type.trim();
    let is_non_res_ot = [
        "ResourceType",
        "ResourceClass",
        "Property",
        "Change",
        "CausalHypothesis",
        "CostObservation",
        "BenchmarkValidation",
        "DiagnosticMechanism",
        "FrameworkControl",
        "PolicyArtifact",
        "Rule",
        "Framework",
        "ControlObjective",
        "RuleObjectiveBinding",
        "SignalType",
        "ActionType",
        "ReviewCase",
        "ReviewCheck",
        "EvidenceArtifact",
        "AuditEvent",
        "Conversation",
        "ConversationTurn",
    ]
    .iter()
    .any(|k| ot.eq_ignore_ascii_case(k) || rt.eq_ignore_ascii_case(k));
    let carries_impact = lt.eq_ignore_ascii_case("contains")
        || IMPACT_TO_HOLDER
            .iter()
            .chain(IMPACT_BOTH_WAYS)
            .any(|k| lt.eq_ignore_ascii_case(k));
    is_non_res_ot || !carries_impact
}

pub async fn fetch_blast_radius(db: &DbHandle, target: Option<&str>, hop: Option<usize>) -> Value {
    let max_hop = hop.unwrap_or(3).clamp(1, 3);
    let impact_edges = impact_edges_sql();

    let target_sql = match clean_opt(target) {
        Some(t) => {
            let exact = pg_quote_literal(t);
            let pat = quote_like_contains(t);
            format!(
                "SELECT id, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), \
                 COALESCE(properties->>'location', ''), \
                 COALESCE(properties->>'azure_type', properties->>'provider_type', ''), \
                 COALESCE(object_type, 'Resource') \
                 FROM ontology_resource \
                 WHERE object_type <> 'ResourceType' \
                   AND COALESCE(properties->>'type', object_type) <> 'ResourceType' \
                   AND (id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\') \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                 LIMIT 1"
            )
        }
        None => format!(
            "WITH {impact_edges} \
             SELECT r.id, COALESCE(r.properties->>'name', r.id), COALESCE(r.properties->>'type', r.object_type), \
             COALESCE(r.properties->>'location', ''), \
             COALESCE(r.properties->>'azure_type', r.properties->>'provider_type', ''), \
             COALESCE(r.object_type, 'Resource') \
             FROM ontology_resource r \
             JOIN directed_edges e ON e.src_id = r.id AND e.dst_id <> r.id \
             WHERE r.object_type = 'Resource' \
             GROUP BY r.id, r.properties, r.object_type \
             ORDER BY count(DISTINCT e.dst_id) DESC, r.id \
             LIMIT 1"
        ),
    };

    let cand_sql = format!(
        "WITH {impact_edges} \
         SELECT r.id, COALESCE(r.properties->>'name', r.id), \
         COALESCE(r.properties->>'type', r.object_type), count(DISTINCT e.dst_id) AS deg, \
         COALESCE(r.properties->>'azure_type', r.properties->>'provider_type', ''), \
         COALESCE(r.object_type, 'Resource') \
         FROM ontology_resource r \
         JOIN directed_edges e ON e.src_id = r.id AND e.dst_id <> r.id \
         WHERE r.object_type = 'Resource' \
         GROUP BY r.id, r.properties, r.object_type \
         ORDER BY deg DESC, r.id LIMIT 12"
    );

    let (t_res, c_res) = tokio::join!(
        db.query_single_readonly(&target_sql),
        db.query_single_readonly(&cand_sql),
    );
    let Ok(tq) = t_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let candidates: Vec<Value> = c_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let rtype = cell_str(row, 2);
                    let ptype = cell_str(row, 4);
                    let ot = cell_str(row, 5);
                    let icon = crate::repos::overview::resource_icon_for(&rtype, &ptype, &ot);
                    json!({
                        "id": cell_str(row, 0),
                        "name": cell_str(row, 1),
                        "resource_type": rtype,
                        "icon": icon,
                        "degree": cell_i64(row, 3),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let Some(t_row) = tq.rows.first() else {
        return json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "target": target,
            "max_hop": max_hop,
            "hop_1": 0,
            "hop_2": 0,
            "hop_3": 0,
            "affected_resources": [],
            "edges": [],
            "type_breakdown": [],
            "candidates": candidates
        });
    };

    let target_id = cell_str(t_row, 0);
    let target_name = cell_str(t_row, 1);
    let target_type = cell_str(t_row, 2);
    let target_loc = cell_str(t_row, 3);
    let target_ptype = cell_str(t_row, 4);
    let target_ot = cell_str(t_row, 5);
    let target_icon =
        crate::repos::overview::resource_icon_for(&target_type, &target_ptype, &target_ot);
    let q_tid = pg_quote_literal(&target_id);
    let target_is_subscription = target_type.eq_ignore_ascii_case("subscription")
        || target_type.to_ascii_lowercase().ends_with("/subscriptions")
        || (!target_id.contains('/') && target_id.to_ascii_lowercase().starts_with("scope-"));
    let parent_prio_sql = sql_ontology_resource_priority_case(
        "COALESCE(rp.properties->>'type', rp.properties->>'resource_type', rp.object_type, '')",
        target_is_subscription,
    );

    let cte_sql = format!(
        "WITH \
         {impact_edges}, \
         h1 AS ( \
            SELECT DISTINCT ON (e.dst_id) \
                   e.dst_id AS node_id, \
                   {q_tid}::text AS parent_id, \
                   e.link_type AS via_link \
            FROM directed_edges e \
            WHERE e.src_id = {q_tid} \
              AND e.dst_id <> {q_tid} \
            ORDER BY e.dst_id, \
                     CASE WHEN lower(e.link_type) = 'depends_on' THEN 0 \
                          WHEN lower(e.link_type) = 'attached_to' THEN 1 \
                          WHEN lower(e.link_type) = 'contains' THEN 2 \
                          ELSE 3 END, \
                     e.link_type ASC \
         ), \
         h2 AS ( \
            SELECT DISTINCT ON (e.dst_id) \
                   e.dst_id AS node_id, \
                   h1.node_id AS parent_id, \
                   e.link_type AS via_link \
            FROM h1 \
            JOIN directed_edges e ON e.src_id = h1.node_id \
            JOIN ontology_resource rp ON rp.id = h1.node_id \
            WHERE e.dst_id <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = e.dst_id) \
            ORDER BY e.dst_id, \
                     CASE WHEN lower(e.link_type) = 'contains' THEN 0 \
                          WHEN lower(e.link_type) = 'depends_on' THEN 1 \
                          WHEN lower(e.link_type) = 'attached_to' THEN 2 \
                          ELSE 3 END, \
                     {parent_prio_sql} ASC, \
                     h1.node_id ASC \
         ), \
         h3 AS ( \
            SELECT DISTINCT ON (e.dst_id) \
                   e.dst_id AS node_id, \
                   h2.node_id AS parent_id, \
                   e.link_type AS via_link \
            FROM h2 \
            JOIN directed_edges e ON e.src_id = h2.node_id \
            JOIN ontology_resource rp ON rp.id = h2.node_id \
            WHERE e.dst_id <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = e.dst_id) \
              AND NOT EXISTS (SELECT 1 FROM h2 x WHERE x.node_id = e.dst_id) \
            ORDER BY e.dst_id, \
                     CASE WHEN lower(e.link_type) = 'contains' THEN 0 \
                          WHEN lower(e.link_type) = 'depends_on' THEN 1 \
                          WHEN lower(e.link_type) = 'attached_to' THEN 2 \
                          ELSE 3 END, \
                     {parent_prio_sql} ASC, \
                     h2.node_id ASC \
         ), \
         best AS ( \
            SELECT node_id, parent_id, 1 AS hop, via_link FROM h1 \
            UNION ALL \
            SELECT node_id, parent_id, 2 AS hop, via_link FROM h2 WHERE {max_hop} >= 2 \
            UNION ALL \
            SELECT node_id, parent_id, 3 AS hop, via_link FROM h3 WHERE {max_hop} >= 3 \
         )"
    );

    // The sample below names some resources of each step only, so the subscriptions are counted here.
    let counts_sql = format!(
        "{cte_sql} \
         SELECT CASE WHEN node_id LIKE 'scope-%' THEN split_part(node_id, '/', 1) ELSE '' END, \
            count(*) FILTER (WHERE hop = 1), \
            count(*) FILTER (WHERE hop = 2), \
            count(*) FILTER (WHERE hop = 3) \
         FROM best GROUP BY 1"
    );
    let blast_prio_sql = sql_ontology_resource_priority_case(
        "COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type, '')",
        target_is_subscription,
    );
    let sample_sql = format!(
        "{cte_sql}, ranked AS ( \
            SELECT b.node_id, b.parent_id, b.hop, b.via_link, \
                   COALESCE(r.object_type, 'Resource') AS ot, \
                   COALESCE(r.properties->>'type', r.object_type, 'Resource') AS rtype, \
                   COALESCE(r.properties->>'azure_type', r.properties->>'provider_type', '') AS ptype, \
                   COALESCE(r.properties::text, '{{}}') AS props_txt, \
                   COALESCE(rp.properties->>'name', b.parent_id) AS parent_name, \
                   ROW_NUMBER() OVER ( \
                       PARTITION BY b.hop \
                       ORDER BY {blast_prio_sql} ASC, \
                       b.node_id ASC \
                   ) AS rn \
            FROM best b \
            JOIN ontology_resource r ON r.id = b.node_id \
            LEFT JOIN ontology_resource rp ON rp.id = b.parent_id \
            WHERE r.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(r.properties->>'type', r.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
         ), \
         core_pick AS ( \
            SELECT node_id FROM ranked WHERE rn <= 45 \
         ), \
         parent_h2_pick AS ( \
            SELECT DISTINCT r.parent_id AS node_id \
            FROM ranked r \
            WHERE r.hop = 3 AND r.node_id IN (SELECT node_id FROM core_pick) \
         ), \
         parent_h1_pick AS ( \
            SELECT DISTINCT r.parent_id AS node_id \
            FROM ranked r \
            WHERE r.hop = 2 AND ( \
                r.node_id IN (SELECT node_id FROM core_pick) \
                OR r.node_id IN (SELECT node_id FROM parent_h2_pick) \
            ) \
         ), \
         final_ids AS ( \
            SELECT node_id FROM core_pick \
            UNION \
            SELECT node_id FROM parent_h2_pick \
            UNION \
            SELECT node_id FROM parent_h1_pick \
         ) \
         SELECT k.node_id, k.hop, k.via_link, k.ot, k.rtype, k.props_txt, k.parent_id, k.parent_name, k.ptype \
         FROM ranked k \
         WHERE k.node_id IN (SELECT node_id FROM final_ids) \
         ORDER BY k.hop ASC, k.rn ASC"
    );
    let breakdown_sql = format!(
        "{cte_sql} \
         SELECT COALESCE(r.properties->>'type', r.object_type, 'Resource') AS rtype, \
                b.hop, \
                count(*) AS cnt \
         FROM best b \
         JOIN ontology_resource r ON r.id = b.node_id \
         WHERE r.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
           AND COALESCE(r.properties->>'type', r.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
         GROUP BY 1, 2 \
         ORDER BY b.hop ASC, cnt DESC, rtype ASC \
         LIMIT 60"
    );

    let (cnt_res, bq_res, brk_res) = tokio::join!(
        db.query_single_readonly(&counts_sql),
        db.query_single_readonly(&sample_sql),
        db.query_single_readonly(&breakdown_sql),
    );
    let (Ok(cnt_q), Ok(bq)) = (cnt_res, bq_res) else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let count = |row: &[Option<String>], column| cell_i64(row, column).unwrap_or(0).max(0) as usize;
    let [hop_1, hop_2, hop_3] =
        [1, 2, 3].map(|hop| cnt_q.rows.iter().map(|row| count(row, hop)).sum::<usize>());
    let total_affected = hop_1 + hop_2 + hop_3;

    let target_sub = extract_subscription_scope_from_id(&target_id, &json!({}));
    let mut affected = Vec::with_capacity(bq.rows.len());
    let mut edges = Vec::with_capacity(bq.rows.len());
    let sub_counts: BTreeMap<String, usize> = cnt_q
        .rows
        .iter()
        .map(|row| (cell_str(row, 0), (1..=3).map(|hop| count(row, hop)).sum()))
        .filter(|(sub, _)| {
            !sub.is_empty() && !crate::repos::overview::is_unattributed_subscription_key(sub)
        })
        .collect();
    for row in &bq.rows {
        let nid = cell_str(row, 0);
        let h = cell_i64(row, 1).unwrap_or(1);
        let link_type = cell_str(row, 2);
        let ot = cell_str(row, 3);
        let rtype = cell_str(row, 4);
        if is_blast_radius_meta_node(&ot, &rtype, &link_type) {
            continue;
        }
        let props: Value = serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
        let parent_id = cell_str(row, 6);
        let parent_name = cell_str(row, 7);
        let ptype = cell_str(row, 8);
        let dname = resolve_ontology_display_name(&nid, &ot, &props);
        let sub_scope = extract_subscription_scope_from_id(&nid, &props);
        let icon = crate::repos::overview::resource_icon_for(&rtype, &ptype, &ot);
        edges.push(json!({
            "source": parent_id,
            "target": nid,
            "link_type": link_type,
            "hop": h,
        }));
        affected.push(json!({
            "id": nid,
            "parent_id": parent_id,
            "parent_name": parent_name,
            "hop": h,
            "link_type": link_type,
            "object_type": ot,
            "object_type_ko": ontology_type_label_ko(&ot),
            "name": dname,
            "display_name": dname,
            "resource_type": rtype,
            "icon": icon,
            "subscription_id": sub_scope,
        }));
    }
    let target_has_subscription = target_sub != "default-subscription"
        && !crate::repos::overview::is_unattributed_subscription_key(&target_sub);
    let affected_subscriptions: Vec<String> = sub_counts.keys().cloned().collect();
    let cross_subscription_impact = affected_subscriptions
        .iter()
        .any(|s| s != &target_sub && target_has_subscription)
        || affected_subscriptions.len() > 1;
    let affected_subscription_breakdown: Vec<Value> = sub_counts
        .into_iter()
        .map(|(sub, cnt)| json!({ "subscription_id": sub, "count": cnt }))
        .collect();

    let type_breakdown: Vec<Value> = brk_res
        .map(|r| {
            r.rows
                .iter()
                .filter_map(|row| {
                    let rtype = cell_str(row, 0);
                    if rtype.eq_ignore_ascii_case("ResourceType") {
                        return None;
                    }
                    Some(json!({
                        "resource_type": rtype,
                        "hop": cell_i64(row, 1).unwrap_or(1),
                        "count": cell_i64(row, 2).unwrap_or(0),
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let risk_class = if hop_1 >= 10 || (hop_1 + hop_2) >= 25 {
        "A3"
    } else if hop_1 >= 3 {
        "A2"
    } else {
        "A1"
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "target": target_name,
        "target_id": target_id,
        "target_type": target_type,
        "target_icon": target_icon,
        "target_location": target_loc,
        "target_subscription": target_sub,
        "max_hop": max_hop,
        "risk_class": risk_class,
        "hop_1": hop_1,
        "hop_2": hop_2,
        "hop_3": hop_3,
        "total_affected": total_affected,
        "cross_subscription_impact": cross_subscription_impact,
        "affected_subscriptions": affected_subscriptions,
        "affected_subscription_breakdown": affected_subscription_breakdown,
        "affected_resources_truncated": affected.len() < total_affected,
        "affected_resources": affected,
        "edges": edges,
        "type_breakdown": type_breakdown,
        "candidates": candidates
    })
}

#[cfg(test)]
#[path = "blast_radius_pg_tests.rs"]
mod pg_tests;
