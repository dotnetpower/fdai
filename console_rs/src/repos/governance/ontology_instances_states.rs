//! Submodule `ontology_instances_states` split from `repos::governance::ontology_graph`
//! for SRP compliance (2,000-line ceiling).

#[allow(unused_imports)]
use super::*;

pub async fn fetch_ontology_instances_states(db: &DbHandle) -> Value {
    let by_type_sql = "SELECT object_type, count(*) \
                       FROM ontology_resource \
                       GROUP BY 1 ORDER BY 2 DESC LIMIT 120";
    let totals_sql = "WITH linked AS MATERIALIZED ( \
            SELECT from_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
            UNION SELECT to_id FROM ontology_link WHERE link_type <> 'resource_classified_as') \
        SELECT \
        (SELECT count(*) FROM ontology_object_type), \
        (SELECT count(*) FROM ontology_link_type), \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM ontology_resource r WHERE r.id IN (SELECT nid FROM linked)), \
        (SELECT count(*) FROM ontology_resource r WHERE r.object_type = 'Resource'), \
        (SELECT count(*) FROM ontology_resource r WHERE r.object_type = 'Resource' AND r.id IN (SELECT nid FROM linked)), \
        (SELECT count(*) FROM ontology_link l LEFT JOIN ontology_resource rf ON rf.id = l.from_id LEFT JOIN ontology_resource rt ON rt.id = l.to_id WHERE rf.id IS NULL OR rt.id IS NULL), \
        (SELECT COALESCE(sum(cnt - 1), 0) FROM (SELECT from_id, to_id, link_type, count(*) AS cnt FROM ontology_link GROUP BY 1, 2, 3 HAVING count(*) > 1) dup)";

    let isolated_by_type_sql = "WITH linked AS ( \
                                    SELECT from_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                                    UNION \
                                    SELECT to_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                                ) \
                                SELECT whole.object_type, whole.n - COALESCE(joined.n, 0) \
                                FROM (SELECT object_type, count(*) AS n FROM ontology_resource GROUP BY 1) whole \
                                LEFT JOIN (SELECT r.object_type, count(*) AS n FROM linked l \
                                  JOIN ontology_resource r ON r.id = l.nid GROUP BY 1) joined USING (object_type) \
                                WHERE whole.n > COALESCE(joined.n, 0) ORDER BY 2 DESC, 1 ASC LIMIT 12";

    let (types_res, totals_res, iso_types_res) = tokio::join!(
        db.query_single_readonly(by_type_sql),
        db.query_single_readonly(totals_sql),
        db.query_single_readonly(isolated_by_type_sql),
    );
    let (Ok(tq), Ok(tot_q)) = (types_res, totals_res) else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/ontology/instances/states",
            "postgres_unreachable",
        );
    };

    let row = tot_q.rows.first();
    let object_type_count = row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0);
    let link_type_count = row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0);
    let total_resources = row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0);
    let total_links = row.and_then(|r| cell_i64(r, 3)).unwrap_or(0).max(0);
    let connected_count = row.and_then(|r| cell_i64(r, 4)).unwrap_or(0).max(0);
    let azure_resource_total = row.and_then(|r| cell_i64(r, 5)).unwrap_or(0).max(0);
    let azure_resource_connected = row.and_then(|r| cell_i64(r, 6)).unwrap_or(0).max(0);
    let dangling_links = row.and_then(|r| cell_i64(r, 7)).unwrap_or(0).max(0);
    let duplicate_links = row.and_then(|r| cell_i64(r, 8)).unwrap_or(0).max(0);

    let isolated_count = (total_resources - connected_count).max(0);
    let azure_resource_isolated = (azure_resource_total - azure_resource_connected).max(0);
    let isolated_by_type: Vec<Value> = iso_types_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .filter_map(|r| {
                    let ot = cell_str(r, 0);
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if ot.trim().is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some(json!({
                            "object_type": ot,
                            "label_ko": ontology_type_label_ko(&ot),
                            "count": cnt
                        }))
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let connectivity_pct = if total_resources > 0 {
        ((connected_count as f64 / total_resources as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let azure_connectivity_pct = if azure_resource_total > 0 {
        ((azure_resource_connected as f64 / azure_resource_total as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let by_object_type: Vec<Value> = tq
        .rows
        .iter()
        .map(|r| {
            let ot = cell_str(r, 0);
            json!({
                "object_type": ot,
                "label_ko": ontology_type_label_ko(&ot),
                "count": cell_i64(r, 1).unwrap_or(0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "object_type_count": object_type_count,
        "link_type_count": link_type_count,
        "total_resources": total_resources,
        "total_count": total_resources,
        "total_links": total_links,
        "connected_count": connected_count,
        "isolated_count": isolated_count,
        "isolated_by_type": isolated_by_type,
        "connectivity_pct": connectivity_pct,
        "azure_resource_total": azure_resource_total,
        "azure_resource_connected": azure_resource_connected,
        "azure_resource_isolated": azure_resource_isolated,
        "azure_connectivity_pct": azure_connectivity_pct,
        "dangling_links": dangling_links,
        "duplicate_links": duplicate_links,
        "integrity_verified": dangling_links == 0 && duplicate_links == 0,
        "temporal_causal_hot": super::temporal_causal_hot_summary::fetch_temporal_causal_hot_summary(db).await,
        "by_object_type": by_object_type
    })
}

/// The newest rows of the ontology, resources first. Both halves follow an index instead of sorting
/// every change record.
pub(super) fn newest_rows_sql(limit: impl std::fmt::Display) -> String {
    let half = |kind: &str| {
        format!(
            "(SELECT * FROM ontology_resource WHERE object_type {kind} 'Resource' ORDER BY updated_at DESC LIMIT {limit})"
        )
    };
    format!("({} UNION ALL {}) AS node", half("="), half("<>"))
}
