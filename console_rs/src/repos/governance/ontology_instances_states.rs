// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Submodule `ontology_instances_states` split from `repos::governance::ontology_graph`
//! for SRP compliance (2,000-line ceiling).

#[allow(unused_imports)]
use super::*;

pub async fn fetch_ontology_instances_states(db: &DbHandle) -> Value {
    // One pass over the links and the objects gives every count. With a million change records each
    // extra pass takes seconds.
    // Access rights and parts of a resource are named apart, so "Resource" is the number of every screen.
    let kind = |alias: &str| {
        use crate::repos::resource_kinds::{of, COUNTED_SQL, RIGHT_SQL};
        format!(
            "CASE WHEN {alias}.object_type <> 'Resource' OR {} THEN {alias}.object_type WHEN {} THEN 'AccessRight' ELSE 'ResourcePart' END",
            of(alias, COUNTED_SQL), of(alias, RIGHT_SQL)
        )
    };
    let (whole, joined) = (kind("o"), kind("r"));
    // fdai-ignore: fdai-ql/rust-sqli-format reason=only constant conditions of this program are inserted, and no request value reaches it
    let by_type_sql = format!("WITH linked AS ( \
                           SELECT from_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                           UNION \
                           SELECT to_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                       ) \
                       SELECT whole.object_type, whole.n, COALESCE(joined.n, 0) \
                       FROM (SELECT {whole} AS object_type, count(*) AS n FROM ontology_resource o GROUP BY 1) whole \
                       LEFT JOIN (SELECT {joined} AS object_type, count(*) AS n FROM linked l \
                         JOIN ontology_resource r ON r.id = l.nid GROUP BY 1) joined USING (object_type) \
                       ORDER BY 2 DESC, 1 LIMIT 5000");
    // The database refuses a link without its two ends and a second link of the same kind between
    // them, so the links are walked only when one of these rules is missing.
    let totals_sql = "SELECT \
        (SELECT count(*) FROM ontology_object_type), \
        (SELECT count(*) FROM ontology_link_type), \
        (SELECT count(*) FROM ontology_link), \
        CASE WHEN (SELECT count(DISTINCT conkey) FROM pg_constraint WHERE conrelid = 'ontology_link'::regclass \
                     AND confrelid = 'ontology_resource'::regclass AND contype = 'f' AND convalidated) = 2 THEN 0 \
          ELSE (SELECT count(*) FROM ontology_link l LEFT JOIN ontology_resource rf ON rf.id = l.from_id \
                  LEFT JOIN ontology_resource rt ON rt.id = l.to_id WHERE rf.id IS NULL OR rt.id IS NULL) END, \
        CASE WHEN EXISTS (SELECT 1 FROM pg_index i WHERE i.indrelid = 'ontology_link'::regclass \
                     AND i.indisunique AND i.indisvalid AND i.indpred IS NULL AND i.indnatts = 3 \
                     AND (SELECT array_agg(a.attname::text ORDER BY a.attname) FROM pg_attribute a \
                          WHERE a.attrelid = i.indrelid AND a.attnum = ANY(i.indkey)) = '{from_id,link_type,to_id}') THEN 0 \
          ELSE (SELECT COALESCE(sum(cnt - 1), 0) FROM (SELECT count(*) AS cnt FROM ontology_link \
                  GROUP BY from_id, to_id, link_type HAVING count(*) > 1) dup) END";

    // The Core compares every stored object with its type once a day.
    let check_sql = "SELECT value::text FROM state_kv WHERE key = 'ontology:object-check' LIMIT 1";
    let (types_res, totals_res, check) = tokio::join!(
        db.query_single_readonly(&by_type_sql),
        db.query_single_readonly(totals_sql),
        db.query_single_readonly(check_sql)
    );
    let object_check: Option<Value> = check
        .ok()
        .and_then(|found| found.rows.first().map(|row| cell_str(row, 0)))
        .and_then(|text| serde_json::from_str(&text).ok());
    let (Ok(types), Ok(tot_q)) = (types_res, totals_res) else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/ontology/instances/states",
            "postgres_unreachable",
        );
    };

    let row = tot_q.rows.first();
    let total = |i: usize| row.and_then(|r| cell_i64(r, i)).unwrap_or(0).max(0);
    let (object_type_count, link_type_count, total_links) = (total(0), total(1), total(2));
    let (dangling_links, duplicate_links) = (total(3), total(4));
    let types: Vec<(String, i64, i64)> = types
        .rows
        .iter()
        .map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0).max(0), cell_i64(r, 2).unwrap_or(0).max(0)))
        .collect();
    let total_resources: i64 = types.iter().map(|t| t.1).sum();
    let connected_count: i64 = types.iter().map(|t| t.2).sum();
    let (azure_resource_total, azure_resource_connected) =
        types.iter().find(|t| t.0 == "Resource").map_or((0, 0), |t| (t.1, t.2));

    let isolated_count = (total_resources - connected_count).max(0);
    let azure_resource_isolated = (azure_resource_total - azure_resource_connected).max(0);
    let of_type = |name: &str, count: i64| json!({ "object_type": name, "label_ko": ontology_type_label_ko(name), "count": count });
    let mut isolated: Vec<(&str, i64)> =
        types.iter().filter(|t| !t.0.trim().is_empty()).map(|t| (t.0.as_str(), t.1 - t.2)).filter(|t| t.1 > 0).collect();
    isolated.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let isolated_by_type: Vec<Value> = isolated.iter().take(12).map(|(name, count)| of_type(name, *count)).collect();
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

    let by_object_type: Vec<Value> = types.iter().take(120).map(|(name, count, _)| of_type(name, *count)).collect();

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
        "object_check": object_check,
        "type_usage": super::type_usage::all(),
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
