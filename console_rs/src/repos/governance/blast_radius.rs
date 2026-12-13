//! Blast-radius graph traversal and bounded TTL cache for Domain 4 (`governance`).

use super::*;

fn blast_radius_cache() -> &'static tokio::sync::RwLock<
    std::collections::HashMap<String, (std::time::Instant, Value)>,
> {
    static CACHE: std::sync::OnceLock<
        tokio::sync::RwLock<std::collections::HashMap<String, (std::time::Instant, Value)>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::RwLock::new(std::collections::HashMap::new()))
}

pub async fn fetch_blast_radius(
    db: &DbHandle,
    target: Option<&str>,
    hop: Option<usize>,
) -> Value {
    let max_hop = hop.unwrap_or(3).clamp(1, 3);
    let clean_target = clean_opt(target);
    let cache_key = format!("{}|{max_hop}", clean_target.unwrap_or("*"));
    let ttl = std::time::Duration::from_secs(30);

    if db.is_configured() {
        let guard = blast_radius_cache().read().await;
        if let Some((stored_at, cached)) = guard.get(&cache_key) {
            if stored_at.elapsed() < ttl {
                return cached.clone();
            }
        }
    }

    let payload = fetch_blast_radius_uncached(db, clean_target, max_hop).await;
    if db.is_configured()
        && payload.get("measurement_status").and_then(Value::as_str) == Some("measured")
    {
        let mut guard = blast_radius_cache().write().await;
        guard.retain(|_, (ts, _)| ts.elapsed() < ttl);
        if guard.len() >= 64 {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, (ts, _))| *ts)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(cache_key, (std::time::Instant::now(), payload.clone()));
    }
    payload
}

async fn fetch_blast_radius_uncached(
    db: &DbHandle,
    target: Option<&str>,
    max_hop: usize,
) -> Value {
    let cand_sql = "WITH edges AS ( \
                        SELECT from_id AS rid, to_id AS peer FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                        UNION ALL \
                        SELECT to_id AS rid, from_id AS peer FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                    ) \
                    SELECT r.id, COALESCE(r.properties->>'name', r.id), \
                           COALESCE(r.properties->>'type', r.object_type), count(*) AS deg, \
                           COALESCE(r.properties->>'location', '') \
                    FROM edges e \
                    JOIN ontology_resource r ON r.id = e.rid \
                    JOIN ontology_resource r2 ON r2.id = e.peer \
                    WHERE r.object_type = 'Resource' \
                      AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
                      AND r2.object_type <> 'ResourceType' \
                      AND COALESCE(r2.properties->>'type', r2.object_type) <> 'ResourceType' \
                    GROUP BY r.id, r.properties, r.object_type \
                    ORDER BY deg DESC LIMIT 12";

    let (target_meta, candidates): (Option<(String, String, String, String)>, Vec<Value>) =
        if let Some(t) = target {
            let exact = pg_quote_literal(t);
            let pat = quote_like_contains(t);
            let target_sql = format!(
                "SELECT id, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), \
                 COALESCE(properties->>'location', '') \
                 FROM ontology_resource \
                 WHERE object_type <> 'ResourceType' \
                   AND COALESCE(properties->>'type', object_type) <> 'ResourceType' \
                   AND (id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\') \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                 LIMIT 1"
            );
            let (t_res, c_res) = tokio::join!(
                db.query_single_readonly(&target_sql),
                db.query_single_readonly(cand_sql),
            );
            let Ok(tq) = t_res else {
                return db.not_measured(
                    "governance",
                    "/api/v4/governance/blast-radius",
                    "postgres_unreachable",
                );
            };
            let cands = c_res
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
            let meta = tq.rows.first().map(|r| {
                (
                    cell_str(r, 0),
                    cell_str(r, 1),
                    cell_str(r, 2),
                    cell_str(r, 3),
                )
            });
            (meta, cands)
        } else {
            let Ok(cq) = db.query_single_readonly(cand_sql).await else {
                return db.not_measured(
                    "governance",
                    "/api/v4/governance/blast-radius",
                    "postgres_unreachable",
                );
            };
            let cands: Vec<Value> = cq
                .rows
                .iter()
                .map(|row| {
                    json!({
                        "id": cell_str(row, 0),
                        "name": cell_str(row, 1),
                        "resource_type": cell_str(row, 2),
                        "degree": cell_i64(row, 3),
                    })
                })
                .collect();
            let meta = cq.rows.first().map(|r| {
                (
                    cell_str(r, 0),
                    cell_str(r, 1),
                    cell_str(r, 2),
                    cell_str(r, 4),
                )
            });
            (meta, cands)
        };

    let Some((target_id, target_name, target_type, target_loc)) = target_meta else {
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
    let q_tid = pg_quote_literal(&target_id);

    let cte_sql = format!(
        "WITH \
         valid_links AS ( \
            SELECT l.from_id, l.to_id, l.link_type \
            FROM ontology_link l \
            JOIN ontology_resource rf ON rf.id = l.from_id \
            JOIN ontology_resource rt ON rt.id = l.to_id \
            WHERE l.link_type <> 'resource_classified_as' \
              AND rf.object_type <> 'ResourceType' \
              AND rt.object_type <> 'ResourceType' \
              AND COALESCE(rf.properties->>'type', rf.object_type) <> 'ResourceType' \
              AND COALESCE(rt.properties->>'type', rt.object_type) <> 'ResourceType' \
         ), \
         adj AS ( \
            SELECT from_id AS src, to_id AS dst, link_type FROM valid_links \
            UNION ALL \
            SELECT to_id AS src, from_id AS dst, link_type FROM valid_links \
         ), \
         h1 AS ( \
            SELECT dst AS node_id, min(link_type) AS via_link \
            FROM adj \
            WHERE src = {q_tid} AND dst <> {q_tid} \
            GROUP BY 1 \
         ), \
         h2 AS ( \
            SELECT a.dst AS node_id, min(a.link_type) AS via_link \
            FROM h1 \
            JOIN adj a ON a.src = h1.node_id \
            WHERE a.dst <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = a.dst) \
            GROUP BY 1 \
         ), \
         h3 AS ( \
            SELECT a.dst AS node_id, min(a.link_type) AS via_link \
            FROM h2 \
            JOIN adj a ON a.src = h2.node_id \
            WHERE a.dst <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = a.dst) \
              AND NOT EXISTS (SELECT 1 FROM h2 x WHERE x.node_id = a.dst) \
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
    let sample_sql = format!(
        "{cte_sql}, ranked AS ( \
            SELECT b.node_id, b.hop, b.via_link, \
                   COALESCE(r.object_type, 'Resource') AS ot, \
                   COALESCE(r.properties->>'type', r.object_type, 'Resource') AS rtype, \
                   COALESCE(r.properties::text, '{{}}') AS props_txt, \
                   ROW_NUMBER() OVER ( \
                       PARTITION BY b.hop \
                       ORDER BY CASE \
                           WHEN COALESCE(r.properties->>'type', '') ILIKE '%role-assignment%' \
                             OR COALESCE(r.properties->>'type', '') ILIKE '%roleassignment%' THEN 1 \
                           ELSE 0 \
                       END ASC, \
                       b.node_id ASC \
                   ) AS rn \
            FROM best b \
            JOIN ontology_resource r ON r.id = b.node_id \
            WHERE r.object_type <> 'ResourceType' \
              AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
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
         WHERE r.object_type <> 'ResourceType' \
           AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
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

    let mut affected = Vec::with_capacity(bq.rows.len());
    for row in &bq.rows {
        let nid = cell_str(row, 0);
        let h = cell_i64(row, 1).unwrap_or(1);
        let link_type = cell_str(row, 2);
        let ot = cell_str(row, 3);
        let rtype = cell_str(row, 4);
        if exemptions_and_gates_p1::is_blast_radius_meta_node(&ot, &rtype, &link_type) {
            continue;
        }
        let props: Value =
            serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
        let dname = resolve_ontology_display_name(&nid, &ot, &props);
        affected.push(json!({
            "id": nid,
            "hop": h,
            "link_type": link_type,
            "object_type": ot,
            "object_type_ko": ontology_type_label_ko(&ot),
            "name": dname,
            "display_name": dname,
            "resource_type": rtype,
        }));
    }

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
        "max_hop": max_hop,
        "risk_class": risk_class,
        "hop_1": hop_1,
        "hop_2": hop_2,
        "hop_3": hop_3,
        "total_affected": total_affected,
        "affected_resources": affected,
        "type_breakdown": type_breakdown,
        "candidates": candidates
    })
}
