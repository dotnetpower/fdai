//! Governance blast-radius graph query and meta-node filtering.

#[allow(unused_imports)]
use super::*;

const BLAST_NON_RESOURCE_OBJECT_TYPES_SQL: &str = "'ResourceType','ResourceClass','Property','Change','CausalHypothesis','CostObservation','BenchmarkValidation','DiagnosticMechanism','FrameworkControl','PolicyArtifact','Rule','Framework','ControlObjective','RuleObjectiveBinding','SignalType','ActionType','ReviewCase','ReviewCheck','EvidenceArtifact','AuditEvent','Conversation','ConversationTurn'";

const BLAST_EXCLUDED_LINK_TYPES_SQL: &str = "'resource_classified_as','change_targets_resource','evidence_refutes_hypothesis','evidence_supports_hypothesis','hypothesis_explains_finding','hypothesis_claims_change','hypothesis_claims_experiment','cost_observation_targets_resource','diagnostic_finding_affects_resource','drift_finding_affects_resource'";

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
    let is_excluded_lt = [
        "resource_classified_as",
        "change_targets_resource",
        "evidence_refutes_hypothesis",
        "evidence_supports_hypothesis",
        "hypothesis_explains_finding",
        "hypothesis_claims_change",
        "hypothesis_claims_experiment",
        "cost_observation_targets_resource",
        "diagnostic_finding_affects_resource",
        "drift_finding_affects_resource",
    ]
    .iter()
    .any(|k| lt.eq_ignore_ascii_case(k));
    is_non_res_ot || is_excluded_lt
}

pub async fn fetch_blast_radius(db: &DbHandle, target: Option<&str>, hop: Option<usize>) -> Value {
    let max_hop = hop.unwrap_or(3).clamp(1, 3);

    let target_sql = match clean_opt(target) {
        Some(t) => {
            let exact = pg_quote_literal(t);
            let pat = quote_like_contains(t);
            format!(
                "SELECT id, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), \
                 COALESCE(properties->>'location', '') \
                 FROM ontology_resource \
                 WHERE object_type <> 'ResourceType' \
                   AND COALESCE(properties->>'type', object_type) <> 'ResourceType' \
                   AND (id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\') \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                 LIMIT 1"
            )
        }
        None => format!(
            "SELECT r.id, COALESCE(r.properties->>'name', r.id), COALESCE(r.properties->>'type', r.object_type), \
             COALESCE(r.properties->>'location', '') \
             FROM ontology_resource r \
             JOIN ontology_link l ON (l.from_id = r.id OR l.to_id = r.id) AND l.link_type NOT IN ({BLAST_EXCLUDED_LINK_TYPES_SQL}) \
             JOIN ontology_resource r2 ON r2.id = CASE WHEN l.from_id = r.id THEN l.to_id ELSE l.from_id END \
             WHERE r.object_type = 'Resource' \
               AND COALESCE(r.properties->>'type', r.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
               AND r2.object_type = 'Resource' \
               AND COALESCE(r2.properties->>'type', r2.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
             GROUP BY r.id, r.properties, r.object_type \
             ORDER BY count(DISTINCT r2.id) DESC \
             LIMIT 1"
        ),
    };

    let cand_sql = format!(
        "SELECT r.id, COALESCE(r.properties->>'name', r.id), \
         COALESCE(r.properties->>'type', r.object_type), count(DISTINCT r2.id) AS deg \
         FROM ontology_resource r \
         JOIN ontology_link l ON (l.from_id = r.id OR l.to_id = r.id) AND l.link_type NOT IN ({BLAST_EXCLUDED_LINK_TYPES_SQL}) \
         JOIN ontology_resource r2 ON r2.id = CASE WHEN l.from_id = r.id THEN l.to_id ELSE l.from_id END \
         WHERE r.object_type = 'Resource' \
           AND COALESCE(r.properties->>'type', r.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
           AND r2.object_type = 'Resource' \
           AND COALESCE(r2.properties->>'type', r2.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
         GROUP BY r.id, r.properties, r.object_type \
         ORDER BY deg DESC LIMIT 12"
    );

    let (t_res, c_res) = tokio::join!(
        db.query_single_readonly(&target_sql),
        db.query_single_readonly(&cand_sql),
    );
    let Ok(tq) = t_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let candidates: Vec<Value> = c_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "id": cell_str(row, 0),
                        "name": cell_str(row, 1),
                        "resource_type": cell_str(row, 2),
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
            "type_breakdown": [],
            "candidates": candidates
        });
    };

    let target_id = cell_str(t_row, 0);
    let target_name = cell_str(t_row, 1);
    let target_type = cell_str(t_row, 2);
    let target_loc = cell_str(t_row, 3);
    let q_tid = pg_quote_literal(&target_id);

    let cte_sql = format!(
        "WITH \
         valid_links AS ( \
            SELECT l.from_id, l.to_id, l.link_type \
            FROM ontology_link l \
            JOIN ontology_resource rf ON rf.id = l.from_id \
            JOIN ontology_resource rt ON rt.id = l.to_id \
            WHERE l.link_type NOT IN ({BLAST_EXCLUDED_LINK_TYPES_SQL}) \
              AND rf.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND rt.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(rf.properties->>'type', rf.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(rt.properties->>'type', rt.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
         ), \
         h1 AS ( \
            SELECT CASE WHEN from_id = {q_tid} THEN to_id ELSE from_id END AS node_id, \
                   min(link_type) AS via_link \
            FROM valid_links \
            WHERE from_id = {q_tid} OR to_id = {q_tid} \
            GROUP BY 1 \
         ), \
         h2 AS ( \
            SELECT CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END AS node_id, \
                   min(l.link_type) AS via_link \
            FROM h1 \
            JOIN valid_links l ON l.from_id = h1.node_id OR l.to_id = h1.node_id \
            WHERE CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END) \
            GROUP BY 1 \
         ), \
         h3 AS ( \
            SELECT CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END AS node_id, \
                   min(l.link_type) AS via_link \
            FROM h2 \
            JOIN valid_links l ON l.from_id = h2.node_id OR l.to_id = h2.node_id \
            WHERE CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END) \
              AND NOT EXISTS (SELECT 1 FROM h2 x WHERE x.node_id = CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END) \
            GROUP BY 1 \
         ), \
         best AS ( \
            SELECT node_id, 1 AS hop, via_link FROM h1 \
            UNION ALL \
            SELECT node_id, 2 AS hop, via_link FROM h2 WHERE {max_hop} >= 2 \
            UNION ALL \
            SELECT node_id, 3 AS hop, via_link FROM h3 WHERE {max_hop} >= 3 \
         )"
    );

    let counts_sql = format!(
        "{cte_sql} \
         SELECT \
            count(*) FILTER (WHERE hop = 1), \
            count(*) FILTER (WHERE hop = 2), \
            count(*) FILTER (WHERE hop = 3) \
         FROM best"
    );
    let target_is_subscription = target_type.eq_ignore_ascii_case("subscription")
        || target_type.to_ascii_lowercase().ends_with("/subscriptions")
        || (!target_id.contains('/') && target_id.to_ascii_lowercase().starts_with("scope-"));
    let blast_prio_sql = sql_ontology_resource_priority_case(
        "COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type, '')",
        target_is_subscription,
    );
    let sample_sql = format!(
        "{cte_sql}, ranked AS ( \
            SELECT b.node_id, b.hop, b.via_link, \
                   COALESCE(r.object_type, 'Resource') AS ot, \
                   COALESCE(r.properties->>'type', r.object_type, 'Resource') AS rtype, \
                   COALESCE(r.properties::text, '{{}}') AS props_txt, \
                   ROW_NUMBER() OVER ( \
                       PARTITION BY b.hop \
                       ORDER BY {blast_prio_sql} ASC, \
                       b.node_id ASC \
                   ) AS rn \
            FROM best b \
            JOIN ontology_resource r ON r.id = b.node_id \
            WHERE r.object_type NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
              AND COALESCE(r.properties->>'type', r.object_type) NOT IN ({BLAST_NON_RESOURCE_OBJECT_TYPES_SQL}) \
         ) \
         SELECT k.node_id, k.hop, k.via_link, k.ot, k.rtype, k.props_txt \
         FROM ranked k \
         WHERE k.rn <= 45 \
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
            "/api/v4/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let cnt_row = cnt_q.rows.first();
    let hop_1 = cnt_row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0) as usize;
    let hop_2 = cnt_row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0) as usize;
    let hop_3 = cnt_row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0) as usize;
    let total_affected = hop_1 + hop_2 + hop_3;

    let target_sub = extract_subscription_scope_from_id(&target_id, &json!({}));
    let mut affected = Vec::with_capacity(bq.rows.len());
    let mut sub_counts: BTreeMap<String, usize> = BTreeMap::new();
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
        let dname = resolve_ontology_display_name(&nid, &ot, &props);
        let sub_scope = extract_subscription_scope_from_id(&nid, &props);
        if !sub_scope.is_empty() && sub_scope != "default-subscription" {
            *sub_counts.entry(sub_scope.clone()).or_insert(0) += 1;
        }
        affected.push(json!({
            "id": nid,
            "hop": h,
            "link_type": link_type,
            "object_type": ot,
            "object_type_ko": ontology_type_label_ko(&ot),
            "name": dname,
            "display_name": dname,
            "resource_type": rtype,
            "subscription_id": sub_scope,
        }));
    }
    let affected_subscriptions: Vec<String> = sub_counts.keys().cloned().collect();
    let cross_subscription_impact = affected_subscriptions
        .iter()
        .any(|s| s != &target_sub && target_sub != "default-subscription")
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
        "affected_resources": affected,
        "type_breakdown": type_breakdown,
        "candidates": candidates
    })
}
